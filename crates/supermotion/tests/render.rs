//! The render pipeline's contract: every frame lands in the file, stills are
//! exact pixels, held frames are written without repainting, audio is muxed,
//! and neither the painter count nor the process changes a pixel.

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU32, Ordering},
};

use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
use nsh_media::Backend;
use nsh_media::{Codec, ffmpeg_binary, probe};
use supermotion::{
    FrameRange, FramesJob, ImageFormat, MotionBlur, RenderJob, StillJob, render, render_frames, render_still, scaffold,
};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/render").join(name)
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("supermotion-test-{name}-")).tempdir().expect("a temp dir")
}

fn have_ffmpeg() -> bool {
    if Command::new(ffmpeg_binary()).arg("-version").output().map(|output| output.status.success()).unwrap_or(false) {
        true
    } else {
        eprintln!("skipping: ffmpeg is not available");
        false
    }
}

fn read_hashes(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path).expect("the hash file").lines().map(str::to_owned).collect()
}

fn framemd5(path: &Path) -> String {
    let output = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-f", "framemd5", "-"])
        .output()
        .expect("ffmpeg runs");
    assert!(output.status.success(), "framemd5 failed: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).expect("framemd5 is ASCII")
}

fn max_volume(path: &Path, window: &str) -> f64 {
    let output = Command::new(ffmpeg_binary())
        .args(["-hide_banner", "-i"])
        .arg(path)
        .args(["-map", "0:a", "-af"])
        .arg(format!("{window},volumedetect"))
        .args(["-f", "null", "-"])
        .output()
        .expect("ffmpeg runs");
    assert!(output.status.success(), "volumedetect failed: {}", String::from_utf8_lossy(&output.stderr));
    let stderr = String::from_utf8_lossy(&output.stderr);
    let line = stderr.lines().find(|line| line.contains("max_volume:")).expect("a max_volume line");
    line.split("max_volume:")
        .nth(1)
        .and_then(|value| value.trim().trim_end_matches(" dB").parse().ok())
        .expect("a dB value")
}

fn decode_png(path: &Path) -> (u32, u32, Vec<u8>) {
    let file = std::io::BufReader::new(std::fs::File::open(path).expect("the PNG"));
    let decoder = png::Decoder::new(file);
    let mut reader = decoder.read_info().expect("a PNG header");
    let mut buffer = vec![0; reader.output_buffer_size().expect("a buffer size")];
    let info = reader.next_frame(&mut buffer).expect("PNG pixels");
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    buffer.truncate(info.buffer_size());
    (info.width, info.height, buffer)
}

#[test]
fn renders_every_frame_as_h264_yuv420p() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("h264");
    let output = dir.path().join("out.mp4");
    let mut job = RenderJob::new(fixture("animated.tsx"), &output);
    job.frames = Some(FrameRange::new(0, 9).unwrap().into());
    let summary = render(&job, |_| {}).expect("renders");
    assert_eq!(summary.frames, 10);
    assert_eq!(summary.painted, 10);
    assert_eq!(summary.deduped, 0);

    let info = probe(&output).expect("probes");
    assert_eq!(info.codec, "h264");
    assert_eq!((info.width, info.height), (320, 180));
    assert_eq!(info.pix_fmt, "yuv420p");
    assert_eq!(info.frames, 10);
    assert_eq!(info.fps.as_arg(), "30/1");
    assert_eq!(info.color_space.as_deref(), Some("bt709"));
    assert!(!info.has_audio);
    assert!(partial_files(dir.path()).is_empty(), "the partial video is renamed into place");
}

#[test]
fn held_frames_are_written_without_repainting() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("held");
    let output = dir.path().join("static.mp4");
    let mut job = RenderJob::new(fixture("static.tsx"), &output);
    job.frames = Some(FrameRange::new(0, 19).unwrap().into());
    let summary = render(&job, |_| {}).expect("renders");
    assert_eq!(summary.frames, 20);
    assert_eq!(summary.painted, 1, "a static composition paints once");
    assert_eq!(summary.deduped, 19);

    let info = probe(&output).expect("probes");
    assert_eq!(info.frames, 20, "every held frame still reaches the file");
}

#[test]
fn still_matches_known_pixels() {
    let dir = scratch("still");
    let output = dir.path().join("frame.png");
    let mut job = StillJob::new(fixture("static.tsx"), &output);
    job.frame = 5;
    let summary = render_still(&job).expect("renders");
    assert_eq!((summary.width, summary.height), (320, 180));
    assert_eq!(summary.frame, 5);

    let (width, height, pixels) = decode_png(&output);
    assert_eq!((width, height), (320, 180));
    let pixel = |x: u32, y: u32| -> [u8; 4] {
        let offset = ((y * width + x) * 4) as usize;
        pixels[offset..offset + 4].try_into().expect("four bytes")
    };
    assert_eq!(pixel(10, 10), [255, 0, 0, 255], "the red column");
    assert_eq!(pixel(200, 10), [0, 255, 0, 255], "the green quadrant");
    assert_eq!(pixel(200, 120), [0, 0, 255, 255], "the blue quadrant");
    assert_eq!(pixel(300, 170), [0, 0, 255, 255], "the last pixel row is painted");
}

#[test]
fn a_frame_range_steps_the_engine_from_zero_and_hashes_each_frame() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("range");
    let output = dir.path().join("range.mp4");
    let hashes = dir.path().join("hashes.txt");
    let mut job = RenderJob::new(fixture("animated.tsx"), &output);
    job.frames = Some(FrameRange::new(5, 7).unwrap().into());
    job.frame_hashes = Some(hashes.clone());
    let summary = render(&job, |_| {}).expect("renders");
    assert_eq!(summary.frames, 3);

    let info = probe(&output).expect("probes");
    assert_eq!(info.frames, 3);
    let lines = read_hashes(&hashes);
    assert_eq!(lines.len(), 3);
    assert!(lines[0].starts_with("00005 "), "{}", lines[0]);
    assert!(lines[1].starts_with("00006 "), "{}", lines[1]);
    assert!(lines[2].starts_with("00007 "), "{}", lines[2]);
}

#[test]
fn the_worker_count_does_not_change_a_pixel() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("workers");
    let render_at = |workers: usize| -> (PathBuf, PathBuf) {
        let output = dir.path().join(format!("workers-{workers}.mp4"));
        let hashes = dir.path().join(format!("workers-{workers}.txt"));
        let mut job = RenderJob::new(fixture("animated.tsx"), &output);
        job.concurrency = Some(workers);
        job.frame_hashes = Some(hashes.clone());
        // VideoToolbox is not bit-stable under load; the frame pixels still are.
        job.hardware = nsh_media::Hardware::Software;
        let summary = render(&job, |_| {}).expect("renders");
        assert_eq!(summary.frames, 12);
        (output, hashes)
    };
    let (one, one_hashes) = render_at(1);
    let (four, four_hashes) = render_at(4);
    assert_eq!(read_hashes(&one_hashes), read_hashes(&four_hashes), "RGBA hashes");
    assert_eq!(framemd5(&one), framemd5(&four), "decoded video hashes");
}

#[test]
fn audio_clips_are_muxed() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("audio");
    let status = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=1"])
        .args(["-ac", "1", "-ar", "22050", "-c:a", "pcm_s16le"])
        .arg(dir.path().join("clip.wav"))
        .status()
        .expect("ffmpeg runs");
    assert!(status.success());
    std::fs::write(
        dir.path().join("video.tsx"),
        r##"import { mount, Text } from "nsh";
import { AbsoluteFill, Audio, Composition, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ color: "#ffffff" }}>{`frame ${frame()}`}</Text>
      <Audio src="clip.wav" volume={0.4} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="audio" width={320} height={180} fps={30} durationInFrames={30} component={Scene} />);
"##,
    )
    .unwrap();

    let output = dir.path().join("audio.mp4");
    let mut job = RenderJob::new(dir.path().join("video.tsx"), &output);
    job.frames = Some(FrameRange::new(0, 29).unwrap().into());
    render(&job, |_| {}).expect("renders");
    let info = probe(&output).expect("probes");
    assert!(info.has_audio);
    assert_eq!(info.frames, 30);
}

