mod assets;
mod encode;
#[cfg(feature = "metal")]
mod metal;
mod scene;
mod timer;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use skia_safe::{AlphaType, EncodedImageFormat, Surface};

use assets::{Assets, readback_info};
use encode::RunStats;
use scene::{Painter, new_surface};

const WIDTH: i32 = 1920;
const HEIGHT: i32 = 1080;
const FRAME_BYTES: usize = (WIDTH * HEIGHT * 4) as usize;

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let frames = arg_value(&args, "--frames").and_then(|v| v.parse().ok()).unwrap_or(300usize);
    let threads: Vec<usize> = arg_value(&args, "--threads")
        .map(|v| v.split(',').filter_map(|s| s.parse().ok()).collect())
        .unwrap_or_else(|| vec![1, 2, 4, 8]);
    let phase = arg_value(&args, "--phase").unwrap_or_else(|| "all".into());
    let naive = args.iter().any(|a| a == "--naive");
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let assets_dir = root.join("assets");
    let out_dir = out_dir();
    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;

    assets::ensure_pngs(&assets_dir)?;
    let assets = Assets::load(&assets_dir)?;
    println!("machine: {} logical cores", std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1));

    if phase == "all" || phase == "paint" {
        let opts = scene::Options { cached_blur: !naive, ..scene::Options::default() };
        measure_paint(&assets, &out_dir, frames, opts)?;
        measure_determinism(&assets, &[0, 7, 149, 299])?;
    }

    if phase == "all" || phase == "profile" {
        measure_profile(&assets, 40)?;
    }

    if phase == "all" || phase == "encode" {
        let mut results = Vec::new();
        for codec in [encode::Codec::X264, encode::Codec::VideoToolbox] {
            for &t in &threads {
                let out = out_dir.join(format!("{}-t{}.mp4", codec.label(), t));
                let stats = encode::run(Some(assets.clone()), codec, t, frames, &out, false)?;
                print_run(&stats);
                results.push(stats);
            }
            let out = out_dir.join(format!("{}-encode-only.mp4", codec.label()));
            let stats = encode::run(Some(assets.clone()), codec, 1, frames, &out, true)?;
            print_run(&stats);
            results.push(stats);
        }
        print_scaling(&results);
    }

    if phase == "metal" {
        #[cfg(feature = "metal")]
        metal::measure(&assets, frames)?;
        #[cfg(not(feature = "metal"))]
        println!("[metal] not compiled; run: cargo run --release --features metal -- --phase metal");
    }
    Ok(())
}

fn out_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("out")
}

fn arg_value(args: &[String], key: &str) -> Option<String> {
    args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
}

fn render_into(painter: &mut Painter, surface: &mut Surface, frame: usize, buf: &mut [u8], alpha: AlphaType) -> bool {
    {
        let canvas = surface.canvas();
        painter.render(canvas, frame);
    }
    let info = readback_info(alpha);
    surface.read_pixels(&info, buf, (WIDTH * 4) as usize, (0, 0))
}

