//! The render pipeline: one engine steps a composition and turns its mount
//! batches into display lists; N painter threads rasterize them with Skia into
//! straight RGBA; a pump reorders the frames, repeats held ones, and writes
//! them to ffmpeg through `nsh_media::OrderedWriter`.
//!
//! Painting never feeds back into the engine, so the worker count cannot change
//! a pixel: a frame is a pure function of its display list.

use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

use nsh_core::{Points, Size};
use nsh_media::{
    AudioInput, Backend, BufferPool, Codec, Container, DecoderKill, Encoder, EncoderCancel, EncoderConfig, Fps, Frame,
    FrameLayout, FrameSender, FrameSize, Hardware, ImageSequence, OrderedWriter, PixelFormat, Preset, Tune,
    WRITER_STOPPED, encode_webp, ffmpeg_installed, flatten_over_black, join_segments, nv12_from_premultiplied,
    nv12_from_straight, write_jpeg,
};
use nsh_render::{FontRegistry, ImageStore, Painter, SkiaTextEngine};
use nsh_scene::{DisplayItem, DisplayList, Scene};
use serde_json::{Value, json};

use crate::{
    Driver, DriverOptions, Error, MotionBlur,
    assets::AssetResolver,
    bundle::{Bundle, CompileOptions, Extensions, canonical, compile_with, strip_verbatim},
    driver::CompositionMeta,
    gpu_views::GpuFrames,
    video::VideoFrames,
};

/// The largest accepted painter count; beyond this the queue and buffer
/// allocations dwarf anything a render can use.
pub(crate) const MAX_CONCURRENCY: usize = 256;

/// The engine error a painter sees when no paint worker is left to take tasks.
const PAINTERS_STOPPED: &str = "the paint workers stopped";

/// A painter's send into a pump that stopped; the pump itself records the cause.
const PUMP_STOPPED: &str = "the frame pump stopped";

/// The sRGB transfer curve as 16-bit linear light: each of the 256 8-bit levels, rounded to 1/65535.
/// Fixed values, so every machine averages the same numbers.
const SRGB_TO_LINEAR: [u16; 256] = [
    0, 20, 40, 60, 80, 99, 119, 139, 159, 179, 199, 219, 241, 264, 288, 313, 340, 367, 396, 427, 458, 491, 526, 562,
    599, 637, 677, 718, 761, 805, 851, 898, 947, 997, 1048, 1101, 1156, 1212, 1270, 1330, 1391, 1453, 1517, 1583, 1651,
    1720, 1790, 1863, 1937, 2013, 2090, 2170, 2250, 2333, 2418, 2504, 2592, 2681, 2773, 2866, 2961, 3058, 3157, 3258,
    3360, 3464, 3570, 3678, 3788, 3900, 4014, 4129, 4247, 4366, 4488, 4611, 4736, 4864, 4993, 5124, 5257, 5392, 5530,
    5669, 5810, 5953, 6099, 6246, 6395, 6547, 6700, 6856, 7014, 7174, 7335, 7500, 7666, 7834, 8004, 8177, 8352, 8528,
    8708, 8889, 9072, 9258, 9445, 9635, 9828, 10022, 10219, 10417, 10619, 10822, 11028, 11235, 11446, 11658, 11873,
    12090, 12309, 12530, 12754, 12980, 13209, 13440, 13673, 13909, 14146, 14387, 14629, 14874, 15122, 15371, 15623,
    15878, 16135, 16394, 16656, 16920, 17187, 17456, 17727, 18001, 18277, 18556, 18837, 19121, 19407, 19696, 19987,
    20281, 20577, 20876, 21177, 21481, 21787, 22096, 22407, 22721, 23038, 23357, 23678, 24002, 24329, 24658, 24990,
    25325, 25662, 26001, 26344, 26688, 27036, 27386, 27739, 28094, 28452, 28813, 29176, 29542, 29911, 30282, 30656,
    31033, 31412, 31794, 32179, 32567, 32957, 33350, 33745, 34143, 34544, 34948, 35355, 35764, 36176, 36591, 37008,
    37429, 37852, 38278, 38706, 39138, 39572, 40009, 40449, 40891, 41337, 41785, 42236, 42690, 43147, 43606, 44069,
    44534, 45002, 45473, 45947, 46423, 46903, 47385, 47871, 48359, 48850, 49344, 49841, 50341, 50844, 51349, 51858,
    52369, 52884, 53401, 53921, 54445, 54971, 55500, 56032, 56567, 57105, 57646, 58190, 58737, 59287, 59840, 60396,
    60955, 61517, 62082, 62650, 63221, 63795, 64372, 64952, 65535,
];

/// The inverse of `SRGB_TO_LINEAR` over 16-bit linear light: a value maps to the nearest level, split at the
/// midpoints between levels. Built at compile time from integers only.
static LINEAR_TO_SRGB: [u8; 65536] = linear_to_srgb();

const fn linear_to_srgb() -> [u8; 65536] {
    let mut table = [0u8; 65536];
    let mut level = 0usize;
    let mut value = 0usize;
    while value < table.len() {
        while level < 255 && value >= (SRGB_TO_LINEAR[level] as usize + SRGB_TO_LINEAR[level + 1] as usize).div_ceil(2)
        {
            level += 1;
        }
        table[value] = level as u8;
        value += 1;
    }
    table
}

pub(crate) const ENGINE_STACK_BYTES: usize = 16 << 20;

/// How long ffmpeg may take to exit after its stdin closes on a cancelled render before it is killed.
const CANCEL_GRACE: Duration = Duration::from_secs(5);

/// How often the caller checks for a cancel while the pipeline is quiet.
const CANCEL_POLL: Duration = Duration::from_millis(20);

/// Stops a render between frames. Clones share the state; a new handle is not cancelled.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<CancelState>);

#[derive(Debug, Default)]
struct CancelState {
    cancelled: AtomicBool,
    /// The partial files and segment directories this process has open. Only these may be removed by a second Ctrl-C.
    partials: Mutex<Vec<PathBuf>>,
}

impl Cancel {
    /// A handle that is not cancelled.
    pub fn new() -> Self {
        Self::default()
    }

    /// Asks the render holding this handle to stop; it has no effect once the render has ended.
    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::Release);
    }

    /// True once any clone of this handle was cancelled.
    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::Acquire)
    }

    /// Removes the partial files and segment directories that a render has open right now.
    pub fn discard_partial(&self) {
        let paths = std::mem::take(&mut *self.partial_slot());
        for path in paths {
            // Best effort: the file may be gone already.
            let _ = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
        }
    }

    fn partial_slot(&self) -> MutexGuard<'_, Vec<PathBuf>> {
        self.0.partials.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn open_partial(&self, path: PathBuf) {
        self.partial_slot().push(path);
    }

    fn close_partial(&self, path: &Path) {
        self.partial_slot().retain(|open| open != path);
    }
}

/// A closed range of composition frames: `start` and `end` both render.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameRange {
    pub start: u32,
    pub end: u32,
}

impl FrameRange {
    /// A range; `end` must not be before `start`.
    pub fn new(start: u32, end: u32) -> Result<Self, Error> {
        if end < start {
            return Err(Error::invalid(format!("frame range {start}-{end} ends before it starts")));
        }
        Ok(Self { start, end })
    }

