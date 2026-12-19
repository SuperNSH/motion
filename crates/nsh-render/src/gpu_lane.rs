use std::sync::Arc;

use nsh_scene::display::Pixels;
use skia_safe::{
    AlphaType, ColorType, Image, ImageInfo, PixelGeometry, Surface, SurfaceProps, SurfacePropsFlags,
    gpu::{self, BackendTexture, Budgeted, DirectContext, FlushInfo, Mipmapped, SurfaceOrigin},
};

use crate::{
    RenderError,
    gpu::SHARED_TEXTURE_USAGES,
    gpu_blend::{self, Batch, BlendBuffers},
    gpu_context::SharedGpuContext,
    gpu_filter::{self, FilterAtlas, FilterTile},
    gpu_yuv::{self, YuvBuffers},
};

const RESOURCE_CACHE_BYTES: usize = 512 << 20;
const POOLED_TEXTURES: usize = 16;

pub(crate) struct GpuLane {
    shared: &'static SharedGpuContext,
    context: DirectContext,
    textures: Vec<Texture>,
    pub(crate) frame: u64,
    pub(crate) held: Vec<wgpu::Texture>,
    borrowed: Vec<Borrowed>,
    pool: Vec<wgpu::Texture>,
    pooled: Vec<wgpu::Texture>,
    yuv: Option<YuvBuffers>,
    blend: Option<BlendBuffers>,
    filter_atlas: Option<FilterAtlas>,
    pub(crate) unflushed: usize,
}

// why: one BackendTexture per image keeps Skia's layout tracking in one MutableTextureState and restores it once.
struct Borrowed {
    texture: wgpu::Texture,
    backend: BackendTexture,
    images: [Option<Image>; 2],
}

struct Texture {
    pixels: Arc<Pixels>,
    mipmapped: bool,
    image: Image,
    used: u64,
}

impl GpuLane {
    pub(crate) fn open() -> Result<Self, RenderError> {
        let error = |message: String| RenderError::GpuRenderer { message };
        let shared = SharedGpuContext::get().map_err(error)?;
        let mut context = shared.direct_context().map_err(error)?;
        context.set_resource_cache_limit(RESOURCE_CACHE_BYTES);
        Ok(Self {
            shared,
            context,
            textures: Vec::new(),
            frame: 0,
            held: Vec::new(),
            borrowed: Vec::new(),
            pool: Vec::new(),
            pooled: Vec::new(),
            yuv: None,
            blend: None,
            filter_atlas: None,
            unflushed: 0,
        })
    }

