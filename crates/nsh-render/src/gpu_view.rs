//! GPU views: the renderers an app writes with wgpu (`nsh_gpu`), drawn into their boxes on a device this module
//! opens. The engine thread owns them and draws the views that are due. A frame is read back only when a display
//! list shows it, so a frame that is drawn and never shown costs no read-back.

use std::{
    collections::BTreeMap,
    panic::AssertUnwindSafe,
    sync::{Arc, Mutex, OnceLock, PoisonError, mpsc},
    time::Duration,
};

use nsh_core::geometry::{Points, Size};
use nsh_gpu::{GpuContext, GpuEvent, GpuFrame, GpuFrameParts, GpuRenderer, wgpu};
use nsh_scene::{GpuChange, display::Pixels};

use crate::{RenderError, gpu::MAX_SIDE};

/// The message a GPU view's frame fails with when this machine has no GPU adapter.
const NO_GPU_VIEW_ADAPTER: &str = "this composition draws a GPU view, and no GPU adapter was found";

/// A view's frame as a display list shows it: its key and its pixels.
type ShownFrame = (Arc<str>, Arc<Pixels>);

/// The format a view's frames are drawn in: premultiplied RGBA8, as the painter reads them.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The GPU views of a render: each one's renderer, and the frame it shows. Owned by one thread, as the device is.
#[derive(Default)]
pub struct GpuViews {
    /// The device the views draw with: shared with every `GpuViews` made from the same [`ViewsDevice`].
    device: Arc<ViewsDevice>,
    views: BTreeMap<u32, RenderView>,
}

/// The device the views draw with, and the first error its device reported outside a call that checked it.
struct Device {
    device: wgpu::Device,
    queue: wgpu::Queue,
    uncaptured: Arc<Mutex<Option<String>>>,
}

/// The device GPU views draw with, opened by the first draw that needs it and kept open. An engine that starts again
/// makes new renderers on it, not a new device. Its `Err` says why no device opened.
#[derive(Default)]
pub struct ViewsDevice(OnceLock<Result<Device, String>>);

impl ViewsDevice {
    /// A device that opens with the first draw.
    pub fn lazy() -> Arc<Self> {
        Arc::new(Self::default())
    }
}

/// A view's renderer and its frame.
struct RenderView {
    renderer: Box<dyn GpuRenderer>,
    prepared: bool,
    /// The composition time (seconds) the renderer was set at: its frames count their time from here.
    made_at: f64,
    /// The view's size in pixels, and the pixels per point it was last drawn at.
    pixels: (u32, u32),
    scale: f32,
    /// A prop, the size or the scale changed since the last draw.
    dirty: bool,
    /// Drawn, and not read back yet.
    drawn: Option<wgpu::Texture>,
    /// The last frame read back: its key, which names its pixels, and the pixels.
    frame: Option<(Arc<str>, Arc<Pixels>)>,
}

impl RenderView {
    fn new(renderer: Box<dyn GpuRenderer>, made_at: f64) -> Self {
        Self { renderer, prepared: false, made_at, pixels: (0, 0), scale: 1.0, dirty: true, drawn: None, frame: None }
    }
}

impl GpuViews {
    /// No views yet, and a device of their own.
    pub fn new() -> Self {
        Self::with_device(ViewsDevice::lazy())
    }

    /// No views yet, drawing on `device`.
    pub fn with_device(device: Arc<ViewsDevice>) -> Self {
        Self { device, views: BTreeMap::new() }
    }

    /// Applies a scene change. `now` is the composition time in seconds: a new renderer's frame times count from it.
    pub fn apply(&mut self, change: GpuChange, now: f64) {
        match change {
            GpuChange::Set { id, source } => match source.as_ref().and_then(nsh_gpu::make_renderer) {
                Some(renderer) => {
                    self.views.insert(id, RenderView::new(renderer, now));
                }
                None => {
                    self.views.remove(&id);
                }
            },
            GpuChange::Props { id, props } => {
                if let Some(view) = self.views.get_mut(&id) {
                    for (name, value) in &props {
                        view.renderer.set_prop(name, value.as_ref());
                    }
                    view.dirty = true;
                }
            }
            GpuChange::Number { id, name, value } => {
                if let Some(view) = self.views.get_mut(&id) {
                    view.renderer.set_animated_number(&name, value);
                    view.dirty = true;
                }
            }
            GpuChange::Color { id, name, color } => {
                if let Some(view) = self.views.get_mut(&id) {
                    view.renderer.set_animated_color(&name, color);
                    view.dirty = true;
                }
            }
            GpuChange::Remove { id } => {
                self.views.remove(&id);
            }
        }
    }

