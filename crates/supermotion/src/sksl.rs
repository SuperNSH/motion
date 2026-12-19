use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, Weak},
    time::SystemTime,
};

use base64::Engine as _;
use nsh_render::{
    FontRegistry, SkiaImage, SkiaImageContext, SkiaImageSource,
    runtime_shader::{
        ChildImage, CoordSpace, Filter, RuntimeShaderSpec, Tile, UniformDesc, UniformType, UniformValue,
        decode_image_pixels, inspect_uniforms, parse_color, rasterize_svg_pixels, render_on_gpu, render_rgba, validate,
    },
};
use nsh_scene::{
    DisplayItem, DisplayList,
    display::{ImageItem, PixelBytes, Pixels, Size},
};
use rustc_hash::FxHashMap;
use serde_json::Value;

use crate::{Error, assets::AssetResolver, bundle::strip_verbatim, video::VideoFrames};

pub(crate) const CARRIER: &str = "asset:/.supermotion-sksl/";
pub(crate) const RESOLVED: &str = "supermotion-sksl:";

const MAX_DESCRIPTIONS: usize = 128;
const MAX_DESCRIPTION_BYTES: usize = 32 << 20;
const MAX_PAYLOAD_BYTES: usize = 8 << 20;
const MAX_ASSETS: usize = 64;
const MAX_RENDERED: usize = 16;
const FIRST_PRUNE: usize = 16;

static SKSL_PICTURES: LazyLock<Mutex<GpuPictures>> = LazyLock::new(Mutex::default);

#[derive(Default)]
struct GpuPictures {
    held: FxHashMap<usize, (Weak<Pixels>, Arc<RuntimeShaderSpec>)>,
    prune_at: usize,
}

fn hold_for_gpu(pixels: &Arc<Pixels>, spec: Arc<RuntimeShaderSpec>) {
    let mut pictures = SKSL_PICTURES.lock().unwrap_or_else(PoisonError::into_inner);
    if pictures.held.len() >= pictures.prune_at {
        pictures.held.retain(|_, (held, _)| held.strong_count() > 0);
        pictures.prune_at = (pictures.held.len() * 2).max(FIRST_PRUNE);
    }
    pictures.held.insert(Arc::as_ptr(pixels) as usize, (Arc::downgrade(pixels), spec));
}

pub(crate) struct SkslImages;

impl SkiaImageSource for SkslImages {
    fn image(&self, pixels: &Arc<Pixels>, ctx: &mut SkiaImageContext<'_>) -> Option<Result<SkiaImage, String>> {
        let spec = SKSL_PICTURES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .held
            .get(&(Arc::as_ptr(pixels) as usize))
            .filter(|(held, _)| held.upgrade().is_some_and(|held| Arc::ptr_eq(&held, pixels)))
            .map(|(_, spec)| spec.clone())?;
        Some(render_on_gpu(&spec, ctx))
    }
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

#[derive(Clone)]
struct CachedAsset {
    hash: String,
    pixels: Arc<Pixels>,
}

struct InputHash {
    name: String,
    hash: String,
    width: u32,
    height: u32,
}

type ResolvedChildren = (BTreeMap<String, ChildImage>, Vec<InputHash>);

#[derive(Default)]
struct State {
    descriptions: Lru<Arc<str>>,
    description_bytes: usize,
    slots: FxHashMap<String, (String, Arc<str>)>,
    assets: Lru<CachedAsset>,
    rendered: Lru<Arc<Pixels>>,
}

impl State {
    fn add_description(&mut self, hash: String, payload: Arc<str>) {
        self.description_bytes += payload.len();
        self.descriptions.insert(hash, payload);
        while self.descriptions.len() > MAX_DESCRIPTIONS || self.description_bytes > MAX_DESCRIPTION_BYTES {
            let Some(text) = self.descriptions.pop_oldest() else {
                break;
            };
            self.description_bytes -= text.len();
        }
    }

    fn cache_asset(&mut self, key: String, asset: CachedAsset) {
        self.assets.insert(key, asset);
        while self.assets.len() > MAX_ASSETS {
            self.assets.pop_oldest();
        }
    }

