//! Frame-accurate reads from a video file. ffprobe lists the presentation time of every frame, and frame `k` is
//! the `k`-th of them: the file's own timeline, as a player plays it, so a variable frame rate keeps its timing.
//! ffmpeg seeks to the midpoint before frame `k`, reads on until `k` and no further. Seeking and reading forward
//! give the same picture, so the output never depends on which decoder read a frame before.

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
    FrameSize, MediaError,
    ffmpeg::{FfmpegProcess, ffmpeg_binary},
    probe::{ffprobe_binary, ffprobe_error, number, number_f64, text},
    util::stderr_tail,
};

/// A read this far (in seconds of the file's timeline) ahead of a decoder's last frame restarts it at the frame.
const AHEAD_LIMIT_S: f64 = 2.0;
/// A decoder no pass has used for this many passes is ended.
const IDLE_PASSES: u64 = 30;
/// The stderr a decoder keeps: its last 64 KiB, where ffmpeg's error is.
const STDERR_LIMIT: usize = 64 * 1024;

#[cfg(windows)]
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

/// What ffprobe reports about a video file, as decoding needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceInfo {
    /// The codec as ffprobe names it, such as `h264` or `vp9`.
    pub codec: String,
    /// The picture's width as ffmpeg outputs it: after rotation, and stretched by a sample aspect ratio.
    pub width: u32,
    /// The picture's height as ffmpeg outputs it.
    pub height: u32,
    /// The presentation time of each frame, in seconds on the file's timeline, in order. Frame `k` shows until
    /// `pts[k + 1]`. Packets flagged as discarded (an edit list's pre-roll) are left out.
    pub pts: Vec<f64>,
    /// Where the file's timeline starts. ffmpeg's `-ss` counts from here.
    pub start_time: f64,
    /// Whether the file has an audio stream.
    pub has_audio: bool,
    /// VP9 with an alpha plane. ffmpeg's native decoder drops that plane, so decoding uses libvpx-vp9.
    pub vp9_alpha: bool,
    /// Untagged at 720 lines or more: decoded with BT.709, as players decode it.
    pub untagged_hd: bool,
    /// The width the picture is stretched to, when it has a sample aspect ratio other than 1:1 and is not rotated.
    pub stretched_width: Option<u32>,
}

impl SourceInfo {
    /// The number of frames: the length of `pts`.
    pub fn frames(&self) -> usize {
        self.pts.len()
    }

    /// The index of the frame shown at `seconds` on the file's timeline: the last frame that has started by then.
    /// A time before the first frame shows the first frame.
    pub fn frame_index(&self, seconds: f64) -> usize {
        let at = seconds + 1e-6;
        self.pts.partition_point(|pts| *pts <= at).saturating_sub(1)
    }
}

/// Describes a video file with ffprobe: its size, its audio, and the time of every frame.
pub fn probe_source(path: &Path) -> Result<SourceInfo, MediaError> {
    std::fs::metadata(path).map_err(|error| MediaError::io(format!("reading {}", path.display()), error))?;
    let json = ffprobe(path, &["-show_streams", "-show_format", "-of", "json"])?;
    let value: Value =
        serde_json::from_slice(&json).map_err(|error| ffprobe_error(format!("invalid ffprobe JSON: {error}")))?;
    let streams = value["streams"].as_array().ok_or_else(|| ffprobe_error("ffprobe returned no streams"))?;
    let video = streams
        .iter()
        .find(|stream| stream["codec_type"].as_str() == Some("video"))
        .ok_or_else(|| MediaError::NoVideoStream { path: path.display().to_string() })?;
    let (stored_width, stored_height) =
        (number(video, "width").unwrap_or(0) as u32, number(video, "height").unwrap_or(0) as u32);
    if stored_width == 0 || stored_height == 0 {
        return Err(ffprobe_error(format!("ffprobe reported no picture size for {}", path.display())));
    }
    let rotated = quarter_turn(video);
    let sar = sample_aspect_ratio(video);
    let stretched_width = (!rotated && (sar - 1.0).abs() > 1e-9)
        .then(|| (f64::from(stored_width) * sar).round() as u32)
        .filter(|width| *width > 0 && *width != stored_width);
    let (width, height) = match (rotated, stretched_width) {
        (true, _) => (stored_height, stored_width),
        (false, Some(width)) => (width, stored_height),
        (false, None) => (stored_width, stored_height),
    };
    let untagged = matches!(video["color_space"].as_str(), None | Some("unknown") | Some("unspecified"));
    let times = frame_times(path)?;
    let codec = text(video, "codec_name").unwrap_or_default();
    let vp9_alpha = codec == "vp9" && tag(video, "alpha_mode").as_deref() == Some("1");
    Ok(SourceInfo {
        codec,
        width,
        height,
        pts: times,
        start_time: number_f64(&value["format"], "start_time").filter(|start| start.is_finite()).unwrap_or(0.0),
        has_audio: streams.iter().any(|stream| stream["codec_type"].as_str() == Some("audio")),
        vp9_alpha,
        untagged_hd: untagged && height >= 720,
        stretched_width,
    })
}

