use std::{
    borrow::Cow,
    collections::BTreeMap,
    f32::consts::FRAC_PI_2,
    path::Path,
    path::PathBuf,
    sync::{Arc, Once, Weak},
};

use nsh_core::shader::ShaderInput;
use nsh_scene::{
    DisplayItem, DisplayList,
    display::{
        self as scene, BorderStroke, ImageFit, ImageItem, LayerBlend, LayerFilter, Paint as Fill, Pixels,
        Rect as SceneRect, TextItem,
    },
};
use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use skia_safe::{
    AlphaType, BlendMode, Blender, Canvas, ClipOp, Color, Color4f, ColorType, Data, FilterMode, IRect, Image,
    ImageInfo, M44, MaskFilter, Matrix as SkMatrix, MipmapMode, Paint as SkPaint, PaintStyle, PathBuilder,
    PathDirection, PathFillType, Point as SkPoint, RRect, Rect as SkRect, RuntimeEffect, SamplingOptions, Surface,
    TileMode, Vector,
    canvas::SaveLayerRec,
    color_filters,
    gradient::{Colors as GradientColors, Gradient, Interpolation, interpolation::InPremul, shaders},
    image_filters, images,
    runtime_effect::ChildPtr,
    surfaces::raster_n32_premul,
    textlayout::{Paragraph, RectHeightStyle, RectWidthStyle},
};

use crate::{
    RenderError, bounds,
    canvas::{self, SvgImage},
    fonts::{FontRegistry, FontSet},
    gpu::{Gpu, NO_ADAPTER, Picture, RenderedFrame, picture_size},
    gpu_blend::{BATCH, Batch, Resolve},
    gpu_context::SharedGpuContext,
    gpu_filter::{self, FilterTile},
    gpu_lane::GpuLane,
    gpu_yuv,
    hash::Fnv,
    images::{Asset, ImageStore, Key},
    layer_cache::{self, Cached, LayerCache, Placement},
    text::{ParagraphSpec, SkiaTextLayout, align_fraction, paragraph_from_spec},
};

const PARAGRAPH_CACHE_LIMIT: usize = 1024;
const SVG_DOM_CACHE_LIMIT: usize = 64;
const FONT_CACHE_BYTES: usize = 64 << 20;
const RESOURCE_CACHE_BYTES: usize = 256 << 20;
const MIN_PREFIX_LEN: usize = 4;
const FROM_PICTURES: usize = 4;
const SOFT_DEVICE_SIGMA: f32 = 4.0;
static CACHE_LIMITS: Once = Once::new();

#[derive(Clone, Copy, PartialEq, Eq)]
struct PrefixKey {
    width: i32,
    height: i32,
    alpha_premul: bool,
    background: scene::Rgba,
    pixel_ratio_bits: u32,
    font_version: u32,
    prefix_len: usize,
}

struct PrefixSnapshot {
    key: PrefixKey,
    items: Arc<Vec<DisplayItem>>,
    image: Image,
    skipped: usize,
}

struct FromPicture {
    list: Arc<DisplayList>,
    size: (u32, u32),
    offset_bits: u32,
    clear: scene::Rgba,
    frame: RenderedFrame,
}

struct PrevDisplayList {
    width: i32,
    height: i32,
    alpha_premul: bool,
    background: scene::Rgba,
    pixel_ratio_bits: u32,
    font_version: u32,
    items: Arc<Vec<DisplayItem>>,
}

#[derive(Clone)]
struct AtlasTilePlacement {
    src: SkRect,
    dst_origin: (f32, f32),
    skipped: usize,
    end: usize,
}

struct AtlasBatch {
    image: Image,
    tiles: HashMap<(usize, usize), AtlasTilePlacement>,
}

pub struct SkiaImageContext<'a> {
    lane: &'a mut GpuLane,
}

impl SkiaImageContext<'_> {
    pub fn surface(&mut self, width: i32, height: i32) -> Option<Surface> {
        self.lane.surface((width, height))
    }

    pub fn upload_pixels(&mut self, pixels: &Arc<Pixels>) -> Option<Image> {
        self.lane.texture(pixels, false, || pixel_image(pixels))
    }
}

pub trait SkiaImageSource: Send + Sync {
    fn image(&self, pixels: &Arc<Pixels>, ctx: &mut SkiaImageContext<'_>) -> Option<Result<Image, String>>;
}

pub trait TextureSource: Send + Sync {
    fn texture(&self, pixels: &Arc<Pixels>, shared: &SharedGpuContext) -> Option<Result<wgpu::Texture, String>>;
}

type SvgDomEntry = (Weak<[u8]>, skia_safe::svg::Dom);

pub struct Painter {
    plus_darker: Blender,
    fonts: FontSet,
    registry: Arc<FontRegistry>,
    surface: Option<Surface>,
    surface_size: (i32, i32),
    paragraphs: HashMap<u64, Paragraph>,
    svg_doms: HashMap<(usize, u32), SvgDomEntry>,
    failed_images: HashMap<Arc<str>, String>,
    store: ImageStore,
    bounded_layers: bool,
    pixel_ratio: f32,
    asset_root: Option<PathBuf>,
    asset_files: Arc<BTreeMap<String, PathBuf>>,
    skipped: usize,
    gpu: Option<Arc<Gpu>>,
    backdrops: Vec<RenderedFrame>,
    prefix_cache: Option<PrefixSnapshot>,
    prev_list: Option<PrevDisplayList>,
    prefix_hits: usize,
    prefix_snapshots: usize,
    shader_readbacks: usize,
    skia_resident: HashMap<usize, (Weak<Pixels>, Image)>,
    lane: Option<GpuLane>,
    texture_source: Option<Arc<dyn TextureSource>>,
    skia_image_source: Option<Arc<dyn SkiaImageSource>>,
    resident: HashMap<usize, wgpu::Texture>,
    from_pictures: Vec<FromPicture>,
    layers: LayerCache,
    layer_caching: bool,
    in_cached_layer: bool,
    blend_cacheable: Option<HashSet<u64>>,
    atlas_batch: Option<AtlasBatch>,
    current_subframe: Option<(usize, usize)>,
    font_version: u32,
}

impl Default for Painter {
    fn default() -> Self {
        Self::new()
    }
}

impl Painter {
    pub fn new() -> Self {
        raise_cache_limits();
        Self {
            plus_darker: plus_darker_blender(),
            fonts: FontSet::new(false),
            registry: Arc::new(FontRegistry::new(false)),
            surface: None,
            surface_size: (0, 0),
            paragraphs: HashMap::default(),
            svg_doms: HashMap::default(),
            failed_images: HashMap::default(),
            store: ImageStore::default(),
            bounded_layers: true,
            pixel_ratio: 1.0,
            asset_root: None,
            asset_files: Arc::default(),
            skipped: 0,
            gpu: None,
            backdrops: Vec::new(),
            prefix_cache: None,
            prev_list: None,
            prefix_hits: 0,
            prefix_snapshots: 0,
            shader_readbacks: 0,
            skia_resident: HashMap::default(),
            lane: None,
            texture_source: None,
            skia_image_source: None,
            resident: HashMap::default(),
            from_pictures: Vec::new(),
            layers: LayerCache::default(),
            layer_caching: true,
            in_cached_layer: false,
            blend_cacheable: None,
            atlas_batch: None,
            current_subframe: None,
            font_version: 0,
        }
    }

    pub fn with_gpu() -> Result<Self, RenderError> {
        Ok(Self { lane: Some(GpuLane::open()?), ..Self::new() })
    }

    pub fn is_gpu(&self) -> bool {
        self.lane.is_some()
    }

    pub fn gpu_context(&self) -> Option<&'static SharedGpuContext> {
        self.lane.as_ref().map(|lane| lane.shared())
    }

    pub fn set_texture_source(&mut self, source: Arc<dyn TextureSource>) {
        self.texture_source = Some(source);
    }

    pub fn set_skia_image_source(&mut self, source: Arc<dyn SkiaImageSource>) {
        self.skia_image_source = Some(source);
    }

    fn invalidate_prefix_cache(&mut self) {
        self.prefix_cache = None;
        self.prev_list = None;
        self.from_pictures.clear();
        self.layers.clear();
        self.skia_resident.clear();
    }

    pub fn set_font_registry(&mut self, registry: Arc<FontRegistry>) {
        self.fonts = FontSet::new(registry.system_fonts());
        self.registry = registry;
        self.paragraphs.clear();
        self.svg_doms.clear();
        self.invalidate_prefix_cache();
    }

    pub fn set_asset_root(&mut self, root: Option<PathBuf>) {
        if self.asset_root != root {
            self.failed_images.clear();
            self.invalidate_prefix_cache();
        }
        self.asset_root = root;
    }

    pub fn set_asset_files(&mut self, files: Arc<BTreeMap<String, PathBuf>>) {
        self.failed_images.clear();
        self.asset_files = files;
        self.invalidate_prefix_cache();
    }

    pub fn set_gpu(&mut self, gpu: Arc<Gpu>) {
        self.gpu = Some(gpu);
        self.invalidate_prefix_cache();
    }

    pub fn set_image_store(&mut self, store: ImageStore) {
        self.store = store;
        self.invalidate_prefix_cache();
    }

    #[cfg(test)]
    pub(crate) fn set_bounded_layers(&mut self, enabled: bool) {
        self.bounded_layers = enabled;
        self.invalidate_prefix_cache();
    }

    #[cfg(test)]
    pub(crate) fn set_layer_caching(&mut self, enabled: bool) {
        self.layer_caching = enabled;
        self.invalidate_prefix_cache();
    }

    fn bounded(&self, canvas: &Canvas, filters: &[LayerFilter], content: &[DisplayItem]) -> Option<SkRect> {
        if self.bounded_layers { bounds::layer(canvas, filters, content) } else { None }
    }

    pub fn skipped(&self) -> usize {
        self.skipped
    }

    pub fn preload(&mut self, list: &DisplayList) -> Vec<RenderError> {
        let mut errors = Vec::new();
        list.visit(&mut |item| {
            if let DisplayItem::Image(image) = item
                && image.pixels.is_none()
                && let Err(error) = self.image_asset(&image.key, image.data.as_deref())
            {
                errors.push(error);
            }
            if let DisplayItem::Canvas(canvas_item) = item {
                for image in canvas_item.drawing.images() {
                    if let Err(error) = self.image_asset(&image.uri, None) {
                        errors.push(error);
                    }
                }
            }
        });
        errors
    }

    pub fn paint(&mut self, list: &DisplayList, out: &mut [u8]) -> Result<(), RenderError> {
        self.paint_as(list, out, AlphaType::Unpremul)
    }

    pub fn paint_premultiplied(&mut self, list: &DisplayList, out: &mut [u8]) -> Result<(), RenderError> {
        self.paint_as(list, out, AlphaType::Premul)
    }

    pub fn paint_blended(
        &mut self,
        parts: &[(DisplayList, u32)],
        total: u32,
        out: &mut [u8],
    ) -> Result<(), RenderError> {
        let Some(size) = self.blend_size(parts)? else {
            return Ok(());
        };
        frame_bytes(&parts[0].0, out)?;
        self.blend_parts(parts, total, size, Resolve::Pixels, |lane, submission| {
            lane.read_blend(submission, out).map_err(|message| RenderError::GpuRenderer { message })
        })
    }

    pub fn paint_blended_yuv(
        &mut self,
        parts: &[(DisplayList, u32)],
        total: u32,
        planar: bool,
        out: &mut [u8],
    ) -> Result<bool, RenderError> {
        let Some((width, height)) = self.blend_size(parts)?.filter(|(width, height)| gpu_yuv::fits(*width, *height))
        else {
            return Ok(false);
        };
        if out.len() as u64 != u64::from(width) * u64::from(height) * 3 / 2 {
            return Err(RenderError::Readback { width, height });
        }
        self.blend_parts(parts, total, (width, height), Resolve::Target, |lane, _| {
            let target = lane.blend_target().ok_or(RenderError::Readback { width, height })?;
            lane.read_yuv(&target, planar, out).map_err(|message| RenderError::GpuRenderer { message })
        })?;
        Ok(true)
    }

    #[cfg(target_os = "macos")]
    pub fn paint_blended_into_io_surface(
        &mut self,
        parts: &[(DisplayList, u32)],
        total: u32,
        io_surface: &objc2_io_surface::IOSurfaceRef,
    ) -> Result<(), RenderError> {
        let Some((width, height)) = self.blend_size(parts)? else {
            return Ok(());
        };
        let failed = RenderError::Readback { width, height };
        self.blend_parts(parts, total, (width, height), Resolve::Target, |lane, _| {
            let image = lane.blend_target().and_then(|target| lane.texture_image(&target, true)).ok_or(failed)?;
            let size = (width as i32, height as i32);
            let (mut target, _texture) =
                lane.io_surface_target(io_surface, size, None).ok_or(RenderError::Surface { width, height })?;
            let mut paint = SkPaint::default();
            paint.set_blend_mode(BlendMode::Src);
            target.canvas().draw_image(&image, (0, 0), Some(&paint));
            if lane.finish_on_gpu() { Ok(()) } else { Err(RenderError::Readback { width, height }) }
        })
    }

    fn blend_size(&self, parts: &[(DisplayList, u32)]) -> Result<Option<(u32, u32)>, RenderError> {
        if self.lane.is_none() {
            return Err(RenderError::GpuRenderer { message: "a CPU painter blends on the CPU".to_owned() });
        }
        Ok(parts
            .first()
            .map(|(list, _)| (list.size().width.round().max(1.0) as u32, list.size().height.round().max(1.0) as u32)))
    }

    fn blend_parts<T>(
        &mut self,
        parts: &[(DisplayList, u32)],
        total: u32,
        size: (u32, u32),
        resolve: Resolve,
        finish: impl FnOnce(&mut GpuLane, wgpu::SubmissionIndex) -> Result<T, RenderError>,
    ) -> Result<T, RenderError> {
        let shared = self.lane_mut().shared();
        let _queue = shared.lock_queue();
        let finished =
            self.blend_batches(parts, total, size, resolve).and_then(|submission| finish(self.lane_mut(), submission));
        self.end_lane_frame();
        if finished.is_err() {
            self.invalidate_prefix_cache();
        }
        finished
    }

    fn blend_batches(
        &mut self,
        parts: &[(DisplayList, u32)],
        total: u32,
        (width, height): (u32, u32),
        resolve: Resolve,
    ) -> Result<wgpu::SubmissionIndex, RenderError> {
        let batch_limit = if u64::from(width) * u64::from(height) > 2_500_000 { 8 } else { BATCH };
        let repeated = (parts.len() > 1).then(|| repeated_filter_layers(parts));
        if self.layer_caching
            && let Some(repeated) = &repeated
        {
            self.atlas_batch = self.build_filter_atlas(parts, repeated)?;
        }
        let lane = self.lane_mut();
        let textures: Vec<_> =
            (0..parts.len().min(batch_limit)).map(|_| lane.shared_texture((width, height))).collect();
        let batches = parts.len().div_ceil(batch_limit);
        let mut resolved = None;
        self.blend_cacheable = repeated;
        let outcome = (|| -> Result<wgpu::SubmissionIndex, RenderError> {
            for (index, chunk) in parts.chunks(batch_limit).enumerate() {
                let frames = &textures[..chunk.len()];
                let mut surfaces = Vec::with_capacity(chunk.len());
                let mut drawn = Ok(());
                for (local_i, ((list, _), texture)) in chunk.iter().zip(frames).enumerate() {
                    let subframe_idx = index * batch_limit + local_i;
                    let lane = self.lane_mut();
                    if index > 0 {
                        lane.recycle(texture);
                    }
                    let Some(target) = lane.texture_surface(texture) else {
                        drawn = Err(RenderError::Surface { width, height });
                        break;
                    };
                    self.current_subframe = Some((subframe_idx, list.items().as_ptr() as usize));
                    let res = self.draw_list_on(list, true, Some(target));
                    self.current_subframe = None;
                    match res {
                        Ok(surface) => surfaces.push(surface),
                        Err(error) => {
                            drawn = Err(error);
                            break;
                        }
                    }
                }
                let lane = self.lane_mut();
                let handed_back = lane.hand_back_all(&mut surfaces);
                drop(surfaces);
                drawn?;
                if !handed_back {
                    return Err(RenderError::Readback { width, height });
                }
                let weights: Vec<u32> = chunk.iter().map(|(_, weight)| *weight).collect();
                let batch = Batch {
                    frames,
                    weights: &weights,
                    total: total.max(1),
                    first: index == 0,
                    resolve: (index + 1 == batches).then_some(resolve),
                };
                resolved = lane.blend(&batch).map_err(|message| RenderError::GpuRenderer { message })?;
            }
            resolved.ok_or(RenderError::Readback { width, height })
        })();
        self.current_subframe = None;
        self.blend_cacheable = None;
        self.atlas_batch = None;
        outcome
    }

    #[cfg(target_os = "macos")]
    pub fn paint_into_io_surface(
        &mut self,
        list: &DisplayList,
        io_surface: &objc2_io_surface::IOSurfaceRef,
    ) -> Result<(), RenderError> {
        let width = list.size().width.round().max(1.0) as i32;
        let height = list.size().height.round().max(1.0) as i32;
        let Some(lane) = self.lane.as_mut() else {
            return Err(RenderError::GpuRenderer { message: "a CPU painter cannot draw into an IOSurface".to_owned() });
        };
        let (target, _texture) = lane
            .io_surface_target(io_surface, (width, height), None)
            .ok_or(RenderError::Surface { width: width as u32, height: height as u32 })?;
        let finished = self.draw_list_on(list, true, Some(target)).map(|_surface| self.lane_mut().finish_on_gpu());
        self.end_lane_frame();
        if !finished? {
            self.invalidate_prefix_cache();
            return Err(RenderError::Readback { width: width as u32, height: height as u32 });
        }
        Ok(())
    }

    pub fn paint_yuv(&mut self, list: &DisplayList, planar: bool, out: &mut [u8]) -> Result<bool, RenderError> {
        let width = list.size().width.round().max(1.0) as u32;
        let height = list.size().height.round().max(1.0) as u32;
        let Some(lane) = self.lane.as_mut().filter(|_| gpu_yuv::fits(width, height)) else {
            return Ok(false);
        };
        let failed = RenderError::Readback { width, height };
        if out.len() as u64 != u64::from(width) * u64::from(height) * 3 / 2 {
            return Err(failed);
        }
        let shared = lane.shared();
        let _queue = shared.lock_queue();
        let texture = lane.shared_texture((width, height));
        let target = lane.texture_surface(&texture).ok_or(RenderError::Surface { width, height })?;
        let converted = self.draw_list_on(list, true, Some(target)).and_then(|mut surface| {
            let lane = self.lane_mut();
            if !lane.hand_back(&mut surface) {
                return Err(RenderError::Readback { width, height });
            }
            drop(surface);
            lane.read_yuv(&texture, planar, out).map_err(|message| RenderError::GpuRenderer { message })
        });
        self.end_lane_frame();
        if converted.is_err() {
            self.invalidate_prefix_cache();
        }
        converted.map(|()| true)
    }

    fn lane_mut(&mut self) -> &mut GpuLane {
        self.lane.as_mut().expect("a GPU painter's lane")
    }

    // why: a resolved Lottie or shader picture keeps its Arc<Pixels>, so its Skia image is cached only within one lane frame.
    fn load_pixels(&mut self, list: &DisplayList) -> Result<(), RenderError> {
        self.resident.clear();
        let texture_source = self.texture_source.as_ref();
        let skia_source = self.skia_image_source.as_ref();
        let lane = &mut self.lane;
        let resident = &mut self.resident;
        let skia_resident = &mut self.skia_resident;
        let mut seen_skia = HashSet::default();
        let mut failure = None;
        list.visit(&mut |item| {
            let DisplayItem::Image(image) = item else {
                return;
            };
            let Some(pixels) = &image.pixels else {
                return;
            };
            let key = pixels_key(pixels);
            if failure.is_some() || resident.contains_key(&key) {
                return;
            }
            if skia_resident
                .get(&key)
                .is_some_and(|(held, _)| held.upgrade().is_some_and(|held| Arc::ptr_eq(&held, pixels)))
            {
                seen_skia.insert(key);
                return;
            }
            skia_resident.remove(&key);
            if let (Some(lane), Some(source)) = (lane.as_mut(), skia_source) {
                let mut ctx = SkiaImageContext { lane };
                match source.image(pixels, &mut ctx) {
                    Some(Ok(img)) => {
                        skia_resident.insert(key, (Arc::downgrade(pixels), img));
                        seen_skia.insert(key);
                        return;
                    }
                    Some(Err(message)) => {
                        failure = Some(RenderError::Shader { message });
                        return;
                    }
                    None => {}
                }
            }
            match lane.as_ref().zip(texture_source).and_then(|(lane, source)| source.texture(pixels, lane.shared())) {
                Some(Ok(texture)) => {
                    resident.insert(key, texture);
                }
                Some(Err(message)) => failure = Some(RenderError::GpuRenderer { message }),
                None => {
                    if let Err(message) = pixels.rgba.load() {
                        failure =
                            Some(RenderError::ImageDecode { key: image.key.to_string(), message: message.to_owned() });
                    }
                }
            }
        });
        skia_resident.retain(|key, _| seen_skia.contains(key));
        failure.map_or(Ok(()), Err)
    }

    // why: every exit of a composition frame, failed or not, must let go of the textures it borrowed.
    fn end_lane_frame(&mut self) {
        self.skia_resident.clear();
        self.resident.clear();
        if let Some(lane) = &mut self.lane {
            lane.flush_unflushed();
            lane.end_frame();
            lane.release_held();
        }
    }

    fn paint_as(&mut self, list: &DisplayList, out: &mut [u8], alpha: AlphaType) -> Result<(), RenderError> {
        let (width, height) = frame_bytes(list, out)?;
        let _queue = self.lane.as_ref().map(|lane| lane.shared().lock_queue());
        let read = self.draw_list(list, alpha == AlphaType::Premul).map(|mut surface| {
            let info = ImageInfo::new((width, height), ColorType::RGBA8888, alpha, None);
            let read = surface.read_pixels(&info, out, (width * 4) as usize, (0, 0));
            self.surface = Some(surface);
            read
        });
        self.end_lane_frame();
        if !read? {
            self.invalidate_prefix_cache();
            return Err(RenderError::Readback { width: width as u32, height: height as u32 });
        }
        Ok(())
    }

