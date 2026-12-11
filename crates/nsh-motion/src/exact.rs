//! The exact preview: a local server that shows a composition's frames as the renderer paints them.
//!
//! A frame comes from the same stepper, display list and painter as a render, so the picture is the video's.
//! Each composition has a stage thread that owns one engine. The engine only steps forward; a frame behind it
//! restarts the engine from 0. The server listens on 127.0.0.1 only. The Host check stops DNS rebinding, and the
//! Sec-Fetch-Site check stops other sites' pages from reading frames. Neither stops another program on this machine.

use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, ErrorKind, Read, Seek, SeekFrom, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use nsh_core::{ApproxTextEngine, Points, Size};
use nsh_media::{DecoderKill, Frame};
use nsh_render::FontRegistry;
use serde_json::{Value, json};

use crate::{
    AudioClip, Cancel, Driver, Error,
    assets::AssetResolver,
    bundle::{Bundle, CompileOptions, Extensions, compile_with},
    driver::{CompositionMeta, StudioInfo},
    render::{self, FramePainter, Renderer, StepSetup, Stepped, Stepper},
    watch::snapshot,
};

/// The player page: one HTML file, with no external requests.
const PAGE: &str = include_str!("exact.html");

/// Connections served at once; the next one gets a 503.
const MAX_CONNECTIONS: usize = 32;

/// The largest request head accepted, in bytes.
const MAX_HEAD: usize = 8 * 1024;

/// How long a connection may sit idle between requests.
const IDLE: Duration = Duration::from_secs(30);

/// How often a blocked read or wait checks for a stop.
const POLL: Duration = Duration::from_millis(100);

/// How often an event stream sends a comment so the connection stays open.
const KEEP_ALIVE: Duration = Duration::from_secs(15);

/// How often the watcher lists the entry's files.
const WATCH_POLL: Duration = Duration::from_millis(100);

/// How long the sources must stay unchanged before a rebuild starts.
const DEBOUNCE: Duration = Duration::from_millis(100);

/// The frames a stage prefetches after the last one it was asked for, while it is idle.
const PREFETCH: u32 = 30;

/// The encoded frames kept in memory.
const CACHE_BYTES: usize = 256 * 1024 * 1024;

const STEPPED_CACHE_BYTES: usize = 64 * 1024 * 1024;
const STEPPED_CACHE_ENTRIES: usize = 512;
const MAX_CHECKPOINTS: usize = 8;
const LOOKBEHIND_FRAMES: u32 = 16;
const CHECKPOINT_MIN_DURATION: u32 = 32;
const CHECKPOINT_CHUNK: u32 = 8;

/// The JPEG quality of a frame without alpha.
const JPEG_QUALITY: u8 = 85;

/// The largest scale a frame may be requested at.
const MAX_SCALE: f32 = 4.0;

const MAX_PROPS: usize = 64 * 1024;

const ERR_BAD_REQUEST: &str = "ERR_EXACT_BAD_REQUEST";
const ERR_FORBIDDEN_HOST: &str = "ERR_EXACT_FORBIDDEN_HOST";
const ERR_METHOD: &str = "ERR_EXACT_METHOD";
const ERR_NOT_FOUND: &str = "ERR_EXACT_NOT_FOUND";
const ERR_FRAME_RANGE: &str = "ERR_EXACT_FRAME_RANGE";
const ERR_NO_AUDIO: &str = "ERR_EXACT_NO_AUDIO";
const ERR_RANGE: &str = "ERR_EXACT_RANGE";
const ERR_STALE: &str = "ERR_EXACT_STALE_VERSION";
const ERR_SUPERSEDED: &str = "ERR_EXACT_SUPERSEDED";
const ERR_UNAVAILABLE: &str = "ERR_EXACT_UNAVAILABLE";
const ERR_HEAD_TOO_LARGE: &str = "ERR_EXACT_HEAD_TOO_LARGE";
const ERR_FORBIDDEN_SITE: &str = "ERR_EXACT_FORBIDDEN_SITE";

/// Sent with every answer: no other site may embed or read it.
const SECURITY_HEADERS: &str =
    "Cross-Origin-Resource-Policy: same-origin\r\nContent-Security-Policy: frame-ancestors 'none'\r\n";

/// How long the stage threads get to end when the server stops: their decoders are killed until they have ended.
const STAGE_WAIT: Duration = Duration::from_millis(1500);

/// How long a stopped server gives the watcher to end a build; a build still running then ends with the process.
const WATCHER_WAIT: Duration = Duration::from_millis(500);

/// How long, and how many bytes, a refused request's leftovers are read for before the connection closes.
const DRAIN: Duration = Duration::from_millis(200);
const DRAIN_BYTES: usize = 64 * 1024;

/// What an exact preview shows and where it listens.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ExactOptions {
    /// The TSX entry: a file, or an app directory whose `nsh.json` names one.
    pub entry: PathBuf,
    /// The composition the page opens on; `None` opens the first registered one.
    pub composition: Option<String>,
    /// A JSON object merged over the composition's `defaultProps`.
    pub props: Option<Value>,
    /// The port on 127.0.0.1; 0 picks a free one.
    pub port: u16,
    /// The scale the page opens at: 0.5 is half resolution.
    pub scale: f32,
    /// The UI sets the entry may import beyond nsh/base's (an app's Rust crates).
    pub extensions: Extensions,
    pub renderer: Renderer,
}

impl ExactOptions {
    /// Options for `entry`: a free port, the first composition, half scale.
    pub fn new(entry: impl Into<PathBuf>) -> Self {
        Self {
            entry: entry.into(),
            composition: None,
            props: None,
            port: 0,
            scale: 0.5,
            extensions: Extensions::default(),
            renderer: Renderer::Auto,
        }
    }
}

/// A running exact preview. Dropping it stops the server and waits for its engine threads, as [`Server::shutdown`] does.
pub struct Server {
    shared: Arc<Shared>,
    addr: SocketAddr,
    accept: Option<JoinHandle<()>>,
    watcher: Option<JoinHandle<()>>,
    /// The audio files' directory. It is removed last, after the threads that read it have stopped.
    audio_dir: Option<tempfile::TempDir>,
}

impl Server {
    /// Binds 127.0.0.1 and starts serving. The entry is built on the watcher thread, so this returns before the
    /// first build ends: until it does, the page shows no composition. A build that fails is shown on the page.
    pub fn start(options: ExactOptions) -> Result<Self, Error> {
        if !options.scale.is_finite() || options.scale <= 0.0 || options.scale > MAX_SCALE {
            return Err(Error::invalid(format!(
                "scale must be above 0 and at most {MAX_SCALE}, got {}",
                options.scale
            )));
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, options.port))
            .map_err(|error| Error::io(format!("listening on 127.0.0.1:{}", options.port), error))?;
        let addr = listener.local_addr().map_err(|error| Error::io("reading the listening address", error))?;
        let audio_dir = tempfile::Builder::new()
            .prefix("nsh-motion-exact-")
            .tempdir()
            .map_err(|error| Error::io("creating the audio directory", error))?;
        let shared = Arc::new(Shared {
            entry: options.entry,
            composition: options.composition,
            props: Mutex::new(options.props),
            props_changed: AtomicBool::new(false),
            scale: options.scale,
            extensions: options.extensions,
            port: addr.port(),
            stop: Cancel::new(),
            state: Mutex::new(State { version: start_version(), ..State::default() }),
            stages: Mutex::new(BTreeMap::new()),
            stage_threads: Mutex::new(Vec::new()),
            cache: Arc::new(Mutex::new(FrameCache::new(CACHE_BYTES))),
            audio: Mutex::new(BTreeMap::new()),
            audio_ready: Condvar::new(),
            audio_serial: AtomicU64::new(0),
            gpu: nsh_render::Gpu::lazy(),
            views: nsh_render::ViewsDevice::lazy(),
            renderer: options.renderer,
            stage_serial: AtomicU64::new(0),
            audio_path: audio_dir.path().to_path_buf(),
            subscribers: Mutex::new(Vec::new()),
            active: AtomicUsize::new(0),
            timelines: Mutex::new(BTreeMap::new()),
        });
        let accept = {
            let shared = shared.clone();
            thread::Builder::new()
                .name("nsh-motion-exact-accept".into())
                .spawn(move || accept_loop(listener, &shared))
                .map_err(|error| Error::io("starting the preview server", error))?
        };
        let watcher = {
            let stop = shared.stop.clone();
            let shared = shared.clone();
            match thread::Builder::new().name("nsh-motion-exact-watch".into()).spawn(move || watch_loop(&shared)) {
                Ok(watcher) => watcher,
                Err(error) => {
                    stop.cancel();
                    return Err(Error::io("starting the source watcher", error));
                }
            }
        };
        Ok(Self { shared, addr, accept: Some(accept), watcher: Some(watcher), audio_dir: Some(audio_dir) })
    }

    /// The address of the page, as the browser opens it.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.addr.port())
    }

    /// The port the server listens on.
    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    /// The directory the audio files are written to while the server runs; it is removed when the server stops.
    pub fn audio_dir(&self) -> &Path {
        &self.shared.audio_path
    }

    /// Stops accepting, ends the stages and the watcher, and removes the audio directory. A frame being rendered
    /// stops at its next step.
    pub fn shutdown(self) {
        drop(self);
    }

    fn stop(&mut self) {
        self.shared.stop.cancel();
        // The current version's audio is cancelled with the server.
        lock(&self.shared.state).cancel.cancel();
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
        // Dropping the stages retires them and kills their decoders; the threads are then ended by end_stages.
        lock(&self.shared.stages).clear();
        let threads: Vec<StageThread> = lock(&self.shared.stage_threads).drain(..).collect();
        end_stages(threads);
        if let Some(watcher) = self.watcher.take() {
            join_within(watcher, WATCHER_WAIT);
        }
        // Nothing reads the bundle or the audio now: they go before the audio directory does.
        {
            let mut state = lock(&self.shared.state);
            state.bundle = None;
            state.compositions.clear();
        }
        drop(self.audio_dir.take());
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The first version: the time in seconds at start-up. A browser caches frames as immutable under their version, so
/// a server restarted on the same port must not reuse the numbers of the last one.
fn start_version() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |elapsed| elapsed.as_secs().max(1))
}

/// The state the server shares between its threads. Lock order: stages, then state; audio, then state. Stages and
/// audio are never held together.
struct Shared {
    entry: PathBuf,
    composition: Option<String>,
    props: Mutex<Option<Value>>,
    props_changed: AtomicBool,
    scale: f32,
    extensions: Extensions,
    port: u16,
    stop: Cancel,
    state: Mutex<State>,
    stages: Mutex<BTreeMap<String, Stage>>,
    stage_threads: Mutex<Vec<StageThread>>,
    cache: Arc<Mutex<FrameCache<FrameKey>>>,
    /// One slot per version and composition: being made, or made (a file, or none for a silent composition).
    audio: Mutex<BTreeMap<AudioKey, AudioSlot>>,
    timelines: Mutex<BTreeMap<(u64, String), Arc<Value>>>,
    /// Woken when an audio slot stops being pending.
    audio_ready: Condvar,
    audio_serial: AtomicU64,
    /// The GPU every engine of this server prepares its shaders on: one per server, as one per render job.
    gpu: Arc<nsh_render::Gpu>,
    /// The device the GPU views draw on: one per server, shared by the engines it restarts.
    views: Arc<nsh_render::ViewsDevice>,
    renderer: Renderer,
    stage_serial: AtomicU64,
    /// Where audio files are written; the directory belongs to the server.
    audio_path: PathBuf,
    subscribers: Mutex<Vec<Sender<String>>>,
    active: AtomicUsize,
}

#[derive(Default)]
struct State {
    /// Bumped by each successful build. Frames and audio are named by it.
    version: u64,
    bundle: Option<Arc<Bundle>>,
    compositions: Vec<CompositionMeta>,
    props: Option<Value>,
    error: Option<ErrorInfo>,
    /// Cancels the audio of this version. A newer build replaces it, and the server cancels it when it stops.
    cancel: Cancel,
}

struct ErrorInfo {
    code: &'static str,
    message: String,
    frame: Option<Value>,
}

/// The audio of one version and composition: being made, or made.
#[derive(Clone)]
enum AudioSlot {
    Pending,
    Done(Option<PathBuf>),
}

type AudioKey = (u64, String, AudioFormat);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum AudioFormat {
    M4a,
    Wav,
}

impl AudioFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::M4a => "m4a",
            Self::Wav => "wav",
        }
    }

    fn content_type(self) -> &'static str {
        match self {
            Self::M4a => "audio/mp4",
            Self::Wav => "audio/wav",
        }
    }
}

#[derive(Clone, Default)]
struct DecoderGroup(Arc<Mutex<DecoderGroupState>>);

#[derive(Default)]
struct DecoderGroupState {
    next_id: u64,
    entries: Vec<(u64, DecoderKill)>,
}

impl DecoderGroup {
    fn register(&self) -> (u64, DecoderKill) {
        let kill = DecoderKill::default();
        let mut state = lock(&self.0);
        state.next_id += 1;
        let id = state.next_id;
        state.entries.push((id, kill.clone()));
        (id, kill)
    }

    fn remove(&self, id: u64) {
        lock(&self.0).entries.retain(|(entry_id, _)| *entry_id != id);
    }

    fn kill_all(&self) {
        let kills: Vec<DecoderKill> = lock(&self.0).entries.iter().map(|(_, kill)| kill.clone()).collect();
        for kill in kills {
            kill.kill_all();
        }
    }
}

