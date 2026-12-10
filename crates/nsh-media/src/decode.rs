//! Frame-accurate reads from a video file. ffprobe describes the file once; ffmpeg decodes it into straight
//! RGBA frames, one ffmpeg process per read position. A frame's picture is the same whether it is reached by
//! reading forward or by seeking, so the output never depends on what the decoders read before.

#[cfg(unix)]
use std::os::unix::process::CommandExt;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    ffi::OsString,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    process::{ChildStdout, Command, Stdio},
    sync::{Arc, Mutex, MutexGuard},
    thread::{self, JoinHandle},
};

use serde_json::Value;

use crate::{
    Fps, Frame, FrameSize, MediaError,
    ffmpeg::{FfmpegProcess, ffmpeg_binary},
    probe::{ffprobe_binary, ffprobe_error, number, number_f64, parse_fps, text},
    util::stderr_tail,
};

/// Decoders one file keeps at once; each is an ffmpeg process.
const READERS_PER_FILE: usize = 4;
/// A read this far ahead of a decoder's position restarts it at the frame instead of reading on.
const AHEAD_LIMIT_S: f64 = 2.0;

#[cfg(windows)]
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

/// What ffprobe reports about a video file, as decoding needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceInfo {
    /// The codec as ffprobe names it, such as `h264` or `vp9`.
    pub codec: String,
    /// The picture's width after rotation, in pixels: what ffmpeg outputs.
    pub width: u32,
    /// The picture's height after rotation, in pixels.
    pub height: u32,
    /// The average frame rate. Frame `n` is shown at `n / rate` seconds.
    pub rate: Fps,
    /// The duration in seconds; 0 when the container does not state one.
    pub duration_s: f64,
    /// The frame count the stream states, when it does.
    pub frames: Option<u64>,
    /// Whether the file has an audio stream.
    pub has_audio: bool,
    /// VP9 with an alpha plane. ffmpeg's native decoder drops that plane, so decoding uses libvpx-vp9.
    pub vp9_alpha: bool,
}

impl SourceInfo {
    fn frame_size(&self) -> FrameSize {
        FrameSize::new(self.width, self.height)
    }

    /// The frame count: the stated one, else the duration at the frame rate, rounded.
    fn estimated_frames(&self) -> Option<u64> {
        self.frames.or_else(|| (self.duration_s > 0.0).then(|| (self.duration_s * self.rate.as_f64()).round() as u64))
    }
}

/// Describes a video file with ffprobe. Frames are not counted: that would decode the whole file.
pub fn probe_source(path: &Path) -> Result<SourceInfo, MediaError> {
    std::fs::metadata(path).map_err(|error| MediaError::io(format!("reading {}", path.display()), error))?;
    let binary = ffprobe_binary();
    let output = Command::new(&binary)
        .args(["-v", "error", "-show_streams", "-show_format", "-of", "json"])
        .arg(path)
        .output()
        .map_err(|error| {
            if error.kind() == ErrorKind::NotFound {
                MediaError::ffprobe_not_found(&binary)
            } else {
                MediaError::io(format!("run {binary}"), error)
            }
        })?;
    if !output.status.success() {
        return Err(MediaError::FfprobeFailed {
            message: format!("{binary} exited with {}", output.status),
            stderr_tail: stderr_tail(&String::from_utf8_lossy(&output.stderr)),
        });
    }
    parse_source(&output.stdout, path)
}

