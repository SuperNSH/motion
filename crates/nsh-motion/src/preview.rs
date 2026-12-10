//! The interactive preview. `prepare` puts the preview's files inside the entry's own app, and `launch` is the
//! `nsh run` that opens one of them in a window. The app's directory stays the user's: nsh takes it as the app, so
//! assets, theme, locales, packages and hot reload work as they do for the app.
//!
//! In the app directory:
//! - `nsh.json`: the user's, with the `nsh-motion` and `nsh-motion/player` aliases added once (or created).
//! - `.nsh-motion/nsh-motion/`: the authoring modules, the player and `preview.ts`.
//! - `.nsh-motion/preview-<8 hex digits>.tsx`: the entry `nsh run` opens; it imports the preview module, then the entry.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::{bundle, error::Error};

/// The directory, inside the app, that holds the preview's files.
const STATE_DIR: &str = ".nsh-motion";
/// The directory of the modules inside `STATE_DIR`, which the aliases name.
const MODULE_DIR: &str = "nsh-motion";

/// The window's module, which only the preview entry imports.
const PREVIEW_FILES: &[(&str, &str)] = &[("preview.ts", include_str!("../../../tsx/preview.ts"))];

/// The aliases the user's `nsh.json` needs for the preview modules: the name and the file, from the app directory.
const ALIASES: &[(&str, &str)] = &[
    ("nsh-motion", "./.nsh-motion/nsh-motion/index.tsx"),
    ("nsh-motion/player", "./.nsh-motion/nsh-motion/player.tsx"),
];

/// The `nsh.json` `nsh init` writes, and the one a preview creates in an app that has none.
const TEMPLATE_CONFIG: &str = include_str!("../templates/nsh.json");

/// The window's stage is at most 960x540 points, which keeps the window within 1200x800 with its controls.
const MAX_STAGE: (f64, f64) = (960.0, 540.0);
const CHROME_HEIGHT: u32 = 260;
const MIN_WIDTH: u32 = 640;

/// The nsh install instructions, named when `nsh` is missing.
const INSTALL: &str = "curl -fsSL https://nsh.dev/install.sh | sh";

/// A command to run: the program and its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<String>,
}

/// What `prepare` left in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    /// The preview entry `nsh run` opens.
    pub entry: PathBuf,
    /// One line for the user when `prepare` changed `nsh.json` or created it.
    pub notice: Option<String>,
}

/// Prepares the preview of `entry` (a TSX file, or an app directory whose `nsh.json` names one) inside its app.
/// Files are written only when their content differs, so a second preview disturbs nothing that is running.
pub fn prepare(entry: &Path) -> Result<Prepared, Error> {
    let entry = bundle::resolve_entry(entry)?;
    let app = nsh_bundler::app_dir::app_dir(entry.parent().unwrap_or(Path::new(".")));
    // The config comes first: an invalid one stops the preview before anything else is written.
    let notice = ensure_config(&app.join("nsh.json"))?;
    let state = app.join(STATE_DIR);
    ensure_ignore(&state)?;
    let modules = state.join(MODULE_DIR);
    write_files(&modules, bundle::TSX_FILES)?;
    write_files(&modules, bundle::PLAYER_FILES)?;
    write_files(&modules, PREVIEW_FILES)?;
    let wrapper = format!("import \"./{MODULE_DIR}/preview\";\nimport {};\n", bundle::import_literal(&state, &entry));
    let file = state.join(entry_file_name(&app, &entry));
    write_text(&file, &wrapper)?;
    Ok(Prepared { entry: file, notice })
}

/// The name of the preview entry for `entry`: `preview-` and the first 8 hex digits of the blake3 hash of the
/// entry's path relative to the app.
fn entry_file_name(app: &Path, entry: &Path) -> String {
    let relative = entry.strip_prefix(app).unwrap_or(entry).to_string_lossy().replace('\\', "/");
    let digest = blake3::hash(relative.as_bytes()).to_hex();
    format!("preview-{}.tsx", &digest[..8])
}

