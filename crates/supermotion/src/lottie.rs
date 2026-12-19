use std::{
    collections::BTreeMap,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
};

use nsh_render::lottie::{LottieAnimation, LottieInfo, LottieOptions, LottieScene, inspect, parse_animation_with_hash};
use nsh_scene::{
    DisplayItem, DisplayList,
    display::{PixelBytes, Pixels, Size},
};
use rustc_hash::FxHashMap;
use serde_json::Value;

use crate::{Error, assets::AssetResolver, bundle::strip_verbatim};

pub(crate) const CARRIER: &str = "asset:/.supermotion-lottie/";
pub(crate) const RESOLVED: &str = "supermotion-lottie:";

const MAX_ANIMATIONS: usize = 32;
const MAX_SLOTS: usize = 64;
const MAX_RENDERED: usize = 32;
pub(crate) const MAX_JSON_BYTES: usize = 32 << 20;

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

    fn get_mut(&mut self, key: &str) -> Option<&mut V> {
        self.touch(key);
        self.entries.get_mut(key).map(|(value, _)| value)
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
struct FrameState {
    frame: f64,
    fps: f64,
    options: LottieOptions,
}

#[derive(Clone, Copy)]
struct AffineFrame {
    start: f64,
    rate: f64,
    trim_before: f64,
}

#[derive(Clone)]
struct Slot {
    animation: Arc<LottieAnimation>,
    frame: Option<FrameState>,
    affine: Option<AffineFrame>,
}

#[derive(Default)]
struct State {
    animations: Lru<Arc<LottieAnimation>>,
    slots: Lru<Slot>,
    rendered: Lru<(Arc<Pixels>, Arc<str>)>,
}

impl State {
    fn cache_animation(&mut self, hash: String, animation: Arc<LottieAnimation>) {
        self.animations.insert(hash, animation);
        while self.animations.len() > MAX_ANIMATIONS {
            self.animations.pop_oldest();
        }
    }

    fn cache_slot(&mut self, id: String, slot: Slot) {
        self.slots.insert(id, slot);
        while self.slots.len() > MAX_SLOTS {
            self.slots.pop_oldest();
        }
    }

    fn cache_rendered(&mut self, key: String, pixels: Arc<Pixels>, resolved: Arc<str>) {
        self.rendered.insert(key, (pixels, resolved));
        while self.rendered.len() > MAX_RENDERED {
            self.rendered.pop_oldest();
        }
    }
}

pub(crate) struct LottieSlots {
    assets: Arc<AssetResolver>,
    state: Mutex<State>,
    parsed: AtomicUsize,
}

impl LottieSlots {
    pub(crate) fn new(assets: Arc<AssetResolver>) -> Self {
        Self { assets, state: Mutex::new(State::default()), parsed: AtomicUsize::new(0) }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn parse_count(&self) -> usize {
        self.parsed.load(Ordering::Relaxed)
    }

    pub(crate) fn drop_slot(&self, id: &str) {
        let mut state = self.lock();
        if let Some((_, used)) = state.slots.entries.remove(id) {
            state.slots.order.remove(&used);
        }
    }

    pub(crate) fn update(&self, data: &Value) -> Result<(), String> {
        if let Some(batch) = data.get("batch").and_then(Value::as_object) {
            let mut state = self.lock();
            if let Some(drops) = batch.get("drops").and_then(Value::as_array) {
                for id in drops {
                    if let Some(id) = id.as_str()
                        && let Some((_, used)) = state.slots.entries.remove(id)
                    {
                        state.slots.order.remove(&used);
                    }
                }
            }
            if let Some(registrations) = batch.get("registrations").and_then(Value::as_array) {
                for registration in registrations {
                    self.apply_slot(&mut state, registration)?;
                }
            }
            if let Some(frames) = batch.get("frames").and_then(Value::as_array) {
                for entry in frames {
                    let id = entry.get("id").and_then(Value::as_str).ok_or("Lottie: missing slot id")?;
                    let frame =
                        entry.get("frame").and_then(Value::as_f64).ok_or("<Lottie>: frame must be a finite number")?;
                    if !frame.is_finite() {
                        return Err("<Lottie>: frame must be a finite number".to_owned());
                    }
                    let slot = state
                        .slots
                        .get_mut(id)
                        .ok_or_else(|| format!("Lottie: slot {id:?} has no animation payload"))?;
                    let frame_state =
                        slot.frame.as_mut().ok_or_else(|| format!("Lottie: slot {id:?} has no frame state"))?;
                    frame_state.frame = frame;
                }
            }
            return Ok(());
        }
        let mut state = self.lock();
        self.apply_slot(&mut state, data)
    }

    fn apply_slot(&self, state: &mut State, data: &Value) -> Result<(), String> {
        let Some(id) = data.get("id").and_then(Value::as_str) else {
            return Err("Lottie: missing slot id".to_owned());
        };
        let payload = data.get("payload").filter(|value| !value.is_null());
        let existing = state.slots.get(id).cloned();
        let animation = if let Some(payload) = payload {
            self.load_payload(payload, state)?
        } else if let Some(existing) = &existing {
            existing.animation.clone()
        } else {
            return Err(format!("Lottie: slot {id:?} has no animation payload"));
        };
        let frame = if data.get("frame").is_some() {
            Some(parse_frame_state(data, existing.as_ref().and_then(|slot| slot.frame.as_ref()))?)
        } else {
            existing.as_ref().and_then(|slot| slot.frame.clone())
        };
        let affine = parse_affine(data, existing.as_ref().and_then(|slot| slot.affine))?;
        state.cache_slot(id.to_owned(), Slot { animation, frame, affine });
        Ok(())
    }

    fn load_payload(&self, payload: &Value, state: &mut State) -> Result<Arc<LottieAnimation>, String> {
        let object = payload.as_object().ok_or_else(|| "Lottie: slot payload must be an object".to_owned())?;
        if let Some(src) = object.get("src").and_then(Value::as_str) {
            if src.is_empty() {
                return Err("<Lottie>: src must be a non-empty string".to_owned());
            }
            let path = resolve_confined(src, &self.assets, "Lottie")?;
            let bytes = read_capped(src, &path, "Lottie")?;
            if bytes.starts_with(b"PK") {
                return Err(format!(
                    "Lottie {src:?} is a .lottie archive, which is not supported: unzip it and pass its animation JSON"
                ));
            }
            let dir = source_dir(src);
            let hash = animation_cache_key(&bytes, &dir, &self.assets);
            if let Some(cached) = state.animations.get(&hash).cloned() {
                return Ok(cached);
            }
            let assets = self.assets.clone();
            let loader = move |uri: &str| -> Result<Vec<u8>, String> {
                let path = resolve_confined(uri, &assets, "Lottie image")?;
                read_capped(uri, &path, "Lottie image")
            };
            let animation = parse_animation_with_hash(&bytes, Some(dir.as_str()), Some(&loader), Some(&hash))?;
            self.parsed.fetch_add(1, Ordering::Relaxed);
            state.cache_animation(hash, animation.clone());
            Ok(animation)
        } else if let Some(json) = object.get("data").and_then(Value::as_str) {
            let bytes = json.as_bytes();
            if bytes.len() > MAX_JSON_BYTES {
                return Err(format!(
                    "Lottie data: animation JSON is {} bytes, over the {MAX_JSON_BYTES} byte limit",
                    bytes.len()
                ));
            }
            let hash = blake3::hash(bytes).to_hex().to_string();
            if let Some(cached) = state.animations.get(&hash).cloned() {
                return Ok(cached);
            }
            let animation = parse_animation_with_hash(bytes, None, None, Some(&hash))?;
            self.parsed.fetch_add(1, Ordering::Relaxed);
            state.cache_animation(hash, animation.clone());
            Ok(animation)
        } else {
            Err("Lottie: slot payload needs src or data".to_owned())
        }
    }

    pub(crate) fn resolve(&self, list: &mut DisplayList, position: f64) -> Result<(), Error> {
        let pixel_ratio = list.pixel_ratio();
        let mut failure = None;
        list.visit_mut(&mut |item| {
            if let DisplayItem::Image(image) = item
                && failure.is_none()
                && image.key.starts_with(CARRIER)
                && let Err(error) = self.resolve_image(image, position, pixel_ratio)
            {
                failure = Some(error);
            }
        });
        failure.map_or(Ok(()), Err)
    }

    fn resolve_image(
        &self,
        image: &mut nsh_scene::display::ImageItem,
        position: f64,
        pixel_ratio: f32,
    ) -> Result<(), Error> {
        if image.rect.width <= 0.0 || image.rect.height <= 0.0 {
            if let Some(token) = picture_token(&image.key) {
                let slot_key = slot_token(token).to_owned();
                let mut state = self.lock();
                if let Some(existing) = state.slots.get(&slot_key).cloned() {
                    state.cache_slot(slot_key, existing);
                }
            }
            image.key = Arc::from("supermotion-lottie:unseen");
            image.pixels =
                Some(Arc::new(Pixels { width: 1, height: 1, rgba: Arc::new(vec![0; 4]).into(), premultiplied: true }));
            return Ok(());
        }
        let rest = image.key.strip_prefix(CARRIER).unwrap_or_default().to_owned();
        let (token, size) =
            rest.split_once('/').ok_or_else(|| Error::invalid("Lottie: carrier is missing token and size"))?;
        let (logical_w, logical_h) = parse_carrier_size(size)?;
        let slot_key = slot_token(token).to_owned();
        let ratio = if pixel_ratio.is_finite() && pixel_ratio > 0.0 { pixel_ratio } else { 1.0 };
        let mut pixel_w = (logical_w as f32 * ratio).round().max(1.0) as u32;
        let mut pixel_h = (logical_h as f32 * ratio).round().max(1.0) as u32;
        let max_side = pixel_w.max(pixel_h);
        if max_side > 8192 {
            let downscale = 8192.0 / max_side as f32;
            pixel_w = (pixel_w as f32 * downscale).round().max(1.0) as u32;
            pixel_h = (pixel_h as f32 * downscale).round().max(1.0) as u32;
        }
        pixel_w = pixel_w.clamp(1, 8192);
        pixel_h = pixel_h.clamp(1, 8192);
        let (pixels, resolved_key) = {
            let mut state = self.lock();
            let (animation, frame, affine) = {
                let slot = state
                    .slots
                    .get(&slot_key)
                    .ok_or_else(|| Error::invalid("Lottie: animation slot was not stored"))?;
                let frame =
                    slot.frame.clone().ok_or_else(|| Error::invalid("Lottie: animation frame was not stored"))?;
                (slot.animation.clone(), frame, slot.affine)
            };
            let local_frame = match affine {
                Some(affine) => affine.trim_before + (position - affine.start) * affine.rate,
                None => frame.frame,
            };
            let scene = LottieScene {
                animation,
                frame: local_frame,
                fps: frame.fps,
                options: frame.options,
                pixel_size: (pixel_w, pixel_h),
            };
            let cache_hash = format!("{}@{:08x}", scene.cache_key().map_err(Error::invalid)?, ratio.to_bits());
            if let Some((pixels, key)) = state.rendered.get(&cache_hash).cloned() {
                (pixels, key)
            } else {
                let cpu_scene = scene.clone();
                let rgba = PixelBytes::lazy(move || cpu_scene.render_rgba());
                let pixels = Arc::new(Pixels { width: pixel_w, height: pixel_h, rgba, premultiplied: true });
                nsh_render::lottie::hold_for_gpu(&pixels, scene);
                let resolved: Arc<str> = Arc::from(format!("{RESOLVED}{cache_hash}"));
                state.cache_rendered(cache_hash, pixels.clone(), resolved.clone());
                (pixels, resolved)
            }
        };
        image.key = resolved_key;
        image.natural_size = Some(Size::new(pixel_w as f32, pixel_h as f32));
        image.pixels = Some(pixels);
        Ok(())
    }
}

fn parse_affine(data: &Value, previous: Option<AffineFrame>) -> Result<Option<AffineFrame>, String> {
    match data.get("affine") {
        None => Ok(previous),
        Some(Value::Null) => Ok(None),
        Some(Value::Object(map)) => {
            let start = map
                .get("start")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite())
                .ok_or("Lottie: affine start must be finite")?;
            let rate = map
                .get("rate")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite())
                .ok_or("Lottie: affine rate must be finite")?;
            let trim_before = map
                .get("trimBefore")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite())
                .ok_or("Lottie: affine trimBefore must be finite")?;
            Ok(Some(AffineFrame { start, rate, trim_before }))
        }
        Some(_) => Err("Lottie: affine must be an object or null".to_owned()),
    }
}

