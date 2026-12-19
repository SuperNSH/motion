//! The native Linux encoder: `gst-launch-1.0` builds the pipeline; NV12 frames come in on its stdin, and the audio
//! mix is read from a WAV file written first. The pipeline is pure code, so its tests run everywhere.

use std::{fs::File, io::Write, path::Path};

#[cfg(target_os = "linux")]
use std::{
    path::PathBuf,
    process::{ChildStdin, Command, ExitStatus, Stdio},
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime},
};

use crate::{
    AudioInput, Codec, Container, Fps, FrameSize, Hardware, MediaError,
    mix::{MIX_RATE, Mixer, to_i16},
};
#[cfg(target_os = "linux")]
use crate::{
    EncodeSummary, EncoderConfig, FfmpegProcess, Frame, PixelFormat, ffmpeg::read_stderr, util::stderr_tail, yuv,
};

const H264_SOFTWARE: &[&str] = &["x264enc", "openh264enc"];
const H264_HARDWARE: &[&str] = &["vah264enc", "vaapih264enc", "nvh264enc"];
const HEVC_SOFTWARE: &[&str] = &["x265enc"];
const HEVC_HARDWARE: &[&str] = &["vah265enc", "nvh265enc"];
const VP9_SOFTWARE: &[&str] = &["vp9enc"];
const SOFTWARE_ENCODERS: &[&str] = &["x264enc", "openh264enc", "x265enc", "vp9enc"];
#[cfg(target_os = "linux")]
const AAC_ENCODERS: &[&str] = &["fdkaacenc", "avenc_aac", "voaacenc", "faac"];
#[cfg(target_os = "linux")]
const OPUS_ENCODERS: &[&str] = &["opusenc"];

/// The default bit rate of the encoders that take a bit rate and get no CRF, as the other native paths use.
const DEFAULT_BITS_PER_SECOND: u64 = 12_000_000;
/// The VP9 target bit rate in constant-quality mode: a ceiling, so that the CRF decides the rate.
const VP9_CEILING_BITS_PER_SECOND: u64 = 50_000_000;
#[cfg(target_os = "linux")]
const AAC_BITS_PER_SECOND: u64 = 192_000;
#[cfg(target_os = "linux")]
const OPUS_BITS_PER_SECOND: u64 = 160_000;
/// How long the pipeline may go without a change to the output file before `gst-launch-1.0` is killed.
#[cfg(target_os = "linux")]
const FINISH_LIMIT: Duration = Duration::from_secs(120);
/// How often finish looks at the pipeline and the output file.
#[cfg(target_os = "linux")]
const FINISH_POLL: Duration = Duration::from_millis(50);

/// The video encoder candidates for `codec`. Software encoders come first, so a hardware one is taken only when no
/// software one is installed; `Software` leaves hardware encoders out.
pub(crate) fn video_candidates(codec: Codec, hardware: Hardware) -> Vec<&'static str> {
    let (software, hardware_names): (&[&str], &[&str]) = match codec {
        Codec::H264 => (H264_SOFTWARE, H264_HARDWARE),
        Codec::Hevc => (HEVC_SOFTWARE, HEVC_HARDWARE),
        Codec::Vp9 => (VP9_SOFTWARE, &[]),
        Codec::ProRes422
        | Codec::ProRes422Standard
        | Codec::ProResLt
        | Codec::ProResProxy
        | Codec::ProRes4444
        | Codec::HevcAlpha
        | Codec::Av1
        | Codec::WebpAnim
        | Codec::Apng
        | Codec::Gif => (&[], &[]),
    };
    match hardware {
        Hardware::Software => software.to_vec(),
        _ => software.iter().chain(hardware_names).copied().collect(),
    }
}

