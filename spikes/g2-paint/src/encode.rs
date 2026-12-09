use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Instant,
};

use crate::{
    HEIGHT, WIDTH,
    assets::{Assets, readback_info},
    scene::{Painter, new_surface},
    timer,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    X264,
    VideoToolbox,
}

impl Codec {
    pub fn label(self) -> &'static str {
        match self {
            Codec::X264 => "libx264",
            Codec::VideoToolbox => "h264_videotoolbox",
        }
    }

    fn encoder_args(self) -> &'static [&'static str] {
        match self {
            Codec::X264 => &["-c:v", "libx264", "-preset", "veryfast", "-crf", "18"],
            Codec::VideoToolbox => &["-c:v", "h264_videotoolbox", "-b:v", "12M"],
        }
    }
}

pub struct RunStats {
    pub codec: Codec,
    pub threads: usize,
    pub frames: usize,
    pub wall_s: f64,
    pub fps: f64,
    pub paint_ms: f64,
    pub read_ms: f64,
    pub out: PathBuf,
    pub size_bytes: u64,
    pub encode_only: bool,
}

struct Child {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    stderr: thread::JoinHandle<String>,
}

fn spawn_ffmpeg(codec: Codec, out: &Path) -> Result<Child, String> {
    let _ = std::fs::remove_file(out);
    let mut command = Command::new(std::env::var("G2_FFMPEG").unwrap_or_else(|_| "ffmpeg".into()));
    command
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(["-f", "rawvideo", "-pix_fmt", "rgba"])
        .args(["-s", &format!("{WIDTH}x{HEIGHT}"), "-r", "30", "-i", "pipe:0"])
        .args([
            "-an",
            "-vf",
            "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv",
        ])
        .args(codec.encoder_args());
    if codec == Codec::X264
        && let Ok(threads) = std::env::var("G2_X264_THREADS")
    {
        command.args(["-threads", &threads]);
    }
    command
        .args([
            "-pix_fmt",
            "yuv420p",
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-color_range",
            "tv",
            "-movflags",
            "+faststart",
        ])
        .arg(out)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| format!("spawn ffmpeg: {e}"))?;
    let stdin = child.stdin.take().ok_or("ffmpeg stdin")?;
    let mut stderr_pipe = child.stderr.take().ok_or("ffmpeg stderr")?;
    let stderr = thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr_pipe.read_to_string(&mut text);
        text
    });
    Ok(Child { child, stdin, stderr })
}

fn drain_and_write(
    mut stdin: std::process::ChildStdin,
    rx: mpsc::Receiver<(usize, Vec<u8>)>,
    pool: Arc<Mutex<Vec<Vec<u8>>>>,
    frames: usize,
) -> Result<u64, String> {
    let mut pending: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
    let mut next = 0usize;
    let mut written = 0u64;
    let mut write_error: Option<String> = None;
    for (idx, buf) in rx {
        pending.insert(idx, buf);
        while let Some(frame) = pending.remove(&next) {
            if write_error.is_none() {
                if let Err(e) = stdin.write_all(&frame) {
                    write_error = Some(format!("write to ffmpeg: {e}"));
                } else {
                    written += frame.len() as u64;
                }
            }
            next += 1;
            pool.lock().unwrap().push(frame);
        }
    }
    let _ = stdin.flush();
    drop(stdin);
    if let Some(e) = write_error {
        return Err(e);
    }
    if next != frames {
        return Err(format!("received {next} of {frames} frames"));
    }
    Ok(written)
}

