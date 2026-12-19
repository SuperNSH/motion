use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};
#[cfg(unix)]
use std::{
    io::{BufRead, BufReader},
    os::unix::process::CommandExt,
    process::{Child, ExitStatus},
    sync::mpsc,
};

// why: a loaded CI machine can take many seconds to start a render.
const TIMEOUT: Duration = Duration::from_secs(60);

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_supermotion")
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("supermotion-cli-{name}-")).tempdir().expect("a temp dir")
}

fn without_nsh<'a>(command: &'a mut Command, home: &Path) -> &'a mut Command {
    command.env_remove("NSH").env("PATH", home).env(if cfg!(windows) { "USERPROFILE" } else { "HOME" }, home)
}

fn write_composition(dir: &Path, width: u32, height: u32) -> PathBuf {
    let entry = dir.join("video.tsx");
    std::fs::write(
        &entry,
        format!(
            r##"import {{ mount, Text }} from "nsh";
import {{ AbsoluteFill, Composition, useCurrentFrame }} from "supermotion";

function Scene() {{
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{{{ backgroundColor: "#101820" }}}}>
      <Text style={{{{ color: "#ffffff" }}}}>{{`frame ${{frame()}}`}}</Text>
    </AbsoluteFill>
  );
}}

mount(() => <Composition id="main" width={{{width}}} height={{{height}}} fps={{30}} durationInFrames={{10000}} component={{Scene}} />);
"##
        ),
    )
    .unwrap();
    entry
}

#[cfg(unix)]
fn exiting_ffmpeg(dir: &Path) -> PathBuf {
    let fake = dir.join("false-ffmpeg");
    std::fs::write(&fake, "#!/bin/sh\nexit 1\n").unwrap();
    make_executable(&fake);
    fake
}

#[cfg(windows)]
fn exiting_ffmpeg(dir: &Path) -> PathBuf {
    let fake = dir.join("false-ffmpeg.bat");
    std::fs::write(&fake, "@exit /b 1\r\n").unwrap();
    fake
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    let mut permissions = std::fs::metadata(path).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
    std::fs::set_permissions(path, permissions).unwrap();
}

#[cfg(unix)]
fn recording_ffmpeg(dir: &Path) -> PathBuf {
    let fake = dir.join("recording-ffmpeg");
    std::fs::write(
        &fake,
        "#!/bin/sh\ntrap 'echo got-int >> \"$NSH_FAKE_LOG\"' INT\necho $$ > \"$NSH_FAKE_PIDFILE\"\nfor last; do :; done\n: > \"$last\"\ncat > /dev/null\n",
    )
    .unwrap();
    make_executable(&fake);
    fake
}

// why: exec makes sleep the script's own process, so the pid file names the process holding the pipe.
#[cfg(unix)]
fn stalled_ffmpeg(dir: &Path) -> PathBuf {
    let fake = dir.join("stalled-ffmpeg");
    std::fs::write(
        &fake,
        "#!/bin/sh\necho $$ > \"$NSH_FAKE_PIDFILE\"\nfor last; do :; done\n: > \"$last\"\nexec sleep 100\n",
    )
    .unwrap();
    make_executable(&fake);
    fake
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

#[cfg(unix)]
fn wait_for_exit(child: &mut Child, within: Duration) -> ExitStatus {
    let deadline = Instant::now() + within;
    loop {
        if let Some(status) = child.try_wait().expect("the CLI is waited on") {
            return status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            panic!("the CLI did not exit within {within:?}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
fn partial_files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.file_name().is_some_and(|name| name.to_string_lossy().contains(".partial")))
        .collect()
}

#[cfg(unix)]
fn assert_process_gone(pid_file: &Path) {
    let pid = std::fs::read_to_string(pid_file).expect("ffmpeg started").trim().to_owned();
    let alive = Command::new("kill").args(["-0", &pid]).status().expect("kill runs");
    assert!(!alive.success(), "ffmpeg {pid} outlived the CLI");
}

#[cfg(unix)]
struct Interrupted {
    status: ExitStatus,
    stderr: String,
    dir: tempfile::TempDir,
    output: PathBuf,
    pid_file: PathBuf,
    signal_log: PathBuf,
}

#[cfg(unix)]
fn interrupt_render(signal: &str, group: bool) -> Interrupted {
    let dir = scratch("interrupt");
    let entry = write_composition(dir.path(), 320, 180);
    let fake = recording_ffmpeg(dir.path());
    let output = dir.path().join("out.mp4");
    std::fs::write(&output, b"previous").unwrap();
    let pid_file = dir.path().join("ffmpeg.pid");
    let signal_log = dir.path().join("signals.log");

    let mut command = Command::new(binary());
    command
        .arg("render")
        .arg(&entry)
        .arg("-o")
        .arg(&output)
        .args(["--hardware", "software"])
        .env("FFMPEG", &fake)
        .env("NSH_FAKE_PIDFILE", &pid_file)
        .env("NSH_FAKE_LOG", &signal_log)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if group {
        command.process_group(0);
    }
    let mut child = command.spawn().expect("the CLI starts");
    let stderr = child.stderr.take().expect("piped stderr");
    let (lines_sender, lines) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut all = String::new();
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            all.push_str(&line);
            all.push('\n');
            let _ = lines_sender.send(line);
        }
        all
    });
    loop {
        let line = lines.recv_timeout(TIMEOUT).expect("a progress line before the timeout");
        if line.starts_with("frame ") {
            break;
        }
    }
    let target = if group { format!("-{}", child.id()) } else { child.id().to_string() };
    let sent = Command::new("kill").arg(format!("-{signal}")).arg("--").arg(target).status().expect("kill runs");
    assert!(sent.success());
    let status = wait_for_exit(&mut child, TIMEOUT);
    let stderr = reader.join().expect("the stderr reader");
    Interrupted { status, stderr, dir, output, pid_file, signal_log }
}

#[cfg(unix)]
fn assert_stopped_cleanly(run: &Interrupted) {
    assert_eq!(run.status.code(), Some(130), "{}", run.stderr);
    assert!(run.stderr.lines().any(|line| line == "interrupted"), "{}", run.stderr);
    assert_eq!(std::fs::read(&run.output).unwrap(), b"previous", "the previous output is untouched");
    assert!(partial_files(run.dir.path()).is_empty(), "the partial video is removed");
    assert_process_gone(&run.pid_file);
}

