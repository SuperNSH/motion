#[cfg(target_os = "macos")]
use std::sync::OnceLock;
use std::{
    collections::{BTreeMap, VecDeque},
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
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
    WRITER_STOPPED, encode_segment_audio, encode_webp, ffmpeg_installed, flatten_over_black, join_segments_with_audio,
    nv12_from_premultiplied, nv12_from_straight, write_jpeg, yuv420p_from_premultiplied, yuv420p_from_straight,
};
use nsh_render::{
    FontRegistry, ImageStore, Painter, SkiaTextEngine,
    blend::{accumulate, resolve},
};
use nsh_scene::{DisplayItem, DisplayList, Scene};
use rustc_hash::FxHashSet;
use serde_json::{Value, json};

use crate::{
    Driver, DriverOptions, Error, MotionBlur,
    assets::AssetResolver,
    bundle::{Bundle, CompileOptions, Extensions, canonical, compile_with, strip_verbatim},
    driver::CompositionMeta,
    gpu_views::GpuFrames,
    kit::{KitAnswers, SharedFonts},
    studio_edits::{self, EditDocument, ImageCache},
    video::VideoFrames,
};

pub(crate) const MAX_CONCURRENCY: usize = 256;

const PAINTERS_STOPPED: &str = "the paint workers stopped";

const PUMP_STOPPED: &str = "the frame pump stopped";

pub(crate) const ENGINE_STACK_BYTES: usize = 16 << 20;

const CANCEL_GRACE: Duration = Duration::from_secs(5);

const CANCEL_POLL: Duration = Duration::from_millis(20);

#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<CancelState>);