/// Adds the preview aliases to the app's `nsh.json`, creating the file from the template when there is none. Returns
/// the notice for what it did, or none when nothing changed.
fn ensure_config(path: &Path) -> Result<Option<String>, Error> {
    let name = path.display().to_string();
    match nsh_bundler::app_dir::read(path) {
        Ok(text) => {
            let Some(updated) = config_with_aliases(&text).map_err(|why| Error::invalid(format!("{name}: {why}")))?
            else {
                return Ok(None);
            };
            write_atomic(path, &updated)?;
            Ok(Some(format!(
                "nsh-motion: added the nsh-motion and nsh-motion/player aliases to {name}, which the preview window imports through"
            )))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            write_atomic(path, TEMPLATE_CONFIG)?;
            Ok(Some(format!(
                "nsh-motion: created {name} with the nsh-motion aliases, which the preview window imports through"
            )))
        }
        Err(error) => Err(Error::io(format!("reading {name}"), error)),
    }
}

/// Replaces the file at `path` (a symlink is followed) with `text`, as UTF-8 without a BOM: the text goes to a
/// temporary file beside it, which is renamed over it. A failure removes the temporary file.
fn write_atomic(path: &Path, text: &str) -> Result<(), Error> {
    let target = bundle::canonical(path).unwrap_or_else(|_| path.to_path_buf());
    let name = target.file_name().map_or_else(|| "nsh.json".to_owned(), |name| name.to_string_lossy().into_owned());
    let temporary = target.with_file_name(format!("{name}.tmp-{}", std::process::id()));
    let result = std::fs::write(&temporary, text).and_then(|()| std::fs::rename(&temporary, &target));
    result.map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        Error::io(format!("writing {}", target.display()), error)
    })
}

/// What the preview needs from an app's aliases: the ones to add, and the ones under `./.nsh-motion/` to point at
/// their current target (the preview owns that directory, and a later version may have moved its files).
#[derive(Debug, PartialEq, Eq)]
struct Plan {
    add: Vec<(&'static str, &'static str)>,
    replace: Vec<(&'static str, &'static str)>,
}

/// The plan for `config`; an error for an alias that names another file, or for a `resolve` or `alias` of the
/// wrong shape.
fn plan(config: &Map<String, Value>) -> Result<Plan, String> {
    let alias = match config.get("resolve") {
        None => None,
        Some(Value::Object(resolve)) => match resolve.get("alias") {
            None => None,
            Some(Value::Object(alias)) => Some(alias),
            Some(_) => return Err("\"resolve\".\"alias\" is not an object".to_owned()),
        },
        Some(_) => return Err("\"resolve\" is not an object".to_owned()),
    };
    let mut add = Vec::new();
    let mut replace = Vec::new();
    for &(name, target) in ALIASES {
        match alias.and_then(|map| map.get(name)) {
            None => add.push((name, target)),
            Some(Value::String(current)) if current == target => {}
            Some(Value::String(current)) if current.starts_with("./.nsh-motion/") => replace.push((name, target)),
            Some(other) => {
                return Err(format!(
                    "\"resolve\".\"alias\".\"{name}\" is {other}, but the preview needs it to name {target}: change or remove that alias, then preview again"
                ));
            }
        }
    }
    Ok(Plan { add, replace })
}

/// Applies `plan` to a parsed config (the shape `plan` checked).
fn apply(config: &mut Map<String, Value>, plan: &Plan) {
    let resolve =
        config.entry("resolve").or_insert_with(|| json!({})).as_object_mut().expect("the plan checked resolve");
    let alias = resolve.entry("alias").or_insert_with(|| json!({})).as_object_mut().expect("the plan checked alias");
    for &(name, target) in plan.add.iter().chain(&plan.replace) {
        alias.insert(name.to_owned(), json!(target));
    }
}

/// A member of a JSON object: its key, where the key starts, and the span of its value.
struct Member {
    key: String,
    key_at: usize,
    value: (usize, usize),
}

fn skip_ws(bytes: &[u8], mut at: usize) -> usize {
    while at < bytes.len() && matches!(bytes[at], b' ' | b'\t' | b'\r' | b'\n') {
        at += 1;
    }
    at
}

/// The index after the string whose opening quote is at `start`.
fn string_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut at = start + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            b'"' => return Some(at + 1),
            _ => at += 1,
        }
    }
    None
}

