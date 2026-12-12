//! Building a TSX entry for the driver: the embedded authoring module is
//! written into a scratch app directory, aliased as `nsh-motion`, and the
//! user's entry is imported through a wrapper there.
//!
//! The scratch app is what makes a bare `import … from "nsh-motion"` resolve:
//! nsh resolves bare specifiers from the app's `nsh.json` (`resolve.alias`)
//! and its `nsh.lock`, and the app is the nearest directory up from the
//! bundled entry with an `nsh.json`. A wrapper entry in the scratch directory
//! puts the app there. The user's `nsh.json` is merged in with its path values
//! made absolute, its `locales/` copied and its `nsh.lock` copied with absolute
//! package paths, so their capabilities, aliases, theme and packages apply.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use nsh_core::element::{Registry, description::SetDescription};
use serde_json::{Map, Value, json};

use crate::error::Error;

/// The authoring module compiled into every bundle, by path in the scratch app.
pub(crate) const TSX_FILES: &[(&str, &str)] = &[
    ("index.tsx", include_str!("../../../tsx/index.tsx")),
    ("captions.tsx", include_str!("../../../tsx/captions.tsx")),
    ("kit.ts", include_str!("../../../tsx/kit.ts")),
    ("timing.ts", include_str!("../../../tsx/timing.ts")),
    ("easing.ts", include_str!("../../../tsx/easing.ts")),
    ("color.ts", include_str!("../../../tsx/color.ts")),
    ("color-parse.ts", include_str!("../../../tsx/color-parse.ts")),
    ("noise.ts", include_str!("../../../tsx/noise.ts")),
    ("keyframes.ts", include_str!("../../../tsx/keyframes.ts")),
    ("animate.tsx", include_str!("../../../tsx/animate.tsx")),
    ("timeline.ts", include_str!("../../../tsx/timeline.ts")),
    ("camera.tsx", include_str!("../../../tsx/camera.tsx")),
    ("caption-io.ts", include_str!("../../../tsx/caption-io.ts")),
    ("text.tsx", include_str!("../../../tsx/text.tsx")),
    ("path.ts", include_str!("../../../tsx/path.ts")),
    ("shapes.tsx", include_str!("../../../tsx/shapes.tsx")),
    ("audio-data.tsx", include_str!("../../../tsx/audio-data.tsx")),
    ("audio-mix.ts", include_str!("../../../tsx/audio-mix.ts")),
    ("layer.tsx", include_str!("../../../tsx/layer.tsx")),
    ("effects.tsx", include_str!("../../../tsx/effects.tsx")),
    ("charts.tsx", include_str!("../../../tsx/charts.tsx")),
    ("code.tsx", include_str!("../../../tsx/code.tsx")),
    ("blocks.tsx", include_str!("../../../tsx/blocks.tsx")),
    ("schema.ts", include_str!("../../../tsx/schema.ts")),
    ("host.ts", include_str!("../../../tsx/host.ts")),
    ("math.ts", include_str!("../../../tsx/math.ts")),
    ("transitions.tsx", include_str!("../../../tsx/transitions.tsx")),
    ("video.tsx", include_str!("../../../tsx/video.tsx")),
    ("gain.ts", include_str!("../../../tsx/gain.ts")),
    ("lottie.tsx", include_str!("../../../tsx/lottie.tsx")),
    ("three.tsx", include_str!("../../../tsx/three.tsx")),
    ("morph.tsx", include_str!("../../../tsx/morph.tsx")),
    ("tex.tsx", include_str!("../../../tsx/tex.tsx")),
    ("geo.tsx", include_str!("../../../tsx/geo.tsx")),
    ("geo-data.ts", include_str!("../../../tsx/geo-data.ts")),
    ("fonts.ts", include_str!("../../../tsx/fonts.ts")),
    ("narration.tsx", include_str!("../../../tsx/narration.tsx")),
];

/// The player's modules, written beside the authoring module: a render imports them only through the
/// `nsh-motion/player` alias, so a render that does not use the player carries none of their code.
pub(crate) const PLAYER_FILES: &[(&str, &str)] = &[
    ("player.tsx", include_str!("../../../tsx/player.tsx")),
    ("playback.ts", include_str!("../../../tsx/playback.ts")),
];