    fn draw_list(&mut self, list: &DisplayList, alpha_premul: bool) -> Result<Surface, RenderError> {
        self.draw_list_on(list, alpha_premul, None)
    }

    fn draw_list_on(
        &mut self,
        list: &DisplayList,
        alpha_premul: bool,
        target: Option<Surface>,
    ) -> Result<Surface, RenderError> {
        let width = list.size().width.round().max(1.0) as i32;
        let height = list.size().height.round().max(1.0) as i32;
        let version = list.fonts();
        let registered = self.registry.version();
        if version > registered {
            return Err(RenderError::Fonts { version, registered });
        }
        if self.fonts.sync(&self.registry, version) {
            self.paragraphs.clear();
            self.svg_doms.clear();
        }
        self.load_pixels(list)?;
        self.pixel_ratio = list.pixel_ratio();
        self.font_version = version;
        let mut surface = match target.or_else(|| self.surface.take().filter(|_| self.surface_size == (width, height)))
        {
            Some(surface) => surface,
            _ => {
                self.surface_size = (width, height);
                let made = match &mut self.lane {
                    Some(lane) => lane.surface((width, height)),
                    None => raster_n32_premul((width, height)),
                };
                made.ok_or(RenderError::Surface { width: width as u32, height: height as u32 })?
            }
        };
        self.backdrops.clear();

        let pixel_ratio_bits = list.pixel_ratio().to_bits();
        let background = list.background();
        let items = list.items();

        let cached_hit = self.prefix_cache.as_ref().is_some_and(|cached| {
            let key = &cached.key;
            key.width == width
                && key.height == height
                && key.alpha_premul == alpha_premul
                && key.background == background
                && key.pixel_ratio_bits == pixel_ratio_bits
                && key.font_version == version
                && items.len() >= key.prefix_len
                && items[..key.prefix_len].iter().zip(cached.items.iter()).all(|(a, b)| display_item_eq(a, b))
        });
        let cached = if cached_hit {
            self.prefix_cache.take()
        } else {
            self.prefix_cache = None;
            None
        };
        let start_from = cached.as_ref().map_or(0, |c| c.key.prefix_len);
        let prev_prefix = self
            .prev_list
            .as_ref()
            .filter(|prev| {
                prev.width == width
                    && prev.height == height
                    && prev.alpha_premul == alpha_premul
                    && prev.background == background
                    && prev.pixel_ratio_bits == pixel_ratio_bits
                    && prev.font_version == version
                    && match &cached {
                        Some(cached) => {
                            prev.items.len() >= start_from
                                && prev.items[..start_from]
                                    .iter()
                                    .zip(cached.items.iter())
                                    .all(|(a, b)| display_item_eq(a, b))
                        }
                        None => true,
                    }
            })
            .map(|prev| common_balanced_prefix_from(start_from, &prev.items, items))
            .unwrap_or(start_from);
        let new_snapshot_len = (prev_prefix >= MIN_PREFIX_LEN && prev_prefix < items.len() && prev_prefix > start_from)
            .then_some(prev_prefix);

        let mut new_snapshot: Option<(usize, Image, usize)> = None;
        let mut hit_count_inc = 0usize;
        let drawn = (|| -> Result<(), RenderError> {
            let mut paint_from = 0usize;
            let mut prefix_skipped_base = 0usize;
            if let Some(cached) = &cached {
                let mut src_paint = SkPaint::default();
                src_paint.set_blend_mode(BlendMode::Src);
                surface.canvas().draw_image(&cached.image, (0.0, 0.0), Some(&src_paint));
                self.skipped += cached.skipped;
                prefix_skipped_base = cached.skipped;
                paint_from = cached.key.prefix_len;
                hit_count_inc = 1;
            } else if let Some((fill_color, skip, push_save)) = leading_opaque_fill(items, width, height) {
                surface.canvas().clear(Color4f::from(rgba_color(fill_color)));
                if push_save {
                    surface.canvas().save();
                }
                paint_from = skip;
            } else {
                surface.canvas().clear(Color4f::from(rgba_color(background)));
            }
            if let Some(snapshot_len) = new_snapshot_len {
                let skipped_before = self.skipped;
                self.draw_items(surface.canvas(), &items[paint_from..snapshot_len])?;
                let total_prefix_skipped = prefix_skipped_base + (self.skipped - skipped_before);
                let image = surface.image_snapshot();
                new_snapshot = Some((snapshot_len, image, total_prefix_skipped));
                paint_from = snapshot_len;
            }
            self.draw_items(surface.canvas(), &items[paint_from..])
        })();
        if let Err(error) = drawn {
            self.backdrops.clear();
            self.prev_list = None;
            return Err(error);
        }
        self.prefix_hits += hit_count_inc;
        if let Some((prefix_len, image, skipped)) = new_snapshot {
            let prefix_items = list.shared_items();
            self.prefix_cache = Some(PrefixSnapshot {
                key: PrefixKey {
                    width,
                    height,
                    alpha_premul,
                    background,
                    pixel_ratio_bits,
                    font_version: version,
                    prefix_len,
                },
                items: prefix_items,
                image,
                skipped,
            });
            self.prefix_snapshots += 1;
        } else if let Some(cached) = cached {
            self.prefix_cache = Some(cached);
        }
        self.prev_list = Some(PrevDisplayList {
            width,
            height,
            alpha_premul,
            background,
            pixel_ratio_bits,
            font_version: version,
            items: list.shared_items(),
        });
        Ok(surface)
    }

    fn draw_fill(&mut self, canvas: &Canvas, rect: SceneRect, radii: Option<scene::Radii>, fill: &Fill) {
        if matches!(fill, Fill::Solid(color) if color.is_transparent()) {
            return;
        }
        let Some(paint) = fill_paint(fill) else {
            self.skipped += 1;
            return;
        };
        match radii {
            Some(radii) => canvas.draw_rrect(sk_rrect(rect, radii), &paint),
            None => canvas.draw_rect(sk_rect(rect), &paint),
        };
    }

    fn draw_fill_path(&mut self, canvas: &Canvas, shape: &scene::ClipShape, fill: &Fill) {
        if matches!(fill, Fill::Solid(color) if color.is_transparent()) {
            return;
        }
        let Some(mut paint) = fill_paint(fill) else {
            self.skipped += 1;
            return;
        };
        paint.set_anti_alias(shape.anti_alias);
        canvas.draw_path(&shape_path(shape), &paint);
    }

    fn draw_items(&mut self, canvas: &Canvas, items: &[DisplayItem]) -> Result<(), RenderError> {
        let mut rest = items;
        while let Some((item, after)) = rest.split_first() {
            rest = after;
            match item {
                DisplayItem::SaveLayerShader { item } => {
                    let end = layer_end(after).ok_or_else(|| RenderError::shader("a shader layer is never closed"))?;
                    self.draw_shader_layer(canvas, item, &after[..end])?;
                    rest = &after[end + 1..];
                }
                DisplayItem::ShaderBackdrop { item } => self.push_backdrop(canvas, item)?,
                DisplayItem::ShaderFill { item, radii } => self.draw_shader_fill(canvas, item, *radii)?,
                DisplayItem::RestoreLayer => return Err(RenderError::shader("a RestoreLayer closes no shader layer")),
                DisplayItem::Save => {
                    canvas.save();
                }
                DisplayItem::Restore => {
                    canvas.restore();
                }
                DisplayItem::Translate { x, y } => {
                    canvas.translate((*x, *y));
                }
                DisplayItem::Concat(matrix) => match matrix.affine() {
                    Some(affine) => {
                        let matrix = SkMatrix::new_all(
                            affine.scale_x,
                            affine.skew_x,
                            affine.trans_x,
                            affine.skew_y,
                            affine.scale_y,
                            affine.trans_y,
                            0.0,
                            0.0,
                            1.0,
                        );
                        canvas.concat(&matrix);
                    }
                    None => {
                        canvas.concat_44(&M44::col_major(&matrix.0));
                    }
                },
                DisplayItem::ClipRect(rect) => {
                    canvas.clip_rect(sk_rect(*rect), ClipOp::Intersect, true);
                }
                DisplayItem::ClipRRect { rect, radii } => {
                    clip_rrect(canvas, *rect, *radii);
                }
                DisplayItem::SaveLayerAlpha { alpha } => {
                    let alpha = alpha.clamp(0.0, 1.0);
                    if let Some(used) = self.alpha_cached_layer(canvas, alpha, after)? {
                        rest = &after[used..];
                    } else if alpha >= 1.0 {
                        canvas.save();
                    } else {
                        canvas.save_layer_alpha_f(self.bounded(canvas, &[], rest), alpha);
                    }
                }
                DisplayItem::SaveLayerFilter { filters } => match filter_chain(filters, None) {
                    Some(_) if let Some(end) = self.cached_layer(canvas, 1.0, filters, after)? => {
                        rest = &after[end + 1..];
                    }
                    Some(filter) => {
                        let mut paint = SkPaint::default();
                        paint.set_image_filter(filter);
                        let bounds = self.bounded(canvas, filters, rest);
                        save_layer(canvas, &paint, bounds);
                        if let Some(end) = bounds::restore_of(after) {
                            let inner = unwrap_redundant_normal_layer(&after[..end]);
                            self.draw_isolated_layer_content(canvas, inner)?;
                            canvas.restore();
                            rest = &after[end + 1..];
                        }
                    }
                    None => {
                        canvas.save();
                    }
                },
                DisplayItem::FillRect { rect, paint } => self.draw_fill(canvas, *rect, None, paint),
                DisplayItem::FillRRect { rect, radii, paint } => self.draw_fill(canvas, *rect, Some(*radii), paint),
                DisplayItem::StrokeRRect { rect, radii, stroke } => stroke_rrect(canvas, *rect, *radii, stroke),
                DisplayItem::BoxShadow(shadow) => self.draw_shadow(canvas, shadow),
                DisplayItem::Text(text) => self.draw_text(canvas, text),
                DisplayItem::Image(image) => self.draw_image(canvas, image),
                DisplayItem::SaveLayerBlend { alpha, blend } => {
                    let mut paint = SkPaint::default();
                    paint.set_alpha_f(alpha.clamp(0.0, 1.0));
                    match blend {
                        LayerBlend::Css(nsh_core::BlendMode::PlusDarker) => {
                            paint.set_blender(self.plus_darker.clone());
                        }
                        blend => {
                            paint.set_blend_mode(sk_blend(*blend));
                        }
                    }
                    // why: DstIn erases what is below wherever the layer is empty, so a matte must cover the whole clip.
                    let straight = canvas.local_to_device_as_3x3().is_scale_translate();
                    let bounds = (*blend == LayerBlend::Css(nsh_core::BlendMode::Normal)
                        || (straight && bounds::keeps_what_is_below(*blend)))
                    .then(|| self.bounded(canvas, &[], rest))
                    .flatten();
                    save_layer(canvas, &paint, bounds);
                }
                DisplayItem::BackdropFilter { filters, alpha } => draw_backdrop(canvas, filters, *alpha),
                DisplayItem::ClipPath { shape } => {
                    canvas.clip_path(&shape_path(shape), ClipOp::Intersect, shape.anti_alias);
                }
                DisplayItem::FillPath { shape, paint } => self.draw_fill_path(canvas, shape, paint),
                DisplayItem::Canvas(canvas_item) => canvas::draw_canvas(self, canvas, canvas_item),
            }
        }
        Ok(())
    }

    fn alpha_cached_layer(
        &mut self,
        canvas: &Canvas,
        alpha: f32,
        after: &[DisplayItem],
    ) -> Result<Option<usize>, RenderError> {
        let Some((DisplayItem::SaveLayerFilter { filters }, inner)) = after.split_first() else {
            return Ok(None);
        };
        let Some(end) = bounds::restore_of(inner) else {
            return Ok(None);
        };
        if !matches!(inner.get(end + 1), Some(DisplayItem::Restore)) {
            return Ok(None);
        }
        Ok(self.cached_layer(canvas, alpha, filters, inner)?.map(|end| end + 3))
    }

    fn cached_layer(
        &mut self,
        canvas: &Canvas,
        alpha: f32,
        filters: &[LayerFilter],
        after: &[DisplayItem],
    ) -> Result<Option<usize>, RenderError> {
        if !self.layer_caching || self.in_cached_layer || !bounds::has_spatial_filter(filters) {
            return Ok(None);
        }
        if let Some((subframe_idx, base_ptr)) = self.current_subframe
            && let Some(batch) = &self.atlas_batch
        {
            let offset_bytes = (after.as_ptr() as usize).wrapping_sub(base_ptr);
            let after_idx = offset_bytes / std::mem::size_of::<DisplayItem>();
            if let Some(tile) = batch.tiles.get(&(subframe_idx, after_idx)).cloned() {
                let matrix = canvas.local_to_device_as_3x3();
                let shift = (matrix.translate_x(), matrix.translate_y());
                self.skipped += tile.skipped;
                let mut paint = SkPaint::default();
                paint.set_alpha_f(alpha);
                let dst = SkRect::from_xywh(
                    shift.0.floor() + tile.dst_origin.0,
                    shift.1.floor() + tile.dst_origin.1,
                    tile.src.width(),
                    tile.src.height(),
                );
                canvas.save();
                canvas.reset_matrix();
                canvas.draw_image_rect_with_sampling_options(
                    &batch.image,
                    Some((&tile.src, skia_safe::canvas::SrcRectConstraint::Strict)),
                    dst,
                    SamplingOptions::new(FilterMode::Nearest, MipmapMode::None),
                    &paint,
                );
                canvas.restore();
                return Ok(Some(tile.end));
            }
        }
        let matrix = canvas.local_to_device_as_3x3();
        let (scale, shift) = ((matrix.scale_x(), matrix.scale_y()), (matrix.translate_x(), matrix.translate_y()));
        if !matrix.is_scale_translate()
            || !(scale.0 > 0.0 && scale.1 > 0.0)
            || !shift.0.is_finite()
            || !shift.1.is_finite()
        {
            return Ok(None);
        }
        let Some(end) = bounds::restore_of(after) else {
            return Ok(None);
        };
        let content = &after[..end];
        if content.iter().any(|item| matches!(item, DisplayItem::Image(image) if image.pixels.is_some())) {
            return Ok(None);
        }
        let Some(extent) = bounds::filtered_extent(filters, content, scale) else {
            return Ok(None);
        };
        let soft = soft_filters(filters, scale.0.min(scale.1));
        let phase = if soft { (0.0, 0.0) } else { (shift.0 - shift.0.floor(), shift.1 - shift.1.floor()) };
        let origin = ((extent[0] + phase.0).floor(), (extent[1] + phase.1).floor());
        let size = ((extent[2] + phase.0).ceil() - origin.0, (extent[3] + phase.1).ceil() - origin.1);
        let side = 1.0..=layer_cache::MAX_SIDE as f32;
        if !side.contains(&size.0) || !side.contains(&size.1) {
            return Ok(None);
        }
        if let Some(cacheable) = &self.blend_cacheable
            && !cacheable.contains(&filter_layer_hash(filters, content))
        {
            let clip = SkRect::from_xywh(shift.0.floor() + origin.0, shift.1.floor() + origin.1, size.0, size.1);
            let mut paint = SkPaint::default();
            paint.set_alpha_f(alpha);
            paint.set_image_filter(filter_chain(filters, None));
            canvas.save();
            canvas.reset_matrix();
            canvas.clip_rect(clip, ClipOp::Intersect, false);
            canvas.concat(&matrix);
            canvas.save_layer(&SaveLayerRec::default().paint(&paint));
            let inner = unwrap_redundant_normal_layer(content);
            let drawn = self.draw_isolated_layer_content(canvas, inner);
            canvas.restore();
            canvas.restore();
            drawn?;
            return Ok(Some(end));
        }
        let placement = Placement {
            scale: (scale.0.to_bits(), scale.1.to_bits()),
            phase: (phase.0.to_bits(), phase.1.to_bits()),
            font_version: self.font_version,
            pixel_ratio: self.pixel_ratio.to_bits(),
        };
        let found = self.layers.get(placement, filters, content, display_item_eq).cloned();
        let cached = match found {
            Some(cached) => cached,
            None => {
                let made = self.render_layer(filters, content, scale, phase, origin, size)?;
                self.layers.insert(placement, filters, content, made).clone()
            }
        };
        self.skipped += cached.skipped;
        let (x, y) = if soft { shift } else { (shift.0.floor(), shift.1.floor()) };
        let sampling = if soft {
            SamplingOptions::new(FilterMode::Linear, MipmapMode::None)
        } else {
            SamplingOptions::new(FilterMode::Nearest, MipmapMode::None)
        };
        let mut paint = SkPaint::default();
        paint.set_alpha_f(alpha);
        canvas.save();
        canvas.reset_matrix();
        let at = (x + cached.origin.0, y + cached.origin.1);
        canvas.draw_image_with_sampling_options(&cached.image, at, sampling, Some(&paint));
        canvas.restore();
        Ok(Some(end))
    }

    fn draw_isolated_layer_content(&mut self, canvas: &Canvas, content: &[DisplayItem]) -> Result<(), RenderError> {
        if let Some((before, alpha, rect, fill)) = split_trailing_fill_matte(content) {
            let contained = bounds::content_span(before).is_some_and(|span| {
                span[0] >= rect.x + 1.0
                    && span[1] >= rect.y + 1.0
                    && span[2] <= rect.x + rect.width - 1.0
                    && span[3] <= rect.y + rect.height - 1.0
            });
            let aligned = rect_on_device_pixels(&canvas.local_to_device_as_3x3(), rect);
            if contained || aligned {
                self.draw_items(canvas, before)?;
                let alpha = alpha.clamp(0.0, 1.0);
                if alpha <= 0.0 || matches!(fill, Fill::Solid(color) if color.is_transparent()) {
                    canvas.clear(Color::TRANSPARENT);
                } else if let Some(mut paint) = fill_paint(fill) {
                    paint.set_blend_mode(BlendMode::DstIn);
                    if alpha < 1.0 {
                        paint.set_alpha_f(paint.alpha_f() * alpha);
                    }
                    canvas.draw_rect(sk_rect(rect), &paint);
                    if !contained {
                        canvas.save();
                        canvas.clip_rect(sk_rect(rect), ClipOp::Difference, false);
                        let mut clear_paint = SkPaint::default();
                        clear_paint.set_blend_mode(BlendMode::Clear);
                        canvas.draw_paint(&clear_paint);
                        canvas.restore();
                    }
                } else {
                    self.skipped += 1;
                    canvas.clear(Color::TRANSPARENT);
                }
                return Ok(());
            }
        }
        self.draw_items(canvas, content)
    }

    fn build_filter_atlas(
        &mut self,
        parts: &[(DisplayList, u32)],
        repeated: &HashSet<u64>,
    ) -> Result<Option<AtlasBatch>, RenderError> {
        struct Pending<'a> {
            subframe: usize,
            after_idx: usize,
            end: usize,
            filters: &'a [LayerFilter],
            content: &'a [DisplayItem],
            scale: (f32, f32),
            phase: (f32, f32),
            origin: (f32, f32),
            w: u32,
            h: u32,
            atlas_x: u32,
            atlas_y: u32,
            pixel_ratio: f32,
            font_version: u32,
        }

        type ScaleShift = (f32, f32, f32, f32);
        let max_atlas = self.lane_mut().max_filter_atlas_side();
        let max_tile = 1536u32.min(max_atlas);
        let mut pending: Vec<Pending<'_>> = Vec::new();
        for (subframe, (list, _)) in parts.iter().enumerate() {
            let items = list.items();
            let mut stack: Vec<(Option<ScaleShift>, usize)> = Vec::new();
            let mut cur: Option<ScaleShift> = Some((1.0, 1.0, 0.0, 0.0));
            let mut clip_depth = 0usize;
            let mut idx = 0usize;
            while idx < items.len() {
                match &items[idx] {
                    DisplayItem::Save
                    | DisplayItem::SaveLayerAlpha { .. }
                    | DisplayItem::SaveLayerBlend { .. }
                    | DisplayItem::BackdropFilter { .. } => {
                        stack.push((cur, clip_depth));
                    }
                    DisplayItem::Restore => {
                        if let Some((saved_cur, saved_clip)) = stack.pop() {
                            cur = saved_cur;
                            clip_depth = saved_clip;
                        }
                    }
                    DisplayItem::Translate { x, y } => {
                        cur = cur.map(|(sx, sy, tx, ty)| (sx, sy, tx + sx * *x, ty + sy * *y));
                    }
                    DisplayItem::Concat(m) => {
                        cur = match (cur, m.affine()) {
                            (Some((sx, sy, tx, ty)), Some(a)) if a.skew_x == 0.0 && a.skew_y == 0.0 => {
                                Some((sx * a.scale_x, sy * a.scale_y, tx + sx * a.trans_x, ty + sy * a.trans_y))
                            }
                            _ => None,
                        };
                    }
                    DisplayItem::ClipRect(_) | DisplayItem::ClipRRect { .. } | DisplayItem::ClipPath { .. } => {
                        clip_depth += 1;
                    }
                    DisplayItem::SaveLayerShader { .. } => {
                        if let Some(end) = layer_end(&items[idx + 1..]) {
                            idx += end + 2;
                            continue;
                        }
                        break;
                    }
                    DisplayItem::SaveLayerFilter { filters } => {
                        let after = &items[idx + 1..];
                        if let Some(end) = bounds::restore_of(after) {
                            let content = &after[..end];
                            if clip_depth == 0
                                && let Some((sx, sy, tx, ty)) = cur
                                && sx > 0.0
                                && sy > 0.0
                                && sx.is_finite()
                                && sy.is_finite()
                                && tx.is_finite()
                                && ty.is_finite()
                                && gpu_filter::supported_filters(filters, (sx, sy))
                                && !repeated.contains(&filter_layer_hash(filters, content))
                                && !content.iter().any(|item| {
                                    matches!(
                                        item,
                                        DisplayItem::Image(im) if im.pixels.is_some()
                                    ) || matches!(
                                        item,
                                        DisplayItem::ShaderFill { .. }
                                            | DisplayItem::ShaderBackdrop { .. }
                                            | DisplayItem::SaveLayerShader { .. }
                                            | DisplayItem::BackdropFilter { .. }
                                    )
                                })
                                && let Some(extent) = bounds::filtered_extent(filters, content, (sx, sy))
                            {
                                let phase = (tx - tx.floor(), ty - ty.floor());
                                let origin = ((extent[0] + phase.0).floor(), (extent[1] + phase.1).floor());
                                let w = ((extent[2] + phase.0).ceil() - origin.0) as u32;
                                let h = ((extent[3] + phase.1).ceil() - origin.1) as u32;
                                if (1..=max_tile).contains(&w) && (1..=max_tile).contains(&h) {
                                    pending.push(Pending {
                                        subframe,
                                        after_idx: idx + 1,
                                        end,
                                        filters,
                                        content,
                                        scale: (sx, sy),
                                        phase,
                                        origin,
                                        w,
                                        h,
                                        atlas_x: 0,
                                        atlas_y: 0,
                                        pixel_ratio: list.pixel_ratio(),
                                        font_version: list.fonts(),
                                    });
                                }
                            }
                            idx += end + 2;
                            continue;
                        }
                        break;
                    }
                    _ => {}
                }
                idx += 1;
            }
        }
        if pending.is_empty() {
            return Ok(None);
        }