#[test]
fn init_scaffolds_a_project_that_renders() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("init");
    let project = dir.path().join("demo");
    let scaffolded = scaffold(&project, false).expect("scaffolds");
    for name in ["video.tsx", "nsh.json", "README.md", ".gitignore"] {
        assert!(project.join(name).is_file(), "{name}");
    }
    assert_eq!(scaffolded.files.len(), 4);
    // A second scaffold refuses to clobber the files without --force.
    assert!(scaffold(&project, false).is_err());
    assert!(scaffold(&project, true).is_ok());

    let still = project.join("poster.png");
    let mut still_job = StillJob::new(project.join("video.tsx"), &still);
    still_job.frame = 60;
    still_job.scale = 0.5;
    let summary = render_still(&still_job).expect("renders");
    assert_eq!((summary.width, summary.height), (960, 540));
    let (width, height, _) = decode_png(&still);
    assert_eq!((width, height), (960, 540));

    let video = project.join("out.mp4");
    let mut job = RenderJob::new(project.join("video.tsx"), &video);
    job.frames = Some(FrameRange::new(0, 1).unwrap().into());
    job.scale = 0.25;
    job.concurrency = Some(2);
    render(&job, |_| {}).expect("renders");
    let info = probe(&video).expect("probes");
    assert_eq!((info.width, info.height), (480, 270));
    assert_eq!(info.frames, 2);
}

#[test]
fn frames_write_a_png_sequence() {
    let dir = scratch("frames");
    let output = dir.path().join("frames");
    let mut job = FramesJob::new(fixture("animated.tsx"), &output);
    job.frames = Some(FrameRange::new(0, 2).unwrap().into());
    job.scale = 0.5;
    job.concurrency = Some(2);
    let summary = render_frames(&job, |_| {}).expect("renders");
    assert_eq!(summary.frames, 3);
    for index in 0..3 {
        let path = output.join(format!("frame-{index:05}.png"));
        assert!(path.is_file(), "{}", path.display());
        assert_eq!(decode_png(&path).0, 160);
    }
}

#[test]
fn a_static_png_sequence_writes_every_frame() {
    let dir = scratch("frames-static");
    let output = dir.path().join("frames");
    let mut job = FramesJob::new(fixture("static.tsx"), &output);
    job.frames = Some(FrameRange::new(0, 2).unwrap().into());
    job.concurrency = Some(2);
    let summary = render_frames(&job, |_| {}).expect("renders");
    assert_eq!(summary.frames, 3);

    let mut frames = Vec::new();
    for index in 0..3 {
        let path = output.join(format!("frame-{index:05}.png"));
        assert!(path.is_file(), "{}", path.display());
        frames.push(decode_png(&path));
    }
    assert_eq!(frames[1], frames[0], "a held frame is painted again, not reused");
    assert_eq!(frames[2], frames[0], "a held frame is painted again, not reused");
}

#[test]
fn a_missing_output_parent_returns_a_typed_error_instead_of_hanging() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("missing-parent");
    let output = dir.path().join("missing").join("out.mp4");
    // More frames than the engine can enqueue before the painters notice the encoder is gone.
    let entry = dir.path().join("video.tsx");
    std::fs::write(
        &entry,
        r##"import { mount } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

mount(() => (
  <Composition id="main" width={64} height={64} fps={30} durationInFrames={10000} component={() => <AbsoluteFill />} />
));
"##,
    )
    .unwrap();
    let mut job = RenderJob::new(&entry, &output);
    job.hardware = nsh_media::Hardware::Software;

    let (sender, receiver) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let code = render(&job, |_| {}).map(|_| ()).map_err(|error| error.code());
        let _ = sender.send(code);
    });
    match receiver.recv_timeout(std::time::Duration::from_secs(60)) {
        Ok(Ok(())) => panic!("a render into a missing directory must fail"),
        Ok(Err(code)) => assert_eq!(code, "ERR_MEDIA_FFMPEG_FAILED", "ffmpeg's own error is reported"),
        Err(_) => panic!("the render hung on a missing output directory"),
    }
    if worker.is_finished() {
        worker.join().expect("the render thread finishes");
    }
}

#[test]
fn a_frame_range_muxes_the_audio_inside_it() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("audio-range");
    let status = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=1"])
        .args(["-ac", "1", "-ar", "22050", "-c:a", "pcm_s16le"])
        .arg(dir.path().join("clip.wav"))
        .status()
        .expect("ffmpeg runs");
    assert!(status.success());
    std::fs::write(
        dir.path().join("video.tsx"),
        r##"import { mount, Text } from "nsh";
import { AbsoluteFill, Audio, Composition, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ color: "#ffffff" }}>{`frame ${frame()}`}</Text>
      <Audio src="clip.wav" from={30} volume={0.8} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="audio" width={320} height={180} fps={30} durationInFrames={60} component={Scene} />);
"##,
    )
    .unwrap();

    let partial = dir.path().join("partial.mp4");
    let mut job = RenderJob::new(dir.path().join("video.tsx"), &partial);
    job.frames = Some(FrameRange::new(30, 59).unwrap().into());
    job.hardware = nsh_media::Hardware::Software;
    render(&job, |_| {}).expect("renders");
    assert_eq!(probe(&partial).expect("probes").frames, 30);
    let peak = max_volume(&partial, "anull");
    assert!(peak > -40.0, "the tone at frame 30 plays from the start of the range, peak {peak} dB");
}

#[test]
fn a_volume_function_fades_the_sound_out() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("audio-fade");
    let status = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=1"])
        .args(["-ac", "1", "-ar", "22050", "-c:a", "pcm_s16le"])
        .arg(dir.path().join("clip.wav"))
        .status()
        .expect("ffmpeg runs");
    assert!(status.success());
    std::fs::write(
        dir.path().join("video.tsx"),
        r##"import { mount, Text } from "nsh";
import { AbsoluteFill, Audio, Composition, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ color: "#ffffff" }}>{`frame ${frame()}`}</Text>
      <Audio src="clip.wav" volume={(f) => 1 - f / 29} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="audio" width={320} height={180} fps={30} durationInFrames={30} component={Scene} />);
"##,
    )
    .unwrap();

    let output = dir.path().join("fade.mp4");
    let mut job = RenderJob::new(dir.path().join("video.tsx"), &output);
    job.hardware = nsh_media::Hardware::Software;
    render(&job, |_| {}).expect("renders");
    let start = max_volume(&output, "atrim=end=0.25");
    let end = max_volume(&output, "atrim=start=0.75");
    assert!(end < start - 6.0, "the sound ends at {end} dB, after starting at {start} dB");
}

#[test]
fn out_of_range_concurrency_is_rejected() {
    let dir = scratch("bad-concurrency");
    for value in [0, 257, usize::MAX] {
        let mut job = RenderJob::new(fixture("static.tsx"), dir.path().join(format!("out-{value}.mp4")));
        job.concurrency = Some(value);
        let error = render(&job, |_| {}).expect_err("out-of-range concurrency fails");
        assert_eq!(error.code(), "ERR_MOTION_INVALID", "{value}: {error}");
        assert!(error.to_string().contains("concurrency"), "{value}: {error}");
    }
}

#[test]
fn props_override_the_composition_defaults() {
    let dir = scratch("props");
    std::fs::write(
        dir.path().join("tone.tsx"),
        r##"import { mount } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene(props: { tone: string; marker: number }) {
  return (
    <AbsoluteFill style={{ backgroundColor: props.tone }}>
      <AbsoluteFill style={{ left: props.marker, top: 0, width: 4, height: 4, backgroundColor: "#ffffff" }} />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="tone"
    width={64}
    height={64}
    fps={30}
    durationInFrames={2}
    defaultProps={{ tone: "#ff0000", marker: 0 }}
    component={Scene}
  />
));
"##,
    )
    .unwrap();
    let output = dir.path().join("tone.png");
    let mut job = StillJob::new(dir.path().join("tone.tsx"), &output);
    job.props = Some(serde_json::json!({ "tone": "#00ff00", "marker": 32 }));
    job.frame = 0;
    render_still(&job).expect("renders");
    let (_, _, pixels) = decode_png(&output);
    let pixel = |x: usize, y: usize| -> [u8; 4] { pixels[(y * 64 + x) * 4..][..4].try_into().unwrap() };
    assert_eq!(pixel(10, 10), [0, 255, 0, 255], "the override is the background");
    assert_eq!(pixel(33, 1), [255, 255, 255, 255], "the default is replaced entirely");
}