const WEBGPU_SHIM: &[(&str, &str)] = &[("webgpu.tsx", include_str!("../../../tsx/webgpu.tsx"))];

include!(concat!(env!("OUT_DIR"), "/webgpu_tsx.rs"));

/// The default seed for `Math.random`; the one G1's probe used.
pub const DEFAULT_SEED: u64 = 0x2545_f491;

/// The host functions the authoring module posts; the driver grants this
/// unless the app's `nsh.json` already grants a name or prefix.
const HOST_GRANT: &str = "nsh-motion:*";

/// The UI sets a composition may import besides nsh/base's: an app's own Rust crates (`nsh.json` `"rust"`), which
/// the runner that `nsh-motion` builds for the app passes in. The default is nsh/base alone.
#[derive(Clone)]
pub struct Extensions {
    ui_sets: Vec<Registry>,
}

impl Extensions {
    /// Adds a UI set, such as an app crate's `__nsh_native_module()`.
    pub fn with_ui_set(mut self, set: Registry) -> Self {
        self.ui_sets.push(set);
        self
    }

    /// The UI sets, nsh/base's first. The bundle and its engine both use these.
    pub fn ui_sets(&self) -> &[Registry] {
        &self.ui_sets
    }
}

impl Default for Extensions {
    fn default() -> Self {
        Self { ui_sets: vec![nsh_base::registry(), nsh_webgpu::__nsh_native_module()] }
    }
}

impl std::fmt::Debug for Extensions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Extensions").field("ui_sets", &self.ui_sets.len()).finish()
    }
}

/// How a bundle is built.
#[derive(Debug, Clone)]
pub struct CompileOptions {
    /// A development build: no minification of names, source positions kept.
    pub development: bool,
    /// Minify the JS (release builds); the driver keeps development on for
    /// readable errors, so this is off by default.
    pub minify: bool,
    /// The seed of the `Math.random` prelude (0 is replaced by a non-zero one).
    pub seed: u64,
    /// The UI sets the entry may import, beyond nsh/base's.
    pub extensions: Extensions,
    /// The frame rate that replaces the composition's own (`--fps`), in frames per second. Every frame count and
    /// time is then at this rate; `None` keeps the composition's.
    pub fps: Option<f64>,
    /// Sets `globalThis.__nshMotionStudio = true` so mounted compositions, sequences and videos post studio
    /// timeline and default-props metadata; off for renders.
    pub studio: bool,
}

impl Default for CompileOptions {
    fn default() -> Self {
        Self {
            development: true,
            minify: false,
            seed: DEFAULT_SEED,
            extensions: Extensions::default(),
            fps: None,
            studio: false,
        }
    }
}

/// A compiled composition entry, ready to start engines from.
///
/// Holds the scratch app directory the build resolved through: it must live
/// as long as the bundle is used, and `asset_root` points into the user's app.
pub struct Bundle {
    pub(crate) engine: nsh_engine::Bundle,
    pub(crate) scratch: tempfile::TempDir,
    pub(crate) entry: PathBuf,
    pub(crate) asset_root: PathBuf,
    pub(crate) seed: u64,
    pub(crate) code: String,
    /// The UI sets the bundle was compiled with; the driver's engine serves the same ones.
    pub(crate) extensions: Extensions,
}

impl std::fmt::Debug for Bundle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bundle").field("entry", &self.entry).field("seed", &self.seed).finish_non_exhaustive()
    }
}

impl Bundle {
    /// The bundle the engine starts.
    pub fn engine(&self) -> &nsh_engine::Bundle {
        &self.engine
    }

    /// The user's TSX entry, canonical.
    pub fn entry(&self) -> &Path {
        &self.entry
    }

    /// The directory `asset:/…` URIs and imported assets are relative to: the
    /// user's app directory.
    pub fn asset_root(&self) -> &Path {
        &self.asset_root
    }

    /// The seed of the `Math.random` prelude.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// The scratch app directory the wrapper and the authoring module live in.
    pub fn scratch_dir(&self) -> &Path {
        self.scratch.path()
    }