        let sizes: Vec<(u32, u32)> = pending.iter().map(|p| (p.w, p.h)).collect();
        let (placed, used_w, used_h) = pack_atlas_shelves(&sizes, max_atlas, max_atlas);
        let mut packed: Vec<usize> = Vec::with_capacity(placed.len());
        for (i, ax, ay) in placed {
            pending[i].atlas_x = ax;
            pending[i].atlas_y = ay;
            packed.push(i);
        }
        if packed.is_empty() || used_w == 0 || used_h == 0 {
            return Ok(None);
        }

        let src_tex = self.lane_mut().prepare_filter_atlas((used_w, used_h));
        let Some(mut surface) = self.lane_mut().texture_surface(&src_tex) else {
            return Ok(None);
        };
        surface.canvas().clear(Color::TRANSPARENT);
        let mut placements: HashMap<(usize, usize), AtlasTilePlacement> = HashMap::default();
        let mut filter_tiles: Vec<FilterTile> = Vec::with_capacity(packed.len());
        let saved_ratio = self.pixel_ratio;
        let saved_font_ver = self.font_version;
        self.in_cached_layer = true;
        let drawn = (|| -> Result<(), RenderError> {
            for &i in &packed {
                let p = &pending[i];
                let registered = self.registry.version();
                if p.font_version > registered {
                    return Err(RenderError::Fonts { version: p.font_version, registered });
                }
                if self.fonts.sync(&self.registry, p.font_version) {
                    self.paragraphs.clear();
                    self.svg_doms.clear();
                }
                self.pixel_ratio = p.pixel_ratio;
                self.font_version = p.font_version;
                let skipped_before = self.skipped;
                let canvas = surface.canvas();
                let tile_rect = SkRect::from_xywh(p.atlas_x as f32, p.atlas_y as f32, p.w as f32, p.h as f32);
                canvas.save();
                canvas.clip_rect(tile_rect, ClipOp::Intersect, false);
                canvas
                    .translate((p.atlas_x as f32 + p.phase.0 - p.origin.0, p.atlas_y as f32 + p.phase.1 - p.origin.1));
                canvas.scale(p.scale);
                let inner = unwrap_redundant_normal_layer(p.content);
                self.draw_isolated_layer_content(canvas, inner)?;
                canvas.restore();
                let tile_skipped = self.skipped - skipped_before;
                self.skipped -= tile_skipped;
                placements.insert(
                    (p.subframe, p.after_idx),
                    AtlasTilePlacement { src: tile_rect, dst_origin: p.origin, skipped: tile_skipped, end: p.end },
                );
                filter_tiles.push(FilterTile {
                    x: p.atlas_x,
                    y: p.atlas_y,
                    w: p.w,
                    h: p.h,
                    scale: p.scale,
                    filters: p.filters.to_vec(),
                });
            }
            Ok(())
        })();
        self.in_cached_layer = false;
        self.pixel_ratio = saved_ratio;
        self.font_version = saved_font_ver;
        let handed = self.lane_mut().hand_back(&mut surface);
        drop(surface);
        drawn?;
        if !handed {
            return Ok(None);
        }
        let Some(out_tex) = self.lane_mut().run_filter_atlas(&filter_tiles) else {
            return Ok(None);
        };
        let Some(image) = self.lane_mut().texture_image(&out_tex, true) else {
            return Ok(None);
        };
        Ok(Some(AtlasBatch { image, tiles: placements }))
    }

    fn render_layer(
        &mut self,
        filters: &[LayerFilter],
        content: &[DisplayItem],
        scale: (f32, f32),
        phase: (f32, f32),
        origin: (f32, f32),
        size: (f32, f32),
    ) -> Result<Cached, RenderError> {
        let pixels = (size.0 as i32, size.1 as i32);
        let made = match &mut self.lane {
            Some(lane) => lane.surface(pixels),
            None => raster_n32_premul(pixels),
        };
        let mut surface = made.ok_or(RenderError::Surface { width: pixels.0 as u32, height: pixels.1 as u32 })?;
        let canvas = surface.canvas();
        canvas.clear(Color::TRANSPARENT);
        canvas.translate((phase.0 - origin.0, phase.1 - origin.1));
        canvas.scale(scale);
        let mut paint = SkPaint::default();
        paint.set_image_filter(filter_chain(filters, None));
        canvas.save_layer(&SaveLayerRec::default().paint(&paint));
        let skipped = self.skipped;
        self.in_cached_layer = true;
        let inner = unwrap_redundant_normal_layer(content);
        let drawn = self.draw_isolated_layer_content(canvas, inner);
        self.in_cached_layer = false;
        drawn?;
        canvas.restore();
        let skipped = self.skipped - skipped;
        self.skipped -= skipped;
        Ok(Cached { image: surface.image_snapshot(), origin, skipped })
    }

    fn draw_shader_fill(
        &mut self,
        canvas: &Canvas,
        item: &scene::ShaderItem,
        radii: scene::Radii,
    ) -> Result<(), RenderError> {
        let backdrop = self.take_backdrop(item);
        let (width, height) = picture_size(item);
        if width == 0 || height == 0 {
            return Ok(());
        }
        let frame = self.frame_of(item, None, None, backdrop.as_ref())?;
        canvas.save();
        clip_rrect(
            canvas,
            SceneRect::new(0.0, 0.0, item.size.width * item.scale, item.size.height * item.scale),
            radii,
        );
        let drawn = self.draw_frame(canvas, frame, item);
        canvas.restore();
        drawn
    }

    fn take_backdrop(&mut self, item: &scene::ShaderItem) -> Option<RenderedFrame> {
        match item.shader.inputs().contains(ShaderInput::Backdrop) {
            true => self.backdrops.pop(),
            false => None,
        }
    }

    fn push_backdrop(&mut self, canvas: &Canvas, item: &scene::ShaderItem) -> Result<(), RenderError> {
        let (width, height) = picture_size(item);
        let picture = self.snapshot(canvas, item, width, height)?;
        self.backdrops.push(picture);
        Ok(())
    }

    fn draw_shader_layer(
        &mut self,
        canvas: &Canvas,
        item: &scene::ShaderItem,
        content: &[DisplayItem],
    ) -> Result<(), RenderError> {
        let backdrop = self.take_backdrop(item);
        let (width, height) = picture_size(item);
        if width == 0 || height == 0 {
            return self.draw_items(canvas, content);
        }
        let offset = item.overflow * item.scale;
        let picture = self.picture(content, width, height, offset, item.clear, false)?;
        let from = match &item.from {
            Some(list) => Some(self.transition_from(list, width, height, offset, item.clear)?),
            None => None,
        };
        let frame = self.frame_of(item, Some(&picture), from.as_ref(), backdrop.as_ref())?;
        self.draw_frame(canvas, frame, item)
    }

    fn frame_of(
        &mut self,
        item: &scene::ShaderItem,
        content: Option<&RenderedFrame>,
        from: Option<&RenderedFrame>,
        backdrop: Option<&RenderedFrame>,
    ) -> Result<RenderedFrame, RenderError> {
        let gpu = self.gpu.as_ref().ok_or_else(|| RenderError::shader(NO_ADAPTER))?;
        let mut inputs: Vec<(ShaderInput, &RenderedFrame)> = Vec::new();
        for input in item.shader.inputs().iter() {
            let picture = match input {
                ShaderInput::Content | ShaderInput::To => content,
                ShaderInput::From => from,
                ShaderInput::Backdrop => backdrop,
                _ => None,
            };
            if let Some(picture) = picture {
                inputs.push((input, picture));
            }
        }
        let frame = gpu.render(item, &inputs, self.lane.is_some()).map_err(RenderError::shader)?;
        if matches!(frame, RenderedFrame::Pixels(_)) {
            self.shader_readbacks += 1;
        }
        Ok(frame)
    }

    // why: a transition's from list is recorded once when it starts, so its picture holds for every frame it runs.
    fn transition_from(
        &mut self,
        list: &Arc<DisplayList>,
        width: u32,
        height: u32,
        offset: f32,
        clear: scene::Rgba,
    ) -> Result<RenderedFrame, RenderError> {
        let size = (width, height);
        let held = self.from_pictures.iter().find(|held| {
            held.size == size
                && held.offset_bits == offset.to_bits()
                && held.clear == clear
                && (Arc::ptr_eq(&held.list, list) || display_list_eq(&held.list, list))
        });
        if let Some(held) = held {
            return Ok(held.frame.clone());
        }
        let frame = self.picture(list.items(), width, height, offset, clear, true)?;
        if self.from_pictures.len() >= FROM_PICTURES {
            self.from_pictures.remove(0);
        }
        let offset_bits = offset.to_bits();
        self.from_pictures.push(FromPicture { list: Arc::clone(list), size, offset_bits, clear, frame: frame.clone() });
        Ok(frame)
    }

    fn picture(
        &mut self,
        items: &[DisplayItem],
        width: u32,
        height: u32,
        offset: f32,
        clear: scene::Rgba,
        kept: bool,
    ) -> Result<RenderedFrame, RenderError> {
        let (w, h) = (width as i32, height as i32);
        let resident = self.lane.as_mut().map(|lane| {
            // why: a pooled texture is drawn over by the next frame, so a picture kept across frames needs its own.
            let texture = if kept { lane.new_texture((width, height)) } else { lane.shared_texture((width, height)) };
            lane.texture_surface(&texture).map(|surface| (texture, surface))
        });
        let (mut surface, texture) = match resident {
            Some(Some((texture, surface))) => (surface, Some(texture)),
            Some(None) => return Err(RenderError::Surface { width, height }),
            None => (raster_n32_premul((w, h)).ok_or(RenderError::Surface { width, height })?, None),
        };
        let drawn = {
            let canvas = surface.canvas();
            canvas.clear(Color4f::from(rgba_color(clear)));
            canvas.translate((offset, offset));
            self.draw_items(canvas, items)
        };
        drawn?;
        if let Some(texture) = texture {
            if !self.lane_mut().hand_back(&mut surface) {
                return Err(RenderError::Readback { width, height });
            }
            return Ok(RenderedFrame::GpuTexture { texture, width, height, premultiplied: true });
        }
        let info = ImageInfo::new((w, h), ColorType::RGBA8888, AlphaType::Premul, None);
        let mut pixels = vec![0u8; width as usize * height as usize * 4];
        self.shader_readbacks += 1;
        if !surface.read_pixels(&info, &mut pixels, width as usize * 4, (0, 0)) {
            return Err(RenderError::Readback { width, height });
        }
        Ok(RenderedFrame::Pixels(Picture { width, height, pixels }))
    }

    fn snapshot(
        &mut self,
        canvas: &Canvas,
        item: &scene::ShaderItem,
        width: u32,
        height: u32,
    ) -> Result<RenderedFrame, RenderError> {
        let offset = item.overflow * item.scale;
        let corner = canvas.local_to_device_as_3x3().map_point((-offset, -offset));
        let (x0, y0) = (corner.x.round() as i32, corner.y.round() as i32);
        let base = canvas.base_layer_size();
        let (left, top) = (x0.max(0), y0.max(0));
        let (right, bottom) = ((x0 + width as i32).min(base.width), (y0 + height as i32).min(base.height));
        if self.lane.is_some() {
            return self.snapshot_on_gpu(canvas, (x0, y0), IRect::new(left, top, right, bottom), (width, height));
        }
        let mut pixels = vec![0u8; width as usize * height as usize * 4];
        self.shader_readbacks += 1;
        if right > left && bottom > top {
            let (w, h) = ((right - left) as usize, (bottom - top) as usize);
            let mut part = vec![0u8; w * h * 4];
            let info = ImageInfo::new((w as i32, h as i32), ColorType::RGBA8888, AlphaType::Premul, None);
            if !canvas.read_pixels(&info, &mut part, w * 4, (left, top)) {
                return Err(RenderError::Readback { width: w as u32, height: h as u32 });
            }
            for row in 0..h {
                let to = (top - y0 + row as i32) as usize * width as usize * 4 + (left - x0) as usize * 4;
                pixels[to..to + w * 4].copy_from_slice(&part[row * w * 4..(row + 1) * w * 4]);
            }
        }
        Ok(RenderedFrame::Pixels(Picture { width, height, pixels }))
    }

    fn snapshot_on_gpu(
        &mut self,
        canvas: &Canvas,
        (x0, y0): (i32, i32),
        inside: IRect,
        (width, height): (u32, u32),
    ) -> Result<RenderedFrame, RenderError> {
        let failed = RenderError::Readback { width, height };
        let lane = self.lane_mut();
        let texture = lane.shared_texture((width, height));
        let mut target = lane.texture_surface(&texture).ok_or(RenderError::Surface { width, height })?;
        target.canvas().clear(Color::TRANSPARENT);
        if !inside.is_empty() {
            // SAFETY: the canvas belongs to a surface that outlives this call; the handle adds its own reference.
            let mut source = unsafe { canvas.surface() }.ok_or_else(|| failed.clone())?;
            let image = source.image_snapshot_with_bounds(inside).ok_or_else(|| failed.clone())?;
            let mut paint = SkPaint::default();
            paint.set_blend_mode(BlendMode::Src);
            target.canvas().draw_image(&image, ((inside.left - x0) as f32, (inside.top - y0) as f32), Some(&paint));
        }
        if !lane.hand_back(&mut target) {
            return Err(failed);
        }
        Ok(RenderedFrame::GpuTexture { texture, width, height, premultiplied: true })
    }

    fn draw_frame(
        &mut self,
        canvas: &Canvas,
        frame: RenderedFrame,
        item: &scene::ShaderItem,
    ) -> Result<(), RenderError> {
        let image = match frame {
            RenderedFrame::Pixels(picture) => {
                let info = ImageInfo::new(
                    (picture.width as i32, picture.height as i32),
                    ColorType::RGBA8888,
                    AlphaType::Premul,
                    None,
                );
                images::raster_from_data(&info, Data::new_copy(&picture.pixels), picture.width as usize * 4)
            }
            RenderedFrame::GpuTexture { texture, premultiplied, .. } => {
                self.lane.as_mut().and_then(|lane| lane.texture_image(&texture, premultiplied))
            }
        }
        .ok_or_else(|| RenderError::shader("the GPU's frame does not wrap as an image"))?;
        let overflow = item.overflow * item.scale;
        let dst = sk_rect(SceneRect::new(
            -overflow,
            -overflow,
            (item.size.width + 2.0 * item.overflow) * item.scale,
            (item.size.height + 2.0 * item.overflow) * item.scale,
        ));
        canvas.draw_image_rect_with_sampling_options(
            &image,
            None,
            dst,
            SamplingOptions::new(FilterMode::Linear, MipmapMode::None),
            &SkPaint::default(),
        );
        Ok(())
    }

    fn draw_text(&mut self, canvas: &Canvas, item: &TextItem) {
        let opacity = item.opacity.clamp(0.0, 1.0);
        if opacity <= 0.0 || item.text.text.is_empty() {
            return;
        }
        let scale = if item.scale > 0.0 { item.scale } else { 1.0 };
        let layout = item.layout.downcast::<SkiaTextLayout>();
        let wrap = layout.map(|layout| layout.wrap_width).unwrap_or_else(|| (item.size.width / scale).max(1.0));
        let mut spec = ParagraphSpec::from_attributed(&item.text);
        let override_color = item.color.map(|color| {
            (u32::from(color.r) << 24) | (u32::from(color.g) << 16) | (u32::from(color.b) << 8) | u32::from(color.a)
        });
        if let Some(color) = override_color {
            for run in &mut spec.runs {
                run.style.color = color;
            }
        }
        let paragraph = self.paragraph(&spec, wrap, override_color);
        canvas.save();
        if opacity < 1.0 {
            canvas.save_layer_alpha_f(None, opacity);
        }
        canvas.translate((item.origin.x, item.origin.y));
        canvas.scale((scale, scale));
        if item.center_y {
            let free = (item.size.height / scale - paragraph.height()).max(0.0);
            canvas.translate((0.0, free / 2.0));
        }
        if spec.no_wrap {
            let factor = align_fraction(spec.align, spec.rtl);
            if factor > 0.0 {
                let text_width =
                    layout.map(|layout| layout.text_width).unwrap_or_else(|| paragraph.max_intrinsic_width());
                canvas.translate(((item.size.width / scale - text_width).max(0.0) * factor, 0.0));
            }
        }
        draw_text_backgrounds(canvas, paragraph, &spec);
        paragraph.paint(canvas, (0.0, 0.0));
        if opacity < 1.0 {
            canvas.restore();
        }
        canvas.restore();
    }

    pub(crate) fn paragraph(&mut self, spec: &ParagraphSpec, wrap: f32, override_color: Option<u32>) -> &Paragraph {
        let mut hash = Fnv::new();
        spec.hash_into(&mut hash);
        hash.f32(wrap);
        match override_color {
            Some(color) => {
                hash.u8(1);
                hash.u32(color);
            }
            None => hash.u8(0),
        }
        let key = hash.finish();
        if self.paragraphs.contains_key(&key) {
            return self.paragraphs.get(&key).expect("checked above");
        }
        let mut paragraph = paragraph_from_spec(&self.fonts, spec);
        paragraph.layout(wrap);
        if self.paragraphs.len() >= PARAGRAPH_CACHE_LIMIT {
            self.paragraphs.clear();
        }
        self.paragraphs.insert(key, paragraph);
        self.paragraphs.get(&key).expect("just inserted")
    }

    fn draw_image(&mut self, canvas: &Canvas, item: &ImageItem) {
        if item.rect.width <= 0.0 || item.rect.height <= 0.0 || item.opacity <= 0.0 {
            return;
        }
        let resident = item.pixels.as_ref().and_then(|pixels| {
            let key = pixels_key(pixels);
            if let Some((held, image)) = self.skia_resident.get(&key)
                && held.upgrade().is_some_and(|held| Arc::ptr_eq(&held, pixels))
            {
                return Some(image.clone());
            }
            let texture = self.resident.get(&key)?;
            self.lane.as_mut()?.texture_image(texture, pixels.premultiplied)
        });
        let image = match (&item.pixels, resident.clone()) {
            (_, Some(image)) => image,
            (Some(pixels), None) => match pixel_image(pixels) {
                Some(image) => image,
                None => {
                    self.skipped += 1;
                    return;
                }
            },
            (None, None) => match self.image_asset(&item.key, item.data.as_deref()) {
                Ok(Asset::Svg(svg)) => {
                    self.draw_svg(canvas, item, &svg);
                    return;
                }
                Ok(Asset::Raster(image)) => image,
                Err(_error) => {
                    self.skipped += 1;
                    return;
                }
            },
        };
        let natural = item.natural_size.unwrap_or(scene::Size::new(image.width() as f32, image.height() as f32));
        let target = fitted(item, natural);
        let minified = target.width < image.width() as f32 || target.height < image.height() as f32;
        let (image, mipmap) = match (&item.pixels, &mut self.lane) {
            _ if resident.is_some() => (image, if minified { MipmapMode::Linear } else { MipmapMode::None }),
            (Some(pixels), Some(lane)) => match lane.texture(pixels, minified, || Some(image)) {
                Some(texture) => (texture, if minified { MipmapMode::Linear } else { MipmapMode::None }),
                None => {
                    self.skipped += 1;
                    return;
                }
            },
            _ => match (item.pixels.is_some() && minified).then(|| image.with_default_mipmaps()).flatten() {
                Some(mipped) => (mipped, MipmapMode::Linear),
                None => (image, MipmapMode::None),
            },
        };
        canvas.save();
        clip_rrect(canvas, item.rect, item.radii);
        let mut paint = SkPaint::default();
        paint.set_anti_alias(true);
        paint.set_alpha_f(item.opacity.clamp(0.0, 1.0));
        if let Some(tint) = item.tint
            && let Some(filter) = color_filters::blend(rgba_color(tint), BlendMode::SrcIn)
        {
            paint.set_color_filter(filter);
        }
        if item.blur > 0.01 {
            paint.set_image_filter(image_filters::blur((item.blur, item.blur), None, None, None));
        }
        canvas.draw_image_rect_with_sampling_options(
            &image,
            None,
            sk_rect(target),
            SamplingOptions::new(FilterMode::Linear, mipmap),
            &paint,
        );
        canvas.restore();
    }

    fn draw_svg(&mut self, canvas: &Canvas, item: &ImageItem, svg: &SvgImage) {
        let natural =
            item.natural_size.unwrap_or(scene::Size::new(svg.width * self.pixel_ratio, svg.height * self.pixel_ratio));
        let target = fitted(item, natural);
        let base = SkMatrix::new_all(
            target.width / svg.width,
            0.0,
            target.x,
            0.0,
            target.height / svg.height,
            target.y,
            0.0,
            0.0,
            1.0,
        );
        let root = canvas.local_to_device_as_3x3();
        canvas.save();
        clip_rrect(canvas, item.rect, item.radii);
        let mut paint = SkPaint::default();
        paint.set_alpha_f(item.opacity.clamp(0.0, 1.0));
        if let Some(tint) = item.tint
            && let Some(filter) = color_filters::blend(rgba_color(tint), BlendMode::SrcIn)
        {
            paint.set_color_filter(filter);
        }
        if item.blur > 0.01 {
            paint.set_image_filter(image_filters::blur((item.blur, item.blur), None, None, None));
        }
        let layered = item.opacity < 1.0 || item.tint.is_some() || item.blur > 0.01;
        if layered {
            save_layer(canvas, &paint, None);
        }
        canvas::draw_svg_content(self, canvas, svg, root, base, self.pixel_ratio);
        if layered {
            canvas.restore();
        }
        canvas.restore();
    }

    pub(crate) fn svg_dom(&mut self, bytes: &Arc<[u8]>, width: f32, height: f32) -> Option<skia_safe::svg::Dom> {
        let key = (Arc::as_ptr(bytes) as *const u8 as usize, self.font_version);
        if let Some((held, dom)) = self.svg_doms.get(&key)
            && held.upgrade().is_some_and(|alive| Arc::ptr_eq(&alive, bytes))
        {
            return Some(dom.clone());
        }
        let mut dom = skia_safe::svg::Dom::from_bytes(bytes, self.fonts.svg_font_mgr_for(bytes)).ok()?;
        dom.set_container_size((width, height));
        if self.svg_doms.len() >= SVG_DOM_CACHE_LIMIT {
            self.svg_doms.retain(|_, (held, _)| held.strong_count() > 0);
            if self.svg_doms.len() >= SVG_DOM_CACHE_LIMIT {
                self.svg_doms.clear();
            }
        }
        self.svg_doms.insert(key, (Arc::downgrade(bytes), dom.clone()));
        Some(dom)
    }

    pub(crate) fn skip(&mut self) {
        self.skipped += 1;
    }

    fn image_path(&self, key: &str) -> Result<PathBuf, String> {
        let path = Path::new(key);
        if path.is_absolute() {
            return Ok(path.to_path_buf());
        }
        let lower = key.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            return Err("http(s) images are not supported in v1: bundle the file and use `asset:/…`".to_string());
        }
        if let Some(rest) = scheme_rest(key, "asset:") {
            let root = self
                .asset_root
                .as_deref()
                .ok_or_else(|| "`asset:/…` needs an asset root: call Painter::set_asset_root".to_string())?;
            let rest = rest.strip_prefix("//").unwrap_or(rest);
            let rest = rest.trim_start_matches('/');
            return Ok(match self.asset_files.get(rest) {
                Some(file) => file.clone(),
                None => root.join(rest),
            });
        }
        if let Some(rest) = scheme_rest(key, "file:") {
            let rest = rest.strip_prefix("//").unwrap_or(rest);
            let path = Path::new(rest);
            return Ok(match self.asset_root.as_deref() {
                Some(root) if path.is_relative() => root.join(path),
                _ => path.to_path_buf(),
            });
        }
        if let Some((scheme, _)) = key.split_once(':')
            && scheme.len() > 1
            && !scheme.contains('/')
            && !scheme.contains('\\')
        {
            return Err(format!(
                "`{scheme}:` image keys are not supported in v1: pass the bytes in `data`, or use `asset:/…`, `file:` or a path"
            ));
        }
        Ok(match self.asset_root.as_deref() {
            Some(root) => root.join(path),
            None => path.to_path_buf(),
        })
    }

    pub(crate) fn image_asset(&mut self, key: &Arc<str>, data: Option<&[u8]>) -> Result<Asset, RenderError> {
        if let Some(message) = self.failed_images.get(key.as_ref()) {
            return Err(RenderError::image_decode(key, message.clone()));
        }
        match self.store.get_or_make(Key::Image(key.clone()), || self.load(key, data)) {
            Ok(asset) => Ok(asset),
            Err(message) => {
                self.failed_images.insert(key.clone(), message.clone());
                Err(RenderError::image_decode(key, message))
            }
        }
    }

    fn load(&self, key: &Arc<str>, data: Option<&[u8]>) -> Result<Asset, String> {
        let bytes: Cow<'_, [u8]> = match data {
            Some(bytes) => Cow::Borrowed(bytes),
            None => {
                let path = self.image_path(key)?;
                let bytes = std::fs::read(&path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
                Cow::Owned(bytes)
            }
        };
        if bytes.starts_with(&[0x1f, 0x8b]) || nsh_core::svg::sniff(&bytes) {
            return canvas::svg_image(&bytes).map(|svg| Asset::Svg(Arc::new(svg)));
        }
        Image::from_encoded(Data::new_copy(&bytes))
            .and_then(|image| {
                image.make_raster_image(
                    None::<&mut skia_safe::gpu::DirectContext>,
                    skia_safe::image::CachingHint::Disallow,
                )
            })
            .map(Asset::Raster)
            .ok_or_else(|| format!("{} bytes are not a decodable image", bytes.len()))
    }

    fn draw_shadow(&mut self, canvas: &Canvas, shadow: &scene::Shadow) {
        if shadow.color.a == 0 {
            return;
        }
        let sigma = (shadow.blur * 0.5).max(0.0);
        if shadow.inset {
            draw_inset_shadow(canvas, shadow, sigma);
            return;
        }
        let shape = shadow.rect.translated(shadow.offset_x, shadow.offset_y).inset(-shadow.spread);
        if shape.width <= 0.0 || shape.height <= 0.0 {
            return;
        }
        let pad = mask_pad(sigma);
        let Some(mask) = self.shadow_mask(shape, shadow.radii, sigma, pad) else {
            self.skipped += 1;
            return;
        };
        let mut paint = SkPaint::default();
        paint.set_anti_alias(true);
        if let Some(filter) = color_filters::blend(rgba_color(shadow.color), BlendMode::SrcIn) {
            paint.set_color_filter(filter);
        }
        let target = SceneRect::new(shape.x - pad, shape.y - pad, mask.width() as f32, mask.height() as f32);
        canvas.draw_image_rect_with_sampling_options(
            &mask,
            None,
            sk_rect(target),
            SamplingOptions::new(FilterMode::Linear, MipmapMode::None),
            &paint,
        );
    }

    fn shadow_mask(&mut self, shape: SceneRect, radii: scene::Radii, sigma: f32, pad: f32) -> Option<Image> {
        let width = shape.width.round().max(1.0) as i32;
        let height = shape.height.round().max(1.0) as i32;
        let mut hash = Fnv::new();
        hash.u32(width as u32);
        hash.u32(height as u32);
        for radius in [radii.top_left, radii.top_right, radii.bottom_right, radii.bottom_left] {
            hash.f32(radius);
        }
        hash.f32(sigma);
        let key = hash.finish();
        match self.store.get_or_make(Key::Mask(key), || {
            shadow_mask_image(width, height, radii, sigma, pad)
                .map(Asset::Raster)
                .ok_or_else(|| "a shadow mask has no surface".to_string())
        }) {
            Ok(Asset::Raster(image)) => Some(image),
            Ok(Asset::Svg(_)) | Err(_) => None,
        }
    }
}