/// The presentation time of every video packet, in order. Packets without a time, and those flagged as discarded,
/// are not frames a player shows.
fn frame_times(path: &Path) -> Result<Vec<f64>, MediaError> {
    let listing =
        ffprobe(path, &["-select_streams", "v:0", "-show_entries", "packet=pts_time,flags", "-of", "csv=p=0"])?;
    let mut times: Vec<f64> = String::from_utf8_lossy(&listing)
        .lines()
        .filter_map(|line| {
            let (pts, flags) = line.split_once(',')?;
            if flags.contains('D') {
                return None;
            }
            pts.trim().parse::<f64>().ok().filter(|time| time.is_finite())
        })
        .collect();
    times.sort_by(f64::total_cmp);
    if times.is_empty() {
        return Err(ffprobe_error(format!("{} has no frame times", path.display())));
    }
    Ok(times)
}

fn ffprobe(path: &Path, args: &[&str]) -> Result<Vec<u8>, MediaError> {
    let binary = ffprobe_binary();
    let output = Command::new(&binary).args(["-v", "error"]).args(args).arg(path).output().map_err(|error| {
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
    Ok(output.stdout)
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

/// The sample aspect ratio as a factor; 1 when the stream states none.
fn sample_aspect_ratio(stream: &Value) -> f64 {
    stream["sample_aspect_ratio"]
        .as_str()
        .and_then(|sar| sar.split_once(':'))
        .and_then(|(num, den)| Some(num.parse::<f64>().ok()? / den.parse::<f64>().ok()?))
        .filter(|sar| sar.is_finite() && *sar > 0.0)
        .unwrap_or(1.0)
}

fn tag(stream: &Value, key: &str) -> Option<String> {
    stream["tags"][key].as_str().map(str::to_string)
}

/// A probed video file, read by `Decoders`.
#[derive(Clone, Debug)]
pub struct VideoSource {
    path: PathBuf,
    info: Arc<SourceInfo>,
}

impl VideoSource {
    /// Probes `path`. No decoder starts until a frame is read.
    pub fn open(path: &Path) -> Result<Self, MediaError> {
        Ok(Self { path: path.to_path_buf(), info: Arc::new(probe_source(path)?) })
    }

    /// The file this source reads.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What ffprobe reported about the file.
    pub fn info(&self) -> &SourceInfo {
        &self.info
    }

    /// The index of the frame shown at `seconds` on the file's timeline.
    pub fn frame_index(&self, seconds: f64) -> usize {
        self.info.frame_index(seconds)
    }

    /// The seek that starts a decoder at frame `k`, in the seconds `-ss` takes: the midpoint before frame `k`,
    /// on the file's timeline. `None` when reading from the start reaches it, with no seek.
    fn seek_for(&self, k: usize) -> Option<f64> {
        if k == 0 {
            return None;
        }
        let pts = &self.info.pts;
        // `-ss` counts from the start of the timeline, so the file's start time is taken off.
        let seconds = (pts[k - 1] + pts[k]) / 2.0 - self.info.start_time;
        (seconds > 0.0).then_some(seconds)
    }

    /// The `-vf` chain: BT.709 for untagged HD, and the stretch of a sample aspect ratio.
    fn filter(&self) -> Option<String> {
        let mut filters = Vec::new();
        if self.info.untagged_hd {
            filters.push("scale=in_color_matrix=bt709:in_range=tv:flags=accurate_rnd+full_chroma_int".to_string());
        }
        if let Some(width) = self.info.stretched_width {
            filters.push(format!("scale={width}:{}", self.info.height));
        }
        (!filters.is_empty()).then(|| filters.join(","))
    }
}

/// One frame's straight RGBA pixels. The bytes are shared: a picture held by a decoder and drawn by a render is
/// one allocation.
#[derive(Clone, Debug)]
pub struct Picture {
    width: u32,
    height: u32,
    rgba: Arc<Vec<u8>>,
}

impl Picture {
    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The `width * height * 4` bytes, shared with every clone of the picture.
    pub fn rgba(&self) -> &Arc<Vec<u8>> {
        &self.rgba
    }
}

/// The decoders a render has running. The thread that runs the cancel clock kills them, which ends any read
/// blocked on one.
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
    killer: DecoderKill,
    id: u64,
}

impl Decoder {
    fn open(source: &VideoSource, k: usize, killer: &DecoderKill) -> Result<Self, MediaError> {
        let binary = ffmpeg_binary();
        let mut command = Command::new(&binary);
        command
            .args(decode_arguments(source, source.seek_for(k)))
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
        // Drained on its own thread, so ffmpeg never blocks on a full stderr pipe. Only the end is kept.
        let stderr = thread::Builder::new().name("nsh-media-decode-stderr".into()).spawn(move || {
            let mut pipe = stderr_pipe;
            let mut kept = Vec::new();
            let mut chunk = [0u8; 8192];
            while let Ok(read) = pipe.read(&mut chunk) {
                if read == 0 {
                    break;
                }
                kept.extend_from_slice(&chunk[..read]);
                if kept.len() > STDERR_LIMIT {
                    kept.drain(..kept.len() - STDERR_LIMIT);
                }
            }
            String::from_utf8_lossy(&kept).into_owned()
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
        Ok(Self { process, stdout: Some(stdout), stderr: Some(stderr), killer: killer.clone(), id })
    }

    /// Fills `buf` with the next frame's bytes. `false` once ffmpeg has ended its output; ffmpeg exiting with an
    /// error is an error here, with its stderr.
    fn read_into(&mut self, buf: &mut [u8]) -> Result<bool, MediaError> {
        let Some(stdout) = self.stdout.as_mut() else {
            return Ok(false);
        };
        match stdout.read_exact(buf) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == ErrorKind::UnexpectedEof => {
                self.finish()?;
                Ok(false)
            }
            Err(error) => Err(MediaError::io("reading ffmpeg's frames", error)),
        }
    }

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

/// The ffmpeg arguments that decode the video stream as RGBA, one frame per frame of the file, from `start`.
fn decode_arguments(source: &VideoSource, start: Option<f64>) -> Vec<OsString> {
    let info = source.info();
    let mut args: Vec<OsString> = vec!["-v".into(), "error".into()];
    if let Some(seconds) = start {
        args.push("-ss".into());
        args.push(format!("{seconds:.6}").into());
    }
    if info.vp9_alpha {
        args.extend(["-c:v", "libvpx-vp9"].map(OsString::from));
    }
    args.push("-i".into());
    args.push(source.path().as_os_str().to_owned());
    args.extend(["-map", "0:v:0", "-fps_mode", "passthrough"].map(OsString::from));
    if let Some(filter) = source.filter() {
        args.push("-vf".into());
        args.push(filter.into());
    }
    args.extend(["-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"].map(OsString::from));
    args
}

/// One decoder and the frame it read last.
struct Reader {
    source: VideoSource,
    decoder: Option<Decoder>,
    /// The index of the frame the decoder outputs next.
    next: usize,
    /// The last frame kept, with its index.
    held: Option<(usize, Picture)>,
    /// The buffer frames are read into while they are skipped, so a skipped frame costs no allocation.
    scratch: Vec<u8>,
    /// The pass and the call that last used the reader, for ending idle decoders and for the least recently used.
    pass: u64,
    stamp: u64,
}

/// The decoders of a render: at most `limit` ffmpeg processes at once, over all files. A frame is read from the
/// reader whose last frame is nearest before it, and a reader is replaced by the least recently used one.
pub struct Decoders {
    killer: DecoderKill,
    limit: usize,
    readers: Vec<Reader>,
    stamp: u64,
    pass: u64,
}

impl Decoders {
    /// A pool that runs at most `limit` decoders; `killer` lists them for the render's cancel.
    pub fn new(killer: DecoderKill, limit: usize) -> Self {
        Self { killer, limit: limit.max(1), readers: Vec::new(), stamp: 0, pass: 0 }
    }

    /// The list of running decoders the render's cancel kills.
    pub fn killer(&self) -> DecoderKill {
        self.killer.clone()
    }

    /// Frame `k` of `source`. Past the last frame it is the last frame.
    pub fn frame(&mut self, source: &VideoSource, k: usize) -> Result<Picture, MediaError> {
        let k = k.min(source.info().frames().saturating_sub(1));
        self.stamp += 1;
        let slot = self.slot_for(source, k);
        self.readers[slot].stamp = self.stamp;
        self.readers[slot].pass = self.pass;
        if let Some((at, picture)) = &self.readers[slot].held
            && *at == k
        {
            return Ok(picture.clone());
        }
        if self.needs_restart(slot, source, k) {
            self.restart(slot, source, k)?;
        }
        if let Some(picture) = self.advance(slot, k)? {
            return Ok(picture);
        }
        // ffmpeg ended before frame `k`: the last frame it gave is held.
        match self.readers[slot].held.clone() {
            Some((_, picture)) => Ok(picture),
            None => Err(MediaError::FfmpegFailed {
                status: "no frames".into(),
                stderr_tail: format!("ffmpeg produced no frame from {}", source.path().display()),
            }),
        }
    }

    /// Ends the decoders of `path`, for a file that changed on disk.
    pub fn forget(&mut self, path: &Path) {
        self.readers.retain(|reader| reader.source.path() != path);
    }

    /// Marks the end of a pass (one frame of the composition). Decoders no pass has used for `IDLE_PASSES` are ended.
    pub fn end_pass(&mut self) {
        self.pass += 1;
        let pass = self.pass;
        self.readers.retain(|reader| pass.saturating_sub(reader.pass) <= IDLE_PASSES);
    }

    fn live(&self) -> usize {
        self.readers.iter().filter(|reader| reader.decoder.is_some()).count()
    }

    /// The reader for frame `k`: the one whose last frame is nearest before it, within the ahead limit; else the
    /// one a backward move (a loop's wrap) left; else a reader below the limit; else the least recently used.
    fn slot_for(&mut self, source: &VideoSource, k: usize) -> usize {
        let pts = &source.info().pts;
        let near = self
            .readers
            .iter()
            .enumerate()
            .filter(|(_, reader)| reader.source.path() == source.path())
            .filter_map(|(slot, reader)| reader.held.as_ref().map(|(at, _)| (*at, slot)))
            .filter(|(at, _)| *at <= k && pts[k] - pts[*at] <= AHEAD_LIMIT_S)
            .max();
        if let Some((_, slot)) = near {
            return slot;
        }
        let last_used = self
            .readers
            .iter()
            .enumerate()
            .filter(|(_, reader)| reader.source.path() == source.path())
            .max_by_key(|(_, reader)| reader.stamp)
            .map(|(slot, reader)| (slot, reader.held.as_ref().map(|(at, _)| *at)));
        if let Some((slot, Some(at))) = last_used
            && at > k
        {
            return slot;
        }
        if self.live() < self.limit {
            if let Some(slot) = self.readers.iter().position(|reader| reader.decoder.is_none()) {
                return slot;
            }
            self.readers.push(Reader {
                source: source.clone(),
                decoder: None,
                next: 0,
                held: None,
                scratch: Vec::new(),
                pass: self.pass,
                stamp: 0,
            });
            return self.readers.len() - 1;
        }
        self.readers.iter().enumerate().min_by_key(|(_, reader)| reader.stamp).map_or(0, |(slot, _)| slot)
    }

    fn needs_restart(&self, slot: usize, source: &VideoSource, k: usize) -> bool {
        let reader = &self.readers[slot];
        let pts = &source.info().pts;
        reader.decoder.is_none()
            || reader.source.path() != source.path()
            || match &reader.held {
                None => true,
                Some((at, _)) => k < *at || pts[k] - pts[*at] > AHEAD_LIMIT_S,
            }
    }

    /// Starts the reader's decoder at frame `k`. The decoder it replaces is killed and reaped first.
    fn restart(&mut self, slot: usize, source: &VideoSource, k: usize) -> Result<(), MediaError> {
        let reader = &mut self.readers[slot];
        reader.decoder = None;
        reader.held = None;
        reader.source = source.clone();
        // Without a seek the decoder starts at frame 0 and reads on to `k`.
        reader.next = if source.seek_for(k).is_some() { k } else { 0 };
        reader.decoder = Some(Decoder::open(source, k, &self.killer)?);
        Ok(())
    }

    /// Reads the reader forward to frame `target`. `None` when ffmpeg ends first.
    fn advance(&mut self, slot: usize, target: usize) -> Result<Option<Picture>, MediaError> {
        let reader = &mut self.readers[slot];
        let (width, height) = (reader.source.info().width, reader.source.info().height);
        let frame_len = FrameSize::new(width, height).rgba_len();
        loop {
            let Some(decoder) = reader.decoder.as_mut() else {
                return Ok(None);
            };
            let index = reader.next;
            let keep = index == target;
            let mut buffer = if keep { vec![0; frame_len] } else { std::mem::take(&mut reader.scratch) };
            buffer.resize(frame_len, 0);
            if !decoder.read_into(&mut buffer)? {
                reader.decoder = None;
                return Ok(None);
            }
            reader.next += 1;
            if keep {
                let picture = Picture { width, height, rgba: Arc::new(buffer) };
                reader.held = Some((index, picture.clone()));
                return Ok(Some(picture));
            }
            reader.scratch = buffer;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIDEO: &str = r#"{
        "streams": [
            { "codec_name": "h264", "codec_type": "video", "width": 320, "height": 240,
              "side_data_list": [{ "side_data_type": "Display Matrix", "rotation": -90 }] },
            { "codec_name": "aac", "codec_type": "audio" }
        ],
        "format": { "start_time": "0.500000" }
    }"#;

    #[test]
    fn a_quarter_turn_swaps_the_picture_sides_and_audio_is_seen() {
        let value: Value = serde_json::from_str(VIDEO).unwrap();
        let video = &value["streams"][0];
        assert!(quarter_turn(video));
        assert_eq!(sample_aspect_ratio(video), 1.0, "a stream with no sample aspect ratio is square");
        assert_eq!(number_f64(&value["format"], "start_time"), Some(0.5));
    }

    #[test]
    fn a_sample_aspect_ratio_is_read_as_a_factor() {
        let stream: Value = serde_json::from_str(r#"{ "sample_aspect_ratio": "4:3" }"#).unwrap();
        assert!((sample_aspect_ratio(&stream) - 4.0 / 3.0).abs() < 1e-12);
        let unknown: Value = serde_json::from_str(r#"{ "sample_aspect_ratio": "N/A" }"#).unwrap();
        assert_eq!(sample_aspect_ratio(&unknown), 1.0);
    }

    fn source(pts: Vec<f64>, start_time: f64) -> VideoSource {
        VideoSource {
            path: PathBuf::from("clip.mov"),
            info: Arc::new(SourceInfo {
                codec: "qtrle".into(),
                width: 2,
                height: 2,
                pts,
                start_time,
                has_audio: false,
                vp9_alpha: false,
                untagged_hd: false,
                stretched_width: None,
            }),
        }
    }

    #[test]
    fn the_frame_shown_at_a_time_is_the_last_one_that_has_started() {
        // Frame 1 comes late, so frame 0 is held over the gap.
        let source = source(vec![0.0, 0.5, 0.6, 1.0], 0.0);
        let info = source.info();
        assert_eq!(info.frame_index(-3.0), 0, "a time before the first frame shows the first");
        assert_eq!(info.frame_index(0.4), 0);
        assert_eq!(info.frame_index(0.5), 1, "a frame shows from its own time on");
        assert_eq!(info.frame_index(0.5 - 1e-7), 1, "a time a hair under a frame's start shows that frame");
        assert_eq!(info.frame_index(9.0), 3, "past the last frame shows the last");
    }

    #[test]
    fn a_seek_is_the_midpoint_before_the_frame_on_the_file_timeline() {
        let clip = source(vec![0.5, 0.6, 0.7, 0.9], 0.5);
        assert_eq!(clip.seek_for(0), None, "frame 0 needs no seek");
        // The midpoint of 0.6 and 0.7 is 0.65 on the file's timeline, and -ss counts from 0.5.
        assert!((clip.seek_for(2).unwrap() - 0.15).abs() < 1e-9);
        let early = source(vec![0.0, 0.1], 0.5);
        assert_eq!(early.seek_for(1), None, "a midpoint before the start reads from the start");
    }

    #[test]
    fn untagged_hd_adds_the_bt709_matrix_and_sar_stretches_the_width() {
        let mut source = source(vec![0.0], 0.0);
        assert_eq!(source.filter(), None);
        let info = Arc::make_mut(&mut source.info);
        info.untagged_hd = true;
        info.stretched_width = Some(4);
        let filter = source.filter().unwrap();
        assert!(filter.starts_with("scale=in_color_matrix=bt709:in_range=tv"), "{filter}");
        assert!(filter.ends_with("scale=4:2"), "{filter}");
    }
}
