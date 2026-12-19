//! Frame-accurate reads from a video file. The presentation time of every frame comes from ffprobe, and frame `k` is
//! the `k`-th of them: the file's own timeline, as a player plays it, so a variable frame rate keeps its timing.
//! A decoder starts at a keyframe before frame `k` (see `SourceInfo::decode_start`) and reads on to `k`. Seeking and
//! reading forward give the same picture, so the output never depends on which decoder read a frame before.

#[cfg(unix)]
use std::os::unix::process::CommandExt;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    collections::VecDeque,
    ffi::OsString,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    process::{ChildStdout, Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread::{self, JoinHandle},
};

use serde_json::Value;

use crate::{
    BufferPool, FrameSize, MediaError,
    ffmpeg::{FfmpegProcess, ffmpeg_binary},
    probe::{ffprobe_binary, ffprobe_error, number, number_f64, parse_fps, text},
    util::stderr_tail,
};

/// A read this far (in seconds of the file's timeline) ahead of a decoder's last frame restarts it at the frame.
const AHEAD_LIMIT_S: f64 = 2.0;
/// A decoder no pass has used for this many passes is ended.
const IDLE_PASSES: u64 = 30;
/// The stderr a process keeps: its last 64 KiB, where the error is.
const STDERR_LIMIT: usize = 64 * 1024;
/// How many frames a decoder may read past a keyframe to reach a frame, before it starts at the nearer keyframe.
const MAX_LEAD_FRAMES: usize = 600;
const READ_AHEAD: usize = 6;
const READ_AHEAD_BYTES: usize = 32 * 1024 * 1024;
const WINDOW_BYTES: usize = 32 * 1024 * 1024;
const BACKWARD_WINDOW_BYTES: usize = 256 * 1024 * 1024;
const BACKWARD_STEP: usize = 2;
const MIN_WINDOW: usize = 1;
const MAX_WINDOW: usize = 256;
/// The most decoders a pool runs when every one of them was used in the current pass: beyond the pool's limit, a
/// frame that is needed now is not evicted.
pub const HARD_DECODER_CAP: usize = 24;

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
    /// The stream's index in the file: ffmpeg maps it as `0:<stream>`.
    pub stream: u64,
    /// The presentation time of each frame, in seconds on the file's timeline, in order. Frame `k` shows until
    /// `pts[k + 1]`. Packets flagged as discarded (an edit list's pre-roll) are left out.
    pub pts: Vec<f64>,
    /// The indices of the keyframes, in order.
    pub keys: Vec<usize>,
    pub last_duration: Option<f64>,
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

    pub fn duration(&self) -> Option<f64> {
        let last = *self.pts.last()?;
        let held = match self.last_duration.filter(|held| *held > 0.0) {
            Some(held) => held,
            None => last - self.pts[self.pts.len().checked_sub(2)?],
        };
        Some(last + held)
    }

    /// The index of the frame shown at `seconds` on the file's timeline: the last frame that has started by then.
    /// A time before the first frame shows the first frame.
    pub fn frame_index(&self, seconds: f64) -> usize {
        let at = seconds + 1e-6;
        self.pts.partition_point(|pts| *pts <= at).saturating_sub(1)
    }

    /// The frame a decoder starts at to show frame `k`. Its leading frames (B-frames shown before a keyframe but
    /// coded after it, with references in the GOP before) decode correctly only from the keyframe before the last
    /// keyframe at or before `k`, so that is the start, unless it is more than `MAX_LEAD_FRAMES` frames behind `k`:
    /// then the last keyframe is. A file with no keyframe flags, or where every frame is a keyframe, starts at `k`.
    pub fn decode_start(&self, k: usize) -> usize {
        if self.keys.is_empty() || self.keys.len() == self.frames() {
            return k;
        }
        let at_or_before = self.keys.partition_point(|key| *key <= k);
        let Some(last) = at_or_before.checked_sub(1).map(|index| self.keys[index]) else {
            return 0;
        };
        let before = at_or_before.checked_sub(2).map_or(0, |index| self.keys[index]);
        if k - before > MAX_LEAD_FRAMES { last } else { before }
    }
}

