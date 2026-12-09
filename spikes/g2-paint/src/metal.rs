//! Optional Ganesh Metal offscreen comparison. Requires `--features metal`.
use std::{sync::Arc, time::Instant};

use metal::foreign_types::ForeignType;
use skia_safe::{
    AlphaType, ColorType, ImageInfo,
    gpu::{self, Budgeted, SurfaceOrigin},
};

use crate::{
    FRAME_BYTES, HEIGHT, WIDTH,
    assets::{Assets, readback_info},
    scene::Painter,
};

pub fn measure(assets: &Arc<Assets>, frames: usize) -> Result<(), String> {
    let device = metal::Device::system_default().ok_or("no Metal device")?;
    let queue = device.new_command_queue();
    // SAFETY: both handles stay alive until the backend context is dropped.
    let backend = unsafe { gpu::mtl::BackendContext::new(device.as_ptr() as _, queue.as_ptr() as _) };
    let mut ctx = gpu::direct_contexts::make_metal(&backend, None).ok_or("make_metal failed")?;
    let info = ImageInfo::new((WIDTH, HEIGHT), ColorType::BGRA8888, AlphaType::Premul, None);
    let mut surface =
        gpu::surfaces::render_target(&mut ctx, Budgeted::Yes, &info, None, SurfaceOrigin::TopLeft, None, None, None)
            .ok_or("Metal render target failed")?;
    let mut painter = Painter::new(assets.clone());
    let mut buf = vec![0u8; FRAME_BYTES];
    let read_info = readback_info(AlphaType::Unpremul);

    for k in 0..3 {
        {
            let canvas = surface.canvas();
            painter.render(canvas, k);
        }
        ctx.flush_submit_and_sync_cpu().map_err(|e| format!("flush: {e:?}"))?;
        surface.read_pixels(&read_info, &mut buf, (WIDTH * 4) as usize, (0, 0));
    }

    let mut paint = Vec::with_capacity(frames);
    let mut flush = Vec::with_capacity(frames);
    let mut read = Vec::with_capacity(frames);
    for k in 0..frames {
        let started = Instant::now();
        {
            let canvas = surface.canvas();
            painter.render(canvas, k);
        }
        paint.push(started.elapsed());
        let started = Instant::now();
        ctx.flush_submit_and_sync_cpu().map_err(|e| format!("flush: {e:?}"))?;
        flush.push(started.elapsed());
        let started = Instant::now();
        if !surface.read_pixels(&read_info, &mut buf, (WIDTH * 4) as usize, (0, 0)) {
            return Err("Metal readback failed".into());
        }
        read.push(started.elapsed());
    }
    println!(
        "[metal] frames={frames} paint={:.2} ms flush={:.2} ms readback={:.2} ms total={:.2} ms",
        mean_ms(&paint),
        mean_ms(&flush),
        mean_ms(&read),
        mean_ms(&paint) + mean_ms(&flush) + mean_ms(&read)
    );
    let png = {
        let image = surface.image_snapshot();
        image.encode(Some(&mut ctx), skia_safe::EncodedImageFormat::PNG, 92).ok_or("png encode")?
    };
    std::fs::write(crate::out_dir().join("metal-frame-0000.png"), png.as_bytes()).map_err(|e| e.to_string())?;
    Ok(())
}

fn mean_ms(v: &[std::time::Duration]) -> f64 {
    v.iter().sum::<std::time::Duration>().as_secs_f64() * 1000.0 / v.len().max(1) as f64
}