    /// The bundled JavaScript, before it is compiled to bytecode.
    pub fn code(&self) -> &str {
        &self.code
    }
}

/// Compiles `entry` with the default options.
pub(crate) fn scratch_root() -> PathBuf {
    std::env::temp_dir()
}

pub fn compile(entry: &Path) -> Result<Bundle, Error> {
    compile_with(entry, &CompileOptions::default())
}

/// Compiles `entry` (a TSX file, or an app directory whose `nsh.json` names
/// one) into bytecode the driver can start.
pub fn compile_with(entry: &Path, options: &CompileOptions) -> Result<Bundle, Error> {
    let entry = resolve_entry(entry)?;
    let app = nsh_bundler::app_dir::app_dir(entry.parent().unwrap_or(Path::new(".")));
    let config = merged_config(&app, &entry)?;

    let scratch = tempfile::Builder::new()
        .prefix("nsh-motion-build-")
        .tempdir_in(scratch_root())
        .map_err(|e| Error::io("creating a build directory", e))?;
    write_scratch(scratch.path(), &app, &config, &entry)?;
    let wrapper = scratch.path().join("wrapper.tsx");
    link(wrapper, scratch, entry, options)
}

/// Compiles `entry` where it is, against its app's `nsh.json` as the user wrote it, with no wrapper: how
/// `nsh run` builds a preview entry. Doc-hidden; the tests use it.
#[doc(hidden)]
pub fn compile_in_place(entry: &Path) -> Result<Bundle, Error> {
    let entry = resolve_entry(entry)?;
    let scratch = tempfile::Builder::new()
        .prefix("nsh-motion-build-")
        .tempdir_in(scratch_root())
        .map_err(|e| Error::io("creating a build directory", e))?;
    link(entry.clone(), scratch, entry, &CompileOptions::default())
}

/// Bundles `root` (the wrapper, or the entry itself) and makes the engine that runs it.
fn link(root: PathBuf, scratch: tempfile::TempDir, entry: PathBuf, options: &CompileOptions) -> Result<Bundle, Error> {
    if let Some(fps) = options.fps {
        checked_fps(fps)?;
    }
    // The entry imports from these sets: nsh/base's and the app's, as nsh run serves them. The driver's engine
    // serves the same ones.
    let ui_sets: Vec<SetDescription> =
        options.extensions.ui_sets().iter().flat_map(Registry::sets).map(SetDescription::from).collect();
    let bundled = nsh_bundler::bundle(&nsh_bundler::BundleOptions {
        entry: root,
        minify: options.minify,
        split: false,
        ui_sets: ui_sets.clone(),
        development: options.development,
        // Assets are named from the user's app, not the scratch directory.
        asset_root_from: Some(entry.clone()),
        ..Default::default()
    })
    .map_err(|e| Error::bundle(&entry, e))?;

    let mut prelude = prelude(options.seed);
    if options.studio {
        prelude.push_str("\nglobalThis.__nshMotionStudio = true;");
    }
    if let Some(fps) = options.fps {
        // Read by host.ts before any composition registers: the composition's fps is this one everywhere.
        prelude.push_str(&format!("\nglobalThis.__nshMotionFps = {fps:?};"));
    }
    let code = format!("{prelude}\n{}", bundled.code);
    // The map is for `bundled.code`; the bytecode starts after the prelude,
    // so its lines move down by however many the prelude has.
    let source_map = bundled.source_map.as_deref().and_then(|map| shift_source_map(map, prelude.lines().count()));
    let bytecode = nsh_js::compile_bytecode_with(&code, false, &ui_sets).map_err(|e| Error::bundle(&entry, e))?;
    let capabilities = bundled.capabilities.as_ref().map(|c| c.to_json().to_string());
    // SAFETY: the bytecode was compiled by this build from the app's sources.
    let mut engine = unsafe { nsh_engine::Bundle::bytecode(bytecode) }
        .with_capabilities_json(capabilities.as_deref())
        .map_err(|e| Error::bundle(&entry, e))?
        .with_links(bundled.links)
        .with_main_window(bundled.main_window.as_deref())
        .with_application(bundled.application.as_deref());
    if let Some(map) = source_map {
        engine = engine.with_source_map(Arc::<str>::from(map));
    }
    let asset_root = bundled.asset_root.clone();
    Ok(Bundle { engine, scratch, entry, asset_root, seed: options.seed, code, extensions: options.extensions.clone() })
}

