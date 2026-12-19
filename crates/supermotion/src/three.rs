use std::collections::{BTreeMap, HashMap};
use std::io::Write as _;
use std::path::{Component, Path};
use std::sync::{
    Arc, LazyLock, Mutex, OnceLock, PoisonError, RwLock, Weak,
    atomic::{AtomicUsize, Ordering},
};

use base64::Engine as _;
use glam::Vec2;
use nsh_media::{Frame, FrameSize, encode_png};
use nsh_render::{FontRegistry, SharedGpuContext, TextureSource, rasterize_svg};
use nsh_scene::{
    DisplayItem, DisplayList,
    display::{ImageItem, PixelBytes, Pixels, Size},
};
use rustc_hash::FxHashMap;
use supermotion_3d::{
    Assets, ClipSelector, EnvMap, Lut3D, Mesh, MeshCache, MeshKey, ModelAsset, ModelPart, Scene, SvgEmbed, Texture,
    gpu::GpuRenderer,
};

use crate::{Error, assets::AssetResolver, kit::SharedFonts, render::Renderer, render::resolve_media};

pub(crate) const CARRIER: &str = "asset:/.supermotion-3d/";
pub(crate) const RESOLVED: &str = "supermotion-3d:";

const MAX_DESCRIPTIONS: usize = 128;
const MAX_DESCRIPTION_BYTES: usize = 64 << 20;
pub(crate) const MAX_SCENE_BYTES: usize = 8 << 20;
const MAX_RENDERED: usize = 8;
const MAX_MESHES: usize = 256;
const MAX_SVG_TEXTURES: usize = 64;
const MAX_SCENE_TEXTURES: usize = 32;
const MAX_TEXTURE_CACHE_BYTES: usize = 256 << 20;
const MAX_NESTING_DEPTH: u8 = 6;
const MAX_MOTION_BLUR_SAMPLES: usize = supermotion_3d::MotionBlur::MAX_SAMPLES as usize;
const FIRST_PRUNE: usize = 16;

pub(crate) type Outline = Arc<[Vec<Vec2>]>;

static GPU_PICTURES: LazyLock<Mutex<GpuPictures>> = LazyLock::new(Mutex::default);
static RENDERER: OnceLock<Result<Arc<GpuRenderer>, String>> = OnceLock::new();

#[derive(Default)]
struct GpuPictures {
    held: FxHashMap<usize, (Weak<Pixels>, Arc<GpuPicture>)>,
    prune_at: usize,
}

#[derive(Clone)]
enum StoredScene {
    Single(Arc<str>),
    Multi(Arc<[Arc<str>]>),
}

struct LazyScene {
    stored: StoredScene,
    assets: Arc<SceneAssets>,
    parsed_cpu: OnceLock<Result<Arc<[Arc<Scene>]>, String>>,
    parsed_gpu: OnceLock<Result<Arc<[Arc<Scene>]>, String>>,
}

impl LazyScene {
    fn new(stored: StoredScene, assets: Arc<SceneAssets>) -> Self {
        Self { stored, assets, parsed_cpu: OnceLock::new(), parsed_gpu: OnceLock::new() }
    }

    fn get(&self, gpu: Option<&SharedGpuContext>) -> Result<Arc<[Arc<Scene>]>, String> {
        let cell = if gpu.is_some() { &self.parsed_gpu } else { &self.parsed_cpu };
        cell.get_or_init(|| parse_stored(&self.stored, &self.assets, gpu)).clone()
    }

    fn get_prepared_gpu(&self) -> Result<Arc<[Arc<Scene>]>, String> {
        self.parsed_gpu
            .get()
            .ok_or_else(|| "Scene3D: GPU scene was not prepared before paint; call prepare_list first".to_owned())?
            .clone()
    }
}

fn parse_stored(
    stored: &StoredScene,
    assets: &Arc<SceneAssets>,
    gpu: Option<&SharedGpuContext>,
) -> Result<Arc<[Arc<Scene>]>, String> {
    let mut loader = SharedLoader { assets, gpu, depth: 0, max_subtree_depth: 0 };
    match stored {
        StoredScene::Single(description) => {
            let scene = supermotion_3d::parse_scene(description, &mut loader)
                .map(Arc::new)
                .map_err(|error| error.message().to_owned())?;
            Ok(Arc::from([scene]))
        }
        StoredScene::Multi(descriptions) => {
            let mut parsed_cache: FxHashMap<&str, Arc<Scene>> = FxHashMap::default();
            let mut scenes = Vec::with_capacity(descriptions.len());
            for description in descriptions.iter() {
                if let Some(existing) = parsed_cache.get(description.as_ref()) {
                    scenes.push(existing.clone());
                    continue;
                }
                let scene = supermotion_3d::parse_scene(description, &mut loader)
                    .map(Arc::new)
                    .map_err(|error| error.message().to_owned())?;
                parsed_cache.insert(description.as_ref(), scene.clone());
                scenes.push(scene);
            }
            Ok(Arc::from(scenes))
        }
    }
}

struct GpuPicture {
    scene: Arc<LazyScene>,
    width: u32,
    height: u32,
    texture: OnceLock<Result<wgpu::Texture, String>>,
}

impl Drop for GpuPicture {
    fn drop(&mut self) {
        if let Some(Ok(texture)) = self.texture.take()
            && let Some(Ok(renderer)) = RENDERER.get()
        {
            renderer.recycle(texture);
        }
    }
}