    /// How many frames the range holds.
    pub fn count(self) -> u32 {
        self.end.saturating_sub(self.start).saturating_add(1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FrameBound {
    Frame(u32),
    Seconds(f64),
    Percent(f64),
    End,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameSpan {
    pub start: Option<FrameBound>,
    pub end: Option<FrameBound>,
}

impl From<FrameRange> for FrameSpan {
    fn from(range: FrameRange) -> Self {
        Self { start: Some(FrameBound::Frame(range.start)), end: Some(FrameBound::Frame(range.end)) }
    }
}

const RANGE_GRAMMAR: &str = "like 30-59, 1.5s..4s, 10%..50%, 90.. or ..end";

impl std::str::FromStr for FrameSpan {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let malformed = || format!("{text:?} is not a frame range like {RANGE_GRAMMAR}");
        if let Some((start, end)) = text.split_once("..") {
            let bound = |part: &str| -> Result<Option<FrameBound>, String> {
                let part = part.trim();
                if part.is_empty() { Ok(None) } else { parse_bound(part).map(Some).ok_or_else(malformed) }
            };
            let span = Self { start: bound(start)?, end: bound(end)? };
            match (span.start, span.end) {
                (Some(FrameBound::Frame(first)), Some(FrameBound::Frame(last))) if last < first => {
                    return Err(format!("{text:?} ends before it starts"));
                }
                _ => {}
            }
            return Ok(span);
        }
        let (start, end) = text.split_once('-').ok_or_else(malformed)?;
        let frame = |part: &str| part.trim().parse::<u32>().map_err(|_| malformed());
        let range = FrameRange::new(frame(start)?, frame(end)?).map_err(|error| error.to_string())?;
        Ok(range.into())
    }
}

fn parse_bound(part: &str) -> Option<FrameBound> {
    if part == "end" {
        return Some(FrameBound::End);
    }
    if let Some(number) = part.strip_suffix('s') {
        return number
            .parse::<f64>()
            .ok()
            .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
            .map(FrameBound::Seconds);
    }
    if let Some(number) = part.strip_suffix('%') {
        return number.parse::<f64>().ok().filter(|percent| (0.0..=100.0).contains(percent)).map(FrameBound::Percent);
    }
    part.parse::<u32>().ok().map(FrameBound::Frame)
}

impl FrameSpan {
    pub(crate) fn resolve(self, duration: u32, fps: f64) -> Result<FrameRange, Error> {
        let last = duration.saturating_sub(1);
        let at = |bound: FrameBound| -> Result<u32, Error> {
            match bound {
                FrameBound::Frame(frame) => Ok(frame),
                FrameBound::Seconds(seconds) => {
                    let frame = (seconds * fps).round();
                    if frame > f64::from(u32::MAX) {
                        return Err(Error::invalid(format!("{seconds}s is past the end of any composition")));
                    }
                    Ok(frame as u32)
                }
                FrameBound::Percent(percent) => Ok((percent / 100.0 * f64::from(last)).round() as u32),
                FrameBound::End => Ok(last),
            }
        };
        let start = self.start.map_or(Ok(0), at)?;
        let end = self.end.map_or(Ok(last), at)?;
        if start >= duration {
            return Err(Error::invalid(format!(
                "frame range starts at frame {start}, past the composition's {duration} frames"
            )));
        }
        if end >= duration {
            return Err(Error::invalid(format!(
                "frame range {start}-{end} is outside the composition's {duration} frames"
            )));
        }
        FrameRange::new(start, end)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Encoding {
    pub preset: Option<Preset>,
    pub tune: Option<Tune>,
    pub gop: Option<u32>,
    pub max_rate: Option<u64>,
    pub pixel_format: Option<PixelFormat>,
    pub audio_bitrate: Option<u64>,
    pub loop_count: Option<u16>,
    pub draft: bool,
    pub muted: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Segments {
    #[default]
    Off,
    Count(u32),
    Auto,
}

const MAX_SEGMENTS: u32 = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Crop {
    pub fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self { x, y, width, height }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AudioSummary {
    pub output: PathBuf,
    pub duration_s: f64,
    pub elapsed: Duration,
}

/// Everything a video render needs.
#[derive(Clone, Debug)]
pub struct RenderJob {
    /// The TSX entry: a file, or an app directory whose `nsh.json` names one.
    pub entry: PathBuf,
    /// The composition id; `None` renders the first registered one.
    pub composition: Option<String>,
    /// The output video; the container comes from its extension.
    pub output: PathBuf,
    pub codec: Codec,
    /// Quality for x264/x265/VP9; `None` uses the codec's default.
    pub crf: Option<u8>,
    /// Video bitrate in bits per second; wins over `crf`.
    pub bitrate: Option<u64>,
    pub hardware: Hardware,
    /// The video encoder: ffmpeg, or the platform's native encoder (AVFoundation, Media Foundation or GStreamer).
    pub backend: Backend,
    /// Render only these frames; `None` renders the whole composition.
    pub frames: Option<FrameSpan>,
    /// Painter threads; `None` uses `min(8, cores)`.
    pub concurrency: Option<usize>,
    /// Device pixels per point: `0.5` renders a half-resolution preview.
    pub scale: f32,
    /// A JSON object merged over the composition's `defaultProps`.
    pub props: Option<Value>,
    /// Write a blake3 hash of every frame's RGBA to this file.
    pub frame_hashes: Option<PathBuf>,
    /// Motion blur; `None` uses the composition's setting, and the composition's default is off.
    pub motion_blur: Option<MotionBlur>,
    /// The composition's frame rate, replacing its own (`--fps`); `None` keeps it.
    pub fps: Option<f64>,
    /// Fall back to the system's installed fonts after the registered and bundled ones. Renders then
    /// depend on the fonts of the machine they run on.
    pub system_fonts: bool,
    /// Stops the render between frames; a cancelled video render leaves no output file.
    pub cancel: Cancel,
    pub delay_timeout: Duration,
    /// The UI sets the entry may import beyond nsh/base's (an app's Rust crates).
    pub extensions: Extensions,
    pub encoding: Encoding,
    pub segments: Segments,
    /// Write a JSON stage-timing report to this path when rendering finishes.
    pub timings: Option<PathBuf>,
    /// Reuse and store encoded segments in this directory when `--segments` splits the render.
    pub cache: Option<PathBuf>,
    /// Drain rendered frames without invoking an encoder backend, for measuring pure render throughput.
    pub null_encoder: bool,
    pub renderer: Renderer,
}

impl RenderJob {
    /// An H.264 job at full scale with the default painters.
    pub fn new(entry: impl Into<PathBuf>, output: impl Into<PathBuf>) -> Self {
        Self {
            entry: entry.into(),
            composition: None,
            fps: None,
            output: output.into(),
            codec: Codec::H264,
            crf: None,
            bitrate: None,
            hardware: Hardware::Auto,
            backend: Backend::Auto,
            frames: None,
            concurrency: None,
            scale: 1.0,
            props: None,
            frame_hashes: None,
            motion_blur: None,
            system_fonts: false,
            cancel: Cancel::new(),
            delay_timeout: DriverOptions::default().delay_timeout,
            extensions: Extensions::default(),
            encoding: Encoding::default(),
            segments: Segments::Off,
            timings: None,
            cache: None,
            null_encoder: false,
            renderer: Renderer::Auto,
        }
    }
}

/// What a finished video render produced.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderSummary {
    pub frames: u32,
    /// Frames rasterized.
    pub painted: u32,
    /// Frames whose display list matched the previous painted frame's and that reused its pixels.
    pub deduped: u32,
    pub elapsed: Duration,
    /// Frames per second of wall time, not the composition's frame rate.
    pub fps: f64,
    pub output: PathBuf,
    /// Native pieces and style effects the video does not draw, with how often: empty when it draws them all.
    pub left_out: Vec<(String, u64)>,
    /// True when a GIF, which has no sound, dropped the composition's audio.
    pub audio_left_out: bool,
}

/// Frame-stepping and painting progress, delivered on the caller's thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// The last frame the engine stepped (it runs ahead of the painters).
    pub frame: u32,
    /// The number of frames the job renders.
    pub total: u32,
    /// Frames rasterized so far.
    pub painted: u32,
    /// Held frames written so far.
    pub deduped: u32,
}

impl Progress {
    /// Frames written to the output so far.
    pub fn done(&self) -> u32 {
        self.painted + self.deduped
    }
}

/// The format a still or a frame sequence is written in. PNG keeps alpha. JPEG has none, so a frame is
/// composited over opaque black first. The frame already holds its background, so black is all that goes under it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImageFormat {
    #[default]
    Png,
    /// `quality` is 1 to 100.
    Jpeg {
        quality: u8,
    },
    WebP {
        quality: u8,
    },
}

/// One frame to PNG, or to JPEG.
#[derive(Clone, Debug)]
pub struct StillJob {
    pub entry: PathBuf,
    pub composition: Option<String>,
    pub output: PathBuf,
    /// The composition frame to render.
    pub frame: u32,
    pub scale: f32,
    pub props: Option<Value>,
    /// The encoding; the CLI picks it from the output extension.
    pub format: ImageFormat,
    /// Motion blur; `None` uses the composition's setting.
    pub motion_blur: Option<MotionBlur>,
    /// The composition's frame rate, replacing its own (`--fps`); `None` keeps it.
    pub fps: Option<f64>,
    /// Fall back to the system's installed fonts after the registered and bundled ones. Renders then
    /// depend on the fonts of the machine they run on.
    pub system_fonts: bool,
    /// Stops the render between frames.
    pub cancel: Cancel,
    pub delay_timeout: Duration,
    pub crop: Option<Crop>,
    /// The UI sets the entry may import beyond nsh/base's (an app's Rust crates).
    pub extensions: Extensions,
    pub renderer: Renderer,
}

impl StillJob {
    pub fn new(entry: impl Into<PathBuf>, output: impl Into<PathBuf>) -> Self {
        Self {
            entry: entry.into(),
            composition: None,
            fps: None,
            output: output.into(),
            frame: 0,
            crop: None,
            format: ImageFormat::Png,
            motion_blur: None,
            scale: 1.0,
            props: None,
            system_fonts: false,
            cancel: Cancel::new(),
            delay_timeout: DriverOptions::default().delay_timeout,
            extensions: Extensions::default(),
            renderer: Renderer::Auto,
        }
    }
}

/// What a still render produced.
#[derive(Clone, Debug, PartialEq)]
pub struct StillSummary {
    pub frame: u32,
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub elapsed: Duration,
}

/// A PNG sequence job.
#[derive(Clone, Debug)]
pub struct FramesJob {
    pub entry: PathBuf,
    pub composition: Option<String>,
    /// The directory that receives `frame-00000.png` and so on.
    pub output: PathBuf,
    pub frames: Option<FrameSpan>,
    pub concurrency: Option<usize>,
    pub scale: f32,
    pub props: Option<Value>,
    /// The encoding of every frame.
    pub format: ImageFormat,
    pub every: u32,
    pub frame_pattern: Option<String>,
    /// Motion blur; `None` uses the composition's setting.
    pub motion_blur: Option<MotionBlur>,
    /// The composition's frame rate, replacing its own (`--fps`); `None` keeps it.
    pub fps: Option<f64>,
    /// Fall back to the system's installed fonts after the registered and bundled ones. Renders then
    /// depend on the fonts of the machine they run on.
    pub system_fonts: bool,
    /// Stops the render between frames; frames already written are kept.
    pub cancel: Cancel,
    pub delay_timeout: Duration,
    /// The UI sets the entry may import beyond nsh/base's (an app's Rust crates).
    pub extensions: Extensions,
    pub renderer: Renderer,
}

impl FramesJob {
    pub fn new(entry: impl Into<PathBuf>, output: impl Into<PathBuf>) -> Self {
        Self {
            entry: entry.into(),
            composition: None,
            fps: None,
            output: output.into(),
            format: ImageFormat::Png,
            every: 1,
            frame_pattern: None,
            motion_blur: None,
            frames: None,
            concurrency: None,
            scale: 1.0,
            props: None,
            system_fonts: false,
            cancel: Cancel::new(),
            delay_timeout: DriverOptions::default().delay_timeout,
            extensions: Extensions::default(),
            renderer: Renderer::Auto,
        }
    }
}

/// What a PNG sequence render produced.
#[derive(Clone, Debug, PartialEq)]
pub struct FramesSummary {
    pub frames: u32,
    pub dir: PathBuf,
    pub elapsed: Duration,
}

/// Renders a composition to a video file. The callback runs on the calling
/// thread, once per stepped or written frame.
pub fn render(job: &RenderJob, progress: impl FnMut(Progress) + Send + 'static) -> Result<RenderSummary, Error> {
    if !job.null_encoder && Container::from_path(&job.output).is_ok_and(Container::is_audio_only) {
        return Err(Error::invalid(format!("{} is an audio file; render it with render_audio", job.output.display())));
    }
    if !job.null_encoder {
        check_job(job)?;
    }
    let started = Instant::now();
    let profiler = Arc::new(Profiler::default());
    let config = RunConfig {
        entry: job.entry.clone(),
        composition: job.composition.clone(),
        scale: job.scale,
        fps: job.fps,
        props: job.props.clone(),
        frames: job.frames,
        delay_timeout: job.delay_timeout,
        concurrency: job.concurrency,
        frame_hashes: job.frame_hashes.clone(),
        motion_blur: job.motion_blur,
        system_fonts: job.system_fonts,
        cancel: job.cancel.clone(),
        extensions: job.extensions.clone(),
        segments: job.segments,
        profiler: profiler.clone(),
        renderer: job.renderer,
        mode: Mode::Video {
            output: job.output.clone(),
            codec: job.codec,
            crf: job.crf,
            bitrate: job.bitrate,
            hardware: job.hardware,
            backend: job.backend,
            encoding: job.encoding.clone(),
            null_encoder: job.null_encoder,
            cache: job.cache.clone(),
        },
    };
    let (outcome, painted, deduped) = spawn(config, progress)?;
    let elapsed = started.elapsed();
    let fps = f64::from(outcome.frames) / elapsed.as_secs_f64().max(f64::EPSILON);
    if let Some(path) = &job.timings {
        write_timings(path, &profiler.report(elapsed, &outcome, deduped, fps))?;
    }
    Ok(RenderSummary {
        frames: outcome.frames,
        painted,
        deduped,
        elapsed,
        fps,
        output: outcome.output,
        left_out: outcome.left_out,
        audio_left_out: outcome.audio_left_out,
    })
}

/// Renders one composition frame to a PNG.
pub fn render_still(job: &StillJob) -> Result<StillSummary, Error> {
    let started = Instant::now();
    let config = RunConfig {
        entry: job.entry.clone(),
        composition: job.composition.clone(),
        scale: job.scale,
        fps: job.fps,
        props: job.props.clone(),
        frames: Some(FrameRange { start: job.frame, end: job.frame }.into()),
        delay_timeout: job.delay_timeout,
        concurrency: Some(1),
        frame_hashes: None,
        motion_blur: job.motion_blur,
        system_fonts: job.system_fonts,
        cancel: job.cancel.clone(),
        extensions: job.extensions.clone(),
        segments: Segments::Off,
        profiler: Arc::new(Profiler::default()),
        renderer: job.renderer,
        mode: Mode::Still { path: job.output.clone(), format: job.format, crop: job.crop },
    };
    let (outcome, _, _) = spawn(config, |_| {})?;
    Ok(StillSummary {
        frame: job.frame,
        path: job.output.clone(),
        width: outcome.width,
        height: outcome.height,
        elapsed: started.elapsed(),
    })
}

/// Renders a frame range to `frame-00000.png` files in a directory. The
/// callback runs on the calling thread like [`render`]'s.
pub fn render_frames(job: &FramesJob, progress: impl FnMut(Progress) + Send + 'static) -> Result<FramesSummary, Error> {
    let started = Instant::now();
    let config = RunConfig {
        entry: job.entry.clone(),
        composition: job.composition.clone(),
        scale: job.scale,
        fps: job.fps,
        props: job.props.clone(),
        frames: job.frames,
        delay_timeout: job.delay_timeout,
        concurrency: job.concurrency,
        frame_hashes: None,
        motion_blur: job.motion_blur,
        system_fonts: job.system_fonts,
        cancel: job.cancel.clone(),
        extensions: job.extensions.clone(),
        segments: Segments::Off,
        profiler: Arc::new(Profiler::default()),
        renderer: job.renderer,
        mode: Mode::Sequence {
            dir: job.output.clone(),
            format: job.format,
            every: job.every,
            pattern: job.frame_pattern.clone(),
        },
    };
    let (outcome, _, _) = spawn(config, progress)?;
    Ok(FramesSummary { frames: outcome.frames, dir: job.output.clone(), elapsed: started.elapsed() })
}

/// The compositions a TSX entry registers, without selecting one.
pub fn compositions(entry: &Path) -> Result<Vec<CompositionMeta>, Error> {
    compositions_with(entry, &Extensions::default())
}

/// [`compositions`] for an entry that imports beyond nsh/base's UI sets.
pub fn compositions_with(entry: &Path, extensions: &Extensions) -> Result<Vec<CompositionMeta>, Error> {
    let bundle = compile_with(entry, &CompileOptions { extensions: extensions.clone(), ..CompileOptions::default() })?;
    let viewport = Size::new(Points(1920.0), Points(1080.0));
    let mut driver = Driver::start(&bundle, viewport, 1.0, nsh_core::ApproxTextEngine)?;
    driver.resolve_compositions(None)?;
    Ok(driver.compositions())
}

#[derive(Debug, Default)]
struct Profiler {
    bundle_ns: AtomicU64,
    audio_prepass_ns: AtomicU64,
    step_ns: AtomicU64,
    paint_ns: AtomicU64,
    encode_ns: AtomicU64,
    cache_hits: AtomicU64,
    zero_copy_frames: AtomicU64,
}

impl Profiler {
    fn add_bundle(&self, elapsed: Duration) {
        self.bundle_ns.fetch_add(elapsed.as_nanos() as u64, Ordering::Relaxed);
    }

    fn add_audio_prepass(&self, elapsed: Duration) {
        self.audio_prepass_ns.fetch_add(elapsed.as_nanos() as u64, Ordering::Relaxed);
    }

    fn add_step(&self, elapsed: Duration) {
        self.step_ns.fetch_add(elapsed.as_nanos() as u64, Ordering::Relaxed);
    }

    fn add_paint(&self, elapsed: Duration) {
        self.paint_ns.fetch_add(elapsed.as_nanos() as u64, Ordering::Relaxed);
    }

    fn add_encode(&self, elapsed: Duration) {
        self.encode_ns.fetch_add(elapsed.as_nanos() as u64, Ordering::Relaxed);
    }

    fn record_cache_hit(&self) {
        self.cache_hits.fetch_add(1, Ordering::Relaxed);
    }

    #[cfg(target_os = "macos")]
    fn record_zero_copy(&self) {
        self.zero_copy_frames.fetch_add(1, Ordering::Relaxed);
    }

    fn report(&self, total: Duration, outcome: &RunOutcome, deduped: u32, fps: f64) -> Value {
        json!({
            "bundle_ms": ns_to_ms(self.bundle_ns.load(Ordering::Relaxed)),
            "audio_prepass_ms": ns_to_ms(self.audio_prepass_ns.load(Ordering::Relaxed)),
            "step_ms": ns_to_ms(self.step_ns.load(Ordering::Relaxed)),
            "paint_ms": ns_to_ms(self.paint_ns.load(Ordering::Relaxed)),
            "encode_ms": ns_to_ms(self.encode_ns.load(Ordering::Relaxed)),
            "total_ms": total.as_secs_f64() * 1000.0,
            "frames": outcome.frames,
            "held_frames": deduped,
            "cache_hits": self.cache_hits.load(Ordering::Relaxed),
            "zero_copy_frames": self.zero_copy_frames.load(Ordering::Relaxed),
            "width": outcome.width,
            "height": outcome.height,
            "fps": fps,
            "segments": outcome.segments,
        })
    }
}

fn ns_to_ms(ns: u64) -> f64 {
    ns as f64 / 1_000_000.0
}

fn write_timings(path: &Path, report: &Value) -> Result<(), Error> {
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|error| Error::io(format!("creating {}", parent.display()), error))?;
    }
    let mut text = serde_json::to_string_pretty(report)
        .map_err(|error| Error::engine(format!("formatting timings JSON: {error}")))?;
    text.push('\n');
    std::fs::write(path, text).map_err(|error| Error::io(format!("writing {}", path.display()), error))
}

#[derive(Clone, Debug)]
struct RunConfig {
    entry: PathBuf,
    composition: Option<String>,
    scale: f32,
    fps: Option<f64>,
    props: Option<Value>,
    frames: Option<FrameSpan>,
    delay_timeout: Duration,
    concurrency: Option<usize>,
    frame_hashes: Option<PathBuf>,
    motion_blur: Option<MotionBlur>,
    system_fonts: bool,
    cancel: Cancel,
    extensions: Extensions,
    segments: Segments,
    profiler: Arc<Profiler>,
    renderer: Renderer,
    mode: Mode,
}

#[derive(Clone, Debug)]
enum Mode {
    Video {
        output: PathBuf,
        codec: Codec,
        crf: Option<u8>,
        bitrate: Option<u64>,
        hardware: Hardware,
        backend: Backend,
        encoding: Encoding,
        null_encoder: bool,
        cache: Option<PathBuf>,
    },
    Sequence {
        dir: PathBuf,
        format: ImageFormat,
        every: u32,
        pattern: Option<String>,
    },
    Still {
        path: PathBuf,
        format: ImageFormat,
        crop: Option<Crop>,
    },
}

struct RunOutcome {
    output: PathBuf,
    frames: u32,
    width: u32,
    height: u32,
    segments: u32,
    left_out: Vec<(String, u64)>,
    audio_left_out: bool,
}

/// The kinds a video can leave out, in the order they are named: native pieces, navigation headers and style
/// effects it cannot express. A GPU view is drawn when it has a renderer, so only one without counts here.
const LEFT_OUT: [&str; 6] =
    ["Component", "ComponentProps", "NativeProps", "GpuView", "Navigation header", "unsupported style effects"];

/// What a render left out, by kind, for the kinds it left views out of; `views` counts the distinct
/// views of a kind.
fn left_out(views: impl Fn(&str) -> usize) -> Vec<(String, u64)> {
    LEFT_OUT
        .iter()
        .filter_map(|kind| {
            let count = views(kind);
            (count > 0).then(|| ((*kind).to_owned(), count as u64))
        })
        .collect()
}

/// How many settle rounds one sub-frame spends on scroll reports: each round lets the engine answer the one
/// before, mounting the cells the offsets show.
const MAX_SCROLL_ROUNDS: usize = 4;

/// Reports the first frame of each shader this sub-frame mounted (`onReady`), before the frame is built, so the
/// app sees it ready before the next frame. A program the device refuses fails the render.
fn report_shaders(
    driver: &mut Driver<SkiaTextEngine>,
    scene: &mut Scene,
    gpu: Option<&nsh_render::Gpu>,
    checked: &mut bool,
) -> Result<(), Error> {
    for (id, revision) in scene.take_new_shaders() {
        // Without a device (the audio pre-pass) a shader is reported ready and nothing is prepared: a render with no
        // device fails at its first painted shader, as before.
        let Some(gpu) = gpu else {
            driver.report_shader_ready(id, revision);
            continue;
        };
        require_gpu(gpu, checked)?;
        let Some(shader) = scene.shader_program(id) else {
            continue;
        };
        if let Err(message) = gpu.prepare(&shader) {
            return Err(Error::Render(nsh_render::RenderError::Shader { message }));
        }
        driver.report_shader_ready(id, revision);
    }
    Ok(())
}

/// Fails the render when this machine has no GPU adapter. Asked once per job, the first time a shader is needed.
fn require_gpu(gpu: &nsh_render::Gpu, checked: &mut bool) -> Result<(), Error> {
    if *checked {
        return Ok(());
    }
    if !gpu.available() {
        return Err(Error::Render(nsh_render::RenderError::Shader { message: nsh_render::NO_ADAPTER.to_owned() }));
    }
    *checked = true;
    Ok(())
}

/// Reports the scroll offsets this sub-frame changed, and settles the engine at the same time, so the list the
/// sub-frame paints already holds the cells its offsets show. A sub-frame without scroll changes costs nothing.
///
/// The batches that `report_finished` parked stay parked, as they do when nothing scrolls: they reach the
/// next step, so a timing() completion lands in the same frame whether or not a list moved.
fn report_scrolls(driver: &mut Driver<SkiaTextEngine>, scene: &mut Scene, time: f64) -> Result<(), Error> {
    let mut parked = Vec::new();
    for round in 0..MAX_SCROLL_ROUNDS {
        let events = scene.take_scroll_events();
        if events.is_empty() {
            break;
        }
        if round == 0 {
            parked = driver.take_pending();
        }
        for event in events {
            driver.report_scroll(event.id, event.offset, event.applied);
        }
        for batch in driver.settle_batches()? {
            scene.apply(&batch);
        }
        let finished = scene.tick(time);
        driver.report_finished(finished)?;
        parked.extend(driver.take_pending());
    }
    driver.restore_pending(parked);
    Ok(())
}

#[derive(Debug)]
enum Event {
    /// The encoders' cancel handles, sent once each encoder has started.
    Encoders(Vec<EncoderCancel>),
    /// The decoders of `<Video>` pictures, which the cancel clock kills with the encoder.
    Decoders(DecoderKill),
    Stepped {
        frame: u32,
        total: u32,
    },
    Wrote {
        duplicate: bool,
    },
    Hash {
        index: u32,
        digest: [u8; 32],
    },
}

/// The failures of a render's paint and pump threads. `first` is the first real failure recorded: the engine's
/// "paint workers stopped" is a consequence of it, so it gives way when this is set. `failed` is set as soon as a
/// failure is recorded, so the stepping loop ends at its next frame instead of feeding threads that will not finish.
#[derive(Default)]
struct Failures {
    first: Mutex<Option<Error>>,
    failed: AtomicBool,
}

type FailureSlot = Arc<Failures>;

fn record_failure(slot: &FailureSlot, error: Error) {
    {
        let mut failure = slot.first.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if failure.is_none() {
            *failure = Some(error);
        }
    }
    slot.failed.store(true, Ordering::Release);
}

/// One unit of painter work.
enum Task {
    Paint {
        sink: Arc<Sink>,
        index: u32,
        key: [u8; 32],
        list: DisplayList,
    },
    /// The sub-frames of one output frame: each distinct list with the number of sub-frames it covers.
    Blend {
        sink: Arc<Sink>,
        index: u32,
        key: [u8; 32],
        parts: Vec<(DisplayList, u32)>,
        total: u32,
    },
    Duplicate {
        sink: Arc<Sink>,
        index: u32,
    },
}

struct FrameJob {
    index: u32,
    kind: FrameKind,
}

enum FrameKind {
    Paint(Frame),
    Duplicate,
}

#[derive(Clone)]
enum Sink {
    /// Hand the frame to the pump, which writes it to ffmpeg in order.
    Pump(SyncSender<FrameJob>),
    /// Write `frame-00000.png` (or `.jpg`) and so on. `flatten` is set for JPEG, which has no alpha.
    Sequence {
        sequence: ImageSequence,
        flatten: bool,
    },
    Still {
        path: PathBuf,
        format: ImageFormat,
        crop: Option<Crop>,
    },
}

impl Sink {
    fn store(&self, index: u32, frame: Frame, events: &Sender<Event>) -> Result<(), Error> {
        match self {
            Self::Pump(sender) => sender
                .send(FrameJob { index, kind: FrameKind::Paint(frame) })
                .map_err(|_| Error::Media(nsh_media::MediaError::Writer(PUMP_STOPPED.into()))),
            Self::Sequence { sequence, flatten } => {
                let frame = if *flatten { flatten_over_black(&frame)? } else { frame };
                sequence.write(u64::from(index), &frame)?;
                let _ = events.send(Event::Wrote { duplicate: false });
                Ok(())
            }
            Self::Still { path, format, crop } => {
                let frame = match crop {
                    Some(crop) => nsh_media::crop(&frame, crop.x, crop.y, crop.width, crop.height)?,
                    None => frame,
                };
                match format {
                    ImageFormat::Png => nsh_media::write_png(path, &frame)?,
                    ImageFormat::Jpeg { quality } => {
                        write_jpeg(path, &flatten_over_black(&frame)?, *quality)?;
                    }
                    ImageFormat::WebP { quality } => {
                        let bytes = encode_webp(&frame, *quality)?;
                        std::fs::write(path, bytes)
                            .map_err(|error| Error::io(format!("writing {}", path.display()), error))?;
                    }
                }
                let _ = events.send(Event::Wrote { duplicate: false });
                Ok(())
            }
        }
    }

    fn duplicate(&self, index: u32) -> Result<(), Error> {
        let Self::Pump(sender) = self else {
            // Held frames are dispatched only for video renders, and every video
            // render writes through the pump.
            unreachable!("a still sink cannot receive a held frame");
        };
        sender
            .send(FrameJob { index, kind: FrameKind::Duplicate })
            .map_err(|_| Error::Media(nsh_media::MediaError::Writer(PUMP_STOPPED.into())))
    }
}

/// Refuses options that the chosen encoder cannot honour, before the engine starts.
fn check_job(job: &RenderJob) -> Result<(), Error> {
    nsh_media::check_backend(job.backend, job.codec).map_err(Error::Media)?;
    // HEVC with alpha has no software encoder, so this is refused before the engine starts, not by the encoder.
    if job.codec == Codec::HevcAlpha && job.hardware == Hardware::Software {
        return Err(Error::invalid("HEVC with alpha needs VideoToolbox; use --hardware auto"));
    }
    // AVAssetWriter writes HEVC with alpha to .mov only, so the native backend refuses .mp4 before the engine starts.
    if job.codec == Codec::HevcAlpha
        && job.backend == Backend::Native
        && matches!(nsh_media::Container::from_path(&job.output), Ok(nsh_media::Container::Mp4))
    {
        return Err(Error::invalid(
            "the native encoder writes HEVC with alpha to .mov only; use .mov or --encoder ffmpeg",
        ));
    }
    // VideoToolbox exists only on macOS; the native backend would otherwise take it as auto on Windows and Linux.
    if job.backend == Backend::Native && job.hardware == Hardware::VideoToolbox && !cfg!(target_os = "macos") {
        return Err(Error::invalid("--hardware videotoolbox is only available on macOS"));
    }
    // The native Windows and Linux encoders honour the software and auto choices; AVFoundation ignores the option.
    if job.backend == Backend::Native && job.hardware != Hardware::Auto && cfg!(target_os = "macos") {
        return Err(Error::invalid(
            "--hardware selects the ffmpeg encoder's VideoToolbox or software path; drop it with --encoder native",
        ));
    }
    Ok(())
}

fn spawn(
    config: RunConfig,
    mut progress: impl FnMut(Progress) + Send + 'static,
) -> Result<(RunOutcome, u32, u32), Error> {
    let hash_path = config.frame_hashes.clone();
    let cancel = config.cancel.clone();
    let (events, received) = mpsc::channel();
    let handle = thread::Builder::new()
        .name("nsh-motion-engine".into())
        .stack_size(ENGINE_STACK_BYTES)
        .spawn(move || run(config, events))
        .map_err(|error| Error::io("spawning the render thread", error))?;

    let mut state = Progress::default();
    let mut hashes: BTreeMap<u32, [u8; 32]> = BTreeMap::new();
    // The caller is the one thread that is free while a stalled pipeline holds the others, so it runs
    // the cancel clock: at once after a cancel it kills the decoders, and CANCEL_GRACE after it the encoder, which
    // ends a write blocked on it.
    let mut encoders: Vec<EncoderCancel> = Vec::new();
    let mut decoders: Vec<DecoderKill> = Vec::new();
    let mut cancelled_at: Option<Instant> = None;
    loop {
        let event = match received.recv_timeout(CANCEL_POLL) {
            Ok(event) => Some(event),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let mut changed = false;
        match event {
            Some(Event::Encoders(cancels)) => encoders.extend(cancels),
            Some(Event::Decoders(kill)) => decoders.push(kill),
            Some(Event::Stepped { frame, total }) => {
                state.frame = frame;
                state.total = total;
                changed = true;
            }
            Some(Event::Wrote { duplicate }) => {
                if duplicate {
                    state.deduped += 1;
                } else {
                    state.painted += 1;
                }
                changed = true;
            }
            Some(Event::Hash { index, digest }) => {
                hashes.insert(index, digest);
                changed = true;
            }
            None => {}
        }
        if changed {
            progress(state);
        }
        if cancelled_at.is_none() && cancel.is_cancelled() {
            cancelled_at = Some(Instant::now());
        }
        // A read blocked on a decoder ends now, not after the encoder's grace. A decoder started after the cancel is
        // killed on a later pass.
        if cancelled_at.is_some() {
            for decoders in &decoders {
                decoders.kill_all();
            }
        }
        if cancelled_at.is_some_and(|at| at.elapsed() >= CANCEL_GRACE) {
            for cancel in encoders.drain(..) {
                cancel.kill();
            }
        }
    }

    let outcome = match handle.join() {
        Ok(result) => result?,
        Err(_) => return Err(Error::engine("the render thread panicked")),
    };
    if let Some(path) = hash_path {
        write_hashes(&path, &hashes)?;
    }
    Ok((outcome, state.painted, state.deduped))
}

/// The engine thread. Once the render is cancelled, what it ends with is the cancel: a decoder the cancel clock killed
/// fails its read, and that failure is a consequence of the cancel.
fn run(config: RunConfig, events: Sender<Event>) -> Result<RunOutcome, Error> {
    let cancel = config.cancel.clone();
    match run_pass(config, events) {
        Err(error) if cancel.is_cancelled() && !matches!(error, Error::Cancelled) => Err(Error::Cancelled),
        result => result,
    }
}

fn run_pass(config: RunConfig, events: Sender<Event>) -> Result<RunOutcome, Error> {
    if config.cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    if !config.scale.is_finite() || config.scale <= 0.0 {
        return Err(Error::invalid(format!("scale must be positive, got {}", config.scale)));
    }
    let concurrency = config.concurrency.unwrap_or_else(default_concurrency);
    if !(1..=MAX_CONCURRENCY).contains(&concurrency) {
        return Err(Error::invalid(format!("concurrency must be between 1 and {MAX_CONCURRENCY}, got {concurrency}")));
    }
    if let Some(blur) = config.motion_blur {
        MotionBlur::new(blur.samples, blur.shutter_angle)?;
    }
    if let Mode::Sequence { format, .. } | Mode::Still { format, .. } = &config.mode {
        check_format(*format)?;
    }
    if let Mode::Sequence { every: 0, .. } = &config.mode {
        return Err(Error::invalid("--every must be at least 1"));
    }
    if config.renderer == Renderer::Gpu {
        gpu_ready()?;
    }
    let profiler = config.profiler.clone();
    let video = matches!(config.mode, Mode::Video { .. });
    let null_encoder = matches!(config.mode, Mode::Video { null_encoder: true, .. });
    let output = match &config.mode {
        Mode::Video { output, .. } => output.clone(),
        Mode::Sequence { dir, .. } => dir.clone(),
        Mode::Still { path, .. } => path.clone(),
    };

    let bundle_started = Instant::now();
    let bundle = compile_with(
        &config.entry,
        &CompileOptions { extensions: config.extensions.clone(), fps: config.fps, ..CompileOptions::default() },
    )?;
    profiler.add_bundle(bundle_started.elapsed());
    let muted = matches!(&config.mode, Mode::Video { encoding, .. } if encoding.muted);
    let (audio, audio_meta) = if video && !muted && bundle_may_emit_audio(&bundle) {
        let audio_started = Instant::now();
        let (clips, meta) = collect_audio(
            &bundle,
            AudioPass {
                props: config.props.as_ref(),
                composition: config.composition.as_deref(),
                system_fonts: config.system_fonts,
                motion_blur: config.motion_blur,
                scale: config.scale,
                delay_timeout: config.delay_timeout,
            },
            &config.cancel,
        )?;
        profiler.add_audio_prepass(audio_started.elapsed());
        (clips, Some(meta))
    } else {
        (Vec::new(), None)
    };

    // One GPU per job: its device opens with the first shader frame, and no other job shares it.
    let gpu = nsh_render::Gpu::lazy();
    let views = nsh_render::ViewsDevice::lazy();
    let images = ImageStore::default();
    // The `<Video>` pictures are decoded on the engine thread, in frame order. Their clips are probed here, once,
    // for the sound too; the cancel clock kills their decoders with the encoder.
    let decoders_killer = DecoderKill::default();
    let _ = events.send(Event::Decoders(decoders_killer.clone()));
    let cancel = config.cancel.clone();
    let step_start_started = Instant::now();
    let mut stepper = Stepper::start(
        &bundle,
        StepSetup {
            scale: config.scale,
            props: config.props.as_ref(),
            composition: config.composition.as_deref(),
            motion_blur: config.motion_blur,
            system_fonts: config.system_fonts,
            decoders: decoders_killer,
            gpu: Some(gpu.clone()),
            views: Some(views.clone()),
            warnings: true,
            delay_timeout: config.delay_timeout,
            images: images.clone(),
        },
        move || cancel.is_cancelled(),
    )?;
    profiler.add_step(step_start_started.elapsed());
    if let Some(expected) = audio_meta.filter(|expected| expected != stepper.meta()) {
        return Err(Error::Metadata(format!(
            "composition `{}` resolved differently in the audio pre-pass and the frames",
            expected.id
        )));
    }
    let assets = stepper.assets();
    let meta = stepper.meta().clone();
    let fonts = stepper.fonts();
    let range = resolve_range(config.frames, &meta)?;
    if let Mode::Sequence { every, .. } = &config.mode
        && painted_frames(range, *every) == 0
    {
        return Err(Error::invalid(format!(
            "--every {every} selects no frame of the range {}-{}",
            range.start, range.end
        )));
    }
    let width = ((meta.width as f32) * config.scale).round().max(1.0) as u32;
    let height = ((meta.height as f32) * config.scale).round().max(1.0) as u32;
    let size = FrameSize::new(width, height);
    if let Mode::Still { crop: Some(crop), .. } = &config.mode {
        check_crop(*crop, size)?;
    }
    let background = meta.background.0.to_be_bytes();
    let alpha_background = background[3] < 255;
    // A codec without alpha is flattened over black. VP9 keeps its alpha as yuva420p, set below.
    let video_flatten = match &config.mode {
        Mode::Video { codec, .. } => {
            alpha_background
                && !matches!(
                    codec,
                    Codec::HevcAlpha | Codec::ProRes4444 | Codec::Vp9 | Codec::Gif | Codec::WebpAnim | Codec::Apng
                )
        }
        _ => false,
    };

    let silent = matches!(config.mode, Mode::Video { codec: Codec::Gif | Codec::WebpAnim | Codec::Apng, .. });
    let audio_left_out = silent && !audio.is_empty();
    let counts = match &config.mode {
        Mode::Video { codec, backend, hardware, null_encoder, .. } => {
            let counts = segment_frame_counts(config.segments, range.count(), meta.fps)?;
            if !*null_encoder && !matches!(config.segments, Segments::Off) {
                check_segmenting(*codec, *backend, *hardware)?;
            }
            counts
        }
        Mode::Sequence { .. } | Mode::Still { .. } => vec![range.count()],
    };
    let mut first = Vec::with_capacity(counts.len());
    let mut next_first = range.start;
    for &count in &counts {
        first.push(next_first);
        next_first += count;
    }
    let planar_wanted = !null_encoder
        && !alpha_background
        && config.frame_hashes.is_none()
        && size.width.is_multiple_of(2)
        && size.height.is_multiple_of(2)
        && matches!(
            &config.mode,
            Mode::Video { codec: Codec::H264 | Codec::Hevc | Codec::Vp9 | Codec::Av1, backend, encoding, .. }
                if (*backend == Backend::Ffmpeg || *backend == Backend::Auto && ffmpeg_installed())
                    && encoding.pixel_format.is_none_or(|format| format == PixelFormat::Yuv420p)
        );
    let layout = if planar_wanted { FrameLayout::Nv12 } else { FrameLayout::Rgba };
    let failures: FailureSlot = Arc::default();
    let mut partial: Option<PartialVideo> = None;
    let mut segment_dir: Option<PartialVideo> = None;
    let mut join: Option<JoinPlan> = None;
    let mut cached_lanes = vec![false; counts.len()];
    let mut cached_writes: Vec<(SegmentCacheEntry, PartialVideo)> = Vec::new();
    let target = match &config.mode {
        Mode::Video { null_encoder: true, .. } => LaneTarget::Null,
        Mode::Video { output, codec, crf, bitrate, hardware, backend, encoding, cache, .. } => {
            let fps = fps_from_f64(meta.fps)?;
            check_output(output)?;
            if let Some(format) = encoding.pixel_format
                && *codec == Codec::Vp9
                && alpha_background
                && format != PixelFormat::Yuva420p
            {
                return Err(Error::invalid(format!(
                    "--pixel-format {format} would drop the alpha of this transparent composition, which VP9 keeps as yuva420p; leave --pixel-format unset or make the background opaque"
                )));
            }
            // Reserved before the encoder is configured, so any later failure removes the reserved file.
            let temp = partial_path(output)
                .map_err(|error| Error::io(format!("reserving a partial video next to {}", output.display()), error))?;
            partial = Some(PartialVideo { path: temp.clone(), cancel: config.cancel.clone(), keep: false });
            config.cancel.open_partial(temp.clone());
            let segmented = counts.len() > 1;
            let (files, directory): (Vec<PathBuf>, Option<PathBuf>) = if segmented {
                let parent = output.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
                let directory = tempfile::Builder::new()
                    .prefix(".nsh-segments-")
                    .tempdir_in(parent)
                    .map_err(|error| Error::io("creating the segment directory", error))?
                    .keep();
                segment_dir =
                    Some(PartialVideo { path: directory.clone(), cancel: config.cancel.clone(), keep: false });
                config.cancel.open_partial(directory.clone());
                let extension = output.extension().and_then(OsStr::to_str).unwrap_or_default();
                if let Some(cache_dir) = cache {
                    std::fs::create_dir_all(cache_dir)
                        .map_err(|error| Error::io(format!("creating segment cache {}", cache_dir.display()), error))?;
                    // Canonicalize so ffmpeg's concat list (written beside output) reaches relative cache paths.
                    let cache_dir = canonical(cache_dir).map_err(|error| {
                        Error::io(format!("resolving segment cache {}", cache_dir.display()), error)
                    })?;
                    let bundle_bytes = deterministic_bundle_bytes(&bundle);
                    let mut props_json = Vec::new();
                    match &config.props {
                        Some(value) => write_canonical_json(value, &mut props_json),
                        None => props_json.extend_from_slice(b"null"),
                    }
                    let font_fp = font_fingerprint(&assets, &fonts)?;
                    let pix_fmt = effective_pixel_format(*codec, alpha_background, encoding.pixel_format);
                    let key_params = SegmentKeyParams {
                        bundle_bytes: &bundle_bytes,
                        props_json: &props_json,
                        composition_id: &meta.id,
                        width,
                        height,
                        scale: config.scale,
                        fps: meta.fps,
                        codec: *codec,
                        crf: *crf,
                        bitrate: *bitrate,
                        pixel_format: pix_fmt,
                        encoding,
                        alpha_background,
                        motion_blur: config.motion_blur.or(meta.motion_blur),
                        extension,
                        font_fingerprint: &font_fp,
                    };
                    let mut files = Vec::with_capacity(counts.len());
                    let dot_ext = if extension.is_empty() { String::new() } else { format!(".{extension}") };
                    for (index, (&start, &count)) in first.iter().zip(&counts).enumerate() {
                        let end = start + count.saturating_sub(1);
                        let key = segment_cache_key(&key_params, start, end);
                        let final_path = segment_cache_path(&cache_dir, &key, extension);
                        if config.frame_hashes.is_none() && is_cached_segment_file(&final_path) {
                            profiler.record_cache_hit();
                            cached_lanes[index] = true;
                            files.push(final_path);
                        } else {
                            let temp_path = tempfile::Builder::new()
                                .prefix(".segment-")
                                .suffix(&dot_ext)
                                .tempfile_in(&cache_dir)
                                .map_err(|error| {
                                    Error::io(
                                        format!("reserving cached segment {index} in {}", cache_dir.display()),
                                        error,
                                    )
                                })?
                                .into_temp_path()
                                .keep()
                                .map_err(|error| {
                                    Error::io(
                                        format!("reserving cached segment {index} in {}", cache_dir.display()),
                                        error.error,
                                    )
                                })?;
                            config.cancel.open_partial(temp_path.clone());
                            cached_writes.push((
                                SegmentCacheEntry { lane: index, final_path },
                                PartialVideo { path: temp_path.clone(), cancel: config.cancel.clone(), keep: false },
                            ));
                            files.push(temp_path);
                        }
                    }
                    (files, Some(directory))
                } else {
                    let files = (0..counts.len())
                        .map(|index| directory.join(format!("segment-{index:03}.{extension}")))
                        .collect();
                    (files, Some(directory))
                }
            } else {
                (vec![temp.clone()], None)
            };
            let settings = VideoSettings {
                codec: *codec,
                crf: *crf,
                bitrate: *bitrate,
                hardware: *hardware,
                backend: *backend,
                encoding: encoding.clone(),
                size,
                fps,
                alpha_background,
                layout,
                loudness: meta.loudness,
            };
            for ((file, &count), &cached) in files.iter().zip(&counts).zip(&cached_lanes) {
                if !cached {
                    settings.encoder(file, count, segmented).validate().map_err(Error::Media)?;
                }
            }
            let range_start_s = f64::from(range.start) / meta.fps;
            let range_duration_s = f64::from(range.count()) / meta.fps;
            let inputs = if silent {
                Vec::new()
            } else {
                audio_inputs(&audio, &assets, stepper.videos(), range_start_s, range_duration_s)?
            };
            if let Some(directory) = directory {
                let mut joined = settings.encoder(&temp, range.count(), true);
                joined.validate().map_err(Error::Media)?;
                joined.audio = inputs.clone();
                joined.loudness = meta.loudness;
                join = Some(JoinPlan { config: joined, files: files.clone(), list: directory.join("segments.txt") });
            }
            LaneTarget::Video { settings, files, inputs, segmented }
        }
        Mode::Sequence { dir, format, pattern, .. } => LaneTarget::Frames {
            sink: Sink::Sequence {
                sequence: sequence_for(dir, *format, pattern.as_deref())?,
                flatten: matches!(format, ImageFormat::Jpeg { .. }),
            },
        },
        Mode::Still { path, format, crop } => {
            LaneTarget::Frames { sink: Sink::Still { path: path.clone(), format: *format, crop: *crop } }
        }
    };

    let every = match &config.mode {
        Mode::Sequence { every, .. } => *every,
        Mode::Video { .. } | Mode::Still { .. } => 1,
    };
    let window = match config.segments {
        Segments::Off => 1,
        Segments::Count(count) => count as usize,
        Segments::Auto => concurrency,
    };
    let last_uncached = cached_lanes.iter().rposition(|&cached| !cached);
    let last_step_frame = last_uncached.map(|lane| first[lane] + counts[lane].saturating_sub(1));
    let segments = counts.len() as u32;
    let total_to_paint = painted_frames(range, every);

    if let Some(last_step_frame) = last_step_frame {
        let shared = LaneShared {
            events: events.clone(),
            failures: failures.clone(),
            assets: assets.clone(),
            fonts: fonts.clone(),
            gpu: gpu.clone(),
            images: images.clone(),
            layout,
            pool: BufferPool::default(),
            cache: video.then(|| Arc::new(Mutex::new(FrameCache::default()))),
            profiler: profiler.clone(),
            cancel: config.cancel.clone(),
            hashes: config.frame_hashes.is_some(),
            flatten: video_flatten,
            opaque: !alpha_background,
            on_gpu: Arc::new(OnceLock::new()),
            #[cfg(target_os = "macos")]
            apple_pool: Arc::new(OnceLock::new()),
        };
        let on_gpu = shared.on_gpu.clone();
        let mut lanes = Lanes::start(concurrency, window, first, counts, target, shared)?;

        let mut last_painted: Option<([u8; 32], u32)> = None;
        let stepped = (|| -> Result<(), Error> {
            for frame in 0..=last_step_frame {
                if config.cancel.is_cancelled() {
                    return Err(Error::Cancelled);
                }
                // A painter or the pump failed: the failure is reported, and no more frames are stepped for it.
                if failures.failed.load(Ordering::Acquire) {
                    return Err(Error::engine(PAINTERS_STOPPED));
                }
                let in_range = frame >= range.start && frame % every == 0;
                let lane = in_range.then(|| lanes.lane_of(frame));
                let should_paint = lane.is_some_and(|lane| !cached_lanes[lane]);
                // Frames before the range or in cached segments are stepped with paint off so JS state stays exact.
                let step_started = Instant::now();
                let stepped = stepper.step(frame, should_paint)?;
                profiler.add_step(step_started.elapsed());
                let (Some(lane), Some(Stepped { key, mut parts, total })) = (lane, stepped) else {
                    continue;
                };
                if on_gpu.get().is_none() {
                    let _ = on_gpu.set(should_use_gpu(config.renderer, &parts, total)?);
                }
                let opening = !lanes.is_open(lane);
                if opening {
                    lanes.open(lane, &failures, &config.cancel)?;
                }
                // Every PNG frame is its own file, so only a video can repeat a held frame.
                let duplicate = video && !opening && last_painted.is_some_and(|(previous, _)| previous == key);
                let sink = lanes.sink(lane)?;
                let task = if duplicate {
                    Task::Duplicate { sink, index: frame }
                } else {
                    if video {
                        last_painted = Some((key, frame));
                    }
                    if parts.len() == 1 {
                        let (list, _) = parts.swap_remove(0);
                        Task::Paint { sink, index: frame, key, list }
                    } else {
                        Task::Blend { sink, index: frame, key, parts, total }
                    }
                };
                lanes.dispatch(task)?;
                let _ = events.send(Event::Stepped { frame, total: total_to_paint });
            }
            Ok(())
        })();
        lanes.finish(&failures);

        let worker_failure = failures.first.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
        let failure = match stepped.err() {
            // A cancel stops the pipeline on purpose, so what the workers report afterwards is a consequence.
            Some(Error::Cancelled) => Some(Error::Cancelled),
            // The painters stop because a sink or Skia call failed first.
            Some(Error::Engine(message)) if message == PAINTERS_STOPPED => {
                worker_failure.or(Some(Error::Engine(message)))
            }
            Some(error) => Some(error),
            None => worker_failure,
        };
        if let Some(error) = failure {
            // A cancelled render reports the cancel; the errors its stages raise while stopping are its consequence.
            return Err(if config.cancel.is_cancelled() { Error::Cancelled } else { error });
        }
    }

    for (entry, mut seg_guard) in cached_writes {
        commit_cached_segment(&seg_guard.path, &entry.final_path)?;
        seg_guard.keep();
        if let Some(plan) = join.as_mut() {
            plan.files[entry.lane] = entry.final_path;
        }
    }
    if let Some(mut guard) = partial.take() {
        if let Some(plan) = join.take() {
            let encode_started = Instant::now();
            join_segments(&plan.config, &plan.files, &plan.list).map_err(Error::Media)?;
            profiler.add_encode(encode_started.elapsed());
        }
        // Once the rename has been attempted the file is never removed by the guard: a finished video is kept.
        guard.keep = true;
        std::fs::rename(&guard.path, &output).map_err(|error| {
            Error::io(
                format!(
                    "moving the finished video to {}; the render is kept at {}",
                    output.display(),
                    guard.path.display()
                ),
                error,
            )
        })?;
    }
    drop(segment_dir);
    Ok(RunOutcome {
        output,
        frames: total_to_paint,
        width,
        height,
        segments,
        left_out: left_out(|kind| stepper.views_left_out(kind)),
        audio_left_out,
    })
}

/// Points a painter at the app's assets: `asset:/` keys resolve through the UI sets' files, then the app's directory.
fn configure(painter: &mut Painter, assets: &AssetResolver) {
    painter.set_asset_root(Some(assets.root().to_path_buf()));
    painter.set_asset_files(assets.files());
}

/// The test hook of a painter failure: the frame whose paint fails. It is only ever set by a test.
#[cfg(test)]
static INJECTED_PAINT_FAILURE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);

/// Fails a paint of frame `index` when a test asked for that.
fn injected_failure(index: u32) -> Result<(), Error> {
    #[cfg(test)]
    {
        if index == INJECTED_PAINT_FAILURE.load(Ordering::SeqCst) {
            return Err(Error::engine("an injected paint failure"));
        }
    }
    #[cfg(not(test))]
    let _ = index;
    Ok(())
}

fn paint(work: Arc<Mutex<Receiver<Task>>>, shared: LaneShared) -> Result<(), Error> {
    let output = FrameOutput {
        layout: shared.layout,
        pool: shared.pool.clone(),
        cache: shared.cache.clone(),
        profiler: Some(shared.profiler.clone()),
        opaque: shared.opaque,
        #[cfg(target_os = "macos")]
        apple_pool: shared.apple_pool.clone(),
    };
    let mut painter: Option<Painter> = None;
    let mut blur = BlurBuffers::default();
    let mut scratch = Vec::new();
    let painter_for = |painter: &mut Option<Painter>| -> Result<(), Error> {
        if painter.is_none() {
            let on_gpu = shared.on_gpu.get().copied().unwrap_or(false);
            *painter =
                Some(lane_painter(on_gpu, &shared.assets, shared.fonts.clone(), shared.gpu.clone(), &shared.images)?);
        }
        Ok(())
    };
    loop {
        let task = {
            let receiver = work.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            receiver.recv()
        };
        let Ok(task) = task else {
            return Ok(());
        };
        if shared.cancel.is_cancelled() || shared.failures.failed.load(Ordering::Acquire) {
            continue;
        }
        let outcome = match task {
            Task::Paint { sink, index, key, list } => {
                injected_failure(index)?;
                painter_for(&mut painter)?;
                let painter = painter.as_mut().expect("a painter");
                cached_frame(&output, key, || paint_list(painter, &list, &output, &mut scratch))
                    .and_then(|frame| sink.store(index, frame, &shared.events))
            }
            Task::Blend { sink, index, key, parts, total } => {
                painter_for(&mut painter)?;
                let painter = painter.as_mut().expect("a painter");
                cached_frame(&output, key, || blend(painter, &mut blur, &parts, total, &output))
                    .and_then(|frame| sink.store(index, frame, &shared.events))
            }
            Task::Duplicate { sink, index } => sink.duplicate(index),
        };
        if let Err(error) = outcome {
            // The pump records its own failure before the render ends; a painter
            // that sees the closed channel would only report the consequence.
            return if writer_stopped(&error, PUMP_STOPPED) { Ok(()) } else { Err(error) };
        }
    }
}

#[derive(Clone)]
struct FrameOutput {
    layout: FrameLayout,
    pool: BufferPool,
    cache: Option<Arc<Mutex<FrameCache>>>,
    profiler: Option<Arc<Profiler>>,
    opaque: bool,
    #[cfg(target_os = "macos")]
    apple_pool: Arc<OnceLock<nsh_media::ApplePixelPool>>,
}

impl FrameOutput {
    fn rgba() -> Self {
        Self {
            layout: FrameLayout::Rgba,
            pool: BufferPool::default(),
            cache: None,
            profiler: None,
            opaque: false,
            #[cfg(target_os = "macos")]
            apple_pool: Arc::default(),
        }
    }
}

struct FrameCache {
    frames: VecDeque<([u8; 32], Frame)>,
    bytes: usize,
    max_frames: usize,
    max_bytes: usize,
}

const FRAME_CACHE_FRAMES: usize = 64;
const FRAME_CACHE_BYTES: usize = 512 << 20;

impl Default for FrameCache {
    fn default() -> Self {
        Self::with_limits(FRAME_CACHE_FRAMES, FRAME_CACHE_BYTES)
    }
}

impl FrameCache {
    fn with_limits(max_frames: usize, max_bytes: usize) -> Self {
        Self { frames: VecDeque::new(), bytes: 0, max_frames, max_bytes }
    }

    fn get(&mut self, key: &[u8; 32]) -> Option<Frame> {
        let position = self.frames.iter().position(|(hash, _)| hash == key)?;
        let entry = self.frames.remove(position)?;
        let frame = entry.1.clone();
        self.frames.push_back(entry);
        Some(frame)
    }

    fn insert(&mut self, key: [u8; 32], frame: Frame) {
        let bytes = frame.byte_len();
        if bytes > self.max_bytes || self.frames.iter().any(|(hash, _)| hash == &key) {
            return;
        }
        self.bytes += bytes;
        self.frames.push_back((key, frame));
        while self.frames.len() > self.max_frames || self.bytes > self.max_bytes {
            let Some((_, evicted)) = self.frames.pop_front() else {
                break;
            };
            self.bytes -= evicted.byte_len();
        }
    }
}

fn cached_frame(
    output: &FrameOutput,
    key: [u8; 32],
    paint: impl FnOnce() -> Result<Frame, Error>,
) -> Result<Frame, Error> {
    let Some(cache) = &output.cache else {
        let started = Instant::now();
        let frame = paint()?;
        if let Some(profiler) = &output.profiler {
            profiler.add_paint(started.elapsed());
        }
        return Ok(frame);
    };
    if let Some(frame) = lock_cache(cache).get(&key) {
        if let Some(profiler) = &output.profiler {
            profiler.record_cache_hit();
        }
        return Ok(frame);
    }
    let started = Instant::now();
    let frame = paint()?;
    if let Some(profiler) = &output.profiler {
        profiler.add_paint(started.elapsed());
    }
    lock_cache(cache).insert(key, frame.clone());
    Ok(frame)
}

#[cfg(target_os = "macos")]
fn paint_into_pixel_buffer(
    painter: &mut Painter,
    output: &FrameOutput,
    paint: impl FnOnce(&mut Painter, &objc2_io_surface::IOSurfaceRef) -> Result<(), nsh_render::RenderError>,
) -> Result<Option<Frame>, Error> {
    let Some(pool) = output.apple_pool.get().filter(|_| painter.is_gpu() && output.layout == FrameLayout::Rgba) else {
        return Ok(None);
    };
    let buffer = pool.checkout()?;
    let surface = buffer.io_surface().ok_or_else(|| Error::engine("the encoder's pixel buffer has no IOSurface"))?;
    paint(painter, &surface)?;
    if let Some(profiler) = &output.profiler {
        profiler.record_zero_copy();
    }
    Ok(Some(Frame::from_apple_pixel_buffer(buffer)))
}

fn lock_cache(cache: &Mutex<FrameCache>) -> MutexGuard<'_, FrameCache> {
    cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn paint_list(
    painter: &mut Painter,
    list: &DisplayList,
    output: &FrameOutput,
    scratch: &mut Vec<u8>,
) -> Result<Frame, Error> {
    let width = list.size().width.round().max(1.0) as u32;
    let height = list.size().height.round().max(1.0) as u32;
    let size = FrameSize::new(width, height);
    #[cfg(target_os = "macos")]
    if let Some(frame) =
        paint_into_pixel_buffer(painter, output, |painter, surface| painter.paint_into_io_surface(list, surface))?
    {
        return Ok(frame);
    }
    match output.layout {
        FrameLayout::Rgba => {
            let mut buffer = output.pool.take(size.rgba_len());
            painter.paint(list, &mut buffer)?;
            Ok(Frame::pooled(size, FrameLayout::Rgba, buffer, &output.pool)?)
        }
        FrameLayout::Nv12 => {
            scratch.resize(size.rgba_len(), 0);
            painter.paint_premultiplied(list, scratch)?;
            let mut buffer = output.pool.take(size.pixel_count() * 3 / 2);
            nv12_from_premultiplied(scratch.as_slice(), width as usize, height as usize, &mut buffer)?;
            Ok(Frame::pooled(size, FrameLayout::Nv12, buffer, &output.pool)?)
        }
    }
}

struct VideoSettings {
    codec: Codec,
    crf: Option<u8>,
    bitrate: Option<u64>,
    hardware: Hardware,
    backend: Backend,
    encoding: Encoding,
    size: FrameSize,
    fps: Fps,
    alpha_background: bool,
    layout: FrameLayout,
    loudness: Option<f64>,
}

impl VideoSettings {
    fn encoder(&self, file: &Path, frames: u32, segment: bool) -> EncoderConfig {
        let mut config = EncoderConfig::new(file, self.size, self.fps, u64::from(frames), self.codec);
        config.crf = self.crf;
        config.bitrate = self.bitrate;
        config.hardware = if segment { Hardware::Software } else { self.hardware };
        config.backend = if segment { Backend::Ffmpeg } else { self.backend };
        if self.codec == Codec::Vp9 && self.alpha_background {
            config.pix_fmt = Some(PixelFormat::Yuva420p);
        }
        config.preset = self.encoding.preset;
        config.tune = self.encoding.tune;
        config.gop = self.encoding.gop;
        config.max_rate = self.encoding.max_rate;
        config.audio_bitrate = self.encoding.audio_bitrate;
        config.loop_count = self.encoding.loop_count;
        config.draft = self.encoding.draft;
        if let Some(format) = self.encoding.pixel_format {
            config.pix_fmt = Some(format);
        }
        config.input = self.layout;
        config.loudness = if segment { None } else { self.loudness };
        config
    }
}

struct JoinPlan {
    config: EncoderConfig,
    files: Vec<PathBuf>,
    list: PathBuf,
}

enum LaneTarget {
    Video { settings: VideoSettings, files: Vec<PathBuf>, inputs: Vec<AudioInput>, segmented: bool },
    Null,
    Frames { sink: Sink },
}

#[derive(Clone)]
struct LaneShared {
    events: Sender<Event>,
    failures: FailureSlot,
    assets: AssetResolver,
    fonts: Arc<FontRegistry>,
    gpu: Arc<nsh_render::Gpu>,
    images: ImageStore,
    layout: FrameLayout,
    pool: BufferPool,
    cache: Option<Arc<Mutex<FrameCache>>>,
    profiler: Arc<Profiler>,
    cancel: Cancel,
    hashes: bool,
    flatten: bool,
    opaque: bool,
    on_gpu: Arc<OnceLock<bool>>,
    #[cfg(target_os = "macos")]
    apple_pool: Arc<OnceLock<nsh_media::ApplePixelPool>>,
}

struct Lane {
    sink: Option<Arc<Sink>>,
    pump: Option<thread::JoinHandle<()>>,
}

struct LaneDone {
    lane: usize,
    sender: Sender<usize>,
}

impl Drop for LaneDone {
    fn drop(&mut self) {
        let _ = self.sender.send(self.lane);
    }
}

struct Lanes {
    first: Vec<u32>,
    total: Vec<u32>,
    open: Vec<Option<Lane>>,
    active_lanes: VecDeque<usize>,
    finished: Vec<bool>,
    done_sender: Sender<usize>,
    done_receiver: Receiver<usize>,
    window: usize,
    target: LaneTarget,
    shared: LaneShared,
    queue: Option<SyncSender<Task>>,
    painters: Vec<thread::JoinHandle<()>>,
}

impl Lanes {
    fn start(
        threads: usize,
        window: usize,
        first: Vec<u32>,
        total: Vec<u32>,
        target: LaneTarget,
        shared: LaneShared,
    ) -> Result<Self, Error> {
        let (done_sender, done_receiver) = mpsc::channel();
        let (queue, work) = mpsc::sync_channel::<Task>(threads * 2);
        let work = Arc::new(Mutex::new(work));
        let mut painters = Vec::with_capacity(threads);
        for index in 0..threads {
            let work = work.clone();
            let shared = shared.clone();
            let handle = thread::Builder::new()
                .name(format!("nsh-motion-paint-{index}"))
                .spawn(move || {
                    let failures = shared.failures.clone();
                    if let Err(error) = paint(work, shared) {
                        record_failure(&failures, error);
                    }
                })
                .map_err(|error| Error::io("spawning a paint thread", error))?;
            painters.push(handle);
        }
        Ok(Self {
            open: (0..first.len()).map(|_| None).collect(),
            active_lanes: VecDeque::new(),
            finished: vec![false; first.len()],
            first,
            total,
            done_sender,
            done_receiver,
            window,
            target,
            shared,
            queue: Some(queue),
            painters,
        })
    }

    fn lane_of(&self, frame: u32) -> usize {
        self.first.partition_point(|&first| first <= frame).saturating_sub(1)
    }

    fn is_open(&self, lane: usize) -> bool {
        self.open[lane].is_some()
    }

    fn open(&mut self, lane: usize, failures: &FailureSlot, cancel: &Cancel) -> Result<(), Error> {
        for earlier in self.open[..lane].iter_mut().flatten() {
            earlier.sink = None;
        }
        while self.active_lanes.len() >= self.window
            && let Some(oldest) = self.active_lanes.pop_front()
        {
            self.wait_finished(oldest, failures, cancel)?;
        }
        let opened = self.spawn(lane)?;
        self.open[lane] = Some(opened);
        self.active_lanes.push_back(lane);
        Ok(())
    }

    fn wait_finished(&mut self, lane: usize, failures: &FailureSlot, cancel: &Cancel) -> Result<(), Error> {
        while !self.finished[lane] && self.open[lane].is_some() {
            if cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            if failures.failed.load(Ordering::Acquire) {
                return Err(Error::engine(PAINTERS_STOPPED));
            }
            match self.done_receiver.recv_timeout(CANCEL_POLL) {
                Ok(index) => self.finished[index] = true,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        Ok(())
    }

    fn spawn(&mut self, lane: usize) -> Result<Lane, Error> {
        let (first, total) = (self.first[lane], self.total[lane]);
        let (sink, pump) = match &mut self.target {
            LaneTarget::Video { settings, files, inputs, segmented } => {
                let segmented = *segmented;
                let mut encoder = settings.encoder(&files[lane], total, segmented);
                if !segmented {
                    encoder.audio = std::mem::take(inputs);
                }
                encoder.validate().map_err(Error::Media)?;
                let spawned = Encoder::spawn(encoder)?;
                #[cfg(target_os = "macos")]
                if !segmented
                    && !self.shared.flatten
                    && self.shared.layout == FrameLayout::Rgba
                    && let Some(pool) = spawned.zero_copy_pool()
                {
                    let _ = self.shared.apple_pool.set(pool);
                }
                let _ = self.shared.events.send(Event::Encoders(vec![spawned.cancel_handle()]));
                let writer = OrderedWriter::new(spawned, 4)?;
                let (job_sender, jobs) = mpsc::sync_channel::<FrameJob>(self.painters.len() * 2);
                let done = LaneDone { lane, sender: self.done_sender.clone() };
                let events = self.shared.events.clone();
                let cancel = self.shared.cancel.clone();
                let failures = self.shared.failures.clone();
                let profiler = self.shared.profiler.clone();
                let (hashes, flatten) = (self.shared.hashes, self.shared.flatten);
                let pump = thread::Builder::new()
                    .name(format!("nsh-motion-pump-{lane}"))
                    .spawn(move || {
                        let _done = done;
                        if let Err(error) =
                            pump_frames(writer, jobs, hashes, first, total, events, cancel, flatten, profiler)
                        {
                            record_failure(&failures, error);
                        }
                    })
                    .map_err(|error| Error::io("spawning the frame pump thread", error))?;
                (Sink::Pump(job_sender), Some(pump))
            }
            LaneTarget::Null => {
                let (job_sender, jobs) = mpsc::sync_channel::<FrameJob>(self.painters.len() * 2);
                let done = LaneDone { lane, sender: self.done_sender.clone() };
                let events = self.shared.events.clone();
                let cancel = self.shared.cancel.clone();
                let failures = self.shared.failures.clone();
                let (hashes, flatten) = (self.shared.hashes, self.shared.flatten);
                let pump = thread::Builder::new()
                    .name(format!("nsh-motion-null-{lane}"))
                    .spawn(move || {
                        let _done = done;
                        if let Err(error) = pump_null(jobs, hashes, first, total, events, cancel, flatten) {
                            record_failure(&failures, error);
                        }
                    })
                    .map_err(|error| Error::io("spawning the null frame pump thread", error))?;
                (Sink::Pump(job_sender), Some(pump))
            }
            LaneTarget::Frames { sink } => (sink.clone(), None),
        };
        Ok(Lane { sink: Some(Arc::new(sink)), pump })
    }

    fn sink(&self, lane: usize) -> Result<Arc<Sink>, Error> {
        self.open[lane].as_ref().and_then(|opened| opened.sink.clone()).ok_or_else(|| Error::engine(PAINTERS_STOPPED))
    }

    fn dispatch(&self, task: Task) -> Result<(), Error> {
        let queue = self.queue.as_ref().ok_or_else(|| Error::engine(PAINTERS_STOPPED))?;
        queue.send(task).map_err(|_| Error::engine(PAINTERS_STOPPED))
    }

    fn finish(&mut self, failures: &FailureSlot) {
        self.queue = None;
        for handle in self.painters.drain(..) {
            if handle.join().is_err() {
                record_failure(failures, Error::engine("a paint thread panicked"));
            }
        }
        for opened in self.open.iter_mut().flatten() {
            opened.sink = None;
        }
        for opened in self.open.iter_mut().flatten() {
            if let Some(pump) = opened.pump.take()
                && pump.join().is_err()
            {
                record_failure(failures, Error::engine("the frame pump panicked"));
            }
        }
    }
}

fn segment_frame_counts(segments: Segments, total: u32, fps: f64) -> Result<Vec<u32>, Error> {
    let counts = match segments {
        Segments::Off => vec![total],
        Segments::Count(count) => {
            if !(1..=MAX_SEGMENTS).contains(&count) {
                return Err(Error::invalid(format!("--segments must be between 1 and {MAX_SEGMENTS}, got {count}")));
            }
            let count = count.min(total.max(1));
            let (each, extra) = (total / count, total % count);
            (0..count).map(|index| each + u32::from(index < extra)).collect()
        }
        Segments::Auto => {
            let length = ((2.0 * fps).ceil() as u32).max(total.div_ceil(MAX_SEGMENTS)).clamp(1, total.max(1));
            let mut counts = Vec::new();
            let mut left = total;
            while left > 0 {
                let frames = left.min(length);
                counts.push(frames);
                left -= frames;
            }
            counts
        }
    };
    Ok(counts)
}

fn check_segmenting(codec: Codec, backend: Backend, hardware: Hardware) -> Result<(), Error> {
    if !matches!(codec, Codec::H264 | Codec::Hevc | Codec::Vp9 | Codec::Av1) {
        return Err(Error::invalid(format!("--segments writes H.264, HEVC, VP9 or AV1, not {codec}")));
    }
    if backend == Backend::Native {
        return Err(Error::invalid("--segments needs the ffmpeg encoder; use --encoder ffmpeg or drop --segments"));
    }
    if nsh_media::resolve_hardware(codec, hardware).map_err(Error::Media)? == Hardware::VideoToolbox {
        return Err(Error::invalid("--segments needs a software encoder; use --hardware software or drop --segments"));
    }
    Ok(())
}

/// One painter's averaging buffers, reused from frame to frame.
#[derive(Default)]
struct BlurBuffers {
    /// Per pixel: red, green and blue in linear light, premultiplied by alpha and weighted, then alpha.
    sums: Vec<u32>,
    /// The straight RGBA of the sub-frame being painted.
    scratch: Vec<u8>,
}

/// Averages one output frame's sub-frames. Each part is painted once and counts `weight` of `total`.
fn blend(
    painter: &mut Painter,
    buffers: &mut BlurBuffers,
    parts: &[(DisplayList, u32)],
    total: u32,
    output: &FrameOutput,
) -> Result<Frame, Error> {
    let Some((first, _)) = parts.first() else {
        return Err(Error::engine("a blended frame has no sub-frames"));
    };
    #[cfg(target_os = "macos")]
    if let Some(frame) = paint_into_pixel_buffer(painter, output, |painter, surface| {
        painter.paint_blended_into_io_surface(parts, total, surface)
    })? {
        return Ok(frame);
    }
    let width = first.size().width.round().max(1.0) as u32;
    let height = first.size().height.round().max(1.0) as u32;
    let size = FrameSize::new(width, height);
    let len = size.rgba_len();
    let mut straight = output.pool.take(len);
    if painter.is_gpu() {
        painter.paint_blended(parts, total, &mut straight)?;
    } else {
        buffers.sums.clear();
        buffers.sums.resize(len, 0);
        buffers.scratch.resize(len, 0);
        for (list, weight) in parts {
            painter.paint(list, &mut buffers.scratch)?;
            accumulate(&buffers.scratch, *weight, &mut buffers.sums, output.opaque);
        }
        resolve(&buffers.sums, total, &mut straight);
    }
    let straight = Frame::pooled(size, FrameLayout::Rgba, straight, &output.pool)?;
    match output.layout {
        FrameLayout::Rgba => Ok(straight),
        FrameLayout::Nv12 => {
            let mut buffer = output.pool.take(size.pixel_count() * 3 / 2);
            nv12_from_straight(straight.data(), width as usize, height as usize, &mut buffer)?;
            Ok(Frame::pooled(size, FrameLayout::Nv12, buffer, &output.pool)?)
        }
    }
}

/// Adds `weight` copies of straight RGBA `pixels` to `sums`: colour premultiplied in linear light, alpha linear.
fn accumulate(pixels: &[u8], weight: u32, sums: &mut [u32], opaque: bool) {
    let pixels = pixels.as_chunks::<4>().0;
    let sums = sums.as_chunks_mut::<4>().0;
    if opaque {
        accumulate_opaque(pixels, weight, sums);
    } else {
        accumulate_general(pixels, weight, sums);
    }
}

fn accumulate_opaque(pixels: &[[u8; 4]], weight: u32, sums: &mut [[u32; 4]]) {
    for (pixel, sum) in pixels.iter().zip(sums.iter_mut()) {
        for channel in 0..3 {
            sum[channel] += weight * u32::from(SRGB_TO_LINEAR[usize::from(pixel[channel])]);
        }
        sum[3] += weight * u32::from(u8::MAX);
    }
}

fn accumulate_general(pixels: &[[u8; 4]], weight: u32, sums: &mut [[u32; 4]]) {
    for (pixel, sum) in pixels.iter().zip(sums.iter_mut()) {
        let alpha = u32::from(pixel[3]);
        for channel in 0..3 {
            let linear = u32::from(SRGB_TO_LINEAR[usize::from(pixel[channel])]);
            sum[channel] += weight * ((linear * alpha + 127) / 255);
        }
        sum[3] += weight * alpha;
    }
}

/// Turns the sums back into straight 8-bit RGBA: averages over `total`, un-premultiplies and encodes sRGB.
fn resolve(sums: &[u32], total: u32, out: &mut [u8]) {
    let half = total / 2;
    for (sum, pixel) in sums.as_chunks::<4>().0.iter().zip(out.as_chunks_mut::<4>().0.iter_mut()) {
        let alpha = (sum[3] + half) / total;
        if alpha == 0 {
            *pixel = [0, 0, 0, 0];
            continue;
        }
        let mut straight = [0u8; 4];
        for channel in 0..3 {
            let premultiplied = (sum[channel] + half) / total;
            let linear = ((premultiplied * 255 + alpha / 2) / alpha).min(65535);
            straight[channel] = LINEAR_TO_SRGB[linear as usize];
        }
        straight[3] = alpha as u8;
        *pixel = straight;
    }
}

/// The sub-frames of one output frame, as they are stepped. A run of equal consecutive hashes keeps a single list
/// and a weight, so a frame holds one list per change in the scene, not one per sub-frame.
struct SubFrames {
    /// Each distinct consecutive list with its hash and weight.
    parts: Vec<(DisplayList, [u8; 32], u32)>,
    /// Every sub-frame hash in order: the identity of a frame made of several sub-frames.
    hasher: blake3::Hasher,
}

impl SubFrames {
    fn new() -> Self {
        Self { parts: Vec::new(), hasher: blake3::Hasher::new() }
    }

    fn push(&mut self, list: DisplayList, hash: [u8; 32]) {
        self.hasher.update(&hash);
        match self.parts.last_mut() {
            Some((_, previous, weight)) if *previous == hash => *weight += 1,
            _ => self.parts.push((list, hash, 1)),
        }
    }

    /// The frame's key and its lists with their weights. With one sub-frame the key is that list's hash, as
    /// it was before motion blur.
    fn finish(self, samples: u32) -> ([u8; 32], Vec<(DisplayList, u32)>) {
        let key = if samples == 1 { self.parts[0].1 } else { *self.hasher.finalize().as_bytes() };
        (key, self.parts.into_iter().map(|(list, _, weight)| (list, weight)).collect())
    }
}

/// One output frame's sub-frame lists, as the stepper builds them.
pub(crate) struct Stepped {
    /// Decides a repeat: the list's hash, or the hash of the sub-frame hashes when there is blur.
    pub(crate) key: [u8; 32],
    /// Each distinct consecutive list with its weight in the frame.
    pub(crate) parts: Vec<(DisplayList, u32)>,
    /// The sub-frames per frame; the weights add up to it.
    pub(crate) total: u32,
}

/// What a stepper is started with. `decoders` are the decoders its `<Video>` pictures run on: the caller may
/// kill them to end a read that is blocked. `gpu` is the device its shaders are prepared on, shared with the painters.
pub(crate) struct StepSetup<'a> {
    pub(crate) scale: f32,
    pub(crate) props: Option<&'a Value>,
    pub(crate) composition: Option<&'a str>,
    pub(crate) motion_blur: Option<MotionBlur>,
    pub(crate) system_fonts: bool,
    pub(crate) decoders: DecoderKill,
    /// The device the shaders are prepared on; `None` for a pass that paints nothing.
    pub(crate) gpu: Option<Arc<nsh_render::Gpu>>,
    /// The device the GPU views draw on, shared across engines; `None` where no view is drawn.
    pub(crate) views: Option<Arc<nsh_render::ViewsDevice>>,
    /// Whether text layout reports its warnings.
    pub(crate) warnings: bool,
    pub(crate) delay_timeout: Duration,
    pub(crate) images: ImageStore,
}

/// One composition's engine, stepped frame by frame with its scene, image preloader, video pictures and shaders. A
/// render and the exact preview both step through it, so they build the same display lists.
pub(crate) struct Stepper {
    driver: Driver<SkiaTextEngine>,
    scene: Scene,
    fonts: Arc<FontRegistry>,
    assets: AssetResolver,
    gpu: Option<Arc<nsh_render::Gpu>>,
    /// Whether the device has been asked about, the first time a shader is needed.
    gpu_checked: bool,
    preloader: Painter,
    videos: VideoFrames,
    three: Arc<crate::three::ThreeScenes>,
    gpu_views: Option<GpuFrames>,
    seen_images: HashSet<Arc<str>>,
    ready: Arc<AtomicBool>,
    meta: CompositionMeta,
    /// Sub-frame offsets into a frame: the shutter opens at the frame and stays open for its shutter angle.
    offsets: Vec<f64>,
    samples: u32,
}

impl Stepper {
    /// Starts the engine at the setup's scale and selects its composition. `cancel` ends a wait inside the engine.
    pub(crate) fn start(
        bundle: &Bundle,
        setup: StepSetup<'_>,
        cancel: impl Fn() -> bool + Send + 'static,
    ) -> Result<Self, Error> {
        let assets = AssetResolver::new(bundle.asset_root(), bundle.extensions.ui_sets())?;
        let viewport = Size::new(Points(1920.0), Points(1080.0));
        // The engine registers fonts into this registry and every painter reads it, so text is laid out and
        // painted with the same fonts.
        let fonts = Arc::new(FontRegistry::new(setup.system_fonts));
        let mut driver = Driver::start_with(
            bundle,
            viewport,
            setup.scale,
            SkiaTextEngine::with_fonts(fonts.clone()).warnings(setup.warnings),
            DriverOptions { track_animations: false, delay_timeout: setup.delay_timeout },
        )?;
        driver.set_fonts(fonts.clone());
        driver.set_cancel_check(cancel);
        if let Some(props) = setup.props {
            driver.set_props(props.clone())?;
        }
        let meta = driver.select(setup.composition)?;
        let blur = setup.motion_blur.or(meta.motion_blur);
        let samples = blur.map_or(1, |blur| blur.samples);
        let shutter = blur.map_or(0.0, |blur| blur.shutter_angle / 360.0);
        let offsets = (0..samples).map(|index| f64::from(index) / f64::from(samples) * shutter).collect();
        // Images arrive as bytes in the mount batch and decode synchronously, so there is nothing asynchronous to
        // wait on; the hook reports whether the preload of the last list stayed clean.
        let ready = Arc::new(AtomicBool::new(true));
        let ready_flag = ready.clone();
        driver.set_ready_hook(move || ready_flag.load(Ordering::Relaxed));
        let mut scene = Scene::new(meta.size(), setup.scale);
        scene.set_background(meta.background);
        let mut preloader = Painter::new();
        configure(&mut preloader, &assets);
        preloader.set_image_store(setup.images.clone());
        let videos = VideoFrames::new(assets.clone(), setup.decoders);
        let three = driver.three_scenes();
        Ok(Self {
            driver,
            scene,
            fonts,
            assets,
            gpu: setup.gpu,
            gpu_checked: false,
            preloader,
            videos,
            three,
            gpu_views: setup.views.map(GpuFrames::new),
            seen_images: HashSet::new(),
            ready,
            meta,
            offsets,
            samples,
        })
    }

    pub(crate) fn meta(&self) -> &CompositionMeta {
        &self.meta
    }

    /// The audio clips the composition has registered so far.
    pub(crate) fn audio_clips(&self) -> Vec<crate::AudioClip> {
        self.driver.audio_clips()
    }

    pub(crate) fn studio(&self) -> crate::driver::StudioInfo {
        self.driver.studio()
    }

    /// The font registry the engine lays text out with; a painter reads the same one.
    pub(crate) fn fonts(&self) -> Arc<FontRegistry> {
        self.fonts.clone()
    }

    /// The app's assets, which a painter and the audio read.
    pub(crate) fn assets(&self) -> AssetResolver {
        self.assets.clone()
    }

    /// The video pictures of this engine, for the audio that a video's sound adds.
    pub(crate) fn videos(&mut self) -> &mut VideoFrames {
        &mut self.videos
    }

    /// How many views of a kind the scene left out of the picture.
    pub(crate) fn views_left_out(&self, kind: &str) -> usize {
        self.scene.stats().views_left_out(kind)
    }

    /// Steps `frame`, which must be the frame after the last one stepped (the first is 0). With `paint` off the
    /// engine still moves on, but no list is built. Every sub-frame reports its scroll and shader changes, painted or not.
    pub(crate) fn step(&mut self, frame: u32, paint: bool) -> Result<Option<Stepped>, Error> {
        let mut subframes = SubFrames::new();
        for &offset in &self.offsets {
            let output = self.driver.step_at(frame, offset)?;
            for batch in &output.batches {
                self.scene.apply(batch);
            }
            let finished = self.scene.tick(output.time);
            self.driver.report_finished(finished)?;
            report_scrolls(&mut self.driver, &mut self.scene, output.time)?;
            report_shaders(&mut self.driver, &mut self.scene, self.gpu.as_deref(), &mut self.gpu_checked)?;
            if let Some(views) = self.gpu_views.as_mut() {
                views.step(&self.driver, &mut self.scene, output.time)?;
            }
            if !paint {
                continue;
            }
            let mut list = self.scene.display_list();
            if let Some(gpu) = self.gpu.as_deref()
                && !self.gpu_checked
                && list
                    .items()
                    .iter()
                    .any(|item| matches!(item, DisplayItem::ShaderFill { .. } | DisplayItem::SaveLayerShader { .. }))
            {
                require_gpu(gpu, &mut self.gpu_checked)?;
            }
            list.set_fonts(self.fonts.version());
            crate::remote::resolve_images(&mut list)?;
            self.videos.resolve(&mut list)?;
            self.three.resolve(&mut list)?;
            if let Some(views) = self.gpu_views.as_mut() {
                views.resolve(&mut list)?;
            }
            if has_new_image(&list, &mut self.seen_images)
                && let Some(error) = self.preloader.preload(&list).into_iter().next()
            {
                self.ready.store(false, Ordering::Relaxed);
                return Err(Error::Render(error));
            }
            let hash = list.hash();
            subframes.push(list, hash);
        }
        // A pass is a composition frame, whatever its sub-frames: decoders are aged once per frame.
        self.videos.end_pass();
        if !paint {
            return Ok(None);
        }
        let (key, parts) = subframes.finish(self.samples);
        Ok(Some(Stepped { key, parts, total: self.samples }))
    }
}

/// Paints stepped frames the way the paint workers do: a single list straight, several averaged.
pub(crate) struct FramePainter {
    painter: Option<Painter>,
    renderer: Renderer,
    assets: AssetResolver,
    fonts: Arc<FontRegistry>,
    gpu: Arc<nsh_render::Gpu>,
    images: ImageStore,
    blur: BlurBuffers,
    output: FrameOutput,
}

impl FramePainter {
    pub(crate) fn new(
        assets: &AssetResolver,
        fonts: Arc<FontRegistry>,
        gpu: Arc<nsh_render::Gpu>,
        images: ImageStore,
        renderer: Renderer,
    ) -> Self {
        Self {
            painter: None,
            renderer,
            assets: assets.clone(),
            fonts,
            gpu,
            images,
            blur: BlurBuffers::default(),
            output: FrameOutput::rgba(),
        }
    }

    pub(crate) fn paint(&mut self, stepped: &Stepped) -> Result<Frame, Error> {
        if self.painter.is_none() {
            let on_gpu = should_use_gpu(self.renderer, &stepped.parts, stepped.total)?;
            let painter = lane_painter(on_gpu, &self.assets, self.fonts.clone(), self.gpu.clone(), &self.images)?;
            self.painter = Some(painter);
        }
        let painter = self.painter.as_mut().expect("a painter");
        match stepped.parts.as_slice() {
            [(list, _)] => paint_list(painter, list, &self.output, &mut Vec::new()),
            parts => blend(painter, &mut self.blur, parts, stepped.total, &self.output),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Renderer {
    #[default]
    Auto,
    Cpu,
    Gpu,
}

const GPU_PIXELS: u64 = 3840 * 2160;
const GPU_SAMPLES: u32 = 4;
const HEAVY_SHADOW_BLUR: f32 = 64.0;

pub(crate) fn should_use_gpu(renderer: Renderer, parts: &[(DisplayList, u32)], total: u32) -> Result<bool, Error> {
    match renderer {
        Renderer::Cpu => Ok(false),
        Renderer::Gpu => gpu_ready().map(|()| true),
        Renderer::Auto => Ok(gains_from_gpu(parts, total) && gpu_ready().is_ok()),
    }
}

fn gains_from_gpu(parts: &[(DisplayList, u32)], total: u32) -> bool {
    total >= GPU_SAMPLES
        || parts.iter().any(|(list, _)| {
            let size = list.size();
            let pixels = size.width.round().max(0.0) as u64 * size.height.round().max(0.0) as u64;
            let mut heavy = pixels >= GPU_PIXELS;
            list.visit(&mut |item| {
                heavy |= match item {
                    DisplayItem::SaveLayerFilter { .. }
                    | DisplayItem::BackdropFilter { .. }
                    | DisplayItem::SaveLayerShader { .. }
                    | DisplayItem::ShaderFill { .. } => true,
                    DisplayItem::BoxShadow(shadow) => shadow.blur >= HEAVY_SHADOW_BLUR,
                    DisplayItem::Image(image) => {
                        image.key.starts_with("gpu:") || image.key.starts_with(crate::three::RESOLVED)
                    }
                    _ => false,
                };
            });
            heavy
        })
}

fn gpu_ready() -> Result<(), Error> {
    nsh_render::SharedGpuContext::get()
        .and_then(|shared| shared.ganesh_available())
        .map_err(|message| Error::Render(nsh_render::RenderError::GpuRenderer { message }))
}

fn lane_painter(
    on_gpu: bool,
    assets: &AssetResolver,
    fonts: Arc<FontRegistry>,
    gpu: Arc<nsh_render::Gpu>,
    images: &ImageStore,
) -> Result<Painter, Error> {
    let mut painter = if on_gpu { Painter::with_gpu()? } else { Painter::new() };
    configure(&mut painter, assets);
    painter.set_font_registry(fonts);
    painter.set_gpu(gpu);
    painter.set_image_store(images.clone());
    painter.set_texture_source(Arc::new(crate::three::ThreeTextures));
    Ok(painter)
}

/// Rejects a JPEG quality outside 1 to 100 before anything is rendered.
fn check_format(format: ImageFormat) -> Result<(), Error> {
    match format {
        ImageFormat::Png => Ok(()),
        ImageFormat::Jpeg { quality } if (1..=100).contains(&quality) => Ok(()),
        ImageFormat::WebP { quality } if (1..=100).contains(&quality) => Ok(()),
        ImageFormat::Jpeg { quality } => {
            Err(Error::invalid(format!("JPEG quality must be between 1 and 100, got {quality}")))
        }
        ImageFormat::WebP { quality } => {
            Err(Error::invalid(format!("WebP quality must be between 1 and 100, got {quality}")))
        }
    }
}

/// The video file, or the segment directory, a render is writing. It is removed unless the render renamed the video into place.
struct PartialVideo {
    path: PathBuf,
    cancel: Cancel,
    keep: bool,
}

impl PartialVideo {
    fn keep(&mut self) {
        self.keep = true;
    }
}

impl Drop for PartialVideo {
    fn drop(&mut self) {
        if !self.keep {
            // Best effort: the file may be gone already, or Windows may still hold it.
            let _ =
                if self.path.is_dir() { std::fs::remove_dir_all(&self.path) } else { std::fs::remove_file(&self.path) };
        }
        self.cancel.close_partial(&self.path);
    }
}

/// Reserves the file a video is written to before it is renamed onto `output`: an empty file, created
/// exclusively, so two renders cannot pick the same name. The process id keeps other processes apart and a
/// counter moves past names already taken. The name keeps the extension so that ffmpeg picks the container.
pub fn partial_path(output: &Path) -> std::io::Result<PathBuf> {
    let stem = output.file_stem().unwrap_or_default().to_os_string();
    let extension = output.extension().map(OsStr::to_os_string);
    let named = |suffix: &str| {
        let mut name = stem.clone();
        name.push(format!(".partial-{}{suffix}", std::process::id()));
        if let Some(extension) = &extension {
            name.push(".");
            name.push(extension);
        }
        output.with_file_name(name)
    };
    let mut counter = 0;
    loop {
        let suffix = if counter == 0 { String::new() } else { format!("-{counter}") };
        let candidate = named(&suffix);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(_) => return Ok(candidate),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => counter += 1,
            Err(error) => return Err(error),
        }
    }
}

/// Refuses an output that cannot be written before ffmpeg starts: a directory, or a missing parent.
fn check_output(output: &Path) -> Result<(), Error> {
    if output.is_dir() {
        return Err(Error::invalid(format!("{} is a directory; name the video file", output.display())));
    }
    if let Some(parent) = output.parent().filter(|parent| !parent.as_os_str().is_empty())
        && !parent.is_dir()
    {
        // The code ffmpeg gives when it cannot open the file, so a missing directory has one error code.
        return Err(Error::Media(nsh_media::MediaError::FfmpegFailed {
            status: format!("the output directory {} does not exist", parent.display()),
            stderr_tail: String::new(),
        }));
    }
    Ok(())
}

struct SegmentCacheEntry {
    lane: usize,
    final_path: PathBuf,
}

#[derive(Clone, Copy)]
struct SegmentKeyParams<'a> {
    bundle_bytes: &'a [u8],
    props_json: &'a [u8],
    composition_id: &'a str,
    width: u32,
    height: u32,
    scale: f32,
    fps: f64,
    codec: Codec,
    crf: Option<u8>,
    bitrate: Option<u64>,
    pixel_format: PixelFormat,
    encoding: &'a Encoding,
    alpha_background: bool,
    motion_blur: Option<MotionBlur>,
    extension: &'a str,
    font_fingerprint: &'a [u8; 32],
}

fn put_bytes(hasher: &mut blake3::Hasher, bytes: &[u8]) {
    hasher.update(&(bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
}

fn put_str(hasher: &mut blake3::Hasher, text: &str) {
    put_bytes(hasher, text.as_bytes());
}

fn put_opt_u64(hasher: &mut blake3::Hasher, value: Option<u64>) {
    match value {
        Some(v) => {
            hasher.update(&[1]);
            hasher.update(&v.to_le_bytes());
        }
        None => {
            hasher.update(&[0]);
        }
    }
}

fn deterministic_bundle_bytes(bundle: &Bundle) -> Vec<u8> {
    let code = bundle.code();
    let scratch_path = bundle.scratch_dir().to_string_lossy();
    if code.contains(scratch_path.as_ref()) {
        return code.replace(scratch_path.as_ref(), "<nsh-motion-scratch>").into_bytes();
    }
    if let Some(name) = bundle.scratch_dir().file_name().and_then(|name| name.to_str())
        && code.contains(name)
    {
        return code.replace(name, "<nsh-motion-scratch>").into_bytes();
    }
    code.as_bytes().to_vec()
}

fn write_canonical_json(value: &Value, out: &mut Vec<u8>) {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            let _ = serde_json::to_writer(&mut *out, value);
        }
        Value::Array(items) => {
            out.push(b'[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                write_canonical_json(item, out);
            }
            out.push(b']');
        }
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by_key(|(a, _)| *a);
            out.push(b'{');
            for (index, (key, val)) in entries.into_iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                let _ = serde_json::to_writer(&mut *out, key);
                out.push(b':');
                write_canonical_json(val, out);
            }
            out.push(b'}');
        }
    }
}

fn codec_tag(codec: Codec) -> &'static str {
    match codec {
        Codec::H264 => "h264",
        Codec::Hevc => "hevc",
        Codec::HevcAlpha => "hevc-alpha",
        Codec::ProRes422 => "prores-422-hq",
        Codec::ProRes422Standard => "prores-422",
        Codec::ProResLt => "prores-lt",
        Codec::ProResProxy => "prores-proxy",
        Codec::ProRes4444 => "prores-4444",
        Codec::Vp9 => "vp9",
        Codec::Av1 => "av1",
        Codec::WebpAnim => "webp",
        Codec::Apng => "apng",
        Codec::Gif => "gif",
    }
}

fn effective_pixel_format(codec: Codec, alpha_background: bool, requested: Option<PixelFormat>) -> PixelFormat {
    if let Some(format) = requested {
        format
    } else if codec == Codec::Vp9 && alpha_background {
        PixelFormat::Yuva420p
    } else {
        codec.default_pix_fmt()
    }
}

fn is_font_path(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc" | "woff" | "woff2"))
}

fn font_fingerprint(assets: &AssetResolver, fonts: &FontRegistry) -> Result<[u8; 32], Error> {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"nsh-motion-fonts-v1");
    hasher.update(&[u8::from(fonts.system_fonts())]);
    hasher.update(&fonts.version().to_le_bytes());