    /// Draws view `id` when it is due: its renderer animates, or its props, size or scale changed since its last
    /// draw. `size` is its box in points, `scale` the pixels per point, `now` the composition time in seconds.
    /// Returns the events the renderer emitted. A view with no pixels holds no frame.
    pub fn draw(&mut self, id: u32, size: Size<Points>, scale: f32, now: f64) -> Result<Vec<GpuEvent>, RenderError> {
        let Some(view) = self.views.get_mut(&id) else {
            return Ok(Vec::new());
        };
        let (pixels, scale) = frame_pixels(size, scale);
        if pixels != view.pixels || scale != view.scale {
            view.pixels = pixels;
            view.scale = scale;
            view.dirty = true;
        }
        if !has_area(pixels) {
            view.drawn = None;
            view.frame = None;
            return Ok(Vec::new());
        }
        if !view.dirty && !view.renderer.animating() {
            return Ok(Vec::new());
        }
        let device = match self.device.0.get_or_init(open_views_device) {
            Ok(device) => device,
            Err(message) => return Err(RenderError::GpuView { id, message: message.clone() }),
        };
        let (width, height) = view.pixels;
        let scale = view.scale;
        let time = Duration::from_secs_f64((now - view.made_at).max(0.0));
        let drawn = catch_renderer(|| -> Result<(wgpu::Texture, Vec<GpuEvent>), RenderError> {
            if !view.prepared {
                validated(device, id, || view.renderer.prepare(&GpuContext::new(&device.device, &device.queue)))?;
                view.prepared = true;
            }
            validated(device, id, || {
                let texture = device.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("nsh GPU view frame"),
                    size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::COPY_SRC
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                });
                let target = texture.create_view(&Default::default());
                let mut encoder = device
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("nsh GPU view") });
                let mut events = Vec::new();
                {
                    let mut frame = GpuFrame::new(GpuFrameParts::new(
                        &device.device,
                        &device.queue,
                        &target,
                        FORMAT,
                        (width, height),
                        scale,
                        time,
                        &mut encoder,
                        &mut events,
                    ));
                    view.renderer.render(&mut frame);
                }
                device.queue.submit([encoder.finish()]);
                (texture, events)
            })
        });
        let (texture, events) = match drawn {
            Ok(result) => result?,
            Err(message) => {
                // A renderer that panicked is not called again: its state is not known to be sound.
                self.views.remove(&id);
                return Err(RenderError::GpuView { id, message: format!("its renderer panicked: {message}") });
            }
        };
        view.drawn = Some(texture);
        view.dirty = false;
        Ok(events)
    }

    /// View `id`'s frame: read back from its last draw when that is not read yet, else the frame it showed last.
    /// `None` while it has none. The key names the pixels: equal keys are equal frames.
    pub fn frame(&mut self, id: u32) -> Result<Option<ShownFrame>, RenderError> {
        let Some(view) = self.views.get_mut(&id) else {
            return Ok(None);
        };
        if let Some(texture) = view.drawn.take() {
            let device = match self.device.0.get() {
                Some(Ok(device)) => device,
                _ => return Err(RenderError::GpuView { id, message: "the frame was drawn with no device".to_owned() }),
            };
            let (width, height) = view.pixels;
            let rgba = validated(device, id, || read_back(device, &texture, width, height))?
                .map_err(|message| RenderError::GpuView { id, message })?;
            let mut hasher = blake3::Hasher::new();
            hasher.update(&width.to_le_bytes());
            hasher.update(&height.to_le_bytes());
            hasher.update(&rgba);
            let key: Arc<str> = format!("gpu:{}", hasher.finalize().to_hex()).into();
            let pixels = Pixels { width, height, rgba: Arc::new(rgba).into(), premultiplied: true };
            view.frame = Some((key, Arc::new(pixels)));
        }
        Ok(view.frame.clone())
    }
}

/// Runs the app's renderer code: a panic in it comes back as its message instead of unwinding through the render.
fn catch_renderer<T>(work: impl FnOnce() -> T) -> Result<T, String> {
    std::panic::catch_unwind(AssertUnwindSafe(work)).map_err(|payload| {
        payload
            .downcast_ref::<&str>()
            .map(|text| (*text).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "no message".to_owned())
    })
}

/// Opens the views' device: a high-performance adapter with all of its stable features and limits.
fn open_views_device() -> Result<Device, String> {
    let (device, queue) = open_device_v29(|adapter| wgpu::DeviceDescriptor {
        label: Some("nsh GPU views"),
        // Experimental features need an opt-in that wgpu refuses a device without.
        required_features: adapter.features() - wgpu::Features::all_experimental_mask(),
        required_limits: adapter.limits(),
        // The default reserves memory in 64 MB blocks; a view's buffers and textures rarely fill one.
        memory_hints: wgpu::MemoryHints::MemoryUsage,
        ..Default::default()
    })?;
    let uncaptured = Arc::new(Mutex::new(None));
    let sink = Arc::clone(&uncaptured);
    device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
        sink.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_with(|| error.to_string());
    }));
    Ok(Device { device, queue, uncaptured })
}