pub(crate) fn prepare_list(list: &DisplayList, gpu: Option<&SharedGpuContext>) -> Result<(), Error> {
    let mut failure: Option<Error> = None;
    list.visit(&mut |item| {
        if failure.is_some() {
            return;
        }
        let DisplayItem::Image(image) = item else {
            return;
        };
        if !image.key.starts_with(RESOLVED) {
            return;
        }
        let Some(pixels) = &image.pixels else {
            return;
        };
        let picture = GPU_PICTURES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .held
            .get(&(Arc::as_ptr(pixels) as usize))
            .filter(|(held, _)| held.upgrade().is_some_and(|held| Arc::ptr_eq(&held, pixels)))
            .map(|(_, picture)| picture.clone());
        if let Some(picture) = picture
            && let Err(message) = picture.scene.get(gpu)
        {
            failure = Some(Error::invalid(message));
        }
    });
    match failure {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

pub(crate) struct ThreeTextures;

impl TextureSource for ThreeTextures {
    fn texture(&self, pixels: &Arc<Pixels>, shared: &SharedGpuContext) -> Option<Result<wgpu::Texture, String>> {
        let picture = GPU_PICTURES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .held
            .get(&(Arc::as_ptr(pixels) as usize))
            .filter(|(held, _)| held.upgrade().is_some_and(|held| Arc::ptr_eq(&held, pixels)))
            .map(|(_, picture)| picture.clone())?;
        Some(picture.texture.get_or_init(|| render_on_gpu(&picture, shared)).clone())
    }
}

fn render_on_gpu(picture: &GpuPicture, shared: &SharedGpuContext) -> Result<wgpu::Texture, String> {
    // why: TextureSource::texture runs inside Painter's Vulkan queue lock, so parsing must happen earlier in prepare_list.
    let scenes = picture.scene.get_prepared_gpu()?;
    let renderer = RENDERER
        .get_or_init(|| {
            GpuRenderer::new(shared.device(), shared.queue()).map(Arc::new).map_err(|error| error.message().to_owned())
        })
        .clone()?;
    // why: the encode lock is taken inside the queue lock, never the other way, so Vulkan workers cannot deadlock.
    let _queue = shared.lock_queue();
    let image = if scenes.len() == 1 {
        renderer.encode_and_submit(&scenes[0], picture.width, picture.height)
    } else {
        let refs: Vec<&Scene> = scenes.iter().map(Arc::as_ref).collect();
        renderer.encode_and_submit_scenes(&refs, picture.width, picture.height)
    }
    .map_err(|error| error.message().to_owned())?;
    Ok(image.texture)
}

fn hold_for_gpu(pixels: &Arc<Pixels>, scene: Arc<LazyScene>) {
    let mut pictures = GPU_PICTURES.lock().unwrap_or_else(PoisonError::into_inner);
    if pictures.held.len() >= pictures.prune_at {
        pictures.held.retain(|_, (held, _)| held.strong_count() > 0);
        pictures.prune_at = (pictures.held.len() * 2).max(FIRST_PRUNE);
    }
    let picture = GpuPicture { scene, width: pixels.width, height: pixels.height, texture: OnceLock::new() };
    pictures.held.insert(Arc::as_ptr(pixels) as usize, (Arc::downgrade(pixels), Arc::new(picture)));
}

struct Lru<V> {
    entries: FxHashMap<String, (V, u64)>,
    order: BTreeMap<u64, String>,
    clock: u64,
}

impl<V> Default for Lru<V> {
    fn default() -> Self {
        Self { entries: FxHashMap::default(), order: BTreeMap::new(), clock: 0 }
    }
}

impl<V> Lru<V> {
    fn len(&self) -> usize {
        self.entries.len()
    }

    fn contains_key(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    fn get(&mut self, key: &str) -> Option<&V> {
        self.touch(key);
        self.entries.get(key).map(|(value, _)| value)
    }

    fn touch(&mut self, key: &str) {
        self.clock += 1;
        if let Some((_, used)) = self.entries.get_mut(key) {
            let name = self.order.remove(used);
            *used = self.clock;
            if let Some(name) = name {
                self.order.insert(self.clock, name);
            }
        }
    }

    fn insert(&mut self, key: String, value: V) -> Option<V> {
        self.clock += 1;
        let replaced = self.entries.insert(key.clone(), (value, self.clock)).map(|(old, used)| {
            self.order.remove(&used);
            old
        });
        self.order.insert(self.clock, key);
        replaced
    }

    fn pop_oldest(&mut self) -> Option<V> {
        let (_, key) = self.order.pop_first()?;
        self.entries.remove(&key).map(|(value, _)| value)
    }
}

struct CachedTexture {
    texture: Arc<Texture>,
    bytes: usize,
    subtree_depth: u8,
}

struct TextureCache {
    lru: Lru<CachedTexture>,
    bytes: usize,
    max_entries: usize,
    max_bytes: usize,
}

impl TextureCache {
    fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self { lru: Lru::default(), bytes: 0, max_entries, max_bytes }
    }

    fn get(&mut self, key: &str) -> Option<(Arc<Texture>, u8)> {
        self.lru.get(key).map(|entry| (entry.texture.clone(), entry.subtree_depth))
    }

    fn insert(&mut self, key: String, texture: Arc<Texture>, subtree_depth: u8) {
        let entry_bytes = texture.width as usize * texture.height as usize * 20;
        if entry_bytes > self.max_bytes {
            return;
        }
        if let Some(old) = self.lru.insert(key, CachedTexture { texture, bytes: entry_bytes, subtree_depth }) {
            self.bytes -= old.bytes;
        }
        self.bytes += entry_bytes;
        while self.lru.len() > self.max_entries || self.bytes > self.max_bytes {
            let Some(evicted) = self.lru.pop_oldest() else {
                break;
            };
            self.bytes -= evicted.bytes;
        }
    }
}

pub(crate) struct SceneAssets {
    assets: Arc<AssetResolver>,
    fonts: OnceLock<SharedFonts>,
    fallback_fonts: OnceLock<Arc<FontRegistry>>,
    outlines: RwLock<FxHashMap<String, Outline>>,
    meshes: Mutex<MeshCache>,
    models: RwLock<HashMap<String, Arc<Vec<ModelPart>>>>,
    animated_models: RwLock<HashMap<String, Arc<ModelAsset>>>,
    textures: RwLock<HashMap<String, Arc<Texture>>>,
    env_maps: RwLock<HashMap<String, Arc<EnvMap>>>,
    luts: RwLock<HashMap<String, Arc<Lut3D>>>,
    svg_textures: Mutex<TextureCache>,
    scene_textures: Mutex<TextureCache>,
}

impl SceneAssets {
    pub(crate) fn new(assets: Arc<AssetResolver>) -> Self {
        Self {
            assets,
            fonts: OnceLock::new(),
            fallback_fonts: OnceLock::new(),
            outlines: RwLock::default(),
            meshes: Mutex::new(MeshCache::new(MAX_MESHES)),
            models: RwLock::default(),
            animated_models: RwLock::default(),
            textures: RwLock::default(),
            env_maps: RwLock::default(),
            luts: RwLock::default(),
            svg_textures: Mutex::new(TextureCache::new(MAX_SVG_TEXTURES, MAX_TEXTURE_CACHE_BYTES)),
            scene_textures: Mutex::new(TextureCache::new(MAX_SCENE_TEXTURES, MAX_TEXTURE_CACHE_BYTES)),
        }
    }

    pub(crate) fn set_fonts(&self, fonts: SharedFonts) {
        let _ = self.fonts.set(fonts);
    }

    pub(crate) fn store_outline(&self, contours: Vec<Vec<Vec2>>) -> String {
        let id = blake3::Hash::from_bytes(supermotion_3d::contours_key(&contours)).to_hex().to_string();
        self.outlines
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(id.clone())
            .or_insert_with(|| contours.into());
        id
    }

    pub(crate) fn font_registry(&self) -> &Arc<FontRegistry> {
        match self.fonts.get() {
            Some(shared) => shared.get(),
            None => self.fallback_fonts.get_or_init(|| Arc::new(FontRegistry::new(false))),
        }
    }
}

pub(crate) fn render_preview_rgba(
    assets: &SceneAssets,
    scene_json: &str,
    width: u32,
    height: u32,
    mode: Renderer,
) -> Result<(Vec<u8>, &'static str), String> {
    if mode != Renderer::Cpu {
        match SharedGpuContext::get() {
            Ok(shared) => match RENDERER.get_or_init(|| {
                GpuRenderer::new(shared.device(), shared.queue())
                    .map(Arc::new)
                    .map_err(|error| error.message().to_owned())
            }) {
                Ok(renderer) => {
                    let mut loader = SharedLoader { assets, gpu: Some(shared), depth: 0, max_subtree_depth: 0 };
                    let scene = supermotion_3d::parse_scene(scene_json, &mut loader)
                        .map_err(|error| error.message().to_owned())?;
                    // why: the encode lock is taken inside the queue lock, never the other way, so Vulkan workers cannot deadlock.
                    let gpu_result = {
                        let _queue = shared.lock_queue();
                        renderer.encode_and_submit(&scene, width, height).and_then(|gpu_image| {
                            let read = gpu_image.read(shared.device(), shared.queue());
                            renderer.recycle(gpu_image.texture);
                            read
                        })
                    };
                    match gpu_result {
                        Ok(image) => return Ok((image.rgba, "gpu")),
                        Err(error) if mode == Renderer::Gpu => return Err(error.message().to_owned()),
                        Err(error) => {
                            let _ = writeln!(
                                std::io::stderr(),
                                "supermotion preview-3d: GPU render failed ({}), falling back to CPU",
                                error.message()
                            );
                        }
                    }
                }
                Err(error) if mode == Renderer::Gpu => return Err(error.clone()),
                Err(error) => {
                    let _ = writeln!(
                        std::io::stderr(),
                        "supermotion preview-3d: GPU renderer unavailable ({error}), falling back to CPU"
                    );
                }
            },
            Err(error) if mode == Renderer::Gpu => return Err(error),
            Err(error) => {
                let _ = writeln!(
                    std::io::stderr(),
                    "supermotion preview-3d: GPU context unavailable ({error}), falling back to CPU"
                );
            }
        }
    }
    let mut loader = SharedLoader { assets, gpu: None, depth: 0, max_subtree_depth: 0 };
    let scene = supermotion_3d::parse_scene(scene_json, &mut loader).map_err(|error| error.message().to_owned())?;
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let image = supermotion_3d::render(&scene, width, height, cores).map_err(|error| error.message().to_owned())?;
    Ok((image.rgba, "cpu"))
}

pub(crate) struct ThreeScenes {
    scene_assets: Arc<SceneAssets>,
    state: Mutex<State>,
    rendering: Arc<AtomicUsize>,
    cpu_renders: Arc<AtomicUsize>,
}

#[derive(Default)]
struct State {
    descriptions: Lru<Arc<str>>,
    description_bytes: usize,
    slots: FxHashMap<String, (String, StoredScene)>,
    rendered: Lru<Arc<Pixels>>,
}

impl ThreeScenes {
    pub(crate) fn new(assets: Arc<AssetResolver>) -> Self {
        Self {
            scene_assets: Arc::new(SceneAssets::new(assets)),
            state: Mutex::new(State::default()),
            rendering: Arc::default(),
            cpu_renders: Arc::default(),
        }
    }

    pub(crate) fn set_fonts(&self, fonts: SharedFonts) {
        let _ = self.scene_assets.fonts.set(fonts);
    }

    pub(crate) fn store(&self, scene: &str) -> Result<String, Error> {
        if scene.len() > MAX_SCENE_BYTES {
            return Err(Error::invalid(format!(
                "Scene3D: a scene of {} bytes is over the {MAX_SCENE_BYTES} limit: lower the Surface3D steps",
                scene.len()
            )));
        }
        let hash = blake3::hash(scene.as_bytes()).to_hex().to_string();
        let mut state = self.lock();
        if state.descriptions.contains_key(&hash) {
            state.descriptions.touch(&hash);
        } else {
            state.add_description(hash.clone(), scene);
        }
        Ok(hash)
    }

    pub(crate) fn store_slot(&self, id: &str, scene: &str) -> Result<String, Error> {
        if scene.len() > MAX_SCENE_BYTES {
            return Err(Error::invalid(format!(
                "Scene3D: a scene of {} bytes is over the {MAX_SCENE_BYTES} limit: lower the Surface3D steps",
                scene.len()
            )));
        }
        let hash = blake3::hash(scene.as_bytes()).to_hex().to_string();
        let mut state = self.lock();
        let description = if let Some(existing) = state.descriptions.get(&hash).cloned() {
            existing
        } else {
            let shared: Arc<str> = Arc::from(scene);
            state.add_description_arc(hash.clone(), shared.clone());
            shared
        };
        state.slots.insert(id.to_owned(), (hash.clone(), StoredScene::Single(description)));
        Ok(hash)
    }

    pub(crate) fn store_slot_scenes(&self, id: &str, scenes: &[&str]) -> Result<String, Error> {
        if scenes.is_empty() || scenes.len() > MAX_MOTION_BLUR_SAMPLES {
            return Err(Error::invalid(format!(
                "Scene3D: motionBlur samples must be a whole number from 1 to {MAX_MOTION_BLUR_SAMPLES}, got {}",
                scenes.len()
            )));
        }
        if scenes.len() == 1 || scenes.iter().all(|scene| *scene == scenes[0]) {
            return self.store_slot(id, scenes[0]);
        }
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"supermotion-3d:mb\0");
        hasher.update(&(scenes.len() as u32).to_le_bytes());
        for scene in scenes {
            if scene.len() > MAX_SCENE_BYTES {
                return Err(Error::invalid(format!(
                    "Scene3D: a scene of {} bytes is over the {MAX_SCENE_BYTES} limit: lower the Surface3D steps",
                    scene.len()
                )));
            }
            hasher.update(&(scene.len() as u64).to_le_bytes());
            hasher.update(scene.as_bytes());
        }
        let hash = hasher.finalize().to_hex().to_string();
        let mut state = self.lock();
        let mut interned = Vec::with_capacity(scenes.len());
        for scene in scenes {
            let scene_hash = blake3::hash(scene.as_bytes()).to_hex().to_string();
            let shared = if let Some(existing) = state.descriptions.get(&scene_hash).cloned() {
                existing
            } else {
                let shared: Arc<str> = Arc::from(*scene);
                state.add_description_arc(scene_hash, shared.clone());
                shared
            };
            interned.push(shared);
        }
        state.slots.insert(id.to_owned(), (hash.clone(), StoredScene::Multi(Arc::from(interned))));
        Ok(hash)
    }

    pub(crate) fn drop_slot(&self, id: &str) {
        self.lock().slots.remove(id);
    }

    pub(crate) fn store_outline(&self, contours: Vec<Vec<Vec2>>) -> String {
        // why: JS keeps a mounted Text3D's handle, so an outline stays until the ThreeScenes of its render drops.
        self.scene_assets.store_outline(contours)
    }

    #[cfg(test)]
    pub(crate) fn description_count(&self) -> usize {
        self.lock().descriptions.len()
    }

    pub(crate) fn resolve(&self, list: &mut DisplayList) -> Result<(), Error> {
        let pixel_ratio = list.pixel_ratio();
        let mut failure = None;
        list.visit_mut(&mut |item| {
            if let DisplayItem::Image(image) = item
                && failure.is_none()
                && image.key.starts_with(CARRIER)
                && let Err(error) = self.resolve_image(image, pixel_ratio)
            {
                failure = Some(error);
            }
        });
        match failure {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn resolve_image(&self, image: &mut ImageItem, pixel_ratio: f32) -> Result<(), Error> {
        if image.rect.width <= 0.0 || image.rect.height <= 0.0 {
            if let Some(token) = picture_hash(&image.key) {
                let slot_key = slot_token(token);
                let mut state = self.lock();
                let hash = state.slots.get(slot_key).map(|(hash, _)| hash.clone());
                state.descriptions.touch(hash.as_deref().unwrap_or(token));
            }
            image.key = Arc::from("supermotion-3d:unseen");
            image.pixels =
                Some(Arc::new(Pixels { width: 1, height: 1, rgba: Arc::new(vec![0; 4]).into(), premultiplied: false }));
            return Ok(());
        }
        let rest = image.key.strip_prefix(CARRIER).unwrap_or_default().to_owned();
        let (token, size) =
            rest.split_once('/').ok_or_else(|| Error::invalid("a 3D picture has no scene hash and size"))?;
        let (width, height) = parse_size(size)?;
        let (width, height) = (device_pixels(width, pixel_ratio), device_pixels(height, pixel_ratio));
        let (hash, pixels) = self.resolve_picture(token, width, height)?;
        image.key = Arc::from(format!("{RESOLVED}{hash}@{width}x{height}"));
        image.natural_size = Some(Size::new(width as f32, height as f32));
        image.pixels = Some(pixels);
        Ok(())
    }

    #[cfg(test)]
    fn picture(&self, token: &str, width: u32, height: u32) -> Result<Arc<Pixels>, Error> {
        self.resolve_picture(token, width, height).map(|(_, pixels)| pixels)
    }

    fn resolve_picture(&self, token: &str, width: u32, height: u32) -> Result<(String, Arc<Pixels>), Error> {
        let mut guard = self.lock();
        let state = &mut *guard;
        let slot_key = slot_token(token);
        let (hash, slot_description) = match state.slots.get(slot_key) {
            Some((hash, description)) => (hash.clone(), Some(description.clone())),
            None => (token.to_owned(), None),
        };
        state.descriptions.touch(&hash);
        let key = format!("{hash}@{width}x{height}");
        if let Some(pixels) = state.rendered.get(&key) {
            return Ok((hash, pixels.clone()));
        }
        let stored = slot_description
            .or_else(|| state.descriptions.get(&hash).cloned().map(StoredScene::Single))
            .ok_or_else(|| Error::invalid("a 3D picture names a scene that was not stored"))?;
        let scene = Arc::new(LazyScene::new(stored, self.scene_assets.clone()));
        let (rendering, cpu_renders) = (self.rendering.clone(), self.cpu_renders.clone());
        let on_cpu = scene.clone();
        let rgba = PixelBytes::lazy(move || {
            let scenes = on_cpu.get(None)?;
            cpu_renders.fetch_add(1, Ordering::Relaxed);
            let busy = rendering.fetch_add(1, Ordering::Relaxed) + 1;
            let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
            let threads = (cores / busy).max(1);
            let image = if scenes.len() == 1 {
                supermotion_3d::render(&scenes[0], width, height, threads)
            } else {
                let refs: Vec<&Scene> = scenes.iter().map(Arc::as_ref).collect();
                supermotion_3d::render_scenes(&refs, width, height, threads)
            };
            rendering.fetch_sub(1, Ordering::Relaxed);
            image.map(|image| image.rgba).map_err(|error| error.message().to_owned())
        });
        let pixels = Arc::new(Pixels { width, height, rgba, premultiplied: false });
        hold_for_gpu(&pixels, scene);
        state.rendered.insert(key, pixels.clone());
        while state.rendered.len() > MAX_RENDERED {
            state.rendered.pop_oldest();
        }
        Ok((hash, pixels))
    }
}

impl State {
    fn add_description(&mut self, hash: String, scene: &str) {
        self.add_description_arc(hash, Arc::from(scene));
    }

    fn add_description_arc(&mut self, hash: String, scene: Arc<str>) {
        self.description_bytes += scene.len();
        self.descriptions.insert(hash, scene);
        while self.descriptions.len() > MAX_DESCRIPTIONS || self.description_bytes > MAX_DESCRIPTION_BYTES {
            let Some(text) = self.descriptions.pop_oldest() else {
                break;
            };
            self.description_bytes -= text.len();
        }
    }
}

fn slot_token(token: &str) -> &str {
    token.split_once('_').map_or(token, |(slot, _)| slot)
}

fn picture_hash(key: &str) -> Option<&str> {
    key.strip_prefix(CARRIER)?.split_once('/').map(|(hash, _)| hash)
}

fn device_pixels(side: u32, pixel_ratio: f32) -> u32 {
    (side as f32 * pixel_ratio).round().max(1.0) as u32
}

fn parse_size(size: &str) -> Result<(u32, u32), Error> {
    let (width, height) = size
        .split_once('x')
        .and_then(|(width, height)| Some((width.parse::<u32>().ok()?, height.parse::<u32>().ok()?)))
        .ok_or_else(|| Error::invalid("a 3D picture size must be WIDTHxHEIGHT"))?;
    if width == 0 || height == 0 {
        return Err(Error::invalid("a 3D picture needs a width and height above 0"));
    }
    Ok((width, height))
}

struct SharedLoader<'a> {
    assets: &'a SceneAssets,
    gpu: Option<&'a SharedGpuContext>,
    depth: u8,
    max_subtree_depth: u8,
}

fn read(assets: &AssetResolver, src: &str) -> supermotion_3d::Result<Vec<u8>> {
    let path = resolve_media(src, assets, "3D asset").map_err(|error| supermotion_3d::Error::new(error.to_string()))?;
    std::fs::read(&path).map_err(|error| supermotion_3d::Error::new(format!("reading {}: {error}", path.display())))
}

fn read_confined_svg_asset(assets: &AssetResolver, href: &str) -> Option<Vec<u8>> {
    if href.is_empty() {
        return None;
    }
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("data:") {
        return None;
    }
    let rel = if lower.starts_with("asset:") {
        let rest = &href[6..];
        let rest = rest.strip_prefix("//").unwrap_or(rest).trim_start_matches('/');
        if let Some(registered) = assets.files().get(rest) {
            return std::fs::read(registered).ok();
        }
        rest
    } else {
        if let Some((scheme, _)) = href.split_once(':')
            && scheme.len() > 1
            && !scheme.contains('/')
            && !scheme.contains('\\')
        {
            return None;
        }
        href
    };
    let rel_path = Path::new(rel);
    if rel_path.is_absolute()
        || rel_path
            .components()
            .any(|component| matches!(component, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
    {
        return None;
    }
    let root = std::fs::canonicalize(assets.root()).ok()?;
    let candidate = std::fs::canonicalize(root.join(rel_path)).ok()?;
    if !candidate.starts_with(&root) {
        return None;
    }
    std::fs::read(&candidate).ok()
}

fn decode_data_uri(uri: &str) -> supermotion_3d::Result<Vec<u8>> {
    let Some((header, payload)) = uri.split_once(',') else {
        return Err(supermotion_3d::Error::new("data URI has no comma"));
    };
    if !header.ends_with(";base64") {
        return Err(supermotion_3d::Error::new("data URI must be base64 encoded"));
    }
    let cleaned: String = payload.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    base64::engine::general_purpose::STANDARD
        .decode(cleaned)
        .map_err(|error| supermotion_3d::Error::new(format!("decoding data URI: {error}")))
}

fn depth_exceeded() -> supermotion_3d::Error {
    supermotion_3d::Error::new(format!("nested 3D scene exceeds maximum nesting depth of {MAX_NESTING_DEPTH}"))
}

impl SharedLoader<'_> {
    fn render_child_rgba(&self, scene_json: &str, width: u32, height: u32) -> supermotion_3d::Result<(Vec<u8>, u8)> {
        if self.depth >= MAX_NESTING_DEPTH {
            return Err(depth_exceeded());
        }
        let mut child_loader =
            SharedLoader { assets: self.assets, gpu: self.gpu, depth: self.depth + 1, max_subtree_depth: 0 };
        let child_scene = supermotion_3d::parse_scene(scene_json, &mut child_loader)?;
        let subtree_depth = 1u8.saturating_add(child_loader.max_subtree_depth);
        let rgba = if let Some(shared) = self.gpu {
            let renderer = RENDERER
                .get_or_init(|| {
                    GpuRenderer::new(shared.device(), shared.queue())
                        .map(Arc::new)
                        .map_err(|error| error.message().to_owned())
                })
                .clone()
                .map_err(supermotion_3d::Error::new)?;
            // why: the encode lock is taken inside the queue lock, never the other way, so Vulkan workers cannot deadlock.
            let _queue = shared.lock_queue();
            let gpu_image = renderer.encode_and_submit(&child_scene, width, height)?;
            let image = gpu_image.read(shared.device(), shared.queue())?;
            renderer.recycle(gpu_image.texture);
            image.rgba
        } else {
            supermotion_3d::render(&child_scene, width, height, 1)?.rgba
        };
        Ok((rgba, subtree_depth))
    }
}

impl Assets for SharedLoader<'_> {
    fn model(&mut self, src: &str) -> supermotion_3d::Result<Arc<Vec<ModelPart>>> {
        if let Some(parts) = self.assets.models.read().unwrap_or_else(PoisonError::into_inner).get(src) {
            return Ok(parts.clone());
        }
        let parts = Arc::new(supermotion_3d::load_gltf(&read(&self.assets.assets, src)?)?);
        Ok(self
            .assets
            .models
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(src.to_owned())
            .or_insert(parts)
            .clone())
    }

    fn animated_model(
        &mut self,
        src: &str,
        clip: Option<ClipSelector<'_>>,
        time: f32,
        looping: bool,
    ) -> supermotion_3d::Result<Vec<ModelPart>> {
        if let Some(asset) = self.assets.animated_models.read().unwrap_or_else(PoisonError::into_inner).get(src) {
            return asset.evaluate(clip, time, looping);
        }
        let asset = Arc::new(supermotion_3d::load_gltf_asset(&read(&self.assets.assets, src)?)?);
        let asset = self
            .assets
            .animated_models
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(src.to_owned())
            .or_insert(asset)
            .clone();
        asset.evaluate(clip, time, looping)
    }

    fn texture(&mut self, src: &str) -> supermotion_3d::Result<Arc<Texture>> {
        if let Some(texture) = self.assets.textures.read().unwrap_or_else(PoisonError::into_inner).get(src) {
            return Ok(texture.clone());
        }
        let texture = Arc::new(Texture::from_encoded(&read(&self.assets.assets, src)?)?);
        Ok(self
            .assets
            .textures
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(src.to_owned())
            .or_insert(texture)
            .clone())
    }

    fn env_map(&mut self, src: &str) -> supermotion_3d::Result<Arc<EnvMap>> {
        if let Some(map) = self.assets.env_maps.read().unwrap_or_else(PoisonError::into_inner).get(src) {
            return Ok(map.clone());
        }
        let map = Arc::new(EnvMap::load(&read(&self.assets.assets, src)?)?);
        Ok(self
            .assets
            .env_maps
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(src.to_owned())
            .or_insert(map)
            .clone())
    }

    fn lut(&mut self, src: &str) -> supermotion_3d::Result<Arc<Lut3D>> {
        if let Some(lut) = self.assets.luts.read().unwrap_or_else(PoisonError::into_inner).get(src) {
            return Ok(lut.clone());
        }
        let lut = Arc::new(Lut3D::from_bytes(&read(&self.assets.assets, src)?)?);
        Ok(self
            .assets
            .luts
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(src.to_owned())
            .or_insert(lut)
            .clone())
    }

    fn font(&mut self, src: &str) -> supermotion_3d::Result<Vec<u8>> {
        read(&self.assets.assets, src)
    }

    fn outline(&mut self, id: &str) -> supermotion_3d::Result<Outline> {
        self.assets
            .outlines
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .cloned()
            .ok_or_else(|| supermotion_3d::Error::new(format!("Text3D: the outline {id} is no longer held")))
    }

    fn mesh(
        &mut self,
        key: MeshKey,
        build: &mut dyn FnMut() -> supermotion_3d::Result<Mesh>,
    ) -> supermotion_3d::Result<Arc<Mesh>> {
        self.assets.meshes.lock().unwrap_or_else(PoisonError::into_inner).get_or_build(key, build)
    }

    fn svg_texture(
        &mut self,
        svg: &str,
        width: u32,
        height: u32,
        embeds: &[(String, SvgEmbed)],
    ) -> supermotion_3d::Result<Arc<Texture>> {
        if embeds.iter().any(|(_, embed)| matches!(embed, SvgEmbed::Scene { .. })) && self.depth >= MAX_NESTING_DEPTH {
            return Err(depth_exceeded());
        }
        let fonts = self.assets.font_registry();
        let mut hasher = blake3::Hasher::new();
        hasher.update(&[u8::from(self.gpu.is_some()), u8::from(fonts.system_fonts())]);
        hasher.update(&fonts.version().to_le_bytes());
        hasher.update(&width.to_le_bytes());
        hasher.update(&height.to_le_bytes());
        hasher.update(&(svg.len() as u64).to_le_bytes());
        hasher.update(svg.as_bytes());
        hasher.update(&(embeds.len() as u64).to_le_bytes());
        for (name, embed) in embeds {
            hasher.update(&(name.len() as u64).to_le_bytes());
            hasher.update(name.as_bytes());
            match embed {
                SvgEmbed::Image(src) => {
                    hasher.update(&[0]);
                    hasher.update(&(src.len() as u64).to_le_bytes());
                    hasher.update(src.as_bytes());
                }
                SvgEmbed::Scene { scene_json, width: ew, height: eh } => {
                    hasher.update(&[1]);
                    hasher.update(&ew.to_le_bytes());
                    hasher.update(&eh.to_le_bytes());
                    hasher.update(&(scene_json.len() as u64).to_le_bytes());
                    hasher.update(scene_json.as_bytes());
                }
            }
        }
        let cache_key = hasher.finalize().to_hex().to_string();
        if let Some((cached, subtree_depth)) =
            self.assets.svg_textures.lock().unwrap_or_else(PoisonError::into_inner).get(&cache_key)
        {
            if self.depth.saturating_add(subtree_depth) > MAX_NESTING_DEPTH {
                return Err(depth_exceeded());
            }
            self.max_subtree_depth = self.max_subtree_depth.max(subtree_depth);
            return Ok(cached);
        }

        let mut subtree_depth = 0u8;
        let mut resolved_embeds: HashMap<String, Vec<u8>> = HashMap::with_capacity(embeds.len());
        for (name, embed) in embeds {
            let bytes = match embed {
                SvgEmbed::Image(src) => {
                    if src.starts_with("data:") {
                        decode_data_uri(src)?
                    } else {
                        read(&self.assets.assets, src)?
                    }
                }
                SvgEmbed::Scene { scene_json, width: ew, height: eh } => {
                    let (rgba, child_depth) = self.render_child_rgba(scene_json, *ew, *eh)?;
                    subtree_depth = subtree_depth.max(child_depth);
                    let frame = Frame::new(FrameSize::new(*ew, *eh), rgba)
                        .map_err(|error| supermotion_3d::Error::new(error.to_string()))?;
                    encode_png(&frame).map_err(|error| supermotion_3d::Error::new(error.to_string()))?
                }
            };
            resolved_embeds.insert(name.clone(), bytes);
        }

        let resolver = self.assets.assets.clone();
        let rgba = rasterize_svg(svg.as_bytes(), width, height, fonts, move |href| {
            if let Some(id) = href.strip_prefix("embed:")
                && let Some(bytes) = resolved_embeds.get(id)
            {
                return Some(bytes.clone());
            }
            if let Some(bytes) = resolved_embeds.get(href) {
                return Some(bytes.clone());
            }
            read_confined_svg_asset(&resolver, href)
        })
        .map_err(supermotion_3d::Error::new)?;

        let texture = Arc::new(Texture::from_srgb_rgba8(width, height, &rgba)?);
        self.max_subtree_depth = self.max_subtree_depth.max(subtree_depth);
        self.assets.svg_textures.lock().unwrap_or_else(PoisonError::into_inner).insert(
            cache_key,
            texture.clone(),
            subtree_depth,
        );
        Ok(texture)
    }

    fn scene_texture(&mut self, scene_json: &str, width: u32, height: u32) -> supermotion_3d::Result<Arc<Texture>> {
        if self.depth >= MAX_NESTING_DEPTH {
            return Err(depth_exceeded());
        }
        let fonts = self.assets.font_registry();
        let mut hasher = blake3::Hasher::new();
        hasher.update(&[u8::from(self.gpu.is_some()), u8::from(fonts.system_fonts())]);
        hasher.update(&fonts.version().to_le_bytes());
        hasher.update(&width.to_le_bytes());
        hasher.update(&height.to_le_bytes());
        hasher.update(scene_json.as_bytes());
        let cache_key = hasher.finalize().to_hex().to_string();
        if let Some((cached, subtree_depth)) =
            self.assets.scene_textures.lock().unwrap_or_else(PoisonError::into_inner).get(&cache_key)
        {
            if self.depth.saturating_add(subtree_depth) > MAX_NESTING_DEPTH {
                return Err(depth_exceeded());
            }
            self.max_subtree_depth = self.max_subtree_depth.max(subtree_depth);
            return Ok(cached);
        }
        let (rgba, subtree_depth) = self.render_child_rgba(scene_json, width, height)?;
        let texture = Arc::new(Texture::from_srgb_rgba8(width, height, &rgba)?);
        self.max_subtree_depth = self.max_subtree_depth.max(subtree_depth);
        self.assets.scene_textures.lock().unwrap_or_else(PoisonError::into_inner).insert(
            cache_key,
            texture.clone(),
            subtree_depth,
        );
        Ok(texture)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use nsh_scene::{
        DisplayItem, DisplayList,
        display::{AxisPosition, ImageFit, ImageItem, Radii, Rect, Rgba, Size},
    };

    use std::sync::atomic::Ordering;

    use super::{CARRIER, MAX_DESCRIPTION_BYTES, MAX_DESCRIPTIONS, MAX_SCENE_BYTES, ThreeScenes};
    use crate::assets::AssetResolver;

    const EMPTY_SCENE: &str = r#"{"camera":{"position":[0,0,5],"target":[0,0,0],"up":[0,1,0],"fov":45,"near":0.1,"far":100},"environment":"none","objects":[]}"#;

    fn scenes() -> (tempfile::TempDir, ThreeScenes) {
        let dir = tempfile::tempdir().expect("a temp dir");
        let assets = AssetResolver::new(dir.path(), &[]).expect("a resolver");
        (dir, ThreeScenes::new(Arc::new(assets)))
    }

    fn stored(scenes: &ThreeScenes, scene: &str) -> String {
        scenes.store(scene).expect("the scene is stored")
    }

    fn carrier(hash: &str, width: u32, height: u32, visible: bool) -> DisplayItem {
        DisplayItem::Image(Box::new(ImageItem {
            rect: Rect::new(0.0, 0.0, if visible { 64.0 } else { 0.0 }, 48.0),
            radii: Radii::default(),
            key: Arc::from(format!("{CARRIER}{hash}/{width}x{height}")),
            data: None,
            fit: ImageFit::Contain,
            natural_size: None,
            position_x: AxisPosition::CENTER,
            position_y: AxisPosition::CENTER,
            opacity: 1.0,
            tint: None,
            blur: 0.0,
            pixels: None,
        }))
    }

    #[test]
    fn equal_scenes_share_a_hash_and_the_store_is_bounded() {
        let (_dir, scenes) = scenes();
        let first = stored(&scenes, EMPTY_SCENE);
        assert_eq!(first, stored(&scenes, EMPTY_SCENE));
        assert_ne!(first, stored(&scenes, r#"{"other":true}"#));
        for index in 0..MAX_DESCRIPTIONS * 2 {
            stored(&scenes, &format!(r#"{{"n":{index}}}"#));
        }
        let state = scenes.lock();
        assert!(state.descriptions.len() <= MAX_DESCRIPTIONS, "{} descriptions held", state.descriptions.len());
        assert!(!state.descriptions.contains_key(&first), "the oldest description is dropped");
    }

    #[test]
    fn the_store_is_bounded_by_bytes_and_refuses_a_scene_over_its_limit() {
        let (_dir, scenes) = scenes();
        let padding = "x".repeat(MAX_SCENE_BYTES / 2);
        for index in 0..24 {
            stored(&scenes, &format!(r#"{{"n":{index},"pad":"{padding}"}}"#));
        }
        let state = scenes.lock();
        assert!(state.description_bytes <= MAX_DESCRIPTION_BYTES, "{} bytes held", state.description_bytes);
        assert!(state.descriptions.len() < 24, "the byte bound drops the oldest scenes");
        drop(state);
        let too_big = format!(r#"{{"pad":"{}"}}"#, "x".repeat(MAX_SCENE_BYTES));
        assert!(scenes.store(&too_big).is_err(), "a scene over the per-scene limit is refused");
    }

    #[test]
    fn a_held_scene_is_rendered_once() {
        let (_dir, scenes) = scenes();
        let hash = stored(&scenes, EMPTY_SCENE);
        let first = scenes.picture(&hash, 16, 12).expect("the scene renders");
        let second = scenes.picture(&hash, 16, 12).expect("the scene renders again");
        assert!(Arc::ptr_eq(&first, &second), "the same picture is reused, not rendered again");
        assert_eq!((first.width, first.height), (16, 12));
    }

    #[test]
    fn a_held_scene_outlives_more_scenes_than_the_store_keeps() {
        let (_dir, scenes) = scenes();
        let hash = stored(&scenes, EMPTY_SCENE);
        let held = scenes.picture(&hash, 16, 12).expect("the scene renders");
        for index in 0..MAX_DESCRIPTIONS * 2 {
            stored(&scenes, &format!(r#"{{"n":{index}}}"#));
            let again = scenes.picture(&hash, 16, 12).expect("the held scene is still stored");
            assert!(Arc::ptr_eq(&held, &again), "the held picture is reused after {index} other scenes");
        }
    }

    #[test]
    fn a_hidden_scene_keeps_its_description_while_it_is_in_the_list() {
        let (_dir, scenes) = scenes();
        let hash = stored(&scenes, EMPTY_SCENE);
        for index in 0..MAX_DESCRIPTIONS * 2 {
            stored(&scenes, &format!(r#"{{"n":{index}}}"#));
            let mut list = DisplayList::new(Size::new(64.0, 48.0), 1.0, Rgba::BLACK);
            list.push(carrier(&hash, 16, 12, false));
            scenes.resolve(&mut list).expect("a hidden scene resolves");
        }
        assert!(scenes.picture(&hash, 16, 12).is_ok(), "the hidden scene is still stored");
    }

    #[test]
    fn a_picture_is_drawn_at_the_device_pixels_of_its_box() {
        let (_dir, scenes) = scenes();
        let hash = stored(&scenes, EMPTY_SCENE);
        let mut list = DisplayList::new(Size::new(64.0, 48.0), 2.0, Rgba::BLACK);
        list.push(carrier(&hash, 64, 48, true));
        scenes.resolve(&mut list).expect("the scene resolves");
        let DisplayItem::Image(image) = &list.items()[0] else {
            panic!("an image");
        };
        let pixels = image.pixels.as_ref().expect("a picture");
        assert_eq!((pixels.width, pixels.height), (128, 96));
    }

    const PBR_SCENE: &str = r#"{"camera":{"position":[0.4,1.2,4.6],"target":[0,-0.1,0],"up":[0,1,0],"fov":45,"near":0.1,"far":100},"environment":"studio","shadows":true,"antialias":2,"background":[0.05,0.06,0.1,1],"lights":[{"type":"directional","color":[1,1,1],"intensity":2.2,"position":[2,4,3],"target":[0,0,0]},{"type":"spot","cone":28,"color":[0.6,0.8,1],"intensity":6,"position":[0,3,1],"target":[0,0,0]}],"objects":[{"kind":"mesh","component":"Mesh","geometry":"sphere","args":[0.6],"matrix":[1,0,0,0,0,1,0,0,0,0,1,0,-0.8,0,0,1],"material":{"color":[0.95,0.3,0.2],"roughness":0.35}},{"kind":"mesh","component":"Mesh","geometry":"torus","args":[0.5,0.18],"matrix":[1,0,0,0,0,1,0,0,0,0,1,0,0.9,0.05,-0.2,1],"material":{"color":[0.95,0.8,0.4],"metalness":1,"roughness":0.25}},{"kind":"mesh","component":"Mesh","geometry":"box","args":[5,0.1,5],"matrix":[1,0,0,0,0,1,0,0,0,0,1,0,0,-0.65,0,1],"material":{"color":[0.8,0.8,0.82],"roughness":0.8}},{"kind":"text","component":"Text3D","text":"3D","size":0.6,"depth":0.15,"matrix":[1,0,0,0,0,1,0,0,0,0,1,0,-0.4,0.7,-0.6,1],"material":{"color":[0.2,0.9,0.5]}}]}"#;

    #[test]
    fn a_gpu_painter_draws_a_3d_scene_from_its_gpu_texture_without_the_cpu_rasterizer() {
        use nsh_render::Painter;

        let mut gpu = match Painter::with_gpu() {
            Ok(painter) => painter,
            Err(error) => {
                if cfg!(target_os = "macos") {
                    panic!("a Mac has a Metal device: {error}");
                }
                return;
            }
        };
        gpu.set_texture_source(Arc::new(super::ThreeTextures));
        let (_dir, scenes) = scenes();
        let hash = stored(&scenes, PBR_SCENE);
        let mut list = DisplayList::new(Size::new(64.0, 48.0), 2.0, Rgba::BLACK);
        list.push(carrier(&hash, 64, 48, true));
        scenes.resolve(&mut list).expect("the scene resolves");
        let (mut on_gpu, mut on_cpu) = (vec![0u8; 64 * 48 * 4], vec![0u8; 64 * 48 * 4]);
        super::prepare_list(&list, gpu.gpu_context()).expect("prepares GPU scene");
        gpu.paint(&list, &mut on_gpu).expect("a GPU paint");
        assert_eq!(scenes.cpu_renders.load(Ordering::Relaxed), 0, "the GPU painter draws the scene's GPU texture");
        Painter::new().paint(&list, &mut on_cpu).expect("a CPU paint");
        assert_eq!(scenes.cpu_renders.load(Ordering::Relaxed), 1, "the CPU painter rasterizes the scene once");
        let squared: f64 =
            on_gpu.iter().zip(&on_cpu).map(|(&a, &b)| (f64::from(a) - f64::from(b)).powi(2)).sum::<f64>();
        let db = 10.0 * (255.0f64 * 255.0 / (squared / on_gpu.len() as f64).max(1e-12)).log10();
        assert!(db >= 35.0, "the GPU picture matches the CPU picture: {db:.2} dB");
    }

    #[test]
    fn the_first_of_many_outlines_still_resolves_while_its_scenes_are_alive() {
        use glam::Vec2;
        use supermotion_3d::Assets;

        let (_dir, scenes) = scenes();
        let outline = |n: usize| vec![vec![Vec2::new(0.0, 0.0), Vec2::new(n as f32 + 1.0, 0.0), Vec2::new(0.0, 1.0)]];
        let first = scenes.store_outline(outline(0));
        assert_eq!(scenes.store_outline(outline(0)), first, "equal contours share a handle");
        for n in 1..=300 {
            scenes.store_outline(outline(n));
        }
        let mut loader =
            super::SharedLoader { assets: &scenes.scene_assets, gpu: None, depth: 0, max_subtree_depth: 0 };
        let held = loader.outline(&first).expect("handle 0 resolves after 300 more outlines");
        assert_eq!(held[0][1], Vec2::new(1.0, 0.0));
    }

    #[test]
    fn scenes_that_differ_only_in_their_camera_share_meshes() {
        use glam::Vec2;
        use supermotion_3d::Object;

        let (_dir, scenes) = scenes();
        let triangle = vec![vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)]];
        let outline = scenes.store_outline(triangle);
        let identity = "[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]";
        let describe = |x: f32| {
            format!(
                r#"{{"camera":{{"position":[{x},0,5],"target":[0,0,0],"up":[0,1,0],"fov":45,"near":0.1,"far":100}},"environment":"none","objects":[{{"kind":"mesh","component":"Mesh","geometry":"sphere","args":[0.5],"matrix":{identity}}},{{"kind":"extrude","component":"Text3D","outline":"{outline}","depth":0.2,"matrix":{identity}}}]}}"#
            )
        };
        let parse = |json: &str| {
            let mut loader =
                super::SharedLoader { assets: &scenes.scene_assets, gpu: None, depth: 0, max_subtree_depth: 0 };
            supermotion_3d::parse_scene(json, &mut loader).expect("the scene parses")
        };
        let (first, second) = (parse(&describe(0.0)), parse(&describe(1.0)));
        assert_eq!(first.objects.len(), 2);
        for (left, right) in first.objects.iter().zip(&second.objects) {
            let (Object::Mesh { mesh: left, .. }, Object::Mesh { mesh: right, .. }) = (left, right) else {
                panic!("two meshes");
            };
            assert!(Arc::ptr_eq(left, right), "an unchanged mesh is built once");
        }
    }

    const SLIDER_GLTF: &str = include_str!("../tests/fixtures/three/slider.gltf");

    #[test]
    fn an_animated_model_is_parsed_once_and_posed_per_frame() {
        use glam::{Mat4, Vec3};
        use supermotion_3d::{Assets as _, ClipSelector, Object};

        let (dir, scenes) = scenes();
        std::fs::write(dir.path().join("slider.gltf"), SLIDER_GLTF).unwrap();
        let mut loader =
            super::SharedLoader { assets: &scenes.scene_assets, gpu: None, depth: 0, max_subtree_depth: 0 };
        let start = loader.animated_model("slider.gltf", Some(ClipSelector::Name("Slide")), 0.0, true).expect("poses");
        let middle = loader.animated_model("slider.gltf", Some(ClipSelector::Name("Slide")), 0.5, true).expect("poses");
        let spin = loader.animated_model("slider.gltf", Some(ClipSelector::Index(1)), 0.5, true).expect("poses");
        let held = scenes.scene_assets.animated_models.read().unwrap();
        assert_eq!(held.len(), 1, "the model is parsed once for every clip and time");
        drop(held);
        assert_eq!(start[0].matrix.transform_point3(Vec3::ZERO), Vec3::new(-1.5, 0.0, 0.0));
        assert_eq!(middle[0].matrix, Mat4::IDENTITY, "half way through the slide the quad is home");
        assert!(Arc::ptr_eq(&start[0].mesh, &middle[0].mesh), "a rigid pose reuses the parsed mesh");
        assert_ne!(spin[0].matrix.transform_vector3(Vec3::X), Vec3::X, "index 1 is the Spin clip");
        let error = loader
            .animated_model("slider.gltf", Some(ClipSelector::Name("Nope")), 0.0, true)
            .err()
            .expect("no such clip")
            .message()
            .to_owned();
        assert!(error.contains("\"Nope\"") && error.contains("Slide, Spin"), "{error}");

        let object = r#"{"kind":"model","component":"Mesh","src":"slider.gltf","animation":"Slide","animationTime":0.5,"matrix":[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]}"#;
        let json = EMPTY_SCENE.replace("\"objects\":[]", &format!("\"objects\":[{object}]"));
        let scene = supermotion_3d::parse_scene(&json, &mut loader).expect("the scene parses");
        let Object::Mesh { matrix, .. } = &scene.objects[0] else {
            panic!("a mesh");
        };
        assert_eq!(*matrix, Mat4::IDENTITY, "the scene JSON poses the model through the same cache");
        assert_eq!(
            scenes.scene_assets.models.read().unwrap().len(),
            0,
            "an animated model is not loaded as a still one"
        );
    }

    #[test]
    fn a_picture_of_an_unstored_scene_is_an_error() {
        let (_dir, scenes) = scenes();
        assert!(scenes.picture("0000", 16, 12).is_err());
    }

    #[test]
    fn loader_decodes_png_jpeg_and_webp_textures() {
        use nsh_media::{Frame, FrameSize, encode_jpeg, encode_png};
        use skia_safe::{AlphaType, ColorType, Data, ImageInfo, images, webp_encoder};
        use supermotion_3d::Assets as _;

        let (dir, _scenes) = scenes();
        let frame = Frame::filled(FrameSize::new(2, 2), [0, 220, 40, 255]);
        std::fs::write(dir.path().join("tex.png"), encode_png(&frame).expect("png")).unwrap();
        std::fs::write(dir.path().join("tex.jpg"), encode_jpeg(&frame, 90).expect("jpeg")).unwrap();
        let info = ImageInfo::new((2, 2), ColorType::RGBA8888, AlphaType::Unpremul, None);
        let image = images::raster_from_data(&info, Data::new_copy(frame.data()), 8).expect("an image");
        let options = webp_encoder::Options { compression: webp_encoder::Compression::Lossless, ..Default::default() };
        let webp = webp_encoder::encode_image(None, &image, &options).expect("webp");
        std::fs::write(dir.path().join("tex.webp"), webp.as_bytes()).unwrap();

        let assets = Arc::new(AssetResolver::new(dir.path(), &[]).expect("resolver"));
        let scene_assets = super::SceneAssets::new(assets);
        let mut loader = super::SharedLoader { assets: &scene_assets, gpu: None, depth: 0, max_subtree_depth: 0 };

        for name in ["tex.png", "tex.jpg", "tex.webp"] {
            let loaded = loader.texture(name).expect("decodes encoded texture");
            assert_eq!((loaded.width, loaded.height), (2, 2));
            let again = loader.texture(name).expect("reuses cached texture");
            assert!(Arc::ptr_eq(&loaded, &again));
        }
    }

    #[test]
    fn loader_decodes_and_caches_hdr_and_png_environment_maps_and_names_a_missing_one() {
        use nsh_media::{Frame, FrameSize, encode_png};
        use supermotion_3d::Assets as _;

        let (dir, _scenes) = scenes();
        let header = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 1 +X 2\n";
        let hdr: Vec<u8> = header.iter().copied().chain([255, 128, 0, 129, 0, 0, 255, 128]).collect();
        std::fs::write(dir.path().join("studio.hdr"), hdr).unwrap();
        let frame = Frame::filled(FrameSize::new(3, 2), [10, 200, 230, 255]);
        std::fs::write(dir.path().join("sky.png"), encode_png(&frame).expect("png")).unwrap();

        let assets = Arc::new(AssetResolver::new(dir.path(), &[]).expect("resolver"));
        let scene_assets = super::SceneAssets::new(assets);
        let mut loader = super::SharedLoader { assets: &scene_assets, gpu: None, depth: 0, max_subtree_depth: 0 };
        let hdr = loader.env_map("studio.hdr").expect("decodes the Radiance map");
        assert_eq!((hdr.width, hdr.height), (2, 1));
        let fixture = supermotion_3d::EnvMap::from_radiance(include_bytes!("../tests/fixtures/three/studio.hdr"))
            .expect("the RLE fixture with literal and repeated runs decodes");
        assert_eq!((fixture.width, fixture.height), (128, 64));
        let (sun_row, sun_column) = (
            (0.399f32.acos() / std::f32::consts::PI * 64.0) as usize,
            (0.769f32.atan2(-0.499) / std::f32::consts::TAU * 128.0) as usize,
        );
        assert!(fixture.texels[sun_row * 128 + sun_column].x > 20.0, "the fixture's sun is bright");
        assert!(
            fixture.texels[60 * 128].x < 0.1 && fixture.texels[0].x > 0.15,
            "the fixture's floor is dim and its zenith bright"
        );
        assert_eq!(hdr.texels[0], glam::Vec3::new(255.0, 128.0, 0.0) / 128.0);
        assert!(Arc::ptr_eq(&hdr, &loader.env_map("studio.hdr").expect("cached")), "the same map is reused");
        let png = loader.env_map("sky.png").expect("decodes the PNG map");
        assert_eq!((png.width, png.height), (3, 2));
        assert_eq!(png.texels[0].y, supermotion_3d::srgb_to_linear(200.0 / 255.0), "an LDR map decodes from sRGB");
        let missing = loader.env_map("missing.hdr").err().map(|error| error.message().to_owned()).unwrap_or_default();
        assert!(missing.contains("missing.hdr"), "{missing}");
        std::fs::write(dir.path().join("broken.hdr"), b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 2 +X 2\n\0\0\0\0")
            .unwrap();
        let error = loader.env_map("broken.hdr").err().map(|error| error.message().to_owned()).unwrap_or_default();
        assert!(error.contains("ends before"), "a truncated map names its cause: {error}");
    }

    #[test]
    fn store_slot_maps_slot_ids_to_content_hashes_and_deduplicates_equal_scenes() {
        let (_dir, scenes) = scenes();
        let hash1 = scenes.store_slot("s1", EMPTY_SCENE).expect("stores s1");
        let hash2 = scenes.store_slot("s2", EMPTY_SCENE).expect("stores s2");
        assert_eq!(hash1, hash2);

        let mut list1 = DisplayList::new(Size::new(64.0, 48.0), 1.0, Rgba::BLACK);
        list1.push(carrier("s1", 16, 12, true));
        scenes.resolve(&mut list1).expect("resolves s1");

        let mut list2 = DisplayList::new(Size::new(64.0, 48.0), 1.0, Rgba::BLACK);
        list2.push(carrier("s2", 16, 12, true));
        scenes.resolve(&mut list2).expect("resolves s2");

        let DisplayItem::Image(first) = &list1.items()[0] else { panic!("image") };
        let DisplayItem::Image(second) = &list2.items()[0] else { panic!("image") };
        assert_eq!(first.key, second.key);
        assert!(first.key.contains(&hash1), "resolved key uses content hash: {}", first.key);
        assert!(Arc::ptr_eq(first.pixels.as_ref().unwrap(), second.pixels.as_ref().unwrap()));
    }

    #[test]
    fn parallel_picture_parsing_produces_identical_pixels_across_threads() {
        use nsh_scene::display::Pixels;

        let (_dir, scenes) = scenes();
        let scenes = Arc::new(scenes);
        let hashes: Vec<String> = (0..8)
            .map(|i| {
                let json = PBR_SCENE.replace("0.4,1.2,4.6", &format!("{:.2},1.2,4.6", 0.4 + i as f32 * 0.1));
                scenes.store(&json).expect("stored")
            })
            .collect();
        let resolved: Vec<Arc<Pixels>> = hashes.iter().map(|h| scenes.picture(h, 32, 24).expect("picture")).collect();
        let handles: Vec<_> = resolved
            .into_iter()
            .map(|pixels| std::thread::spawn(move || pixels.rgba.load().expect("renders").to_vec()))
            .collect();
        let outputs: Vec<Vec<u8>> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        for (i, h) in hashes.iter().enumerate() {
            let (_dir2, fresh) = self::scenes();
            let json = PBR_SCENE.replace("0.4,1.2,4.6", &format!("{:.2},1.2,4.6", 0.4 + i as f32 * 0.1));
            let fresh_hash = fresh.store(&json).expect("stored");
            assert_eq!(&fresh_hash, h);
            let serial = fresh.picture(&fresh_hash, 32, 24).expect("picture").rgba.load().expect("renders").to_vec();
            assert_eq!(outputs[i], serial, "parallel frame {i} matches serial render");
        }
    }

    #[test]
    fn nested_svg_and_sub_scene_textures_render_with_custom_fonts_and_embeds_on_cpu_and_gpu() {
        use nsh_media::{Frame, FrameSize, encode_png};
        use nsh_render::{FontRegistry, Painter};

        let (dir, scenes) = scenes();
        let fonts = Arc::new(FontRegistry::new(false));
        fonts.register(include_bytes!("../tests/fixtures/fonts/Custom.ttf")).expect("registers custom font");
        scenes.set_fonts(crate::kit::SharedFonts::from_registry(fonts));

        let badge = Frame::filled(FrameSize::new(8, 8), [20, 220, 40, 255]);
        std::fs::write(dir.path().join("badge.png"), encode_png(&badge).expect("png")).unwrap();

        let make_nested_scene = |cube_r: f32| {
            let logo_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><rect width="64" height="64" fill="#182030"/><circle cx="32" cy="32" r="22" fill="#f59e0b"/></svg>"##;
            let cube_scene = serde_json::json!({
                "camera": { "position": [0.0, 0.0, 2.8], "target": [0.0, 0.0, 0.0], "up": [0.0, 1.0, 0.0], "fov": 45.0, "near": 0.1, "far": 100.0 },
                "background": [0.05, 0.08, 0.14, 1.0],
                "environment": "none",
                "toneMapping": "linear",
                "antialias": 1,
                "objects": [{
                    "kind": "mesh",
                    "component": "Mesh",
                    "geometry": "box",
                    "args": [1.3, 1.3, 1.3],
                    "material": {
                        "color": [cube_r, 0.9, 0.9, 1.0],
                        "unlit": true,
                        "map": { "svg": logo_svg, "width": 64, "height": 64 }
                    }
                }]
            });
            let ui_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 128 128"><rect width="128" height="128" fill="#0d1320"/><image href="embed:cube" x="8" y="8" width="64" height="64"/><image href="badge" x="80" y="8" width="40" height="40"/><image href="badge.png" x="80" y="56" width="40" height="40"/><text x="12" y="114" font-family="Custom" font-size="22" fill="#ffffff">HI</text></svg>"##;
            serde_json::json!({
                "camera": { "position": [0.0, 0.0, 2.2], "target": [0.0, 0.0, 0.0], "up": [0.0, 1.0, 0.0], "fov": 45.0, "near": 0.1, "far": 100.0 },
                "background": [0.0, 0.0, 0.0, 1.0],
                "environment": "none",
                "toneMapping": "linear",
                "antialias": 1,
                "objects": [{
                    "kind": "mesh",
                    "component": "Mesh",
                    "geometry": "plane",
                    "args": [1.8, 1.8],
                    "material": {
                        "unlit": true,
                        "map": {
                            "svg": ui_svg,
                            "width": 128,
                            "height": 128,
                            "embeds": {
                                "cube": { "scene": cube_scene, "width": 64, "height": 64 },
                                "badge": "badge.png"
                            }
                        }
                    }
                }]
            })
            .to_string()
        };

        let json_a = make_nested_scene(1.0);
        let json_b = make_nested_scene(0.2);
        let hash_a = stored(&scenes, &json_a);
        let hash_b = stored(&scenes, &json_b);
        assert_ne!(hash_a, hash_b, "changing nested scene changes parent hash");

        let mut list_a = DisplayList::new(Size::new(96.0, 96.0), 1.0, Rgba::BLACK);
        list_a.push(carrier(&hash_a, 96, 96, true));
        scenes.resolve(&mut list_a).expect("resolves A");

        let mut list_b = DisplayList::new(Size::new(96.0, 96.0), 1.0, Rgba::BLACK);
        list_b.push(carrier(&hash_b, 96, 96, true));
        scenes.resolve(&mut list_b).expect("resolves B");

        let mut cpu_a = vec![0u8; 96 * 96 * 4];
        let mut cpu_b = vec![0u8; 96 * 96 * 4];
        Painter::new().paint(&list_a, &mut cpu_a).expect("CPU paints A");
        Painter::new().paint(&list_b, &mut cpu_b).expect("CPU paints B");
        assert_ne!(cpu_a, cpu_b, "changing nested cube color invalidates cache and changes output");

        let amber_hits = cpu_a.as_chunks::<4>().0.iter().filter(|p| p[0] > 180 && p[1] > 100 && p[2] < 80).count();
        let green_hits = cpu_a.as_chunks::<4>().0.iter().filter(|p| p[1] > 180 && p[0] < 80 && p[2] < 80).count();
        let white_hits = cpu_a.as_chunks::<4>().0.iter().filter(|p| p[0] > 200 && p[1] > 200 && p[2] > 200).count();
        assert!(
            amber_hits > 10,
            "4-level nested amber logo inside cube inside SVG inside monitor rendered: {amber_hits}"
        );
        assert!(green_hits > 20, "embedded badge and relative path image rendered: {green_hits}");
        assert!(white_hits > 5, "custom font text inside SVG rendered: {white_hits}");

        let mut gpu = match Painter::with_gpu() {
            Ok(painter) => painter,
            Err(_) if !cfg!(target_os = "macos") => return,
            Err(error) => panic!("a Mac has a Metal device: {error}"),
        };
        gpu.set_texture_source(Arc::new(super::ThreeTextures));
        let before_cpu = scenes.cpu_renders.load(Ordering::Relaxed);
        let mut gpu_a = vec![0u8; 96 * 96 * 4];
        super::prepare_list(&list_a, gpu.gpu_context()).expect("prepares nested GPU scene");
        gpu.paint(&list_a, &mut gpu_a).expect("GPU paints nested scene");
        assert_eq!(
            scenes.cpu_renders.load(Ordering::Relaxed),
            before_cpu,
            "GPU paint runs nested scenes without CPU fallback"
        );
        let squared: f64 = gpu_a.iter().zip(&cpu_a).map(|(&a, &b)| (f64::from(a) - f64::from(b)).powi(2)).sum();
        let db = 10.0 * (255.0f64 * 255.0 / (squared / gpu_a.len() as f64).max(1e-12)).log10();
        assert!(db >= 35.0, "nested 4-level GPU matches CPU: {db:.2} dB");
    }

    #[test]
    fn nested_scene_depth_past_six_is_rejected() {
        let (_dir, scenes) = scenes();
        let mut inner = serde_json::json!({
            "camera": { "position": [0.0, 0.0, 3.0], "target": [0.0, 0.0, 0.0], "up": [0.0, 1.0, 0.0], "fov": 45.0, "near": 0.1, "far": 100.0 },
            "environment": "none",
            "objects": []
        });
        for _ in 0..7 {
            inner = serde_json::json!({
                "camera": { "position": [0.0, 0.0, 3.0], "target": [0.0, 0.0, 0.0], "up": [0.0, 1.0, 0.0], "fov": 45.0, "near": 0.1, "far": 100.0 },
                "environment": "none",
                "objects": [{
                    "kind": "mesh",
                    "component": "Mesh",
                    "geometry": "plane",
                    "args": [1.0, 1.0],
                    "material": { "map": { "scene": inner, "width": 8, "height": 8 } }
                }]
            });
        }
        let hash = stored(&scenes, &inner.to_string());
        let pixels = scenes.picture(&hash, 16, 16).expect("picture");
        let err = pixels.rgba.load().expect_err("depth 7 exceeds cap of 6");
        assert!(err.contains("depth"), "error names depth cap: {err}");
    }

    #[test]
    fn cached_nested_subtree_cannot_bypass_max_depth_at_deeper_level() {
        let (_dir, scenes) = scenes();
        let leaf = serde_json::json!({
            "camera": { "position": [0.0, 0.0, 3.0], "target": [0.0, 0.0, 0.0], "up": [0.0, 1.0, 0.0], "fov": 45.0, "near": 0.1, "far": 100.0 },
            "environment": "none",
            "objects": []
        });
        let wrap = |child: serde_json::Value| {
            serde_json::json!({
                "camera": { "position": [0.0, 0.0, 3.0], "target": [0.0, 0.0, 0.0], "up": [0.0, 1.0, 0.0], "fov": 45.0, "near": 0.1, "far": 100.0 },
                "environment": "none",
                "objects": [{
                    "kind": "mesh",
                    "component": "Mesh",
                    "geometry": "plane",
                    "args": [1.0, 1.0],
                    "material": { "map": { "scene": child, "width": 8, "height": 8 } }
                }]
            })
        };
        let depth_two_subtree = wrap(leaf);
        let warm = wrap(depth_two_subtree.clone());
        let warm_hash = stored(&scenes, &warm.to_string());
        scenes.picture(&warm_hash, 16, 16).expect("picture").rgba.load().expect("depth 2 caches cleanly");

        let mut at_cap = depth_two_subtree;
        for _ in 0..5 {
            at_cap = wrap(at_cap);
        }
        let cap_hash = stored(&scenes, &at_cap.to_string());
        scenes.picture(&cap_hash, 16, 16).expect("picture").rgba.load().expect("total depth 6 is allowed");

        let too_deep = wrap(at_cap);
        let deep_hash = stored(&scenes, &too_deep.to_string());
        let deep_pixels = scenes.picture(&deep_hash, 16, 16).expect("picture");
        let err = deep_pixels
            .rgba
            .load()
            .expect_err("reusing cached depth-2 subtree at outer depth 5 (total 7 > 6) must fail");
        assert!(err.contains("depth"), "error names depth cap: {err}");
    }

    #[test]
    fn gpu_paint_without_prepare_list_fails_instead_of_parsing_inside_queue_lock() {
        use nsh_render::Painter;

        let mut gpu = match Painter::with_gpu() {
            Ok(painter) => painter,
            Err(_) if !cfg!(target_os = "macos") => return,
            Err(error) => panic!("a Mac has a Metal device: {error}"),
        };
        gpu.set_texture_source(Arc::new(super::ThreeTextures));
        let (_dir, scenes) = scenes();
        let hash = stored(&scenes, PBR_SCENE);
        let mut list = DisplayList::new(Size::new(32.0, 24.0), 1.0, Rgba::BLACK);
        list.push(carrier(&hash, 32, 24, true));
        scenes.resolve(&mut list).expect("resolves");
        let mut out = vec![0u8; 32 * 24 * 4];
        let err =
            gpu.paint(&list, &mut out).expect_err("unprepared GPU paint must fail instead of locking inside queue");
        assert!(err.to_string().contains("prepare"), "error names prepare_list: {err}");
    }

    #[test]
    fn svg_image_href_rejects_traversal_absolute_paths_and_http_urls() {
        use nsh_media::{Frame, FrameSize, encode_png};
        use supermotion_3d::Assets as _;

        let outer = tempfile::tempdir().expect("outer dir");
        let root = outer.path().join("app");
        std::fs::create_dir_all(&root).unwrap();
        let green = Frame::filled(FrameSize::new(4, 4), [20, 230, 40, 255]);
        let secret_path = outer.path().join("secret.png");
        std::fs::write(&secret_path, encode_png(&green).expect("png")).unwrap();
        std::fs::write(root.join("ok.png"), encode_png(&green).expect("png")).unwrap();

        let assets = Arc::new(AssetResolver::new(&root, &[]).expect("resolver"));
        let scene_assets = super::SceneAssets::new(assets);
        let mut loader = super::SharedLoader { assets: &scene_assets, gpu: None, depth: 0, max_subtree_depth: 0 };

        for blocked in [
            "../secret.png".to_owned(),
            secret_path.to_string_lossy().into_owned(),
            "/etc/hosts".to_owned(),
            "https://example.com/a.png".to_owned(),
        ] {
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><rect width="16" height="16" fill="#000000"/><image href="{blocked}" x="0" y="0" width="16" height="16"/></svg>"##
            );
            let tex = loader.svg_texture(&svg, 16, 16, &[]).expect("renders without leaking outside file");
            let center = tex.texels[8 * 16 + 8];
            assert!(center.y < 0.1, "blocked href {blocked:?} must not load outside image: {center:?}");
        }

        let allowed_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><rect width="16" height="16" fill="#000000"/><image href="ok.png" x="0" y="0" width="16" height="16"/></svg>"##;
        let tex = loader.svg_texture(allowed_svg, 16, 16, &[]).expect("allowed relative path renders");
        let center = tex.texels[8 * 16 + 8];
        assert!(center.y > 0.5, "confined in-root ok.png renders green: {center:?}");
    }

    #[test]
    fn texture_cache_evicts_oldest_when_byte_budget_exceeded() {
        let mut cache = super::TextureCache::new(64, 200_000);
        for i in 0..4u8 {
            let rgba = vec![i; 64 * 64 * 4];
            let tex = Arc::new(supermotion_3d::Texture::from_srgb_rgba8(64, 64, &rgba).expect("tex"));
            cache.insert(format!("k{i}"), tex, 0);
        }
        assert!(cache.bytes <= 200_000, "bytes stayed within budget: {}", cache.bytes);
        assert!(cache.get("k0").is_none(), "oldest texture evicted by byte budget");
        assert!(cache.get("k1").is_none(), "second oldest evicted by byte budget");
        assert!(cache.get("k2").is_some() && cache.get("k3").is_some(), "newest textures retained");
    }
}