    let fonts_dir = assets.root().join("fonts");
    let mut local_paths = Vec::new();
    match std::fs::read_dir(&fonts_dir) {
        Ok(entries) => {
            for entry in entries {
                let path = entry.map_err(|error| Error::io(format!("reading {}", fonts_dir.display()), error))?.path();
                if is_font_path(&path) && path.is_file() {
                    local_paths.push(path);
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(Error::io(format!("reading {}", fonts_dir.display()), error)),
    }
    local_paths.sort();
    for path in local_paths {
        if let Some(name) = path.file_name().and_then(OsStr::to_str) {
            put_str(&mut hasher, name);
        }
        let bytes = std::fs::read(&path).map_err(|error| Error::io(format!("reading {}", path.display()), error))?;
        put_bytes(&mut hasher, &bytes);
    }

    for (key, path) in assets.files().iter() {
        if is_font_path(path) && path.is_file() {
            put_str(&mut hasher, key);
            let bytes = std::fs::read(path).map_err(|error| Error::io(format!("reading {}", path.display()), error))?;
            put_bytes(&mut hasher, &bytes);
        }
    }
    Ok(*hasher.finalize().as_bytes())
}

fn segment_cache_key(params: &SegmentKeyParams<'_>, start_frame: u32, end_frame: u32) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"nsh-motion-segment-cache-v1");
    put_bytes(&mut hasher, params.bundle_bytes);
    put_bytes(&mut hasher, params.props_json);
    put_str(&mut hasher, params.composition_id);
    hasher.update(&start_frame.to_le_bytes());
    hasher.update(&end_frame.to_le_bytes());
    hasher.update(&params.width.to_le_bytes());
    hasher.update(&params.height.to_le_bytes());
    hasher.update(&params.scale.to_bits().to_le_bytes());
    hasher.update(&params.fps.to_bits().to_le_bytes());
    put_str(&mut hasher, codec_tag(params.codec));
    put_opt_u64(&mut hasher, params.crf.map(u64::from));
    put_str(&mut hasher, params.pixel_format.as_str());
    hasher.update(params.font_fingerprint);
    put_str(&mut hasher, params.extension);
    put_opt_u64(&mut hasher, params.bitrate);
    put_str(&mut hasher, params.encoding.preset.map_or("", Preset::name));
    put_str(&mut hasher, params.encoding.tune.map_or("", Tune::name));
    put_opt_u64(&mut hasher, params.encoding.gop.map(u64::from));
    put_opt_u64(&mut hasher, params.encoding.max_rate);
    hasher.update(&[u8::from(params.encoding.draft), u8::from(params.alpha_background)]);
    match params.motion_blur {
        Some(blur) => {
            hasher.update(&[1]);
            hasher.update(&blur.samples.to_le_bytes());
            hasher.update(&blur.shutter_angle.to_bits().to_le_bytes());
        }
        None => {
            hasher.update(&[0]);
        }
    }
    hasher.finalize().to_hex().to_string()
}

fn segment_cache_path(cache_dir: &Path, key: &str, extension: &str) -> PathBuf {
    if extension.is_empty() { cache_dir.join(key) } else { cache_dir.join(format!("{key}.{extension}")) }
}

fn is_cached_segment_file(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() > 0)
}

fn commit_cached_segment(temp: &Path, final_path: &Path) -> Result<(), Error> {
    match std::fs::rename(temp, final_path) {
        Ok(()) => Ok(()),
        Err(error) => {
            if is_cached_segment_file(final_path) {
                let _ = std::fs::remove_file(temp);
                Ok(())
            } else {
                Err(Error::io(format!("saving cached segment {}", final_path.display()), error))
            }
        }
    }
}

fn drain_ordered_frames(
    jobs: Receiver<FrameJob>,
    first: u32,
    total: u32,
    cancel: &Cancel,
    flatten: bool,
    mut emit: impl FnMut(u32, Frame, bool) -> Result<(), Error>,
) -> Result<bool, Error> {
    let mut pending: BTreeMap<u32, FrameKind> = BTreeMap::new();
    let mut next = first;
    let mut held: Option<(u32, Frame)> = None;
    let mut held_pixels: Option<Frame> = None;
    for job in jobs {
        // Keep receiving so the painters can finish, but write nothing after the cancel.
        if cancel.is_cancelled() {
            continue;
        }
        pending.insert(job.index, job.kind);
        while let Some(kind) = pending.remove(&next) {
            match kind {
                FrameKind::Paint(frame) => {
                    let frame = if flatten { flatten_over_black(&frame)? } else { frame };
                    if let Some((index, previous)) = held.take() {
                        emit(index, previous, false)?;
                    }
                    held = Some((next, frame));
                    held_pixels = None;
                }
                FrameKind::Duplicate => {
                    if let Some((index, frame)) = held.take() {
                        let copy = frame.clone();
                        emit(index, frame, false)?;
                        emit(next, copy.clone(), true)?;
                        held_pixels = Some(copy);
                    } else if let Some(pixels) = held_pixels.as_ref() {
                        emit(next, pixels.clone(), true)?;
                    } else {
                        return Err(Error::Media(nsh_media::MediaError::Writer(format!(
                            "frame {next} is held but no earlier frame was painted"
                        ))));
                    }
                }
            }
            next = next.saturating_add(1);
        }
    }
    // A cancelled render writes nothing more, the held frame included.
    if let Some((index, frame)) = held.take().filter(|_| !cancel.is_cancelled()) {
        emit(index, frame, false)?;
    }
    Ok(next.saturating_sub(first) == total)
}

/// Reorders painted frames, keeps the pixels of a frame that held ones repeat,
/// and writes every index to the ordered writer exactly once. After a cancel it
/// writes nothing more and stops ffmpeg with a bounded wait.
fn pump_frames(
    writer: OrderedWriter,
    jobs: Receiver<FrameJob>,
    hashes: bool,
    first: u32,
    total: u32,
    events: Sender<Event>,
    cancel: Cancel,
    flatten: bool,
    profiler: Arc<Profiler>,
) -> Result<(), Error> {
    let sender = writer.sender();
    let result = drain_ordered_frames(jobs, first, total, &cancel, flatten, |index, frame, duplicate| {
        write_frame(&sender, hashes, &events, first, index, frame, duplicate, &profiler)
    });
    drop(sender);
    if matches!(result, Ok(false)) && cancel.is_cancelled() {
        // The stop is the cause; ffmpeg's exit status after a cut stream is not an error to report.
        let _ = writer.abort(CANCEL_GRACE);
        return Err(Error::Cancelled);
    }
    // Finish even after an error: when ffmpeg died, its stderr names the cause,
    // while the pump only sees a closed writer channel.
    let finish_started = Instant::now();
    let finished = writer.finish().map_err(Error::Media);
    profiler.add_encode(finish_started.elapsed());
    match (result, finished) {
        (Err(error), Err(finish)) if writer_stopped(&error, WRITER_STOPPED) => Err(finish),
        (Err(error), _) => Err(error),
        (Ok(_), finished) => finished.map(|_| ()),
    }
}

fn pump_null(
    jobs: Receiver<FrameJob>,
    hashes: bool,
    first: u32,
    total: u32,
    events: Sender<Event>,
    cancel: Cancel,
    flatten: bool,
) -> Result<(), Error> {
    let result = drain_ordered_frames(jobs, first, total, &cancel, flatten, |index, frame, duplicate| {
        if hashes {
            let digest = *blake3::hash(frame.data()).as_bytes();
            let _ = events.send(Event::Hash { index, digest });
        }
        let _ = events.send(Event::Wrote { duplicate });
        Ok(())
    });
    if matches!(result, Ok(false)) && cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    result.map(|_| ())
}

/// True when `error` is the writer's "stopped" message `message`.
fn writer_stopped(error: &Error, message: &str) -> bool {
    matches!(error, Error::Media(nsh_media::MediaError::Writer(text)) if text == message)
}

fn write_frame(
    sender: &FrameSender,
    hashes: bool,
    events: &Sender<Event>,
    first: u32,
    index: u32,
    frame: Frame,
    duplicate: bool,
    profiler: &Profiler,
) -> Result<(), Error> {
    // The encoder counts output frames from 0; the hash and the events keep the
    // composition's frame numbers. Report only frames the writer accepted.
    let digest = hashes.then(|| *blake3::hash(frame.data()).as_bytes());
    let encode_started = Instant::now();
    let sent = sender.send(u64::from(index - first), frame).map_err(Error::Media);
    profiler.add_encode(encode_started.elapsed());
    sent?;
    if let Some(digest) = digest {
        let _ = events.send(Event::Hash { index, digest });
    }
    let _ = events.send(Event::Wrote { duplicate });
    Ok(())
}

/// True when the tree-shaken bundle retains any path able to post `"nsh-motion:audio"` clips.
///
/// Rolldown tree-shakes unused components (`<Audio>`, `<Video>`, `<Narration>`) out when a composition has none,
/// while retaining `postClip` whenever audio is reachable on any frame, sequence, or conditional branch.
fn bundle_may_emit_audio(bundle: &Bundle) -> bool {
    bundle.code().contains(crate::driver::AUDIO_POST)
}

/// What the audio pre-pass steps the composition with: the render's own settings, so the clips it finds are the render's.
struct AudioPass<'a> {
    props: Option<&'a Value>,
    composition: Option<&'a str>,
    system_fonts: bool,
    motion_blur: Option<MotionBlur>,
    scale: f32,
    delay_timeout: Duration,
}

/// The audio pre-pass: registers every `<Audio>` the composition mounts over its whole duration, then drops the
/// engine. Audio must be known before ffmpeg starts, and a clip inside a `<Sequence>` or a list row only posts when
/// it mounts. The pre-pass feeds the engine what a render feeds it, sub-frame by sub-frame: the scroll reports, the
/// shader readiness and the cancel check. It does not paint: no display list, no image preload, no video decode.
/// GPU views are not drawn here, so the events a view emits are the one thing the pre-pass does not see.
fn collect_audio(
    bundle: &Bundle,
    pass: AudioPass<'_>,
    cancel: &Cancel,
) -> Result<(Vec<crate::AudioClip>, CompositionMeta), Error> {
    let check = cancel.clone();
    let mut stepper = Stepper::start(
        bundle,
        StepSetup {
            scale: pass.scale,
            props: pass.props,
            composition: pass.composition,
            motion_blur: pass.motion_blur,
            system_fonts: pass.system_fonts,
            decoders: DecoderKill::default(),
            gpu: None,
            views: None,
            warnings: false,
            delay_timeout: pass.delay_timeout,
            images: ImageStore::default(),
        },
        move || check.is_cancelled(),
    )?;
    let meta = stepper.meta().clone();
    if !bundle_may_emit_audio(bundle) {
        return Ok((Vec::new(), meta));
    }
    for frame in 0..meta.duration_in_frames {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        stepper.step(frame, false)?;
    }
    Ok((stepper.audio_clips(), meta))
}

/// Muxes the composition's audio over its whole length into an AAC file at `output`. Returns false, and
/// writes nothing, when no clip is audible. The exact preview serves the file.
pub(crate) fn audio_track(
    bundle: &Bundle,
    props: Option<&Value>,
    composition: Option<&str>,
    system_fonts: bool,
    cancel: &Cancel,
    output: &Path,
) -> Result<bool, Error> {
    write_audio(bundle, props, composition, system_fonts, cancel, output, DriverOptions::default().delay_timeout, None)
        .map(|duration| duration.is_some())
}

fn write_audio(
    bundle: &Bundle,
    props: Option<&Value>,
    composition: Option<&str>,
    system_fonts: bool,
    cancel: &Cancel,
    output: &Path,
    delay_timeout: Duration,
    bitrate: Option<u64>,
) -> Result<Option<f64>, Error> {
    let pass = AudioPass { props, composition, system_fonts, motion_blur: None, scale: 1.0, delay_timeout };
    let (clips, meta) = collect_audio(bundle, pass, cancel)?;
    let duration_s = f64::from(meta.duration_in_frames) / meta.fps;
    let assets = AssetResolver::new(bundle.asset_root(), bundle.extensions.ui_sets())?;
    let mut videos = VideoFrames::new(assets.clone(), DecoderKill::default());
    let inputs = audio_inputs(&clips, &assets, &mut videos, 0.0, duration_s)?;
    if inputs.is_empty() {
        return Ok(None);
    }
    let encoded = nsh_media::encode_audio(output, &inputs, duration_s, bitrate, || cancel.is_cancelled());
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    encoded?;
    Ok(Some(duration_s))
}

pub fn render_audio(job: &RenderJob) -> Result<AudioSummary, Error> {
    let started = Instant::now();
    let container = Container::from_path(&job.output).map_err(Error::Media)?;
    if !container.is_audio_only() {
        return Err(Error::invalid(format!("{} is not an audio file; write .wav, .mp3 or .m4a", job.output.display())));
    }
    if job.encoding.muted {
        return Err(Error::invalid("--muted leaves an audio file with nothing in it; drop --muted or write a video"));
    }
    check_output(&job.output)?;
    let temp = partial_path(&job.output).map_err(|error| {
        Error::io(format!("reserving a partial audio file next to {}", job.output.display()), error)
    })?;
    let mut partial = PartialVideo { path: temp.clone(), cancel: job.cancel.clone(), keep: false };
    let bundle = compile_with(
        &job.entry,
        &CompileOptions { extensions: job.extensions.clone(), fps: job.fps, ..CompileOptions::default() },
    )?;
    let Some(duration_s) = write_audio(
        &bundle,
        job.props.as_ref(),
        job.composition.as_deref(),
        job.system_fonts,
        &job.cancel,
        &temp,
        job.delay_timeout,
        job.encoding.audio_bitrate,
    )?
    else {
        return Err(Error::invalid(format!("the composition has no sound to write to {}", job.output.display())));
    };
    std::fs::rename(&temp, &job.output)
        .map_err(|error| Error::io(format!("moving the audio file to {}", job.output.display()), error))?;
    partial.keep = true;
    Ok(AudioSummary { output: job.output.clone(), duration_s, elapsed: started.elapsed() })
}

pub fn scale_to(
    entry: &Path,
    composition: Option<&str>,
    extensions: &Extensions,
    width: u32,
    height: u32,
) -> Result<f32, Error> {
    let metas = compositions_with(entry, extensions)?;
    let meta = find_composition(&metas, entry, composition)?;
    if u64::from(width) * u64::from(meta.height) != u64::from(height) * u64::from(meta.width) {
        return Err(Error::invalid(format!(
            "--size {width}x{height} has different proportions from the composition's {}x{}; give a size with the same proportions, or use --scale",
            meta.width, meta.height
        )));
    }
    Ok(width as f32 / meta.width as f32)
}

pub(crate) fn draft_scale(
    entry: &Path,
    composition: Option<&str>,
    extensions: &Extensions,
    scale: f32,
) -> Result<f32, Error> {
    let metas = compositions_with(entry, extensions)?;
    let meta = find_composition(&metas, entry, composition)?;
    Ok(even_scale(meta.width, meta.height, scale))
}

fn find_composition<'a>(
    metas: &'a [CompositionMeta],
    entry: &Path,
    composition: Option<&str>,
) -> Result<&'a CompositionMeta, Error> {
    metas.iter().find(|meta| composition.is_none_or(|id| meta.id == id)).ok_or_else(|| match composition {
        Some(id) => Error::invalid(format!("{} registers no composition {id:?}", entry.display())),
        None => Error::invalid(format!("{} registers no composition", entry.display())),
    })
}