    fn cache_rendered(&mut self, key: String, pixels: Arc<Pixels>) {
        self.rendered.insert(key, pixels);
        while self.rendered.len() > MAX_RENDERED {
            self.rendered.pop_oldest();
        }
    }
}

pub(crate) struct SkslShaders {
    assets: Arc<AssetResolver>,
    state: Mutex<State>,
}

impl SkslShaders {
    pub(crate) fn new(assets: Arc<AssetResolver>) -> Self {
        Self { assets, state: Mutex::new(State::default()) }
    }

    pub(crate) fn store_slot(&self, id: &str, payload: &str) -> Result<String, Error> {
        if payload.len() > MAX_PAYLOAD_BYTES {
            return Err(Error::invalid(format!(
                "RuntimeShader: shader payload of {} bytes exceeds the {MAX_PAYLOAD_BYTES} byte limit",
                payload.len()
            )));
        }
        let hash = blake3::hash(payload.as_bytes()).to_hex().to_string();
        let mut state = self.lock();
        let shared = if let Some(existing) = state.descriptions.get(&hash).cloned() {
            existing
        } else {
            let shared: Arc<str> = Arc::from(payload);
            state.add_description(hash.clone(), shared.clone());
            shared
        };
        state.slots.insert(id.to_owned(), (hash.clone(), shared));
        Ok(hash)
    }

    pub(crate) fn drop_slot(&self, id: &str) {
        self.lock().slots.remove(id);
    }

    #[cfg(test)]
    pub(crate) fn description_count(&self) -> usize {
        self.lock().descriptions.len()
    }