fn measure_paint(assets: &Arc<Assets>, out_dir: &Path, frames: usize, opts: scene::Options) -> Result<(), String> {
    let mut painter = Painter::with_options(assets.clone(), opts);
    let mut surface = new_surface();
    let mut buf = vec![0u8; FRAME_BYTES];
    for k in 0..5 {
        render_into(&mut painter, &mut surface, k, &mut buf, AlphaType::Unpremul);
    }

    render_into(&mut painter, &mut surface, 0, &mut buf, AlphaType::Unpremul);
    let png = {
        let image = surface.image_snapshot();
        image.encode(None, EncodedImageFormat::PNG, 92).ok_or("png encode")?
    };
    let png_path = out_dir.join("still-frame-0000.png");
    std::fs::write(&png_path, png.as_bytes()).map_err(|e| e.to_string())?;

    let mut paint = Vec::with_capacity(frames);
    let mut paint_cpu = Vec::with_capacity(frames);
    let mut read = Vec::with_capacity(frames);
    let mut read_cpu = Vec::with_capacity(frames);
    for k in 0..frames {
        let started = Instant::now();
        let cpu = timer::thread_cpu_ns();
        {
            let canvas = surface.canvas();
            painter.render(canvas, k);
        }
        paint.push(started.elapsed());
        paint_cpu.push(timer::thread_cpu_ns() - cpu);
        let started = Instant::now();
        let cpu = timer::thread_cpu_ns();
        let info = readback_info(AlphaType::Unpremul);
        if !surface.read_pixels(&info, &mut buf, (WIDTH * 4) as usize, (0, 0)) {
            return Err("unpremul readback failed".into());
        }
        read.push(started.elapsed());
        read_cpu.push(timer::thread_cpu_ns() - cpu);
    }

    let mut paint_premul = Vec::new();
    let mut read_premul = Vec::new();
    for k in 0..60 {
        let started = Instant::now();
        {
            let canvas = surface.canvas();
            painter.render(canvas, k);
        }
        paint_premul.push(started.elapsed());
        let started = Instant::now();
        let info = readback_info(AlphaType::Premul);
        if !surface.read_pixels(&info, &mut buf, (WIDTH * 4) as usize, (0, 0)) {
            return Err("premul readback failed".into());
        }
        read_premul.push(started.elapsed());
    }

    println!(
        "[paint] blurs={} frames={frames} wall_paint={:.3} ms (p50 {:.3}, p95 {:.3}) cpu_paint={:.3} ms (p50 {:.3}, p95 {:.3}) wall_read={:.3} ms cpu_read={:.3} ms",
        if opts.cached_blur { "cached" } else { "naive" },
        ms(mean(&paint)),
        ms(percentile(&paint, 0.5)),
        ms(percentile(&paint, 0.95)),
        ns_mean_ms(&paint_cpu),
        ns_p50_ms(&paint_cpu),
        ns_p95_ms(&paint_cpu),
        ms(mean(&read)),
        ns_mean_ms(&read_cpu),
    );
    println!(
        "[paint] premul readback={:.3} ms (vs unpremul {:.3} ms over {} frames); still={}",
        ms(mean(&read_premul)),
        ms(mean(&read)),
        read_premul.len(),
        png_path.display()
    );
    Ok(())
}

fn measure_determinism(assets: &Arc<Assets>, frames: &[usize]) -> Result<(), String> {
    let a_assets = assets.clone();
    let a_frames = frames.to_vec();
    let a = thread::spawn(move || a_frames.iter().map(|&k| render_bytes(&a_assets, k)).collect::<Vec<_>>());
    let b_assets = assets.clone();
    let b_frames = frames.to_vec();
    let b = thread::spawn(move || b_frames.iter().map(|&k| render_bytes(&b_assets, k)).collect::<Vec<_>>());
    let a = a.join().map_err(|_| "determinism thread A panicked")?;
    let b = b.join().map_err(|_| "determinism thread B panicked")?;

    let mut all_equal = true;
    for (i, &k) in frames.iter().enumerate() {
        let equal = a[i] == b[i];
        all_equal &= equal;
        println!("[determinism] frame={k:03} cross-thread identical={equal} hash={:016x}", fnv1a(&a[i]));
    }

    let mut painter = Painter::new(assets.clone());
    let mut surface = new_surface();
    let mut first = vec![0u8; FRAME_BYTES];
    let mut second = vec![0u8; FRAME_BYTES];
    let k = frames[1.min(frames.len() - 1)];
    let ok1 = render_into(&mut painter, &mut surface, k, &mut first, AlphaType::Unpremul);
    let ok2 = render_into(&mut painter, &mut surface, k, &mut second, AlphaType::Unpremul);
    let same_surface = ok1 && ok2 && first == second;
    println!("[determinism] frame={k:03} same-surface repaint identical={same_surface}");
    if !(all_equal && same_surface) {
        return Err("determinism check failed".into());
    }
    Ok(())
}

