//! GPU views in compositions: a renderer the app registers draws its box; its frames follow the composition time, are the
//! same for any worker count and for a range rendered alone, and are held while nothing changes; a view with a radius is
//! clipped; a translucent view is composited premultiplied; a renderer's events reach its handlers; a panic fails only the
//! render. The tests need a GPU adapter: without one they skip, unless `NSH_REQUIRE_GPU` is set, which makes them fail. The
//! hash tests also need ffmpeg.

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
use nsh_render::{Gpu, SharedGpuContext};
use supermotion::{
    Extensions, FrameRange, FramesJob, RenderJob, Renderer, StillJob, render, render_frames, render_still,
};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/gpu-view/clear.tsx")
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("supermotion-gpu-view-{name}-")).tempdir().expect("a temp dir")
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

/// Whether the GPU painter can run: a GPU adapter with a Metal or Vulkan device Skia takes.
fn have_gpu_painter() -> bool {
    if !have_gpu() {
        return false;
    }
    match SharedGpuContext::get().and_then(|shared| shared.ganesh_available()) {
        Ok(()) => true,
        Err(message) => {
            if cfg!(target_os = "macos") {
                panic!("a Mac has a Metal device: {message}");
            }
            eprintln!("skipping: {message}");
            false
        }
    }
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
/// Emits `drawn` with its red. Counts the frames it draws.
struct Clear {
    red: f64,
    alpha: f64,
    animating: bool,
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

    fn animating(&self) -> bool {
        self.animating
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

/// Panics when it is drawn.
struct Panic;

impl GpuRenderer for Panic {
    fn render(&mut self, _: &mut GpuFrame<'_>) {
        panic!("boom");
    }
}

/// The extensions with the test renderers. `renders` counts the frames of the two Clear renderers.
fn extensions(renders: &Arc<AtomicU32>) -> Extensions {
    let mut set = Registry::ui_set("test/gpu");
    let (moving, still) = (Arc::clone(renders), Arc::clone(renders));
    set.gpu_renderer("test/clear", move || Clear {
        red: 0.0,
        alpha: 1.0,
        animating: true,
        renders: Arc::clone(&moving),
    });
    set.gpu_renderer("test/still", move || Clear {
        red: 0.0,
        alpha: 1.0,
        animating: false,
        renders: Arc::clone(&still),
    });
    set.gpu_renderer("test/panic", || Panic);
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
    decode(file)
}

fn decode(source: impl std::io::BufRead + std::io::Seek) -> (u32, u32, Vec<u8>) {
    let mut reader = png::Decoder::new(source).read_info().expect("a PNG header");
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

/// The frame pictures of a frames directory, without their names.
fn pictures(files: &[(String, Vec<u8>)]) -> Vec<Vec<u8>> {
    files.iter().map(|(_, bytes)| bytes.clone()).collect()
}

/// Renders frames `range` of the composition `composition` into a fresh directory, with `workers` painters.
/// Returns the frame files and how many times the renderers drew.
fn frames(composition: &str, range: Option<FrameRange>, workers: usize) -> (Vec<(String, Vec<u8>)>, u32) {
    frames_on(composition, range, workers, Renderer::Auto)
}

/// As [`frames`], painted by `renderer`.
fn frames_on(
    composition: &str,
    range: Option<FrameRange>,
    workers: usize,
    renderer: Renderer,
) -> (Vec<(String, Vec<u8>)>, u32) {
    let dir = scratch("frames");
    let output = dir.path().join("frames");
    let renders = Arc::new(AtomicU32::new(0));
    let mut job = FramesJob::new(fixture(), &output);
    job.composition = Some(composition.to_owned());
    job.frames = range.map(|range| range.into());
    job.concurrency = Some(workers);
    job.renderer = renderer;
    job.extensions = extensions(&renders);
    render_frames(&job, |_| {}).expect("renders");
    (frame_files(&output), renders.load(Ordering::Relaxed))
}

/// The hash of each frame of `range` of `composition`, from a video render with one painter.
fn hashes(composition: &str, range: FrameRange) -> Vec<String> {
    let dir = scratch("hashes");
    let output = dir.path().join("out.mp4");
    let hashes = dir.path().join("hashes.txt");
    let mut job = RenderJob::new(fixture(), &output);
    job.composition = Some(composition.to_owned());
    job.frames = Some(range.into());
    job.concurrency = Some(1);
    job.frame_hashes = Some(hashes.clone());
    job.hardware = Hardware::Software;
    job.extensions = extensions(&Arc::new(AtomicU32::new(0)));
    render(&job, |_| {}).expect("renders");
    std::fs::read_to_string(hashes)
        .expect("the hash file")
        .lines()
        .map(|line| line.split_whitespace().last().unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn a_gpu_view_draws_its_renderers_frame_at_the_composition_time() {
    if !have_gpu() {
        return;
    }
    // Frame 3 of 10 fps is 0.3 s: green is 0.3 * 0.5 of full, 38 of 255.
    assert_near(pixel(&still("clear", 3), 32, 32), [255, 38, 0, 255], 1, "the view's center at frame 3");
    assert_near(pixel(&still("clear", 0), 32, 32), [255, 0, 0, 255], 1, "the view's center at frame 0");
}

#[test]
fn a_translucent_gpu_view_is_composited_premultiplied_over_what_is_behind_it() {
    if !have_gpu() {
        return;
    }
    // Premultiplied red at half alpha over white: 127.5 of red plus 127.5 of white in green and blue.
    assert_near(pixel(&still("translucent", 0), 32, 32), [255, 128, 128, 255], 2, "half red over white");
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
fn a_view_70_points_wide_is_drawn_to_its_last_column() {
    if !have_gpu() {
        return;
    }
    // 70 pixels make a row of 280 bytes, which the read-back pads to 512: the last column must not shift.
    let frame = still("wide", 0);
    assert_eq!(frame.0, 70);
    assert_near(pixel(&frame, 0, 20), [255, 0, 0, 255], 1, "the first column");
    assert_near(pixel(&frame, 69, 20), [255, 0, 0, 255], 1, "the last column");
}

#[test]
fn an_event_of_a_renderer_changes_a_later_frame() {
    if !have_gpu() {
        return;
    }
    // The renderer emits "drawn" with its red, and the handler sets red to a quarter: frame 2 draws it.
    assert_near(pixel(&still("handler", 0), 32, 32), [255, 0, 0, 255], 1, "frame 0 draws red 1");
    assert_near(pixel(&still("handler", 2), 32, 32), [64, 25, 0, 255], 2, "frame 2 draws the handler's red");
}

#[test]
fn a_renderer_that_panics_fails_its_render_with_the_panic() {
    if !have_gpu() {
        return;
    }
    let dir = scratch("panic");
    let output = dir.path().join("frame.png");
    let mut job = StillJob::new(fixture(), &output);
    job.composition = Some("panic".to_owned());
    job.extensions = extensions(&Arc::new(AtomicU32::new(0)));
    let error = render_still(&job).expect_err("a panicking renderer fails the render");
    assert!(error.to_string().contains("its renderer panicked: boom"), "{error}");
}

#[test]
fn a_transition_over_a_gpu_view_renders_with_nothing_left_unresolved() {
    if !have_gpu() {
        return;
    }
    // The transition starts at frame 10 and runs for 400 ms (4 frames at 10 fps): frame 11 draws it.
    let (width, pixels) = still("transition", 11);
    assert_eq!(width, 64);
    assert_eq!(pixels.len(), 64 * 64 * 4);
}

#[test]
fn a_view_with_no_frame_shows_nothing_and_does_not_fail_the_render() {
    if !have_gpu() {
        return;
    }
    // A 10000 x 1 box is scaled to 0 pixels high: no frame, so its picture is transparent over the white behind it.
    assert_near(pixel(&still("tiny", 0), 32, 32), [255, 255, 255, 255], 0, "the white behind the view");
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
    assert_eq!(pictures(&part), pictures(&whole[5..]), "frames 5 and 6 match the whole render's");
    assert_eq!(whole_draws, 7, "every frame from 0 is drawn, painted or not");
    assert_eq!(part_draws, 7, "a range still steps and draws the frames before it");
}

#[test]
fn a_view_drawn_at_frame_0_shows_in_a_later_range() {
    if !have_gpu() {
        return;
    }
    // The static renderer draws once, at frame 0; its frame is read back only where frames 5 and 6 show it.
    let (whole, whole_draws) = frames("still", FrameRange::new(0, 6).ok(), 2);
    let (part, part_draws) = frames("still", FrameRange::new(5, 6).ok(), 2);
    assert_eq!((whole_draws, part_draws), (1, 1), "a view that does not animate draws once");
    assert_eq!(pictures(&part), pictures(&whole[5..]), "frames 5 and 6 match the whole render's");
    let (width, height, rgba) = decode(std::io::Cursor::new(&part[0].1[..]));
    assert_eq!((width, height), (64, 64));
    assert_near(pixel(&(width, rgba), 32, 32), [255, 0, 0, 255], 1, "the held frame shows the red");
}

#[test]
fn animating_frames_hash_apart_and_a_static_view_is_held() {
    if !have_gpu() || !have_ffmpeg() {
        return;
    }
    let moving = hashes("clear", FrameRange::new(0, 3).expect("a range"));
    let held = hashes("still", FrameRange::new(0, 3).expect("a range"));
    assert_eq!(moving.len(), 4);
    assert!(moving.windows(2).all(|pair| pair[0] != pair[1]), "{moving:?}");
    assert!(held.windows(2).all(|pair| pair[0] == pair[1]), "{held:?}");
}

#[test]
fn a_gpu_view_render_hashes_match_for_one_and_four_workers_on_either_renderer() {
    if !have_gpu_painter() || !have_ffmpeg() {
        return;
    }
    let dir = scratch("workers");
    let hashes_of = |renderer: Renderer, workers: usize| -> Vec<String> {
        let name = format!("{renderer:?}-{workers}");
        let output = dir.path().join(format!("{name}.mp4"));
        let hashes = dir.path().join(format!("{name}.txt"));
        let mut job = RenderJob::new(fixture(), &output);
        job.composition = Some("rounded".to_owned());
        job.frames = FrameRange::new(0, 3).ok().map(|range| range.into());
        job.concurrency = Some(workers);
        job.renderer = renderer;
        job.frame_hashes = Some(hashes.clone());
        job.hardware = Hardware::Software;
        job.extensions = extensions(&Arc::new(AtomicU32::new(0)));
        render(&job, |_| {}).expect("renders");
        std::fs::read_to_string(hashes).expect("the hash file").lines().map(str::to_owned).collect()
    };
    for renderer in [Renderer::Cpu, Renderer::Gpu] {
        let one = hashes_of(renderer, 1);
        assert_eq!(one.len(), 4, "{renderer:?}");
        assert_eq!(one, hashes_of(renderer, 4), "{renderer:?}");
        assert!(one.windows(2).all(|pair| pair[0] != pair[1]), "{renderer:?}: the view animates: {one:?}");
    }
}

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let squared: f64 = a.iter().zip(b).map(|(&x, &y)| (f64::from(x) - f64::from(y)).powi(2)).sum();
    let mse = squared / a.len() as f64;
    if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0 * 255.0 / mse).log10() }
}

fn ssim(a: &[u8], b: &[u8], width: usize, height: usize) -> f64 {
    let luma = |p: &[u8]| 0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2]);
    let (c1, c2) = ((0.01f64 * 255.0).powi(2), (0.03f64 * 255.0).powi(2));
    let (mut total, mut windows) = (0.0, 0.0);
    for wy in (0..height.saturating_sub(7)).step_by(8) {
        for wx in (0..width.saturating_sub(7)).step_by(8) {
            let at = |i: usize| ((wy + i / 8) * width + wx + i % 8) * 4;
            let xs: Vec<f64> = (0..64).map(|i| luma(&a[at(i)..at(i) + 3])).collect();
            let ys: Vec<f64> = (0..64).map(|i| luma(&b[at(i)..at(i) + 3])).collect();
            let (mx, my) = (xs.iter().sum::<f64>() / 64.0, ys.iter().sum::<f64>() / 64.0);
            let vx = xs.iter().map(|x| (x - mx).powi(2)).sum::<f64>() / 63.0;
            let vy = ys.iter().map(|y| (y - my).powi(2)).sum::<f64>() / 63.0;
            let cov = xs.iter().zip(&ys).map(|(x, y)| (x - mx) * (y - my)).sum::<f64>() / 63.0;
            total += ((2.0 * mx * my + c1) * (2.0 * cov + c2)) / ((mx * mx + my * my + c1) * (vx + vy + c2));
            windows += 1.0;
        }
    }
    total / windows
}

#[test]
fn a_gpu_view_on_the_gpu_painter_matches_the_cpu_painter_within_psnr_and_ssim() {
    if !have_gpu_painter() {
        return;
    }
    // why: Ganesh and raster anti-alias a rounded clip differently, and a 64-pixel frame is mostly its edges.
    for (composition, min_db, min_ssim) in
        [("clear", 40.0, 0.995), ("translucent", 40.0, 0.995), ("wide", 40.0, 0.995), ("rounded", 38.0, 0.99)]
    {
        let (cpu, _) = frames_on(composition, FrameRange::new(0, 3).ok(), 2, Renderer::Cpu);
        let (gpu, _) = frames_on(composition, FrameRange::new(0, 3).ok(), 2, Renderer::Gpu);
        assert_eq!(cpu.len(), 4);
        for ((name, a), (_, b)) in cpu.iter().zip(&gpu) {
            let ((width, height, a), (_, _, b)) =
                (decode(std::io::Cursor::new(&a[..])), decode(std::io::Cursor::new(&b[..])));
            let (db, similar) = (psnr(&a, &b), ssim(&a, &b, width as usize, height as usize));
            eprintln!("{composition} {name}: {db:.2} dB, SSIM {similar:.5}");
            assert!(db >= min_db && similar >= min_ssim, "{composition} {name}: {db:.2} dB, SSIM {similar:.5}");
        }
    }
}

/// Auto picks the GPU painter for a frame that shows a GPU view: on a Mac, every frame it paints is then a pixel
/// buffer the native encoder takes as it is.
#[cfg(target_os = "macos")]
#[test]
fn auto_paints_a_frame_with_a_gpu_view_on_the_gpu() {
    if !have_gpu_painter() {
        return;
    }
    let dir = scratch("auto");
    let zero_copy_of = |renderer: Renderer| -> (u64, u32) {
        let timings = dir.path().join(format!("{renderer:?}.json"));
        let mut job = RenderJob::new(fixture(), dir.path().join(format!("{renderer:?}.mp4")));
        job.composition = Some("rounded".to_owned());
        job.frames = FrameRange::new(0, 3).ok().map(|range| range.into());
        job.renderer = renderer;
        job.backend = nsh_media::Backend::Native;
        job.timings = Some(timings.clone());
        job.extensions = extensions(&Arc::new(AtomicU32::new(0)));
        let summary = render(&job, |_| {}).expect("renders");
        let report: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(timings).expect("the timings")).expect("JSON timings");
        (report["zero_copy_frames"].as_u64().expect("a zero-copy count"), summary.painted)
    };
    let (zero_copy, painted) = zero_copy_of(Renderer::Auto);
    assert!(painted > 0);
    assert_eq!(zero_copy, u64::from(painted), "auto paints every frame on the GPU");
    assert_eq!(zero_copy_of(Renderer::Cpu).0, 0, "the CPU painter hands over no pixel buffer");
}
