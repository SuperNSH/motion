//! Apps with Rust crates (`nsh.json` `"rust"`): a command on such an entry runs in a runner, a cargo project in
//! `<app>/.supermotion/runner` that links supermotion with the app's crates' UI sets.

use std::{
    ffi::OsStr,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use serde_json::Value;

use crate::{
    bundle::{canonical, relative_specifier, resolve_entry},
    cli::INTERRUPTED,
    error::Error,
    preview::ensure_ignore,
};

/// Set in the runner's environment: its commands use the sets it links, and build no runner of their own.
pub(crate) const RUNNER_ENV: &str = "SUPERMOTION_RUNNER";
/// The checkout that holds supermotion (its `crates/supermotion`), for a binary whose own checkout is gone.
const SOURCE_ENV: &str = "SUPERMOTION_PATH";
/// cargo's target directory variable; the runner's default is inside the app, unless the user set one.
const TARGET_DIR_ENV: &str = "CARGO_TARGET_DIR";
/// The runner's package, and its binary.
const PACKAGE: &str = "supermotion-runner";
/// How long a child gets to end by itself after an interrupt, then how long after SIGINT before it is killed.
const GRACE: Duration = Duration::from_secs(5);
const FORCE: Duration = Duration::from_secs(5);
/// How often a child is polled while supermotion waits for it.
const POLL: Duration = Duration::from_millis(50);

/// The directories of the app's Rust crates, joined to the app. Not checked: a crate that is missing fails the build.
pub(crate) fn crate_dirs(config: &Value, app: &Path) -> Result<Vec<PathBuf>, Error> {
    Ok(listed_crates(config)?.unwrap_or_default().iter().map(|path| app.join(path)).collect())
}

/// The Rust crate directories of the app `entry` belongs to, for `--watch`. Empty when the app lists none, or when its
/// `nsh.json` cannot be read: the render reports that.
pub(crate) fn watched_crates(entry: &Path) -> Vec<PathBuf> {
    let Ok(entry) = resolve_entry(entry) else { return Vec::new() };
    let app = nsh_bundler::app_dir::app_dir(entry.parent().unwrap_or(Path::new(".")));
    let Ok(text) = nsh_bundler::app_dir::read(&app.join("nsh.json")) else { return Vec::new() };
    let Ok(config) = serde_json::from_str::<Value>(&text) else { return Vec::new() };
    crate_dirs(&config, &app).unwrap_or_default()
}

/// The app's crate paths from `nsh.json` `"rust"`: one path, or a list. `None` when the config has none.
pub(crate) fn listed_crates(config: &Value) -> Result<Option<Vec<String>>, Error> {
    const WHAT: &str = r#"nsh.json: "rust" is the path of the app's crate (".", "native") or a list of them ("native/charts", "native/storage")"#;
    let not_a_path = || Error::invalid(WHAT);
    match config.get("rust") {
        None => Ok(None),
        Some(Value::String(path)) => Ok(Some(vec![path.clone()])),
        Some(Value::Array(paths)) if !paths.is_empty() => paths
            .iter()
            .map(|path| path.as_str().map(str::to_owned).ok_or_else(not_a_path))
            .collect::<Result<Vec<_>, _>>()
            .map(Some),
        Some(_) => Err(not_a_path()),
    }
}

/// What a runner is built from: the app's directory, and its crates' directories in `"rust"`'s order.
struct Plan {
    app: PathBuf,
    crates: Vec<PathBuf>,
}

/// The plan for `entry`'s app, when the app lists Rust crates and this process is not the runner already.
fn plan(entry: &Path) -> Result<Option<Plan>, Error> {
    if std::env::var_os(RUNNER_ENV).is_some() {
        return Ok(None);
    }
    let entry = resolve_entry(entry)?;
    let app = nsh_bundler::app_dir::app_dir(entry.parent().unwrap_or(Path::new(".")));
    let config_path = app.join("nsh.json");
    let text = match nsh_bundler::app_dir::read(&config_path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(Error::io(format!("reading {}", config_path.display()), error)),
    };
    // Not JSON: the bundle reads the same file and reports it.
    let Ok(config) = serde_json::from_str::<Value>(&text) else { return Ok(None) };
    let Some(paths) = listed_crates(&config)? else { return Ok(None) };
    let crates = paths
        .iter()
        .map(|path| {
            canonical(&app.join(path))
                .map_err(|error| Error::io(format!("nsh.json: \"rust\": no crate at {path}"), error))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(Plan { app, crates }))
}

/// Runs `entry`'s command in its app's runner, built first, and returns the runner's exit status. `None` when the
/// command runs in this process: the entry is no Rust app's, or this process is a runner already.
pub(crate) fn delegate(entry: &Path) -> Result<Option<u8>, Error> {
    let Some(plan) = plan(entry)? else { return Ok(None) };
    let runner = runner_dir(&plan.app);
    let motion = motion_source(std::env::var_os(SOURCE_ENV).as_deref(), Path::new(env!("CARGO_MANIFEST_DIR")))?;
    let dependencies = dependencies(&plan.crates, &runner)?;
    let interrupted = interrupt_flag()?;
    let checkout = motion.parent().and_then(Path::parent);
    let workspace = checkout.and_then(|checkout| std::fs::read_to_string(checkout.join("Cargo.toml")).ok());
    let patches = workspace.as_deref().map(nsh_patches).unwrap_or_default();
    write_runner(&runner, &dependencies, &specifier(&runner, &motion), &patches)?;
    if let Some(checkout) = checkout {
        seed_lock(&runner, checkout)?;
    }
    let executable = build(&runner, &interrupted)?;
    if interrupted.load(Ordering::SeqCst) {
        return Err(Error::Cancelled);
    }
    // The runner gets the terminal's Ctrl-C too. This process waits for it, and passes its status on.
    let mut child = Command::new(&executable)
        .args(std::env::args_os().skip(1))
        .env(RUNNER_ENV, "1")
        .spawn()
        .map_err(|error| Error::io(format!("starting {}", executable.display()), error))?;
    let status = wait_child(&mut child, &interrupted).map_err(|error| Error::io("waiting for the runner", error))?;
    Ok(Some(exit_code(status, interrupted.load(Ordering::SeqCst))))
}

/// Copies the checkout's `Cargo.lock` into a runner that has none, so the runner's dependencies are the versions
/// supermotion is tested with. cargo adds what the runner needs and keeps the rest.
fn seed_lock(runner: &Path, checkout: &Path) -> Result<(), Error> {
    let lock = runner.join("Cargo.lock");
    let source = checkout.join("Cargo.lock");
    if lock.exists() || !source.is_file() {
        return Ok(());
    }
    std::fs::copy(&source, &lock).map(|_| ()).map_err(|error| Error::io(format!("copying {}", source.display()), error))
}

/// `<app>/.supermotion/runner`: where the runner's sources and target directory are. `.supermotion/` is gitignored.
fn runner_dir(app: &Path) -> PathBuf {
    app.join(".supermotion").join("runner")
}

/// One dependency of the runner: the name it is imported by, the package it is, and its path from the runner.
#[derive(Debug, PartialEq, Eq)]
struct Dependency {
    key: String,
    package: String,
    path: String,
}

/// The app's crates as dependencies, in order. Two that share an import name would make one of them unreachable.
fn dependencies(crates: &[PathBuf], runner: &Path) -> Result<Vec<Dependency>, Error> {
    let mut out: Vec<Dependency> = Vec::new();
    for (index, dir) in crates.iter().enumerate() {
        if crates[..index].contains(dir) {
            return Err(Error::invalid(format!("nsh.json: \"rust\" lists the crate {} twice", dir.display())));
        }
        let package = package_name(&dir.join("Cargo.toml"))?;
        let key = format!("app_{}", package.replace('-', "_"));
        if out.iter().any(|dependency| dependency.key == key) {
            return Err(Error::invalid(format!(
                "nsh.json: \"rust\" lists two crates that import as {key} (their package names differ only in - and _)"
            )));
        }
        out.push(Dependency { key, package, path: specifier(runner, dir) });
    }
    Ok(out)
}

/// The `name` of a manifest's `[package]` table.
fn package_name(manifest: &Path) -> Result<String, Error> {
    let text = std::fs::read_to_string(manifest)
        .map_err(|error| Error::io(format!("reading {}", manifest.display()), error))?;
    let table: toml::Table =
        toml::from_str(&text).map_err(|error| Error::runner(format!("{}: {error}", manifest.display())))?;
    table
        .get("package")
        .and_then(|package| package.get("name"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| Error::runner(format!("{}: no name in its [package] table", manifest.display())))
}

/// `to` as a path from `from`: relative when the two share a root, else absolute; always with forward slashes.
fn specifier(from: &Path, to: &Path) -> String {
    let (from, to) = (from.to_string_lossy(), to.to_string_lossy());
    relative_specifier(&from, &to).unwrap_or_else(|| to.replace('\\', "/"))
}

/// The supermotion crate the runner depends on: `SUPERMOTION_PATH`'s checkout, else the one this binary was built
/// from. A set `SUPERMOTION_PATH` that is no checkout is an error, not a fallback.
fn motion_source(checkout: Option<&OsStr>, built_from: &Path) -> Result<PathBuf, Error> {
    if let Some(checkout) = checkout {
        let dir = Path::new(checkout).join("crates").join("supermotion");
        if !dir.join("Cargo.toml").is_file() {
            return Err(Error::runner(format!(
                "{SOURCE_ENV} is {}, which has no crates/supermotion/Cargo.toml: set it to a checkout of supermotion",
                Path::new(checkout).display()
            )));
        }
        return canonical(&dir).map_err(|error| Error::io(format!("finding {}", dir.display()), error));
    }
    if built_from.join("Cargo.toml").is_file() {
        return canonical(built_from).map_err(|error| Error::io(format!("finding {}", built_from.display()), error));
    }
    Err(Error::runner(format!(
        "this app has Rust crates (nsh.json \"rust\"), which need Rust and a checkout of supermotion. supermotion's source is not at {}, where this binary was built. Run `git clone https://github.com/SuperNSH/supermotion` in the directory you are in, then `export {SOURCE_ENV}=$PWD/supermotion` (PowerShell: `$env:{SOURCE_ENV} = \"$PWD\\supermotion\"`) and run this command again",
        built_from.display()
    )))
}

/// The runner's `Cargo.toml`: its own workspace, the app's crates and supermotion, all by path, then `patches`. Every string
/// goes through `quote`, so a path with a quote or a backslash still parses. supermotion's \`declarations\`
/// feature keeps the source paths of the app's asset files, which a release build would otherwise drop.
fn cargo_toml(dependencies: &[Dependency], motion: &str, patches: &str) -> String {
    let crates: String = dependencies
        .iter()
        .map(|dependency| {
            format!(
                "{} = {{ package = {}, path = {} }}\n",
                quote(&dependency.key),
                quote(&dependency.package),
                quote(&dependency.path)
            )
        })
        .collect();
    format!(
        "# Generated by supermotion for the app's Rust crates; rewritten on every run.\n\
         [package]\nname = {}\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n\
         [workspace]\n\n[dependencies]\n{crates}supermotion = {{ path = {}, features = [\"declarations\"] }}\n{patches}",
        quote(PACKAGE),
        quote(motion)
    )
}

/// The `[patch.crates-io]` section that sends an app crate's crates.io NSH crates to the `longbridge/nsh` commits the
/// checkout's workspace manifest (`workspace`) pins, so the runner links one copy of each. Empty when it pins none.
const NSH_GIT: &str = "https://github.com/longbridge/nsh";

fn nsh_patches(workspace: &str) -> String {
    let Ok(manifest) = toml::from_str::<toml::Table>(workspace) else {
        return String::new();
    };
    let pinned = manifest.get("workspace").and_then(|workspace| workspace.get("dependencies"));
    let patched = manifest.get("patch").and_then(|patch| patch.get("crates-io"));
    let mut patches = std::collections::BTreeMap::new();
    for (name, source) in [pinned, patched].into_iter().flatten().filter_map(toml::Value::as_table).flatten() {
        let Some(source) = source.as_table().filter(|source| {
            name.starts_with("nsh-") && source.get("git").and_then(toml::Value::as_str) == Some(NSH_GIT)
        }) else {
            continue;
        };
        let source: toml::Table = ["git", "rev", "branch", "tag"]
            .into_iter()
            .filter_map(|key| Some((key.to_owned(), source.get(key)?.clone())))
            .collect();
        patches.insert(name.clone(), toml::Value::Table(source));
    }
    if patches.is_empty() {
        return String::new();
    }
    let lines: String = patches.iter().map(|(name, source)| format!("{} = {source}\n", quote(name))).collect();
    format!("\n[patch.crates-io]\n{lines}")
}

/// `text` as a TOML string, quoted and escaped.
fn quote(text: &str) -> String {
    toml::Value::String(text.to_owned()).to_string()
}

/// The runner's `src/main.rs`: supermotion's command line, with each crate's UI set added.
fn main_rs(keys: &[&str]) -> String {
    let sets: String = keys.iter().map(|key| format!("\n        .with_ui_set({key}::__nsh_native_module())")).collect();
    format!(
        "// Generated by supermotion for the app's Rust crates; rewritten on every run.\n\
         fn main() -> std::process::ExitCode {{\n    \
         let extensions = supermotion::Extensions::default(){sets};\n    \
         supermotion::cli::run(extensions)\n}}\n"
    )
}

/// Writes the runner's sources. A file whose text is unchanged is not written, so cargo's fingerprints hold.
fn write_runner(runner: &Path, dependencies: &[Dependency], motion: &str, patches: &str) -> Result<(), Error> {
    // The runner is inside the state directory, which git must ignore as a whole.
    if let Some(state) = runner.parent() {
        ensure_ignore(state)?;
    }
    write_if_changed(&runner.join("Cargo.toml"), &cargo_toml(dependencies, motion, patches))?;
    let keys: Vec<&str> = dependencies.iter().map(|dependency| dependency.key.as_str()).collect();
    write_if_changed(&runner.join("src").join("main.rs"), &main_rs(&keys))
}

fn write_if_changed(path: &Path, text: &str) -> Result<(), Error> {
    if std::fs::read_to_string(path).is_ok_and(|old| old == text) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| Error::io(format!("creating {}", parent.display()), error))?;
    }
    std::fs::write(path, text).map_err(|error| Error::io(format!("writing {}", path.display()), error))
}

/// Builds the runner in release mode and returns its binary. cargo's own output goes to stderr; its JSON messages
/// name the binary. An interrupt ends the wait for cargo, as it does for the runner.
fn build(runner: &Path, interrupted: &AtomicBool) -> Result<PathBuf, Error> {
    let _ = writeln!(std::io::stderr(), "building the app's Rust crates ...");
    let mut command = Command::new("cargo");
    command
        .args(["build", "--release", "--message-format=json-render-diagnostics"])
        .current_dir(runner)
        .stdout(Stdio::piped());
    if std::env::var_os(TARGET_DIR_ENV).is_none() {
        command.env(TARGET_DIR_ENV, runner.join("target"));
    }
    let mut child = command.spawn().map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => {
            Error::runner("cargo was not found on PATH: install Rust (rustup) to build the app's Rust crates")
        }
        _ => Error::io("starting cargo", error),
    })?;
    let stdout = child.stdout.take().expect("cargo's stdout is piped");
    // Read on a thread: an interrupt must not wait for the end of cargo's output.
    let reader = std::thread::spawn(move || -> std::io::Result<Option<PathBuf>> {
        let mut executable = None;
        for line in BufReader::new(stdout).lines() {
            if let Ok(message) = serde_json::from_str::<Value>(&line?)
                && let Some(path) = runner_artifact(&message)
            {
                executable = Some(path);
            }
        }
        Ok(executable)
    });
    let status = wait_child(&mut child, interrupted).map_err(|error| Error::io("waiting for cargo", error))?;
    if interrupted.load(Ordering::SeqCst) {
        return Err(Error::Cancelled);
    }
    let executable = reader
        .join()
        .map_err(|_| Error::runner("reading cargo's output failed"))?
        .map_err(|error| Error::io("reading cargo's output", error))?;
    if !status.success() {
        return Err(Error::runner(format!(
            "building the app's Rust crates failed ({status}); cargo's output is above"
        )));
    }
    executable.ok_or_else(|| Error::runner("cargo built no supermotion-runner binary"))
}