/// Describes a video file: its size, its audio, and the time and kind of every frame. ffprobe runs as a child that
/// `killer` lists, so a cancel ends a probe that reads a whole file.
pub fn probe_source(path: &Path, killer: &DecoderKill) -> Result<SourceInfo, MediaError> {
    let generation = killer.generation();
    std::fs::metadata(path).map_err(|error| MediaError::io(format!("reading {}", path.display()), error))?;
    let json = ffprobe(path, &["-show_streams", "-show_format", "-of", "json"], killer, generation)?;
    let value: Value =
        serde_json::from_slice(&json).map_err(|error| ffprobe_error(format!("invalid ffprobe JSON: {error}")))?;
    let streams = value["streams"].as_array().ok_or_else(|| ffprobe_error("ffprobe returned no streams"))?;
    // Cover art is a video stream with `attached_pic`: it is no moving picture.
    let video = streams
        .iter()
        .find(|stream| {
            stream["codec_type"].as_str() == Some("video") && stream["disposition"]["attached_pic"].as_i64() != Some(1)
        })
        .ok_or_else(|| MediaError::NoVideoStream { path: path.display().to_string() })?;
    let stream = number(video, "index").ok_or_else(|| ffprobe_error("ffprobe gave a video stream no index"))?;
    let (stored_width, stored_height) =
        (number(video, "width").unwrap_or(0) as u32, number(video, "height").unwrap_or(0) as u32);
    if stored_width == 0 || stored_height == 0 {
        let hint = match path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("webp")) {
            true => "; an animated WebP needs an ffmpeg with the webp_anim decoder",
            false => "",
        };
        return Err(ffprobe_error(format!("ffprobe reported no picture size for {}{hint}", path.display())));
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
    let step = parse_fps(video).map_or(0.0, |fps| 1.0 / fps.as_f64());
    let (times, keys, last_duration) = frame_times(path, stream, step, killer, generation)?;
    let codec = text(video, "codec_name").unwrap_or_default();
    let vp9_alpha = codec == "vp9" && tag(video, "alpha_mode").as_deref() == Some("1");
    Ok(SourceInfo {
        codec,
        width,
        height,
        stream,
        pts: times,
        keys,
        last_duration,
        start_time: number_f64(&value["format"], "start_time").filter(|start| start.is_finite()).unwrap_or(0.0),
        has_audio: streams.iter().any(|stream| stream["codec_type"].as_str() == Some("audio")),
        vp9_alpha,
        untagged_hd: untagged && height >= 720,
        stretched_width,
    })
}

type FrameTimes = (Vec<f64>, Vec<usize>, Option<f64>);

/// The presentation time and keyframe flag of every frame of `stream`, in presentation order.
///
/// Packets carry a presentation time in the containers that have one. When any packet lacks it, the times come from
/// the decoder instead (`best_effort_timestamp_time`): decode times (dts) are the decode order, which is not the
/// presentation timeline when there are B-frames, so they would place the frames one or more frames off.
fn frame_times(
    path: &Path,
    stream: u64,
    step: f64,
    killer: &DecoderKill,
    generation: u64,
) -> Result<FrameTimes, MediaError> {
    let select = stream.to_string();
    let packets = ffprobe(
        path,
        &["-select_streams", &select, "-show_entries", "packet=pts_time,duration_time,flags", "-of", "csv=p=0"],
        killer,
        generation,
    )?;
    let rows = parse_packet_rows(&String::from_utf8_lossy(&packets));
    let last_duration = rows
        .iter()
        .filter_map(|row| Some((row.time?, row.duration)))
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .and_then(|(_, duration)| duration);
    let mut frames: Vec<(f64, bool)> = if rows.iter().all(|row| row.time.is_some()) {
        rows.into_iter().filter_map(|row| Some((row.time?, row.key))).collect()
    } else {
        let listing = ffprobe(
            path,
            &["-select_streams", &select, "-show_entries", "frame=best_effort_timestamp_time", "-of", "csv=p=0"],
            killer,
            generation,
        )?;
        // Seeks in such a file are not exact, so its one keyframe is the first: every read starts there.
        let times = parse_frame_rows(&String::from_utf8_lossy(&listing), step);
        times.into_iter().enumerate().map(|(index, time)| (time, index == 0)).collect()
    };
    frames.sort_by(|a, b| a.0.total_cmp(&b.0));
    if frames.is_empty() {
        return Err(ffprobe_error(format!("{} has no frame times", path.display())));
    }
    let keys = frames.iter().enumerate().filter(|(_, (_, key))| *key).map(|(index, _)| index).collect();
    Ok((frames.into_iter().map(|(time, _)| time).collect(), keys, last_duration))
}

