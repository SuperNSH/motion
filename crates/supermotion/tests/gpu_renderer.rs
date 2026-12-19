use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
use supermotion::MotionBlur;
use supermotion::{EditDocument, FrameRange, FramesJob, RenderJob, Renderer, render, render_frames};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/render").join(name)
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("supermotion-test-{name}-")).tempdir().expect("a temp dir")
}

fn have_gpu() -> bool {
    let ready = nsh_render::SharedGpuContext::get().and_then(|shared| shared.ganesh_available());
    if cfg!(target_os = "macos") {
        ready.expect("a Mac has a Metal device");
        return true;
    }
    ready.is_ok()
}

fn hashes_at(renderer: Renderer, workers: usize, dir: &Path) -> Vec<String> {
    hashes_of("gpu-heavy.tsx", renderer, workers, dir)
}

fn hashes_of(entry: &str, renderer: Renderer, workers: usize, dir: &Path) -> Vec<String> {
    let tag = format!("{entry}-{renderer:?}-{workers}");
    let hashes = dir.join(format!("{tag}.txt"));
    let mut job = RenderJob::new(fixture(entry), dir.join(format!("{tag}.mp4")));
    job.renderer = renderer;
    job.concurrency = Some(workers);
    job.frame_hashes = Some(hashes.clone());
    job.null_encoder = true;
    let summary = render(&job, |_| {}).expect("renders");
    assert_eq!(summary.frames, 8);
    std::fs::read_to_string(hashes).expect("the hash file").lines().map(str::to_owned).collect()
}

fn png_frames(renderer: Renderer, dir: &Path) -> Vec<(u32, u32, Vec<u8>)> {
    png_frames_of("gpu-heavy.tsx", renderer, dir)
}

fn png_frames_of(entry: &str, renderer: Renderer, dir: &Path) -> Vec<(u32, u32, Vec<u8>)> {
    let out = dir.join(format!("{entry}-{renderer:?}"));
    let mut job = FramesJob::new(fixture(entry), &out);
    job.renderer = renderer;
    render_frames(&job, |_| {}).expect("renders the frames");
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(&out).expect("the frames").map(|entry| entry.expect("an entry").path()).collect();
    files.sort();
    files
        .iter()
        .map(|path| {
            let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).expect("a frame")));
            let mut reader = decoder.read_info().expect("a PNG");
            let mut rgba = vec![0; reader.output_buffer_size().expect("a size")];
            let info = reader.next_frame(&mut rgba).expect("its pixels");
            rgba.truncate(info.buffer_size());
            (info.width, info.height, rgba)
        })
        .collect()
}

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let squared: f64 = a.iter().zip(b).map(|(&x, &y)| (f64::from(x) - f64::from(y)).powi(2)).sum();
    let mse = squared / a.len() as f64;
    if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0 * 255.0 / mse).log10() }
}