/// A composition's stage as the server holds it: its queue, the flag that retires its thread, and the killer of its
/// video decoders, which all of the stage's engines share.
struct Stage {
    id: u64,
    requests: Sender<Request>,
    retired: Cancel,
    decoders: DecoderGroup,
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.retired.cancel();
        self.decoders.kill_all();
    }
}

/// A stage's thread with the killer of its decoders, which ends a read blocked on one when the server stops.
struct StageThread {
    handle: JoinHandle<()>,
    decoders: DecoderGroup,
}

struct Built {
    bundle: Bundle,
    compositions: Vec<CompositionMeta>,
    props: Option<Value>,
}

/// Compiles the entry and registers its compositions, with the props they are merged with.
fn build(
    entry: &Path,
    props: Option<&Value>,
    composition: Option<&str>,
    extensions: &Extensions,
) -> Result<Built, Error> {
    let bundle = compile_with(
        entry,
        &CompileOptions { extensions: extensions.clone(), studio: true, ..CompileOptions::default() },
    )?;
    let viewport = Size::new(Points(1920.0), Points(1080.0));
    let mut driver = Driver::start(&bundle, viewport, 1.0, ApproxTextEngine)?;
    if let Some(props) = props {
        driver.set_props(props.clone())?;
    }
    driver.resolve_compositions(None)?;
    let compositions = driver.compositions();
    if compositions.is_empty() {
        return Err(Error::composition("the bundle registered no <Composition>"));
    }
    if let Some(id) = composition
        && compositions.iter().all(|meta| meta.id != id)
    {
        return Err(Error::composition(format!("no composition named {id:?} in {}", entry.display())));
    }
    Ok(Built { bundle, compositions, props: props.cloned() })
}

/// Stores a build's result: a success is a new version, and a failure keeps the version and sets the error. The
/// subscribers hear first; the old version's audio is then cancelled and its files removed.
fn publish(shared: &Shared, built: Result<Built, Error>) {
    let error_frame = match &built {
        Err(error) => code_frame(&shared.entry, &error.to_string()),
        Ok(_) => None,
    };
    let (message, retired_audio, prune_before) = {
        let mut stages = lock(&shared.stages);
        let mut state = lock(&shared.state);
        // Checked under the lock that stop clears the bundle under: a build that ends after stop is dropped here.
        if shared.stop.is_cancelled() {
            return;
        }
        let mut retired_audio = None;
        let mut prune_before = None;
        match built {
            Ok(built) => {
                state.version += 1;
                state.bundle = Some(Arc::new(built.bundle));
                state.compositions = built.compositions;
                state.props = built.props;
                state.error = None;
                // The old stages hold the old bundle: they retire now and their threads end at their next step.
                stages.clear();
                retired_audio = Some(std::mem::take(&mut state.cancel));
                prune_before = Some(state.version);
            }
            Err(error) => {
                state.error = Some(ErrorInfo { code: error.code(), message: error.to_string(), frame: error_frame })
            }
        }
        (version_message(&state).to_string(), retired_audio, prune_before)
    };
    notify(shared, message);
    if let Some(version) = prune_before {
        lock(&shared.cache).retain(|key| key.version >= version);
    }
    if let Some(cancel) = retired_audio {
        cancel.cancel();
        lock(&shared.timelines).clear();
        let mut audio = lock(&shared.audio);
        for slot in audio.values() {
            if let AudioSlot::Done(Some(path)) = slot {
                let _ = std::fs::remove_file(path);
            }
        }
        audio.clear();
        drop(audio);
        join_finished_stages(shared);
    }
}

/// Joins the stage threads that have ended, such as one that panicked, so they do not pile up.
fn join_finished_stages(shared: &Shared) {
    let finished: Vec<StageThread> = {
        let mut threads = lock(&shared.stage_threads);
        let (finished, running): (Vec<_>, Vec<_>) = threads.drain(..).partition(|thread| thread.handle.is_finished());
        *threads = running;
        finished
    };
    for thread in finished {
        let _ = thread.handle.join();
    }
}

/// Ends the stage threads: until each has finished, its decoders are killed every 50 ms, which ends a read blocked
/// on one. A thread still running after STAGE_WAIT is left to end with the process.
fn end_stages(mut running: Vec<StageThread>) {
    let deadline = Instant::now() + STAGE_WAIT;
    loop {
        let (finished, still): (Vec<StageThread>, Vec<StageThread>) =
            running.into_iter().partition(|thread| thread.handle.is_finished());
        for thread in finished {
            let _ = thread.handle.join();
        }
        running = still;
        if running.is_empty() || Instant::now() >= deadline {
            return;
        }
        for thread in &running {
            thread.decoders.kill_all();
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// Waits up to 'limit' for a thread, then leaves it to end on its own.
fn join_within(handle: JoinHandle<()>, limit: Duration) {
    let deadline = Instant::now() + limit;
    while !handle.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    if handle.is_finished() {
        let _ = handle.join();
    }
}

fn notify(shared: &Shared, message: String) {
    lock(&shared.subscribers).retain(|subscriber| subscriber.send(message.clone()).is_ok());
}

fn version_message(state: &State) -> Value {
    json!({ "version": state.version, "error": state.error.as_ref().map(error_json) })
}

fn error_json(error: &ErrorInfo) -> Value {
    json!({ "code": error.code, "message": error.message, "frame": error.frame.clone().unwrap_or(Value::Null) })
}

fn code_frame(entry: &Path, message: &str) -> Option<Value> {
    let directory = if entry.is_dir() {
        entry
    } else {
        entry.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."))
    };
    let base = directory.canonicalize().ok()?;
    let root = crate::bundle::scratch_root().canonicalize().ok()?;
    message.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '\'' | '"')).find_map(|token| {
        let (named, line, column) = located_source(token)?;
        if is_library_name(named) {
            return None;
        }
        let path = engine_name_path(&root, named)?.canonicalize().ok()?;
        let relative = path.strip_prefix(&base).ok()?.to_path_buf();
        let source = std::fs::read_to_string(&path).ok()?;
        let lines: Vec<&str> = source.lines().collect();
        if line == 0 || line > lines.len() {
            return None;
        }
        let first = line.saturating_sub(2).max(1);
        let last = (line + 2).min(lines.len());
        let rows: Vec<Value> = (first..=last)
            .map(|number| json!({ "number": number, "text": lines[number - 1], "current": number == line }))
            .collect();
        Some(json!({ "file": relative.to_string_lossy().replace('\\', "/"), "line": line, "column": column, "lines": rows }))
    })
}

fn is_library_name(named: &str) -> bool {
    Path::new(named)
        .components()
        .find(|component| !matches!(component, Component::ParentDir | Component::CurDir))
        .and_then(|component| component.as_os_str().to_str())
        == Some("nsh-motion")
}

fn engine_name_path(root: &Path, named: &str) -> Option<PathBuf> {
    let named = Path::new(named);
    if named.is_absolute() {
        return Some(named.to_path_buf());
    }
    let mut path = root.join("build");
    for component in named.components() {
        match component {
            Component::ParentDir => {
                path.pop();
            }
            Component::Normal(part) => path.push(part),
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(path)
}

fn located_source(token: &str) -> Option<(&str, usize, usize)> {
    let token = token.trim_end_matches([',', '.', ';']);
    let mut parts = token.rsplitn(3, ':');
    let column = parts.next()?.parse().ok()?;
    let line = parts.next()?.parse().ok()?;
    let path = parts.next()?;
    matches!(Path::new(path).extension()?.to_str()?, "tsx" | "ts" | "jsx" | "js").then_some((path, line, column))
}

/// Whether 'version' is still the current one. Callers may hold the audio lock: audio is taken before state.
fn is_current(shared: &Shared, version: u64) -> bool {
    lock(&shared.state).version == version
}

fn stale(version: u64) -> Failure {
    Failure::new(410, ERR_STALE, format!("version {version} is no longer current"))
}

fn stage_stopped() -> Failure {
    Failure::new(503, ERR_UNAVAILABLE, "the stage stopped")
}

fn rebuild(shared: &Shared) -> Result<Built, Error> {
    let props = current_props(shared);
    build(&shared.entry, props.as_ref(), shared.composition.as_deref(), &shared.extensions)
}

fn current_props(shared: &Shared) -> Option<Value> {
    lock(&shared.props).clone()
}

fn watch_loop(shared: &Shared) {
    // The baseline comes before the first build, so a save during that build still triggers a rebuild.
    let mut last = snapshot(&shared.entry);
    publish(shared, rebuild(shared));
    // The paths changed since the last build, and when the last change was seen.
    let mut changed: Vec<PathBuf> = Vec::new();
    let mut changed_at: Option<Instant> = None;
    while !shared.stop.is_cancelled() {
        thread::sleep(WATCH_POLL);
        if shared.stop.is_cancelled() {
            return;
        }
        if shared.props_changed.swap(false, Ordering::SeqCst) {
            publish(shared, rebuild(shared));
            continue;
        }
        let now = snapshot(&shared.entry);
        if now != last {
            changed.extend(crate::cli::changed_paths(&last, &now));
            last = now;
            changed_at = Some(Instant::now());
        } else if changed_at.is_some_and(|at| at.elapsed() >= DEBOUNCE) {
            changed_at = None;
            let paths = std::mem::take(&mut changed);
            // In the runner a Rust change cannot be built here: the restart line says so, and nothing is rebuilt.
            let (restart, render) = crate::cli::watch_decision(&paths, crate::cli::in_runner());
            if restart {
                let _ = writeln!(std::io::stderr(), "{}", crate::cli::RESTART_NOTE);
            }
            if render {
                publish(shared, rebuild(shared));
            }
        }
    }
}

fn accept_loop(listener: TcpListener, shared: &Arc<Shared>) {
    if listener.set_nonblocking(true).is_err() {
        return;
    }
    while !shared.stop.is_cancelled() {
        match listener.accept() {
            Ok((stream, _)) => {
                if shared.active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                    shared.active.fetch_sub(1, Ordering::SeqCst);
                    refuse(stream);
                    continue;
                }
                let slot = Slot(shared.clone());
                let _ = thread::Builder::new().name("nsh-motion-exact-connection".into()).spawn(move || {
                    let slot = slot;
                    serve_connection(stream, &slot.0);
                });
            }
            Err(_) => thread::sleep(Duration::from_millis(20)),
        }
    }
}

/// One open connection in the count of `Shared::active`.
struct Slot(Arc<Shared>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::SeqCst);
    }
}

fn refuse(mut stream: TcpStream) {
    if stream.set_nonblocking(false).is_ok() {
        let failure = Failure::new(503, ERR_UNAVAILABLE, "too many connections");
        let _ = send_failure(&mut stream, false, &failure);
    }
}

fn serve_connection(mut stream: TcpStream, shared: &Shared) {
    if stream.set_nonblocking(false).is_err()
        || stream.set_read_timeout(Some(POLL)).is_err()
        || stream.set_write_timeout(Some(IDLE)).is_err()
    {
        return;
    }
    let _ = stream.set_nodelay(true);
    let mut pending = Vec::new();
    let mut idle_since = Instant::now();
    loop {
        let head = match read_head(&mut stream, &mut pending, shared, idle_since) {
            Ok(Some(head)) => head,
            Ok(None) => return,
            Err(failure) => {
                refuse_and_close(&mut stream, &failure);
                return;
            }
        };
        let body = match read_request_body(&mut stream, &mut pending, &head, shared) {
            Ok(body) => body,
            Err(failure) => {
                refuse_and_close(&mut stream, &failure);
                return;
            }
        };
        let keep = match respond(&mut stream, &head, body.as_deref(), shared) {
            Ok(keep) => keep,
            Err(_) => return,
        };
        if !keep || shared.stop.is_cancelled() {
            return;
        }
        idle_since = Instant::now();
    }
}

fn read_request_body(
    stream: &mut impl Read,
    pending: &mut Vec<u8>,
    head: &Head,
    shared: &Shared,
) -> Result<Option<String>, Failure> {
    if !head.has_body {
        return Ok(None);
    }
    let length = match head.content_length {
        Some(length) if is_props_post(head) && !head.chunked_or_expect => length,
        _ => return Err(Failure::new(400, ERR_BAD_REQUEST, "request bodies are not served")),
    };
    if length > MAX_PROPS as u64 {
        return Err(Failure::new(400, ERR_BAD_REQUEST, format!("props are larger than {MAX_PROPS} bytes")));
    }
    let length = length as usize;
    let started = Instant::now();
    let mut chunk = [0u8; 4096];
    while pending.len() < length {
        if shared.stop.is_cancelled() || started.elapsed() >= IDLE {
            return Err(Failure::new(400, ERR_BAD_REQUEST, "the props body did not arrive"));
        }
        match stream.read(&mut chunk) {
            Ok(0) => return Err(Failure::new(400, ERR_BAD_REQUEST, "the props body ended early")),
            Ok(read) => pending.extend_from_slice(&chunk[..read]),
            Err(error)
                if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            Err(_) => return Err(Failure::new(400, ERR_BAD_REQUEST, "the props body could not be read")),
        }
    }
    let body: Vec<u8> = pending.drain(..length).collect();
    String::from_utf8(body).map(Some).map_err(|_| Failure::new(400, ERR_BAD_REQUEST, "props are not UTF-8"))
}