#[test]
fn an_ffmpeg_that_exits_immediately_fails_the_render() {
    let dir = scratch("ffmpeg-exits");
    let entry = write_composition(dir.path(), 320, 180);
    let fake = exiting_ffmpeg(dir.path());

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

#[cfg(unix)]
#[test]
fn a_failing_encoder_leaves_no_partial_video() {
    let dir = scratch("failing-encoder");
    let entry = write_composition(dir.path(), 320, 180);
    let fake = dir.path().join("failing-ffmpeg");
    std::fs::write(&fake, "#!/bin/sh\nfor last; do :; done\n: > \"$last\"\nexit 1\n").unwrap();
    make_executable(&fake);
    let output_path = dir.path().join("out.mp4");

    let output = run(Command::new(binary())
        .arg("render")
        .arg(&entry)
        .arg("-o")
        .arg(&output_path)
        .args(["--hardware", "software"])
        .env("FFMPEG", &fake));
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("ERR_MEDIA_FFMPEG_FAILED"), "{stderr}");
    assert!(!output_path.exists(), "no video under the final name");
    assert!(partial_files(dir.path()).is_empty(), "the partial video is removed");
}

#[cfg(unix)]
#[test]
fn an_interrupt_stops_the_render_and_removes_the_partial_video() {
    let run = interrupt_render("INT", false);
    assert_stopped_cleanly(&run);
    assert!(run.stderr.contains("interrupting (press Ctrl-C again to exit now)"), "{}", run.stderr);
    assert!(!run.signal_log.exists(), "only the CLI was signalled");
}

#[cfg(unix)]
#[test]
fn a_sigterm_stops_the_render_the_same_way() {
    let run = interrupt_render("TERM", false);
    assert_stopped_cleanly(&run);
}

// why: a terminal's Ctrl-C reaches every process in the foreground group.
#[cfg(unix)]
#[test]
fn an_interrupt_to_the_whole_group_does_not_reach_ffmpeg() {
    let run = interrupt_render("INT", true);
    assert_stopped_cleanly(&run);
    assert!(!run.signal_log.exists(), "ffmpeg received the group's SIGINT");
}

#[cfg(unix)]
#[test]
fn a_stalled_ffmpeg_is_killed_and_the_interrupt_still_ends_the_render() {
    let dir = scratch("stalled");
    let entry = write_composition(dir.path(), 1920, 1080);
    let fake = stalled_ffmpeg(dir.path());
    let pid_file = dir.path().join("ffmpeg.pid");
    let output = dir.path().join("out.mp4");
    std::fs::write(&output, b"previous").unwrap();

    let mut child = Command::new(binary())
        .arg("render")
        .arg(&entry)
        .arg("-o")
        .arg(&output)
        .args(["--hardware", "software"])
        .env("FFMPEG", &fake)
        .env("NSH_FAKE_PIDFILE", &pid_file)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the CLI starts");
    let stderr = child.stderr.take().expect("piped stderr");
    let (lines_sender, lines) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut all = String::new();
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            all.push_str(&line);
            all.push('\n');
            let _ = lines_sender.send(line);
        }
        all
    });
    loop {
        let line = lines.recv_timeout(TIMEOUT).expect("a progress line before the timeout");
        if line.starts_with("frame ") {
            break;
        }
    }
    let started = Instant::now();
    let sent = Command::new("kill").arg("-INT").arg(child.id().to_string()).status().expect("kill runs");
    assert!(sent.success());
    let status = wait_for_exit(&mut child, TIMEOUT);
    let stderr = reader.join().expect("the stderr reader");
    assert!(started.elapsed() >= Duration::from_secs(4), "the stall ended after {:?}", started.elapsed());

    assert_eq!(status.code(), Some(130), "{stderr}");
    assert!(stderr.lines().any(|line| line == "interrupted"), "{stderr}");
    assert_eq!(std::fs::read(&output).unwrap(), b"previous", "the previous output is untouched");
    assert!(partial_files(dir.path()).is_empty(), "the partial video is removed");
    assert_process_gone(&pid_file);
}

#[cfg(unix)]
#[test]
fn a_hangup_with_a_closed_terminal_still_stops_the_render() {
    let dir = scratch("hangup");
    let entry = write_composition(dir.path(), 320, 180);
    let fake = recording_ffmpeg(dir.path());
    let output = dir.path().join("out.mp4");
    std::fs::write(&output, b"previous").unwrap();
    let pid_file = dir.path().join("ffmpeg.pid");

    let mut child = Command::new(binary())
        .arg("render")
        .arg(&entry)
        .arg("-o")
        .arg(&output)
        .args(["--hardware", "software"])
        .env("FFMPEG", &fake)
        .env("NSH_FAKE_PIDFILE", &pid_file)
        .env("NSH_FAKE_LOG", dir.path().join("signals.log"))
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the CLI starts");
    let mut stderr = BufReader::new(child.stderr.take().expect("piped stderr"));
    let mut line = String::new();
    loop {
        line.clear();
        assert!(stderr.read_line(&mut line).expect("a line of stderr") > 0, "the CLI ended before its first frame");
        if line.starts_with("frame ") {
            break;
        }
    }
    drop(stderr);
    let sent = Command::new("kill").arg("-HUP").arg(child.id().to_string()).status().expect("kill runs");
    assert!(sent.success());
    let status = wait_for_exit(&mut child, TIMEOUT);

    assert_eq!(status.code(), Some(130), "the hang-up cancels the render");
    assert_eq!(std::fs::read(&output).unwrap(), b"previous", "the previous output is untouched");
    assert!(partial_files(dir.path()).is_empty(), "the partial video is removed");
    assert_process_gone(&pid_file);
}

#[test]
fn a_missing_output_parent_fails_instead_of_hanging() {
    let dir = scratch("missing-parent");
    let entry = write_composition(dir.path(), 320, 180);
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
    let entry = write_composition(dir.path(), 320, 180);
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
    let entry = write_composition(dir.path(), 320, 180);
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

#[test]
fn frames_jpeg_prints_the_jpeg_format_and_writes_jpg_files() {
    let dir = scratch("frames-jpeg");
    let entry = write_composition(dir.path(), 320, 180);
    let out = dir.path().join("frames");
    let output = run(Command::new(binary())
        .arg("frames")
        .arg(&entry)
        .arg("-o")
        .arg(&out)
        .args(["--format", "jpeg", "--frames", "0-1", "--quiet"]));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("2 JPEG frames"), "{stdout}");
    assert!(out.join("frame-00000.jpg").is_file() && out.join("frame-00001.jpg").is_file());
    assert!(!out.join("frame-00000.png").exists());
}

#[test]
fn shutter_without_motion_blur_is_a_usage_error() {
    let dir = scratch("usage-shutter");
    let entry = write_composition(dir.path(), 320, 180);
    let output = run(Command::new(binary())
        .arg("render")
        .arg(&entry)
        .arg("-o")
        .arg(dir.path().join("out.mp4"))
        .args(["--shutter", "90"]));
    assert_eq!(output.status.code(), Some(2), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--motion-blur"));
}

#[test]
fn motion_blur_above_64_samples_is_a_usage_error() {
    let dir = scratch("usage-blur");
    let entry = write_composition(dir.path(), 320, 180);
    let output = run(Command::new(binary())
        .arg("render")
        .arg(&entry)
        .arg("-o")
        .arg(dir.path().join("out.mp4"))
        .args(["--motion-blur", "65"]));
    assert_eq!(output.status.code(), Some(2), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stderr).contains("1..=64"));
}