/// The first candidate that `exists` accepts.
pub(crate) fn choose_element(candidates: &[&'static str], exists: impl Fn(&str) -> bool) -> Option<&'static str> {
    candidates.iter().copied().find(|name| exists(name))
}

/// A video encoder element with its rate control: a CRF where the encoder has one, else a bit rate. Hardware
/// encoders and openh264enc take a bit rate only, and the CRF does not apply to them.
pub(crate) fn video_element(element: &str, crf: Option<u8>, bitrate: Option<u64>) -> String {
    let crf = crf.unwrap_or(18);
    let kilobits = bitrate.unwrap_or(DEFAULT_BITS_PER_SECOND).div_ceil(1000);
    match element {
        "x264enc" => match bitrate {
            Some(_) => format!("x264enc pass=cbr bitrate={kilobits} speed-preset=veryfast"),
            None => format!("x264enc pass=qual quantizer={crf} speed-preset=veryfast"),
        },
        "x265enc" => match bitrate {
            Some(_) => format!("x265enc bitrate={kilobits} speed-preset=veryfast"),
            None => format!("x265enc speed-preset=veryfast option-string={}", quote(&format!("crf={crf}"))),
        },
        "vp9enc" => match bitrate {
            Some(bits) => format!("vp9enc end-usage=vbr target-bitrate={bits} row-mt=true"),
            None => {
                format!("vp9enc end-usage=cq cq-level={crf} target-bitrate={VP9_CEILING_BITS_PER_SECOND} row-mt=true")
            }
        },
        "openh264enc" => format!("openh264enc bitrate={}", bitrate.unwrap_or(DEFAULT_BITS_PER_SECOND)),
        other => format!("{other} bitrate={kilobits}"),
    }
}

/// The GStreamer audio encoder element with its bit rate.
#[cfg(target_os = "linux")]
fn audio_element(element: &str) -> String {
    match element {
        "opusenc" => format!("opusenc bitrate={OPUS_BITS_PER_SECOND}"),
        other => format!("{other} bitrate={AAC_BITS_PER_SECOND}"),
    }
}

/// Quotes `value` for GStreamer's pipeline parser: double quotes, with backslashes and quotes escaped. Used for every
/// value taken from the user, such as a path with spaces, `!` or quotes.
pub(crate) fn quote(value: &str) -> String {
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('"');
    for character in value.chars() {
        if character == '\\' || character == '"' {
            quoted.push('\\');
        }
        quoted.push(character);
    }
    quoted.push('"');
    quoted
}

/// The argument list of `gst-launch-1.0`: one token per argument, as gst_parse_launchv reads them. Each element and
/// property is its own token, and `!` links two elements. A quoted value is one token.
#[derive(Default)]
pub(crate) struct Tokens(Vec<String>);

impl Tokens {
    /// The words of `text`, one token each. `text` must hold no user-supplied values.
    fn stage(&mut self, text: &str) {
        self.0.extend(text.split_whitespace().map(str::to_string));
    }

    fn link(&mut self) {
        self.0.push("!".to_string());
    }

    fn value(&mut self, token: String) {
        self.0.push(token);
    }

    pub(crate) fn into_vec(self) -> Vec<String> {
        self.0
    }
}

/// The pipeline tokens. The muxer comes first, so that the branches can name it. `video` is an encoder element from
/// `video_element`; `audio` is an audio encoder element and the WAV it reads. `blocksize` is one NV12 frame in bytes.
pub(crate) fn description(
    size: FrameSize,
    fps: Fps,
    codec: Codec,
    container: Container,
    video: &str,
    audio: Option<(&str, &Path)>,
    output: &Path,
    blocksize: usize,
) -> Result<Vec<String>, MediaError> {
    let muxer = match container {
        Container::Mp4 => "mp4mux name=mux faststart=true",
        Container::WebM => "webmmux name=mux",
        Container::Mov => return Err(MediaError::invalid_config("GStreamer does not write .mov here; use .mp4")),
        Container::Gif => {
            return Err(MediaError::invalid_config("GStreamer does not write .gif; use --encoder ffmpeg"));
        }
        Container::Matroska | Container::WebP | Container::APng | Container::Wav | Container::Mp3 | Container::M4a => {
            return Err(MediaError::invalid_config("GStreamer writes .mp4 and .webm here; use --encoder ffmpeg"));
        }
    };
    let mut tokens = Tokens::default();
    tokens.stage(muxer);
    tokens.link();
    tokens.stage("filesink");
    tokens.value(format!("location={}", quote(path_text(output)?)));

    tokens.stage(&format!("fdsrc fd=0 blocksize={blocksize}"));
    tokens.link();
    tokens.stage(&format!(
        "rawvideoparse format=nv12 width={} height={} framerate={} colorimetry=bt709",
        size.width,
        size.height,
        fps.as_arg()
    ));
    tokens.link();
    tokens.stage("queue");
    tokens.link();
    tokens.stage("videoconvert");
    tokens.link();
    if SOFTWARE_ENCODERS.contains(&video.split_whitespace().next().unwrap_or_default()) {
        // why: x265enc otherwise negotiates 4:4:4, which most players cannot decode.
        tokens.stage("video/x-raw,format=I420");
        tokens.link();
    }
    tokens.stage(video);
    match codec {
        Codec::H264 => {
            tokens.link();
            tokens.stage("h264parse");
        }
        Codec::Hevc => {
            tokens.link();
            tokens.stage("h265parse");
        }
        _ => {}
    }
    tokens.link();
    tokens.stage("mux.");

    if let Some((audio_element, wav)) = audio {
        tokens.stage("filesrc");
        tokens.value(format!("location={}", quote(path_text(wav)?)));
        tokens.link();
        tokens.stage("wavparse");
        tokens.link();
        tokens.stage("audioconvert");
        tokens.link();
        tokens.stage("audioresample");
        tokens.link();
        tokens.stage(audio_element);
        if container == Container::Mp4 {
            tokens.link();
            tokens.stage("aacparse");
        }
        tokens.link();
        tokens.stage("mux.");
    }
    Ok(tokens.into_vec())
}

fn path_text(path: &Path) -> Result<&str, MediaError> {
    path.to_str().ok_or_else(|| {
        MediaError::invalid_config(format!("{} is not UTF-8; the GStreamer encoder needs UTF-8 paths", path.display()))
    })
}

/// The row length GStreamer's NV12 expects for `width` pixels: rounded up to a multiple of 4.
pub(crate) fn padded_stride(width: u32) -> usize {
    (width as usize).div_ceil(4) * 4
}

/// The 44-byte header of a 16-bit stereo 48 kHz WAV file with `frames` frames.
pub(crate) fn wav_header(frames: u64) -> Result<[u8; 44], MediaError> {
    let data_len = u32::try_from(frames * 4).map_err(|_| {
        MediaError::invalid_config("the audio is longer than a WAV file can hold; trim it or use --encoder ffmpeg")
    })?;
    let mut header = [0u8; 44];
    header[0..4].copy_from_slice(b"RIFF");
    header[4..8].copy_from_slice(&(36 + data_len).to_le_bytes());
    header[8..16].copy_from_slice(b"WAVEfmt ");
    header[16..20].copy_from_slice(&16u32.to_le_bytes());
    header[20..22].copy_from_slice(&1u16.to_le_bytes());
    header[22..24].copy_from_slice(&2u16.to_le_bytes());
    header[24..28].copy_from_slice(&MIX_RATE.to_le_bytes());
    header[28..32].copy_from_slice(&(MIX_RATE * 4).to_le_bytes());
    header[32..34].copy_from_slice(&4u16.to_le_bytes());
    header[34..36].copy_from_slice(&16u16.to_le_bytes());
    header[36..40].copy_from_slice(b"data");
    header[40..44].copy_from_slice(&data_len.to_le_bytes());
    Ok(header)
}

/// Writes the whole mix of `clips` to a WAV file at `path`, before the pipeline starts reading it.
pub(crate) fn write_mix_wav(path: &Path, clips: &[AudioInput], duration_s: f64) -> Result<(), MediaError> {
    let mut mixer = Mixer::new(clips, duration_s)?;
    let mut file = File::create(path).map_err(|error| MediaError::io(format!("create {}", path.display()), error))?;
    let io = |error: std::io::Error| MediaError::io(format!("write {}", path.display()), error);
    file.write_all(&wav_header(mixer.total_frames())?).map_err(io)?;
    let mut block = Vec::new();
    loop {
        let frames = mixer.next_block(&mut block)?;
        if frames == 0 {
            return Ok(());
        }
        let bytes: Vec<u8> = block.iter().flat_map(|sample| to_i16(*sample).to_le_bytes()).collect();
        file.write_all(&bytes).map_err(io)?;
    }
}

/// The file a render's audio mix is written to: next to the output, named with the process id.
#[cfg(target_os = "linux")]
fn audio_path(output: &Path) -> PathBuf {
    let mut name = output.as_os_str().to_owned();
    name.push(format!(".audio-{}.wav", std::process::id()));
    PathBuf::from(name)
}

/// A video encode through `gst-launch-1.0`. See the module comment.
#[cfg(target_os = "linux")]
pub struct GStreamerEncoder {
    config: EncoderConfig,
    process: FfmpegProcess,
    /// Kept outside the process lock, so a blocked write never holds it.
    stdin: Option<ChildStdin>,
    stderr: Option<JoinHandle<String>>,
    audio_file: Option<PathBuf>,
    stride: usize,
    frames_written: u64,
    finished: bool,
}

#[cfg(target_os = "linux")]
impl GStreamerEncoder {
    /// Checks the codec, container, pixel format and elements, writes the audio mix, and starts `gst-launch-1.0`.
    pub(crate) fn new(config: EncoderConfig) -> Result<Self, MediaError> {
        config.validate()?;
        let container = config.container()?;
        let (wanted, use_container) = match config.codec {
            Codec::Vp9 => (Container::WebM, ".webm"),
            Codec::H264 | Codec::Hevc => (Container::Mp4, ".mp4"),
            Codec::Gif => {
                return Err(MediaError::invalid_config(
                    "GIF is not supported by the native encoder; use --encoder ffmpeg",
                ));
            }
            _ => (container, ".mp4"),
        };
        if container != wanted {
            return Err(MediaError::invalid_config(format!(
                "{} cannot be written to .{} with the GStreamer encoder; use {use_container} or --encoder ffmpeg",
                config.codec,
                container.extension(),
            )));
        }
        if config.pix_fmt == Some(PixelFormat::Yuva420p) {
            return Err(MediaError::invalid_config(
                "alpha is not supported by the native encoder; use --encoder ffmpeg",
            ));
        }
        if config.pix_fmt.is_some_and(|format| format != config.codec.default_pix_fmt()) {
            return Err(MediaError::invalid_config(format!(
                "the native encoder chooses the pixel format for {}; leave pix_fmt unset",
                config.codec
            )));
        }
        check_gst_inspect()?;
        let video_name = choose_element(&video_candidates(config.codec, config.hardware), element_exists)
            .ok_or_else(|| missing_element(&format!("the {} video encoder", config.codec)))?;
        let audio_name = if config.audio.is_empty() {
            None
        } else {
            let (name, role) = match container {
                Container::WebM => (choose_element(OPUS_ENCODERS, element_exists), "the Opus audio encoder"),
                _ => (choose_element(AAC_ENCODERS, element_exists), "the AAC audio encoder"),
            };
            Some(name.ok_or_else(|| missing_element(role))?)
        };
        let video = video_element(video_name, config.crf, config.bitrate);
        let stride = padded_stride(config.size.width);
        let blocksize = stride * config.size.height as usize * 3 / 2;
        let wav = audio_name.map(|_| audio_path(&config.output));
        // A partial WAV is removed on error; the mixing error is the one to report.
        if let Some(wav) = &wav
            && let Err(error) = write_mix_wav(wav, &config.audio, config.duration_s())
        {
            let _ = std::fs::remove_file(wav);
            return Err(error);
        }
        let audio = audio_name.zip(wav.as_deref()).map(|(name, wav)| (audio_element(name), wav));
        let audio_chain = audio.as_ref().map(|(element, wav)| (element.as_str(), *wav));
        let arguments = description(
            config.size,
            config.fps,
            config.codec,
            container,
            &video,
            audio_chain,
            &config.output,
            blocksize,
        )?;
        let mut child = match spawn_pipeline(&arguments) {
            Ok(child) => child,
            Err(error) => {
                if let Some(wav) = &wav {
                    let _ = std::fs::remove_file(wav);
                }
                return Err(error);
            }
        };
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| MediaError::io("gst-launch-1.0 stdin", std::io::Error::other("stdin was not piped")))?;
        let stderr_pipe = child
            .stderr
            .take()
            .ok_or_else(|| MediaError::io("gst-launch-1.0 stderr", std::io::Error::other("stderr was not piped")))?;
        let process = FfmpegProcess::new(child);
        let stderr = std::thread::Builder::new()
            .name("nsh-media-gstreamer-stderr".into())
            .spawn(move || read_stderr(stderr_pipe))
            .map_err(|error| MediaError::io("spawn the gst-launch stderr thread", error))?;
        Ok(Self {
            config,
            process,
            stdin: Some(stdin),
            stderr: Some(stderr),
            audio_file: wav,
            stride,
            frames_written: 0,
            finished: false,
        })
    }

    pub(crate) fn config(&self) -> &EncoderConfig {
        &self.config
    }

    /// The child's kill handle, for another thread to stop the pipeline.
    pub(crate) fn process(&self) -> FfmpegProcess {
        self.process.clone()
    }

    /// Writes one NV12 frame, with rows padded to a multiple of 4. Blocks while the pipe is full.
    pub fn write_frame(&mut self, frame: &Frame) -> Result<(), MediaError> {
        if self.frames_written >= self.config.frames {
            return Err(MediaError::Writer(format!(
                "frame {} exceeds the configured {} frames",
                self.frames_written, self.config.frames
            )));
        }
        if frame.size() != self.config.size {
            return Err(MediaError::invalid_frame(format!("frame is {}, expected {}", frame.size(), self.config.size)));
        }
        let bytes = yuv::nv12(frame, self.stride)?;
        let Some(stdin) = self.stdin.as_mut() else {
            return Err(MediaError::Writer("the encoder is already finishing".into()));
        };
        match stdin.write_all(&bytes) {
            Ok(()) => {
                self.frames_written += 1;
                Ok(())
            }
            Err(error) => Err(self.stop_after(error)),
        }
    }

    /// Closes the pipe and waits for `gst-launch-1.0` to finish the file, at most `FINISH_LIMIT` after the last
    /// frame. Then it checks the exit status and the frame count.
    pub fn finish(mut self) -> Result<EncodeSummary, MediaError> {
        drop(self.stdin.take());
        let status = self.wait_for_pipeline()?;
        let stderr = self.take_stderr();
        self.finished = true;
        if !status.success() {
            return Err(pipeline_failure(&status.to_string(), &stderr));
        }
        if self.frames_written != self.config.frames {
            return Err(MediaError::Writer(format!(
                "the encoder received {} of {} frames",
                self.frames_written, self.config.frames
            )));
        }
        if let Some(wav) = self.audio_file.take() {
            std::fs::remove_file(&wav).map_err(|error| MediaError::io(format!("remove {}", wav.display()), error))?;
        }
        let bytes = std::fs::metadata(&self.config.output)
            .map_err(|error| MediaError::io(format!("stat {}", self.config.output.display()), error))?
            .len();
        Ok(EncodeSummary {
            output: self.config.output.clone(),
            frames: self.frames_written,
            duration_s: self.config.duration_s(),
            bytes,
        })
    }

    /// Waits for the pipeline to exit. The limit counts from the last change to the output file, which is progress:
    /// faststart rewrites the file after the last frame.
    fn wait_for_pipeline(&self) -> Result<ExitStatus, MediaError> {
        let mut signal = output_signal(&self.config.output);
        let mut changed = Instant::now();
        loop {
            if let Some(status) =
                self.process.try_status().map_err(|error| MediaError::io("wait for gst-launch-1.0", error))?
            {
                return Ok(status);
            }
            let now = output_signal(&self.config.output);
            if now != signal {
                signal = now;
                changed = Instant::now();
            }
            if changed.elapsed() > FINISH_LIMIT {
                self.process.kill();
                let _ = self.process.wait(None);
                return Err(MediaError::Native {
                    message: format!(
                        "gst-launch-1.0 showed no progress for {} s and was stopped",
                        FINISH_LIMIT.as_secs()
                    ),
                });
            }
            std::thread::sleep(FINISH_POLL);
        }
    }

    /// Reports a failed write: the pipeline's exit status and stderr name the cause when it died.
    fn stop_after(&mut self, error: std::io::Error) -> MediaError {
        self.finished = true;
        drop(self.stdin.take());
        let status = self.process.wait(None);
        let stderr = self.take_stderr();
        match status {
            Ok(status) if !status.success() => pipeline_failure(&status.to_string(), &stderr),
            _ => MediaError::io("write to gst-launch-1.0's stdin", error),
        }
    }

    fn take_stderr(&mut self) -> String {
        self.stderr.take().and_then(|handle| handle.join().ok()).unwrap_or_default()
    }
}

#[cfg(target_os = "linux")]
impl Drop for GStreamerEncoder {
    fn drop(&mut self) {
        if !self.finished {
            drop(self.stdin.take());
            self.process.kill();
            let _ = self.process.wait(None);
            if let Some(handle) = self.stderr.take() {
                let _ = handle.join();
            }
        }
        // A file left behind by an encode that did not finish. Drop has no way to report it.
        if let Some(wav) = self.audio_file.take() {
            let _ = std::fs::remove_file(wav);
        }
    }
}

/// The output file's size and modification time: a change in either is progress.
#[cfg(target_os = "linux")]
fn output_signal(path: &Path) -> Option<(u64, Option<SystemTime>)> {
    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.len(), metadata.modified().ok()))
}

