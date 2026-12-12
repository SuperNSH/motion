//! The frame driver: one `LocalEngine` on a manual clock, stepped frame by
//! frame, delivering the frame index through the host channel and collecting
//! the mount batches each frame commits.
//!
//! The loop follows G1 §4.2: advance the clock to the frame's time (`k / fps`
//! from an epoch that a gate moving the clock re-anchors once), run the
//! display frame, deliver `nsh-motion:frame`, settle until the engine is idle,
//! apply the batches to an `Animator` mirror and tick it at `t_k`, then report
//! the animations that finished so JS promises resolve.

use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use nsh_core::{
    Color, Edges, EventKind, EventPayload, JsonValue, MountBatch, Point, Points, Size, TextEngine,
    animation::{Animator, Finished},
    platform::{ColorScheme, Locale, TimeZone},
    time::Clock,
};
use nsh_engine::{EngineConfig, EngineControl, EnvironmentPins, HostChannel, LocalEngine, MountSink};
use serde_json::{Value, json};

use crate::{assets::AssetResolver, bundle::Bundle, error::Error, kit::Kit};

/// The host events the authoring module listens to.
pub const FRAME_EVENT: &str = "nsh-motion:frame";
pub const SELECT_EVENT: &str = "nsh-motion:select";
pub const PROPS_EVENT: &str = "nsh-motion:props";
pub const RESOLVE_EVENT: &str = "nsh-motion:resolve";
/// The host functions the authoring module posts to.
pub const COMPOSITION_POST: &str = "nsh-motion:composition";
pub const AUDIO_POST: &str = "nsh-motion:audio";
pub const DELAY_POST: &str = "nsh-motion:delay-render";
pub const CONTINUE_POST: &str = "nsh-motion:continue-render";
pub const CANCEL_POST: &str = "nsh-motion:cancel-render";
pub const STUDIO_POST: &str = "nsh-motion:studio";

/// What a `<Composition>` registered: the static shape of a video.
#[derive(Debug, Clone, PartialEq)]
pub struct CompositionMeta {
    /// The id the driver selects it by.
    pub id: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration_in_frames: u32,
    /// Reseeds `Math.random` when the composition mounts; `None` keeps the
    /// bundle's seed.
    pub seed: Option<u64>,
    /// What the scene is cleared to: black unless the composition set one.
    pub background: Color,
    /// Motion blur the composition asked for; `None` leaves frames sharp.
    pub motion_blur: Option<MotionBlur>,
    pub loudness: Option<f64>,
    pub schema: Option<Value>,
}

impl CompositionMeta {
    /// The composition's size in points, for the engine viewport.
    pub fn size(&self) -> Size<Points> {
        Size::new(Points(self.width as f32), Points(self.height as f32))
    }

    /// The time frame `frame` starts at, in seconds.
    pub fn time(&self, frame: u32) -> f64 {
        f64::from(frame) / self.fps
    }
}

/// Motion blur: each output frame averages `samples` sub-frames spread over the shutter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionBlur {
    /// Sub-frames per output frame, from 1 to 64; 1 leaves frames sharp.
    pub samples: u32,
    /// How much of a frame the shutter is open, in degrees: above 0 and at most 360.
    pub shutter_angle: f64,
}

impl MotionBlur {
    /// Checks the bounds: `samples` from 1 to 64, `shutter_angle` above 0 and at most 360.
    pub fn new(samples: u32, shutter_angle: f64) -> Result<Self, Error> {
        check_motion_blur(f64::from(samples), shutter_angle).map_err(Error::invalid)
    }
}

/// Checks motion blur from a composition's JSON or a render option. The message names no error code.
fn check_motion_blur(samples: f64, shutter_angle: f64) -> Result<MotionBlur, String> {
    if !samples.is_finite() || samples.fract() != 0.0 || !(1.0..=64.0).contains(&samples) {
        return Err(format!("motion blur needs an integer sample count from 1 to 64, got {samples}"));
    }
    if !shutter_angle.is_finite() || shutter_angle <= 0.0 || shutter_angle > 360.0 {
        return Err(format!("motion blur needs a shutter angle above 0 and at most 360 degrees, got {shutter_angle}"));
    }
    Ok(MotionBlur { samples: samples as u32, shutter_angle })
}