#[test]
fn a_jpeg_quality_of_zero_is_a_usage_error() {
    let dir = scratch("usage-quality");
    let entry = write_composition(dir.path(), 320, 180);
    let output = run(Command::new(binary()).arg("frames").arg(&entry).arg("-o").arg(dir.path().join("frames")).args([
        "--format",
        "jpeg",
        "--quality",
        "0",
    ]));
    assert_eq!(output.status.code(), Some(2), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stderr).contains("1..=100"));
}

#[test]
fn still_writes_a_jpeg_for_an_upper_case_jpg_extension() {
    let dir = scratch("still-upper");
    let entry = write_composition(dir.path(), 320, 180);
    let out = dir.path().join("poster.JPG");
    let output = run(Command::new(binary()).arg("still").arg(&entry).arg("-o").arg(&out));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let bytes = std::fs::read(&out).expect("the still");
    assert_eq!(&bytes[..2], &[0xff, 0xd8], "a JPEG starts with its SOI marker");
}

fn write_label_composition(dir: &Path) -> PathBuf {
    let entry = dir.join("label.tsx");
    std::fs::write(
        &entry,
        r##"import { mount, Text } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene(props: { label: string }) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#101820" }}>
      <Text style={{ color: "#ffffff" }}>{props.label}</Text>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="main" width={320} height={180} fps={30} durationInFrames={10} defaultProps={{ label: "default" }} component={Scene} />
));
"##,
    )
    .unwrap();
    entry
}

fn write_image_composition(dir: &Path, image: &str) -> PathBuf {
    let entry = dir.join("image.tsx");
    std::fs::write(
        &entry,
        format!(
            r##"import {{ mount, Image }} from "nsh";
import {{ AbsoluteFill, Composition }} from "supermotion";

function Scene() {{
  return (
    <AbsoluteFill style={{{{ backgroundColor: "#101820" }}}}>
      {image}
    </AbsoluteFill>
  );
}}

mount(() => <Composition id="main" width={{320}} height={{180}} fps={{30}} durationInFrames={{10}} component={{Scene}} />);
"##
        ),
    )
    .unwrap();
    entry
}

#[test]
fn still_refuses_an_extension_it_cannot_write_and_writes_no_file() {
    let dir = scratch("still-refused");
    let entry = write_composition(dir.path(), 320, 180);
    for name in ["poster.bmp", "poster"] {
        let out = dir.path().join(name);
        let output = run(Command::new(binary()).arg("still").arg(&entry).arg("-o").arg(&out));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{name}: {stderr}");
        assert!(
            stderr.contains(&format!("a still is written as .png, .jpg, .jpeg or .webp; got {}", out.display())),
            "{stderr}"
        );
        assert!(!out.exists(), "{name}");
    }
}

#[test]
fn still_takes_png_and_jpeg_in_any_letter_case() {
    let dir = scratch("still-case");
    let entry = write_composition(dir.path(), 320, 180);
    let png = dir.path().join("poster.PNG");
    let output = run(Command::new(binary()).arg("still").arg(&entry).arg("-o").arg(&png));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(&std::fs::read(&png).expect("the still")[..4], &[0x89, b'P', b'N', b'G']);
    let jpeg = dir.path().join("poster.JPEG");
    let output = run(Command::new(binary()).arg("still").arg(&entry).arg("-o").arg(&jpeg));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(&std::fs::read(&jpeg).expect("the still")[..2], &[0xff, 0xd8]);
}

#[test]
fn still_writes_a_webp_when_ffmpeg_has_libwebp() {
    let listed = Command::new(nsh_media::ffmpeg_binary())
        .args(["-hide_banner", "-encoders"])
        .output()
        .is_ok_and(|output| String::from_utf8_lossy(&output.stdout).split_whitespace().any(|word| word == "libwebp"));
    if !listed {
        eprintln!("skipping: this ffmpeg has no libwebp encoder");
        return;
    }
    let dir = scratch("still-webp");
    let entry = write_composition(dir.path(), 320, 180);
    let out = dir.path().join("poster.webp");
    let output = run(Command::new(binary()).arg("still").arg(&entry).arg("-o").arg(&out));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let bytes = std::fs::read(&out).expect("the still");
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WEBP");
}

#[test]
fn an_audio_output_refuses_video_flags_before_compiling() {
    let dir = scratch("audio-flags");
    let entry = write_composition(dir.path(), 320, 180);
    let out = dir.path().join("sound.wav");
    let output = run(Command::new(binary()).arg("render").arg(&entry).arg("-o").arg(&out).args(["--codec", "h264"]));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("--codec applies to video"), "{stderr}");
    assert!(!out.exists());
}

#[test]
fn an_audio_only_render_prints_json_and_takes_a_frame_range() {
    let dir = scratch("audio-json");
    let made = Command::new(nsh_media::ffmpeg_binary())
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=3"])
        .arg(dir.path().join("tone.wav"))
        .status()
        .is_ok_and(|status| status.success());
    if !made {
        return;
    }
    let entry = dir.path().join("video.tsx");
    std::fs::write(
        &entry,
        r#"import { mount } from "nsh";
import { Audio, Composition } from "supermotion";

function Scene() {
  return <Audio src="tone.wav" />;
}

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={90} component={Scene} />);
"#,
    )
    .unwrap();
    let out = dir.path().join("range.wav");
    let output =
        run(Command::new(binary()).arg("render").arg(&entry).arg("-o").arg(&out).args(["--frames", "30-59", "--json"]));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let result: serde_json::Value = serde_json::from_str(stdout.lines().last().expect("a result line")).expect("JSON");
    assert_eq!(result["type"], "result");
    assert_eq!(result["command"], "render");
    assert_eq!(result["frames"], 30);
    assert!((result["audioSeconds"].as_f64().expect("a duration") - 1.0).abs() < 1e-9, "{result}");
    let written = nsh_media::media_info(&out).expect("a readable file").duration;
    assert!((written - 1.0).abs() < 0.02, "{written}");
}