#[test]
fn a_bad_frame_range_names_the_composition_length() {
    let dir = scratch("bad-range");
    let output = dir.path().join("out.mp4");
    let mut job = RenderJob::new(fixture("animated.tsx"), &output);
    job.frames = Some(FrameRange::new(0, 99).unwrap().into());
    let error = render(&job, |_| {}).expect_err("a range past the end fails");
    assert_eq!(error.code(), "ERR_MOTION_INVALID");
    assert!(error.to_string().contains("12 frames"), "{error}");
}

#[test]
fn frames_render_progress_and_report_it() {
    let dir = scratch("progress");
    let output = dir.path().join("progress.mp4");
    let mut job = RenderJob::new(fixture("static.tsx"), &output);
    job.frames = Some(FrameRange::new(0, 4).unwrap().into());
    let calls = std::sync::Arc::new(AtomicU32::new(0));
    let counter = calls.clone();
    render(&job, move |progress| {
        assert_eq!(progress.total, 5);
        assert!(progress.done() <= progress.total);
        counter.fetch_add(1, Ordering::Relaxed);
    })
    .expect("renders");
    assert!(calls.load(Ordering::Relaxed) >= 5);
}

#[test]
fn a_range_of_held_frames_is_renumbered_for_the_encoder() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("range-held");
    let output = dir.path().join("held.mp4");
    let hashes = dir.path().join("held.txt");
    let mut job = RenderJob::new(fixture("static.tsx"), &output);
    job.frames = Some(FrameRange::new(5, 9).unwrap().into());
    job.frame_hashes = Some(hashes.clone());
    let summary = render(&job, |_| {}).expect("renders");
    assert_eq!((summary.painted, summary.deduped), (1, 4));
    assert_eq!(probe(&output).expect("probes").frames, 5, "the encoder counts from 0");

    let lines = read_hashes(&hashes);
    assert_eq!(lines.len(), 5);
    let indexes: Vec<&str> = lines.iter().map(|line| &line[..5]).collect();
    assert_eq!(indexes, ["00005", "00006", "00007", "00008", "00009"]);
    let digest = lines[0].split_whitespace().nth(1).expect("a digest");
    assert!(lines.iter().all(|line| line.ends_with(digest)), "held frames repeat the pixels");
}

/// Files in `dir` whose name marks them as a partial video.
fn partial_files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.file_name().is_some_and(|name| name.to_string_lossy().contains(".partial")))
        .collect()
}

/// A composition far longer than any test renders, so a cancel always lands mid-render.
fn long_composition(dir: &Path) -> PathBuf {
    let entry = dir.join("long.tsx");
    std::fs::write(
        &entry,
        r##"import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#101820" }}>
      <Text style={{ color: "#ffffff" }}>{`frame ${frame()}`}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="long" width={320} height={180} fps={30} durationInFrames={10000} component={Scene} />);
"##,
    )
    .unwrap();
    entry
}

#[test]
fn a_cancelled_render_removes_its_partial_video_and_keeps_the_previous_one() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("cancelled");
    let entry = long_composition(dir.path());
    let output = dir.path().join("out.mp4");
    std::fs::write(&output, b"previous").unwrap();
    let mut job = RenderJob::new(&entry, &output);
    job.hardware = nsh_media::Hardware::Software;
    let cancel = job.cancel.clone();
    let started = std::time::Instant::now();
    let error = render(&job, move |progress| {
        if progress.done() >= 3 {
            cancel.cancel();
        }
    })
    .expect_err("a cancelled render fails");
    assert_eq!(error.code(), "ERR_MOTION_CANCELLED", "{error}");
    assert!(started.elapsed() < std::time::Duration::from_secs(60), "took {:?}", started.elapsed());
    assert_eq!(std::fs::read(&output).unwrap(), b"previous", "the previous output is untouched");
    assert!(partial_files(dir.path()).is_empty(), "the partial video is removed");
}

#[test]
fn a_render_cancelled_before_it_starts_writes_nothing() {
    let dir = scratch("cancel-first");
    let entry = long_composition(dir.path());
    let output = dir.path().join("out.mp4");
    let job = RenderJob::new(&entry, &output);
    job.cancel.cancel();
    let error = render(&job, |_| {}).expect_err("a render cancelled before it starts fails");
    assert_eq!(error.code(), "ERR_MOTION_CANCELLED", "{error}");
    assert!(!output.exists());
    assert!(partial_files(dir.path()).is_empty());
}

#[test]
fn a_cancelled_png_sequence_keeps_the_frames_it_wrote() {
    let dir = scratch("cancel-frames");
    let entry = long_composition(dir.path());
    let output = dir.path().join("frames");
    let mut job = FramesJob::new(&entry, &output);
    job.concurrency = Some(2);
    let cancel = job.cancel.clone();
    let error = render_frames(&job, move |progress| {
        if progress.done() >= 3 {
            cancel.cancel();
        }
    })
    .expect_err("a cancelled sequence fails");
    assert_eq!(error.code(), "ERR_MOTION_CANCELLED", "{error}");
    let written: Vec<PathBuf> = std::fs::read_dir(&output).unwrap().map(|entry| entry.unwrap().path()).collect();
    assert!(written.len() >= 3, "the frames written before the cancel stay: {written:?}");
    for path in &written {
        // Every file is a whole PNG: the painters never stop in the middle of one.
        decode_png(path);
    }
}

#[test]
fn a_cancelled_render_leaves_an_unrelated_partial_file_alone() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("unrelated");
    let entry = long_composition(dir.path());
    let output = dir.path().join("demo.mp4");
    let unrelated = dir.path().join("demo.partial.mp4");
    std::fs::write(&unrelated, b"mine").unwrap();
    let mut job = RenderJob::new(&entry, &output);
    job.hardware = nsh_media::Hardware::Software;
    let cancel = job.cancel.clone();
    let error = render(&job, move |progress| {
        if progress.done() >= 3 {
            cancel.cancel();
        }
    })
    .expect_err("a cancelled render fails");
    assert_eq!(error.code(), "ERR_MOTION_CANCELLED", "{error}");
    assert_eq!(std::fs::read(&unrelated).unwrap(), b"mine", "a file the render did not start is never removed");
    assert!(!output.exists());
}

#[test]
fn an_output_that_is_a_directory_fails_before_anything_is_written() {
    let dir = scratch("output-dir");
    let entry = long_composition(dir.path());
    let output = dir.path().join("taken");
    std::fs::create_dir(&output).unwrap();
    std::fs::write(output.join("keep.txt"), b"keep").unwrap();
    let started = std::time::Instant::now();
    let error = render(&RenderJob::new(&entry, &output), |_| {}).expect_err("a directory is not an output");
    assert_eq!(error.code(), "ERR_MOTION_INVALID", "{error}");
    assert!(started.elapsed() < std::time::Duration::from_secs(60), "took {:?}", started.elapsed());
    assert_eq!(std::fs::read(output.join("keep.txt")).unwrap(), b"keep", "nothing in the directory is removed");
}

fn red_left_edge(pixels: &[u8], width: u32, row: u32) -> Option<u32> {
    (0..width).find(|&x| {
        let at = ((row * width + x) * 4) as usize;
        pixels[at] > 200 && pixels[at + 1] < 60 && pixels[at + 2] < 60
    })
}

#[test]
fn an_animated_frame_moves_a_box_by_the_frame_without_js() {
    let dir = scratch("animated-frame");
    let plain = dir.path().join("plain");
    let mut job = FramesJob::new(fixture("animated-frame.tsx"), &plain);
    job.composition = Some("box".to_owned());
    job.frames = Some(FrameRange::new(0, 9).unwrap().into());
    render_frames(&job, |_| {}).expect("renders");
    for frame in [0u32, 3, 7, 9] {
        let (width, _, pixels) = decode_png(&plain.join(format!("frame-{frame:05}.png")));
        assert_eq!(red_left_edge(&pixels, width, 5), Some(10 * frame), "the box at frame {frame}");
    }

    let nested = dir.path().join("nested");
    job.composition = Some("nested".to_owned());
    job.output = nested.clone();
    render_frames(&job, |_| {}).expect("renders");
    for frame in 0..10u32 {
        let (width, _, pixels) = decode_png(&nested.join(format!("frame-{frame:05}.png")));
        let expected = (frame >= 4).then(|| 10 * (frame - 4));
        assert_eq!(red_left_edge(&pixels, width, 5), expected, "the box in a sequence at frame {frame}");
    }
}

