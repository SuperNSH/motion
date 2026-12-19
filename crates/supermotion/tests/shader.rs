//! Shader views in compositions: an animated program moves with the frame clock, an effect draws through its
//! subtree (at any pixel ratio), a transition mixes its two pictures at its progress, the frames do not depend on
//! the worker count or the range, and `onReady` changes what a later frame draws. The tests need a GPU adapter:
//! without one they skip, unless `NSH_REQUIRE_GPU` is set, which makes them fail. The hash tests also need ffmpeg.

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU32, Ordering},
};

use nsh_media::ffmpeg_binary;
use nsh_render::Gpu;
use supermotion::{FrameRange, MotionBlur, RenderJob, StillJob, render, render_still};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/shader").join(name)
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("supermotion-shader-{name}-")).tempdir().expect("a temp dir")
}

fn have_ffmpeg() -> bool {
    if Command::new(ffmpeg_binary()).arg("-version").output().map(|output| output.status.success()).unwrap_or(false) {
        true
    } else {
        eprintln!("skipping: ffmpeg is not available");
        false
    }
}

/// Whether a missing GPU fails the test instead of skipping it (`NSH_REQUIRE_GPU`, set and not empty).
fn require_gpu() -> bool {
    std::env::var_os("NSH_REQUIRE_GPU").is_some_and(|value| !value.is_empty())
}

fn have_gpu() -> bool {
    if Gpu::lazy().available() {
        return true;
    }
    assert!(!require_gpu(), "NSH_REQUIRE_GPU is set, and this machine has no GPU adapter");
    eprintln!("skipping: no GPU adapter on this machine");
    false
}

fn decode_png(path: &Path) -> (u32, u32, Vec<u8>) {
    let file = std::io::BufReader::new(std::fs::File::open(path).expect("the PNG"));
    let decoder = png::Decoder::new(file);
    let mut reader = decoder.read_info().expect("a PNG header");
    let mut buffer = vec![0; reader.output_buffer_size().expect("a buffer size")];
    let info = reader.next_frame(&mut buffer).expect("PNG pixels");
    assert_eq!(info.color_type, png::ColorType::Rgba);
    buffer.truncate(info.buffer_size());
    (info.width, info.height, buffer)
}

/// The width and straight RGBA of frame `frame` of `entry` at `scale`, rendered as a still.
fn still(entry: &str, frame: u32, scale: f32) -> (u32, Vec<u8>) {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let dir = scratch("still");
    let output = dir.path().join(format!("frame-{}.png", NEXT.fetch_add(1, Ordering::Relaxed)));
    let mut job = StillJob::new(fixture(entry), &output);
    job.frame = frame;
    job.scale = scale;
    render_still(&job).expect("renders");
    let (width, _, pixels) = decode_png(&output);
    (width, pixels)
}

fn pixel(frame: &(u32, Vec<u8>), x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * frame.0 + x) * 4) as usize;
    frame.1[offset..offset + 4].try_into().expect("four bytes")
}

fn near(actual: [u8; 4], expected: [u8; 4], tolerance: i32) -> bool {
    actual.iter().zip(expected).all(|(a, e)| (i32::from(*a) - i32::from(e)).abs() <= tolerance)
}

fn read_hashes(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path).expect("the hash file").lines().map(str::to_owned).collect()
}

/// Renders `entry` with `frames`, `workers` and `motion_blur` and returns its frame hashes.
fn hashes(entry: &str, frames: Option<FrameRange>, workers: usize, motion_blur: Option<MotionBlur>) -> Vec<String> {
    let dir = scratch("hashes");
    let output = dir.path().join("out.mp4");
    let hashes = dir.path().join("hashes.txt");
    let mut job = RenderJob::new(fixture(entry), &output);
    job.frames = frames.map(|range| range.into());
    job.concurrency = Some(workers);
    job.motion_blur = motion_blur;
    job.frame_hashes = Some(hashes.clone());
    job.hardware = nsh_media::Hardware::Software;
    render(&job, |_| {}).expect("renders");
    read_hashes(&hashes)
}