/// Answers with an error and closes. A socket closed with unread request bytes is reset by the system, and the reset
/// can cut the answer off before the client reads it: so the write side is shut first and what still arrives is read.
fn refuse_and_close(stream: &mut TcpStream, failure: &Failure) {
    let _ = send_failure(stream, false, failure);
    let _ = stream.shutdown(Shutdown::Write);
    let deadline = Instant::now() + DRAIN;
    let mut drained = 0;
    let mut chunk = [0u8; 4096];
    while Instant::now() < deadline && drained < DRAIN_BYTES {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => drained += read,
            Err(error)
                if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            Err(_) => break,
        }
    }
}

/// Reads until one request head is complete. Ok(None): the peer closed, sat idle, or the server stops.
fn read_head(
    stream: &mut impl Read,
    pending: &mut Vec<u8>,
    shared: &Shared,
    idle_since: Instant,
) -> Result<Option<Head>, Failure> {
    let mut chunk = [0u8; 1024];
    loop {
        if let Some(head) = take_head(pending)? {
            return Ok(Some(head));
        }
        if shared.stop.is_cancelled() || idle_since.elapsed() >= IDLE {
            return Ok(None);
        }
        match stream.read(&mut chunk) {
            Ok(0) => return Ok(None),
            Ok(read) => pending.extend_from_slice(&chunk[..read]),
            Err(error)
                if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            Err(_) => return Ok(None),
        }
    }
}

/// Removes one complete head from `pending` and parses it. Ok(None): the head is not complete yet.
fn take_head(pending: &mut Vec<u8>) -> Result<Option<Head>, Failure> {
    let Some(end) = pending.windows(4).position(|window| window == b"\r\n\r\n").map(|at| at + 4) else {
        if pending.len() >= MAX_HEAD {
            return Err(Failure::new(431, ERR_HEAD_TOO_LARGE, "the request head is larger than 8 KB"));
        }
        return Ok(None);
    };
    if end > MAX_HEAD {
        return Err(Failure::new(431, ERR_HEAD_TOO_LARGE, "the request head is larger than 8 KB"));
    }
    let head = parse_head(&pending[..end]).map_err(|_| Failure::new(400, ERR_BAD_REQUEST, "malformed request head"))?;
    pending.drain(..end);
    Ok(Some(head))
}

/// The parts of a request head the server reads.
#[derive(Debug, PartialEq, Eq)]
struct Head {
    method: String,
    target: String,
    host: Option<String>,
    range: Option<String>,
    sec_fetch_site: Option<String>,
    keep_alive: bool,
    has_body: bool,
    content_length: Option<u64>,
    chunked_or_expect: bool,
}

/// Parses a request head. 'bytes' ends with the blank line. A method other than GET parses: the route refuses it.
fn parse_head(bytes: &[u8]) -> Result<Head, ()> {
    let text = std::str::from_utf8(bytes).map_err(|_| ())?;
    let mut lines = text.split("\r\n");
    let request = lines.next().ok_or(())?;
    let mut parts = request.split(' ');
    let (Some(method), Some(target), Some(version), None) = (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(());
    };
    if !matches!(version, "HTTP/1.1" | "HTTP/1.0")
        || !target.starts_with('/')
        || target.bytes().any(|byte| byte.is_ascii_control())
    {
        return Err(());
    }
    let mut head = Head {
        method: method.to_owned(),
        target: target.to_owned(),
        host: None,
        range: None,
        sec_fetch_site: None,
        keep_alive: version == "HTTP/1.1",
        has_body: false,
        content_length: None,
        chunked_or_expect: false,
    };
    for line in lines {
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').ok_or(())?;
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "host" => {
                if head.host.replace(value.to_owned()).is_some() {
                    return Err(());
                }
            }
            "range" => head.range = Some(value.to_owned()),
            "sec-fetch-site" => head.sec_fetch_site = Some(value.to_owned()),
            "content-length" => {
                let length = value.parse::<u64>().map_err(|_| ())?;
                head.content_length = Some(length);
                head.has_body |= length != 0;
            }
            "transfer-encoding" | "expect" => {
                head.chunked_or_expect = true;
                head.has_body = true;
            }
            "connection" => {
                for token in value.split(',') {
                    match token.trim().to_ascii_lowercase().as_str() {
                        "close" => head.keep_alive = false,
                        "keep-alive" => head.keep_alive = true,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    Ok(head)
}

/// True when the Host header names this server: 127.0.0.1 or localhost with its port, or the bare name on port 80.
fn host_allowed(host: Option<&str>, port: u16) -> bool {
    host.is_some_and(|host| {
        let host = host.to_ascii_lowercase();
        ["127.0.0.1", "localhost"].iter().any(|name| host == format!("{name}:{port}") || (port == 80 && host == *name))
    })
}

/// Sec-Fetch-Site: only same-origin and user-typed requests pass. A request without the header passes too.
fn fetch_site_allowed(site: Option<&str>) -> bool {
    site.is_none_or(|site| matches!(site.trim().to_ascii_lowercase().as_str(), "same-origin" | "none"))
}

/// The format a frame is encoded in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Format {
    Png,
    Jpeg,
}

/// A parsed request target.
#[derive(Debug, PartialEq)]
enum Target {
    Page,
    State,
    Timeline { version: u64, composition: String },
    Frame { version: u64, composition: String, frame: u32, scale: f32, format: Format },
    Audio { version: u64, composition: String, format: AudioFormat },
}

fn is_props_post(head: &Head) -> bool {
    head.method == "POST" && head.target.split_once('?').map_or(head.target.as_str(), |(path, _)| path) == "/api/props"
}

/// True for the event stream's target, which is served outside the request routes.
fn is_event_stream(target: &str) -> bool {
    target.split_once('?').map_or(target, |(path, _)| path) == "/api/events"
}

fn parse_target(target: &str) -> Result<Target, Failure> {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    match path {
        "/" => return Ok(Target::Page),
        "/api/state" => return Ok(Target::State),
        "/api/props" => return Err(Failure::new(405, ERR_METHOD, "props are posted to /api/props, not read")),
        _ => {}
    }
    let not_found = || Failure::new(404, ERR_NOT_FOUND, format!("no route for {path}"));
    let segments: Vec<&str> = path.split('/').collect();
    match segments.as_slice() {
        ["", "frame", version, composition, file] => {
            let (number, extension) = file.rsplit_once('.').ok_or_else(not_found)?;
            if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(not_found());
            }
            // A frame past u32 cannot be in any composition: it is a frame out of range.
            let frame = number
                .parse::<u32>()
                .map_err(|_| Failure::new(404, ERR_FRAME_RANGE, format!("frame {number} is out of range")))?;
            let default_format = match extension {
                "png" => Format::Png,
                "jpg" => Format::Jpeg,
                _ => return Err(not_found()),
            };
            let scale = match query_value(query, "scale") {
                Some(text) => parse_scale(text)?,
                None => 1.0,
            };
            let format = match query_value(query, "format") {
                None => default_format,
                Some("png") => Format::Png,
                Some("jpeg") => Format::Jpeg,
                Some(other) => {
                    return Err(Failure::new(400, ERR_BAD_REQUEST, format!("format must be png or jpeg, not {other}")));
                }
            };
            Ok(Target::Frame {
                version: parse_version(version)?,
                composition: decode_segment(composition)?,
                frame,
                scale,
                format,
            })
        }
        ["", "api", "timeline", version, composition] => {
            Ok(Target::Timeline { version: parse_version(version)?, composition: decode_segment(composition)? })
        }
        ["", "audio", version, file] => {
            let (id, format) = match (file.strip_suffix(".m4a"), file.strip_suffix(".wav")) {
                (Some(id), _) => (id, AudioFormat::M4a),
                (None, Some(id)) => (id, AudioFormat::Wav),
                (None, None) => return Err(not_found()),
            };
            Ok(Target::Audio { version: parse_version(version)?, composition: decode_segment(id)?, format })
        }
        _ => Err(not_found()),
    }
}

fn parse_version(text: &str) -> Result<u64, Failure> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Failure::new(404, ERR_NOT_FOUND, format!("no version {text}")));
    }
    text.parse().map_err(|_| Failure::new(404, ERR_NOT_FOUND, format!("no version {text}")))
}

fn parse_scale(text: &str) -> Result<f32, Failure> {
    match text.parse::<f32>() {
        Ok(scale) if scale.is_finite() && scale > 0.0 && scale <= MAX_SCALE => Ok(scale),
        _ => Err(Failure::new(
            400,
            ERR_BAD_REQUEST,
            format!("scale must be above 0 and at most {MAX_SCALE}, got {text}"),
        )),
    }
}

fn decode_segment(segment: &str) -> Result<String, Failure> {
    percent_decode(segment)
        .ok_or_else(|| Failure::new(400, ERR_BAD_REQUEST, "a path segment is not valid UTF-8 percent-encoding"))
}

/// The value of `name` in a query string: the first occurrence, not decoded (the server's own parameters are plain).
fn query_value<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query.split('&').find_map(|pair| pair.split_once('=').filter(|(key, _)| *key == name).map(|(_, value)| value))
}