/// The index after the JSON value that starts at `start`.
fn value_end(bytes: &[u8], start: usize) -> Option<usize> {
    match *bytes.get(start)? {
        b'"' => string_end(bytes, start),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut at = start;
            loop {
                match *bytes.get(at)? {
                    b'"' => at = string_end(bytes, at)?,
                    b'{' | b'[' => {
                        depth += 1;
                        at += 1;
                    }
                    b'}' | b']' => {
                        depth = depth.checked_sub(1)?;
                        at += 1;
                        if depth == 0 {
                            return Some(at);
                        }
                    }
                    _ => at += 1,
                }
            }
        }
        _ => {
            let mut at = start;
            while at < bytes.len() && !matches!(bytes[at], b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n') {
                at += 1;
            }
            (at > start).then_some(at)
        }
    }
}

/// The members of the object whose `{` is at `open`, and the index of its `}`. None when the text is not a plain
/// object the scanner follows (it then does not edit the text).
fn members(text: &str, open: usize) -> Option<(Vec<Member>, usize)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = skip_ws(bytes, open + 1);
    if *bytes.get(at)? == b'}' {
        return Some((out, at));
    }
    loop {
        if *bytes.get(at)? != b'"' {
            return None;
        }
        let key_end = string_end(bytes, at)?;
        let key: String = serde_json::from_str(&text[at..key_end]).ok()?;
        let colon = skip_ws(bytes, key_end);
        if *bytes.get(colon)? != b':' {
            return None;
        }
        let start = skip_ws(bytes, colon + 1);
        let end = value_end(bytes, start)?;
        out.push(Member { key, key_at: at, value: (start, end) });
        let next = skip_ws(bytes, end);
        match *bytes.get(next)? {
            b',' => at = skip_ws(bytes, next + 1),
            b'}' => return Some((out, next)),
            _ => return None,
        }
    }
}