#[test]
fn a_loop_wraps_the_animated_frame_without_a_flash() {
    let dir = scratch("loop-animated");
    let check = |composition: &str, first: u32| {
        let output = dir.path().join(composition);
        let mut job = FramesJob::new(fixture("loop-animated.tsx"), &output);
        job.composition = Some(composition.to_owned());
        job.frames = Some(FrameRange::new(0, 119).unwrap().into());
        render_frames(&job, |_| {}).expect("renders");
        for frame in first..120 {
            let (width, _, pixels) = decode_png(&output.join(format!("frame-{frame:05}.png")));
            // The loop starts at the composition's frame 0, or at the sequence's from 30.
            let expected = 10 * ((frame - first) % 10);
            let left = red_left_edge(&pixels, width, 5);
            assert!(
                left.is_some_and(|x| x.abs_diff(expected) <= 1),
                "{composition} at frame {frame}: {left:?}, expected {expected}"
            );
        }
    };
    check("loop", 0);
    check("sequence", 30);
}

#[test]
fn a_frame_range_renders_the_same_pixels_as_the_whole_range() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("range-pixels");
    let hashes_of = |name: &str, range: FrameRange| -> Vec<String> {
        let output = dir.path().join(format!("{name}.mp4"));
        let hashes = dir.path().join(format!("{name}.txt"));
        let mut job = RenderJob::new(fixture("animated-frame.tsx"), &output);
        job.composition = Some("box".to_owned());
        job.frames = Some(range.into());
        job.frame_hashes = Some(hashes.clone());
        job.hardware = nsh_media::Hardware::Software;
        render(&job, |_| {}).expect("renders");
        read_hashes(&hashes)
    };
    let whole = hashes_of("whole", FrameRange::new(0, 9).unwrap());
    let part = hashes_of("part", FrameRange::new(5, 9).unwrap());
    assert_eq!(part.len(), 5);
    assert_eq!(part.as_slice(), &whole[5..], "the frames 5..9 of a range match the whole render");
}

#[test]
fn two_renders_to_one_output_do_not_share_a_partial_file() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("same-output");
    let entry = fixture("animated.tsx");
    let output = dir.path().join("shared.mp4");
    let renders: Vec<_> = (0..2)
        .map(|_| {
            let mut job = RenderJob::new(&entry, &output);
            job.frames = Some(FrameRange::new(0, 9).unwrap().into());
            job.hardware = nsh_media::Hardware::Software;
            std::thread::spawn(move || render(&job, |_| {}).map(|summary| summary.frames))
        })
        .collect();
    for handle in renders {
        let frames = handle.join().expect("the render thread finishes").expect("the render succeeds");
        assert_eq!(frames, 10);
    }
    assert_eq!(probe(&output).expect("probes").frames, 10);
    let leftovers: Vec<PathBuf> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.to_string_lossy().contains(".partial"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn a_canvas_image_that_is_missing_fails_the_render() {
    let dir = scratch("canvas-missing");
    let output = dir.path().join("frame.png");
    let job = StillJob::new(fixture("canvas-missing.tsx"), &output);
    let Err(error) = render_still(&job) else {
        panic!("a canvas that draws a missing image must fail the render");
    };
    assert!(matches!(error, supermotion::Error::Render(_)), "a render error: {error}");
    assert!(error.to_string().contains("missing.png"), "the error names the image: {error}");
}

/// One PNG still of composition `id` in `entry` at `frame`, decoded to (width, height, RGBA).
fn still(entry: &str, id: &str, frame: u32, blur: Option<MotionBlur>) -> (u32, u32, Vec<u8>) {
    let dir = scratch("still-helper");
    let output = dir.path().join("frame.png");
    let mut job = StillJob::new(fixture(entry), &output);
    job.composition = Some(id.to_owned());
    job.frame = frame;
    job.motion_blur = blur;
    render_still(&job).expect("renders");
    decode_png(&output)
}

/// The RGBA of the pixel at (`x`, `y`) in a decoded image `width` pixels wide.
fn pixel_at(width: u32, pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * width + x) * 4) as usize;
    pixels[offset..offset + 4].try_into().expect("four bytes")
}

/// Asserts each channel of `actual` is within `tolerance` of `expected`.
fn assert_near(actual: [u8; 4], expected: [u8; 4], tolerance: i32, what: &str) {
    for channel in 0..4 {
        let diff = (i32::from(actual[channel]) - i32::from(expected[channel])).abs();
        assert!(diff <= tolerance, "{what}: {actual:?} is not near {expected:?}");
    }
}

/// Decodes one frame of `path` with ffmpeg as raw `pix_fmt` bytes.
fn decode_frame(path: &Path, pix_fmt: &str) -> Vec<u8> {
    let output = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", pix_fmt, "-"])
        .output()
        .expect("ffmpeg runs");
    assert!(output.status.success(), "decode failed: {}", String::from_utf8_lossy(&output.stderr));
    output.stdout
}

/// sRGB channel to linear light, in 0..=1.
fn linear(channel: u8) -> f64 {
    let c = f64::from(channel) / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

#[test]
fn a_transparent_background_keeps_alpha_in_a_png_still() {
    let (width, _, pixels) = still("alpha-box.tsx", "alpha", 0, None);
    assert_eq!(pixel_at(width, &pixels, 5, 5)[3], 0, "nothing is drawn outside the box");
    let inside = pixel_at(width, &pixels, 80, 80);
    assert!((120..=136).contains(&inside[3]), "{inside:?}");
    assert!(inside[0] > 240 && inside[1] < 16 && inside[2] < 16, "{inside:?}");
}

#[test]
fn a_jpeg_still_composites_a_transparent_background_over_black() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("jpeg-still");
    let output = dir.path().join("frame.jpg");
    let mut job = StillJob::new(fixture("alpha-box.tsx"), &output);
    job.composition = Some("alpha".to_owned());
    job.format = ImageFormat::Jpeg { quality: 90 };
    render_still(&job).expect("renders");
    let bytes = std::fs::read(&output).expect("the JPEG");
    assert_eq!(&bytes[..2], &[0xff, 0xd8], "a JPEG starts with its SOI marker");
    let rgb = decode_frame(&output, "rgb24");
    let at = |x: usize, y: usize| -> [u8; 3] {
        let offset = (y * 320 + x) * 3;
        [rgb[offset], rgb[offset + 1], rgb[offset + 2]]
    };
    // Half-covered red over black is red at half strength; the rest is black.
    let inside = at(80, 80);
    assert!(inside[0].abs_diff(128) <= 12 && inside[1] <= 12 && inside[2] <= 12, "{inside:?}");
    assert!(at(5, 5).iter().all(|&channel| channel <= 6), "{:?}", at(5, 5));
}

#[test]
fn a_jpeg_quality_outside_one_to_one_hundred_is_rejected() {
    let dir = scratch("jpeg-quality");
    let mut job = FramesJob::new(fixture("alpha-box.tsx"), dir.path().join("frames"));
    job.format = ImageFormat::Jpeg { quality: 0 };
    let error = render_frames(&job, |_| {}).expect_err("quality 0 is not a JPEG");
    assert_eq!(error.code(), "ERR_MOTION_INVALID", "{error}");
}

