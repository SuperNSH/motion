use std::path::{Path, PathBuf};

use nsh_motion::{FramesJob, RenderJob, Renderer, render, render_frames};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/render").join(name)
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("nsh-motion-test-{name}-")).tempdir().expect("a temp dir")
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
    let tag = format!("{renderer:?}-{workers}");
    let hashes = dir.join(format!("{tag}.txt"));
    let mut job = RenderJob::new(fixture("gpu-heavy.tsx"), dir.join(format!("{tag}.mp4")));
    job.renderer = renderer;
    job.concurrency = Some(workers);
    job.frame_hashes = Some(hashes.clone());
    job.null_encoder = true;
    let summary = render(&job, |_| {}).expect("renders");
    assert_eq!(summary.frames, 8);
    std::fs::read_to_string(hashes).expect("the hash file").lines().map(str::to_owned).collect()
}

fn png_frames(renderer: Renderer, dir: &Path) -> Vec<(u32, u32, Vec<u8>)> {
    let out = dir.join(format!("{renderer:?}"));
    let mut job = FramesJob::new(fixture("gpu-heavy.tsx"), &out);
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
