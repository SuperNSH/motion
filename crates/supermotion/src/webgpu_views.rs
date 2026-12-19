use std::{
    collections::HashMap,
    sync::{
        Arc, LazyLock, Mutex, PoisonError, Weak,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
};

use nsh_render::{SharedGpuContext, TextureSource};
use nsh_scene::{
    DisplayItem, DisplayList, WEBGPU_VIEW_PREFIX,
    display::{ImageItem, PixelBytes, Pixels, Size},
};
use nsh_webgpu::interop;

use crate::Error;

pub(crate) const DEVICE_EVENT: &str = "supermotion:webgpu-device";
pub(crate) const RESOLVED: &str = "supermotion-webgpu:";
const NO_FRAME: &str = "supermotion-webgpu:none";

const STAGING_BUFFERS: usize = 4;

type ByPixels<T> = Mutex<HashMap<usize, (Weak<Pixels>, T)>>;

static PRESENTED: LazyLock<ByPixels<wgpu::Texture>> = LazyLock::new(Mutex::default);
static STAGING: Mutex<Vec<(wgpu::Device, wgpu::Buffer)>> = Mutex::new(Vec::new());

pub(crate) fn uses_webgpu(code: &str) -> bool {
    code.contains(DEVICE_EVENT)
}

pub(crate) fn shared_device() -> Option<u32> {
    let shared = SharedGpuContext::get().ok()?;
    // why: on Vulkan, Skia and wgpu must lock the VkQueue around submits, and the JS side of nsh-webgpu never takes that lock.
    if shared.backend() != wgpu::Backend::Metal {
        return None;
    }
    Some(interop::register_external_device(
        shared.device().clone(),
        shared.queue().clone(),
        Some(shared.adapter().clone()),
    ))
}

pub(crate) struct WebGpuTextures;

impl TextureSource for WebGpuTextures {
    fn texture(&self, pixels: &Arc<Pixels>, shared: &SharedGpuContext) -> Option<Result<wgpu::Texture, String>> {
        let texture = PRESENTED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(Arc::as_ptr(pixels) as usize))
            .filter(|(held, _)| held.upgrade().is_some_and(|held| Arc::ptr_eq(&held, pixels)))
            .map(|(_, texture)| texture.clone())?;
        let borrowable =
            texture.format() == wgpu::TextureFormat::Rgba8Unorm && shared.backend() == wgpu::Backend::Metal;
        borrowable.then_some(Ok(texture))
    }
}

#[derive(Default)]
pub(crate) struct WebGpuCanvases {
    shown: HashMap<u32, Shown>,
    next: u64,
    readbacks: Arc<AtomicUsize>,
}

struct Shown {
    texture: wgpu::Texture,
    key: Arc<str>,
    pixels: Arc<Pixels>,
}

impl WebGpuCanvases {
    pub(crate) fn resolve(&mut self, list: &mut DisplayList) -> Result<(), Error> {
        let mut failure = None;
        list.visit_mut(&mut |item| {
            if let DisplayItem::Image(image) = item
                && failure.is_none()
                && let Some(rest) = image.key.strip_prefix(WEBGPU_VIEW_PREFIX)
            {
                match rest.parse::<u32>() {
                    Ok(context) => self.show(image, context),
                    Err(_) => {
                        failure = Some(Error::invalid(format!("a WebGPU canvas picture names no context: {rest:?}")))
                    }
                }
            }
        });
        failure.map_or(Ok(()), Err)
    }

    fn show(&mut self, image: &mut ImageItem, context: u32) {
        let (key, pixels) = match interop::presented_texture(context) {
            Some((id, texture)) => {
                let shown = match self.shown.get(&context) {
                    Some(shown) if shown.texture == texture => shown,
                    _ => {
                        let shown = self.present(id, texture);
                        self.shown.insert(context, shown);
                        &self.shown[&context]
                    }
                };
                (shown.key.clone(), shown.pixels.clone())
            }
            None => (
                Arc::from(NO_FRAME),
                Arc::new(Pixels { width: 1, height: 1, rgba: Arc::new(vec![0; 4]).into(), premultiplied: true }),
            ),
        };
        image.natural_size = Some(Size::new(pixels.width as f32, pixels.height as f32));
        image.key = key;
        image.pixels = Some(pixels);
    }