/// A frame rate that `--fps` may give: finite and positive, with the error a composition's own fps gets.
fn checked_fps(fps: f64) -> Result<f64, Error> {
    if !fps.is_finite() || fps <= 0.0 {
        return Err(Error::composition(format!("a <Composition> needs a positive `fps`, got {fps}")));
    }
    Ok(fps)
}

/// An app directory's entry from its `nsh.json`, else `App.tsx`.
pub(crate) fn resolve_entry(entry: &Path) -> Result<PathBuf, Error> {
    let entry = if entry.is_dir() {
        nsh_bundler::app_dir::config_entry(entry)
            .map_err(|e| Error::bundle(entry, e))?
            .unwrap_or_else(|| entry.join(nsh_bundler::app_dir::ENTRY))
    } else {
        entry.to_path_buf()
    };
    canonical(&entry).map_err(|e| Error::io(format!("finding {}", entry.display()), e))
}

/// The user's `nsh.json` with the authoring module aliased and its host
/// functions granted; empty when the app has none.
pub(crate) fn merged_config(app: &Path, entry: &Path) -> Result<Map<String, Value>, Error> {
    let path = app.join("nsh.json");
    let mut config = match nsh_bundler::app_dir::read(&path) {
        Ok(text) => match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(map)) => map,
            Ok(_) => return Err(Error::bundle(entry, "nsh.json is not a JSON object")),
            Err(e) => return Err(Error::bundle(entry, format!("nsh.json: {e}"))),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Map::new(),
        Err(e) => return Err(Error::io(format!("reading {}", path.display()), e)),
    };

    // The merged config is written to the scratch app, where `nsh-bundler`
    // resolves its relative paths: point them at the user's app first.
    absolutize_paths(&mut config, app);

    let resolve = config.entry("resolve").or_insert_with(|| json!({}));
    if !resolve.is_object() {
        *resolve = json!({});
    }
    let resolve = resolve.as_object_mut().expect("an object");
    let alias = resolve.entry("alias").or_insert_with(|| json!({}));
    if !alias.is_object() {
        *alias = json!({});
    }
    // The scratch app's own copies: a render never reads the user's preview modules.
    let alias = alias.as_object_mut().expect("an object");
    alias.insert("nsh-motion".to_owned(), json!("./nsh-motion/index.tsx"));
    alias.insert("nsh-motion/player".to_owned(), json!("./nsh-motion/player.tsx"));
    alias.insert("nsh-webgpu".to_owned(), json!("./nsh-motion/webgpu.tsx"));

    // NSH never grants host calls without a declaration, so the build declares
    // the app's capabilities (or the unrestricted defaults) plus the driver's
    // namespace; a declared app keeps every restriction it had.
    let mut capabilities = match config.get("capabilities") {
        None => nsh_core::access::Capabilities::all(),
        Some(value) => {
            nsh_core::access::Capabilities::from_json_lenient(value)
                .map_err(|e| Error::bundle(entry, format!("nsh.json capabilities: {e}")))?
                .0
        }
    };
    if !capabilities.host.iter().any(|name| name == "*" || name == HOST_GRANT) {
        capabilities.host.push(HOST_GRANT.to_owned());
    }
    config.insert("capabilities".to_owned(), capabilities.to_json());
    Ok(config)
}

/// Writes the scratch app: its config, the authoring module, the wrapper and
/// a copy of the user's lock.
fn write_scratch(scratch: &Path, app: &Path, config: &Map<String, Value>, entry: &Path) -> Result<(), Error> {
    write_config(scratch, config, entry)?;
    write_modules(&scratch.join("nsh-motion"), TSX_FILES)?;
    write_modules(&scratch.join("nsh-motion"), PLAYER_FILES)?;
    write_modules(&scratch.join("nsh-motion"), WEBGPU_SHIM)?;
    write_modules(&scratch.join("nsh-webgpu"), WEBGPU_TSX)?;
    let wrapper = format!("import {};\n", import_literal(scratch, entry));
    std::fs::write(scratch.join("wrapper.tsx"), wrapper).map_err(|e| Error::io("writing the build's entry", e))?;
    copy_locales(app, scratch)?;
    copy_lock(app, scratch, entry)
}