/// The `pts_time,duration_time,flags` rows of packets, without the discarded ones: each row is a time and a duration
/// (each if any) and a keyframe.
fn parse_packet_rows(text: &str) -> Vec<PacketRow> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.splitn(3, ',');
            let (time, duration, flags) = (fields.next()?, fields.next()?, fields.next()?);
            if flags.contains('D') {
                return None;
            }
            Some(PacketRow {
                time: time.trim().parse::<f64>().ok().filter(|time| time.is_finite()),
                duration: duration.trim().parse::<f64>().ok().filter(|duration| duration.is_finite()),
                key: flags.contains('K'),
            })
        })
        .collect()
}

struct PacketRow {
    time: Option<f64>,
    duration: Option<f64>,
    key: bool,
}

/// The `best_effort_timestamp_time` rows of decoded frames. A frame without a time takes the one before plus a step.
fn parse_frame_rows(text: &str, step: f64) -> Vec<f64> {
    let mut previous: Option<f64> = None;
    let mut rows = Vec::new();
    for line in text.lines() {
        let Some(time) = line.split(',').next().filter(|time| !time.trim().is_empty()) else {
            continue;
        };
        let time = match time.trim().parse::<f64>().ok().filter(|time| time.is_finite()) {
            Some(time) => time,
            None => previous.map_or(0.0, |previous| previous + step),
        };
        previous = Some(time);
        rows.push(time);
    }
    rows
}

fn ffprobe_cancelled() -> MediaError {
    MediaError::FfprobeFailed { message: "ffprobe cancelled".into(), stderr_tail: String::new() }
}

fn decode_cancelled() -> MediaError {
    MediaError::FfmpegFailed { status: "cancelled".into(), stderr_tail: String::new() }
}

/// Runs ffprobe with `args` on `path` and returns its stdout. The child is listed by `killer` while it runs.
fn ffprobe(path: &Path, args: &[&str], killer: &DecoderKill, generation: u64) -> Result<Vec<u8>, MediaError> {
    if killer.generation() != generation {
        return Err(ffprobe_cancelled());
    }
    let binary = ffprobe_binary();
    let mut command = Command::new(&binary);
    command
        .args(["-v", "error"])
        .args(args)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    command.process_group(0);
    #[cfg(windows)]
    command.creation_flags(CREATE_NEW_PROCESS_GROUP);
    let mut child = command.spawn().map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            MediaError::ffprobe_not_found(&binary)
        } else {
            MediaError::io(format!("run {binary}"), error)
        }
    })?;
    let (Some(mut stdout), Some(stderr_pipe)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(MediaError::io("ffprobe pipes", std::io::Error::other("ffprobe's pipes were not created")));
    };
    let process = FfmpegProcess::new(child);
    let Some(id) = killer.register_if_current(process.clone(), generation) else {
        process.kill();
        let _ = process.wait(None);
        return Err(ffprobe_cancelled());
    };
    let stderr = match drain_capped(&binary, stderr_pipe) {
        Ok(handle) => handle,
        Err(error) => {
            process.kill();
            let _ = process.wait(None);
            killer.unregister(id);
            return Err(error);
        }
    };
    let mut output = Vec::new();
    let read = stdout.read_to_end(&mut output);
    let status = process.wait(None);
    killer.unregister(id);
    let stderr = stderr.join().unwrap_or_default();
    if killer.generation() != generation {
        return Err(ffprobe_cancelled());
    }
    let status = status.map_err(|error| MediaError::io("wait for ffprobe", error))?;
    if read.is_err() || !status.success() {
        return Err(MediaError::FfprobeFailed {
            message: format!("{binary} exited with {status}"),
            stderr_tail: stderr_tail(&stderr),
        });
    }
    Ok(output)
}