fn shadow_mask_image(width: i32, height: i32, radii: scene::Radii, sigma: f32, pad: f32) -> Option<Image> {
    let pad_px = pad as i32;
    let mut surface = raster_n32_premul((width + pad_px * 2, height + pad_px * 2))?;
    {
        let canvas = surface.canvas();
        canvas.clear(Color::TRANSPARENT);
        let mut paint = SkPaint::default();
        paint.set_anti_alias(true);
        paint.set_color(Color::WHITE);
        if sigma > 0.01 {
            paint.set_mask_filter(MaskFilter::blur(skia_safe::BlurStyle::Normal, sigma, None));
        }
        let rect = SkRect::new(pad, pad, pad + width as f32, pad + height as f32);
        canvas.draw_rrect(rrect(rect, radii), &paint);
    }
    Some(surface.image_snapshot())
}

fn frame_bytes(list: &DisplayList, out: &[u8]) -> Result<(i32, i32), RenderError> {
    let width = list.size().width.round().max(1.0) as i32;
    let height = list.size().height.round().max(1.0) as i32;
    let bytes = u64::from(width as u32).checked_mul(u64::from(height as u32)).and_then(|px| px.checked_mul(4));
    let expected = match bytes.and_then(|bytes| usize::try_from(bytes).ok()) {
        Some(expected) => expected,
        None => return Err(RenderError::FrameTooLarge { width: width as u32, height: height as u32 }),
    };
    if out.len() != expected {
        return Err(RenderError::FrameSize { expected, actual: out.len() });
    }
    Ok((width, height))
}

fn save_layer(canvas: &Canvas, paint: &SkPaint, bounds: Option<SkRect>) {
    match bounds {
        Some(bounds) => canvas.save_layer(&SaveLayerRec::default().bounds(&bounds).paint(paint)),
        None => canvas.save_layer(&SaveLayerRec::default().paint(paint)),
    };
}

fn raise_cache_limits() {
    CACHE_LIMITS.call_once(|| {
        skia_safe::graphics::set_font_cache_limit(FONT_CACHE_BYTES);
        skia_safe::graphics::set_resource_cache_total_bytes_limit(RESOURCE_CACHE_BYTES);
    });
}

fn pixels_key(pixels: &Arc<Pixels>) -> usize {
    Arc::as_ptr(pixels) as usize
}

pub(crate) fn pixel_image(pixels: &Pixels) -> Option<Image> {
    let row_bytes = pixels.width as usize * 4;
    let bytes = pixels.rgba.load().ok()?;
    if pixels.width == 0 || pixels.height == 0 || bytes.len() != row_bytes * pixels.height as usize {
        return None;
    }
    let alpha = if pixels.premultiplied { AlphaType::Premul } else { AlphaType::Unpremul };
    let info = ImageInfo::new((pixels.width as i32, pixels.height as i32), ColorType::RGBA8888, alpha, None);
    // why: Skia keeps the data owner alive as long as the data, so the bytes are shared, not copied.
    images::raster_from_data(&info, Data::new_with_owner(SharedBytes(Arc::clone(bytes))), row_bytes)
}

struct SharedBytes(Arc<Vec<u8>>);

impl AsRef<[u8]> for SharedBytes {
    fn as_ref(&self) -> &[u8] {
        self.0.as_slice()
    }
}

fn fitted(item: &ImageItem, natural: scene::Size) -> SceneRect {
    let (natural_w, natural_h) = (natural.width.max(0.0001), natural.height.max(0.0001));
    let (width, height) = match item.fit {
        ImageFit::Stretch => (item.rect.width, item.rect.height),
        ImageFit::Cover => {
            let scale = (item.rect.width / natural_w).max(item.rect.height / natural_h);
            (natural_w * scale, natural_h * scale)
        }
        ImageFit::Contain => {
            let scale = (item.rect.width / natural_w).min(item.rect.height / natural_h);
            (natural_w * scale, natural_h * scale)
        }
        ImageFit::Center => (natural.width, natural.height),
        ImageFit::ScaleDown => {
            let scale = (item.rect.width / natural_w).min(item.rect.height / natural_h).min(1.0);
            (natural_w * scale, natural_h * scale)
        }
    };
    let x = item.rect.x + item.position_x.resolve(item.rect.width - width);
    let y = item.rect.y + item.position_y.resolve(item.rect.height - height);
    SceneRect::new(x, y, width, height)
}

fn draw_inset_shadow(canvas: &Canvas, shadow: &scene::Shadow, sigma: f32) {
    let rect = shadow.rect;
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }
    canvas.save();
    clip_rrect(canvas, rect, shadow.radii);
    let grow = sigma * 3.0 + shadow.offset_x.abs() + shadow.offset_y.abs() + 32.0;
    let hole = rect.translated(shadow.offset_x, shadow.offset_y).inset(shadow.spread);
    let mut shrink = [shadow.spread; 4];
    shrink[0] += shadow.offset_x.max(0.0) + shadow.offset_y.max(0.0);
    shrink[1] += (-shadow.offset_x).max(0.0) + shadow.offset_y.max(0.0);
    shrink[2] += (-shadow.offset_x).max(0.0) + (-shadow.offset_y).max(0.0);
    shrink[3] += shadow.offset_x.max(0.0) + (-shadow.offset_y).max(0.0);
    let hole_radii = scene::Radii {
        top_left: (shadow.radii.top_left - shrink[0]).max(0.0),
        top_right: (shadow.radii.top_right - shrink[1]).max(0.0),
        bottom_right: (shadow.radii.bottom_right - shrink[2]).max(0.0),
        bottom_left: (shadow.radii.bottom_left - shrink[3]).max(0.0),
    };
    let mut builder = PathBuilder::new();
    builder.add_rect(sk_rect(rect.inset(-grow)), None, None);
    if hole.width > 0.0 && hole.height > 0.0 {
        builder.add_rrect(rrect(sk_rect(hole), hole_radii), PathDirection::CW, None);
    }
    builder.set_fill_type(PathFillType::EvenOdd);
    let path = builder.detach();
    let mut paint = SkPaint::default();
    paint.set_anti_alias(true);
    paint.set_color(rgba_color(shadow.color));
    if sigma > 0.01 {
        paint.set_mask_filter(MaskFilter::blur(skia_safe::BlurStyle::Normal, sigma, None));
    }
    canvas.draw_path(&path, &paint);
    canvas.restore();
}

fn stroke_rrect(canvas: &Canvas, rect: SceneRect, radii: scene::Radii, stroke: &BorderStroke) {
    if stroke.is_empty() {
        return;
    }
    if stroke.is_uniform() {
        let width = stroke.widths[0];
        if width <= 0.0 {
            return;
        }
        let inset = width * 0.5;
        let inner = rect.inset(inset);
        if inner.width <= 0.0 || inner.height <= 0.0 {
            return;
        }
        let mut paint = SkPaint::default();
        paint.set_anti_alias(true);
        paint.set_style(PaintStyle::Stroke);
        paint.set_stroke_width(width);
        paint.set_color(rgba_color(stroke.colors[0]));
        apply_border_style(&mut paint, stroke.style, width);
        canvas.draw_rrect(rrect(sk_rect(inner), shrink_radii(radii, inset)), &paint);
        return;
    }
    let [top, right, bottom, left] = stroke.widths;
    let inner = rect.inset_edges(stroke.widths);
    let inner_radii = scene::Radii {
        top_left: (radii.top_left - top.max(left)).max(0.0),
        top_right: (radii.top_right - top.max(right)).max(0.0),
        bottom_right: (radii.bottom_right - bottom.max(right)).max(0.0),
        bottom_left: (radii.bottom_left - bottom.max(left)).max(0.0),
    };
    canvas.save();
    clip_rrect(canvas, rect, radii);
    if inner.width > 0.0 && inner.height > 0.0 {
        canvas.clip_rrect(rrect(sk_rect(inner), inner_radii), ClipOp::Difference, true);
    }
    let sides = [
        (SceneRect::new(rect.x, rect.y, rect.width, top), stroke.colors[0]),
        (SceneRect::new(rect.x + rect.width - right, rect.y, right, rect.height), stroke.colors[1]),
        (SceneRect::new(rect.x, rect.y + rect.height - bottom, rect.width, bottom), stroke.colors[2]),
        (SceneRect::new(rect.x, rect.y, left, rect.height), stroke.colors[3]),
    ];
    for (side, color) in sides {
        if side.width <= 0.0 || side.height <= 0.0 || color.a == 0 {
            continue;
        }
        let mut paint = SkPaint::default();
        paint.set_anti_alias(true);
        paint.set_color(rgba_color(color));
        canvas.draw_rect(sk_rect(side), &paint);
    }
    canvas.restore();
}

fn apply_border_style(paint: &mut SkPaint, style: scene::BorderStyle, width: f32) {
    use skia_safe::PathEffect;
    match style {
        scene::BorderStyle::Solid => {}
        scene::BorderStyle::Dashed => {
            paint.set_path_effect(PathEffect::dash(&[width * 3.0, width * 2.0], 0.0));
        }
        scene::BorderStyle::Dotted => {
            paint.set_stroke_cap(skia_safe::PaintCap::Round);
            paint.set_path_effect(PathEffect::dash(&[0.0, width * 2.0], 0.0));
        }
    }
}

fn fill_paint(fill: &Fill) -> Option<SkPaint> {
    let mut paint = SkPaint::default();
    paint.set_anti_alias(true);
    match fill {
        Fill::Solid(color) => {
            if color.a == 0 {
                return None;
            }
            paint.set_color(rgba_color(*color));
        }
        Fill::Linear(gradient) => {
            let dx = gradient.end.x - gradient.start.x;
            let dy = gradient.end.y - gradient.start.y;
            if dx.hypot(dy) < 0.001 {
                // why: CSS draws a zero-length linear gradient as its last stop.
                let color = last_stop(&gradient.stops)?;
                paint.set_color(rgba_color(color));
                return Some(paint);
            }
            let (colors, positions) = gradient_colors(&gradient.stops, gradient.repeat);
            let spec = Gradient::new(
                GradientColors::new(&colors, Some(&positions), tile_mode(gradient.repeat), None),
                css_interpolation(),
            );
            let (start, end) = match gradient.repeat {
                Some((first, last)) => {
                    (along(gradient.start, gradient.end, first), along(gradient.start, gradient.end, last))
                }
                None => (gradient.start, gradient.end),
            };
            let shader = shaders::linear_gradient((sk_point(start), sk_point(end)), &spec, None)?;
            paint.set_shader(shader);
        }
        Fill::Radial(gradient) => {
            if gradient.radius_x <= 0.0 || gradient.radius_y <= 0.0 {
                let color = last_stop(&gradient.stops)?;
                paint.set_color(rgba_color(color));
                return Some(paint);
            }
            let rx = gradient.radius_x;
            let ry = gradient.radius_y;
            let (colors, positions) = gradient_colors(&gradient.stops, gradient.repeat);
            let spec = Gradient::new(
                GradientColors::new(&colors, Some(&positions), tile_mode(gradient.repeat), None),
                css_interpolation(),
            );
            let matrix = SkMatrix::new_all(rx, 0.0, gradient.center.x, 0.0, ry, gradient.center.y, 0.0, 0.0, 1.0);
            let shader = match gradient.repeat {
                Some((first, last)) => {
                    // why: Skia refuses a negative radius, so the span moves up by whole periods of the repeating pattern.
                    let period = last - first;
                    let shift = (-first / period).ceil().max(0.0) * period;
                    shaders::two_point_conical_gradient(
                        (SkPoint::new(0.0, 0.0), first + shift),
                        (SkPoint::new(0.0, 0.0), last + shift),
                        &spec,
                        Some(&matrix),
                    )?
                }
                None => shaders::radial_gradient((SkPoint::new(0.0, 0.0), 1.0), &spec, Some(&matrix))?,
            };
            paint.set_shader(shader);
        }
        Fill::Conic(gradient) => {
            let (colors, positions) = gradient_colors(&gradient.stops, gradient.repeat);
            let spec = Gradient::new(
                GradientColors::new(&colors, Some(&positions), tile_mode(gradient.repeat), None),
                css_interpolation(),
            );
            // why: Skia sweep angles are degrees clockwise from 3 o'clock; CSS uses radians from 12 o'clock.
            let start = (gradient.start_angle - FRAC_PI_2).to_degrees();
            // why: Skia's sweep clamps past its own angles, so conic_rotation turns a full sweep to start at from.
            let (first, last) = gradient.repeat.unwrap_or((0.0, 1.0));
            let rotation = conic_rotation(gradient.center.x, gradient.center.y, start + first * 360.0);
            let sweep = (0.0, (last - first) * 360.0);
            let shader = shaders::sweep_gradient(sk_point(gradient.center), sweep, &spec, Some(&rotation))?;
            paint.set_shader(shader);
        }
    }
    Some(paint)
}

pub(crate) fn conic_rotation(cx: f32, cy: f32, origin: f32) -> SkMatrix {
    let (s, c) = origin.to_radians().sin_cos();
    SkMatrix::new_all(c, -s, cx - c * cx + s * cy, s, c, cy - s * cx - c * cy, 0.0, 0.0, 1.0)
}

fn last_stop(stops: &[scene::GradientStop]) -> Option<scene::Rgba> {
    // why: CSS paints a degenerate gradient as its last stop, transparent or not.
    stops.last().map(|stop| stop.color)
}

pub(crate) fn gradient_colors(stops: &[scene::GradientStop], repeat: Option<(f32, f32)>) -> (Vec<Color4f>, Vec<f32>) {
    let placed: Vec<(f32, scene::Rgba)> = match repeat {
        Some((first, last)) => {
            stops.iter().map(|stop| (((stop.offset - first) / (last - first)).clamp(0.0, 1.0), stop.color)).collect()
        }
        None => visible_stops(stops),
    };
    let mut colors: Vec<Color4f> = placed.iter().map(|(_, color)| Color4f::from(rgba_color(*color))).collect();
    let mut positions: Vec<f32> = placed.iter().map(|(offset, _)| *offset).collect();
    if colors.is_empty() {
        colors.push(Color4f::from(Color::TRANSPARENT));
        positions.push(0.0);
    }
    if colors.len() == 1 {
        colors.push(colors[0]);
        positions.push(1.0);
    }
    for index in 1..positions.len() {
        if positions[index] < positions[index - 1] {
            positions[index] = positions[index - 1];
        }
    }
    (colors, positions)
}

// why: CSS draws the colors at the ends by interpolating the stops around them, so stops outside [0, 1] still count.
fn visible_stops(stops: &[scene::GradientStop]) -> Vec<(f32, scene::Rgba)> {
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(stops.len() + 2);
    if first.offset < 0.0 {
        out.push((0.0, color_at(stops, 0.0)));
    }
    out.extend(stops.iter().filter(|stop| (0.0..=1.0).contains(&stop.offset)).map(|stop| (stop.offset, stop.color)));
    if last.offset > 1.0 && out.last().is_none_or(|&(offset, _)| offset < 1.0) {
        out.push((1.0, color_at(stops, 1.0)));
    }
    out
}