/// CRLF when the file uses it, else LF.
fn line_ending(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// The file's indent unit: the leading whitespace of its first indented line, two spaces when there is none.
fn indent_unit(text: &str) -> String {
    text.split('\n')
        .find_map(|line| {
            let whitespace: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
            (!whitespace.is_empty() && line.len() > whitespace.len()).then_some(whitespace)
        })
        .unwrap_or_else(|| "  ".to_owned())
}

/// The leading whitespace of the line that holds byte `pos`.
fn line_indent(text: &str, pos: usize) -> String {
    let start = text[..pos].rfind('\n').map_or(0, |at| at + 1);
    text[start..].chars().take_while(|c| *c == ' ' || *c == '\t').collect()
}

fn json_str(text: &str) -> String {
    serde_json::to_string(text).expect("a string is JSON")
}

/// The alias entries, separated by commas and line breaks at `indent`; the first line is the caller's to indent.
fn entries_body(entries: &[(&str, &str)], indent: &str, eol: &str) -> String {
    let lines: Vec<String> =
        entries.iter().map(|(name, target)| format!("{}: {}", json_str(name), json_str(target))).collect();
    lines.join(&format!(",{eol}{indent}"))
}

/// The `alias` member, its key at `key_indent`, holding `entries`.
fn alias_member(key_indent: &str, unit: &str, eol: &str, entries: &[(&str, &str)]) -> String {
    let inner = format!("{key_indent}{unit}");
    format!("\"alias\": {{{eol}{inner}{}{eol}{key_indent}}}", entries_body(entries, &inner, eol))
}

/// The `resolve` member, its key at `key_indent`, holding an alias map with `entries`.
fn resolve_member(key_indent: &str, unit: &str, eol: &str, entries: &[(&str, &str)]) -> String {
    let inner = format!("{key_indent}{unit}");
    format!("\"resolve\": {{{eol}{inner}{}{eol}{key_indent}}}", alias_member(&inner, unit, eol, entries))
}

/// The edit that adds `body` (members at `child`) to the object opened at `open` and closed at `close`: after its
/// last member, or in its empty braces. `owner` is the indent of the line that holds the closing brace.
fn add_member(
    open: usize,
    close: usize,
    members: &[Member],
    child: &str,
    body: &str,
    owner: &str,
    eol: &str,
) -> (usize, usize, String) {
    match members.last() {
        Some(last) => (last.value.1, last.value.1, format!(",{eol}{child}{body}")),
        None => (open + 1, close, format!("{eol}{child}{body}{eol}{owner}")),
    }
}

/// The text of `text` with the plan's edits made in place, so the rest of the file stays byte for byte. None when
/// the scanner does not follow the file's structure.
fn edited(text: &str, plan: &Plan) -> Option<String> {
    let bytes = text.as_bytes();
    let open = skip_ws(bytes, 0);
    if *bytes.get(open)? != b'{' {
        return None;
    }
    let (root, close) = members(text, open)?;
    let eol = line_ending(text);
    let unit = indent_unit(text);
    let root_indent = line_indent(text, open);
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    match root.iter().find(|member| member.key == "resolve") {
        None => {
            let child = format!("{root_indent}{unit}");
            let body = resolve_member(&child, &unit, eol, &plan.add);
            edits.push(add_member(open, close, &root, &child, &body, &root_indent, eol));
        }
        Some(resolve) => {
            let resolve_at = resolve.value.0;
            if *bytes.get(resolve_at)? != b'{' {
                return None;
            }
            let (inner, inner_close) = members(text, resolve_at)?;
            let key_indent = line_indent(text, resolve.key_at);
            match inner.iter().find(|member| member.key == "alias") {
                None => {
                    let child = format!("{key_indent}{unit}");
                    let body = alias_member(&child, &unit, eol, &plan.add);
                    edits.push(add_member(resolve_at, inner_close, &inner, &child, &body, &key_indent, eol));
                }
                Some(alias) => {
                    let alias_at = alias.value.0;
                    if *bytes.get(alias_at)? != b'{' {
                        return None;
                    }
                    let (entries, entries_close) = members(text, alias_at)?;
                    let alias_indent = line_indent(text, alias.key_at);
                    let child = format!("{alias_indent}{unit}");
                    for entry in &entries {
                        if let Some((_, target)) = plan.replace.iter().find(|(name, _)| *name == entry.key) {
                            edits.push((entry.value.0, entry.value.1, json_str(target)));
                        }
                    }
                    if !plan.add.is_empty() {
                        let body = entries_body(&plan.add, &child, eol);
                        edits.push(add_member(alias_at, entries_close, &entries, &child, &body, &alias_indent, eol));
                    }
                }
            }
        }
    }
    // From the end, so each position still names the text it was found in.
    edits.sort_by_key(|edit| std::cmp::Reverse(edit.0));
    let mut out = text.to_owned();
    for (start, end, replacement) in edits {
        out.replace_range(start..end, &replacement);
    }
    Some(out)
}

/// The `nsh.json` text with the preview aliases in place, or `None` when it has them already. The edit is text
/// insertion, so the file keeps its own layout; it is kept only when it reads back as the config with the aliases.
/// Otherwise the config is written back re-serialised (two-space indent, final newline). An alias that names another
/// file is an error, and the user's mapping is not overwritten.
fn config_with_aliases(text: &str) -> Result<Option<String>, String> {
    let original = match serde_json::from_str::<Value>(text).map_err(|e| format!("not valid JSON: {e}"))? {
        Value::Object(map) => map,
        _ => return Err("the file is not a JSON object".to_owned()),
    };
    let plan = plan(&original)?;
    if plan.add.is_empty() && plan.replace.is_empty() {
        return Ok(None);
    }
    let mut expected = original;
    apply(&mut expected, &plan);
    if let Some(edited) = edited(text, &plan)
        && serde_json::from_str::<Value>(&edited).ok() == Some(Value::Object(expected.clone()))
    {
        return Ok(Some(edited));
    }
    let out = serde_json::to_string_pretty(&Value::Object(expected)).map_err(|e| e.to_string())?;
    Ok(Some(format!("{out}\n")))
}

/// Writes each named file of `files` into `dir` when its content differs.
fn write_files(dir: &Path, files: &[(&str, &str)]) -> Result<(), Error> {
    for (name, text) in files {
        write_text(&dir.join(name), text)?;
    }
    Ok(())
}

/// Writes `text` to `path` (creating its directory) unless the file already holds exactly that text.
/// Writes `state/.gitignore` as `*`, so git ignores the state directory's files. An ignore file that is there is left
/// alone, even when the user edited it.
pub(crate) fn ensure_ignore(state: &Path) -> Result<(), Error> {
    let ignore = state.join(".gitignore");
    if !ignore.exists() {
        write_text(&ignore, "*\n")?;
    }
    Ok(())
}

fn write_text(path: &Path, text: &str) -> Result<(), Error> {
    if std::fs::read_to_string(path).is_ok_and(|current| current == text) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| Error::io(format!("creating {}", parent.display()), e))?;
    }
    std::fs::write(path, text).map_err(|e| Error::io(format!("writing {}", path.display()), e))
}