    pub(crate) fn resolve(
        &self,
        list: &mut DisplayList,
        videos: &mut VideoFrames,
        fonts: &FontRegistry,
    ) -> Result<(), Error> {
        let pixel_ratio = list.pixel_ratio();
        let mut failure = None;
        list.visit_mut(&mut |item| {
            if let DisplayItem::Image(image) = item
                && failure.is_none()
                && image.key.starts_with(CARRIER)
                && let Err(error) = self.resolve_image(image, pixel_ratio, videos, fonts)
            {
                failure = Some(error);
            }
        });
        match failure {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn resolve_image(
        &self,
        image: &mut ImageItem,
        pixel_ratio: f32,
        videos: &mut VideoFrames,
        fonts: &FontRegistry,
    ) -> Result<(), Error> {
        if image.rect.width <= 0.0 || image.rect.height <= 0.0 {
            if let Some(token) = picture_token(&image.key) {
                let slot_key = slot_token(token);
                let mut state = self.lock();
                let hash = state.slots.get(slot_key).map(|(hash, _)| hash.clone());
                state.descriptions.touch(hash.as_deref().unwrap_or(token));
            }
            image.key = Arc::from("supermotion-sksl:unseen");
            image.pixels =
                Some(Arc::new(Pixels { width: 1, height: 1, rgba: Arc::new(vec![0; 4]).into(), premultiplied: true }));
            return Ok(());
        }
        let rest = image.key.strip_prefix(CARRIER).unwrap_or_default().to_owned();
        let (token, size) =
            rest.split_once('/').ok_or_else(|| Error::invalid("RuntimeShader: carrier is missing token and size"))?;
        let (logical_w, logical_h) = parse_size(size)?;
        let (pixel_w, pixel_h) = (device_pixels(logical_w, pixel_ratio), device_pixels(logical_h, pixel_ratio));
        let (payload_hash, payload) = self.lookup_payload(token)?;
        let parsed: Value = serde_json::from_str(&payload)
            .map_err(|error| Error::invalid(format!("RuntimeShader: malformed payload JSON: {error}")))?;
        let source = parsed["source"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| Error::invalid("RuntimeShader: `source` must be a non-empty SkSL string"))?;

        let (uniform_descs, _child_names) =
            inspect_uniforms(source).map_err(|message| Error::Render(nsh_render::RenderError::Shader { message }))?;
        let uniforms = parse_uniforms(parsed.get("uniforms"), &uniform_descs)?;
        let (children, input_hashes) = self.resolve_children(parsed.get("images"), videos, fonts)?;

        let spec = Arc::new(RuntimeShaderSpec {
            source: Arc::from(source),
            logical_size: (logical_w as f32, logical_h as f32),
            pixel_size: (pixel_w, pixel_h),
            uniforms,
            children,
        });
        validate(&spec).map_err(|message| Error::Render(nsh_render::RenderError::Shader { message }))?;

        let combined_hash = compute_combined_hash(&payload_hash, logical_w, logical_h, pixel_w, pixel_h, &input_hashes);
        let cache_key = format!("{combined_hash}@{pixel_w}x{pixel_h}");
        let pixels = {
            let mut state = self.lock();
            if let Some(existing) = state.rendered.get(&cache_key) {
                existing.clone()
            } else {
                let cpu_spec = spec.clone();
                let rgba = PixelBytes::lazy(move || render_rgba(&cpu_spec));
                let pixels = Arc::new(Pixels { width: pixel_w, height: pixel_h, rgba, premultiplied: true });
                hold_for_gpu(&pixels, spec);
                state.cache_rendered(cache_key, pixels.clone());
                pixels
            }
        };

        image.key = Arc::from(format!("{RESOLVED}{combined_hash}@{pixel_w}x{pixel_h}"));
        image.natural_size = Some(Size::new(pixel_w as f32, pixel_h as f32));
        image.pixels = Some(pixels);
        Ok(())
    }

    fn lookup_payload(&self, token: &str) -> Result<(String, Arc<str>), Error> {
        let mut state = self.lock();
        let slot_key = slot_token(token);
        if let Some((hash, payload)) = state.slots.get(slot_key).cloned() {
            state.descriptions.touch(&hash);
            return Ok((hash, payload));
        }
        if let Some(payload) = state.descriptions.get(token).cloned() {
            return Ok((token.to_owned(), payload));
        }
        Err(Error::invalid("RuntimeShader: shader payload was not stored"))
    }

    fn resolve_children(
        &self,
        images: Option<&Value>,
        videos: &mut VideoFrames,
        fonts: &FontRegistry,
    ) -> Result<ResolvedChildren, Error> {
        let mut children = BTreeMap::new();
        let mut hashes = Vec::new();
        let Some(value) = images else {
            return Ok((children, hashes));
        };
        if value.is_null() {
            return Ok((children, hashes));
        }
        let Some(map) = value.as_object() else {
            return Err(Error::invalid("RuntimeShader: `images` must be an object"));
        };
        let ordered: BTreeMap<&String, &Value> = map.iter().collect();
        for (name, spec) in ordered {
            let (child, input_hash) = self.resolve_child(name, spec, videos, fonts)?;
            hashes.push(InputHash {
                name: name.clone(),
                hash: input_hash,
                width: child.pixels.width,
                height: child.pixels.height,
            });
            children.insert(name.clone(), child);
        }
        Ok((children, hashes))
    }

    fn resolve_child(
        &self,
        name: &str,
        spec: &Value,
        videos: &mut VideoFrames,
        fonts: &FontRegistry,
    ) -> Result<(ChildImage, String), Error> {
        let obj = spec
            .as_object()
            .ok_or_else(|| Error::invalid(format!("RuntimeShader: image input {name:?} must be an object")))?;
        let kind = obj
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::invalid(format!("RuntimeShader: image input {name:?} is missing `kind`")))?;
        let tile = parse_tile(name, obj.get("tile"))?;
        let filter = parse_filter(name, obj.get("filter"))?;
        let coords = parse_coords(name, obj.get("coords"))?;
        let target_size = parse_optional_size(name, obj.get("width"), obj.get("height"))?;

        let (pixels, input_hash) = match kind {
            "asset" => {
                let src = obj
                    .get("src")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| Error::invalid(format!("RuntimeShader: image input {name:?} needs a `src`")))?;
                self.load_asset(name, src, target_size, fonts)?
            }
            "svg" => {
                let svg = obj.get("svg").and_then(Value::as_str).filter(|s| !s.is_empty()).ok_or_else(|| {
                    Error::invalid(format!("RuntimeShader: SVG image input {name:?} needs an `svg` string"))
                })?;
                self.load_inline_svg(name, svg, target_size, fonts)?
            }
            "video" => {
                let src = obj.get("src").and_then(Value::as_str).filter(|s| !s.is_empty()).ok_or_else(|| {
                    Error::invalid(format!("RuntimeShader: video image input {name:?} needs a `src`"))
                })?;
                let time = obj.get("time").and_then(Value::as_f64).ok_or_else(|| {
                    Error::invalid(format!("RuntimeShader: video image input {name:?} needs a numeric `time`"))
                })?;
                let (frame_key, _, pixels) = videos.decode_at(src, time)?;
                (pixels, frame_key.to_string())
            }
            other => {
                return Err(Error::invalid(format!("RuntimeShader: image input {name:?} has unknown kind {other:?}")));
            }
        };

        Ok((ChildImage { pixels, tile, filter, coords }, input_hash))
    }