fn parse_frame_state(data: &Value, previous: Option<&FrameState>) -> Result<FrameState, String> {
    let frame = data.get("frame").and_then(Value::as_f64).unwrap_or(0.0);
    if !frame.is_finite() {
        return Err("<Lottie>: frame must be a finite number".to_owned());
    }
    let previous_options = previous.map(|state| &state.options);
    let fps = match data.get("fps").and_then(Value::as_f64) {
        Some(fps) => fps,
        None => previous.map_or(30.0, |state| state.fps),
    };
    if !fps.is_finite() || fps <= 0.0 {
        return Err(format!("<Lottie>: fps must be positive, got {fps}"));
    }
    let playback_rate = match data.get("playbackRate").and_then(Value::as_f64) {
        Some(rate) => rate,
        None => previous_options.map_or(1.0, |options| options.playback_rate),
    };
    if !playback_rate.is_finite() || playback_rate <= 0.0 {
        return Err(format!("<Lottie>: playbackRate must be a positive number, got {playback_rate}"));
    }
    let direction = match data.get("direction") {
        None | Some(Value::Null) => {
            previous_options.map_or(nsh_render::lottie::LottieDirection::Forward, |options| options.direction)
        }
        Some(value) => match value.as_str().unwrap_or("") {
            "forward" => nsh_render::lottie::LottieDirection::Forward,
            "reverse" => nsh_render::lottie::LottieDirection::Reverse,
            "alternate" => nsh_render::lottie::LottieDirection::Alternate,
            other => return Err(format!("<Lottie>: direction must be forward, reverse or alternate, got {other}")),
        },
    };
    let resize_mode = match data.get("resizeMode") {
        None | Some(Value::Null) => {
            previous_options.map_or(nsh_render::lottie::LottieResizeMode::Contain, |options| options.resize_mode)
        }
        Some(value) => match value.as_str().unwrap_or("") {
            "contain" => nsh_render::lottie::LottieResizeMode::Contain,
            "cover" => nsh_render::lottie::LottieResizeMode::Cover,
            "fill" => nsh_render::lottie::LottieResizeMode::Fill,
            "none" => nsh_render::lottie::LottieResizeMode::None,
            other => return Err(format!("<Lottie>: resizeMode must be contain, cover, fill or none, got {other}")),
        },
    };
    let from = match data.get("from") {
        None => previous_options.and_then(|options| options.from),
        Some(value) => optional_frame(Some(value), "from")?,
    };
    let to = match data.get("to") {
        None => previous_options.and_then(|options| options.to),
        Some(value) => optional_frame(Some(value), "to")?,
    };
    let colors = match data.get("colors") {
        None | Some(Value::Null) => previous_options.map_or_else(BTreeMap::new, |options| options.colors.clone()),
        Some(Value::Object(map)) => {
            let mut colors = BTreeMap::new();
            for (key, value) in map {
                let text = value
                    .as_str()
                    .ok_or_else(|| format!("<Lottie>: colors value for {key} must be a colour string"))?;
                if text.trim().is_empty() {
                    return Err(format!("<Lottie>: colors value for {key} is empty"));
                }
                let parsed = nsh_render::runtime_shader::parse_color(text)
                    .map_err(|message| format!("<Lottie>: colors value for {key}: {message}"))?;
                colors.insert(key.to_ascii_lowercase(), parsed);
            }
            colors
        }
        Some(_) => return Err("<Lottie>: colors must be an object".to_owned()),
    };
    let looped = match data.get("loop").and_then(Value::as_bool) {
        Some(looped) => looped,
        None => previous_options.is_some_and(|options| options.looped),
    };
    Ok(FrameState {
        frame,
        fps,
        options: LottieOptions { playback_rate, looped, direction, from, to, resize_mode, colors },
    })
}