/// The binary of the runner in one of cargo's JSON messages.
fn runner_artifact(message: &Value) -> Option<PathBuf> {
    if message.get("reason")?.as_str()? != "compiler-artifact" {
        return None;
    }
    let target = message.get("target")?;
    let is_bin = target.get("kind")?.as_array()?.iter().any(|kind| kind.as_str() == Some("bin"));
    if !is_bin || target.get("name")?.as_str()? != PACKAGE {
        return None;
    }
    Some(PathBuf::from(message.get("executable")?.as_str()?))
}

/// Records Ctrl-C for this process, which waits for the runner rather than exiting under it.
fn interrupt_flag() -> Result<Arc<AtomicBool>, Error> {
    let flag = Arc::new(AtomicBool::new(false));
    let set = Arc::clone(&flag);
    ctrlc::set_handler(move || set.store(true, Ordering::SeqCst))
        .map_err(|error| Error::io("installing the Ctrl-C handler", std::io::Error::other(error.to_string())))?;
    Ok(flag)
}

/// Waits for `child` and returns its status. After an interrupt it gets `GRACE` to end by itself (a terminal's Ctrl-C
/// reached it too), then SIGINT, then `FORCE` more before it is killed. The child is always reaped.
fn wait_child(child: &mut Child, interrupted: &AtomicBool) -> std::io::Result<ExitStatus> {
    let mut since: Option<Instant> = None;
    let mut sent = false;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if interrupted.load(Ordering::SeqCst) {
            let waited = since.get_or_insert_with(Instant::now).elapsed();
            if waited >= GRACE + FORCE {
                // kill fails only once the child has ended; wait reports how it ended.
                let _ = child.kill();
                return child.wait();
            }
            if waited >= GRACE && !sent {
                interrupt_child(child);
                sent = true;
            }
        }
        std::thread::sleep(POLL);
    }
}

