//! GPU views in compositions: a renderer the app registers draws its box, its frame is the composition time's, the
//! pixels are the same for any worker count and for a range of frames rendered alone, a view with a radius is clipped,
//! and a translucent view is composited premultiplied. The tests need a GPU adapter: without one they skip, unless
//! `NSH_REQUIRE_GPU` is set, which makes them fail. The hash test also needs ffmpeg.

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use nsh_core::{JsonValue, element::Registry};
use nsh_gpu::{GpuFrame, GpuRegistry, GpuRenderer, wgpu};
use nsh_media::{Hardware, ffmpeg_binary};
use nsh_motion::{Extensions, FrameRange, FramesJob, RenderJob, StillJob, render, render_frames, render_still};
use nsh_render::Gpu;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/gpu-view/clear.tsx")
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("nsh-motion-gpu-view-{name}-")).tempdir().expect("a temp dir")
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

fn have_ffmpeg() -> bool {
    if Command::new(ffmpeg_binary()).arg("-version").output().map(|output| output.status.success()).unwrap_or(false) {
        true
    } else {
        eprintln!("skipping: ffmpeg is not available");
        false
    }
}

/// Clears its frame to red (its `red` prop) and green (half the composition time in seconds), at its `alpha` prop.
/// Counts the frames it draws.
struct Clear {
    red: f64,
    alpha: f64,
    renders: Arc<AtomicU32>,
}

impl GpuRenderer for Clear {
    fn set_prop(&mut self, name: &str, value: Option<&JsonValue>) {
        let number = value.and_then(JsonValue::as_f64).unwrap_or(0.0);
        match name {
            "red" => self.red = number,
            "alpha" => self.alpha = number,
            _ => {}
        }
    }

    // Every frame is drawn, whatever changed: the frames of a range rendered alone must match.
    fn animating(&self) -> bool {
        true
    }

    fn render(&mut self, frame: &mut GpuFrame<'_>) {
        self.renders.fetch_add(1, Ordering::Relaxed);
        let alpha = self.alpha;
        let color = wgpu::Color { r: self.red * alpha, g: frame.time().as_secs_f64() * 0.5 * alpha, b: 0.0, a: alpha };
        let target = frame.target().clone();
        {
            let _pass = frame.encoder().begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(color), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        frame.emit("drawn", JsonValue::from(self.red));
    }
}

/// The extensions with the test renderer, which counts its frames in `renders`.
fn extensions(renders: &Arc<AtomicU32>) -> Extensions {
    let mut set = Registry::new();
    let renders = Arc::clone(renders);
    set.gpu_renderer("test/clear", move || Clear { red: 0.0, alpha: 1.0, renders: Arc::clone(&renders) });
    Extensions::default().with_ui_set(set)
}

/// The width and straight RGBA of composition `composition`'s frame `frame`, rendered as a still.
fn still(composition: &str, frame: u32) -> (u32, Vec<u8>) {
    let dir = scratch("still");
    let output = dir.path().join("frame.png");
    let mut job = StillJob::new(fixture(), &output);
    job.composition = Some(composition.to_owned());
    job.frame = frame;
    job.extensions = extensions(&Arc::new(AtomicU32::new(0)));
    render_still(&job).expect("renders");
    let (width, _, pixels) = decode_png(&output);
    (width, pixels)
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

fn pixel(frame: &(u32, Vec<u8>), x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * frame.0 + x) * 4) as usize;
    frame.1[offset..offset + 4].try_into().expect("four bytes")
}

fn assert_near(actual: [u8; 4], expected: [u8; 4], tolerance: i32, what: &str) {
    for channel in 0..4 {
        let diff = (i32::from(actual[channel]) - i32::from(expected[channel])).abs();
        assert!(diff <= tolerance, "{what}: {actual:?} is not near {expected:?}");
    }
}

/// The PNG files of a frames directory, by name, with their bytes.
fn frame_files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .expect("the frames directory")
        .map(|entry| {
            let path = entry.expect("an entry").path();
            (path.file_name().expect("a name").to_string_lossy().into_owned(), std::fs::read(&path).expect("a file"))
        })
        .collect();
    files.sort();
    files
}