fn optional_frame(value: Option<&Value>, label: &str) -> Result<Option<f64>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let number = value
                .as_f64()
                .filter(|number| number.is_finite() && *number >= 0.0)
                .ok_or_else(|| format!("<Lottie>: {label} must be a finite frame from 0, got {}", value))?;
            Ok(Some(number))
        }
    }
}

fn source_dir(src: &str) -> String {
    let path = src.strip_prefix("asset:/").unwrap_or(src);
    match path.rfind('/') {
        Some(index) => path[..index].to_owned(),
        None => String::new(),
    }
}

fn slot_token(token: &str) -> &str {
    token.split_once('_').map_or(token, |(slot, _)| slot)
}

fn picture_token(key: &str) -> Option<&str> {
    key.strip_prefix(CARRIER)?.split_once('/').map(|(token, _)| token)
}

fn parse_carrier_size(size: &str) -> Result<(u32, u32), Error> {
    let (width, height) = size
        .split_once('x')
        .and_then(|(width, height)| Some((width.parse::<u32>().ok()?, height.parse::<u32>().ok()?)))
        .ok_or_else(|| Error::invalid("Lottie: carrier size must be WIDTHxHEIGHT"))?;
    if width == 0 || height == 0 {
        return Err(Error::invalid("Lottie: width and height must be above 0"));
    }
    Ok((width, height))
}

