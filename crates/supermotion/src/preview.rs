//! The interactive preview. `prepare` puts the preview's files inside the entry's own app, and `launch` is the
//! `nsh run` that opens one of them in a window. The app's directory stays the user's: nsh takes it as the app, so
//! assets, theme, locales, packages and hot reload work as they do for the app.
//!
//! In the app directory:
//! - `nsh.json`: the user's, with the `supermotion` and `supermotion/player` aliases and the studio's `capabilities` added
//!   once (or created).
//! - `.supermotion/supermotion/`: the authoring modules, the player and `preview.ts`.
//! - `.supermotion/preview-<8 hex digits>.tsx`: the entry `nsh run` opens; it names the studio's paths on `globalThis`,
//!   imports the preview module, then the entry.

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::Instant,
};

use nsh_core::{ApproxTextEngine, Points, Size};
use serde_json::{Map, Value, json};

use crate::{
    AudioClip, Cancel, Driver, Error,
    assets::AssetResolver,
    bundle::{self, Bundle},
    render, studio_edits,
};

/// The directory, inside the app, that holds the preview's files.
const STATE_DIR: &str = ".supermotion";
/// The directory of the modules inside `STATE_DIR`, which the aliases name.
const MODULE_DIR: &str = "supermotion";
const AUDIO_DIR: &str = "audio";
const FONTS_DIR: &str = "fonts";
const PREVIEW_AUDIO_PREFIX: &str = "preview-audio-";
const AUDIO_POST_MARKER: &str = "\"supermotion:audio\"";
const MIX_RATE: u32 = 48_000;
const MIX_CHANNELS: u16 = 2;
const MIN_RATE: f64 = 0.5;
const MAX_RATE: f64 = 2.0;
const MIN_SEEK_SLICE_S: f64 = 0.005;
const WAV_HEADER_LEN: usize = 44;

/// The window's modules, which only the preview entry imports.
const PREVIEW_FILES: &[(&str, &str)] = &[
    ("preview.ts", include_str!("../../../tsx/preview.ts")),
    ("native-studio.tsx", include_str!("../../../tsx/native-studio.tsx")),
    ("native-studio-state.ts", include_str!("../../../tsx/native-studio-state.ts")),
    ("native-studio-store.ts", include_str!("../../../tsx/native-studio-store.ts")),
    ("native-studio-ui.tsx", include_str!("../../../tsx/native-studio-ui.tsx")),
    ("native-studio-stage.tsx", include_str!("../../../tsx/native-studio-stage.tsx")),
    ("native-studio-shortcuts.tsx", include_str!("../../../tsx/native-studio-shortcuts.tsx")),
    ("native-studio-timeline.tsx", include_str!("../../../tsx/native-studio-timeline.tsx")),
    ("native-studio-inspector.tsx", include_str!("../../../tsx/native-studio-inspector.tsx")),
];

/// The aliases the user's `nsh.json` needs for the preview modules: the name and the file, from the app directory.
const ALIASES: &[(&str, &str)] = &[
    ("supermotion", "./.supermotion/supermotion/index.tsx"),
    ("supermotion/player", "./.supermotion/supermotion/player.tsx"),
];

/// The `nsh.json` `nsh init` writes, and the one a preview creates in an app that has none.
const TEMPLATE_CONFIG: &str = include_str!("../templates/nsh.json");

const MAX_WINDOW: (f64, f64) = (1280.0, 800.0);
const STAGE_MARGIN: u32 = 12;
const SIDEBAR_WIDTH: u32 = 300;
const TOP_BAR_HEIGHT: u32 = 84;
const DOCK_HEIGHT: u32 = 286;
const MIN_WIDTH: u32 = 960;
const STUDIO_WIDTH_CHROME: u32 = STAGE_MARGIN * 3 + SIDEBAR_WIDTH;
const STUDIO_HEIGHT_CHROME: u32 = STAGE_MARGIN * 4 + TOP_BAR_HEIGHT + DOCK_HEIGHT;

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
    let fonts = state.join(FONTS_DIR);
    for (name, bytes) in nsh_render::bundled_font_files() {
        write_bytes(&fonts.join(name), bytes)?;
    }
    let stem = entry_stem(&app, &entry);
    let audio_module = prepare_entry_audio(&state, &entry, &stem)?;
    let header = studio_paths_line(&entry, &fonts)?;
    let wrapper = match &audio_module {
        Some(module) => format!(
            "{header}import \"./{MODULE_DIR}/preview\";\nimport \"./{module}\";\nimport {};\n",
            bundle::import_literal(&state, &entry)
        ),
        None => {
            format!("{header}import \"./{MODULE_DIR}/preview\";\nimport {};\n", bundle::import_literal(&state, &entry))
        }
    };
    let file = state.join(format!("preview-{stem}.tsx"));
    write_text(&file, &wrapper)?;
    Ok(Prepared { entry: file, notice })
}

fn entry_stem(app: &Path, entry: &Path) -> String {
    let relative = entry.strip_prefix(app).unwrap_or(entry).to_string_lossy().replace('\\', "/");
    let digest = blake3::hash(relative.as_bytes()).to_hex();
    digest[..8].to_owned()
}

fn studio_paths_line(entry: &Path, fonts_dir: &Path) -> Result<String, Error> {
    let sidecar = studio_edits::sidecar_path(entry)?;
    let mut paths = Map::new();
    paths.insert("entry".to_owned(), json!(entry.to_string_lossy()));
    paths.insert("sidecar".to_owned(), json!(sidecar.to_string_lossy()));
    paths.insert("fontsDir".to_owned(), json!(fonts_dir.to_string_lossy()));
    Ok(format!(
        "(globalThis as {{ __superMotionStudioPaths?: unknown }}).__superMotionStudioPaths = {};\n",
        Value::Object(paths)
    ))
}