#[derive(Debug, Default)]
struct CancelState {
    cancelled: AtomicBool,
    partials: Mutex<Vec<PathBuf>>,
}

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::Acquire)
    }

    pub fn discard_partial(&self) {
        let paths = std::mem::take(&mut *self.partial_slot());
        for path in paths {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameRange {
    pub start: u32,
    pub end: u32,
}

impl FrameRange {
    pub fn new(start: u32, end: u32) -> Result<Self, Error> {
        if end < start {
            return Err(Error::invalid(format!("frame range {start}-{end} ends before it starts")));
        }
        Ok(Self { start, end })
    }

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
    pub frames: u32,
    pub duration_s: f64,
    pub elapsed: Duration,
}

#[derive(Clone, Debug)]
pub struct RenderJob {
    pub entry: PathBuf,
    pub composition: Option<String>,
    pub output: PathBuf,
    pub codec: Codec,
    pub crf: Option<u8>,
    pub bitrate: Option<u64>,
    pub hardware: Hardware,
    pub backend: Backend,
    pub frames: Option<FrameSpan>,
    pub concurrency: Option<usize>,
    pub scale: f32,
    pub props: Option<Value>,
    pub frame_hashes: Option<PathBuf>,
    pub motion_blur: Option<MotionBlur>,
    pub fps: Option<f64>,
    pub system_fonts: bool,
    pub cancel: Cancel,
    pub delay_timeout: Duration,
    pub extensions: Extensions,
    pub encoding: Encoding,
    pub segments: Segments,
    pub timings: Option<PathBuf>,
    pub cache: Option<PathBuf>,
    pub null_encoder: bool,
    pub renderer: Renderer,
    pub studio: Option<(String, EditDocument)>,
}

impl RenderJob {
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
            studio: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RenderSummary {
    pub frames: u32,
    pub painted: u32,
    pub deduped: u32,
    pub elapsed: Duration,
    pub fps: f64,
    pub output: PathBuf,
    pub left_out: Vec<(String, u64)>,
    pub audio_left_out: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub frame: u32,
    pub total: u32,
    pub painted: u32,
    pub deduped: u32,
}

impl Progress {
    pub fn done(&self) -> u32 {
        self.painted + self.deduped
    }
}

// why: JPEG has no alpha, so a JPEG frame is composited over opaque black first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImageFormat {
    #[default]
    Png,
    Jpeg {
        quality: u8,
    },
    WebP {
        quality: u8,
    },
}

#[derive(Clone, Debug)]
pub struct StillJob {
    pub entry: PathBuf,
    pub composition: Option<String>,
    pub output: PathBuf,
    pub frame: u32,
    pub scale: f32,
    pub props: Option<Value>,
    pub format: ImageFormat,
    pub motion_blur: Option<MotionBlur>,
    pub fps: Option<f64>,
    pub system_fonts: bool,
    pub cancel: Cancel,
    pub delay_timeout: Duration,
    pub crop: Option<Crop>,
    pub extensions: Extensions,
    pub renderer: Renderer,
    pub studio: Option<(String, EditDocument)>,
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
            studio: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StillSummary {
    pub frame: u32,
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub elapsed: Duration,
}

#[derive(Clone, Debug)]
pub struct FramesJob {
    pub entry: PathBuf,
    pub composition: Option<String>,
    pub output: PathBuf,
    pub frames: Option<FrameSpan>,
    pub concurrency: Option<usize>,
    pub scale: f32,
    pub props: Option<Value>,
    pub format: ImageFormat,
    pub every: u32,
    pub frame_pattern: Option<String>,
    pub motion_blur: Option<MotionBlur>,
    pub fps: Option<f64>,
    pub system_fonts: bool,
    pub cancel: Cancel,
    pub delay_timeout: Duration,
    pub extensions: Extensions,
    pub renderer: Renderer,
    pub studio: Option<(String, EditDocument)>,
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
            studio: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FramesSummary {
    pub frames: u32,
    pub dir: PathBuf,
    pub elapsed: Duration,
}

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
        studio: job.studio.clone(),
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
        studio: job.studio.clone(),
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
        studio: job.studio.clone(),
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

pub fn compositions(entry: &Path) -> Result<Vec<CompositionMeta>, Error> {
    compositions_with(entry, &Extensions::default())
}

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
    studio: Option<(String, EditDocument)>,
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

pub(crate) const LEFT_OUT: [&str; 6] =
    ["Component", "ComponentProps", "NativeProps", "GpuView", "Navigation header", "unsupported style effects"];

pub(crate) fn left_out(views: impl Fn(&str) -> usize) -> Vec<(String, u64)> {
    LEFT_OUT
        .iter()
        .filter_map(|kind| {
            let count = views(kind);
            (count > 0).then(|| ((*kind).to_owned(), count as u64))
        })
        .collect()
}

const MAX_SCROLL_ROUNDS: usize = 4;

fn report_shaders(
    driver: &mut Driver<SkiaTextEngine>,
    scene: &mut Scene,
    gpu: Option<&nsh_render::Gpu>,
    checked: &mut bool,
) -> Result<(), Error> {
    for (id, revision) in scene.take_new_shaders() {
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

fn report_scrolls<M: nsh_core::TextEngine + 'static>(
    driver: &mut Driver<M>,
    scene: &mut Scene,
    time: f64,
) -> Result<(), Error> {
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
    Encoders(Vec<EncoderCancel>),
    Decoders(DecoderKill),
    Stepped { frame: u32, total: u32 },
    Wrote { duplicate: bool },
    Hash { index: u32, digest: [u8; 32] },
}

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

enum Task {
    Paint { sink: Arc<Sink>, index: u32, key: [u8; 32], list: DisplayList, on_gpu: bool },
    Blend { sink: Arc<Sink>, index: u32, key: [u8; 32], parts: Vec<(DisplayList, u32)>, total: u32, on_gpu: bool },
    Duplicate { sink: Arc<Sink>, index: u32 },
}

struct FrameJob {
    index: u32,
    kind: FrameKind,
    _in_flight: Option<InFlightGuard>,
}

enum FrameKind {
    Paint(Frame),
    Duplicate,
}

#[derive(Clone)]
enum Sink {
    Pump(SyncSender<FrameJob>),
    Sequence { sequence: ImageSequence, flatten: bool },
    Still { path: PathBuf, format: ImageFormat, crop: Option<Crop> },
}

impl Sink {
    fn store(
        &self,
        index: u32,
        frame: Frame,
        events: &Sender<Event>,
        in_flight: Option<InFlightGuard>,
    ) -> Result<(), Error> {
        match self {
            Self::Pump(sender) => sender
                .send(FrameJob { index, kind: FrameKind::Paint(frame), _in_flight: in_flight })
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

    fn duplicate(&self, index: u32, in_flight: Option<InFlightGuard>) -> Result<(), Error> {
        let Self::Pump(sender) = self else {
            unreachable!("a still sink cannot receive a held frame");
        };
        sender
            .send(FrameJob { index, kind: FrameKind::Duplicate, _in_flight: in_flight })
            .map_err(|_| Error::Media(nsh_media::MediaError::Writer(PUMP_STOPPED.into())))
    }
}

fn check_job(job: &RenderJob) -> Result<(), Error> {
    nsh_media::check_backend(job.backend, job.codec).map_err(Error::Media)?;
    // why: ffmpeg has no software encoder for HEVC with alpha, so this is refused before the engine starts.
    if job.codec == Codec::HevcAlpha && job.hardware == Hardware::Software {
        return Err(Error::invalid("HEVC with alpha needs VideoToolbox; use --hardware auto"));
    }
    // why: AVAssetWriter writes HEVC with alpha to .mov only.
    if job.codec == Codec::HevcAlpha
        && job.backend == Backend::Native
        && matches!(nsh_media::Container::from_path(&job.output), Ok(nsh_media::Container::Mp4))
    {
        return Err(Error::invalid(
            "the native encoder writes HEVC with alpha to .mov only; use .mov or --encoder ffmpeg",
        ));
    }
    // why: VideoToolbox exists only on macOS; the native backend would otherwise read it as auto on Windows and Linux.
    if job.backend == Backend::Native && job.hardware == Hardware::VideoToolbox && !cfg!(target_os = "macos") {
        return Err(Error::invalid("--hardware videotoolbox is only available on macOS"));
    }
    // why: AVFoundation ignores the hardware choice; the Windows and Linux native encoders honour software and auto.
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
        .name("supermotion-engine".into())
        .stack_size(ENGINE_STACK_BYTES)
        .spawn(move || run(config, events))
        .map_err(|error| Error::io("spawning the render thread", error))?;

    let mut state = Progress::default();
    let mut hashes: BTreeMap<u32, [u8; 32]> = BTreeMap::new();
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
    let concurrency = config.concurrency.unwrap_or_else(|| default_concurrency(config.renderer));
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
    let use_studio_tracks = config.frames.is_some() && !matches!(&config.mode, Mode::Video { cache: Some(_), .. });
    let bundle = Arc::new(compile_with(
        &config.entry,
        &CompileOptions {
            extensions: config.extensions.clone(),
            fps: config.fps,
            studio: use_studio_tracks,
            ..CompileOptions::default()
        },
    )?);
    profiler.add_bundle(bundle_started.elapsed());
    let muted = matches!(&config.mode, Mode::Video { encoding, .. } if encoding.muted);
    let silent = matches!(config.mode, Mode::Video { codec: Codec::Gif | Codec::WebpAnim | Codec::Apng, .. });
    let answers = KitAnswers::default();
    let shared_fonts = SharedFonts::lazy(config.system_fonts);
    let needs_audio_pass = video && !muted && bundle_may_emit_audio(&bundle);
    let overlap_audio = needs_audio_pass
        && !silent
        && !null_encoder
        && matches!(
            &config.mode,
            Mode::Video { backend, .. } if *backend == Backend::Ffmpeg || (*backend == Backend::Auto && ffmpeg_installed())
        );
    let mut pending_audio = if overlap_audio {
        Some(spawn_audio_pass(
            bundle.clone(),
            OwnedAudioPass {
                answers: answers.clone(),
                fonts: shared_fonts.clone(),
                props: config.props.clone(),
                composition: config.composition.clone(),
                scale: config.scale,
                delay_timeout: config.delay_timeout,
            },
            config.cancel.clone(),
            profiler.clone(),
        )?)
    } else {
        None
    };
    let (audio, audio_meta) = if needs_audio_pass && pending_audio.is_none() {
        let audio_started = Instant::now();
        let (clips, meta) = collect_audio_with_fonts(
            &bundle,
            AudioPass {
                answers: answers.clone(),
                props: config.props.as_ref(),
                composition: config.composition.as_deref(),
                system_fonts: config.system_fonts,
                scale: config.scale,
                delay_timeout: config.delay_timeout,
            },
            Some(shared_fonts.clone()),
            &config.cancel,
        )?;
        profiler.add_audio_prepass(audio_started.elapsed());
        (clips, Some(meta))
    } else {
        (Vec::new(), None)
    };

    let gpu = nsh_render::Gpu::lazy();
    let images = ImageStore::default();
    let decoders_killer = DecoderKill::default();
    let _ = events.send(Event::Decoders(decoders_killer.clone()));
    let cancel = config.cancel.clone();
    let step_start_started = Instant::now();
    let mut stepper = Stepper::start_sharing(
        &bundle,
        StepSetup {
            scale: config.scale,
            props: config.props.as_ref(),
            composition: config.composition.as_deref(),
            motion_blur: config.motion_blur,
            system_fonts: config.system_fonts,
            decoders: decoders_killer.clone(),
            gpu: Some(gpu.clone()),
            gpu_views: true,
            warnings: true,
            delay_timeout: config.delay_timeout,
            images: images.clone(),
        },
        answers,
        Some(shared_fonts.get().clone()),
        false,
        config.frames,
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
    let studio = match &config.studio {
        Some((id, document)) if id == &meta.id => {
            let root = studio_edits::project_root(&config.entry);
            studio_edits::check_images(document, &root)
                .map_err(|message| Error::invalid(format!("the studio document of {id}: {message}")))?;
            let images = ImageCache::new(root);
            Some((document, SkiaTextEngine::with_fonts(fonts.clone()).warnings(false), images))
        }
        Some((id, _)) => {
            return Err(Error::invalid(format!(
                "the studio document belongs to composition {id:?}, but {} is rendered",
                meta.id
            )));
        }
        None => None,
    };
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
    // why: ffmpeg keeps VP9 alpha as yuva420p; a codec without alpha is flattened over black.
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
    let layout = match &config.mode {
        Mode::Video { codec, hardware, .. } if planar_wanted => yuv_layout(*codec, *hardware),
        _ => FrameLayout::Rgba,
    };
    let cores = thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let window = segment_window(config.segments, counts.len(), concurrency, cores);
    let seg_threads = segment_threads(window, cores);
    let failures: FailureSlot = Arc::default();
    let mut partial: Option<PartialVideo> = None;
    let mut segment_dir: Option<PartialVideo> = None;
    let mut join: Option<JoinPlan> = None;
    let mut pending_seg_audio: Option<PendingSegmentAudio> = None;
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
                    // why: ffmpeg resolves a concat list's relative paths against the list's directory, so cache paths are canonical.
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
                    let mut studio_json = Vec::new();
                    match &config.studio {
                        Some((_, document)) => write_canonical_json(&document.to_value(), &mut studio_json),
                        None => studio_json.extend_from_slice(b"null"),
                    }
                    let key_params = SegmentKeyParams {
                        bundle_bytes: &bundle_bytes,
                        props_json: &props_json,
                        studio_json: &studio_json,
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
                segment_threads: seg_threads,
            };
            for ((file, &count), &cached) in files.iter().zip(&counts).zip(&cached_lanes) {
                if !cached {
                    settings.encoder(file, count, segmented).validate().map_err(Error::Media)?;
                }
            }
            let range_start_s = f64::from(range.start) / meta.fps;
            let range_duration_s = f64::from(range.count()) / meta.fps;
            let mut deferred_audio = pending_audio.take().map(|pending| {
                Box::new(DeferredAudio {
                    pending,
                    expected_meta: meta.clone(),
                    assets: assets.clone(),
                    decoders: decoders_killer.clone(),
                    range_start_s,
                    range_duration_s,
                })
            });
            let inputs = if silent || deferred_audio.is_some() {
                Vec::new()
            } else {
                audio_inputs(&audio, &assets, stepper.videos(), range_start_s, range_duration_s)?
            };
            if let Some(directory) = directory {
                let mut joined = settings.encoder(&temp, range.count(), true);
                joined.faststart = true;
                joined.threads = None;
                joined.validate().map_err(Error::Media)?;
                let container = Container::from_path(output).map_err(Error::Media)?;
                let audio_path = directory.join(format!("audio.{}", container.temp_audio_extension()));
                if let Some(deferred) = deferred_audio.take() {
                    pending_seg_audio = Some(spawn_segment_audio_from_deferred(
                        deferred,
                        audio_path,
                        container,
                        encoding.audio_bitrate,
                        meta.loudness,
                        config.cancel.clone(),
                    )?);
                } else if !inputs.is_empty() {
                    pending_seg_audio = Some(spawn_segment_audio(
                        inputs.clone(),
                        audio_path,
                        container,
                        range_duration_s,
                        encoding.audio_bitrate,
                        meta.loudness,
                        config.cancel.clone(),
                    )?);
                }
                joined.audio = inputs.clone();
                joined.loudness = meta.loudness;
                join = Some(JoinPlan { config: joined, files: files.clone(), list: directory.join("segments.txt") });
            }
            LaneTarget::Video { settings, files, inputs, segmented, deferred_audio }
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
            #[cfg(target_os = "macos")]
            apple_pool: Arc::new(OnceLock::new()),
        };
        let mut lanes = Lanes::start(concurrency, window, first, counts, target, shared)?;

        let mut last_painted: Option<([u8; 32], u32)> = None;
        let stepped = (|| -> Result<(), Error> {
            for frame in stepper.start_frame()..=last_step_frame {
                if config.cancel.is_cancelled() {
                    return Err(Error::Cancelled);
                }
                if failures.failed.load(Ordering::Acquire)
                    || pending_seg_audio.as_ref().is_some_and(PendingSegmentAudio::has_failed)
                {
                    return Err(Error::engine(PAINTERS_STOPPED));
                }
                let in_range = frame >= range.start && frame % every == 0;
                let lane = in_range.then(|| lanes.lane_of(frame));
                let should_paint = lane.is_some_and(|lane| !cached_lanes[lane]);
                let step_started = Instant::now();
                let stepped = stepper.step(frame, should_paint)?;
                profiler.add_step(step_started.elapsed());
                let (Some(lane), Some(Stepped { mut key, mut parts, total })) = (lane, stepped) else {
                    continue;
                };
                if let Some((document, engine, images)) = &studio {
                    let overlay = studio_edits::overlay(
                        document,
                        frame,
                        meta.width as f32,
                        meta.height as f32,
                        config.scale,
                        engine,
                        images,
                        &[],
                    )
                    .map_err(Error::invalid)?;
                    if !overlay.is_empty() {
                        for (list, _) in parts.iter_mut() {
                            *list = studio_edits::composite(list, &overlay);
                        }
                        key = parts_key(parts.iter().map(|(list, _)| list.hash()), total);
                    }
                }
                let on_gpu = should_use_gpu(config.renderer, &parts, total)?;
                let opening = !lanes.is_open(lane);
                if opening {
                    lanes.open(lane, &failures, &config.cancel)?;
                }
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
                        Task::Paint { sink, index: frame, key, list, on_gpu }
                    } else {
                        Task::Blend { sink, index: frame, key, parts, total, on_gpu }
                    }
                };
                // why: a lane may report its frame written at once, so the total is announced before the frame is dispatched.
                let _ = events.send(Event::Stepped { frame, total: total_to_paint });
                lanes.dispatch(lane, task, &failures, &config.cancel)?;
            }
            Ok(())
        })();
        if stepped.is_err() || failures.failed.load(Ordering::Acquire) {
            lanes.abort_audio();
            if let Some(audio_job) = pending_seg_audio.as_ref() {
                audio_job.abort();
            }
        }
        lanes.finish(&failures);

        let worker_failure = failures.first.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
        let failure = match stepped.err() {
            Some(Error::Cancelled) => Some(Error::Cancelled),
            Some(Error::Engine(message)) if message == PAINTERS_STOPPED => {
                if let Some(error) = worker_failure {
                    Some(error)
                } else if pending_seg_audio.as_ref().is_some_and(PendingSegmentAudio::has_failed) {
                    pending_seg_audio.take().and_then(|audio_job| audio_job.finish().err())
                } else {
                    Some(Error::Engine(message))
                }
            }
            Some(error) => Some(error),
            None => worker_failure,
        };
        if let Some(error) = failure {
            return Err(if config.cancel.is_cancelled() { Error::Cancelled } else { error });
        }
    }

    let pre_encoded_audio = match pending_seg_audio.take() {
        Some(audio_job) => audio_job.finish()?,
        None => None,
    };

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
            join_segments_with_audio(&plan.config, &plan.files, &plan.list, pre_encoded_audio.as_deref())
                .map_err(Error::Media)?;
            profiler.add_encode(encode_started.elapsed());
        }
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

fn configure(painter: &mut Painter, assets: &AssetResolver) {
    painter.set_asset_root(Some(assets.root().to_path_buf()));
    painter.set_asset_files(assets.files());
}

#[cfg(test)]
static INJECTED_PAINT_FAILURE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);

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

struct InFlightGuard {
    queue: Arc<SegmentQueue>,
    lane: usize,
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.queue.release(self.lane);
    }
}

struct SegmentQueue {
    state: Mutex<SegmentQueueState>,
    not_empty: Condvar,
    not_full: Condvar,
}

struct SegmentQueueState {
    lanes: Vec<VecDeque<Task>>,
    in_flight: Vec<usize>,
    max_in_flight: usize,
    total_queued: usize,
    max_queued: usize,
    cursor: usize,
    closed: bool,
}

impl SegmentQueue {
    fn new(lane_count: usize, max_in_flight: usize, max_queued: usize) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(SegmentQueueState {
                lanes: (0..lane_count).map(|_| VecDeque::new()).collect(),
                in_flight: vec![0; lane_count],
                max_in_flight: max_in_flight.max(1),
                total_queued: 0,
                max_queued: max_queued.max(max_in_flight.max(1)),
                cursor: 0,
                closed: false,
            }),
            not_empty: Condvar::new(),
            not_full: Condvar::new(),
        })
    }

    fn push(&self, lane: usize, task: Task, failures: &FailureSlot, cancel: &Cancel) -> Result<(), Error> {
        let tight = task_has_eager_pixels(&task);
        let mut state = self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let limit = if tight { state.max_in_flight } else { state.max_queued };
        while !state.closed && state.total_queued >= limit {
            if cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            if failures.failed.load(Ordering::Acquire) {
                return Err(Error::engine(PAINTERS_STOPPED));
            }
            let (guard, _) =
                self.not_full.wait_timeout(state, CANCEL_POLL).unwrap_or_else(|poisoned| poisoned.into_inner());
            state = guard;
        }
        if state.closed {
            return Err(Error::engine(PAINTERS_STOPPED));
        }
        state.lanes[lane].push_back(task);
        state.total_queued += 1;
        self.not_empty.notify_one();
        Ok(())
    }

    fn pop(self: &Arc<Self>) -> Option<(Task, InFlightGuard)> {
        let mut state = self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        loop {
            let count = state.lanes.len();
            if count > 0 {
                let mut best: Option<(usize, usize, usize)> = None;
                let start = state.cursor;
                for offset in 0..count {
                    let lane = (start + offset) % count;
                    let queued = state.lanes[lane].len();
                    let flying = state.in_flight[lane];
                    if queued == 0 || flying >= state.max_in_flight {
                        continue;
                    }
                    let better = match best {
                        None => true,
                        Some((_, best_flying, best_queued)) => {
                            flying < best_flying || (flying == best_flying && queued > best_queued)
                        }
                    };
                    if better {
                        best = Some((lane, flying, queued));
                    }
                }
                if let Some((lane, _, _)) = best {
                    let task = state.lanes[lane].pop_front().expect("checked non-empty");
                    state.total_queued -= 1;
                    state.in_flight[lane] += 1;
                    state.cursor = (lane + 1) % count;
                    self.not_full.notify_one();
                    return Some((task, InFlightGuard { queue: Arc::clone(self), lane }));
                }
            }
            if state.closed && state.total_queued == 0 {
                return None;
            }
            state = self.not_empty.wait(state).unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    fn release(&self, lane: usize) {
        let mut state = self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        state.in_flight[lane] = state.in_flight[lane].saturating_sub(1);
        self.not_empty.notify_one();
    }

    fn close(&self) {
        let mut state = self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        state.closed = true;
        self.not_empty.notify_all();
        self.not_full.notify_all();
    }
}

fn task_has_eager_pixels(task: &Task) -> bool {
    let check_list = |list: &DisplayList| {
        let mut eager = false;
        list.visit(&mut |item| {
            if let DisplayItem::Image(image) = item
                && image.key.starts_with("supermotion-video:")
            {
                eager = true;
            }
        });
        eager
    };
    match task {
        Task::Paint { list, .. } => check_list(list),
        Task::Blend { parts, .. } => parts.iter().any(|(list, _)| check_list(list)),
        Task::Duplicate { .. } => false,
    }
}

#[derive(Clone)]
enum WorkPool {
    Channel(Arc<Mutex<Receiver<Task>>>),
    Segmented(Arc<SegmentQueue>),
}

impl WorkPool {
    fn next(&self) -> Option<(Task, Option<InFlightGuard>)> {
        match self {
            Self::Channel(rx) => {
                let receiver = rx.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                receiver.recv().ok().map(|task| (task, None))
            }
            Self::Segmented(queue) => queue.pop().map(|(task, guard)| (task, Some(guard))),
        }
    }
}

enum WorkSender {
    Channel(SyncSender<Task>),
    Segmented(Arc<SegmentQueue>),
}

fn paint(work: WorkPool, shared: LaneShared) -> Result<(), Error> {
    let output = FrameOutput {
        layout: shared.layout,
        pool: shared.pool.clone(),
        cache: shared.cache.clone(),
        profiler: Some(shared.profiler.clone()),
        opaque: shared.opaque,
        #[cfg(target_os = "macos")]
        apple_pool: shared.apple_pool.clone(),
    };
    let mut painters = LanePainters::default();
    let mut blur = BlurBuffers::default();
    let mut scratch = Vec::new();
    while let Some((task, in_flight)) = work.next() {
        if shared.cancel.is_cancelled() || shared.failures.failed.load(Ordering::Acquire) {
            continue;
        }
        let outcome = match task {
            Task::Paint { sink, index, key, list, on_gpu } => {
                injected_failure(index)?;
                let painter = painters.get(on_gpu, &shared.assets, &shared.fonts, &shared.gpu, &shared.images)?;
                cached_frame(&output, key, || paint_list(painter, &list, &output, &mut scratch))
                    .and_then(|frame| sink.store(index, frame, &shared.events, in_flight))
            }
            Task::Blend { sink, index, key, parts, total, on_gpu } => {
                let painter = painters.get(on_gpu, &shared.assets, &shared.fonts, &shared.gpu, &shared.images)?;
                cached_frame(&output, key, || blend(painter, &mut blur, &parts, total, &output))
                    .and_then(|frame| sink.store(index, frame, &shared.events, in_flight))
            }
            Task::Duplicate { sink, index } => sink.duplicate(index, in_flight),
        };
        if let Err(error) = outcome {
            return if writer_stopped(&error, PUMP_STOPPED) { Ok(()) } else { Err(error) };
        }
    }
    Ok(())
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
    seen: FxHashSet<[u8; 32]>,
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
        Self { frames: VecDeque::new(), seen: FxHashSet::default(), bytes: 0, max_frames, max_bytes }
    }

    fn remember(&mut self, key: [u8; 32], frame: Frame) {
        if !self.seen.insert(key) {
            self.insert(key, frame);
        }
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
    lock_cache(cache).remember(key, frame.clone());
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
    crate::three::prepare_list(list, painter.gpu_context())?;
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
        layout => {
            let mut buffer = output.pool.take(size.pixel_count() * 3 / 2);
            if painter.paint_yuv(list, layout == FrameLayout::Yuv420p, &mut buffer)? {
                return Ok(Frame::pooled(size, layout, buffer, &output.pool)?);
            }
            scratch.resize(size.rgba_len(), 0);
            painter.paint_premultiplied(list, scratch)?;
            let convert =
                if layout == FrameLayout::Nv12 { nv12_from_premultiplied } else { yuv420p_from_premultiplied };
            convert(scratch.as_slice(), width as usize, height as usize, &mut buffer)?;
            Ok(Frame::pooled(size, layout, buffer, &output.pool)?)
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
    segment_threads: Option<u32>,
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
        config.faststart = !segment;
        config.threads = if segment { self.segment_threads } else { None };
        config
    }
}

struct JoinPlan {
    config: EncoderConfig,
    files: Vec<PathBuf>,
    list: PathBuf,
}

struct DeferredAudio {
    pending: PendingAudio,
    expected_meta: CompositionMeta,
    assets: AssetResolver,
    decoders: DecoderKill,
    range_start_s: f64,
    range_duration_s: f64,
}

enum LaneTarget {
    Video {
        settings: VideoSettings,
        files: Vec<PathBuf>,
        inputs: Vec<AudioInput>,
        segmented: bool,
        deferred_audio: Option<Box<DeferredAudio>>,
    },
    Null,
    Frames {
        sink: Sink,
    },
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
    queue: Option<WorkSender>,
    painters: Vec<thread::JoinHandle<()>>,
    audio_abort: Option<Arc<AtomicBool>>,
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
        let segmented = first.len() > 1;
        let (queue, work) = if segmented {
            let max_in_flight = (threads * 2).max(4);
            let window_frames: usize = total.iter().take(window).map(|&n| n as usize).sum();
            let max_queued = window_frames.clamp(max_in_flight * 2, 1024);
            let seg_queue = SegmentQueue::new(first.len(), max_in_flight, max_queued);
            (WorkSender::Segmented(seg_queue.clone()), WorkPool::Segmented(seg_queue))
        } else {
            let (tx, rx) = mpsc::sync_channel::<Task>(threads * 2);
            (WorkSender::Channel(tx), WorkPool::Channel(Arc::new(Mutex::new(rx))))
        };
        let mut painters = Vec::with_capacity(threads);
        for index in 0..threads {
            let work = work.clone();
            let shared = shared.clone();
            let handle = thread::Builder::new()
                .name(format!("supermotion-paint-{index}"))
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
            audio_abort: None,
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
            LaneTarget::Video { settings, files, inputs, segmented, deferred_audio } => {
                let segmented = *segmented;
                let mut encoder = settings.encoder(&files[lane], total, segmented);
                let deferred = if !segmented { deferred_audio.take() } else { None };
                let (job_sender, jobs) = mpsc::sync_channel::<FrameJob>(self.painters.len() * 2);
                let done = LaneDone { lane, sender: self.done_sender.clone() };
                let events = self.shared.events.clone();
                let cancel = self.shared.cancel.clone();
                let failures = self.shared.failures.clone();
                let profiler = self.shared.profiler.clone();
                let (hashes, flatten) = (self.shared.hashes, self.shared.flatten);
                let pump = if let Some(deferred) = deferred {
                    self.audio_abort = Some(deferred.pending.abort.clone());
                    #[cfg(target_os = "macos")]
                    let apple_pool = self.shared.apple_pool.clone();
                    #[cfg(target_os = "macos")]
                    let layout = self.shared.layout;
                    thread::Builder::new()
                        .name(format!("supermotion-pump-{lane}"))
                        .spawn(move || {
                            let _done = done;
                            let run = || -> Result<(), Error> {
                                let (clips, audio_meta) = deferred.pending.finish()?;
                                if audio_meta != deferred.expected_meta {
                                    return Err(Error::Metadata(format!(
                                        "composition `{}` resolved differently in the audio pre-pass and the frames",
                                        audio_meta.id
                                    )));
                                }
                                let mut videos = VideoFrames::new(deferred.assets.clone(), deferred.decoders);
                                encoder.audio = audio_inputs(
                                    &clips,
                                    &deferred.assets,
                                    &mut videos,
                                    deferred.range_start_s,
                                    deferred.range_duration_s,
                                )?;
                                encoder.validate().map_err(Error::Media)?;
                                let spawned = Encoder::spawn(encoder)?;
                                #[cfg(target_os = "macos")]
                                if !segmented
                                    && !flatten
                                    && layout == FrameLayout::Rgba
                                    && let Some(pool) = spawned.zero_copy_pool()
                                {
                                    let _ = apple_pool.set(pool);
                                }
                                let _ = events.send(Event::Encoders(vec![spawned.cancel_handle()]));
                                let writer = OrderedWriter::new(spawned, 8)?;
                                pump_frames(writer, jobs, hashes, first, total, events, cancel, flatten, profiler)
                            };
                            if let Err(error) = run() {
                                record_failure(&failures, error);
                            }
                        })
                        .map_err(|error| Error::io("spawning the frame pump thread", error))?
                } else {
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
                    let writer = OrderedWriter::new(spawned, 8)?;
                    thread::Builder::new()
                        .name(format!("supermotion-pump-{lane}"))
                        .spawn(move || {
                            let _done = done;
                            if let Err(error) =
                                pump_frames(writer, jobs, hashes, first, total, events, cancel, flatten, profiler)
                            {
                                record_failure(&failures, error);
                            }
                        })
                        .map_err(|error| Error::io("spawning the frame pump thread", error))?
                };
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
                    .name(format!("supermotion-null-{lane}"))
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

    fn dispatch(&self, lane: usize, task: Task, failures: &FailureSlot, cancel: &Cancel) -> Result<(), Error> {
        match self.queue.as_ref().ok_or_else(|| Error::engine(PAINTERS_STOPPED))? {
            WorkSender::Channel(queue) => queue.send(task).map_err(|_| Error::engine(PAINTERS_STOPPED)),
            WorkSender::Segmented(queue) => queue.push(lane, task, failures, cancel),
        }
    }

    fn abort_audio(&self) {
        if let Some(abort) = &self.audio_abort {
            abort.store(true, Ordering::Release);
        }
    }

    fn finish(&mut self, failures: &FailureSlot) {
        if let Some(WorkSender::Segmented(queue)) = self.queue.take() {
            queue.close();
        }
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

fn segment_window(segments: Segments, lane_count: usize, concurrency: usize, cores: usize) -> usize {
    let cap = (cores / 4).clamp(2, 4);
    match segments {
        Segments::Off => 1,
        Segments::Count(count) => (count as usize).min(lane_count).min(cap).max(1),
        Segments::Auto => lane_count.min(concurrency).min(cap).max(1),
    }
}

fn segment_threads(window: usize, cores: usize) -> Option<u32> {
    if window <= 1 {
        return None;
    }
    Some(((cores * 3 / 2) / window).clamp(2, cores.max(2)) as u32)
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

fn yuv_layout(codec: Codec, hardware: Hardware) -> FrameLayout {
    match nsh_media::resolve_hardware(codec, hardware) {
        Ok(Hardware::Software) => FrameLayout::Yuv420p,
        _ => FrameLayout::Nv12,
    }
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

#[derive(Default)]
struct BlurBuffers {
    sums: Vec<u32>,
    scratch: Vec<u8>,
}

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
    for (list, _) in parts {
        crate::three::prepare_list(list, painter.gpu_context())?;
    }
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
    if painter.is_gpu() && output.layout.is_4_2_0() {
        let mut buffer = output.pool.take(size.pixel_count() * 3 / 2);
        if painter.paint_blended_yuv(parts, total, output.layout == FrameLayout::Yuv420p, &mut buffer)? {
            return Ok(Frame::pooled(size, output.layout, buffer, &output.pool)?);
        }
        output.pool.give(buffer);
    }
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
        layout => {
            let mut buffer = output.pool.take(size.pixel_count() * 3 / 2);
            let convert = if layout == FrameLayout::Nv12 { nv12_from_straight } else { yuv420p_from_straight };
            convert(straight.data(), width as usize, height as usize, &mut buffer)?;
            Ok(Frame::pooled(size, layout, buffer, &output.pool)?)
        }
    }
}

struct SubFrames {
    parts: Vec<(DisplayList, [u8; 32], u32)>,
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

    fn finish(self, samples: u32) -> ([u8; 32], Vec<(DisplayList, u32)>) {
        let key = if samples == 1 { self.parts[0].1 } else { *self.hasher.finalize().as_bytes() };
        (key, self.parts.into_iter().map(|(list, _, weight)| (list, weight)).collect())
    }
}

fn parts_key(hashes: impl Iterator<Item = [u8; 32]>, samples: u32) -> [u8; 32] {
    let mut hashes = hashes;
    let Some(first) = hashes.next() else { return [0; 32] };
    if samples == 1 {
        return first;
    }
    let mut hasher = blake3::Hasher::new();
    hasher.update(&first);
    for hash in hashes {
        hasher.update(&hash);
    }
    *hasher.finalize().as_bytes()
}

pub(crate) struct Stepped {
    pub(crate) key: [u8; 32],
    pub(crate) parts: Vec<(DisplayList, u32)>,
    pub(crate) total: u32,
}

pub(crate) struct StepSetup<'a> {
    pub(crate) scale: f32,
    pub(crate) props: Option<&'a Value>,
    pub(crate) composition: Option<&'a str>,
    pub(crate) motion_blur: Option<MotionBlur>,
    pub(crate) system_fonts: bool,
    pub(crate) decoders: DecoderKill,
    pub(crate) gpu: Option<Arc<nsh_render::Gpu>>,
    pub(crate) gpu_views: bool,
    pub(crate) warnings: bool,
    pub(crate) delay_timeout: Duration,
    pub(crate) images: ImageStore,
}

pub(crate) struct Stepper {
    driver: Driver<SkiaTextEngine>,
    scene: Scene,
    fonts: Arc<FontRegistry>,
    assets: AssetResolver,
    gpu: Option<Arc<nsh_render::Gpu>>,
    gpu_checked: bool,
    preloader: Painter,
    videos: VideoFrames,
    three: Arc<crate::three::ThreeScenes>,
    sksl: Arc<crate::sksl::SkslShaders>,
    lottie: Arc<crate::lottie::LottieSlots>,
    webgpu: crate::webgpu_views::WebGpuCanvases,
    gpu_views: Option<GpuFrames>,
    seen_images: FxHashSet<Arc<str>>,
    ready: Arc<AtomicBool>,
    meta: CompositionMeta,
    offsets: Vec<f64>,
    samples: u32,
    start_frame: u32,
}

impl Stepper {
    pub(crate) fn start(
        bundle: &Bundle,
        setup: StepSetup<'_>,
        cancel: impl Fn() -> bool + Send + 'static,
    ) -> Result<Self, Error> {
        Self::start_sharing(bundle, setup, KitAnswers::default(), None, false, None, cancel)
    }

    fn start_sharing(
        bundle: &Bundle,
        setup: StepSetup<'_>,
        answers: KitAnswers,
        shared_fonts: Option<Arc<FontRegistry>>,
        audio_pass: bool,
        frames: Option<FrameSpan>,
        cancel: impl Fn() -> bool + Send + 'static,
    ) -> Result<Self, Error> {
        let assets = AssetResolver::new(bundle.asset_root(), bundle.extensions.ui_sets())?;
        let viewport = Size::new(Points(1920.0), Points(1080.0));
        let fonts = shared_fonts.unwrap_or_else(|| Arc::new(FontRegistry::new(setup.system_fonts)));
        let mut driver = Driver::start_with(
            bundle,
            viewport,
            setup.scale,
            SkiaTextEngine::with_fonts(fonts.clone()).warnings(setup.warnings),
            DriverOptions { track_animations: false, delay_timeout: setup.delay_timeout },
        )?;
        driver.set_fonts(fonts.clone());
        driver.share_kit_answers(answers);
        driver.set_cancel_check(cancel);
        if audio_pass {
            driver.set_audio_pass(true)?;
        }
        if let Some(props) = setup.props {
            driver.set_props(props.clone())?;
        }
        let meta = driver.select(setup.composition)?;
        let start_frame = if !audio_pass && bundle.studio && bundle_can_direct_seek(bundle) {
            resolve_range(frames, &meta)?.start
        } else {
            0
        };
        let blur = (!audio_pass).then(|| setup.motion_blur.or(meta.motion_blur)).flatten();
        let samples = blur.map_or(1, |blur| blur.samples);
        let shutter = blur.map_or(0.0, |blur| blur.shutter_angle / 360.0);
        let offsets = (0..samples).map(|index| f64::from(index) / f64::from(samples) * shutter).collect();
        // why: nsh-engine hands images over as bytes in the mount batch and they decode synchronously, so nothing is awaited.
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
        let sksl = driver.sksl_shaders();
        let lottie = driver.lottie_slots();
        let mut stepper = Self {
            driver,
            scene,
            fonts,
            assets,
            gpu: setup.gpu,
            gpu_checked: false,
            preloader,
            videos,
            three,
            sksl,
            lottie,
            webgpu: crate::webgpu_views::WebGpuCanvases::default(),
            gpu_views: setup.gpu_views.then(GpuFrames::default),
            seen_images: FxHashSet::default(),
            ready,
            meta,
            offsets,
            samples,
            start_frame,
        };
        if start_frame > 0 {
            // why: nsh-core's Animator anchors timing animations on their first tick, so Composition's clock must anchor at t = 0 before jumping.
            for batch in stepper.driver.take_pending() {
                stepper.scene.apply(&batch);
            }
            let finished = stepper.scene.tick(0.0);
            stepper.driver.report_finished(finished)?;
            let mut cursor = 0u32;
            while let Some(boundary) =
                next_overlapping_sequence_start(&stepper.driver.studio().tracks, cursor, start_frame)
            {
                stepper.driver.seek_to(boundary);
                stepper.step(boundary, false)?;
                cursor = boundary;
            }
            stepper.driver.seek_to(start_frame);
        }
        Ok(stepper)
    }

    pub(crate) fn start_frame(&self) -> u32 {
        self.start_frame
    }

    pub(crate) fn meta(&self) -> &CompositionMeta {
        &self.meta
    }

    pub(crate) fn audio_clips(&self) -> Vec<crate::AudioClip> {
        self.driver.audio_clips()
    }

    pub(crate) fn studio(&self) -> crate::driver::StudioInfo {
        self.driver.studio()
    }

    pub(crate) fn fonts(&self) -> Arc<FontRegistry> {
        self.fonts.clone()
    }

    pub(crate) fn assets(&self) -> AssetResolver {
        self.assets.clone()
    }

    pub(crate) fn videos(&mut self) -> &mut VideoFrames {
        &mut self.videos
    }

    pub(crate) fn views_left_out(&self, kind: &str) -> usize {
        self.scene.stats().views_left_out(kind)
    }

    pub(crate) fn step(&mut self, frame: u32, paint: bool) -> Result<Option<Stepped>, Error> {
        let mut subframes = SubFrames::new();
        let offsets = if paint { &self.offsets[..] } else { &self.offsets[..1] };
        for &offset in offsets {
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
            self.sksl.resolve(&mut list, &mut self.videos, &self.fonts)?;
            self.lottie.resolve(&mut list, output.time * self.meta.fps)?;
            self.three.resolve(&mut list)?;
            self.webgpu.resolve(&mut list)?;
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
        self.videos.end_pass();
        if !paint {
            return Ok(None);
        }
        let (key, parts) = subframes.finish(self.samples);
        Ok(Some(Stepped { key, parts, total: self.samples }))
    }
}

pub(crate) struct FramePainter {
    painters: LanePainters,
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
            painters: LanePainters::default(),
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
        let on_gpu = should_use_gpu(self.renderer, &stepped.parts, stepped.total)?;
        let painter = self.painters.get(on_gpu, &self.assets, &self.fonts, &self.gpu, &self.images)?;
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
                        image.key.starts_with(nsh_render::GPU_VIEW_FRAME)
                            || image.key.starts_with(crate::three::RESOLVED)
                            || image.key.starts_with(crate::sksl::RESOLVED)
                            || image.key.starts_with(crate::lottie::RESOLVED)
                            || image.key.starts_with(crate::webgpu_views::RESOLVED)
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

#[derive(Default)]
struct LanePainters {
    cpu: Option<Painter>,
    gpu: Option<Painter>,
}

impl LanePainters {
    fn get(
        &mut self,
        on_gpu: bool,
        assets: &AssetResolver,
        fonts: &Arc<FontRegistry>,
        gpu: &Arc<nsh_render::Gpu>,
        images: &ImageStore,
    ) -> Result<&mut Painter, Error> {
        let slot = if on_gpu { &mut self.gpu } else { &mut self.cpu };
        if slot.is_none() {
            *slot = Some(lane_painter(on_gpu, assets, fonts.clone(), gpu.clone(), images)?);
        }
        Ok(slot.as_mut().expect("a painter"))
    }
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
    painter.set_texture_source(Arc::new(KitTextures));
    painter.set_skia_image_source(Arc::new(CompositeSkiaImages));
    Ok(painter)
}

struct CompositeSkiaImages;

impl nsh_render::SkiaImageSource for CompositeSkiaImages {
    fn image(
        &self,
        pixels: &Arc<nsh_scene::display::Pixels>,
        ctx: &mut nsh_render::SkiaImageContext<'_>,
    ) -> Option<Result<nsh_render::SkiaImage, String>> {
        nsh_render::SkiaImageSource::image(&nsh_render::lottie::LottieImages, pixels, ctx)
            .or_else(|| nsh_render::SkiaImageSource::image(&crate::sksl::SkslImages, pixels, ctx))
    }
}

struct KitTextures;

impl nsh_render::TextureSource for KitTextures {
    fn texture(
        &self,
        pixels: &Arc<nsh_scene::display::Pixels>,
        shared: &nsh_render::SharedGpuContext,
    ) -> Option<Result<wgpu::Texture, String>> {
        crate::three::ThreeTextures
            .texture(pixels, shared)
            .or_else(|| crate::webgpu_views::WebGpuTextures.texture(pixels, shared))
            .or_else(|| nsh_render::GpuViewTextures.texture(pixels, shared))
    }
}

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
            // why: Windows may still hold the file open, so its removal is best effort.
            let _ =
                if self.path.is_dir() { std::fs::remove_dir_all(&self.path) } else { std::fs::remove_file(&self.path) };
        }
        self.cancel.close_partial(&self.path);
    }
}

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

fn check_output(output: &Path) -> Result<(), Error> {
    if output.is_dir() {
        return Err(Error::invalid(format!("{} is a directory; name the video file", output.display())));
    }
    if let Some(parent) = output.parent().filter(|parent| !parent.as_os_str().is_empty())
        && !parent.is_dir()
    {
        // why: ffmpeg exits with this code when it cannot open the output, so a missing directory gets the same error.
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
    studio_json: &'a [u8],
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
        return code.replace(scratch_path.as_ref(), "<supermotion-scratch>").into_bytes();
    }
    if let Some(name) = bundle.scratch_dir().file_name().and_then(|name| name.to_str())
        && code.contains(name)
    {
        return code.replace(name, "<supermotion-scratch>").into_bytes();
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
    hasher.update(b"supermotion-fonts-v1");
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
    hasher.update(b"supermotion-segment-cache-v1");
    put_bytes(&mut hasher, params.bundle_bytes);
    put_bytes(&mut hasher, params.props_json);
    put_bytes(&mut hasher, params.studio_json);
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
    let mut pending: BTreeMap<u32, (FrameKind, Option<InFlightGuard>)> = BTreeMap::new();
    let mut next = first;
    let mut last: Option<Frame> = None;
    for job in jobs {
        if cancel.is_cancelled() {
            continue;
        }
        pending.insert(job.index, (job.kind, job._in_flight));
        while let Some((kind, _guard)) = pending.remove(&next) {
            match kind {
                FrameKind::Paint(frame) => {
                    let frame = if flatten { flatten_over_black(&frame)? } else { frame };
                    last = Some(frame.clone());
                    emit(next, frame, false)?;
                }
                FrameKind::Duplicate => {
                    let Some(pixels) = last.as_ref() else {
                        return Err(Error::Media(nsh_media::MediaError::Writer(format!(
                            "frame {next} is held but no earlier frame was painted"
                        ))));
                    };
                    emit(next, pixels.clone(), true)?;
                }
            }
            next = next.saturating_add(1);
        }
    }
    Ok(next.saturating_sub(first) == total)
}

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
        // why: ffmpeg exits with an error after a cut stream, which is not a failure once the render was stopped.
        let _ = writer.abort(CANCEL_GRACE);
        return Err(Error::Cancelled);
    }
    // why: when ffmpeg dies its stderr names the cause, while the pump only sees a closed writer channel.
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

// why: Rolldown tree-shakes unused Audio, Video and Narration components but keeps postClip whenever audio is reachable.
fn bundle_may_emit_audio(bundle: &Bundle) -> bool {
    let code = bundle.code();
    let needle = crate::driver::AUDIO_POST;
    code.match_indices(needle).any(|(start, _)| matches!(code.as_bytes().get(start + needle.len()), Some(b'"' | b'\'')))
}

fn any_user_line(bundle: &Bundle, mut check: impl FnMut(&str) -> bool) -> bool {
    let code = bundle.code();
    let mut in_internal = code.contains("//#region ");
    for line in code.lines() {
        if let Some(region) = line.strip_prefix("//#region ") {
            in_internal = crate::bundle::is_internal_module_path(region.trim());
            continue;
        }
        if line == "//#endregion" {
            in_internal = false;
            continue;
        }
        if !in_internal && check(line) {
            return true;
        }
    }
    false
}

fn bundle_imports_nsh_list(bundle: &Bundle) -> bool {
    bundle.code().lines().any(|line| {
        line.contains("\"nsh:rt\"")
            && line
                .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '$'))
                .any(|ident| ident == "list")
    })
}

fn bundle_needs_layout_for_audio(bundle: &Bundle) -> bool {
    bundle_imports_nsh_list(bundle)
        || any_user_line(bundle, |line| {
            line.contains("scrollTo")
                || line.contains("requestAnimationFrame")
                || line.contains("onLayout")
                || line.contains("\"scroll\"")
                || line.contains("'scroll'")
        })
}

fn next_overlapping_sequence_start(tracks: &[crate::driver::TrackMeta], after: u32, target: u32) -> Option<u32> {
    tracks
        .iter()
        .filter(|track| track.kind == "sequence")
        .filter_map(|track| {
            let from = track.from.ceil();
            let end = track.end.unwrap_or(f64::INFINITY);
            if !from.is_finite() || from < 0.0 || from >= f64::from(target) || f64::from(target) >= end {
                return None;
            }
            let frame = from as u32;
            (frame > after && frame < target).then_some(frame)
        })
        .min()
}

fn bundle_can_direct_seek(bundle: &Bundle) -> bool {
    if bundle.extensions.ui_sets().len() > 2
        || bundle.code().contains("gpuView")
        || bundle.code().contains("font-register")
        || bundle.code().contains("transitionSeries")
        || bundle_imports_nsh_list(bundle)
    {
        return false;
    }
    !any_user_line(bundle, |line| {
        line.contains("scrollTo")
            || line.contains("onScroll")
            || line.contains("\"scroll\"")
            || line.contains("'scroll'")
            || line.contains("setTimeout")
            || line.contains("setInterval")
            || line.contains("requestAnimationFrame")
            || line.contains("registerFont")
            || line.contains("Date.now")
            || line.contains("new Date")
            || line.contains("performance.now")
            || line.contains("queueMicrotask")
            || line.contains("Promise")
            || line.contains("async ")
            || line.contains("async(")
            || line.contains("delayRender")
            || line.contains("kitCall")
            || line.contains("useKit")
            || line.contains("effect(")
            || line.contains("onCleanup(")
            || line.contains("cleanup(")
            || line.contains("createAnimatedValue")
            || line.contains("onFinish")
            || line.contains("onFirstFrame")
            || line.contains("onReady")
            || line.contains("shadertransition")
            || line.contains("screentransition")
            || line.contains("ShaderTransition")
            || line.contains("ScreenTransition")
            || line.contains("transition:")
            || line.contains("layoutTransition")
            || line.contains("LayoutAnimation")
            || line.contains("Math.random")
            || line.contains("nsh.time")
            || line.contains("premountFor")
            || line.contains("postmountFor")
            || line.contains("_$cond(")
    })
}

struct AudioPass<'a> {
    answers: KitAnswers,
    props: Option<&'a Value>,
    composition: Option<&'a str>,
    system_fonts: bool,
    scale: f32,
    delay_timeout: Duration,
}