#[test]
fn a_prores_4444_render_keeps_a_half_transparent_box_as_alpha() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("prores-alpha");
    let output = dir.path().join("alpha.mov");
    let mut job = RenderJob::new(fixture("alpha-box.tsx"), &output);
    job.codec = Codec::ProRes4444;
    job.composition = Some("alpha".to_owned());
    job.frames = Some(FrameRange::new(0, 0).unwrap().into());
    render(&job, |_| {}).expect("renders");
    // Decoders name ProRes 4444 10 or 12 bits; both keep the alpha plane.
    assert!(probe(&output).expect("probes").pix_fmt.starts_with("yuva444p"));
    let rgba = decode_frame(&output, "rgba");
    let at = |x: usize, y: usize| -> [u8; 4] {
        let offset = (y * 320 + x) * 4;
        rgba[offset..offset + 4].try_into().expect("four bytes")
    };
    assert!(at(5, 5)[3] <= 4, "{:?}", at(5, 5));
    let inside = at(80, 80);
    assert!((120..=136).contains(&inside[3]), "{inside:?}");
    assert!(inside[0] > 200 && inside[1] < 40 && inside[2] < 40, "{inside:?}");
}

#[test]
fn an_h264_render_composites_a_transparent_background_over_black() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("h264-alpha");
    let output = dir.path().join("alpha.mp4");
    let mut job = RenderJob::new(fixture("alpha-box.tsx"), &output);
    job.composition = Some("alpha".to_owned());
    job.frames = Some(FrameRange::new(0, 0).unwrap().into());
    render(&job, |_| {}).expect("renders");
    let rgb = decode_frame(&output, "rgb24");
    let at = |x: usize, y: usize| -> [u8; 3] {
        let offset = (y * 320 + x) * 3;
        [rgb[offset], rgb[offset + 1], rgb[offset + 2]]
    };
    assert!(at(5, 5).iter().all(|&channel| channel <= 8), "{:?}", at(5, 5));
    let inside = at(80, 80);
    assert!(inside[0].abs_diff(128) <= 12 && inside[1] <= 12 && inside[2] <= 12, "{inside:?}");
}

#[test]
fn a_static_composition_gives_the_same_pixels_with_motion_blur() {
    let plain = still("static.tsx", "static", 5, None);
    let blurred = still("static.tsx", "static", 5, Some(MotionBlur::new(8, 180.0).unwrap()));
    assert_eq!(plain, blurred);
}

#[test]
fn a_moving_box_blurs_across_its_shutter_and_keeps_its_light() {
    // Four sub-frames put the 20 px box at x = 80, 90, 100 and 110, so a column is lit by the share of
    // them that covers it: a quarter at x = 85, a half at 95, a quarter at 125.
    let (width, _, pixels) = still("motion-box.tsx", "box", 2, Some(MotionBlur::new(4, 360.0).unwrap()));
    let red = |x: u32| pixel_at(width, &pixels, x, 50)[0];
    assert_eq!(red(60), 0);
    assert_eq!(red(135), 0);
    assert!((135..=139).contains(&red(85)), "a quarter lit: {}", red(85));
    assert!((186..=190).contains(&red(95)), "half lit: {}", red(95));
    assert!((135..=139).contains(&red(125)), "a quarter lit: {}", red(125));
    // Each sub-frame's box is 400 px of full light, so the blurred frame keeps 400 units in linear light.
    let light: f64 = pixels.as_chunks::<4>().0.iter().map(|pixel| linear(pixel[0])).sum();
    assert!((light - 400.0).abs() / 400.0 < 0.02, "linear light {light}");
}

fn columns_where(width: u32, pixels: &[u8], matches: impl Fn([u8; 4]) -> bool) -> (u32, u32) {
    let columns: Vec<u32> = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, pixel)| matches(**pixel))
        .map(|(index, _)| index as u32 % width)
        .collect();
    (*columns.iter().min().expect("some pixels match"), *columns.iter().max().expect("some pixels match"))
}

fn painted_columns(width: u32, pixels: &[u8]) -> Vec<bool> {
    let mut columns = vec![false; width as usize];
    for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
        if (pixel[0] | pixel[1] | pixel[2]) != 0 {
            columns[index % width as usize] = true;
        }
    }
    columns
}

const WIDEST_LETTER_GAP: usize = 5;

fn word_columns(columns: &[bool]) -> Vec<(usize, usize)> {
    let mut words: Vec<(usize, usize)> = Vec::new();
    for (x, _) in columns.iter().enumerate().filter(|(_, lit)| **lit) {
        match words.last_mut() {
            Some((_, last)) if x - *last <= WIDEST_LETTER_GAP + 1 => *last = x,
            _ => words.push((x, x)),
        }
    }
    words
}

fn region_pixels(width: u32, pixels: &[u8], (left, right): (usize, usize)) -> Vec<[u8; 4]> {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(index, _)| (left..=right).contains(&(index % width as usize)))
        .map(|(_, pixel)| *pixel)
        .collect()
}

#[test]
fn the_active_caption_word_takes_its_colour_without_moving_the_row() {
    let (width, _, first) = still("../captions.tsx", "captions", 15, None);
    let (_, _, second) = still("../captions.tsx", "captions", 45, None);
    let words = word_columns(&painted_columns(width, &first));
    assert_eq!(words.len(), 2, "ONE and TWO are two runs of columns: {words:?}");
    assert_eq!(words, word_columns(&painted_columns(width, &second)), "the words keep their columns");
    let (one, two) = (words[0], words[1]);
    let mask = |pixels: &[u8], region: (usize, usize)| -> Vec<bool> {
        region_pixels(width, pixels, region).iter().map(|pixel| (pixel[0] | pixel[1] | pixel[2]) != 0).collect()
    };
    assert_eq!(mask(&first, one), mask(&second, one), "ONE paints the same pixels when it is inactive");
    assert_eq!(mask(&first, two), mask(&second, two), "TWO paints the same pixels when it is inactive");
    let red = |pixel: &[u8; 4]| pixel[0] > 200 && pixel[1] < 60 && pixel[2] < 60;
    let reds = |pixels: &[u8], region: (usize, usize)| region_pixels(width, pixels, region).iter().any(red);
    assert!(reds(&first, one) && !reds(&first, two), "ONE is the active word at frame 15");
    assert!(!reds(&second, one) && reds(&second, two), "TWO is the active word at frame 45");
}

#[test]
fn captions_show_white_words_with_the_yellow_active_word_by_default() {
    let (width, _, pixels) = still("../captions.tsx", "captions-default", 15, None);
    let yellow = columns_where(width, &pixels, |pixel| pixel[0] > 200 && pixel[1] > 170 && pixel[2] < 90);
    let white = columns_where(width, &pixels, |pixel| pixel[..3].iter().all(|&channel| channel > 240));
    assert!(yellow.1 < white.0, "the active word is yellow and left of the white one: {yellow:?} and {white:?}");
}

#[test]
fn a_blurred_render_is_identical_for_any_painter_count() {
    let dir = scratch("blur-painters");
    let blur = MotionBlur::new(4, 360.0).unwrap();
    let mut folders = Vec::new();
    for workers in [1, 4] {
        let folder = dir.path().join(format!("frames-{workers}"));
        let mut job = FramesJob::new(fixture("motion-box.tsx"), &folder);
        job.composition = Some("box".to_owned());
        job.frames = Some(FrameRange::new(0, 5).unwrap().into());
        job.concurrency = Some(workers);
        job.motion_blur = Some(blur);
        render_frames(&job, |_| {}).expect("renders");
        folders.push(folder);
    }
    for index in 0..6 {
        let name = format!("frame-{index:05}.png");
        let serial = std::fs::read(folders[0].join(&name)).expect("a frame");
        let parallel = std::fs::read(folders[1].join(&name)).expect("a frame");
        assert!(serial == parallel, "{name} differs between 1 and 4 painters");
    }
}

#[test]
fn a_static_composition_with_motion_blur_paints_once_and_holds_the_rest() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("blur-held");
    let output = dir.path().join("static.mp4");
    let mut job = RenderJob::new(fixture("static.tsx"), &output);
    job.frames = Some(FrameRange::new(0, 19).unwrap().into());
    job.motion_blur = Some(MotionBlur::new(4, 180.0).unwrap());
    let summary = render(&job, |_| {}).expect("renders");
    assert_eq!(summary.painted, 1, "every sub-frame of every frame repeats");
    assert_eq!(summary.deduped, 19);
}

