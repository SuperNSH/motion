mod text;

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use nsh_core::{
    Edges, MountBatch, MountItem, Points, Size,
    animation::{AnimationOp, Animator, Finished},
    platform::{ColorScheme, Locale, TimeZone},
    time::Clock,
};
use nsh_engine::{Bundle, EngineConfig, EngineControl, EnvironmentPins, HostChannel, LocalEngine, MountSink};
use serde_json::{Value, json};
use text::{StubLayout, StubTextEngine};

const FPS: u64 = 30;
const WIDTH: f32 = 1920.0;
const HEIGHT: f32 = 1080.0;

/// The wall time the spike's manual clock starts at, so Date.now and
/// performance.now repeat.
fn manual_start() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_700_000_000)
}

fn frame_time(k: u32) -> f64 {
    f64::from(k) / FPS as f64
}

fn frame_duration(k: u32) -> Duration {
    Duration::from_nanos(u64::from(k) * 1_000_000_000 / FPS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Comp {
    Native,
    Frame,
    ProbeHost,
    ProbeRaf,
    Variants,
    Stateful,
    Random,
}

impl Comp {
    fn parse(name: &str) -> Option<Comp> {
        Some(match name {
            "native" | "a" => Comp::Native,
            "frame" | "b" => Comp::Frame,
            "probe-host" => Comp::ProbeHost,
            "probe-raf" => Comp::ProbeRaf,
            "variants" => Comp::Variants,
            "stateful" => Comp::Stateful,
            "random" => Comp::Random,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Comp::Native => "native",
            Comp::Frame => "frame",
            Comp::ProbeHost => "probe-host",
            Comp::ProbeRaf => "probe-raf",
            Comp::Variants => "variants",
            Comp::Stateful => "stateful",
            Comp::Random => "random",
        }
    }

    fn entry(self) -> &'static str {
        match self {
            Comp::Native => "compositions/native.tsx",
            Comp::Frame => "compositions/frame.tsx",
            Comp::ProbeHost => "compositions/probe-host.tsx",
            Comp::ProbeRaf => "compositions/probe-raf.tsx",
            Comp::Variants => "compositions/variants.tsx",
            Comp::Stateful => "compositions/stateful.tsx",
            Comp::Random => "compositions/random.tsx",
        }
    }

    /// The probe asks the host for each frame; the real compositions do not.
    fn delivers_frames(self) -> bool {
        matches!(self, Comp::ProbeHost)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Single,
    Interleaved,
    Chunked,
}

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut command = "bench";
    let mut comp = Comp::Native;
    let mut frames: u32 = 120;
    let mut workers: usize = 1;
    let mut mode = Mode::Single;
    let mut warm = false;
    let mut mem: usize = 4;
    let mut hashes = true;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "bench" | "mem" | "random" | "variants" => command = arg,
            "--comp" => {
                i += 1;
                comp = Comp::parse(args.get(i).ok_or("--comp needs a value")?)
                    .ok_or_else(|| format!("unknown composition {}", args[i]))?;
            }
            "--frames" => {
                i += 1;
                frames = args.get(i).ok_or("--frames needs a value")?.parse().map_err(|_| "bad --frames")?;
            }
            "--workers" => {
                i += 1;
                workers = args.get(i).ok_or("--workers needs a value")?.parse().map_err(|_| "bad --workers")?;
            }
            "--mode" => {
                i += 1;
                mode = match args.get(i).map(String::as_str) {
                    Some("single") => Mode::Single,
                    Some("interleaved") => Mode::Interleaved,
                    Some("chunked") => Mode::Chunked,
                    other => return Err(format!("bad --mode {other:?}")),
                };
            }
            "--warm" => warm = true,
            "--engines" => {
                i += 1;
                mem = args.get(i).ok_or("--engines needs a value")?.parse().map_err(|_| "bad --engines")?;
            }
            "--no-hashes" => hashes = false,
            other => return Err(format!("unknown argument {other}")),
        }
        i += 1;
    }

    match command {
        "mem" => mem_run(comp, mem),
        "random" => random_run(),
        "variants" => variants_run(),
        _ => bench(comp, frames, workers, mode, warm, hashes),
    }
}

// ---------------------------------------------------------------- building

