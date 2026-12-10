//! `<Video>`: the picture at each composition frame is the clip's frame at its time; sound is posted like
//! `<Audio>`'s, and a clip without an audio track renders without sound. The clips are lossless, so a pixel
//! names the clip frame it came from.

use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use nsh_media::{Hardware, ffmpeg_binary, probe};
use nsh_motion::{FrameRange, FramesJob, RenderJob, render, render_frames};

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
    tempfile::Builder::new().prefix(&format!("nsh-motion-video-{name}-")).tempdir().expect("a temp dir")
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
import { AbsoluteFill, Composition, Freeze, Loop, Sequence, Video } from "nsh-motion";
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
    let clip = lossless_clip(dir.path(), "clip.mov", 30, 60);
    assert!(clip.is_file());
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
        // The clip starts at its frame 30 and ends at its frame 45, where the picture holds.
        let index = (30 + frame as u32).min(45);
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
fn one_and_four_workers_give_equal_frame_hashes_for_a_video() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("workers");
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
fn a_frame_range_paints_the_same_frames_as_the_whole_render() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("range");
    lossless_clip(dir.path(), "clip.mov", 24, 48);
    let entry = entry(dir.path(), "clip.mov", 30, 30, &plain_video(""));
    let whole = dir.path().join("whole");
    render_frames(&FramesJob::new(&entry, &whole), |_| {}).expect("renders the whole");
    let part = dir.path().join("part");
    let mut job = FramesJob::new(&entry, &part);
    job.frames = Some(FrameRange::new(20, 29).expect("a range"));
    render_frames(&job, |_| {}).expect("renders the range");
    for frame in 20..30 {
        let name = format!("frame-{frame:05}.png");
        assert_eq!(decode_png(&whole.join(&name)), decode_png(&part.join(&name)), "{name}");
    }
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
fn sound_at_another_rate_or_in_a_loop_needs_muted() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("needs-muted");
    lossless_clip(dir.path(), "clip.mov", 30, 60);
    let fast = entry(
        dir.path(),
        "clip.mov",
        30,
        30,
        r#"<Video src={clip} playbackRate={2} style={{ width: 64, height: 48 }} />"#,
    );
    let error = render(&RenderJob::new(&fast, dir.path().join("fast.mov")), |_| {}).unwrap_err();
    assert!(error.to_string().contains("playbackRate"), "{error}");
    let looped = entry(
        dir.path(),
        "clip.mov",
        30,
        30,
        r#"<Loop durationInFrames={10}><Video src={clip} style={{ width: 64, height: 48 }} /></Loop>"#,
    );
    let error = render(&RenderJob::new(&looped, dir.path().join("loop.mov")), |_| {}).unwrap_err();
    assert!(error.to_string().contains("<Loop>"), "{error}");
}