    fn present(&mut self, id: u32, texture: wgpu::Texture) -> Shown {
        let (width, height) = (texture.width(), texture.height());
        let device = interop::texture_handle(id).ok().and_then(|(device, _)| interop::device_info(device).ok());
        let (source, readbacks) = (texture.clone(), self.readbacks.clone());
        let rgba = PixelBytes::lazy(move || {
            readbacks.fetch_add(1, Ordering::Relaxed);
            let device = device.ok_or("the WebGPU canvas's device is gone")?;
            read_back(&device.device, |commands| device.queue.submit([commands]), &source)
        });
        let pixels = Arc::new(Pixels { width, height, rgba, premultiplied: true });
        let mut presented = PRESENTED.lock().unwrap_or_else(PoisonError::into_inner);
        // why: a freed picture's address can be reused, so dead entries go before the key is taken again.
        presented.retain(|_, (held, _)| held.strong_count() > 0);
        presented.insert(Arc::as_ptr(&pixels) as usize, (Arc::downgrade(&pixels), texture.clone()));
        self.next += 1;
        let key = Arc::from(format!("{RESOLVED}{}@{width}x{height}", self.next));
        Shown { texture, key, pixels }
    }
}

fn read_back(
    device: &wgpu::Device,
    submit: impl FnOnce(wgpu::CommandBuffer) -> wgpu::SubmissionIndex,
    texture: &wgpu::Texture,
) -> Result<Vec<u8>, String> {
    let format = texture.format();
    let swap = match format {
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => false,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => true,
        other => {
            return Err(format!(
                "a WebGPU canvas in {other:?} cannot be drawn: configure it as rgba8unorm or bgra8unorm"
            ));
        }
    };
    let (width, height) = (texture.width(), texture.height());
    let row = width as usize * 4;
    let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let size = u64::from(stride) * u64::from(height);
    let buffer = staging_buffer(device, size);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: Some(height),
            },
        },
        texture.size(),
    );
    let submission = submit(encoder.finish());
    let (sender, receiver) = mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device
        .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: None })
        .map_err(|error| format!("waiting for the WebGPU canvas: {error}"))?;
    receiver
        .recv()
        .map_err(|_| "the WebGPU canvas was never mapped".to_owned())?
        .map_err(|error| format!("mapping the WebGPU canvas: {error}"))?;
    let mapped = buffer.slice(..).get_mapped_range().map_err(|error| format!("reading the WebGPU canvas: {error}"))?;
    let mut rgba = if stride as usize == row {
        mapped.to_vec()
    } else {
        let mut rgba = Vec::with_capacity(row * height as usize);
        for line in mapped.chunks_exact(stride as usize) {
            rgba.extend_from_slice(&line[..row]);
        }
        rgba
    };
    drop(mapped);
    buffer.unmap();
    let mut staging = STAGING.lock().unwrap_or_else(PoisonError::into_inner);
    if staging.len() >= STAGING_BUFFERS {
        staging.remove(0);
    }
    staging.push((device.clone(), buffer));
    drop(staging);
    if swap {
        rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|pixel| pixel.swap(0, 2));
    }
    Ok(rgba)
}