/// The same build `nsh_testing::compile_tsx` does, with an optional source
/// prelude prepended to the bundled entry before QuickJS bytecode is made.
fn build(entry: &str, prelude: Option<&str>) -> Result<Bundle, String> {
    let sets = Vec::new();
    let bundled = nsh_bundler::bundle(&nsh_bundler::BundleOptions {
        entry: entry.into(),
        minify: false,
        split: false,
        ui_sets: sets.clone(),
        development: true,
        asset_root_from: None,
        ..Default::default()
    })
    .map_err(|e| format!("{entry}: {e}"))?;
    let code = match prelude {
        Some(prelude) => format!("{prelude}\n{}", bundled.code),
        None => bundled.code.clone(),
    };
    let bytecode = nsh_js::compile_bytecode_with(&code, false, &sets).map_err(|e| format!("{entry}: {e}"))?;
    let capabilities = bundled.capabilities.map(|c| c.to_json().to_string());
    // SAFETY: compiled by this runtime just now from the app's sources.
    let bundle = unsafe { Bundle::bytecode(bytecode) }
        .with_capabilities_json(capabilities.as_deref())
        .map_err(|e| format!("{entry}: {e}"))?
        .with_links(bundled.links)
        .with_main_window(bundled.main_window.as_deref())
        .with_application(bundled.application.as_deref());
    Ok(bundle)
}

// ---------------------------------------------------------------- the sink

#[derive(Default)]
struct SinkStats {
    batches: AtomicU64,
    items: AtomicU64,
    frame_requests: AtomicU64,
    errors: Mutex<Vec<String>>,
}

struct RecordingSink {
    batches: Arc<Mutex<Vec<MountBatch>>>,
    stats: Arc<SinkStats>,
}

impl MountSink for RecordingSink {
    fn submit(&self, batch: MountBatch) {
        self.stats.batches.fetch_add(1, Ordering::Relaxed);
        self.stats.items.fetch_add(batch.items.len() as u64, Ordering::Relaxed);
        self.batches.lock().unwrap().push(batch);
    }

    fn request_frame(&self) {
        self.stats.frame_requests.fetch_add(1, Ordering::Relaxed);
    }

    fn report_error(&self, message: &str) {
        self.stats.errors.lock().unwrap().push(message.to_owned());
    }
}

// ---------------------------------------------------------------- engine

struct StepStats {
    engine: Duration,
    hash: Duration,
    batches: usize,
    items: usize,
    digest: Option<String>,
}

struct Engine {
    engine: LocalEngine<StubTextEngine>,
    control: EngineControl,
    sink_batches: Arc<Mutex<Vec<MountBatch>>>,
    stats: Arc<SinkStats>,
    host: HostChannel,
    /// Host events the probe's listener saw (its `host.post` reaches Rust).
    host_seen: Arc<AtomicU64>,
    clock: Clock,
    epoch: Instant,
    animator: Animator,
    nodes: BTreeSet<u32>,
    /// Batches applied since the last frame was hashed.
    frame_batches: Vec<MountBatch>,
    variants: BTreeSet<String>,
}

impl Engine {
    fn start(bundle: &Bundle, comp: Comp) -> Result<Engine, String> {
        let clock = Clock::manual(manual_start());
        let sink_batches = Arc::new(Mutex::new(Vec::new()));
        let stats = Arc::new(SinkStats::default());
        let sink = RecordingSink { batches: sink_batches.clone(), stats: stats.clone() };
        let host = HostChannel::new();
        let host_seen = Arc::new(AtomicU64::new(0));
        if comp == Comp::ProbeHost {
            let seen = host_seen.clone();
            host.handle("seen", move |_call| {
                seen.fetch_add(1, Ordering::Relaxed);
            });
        }
        let viewport = Size::new(Points(WIDTH), Points(HEIGHT));
        let mut config = EngineConfig::new(bundle.clone());
        config.viewport = viewport;
        config.clock = clock.clone();
        config.host = host.clone();
        config.content_culling = false;
        config.environment.window = viewport;
        config.environment.pixel_ratio = 1.0;
        config.environment.color_scheme = ColorScheme::Light;
        config.environment.reduce_motion = false;
        let mut pinned = EnvironmentPins::default();
        pinned.locale = Some(Locale::EN_US);
        pinned.time_zone = Some(TimeZone::UTC);
        pinned.reduce_motion = Some(false);
        pinned.safe_area = Some(Edges::default());
        config.pinned = pinned;
        let engine =
            LocalEngine::start(config, StubTextEngine, sink).ok_or_else(|| "the engine did not start".to_owned())?;
        let epoch = clock.now();
        let control = engine.control();
        let mut engine = Engine {
            engine,
            control,
            sink_batches,
            stats,
            host,
            host_seen,
            clock,
            epoch,
            animator: Animator::default(),
            nodes: BTreeSet::new(),
            frame_batches: Vec::new(),
            variants: BTreeSet::new(),
        };
        engine.settle()?;
        engine.drain();
        if let Some(error) = engine.stats.errors.lock().unwrap().first() {
            return Err(format!("the app failed: {error}"));
        }
        if let Ok(ms) = std::env::var("G1_START_DELAY_MS") {
            std::thread::sleep(Duration::from_millis(ms.parse().unwrap_or(0)));
        }
        // The first tick fixes every animation's start at t = 0.
        engine.animator.tick(0.0);
        Ok(engine)
    }