// why: CSS interpolates gradient stops premultiplied (css-images-3).
fn color_at(stops: &[scene::GradientStop], t: f32) -> scene::Rgba {
    match stops.iter().rposition(|stop| stop.offset <= t) {
        None => stops[0].color,
        Some(i) if i + 1 == stops.len() => stops[i].color,
        Some(i) => {
            let (a, b) = (stops[i], stops[i + 1]);
            let f = (t - a.offset) / (b.offset - a.offset);
            let (ca, cb) = (a.color, b.color);
            let (aa, ab) = (f32::from(ca.a) / 255.0, f32::from(cb.a) / 255.0);
            let alpha = aa + (ab - aa) * f;
            let channel = |x: u8, y: u8| {
                let (px, py) = (f32::from(x) * aa, f32::from(y) * ab);
                px + (py - px) * f
            };
            if alpha <= 0.0 {
                return scene::Rgba::TRANSPARENT;
            }
            let unpremultiply = |p: f32| (p / alpha).round().clamp(0.0, 255.0) as u8;
            scene::Rgba::new(
                unpremultiply(channel(ca.r, cb.r)),
                unpremultiply(channel(ca.g, cb.g)),
                unpremultiply(channel(ca.b, cb.b)),
                (alpha * 255.0).round().clamp(0.0, 255.0) as u8,
            )
        }
    }
}

fn tile_mode(repeat: Option<(f32, f32)>) -> TileMode {
    if repeat.is_some() { TileMode::Repeat } else { TileMode::Clamp }
}

fn along(from: scene::Point, to: scene::Point, t: f32) -> scene::Point {
    scene::Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t)
}

