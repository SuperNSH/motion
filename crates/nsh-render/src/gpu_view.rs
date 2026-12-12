//! GPU views: the renderers an app writes with wgpu (`nsh_gpu`), drawn into their boxes on the shared device. The engine
//! thread owns them and draws the views that are due. The GPU painter borrows a frame's texture; it is read back to CPU
//! pixels only when a CPU painter loads them.

use std::{
    collections::{BTreeMap, HashMap},
    panic::AssertUnwindSafe,
    sync::{
        Arc, LazyLock, Mutex, PoisonError, Weak,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};

use nsh_core::geometry::{Points, Size};
use nsh_gpu::{GpuContext, GpuEvent, GpuFrame, GpuFrameParts, GpuRenderer};
use nsh_scene::{
    GpuChange,
    display::{PixelBytes, Pixels},
};

use crate::{
    RenderError, SharedGpuContext, TextureSource,
    gpu::{MAX_SIDE, NO_ADAPTER},
};

/// The key prefix of a GPU view's frame in a display list.
pub const GPU_VIEW_FRAME: &str = "gpu-view:";

/// The message a GPU view's frame fails with when this machine has no GPU adapter.
const NO_GPU_VIEW_ADAPTER: &str = "this composition draws a GPU view, and no GPU adapter was found";

/// A view's frame as a display list shows it: its key and its pixels.
type ShownFrame = (Arc<str>, Arc<Pixels>);

/// The format a view's frames are drawn in: premultiplied RGBA8, as the painter reads them.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

const STAGING_BUFFERS: usize = 4;

type ByPixels = Mutex<HashMap<usize, (Weak<Pixels>, wgpu::Texture)>>;

static DRAWN: LazyLock<ByPixels> = LazyLock::new(Mutex::default);
static STAGING: Mutex<Vec<wgpu::Buffer>> = Mutex::new(Vec::new());

/// The GPU views of a render: each one's renderer, and the frame it shows. Owned by the engine thread.
#[derive(Default)]
pub struct GpuViews {
    views: BTreeMap<u32, RenderView>,
    readbacks: Arc<AtomicUsize>,
    /// The number the next frame's key takes: counted per render, so a render's display lists hash the same each run.
    next_frame: u64,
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
    frame: Option<ShownFrame>,
}

impl RenderView {
    fn new(renderer: Box<dyn GpuRenderer>, made_at: f64) -> Self {
        Self { renderer, prepared: false, made_at, pixels: (0, 0), scale: 1.0, dirty: true, frame: None }
    }
}

/// Lends the GPU painter the texture a view drew, so its frame is never read back for it.
pub struct GpuViewTextures;

impl TextureSource for GpuViewTextures {
    fn texture(&self, pixels: &Arc<Pixels>, _shared: &SharedGpuContext) -> Option<Result<wgpu::Texture, String>> {
        DRAWN
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(Arc::as_ptr(pixels) as usize))
            .filter(|(held, _)| held.upgrade().is_some_and(|held| Arc::ptr_eq(&held, pixels)))
            .map(|(_, texture)| Ok(texture.clone()))
    }
}

impl GpuViews {
    pub fn new() -> Self {
        Self::default()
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
            view.frame = None;
            return Ok(Vec::new());
        }
        if !view.dirty && !view.renderer.animating() {
            return Ok(Vec::new());
        }
        let shared = SharedGpuContext::get().map_err(|message| RenderError::GpuView {
            id,
            message: message.replacen(NO_ADAPTER, NO_GPU_VIEW_ADAPTER, 1),
        })?;
        let (device, queue) = (shared.device(), shared.queue());
        let (width, height) = view.pixels;
        let scale = view.scale;
        let time = Duration::from_secs_f64((now - view.made_at).max(0.0));
        let drawn = catch_renderer(|| -> Result<(wgpu::Texture, Vec<GpuEvent>), RenderError> {
            // why: a renderer may submit from prepare or render, and on Vulkan Skia submits to the same VkQueue.
            let _queue = shared.lock_queue();
            if !view.prepared {
                validated(device, id, || view.renderer.prepare(&GpuContext::new(device, queue)))?;
                view.prepared = true;
            }
            validated(device, id, || {
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("nsh GPU view frame"),
                    size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::COPY_SRC
                        | wgpu::TextureUsages::COPY_DST
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                });
                let target = texture.create_view(&Default::default());
                let mut encoder =
                    device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("nsh GPU view") });
                let mut events = Vec::new();
                // why: a renderer that draws nothing must show transparent pixels, never what the memory held.
                target_pass(&mut encoder, &target, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
                let done = {
                    let mut frame = GpuFrame::new(GpuFrameParts::new(
                        device,
                        queue,
                        &target,
                        FORMAT,
                        (width, height),
                        scale,
                        time,
                        &mut encoder,
                        &mut events,
                    ));
                    view.renderer.render(&mut frame);
                    frame.take_on_gpu_done()
                };
                restore_attachment_layout(shared, &mut encoder, &target);
                queue.submit([encoder.finish()]);
                if !done.is_empty() {
                    queue.on_submitted_work_done(move || done.into_iter().for_each(|callback| callback()));
                }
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
        view.frame = Some(shown(texture, &self.readbacks, self.next_frame));
        self.next_frame += 1;
        view.dirty = false;
        Ok(events)
    }