    fn settle(&mut self) -> Result<bool, String> {
        for _ in 0..64 {
            let idle = Arc::new(AtomicU64::new(0));
            let done = idle.clone();
            self.control.flush(move |is_idle| {
                done.store(u64::from(is_idle), Ordering::SeqCst);
            });
            self.engine.pump();
            if idle.load(Ordering::SeqCst) == 1 {
                return Ok(true);
            }
        }
        Err("the engine never went idle".into())
    }

    fn drain(&mut self) {
        let batches = std::mem::take(&mut *self.sink_batches.lock().unwrap());
        for batch in batches {
            for item in &batch.items {
                match item {
                    MountItem::Animation(op) => track_animation(op, &mut self.nodes),
                    MountItem::AnimationBindings { bindings, .. } => {
                        for (_, node) in bindings {
                            self.nodes.insert(*node);
                        }
                    }
                    _ => {}
                }
            }
            for item in &batch.items {
                self.variants.insert(variant_name(item).to_owned());
                self.animator.apply(item);
            }
            self.frame_batches.push(batch);
        }
    }

    fn advance_to(&mut self, k: u32) -> Result<(), String> {
        let now = self.clock.now();
        let target = self.epoch + frame_duration(k);
        let by = target.saturating_duration_since(now);
        let ran = Arc::new(AtomicU64::new(0));
        let done = ran.clone();
        self.control.advance_clock(by, move || {
            done.store(1, Ordering::SeqCst);
        });
        self.engine.pump();
        if ran.load(Ordering::SeqCst) == 0 {
            return Err(format!("advance_clock to frame {k} was withdrawn"));
        }
        Ok(())
    }

    fn step(&mut self, k: u32, deliver: bool, hash: bool) -> Result<StepStats, String> {
        let started = Instant::now();
        if k > 0 {
            self.frame_batches.clear();
            self.advance_to(k)?;
        }
        // A display frame at t_k: runs requestAnimationFrame at the clock's
        // time, which the rAF frame source reads back as the frame index.
        self.control.frame();
        self.engine.pump();
        if deliver {
            self.host.send("frame", json!(k)).map_err(|e| format!("host.send frame {k}: {e}"))?;
        }
        self.settle()?;
        self.drain();
        self.animator.tick(frame_time(k));
        let mut finished = Vec::new();
        for _ in 0..8 {
            if self.animator.finished.is_empty() {
                break;
            }
            let pending = std::mem::take(&mut self.animator.finished);
            finished.extend(pending.iter().copied());
            self.control.animations_finished(pending);
            self.settle()?;
            self.drain();
            self.animator.tick(frame_time(k));
        }
        let engine_time = started.elapsed();
        let mut hash_time = Duration::ZERO;
        let digest = if hash {
            let started = Instant::now();
            let digest = self.digest(&finished);
            hash_time = started.elapsed();
            Some(digest)
        } else {
            None
        };
        Ok(StepStats {
            engine: engine_time,
            hash: hash_time,
            batches: self.frame_batches.len(),
            items: self.frame_batches.iter().map(|b| b.items.len()).sum(),
            digest,
        })
    }

