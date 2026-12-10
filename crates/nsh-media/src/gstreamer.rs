//! The native Linux encoder: one `gst-launch-1.0` process builds the GStreamer pipeline. NV12 frames arrive on its
//! stdin through `fdsrc`; the audio mix is written to a WAV file first and read with `filesrc`. The pipeline text is
//! built by pure functions, so the tests run on every platform; only the process handling is Linux-only.
//!
//! GStreamer is not linked, so it may be absent: the encoder checks the element names with `gst-inspect-1.0` and
//! names the packages to install.

use std::{fs::File, io::Write, path::Path};

#[cfg(target_os = "linux")]
use std::{
    path::PathBuf,
    process::{ChildStdin, Command, Stdio},
    thread::JoinHandle,
};

use crate::{
    AudioInput, Codec, Container, Fps, FrameSize, Hardware, MediaError,
    mix::{MIX_RATE, Mixer, to_i16},
};
#[cfg(target_os = "linux")]
use crate::{EncodeSummary, EncoderConfig, FfmpegProcess, Frame, ffmpeg::read_stderr, util::stderr_tail, yuv};

const H264_HARDWARE: &[&str] = &["vah264enc", "vaapih264enc", "nvh264enc"];
const H264_SOFTWARE: &[&str] = &["x264enc", "openh264enc"];
const HEVC_HARDWARE: &[&str] = &["vah265enc", "nvh265enc"];
const HEVC_SOFTWARE: &[&str] = &["x265enc"];
const VP9_SOFTWARE: &[&str] = &["vp9enc"];
#[cfg(target_os = "linux")]
const AAC_ENCODERS: &[&str] = &["fdkaacenc", "avenc_aac", "voaacenc", "faac"];
#[cfg(target_os = "linux")]
const OPUS_ENCODERS: &[&str] = &["opusenc"];

/// The video bit rate when neither a bit rate nor a CRF is set, as the other native paths use.
const DEFAULT_BITS_PER_SECOND: u64 = 12_000_000;
/// The AAC and Opus bit rates, in bits per second.
#[cfg(target_os = "linux")]
const AAC_BITS_PER_SECOND: u64 = 192_000;
#[cfg(target_os = "linux")]
const OPUS_BITS_PER_SECOND: u64 = 160_000;

/// The video encoder candidates for `codec`, in the order the Hardware option asks for: hardware encoders first
/// for `Auto`, software only for `Software`.
pub(crate) fn video_candidates(codec: Codec, hardware: Hardware) -> Vec<&'static str> {
    let (hardware_names, software_names): (&[&str], &[&str]) = match codec {
        Codec::H264 => (H264_HARDWARE, H264_SOFTWARE),
        Codec::Hevc => (HEVC_HARDWARE, HEVC_SOFTWARE),
        Codec::Vp9 => (&[], VP9_SOFTWARE),
        Codec::ProRes422 | Codec::ProRes4444 => (&[], &[]),
    };
    match hardware {
        Hardware::Software => software_names.to_vec(),
        _ => hardware_names.iter().chain(software_names).copied().collect(),
    }
}