/// Writes `config` as the directory's nsh.json.
pub(crate) fn write_config(dir: &Path, config: &Map<String, Value>, entry: &Path) -> Result<(), Error> {
    std::fs::create_dir_all(dir).map_err(|e| Error::io("creating the build directory", e))?;
    let text = serde_json::to_string_pretty(&Value::Object(config.clone()))
        .map_err(|e| Error::bundle(entry, format!("nsh.json: {e}")))?;
    std::fs::write(dir.join("nsh.json"), text).map_err(|e| Error::io("writing the build's nsh.json", e))
}

/// Writes `files` into `dir`, by name, creating it when missing.
pub(crate) fn write_modules(dir: &Path, files: &[(&str, &str)]) -> Result<(), Error> {
    std::fs::create_dir_all(dir).map_err(|e| Error::io("creating the build directory", e))?;
    for (name, source) in files {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| Error::io("creating the build directory", e))?;
        }
        std::fs::write(path, source).map_err(|e| Error::io(format!("writing the authoring module ({name})"), e))?;
    }
    Ok(())
}

/// Makes the config's path values absolute: the scratch app's `nsh.json` is
/// not where the user's aliases and theme files are.
fn absolutize_paths(config: &mut Map<String, Value>, app: &Path) {
    if let Some(alias) = config
        .get_mut("resolve")
        .and_then(Value::as_object_mut)
        .and_then(|resolve| resolve.get_mut("alias"))
        .and_then(Value::as_object_mut)
    {
        // Only `./` and `../` are paths to `nsh-bundler`; a bare specifier
        // may name a module or an `nsh.lock` package.
        for to in alias.values_mut() {
            if let Value::String(path) = to
                && (path.starts_with("./") || path.starts_with("../"))
            {
                *path = app.join(&*path).to_string_lossy().into_owned();
            }
        }
    }
    if let Some(Value::String(theme)) = config.get_mut("theme")
        && Path::new(theme).is_relative()
    {
        *theme = app.join(&*theme).to_string_lossy().into_owned();
    }
}

/// Copies the app's `locales/` into the scratch app: `nsh-bundler` reads
/// translations from the config's directory.
pub(crate) fn copy_locales(app: &Path, scratch: &Path) -> Result<(), Error> {
    let from = app.join("locales");
    if !from.is_dir() {
        return Ok(());
    }
    copy_dir(&from, &scratch.join("locales"))
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), Error> {
    std::fs::create_dir_all(to).map_err(|e| Error::io(format!("creating {}", to.display()), e))?;
    for item in std::fs::read_dir(from).map_err(|e| Error::io(format!("reading {}", from.display()), e))? {
        let item = item.map_err(|e| Error::io(format!("reading {}", from.display()), e))?;
        let (path, target) = (item.path(), to.join(item.file_name()));
        if path.is_dir() {
            copy_dir(&path, &target)?;
        } else {
            std::fs::copy(&path, &target).map_err(|e| Error::io(format!("copying {}", path.display()), e))?;
        }
    }
    Ok(())
}

/// Copies the app's `nsh.lock` with the packages' relative paths made
/// absolute, so their TSX still resolves from the scratch app.
pub(crate) fn copy_lock(app: &Path, scratch: &Path, entry: &Path) -> Result<(), Error> {
    let path = app.join("nsh.lock");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(Error::io(format!("reading {}", path.display()), e)),
    };
    let mut lock: Value = serde_json::from_str(&text).map_err(|e| Error::bundle(entry, format!("nsh.lock: {e}")))?;
    if let Some(packages) = lock.get_mut("packages").and_then(Value::as_array_mut) {
        for package in packages {
            if let Some(Value::String(relative)) = package.get_mut("path")
                && !Path::new(relative).is_absolute()
            {
                let absolute = app.join(&*relative);
                *relative = absolute.to_string_lossy().into_owned();
            }
        }
    }
    let text = serde_json::to_string_pretty(&lock).map_err(|e| Error::bundle(entry, format!("nsh.lock: {e}")))?;
    std::fs::write(scratch.join("nsh.lock"), text).map_err(|e| Error::io("writing the build's nsh.lock", e))
}