    fn digest(&mut self, finished: &[Finished]) -> String {
        let mut h = blake3::Hasher::new();
        for batch in &self.frame_batches {
            h.update(b"batch");
            h.update(&(batch.items.len() as u64).to_le_bytes());
            for item in &batch.items {
                let text = format!("{item:?}");
                h.update(&(text.len() as u64).to_le_bytes());
                h.update(text.as_bytes());
                if let MountItem::Text { layout, .. } = item {
                    match layout.downcast::<StubLayout>() {
                        Some(layout) => {
                            let text = format!("{layout:?}");
                            h.update(&(text.len() as u64).to_le_bytes());
                            h.update(text.as_bytes());
                        }
                        None => {
                            h.update(b"foreign-layout");
                        }
                    }
                }
            }
        }
        h.update(b"values");
        let mut values: BoundValues = Vec::new();
        self.animator.write(Some, |id, value, args| values.push((id, value, args.to_vec())));
        values.sort_by_key(|(id, _, _)| *id);
        for (id, value, args) in values {
            h.update(&id.to_le_bytes());
            hash_anim_values(&mut h, &value);
            for (slot, arg) in args {
                h.update(&slot.to_le_bytes());
                h.update(&arg.number().to_bits().to_le_bytes());
            }
        }
        h.update(b"nodes");
        for node in &self.nodes {
            h.update(&node.to_le_bytes());
            h.update(&self.animator.value(*node).to_bits().to_le_bytes());
        }
        h.update(b"finished");
        for f in finished {
            h.update(&f.animation.to_le_bytes());
            h.update(&[u8::from(f.finished)]);
            let value = f.value.unwrap_or(f32::NAN);
            h.update(&value.to_bits().to_le_bytes());
        }
        h.finalize().to_hex().to_string()
    }

    fn texts(&self) -> Vec<String> {
        let mut texts = Vec::new();
        for batch in &self.frame_batches {
            for item in &batch.items {
                if let MountItem::Text { text, .. } = item {
                    texts.push(text.text.clone());
                }
            }
        }
        texts
    }
}

type BoundValues = Vec<(u32, nsh_core::animation::AnimValues, Vec<(u16, nsh_core::animation::AnimationValue)>)>;

fn hash_anim_values(h: &mut blake3::Hasher, value: &nsh_core::animation::AnimValues) {
    let opacity = value.opacity.map(f32::to_bits).unwrap_or(u32::MAX);
    h.update(&opacity.to_le_bytes());
    let background = value.background.map(|c| c.0).unwrap_or(u32::MAX);
    h.update(&background.to_le_bytes());
    let border = value.border_color.map(|c| c.0).unwrap_or(u32::MAX);
    h.update(&border.to_le_bytes());
    let color = value.color.map(|c| c.0).unwrap_or(u32::MAX);
    h.update(&color.to_le_bytes());
    for transform in value.transform {
        h.update(&transform.map(f32::to_bits).unwrap_or(u32::MAX).to_le_bytes());
    }
}

fn track_animation(op: &AnimationOp, nodes: &mut BTreeSet<u32>) {
    use AnimationOp::*;
    match op {
        CreateValue { node, .. }
        | CreateInterpolate { node, .. }
        | CreateDiffClamp { node, .. }
        | CreateMath { node, .. }
        | SetOutput { node, .. }
        | Set { node, .. }
        | Start { node, .. }
        | Stop { node }
        | Release { node }
        | SetOffset { node, .. }
        | FlattenOffset { node }
        | ExtractOffset { node }
        | Read { node, .. } => {
            nodes.insert(*node);
        }
        StartComposite { spec, .. } => {
            let mut found = Vec::new();
            spec.nodes(&mut found);
            nodes.extend(found);
        }
        ResetComposite { .. } | ReleaseComposite { .. } | StopAnimation { .. } => {}
    }
}

// ---------------------------------------------------------------- bench

struct Plan {
    mode: Mode,
    worker: usize,
    workers: usize,
    frames: u32,
    warm: bool,
}

impl Plan {
    fn owns(&self, k: u32) -> bool {
        match self.mode {
            Mode::Single => true,
            Mode::Interleaved => k as usize % self.workers == self.worker,
            Mode::Chunked => {
                let (start, end) = self.chunk();
                k >= start && k < end
            }
        }
    }

    fn chunk(&self) -> (u32, u32) {
        let chunk = self.frames.div_ceil(self.workers as u32);
        let start = chunk * self.worker as u32;
        (start, (start + chunk).min(self.frames))
    }