    pub(crate) fn shared(&self) -> &'static SharedGpuContext {
        self.shared
    }

    pub(crate) fn surface(&mut self, size: (i32, i32)) -> Option<Surface> {
        let info = ImageInfo::new_n32_premul(size, None);
        let props = surface_props();
        gpu::surfaces::render_target(
            &mut self.context,
            Budgeted::Yes,
            &info,
            None,
            SurfaceOrigin::TopLeft,
            Some(&props),
            false,
            None,
        )
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn io_surface_target(
        &mut self,
        io_surface: &objc2_io_surface::IOSurfaceRef,
        (width, height): (i32, i32),
        color_space: Option<skia_safe::ColorSpace>,
    ) -> Option<(Surface, objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_metal::MTLTexture>>)> {
        use objc2_metal::{MTLDevice, MTLPixelFormat, MTLTextureDescriptor, MTLTextureUsage};
        use skia_safe::gpu::{backend_render_targets, mtl};
        let device = self.shared.metal_device()?;
        // SAFETY: a plain descriptor for a 2D BGRA texture of a positive size, without mipmaps.
        let descriptor = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::BGRA8Unorm,
                width as usize,
                height as usize,
                false,
            )
        };
        descriptor.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
        let texture = device.newTextureWithDescriptor_iosurface_plane(&descriptor, io_surface, 0)?;
        // SAFETY: the texture is live for the surface's use; Skia retains its own reference.
        let info = unsafe { mtl::TextureInfo::new(objc2::rc::Retained::as_ptr(&texture).cast()) };
        let target = backend_render_targets::make_mtl((width, height), &info);
        let props = surface_props();
        let surface = gpu::surfaces::wrap_backend_render_target(
            &mut self.context,
            &target,
            SurfaceOrigin::TopLeft,
            ColorType::BGRA8888,
            color_space,
            Some(&props),
        )?;
        Some((surface, texture))
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn finish_on_gpu(&mut self) -> bool {
        self.context.flush_submit_and_sync_cpu().is_ok()
    }

    pub(crate) fn shared_texture(&mut self, size: (u32, u32)) -> wgpu::Texture {
        let texture = match self.pool.iter().position(|texture| (texture.width(), texture.height()) == size) {
            Some(index) => {
                let texture = self.pool.swap_remove(index);
                self.recycle(&texture);
                texture
            }
            None => self.new_texture(size),
        };
        self.pooled.push(texture.clone());
        texture
    }

    pub(crate) fn new_texture(&self, (width, height): (u32, u32)) -> wgpu::Texture {
        let texture = self.shared.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("nsh shader picture"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: SHARED_TEXTURE_USAGES,
            view_formats: &[],
        });
        self.clear(&texture);
        texture
    }

    fn clear(&self, texture: &wgpu::Texture) {
        let view = texture.create_view(&Default::default());
        let mut encoder = self.shared.device().create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        // why: wgpu zero-fills a texture it never wrote before sampling it, which would erase what Skia drew.
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("nsh shader picture"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let _queue = self.shared.lock_queue();
        self.shared.queue().submit([encoder.finish()]);
    }

    pub(crate) fn texture_surface(&mut self, texture: &wgpu::Texture) -> Option<Surface> {
        let backend = backend_texture(self.shared, texture)?;
        let props = surface_props();
        let surface = gpu::surfaces::wrap_backend_texture(
            &mut self.context,
            &backend,
            SurfaceOrigin::TopLeft,
            None,
            ColorType::RGBA8888,
            None,
            Some(&props),
        )?;
        self.held.push(texture.clone());
        self.unflushed += 1;
        Some(surface)
    }

    pub(crate) fn read_yuv(&mut self, texture: &wgpu::Texture, planar: bool, out: &mut [u8]) -> Result<(), String> {
        gpu_yuv::convert(self.shared, &mut self.yuv, texture, planar, out)
    }

    pub(crate) fn hand_back(&mut self, surface: &mut Surface) -> bool {
        self.hand_back_all(std::slice::from_mut(surface))
    }

    pub(crate) fn hand_back_all(&mut self, surfaces: &mut [Surface]) -> bool {
        let state = handed_back_state(self.shared);
        self.unflushed = self.unflushed.saturating_sub(surfaces.len());
        surfaces.iter_mut().all(|surface| {
            self.context.flush_surface_with_texture_state(surface, &FlushInfo::default(), state.as_ref()).is_ok()
        }) && self.context.submit(None)
    }

    pub(crate) fn flush_unflushed(&mut self) {
        if self.unflushed > 0 {
            let _ = self.context.flush_and_submit();
            self.unflushed = 0;
        }
    }

    // why: wgpu tracks a reused texture as last sampled; a clear pass returns the Vulkan image to a color attachment.
    pub(crate) fn recycle(&self, texture: &wgpu::Texture) {
        if self.shared.backend() != wgpu::Backend::Metal {
            self.clear(texture);
        }
    }

    pub(crate) fn texture_image(&mut self, texture: &wgpu::Texture, premultiplied: bool) -> Option<Image> {
        let index = match self.borrowed.iter().position(|borrowed| borrowed.texture == *texture) {
            Some(index) => index,
            None => {
                let backend = backend_texture(self.shared, texture)?;
                self.held.push(texture.clone());
                self.borrowed.push(Borrowed { texture: texture.clone(), backend, images: [None, None] });
                self.borrowed.len() - 1
            }
        };
        let borrowed = &mut self.borrowed[index];
        if let Some(image) = &borrowed.images[usize::from(premultiplied)] {
            return Some(image.clone());
        }
        let alpha = if premultiplied { AlphaType::Premul } else { AlphaType::Unpremul };
        let image = gpu::images::borrow_texture_from(
            &mut self.context,
            &borrowed.backend,
            SurfaceOrigin::TopLeft,
            ColorType::RGBA8888,
            alpha,
            None,
        )?;
        borrowed.images[usize::from(premultiplied)] = Some(image.clone());
        Some(image)
    }

    pub(crate) fn release_held(&mut self) {
        self.restore_borrowed();
        self.held.clear();
        for texture in self.pooled.drain(..) {
            if self.pool.len() >= POOLED_TEXTURES {
                self.pool.remove(0);
            }
            self.pool.push(texture);
        }
        let _ = self.shared.device().poll(wgpu::PollType::Poll);
    }

    // why: Skia leaves a sampled Vulkan image in SHADER_READ_ONLY_OPTIMAL, while wgpu and the next borrow expect a color attachment.
    fn restore_borrowed(&mut self) {
        let borrowed = std::mem::take(&mut self.borrowed);
        let Some(state) = handed_back_state(self.shared).filter(|_| !borrowed.is_empty()) else {
            return;
        };
        let _queue = self.shared.lock_queue();
        let _ = self.context.flush_and_submit();
        for borrowed in &borrowed {
            self.context.set_backend_texture_state(&borrowed.backend, &state);
        }
        self.context.submit(None);
    }

    pub(crate) fn texture(
        &mut self,
        pixels: &Arc<Pixels>,
        mipmapped: bool,
        raster: impl FnOnce() -> Option<Image>,
    ) -> Option<Image> {
        let frame = self.frame;
        if let Some(texture) = self
            .textures
            .iter_mut()
            .find(|texture| Arc::ptr_eq(&texture.pixels, pixels) && texture.mipmapped == mipmapped)
        {
            texture.used = frame;
            return Some(texture.image.clone());
        }
        let mips = if mipmapped { Mipmapped::Yes } else { Mipmapped::No };
        let image = raster()?.new_texture_image(&mut self.context, mips)?;
        self.textures.push(Texture { pixels: Arc::clone(pixels), mipmapped, image: image.clone(), used: frame });
        Some(image)
    }

    pub(crate) fn end_frame(&mut self) {
        let frame = self.frame;
        self.textures.retain(|texture| texture.used + 1 >= frame);
        self.frame += 1;
    }

    pub(crate) fn blend(&mut self, batch: &Batch<'_>) -> Result<Option<wgpu::SubmissionIndex>, String> {
        gpu_blend::blend(self.shared, &mut self.blend, batch)
    }

    pub(crate) fn read_blend(&mut self, submission: wgpu::SubmissionIndex, out: &mut [u8]) -> Result<(), String> {
        gpu_blend::read_pixels(self.shared, &mut self.blend, submission, out)
    }

    pub(crate) fn blend_target(&self) -> Option<wgpu::Texture> {
        self.blend.as_ref().map(|buffers| buffers.target.clone())
    }

    pub(crate) fn max_filter_atlas_side(&self) -> u32 {
        gpu_filter::max_atlas_side(self.shared.device())
    }

    pub(crate) fn prepare_filter_atlas(&mut self, size: (u32, u32)) -> wgpu::Texture {
        let atlas = gpu_filter::prepare_atlas(self.shared, &mut self.filter_atlas, size);
        let src = atlas.src_texture().clone();
        self.recycle(&src);
        src
    }

    pub(crate) fn run_filter_atlas(&mut self, tiles: &[FilterTile]) -> Option<wgpu::Texture> {
        let atlas = self.filter_atlas.as_mut()?;
        Some(gpu_filter::run(self.shared, atlas, tiles))
    }
}