fn validate_relative_path(what: &str, src: &str, path: &str) -> Result<(), String> {
    if path.is_empty() {
        return Err(format!("{what} {src:?}: path is empty"));
    }
    let bytes = path.as_bytes();
    if Path::new(path).is_absolute()
        || path.starts_with('/')
        || path.starts_with('\\')
        || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
    {
        return Err(format!("{what} {src:?}: absolute paths are not allowed"));
    }
    if path.split(['/', '\\']).any(|component| component == "..") {
        return Err(format!("{what} {src:?}: path escapes the asset root"));
    }
    Ok(())
}

fn verify_file(what: &str, src: &str, path: PathBuf) -> Result<PathBuf, String> {
    let metadata = std::fs::metadata(&path).map_err(|error| format!("{what} {src:?}: {error}"))?;
    if !metadata.is_file() {
        return Err(format!("{what} {src:?}: {} is not a file", path.display()));
    }
    Ok(path)
}

fn confine_under_root(what: &str, src: &str, root: &Path, candidate: PathBuf) -> Result<PathBuf, String> {
    let canonical_root =
        root.canonicalize().map_err(|error| format!("{what} {src:?}: asset root {}: {error}", root.display()))?;
    let canonical_root = strip_verbatim(canonical_root);
    let canonical_path = candidate.canonicalize().map_err(|error| format!("{what} {src:?}: {error}"))?;
    let canonical_path = strip_verbatim(canonical_path);
    if !canonical_path.starts_with(&canonical_root) {
        return Err(format!("{what} {src:?}: path is outside the asset root {}", canonical_root.display()));
    }
    verify_file(what, src, canonical_path)
}