fn even_scale(width: u32, height: u32, scale: f32) -> f32 {
    let window = |pixels: u32| {
        let even = (pixels as f32 * scale / 2.0).round().max(1.0) * 2.0;
        ((even - 0.5) / pixels as f32, (even + 0.5) / pixels as f32)
    };
    let (width_low, width_high) = window(width);
    let (height_low, height_high) = window(height);
    let low = width_low.max(height_low);
    let high = width_high.min(height_high);
    if low < high { (low + high) / 2.0 } else { scale }
}

fn sequence_for(dir: &Path, format: ImageFormat, pattern: Option<&str>) -> Result<ImageSequence, Error> {
    let sequence = match format {
        ImageFormat::Png => ImageSequence::png(dir),
        ImageFormat::Jpeg { quality } => ImageSequence::jpeg(dir, quality),
        ImageFormat::WebP { quality } => ImageSequence::webp(dir, quality),
    };
    match pattern {
        Some(pattern) => sequence.with_pattern(pattern).map_err(Error::Media),
        None => Ok(sequence),
    }
}

fn painted_frames(range: FrameRange, every: u32) -> u32 {
    let first = range.start.div_ceil(every) * every;
    if first > range.end { 0 } else { (range.end - first) / every + 1 }
}

fn check_crop(crop: Crop, size: FrameSize) -> Result<(), Error> {
    let inside = crop.width > 0
        && crop.height > 0
        && crop.x.checked_add(crop.width).is_some_and(|right| right <= size.width)
        && crop.y.checked_add(crop.height).is_some_and(|bottom| bottom <= size.height);
    if inside {
        Ok(())
    } else {
        Err(Error::invalid(format!(
            "--crop {},{},{},{} does not fit in the {size} frame",
            crop.x, crop.y, crop.width, crop.height
        )))
    }
}