/// Renders frames `range` of the composition `composition` into a fresh directory, with `workers` painters.
/// Returns the frame files and how many times the renderer drew.
fn frames(composition: &str, range: Option<FrameRange>, workers: usize) -> (Vec<(String, Vec<u8>)>, u32) {
    let dir = scratch("frames");
    let output = dir.path().join("frames");
    let renders = Arc::new(AtomicU32::new(0));
    let mut job = FramesJob::new(fixture(), &output);
    job.composition = Some(composition.to_owned());
    job.frames = range;
    job.concurrency = Some(workers);
    job.extensions = extensions(&renders);
    render_frames(&job, |_| {}).expect("renders");
    (frame_files(&output), renders.load(Ordering::Relaxed))
}

#[test]
fn a_gpu_view_draws_its_renderers_frame_at_the_composition_time() {
    if !have_gpu() {
        return;
    }
    // Frame 3 of 10 fps is 0.3 s: green is 0.3 * 0.5 of full, 38 of 255.
    let (width, pixels) = still("clear", 3);
    let frame = (width, pixels);
    assert_near(pixel(&frame, 32, 32), [255, 38, 0, 255], 1, "the view's center at frame 3");
    let (width, pixels) = still("clear", 0);
    assert_near(pixel(&(width, pixels), 32, 32), [255, 0, 0, 255], 1, "the view's center at frame 0");
}

#[test]
fn a_translucent_gpu_view_is_composited_premultiplied_over_what_is_behind_it() {
    if !have_gpu() {
        return;
    }
    // Premultiplied red at half alpha over white: 127.5 of red plus 127.5 of white in green and blue.
    let frame = still("translucent", 0);
    assert_near(pixel(&frame, 32, 32), [255, 128, 128, 255], 2, "half red over white");
}

#[test]
fn a_gpu_view_with_a_radius_is_clipped_to_it() {
    if !have_gpu() {
        return;
    }
    let frame = still("rounded", 0);
    assert_near(pixel(&frame, 0, 0), [255, 255, 255, 255], 1, "the corner shows the white behind it");
    assert_near(pixel(&frame, 32, 32), [255, 0, 0, 255], 1, "the center shows the view");
}

#[test]
fn the_worker_count_does_not_change_a_gpu_view_pixel() {
    if !have_gpu() {
        return;
    }
    let one = frames("clear", FrameRange::new(0, 3).ok(), 1);
    let four = frames("clear", FrameRange::new(0, 3).ok(), 4);
    assert_eq!(one.0.len(), 4);
    assert!(one.0 == four.0, "the frames of one and four painters are the same bytes");
}

#[test]
fn a_range_of_frames_rendered_alone_matches_the_same_frames_of_a_whole_render() {
    if !have_gpu() {
        return;
    }
    // The renderer is stepped through frames 0 to 6 in both renders: its frames 5 and 6 must match.
    let (whole, whole_draws) = frames("clear", FrameRange::new(0, 6).ok(), 2);
    let (part, part_draws) = frames("clear", FrameRange::new(5, 6).ok(), 2);
    assert_eq!(part.len(), 2);
    let pictures = |files: &[(String, Vec<u8>)]| files.iter().map(|(_, bytes)| bytes.clone()).collect::<Vec<_>>();
    assert_eq!(pictures(&part), pictures(&whole[5..]), "frames 5 and 6 match the whole render's");
    assert_eq!(whole_draws, 7, "every frame from 0 is drawn, painted or not");
    assert_eq!(part_draws, 7, "a range still steps and draws the frames before it");
}

#[test]
fn a_gpu_view_render_hashes_match_for_one_and_four_workers() {
    if !have_gpu() || !have_ffmpeg() {
        return;
    }
    let dir = scratch("hashes");
    let hashes_of = |name: &str, workers: usize| -> Vec<String> {
        let output = dir.path().join(format!("{name}.mp4"));
        let hashes = dir.path().join(format!("{name}.txt"));
        let mut job = RenderJob::new(fixture(), &output);
        job.composition = Some("clear".to_owned());
        job.frames = FrameRange::new(0, 3).ok();
        job.concurrency = Some(workers);
        job.frame_hashes = Some(hashes.clone());
        job.hardware = Hardware::Software;
        job.extensions = extensions(&Arc::new(AtomicU32::new(0)));
        render(&job, |_| {}).expect("renders");
        std::fs::read_to_string(hashes).expect("the hash file").lines().map(str::to_owned).collect()
    };
    let one = hashes_of("one", 1);
    assert_eq!(one.len(), 4);
    assert_eq!(one, hashes_of("four", 4));
}
