//! `<Video>`: the picture at each composition frame is the clip's frame at its time; sound is posted like
//! `<Audio>`'s, and a clip without an audio track renders without sound. The clips are lossless, so a pixel names
//! the clip frame it came from.

use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
#[cfg(unix)]
use std::{
    thread,
    time::{Duration, Instant},
};

use nsh_media::{Hardware, ffmpeg_binary, probe};
use supermotion::{FrameRange, FramesJob, MotionBlur, RenderJob, render, render_frames};

const WIDTH: u32 = 64;
const HEIGHT: u32 = 48;

fn have_ffmpeg() -> bool {
    let available = Command::new(ffmpeg_binary()).arg("-version").output().is_ok_and(|output| output.status.success());
    if !available {
        eprintln!("skipping: ffmpeg is not available");
    }
    available
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("supermotion-video-{name}-")).tempdir().expect("a temp dir")
}

/// The colour of clip frame `index`: distinct for every index below 256.
fn colour(index: u32) -> [u8; 4] {
    [index as u8, 255 - index as u8, (index * 7 % 256) as u8, 255]
}

/// Writes `count` frames of `colour` at `rate`, as lossless QuickTime RLE, at the composition's size.
fn lossless_clip(dir: &Path, name: &str, rate: u32, count: u32) -> PathBuf {
    let path = dir.join(name);
    let mut child = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s"])
        .arg(format!("{WIDTH}x{HEIGHT}"))
        .args(["-r", &rate.to_string(), "-i", "pipe:0", "-c:v", "qtrle"])
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("ffmpeg starts");
    let mut stdin = child.stdin.take().expect("piped stdin");
    for index in 0..count {
        let frame: Vec<u8> = colour(index).repeat((WIDTH * HEIGHT) as usize);
        stdin.write_all(&frame).expect("a frame is written");
    }
    drop(stdin);
    let output = child.wait_with_output().expect("ffmpeg ends");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    path
}

/// The colour of source frame `index` of `variable_rate_clip`, which is the lavfi `geq` of its frame counter.
fn geq_colour(index: u32) -> [u8; 4] {
    [((index * 2) % 256) as u8, 255 - ((index * 2) % 256) as u8, ((index * 5) % 256) as u8, 255]
}

/// A 64 x 48 clip of 3 s at 30 fps where every seventh frame from the fourth is dropped and the others keep their
/// own times. Frame `n` of the source has the colour `geq_colour(n)`.
fn variable_rate_clip(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    let filter = "geq=r='mod(N*2\\,256)':g='255-mod(N*2\\,256)':b='mod(N*5\\,256)',select='not(eq(mod(n\\,7)\\,3))'";
    let status = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c=black:s={WIDTH}x{HEIGHT}:r=30:d=3,format=rgb24,{filter}"))
        .args(["-fps_mode", "passthrough", "-c:v", "qtrle"])
        .arg(&path)
        .status()
        .expect("ffmpeg runs");
    assert!(status.success());
    path
}

/// The source frames `variable_rate_clip` keeps, in order.
fn kept_by_variable_rate_clip() -> Vec<u32> {
    (0..90).filter(|index| index % 7 != 3).collect()
}

/// Writes a two second MP4 at 30 fps: H.264 video, and an AAC tone when `with_audio`.
fn mp4_clip(dir: &Path, name: &str, with_audio: bool) -> PathBuf {
    let path = dir.join(name);
    let mut command = Command::new(ffmpeg_binary());
    command
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc=size={WIDTH}x{HEIGHT}:rate=30:duration=2"));
    if with_audio {
        command.args(["-f", "lavfi", "-i", "sine=frequency=440:duration=2", "-c:a", "aac", "-shortest"]);
    }
    let status = command.args(["-c:v", "libx264", "-pix_fmt", "yuv420p"]).arg(&path).status().expect("ffmpeg runs");
    assert!(status.success(), "writing {name} failed");
    path
}