    fn load_inline_svg(
        &self,
        name: &str,
        svg: &str,
        target_size: Option<(u32, u32)>,
        fonts: &FontRegistry,
    ) -> Result<(Arc<Pixels>, String), Error> {
        let svg_hash = blake3::hash(svg.as_bytes()).to_hex().to_string();
        let size_tag = target_size.map_or_else(|| "auto".to_owned(), |(w, h)| format!("{w}x{h}"));
        let cache_key = format!("svg:{svg_hash}:{size_tag}:{}:{}", u8::from(fonts.system_fonts()), fonts.version());
        if let Some(cached) = self.lock().assets.get(&cache_key).cloned() {
            return Ok((cached.pixels, cached.hash));
        }
        let pixels = Arc::new(
            rasterize_svg_pixels(svg.as_bytes(), Some(fonts), target_size)
                .map_err(|message| Error::invalid(format!("RuntimeShader: image {name:?}: {message}")))?,
        );
        let asset = CachedAsset { hash: cache_key.clone(), pixels: pixels.clone() };
        self.lock().cache_asset(cache_key.clone(), asset);
        Ok((pixels, cache_key))
    }

    fn load_asset(
        &self,
        name: &str,
        src: &str,
        target_size: Option<(u32, u32)>,
        fonts: &FontRegistry,
    ) -> Result<(Arc<Pixels>, String), Error> {
        let size_tag = target_size.map_or_else(|| "auto".to_owned(), |(w, h)| format!("{w}x{h}"));
        let font_tag = format!("{}:{}", u8::from(fonts.system_fonts()), fonts.version());

        if src.starts_with("data:") {
            let bytes = decode_data_uri(src)
                .map_err(|message| Error::invalid(format!("RuntimeShader: image {name:?}: {message}")))?;
            let content_hash = blake3::hash(&bytes).to_hex().to_string();
            let cache_key = format!("data:{content_hash}:{size_tag}:{font_tag}");
            if let Some(cached) = self.lock().assets.get(&cache_key).cloned() {
                return Ok((cached.pixels, cached.hash));
            }
            let pixels = Arc::new(
                decode_image_pixels(&bytes, Some(fonts), target_size)
                    .map_err(|message| Error::invalid(format!("RuntimeShader: image {name:?}: {message}")))?,
            );
            let asset = CachedAsset { hash: cache_key.clone(), pixels: pixels.clone() };
            self.lock().cache_asset(cache_key.clone(), asset);
            return Ok((pixels, cache_key));
        }

        let path = resolve_asset_path(src, &self.assets, name)?;
        let metadata = std::fs::metadata(&path)
            .map_err(|error| Error::io(format!("reading RuntimeShader image {name:?} ({})", path.display()), error))?;
        if !metadata.is_file() {
            return Err(Error::invalid(format!("RuntimeShader: image {name:?} ({}) is not a file", path.display())));
        }
        let mtime = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |duration| duration.as_nanos());
        let cache_key = format!("file:{}@{}-{}:{size_tag}:{font_tag}", path.display(), metadata.len(), mtime);
        if let Some(cached) = self.lock().assets.get(&cache_key).cloned() {
            return Ok((cached.pixels, cached.hash));
        }
        let bytes = std::fs::read(&path)
            .map_err(|error| Error::io(format!("reading RuntimeShader image {name:?} ({})", path.display()), error))?;
        let is_svg = bytes.starts_with(&[0x1f, 0x8b]) || nsh_core::svg::sniff(&bytes);
        let content_hash = blake3::hash(&bytes).to_hex().to_string();
        let hash = if is_svg {
            format!("svg-file:{content_hash}:{size_tag}:{font_tag}")
        } else {
            format!("img-file:{content_hash}")
        };
        let pixels = Arc::new(
            decode_image_pixels(&bytes, Some(fonts), target_size)
                .map_err(|message| Error::invalid(format!("RuntimeShader: image {name:?}: {message}")))?,
        );
        self.lock().cache_asset(cache_key, CachedAsset { hash: hash.clone(), pixels: pixels.clone() });
        Ok((pixels, hash))
    }
}