    /// View `id`'s last frame, `None` while it has none. Equal keys are the same frame.
    pub fn frame(&self, id: u32) -> Option<ShownFrame> {
        self.views.get(&id)?.frame.clone()
    }
}

/// A drawn texture as a display list shows it: pixels that read it back only when they are loaded.
fn shown(texture: wgpu::Texture, readbacks: &Arc<AtomicUsize>, number: u64) -> ShownFrame {
    let (width, height) = (texture.width(), texture.height());
    let (source, readbacks) = (texture.clone(), Arc::clone(readbacks));
    let rgba = PixelBytes::lazy(move || {
        readbacks.fetch_add(1, Ordering::Relaxed);
        let shared = SharedGpuContext::get()?;
        let scope = shared.device().push_error_scope(wgpu::ErrorFilter::Validation);
        let rgba = read_back(shared, &source);
        match pollster::block_on(scope.pop()) {
            Some(error) => Err(format!("reading back the GPU view's frame: {error}")),
            None => rgba,
        }
    });
    let pixels = Arc::new(Pixels { width, height, rgba, premultiplied: true });
    let mut drawn = DRAWN.lock().unwrap_or_else(PoisonError::into_inner);
    // why: a freed picture's address can be reused, so dead entries go before the key is taken again.
    drawn.retain(|_, (held, _)| held.strong_count() > 0);
    drawn.insert(Arc::as_ptr(&pixels) as usize, (Arc::downgrade(&pixels), texture));
    drop(drawn);
    let key = format!("{GPU_VIEW_FRAME}{number}");
    (key.into(), pixels)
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

/// Runs `work` with wgpu's validation errors caught: the first one fails view `id`'s frame with its text.
fn validated<T>(device: &wgpu::Device, id: u32, work: impl FnOnce() -> T) -> Result<T, RenderError> {
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let value = work();
    match pollster::block_on(scope.pop()) {
        Some(error) => Err(RenderError::GpuView { id, message: error.to_string() }),
        None => Ok(value),
    }
}

/// The rows of `texture` (RGBA8, premultiplied), without the padding a copy adds to each.
fn read_back(shared: &SharedGpuContext, texture: &wgpu::Texture) -> Result<Vec<u8>, String> {
    let (width, height) = (texture.width(), texture.height());
    let row = width as usize * 4;
    let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = staging_buffer(shared.device(), u64::from(stride) * u64::from(height));
    let mut encoder = shared.device().create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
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
    restore_attachment_layout(shared, &mut encoder, &texture.create_view(&Default::default()));
    let submission = {
        let _queue = shared.lock_queue();
        shared.queue().submit([encoder.finish()])
    };
    let (sender, receiver) = mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    shared
        .device()
        .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: None })
        .map_err(|e| format!("waiting for the GPU view's frame: {e}"))?;
    receiver
        .recv()
        .map_err(|_| "the GPU view's frame was never mapped".to_owned())?
        .map_err(|e| format!("mapping the GPU view's frame: {e}"))?;
    let mapped = buffer.slice(..).get_mapped_range().map_err(|e| format!("reading the GPU view's frame: {e}"))?;
    let rgba = if stride as usize == row {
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
    staging.push(buffer);
    Ok(rgba)
}

fn target_pass(encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, load: wgpu::LoadOp<wgpu::Color>) {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("nsh GPU view target"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
        })],
        ..Default::default()
    });
}

// why: Ganesh wraps the VkImage as a colour attachment, so a sample or copy must not leave it in another layout.
fn restore_attachment_layout(
    shared: &SharedGpuContext,
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
) {
    if shared.backend() == wgpu::Backend::Vulkan {
        target_pass(encoder, target, wgpu::LoadOp::Load);
    }
}