fn parse_source(json: &[u8], path: &Path) -> Result<SourceInfo, MediaError> {
    let value: Value =
        serde_json::from_slice(json).map_err(|error| ffprobe_error(format!("invalid ffprobe JSON: {error}")))?;
    let streams = value["streams"].as_array().ok_or_else(|| ffprobe_error("ffprobe returned no streams"))?;
    let video = streams
        .iter()
        .find(|stream| stream["codec_type"].as_str() == Some("video"))
        .ok_or_else(|| MediaError::NoVideoStream { path: path.display().to_string() })?;
    let rate = parse_fps(video).ok_or_else(|| ffprobe_error("ffprobe reported no usable frame rate"))?;
    let (mut width, mut height) =
        (number(video, "width").unwrap_or(0) as u32, number(video, "height").unwrap_or(0) as u32);
    if width == 0 || height == 0 {
        return Err(ffprobe_error(format!("ffprobe reported no picture size for {}", path.display())));
    }
    if quarter_turn(video) {
        std::mem::swap(&mut width, &mut height);
    }
    let duration_s = number_f64(&value["format"], "duration")
        .or_else(|| number_f64(video, "duration"))
        .filter(|duration| duration.is_finite() && *duration > 0.0)
        .unwrap_or(0.0);
    let codec = text(video, "codec_name").unwrap_or_default();
    let vp9_alpha = codec == "vp9" && tag(video, "alpha_mode").as_deref() == Some("1");
    Ok(SourceInfo {
        codec,
        width,
        height,
        rate,
        duration_s,
        frames: number(video, "nb_frames").filter(|frames| *frames > 0),
        has_audio: streams.iter().any(|stream| stream["codec_type"].as_str() == Some("audio")),
        vp9_alpha,
    })
}

/// Whether the picture is turned a quarter turn, which swaps its width and height. Read from the display
/// matrix, else from the `rotate` tag.
fn quarter_turn(stream: &Value) -> bool {
    let matrix = stream["side_data_list"].as_array().and_then(|list| {
        list.iter().find_map(|side| side["rotation"].as_i64().or_else(|| side["rotation"].as_str()?.parse().ok()))
    });
    let degrees = matrix.or_else(|| tag(stream, "rotate")?.parse().ok()).unwrap_or(0);
    degrees.rem_euclid(180) == 90
}

fn tag(stream: &Value, key: &str) -> Option<String> {
    stream["tags"][key].as_str().map(str::to_string)
}

/// The ffmpeg processes a render has running. The thread that runs the cancel clock kills them, which ends
/// any read blocked on one.
#[derive(Clone, Debug, Default)]
pub struct DecoderKill(Arc<Mutex<Running>>);

#[derive(Debug, Default)]
struct Running {
    last_id: u64,
    processes: Vec<(u64, FfmpegProcess)>,
}

impl DecoderKill {
    /// Kills every decoder running now. Safe from any thread; a decoder started afterwards needs another call.
    pub fn kill_all(&self) {
        for (_, process) in &lock(&self.0).processes {
            process.kill();
        }
    }

    /// How many decoders are running.
    pub fn running(&self) -> usize {
        lock(&self.0).processes.len()
    }

    fn register(&self, process: FfmpegProcess) -> u64 {
        let mut state = lock(&self.0);
        state.last_id += 1;
        let id = state.last_id;
        state.processes.push((id, process));
        id
    }

    fn unregister(&self, id: u64) {
        lock(&self.0).processes.retain(|(other, _)| *other != id);
    }
}

fn lock(mutex: &Mutex<Running>) -> MutexGuard<'_, Running> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// One ffmpeg process decoding a file forward from a frame.
struct Decoder {
    process: FfmpegProcess,
    stdout: Option<ChildStdout>,
    stderr: Option<JoinHandle<String>>,
    frame_len: usize,
    killer: DecoderKill,
    id: u64,
}

impl Decoder {
    /// Starts ffmpeg at frame `start`. The seek is a quarter frame early: frame `start` then sits a quarter frame
    /// after the seek point, where the fps filter rounds it onto the first grid point, and the frame before stays out.
    fn open(path: &Path, info: &SourceInfo, start: u64, killer: &DecoderKill) -> Result<Self, MediaError> {
        let binary = ffmpeg_binary();
        let mut command = Command::new(&binary);
        command
            .args(decode_arguments(path, info, start))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // As the encoder does: a terminal Ctrl-C reaches nsh-motion, which stops ffmpeg itself.
        #[cfg(unix)]
        command.process_group(0);
        #[cfg(windows)]
        command.creation_flags(CREATE_NEW_PROCESS_GROUP);
        let mut child = command.spawn().map_err(|error| {
            if error.kind() == ErrorKind::NotFound {
                MediaError::ffmpeg_not_found(&binary)
            } else {
                MediaError::io(format!("spawn {binary}"), error)
            }
        })?;
        let (Some(stdout), Some(stderr_pipe)) = (child.stdout.take(), child.stderr.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(MediaError::io("ffmpeg pipes", std::io::Error::other("ffmpeg's pipes were not created")));
        };
        let process = FfmpegProcess::new(child);
        // Drained on its own thread, so ffmpeg never blocks on a full stderr pipe.
        let stderr = thread::Builder::new().name("nsh-media-decode-stderr".into()).spawn(move || {
            let mut pipe = stderr_pipe;
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            String::from_utf8_lossy(&bytes).into_owned()
        });
        let stderr = match stderr {
            Ok(handle) => handle,
            Err(error) => {
                process.kill();
                let _ = process.wait(None);
                return Err(MediaError::io("spawn the ffmpeg stderr thread", error));
            }
        };
        let id = killer.register(process.clone());
        Ok(Self {
            process,
            stdout: Some(stdout),
            stderr: Some(stderr),
            frame_len: info.frame_size().rgba_len(),
            killer: killer.clone(),
            id,
        })
    }