/// `to` relative to directory `from`, as a path; `None` when the two have no common root.
pub(crate) fn relative_path(from: &Path, to: &Path) -> Option<PathBuf> {
    let from = canonical(from).ok()?;
    let to = canonical(to).ok()?;
    relative_specifier(&from.to_string_lossy(), &to.to_string_lossy()).map(PathBuf::from)
}

/// The import specifier of path `to` from directory `from`, read from the text of both paths so the Windows
/// forms (`C:\…`, and the verbatim `\\?\C:\…`) give the same result on every OS. `None` when the two are
/// on different drives or shares.
pub(crate) fn relative_specifier(from: &str, to: &str) -> Option<String> {
    let (from_root, from_parts) = split_path(from);
    let (to_root, to_parts) = split_path(to);
    if from_root != to_root {
        return None;
    }
    let common = from_parts.iter().zip(&to_parts).take_while(|(a, b)| a == b).count();
    let mut out = "../".repeat(from_parts.len() - common);
    out.push_str(&to_parts[common..].join("/"));
    if !out.starts_with("../") {
        out.insert_str(0, "./");
    }
    Some(out)
}

/// A path text's root (a drive such as `C:`, a UNC `//server/share`, or nothing) and its other components.
/// Both separators count, and the verbatim prefix is not a component.
fn split_path(path: &str) -> (String, Vec<String>) {
    let text = verbatim_text(path).unwrap_or_else(|| path.to_owned()).replace('\\', "/");
    let (root, rest) = if let Some(unc) = text.strip_prefix("//") {
        let mut parts = unc.splitn(3, '/');
        let server = parts.next().unwrap_or_default();
        let share = parts.next().unwrap_or_default();
        (format!("//{server}/{share}"), parts.next().unwrap_or_default().to_owned())
    } else if let Some(drive) = text.get(..2).filter(|d| d.ends_with(':') && d.as_bytes()[0].is_ascii_alphabetic()) {
        (drive.to_ascii_uppercase(), text[2..].to_owned())
    } else {
        (String::new(), text.clone())
    };
    let parts = rest.split('/').filter(|part| !part.is_empty() && *part != ".").map(str::to_owned).collect();
    (root, parts)
}

/// `std::fs::canonicalize` without the `\\?\` prefix Windows adds: a path written into a specifier or a
/// command line must not carry it.
pub(crate) fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    std::fs::canonicalize(path).map(strip_verbatim)
}

/// The path without the `\\?\` prefix (`\\?\UNC\` becomes `\\`), which `canonicalize` adds on Windows.
pub(crate) fn strip_verbatim(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(verbatim_text) {
        Some(text) => PathBuf::from(text),
        None => path,
    }
}