/// An `<Audio>` clip, in the composition's timeline. Seconds throughout.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioClip {
    pub src: String,
    /// Where it starts in the composition.
    pub start_s: f64,
    /// Where its enclosing sequence ends, when it has a duration.
    pub end_s: Option<f64>,
    pub trim_start_s: f64,
    pub trim_end_s: Option<f64>,
    pub volume: f64,
    /// Gain over the clip's time: (seconds from `start_s`, gain) points joined by straight lines; empty keeps `volume`.
    pub envelope: Vec<(f64, f64)>,
    /// Repeats `trim_start_s..trim_end_s` until the clip's sequence or the composition ends.
    pub looped: bool,
    /// Posted by a `<Video>`: the render skips the clip when its file has no audio stream.
    pub from_video: bool,
    pub pan: f64,
    pub playback_rate: f64,
    pub pitch_semitones: f64,
    pub lowpass_hz: Option<f64>,
    pub highpass_hz: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrackMeta {
    pub kind: String,
    pub name: Option<String>,
    pub from: f64,
    pub end: Option<f64>,
    pub depth: u32,
    pub sound: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct StudioInfo {
    pub tracks: Vec<TrackMeta>,
    pub defaults: BTreeMap<String, Value>,
}

/// One frame's committed batches, for `nsh-scene` to retain and paint.
#[derive(Debug)]
pub struct FrameOutput {
    pub frame: u32,
    /// The frame's time, or the sub-frame's: `(frame + offset) / fps`.
    pub time: f64,
    pub batches: Vec<MountBatch>,
}

/// Options beyond the engine's, for callers that keep their own Animator.
#[derive(Debug, Clone)]
pub struct DriverOptions {
    /// Apply batches to the driver's Animator and report its finishes inside
    /// `step`, which is what resolves JS promises in the same frame. Off: the
    /// caller owns the graph and calls `report_finished`, whose follow-up
    /// batches then arrive with the next step (a frame later).
    pub track_animations: bool,
    /// How long a `delayRender` handle or the ready hook may hold a frame.
    pub delay_timeout: Duration,
}

impl Default for DriverOptions {
    fn default() -> Self {
        Self { track_animations: true, delay_timeout: Duration::from_secs(30) }
    }
}

#[derive(Default)]
struct Shared {
    entries: Vec<Entry>,
    audio: Vec<AudioClip>,
    delays: BTreeMap<u64, String>,
    errors: Vec<String>,
    metadata_failure: Option<String>,
    studio: StudioInfo,
}

enum Entry {
    Pending { id: String, token: u64 },
    Ready(CompositionMeta),
}

impl Entry {
    fn id(&self) -> &str {
        match self {
            Self::Pending { id, .. } => id,
            Self::Ready(meta) => &meta.id,
        }
    }
}

enum Post {
    Static(CompositionMeta),
    Pending { id: String, token: u64 },
    Resolved { meta: CompositionMeta, token: u64 },
    Failed { id: String, token: u64, message: String },
}

fn apply_post(shared: &mut Shared, post: Post) {
    match post {
        Post::Static(meta) => register(shared, Entry::Ready(meta)),
        Post::Pending { id, token } => register(shared, Entry::Pending { id, token }),
        Post::Resolved { meta, token } => {
            let slot = shared.entries.iter().position(
                |entry| matches!(entry, Entry::Pending { id, token: pending } if *id == meta.id && *pending == token),
            );
            match slot {
                Some(index) => shared.entries[index] = Entry::Ready(meta),
                None => {
                    shared.errors.push(format!("calculateMetadata of `{}` resolved without a pending request", meta.id))
                }
            }
        }
        Post::Failed { id, token, message } => {
            let pending = shared.entries.iter().any(|entry| {
                matches!(entry, Entry::Pending { id: pending_id, token: pending } if *pending_id == id && *pending == token)
            });
            if pending {
                if shared.metadata_failure.is_none() {
                    shared.metadata_failure = Some(message);
                }
            } else {
                shared.errors.push(message);
            }
        }
    }
}

fn register(shared: &mut Shared, entry: Entry) {
    if shared.entries.iter().any(|known| known.id() == entry.id()) {
        let id = entry.id().to_owned();
        shared.errors.push(format!("two compositions registered the id `{id}`"));
    } else {
        shared.entries.push(entry);
    }
}

#[derive(Clone, Default)]
struct Sink {
    batches: Arc<Mutex<Vec<MountBatch>>>,
    errors: Arc<Mutex<Vec<String>>>,
    frame_requests: Arc<AtomicU64>,
    /// A display frame the app asked for and the driver has not served yet.
    frame_wanted: Arc<AtomicBool>,
}

impl MountSink for Sink {
    fn submit(&self, batch: MountBatch) {
        lock(&self.batches).push(batch);
    }

    fn request_frame(&self) {
        self.frame_requests.fetch_add(1, Ordering::Relaxed);
        self.frame_wanted.store(true, Ordering::Relaxed);
    }

    fn report_error(&self, message: &str) {
        lock(&self.errors).push(message.to_owned());
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The manual clock's wall time: Date.now() is fixed and repeatable.
fn manual_start() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_700_000_000)
}

/// Drives one composition's frames on one thread.
pub struct Driver<M: TextEngine + 'static> {
    engine: LocalEngine<M>,
    control: EngineControl,
    clock: Clock,
    epoch: Instant,
    host: HostChannel,
    kit: Arc<Kit>,
    sink: Sink,
    shared: Arc<Mutex<Shared>>,
    animator: Animator,
    pending: Vec<MountBatch>,
    options: DriverOptions,
    ready_hook: Option<Box<dyn Fn() -> bool + Send + 'static>>,
    cancelled: Option<Box<dyn Fn() -> bool + Send + 'static>>,
    viewport: Size<Points>,
    selected: Option<CompositionMeta>,
    /// The frame position (whole frame plus sub-frame offset) the clock stands
    /// at, for re-anchoring the epoch after a wait moved the clock.
    frame_now: f64,
    /// The next whole frame `step` expects.
    next_frame: u32,
    /// The offset of the last step taken within frame `next_frame - 1`.
    sub_offset: f64,
    steps: u32,
}