/// Adds what the preview and the studio need to the app's `nsh.json`, creating the file from the template when there is
/// none. Returns the notice for what it did, or none when nothing changed.
fn ensure_config(path: &Path) -> Result<Option<String>, Error> {
    let name = path.display().to_string();
    match nsh_bundler::app_dir::read(path) {
        Ok(text) => {
            let Some((updated, changes)) =
                config_updated(&text).map_err(|why| Error::invalid(format!("{name}: {why}")))?
            else {
                return Ok(None);
            };
            write_atomic(path, &updated)?;
            let mut lines = Vec::new();
            if changes.aliases {
                lines.push(format!(
                    "supermotion: added the supermotion and supermotion/player aliases to {name}, which the preview window imports through"
                ));
            }
            if changes.capabilities {
                lines.push(format!(
                    "{name}: added capabilities.fs read/write in the app and process.execute supermotion for the studio's Save and Export"
                ));
            }
            Ok(Some(lines.join("\n")))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            write_atomic(path, TEMPLATE_CONFIG)?;
            Ok(Some(format!(
                "supermotion: created {name} with the supermotion aliases, which the preview window imports through, and the capabilities the studio's Save and Export run under"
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Changes {
    aliases: bool,
    capabilities: bool,
}

/// What the preview and the studio need from an app's `nsh.json`: the members to add, as the objects that lack them
/// (`resolve.alias` for the preview modules, `capabilities` for the studio), and the aliases under `./.supermotion/`
/// to point at their current target (the preview owns that directory, and a later version may have moved its files).
#[derive(Debug, PartialEq, Eq)]
struct Plan {
    grants: Map<String, Value>,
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
    let mut add = Map::new();
    let mut replace = Vec::new();
    for &(name, target) in ALIASES {
        match alias.and_then(|map| map.get(name)) {
            None => {
                add.insert(name.to_owned(), json!(target));
            }
            Some(Value::String(current)) if current == target => {}
            Some(Value::String(current)) if current.starts_with("./.supermotion/") => replace.push((name, target)),
            Some(other) => {
                return Err(format!(
                    "\"resolve\".\"alias\".\"{name}\" is {other}, but the preview needs it to name {target}: change or remove that alias, then preview again"
                ));
            }
        }
    }
    let mut grants = Map::new();
    if !add.is_empty() {
        grants.insert("resolve".to_owned(), json!({ "alias": Value::Object(add) }));
    }
    // why: nsh denies undeclared file writes, subprocesses, the clipboard and audio, and declaring any capability drops the rest; the studio saves the sidecar, spawns supermotion render and copies TSX, and the preview plays audio.
    let capabilities = json!({
        "clipboard": true,
        "audio": true,
        "fs": { "read": ["."], "write": ["."] },
        "process": { "execute": ["supermotion"] }
    });
    if let Some(lacking) = lacking(config.get("capabilities"), &capabilities) {
        grants.insert("capabilities".to_owned(), lacking);
    }
    Ok(Plan { grants, replace })
}

fn lacking(have: Option<&Value>, wanted: &Value) -> Option<Value> {
    match have {
        None | Some(Value::Null) => Some(wanted.clone()),
        Some(Value::Object(have)) => match wanted {
            Value::Object(wanted) => {
                let lacking: Map<String, Value> = wanted
                    .iter()
                    .filter_map(|(key, wanted)| lacking(have.get(key), wanted).map(|part| (key.clone(), part)))
                    .collect();
                (!lacking.is_empty()).then_some(Value::Object(lacking))
            }
            _ => None,
        },
        Some(Value::Array(have)) => match wanted {
            Value::Array(wanted) => {
                let lacking: Vec<Value> = wanted.iter().filter(|item| !have.contains(item)).cloned().collect();
                (!lacking.is_empty()).then_some(Value::Array(lacking))
            }
            _ => None,
        },
        Some(_) => None,
    }
}

/// Applies `plan` to a parsed config (the shape `plan` checked).
fn apply(config: &mut Map<String, Value>, plan: &Plan) {
    merge(config, &plan.grants);
    let resolve =
        config.entry("resolve").or_insert_with(|| json!({})).as_object_mut().expect("the plan checked resolve");
    let alias = resolve.entry("alias").or_insert_with(|| json!({})).as_object_mut().expect("the plan checked alias");
    for &(name, target) in &plan.replace {
        alias.insert(name.to_owned(), json!(target));
    }
}

fn merge(config: &mut Map<String, Value>, grants: &Map<String, Value>) {
    for (key, grant) in grants {
        let have = config.entry(key.clone()).or_insert(Value::Null);
        if have.is_null() {
            *have = grant.clone();
        } else if let (Value::Object(have), Value::Object(grant)) = (&mut *have, grant) {
            merge(have, grant);
        } else if let (Value::Array(have), Value::Array(lacking)) = (&mut *have, grant) {
            have.extend(lacking.iter().cloned());
        }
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

fn json_text(value: &Value, indent: &str, unit: &str, eol: &str) -> String {
    match value {
        Value::Object(map) if !map.is_empty() => {
            let inner = format!("{indent}{unit}");
            let members: Vec<String> = map
                .iter()
                .map(|(key, value)| format!("{}: {}", json_str(key), json_text(value, &inner, unit, eol)))
                .collect();
            format!("{{{eol}{inner}{}{eol}{indent}}}", members.join(&format!(",{eol}{inner}")))
        }
        Value::Array(items) if !items.is_empty() => {
            format!("[{}]", items.iter().map(|item| json_text(item, indent, unit, eol)).collect::<Vec<_>>().join(", "))
        }
        other => other.to_string(),
    }
}

fn array_edit(text: &str, start: usize, end: usize, lacking: &[Value], eol: &str) -> Option<(usize, usize, String)> {
    let (bytes, close) = (text.as_bytes(), end.checked_sub(1)?);
    if bytes.get(start) != Some(&b'[') || bytes.get(close) != Some(&b']') {
        return None;
    }
    let body = lacking.iter().map(|item| item.to_string()).collect::<Vec<_>>().join(", ");
    let last = start + 1 + text[start + 1..close].trim_end().len();
    if last == start + 1 {
        Some((start, end, format!("[{body}]")))
    } else if text[start..close].contains('\n') {
        Some((close, close, format!(",{eol}{}{body}", line_indent(text, last - 1))))
    } else {
        Some((close, close, format!(", {body}")))
    }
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

fn grant_edits(
    text: &str,
    open: usize,
    close: usize,
    entries: &[Member],
    grants: &Map<String, Value>,
    owner: &str,
    unit: &str,
    eol: &str,
    edits: &mut Vec<(usize, usize, String)>,
) -> Option<()> {
    let (bytes, child, mut added) = (text.as_bytes(), format!("{owner}{unit}"), Vec::new());
    for (key, grant) in grants {
        let Some(member) = entries.iter().find(|member| member.key == key.as_str()) else {
            added.push(format!("{}: {}", json_str(key), json_text(grant, &child, unit, eol)));
            continue;
        };
        let (start, end) = member.value;
        let indent = line_indent(text, member.key_at);
        match (bytes.get(start), grant) {
            (Some(b'n'), _) => edits.push((start, end, json_text(grant, &indent, unit, eol))),
            (Some(b'{'), Value::Object(inner)) => {
                let (inner_members, inner_close) = members(text, start)?;
                grant_edits(text, start, inner_close, &inner_members, inner, &indent, unit, eol, edits)?;
            }
            (Some(b'['), Value::Array(lacking)) => edits.push(array_edit(text, start, end, lacking, eol)?),
            _ => return None,
        }
    }
    if !added.is_empty() {
        let body = added.join(&format!(",{eol}{child}"));
        edits.push(add_member(open, close, entries, &child, &body, owner, eol));
    }
    Some(())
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
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    grant_edits(text, open, close, &root, &plan.grants, &line_indent(text, open), &unit, eol, &mut edits)?;
    if !plan.replace.is_empty() {
        let resolve = root.iter().find(|member| member.key == "resolve")?;
        let (inner, _) = members(text, resolve.value.0)?;
        let alias = inner.iter().find(|member| member.key == "alias")?;
        let (entries, _) = members(text, alias.value.0)?;
        for &(name, target) in &plan.replace {
            let entry = entries.iter().find(|entry| entry.key == name)?;
            edits.push((entry.value.0, entry.value.1, json_str(target)));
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

/// The `nsh.json` text with the preview aliases and the studio's capabilities in place, and what was added; `None`
/// when it has them already. The edit is text insertion, so the file keeps its own layout; it is kept only when it
/// reads back as the config with the plan applied. Otherwise the config is written back re-serialised (two-space
/// indent, final newline). An alias that names another file is an error, and the user's mapping is not overwritten.
fn config_updated(text: &str) -> Result<Option<(String, Changes)>, String> {
    let original = match serde_json::from_str::<Value>(text).map_err(|e| format!("not valid JSON: {e}"))? {
        Value::Object(map) => map,
        _ => return Err("the file is not a JSON object".to_owned()),
    };
    let plan = plan(&original)?;
    if plan.grants.is_empty() && plan.replace.is_empty() {
        return Ok(None);
    }
    let changes = Changes {
        aliases: plan.grants.contains_key("resolve") || !plan.replace.is_empty(),
        capabilities: plan.grants.contains_key("capabilities"),
    };
    let mut expected = original;
    apply(&mut expected, &plan);
    if let Some(edited) = edited(text, &plan)
        && serde_json::from_str::<Value>(&edited).ok() == Some(Value::Object(expected.clone()))
    {
        return Ok(Some((edited, changes)));
    }
    let out = serde_json::to_string_pretty(&Value::Object(expected)).map_err(|e| e.to_string())?;
    Ok(Some((format!("{out}\n"), changes)))
}

/// Writes each named file of `files` into `dir` when its content differs.
fn write_files(dir: &Path, files: &[(&str, &str)]) -> Result<(), Error> {
    for (name, text) in files {
        write_text(&dir.join(name), text)?;
    }
    Ok(())
}

/// Writes `state/.gitignore` as `*`, so git ignores the state directory's files. An ignore file that is there is left
/// alone, even when the user edited it.
pub(crate) fn ensure_ignore(state: &Path) -> Result<(), Error> {
    let ignore = state.join(".gitignore");
    if !ignore.exists() {
        write_text(&ignore, "*\n")?;
    }
    Ok(())
}

/// Writes `text` to `path` (creating its directory) unless the file already holds exactly that text.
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

pub fn window_size(width: u32, height: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return window_size(16, 9);
    }
    let room = (MAX_WINDOW.0 - f64::from(STUDIO_WIDTH_CHROME), MAX_WINDOW.1 - f64::from(STUDIO_HEIGHT_CHROME));
    let scale = (room.0 / f64::from(width)).min(room.1 / f64::from(height));
    let frame_width = (f64::from(width) * scale).round() as u32;
    let frame_height = (f64::from(height) * scale).round() as u32;
    ((frame_width + STUDIO_WIDTH_CHROME).max(MIN_WIDTH), frame_height + STUDIO_HEIGHT_CHROME)
}

/// The `nsh` to run: the path in the `NSH` variable, else the one with the highest `--version` among `~/.local/bin`,
/// `~/.nsh/bin` and the search path, in that order for a tie.
pub fn nsh_binary(
    nsh_variable: Option<&std::ffi::OsStr>,
    search_path: Option<&std::ffi::OsStr>,
    home: Option<&std::ffi::OsStr>,
) -> Result<PathBuf, Error> {
    if let Some(value) = nsh_variable.filter(|value| !value.is_empty()) {
        let path = PathBuf::from(value);
        if path.is_file() {
            return Ok(path);
        }
        return Err(Error::invalid(format!("NSH is set to {}, which is not a file", path.display())));
    }
    let names: &[&str] = if cfg!(windows) { &["nsh.exe", "nsh"] } else { &["nsh"] };
    let mut dirs = Vec::new();
    if let Some(home) = home.filter(|home| !home.is_empty()) {
        let home = PathBuf::from(home);
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join(".nsh/bin"));
    }
    if let Some(search) = search_path {
        dirs.extend(std::env::split_paths(search));
    }
    let mut seen = BTreeSet::new();
    let mut newest: Option<((u64, u64, u64), PathBuf)> = None;
    for dir in &dirs {
        for name in names {
            let candidate = dir.join(name);
            if !candidate.is_file() {
                continue;
            }
            let canonical = bundle::canonical(&candidate).unwrap_or_else(|_| candidate.clone());
            if !seen.insert(canonical) {
                continue;
            }
            let version = version_of(&candidate);
            if newest.as_ref().is_none_or(|(best, _)| version > *best) {
                newest = Some((version, candidate));
            }
        }
    }
    newest.map(|(_, path)| path).ok_or_else(|| {
        Error::invalid(format!(
            "the preview runs the nsh command, which is not on PATH. Install it with `{INSTALL}`, or set NSH to its path. \
             To render a half-scale MP4 without it, use `supermotion preview --video <entry>`."
        ))
    })
}

fn version_of(candidate: &Path) -> (u64, u64, u64) {
    let Ok(output) = std::process::Command::new(candidate).arg("--version").output() else {
        return (0, 0, 0);
    };
    version_in(&String::from_utf8_lossy(&[output.stdout, output.stderr].concat())).unwrap_or((0, 0, 0))
}

fn version_in(text: &str) -> Option<(u64, u64, u64)> {
    let bytes = text.as_bytes();
    let number = |at: &mut usize| -> Option<u64> {
        let start = *at;
        while bytes.get(*at).is_some_and(u8::is_ascii_digit) {
            *at += 1;
        }
        if *at == start {
            return None;
        }
        bytes[start..*at]
            .iter()
            .try_fold(0_u64, |value, digit| value.checked_mul(10)?.checked_add(u64::from(digit - b'0')))
    };
    let dotted = |at: &mut usize| -> Option<u64> {
        let value = number(at)?;
        (*bytes.get(*at)? == b'.').then(|| {
            *at += 1;
            value
        })
    };
    (0..bytes.len()).find_map(|start| {
        let mut at = start;
        Some((dotted(&mut at)?, dotted(&mut at)?, number(&mut at)?))
    })
}

/// The `PATH` the preview's `nsh run` child gets: the running `supermotion`'s directory first unless the search path already
/// has it, so the studio's Export MP4 (`supermotion` by name, the form `nsh.json` grants) finds it however the preview was launched.
pub fn child_path(search_path: Option<&std::ffi::OsStr>, binary_dir: Option<&Path>) -> std::ffi::OsString {
    let mut dirs = Vec::new();
    if let Some(dir) = binary_dir.filter(|dir| dir.is_dir()) {
        let canonical = bundle::canonical(dir).unwrap_or_else(|_| dir.to_path_buf());
        let present = search_path.is_some_and(|search| {
            std::env::split_paths(search).any(|entry| bundle::canonical(&entry).is_ok_and(|entry| entry == canonical))
        });
        if !present {
            dirs.push(dir.to_path_buf());
        }
    }
    if let Some(search) = search_path {
        dirs.extend(std::env::split_paths(search));
    }
    std::env::join_paths(dirs).unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct AudioTrackSummary {
    pub composition_id: String,
    pub fps: f64,
    pub duration_in_frames: u32,
    pub duration_s: f64,
    pub clips: Vec<AudioClip>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct WavPcm {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Vec<i16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioBackend {
    Afplay,
    Ffplay,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioCommandSpec {
    pub backend: AudioBackend,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub temp_wav: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioPlaybackStatus {
    Silent,
    Unavailable,
    Stopped,
    Paused,
    Playing,
    Muted,
    Ended,
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct PreviewAudioOptions {
    pub muted: bool,
    pub volume: f32,
    pub rate: f64,
    pub looped: bool,
    pub duration_s: f64,
}

impl Default for PreviewAudioOptions {
    fn default() -> Self {
        Self { muted: false, volume: 1.0, rate: 1.0, looped: false, duration_s: 0.0 }
    }
}

impl PreviewAudioOptions {
    pub fn from_env() -> Self {
        let muted = std::env::var_os("SUPERMOTION_PREVIEW_MUTED")
            .and_then(|value| value.into_string().ok())
            .is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"));
        Self { muted, ..Self::default() }
    }
}

pub fn is_clip_audible(clip: &AudioClip, duration_s: f64) -> bool {
    if !duration_s.is_finite() || duration_s <= 0.0 {
        return false;
    }
    if !clip.volume.is_finite() || clip.volume <= 0.0 {
        return false;
    }
    if !clip.start_s.is_finite() || clip.start_s >= duration_s {
        return false;
    }
    if clip.end_s.is_some_and(|end| !end.is_finite() || end <= 0.0 || end <= clip.start_s) {
        return false;
    }
    let cut = (-clip.start_s).max(0.0);
    let trim_start =
        if clip.looped { clip.trim_start_s.max(0.0) } else { clip.trim_start_s.max(0.0) + cut * clip.playback_rate };
    if let Some(trim_end) = clip.trim_end_s
        && (!trim_end.is_finite() || trim_end <= trim_start)
    {
        return false;
    }
    clip.envelope.is_empty() || clip.envelope.iter().any(|&(_, gain)| gain.is_finite() && gain > 0.0)
}

pub fn has_audible_audio(clips: &[AudioClip], duration_s: f64) -> bool {
    clips.iter().any(|clip| is_clip_audible(clip, duration_s))
}

pub fn detect_audio(
    bundle: &Bundle,
    composition: Option<&str>,
    props: Option<&Value>,
) -> Result<Option<AudioTrackSummary>, Error> {
    let size = Size::new(Points(1920.0), Points(1080.0));
    let mut driver = Driver::start(bundle, size, 1.0, ApproxTextEngine)?;
    if let Some(props) = props {
        driver.set_props(props.clone())?;
    }
    let meta = driver.select(composition)?;
    for frame in 0..meta.duration_in_frames {
        driver.step(frame)?;
    }
    let clips = driver.audio_clips();
    let duration_s = f64::from(meta.duration_in_frames) / meta.fps;
    if !has_audible_audio(&clips, duration_s) {
        return Ok(None);
    }
    Ok(Some(AudioTrackSummary {
        composition_id: meta.id,
        fps: meta.fps,
        duration_in_frames: meta.duration_in_frames,
        duration_s,
        clips,
    }))
}

pub fn detect_all_audio(bundle: &Bundle) -> Result<Vec<AudioTrackSummary>, Error> {
    if !bundle.code().contains(AUDIO_POST_MARKER) {
        return Ok(Vec::new());
    }
    let size = Size::new(Points(1920.0), Points(1080.0));
    let mut driver = Driver::start(bundle, size, 1.0, ApproxTextEngine)?;
    driver.resolve_compositions(None)?;
    let ids: Vec<String> = driver.compositions().into_iter().map(|meta| meta.id).collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for (index, id) in ids.iter().enumerate() {
        let summary = if index == 0 {
            let meta = driver.select(Some(id.as_str()))?;
            for frame in 0..meta.duration_in_frames {
                driver.step(frame)?;
            }
            let clips = driver.audio_clips();
            let duration_s = f64::from(meta.duration_in_frames) / meta.fps;
            has_audible_audio(&clips, duration_s).then_some(AudioTrackSummary {
                composition_id: meta.id,
                fps: meta.fps,
                duration_in_frames: meta.duration_in_frames,
                duration_s,
                clips,
            })
        } else {
            detect_audio(bundle, Some(id.as_str()), None)?
        };
        if let Some(track) = summary {
            out.push(track);
        }
    }
    Ok(out)
}

pub fn frame_to_seconds(frame: f64, fps: f64) -> f64 {
    if !frame.is_finite() || !fps.is_finite() || fps <= 0.0 {
        return 0.0;
    }
    (frame / fps).max(0.0)
}

pub fn seek_offset_seconds(frame: f64, fps: f64, duration_s: f64) -> f64 {
    let limit = if duration_s.is_finite() && duration_s > 0.0 { duration_s } else { 0.0 };
    frame_to_seconds(frame, fps).clamp(0.0, limit)
}

pub fn seek_sample_offset(offset_s: f64, sample_rate: u32) -> usize {
    if !offset_s.is_finite() || offset_s <= 0.0 || sample_rate == 0 {
        return 0;
    }
    (offset_s * f64::from(sample_rate)).round() as usize
}

pub fn remaining_duration_s(offset_s: f64, duration_s: f64) -> f64 {
    if !duration_s.is_finite() || duration_s <= 0.0 {
        return 0.0;
    }
    let offset = if offset_s.is_finite() && offset_s > 0.0 { offset_s } else { 0.0 };
    (duration_s - offset).max(0.0)
}

pub fn parse_wav_pcm16(bytes: &[u8]) -> Result<WavPcm, Error> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(Error::invalid("audio file is not a RIFF WAVE stream"));
    }
    let mut format: Option<(u16, u32, u16)> = None;
    let mut data: Option<&[u8]> = None;
    let mut at = 12usize;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32::from_le_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]]) as usize;
        let payload_start = at + 8;
        let Some(payload_end) = payload_start.checked_add(size) else {
            return Err(Error::invalid("WAV chunk size overflows file bounds"));
        };
        if payload_end > bytes.len() {
            return Err(Error::invalid("WAV chunk is truncated"));
        }
        let chunk = &bytes[payload_start..payload_end];
        if id == b"fmt " {
            if chunk.len() < 16 {
                return Err(Error::invalid("WAV fmt chunk is too short"));
            }
            let tag = u16::from_le_bytes([chunk[0], chunk[1]]);
            let is_pcm = tag == 1 || (tag == 0xFFFE && chunk.len() >= 40 && chunk[24..28] == [0x01, 0x00, 0x00, 0x00]);
            if !is_pcm {
                return Err(Error::invalid(format!("unsupported WAV format tag {tag}; expected 16-bit PCM")));
            }
            let channels = u16::from_le_bytes([chunk[2], chunk[3]]);
            if !matches!(channels, 1 | 2) {
                return Err(Error::invalid(format!("unsupported WAV channel count {channels}")));
            }
            let sample_rate = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
            let bits = u16::from_le_bytes([chunk[14], chunk[15]]);
            if sample_rate == 0 || bits != 16 {
                return Err(Error::invalid(format!("unsupported WAV stream ({sample_rate} Hz, {bits}-bit)")));
            }
            format = Some((channels, sample_rate, bits));
        } else if id == b"data" {
            data = Some(chunk);
        }
        at = payload_end + (size & 1);
    }
    let Some((channels, sample_rate, _)) = format else {
        return Err(Error::invalid("WAV stream is missing a fmt chunk"));
    };
    let Some(data) = data else {
        return Err(Error::invalid("WAV stream is missing a data chunk"));
    };
    let samples: Vec<i16> = data.as_chunks::<2>().0.iter().map(|pair| i16::from_le_bytes(*pair)).collect();
    Ok(WavPcm { sample_rate, channels, samples })
}

pub fn encode_wav_pcm16(sample_rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
    let data_bytes = samples.len().saturating_mul(2);
    let riff_size = (WAV_HEADER_LEN - 8).saturating_add(data_bytes) as u32;
    let byte_rate = sample_rate.saturating_mul(u32::from(channels)).saturating_mul(2);
    let block_align = channels.saturating_mul(2);
    let mut out = Vec::with_capacity(WAV_HEADER_LEN + data_bytes);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_bytes as u32).to_le_bytes());
    for &sample in samples {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

pub fn slice_wav_pcm(bytes: &[u8], start_s: f64) -> Result<Option<Vec<u8>>, Error> {
    let pcm = parse_wav_pcm16(bytes)?;
    let channels = usize::from(pcm.channels);
    if channels == 0 {
        return Ok(None);
    }
    let total_frames = pcm.samples.len() / channels;
    let start_frame = seek_sample_offset(start_s, pcm.sample_rate);
    if start_frame >= total_frames {
        return Ok(None);
    }
    Ok(Some(encode_wav_pcm16(pcm.sample_rate, pcm.channels, &pcm.samples[start_frame * channels..])))
}

fn pan_gains(pan: f64) -> [f64; 2] {
    if pan == 0.0 {
        return [1.0, 1.0];
    }
    let angle = (pan.clamp(-1.0, 1.0) + 1.0) * std::f64::consts::FRAC_PI_4;
    [std::f64::consts::SQRT_2 * angle.cos(), std::f64::consts::SQRT_2 * angle.sin()]
}

fn envelope_gain_at(points: &[(f64, f64)], seconds: f64) -> f64 {
    if points.is_empty() {
        return 1.0;
    }
    match points.iter().position(|&(point, _)| point > seconds) {
        None => points.last().map_or(1.0, |&(_, gain)| gain),
        Some(0) => points[0].1,
        Some(next) => {
            let ((from, from_gain), (to, to_gain)) = (points[next - 1], points[next]);
            if (to - from).abs() < 1e-9 {
                to_gain
            } else {
                from_gain + (to_gain - from_gain) * (seconds - from) / (to - from)
            }
        }
    }
}

fn sample_wav_stereo(pcm: &WavPcm, source_frame: f64) -> [f32; 2] {
    let ch = usize::from(pcm.channels);
    let total = pcm.samples.len() / ch;
    if total == 0 || !source_frame.is_finite() || source_frame < 0.0 {
        return [0.0, 0.0];
    }
    let idx = source_frame.floor() as usize;
    if idx >= total {
        return [0.0, 0.0];
    }
    let frac = (source_frame - idx as f64) as f32;
    let next = (idx + 1).min(total - 1);
    let read_pair = |frame_idx: usize| -> [f32; 2] {
        let base = frame_idx * ch;
        let l = f32::from(pcm.samples[base]) / 32768.0;
        let r = if ch == 2 { f32::from(pcm.samples[base + 1]) / 32768.0 } else { l };
        [l, r]
    };
    let a = read_pair(idx);
    let b = read_pair(next);
    [a[0] + (b[0] - a[0]) * frac, a[1] + (b[1] - a[1]) * frac]
}

pub fn mix_wav_clips_to_file(
    clips: &[AudioClip],
    assets: &AssetResolver,
    duration_s: f64,
    output: &Path,
) -> Result<bool, Error> {
    if !has_audible_audio(clips, duration_s) {
        return Ok(false);
    }
    let total_frames = seek_sample_offset(duration_s, MIX_RATE);
    if total_frames == 0 {
        return Ok(false);
    }
    let mut mixed = vec![0.0_f32; total_frames * usize::from(MIX_CHANNELS)];
    let mut decoded_cache: BTreeMap<PathBuf, WavPcm> = BTreeMap::new();
    let mut any_clip_mixed = false;
    for clip in clips {
        if !is_clip_audible(clip, duration_s) {
            continue;
        }
        let what = if clip.from_video { "video" } else { "audio" };
        let path = render::resolve_media(&clip.src, assets, what)?;
        let pcm = if let Some(cached) = decoded_cache.get(&path) {
            cached
        } else {
            let mut bytes = Vec::new();
            File::open(&path)
                .map_err(|e| Error::io(format!("reading {}", path.display()), e))?
                .read_to_end(&mut bytes)
                .map_err(|e| Error::io(format!("reading {}", path.display()), e))?;
            let parsed = parse_wav_pcm16(&bytes)?;
            decoded_cache.insert(path.clone(), parsed);
            decoded_cache.get(&path).expect("inserted WAV")
        };
        let src_frames_total = pcm.samples.len() / usize::from(pcm.channels);
        if src_frames_total == 0 {
            continue;
        }
        let source_start_s = clip.trim_start_s.max(0.0);
        let source_end_s = clip.trim_end_s.unwrap_or(src_frames_total as f64 / f64::from(pcm.sample_rate));
        if source_end_s <= source_start_s {
            continue;
        }
        let source_span_s = source_end_s - source_start_s;
        let timeline_start_s = clip.start_s.max(0.0);
        let cut_s = (-clip.start_s).max(0.0);
        let clip_end_s = clip.end_s.map_or(duration_s, |end| end.min(duration_s));
        let start_frame = seek_sample_offset(timeline_start_s, MIX_RATE).min(total_frames);
        let end_frame = seek_sample_offset(clip_end_s, MIX_RATE).min(total_frames);
        if end_frame <= start_frame {
            continue;
        }
        let gains = pan_gains(clip.pan);
        let base_vol = clip.volume.clamp(0.0, 4.0);
        let src_rate = f64::from(pcm.sample_rate);
        let step_rate = clip.playback_rate.max(0.01);
        for timeline_frame in start_frame..end_frame {
            let elapsed_s = (timeline_frame - start_frame) as f64 / f64::from(MIX_RATE) + cut_s;
            let src_rel_s = elapsed_s * step_rate;
            let src_s = if clip.looped {
                source_start_s + (src_rel_s % source_span_s)
            } else if src_rel_s >= source_span_s {
                break;
            } else {
                source_start_s + src_rel_s
            };
            let src_pos = src_s * src_rate;
            if src_pos >= src_frames_total as f64 {
                if clip.looped {
                    continue;
                }
                break;
            }
            let env = envelope_gain_at(&clip.envelope, elapsed_s);
            let gain_l = (base_vol * env * gains[0]) as f32;
            let gain_r = (base_vol * env * gains[1]) as f32;
            let [s_l, s_r] = sample_wav_stereo(pcm, src_pos);
            let at = timeline_frame * 2;
            mixed[at] += s_l * gain_l;
            mixed[at + 1] += s_r * gain_r;
            any_clip_mixed = true;
        }
    }
    if !any_clip_mixed {
        return Ok(false);
    }
    let pcm_out: Vec<i16> = mixed.into_iter().map(|s| (s.clamp(-1.0, 1.0) * 32767.0).round() as i16).collect();
    let wav = encode_wav_pcm16(MIX_RATE, MIX_CHANNELS, &pcm_out);
    write_bytes(output, &wav)?;
    Ok(true)
}

pub fn mix_preview_audio(
    bundle: &Bundle,
    summary: &AudioTrackSummary,
    props: Option<&Value>,
    cancel: &Cancel,
    output_wav: &Path,
) -> Result<bool, Error> {
    if !has_audible_audio(&summary.clips, summary.duration_s) {
        return Ok(false);
    }
    if nsh_media::ffmpeg_installed() {
        return render::audio_track(bundle, props, Some(&summary.composition_id), false, cancel, output_wav);
    }
    let assets = AssetResolver::new(bundle.asset_root(), bundle.extensions.ui_sets())?;
    mix_wav_clips_to_file(&summary.clips, &assets, summary.duration_s, output_wav)
}

fn prepare_entry_audio(state: &Path, entry: &Path, stem: &str) -> Result<Option<String>, Error> {
    let audio_module_name = format!("{PREVIEW_AUDIO_PREFIX}{stem}");
    let audio_module_path = state.join(format!("{audio_module_name}.ts"));
    let remove_stale = || {
        let _ = std::fs::remove_file(&audio_module_path);
    };
    let Ok(bundle) = bundle::compile(entry) else {
        remove_stale();
        return Ok(None);
    };
    let Ok(tracks) = detect_all_audio(&bundle) else {
        remove_stale();
        return Ok(None);
    };
    if tracks.is_empty() {
        remove_stale();
        return Ok(None);
    }
    let audio_dir = state.join(AUDIO_DIR);
    let cancel = Cancel::new();
    let mut entries: Vec<(String, String)> = Vec::new();
    for (index, track) in tracks.iter().enumerate() {
        let file_name = format!("preview-{stem}-{index}.wav");
        let wav_path = audio_dir.join(&file_name);
        let temp_path = audio_dir.join(format!("preview-{stem}-{index}.tmp-{}.wav", std::process::id()));
        if let Some(parent) = wav_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| Error::io(format!("creating {}", parent.display()), e))?;
        }
        let ok = mix_preview_audio(&bundle, track, None, &cancel, &temp_path).unwrap_or(false);
        if ok && temp_path.is_file() {
            let bytes =
                std::fs::read(&temp_path).map_err(|e| Error::io(format!("reading {}", temp_path.display()), e))?;
            let _ = std::fs::remove_file(&temp_path);
            write_bytes(&wav_path, &bytes)?;
            entries.push((track.composition_id.clone(), format!("./{AUDIO_DIR}/{file_name}")));
        } else {
            let _ = std::fs::remove_file(&temp_path);
        }
    }
    if entries.is_empty() {
        remove_stale();
        return Ok(None);
    }
    let mut script = String::new();
    for (index, (_, rel)) in entries.iter().enumerate() {
        script.push_str(&format!("import audio{index} from {};\n", json_str(rel)));
    }
    script.push_str(
        "const previewGlobal = globalThis as { __superMotionPreviewAudio?: Record<string, string> };\n\
         previewGlobal.__superMotionPreviewAudio = {\n  ...(previewGlobal.__superMotionPreviewAudio ?? {}),\n",
    );
    for (index, (id, _)) in entries.iter().enumerate() {
        script.push_str(&format!("  {}: audio{index},\n", json_str(id)));
    }
    script.push_str("};\n");
    write_text(&audio_module_path, &script)?;
    Ok(Some(audio_module_name))
}

fn write_bytes(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    if std::fs::read(path).is_ok_and(|current| current == bytes) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| Error::io(format!("creating {}", parent.display()), e))?;
    }
    std::fs::write(path, bytes).map_err(|e| Error::io(format!("writing {}", path.display()), e))
}

pub fn detect_audio_backend(
    target_macos: bool,
    search_path: Option<&OsStr>,
    ffplay_variable: Option<&OsStr>,
) -> Option<(AudioBackend, PathBuf)> {
    if target_macos {
        let system_afplay = Path::new("/usr/bin/afplay");
        if system_afplay.is_file() {
            return Some((AudioBackend::Afplay, system_afplay.to_path_buf()));
        }
        if let Some(found) = find_on_path("afplay", search_path) {
            return Some((AudioBackend::Afplay, found));
        }
    }
    if let Some(value) = ffplay_variable.filter(|value| !value.is_empty()) {
        let path = PathBuf::from(value);
        if path.is_file() {
            return Some((AudioBackend::Ffplay, path));
        }
    }
    let names: &[&str] = if cfg!(windows) { &["ffplay.exe", "ffplay"] } else { &["ffplay"] };
    for name in names {
        if let Some(found) = find_on_path(name, search_path) {
            return Some((AudioBackend::Ffplay, found));
        }
    }
    None
}

fn find_on_path(name: &str, search_path: Option<&OsStr>) -> Option<PathBuf> {
    let search = search_path?;
    for dir in std::env::split_paths(search) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn atempo_filter(rate: f64) -> String {
    let clamped = rate.clamp(0.25, 4.0);
    if clamped < MIN_RATE {
        let second = (clamped / MIN_RATE).clamp(MIN_RATE, MAX_RATE);
        format!("atempo={MIN_RATE},atempo={second:.4}")
    } else if clamped > MAX_RATE {
        let second = (clamped / MAX_RATE).clamp(MIN_RATE, MAX_RATE);
        format!("atempo={MAX_RATE},atempo={second:.4}")
    } else {
        format!("atempo={clamped:.4}")
    }
}

pub fn build_play_command(
    backend: AudioBackend,
    program: &Path,
    wav_path: &Path,
    seek_s: f64,
    volume: f32,
    rate: f64,
    slice_dir: Option<&Path>,
    slice_id: u64,
) -> Result<Option<AudioCommandSpec>, Error> {
    let seek = if seek_s.is_finite() && seek_s > 0.0 { seek_s } else { 0.0 };
    let vol = if volume.is_finite() { volume.clamp(0.0, 1.0) } else { 1.0 };
    let rate_val = if rate.is_finite() && rate > 0.0 { rate } else { 1.0 };
    match backend {
        AudioBackend::Afplay => {
            // why: afplay has no seek offset flag, so seeking slices PCM frames from offset into a temp WAV.
            let (target_path, temp_wav) = if seek > MIN_SEEK_SLICE_S {
                let bytes = std::fs::read(wav_path)
                    .map_err(|e| Error::io(format!("reading {} for seek", wav_path.display()), e))?;
                let Some(sliced) = slice_wav_pcm(&bytes, seek)? else {
                    return Ok(None);
                };
                let dir = slice_dir.unwrap_or_else(|| wav_path.parent().unwrap_or(Path::new(".")));
                let slice_path = dir.join(format!("seek-{}-{slice_id}.wav", std::process::id()));
                std::fs::write(&slice_path, sliced)
                    .map_err(|e| Error::io(format!("writing seek slice {}", slice_path.display()), e))?;
                (slice_path.clone(), Some(slice_path))
            } else {
                (wav_path.to_path_buf(), None)
            };
            let mut args = Vec::new();
            if (vol - 1.0).abs() > 1e-3 {
                args.push("-v".to_owned());
                args.push(format!("{vol:.3}"));
            }
            if (rate_val - 1.0).abs() > 1e-3 {
                let clamped_rate = rate_val.clamp(MIN_RATE, MAX_RATE);
                args.push("-r".to_owned());
                args.push(format!("{clamped_rate:.3}"));
                args.push("-q".to_owned());
                args.push("1".to_owned());
            }
            args.push(target_path.to_string_lossy().into_owned());
            Ok(Some(AudioCommandSpec { backend, program: program.to_path_buf(), args, temp_wav }))
        }
        AudioBackend::Ffplay => {
            let mut args =
                vec!["-nodisp".to_owned(), "-autoexit".to_owned(), "-loglevel".to_owned(), "error".to_owned()];
            if seek > 0.001 {
                args.push("-ss".to_owned());
                args.push(format!("{seek:.3}"));
            }
            if (vol - 1.0).abs() > 1e-3 {
                args.push("-volume".to_owned());
                args.push(((vol * 100.0).round() as u32).clamp(0, 100).to_string());
            }
            if (rate_val - 1.0).abs() > 1e-3 {
                args.push("-af".to_owned());
                args.push(atempo_filter(rate_val));
            }
            args.push(wav_path.to_string_lossy().into_owned());
            Ok(Some(AudioCommandSpec { backend, program: program.to_path_buf(), args, temp_wav: None }))
        }
    }
}

pub struct PreviewAudioPlayer {
    wav_path: Option<PathBuf>,
    temp_dir: Option<tempfile::TempDir>,
    active_slice: Option<PathBuf>,
    backend: Option<(AudioBackend, PathBuf)>,
    child: Option<Child>,
    options: PreviewAudioOptions,
    position_s: f64,
    started_at: Option<Instant>,
    playing_requested: bool,
    status: AudioPlaybackStatus,
    slice_seq: u64,
}

impl PreviewAudioPlayer {
    pub fn silent(options: PreviewAudioOptions) -> Self {
        Self::with_backend(None, None, options)
    }

    pub fn from_wav(wav_path: PathBuf, options: PreviewAudioOptions) -> Self {
        let backend = detect_audio_backend(
            cfg!(target_os = "macos"),
            std::env::var_os("PATH").as_deref(),
            std::env::var_os("FFPLAY").as_deref(),
        );
        Self::with_backend(Some(wav_path), backend, options)
    }

    pub fn with_backend(
        wav_path: Option<PathBuf>,
        backend: Option<(AudioBackend, PathBuf)>,
        mut options: PreviewAudioOptions,
    ) -> Self {
        options.volume = if options.volume.is_finite() { options.volume.clamp(0.0, 1.0) } else { 1.0 };
        options.rate = if options.rate.is_finite() && options.rate > 0.0 { options.rate } else { 1.0 };
        options.duration_s =
            if options.duration_s.is_finite() && options.duration_s > 0.0 { options.duration_s } else { 0.0 };
        let status = Self::idle_status(wav_path.is_some(), backend.is_some(), &options, false);
        Self {
            wav_path,
            temp_dir: None,
            active_slice: None,
            backend,
            child: None,
            options,
            position_s: 0.0,
            started_at: None,
            playing_requested: false,
            status,
            slice_seq: 0,
        }
    }

    pub fn from_bundle(
        bundle: &Bundle,
        composition: Option<&str>,
        props: Option<&Value>,
        mut options: PreviewAudioOptions,
    ) -> Result<Self, Error> {
        let Some(summary) = detect_audio(bundle, composition, props)? else {
            return Ok(Self::silent(options));
        };
        let temp_dir = tempfile::Builder::new()
            .prefix("supermotion-preview-audio-")
            .tempdir()
            .map_err(|e| Error::io("creating preview audio directory", e))?;
        let wav_path = temp_dir.path().join("mix.wav");
        let cancel = Cancel::new();
        if !mix_preview_audio(bundle, &summary, props, &cancel, &wav_path)? {
            return Ok(Self::silent(options));
        }
        if options.duration_s <= 0.0 {
            options.duration_s = summary.duration_s;
        }
        let mut player = Self::from_wav(wav_path, options);
        player.temp_dir = Some(temp_dir);
        Ok(player)
    }

    fn idle_status(
        has_wav: bool,
        has_backend: bool,
        options: &PreviewAudioOptions,
        paused: bool,
    ) -> AudioPlaybackStatus {
        if !has_wav {
            AudioPlaybackStatus::Silent
        } else if options.muted || options.volume <= 0.0 {
            AudioPlaybackStatus::Muted
        } else if !has_backend {
            AudioPlaybackStatus::Unavailable
        } else if paused {
            AudioPlaybackStatus::Paused
        } else {
            AudioPlaybackStatus::Stopped
        }
    }

    fn clamp_pos(&self, seconds: f64) -> f64 {
        let s = if seconds.is_finite() && seconds > 0.0 { seconds } else { 0.0 };
        if self.options.duration_s > 0.0 { s.min(self.options.duration_s) } else { s }
    }

    pub fn status(&self) -> AudioPlaybackStatus {
        self.status
    }

    pub fn is_muted(&self) -> bool {
        self.options.muted
    }

    pub fn volume(&self) -> f32 {
        self.options.volume
    }

    pub fn rate(&self) -> f64 {
        self.options.rate
    }

    pub fn looped(&self) -> bool {
        self.options.looped
    }

    pub fn wav_path(&self) -> Option<&Path> {
        self.wav_path.as_deref()
    }

    pub fn has_backend(&self) -> bool {
        self.backend.is_some()
    }

    pub fn backend(&self) -> Option<AudioBackend> {
        self.backend.as_ref().map(|(kind, _)| *kind)
    }

    pub fn position_s(&self) -> f64 {
        let base = match self.started_at {
            Some(started) if self.child.is_some() => {
                self.position_s + started.elapsed().as_secs_f64() * self.options.rate
            }
            _ => self.position_s,
        };
        self.clamp_pos(base)
    }

    pub fn has_active_child(&mut self) -> bool {
        self.child.as_mut().is_some_and(|child| matches!(child.try_wait(), Ok(None)))
    }

    #[cfg(all(test, unix))]
    fn child_pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    fn stop_child(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.started_at = None;
        if let Some(slice) = self.active_slice.take() {
            let _ = std::fs::remove_file(slice);
        }
    }

    pub fn play(&mut self, at_s: Option<f64>) -> Result<(), Error> {
        self.stop_child();
        if let Some(at) = at_s {
            self.position_s = self.clamp_pos(at);
        }
        self.playing_requested = true;
        let Some(wav_path) = self.wav_path.clone() else {
            self.status = AudioPlaybackStatus::Silent;
            return Ok(());
        };
        if self.options.duration_s > 0.0 && self.position_s >= self.options.duration_s {
            if self.options.looped {
                self.position_s = 0.0;
            } else {
                self.playing_requested = false;
                self.status = AudioPlaybackStatus::Ended;
                return Ok(());
            }
        }
        if self.options.muted || self.options.volume <= 0.0 {
            self.status = AudioPlaybackStatus::Muted;
            return Ok(());
        }
        let Some((backend, program)) = self.backend.clone() else {
            self.status = AudioPlaybackStatus::Unavailable;
            return Ok(());
        };
        if self.temp_dir.is_none() {
            self.temp_dir = Some(
                tempfile::Builder::new()
                    .prefix("supermotion-preview-seek-")
                    .tempdir()
                    .map_err(|e| Error::io("creating seek scratch directory", e))?,
            );
        }
        self.slice_seq += 1;
        let slice_dir = self.temp_dir.as_ref().map(tempfile::TempDir::path);
        let Some(spec) = build_play_command(
            backend,
            &program,
            &wav_path,
            self.position_s,
            self.options.volume,
            self.options.rate,
            slice_dir,
            self.slice_seq,
        )?
        else {
            self.playing_requested = false;
            self.status = AudioPlaybackStatus::Ended;
            return Ok(());
        };
        let spawned = Command::new(&spec.program)
            .args(&spec.args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match spawned {
            Ok(child) => {
                self.child = Some(child);
                self.active_slice = spec.temp_wav;
                self.started_at = Some(Instant::now());
                self.status = AudioPlaybackStatus::Playing;
                Ok(())
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if let Some(slice) = spec.temp_wav {
                    let _ = std::fs::remove_file(slice);
                }
                self.backend = None;
                self.status = AudioPlaybackStatus::Unavailable;
                Ok(())
            }
            Err(error) => {
                if let Some(slice) = spec.temp_wav {
                    let _ = std::fs::remove_file(slice);
                }
                Err(Error::io(format!("starting {}", spec.program.display()), error))
            }
        }
    }

    pub fn pause(&mut self) {
        self.position_s = self.position_s();
        self.playing_requested = false;
        self.stop_child();
        self.status = Self::idle_status(self.wav_path.is_some(), self.backend.is_some(), &self.options, true);
    }

    pub fn seek(&mut self, to_s: f64) -> Result<(), Error> {
        self.position_s = self.clamp_pos(to_s);
        let resume = self.playing_requested;
        self.stop_child();
        if resume {
            self.play(Some(self.position_s))
        } else {
            self.status = Self::idle_status(self.wav_path.is_some(), self.backend.is_some(), &self.options, true);
            Ok(())
        }
    }

    pub fn seek_frame(&mut self, frame: f64, fps: f64) -> Result<(), Error> {
        let offset = seek_offset_seconds(frame, fps, self.options.duration_s);
        self.seek(offset)
    }

    pub fn stop(&mut self) {
        self.playing_requested = false;
        self.position_s = 0.0;
        self.stop_child();
        self.status = Self::idle_status(self.wav_path.is_some(), self.backend.is_some(), &self.options, false);
    }

    pub fn set_muted(&mut self, muted: bool) -> Result<(), Error> {
        if self.options.muted == muted {
            return Ok(());
        }
        self.position_s = self.position_s();
        self.options.muted = muted;
        if muted {
            self.stop_child();
            self.status = Self::idle_status(self.wav_path.is_some(), self.backend.is_some(), &self.options, false);
            return Ok(());
        }
        if self.playing_requested {
            self.play(Some(self.position_s))
        } else {
            self.status = Self::idle_status(self.wav_path.is_some(), self.backend.is_some(), &self.options, true);
            Ok(())
        }
    }

    pub fn toggle_muted(&mut self) -> Result<bool, Error> {
        let next = !self.options.muted;
        self.set_muted(next)?;
        Ok(next)
    }

    pub fn set_volume(&mut self, volume: f32) -> Result<(), Error> {
        let clamped = if volume.is_finite() { volume.clamp(0.0, 1.0) } else { 0.0 };
        self.position_s = self.position_s();
        self.options.volume = clamped;
        if self.playing_requested {
            self.play(Some(self.position_s))
        } else {
            self.status = Self::idle_status(self.wav_path.is_some(), self.backend.is_some(), &self.options, true);
            Ok(())
        }
    }

    pub fn set_rate(&mut self, rate: f64) -> Result<(), Error> {
        if !rate.is_finite() || rate <= 0.0 {
            return Err(Error::invalid(format!("audio playback rate must be positive and finite, got {rate}")));
        }
        self.position_s = self.position_s();
        self.options.rate = rate;
        if self.playing_requested && !self.options.muted { self.play(Some(self.position_s)) } else { Ok(()) }
    }

    pub fn set_looped(&mut self, looped: bool) {
        self.options.looped = looped;
    }

    pub fn poll(&mut self) -> Result<AudioPlaybackStatus, Error> {
        let Some(child) = &mut self.child else {
            return Ok(self.status);
        };
        if let Some(_exit) = child.try_wait().map_err(|e| Error::io("polling audio playback", e))? {
            self.stop_child();
            if self.options.looped && self.playing_requested && !self.options.muted && self.options.volume > 0.0 {
                self.position_s = 0.0;
                self.play(Some(0.0))?;
            } else {
                self.playing_requested = false;
                if self.options.duration_s > 0.0 {
                    self.position_s = self.options.duration_s;
                }
                self.status = AudioPlaybackStatus::Ended;
            }
        }
        Ok(self.status)
    }
}

impl Drop for PreviewAudioPlayer {
    fn drop(&mut self) {
        self.stop_child();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aliases(text: &str) -> Value {
        let config: Value = serde_json::from_str(text).expect("JSON");
        config["resolve"]["alias"].clone()
    }

    #[test]
    fn the_window_keeps_the_composition_aspect_ratio_within_1280_by_800() {
        let room = (1280 - STUDIO_WIDTH_CHROME, 800 - STUDIO_HEIGHT_CHROME);
        assert_eq!(window_size(1920, 1080), (679 + STUDIO_WIDTH_CHROME, 800));
        assert_eq!((f64::from(room.1) * 1920.0 / 1080.0).round() as u32, 679, "a 16:9 frame fills the stage's height");
        assert_eq!(window_size(0, 0), window_size(16, 9));
        for (width, height) in [(1920, 1080), (1080, 1920), (3840, 2160), (100, 4000)] {
            let (w, h) = window_size(width, height);
            assert!(w <= 1280 && h <= 800, "{width}x{height} gives {w}x{h}");
            assert!(w >= MIN_WIDTH, "{width}x{height} gives {w}x{h}");
        }
    }

    #[test]
    fn the_window_reserves_the_studio_chrome_around_the_stage() {
        let room = (1280 - STUDIO_WIDTH_CHROME, 800 - STUDIO_HEIGHT_CHROME);
        let (_, wide_h) = window_size(3840, 1080);
        assert_eq!(
            wide_h - STUDIO_HEIGHT_CHROME,
            (f64::from(room.0) * 1080.0 / 3840.0).round() as u32,
            "an ultrawide frame fills the stage's width"
        );
        let (tall_w, tall_h) = window_size(1080, 1920);
        assert_eq!(tall_h, 800, "a tall frame is limited by the stage's height");
        assert_eq!(tall_w, MIN_WIDTH, "a tall frame gets the minimum window width");
        assert_eq!(window_size(320, 180), window_size(1920, 1080), "a small frame is scaled up to the room");
    }

    #[test]
    fn prepare_writes_the_studio_module_next_to_the_preview_module() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = bundle::canonical(dir.path()).unwrap_or_else(|_| dir.path().to_path_buf());
        let entry = root.join("video.tsx");
        std::fs::write(
            &entry,
            "import { mount } from \"nsh\";\n\
             import { AbsoluteFill, Composition, Text } from \"supermotion\";\n\
             function Scene() { return <AbsoluteFill><Text>hi</Text></AbsoluteFill>; }\n\
             mount(() => <Composition id=\"main\" width={320} height={180} fps={30} durationInFrames={15} component={Scene} />);\n",
        )
        .unwrap();
        let prepared = prepare(&entry).expect("prepares");
        let modules = root.join(STATE_DIR).join(MODULE_DIR);
        let studio = std::fs::read_to_string(modules.join("native-studio.tsx")).expect("the studio module is written");
        assert!(studio.contains("export function NativeStudio"), "{studio}");
        for name in [
            "native-studio-state.ts",
            "native-studio-store.ts",
            "native-studio-ui.tsx",
            "native-studio-stage.tsx",
            "native-studio-shortcuts.tsx",
            "native-studio-timeline.tsx",
            "native-studio-inspector.tsx",
        ] {
            assert!(
                std::fs::read_to_string(modules.join(name)).is_ok_and(|text| !text.is_empty()),
                "{name} is written into the modules"
            );
        }
        let preview = std::fs::read_to_string(modules.join("preview.ts")).expect("the preview module is written");
        assert!(preview.contains("\"./native-studio\""), "the window shows the studio: {preview}");
        assert!(prepared.entry.is_file());
        let wrapper = std::fs::read_to_string(&prepared.entry).expect("the wrapper");
        let mut lines = wrapper.lines();
        let first = lines.next().expect("the wrapper's first line");
        let Some(paths) = first
            .strip_prefix("(globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = ")
            .and_then(|rest| rest.strip_suffix(';'))
        else {
            panic!("the wrapper does not tell the studio where it runs: {wrapper}");
        };
        let paths: Value = serde_json::from_str(paths).expect("the studio's paths are JSON");
        assert_eq!(paths["entry"], json!(entry.to_string_lossy()));
        let sidecar = entry.with_file_name("video.studio.json");
        assert_eq!(paths["sidecar"], json!(sidecar.to_string_lossy()));
        let fonts = root.join(STATE_DIR).join(FONTS_DIR);
        assert_eq!(paths["fontsDir"], json!(fonts.to_string_lossy()), "the wrapper names the fonts directory");
        let written: Vec<String> = std::fs::read_dir(&fonts)
            .expect("the fonts directory")
            .map(|entry| entry.expect("a font").file_name().to_string_lossy().into_owned())
            .collect();
        let bundled: Vec<String> = nsh_render::bundled_font_files().map(|(name, _)| name.to_owned()).collect();
        assert_eq!(written.len(), bundled.len(), "every bundled font is written: {written:?}");
        let before: Vec<_> = nsh_render::bundled_font_files()
            .map(|(name, bytes)| {
                let path = fonts.join(name);
                assert_eq!(std::fs::read(&path).expect("the font file"), bytes, "{name} is the renderer's font");
                std::fs::metadata(&path).expect("the font file").modified().expect("a modification time")
            })
            .collect();
        prepare(&entry).expect("prepares again");
        let after: Vec<_> = nsh_render::bundled_font_files()
            .map(|(name, _)| {
                std::fs::metadata(fonts.join(name)).expect("the font file").modified().expect("a modification time")
            })
            .collect();
        assert_eq!(before, after, "an unchanged font is not rewritten");
        assert_eq!(lines.next(), Some("import \"./supermotion/preview\";"), "{wrapper}");
    }

    #[test]
    fn nsh_comes_from_the_variable_first_then_the_search_path() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let tool = dir.path().join("nsh");
        std::fs::write(&tool, "").expect("writes");
        assert_eq!(nsh_binary(Some(tool.as_os_str()), None, None).expect("found"), tool);
        assert_eq!(nsh_binary(None, Some(dir.path().as_os_str()), None).expect("found"), tool);
        let missing = dir.path().join("elsewhere");
        assert!(nsh_binary(Some(missing.as_os_str()), Some(dir.path().as_os_str()), None).is_err());
    }

    #[test]
    fn a_missing_nsh_names_the_install_command_and_the_video_alternative() {
        let empty = tempfile::tempdir().expect("a temp dir");
        let message = nsh_binary(None, Some(empty.path().as_os_str()), Some(empty.path().as_os_str()))
            .expect_err("not found")
            .to_string();
        assert!(message.contains("not on PATH"), "{message}");
        assert!(message.contains(INSTALL), "{message}");
        assert!(message.contains("supermotion preview --video"), "{message}");
    }

    #[cfg(unix)]
    fn fake_nsh(dir: &Path, version: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(dir).expect("the bin dir");
        let file = dir.join("nsh");
        std::fs::write(&file, format!("#!/bin/sh\necho \"nsh {version}\"\n")).expect("writes");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).expect("executable");
        file
    }

    #[cfg(unix)]
    fn search_path(dirs: &[impl AsRef<std::ffi::OsStr>]) -> std::ffi::OsString {
        std::env::join_paths(dirs).expect("a search path")
    }

    #[test]
    fn the_child_path_puts_the_binary_directory_first_unless_it_is_already_there() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let binary_dir = dir.path().join("bin");
        std::fs::create_dir_all(&binary_dir).expect("the bin dir");
        let plain = std::env::join_paths([Path::new("/a"), Path::new("/b")]).expect("a search path");
        let parts: Vec<PathBuf> = std::env::split_paths(&child_path(Some(&plain), Some(&binary_dir))).collect();
        assert_eq!(parts[..2], [binary_dir.clone(), PathBuf::from("/a")], "{}", parts[0].display());
        let already = std::env::join_paths([Path::new("/a"), &binary_dir]).expect("a search path");
        assert_eq!(child_path(Some(&already), Some(&binary_dir)), already, "an existing entry is not duplicated");
        assert_eq!(child_path(Some(&plain), None), plain);
        assert_eq!(
            child_path(Some(&plain), Some(&dir.path().join("missing"))),
            plain,
            "a directory without the binary changes nothing"
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_modern_nsh_wins_over_an_older_one_earlier_on_the_path() {
        let root = tempfile::tempdir().expect("a temp dir");
        let (old, new, home) = (root.path().join("old"), root.path().join("new"), root.path().join("home"));
        let older = fake_nsh(&old, "0.4.0 (e626a8d)");
        let modern = fake_nsh(&new, "0.9.0 (24aaed6)");
        std::fs::create_dir_all(&home).expect("a home without nsh");
        let found =
            nsh_binary(None, Some(search_path(&[&old, &new]).as_os_str()), Some(home.as_os_str())).expect("found");
        assert_eq!(found, modern, "the older one is {older:?}");
        std::fs::remove_file(&modern).expect("removes");
        assert_eq!(nsh_binary(None, Some(search_path(&[&old, &new]).as_os_str()), None).expect("found"), older);
    }

    #[cfg(unix)]
    #[test]
    fn the_home_nsh_is_preferred_before_the_search_path() {
        let root = tempfile::tempdir().expect("a temp dir");
        let (path, home) = (root.path().join("path"), root.path().join("home"));
        fake_nsh(&path, "0.4.0 (e626a8d)");
        let installed = fake_nsh(&home.join(".local/bin"), "0.9.0 (24aaed6)");
        let look_up = |path: &Path| {
            nsh_binary(None, Some(search_path(&[path]).as_os_str()), Some(home.as_os_str())).expect("found")
        };
        assert_eq!(look_up(&path), installed);
        std::fs::remove_file(&installed).expect("removes the first home candidate");
        let release = fake_nsh(&home.join(".nsh/bin"), "0.9.0 (24aaed6)");
        assert_eq!(look_up(&path), release, "~/.nsh/bin is the second home candidate");
        fake_nsh(&path, "0.9.0 (24aaed6)");
        assert_eq!(look_up(&path), release, "a tie keeps the earlier candidate");
    }

    #[cfg(unix)]
    #[test]
    fn an_unrunnable_candidate_scores_zero_and_is_still_a_fallback() {
        let root = tempfile::tempdir().expect("a temp dir");
        let (broken, new, home) = (root.path().join("broken"), root.path().join("new"), root.path().join("home"));
        std::fs::create_dir_all(&broken).expect("the broken dir");
        let unrunnable = broken.join("nsh");
        std::fs::write(&unrunnable, "not a program").expect("writes");
        let modern = fake_nsh(&new, "0.9.0 (24aaed6)");
        std::fs::create_dir_all(&home).expect("a home without nsh");
        let look_up = |dirs: &[&Path]| {
            nsh_binary(None, Some(search_path(dirs).as_os_str()), Some(home.as_os_str())).expect("found")
        };
        assert_eq!(look_up(&[&broken, &new]), modern);
        assert_eq!(look_up(&[&broken]), unrunnable, "a candidate that cannot run is still the only one");
    }

    #[test]
    fn the_launch_runs_nsh_run_on_the_preview_entry_at_the_window_size() {
        let entry = Path::new("/app/.supermotion/preview-1a2b3c4d.tsx");
        let launch = launch(Path::new("/bin/nsh"), entry, None, (992, 800), None).expect("launches");
        assert_eq!(launch.program, PathBuf::from("/bin/nsh"));
        assert_eq!(launch.args, ["run", "/app/.supermotion/preview-1a2b3c4d.tsx", "--window-size", "992x800"]);
    }

    #[test]
    fn each_desktop_target_passes_its_name_and_the_window_size() {
        let entry = Path::new("/app/.supermotion/preview-1a2b3c4d.tsx");
        for (target, name) in
            [(PreviewTarget::Macos, "macos"), (PreviewTarget::Linux, "linux"), (PreviewTarget::Windows, "windows")]
        {
            let launch = launch(Path::new("/bin/nsh"), entry, Some(target), (992, 800), None).expect("launches");
            assert_eq!(
                launch.args,
                ["run", "/app/.supermotion/preview-1a2b3c4d.tsx", "--target", name, "--window-size", "992x800"],
            );
        }
    }

    #[test]
    fn the_web_target_passes_its_port_and_no_window_size() {
        let entry = Path::new("/app/.supermotion/preview-1a2b3c4d.tsx");
        let plain = launch(Path::new("/bin/nsh"), entry, Some(PreviewTarget::Web), (992, 800), None).expect("launches");
        assert_eq!(plain.args, ["run", "/app/.supermotion/preview-1a2b3c4d.tsx", "--target", "web"]);
        let ported =
            launch(Path::new("/bin/nsh"), entry, Some(PreviewTarget::Web), (992, 800), Some(18790)).expect("launches");
        assert_eq!(
            ported.args,
            ["run", "/app/.supermotion/preview-1a2b3c4d.tsx", "--target", "web", "--port", "18790"]
        );
    }

    #[test]
    fn a_port_needs_the_web_target() {
        let entry = Path::new("/app/.supermotion/preview-1a2b3c4d.tsx");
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
        let text = config_updated("{\n  \"nsh\": \">=0.9.0\"\n}\n").expect("ok").expect("changed").0;
        assert!(text.ends_with("}\n"), "{text:?}");
        assert!(text.starts_with("{\n  \"nsh\": \">=0.9.0\",\n  \"resolve\": {"), "{text}");
        assert_eq!(aliases(&text)["supermotion"], "./.supermotion/supermotion/index.tsx");
        assert_eq!(aliases(&text)["supermotion/player"], "./.supermotion/supermotion/player.tsx");
    }

    #[test]
    fn existing_keys_and_aliases_keep_their_order() {
        let text =
            config_updated("{\"zeta\": 1, \"resolve\": {\"alias\": {\"@lib\": \"./lib/x.ts\"}}, \"alpha\": true}")
                .expect("ok")
                .expect("changed")
                .0;
        let places = ["\"zeta\"", "\"resolve\"", "\"@lib\"", "\"supermotion\"", "\"alpha\""]
            .map(|key| text.find(key).unwrap_or_else(|| panic!("{key} is missing from {text}")));
        assert!(places.is_sorted(), "{text}");
    }

    #[test]
    fn an_alias_that_names_another_file_is_a_conflict_and_nothing_is_written() {
        let error = config_updated("{\"resolve\": {\"alias\": {\"supermotion\": \"./mine/index.ts\"}}}")
            .expect_err("a conflict");
        assert!(error.contains("\"supermotion\"") && error.contains("./mine/index.ts"), "{error}");
    }

    #[test]
    fn aliases_already_in_place_change_nothing() {
        let text = r#"{"resolve": {"alias": {"supermotion": "./.supermotion/supermotion/index.tsx", "supermotion/player": "./.supermotion/supermotion/player.tsx"}}, "capabilities": {"clipboard": true, "audio": true, "fs": {"read": ["."], "write": ["."]}, "process": {"execute": ["supermotion"]}}}"#;
        assert_eq!(config_updated(text), Ok(None));
    }

    #[test]
    fn invalid_json_and_a_non_object_resolve_are_reported() {
        assert!(config_updated("{ nope").expect_err("invalid").contains("not valid JSON"));
        assert!(config_updated("{\"resolve\": 3}").expect_err("not an object").contains("resolve"));
    }

    #[test]
    fn the_init_template_ships_the_preview_aliases_and_the_studio_capabilities() {
        assert_eq!(config_updated(TEMPLATE_CONFIG), Ok(None));
        let template: Value = serde_json::from_str(TEMPLATE_CONFIG).expect("JSON");
        assert_eq!(template["capabilities"], studio_capabilities());
    }

    fn studio_capabilities() -> Value {
        json!({ "clipboard": true, "audio": true, "fs": { "read": ["."], "write": ["."] }, "process": { "execute": ["supermotion"] } })
    }

    #[test]
    fn a_config_without_capabilities_gains_the_studio_grants() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("nsh.json");
        std::fs::write(&path, "{\n  \"nsh\": \">=0.9.0\"\n}\n").unwrap();
        let notice = ensure_config(&path).expect("updates the config").expect("something was added");
        let value: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).expect("JSON");
        assert_eq!(value["capabilities"], studio_capabilities());
        assert!(notice.contains("capabilities"), "{notice}");
    }

    #[test]
    fn a_config_with_capabilities_keeps_its_own_and_gains_the_missing_roots() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("nsh.json");
        std::fs::write(
            &path,
            r#"{
  "nsh": ">=0.9.0",
  "resolve": {
    "alias": {
      "supermotion": "./.supermotion/supermotion/index.tsx",
      "supermotion/player": "./.supermotion/supermotion/player.tsx"
    }
  },
  "capabilities": {
    "clipboard": true,
    "fs": {
      "read": ["./assets"]
    }
  }
}
"#,
        )
        .unwrap();
        let notice = ensure_config(&path).expect("updates the config").expect("the roots are added");
        assert!(notice.contains("capabilities"), "{notice}");
        let out = std::fs::read_to_string(&path).unwrap();
        let value: Value = serde_json::from_str(&out).expect("JSON");
        assert_eq!(value["capabilities"]["clipboard"], true);
        assert_eq!(
            value["capabilities"]["audio"], true,
            "declaring capabilities drops the undeclared ones, so audio is granted too"
        );
        assert_eq!(value["capabilities"]["fs"]["read"], json!(["./assets", "."]));
        assert_eq!(value["capabilities"]["fs"]["write"], json!(["."]));
        assert_eq!(value["capabilities"]["process"]["execute"], json!(["supermotion"]));
        assert!(
            out.ends_with(
                "  \"capabilities\": {\n    \"clipboard\": true,\n    \"fs\": {\n      \"read\": [\"./assets\", \".\"],\n      \
                 \"write\": [\".\"]\n    },\n    \"audio\": true,\n    \"process\": {\n      \"execute\": [\"supermotion\"]\n    }\n  }\n}\n"
            ),
            "{out}"
        );
    }

    #[test]
    fn capabilities_already_in_place_change_nothing() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("nsh.json");
        let text = r#"{
  "nsh": ">=0.9.0",
  "entry": "video.tsx",
  "resolve": {
    "alias": {
      "supermotion": "./.supermotion/supermotion/index.tsx",
      "supermotion/player": "./.supermotion/supermotion/player.tsx"
    }
  },
  "capabilities": {
    "clipboard": true,
    "audio": true,
    "fs": { "read": [".", "./assets"], "write": ["."] },
    "process": { "execute": ["supermotion", "git"] }
  }
}
"#;
        std::fs::write(&path, text).unwrap();
        assert_eq!(ensure_config(&path).expect("reads the config"), None);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }

    const INDEX: &str = "./.supermotion/supermotion/index.tsx";
    const PLAYER: &str = "./.supermotion/supermotion/player.tsx";

    /// The two-space layout of a file with `"nsh": ">=0.9.0"` and the aliases and capabilities added, for re-indenting in the tests.
    const TWO_SPACES: &str = TEMPLATE_CONFIG;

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
        let out = config_updated("{\n  \"nsh\": \">=0.9.0\"\n}\n").expect("ok").expect("changed").0;
        assert_eq!(out, TWO_SPACES);
    }

    #[test]
    fn four_space_and_tab_files_keep_their_indent_unit() {
        let four = config_updated("{\n    \"nsh\": \">=0.9.0\"\n}\n").expect("ok").expect("changed").0;
        assert_eq!(four, reindent("    "));
        let tabs = config_updated("{\n\t\"nsh\": \">=0.9.0\"\n}\n").expect("ok").expect("changed").0;
        assert_eq!(tabs, reindent("\t"));
    }

    #[test]
    fn crlf_files_keep_their_line_endings() {
        let out = config_updated("{\r\n  \"nsh\": \">=0.9.0\"\r\n}\r\n").expect("ok").expect("changed").0;
        assert_eq!(out, TWO_SPACES.replace('\n', "\r\n"));
    }

    #[test]
    fn a_one_line_file_gains_the_aliases_and_still_parses() {
        let out = config_updated("{\"nsh\":\">=0.9.0\"}").expect("ok").expect("changed").0;
        assert!(out.starts_with("{\"nsh\":\">=0.9.0\",\n"), "{out}");
        let value: Value = serde_json::from_str(&out).expect("JSON");
        assert_eq!(value["resolve"]["alias"]["supermotion"], INDEX);
        assert_eq!(value["resolve"]["alias"]["supermotion/player"], PLAYER);
    }

    #[test]
    fn an_empty_object_gains_the_resolve_member() {
        let out = config_updated("{}").expect("ok").expect("changed").0;
        assert_eq!(out, TWO_SPACES.replace("  \"nsh\": \">=0.9.0\",\n", "").trim_end_matches('\n'));
    }

    #[test]
    fn an_empty_alias_map_and_a_populated_one_keep_their_entries() {
        let empty = config_updated("{\n  \"resolve\": {\n    \"alias\": {}\n  }\n}\n").expect("ok").expect("changed").0;
        assert_eq!(empty, TWO_SPACES.replace("  \"nsh\": \">=0.9.0\",\n", ""));
        let populated =
            config_updated("{\n  \"resolve\": {\n    \"alias\": {\n      \"@lib\": \"./lib/x.ts\"\n    }\n  }\n}\n")
                .expect("ok")
                .expect("changed")
                .0;
        assert!(
            populated.contains(
                "      \"@lib\": \"./lib/x.ts\",\n      \"supermotion\": \"./.supermotion/supermotion/index.tsx\",\n"
            ),
            "{populated}"
        );
        let value: Value = serde_json::from_str(&populated).expect("JSON");
        assert_eq!(value["resolve"]["alias"]["@lib"], "./lib/x.ts");
        assert_eq!(value["resolve"]["alias"]["supermotion/player"], PLAYER);
    }

    #[test]
    fn a_resolve_without_an_alias_map_gains_one_after_its_members() {
        let out =
            config_updated("{\n  \"resolve\": {\n    \"theme\": \"x.json\"\n  }\n}\n").expect("ok").expect("changed").0;
        assert!(out.contains("    \"theme\": \"x.json\",\n    \"alias\": {\n      \"supermotion\""), "{out}");
        let value: Value = serde_json::from_str(&out).expect("JSON");
        assert_eq!(value["resolve"]["theme"], "x.json");
        assert_eq!(value["resolve"]["alias"]["supermotion"], INDEX);
    }

    #[test]
    fn braces_and_escaped_quotes_inside_strings_do_not_move_the_edit() {
        let input = r#"{
  "note": "a } { \"b\" \\",
  "nsh": ">=0.9.0"
}
"#;
        let out = config_updated(input).expect("ok").expect("changed").0;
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
        assert_eq!(value["resolve"]["alias"]["supermotion"], INDEX);
    }

    #[test]
    fn an_alias_under_the_preview_directory_is_moved_to_the_current_path() {
        let out = config_updated(r#"{"resolve": {"alias": {"supermotion": "./.supermotion/old/index.tsx"}}}"#)
            .expect("ok")
            .expect("changed")
            .0;
        let value: Value = serde_json::from_str(&out).expect("JSON");
        assert_eq!(value["resolve"]["alias"]["supermotion"], INDEX);
        assert_eq!(value["resolve"]["alias"]["supermotion/player"], PLAYER);
    }

    #[test]
    fn a_root_that_is_not_an_object_is_an_error() {
        assert!(config_updated("[]").expect_err("not an object").contains("JSON object"));
    }

    fn clip(start_s: f64, end_s: Option<f64>, volume: f64) -> AudioClip {
        AudioClip {
            src: "tone.wav".to_owned(),
            start_s,
            end_s,
            trim_start_s: 0.0,
            trim_end_s: None,
            volume,
            envelope: Vec::new(),
            looped: false,
            from_video: false,
            pan: 0.0,
            playback_rate: 1.0,
            pitch_semitones: 0.0,
            lowpass_hz: None,
            highpass_hz: None,
        }
    }

    #[test]
    fn audio_track_detection_filters_silent_out_of_range_and_zero_volume_clips() {
        assert!(!is_clip_audible(&clip(0.0, None, 0.0), 2.0));
        assert!(!is_clip_audible(&clip(2.0, None, 1.0), 2.0));
        assert!(!is_clip_audible(&clip(0.5, Some(0.5), 1.0), 2.0));
        let mut trimmed_empty = clip(0.0, None, 1.0);
        trimmed_empty.trim_start_s = 1.0;
        trimmed_empty.trim_end_s = Some(1.0);
        assert!(!is_clip_audible(&trimmed_empty, 2.0));
        let mut silent_env = clip(0.0, None, 1.0);
        silent_env.envelope = vec![(0.0, 0.0), (1.0, 0.0)];
        assert!(!is_clip_audible(&silent_env, 2.0));

        assert!(is_clip_audible(&clip(0.25, Some(1.5), 0.75), 2.0));
        assert!(!has_audible_audio(&[clip(0.0, None, 0.0), clip(3.0, None, 1.0)], 2.0));
        assert!(has_audible_audio(&[clip(0.0, None, 0.0), clip(0.5, None, 0.5)], 2.0));
    }

    #[test]
    fn audio_track_detection_inspects_silent_and_audible_compositions() {
        let dir = tempfile::tempdir().expect("temp dir");
        let silent = dir.path().join("silent.tsx");
        std::fs::write(
            &silent,
            "import { mount, Text } from \"nsh\";\n\
             import { AbsoluteFill, Composition } from \"supermotion\";\n\
             function Scene() { return <AbsoluteFill><Text>ok</Text></AbsoluteFill>; }\n\
             mount(() => <Composition id=\"main\" width={320} height={180} fps={30} durationInFrames={10} component={Scene} />);\n",
        )
        .unwrap();
        let silent_bundle = bundle::compile(&silent).expect("compiles");
        assert_eq!(detect_audio(&silent_bundle, None, None).expect("detects"), None);
        assert!(detect_all_audio(&silent_bundle).expect("detects").is_empty());

        let samples: Vec<i16> = (0..2400).map(|i| if i % 40 < 20 { 6000 } else { -6000 }).collect();
        std::fs::write(dir.path().join("tone.wav"), encode_wav_pcm16(48_000, 1, &samples)).unwrap();
        let audible = dir.path().join("audible.tsx");
        std::fs::write(
            &audible,
            "import { mount } from \"nsh\";\n\
             import { AbsoluteFill, Audio, Composition, Sequence } from \"supermotion\";\n\
             function Scene() {\n\
               return <AbsoluteFill><Sequence from={5}><Audio src=\"tone.wav\" volume={0.5} /></Sequence></AbsoluteFill>;\n\
             }\n\
             mount(() => <Composition id=\"sound\" width={320} height={180} fps={30} durationInFrames={15} component={Scene} />);\n",
        )
        .unwrap();
        let audible_bundle = bundle::compile(&audible).expect("compiles");
        let summary = detect_audio(&audible_bundle, None, None).expect("detects").expect("has audio");
        assert_eq!(summary.composition_id, "sound");
        assert_eq!(summary.clips.len(), 1);
        assert!((summary.clips[0].start_s - 5.0 / 30.0).abs() < 1e-9);
        assert_eq!(summary.clips[0].volume, 0.5);
    }

    #[test]
    fn seek_offset_calculation_clamps_bounds_and_computes_wav_sample_offsets() {
        assert_eq!(frame_to_seconds(-5.0, 30.0), 0.0);
        assert_eq!(frame_to_seconds(f64::NAN, 30.0), 0.0);
        assert_eq!(frame_to_seconds(15.0, 0.0), 0.0);
        assert!((frame_to_seconds(45.0, 30.0) - 1.5).abs() < 1e-9);

        assert_eq!(seek_offset_seconds(15.0, 30.0, 4.0), 0.5);
        assert_eq!(seek_offset_seconds(300.0, 30.0, 4.0), 4.0);
        assert_eq!(seek_offset_seconds(-10.0, 30.0, 4.0), 0.0);

        assert_eq!(seek_sample_offset(0.0, 48_000), 0);
        assert_eq!(seek_sample_offset(0.5, 48_000), 24_000);
        assert_eq!(seek_sample_offset(-1.0, 48_000), 0);
        assert_eq!(remaining_duration_s(1.25, 4.0), 2.75);
        assert_eq!(remaining_duration_s(6.0, 4.0), 0.0);
    }

    #[test]
    fn wav_pcm16_roundtrip_mix_and_seek_slice() {
        let dir = tempfile::tempdir().expect("temp dir");
        let frames = 48_000;
        let tone_samples: Vec<i16> = (0..frames).map(|i| if i % 100 < 50 { 10_000 } else { -10_000 }).collect();
        let src_wav = dir.path().join("tone.wav");
        std::fs::write(&src_wav, encode_wav_pcm16(48_000, 1, &tone_samples)).unwrap();

        let parsed = parse_wav_pcm16(&std::fs::read(&src_wav).unwrap()).expect("parses");
        assert_eq!(parsed.sample_rate, 48_000);
        assert_eq!(parsed.channels, 1);
        assert_eq!(parsed.samples, tone_samples);

        let assets = AssetResolver::new(dir.path(), &[]).expect("assets");
        let mix_out = dir.path().join("mixed.wav");
        let clips = vec![clip(0.25, Some(1.0), 0.5)];
        assert!(mix_wav_clips_to_file(&clips, &assets, 1.0, &mix_out).expect("mixes"));
        let mixed = parse_wav_pcm16(&std::fs::read(&mix_out).unwrap()).expect("parses mixed");
        assert_eq!(mixed.channels, 2);
        assert_eq!(mixed.samples.len(), 48_000 * 2);
        assert!(mixed.samples[..12_000 * 2].iter().all(|&s| s == 0), "leading silence before clip start");
        assert!(mixed.samples[12_000 * 2..].iter().any(|&s| s.abs() > 1000), "audible samples after start");

        let sliced = slice_wav_pcm(&std::fs::read(&mix_out).unwrap(), 0.5).expect("slices").expect("within duration");
        let sliced_pcm = parse_wav_pcm16(&sliced).expect("parses slice");
        assert_eq!(sliced_pcm.samples.len(), 24_000 * 2);
        assert_eq!(slice_wav_pcm(&std::fs::read(&mix_out).unwrap(), 2.0).expect("slices"), None);
    }

    #[test]
    fn audio_backend_detection_prefers_afplay_on_macos_then_ffplay_and_handles_missing() {
        let dir = tempfile::tempdir().expect("temp dir");
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let afplay = bin.join("afplay");
        let ffplay_name = if cfg!(windows) { "ffplay.exe" } else { "ffplay" };
        let ffplay = bin.join(ffplay_name);
        std::fs::write(&ffplay, "").unwrap();

        assert_eq!(
            detect_audio_backend(false, Some(bin.as_os_str()), None),
            Some((AudioBackend::Ffplay, ffplay.clone()))
        );
        std::fs::write(&afplay, "").unwrap();
        if !Path::new("/usr/bin/afplay").is_file() {
            assert_eq!(detect_audio_backend(true, Some(bin.as_os_str()), None), Some((AudioBackend::Afplay, afplay)));
        } else {
            assert_eq!(
                detect_audio_backend(true, Some(bin.as_os_str()), None),
                Some((AudioBackend::Afplay, PathBuf::from("/usr/bin/afplay")))
            );
        }

        let empty = dir.path().join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert_eq!(detect_audio_backend(false, Some(empty.as_os_str()), None), None);
    }

    #[test]
    fn ffplay_and_afplay_commands_encode_seek_volume_and_rate() {
        let dir = tempfile::tempdir().expect("temp dir");
        let wav = dir.path().join("mix.wav");
        let samples = vec![1000_i16; 48_000 * 2];
        std::fs::write(&wav, encode_wav_pcm16(48_000, 2, &samples)).unwrap();

        let ff = build_play_command(AudioBackend::Ffplay, Path::new("/usr/bin/ffplay"), &wav, 0.5, 0.4, 1.5, None, 1)
            .expect("builds")
            .expect("playable");
        assert!(ff.args.windows(2).any(|w| w == ["-ss", "0.500"]));
        assert!(ff.args.contains(&"-nodisp".to_owned()));
        assert!(ff.args.contains(&"-autoexit".to_owned()));
        assert!(ff.args.windows(2).any(|w| w == ["-volume", "40"]));
        assert!(ff.args.windows(2).any(|w| w == ["-af", "atempo=1.5000"]));
        assert_eq!(ff.temp_wav, None);

        let af = build_play_command(
            AudioBackend::Afplay,
            Path::new("/usr/bin/afplay"),
            &wav,
            0.25,
            0.5,
            1.25,
            Some(dir.path()),
            2,
        )
        .expect("builds")
        .expect("playable");
        assert!(af.args.windows(2).any(|w| w == ["-v", "0.500"]));
        assert!(af.args.windows(2).any(|w| w == ["-r", "1.250"]));
        let slice_path = af.temp_wav.expect("afplay seek creates slice");
        let slice_pcm = parse_wav_pcm16(&std::fs::read(&slice_path).unwrap()).expect("valid sliced wav");
        assert_eq!(slice_pcm.samples.len(), 36_000 * 2);
    }

    #[test]
    fn muted_silent_and_unavailable_players_are_graceful_noops() {
        let mut silent = PreviewAudioPlayer::silent(PreviewAudioOptions::default());
        assert_eq!(silent.status(), AudioPlaybackStatus::Silent);
        silent.play(None).expect("no-op");
        assert_eq!(silent.status(), AudioPlaybackStatus::Silent);
        silent.seek(1.0).expect("no-op");
        silent.pause();
        assert_eq!(silent.status(), AudioPlaybackStatus::Silent);

        let dir = tempfile::tempdir().expect("temp dir");
        let wav = dir.path().join("mix.wav");
        std::fs::write(&wav, encode_wav_pcm16(48_000, 2, &[500_i16; 9600])).unwrap();

        let mut no_backend = PreviewAudioPlayer::with_backend(
            Some(wav.clone()),
            None,
            PreviewAudioOptions { duration_s: 1.0, ..PreviewAudioOptions::default() },
        );
        assert_eq!(no_backend.status(), AudioPlaybackStatus::Unavailable);
        no_backend.play(Some(0.1)).expect("no-op");
        assert_eq!(no_backend.status(), AudioPlaybackStatus::Unavailable);
        assert!((no_backend.position_s() - 0.1).abs() < 1e-6);

        let mut muted = PreviewAudioPlayer::with_backend(
            Some(wav),
            Some((AudioBackend::Ffplay, dir.path().join("missing-ffplay"))),
            PreviewAudioOptions { muted: true, duration_s: 1.0, ..PreviewAudioOptions::default() },
        );
        muted.play(None).expect("muted no-op");
        assert_eq!(muted.status(), AudioPlaybackStatus::Muted);
        assert!(!muted.has_active_child());
    }

    #[cfg(unix)]
    #[test]
    fn player_kills_subprocess_on_pause_seek_mute_and_drop() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().expect("temp dir");
        let wav = dir.path().join("mix.wav");
        std::fs::write(&wav, encode_wav_pcm16(48_000, 2, &[100_i16; 96_000 * 2])).unwrap();

        let player_bin = dir.path().join("mock-ffplay");
        std::fs::write(&player_bin, "#!/bin/sh\nsleep 30\n").unwrap();
        let mut perms = std::fs::metadata(&player_bin).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&player_bin, perms).unwrap();

        let alive = |pid: u32| {
            Command::new("kill")
                .args(["-0", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        };

        let mut player = PreviewAudioPlayer::with_backend(
            Some(wav),
            Some((AudioBackend::Ffplay, player_bin)),
            PreviewAudioOptions { duration_s: 2.0, ..PreviewAudioOptions::default() },
        );
        player.play(Some(0.0)).expect("plays");
        assert_eq!(player.status(), AudioPlaybackStatus::Playing);
        let pid1 = player.child_pid().expect("spawned");
        assert!(player.has_active_child());

        player.pause();
        assert_eq!(player.status(), AudioPlaybackStatus::Paused);
        assert!(!alive(pid1), "pause kills active subprocess");

        player.play(Some(0.25)).expect("plays again");
        let pid2 = player.child_pid().expect("spawned");
        player.seek(0.75).expect("seeks");
        let pid3 = player.child_pid().expect("restarted after seek");
        assert_ne!(pid2, pid3);
        assert!(!alive(pid2), "seek kills prior subprocess");

        player.set_muted(true).expect("mutes");
        assert_eq!(player.status(), AudioPlaybackStatus::Muted);
        assert!(!alive(pid3), "mute kills active subprocess");

        player.set_muted(false).expect("unmutes while playing");
        let pid4 = player.child_pid().expect("resumed on unmute");
        drop(player);
        assert!(!alive(pid4), "drop kills active subprocess");
    }

    #[test]
    fn prepare_prepares_audible_entry_once_and_keeps_silent_entries_untouched() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = bundle::canonical(dir.path()).unwrap_or_else(|_| dir.path().to_path_buf());
        let tone = vec![4000_i16; 2400];
        std::fs::write(root.join("tone.wav"), encode_wav_pcm16(48_000, 1, &tone)).unwrap();
        let entry = root.join("video.tsx");
        std::fs::write(
            &entry,
            "import { mount } from \"nsh\";\n\
             import { AbsoluteFill, Audio, Composition } from \"supermotion\";\n\
             function Scene() { return <AbsoluteFill><Audio src=\"tone.wav\" /></AbsoluteFill>; }\n\
             mount(() => <Composition id=\"main\" width={320} height={180} fps={30} durationInFrames={15} component={Scene} />);\n",
        )
        .unwrap();

        let first = prepare(&entry).expect("prepares audible entry");
        let wrapper = std::fs::read_to_string(&first.entry).expect("wrapper");
        let preview_at = wrapper.find("\"./supermotion/preview\"").expect("preview import");
        let audio_at = wrapper.find("\"./preview-audio-").expect("audio module import");
        let entry_at = wrapper.rfind("import ").expect("the entry import, the wrapper's last line");
        assert!(wrapper[entry_at..].contains("video.tsx"), "{wrapper}");
        assert!(preview_at < audio_at && audio_at < entry_at, "{wrapper}");

        let wavs: Vec<_> = std::fs::read_dir(root.join(".supermotion").join("audio"))
            .expect("audio dir")
            .filter_map(Result::ok)
            .collect();
        assert_eq!(wavs.len(), 1);

        let second = prepare(&entry).expect("idempotent prepare");
        assert_eq!(second.entry, first.entry);
        assert_eq!(second.notice, None);

        std::fs::write(
            &entry,
            "import { mount, Text } from \"nsh\";\n\
             import { AbsoluteFill, Composition } from \"supermotion\";\n\
             function Scene() { return <AbsoluteFill><Text>quiet</Text></AbsoluteFill>; }\n\
             mount(() => <Composition id=\"main\" width={320} height={180} fps={30} durationInFrames={15} component={Scene} />);\n",
        )
        .unwrap();
        prepare(&entry).expect("re-prepares without audio");
        let silent_wrapper = std::fs::read_to_string(&first.entry).expect("wrapper");
        assert!(!silent_wrapper.contains("preview-audio-"), "{silent_wrapper}");
    }
}