struct OwnedAudioPass {
    answers: KitAnswers,
    fonts: SharedFonts,
    props: Option<Value>,
    composition: Option<String>,
    scale: f32,
    delay_timeout: Duration,
}

type AudioPassOutput = Result<(Vec<crate::MixClip>, CompositionMeta), Error>;

struct PendingAudio {
    handle: Option<thread::JoinHandle<AudioPassOutput>>,
    abort: Arc<AtomicBool>,
}

impl PendingAudio {
    fn finish(mut self) -> AudioPassOutput {
        match self.handle.take().expect("audio thread").join() {
            Ok(result) => result,
            Err(_) => Err(Error::engine("the audio pre-pass thread panicked")),
        }
    }
}

impl Drop for PendingAudio {
    fn drop(&mut self) {
        self.abort.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

struct PendingSegmentAudio {
    handle: Option<thread::JoinHandle<Result<Option<PathBuf>, Error>>>,
    abort: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
    pass_abort: Option<Arc<AtomicBool>>,
}

impl PendingSegmentAudio {
    fn abort(&self) {
        self.abort.store(true, Ordering::Release);
        if let Some(pass) = &self.pass_abort {
            pass.store(true, Ordering::Release);
        }
    }

    fn has_failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }

    fn finish(mut self) -> Result<Option<PathBuf>, Error> {
        match self.handle.take().expect("segment audio thread").join() {
            Ok(result) => result,
            Err(_) => Err(Error::engine("the segment audio thread panicked")),
        }
    }
}

impl Drop for PendingSegmentAudio {
    fn drop(&mut self) {
        self.abort();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn spawn_segment_audio_from_deferred(
    deferred: Box<DeferredAudio>,
    output: PathBuf,
    container: Container,
    bitrate: Option<u64>,
    loudness: Option<f64>,
    cancel: Cancel,
) -> Result<PendingSegmentAudio, Error> {
    let abort = Arc::new(AtomicBool::new(false));
    let failed = Arc::new(AtomicBool::new(false));
    let thread_abort = abort.clone();
    let thread_failed = failed.clone();
    let pass_abort = Some(deferred.pending.abort.clone());
    let handle = thread::Builder::new()
        .name("supermotion-seg-audio".into())
        .spawn(move || {
            let result = (|| -> Result<Option<PathBuf>, Error> {
                let (clips, audio_meta) = deferred.pending.finish()?;
                if audio_meta != deferred.expected_meta {
                    return Err(Error::Metadata(format!(
                        "composition `{}` resolved differently in the audio pre-pass and the frames",
                        audio_meta.id
                    )));
                }
                let mut videos = VideoFrames::new(deferred.assets.clone(), deferred.decoders);
                let inputs = audio_inputs(
                    &clips,
                    &deferred.assets,
                    &mut videos,
                    deferred.range_start_s,
                    deferred.range_duration_s,
                )?;
                if inputs.is_empty() {
                    return Ok(None);
                }
                encode_segment_audio(&output, container, &inputs, deferred.range_duration_s, bitrate, loudness, || {
                    cancel.is_cancelled() || thread_abort.load(Ordering::Acquire)
                })
                .map_err(Error::Media)?;
                Ok(Some(output))
            })();
            if result.is_err() {
                thread_failed.store(true, Ordering::Release);
            }
            result
        })
        .map_err(|error| Error::io("spawning the segment audio thread", error))?;
    Ok(PendingSegmentAudio { handle: Some(handle), abort, failed, pass_abort })
}

fn spawn_segment_audio(
    inputs: Vec<AudioInput>,
    output: PathBuf,
    container: Container,
    duration_s: f64,
    bitrate: Option<u64>,
    loudness: Option<f64>,
    cancel: Cancel,
) -> Result<PendingSegmentAudio, Error> {
    let abort = Arc::new(AtomicBool::new(false));
    let failed = Arc::new(AtomicBool::new(false));
    let thread_abort = abort.clone();
    let thread_failed = failed.clone();
    let handle = thread::Builder::new()
        .name("supermotion-seg-audio".into())
        .spawn(move || {
            let result = encode_segment_audio(&output, container, &inputs, duration_s, bitrate, loudness, || {
                cancel.is_cancelled() || thread_abort.load(Ordering::Acquire)
            })
            .map_err(Error::Media)
            .map(|()| Some(output));
            if result.is_err() {
                thread_failed.store(true, Ordering::Release);
            }
            result
        })
        .map_err(|error| Error::io("spawning the segment audio thread", error))?;
    Ok(PendingSegmentAudio { handle: Some(handle), abort, failed, pass_abort: None })
}

fn spawn_audio_pass(
    bundle: Arc<Bundle>,
    pass: OwnedAudioPass,
    cancel: Cancel,
    profiler: Arc<Profiler>,
) -> Result<PendingAudio, Error> {
    let abort = Arc::new(AtomicBool::new(false));
    let thread_abort = abort.clone();
    let handle = thread::Builder::new()
        .name("supermotion-audio".into())
        .stack_size(ENGINE_STACK_BYTES)
        .spawn(move || {
            let started = Instant::now();
            let check_cancel = cancel.clone();
            let check_abort = thread_abort.clone();
            let outcome = step_audio_pass_inner(
                &bundle,
                AudioPass {
                    answers: pass.answers,
                    props: pass.props.as_ref(),
                    composition: pass.composition.as_deref(),
                    system_fonts: pass.fonts.system_fonts(),
                    scale: pass.scale,
                    delay_timeout: pass.delay_timeout,
                },
                Some(pass.fonts),
                move || check_cancel.is_cancelled() || check_abort.load(Ordering::Acquire),
            );
            profiler.add_audio_prepass(started.elapsed());
            outcome.map(|audio| (audio.mix_clips(), audio.meta))
        })
        .map_err(|error| Error::io("spawning the audio pre-pass thread", error))?;
    Ok(PendingAudio { handle: Some(handle), abort })
}

struct AudioStepper {
    clips: Vec<crate::MixClip>,
    studio: crate::driver::StudioInfo,
    #[cfg(test)]
    three: Arc<crate::three::ThreeScenes>,
    #[cfg(test)]
    sksl: Arc<crate::sksl::SkslShaders>,
    #[cfg(test)]
    lottie: Arc<crate::lottie::LottieSlots>,
    meta: CompositionMeta,
}

impl AudioStepper {
    fn mix_clips(&self) -> Vec<crate::MixClip> {
        self.clips.clone()
    }

    fn studio(&self) -> crate::driver::StudioInfo {
        self.studio.clone()
    }
}

// why: ffmpeg takes its audio inputs when it starts, and a clip inside a Sequence or a list row posts only when it mounts.
fn collect_audio(
    bundle: &Bundle,
    pass: AudioPass<'_>,
    cancel: &Cancel,
) -> Result<(Vec<crate::MixClip>, CompositionMeta), Error> {
    collect_audio_with_fonts(bundle, pass, None, cancel)
}

fn collect_audio_with_fonts(
    bundle: &Bundle,
    pass: AudioPass<'_>,
    fonts: Option<SharedFonts>,
    cancel: &Cancel,
) -> Result<(Vec<crate::MixClip>, CompositionMeta), Error> {
    let check = cancel.clone();
    let audio = step_audio_pass_inner(bundle, pass, fonts, move || check.is_cancelled())?;
    Ok((audio.clips, audio.meta))
}

fn step_audio_pass(bundle: &Bundle, pass: AudioPass<'_>, cancel: &Cancel) -> Result<AudioStepper, Error> {
    let check = cancel.clone();
    step_audio_pass_inner(bundle, pass, None, move || check.is_cancelled())
}

fn bundle_needs_clock_for_audio(bundle: &Bundle) -> bool {
    let code = bundle.code();
    code.contains(crate::video::CARRIER)
        || any_user_line(bundle, |line| {
            line.contains("setTimeout")
                || line.contains("setInterval")
                || line.contains("Date.now")
                || line.contains("new Date")
                || line.contains("performance.now")
                || line.contains("queueMicrotask")
                || line.contains("Promise")
                || line.contains("async ")
                || line.contains("async(")
                || line.contains("onFinish")
                || line.contains("onFirstFrame")
                || line.contains("onReady")
                || line.contains("createAnimatedValue(")
                || line.contains("delayRender")
                || line.contains("supermotion:delay-render")
                || line.contains("useKit")
                || line.contains("kitCall")
                || line.contains("readGzipText")
                || line.contains("useGzipText")
                || line.contains("useMediaInfo")
                || line.contains("useAudioData")
                || line.contains("useBeats")
                || line.contains("useSilences")
                || line.contains("useWaveform")
        })
}

fn bundle_needs_timers_for_audio(bundle: &Bundle) -> bool {
    any_user_line(bundle, |line| {
        line.contains("setTimeout")
            || line.contains("setInterval")
            || line.contains("Date.now")
            || line.contains("new Date")
            || line.contains("performance.now")
            || line.contains("createAnimatedValue(")
            || line.contains("onFinish")
    })
}

#[derive(Clone, Copy)]
enum AudioStepMode {
    Sweep,
    Lite { advance_clock: bool, track_animations: bool },
    FullScene,
}

fn step_audio_pass_inner(
    bundle: &Bundle,
    pass: AudioPass<'_>,
    fonts: Option<SharedFonts>,
    cancelled: impl Fn() -> bool + Send + Sync + 'static,
) -> Result<AudioStepper, Error> {
    let shared_fonts = fonts.unwrap_or_else(|| SharedFonts::lazy(pass.system_fonts));
    let needs_layout = bundle_needs_layout_for_audio(bundle);
    let needs_clock = bundle_needs_clock_for_audio(bundle);
    if needs_layout {
        let engine = SkiaTextEngine::with_fonts(shared_fonts.get().clone()).warnings(false);
        step_audio_pass_with_engine(bundle, pass, shared_fonts, engine, AudioStepMode::FullScene, cancelled)
    } else if !needs_clock {
        step_audio_pass_with_engine(
            bundle,
            pass,
            shared_fonts,
            nsh_core::ApproxTextEngine,
            AudioStepMode::Sweep,
            cancelled,
        )
    } else if any_user_line(bundle, |line| line.contains("onFirstFrame") || line.contains("onReady")) {
        step_audio_pass_with_engine(
            bundle,
            pass,
            shared_fonts,
            nsh_core::ApproxTextEngine,
            AudioStepMode::FullScene,
            cancelled,
        )
    } else {
        let track_animations =
            any_user_line(bundle, |line| line.contains("createAnimatedValue(") || line.contains("onFinish"));
        let advance_clock = bundle_needs_timers_for_audio(bundle);
        step_audio_pass_with_engine(
            bundle,
            pass,
            shared_fonts,
            nsh_core::ApproxTextEngine,
            AudioStepMode::Lite { advance_clock, track_animations },
            cancelled,
        )
    }
}

fn step_audio_pass_with_engine<M: nsh_core::TextEngine + 'static>(
    bundle: &Bundle,
    pass: AudioPass<'_>,
    shared_fonts: SharedFonts,
    text_engine: M,
    mode: AudioStepMode,
    cancelled: impl Fn() -> bool + Send + Sync + 'static,
) -> Result<AudioStepper, Error> {
    let cancelled = Arc::new(cancelled);
    let viewport = Size::new(Points(1920.0), Points(1080.0));
    let track_animations = matches!(mode, AudioStepMode::Lite { track_animations: true, .. });
    let mut driver = Driver::start_with(
        bundle,
        viewport,
        pass.scale,
        text_engine,
        DriverOptions { track_animations, delay_timeout: pass.delay_timeout },
    )?;
    driver.set_shared_fonts(shared_fonts);
    driver.share_kit_answers(pass.answers);
    let check_driver = cancelled.clone();
    driver.set_cancel_check(move || check_driver());
    driver.set_audio_pass(true)?;
    if let Some(props) = pass.props {
        driver.set_props(props.clone())?;
    }
    let meta = driver.select(pass.composition)?;
    #[cfg(test)]
    let three = driver.three_scenes();
    #[cfg(test)]
    let sksl = driver.sksl_shaders();
    #[cfg(test)]
    let lottie = driver.lottie_slots();
    if bundle_may_emit_audio(bundle) {
        let frames = meta.duration_in_frames;
        match mode {
            AudioStepMode::Sweep => {
                const AUDIO_SWEEP_CHUNK: u32 = 256;
                let mut start = 0;
                while start < frames {
                    if cancelled() {
                        return Err(Error::Cancelled);
                    }
                    let end = (start + AUDIO_SWEEP_CHUNK).min(frames);
                    driver.sweep_audio_frames(start, end)?;
                    start = end;
                }
            }
            AudioStepMode::Lite { advance_clock, .. } => {
                for frame in 0..frames {
                    if cancelled() {
                        return Err(Error::Cancelled);
                    }
                    driver.step_audio_frame(frame, advance_clock)?;
                }
            }
            AudioStepMode::FullScene => {
                let mut scene = Scene::new(meta.size(), pass.scale);
                scene.set_background(meta.background);
                for frame in 0..frames {
                    if cancelled() {
                        return Err(Error::Cancelled);
                    }
                    let output = driver.step_at(frame, 0.0)?;
                    for batch in &output.batches {
                        scene.apply(batch);
                    }
                    let finished = scene.tick(output.time);
                    driver.report_finished(finished)?;
                    report_scrolls(&mut driver, &mut scene, output.time)?;
                    for (id, revision) in scene.take_new_shaders() {
                        driver.report_shader_ready(id, revision);
                    }
                }
            }
        }
    }
    Ok(AudioStepper {
        clips: driver.mix_clips(),
        studio: driver.studio(),
        #[cfg(test)]
        three,
        #[cfg(test)]
        sksl,
        #[cfg(test)]
        lottie,
        meta,
    })
}

fn collect_audio_and_studio(
    bundle: &Bundle,
    pass: AudioPass<'_>,
    cancel: &Cancel,
) -> Result<(Vec<crate::MixClip>, CompositionMeta, crate::driver::StudioInfo), Error> {
    let audio = step_audio_pass(bundle, pass, cancel)?;
    let clips = audio.mix_clips();
    let studio = audio.studio();
    Ok((clips, audio.meta, studio))
}

pub(crate) struct MixRequest<'a> {
    pub(crate) entry: &'a Path,
    pub(crate) extensions: &'a Extensions,
    pub(crate) props: Option<&'a Value>,
    pub(crate) composition: Option<&'a str>,
    pub(crate) frames: Option<FrameSpan>,
}

pub(crate) struct MixPlan {
    pub(crate) inputs: Vec<AudioInput>,
    pub(crate) meta: CompositionMeta,
    pub(crate) range: FrameRange,
    pub(crate) studio: crate::driver::StudioInfo,
}

impl MixPlan {
    pub(crate) fn start_s(&self) -> f64 {
        f64::from(self.range.start) / self.meta.fps
    }