/// The first candidate that `exists` accepts.
pub(crate) fn choose_element(candidates: &[&'static str], exists: impl Fn(&str) -> bool) -> Option<&'static str> {
    candidates.iter().copied().find(|name| exists(name))
}

/// A video encoder element with the properties for its rate control.
///
/// - x264enc: a CRF is `pass=qual quantizer=CRF`, a bit rate is `pass=cbr bitrate=KBPS`.
/// - x265enc: a CRF is `option-string="crf=CRF"`, a bit rate is `bitrate=KBPS`.
/// - vp9enc: a CRF is `end-usage=cq cq-level=CRF`, a bit rate is `target-bitrate=BPS`.
/// - openh264enc: a bit rate only, `bitrate=BPS`; a CRF does not apply and the default rate is used.
/// - Hardware encoders (va, vaapi, nvenc): a bit rate only, `bitrate=KBPS`; a CRF does not apply.
///
/// The CRF and bit-rate property names and units were written against the GStreamer documentation and have not
/// been run here.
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
            Some(bits) => format!("vp9enc target-bitrate={bits}"),
            None => format!("vp9enc end-usage=cq cq-level={crf}"),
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

/// The pipeline description that `gst-launch-1.0` parses. The muxer comes first, so that the branches can name it.
/// `video` is an encoder element from `video_element`; `audio` is an audio encoder element and the WAV it reads.
pub(crate) fn description(
    size: FrameSize,
    fps: Fps,
    codec: Codec,
    container: Container,
    video: &str,
    audio: Option<(&str, &Path)>,
    output: &Path,
) -> Result<String, MediaError> {
    let muxer = match container {
        Container::Mp4 => "mp4mux name=mux faststart=true",
        Container::WebM => "webmmux name=mux",
        Container::Mov => return Err(MediaError::invalid_config("GStreamer does not write .mov here; use .mp4")),
    };
    let parser = match codec {
        Codec::H264 => " ! h264parse",
        Codec::Hevc => " ! h265parse",
        _ => "",
    };
    let mut parts = vec![
        format!("{muxer} ! filesink location={}", quote(path_text(output)?)),
        format!(
            "fdsrc fd=0 ! rawvideoparse format=nv12 width={} height={} framerate={} colorimetry=bt709 ! queue ! {video}{parser} ! mux.",
            size.width,
            size.height,
            fps.as_arg()
        ),
    ];
    if let Some((audio_element, wav)) = audio {
        let audio_parser = if container == Container::Mp4 { " ! aacparse" } else { "" };
        parts.push(format!(
            "filesrc location={} ! wavparse ! audioconvert ! audioresample ! {audio_element}{audio_parser} ! mux.",
            quote(path_text(wav)?)
        ));
    }
    Ok(parts.join(" "))
}

fn path_text(path: &Path) -> Result<&str, MediaError> {
    path.to_str().ok_or_else(|| {
        MediaError::invalid_config(format!("{} is not UTF-8; the GStreamer encoder needs UTF-8 paths", path.display()))
    })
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

#[cfg(target_os = "linux")]
pub struct GStreamerEncoder {
    config: EncoderConfig,
    process: FfmpegProcess,
    /// Kept outside the process lock, so a blocked write never holds it.
    stdin: Option<ChildStdin>,
    stderr: Option<JoinHandle<String>>,
    audio_file: Option<PathBuf>,
    frames_written: u64,
    finished: bool,
}

#[cfg(target_os = "linux")]
impl GStreamerEncoder {
    /// Checks the codec, container and elements, writes the audio mix, and starts `gst-launch-1.0`.
    pub(crate) fn new(config: EncoderConfig) -> Result<Self, MediaError> {
        config.validate()?;
        let container = config.container()?;
        match (config.codec, container) {
            (Codec::H264 | Codec::Hevc, Container::Mp4) | (Codec::Vp9, Container::WebM) => {}
            (codec, container) => {
                let use_container = match codec {
                    Codec::Vp9 => ".webm",
                    _ => ".mp4",
                };
                return Err(MediaError::invalid_config(format!(
                    "{codec} cannot be written to .{} with the GStreamer encoder; use {use_container} or --encoder ffmpeg",
                    container.extension(),
                )));
            }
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
        let pipeline =
            description(config.size, config.fps, config.codec, container, &video, audio_chain, &config.output)?;
        let spawned = spawn_pipeline(&pipeline);
        let mut child = match spawned {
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

    /// Writes one NV12 frame. Blocks while the pipeline's pipe is full.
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
        let bytes = yuv::nv12(frame)?;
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

    /// Closes the pipe, waits for `gst-launch-1.0` to finish the file, and checks its status and frame count.
    pub fn finish(mut self) -> Result<EncodeSummary, MediaError> {
        drop(self.stdin.take());
        let status = self.process.wait(None).map_err(|error| MediaError::io("wait for gst-launch-1.0", error))?;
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

#[cfg(target_os = "linux")]
fn pipeline_failure(status: &str, stderr: &str) -> MediaError {
    MediaError::Native { message: format!("gst-launch-1.0 failed ({status})\n{}", stderr_tail(stderr)) }
}

/// Starts `gst-launch-1.0` with the pipeline as its one argument, in its own process group, as ffmpeg runs.
#[cfg(target_os = "linux")]
fn spawn_pipeline(pipeline: &str) -> Result<std::process::Child, MediaError> {
    use std::os::unix::process::CommandExt;
    let mut command = Command::new("gst-launch-1.0");
    command.args(["-e", "-q", pipeline]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    // A terminal Ctrl-C must reach nsh-motion only: the pipeline is stopped by closing its stdin.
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

    #[test]
    fn quoting_protects_spaces_bangs_quotes_and_backslashes() {
        assert_eq!(quote("/tmp/a b.mp4"), "\"/tmp/a b.mp4\"");
        assert_eq!(quote("x ! y"), "\"x ! y\"");
        assert_eq!(quote("say \"hi\""), "\"say \\\"hi\\\"\"");
        assert_eq!(quote("c:\\dir"), "\"c:\\\\dir\"");
    }

    #[test]
    fn candidates_follow_the_hardware_option() {
        assert_eq!(video_candidates(Codec::H264, Hardware::Software), ["x264enc", "openh264enc"]);
        assert_eq!(video_candidates(Codec::H264, Hardware::Auto)[0], "vah264enc");
        assert_eq!(video_candidates(Codec::Hevc, Hardware::Software), ["x265enc"]);
        assert_eq!(video_candidates(Codec::Vp9, Hardware::Auto), ["vp9enc"]);
        assert!(video_candidates(Codec::ProRes422, Hardware::Auto).is_empty());
    }

    #[test]
    fn the_first_existing_candidate_wins() {
        let present = ["vaapih264enc", "x264enc"];
        assert_eq!(
            choose_element(&["vah264enc", "vaapih264enc", "x264enc"], |name| present.contains(&name)),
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
        assert_eq!(video_element("x264enc", None, None), "x264enc pass=qual quantizer=18 speed-preset=veryfast");
    }

    #[test]
    fn hardware_encoders_take_a_bit_rate_in_kilobits() {
        assert_eq!(video_element("vah264enc", Some(18), None), "vah264enc bitrate=12000");
        assert_eq!(video_element("nvh264enc", None, Some(5_000_500)), "nvh264enc bitrate=5001");
    }

    #[test]
    fn vp9_and_openh264_map_their_own_properties() {
        assert_eq!(video_element("vp9enc", Some(32), None), "vp9enc end-usage=cq cq-level=32");
        assert_eq!(video_element("vp9enc", None, Some(4_000_000)), "vp9enc target-bitrate=4000000");
        assert_eq!(video_element("openh264enc", None, None), "openh264enc bitrate=12000000");
    }

    #[test]
    fn the_description_quotes_both_paths_and_links_the_muxer() {
        let text = description(
            FrameSize::new(320, 240),
            Fps::new(30_000, 1001),
            Codec::H264,
            Container::Mp4,
            "x264enc pass=qual quantizer=18",
            Some(("avenc_aac bitrate=192000", Path::new("/tmp/mix ! 1.wav"))),
            Path::new("/tmp/out put.mp4"),
        )
        .unwrap();
        assert!(text.starts_with("mp4mux name=mux faststart=true ! filesink location=\"/tmp/out put.mp4\""), "{text}");
        assert!(text.contains(
            "framerate=30000/1001 colorimetry=bt709 ! queue ! x264enc pass=qual quantizer=18 ! h264parse ! mux."
        ));
        assert!(text.contains("filesrc location=\"/tmp/mix ! 1.wav\" ! wavparse ! audioconvert ! audioresample ! avenc_aac bitrate=192000 ! aacparse ! mux."));
    }

    #[test]
    fn vp9_goes_to_webm_with_opus_and_no_parser() {
        let text = description(
            FrameSize::new(2, 2),
            Fps::new(30, 1),
            Codec::Vp9,
            Container::WebM,
            "vp9enc end-usage=cq cq-level=32",
            Some(("opusenc bitrate=160000", Path::new("a.wav"))),
            Path::new("out.webm"),
        )
        .unwrap();
        assert!(text.starts_with("webmmux name=mux ! filesink location=\"out.webm\""));
        assert!(text.contains("vp9enc end-usage=cq cq-level=32 ! mux."));
        assert!(text.ends_with("opusenc bitrate=160000 ! mux."), "{text}");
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

    #[test]
    fn wav_header_describes_sixteen_bit_stereo_at_48_khz() {
        let header = wav_header(48_000).unwrap();
        assert_eq!(&header[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(header[4..8].try_into().unwrap()), 36 + 192_000);
        assert_eq!(u32::from_le_bytes(header[24..28].try_into().unwrap()), 48_000);
        assert_eq!(u32::from_le_bytes(header[28..32].try_into().unwrap()), 192_000);
        assert_eq!(u32::from_le_bytes(header[40..44].try_into().unwrap()), 192_000);
    }
}