pub(crate) fn resolve_confined(src: &str, assets: &AssetResolver, what: &str) -> Result<PathBuf, String> {
    if src.is_empty() {
        return Err(format!("{what}: src must be a non-empty string"));
    }
    if crate::remote::is_remote(src) {
        let path = crate::render::resolve_media(src, assets, what).map_err(|error| error.to_string())?;
        return verify_file(what, src, strip_verbatim(path));
    }
    if src.starts_with("data:") {
        return Err(format!("{what} {src:?}: data URIs are not supported"));
    }
    if let Some(rest) = src.strip_prefix("asset:/") {
        let rest = rest.trim_start_matches('/');
        validate_relative_path(what, src, rest)?;
        if let Some(registered) = assets.files().get(rest) {
            let path = registered.canonicalize().map_err(|error| format!("{what} {src:?}: {error}"))?;
            return verify_file(what, src, strip_verbatim(path));
        }
        return confine_under_root(what, src, assets.root(), assets.root().join(rest));
    }
    validate_relative_path(what, src, src)?;
    confine_under_root(what, src, assets.root(), assets.root().join(src))
}

pub(crate) fn read_capped(src: &str, path: &Path, what: &str) -> Result<Vec<u8>, String> {
    let metadata = std::fs::metadata(path).map_err(|error| format!("{what} {src:?}: {error}"))?;
    if !metadata.is_file() {
        return Err(format!("{what} {src:?}: {} is not a file", path.display()));
    }
    if metadata.len() > MAX_JSON_BYTES as u64 {
        return Err(format!("{what} {src:?}: file is {} bytes, over the {MAX_JSON_BYTES} byte limit", metadata.len()));
    }
    let file = File::open(path).map_err(|error| format!("{what} {src:?}: {error}"))?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_JSON_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(|error| format!("{what} {src:?}: {error}"))?;
    if bytes.len() > MAX_JSON_BYTES {
        return Err(format!("{what} {src:?}: file is over the {MAX_JSON_BYTES} byte limit"));
    }
    Ok(bytes)
}

fn join_asset_path(parts: &[&str]) -> String {
    let mut out = String::new();
    let mut prev_slash = false;
    for (index, part) in parts.iter().copied().filter(|part| !part.is_empty()).enumerate() {
        if index > 0 && !prev_slash {
            out.push('/');
            prev_slash = true;
        }
        for ch in part.chars() {
            if ch == '/' {
                if !prev_slash {
                    out.push('/');
                    prev_slash = true;
                }
            } else {
                out.push(ch);
                prev_slash = false;
            }
        }
    }
    out
}