#[test]
fn an_animated_shader_moves_with_the_frame_clock() {
    if !have_gpu() {
        return;
    }
    let first = still("clock.tsx", 0, 1.0);
    let middle = still("clock.tsx", 15, 1.0);
    // The blue channel is fract(nsh.time): 0 at frame 0 and 0.5 at frame 15 (30 fps).
    assert!(pixel(&first, 32, 32)[2] < 8, "{:?}", pixel(&first, 32, 32));
    assert!(near(pixel(&middle, 32, 32), [128, 128, 128, 255], 3), "{:?}", pixel(&middle, 32, 32));
    assert_ne!(first.1, middle.1);
}

#[test]
fn the_worker_count_does_not_change_a_shader_frame() {
    if !have_gpu() || !have_ffmpeg() {
        return;
    }
    assert_eq!(hashes("clock.tsx", None, 1, None), hashes("clock.tsx", None, 4, None));
}

#[test]
fn a_frame_range_renders_the_same_shader_frames_as_the_whole_render() {
    if !have_gpu() || !have_ffmpeg() {
        return;
    }
    let whole = hashes("clock.tsx", None, 2, None);
    let part = hashes("clock.tsx", Some(FrameRange::new(10, 12).unwrap()), 2, None);
    assert_eq!(part.len(), 3);
    assert_eq!(part.as_slice(), &whole[10..13], "the frames 10..12 match the whole render");
}

#[test]
fn a_shader_under_motion_blur_paints_the_same_frames_for_any_worker_count() {
    if !have_gpu() || !have_ffmpeg() {
        return;
    }
    let blur = || Some(MotionBlur { samples: 2, shutter_angle: 180.0 });
    let one = hashes("clock.tsx", None, 1, blur());
    assert_eq!(one.len(), 20);
    assert_eq!(one, hashes("clock.tsx", None, 4, blur()));
}

#[test]
fn an_effect_draws_through_the_children_it_wraps() {
    if !have_gpu() {
        return;
    }
    let frame = still("effect.tsx", 0, 1.0);
    // The child's red half is inverted to cyan; the empty half shows the black behind it.
    assert!(near(pixel(&frame, 10, 10), [0, 255, 255, 255], 2), "{:?}", pixel(&frame, 10, 10));
    assert!(near(pixel(&frame, 10, 50), [0, 0, 0, 255], 2), "{:?}", pixel(&frame, 10, 50));
}

#[test]
fn an_effect_is_drawn_at_pixel_ratio_two() {
    if !have_gpu() {
        return;
    }
    // The 64-point effect is 128 device pixels; its red half is the top 64 rows.
    let frame = still("effect.tsx", 0, 2.0);
    assert_eq!(frame.0, 128);
    assert!(near(pixel(&frame, 20, 20), [0, 255, 255, 255], 2), "{:?}", pixel(&frame, 20, 20));
    assert!(near(pixel(&frame, 20, 100), [0, 0, 0, 255], 2), "{:?}", pixel(&frame, 20, 100));
}

#[test]
fn a_transition_mixes_its_pictures_at_its_progress() {
    if !have_gpu() {
        return;
    }
    // The value changes at frame 10; a 400 ms transition is half done at frame 16 (6 of 12 frames).
    assert!(near(pixel(&still("transition.tsx", 9, 1.0), 32, 32), [255, 0, 0, 255], 2), "before the change");
    let half = still("transition.tsx", 16, 1.0);
    assert!(near(pixel(&half, 32, 32), [128, 0, 128, 255], 3), "{:?}", pixel(&half, 32, 32));
    assert!(near(pixel(&still("transition.tsx", 30, 1.0), 32, 32), [0, 0, 255, 255], 2), "after it ends");
}

#[test]
fn on_ready_changes_what_a_later_frame_draws_for_any_worker_count() {
    if !have_gpu() || !have_ffmpeg() {
        return;
    }
    // onReady sets the colour to blue while frame 0 is built, so frame 0 is red and frame 1 on is blue.
    let red = still("ready.tsx", 0, 1.0);
    assert!(near(pixel(&red, 32, 32), [255, 0, 0, 255], 2), "{:?}", pixel(&red, 32, 32));
    let later = still("ready.tsx", 3, 1.0);
    assert!(near(pixel(&later, 32, 32), [0, 0, 255, 255], 2), "{:?}", pixel(&later, 32, 32));
    assert_eq!(hashes("ready.tsx", None, 1, None), hashes("ready.tsx", None, 4, None));
}