fn staging_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    let mut staging = STAGING.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(index) = staging.iter().position(|buffer| buffer.size() == size) {
        return staging.remove(index);
    }
    drop(staging);
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("nsh GPU view readback"),
        size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    })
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
    use crate::Painter;
    use nsh_core::geometry::{px, size};
    use nsh_scene::{
        DisplayItem, DisplayList,
        display::{AxisPosition, ImageFit, ImageItem, Radii, Rect, Rgba, Size as ListSize},
    };

    /// Clears its frame to `color`. Animates only when `animating`.
    struct Clear {
        color: wgpu::Color,
        animating: bool,
    }

    impl GpuRenderer for Clear {
        fn animating(&self) -> bool {
            self.animating
        }

        fn render(&mut self, frame: &mut GpuFrame<'_>) {
            let target = frame.target().clone();
            frame.encoder().begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(self.color), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
        }
    }

    fn views_with(color: wgpu::Color, animating: bool) -> GpuViews {
        let mut views = GpuViews::new();
        views.views.insert(1, RenderView::new(Box::new(Clear { color, animating }), 0.0));
        views
    }

    fn list_of((key, pixels): ShownFrame, background: Rgba) -> DisplayList {
        let mut list = DisplayList::new(ListSize::new(70.0, 8.0), 1.0, background);
        list.push(DisplayItem::Image(Box::new(ImageItem {
            rect: Rect::new(0.0, 0.0, 70.0, 8.0),
            radii: Radii::default(),
            key,
            data: None,
            fit: ImageFit::Stretch,
            natural_size: Some(ListSize::new(pixels.width as f32, pixels.height as f32)),
            position_x: AxisPosition::CENTER,
            position_y: AxisPosition::CENTER,
            opacity: 1.0,
            tint: None,
            blur: 0.0,
            pixels: Some(pixels),
        })));
        list
    }

    #[test]
    fn a_gpu_painter_borrows_a_views_texture_and_only_a_cpu_painter_reads_it_back() {
        let mut gpu = match Painter::with_gpu() {
            Ok(painter) => painter,
            Err(error) => {
                if cfg!(target_os = "macos") {
                    panic!("a Mac has a Metal device: {error}");
                }
                return;
            }
        };
        gpu.set_texture_source(Arc::new(GpuViewTextures));
        let mut views = views_with(wgpu::Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 }, false);
        views.draw(1, size(px(70.0), px(8.0)), 1.0, 0.0).expect("the view draws");
        let list = list_of(views.frame(1).expect("a frame"), Rgba::BLACK);
        let (mut on_gpu, mut on_cpu) = (vec![0u8; 70 * 8 * 4], vec![0u8; 70 * 8 * 4]);
        gpu.paint(&list, &mut on_gpu).expect("a GPU paint");
        gpu.paint(&list, &mut on_gpu).expect("a second GPU paint");
        assert_eq!(views.readbacks.load(Ordering::Relaxed), 0, "the GPU painter borrows the texture");
        Painter::new().paint(&list, &mut on_cpu).expect("a CPU paint");
        Painter::new().paint(&list, &mut on_cpu).expect("a second CPU paint");
        assert_eq!(views.readbacks.load(Ordering::Relaxed), 1, "the frame is read back once, for the CPU painter");
        assert_eq!(on_gpu, on_cpu);
        assert!(on_cpu.as_chunks::<4>().0.iter().all(|pixel| *pixel == [255, 0, 0, 255]));
    }

    #[test]
    fn a_held_frame_keeps_its_key_and_pixels_and_a_new_draw_takes_a_new_key() {
        if let Err(error) = SharedGpuContext::get() {
            if cfg!(target_os = "macos") {
                panic!("a Mac has a Metal device: {error}");
            }
            return;
        }
        let mut views = views_with(wgpu::Color::GREEN, false);
        let at = size(px(70.0), px(8.0));
        views.draw(1, at, 1.0, 0.0).expect("the view draws");
        let (key, pixels) = views.frame(1).expect("a frame");
        views.draw(1, at, 1.0, 0.1).expect("a view that does not animate is held");
        let (held_key, held) = views.frame(1).expect("the held frame");
        assert_eq!(key, held_key);
        assert!(Arc::ptr_eq(&pixels, &held));
        views.draw(1, size(px(64.0), px(8.0)), 1.0, 0.2).expect("a resized view draws again");
        let (next_key, next) = views.frame(1).expect("a new frame");
        assert_ne!(key, next_key);
        assert_eq!((next.width, next.height), (64, 8));
        assert_eq!(views.readbacks.load(Ordering::Relaxed), 0, "no frame was loaded");
        let rgba = next.rgba.load().expect("the frame reads back");
        assert_eq!(rgba.len(), 64 * 8 * 4, "rows of 256 bytes are read whole");
        assert!(rgba.as_chunks::<4>().0.iter().all(|pixel| *pixel == [0, 255, 0, 255]));
    }

    /// Draws nothing, so the frame shows only what `GpuViews::draw` cleared it to.
    struct Untouched;

    impl GpuRenderer for Untouched {
        fn render(&mut self, _frame: &mut GpuFrame<'_>) {}
    }

    /// Clears nothing and asks to hear when the GPU has run its frame.
    struct Notifies(Arc<std::sync::atomic::AtomicBool>);

    impl GpuRenderer for Notifies {
        fn render(&mut self, frame: &mut GpuFrame<'_>) {
            let done = Arc::clone(&self.0);
            frame.on_gpu_done(move || done.store(true, Ordering::SeqCst));
        }
    }

    fn gpu_painter() -> Option<Painter> {
        match Painter::with_gpu() {
            Ok(mut painter) => {
                painter.set_texture_source(Arc::new(GpuViewTextures));
                Some(painter)
            }
            Err(error) => {
                if cfg!(target_os = "macos") {
                    panic!("a Mac has a Metal device: {error}");
                }
                None
            }
        }
    }

    #[test]
    fn a_renderer_that_draws_nothing_shows_transparent_pixels_and_a_read_back_frame_still_lends_its_texture() {
        let Some(mut gpu) = gpu_painter() else {
            return;
        };
        let at = size(px(70.0), px(8.0));
        let mut views = GpuViews::new();
        views.views.insert(1, RenderView::new(Box::new(Untouched), 0.0));
        views.draw(1, at, 1.0, 0.0).expect("the view draws");
        let list = list_of(views.frame(1).expect("a frame"), Rgba::TRANSPARENT);
        let (mut on_gpu, mut on_cpu) = (vec![9u8; 70 * 8 * 4], vec![9u8; 70 * 8 * 4]);
        gpu.paint(&list, &mut on_gpu).expect("a GPU paint");
        Painter::new().paint(&list, &mut on_cpu).expect("a CPU paint");
        assert!(on_gpu.as_chunks::<4>().0.iter().all(|pixel| *pixel == [0, 0, 0, 0]));
        assert!(on_cpu.as_chunks::<4>().0.iter().all(|pixel| *pixel == [0, 0, 0, 0]));

        let mut views = views_with(wgpu::Color { r: 0.0, g: 0.0, b: 1.0, a: 1.0 }, false);
        views.draw(1, at, 1.0, 0.0).expect("the view draws");
        let list = list_of(views.frame(1).expect("a frame"), Rgba::BLACK);
        Painter::new().paint(&list, &mut on_cpu).expect("a CPU paint reads the frame back first");
        gpu.paint(&list, &mut on_gpu).expect("a GPU paint borrows the read-back texture");
        assert_eq!(views.readbacks.load(Ordering::Relaxed), 1);
        assert_eq!(on_gpu, on_cpu);
        assert!(on_gpu.as_chunks::<4>().0.iter().all(|pixel| *pixel == [0, 0, 255, 255]));
    }

    #[test]
    fn two_renders_of_the_same_view_show_the_same_frame_keys() {
        if let Err(error) = SharedGpuContext::get() {
            if cfg!(target_os = "macos") {
                panic!("a Mac has a Metal device: {error}");
            }
            return;
        }
        let frames = || {
            let mut views = views_with(wgpu::Color::GREEN, true);
            (0..3)
                .map(|frame| {
                    views.draw(1, size(px(70.0), px(8.0)), 1.0, f64::from(frame) / 30.0).expect("the view draws");
                    views.frame(1).expect("a frame")
                })
                .collect::<Vec<_>>()
        };
        let (first, second) = (frames(), frames());
        let keys = |frames: &[ShownFrame]| frames.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>();
        assert_eq!(keys(&first), keys(&second));
        for (a, b) in first.into_iter().zip(second) {
            assert_eq!(list_of(a, Rgba::BLACK).hash(), list_of(b, Rgba::BLACK).hash());
        }
    }

    #[test]
    fn a_renderers_gpu_done_callbacks_run_once_its_frame_has_run() {
        let shared = match SharedGpuContext::get() {
            Ok(shared) => shared,
            Err(error) => {
                if cfg!(target_os = "macos") {
                    panic!("a Mac has a Metal device: {error}");
                }
                return;
            }
        };
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut views = GpuViews::new();
        views.views.insert(1, RenderView::new(Box::new(Notifies(Arc::clone(&done))), 0.0));
        views.draw(1, size(px(70.0), px(8.0)), 1.0, 0.0).expect("the view draws");
        shared.device().poll(wgpu::PollType::wait_indefinitely()).expect("the GPU finishes");
        assert!(done.load(Ordering::SeqCst), "the callback runs once the submitted frame is done");
    }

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