#[test]
fn props_from_a_file_render_as_the_same_props_inline() {
    let dir = scratch("props-file");
    let entry = write_label_composition(dir.path());
    std::fs::write(dir.path().join("props.json"), r#"{"label": "from file"}"#).unwrap();
    let from_file = dir.path().join("file.png");
    let output = run(Command::new(binary())
        .current_dir(dir.path())
        .arg("still")
        .arg(&entry)
        .arg("-o")
        .arg(&from_file)
        .args(["--props", "@props.json"]));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let inline = dir.path().join("inline.png");
    let output = run(Command::new(binary())
        .arg("still")
        .arg(&entry)
        .arg("-o")
        .arg(&inline)
        .args(["--props", r#"{"label": "from file"}"#]));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let defaults = dir.path().join("defaults.png");
    let output = run(Command::new(binary()).arg("still").arg(&entry).arg("-o").arg(&defaults));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let file_bytes = std::fs::read(&from_file).expect("the still from the file");
    assert_eq!(file_bytes, std::fs::read(&inline).expect("the inline still"), "the file's props are the inline ones");
    assert_ne!(file_bytes, std::fs::read(&defaults).expect("the default still"), "the props are merged over defaults");
}

#[test]
fn frames_take_props_from_a_file() {
    let dir = scratch("frames-props-file");
    let entry = write_label_composition(dir.path());
    std::fs::write(dir.path().join("props.json"), r#"{"label": "frames"}"#).unwrap();
    let out = dir.path().join("frames");
    let output = run(Command::new(binary())
        .current_dir(dir.path())
        .arg("frames")
        .arg(&entry)
        .arg("-o")
        .arg(&out)
        .args(["--frames", "0-0", "--props", "@props.json", "--quiet"]));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(out.join("frame-00000.png").is_file());
}

#[test]
fn props_files_that_cannot_be_read_or_parsed_fail_naming_the_file() {
    let dir = scratch("props-bad");
    let entry = write_label_composition(dir.path());
    let cases: [(&str, Option<&str>, &str); 3] = [
        ("missing.json", None, "reading the --props file missing.json"),
        ("broken.json", Some("{ label"), "broken.json is not JSON"),
        ("list.json", Some("[1, 2]"), "list.json must be a JSON object"),
    ];
    for (name, contents, expected) in cases {
        if let Some(contents) = contents {
            std::fs::write(dir.path().join(name), contents).unwrap();
        }
        let out = dir.path().join("out.png");
        let output = run(Command::new(binary())
            .current_dir(dir.path())
            .arg("still")
            .arg(&entry)
            .arg("-o")
            .arg(&out)
            .arg("--props")
            .arg(format!("@{name}")));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{name}: {stderr}");
        assert!(stderr.contains(expected), "{name}: {stderr}");
        assert!(!out.exists(), "{name}");
    }
}

#[test]
fn every_command_that_takes_props_says_it_reads_a_file() {
    for command in ["render", "still", "frames", "preview"] {
        let output = run(Command::new(binary()).args([command, "--help"]));
        let help = String::from_utf8_lossy(&output.stdout);
        assert!(help.contains("@file.json"), "{command}: {help}");
    }
}

#[test]
fn an_asset_image_that_is_missing_fails_the_render_naming_it() {
    let dir = scratch("image-missing-asset");
    let entry =
        write_image_composition(dir.path(), r#"<Image src="asset:/nope.png" style={{ width: 100, height: 100 }} />"#);
    let out = dir.path().join("frame.png");
    let output = run(Command::new(binary()).arg("still").arg(&entry).arg("-o").arg(&out));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("ERR_RENDER_IMAGE_DECODE") && stderr.contains("asset:/nope.png"), "{stderr}");
    assert!(!out.exists());
}

#[test]
fn an_image_with_an_empty_src_draws_nothing_and_renders() {
    let dir = scratch("image-empty");
    let entry = write_image_composition(dir.path(), r#"<Image src="" style={{ width: 100, height: 100 }} />"#);
    let out = dir.path().join("frame.png");
    let output = run(Command::new(binary()).arg("still").arg(&entry).arg("-o").arg(&out));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(out.is_file());
}

#[test]
fn a_props_file_with_a_byte_order_mark_is_read_and_an_empty_name_is_refused() {
    let dir = scratch("props-bom");
    let entry = write_composition(dir.path(), 320, 180);
    std::fs::write(dir.path().join("props.json"), "\u{feff}{}").expect("writes the props");
    let still = |props: &str| {
        run(Command::new(binary())
            .current_dir(dir.path())
            .arg("still")
            .arg(&entry)
            .args(["-o", "out.png", "--props", props]))
    };
    let marked = still("@props.json");
    assert!(marked.status.success(), "{}", String::from_utf8_lossy(&marked.stderr));
    let unnamed = still("@");
    assert_eq!(unnamed.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&unnamed.stderr).contains("needs a file name"));
}

#[test]
fn what_the_app_logs_reaches_the_terminal() {
    let dir = scratch("app-log");
    let entry = dir.path().join("log.tsx");
    std::fs::write(
        &entry,
        r#"import { Image, mount } from "nsh";
import { Composition } from "supermotion";
function Scene() {
  console.log("hello from the app");
  return <Image src="./nope.png" style={{ width: 10, height: 10 }} />;
}
mount(() => <Composition id="a" component={Scene} width={64} height={36} fps={30} durationInFrames={1} />);
"#,
    )
    .expect("writes the entry");
    let output = run(Command::new(binary()).arg("still").arg(&entry).arg("-o").arg(dir.path().join("out.png")));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.lines().any(|line| line == "hello from the app"), "{stderr}");
    assert!(stderr.contains("warning: the image ./nope.png"), "{stderr}");
}

#[test]
fn system_fonts_are_opt_in_and_say_so() {
    let dir = scratch("system-fonts");
    let entry = write_composition(dir.path(), 320, 180);
    let still = |name: &str, extra: &[&str]| {
        run(Command::new(binary()).arg("still").arg(&entry).arg("-o").arg(dir.path().join(name)).args(extra))
    };
    let off = still("off.png", &[]);
    assert!(off.status.success(), "{}", String::from_utf8_lossy(&off.stderr));
    assert!(!String::from_utf8_lossy(&off.stderr).contains("--system-fonts"));
    let on = still("on.png", &["--system-fonts"]);
    assert!(on.status.success(), "{}", String::from_utf8_lossy(&on.stderr));
    assert!(String::from_utf8_lossy(&on.stderr).contains("--system-fonts is on"));
}

#[test]
fn preview_without_nsh_names_the_install_command_and_the_video_alternative() {
    let dir = scratch("preview-no-nsh");
    let entry = write_composition(dir.path(), 640, 360);
    let mut command = Command::new(binary());
    let output = run(without_nsh(command.arg("preview").arg(&entry), dir.path()));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("not on PATH"), "{stderr}");
    assert!(stderr.contains("curl -fsSL https://nsh.dev/install.sh"), "{stderr}");
    assert!(stderr.contains("preview --video"), "{stderr}");
    assert!(!dir.path().join(".supermotion").exists());
}

#[test]
fn preview_video_does_not_need_nsh() {
    let dir = scratch("preview-video");
    let missing = dir.path().join("missing.tsx");
    let output = run(Command::new(binary())
        .args(["preview", "--video"])
        .arg(&missing)
        .env_remove("NSH")
        .env("PATH", dir.path()));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(!stderr.contains("not on PATH"), "{stderr}");
    assert!(stderr.contains("missing.tsx"), "{stderr}");
}

#[test]
fn the_video_flags_need_video() {
    let dir = scratch("preview-flags");
    let entry = write_composition(dir.path(), 640, 360);
    let output = run(Command::new(binary()).arg("preview").arg(&entry).arg("--watch").env("PATH", dir.path()));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("--video"), "{stderr}");
}

#[test]
fn a_gif_output_needs_no_codec_flag() {
    let dir = scratch("gif-codec");
    let entry = write_composition(dir.path(), 320, 180);
    let output = run(Command::new(binary())
        .arg("render")
        .arg(&entry)
        .arg("-o")
        .arg(dir.path().join("out.gif"))
        .args(["--encoder", "native"]));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("GIF is only written by ffmpeg"), "{stderr}");
}

#[test]
fn a_gif_without_ffmpeg_says_gif_needs_ffmpeg() {
    let dir = scratch("gif-no-ffmpeg");
    let entry = dir.path().join("video.tsx");
    std::fs::write(
        &entry,
        r##"import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ color: "#ffffff" }}>{`frame ${frame()}`}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={30} component={Scene} />);
"##,
    )
    .unwrap();
    let empty = dir.path().join("empty-bin");
    std::fs::create_dir_all(&empty).unwrap();
    let output = run(Command::new(binary())
        .arg("render")
        .arg(&entry)
        .arg("-o")
        .arg(dir.path().join("out.gif"))
        .env("PATH", &empty)
        .env_remove("FFMPEG"));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("GIF needs ffmpeg"), "{stderr}");
    assert!(!dir.path().join("out.gif").exists());
}

