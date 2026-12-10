//! The render pipeline's contract: every frame lands in the file, stills are
//! exact pixels, held frames are written without repainting, audio is muxed,
//! and neither the painter count nor the process changes a pixel.

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU32, Ordering},
};

use nsh_media::{ffmpeg_binary, probe};
use nsh_motion::{FrameRange, FramesJob, RenderJob, StillJob, render, render_frames, render_still, scaffold};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/render").join(name)
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("nsh-motion-test-{name}-")).tempdir().expect("a temp dir")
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

fn max_volume(path: &Path) -> f64 {
    let output = Command::new(ffmpeg_binary())
        .args(["-hide_banner", "-i"])
        .arg(path)
        .args(["-map", "0:a", "-af", "volumedetect", "-f", "null", "-"])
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
    job.frames = Some(FrameRange::new(0, 9).unwrap());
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
    job.frames = Some(FrameRange::new(0, 19).unwrap());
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
    job.frames = Some(FrameRange::new(5, 7).unwrap());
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
import { AbsoluteFill, Audio, Composition, useCurrentFrame } from "nsh-motion";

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
    job.frames = Some(FrameRange::new(0, 29).unwrap());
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
    job.frames = Some(FrameRange::new(0, 1).unwrap());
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
    job.frames = Some(FrameRange::new(0, 2).unwrap());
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
    job.frames = Some(FrameRange::new(0, 2).unwrap());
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
import { AbsoluteFill, Composition } from "nsh-motion";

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
import { AbsoluteFill, Audio, Composition, useCurrentFrame } from "nsh-motion";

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
    job.frames = Some(FrameRange::new(30, 59).unwrap());
    job.hardware = nsh_media::Hardware::Software;
    render(&job, |_| {}).expect("renders");
    assert_eq!(probe(&partial).expect("probes").frames, 30);
    let peak = max_volume(&partial);
    assert!(peak > -40.0, "the tone at frame 30 plays from the start of the range, peak {peak} dB");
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
import { AbsoluteFill, Composition } from "nsh-motion";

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
    job.frames = Some(FrameRange::new(0, 99).unwrap());
    let error = render(&job, |_| {}).expect_err("a range past the end fails");
    assert_eq!(error.code(), "ERR_MOTION_INVALID");
    assert!(error.to_string().contains("12 frames"), "{error}");
}

#[test]
fn frames_render_progress_and_report_it() {
    let dir = scratch("progress");
    let output = dir.path().join("progress.mp4");
    let mut job = RenderJob::new(fixture("static.tsx"), &output);
    job.frames = Some(FrameRange::new(0, 4).unwrap());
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
    job.frames = Some(FrameRange::new(5, 9).unwrap());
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
import { AbsoluteFill, Composition, useCurrentFrame } from "nsh-motion";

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
    job.frames = Some(FrameRange::new(0, 9).unwrap());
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
        job.frames = Some(FrameRange::new(0, 119).unwrap());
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
        job.frames = Some(range);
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
            job.frames = Some(FrameRange::new(0, 9).unwrap());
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
    assert!(matches!(error, nsh_motion::Error::Render(_)), "a render error: {error}");
    assert!(error.to_string().contains("missing.png"), "the error names the image: {error}");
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
        job.frames = Some(FrameRange::new(0, 1).unwrap());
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
        job.frames = Some(FrameRange::new(0, 5).unwrap());
        job.concurrency = Some(workers);
        frame_digests(&job, 6)
    };
    let late = render_named("late.tsx", 1);
    let unregistered = render_named("unregistered.tsx", 1);
    assert_eq!(late[..3], unregistered[..3], "frames before the registration keep the fallback");
    assert_ne!(late[3..], unregistered[3..], "frames from the registration use the font");
    assert_eq!(late, render_named("late.tsx", 4), "the painter count does not change a frame");
}