fn ssim(a: &[u8], b: &[u8], width: usize, height: usize, channels: usize) -> f64 {
    let luma = |p: &[u8]| 0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2]);
    let (c1, c2) = ((0.01f64 * 255.0).powi(2), (0.03f64 * 255.0).powi(2));
    let (mut total, mut windows) = (0.0, 0.0);
    for wy in (0..height.saturating_sub(7)).step_by(8) {
        for wx in (0..width.saturating_sub(7)).step_by(8) {
            let at = |i: usize| ((wy + i / 8) * width + wx + i % 8) * channels;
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
fn the_cpu_renderer_is_bit_identical_for_any_painter_count() {
    let dir = scratch("cpu-workers");
    assert_eq!(hashes_at(Renderer::Cpu, 1, dir.path()), hashes_at(Renderer::Cpu, 4, dir.path()));
}

#[test]
fn the_gpu_renderer_hashes_the_same_frames_for_any_painter_count() {
    if !have_gpu() {
        return;
    }
    let dir = scratch("gpu-workers");
    let one = hashes_at(Renderer::Gpu, 1, dir.path());
    assert_eq!(one, hashes_at(Renderer::Gpu, 4, dir.path()));
    assert_eq!(one, hashes_at(Renderer::Gpu, 3, dir.path()));
}

#[test]
fn the_gpu_renderer_matches_the_cpu_renderer_within_psnr_and_ssim() {
    if !have_gpu() {
        return;
    }
    let dir = scratch("gpu-parity");
    let cpu = png_frames(Renderer::Cpu, dir.path());
    let gpu = png_frames(Renderer::Gpu, dir.path());
    assert_eq!(cpu.len(), 8);
    assert_eq!(cpu.len(), gpu.len());
    for (index, ((width, height, a), (_, _, b))) in cpu.iter().zip(&gpu).enumerate() {
        let channels = a.len() / (*width as usize * *height as usize);
        let (db, similar) = (psnr(a, b), ssim(a, b, *width as usize, *height as usize, channels));
        assert!(db >= 40.0 && similar >= 0.995, "frame {index}: {db:.2} dB, SSIM {similar:.5}");
    }
}

#[test]
fn the_gpu_and_cpu_renderers_paint_different_bytes_for_a_heavy_scene() {
    if !have_gpu() {
        return;
    }
    let dir = scratch("gpu-distinct");
    assert_ne!(hashes_at(Renderer::Cpu, 2, dir.path()), hashes_at(Renderer::Gpu, 2, dir.path()));
    assert_eq!(hashes_at(Renderer::Auto, 2, dir.path()), hashes_at(Renderer::Gpu, 2, dir.path()));
}

#[test]
fn auto_moves_to_the_gpu_on_the_first_frame_that_gains_from_it_for_any_painter_count() {
    if !have_gpu() {
        return;
    }
    let dir = scratch("gpu-late");
    let auto = hashes_of("gpu-late.tsx", Renderer::Auto, 1, dir.path());
    assert_eq!(auto, hashes_of("gpu-late.tsx", Renderer::Auto, 4, dir.path()), "1 and 4 painters");
    let cpu = hashes_of("gpu-late.tsx", Renderer::Cpu, 1, dir.path());
    let gpu = hashes_of("gpu-late.tsx", Renderer::Gpu, 1, dir.path());
    assert_ne!(cpu[1], gpu[1], "the renderers paint the blurred frames differently");
    assert_eq!(auto[0], cpu[0], "the title card stays on the CPU");
    assert_eq!(auto[1..], gpu[1..], "the blurred frames are painted on the GPU");
}

#[test]
fn a_3d_scene_on_the_gpu_hashes_the_same_frames_for_any_painter_count() {
    if !have_gpu() {
        return;
    }
    let dir = scratch("gpu-3d-workers");
    let one = hashes_of("gpu-3d.tsx", Renderer::Gpu, 1, dir.path());
    assert_eq!(one, hashes_of("gpu-3d.tsx", Renderer::Gpu, 4, dir.path()));
    assert_ne!(one, hashes_of("gpu-3d.tsx", Renderer::Cpu, 1, dir.path()), "the GPU draws the 3D scene itself");
}

fn cold_hashes(painters: usize, dir: &Path, run: usize) -> Vec<String> {
    let hashes = dir.join(format!("startup-{painters}-{run}.txt"));
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_supermotion"))
        .arg("render")
        .arg(fixture("gpu-3d-startup.tsx"))
        .arg("-o")
        .arg(dir.join(format!("startup-{painters}-{run}.mp4")))
        .args(["--frames", "0-7", "--renderer", "gpu", "--hardware", "auto", "--concurrency", &painters.to_string()])
        .arg("--frame-hashes")
        .arg(&hashes)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .expect("the binary runs");
    assert!(status.success(), "the render exits with {status}");
    std::fs::read_to_string(hashes).expect("the hash file").lines().map(str::to_owned).collect()
}

#[test]
fn a_busy_3d_scene_drawn_by_four_painters_from_a_cold_start_hashes_the_frames_one_painter_draws() {
    if !have_gpu() || !nsh_media::ffmpeg_installed() {
        return;
    }
    let dir = scratch("gpu-3d-startup");
    let one = cold_hashes(1, dir.path(), 0);
    assert_eq!(one.len(), 8);
    for run in 0..6 {
        let four = cold_hashes(4, dir.path(), run);
        let differ: Vec<usize> = (0..one.len()).filter(|&frame| four.get(frame) != one.get(frame)).collect();
        assert!(differ.is_empty(), "run {run} at four painters differs at frames {differ:?}");
    }
}

#[test]
fn a_3d_scene_on_the_gpu_matches_the_cpu_rasterizer_within_psnr_and_ssim() {
    if !have_gpu() {
        return;
    }
    let dir = scratch("gpu-3d-parity");
    let cpu = png_frames_of("gpu-3d.tsx", Renderer::Cpu, dir.path());
    let gpu = png_frames_of("gpu-3d.tsx", Renderer::Gpu, dir.path());
    assert_eq!(cpu.len(), 8);
    assert_eq!(cpu.len(), gpu.len());
    for (index, ((width, height, a), (_, _, b))) in cpu.iter().zip(&gpu).enumerate() {
        let channels = a.len() / (*width as usize * *height as usize);
        let (db, similar) = (psnr(a, b), ssim(a, b, *width as usize, *height as usize, channels));
        eprintln!("3D frame {index}: {db:.2} dB, SSIM {similar:.5}");
        assert!(db >= 37.0 && similar >= 0.99, "frame {index}: {db:.2} dB, SSIM {similar:.5}");
    }
}

fn studio_fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/studio").join(name)
}

fn studio_hashes(entry: &Path, renderer: Renderer, workers: usize, dir: &Path, studio: bool) -> Vec<String> {
    let tag = format!("{}-{studio}-{renderer:?}-{workers}", entry.file_stem().unwrap().to_string_lossy());
    let hashes = dir.join(format!("{tag}.txt"));
    let mut job = RenderJob::new(entry, dir.join(format!("{tag}.mp4")));
    job.renderer = renderer;
    job.concurrency = Some(workers);
    job.frames = Some(FrameRange::new(0, 39).expect("the range").into());
    job.frame_hashes = Some(hashes.clone());
    job.null_encoder = true;
    job.encoding.muted = true;
    if studio {
        let sidecar = std::fs::read_to_string(studio_fixture("studio-sidecar.json")).expect("the shared sidecar");
        let compositions = EditDocument::read_sidecar(&sidecar, |_| 30.0).expect("the sidecar parses");
        job.studio = Some(("reel".to_owned(), compositions["reel"].clone()));
    }
    let summary = render(&job, |_| {}).expect("renders");
    assert_eq!(summary.frames, 40);
    std::fs::read_to_string(hashes).expect("the hash file").lines().map(str::to_owned).collect()
}

#[test]
fn a_studio_overlay_hashes_the_same_frames_for_any_painter_count_on_the_gpu() {
    if !have_gpu() {
        return;
    }
    let dir = scratch("gpu-studio-workers");
    let entry = studio_fixture("reel.tsx");
    let one = studio_hashes(&entry, Renderer::Gpu, 1, dir.path(), true);
    assert_eq!(one.len(), 40);
    assert_eq!(one, studio_hashes(&entry, Renderer::Gpu, 4, dir.path(), true), "the GPU render");
    let cpu = studio_hashes(&entry, Renderer::Cpu, 1, dir.path(), true);
    assert_eq!(cpu, studio_hashes(&entry, Renderer::Cpu, 4, dir.path(), true), "the CPU render");
    let plain = studio_hashes(&entry, Renderer::Cpu, 1, dir.path(), false);
    assert_ne!(cpu[15], plain[15], "the overlay is painted at frame 15");
}

#[test]
fn a_webgpu_canvas_hashes_the_same_frames_for_any_painter_count_on_either_renderer() {
    if !have_gpu() {
        return;
    }
    let dir = scratch("webgpu-workers");
    for renderer in [Renderer::Cpu, Renderer::Gpu] {
        let one = hashes_of("webgpu-canvas.tsx", renderer, 1, dir.path());
        assert_eq!(one, hashes_of("webgpu-canvas.tsx", renderer, 4, dir.path()), "{renderer:?}");
        assert_ne!(one[0], one[1], "{renderer:?}: the canvas is animated");
    }
    assert_eq!(
        hashes_of("webgpu-canvas.tsx", Renderer::Auto, 2, dir.path()),
        hashes_of("webgpu-canvas.tsx", Renderer::Gpu, 2, dir.path()),
        "auto paints a WebGPU canvas on the GPU"
    );
}

#[test]
fn a_webgpu_canvas_on_the_gpu_matches_the_cpu_renderer_within_psnr_and_ssim() {
    if !have_gpu() {
        return;
    }
    let dir = scratch("webgpu-parity");
    let cpu = png_frames_of("webgpu-canvas.tsx", Renderer::Cpu, dir.path());
    let gpu = png_frames_of("webgpu-canvas.tsx", Renderer::Gpu, dir.path());
    assert_eq!(cpu.len(), 8);
    assert_eq!(cpu.len(), gpu.len());
    for (index, ((width, height, a), (_, _, b))) in cpu.iter().zip(&gpu).enumerate() {
        let channels = a.len() / (*width as usize * *height as usize);
        let colors: std::collections::HashSet<&[u8]> = a.chunks_exact(channels).collect();
        assert!(colors.len() > 64, "frame {index} has {} colors: the canvas drew nothing", colors.len());
        let (db, similar) = (psnr(a, b), ssim(a, b, *width as usize, *height as usize, channels));
        eprintln!("WebGPU frame {index}: {db:.2} dB, SSIM {similar:.5}");
        assert!(db >= 40.0 && similar >= 0.995, "frame {index}: {db:.2} dB, SSIM {similar:.5}");
    }
}

#[cfg(target_os = "macos")]
fn rgb_frames(video: &Path, frame_bytes: usize) -> Vec<Vec<u8>> {
    let output = std::process::Command::new(nsh_media::ffmpeg_binary())
        .args(["-v", "error", "-i"])
        .arg(video)
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .expect("ffmpeg runs");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    output.stdout.chunks_exact(frame_bytes).map(<[u8]>::to_vec).collect()
}

#[cfg(target_os = "macos")]
fn render_native(
    dir: &Path,
    renderer: Renderer,
    workers: usize,
    blur: Option<MotionBlur>,
) -> (PathBuf, String, u64, u32) {
    let tag = format!("{renderer:?}-{workers}-{}", blur.map_or(1, |blur| blur.samples));
    let (video, hashes, timings) =
        (dir.join(format!("{tag}.mp4")), dir.join(format!("{tag}.txt")), dir.join(format!("{tag}.json")));
    let mut job = RenderJob::new(fixture("gpu-zero-copy.tsx"), &video);
    job.renderer = renderer;
    job.backend = nsh_media::Backend::Native;
    job.concurrency = Some(workers);
    job.frame_hashes = Some(hashes.clone());
    job.timings = Some(timings.clone());
    job.motion_blur = blur;
    let summary = render(&job, |_| {}).expect("renders");
    let report: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(timings).expect("the timings")).expect("JSON timings");
    let zero_copy = report["zero_copy_frames"].as_u64().expect("a zero-copy count");
    (video, std::fs::read_to_string(hashes).expect("the hash file"), zero_copy, summary.painted)
}