fn staging_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    let mut staging = STAGING.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(index) = staging.iter().position(|(held, buffer)| held == device && buffer.size() == size) {
        return staging.swap_remove(index).1;
    }
    drop(staging);
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("supermotion webgpu readback"),
        size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, atomic::Ordering};

    use nsh_render::{Painter, SharedGpuContext};
    use nsh_scene::{
        DisplayItem, DisplayList, WEBGPU_VIEW_PREFIX,
        display::{AxisPosition, ImageFit, ImageItem, Radii, Rect, Rgba, Size},
    };
    use nsh_webgpu::{interop, surface::offscreen};

    use super::{WebGpuCanvases, WebGpuTextures};

    const CONTEXT: u32 = 0x7e57_0001;

    fn present(shared: &SharedGpuContext, color: wgpu::Color) {
        let device = interop::register_external_device(shared.device().clone(), shared.queue().clone(), None);
        offscreen::configure(CONTEXT, serde_json::json!({ "device": device, "format": "rgba8unorm" }), 32, 16)
            .expect("the canvas is configured");
        let id = offscreen::current_texture(CONTEXT).expect("a frame");
        let (_, texture) = interop::texture_handle(id).expect("its texture");
        let view = texture.create_view(&Default::default());
        let mut encoder = shared.device().create_command_encoder(&Default::default());
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(color), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        shared.queue().submit([encoder.finish()]);
        offscreen::present(CONTEXT).expect("the frame is presented");
    }

    fn canvas_list() -> DisplayList {
        let mut list = DisplayList::new(Size::new(32.0, 16.0), 1.0, Rgba::BLACK);
        list.push(DisplayItem::Image(Box::new(ImageItem {
            rect: Rect::new(0.0, 0.0, 32.0, 16.0),
            radii: Radii::default(),
            key: Arc::from(format!("{WEBGPU_VIEW_PREFIX}{CONTEXT}")),
            data: None,
            fit: ImageFit::Stretch,
            natural_size: None,
            position_x: AxisPosition::CENTER,
            position_y: AxisPosition::CENTER,
            opacity: 1.0,
            tint: None,
            blur: 0.0,
            pixels: None,
        })));
        list
    }

    #[test]
    fn a_gpu_painter_borrows_the_presented_texture_and_a_cpu_painter_reads_it_back() {
        let mut gpu = match Painter::with_gpu() {
            Ok(painter) => painter,
            Err(error) => {
                if cfg!(target_os = "macos") {
                    panic!("a Mac has a Metal device: {error}");
                }
                return;
            }
        };
        gpu.set_texture_source(Arc::new(WebGpuTextures));
        let shared = SharedGpuContext::get().expect("a shared device");
        present(shared, wgpu::Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 });
        let mut canvases = WebGpuCanvases::default();
        let mut list = canvas_list();
        canvases.resolve(&mut list).expect("the canvas resolves");
        let mut again = canvas_list();
        canvases.resolve(&mut again).expect("the canvas resolves again");
        assert_eq!(list.hash(), again.hash(), "an unchanged canvas keeps its key");
        let (mut on_gpu, mut on_cpu) = (vec![0u8; 32 * 16 * 4], vec![0u8; 32 * 16 * 4]);
        let expected_gpu_readbacks = usize::from(shared.backend() != wgpu::Backend::Metal);
        gpu.paint(&list, &mut on_gpu).expect("a GPU paint");
        assert_eq!(
            canvases.readbacks.load(Ordering::Relaxed),
            expected_gpu_readbacks,
            "only a Metal GPU painter borrows the texture without a readback"
        );
        Painter::new().paint(&list, &mut on_cpu).expect("a CPU paint");
        assert_eq!(canvases.readbacks.load(Ordering::Relaxed), 1, "the CPU painter reads the frame back once");
        assert_eq!(on_gpu, on_cpu);
        assert_eq!(&on_cpu[..4], &[255, 0, 0, 255]);
        present(shared, wgpu::Color { r: 0.0, g: 0.0, b: 1.0, a: 1.0 });
        let mut next = canvas_list();
        canvases.resolve(&mut next).expect("the next frame resolves");
        assert_ne!(list.hash(), next.hash(), "a new frame has a new key");
        offscreen::unconfigure(CONTEXT);
    }
    #[test]
    fn a_readback_keeps_aligned_rows_whole_and_reuses_its_staging_buffer() {
        let Ok(shared) = SharedGpuContext::get() else {
            return;
        };
        let texture = shared.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("a 64-pixel-wide canvas"),
            size: wgpu::Extent3d { width: 64, height: 3, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let mut encoder = shared.device().create_command_encoder(&Default::default());
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.0, g: 1.0, b: 0.0, a: 1.0 }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        {
            let _queue = shared.lock_queue();
            shared.queue().submit([encoder.finish()]);
        }
        let held = |device: &wgpu::Device| {
            let staging = super::STAGING.lock().expect("the staging buffers");
            staging.iter().filter(|(held, buffer)| held == device && buffer.size() == 64 * 4 * 3).count()
        };
        // why: three's tests submit to the same VkQueue from other threads; the lock is let go before the poll.
        let submit = |commands| {
            let _queue = shared.lock_queue();
            shared.queue().submit([commands])
        };
        let first = super::read_back(shared.device(), submit, &texture).expect("a readback");
        assert_eq!(held(shared.device()), 1, "the staging buffer is kept");
        let second = super::read_back(shared.device(), submit, &texture).expect("a second readback");
        assert_eq!(held(shared.device()), 1, "the second readback takes the kept buffer");
        assert_eq!(first.len(), 64 * 3 * 4);
        assert!(first.as_chunks::<4>().0.iter().all(|pixel| *pixel == [0, 255, 0, 255]));
        assert_eq!(first, second);
    }
}