    fn loop_range(&self) -> (u32, u32) {
        match self.mode {
            Mode::Single => (0, self.frames),
            Mode::Interleaved => (0, self.frames),
            Mode::Chunked if self.warm => self.chunk(),
            Mode::Chunked => (0, self.chunk().1),
        }
    }

    fn first_owned(&self) -> u32 {
        match self.mode {
            Mode::Single => 0,
            Mode::Interleaved => self.worker as u32,
            Mode::Chunked => self.chunk().0,
        }
    }

    /// Interleaved workers render their own frames after a warm-up to the
    /// first one; frames between are skipped (the clock jumps over them).
    fn renders(&self, k: u32) -> bool {
        match self.mode {
            Mode::Single | Mode::Chunked => true,
            Mode::Interleaved => k <= self.first_owned() || self.owns(k),
        }
    }
}

#[derive(Clone)]
struct FrameDigest {
    frame: u32,
    hash: String,
    batches: usize,
    items: usize,
}

struct WorkerResult {
    frames: Vec<FrameDigest>,
    replayed: u32,
    start_ms: f64,
    wall_ms: f64,
    engine_ms: f64,
    hash_ms: f64,
    sink_batches: u64,
    sink_items: u64,
    frame_requests: u64,
    host_seen: u64,
    variants: Vec<String>,
    errors: Vec<String>,
}

fn run_worker(bundle: Bundle, comp: Comp, plan: Plan) -> Result<WorkerResult, String> {
    let started = Instant::now();
    let mut engine = Engine::start(&bundle, comp)?;
    let start_ms = started.elapsed().as_secs_f64() * 1000.0;
    let (from, to) = plan.loop_range();
    let wall = Instant::now();
    let mut frames = Vec::new();
    let mut replayed = 0;
    let mut engine_ns = 0_u128;
    let mut hash_ns = 0_u128;
    for k in from..to {
        let owns = plan.owns(k);
        if !plan.renders(k) {
            engine.advance_to(k)?;
            replayed += 1;
            continue;
        }
        let deliver = comp.delivers_frames();
        let stats = engine.step(k, deliver, owns)?;
        engine_ns += stats.engine.as_nanos();
        hash_ns += stats.hash.as_nanos();
        if owns {
            frames.push(FrameDigest {
                frame: k,
                hash: stats.digest.unwrap_or_default(),
                batches: stats.batches,
                items: stats.items,
            });
        } else {
            replayed += 1;
        }
    }
    let stats = engine.stats.clone();
    let host_seen = engine.host_seen.load(Ordering::Relaxed);
    let variants = engine.variants.iter().cloned().collect::<Vec<_>>();
    drop(engine);
    Ok(WorkerResult {
        frames,
        replayed,
        start_ms,
        wall_ms: wall.elapsed().as_secs_f64() * 1000.0,
        engine_ms: engine_ns as f64 / 1e6,
        hash_ms: hash_ns as f64 / 1e6,
        sink_batches: stats.batches.load(Ordering::Relaxed),
        sink_items: stats.items.load(Ordering::Relaxed),
        frame_requests: stats.frame_requests.load(Ordering::Relaxed),
        host_seen,
        variants,
        errors: stats.errors.lock().unwrap().clone(),
    })
}