impl<M: TextEngine + 'static> Driver<M> {
    /// Starts the bundle's engine with the environment pinned: UTC, en-US, no
    /// reduced motion, no safe area, the given pixel ratio, light appearance.
    pub fn start(bundle: &Bundle, viewport: Size<Points>, pixel_ratio: f32, text_engine: M) -> Result<Self, Error> {
        Self::start_with(bundle, viewport, pixel_ratio, text_engine, DriverOptions::default())
    }

    /// [`Driver::start`] with [`DriverOptions`].
    pub fn start_with(
        bundle: &Bundle,
        viewport: Size<Points>,
        pixel_ratio: f32,
        text_engine: M,
        options: DriverOptions,
    ) -> Result<Self, Error> {
        let clock = Clock::manual(manual_start());
        let sink = Sink::default();
        let host = HostChannel::new();
        let shared = Arc::new(Mutex::new(Shared::default()));
        register_handlers(&host, &shared);
        let assets = Arc::new(AssetResolver::new(bundle.asset_root(), bundle.extensions.ui_sets())?);
        let kit = Kit::register(&host, assets.clone());

        let mut config = EngineConfig::new(bundle.engine().clone());
        config.viewport = viewport;
        config.clock = clock.clone();
        config.host = host.clone();
        config.assets = Some(assets);
        config.content_culling = false;
        // The sets the bundle was compiled with, so the engine resolves what the bytecode imports.
        config.ui_sets = bundle.extensions.ui_sets().to_vec();
        config.environment.window = viewport;
        config.environment.pixel_ratio = pixel_ratio;
        config.environment.color_scheme = ColorScheme::Light;
        config.environment.reduce_motion = false;
        // Shader views draw on the GPU when this machine has one; without one a frame with a shader fails.
        config.environment.shaders = true;
        let mut pinned = EnvironmentPins::default();
        pinned.locale = Some(Locale::EN_US);
        pinned.time_zone = Some(TimeZone::UTC);
        pinned.reduce_motion = Some(false);
        pinned.safe_area = Some(Edges::default());
        config.pinned = pinned;

        let engine = LocalEngine::start(config, text_engine, sink.clone())
            .ok_or_else(|| Error::engine("the engine did not start"))?;
        let epoch = clock.now();
        let control = engine.control();
        let mut driver = Self {
            engine,
            control,
            clock,
            epoch,
            host,
            kit,
            sink,
            shared,
            animator: Animator::default(),
            pending: Vec::new(),
            options,
            ready_hook: None,
            cancelled: None,
            viewport,
            selected: None,
            frame_now: 0.0,
            next_frame: 0,
            sub_offset: 0.0,
            steps: 0,
        };
        // The engine submitted its first frame before start returned.
        driver.settle()?;
        driver.drain()?;
        if crate::webgpu_views::uses_webgpu(bundle.code()) {
            let device = crate::webgpu_views::shared_device();
            driver.host.send(crate::webgpu_views::DEVICE_EVENT, json!(device)).map_err(Error::engine)?;
            driver.settle()?;
        }
        Ok(driver)
    }

    /// The compositions the bundle registered, in source order.
    pub fn compositions(&self) -> Vec<CompositionMeta> {
        lock(&self.shared)
            .entries
            .iter()
            .filter_map(|entry| match entry {
                Entry::Ready(meta) => Some(meta.clone()),
                Entry::Pending { .. } => None,
            })
            .collect()
    }

    /// The composition being driven, once [`Driver::select`] ran.
    pub fn composition(&self) -> Option<&CompositionMeta> {
        self.selected.as_ref()
    }

    /// The audio clips registered so far, in source order.
    pub fn audio_clips(&self) -> Vec<AudioClip> {
        lock(&self.shared).audio.clone()
    }

    pub fn studio(&self) -> StudioInfo {
        lock(&self.shared).studio.clone()
    }

    /// The labels of `delayRender` handles still holding the ready gate.
    pub fn pending_delays(&self) -> Vec<String> {
        lock(&self.shared).delays.values().cloned().collect()
    }

    /// How many frames the app asked for with `requestAnimationFrame`; the
    /// driver ignores the hint and sends one frame per composition frame.
    pub fn frame_requests(&self) -> u64 {
        self.sink.frame_requests.load(Ordering::Relaxed)
    }

    /// The current viewport (the selected composition's size after selection).
    pub fn viewport(&self) -> Size<Points> {
        self.viewport
    }

    /// Holds frames until the hook returns true: the renderer's image
    /// preloads, checked between flushes after the engine goes idle.
    pub fn set_ready_hook(&mut self, hook: impl Fn() -> bool + Send + 'static) {
        self.ready_hook = Some(Box::new(hook));
    }

    pub(crate) fn three_scenes(&self) -> Arc<crate::three::ThreeScenes> {
        self.kit.three.clone()
    }

    /// Gives `kitCall` the fonts the frames are painted with.
    pub(crate) fn set_fonts(&self, fonts: Arc<nsh_render::FontRegistry>) {
        let _ = self.kit.fonts.set(fonts);
    }

    /// How long a `delayRender` handle may hold a frame.
    pub fn set_delay_timeout(&mut self, timeout: Duration) {
        self.options.delay_timeout = timeout;
    }

    /// Ends a wait (a `delayRender` handle, the ready hook) with `Error::Cancelled` once `cancelled` returns true.
    pub fn set_cancel_check(&mut self, cancelled: impl Fn() -> bool + Send + 'static) {
        self.cancelled = Some(Box::new(cancelled));
    }

    /// Sets the props the composition's `defaultProps` are merged with. Send
    /// them before `select`; the authoring module applies them when it mounts.
    pub fn set_props(&mut self, props: Value) -> Result<(), Error> {
        if self.selected.is_some() {
            return Err(Error::composition("props must be set before the composition is selected"));
        }
        self.host.send(PROPS_EVENT, props).map_err(Error::engine)?;
        self.settle()?;
        Ok(())
    }

    pub fn resolve_compositions(&mut self, only: Option<&str>) -> Result<(), Error> {
        let pending: Vec<String> = lock(&self.shared)
            .entries
            .iter()
            .filter_map(|entry| match entry {
                Entry::Pending { id, .. } if only.is_none_or(|wanted| wanted == id.as_str()) => Some(id.clone()),
                _ => None,
            })
            .collect();
        for id in pending {
            self.host.send(RESOLVE_EVENT, Value::String(id.clone())).map_err(Error::engine)?;
            self.await_resolved(&id)?;
        }
        Ok(())
    }

    fn await_resolved(&mut self, id: &str) -> Result<(), Error> {
        let started = Instant::now();
        loop {
            self.check_cancel()?;
            self.settle()?;
            self.drain()?;
            if !self.is_pending(id) {
                return Ok(());
            }
            if started.elapsed() >= self.options.delay_timeout {
                return Err(Error::Metadata(format!(
                    "calculateMetadata of `{id}` did not resolve within {} ms",
                    self.options.delay_timeout.as_millis()
                )));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn is_pending(&self, id: &str) -> bool {
        lock(&self.shared)
            .entries
            .iter()
            .any(|entry| matches!(entry, Entry::Pending { id: pending, .. } if pending == id))
    }

    /// Selects a composition by id (`None`: the first registered) and mounts
    /// it. The root view resizes to the composition's width and height before
    /// the select message reaches the app.
    pub fn select(&mut self, id: Option<&str>) -> Result<CompositionMeta, Error> {
        if self.steps > 0 || self.selected.is_some() {
            return Err(Error::composition("the composition is already selected"));
        }
        let first = lock(&self.shared).entries.first().map(|entry| entry.id().to_owned());
        self.resolve_compositions(id.or(first.as_deref()))?;
        let meta = {
            let compositions = self.compositions();
            match id {
                Some(id) => compositions.iter().find(|c| c.id == id).cloned().ok_or_else(|| {
                    let known: Vec<&str> = compositions.iter().map(|c| c.id.as_str()).collect();
                    Error::composition(format!(
                        "no composition `{id}` (registered: {})",
                        if known.is_empty() { "none".to_owned() } else { known.join(", ") }
                    ))
                })?,
                None => compositions
                    .first()
                    .cloned()
                    .ok_or_else(|| Error::composition("the bundle registered no <Composition>"))?,
            }
        };
        if meta.size() != self.viewport {
            self.control.resize(meta.size());
            self.viewport = meta.size();
        }
        self.host.send(SELECT_EVENT, Value::String(meta.id.clone())).map_err(Error::engine)?;
        self.selected = Some(meta.clone());
        self.frame_now = 0.0;
        self.next_frame = 0;
        self.sub_offset = 0.0;
        self.settle_ready()?;
        // The first tick fixes every mounted animation's start at t = 0.
        self.tick(0.0)?;
        Ok(meta)
    }

    /// Advances to frame `frame`, settles it and returns what it committed.
    /// Frames go in order from 0; the first call selects the first
    /// composition when none was selected.
    pub fn step(&mut self, frame: u32) -> Result<FrameOutput, Error> {
        self.step_at(frame, 0.0)
    }

    /// Advances to the sub-frame `frame + offset`, where `offset` is at least 0
    /// and below 1. A frame's whole step (offset 0) comes first, then its
    /// sub-frames in increasing offset, and the next frame follows. The app
    /// sees the fractional frame, which motion blur samples with.
    pub fn step_at(&mut self, frame: u32, offset: f64) -> Result<FrameOutput, Error> {
        if self.selected.is_none() {
            self.select(None)?;
        }
        if !(0.0..1.0).contains(&offset) {
            return Err(Error::invalid(format!("a sub-frame offset must be at least 0 and below 1, got {offset}")));
        }
        if offset == 0.0 {
            if frame != self.next_frame {
                return Err(Error::FrameOrder { expected: self.next_frame, got: frame });
            }
        } else if self.next_frame == 0 || frame.saturating_add(1) != self.next_frame || offset <= self.sub_offset {
            return Err(Error::invalid(format!(
                "sub-frame {offset} of frame {frame} must follow the frame's own step, in increasing offset"
            )));
        }
        let fps = self.selected.as_ref().expect("selected").fps;
        let position = f64::from(frame) + offset;
        let time = position / fps;
        self.frame_now = position;
        if position > 0.0 {
            self.advance_to(position)?;
        }
        // Whole frames send the integer they always did.
        let event = if offset == 0.0 { json!(frame) } else { json!(position) };
        self.host.send(FRAME_EVENT, event).map_err(Error::engine)?;
        self.control.frame();
        self.sink.frame_wanted.store(false, Ordering::Relaxed);
        self.engine.pump();
        self.settle_ready()?;
        self.tick(time)?;
        let batches = std::mem::take(&mut self.pending);
        self.sub_offset = offset;
        if offset == 0.0 {
            self.next_frame = frame + 1;
        }
        self.steps += 1;
        Ok(FrameOutput { frame, time, batches })
    }

    /// Reports that a shader's first frame is ready: the app's `onReady` runs before the next frame.
    pub fn report_shader_ready(&self, id: u32, source_revision: u64) {
        self.control.shader_first_frame(id, source_revision);
    }

    /// Reports a GPU view's event: its `on<Name>` handler runs before the next sub-frame.
    pub fn report_gpu_event(&self, id: u32, name: Arc<str>, data: JsonValue) {
        self.control.dispatch_event(id, EventKind::NativeEvent, EventPayload::Native { name, data });
    }

    /// Reports animation finishes from a caller-owned Animator, for drivers
    /// started with `track_animations: false`. With the default mirror the
    /// driver reports them inside `step`; calling this again would double-feed.
    pub fn report_finished(&mut self, finished: Vec<Finished>) -> Result<(), Error> {
        if finished.is_empty() {
            return Ok(());
        }
        self.control.animations_finished(finished);
        self.settle_ready()
    }

    /// Reports a scroll view's offset and the scrolls applied to it: the engine answers `onScroll` and
    /// mounts the list cells that come into view. Sent before the next step, in the order given.
    pub fn report_scroll(&mut self, id: u32, offset: Point<Points>, applied: u32) {
        self.control.scroll(id, offset, applied);
    }

    /// Settles the engine at the current time and returns the batches it committed: its answer to the scroll
    /// reports sent since the last step. As at a step, a `delayRender` handle holds the settle until it is released
    /// (the clock moves only while a handle is open), so a row that waits for one is committed whole.
    pub fn settle_batches(&mut self) -> Result<Vec<MountBatch>, Error> {
        self.settle_ready()?;
        Ok(std::mem::take(&mut self.pending))
    }

    /// Takes the batches parked in the driver: what `report_finished` committed, which the next step applies.
    pub fn take_pending(&mut self) -> Vec<MountBatch> {
        std::mem::take(&mut self.pending)
    }

    /// Parks batches again, ahead of any already parked, for the next step to apply.
    pub fn restore_pending(&mut self, mut batches: Vec<MountBatch>) {
        batches.append(&mut self.pending);
        self.pending = batches;
    }

    /// Moves the manual clock to frame position `position`'s time and runs what that makes due.
    fn advance_to(&mut self, position: f64) -> Result<(), Error> {
        let meta = self.selected.as_ref().expect("selected");
        let target = self.epoch + frame_duration(position, meta.fps);
        let by = target.saturating_duration_since(self.clock.now());
        self.advance_clock(by)
    }

    fn advance_clock(&mut self, by: Duration) -> Result<(), Error> {
        let ran = Arc::new(AtomicBool::new(false));
        let done = ran.clone();
        self.control.advance_clock(by, move || done.store(true, Ordering::SeqCst));
        self.engine.pump();
        if !ran.load(Ordering::SeqCst) {
            // The engine stopped before it handled the move (a quit, a
            // stopped VM): the clock never moved.
            return Err(Error::engine("the engine stopped before it could move the clock"));
        }
        Ok(())
    }

    /// Flushes until the engine is idle, returning when its next own work
    /// (a timer, a held-back event) is due: `None` when nothing is scheduled.
    fn settle(&mut self) -> Result<Option<Instant>, Error> {
        let deadline = Instant::now() + self.options.delay_timeout.max(Duration::from_secs(1));
        loop {
            self.check_cancel()?;
            self.report_errors()?;
            let idle = Arc::new(AtomicBool::new(false));
            let answered = Arc::new(AtomicBool::new(false));
            let due = Arc::new(Mutex::new(None));
            let (done, called, at) = (idle.clone(), answered.clone(), due.clone());
            self.control.flush_until_due(move |is_idle, next, _reading| {
                called.store(true, Ordering::SeqCst);
                *lock(&at) = next;
                done.store(is_idle, Ordering::SeqCst);
            });
            // `pump` returns the next deadline only for a host on the system's
            // clock; a manual clock's deadline is `flush_until_due`'s.
            self.engine.pump();
            if !answered.load(Ordering::SeqCst) {
                return Err(Error::engine("the engine stopped before it could flush"));
            }
            if idle.load(Ordering::SeqCst) {
                self.report_errors()?;
                return Ok(*lock(&due));
            }
            if Instant::now() >= deadline {
                return Err(Error::engine("the engine did not go idle"));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Settles, takes the batches, and waits while a `delayRender` handle or
    /// the ready hook holds the frame.
    ///
    /// A handle is released by app code, so waiting on one moves the manual
    /// clock to the next timer due (or a millisecond) and re-anchors the
    /// frame's epoch; the hook waits on real work and never moves the clock.
    /// The timeout is real time, so it bounds the wait either way.
    fn settle_ready(&mut self) -> Result<(), Error> {
        let started = Instant::now();
        loop {
            self.check_cancel()?;
            let due = self.settle()?;
            self.drain()?;
            let busy = !lock(&self.shared).delays.is_empty();
            let hook_ready = self.ready_hook.as_ref().is_none_or(|hook| hook());
            if !busy && hook_ready {
                return Ok(());
            }
            let elapsed = started.elapsed();
            if elapsed >= self.options.delay_timeout {
                let labels = self.pending_delays();
                return Err(Error::DelayRenderTimeout { labels, waited: elapsed });
            }
            // A display frame the app asked for while its handle is open
            // runs at the clock's time, so a handle released from a
            // `requestAnimationFrame` callback continues.
            if busy && self.sink.frame_wanted.swap(false, Ordering::Relaxed) {
                self.control.frame();
                continue;
            }
            if busy {
                let now = self.clock.now();
                let next = due.filter(|at| *at > now).map_or(Duration::from_millis(1), |at| at.duration_since(now));
                // Waiting must not jump past the deadline on video time either.
                let left = self.options.delay_timeout.saturating_sub(elapsed).max(Duration::from_millis(1));
                self.advance_clock(next.min(left))?;
                self.reanchor();
            } else {
                // The hook waits on real work (a preload): sleeping leaves the
                // manual clock where it is, so gate time is not video time.
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    /// Keeps frame `frame_now` at its nominal time: a wait that moved the
    /// clock shifts the timeline once, and every later frame is still exactly
    /// one interval after the one before.
    fn reanchor(&mut self) {
        let Some(meta) = &self.selected else {
            return;
        };
        let now = self.clock.now();
        self.epoch = now.checked_sub(frame_duration(self.frame_now, meta.fps)).unwrap_or(now);
    }

    /// Fails with `Error::Cancelled` once the cancel check set by `set_cancel_check` says so.
    fn check_cancel(&self) -> Result<(), Error> {
        match &self.cancelled {
            Some(cancelled) if cancelled() => Err(Error::Cancelled),
            _ => Ok(()),
        }
    }

    /// Takes the sink's batches into `pending`, applying them to the Animator
    /// mirror and surfacing errors the app reported.
    fn drain(&mut self) -> Result<(), Error> {
        let mut batches = std::mem::take(&mut *lock(&self.sink.batches));
        if self.options.track_animations {
            for batch in &batches {
                for item in &batch.items {
                    self.animator.apply(item);
                }
            }
        }
        self.pending.append(&mut batches);
        self.report_errors()
    }

    /// Surfaces what the app or the driver's handlers reported: a fatal app
    /// error ends the step at once, rather than waiting out the settle.
    fn report_errors(&self) -> Result<(), Error> {
        if let Some(message) = lock(&self.sink.errors).first() {
            return Err(Error::engine(format!("the app failed: {message}")));
        }
        let shared = lock(&self.shared);
        if let Some(message) = shared.metadata_failure.as_ref() {
            return Err(Error::Metadata(message.clone()));
        }
        if let Some(message) = shared.errors.first() {
            return Err(Error::composition(message.clone()));
        }
        Ok(())
    }

    /// Ticks the Animator mirror at `time` and feeds every finish back to JS,
    /// which resolves the promises `timing()` and composites wait on. A finish
    /// can start another animation that finishes at the same `time` (a
    /// zero-duration chain), so rounds repeat until none is left.
    fn tick(&mut self, time: f64) -> Result<(), Error> {
        if !self.options.track_animations {
            return Ok(());
        }
        self.animator.tick(time);
        for _ in 0..MAX_FINISH_ROUNDS {
            if self.animator.finished.is_empty() {
                return Ok(());
            }
            let finished = std::mem::take(&mut self.animator.finished);
            self.control.animations_finished(finished);
            self.settle_ready()?;
            self.animator.tick(time);
        }
        Err(Error::engine(format!(
            "animation finishes kept starting animations that finish at once, {MAX_FINISH_ROUNDS} rounds"
        )))
    }
}

/// How many rounds of finishes one tick may feed back: a zero-duration chain
/// of `timing()` calls resolves that many promises in one frame.
const MAX_FINISH_ROUNDS: usize = 64;

/// The time frame position `position` (a whole frame plus its sub-frame offset) takes at `fps`, in
/// nanoseconds from the epoch.
fn frame_duration(position: f64, fps: f64) -> Duration {
    Duration::from_nanos(((position / fps) * 1_000_000_000.0).round() as u64)
}

fn register_handlers(host: &HostChannel, shared: &Arc<Mutex<Shared>>) {
    let state = shared.clone();
    host.handle(COMPOSITION_POST, move |call| {
        let mut shared = lock(&state);
        match parse_post(call.data()) {
            Ok(post) => apply_post(&mut shared, post),
            Err(message) => shared.errors.push(message),
        }
    });
    let state = shared.clone();
    host.handle(AUDIO_POST, move |call| match parse_audio(call.data()) {
        Ok((clip, key)) => {
            let mut state = lock(&state);
            if !state.audio.iter().any(|c| audio_key(c) == key) {
                state.audio.push(clip);
            }
        }
        Err(message) => lock(&state).errors.push(message),
    });
    let state = shared.clone();
    host.handle(STUDIO_POST, move |call| match parse_studio(call.data()) {
        Ok(StudioPost::Defaults { id, defaults }) => {
            lock(&state).studio.defaults.insert(id, defaults);
        }
        Ok(StudioPost::Track(track)) => {
            let mut shared = lock(&state);
            if !shared.studio.tracks.contains(&track) {
                shared.studio.tracks.push(track);
            }
        }
        Err(message) => lock(&state).errors.push(message),
    });
    let state = shared.clone();
    host.handle(DELAY_POST, move |call| {
        let data = call.data();
        let Some(id) = data.get("id").and_then(Value::as_u64) else {
            lock(&state).errors.push("delayRender posted no handle id".to_owned());
            return;
        };
        let label = data.get("label").and_then(Value::as_str).unwrap_or("delayRender").to_owned();
        lock(&state).delays.insert(id, label);
    });
    let state = shared.clone();
    host.handle(CANCEL_POST, move |call| {
        let message = call.data().get("message").and_then(Value::as_str).unwrap_or("cancelRender").to_owned();
        lock(&state).errors.push(message);
    });
    let state = shared.clone();
    host.handle(CONTINUE_POST, move |call| {
        if let Some(id) = call.data().get("id").and_then(Value::as_u64) {
            lock(&state).delays.remove(&id);
        }
    });
}

fn parse_composition(data: &Value) -> Result<CompositionMeta, String> {
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| "a <Composition> registered no id".to_owned())?
        .to_owned();
    let background = match data.get("background") {
        None | Some(Value::Null) => Color::BLACK,
        Some(Value::String(text)) => {
            Color::parse(text).ok_or_else(|| format!("a composition's background {text:?} is not a CSS color"))?
        }
        Some(other) => return Err(format!("a composition's background must be a color string, got {other}")),
    };
    let motion_blur = match data.get("motionBlur") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let samples = value
                .get("samples")
                .and_then(Value::as_f64)
                .ok_or_else(|| "a composition's motionBlur needs a numeric `samples`".to_owned())?;
            let shutter = value.get("shutterAngle").and_then(Value::as_f64).unwrap_or(180.0);
            Some(check_motion_blur(samples, shutter).map_err(|message| format!("a composition's {message}"))?)
        }
    };
    Ok(CompositionMeta {
        id,
        width: positive_u32(data, "width")?,
        height: positive_u32(data, "height")?,
        fps: positive_f64(data, "fps")?,
        duration_in_frames: positive_u32(data, "durationInFrames")?,
        seed: match data.get("seed") {
            None | Some(Value::Null) => None,
            Some(seed) => {
                Some(seed.as_u64().ok_or_else(|| "a composition's seed must be a non-negative integer".to_owned())?)
            }
        },
        background,
        motion_blur,
        loudness: parse_loudness(data)?,
        schema: match data.get("schema") {
            None | Some(Value::Null) => None,
            Some(schema) => Some(schema.clone()),
        },
    })
}

enum StudioPost {
    Defaults { id: String, defaults: Value },
    Track(TrackMeta),
}

fn parse_studio(data: &Value) -> Result<StudioPost, String> {
    match data.get("kind").and_then(Value::as_str) {
        Some("composition") => {
            let id = data.get("id").and_then(Value::as_str).ok_or("a studio composition post names no id")?;
            let defaults = data.get("defaults").cloned().unwrap_or_else(|| json!({}));
            Ok(StudioPost::Defaults { id: id.to_owned(), defaults })
        }
        Some(kind @ ("sequence" | "video")) => {
            let from = data
                .get("from")
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("a studio {kind} post has no start frame"))?;
            let depth = data.get("depth").and_then(Value::as_u64).and_then(|depth| u32::try_from(depth).ok());
            Ok(StudioPost::Track(TrackMeta {
                kind: kind.to_owned(),
                name: data.get("name").and_then(Value::as_str).map(str::to_owned),
                from,
                end: data.get("end").and_then(Value::as_f64),
                depth: depth.unwrap_or(0),
                sound: data.get("sound").and_then(Value::as_bool).unwrap_or(false),
            }))
        }
        other => Err(format!("a studio post has the unknown kind {other:?}")),
    }
}

fn parse_post(data: &Value) -> Result<Post, String> {
    let token = || {
        data.get("token").and_then(Value::as_u64).ok_or_else(|| "a <Composition> posted no metadata token".to_owned())
    };
    let id = || {
        data.get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| "a <Composition> registered no id".to_owned())
    };
    match data.get("state").and_then(Value::as_str) {
        None => parse_composition(data).map(Post::Static),
        Some("pending") => Ok(Post::Pending { id: id()?, token: token()? }),
        Some("resolved") => Ok(Post::Resolved { meta: parse_composition(data)?, token: token()? }),
        Some("failed") => Ok(Post::Failed {
            id: id()?,
            token: token()?,
            message: data.get("message").and_then(Value::as_str).unwrap_or("calculateMetadata failed").to_owned(),
        }),
        Some(state) => Err(format!("a <Composition> posted the unknown state {state:?}")),
    }
}

fn parse_loudness(data: &Value) -> Result<Option<f64>, String> {
    let audio = match data.get("audio") {
        None | Some(Value::Null) => return Ok(None),
        Some(audio @ Value::Object(_)) => audio,
        Some(other) => return Err(format!("a composition's audio must be an object, got {other}")),
    };
    match audio.get("loudness") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|lufs| (-70.0..=-5.0).contains(lufs))
            .map(Some)
            .ok_or_else(|| format!("a composition's audio.loudness must be from -70 to -5 LUFS, got {value}")),
    }
}

fn parse_audio(data: &Value) -> Result<(AudioClip, String), String> {
    let src = data
        .get("src")
        .and_then(Value::as_str)
        .filter(|src| !src.is_empty())
        .ok_or_else(|| "an <Audio> has no src".to_owned())?
        .to_owned();
    let number = |key: &str| data.get(key).and_then(Value::as_f64);
    let clip = AudioClip {
        src,
        start_s: number("start").unwrap_or(0.0),
        end_s: number("end"),
        trim_start_s: number("trimStart").unwrap_or(0.0),
        trim_end_s: number("trimEnd"),
        volume: number("volume").unwrap_or(1.0),
        envelope: parse_envelope(data.get("envelope"))?,
        looped: data.get("loop").and_then(Value::as_bool).unwrap_or(false),
        from_video: data.get("video").and_then(Value::as_bool).unwrap_or(false),
        pan: number("pan").unwrap_or(0.0),
        playback_rate: number("playbackRate").unwrap_or(1.0),
        pitch_semitones: number("pitch").unwrap_or(0.0),
        lowpass_hz: number("lowpass"),
        highpass_hz: number("highpass"),
    };
    // The fields `nsh-media` needs to cut and mix the clip: reject what it
    // cannot play here, where the <Audio> that posted it is named.
    if !clip.start_s.is_finite() || clip.start_s < 0.0 {
        return Err(format!("an <Audio> starts at {} s: the start must be finite and not negative", clip.start_s));
    }
    if let Some(end) = clip.end_s
        && (!end.is_finite() || end < clip.start_s)
    {
        return Err(format!("an <Audio> ends at {end} s, before its start at {} s", clip.start_s));
    }
    if !clip.trim_start_s.is_finite() || clip.trim_start_s < 0.0 {
        return Err(format!(
            "an <Audio> trims from {} s: trimStart must be finite and not negative",
            clip.trim_start_s
        ));
    }
    if let Some(end) = clip.trim_end_s
        && (!end.is_finite() || end <= clip.trim_start_s)
    {
        return Err(format!("an <Audio> trims to {end} s: trimEnd must be after trimStart at {} s", clip.trim_start_s));
    }
    if !clip.volume.is_finite() || !(0.0..=4.0).contains(&clip.volume) {
        return Err(format!("an <Audio> has volume {}: volume must be finite and between 0 and 4", clip.volume));
    }
    if !(-1.0..=1.0).contains(&clip.pan) {
        return Err(format!("an <Audio> has pan {}: pan must be between -1 and 1", clip.pan));
    }
    if !(0.5..=2.0).contains(&clip.playback_rate) {
        return Err(format!(
            "an <Audio> has playbackRate {}: playbackRate must be between 0.5 and 2",
            clip.playback_rate
        ));
    }
    if !(-12.0..=12.0).contains(&clip.pitch_semitones) {
        return Err(format!(
            "an <Audio> has pitch {}: pitch must be between -12 and 12 semitones",
            clip.pitch_semitones
        ));
    }
    for (name, cutoff) in [("lowpass", clip.lowpass_hz), ("highpass", clip.highpass_hz)] {
        if let Some(hz) = cutoff
            && !(hz > 0.0 && hz < 24_000.0)
        {
            return Err(format!("an <Audio> has {name} {hz}: {name} must be above 0 and below 24000 Hz"));
        }
    }
    let key = audio_key(&clip);
    Ok((clip, key))
}

fn parse_envelope(value: Option<&Value>) -> Result<Vec<(f64, f64)>, String> {
    let points = match value {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(points)) => points,
        Some(other) => return Err(format!("an <Audio> envelope must be a list of [seconds, gain] pairs, got {other}")),
    };
    if points.len() > MAX_ENVELOPE_POINTS {
        return Err(format!(
            "an <Audio> envelope has {} points: at most {MAX_ENVELOPE_POINTS} are allowed",
            points.len()
        ));
    }
    let mut envelope: Vec<(f64, f64)> = Vec::with_capacity(points.len());
    for point in points {
        let pair = match point.as_array().map(Vec::as_slice) {
            Some([time, gain]) => time.as_f64().zip(gain.as_f64()),
            _ => None,
        };
        let (time, gain) =
            pair.ok_or_else(|| format!("an <Audio> envelope point is {point}: each point is [seconds, gain]"))?;
        envelope.push((time, gain));
    }
    if envelope.first().is_some_and(|&(time, _)| time != 0.0) {
        return Err(format!("an <Audio> envelope must start at time 0, got {} s", envelope[0].0));
    }
    for pair in envelope.windows(2) {
        if pair[1].0 <= pair[0].0 {
            return Err(format!(
                "an <Audio> envelope times must increase: {} s comes after {} s",
                pair[1].0, pair[0].0
            ));
        }
    }
    if let Some(&(_, gain)) = envelope.iter().find(|(_, gain)| !(0.0..=4.0).contains(gain)) {
        return Err(format!("an <Audio> envelope has gain {gain}: gains must be between 0 and 4"));
    }
    Ok(envelope)
}