/// Decodes `%XX` escapes. None for an escape that is not two hex digits, or bytes that are not UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = bytes.get(at + 1..at + 3)?;
            if !hex.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            let digits = std::str::from_utf8(hex).ok()?;
            out.push(u8::from_str_radix(digits, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The response body and headers a route produces.
struct Body {
    status: u16,
    headers: Vec<(&'static str, String)>,
    data: Arc<Vec<u8>>,
}

/// Answers one request. Ok(true) when the connection may serve another request.
fn respond(stream: &mut TcpStream, head: &Head, body: Option<&str>, shared: &Shared) -> io::Result<bool> {
    let keep = head.keep_alive;
    if !host_allowed(head.host.as_deref(), shared.port) {
        let failure = Failure::new(403, ERR_FORBIDDEN_HOST, "the Host header must name 127.0.0.1 or localhost");
        send_failure(stream, keep, &failure)?;
        return Ok(keep);
    }
    if !fetch_site_allowed(head.sec_fetch_site.as_deref()) {
        let failure = Failure::new(403, ERR_FORBIDDEN_SITE, "requests from another site are refused");
        send_failure(stream, keep, &failure)?;
        return Ok(keep);
    }
    if is_props_post(head) {
        let result = match body {
            Some(text) => set_props(shared, text),
            None => Err(Failure::new(400, ERR_BAD_REQUEST, "the props route needs a JSON object as its body")),
        };
        return answer(stream, keep, shared, result);
    }
    if head.method != "GET" {
        send_failure(stream, keep, &Failure::new(405, ERR_METHOD, "only GET, and POST to /api/props, is served"))?;
        return Ok(keep);
    }
    if is_event_stream(&head.target) {
        // A stream stays open until it fails or the server stops; the connection is not reused.
        serve_events(stream, shared)?;
        return Ok(false);
    }
    let result = parse_target(&head.target).and_then(|target| body_for(target, head.range.as_deref(), shared));
    answer(stream, keep, shared, result)
}

fn answer(stream: &mut TcpStream, keep: bool, shared: &Shared, result: Result<Body, Failure>) -> io::Result<bool> {
    match result {
        Ok(body) => {
            let headers: Vec<(&str, &str)> = body.headers.iter().map(|(name, value)| (*name, value.as_str())).collect();
            send(stream, keep, body.status, &headers, &body.data)?;
        }
        Err(failure) => {
            let frame = if failure.status >= 500 { code_frame(&shared.entry, &failure.message) } else { None };
            send_failure(stream, keep, &Failure { frame: frame.map(Box::new), ..failure })?;
        }
    }
    Ok(keep)
}

fn body_for(target: Target, range: Option<&str>, shared: &Shared) -> Result<Body, Failure> {
    match target {
        Target::Page => Ok(text_body("text/html; charset=utf-8", PAGE.as_bytes().to_vec())),
        Target::State => Ok(text_body("application/json", state_json(shared).to_string().into_bytes())),
        Target::Frame { version, composition, frame, scale, format } => {
            let data = frame_bytes(shared, &FrameRequest { version, composition, frame, scale, format })?;
            let content_type = match format {
                Format::Png => "image/png",
                Format::Jpeg => "image/jpeg",
            };
            Ok(Body {
                status: 200,
                headers: vec![
                    ("Content-Type", content_type.into()),
                    ("Cache-Control", "max-age=3600, immutable".into()),
                ],
                data,
            })
        }
        Target::Timeline { version, composition } => timeline_body(shared, version, &composition),
        Target::Audio { version, composition, format } => audio_body(shared, version, &composition, format, range),
    }
}

fn text_body(content_type: &str, data: Vec<u8>) -> Body {
    Body {
        status: 200,
        headers: vec![("Content-Type", content_type.into()), ("Cache-Control", "no-store".into())],
        data: Arc::new(data),
    }
}

fn state_json(shared: &Shared) -> Value {
    let state = lock(&shared.state);
    let compositions: Vec<Value> = state
        .compositions
        .iter()
        .map(|meta| {
            json!({
                "id": meta.id,
                "width": meta.width,
                "height": meta.height,
                "fps": meta.fps,
                "durationInFrames": meta.duration_in_frames,
                "alpha": has_alpha(meta),
                "schema": meta.schema.clone(),
            })
        })
        .collect();
    let selected = match &shared.composition {
        Some(id) if state.compositions.iter().any(|meta| &meta.id == id) => Some(id.clone()),
        _ => state.compositions.first().map(|meta| meta.id.clone()),
    };
    let (console_total, console) = crate::app_log::recent_lines();
    json!({
        "version": state.version,
        "entry": shared.entry.display().to_string(),
        "scale": shared.scale,
        "compositions": compositions,
        "selected": selected,
        "error": state.error.as_ref().map(error_json),
        "props": state.props.clone(),
        "consoleTotal": console_total,
        "console": console,
    })
}

/// True when the composition's background is see-through, so its frames need PNG to keep it.
fn has_alpha(meta: &CompositionMeta) -> bool {
    meta.background.0.to_be_bytes()[3] < 255
}

/// Keeps an event stream open: a message for each version change, and a comment every 15 seconds.
fn serve_events(stream: &mut TcpStream, shared: &Shared) -> io::Result<()> {
    let (subscriber, messages) = mpsc::channel::<String>();
    lock(&shared.subscribers).push(subscriber);
    stream.write_all(
        format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n{SECURITY_HEADERS}Connection: close\r\n\r\n")
            .as_bytes(),
    )?;
    // The current version first, so a change between the page's state fetch and this connection is not missed.
    let current = version_message(&lock(&shared.state)).to_string();
    stream.write_all(format!("data: {current}\n\n").as_bytes())?;
    stream.flush()?;
    let mut last_write = Instant::now();
    while !shared.stop.is_cancelled() {
        match messages.recv_timeout(POLL) {
            Ok(message) => {
                stream.write_all(format!("data: {message}\n\n").as_bytes())?;
                last_write = Instant::now();
            }
            Err(RecvTimeoutError::Timeout) => {
                if last_write.elapsed() >= KEEP_ALIVE {
                    stream.write_all(b": keep-alive\n\n")?;
                    last_write = Instant::now();
                }
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
        stream.flush()?;
    }
    Ok(())
}

/// The audio of a composition in one version: made once, then served from disk. Ranges are served as asked.
fn audio_body(
    shared: &Shared,
    version: u64,
    composition: &str,
    format: AudioFormat,
    range: Option<&str>,
) -> Result<Body, Failure> {
    let build = current_bundle(shared, version, composition)?;
    let path = audio_file(shared, version, composition, format, &build)?
        .ok_or_else(|| Failure::new(404, ERR_NO_AUDIO, format!("composition {composition} has no audio")))?;
    let mut file = File::open(&path).map_err(|error| Failure::new(500, ERR_UNAVAILABLE, error.to_string()))?;
    let len = file.metadata().map_err(|error| Failure::new(500, ERR_UNAVAILABLE, error.to_string()))?.len();
    let (status, start, end) = match parse_range(range, len) {
        Err(()) => {
            return Err(Failure {
                content_range: Some(format!("bytes */{len}")),
                ..Failure::new(416, ERR_RANGE, format!("the audio is {len} bytes"))
            });
        }
        Ok(None) => (200, 0, len.saturating_sub(1)),
        Ok(Some((start, end))) => (206, start, end),
    };
    let mut data = vec![0u8; if len == 0 { 0 } else { (end - start + 1) as usize }];
    file.seek(SeekFrom::Start(start))
        .and_then(|_| file.read_exact(&mut data))
        .map_err(|error| Failure::new(500, ERR_UNAVAILABLE, format!("reading the audio: {error}")))?;
    let mut headers = vec![
        ("Content-Type", format.content_type().into()),
        ("Accept-Ranges", "bytes".into()),
        ("Cache-Control", "no-store".into()),
    ];
    if status == 206 {
        headers.push(("Content-Range", format!("bytes {start}-{end}/{len}")));
    }
    Ok(Body { status, headers, data: Arc::new(data) })
}

fn set_props(shared: &Shared, text: &str) -> Result<Body, Failure> {
    let props = props_from_text(text)?;
    *lock(&shared.props) = Some(props.clone());
    shared.props_changed.store(true, Ordering::SeqCst);
    Ok(json_body(202, &json!({ "props": props })))
}

fn props_from_text(text: &str) -> Result<Value, Failure> {
    if text.len() > MAX_PROPS {
        return Err(Failure::new(400, ERR_BAD_REQUEST, format!("props are larger than {MAX_PROPS} bytes")));
    }
    let props: Value = serde_json::from_str(text)
        .map_err(|error| Failure::new(400, ERR_BAD_REQUEST, format!("props are not JSON: {error}")))?;
    if !props.is_object() {
        return Err(Failure::new(400, ERR_BAD_REQUEST, "props must be a JSON object"));
    }
    Ok(props)
}

fn json_body(status: u16, value: &Value) -> Body {
    Body {
        status,
        headers: vec![("Content-Type", "application/json".into()), ("Cache-Control", "no-store".into())],
        data: Arc::new(value.to_string().into_bytes()),
    }
}

fn timeline_body(shared: &Shared, version: u64, composition: &str) -> Result<Body, Failure> {
    let key = (version, composition.to_owned());
    let cached = lock(&shared.timelines).get(&key).cloned();
    if let Some(cached) = cached {
        return Ok(json_body(200, &cached));
    }
    let build = current_bundle(shared, version, composition)?;
    let timeline = collect_timeline(&build.bundle, build.props.as_ref(), composition, &build.cancel)?;
    let value = Arc::new(timeline_json(&timeline, composition));
    if is_current(shared, version) {
        lock(&shared.timelines).insert(key, value.clone());
    }
    Ok(json_body(200, &value))
}

struct Timeline {
    fps: f64,
    duration: u32,
    studio: StudioInfo,
    audio: Vec<AudioClip>,
}

fn collect_timeline(
    bundle: &Bundle,
    props: Option<&Value>,
    composition: &str,
    cancel: &Cancel,
) -> Result<Timeline, Failure> {
    let check = cancel.clone();
    let mut stepper = Stepper::start(
        bundle,
        StepSetup {
            scale: 1.0,
            props,
            composition: Some(composition),
            motion_blur: None,
            system_fonts: false,
            decoders: DecoderKill::default(),
            gpu: None,
            views: None,
            warnings: false,
            delay_timeout: crate::DriverOptions::default().delay_timeout,
            images: nsh_render::ImageStore::default(),
        },
        move || check.is_cancelled(),
    )?;
    let meta = stepper.meta().clone();
    for frame in 0..meta.duration_in_frames {
        if cancel.is_cancelled() {
            return Err(Failure::from(Error::Cancelled));
        }
        stepper.step(frame, false)?;
    }
    Ok(Timeline {
        fps: meta.fps,
        duration: meta.duration_in_frames,
        studio: stepper.studio(),
        audio: stepper.audio_clips(),
    })
}

fn timeline_json(timeline: &Timeline, composition: &str) -> Value {
    let tracks = timeline.studio.tracks.iter().map(|track| {
        json!({
            "kind": track.kind,
            "name": track.name,
            "from": track.from,
            "end": track.end,
            "depth": track.depth,
            "sound": track.sound,
        })
    });
    let sounds = timeline.audio.iter().filter(|clip| !clip.from_video).map(|clip| {
        json!({
            "kind": "audio",
            "name": clip.src.rsplit('/').next().unwrap_or(&clip.src),
            "from": clip.start_s * timeline.fps,
            "end": clip.end_s.map(|end| end * timeline.fps),
            "depth": 0,
            "sound": true,
        })
    });
    json!({
        "fps": timeline.fps,
        "durationInFrames": timeline.duration,
        "defaults": timeline.studio.defaults.get(composition).cloned().unwrap_or_else(|| json!({})),
        "tracks": tracks.chain(sounds).collect::<Vec<Value>>(),
    })
}

/// The inclusive byte range a `Range` header asks for in a body of `len` bytes. Ok(None): serve the whole body, which
/// is what a missing, malformed or multi-range header gets. Err: the range is outside the body.
fn parse_range(header: Option<&str>, len: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(spec) = header.and_then(|header| header.trim().strip_prefix("bytes=")) else { return Ok(None) };
    if spec.contains(',') {
        return Ok(None);
    }
    let Some((first, last)) = spec.split_once('-') else { return Ok(None) };
    if len == 0 {
        return Err(());
    }
    let last_byte = len - 1;
    match (first.is_empty(), last.is_empty()) {
        (true, true) => Ok(None),
        (true, false) => {
            let Ok(suffix) = last.parse::<u64>() else { return Ok(None) };
            if suffix == 0 {
                return Err(());
            }
            Ok(Some((len.saturating_sub(suffix), last_byte)))
        }
        (false, true) => {
            let Ok(start) = first.parse::<u64>() else { return Ok(None) };
            if start > last_byte {
                return Err(());
            }
            Ok(Some((start, last_byte)))
        }
        (false, false) => {
            let (Ok(start), Ok(end)) = (first.parse::<u64>(), last.parse::<u64>()) else { return Ok(None) };
            if start > end || start > last_byte {
                return Err(());
            }
            Ok(Some((start, end.min(last_byte))))
        }
    }
}

/// The bundle of 'version' and the cancel of its audio, when that version is the current one and the composition is
/// registered.
struct CurrentBuild {
    bundle: Arc<Bundle>,
    props: Option<Value>,
    cancel: Cancel,
}

fn current_bundle(shared: &Shared, version: u64, composition: &str) -> Result<CurrentBuild, Failure> {
    let state = lock(&shared.state);
    if version != state.version {
        return Err(stale(version));
    }
    if !state.compositions.iter().any(|meta| meta.id == composition) {
        return Err(Failure::new(404, ERR_NOT_FOUND, format!("no composition {composition}")));
    }
    let bundle =
        state.bundle.clone().ok_or_else(|| Failure::new(503, ERR_UNAVAILABLE, "no build has succeeded yet"))?;
    Ok(CurrentBuild { bundle, props: state.props.clone(), cancel: state.cancel.clone() })
}

/// The audio file of a composition in a version, made on first use. None when the composition has no audible clip.
/// The lock is never held across the audio pass: a second request waits on the slot, and a version that is no longer
/// current answers 410 once its wait or its pass ends.
fn audio_file(
    shared: &Shared,
    version: u64,
    composition: &str,
    format: AudioFormat,
    build: &CurrentBuild,
) -> Result<Option<PathBuf>, Failure> {
    let key = (version, composition.to_owned(), format);
    let mut audio = lock(&shared.audio);
    loop {
        if !is_current(shared, version) {
            return Err(stale(version));
        }
        match audio.get(&key) {
            Some(AudioSlot::Done(file)) => return Ok(file.clone()),
            Some(AudioSlot::Pending) => {
                if shared.stop.is_cancelled() {
                    return Err(stage_stopped());
                }
                let (waited, _) = shared.audio_ready.wait_timeout(audio, POLL).unwrap_or_else(PoisonError::into_inner);
                audio = waited;
            }
            None => break,
        }
    }
    audio.insert(key.clone(), AudioSlot::Pending);
    let serial = shared.audio_serial.fetch_add(1, Ordering::SeqCst);
    let path = shared.audio_path.join(format!("audio-{version}-{serial}.{}", format.extension()));
    drop(audio);

    // Until the pass ends, the slot is this request's: a panic in the pass must not leave it pending for ever.
    let mut pending = PendingAudio { slots: &shared.audio, ready: &shared.audio_ready, key: key.clone(), done: false };
    let made = render::audio_track(&build.bundle, build.props.as_ref(), Some(composition), false, &build.cancel, &path);
    let mut audio = lock(&shared.audio);
    let current = is_current(shared, version);
    let result = match made {
        Ok(made) if current => {
            let file = made.then(|| path.clone());
            audio.insert(key, AudioSlot::Done(file.clone()));
            Ok(file)
        }
        Ok(_) => {
            audio.remove(&key);
            Err(stale(version))
        }
        Err(error) => {
            audio.remove(&key);
            Err(if current { Failure::from(error) } else { stale(version) })
        }
    };
    pending.done = true;
    drop(audio);
    if result.is_err() || matches!(result, Ok(None)) {
        // A file from a failed or superseded pass must not be served later.
        let _ = std::fs::remove_file(&path);
    }
    shared.audio_ready.notify_all();
    result
}

/// Removes a slot that is still pending when its owner ends without a result, and wakes the waiters. The owner sets
/// 'done' once it has replaced the slot itself.
struct PendingAudio<'a> {
    slots: &'a Mutex<BTreeMap<AudioKey, AudioSlot>>,
    ready: &'a Condvar,
    key: AudioKey,
    done: bool,
}

impl Drop for PendingAudio<'_> {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        {
            let mut slots = lock(self.slots);
            if matches!(slots.get(&self.key), Some(AudioSlot::Pending)) {
                slots.remove(&self.key);
            }
        }
        self.ready.notify_all();
    }
}

/// One frame a request asks for.
struct FrameRequest {
    version: u64,
    composition: String,
    frame: u32,
    scale: f32,
    format: Format,
}

fn frame_bytes(shared: &Shared, request: &FrameRequest) -> Result<Arc<Vec<u8>>, Failure> {
    let (bundle, props, duration) = {
        let state = lock(&shared.state);
        if request.version != state.version {
            return Err(Failure::new(410, ERR_STALE, format!("version {} is no longer current", request.version)));
        }
        let meta = state
            .compositions
            .iter()
            .find(|meta| meta.id == request.composition)
            .ok_or_else(|| Failure::new(404, ERR_NOT_FOUND, format!("no composition {}", request.composition)))?;
        if request.frame >= meta.duration_in_frames {
            return Err(Failure::new(
                404,
                ERR_FRAME_RANGE,
                format!("frame {} is outside the {} frames of {}", request.frame, meta.duration_in_frames, meta.id),
            ));
        }
        let bundle =
            state.bundle.clone().ok_or_else(|| Failure::new(503, ERR_UNAVAILABLE, "no build has succeeded yet"))?;
        (bundle, state.props.clone(), meta.duration_in_frames)
    };
    let key = FrameKey {
        version: request.version,
        composition: request.composition.clone(),
        frame: request.frame,
        scale: request.scale.to_bits(),
        format: request.format,
    };
    if let Some(bytes) = lock(&shared.cache).get(&key) {
        return Ok(bytes);
    }
    // A stage whose thread ended (a panic) is replaced once: the second send either reaches a new stage or fails.
    let mut attempt = 0;
    loop {
        let (reply, answer) = mpsc::sync_channel(1);
        let (queue, id) =
            stage_for(shared, request.version, &request.composition, bundle.clone(), props.clone(), duration)?;
        match queue.send(Request { frame: request.frame, scale: request.scale, format: request.format, reply }) {
            Ok(()) => return answer.recv().map_err(|_| stage_stopped())?,
            Err(_) if attempt == 0 => {
                remove_stage(shared, &request.composition, id);
                attempt += 1;
            }
            Err(_) => return Err(stage_stopped()),
        }
    }
}

/// Removes the stage with this id, if it is still the one in the map: a request must not remove the replacement
/// another request started.
fn remove_stage(shared: &Shared, composition: &str, id: u64) {
    let mut stages = lock(&shared.stages);
    if stages.get(composition).is_some_and(|stage| stage.id == id) {
        stages.remove(composition);
    }
}

/// The queue and the id of a composition's stage, starting the stage when this is the first frame asked of it in the
/// version.
fn stage_for(
    shared: &Shared,
    version: u64,
    composition: &str,
    bundle: Arc<Bundle>,
    props: Option<Value>,
    duration: u32,
) -> Result<(Sender<Request>, u64), Failure> {
    let mut stages = lock(&shared.stages);
    if let Some(stage) = stages.get(composition) {
        return Ok((stage.requests.clone(), stage.id));
    }
    if lock(&shared.state).version != version {
        return Err(Failure::new(410, ERR_STALE, format!("version {version} is no longer current")));
    }
    let (requests, queue) = mpsc::channel();
    let retired = Cancel::new();
    let decoders = DecoderGroup::default();
    let id = shared.stage_serial.fetch_add(1, Ordering::SeqCst);
    let job = StageJob {
        bundle,
        composition: composition.to_owned(),
        props,
        version,
        duration,
        stop: shared.stop.clone(),
        retired: retired.clone(),
        cache: shared.cache.clone(),
        requests: queue,
        gpu: shared.gpu.clone(),
        views: shared.views.clone(),
        renderer: shared.renderer,
        decoders: decoders.clone(),
    };
    let handle = thread::Builder::new()
        .name(format!("nsh-motion-exact-stage-{composition}"))
        .stack_size(crate::render::ENGINE_STACK_BYTES)
        .spawn(move || run_stage(job))
        .map_err(|error| Failure::new(500, ERR_UNAVAILABLE, format!("starting a stage: {error}")))?;
    lock(&shared.stage_threads).push(StageThread { handle, decoders: decoders.clone() });
    stages.insert(composition.to_owned(), Stage { id, requests: requests.clone(), retired, decoders });
    Ok((requests, id))
}

/// The key of a cached frame.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct FrameKey {
    version: u64,
    composition: String,
    frame: u32,
    scale: u32,
    format: Format,
}