fn animation_cache_key(bytes: &[u8], dir: &str, assets: &AssetResolver) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(bytes);
    hasher.update(&(dir.len() as u64).to_le_bytes());
    hasher.update(dir.as_bytes());
    if let Ok(Value::Object(root)) = serde_json::from_slice::<Value>(bytes)
        && let Some(assets_list) = root.get("assets").and_then(Value::as_array)
    {
        for entry in assets_list {
            let Some(object) = entry.as_object() else { continue };
            let Some(path) = object.get("p").and_then(Value::as_str) else { continue };
            if path.starts_with("data:") {
                continue;
            }
            let uri = if path.starts_with("asset:/") {
                path.to_owned()
            } else {
                let sub = object.get("u").and_then(Value::as_str).unwrap_or("");
                format!("asset:/{}", join_asset_path(&[dir, sub, path]))
            };
            hasher.update(&(uri.len() as u64).to_le_bytes());
            hasher.update(uri.as_bytes());
            match resolve_confined(&uri, assets, "Lottie image")
                .and_then(|resolved| read_capped(&uri, &resolved, "Lottie image"))
            {
                Ok(image) => {
                    hasher.update(&[1u8]);
                    hasher.update(blake3::hash(&image).as_bytes());
                }
                Err(error) => {
                    hasher.update(&[0u8]);
                    hasher.update(error.as_bytes());
                }
            }
        }
    }
    hasher.finalize().to_hex().to_string()
}

pub(crate) fn read_info(src: &str, assets: &AssetResolver) -> Result<LottieInfo, String> {
    let path = resolve_confined(src, assets, "useLottieInfo")?;
    let bytes = read_capped(src, &path, "useLottieInfo")?;
    if bytes.starts_with(b"PK") {
        return Err(format!(
            "Lottie {src:?} is a .lottie archive, which is not supported: unzip it and pass its animation JSON"
        ));
    }
    inspect(&bytes)
}

#[cfg(test)]
mod tests {
    use std::{fs::File, sync::Arc};

    use nsh_scene::{
        DisplayItem, DisplayList,
        display::{AxisPosition, ImageFit, ImageItem, Radii, Rect, Rgba, Size},
    };
    use serde_json::json;

    use super::*;

    fn image_animation() -> Vec<u8> {
        serde_json::to_vec(&json!({
            "v": "5.7.4", "fr": 30, "ip": 0, "op": 30, "w": 16, "h": 16, "ddd": 0,
            "assets": [{"id": "img", "w": 16, "h": 16, "u": "images/", "p": "pic.svg", "e": 0}],
            "layers": [{
                "ddd": 0, "ind": 1, "ty": 2, "nm": "Pic", "refId": "img", "sr": 1,
                "ip": 0, "op": 30, "st": 0,
                "ks": {
                    "o": {"a": 0, "k": 100}, "r": {"a": 0, "k": 0}, "p": {"a": 0, "k": [0, 0]},
                    "a": {"a": 0, "k": [0, 0]}, "s": {"a": 0, "k": [100, 100]},
                    "sk": {"a": 0, "k": 0}, "sa": {"a": 0, "k": 0}
                },
                "w": 16, "h": 16
            }]
        }))
        .unwrap()
    }

    fn square_animation() -> Vec<u8> {
        serde_json::to_vec(&json!({
            "v": "5.7.4", "fr": 30, "ip": 0, "op": 30, "w": 16, "h": 16, "ddd": 0, "assets": [],
            "layers": [{
                "ddd": 0, "ind": 1, "ty": 4, "nm": "Square", "sr": 1, "ip": 0, "op": 30, "st": 0,
                "ks": {
                    "o": {"a": 0, "k": 100}, "r": {"a": 0, "k": 0}, "p": {"a": 0, "k": [0, 0]},
                    "a": {"a": 0, "k": [0, 0]}, "s": {"a": 0, "k": [100, 100]},
                    "sk": {"a": 0, "k": 0}, "sa": {"a": 0, "k": 0}
                },
                "shapes": [{
                    "ty": "gr", "it": [
                        {"ty": "rc", "p": {"a": 0, "k": [8, 8]}, "s": {"a": 0, "k": [8, 8]}, "r": {"a": 0, "k": 0}},
                        {"ty": "fl", "c": {"a": 0, "k": [1, 0, 0]}, "o": {"a": 0, "k": 100}, "r": 1},
                        {"ty": "tr", "p": {"a": 0, "k": [0, 0]}, "a": {"a": 0, "k": [0, 0]},
                         "s": {"a": 0, "k": [100, 100]}, "r": {"a": 0, "k": 0}, "o": {"a": 0, "k": 100},
                         "sk": {"a": 0, "k": 0}, "sa": {"a": 0, "k": 0}}
                    ]
                }]
            }]
        }))
        .unwrap()
    }