    /// The next frame's bytes, or `None` once ffmpeg has ended its output. An ffmpeg that exits with an
    /// error is an error here, with its stderr.
    fn read(&mut self) -> Result<Option<Vec<u8>>, MediaError> {
        let Some(stdout) = self.stdout.as_mut() else {
            return Ok(None);
        };
        let mut data = vec![0; self.frame_len];
        match stdout.read_exact(&mut data) {
            Ok(()) => Ok(Some(data)),
            Err(error) if error.kind() == ErrorKind::UnexpectedEof => {
                self.finish()?;
                Ok(None)
            }
            Err(error) => Err(MediaError::io("reading ffmpeg's frames", error)),
        }
    }

    /// Waits for ffmpeg after its output ended, and fails when it exited with an error.
    fn finish(&mut self) -> Result<(), MediaError> {
        self.stdout = None;
        let status = self.process.wait(None).map_err(|error| MediaError::io("wait for ffmpeg", error))?;
        let stderr = self.stderr.take().and_then(|handle| handle.join().ok()).unwrap_or_default();
        if status.success() {
            Ok(())
        } else {
            Err(MediaError::FfmpegFailed { status: status.to_string(), stderr_tail: stderr_tail(&stderr) })
        }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        self.stdout = None;
        self.process.kill();
        let _ = self.process.wait(None);
        if let Some(handle) = self.stderr.take() {
            let _ = handle.join();
        }
        self.killer.unregister(self.id);
    }
}

/// The ffmpeg arguments that decode the video stream from frame `start` as RGBA at the clip's own frame rate.
fn decode_arguments(path: &Path, info: &SourceInfo, start: u64) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["-v".into(), "error".into()];
    if start > 0 {
        let seconds = ((start as f64 - 0.25) / info.rate.as_f64()).max(0.0);
        args.push("-ss".into());
        args.push(format!("{seconds:.6}").into());
    }
    if info.vp9_alpha {
        args.extend(["-c:v", "libvpx-vp9"].map(OsString::from));
    }
    args.push("-i".into());
    args.push(path.as_os_str().to_owned());
    args.push("-map".into());
    args.push("0:v:0".into());
    args.push("-vf".into());
    args.push(format!("fps={}", info.rate.as_arg()).into());
    args.extend(["-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"].map(OsString::from));
    args
}

/// One decoder and the frame it read last.
struct Reader {
    decoder: Option<Decoder>,
    /// The index of the next frame the decoder outputs.
    next: u64,
    /// The last frame read, with its index.
    held: Option<(u64, Arc<Frame>)>,
    /// When this reader was last used, for choosing the one to replace.
    used: u64,
}

/// A video file read frame by frame. The picture of frame `n` is the same whichever decoder reads it, so a
/// render gives the same frames whatever it read before.
pub struct VideoSource {
    path: PathBuf,
    info: SourceInfo,
    killer: DecoderKill,
    /// The frame count, once known: stated by the stream, or found when a decoder reached the end.
    end: Option<u64>,
    readers: Vec<Reader>,
    clock: u64,
}

impl VideoSource {
    /// Probes `path`. No decoder starts until a frame is read.
    pub fn open(path: &Path, killer: &DecoderKill) -> Result<Self, MediaError> {
        let info = probe_source(path)?;
        let end = info.estimated_frames();
        Ok(Self { path: path.to_path_buf(), info, killer: killer.clone(), end, readers: Vec::new(), clock: 0 })
    }