fn layer_end(items: &[DisplayItem]) -> Option<usize> {
    let mut depth = 0usize;
    for (i, item) in items.iter().enumerate() {
        match item {
            DisplayItem::Save
            | DisplayItem::SaveLayerAlpha { .. }
            | DisplayItem::SaveLayerFilter { .. }
            | DisplayItem::SaveLayerBlend { .. }
            | DisplayItem::BackdropFilter { .. }
            | DisplayItem::SaveLayerShader { .. } => depth += 1,
            DisplayItem::Restore => depth = depth.checked_sub(1)?,
            DisplayItem::RestoreLayer => {
                if depth == 0 {
                    return Some(i);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

fn filter_chain(filters: &[LayerFilter], tile: Option<TileMode>) -> Option<skia_safe::ImageFilter> {
    let mut image: Option<skia_safe::ImageFilter> = None;
    let mut pending_color: Option<skia_safe::ColorFilter> = None;
    let flush_color = |image: &mut Option<skia_safe::ImageFilter>, pending: &mut Option<skia_safe::ColorFilter>| {
        if let Some(cf) = pending.take() {
            *image = image_filters::color_filter(cf, image.take(), None);
        }
    };
    for filter in filters {
        match *filter {
            LayerFilter::ColorMatrix(matrix) => {
                let cf = color_filters::matrix_row_major(&matrix, None);
                pending_color = match pending_color {
                    Some(prev) => color_filters::compose(cf, prev),
                    None => Some(cf),
                };
            }
            LayerFilter::Blur { sigma } if sigma > 0.01 => {
                flush_color(&mut image, &mut pending_color);
                image = image_filters::blur((sigma, sigma), tile, image, None);
            }
            LayerFilter::Blur { .. } => {}
            LayerFilter::DropShadow { offset_x, offset_y, sigma, color } => {
                flush_color(&mut image, &mut pending_color);
                image = image_filters::drop_shadow(
                    Vector::new(offset_x, offset_y),
                    (sigma, sigma),
                    Color4f::from(rgba_color(color)),
                    None,
                    image,
                    None,
                );
            }
        }
    }
    flush_color(&mut image, &mut pending_color);
    image
}

fn pack_atlas_shelves(sizes: &[(u32, u32)], max_w: u32, max_h: u32) -> (Vec<(usize, u32, u32)>, u32, u32) {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by(|&a, &b| sizes[b].1.cmp(&sizes[a].1).then(sizes[b].0.cmp(&sizes[a].0)));
    let mut cursor_x = 0u32;
    let mut cursor_y = 0u32;
    let mut shelf_h = 0u32;
    let mut used_w = 0u32;
    let mut used_h = 0u32;
    let mut placed = Vec::with_capacity(sizes.len());
    for i in order {
        let (tw, th) = sizes[i];
        if tw > max_w {
            continue;
        }
        if cursor_x + tw > max_w {
            cursor_x = 0;
            cursor_y += shelf_h + 1;
            shelf_h = 0;
        }
        if cursor_y + th > max_h {
            continue;
        }
        placed.push((i, cursor_x, cursor_y));
        used_w = used_w.max(cursor_x + tw);
        used_h = used_h.max(cursor_y + th);
        cursor_x += tw + 1;
        shelf_h = shelf_h.max(th);
    }
    (placed, used_w, used_h)
}

fn leading_opaque_fill(items: &[DisplayItem], width: i32, height: i32) -> Option<(scene::Rgba, usize, bool)> {
    let covers = |rect: SceneRect| {
        rect.x <= 0.0 && rect.y <= 0.0 && rect.x + rect.width >= width as f32 && rect.y + rect.height >= height as f32
    };
    match items {
        [DisplayItem::FillRect { rect, paint: Fill::Solid(color) }, ..] if color.a == 255 && covers(*rect) => {
            Some((*color, 1, false))
        }
        [DisplayItem::Save, DisplayItem::FillRect { rect, paint: Fill::Solid(color) }, ..]
            if color.a == 255 && covers(*rect) =>
        {
            Some((*color, 2, true))
        }
        _ => None,
    }
}

fn strip_outer_saves(mut items: &[DisplayItem]) -> &[DisplayItem] {
    while items.len() >= 2
        && matches!(items.first(), Some(DisplayItem::Save))
        && matches!(items.last(), Some(DisplayItem::Restore))
        && bounds::restore_of(&items[1..]) == Some(items.len() - 2)
    {
        items = &items[1..items.len() - 1];
    }
    items
}

fn unwrap_redundant_normal_layer(mut items: &[DisplayItem]) -> &[DisplayItem] {
    loop {
        items = strip_outer_saves(items);
        if items.len() >= 2
            && let Some(DisplayItem::SaveLayerBlend { alpha, blend: LayerBlend::Css(nsh_core::BlendMode::Normal) }) =
                items.first()
            && *alpha >= 1.0
            && matches!(items.last(), Some(DisplayItem::Restore))
            && bounds::restore_of(&items[1..]) == Some(items.len() - 2)
        {
            items = &items[1..items.len() - 1];
            continue;
        }
        return items;
    }
}

fn split_trailing_fill_matte(items: &[DisplayItem]) -> Option<(&[DisplayItem], f32, SceneRect, &Fill)> {
    if !matches!(items.last(), Some(DisplayItem::Restore)) {
        return None;
    }
    let mut depth = 0usize;
    let mut open_idx = None;
    for i in (0..items.len() - 1).rev() {
        match &items[i] {
            DisplayItem::Restore => depth += 1,
            DisplayItem::Save
            | DisplayItem::SaveLayerAlpha { .. }
            | DisplayItem::SaveLayerFilter { .. }
            | DisplayItem::SaveLayerBlend { .. }
            | DisplayItem::BackdropFilter { .. } => {
                if depth == 0 {
                    open_idx = Some(i);
                    break;
                }
                depth -= 1;
            }
            DisplayItem::SaveLayerShader { .. } | DisplayItem::RestoreLayer => return None,
            _ => {}
        }
    }
    let open = open_idx?;
    let DisplayItem::SaveLayerBlend { alpha, blend: LayerBlend::DestinationIn } = items[open] else {
        return None;
    };
    let body = strip_outer_saves(&items[open + 1..items.len() - 1]);
    let [DisplayItem::FillRect { rect, paint }] = body else {
        return None;
    };
    let before = &items[..open];
    if !is_balanced_for_matte(before) {
        return None;
    }
    Some((before, alpha, *rect, paint))
}

fn is_balanced_for_matte(items: &[DisplayItem]) -> bool {
    let mut depth = 0usize;
    for item in items {
        match item {
            DisplayItem::Save
            | DisplayItem::SaveLayerAlpha { .. }
            | DisplayItem::SaveLayerFilter { .. }
            | DisplayItem::SaveLayerBlend { .. }
            | DisplayItem::BackdropFilter { .. } => depth += 1,
            DisplayItem::Restore => {
                let Some(next) = depth.checked_sub(1) else {
                    return false;
                };
                depth = next;
            }
            DisplayItem::Translate { .. }
            | DisplayItem::Concat(_)
            | DisplayItem::ClipRect(_)
            | DisplayItem::ClipRRect { .. }
            | DisplayItem::ClipPath { .. } => {
                if depth == 0 {
                    return false;
                }
            }
            DisplayItem::SaveLayerShader { .. } | DisplayItem::RestoreLayer => return false,
            _ => {}
        }
    }
    depth == 0
}

fn rect_on_device_pixels(matrix: &SkMatrix, rect: SceneRect) -> bool {
    if !matrix.is_scale_translate() {
        return false;
    }
    let a = matrix.map_point((rect.x, rect.y));
    let b = matrix.map_point((rect.x + rect.width, rect.y + rect.height));
    [a.x, a.y, b.x, b.y].iter().all(|v| v.is_finite() && (*v - v.round()).abs() < 1e-4)
}

fn repeated_filter_layers(parts: &[(DisplayList, u32)]) -> HashSet<u64> {
    let mut counts: HashMap<u64, u32> = HashMap::default();
    for (list, _) in parts {
        let items = list.items();
        for (idx, item) in items.iter().enumerate() {
            if let DisplayItem::SaveLayerFilter { filters } = item
                && bounds::has_spatial_filter(filters)
                && let Some(end) = bounds::restore_of(&items[idx + 1..])
            {
                let h = filter_layer_hash(filters, &items[idx + 1..idx + 1 + end]);
                *counts.entry(h).or_insert(0) += 1;
            }
        }
    }
    counts.into_iter().filter_map(|(h, count)| (count >= 2).then_some(h)).collect()
}

fn hash_rgba(hash: &mut Fnv, color: scene::Rgba) {
    hash.u8(color.r);
    hash.u8(color.g);
    hash.u8(color.b);
    hash.u8(color.a);
}

fn hash_rect(hash: &mut Fnv, rect: SceneRect) {
    hash.f32(rect.x);
    hash.f32(rect.y);
    hash.f32(rect.width);
    hash.f32(rect.height);
}

fn hash_radii(hash: &mut Fnv, radii: scene::Radii) {
    hash.f32(radii.top_left);
    hash.f32(radii.top_right);
    hash.f32(radii.bottom_right);
    hash.f32(radii.bottom_left);
}

fn hash_repeat(hash: &mut Fnv, repeat: Option<(f32, f32)>) {
    match repeat {
        Some((a, b)) => {
            hash.u8(1);
            hash.f32(a);
            hash.f32(b);
        }
        None => hash.u8(0),
    }
}

fn hash_fill(hash: &mut Fnv, paint: &Fill) {
    match paint {
        Fill::Solid(color) => {
            hash.u8(1);
            hash_rgba(hash, *color);
        }
        Fill::Linear(g) => {
            hash.u8(2);
            hash.f32(g.start.x);
            hash.f32(g.start.y);
            hash.f32(g.end.x);
            hash.f32(g.end.y);
            hash_repeat(hash, g.repeat);
            hash.u32(g.stops.len() as u32);
            for stop in &g.stops {
                hash.f32(stop.offset);
                hash_rgba(hash, stop.color);
            }
        }
        Fill::Radial(g) => {
            hash.u8(3);
            hash.f32(g.center.x);
            hash.f32(g.center.y);
            hash.f32(g.radius_x);
            hash.f32(g.radius_y);
            hash_repeat(hash, g.repeat);
            hash.u32(g.stops.len() as u32);
            for stop in &g.stops {
                hash.f32(stop.offset);
                hash_rgba(hash, stop.color);
            }
        }
        Fill::Conic(g) => {
            hash.u8(4);
            hash.f32(g.center.x);
            hash.f32(g.center.y);
            hash.f32(g.start_angle);
            hash_repeat(hash, g.repeat);
            hash.u32(g.stops.len() as u32);
            for stop in &g.stops {
                hash.f32(stop.offset);
                hash_rgba(hash, stop.color);
            }
        }
    }
}

fn hash_shape(hash: &mut Fnv, shape: &scene::ClipShape) {
    hash.u8(u8::from(shape.even_odd));
    hash.u8(u8::from(shape.anti_alias));
    hash.u32(shape.segments.len() as u32);
    for seg in &shape.segments {
        match *seg {
            scene::ClipSegment::Move(p) => {
                hash.u8(1);
                hash.f32(p.x);
                hash.f32(p.y);
            }
            scene::ClipSegment::Line(p) => {
                hash.u8(2);
                hash.f32(p.x);
                hash.f32(p.y);
            }
            scene::ClipSegment::Cubic([a, b, c]) => {
                hash.u8(3);
                for p in [a, b, c] {
                    hash.f32(p.x);
                    hash.f32(p.y);
                }
            }
            scene::ClipSegment::Close => hash.u8(4),
        }
    }
}

fn filter_layer_hash(filters: &[LayerFilter], content: &[DisplayItem]) -> u64 {
    let mut hash = Fnv::new();
    hash.u32(filters.len() as u32);
    for filter in filters {
        match *filter {
            LayerFilter::Blur { sigma } => {
                hash.u8(1);
                hash.f32(sigma);
            }
            LayerFilter::DropShadow { offset_x, offset_y, sigma, color } => {
                hash.u8(2);
                hash.f32(offset_x);
                hash.f32(offset_y);
                hash.f32(sigma);
                hash_rgba(&mut hash, color);
            }
            LayerFilter::ColorMatrix(m) => {
                hash.u8(3);
                for v in m {
                    hash.f32(v);
                }
            }
        }
    }
    hash.u32(content.len() as u32);
    for item in content {
        match item {
            DisplayItem::Save => hash.u8(1),
            DisplayItem::Restore => hash.u8(2),
            DisplayItem::Translate { x, y } => {
                hash.u8(3);
                hash.f32(*x);
                hash.f32(*y);
            }
            DisplayItem::Concat(m) => {
                hash.u8(4);
                for v in m.0 {
                    hash.f32(v);
                }
            }
            DisplayItem::ClipRect(r) => {
                hash.u8(5);
                hash_rect(&mut hash, *r);
            }
            DisplayItem::ClipRRect { rect, radii } => {
                hash.u8(6);
                hash_rect(&mut hash, *rect);
                hash_radii(&mut hash, *radii);
            }
            DisplayItem::ClipPath { shape } => {
                hash.u8(7);
                hash_shape(&mut hash, shape);
            }
            DisplayItem::SaveLayerAlpha { alpha } => {
                hash.u8(8);
                hash.f32(*alpha);
            }
            DisplayItem::SaveLayerFilter { filters } => {
                hash.u8(9);
                hash.u32(filters.len() as u32);
                for f in filters {
                    match *f {
                        LayerFilter::Blur { sigma } => {
                            hash.u8(1);
                            hash.f32(sigma);
                        }
                        LayerFilter::DropShadow { offset_x, offset_y, sigma, color } => {
                            hash.u8(2);
                            hash.f32(offset_x);
                            hash.f32(offset_y);
                            hash.f32(sigma);
                            hash_rgba(&mut hash, color);
                        }
                        LayerFilter::ColorMatrix(m) => {
                            hash.u8(3);
                            for v in m {
                                hash.f32(v);
                            }
                        }
                    }
                }
            }
            DisplayItem::SaveLayerBlend { alpha, blend } => {
                hash.u8(10);
                hash.f32(*alpha);
                hash.u8(match blend {
                    LayerBlend::DestinationIn => 0,
                    LayerBlend::Css(mode) => 1 + *mode as u8,
                });
            }
            DisplayItem::FillRect { rect, paint } => {
                hash.u8(11);
                hash_rect(&mut hash, *rect);
                hash_fill(&mut hash, paint);
            }
            DisplayItem::FillRRect { rect, radii, paint } => {
                hash.u8(12);
                hash_rect(&mut hash, *rect);
                hash_radii(&mut hash, *radii);
                hash_fill(&mut hash, paint);
            }
            DisplayItem::StrokeRRect { rect, radii, stroke } => {
                hash.u8(13);
                hash_rect(&mut hash, *rect);
                hash_radii(&mut hash, *radii);
                for w in stroke.widths {
                    hash.f32(w);
                }
                for c in stroke.colors {
                    hash_rgba(&mut hash, c);
                }
            }
            DisplayItem::BoxShadow(s) => {
                hash.u8(14);
                hash_rect(&mut hash, s.rect);
                hash_radii(&mut hash, s.radii);
                hash.f32(s.offset_x);
                hash.f32(s.offset_y);
                hash.f32(s.blur);
                hash.f32(s.spread);
                hash_rgba(&mut hash, s.color);
                hash.u8(u8::from(s.inset));
            }
            DisplayItem::Text(t) => {
                hash.u8(15);
                hash.f32(t.origin.x);
                hash.f32(t.origin.y);
                hash.f32(t.size.width);
                hash.f32(t.size.height);
                hash.f32(t.opacity);
                hash.bytes(t.text.text.as_bytes());
            }
            DisplayItem::FillPath { shape, paint } => {
                hash.u8(16);
                hash_shape(&mut hash, shape);
                hash_fill(&mut hash, paint);
            }
            DisplayItem::Image(im) => {
                hash.u8(17);
                hash_rect(&mut hash, im.rect);
                hash.bytes(im.key.as_bytes());
                hash.f32(im.opacity);
                hash.f32(im.blur);
            }
            _ => hash.u8(255),
        }
    }
    hash.finish()
}

fn soft_filters(filters: &[LayerFilter], scale: f32) -> bool {
    let mut sigma = 0.0;
    for filter in filters {
        match *filter {
            LayerFilter::Blur { sigma: blur } => sigma += blur.max(0.0),
            LayerFilter::DropShadow { .. } => return false,
            LayerFilter::ColorMatrix(_) => {}
        }
    }
    sigma * scale >= SOFT_DEVICE_SIGMA
}

fn draw_backdrop(canvas: &Canvas, filters: &[LayerFilter], alpha: f32) {
    let filter = filter_chain(filters, Some(TileMode::Clamp));
    let mut paint = SkPaint::default();
    paint.set_alpha_f(alpha.clamp(0.0, 1.0));
    let mut rec = SaveLayerRec::default().paint(&paint).backdrop_tile_mode(TileMode::Clamp);
    if let Some(filter) = &filter {
        rec = rec.backdrop(filter);
    }
    canvas.save_layer(&rec);
}

fn shape_path(shape: &scene::ClipShape) -> skia_safe::Path {
    let fill_type = if shape.even_odd { PathFillType::EvenOdd } else { PathFillType::Winding };
    let mut builder = PathBuilder::new_with_fill_type(fill_type);
    for segment in &shape.segments {
        match *segment {
            scene::ClipSegment::Move(p) => {
                builder.move_to(sk_point(p));
            }
            scene::ClipSegment::Line(p) => {
                builder.line_to(sk_point(p));
            }
            scene::ClipSegment::Cubic([a, b, c]) => {
                builder.cubic_to(sk_point(a), sk_point(b), sk_point(c));
            }
            scene::ClipSegment::Close => {
                builder.close();
            }
        }
    }
    builder.detach()
}

// why: Compositing 2 defines plus-darker as max(0, min(1, as + ab) - ((as - cs) + (ab - cb))), and Skia has no such mode.
const PLUS_DARKER_SKSL: &str = "half4 main(half4 src, half4 dst) {
    half alpha = min(src.a + dst.a, 1.0);
    return half4(max(half3(0.0), alpha - ((src.a - src.rgb) + (dst.a - dst.rgb))), alpha);
}";

// why: CSS gradients interpolate premultiplied (css-images-3); Skia's default interpolates straight colors.
fn css_interpolation() -> Interpolation {
    Interpolation { in_premul: InPremul::Yes, ..Default::default() }
}

fn plus_darker_blender() -> Blender {
    let effect = RuntimeEffect::make_for_blender(PLUS_DARKER_SKSL, None).expect("the plus-darker blender compiles");
    let no_children: Option<&[ChildPtr]> = None;
    effect.make_blender(Data::new_empty(), no_children).expect("the plus-darker blender is made")
}

fn sk_blend(blend: LayerBlend) -> BlendMode {
    match blend {
        LayerBlend::DestinationIn => BlendMode::DstIn,
        LayerBlend::Css(mode) => match mode {
            nsh_core::BlendMode::Normal => BlendMode::SrcOver,
            nsh_core::BlendMode::Multiply => BlendMode::Multiply,
            nsh_core::BlendMode::Screen => BlendMode::Screen,
            nsh_core::BlendMode::Overlay => BlendMode::Overlay,
            nsh_core::BlendMode::Darken => BlendMode::Darken,
            nsh_core::BlendMode::Lighten => BlendMode::Lighten,
            nsh_core::BlendMode::ColorDodge => BlendMode::ColorDodge,
            nsh_core::BlendMode::ColorBurn => BlendMode::ColorBurn,
            nsh_core::BlendMode::HardLight => BlendMode::HardLight,
            nsh_core::BlendMode::SoftLight => BlendMode::SoftLight,
            nsh_core::BlendMode::Difference => BlendMode::Difference,
            nsh_core::BlendMode::Exclusion => BlendMode::Exclusion,
            nsh_core::BlendMode::Hue => BlendMode::Hue,
            nsh_core::BlendMode::Saturation => BlendMode::Saturation,
            nsh_core::BlendMode::Color => BlendMode::Color,
            nsh_core::BlendMode::Luminosity => BlendMode::Luminosity,
            nsh_core::BlendMode::PlusLighter => BlendMode::Plus,
            nsh_core::BlendMode::PlusDarker => BlendMode::SrcOver,
        },
    }
}

pub(crate) fn clip_rrect(canvas: &Canvas, rect: SceneRect, radii: scene::Radii) {
    if radii.is_zero() {
        canvas.clip_rect(sk_rect(rect), ClipOp::Intersect, true);
    } else {
        canvas.clip_rrect(rrect(sk_rect(rect), radii), ClipOp::Intersect, true);
    }
}

fn rrect(rect: SkRect, radii: scene::Radii) -> RRect {
    let corners = [
        Vector::new(radii.top_left, radii.top_left),
        Vector::new(radii.top_right, radii.top_right),
        Vector::new(radii.bottom_right, radii.bottom_right),
        Vector::new(radii.bottom_left, radii.bottom_left),
    ];
    RRect::new_rect_radii(rect, &corners)
}

fn sk_rrect(rect: SceneRect, radii: scene::Radii) -> RRect {
    rrect(sk_rect(rect), radii)
}

fn shrink_radii(radii: scene::Radii, amount: f32) -> scene::Radii {
    scene::Radii {
        top_left: (radii.top_left - amount).max(0.0),
        top_right: (radii.top_right - amount).max(0.0),
        bottom_right: (radii.bottom_right - amount).max(0.0),
        bottom_left: (radii.bottom_left - amount).max(0.0),
    }
}

fn sk_rect(rect: SceneRect) -> SkRect {
    SkRect::new(rect.x, rect.y, rect.x + rect.width, rect.y + rect.height)
}

fn sk_point(point: scene::Point) -> SkPoint {
    SkPoint::new(point.x, point.y)
}

fn rgba_color(color: scene::Rgba) -> Color {
    Color::from_argb(color.a, color.r, color.g, color.b)
}

fn mask_pad(sigma: f32) -> f32 {
    (sigma * 3.0).ceil() + 1.0
}

// why: SkParagraph has no span backgrounds, so the painter fills each run's line boxes itself.
fn draw_text_backgrounds(canvas: &Canvas, paragraph: &Paragraph, spec: &ParagraphSpec) {
    for run in &spec.runs {
        let Some(background) = &run.style.background else {
            continue;
        };
        if run.end <= run.start {
            continue;
        }
        let mut paint = SkPaint::default();
        paint.set_anti_alias(true);
        paint.set_color(rgba_color(scene::Rgba::from_color(nsh_core::Color(background.color))));
        let boxes = paragraph.get_rects_for_range(
            run.start as usize..run.end as usize,
            RectHeightStyle::Tight,
            RectWidthStyle::Tight,
        );
        for text_box in boxes {
            let rect = text_box.rect;
            let rect = SkRect::new(rect.left, rect.top - background.top, rect.right, rect.bottom + background.bottom);
            canvas.draw_rrect(rrect(rect, scene::Radii::uniform(background.radius)), &paint);
        }
    }
}

fn scheme_rest<'a>(key: &'a str, scheme: &str) -> Option<&'a str> {
    let prefix = key.get(..scheme.len())?;
    prefix.eq_ignore_ascii_case(scheme).then(|| &key[scheme.len()..])
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LayerOpener {
    Restore,
    RestoreLayer,
}

fn common_balanced_prefix_from(start: usize, a: &[DisplayItem], b: &[DisplayItem]) -> usize {
    let limit = a.len().min(b.len());
    let mut stack: Vec<LayerOpener> = Vec::new();
    let mut backdrop_depth = 0usize;
    let mut safe_len = start;
    for i in start..limit {
        let item = &a[i];
        if !display_item_eq(item, &b[i]) {
            break;
        }
        match item {
            DisplayItem::Save
            | DisplayItem::SaveLayerAlpha { .. }
            | DisplayItem::SaveLayerFilter { .. }
            | DisplayItem::SaveLayerBlend { .. }
            | DisplayItem::BackdropFilter { .. } => {
                stack.push(LayerOpener::Restore);
            }
            DisplayItem::Restore => {
                if stack.pop() != Some(LayerOpener::Restore) {
                    break;
                }
            }
            DisplayItem::SaveLayerShader { item } => {
                if item.shader.inputs().contains(ShaderInput::Backdrop) {
                    backdrop_depth = backdrop_depth.saturating_sub(1);
                }
                stack.push(LayerOpener::RestoreLayer);
            }
            DisplayItem::RestoreLayer => {
                if stack.pop() != Some(LayerOpener::RestoreLayer) {
                    break;
                }
            }
            DisplayItem::ShaderBackdrop { .. } => {
                backdrop_depth += 1;
            }
            DisplayItem::ShaderFill { item, .. } => {
                if item.shader.inputs().contains(ShaderInput::Backdrop) {
                    backdrop_depth = backdrop_depth.saturating_sub(1);
                }
            }
            DisplayItem::Translate { .. }
            | DisplayItem::Concat(_)
            | DisplayItem::ClipRect(_)
            | DisplayItem::ClipRRect { .. }
            | DisplayItem::ClipPath { .. } => {
                if stack.is_empty() {
                    break;
                }
            }
            DisplayItem::FillRect { .. }
            | DisplayItem::FillRRect { .. }
            | DisplayItem::StrokeRRect { .. }
            | DisplayItem::BoxShadow(_)
            | DisplayItem::Text(_)
            | DisplayItem::Image(_)
            | DisplayItem::FillPath { .. }
            | DisplayItem::Canvas(_) => {}
        }
        if stack.is_empty() && backdrop_depth == 0 {
            safe_len = i + 1;
        }
    }
    safe_len
}

fn display_item_eq(a: &DisplayItem, b: &DisplayItem) -> bool {
    match a {
        DisplayItem::Save => matches!(b, DisplayItem::Save),
        DisplayItem::Restore => matches!(b, DisplayItem::Restore),
        DisplayItem::Translate { x, y } => {
            matches!(b, DisplayItem::Translate { x: bx, y: by } if x == bx && y == by)
        }
        DisplayItem::Concat(ma) => matches!(b, DisplayItem::Concat(mb) if ma == mb),
        DisplayItem::ClipRect(ra) => matches!(b, DisplayItem::ClipRect(rb) if ra == rb),
        DisplayItem::ClipRRect { rect, radii } => {
            matches!(b, DisplayItem::ClipRRect { rect: br, radii: brd } if rect == br && radii == brd)
        }
        DisplayItem::SaveLayerAlpha { alpha } => {
            matches!(b, DisplayItem::SaveLayerAlpha { alpha: ba } if alpha == ba)
        }
        DisplayItem::SaveLayerFilter { filters } => {
            matches!(b, DisplayItem::SaveLayerFilter { filters: bf } if filters == bf)
        }
        DisplayItem::FillRect { rect, paint } => {
            matches!(b, DisplayItem::FillRect { rect: br, paint: bp } if rect == br && paint == bp)
        }
        DisplayItem::FillRRect { rect, radii, paint } => {
            matches!(
                b,
                DisplayItem::FillRRect { rect: br, radii: brd, paint: bp }
                    if rect == br && radii == brd && paint == bp
            )
        }
        DisplayItem::StrokeRRect { rect, radii, stroke } => {
            matches!(
                b,
                DisplayItem::StrokeRRect { rect: br, radii: brd, stroke: bs }
                    if rect == br && radii == brd && stroke == bs
            )
        }
        DisplayItem::BoxShadow(sa) => matches!(b, DisplayItem::BoxShadow(sb) if sa == sb),
        DisplayItem::Text(ta) => matches!(b, DisplayItem::Text(tb) if text_item_eq(ta, tb)),
        DisplayItem::Image(ia) => matches!(b, DisplayItem::Image(ib) if image_item_eq(ia, ib)),
        DisplayItem::SaveLayerBlend { alpha, blend } => {
            matches!(b, DisplayItem::SaveLayerBlend { alpha: ba, blend: bb } if alpha == ba && blend == bb)
        }
        DisplayItem::BackdropFilter { filters, alpha } => {
            matches!(b, DisplayItem::BackdropFilter { filters: bf, alpha: ba } if filters == bf && alpha == ba)
        }
        DisplayItem::ClipPath { shape } => matches!(b, DisplayItem::ClipPath { shape: sb } if shape == sb),
        DisplayItem::FillPath { shape, paint } => {
            matches!(b, DisplayItem::FillPath { shape: sb, paint: bp } if shape == sb && paint == bp)
        }
        DisplayItem::Canvas(ca) => matches!(b, DisplayItem::Canvas(cb) if canvas_item_eq(ca, cb)),
        DisplayItem::ShaderFill { item, radii } => {
            matches!(b, DisplayItem::ShaderFill { item: ib, radii: br } if radii == br && shader_item_eq(item, ib))
        }
        DisplayItem::ShaderBackdrop { item } => {
            matches!(b, DisplayItem::ShaderBackdrop { item: ib } if shader_item_eq(item, ib))
        }
        DisplayItem::SaveLayerShader { item } => {
            matches!(b, DisplayItem::SaveLayerShader { item: ib } if shader_item_eq(item, ib))
        }
        DisplayItem::RestoreLayer => matches!(b, DisplayItem::RestoreLayer),
    }
}

fn text_item_eq(a: &TextItem, b: &TextItem) -> bool {
    a.origin == b.origin
        && a.size == b.size
        && a.scale == b.scale
        && a.color == b.color
        && a.opacity == b.opacity
        && a.center_y == b.center_y
        && text_layout_eq(&a.layout, &b.layout)
        && (Arc::ptr_eq(&a.text, &b.text) || *a.text == *b.text)
}

fn text_layout_eq(a: &nsh_core::TextLayout, b: &nsh_core::TextLayout) -> bool {
    if Arc::ptr_eq(&a.0, &b.0) {
        return true;
    }
    match (a.downcast::<SkiaTextLayout>(), b.downcast::<SkiaTextLayout>()) {
        (Some(la), Some(lb)) => {
            la.wrap_width == lb.wrap_width && la.text_width == lb.text_width && la.text_height == lb.text_height
        }
        _ => false,
    }
}

fn image_item_eq(a: &ImageItem, b: &ImageItem) -> bool {
    a.rect == b.rect
        && a.radii == b.radii
        && (Arc::ptr_eq(&a.key, &b.key) || a.key == b.key)
        && a.fit == b.fit
        && a.natural_size == b.natural_size
        && a.position_x == b.position_x
        && a.position_y == b.position_y
        && a.opacity == b.opacity
        && a.tint == b.tint
        && a.blur == b.blur
        && opt_arc_slice_eq(&a.data, &b.data)
        && opt_arc_eq(&a.pixels, &b.pixels)
}

fn canvas_item_eq(a: &scene::CanvasItem, b: &scene::CanvasItem) -> bool {
    a.size == b.size
        && a.pixel_ratio == b.pixel_ratio
        && a.rtl == b.rtl
        && a.slots == b.slots
        && (Arc::ptr_eq(&a.drawing, &b.drawing) || a.drawing.ops == b.drawing.ops)
}

fn shader_item_eq(a: &scene::ShaderItem, b: &scene::ShaderItem) -> bool {
    a.shader == b.shader
        && (Arc::ptr_eq(&a.words, &b.words) || *a.words == *b.words)
        && a.size == b.size
        && a.scale == b.scale
        && a.time_s == b.time_s
        && a.progress == b.progress
        && a.overflow == b.overflow
        && a.render_scale == b.render_scale
        && a.role == b.role
        && a.clear == b.clear
        && match (&a.from, &b.from) {
            (None, None) => true,
            (Some(la), Some(lb)) => Arc::ptr_eq(la, lb) || display_list_eq(la, lb),
            _ => false,
        }
}

fn display_list_eq(a: &DisplayList, b: &DisplayList) -> bool {
    a.size() == b.size()
        && a.pixel_ratio() == b.pixel_ratio()
        && a.background() == b.background()
        && a.fonts() == b.fonts()
        && a.items().len() == b.items().len()
        && a.items().iter().zip(b.items()).all(|(ia, ib)| display_item_eq(ia, ib))
}

fn opt_arc_slice_eq(a: &Option<Arc<[u8]>>, b: &Option<Arc<[u8]>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a.as_ref() == b.as_ref(),
        _ => false,
    }
}

fn opt_arc_eq<T: PartialEq>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b) || **a == **b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use nsh_core::{
        AttributedText, Color, ResolvedTextStyle, TextEngine, TextSpan,
        geometry::{Percentage, Size, px},
        shader::{Shader, ShaderLayer, ShaderRole},
    };
    use nsh_scene::display::{
        AxisPosition, GradientStop, LinearGradient, Point, Radii, Rgba, Shadow, Size as SceneSize,
    };

    use super::*;
    use crate::SkiaTextEngine;

    #[test]
    fn end_lane_frame_drops_resident_skia_images() {
        let mut painter = Painter::new();
        let pixels =
            Arc::new(Pixels { width: 1, height: 1, rgba: Arc::new(vec![255, 0, 0, 255]).into(), premultiplied: true });
        let info = ImageInfo::new((1, 1), ColorType::RGBA8888, AlphaType::Premul, None);
        let image = images::raster_from_data(&info, Data::new_copy(&[255, 0, 0, 255]), 4).expect("image");
        painter.skia_resident.insert(1, (Arc::downgrade(&pixels), image));
        painter.end_lane_frame();
        assert!(painter.skia_resident.is_empty(), "resident Skia images are released at the end of every lane frame");
    }

    fn paint_fresh(list: &DisplayList, premul: bool) -> Vec<u8> {
        let width = list.size().width.round().max(1.0) as usize;
        let height = list.size().height.round().max(1.0) as usize;
        let mut out = vec![0u8; width * height * 4];
        let mut painter = Painter::new();
        if premul {
            painter.paint_premultiplied(list, &mut out).expect("paint premul");
        } else {
            painter.paint(list, &mut out).expect("paint");
        }
        out
    }

    fn paint_fresh_with_fonts(list: &DisplayList, registry: Arc<FontRegistry>, premul: bool) -> Vec<u8> {
        let width = list.size().width.round().max(1.0) as usize;
        let height = list.size().height.round().max(1.0) as usize;
        let mut out = vec![0u8; width * height * 4];
        let mut painter = Painter::new();
        painter.set_font_registry(registry);
        if premul {
            painter.paint_premultiplied(list, &mut out).expect("paint premul");
        } else {
            painter.paint(list, &mut out).expect("paint");
        }
        out
    }

    fn text_display_item(engine: &SkiaTextEngine, label: &str, x: f32, y: f32, color: Color) -> DisplayItem {
        let style = ResolvedTextStyle { font_size: px(16.0), color, ..Default::default() };
        let utf16_end: u32 = label.chars().map(|c| c.len_utf16() as u32).sum();
        let text = AttributedText {
            text: label.to_owned(),
            spans: vec![TextSpan { start: 0, end: utf16_end, style }],
            ..Default::default()
        };
        let prepared = engine.prepare(&text);
        let box_size = Size::new(px(120.0), px(30.0));
        let layout = engine.layout(&prepared, box_size);
        DisplayItem::Text(TextItem {
            origin: Point::new(x, y),
            size: SceneSize::new(box_size.width.0, box_size.height.0),
            scale: 1.0,
            layout,
            text: Arc::new(text),
            color: None,
            opacity: 1.0,
            center_y: false,
        })
    }

    fn animated_scene(engine: &SkiaTextEngine, frame: u32, background: Rgba) -> DisplayList {
        let mut list = DisplayList::new(SceneSize::new(160.0, 120.0), 1.0, background);
        list.push(DisplayItem::FillRRect {
            rect: SceneRect::new(4.0, 4.0, 152.0, 112.0),
            radii: scene::Radii::uniform(12.0),
            paint: Fill::Linear(LinearGradient {
                start: Point::new(0.0, 0.0),
                end: Point::new(160.0, 120.0),
                stops: vec![
                    GradientStop::new(0.0, Rgba::new(20, 30, 60, 255)),
                    GradientStop::new(1.0, Rgba::new(45, 70, 110, 255)),
                ],
                repeat: None,
            }),
        });
        list.push(DisplayItem::Save);
        list.push(DisplayItem::Translate { x: 10.0, y: 12.0 });
        list.push(DisplayItem::BoxShadow(Shadow {
            rect: SceneRect::new(0.0, 0.0, 80.0, 40.0),
            radii: Radii::uniform(8.0),
            offset_x: 2.0,
            offset_y: 3.0,
            blur: 6.0,
            spread: 0.0,
            color: Rgba::new(0, 0, 0, 120),
            inset: false,
        }));
        list.push(DisplayItem::FillRRect {
            rect: SceneRect::new(0.0, 0.0, 80.0, 40.0),
            radii: Radii::uniform(8.0),
            paint: Fill::solid(Rgba::new(35, 95, 195, 220)),
        });
        list.push(DisplayItem::StrokeRRect {
            rect: SceneRect::new(0.0, 0.0, 80.0, 40.0),
            radii: Radii::uniform(8.0),
            stroke: BorderStroke::uniform(2.0, Rgba::new(255, 255, 255, 180)),
        });
        list.push(DisplayItem::Restore);
        list.push(DisplayItem::SaveLayerAlpha { alpha: 0.75 });
        list.push(text_display_item(engine, "Static Title", 14.0, 18.0, Color::rgba(240, 244, 255, 255)));
        list.push(DisplayItem::Restore);

        let x = 16.0 + (frame as f32) * 14.0;
        list.push(DisplayItem::FillRRect {
            rect: SceneRect::new(x, 66.0, 36.0, 28.0),
            radii: Radii::uniform(6.0),
            paint: Fill::solid(Rgba::new(240, 90, 50, 180)),
        });
        list.push(text_display_item(engine, &format!("F{frame}"), x + 4.0, 70.0, Color::rgba(255, 255, 255, 255)));
        list
    }

    #[test]
    fn static_prefix_cache_hits_and_is_bit_identical_for_unpremul_and_premul() {
        let engine = SkiaTextEngine::new();
        for (premul, background) in [
            (false, Rgba::new(10, 12, 16, 255)),
            (true, Rgba::new(10, 12, 16, 255)),
            (false, Rgba::TRANSPARENT),
            (true, Rgba::new(20, 40, 60, 128)),
        ] {
            let mut painter = Painter::new();
            let len = 160 * 120 * 4;
            let mut out = vec![0u8; len];
            for frame in 0..5 {
                let list = animated_scene(&engine, frame, background);
                if premul {
                    painter.paint_premultiplied(&list, &mut out).expect("paint premul");
                } else {
                    painter.paint(&list, &mut out).expect("paint");
                }
                let expected = paint_fresh(&list, premul);
                assert_eq!(out, expected, "frame {frame} differs (premul={premul})");
                match frame {
                    0 => {
                        assert_eq!(painter.prefix_snapshots, 0);
                        assert_eq!(painter.prefix_hits, 0);
                    }
                    1 => {
                        assert_eq!(painter.prefix_snapshots, 1);
                        assert_eq!(painter.prefix_hits, 0);
                    }
                    _ => {
                        assert_eq!(painter.prefix_snapshots, 1);
                        assert_eq!(painter.prefix_hits, (frame - 1) as usize);
                    }
                }
            }
        }
    }

    #[test]
    fn prefix_cache_skips_whole_frame_repeats_and_tiny_prefixes() {
        let engine = SkiaTextEngine::new();
        let whole_repeat = animated_scene(&engine, 0, Rgba::BLACK);
        let mut painter = Painter::new();
        let mut out = vec![0u8; 160 * 120 * 4];
        for _ in 0..3 {
            painter.paint(&whole_repeat, &mut out).expect("paint");
            assert_eq!(out, paint_fresh(&whole_repeat, false));
        }
        assert_eq!(painter.prefix_snapshots, 0);
        assert_eq!(painter.prefix_hits, 0);

        let mut tiny_painter = Painter::new();
        let mut tiny_out = vec![0u8; 64 * 64 * 4];
        for frame in 0..4 {
            let mut list = DisplayList::new(SceneSize::new(64.0, 64.0), 1.0, Rgba::BLACK);
            for i in 0..3 {
                list.push(DisplayItem::FillRect {
                    rect: SceneRect::new(i as f32 * 8.0, 4.0, 6.0, 6.0),
                    paint: Fill::solid(Rgba::WHITE),
                });
            }
            list.push(DisplayItem::FillRect {
                rect: SceneRect::new(frame as f32 * 8.0, 24.0, 12.0, 12.0),
                paint: Fill::solid(Rgba::new(255, 0, 0, 255)),
            });
            tiny_painter.paint(&list, &mut tiny_out).expect("paint tiny");
            assert_eq!(tiny_out, paint_fresh(&list, false));
        }
        assert_eq!(tiny_painter.prefix_snapshots, 0);
        assert_eq!(tiny_painter.prefix_hits, 0);
    }

    #[test]
    fn prefix_cache_respects_save_restore_and_root_transform_boundaries() {
        let mut painter = Painter::new();
        let mut out = vec![0u8; 64 * 64 * 4];
        for frame in 0..4 {
            let mut list = DisplayList::new(SceneSize::new(64.0, 64.0), 1.0, Rgba::BLACK);
            list.push(DisplayItem::Save);
            list.push(DisplayItem::Translate { x: 4.0, y: 4.0 });
            for i in 0..4 {
                list.push(DisplayItem::FillRect {
                    rect: SceneRect::new(i as f32 * 6.0, 0.0, 5.0, 5.0),
                    paint: Fill::solid(Rgba::new(80, 180, 255, 255)),
                });
            }
            list.push(DisplayItem::FillRect {
                rect: SceneRect::new(frame as f32 * 8.0, 16.0, 10.0, 10.0),
                paint: Fill::solid(Rgba::new(255, 120, 40, 255)),
            });
            list.push(DisplayItem::Restore);
            painter.paint(&list, &mut out).expect("paint open save");
            assert_eq!(out, paint_fresh(&list, false));
        }
        assert_eq!(painter.prefix_snapshots, 0);
        assert_eq!(painter.prefix_hits, 0);

        let mut root_painter = Painter::new();
        for frame in 0..4 {
            let mut list = DisplayList::new(SceneSize::new(64.0, 64.0), 1.0, Rgba::BLACK);
            list.push(DisplayItem::ClipRect(SceneRect::new(2.0, 2.0, 60.0, 60.0)));
            for i in 0..4 {
                list.push(DisplayItem::FillRect {
                    rect: SceneRect::new(i as f32 * 6.0, 0.0, 5.0, 5.0),
                    paint: Fill::solid(Rgba::new(80, 180, 255, 255)),
                });
            }
            list.push(DisplayItem::FillRect {
                rect: SceneRect::new(frame as f32 * 8.0, 16.0, 10.0, 10.0),
                paint: Fill::solid(Rgba::new(255, 120, 40, 255)),
            });
            root_painter.paint(&list, &mut out).expect("paint root clip");
            assert_eq!(out, paint_fresh(&list, false));
        }
        assert_eq!(root_painter.prefix_snapshots, 0);
        assert_eq!(root_painter.prefix_hits, 0);
    }

    #[test]
    fn prefix_cache_invalidates_on_key_changes_and_pixel_updates() {
        let registry = Arc::new(FontRegistry::new(false));
        let engine = SkiaTextEngine::with_fonts(registry.clone());
        let mut painter = Painter::new();
        painter.set_font_registry(registry.clone());

        let mut out_160 = vec![0u8; 160 * 120 * 4];
        for frame in 0..3 {
            let list = animated_scene(&engine, frame, Rgba::BLACK);
            painter.paint(&list, &mut out_160).expect("paint");
            assert_eq!(out_160, paint_fresh_with_fonts(&list, registry.clone(), false));
        }
        assert_eq!(painter.prefix_hits, 1);

        let hits_before = painter.prefix_hits;
        let bg_changed = animated_scene(&engine, 3, Rgba::new(30, 30, 30, 255));
        painter.paint(&bg_changed, &mut out_160).expect("paint changed bg");
        assert_eq!(painter.prefix_hits, hits_before);
        assert_eq!(out_160, paint_fresh_with_fonts(&bg_changed, registry.clone(), false));

        let premul_list = animated_scene(&engine, 4, Rgba::new(30, 30, 30, 255));
        painter.paint_premultiplied(&premul_list, &mut out_160).expect("paint premul");
        assert_eq!(painter.prefix_hits, hits_before);
        assert_eq!(out_160, paint_fresh_with_fonts(&premul_list, registry.clone(), true));

        let mut resized = DisplayList::new(SceneSize::new(120.0, 90.0), 1.0, Rgba::BLACK);
        resized.push(DisplayItem::FillRect {
            rect: SceneRect::new(0.0, 0.0, 40.0, 40.0),
            paint: Fill::solid(Rgba::WHITE),
        });
        let mut out_120 = vec![0u8; 120 * 90 * 4];
        painter.paint(&resized, &mut out_120).expect("paint resized");
        assert_eq!(painter.prefix_hits, hits_before);
        assert_eq!(out_120, paint_fresh(&resized, false));

        registry.register(include_bytes!("../../supermotion/tests/fixtures/fonts/Custom.ttf")).expect("register font");
        let font_v0 = animated_scene(&engine, 0, Rgba::BLACK);
        let mut font_v1_a = animated_scene(&engine, 1, Rgba::BLACK);
        font_v1_a.set_fonts(1);
        let mut font_v1_b = animated_scene(&engine, 2, Rgba::BLACK);
        font_v1_b.set_fonts(1);
        let mut font_v1_c = animated_scene(&engine, 3, Rgba::BLACK);
        font_v1_c.set_fonts(1);

        painter.paint(&font_v0, &mut out_160).expect("v0");
        let hits_before_font = painter.prefix_hits;
        painter.paint(&font_v1_a, &mut out_160).expect("v1 a");
        assert_eq!(painter.prefix_hits, hits_before_font);
        assert_eq!(out_160, paint_fresh_with_fonts(&font_v1_a, registry.clone(), false));
        painter.paint(&font_v1_b, &mut out_160).expect("v1 b");
        assert_eq!(out_160, paint_fresh_with_fonts(&font_v1_b, registry.clone(), false));
        painter.paint(&font_v1_c, &mut out_160).expect("v1 c");
        assert_eq!(painter.prefix_hits, hits_before_font + 1);
        assert_eq!(out_160, paint_fresh_with_fonts(&font_v1_c, registry.clone(), false));

        let mut px_painter = Painter::new();
        let mut px_out = vec![0u8; 64 * 64 * 4];
        let pixel_list = |rgba: [u8; 4], suffix_x: f32| {
            let mut list = DisplayList::new(SceneSize::new(64.0, 64.0), 1.0, Rgba::BLACK);
            list.push(DisplayItem::SaveLayerBlend { alpha: 0.9, blend: LayerBlend::Css(nsh_core::BlendMode::Normal) });
            list.push(DisplayItem::FillRect {
                rect: SceneRect::new(2.0, 2.0, 20.0, 20.0),
                paint: Fill::solid(Rgba::new(40, 80, 120, 255)),
            });
            list.push(DisplayItem::BackdropFilter { filters: vec![LayerFilter::Blur { sigma: 1.0 }], alpha: 0.5 });
            list.push(DisplayItem::Restore);
            list.push(DisplayItem::Restore);
            list.push(DisplayItem::Image(Box::new(ImageItem {
                rect: SceneRect::new(8.0, 8.0, 16.0, 16.0),
                radii: Radii::default(),
                key: Arc::from("shared-gpu-key"),
                data: None,
                fit: ImageFit::Stretch,
                natural_size: None,
                position_x: AxisPosition::CENTER,
                position_y: AxisPosition::CENTER,
                opacity: 1.0,
                tint: None,
                blur: 0.0,
                pixels: Some(Arc::new(Pixels {
                    width: 2,
                    height: 2,
                    rgba: Arc::new(rgba.repeat(4)).into(),
                    premultiplied: false,
                })),
            })));
            list.push(DisplayItem::FillRect {
                rect: SceneRect::new(suffix_x, 40.0, 10.0, 10.0),
                paint: Fill::solid(Rgba::WHITE),
            });
            list
        };
        let p0 = pixel_list([255, 0, 0, 255], 0.0);
        let p1 = pixel_list([255, 0, 0, 255], 10.0);
        let p1_hit = pixel_list([255, 0, 0, 255], 15.0);
        let p2 = pixel_list([0, 255, 0, 255], 20.0);
        px_painter.paint(&p0, &mut px_out).expect("p0");
        px_painter.paint(&p1, &mut px_out).expect("p1");
        assert_eq!(px_out, paint_fresh(&p1, false));
        px_painter.paint(&p1_hit, &mut px_out).expect("p1 hit");
        assert_eq!(px_painter.prefix_hits, 1);
        assert_eq!(px_out, paint_fresh(&p1_hit, false));
        px_painter.paint(&p2, &mut px_out).expect("p2");
        assert_eq!(px_painter.prefix_hits, 1);
        assert_eq!(px_out, paint_fresh(&p2, false));
    }

    fn gpu_painter() -> Option<Painter> {
        match Painter::with_gpu() {
            Ok(painter) => Some(painter),
            Err(error) => {
                if cfg!(target_os = "macos") {
                    panic!("a Mac has a Metal device: {error}");
                }
                None
            }
        }
    }

    fn psnr(a: &[u8], b: &[u8]) -> f64 {
        let squared: f64 = a.iter().zip(b).map(|(&x, &y)| (f64::from(x) - f64::from(y)).powi(2)).sum();
        let mse = squared / a.len() as f64;
        if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0 * 255.0 / mse).log10() }
    }

    fn ssim(a: &[u8], b: &[u8], width: usize, height: usize) -> f64 {
        let luma = |p: &[u8]| 0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2]);
        let (c1, c2) = ((0.01f64 * 255.0).powi(2), (0.03f64 * 255.0).powi(2));
        let mut total = 0.0;
        let mut windows = 0.0;
        for wy in (0..height.saturating_sub(7)).step_by(8) {
            for wx in (0..width.saturating_sub(7)).step_by(8) {
                let mut xs = [0.0; 64];
                let mut ys = [0.0; 64];
                for i in 0..64 {
                    let at = ((wy + i / 8) * width + wx + i % 8) * 4;
                    xs[i] = luma(&a[at..at + 4]);
                    ys[i] = luma(&b[at..at + 4]);
                }
                let (mx, my) = (xs.iter().sum::<f64>() / 64.0, ys.iter().sum::<f64>() / 64.0);
                let (mut vx, mut vy, mut cov) = (0.0, 0.0, 0.0);
                for i in 0..64 {
                    vx += (xs[i] - mx).powi(2) / 63.0;
                    vy += (ys[i] - my).powi(2) / 63.0;
                    cov += (xs[i] - mx) * (ys[i] - my) / 63.0;
                }
                total += ((2.0 * mx * my + c1) * (2.0 * cov + c2)) / ((mx * mx + my * my + c1) * (vx + vy + c2));
                windows += 1.0;
            }
        }
        total / windows
    }

    fn filtered_scene(frame: u32) -> DisplayList {
        let mut list = DisplayList::new(SceneSize::new(160.0, 120.0), 1.0, Rgba::new(12, 16, 24, 255));
        list.push(DisplayItem::BoxShadow(Shadow {
            rect: SceneRect::new(20.0, 20.0, 60.0, 40.0),
            radii: Radii::uniform(10.0),
            offset_x: 4.0,
            offset_y: 6.0,
            blur: 24.0,
            spread: 2.0,
            color: Rgba::new(0, 0, 0, 160),
            inset: false,
        }));
        list.push(DisplayItem::SaveLayerFilter { filters: vec![LayerFilter::Blur { sigma: 6.0 }] });
        list.push(DisplayItem::FillRRect {
            rect: SceneRect::new(20.0 + frame as f32 * 6.0, 20.0, 60.0, 40.0),
            radii: Radii::uniform(10.0),
            paint: Fill::solid(Rgba::new(240, 120, 40, 255)),
        });
        list.push(DisplayItem::Restore);
        list.push(DisplayItem::SaveLayerBlend { alpha: 1.0, blend: LayerBlend::Css(nsh_core::BlendMode::Normal) });
        list.push(DisplayItem::FillRect {
            rect: SceneRect::new(90.0, 60.0, 50.0, 40.0),
            paint: Fill::solid(Rgba::new(255, 255, 255, 90)),
        });
        list.push(DisplayItem::BackdropFilter { filters: vec![LayerFilter::Blur { sigma: 4.0 }], alpha: 1.0 });
        list.push(DisplayItem::Restore);
        list.push(DisplayItem::Restore);
        list
    }

    fn layered_scene(frame: u32) -> DisplayList {
        let mut list = DisplayList::new(SceneSize::new(200.0, 160.0), 1.0, Rgba::new(8, 10, 20, 255));
        list.push(DisplayItem::Save);
        list.push(DisplayItem::Translate { x: 20.37 + frame as f32 * 9.13, y: 20.25 });
        list.push(DisplayItem::SaveLayerAlpha { alpha: 0.6 });
        list.push(DisplayItem::SaveLayerFilter { filters: vec![LayerFilter::Blur { sigma: 9.0 }] });
        list.push(DisplayItem::FillRRect {
            rect: SceneRect::new(0.0, 0.0, 60.0, 60.0),
            radii: Radii::uniform(30.0),
            paint: Fill::solid(Rgba::new(14, 165, 233, 255)),
        });
        list.push(DisplayItem::Restore);
        list.push(DisplayItem::Restore);
        list.push(DisplayItem::Restore);
        list.push(DisplayItem::Save);
        list.push(DisplayItem::Translate { x: 30.5 + frame as f32 * 7.0, y: 96.0 });
        list.push(DisplayItem::SaveLayerFilter {
            filters: vec![LayerFilter::DropShadow {
                offset_x: 3.0,
                offset_y: 4.0,
                sigma: 2.0,
                color: Rgba::new(0, 0, 0, 170),
            }],
        });
        list.push(DisplayItem::FillRRect {
            rect: SceneRect::new(0.0, 0.0, 50.0, 30.0),
            radii: Radii::uniform(6.0),
            paint: Fill::solid(Rgba::new(240, 120, 40, 255)),
        });
        list.push(DisplayItem::StrokeRRect {
            rect: SceneRect::new(0.0, 0.0, 50.0, 30.0),
            radii: Radii::uniform(6.0),
            stroke: BorderStroke::uniform(2.0, Rgba::new(255, 255, 255, 200)),
        });
        list.push(DisplayItem::Restore);
        list.push(DisplayItem::Restore);
        list
    }

    fn painters_for_layers() -> Vec<(&'static str, Painter)> {
        let mut painters = vec![("cpu", Painter::new())];
        painters.extend(gpu_painter().map(|gpu| ("gpu", gpu)));
        painters
    }

    fn fresh_like(kind: &str) -> Painter {
        if kind == "gpu" { gpu_painter().expect("a GPU painter") } else { Painter::new() }
    }

    fn tile_layer(pixel_ratio: f32) -> DisplayList {
        const TILE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="12" viewBox="0 0 20 12"><rect x="2" y="2" width="14" height="8" fill="#3366ff"/></svg>"##;
        let mut list = DisplayList::new(SceneSize::new(120.0, 80.0), pixel_ratio, Rgba::BLACK);
        list.push(DisplayItem::Save);
        list.push(DisplayItem::Translate { x: 10.5, y: 8.0 });
        list.push(DisplayItem::SaveLayerFilter { filters: vec![LayerFilter::Blur { sigma: 1.5 }] });
        list.push(DisplayItem::Image(Box::new(ImageItem {
            rect: SceneRect::new(0.0, 0.0, 90.0, 60.0),
            radii: Radii::uniform(0.0),
            key: Arc::from("memory://ratio-tile"),
            data: Some(Arc::from(TILE.as_bytes())),
            fit: ImageFit::Center,
            natural_size: None,
            position_x: AxisPosition::CENTER,
            position_y: AxisPosition::CENTER,
            opacity: 1.0,
            tint: None,
            blur: 0.0,
            pixels: None,
        })));
        list.push(DisplayItem::Restore);
        list.push(DisplayItem::Restore);
        list
    }

    #[test]
    fn a_cached_layer_repaints_when_the_pixel_ratio_changes() {
        let mut painter = Painter::new();
        let mut out = vec![0u8; 120 * 80 * 4];
        let mut fresh = vec![0u8; out.len()];
        painter.paint(&tile_layer(1.0), &mut out).expect("a paint at 1x");
        painter.paint(&tile_layer(2.0), &mut out).expect("a paint at 2x");
        Painter::new().paint(&tile_layer(2.0), &mut fresh).expect("a fresh paint at 2x");
        assert_eq!(painter.layers.misses, 2, "a new pixel ratio misses");
        assert!(out == fresh, "the layer is painted at the new pixel ratio");
    }

    #[test]
    fn a_cached_layer_past_the_i32_range_lands_inside_where_a_direct_draw_does() {
        let far = |caching: bool| {
            let mut list = DisplayList::new(SceneSize::new(200.0, 160.0), 1.0, Rgba::new(8, 10, 20, 255));
            list.push(DisplayItem::Save);
            list.push(DisplayItem::Translate { x: -3.0e9, y: 20.0 });
            list.push(DisplayItem::SaveLayerFilter { filters: vec![LayerFilter::Blur { sigma: 9.0 }] });
            list.push(DisplayItem::FillRRect {
                rect: SceneRect::new(3.0e9, 0.0, 512.0, 60.0),
                radii: Radii::uniform(20.0),
                paint: Fill::solid(Rgba::new(14, 165, 233, 255)),
            });
            list.push(DisplayItem::Restore);
            list.push(DisplayItem::Restore);
            let mut painter = Painter::new();
            painter.set_layer_caching(caching);
            let mut out = vec![0u8; 200 * 160 * 4];
            painter.paint(&list, &mut out).expect("a paint");
            (out, painter.layers.misses)
        };
        let ((cached, misses), (direct, _)) = (far(true), far(false));
        assert_eq!(misses, 1, "the far layer goes through the cache");
        let inside = |pixels: &[u8]| -> Vec<u8> {
            pixels.as_chunks::<{ 200 * 4 }>().0.iter().flat_map(|row| row[20 * 4..].to_vec()).collect()
        };
        let worst = inside(&cached).iter().zip(&inside(&direct)).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
        assert!(worst <= 2, "the cached layer is off by up to {worst} away from its blurred edge");
    }

    #[test]
    fn a_translated_filtered_layer_renders_once_and_hits_afterwards() {
        let mut painter = Painter::new();
        let mut out = vec![0u8; 200 * 160 * 4];
        for frame in 0..5 {
            painter.paint(&layered_scene(frame), &mut out).expect("a paint");
        }
        assert_eq!((painter.layers.misses, painter.layers.hits), (2, 8));
        assert_eq!(painter.layers.len(), 2);
    }

    #[test]
    fn a_cached_layer_paints_the_same_bytes_cold_and_warm() {
        for (kind, mut warm) in painters_for_layers() {
            let mut out = vec![0u8; 200 * 160 * 4];
            let mut cold = vec![0u8; 200 * 160 * 4];
            for frame in 0..4 {
                warm.paint(&layered_scene(frame), &mut out).expect("a warm paint");
                fresh_like(kind).paint(&layered_scene(frame), &mut cold).expect("a cold paint");
                assert!(out == cold, "{kind} frame {frame}: a hit paints what a miss does");
            }
            assert!(warm.layers.hits >= 6, "{kind}: {} hits", warm.layers.hits);
        }
    }

    #[test]
    fn a_cached_layer_stays_within_50_db_of_painting_it_directly() {
        for (kind, mut cached) in painters_for_layers() {
            let mut direct = fresh_like(kind);
            direct.set_layer_caching(false);
            let mut a = vec![0u8; 200 * 160 * 4];
            let mut b = vec![0u8; 200 * 160 * 4];
            for frame in 0..4 {
                cached.paint(&layered_scene(frame), &mut a).expect("a cached paint");
                direct.paint(&layered_scene(frame), &mut b).expect("a direct paint");
                let (db, similar) = (psnr(&a, &b), ssim(&a, &b, 200, 160));
                let worst = a.iter().zip(&b).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0);
                // why: Skia's x86_64 CPU blur and bilinear sampling differ from direct save_layer by up to 3 at 53 dB.
                assert!(
                    db >= 50.0 && similar >= 0.999 && worst <= 4,
                    "{kind} frame {frame}: {db:.2} dB, SSIM {similar:.5}, off by up to {worst}"
                );
            }
            assert_eq!(direct.layers.hits + direct.layers.misses, 0);
        }
    }

    #[test]
    fn the_gpu_painter_matches_the_cpu_painter_within_psnr_and_ssim() {
        let Some(mut gpu) = gpu_painter() else {
            return;
        };
        let engine = SkiaTextEngine::new();
        let mut out = vec![0u8; 160 * 120 * 4];
        for frame in 0..3 {
            for list in [animated_scene(&engine, frame, Rgba::BLACK), filtered_scene(frame)] {
                gpu.paint(&list, &mut out).expect("a GPU paint");
                let cpu = paint_fresh(&list, false);
                let (db, similar) = (psnr(&out, &cpu), ssim(&out, &cpu, 160, 120));
                assert!(db >= 40.0 && similar >= 0.995, "frame {frame}: {db:.2} dB, SSIM {similar:.5}");
            }
        }
    }

    #[test]
    fn a_gpu_painter_with_its_prefix_cache_paints_the_bytes_a_fresh_one_does() {
        let Some(mut gpu) = gpu_painter() else {
            return;
        };
        let engine = SkiaTextEngine::new();
        let mut out = vec![0u8; 160 * 120 * 4];
        let mut fresh = vec![0u8; 160 * 120 * 4];
        for frame in 0..5 {
            let list = animated_scene(&engine, frame, Rgba::new(10, 12, 16, 255));
            gpu.paint(&list, &mut out).expect("a GPU paint");
            gpu_painter().expect("a second GPU painter").paint(&list, &mut fresh).expect("a fresh GPU paint");
            assert_eq!(out, fresh, "frame {frame}");
        }
        assert_eq!(gpu.prefix_hits, 3);
    }

    #[test]
    fn a_gpu_blend_of_one_sub_frame_is_that_frame() {
        let Some(mut gpu) = gpu_painter() else {
            return;
        };
        let list = filtered_scene(1);
        let mut painted = vec![0u8; 160 * 120 * 4];
        let mut blended = vec![0u8; 160 * 120 * 4];
        gpu.paint(&list, &mut painted).expect("a GPU paint");
        gpu.paint_blended(&[(list, 4)], 4, &mut blended).expect("a GPU blend");
        let worst = painted.iter().zip(&blended).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
        assert!(worst <= 1, "the blend differs by up to {worst}");
    }

    #[test]
    fn gpu_yuv_frames_match_the_cpu_conversion_of_the_premultiplied_paint_byte_for_byte() {
        let Some(mut gpu) = gpu_painter() else {
            return;
        };
        let (width, height) = (160usize, 120usize);
        for seed in 1..4 {
            let list = filtered_scene(seed);
            let mut premultiplied = vec![0u8; width * height * 4];
            gpu.paint_premultiplied(&list, &mut premultiplied).expect("a premultiplied GPU paint");
            for planar in [false, true] {
                let mut expected = vec![0u8; width * height * 3 / 2];
                let convert =
                    if planar { nsh_media::yuv420p_from_premultiplied } else { nsh_media::nv12_from_premultiplied };
                convert(&premultiplied, width, height, &mut expected).expect("a CPU conversion");
                let mut on_gpu = vec![0u8; expected.len()];
                assert!(gpu.paint_yuv(&list, planar, &mut on_gpu).expect("a GPU YUV paint"), "160x120 fits");
                let off = expected.iter().zip(&on_gpu).filter(|(a, b)| a != b).count();
                assert_eq!(off, 0, "seed {seed}, planar {planar}: {off} bytes differ");
            }
        }
        let mut odd = vec![0u8; 162 * 120 * 3 / 2];
        let mut list = DisplayList::new(scene::Size::new(162.0, 120.0), 1.0, Rgba::BLACK);
        list.push(DisplayItem::FillRect {
            rect: SceneRect::new(0.0, 0.0, 10.0, 10.0),
            paint: Fill::solid(Rgba::WHITE),
        });
        assert!(!gpu.paint_yuv(&list, true, &mut odd).expect("a refusal"), "a width off the 8 pixel blocks falls back");
    }

    #[test]
    fn a_painter_keeps_the_items_it_painted_without_copying_them() {
        let list = filtered_scene(1);
        let mut painter = Painter::new();
        let mut out = vec![0u8; 160 * 120 * 4];
        painter.paint(&list, &mut out).expect("a CPU paint");
        let held = painter.prev_list.as_ref().expect("the painted list").items.clone();
        assert!(Arc::ptr_eq(&held, &list.shared_items()), "the painter shares the list's items");
    }

    fn blend_parts(count: u32) -> (Vec<(DisplayList, u32)>, u32) {
        let parts: Vec<_> = (0..count).map(|index| (layered_scene(index), 1 + index % 3)).collect();
        let total = parts.iter().map(|(_, weight)| weight).sum();
        (parts, total)
    }

    fn cpu_blend(parts: &[(DisplayList, u32)], total: u32) -> Vec<u8> {
        let mut painter = Painter::new();
        let mut frame = vec![0u8; 200 * 160 * 4];
        let mut sums = vec![0u32; frame.len()];
        for (list, weight) in parts {
            painter.paint(list, &mut frame).expect("a CPU paint");
            crate::blend::accumulate(&frame, *weight, &mut sums, false);
        }
        crate::blend::resolve(&sums, total, &mut frame);
        frame
    }

    #[test]
    fn the_gpu_blend_stays_within_45_db_of_the_cpu_blend() {
        let Some(mut gpu) = gpu_painter() else {
            return;
        };
        let (width, height) = (200usize, 160usize);
        for count in [1, 3, 9, 16] {
            let (parts, total) = blend_parts(count);
            let expected = cpu_blend(&parts, total);
            let mut blended = vec![0u8; expected.len()];
            gpu.paint_blended(&parts, total, &mut blended).expect("a GPU blend");
            let (db, similar) = (psnr(&blended, &expected), ssim(&blended, &expected, width, height));
            assert!(db >= 45.0 && similar >= 0.997, "{count} sub-frames: {db:.2} dB, SSIM {similar:.5}");
            let mut cpu_yuv = vec![0u8; width * height * 3 / 2];
            nsh_media::yuv420p_from_straight(&expected, width, height, &mut cpu_yuv).expect("a CPU conversion");
            let mut gpu_yuv = vec![0u8; cpu_yuv.len()];
            assert!(gpu.paint_blended_yuv(&parts, total, true, &mut gpu_yuv).expect("a YUV GPU blend"));
            let db = psnr(&gpu_yuv, &cpu_yuv);
            assert!(db >= 45.0, "{count} sub-frames in YUV: {db:.2} dB");
        }
    }

    #[test]
    fn gpu_blends_are_bit_identical_on_one_thread_and_on_four() {
        let Some(mut alone) = gpu_painter() else {
            return;
        };
        let counts = [1u32, 3, 5, 9, 16];
        let blend = |painter: &mut Painter, count: u32| {
            let (parts, total) = blend_parts(count);
            let mut rgba = vec![0u8; 200 * 160 * 4];
            let mut yuv = vec![0u8; 200 * 160 * 3 / 2];
            painter.paint_blended(&parts, total, &mut rgba).expect("an RGBA GPU blend");
            assert!(painter.paint_blended_yuv(&parts, total, false, &mut yuv).expect("a YUV GPU blend"));
            (rgba, yuv)
        };
        let expected: Vec<_> = counts.iter().map(|&count| blend(&mut alone, count)).collect();
        std::thread::scope(|scope| {
            for shift in 0..4 {
                let (expected, blend) = (&expected, &blend);
                scope.spawn(move || {
                    let mut painter = gpu_painter().expect("a GPU painter");
                    for step in 0..counts.len() * 2 {
                        let index = (step + shift) % counts.len();
                        let got = blend(&mut painter, counts[index]);
                        assert!(got == expected[index], "thread {shift}: {} sub-frames differ", counts[index]);
                    }
                });
            }
        });
    }

    #[test]
    fn a_gpu_blend_that_fails_mid_batch_flushes_what_it_drew() {
        let Some(mut gpu) = gpu_painter() else {
            return;
        };
        let (mut parts, total) = blend_parts(5);
        parts[3].0.set_fonts(99);
        let mut out = vec![0u8; 200 * 160 * 4];
        assert!(gpu.paint_blended(&parts, total, &mut out).is_err());
        assert_eq!(gpu.lane.as_ref().expect("a lane").unflushed, 0, "every wrapped sub-frame is flushed");
        let (parts, total) = blend_parts(5);
        let mut fresh = vec![0u8; out.len()];
        gpu.paint_blended(&parts, total, &mut out).expect("a GPU blend after a failure");
        gpu_painter().expect("a GPU painter").paint_blended(&parts, total, &mut fresh).expect("a fresh GPU blend");
        assert!(out == fresh, "a blend after a failure paints what a fresh painter does");
    }

    #[test]
    fn a_gpu_yuv_blend_is_the_cpu_conversion_of_its_rgba_blend_byte_for_byte() {
        let Some(mut gpu) = gpu_painter() else {
            return;
        };
        let (width, height) = (200usize, 160usize);
        for count in [1, 3, 5, 8, 9, 16] {
            let (parts, total) = blend_parts(count);
            let mut straight = vec![0u8; width * height * 4];
            gpu.paint_blended(&parts, total, &mut straight).expect("an RGBA GPU blend");
            for planar in [false, true] {
                let mut expected = vec![0u8; width * height * 3 / 2];
                let convert = if planar { nsh_media::yuv420p_from_straight } else { nsh_media::nv12_from_straight };
                convert(&straight, width, height, &mut expected).expect("a CPU conversion");
                let mut on_gpu = vec![0u8; expected.len()];
                assert!(gpu.paint_blended_yuv(&parts, total, planar, &mut on_gpu).expect("a YUV GPU blend"));
                let off = expected.iter().zip(&on_gpu).filter(|(a, b)| a != b).count();
                assert_eq!(off, 0, "{count} sub-frames, planar {planar}: {off} bytes differ");
            }
        }
    }

    fn shader_item(source: &str, role: ShaderRole, width: f32, height: f32) -> scene::ShaderItem {
        let shader = Shader::compile(source).expect("the program compiles");
        let layer = ShaderLayer::new(shader, &[], &mut Vec::new()).with_role(role).with_progress(Percentage(0.5), None);
        scene::ShaderItem {
            shader: layer.shader.clone(),
            words: layer.uniforms.clone(),
            size: SceneSize::new(width, height),
            scale: 1.0,
            time_s: 0.0,
            progress: layer.progress.0,
            overflow: 0.0,
            render_scale: 1.0,
            role: layer.role,
            from: None,
            clear: Rgba::TRANSPARENT,
        }
    }

    fn shader_scene(frame: u32) -> DisplayList {
        let shift = frame as f32 * 7.0;
        let mut list = DisplayList::new(SceneSize::new(160.0, 120.0), 1.0, Rgba::new(12, 16, 24, 255));
        list.push(DisplayItem::FillRRect {
            rect: SceneRect::new(4.0 + shift, 6.0, 70.0, 50.0),
            radii: Radii::uniform(12.0),
            paint: Fill::solid(Rgba::new(240, 120, 40, 255)),
        });
        let backdrop = shader_item(
            "fn shade(uv: vec2f) -> vec4f { return vec4f(1.0 - sample_backdrop(uv).rgb, 1.0); }",
            ShaderRole::Fill,
            60.0,
            40.0,
        );
        list.push(DisplayItem::Save);
        list.push(DisplayItem::Translate { x: 10.0, y: 10.0 });
        list.push(DisplayItem::ShaderBackdrop { item: Box::new(backdrop.clone()) });
        list.push(DisplayItem::ShaderFill { item: Box::new(backdrop), radii: Radii::uniform(8.0) });
        list.push(DisplayItem::Restore);
        let mut effect = shader_item(
            "fn shade(uv: vec2f) -> vec4f { let c = sample_content(uv); return vec4f(c.g, c.b, c.r, c.a); }",
            ShaderRole::Effect,
            60.0,
            50.0,
        );
        effect.overflow = 4.0;
        list.push(DisplayItem::Save);
        list.push(DisplayItem::Translate { x: 86.0, y: 8.0 });
        list.push(DisplayItem::SaveLayerShader { item: Box::new(effect) });
        list.push(DisplayItem::FillRRect {
            rect: SceneRect::new(shift * 0.5, 4.0, 44.0, 40.0),
            radii: Radii::uniform(14.0),
            paint: Fill::solid(Rgba::new(56, 189, 248, 255)),
        });
        list.push(DisplayItem::RestoreLayer);
        list.push(DisplayItem::Restore);
        let mut before = DisplayList::new(SceneSize::new(120.0, 48.0), 1.0, Rgba::TRANSPARENT);
        before.push(DisplayItem::FillRRect {
            rect: SceneRect::new(0.0, 0.0, 120.0, 48.0),
            radii: Radii::uniform(10.0),
            paint: Fill::solid(Rgba::new(120, 40, 220, 255)),
        });
        let mut transition = shader_item(
            "fn shade(uv: vec2f) -> vec4f { return mix(sample_from(uv), sample_to(uv), uv.x); }",
            ShaderRole::Transition,
            120.0,
            48.0,
        );
        transition.from = Some(Arc::new(before));
        list.push(DisplayItem::Save);
        list.push(DisplayItem::Translate { x: 20.0, y: 64.0 });
        list.push(DisplayItem::SaveLayerShader { item: Box::new(transition) });
        list.push(DisplayItem::FillRect {
            rect: SceneRect::new(shift, 0.0, 80.0, 48.0),
            paint: Fill::solid(Rgba::new(40, 220, 120, 255)),
        });
        list.push(DisplayItem::RestoreLayer);
        list.push(DisplayItem::Restore);
        list
    }

    #[test]
    fn a_gpu_painter_composites_shader_frames_without_reading_them_back() {
        let Some(mut gpu) = gpu_painter() else {
            return;
        };
        let shaders = Gpu::lazy();
        gpu.set_gpu(Arc::clone(&shaders));
        let mut cpu = Painter::new();
        cpu.set_gpu(Arc::clone(&shaders));
        let (mut out, mut expected, mut fresh) =
            (vec![0u8; 160 * 120 * 4], vec![0u8; 160 * 120 * 4], vec![0u8; 160 * 120 * 4]);
        for frame in 0..3 {
            let list = shader_scene(frame);
            gpu.paint(&list, &mut out).expect("a GPU paint");
            cpu.paint(&list, &mut expected).expect("a CPU paint");
            let (db, similar) = (psnr(&out, &expected), ssim(&out, &expected, 160, 120));
            assert!(db >= 40.0 && similar >= 0.995, "frame {frame}: {db:.2} dB, SSIM {similar:.5}");
            let mut other = gpu_painter().expect("a second GPU painter");
            other.set_gpu(Arc::clone(&shaders));
            other.paint(&list, &mut fresh).expect("a fresh GPU paint");
            assert_eq!(out, fresh, "frame {frame} is deterministic");
        }
        assert_eq!(gpu.shader_readbacks, 0, "the GPU painter keeps every shader picture on the GPU");
        assert!(cpu.shader_readbacks > 0);
    }

    #[test]
    fn a_cpu_painter_does_not_blend() {
        let list = filtered_scene(0);
        let mut out = vec![0u8; 160 * 120 * 4];
        let error = Painter::new().paint_blended(&[(list, 1)], 1, &mut out).expect_err("a CPU painter refuses");
        assert_eq!(error.code(), crate::code::GPU_RENDERER);
    }
    struct Resident {
        calls: std::sync::atomic::AtomicUsize,
        answer: Result<wgpu::Texture, String>,
    }

    impl TextureSource for Resident {
        fn texture(&self, _pixels: &Arc<Pixels>, _shared: &SharedGpuContext) -> Option<Result<wgpu::Texture, String>> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Some(self.answer.clone())
        }
    }

    fn resident(
        painter: &mut Painter,
        answer: impl FnOnce(&wgpu::Device) -> Result<wgpu::Texture, String>,
    ) -> Arc<Resident> {
        let device = painter.lane_mut().shared().device();
        let source = Arc::new(Resident { calls: Default::default(), answer: answer(device) });
        painter.set_texture_source(source.clone());
        source
    }

    fn picture_texture(device: &wgpu::Device) -> Result<wgpu::Texture, String> {
        Ok(device.create_texture(&wgpu::TextureDescriptor {
            label: Some("a resident picture"),
            size: wgpu::Extent3d { width: 4, height: 4, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: crate::gpu::SHARED_TEXTURE_USAGES,
            view_formats: &[],
        }))
    }

    fn resident_image_list() -> DisplayList {
        let mut list = DisplayList::new(SceneSize::new(16.0, 16.0), 1.0, Rgba::BLACK);
        list.push(DisplayItem::Image(Box::new(ImageItem {
            rect: SceneRect::new(0.0, 0.0, 16.0, 16.0),
            radii: Radii::default(),
            key: Arc::from("a resident picture"),
            data: None,
            fit: ImageFit::Stretch,
            natural_size: None,
            position_x: AxisPosition::CENTER,
            position_y: AxisPosition::CENTER,
            opacity: 1.0,
            tint: None,
            blur: 0.0,
            pixels: Some(Arc::new(Pixels {
                width: 4,
                height: 4,
                rgba: Arc::new(vec![255; 64]).into(),
                premultiplied: true,
            })),
        })));
        list
    }

    #[test]
    fn a_texture_source_that_fails_fails_the_gpu_paint() {
        let Some(mut gpu) = gpu_painter() else {
            return;
        };
        resident(&mut gpu, |_| Err("the scene's texture is gone".to_owned()));
        let error = gpu.paint(&resident_image_list(), &mut vec![0u8; 16 * 16 * 4]).expect_err("the paint fails");
        assert_eq!(error.code(), crate::code::GPU_RENDERER);
        assert!(error.to_string().contains("the scene's texture is gone"), "{error}");
    }

    #[test]
    fn a_resident_image_is_asked_for_its_texture_once_a_frame() {
        let Some(mut gpu) = gpu_painter() else {
            return;
        };
        let source = resident(&mut gpu, picture_texture);
        gpu.paint(&resident_image_list(), &mut vec![0u8; 16 * 16 * 4]).expect("a GPU paint");
        assert_eq!(source.calls.load(std::sync::atomic::Ordering::Relaxed), 1);
    }

    #[test]
    fn a_failed_gpu_paint_lets_go_of_the_textures_it_borrowed() {
        let Some(mut gpu) = gpu_painter() else {
            return;
        };
        resident(&mut gpu, picture_texture);
        let mut list = resident_image_list();
        list.push(DisplayItem::RestoreLayer);
        gpu.paint(&list, &mut vec![0u8; 16 * 16 * 4]).expect_err("a RestoreLayer with no layer fails");
        assert!(gpu.lane_mut().held.is_empty(), "{} textures held", gpu.lane_mut().held.len());
    }

    #[test]
    fn a_gpu_blend_ends_one_frame_for_all_its_sub_frames() {
        let Some(mut gpu) = gpu_painter() else {
            return;
        };
        let parts: Vec<(DisplayList, u32)> = (0..4).map(|frame| (filtered_scene(frame), 1)).collect();
        gpu.paint_blended(&parts, 4, &mut vec![0u8; 160 * 120 * 4]).expect("a GPU blend");
        assert_eq!(gpu.lane_mut().frame, 1);
    }
    #[test]
    fn a_gpu_lane_hands_a_picture_texture_out_again_once_its_frame_is_over() {
        let Some(mut gpu) = gpu_painter() else {
            return;
        };
        let lane = gpu.lane_mut();
        let first = lane.shared_texture((8, 8));
        lane.release_held();
        assert_eq!(lane.shared_texture((8, 8)), first);
        assert_ne!(lane.shared_texture((8, 8)), first, "a texture in use this frame is not handed out twice");
    }

    #[test]
    fn unrepeated_filtered_layers_in_gpu_blend_skip_layer_cache_and_match_uncached() {
        let Some(mut gpu) = gpu_painter() else {
            return;
        };
        let parts: Vec<(DisplayList, u32)> = (0..4)
            .map(|i| {
                let mut list = DisplayList::new(SceneSize::new(200.0, 140.0), 1.0, Rgba::BLACK);
                list.push(DisplayItem::Save);
                list.push(DisplayItem::FillRect {
                    rect: SceneRect::new(0.0, 0.0, 200.0, 140.0),
                    paint: Fill::Solid(Rgba::new(4, 7, 16, 255)),
                });
                list.push(DisplayItem::Save);
                list.push(DisplayItem::Translate { x: 20.0 + i as f32 * 6.5, y: 20.0 });
                list.push(DisplayItem::SaveLayerAlpha { alpha: 0.5 });
                list.push(DisplayItem::SaveLayerFilter { filters: vec![LayerFilter::Blur { sigma: 10.0 }] });
                list.push(DisplayItem::FillRRect {
                    rect: SceneRect::new(0.0, 0.0, 40.0, 40.0),
                    radii: Radii::uniform(20.0),
                    paint: Fill::Solid(Rgba::new(14, 165, 233, 255)),
                });
                list.push(DisplayItem::Restore);
                list.push(DisplayItem::Restore);
                list.push(DisplayItem::Restore);
                list.push(DisplayItem::Save);
                list.push(DisplayItem::Translate { x: 80.5 + i as f32 * 3.25, y: 30.0 });
                list.push(DisplayItem::SaveLayerFilter {
                    filters: vec![
                        LayerFilter::Blur { sigma: 2.0 + i as f32 * 1.5 },
                        LayerFilter::DropShadow {
                            offset_x: -4.0 + i as f32 * 2.0,
                            offset_y: 6.0,
                            sigma: 5.0,
                            color: Rgba::new(0, 0, 0, 180),
                        },
                    ],
                });
                list.push(DisplayItem::FillRect {
                    rect: SceneRect::new(0.0, 0.0, 60.0, 60.0),
                    paint: Fill::Solid(Rgba::new(240, 100, 60, 255)),
                });
                list.push(DisplayItem::Restore);
                list.push(DisplayItem::Restore);
                list.push(DisplayItem::Restore);
                (list, 1)
            })
            .collect();
        let mut out_cached = vec![0u8; 200 * 140 * 4];
        gpu.paint_blended(&parts, 4, &mut out_cached).expect("blended");
        assert_eq!(gpu.layers.len(), 1, "only the repeated orb layer enters LayerCache, not the 4 animated layers");
        assert_eq!(gpu.layers.hits, 3, "the repeated orb hits on subframes 1..4");

        let Some(mut baseline) = gpu_painter() else {
            return;
        };
        baseline.set_layer_caching(false);
        let mut out_base = vec![0u8; 200 * 140 * 4];
        baseline.paint_blended(&parts, 4, &mut out_base).expect("baseline blended");
        let max_diff = out_cached.iter().zip(&out_base).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
        let mse: f64 =
            out_cached.iter().zip(&out_base).map(|(&a, &b)| (f64::from(a) - f64::from(b)).powi(2)).sum::<f64>()
                / out_cached.len() as f64;
        let psnr = if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0 * 255.0 / mse).log10() };
        assert!(psnr >= 50.0 && max_diff <= 4, "vs uncached blend: {psnr:.2} dB, max diff {max_diff}");
    }

    #[test]
    fn pack_atlas_shelves_ignores_unpacked_wrapped_shelf() {
        let sizes = [(600u32, 600u32), (600, 600)];
        let (placed, used_w, used_h) = pack_atlas_shelves(&sizes, 1000, 1000);
        assert_eq!(placed.len(), 1);
        assert_eq!(used_w, 600);
        assert_eq!(used_h, 600);
    }

    #[test]
    fn a_transition_paints_its_from_picture_once_for_all_its_frames() {
        let shaders = Gpu::lazy();
        if !shaders.available() {
            return;
        }
        let mut cpu = Painter::new();
        cpu.set_gpu(Arc::clone(&shaders));
        let mut out = vec![0u8; 160 * 120 * 4];
        cpu.paint(&shader_scene(0), &mut out).expect("a CPU paint");
        let first = cpu.shader_readbacks;
        cpu.paint(&shader_scene(1), &mut out).expect("a CPU paint");
        assert_eq!(cpu.shader_readbacks - first, first - 1, "the second frame reuses the from picture");
        let mut fresh = Painter::new();
        fresh.set_gpu(shaders);
        let mut expected = vec![0u8; 160 * 120 * 4];
        fresh.paint(&shader_scene(1), &mut expected).expect("a fresh CPU paint");
        assert_eq!(out, expected);
    }

    #[test]
    fn large_glyph_counter_on_gpu_is_bit_identical_warm_and_cold() {
        let Some(_) = gpu_painter() else {
            return;
        };
        let engine = SkiaTextEngine::new();
        let make_text = |label: &str, font_size: f32, x: f32, y: f32| {
            let utf16_end: u32 = label.chars().map(|c| c.len_utf16() as u32).sum();
            let style = ResolvedTextStyle {
                font_size: px(font_size),
                color: nsh_core::Color::rgba(255, 255, 255, 255),
                font_weight: 700,
                font_family: Some(nsh_core::FontFamily::new("Inter")),
                ..Default::default()
            };
            let text = AttributedText {
                text: label.to_owned(),
                spans: vec![TextSpan { start: 0, end: utf16_end, style }],
                ..Default::default()
            };
            let prepared = engine.prepare(&text);
            let box_size = Size::new(px(640.0), px(360.0));
            let layout = engine.layout(&prepared, box_size);
            DisplayItem::Text(TextItem {
                origin: Point::new(x, y),
                size: SceneSize::new(box_size.width.0, box_size.height.0),
                scale: 1.0,
                layout,
                text: Arc::new(text),
                color: None,
                opacity: 1.0,
                center_y: false,
            })
        };

        let check = |name: &str, width: usize, height: usize, build: &dyn Fn(u32) -> DisplayList| {
            let mut warm = gpu_painter().expect("warm gpu painter");
            let mut cold = gpu_painter().expect("cold gpu painter");
            let mut warm_buf = vec![0u8; width * height * 4];
            for frame in 0..=207u32 {
                warm.paint(&build(frame), &mut warm_buf).expect("warm paint");
            }
            let mut cold_buf = vec![0u8; width * height * 4];
            cold.paint(&build(207), &mut cold_buf).expect("cold paint");
            let diff = warm_buf.iter().zip(&cold_buf).filter(|(a, b)| a != b).count();
            assert_eq!(diff, 0, "{name}: warm vs cold GPU frame 207 differed in {diff} bytes");
        };

        check("rotated-248", 720, 400, &|frame| {
            let mut list = DisplayList::new(SceneSize::new(720.0, 400.0), 1.0, Rgba::new(10, 12, 18, 255));
            let val = ((frame * 76) / 207).min(76);
            list.push(DisplayItem::Save);
            let mut m = nsh_scene::display::Matrix::IDENTITY;
            let a = (frame as f32 * 0.002).sin() * 0.05;
            m.0[0] = a.cos();
            m.0[1] = a.sin();
            m.0[4] = -a.sin();
            m.0[5] = a.cos();
            list.push(DisplayItem::Concat(m));
            list.push(make_text(&format!("{val}"), 248.0, 60.0, 40.0));
            list.push(DisplayItem::Restore);
            list
        });

        check("dpr2-248", 360, 200, &|frame| {
            let mut list = DisplayList::new(SceneSize::new(360.0, 200.0), 2.0, Rgba::new(10, 12, 18, 255));
            let val = ((frame * 76) / 207).min(76);
            list.push(make_text(&format!("{val}"), 248.0, 10.0, 10.0));
            list
        });
    }
}