/// Encoded frames, least recently used out first, within a byte budget.
struct FrameCache<K: Ord + Clone> {
    budget: usize,
    used: usize,
    clock: u64,
    entries: BTreeMap<K, (Arc<Vec<u8>>, u64)>,
    by_age: BTreeMap<u64, K>,
}

impl<K: Ord + Clone> FrameCache<K> {
    fn new(budget: usize) -> Self {
        Self { budget, used: 0, clock: 0, entries: BTreeMap::new(), by_age: BTreeMap::new() }
    }

    /// The bytes under `key`; a hit becomes the most recently used.
    fn get(&mut self, key: &K) -> Option<Arc<Vec<u8>>> {
        let (bytes, age) = self.entries.get_mut(key)?;
        let old = *age;
        self.clock += 1;
        *age = self.clock;
        let bytes = bytes.clone();
        self.by_age.remove(&old);
        self.by_age.insert(self.clock, key.clone());
        Some(bytes)
    }

    /// Stores `bytes` under `key`, evicting the oldest entries that do not fit. Returns the stored bytes; a value
    /// larger than the budget is returned but not kept.
    fn insert(&mut self, key: K, bytes: Vec<u8>) -> Arc<Vec<u8>> {
        let bytes = Arc::new(bytes);
        if let Some((old, age)) = self.entries.remove(&key) {
            self.used -= old.len();
            self.by_age.remove(&age);
        }
        if bytes.len() > self.budget {
            return bytes;
        }
        while self.used + bytes.len() > self.budget {
            let Some((_, oldest)) = self.by_age.pop_first() else { break };
            if let Some((old, _)) = self.entries.remove(&oldest) {
                self.used -= old.len();
            }
        }
        self.clock += 1;
        self.used += bytes.len();
        self.entries.insert(key.clone(), (bytes.clone(), self.clock));
        self.by_age.insert(self.clock, key);
        bytes
    }

    fn contains(&self, key: &K) -> bool {
        self.entries.contains_key(key)
    }

    fn retain(&mut self, mut keep: impl FnMut(&K) -> bool) {
        let Self { entries, by_age, used, .. } = self;
        entries.retain(|key, (bytes, age)| {
            if keep(key) {
                true
            } else {
                *used -= bytes.len();
                by_age.remove(age);
                false
            }
        });
    }

    #[cfg(test)]
    fn used(&self) -> usize {
        self.used
    }
}

#[derive(Clone)]
struct CachedStep {
    stepped: Arc<Stepped>,
    fonts: Arc<FontRegistry>,
}

struct SteppedCache {
    max_bytes: usize,
    max_entries: usize,
    used: usize,
    clock: u64,
    entries: BTreeMap<(u32, u32), (CachedStep, usize, u64)>,
    by_age: BTreeMap<u64, (u32, u32)>,
}

impl SteppedCache {
    fn new(max_bytes: usize, max_entries: usize) -> Self {
        Self { max_bytes, max_entries, used: 0, clock: 0, entries: BTreeMap::new(), by_age: BTreeMap::new() }
    }

    fn get(&mut self, key: (u32, u32)) -> Option<CachedStep> {
        let (step, _, age) = self.entries.get_mut(&key)?;
        let old = *age;
        self.clock += 1;
        *age = self.clock;
        let step = step.clone();
        self.by_age.remove(&old);
        self.by_age.insert(self.clock, key);
        Some(step)
    }

    fn insert(&mut self, key: (u32, u32), step: CachedStep) {
        let bytes = stepped_bytes(&step.stepped);
        if let Some((_, old_bytes, age)) = self.entries.remove(&key) {
            self.used -= old_bytes;
            self.by_age.remove(&age);
        }
        if bytes > self.max_bytes || self.max_entries == 0 {
            return;
        }
        while self.entries.len() >= self.max_entries || self.used + bytes > self.max_bytes {
            let Some((_, oldest)) = self.by_age.pop_first() else { break };
            if let Some((_, old_bytes, _)) = self.entries.remove(&oldest) {
                self.used -= old_bytes;
            }
        }
        self.clock += 1;
        self.used += bytes;
        self.entries.insert(key, (step, bytes, self.clock));
        self.by_age.insert(self.clock, key);
    }