fn resolve_asset_path(src: &str, assets: &AssetResolver, name: &str) -> Result<PathBuf, Error> {
    if crate::remote::is_remote(src) {
        return crate::remote::fetch(src);
    }
    let path = if let Some(rest) = src.strip_prefix("asset:/") {
        assets.file(rest.trim_start_matches('/'))
    } else if let Some(rest) = src.strip_prefix("file://").or_else(|| src.strip_prefix("file:")) {
        let p = Path::new(rest);
        if p.is_relative() { assets.root().join(p) } else { p.to_path_buf() }
    } else if Path::new(src).is_absolute() {
        PathBuf::from(src)
    } else {
        assets.root().join(src)
    };
    let path = strip_verbatim(path);
    if !path.exists() {
        return Err(Error::invalid(format!("RuntimeShader: image {name:?} not found at {}", path.display())));
    }
    Ok(path)
}

fn decode_data_uri(uri: &str) -> Result<Vec<u8>, String> {
    let rest = uri.strip_prefix("data:").ok_or("not a data URI")?;
    let (meta, payload) = rest.split_once(',').ok_or("data URI is missing ','")?;
    if meta.to_ascii_lowercase().ends_with(";base64") {
        let compact: String = payload.chars().filter(|ch| !ch.is_ascii_whitespace()).collect();
        base64::engine::general_purpose::STANDARD
            .decode(compact.as_bytes())
            .map_err(|error| format!("invalid base64 data URI: {error}"))
    } else {
        percent_decode(payload)
    }
}

fn percent_decode(input: &str) -> Result<Vec<u8>, String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err("truncated percent-encoding in data URI".to_owned());
            }
            let hi = hex_nibble(bytes[i + 1])?;
            let lo = hex_nibble(bytes[i + 2])?;
            out.push(hi * 16 + lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Ok(out)
}

fn hex_nibble(b: u8) -> Result<u8, String> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err("invalid percent-encoding in data URI".to_owned()),
    }
}

fn parse_uniforms(
    value: Option<&Value>,
    descs: &BTreeMap<String, UniformDesc>,
) -> Result<BTreeMap<String, UniformValue>, Error> {
    let mut out = BTreeMap::new();
    let Some(value) = value else {
        return Ok(out);
    };
    if value.is_null() {
        return Ok(out);
    }
    let Some(map) = value.as_object() else {
        return Err(Error::invalid("RuntimeShader: `uniforms` must be an object"));
    };
    for (name, raw) in map {
        let Some(desc) = descs.get(name) else {
            continue;
        };
        let converted = convert_uniform(name, raw, *desc)?;
        out.insert(name.clone(), converted);
    }
    Ok(out)
}