#[test]
fn motion_blur_outside_its_bounds_is_an_error() {
    for (samples, shutter) in [(0, 180.0), (65, 180.0), (4, 0.0), (4, 361.0)] {
        assert!(MotionBlur::new(samples, shutter).is_err(), "{samples} samples at {shutter} degrees");
    }
    let dir = scratch("blur-bounds");
    let mut job = StillJob::new(fixture("motion-box.tsx"), dir.path().join("frame.png"));
    job.motion_blur = Some(MotionBlur { samples: 65, shutter_angle: 180.0 });
    let error = render_still(&job).expect_err("65 samples are refused");
    assert_eq!(error.code(), "ERR_MOTION_INVALID", "{error}");
}

#[test]
fn a_stuck_delay_render_ends_when_the_render_is_cancelled() {
    let dir = scratch("cancel-hang");
    let job = StillJob::new(fixture("hang-composition.tsx"), dir.path().join("stuck.png"));
    let cancel = job.cancel.clone();
    let stopper = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        cancel.cancel();
    });
    let started = Instant::now();
    let error = render_still(&job).expect_err("the stuck frame is cancelled");
    stopper.join().expect("the stopper thread");
    assert!(started.elapsed() < Duration::from_secs(5), "waited {:?}", started.elapsed());
    assert_eq!(error.code(), "ERR_MOTION_CANCELLED", "{error}");
}

#[test]
fn a_fade_is_half_and_half_at_the_midpoint() {
    let (width, _, pixels) = still("transition-fade.tsx", "fade", 15, None);
    assert_near(pixel_at(width, &pixels, 160, 90), [64, 0, 128, 255], 3, "fade");
}

#[test]
fn a_custom_transition_gets_the_progress_and_the_entering_flag() {
    let (width, _, pixels) = still("transition-custom.tsx", "custom", 15, None);
    assert_near(pixel_at(width, &pixels, 160, 90), [64, 0, 128, 255], 3, "custom");
}

#[test]
fn a_slide_moves_the_entering_item_in_from_the_left() {
    let (width, _, pixels) = still("transition-slide.tsx", "slide", 15, None);
    assert_near(pixel_at(width, &pixels, 80, 90), [0, 0, 255, 255], 3, "the entering item on the left");
    assert_near(pixel_at(width, &pixels, 240, 90), [255, 0, 0, 255], 3, "the leaving item on the right");
}

#[test]
fn a_wipe_reveals_the_entering_item_from_the_top() {
    let (width, _, pixels) = still("transition-wipe.tsx", "wipe", 15, None);
    assert_near(pixel_at(width, &pixels, 160, 45), [0, 0, 255, 255], 3, "revealed above the midline");
    assert_near(pixel_at(width, &pixels, 160, 135), [255, 0, 0, 255], 3, "not yet revealed below it");
}

#[test]
fn a_zoom_scales_both_items_at_the_midpoint() {
    let (width, _, pixels) = still("transition-zoom.tsx", "zoom", 15, None);
    assert_near(pixel_at(width, &pixels, 160, 90), [64, 0, 128, 255], 3, "the centre");
    // The leaving item, at 1.25 scale, still covers the corner; the entering one, at 0.75, does not.
    assert_near(pixel_at(width, &pixels, 2, 2), [128, 0, 0, 255], 3, "the corner");
}

#[test]
fn a_translucent_background_is_not_composited_twice() {
    // The painter clears to (255, 255, 255, 128); flattened once over black that is 128, twice it would be 192.
    let (width, _, pixels) = still("alpha-translucent.tsx", "translucent", 0, None);
    assert!(pixel_at(width, &pixels, 160, 90)[3].abs_diff(128) <= 1, "the painted background keeps its alpha");
    let jpeg_dir = scratch("translucent-jpeg");
    let jpeg = jpeg_dir.path().join("frame.jpg");
    let mut job = StillJob::new(fixture("alpha-translucent.tsx"), &jpeg);
    job.composition = Some("translucent".to_owned());
    job.format = ImageFormat::Jpeg { quality: 95 };
    render_still(&job).expect("renders");
    if have_ffmpeg() {
        let rgb = decode_frame(&jpeg, "rgb24");
        let offset = (90 * 320 + 160) * 3;
        for channel in &rgb[offset..offset + 3] {
            assert!(channel.abs_diff(128) <= 6, "JPEG centre channel {channel}, not near 128");
        }
    }
}

#[test]
fn an_h264_frame_of_a_translucent_background_is_not_composited_twice() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("translucent-h264");
    let output = dir.path().join("translucent.mp4");
    let mut job = RenderJob::new(fixture("alpha-translucent.tsx"), &output);
    job.composition = Some("translucent".to_owned());
    job.frames = Some(FrameRange::new(0, 0).unwrap().into());
    render(&job, |_| {}).expect("renders");
    let rgb = decode_frame(&output, "rgb24");
    let offset = (90 * 320 + 160) * 3;
    for channel in &rgb[offset..offset + 3] {
        assert!(channel.abs_diff(128) <= 6, "H.264 centre channel {channel}, not near 128");
    }
}

#[test]
fn a_blurred_range_renders_the_same_frames_as_the_whole_range() {
    let dir = scratch("blur-range");
    let full = dir.path().join("full");
    let mut job = FramesJob::new(fixture("motion-long.tsx"), &full);
    job.composition = Some("long".to_owned());
    job.frames = Some(FrameRange::new(0, 20).unwrap().into());
    job.motion_blur = Some(MotionBlur::new(4, 180.0).unwrap());
    render_frames(&job, |_| {}).expect("renders the whole range");
    let part = dir.path().join("part");
    job.output = part.clone();
    job.frames = Some(FrameRange::new(10, 20).unwrap().into());
    render_frames(&job, |_| {}).expect("renders the late range");
    for index in 10..=20 {
        let name = format!("frame-{index:05}.png");
        let whole = std::fs::read(full.join(&name)).expect("a frame of the whole render");
        let ranged = std::fs::read(part.join(&name)).expect("a frame of the range");
        assert!(whole == ranged, "{name} differs between the whole render and the range");
    }
}

#[test]
fn a_blurred_render_stops_quickly_when_cancelled() {
    let dir = scratch("blur-cancel");
    let mut job = FramesJob::new(fixture("motion-long.tsx"), dir.path().join("frames"));
    job.composition = Some("long".to_owned());
    job.motion_blur = Some(MotionBlur::new(64, 360.0).unwrap());
    let cancel = job.cancel.clone();
    let stopper = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        cancel.cancel();
    });
    let started = Instant::now();
    let error = render_frames(&job, |_| {}).expect_err("the render is cancelled");
    stopper.join().expect("the stopper thread");
    assert!(started.elapsed() < Duration::from_secs(5), "waited {:?}", started.elapsed());
    assert_eq!(error.code(), "ERR_MOTION_CANCELLED", "{error}");
}

#[test]
fn a_vp9_render_with_a_transparent_background_keeps_its_alpha() {
    if !have_ffmpeg() {
        return;
    }
    let encoders = Command::new(ffmpeg_binary()).args(["-hide_banner", "-encoders"]).output().expect("ffmpeg runs");
    if !String::from_utf8_lossy(&encoders.stdout).contains("libvpx-vp9") {
        eprintln!("skipping: ffmpeg has no libvpx-vp9");
        return;
    }
    let dir = scratch("vp9-alpha");
    let output = dir.path().join("alpha.webm");
    let mut job = RenderJob::new(fixture("alpha-box.tsx"), &output);
    job.codec = Codec::Vp9;
    job.composition = Some("alpha".to_owned());
    job.frames = Some(FrameRange::new(0, 0).unwrap().into());
    render(&job, |_| {}).expect("renders");
    let decoded = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-c:v", "libvpx-vp9", "-i"])
        .arg(&output)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .output()
        .expect("ffmpeg runs");
    assert!(decoded.status.success(), "{}", String::from_utf8_lossy(&decoded.stderr));
    let rgba = decoded.stdout;
    let alpha = |x: usize, y: usize| rgba[(y * 320 + x) * 4 + 3];
    assert!(alpha(5, 5) <= 4, "outside the box: {}", alpha(5, 5));
    assert!((120..=136).contains(&alpha(80, 80)), "half-transparent box: {}", alpha(80, 80));
}