fn bench(comp: Comp, frames: u32, workers: usize, mode: Mode, warm: bool, hashes: bool) -> Result<(), String> {
    let compile_started = Instant::now();
    let mut bundle = nsh_testing::compile_tsx(comp.entry(), &[])?;
    if comp.delivers_frames() {
        bundle = bundle.with_capabilities_json(Some(r#"{"host":true}"#)).map_err(|e| e.to_string())?;
    }
    let compile_ms = compile_started.elapsed().as_secs_f64() * 1000.0;

    let baseline =
        run_worker(bundle.clone(), comp, Plan { mode: Mode::Single, worker: 0, workers: 1, frames, warm: false })?;

    let mut results = Vec::new();
    if workers > 1 {
        let mut handles = Vec::new();
        for worker in 0..workers {
            let bundle = bundle.clone();
            let plan = Plan { mode, worker, workers, frames, warm };
            handles.push(std::thread::spawn(move || run_worker(bundle, comp, plan)));
        }
        for handle in handles {
            results.push(handle.join().map_err(|_| "a worker panicked".to_owned())??);
        }
    }

    let baseline_by_frame: BTreeMap<u32, &FrameDigest> = baseline.frames.iter().map(|f| (f.frame, f)).collect();
    let mut comparison = Vec::new();
    let mut all_match = true;
    for (worker, result) in results.iter().enumerate() {
        let mut mismatches = Vec::new();
        for frame in &result.frames {
            match baseline_by_frame.get(&frame.frame) {
                Some(expected) if expected.hash == frame.hash => {}
                Some(expected) => mismatches.push(json!({
                    "frame": frame.frame,
                    "expected": expected.hash,
                    "actual": frame.hash,
                })),
                None => mismatches.push(json!({ "frame": frame.frame, "expected": null, "actual": frame.hash })),
            }
        }
        if !mismatches.is_empty() {
            all_match = false;
        }
        comparison.push(json!({
            "worker": worker,
            "frames": result.frames.len(),
            "replayed": result.replayed,
            "mismatches": mismatches,
            "match": mismatches.is_empty(),
        }));
    }

    let render = |r: &WorkerResult| {
        let counted = (r.frames.len() + r.replayed as usize).max(1) as f64;
        json!({
            "frames": r.frames.len(),
            "replayed": r.replayed,
            "start_ms": round(r.start_ms),
            "wall_ms": round(r.wall_ms),
            "engine_ms": round(r.engine_ms),
            "hash_ms": round(r.hash_ms),
            "engine_ms_per_frame": round(r.engine_ms / counted),
            "hash_ms_per_frame": round(r.hash_ms / counted),
            "batches": r.frames.iter().map(|f| f.batches).sum::<usize>(),
            "items": r.frames.iter().map(|f| f.items).sum::<usize>(),
            "sink_batches": r.sink_batches,
            "sink_items": r.sink_items,
            "frame_requests": r.frame_requests,
            "host_seen": r.host_seen,
            "variants": r.variants,
            "errors": r.errors,
            "hashes": if hashes {
                Value::Array(r.frames.iter().map(|f| json!(f.hash)).collect())
            } else {
                Value::Null
            },
            "frames_detail": if hashes {
                Value::Array(r.frames.iter().map(|f| json!({
                    "frame": f.frame,
                    "hash": f.hash,
                    "batches": f.batches,
                    "items": f.items,
                })).collect())
            } else {
                Value::Null
            },
        })
    };

    let output = json!({
        "composition": comp.name(),
        "entry": comp.entry(),
        "fps": FPS,
        "frames": frames,
        "viewport": [WIDTH, HEIGHT],
        "compile_ms": round(compile_ms),
        "single": render(&baseline),
        "workers": results.iter().map(render).collect::<Vec<_>>(),
        "mode": match mode {
            Mode::Single => "single",
            Mode::Interleaved => "interleaved",
            Mode::Chunked => "chunked",
        },
        "warm": warm,
        "workers_requested": workers,
        "comparison": comparison,
        "all_match": all_match,
    });
    println!("{}", serde_json::to_string_pretty(&output).unwrap());
    Ok(())
}

fn variant_name(item: &MountItem) -> &'static str {
    use MountItem::*;
    match item {
        TreeOrder(_) => "TreeOrder",
        Create { .. } => "Create",
        TrackStates { .. } => "TrackStates",
        ProjectStates { .. } => "ProjectStates",
        Insert { .. } => "Insert",
        Remove { .. } => "Remove",
        Delete { .. } => "Delete",
        Frame { .. } => "Frame",
        Overflow { .. } => "Overflow",
        ViewStyle { .. } => "ViewStyle",
        Text { .. } => "Text",
        Events { .. } => "Events",
        Image { .. } => "Image",
        ScrollConfig { .. } => "ScrollConfig",
        ScrollContent { .. } => "ScrollContent",
        ScrollBy { .. } => "ScrollBy",
        LayoutDirection { .. } => "LayoutDirection",
        Appearance { .. } => "Appearance",
        Keymap(_) => "Keymap",
        StickyCells { .. } => "StickyCells",
        ScrollBehavior { .. } => "ScrollBehavior",
        Refreshing { .. } => "Refreshing",
        Canvas { .. } => "Canvas",
        Shader { .. } => "Shader",
        GpuView { .. } => "GpuView",
        ShaderTransition { .. } => "ShaderTransition",
        NavShader { .. } => "NavShader",
        ShaderInput { .. } => "ShaderInput",
        AnimationBindings { .. } => "AnimationBindings",
        Gestures { .. } => "Gestures",
        ViewProps { .. } => "ViewProps",
        AccessibilityLabel { .. } => "AccessibilityLabel",
        LayoutAnimation(_) => "LayoutAnimation",
        Animation(_) => "Animation",
        Input { .. } => "Input",
        InputValue { .. } => "InputValue",
        InputContent { .. } => "InputContent",
        ScreenConfig { .. } => "ScreenConfig",
        NativeProps { .. } => "NativeProps",
        ModalConfig { .. } => "ModalConfig",
        Component { .. } => "Component",
        ComponentPropSlots { .. } => "ComponentPropSlots",
        ComponentProps { .. } => "ComponentProps",
        Command { .. } => "Command",
    }
}

fn variants_run() -> Result<(), String> {
    let bundle = nsh_testing::compile_tsx(Comp::Variants.entry(), &[])?;
    let engine = Engine::start(&bundle, Comp::Variants)?;
    let mut names = BTreeSet::new();
    let mut seen = Vec::new();
    for batch in &engine.frame_batches {
        for item in &batch.items {
            names.insert(variant_name(item));
            if matches!(item, MountItem::Create { .. } | MountItem::Image { .. } | MountItem::Text { .. }) {
                seen.push(format!("{item:?}"));
            }
        }
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "variants": names.into_iter().collect::<Vec<_>>(),
            "items": seen,
            "texts": engine.texts(),
        }))
        .unwrap()
    );
    Ok(())
}