fn convert_uniform(name: &str, raw: &Value, desc: UniformDesc) -> Result<UniformValue, Error> {
    if let Some(color_obj) = raw.as_object()
        && let Some(arr) = color_obj.get("color").and_then(Value::as_array)
    {
        if arr.len() != 4 {
            return Err(Error::invalid(format!("RuntimeShader: color uniform {name:?} needs 4 RGBA channels")));
        }
        let mut rgba = [0.0f32; 4];
        for (i, item) in arr.iter().enumerate() {
            rgba[i] = json_f32(name, item)?;
        }
        return Ok(UniformValue::Color(rgba));
    }
    if let Some(text) = raw.as_str() {
        let rgba = parse_color(text).map_err(Error::invalid)?;
        return Ok(UniformValue::Color(rgba));
    }
    if desc.ty.is_int() {
        if desc.is_array {
            let items = raw
                .as_array()
                .ok_or_else(|| Error::invalid(format!("RuntimeShader: uniform {name:?} expects an array of ints")))?;
            let ints: Vec<i32> = items.iter().map(|v| json_i32(name, v)).collect::<Result<_, _>>()?;
            return Ok(UniformValue::IntArray(ints));
        }
        return match desc.ty {
            UniformType::Int => Ok(UniformValue::Int(json_i32(name, raw)?)),
            UniformType::Int2 | UniformType::Int3 | UniformType::Int4 => {
                let items = raw.as_array().ok_or_else(|| {
                    Error::invalid(format!("RuntimeShader: uniform {name:?} expects {}", desc.ty.label()))
                })?;
                let ints: Vec<i32> = items.iter().map(|v| json_i32(name, v)).collect::<Result<_, _>>()?;
                Ok(UniformValue::IntArray(ints))
            }
            _ => unreachable!(),
        };
    }
    if desc.is_array {
        let items = raw
            .as_array()
            .ok_or_else(|| Error::invalid(format!("RuntimeShader: uniform {name:?} expects an array of numbers")))?;
        let floats: Vec<f32> = items.iter().map(|v| json_f32(name, v)).collect::<Result<_, _>>()?;
        return Ok(UniformValue::FloatArray(floats));
    }
    match desc.ty {
        UniformType::Float => Ok(UniformValue::Float(json_f32(name, raw)?)),
        UniformType::Float2
        | UniformType::Float3
        | UniformType::Float4
        | UniformType::Float2x2
        | UniformType::Float3x3
        | UniformType::Float4x4 => {
            let items = raw.as_array().ok_or_else(|| {
                Error::invalid(format!("RuntimeShader: uniform {name:?} expects {}", desc.ty.label()))
            })?;
            let floats: Vec<f32> = items.iter().map(|v| json_f32(name, v)).collect::<Result<_, _>>()?;
            Ok(UniformValue::FloatArray(floats))
        }
        _ => unreachable!(),
    }
}

fn json_f32(name: &str, value: &Value) -> Result<f32, Error> {
    let n = value
        .as_f64()
        .ok_or_else(|| Error::invalid(format!("RuntimeShader: uniform {name:?} expects a finite number")))?;
    let f = n as f32;
    if !f.is_finite() {
        return Err(Error::invalid(format!("RuntimeShader: uniform {name:?} contains a non-finite number")));
    }
    Ok(f)
}

fn json_i32(name: &str, value: &Value) -> Result<i32, Error> {
    let n =
        value.as_f64().ok_or_else(|| Error::invalid(format!("RuntimeShader: uniform {name:?} expects an integer")))?;
    if !n.is_finite() || n.fract() != 0.0 || n < f64::from(i32::MIN) || n > f64::from(i32::MAX) {
        return Err(Error::invalid(format!("RuntimeShader: uniform {name:?} expects an integer, got {n}")));
    }
    Ok(n as i32)
}

