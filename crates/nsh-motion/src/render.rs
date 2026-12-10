//! The render pipeline: one engine steps a composition and turns its mount
//! batches into display lists; N painter threads rasterize them with Skia into
//! straight RGBA; a pump reorders the frames, repeats held ones, and writes
//! them to ffmpeg through `nsh_media::OrderedWriter`.
//!
//! Painting never feeds back into the engine, so the worker count cannot change
//! a pixel: a frame is a pure function of its display list.

use std::{
    collections::{BTreeMap, HashSet},
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

use nsh_core::{Points, Size};
use nsh_media::{
    AudioInput, Codec, EncoderConfig, FfmpegEncoder, FfmpegProcess, Fps, Frame, FrameSender, FrameSize, Hardware,
    ImageSequence, OrderedWriter, WRITER_STOPPED,
};
use nsh_render::{FontRegistry, Painter, SkiaTextEngine};
use nsh_scene::{DisplayItem, DisplayList, Scene};
use serde_json::Value;

use crate::{Driver, DriverOptions, Error, bundle::Bundle, bundle::compile, driver::CompositionMeta};

/// The largest accepted painter count; beyond this the queue and buffer
/// allocations dwarf anything a render can use.
const MAX_CONCURRENCY: usize = 256;

/// The engine error a painter sees when no paint worker is left to take tasks.
const PAINTERS_STOPPED: &str = "the paint workers stopped";

/// A painter's send into a pump that stopped; the pump itself records the cause.
const PUMP_STOPPED: &str = "the frame pump stopped";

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
    /// The partial video this process has opened. Only this file may be removed by a second Ctrl-C.
    partial: Mutex<Option<PathBuf>>,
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

    /// Removes the partial video that a render has open right now, if there is one.
    pub fn discard_partial(&self) {
        let path = self.partial_slot().take();
        if let Some(path) = path {
            // Best effort: the file may be gone already.
            let _ = std::fs::remove_file(path);
        }
    }

    fn partial_slot(&self) -> MutexGuard<'_, Option<PathBuf>> {
        self.0.partial.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn open_partial(&self, path: PathBuf) {
        *self.partial_slot() = Some(path);
    }

    fn close_partial(&self) {
        *self.partial_slot() = None;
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
    /// Render only these frames; `None` renders the whole composition.
    pub frames: Option<FrameRange>,
    /// Painter threads; `None` uses `min(4, cores)`.
    pub concurrency: Option<usize>,
    /// Device pixels per point: `0.5` renders a half-resolution preview.
    pub scale: f32,
    /// A JSON object merged over the composition's `defaultProps`.
    pub props: Option<Value>,
    /// Write a blake3 hash of every frame's RGBA to this file.
    pub frame_hashes: Option<PathBuf>,
    /// Fall back to the system's installed fonts after the registered and bundled ones. Renders then
    /// depend on the fonts of the machine they run on.
    pub system_fonts: bool,
    /// Stops the render between frames; a cancelled video render leaves no output file.
    pub cancel: Cancel,
}

impl RenderJob {
    /// An H.264 job at full scale with the default painters.
    pub fn new(entry: impl Into<PathBuf>, output: impl Into<PathBuf>) -> Self {
        Self {
            entry: entry.into(),
            composition: None,
            output: output.into(),
            codec: Codec::H264,
            crf: None,
            bitrate: None,
            hardware: Hardware::Auto,
            frames: None,
            concurrency: None,
            scale: 1.0,
            props: None,
            frame_hashes: None,
            system_fonts: false,
            cancel: Cancel::new(),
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

/// One frame to PNG.
#[derive(Clone, Debug)]
pub struct StillJob {
    pub entry: PathBuf,
    pub composition: Option<String>,
    pub output: PathBuf,
    /// The composition frame to render.
    pub frame: u32,
    pub scale: f32,
    pub props: Option<Value>,
    /// Fall back to the system's installed fonts after the registered and bundled ones. Renders then
    /// depend on the fonts of the machine they run on.
    pub system_fonts: bool,
    /// Stops the render between frames.
    pub cancel: Cancel,
}

impl StillJob {
    pub fn new(entry: impl Into<PathBuf>, output: impl Into<PathBuf>) -> Self {
        Self {
            entry: entry.into(),
            composition: None,
            output: output.into(),
            frame: 0,
            scale: 1.0,
            props: None,
            system_fonts: false,
            cancel: Cancel::new(),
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
    pub frames: Option<FrameRange>,
    pub concurrency: Option<usize>,
    pub scale: f32,
    pub props: Option<Value>,
    /// Fall back to the system's installed fonts after the registered and bundled ones. Renders then
    /// depend on the fonts of the machine they run on.
    pub system_fonts: bool,
    /// Stops the render between frames; PNGs already written are kept.
    pub cancel: Cancel,
}

impl FramesJob {
    pub fn new(entry: impl Into<PathBuf>, output: impl Into<PathBuf>) -> Self {
        Self {
            entry: entry.into(),
            composition: None,
            output: output.into(),
            frames: None,
            concurrency: None,
            scale: 1.0,
            props: None,
            system_fonts: false,
            cancel: Cancel::new(),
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
    let started = Instant::now();
    let config = RunConfig {
        entry: job.entry.clone(),
        composition: job.composition.clone(),
        scale: job.scale,
        props: job.props.clone(),
        frames: job.frames,
        concurrency: job.concurrency,
        frame_hashes: job.frame_hashes.clone(),
        system_fonts: job.system_fonts,
        cancel: job.cancel.clone(),
        mode: Mode::Video {
            output: job.output.clone(),
            codec: job.codec,
            crf: job.crf,
            bitrate: job.bitrate,
            hardware: job.hardware,
        },
    };
    let (outcome, painted, deduped) = spawn(config, progress)?;
    let elapsed = started.elapsed();
    Ok(RenderSummary {
        frames: outcome.frames,
        painted,
        deduped,
        elapsed,
        fps: f64::from(outcome.frames) / elapsed.as_secs_f64().max(f64::EPSILON),
        output: outcome.output,
    })
}

/// Renders one composition frame to a PNG.
pub fn render_still(job: &StillJob) -> Result<StillSummary, Error> {
    let started = Instant::now();
    let config = RunConfig {
        entry: job.entry.clone(),
        composition: job.composition.clone(),
        scale: job.scale,
        props: job.props.clone(),
        frames: Some(FrameRange { start: job.frame, end: job.frame }),
        concurrency: Some(1),
        frame_hashes: None,
        system_fonts: job.system_fonts,
        cancel: job.cancel.clone(),
        mode: Mode::Png { path: job.output.clone() },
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
        props: job.props.clone(),
        frames: job.frames,
        concurrency: job.concurrency,
        frame_hashes: None,
        system_fonts: job.system_fonts,
        cancel: job.cancel.clone(),
        mode: Mode::PngSequence { dir: job.output.clone() },
    };
    let (outcome, _, _) = spawn(config, progress)?;
    Ok(FramesSummary { frames: outcome.frames, dir: job.output.clone(), elapsed: started.elapsed() })
}

/// The compositions a TSX entry registers, without selecting one.
pub fn compositions(entry: &Path) -> Result<Vec<CompositionMeta>, Error> {
    let bundle = compile(entry)?;
    let viewport = Size::new(Points(1920.0), Points(1080.0));
    let driver = Driver::start(&bundle, viewport, 1.0, nsh_core::ApproxTextEngine)?;
    Ok(driver.compositions())
}

#[derive(Clone, Debug)]
struct RunConfig {
    entry: PathBuf,
    composition: Option<String>,
    scale: f32,
    props: Option<Value>,
    frames: Option<FrameRange>,
    concurrency: Option<usize>,
    frame_hashes: Option<PathBuf>,
    system_fonts: bool,
    cancel: Cancel,
    mode: Mode,
}

#[derive(Clone, Debug)]
enum Mode {
    Video { output: PathBuf, codec: Codec, crf: Option<u8>, bitrate: Option<u64>, hardware: Hardware },
    PngSequence { dir: PathBuf },
    Png { path: PathBuf },
}

struct RunOutcome {
    output: PathBuf,
    frames: u32,
    width: u32,
    height: u32,
}

#[derive(Debug)]
enum Event {
    /// The encoder's kill handle, sent once ffmpeg has started.
    Ffmpeg(FfmpegProcess),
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

/// The first real failure a paint or pump thread records. The engine's "paint
/// workers stopped" is a consequence of it, so it gives way when this is set.
type FailureSlot = Arc<Mutex<Option<Error>>>;

fn record_failure(slot: &FailureSlot, error: Error) {
    let mut failure = slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if failure.is_none() {
        *failure = Some(error);
    }
}

/// One unit of painter work.
enum Task {
    Paint { index: u32, list: DisplayList },
    Duplicate { index: u32 },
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
    /// Write `frame-00000.png` and so on.
    PngSequence(ImageSequence),
    /// Write one PNG.
    Png(PathBuf),
}

impl Sink {
    fn store(&self, index: u32, frame: Frame, events: &Sender<Event>) -> Result<(), Error> {
        match self {
            Self::Pump(sender) => sender
                .send(FrameJob { index, kind: FrameKind::Paint(frame) })
                .map_err(|_| Error::Media(nsh_media::MediaError::Writer(PUMP_STOPPED.into()))),
            Self::PngSequence(sequence) => {
                sequence.write(u64::from(index), &frame)?;
                let _ = events.send(Event::Wrote { duplicate: false });
                Ok(())
            }
            Self::Png(path) => {
                nsh_media::write_png(path, &frame)?;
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

fn spawn(
    config: RunConfig,
    mut progress: impl FnMut(Progress) + Send + 'static,
) -> Result<(RunOutcome, u32, u32), Error> {
    let hash_path = config.frame_hashes.clone();
    let cancel = config.cancel.clone();
    let (events, received) = mpsc::channel();
    let handle = thread::Builder::new()
        .name("nsh-motion-engine".into())
        .spawn(move || run(config, events))
        .map_err(|error| Error::io("spawning the render thread", error))?;

    let mut state = Progress::default();
    let mut hashes: BTreeMap<u32, [u8; 32]> = BTreeMap::new();
    // The caller is the one thread that is free while a stalled pipeline holds the others, so it runs
    // the cancel clock: CANCEL_GRACE after a cancel it kills ffmpeg, which ends a write blocked on it.
    let mut ffmpeg: Option<FfmpegProcess> = None;
    let mut cancelled_at: Option<Instant> = None;
    loop {
        let event = match received.recv_timeout(CANCEL_POLL) {
            Ok(event) => Some(event),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let mut changed = false;
        match event {
            Some(Event::Ffmpeg(process)) => ffmpeg = Some(process),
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
        if cancelled_at.is_some_and(|at| at.elapsed() >= CANCEL_GRACE)
            && let Some(process) = ffmpeg.take()
        {
            process.kill();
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
    let video = matches!(config.mode, Mode::Video { .. });
    let output = match &config.mode {
        Mode::Video { output, .. } => output.clone(),
        Mode::PngSequence { dir } => dir.clone(),
        Mode::Png { path } => path.clone(),
    };

    let bundle = compile(&config.entry)?;
    let audio = if video { collect_audio(&bundle, &config)? } else { Vec::new() };

    let viewport = Size::new(Points(1920.0), Points(1080.0));
    // The engine registers fonts into this registry and every painter reads it, so text is laid out and
    // painted with the same fonts.
    let fonts = Arc::new(FontRegistry::new(config.system_fonts));
    let mut driver = Driver::start_with(
        &bundle,
        viewport,
        config.scale,
        SkiaTextEngine::with_fonts(fonts.clone()),
        DriverOptions { track_animations: false, ..DriverOptions::default() },
    )?;
    if let Some(props) = &config.props {
        driver.set_props(props.clone())?;
    }
    let meta = driver.select(config.composition.as_deref())?;
    let range = resolve_range(config.frames, &meta)?;
    let width = ((meta.width as f32) * config.scale).round().max(1.0) as u32;
    let height = ((meta.height as f32) * config.scale).round().max(1.0) as u32;
    let size = FrameSize::new(width, height);

    let failures: FailureSlot = Arc::default();
    let mut pump = None;
    let mut partial: Option<PartialVideo> = None;
    let sink = match &config.mode {
        Mode::Video { output, codec, crf, bitrate, hardware } => {
            let fps = fps_from_f64(meta.fps)?;
            check_output(output)?;
            // Reserved before the encoder is configured, so any later failure removes the reserved file.
            let temp = partial_path(output)
                .map_err(|error| Error::io(format!("reserving a partial video next to {}", output.display()), error))?;
            partial = Some(PartialVideo { path: temp.clone(), cancel: config.cancel.clone(), keep: false });
            let mut encoder = EncoderConfig::new(temp.clone(), size, fps, u64::from(range.count()), *codec);
            if let Some(crf) = crf {
                encoder.crf = Some(*crf);
            }
            if let Some(bitrate) = bitrate {
                encoder.bitrate = Some(*bitrate);
            }
            encoder.hardware = *hardware;
            let range_start_s = f64::from(range.start) / meta.fps;
            let range_duration_s = f64::from(range.count()) / meta.fps;
            encoder.audio = audio_inputs(&audio, bundle.asset_root(), range_start_s, range_duration_s)?;
            encoder.validate().map_err(Error::Media)?;
            let spawned = FfmpegEncoder::spawn(encoder)?;
            // ffmpeg has started on the partial file: a second Ctrl-C may now remove it.
            config.cancel.open_partial(temp);
            let _ = events.send(Event::Ffmpeg(spawned.process()));
            let writer = OrderedWriter::new(spawned, 4)?;
            let (job_sender, jobs) = mpsc::sync_channel(concurrency * 2);
            let pump_events = events.clone();
            let hashes = config.frame_hashes.is_some();
            let first = range.start;
            let total = range.count();
            let pump_cancel = config.cancel.clone();
            let pump_failures = failures.clone();
            pump = Some(
                thread::Builder::new()
                    .name("nsh-motion-pump".into())
                    .spawn(move || {
                        if let Err(error) = pump_frames(writer, jobs, hashes, first, total, pump_events, pump_cancel) {
                            record_failure(&pump_failures, error);
                        }
                    })
                    .map_err(|error| Error::io("spawning the frame pump thread", error))?,
            );
            Sink::Pump(job_sender)
        }
        Mode::PngSequence { dir } => Sink::PngSequence(ImageSequence::png(dir.clone())),
        Mode::Png { path } => Sink::Png(path.clone()),
    };

    let (work_sender, work) = mpsc::sync_channel::<Task>(concurrency * 2);
    let work = Arc::new(Mutex::new(work));
    let asset_root = bundle.asset_root().to_path_buf();
    let mut painters = Vec::with_capacity(concurrency);
    for index in 0..concurrency {
        let sink = sink.clone();
        let work = work.clone();
        let events = events.clone();
        let root = asset_root.clone();
        let painter_fonts = fonts.clone();
        let failures = failures.clone();
        let handle = thread::Builder::new()
            .name(format!("nsh-motion-paint-{index}"))
            .spawn(move || {
                if let Err(error) = paint(sink, work, events, root, painter_fonts) {
                    record_failure(&failures, error);
                }
            })
            .map_err(|error| Error::io("spawning a paint thread", error))?;
        painters.push(handle);
    }
    // The painters own the only receiver; once the last one exits, a send fails
    // instead of blocking forever on a queue no one drains.
    drop(work);

    // Images arrive as bytes in the mount batch and decode synchronously, so
    // there is nothing asynchronous to wait on; the hook reports whether the
    // preload of the last list stayed clean, and a broken image fails the render
    // where the list is built.
    let ready = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let ready_flag = ready.clone();
    driver.set_ready_hook(move || ready_flag.load(std::sync::atomic::Ordering::Relaxed));

    let mut scene = Scene::new(meta.size(), config.scale);
    let mut preloader = Painter::new();
    preloader.set_asset_root(Some(asset_root));
    let mut seen_images: HashSet<Arc<str>> = HashSet::new();
    let mut last_painted: Option<([u8; 32], u32)> = None;

    let stepped = (|| -> Result<(), Error> {
        for frame in 0..=range.end {
            if config.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            let output = driver.step(frame)?;
            for batch in &output.batches {
                scene.apply(batch);
            }
            let finished = scene.tick(meta.time(frame));
            driver.report_finished(finished)?;
            if frame < range.start {
                continue;
            }
            let mut list = scene.display_list();
            list.set_fonts(fonts.version());
            if has_new_image(&list, &mut seen_images)
                && let Some(error) = preloader.preload(&list).into_iter().next()
            {
                ready.store(false, std::sync::atomic::Ordering::Relaxed);
                return Err(Error::Render(error));
            }
            let hash = list.hash();
            // Every PNG frame is its own file, so only a video can repeat a held frame.
            let duplicate = video && last_painted.is_some_and(|(previous, _)| previous == hash);
            let task = if duplicate {
                Task::Duplicate { index: frame }
            } else {
                if video {
                    last_painted = Some((hash, frame));
                }
                Task::Paint { index: frame, list }
            };
            work_sender.send(task).map_err(|_| Error::engine(PAINTERS_STOPPED))?;
            let _ = events.send(Event::Stepped { frame, total: range.count() });
        }
        Ok(())
    })();

    drop(work_sender);
    for handle in painters {
        if handle.join().is_err() {
            record_failure(&failures, Error::engine("a paint thread panicked"));
        }
    }
    drop(sink);
    if let Some(pump) = pump
        && pump.join().is_err()
    {
        record_failure(&failures, Error::engine("the frame pump panicked"));
    }
    let worker_failure = failures.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
    let failure = match stepped.err() {
        // A cancel stops the pipeline on purpose, so what the workers report afterwards is a consequence.
        Some(Error::Cancelled) => Some(Error::Cancelled),
        // The painters stop because a sink or Skia call failed first.
        Some(Error::Engine(message)) if message == PAINTERS_STOPPED => worker_failure.or(Some(Error::Engine(message))),
        Some(error) => Some(error),
        None => worker_failure,
    };
    if let Some(error) = failure {
        // A cancelled render reports the cancel; the errors its stages raise while stopping are its consequence.
        return Err(if config.cancel.is_cancelled() { Error::Cancelled } else { error });
    }
    if let Some(mut guard) = partial.take() {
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
    Ok(RunOutcome { output, frames: range.count(), width, height })
}

fn paint(
    sink: Sink,
    work: Arc<Mutex<Receiver<Task>>>,
    events: Sender<Event>,
    asset_root: PathBuf,
    fonts: Arc<FontRegistry>,
) -> Result<(), Error> {
    let mut painter = Painter::new();
    painter.set_asset_root(Some(asset_root));
    painter.set_font_registry(fonts);
    loop {
        let task = {
            let receiver = work.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            receiver.recv()
        };
        let outcome = match task {
            Ok(Task::Paint { index, list }) => {
                let width = list.size().width.round().max(1.0) as u32;
                let height = list.size().height.round().max(1.0) as u32;
                let mut buffer = vec![0u8; width as usize * height as usize * 4];
                painter.paint(&list, &mut buffer)?;
                let frame = Frame::new(FrameSize::new(width, height), buffer)?;
                sink.store(index, frame, &events)
            }
            Ok(Task::Duplicate { index }) => sink.duplicate(index),
            Err(_) => return Ok(()),
        };
        if let Err(error) = outcome {
            // The pump records its own failure before the render ends; a painter
            // that sees the closed channel would only report the consequence.
            return if writer_stopped(&error, PUMP_STOPPED) { Ok(()) } else { Err(error) };
        }
    }
}

/// The video file a render is writing. It is removed unless the render renamed it into place.
struct PartialVideo {
    path: PathBuf,
    cancel: Cancel,
    keep: bool,
}

impl Drop for PartialVideo {
    fn drop(&mut self) {
        if !self.keep {
            // Best effort: the file may be gone already, or Windows may still hold it.
            let _ = std::fs::remove_file(&self.path);
        }
        self.cancel.close_partial();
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
) -> Result<(), Error> {
    let sender = writer.sender();
    // Ok(true) when every frame of the range was written.
    let result = (|| -> Result<bool, Error> {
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
                        if let Some((index, previous)) = held.take() {
                            write_frame(&sender, hashes, &events, first, index, previous, false)?;
                        }
                        held = Some((next, frame));
                        held_pixels = None;
                    }
                    FrameKind::Duplicate => {
                        if let Some((index, frame)) = held.take() {
                            let copy = frame.clone();
                            write_frame(&sender, hashes, &events, first, index, frame, false)?;
                            write_frame(&sender, hashes, &events, first, next, copy.clone(), true)?;
                            held_pixels = Some(copy);
                        } else if let Some(pixels) = held_pixels.as_ref() {
                            write_frame(&sender, hashes, &events, first, next, pixels.clone(), true)?;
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
            write_frame(&sender, hashes, &events, first, index, frame, false)?;
        }
        Ok(next.saturating_sub(first) == total)
    })();
    drop(sender);
    if matches!(result, Ok(false)) && cancel.is_cancelled() {
        // The stop is the cause; ffmpeg's exit status after a cut stream is not an error to report.
        let _ = writer.abort(CANCEL_GRACE);
        return Err(Error::Cancelled);
    }
    // Finish even after an error: when ffmpeg died, its stderr names the cause,
    // while the pump only sees a closed writer channel.
    let finished = writer.finish().map_err(Error::Media);
    match (result, finished) {
        (Err(error), Err(finish)) if writer_stopped(&error, WRITER_STOPPED) => Err(finish),
        (Err(error), _) => Err(error),
        (Ok(_), finished) => finished.map(|_| ()),
    }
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
) -> Result<(), Error> {
    // The encoder counts output frames from 0; the hash and the events keep the
    // composition's frame numbers. Report only frames the writer accepted.
    let digest = hashes.then(|| *blake3::hash(frame.data()).as_bytes());
    sender.send(u64::from(index - first), frame).map_err(Error::Media)?;
    if let Some(digest) = digest {
        let _ = events.send(Event::Hash { index, digest });
    }
    let _ = events.send(Event::Wrote { duplicate });
    Ok(())
}

/// The audio pre-pass: registers every `<Audio>` the composition mounts over
/// its whole duration, then drops the engine. Audio must be known before ffmpeg
/// starts, and a clip inside a `<Sequence>` only posts when that sequence shows.
fn collect_audio(bundle: &Bundle, config: &RunConfig) -> Result<Vec<crate::AudioClip>, Error> {
    let viewport = Size::new(Points(1920.0), Points(1080.0));
    // Its own registry: the fonts an app registers must not be in place before frame 0, and the
    // pre-pass lays text out without showing it, so it does not repeat the warnings.
    let fonts = Arc::new(FontRegistry::new(config.system_fonts));
    let engine = SkiaTextEngine::with_fonts(fonts).warnings(false);
    let mut driver = Driver::start(bundle, viewport, 1.0, engine)?;
    if let Some(props) = &config.props {
        driver.set_props(props.clone())?;
    }
    let meta = driver.select(config.composition.as_deref())?;
    for frame in 0..meta.duration_in_frames {
        if config.cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        driver.step(frame)?;
    }
    Ok(driver.audio_clips())
}

fn audio_inputs(
    clips: &[crate::AudioClip],
    asset_root: &Path,
    range_start_s: f64,
    range_duration_s: f64,
) -> Result<Vec<AudioInput>, Error> {
    let mut inputs = Vec::with_capacity(clips.len());
    for clip in clips {
        // Source seconds where this clip stops: its own trim, or its sequence's end.
        let source_start = clip.trim_start_s.max(0.0);
        let source_end = match (clip.trim_end_s, clip.end_s) {
            (Some(trim), Some(end)) => Some(trim.min(source_start + (end - clip.start_s).max(0.0))),
            (Some(trim), None) => Some(trim),
            (None, Some(end)) => Some(source_start + (end - clip.start_s).max(0.0)),
            (None, None) => None,
        };
        // The output starts at range_start_s, so every clip moves back by it.
        let mut start_s = clip.start_s - range_start_s;
        let mut trim_start_s = source_start;
        if clip.end_s.is_some_and(|end| end <= range_start_s) || start_s >= range_duration_s {
            continue;
        }
        if start_s < 0.0 {
            trim_start_s -= start_s;
            start_s = 0.0;
        }
        if source_end.is_some_and(|end| end <= trim_start_s) {
            continue;
        }
        let mut input = AudioInput::new(resolve_audio(&clip.src, asset_root)?);
        input.start_s = start_s;
        input.trim_start_s = trim_start_s;
        input.trim_end_s = source_end;
        input.volume = clip.volume.clamp(0.0, 1.0);
        inputs.push(input);
    }
    Ok(inputs)
}

fn resolve_audio(src: &str, asset_root: &Path) -> Result<PathBuf, Error> {
    if src.starts_with("http://") || src.starts_with("https://") {
        return Err(Error::invalid(format!("audio {src:?} is a URL: a headless render only muxes local files")));
    }
    if src.starts_with("data:") {
        return Err(Error::invalid("audio data URIs are not supported yet: use a file path or an asset import"));
    }
    let path = if let Some(rest) = src.strip_prefix("asset:/") {
        asset_root.join(rest)
    } else if Path::new(src).is_absolute() {
        PathBuf::from(src)
    } else {
        asset_root.join(src)
    };
    // Bundle paths are canonical, which on Windows means \\?\ prefixed; ffmpeg is handed the plain form.
    let path = strip_verbatim(path);
    let metadata =
        std::fs::metadata(&path).map_err(|error| Error::io(format!("reading audio {}", path.display()), error))?;
    if !metadata.is_file() {
        return Err(Error::invalid(format!("audio {} is not a file", path.display())));
    }
    Ok(path)
}

/// The path without the \\?\ prefix that `std::fs::canonicalize` adds on Windows.
fn strip_verbatim(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(verbatim_text) {
        Some(text) => PathBuf::from(text),
        None => path,
    }
}

fn verbatim_text(text: &str) -> Option<String> {
    match text.strip_prefix(r"\\?\UNC\") {
        Some(unc) => Some(format!(r"\\{unc}")),
        None => text.strip_prefix(r"\\?\").map(str::to_owned),
    }
}

fn resolve_range(frames: Option<FrameRange>, meta: &CompositionMeta) -> Result<FrameRange, Error> {
    let range = frames.unwrap_or(FrameRange { start: 0, end: meta.duration_in_frames.saturating_sub(1) });
    if range.end >= meta.duration_in_frames {
        return Err(Error::invalid(format!(
            "frame range {}-{} is outside the composition's {} frames",
            range.start, range.end, meta.duration_in_frames
        )));
    }
    Ok(range)
}

fn default_concurrency() -> usize {
    thread::available_parallelism().map(|cores| cores.get()).unwrap_or(1).clamp(1, 4)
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
    for item in list.items() {
        match item {
            DisplayItem::Image(image) => new |= seen.insert(image.key.clone()),
            DisplayItem::Canvas(canvas) => {
                for image in canvas.drawing.images() {
                    new |= seen.insert(image.uri.clone());
                }
            }
            _ => {}
        }
    }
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
    use super::*;

    #[test]
    fn frame_rates_become_exact_rationals() {
        assert_eq!(fps_from_f64(30.0).unwrap().as_arg(), "30/1");
        assert_eq!(fps_from_f64(23.976).unwrap().as_arg(), "24000/1001");
        assert_eq!(fps_from_f64(29.97).unwrap().as_arg(), "30000/1001");
        assert_eq!(fps_from_f64(12.5).unwrap().as_arg(), "12500/1000");
        assert!(fps_from_f64(0.0).is_err());
        assert!(fps_from_f64(f64::NAN).is_err());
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
        };

        // A clip that began before the range starts at once, mid-source.
        let shifted = audio_inputs(&[clip(1.0, Some(2.0), 0.25, Some(1.25))], dir.path(), 1.5, 1.0).unwrap();
        assert_eq!(shifted.len(), 1);
        assert_eq!(shifted[0].start_s, 0.0);
        assert_eq!(shifted[0].trim_start_s, 0.75);
        assert_eq!(shifted[0].trim_end_s, Some(1.25));

        // A clip wholly inside the range keeps its trim and shifts its start.
        let inside = audio_inputs(&[clip(2.0, Some(2.5), 0.25, None)], dir.path(), 1.5, 1.0).unwrap();
        assert_eq!(inside.len(), 1);
        assert_eq!(inside[0].start_s, 0.5);
        assert_eq!(inside[0].trim_start_s, 0.25);
        assert_eq!(inside[0].trim_end_s, Some(0.75));

        // Clips that end before the range or start after it are not muxed.
        let outside = audio_inputs(
            &[clip(0.0, Some(1.0), 0.0, None), clip(3.0, Some(4.0), 0.0, None), clip(4.0, None, 0.0, None)],
            dir.path(),
            1.5,
            1.0,
        )
        .unwrap();
        assert!(outside.is_empty(), "{outside:?}");
    }

    #[test]
    fn a_painter_treats_a_stopped_pump_as_a_consequence() {
        let (pump, jobs) = mpsc::sync_channel(1);
        drop(jobs);
        let (work, tasks) = mpsc::sync_channel(1);
        work.send(Task::Duplicate { index: 3 }).unwrap();
        drop(work);
        let (events, _received) = mpsc::channel();
        let fonts = Arc::new(FontRegistry::new(false));
        let result = paint(Sink::Pump(pump), Arc::new(Mutex::new(tasks)), events, PathBuf::new(), fonts);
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
}