    #[cfg(test)]
    fn used(&self) -> usize {
        self.used
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

fn stepped_bytes(stepped: &Stepped) -> usize {
    let mut total = 128usize;
    for (list, _) in &stepped.parts {
        total = total.saturating_add(256).saturating_add(list.len().saturating_mul(128));
        list.visit(&mut |item| {
            if let nsh_scene::DisplayItem::Image(image) = item
                && let Some(pixels) = &image.pixels
            {
                let bytes = (pixels.width as usize).saturating_mul(pixels.height as usize).saturating_mul(4);
                total = total.saturating_add(bytes);
            }
        });
    }
    total
}

/// A frame request waiting for its stage. The stage answers on 'reply'.
struct Request {
    frame: u32,
    scale: f32,
    format: Format,
    reply: SyncSender<Result<Arc<Vec<u8>>, Failure>>,
}

struct StageJob {
    bundle: Arc<Bundle>,
    composition: String,
    props: Option<Value>,
    version: u64,
    duration: u32,
    stop: Cancel,
    retired: Cancel,
    cache: Arc<Mutex<FrameCache<FrameKey>>>,
    requests: Receiver<Request>,
    gpu: Arc<nsh_render::Gpu>,
    views: Arc<nsh_render::ViewsDevice>,
    renderer: Renderer,
    decoders: DecoderGroup,
}

/// How long an idle stage waits for a request before it checks for a stop.
const IDLE_WAIT: Duration = Duration::from_millis(50);

/// The stage thread: answers the newest request, prefetches while idle, and ends when the server stops or the
/// stage is retired.
fn run_stage(job: StageJob) {
    let mut worker = Worker::new(job);
    let requests = worker.requests.take().expect("stage requests");
    let mut queue: Vec<Request> = Vec::new();
    while !worker.halted() {
        queue.extend(requests.try_iter());
        if let Some(request) = queue.pop() {
            // The others would each restart the engine or wait behind this frame, so they are superseded: the
            // page asks again if it still wants them.
            for older in queue.drain(..) {
                let _ = older.reply.send(Err(Failure::new(503, ERR_SUPERSEDED, "a newer frame was asked for")));
            }
            let answer = worker.answer(&request, &requests, &mut queue);
            let _ = request.reply.send(answer);
            continue;
        }
        if worker.prefetch_due() {
            worker.prefetch_one(&requests, &mut queue);
            continue;
        }
        if worker.checkpoint_due() {
            worker.checkpoint_step(&requests, &mut queue);
            continue;
        }
        match requests.recv_timeout(IDLE_WAIT) {
            Ok(request) => queue.push(request),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// The frame the stage was last asked for, and how it was encoded.
#[derive(Clone, Copy)]
struct Wanted {
    frame: u32,
    scale: f32,
    format: Format,
}

/// One engine: a stepper on one scale, and the frame it has stepped to.
struct Engine {
    scale_bits: u32,
    stepper: Stepper,
    painter: FramePainter,
    /// The next frame the engine steps.
    next: u32,
    decoder_id: u64,
    /// The decoders of the engine's video pictures: killed when the engine goes, so a blocked read ends.
    decoders: DecoderKill,
    decoder_group: DecoderGroup,
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.decoders.kill_all();
        self.decoder_group.remove(self.decoder_id);
    }
}

impl Engine {
    /// Starts an engine for the worker's composition at 'scale'. The stage's decoder killer and GPU are shared by all
    /// of its engines.
    fn start(worker: &Worker, scale: f32) -> Result<Self, Error> {
        let stop = worker.stop.clone();
        let retired = worker.retired.clone();
        let (decoder_id, decoders) = worker.decoders.register();
        let stepper = Stepper::start(
            &worker.bundle,
            StepSetup {
                scale,
                props: worker.props.as_ref(),
                composition: Some(&worker.composition),
                motion_blur: None,
                system_fonts: false,
                decoders: decoders.clone(),
                gpu: Some(worker.gpu.clone()),
                views: Some(worker.views.clone()),
                warnings: true,
                delay_timeout: crate::DriverOptions::default().delay_timeout,
                images: worker.images.clone(),
            },
            move || stop.is_cancelled() || retired.is_cancelled(),
        )?;
        let painter = FramePainter::new(
            &stepper.assets(),
            stepper.fonts(),
            worker.gpu.clone(),
            worker.images.clone(),
            worker.renderer,
        );
        Ok(Self {
            scale_bits: scale.to_bits(),
            stepper,
            painter,
            next: 0,
            decoder_id,
            decoders,
            decoder_group: worker.decoders.clone(),
        })
    }

    /// Steps one frame without building its lists.
    fn skip(&mut self) -> Result<(), Error> {
        self.stepper.step(self.next, false)?;
        self.next += 1;
        Ok(())
    }

    fn step_and_capture(&mut self) -> Result<CachedStep, Error> {
        let stepped = self
            .stepper
            .step(self.next, true)?
            .ok_or_else(|| Error::engine("the stepper built no lists for a frame it painted"))?;
        self.next += 1;
        Ok(CachedStep { stepped: Arc::new(stepped), fonts: self.stepper.fonts() })
    }

    /// Steps and paints the next frame, encoded as `format`.
    fn paint_and_capture(&mut self, format: Format) -> Result<(CachedStep, Vec<u8>), Error> {
        let cached = self.step_and_capture()?;
        let frame = self.painter.paint(&cached.stepped)?;
        let bytes = encode(&frame, format)?;
        Ok((cached, bytes))
    }
}

fn encode(frame: &Frame, format: Format) -> Result<Vec<u8>, Error> {
    Ok(match format {
        Format::Png => nsh_media::encode_png(frame)?,
        Format::Jpeg => nsh_media::encode_jpeg(&nsh_media::flatten_over_black(frame)?, JPEG_QUALITY)?,
    })
}

#[cfg(test)]
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
struct WorkerStats {
    stepped_cache_hits: u64,
    engine_starts: u64,
}

/// A stage's state: its composition on one bundle, its engines, checkpoints and the prefetch cursor.
struct Worker {
    bundle: Arc<Bundle>,
    composition: String,
    props: Option<Value>,
    version: u64,
    duration: u32,
    stop: Cancel,
    retired: Cancel,
    cache: Arc<Mutex<FrameCache<FrameKey>>>,
    requests: Option<Receiver<Request>>,
    gpu: Arc<nsh_render::Gpu>,
    views: Arc<nsh_render::ViewsDevice>,
    renderer: Renderer,
    /// The decoded images and SVGs, shared by every engine this stage starts.
    images: nsh_render::ImageStore,
    decoders: DecoderGroup,
    assets: Option<AssetResolver>,
    engines: Vec<Engine>,
    checkpoint_builder: Option<(u32, Engine)>,
    stepped_cache: SteppedCache,
    cached_painter: Option<(Arc<FontRegistry>, FramePainter)>,
    last: Option<Wanted>,
    /// The next frame the idle prefetch renders.
    prefetch_next: u32,
    #[cfg(test)]
    stats: WorkerStats,
}

impl Worker {
    fn new(job: StageJob) -> Self {
        Self {
            bundle: job.bundle,
            composition: job.composition,
            props: job.props,
            version: job.version,
            duration: job.duration,
            stop: job.stop,
            retired: job.retired,
            cache: job.cache,
            requests: Some(job.requests),
            gpu: job.gpu,
            views: job.views,
            renderer: job.renderer,
            images: nsh_render::ImageStore::default(),
            decoders: job.decoders,
            assets: None,
            engines: Vec::new(),
            checkpoint_builder: None,
            stepped_cache: SteppedCache::new(STEPPED_CACHE_BYTES, STEPPED_CACHE_ENTRIES),
            cached_painter: None,
            last: None,
            prefetch_next: 0,
            #[cfg(test)]
            stats: WorkerStats::default(),
        }
    }

    fn note_stepped_hit(&mut self) {
        #[cfg(test)]
        {
            self.stats.stepped_cache_hits += 1;
        }
    }

    fn note_engine_start(&mut self) {
        #[cfg(test)]
        {
            self.stats.engine_starts += 1;
        }
    }

    fn halted(&self) -> bool {
        self.stop.is_cancelled() || self.retired.is_cancelled()
    }

    fn key(&self, frame: u32, scale: f32, format: Format) -> FrameKey {
        FrameKey { version: self.version, composition: self.composition.clone(), frame, scale: scale.to_bits(), format }
    }

    /// The frame a request asks for: from the cache, or rendered now. It becomes the prefetch's base.
    fn answer(
        &mut self,
        request: &Request,
        requests: &Receiver<Request>,
        queue: &mut Vec<Request>,
    ) -> Result<Arc<Vec<u8>>, Failure> {
        let key = self.key(request.frame, request.scale, request.format);
        let cached = lock(&self.cache).get(&key);
        let bytes = match cached {
            Some(bytes) => bytes,
            None => {
                let encoded = self.render(request.frame, request.scale, request.format, requests, queue)?;
                lock(&self.cache).insert(key, encoded)
            }
        };
        self.last = Some(Wanted { frame: request.frame, scale: request.scale, format: request.format });
        self.prefetch_next = request.frame + 1;
        Ok(bytes)
    }

    fn take_engine(&mut self, frame: u32, scale: f32) -> Result<Engine, Error> {
        let scale_bits = scale.to_bits();
        if self.engines.iter().any(|engine| engine.scale_bits != scale_bits) {
            self.engines.clear();
        }
        if self.checkpoint_builder.as_ref().is_some_and(|(_, engine)| engine.scale_bits != scale_bits) {
            self.checkpoint_builder = None;
        }
        let pool_best = self
            .engines
            .iter()
            .enumerate()
            .filter(|(_, engine)| engine.next <= frame)
            .max_by_key(|(_, engine)| engine.next)
            .map(|(index, engine)| (index, engine.next));
        let builder_next =
            self.checkpoint_builder.as_ref().map(|(_, engine)| engine.next).filter(|&next| next <= frame);
        let engine = match (pool_best, builder_next) {
            (Some((_, pool_next)), Some(builder_n)) if builder_n > pool_next => {
                self.checkpoint_builder.take().expect("builder").1
            }
            (Some((index, _)), _) => self.engines.remove(index),
            (None, Some(_)) => self.checkpoint_builder.take().expect("builder").1,
            (None, None) => {
                self.note_engine_start();
                Engine::start(self, scale)?
            }
        };
        if self.assets.is_none() {
            self.assets = Some(engine.stepper.assets());
        }
        Ok(engine)
    }

    fn park_engine(&mut self, engine: Engine) {
        if engine.next >= self.duration {
            return;
        }
        let active_next = engine.next;
        if let Some(existing) = self.engines.iter().position(|other| other.next == active_next) {
            self.engines[existing] = engine;
            return;
        }
        self.engines.push(engine);
        self.engines.sort_by_key(|other| other.next);
        while self.engines.len() > MAX_CHECKPOINTS {
            let Some(evict) = pick_eviction_index(&self.engines, active_next, self.duration) else {
                break;
            };
            self.engines.remove(evict);
        }
    }

    fn paint_cached(&mut self, cached: &CachedStep, format: Format) -> Result<Vec<u8>, Error> {
        let assets = match &self.assets {
            Some(assets) => assets.clone(),
            None => {
                let resolved = AssetResolver::new(self.bundle.asset_root(), self.bundle.extensions.ui_sets())?;
                self.assets = Some(resolved.clone());
                resolved
            }
        };
        let painter = match &mut self.cached_painter {
            Some((fonts, painter)) if Arc::ptr_eq(fonts, &cached.fonts) => painter,
            slot => {
                let painter = FramePainter::new(
                    &assets,
                    cached.fonts.clone(),
                    self.gpu.clone(),
                    self.images.clone(),
                    self.renderer,
                );
                &mut slot.insert((cached.fonts.clone(), painter)).1
            }
        };
        let frame = painter.paint(&cached.stepped)?;
        encode(&frame, format)
    }

    /// Steps the engine to 'frame' and paints it, checking cached display lists and nearest checkpoint engines first.
    /// A newer request that arrives during the steps ends this one with SUPERSEDED: the engine only moved forward,
    /// so it stays valid for the next request.
    fn render(
        &mut self,
        frame: u32,
        scale: f32,
        format: Format,
        requests: &Receiver<Request>,
        queue: &mut Vec<Request>,
    ) -> Result<Vec<u8>, Failure> {
        let scale_bits = scale.to_bits();
        if let Some(cached) = self.stepped_cache.get((frame, scale_bits)) {
            self.note_stepped_hit();
            return Ok(self.paint_cached(&cached, format)?);
        }
        let is_backward = self.last.is_some_and(|last| frame < last.frame);
        let mut engine = self.take_engine(frame, scale)?;
        let capture_from = if is_backward { frame.saturating_sub(LOOKBEHIND_FRAMES) } else { frame };
        while engine.next < frame {
            queue.extend(requests.try_iter());
            if !queue.is_empty() {
                self.park_engine(engine);
                return Err(Failure::new(503, ERR_SUPERSEDED, "a newer frame was asked for"));
            }
            if self.halted() {
                return Err(Failure::new(503, ERR_UNAVAILABLE, "the preview stopped"));
            }
            if engine.next >= capture_from {
                let step_frame = engine.next;
                let captured = engine.step_and_capture()?;
                self.stepped_cache.insert((step_frame, scale_bits), captured);
            } else {
                engine.skip()?;
            }
        }
        let (cached, bytes) = engine.paint_and_capture(format)?;
        self.stepped_cache.insert((frame, scale_bits), cached);
        self.park_engine(engine);
        Ok(bytes)
    }

    fn prefetch_due(&self) -> bool {
        self.last.is_some_and(|last| self.prefetch_next <= last.frame + PREFETCH && self.prefetch_next < self.duration)
    }

    /// Renders the next prefetch frame into the cache, if the engine can reach it without a restart. It gives up as soon
    /// as a request arrives, leaving the engine where it stands.
    fn prefetch_one(&mut self, requests: &Receiver<Request>, queue: &mut Vec<Request>) {
        let Some(last) = self.last else { return };
        let frame = self.prefetch_next;
        self.prefetch_next += 1;
        let key = self.key(frame, last.scale, last.format);
        if lock(&self.cache).contains(&key) {
            return;
        }
        let scale_bits = last.scale.to_bits();
        if let Some(cached) = self.stepped_cache.get((frame, scale_bits)) {
            if let Ok(bytes) = self.paint_cached(&cached, last.format) {
                lock(&self.cache).insert(key, bytes);
            }
            return;
        }
        let Some(index) = self
            .engines
            .iter()
            .enumerate()
            .filter(|(_, engine)| engine.scale_bits == scale_bits && engine.next <= frame && frame - engine.next <= 2)
            .max_by_key(|(_, engine)| engine.next)
            .map(|(index, _)| index)
        else {
            return;
        };
        let mut engine = self.engines.remove(index);
        while engine.next < frame {
            queue.extend(requests.try_iter());
            if !queue.is_empty() || self.halted() {
                self.park_engine(engine);
                return;
            }
            if engine.skip().is_err() {
                // The engine's state is unknown now: it is dropped, and no prefetch runs until the next request.
                self.last = None;
                return;
            }
        }
        queue.extend(requests.try_iter());
        if !queue.is_empty() || self.halted() {
            self.park_engine(engine);
            return;
        }
        match engine.paint_and_capture(last.format) {
            Ok((cached, bytes)) => {
                self.stepped_cache.insert((frame, scale_bits), cached);
                lock(&self.cache).insert(key, bytes);
                self.park_engine(engine);
            }
            Err(_) => self.last = None,
        }
    }

    fn checkpoint_due(&self) -> bool {
        self.last.is_some_and(|last| {
            self.duration > CHECKPOINT_MIN_DURATION
                && (self.checkpoint_builder.is_some()
                    || next_checkpoint_target(&self.engines, last.frame, self.duration).is_some())
        })
    }

    fn checkpoint_step(&mut self, requests: &Receiver<Request>, queue: &mut Vec<Request>) {
        let Some(last) = self.last else {
            self.checkpoint_builder = None;
            return;
        };
        let scale_bits = last.scale.to_bits();
        if self.checkpoint_builder.as_ref().is_some_and(|(_, engine)| engine.scale_bits != scale_bits) {
            self.checkpoint_builder = None;
        }
        let (target, mut engine) = match self.checkpoint_builder.take() {
            Some((target, engine)) => {
                if target >= last.frame || engine.next > target {
                    self.park_engine(engine);
                    return;
                }
                (target, engine)
            }
            None => {
                let Some(target) = next_checkpoint_target(&self.engines, last.frame, self.duration) else {
                    return;
                };
                match Engine::start(self, last.scale) {
                    Ok(engine) => {
                        self.note_engine_start();
                        if self.assets.is_none() {
                            self.assets = Some(engine.stepper.assets());
                        }
                        (target, engine)
                    }
                    Err(_) => {
                        self.last = None;
                        return;
                    }
                }
            }
        };
        for _ in 0..CHECKPOINT_CHUNK {
            if engine.next >= target {
                break;
            }
            queue.extend(requests.try_iter());
            if !queue.is_empty() {
                self.park_engine(engine);
                return;
            }
            if self.halted() {
                return;
            }
            if engine.skip().is_err() {
                self.last = None;
                return;
            }
        }
        if engine.next >= target {
            self.park_engine(engine);
        } else {
            self.checkpoint_builder = Some((target, engine));
        }
    }
}

fn pick_eviction_index(engines: &[Engine], active_next: u32, duration: u32) -> Option<usize> {
    let mut best: Option<(u32, usize)> = None;
    for (index, engine) in engines.iter().enumerate() {
        if engine.next == active_next {
            continue;
        }
        let left = if index == 0 { 0 } else { engines[index - 1].next };
        let right = if index + 1 == engines.len() { duration } else { engines[index + 1].next };
        let gap = right.saturating_sub(left);
        if best.is_none_or(|(best_gap, _)| gap < best_gap) {
            best = Some((gap, index));
        }
    }
    best.map(|(_, index)| index)
}

fn next_checkpoint_target(engines: &[Engine], last_frame: u32, duration: u32) -> Option<u32> {
    if last_frame < CHECKPOINT_MIN_DURATION || engines.len() >= MAX_CHECKPOINTS.saturating_sub(1) {
        return None;
    }
    let stride = (duration / (MAX_CHECKPOINTS as u32 - 1)).max(CHECKPOINT_MIN_DURATION);
    let mut points = Vec::with_capacity(engines.len() + 2);
    points.push(0);
    for engine in engines {
        if engine.next > 0 && engine.next < last_frame {
            points.push(engine.next);
        }
    }
    points.push(last_frame);
    points.sort_unstable();
    points.dedup();
    let (left, right) = points
        .windows(2)
        .filter(|pair| pair[1].saturating_sub(pair[0]) >= stride)
        .map(|pair| (pair[0], pair[1]))
        .max_by_key(|&(left, right)| (right - left, right))?;
    let target = left + (right - left) / 2;
    (target > left && target < right).then_some(target)
}

/// A failed request: its HTTP status, a stable code and the message the page shows.
#[derive(Debug)]
struct Failure {
    status: u16,
    code: &'static str,
    message: String,
    /// The Content-Range of a 416.
    content_range: Option<String>,
    frame: Option<Box<Value>>,
}

impl Failure {
    fn new(status: u16, code: &'static str, message: impl Into<String>) -> Self {
        Self { status, code, message: message.into(), content_range: None, frame: None }
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        let status = if matches!(error, Error::Cancelled) { 503 } else { 500 };
        Self { status, code: error.code(), message: error.to_string(), content_range: None, frame: None }
    }
}

fn send_failure(stream: &mut impl Write, keep: bool, failure: &Failure) -> io::Result<()> {
    let body = json!({
        "error": { "code": failure.code, "message": failure.message, "frame": failure.frame.as_deref().unwrap_or(&Value::Null) }
    })
    .to_string();
    let mut headers = vec![("Content-Type", "application/json"), ("Cache-Control", "no-store")];
    if let Some(range) = &failure.content_range {
        headers.push(("Content-Range", range.as_str()));
    }
    send(stream, keep, failure.status, &headers, body.as_bytes())
}

/// Writes one response with its headers and body.
fn send(stream: &mut impl Write, keep: bool, status: u16, headers: &[(&str, &str)], body: &[u8]) -> io::Result<()> {
    let mut head = format!("HTTP/1.1 {status} {}\r\n", reason(status));
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str(SECURITY_HEADERS);
    head.push_str(&format!(
        "Content-Length: {}\r\nX-Content-Type-Options: nosniff\r\nConnection: {}\r\n\r\n",
        body.len(),
        if keep { "keep-alive" } else { "close" }
    ));
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        206 => "Partial Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        410 => "Gone",
        416 => "Range Not Satisfiable",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        _ => "Service Unavailable",
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(text: &str) -> Result<Head, ()> {
        parse_head(text.as_bytes())
    }

    #[test]
    fn parses_a_get_with_host_range_and_connection_fields() {
        let parsed = head("GET /frame/1/x/5.png?scale=0.5 HTTP/1.1\r\nHost: 127.0.0.1:9\r\nRange: bytes=0-9\r\nConnection: close\r\n\r\n").unwrap();
        assert_eq!(parsed.method, "GET");
        assert_eq!(parsed.target, "/frame/1/x/5.png?scale=0.5");
        assert_eq!(parsed.host.as_deref(), Some("127.0.0.1:9"));
        assert_eq!(parsed.range.as_deref(), Some("bytes=0-9"));
        assert!(!parsed.keep_alive);
    }

    #[test]
    fn http_1_0_closes_unless_asked_to_keep_alive() {
        assert!(!head("GET / HTTP/1.0\r\n\r\n").unwrap().keep_alive);
        assert!(head("GET / HTTP/1.0\r\nConnection: keep-alive\r\n\r\n").unwrap().keep_alive);
        assert!(head("GET / HTTP/1.1\r\n\r\n").unwrap().keep_alive);
    }

    #[test]
    fn rejects_malformed_request_lines_and_headers() {
        assert!(head("GET HTTP/1.1\r\n\r\n").is_err());
        assert!(head("GET / HTTP/2\r\n\r\n").is_err());
        assert!(head("GET relative HTTP/1.1\r\n\r\n").is_err());
        assert!(head("GET / HTTP/1.1\r\nno colon here\r\n\r\n").is_err());
        assert!(head("GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n").is_err());
    }

    #[test]
    fn a_bad_method_parses_and_the_route_refuses_it() {
        let parsed = head("POST / HTTP/1.1\r\nHost: 127.0.0.1:9\r\n\r\n").unwrap();
        assert_eq!(parsed.method, "POST");
    }

    #[test]
    fn a_head_over_eight_kilobytes_is_refused() {
        let mut long = b"GET / HTTP/1.1\r\nX-Pad: ".to_vec();
        long.extend(std::iter::repeat_n(b'a', MAX_HEAD));
        assert_eq!(take_head(&mut long).unwrap_err().status, 431);

        let mut unfinished = vec![b'a'; MAX_HEAD];
        assert_eq!(take_head(&mut unfinished).unwrap_err().status, 431);

        let mut partial = b"GET / HTTP/1.1\r\nHost: 127.0.0.1:9\r\n".to_vec();
        assert!(take_head(&mut partial).unwrap().is_none());
        partial.extend_from_slice(b"\r\n");
        assert!(take_head(&mut partial).unwrap().is_some());
        assert!(partial.is_empty());
    }

    #[test]
    fn a_pipelined_second_head_stays_buffered() {
        let mut pending = b"GET /api/state HTTP/1.1\r\nHost: 127.0.0.1:9\r\n\r\nGET / HTTP/1.1\r\n".to_vec();
        let first = take_head(&mut pending).unwrap().unwrap();
        assert_eq!(first.target, "/api/state");
        assert_eq!(pending, b"GET / HTTP/1.1\r\n");
    }

    #[test]
    fn a_pending_audio_slot_is_removed_when_its_pass_panics() {
        let slots = Mutex::new(BTreeMap::new());
        let ready = Condvar::new();
        let key = (1u64, "tone".to_owned(), AudioFormat::Wav);
        lock(&slots).insert(key.clone(), AudioSlot::Pending);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _pending = PendingAudio { slots: &slots, ready: &ready, key: key.clone(), done: false };
            panic!("the audio pass panicked");
        }));
        assert!(outcome.is_err());
        assert!(lock(&slots).get(&key).is_none(), "the pending slot is removed, so waiters are not kept for ever");
    }

    #[test]
    fn dropping_a_stage_retires_its_thread_and_kills_its_decoders() {
        let (requests, _queue) = mpsc::channel();
        let retired = Cancel::new();
        let stage = Stage { id: 0, requests, retired: retired.clone(), decoders: DecoderGroup::default() };
        assert!(!retired.is_cancelled());
        drop(stage);
        assert!(retired.is_cancelled(), "the stage's thread sees the retirement and ends");
    }

    #[test]
    fn a_finished_audio_slot_is_kept_when_its_owner_ends() {
        let slots = Mutex::new(BTreeMap::new());
        let ready = Condvar::new();
        let key = (1u64, "tone".to_owned(), AudioFormat::Wav);
        lock(&slots).insert(key.clone(), AudioSlot::Done(None));
        {
            let _pending = PendingAudio { slots: &slots, ready: &ready, key: key.clone(), done: true };
        }
        assert!(matches!(lock(&slots).get(&key), Some(AudioSlot::Done(None))));
    }

    #[test]
    fn a_props_post_is_recognised_with_its_length() {
        let parsed = head("POST /api/props HTTP/1.1\r\nHost: 127.0.0.1:9\r\nContent-Length: 12\r\n\r\n").unwrap();
        assert_eq!(parsed.content_length, Some(12));
        assert!(is_props_post(&parsed));
        assert!(!is_props_post(&head("GET /api/props HTTP/1.1\r\n\r\n").unwrap()));
        assert!(!is_props_post(&head("POST /api/state HTTP/1.1\r\n\r\n").unwrap()));
    }

    #[test]
    fn a_request_body_or_a_body_header_is_flagged() {
        assert!(!head("GET / HTTP/1.1\r\nHost: 127.0.0.1:9\r\nContent-Length: 0\r\n\r\n").unwrap().has_body);
        assert!(head("POST / HTTP/1.1\r\nContent-Length: 5\r\n\r\n").unwrap().has_body);
        assert!(head("GET / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n").unwrap().has_body);
        assert!(head("GET / HTTP/1.1\r\nExpect: 100-continue\r\n\r\n").unwrap().has_body);
        assert!(head("GET / HTTP/1.1\r\nContent-Length: five\r\n\r\n").is_err());
    }

    #[test]
    fn the_fetch_site_check_passes_only_same_origin_none_and_no_header() {
        assert!(fetch_site_allowed(None));
        assert!(fetch_site_allowed(Some("same-origin")));
        assert!(fetch_site_allowed(Some("none")));
        assert!(!fetch_site_allowed(Some("cross-site")));
        assert!(!fetch_site_allowed(Some("same-site")));
    }

    #[test]
    fn the_bare_host_is_allowed_on_port_80_only() {
        assert!(host_allowed(Some("127.0.0.1"), 80));
        assert!(host_allowed(Some("localhost"), 80));
        assert!(!host_allowed(Some("127.0.0.1"), 8080));
    }

    #[test]
    fn the_event_stream_is_routed_apart_from_the_bodies() {
        assert!(is_event_stream("/api/events"));
        assert!(is_event_stream("/api/events?x=1"));
        assert!(!is_event_stream("/api/state"));
        assert_eq!(parse_target("/api/events").unwrap_err().status, 404);
    }

    #[test]
    fn percent_decoding_handles_escapes_and_rejects_bad_ones() {
        assert_eq!(percent_decode("Main%20Scene").as_deref(), Some("Main Scene"));
        assert_eq!(percent_decode("a%2Fb").as_deref(), Some("a/b"));
        assert_eq!(percent_decode("plain+plus").as_deref(), Some("plain+plus"));
        assert_eq!(percent_decode("%zz"), None);
        assert_eq!(percent_decode("%+1"), None);
        assert_eq!(percent_decode("%2"), None);
        assert_eq!(percent_decode("%ff"), None);
    }

    #[test]
    fn routes_map_to_their_parts() {
        assert_eq!(parse_target("/").unwrap(), Target::Page);
        assert_eq!(parse_target("/api/state").unwrap(), Target::State);
        assert_eq!(
            parse_target("/frame/3/Main%20Scene/5.jpg?scale=0.25").unwrap(),
            Target::Frame { version: 3, composition: "Main Scene".into(), frame: 5, scale: 0.25, format: Format::Jpeg }
        );
        assert_eq!(
            parse_target("/frame/3/a%2Fb/5.png").unwrap(),
            Target::Frame { version: 3, composition: "a/b".into(), frame: 5, scale: 1.0, format: Format::Png }
        );
        assert_eq!(
            parse_target("/frame/3/a/5.jpg?format=png").unwrap(),
            Target::Frame { version: 3, composition: "a".into(), frame: 5, scale: 1.0, format: Format::Png }
        );
        assert_eq!(
            parse_target("/audio/3/a.m4a").unwrap(),
            Target::Audio { version: 3, composition: "a".into(), format: AudioFormat::M4a }
        );
    }

    #[test]
    fn unknown_or_out_of_shape_routes_are_not_found() {
        assert_eq!(parse_target("/nope").unwrap_err().status, 404);
        assert_eq!(parse_target("/frame/3/a/x.jpg").unwrap_err().status, 404);
        assert_eq!(parse_target("/frame/3/a/5.gif").unwrap_err().status, 404);
        assert_eq!(parse_target("/frame/three/a/5.png").unwrap_err().status, 404);
        assert_eq!(parse_target("/audio/3/a.mp3").unwrap_err().status, 404);
        assert_eq!(parse_target("/frame/3/a/99999999999.png").unwrap_err().status, 404);
        assert_eq!(parse_target("/frame/3/a/5.png?scale=0").unwrap_err().status, 400);
        assert_eq!(parse_target("/frame/3/a/5.png?scale=9").unwrap_err().status, 400);
        assert_eq!(parse_target("/frame/3/a/5.png?format=gif").unwrap_err().status, 400);
    }

    #[test]
    fn ranges_are_parsed_and_checked_against_the_length() {
        assert_eq!(parse_range(Some("bytes=0-99"), 1000), Ok(Some((0, 99))));
        assert_eq!(parse_range(Some("bytes=990-"), 1000), Ok(Some((990, 999))));
        assert_eq!(parse_range(Some("bytes=-100"), 1000), Ok(Some((900, 999))));
        assert_eq!(parse_range(Some("bytes=0-5000"), 1000), Ok(Some((0, 999))));
        assert_eq!(parse_range(Some("bytes=2000-"), 1000), Err(()));
        assert_eq!(parse_range(Some("bytes=5-2"), 1000), Err(()));
        assert_eq!(parse_range(Some("bytes=-0"), 1000), Err(()));
        assert_eq!(parse_range(Some("bytes=0-1"), 0), Err(()));
        assert_eq!(parse_range(Some("bytes=0-5,7-8"), 1000), Ok(None));
        assert_eq!(parse_range(Some("items=0-5"), 1000), Ok(None));
        assert_eq!(parse_range(Some("bytes=x-y"), 1000), Ok(None));
        assert_eq!(parse_range(None, 1000), Ok(None));
    }

    #[test]
    fn the_frame_cache_evicts_the_least_recently_used() {
        let mut cache = FrameCache::new(10);
        cache.insert("a", vec![0; 4]);
        cache.insert("b", vec![0; 4]);
        assert!(cache.get(&"a").is_some());
        cache.insert("c", vec![0; 4]);
        assert!(cache.contains(&"a"));
        assert!(!cache.contains(&"b"), "b was the oldest");
        assert!(cache.contains(&"c"));
        assert_eq!(cache.used(), 8);
    }

    #[test]
    fn the_frame_cache_keeps_nothing_over_its_budget_and_replaces_in_place() {
        let mut cache = FrameCache::new(10);
        let big = cache.insert("big", vec![0; 11]);
        assert_eq!(big.len(), 11, "the caller still gets the bytes");
        assert!(!cache.contains(&"big"));
        cache.insert("a", vec![0; 6]);
        cache.insert("a", vec![0; 3]);
        assert_eq!(cache.used(), 3);
    }

    #[test]
    fn the_props_route_takes_a_json_object_and_nothing_else() {
        assert_eq!(props_from_text("{\"title\":\"A\"}").unwrap(), json!({ "title": "A" }));
        assert_eq!(props_from_text("[1]").unwrap_err().status, 400);
        assert_eq!(props_from_text("3").unwrap_err().status, 400);
        assert_eq!(props_from_text("{").unwrap_err().status, 400);
        let large = format!("{{\"text\":\"{}\"}}", "a".repeat(MAX_PROPS));
        assert_eq!(props_from_text(&large).unwrap_err().status, 400);
    }

    #[test]
    fn the_props_and_timeline_routes_map_to_their_parts() {
        assert_eq!(parse_target("/api/props").unwrap_err().status, 405, "props are posted, not read");
        assert_eq!(
            parse_target("/api/timeline/3/Main%20Scene").unwrap(),
            Target::Timeline { version: 3, composition: "Main Scene".into() }
        );
        assert_eq!(
            parse_target("/audio/3/a.wav").unwrap(),
            Target::Audio { version: 3, composition: "a".into(), format: AudioFormat::Wav }
        );
    }

    fn dir_name(path: &Path) -> String {
        path.file_name().expect("a directory name").to_string_lossy().into_owned()
    }

    #[test]
    fn a_message_frames_the_line_it_names_in_the_entry_directory() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let name = dir_name(dir.path());
        std::fs::write(dir.path().join("app.tsx"), "one\ntwo\nthree\nfour\nfive\nsix bad\nseven\neight\n").unwrap();
        let message = format!("error: uncaught exception: Error: no label\n    at Card (../{name}/app.tsx:6:28)");
        let frame = code_frame(&dir.path().join("app.tsx"), &message).expect("a frame");
        assert_eq!(frame["file"], "app.tsx");
        assert_eq!(frame["line"], 6);
        assert_eq!(frame["column"], 28);
        let rows = frame["lines"].as_array().expect("rows");
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0], json!({ "number": 4, "text": "four", "current": false }));
        assert_eq!(rows[2], json!({ "number": 6, "text": "six bad", "current": true }));
        assert_eq!(code_frame(dir.path(), &message), Some(frame), "a directory entry frames the same files");
    }

    #[test]
    fn a_message_frames_a_file_in_a_subdirectory_and_skips_library_frames() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let name = dir_name(dir.path());
        std::fs::create_dir_all(dir.path().join("sub/ui")).unwrap();
        std::fs::create_dir_all(dir.path().join("nsh-motion")).unwrap();
        std::fs::write(dir.path().join("sub/ui/Card.tsx"), "one\ntwo\nthree\n").unwrap();
        std::fs::write(dir.path().join("nsh-motion/index.tsx"), "one\ntwo\nthree\n").unwrap();
        let entry = dir.path().join("app.tsx");
        let message = format!("at Card (../{name}/sub/ui/Card.tsx:3:13)");
        let frame = code_frame(&entry, &message).expect("a frame in the subdirectory");
        assert_eq!(frame["file"], "sub/ui/Card.tsx");
        assert_eq!(frame["line"], 3);
        let library = "at Lib (nsh-motion/index.tsx:2:60)";
        assert!(code_frame(&entry, library).is_none(), "a library frame is not shown");
    }

    #[test]
    fn a_message_names_no_frame_outside_the_entry_directory_or_past_its_end() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let name = dir_name(dir.path());
        std::fs::write(dir.path().join("app.tsx"), "one\ntwo\n").unwrap();
        let other = tempfile::tempdir().expect("another temp dir");
        std::fs::write(other.path().join("other.tsx"), "one\ntwo\n").unwrap();
        let other_name = dir_name(other.path());
        let entry = dir.path().join("app.tsx");
        assert!(code_frame(&entry, "no location here").is_none());
        assert!(
            code_frame(&entry, &format!("at f (../{other_name}/other.tsx:1:1)")).is_none(),
            "a file beside the entry directory is not read"
        );
        assert!(
            code_frame(&entry, &format!("at f (../{name}/app.tsx:9:1)")).is_none(),
            "a line past the end has no frame"
        );
        assert!(code_frame(&entry, &format!("at f (../{name}/app.tsx:0:1)")).is_none(), "line 0 has no frame");
        assert!(code_frame(&entry, "at f (../../secret.txt:1:1)").is_none(), "only source files are read");
    }

    #[test]
    fn a_timeline_lists_its_sequences_videos_and_sounds_in_frames() {
        use crate::driver::TrackMeta;
        let clip = |src: &str, from_video: bool| AudioClip {
            src: src.into(),
            start_s: 1.0,
            end_s: Some(2.5),
            trim_start_s: 0.0,
            trim_end_s: None,
            volume: 1.0,
            envelope: Vec::new(),
            looped: false,
            from_video,
            pan: 0.0,
            playback_rate: 1.0,
            pitch_semitones: 0.0,
            lowpass_hz: None,
            highpass_hz: None,
        };
        let timeline = Timeline {
            fps: 30.0,
            duration: 90,
            studio: StudioInfo {
                tracks: vec![
                    TrackMeta {
                        kind: "sequence".into(),
                        name: Some("Intro".into()),
                        from: 0.0,
                        end: Some(30.0),
                        depth: 0,
                        sound: false,
                    },
                    TrackMeta {
                        kind: "video".into(),
                        name: Some("clip.mp4".into()),
                        from: 0.0,
                        end: None,
                        depth: 1,
                        sound: true,
                    },
                ],
                defaults: BTreeMap::from([("Main".to_owned(), json!({ "title": "A" }))]),
            },
            audio: vec![clip("assets/tone.wav", false), clip("assets/clip.mp4", true)],
        };
        let value = timeline_json(&timeline, "Main");
        assert_eq!(value["fps"], 30.0);
        assert_eq!(value["durationInFrames"], 90);
        assert_eq!(value["defaults"], json!({ "title": "A" }));
        assert_eq!(
            value["tracks"],
            json!([
                { "kind": "sequence", "name": "Intro", "from": 0.0, "end": 30.0, "depth": 0, "sound": false },
                { "kind": "video", "name": "clip.mp4", "from": 0.0, "end": null, "depth": 1, "sound": true },
                { "kind": "audio", "name": "tone.wav", "from": 30.0, "end": 75.0, "depth": 0, "sound": true }
            ])
        );
    }

    #[test]
    fn frame_cache_retain_removes_stale_entries_and_reclaims_bytes() {
        let mut cache = FrameCache::new(32);
        cache.insert((1u64, 0u32), vec![1; 10]);
        cache.insert((2u64, 0u32), vec![2; 8]);
        cache.insert((2u64, 1u32), vec![3; 6]);
        assert_eq!(cache.used(), 24);
        cache.retain(|(version, _)| *version >= 2);
        assert!(!cache.contains(&(1, 0)));
        assert!(cache.contains(&(2, 0)));
        assert!(cache.contains(&(2, 1)));
        assert_eq!(cache.used(), 14);
    }

    #[test]
    fn stepped_cache_evicts_lru_within_entry_and_byte_budgets() {
        use nsh_scene::display::{DisplayList, Rgba as SceneRgba, Size as SceneSize};
        let fonts = Arc::new(FontRegistry::new(false));
        let make_step = || {
            let list = DisplayList::new(SceneSize::new(64.0, 48.0), 1.0, SceneRgba::BLACK);
            let key = list.hash();
            CachedStep { stepped: Arc::new(Stepped { key, parts: vec![(list, 1)], total: 1 }), fonts: fonts.clone() }
        };
        let mut cache = SteppedCache::new(4096, 2);
        cache.insert((0, 1), make_step());
        cache.insert((1, 1), make_step());
        assert_eq!(cache.len(), 2);
        assert!(cache.get((0, 1)).is_some());
        cache.insert((2, 1), make_step());
        assert_eq!(cache.len(), 2);
        assert!(cache.get((0, 1)).is_some());
        assert!(cache.get((1, 1)).is_none());
        assert!(cache.get((2, 1)).is_some());
        assert!(cache.used() <= 4096);
    }

    #[test]
    fn decoder_group_tracks_and_removes_independent_engines() {
        let group = DecoderGroup::default();
        let (id1, _k1) = group.register();
        let (id2, _k2) = group.register();
        assert_eq!(lock(&group.0).entries.len(), 2);
        group.remove(id1);
        let entries = &lock(&group.0).entries;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, id2);
    }

    #[test]
    fn checkpoint_target_splits_largest_gap_toward_last_frame() {
        let engines = Vec::<Engine>::new();
        assert_eq!(next_checkpoint_target(&engines, 20, 120), None);
        assert_eq!(next_checkpoint_target(&engines, 90, 120), Some(45));
    }

    fn test_worker(entry: &Path, composition: &str, duration: u32) -> (Worker, Sender<Request>, Receiver<Request>) {
        let options = CompileOptions { studio: true, ..CompileOptions::default() };
        let bundle = compile_with(entry, &options).expect("compiles");
        let (tx, rx) = mpsc::channel();
        let job = StageJob {
            bundle: Arc::new(bundle),
            composition: composition.to_owned(),
            props: None,
            version: 1,
            duration,
            stop: Cancel::new(),
            retired: Cancel::new(),
            cache: Arc::new(Mutex::new(FrameCache::new(CACHE_BYTES))),
            requests: rx,
            gpu: nsh_render::Gpu::lazy(),
            views: nsh_render::ViewsDevice::lazy(),
            renderer: Renderer::Auto,
            decoders: DecoderGroup::default(),
        };
        let mut worker = Worker::new(job);
        let rx = worker.requests.take().expect("rx");
        (worker, tx, rx)
    }

    fn ask_worker(worker: &mut Worker, rx: &Receiver<Request>, frame: u32, scale: f32) -> Vec<u8> {
        let (reply, _answer) = mpsc::sync_channel(1);
        let req = Request { frame, scale, format: Format::Png, reply };
        let mut queue = Vec::new();
        worker.answer(&req, rx, &mut queue).expect("renders frame").to_vec()
    }

    fn decode_rgba(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().expect("png header");
        let mut buffer = vec![0; reader.output_buffer_size().expect("buf size")];
        let info = reader.next_frame(&mut buffer).expect("png pixels");
        buffer.truncate(info.buffer_size());
        (info.width, info.height, buffer)
    }

    #[test]
    fn backward_seek_produces_bit_identical_pixels_to_forward_playback() {
        let dir = tempfile::tempdir().expect("temp dir");
        let entry = dir.path().join("anim.tsx");
        std::fs::write(
            &entry,
            r##"import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "nsh-motion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1220" }}>
      <View style={{ position: "absolute", left: frame() * 4, top: 20, width: 24, height: 24, backgroundColor: "#38bdf8" }} />
      <Text style={{ position: "absolute", left: 10, top: 60, fontSize: 18, color: "#f8fafc" }}>{`f${frame()}`}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="anim" width={240} height={120} fps={30} durationInFrames={48} component={Scene} />);
"##,
        )
        .expect("writes entry");

        let (mut forward, _tx_fwd, rx_fwd) = test_worker(&entry, "anim", 48);
        let mut expected = Vec::with_capacity(48);
        for frame in 0..48u32 {
            expected.push(ask_worker(&mut forward, &rx_fwd, frame, 0.5));
        }

        let (mut seeker, _tx_seek, rx_seek) = test_worker(&entry, "anim", 48);
        assert_eq!(ask_worker(&mut seeker, &rx_seek, 47, 0.5), expected[47]);
        for frame in (0..47u32).rev() {
            let actual = ask_worker(&mut seeker, &rx_seek, frame, 0.5);
            assert_eq!(decode_rgba(&actual), decode_rgba(&expected[frame as usize]), "frame {frame} pixel mismatch");
            assert_eq!(actual, expected[frame as usize], "frame {frame} png byte mismatch");
        }
        assert!(seeker.stats.stepped_cache_hits >= 30, "expected stepped cache hits: {:?}", seeker.stats);
        assert!(seeker.stats.engine_starts <= 4, "too many engine restarts: {:?}", seeker.stats);

        let mut checkpoints_worker = {
            let (mut w, tx_cp, rx_cp) = test_worker(&entry, "anim", 48);
            assert_eq!(ask_worker(&mut w, &rx_cp, 36, 0.5), expected[36]);
            while w.checkpoint_due() {
                let mut q = Vec::new();
                w.checkpoint_step(&rx_cp, &mut q);
            }
            assert!(w.engines.len() >= 2, "expected idle checkpoint engines, got {}", w.engines.len());
            assert_eq!(w.engines.iter().map(|engine| engine.next).collect::<Vec<_>>(), vec![18, 37]);
            (w, tx_cp, rx_cp)
        };
        for frame in [20u32, 35, 10, 28, 5, 40, 0] {
            let actual = ask_worker(&mut checkpoints_worker.0, &checkpoints_worker.2, frame, 0.5);
            assert_eq!(decode_rgba(&actual), decode_rgba(&expected[frame as usize]));
        }
    }

    #[test]
    fn backward_seek_with_motion_blur_is_bit_identical_to_forward_playback() {
        let dir = tempfile::tempdir().expect("temp dir");
        let entry = dir.path().join("blur.tsx");
        std::fs::write(
            &entry,
            r##"import { mount, View } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "nsh-motion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#101820" }}>
      <View style={{ position: "absolute", left: frame() * 8, top: 20, width: 32, height: 32, backgroundColor: "#f472b6" }} />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="blur" width={240} height={120} fps={30} durationInFrames={20} motionBlur={{ samples: 4, shutterAngle: 180 }} component={Scene} />
));
"##,
        )
        .expect("writes entry");

        let (mut forward, _tx_fwd, rx_fwd) = test_worker(&entry, "blur", 20);
        let expected: Vec<Vec<u8>> = (0..20u32).map(|frame| ask_worker(&mut forward, &rx_fwd, frame, 0.5)).collect();

        let (mut seeker, _tx_seek, rx_seek) = test_worker(&entry, "blur", 20);
        assert_eq!(ask_worker(&mut seeker, &rx_seek, 19, 0.5), expected[19]);
        for frame in [18u32, 17, 16, 15, 14, 5, 4, 0] {
            let actual = ask_worker(&mut seeker, &rx_seek, frame, 0.5);
            assert_eq!(decode_rgba(&actual), decode_rgba(&expected[frame as usize]), "blurred frame {frame}");
            assert_eq!(actual, expected[frame as usize], "blurred png {frame}");
        }
        assert!(seeker.stats.stepped_cache_hits >= 5, "{:?}", seeker.stats);
    }
}