    pub(crate) fn duration_s(&self) -> f64 {
        f64::from(self.range.end - self.range.start + 1) / self.meta.fps
    }
}

pub(crate) fn mix_plan(request: MixRequest<'_>, cancel: &Cancel) -> Result<MixPlan, Error> {
    let bundle = compile_with(
        request.entry,
        &CompileOptions { extensions: request.extensions.clone(), studio: true, ..CompileOptions::default() },
    )?;
    let pass = AudioPass {
        answers: KitAnswers::default(),
        props: request.props,
        composition: request.composition,
        system_fonts: false,
        scale: 1.0,
        delay_timeout: DriverOptions::default().delay_timeout,
    };
    let (clips, meta, studio) = collect_audio_and_studio(&bundle, pass, cancel)?;
    let range = resolve_range(request.frames, &meta)?;
    let start_s = f64::from(range.start) / meta.fps;
    let duration_s = f64::from(range.end - range.start + 1) / meta.fps;
    let assets = AssetResolver::new(bundle.asset_root(), bundle.extensions.ui_sets())?;
    let mut videos = VideoFrames::new(assets.clone(), DecoderKill::default());
    let inputs = audio_inputs(&clips, &assets, &mut videos, start_s, duration_s)?;
    Ok(MixPlan { inputs, meta, range, studio })
}

pub(crate) fn audio_track(
    bundle: &Bundle,
    props: Option<&Value>,
    composition: Option<&str>,
    system_fonts: bool,
    cancel: &Cancel,
    output: &Path,
) -> Result<bool, Error> {
    let pass = AudioPass {
        answers: KitAnswers::default(),
        props,
        composition,
        system_fonts,
        scale: 1.0,
        delay_timeout: DriverOptions::default().delay_timeout,
    };
    write_audio(bundle, pass, cancel, output, AudioOutput::default()).map(|written| written.is_some())
}

#[derive(Clone, Copy, Debug, Default)]
struct AudioOutput {
    frames: Option<FrameSpan>,
    bitrate: Option<u64>,
}

fn write_audio(
    bundle: &Bundle,
    pass: AudioPass<'_>,
    cancel: &Cancel,
    output: &Path,
    options: AudioOutput,
) -> Result<Option<(u32, f64)>, Error> {
    let (clips, meta) = collect_audio(bundle, pass, cancel)?;
    let range = resolve_range(options.frames, &meta)?;
    let frames = range.end - range.start + 1;
    let start_s = f64::from(range.start) / meta.fps;
    let duration_s = f64::from(frames) / meta.fps;
    let assets = AssetResolver::new(bundle.asset_root(), bundle.extensions.ui_sets())?;
    let mut videos = VideoFrames::new(assets.clone(), DecoderKill::default());
    let inputs = audio_inputs(&clips, &assets, &mut videos, start_s, duration_s)?;
    if inputs.is_empty() {
        return Ok(None);
    }
    let encoded =
        nsh_media::encode_audio(output, &inputs, duration_s, options.bitrate, meta.loudness, || cancel.is_cancelled());
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    encoded?;
    Ok(Some((frames, duration_s)))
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
    let pass = AudioPass {
        answers: KitAnswers::default(),
        props: job.props.as_ref(),
        composition: job.composition.as_deref(),
        system_fonts: job.system_fonts,
        scale: 1.0,
        delay_timeout: job.delay_timeout,
    };
    let options = AudioOutput { frames: job.frames, bitrate: job.encoding.audio_bitrate };
    let Some((frames, duration_s)) = write_audio(&bundle, pass, &job.cancel, &temp, options)? else {
        return Err(Error::invalid(format!("the composition has no sound to write to {}", job.output.display())));
    };
    std::fs::rename(&temp, &job.output)
        .map_err(|error| Error::io(format!("moving the audio file to {}", job.output.display()), error))?;
    partial.keep = true;
    Ok(AudioSummary { output: job.output.clone(), frames, duration_s, elapsed: started.elapsed() })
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
    size_scale(width, height, meta).ok_or_else(|| {
        Error::invalid(format!(
            "--size {width}x{height} has different proportions from the composition's {}x{}; give a size with the same proportions, or use --scale",
            meta.width, meta.height
        ))
    })
}

pub(crate) fn size_scale(width: u32, height: u32, meta: &CompositionMeta) -> Option<f32> {
    (u64::from(width) * u64::from(meta.height) == u64::from(height) * u64::from(meta.width))
        .then(|| width as f32 / meta.width as f32)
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
    clips: &[crate::MixClip],
    assets: &AssetResolver,
    videos: &mut VideoFrames,
    range_start_s: f64,
    range_duration_s: f64,
) -> Result<Vec<AudioInput>, Error> {
    let mut inputs = Vec::with_capacity(clips.len());
    for crate::MixClip { clip, mix } in clips {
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
        let repeats = clip.looped && mix.loop_curve == nsh_media::LoopCurve::Repeat;
        input.envelope = if repeats { clip.envelope.clone() } else { envelope_from(&clip.envelope, cut) };
        input.preserve_pitch = mix.preserve_pitch;
        input.loop_curve = mix.loop_curve;
        input.stream_index = mix.stream_index;
        input.voice = mix.voice;
        input.duck = mix.duck;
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
    // why: Windows canonical paths carry a \\?\ prefix, which ffmpeg does not accept.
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

fn default_concurrency(renderer: Renderer) -> usize {
    let cap = match renderer {
        Renderer::Gpu => 4,
        Renderer::Auto | Renderer::Cpu => 8,
    };
    thread::available_parallelism().map(|cores| cores.get()).unwrap_or(1).clamp(1, cap)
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

fn has_new_image(list: &DisplayList, seen: &mut FxHashSet<Arc<str>>) -> bool {
    let mut new = false;
    let mut see = |key: &Arc<str>| {
        if !seen.contains(key) {
            seen.insert(Arc::clone(key));
            new = true;
        }
    };
    list.visit(&mut |item| match item {
        DisplayItem::Image(image) if image.pixels.is_none() => see(&image.key),
        DisplayItem::Canvas(canvas) => canvas.drawing.images().for_each(|image| see(&image.uri)),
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

    fn audio_inputs(
        clips: &[crate::AudioClip],
        assets: &AssetResolver,
        videos: &mut VideoFrames,
        range_start_s: f64,
        range_duration_s: f64,
    ) -> Result<Vec<AudioInput>, Error> {
        let mixed: Vec<crate::MixClip> =
            clips.iter().map(|clip| crate::MixClip { clip: clip.clone(), mix: crate::ClipMix::default() }).collect();
        super::audio_inputs(&mixed, assets, videos, range_start_s, range_duration_s)
    }

    #[test]
    fn the_mix_options_reach_the_audio_input_and_a_repeating_curve_is_not_shifted_by_a_cut() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("tone.wav"), b"RIFF").unwrap();
        let clip = crate::AudioClip {
            src: "tone.wav".into(),
            start_s: 1.0,
            end_s: Some(3.0),
            trim_start_s: 0.0,
            trim_end_s: Some(0.5),
            volume: 1.0,
            envelope: vec![(0.0, 0.0), (0.5, 1.0)],
            looped: true,
            from_video: false,
            pan: 0.0,
            playback_rate: 4.0,
            pitch_semitones: 0.0,
            lowpass_hz: None,
            highpass_hz: None,
        };
        let mix = crate::ClipMix {
            preserve_pitch: false,
            loop_curve: nsh_media::LoopCurve::Repeat,
            stream_index: 2,
            voice: true,
            duck: Some(nsh_media::Duck::default()),
        };
        let mixed = [crate::MixClip { clip, mix }];
        let inputs = super::audio_inputs(&mixed, &assets_at(dir.path()), &mut videos(dir.path()), 1.5, 2.0).unwrap();
        let input = &inputs[0];
        assert!(!input.preserve_pitch && input.voice && input.stream_index == 2, "{input:?}");
        assert_eq!((input.loop_curve, input.duck), (nsh_media::LoopCurve::Repeat, Some(nsh_media::Duck::default())));
        assert_eq!(input.envelope, [(0.0, 0.0), (0.5, 1.0)], "a repeating curve keeps its pass time");
    }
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
            answers: KitAnswers::default(),
            props: None,
            composition: None,
            system_fonts: false,
            scale: 1.0,
            delay_timeout: DriverOptions::default().delay_timeout,
        };
        let (clips, _) = collect_audio(&bundle, pass, &Cancel::new()).expect("the pre-pass");
        assert_eq!(clips.len(), 1, "the row the scroll at frame 5 brings into view mounts its clip");
        assert_eq!(clips[0].clip.start_s, 0.0);
    }

    #[test]
    fn audio_prepass_skips_3d_scene_serialization_while_collecting_sequenced_audio() {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("scene3d-audio.tsx");
        std::fs::write(
            &entry,
            r#"
import { mount } from "nsh";
import { Audio, Composition, Light, Mesh, Scene3D, Sequence, useCurrentFrame } from "supermotion";

function Comp() {
  const frame = useCurrentFrame();
  return (
    <Scene3D
      width={320}
      height={180}
      camera={() => ({ position: [frame() * 0.1, 1, 5], target: [0, 0, 0] })}
    >
      <Light type="directional" position={[2, 4, 3]} intensity={1.5} />
      <Mesh geometry="sphere" args={[0.8]} />
      <Audio src="root.wav" />
      <Sequence from={4} durationInFrames={6}>
        <Audio src="late.wav" />
      </Sequence>
    </Scene3D>
  );
}

mount(<Composition id="c" component={Comp} width={320} height={180} fps={30} durationInFrames={12} />);
"#,
        )
        .unwrap();
        let bundle = crate::bundle::compile(&entry).unwrap();
        let pass = AudioPass {
            answers: KitAnswers::default(),
            props: None,
            composition: None,
            system_fonts: false,
            scale: 1.0,
            delay_timeout: DriverOptions::default().delay_timeout,
        };
        let stepper = step_audio_pass(&bundle, pass, &Cancel::new()).expect("the pre-pass");
        let clips = stepper.mix_clips();
        assert_eq!(clips.len(), 2, "collects both root and sequenced audio clips");
        assert_eq!(stepper.three.description_count(), 0, "does not serialize 3D scenes during audio pre-pass");
    }

    #[test]
    fn audio_prepass_skips_runtime_shader_serialization() {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("sksl-audio.tsx");
        std::fs::write(
            &entry,
            r#"
import { mount, View } from "nsh";
import { Audio, Composition, RuntimeShader, useCurrentFrame } from "supermotion";

function Comp() {
  const frame = useCurrentFrame();
  return (
    <View style={{ width: 64, height: 64 }}>
      <RuntimeShader
        source="uniform float uT; vec4 main(vec2 p) { return vec4(uT, 0, 0, 1); }"
        width={64}
        height={64}
        uniforms={{ uT: frame() / 10 }}
      />
      <Audio src="root.wav" />
    </View>
  );
}

mount(() => <Composition id="c" component={Comp} width={64} height={64} fps={30} durationInFrames={6} />);
"#,
        )
        .unwrap();
        let bundle = crate::bundle::compile(&entry).unwrap();
        let pass = AudioPass {
            answers: KitAnswers::default(),
            props: None,
            composition: None,
            system_fonts: false,
            scale: 1.0,
            delay_timeout: DriverOptions::default().delay_timeout,
        };
        let stepper = step_audio_pass(&bundle, pass, &Cancel::new()).expect("the pre-pass");
        assert_eq!(stepper.mix_clips().len(), 1);
        assert_eq!(stepper.sksl.description_count(), 0, "does not post RuntimeShader payloads during audio pre-pass");
    }

    #[test]
    fn audio_prepass_skips_lottie_parsing() {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("lottie-audio.tsx");
        std::fs::write(
            &entry,
            r#"
import { mount, View } from "nsh";
import { Audio, Composition, Lottie } from "supermotion";

const animation = {
  v: "5.7.4", fr: 30, ip: 0, op: 6, w: 64, h: 64, ddd: 0, assets: [], markers: [],
  layers: [{
    ddd: 0, ind: 1, ty: 4, nm: "Dot", sr: 1, ip: 0, op: 6, st: 0, bm: 0,
    ks: { o: { a: 0, k: 100 }, r: { a: 0, k: 0 }, p: { a: 0, k: [32, 32] }, a: { a: 0, k: [0, 0] }, s: { a: 0, k: [100, 100] } },
    shapes: [{ ty: "gr", it: [
      { ty: "el", p: { a: 0, k: [0, 0] }, s: { a: 0, k: [20, 20] }, d: 1 },
      { ty: "fl", c: { a: 0, k: [1, 1, 1] }, o: { a: 0, k: 100 }, r: 1 },
      { ty: "tr", p: { a: 0, k: [0, 0] }, a: { a: 0, k: [0, 0] }, s: { a: 0, k: [100, 100] }, r: { a: 0, k: 0 }, o: { a: 0, k: 100 }, sk: { a: 0, k: 0 }, sa: { a: 0, k: 0 } }
    ] }],
  }],
};

function Comp() {
  return (
    <View style={{ width: 64, height: 64 }}>
      <Lottie data={animation} />
      <Audio src="root.wav" />
    </View>
  );
}

mount(() => <Composition id="c" component={Comp} width={64} height={64} fps={30} durationInFrames={6} />);
"#,
        )
        .unwrap();
        let bundle = crate::bundle::compile(&entry).unwrap();
        let pass = AudioPass {
            answers: KitAnswers::default(),
            props: None,
            composition: None,
            system_fonts: false,
            scale: 1.0,
            delay_timeout: DriverOptions::default().delay_timeout,
        };
        let stepper = step_audio_pass(&bundle, pass, &Cancel::new()).expect("the pre-pass");
        assert_eq!(stepper.mix_clips().len(), 1);
        assert_eq!(stepper.lottie.parse_count(), 0, "does not parse Lottie animations during audio pre-pass");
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
            #[cfg(target_os = "macos")]
            apple_pool: Arc::default(),
        };
        let result = paint(WorkPool::Channel(Arc::new(Mutex::new(tasks))), shared);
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
        let image = DisplayItem::Image(Box::new(ImageItem {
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
        }));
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
        list.push(DisplayItem::SaveLayerShader { item: Box::new(item) });
        list.push(DisplayItem::RestoreLayer);
        let mut seen = FxHashSet::default();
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
import { AbsoluteFill, Audio, Composition, useCurrentFrame } from "supermotion";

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
            answers: KitAnswers::default(),
            props: None,
            composition: None,
            system_fonts: false,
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
            studio_json: b"null",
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
    fn the_segment_cache_key_changes_with_the_studio_document() {
        let bytes = deterministic_bundle_bytes(
            &crate::bundle::compile(
                &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/render/animated.tsx"),
            )
            .unwrap(),
        );
        let base = SegmentKeyParams {
            bundle_bytes: &bytes,
            props_json: b"null",
            studio_json: b"null",
            composition_id: "animated",
            width: 320,
            height: 180,
            scale: 1.0,
            fps: 30.0,
            codec: Codec::H264,
            crf: None,
            bitrate: None,
            pixel_format: PixelFormat::Yuv420p,
            encoding: &Encoding::default(),
            alpha_background: false,
            motion_blur: None,
            extension: "mp4",
            font_fingerprint: &[0; 32],
        };
        let plain = segment_cache_key(&base, 0, 11);
        let document = crate::studio_edits::EditDocument::from_value(
            &serde_json::json!({ "layers": [{ "id": "l_1", "kind": "text", "text": "Hi" }] }),
            30.0,
        )
        .unwrap();
        let mut json = Vec::new();
        write_canonical_json(&document.to_value(), &mut json);
        let keyed = segment_cache_key(&SegmentKeyParams { studio_json: &json, ..base }, 0, 11);
        assert_ne!(keyed, plain, "an edited render never reuses a plain segment");
        let mut again = Vec::new();
        write_canonical_json(&document.to_value(), &mut again);
        assert_eq!(keyed, segment_cache_key(&SegmentKeyParams { studio_json: &again, ..base }, 0, 11));
        let moved = crate::studio_edits::EditDocument::from_value(
            &serde_json::json!({ "layers": [{ "id": "l_1", "kind": "text", "text": "Hi", "x": 40 }] }),
            30.0,
        )
        .unwrap();
        let mut moved_json = Vec::new();
        write_canonical_json(&moved.to_value(), &mut moved_json);
        assert_ne!(keyed, segment_cache_key(&SegmentKeyParams { studio_json: &moved_json, ..base }, 0, 11));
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
    fn a_key_is_kept_from_its_second_paint_and_shares_the_frame_after() {
        let output = FrameOutput { cache: Some(Arc::new(Mutex::new(FrameCache::default()))), ..FrameOutput::rgba() };
        let key = [7u8; 32];
        let mut paints = 0;
        let mut paint = || -> Result<Frame, Error> {
            paints += 1;
            Ok(Frame::filled(FrameSize::new(2, 2), [1, 2, 3, 255]))
        };
        let first = cached_frame(&output, key, &mut paint).unwrap();
        let second = cached_frame(&output, key, &mut paint).unwrap();
        let third = cached_frame(&output, key, &mut paint).unwrap();
        assert_eq!(paints, 2);
        assert_eq!(first, third);
        assert_eq!(second, third);
    }

    #[test]
    fn a_frame_seen_once_is_not_held_so_its_buffer_returns_to_the_pool() {
        let pool = BufferPool::default();
        let size = FrameSize::new(2, 2);
        let mut cache = FrameCache::default();
        let buffer = pool.take(size.rgba_len());
        let address = buffer.as_ptr();
        cache.remember([9; 32], Frame::pooled(size, FrameLayout::Rgba, buffer, &pool).unwrap());
        assert!(cache.frames.is_empty());
        let again = pool.take(size.rgba_len());
        assert_eq!(again.as_ptr(), address, "the painted buffer is free again");
    }

    #[test]
    fn a_gpu_blend_to_4_2_0_converts_on_the_gpu_and_never_paints_an_rgba_frame() {
        use nsh_scene::display::{Paint, Rect, Rgba, Size};
        let Ok(mut painter) = Painter::with_gpu() else {
            return;
        };
        let size = FrameSize::new(64, 48);
        let parts: Vec<(DisplayList, u32)> = (0..3)
            .map(|index| {
                let mut list = DisplayList::new(Size::new(64.0, 48.0), 1.0, Rgba::new(10, 20, 30, 255));
                list.push(DisplayItem::FillRect {
                    rect: Rect::new(4.0 + index as f32 * 5.0, 8.0, 20.0, 16.0),
                    paint: Paint::solid(Rgba::new(240, 120, 40, 255)),
                });
                (list, 1 + index)
            })
            .collect();
        let output = FrameOutput { layout: FrameLayout::Yuv420p, ..FrameOutput::rgba() };
        output.pool.give(vec![0; size.pixel_count() * 3 / 2]);
        output.pool.give(vec![0xAB; size.rgba_len()]);
        let frame = blend(&mut painter, &mut BlurBuffers::default(), &parts, 6, &output).expect("a GPU blend");
        assert!(output.pool.take(size.rgba_len()).iter().all(|byte| *byte == 0xAB), "no RGBA frame was painted");
        let mut straight = vec![0; size.rgba_len()];
        painter.paint_blended(&parts, 6, &mut straight).expect("an RGBA GPU blend");
        let mut expected = vec![0; size.pixel_count() * 3 / 2];
        yuv420p_from_straight(&straight, 64, 48, &mut expected).expect("a CPU conversion");
        assert!(frame.data() == expected.as_slice(), "the GPU frame is the conversion of the RGBA blend");
    }

    #[test]
    fn a_software_encode_takes_planar_yuv_and_videotoolbox_takes_nv12() {
        assert_eq!(yuv_layout(Codec::H264, Hardware::Software), FrameLayout::Yuv420p);
        assert_eq!(yuv_layout(Codec::Vp9, Hardware::Auto), FrameLayout::Yuv420p);
        assert_eq!(yuv_layout(Codec::Hevc, Hardware::VideoToolbox), FrameLayout::Nv12);
    }

    #[test]
    fn segment_window_and_threads_cap_parallel_encoder_oversubscription() {
        assert_eq!(super::segment_window(Segments::Off, 1, 8, 16), 1);
        assert_eq!(super::segment_window(Segments::Count(2), 2, 8, 16), 2);
        assert_eq!(super::segment_window(Segments::Count(4), 4, 8, 16), 4);
        assert_eq!(super::segment_window(Segments::Count(16), 16, 8, 16), 4);
        assert_eq!(super::segment_window(Segments::Auto, 15, 8, 16), 4);
        assert_eq!(super::segment_window(Segments::Auto, 2, 8, 16), 2);
        assert_eq!(super::segment_window(Segments::Auto, 15, 1, 16), 1);
        assert_eq!(super::segment_threads(1, 16), None);
        assert_eq!(super::segment_threads(2, 16), Some(12));
        assert_eq!(super::segment_threads(4, 16), Some(6));
        assert_eq!(super::segment_threads(4, 4), Some(2));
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

    fn picture(key: &str) -> DisplayItem {
        DisplayItem::Image(Box::new(nsh_scene::display::ImageItem {
            rect: nsh_scene::display::Rect::new(0.0, 0.0, 64.0, 64.0),
            radii: nsh_scene::display::Radii::default(),
            key: Arc::from(key),
            data: None,
            fit: nsh_scene::display::ImageFit::Stretch,
            natural_size: None,
            position_x: nsh_scene::display::AxisPosition::CENTER,
            position_y: nsh_scene::display::AxisPosition::CENTER,
            opacity: 1.0,
            tint: None,
            blur: 0.0,
            pixels: None,
        }))
    }

    #[test]
    fn auto_moves_a_frame_showing_a_gpu_view_to_the_gpu() {
        let frame = format!("{}7", nsh_render::GPU_VIEW_FRAME);
        assert!(gains_from_gpu(&one_list(640.0, 360.0, vec![picture(&frame)]), 1));
        assert!(!gains_from_gpu(&one_list(640.0, 360.0, vec![picture("gpu-view-none")]), 1), "a view with no frame");
        assert!(!gains_from_gpu(&one_list(640.0, 360.0, vec![picture("asset:/logo.png")]), 1));
    }

    #[test]
    fn the_cpu_renderer_never_asks_for_a_gpu() {
        assert!(!should_use_gpu(Renderer::Cpu, &one_list(3840.0, 2160.0, Vec::new()), 16).expect("no GPU needed"));
    }

    #[test]
    fn overlapped_audio_prepass_muxes_sequenced_audio_and_reports_missing_files() {
        if !nsh_media::ffmpeg_installed() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("tone.wav");
        std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/audio_data/tone-1k.wav"), &wav).unwrap();
        let entry = dir.path().join("overlapped.tsx");
        std::fs::write(
            &entry,
            r##"
import { mount } from "nsh";
import { AbsoluteFill, Audio, Composition, Light, Mesh, Scene3D, Sequence, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#101018" }}>
      <Scene3D width={128} height={96} camera={() => ({ position: [frame() * 0.1, 0, 4], target: [0, 0, 0] })} antialias={1} environment="none">
        <Light type="directional" position={[2, 4, 3]} intensity={1.5} />
        <Mesh geometry="box" args={[1, 1, 1]} material={{ color: "#38bdf8" }} />
      </Scene3D>
      <Sequence from={3} durationInFrames={5}>
        <Audio src="tone.wav" />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="ov" width={128} height={96} fps={30} durationInFrames={10} component={Scene} />);
"##,
        )
        .unwrap();

        let run = |workers: usize| {
            let out = dir.path().join(format!("out-{workers}.mp4"));
            let hashes = dir.path().join(format!("hashes-{workers}.txt"));
            let mut job = RenderJob::new(&entry, &out);
            job.concurrency = Some(workers);
            job.hardware = Hardware::Software;
            job.backend = Backend::Ffmpeg;
            job.frame_hashes = Some(hashes.clone());
            render(&job, |_| {}).expect("overlapped audio render succeeds");
            assert!(out.is_file() && std::fs::metadata(&out).unwrap().len() > 0);
            std::fs::read_to_string(&hashes).unwrap()
        };
        assert_eq!(run(1), run(4), "overlapped audio pre-pass is deterministic across worker counts");

        std::fs::remove_file(&wav).unwrap();
        let mut missing_job = RenderJob::new(&entry, dir.path().join("missing.mp4"));
        missing_job.hardware = Hardware::Software;
        missing_job.backend = Backend::Ffmpeg;
        assert!(render(&missing_job, |_| {}).is_err(), "missing audio file fails cleanly in overlapped pre-pass");
    }

    #[test]
    fn audio_prepass_runs_layout_for_a_list_mounting_audio_on_frame_zero() {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("list-audio.tsx");
        std::fs::write(
            &entry,
            r##"
import { List, mount, View } from "nsh";
import { AbsoluteFill, Audio, Composition } from "supermotion";

const rows = [0, 1, 2];

function Scene() {
  return (
    <AbsoluteFill>
      <List each={rows} keyExtractor={(row: number) => String(row)} estimatedItemSize={40} style={{ width: 100, height: 120 }}>
        {(row: () => number) => (
          <View style={{ height: 40 }}>{row() === 0 ? <Audio src="clip.wav" /> : null}</View>
        )}
      </List>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="list-audio" width={100} height={120} fps={30} durationInFrames={10} component={Scene} />);
"##,
        )
        .unwrap();
        let bundle = crate::bundle::compile(&entry).unwrap();
        assert!(bundle_needs_layout_for_audio(&bundle), "compiled <List> triggers layout audio pre-pass");
        let pass = AudioPass {
            answers: KitAnswers::default(),
            props: None,
            composition: None,
            system_fonts: false,
            scale: 1.0,
            delay_timeout: DriverOptions::default().delay_timeout,
        };
        let (clips, _) = collect_audio(&bundle, pass, &Cancel::new()).expect("the pre-pass");
        assert_eq!(clips.len(), 1);
    }

    #[test]
    fn audio_prepass_ticks_native_animations_on_quiet_frames_to_collect_onfinish_audio() {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("anim-finish-audio.tsx");
        std::fs::write(
            &entry,
            r##"
import { createAnimatedValue, mount, signal, View } from "nsh";
import { AbsoluteFill, Audio, Composition } from "supermotion";

function Scene() {
  const done = signal(false);
  const value = createAnimatedValue(0);
  value.timing(1, { duration: 150 }).then(() => done.set(true));
  return (
    <AbsoluteFill>
      <View style={{ width: 40, height: 40, opacity: value }} />
      {() => (done() ? <Audio src="after.wav" /> : null)}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="anim-audio" width={100} height={100} fps={30} durationInFrames={15} component={Scene} />);
"##,
        )
        .unwrap();
        let bundle = crate::bundle::compile(&entry).unwrap();
        let pass = AudioPass {
            answers: KitAnswers::default(),
            props: None,
            composition: None,
            system_fonts: false,
            scale: 1.0,
            delay_timeout: DriverOptions::default().delay_timeout,
        };
        let (clips, _) = collect_audio(&bundle, pass, &Cancel::new()).expect("the pre-pass");
        assert_eq!(clips.len(), 1, "native animation onFinish mounts audio on quiet frame");
        assert_eq!(clips[0].clip.src, "after.wav");
    }

    #[test]
    fn audio_prepass_collects_async_microtask_audio_mounted_inside_finite_sequence() {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("async-seq-audio.tsx");
        std::fs::write(
            &entry,
            r##"
import { cleanup, mount, signal, View } from "nsh";
import { AbsoluteFill, Audio, Composition, Sequence } from "supermotion";

function AsyncSound() {
  const ready = signal(false);
  let alive = true;
  cleanup(() => {
    alive = false;
  });
  Promise.resolve().then(() => {
    if (alive) ready.set(true);
  });
  return <View>{() => (ready() ? <Audio src="async.wav" /> : null)}</View>;
}

function Scene() {
  return (
    <AbsoluteFill>
      <Sequence from={5} durationInFrames={10}>
        <AsyncSound />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="async-seq" width={100} height={100} fps={30} durationInFrames={30} component={Scene} />);
"##,
        )
        .unwrap();
        let bundle = crate::bundle::compile(&entry).unwrap();
        let pass = AudioPass {
            answers: KitAnswers::default(),
            props: None,
            composition: None,
            system_fonts: false,
            scale: 1.0,
            delay_timeout: DriverOptions::default().delay_timeout,
        };
        let (clips, _) = collect_audio(&bundle, pass, &Cancel::new()).expect("the pre-pass");
        assert_eq!(clips.len(), 1, "async microtask audio inside a finite Sequence must be collected");
        assert_eq!(clips[0].clip.src, "async.wav");
    }

    #[test]
    fn audio_prepass_uses_skia_text_metrics_when_layout_is_needed() {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("layout-text-audio.tsx");
        std::fs::write(
            &entry,
            r##"
import { mount, Scroll, signal, Text, View } from "nsh";
import { AbsoluteFill, Audio, Composition } from "supermotion";

function Scene() {
  const wide = signal(false);
  return (
    <AbsoluteFill>
      <Scroll style={{ width: 600, height: 200 }}>
        <View
          style={{ alignSelf: "flex-start" }}
          onLayout={({ bounds }: { bounds: { size: { width: number; height: number } } }) => {
            if (bounds.size.width > 320) wide.set(true);
          }}
        >
          <Text style={{ fontFamily: "Inter", fontSize: 40 }}>WWWWWWWWWW</Text>
        </View>
      </Scroll>
      {() => (wide() ? <Audio src="wide.wav" /> : null)}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="layout-text" width={600} height={200} fps={30} durationInFrames={8} component={Scene} />);
"##,
        )
        .unwrap();
        let bundle = crate::bundle::compile(&entry).unwrap();
        assert!(bundle_needs_layout_for_audio(&bundle), "compiled <Scroll>/onLayout triggers layout audio pre-pass");
        let pass = AudioPass {
            answers: KitAnswers::default(),
            props: None,
            composition: None,
            system_fonts: false,
            scale: 1.0,
            delay_timeout: DriverOptions::default().delay_timeout,
        };
        let (clips, _) = collect_audio(&bundle, pass, &Cancel::new()).expect("the pre-pass");
        assert_eq!(clips.len(), 1, "Skia text measurement triggers onLayout audio identically to real render");
    }

    #[test]
    fn a_static_scene3d_survives_more_than_max_descriptions_unpainted_frames_of_an_animated_sibling() {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("static-and-anim-3d.tsx");
        std::fs::write(
            &entry,
            r##"
import { mount } from "nsh";
import { AbsoluteFill, Composition, Light, Mesh, Scene3D, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill>
      <Scene3D width={64} height={64} camera={{ position: [0, 0, 4], target: [0, 0, 0] }} antialias={1} environment="none">
        <Light type="directional" position={[2, 4, 3]} intensity={1.5} />
        <Mesh geometry="box" args={[1, 1, 1]} material={{ color: "#38bdf8" }} />
      </Scene3D>
      <Scene3D width={64} height={64} camera={() => ({ position: [frame() * 0.05, 0, 4], target: [0, 0, 0] })} antialias={1} environment="none">
        <Light type="directional" position={[2, 4, 3]} intensity={1.5} />
        <Mesh geometry="sphere" args={[0.5]} material={{ color: "#f59e0b" }} />
      </Scene3D>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="two-3d" width={64} height={64} fps={30} durationInFrames={160} component={Scene} />);
"##,
        )
        .unwrap();
        let bundle = crate::bundle::compile(&entry).unwrap();
        let mut stepper = Stepper::start(
            &bundle,
            StepSetup {
                scale: 1.0,
                props: None,
                composition: None,
                motion_blur: None,
                system_fonts: false,
                decoders: DecoderKill::default(),
                gpu: None,
                gpu_views: false,
                warnings: false,
                delay_timeout: DriverOptions::default().delay_timeout,
                images: ImageStore::default(),
            },
            || false,
        )
        .expect("stepper starts");
        for frame in 0..150 {
            stepper.step(frame, false).expect("unpainted step succeeds");
        }
        let stepped = stepper.step(150, true).expect("frame 150 resolves both static and animated 3D scenes");
        let stepped = stepped.expect("a stepped frame");
        let mut resolved = 0usize;
        stepped.parts[0].0.visit(&mut |item| {
            if let DisplayItem::Image(image) = item
                && image.key.starts_with(crate::three::RESOLVED)
            {
                resolved += 1;
            }
        });
        assert_eq!(resolved, 2, "both static and animated 3D scenes resolved on frame 150");
    }

    #[test]
    fn plain_audio_composition_stays_on_fast_approx_text_audio_pass() {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("plain-audio.tsx");
        std::fs::write(
            &entry,
            r##"
import { mount, Text } from "nsh";
import { AbsoluteFill, Audio, Composition, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill>
      <Text style={{ fontSize: 20 }}>{() => String(frame())}</Text>
      <Audio src="clip.wav" />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="plain" width={100} height={100} fps={30} durationInFrames={5} component={Scene} />);
"##,
        )
        .unwrap();
        let bundle = crate::bundle::compile(&entry).unwrap();
        assert!(!bundle_needs_layout_for_audio(&bundle), "plain audio composition avoids Skia text pre-pass");
    }

    #[test]
    fn layer_and_webgpu_compositions_avoid_layout_audio_prepass() {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("layer-webgpu-audio.tsx");
        std::fs::write(
            &entry,
            r##"
import { mount, Text } from "nsh";
import { AbsoluteFill, Audio, Composition, Glass, Layer, useCurrentFrame } from "supermotion";
import { Canvas as WebGpuCanvas } from "nsh-webgpu";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill>
      <WebGpuCanvas style={{ width: 100, height: 100 }} />
      <Layer filters={{ blur: 4 }}>
        <Glass blur={12} style={{ width: 80, height: 80 }}>
          <Text style={{ fontSize: 16 }}>{() => String(frame())}</Text>
        </Glass>
      </Layer>
      <Audio src="clip.wav" />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="layer-webgpu" width={100} height={100} fps={30} durationInFrames={5} component={Scene} />);
"##,
        )
        .unwrap();
        let bundle = crate::bundle::compile(&entry).unwrap();
        assert!(
            !bundle_needs_layout_for_audio(&bundle),
            "internal Layer/WebGpuCanvas onLayout must not force Skia layout audio pre-pass"
        );
        assert!(
            !bundle_needs_clock_for_audio(&bundle),
            "internal supermotion runtime must not force slow per-frame clock audio pre-pass"
        );
    }

    #[test]
    fn direct_seek_late_frame_matches_full_render_bit_for_bit() {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("seek.tsx");
        std::fs::write(
            &entry,
            r##"
import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, Freeze, Loop, Sequence, useAnimatedFrame, useCurrentFrame } from "supermotion";

function LateAct() {
  const frame = useCurrentFrame();
  const mountedAt = frame();
  const anim = useAnimatedFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#111827" }}>
      <View
        style={{
          position: "absolute",
          left: 10 + mountedAt * 2,
          top: 20,
          width: 30,
          height: 30,
          backgroundColor: "#38bdf8",
          translate: [anim.mul(4), 0],
        }}
      />
      <Loop durationInFrames={10}>
        <View style={{ position: "absolute", left: 10, top: 60, width: 20, height: 20, backgroundColor: "#f59e0b" }}>
          <Text style={{ fontSize: 12, color: "#ffffff" }}>{() => String(frame())}</Text>
        </View>
      </Loop>
      <Freeze frame={7}>
        <View style={{ position: "absolute", left: 80, top: 60, width: 20, height: 20, backgroundColor: "#22c55e" }} />
      </Freeze>
    </AbsoluteFill>
  );
}

function Scene() {
  return (
    <AbsoluteFill>
      <Sequence from={0} durationInFrames={50}>
        <View style={{ width: 100, height: 100, backgroundColor: "#ef4444" }} />
      </Sequence>
      <Sequence from={50} durationInFrames={60}>
        <LateAct />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="seek" width={200} height={120} fps={30} durationInFrames={110} component={Scene} />);
"##,
        )
        .unwrap();
        let bundle = crate::bundle::compile(&entry).unwrap();
        assert!(bundle_can_direct_seek(&bundle), "pure declarative composition supports direct seek");

        let full_dir = dir.path().join("full");
        let mut full_job = FramesJob::new(&entry, &full_dir);
        full_job.frames = Some(FrameRange::new(0, 75).unwrap().into());
        render_frames(&full_job, |_| {}).expect("full render");

        let seek_dir = dir.path().join("seek");
        let mut seek_job = FramesJob::new(&entry, &seek_dir);
        seek_job.frames = Some(FrameRange::new(75, 75).unwrap().into());
        render_frames(&seek_job, |_| {}).expect("direct-seek range render");

        let expected = std::fs::read(full_dir.join("frame-00075.png")).expect("full frame 75");
        let actual = std::fs::read(seek_dir.join("frame-00075.png")).expect("seek frame 75");
        assert_eq!(actual, expected, "direct-seek frame 75 is bit-identical to stepping from 0");

        let still_path = dir.path().join("still75.png");
        let mut still_job = StillJob::new(&entry, &still_path);
        still_job.frame = 75;
        render_still(&still_job).expect("direct-seek still");
        let decode_rgba = |path: &Path| {
            let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
            let mut reader = decoder.read_info().unwrap();
            let mut buf = vec![0; reader.output_buffer_size().unwrap()];
            let info = reader.next_frame(&mut buf).unwrap();
            buf.truncate(info.buffer_size());
            buf
        };
        assert_eq!(
            decode_rgba(&still_path),
            decode_rgba(&full_dir.join("frame-00075.png")),
            "direct-seek still pixels match frame 75 of full render bit-for-bit"
        );

        let timer_entry = dir.path().join("timer.tsx");
        std::fs::write(
            &timer_entry,
            r##"
import { mount, View } from "nsh";
import { Composition } from "supermotion";
function Scene() { setTimeout(() => {}, 10); return <View />; }
mount(() => <Composition id="t" width={64} height={64} fps={30} durationInFrames={10} component={Scene} />);
"##,
        )
        .unwrap();
        let timer_bundle = crate::bundle::compile(&timer_entry).unwrap();
        assert!(!bundle_can_direct_seek(&timer_bundle), "user setTimeout disables direct seek");
    }

    #[test]
    fn cached_segmented_range_preserves_sequence_mount_frame() {
        if !std::process::Command::new(nsh_media::ffmpeg_binary())
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("cached-seq.tsx");
        std::fs::write(
            &entry,
            r##"
import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Sequence, useCurrentFrame } from "supermotion";

function Late() {
  const frame = useCurrentFrame();
  const mountedAt = frame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#111827" }}>
      <View style={{ position: "absolute", left: 10 + mountedAt * 4, top: 20, width: 30, height: 30, backgroundColor: "#38bdf8" }} />
    </AbsoluteFill>
  );
}

function Scene() {
  return (
    <AbsoluteFill>
      <Sequence from={50} durationInFrames={40}>
        <Late />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="cached-seq" width={160} height={96} fps={30} durationInFrames={90} component={Scene} />);
"##,
        )
        .unwrap();

        let full_hashes = dir.path().join("full.txt");
        let mut full = RenderJob::new(&entry, dir.path().join("full.mp4"));
        full.hardware = Hardware::Software;
        full.frames = Some(FrameRange::new(0, 65).unwrap().into());
        full.frame_hashes = Some(full_hashes.clone());
        render(&full, |_| {}).expect("full render");

        let cached_hashes = dir.path().join("cached.txt");
        let mut cached = RenderJob::new(&entry, dir.path().join("cached.mp4"));
        cached.hardware = Hardware::Software;
        cached.segments = Segments::Count(2);
        cached.cache = Some(dir.path().join("seg-cache"));
        cached.frames = Some(FrameRange::new(60, 65).unwrap().into());
        cached.frame_hashes = Some(cached_hashes.clone());
        render(&cached, |_| {}).expect("cached range render");

        let full_lines: Vec<String> =
            std::fs::read_to_string(&full_hashes).unwrap().lines().skip(60).map(str::to_owned).collect();
        let cached_lines: Vec<String> =
            std::fs::read_to_string(&cached_hashes).unwrap().lines().map(str::to_owned).collect();
        assert_eq!(cached_lines, full_lines, "cached segmented range matches full render bit-for-bit");
    }

    #[test]
    fn direct_seek_handles_fractional_sequence_start_and_disables_for_transition_series() {
        let dir = tempfile::tempdir().unwrap();
        let frac = dir.path().join("fractional.tsx");
        std::fs::write(
            &frac,
            r##"
import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Sequence, useCurrentFrame } from "supermotion";

function Late() {
  const frame = useCurrentFrame();
  const mountedAt = frame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#111827" }}>
      <View style={{ position: "absolute", left: 10 + Math.round(mountedAt * 8), top: 20, width: 20, height: 20, backgroundColor: "#22c55e" }} />
    </AbsoluteFill>
  );
}

function Scene() {
  return (
    <AbsoluteFill>
      <Sequence from={10.5} durationInFrames={20}>
        <Late />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="frac" width={160} height={80} fps={30} durationInFrames={35} component={Scene} />);
"##,
        )
        .unwrap();

        let full_dir = dir.path().join("full");
        let mut full_job = FramesJob::new(&frac, &full_dir);
        full_job.frames = Some(FrameRange::new(0, 20).unwrap().into());
        render_frames(&full_job, |_| {}).expect("full render");

        let seek_dir = dir.path().join("seek");
        let mut seek_job = FramesJob::new(&frac, &seek_dir);
        seek_job.frames = Some(FrameRange::new(20, 20).unwrap().into());
        render_frames(&seek_job, |_| {}).expect("seek render");

        assert_eq!(
            std::fs::read(seek_dir.join("frame-00020.png")).unwrap(),
            std::fs::read(full_dir.join("frame-00020.png")).unwrap(),
            "fractional Sequence from={{10.5}} mounts at frame 11 during direct seek"
        );

        let trans = dir.path().join("trans.tsx");
        std::fs::write(
            &trans,
            r##"
import { mount, View } from "nsh";
import { AbsoluteFill, Composition, linearTiming, transitionSeries } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill>
      {transitionSeries([
        { durationInFrames: 10, component: () => <View style={{ width: 64, height: 64, backgroundColor: "#ff0000" }} /> },
        { type: "fade", timing: linearTiming({ durationInFrames: 4 }) },
        { durationInFrames: 10, component: () => <View style={{ width: 64, height: 64, backgroundColor: "#0000ff" }} /> },
      ])}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="trans" width={64} height={64} fps={30} durationInFrames={16} component={Scene} />);
"##,
        )
        .unwrap();
        let trans_bundle = crate::bundle::compile(&trans).unwrap();
        assert!(!bundle_can_direct_seek(&trans_bundle), "transitionSeries disables direct seek");
    }

    #[test]
    fn direct_seek_disabled_for_stateful_effect_and_async_apis() {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("effect-state.tsx");
        std::fs::write(
            &entry,
            r##"
import { effect, mount, signal, untracked, View } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  const seen = signal(0);
  effect(() => {
    frame();
    seen.set(untracked(seen) + 1);
  });
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ position: "absolute", left: seen() * 4, top: 10, width: 20, height: 20, backgroundColor: "#ffffff" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="eff" width={160} height={60} fps={30} durationInFrames={30} component={Scene} />);
"##,
        )
        .unwrap();
        let bundle = crate::bundle::compile(&entry).unwrap();
        assert!(!bundle_can_direct_seek(&bundle), "user effect() disables direct seek");

        let full_dir = dir.path().join("full");
        let mut full_job = FramesJob::new(&entry, &full_dir);
        full_job.frames = Some(FrameRange::new(0, 15).unwrap().into());
        render_frames(&full_job, |_| {}).expect("full render");

        let seek_dir = dir.path().join("seek");
        let mut seek_job = FramesJob::new(&entry, &seek_dir);
        seek_job.frames = Some(FrameRange::new(15, 15).unwrap().into());
        render_frames(&seek_job, |_| {}).expect("range render");

        assert_eq!(
            std::fs::read(seek_dir.join("frame-00015.png")).unwrap(),
            std::fs::read(full_dir.join("frame-00015.png")).unwrap(),
            "stateful effect() composition matches full render bit-for-bit"
        );
    }

    #[test]
    fn user_region_scanner_handles_embedded_endregion_and_user_supermotion_subdir() {
        assert!(
            !crate::bundle::is_internal_module_path("supermotion/app.tsx"),
            "arbitrary user files under supermotion/ are not internal runtime modules"
        );
        let dir = tempfile::tempdir().unwrap();
        let subdir = dir.path().join("supermotion");
        std::fs::create_dir_all(&subdir).unwrap();
        let nested = subdir.join("app.tsx");
        std::fs::write(
            &nested,
            r##"
import { mount, View } from "nsh";
import { AbsoluteFill, Audio, Composition } from "supermotion";

const marker = `
//#endregion
`;

function Scene() {
  setTimeout(() => {}, 10);
  return (
    <AbsoluteFill>
      <View onLayout={() => { void marker; }} style={{ width: 64, height: 64 }} />
      <Audio src="clip.wav" />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="nested" width={64} height={64} fps={30} durationInFrames={5} component={Scene} />);
"##,
        )
        .unwrap();
        let bundle = crate::bundle::compile(&nested).unwrap();
        assert!(bundle_needs_layout_for_audio(&bundle), "user file inside supermotion/ dir is still scanned");
        assert!(!bundle_can_direct_seek(&bundle), "embedded //#endregion line cannot disable scanning");
    }

    #[test]
    fn audio_prepass_collects_looped_video_audio_inside_finite_sequence() {
        let dir = tempfile::tempdir().unwrap();
        let clip = dir.path().join("loop.mp4");
        let ok = std::process::Command::new(nsh_media::ffmpeg_binary())
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=red:s=64x64:r=30:d=0.5",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:duration=0.5",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
            ])
            .arg(&clip)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return;
        }
        let entry = dir.path().join("video-loop-seq.tsx");
        std::fs::write(
            &entry,
            r##"
import { mount } from "nsh";
import { AbsoluteFill, Composition, Sequence, Video } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill>
      <Sequence from={50} durationInFrames={100}>
        <Video src="loop.mp4" loop />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="vloop" width={64} height={64} fps={30} durationInFrames={300} component={Scene} />);
"##,
        )
        .unwrap();
        let bundle = crate::bundle::compile(&entry).unwrap();
        let pass = AudioPass {
            answers: KitAnswers::default(),
            props: None,
            composition: None,
            system_fonts: false,
            scale: 1.0,
            delay_timeout: DriverOptions::default().delay_timeout,
        };
        let (clips, _) = collect_audio(&bundle, pass, &Cancel::new()).expect("audio pre-pass");
        assert!(!clips.is_empty(), "looped <Video> inside finite <Sequence> must collect its audio clips");
    }

    #[test]
    fn invalid_3d_scene_preserves_err_motion_invalid_code_and_nan_light_angle_fails_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let bad_tone = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/look.tsx");
        let mut job = StillJob::new(&bad_tone, dir.path().join("bad-tone.png"));
        job.props = Some(json!({ "toneMapping": "filmic" }));
        let error = render_still(&job).expect_err("unknown tone mapping fails");
        assert_eq!(error.code(), crate::error::code::INVALID, "{error}");

        let bad_angle = dir.path().join("bad-angle.tsx");
        std::fs::write(
            &bad_angle,
            r##"
import { mount } from "nsh";
import { Composition, Light, Mesh, Scene3D } from "supermotion";

function Scene() {
  return (
    <Scene3D width={64} height={64} camera={{ position: [0, 0, 4], target: [0, 0, 0] }} antialias={1} environment="none">
      <Light type="spot" angle={Number.NaN} position={[0, 3, 2]} />
      <Mesh geometry="box" args={[1, 1, 1]} />
    </Scene3D>
  );
}

mount(() => <Composition id="bad-angle" width={64} height={64} fps={30} durationInFrames={1} component={Scene} />);
"##,
        )
        .unwrap();
        let angle_err = render_still(&StillJob::new(&bad_angle, dir.path().join("bad-angle.png")))
            .expect_err("NaN light angle fails cleanly");
        assert!(angle_err.to_string().contains("Light") && angle_err.to_string().contains("angle"), "{angle_err}");
    }
}