#[cfg(target_os = "macos")]
fn assert_native_parity(gpu_video: &Path, cpu_video: &Path) {
    let info = nsh_media::probe(gpu_video).expect("probes");
    assert_eq!(info.codec, "h264");
    assert_eq!(info.frames, 8);
    assert_eq!(info.color_primaries.as_deref(), Some("bt709"));
    assert_eq!(info.color_transfer.as_deref(), Some("bt709"));
    assert_eq!(info.color_space.as_deref(), Some("bt709"));
    let frame_bytes = 320 * 180 * 3;
    let (gpu, cpu) = (rgb_frames(gpu_video, frame_bytes), rgb_frames(cpu_video, frame_bytes));
    assert_eq!(gpu.len(), 8);
    assert_eq!(gpu.len(), cpu.len());
    for (index, (a, b)) in gpu.iter().zip(&cpu).enumerate() {
        let (db, similar) = (psnr(a, b), ssim(a, b, 320, 180, 3));
        assert!(db >= 40.0 && similar >= 0.995, "frame {index}: {db:.2} dB, SSIM {similar:.5}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_gpu_render_hands_the_native_encoder_its_own_pixel_buffers() {
    if !have_gpu() || !nsh_media::ffmpeg_installed() {
        return;
    }
    let dir = scratch("zero-copy");
    let (gpu_video, gpu_hashes, gpu_zero_copy, painted) = render_native(dir.path(), Renderer::Gpu, 1, None);
    assert!(painted > 0);
    assert_eq!(gpu_zero_copy, u64::from(painted), "every painted frame is a pixel buffer");
    let (_, gpu_hashes_4, _, _) = render_native(dir.path(), Renderer::Gpu, 4, None);
    assert_eq!(gpu_hashes, gpu_hashes_4);
    let (cpu_video, _, cpu_zero_copy, _) = render_native(dir.path(), Renderer::Cpu, 2, None);
    assert_eq!(cpu_zero_copy, 0);
    assert_native_parity(&gpu_video, &cpu_video);
}

#[cfg(target_os = "macos")]
#[test]
fn a_gpu_motion_blur_resolves_its_sub_frames_into_the_native_encoders_pixel_buffers() {
    if !have_gpu() || !nsh_media::ffmpeg_installed() {
        return;
    }
    let dir = scratch("zero-copy-blur");
    let blur = Some(MotionBlur::new(16, 180.0).expect("a valid blur"));
    let (gpu_video, gpu_hashes, gpu_zero_copy, painted) = render_native(dir.path(), Renderer::Gpu, 1, blur);
    assert!(painted > 0);
    assert_eq!(gpu_zero_copy, u64::from(painted), "every blended frame is a pixel buffer");
    let (_, gpu_hashes_4, _, _) = render_native(dir.path(), Renderer::Gpu, 4, blur);
    assert_eq!(gpu_hashes, gpu_hashes_4);
    let (cpu_video, _, cpu_zero_copy, _) = render_native(dir.path(), Renderer::Cpu, 2, blur);
    assert_eq!(cpu_zero_copy, 0);
    assert_native_parity(&gpu_video, &cpu_video);
}