/// The host a preview opens in: the names `nsh run --target` takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewTarget {
    Macos,
    Linux,
    Windows,
    Web,
}

impl PreviewTarget {
    /// The name `nsh run --target` takes.
    pub fn name(self) -> &'static str {
        match self {
            Self::Macos => "macos",
            Self::Linux => "linux",
            Self::Windows => "windows",
            Self::Web => "web",
        }
    }
}

/// Checks the target and port together: `--port` serves the web preview, so it needs `PreviewTarget::Web`.
pub fn check(target: Option<PreviewTarget>, port: Option<u16>) -> Result<(), Error> {
    match port {
        Some(_) if target != Some(PreviewTarget::Web) => {
            Err(Error::invalid("--port goes with --exact or --target web"))
        }
        _ => Ok(()),
    }
}

/// The `nsh run` that opens the preview entry `entry` with `nsh` as the program. Without a target it opens in a
/// window of `window` points on this desktop; with one, in that host. `--window-size` goes only to a desktop host
/// (nsh documents it for those), and `port` is passed on for the web host.
pub fn launch(
    nsh: &Path,
    entry: &Path,
    target: Option<PreviewTarget>,
    window: (u32, u32),
    port: Option<u16>,
) -> Result<Launch, Error> {
    check(target, port)?;
    let mut args = vec!["run".to_owned(), entry.to_string_lossy().into_owned()];
    if let Some(target) = target {
        args.push("--target".to_owned());
        args.push(target.name().to_owned());
    }
    if target != Some(PreviewTarget::Web) {
        args.push("--window-size".to_owned());
        args.push(format!("{}x{}", window.0, window.1));
    }
    if let Some(port) = port {
        args.push("--port".to_owned());
        args.push(port.to_string());
    }
    Ok(Launch { program: nsh.to_path_buf(), args })
}

/// The window for a `width` x `height` composition: its frame fits `MAX_STAGE` at its aspect ratio, with the
/// controls below it.
pub fn window_size(width: u32, height: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return window_size(16, 9);
    }
    let scale = (MAX_STAGE.0 / f64::from(width)).min(MAX_STAGE.1 / f64::from(height));
    let stage_width = (f64::from(width) * scale).round() as u32;
    let stage_height = (f64::from(height) * scale).round() as u32;
    (stage_width.max(MIN_WIDTH) + 32, stage_height + CHROME_HEIGHT)
}

