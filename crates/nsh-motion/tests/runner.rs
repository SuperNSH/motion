//! The runner an app with Rust crates is built into: what makes it, what cargo is run with, and how the arguments
//! and the exit status reach the command. cargo and the runner are fakes on PATH, so nothing is compiled. Unix only:
//! the fakes are shell scripts.

#![cfg(unix)]

use std::{
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const COMPOSITION: &str = r##"import { mount } from "nsh";
import { AbsoluteFill, Composition } from "nsh-motion";

function Scene() {
  return <AbsoluteFill style={{ backgroundColor: "#101820" }} />;
}

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={10} component={Scene} />);
"##;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_nsh-motion")
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("nsh-motion-runner-{name}-")).tempdir().expect("a temp dir")
}

fn script(path: &Path, body: &str) {
    std::fs::write(path, format!("#!/bin/sh\n{body}")).unwrap();
    let mut permissions = std::fs::metadata(path).unwrap().permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(path, permissions).unwrap();
}

/// A PATH directory with a fake cargo, and the runner that cargo reports. cargo logs its arguments, target
/// directory and working directory to `$NSH_FAKE_CARGO_LOG`, and fails when `$NSH_FAKE_FAIL` is set. The runner
/// logs its arguments and `$NSH_MOTION_RUNNER` to `$NSH_FAKE_RUNNER_LOG` and exits with `$NSH_FAKE_EXIT`.
fn fake_toolchain(dir: &Path) -> PathBuf {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let runner = dir.join("runner");
    script(
        &runner,
        "echo \"args: $*\" > \"$NSH_FAKE_RUNNER_LOG\"\n\
         echo \"runner: ${NSH_MOTION_RUNNER-unset}\" >> \"$NSH_FAKE_RUNNER_LOG\"\n\
         exit \"${NSH_FAKE_EXIT:-0}\"\n",
    );
    script(
        &bin.join("cargo"),
        &format!(
            "{{\n  echo \"args: $*\"\n  echo \"target: ${{CARGO_TARGET_DIR-unset}}\"\n  echo \"cwd: $(pwd)\"\n}} >> \"$NSH_FAKE_CARGO_LOG\"\n\
             if [ -n \"${{NSH_FAKE_FAIL-}}\" ]; then\n  echo \"error[E0000]: fake compile error\" >&2\n  exit 101\nfi\n\
             printf '%s\\n' '{{\"reason\":\"compiler-artifact\",\"target\":{{\"kind\":[\"bin\"],\"name\":\"nsh-motion-runner\"}},\"executable\":\"{}\"}}'\n",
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

/// Runs `nsh-motion compositions <entry>` with the fake toolchain first on PATH.
fn compositions(entry: &Path, bin: &Path, dir: &Path) -> Command {
    let mut command = Command::new(binary());
    command
        .arg("compositions")
        .arg(entry)
        .env("PATH", bin)
        .env("NSH_FAKE_CARGO_LOG", dir.join("cargo.log"))
        .env("NSH_FAKE_RUNNER_LOG", dir.join("runner.log"))
        .env_remove("NSH_MOTION_RUNNER")
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("NSH_MOTION_PATH");
    command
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
    assert!(!dir.path().join("app").join(".nsh-motion").exists());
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

    let runner = std::fs::canonicalize(dir.path().join("app")).unwrap().join(".nsh-motion").join("runner");
    let cargo = std::fs::read_to_string(dir.path().join("cargo.log")).unwrap();
    assert!(cargo.contains("args: build --release --message-format=json-render-diagnostics\n"), "{cargo}");
    assert!(cargo.contains(&format!("target: {}\n", runner.join("target").display())), "{cargo}");
    assert!(cargo.lines().any(|line| line.starts_with("cwd: ") && line.ends_with(".nsh-motion/runner")), "{cargo}");

    let manifest = std::fs::read_to_string(runner.join("Cargo.toml")).unwrap();
    assert!(
        manifest.contains("app_native_crate = { package = \"native-crate\", path = \"../../native\" }"),
        "{manifest}"
    );
    assert!(manifest.contains("nsh-motion = { path = \""), "{manifest}");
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
    let output = compositions(&entry, &bin, dir.path()).env("NSH_MOTION_RUNNER", "1").output().expect("the CLI runs");
    // The entry imports nothing of the crate, so the command itself runs and lists its compositions here.
    assert!(output.status.success(), "{}", text(&output));
    assert!(!dir.path().join("cargo.log").exists());
    assert!(!dir.path().join("app").join(".nsh-motion").exists());
}

#[test]
fn a_set_nsh_motion_path_that_is_no_checkout_fails_before_cargo() {
    let dir = scratch("checkout");
    let entry = app(dir.path(), "{\"rust\": \"native\"}\n");
    let bin = fake_toolchain(dir.path());
    let output = compositions(&entry, &bin, dir.path())
        .env("NSH_MOTION_PATH", dir.path().join("not-a-checkout"))
        .output()
        .expect("the CLI runs");
    assert_eq!(output.status.code(), Some(1), "{}", text(&output));
    assert!(text(&output).contains("NSH_MOTION_PATH is"), "{}", text(&output));
    assert!(!dir.path().join("cargo.log").exists());
}