pub(crate) fn verbatim_text(text: &str) -> Option<String> {
    match text.strip_prefix(r"\\?\UNC\") {
        Some(unc) => Some(format!(r"\\{unc}")),
        None => text.strip_prefix(r"\\?\").map(str::to_owned),
    }
}

/// `entry` as a string literal that an import in `dir` can name: relative when the two share a root.
pub(crate) fn import_literal(dir: &Path, entry: &Path) -> String {
    let specifier = relative_path(dir, entry).unwrap_or_else(|| entry.to_path_buf());
    serde_json::to_string(&specifier.to_string_lossy().replace('\\', "/")).expect("a string is JSON")
}

/// Shifts a source map's mappings down by `lines`: the prelude's lines are
/// prepended to the code the map describes.
fn shift_source_map(map: &str, lines: usize) -> Option<String> {
    let mut value: Value = serde_json::from_str(map).ok()?;
    let mappings = value.get("mappings").and_then(Value::as_str)?.to_owned();
    *value.get_mut("mappings")? = Value::String(format!("{}{mappings}", ";".repeat(lines)));
    serde_json::to_string(&value).ok()
}

/// The `Math.random` replacement prepended to the bundle: xorshift32, two
/// 32-bit draws per double. QuickJS seeds it from the wall clock otherwise.
fn prelude(seed: u64) -> String {
    let seed = if seed == 0 { 0x9e37_79b9 } else { seed };
    format!(
        r#"(() => {{
  let seed = 0x{seed:x};
  const next = () => {{
    seed ^= seed << 13; seed >>>= 0;
    seed ^= seed >>> 17;
    seed ^= seed << 5; seed >>>= 0;
    return seed;
  }};
  Math.random = () => (next() * 0x200000 + (next() >>> 11)) / 9007199254740992;
}})();"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths_walk_up_to_a_common_ancestor() {
        let root = std::env::temp_dir().join(format!("nsh-motion-relative-{}", std::process::id()));
        let base = root.join("a/b");
        let target = root.join("a/c/file.tsx");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, "").unwrap();
        let relative = relative_path(&base, &target).unwrap();
        assert_eq!(relative, PathBuf::from("../c/file.tsx"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_source_map_moves_down_by_the_preludes_lines() {
        let map = r#"{"version":3,"sources":["video.tsx"],"mappings":"AAAA;AACA"}"#;
        let shifted: Value = serde_json::from_str(&shift_source_map(map, 10).expect("a map")).expect("JSON");
        assert_eq!(shifted["mappings"], json!(";;;;;;;;;;AAAA;AACA"));
        assert_eq!(shifted["sources"], json!(["video.tsx"]));
        assert_eq!(shift_source_map("not JSON", 1), None);
    }

    #[test]
    fn the_prelude_seeds_a_usable_generator() {
        let text = prelude(0);
        assert!(text.contains("let seed = 0x9e3779b9"));
        assert!(text.contains("Math.random"));
        assert!(prelude(7).contains("0x7"));
    }

    #[test]
    fn a_specifier_walks_up_from_its_directory_to_the_file() {
        assert_eq!(
            relative_specifier("/app/.nsh-motion/preview", "/app/video.tsx").as_deref(),
            Some("../../video.tsx")
        );
        assert_eq!(relative_specifier("/app", "/app/lib/hello.tsx").as_deref(), Some("./lib/hello.tsx"));
        assert_eq!(relative_specifier("/a/b", "/a/c/file.tsx").as_deref(), Some("../c/file.tsx"));
    }

    #[test]
    fn windows_specifiers_are_the_same_with_or_without_the_verbatim_prefix() {
        let plain = r"C:\app\.nsh-motion\preview";
        let verbatim = r"\\?\C:\app\.nsh-motion\preview";
        assert_eq!(relative_specifier(plain, r"C:\app\video.tsx").as_deref(), Some("../../video.tsx"));
        assert_eq!(relative_specifier(verbatim, r"\\?\C:\app\video.tsx").as_deref(), Some("../../video.tsx"));
        assert_eq!(relative_specifier(r"c:\app", r"C:\app\video.tsx").as_deref(), Some("./video.tsx"));
        let share = r"\\?\UNC\srv\share\app";
        assert_eq!(relative_specifier(share, r"\\?\UNC\srv\share\video.tsx").as_deref(), Some("../video.tsx"));
    }

    #[test]
    fn a_file_on_another_drive_or_server_has_no_specifier() {
        assert_eq!(relative_specifier(r"C:\app", r"D:\video.tsx"), None);
        assert_eq!(relative_specifier(r"\\a\share\app", r"\\b\share\video.tsx"), None);
    }

    #[test]
    fn the_verbatim_prefix_comes_off_windows_paths() {
        assert_eq!(strip_verbatim(PathBuf::from(r"\\?\C:\app\video.tsx")), PathBuf::from(r"C:\app\video.tsx"));
        assert_eq!(
            strip_verbatim(PathBuf::from(r"\\?\UNC\srv\share\video.tsx")),
            PathBuf::from(r"\\srv\share\video.tsx")
        );
        assert_eq!(strip_verbatim(PathBuf::from("/app/video.tsx")), PathBuf::from("/app/video.tsx"));
    }
}