/// The `nsh` to run: the path in the `NSH` variable, else `nsh` (or `nsh.exe`) on the search path.
pub fn nsh_binary(
    nsh_variable: Option<&std::ffi::OsStr>,
    search_path: Option<&std::ffi::OsStr>,
) -> Result<PathBuf, Error> {
    if let Some(value) = nsh_variable.filter(|value| !value.is_empty()) {
        let path = PathBuf::from(value);
        if path.is_file() {
            return Ok(path);
        }
        return Err(Error::invalid(format!("NSH is set to {}, which is not a file", path.display())));
    }
    let names: &[&str] = if cfg!(windows) { &["nsh.exe", "nsh"] } else { &["nsh"] };
    if let Some(search) = search_path {
        for dir in std::env::split_paths(search) {
            for name in names {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Ok(candidate);
                }
            }
        }
    }
    Err(Error::invalid(format!(
        "the preview runs the nsh command, which is not on PATH. Install it with `{INSTALL}`, or set NSH to its path. \
         To render a half-scale MP4 without it, use `nsh-motion preview --video <entry>`."
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aliases(text: &str) -> Value {
        let config: Value = serde_json::from_str(text).expect("JSON");
        config["resolve"]["alias"].clone()
    }

    #[test]
    fn the_window_keeps_the_composition_aspect_ratio_within_1200_by_800() {
        // 1920x1080 scales to 960x540; the window adds 32 points of padding and the controls.
        assert_eq!(window_size(1920, 1080), (992, 540 + CHROME_HEIGHT));
        // A tall frame is limited by the height and widened to the minimum window width.
        assert_eq!(window_size(1080, 1920), (MIN_WIDTH + 32, 540 + CHROME_HEIGHT));
        // A small frame is scaled up to the stage limit.
        assert_eq!(window_size(320, 180), (960 + 32, 540 + CHROME_HEIGHT));
        assert_eq!(window_size(0, 0), window_size(16, 9));
        for (width, height) in [(1920, 1080), (1080, 1920), (3840, 2160), (100, 4000)] {
            let (w, h) = window_size(width, height);
            assert!(w <= 1200 && h <= 800, "{width}x{height} gives {w}x{h}");
        }
    }

    #[test]
    fn nsh_comes_from_the_variable_first_then_the_search_path() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let tool = dir.path().join("nsh");
        std::fs::write(&tool, "").expect("writes");
        assert_eq!(nsh_binary(Some(tool.as_os_str()), None).expect("found"), tool);
        assert_eq!(nsh_binary(None, Some(dir.path().as_os_str())).expect("found"), tool);
        let missing = dir.path().join("elsewhere");
        assert!(nsh_binary(Some(missing.as_os_str()), Some(dir.path().as_os_str())).is_err());
    }

    #[test]
    fn a_missing_nsh_names_the_install_command_and_the_video_alternative() {
        let empty = tempfile::tempdir().expect("a temp dir");
        let message = nsh_binary(None, Some(empty.path().as_os_str())).expect_err("not found").to_string();
        assert!(message.contains("not on PATH"), "{message}");
        assert!(message.contains(INSTALL), "{message}");
        assert!(message.contains("nsh-motion preview --video"), "{message}");
    }

    #[test]
    fn the_launch_runs_nsh_run_on_the_preview_entry_at_the_window_size() {
        let entry = Path::new("/app/.nsh-motion/preview-1a2b3c4d.tsx");
        let launch = launch(Path::new("/bin/nsh"), entry, None, (992, 800), None).expect("launches");
        assert_eq!(launch.program, PathBuf::from("/bin/nsh"));
        assert_eq!(launch.args, ["run", "/app/.nsh-motion/preview-1a2b3c4d.tsx", "--window-size", "992x800"]);
    }

    #[test]
    fn each_desktop_target_passes_its_name_and_the_window_size() {
        let entry = Path::new("/app/.nsh-motion/preview-1a2b3c4d.tsx");
        for (target, name) in
            [(PreviewTarget::Macos, "macos"), (PreviewTarget::Linux, "linux"), (PreviewTarget::Windows, "windows")]
        {
            let launch = launch(Path::new("/bin/nsh"), entry, Some(target), (992, 800), None).expect("launches");
            assert_eq!(
                launch.args,
                ["run", "/app/.nsh-motion/preview-1a2b3c4d.tsx", "--target", name, "--window-size", "992x800"],
            );
        }
    }

    #[test]
    fn the_web_target_passes_its_port_and_no_window_size() {
        let entry = Path::new("/app/.nsh-motion/preview-1a2b3c4d.tsx");
        let plain = launch(Path::new("/bin/nsh"), entry, Some(PreviewTarget::Web), (992, 800), None).expect("launches");
        assert_eq!(plain.args, ["run", "/app/.nsh-motion/preview-1a2b3c4d.tsx", "--target", "web"]);
        let ported =
            launch(Path::new("/bin/nsh"), entry, Some(PreviewTarget::Web), (992, 800), Some(18790)).expect("launches");
        assert_eq!(ported.args, ["run", "/app/.nsh-motion/preview-1a2b3c4d.tsx", "--target", "web", "--port", "18790"]);
    }

    #[test]
    fn a_port_needs_the_web_target() {
        let entry = Path::new("/app/.nsh-motion/preview-1a2b3c4d.tsx");
        let message = launch(Path::new("/bin/nsh"), entry, None, (992, 800), Some(18790))
            .expect_err("a port without the web target")
            .to_string();
        assert!(message.contains("--target web"), "{message}");
        assert!(launch(Path::new("/bin/nsh"), entry, Some(PreviewTarget::Macos), (992, 800), Some(1)).is_err());
        assert!(check(Some(PreviewTarget::Web), Some(0)).is_ok());
        assert!(check(None, None).is_ok());
    }

    #[test]
    fn the_aliases_are_added_when_resolve_is_missing() {
        let text = config_with_aliases("{\n  \"nsh\": \">=0.9.0\"\n}\n").expect("ok").expect("changed");
        assert!(text.ends_with("}\n"), "{text:?}");
        assert!(text.starts_with("{\n  \"nsh\": \">=0.9.0\",\n  \"resolve\": {"), "{text}");
        assert_eq!(aliases(&text)["nsh-motion"], "./.nsh-motion/nsh-motion/index.tsx");
        assert_eq!(aliases(&text)["nsh-motion/player"], "./.nsh-motion/nsh-motion/player.tsx");
    }

    #[test]
    fn existing_keys_and_aliases_keep_their_order() {
        let text =
            config_with_aliases("{\"zeta\": 1, \"resolve\": {\"alias\": {\"@lib\": \"./lib/x.ts\"}}, \"alpha\": true}")
                .expect("ok")
                .expect("changed");
        let places = ["\"zeta\"", "\"resolve\"", "\"@lib\"", "\"nsh-motion\"", "\"alpha\""]
            .map(|key| text.find(key).unwrap_or_else(|| panic!("{key} is missing from {text}")));
        assert!(places.is_sorted(), "{text}");
    }

    #[test]
    fn an_alias_that_names_another_file_is_a_conflict_and_nothing_is_written() {
        let error = config_with_aliases("{\"resolve\": {\"alias\": {\"nsh-motion\": \"./mine/index.ts\"}}}")
            .expect_err("a conflict");
        assert!(error.contains("\"nsh-motion\"") && error.contains("./mine/index.ts"), "{error}");
    }

    #[test]
    fn aliases_already_in_place_change_nothing() {
        let text = "{\"resolve\": {\"alias\": {\"nsh-motion\": \"./.nsh-motion/nsh-motion/index.tsx\", \"nsh-motion/player\": \"./.nsh-motion/nsh-motion/player.tsx\"}}}";
        assert_eq!(config_with_aliases(text), Ok(None));
    }

    #[test]
    fn invalid_json_and_a_non_object_resolve_are_reported() {
        assert!(config_with_aliases("{ nope").expect_err("invalid").contains("not valid JSON"));
        assert!(config_with_aliases("{\"resolve\": 3}").expect_err("not an object").contains("resolve"));
    }

    #[test]
    fn the_init_template_ships_the_preview_aliases() {
        assert_eq!(config_with_aliases(TEMPLATE_CONFIG), Ok(None));
    }

    const INDEX: &str = "./.nsh-motion/nsh-motion/index.tsx";
    const PLAYER: &str = "./.nsh-motion/nsh-motion/player.tsx";

    /// The two-space layout of a file with `"nsh": ">=0.9.0"` and the aliases added, for re-indenting in the tests.
    const TWO_SPACES: &str = r#"{
  "nsh": ">=0.9.0",
  "resolve": {
    "alias": {
      "nsh-motion": "./.nsh-motion/nsh-motion/index.tsx",
      "nsh-motion/player": "./.nsh-motion/nsh-motion/player.tsx"
    }
  }
}
"#;

    /// `TWO_SPACES` with each level indented by `unit` instead of two spaces.
    fn reindent(unit: &str) -> String {
        TWO_SPACES
            .lines()
            .map(|line| {
                let spaces = line.len() - line.trim_start().len();
                format!("{}{}", unit.repeat(spaces / 2), line.trim_start())
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n"
    }

    #[test]
    fn two_space_files_gain_the_aliases_in_place() {
        let out = config_with_aliases("{\n  \"nsh\": \">=0.9.0\"\n}\n").expect("ok").expect("changed");
        assert_eq!(out, TWO_SPACES);
    }

    #[test]
    fn four_space_and_tab_files_keep_their_indent_unit() {
        let four = config_with_aliases("{\n    \"nsh\": \">=0.9.0\"\n}\n").expect("ok").expect("changed");
        assert_eq!(four, reindent("    "));
        let tabs = config_with_aliases("{\n\t\"nsh\": \">=0.9.0\"\n}\n").expect("ok").expect("changed");
        assert_eq!(tabs, reindent("\t"));
    }

    #[test]
    fn crlf_files_keep_their_line_endings() {
        let out = config_with_aliases("{\r\n  \"nsh\": \">=0.9.0\"\r\n}\r\n").expect("ok").expect("changed");
        assert_eq!(out, TWO_SPACES.replace('\n', "\r\n"));
    }

    #[test]
    fn a_one_line_file_gains_the_aliases_and_still_parses() {
        let out = config_with_aliases("{\"nsh\":\">=0.9.0\"}").expect("ok").expect("changed");
        assert!(out.starts_with("{\"nsh\":\">=0.9.0\",\n"), "{out}");
        let value: Value = serde_json::from_str(&out).expect("JSON");
        assert_eq!(value["resolve"]["alias"]["nsh-motion"], INDEX);
        assert_eq!(value["resolve"]["alias"]["nsh-motion/player"], PLAYER);
    }

    #[test]
    fn an_empty_object_gains_the_resolve_member() {
        let out = config_with_aliases("{}").expect("ok").expect("changed");
        assert_eq!(out, TWO_SPACES.replace("  \"nsh\": \">=0.9.0\",\n", "").trim_end_matches('\n'));
    }

    #[test]
    fn an_empty_alias_map_and_a_populated_one_keep_their_entries() {
        let empty =
            config_with_aliases("{\n  \"resolve\": {\n    \"alias\": {}\n  }\n}\n").expect("ok").expect("changed");
        assert_eq!(empty, TWO_SPACES.replace("  \"nsh\": \">=0.9.0\",\n", ""));
        let populated = config_with_aliases(
            "{\n  \"resolve\": {\n    \"alias\": {\n      \"@lib\": \"./lib/x.ts\"\n    }\n  }\n}\n",
        )
        .expect("ok")
        .expect("changed");
        assert!(
            populated.contains(
                "      \"@lib\": \"./lib/x.ts\",\n      \"nsh-motion\": \"./.nsh-motion/nsh-motion/index.tsx\",\n"
            ),
            "{populated}"
        );
        let value: Value = serde_json::from_str(&populated).expect("JSON");
        assert_eq!(value["resolve"]["alias"]["@lib"], "./lib/x.ts");
        assert_eq!(value["resolve"]["alias"]["nsh-motion/player"], PLAYER);
    }

    #[test]
    fn a_resolve_without_an_alias_map_gains_one_after_its_members() {
        let out = config_with_aliases("{\n  \"resolve\": {\n    \"theme\": \"x.json\"\n  }\n}\n")
            .expect("ok")
            .expect("changed");
        assert!(out.contains("    \"theme\": \"x.json\",\n    \"alias\": {\n      \"nsh-motion\""), "{out}");
        let value: Value = serde_json::from_str(&out).expect("JSON");
        assert_eq!(value["resolve"]["theme"], "x.json");
        assert_eq!(value["resolve"]["alias"]["nsh-motion"], INDEX);
    }

    #[test]
    fn braces_and_escaped_quotes_inside_strings_do_not_move_the_edit() {
        let input = r#"{
  "note": "a } { \"b\" \\",
  "nsh": ">=0.9.0"
}
"#;
        let out = config_with_aliases(input).expect("ok").expect("changed");
        assert!(
            out.starts_with(
                r#"{
  "note": "a } { \"b\" \\",
  "nsh": ">=0.9.0",
  "resolve""#
            ),
            "{out}"
        );
        let value: Value = serde_json::from_str(&out).expect("JSON");
        assert_eq!(value["note"], "a } { \"b\" \\");
        assert_eq!(value["resolve"]["alias"]["nsh-motion"], INDEX);
    }

    #[test]
    fn an_alias_under_the_preview_directory_is_moved_to_the_current_path() {
        let out = config_with_aliases(r#"{"resolve": {"alias": {"nsh-motion": "./.nsh-motion/old/index.tsx"}}}"#)
            .expect("ok")
            .expect("changed");
        let value: Value = serde_json::from_str(&out).expect("JSON");
        assert_eq!(value["resolve"]["alias"]["nsh-motion"], INDEX);
        assert_eq!(value["resolve"]["alias"]["nsh-motion/player"], PLAYER);
    }

    #[test]
    fn a_root_that_is_not_an_object_is_an_error() {
        assert!(config_with_aliases("[]").expect_err("not an object").contains("JSON object"));
    }
}