    /// What ffprobe reported about the file.
    pub fn info(&self) -> &SourceInfo {
        &self.info
    }

    /// The index of the frame shown at `seconds` into the clip: `floor(seconds * rate)`, with a tolerance so
    /// that a time an ulp under a frame's start still shows that frame.
    pub fn frame_index(&self, seconds: f64) -> u64 {
        (seconds.max(0.0) * self.info.rate.as_f64() + 1e-6).floor() as u64
    }

    /// The picture of frame `index`. Past the last frame it is the last frame's.
    pub fn frame(&mut self, index: u64) -> Result<Arc<Frame>, MediaError> {
        let index = match self.end {
            Some(end) => index.min(end.saturating_sub(1)),
            None => index,
        };
        let slot = self.reader_for(index);
        self.clock += 1;
        self.readers[slot].used = self.clock;
        if let Some((at, frame)) = &self.readers[slot].held
            && *at == index
        {
            return Ok(Arc::clone(frame));
        }
        if self.needs_restart(slot, index) {
            self.restart(slot, index)?;
        }
        if let Some(frame) = self.read_to(slot, index)? {
            return Ok(frame);
        }
        // The decoder ended before `index`: hold the last frame it read.
        if let Some((_, frame)) = self.readers[slot].held.clone() {
            return Ok(frame);
        }
        self.frame_after_empty_seek(slot, index)
    }

    /// The reader to use for `index`: the one whose last frame is nearest at or before it, else a new reader,
    /// else the least recently used one.
    fn reader_for(&mut self, index: u64) -> usize {
        let nearest = self
            .readers
            .iter()
            .enumerate()
            .filter_map(|(slot, reader)| reader.held.as_ref().filter(|(at, _)| *at <= index).map(|(at, _)| (*at, slot)))
            .max();
        if let Some((_, slot)) = nearest {
            return slot;
        }
        if self.readers.len() < READERS_PER_FILE {
            self.readers.push(Reader { decoder: None, next: 0, held: None, used: 0 });
            return self.readers.len() - 1;
        }
        self.readers.iter().enumerate().min_by_key(|(_, reader)| reader.used).map_or(0, |(slot, _)| slot)
    }

    fn needs_restart(&self, slot: usize, index: u64) -> bool {
        let reader = &self.readers[slot];
        let ahead = (AHEAD_LIMIT_S * self.info.rate.as_f64()).ceil() as u64;
        reader.decoder.is_none()
            || match &reader.held {
                None => true,
                Some((at, _)) => index < *at || index - *at > ahead,
            }
    }

    /// Starts the reader's decoder at `index`; the one it replaces is killed and reaped first.
    fn restart(&mut self, slot: usize, index: u64) -> Result<(), MediaError> {
        let reader = &mut self.readers[slot];
        reader.decoder = None;
        reader.held = None;
        reader.next = index;
        reader.decoder = Some(Decoder::open(&self.path, &self.info, index, &self.killer)?);
        Ok(())
    }

    /// Reads forward until frame `index`; `None` when the decoder ends first.
    fn read_to(&mut self, slot: usize, index: u64) -> Result<Option<Arc<Frame>>, MediaError> {
        while let Some((at, frame)) = self.read_next(slot)? {
            if at == index {
                return Ok(Some(frame));
            }
        }
        Ok(None)
    }

    /// Reads the reader's next frame, or `None` when its decoder has ended.
    fn read_next(&mut self, slot: usize) -> Result<Option<(u64, Arc<Frame>)>, MediaError> {
        let size = self.info.frame_size();
        let reader = &mut self.readers[slot];
        let Some(decoder) = reader.decoder.as_mut() else {
            return Ok(None);
        };
        match decoder.read()? {
            Some(data) => {
                let at = reader.next;
                reader.next += 1;
                let frame = Arc::new(Frame::new(size, data)?);
                reader.held = Some((at, Arc::clone(&frame)));
                Ok(Some((at, frame)))
            }
            None => {
                reader.decoder = None;
                // Only a decoder that produced frames tells where the clip ends; one that produced none
                // after a seek does not (see frame_after_empty_seek).
                if reader.held.is_some() {
                    self.end = Some(reader.next);
                }
                Ok(None)
            }
        }
    }