fn render_bytes(assets: &Arc<Assets>, frame: usize) -> Vec<u8> {
    let mut painter = Painter::new(assets.clone());
    let mut surface = new_surface();
    let mut buf = vec![0u8; FRAME_BYTES];
    assert!(render_into(&mut painter, &mut surface, frame, &mut buf, AlphaType::Unpremul));
    buf
}

fn measure_profile(assets: &Arc<Assets>, frames: usize) -> Result<(), String> {
    use scene::Options;
    let variants = [
        ("full", Options::default()),
        ("naive-blur", Options { cached_blur: false, ..Options::default() }),
        ("no-shadows", Options { shadows: false, ..Options::default() }),
        ("no-text", Options { text: false, ..Options::default() }),
        ("no-glow", Options { glow: false, ..Options::default() }),
        ("no-rotation", Options { rotation: false, ..Options::default() }),
        ("no-text-cache", Options { text_cache: false, ..Options::default() }),
    ];
    let mut best = vec![f64::MAX; variants.len()];
    for _ in 0..3 {
        for (i, (_, opts)) in variants.iter().enumerate() {
            let mut painter = Painter::with_options(assets.clone(), *opts);
            let mut surface = new_surface();
            let mut buf = vec![0u8; FRAME_BYTES];
            for k in 0..3 {
                render_into(&mut painter, &mut surface, k, &mut buf, AlphaType::Unpremul);
            }
            let cpu = timer::thread_cpu_ns();
            for k in 0..frames {
                if !render_into(&mut painter, &mut surface, k, &mut buf, AlphaType::Unpremul) {
                    return Err("profile readback failed".into());
                }
            }
            let ms = (timer::thread_cpu_ns() - cpu) as f64 / 1e6 / frames as f64;
            best[i] = best[i].min(ms);
        }
    }
    for (i, (label, _)) in variants.iter().enumerate() {
        println!("[profile] {label:14} {:.3} ms/frame (cpu, paint+read, best of 3)", best[i]);
    }
    Ok(())
}

fn print_run(s: &RunStats) {
    let kind = if s.encode_only { "encode-only" } else { "paint+encode" };
    println!(
        "[encode] codec={} kind={kind} threads={} frames={} wall={:.2}s fps={:.1} cpu_paint={:.2}ms cpu_read={:.2}ms size={:.1}MiB file={}",
        s.codec.label(),
        s.threads,
        s.frames,
        s.wall_s,
        s.fps,
        s.paint_ms,
        s.read_ms,
        s.size_bytes as f64 / (1024.0 * 1024.0),
        s.out.display()
    );
}

fn print_scaling(results: &[RunStats]) {
    println!("[scaling] codec threads fps wall_s cpu_paint_ms");
    for s in results.iter().filter(|s| !s.encode_only) {
        println!("[scaling] {} {} {:.1} {:.2} {:.2}", s.codec.label(), s.threads, s.fps, s.wall_s, s.paint_ms);
    }
}

fn ns_mean_ms(v: &[u64]) -> f64 {
    v.iter().sum::<u64>() as f64 / v.len().max(1) as f64 / 1e6
}

fn ns_p50_ms(v: &[u64]) -> f64 {
    let mut sorted = v.to_vec();
    sorted.sort_unstable();
    sorted[sorted.len() / 2] as f64 / 1e6
}

fn ns_p95_ms(v: &[u64]) -> f64 {
    let mut sorted = v.to_vec();
    sorted.sort_unstable();
    let idx = ((sorted.len() - 1) as f64 * 0.95).round() as usize;
    sorted[idx] as f64 / 1e6
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn mean(v: &[Duration]) -> Duration {
    v.iter().sum::<Duration>() / v.len().max(1) as u32
}

fn percentile(v: &[Duration], q: f64) -> Duration {
    let mut sorted = v.to_vec();
    sorted.sort();
    let idx = ((sorted.len() - 1) as f64 * q).round() as usize;
    sorted[idx.min(sorted.len().saturating_sub(1))]
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x1000_0000_01b3);
    }
    hash
}