fn audio_key(clip: &AudioClip) -> String {
    format!(
        "{}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{}|{}|{:?}|{:?}|{:?}|{:?}|{:?}",
        clip.src,
        clip.start_s,
        clip.end_s,
        clip.trim_start_s,
        clip.trim_end_s,
        clip.volume,
        clip.envelope,
        clip.looped,
        clip.from_video,
        clip.pan,
        clip.playback_rate,
        clip.pitch_semitones,
        clip.lowpass_hz,
        clip.highpass_hz
    )
}

const MAX_ENVELOPE_POINTS: usize = 64;

fn positive_u32(data: &Value, key: &str) -> Result<u32, String> {
    let value =
        data.get(key).and_then(Value::as_f64).ok_or_else(|| format!("a <Composition> needs a numeric `{key}`"))?;
    if !value.is_finite() || value <= 0.0 || value > f64::from(u32::MAX) {
        return Err(format!("a <Composition> needs a positive `{key}`, got {value}"));
    }
    // Fractional sizes round to the nearest pixel, but must stay at least 1:
    // `width: 0.4` must not become 0.
    let rounded = value.round();
    if rounded < 1.0 {
        return Err(format!("a <Composition>'s `{key}` rounds to 0, the smallest is 1: got {value}"));
    }
    Ok(rounded as u32)
}