#[cfg(target_os = "macos")]
fn short_composition(dir: &Path, with_audio: bool) -> PathBuf {
    let audio = if with_audio { r#"<Audio src="tone.wav" volume={0.5} />"# } else { "" };
    let entry = dir.join("video.tsx");
    std::fs::write(
        &entry,
        format!(
            r##"import {{ mount, Text }} from "nsh";
import {{ AbsoluteFill, Audio, Composition, useCurrentFrame }} from "supermotion";

function Scene() {{
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{{{ backgroundColor: "#000000" }}}}>
      <Text style={{{{ color: "#ffffff" }}}}>{{`frame ${{frame()}}`}}</Text>
      {audio}
    </AbsoluteFill>
  );
}}

mount(() => <Composition id="main" width={{320}} height={{180}} fps={{30}} durationInFrames={{30}} component={{Scene}} />);
"##
        ),
    )
    .unwrap();
    entry
}

#[cfg(target_os = "macos")]
fn write_sine_wav(path: &Path, seconds: u32) {
    let rate = 44_100u32;
    let data_len = rate * seconds * 2;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for index in 0..rate * seconds {
        let phase = 2.0 * std::f64::consts::PI * 440.0 * f64::from(index) / f64::from(rate);
        wav.extend_from_slice(&((phase.sin() * 8000.0) as i16).to_le_bytes());
    }
    std::fs::write(path, wav).unwrap();
}

#[cfg(target_os = "macos")]
fn ffprobe_on_path() -> bool {
    Command::new("ffprobe").arg("-version").output().is_ok_and(|output| output.status.success())
}

#[cfg(target_os = "macos")]
fn render_without_ffmpeg(dir: &Path, entry: &Path, output: &Path, extra: &[&str]) -> Output {
    let empty = dir.join("empty-bin");
    std::fs::create_dir_all(&empty).unwrap();
    Command::new(binary())
        .arg("render")
        .arg(entry)
        .arg("-o")
        .arg(output)
        .args(extra)
        .env("PATH", &empty)
        .env_remove("FFMPEG")
        .output()
        .expect("the CLI starts")
}

#[cfg(target_os = "macos")]
#[test]
fn render_falls_back_to_native_without_ffmpeg_or_ffprobe() {
    let dir = scratch("native-fallback");
    let entry = short_composition(dir.path(), false);
    let output = dir.path().join("out.mp4");
    let result = render_without_ffmpeg(dir.path(), &entry, &output, &["--codec", "h264"]);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(result.status.success(), "{stderr}");
    assert!(!String::from_utf8_lossy(&result.stdout).contains("fixed bitrate"), "{stderr}");
    assert!(partial_files(dir.path()).is_empty(), "a partial video was left behind");
    assert!(output.exists());
    if ffprobe_on_path() {
        let info = nsh_media::probe(&output).expect("probes");
        assert_eq!(info.frames, 30);
        assert!(!info.has_audio);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn render_with_an_audio_clip_falls_back_to_native_without_ffprobe() {
    let dir = scratch("native-audio");
    let entry = short_composition(dir.path(), true);
    write_sine_wav(&dir.path().join("tone.wav"), 1);
    let output = dir.path().join("audio.mp4");
    let result = render_without_ffmpeg(dir.path(), &entry, &output, &[]);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(result.status.success(), "{stderr}");
    assert!(partial_files(dir.path()).is_empty(), "a partial video was left behind");
    if ffprobe_on_path() {
        let info = nsh_media::probe(&output).expect("probes");
        assert_eq!(info.frames, 30);
        assert!(info.has_audio);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_set_ffmpeg_path_that_is_missing_fails_without_falling_back() {
    let dir = scratch("ffmpeg-missing");
    let entry = short_composition(dir.path(), false);
    let output = dir.path().join("out.mp4");
    let result = Command::new(binary())
        .arg("render")
        .arg(&entry)
        .arg("-o")
        .arg(&output)
        .env("FFMPEG", "/nonexistent/ffmpeg")
        .output()
        .expect("the CLI starts");
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(!result.status.success());
    assert!(stderr.contains("ERR_MEDIA_FFMPEG_NOT_FOUND"), "{stderr}");
    assert!(!output.exists());
    assert!(partial_files(dir.path()).is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn hardware_without_ffmpeg_is_an_error_not_ignored() {
    let dir = scratch("hardware-fallback");
    let entry = short_composition(dir.path(), false);
    let output = dir.path().join("out.mp4");
    let result = render_without_ffmpeg(dir.path(), &entry, &output, &["--hardware", "software"]);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(!result.status.success());
    assert!(stderr.contains("--hardware needs ffmpeg"), "{stderr}");
    assert!(!output.exists());
}

#[test]
fn preview_flags_need_video_or_exact() {
    let dir = scratch("preview-mode");
    let entry = dir.path().join("video.tsx");
    let cases: [&[&str]; 3] = [&["--composition", "main"], &["--scale", "1"], &["--props", "{}"]];
    for flags in cases {
        let output = run(Command::new(binary()).arg("preview").arg(&entry).args(flags).env("PATH", dir.path()));
        assert_eq!(output.status.code(), Some(2), "{flags:?}: {}", String::from_utf8_lossy(&output.stderr));
    }
}

#[test]
fn preview_exact_conflicts_with_video_and_no_open_needs_exact() {
    let dir = scratch("preview-exact-flags");
    let entry = dir.path().join("video.tsx");
    let both = run(Command::new(binary()).args(["preview", "--exact", "--video"]).arg(&entry).env("PATH", dir.path()));
    assert_eq!(both.status.code(), Some(2), "{}", String::from_utf8_lossy(&both.stderr));
    let no_open = run(Command::new(binary()).arg("preview").arg(&entry).arg("--no-open").env("PATH", dir.path()));
    assert_eq!(no_open.status.code(), Some(2), "{}", String::from_utf8_lossy(&no_open.stderr));
}

#[test]
fn preview_exact_warns_that_it_is_legacy_and_deprecated() {
    let dir = scratch("preview-exact-deprecated");
    let entry = write_composition(dir.path(), 640, 360);
    let run_out = run(Command::new(binary())
        .args(["preview", "--exact", "--no-open", "--props", "not-json"])
        .arg(&entry)
        .env("PATH", dir.path()));
    let stderr = String::from_utf8_lossy(&run_out.stderr);
    assert!(
        stderr.contains("legacy and deprecated") && stderr.contains("no longer maintained"),
        "expected deprecation warning on stderr, got: {stderr}"
    );
    let help = run(Command::new(binary()).args(["preview", "--help"]));
    let stdout = String::from_utf8_lossy(&help.stdout);
    assert!(
        stdout.contains("--exact") && stdout.contains("legacy") && stdout.contains("deprecated"),
        "expected --exact help to mark it legacy and deprecated, got: {stdout}"
    );
}

#[test]
fn preview_target_and_video_cannot_be_combined() {
    let dir = scratch("preview-target-video");
    let entry = write_composition(dir.path(), 640, 360);
    let output = run(Command::new(binary())
        .arg("preview")
        .arg(&entry)
        .args(["--video", "--target", "web"])
        .env("PATH", dir.path()));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("cannot be used with"), "{stderr}");
}

#[test]
fn preview_port_without_the_web_target_is_refused_before_nsh_is_looked_for() {
    let dir = scratch("preview-port-no-web");
    let entry = write_composition(dir.path(), 640, 360);
    let output = run(Command::new(binary())
        .arg("preview")
        .arg(&entry)
        .args(["--port", "18790"])
        .env_remove("NSH")
        .env("PATH", dir.path()));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("--target web"), "{stderr}");
    assert!(!stderr.contains("not on PATH"), "{stderr}");
    assert!(!dir.path().join(".supermotion").exists());
}

#[test]
fn preview_port_with_video_is_refused() {
    let dir = scratch("preview-port-video");
    let entry = write_composition(dir.path(), 640, 360);
    let output = run(Command::new(binary())
        .args(["preview", "--video"])
        .arg(&entry)
        .args(["--port", "1"])
        .env("PATH", dir.path()));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("--target web"), "{stderr}");
}

#[test]
fn preview_rejects_an_unknown_target() {
    let dir = scratch("preview-target-unknown");
    let entry = write_composition(dir.path(), 640, 360);
    let output =
        run(Command::new(binary()).arg("preview").arg(&entry).args(["--target", "ios"]).env("PATH", dir.path()));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("web"), "the possible values are listed: {stderr}");
}

#[test]
fn preview_web_target_looks_for_nsh_like_the_window_does() {
    let dir = scratch("preview-target-web");
    let entry = write_composition(dir.path(), 640, 360);
    let mut command = Command::new(binary());
    let output = run(without_nsh(command.arg("preview").arg(&entry).args(["--target", "web"]), dir.path()));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("not on PATH"), "{stderr}");
}

#[test]
fn preview_target_web_and_exact_cannot_be_combined() {
    let dir = scratch("preview-target-exact");
    let entry = write_composition(dir.path(), 640, 360);
    let output = run(Command::new(binary())
        .arg("preview")
        .arg(&entry)
        .args(["--exact", "--target", "web"])
        .env("PATH", dir.path()));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("cannot be used with"), "{stderr}");
}

