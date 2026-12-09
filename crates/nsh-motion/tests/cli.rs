//! The CLI's failure contract: a dead encoder or an unwritable output path
//! fails fast with a typed code instead of hanging the pipeline. Every run has
//! a hard timeout so a regression fails the test rather than blocking forever.

use std::{
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(10);

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_nsh-motion")
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("nsh-motion-cli-{name}-")).tempdir().expect("a temp dir")
}

fn write_composition(dir: &Path) -> PathBuf {
    let entry = dir.join("video.tsx");
    std::fs::write(
        &entry,
        r##"import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "nsh-motion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#101820" }}>
      <Text style={{ color: "#ffffff" }}>{`frame ${frame()}`}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={10000} component={Scene} />);
"##,
    )
    .unwrap();
    entry
}

fn run(command: &mut Command) -> Output {
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("the CLI starts");
    let deadline = Instant::now() + TIMEOUT;
    loop {
        match child.try_wait().expect("the CLI is waited on") {
            Some(_) => return child.wait_with_output().expect("the CLI output"),
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let output = child.wait_with_output().expect("the CLI output");
                panic!("the CLI did not exit within {TIMEOUT:?}; stderr: {}", String::from_utf8_lossy(&output.stderr));
            }
            None => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

#[test]
fn an_ffmpeg_that_exits_immediately_fails_the_render() {
    let dir = scratch("ffmpeg-exits");
    let entry = write_composition(dir.path());
    let fake = dir.path().join("false-ffmpeg");
    std::fs::write(&fake, "#!/bin/sh\nexit 1\n").unwrap();
    let mut permissions = std::fs::metadata(&fake).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
    std::fs::set_permissions(&fake, permissions).unwrap();

    let output = run(Command::new(binary())
        .arg("render")
        .arg(&entry)
        .arg("-o")
        .arg(dir.path().join("out.mp4"))
        .args(["--hardware", "software"])
        .env("FFMPEG", &fake));
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("ERR_MEDIA_FFMPEG_FAILED"), "{stderr}");
}

#[test]
fn a_missing_output_parent_fails_instead_of_hanging() {
    let dir = scratch("missing-parent");
    let entry = write_composition(dir.path());
    let output = run(Command::new(binary())
        .arg("render")
        .arg(&entry)
        .arg("-o")
        .arg(dir.path().join("missing").join("out.mp4"))
        .args(["--hardware", "software"]));
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("ERR_MEDIA_FFMPEG_FAILED"), "{stderr}");
}

#[test]
fn progress_prints_one_line_per_written_frame() {
    let dir = scratch("progress");
    let entry = write_composition(dir.path());
    let output = run(Command::new(binary())
        .arg("frames")
        .arg(&entry)
        .arg("-o")
        .arg(dir.path().join("frames"))
        .args(["--frames", "0-2"]));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let stderr = String::from_utf8_lossy(&output.stderr);
    let lines: Vec<&str> = stderr.lines().filter(|line| line.starts_with("frame ")).collect();
    assert_eq!(lines, ["frame 1/3", "frame 2/3", "frame 3/3"], "{stderr}");
}

#[test]
fn an_out_of_range_concurrency_is_rejected() {
    let dir = scratch("concurrency");
    let entry = write_composition(dir.path());
    for value in ["0", "257", "18446744073709551615"] {
        let output = run(Command::new(binary())
            .arg("render")
            .arg(&entry)
            .arg("-o")
            .arg(dir.path().join(format!("out-{value}.mp4")))
            .args(["--concurrency", value, "--hardware", "software"]));
        assert_eq!(output.status.code(), Some(1), "{value}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("ERR_MOTION_INVALID"), "{value}: {stderr}");
        assert!(stderr.contains("concurrency"), "{value}: {stderr}");
    }
}
