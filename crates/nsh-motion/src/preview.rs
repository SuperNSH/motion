//! The interactive preview. `prepare` puts the preview's files inside the entry's own app, and `launch` is the
//! `nsh run` that opens one of them in a window. The app's directory stays the user's: nsh takes it as the app, so
//! assets, theme, locales, packages and hot reload work as they do for the app.
//!
//! In the app directory:
//! - `nsh.json`: the user's, with the `nsh-motion` and `nsh-motion/player` aliases added once (or created).
//! - `.nsh-motion/nsh-motion/`: the authoring modules, the player and `preview.ts`.
//! - `.nsh-motion/preview-<8 hex digits>.tsx`: the entry `nsh run` opens; it imports the preview module, then the entry.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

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
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let Some(updated) = config_with_aliases(&text).map_err(|why| Error::invalid(format!("{name}: {why}")))?
            else {
                return Ok(None);
            };
            write_text(path, &updated)?;
            Ok(Some(format!(
                "nsh-motion: added the nsh-motion and nsh-motion/player aliases to {name}, which the preview window imports through"
            )))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            write_text(path, TEMPLATE_CONFIG)?;
            Ok(Some(format!(
                "nsh-motion: created {name} with the nsh-motion aliases, which the preview window imports through"
            )))
        }
        Err(error) => Err(Error::io(format!("reading {name}"), error)),
    }
}

/// The `nsh.json` text with the preview aliases added, or `None` when it has them already. Keys keep their order
/// (serde_json keeps insertion order here) and the output is two-space indented with a final newline. An alias that
/// names another file is an error: the user's own mapping is not overwritten.
fn config_with_aliases(text: &str) -> Result<Option<String>, String> {
    let mut config = match serde_json::from_str::<Value>(text).map_err(|e| format!("not valid JSON: {e}"))? {
        Value::Object(map) => map,
        _ => return Err("the file is not a JSON object".to_owned()),
    };
    let mut changed = false;
    let resolve = config.entry("resolve").or_insert_with(|| json!({}));
    let resolve = resolve.as_object_mut().ok_or_else(|| "\"resolve\" is not an object".to_owned())?;
    let alias = resolve.entry("alias").or_insert_with(|| json!({}));
    let alias = alias.as_object_mut().ok_or_else(|| "\"resolve\".\"alias\" is not an object".to_owned())?;
    for (name, target) in ALIASES {
        match alias.get(*name).cloned() {
            None => {
                alias.insert((*name).to_owned(), json!(target));
                changed = true;
            }
            Some(Value::String(current)) if current == *target => {}
            Some(other) => {
                return Err(format!(
                    "\"resolve\".\"alias\".\"{name}\" is {other}, but the preview needs it to name {target}: change or remove that alias, then preview again"
                ));
            }
        }
    }
    if !changed {
        return Ok(None);
    }
    let text = serde_json::to_string_pretty(&Value::Object(config)).map_err(|e| e.to_string())?;
    Ok(Some(format!("{text}\n")))
}

/// Writes each named file of `files` into `dir` when its content differs.
fn write_files(dir: &Path, files: &[(&str, &str)]) -> Result<(), Error> {
    for (name, text) in files {
        write_text(&dir.join(name), text)?;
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

/// The `nsh run` that opens the preview entry `entry` in a window of `window` points, with `nsh` as the program.
pub fn launch(nsh: &Path, entry: &Path, window: (u32, u32)) -> Launch {
    Launch {
        program: nsh.to_path_buf(),
        args: vec![
            "run".to_owned(),
            entry.to_string_lossy().into_owned(),
            "--window-size".to_owned(),
            format!("{}x{}", window.0, window.1),
        ],
    }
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
        let launch = launch(Path::new("/bin/nsh"), Path::new("/app/.nsh-motion/preview-1a2b3c4d.tsx"), (992, 800));
        assert_eq!(launch.program, PathBuf::from("/bin/nsh"));
        assert_eq!(
            launch.args,
            ["run", "/app/.nsh-motion/preview-1a2b3c4d.tsx", "--window-size", "992x800"].map(str::to_owned).to_vec()
        );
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
        let root: Vec<&str> = text.lines().filter(|l| l.starts_with("  \"")).collect();
        assert!(root[0].contains("zeta") && root[1].contains("resolve") && root[2].contains("alpha"), "{text}");
        let alias: Vec<&str> = text.lines().filter(|l| l.starts_with("      \"")).collect();
        assert!(alias[0].contains("@lib") && alias[1].contains("\"nsh-motion\""), "{text}");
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
}
