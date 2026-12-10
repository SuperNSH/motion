//! Shader views in compositions: an animated program moves with the frame, an effect draws through its
//! subtree, a transition mixes its two pictures at its progress, and the frames are the same whatever the
//! worker count or the range. Each test skips when ffmpeg is missing, or when no GPU adapter exists.

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU32, Ordering},
};

use nsh_media::ffmpeg_binary;
use nsh_motion::{FrameRange, RenderJob, StillJob, render, render_still};
use nsh_render::Gpu;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/shader").join(name)
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("nsh-motion-shader-{name}-")).tempdir().expect("a temp dir")
}

fn have_ffmpeg() -> bool {
    if Command::new(ffmpeg_binary()).arg("-version").output().map(|output| output.status.success()).unwrap_or(false) {
        true
    } else {
        eprintln!("skipping: ffmpeg is not available");
        false
    }
}

fn have_gpu() -> bool {
    if Gpu::lazy().available() {
        true
    } else {
        eprintln!("skipping: no GPU adapter on this machine");
        false
    }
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

/// The straight RGBA of frame `frame` of `entry`, rendered as a still.
fn still(entry: &str, frame: u32) -> (u32, Vec<u8>) {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let dir = scratch("still");
    let output = dir.path().join(format!("frame-{}.png", NEXT.fetch_add(1, Ordering::Relaxed)));
    let mut job = StillJob::new(fixture(entry), &output);
    job.frame = frame;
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

/// Renders `entry` with `frames` and `workers` and returns its frame hashes.
fn hashes(entry: &str, frames: Option<FrameRange>, workers: usize) -> Vec<String> {
    let dir = scratch("hashes");
    let output = dir.path().join("out.mp4");
    let hashes = dir.path().join("hashes.txt");
    let mut job = RenderJob::new(fixture(entry), &output);
    job.frames = frames;
    job.concurrency = Some(workers);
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
    let first = still("clock.tsx", 0);
    let middle = still("clock.tsx", 15);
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
    assert_eq!(hashes("clock.tsx", None, 1), hashes("clock.tsx", None, 4));
}

#[test]
fn a_frame_range_renders_the_same_shader_frames_as_the_whole_render() {
    if !have_gpu() || !have_ffmpeg() {
        return;
    }
    let whole = hashes("clock.tsx", None, 2);
    let part = hashes("clock.tsx", Some(FrameRange::new(10, 12).unwrap()), 2);
    assert_eq!(part.len(), 3);
    assert_eq!(part.as_slice(), &whole[10..13], "the frames 10..12 match the whole render");
}

#[test]
fn an_effect_draws_through_the_children_it_wraps() {
    if !have_gpu() {
        return;
    }
    let frame = still("effect.tsx", 0);
    // The child's red half is inverted to cyan; the empty half shows the black behind it.
    assert!(near(pixel(&frame, 10, 10), [0, 255, 255, 255], 2), "{:?}", pixel(&frame, 10, 10));
    assert!(near(pixel(&frame, 10, 50), [0, 0, 0, 255], 2), "{:?}", pixel(&frame, 10, 50));
}

#[test]
fn a_transition_mixes_its_pictures_at_its_progress() {
    if !have_gpu() {
        return;
    }
    // The value changes at frame 10; a 400 ms transition is half done at frame 16 (6 of 12 frames).
    assert!(near(pixel(&still("transition.tsx", 9), 32, 32), [255, 0, 0, 255], 2), "before the change");
    let half = still("transition.tsx", 16);
    assert!(near(pixel(&half, 32, 32), [128, 0, 128, 255], 3), "{:?}", pixel(&half, 32, 32));
    assert!(near(pixel(&still("transition.tsx", 30), 32, 32), [0, 0, 255, 255], 2), "after it ends");
}