/// The entry for a composition of `frames` frames at `fps` that shows `scene`, where `clip` names the clip file.
fn entry(dir: &Path, clip: &str, fps: u32, frames: u32, scene: &str) -> PathBuf {
    let source = r#"import { mount } from "nsh";
import { AbsoluteFill, Composition, Freeze, Loop, Sequence, Video } from "supermotion";
import clip from "./__CLIP__";

function Scene() {
  return <AbsoluteFill>__SCENE__</AbsoluteFill>;
}

mount(() => <Composition id="video" width={64} height={48} fps={__FPS__} durationInFrames={__FRAMES__} component={Scene} />);
"#
    .replace("__CLIP__", clip)
    .replace("__SCENE__", scene)
    .replace("__FPS__", &fps.to_string())
    .replace("__FRAMES__", &frames.to_string());
    let path = dir.join("video.tsx");
    std::fs::write(&path, source).expect("the entry is written");
    path
}

/// The clip in its box, muted, as the composition's only layer.
fn plain_video(extra: &str) -> String {
    format!(r#"<Video src={{clip}} muted {extra} style={{{{ width: 64, height: 48 }}}} />"#)
}

/// Renders every frame `0..frames` of the entry as PNG and returns the centre pixel of each.
fn centre_pixels(entry: &Path, output: &Path, frames: u32) -> Vec<[u8; 4]> {
    let job = FramesJob::new(entry, output);
    render_frames(&job, |_| {}).expect("renders");
    (0..frames).map(|index| pixel_of(&output.join(format!("frame-{index:05}.png")))).collect()
}

fn pixel_of(path: &Path) -> [u8; 4] {
    let (width, height, pixels) = decode_png(path);
    let index = (((height / 2) * width + width / 2) * 4) as usize;
    [pixels[index], pixels[index + 1], pixels[index + 2], pixels[index + 3]]
}

fn decode_png(path: &Path) -> (u32, u32, Vec<u8>) {
    let file = std::io::BufReader::new(std::fs::File::open(path).expect("the PNG"));
    let mut reader = png::Decoder::new(file).read_info().expect("a PNG header");
    let mut buffer = vec![0; reader.output_buffer_size().expect("a buffer size")];
    let info = reader.next_frame(&mut buffer).expect("PNG pixels");
    assert_eq!(info.color_type, png::ColorType::Rgba);
    buffer.truncate(info.buffer_size());
    (info.width, info.height, buffer)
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

const BLACK: [u8; 4] = [0, 0, 0, 255];

#[test]
fn a_video_shows_the_clip_frame_at_each_composition_frame() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("same-rate");
    lossless_clip(dir.path(), "clip.mov", 30, 60);
    let entry = entry(dir.path(), "clip.mov", 30, 30, &plain_video(""));
    let pixels = centre_pixels(&entry, &dir.path().join("frames"), 30);
    for (frame, pixel) in pixels.iter().enumerate() {
        assert_eq!(*pixel, colour(frame as u32), "composition frame {frame}");
    }
}

#[test]
fn a_24_fps_clip_in_a_30_fps_composition_shows_the_frame_at_its_time() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("rate");
    lossless_clip(dir.path(), "clip.mov", 24, 48);
    let entry = entry(dir.path(), "clip.mov", 30, 30, &plain_video(""));
    let pixels = centre_pixels(&entry, &dir.path().join("frames"), 30);
    for (frame, pixel) in pixels.iter().enumerate() {
        // Composition frame f is at f / 30 s, which is clip frame floor(f * 24 / 30).
        let index = (frame as u32 * 24) / 30;
        assert_eq!(*pixel, colour(index), "composition frame {frame}");
    }
}