fn parse_tile(name: &str, value: Option<&Value>) -> Result<Tile, Error> {
    match value.and_then(Value::as_str) {
        None | Some("clamp") => Ok(Tile::Clamp),
        Some("repeat") => Ok(Tile::Repeat),
        Some("mirror") => Ok(Tile::Mirror),
        Some("decal") => Ok(Tile::Decal),
        Some(other) => Err(Error::invalid(format!(
            "RuntimeShader: image {name:?} tile must be clamp, repeat, mirror, or decal, got {other:?}"
        ))),
    }
}

fn parse_filter(name: &str, value: Option<&Value>) -> Result<Filter, Error> {
    match value.and_then(Value::as_str) {
        None | Some("linear") => Ok(Filter::Linear),
        Some("nearest") => Ok(Filter::Nearest),
        Some(other) => Err(Error::invalid(format!(
            "RuntimeShader: image {name:?} filter must be linear or nearest, got {other:?}"
        ))),
    }
}

fn parse_coords(name: &str, value: Option<&Value>) -> Result<CoordSpace, Error> {
    match value.and_then(Value::as_str) {
        None | Some("output") => Ok(CoordSpace::Output),
        Some("normalized") => Ok(CoordSpace::Normalized),
        Some("pixels") => Ok(CoordSpace::Pixels),
        Some(other) => Err(Error::invalid(format!(
            "RuntimeShader: image {name:?} coords must be output, normalized, or pixels, got {other:?}"
        ))),
    }
}

fn parse_optional_size(name: &str, width: Option<&Value>, height: Option<&Value>) -> Result<Option<(u32, u32)>, Error> {
    match (width.filter(|v| !v.is_null()), height.filter(|v| !v.is_null())) {
        (None, None) => Ok(None),
        (Some(w), Some(h)) => {
            let w = parse_pos_u32(name, "width", w)?;
            let h = parse_pos_u32(name, "height", h)?;
            Ok(Some((w, h)))
        }
        _ => {
            Err(Error::invalid(format!("RuntimeShader: image {name:?} must specify both width and height or neither")))
        }
    }
}

fn parse_pos_u32(name: &str, field: &str, value: &Value) -> Result<u32, Error> {
    let n =
        value.as_u64().and_then(|v| u32::try_from(v).ok()).filter(|&v| v > 0).ok_or_else(|| {
            Error::invalid(format!("RuntimeShader: image {name:?} {field} must be a positive integer"))
        })?;
    Ok(n)
}

fn compute_combined_hash(
    payload_hash: &str,
    logical_w: u32,
    logical_h: u32,
    pixel_w: u32,
    pixel_h: u32,
    input_hashes: &[InputHash],
) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(payload_hash.as_bytes());
    hasher.update(&logical_w.to_le_bytes());
    hasher.update(&logical_h.to_le_bytes());
    hasher.update(&pixel_w.to_le_bytes());
    hasher.update(&pixel_h.to_le_bytes());
    for entry in input_hashes {
        hasher.update(&(entry.name.len() as u64).to_le_bytes());
        hasher.update(entry.name.as_bytes());
        hasher.update(&(entry.hash.len() as u64).to_le_bytes());
        hasher.update(entry.hash.as_bytes());
        hasher.update(&entry.width.to_le_bytes());
        hasher.update(&entry.height.to_le_bytes());
    }
    hasher.finalize().to_hex().to_string()
}

fn slot_token(token: &str) -> &str {
    token.split_once('_').map_or(token, |(slot, _)| slot)
}

fn picture_token(key: &str) -> Option<&str> {
    key.strip_prefix(CARRIER)?.split_once('/').map(|(token, _)| token)
}

fn device_pixels(side: u32, pixel_ratio: f32) -> u32 {
    (side as f32 * pixel_ratio).round().max(1.0) as u32
}

