use std::collections::{BTreeMap, HashMap};
use std::sync::{
    Arc, LazyLock, Mutex, OnceLock, PoisonError, Weak,
    atomic::{AtomicUsize, Ordering},
};

use glam::Vec2;
use nsh_motion_3d::{Assets, Mesh, MeshCache, MeshKey, ModelPart, Scene, Texture, gpu::GpuRenderer};
use nsh_render::{SharedGpuContext, TextureSource};
use nsh_scene::{
    DisplayItem, DisplayList,
    display::{ImageItem, PixelBytes, Pixels, Size},
};
use rustc_hash::FxHashMap;

use crate::{Error, assets::AssetResolver, render::resolve_media};

pub(crate) const CARRIER: &str = "asset:/.nsh-motion-3d/";
pub(crate) const RESOLVED: &str = "nsh-motion-3d:";

const MAX_DESCRIPTIONS: usize = 128;
const MAX_DESCRIPTION_BYTES: usize = 64 << 20;
const MAX_SCENE_BYTES: usize = 8 << 20;
const MAX_RENDERED: usize = 8;
const MAX_MESHES: usize = 256;
const FIRST_PRUNE: usize = 16;

pub(crate) type Outline = Arc<[Vec<Vec2>]>;

static GPU_PICTURES: LazyLock<Mutex<GpuPictures>> = LazyLock::new(Mutex::default);
static RENDERER: OnceLock<Result<Arc<GpuRenderer>, String>> = OnceLock::new();

#[derive(Default)]
struct GpuPictures {
    held: FxHashMap<usize, (Weak<Pixels>, Arc<GpuPicture>)>,
    prune_at: usize,
}

struct GpuPicture {
    scene: Arc<Scene>,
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
    let renderer = RENDERER
        .get_or_init(|| {
            GpuRenderer::new(shared.device(), shared.queue()).map(Arc::new).map_err(|error| error.message().to_owned())
        })
        .clone()?;
    // why: the encode lock is taken inside the queue lock, never the other way, so Vulkan workers cannot deadlock.
    let _queue = shared.lock_queue();
    let image = renderer
        .encode_and_submit(&picture.scene, picture.width, picture.height)
        .map_err(|error| error.message().to_owned())?;
    Ok(image.texture)
}

fn hold_for_gpu(pixels: &Arc<Pixels>, scene: Arc<Scene>) {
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

    fn insert(&mut self, key: String, value: V) {
        self.clock += 1;
        if let Some((_, used)) = self.entries.insert(key.clone(), (value, self.clock)) {
            self.order.remove(&used);
        }
        self.order.insert(self.clock, key);
    }

    fn pop_oldest(&mut self) -> Option<V> {
        let (_, key) = self.order.pop_first()?;
        self.entries.remove(&key).map(|(value, _)| value)
    }
}

pub(crate) struct ThreeScenes {
    assets: Arc<AssetResolver>,
    state: Mutex<State>,
    rendering: Arc<AtomicUsize>,
    cpu_renders: Arc<AtomicUsize>,
}

struct State {
    descriptions: Lru<Arc<str>>,
    description_bytes: usize,
    rendered: Lru<Arc<Pixels>>,
    outlines: FxHashMap<String, Outline>,
    meshes: MeshCache,
    models: HashMap<String, Arc<Vec<ModelPart>>>,
    textures: HashMap<String, Arc<Texture>>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            descriptions: Lru::default(),
            description_bytes: 0,
            rendered: Lru::default(),
            outlines: FxHashMap::default(),
            meshes: MeshCache::new(MAX_MESHES),
            models: HashMap::new(),
            textures: HashMap::new(),
        }
    }
}

impl ThreeScenes {
    pub(crate) fn new(assets: Arc<AssetResolver>) -> Self {
        Self { assets, state: Mutex::new(State::default()), rendering: Arc::default(), cpu_renders: Arc::default() }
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

    pub(crate) fn store_outline(&self, contours: Vec<Vec<Vec2>>) -> String {
        let id = blake3::Hash::from_bytes(nsh_motion_3d::contours_key(&contours)).to_hex().to_string();
        // why: JS keeps a mounted Text3D's handle, so an outline stays until the ThreeScenes of its render drops.
        self.lock().outlines.entry(id.clone()).or_insert_with(|| contours.into());
        id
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
            if let Some(hash) = picture_hash(&image.key) {
                self.lock().descriptions.touch(hash);
            }
            image.key = Arc::from("nsh-motion-3d:unseen");
            image.pixels =
                Some(Arc::new(Pixels { width: 1, height: 1, rgba: Arc::new(vec![0; 4]).into(), premultiplied: false }));
            return Ok(());
        }
        let rest = image.key.strip_prefix(CARRIER).unwrap_or_default().to_owned();
        let (hash, size) =
            rest.split_once('/').ok_or_else(|| Error::invalid("a 3D picture has no scene hash and size"))?;
        let (width, height) = parse_size(size)?;
        let (width, height) = (device_pixels(width, pixel_ratio), device_pixels(height, pixel_ratio));
        let pixels = self.picture(hash, width, height)?;
        image.key = Arc::from(format!("{RESOLVED}{hash}@{width}x{height}"));
        image.natural_size = Some(Size::new(width as f32, height as f32));
        image.pixels = Some(pixels);
        Ok(())
    }