fn audio_inputs(
    clips: &[crate::AudioClip],
    assets: &AssetResolver,
    videos: &mut VideoFrames,
    range_start_s: f64,
    range_duration_s: f64,
) -> Result<Vec<AudioInput>, Error> {
    let mut inputs = Vec::with_capacity(clips.len());
    for clip in clips {
        // Source seconds where this clip stops: its own trim, or its sequence's end.
        let source_start = clip.trim_start_s.max(0.0);
        let source_end = match (clip.trim_end_s, clip.end_s) {
            _ if clip.looped => clip.trim_end_s,
            (Some(trim), Some(end)) => {
                Some(trim.min(source_start + (end - clip.start_s).max(0.0) * clip.playback_rate))
            }
            (Some(trim), None) => Some(trim),
            (None, Some(end)) => Some(source_start + (end - clip.start_s).max(0.0) * clip.playback_rate),
            (None, None) => None,
        };
        // The output starts at range_start_s, so every clip moves back by it.
        let mut start_s = clip.start_s - range_start_s;
        let mut trim_start_s = source_start;
        if clip.end_s.is_some_and(|end| end <= range_start_s) || start_s >= range_duration_s {
            continue;
        }
        let cut = (-start_s).max(0.0);
        if start_s < 0.0 {
            start_s = 0.0;
            if !clip.looped {
                trim_start_s += cut * clip.playback_rate;
            }
        }
        if source_end.is_some_and(|end| end <= trim_start_s) {
            continue;
        }
        let what = if clip.from_video { "video" } else { "audio" };
        let path = resolve_media(&clip.src, assets, what)?;
        // A <Video>'s sound is optional: a file without an audio stream has nothing to mix.
        if clip.from_video && !videos.has_audio(&clip.src)? {
            continue;
        }
        let mut input = AudioInput::new(path);
        input.start_s = start_s;
        input.trim_start_s = trim_start_s;
        input.trim_end_s = source_end;
        input.volume = clip.volume.clamp(0.0, MAX_AUDIO_VOLUME);
        input.pan = clip.pan;
        input.playback_rate = clip.playback_rate;
        input.pitch_semitones = clip.pitch_semitones;
        input.lowpass_hz = clip.lowpass_hz;
        input.highpass_hz = clip.highpass_hz;
        input.envelope = envelope_from(&clip.envelope, cut);
        input.looped = clip.looped;
        if clip.looped {
            input.loop_length_s = clip.end_s.map(|end| end - range_start_s - start_s);
            input.loop_offset_s = cut;
        }
        inputs.push(input);
    }
    Ok(inputs)
}