fn parse_size(size: &str) -> Result<(u32, u32), Error> {
    let (width, height) = size
        .split_once('x')
        .and_then(|(width, height)| Some((width.parse::<u32>().ok()?, height.parse::<u32>().ok()?)))
        .ok_or_else(|| Error::invalid("RuntimeShader: carrier size must be WIDTHxHEIGHT"))?;
    if width == 0 || height == 0 {
        return Err(Error::invalid("RuntimeShader: width and height must be above 0"));
    }
    Ok((width, height))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use nsh_media::DecoderKill;
    use nsh_render::FontRegistry;
    use nsh_scene::{
        DisplayItem, DisplayList,
        display::{AxisPosition, ImageFit, ImageItem, Radii, Rect, Rgba, Size},
    };
    use serde_json::json;

    use super::{CARRIER, SkslShaders};
    use crate::{assets::AssetResolver, video::VideoFrames};

    fn carrier_list(token: &str, w: u32, h: u32) -> DisplayList {
        let mut list = DisplayList::new(Size::new(w as f32, h as f32), 1.0, Rgba::BLACK);
        list.push(DisplayItem::Image(Box::new(ImageItem {
            rect: Rect::new(0.0, 0.0, w as f32, h as f32),
            radii: Radii::default(),
            key: Arc::from(format!("{CARRIER}{token}/{w}x{h}")),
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
    fn identical_inputs_produce_identical_keys_and_changed_asset_invalidates_key() {
        let dir = tempfile::tempdir().expect("temp dir");
        let assets = Arc::new(AssetResolver::new(dir.path(), &[]).expect("resolver"));
        let shaders = SkslShaders::new(assets.clone());
        let mut videos = VideoFrames::new((*assets).clone(), DecoderKill::default());
        let fonts = FontRegistry::new(false);

        let img_path = dir.path().join("dot.svg");
        std::fs::write(&img_path, r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="#ff0000"/></svg>"##)
            .expect("write svg 1");

        let payload = json!({
            "source": "uniform shader uTex; vec4 main(vec2 p) { return uTex.eval(p); }",
            "uniforms": {},
            "images": { "uTex": { "kind": "asset", "src": "dot.svg" } }
        })
        .to_string();
        shaders.store_slot("k1", &payload).expect("store");

        let mut list_a = carrier_list("k1_1", 16, 16);
        let mut list_b = carrier_list("k1_1", 16, 16);
        shaders.resolve(&mut list_a, &mut videos, &fonts).expect("resolve a");
        shaders.resolve(&mut list_b, &mut videos, &fonts).expect("resolve b");
        assert_eq!(list_a.hash(), list_b.hash(), "held frame produces identical display list hash");

        std::fs::write(&img_path, r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="#00ff00"/><rect x="0" y="0" width="2" height="2" fill="#0000ff"/></svg>"##)
            .expect("write svg 2");
        let mut list_c = carrier_list("k1_1", 16, 16);
        shaders.resolve(&mut list_c, &mut videos, &fonts).expect("resolve c");
        assert_ne!(list_a.hash(), list_c.hash(), "modified asset changes resolved display list hash");
    }

    #[test]
    fn data_uri_svg_and_png_inputs_resolve_deterministically() {
        let dir = tempfile::tempdir().expect("temp dir");
        let assets = Arc::new(AssetResolver::new(dir.path(), &[]).expect("resolver"));
        let shaders = SkslShaders::new(assets.clone());
        let mut videos = VideoFrames::new((*assets).clone(), DecoderKill::default());
        let fonts = FontRegistry::new(false);

        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="#00ff00"/></svg>"##;
        let data_uri = format!(
            "data:image/svg+xml;base64,{}",
            base64::Engine::encode(&base64::engine::general_purpose::STANDARD, svg.as_bytes())
        );
        let payload = json!({
            "source": "uniform shader uTex; vec4 main(vec2 p) { return uTex.eval(p); }",
            "uniforms": {},
            "images": { "uTex": { "kind": "asset", "src": data_uri } }
        })
        .to_string();
        shaders.store_slot("d1", &payload).expect("store");
        let mut list = carrier_list("d1_1", 8, 8);
        shaders.resolve(&mut list, &mut videos, &fonts).expect("resolve data uri");
        let DisplayItem::Image(img) = &list.items()[0] else { panic!("image") };
        let px = img.pixels.as_ref().expect("pixels").rgba.load().expect("load");
        assert_eq!(&px[..4], &[0, 255, 0, 255]);
    }
}