#[test]
fn a_variable_rate_clip_shows_the_last_frame_that_has_started() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("vfr");
    let clip = variable_rate_clip(dir.path(), "vfr.mov");
    assert!(clip.is_file());
    let entry = entry(dir.path(), "vfr.mov", 30, 30, &plain_video(""));
    let kept = kept_by_variable_rate_clip();
    let pixels = centre_pixels(&entry, &dir.path().join("frames"), 30);
    for (frame, pixel) in pixels.iter().enumerate() {
        // Source frame f shows from f / 30 s; the frames dropped from the source have no time of their own.
        let shown = *kept.iter().rev().find(|index| **index <= frame as u32).expect("a kept frame");
        assert_eq!(*pixel, geq_colour(shown), "composition frame {frame}");
    }
}

#[test]
fn a_frame_range_of_a_variable_rate_clip_paints_the_frames_of_the_whole_render() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("vfr-range");
    variable_rate_clip(dir.path(), "vfr.mov");
    let entry = entry(dir.path(), "vfr.mov", 30, 30, &plain_video(""));
    let whole = dir.path().join("whole");
    render_frames(&FramesJob::new(&entry, &whole), |_| {}).expect("renders the whole");
    let part = dir.path().join("part");
    let mut job = FramesJob::new(&entry, &part);
    job.frames = Some(FrameRange::new(20, 29).expect("a range").into());
    render_frames(&job, |_| {}).expect("renders the range");
    for frame in 20..30 {
        let name = format!("frame-{frame:05}.png");
        assert_eq!(decode_png(&whole.join(&name)), decode_png(&part.join(&name)), "{name}");
    }
}

#[test]
fn trim_start_and_trim_end_pick_the_clip_span() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("trim");
    lossless_clip(dir.path(), "clip.mov", 30, 60);
    let scene = plain_video(r#"trimStart={1} trimEnd={1.5}"#);
    let entry = entry(dir.path(), "clip.mov", 30, 30, &scene);
    let pixels = centre_pixels(&entry, &dir.path().join("frames"), 30);
    for (frame, pixel) in pixels.iter().enumerate() {
        // The clip starts at its frame 30. It ends at 1.5 s, and the picture holds on the frame before that
        // instant, which is frame 44: the audio ends there too.
        let index = (30 + frame as u32).min(44);
        assert_eq!(*pixel, colour(index), "composition frame {frame}");
    }
}

#[test]
fn playback_rate_two_steps_two_clip_frames_per_frame() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("rate-two");
    lossless_clip(dir.path(), "clip.mov", 30, 60);
    let entry = entry(dir.path(), "clip.mov", 30, 30, &plain_video(r#"playbackRate={2}"#));
    let pixels = centre_pixels(&entry, &dir.path().join("frames"), 30);
    for (frame, pixel) in pixels.iter().enumerate() {
        assert_eq!(*pixel, colour(2 * frame as u32), "composition frame {frame}");
    }
}

#[test]
fn a_sequence_plays_the_clip_from_its_own_first_frame() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("sequence");
    lossless_clip(dir.path(), "clip.mov", 30, 60);
    let scene = format!("<Sequence from={{10}}>{}</Sequence>", plain_video(""));
    let entry = entry(dir.path(), "clip.mov", 30, 30, &scene);
    let pixels = centre_pixels(&entry, &dir.path().join("frames"), 30);
    for (frame, pixel) in pixels.iter().enumerate() {
        let expected = if frame < 10 { BLACK } else { colour(frame as u32 - 10) };
        assert_eq!(*pixel, expected, "composition frame {frame}");
    }
}

#[test]
fn a_freeze_holds_one_clip_frame() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("freeze");
    lossless_clip(dir.path(), "clip.mov", 30, 60);
    let scene = format!("<Freeze frame={{7}}>{}</Freeze>", plain_video(""));
    let entry = entry(dir.path(), "clip.mov", 30, 20, &scene);
    for (frame, pixel) in centre_pixels(&entry, &dir.path().join("frames"), 20).iter().enumerate() {
        assert_eq!(*pixel, colour(7), "composition frame {frame}");
    }
}