fn round(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

// ---------------------------------------------------------------- memory

fn rss_kb() -> u64 {
    let pid = std::process::id().to_string();
    let output = std::process::Command::new("ps").args(["-o", "rss=", "-p", &pid]).output();
    match output {
        Ok(output) => String::from_utf8_lossy(&output.stdout).trim().parse().unwrap_or(0),
        Err(_) => 0,
    }
}

fn mem_run(comp: Comp, engines: usize) -> Result<(), String> {
    let bundle = nsh_testing::compile_tsx(comp.entry(), &[])?;
    let base = rss_kb();
    let mut held = Vec::new();
    let mut samples = Vec::new();
    for n in 0..engines {
        let engine = Engine::start(&bundle, comp)?;
        held.push(engine);
        let rss = rss_kb();
        samples.push(json!({
            "engines": n + 1,
            "rss_kb": rss,
            "delta_kb": rss.saturating_sub(base),
        }));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "composition": comp.name(),
            "baseline_kb": base,
            "samples": samples,
        }))
        .unwrap()
    );
    drop(held);
    Ok(())
}

// ---------------------------------------------------------------- random

/// A seedable xorshift32 PRNG over Math.random. Two 32-bit outputs make one
/// 53-bit double, exactly as IEEE 754 can carry. Prepended to the bundle, it
/// runs before any app module code.
const PRNG_PRELUDE: &str = r#"(() => {
  let seed = 0x2545f491;
  const next = () => {
    seed ^= seed << 13; seed >>>= 0;
    seed ^= seed >>> 17;
    seed ^= seed << 5; seed >>>= 0;
    return seed;
  };
  Math.random = () => (next() * 0x200000 + (next() >>> 11)) / 9007199254740992;
})();"#;

fn random_run() -> Result<(), String> {
    let plain = build(Comp::Random.entry(), None)?;
    let seeded = build(Comp::Random.entry(), Some(PRNG_PRELUDE))?;
    let first = random_once(&plain)?;
    std::thread::sleep(Duration::from_millis(20));
    let second = random_once(&plain)?;
    let fixed_first = random_once(&seeded)?;
    std::thread::sleep(Duration::from_millis(20));
    let fixed_second = random_once(&seeded)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "source": comp_source(),
            "prelude": PRNG_PRELUDE,
            "without_prelude": {
                "run1": first,
                "run2": second,
                "same": first == second,
            },
            "with_prelude": {
                "run1": fixed_first,
                "run2": fixed_second,
                "same": fixed_first == fixed_second,
            },
        }))
        .unwrap()
    );
    Ok(())
}

fn comp_source() -> String {
    std::fs::read_to_string(Comp::Random.entry()).unwrap_or_default()
}

fn random_once(bundle: &Bundle) -> Result<Vec<String>, String> {
    let engine = Engine::start(bundle, Comp::Random)?;
    Ok(engine.texts())
}