    /// A seek that produced no frame lies past the end, or the clip has none. Frame 0 says which: it is read
    /// from the start to find the clip's end, then the last frame is returned.
    fn frame_after_empty_seek(&mut self, slot: usize, index: u64) -> Result<Arc<Frame>, MediaError> {
        if index == 0 {
            return Err(MediaError::FfmpegFailed {
                status: "no frames".into(),
                stderr_tail: format!("ffmpeg produced no frame from {}", self.path.display()),
            });
        }
        self.restart(slot, 0)?;
        while self.read_next(slot)?.is_some() {}
        let end = self.end.unwrap_or(0);
        if index < end {
            // The seek was wrong about the end: read the frame it asked for.
            self.restart(slot, index)?;
            if let Some(frame) = self.read_to(slot, index)? {
                return Ok(frame);
            }
        }
        match self.readers[slot].held.clone() {
            Some((_, frame)) => Ok(frame),
            None => Err(MediaError::FfmpegFailed {
                status: "no frames".into(),
                stderr_tail: format!("ffmpeg produced no frame from {}", self.path.display()),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIDEO: &str = r#"{
        "streams": [
            { "codec_name": "h264", "codec_type": "video", "width": 320, "height": 240,
              "avg_frame_rate": "30000/1001", "nb_frames": "90",
              "side_data_list": [{ "side_data_type": "Display Matrix", "rotation": -90 }] },
            { "codec_name": "aac", "codec_type": "audio" }
        ],
        "format": { "duration": "3.003000" }
    }"#;

    #[test]
    fn parses_the_stream_and_turns_the_picture_by_its_rotation() {
        let info = parse_source(VIDEO.as_bytes(), Path::new("clip.mp4")).unwrap();
        assert_eq!((info.width, info.height), (240, 320), "a quarter turn swaps the picture's sides");
        assert_eq!(info.rate, Fps::new(30_000, 1001));
        assert_eq!(info.frames, Some(90));
        assert!(info.has_audio);
        assert!(!info.vp9_alpha);
        assert_eq!(info.duration_s, 3.003);
    }

    #[test]
    fn a_stream_without_video_is_a_typed_error_that_names_the_file() {
        let json = br#"{ "streams": [{ "codec_type": "audio" }], "format": {} }"#;
        let error = parse_source(json, Path::new("/media/voice.m4a")).unwrap_err();
        assert_eq!(error.code(), crate::code::NO_VIDEO_STREAM);
        assert!(error.to_string().contains("/media/voice.m4a has no video stream"), "{error}");
    }

    #[test]
    fn vp9_alpha_is_read_from_the_stream_tag() {
        let json = br#"{ "streams": [{ "codec_name": "vp9", "codec_type": "video", "width": 2, "height": 2,
            "avg_frame_rate": "30/1", "tags": { "alpha_mode": "1" } }], "format": {} }"#;
        let info = parse_source(json, Path::new("clip.webm")).unwrap();
        assert!(info.vp9_alpha);
        assert_eq!(info.frames, None);
        assert_eq!(info.estimated_frames(), None, "no duration and no count: the end is found by reading");
    }

    #[test]
    fn the_frame_index_floors_the_time_at_the_clip_rate() {
        let source = VideoSource {
            path: PathBuf::new(),
            info: SourceInfo {
                codec: "h264".into(),
                width: 2,
                height: 2,
                rate: Fps::new(24, 1),
                duration_s: 1.0,
                frames: Some(24),
                has_audio: false,
                vp9_alpha: false,
            },
            killer: DecoderKill::default(),
            end: Some(24),
            readers: Vec::new(),
            clock: 0,
        };
        assert_eq!(source.frame_index(0.0), 0);
        assert_eq!(source.frame_index(1.0 / 24.0), 1);
        assert_eq!(source.frame_index(1.0 / 24.0 - 1e-9), 1, "a time a hair under a frame's start shows that frame");
        assert_eq!(source.frame_index(-3.0), 0, "a negative time shows the first frame");
    }
}