#[test]
fn a_looped_video_wraps_with_its_loop_and_needs_no_sound() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("loop");
    lossless_clip(dir.path(), "clip.mov", 30, 60);
    let scene = format!("<Loop durationInFrames={{10}}>{}</Loop>", plain_video(""));
    let entry = entry(dir.path(), "clip.mov", 30, 25, &scene);
    for (frame, pixel) in centre_pixels(&entry, &dir.path().join("frames"), 25).iter().enumerate() {
        assert_eq!(*pixel, colour(frame as u32 % 10), "composition frame {frame}");
    }
}

#[test]
fn the_last_clip_frame_is_held_past_the_end() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("held");
    lossless_clip(dir.path(), "clip.mov", 30, 30);
    let entry = entry(dir.path(), "clip.mov", 30, 60, &plain_video(""));
    for (frame, pixel) in centre_pixels(&entry, &dir.path().join("frames"), 60).iter().enumerate() {
        assert_eq!(*pixel, colour((frame as u32).min(29)), "composition frame {frame}");
    }
}

#[test]
fn a_fifteen_fps_clip_in_a_thirty_fps_composition_repeats_each_frame_and_its_hashes_pair() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("pairs");
    lossless_clip(dir.path(), "clip.mov", 15, 15);
    let entry = entry(dir.path(), "clip.mov", 30, 20, &plain_video(""));
    let hashes = dir.path().join("hashes.txt");
    let mut job = RenderJob::new(&entry, dir.path().join("out.mov"));
    job.frame_hashes = Some(hashes.clone());
    job.hardware = Hardware::Software;
    render(&job, |_| {}).expect("renders");
    let digests: Vec<String> = std::fs::read_to_string(&hashes)
        .expect("the hash file")
        .lines()
        .map(|line| line.split_whitespace().nth(1).expect("a digest").to_owned())
        .collect();
    assert_eq!(digests.len(), 20);
    for pair in digests.chunks(2) {
        assert_eq!(pair[0], pair[1], "a clip frame held for two composition frames hashes alike");
    }
    assert_ne!(digests[0], digests[2], "the next clip frame is a new picture");
}

#[test]
fn one_and_four_workers_give_equal_pictures_for_a_video() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("workers");
    variable_rate_clip(dir.path(), "vfr.mov");
    let entry = entry(dir.path(), "vfr.mov", 30, 30, &plain_video(""));
    let frames_at = |workers: usize| -> Vec<Vec<u8>> {
        let output = dir.path().join(format!("workers-{workers}"));
        let mut job = FramesJob::new(&entry, &output);
        job.concurrency = Some(workers);
        render_frames(&job, |_| {}).expect("renders");
        (0..30).map(|frame| std::fs::read(output.join(format!("frame-{frame:05}.png"))).expect("a frame")).collect()
    };
    assert!(frames_at(1) == frames_at(4), "the PNG bytes differ between one and four workers");
}

#[test]
fn a_cover_fit_fills_its_box_where_contain_letterboxes() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("cover");
    lossless_clip(dir.path(), "clip.mov", 30, 30);
    // A 96 x 48 box: the 64 x 48 clip is letterboxed by contain, and fills the box by cover.
    let wide =
        |fit: &str| format!(r#"<Video src={{clip}} muted resizeMode="{fit}" style={{{{ width: 96, height: 48 }}}} />"#);
    let cover = entry(dir.path(), "clip.mov", 30, 1, &wide("cover"));
    let pixels = centre_pixels(&cover, &dir.path().join("cover"), 1);
    assert_eq!(pixels[0], colour(0), "the centre is the clip");
    let (_, _, cover_frame) = decode_png(&dir.path().join("cover/frame-00000.png"));
    assert_ne!(&cover_frame[0..4], &BLACK, "cover fills the left edge");
    let contain = entry(dir.path(), "clip.mov", 30, 1, &wide("contain"));
    render_frames(&FramesJob::new(&contain, dir.path().join("contain")), |_| {}).expect("renders");
    let (_, _, contain_frame) = decode_png(&dir.path().join("contain/frame-00000.png"));
    assert_eq!(&contain_frame[0..4], &BLACK, "contain leaves the left edge letterboxed");
}

