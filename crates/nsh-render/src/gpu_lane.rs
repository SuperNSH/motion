use std::sync::Arc;

use nsh_scene::display::Pixels;
use skia_safe::{
    AlphaType, BlendMode, Color, ColorSpace, ColorType, Image, ImageInfo, Paint, Surface,
    gpu::{self, Budgeted, DirectContext, Mipmapped, SurfaceOrigin},
};

use crate::{RenderError, gpu_context::SharedGpuContext};

const RESOURCE_CACHE_BYTES: usize = 512 << 20;

pub(crate) struct GpuLane {
    shared: &'static SharedGpuContext,
    context: DirectContext,
    textures: Vec<Texture>,
    frame: u64,
    accumulator: Option<(Surface, (i32, i32))>,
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
        Ok(Self { shared, context, textures: Vec::new(), frame: 0, accumulator: None })
    }

    pub(crate) fn shared(&self) -> &'static SharedGpuContext {
        self.shared
    }

    pub(crate) fn surface(&mut self, size: (i32, i32)) -> Option<Surface> {
        let info = ImageInfo::new_n32_premul(size, None);
        gpu::surfaces::render_target(
            &mut self.context,
            Budgeted::Yes,
            &info,
            None,
            SurfaceOrigin::TopLeft,
            None,
            false,
            None,
        )
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn io_surface_target(
        &mut self,
        io_surface: &objc2_io_surface::IOSurfaceRef,
        (width, height): (i32, i32),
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
        let surface = gpu::surfaces::wrap_backend_render_target(
            &mut self.context,
            &target,
            SurfaceOrigin::TopLeft,
            ColorType::BGRA8888,
            None,
            None,
        )?;
        Some((surface, texture))
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn finish_on_gpu(&mut self) -> bool {
        self.context.flush_submit_and_sync_cpu().is_ok()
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

    pub(crate) fn clear_accumulator(&mut self, size: (i32, i32)) -> Result<(), RenderError> {
        if self.accumulator.as_ref().is_none_or(|(_, held)| *held != size) {
            let info = ImageInfo::new(size, ColorType::RGBAF16, AlphaType::Premul, ColorSpace::new_srgb_linear());
            let surface = gpu::surfaces::render_target(
                &mut self.context,
                Budgeted::Yes,
                &info,
                None,
                SurfaceOrigin::TopLeft,
                None,
                false,
                None,
            )
            .ok_or(RenderError::Surface { width: size.0 as u32, height: size.1 as u32 })?;
            self.accumulator = Some((surface, size));
        }
        if let Some((surface, _)) = &mut self.accumulator {
            surface.canvas().clear(Color::TRANSPARENT);
        }
        Ok(())
    }

    pub(crate) fn accumulate(&mut self, frame: &mut Surface, weight: f32) -> bool {
        let Some((accumulator, _)) = &mut self.accumulator else {
            return false;
        };
        // why: Skia draws an untagged image as already in the target's space; tagged sRGB, it is linearized first.
        let Some(image) = frame.image_snapshot().reinterpret_color_space(ColorSpace::new_srgb()) else {
            return false;
        };
        let mut paint = Paint::default();
        paint.set_blend_mode(BlendMode::Plus);
        paint.set_alpha_f(weight);
        accumulator.canvas().draw_image(&image, (0, 0), Some(&paint));
        true
    }

    pub(crate) fn read_accumulator(&mut self, out: &mut [u8]) -> bool {
        let Some((accumulator, (width, height))) = &mut self.accumulator else {
            return false;
        };
        let info = ImageInfo::new((*width, *height), ColorType::RGBA8888, AlphaType::Unpremul, ColorSpace::new_srgb());
        accumulator.read_pixels(&info, out, *width as usize * 4, (0, 0))
    }
}