    fn svg(fill: &str) -> String {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="{fill}"/></svg>"##
        )
    }

    fn carrier_list(token: &str, size: &str, pixel_ratio: f32, rect: f32) -> DisplayList {
        let mut list = DisplayList::new(Size::new(rect, rect), pixel_ratio, Rgba::TRANSPARENT);
        list.push(DisplayItem::Image(Box::new(ImageItem {
            rect: Rect::new(0.0, 0.0, rect, rect),
            radii: Radii::default(),
            key: Arc::from(format!("{CARRIER}{token}/{size}")),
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

    fn image_item(list: &DisplayList) -> &ImageItem {
        match &list.items()[0] {
            DisplayItem::Image(image) => image,
            _ => panic!("image item"),
        }
    }

    fn resolved_rgb(list: &DisplayList, x: usize, y: usize) -> [u8; 3] {
        let image = image_item(list);
        let pixels = image.pixels.as_ref().expect("pixels");
        let rgba = pixels.rgba.load().expect("loads");
        let at = (y * pixels.width as usize + x) * 4;
        [rgba[at], rgba[at + 1], rgba[at + 2]]
    }

    fn update_src(slots: &LottieSlots, id: &str, src: &str) -> Result<(), String> {
        slots.update(&json!({"id": id, "frame": 0, "fps": 30, "payload": {"src": src}}))
    }

    fn setup(root: &std::path::Path) -> LottieSlots {
        let assets = Arc::new(AssetResolver::new(root, &[]).expect("resolver"));
        LottieSlots::new(assets)
    }

    #[test]
    fn colors_prop_accepts_css_colour_spellings() {
        let data = json!({
            "id": "c", "frame": 0, "fps": 30,
            "colors": {
                "#ff0000": "red",
                "#00ff00": "hsl(120 100% 50%)",
                "#0000ff": "rgba(0 0 255 / 50%)",
                "#000000": "#0f8"
            }
        });
        let frame = parse_frame_state(&data, None).expect("parses colours");
        let colors = &frame.options.colors;
        let near = |key: &str, expected: [f32; 4]| {
            let actual = colors.get(key).expect(key);
            for (a, b) in actual.iter().zip(expected) {
                assert!((a - b).abs() < 0.01, "{key}: {actual:?} != {expected:?}");
            }
        };
        near("#ff0000", [1.0, 0.0, 0.0, 1.0]);
        near("#00ff00", [0.0, 1.0, 0.0, 1.0]);
        near("#0000ff", [0.0, 0.0, 1.0, 0.5]);
        near("#000000", [0.0, 1.0, 136.0 / 255.0, 1.0]);
    }

    #[test]
    fn animation_cache_key_tracks_source_directory_and_external_image_contents() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path();
        let bytes = image_animation();
        for name in ["a", "b"] {
            std::fs::create_dir_all(root.join(name).join("images")).unwrap();
            std::fs::write(root.join(name).join("anim.json"), &bytes).unwrap();
        }
        std::fs::write(root.join("a/images/pic.svg"), svg("#ff0000")).unwrap();
        std::fs::write(root.join("b/images/pic.svg"), svg("#00ff00")).unwrap();
        let slots = setup(root);

        update_src(&slots, "s1", "a/anim.json").expect("loads a");
        update_src(&slots, "s2", "b/anim.json").expect("loads b");
        let mut a = carrier_list("s1_1", "16x16", 1.0, 16.0);
        let mut b = carrier_list("s2_1", "16x16", 1.0, 16.0);
        slots.resolve(&mut a, 0.0).expect("resolves a");
        slots.resolve(&mut b, 0.0).expect("resolves b");
        let (ra, rb) = (resolved_rgb(&a, 8, 8), resolved_rgb(&b, 8, 8));
        assert!(ra[0] > 200 && ra[1] < 60, "a keeps its red image: {ra:?}");
        assert!(rb[1] > 200 && rb[0] < 60, "b uses its own green image: {rb:?}");

        std::fs::write(root.join("b/images/pic.svg"), svg("#0000ff")).unwrap();
        update_src(&slots, "s3", "b/anim.json").expect("reloads b");
        let mut c = carrier_list("s3_1", "16x16", 1.0, 16.0);
        slots.resolve(&mut c, 0.0).expect("resolves updated b");
        let rc = resolved_rgb(&c, 8, 8);
        assert!(rc[2] > 200 && rc[0] < 60, "an updated image replaces the cached one: {rc:?}");
    }

    #[test]
    fn lottie_and_info_reject_traversal_and_absolute_paths() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("app");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(dir.path().join("secret.json"), square_animation()).unwrap();
        let assets = AssetResolver::new(&root, &[]).expect("resolver");
        let slots = LottieSlots::new(Arc::new(AssetResolver::new(&root, &[]).expect("resolver")));
        for bad in ["../secret.json", "/etc/hosts"] {
            let info = read_info(bad, &assets).expect_err(bad);
            assert!(
                info.contains("outside")
                    || info.contains("escape")
                    || info.contains("absolute")
                    || info.contains("asset root"),
                "read_info {bad}: {info}"
            );
            let error = update_src(&slots, "bad", bad).expect_err(bad);
            assert!(
                error.contains("outside")
                    || error.contains("escape")
                    || error.contains("absolute")
                    || error.contains("asset root"),
                "Lottie {bad}: {error}"
            );
        }
        let error = read_info("../secret.json", &assets).expect_err("traversal");
        assert!(
            error.contains("outside")
                || error.contains("escape")
                || error.contains("absolute")
                || error.contains("asset root"),
            "{error}"
        );
    }

    #[test]
    fn lottie_reads_enforce_the_32_mib_cap_before_reading() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path();
        let huge = root.join("huge.json");
        File::create(&huge).unwrap().set_len(MAX_JSON_BYTES as u64 + 1).unwrap();
        let assets = AssetResolver::new(root, &[]).expect("resolver");
        let error = read_info("huge.json", &assets).expect_err("too large");
        assert!(error.contains("limit"), "{error}");
        let slots = LottieSlots::new(Arc::new(AssetResolver::new(root, &[]).expect("resolver")));
        let error = update_src(&slots, "huge", "huge.json").expect_err("too large");
        assert!(error.contains("limit"), "{error}");

        std::fs::create_dir_all(root.join("images")).unwrap();
        std::fs::write(root.join("anim.json"), image_animation()).unwrap();
        let huge_image = root.join("images/pic.svg");
        File::create(&huge_image).unwrap().set_len(MAX_JSON_BYTES as u64 + 1).unwrap();
        let error = update_src(&slots, "img", "anim.json").expect_err("image too large");
        assert!(error.contains("limit"), "{error}");
    }

    #[test]
    fn resolve_image_honors_pixel_ratio_and_keys_by_ratio() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(dir.path().join("anim.json"), square_animation()).unwrap();
        let slots = setup(dir.path());
        update_src(&slots, "p1", "anim.json").expect("loads");

        let mut logical = carrier_list("p1_1", "16x16", 2.0, 16.0);
        slots.resolve(&mut logical, 0.0).expect("resolves");
        let image = image_item(&logical);
        assert_eq!(image.natural_size, Some(Size::new(32.0, 32.0)));
        let pixels = image.pixels.as_ref().expect("pixels");
        assert_eq!((pixels.width, pixels.height), (32, 32));
        let rgba = pixels.rgba.load().expect("loads");
        let at = |x: usize, y: usize| {
            let i = (y * 32 + x) * 4;
            [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
        };
        assert!(at(16, 16)[0] > 200 && at(16, 16)[3] > 200, "the centre is painted at 2x");
        assert_eq!(at(1, 1)[3], 0, "the 2x edge outside the square stays crisp and transparent");
        assert!(at(9, 16)[0] > 200, "the 2x square starts at device x 8");
        assert_eq!(at(7, 16)[3], 0, "device x 7 is outside the 2x square");
        let high_key = image.key.clone();

        let mut hi = carrier_list("p1_1", "16x16", 2.0, 32.0);
        let mut lo = carrier_list("p1_1", "32x32", 1.0, 32.0);
        slots.resolve(&mut hi, 0.0).expect("resolves hi");
        slots.resolve(&mut lo, 0.0).expect("resolves lo");
        assert_eq!(image_item(&hi).pixels.as_ref().unwrap().width, 32);
        assert_eq!(image_item(&lo).pixels.as_ref().unwrap().width, 32);
        assert_ne!(image_item(&hi).key, image_item(&lo).key, "pixel ratio is part of the resolved cache key");
        assert_ne!(high_key, image_item(&lo).key);
    }
}