#[test]
fn renders_an_animated_gif_with_every_frame_and_no_sound() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("gif");
    let status = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=1"])
        .args(["-ac", "1", "-ar", "22050", "-c:a", "pcm_s16le"])
        .arg(dir.path().join("clip.wav"))
        .status()
        .expect("ffmpeg runs");
    assert!(status.success());
    std::fs::write(
        dir.path().join("video.tsx"),
        r##"import { mount, Text } from "nsh";
import { AbsoluteFill, Audio, Composition, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ color: "#ffffff" }}>{`frame ${frame()}`}</Text>
      <Audio src="clip.wav" volume={0.4} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="gif" width={320} height={180} fps={30} durationInFrames={30} component={Scene} />);
"##,
    )
    .unwrap();

    let output = dir.path().join("animated.gif");
    let mut job = RenderJob::new(dir.path().join("video.tsx"), &output);
    job.codec = Codec::Gif;
    job.frames = Some(FrameRange::new(0, 29).unwrap().into());
    let summary = render(&job, |_| {}).expect("renders");
    assert!(summary.audio_left_out, "the clip is the sound a GIF leaves out");
    let info = probe(&output).expect("probes");
    assert_eq!(info.codec, "gif");
    assert_eq!((info.width, info.height), (320, 180));
    assert_eq!(info.frames, 30);
    assert!(!info.has_audio);
    assert!(partial_files(dir.path()).is_empty(), "the partial video is renamed into place");
}

#[test]
fn a_gif_render_keeps_a_transparent_background() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("gif-alpha");
    let output = dir.path().join("alpha.gif");
    let mut job = RenderJob::new(fixture("alpha-box.tsx"), &output);
    job.codec = Codec::Gif;
    job.composition = Some("alpha".to_owned());
    job.frames = Some(FrameRange::new(0, 0).unwrap().into());
    render(&job, |_| {}).expect("renders");
    let decoded = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-i"])
        .arg(&output)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .output()
        .expect("ffmpeg runs");
    assert!(decoded.status.success(), "{}", String::from_utf8_lossy(&decoded.stderr));
    let rgba = decoded.stdout;
    let alpha = |x: usize, y: usize| rgba[(y * 320 + x) * 4 + 3];
    assert!(alpha(5, 5) <= 4, "outside the box: {}", alpha(5, 5));
}

#[test]
fn a_fade_switches_from_the_outgoing_item_to_the_entering_one_at_its_edges() {
    // Ten frames of overlap from frame 10. Before it only the red item shows; after it only the blue one.
    let red = [255, 0, 0, 255];
    let blue = [0, 0, 255, 255];
    let cases = [(9, red), (10, red), (19, [3, 0, 230, 255]), (20, blue)];
    for (frame, expected) in cases {
        let (width, _, pixels) = still("transition-fade.tsx", "fade", frame, None);
        assert_near(pixel_at(width, &pixels, 160, 90), expected, 6, &format!("fade at frame {frame}"));
    }
}

#[test]
fn a_wipe_reveals_from_the_left_the_right_and_the_bottom_at_the_midpoint() {
    let blue = [0, 0, 255, 255];
    let red = [255, 0, 0, 255];
    let (width, _, pixels) = still("transition-wipe-directions.tsx", "wipe-left", 15, None);
    assert_near(pixel_at(width, &pixels, 80, 90), blue, 3, "left: revealed on the left");
    assert_near(pixel_at(width, &pixels, 240, 90), red, 3, "left: not yet on the right");
    let (width, _, pixels) = still("transition-wipe-directions.tsx", "wipe-right", 15, None);
    assert_near(pixel_at(width, &pixels, 240, 90), blue, 3, "right: revealed on the right");
    assert_near(pixel_at(width, &pixels, 80, 90), red, 3, "right: not yet on the left");
    let (width, _, pixels) = still("transition-wipe-directions.tsx", "wipe-bottom", 15, None);
    assert_near(pixel_at(width, &pixels, 160, 135), blue, 3, "bottom: revealed below the midline");
    assert_near(pixel_at(width, &pixels, 160, 45), red, 3, "bottom: not yet above it");
}

fn font_fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fonts").join(name)
}

/// Renders `job` and returns a digest of each frame's PNG.
fn frame_digests(job: &FramesJob, frames: u32) -> Vec<String> {
    render_frames(job, |_| {}).expect("renders");
    (0..frames)
        .map(|index| {
            let png = std::fs::read(job.output.join(format!("frame-{index:05}.png"))).expect("a frame PNG");
            blake3::hash(&png).to_hex().to_string()
        })
        .collect()
}

#[test]
fn an_imported_font_draws_the_face_its_family_names() {
    let dir = scratch("imported-font");
    let render_named = |name: &str| {
        let mut job = FramesJob::new(font_fixture(name), dir.path().join(name));
        job.frames = Some(FrameRange::new(0, 1).unwrap().into());
        job.concurrency = Some(1);
        frame_digests(&job, 2)
    };
    assert_eq!(render_named("imported.tsx"), render_named("inter-bold.tsx"));
}

#[test]
fn a_font_registered_at_frame_3_changes_frames_from_3_on_and_not_before() {
    let dir = scratch("late-font");
    let render_named = |name: &str, workers: usize| {
        let mut job = FramesJob::new(font_fixture(name), dir.path().join(format!("{name}-{workers}")));
        job.frames = Some(FrameRange::new(0, 5).unwrap().into());
        job.concurrency = Some(workers);
        frame_digests(&job, 6)
    };
    let late = render_named("late.tsx", 1);
    let unregistered = render_named("unregistered.tsx", 1);
    assert_eq!(late[..3], unregistered[..3], "frames before the registration keep the fallback");
    assert_ne!(late[3..], unregistered[3..], "frames from the registration use the font");
    assert_eq!(late, render_named("late.tsx", 4), "the painter count does not change a frame");
}

#[test]
fn a_font_registered_at_frame_3_under_motion_blur_keeps_the_frames_before_it() {
    let dir = scratch("late-font-blur");
    let blur = MotionBlur::new(5, 360.0).unwrap();
    let render_named = |name: &str, workers: usize, motion: Option<MotionBlur>| {
        let folder = dir.path().join(format!("{name}-{workers}-{}", motion.is_some()));
        let mut job = FramesJob::new(font_fixture(name), folder);
        job.frames = Some(FrameRange::new(0, 5).unwrap().into());
        job.concurrency = Some(workers);
        job.motion_blur = motion;
        frame_digests(&job, 6)
    };
    let fallback = render_named("unregistered.tsx", 1, None);
    let late = render_named("late.tsx", 1, Some(blur));
    assert_eq!(late[..3], fallback[..3], "frames before the registration keep the fallback");
    for index in 3..6 {
        assert_ne!(late[index], fallback[index], "frame {index} draws with the registered font");
    }
    assert_eq!(late, render_named("late.tsx", 4, Some(blur)), "the painter count does not change a frame");
}

#[cfg(target_os = "macos")]
#[test]
fn a_native_prores_4444_render_keeps_a_half_transparent_box_as_alpha() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("native-prores-alpha");
    let output = dir.path().join("alpha.mov");
    let mut job = RenderJob::new(fixture("alpha-box.tsx"), &output);
    job.codec = Codec::ProRes4444;
    job.backend = Backend::Native;
    job.composition = Some("alpha".to_owned());
    job.frames = Some(FrameRange::new(0, 0).unwrap().into());
    render(&job, |_| {}).expect("renders");
    assert!(probe(&output).expect("probes").pix_fmt.starts_with("yuva444p"));
    let rgba = decode_frame(&output, "rgba");
    let at = |x: usize, y: usize| -> [u8; 4] {
        let offset = (y * 320 + x) * 4;
        rgba[offset..offset + 4].try_into().expect("four bytes")
    };
    assert!(at(5, 5)[3] <= 4, "{:?}", at(5, 5));
    let inside = at(80, 80);
    assert!((120..=136).contains(&inside[3]), "{inside:?}");
    assert!(inside[0] > 200 && inside[1] < 40 && inside[2] < 40, "{inside:?}");
}