fn envelope_from(points: &[(f64, f64)], offset: f64) -> Vec<(f64, f64)> {
    if offset <= 0.0 || points.is_empty() {
        return points.to_vec();
    }
    let mut shifted = vec![(0.0, envelope_gain(points, offset))];
    for &(time, gain) in points {
        let shifted_time = time - offset;
        if shifted_time >= shifted[shifted.len() - 1].0 + ENVELOPE_SPACING {
            shifted.push((shifted_time, gain));
        }
    }
    shifted
}

const ENVELOPE_SPACING: f64 = 1e-4;

const MAX_AUDIO_VOLUME: f64 = 4.0;

fn envelope_gain(points: &[(f64, f64)], time: f64) -> f64 {
    match points.iter().position(|&(point, _)| point > time) {
        None => points.last().map_or(1.0, |&(_, gain)| gain),
        Some(0) => points[0].1,
        Some(next) => {
            let ((from, from_gain), (to, to_gain)) = (points[next - 1], points[next]);
            if to - time < ENVELOPE_SPACING {
                return to_gain;
            }
            from_gain + (to_gain - from_gain) * (time - from) / (to - from)
        }
    }
}

/// The local file a `<Audio>` or `<Video>` source names: `asset:/` is the app's, a relative path is from it.
pub(crate) fn resolve_media(src: &str, assets: &AssetResolver, what: &str) -> Result<PathBuf, Error> {
    if crate::remote::is_remote(src) {
        return crate::remote::fetch(src);
    }
    if src.starts_with("data:") {
        return Err(Error::invalid(format!(
            "{what} data URIs are not supported yet: use a file path or an asset import"
        )));
    }
    let path = if let Some(rest) = src.strip_prefix("asset:/") {
        assets.file(rest)
    } else if Path::new(src).is_absolute() {
        PathBuf::from(src)
    } else {
        assets.root().join(src)
    };
    // Bundle paths are canonical, which on Windows means \\?\ prefixed; ffmpeg is handed the plain form.
    let path = strip_verbatim(path);
    let metadata =
        std::fs::metadata(&path).map_err(|error| Error::io(format!("reading {what} {}", path.display()), error))?;
    if !metadata.is_file() {
        return Err(Error::invalid(format!("{what} {} is not a file", path.display())));
    }
    Ok(path)
}