fn surface_props() -> SurfaceProps {
    SurfaceProps::new(SurfacePropsFlags::default(), PixelGeometry::Unknown)
}

#[cfg(target_os = "macos")]
fn backend_texture(_shared: &SharedGpuContext, texture: &wgpu::Texture) -> Option<BackendTexture> {
    use skia_safe::gpu::{backend_textures, mtl};
    // SAFETY: the raw texture is only read; wgpu keeps it alive while the caller holds `texture`.
    let hal = unsafe { texture.as_hal::<wgpu::hal::api::Metal>() }?;
    // SAFETY: a live MTLTexture; Skia retains its own reference to it.
    let info = unsafe { mtl::TextureInfo::new(std::ptr::from_ref(hal.raw_handle()).cast()) };
    let size = (texture.width() as i32, texture.height() as i32);
    // SAFETY: the info names a live 2D texture of this size without mipmaps.
    Some(unsafe { backend_textures::make_mtl(size, Mipmapped::No, &info, "nsh shader") })
}

#[cfg(target_os = "macos")]
fn handed_back_state(_shared: &SharedGpuContext) -> Option<gpu::MutableTextureState> {
    None
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn backend_texture(shared: &SharedGpuContext, texture: &wgpu::Texture) -> Option<BackendTexture> {
    use ash::vk::{Handle, ImageUsageFlags};
    use skia_safe::gpu::{backend_textures, vk};
    let family = shared.queue_family()?;
    // SAFETY: the raw image is only read; wgpu keeps it alive while the lane holds `texture`.
    let hal = unsafe { texture.as_hal::<wgpu::hal::api::Vulkan>() }?;
    // SAFETY: as above.
    let image = unsafe { hal.raw_handle() };
    // SAFETY: the lane holds the wgpu texture, and with it the image, until the GPU is done with it.
    let mut info = unsafe {
        vk::ImageInfo::new(
            image.as_raw() as _,
            vk::Alloc::default(),
            vk::ImageTiling::OPTIMAL,
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            vk::Format::R8G8B8A8_UNORM,
            1,
            family,
            None,
            None,
            None,
        )
    };
    info.image_usage_flags = (ImageUsageFlags::COLOR_ATTACHMENT
        | ImageUsageFlags::SAMPLED
        | ImageUsageFlags::TRANSFER_SRC
        | ImageUsageFlags::TRANSFER_DST)
        .as_raw();
    let size = (texture.width() as i32, texture.height() as i32);
    // SAFETY: the info describes the live image wgpu made for `texture`.
    Some(unsafe { backend_textures::make_vk(size, &info, "nsh shader") })
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn handed_back_state(shared: &SharedGpuContext) -> Option<gpu::MutableTextureState> {
    // why: wgpu tracks the image as a color attachment after its clear pass and transitions from that layout next.
    let family = shared.queue_family()?;
    Some(gpu::vk::mutable_texture_states::new_vulkan(gpu::vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL, family))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn backend_texture(_shared: &SharedGpuContext, _texture: &wgpu::Texture) -> Option<BackendTexture> {
    None
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn handed_back_state(_shared: &SharedGpuContext) -> Option<gpu::MutableTextureState> {
    None
}

#[cfg(test)]
mod tests {
    use super::GpuLane;

    #[test]
    fn a_texture_borrowed_twice_in_a_frame_is_wrapped_once() {
        let Ok(mut lane) = GpuLane::open() else {
            return;
        };
        let texture = lane.shared_texture((8, 8));
        let first = lane.texture_image(&texture, true).expect("a borrowed image");
        let again = lane.texture_image(&texture, true).expect("the image again");
        let unpremultiplied = lane.texture_image(&texture, false).expect("an unpremultiplied image");
        assert_eq!(first.unique_id(), again.unique_id(), "a repeat borrow reuses the image");
        assert_ne!(first.unique_id(), unpremultiplied.unique_id());
        assert_eq!(lane.borrowed.len(), 1, "one backend texture, and one restore, per image");
        assert_eq!(lane.held.len(), 1);
        lane.release_held();
        assert!(lane.borrowed.is_empty());
    }

    #[test]
    fn the_texture_pool_keeps_the_newest_size_after_several_resizes() {
        let Ok(mut lane) = GpuLane::open() else {
            return;
        };
        for side in [8u32, 16, 24] {
            let _textures: Vec<_> = (0..8).map(|_| lane.shared_texture((side, side))).collect();
            lane.release_held();
        }
        assert_eq!(lane.pool.iter().filter(|texture| texture.width() == 24).count(), 8);
    }
}