#[test]
fn skill_prints_the_guide_to_stdout() {
    let output = run(Command::new(binary()).arg("skill"));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.starts_with("---"), "{stdout}");
    assert!(stdout.contains("supermotion render"), "{stdout}");
}

#[test]
fn every_reference_page_prints_by_name_and_the_guide_lists_it() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let guide = std::fs::read_to_string(root.join("skills/supermotion/SKILL.md")).unwrap();
    let pages: Vec<String> = std::fs::read_dir(root.join("skills/supermotion/reference"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
        .map(|path| path.file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(pages.len(), 8, "{pages:?}");
    for page in pages {
        let output = run(Command::new(binary()).arg("skill").arg(&page));
        assert!(output.status.success(), "skill {page}: {}", String::from_utf8_lossy(&output.stderr));
        let expected = std::fs::read(root.join(format!("skills/supermotion/reference/{page}.md"))).unwrap();
        assert_eq!(output.stdout, expected, "skill {page} prints its file");
        assert!(guide.contains(&format!("`{page}`")), "SKILL.md does not list the page {page}");
    }
}

#[test]
fn legacy_reference_aliases_print_their_consolidated_page() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let aliases = [
        ("story", "design"),
        ("styles", "design"),
        ("spec", "design"),
        ("craft-motion", "design"),
        ("storyboard", "design"),
        ("genre-launch", "design"),
        ("genre-explainer", "design"),
        ("genre-data", "design"),
        ("genre-vertical", "design"),
        ("genre-three", "design"),
        ("animation", "api"),
        ("timeline", "api"),
        ("timing", "api"),
        ("transitions", "api"),
        ("morph", "api"),
        ("data", "api"),
        ("code", "blocks"),
        ("text", "blocks"),
        ("tex", "blocks"),
        ("charts", "charts-geo"),
        ("geo", "charts-geo"),
        ("video", "media-fx"),
        ("effects", "media-fx"),
        ("shapes", "media-fx"),
        ("lottie", "media-fx"),
        ("audio", "audio-captions"),
        ("voice", "audio-captions"),
        ("captions", "audio-captions"),
        ("output", "review"),
        ("studio", "review"),
        ("fonts", "review"),
        ("templates", "review"),
    ];
    for (alias, target) in aliases {
        let output = run(Command::new(binary()).arg("skill").arg(alias));
        assert!(output.status.success(), "skill {alias}: {}", String::from_utf8_lossy(&output.stderr));
        let expected = std::fs::read(root.join(format!("skills/supermotion/reference/{target}.md"))).unwrap();
        assert_eq!(output.stdout, expected, "skill {alias} resolves to {target}");
    }
    let unknown = run(Command::new(binary()).arg("skill").arg("nonexistent-page"));
    assert_eq!(unknown.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&unknown.stderr);
    assert!(stderr.contains("design, three, api, blocks, charts-geo, media-fx, audio-captions, review"), "{stderr}");
}

#[test]
fn skill_out_writes_the_guide_and_refuses_to_overwrite_without_force() {
    let dir = scratch("skill");
    let path = dir.path().join("skills").join("supermotion").join("SKILL.md");
    let printed = run(Command::new(binary()).arg("skill")).stdout;

    let written = run(Command::new(binary()).arg("skill").arg("-o").arg(&path));
    assert!(written.status.success(), "{}", String::from_utf8_lossy(&written.stderr));
    assert_eq!(std::fs::read(&path).unwrap(), printed);

    std::fs::write(&path, "edited by hand").unwrap();
    let refused = run(Command::new(binary()).arg("skill").arg("-o").arg(&path));
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert_eq!(refused.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("--force"), "{stderr}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "edited by hand");

    let forced = run(Command::new(binary()).arg("skill").arg("-o").arg(&path).arg("--force"));
    assert!(forced.status.success(), "{}", String::from_utf8_lossy(&forced.stderr));
    assert_eq!(std::fs::read(&path).unwrap(), printed);
}

#[test]
fn the_skill_api_table_and_types_line_match_the_exports_of_the_index() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let index = std::fs::read_to_string(root.join("tsx/index.tsx")).unwrap();
    let api = std::fs::read_to_string(root.join("skills/supermotion/reference/api.md")).unwrap();
    let (values, types) = exports(&index);
    let table = api_table(&api);
    assert!(table.len() >= 20, "the API table names {} exports: {table:?}", table.len());
    for name in &table {
        assert!(
            values.contains(name) || types.contains(name),
            "the skill's API table names `{name}`, which tsx/index.tsx does not export"
        );
    }
    for name in &values {
        assert!(
            table.contains(name),
            "tsx/index.tsx exports the value `{name}`, which the skill's API table does not name"
        );
    }
    let named = types_line(&api);
    assert!(!named.is_empty(), "the skill's API section has no `Types:` line");
    for name in &named {
        assert!(
            types.contains(name),
            "the skill's types line names `{name}`, which tsx/index.tsx does not export as a type"
        );
    }
    for name in &types {
        assert!(
            named.contains(name),
            "tsx/index.tsx exports the type `{name}`, which the skill's types line does not name"
        );
    }
}

#[test]
fn every_export_of_a_feature_module_is_in_a_reference_page() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let index = std::fs::read_to_string(root.join("tsx/index.tsx")).unwrap();
    let pages: String = std::fs::read_dir(root.join("skills/supermotion/reference"))
        .unwrap()
        .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
        .collect();
    let modules: Vec<&str> =
        index.lines().filter_map(|line| line.strip_prefix("export * from \"./")?.strip_suffix("\";")).collect();
    assert!(modules.len() >= 10, "{modules:?}");
    for module in modules {
        let file = ["ts", "tsx"]
            .iter()
            .map(|extension| root.join(format!("tsx/{module}.{extension}")))
            .find(|path| path.exists())
            .unwrap_or_else(|| panic!("tsx/{module} does not exist"));
        for (name, rest) in feature_exports(&std::fs::read_to_string(file).unwrap()) {
            assert!(
                pages.contains(&format!("`{name}`")) || pages.contains(&format!("`<{name}>`")),
                "tsx/{module} exports `{name}` ({rest}), which no page in skills/supermotion/reference names"
            );
        }
    }
}