fn resolve_range(frames: Option<FrameSpan>, meta: &CompositionMeta) -> Result<FrameRange, Error> {
    match frames {
        Some(span) => span.resolve(meta.duration_in_frames, meta.fps),
        None => Ok(FrameRange { start: 0, end: meta.duration_in_frames.saturating_sub(1) }),
    }
}

fn default_concurrency() -> usize {
    thread::available_parallelism().map(|cores| cores.get()).unwrap_or(1).clamp(1, 8)
}

fn fps_from_f64(fps: f64) -> Result<Fps, Error> {
    if !fps.is_finite() || fps <= 0.0 || fps > 10_000.0 {
        return Err(Error::invalid(format!("the composition's fps must be positive, got {fps}")));
    }
    let whole = fps.round();
    if (fps - whole).abs() < 1e-6 {
        return Fps::try_new(whole as u32, 1).map_err(Error::Media);
    }
    for numerator in [23u32, 24, 29, 30, 47, 48, 59, 60, 119, 120] {
        if (fps - f64::from(numerator) * 1000.0 / 1001.0).abs() < 1e-3 {
            return Fps::try_new(numerator * 1000, 1001).map_err(Error::Media);
        }
    }
    Fps::try_new((fps * 1000.0).round() as u32, 1000).map_err(Error::Media)
}

/// True when the list draws an image key the render has not seen yet.
fn has_new_image(list: &DisplayList, seen: &mut HashSet<Arc<str>>) -> bool {
    let mut new = false;
    // Visits the pictures nested in transitions too: a clip shown only in a `from` picture still needs its frame.
    list.visit(&mut |item| match item {
        // A pixel image's key names no file, and each frame's key is new: neither is kept.
        DisplayItem::Image(image) if image.pixels.is_none() => new |= seen.insert(image.key.clone()),
        DisplayItem::Canvas(canvas) => {
            for image in canvas.drawing.images() {
                new |= seen.insert(image.uri.clone());
            }
        }
        _ => {}
    });
    new
}

fn write_hashes(path: &Path, hashes: &BTreeMap<u32, [u8; 32]>) -> Result<(), Error> {
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|error| Error::io(format!("creating {}", parent.display()), error))?;
    }
    let mut text = String::with_capacity(hashes.len() * 71);
    for (index, digest) in hashes {
        text.push_str(&format!("{index:05} "));
        for byte in digest {
            text.push_str(&format!("{byte:02x}"));
        }
        text.push('\n');
    }
    std::fs::write(path, text).map_err(|error| Error::io(format!("writing {}", path.display()), error))
}

#[cfg(test)]
mod tests {
    static INJECTION: Mutex<()> = Mutex::new(());

    fn ffmpeg_present() -> bool {
        std::process::Command::new(nsh_media::ffmpeg_binary())
            .arg("-version")
            .output()
            .is_ok_and(|output| output.status.success())
    }

    fn assets_at(dir: &Path) -> AssetResolver {
        AssetResolver::new(dir, &[]).expect("resolves")
    }

    use super::*;
    use crate::bundle::verbatim_text;

    #[test]
    fn a_paint_failure_on_one_frame_ends_the_render_with_that_error() {
        let dir = tempfile::tempdir().unwrap();
        let source = std::fs::read_to_string(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/render/animated.tsx"),
        )
        .unwrap();
        let entry = dir.path().join("video.tsx");
        std::fs::write(&entry, source.replace("durationInFrames={12}", "durationInFrames={400}")).unwrap();
        let mut job = FramesJob::new(&entry, dir.path().join("frames"));
        job.concurrency = Some(4);
        let stepped = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let seen = stepped.clone();
        let _serial = INJECTION.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        // No other test of this binary paints this many frames, so none meets the failure.
        INJECTED_PAINT_FAILURE.store(120, Ordering::SeqCst);
        let result = render_frames(&job, move |progress| {
            seen.fetch_max(progress.frame, Ordering::SeqCst);
        });
        INJECTED_PAINT_FAILURE.store(u32::MAX, Ordering::SeqCst);
        let error = result.expect_err("the render fails with the painter's error");
        assert!(error.to_string().contains("an injected paint failure"), "{error}");
        let last = stepped.load(Ordering::SeqCst);
        assert!(last < 300, "stepping stopped at frame {last} of 400, not at the end");
    }

    #[test]
    fn a_segment_that_fails_removes_the_segment_directory_and_the_partial_video() {
        if !ffmpeg_present() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let source = std::fs::read_to_string(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/render/animated.tsx"),
        )
        .unwrap();
        let entry = dir.path().join("video.tsx");
        std::fs::write(&entry, source.replace("durationInFrames={12}", "durationInFrames={400}")).unwrap();
        let output = dir.path().join("out.mp4");
        let mut job = RenderJob::new(&entry, &output);
        job.hardware = Hardware::Software;
        job.segments = Segments::Count(3);
        let _serial = INJECTION.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        INJECTED_PAINT_FAILURE.store(120, Ordering::SeqCst);
        let result = render(&job, |_| {});
        INJECTED_PAINT_FAILURE.store(u32::MAX, Ordering::SeqCst);
        let error = result.expect_err("the segmented render fails with the painter's error");
        assert!(error.to_string().contains("an injected paint failure"), "{error}");
        assert!(!output.exists());
        let leftovers: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".nsh-segments-") || name.contains(".partial-"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn a_clip_that_a_scroll_mounts_is_in_the_pre_pass() {
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/render/scroll-audio.tsx");
        let bundle = crate::bundle::compile(&entry).unwrap();
        let pass = AudioPass {
            props: None,
            composition: None,
            system_fonts: false,
            motion_blur: None,
            scale: 1.0,
            delay_timeout: DriverOptions::default().delay_timeout,
        };
        let (clips, _) = collect_audio(&bundle, pass, &Cancel::new()).expect("the pre-pass");
        assert_eq!(clips.len(), 1, "the row the scroll at frame 5 brings into view mounts its clip");
        // A clip starts where its <Sequence> does, whenever it mounts.
        assert_eq!(clips[0].start_s, 0.0);
    }

    #[test]
    fn frame_rates_become_exact_rationals() {
        assert_eq!(fps_from_f64(30.0).unwrap().as_arg(), "30/1");
        assert_eq!(fps_from_f64(23.976).unwrap().as_arg(), "24000/1001");
        assert_eq!(fps_from_f64(29.97).unwrap().as_arg(), "30000/1001");
        assert_eq!(fps_from_f64(12.5).unwrap().as_arg(), "12500/1000");
        assert!(fps_from_f64(0.0).is_err());
        assert!(fps_from_f64(f64::NAN).is_err());
    }

    fn videos(dir: &Path) -> VideoFrames {
        VideoFrames::new(assets_at(dir), DecoderKill::default())
    }

    #[test]
    fn audio_clips_map_into_the_rendered_range() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("tone.wav"), b"not audio").unwrap();
        let clip = |start_s, end_s, trim_start_s, trim_end_s| crate::AudioClip {
            src: "tone.wav".into(),
            start_s,
            end_s,
            trim_start_s,
            trim_end_s,
            volume: 0.5,
            envelope: Vec::new(),
            looped: false,
            from_video: false,
            pan: 0.0,
            playback_rate: 1.0,
            pitch_semitones: 0.0,
            lowpass_hz: None,
            highpass_hz: None,
        };

        // A clip that began before the range starts at once, mid-source.
        let shifted = audio_inputs(
            &[clip(1.0, Some(2.0), 0.25, Some(1.25))],
            &assets_at(dir.path()),
            &mut videos(dir.path()),
            1.5,
            1.0,
        )
        .unwrap();
        assert_eq!(shifted.len(), 1);
        assert_eq!(shifted[0].start_s, 0.0);
        assert_eq!(shifted[0].trim_start_s, 0.75);
        assert_eq!(shifted[0].trim_end_s, Some(1.25));

        // A clip wholly inside the range keeps its trim and shifts its start.
        let inside = audio_inputs(
            &[clip(2.0, Some(2.5), 0.25, None)],
            &assets_at(dir.path()),
            &mut videos(dir.path()),
            1.5,
            1.0,
        )
        .unwrap();
        assert_eq!(inside.len(), 1);
        assert_eq!(inside[0].start_s, 0.5);
        assert_eq!(inside[0].trim_start_s, 0.25);
        assert_eq!(inside[0].trim_end_s, Some(0.75));

        let faded = crate::AudioClip { envelope: vec![(0.0, 0.0), (2.0, 1.0)], ..clip(1.0, Some(3.0), 0.0, None) };
        let cut = audio_inputs(&[faded], &assets_at(dir.path()), &mut videos(dir.path()), 1.5, 1.0).unwrap();
        assert_eq!(cut[0].start_s, 0.0);
        assert_eq!(cut[0].trim_start_s, 0.5);
        assert_eq!(cut[0].envelope, [(0.0, 0.25), (1.5, 1.0)]);
        assert!(!cut[0].looped);

        let looped = crate::AudioClip { looped: true, ..clip(1.0, Some(3.0), 0.25, Some(0.75)) };
        let cut = audio_inputs(&[looped], &assets_at(dir.path()), &mut videos(dir.path()), 1.5, 1.0).unwrap();
        assert_eq!(cut[0].start_s, 0.0);
        assert_eq!(cut[0].trim_start_s, 0.25, "a loop keeps its trim: the cut is an offset into the loop");
        assert_eq!(cut[0].trim_end_s, Some(0.75));
        assert_eq!(cut[0].loop_offset_s, 0.5);
        assert_eq!(cut[0].loop_length_s, Some(1.5));
        assert!(cut[0].looped);

        let open = crate::AudioClip { looped: true, ..clip(2.0, Some(2.5), 0.25, None) };
        let inside = audio_inputs(&[open], &assets_at(dir.path()), &mut videos(dir.path()), 1.5, 1.0).unwrap();
        assert_eq!(inside[0].start_s, 0.5);
        assert_eq!(inside[0].loop_offset_s, 0.0);
        assert_eq!(inside[0].loop_length_s, Some(0.5));
        assert_eq!(inside[0].trim_end_s, None);