/// Sends SIGINT to `child`. Off unix there is no such signal, so the child is only killed.
#[cfg(unix)]
fn interrupt_child(child: &Child) {
    // A pid that does not fit is not sent to: pid -1 would signal every process of the user.
    let Ok(pid) = libc::pid_t::try_from(child.id()) else { return };
    // SAFETY: the child is not reaped (`try_wait` saw it running), so the pid is still its own. A child that has
    // ended makes the call fail, which the wait then reports.
    unsafe { libc::kill(pid, libc::SIGINT) };
}

#[cfg(not(unix))]
fn interrupt_child(_child: &Child) {}

/// The status this process ends with: the runner's own code. A runner that a signal ended gives 130 when an interrupt
/// was received, and 1 otherwise.
fn exit_code(status: ExitStatus, interrupted: bool) -> u8 {
    match status.code() {
        Some(code) => u8::try_from(code).unwrap_or(1),
        None if interrupted => INTERRUPTED,
        None => 1,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn temp(name: &str) -> tempfile::TempDir {
        tempfile::Builder::new().prefix(&format!("supermotion-runner-{name}-")).tempdir().expect("a temp dir")
    }

    #[test]
    fn rust_is_one_crate_path_or_a_list_of_them() {
        assert_eq!(listed_crates(&json!({ "rust": "native" })).unwrap(), Some(vec!["native".to_owned()]));
        assert_eq!(listed_crates(&json!({ "rust": "." })).unwrap(), Some(vec![".".to_owned()]));
        assert_eq!(
            listed_crates(&json!({ "rust": ["native/charts", "native/storage"] })).unwrap(),
            Some(vec!["native/charts".to_owned(), "native/storage".to_owned()])
        );
        assert_eq!(listed_crates(&json!({ "root": "App" })).unwrap(), None);
        for bad in [json!({ "rust": 3 }), json!({ "rust": [] }), json!({ "rust": ["native", 1] })] {
            assert!(listed_crates(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_crate_is_a_dependency_under_its_package_name_with_a_relative_path() {
        let dir = temp("dependency");
        let krate = dir.path().join("native-crate");
        std::fs::create_dir_all(&krate).unwrap();
        std::fs::write(krate.join("Cargo.toml"), "[package]\nname = \"native-crate\"\nversion = \"0.1.0\"\n").unwrap();
        let runner = dir.path().join(".supermotion").join("runner");
        let dependencies = dependencies(std::slice::from_ref(&krate), &runner).unwrap();
        assert_eq!(
            dependencies,
            vec![Dependency {
                key: "app_native_crate".to_owned(),
                package: "native-crate".to_owned(),
                path: "../../native-crate".to_owned(),
            }]
        );
    }

    #[test]
    fn crates_that_import_under_one_name_are_rejected() {
        let dir = temp("keys");
        for name in ["a-b", "a_b"] {
            let krate = dir.path().join(name);
            std::fs::create_dir_all(&krate).unwrap();
            std::fs::write(krate.join("Cargo.toml"), format!("[package]\nname = \"{name}\"\n")).unwrap();
        }
        let crates = [dir.path().join("a-b"), dir.path().join("a_b")];
        let error = dependencies(&crates, &dir.path().join("runner")).unwrap_err();
        assert!(error.to_string().contains("app_a_b"), "{error}");
    }

    #[test]
    fn the_manifest_and_the_entry_are_written_as_generated() {
        let dependencies = vec![Dependency {
            key: "app_native".to_owned(),
            package: "native-crate".to_owned(),
            path: "../../native".to_owned(),
        }];
        assert_eq!(
            cargo_toml(&dependencies, "../../../../crates/supermotion", ""),
            "# Generated by supermotion for the app's Rust crates; rewritten on every run.\n\
             [package]\nname = \"supermotion-runner\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n\
             [workspace]\n\n[dependencies]\n\
             \"app_native\" = { package = \"native-crate\", path = \"../../native\" }\n\
             supermotion = { path = \"../../../../crates/supermotion\", features = [\"declarations\"] }\n"
        );
        assert_eq!(
            main_rs(&["app_native", "app_charts"]),
            "// Generated by supermotion for the app's Rust crates; rewritten on every run.\n\
             fn main() -> std::process::ExitCode {\n    \
             let extensions = supermotion::Extensions::default()\n        \
             .with_ui_set(app_native::__nsh_native_module())\n        \
             .with_ui_set(app_charts::__nsh_native_module());\n    \
             supermotion::cli::run(extensions)\n}\n"
        );
    }

    #[test]
    fn the_runner_patches_crates_io_nsh_crates_to_the_commits_the_checkout_pins() {
        let workspace = "[workspace.dependencies]\n\
            nsh-engine = { git = \"https://github.com/longbridge/nsh\", rev = \"abc\", features = [\"svg\"] }\n\
            nsh-webgpu = { git = \"https://github.com/SuperNSH/webgpu\", rev = \"0cf9b5a\", default-features = false }\n\
            nsh-scene = { version = \"=0.10.0\" }\n\
            serde = { git = \"https://example.com/serde\" }\n\n\
            [patch.crates-io]\n\
            nsh-core = { git = \"https://github.com/longbridge/nsh\", rev = \"abc\" }\n";
        let patches = nsh_patches(workspace);
        let manifest: toml::Table =
            toml::from_str(&cargo_toml(&[], "../motion", &patches)).expect("the manifest parses");
        assert_eq!(manifest["patch"].as_table().expect("the patch section").keys().collect::<Vec<_>>(), ["crates-io"]);
        let patched = manifest["patch"]["crates-io"].as_table().expect("a crates.io patch");
        assert_eq!(
            patched.keys().collect::<Vec<_>>(),
            ["nsh-core", "nsh-engine"],
            "the two longbridge pins and nothing else: no nsh-webgpu, no crates.io version, no other git"
        );
        assert_eq!(patched["nsh-engine"].as_table().expect("a table").len(), 2, "git and rev, no features");
        assert_eq!(patched["nsh-engine"]["git"].as_str(), Some(NSH_GIT));
        assert_eq!(patched["nsh-engine"]["rev"].as_str(), Some("abc"));
        assert_eq!(patched["nsh-core"]["git"].as_str(), Some(NSH_GIT));
        assert_eq!(patched["nsh-core"]["rev"].as_str(), Some("abc"));
        assert_eq!(nsh_patches("[workspace]\n"), "", "a checkout with no git pins patches nothing");
    }

    #[test]
    fn a_file_with_the_same_text_is_not_written_again() {
        let dir = temp("same");
        let path = dir.path().join("Cargo.toml");
        write_if_changed(&path, "one\n").unwrap();
        // An old time that a write would replace, so Cargo would rebuild.
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
        let modified = || std::fs::metadata(&path).unwrap().modified().unwrap();
        write_if_changed(&path, "one\n").unwrap();
        assert_eq!(modified(), old);
        write_if_changed(&path, "two\n").unwrap();
        assert_ne!(modified(), old);
    }

    #[test]
    fn the_motion_source_is_the_env_checkout_else_the_built_one() {
        let checkout = temp("checkout");
        std::fs::create_dir_all(checkout.path().join("crates").join("supermotion")).unwrap();
        std::fs::write(checkout.path().join("crates").join("supermotion").join("Cargo.toml"), "").unwrap();
        let built = temp("built");
        std::fs::write(built.path().join("Cargo.toml"), "").unwrap();
        let motion = canonical(&checkout.path().join("crates").join("supermotion")).unwrap();
        assert_eq!(motion_source(Some(checkout.path().as_os_str()), built.path()).unwrap(), motion);
        assert_eq!(motion_source(None, built.path()).unwrap(), canonical(built.path()).unwrap());
        // A set SUPERMOTION_PATH that is no checkout is an error, not a fallback to the built one.
        assert!(motion_source(Some(built.path().as_os_str()), built.path()).is_err());
        let gone = temp("gone").path().join("missing");
        assert!(motion_source(None, &gone).is_err());
    }

    #[test]
    fn a_missing_checkout_names_the_rust_crates_and_the_clone() {
        let gone = temp("gone-message").path().join("missing");
        let error = motion_source(None, &gone).unwrap_err().to_string();
        assert!(error.contains("this app has Rust crates"), "{error}");
        assert!(error.contains("git clone https://github.com/SuperNSH/supermotion"), "{error}");
        assert!(error.contains("SUPERMOTION_PATH=$PWD/supermotion"), "{error}");
    }

    #[test]
    fn the_runner_is_found_in_cargos_messages() {
        let artifact = json!({
            "reason": "compiler-artifact",
            "target": { "kind": ["bin"], "name": "supermotion-runner" },
            "executable": "/x/supermotion-runner",
        });
        assert_eq!(runner_artifact(&artifact), Some(PathBuf::from("/x/supermotion-runner")));
        let library = json!({
            "reason": "compiler-artifact",
            "target": { "kind": ["lib"], "name": "supermotion-runner" },
            "executable": null,
        });
        assert_eq!(runner_artifact(&library), None);
        assert_eq!(runner_artifact(&json!({ "reason": "build-finished", "success": true })), None);
    }

    #[test]
    fn the_package_name_comes_from_the_manifest_in_any_toml_form() {
        let dir = temp("names");
        let cases = [
            ("comments", "# a crate\n[package]\n# its name\nname = 'single'  # trailing\n", "single"),
            ("dotted", "package.name = \"dotted\"\n[dependencies]\nname = \"not-this\"\n", "dotted"),
            ("later", "[dependencies]\nserde = \"1\"\n\n[package]\nversion = \"0.1.0\"\nname = \"later\"\n", "later"),
        ];
        for (label, text, name) in cases {
            let manifest = dir.path().join(format!("{label}.toml"));
            std::fs::write(&manifest, text).unwrap();
            assert_eq!(package_name(&manifest).unwrap(), name, "{label}");
        }
        let missing = dir.path().join("missing.toml");
        std::fs::write(&missing, "[dependencies]\nname = \"not-a-package\"\n").unwrap();
        assert!(package_name(&missing).is_err());
        let broken = dir.path().join("broken.toml");
        std::fs::write(&broken, "[package\nname = \"x\"\n").unwrap();
        assert!(package_name(&broken).is_err());
    }

    #[test]
    fn the_same_crate_listed_twice_is_named_as_such() {
        let dir = temp("twice");
        let krate = dir.path().join("native");
        std::fs::create_dir_all(&krate).unwrap();
        std::fs::write(krate.join("Cargo.toml"), "[package]\nname = \"native\"\n").unwrap();
        let crates = [krate.clone(), krate.clone()];
        let error = dependencies(&crates, &dir.path().join("runner")).unwrap_err();
        assert!(error.to_string().contains("lists the crate"), "{error}");
        assert!(error.to_string().contains("twice"), "{error}");
    }

    #[test]
    fn a_runner_without_a_lock_takes_the_checkouts_once() {
        let checkout = temp("lock-source");
        std::fs::write(checkout.path().join("Cargo.lock"), "the checkout's lock\n").unwrap();
        let runner_root = temp("lock-runner");
        let runner = runner_root.path().join("runner");
        std::fs::create_dir_all(&runner).unwrap();
        seed_lock(&runner, checkout.path()).unwrap();
        assert_eq!(std::fs::read_to_string(runner.join("Cargo.lock")).unwrap(), "the checkout's lock\n");
        // A lock the runner already has is cargo's now, and is kept.
        std::fs::write(runner.join("Cargo.lock"), "the runner's own\n").unwrap();
        seed_lock(&runner, checkout.path()).unwrap();
        assert_eq!(std::fs::read_to_string(runner.join("Cargo.lock")).unwrap(), "the runner's own\n");
        // A checkout without a lock seeds nothing.
        let bare = temp("bare-checkout");
        let fresh = temp("fresh-runner");
        seed_lock(fresh.path(), bare.path()).unwrap();
        assert!(!fresh.path().join("Cargo.lock").exists());
    }

    #[test]
    fn the_watched_crates_are_the_listed_paths_under_the_app() {
        let app = Path::new("/app");
        assert_eq!(
            crate_dirs(&json!({ "rust": ["native", "../shared"] }), app).unwrap(),
            vec![app.join("native"), app.join("../shared")]
        );
        assert_eq!(crate_dirs(&json!({ "root": "App" }), app).unwrap(), Vec::<PathBuf>::new());
        assert!(crate_dirs(&json!({ "rust": 3 }), app).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_crate_in_a_directory_with_quotes_in_its_name_keeps_a_manifest_that_parses() {
        let dir = temp("quotes");
        let krate = dir.path().join("a\"b").join("native");
        std::fs::create_dir_all(&krate).unwrap();
        std::fs::write(krate.join("Cargo.toml"), "[package]\nname = \"native-crate\"\n").unwrap();
        let runner = dir.path().join(".supermotion").join("runner");
        let dependencies = dependencies(std::slice::from_ref(&krate), &runner).unwrap();
        let manifest: toml::Table = toml::from_str(&cargo_toml(&dependencies, "../../../../crates/supermotion", ""))
            .expect("the manifest parses");
        let dependency = &manifest["dependencies"]["app_native_crate"];
        assert_eq!(dependency["path"].as_str(), Some("../../a\"b/native"));
        assert_eq!(dependency["package"].as_str(), Some("native-crate"));
    }
}