/// The PNG frames of a fixture, decoded, rendered by `workers` painters.
fn fixture_frames(name: &str, workers: usize, count: u32) -> Vec<(u32, u32, Vec<u8>)> {
    let dir = scratch("fixture-frames");
    let mut job = FramesJob::new(fixture(name), dir.path());
    job.concurrency = Some(workers);
    render_frames(&job, |_| {}).expect("renders");
    (0..count).map(|index| decode_png(&dir.path().join(format!("frame-{index:05}.png")))).collect()
}

/// The colour at (`x`, `y`) of a decoded frame.
fn colour_at(frame: &(u32, u32, Vec<u8>), x: u32, y: u32) -> [u8; 3] {
    let at = ((y * frame.0 + x) * 4) as usize;
    [frame.2[at], frame.2[at + 1], frame.2[at + 2]]
}

#[test]
fn a_list_that_jumps_shows_its_new_rows_in_the_same_frame() {
    let frames = fixture_frames("scroll-list.tsx", 1, 40);
    // Row i is [2 * i, 0, 255]; the sticky row 0 is green and covers the first 40 points.
    assert_eq!(colour_at(&frames[4], 50, 60), [2, 0, 255], "row 1 before the jump");
    assert_eq!(colour_at(&frames[5], 50, 60), [122, 0, 255], "row 61 in the frame of the jump");
    for (index, frame) in frames.iter().enumerate() {
        assert_eq!(colour_at(frame, 50, 20), [0, 255, 0], "the sticky row stays on top in frame {index}");
    }
    // Rows share sharp edges while they scroll: no colour but the rows' own.
    let moving = &frames[16];
    for y in 40..200 {
        let [red, green, blue] = colour_at(moving, 50, y);
        assert!(green == 0 && blue == 255 && red.is_multiple_of(2), "a seam at {y}: {red},{green},{blue}");
    }
    let top = |index: usize| colour_at(&frames[index], 50, 60)[0];
    assert!(top(16) < top(15) && top(18) < top(16), "the list moves up: {} {} {}", top(15), top(16), top(18));
    assert!(top(15) - top(17) > top(19) - top(21), "it eases out");
    assert_eq!(colour_at(&frames[39], 50, 60), [12, 0, 255], "row 6 at the end");
    assert!(frames == fixture_frames("scroll-list.tsx", 4, 40), "the painter count does not change a frame");
}

#[test]
fn a_layout_animation_moves_and_fades_views_between_two_layouts() {
    let frames = fixture_frames("layout-animation.tsx", 1, 30);
    // The first row of the column that is not red.
    let red_height = |index: usize| (0..100).find(|y| colour_at(&frames[index], 50, *y)[0] < 128).unwrap_or(100);
    assert_eq!(red_height(5), 20);
    assert_eq!(red_height(29), 60);
    let half = red_height(11);
    assert!((35..=45).contains(&half), "half of the way at frame 11: {half}");
    let blue = |index: usize| colour_at(&frames[index], 50, 90)[2];
    assert_eq!((blue(5), blue(29)), (0, 255));
    assert!((90..=165).contains(&blue(11)), "half faded in at frame 11: {}", blue(11));
    assert!(frames == fixture_frames("layout-animation.tsx", 4, 30), "the painter count does not change a frame");
}

#[test]
fn inputs_show_their_value_or_their_placeholder() {
    let frames = fixture_frames("inputs.tsx", 1, 1);
    let brightest = |from: u32, to: u32| {
        (from..to).flat_map(|y| (0..200).map(move |x| (x, y))).map(|(x, y)| colour_at(&frames[0], x, y)[0]).max()
    };
    let (placeholder, value) = (brightest(0, 40).unwrap(), brightest(50, 90).unwrap());
    assert!((100..=160).contains(&placeholder), "a dimmed placeholder: {placeholder}");
    assert!(value > 240, "a white value: {value}");
}

#[test]
fn rows_that_hold_a_delay_render_are_shown_whole_in_the_frame_of_a_jump() {
    let frames = fixture_frames("delay-rows.tsx", 1, 8);
    assert_eq!(colour_at(&frames[5], 50, 60), [0, 0, 255], "the row the jump shows is released");
    assert!((0..200).all(|y| colour_at(&frames[5], 50, y) != [128, 128, 128]), "no row of the jump is still grey");
}

#[test]
fn an_fps_override_renders_the_same_frames_at_the_new_rate() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("fps-override");
    let output = dir.path().join("fps.mp4");
    let mut job = RenderJob::new(fixture("../fps-override.tsx"), &output);
    job.fps = Some(60.0);
    job.hardware = nsh_media::Hardware::Software;
    render(&job, |_| {}).expect("renders");
    let info = probe(&output).expect("probes");
    assert_eq!(info.frames, 30, "the frame count stays");
    assert_eq!(info.fps.as_arg(), "60/1");
}

/// The first frame of a HEVC with alpha file as RGBA: the alpha layer is decoded and the colour uses BT.709.
#[cfg(target_os = "macos")]
fn decode_hevc_alpha_frame(path: &Path) -> Vec<u8> {
    let output = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf", "scale=in_color_matrix=bt709:in_range=tv,format=rgba", "-f", "rawvideo", "-"])
        .output()
        .expect("ffmpeg runs");
    assert!(output.status.success(), "decode failed: {}", String::from_utf8_lossy(&output.stderr));
    output.stdout
}

/// Why HEVC with alpha cannot be checked with `backend` here, or `None`. ffmpeg 8 and later decode the alpha
/// layer, and the ffmpeg backend needs its hevc_videotoolbox encoder.
#[cfg(target_os = "macos")]
fn hevc_alpha_gap(backend: Backend) -> Option<String> {
    let listing = |args: &[&str]| -> String {
        Command::new(ffmpeg_binary())
            .args(args)
            .output()
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
            .unwrap_or_default()
    };
    let major = listing(&["-version"])
        .split_whitespace()
        .nth(2)
        .and_then(|version| version.split('.').next())
        .and_then(|major| major.parse::<u32>().ok());
    match major {
        Some(major) if major >= 8 => {}
        Some(major) => return Some(format!("ffmpeg {major} drops the alpha layer of HEVC with alpha")),
        None => return Some("ffmpeg's version is not a release number".into()),
    }
    if backend == Backend::Ffmpeg && !listing(&["-hide_banner", "-encoders"]).contains("hevc_videotoolbox") {
        return Some("ffmpeg has no hevc_videotoolbox encoder".into());
    }
    None
}

/// The alpha box through both backends, and through ffmpeg into .mp4. HEVC with alpha keeps the box's alpha, and its
/// colour is premultiplied.
#[cfg(target_os = "macos")]
#[test]
fn a_hevc_alpha_render_keeps_a_half_transparent_box_as_premultiplied_alpha() {
    if !have_ffmpeg() {
        return;
    }
    for (backend, extension) in [(Backend::Native, "mov"), (Backend::Ffmpeg, "mov"), (Backend::Ffmpeg, "mp4")] {
        if let Some(why) = hevc_alpha_gap(backend) {
            eprintln!("skipping {backend:?} .{extension} HEVC with alpha: {why}");
            continue;
        }
        let dir = scratch(&format!("hevc-alpha-{backend:?}-{extension}"));
        let output = dir.path().join(format!("alpha.{extension}"));
        let mut job = RenderJob::new(fixture("alpha-box.tsx"), &output);
        job.codec = Codec::HevcAlpha;
        job.backend = backend;
        job.composition = Some("alpha".to_owned());
        job.frames = Some(FrameRange::new(0, 0).unwrap().into());
        render(&job, |_| {}).expect("renders");
        let rgba = decode_hevc_alpha_frame(&output);
        let at = |x: usize, y: usize| -> [u8; 4] {
            let offset = (y * 320 + x) * 4;
            rgba[offset..offset + 4].try_into().expect("four bytes")
        };
        assert!(at(5, 5)[3] <= 4, "{backend:?}: {:?}", at(5, 5));
        let inside = at(80, 80);
        assert!((120..=136).contains(&inside[3]), "{backend:?}: {inside:?}");
        // Premultiplied: the red of a pure red box is its alpha, and green and blue stay at zero.
        assert!(inside[0].abs_diff(inside[3]) <= 12 && inside[1] <= 12 && inside[2] <= 12, "{backend:?}: {inside:?}");
    }
}