        // Clips that end before the range or start after it are not muxed.
        let outside = audio_inputs(
            &[clip(0.0, Some(1.0), 0.0, None), clip(3.0, Some(4.0), 0.0, None), clip(4.0, None, 0.0, None)],
            &assets_at(dir.path()),
            &mut videos(dir.path()),
            1.5,
            1.0,
        )
        .unwrap();
        assert!(outside.is_empty(), "{outside:?}");
    }

    #[test]
    fn a_playback_rate_stretches_the_source_span_it_maps() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("tone.wav"), b"not audio").unwrap();
        let clip = crate::AudioClip {
            src: "tone.wav".into(),
            start_s: 1.0,
            end_s: Some(3.0),
            trim_start_s: 0.0,
            trim_end_s: None,
            volume: 1.0,
            envelope: Vec::new(),
            looped: false,
            from_video: false,
            pan: 0.0,
            playback_rate: 2.0,
            pitch_semitones: 0.0,
            lowpass_hz: None,
            highpass_hz: None,
        };
        let whole =
            audio_inputs(std::slice::from_ref(&clip), &assets_at(dir.path()), &mut videos(dir.path()), 0.0, 10.0)
                .unwrap();
        assert_eq!(
            (whole[0].start_s, whole[0].trim_end_s),
            (1.0, Some(4.0)),
            "two timeline seconds are four source seconds"
        );
        assert_eq!(whole[0].playback_rate, 2.0);
        let cut = audio_inputs(&[clip], &assets_at(dir.path()), &mut videos(dir.path()), 1.5, 10.0).unwrap();
        assert_eq!((cut[0].start_s, cut[0].trim_start_s), (0.0, 1.0), "half a timeline second is one source second");
        assert_eq!(cut[0].trim_end_s, Some(4.0));
    }

    #[test]
    fn an_envelope_starts_where_the_range_does() {
        let points = [(0.0, 0.0), (2.0, 1.0), (3.0, 0.0)];
        assert_eq!(envelope_from(&points, 0.0), points);
        assert_eq!(envelope_from(&points, 1.0), [(0.0, 0.5), (1.0, 1.0), (2.0, 0.0)]);
        assert_eq!(envelope_from(&points, 2.5), [(0.0, 0.5), (0.5, 0.0)]);
        assert_eq!(envelope_from(&points, 4.0), [(0.0, 0.0)]);
    }

    #[test]
    fn a_cut_envelope_has_no_point_closer_than_a_tenth_of_a_millisecond() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("tone.wav"), b"not audio").unwrap();
        let envelope: Vec<(f64, f64)> =
            (0..48).map(|frame| (f64::from(frame) / 24.0, f64::from(frame % 7) / 6.0)).collect();
        for range_frame in [8, 11, 13, 26, 29, 32] {
            let clip = crate::AudioClip {
                src: "tone.wav".into(),
                start_s: 1.0 / 24.0,
                end_s: None,
                trim_start_s: 0.0,
                trim_end_s: None,
                volume: 1.0,
                envelope: envelope.clone(),
                looped: false,
                from_video: false,
                pan: 0.0,
                playback_rate: 1.0,
                pitch_semitones: 0.0,
                lowpass_hz: None,
                highpass_hz: None,
            };
            let inputs = audio_inputs(
                &[clip],
                &assets_at(dir.path()),
                &mut videos(dir.path()),
                f64::from(range_frame) / 24.0,
                10.0,
            )
            .unwrap();
            let points = &inputs[0].envelope;
            assert_eq!(points[0].0, 0.0, "range {range_frame}: {points:?}");
            for pair in points.windows(2) {
                assert!(pair[1].0 - pair[0].0 >= 1e-4, "range {range_frame}: {points:?}");
            }
        }
    }

    #[test]
    fn a_painter_treats_a_stopped_pump_as_a_consequence() {
        let (pump, jobs) = mpsc::sync_channel(1);
        drop(jobs);
        let (work, tasks) = mpsc::sync_channel(1);
        work.send(Task::Duplicate { sink: Arc::new(Sink::Pump(pump)), index: 3 }).unwrap();
        drop(work);
        let (events, _received) = mpsc::channel();
        let shared = LaneShared {
            events,
            failures: FailureSlot::default(),
            assets: assets_at(&PathBuf::new()),
            fonts: Arc::new(FontRegistry::new(false)),
            gpu: nsh_render::Gpu::lazy(),
            images: ImageStore::default(),
            layout: FrameLayout::Rgba,
            pool: BufferPool::default(),
            cache: None,
            profiler: Arc::default(),
            cancel: Cancel::new(),
            hashes: false,
            flatten: false,
            opaque: false,
            on_gpu: Arc::default(),
            #[cfg(target_os = "macos")]
            apple_pool: Arc::default(),
        };
        let result = paint(Arc::new(Mutex::new(tasks)), shared);
        assert!(result.is_ok(), "the pump records the encoder failure: {result:?}");
    }

    #[test]
    fn verbatim_prefixes_are_dropped_for_ffmpeg() {
        assert_eq!(verbatim_text(r"\\?\C:\clips\a.wav").as_deref(), Some(r"C:\clips\a.wav"));
        assert_eq!(verbatim_text(r"\\?\UNC\server\share\a.wav").as_deref(), Some(r"\\server\share\a.wav"));
        assert_eq!(verbatim_text(r"C:\clips\a.wav"), None);
    }

    #[test]
    fn the_partial_video_is_named_for_this_process_and_skips_taken_names() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("demo.mp4");
        let pid = std::process::id();
        let first = partial_path(&output).unwrap();
        assert_eq!(first, dir.path().join(format!("demo.partial-{pid}.mp4")));
        assert!(first.is_file(), "the name is reserved on disk");
        assert_eq!(partial_path(&output).unwrap(), dir.path().join(format!("demo.partial-{pid}-1.mp4")));
    }

    #[test]
    fn ranges_validate_their_order() {
        assert!(FrameRange::new(5, 4).is_err());
        assert_eq!(FrameRange::new(5, 5).unwrap().count(), 1);
        assert_eq!(FrameRange::new(0, 9).unwrap().count(), 10);
    }

    #[test]
    fn a_blend_of_one_level_returns_that_level() {
        for level in 0..=255u8 {
            let mut sums = vec![0u32; 4];
            accumulate(&[level, level, level, 255], 3, &mut sums, true);
            let mut out = [0u8; 4];
            resolve(&sums, 3, &mut out);
            assert_eq!(out, [level, level, level, 255], "level {level}");
        }
    }

    #[test]
    fn a_blend_of_black_and_white_averages_in_linear_light() {
        // Half of linear light is about 188 in sRGB; averaging the 8-bit levels would give 128.
        let mut sums = vec![0u32; 4];
        accumulate(&[0, 0, 0, 255], 1, &mut sums, true);
        accumulate(&[255, 255, 255, 255], 1, &mut sums, true);
        let mut out = [0u8; 4];
        resolve(&sums, 2, &mut out);
        assert!((187..=188).contains(&out[0]), "{out:?}");
        assert_eq!(out[3], 255);
    }

    #[test]
    fn a_clear_sub_frame_only_lowers_the_alpha() {
        let mut sums = vec![0u32; 4];
        accumulate(&[255, 0, 0, 255], 1, &mut sums, true);
        accumulate(&[0, 0, 0, 0], 1, &mut sums, false);
        let mut out = [0u8; 4];
        resolve(&sums, 2, &mut out);
        assert!(out[0] >= 253 && out[1] == 0 && out[2] == 0, "{out:?}");
        assert_eq!(out[3], 128);
    }

    #[test]
    fn the_srgb_tables_invert_each_other_on_every_level() {
        for level in 0..=255usize {
            assert_eq!(usize::from(LINEAR_TO_SRGB[usize::from(SRGB_TO_LINEAR[level])]), level);
        }
    }

    #[test]
    fn a_render_that_leaves_nothing_out_names_nothing() {
        assert!(left_out(|_| 0).is_empty());
    }

    #[test]
    fn what_a_render_leaves_out_is_named_in_the_fixed_order() {
        let out = left_out(|kind| match kind {
            "GpuView" => 2,
            "Component" => 1,
            "Navigation header" => 0,
            _ => 0,
        });
        assert_eq!(out, vec![("Component".to_owned(), 1), ("GpuView".to_owned(), 2)]);
    }

    #[test]
    fn has_new_image_sees_an_image_nested_in_a_transition_picture() {
        use nsh_core::shader::Shader;
        use nsh_scene::display::{AxisPosition, ImageFit, ImageItem, Radii, Rect, Rgba, ShaderItem, Size};
        use std::collections::HashSet;
        let image = DisplayItem::Image(ImageItem {
            rect: Rect::new(0.0, 0.0, 64.0, 48.0),
            radii: Radii::uniform(0.0),
            key: Arc::from("picture-key"),
            data: None,
            fit: ImageFit::Contain,
            natural_size: None,
            position_x: AxisPosition::CENTER,
            position_y: AxisPosition::CENTER,
            opacity: 1.0,
            tint: None,
            blur: 0.0,
            pixels: None,
        });
        let mut before = DisplayList::new(Size::new(64.0, 48.0), 1.0, Rgba::TRANSPARENT);
        before.push(image);
        let item = ShaderItem {
            shader: Shader::compile("fn shade(uv: vec2f) -> vec4f { return vec4f(1.0); }").expect("compiles"),
            words: Arc::from(Vec::new()),
            size: Size::new(64.0, 48.0),
            scale: 1.0,
            time_s: 0.0,
            progress: 0.5,
            overflow: 0.0,
            render_scale: 1.0,
            role: nsh_core::shader::ShaderRole::Transition,
            from: Some(Arc::new(before)),
            clear: Rgba::TRANSPARENT,
        };
        let mut list = DisplayList::new(Size::new(64.0, 48.0), 1.0, Rgba::TRANSPARENT);
        list.push(DisplayItem::SaveLayerShader { item });
        list.push(DisplayItem::RestoreLayer);
        let mut seen = HashSet::new();
        assert!(has_new_image(&list, &mut seen), "the clip in the 'from' picture is new");
        assert!(!has_new_image(&list, &mut seen), "its key is kept after the first frame");
    }

    #[test]
    fn a_sequence_writes_the_frames_whose_index_is_a_multiple_of_every() {
        let range = FrameRange::new(30, 59).expect("a range");
        assert_eq!(painted_frames(range, 1), 30);
        assert_eq!(painted_frames(range, 10), 3);
        assert_eq!(painted_frames(FrameRange::new(31, 39).expect("a range"), 10), 0);
        assert_eq!(painted_frames(FrameRange::new(31, 40).expect("a range"), 10), 1);
    }

    #[test]
    fn a_draft_scale_keeps_both_sides_even() {
        for (width, height) in [(1080, 1350), (1920, 1080), (1280, 720), (1080, 1920)] {
            let scale = even_scale(width, height, 0.5);
            assert_eq!((width as f32 * scale).round() as u32 % 2, 0, "{width}x{height}");
            assert_eq!((height as f32 * scale).round() as u32 % 2, 0, "{width}x{height}");
            assert!((scale - 0.5).abs() < 0.01, "{width}x{height}: {scale}");
        }
    }

    #[test]
    fn a_crop_must_fit_inside_the_frame() {
        let size = FrameSize::new(64, 36);
        assert!(check_crop(Crop::new(0, 0, 64, 36), size).is_ok());
        assert!(check_crop(Crop::new(60, 0, 5, 1), size).is_err());
        assert!(check_crop(Crop::new(0, 0, 0, 1), size).is_err());
    }

    #[test]
    fn silent_bundle_lacks_audio_marker_while_conditional_late_audio_keeps_it() {
        let dir = tempfile::tempdir().unwrap();
        let silent = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/render/animated.tsx");
        let silent_bundle = crate::bundle::compile(&silent).unwrap();
        assert!(!bundle_may_emit_audio(&silent_bundle), "silent composition tree-shakes audio helper");

        let late_entry = dir.path().join("late-audio.tsx");
        std::fs::write(dir.path().join("tone.wav"), b"not audio").unwrap();
        std::fs::write(
            &late_entry,
            r##"import { mount } from "nsh";
import { AbsoluteFill, Audio, Composition, useCurrentFrame } from "nsh-motion";

function Late() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      {frame() >= 10 ? <Audio src="tone.wav" /> : null}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="late" width={64} height={64} fps={30} durationInFrames={12} component={Late} />);
"##,
        )
        .unwrap();
        let late_bundle = crate::bundle::compile(&late_entry).unwrap();
        assert!(bundle_may_emit_audio(&late_bundle), "conditional late audio retains audio helper");
        let pass = AudioPass {
            props: None,
            composition: None,
            system_fonts: false,
            motion_blur: None,
            scale: 1.0,
            delay_timeout: DriverOptions::default().delay_timeout,
        };
        let (clips, _) = collect_audio(&late_bundle, pass, &Cancel::new()).expect("collects late audio");
        assert_eq!(clips.len(), 1);
    }

    #[test]
    fn null_encoder_and_timings_profile_without_creating_output_or_encoding() {
        let dir = tempfile::tempdir().unwrap();
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/render/animated.tsx");
        let output = dir.path().join("should-not-exist.mp4");
        let timings = dir.path().join("reports/timings.json");

        let mut job = RenderJob::new(&entry, &output);
        job.null_encoder = true;
        job.timings = Some(timings.clone());
        let summary = render(&job, |_| {}).expect("null encoder render succeeds");
        assert!(!output.exists(), "null encoder writes no output video");
        assert_eq!(summary.frames, 12);
        assert_eq!(summary.painted + summary.deduped, 12);

        let report: Value = serde_json::from_str(&std::fs::read_to_string(&timings).unwrap()).unwrap();
        assert_eq!(report["audio_prepass_ms"].as_f64(), Some(0.0));
        assert_eq!(report["encode_ms"].as_f64(), Some(0.0));
        assert_eq!(report["frames"].as_u64(), Some(12));
        assert_eq!(report["width"].as_u64(), Some(320));
        assert_eq!(report["height"].as_u64(), Some(180));
        assert_eq!(report["segments"].as_u64(), Some(1));
        for key in ["bundle_ms", "step_ms", "paint_ms", "total_ms", "fps", "held_frames", "cache_hits"] {
            assert!(report.get(key).is_some_and(Value::is_number), "missing numeric {key}: {report}");
        }
    }

    #[test]
    fn segment_cache_keys_are_deterministic_and_cover_all_inputs() {
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/render/animated.tsx");
        let bundle_a = crate::bundle::compile(&entry).unwrap();
        let bundle_b = crate::bundle::compile(&entry).unwrap();
        let bytes_a = deterministic_bundle_bytes(&bundle_a);
        let bytes_b = deterministic_bundle_bytes(&bundle_b);
        assert_eq!(bytes_a, bytes_b, "separate compilations normalize scratch dir differences");

        let enc = Encoding::default();
        let fp = [9u8; 32];
        let base = SegmentKeyParams {
            bundle_bytes: &bytes_a,
            props_json: br#"{"a":1,"b":2}"#,
            composition_id: "comp",
            width: 1280,
            height: 720,
            scale: 1.0,
            fps: 30.0,
            codec: Codec::H264,
            crf: Some(18),
            bitrate: None,
            pixel_format: PixelFormat::Yuv420p,
            encoding: &enc,
            alpha_background: false,
            motion_blur: None,
            extension: "mp4",
            font_fingerprint: &fp,
        };
        let key = segment_cache_key(&base, 0, 29);
        assert_eq!(
            key,
            segment_cache_key(&SegmentKeyParams { bundle_bytes: &bytes_b, ..base }, 0, 29),
            "identical inputs across builds produce identical keys"
        );
        assert_ne!(key, segment_cache_key(&base, 30, 59));
        assert_ne!(key, segment_cache_key(&SegmentKeyParams { crf: Some(22), ..base }, 0, 29));
        assert_ne!(key, segment_cache_key(&SegmentKeyParams { pixel_format: PixelFormat::Yuv444p, ..base }, 0, 29));
        assert_ne!(key, segment_cache_key(&SegmentKeyParams { codec: Codec::Hevc, ..base }, 0, 29));
        assert_ne!(key, segment_cache_key(&SegmentKeyParams { props_json: br#"{"a":2}"#, ..base }, 0, 29));
        assert_ne!(key, segment_cache_key(&SegmentKeyParams { font_fingerprint: &[3u8; 32], ..base }, 0, 29));

        let mut canonical_a = Vec::new();
        let mut canonical_b = Vec::new();
        write_canonical_json(&serde_json::json!({"b": 2, "a": 1}), &mut canonical_a);
        write_canonical_json(&serde_json::json!({"a": 1, "b": 2}), &mut canonical_b);
        assert_eq!(canonical_a, canonical_b);
    }

    #[test]
    fn segment_cache_reuses_segments_on_hit_and_rebuilds_on_miss() {
        if !ffmpeg_present() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/render/animated.tsx");
        let cache_dir = dir.path().join("seg-cache");
        let first_out = dir.path().join("first.mp4");
        let second_out = dir.path().join("second.mp4");
        let third_out = dir.path().join("third.mp4");
        let timings_hit = dir.path().join("timings-hit.json");

        let mut job = RenderJob::new(&entry, &first_out);
        job.hardware = Hardware::Software;
        job.segments = Segments::Count(2);
        job.cache = Some(cache_dir.clone());
        let first_summary = render(&job, |_| {}).expect("initial segmented cached render succeeds");
        assert!(first_out.is_file());
        assert_eq!(first_summary.frames, 12);
        assert!(first_summary.painted > 0);
        let initial_files: Vec<PathBuf> = std::fs::read_dir(&cache_dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().and_then(OsStr::to_str) == Some("mp4"))
            .collect();
        assert_eq!(initial_files.len(), 2, "one cached segment file per segment");

        job.output = second_out.clone();
        job.timings = Some(timings_hit.clone());
        let second_summary = render(&job, |_| {}).expect("second segmented cached render hits cache");
        assert!(second_out.is_file());
        assert_eq!(second_summary.frames, 12);
        assert_eq!(second_summary.painted, 0, "cache hit paints zero frames");
        assert_eq!(second_summary.deduped, 0);
        let report: Value = serde_json::from_str(&std::fs::read_to_string(&timings_hit).unwrap()).unwrap();
        assert!(report["cache_hits"].as_u64().unwrap() >= 2, "{report}");

        job.output = third_out.clone();
        job.crf = Some(26);
        job.timings = None;
        let third_summary = render(&job, |_| {}).expect("changed crf invalidates cache and renders");
        assert!(third_out.is_file());
        assert!(third_summary.painted > 0);
        let total_files = std::fs::read_dir(&cache_dir)
            .unwrap()
            .filter(|entry| entry.as_ref().unwrap().path().extension().and_then(OsStr::to_str) == Some("mp4"))
            .count();
        assert_eq!(total_files, 4, "miss populates two new cached segments");
    }
}

#[cfg(test)]
mod frame_span_tests {
    use super::*;

    fn span(text: &str) -> FrameSpan {
        text.parse().expect("a span")
    }

    #[test]
    fn spans_resolve_against_the_composition_length_and_rate() {
        let range = |text: &str| span(text).resolve(300, 30.0).map(|range| (range.start, range.end));
        assert_eq!(range("1.5s..4s").expect("resolves"), (45, 120));
        assert_eq!(range("10%..50%").expect("resolves"), (30, 150));
        assert_eq!(range("90..").expect("resolves"), (90, 299));
        assert_eq!(range("90%..").expect("resolves"), (269, 299));
        assert_eq!(range("..end").expect("resolves"), (0, 299));
        assert_eq!(range(" 30 - 59 ").expect("resolves"), (30, 59));
        assert!(range("0-300").is_err(), "a range past the last frame");
        assert!(range("10s..").is_err(), "a time past the end");
        assert!("5-4".parse::<FrameSpan>().is_err(), "a range that ends before it starts");
        assert!("9..3".parse::<FrameSpan>().is_err(), "a range that ends before it starts");
    }
}

#[cfg(test)]
mod plane_tests {
    use super::*;

    fn noise(seed: u32) -> impl FnMut() -> u8 {
        let mut state = seed;
        move || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as u8
        }
    }

    #[test]
    fn accumulate_gives_the_general_sums_for_mixed_and_for_opaque_pixels() {
        let mut next = noise(99);
        let mut mixed = Vec::new();
        for index in 0..256 {
            let alpha = if index % 3 == 0 { 255 } else { next() };
            mixed.extend_from_slice(&[next(), next(), next(), alpha]);
        }
        let mut opaque = Vec::new();
        for _ in 0..256 {
            opaque.extend_from_slice(&[next(), next(), next(), 255]);
        }
        for (pixels, is_opaque) in [(&mixed, false), (&opaque, true)] {
            let mut fast = vec![0u32; pixels.len()];
            let mut general = vec![0u32; pixels.len()];
            accumulate(pixels, 3, &mut fast, is_opaque);
            let (pixel_chunks, sum_chunks) = (pixels.as_chunks::<4>().0, general.as_chunks_mut::<4>().0);
            accumulate_general(pixel_chunks, 3, sum_chunks);
            assert_eq!(fast, general);
        }
    }

    #[test]
    fn discard_partial_removes_every_open_partial_and_segment_directory() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("video.partial-1.mp4");
        let segments = dir.path().join(".nsh-segments-x");
        std::fs::write(&file, b"").unwrap();
        std::fs::create_dir(&segments).unwrap();
        std::fs::write(segments.join("segment-000.mp4"), b"x").unwrap();
        let cancel = Cancel::new();
        cancel.open_partial(file.clone());
        cancel.open_partial(segments.clone());
        cancel.discard_partial();
        assert!(!file.exists());
        assert!(!segments.exists());
    }

    #[test]
    fn a_repeated_key_is_painted_once_and_shares_the_frame() {
        let output = FrameOutput { cache: Some(Arc::new(Mutex::new(FrameCache::default()))), ..FrameOutput::rgba() };
        let key = [7u8; 32];
        let mut paints = 0;
        let mut paint = || -> Result<Frame, Error> {
            paints += 1;
            Ok(Frame::filled(FrameSize::new(2, 2), [1, 2, 3, 255]))
        };
        let first = cached_frame(&output, key, &mut paint).unwrap();
        let second = cached_frame(&output, key, &mut paint).unwrap();
        assert_eq!(paints, 1);
        assert_eq!(first, second);
    }

    #[test]
    fn segments_cut_at_lengths_that_depend_on_the_frame_count_only() {
        assert_eq!(segment_frame_counts(Segments::Off, 10, 30.0).unwrap(), vec![10]);
        assert_eq!(segment_frame_counts(Segments::Count(3), 10, 30.0).unwrap(), vec![4, 3, 3]);
        assert_eq!(segment_frame_counts(Segments::Count(4), 10, 30.0).unwrap(), vec![3, 3, 2, 2]);
        assert_eq!(segment_frame_counts(Segments::Count(3), 2, 30.0).unwrap(), vec![1, 1]);
        assert_eq!(segment_frame_counts(Segments::Count(3), 1, 30.0).unwrap(), vec![1]);
        assert_eq!(segment_frame_counts(Segments::Auto, 1800, 30.0).unwrap().len(), 30);
        assert_eq!(segment_frame_counts(Segments::Auto, 60, 30.0).unwrap(), vec![60]);
        assert_eq!(segment_frame_counts(Segments::Auto, 18_000, 30.0).unwrap().len(), 128);
        assert!(segment_frame_counts(Segments::Count(0), 10, 30.0).is_err());
        assert!(segment_frame_counts(Segments::Count(129), 1000, 30.0).is_err());
    }

    #[test]
    fn segments_need_a_software_h264_hevc_vp9_or_av1_encoder_from_ffmpeg() {
        assert!(check_segmenting(Codec::H264, Backend::Auto, Hardware::Software).is_ok());
        assert!(check_segmenting(Codec::Av1, Backend::Ffmpeg, Hardware::Auto).is_ok());
        assert!(check_segmenting(Codec::ProRes422, Backend::Auto, Hardware::Software).is_err());
        assert!(check_segmenting(Codec::Gif, Backend::Auto, Hardware::Software).is_err());
        assert!(check_segmenting(Codec::H264, Backend::Native, Hardware::Software).is_err());
        assert!(check_segmenting(Codec::H264, Backend::Auto, Hardware::VideoToolbox).is_err());
    }

    #[test]
    fn the_cache_evicts_the_least_recently_used_frame_past_its_frame_limit() {
        let frame = |value: u8| Frame::filled(FrameSize::new(1, 1), [value, 0, 0, 255]);
        let mut cache = FrameCache::with_limits(2, 1 << 20);
        cache.insert([1; 32], frame(1));
        cache.insert([2; 32], frame(2));
        assert!(cache.get(&[1; 32]).is_some());
        cache.insert([3; 32], frame(3));
        assert!(cache.get(&[2; 32]).is_none(), "the least recently used frame goes first");
        assert!(cache.get(&[1; 32]).is_some());
        assert!(cache.get(&[3; 32]).is_some());
    }

    #[test]
    fn the_cache_holds_no_more_pixel_bytes_than_its_limit() {
        let frame = Frame::filled(FrameSize::new(2, 2), [1, 2, 3, 4]);
        let mut cache = FrameCache::with_limits(64, 40);
        cache.insert([1; 32], frame.clone());
        cache.insert([2; 32], frame.clone());
        cache.insert([3; 32], frame.clone());
        assert!(cache.get(&[1; 32]).is_none());
        assert!(cache.get(&[2; 32]).is_some());
        assert!(cache.get(&[3; 32]).is_some());
        assert!(cache.bytes <= 40);
    }

    fn one_list(width: f32, height: f32, items: Vec<DisplayItem>) -> Vec<(DisplayList, u32)> {
        let mut list =
            DisplayList::new(nsh_scene::display::Size::new(width, height), 1.0, nsh_scene::display::Rgba::BLACK);
        for item in items {
            list.push(item);
        }
        vec![(list, 1)]
    }

    fn shadow(blur: f32) -> DisplayItem {
        DisplayItem::BoxShadow(nsh_scene::display::Shadow {
            rect: nsh_scene::display::Rect::new(10.0, 10.0, 40.0, 40.0),
            radii: nsh_scene::display::Radii::uniform(4.0),
            offset_x: 0.0,
            offset_y: 0.0,
            blur,
            spread: 0.0,
            color: nsh_scene::display::Rgba::BLACK,
            inset: false,
        })
    }

    #[test]
    fn auto_keeps_light_scenes_on_the_cpu_and_moves_heavy_ones_to_the_gpu() {
        assert!(!gains_from_gpu(&one_list(1920.0, 1080.0, vec![shadow(36.0)]), 1));
        assert!(!gains_from_gpu(&one_list(1920.0, 1080.0, Vec::new()), 2));
        assert!(gains_from_gpu(&one_list(1920.0, 1080.0, vec![shadow(80.0)]), 1));
        assert!(gains_from_gpu(&one_list(3840.0, 2160.0, Vec::new()), 1));
        assert!(gains_from_gpu(&one_list(640.0, 360.0, Vec::new()), 4));
        let blur = DisplayItem::SaveLayerFilter { filters: vec![nsh_scene::display::LayerFilter::Blur { sigma: 4.0 }] };
        assert!(gains_from_gpu(&one_list(640.0, 360.0, vec![blur, DisplayItem::Restore]), 1));
    }

    #[test]
    fn the_cpu_renderer_never_asks_for_a_gpu() {
        assert!(!should_use_gpu(Renderer::Cpu, &one_list(3840.0, 2160.0, Vec::new()), 16).expect("no GPU needed"));
    }
}