/// Opens a views device on nsh-gpu's wgpu, trying the platform's backends in the shader device's order; a software
/// adapter only from the last entry.
fn open_device_v29(
    request: impl Fn(&wgpu::Adapter) -> wgpu::DeviceDescriptor<'static>,
) -> Result<(wgpu::Device, wgpu::Queue), String> {
    let order = if cfg!(target_os = "linux") {
        vec![wgpu::Backends::GL, wgpu::Backends::PRIMARY]
    } else if cfg!(windows) {
        vec![wgpu::Backends::DX12, wgpu::Backends::PRIMARY | wgpu::Backends::GL]
    } else {
        vec![wgpu::Backends::PRIMARY | wgpu::Backends::GL]
    };
    let mut last = NO_GPU_VIEW_ADAPTER.to_owned();
    for (i, &backends) in order.iter().enumerate() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            flags: wgpu::InstanceFlags::empty().with_env(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        })) {
            Ok(adapter) => adapter,
            Err(e) => {
                last = format!("{NO_GPU_VIEW_ADAPTER} ({e})");
                continue;
            }
        };
        if i + 1 != order.len() && adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            continue;
        }
        match pollster::block_on(adapter.request_device(&request(&adapter))) {
            Ok(opened) => return Ok(opened),
            Err(e) => last = format!("{NO_GPU_VIEW_ADAPTER} ({e})"),
        }
    }
    Err(last)
}

/// Runs `work` with wgpu's validation errors caught, and then checks the device's uncaptured ones: the first error
/// fails view `id`'s frame with its text.
fn validated<T>(device: &Device, id: u32, work: impl FnOnce() -> T) -> Result<T, RenderError> {
    let scope = device.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let value = work();
    if let Some(error) = pollster::block_on(scope.pop()) {
        return Err(RenderError::GpuView { id, message: error.to_string() });
    }
    match device.uncaptured.lock().unwrap_or_else(PoisonError::into_inner).take() {
        Some(message) => Err(RenderError::GpuView { id, message }),
        None => Ok(value),
    }
}

/// The rows of `texture` (`width` × `height` RGBA8, premultiplied) as they are read back, row by row.
fn read_back(device: &Device, texture: &wgpu::Texture, width: u32, height: u32) -> Result<Vec<u8>, String> {
    let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("nsh GPU view readback"),
        size: u64::from(stride) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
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
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    let submission = device.queue.submit([encoder.finish()]);
    let (sender, receiver) = mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device
        .device
        .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: None })
        .map_err(|e| format!("waiting for the GPU view's frame: {e}"))?;
    receiver
        .recv()
        .map_err(|_| "the GPU view's frame was never mapped".to_owned())?
        .map_err(|e| format!("mapping the GPU view's frame: {e}"))?;
    let row = (width * 4) as usize;
    let mut rgba = Vec::with_capacity(row * height as usize);
    {
        let data = buffer.slice(..).get_mapped_range();
        for y in 0..height as usize {
            let start = y * stride as usize;
            rgba.extend_from_slice(&data[start..start + row]);
        }
    }
    Ok(rgba)
}

/// The frame's size in pixels for a view of `size` points at `scale`, and the scale it renders at: at most
/// `MAX_SIDE` pixels a side.
fn frame_pixels(size: Size<Points>, scale: f32) -> ((u32, u32), f32) {
    let (w, h) = (size.width.0, size.height.0);
    if w <= 0.0 || h <= 0.0 {
        return ((0, 0), scale);
    }
    let mut scale = scale.max(0.0);
    let side = w.max(h) * scale;
    if side > MAX_SIDE as f32 {
        scale *= MAX_SIDE as f32 / side;
    }
    (((w * scale).round() as u32, (h * scale).round() as u32), scale)
}

fn has_area((width, height): (u32, u32)) -> bool {
    width != 0 && height != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::geometry::{px, size};

    #[test]
    fn a_frame_is_the_box_in_pixels_and_lowers_its_scale_past_the_longest_side() {
        assert_eq!(frame_pixels(size(px(64.0), px(32.0)), 2.0), ((128, 64), 2.0));
        let ((w, h), scale) = frame_pixels(size(px(8192.0), px(100.0)), 1.0);
        assert_eq!(w, MAX_SIDE);
        assert!(h < 100 && scale < 1.0, "{w}x{h} at {scale}");
    }

    #[test]
    fn a_box_under_half_a_pixel_has_no_area() {
        assert!(!has_area(frame_pixels(size(px(0.0), px(10.0)), 1.0).0));
        assert!(!has_area(frame_pixels(size(px(0.2), px(10.0)), 1.0).0));
    }
}