#[cfg(target_os = "linux")]
fn pipeline_failure(status: &str, stderr: &str) -> MediaError {
    MediaError::Native { message: format!("gst-launch-1.0 failed ({status})\n{}", stderr_tail(stderr)) }
}

/// Starts `gst-launch-1.0` with the tokens as its arguments, in its own process group, as ffmpeg runs.
#[cfg(target_os = "linux")]
fn spawn_pipeline(arguments: &[String]) -> Result<std::process::Child, MediaError> {
    use std::os::unix::process::CommandExt;
    let mut command = Command::new("gst-launch-1.0");
    command.args(["-e", "-q"]).args(arguments).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    // A terminal Ctrl-C must reach supermotion only: the pipeline is stopped by closing its stdin.
    command.process_group(0);
    command.spawn().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            missing_tool()
        } else {
            MediaError::io("spawn gst-launch-1.0", error)
        }
    })
}

#[cfg(target_os = "linux")]
fn check_gst_inspect() -> Result<(), MediaError> {
    match Command::new("gst-inspect-1.0").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status() {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(missing_tool()),
        Err(error) => Err(MediaError::io("run gst-inspect-1.0", error)),
    }
}

/// Whether GStreamer has the element `name`, as `gst-inspect-1.0 --exists` says.
#[cfg(target_os = "linux")]
fn element_exists(name: &str) -> bool {
    Command::new("gst-inspect-1.0")
        .args(["--exists", name])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(target_os = "linux")]