fn positive_f64(data: &Value, key: &str) -> Result<f64, String> {
    let value =
        data.get(key).and_then(Value::as_f64).ok_or_else(|| format!("a <Composition> needs a numeric `{key}`"))?;
    if !value.is_finite() || value <= 0.0 {
        return Err(format!("a <Composition> needs a positive `{key}`, got {value}"));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn composition(width: Value, height: Value, duration: Value) -> Value {
        json!({
            "id": "main",
            "width": width,
            "height": height,
            "fps": 30,
            "durationInFrames": duration,
            "seed": null,
        })
    }

    #[test]
    fn a_composition_size_rounds_up_and_never_becomes_zero() {
        let mut data = composition(json!(640.6), json!(360), json!(60));
        let meta = parse_composition(&data).expect("a fractional size rounds");
        assert_eq!((meta.width, meta.height, meta.duration_in_frames), (641, 360, 60));

        for (key, value) in [("width", 0.4), ("height", 0.4), ("durationInFrames", 0.4)] {
            data = composition(json!(640), json!(360), json!(60));
            data[key] = json!(value);
            let error = parse_composition(&data).expect_err("a size that rounds to 0 is rejected");
            assert!(error.contains(key), "{key}: {error}");
        }
    }

    #[test]
    fn a_composition_needs_a_positive_finite_fps() {
        for fps in [json!(0), json!(-30), json!(f64::NAN), json!(f64::INFINITY), json!("30")] {
            let mut data = composition(json!(640), json!(360), json!(60));
            data["fps"] = fps;
            assert!(parse_composition(&data).is_err());
        }
    }

    #[test]
    fn audio_rejects_trims_and_volumes_it_cannot_play() {
        let audio = |patch: Value| -> Result<AudioClip, String> {
            let mut data = json!({
                "src": "clip.wav",
                "start": 0.5,
                "end": 4.0,
                "trimStart": 1.0,
                "trimEnd": 3.0,
                "volume": 0.5,
            });
            for (key, value) in patch.as_object().expect("an object") {
                data[key] = value.clone();
            }
            parse_audio(&data).map(|(clip, _)| clip)
        };
        let clip = audio(json!({})).expect("a playable clip");
        assert_eq!(clip.start_s, 0.5);
        assert_eq!(clip.end_s, Some(4.0));
        assert_eq!(clip.trim_start_s, 1.0);
        assert_eq!(clip.trim_end_s, Some(3.0));
        assert_eq!(clip.volume, 0.5);

        // JSON has no NaN or infinity: a JS NaN reaches the channel as null,
        // which `parse_audio` reads as unset, so only finite values test here.
        for patch in [
            json!({ "start": -1.0 }),
            json!({ "end": 0.25 }),
            json!({ "trimStart": -1.0 }),
            json!({ "trimEnd": 0.5 }),
            json!({ "volume": 4.5 }),
            json!({ "volume": -0.5 }),
            json!({ "pan": 1.5 }),
            json!({ "playbackRate": 3.0 }),
            json!({ "pitch": -13.0 }),
            json!({ "lowpass": 0.0 }),
        ] {
            let error = audio(patch.clone()).expect_err("a clip nsh-media cannot play is rejected");
            let key = patch.as_object().expect("an object").keys().next().expect("a field");
            assert!(error.contains(key), "{patch}: {error}");
        }
    }

    #[test]
    fn audio_processing_fields_default_to_unchanged_sound() {
        let data = json!({ "src": "clip.wav", "start": 0.0, "volume": 4.0 });
        let (clip, _) = parse_audio(&data).expect("a plain clip");
        assert_eq!((clip.volume, clip.pan, clip.playback_rate, clip.pitch_semitones), (4.0, 0.0, 1.0, 0.0));
        assert_eq!((clip.lowpass_hz, clip.highpass_hz), (None, None));
        let data = json!({ "src": "clip.wav", "pan": -0.5, "playbackRate": 0.5, "pitch": 12, "lowpass": 8000, "highpass": 120 });
        let (clip, key) = parse_audio(&data).expect("a processed clip");
        assert_eq!((clip.pan, clip.playback_rate, clip.pitch_semitones), (-0.5, 0.5, 12.0));
        assert_eq!((clip.lowpass_hz, clip.highpass_hz), (Some(8000.0), Some(120.0)));
        assert!(key.contains("8000.0"), "{key}");
    }

    #[test]
    fn composition_loudness_is_parsed_and_checked() {
        assert_eq!(parse_loudness(&json!({})).expect("unset"), None);
        assert_eq!(parse_loudness(&json!({ "audio": { "loudness": -14 } })).expect("a target"), Some(-14.0));
        assert_eq!(parse_loudness(&json!({ "audio": {} })).expect("no target"), None);
        assert!(parse_loudness(&json!({ "audio": { "loudness": 3 } })).is_err());
        assert!(parse_loudness(&json!({ "audio": 3 })).is_err());
    }

    #[test]
    fn audio_envelopes_and_loops_are_parsed_and_checked() {
        let audio = |patch: Value| -> Result<AudioClip, String> {
            let mut data = json!({ "src": "clip.wav", "start": 0.5, "volume": 1.0 });
            for (key, value) in patch.as_object().expect("an object") {
                data[key] = value.clone();
            }
            parse_audio(&data).map(|(clip, _)| clip)
        };
        let clip = audio(json!({ "envelope": [[0, 0], [1.5, 1]], "loop": true })).expect("a playable envelope");
        assert_eq!(clip.envelope, [(0.0, 0.0), (1.5, 1.0)]);
        assert!(clip.looped);
        let many: Vec<Value> = (0..65).map(|index| json!([f64::from(index) / 100.0, 0.5])).collect();
        let error = audio(json!({ "envelope": many })).expect_err("65 points are rejected");
        assert!(error.contains("at most 64"), "{error}");
        let plain = audio(json!({ "envelope": null })).expect("no envelope");
        assert!(plain.envelope.is_empty() && !plain.looped);

        for (patch, needle) in [
            (json!({ "envelope": [[0.5, 1]] }), "start at time 0"),
            (json!({ "envelope": [[0, 1], [0, 0.5]] }), "must increase"),
            (json!({ "envelope": [[0, 4.5]] }), "between 0 and 4"),
            (json!({ "envelope": [[0]] }), "[seconds, gain]"),
            (json!({ "envelope": 3 }), "envelope"),
        ] {
            let error = audio(patch.clone()).expect_err("a bad envelope is rejected");
            assert!(error.contains(needle), "{patch}: {error}");
        }
    }
}