#[test]
fn a_video_under_motion_blur_is_the_same_picture_at_every_sub_frame() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("blur");
    lossless_clip(dir.path(), "clip.mov", 30, 60);
    let entry = entry(dir.path(), "clip.mov", 30, 20, &plain_video(""));
    let mut job = FramesJob::new(&entry, dir.path().join("frames"));
    job.motion_blur = Some(MotionBlur::new(2, 180.0).expect("a blur"));
    render_frames(&job, |_| {}).expect("renders");
    for frame in 0..20u32 {
        let pixel = pixel_of(&dir.path().join(format!("frames/frame-{frame:05}.png")));
        assert_eq!(pixel, colour(frame), "composition frame {frame}");
    }
}

#[test]
fn one_and_four_workers_give_equal_frame_hashes_for_a_video() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("hashes");
    lossless_clip(dir.path(), "clip.mov", 24, 48);
    let entry = entry(dir.path(), "clip.mov", 30, 30, &plain_video(""));
    let hashes_at = |workers: usize| -> Vec<u8> {
        let output = dir.path().join(format!("workers-{workers}.mov"));
        let hashes = dir.path().join(format!("workers-{workers}.txt"));
        let mut job = RenderJob::new(&entry, &output);
        job.concurrency = Some(workers);
        job.frame_hashes = Some(hashes.clone());
        job.hardware = Hardware::Software;
        render(&job, |_| {}).expect("renders");
        std::fs::read(hashes).expect("the hash file")
    };
    assert_eq!(hashes_at(1), hashes_at(4));
}

#[test]
fn a_clips_sound_is_mixed_in_and_a_muted_clip_has_none() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("sound");
    mp4_clip(dir.path(), "clip.mp4", true);
    let loud = dir.path().join("loud.mp4");
    let entry_loud = entry(dir.path(), "clip.mp4", 30, 30, r#"<Video src={clip} style={{ width: 64, height: 48 }} />"#);
    let mut job = RenderJob::new(&entry_loud, &loud);
    job.hardware = Hardware::Software;
    render(&job, |_| {}).expect("renders with sound");
    assert!(probe(&loud).expect("probes").has_audio);
    assert!(max_volume(&loud) > -30.0, "the clip's tone is audible");

    let silent = dir.path().join("silent.mp4");
    let entry_silent = entry(dir.path(), "clip.mp4", 30, 30, &plain_video(""));
    let mut job = RenderJob::new(&entry_silent, &silent);
    job.hardware = Hardware::Software;
    render(&job, |_| {}).expect("renders muted");
    assert!(!probe(&silent).expect("probes").has_audio);
}

#[test]
fn a_clip_without_an_audio_track_renders_without_sound() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("no-audio");
    mp4_clip(dir.path(), "clip.mp4", false);
    let output = dir.path().join("out.mp4");
    let entry = entry(dir.path(), "clip.mp4", 30, 30, r#"<Video src={clip} style={{ width: 64, height: 48 }} />"#);
    let mut job = RenderJob::new(&entry, &output);
    job.hardware = Hardware::Software;
    render(&job, |_| {}).expect("a silent clip is not an error");
    let info = probe(&output).expect("probes");
    assert!(!info.has_audio);
    assert_eq!(info.frames, 30);
}