fn missing_tool() -> MediaError {
    MediaError::Native {
        message: "gst-launch-1.0 was not found; install gstreamer1.0-tools (Debian/Ubuntu: sudo apt-get install \
                  gstreamer1.0-tools gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-plugins-ugly \
                  gstreamer1.0-libav), or use --encoder ffmpeg"
            .into(),
    }
}

#[cfg(target_os = "linux")]
fn missing_element(role: &str) -> MediaError {
    MediaError::Native {
        message: format!(
            "GStreamer has no element for {role}; install gstreamer1.0-plugins-good, gstreamer1.0-plugins-bad, \
             gstreamer1.0-plugins-ugly and gstreamer1.0-libav (Debian/Ubuntu), or use --encoder ffmpeg"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tokens of a pipeline for a 98x62 frame with an audio branch, written to `out_path`.
    fn tokens_with_audio(out_path: &str, codec: Codec, container: Container, video: &str, audio: &str) -> Vec<String> {
        description(
            FrameSize::new(98, 62),
            Fps::new(30_000, 1001),
            codec,
            container,
            video,
            Some((audio, Path::new("/tmp/mix ! 1.wav"))),
            Path::new(out_path),
            100 * 62 * 3 / 2,
        )
        .unwrap()
    }

    #[test]
    fn quoting_protects_spaces_bangs_quotes_and_backslashes() {
        assert_eq!(quote("/tmp/a b.mp4"), "\"/tmp/a b.mp4\"");
        assert_eq!(quote("x ! y"), "\"x ! y\"");
        assert_eq!(quote("say \"hi\""), "\"say \\\"hi\\\"\"");
        assert_eq!(quote("c:\\dir"), "\"c:\\\\dir\"");
    }

    #[test]
    fn every_argument_is_one_element_or_one_link() {
        let tokens = tokens_with_audio(
            "/tmp/out put.mp4",
            Codec::H264,
            Container::Mp4,
            "x264enc pass=qual quantizer=18",
            "avenc_aac bitrate=192000",
        );
        // A location token is one quoted value, so it may hold spaces and `!`; every other token is a word or a link.
        let words: Vec<&String> = tokens.iter().filter(|token| !token.starts_with("location=")).collect();
        assert!(words.iter().all(|token| !token.contains(' ')), "{tokens:?}");
        assert_eq!(tokens[0], "mp4mux");
        assert_eq!(tokens[1], "name=mux");
        assert!(tokens.contains(&"location=\"/tmp/out put.mp4\"".to_string()), "{tokens:?}");
        assert!(tokens.contains(&"location=\"/tmp/mix ! 1.wav\"".to_string()), "{tokens:?}");
    }

    #[test]
    fn a_path_with_a_space_a_quote_and_a_backslash_is_one_token() {
        let tokens = description(
            FrameSize::new(2, 2),
            Fps::new(30, 1),
            Codec::Vp9,
            Container::WebM,
            "vp9enc",
            None,
            Path::new("/tmp/a b\"c\\d.webm"),
            16,
        )
        .unwrap();
        assert!(tokens.contains(&"location=\"/tmp/a b\\\"c\\\\d.webm\"".to_string()), "{tokens:?}");
    }

    #[test]
    fn videoconvert_sits_between_the_queue_and_the_encoder() {
        let tokens =
            tokens_with_audio("out.mp4", Codec::H264, Container::Mp4, "x264enc pass=qual quantizer=18", "avenc_aac");
        let at = |word: &str| tokens.iter().position(|token| token == word).unwrap();
        assert!(at("queue") < at("videoconvert"));
        assert!(at("videoconvert") < at("x264enc"));
        assert!(at("x264enc") < at("h264parse"));
    }

    #[test]
    fn software_encoders_get_4_2_0_and_hardware_ones_choose() {
        let caps = "video/x-raw,format=I420".to_string();
        for element in ["x264enc", "x265enc speed-preset=veryfast", "vp9enc", "openh264enc"] {
            let tokens = tokens_with_audio("out.mp4", Codec::H264, Container::Mp4, element, "avenc_aac");
            assert!(tokens.contains(&caps), "{element}: {tokens:?}");
        }
        let hardware = tokens_with_audio("out.mp4", Codec::H264, Container::Mp4, "vah264enc", "avenc_aac");
        assert!(!hardware.contains(&caps), "{hardware:?}");
    }

    #[test]
    fn the_rawvideo_caps_and_blocksize_describe_the_padded_frame() {
        let tokens = tokens_with_audio("out.mp4", Codec::H264, Container::Mp4, "x264enc", "avenc_aac");
        assert!(tokens.contains(&"blocksize=9300".to_string()), "{tokens:?}");
        assert!(tokens.contains(&"framerate=30000/1001".to_string()));
        assert!(tokens.contains(&"colorimetry=bt709".to_string()));
        assert_eq!(padded_stride(98), 100);
        assert_eq!(padded_stride(100), 100);
    }

    #[test]
    fn the_audio_branch_reads_the_wav_and_links_to_the_muxer() {
        let tokens = tokens_with_audio("out.mp4", Codec::H264, Container::Mp4, "x264enc", "avenc_aac bitrate=192000");
        let wav = tokens.iter().position(|token| token == "location=\"/tmp/mix ! 1.wav\"").unwrap();
        assert_eq!(tokens[wav - 1], "filesrc");
        assert!(tokens.windows(2).any(|pair| pair[0] == "aacparse" && pair[1] == "!"));
        assert_eq!(tokens.last().unwrap(), "mux.");
    }

    #[test]
    fn vp9_goes_to_webm_with_no_parser_and_opus_is_its_audio() {
        let tokens = description(
            FrameSize::new(2, 2),
            Fps::new(30, 1),
            Codec::Vp9,
            Container::WebM,
            "vp9enc end-usage=cq cq-level=32",
            Some(("opusenc bitrate=160000", Path::new("a.wav"))),
            Path::new("out.webm"),
            16,
        )
        .unwrap();
        assert_eq!(tokens[0], "webmmux");
        assert!(!tokens.contains(&"h264parse".to_string()) && !tokens.contains(&"aacparse".to_string()));
        assert!(tokens.windows(2).any(|pair| pair[0] == "opusenc" || pair[0] == "bitrate=160000"));
        assert_eq!(tokens.last().unwrap(), "mux.");
    }

    #[test]
    fn candidates_put_software_first() {
        assert_eq!(
            video_candidates(Codec::H264, Hardware::Auto),
            ["x264enc", "openh264enc", "vah264enc", "vaapih264enc", "nvh264enc"]
        );
        assert_eq!(video_candidates(Codec::H264, Hardware::Software), ["x264enc", "openh264enc"]);
        assert_eq!(video_candidates(Codec::Hevc, Hardware::Auto), ["x265enc", "vah265enc", "nvh265enc"]);
        assert!(video_candidates(Codec::ProRes422, Hardware::Auto).is_empty());
    }

    #[test]
    fn the_first_existing_candidate_wins() {
        let present = ["vaapih264enc", "x264enc"];
        assert_eq!(choose_element(&["x264enc", "vaapih264enc"], |name| present.contains(&name)), Some("x264enc"));
        assert_eq!(
            choose_element(&["vah264enc", "vaapih264enc"], |name| present.contains(&name)),
            Some("vaapih264enc")
        );
        assert_eq!(choose_element(&["x264enc"], |_| false), None);
    }

    #[test]
    fn x264_maps_crf_and_bitrate_to_its_rate_control() {
        assert_eq!(video_element("x264enc", Some(18), None), "x264enc pass=qual quantizer=18 speed-preset=veryfast");
        assert_eq!(
            video_element("x264enc", Some(18), Some(8_000_000)),
            "x264enc pass=cbr bitrate=8000 speed-preset=veryfast"
        );
    }

    #[test]
    fn hardware_encoders_take_a_bit_rate_in_kilobits() {
        assert_eq!(video_element("vah264enc", Some(18), None), "vah264enc bitrate=12000");
        assert_eq!(video_element("nvh264enc", None, Some(5_000_500)), "nvh264enc bitrate=5001");
    }

    #[test]
    fn vp9_uses_constant_quality_with_a_high_ceiling() {
        assert_eq!(
            video_element("vp9enc", Some(32), None),
            "vp9enc end-usage=cq cq-level=32 target-bitrate=50000000 row-mt=true"
        );
        assert_eq!(
            video_element("vp9enc", None, Some(4_000_000)),
            "vp9enc end-usage=vbr target-bitrate=4000000 row-mt=true"
        );
        assert_eq!(video_element("openh264enc", None, None), "openh264enc bitrate=12000000");
    }

    #[test]
    fn the_mix_wav_header_describes_sixteen_bit_stereo_at_48_khz() {
        let header = wav_header(48_000).unwrap();
        assert_eq!(&header[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(header[4..8].try_into().unwrap()), 36 + 192_000);
        assert_eq!(u32::from_le_bytes(header[24..28].try_into().unwrap()), 48_000);
        assert_eq!(u32::from_le_bytes(header[28..32].try_into().unwrap()), 192_000);
        assert_eq!(u32::from_le_bytes(header[40..44].try_into().unwrap()), 192_000);
    }

    #[test]
    fn the_mix_wav_has_a_header_and_every_frame() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mix.wav");
        write_mix_wav(&path, &[], 0.5).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes.len(), 44 + 24_000 * 4);
        assert_eq!(&bytes[36..40], b"data");
    }
}