    fn picture(&self, hash: &str, width: u32, height: u32) -> Result<Arc<Pixels>, Error> {
        let key = format!("{hash}@{width}x{height}");
        let mut guard = self.lock();
        let state = &mut *guard;
        state.descriptions.touch(hash);
        if let Some(pixels) = state.rendered.get(&key) {
            return Ok(pixels.clone());
        }
        let description = state
            .descriptions
            .get(hash)
            .cloned()
            .ok_or_else(|| Error::invalid("a 3D picture names a scene that was not stored"))?;
        let mut loader = Loader {
            assets: &self.assets,
            models: &mut state.models,
            textures: &mut state.textures,
            outlines: Some(&mut state.outlines),
            meshes: Some(&mut state.meshes),
        };
        let scene = Arc::new(
            nsh_motion_3d::parse_scene(&description, &mut loader).map_err(|error| Error::invalid(error.message()))?,
        );
        let (rendering, cpu_renders) = (self.rendering.clone(), self.cpu_renders.clone());
        let on_cpu = scene.clone();
        let rgba = PixelBytes::lazy(move || {
            let scene = on_cpu;
            cpu_renders.fetch_add(1, Ordering::Relaxed);
            let busy = rendering.fetch_add(1, Ordering::Relaxed) + 1;
            let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
            let image = nsh_motion_3d::render(&scene, width, height, (cores / busy).max(1));
            rendering.fetch_sub(1, Ordering::Relaxed);
            image.map(|image| image.rgba).map_err(|error| error.message().to_owned())
        });
        let pixels = Arc::new(Pixels { width, height, rgba, premultiplied: false });
        hold_for_gpu(&pixels, scene);
        state.rendered.insert(key, pixels.clone());
        while state.rendered.len() > MAX_RENDERED {
            state.rendered.pop_oldest();
        }
        Ok(pixels)
    }
}

impl State {
    fn add_description(&mut self, hash: String, scene: &str) {
        self.description_bytes += scene.len();
        self.descriptions.insert(hash, Arc::from(scene));
        while self.descriptions.len() > MAX_DESCRIPTIONS || self.description_bytes > MAX_DESCRIPTION_BYTES {
            let Some(text) = self.descriptions.pop_oldest() else {
                break;
            };
            self.description_bytes -= text.len();
        }
    }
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

struct Loader<'a> {
    assets: &'a AssetResolver,
    models: &'a mut HashMap<String, Arc<Vec<ModelPart>>>,
    textures: &'a mut HashMap<String, Arc<Texture>>,
    outlines: Option<&'a mut FxHashMap<String, Outline>>,
    meshes: Option<&'a mut MeshCache>,
}

fn read(assets: &AssetResolver, src: &str) -> nsh_motion_3d::Result<Vec<u8>> {
    let path = resolve_media(src, assets, "3D asset").map_err(|error| nsh_motion_3d::Error::new(error.to_string()))?;
    std::fs::read(&path).map_err(|error| nsh_motion_3d::Error::new(format!("reading {}: {error}", path.display())))
}