fn feature_exports(source: &str) -> Vec<(String, String)> {
    source
        .lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("export ")?;
            let rest = rest.strip_prefix("async ").unwrap_or(rest);
            let named = rest.strip_prefix("function ").or_else(|| rest.strip_prefix("const "))?;
            Some((identifier(named.trim_start_matches(['*', ' '])), line.to_owned()))
        })
        .collect()
}

fn identifier(text: &str) -> String {
    text.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect()
}

fn exports(source: &str) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut values = BTreeSet::new();
    let mut types = BTreeSet::new();
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        let Some(rest) = line.trim_start().strip_prefix("export ") else { continue };
        if rest.starts_with("* from ") {
            continue;
        }
        if let Some(rest) = rest.strip_prefix("function ").or_else(|| rest.strip_prefix("const ")) {
            values.insert(identifier(rest));
        } else if let Some(rest) = rest.strip_prefix("type ").filter(|rest| !rest.starts_with('{')) {
            types.insert(identifier(rest));
        } else if rest.starts_with('{') || rest.starts_with("type {") {
            let is_type_block = rest.starts_with("type");
            let mut block = rest.to_owned();
            while !block.contains('}') {
                block.push(' ');
                block.push_str(lines.next().unwrap_or_else(|| panic!("an export block in tsx/index.tsx never closes")));
            }
            let open = block.find('{').expect("an export block has a '{'") + 1;
            let close = block.find('}').expect("an export block has a '}'");
            for entry in block[open..close].split(',').map(str::trim).filter(|entry| !entry.is_empty()) {
                let (is_type, name) = match entry.strip_prefix("type ") {
                    Some(name) => (true, name),
                    None => (is_type_block, entry),
                };
                assert!(
                    !name.contains(" as "),
                    "the skill test does not read the export alias `{entry}` in tsx/index.tsx"
                );
                if is_type {
                    types.insert(name.to_owned());
                } else {
                    values.insert(name.to_owned());
                }
            }
        } else {
            panic!("the skill test does not read this export in tsx/index.tsx: `{}`", line.trim());
        }
    }
    (values, types)
}

fn api_table(guide: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut in_api = false;
    for line in guide.lines() {
        if line.starts_with("## ") {
            in_api = line == "## API";
        } else if in_api && line.starts_with("| `") {
            names.insert(identifier(line.trim_start_matches("| `")));
        }
    }
    names
}

fn types_line(guide: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut in_api = false;
    for line in guide.lines() {
        if line.starts_with("## ") {
            in_api = line == "## API";
        } else if in_api && line.starts_with("Types: ") {
            names.extend(line.split('`').skip(1).step_by(2).map(str::to_owned));
        }
    }
    names
}

fn make_tone(path: &Path, source: &str) -> bool {
    Command::new(nsh_media::ffmpeg_binary())
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", source, "-ac", "2", "-ar", "48000"])
        .arg(path)
        .status()
        .is_ok_and(|status| status.success())
}

fn last_json(output: &Output) -> serde_json::Value {
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    serde_json::from_str(stdout.lines().last().expect("a result line")).expect("JSON")
}

