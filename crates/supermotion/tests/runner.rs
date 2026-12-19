//! The runner an app with Rust crates is built into: what makes it, what cargo is run with, and how the arguments
//! and the exit status reach the command. cargo and the runner are fakes on PATH, so nothing is compiled. Unix only:
//! the fakes are shell scripts.

#![cfg(unix)]

use std::{
    fs::File,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Output, Stdio},
    time::{Duration, Instant},
};

const COMPOSITION: &str = r##"import { mount } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene() {
  return <AbsoluteFill style={{ backgroundColor: "#101820" }} />;
}

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={10} component={Scene} />);
"##;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_supermotion")
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("supermotion-runner-{name}-")).tempdir().expect("a temp dir")
}

fn script(path: &Path, body: &str) {
    std::fs::write(path, format!("#!/bin/sh\n{body}")).unwrap();
    let mut permissions = std::fs::metadata(path).unwrap().permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(path, permissions).unwrap();
}

/// A PATH directory with a fake cargo, and the runner that cargo reports. cargo logs its arguments, target
/// directory and working directory to `$NSH_FAKE_CARGO_LOG`, and fails when `$NSH_FAKE_FAIL` is set. The runner
/// logs its arguments and `$SUPERMOTION_RUNNER` to `$NSH_FAKE_RUNNER_LOG` and exits with `$NSH_FAKE_EXIT`.
fn fake_toolchain(dir: &Path) -> PathBuf {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let runner = dir.join("runner");
    script(
        &runner,
        "echo \"args: $*\" > \"$NSH_FAKE_RUNNER_LOG\"\n\
         echo \"runner: ${SUPERMOTION_RUNNER-unset}\" >> \"$NSH_FAKE_RUNNER_LOG\"\n\
         exit \"${NSH_FAKE_EXIT:-0}\"\n",
    );
    script(
        &bin.join("cargo"),
        &format!(
            "{{\n  echo \"args: $*\"\n  echo \"target: ${{CARGO_TARGET_DIR-unset}}\"\n  echo \"cwd: $(pwd)\"\n}} >> \"$NSH_FAKE_CARGO_LOG\"\n\
             if [ -n \"${{NSH_FAKE_FAIL-}}\" ]; then\n  echo \"error[E0000]: fake compile error\" >&2\n  exit 101\nfi\n\
             printf '%s\\n' '{{\"reason\":\"compiler-artifact\",\"target\":{{\"kind\":[\"bin\"],\"name\":\"supermotion-runner\"}},\"executable\":\"{}\"}}'\n",
            runner.display()
        ),
    );
    bin
}