#[test]
fn a_clips_sound_plays_at_another_rate_and_inside_a_loop() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("sound-rate-loop");
    mp4_clip(dir.path(), "clip.mp4", true);
    let fast = dir.path().join("fast.mp4");
    let entry_fast = entry(
        dir.path(),
        "clip.mp4",
        30,
        30,
        r#"<Video src={clip} playbackRate={2} style={{ width: 64, height: 48 }} />"#,
    );
    let mut job = RenderJob::new(&entry_fast, &fast);
    job.hardware = Hardware::Software;
    render(&job, |_| {}).expect("renders the sound at two times the speed");
    assert!(probe(&fast).expect("probes").has_audio);
    assert!(max_volume(&fast) > -30.0, "the sound is audible at two times the speed");

    let looped = dir.path().join("looped.mp4");
    let entry_looped = entry(
        dir.path(),
        "clip.mp4",
        30,
        30,
        r#"<Loop durationInFrames={10}><Video src={clip} style={{ width: 64, height: 48 }} /></Loop>"#,
    );
    let mut job = RenderJob::new(&entry_looped, &looped);
    job.hardware = Hardware::Software;
    render(&job, |_| {}).expect("renders the sound once per loop pass");
    assert!(max_volume(&looped) > -30.0, "the sound is audible in the loop");
}

// pgrep is Unix-only, so the leak check runs there.
#[cfg(unix)]
#[test]
fn a_render_cancelled_in_a_long_video_ends_before_the_encoder_grace_and_leaves_no_decoder() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("cancel");
    let name = format!("cancel-{}.mov", std::process::id());
    variable_rate_clip(dir.path(), &name);
    let entry = entry(dir.path(), &name, 30, 3000, &plain_video(""));
    let mut job = RenderJob::new(&entry, dir.path().join("out.mov"));
    job.hardware = Hardware::Software;
    let cancel = job.cancel.clone();
    let worker = thread::spawn(move || render(&job, |_| {}));
    thread::sleep(Duration::from_millis(800));
    let cancelled_at = Instant::now();
    cancel.cancel();
    let result = worker.join().expect("the render thread ends");
    // The cancel clock kills a decoder blocked in a read at once; the render ends with it.
    assert!(
        cancelled_at.elapsed() < Duration::from_secs(4),
        "the cancelled render ended {:?} after the cancel",
        cancelled_at.elapsed()
    );
    assert!(result.is_err(), "a cancelled render is an error");
    thread::sleep(Duration::from_millis(200));
    let left = Command::new("pgrep").arg("-f").arg(&name).output().expect("pgrep runs");
    assert!(!left.status.success(), "a decoder for {name} survives: {}", String::from_utf8_lossy(&left.stdout));
}

/// A transition that starts over a clip keeps the clip's picture from before it: the first frame of the transition
/// shows the clip's colour, not an empty box.
#[test]
fn a_transition_over_a_clip_starts_from_the_clip_picture() {
    let gpu = nsh_render::Gpu::lazy().available() || std::env::var_os("NSH_REQUIRE_GPU").is_some_and(|v| !v.is_empty());
    if !have_ffmpeg() || !gpu {
        return;
    }
    let dir = scratch("transition");
    lossless_clip(dir.path(), "clip.mov", 30, 30);
    let source = r#"import { mount, ShaderTransition } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame, Video } from "supermotion";
import clip from "./clip.mov";

const CROSSFADE = `fn shade(uv: vec2f) -> vec4f { return mix(sample_from(uv), sample_to(uv), nsh.progress); }`;

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill>
      <ShaderTransition value={frame() >= 5 ? 1 : 0} source={CROSSFADE} duration={400} style={{ width: 64, height: 48 }}>
        <Video src={clip} muted style={{ width: 64, height: 48 }} />
      </ShaderTransition>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="video" width={64} height={48} fps={30} durationInFrames={12} component={Scene} />);
"#;
    let entry = dir.path().join("video.tsx");
    std::fs::write(&entry, source).expect("the entry is written");
    let pixels = centre_pixels(&entry, &dir.path().join("frames"), 7);
    assert_eq!(pixels[3], colour(3), "before the change the clip shows as it is");
    // The transition starts at frame 5 with its picture from before: the clip's frame 4, or 5 when the clip's
    // time is read from the frame it starts in.
    assert!(pixels[5] == colour(4) || pixels[5] == colour(5), "the transition's first frame: {:?}", pixels[5]);
}