impl Assets for Loader<'_> {
    fn model(&mut self, src: &str) -> nsh_motion_3d::Result<Arc<Vec<ModelPart>>> {
        if let Some(parts) = self.models.get(src) {
            return Ok(parts.clone());
        }
        let parts = Arc::new(nsh_motion_3d::load_gltf(&read(self.assets, src)?)?);
        self.models.insert(src.to_owned(), parts.clone());
        Ok(parts)
    }

    fn texture(&mut self, src: &str) -> nsh_motion_3d::Result<Arc<Texture>> {
        if let Some(texture) = self.textures.get(src) {
            return Ok(texture.clone());
        }
        let texture = Arc::new(Texture::from_encoded(&read(self.assets, src)?)?);
        self.textures.insert(src.to_owned(), texture.clone());
        Ok(texture)
    }

    fn font(&mut self, src: &str) -> nsh_motion_3d::Result<Vec<u8>> {
        read(self.assets, src)
    }

    fn outline(&mut self, id: &str) -> nsh_motion_3d::Result<Outline> {
        self.outlines
            .as_mut()
            .and_then(|outlines| outlines.get(id).cloned())
            .ok_or_else(|| nsh_motion_3d::Error::new(format!("Text3D: the outline {id} is no longer held")))
    }

    fn mesh(
        &mut self,
        key: MeshKey,
        build: &mut dyn FnMut() -> nsh_motion_3d::Result<Mesh>,
    ) -> nsh_motion_3d::Result<Arc<Mesh>> {
        match self.meshes.as_mut() {
            Some(meshes) => meshes.get_or_build(key, build),
            None => build().map(Arc::new),
        }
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
        use nsh_motion_3d::Assets;

        let (_dir, scenes) = scenes();
        let outline = |n: usize| vec![vec![Vec2::new(0.0, 0.0), Vec2::new(n as f32 + 1.0, 0.0), Vec2::new(0.0, 1.0)]];
        let first = scenes.store_outline(outline(0));
        assert_eq!(scenes.store_outline(outline(0)), first, "equal contours share a handle");
        for n in 1..=300 {
            scenes.store_outline(outline(n));
        }
        let mut guard = scenes.lock();
        let state = &mut *guard;
        let mut loader = super::Loader {
            assets: &scenes.assets,
            models: &mut state.models,
            textures: &mut state.textures,
            outlines: Some(&mut state.outlines),
            meshes: None,
        };
        let held = loader.outline(&first).expect("handle 0 resolves after 300 more outlines");
        assert_eq!(held[0][1], Vec2::new(1.0, 0.0));
    }

    #[test]
    fn scenes_that_differ_only_in_their_camera_share_meshes() {
        use glam::Vec2;
        use nsh_motion_3d::Object;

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
            let mut guard = scenes.lock();
            let state = &mut *guard;
            let mut loader = super::Loader {
                assets: &scenes.assets,
                models: &mut state.models,
                textures: &mut state.textures,
                outlines: Some(&mut state.outlines),
                meshes: Some(&mut state.meshes),
            };
            nsh_motion_3d::parse_scene(json, &mut loader).expect("the scene parses")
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

    #[test]
    fn a_picture_of_an_unstored_scene_is_an_error() {
        let (_dir, scenes) = scenes();
        assert!(scenes.picture("0000", 16, 12).is_err());
    }

    #[test]
    fn loader_decodes_png_jpeg_and_webp_textures() {
        use std::collections::HashMap;

        use nsh_media::{Frame, FrameSize, encode_jpeg, encode_png};
        use nsh_motion_3d::Assets as _;
        use skia_safe::{AlphaType, ColorType, Data, ImageInfo, images, webp_encoder};

        let (dir, _scenes) = scenes();
        let frame = Frame::filled(FrameSize::new(2, 2), [0, 220, 40, 255]);
        std::fs::write(dir.path().join("tex.png"), encode_png(&frame).expect("png")).unwrap();
        std::fs::write(dir.path().join("tex.jpg"), encode_jpeg(&frame, 90).expect("jpeg")).unwrap();
        let info = ImageInfo::new((2, 2), ColorType::RGBA8888, AlphaType::Unpremul, None);
        let image = images::raster_from_data(&info, Data::new_copy(frame.data()), 8).expect("an image");
        let options = webp_encoder::Options { compression: webp_encoder::Compression::Lossless, ..Default::default() };
        let webp = webp_encoder::encode_image(None, &image, &options).expect("webp");
        std::fs::write(dir.path().join("tex.webp"), webp.as_bytes()).unwrap();

        let assets = AssetResolver::new(dir.path(), &[]).expect("resolver");
        let mut models = HashMap::new();
        let mut textures = HashMap::new();
        let mut loader = super::Loader {
            assets: &assets,
            models: &mut models,
            textures: &mut textures,
            outlines: None,
            meshes: None,
        };

        for name in ["tex.png", "tex.jpg", "tex.webp"] {
            let loaded = loader.texture(name).expect("decodes encoded texture");
            assert_eq!((loaded.width, loaded.height), (2, 2));
            let again = loader.texture(name).expect("reuses cached texture");
            assert!(Arc::ptr_eq(&loaded, &again));
        }
    }
}