/// An app directory with its `nsh.json`, a crate `native` (package `native-crate`) and an entry that imports
/// nothing of its own. Returns the entry.
fn app(dir: &Path, nsh_json: &str) -> PathBuf {
    let app = dir.join("app");
    std::fs::create_dir_all(app.join("native")).unwrap();
    std::fs::write(app.join("nsh.json"), nsh_json).unwrap();
    std::fs::write(
        app.join("native").join("Cargo.toml"),
        "[package]\nname = \"native-crate\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    let entry = app.join("video.tsx");
    std::fs::write(&entry, COMPOSITION).unwrap();
    entry
}

/// The CLI with the fake toolchain first on PATH and the fakes' logs in \`dir\`.
fn cli(dir: &Path, bin: &Path) -> Command {
    let mut command = Command::new(binary());
    command
        .env("PATH", bin)
        .env("NSH_FAKE_CARGO_LOG", dir.join("cargo.log"))
        .env("NSH_FAKE_RUNNER_LOG", dir.join("runner.log"))
        .env_remove("SUPERMOTION_RUNNER")
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("SUPERMOTION_PATH");
    command
}

/// Runs \`supermotion compositions <entry>\` through [\`cli\`].
fn compositions(entry: &Path, bin: &Path, dir: &Path) -> Command {
    let mut command = cli(dir, bin);
    command.arg("compositions").arg(entry);
    command
}

/// The fake toolchain, with a runner whose body is \`body\`: the body logs its start itself, after any trap it sets.
fn signalled_runner(dir: &Path, body: &str) -> PathBuf {
    let bin = fake_toolchain(dir);
    script(&dir.join("runner"), body);
    bin
}

/// The CLI started with \`args\`, its stdout dropped and its stderr in \`dir/stderr.log\`. The system's tools stay on
/// PATH after the fakes, for the fakes' \`sleep\`.
fn spawn_cli(dir: &Path, bin: &Path, args: &[&str]) -> Child {
    let mut command = cli(dir, bin);
    command
        .args(args)
        .env("PATH", format!("{}:/bin:/usr/bin", bin.display()))
        .env("NSH_FAKE_INT", dir.join("int.log"))
        .stdout(Stdio::null())
        .stderr(File::create(dir.join("stderr.log")).expect("a log file"));
    command.spawn().expect("the CLI starts")
}

fn wait_for(path: &Path, within: Duration) {
    let deadline = Instant::now() + within;
    while !path.exists() {
        assert!(Instant::now() < deadline, "{} never appeared", path.display());
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn wait_exit(child: &mut Child, within: Duration) -> ExitStatus {
    let deadline = Instant::now() + within;
    loop {
        if let Some(status) = child.try_wait().expect("the CLI is waited on") {
            return status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the CLI did not exit within {within:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// SIGTERM to the CLI alone, as a supervisor sends it: nothing else gets a signal.
fn terminate(child: &Child) {
    let status = Command::new("kill").args(["-TERM", &child.id().to_string()]).status().expect("kill runs");
    assert!(status.success());
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn an_app_without_rust_crates_never_runs_cargo() {
    let dir = scratch("plain");
    let entry = app(dir.path(), "{}\n");
    let bin = fake_toolchain(dir.path());
    let output = compositions(&entry, &bin, dir.path()).output().expect("the CLI runs");
    assert!(output.status.success(), "{}", text(&output));
    assert!(!dir.path().join("cargo.log").exists());
    assert!(!dir.path().join("app").join(".supermotion").exists());
}

#[test]
fn a_rust_app_builds_its_runner_and_the_command_runs_in_it() {
    let dir = scratch("runner");
    let entry = app(dir.path(), "{\"rust\": \"native\"}\n");
    let bin = fake_toolchain(dir.path());
    let output = compositions(&entry, &bin, dir.path()).env("NSH_FAKE_EXIT", "7").output().expect("the CLI runs");
    // The runner's status is the command's status.
    assert_eq!(output.status.code(), Some(7), "{}", text(&output));
    assert!(text(&output).contains("building the app's Rust crates ..."), "{}", text(&output));

    let runner = std::fs::canonicalize(dir.path().join("app")).unwrap().join(".supermotion").join("runner");
    let cargo = std::fs::read_to_string(dir.path().join("cargo.log")).unwrap();
    assert!(cargo.contains("args: build --release --message-format=json-render-diagnostics\n"), "{cargo}");
    assert!(cargo.contains(&format!("target: {}\n", runner.join("target").display())), "{cargo}");
    assert!(cargo.lines().any(|line| line.starts_with("cwd: ") && line.ends_with(".supermotion/runner")), "{cargo}");

    let manifest = std::fs::read_to_string(runner.join("Cargo.toml")).unwrap();
    assert!(
        manifest.contains("\"app_native_crate\" = { package = \"native-crate\", path = \"../../native\" }"),
        "{manifest}"
    );
    assert!(manifest.contains("supermotion = { path = \""), "{manifest}");
    assert!(manifest.contains("features = [\"declarations\"] }"), "{manifest}");
    let parsed: toml::Table = toml::from_str(&manifest).expect("the manifest parses");
    let dependencies = parsed["dependencies"].as_table().expect("the dependencies");
    assert!(!dependencies.contains_key("nsh-core"), "{manifest}");
    assert!(!parsed.contains_key("patch"), "a checkout that pins NSH from crates.io patches nothing: {manifest}");
    // why: the NSH pins reach the runner only through supermotion, so the test follows that path to the checkout's manifest.
    let motion =
        std::fs::canonicalize(runner.join(dependencies["supermotion"]["path"].as_str().expect("the path"))).unwrap();
    assert_eq!(motion, std::fs::canonicalize(env!("CARGO_MANIFEST_DIR")).unwrap());
    let workspace: toml::Table =
        toml::from_str(&std::fs::read_to_string(motion.join("../..").join("Cargo.toml")).unwrap()).unwrap();
    let core = &workspace["workspace"]["dependencies"]["nsh-core"];
    assert!(core["version"].as_str().is_some_and(|version| version.starts_with('=')), "an exact pin: {workspace}");
    assert!(core.get("git").is_none(), "{workspace}");
    let main = std::fs::read_to_string(runner.join("src").join("main.rs")).unwrap();
    assert!(main.contains(".with_ui_set(app_native_crate::__nsh_native_module())"), "{main}");

    // The runner got the same arguments, and knows it is the runner.
    let log = std::fs::read_to_string(dir.path().join("runner.log")).unwrap();
    assert_eq!(log, format!("args: compositions {}\nrunner: 1\n", entry.display()));
}

#[test]
fn a_failed_build_shows_cargos_output_and_exits_1() {
    let dir = scratch("failed");
    let entry = app(dir.path(), "{\"rust\": \"native\"}\n");
    let bin = fake_toolchain(dir.path());
    let output = compositions(&entry, &bin, dir.path()).env("NSH_FAKE_FAIL", "1").output().expect("the CLI runs");
    assert_eq!(output.status.code(), Some(1), "{}", text(&output));
    let stderr = text(&output);
    assert!(stderr.contains("error[E0000]: fake compile error"), "{stderr}");
    assert!(stderr.contains("building the app's Rust crates failed"), "{stderr}");
    assert!(!dir.path().join("runner.log").exists());
}

#[test]
fn a_missing_cargo_is_a_clear_error() {
    let dir = scratch("no-cargo");
    let entry = app(dir.path(), "{\"rust\": \"native\"}\n");
    let empty = dir.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let output = compositions(&entry, &empty, dir.path()).output().expect("the CLI runs");
    assert_eq!(output.status.code(), Some(1), "{}", text(&output));
    assert!(text(&output).contains("cargo was not found on PATH"), "{}", text(&output));
    assert!(!dir.path().join("runner.log").exists());
}

#[test]
fn a_target_directory_the_user_set_is_kept() {
    let dir = scratch("target");
    let entry = app(dir.path(), "{\"rust\": \"native\"}\n");
    let bin = fake_toolchain(dir.path());
    let shared = dir.path().join("shared-target");
    let output =
        compositions(&entry, &bin, dir.path()).env("CARGO_TARGET_DIR", &shared).output().expect("the CLI runs");
    assert!(output.status.success(), "{}", text(&output));
    let cargo = std::fs::read_to_string(dir.path().join("cargo.log")).unwrap();
    assert!(cargo.contains(&format!("target: {}\n", shared.display())), "{cargo}");
}

#[test]
fn a_runner_does_not_build_another_runner() {
    let dir = scratch("recursion");
    let entry = app(dir.path(), "{\"rust\": \"native\"}\n");
    let bin = fake_toolchain(dir.path());
    let output = compositions(&entry, &bin, dir.path()).env("SUPERMOTION_RUNNER", "1").output().expect("the CLI runs");
    // The entry imports nothing of the crate, so the command itself runs and lists its compositions here.
    assert!(output.status.success(), "{}", text(&output));
    assert!(!dir.path().join("cargo.log").exists());
    assert!(!dir.path().join("app").join(".supermotion").exists());
}

#[test]
fn a_set_supermotion_path_that_is_no_checkout_fails_before_cargo() {
    let dir = scratch("checkout");
    let entry = app(dir.path(), "{\"rust\": \"native\"}\n");
    let bin = fake_toolchain(dir.path());
    let output = compositions(&entry, &bin, dir.path())
        .env("SUPERMOTION_PATH", dir.path().join("not-a-checkout"))
        .output()
        .expect("the CLI runs");
    assert_eq!(output.status.code(), Some(1), "{}", text(&output));
    assert!(text(&output).contains("SUPERMOTION_PATH is"), "{}", text(&output));
    assert!(!dir.path().join("cargo.log").exists());
}

#[test]
fn a_byte_order_mark_or_utf16_in_nsh_json_still_names_the_crates() {
    let json = "{\"rust\": \"native\"}\n";
    let utf16: Vec<u8> = json.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let encodings = [
        ("utf8-bom", [&[0xEF, 0xBB, 0xBF][..], json.as_bytes()].concat()),
        ("utf16", [&[0xFF, 0xFE][..], &utf16[..]].concat()),
    ];
    for (label, bytes) in encodings {
        let dir = scratch(label);
        let entry = app(dir.path(), "{}\n");
        std::fs::write(dir.path().join("app").join("nsh.json"), bytes).unwrap();
        let bin = fake_toolchain(dir.path());
        let output = compositions(&entry, &bin, dir.path()).env("NSH_FAKE_EXIT", "3").output().expect("the CLI runs");
        assert_eq!(output.status.code(), Some(3), "{label}: {}", text(&output));
        assert!(dir.path().join("runner.log").exists(), "{label}");
    }
}

#[test]
fn the_same_crate_listed_twice_is_reported_before_cargo_runs() {
    let dir = scratch("twice");
    let entry = app(dir.path(), "{\"rust\": [\"native\", \"./native\"]}\n");
    let bin = fake_toolchain(dir.path());
    let output = compositions(&entry, &bin, dir.path()).output().expect("the CLI runs");
    assert_eq!(output.status.code(), Some(1), "{}", text(&output));
    assert!(text(&output).contains("lists the crate"), "{}", text(&output));
    assert!(text(&output).contains("twice"), "{}", text(&output));
    assert!(!dir.path().join("cargo.log").exists());
}

#[test]
fn a_new_runner_starts_with_the_checkouts_lock() {
    let dir = scratch("lock");
    let entry = app(dir.path(), "{\"rust\": \"native\"}\n");
    let bin = fake_toolchain(dir.path());
    let output = compositions(&entry, &bin, dir.path()).output().expect("the CLI runs");
    assert!(output.status.success(), "{}", text(&output));
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("Cargo.lock");
    let runner = std::fs::canonicalize(dir.path().join("app")).unwrap().join(".supermotion").join("runner");
    assert_eq!(std::fs::read(runner.join("Cargo.lock")).unwrap(), std::fs::read(checkout).unwrap());
}

#[test]
fn the_preview_window_of_a_rust_app_runs_in_the_runner() {
    let dir = scratch("preview-runner");
    let entry = app(dir.path(), "{\"rust\": \"native\"}\n");
    let bin = fake_toolchain(dir.path());
    let output = cli(dir.path(), &bin).arg("preview").arg(&entry).output().expect("the CLI runs");
    assert!(output.status.success(), "{}", text(&output));
    let log = std::fs::read_to_string(dir.path().join("runner.log")).unwrap();
    assert_eq!(log, format!("args: preview {}\nrunner: 1\n", entry.display()));
}

#[test]
fn the_window_starts_nsh_on_the_entry_in_the_runner() {
    let dir = scratch("window");
    let entry = app(dir.path(), "{}\n");
    let nsh = dir.path().join("nsh");
    script(
        &nsh,
        "echo \"args: $*\" > \"$NSH_FAKE_NSH_LOG\"\necho \"runner: ${SUPERMOTION_RUNNER-unset}\" >> \"$NSH_FAKE_NSH_LOG\"\n",
    );
    let output = Command::new(binary())
        .arg("preview")
        .arg(&entry)
        .env("NSH", &nsh)
        .env("NSH_FAKE_NSH_LOG", dir.path().join("nsh.log"))
        .env("SUPERMOTION_RUNNER", "1")
        .output()
        .expect("the CLI runs");
    assert!(output.status.success(), "{}", text(&output));
    let log = std::fs::read_to_string(dir.path().join("nsh.log")).unwrap();
    assert!(log.starts_with("args: run "), "{log}");
    assert!(log.contains("--window-size"), "{log}");
    // The window is nsh's, not the runner's: the runner's marker does not reach it.
    assert!(log.contains("runner: unset"), "{log}");
}

#[test]
fn a_sigterm_to_the_parent_ends_a_runner_that_traps_int() {
    let dir = scratch("sigterm-trap");
    let entry = app(dir.path(), "{\"rust\": \"native\"}\n");
    let bin = signalled_runner(
        dir.path(),
        "trap 'echo got-int > \"$NSH_FAKE_INT\"; exit 7' INT\necho started > \"$NSH_FAKE_RUNNER_LOG\"\nwhile :; do sleep 0.1; done\n",
    );
    let mut child = spawn_cli(dir.path(), &bin, &["compositions", entry.to_str().unwrap()]);
    wait_for(&dir.path().join("runner.log"), Duration::from_secs(20));
    terminate(&child);
    let status = wait_exit(&mut child, Duration::from_secs(15));
    // The runner got SIGINT after its grace period, and its own exit status is the command's.
    assert_eq!(status.code(), Some(7));
    assert!(dir.path().join("int.log").exists());
}

#[test]
fn a_runner_that_ignores_int_is_killed_after_the_grace_periods() {
    let dir = scratch("sigterm-ignore");
    let entry = app(dir.path(), "{\"rust\": \"native\"}\n");
    let bin = signalled_runner(
        dir.path(),
        "trap '' INT\necho started > \"$NSH_FAKE_RUNNER_LOG\"\nwhile :; do sleep 0.1; done\n",
    );
    let mut child = spawn_cli(dir.path(), &bin, &["compositions", entry.to_str().unwrap()]);
    wait_for(&dir.path().join("runner.log"), Duration::from_secs(20));
    terminate(&child);
    let status = wait_exit(&mut child, Duration::from_secs(30));
    assert_eq!(status.code(), Some(130));
}

#[test]
fn a_sigterm_during_the_build_ends_cargo_and_exits_130() {
    let dir = scratch("sigterm-build");
    let entry = app(dir.path(), "{\"rust\": \"native\"}\n");
    let bin = fake_toolchain(dir.path());
    // cargo ignores SIGINT and becomes sleep, so only the kill after the grace periods ends it.
    script(&bin.join("cargo"), "trap '' INT\necho started > \"$NSH_FAKE_CARGO_LOG\"\nexec sleep 100\n");
    let mut child = spawn_cli(dir.path(), &bin, &["compositions", entry.to_str().unwrap()]);
    wait_for(&dir.path().join("cargo.log"), Duration::from_secs(20));
    terminate(&child);
    let status = wait_exit(&mut child, Duration::from_secs(30));
    assert_eq!(status.code(), Some(130));
    assert!(!dir.path().join("runner.log").exists());
}

#[test]
fn the_state_directory_is_git_ignored_as_a_whole() {
    let dir = scratch("gitignore");
    let entry = app(dir.path(), "{\"rust\": \"native\"}\n");
    let bin = fake_toolchain(dir.path());
    let output = compositions(&entry, &bin, dir.path()).output().expect("the CLI runs");
    assert!(output.status.success(), "{}", text(&output));
    let ignore = dir.path().join("app").join(".supermotion").join(".gitignore");
    assert_eq!(std::fs::read_to_string(ignore).unwrap(), "*\n");
}

#[test]
fn an_ignore_file_the_user_wrote_is_kept() {
    let dir = scratch("gitignore-kept");
    let entry = app(dir.path(), "{\"rust\": \"native\"}\n");
    let state = dir.path().join("app").join(".supermotion");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(state.join(".gitignore"), "custom\n").unwrap();
    let bin = fake_toolchain(dir.path());
    let output = compositions(&entry, &bin, dir.path()).output().expect("the CLI runs");
    assert!(output.status.success(), "{}", text(&output));
    assert_eq!(std::fs::read_to_string(state.join(".gitignore")).unwrap(), "custom\n");
}