pub fn run(
    assets: Option<Arc<Assets>>,
    codec: Codec,
    threads: usize,
    frames: usize,
    out: &Path,
    encode_only: bool,
) -> Result<RunStats, String> {
    let mut child = spawn_ffmpeg(codec, out)?;
    let pool = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
    let (tx, rx) = mpsc::sync_channel::<(usize, Vec<u8>)>(threads.max(1) * 2 + 2);
    let wall_start = Instant::now();

    let writer = {
        let pool = pool.clone();
        let stdin = child.stdin;
        thread::spawn(move || drain_and_write(stdin, rx, pool, frames))
    };

    let paint_ns = Arc::new(AtomicU64::new(0));
    let read_ns = Arc::new(AtomicU64::new(0));
    let next = Arc::new(AtomicUsize::new(0));

    let mut workers = Vec::new();
    if encode_only {
        let assets = assets.ok_or("encode-only needs assets to render the source frame")?;
        let mut painter = Painter::new(assets);
        let mut surface = new_surface();
        let info = readback_info(skia_safe::AlphaType::Unpremul);
        let mut seed = vec![0u8; (WIDTH * HEIGHT * 4) as usize];
        {
            let canvas = surface.canvas();
            painter.render(canvas, 0);
        }
        surface
            .read_pixels(&info, &mut seed, (WIDTH * 4) as usize, (0, 0))
            .then_some(())
            .ok_or("readback seed frame")?;
        for _ in 0..frames {
            let buf = pool.lock().unwrap().pop().unwrap_or_else(|| vec![0u8; seed.len()]);
            let mut buf = buf;
            buf.clear();
            buf.extend_from_slice(&seed);
            tx.send((next.fetch_add(1, Ordering::SeqCst), buf)).map_err(|_| "writer closed".to_string())?;
        }
    } else {
        let assets = assets.ok_or("painting needs assets")?;
        for _ in 0..threads {
            let assets = assets.clone();
            let tx = tx.clone();
            let pool = pool.clone();
            let paint_ns = paint_ns.clone();
            let read_ns = read_ns.clone();
            let next = next.clone();
            workers.push(thread::spawn(move || {
                let mut painter = Painter::new(assets);
                let mut surface = new_surface();
                let info = readback_info(skia_safe::AlphaType::Unpremul);
                for _ in 0..2 {
                    let canvas = surface.canvas();
                    painter.render(canvas, 0);
                }
                loop {
                    let idx = next.fetch_add(1, Ordering::SeqCst);
                    if idx >= frames {
                        break;
                    }
                    let mut buf =
                        pool.lock().unwrap().pop().unwrap_or_else(|| vec![0u8; (WIDTH * HEIGHT * 4) as usize]);
                    let cpu = timer::thread_cpu_ns();
                    {
                        let canvas = surface.canvas();
                        painter.render(canvas, idx);
                    }
                    paint_ns.fetch_add(timer::thread_cpu_ns() - cpu, Ordering::Relaxed);
                    let cpu = timer::thread_cpu_ns();
                    let ok = surface.read_pixels(&info, &mut buf, (WIDTH * 4) as usize, (0, 0));
                    read_ns.fetch_add(timer::thread_cpu_ns() - cpu, Ordering::Relaxed);
                    assert!(ok, "RGBA readback failed");
                    if tx.send((idx, buf)).is_err() {
                        break;
                    }
                }
            }));
        }
    }
    drop(tx);

    for worker in workers {
        if worker.join().is_err() {
            return Err("painter thread panicked".into());
        }
    }

    let written = writer.join().map_err(|_| "writer thread panicked")?;
    let status = child.child.wait().map_err(|e| e.to_string())?;
    let stderr = child.stderr.join().map_err(|_| "stderr thread panicked")?;
    let written = written?;
    let wall_s = wall_start.elapsed().as_secs_f64();
    if !status.success() {
        return Err(format!("ffmpeg exited with {status}: {stderr}"));
    }
    let expected = frames as u64 * (WIDTH * HEIGHT * 4) as u64;
    if written != expected {
        return Err(format!("wrote {written} bytes, expected {expected}: {stderr}"));
    }
    let size_bytes = std::fs::metadata(out).map(|m| m.len()).unwrap_or(0);
    let pint = if encode_only { 1 } else { threads };
    Ok(RunStats {
        codec,
        threads: pint,
        frames,
        wall_s,
        fps: frames as f64 / wall_s,
        paint_ms: paint_ns.load(Ordering::Relaxed) as f64 / 1e6 / frames as f64,
        read_ms: read_ns.load(Ordering::Relaxed) as f64 / 1e6 / frames as f64,
        out: out.to_path_buf(),
        size_bytes,
        encode_only,
    })
}