/// Reads a child's stderr on its own thread, keeping its last `STDERR_LIMIT` bytes: the child never blocks on a full
/// pipe, and the error it ends with is there.
fn drain_capped(name: &str, pipe: impl Read + Send + 'static) -> Result<JoinHandle<String>, MediaError> {
    thread::Builder::new()
        .name(format!("nsh-media-{name}-stderr"))
        .spawn(move || {
            let mut pipe = pipe;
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
        })
        .map_err(|error| MediaError::io("spawn the stderr thread", error))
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
    /// Probes `path`, with ffprobe listed by `killer`. No decoder starts until a frame is read.
    pub fn open(path: &Path, killer: &DecoderKill) -> Result<Self, MediaError> {
        Ok(Self { path: path.to_path_buf(), info: Arc::new(probe_source(path, killer)?) })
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
    pool: Option<BufferPool>,
}

impl Drop for Picture {
    fn drop(&mut self) {
        if let Some(pool) = self.pool.take()
            && let Some(buffer) = Arc::get_mut(&mut self.rgba)
            && buffer.capacity() > 0
        {
            pool.give(std::mem::take(buffer));
        }
    }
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

/// The ffmpeg processes of a render. The thread that runs the cancel clock kills them, which ends any read
/// blocked on one.
#[derive(Clone, Debug, Default)]
pub struct DecoderKill(Arc<KillState>);

#[derive(Debug, Default)]
struct KillState {
    generation: AtomicU64,
    running: Mutex<Running>,
}

#[derive(Debug, Default)]
struct Running {
    last_id: u64,
    processes: Vec<(u64, FfmpegProcess)>,
}

impl DecoderKill {
    /// Kills every process running now. Safe from any thread; a process started afterwards needs another call.
    pub fn kill_all(&self) {
        let guard = lock(&self.0.running);
        self.0.generation.fetch_add(1, Ordering::SeqCst);
        for (_, process) in &guard.processes {
            process.kill();
        }
    }

    /// How many processes are running.
    pub fn running(&self) -> usize {
        lock(&self.0.running).processes.len()
    }

    fn generation(&self) -> u64 {
        self.0.generation.load(Ordering::SeqCst)
    }

    fn register_if_current(&self, process: FfmpegProcess, expected_generation: u64) -> Option<u64> {
        let mut state = lock(&self.0.running);
        if self.0.generation.load(Ordering::SeqCst) != expected_generation {
            return None;
        }
        state.last_id += 1;
        let id = state.last_id;
        state.processes.push((id, process));
        Some(id)
    }

    fn unregister(&self, id: u64) {
        lock(&self.0.running).processes.retain(|(other, _)| *other != id);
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
    /// Starts ffmpeg at frame `start`, which is seeked to; the frames it outputs begin there.
    fn open(source: &VideoSource, start: usize, killer: &DecoderKill, generation: u64) -> Result<Self, MediaError> {
        if killer.generation() != generation {
            return Err(decode_cancelled());
        }
        let binary = ffmpeg_binary();
        let mut command = Command::new(&binary);
        command
            .args(decode_arguments(source, source.seek_for(start)))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // As the encoder does: a terminal Ctrl-C reaches supermotion, which stops ffmpeg itself.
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
        let stderr = match drain_capped("decode", stderr_pipe) {
            Ok(handle) => handle,
            Err(error) => {
                process.kill();
                let _ = process.wait(None);
                return Err(error);
            }
        };
        let Some(id) = killer.register_if_current(process.clone(), generation) else {
            drop(stdout);
            process.kill();
            let _ = process.wait(None);
            let _ = stderr.join();
            return Err(decode_cancelled());
        };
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
    args.push("-map".into());
    args.push(format!("0:{}", info.stream).into());
    args.extend(["-fps_mode", "passthrough"].map(OsString::from));
    if let Some(filter) = source.filter() {
        args.push("-vf".into());
        args.push(filter.into());
    }
    args.extend(["-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"].map(OsString::from));
    args
}

type Frame = Result<(usize, Picture), MediaError>;

struct Feed {
    process: FfmpegProcess,
    killer: DecoderKill,
    generation: u64,
    frames: Option<Receiver<Frame>>,
    worker: Option<JoinHandle<()>>,
    next: usize,
}

impl Feed {
    fn open(
        source: &VideoSource,
        start: usize,
        killer: &DecoderKill,
        ahead: usize,
        generation: u64,
        pool: BufferPool,
    ) -> Result<Self, MediaError> {
        let decoder = Decoder::open(source, start, killer, generation)?;
        let process = decoder.process.clone();
        let worker_killer = killer.clone();
        let (width, height) = (source.info().width, source.info().height);
        let (sender, frames) = mpsc::sync_channel(ahead);
        let worker = thread::Builder::new()
            .name("nsh-media-read-ahead".into())
            .spawn(move || read_ahead(decoder, start, width, height, &sender, worker_killer, generation, pool))
            .map_err(|error| MediaError::io("spawn the read-ahead thread", error))?;
        Ok(Self {
            process,
            killer: killer.clone(),
            generation,
            frames: Some(frames),
            worker: Some(worker),
            next: start,
        })
    }

    fn next_frame(&mut self) -> Result<Option<(usize, Picture)>, MediaError> {
        // why: read-ahead or ffmpeg may have buffered or finished frames before kill_all ran.
        if self.killer.generation() != self.generation {
            return Err(decode_cancelled());
        }
        let Some(frames) = self.frames.as_ref() else {
            return Ok(None);
        };
        let received = frames.recv();
        if self.killer.generation() != self.generation {
            return Err(decode_cancelled());
        }
        match received {
            Ok(Ok((index, picture))) => {
                self.next = index + 1;
                Ok(Some((index, picture)))
            }
            Ok(Err(error)) => Err(error),
            Err(_) => self.ended(),
        }
    }

    fn ended(&mut self) -> Result<Option<(usize, Picture)>, MediaError> {
        let panicked = self.worker.take().is_some_and(|worker| worker.join().is_err());
        if panicked {
            return Err(MediaError::io(
                "reading ffmpeg's frames",
                std::io::Error::other("the read-ahead thread panicked"),
            ));
        }
        Ok(None)
    }
}

fn read_ahead(
    mut decoder: Decoder,
    start: usize,
    width: u32,
    height: u32,
    sender: &SyncSender<Frame>,
    killer: DecoderKill,
    generation: u64,
    pool: BufferPool,
) {
    let frame_len = FrameSize::new(width, height).rgba_len();
    let mut index = start;
    loop {
        if killer.generation() != generation {
            let _ = sender.try_send(Err(decode_cancelled()));
            return;
        }
        let mut buffer = pool.take(frame_len);
        let frame = match decoder.read_into(&mut buffer) {
            Ok(true) => Ok((index, Picture { width, height, rgba: Arc::new(buffer), pool: Some(pool.clone()) })),
            Ok(false) => {
                pool.give(buffer);
                if killer.generation() != generation {
                    let _ = sender.try_send(Err(decode_cancelled()));
                }
                return;
            }
            Err(error) => {
                pool.give(buffer);
                Err(error)
            }
        };
        if killer.generation() != generation {
            let _ = sender.try_send(Err(decode_cancelled()));
            return;
        }
        let failed = frame.is_err();
        if sender.send(frame).is_err() || failed {
            return;
        }
        index += 1;
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.process.kill();
        self.frames = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Reader {
    source: VideoSource,
    feed: Option<Feed>,
    window: VecDeque<(usize, Picture)>,
    window_len: usize,
    pass: u64,
    stamp: u64,
}

impl Reader {
    fn held(&self) -> Option<&(usize, Picture)> {
        self.window.back()
    }

    fn get(&self, source: &VideoSource, index: usize) -> Option<Picture> {
        if self.source.path() != source.path() {
            return None;
        }
        self.window.iter().rev().find(|(at, _)| *at == index).map(|(_, picture)| picture.clone())
    }

    fn push(&mut self, index: usize, picture: Picture) {
        if self.window.len() == self.window_len {
            self.window.pop_front();
        }
        self.window.push_back((index, picture));
    }
}

/// The decoders of a render. A frame is read from the reader whose last frame is nearest before it. Otherwise a
/// reader is started below `limit`; beyond it, a reader no frame of the current pass used is replaced, and when
/// every reader was used in this pass the pool grows to `HARD_DECODER_CAP`.
pub struct Decoders {
    killer: DecoderKill,
    generation: u64,
    limit: usize,
    ahead: usize,
    readers: Vec<Reader>,
    pool: BufferPool,
    stamp: u64,
    pass: u64,
    starts: u64,
}

impl Decoders {
    pub fn new(killer: DecoderKill, limit: usize) -> Self {
        let generation = killer.generation();
        Self {
            killer,
            generation,
            limit: limit.max(1),
            ahead: READ_AHEAD,
            readers: Vec::new(),
            pool: BufferPool::default(),
            stamp: 0,
            pass: 0,
            starts: 0,
        }
    }

    fn ensure_active(&mut self) -> Result<(), MediaError> {
        if self.killer.generation() != self.generation {
            self.readers.clear();
            return Err(decode_cancelled());
        }
        Ok(())
    }

    pub fn with_read_ahead(mut self, frames: usize) -> Self {
        self.ahead = frames;
        self
    }

    /// The list of running processes the render's cancel kills.
    pub fn killer(&self) -> DecoderKill {
        self.killer.clone()
    }

    /// How many ffmpeg decoders this pool has started.
    pub fn starts(&self) -> u64 {
        self.starts
    }

    /// Frame `k` of `source`. Past the last frame it is the last frame.
    pub fn frame(&mut self, source: &VideoSource, k: usize) -> Result<Picture, MediaError> {
        self.ensure_active()?;
        let k = k.min(source.info().frames().saturating_sub(1));
        self.stamp += 1;
        let (stamp, pass) = (self.stamp, self.pass);
        for reader in &mut self.readers {
            if let Some(picture) = reader.get(source, k) {
                (reader.stamp, reader.pass) = (stamp, pass);
                return Ok(picture);
            }
        }
        let backward = self.backward_slot(source, k);
        let slot = backward.unwrap_or_else(|| self.slot_for(source, k));
        (self.readers[slot].stamp, self.readers[slot].pass) = (stamp, pass);
        if self.needs_restart(slot, source, k) {
            let window = if backward.is_some() { BACKWARD_WINDOW_BYTES } else { WINDOW_BYTES };
            self.restart(slot, source, k, window)?;
        }
        let advanced = self.advance(slot, k)?;
        self.ensure_active()?;
        if let Some(picture) = advanced {
            return Ok(picture);
        }
        // ffmpeg ended before frame `k`: the last frame it gave is held.
        match self.readers[slot].held() {
            Some((_, picture)) => Ok(picture.clone()),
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

    /// Marks the end of a pass: one composition frame, however many sub-frames it has. Decoders no pass has used
    /// for `IDLE_PASSES` passes are ended.
    pub fn end_pass(&mut self) {
        self.pass += 1;
        let pass = self.pass;
        self.readers.retain(|reader| pass.saturating_sub(reader.pass) <= IDLE_PASSES);
    }

    fn backward_slot(&self, source: &VideoSource, k: usize) -> Option<usize> {
        self.readers.iter().position(|reader| {
            reader.source.path() == source.path()
                && reader.window.front().is_some_and(|(first, _)| *first > k && first - k <= BACKWARD_STEP)
        })
    }

    fn live(&self) -> usize {
        self.readers.iter().filter(|reader| reader.feed.is_some()).count()
    }

    /// A reader slot for a new decoder: one that has no decoder, else a new one.
    fn free_slot(&mut self, source: &VideoSource) -> usize {
        if let Some(slot) = self.readers.iter().position(|reader| reader.feed.is_none()) {
            return slot;
        }
        self.readers.push(Reader {
            source: source.clone(),
            feed: None,
            window: VecDeque::new(),
            window_len: MIN_WINDOW,
            pass: self.pass,
            stamp: 0,
        });
        self.readers.len() - 1
    }

    /// The reader for frame `k`: the one whose last frame is nearest before it, within the ahead limit; else one of
    /// this file that neither this pass nor the last used; else a reader below the limit; else one of any file that
    /// neither pass used; else a new reader up to the hard cap; else the least recently used.
    fn slot_for(&mut self, source: &VideoSource, k: usize) -> usize {
        let pts = &source.info().pts;
        let near = self
            .readers
            .iter()
            .enumerate()
            .filter(|(_, reader)| reader.source.path() == source.path())
            .filter_map(|(slot, reader)| reader.held().map(|(at, _)| (*at, slot)))
            .filter(|(at, _)| *at <= k && pts[k] - pts[*at] <= AHEAD_LIMIT_S)
            .max();
        if let Some((_, slot)) = near {
            return slot;
        }
        let idle = |reader: &Reader| reader.pass + 1 < self.pass;
        let left = self
            .readers
            .iter()
            .enumerate()
            .filter(|(_, reader)| idle(reader) && reader.source.path() == source.path())
            .max_by_key(|(_, reader)| reader.stamp)
            .map(|(slot, _)| slot);
        if let Some(slot) = left {
            return slot;
        }
        if self.live() < self.limit {
            return self.free_slot(source);
        }
        let unused = self
            .readers
            .iter()
            .enumerate()
            .filter(|(_, reader)| idle(reader))
            .min_by_key(|(_, reader)| reader.stamp)
            .map(|(slot, _)| slot);
        if let Some(slot) = unused {
            return slot;
        }
        if self.live() < HARD_DECODER_CAP {
            return self.free_slot(source);
        }
        self.readers.iter().enumerate().min_by_key(|(_, reader)| reader.stamp).map_or(0, |(slot, _)| slot)
    }

    fn needs_restart(&self, slot: usize, source: &VideoSource, k: usize) -> bool {
        let reader = &self.readers[slot];
        let pts = &source.info().pts;
        let Some(feed) = reader.feed.as_ref() else {
            return true;
        };
        if reader.source.path() != source.path() || k < feed.next {
            return true;
        }
        match reader.held() {
            None => true,
            Some((at, _)) => pts[k] - pts[*at] > AHEAD_LIMIT_S && source.info().decode_start(k) > *at,
        }
    }

    /// Starts the reader's decoder at the keyframe that frame `k` decodes from, and reads on from there. The
    /// decoder it replaces is killed and reaped first.
    fn restart(&mut self, slot: usize, source: &VideoSource, k: usize, window: usize) -> Result<(), MediaError> {
        let start = source.info().decode_start(k);
        let frame_len = FrameSize::new(source.info().width, source.info().height).rgba_len();
        let ahead = self.read_ahead_frames(slot, frame_len);
        let reader = &mut self.readers[slot];
        reader.feed = None;
        reader.window.clear();
        reader.source = source.clone();
        reader.window_len = (window / frame_len.max(1)).clamp(MIN_WINDOW, MAX_WINDOW);
        reader.feed = Some(Feed::open(source, start, &self.killer, ahead, self.generation, self.pool.clone())?);
        self.starts += 1;
        Ok(())
    }

    fn read_ahead_frames(&self, slot: usize, frame_len: usize) -> usize {
        let others =
            self.readers.iter().enumerate().filter(|(other, reader)| *other != slot && reader.feed.is_some()).count();
        (READ_AHEAD_BYTES / frame_len.max(1) / (others + 1)).min(self.ahead)
    }

    fn advance(&mut self, slot: usize, target: usize) -> Result<Option<Picture>, MediaError> {
        loop {
            let reader = &mut self.readers[slot];
            let Some(feed) = reader.feed.as_mut() else {
                return Ok(None);
            };
            if feed.next > target {
                return Ok(None);
            }
            let Some((index, picture)) = feed.next_frame()? else {
                reader.feed = None;
                return Ok(None);
            };
            reader.push(index, picture.clone());
            if index == target {
                return Ok(Some(picture));
            }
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

    #[test]
    fn packets_without_a_time_are_not_mixed_with_the_ones_that_have_one() {
        let rows =
            parse_packet_rows("N/A,N/A,K__\n0.033333,0.033333,___\n0.066667,0.033333,___\n0.100000,0.033333,K_D\n");
        assert_eq!(rows.len(), 3, "the discarded packet is left out");
        assert!(rows.iter().any(|row| row.time.is_none()), "a packet without a time stays a row");
        assert_eq!(rows[2].duration, Some(0.033333));
    }

    #[test]
    fn frames_without_a_time_take_the_frame_before_plus_one_step() {
        let rows = parse_frame_rows("N/A\n0.033333,\n\nN/A\n", 0.033333);
        assert_eq!((rows.len(), rows[0]), (3, 0.0));
        assert!((rows[2] - 0.066666).abs() < 1e-9, "{rows:?}");
    }

    fn source(pts: Vec<f64>, keys: Vec<usize>, start_time: f64) -> VideoSource {
        VideoSource {
            path: PathBuf::from("clip.mov"),
            info: Arc::new(SourceInfo {
                codec: "qtrle".into(),
                width: 2,
                height: 2,
                stream: 0,
                pts,
                keys,
                start_time,
                last_duration: None,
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
        let clip = source(vec![0.0, 0.5, 0.6, 1.0], vec![0], 0.0);
        let info = clip.info();
        assert_eq!(info.frame_index(-3.0), 0, "a time before the first frame shows the first");
        assert_eq!(info.frame_index(0.4), 0);
        assert_eq!(info.frame_index(0.5), 1, "a frame shows from its own time on");
        assert_eq!(info.frame_index(0.5 - 1e-7), 1, "a time a hair under a frame's start shows that frame");
        assert_eq!(info.frame_index(9.0), 3, "past the last frame shows the last");
    }

    #[test]
    fn a_seek_is_the_midpoint_before_the_frame_on_the_file_timeline() {
        let clip = source(vec![0.5, 0.6, 0.7, 0.9], vec![0], 0.5);
        assert_eq!(clip.seek_for(0), None, "frame 0 needs no seek");
        // The midpoint of 0.6 and 0.7 is 0.65 on the file's timeline, and -ss counts from 0.5.
        assert!((clip.seek_for(2).unwrap() - 0.15).abs() < 1e-9);
        let early = source(vec![0.0, 0.1], vec![0], 0.5);
        assert_eq!(early.seek_for(1), None, "a midpoint before the start reads from the start");
    }

    #[test]
    fn a_decoder_starts_at_the_keyframe_before_the_last_one() {
        // Keyframes 0, 12 and 24; frames 10 and 11 lead into keyframe 12 and need the GOP before it.
        let info = source((0..30).map(f64::from).collect(), vec![0, 12, 24], 0.0).info().clone();
        assert_eq!(info.decode_start(10), 0, "the keyframe before the last at or before 10 is none: the start");
        assert_eq!(info.decode_start(22), 0);
        assert_eq!(info.decode_start(23), 0);
        assert_eq!(info.decode_start(26), 12, "after keyframe 24 the one before it is 12");
        let long = SourceInfo { pts: (0..1500).map(f64::from).collect(), keys: vec![0, 1000], ..info };
        assert_eq!(long.decode_start(1500), 1000, "more than 600 frames past the keyframe before, the nearer one");
    }

    #[test]
    fn a_file_where_every_frame_is_a_keyframe_or_has_none_seeks_to_the_frame() {
        let all = source(vec![0.0, 1.0, 2.0], vec![0, 1, 2], 0.0).info().clone();
        assert_eq!(all.decode_start(2), 2);
        let none = source(vec![0.0, 1.0, 2.0], vec![], 0.0).info().clone();
        assert_eq!(none.decode_start(2), 2);
    }

    #[test]
    fn a_source_without_a_last_packet_duration_ends_one_gap_after_its_last_frame() {
        let info = source(vec![0.0, 0.1, 0.3], vec![0], 0.0).info().clone();
        assert!((info.duration().unwrap() - 0.5).abs() < 1e-9);
        assert_eq!(source(vec![], vec![], 0.0).info().duration(), None);
    }

    #[test]
    fn the_last_packet_duration_is_the_hold_on_the_last_frame_whatever_the_gap_before_it() {
        let info =
            SourceInfo { last_duration: Some(0.6), ..source(vec![0.0, 0.12, 0.24], vec![0], 0.0).info().clone() };
        assert!((info.duration().unwrap() - 0.84).abs() < 1e-9, "{:?}", info.duration());
    }

    #[test]
    fn a_one_frame_source_lasts_its_packet_duration_and_no_more() {
        let still = source(vec![0.0], vec![0], 0.0).info().clone();
        assert_eq!(still.duration(), None, "a single frame with no packet duration has no span");
        let untimed = SourceInfo { last_duration: Some(0.0), ..still.clone() };
        assert_eq!(untimed.duration(), None, "a frame with a zero delay has no span either");
        let timed = SourceInfo { last_duration: Some(0.04), ..still };
        assert!((timed.duration().unwrap() - 0.04).abs() < 1e-9);
    }

    #[test]
    fn untagged_hd_adds_the_bt709_matrix_and_sar_stretches_the_width() {
        let mut clip = source(vec![0.0], vec![0], 0.0);
        assert_eq!(clip.filter(), None);
        let info = Arc::make_mut(&mut clip.info);
        info.untagged_hd = true;
        info.stretched_width = Some(4);
        let filter = clip.filter().unwrap();
        assert!(filter.starts_with("scale=in_color_matrix=bt709:in_range=tv"), "{filter}");
        assert!(filter.ends_with("scale=4:2"), "{filter}");
    }

    #[test]
    fn dropping_a_pooled_picture_returns_its_buffer_to_the_pool() {
        let pool = BufferPool::default();
        let buffer = pool.take(1024);
        let ptr = buffer.as_ptr();
        let picture = Picture { width: 16, height: 16, rgba: Arc::new(buffer), pool: Some(pool.clone()) };
        let clone = picture.clone();
        drop(picture);
        let reused_early = pool.take(1024);
        assert_ne!(reused_early.as_ptr(), ptr, "buffer stays live while a clone exists");
        drop(clone);
        let reused = pool.take(1024);
        assert_eq!(reused.as_ptr(), ptr, "dropping the last picture returns its buffer to the pool");
    }
}