fn ffmpeg_integrated(path: &Path) -> f64 {
    let measured = Command::new(nsh_media::ffmpeg_binary())
        .args(["-hide_banner", "-nostats", "-i"])
        .arg(path)
        .args(["-af", "ebur128", "-f", "null", "-"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&measured.stderr);
    let summary = stderr.split("Integrated loudness:").nth(1).expect("a summary");
    let line = summary.lines().find(|line| line.contains("I:")).expect("an I line");
    line.split("I:").nth(1).unwrap().trim().trim_end_matches("LUFS").trim().parse().unwrap()
}

#[test]
fn audio_analyze_measures_a_file_like_ffmpeg_ebur128() {
    let dir = scratch("audio-analyze");
    let tone = dir.path().join("tone.wav");
    if !make_tone(&tone, "aevalsrc=0.3*sin(2*PI*997*t)|0.1*sin(2*PI*440*t):s=48000:d=6") {
        return;
    }
    let report = last_json(&run(Command::new(binary()).args(["audio", "analyze"]).arg(&tone).arg("--json")));
    assert_eq!(report["command"], "audio analyze");
    let ours = report["integratedLufs"].as_f64().expect("a level");
    let theirs = ffmpeg_integrated(&tone);
    assert!((ours - theirs).abs() <= 0.2, "ours {ours} LUFS, ffmpeg {theirs} LUFS");
    assert_eq!(report["clippedSamples"], 0);
    assert!((report["samplePeakDbfs"].as_f64().unwrap() - 20.0 * 0.3f64.log10()).abs() < 0.05, "{report}");
}

fn write_mix_entry(dir: &Path) -> PathBuf {
    let entry = dir.join("video.tsx");
    std::fs::write(
        &entry,
        r#"import { mount } from "nsh";
import { Audio, Composition, Sequence } from "supermotion";

function Scene() {
  return (
    <>
      <Audio src="music.wav" duckUnderVoice />
      <Sequence name="Intro" from={0} durationInFrames={30}>
        <Audio src="voice.wav" voice from={6} trimEnd={0.5} />
      </Sequence>
    </>
  );
}

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={90} component={Scene} />);
"#,
    )
    .unwrap();
    entry
}

#[test]
fn audio_analyze_breaks_an_entry_down_by_sequence_and_draws_its_waveform() {
    let dir = scratch("audio-entry");
    if !make_tone(&dir.path().join("music.wav"), "sine=frequency=440:duration=4")
        || !make_tone(&dir.path().join("voice.wav"), "sine=frequency=880:duration=1")
    {
        return;
    }
    let entry = write_mix_entry(dir.path());
    let png = dir.path().join("wave.png");
    let report = last_json(&run(Command::new(binary())
        .args(["audio", "analyze"])
        .arg(&entry)
        .args(["--frames", "0-59", "--json", "--waveform"])
        .arg(&png)));
    assert!((report["seconds"].as_f64().unwrap() - 2.0).abs() < 0.01, "{report}");
    let sequences = report["sequences"].as_array().expect("sequences");
    assert_eq!(sequences.len(), 1, "{report}");
    assert_eq!(sequences[0]["name"], "Intro");
    assert_eq!(sequences[0]["end"], 1.0);
    assert!(report["integratedLufs"].as_f64().is_some(), "{report}");
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&png).expect("the waveform")));
    let info = decoder.read_info().unwrap();
    assert_eq!((info.info().width, info.info().height), (1600, 420));
}

#[test]
fn audio_at_lists_the_clips_playing_with_their_file_time_and_duck() {
    let dir = scratch("audio-at");
    if !make_tone(&dir.path().join("music.wav"), "sine=frequency=440:duration=4")
        || !make_tone(&dir.path().join("voice.wav"), "sine=frequency=880:duration=1")
    {
        return;
    }
    let entry = write_mix_entry(dir.path());
    let report = last_json(&run(Command::new(binary()).args(["audio", "at"]).arg(&entry).args(["0.1s,15", "--json"])));
    let times = report["times"].as_array().expect("times");
    assert_eq!(times.len(), 2);
    assert_eq!(times[0]["clips"].as_array().unwrap().len(), 1, "only the music before the voice: {report}");
    let under = times[1]["clips"].as_array().unwrap();
    assert_eq!(under.len(), 2, "{report}");
    let music = under.iter().find(|clip| clip["voice"] == false).expect("the music");
    let voice = under.iter().find(|clip| clip["voice"] == true).expect("the voice");
    assert_eq!(music["fileSeconds"], 0.5);
    assert_eq!(music["duckedDb"], -12.0);
    assert_eq!(voice["fileSeconds"], 0.3);
    assert_eq!(voice["duckedDb"], 0.0);
}

fn json_lines(output: &Output) -> Vec<serde_json::Value> {
    String::from_utf8_lossy(&output.stdout).lines().filter_map(|line| serde_json::from_str(line).ok()).collect()
}

#[test]
fn check_timeline_and_inspect_json_carry_the_result_envelope() {
    let dir = scratch("envelope");
    let entry = write_composition(dir.path(), 64, 36);
    for command in ["check", "timeline", "inspect"] {
        let mut args = vec![command];
        if command == "check" {
            args.extend(["--frames", "0-3"]);
        }
        let output = run(Command::new(binary()).args(&args).arg(&entry).arg("--json"));
        let lines = json_lines(&output);
        assert_eq!(lines.len(), 1, "{command}: {}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(lines[0]["type"], "result", "{command}: {}", lines[0]);
        assert_eq!(lines[0]["command"], command, "{}", lines[0]);
        if command == "check" {
            assert!(lines[0]["passed"].is_boolean(), "{}", lines[0]);
        }
    }
}

#[test]
fn still_ids_follow_an_fps_override() {
    let dir = scratch("ids-fps");
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fps-override.tsx");
    let still = dir.path().join("still.png");
    let report = last_json(&run(Command::new(binary())
        .arg("still")
        .arg(&entry)
        .arg("-o")
        .arg(&still)
        .args(["--ids", "--fps", "60", "--json"])));
    let labels: Vec<&str> =
        report["ids"].as_array().expect("ids").iter().filter_map(|id| id["label"].as_str()).collect();
    assert_eq!(labels, ["fps 60"], "{report}");
}

#[test]
fn audio_at_takes_scenes_percents_and_clock_times_like_still() {
    let dir = scratch("audio-at-spec");
    if !make_tone(&dir.path().join("music.wav"), "sine=frequency=440:duration=4")
        || !make_tone(&dir.path().join("voice.wav"), "sine=frequency=880:duration=1")
    {
        return;
    }
    let entry = write_mix_entry(dir.path());
    let output = run(Command::new(binary())
        .args(["audio", "at"])
        .arg(&entry)
        .args(["Intro@50%,0:01.5,50%,start,end", "--json"]));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let report = last_json(&output);
    let frames: Vec<u64> = report["times"]
        .as_array()
        .expect("times")
        .iter()
        .map(|time| time["frame"].as_u64().expect("a frame"))
        .collect();
    assert_eq!(frames, [15, 45, 45, 0, 89], "{report}");
    assert_eq!(report["times"][1]["seconds"], 1.5);
    assert_eq!(report["times"][0]["clips"].as_array().unwrap().len(), 2, "music and voice in the intro: {report}");
}

#[test]
fn audio_beats_prints_the_tempo_beats_and_onsets_of_a_file() {
    let clicks = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/audio_data/clicks-120.wav");
    let output = run(Command::new(binary()).args(["audio", "beats"]).arg(&clicks).arg("--json"));
    if !output.status.success() && String::from_utf8_lossy(&output.stderr).contains("ffmpeg") {
        return;
    }
    let report = last_json(&output);
    assert!((report["bpm"].as_f64().unwrap() - 120.0).abs() < 1.0, "{report}");
    assert!(report["beats"].as_array().unwrap().len() >= 4, "{report}");
    assert!(report["onsets"].as_array().unwrap().len() >= 4, "{report}");
}
