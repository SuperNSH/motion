use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap, HashSet},
    sync::{Arc, LazyLock, Mutex, PoisonError, Weak},
};

use base64::Engine as _;
use nsh_scene::display::Pixels;
use rustc_hash::FxHashMap;
use serde_json::Value;
use skia_safe::{
    AlphaType, BlendMode, Canvas, ClipOp, Color, Color4f, ColorType, Data, FilterMode, Font, FontMgr, FontStyle, Image,
    ImageInfo, Matrix, Paint as SkPaint, PaintCap, PaintJoin, PaintStyle, Path, PathBuilder, PathFillType, PathOp,
    PathVerb, Point, Rect, RuntimeEffect, SamplingOptions,
    canvas::SaveLayerRec,
    gradient::{Colors as GradientColors, Gradient, Interpolation, shaders},
    images,
    surfaces::raster_n32_premul,
};

use crate::{
    painter::{SkiaImageContext, SkiaImageSource},
    runtime_shader::decode_image_pixels,
};

const MAX_JSON_BYTES: usize = 32 << 20;
const MAX_CANVAS_DIM: u32 = 8192;
const MAX_PRECOMP_DEPTH: usize = 16;
const MAX_SHAPE_DEPTH: usize = 64;
const KAPPA: f64 = 0.5522847498;
const LINEAR_OUT: f64 = 1.0 / 3.0;
const LINEAR_IN: f64 = 2.0 / 3.0;
const BISECTIONS: usize = 48;
const ARC_SAMPLES: usize = 64;
const CURVE_SAMPLES: usize = 16;
const MAX_COPIES: f64 = 1000.0;
const MAX_GRADIENT_STOPS: usize = 1000;
const MAX_POLYSTAR_POINTS: f64 = 10000.0;
const MAX_REPEAT_BUDGET: usize = 8192;
const BIG: f64 = 1.0e6;

#[derive(Clone, Debug)]
pub struct LottieMarker {
    pub name: String,
    pub frame: f64,
    pub duration_in_frames: f64,
}

#[derive(Clone, Debug)]
pub struct LottieInfo {
    pub width: f64,
    pub height: f64,
    pub fps: f64,
    pub frames: f64,
    pub duration: f64,
    pub markers: Vec<LottieMarker>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LottieDirection {
    Forward,
    Reverse,
    Alternate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LottieResizeMode {
    Contain,
    Cover,
    Fill,
    None,
}

#[derive(Clone, Debug)]
pub struct LottieOptions {
    pub playback_rate: f64,
    pub looped: bool,
    pub direction: LottieDirection,
    pub from: Option<f64>,
    pub to: Option<f64>,
    pub resize_mode: LottieResizeMode,
    pub colors: BTreeMap<String, [f32; 4]>,
}

impl Default for LottieOptions {
    fn default() -> Self {
        Self {
            playback_rate: 1.0,
            looped: false,
            direction: LottieDirection::Forward,
            from: None,
            to: None,
            resize_mode: LottieResizeMode::Contain,
            colors: BTreeMap::new(),
        }
    }
}

#[derive(Clone)]
pub struct LottieScene {
    pub animation: Arc<LottieAnimation>,
    pub frame: f64,
    pub fps: f64,
    pub options: LottieOptions,
    pub pixel_size: (u32, u32),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LineCap {
    Butt,
    Round,
    Square,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LineJoin {
    Miter,
    Round,
    Bevel,
}

#[derive(Clone)]
struct KeyVec {
    t: f64,
    hold: bool,
    s: Vec<f64>,
    ox: Vec<f64>,
    oy: Vec<f64>,
    ix: Vec<f64>,
    iy: Vec<f64>,
    to: Option<[f64; 2]>,
    ti: Option<[f64; 2]>,
}

#[derive(Clone)]
enum VecProp {
    Const(Vec<f64>),
    Keys(Vec<KeyVec>),
}

#[derive(Clone)]
struct PathValue {
    closed: bool,
    v: Vec<[f64; 2]>,
    i: Vec<[f64; 2]>,
    o: Vec<[f64; 2]>,
}

#[derive(Clone)]
struct PathKey {
    t: f64,
    hold: bool,
    s: PathValue,
    ox: f64,
    oy: f64,
    ix: f64,
    iy: f64,
}

#[derive(Clone)]
enum PathProp {
    Const(PathValue),
    Keys(Vec<PathKey>),
}

#[derive(Clone)]
struct Transform {
    anchor: VecProp,
    split_position: Option<(VecProp, VecProp)>,
    position: VecProp,
    scale: VecProp,
    rotation: VecProp,
    skew: VecProp,
    skew_axis: VecProp,
    opacity: VecProp,
}

#[derive(Clone)]
struct StrokeDef {
    width: VecProp,
    cap: LineCap,
    join: LineJoin,
    miter: f64,
    dashes: Vec<(char, VecProp)>,
}

#[derive(Clone)]
enum ColorDef {
    Solid { rgb: VecProp },
    Gradient { radial: bool, count: usize, stops: VecProp, start: VecProp, end: VecProp },
}

#[derive(Clone)]
struct RepeatDef {
    copies: VecProp,
    offset: VecProp,
    above: bool,
    anchor: VecProp,
    position: VecProp,
    scale: VecProp,
    rotation: VecProp,
    start: VecProp,
    end: VecProp,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MergeMode {
    Merge,
    Add,
    Subtract,
    Intersect,
    Exclude,
}

#[derive(Clone)]
enum ShapeItem {
    Group { items: Vec<ShapeItem>, transform: Transform },
    Path { path: PathProp },
    Rect { position: VecProp, size: VecProp, roundness: VecProp, reversed: bool },
    Ellipse { position: VecProp, size: VecProp, reversed: bool },
    Polystar { star: bool, position: VecProp, outer: VecProp, inner: VecProp, points: VecProp, rotation: VecProp },
    Fill { color: ColorDef, opacity: VecProp, even_odd: bool },
    Stroke { color: ColorDef, opacity: VecProp, stroke: StrokeDef },
    Trim { start: VecProp, end: VecProp, offset: VecProp, joined: bool },
    Round { radius: VecProp },
    Merge { mode: MergeMode },
    Repeat(RepeatDef),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MaskMode {
    Add,
    Subtract,
    Intersect,
}

#[derive(Clone)]
struct MaskDef {
    mode: MaskMode,
    inverted: bool,
    opacity: VecProp,
    path: PathProp,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MatteKind {
    Alpha,
    AlphaInverted,
    Luma,
    LumaInverted,
}

struct LottieImage {
    width: u32,
    height: u32,
    rgba: Arc<Vec<u8>>,
    premultiplied: bool,
}

#[derive(Clone)]
struct TextDoc {
    time: f64,
    text: String,
    font: String,
    size: f64,
    color: Vec<f64>,
    justify: f64,
    tracking: f64,
    leading: f64,
}

enum LayerContent {
    None,
    Shapes(Vec<ShapeItem>),
    Solid { rgb: [f32; 3], width: f64, height: f64 },
    Image { image: Arc<LottieImage>, width: f64, height: f64 },
    Precomp { comp: Arc<Comp>, width: Option<f64>, height: Option<f64> },
    Text { docs: Vec<TextDoc> },
}

struct Layer {
    name: String,
    index: f64,
    parent: Option<f64>,
    in_point: f64,
    out_point: f64,
    start_time: f64,
    stretch: f64,
    time_remap: Option<VecProp>,
    transform: Transform,
    masks: Vec<MaskDef>,
    matte: Option<MatteKind>,
    matte_parent: Option<f64>,
    matte_source: bool,
    hidden: bool,
    auto_orient: bool,
    blend: BlendMode,
    content: LayerContent,
}

struct Comp {
    layers: Vec<Layer>,
    by_index: HashMap<u64, usize>,
}

pub struct LottieAnimation {
    fps: f64,
    in_point: f64,
    out_point: f64,
    width: f64,
    height: f64,
    root: Arc<Comp>,
    hash: String,
}

impl LottieScene {
    pub fn root_time(&self) -> Result<f64, String> {
        let animation = &self.animation;
        let frames = animation.out_point - animation.in_point;
        let from = self.options.from.unwrap_or(0.0);
        let to = self.options.to.unwrap_or(frames);
        if !(from >= 0.0 && to <= frames && to > from) {
            return Err(format!(
                "<Lottie>: from and to must be a range inside the animation's {frames} frames, got {from} to {to}"
            ));
        }
        if !self.fps.is_finite() || self.fps <= 0.0 {
            return Err(format!("<Lottie>: fps must be positive, got {}", self.fps));
        }
        if !self.options.playback_rate.is_finite() || self.options.playback_rate <= 0.0 {
            return Err(format!(
                "<Lottie>: playbackRate must be a positive number, got {}",
                self.options.playback_rate
            ));
        }
        let span = to - from;
        let elapsed = (self.frame / self.fps) * animation.fps * self.options.playback_rate;
        let last = span - 1.0;
        let mut position = if self.options.direction == LottieDirection::Alternate && self.options.looped {
            let cycle = modulo(elapsed, 2.0 * span);
            if cycle < span { cycle } else { 2.0 * span - 1.0 - cycle }
        } else if self.options.looped {
            let cycle = modulo(elapsed, span);
            if self.options.direction == LottieDirection::Reverse { modulo(last - cycle, span) } else { cycle }
        } else {
            let held = elapsed.min(last.max(0.0));
            if self.options.direction == LottieDirection::Reverse { last.max(0.0) - held } else { held }
        };
        if !position.is_finite() {
            position = 0.0;
        }
        Ok(animation.in_point + from + position)
    }

    pub fn cache_key(&self) -> Result<String, String> {
        use std::fmt::Write as _;
        let time = self.root_time()?;
        let (pw, ph) = self.pixel_size;
        let mut colors_hash = 14695981039346656037u64;
        for (key, color) in &self.options.colors {
            for byte in key.as_bytes() {
                colors_hash ^= u64::from(*byte);
                colors_hash = colors_hash.wrapping_mul(0x100000001b3);
            }
            for channel in color {
                for byte in channel.to_bits().to_le_bytes() {
                    colors_hash ^= u64::from(byte);
                    colors_hash = colors_hash.wrapping_mul(0x100000001b3);
                }
            }
        }
        let mut key = String::with_capacity(96);
        let _ = write!(
            key,
            "{}:{:016x}:{:016x}:{:02x}:{}x{}",
            self.animation.hash,
            time.to_bits(),
            colors_hash,
            resize_tag(self.options.resize_mode),
            pw,
            ph
        );
        Ok(key)
    }

    pub fn render_rgba(&self) -> Result<Vec<u8>, String> {
        let (width, height) = self.pixel_size;
        check_pixel_size(width, height)?;
        let mut surface = raster_n32_premul((width as i32, height as i32))
            .ok_or_else(|| format!("Lottie: cannot allocate {width}x{height} raster surface"))?;
        render_into_surface(self, &mut surface)?;
        let row_bytes = width as usize * 4;
        let info = ImageInfo::new((width as i32, height as i32), ColorType::RGBA8888, AlphaType::Premul, None);
        let mut out = vec![0u8; row_bytes * height as usize];
        if !surface.read_pixels(&info, &mut out, row_bytes, (0, 0)) {
            return Err(format!("Lottie: cannot read {width}x{height} surface"));
        }
        Ok(out)
    }

    pub fn render_on_gpu(&self, ctx: &mut SkiaImageContext<'_>) -> Result<Image, String> {
        let (width, height) = self.pixel_size;
        check_pixel_size(width, height)?;
        let mut surface = ctx
            .surface(width as i32, height as i32)
            .ok_or_else(|| format!("Lottie: cannot allocate {width}x{height} GPU surface"))?;
        render_into_surface(self, &mut surface)?;
        Ok(surface.image_snapshot())
    }
}

fn resize_tag(mode: LottieResizeMode) -> u8 {
    match mode {
        LottieResizeMode::Contain => 0,
        LottieResizeMode::Cover => 1,
        LottieResizeMode::Fill => 2,
        LottieResizeMode::None => 3,
    }
}

fn check_pixel_size(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 || width > MAX_CANVAS_DIM || height > MAX_CANVAS_DIM {
        return Err(format!("Lottie: canvas size must be 1..={MAX_CANVAS_DIM}, got {width}x{height}"));
    }
    Ok(())
}

fn render_into_surface(scene: &LottieScene, surface: &mut skia_safe::Surface) -> Result<(), String> {
    let (width, height) = scene.pixel_size;
    let time = scene.root_time()?;
    let animation = &scene.animation;
    let root = fit_of(scene.options.resize_mode, animation.width, animation.height, width as f64, height as f64);
    let canvas = surface.canvas();
    canvas.clear(Color::TRANSPARENT);
    let budget = Cell::new(0usize);
    let draw = Draw { canvas, scene, root, animation, budget: &budget };
    draw.draw_comp(&animation.root, time, IDENTITY, 1.0)
}

fn fit_of(mode: LottieResizeMode, width: f64, height: f64, box_width: f64, box_height: f64) -> Mat {
    let fit_x = box_width / width;
    let fit_y = box_height / height;
    let scale = match mode {
        LottieResizeMode::Contain => fit_x.min(fit_y),
        LottieResizeMode::Cover => fit_x.max(fit_y),
        _ => 1.0,
    };
    let (sx, sy) = if mode == LottieResizeMode::Fill { (fit_x, fit_y) } else { (scale, scale) };
    [sx, 0.0, 0.0, sy, (box_width - width * sx) / 2.0, (box_height - height * sy) / 2.0]
}

type AssetLoader<'a> = &'a dyn Fn(&str) -> Result<Vec<u8>, String>;
type Easing = (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>);
type FrameEntry<'a> = (&'a serde_json::Map<String, Value>, f64, Value);

pub fn inspect(bytes: &[u8]) -> Result<LottieInfo, String> {
    if bytes.len() > MAX_JSON_BYTES {
        return Err(format!("Lottie: animation JSON is {} bytes, over the {MAX_JSON_BYTES} byte limit", bytes.len()));
    }
    if bytes.starts_with(b"PK") {
        return Err("Lottie: .lottie archives are not supported: unzip it and pass its animation JSON".to_owned());
    }
    let root: Value =
        serde_json::from_slice(bytes).map_err(|error| format!("Lottie: animation is not valid JSON: {error}"))?;
    let object = root.as_object().ok_or("Lottie: the animation must be an object")?;
    let width = positive_of(object.get("w"), "w")?;
    let height = positive_of(object.get("h"), "h")?;
    let fps = positive_of(object.get("fr"), "fr")?;
    let in_point = number_of(object.get("ip"), "ip", 0.0)?;
    let out_point = number_of(object.get("op"), "op", f64::NAN)?;
    let frames = out_point - in_point;
    if frames.is_nan() || frames <= 0.0 {
        return Err("Lottie: op must come after ip".to_owned());
    }
    let markers = markers_of(object.get("markers"), in_point)?;
    Ok(LottieInfo { width, height, fps, frames, duration: frames / fps, markers })
}

pub fn parse_animation(
    bytes: &[u8],
    dir: Option<&str>,
    loader: Option<AssetLoader<'_>>,
) -> Result<Arc<LottieAnimation>, String> {
    parse_animation_with_hash(bytes, dir, loader, None)
}

pub fn parse_animation_with_hash(
    bytes: &[u8],
    dir: Option<&str>,
    loader: Option<AssetLoader<'_>>,
    hash: Option<&str>,
) -> Result<Arc<LottieAnimation>, String> {
    if bytes.len() > MAX_JSON_BYTES {
        return Err(format!("Lottie: animation JSON is {} bytes, over the {MAX_JSON_BYTES} byte limit", bytes.len()));
    }
    if bytes.starts_with(b"PK") {
        return Err("Lottie: .lottie archives are not supported: unzip it and pass its animation JSON".to_owned());
    }
    let root: Value =
        serde_json::from_slice(bytes).map_err(|error| format!("Lottie: animation is not valid JSON: {error}"))?;
    let object = root.as_object().ok_or("Lottie: the animation must be an object")?;
    if !object.get("layers").is_some_and(Value::is_array) {
        return Err("Lottie: the animation has no layer list".to_owned());
    }
    let width = positive_of(object.get("w"), "w")?;
    let height = positive_of(object.get("h"), "h")?;
    let fps = positive_of(object.get("fr"), "fr")?;
    let in_point = number_of(object.get("ip"), "ip", 0.0)?;
    let out_point = number_of(object.get("op"), "op", f64::NAN)?;
    if out_point.is_nan() || in_point.is_nan() || out_point <= in_point {
        return Err(format!("Lottie: op must come after ip, got {out_point} after {in_point}"));
    }
    markers_of(object.get("markers"), in_point)?;
    let mut assets = BTreeMap::new();
    if let Some(list) = object.get("assets").and_then(Value::as_array) {
        for entry in list {
            let asset = rec_of(entry, "asset")?;
            let id = asset.get("id").and_then(|id| match id {
                Value::String(text) => Some(text.clone()),
                Value::Number(number) => Some(number.to_string()),
                _ => None,
            });
            if let Some(id) = id {
                assets.insert(id, entry);
            }
        }
    }
    let mut ctx = ParseCtx { dir, loader, assets, comps: HashMap::new(), active: HashSet::new() };
    let layers = layers_of(object.get("layers"), "the animation", out_point, &mut ctx, 0)?;
    let root_comp = Arc::new(comp_from_layers(layers));
    let hash = hash.map(str::to_owned).unwrap_or_else(|| blake3::hash(bytes).to_hex().to_string());
    Ok(Arc::new(LottieAnimation { fps, in_point, out_point, width, height, root: root_comp, hash }))
}

fn comp_from_layers(layers: Vec<Layer>) -> Comp {
    let mut by_index = HashMap::new();
    for (position, layer) in layers.iter().enumerate() {
        let bits = if layer.index == 0.0 { 0u64 } else { layer.index.to_bits() };
        by_index.entry(bits).or_insert(position);
    }
    Comp { layers, by_index }
}

fn markers_of(value: Option<&Value>, in_point: f64) -> Result<Vec<LottieMarker>, String> {
    let Some(list) = value.and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut markers = Vec::with_capacity(list.len());
    for entry in list {
        let marker = rec_of(entry, "marker")?;
        markers.push(LottieMarker {
            name: marker.get("cm").and_then(Value::as_str).unwrap_or("").to_owned(),
            frame: number_of(marker.get("tm"), "marker time", 0.0)? - in_point,
            duration_in_frames: number_of(marker.get("dr"), "marker duration", 0.0)?,
        });
    }
    Ok(markers)
}

struct ParseCtx<'a> {
    dir: Option<&'a str>,
    loader: Option<AssetLoader<'a>>,
    assets: BTreeMap<String, &'a Value>,
    comps: HashMap<String, Arc<Comp>>,
    active: HashSet<String>,
}

fn rec_of<'a>(value: &'a Value, where_: &str) -> Result<&'a serde_json::Map<String, Value>, String> {
    value.as_object().ok_or_else(|| format!("Lottie: {where_} must be an object, got {}", describe(value)))
}

fn describe(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Array(_) => "an array".to_owned(),
        Value::Object(_) => "an object".to_owned(),
        Value::String(text) => format!("{text:?}"),
        other => other.to_string(),
    }
}

fn numbers_of(value: &Value, where_: &str) -> Result<Vec<f64>, String> {
    let list: Vec<&Value> = match value {
        Value::Array(items) => items.iter().collect(),
        other => vec![other],
    };
    let mut out = Vec::with_capacity(list.len());
    for entry in list {
        let number = entry
            .as_f64()
            .filter(|number| number.is_finite())
            .ok_or_else(|| format!("Lottie: {where_} must hold finite numbers, got {}", describe(entry)))?;
        out.push(number);
    }
    if out.is_empty() {
        return Err(format!("Lottie: {where_} must hold at least one number"));
    }
    Ok(out)
}

fn number_of(value: Option<&Value>, where_: &str, fallback: f64) -> Result<f64, String> {
    match value {
        None | Some(Value::Null) => Ok(fallback),
        Some(value) => Ok(numbers_of(value, where_)?.first().copied().unwrap_or(fallback)),
    }
}

fn positive_of(value: Option<&Value>, key: &str) -> Result<f64, String> {
    let number = number_of(value, key, f64::NAN)?;
    if number.is_nan() || number <= 0.0 {
        return Err(format!(
            "Lottie: {key} must be a positive number, got {}",
            value.map_or_else(|| "undefined".to_owned(), describe)
        ));
    }
    Ok(number)
}

fn tangent_of(value: Option<&Value>, dimension: usize, fallback: f64, where_: &str) -> Result<Vec<f64>, String> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(vec![fallback; dimension]);
    };
    let list = numbers_of(value, where_)?;
    Ok((0..dimension).map(|index| list.get(index).or_else(|| list.first()).copied().unwrap_or(fallback)).collect())
}

fn easing_of(frame: &serde_json::Map<String, Value>, dimension: usize, where_: &str) -> Result<Easing, String> {
    let out = frame.get("o").and_then(Value::as_object);
    let inn = frame.get("i").and_then(Value::as_object);
    let ox = tangent_of(out.and_then(|o| o.get("x")), dimension, LINEAR_OUT, where_)?;
    let oy = tangent_of(out.and_then(|o| o.get("y")), dimension, LINEAR_OUT, where_)?;
    let ix = tangent_of(inn.and_then(|i| i.get("x")), dimension, LINEAR_IN, where_)?;
    let iy = tangent_of(inn.and_then(|i| i.get("y")), dimension, LINEAR_IN, where_)?;
    Ok((ox, oy, ix, iy))
}

fn pair_of(value: Option<&Value>, where_: &str) -> Result<Option<[f64; 2]>, String> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let list = numbers_of(value, where_)?;
    if list.len() >= 2 { Ok(Some([list[0], list[1]])) } else { Ok(None) }
}

fn frame_entries<'a>(list: &'a [Value], where_: &str) -> Result<Vec<FrameEntry<'a>>, String> {
    if list.is_empty() {
        return Err(format!("Lottie: {where_} is animated but has no keyframes"));
    }
    let mut entries: Vec<(&serde_json::Map<String, Value>, f64, Value)> = Vec::with_capacity(list.len());
    for (index, entry) in list.iter().enumerate() {
        let frame = rec_of(entry, &format!("{where_} keyframe {index}"))?;
        let value = if let Some(value) = frame.get("s") {
            value.clone()
        } else if let Some((previous, _, _)) = entries.last() {
            previous.get("e").cloned().ok_or_else(|| format!("Lottie: {where_} keyframe {index} has no value"))?
        } else {
            return Err(format!("Lottie: {where_} keyframe {index} has no value"));
        };
        let time = number_of(frame.get("t"), &format!("{where_} keyframe {index} time"), 0.0)?;
        entries.push((frame, time, value));
    }
    Ok(entries)
}

fn prop_of(raw: &Value, where_: &str) -> Result<VecProp, String> {
    let prop = rec_of(raw, where_)?;
    if prop.get("a").and_then(Value::as_f64) != Some(1.0) {
        let k = prop.get("k").ok_or_else(|| format!("Lottie: {where_} has no value"))?;
        return Ok(VecProp::Const(numbers_of(k, where_)?));
    }
    let list = prop.get("k").and_then(Value::as_array).cloned().unwrap_or_default();
    let entries = frame_entries(&list, where_)?;
    let dimension = numbers_of(&entries[0].2, where_)?.len();
    let mut keys = Vec::with_capacity(entries.len());
    for (frame, time, value) in entries {
        let s = numbers_of(&value, where_)?;
        let (ox, oy, ix, iy) = easing_of(frame, dimension, where_)?;
        keys.push(KeyVec {
            t: time,
            hold: frame.get("h").and_then(Value::as_f64) == Some(1.0),
            s,
            ox,
            oy,
            ix,
            iy,
            to: pair_of(frame.get("to"), where_)?,
            ti: pair_of(frame.get("ti"), where_)?,
        });
    }
    Ok(VecProp::Keys(keys))
}

fn prop_or(raw: &serde_json::Map<String, Value>, key: &str, where_: &str, fallback: &[f64]) -> Result<VecProp, String> {
    match raw.get(key) {
        None => Ok(VecProp::Const(fallback.to_vec())),
        Some(value) => prop_of(value, &format!("{where_} {key}")),
    }
}

fn points_of(value: Option<&Value>, where_: &str) -> Result<Vec<[f64; 2]>, String> {
    let Some(value) = value else {
        return Err(format!("Lottie: {where_} must be a list of points, got undefined"));
    };
    let items = value
        .as_array()
        .ok_or_else(|| format!("Lottie: {where_} must be a list of points, got {}", describe(value)))?;
    let mut out = Vec::with_capacity(items.len());
    for point in items {
        let pair = numbers_of(point, where_)?;
        out.push([pair.first().copied().unwrap_or(0.0), pair.get(1).copied().unwrap_or(0.0)]);
    }
    Ok(out)
}

fn path_value_of(value: &Value, where_: &str) -> Result<PathValue, String> {
    let unwrapped = match value {
        Value::Array(items) if items.len() == 1 => &items[0],
        other => other,
    };
    let shape = rec_of(unwrapped, where_)?;
    let v = points_of(shape.get("v"), where_)?;
    let i = points_of(shape.get("i"), where_)?;
    let o = points_of(shape.get("o"), where_)?;
    if i.len() != v.len() || o.len() != v.len() {
        return Err(format!("Lottie: {where_} has vertices and tangents of different lengths"));
    }
    Ok(PathValue { closed: shape.get("c") == Some(&Value::Bool(true)), v, i, o })
}

fn path_prop(raw: &Value, where_: &str) -> Result<PathProp, String> {
    let prop = rec_of(raw, where_)?;
    if prop.get("a").and_then(Value::as_f64) != Some(1.0) {
        let k = prop.get("k").ok_or_else(|| format!("Lottie: {where_} has no value"))?;
        return Ok(PathProp::Const(path_value_of(k, where_)?));
    }
    let list = prop.get("k").and_then(Value::as_array).cloned().unwrap_or_default();
    let entries = frame_entries(&list, where_)?;
    let mut keys = Vec::with_capacity(entries.len());
    for (frame, time, value) in entries {
        let s = path_value_of(&value, where_)?;
        let (ox, oy, ix, iy) = easing_of(frame, 1, where_)?;
        keys.push(PathKey {
            t: time,
            hold: frame.get("h").and_then(Value::as_f64) == Some(1.0),
            s,
            ox: ox.first().copied().unwrap_or(LINEAR_OUT),
            oy: oy.first().copied().unwrap_or(LINEAR_OUT),
            ix: ix.first().copied().unwrap_or(LINEAR_IN),
            iy: iy.first().copied().unwrap_or(LINEAR_IN),
        });
    }
    Ok(PathProp::Keys(keys))
}

fn is_static_zero(value: Option<&Value>) -> Result<bool, String> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(true);
    };
    if let Some(object) = value.as_object() {
        if object.get("a").and_then(Value::as_f64) == Some(1.0) {
            return Ok(false);
        }
        if let Some(k) = object.get("k") {
            return Ok(numbers_of(k, "value")?.iter().all(|entry| *entry == 0.0));
        }
    }
    Ok(numbers_of(value, "value")?.iter().all(|entry| *entry == 0.0))
}

fn reject_unsupported(raw: &serde_json::Map<String, Value>, name: &str) -> Result<(), String> {
    let where_ = format!("Lottie layer {name:?}");
    if let Some(effects) = raw.get("ef").and_then(Value::as_array)
        && !effects.is_empty()
    {
        let effect = effects[0].get("nm").and_then(Value::as_str).unwrap_or("effect");
        return Err(format!("{where_}: effect {effect:?} is not supported"));
    }
    if let Some(styles) = raw.get("sy").and_then(Value::as_array)
        && !styles.is_empty()
    {
        let style = styles[0].get("nm").and_then(Value::as_str).unwrap_or("layer style");
        return Err(format!("{where_}: layer style {style:?} is not supported"));
    }
    let ks = raw.get("ks").and_then(Value::as_object);
    if raw.get("ddd").and_then(Value::as_f64) == Some(1.0) {
        let rotation_animated = ["rx", "ry", "rz"].iter().any(|key| {
            ks.and_then(|ks| ks.get(*key)).is_some_and(|value| !is_static_zero(Some(value)).unwrap_or(false))
        });
        let z_offset = ks
            .and_then(|ks| ks.get("p"))
            .and_then(Value::as_object)
            .and_then(|p| p.get("k"))
            .and_then(Value::as_array)
            .and_then(|k| k.get(2))
            .and_then(Value::as_f64)
            .is_some_and(|z| z != 0.0);
        if rotation_animated || z_offset {
            return Err(format!("{where_}: 3D layers are not supported"));
        }
    }
    if let Some((owner, key)) = expression_of_object(raw, "", "layer") {
        let name_ = if owner == "layer" || owner == "tr" {
            match key.as_str() {
                "o" => "opacity".to_owned(),
                "r" => "rotation".to_owned(),
                "p" => "position".to_owned(),
                "a" => "anchor point".to_owned(),
                "s" => "scale".to_owned(),
                "sk" => "skew".to_owned(),
                "sa" => "skew axis".to_owned(),
                other => format!("{other:?}"),
            }
        } else {
            format!("{key:?} of a {owner} shape")
        };
        return Err(format!("{where_}: an expression on {name_} is not supported"));
    }
    Ok(())
}

fn expression_of(value: &Value, key: &str, owner: &str) -> Option<(String, String)> {
    match value {
        Value::Array(items) => items.iter().find_map(|entry| expression_of(entry, key, owner)),
        Value::Object(object) => expression_of_object(object, key, owner),
        _ => None,
    }
}

fn expression_of_object(object: &serde_json::Map<String, Value>, key: &str, owner: &str) -> Option<(String, String)> {
    if let Some(expression) = object.get("x").and_then(Value::as_str)
        && !expression.trim().is_empty()
    {
        return Some((owner.to_owned(), key.to_owned()));
    }
    let scope = object.get("ty").and_then(Value::as_str).unwrap_or(owner);
    for (child, entry) in object {
        if child == "x" {
            continue;
        }
        if let Some(found) = expression_of(entry, child, scope) {
            return Some(found);
        }
    }
    None
}

fn transform_of(raw: Option<&Value>, where_: &str) -> Result<Transform, String> {
    let empty = serde_json::Map::new();
    let ks = match raw {
        None | Some(Value::Null) => &empty,
        Some(value) => rec_of(value, &format!("{where_} transform"))?,
    };
    let split_position = match ks.get("p") {
        Some(Value::Object(p)) if p.get("s") == Some(&Value::Bool(true)) => {
            let x = prop_of(
                p.get("x").ok_or_else(|| format!("Lottie: {where_} position x is missing"))?,
                &format!("{where_} position x"),
            )?;
            let y = prop_of(
                p.get("y").ok_or_else(|| format!("Lottie: {where_} position y is missing"))?,
                &format!("{where_} position y"),
            )?;
            Some((x, y))
        }
        _ => None,
    };
    let position = if split_position.is_some() {
        VecProp::Const(vec![0.0, 0.0])
    } else {
        match ks.get("p") {
            None | Some(Value::Null) => VecProp::Const(vec![0.0, 0.0]),
            Some(value) => prop_of(value, &format!("{where_} position"))?,
        }
    };
    let rotation_key = if !ks.contains_key("r") && ks.contains_key("rz") { "rz" } else { "r" };
    Ok(Transform {
        anchor: prop_or(ks, "a", where_, &[0.0, 0.0])?,
        split_position,
        position,
        scale: prop_or(ks, "s", where_, &[100.0, 100.0])?,
        rotation: prop_or(ks, rotation_key, where_, &[0.0])?,
        skew: prop_or(ks, "sk", where_, &[0.0])?,
        skew_axis: prop_or(ks, "sa", where_, &[0.0])?,
        opacity: prop_or(ks, "o", where_, &[100.0])?,
    })
}

fn validate_gradient_values(values: &[f64], count: usize, where_: &str) -> Result<(), String> {
    let needed = count.checked_mul(4).ok_or_else(|| format!("Lottie: {where_} gradient stop count overflows"))?;
    if count > values.len() / 4 || needed > values.len() {
        return Err(format!("Lottie: {where_} gradient has {count} stops but only {} values", values.len()));
    }
    if values.iter().any(|value| !value.is_finite()) {
        return Err(format!("Lottie: {where_} gradient values must be finite"));
    }
    Ok(())
}

fn validate_gradient_prop(prop: &VecProp, count: usize, where_: &str) -> Result<(), String> {
    match prop {
        VecProp::Const(values) => validate_gradient_values(values, count, where_),
        VecProp::Keys(keys) => {
            for key in keys {
                validate_gradient_values(&key.s, count, where_)?;
            }
            Ok(())
        }
    }
}

fn validate_ordered_values(values: &[f64], min: f64, max: f64, where_: &str, label: &str) -> Result<(), String> {
    for &value in values {
        if !value.is_finite() || value < min || value > max {
            return Err(format!("Lottie: {where_} {label} value {value} is outside {min}..{max}"));
        }
    }
    Ok(())
}

fn validate_ordered_prop(prop: &VecProp, min: f64, max: f64, where_: &str, label: &str) -> Result<(), String> {
    match prop {
        VecProp::Const(values) => validate_ordered_values(values, min, max, where_, label),
        VecProp::Keys(keys) => {
            for key in keys {
                validate_ordered_values(&key.s, min, max, where_, label)?;
            }
            Ok(())
        }
    }
}

fn color_of(raw: &serde_json::Map<String, Value>, gradient: bool, where_: &str) -> Result<ColorDef, String> {
    if !gradient {
        return Ok(ColorDef::Solid { rgb: prop_or(raw, "c", where_, &[0.0, 0.0, 0.0])? });
    }
    let fill = raw
        .get("g")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("Lottie: {where_} gradient must be an object"))?;
    if !is_static_zero(raw.get("h"))? || !is_static_zero(raw.get("a"))? {
        return Err(format!("Lottie: {where_} uses a gradient highlight, which is not supported"));
    }
    let count_number = number_of(fill.get("p"), &format!("{where_} gradient stops"), 0.0)?;
    if !count_number.is_finite() || count_number.fract() != 0.0 || count_number < 1.0 {
        return Err(format!("Lottie: {where_} gradient needs at least one colour stop"));
    }
    if count_number > MAX_GRADIENT_STOPS as f64 {
        return Err(format!(
            "Lottie: {where_} gradient has {count_number} stops, over the {MAX_GRADIENT_STOPS} stop limit"
        ));
    }
    let count = count_number as usize;
    let stops = prop_of(
        fill.get("k").ok_or_else(|| format!("Lottie: {where_} gradient has no stops"))?,
        &format!("{where_} gradient stops"),
    )?;
    validate_gradient_prop(&stops, count, where_)?;
    Ok(ColorDef::Gradient {
        radial: number_of(raw.get("t"), &format!("{where_} gradient type"), 1.0)? == 2.0,
        count,
        stops,
        start: prop_or(raw, "s", where_, &[0.0, 0.0])?,
        end: prop_or(raw, "e", where_, &[0.0, 0.0])?,
    })
}

fn stroke_of(raw: &serde_json::Map<String, Value>, where_: &str) -> Result<StrokeDef, String> {
    let mut dashes = Vec::new();
    if let Some(list) = raw.get("d").and_then(Value::as_array) {
        for entry in list {
            let dash = rec_of(entry, &format!("{where_} dash"))?;
            let name = dash.get("n").and_then(Value::as_str).unwrap_or("");
            let ch = match name {
                "d" => 'd',
                "g" => 'g',
                "o" => 'o',
                _ => return Err(format!("Lottie: {where_} dash kind {name:?} is not supported")),
            };
            dashes.push((ch, prop_or(dash, "v", where_, &[0.0])?));
        }
    }
    let cap_index = number_of(raw.get("lc"), &format!("{where_} line cap"), 2.0)?;
    let join_index = number_of(raw.get("lj"), &format!("{where_} line join"), 2.0)?;
    let cap = match cap_index as i64 {
        1 if (cap_index - 1.0).abs() < 1e-9 => LineCap::Butt,
        2 if (cap_index - 2.0).abs() < 1e-9 => LineCap::Round,
        3 if (cap_index - 3.0).abs() < 1e-9 => LineCap::Square,
        _ => return Err(format!("Lottie: {where_} has an unknown line cap or join")),
    };
    let join = match join_index as i64 {
        1 if (join_index - 1.0).abs() < 1e-9 => LineJoin::Miter,
        2 if (join_index - 2.0).abs() < 1e-9 => LineJoin::Round,
        3 if (join_index - 3.0).abs() < 1e-9 => LineJoin::Bevel,
        _ => return Err(format!("Lottie: {where_} has an unknown line cap or join")),
    };
    Ok(StrokeDef {
        width: prop_or(raw, "w", where_, &[1.0])?,
        cap,
        join,
        miter: number_of(raw.get("ml"), where_, 4.0)?,
        dashes,
    })
}

fn shapes_of(list: Option<&Value>, where_: &str, depth: usize) -> Result<Vec<ShapeItem>, String> {
    if depth > MAX_SHAPE_DEPTH {
        return Err(format!("Lottie: shape nesting exceeds {MAX_SHAPE_DEPTH} at {where_}"));
    }
    let Some(list) = list.filter(|value| !value.is_null()) else {
        return Ok(Vec::new());
    };
    let entries =
        list.as_array().ok_or_else(|| format!("Lottie: {where_} shapes must be a list, got {}", describe(list)))?;
    let mut items = Vec::new();
    for entry in entries {
        let raw = rec_of(entry, &format!("{where_} shape"))?;
        if raw.get("hd") == Some(&Value::Bool(true)) || raw.get("ty").and_then(Value::as_str) == Some("tr") {
            continue;
        }
        let ty = raw.get("ty").and_then(Value::as_str).unwrap_or("");
        match ty {
            "gr" => {
                let contents: Vec<Value> = raw.get("it").and_then(Value::as_array).cloned().unwrap_or_default();
                let transform = contents.iter().rev().find(|item| item.get("ty").and_then(Value::as_str) == Some("tr"));
                let items_list: Vec<Value> = contents
                    .iter()
                    .filter(|item| item.get("ty").and_then(Value::as_str) != Some("tr"))
                    .cloned()
                    .collect();
                let inner_list = Value::Array(items_list);
                let inner = shapes_of(Some(&inner_list), where_, depth + 1)?;
                items.push(ShapeItem::Group { items: inner, transform: transform_of(transform, where_)? });
            }
            "sh" => items.push(ShapeItem::Path {
                path: path_prop(
                    raw.get("ks").ok_or_else(|| format!("Lottie: {where_} path has no shapes"))?,
                    &format!("{where_} path"),
                )?,
            }),
            "rc" => items.push(ShapeItem::Rect {
                position: prop_or(raw, "p", where_, &[0.0, 0.0])?,
                size: prop_or(raw, "s", where_, &[100.0, 100.0])?,
                roundness: prop_or(raw, "r", where_, &[0.0])?,
                reversed: number_of(raw.get("d"), &format!("{where_} direction"), 1.0)? == 3.0,
            }),
            "el" => items.push(ShapeItem::Ellipse {
                position: prop_or(raw, "p", where_, &[0.0, 0.0])?,
                size: prop_or(raw, "s", where_, &[100.0, 100.0])?,
                reversed: number_of(raw.get("d"), &format!("{where_} direction"), 1.0)? == 3.0,
            }),
            "sr" => {
                if !is_static_zero(raw.get("os"))? || !is_static_zero(raw.get("is"))? {
                    return Err(format!("Lottie: {where_} star roundness is not supported"));
                }
                let points = prop_or(raw, "pt", where_, &[5.0])?;
                validate_ordered_prop(&points, 0.0, MAX_POLYSTAR_POINTS, where_, "polystar points")?;
                items.push(ShapeItem::Polystar {
                    star: number_of(raw.get("sy"), &format!("{where_} star type"), 1.0)? == 1.0,
                    position: prop_or(raw, "p", where_, &[0.0, 0.0])?,
                    outer: prop_or(raw, "or", where_, &[100.0])?,
                    inner: prop_or(raw, "ir", where_, &[50.0])?,
                    points,
                    rotation: prop_or(raw, "r", where_, &[0.0])?,
                });
            }
            "fl" | "gf" => items.push(ShapeItem::Fill {
                color: color_of(raw, ty == "gf", where_)?,
                opacity: prop_or(raw, "o", where_, &[100.0])?,
                even_odd: number_of(raw.get("r"), &format!("{where_} fill rule"), 1.0)? == 2.0,
            }),
            "st" | "gs" => items.push(ShapeItem::Stroke {
                color: color_of(raw, ty == "gs", where_)?,
                opacity: prop_or(raw, "o", where_, &[100.0])?,
                stroke: stroke_of(raw, where_)?,
            }),
            "tm" => items.push(ShapeItem::Trim {
                start: prop_or(raw, "s", where_, &[0.0])?,
                end: prop_or(raw, "e", where_, &[100.0])?,
                offset: prop_or(raw, "o", where_, &[0.0])?,
                joined: number_of(raw.get("m"), &format!("{where_} trim mode"), 1.0)? == 2.0,
            }),
            "rd" => items.push(ShapeItem::Round { radius: prop_or(raw, "r", where_, &[0.0])? }),
            "mm" => {
                let mode = number_of(raw.get("mm"), &format!("{where_} merge mode"), 1.0)?;
                let mode = match mode as i64 {
                    1 => MergeMode::Merge,
                    2 => MergeMode::Add,
                    3 => MergeMode::Subtract,
                    4 => MergeMode::Intersect,
                    5 => MergeMode::Exclude,
                    _ => {
                        return Err(format!(
                            "Lottie: {where_} merge mode {} is not supported",
                            describe(&Value::from(mode))
                        ));
                    }
                };
                items.push(ShapeItem::Merge { mode });
            }
            "rp" => {
                let empty = serde_json::Map::new();
                let transform = raw.get("tr").and_then(Value::as_object).unwrap_or(&empty);
                items.push(ShapeItem::Repeat(RepeatDef {
                    copies: prop_or(raw, "c", where_, &[3.0])?,
                    offset: prop_or(raw, "o", where_, &[0.0])?,
                    above: number_of(raw.get("m"), &format!("{where_} repeater order"), 1.0)? != 2.0,
                    anchor: prop_or(transform, "a", where_, &[0.0, 0.0])?,
                    position: prop_or(transform, "p", where_, &[0.0, 0.0])?,
                    scale: prop_or(transform, "s", where_, &[100.0, 100.0])?,
                    rotation: prop_or(transform, "r", where_, &[0.0])?,
                    start: prop_or(transform, "so", where_, &[100.0])?,
                    end: prop_or(transform, "eo", where_, &[100.0])?,
                }));
            }
            other => return Err(format!("Lottie: {where_} shape {other:?} is not supported")),
        }
    }
    Ok(items)
}

fn masks_of(raw: Option<&Value>, where_: &str) -> Result<Vec<MaskDef>, String> {
    let Some(raw) = raw.filter(|value| !value.is_null()) else {
        return Ok(Vec::new());
    };
    let list = raw.as_array().ok_or_else(|| format!("Lottie: {where_} masks must be a list"))?;
    let mut masks = Vec::new();
    for entry in list {
        let mask = rec_of(entry, &format!("{where_} mask"))?;
        let mode = mask.get("mode").and_then(Value::as_str).unwrap_or("a");
        if mode == "n" {
            continue;
        }
        let kind = match mode {
            "a" => MaskMode::Add,
            "s" => MaskMode::Subtract,
            "i" => MaskMode::Intersect,
            other => return Err(format!("Lottie: {where_} mask mode {other:?} is not supported")),
        };
        if !is_static_zero(mask.get("x"))? {
            return Err(format!("Lottie: {where_} mask expansion is not supported"));
        }
        masks.push(MaskDef {
            mode: kind,
            inverted: mask.get("inv") == Some(&Value::Bool(true)),
            opacity: match mask.get("o") {
                None | Some(Value::Null) => VecProp::Const(vec![100.0]),
                Some(value) => prop_of(value, &format!("{where_} mask opacity"))?,
            },
            path: path_prop(
                mask.get("pt").ok_or_else(|| format!("Lottie: {where_} mask has no path"))?,
                &format!("{where_} mask path"),
            )?,
        });
    }
    Ok(masks)
}

fn text_of(raw: Option<&Value>, where_: &str) -> Result<Vec<TextDoc>, String> {
    let text = rec_of(raw.ok_or_else(|| format!("Lottie: {where_} has no text"))?, &format!("{where_} text"))?;
    if text.get("a").and_then(Value::as_array).is_some_and(|items| !items.is_empty()) {
        return Err(format!("Lottie: {where_} text animators are not supported"));
    }
    if text.get("p").and_then(Value::as_object).is_some_and(|object| !object.is_empty()) {
        return Err(format!("Lottie: {where_} text on a path is not supported"));
    }
    let source = rec_of(
        text.get("d").ok_or_else(|| format!("Lottie: {where_} text has no document"))?,
        &format!("{where_} text document"),
    )?;
    let list: Vec<Value> = match source.get("k") {
        Some(Value::Array(items)) => items.clone(),
        Some(other) => vec![other.clone()],
        None => vec![Value::Null],
    };
    let mut docs = Vec::with_capacity(list.len());
    for entry in &list {
        let holder = rec_of(entry, &format!("{where_} text keyframe"))?;
        let doc = match holder.get("s") {
            Some(Value::Object(object)) => object,
            _ => holder,
        };
        if doc.get("sc").is_some() && number_of(doc.get("sw"), &format!("{where_} text stroke"), 0.0)? > 0.0 {
            return Err(format!("Lottie: {where_} text stroke is not supported"));
        }
        let size = number_of(doc.get("s"), &format!("{where_} text size"), 12.0)?;
        docs.push(TextDoc {
            time: if holder.get("s").is_some_and(Value::is_object) {
                number_of(holder.get("t"), &format!("{where_} text time"), 0.0)?
            } else {
                0.0
            },
            text: doc.get("t").and_then(Value::as_str).unwrap_or("").to_owned(),
            font: doc.get("f").and_then(Value::as_str).unwrap_or("sans-serif").to_owned(),
            size,
            color: match doc.get("fc") {
                None | Some(Value::Null) => vec![1.0, 1.0, 1.0],
                Some(value) => numbers_of(value, &format!("{where_} text colour"))?,
            },
            justify: number_of(doc.get("j"), &format!("{where_} text justification"), 0.0)?,
            tracking: number_of(doc.get("tr"), &format!("{where_} text tracking"), 0.0)?,
            leading: number_of(doc.get("lh"), &format!("{where_} text leading"), size * 1.2)?,
        });
    }
    docs.sort_by(|a, b| a.time.partial_cmp(&b.time).unwrap_or(std::cmp::Ordering::Equal));
    Ok(docs)
}

fn join_path(parts: &[&str]) -> String {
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

fn hex_nibble(byte: u8) -> Result<u8, String> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err("invalid percent-encoding in data URI".to_owned()),
    }
}

fn load_image(
    asset: &serde_json::Map<String, Value>,
    name: &str,
    ctx: &ParseCtx<'_>,
) -> Result<Arc<LottieImage>, String> {
    let where_ = format!("Lottie layer {name:?}");
    let path = asset.get("p").and_then(Value::as_str).ok_or_else(|| format!("{where_}: image asset has no file"))?;
    let bytes = if path.starts_with("data:") {
        decode_data_uri(path).map_err(|message| format!("{where_}: {message}"))?
    } else {
        let uri = if path.starts_with("asset:/") {
            path.to_owned()
        } else {
            let dir = ctx
                .dir
                .ok_or_else(|| format!("{where_}: image {path} is a file: pass src so it is found beside the JSON"))?;
            let sub = asset.get("u").and_then(Value::as_str).unwrap_or("");
            format!("asset:/{}", join_path(&[dir, sub, path]))
        };
        let loader = ctx.loader.ok_or_else(|| format!("{where_}: image {path} needs an asset loader"))?;
        loader(&uri).map_err(|error| format!("{where_}: image {path}: {error}"))?
    };
    let pixels =
        decode_image_pixels(&bytes, None, None).map_err(|message| format!("{where_}: image {path}: {message}"))?;
    let rgba = pixels.rgba.load().map_err(|message| format!("{where_}: image {path}: {message}"))?.clone();
    Ok(Arc::new(LottieImage { width: pixels.width, height: pixels.height, rgba, premultiplied: pixels.premultiplied }))
}

fn comp_of(id: &str, name: &str, ctx: &mut ParseCtx<'_>, depth: usize) -> Result<Arc<Comp>, String> {
    if let Some(known) = ctx.comps.get(id) {
        return Ok(known.clone());
    }
    if ctx.active.contains(id) {
        return Err(format!("Lottie layer {name:?}: precomposition {id} contains itself"));
    }
    if depth > MAX_PRECOMP_DEPTH {
        return Err(format!("Lottie layer {name:?}: precomposition nesting exceeds {MAX_PRECOMP_DEPTH}"));
    }
    let asset = ctx
        .assets
        .get(id)
        .copied()
        .ok_or_else(|| format!("Lottie layer {name:?} uses asset {id}, which the animation does not have"))?;
    let object = rec_of(asset, &format!("precomposition {id}"))?;
    ctx.active.insert(id.to_owned());
    let result: Result<Arc<Comp>, String> = (|| {
        let layers = layers_of(object.get("layers"), &format!("precomposition {id}"), f64::INFINITY, ctx, depth + 1)?;
        Ok(Arc::new(comp_from_layers(layers)))
    })();
    ctx.active.remove(id);
    let comp = result?;
    ctx.comps.insert(id.to_owned(), comp.clone());
    Ok(comp)
}

fn content_of(
    raw: &serde_json::Map<String, Value>,
    ty: f64,
    name: &str,
    ctx: &mut ParseCtx<'_>,
    depth: usize,
) -> Result<LayerContent, String> {
    let where_ = format!("layer {name:?}");
    match ty as i64 {
        0 if (ty - 0.0).abs() < 1e-9 => {
            let id = match raw.get("refId") {
                Some(Value::String(text)) => text.clone(),
                Some(Value::Number(number)) => number.to_string(),
                _ => return Err(format!("Lottie: {where_} has no refId")),
            };
            let comp = comp_of(&id, name, ctx, depth)?;
            Ok(LayerContent::Precomp {
                comp,
                width: match raw.get("w") {
                    None | Some(Value::Null) => None,
                    Some(_) => Some(number_of(raw.get("w"), &format!("{where_} width"), 0.0)?),
                },
                height: match raw.get("h") {
                    None | Some(Value::Null) => None,
                    Some(_) => Some(number_of(raw.get("h"), &format!("{where_} height"), 0.0)?),
                },
            })
        }
        1 if (ty - 1.0).abs() < 1e-9 => {
            let sc = raw.get("sc").and_then(Value::as_str).unwrap_or("");
            let rgb = parse_hex_triplet(sc).ok_or_else(|| {
                format!(
                    "Lottie: {where_} solid colour must be #rrggbb, got {}",
                    describe(raw.get("sc").unwrap_or(&Value::Null))
                )
            })?;
            Ok(LayerContent::Solid {
                rgb,
                width: number_of(raw.get("sw"), &format!("{where_} solid width"), 0.0)?,
                height: number_of(raw.get("sh"), &format!("{where_} solid height"), 0.0)?,
            })
        }
        2 if (ty - 2.0).abs() < 1e-9 => {
            let id = match raw.get("refId") {
                Some(Value::String(text)) => text.clone(),
                Some(Value::Number(number)) => number.to_string(),
                _ => return Err(format!("Lottie: {where_} has no refId")),
            };
            let asset = ctx
                .assets
                .get(&id)
                .copied()
                .ok_or_else(|| format!("Lottie: {where_} uses asset {id}, which the animation does not have"))?;
            let object = rec_of(asset, &where_)?;
            let image = load_image(object, name, ctx)?;
            Ok(LayerContent::Image {
                image,
                width: number_of(asset.get("w"), &format!("{where_} image width"), 0.0)?,
                height: number_of(asset.get("h"), &format!("{where_} image height"), 0.0)?,
            })
        }
        3 if (ty - 3.0).abs() < 1e-9 => Ok(LayerContent::None),
        6 if (ty - 6.0).abs() < 1e-9 => Ok(LayerContent::None),
        4 if (ty - 4.0).abs() < 1e-9 => Ok(LayerContent::Shapes(shapes_of(raw.get("shapes"), &where_, 0)?)),
        5 if (ty - 5.0).abs() < 1e-9 => Ok(LayerContent::Text { docs: text_of(raw.get("t"), &where_)? }),
        _ => Err(format!("Lottie: {where_} is a layer of type {ty}, which is not supported")),
    }
}

fn parse_hex_triplet(text: &str) -> Option<[f32; 3]> {
    let bytes = text.as_bytes();
    if bytes.len() != 7 || bytes[0] != b'#' {
        return None;
    }
    let channel = |hi: u8, lo: u8| -> Option<f32> {
        let digit = |byte: u8| match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        };
        Some(f32::from(digit(hi)? * 16 + digit(lo)?) / 255.0)
    };
    Some([channel(bytes[1], bytes[2])?, channel(bytes[3], bytes[4])?, channel(bytes[5], bytes[6])?])
}

fn matte_of(value: Option<&Value>, where_: &str) -> Result<Option<MatteKind>, String> {
    let tt = number_of(value, &format!("{where_} matte"), 0.0)?;
    match tt as i64 {
        0 if tt == 0.0 => Ok(None),
        1 => Ok(Some(MatteKind::Alpha)),
        2 => Ok(Some(MatteKind::AlphaInverted)),
        3 => Ok(Some(MatteKind::Luma)),
        4 => Ok(Some(MatteKind::LumaInverted)),
        _ => Err(format!("Lottie: {where_} track matte type {tt} is not supported")),
    }
}

fn layer_of(
    raw: &Value,
    position: usize,
    default_out: f64,
    ctx: &mut ParseCtx<'_>,
    depth: usize,
) -> Result<Layer, String> {
    let object = rec_of(raw, "layer")?;
    let name = object
        .get("nm")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("layer {}", position + 1));
    let where_ = format!("layer {name:?}");
    reject_unsupported(object, &name)?;
    let matte = matte_of(object.get("tt"), &where_)?;
    if matte.is_some() && position == 0 && object.get("tp").is_none() {
        return Err(format!("Lottie: {where_} has a track matte, but no layer above it to be the matte"));
    }
    let matte_parent = match object.get("tp") {
        Some(Value::Number(number)) => number.as_f64(),
        Some(Value::String(text)) => text.parse::<f64>().ok(),
        _ => None,
    };
    let stretch = number_of(object.get("sr"), &format!("{where_} stretch"), 1.0)?;
    if stretch.is_nan() || stretch <= 0.0 {
        return Err(format!("Lottie: {where_} stretch must be above 0, got {stretch}"));
    }
    let blend = blend_mode_of(object.get("bm"), &where_)?;
    let ty = number_of(object.get("ty"), &format!("{where_} type"), -1.0)?;
    let content = content_of(object, ty, &name, ctx, depth)?;
    Ok(Layer {
        name,
        index: number_of(object.get("ind"), "layer index", (position + 1) as f64)?,
        parent: match object.get("parent") {
            None | Some(Value::Null) => None,
            Some(_) => Some(number_of(object.get("parent"), "layer parent", 0.0)?),
        },
        in_point: number_of(object.get("ip"), &format!("{where_} in point"), 0.0)?,
        out_point: number_of(object.get("op"), &format!("{where_} out point"), default_out)?,
        start_time: number_of(object.get("st"), &format!("{where_} start time"), 0.0)?,
        stretch,
        time_remap: match object.get("tm") {
            None | Some(Value::Null) => None,
            Some(value) => Some(prop_of(value, &format!("{where_} time remap"))?),
        },
        transform: transform_of(object.get("ks"), &where_)?,
        masks: masks_of(object.get("masksProperties"), &where_)?,
        matte,
        matte_parent,
        matte_source: object.get("td").and_then(Value::as_f64) == Some(1.0),
        hidden: object.get("hd") == Some(&Value::Bool(true)),
        auto_orient: object.get("ao").and_then(Value::as_f64) == Some(1.0),
        blend,
        content,
    })
}

fn blend_mode_of(value: Option<&Value>, where_: &str) -> Result<BlendMode, String> {
    let number = number_of(value, &format!("{where_} blend mode"), 0.0)?;
    let mode = match number as i64 {
        0 => BlendMode::SrcOver,
        1 => BlendMode::Multiply,
        2 => BlendMode::Screen,
        3 => BlendMode::Overlay,
        4 => BlendMode::Darken,
        5 => BlendMode::Lighten,
        6 => BlendMode::ColorDodge,
        7 => BlendMode::ColorBurn,
        8 => BlendMode::HardLight,
        9 => BlendMode::SoftLight,
        10 => BlendMode::Difference,
        11 => BlendMode::Exclusion,
        12 => BlendMode::Hue,
        13 => BlendMode::Saturation,
        14 => BlendMode::Color,
        15 => BlendMode::Luminosity,
        16 => BlendMode::Plus,
        _ => return Err(format!("Lottie: {where_} blend mode {number} is not supported")),
    };
    Ok(mode)
}

fn layers_of(
    list: Option<&Value>,
    where_: &str,
    default_out: f64,
    ctx: &mut ParseCtx<'_>,
    depth: usize,
) -> Result<Vec<Layer>, String> {
    let entries = list.and_then(Value::as_array).ok_or_else(|| format!("Lottie: {where_} has no layer list"))?;
    let mut layers = Vec::with_capacity(entries.len());
    for (position, entry) in entries.iter().enumerate() {
        layers.push(layer_of(entry, position, default_out, ctx, depth)?);
    }
    Ok(layers)
}

fn modulo(value: f64, divisor: f64) -> f64 {
    value - divisor * (value / divisor).floor()
}

fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

fn locate<T>(keys: &[T], time: f64, time_of: impl Fn(&T) -> f64) -> usize {
    let mut low = 0usize;
    let mut high = keys.len().saturating_sub(1);
    while high - low > 1 {
        let middle = (low + high) >> 1;
        if time_of(&keys[middle]) <= time {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

fn bezier_axis(p1: f64, p2: f64, t: f64) -> f64 {
    let u = 1.0 - t;
    3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t
}

fn ease_at(x1: f64, y1: f64, x2: f64, y2: f64, progress: f64) -> f64 {
    if progress <= 0.0 {
        return 0.0;
    }
    if progress >= 1.0 {
        return 1.0;
    }
    let cx1 = clamp01(x1);
    let cx2 = clamp01(x2);
    let mut low = 0.0;
    let mut high = 1.0;
    for _ in 0..BISECTIONS {
        let middle = (low + high) / 2.0;
        if bezier_axis(cx1, cx2, middle) < progress {
            low = middle;
        } else {
            high = middle;
        }
    }
    bezier_axis(y1, y2, (low + high) / 2.0)
}

fn ease_axis(key: &KeyVec, j: usize) -> (f64, f64, f64, f64) {
    (
        key.ox.get(j).copied().unwrap_or(LINEAR_OUT),
        key.oy.get(j).copied().unwrap_or(LINEAR_OUT),
        key.ix.get(j).copied().unwrap_or(LINEAR_IN),
        key.iy.get(j).copied().unwrap_or(LINEAR_IN),
    )
}

fn cubic_at(p0: [f64; 2], c1: [f64; 2], c2: [f64; 2], p3: [f64; 2], t: f64) -> [f64; 2] {
    let u = 1.0 - t;
    let a = u * u * u;
    let b = 3.0 * u * u * t;
    let c = 3.0 * u * t * t;
    let d = t * t * t;
    [a * p0[0] + b * c1[0] + c * c2[0] + d * p3[0], a * p0[1] + b * c1[1] + c * c2[1] + d * p3[1]]
}

fn spatial_point(a: &KeyVec, b: &KeyVec, progress: f64) -> Vec<f64> {
    let out = a.to.unwrap_or([0.0, 0.0]);
    let inn = a.ti.unwrap_or([0.0, 0.0]);
    let p0 = [a.s.first().copied().unwrap_or(0.0), a.s.get(1).copied().unwrap_or(0.0)];
    let c1 = [p0[0] + out[0], p0[1] + out[1]];
    let p3 = [b.s.first().copied().unwrap_or(0.0), b.s.get(1).copied().unwrap_or(0.0)];
    let c2 = [p3[0] + inn[0], p3[1] + inn[1]];
    let mut lengths = [0.0f64; ARC_SAMPLES + 1];
    let mut previous = p0;
    for step in 1..=ARC_SAMPLES {
        let point = cubic_at(p0, c1, c2, p3, step as f64 / ARC_SAMPLES as f64);
        lengths[step] = lengths[step - 1] + (point[0] - previous[0]).hypot(point[1] - previous[1]);
        previous = point;
    }
    let total = lengths[ARC_SAMPLES];
    if total <= 0.0 {
        return p0.to_vec();
    }
    let (ox, oy, ix, iy) = ease_axis(a, 0);
    let target = ease_at(ox, oy, ix, iy, progress) * total;
    let mut step = 1usize;
    while step < ARC_SAMPLES && lengths[step] < target {
        step += 1;
    }
    let before = lengths[step - 1];
    let span = lengths[step] - before;
    let fraction = if span > 0.0 { (target - before) / span } else { 0.0 };
    cubic_at(p0, c1, c2, p3, (step - 1) as f64 / ARC_SAMPLES as f64 + fraction / ARC_SAMPLES as f64).to_vec()
}

fn sample_vec(prop: &VecProp, time: f64) -> Vec<f64> {
    match prop {
        VecProp::Const(value) => value.clone(),
        VecProp::Keys(keys) => {
            let Some(first) = keys.first() else {
                return Vec::new();
            };
            let Some(last) = keys.last() else {
                return Vec::new();
            };
            if keys.len() == 1 || time <= first.t {
                return first.s.clone();
            }
            if time >= last.t {
                return last.s.clone();
            }
            let index = locate(keys, time, |key| key.t);
            let a = &keys[index];
            let Some(b) = keys.get(index + 1) else {
                return a.s.clone();
            };
            if a.hold || b.t <= a.t {
                return a.s.clone();
            }
            let progress = (time - a.t) / (b.t - a.t);
            if a.to.is_some() && a.ti.is_some() && a.s.len() >= 2 && b.s.len() >= 2 {
                return spatial_point(a, b, progress);
            }
            a.s.iter()
                .enumerate()
                .map(|(j, from)| {
                    let (ox, oy, ix, iy) = ease_axis(a, j);
                    let eased = ease_at(ox, oy, ix, iy, progress);
                    let to = b.s.get(j).copied().unwrap_or(*from);
                    from + (to - from) * eased
                })
                .collect()
        }
    }
}

fn sample_scalar(prop: &VecProp, time: f64) -> f64 {
    sample_vec(prop, time).first().copied().unwrap_or(0.0)
}

fn sample_path(prop: &PathProp, time: f64) -> PathValue {
    match prop {
        PathProp::Const(value) => value.clone(),
        PathProp::Keys(keys) => {
            let Some(first) = keys.first() else {
                return PathValue { closed: false, v: Vec::new(), i: Vec::new(), o: Vec::new() };
            };
            let Some(last) = keys.last() else {
                return first.s.clone();
            };
            if keys.len() == 1 || time <= first.t {
                return first.s.clone();
            }
            if time >= last.t {
                return last.s.clone();
            }
            let index = locate(keys, time, |key| key.t);
            let a = &keys[index];
            let Some(b) = keys.get(index + 1) else {
                return first.s.clone();
            };
            if a.hold || b.t <= a.t || a.s.v.len() != b.s.v.len() {
                return first.s.clone();
            }
            let eased = ease_at(a.ox, a.oy, a.ix, a.iy, (time - a.t) / (b.t - a.t));
            let blend = |from: &[[f64; 2]], to: &[[f64; 2]]| -> Vec<[f64; 2]> {
                from.iter()
                    .enumerate()
                    .map(|(k, point)| {
                        let end = to.get(k).copied().unwrap_or(*point);
                        [point[0] + (end[0] - point[0]) * eased, point[1] + (end[1] - point[1]) * eased]
                    })
                    .collect()
            };
            PathValue {
                closed: a.s.closed,
                v: blend(&a.s.v, &b.s.v),
                i: blend(&a.s.i, &b.s.i),
                o: blend(&a.s.o, &b.s.o),
            }
        }
    }
}

type Mat = [f64; 6];
const IDENTITY: Mat = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn mat_mul(a: &Mat, b: &Mat) -> Mat {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

fn mat_translation(x: f64, y: f64) -> Mat {
    [1.0, 0.0, 0.0, 1.0, x, y]
}

fn mat_rotation(radians: f64) -> Mat {
    let cos = radians.cos();
    let sin = radians.sin();
    [cos, sin, -sin, cos, 0.0, 0.0]
}

fn mat_scaling(x: f64, y: f64) -> Mat {
    [x, 0.0, 0.0, y, 0.0, 0.0]
}

fn mat_shear_x(radians: f64) -> Mat {
    [1.0, 0.0, radians.tan(), 1.0, 0.0, 0.0]
}

fn apply_mat(m: &Mat, p: [f64; 2]) -> [f64; 2] {
    [m[0] * p[0] + m[2] * p[1] + m[4], m[1] * p[0] + m[3] * p[1] + m[5]]
}

fn to_skia_matrix(m: &Mat) -> Matrix {
    Matrix::new_all(m[0] as f32, m[2] as f32, m[4] as f32, m[1] as f32, m[3] as f32, m[5] as f32, 0.0, 0.0, 1.0)
}

fn sample_position(transform: &Transform, time: f64) -> [f64; 2] {
    if let Some((x, y)) = &transform.split_position {
        [sample_scalar(x, time), sample_scalar(y, time)]
    } else {
        let position = sample_vec(&transform.position, time);
        [position.first().copied().unwrap_or(0.0), position.get(1).copied().unwrap_or(0.0)]
    }
}

fn placement_of(transform: &Transform, time: f64, auto_angle: f64) -> (Mat, f64) {
    let anchor = sample_vec(&transform.anchor, time);
    let position = sample_position(transform, time);
    let scale = sample_vec(&transform.scale, time);
    let sx = scale.first().copied().unwrap_or(100.0) / 100.0;
    let sy = scale.get(1).copied().unwrap_or(scale.first().copied().unwrap_or(100.0)) / 100.0;
    let turn = sample_scalar(&transform.rotation, time) * std::f64::consts::PI / 180.0;
    let skew = sample_scalar(&transform.skew, time) * std::f64::consts::PI / 180.0;
    let axis = sample_scalar(&transform.skew_axis, time) * std::f64::consts::PI / 180.0;
    let opacity = clamp01(sample_scalar(&transform.opacity, time) / 100.0);
    let skewing = mat_mul(&mat_rotation(axis), &mat_mul(&mat_shear_x(-skew), &mat_rotation(-axis)));
    let ax = anchor.first().copied().unwrap_or(0.0);
    let ay = anchor.get(1).copied().unwrap_or(0.0);
    let matrix = mat_mul(
        &mat_translation(position[0], position[1]),
        &mat_mul(
            &mat_rotation(turn + auto_angle),
            &mat_mul(&skewing, &mat_mul(&mat_scaling(sx, sy), &mat_translation(-ax, -ay))),
        ),
    );
    (matrix, opacity)
}

fn auto_orient_angle(layer: &Layer, time: f64) -> f64 {
    if !layer.auto_orient {
        return 0.0;
    }
    let eps = 1e-2;
    let before = sample_position(&layer.transform, time - eps);
    let after = sample_position(&layer.transform, time + eps);
    let dx = after[0] - before[0];
    let dy = after[1] - before[1];
    if dx.abs() + dy.abs() <= 1e-12 { 0.0 } else { dy.atan2(dx) }
}

type Cubic = [f64; 6];

#[derive(Clone)]
struct Sub {
    x: f64,
    y: f64,
    curves: Vec<Cubic>,
    closed: bool,
}

type Geom = Vec<Sub>;

fn cubic_of(c1: [f64; 2], c2: [f64; 2], end: [f64; 2]) -> Cubic {
    [c1[0], c1[1], c2[0], c2[1], end[0], end[1]]
}

fn pen_line(curves: &mut Vec<Cubic>, at: &mut [f64; 2], to: [f64; 2]) {
    curves.push(cubic_of(*at, to, to));
    *at = to;
}

fn pen_bend(curves: &mut Vec<Cubic>, at: &mut [f64; 2], c1: [f64; 2], c2: [f64; 2], to: [f64; 2]) {
    curves.push(cubic_of(c1, c2, to));
    *at = to;
}

fn reverse_sub(sub: &Sub) -> Sub {
    let mut starts = Vec::with_capacity(sub.curves.len());
    let mut at = [sub.x, sub.y];
    for curve in &sub.curves {
        starts.push(at);
        at = [curve[4], curve[5]];
    }
    let mut curves = Vec::with_capacity(sub.curves.len());
    for index in (0..sub.curves.len()).rev() {
        let curve = &sub.curves[index];
        let from = starts[index];
        curves.push(cubic_of([curve[2], curve[3]], [curve[0], curve[1]], from));
    }
    Sub { x: at[0], y: at[1], curves, closed: sub.closed }
}

fn directed(geom: Geom, reversed: bool) -> Geom {
    if reversed { geom.iter().map(reverse_sub).collect() } else { geom }
}

fn rect_geom(x: f64, y: f64, width: f64, height: f64, radius: f64, reversed: bool) -> Geom {
    let r = radius.max(0.0).min(width / 2.0).min(height / 2.0);
    let (x0, y0, x1, y1) = (x, y, x + width, y + height);
    let k = KAPPA * r;
    let mut curves = Vec::new();
    let mut at = [x1, y0 + r];
    pen_line(&mut curves, &mut at, [x1, y1 - r]);
    if r > 0.0 {
        pen_bend(&mut curves, &mut at, [x1, y1 - r + k], [x1 - r + k, y1], [x1 - r, y1]);
    }
    pen_line(&mut curves, &mut at, [x0 + r, y1]);
    if r > 0.0 {
        pen_bend(&mut curves, &mut at, [x0 + r - k, y1], [x0, y1 - r + k], [x0, y1 - r]);
    }
    pen_line(&mut curves, &mut at, [x0, y0 + r]);
    if r > 0.0 {
        pen_bend(&mut curves, &mut at, [x0, y0 + r - k], [x0 + r - k, y0], [x0 + r, y0]);
    }
    pen_line(&mut curves, &mut at, [x1 - r, y0]);
    if r > 0.0 {
        pen_bend(&mut curves, &mut at, [x1 - r + k, y0], [x1, y0 + r - k], [x1, y0 + r]);
    }
    directed(vec![Sub { x: x1, y: y0 + r, curves, closed: true }], reversed)
}

fn ellipse_geom(cx: f64, cy: f64, rx: f64, ry: f64, reversed: bool) -> Geom {
    let kx = KAPPA * rx;
    let ky = KAPPA * ry;
    let mut curves = Vec::new();
    let mut at = [cx, cy - ry];
    pen_bend(&mut curves, &mut at, [cx + kx, cy - ry], [cx + rx, cy - ky], [cx + rx, cy]);
    pen_bend(&mut curves, &mut at, [cx + rx, cy + ky], [cx + kx, cy + ry], [cx, cy + ry]);
    pen_bend(&mut curves, &mut at, [cx - kx, cy + ry], [cx - rx, cy + ky], [cx - rx, cy]);
    pen_bend(&mut curves, &mut at, [cx - rx, cy - ky], [cx - kx, cy - ry], [cx, cy - ry]);
    directed(vec![Sub { x: cx, y: cy - ry, curves, closed: true }], reversed)
}

fn star_geom(star: bool, cx: f64, cy: f64, outer: f64, inner: f64, points: f64, turn: f64) -> Geom {
    let count = points.floor().max(3.0) as usize;
    let vertices = if star { count * 2 } else { count };
    let first = (turn - 90.0) * std::f64::consts::PI / 180.0;
    let corners: Vec<[f64; 2]> = (0..vertices)
        .map(|index| {
            let radius = if star && index % 2 == 1 { inner } else { outer };
            let angle = first + (index as f64 * 2.0 * std::f64::consts::PI) / vertices as f64;
            [cx + radius * angle.cos(), cy + radius * angle.sin()]
        })
        .collect();
    let start = corners.first().copied().unwrap_or([cx, cy]);
    let mut curves = Vec::new();
    let mut at = start;
    for corner in corners.iter().skip(1) {
        pen_line(&mut curves, &mut at, *corner);
    }
    pen_line(&mut curves, &mut at, start);
    vec![Sub { x: start[0], y: start[1], curves, closed: true }]
}

fn path_geom(value: &PathValue) -> Geom {
    let count = value.v.len();
    let Some(start) = value.v.first().copied() else {
        return Vec::new();
    };
    let mut curves = Vec::new();
    let mut at = start;
    let segments = if value.closed { count } else { count.saturating_sub(1) };
    for k in 0..segments {
        let next = (k + 1) % count;
        let from = value.v[k];
        let to = value.v[next];
        let out = value.o.get(k).copied().unwrap_or([0.0, 0.0]);
        let into = value.i.get(next).copied().unwrap_or([0.0, 0.0]);
        let c1 = [from[0] + out[0], from[1] + out[1]];
        let c2 = [to[0] + into[0], to[1] + into[1]];
        pen_bend(&mut curves, &mut at, c1, c2, to);
    }
    vec![Sub { x: start[0], y: start[1], curves, closed: value.closed }]
}

fn transform_sub(sub: &Sub, m: &Mat) -> Sub {
    Sub {
        x: apply_mat(m, [sub.x, sub.y])[0],
        y: apply_mat(m, [sub.x, sub.y])[1],
        closed: sub.closed,
        curves: sub
            .curves
            .iter()
            .map(|curve| {
                let c1 = apply_mat(m, [curve[0], curve[1]]);
                let c2 = apply_mat(m, [curve[2], curve[3]]);
                let end = apply_mat(m, [curve[4], curve[5]]);
                cubic_of(c1, c2, end)
            })
            .collect(),
    }
}

fn transform_geom(geom: &Geom, m: &Mat) -> Geom {
    geom.iter().map(|sub| transform_sub(sub, m)).collect()
}

fn curve_table(start: [f64; 2], c: &Cubic) -> [f64; CURVE_SAMPLES + 1] {
    let mut table = [0.0f64; CURVE_SAMPLES + 1];
    let c1 = [c[0], c[1]];
    let c2 = [c[2], c[3]];
    let end = [c[4], c[5]];
    let mut previous = start;
    let mut total = 0.0;
    for (step, slot) in table.iter_mut().enumerate().skip(1) {
        let point = cubic_at(start, c1, c2, end, step as f64 / CURVE_SAMPLES as f64);
        total += (point[0] - previous[0]).hypot(point[1] - previous[1]);
        *slot = total;
        previous = point;
    }
    table
}

fn sub_length(sub: &Sub) -> f64 {
    let mut at = [sub.x, sub.y];
    let mut total = 0.0;
    for curve in &sub.curves {
        total += curve_table(at, curve)[CURVE_SAMPLES];
        at = [curve[4], curve[5]];
    }
    total
}

fn param_at(table: &[f64; CURVE_SAMPLES + 1], length: f64) -> f64 {
    let mut step = 0usize;
    while step < CURVE_SAMPLES - 1 && table[step + 1] < length {
        step += 1;
    }
    let before = table[step];
    let after = table[step + 1];
    let fraction = if after > before { (length - before) / (after - before) } else { 0.0 };
    (step as f64 + fraction) / CURVE_SAMPLES as f64
}

fn split_at(points: &[[f64; 2]; 4], t: f64) -> ([[f64; 2]; 4], [[f64; 2]; 4]) {
    let lerp = |a: [f64; 2], b: [f64; 2]| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    let q0 = lerp(points[0], points[1]);
    let q1 = lerp(points[1], points[2]);
    let q2 = lerp(points[2], points[3]);
    let r0 = lerp(q0, q1);
    let r1 = lerp(q1, q2);
    let s = lerp(r0, r1);
    ([points[0], q0, r0, s], [s, r1, q2, points[3]])
}

fn slice_cubic(start: [f64; 2], curve: &Cubic, from: f64, to: f64) -> ([f64; 2], Cubic) {
    if !from.is_finite() || !to.is_finite() {
        return (start, cubic_of(start, start, start));
    }
    let from = from.clamp(0.0, 1.0);
    let to = to.clamp(from, 1.0);
    if to <= from {
        return (start, cubic_of(start, start, start));
    }
    let points = [start, [curve[0], curve[1]], [curve[2], curve[3]], [curve[4], curve[5]]];
    let (_, right) = split_at(&points, from);
    let span = 1.0 - from;
    let local = if span > 1e-12 { ((to - from) / span).clamp(0.0, 1.0) } else { 1.0 };
    let (left, _) = split_at(&right, local);
    (left[0], cubic_of(left[1], left[2], left[3]))
}

fn extract_sub(sub: &Sub, from: f64, to: f64) -> Option<Sub> {
    let mut offset = 0.0;
    let mut at = [sub.x, sub.y];
    let mut start: Option<[f64; 2]> = None;
    let mut curves = Vec::new();
    for curve in &sub.curves {
        let table = curve_table(at, curve);
        let length = table[CURVE_SAMPLES];
        let first = offset;
        let last = offset + length;
        if length > 0.0 && last > from && first < to {
            let a = param_at(&table, length.min((from - first).max(0.0)));
            let b = param_at(&table, length.min((to - first).max(0.0)));
            if b > a {
                let (piece_start, piece_curve) = slice_cubic(at, curve, a, b);
                start.get_or_insert(piece_start);
                curves.push(piece_curve);
            }
        }
        offset = last;
        at = [curve[4], curve[5]];
    }
    start.map(|point| Sub { x: point[0], y: point[1], curves, closed: false })
}

fn windows_of(low: f64, high: f64, shift: f64, total: f64) -> Vec<(f64, f64)> {
    if !low.is_finite() || !high.is_finite() || !shift.is_finite() || !total.is_finite() || total <= 0.0 {
        return Vec::new();
    }
    let span = (high - low) * total;
    if span <= 0.0 {
        return Vec::new();
    }
    let begin = modulo(low + shift, 1.0) * total;
    let end = begin + span;
    if end <= total { vec![(begin, end)] } else { vec![(begin, total), (0.0, end - total)] }
}

fn piece_of(sub: &Sub, from: f64, to: f64, length: f64) -> Vec<Sub> {
    if from <= 0.0 && to >= length {
        return vec![sub.clone()];
    }
    extract_sub(sub, from, to).into_iter().collect()
}

fn trim_geoms(geoms: &[Geom], start_pct: f64, end_pct: f64, offset_deg: f64, joined: bool) -> Vec<Geom> {
    let clean = |value: f64| if value.is_nan() { 0.0 } else { value.clamp(0.0, 100.0) };
    let start_pct = clean(start_pct);
    let end_pct = clean(end_pct);
    let low = start_pct.min(end_pct) / 100.0;
    let high = start_pct.max(end_pct) / 100.0;
    let shift = if offset_deg.is_finite() { offset_deg / 360.0 } else { 0.0 };
    let mut spans = Vec::new();
    for (owner, geom) in geoms.iter().enumerate() {
        for sub in geom {
            spans.push((owner, sub.clone(), sub_length(sub)));
        }
    }
    let mut out: Vec<Geom> = geoms.iter().map(|_| Vec::new()).collect();
    if joined {
        let total: f64 = spans.iter().map(|span| span.2).sum();
        let windows = windows_of(low, high, shift, total);
        let mut base = 0.0;
        for (owner, sub, length) in &spans {
            for (from, to) in &windows {
                let lo = from.max(base);
                let hi = to.min(base + length);
                if hi > lo {
                    out[*owner].extend(piece_of(sub, lo - base, hi - base, *length));
                }
            }
            base += length;
        }
    } else {
        for (owner, sub, length) in &spans {
            for (from, to) in windows_of(low, high, shift, *length) {
                out[*owner].extend(piece_of(sub, from, to, *length));
            }
        }
    }
    out
}

fn is_straight(at: [f64; 2], curve: &Cubic) -> bool {
    let dx = curve[4] - at[0];
    let dy = curve[5] - at[1];
    let length = dx.hypot(dy);
    let cross = |x: f64, y: f64| (x - at[0]) * dy - (y - at[1]) * dx;
    let tolerance = 1e-6 * (length + 1.0);
    cross(curve[0], curve[1]).abs() <= tolerance && cross(curve[2], curve[3]).abs() <= tolerance
}

fn round_sub(sub: &Sub, radius: f64) -> Sub {
    let mut points = vec![[sub.x, sub.y]];
    let mut at = [sub.x, sub.y];
    for curve in &sub.curves {
        if !is_straight(at, curve) {
            return sub.clone();
        }
        at = [curve[4], curve[5]];
        points.push(at);
    }
    let first = points[0];
    let last = *points.last().unwrap_or(&at);
    if sub.closed && points.len() > 1 && (first[0] - last[0]).hypot(first[1] - last[1]) < 1e-9 {
        points.pop();
    }
    let count = points.len();
    if count < 3 {
        return sub.clone();
    }
    struct Corner {
        entry: [f64; 2],
        exit: [f64; 2],
        vertex: [f64; 2],
        rounded: bool,
    }
    let corners: Vec<Corner> = points
        .iter()
        .enumerate()
        .map(|(index, vertex)| {
            let edge = sub.closed || (index > 0 && index < count - 1);
            if !edge {
                return Corner { entry: *vertex, exit: *vertex, vertex: *vertex, rounded: false };
            }
            let before = points[(index + count - 1) % count];
            let after = points[(index + 1) % count];
            let back = (before[0] - vertex[0]).hypot(before[1] - vertex[1]);
            let forward = (after[0] - vertex[0]).hypot(after[1] - vertex[1]);
            let cut = radius.min(back / 2.0).min(forward / 2.0);
            if cut.is_nan() || cut <= 0.0 {
                return Corner { entry: *vertex, exit: *vertex, vertex: *vertex, rounded: false };
            }
            let entry =
                [vertex[0] + (before[0] - vertex[0]) * cut / back, vertex[1] + (before[1] - vertex[1]) * cut / back];
            let exit = [
                vertex[0] + (after[0] - vertex[0]) * cut / forward,
                vertex[1] + (after[1] - vertex[1]) * cut / forward,
            ];
            Corner { entry, exit, vertex: *vertex, rounded: true }
        })
        .collect();
    let start = corners[0].exit;
    let mut curves = Vec::new();
    let mut at = start;
    let order: Vec<usize> =
        if sub.closed { (1..count).chain(std::iter::once(0)).collect() } else { (1..count).collect() };
    for index in order {
        let corner = &corners[index];
        pen_line(&mut curves, &mut at, corner.entry);
        if corner.rounded {
            let toward = |from: [f64; 2]| {
                [from[0] + (corner.vertex[0] - from[0]) * KAPPA, from[1] + (corner.vertex[1] - from[1]) * KAPPA]
            };
            pen_bend(&mut curves, &mut at, toward(corner.entry), toward(corner.exit), corner.exit);
        }
    }
    Sub { x: start[0], y: start[1], curves, closed: sub.closed }
}

fn geom_to_path(geoms: &[Geom], even_odd: bool) -> Path {
    let fill_type = if even_odd { PathFillType::EvenOdd } else { PathFillType::Winding };
    let mut builder = PathBuilder::new_with_fill_type(fill_type);
    for geom in geoms {
        for sub in geom {
            builder.move_to(Point::new(sub.x as f32, sub.y as f32));
            for curve in &sub.curves {
                builder.cubic_to(
                    Point::new(curve[0] as f32, curve[1] as f32),
                    Point::new(curve[2] as f32, curve[3] as f32),
                    Point::new(curve[4] as f32, curve[5] as f32),
                );
            }
            if sub.closed {
                builder.close();
            }
        }
    }
    builder.detach()
}

fn geom_to_path_single(geom: &Geom) -> Path {
    geom_to_path(std::slice::from_ref(geom), false)
}

fn path_to_geom(path: &Path) -> Geom {
    let mut geoms: Geom = Vec::new();
    let mut current: Option<Sub> = None;
    for record in path.iter() {
        let points = record.points();
        match record.verb() {
            PathVerb::Move => {
                if let Some(sub) = current.take() {
                    geoms.push(sub);
                }
                if let Some(point) = points.first() {
                    current = Some(Sub { x: point.x as f64, y: point.y as f64, curves: Vec::new(), closed: false });
                }
            }
            PathVerb::Line => {
                if let Some(sub) = current.as_mut()
                    && let Some(point) = points.last()
                {
                    let to = [point.x as f64, point.y as f64];
                    let at = if let Some(last) = sub.curves.last() { [last[4], last[5]] } else { [sub.x, sub.y] };
                    sub.curves.push(cubic_of(at, to, to));
                }
            }
            PathVerb::Quad | PathVerb::Conic => {
                if let Some(sub) = current.as_mut() {
                    let start = if let Some(last) = sub.curves.last() { [last[4], last[5]] } else { [sub.x, sub.y] };
                    let control = points.get(1).map(|p| [p.x as f64, p.y as f64]).unwrap_or(start);
                    let end = points.get(2).map(|p| [p.x as f64, p.y as f64]).unwrap_or(start);
                    if record.verb() == PathVerb::Conic && points.len() >= 3 {
                        let weight = record.conic_weight() as f64;
                        let mut storage = [Point::default(); 9];
                        if let Some(quads) = Path::convert_conic_to_quads(
                            Point::new(start[0] as f32, start[1] as f32),
                            Point::new(control[0] as f32, control[1] as f32),
                            Point::new(end[0] as f32, end[1] as f32),
                            weight as f32,
                            &mut storage,
                            2,
                        ) {
                            let mut prev = start;
                            for index in 0..quads {
                                let control_q = [storage[index * 2 + 1].x as f64, storage[index * 2 + 1].y as f64];
                                let end_q = [storage[index * 2 + 2].x as f64, storage[index * 2 + 2].y as f64];
                                let c1 = [
                                    prev[0] + 2.0 / 3.0 * (control_q[0] - prev[0]),
                                    prev[1] + 2.0 / 3.0 * (control_q[1] - prev[1]),
                                ];
                                let c2 = [
                                    end_q[0] + 2.0 / 3.0 * (control_q[0] - end_q[0]),
                                    end_q[1] + 2.0 / 3.0 * (control_q[1] - end_q[1]),
                                ];
                                sub.curves.push(cubic_of(c1, c2, end_q));
                                prev = end_q;
                            }
                        }
                    } else {
                        let c1 = [
                            start[0] + 2.0 / 3.0 * (control[0] - start[0]),
                            start[1] + 2.0 / 3.0 * (control[1] - start[1]),
                        ];
                        let c2 =
                            [end[0] + 2.0 / 3.0 * (control[0] - end[0]), end[1] + 2.0 / 3.0 * (control[1] - end[1])];
                        sub.curves.push(cubic_of(c1, c2, end));
                    }
                }
            }
            PathVerb::Cubic => {
                if let Some(sub) = current.as_mut()
                    && points.len() >= 5
                {
                    let c1 = [points[1].x as f64, points[1].y as f64];
                    let c2 = [points[2].x as f64, points[2].y as f64];
                    let end = [points[3].x as f64, points[3].y as f64];
                    sub.curves.push(cubic_of(c1, c2, end));
                }
            }
            PathVerb::Close => {
                if let Some(mut sub) = current.take() {
                    sub.closed = true;
                    geoms.push(sub);
                }
            }
        }
    }
    if let Some(sub) = current {
        geoms.push(sub);
    }
    geoms
}

fn merge_geoms(geoms: &[Geom], mode: MergeMode) -> Geom {
    if geoms.is_empty() {
        return Vec::new();
    }
    if geoms.len() == 1 && mode == MergeMode::Merge {
        return geoms[0].clone();
    }
    let operation = match mode {
        MergeMode::Merge | MergeMode::Add => PathOp::Union,
        MergeMode::Subtract => PathOp::Difference,
        MergeMode::Intersect => PathOp::Intersect,
        MergeMode::Exclude => PathOp::XOR,
    };
    let mut accumulator = geom_to_path_single(&geoms[0]);
    for geom in geoms.iter().skip(1) {
        let next = geom_to_path_single(geom);
        if let Some(result) = accumulator.op(&next, operation) {
            accumulator = result;
        }
    }
    let winding = accumulator.as_winding().unwrap_or(accumulator);
    path_to_geom(&winding)
}

fn copies_of(item: &RepeatDef, time: f64) -> Result<Vec<(Mat, f64)>, String> {
    let count = sample_scalar(&item.copies, time).floor();
    if count.is_nan() || count < 0.0 || count > MAX_COPIES {
        return Err(format!("Lottie: a repeater of {count} copies is outside 0 to {MAX_COPIES}"));
    }
    let count = count as usize;
    let offset = sample_scalar(&item.offset, time);
    let anchor = sample_vec(&item.anchor, time);
    let position = sample_vec(&item.position, time);
    let scale = sample_vec(&item.scale, time);
    let turn = sample_scalar(&item.rotation, time);
    let from = sample_scalar(&item.start, time);
    let to = sample_scalar(&item.end, time);
    let ax = anchor.first().copied().unwrap_or(0.0);
    let ay = anchor.get(1).copied().unwrap_or(0.0);
    let mut out = Vec::with_capacity(count);
    let base_sx = scale.first().copied().unwrap_or(100.0) / 100.0;
    let base_sy = scale.get(1).copied().unwrap_or(scale.first().copied().unwrap_or(100.0)) / 100.0;
    for k in 0..count {
        let index = k as f64 + offset;
        let fraction = if count > 1 { k as f64 / (count - 1) as f64 } else { 0.0 };
        let opacity = clamp01((from + (to - from) * fraction) / 100.0);
        let sx = repeat_power(base_sx, index);
        let sy = repeat_power(base_sy, index);
        let matrix = mat_mul(
            &mat_translation(
                ax + position.first().copied().unwrap_or(0.0) * index,
                ay + position.get(1).copied().unwrap_or(0.0) * index,
            ),
            &mat_mul(
                &mat_rotation(turn * index * std::f64::consts::PI / 180.0),
                &mat_mul(&mat_scaling(sx, sy), &mat_translation(-ax, -ay)),
            ),
        );
        if mat_is_finite(&matrix) && opacity.is_finite() {
            out.push((matrix, opacity));
        }
    }
    Ok(out)
}

fn mat_is_finite(matrix: &Mat) -> bool {
    matrix.iter().all(|value| value.is_finite())
}

fn repeat_power(base: f64, exponent: f64) -> f64 {
    if !base.is_finite() || !exponent.is_finite() {
        return f64::NAN;
    }
    if base < 0.0 {
        if exponent.fract() == 0.0 && exponent.abs() <= f64::from(i32::MAX) {
            base.powi(exponent as i32)
        } else {
            f64::NAN
        }
    } else {
        base.powf(exponent)
    }
}

fn consume_repeat_budget(budget: &Cell<usize>, amount: usize) -> Result<(), String> {
    let used = budget.get();
    let next = used
        .checked_add(amount)
        .ok_or_else(|| format!("Lottie: repeater copies exceed the {MAX_REPEAT_BUDGET} shape budget"))?;
    if next > MAX_REPEAT_BUDGET {
        return Err(format!("Lottie: repeater copies exceed the {MAX_REPEAT_BUDGET} shape budget"));
    }
    budget.set(next);
    Ok(())
}

fn geometry_of(items: &[ShapeItem], time: f64, limit: usize, budget: &Cell<usize>) -> Result<Vec<Geom>, String> {
    let mut geoms: Vec<Geom> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let reached = index < limit;
        match item {
            ShapeItem::Group { items: inner, transform } => {
                if !reached {
                    continue;
                }
                let (matrix, _) = placement_of(transform, time, 0.0);
                if !mat_is_finite(&matrix) {
                    continue;
                }
                let inner_geoms = geometry_of(inner, time, usize::MAX, budget)?;
                geoms.extend(inner_geoms.iter().map(|geom| transform_geom(geom, &matrix)));
            }
            ShapeItem::Path { path } => {
                if reached {
                    geoms.push(path_geom(&sample_path(path, time)));
                }
            }
            ShapeItem::Rect { position, size, roundness, reversed } => {
                if reached {
                    let center = sample_vec(position, time);
                    let size = sample_vec(size, time);
                    let width = size.first().copied().unwrap_or(0.0);
                    let height = size.get(1).copied().unwrap_or(0.0);
                    geoms.push(rect_geom(
                        center.first().copied().unwrap_or(0.0) - width / 2.0,
                        center.get(1).copied().unwrap_or(0.0) - height / 2.0,
                        width,
                        height,
                        sample_scalar(roundness, time),
                        *reversed,
                    ));
                }
            }
            ShapeItem::Ellipse { position, size, reversed } => {
                if reached {
                    let center = sample_vec(position, time);
                    let size = sample_vec(size, time);
                    geoms.push(ellipse_geom(
                        center.first().copied().unwrap_or(0.0),
                        center.get(1).copied().unwrap_or(0.0),
                        size.first().copied().unwrap_or(0.0) / 2.0,
                        size.get(1).copied().unwrap_or(0.0) / 2.0,
                        *reversed,
                    ));
                }
            }
            ShapeItem::Polystar { star, position, outer, inner, points, rotation } => {
                if reached {
                    let point_count = sample_scalar(points, time);
                    if !point_count.is_finite() || point_count < 0.0 || point_count > MAX_POLYSTAR_POINTS {
                        return Err(format!(
                            "Lottie: polystar points {point_count} is outside 0..{MAX_POLYSTAR_POINTS}"
                        ));
                    }
                    let center = sample_vec(position, time);
                    geoms.push(star_geom(
                        *star,
                        center.first().copied().unwrap_or(0.0),
                        center.get(1).copied().unwrap_or(0.0),
                        sample_scalar(outer, time),
                        sample_scalar(inner, time),
                        point_count,
                        sample_scalar(rotation, time),
                    ));
                }
            }
            ShapeItem::Trim { start, end, offset, joined } => {
                geoms = trim_geoms(
                    &geoms,
                    sample_scalar(start, time),
                    sample_scalar(end, time),
                    sample_scalar(offset, time),
                    *joined,
                );
            }
            ShapeItem::Round { radius } => {
                let radius = sample_scalar(radius, time);
                if radius > 0.0 {
                    geoms = geoms.iter().map(|geom| geom.iter().map(|sub| round_sub(sub, radius)).collect()).collect();
                }
            }
            ShapeItem::Merge { mode } => {
                geoms = if geoms.is_empty() { Vec::new() } else { vec![merge_geoms(&geoms, *mode)] };
            }
            ShapeItem::Repeat(item) => {
                if !reached {
                    continue;
                }
                let above = std::mem::take(&mut geoms);
                let copies = copies_of(item, time)?;
                let count = above
                    .len()
                    .checked_mul(copies.len())
                    .ok_or_else(|| format!("Lottie: repeater copies exceed the {MAX_REPEAT_BUDGET} shape budget"))?;
                consume_repeat_budget(budget, count)?;
                let mut next = Vec::with_capacity(count);
                for (matrix, _) in &copies {
                    for geom in &above {
                        next.push(transform_geom(geom, matrix));
                    }
                }
                geoms = next;
            }
            ShapeItem::Fill { .. } | ShapeItem::Stroke { .. } => {}
        }
    }
    Ok(geoms)
}

#[derive(Clone)]
enum FillStyle {
    Solid([f32; 4]),
    Gradient { radial: bool, from: [f64; 2], to: [f64; 2], stops: Vec<(f32, [f32; 4])> },
}

#[derive(Clone)]
struct StrokeStyle {
    width: f64,
    cap: LineCap,
    join: LineJoin,
    miter: f64,
    dash: Vec<f64>,
    offset: f64,
}

struct PaintRec {
    fill: bool,
    geoms: Vec<Geom>,
    matrix: Mat,
    alpha: f64,
    style: FillStyle,
    even_odd: bool,
    stroke: Option<StrokeStyle>,
}

fn channel_byte(value: f64) -> u8 {
    (clamp01(value) * 255.0).round() as u8
}

fn color_override(rgb: &[f64], colors: &BTreeMap<String, [f32; 4]>) -> [f32; 4] {
    let r = channel_byte(rgb.first().copied().unwrap_or(0.0));
    let g = channel_byte(rgb.get(1).copied().unwrap_or(0.0));
    let b = channel_byte(rgb.get(2).copied().unwrap_or(0.0));
    let key = format!("#{r:02x}{g:02x}{b:02x}");
    if let Some(color) = colors.get(&key) {
        return *color;
    }
    [f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0, 1.0]
}

fn alpha_at(stops: &[[f64; 2]], offset: f64) -> f64 {
    let Some(first) = stops.first() else {
        return 1.0;
    };
    let Some(last) = stops.last() else {
        return 1.0;
    };
    if offset <= first[0] {
        return clamp01(first[1]);
    }
    if offset >= last[0] {
        return clamp01(last[1]);
    }
    for index in 1..stops.len() {
        let before = stops[index - 1];
        let after = stops[index];
        if offset <= after[0] {
            let span = after[0] - before[0];
            let value =
                if span > 0.0 { before[1] + (after[1] - before[1]) * (offset - before[0]) / span } else { after[1] };
            return clamp01(value);
        }
    }
    clamp01(last[1])
}

fn gradient_stops(values: &[f64], count: usize) -> Result<Vec<(f32, [f32; 4])>, String> {
    if count == 0 || count > MAX_GRADIENT_STOPS {
        return Err(format!("Lottie: gradient stop count {count} is outside 1..={MAX_GRADIENT_STOPS}"));
    }
    let color_values = count.checked_mul(4).ok_or("Lottie: gradient stop count overflows")?;
    if count > values.len() / 4 || color_values > values.len() {
        return Err(format!("Lottie: gradient has {count} stops but only {} values", values.len()));
    }
    if values.iter().any(|value| !value.is_finite()) {
        return Err("Lottie: gradient values must be finite".to_owned());
    }
    let mut alphas = Vec::new();
    let mut index = color_values;
    while index + 1 < values.len() {
        alphas.push([values[index], values[index + 1]]);
        index += 2;
    }
    let mut stops = Vec::with_capacity(count);
    for stop in 0..count {
        let base = stop * 4;
        let offset = clamp01(values[base]);
        let r = clamp01(values[base + 1]);
        let g = clamp01(values[base + 2]);
        let b = clamp01(values[base + 3]);
        let alpha = clamp01(alpha_at(&alphas, offset));
        stops.push((offset as f32, [r as f32, g as f32, b as f32, alpha as f32]));
    }
    Ok(stops)
}

fn fill_style_of(color: &ColorDef, time: f64, colors: &BTreeMap<String, [f32; 4]>) -> Result<FillStyle, String> {
    match color {
        ColorDef::Solid { rgb } => {
            let value = sample_vec(rgb, time);
            if value.iter().any(|channel| !channel.is_finite()) {
                return Err("Lottie: solid fill colour must be finite".to_owned());
            }
            Ok(FillStyle::Solid(color_override(&value, colors)))
        }
        ColorDef::Gradient { radial, count, stops, start, end } => {
            let values = sample_vec(stops, time);
            let start = sample_vec(start, time);
            let end = sample_vec(end, time);
            if start.iter().chain(end.iter()).any(|value| !value.is_finite()) {
                return Err("Lottie: gradient endpoints must be finite".to_owned());
            }
            Ok(FillStyle::Gradient {
                radial: *radial,
                from: [start.first().copied().unwrap_or(0.0), start.get(1).copied().unwrap_or(0.0)],
                to: [end.first().copied().unwrap_or(0.0), end.get(1).copied().unwrap_or(0.0)],
                stops: gradient_stops(&values, *count)?,
            })
        }
    }
}

fn stroke_style_of(stroke: &StrokeDef, time: f64) -> StrokeStyle {
    let mut dash = Vec::new();
    let mut offset = 0.0;
    for (name, prop) in &stroke.dashes {
        let value = sample_scalar(prop, time);
        if *name == 'o' {
            if value.is_finite() {
                offset = value;
            }
        } else if value.is_finite() && value > 0.0 {
            dash.push(value);
        }
    }
    StrokeStyle {
        width: sample_scalar(&stroke.width, time),
        cap: stroke.cap,
        join: stroke.join,
        miter: stroke.miter,
        dash,
        offset,
    }
}

fn evaluate_paints(
    items: &[ShapeItem],
    time: f64,
    colors: &BTreeMap<String, [f32; 4]>,
    budget: &Cell<usize>,
) -> Result<Vec<PaintRec>, String> {
    let mut paints: Vec<PaintRec> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        match item {
            ShapeItem::Group { items: inner, transform } => {
                let (matrix, opacity) = placement_of(transform, time, 0.0);
                if !mat_is_finite(&matrix) {
                    continue;
                }
                let inner_paints = evaluate_paints(inner, time, colors, budget)?;
                for mut paint in inner_paints {
                    paint.matrix = mat_mul(&matrix, &paint.matrix);
                    paint.alpha = clamp01(paint.alpha * opacity);
                    paints.push(paint);
                }
            }
            ShapeItem::Fill { color, opacity, even_odd } => {
                paints.push(PaintRec {
                    fill: true,
                    geoms: geometry_of(items, time, index, budget)?,
                    matrix: IDENTITY,
                    alpha: clamp01(sample_scalar(opacity, time) / 100.0),
                    style: fill_style_of(color, time, colors)?,
                    even_odd: *even_odd,
                    stroke: None,
                });
            }
            ShapeItem::Stroke { color, opacity, stroke } => {
                paints.push(PaintRec {
                    fill: false,
                    geoms: geometry_of(items, time, index, budget)?,
                    matrix: IDENTITY,
                    alpha: clamp01(sample_scalar(opacity, time) / 100.0),
                    style: fill_style_of(color, time, colors)?,
                    even_odd: false,
                    stroke: Some(stroke_style_of(stroke, time)),
                });
            }
            ShapeItem::Repeat(item) => {
                let copies = copies_of(item, time)?;
                let ordered: Vec<(Mat, f64)> = if item.above { copies } else { copies.into_iter().rev().collect() };
                let above = std::mem::take(&mut paints);
                let count = above
                    .len()
                    .checked_mul(ordered.len())
                    .ok_or_else(|| format!("Lottie: repeater copies exceed the {MAX_REPEAT_BUDGET} shape budget"))?;
                consume_repeat_budget(budget, count)?;
                let mut next = Vec::with_capacity(count);
                for (matrix, opacity) in ordered {
                    for paint in &above {
                        let mut copy = PaintRec {
                            fill: paint.fill,
                            geoms: paint.geoms.clone(),
                            matrix: mat_mul(&matrix, &paint.matrix),
                            alpha: clamp01(paint.alpha * opacity),
                            style: paint.style.clone(),
                            even_odd: paint.even_odd,
                            stroke: paint.stroke.clone(),
                        };
                        copy.matrix = mat_mul(&matrix, &paint.matrix);
                        next.push(copy);
                    }
                }
                paints = next;
            }
            _ => {}
        }
    }
    Ok(paints)
}

thread_local! {
    static FONT_MANAGER: RefCell<FontMgr> = RefCell::new(FontMgr::new());
}

const LUMA_FILTER_SKSL: &str =
    "half4 main(half4 c) { half l = dot(c.rgb, half3(0.2126, 0.7152, 0.0722)); return half4(c.rgb, l * c.a); }";
thread_local! {
    static LUMA_FILTER: RefCell<Option<skia_safe::ColorFilter>> = const { RefCell::new(None) };
}

fn luma_filter() -> Option<skia_safe::ColorFilter> {
    LUMA_FILTER.with(|cell| {
        let mut cell = cell.borrow_mut();
        if cell.is_none() {
            let effect = RuntimeEffect::make_for_color_filter(LUMA_FILTER_SKSL, None).ok()?;
            *cell = effect.make_color_filter(Data::new_copy(&[]), None);
        }
        cell.clone()
    })
}

struct ImageBytes(Arc<Vec<u8>>);

impl AsRef<[u8]> for ImageBytes {
    fn as_ref(&self) -> &[u8] {
        self.0.as_slice()
    }
}

fn lottie_image(image: &Arc<LottieImage>) -> Option<Image> {
    let row_bytes = image.width as usize * 4;
    let alpha = if image.premultiplied { AlphaType::Premul } else { AlphaType::Unpremul };
    let info = ImageInfo::new((image.width as i32, image.height as i32), ColorType::RGBA8888, alpha, None);
    images::raster_from_data(&info, Data::new_with_owner(ImageBytes(image.rgba.clone())), row_bytes)
}

fn font_for(family: &str, size: f64) -> Font {
    if !size.is_finite() || size <= 0.0 {
        return Font::default();
    }
    let clean: String = family.chars().filter(|ch| *ch != '"' && *ch != '\u{5c}').collect();
    FONT_MANAGER.with(|manager| {
        let manager = manager.borrow();
        let typeface = manager
            .match_family_style(&clean, FontStyle::normal())
            .or_else(|| manager.legacy_make_typeface(Some("sans-serif"), FontStyle::normal()))
            .or_else(|| manager.legacy_make_typeface(None::<&str>, FontStyle::normal()));
        match typeface {
            Some(typeface) => Font::new(typeface, size as f32),
            None => Font::default(),
        }
    })
}

fn clamp_opacity(value: f64) -> f32 {
    value.clamp(0.0, 1.0) as f32
}

fn is_visible(layer: &Layer, time: f64) -> bool {
    time >= layer.in_point && time < layer.out_point
}

fn own_time_of(layer: &Layer, time: f64, fps: f64) -> f64 {
    if let Some(remap) = &layer.time_remap {
        sample_scalar(remap, time) * fps
    } else {
        (time - layer.start_time) / layer.stretch
    }
}

fn find_parent(comp: &Comp, parent: Option<f64>) -> Option<usize> {
    let value = parent?;
    let bits = if value == 0.0 { 0u64 } else { value.to_bits() };
    comp.by_index.get(&bits).copied()
}

fn world_of(comp: &Comp, layer: &Layer, time: f64, base: &Mat, depth: usize, fps: f64) -> Result<Mat, String> {
    if depth > 64 {
        return Err(format!("Lottie layer {:?}: its parent layers form a loop", layer.name));
    }
    let start = if let Some(parent_pos) = find_parent(comp, layer.parent) {
        let parent = &comp.layers[parent_pos];
        world_of(comp, parent, time, base, depth + 1, fps)?
    } else {
        *base
    };
    let own = own_time_of(layer, time, fps);
    let (matrix, _) = placement_of(&layer.transform, own, auto_orient_angle(layer, own));
    Ok(mat_mul(&start, &matrix))
}

fn placement_opacity(layer: &Layer, time: f64, fps: f64) -> f64 {
    let own = own_time_of(layer, time, fps);
    placement_of(&layer.transform, own, 0.0).1
}

struct Draw<'a> {
    canvas: &'a Canvas,
    scene: &'a LottieScene,
    root: Mat,
    animation: &'a LottieAnimation,
    budget: &'a Cell<usize>,
}

impl<'a> Draw<'a> {
    fn root_world(&self, world: &Mat) -> Mat {
        mat_mul(&self.root, world)
    }

    fn draw_comp(&self, comp: &Comp, time: f64, base: Mat, alpha: f64) -> Result<(), String> {
        for position in (0..comp.layers.len()).rev() {
            let layer = &comp.layers[position];
            if layer.matte_source || layer.hidden || !is_visible(layer, time) {
                continue;
            }
            self.draw_layer(comp, position, layer, time, &base, alpha, None)?;
        }
        Ok(())
    }

    fn draw_layer(
        &self,
        comp: &Comp,
        position: usize,
        layer: &Layer,
        time: f64,
        base: &Mat,
        alpha: f64,
        override_blend: Option<BlendMode>,
    ) -> Result<(), String> {
        let own = own_time_of(layer, time, self.animation.fps);
        let world = world_of(comp, layer, time, base, 0, self.animation.fps)?;
        let layer_alpha = clamp01(alpha * placement_opacity(layer, time, self.animation.fps));
        let canvas = self.canvas;
        canvas.save();
        let mask_ops: Vec<(MaskMode, bool, f64, Path)> = layer
            .masks
            .iter()
            .map(|mask| {
                let opacity = clamp01(sample_scalar(&mask.opacity, own) / 100.0);
                let path = geom_to_path(&[path_geom(&sample_path(&mask.path, own))], false);
                (mask.mode, mask.inverted, opacity, path)
            })
            .collect();
        let fast_masks = mask_ops.iter().all(|(_, _, opacity, _)| *opacity >= 0.999999);
        if fast_masks && !mask_ops.is_empty() {
            self.apply_mask_clips(&mask_ops, &world)?;
        }
        let blend = override_blend.unwrap_or(layer.blend);
        let blended = blend != BlendMode::SrcOver;
        if blended {
            let mut paint = SkPaint::default();
            paint.set_blend_mode(blend);
            canvas.save_layer(&SaveLayerRec::default().paint(&paint));
        }
        let slow_masks = !fast_masks && !mask_ops.is_empty();
        if slow_masks {
            canvas.save_layer(&SaveLayerRec::default());
        }
        let source_position = if layer.matte.is_some() {
            match layer.matte_parent {
                Some(parent) => find_parent(comp, Some(parent)),
                None if position > 0 => Some(position - 1),
                None => None,
            }
        } else {
            None
        };
        let matte = layer.matte;
        let matte_inverted = matches!(matte, Some(MatteKind::AlphaInverted | MatteKind::LumaInverted));
        let source_visible = source_position.is_some_and(|pos| {
            let source = &comp.layers[pos];
            is_visible(source, time)
        });
        let skip_content = matte.is_some() && !source_visible && !matte_inverted;
        if !skip_content {
            if let (Some(matte), Some(source_pos)) = (matte, source_position) {
                if source_visible {
                    canvas.save_layer(&SaveLayerRec::default());
                    self.draw_content(layer, own, &world, layer_alpha)?;
                    let source = &comp.layers[source_pos];
                    let source_alpha = clamp01(alpha * placement_opacity(source, time, self.animation.fps));
                    let source_blend = if matte_inverted { BlendMode::DstOut } else { BlendMode::DstIn };
                    let luma = matches!(matte, MatteKind::Luma | MatteKind::LumaInverted);
                    let filter = if luma { luma_filter() } else { None };
                    if luma {
                        self.draw_layer_with_filter(
                            comp,
                            source_pos,
                            source,
                            time,
                            base,
                            source_alpha,
                            source_blend,
                            filter,
                        )?;
                    } else {
                        self.draw_layer(comp, source_pos, source, time, base, source_alpha, Some(source_blend))?;
                    }
                    canvas.restore();
                } else {
                    self.draw_content(layer, own, &world, layer_alpha)?;
                }
            } else {
                self.draw_content(layer, own, &world, layer_alpha)?;
            }
        }
        if slow_masks {
            self.apply_mask_ops(&mask_ops, &world);
            canvas.restore();
        }
        if blended {
            canvas.restore();
        }
        canvas.restore();
        Ok(())
    }

    fn draw_layer_with_filter(
        &self,
        comp: &Comp,
        position: usize,
        layer: &Layer,
        time: f64,
        base: &Mat,
        alpha: f64,
        blend: BlendMode,
        filter: Option<skia_safe::ColorFilter>,
    ) -> Result<(), String> {
        let canvas = self.canvas;
        let own = own_time_of(layer, time, self.animation.fps);
        let world = world_of(comp, layer, time, base, 0, self.animation.fps)?;
        let layer_alpha = clamp01(alpha * placement_opacity(layer, time, self.animation.fps));
        canvas.save();
        let mut paint = SkPaint::default();
        paint.set_blend_mode(blend);
        if let Some(filter) = filter {
            paint.set_color_filter(filter);
        }
        canvas.save_layer(&SaveLayerRec::default().paint(&paint));
        if layer.masks.is_empty() {
            self.draw_content(layer, own, &world, layer_alpha)?;
        } else {
            let mask_ops: Vec<(MaskMode, bool, f64, Path)> = layer
                .masks
                .iter()
                .map(|mask| {
                    let opacity = clamp01(sample_scalar(&mask.opacity, own) / 100.0);
                    let path = geom_to_path(&[path_geom(&sample_path(&mask.path, own))], false);
                    (mask.mode, mask.inverted, opacity, path)
                })
                .collect();
            self.apply_mask_clips(&mask_ops, &world)?;
            self.draw_content(layer, own, &world, layer_alpha)?;
        }
        let _ = position;
        canvas.restore();
        canvas.restore();
        Ok(())
    }

    fn apply_mask_clips(&self, masks: &[(MaskMode, bool, f64, Path)], world: &Mat) -> Result<(), String> {
        let canvas = self.canvas;
        let matrix = to_skia_matrix(&self.root_world(world));
        canvas.concat(&matrix);
        let additive: Vec<&Path> = masks
            .iter()
            .filter(|(mode, inv, _, _)| *mode == MaskMode::Add && !*inv)
            .map(|(_, _, _, path)| path)
            .collect();
        if !additive.is_empty() {
            if additive.len() == 1 {
                canvas.clip_path(additive[0], ClipOp::Intersect, true);
            } else {
                let mut builder = PathBuilder::new();
                for path in additive {
                    builder.add_path(path, None);
                }
                let combined = builder.detach();
                canvas.clip_path(&combined, ClipOp::Intersect, true);
            }
        }
        for (mode, inverted, _, path) in masks {
            if *mode == MaskMode::Add && !*inverted {
                continue;
            }
            let subtracts = (*mode == MaskMode::Add && *inverted)
                || (*mode == MaskMode::Subtract && !*inverted)
                || (*mode == MaskMode::Intersect && *inverted);
            if subtracts {
                let mut floored = PathBuilder::new_with_fill_type(PathFillType::EvenOdd);
                floored.add_rect(Rect::new(-BIG as f32, -BIG as f32, BIG as f32, BIG as f32), None, None);
                floored.add_path(path, None);
                let combined = floored.detach();
                canvas.clip_path(&combined, ClipOp::Intersect, true);
            } else {
                canvas.clip_path(path, ClipOp::Intersect, true);
            }
        }
        canvas.reset_matrix();
        Ok(())
    }

    fn apply_mask_ops(&self, masks: &[(MaskMode, bool, f64, Path)], world: &Mat) {
        let canvas = self.canvas;
        let matrix = to_skia_matrix(&self.root_world(world));
        canvas.save();
        canvas.concat(&matrix);
        let mut i = 0;
        while i < masks.len() {
            let (mode, inverted, opacity, ref path) = masks[i];
            if mode == MaskMode::Add && !inverted {
                let mut j = i + 1;
                let mut max_opacity = opacity;
                let mut paths: Vec<&Path> = vec![path];
                while j < masks.len() {
                    let (m2, inv2, op2, ref p2) = masks[j];
                    if m2 == MaskMode::Add && !inv2 {
                        max_opacity = max_opacity.max(op2);
                        paths.push(p2);
                        j += 1;
                    } else {
                        break;
                    }
                }
                let mut paint = SkPaint::default();
                paint.set_anti_alias(true);
                paint.set_color4f(Color4f::new(1.0, 1.0, 1.0, 1.0), None);
                paint.set_alpha_f(max_opacity as f32);
                paint.set_blend_mode(BlendMode::DstIn);
                if paths.len() == 1 {
                    canvas.draw_path(paths[0], &paint);
                } else {
                    let mut builder = PathBuilder::new();
                    for path in paths {
                        builder.add_path(path, None);
                    }
                    let combined = builder.detach();
                    canvas.draw_path(&combined, &paint);
                }
                i = j;
                continue;
            }
            let subtracts = (mode == MaskMode::Add && inverted)
                || (mode == MaskMode::Subtract && !inverted)
                || (mode == MaskMode::Intersect && inverted);
            let mut paint = SkPaint::default();
            paint.set_anti_alias(true);
            paint.set_color4f(Color4f::new(1.0, 1.0, 1.0, 1.0), None);
            paint.set_alpha_f(opacity as f32);
            paint.set_blend_mode(if subtracts { BlendMode::DstOut } else { BlendMode::DstIn });
            canvas.draw_path(path, &paint);
            i += 1;
        }
        canvas.reset_matrix();
        canvas.restore();
    }

    fn draw_content(&self, layer: &Layer, own: f64, world: &Mat, alpha: f64) -> Result<(), String> {
        let canvas = self.canvas;
        match &layer.content {
            LayerContent::None => Ok(()),
            LayerContent::Shapes(items) => {
                let paints = evaluate_paints(items, own, &self.scene.options.colors, self.budget)?;
                for paint in paints.iter().rev() {
                    self.draw_paint(paint, world, alpha);
                }
                Ok(())
            }
            LayerContent::Solid { rgb, width, height } => {
                canvas.save();
                canvas.concat(&to_skia_matrix(&self.root_world(world)));
                let mut paint = SkPaint::default();
                paint.set_anti_alias(true);
                paint.set_color4f(Color4f::new(rgb[0], rgb[1], rgb[2], 1.0), None);
                paint.set_alpha_f(clamp_opacity(alpha));
                canvas.draw_rect(Rect::new(0.0, 0.0, *width as f32, *height as f32), &paint);
                canvas.restore();
                Ok(())
            }
            LayerContent::Image { image, width, height } => {
                let Some(skia_image) = lottie_image(image) else {
                    return Ok(());
                };
                canvas.save();
                canvas.concat(&to_skia_matrix(&self.root_world(world)));
                let mut paint = SkPaint::default();
                paint.set_alpha_f(clamp_opacity(alpha));
                canvas.draw_image_rect_with_sampling_options(
                    &skia_image,
                    None,
                    Rect::new(0.0, 0.0, *width as f32, *height as f32),
                    SamplingOptions::new(FilterMode::Linear, skia_safe::MipmapMode::None),
                    &paint,
                );
                canvas.restore();
                Ok(())
            }
            LayerContent::Precomp { comp, width, height } => {
                if let (Some(width), Some(height)) = (width, height) {
                    canvas.save();
                    canvas.concat(&to_skia_matrix(&self.root_world(world)));
                    canvas.clip_rect(Rect::new(0.0, 0.0, *width as f32, *height as f32), ClipOp::Intersect, true);
                    canvas.reset_matrix();
                    self.draw_comp(comp, own, *world, alpha)?;
                    canvas.restore();
                } else {
                    self.draw_comp(comp, own, *world, alpha)?;
                }
                Ok(())
            }
            LayerContent::Text { docs } => {
                let doc = text_at(docs, own);
                if let Some(doc) = doc {
                    self.draw_text(doc, world, alpha);
                }
                Ok(())
            }
        }
    }

    fn draw_paint(&self, paint: &PaintRec, world: &Mat, alpha: f64) {
        let opacity = clamp01(alpha * paint.alpha);
        if opacity <= 0.0 {
            return;
        }
        let canvas = self.canvas;
        let matrix = mat_mul(&self.root_world(world), &paint.matrix);
        if !mat_is_finite(&matrix) {
            return;
        }
        canvas.save();
        canvas.concat(&to_skia_matrix(&matrix));
        let path = geom_to_path(&paint.geoms, paint.even_odd);
        let mut sk_paint = SkPaint::default();
        sk_paint.set_anti_alias(true);
        if paint.fill {
            sk_paint.set_style(PaintStyle::Fill);
            self.apply_style(&mut sk_paint, &paint.style, opacity);
            canvas.draw_path(&path, &sk_paint);
        } else if let Some(stroke) = &paint.stroke
            && stroke.width > 0.0
        {
            sk_paint.set_style(PaintStyle::Stroke);
            sk_paint.set_stroke_width(stroke.width as f32);
            sk_paint.set_stroke_cap(match stroke.cap {
                LineCap::Butt => PaintCap::Butt,
                LineCap::Round => PaintCap::Round,
                LineCap::Square => PaintCap::Square,
            });
            sk_paint.set_stroke_join(match stroke.join {
                LineJoin::Miter => PaintJoin::Miter,
                LineJoin::Round => PaintJoin::Round,
                LineJoin::Bevel => PaintJoin::Bevel,
            });
            sk_paint.set_stroke_miter(stroke.miter as f32);
            let mut intervals: Vec<f32> = stroke
                .dash
                .iter()
                .copied()
                .filter(|value| value.is_finite() && *value > 0.0)
                .map(|value| value as f32)
                .filter(|value| value.is_finite() && *value > 0.0)
                .collect();
            if !intervals.is_empty() {
                if intervals.len() % 2 == 1 {
                    let copy = intervals.clone();
                    intervals.extend(copy);
                }
                let offset = if stroke.offset.is_finite() { stroke.offset as f32 } else { 0.0 };
                if let Some(effect) = skia_safe::PathEffect::dash(&intervals, offset) {
                    sk_paint.set_path_effect(effect);
                }
            }
            self.apply_style(&mut sk_paint, &paint.style, opacity);
            canvas.draw_path(&path, &sk_paint);
        }
        canvas.restore();
    }

    fn apply_style(&self, paint: &mut SkPaint, style: &FillStyle, opacity: f64) {
        match style {
            FillStyle::Solid(rgba) => {
                paint.set_color4f(Color4f::new(rgba[0], rgba[1], rgba[2], 1.0), None);
                paint.set_alpha_f(clamp_opacity(opacity * f64::from(rgba[3])));
            }
            FillStyle::Gradient { radial, from, to, stops } => {
                if stops.is_empty() {
                    return;
                }
                if stops.len() == 1 {
                    let color = stops[0].1;
                    if color.iter().any(|value| !value.is_finite()) {
                        return;
                    }
                    paint.set_color4f(
                        Color4f::new(color[0].clamp(0.0, 1.0), color[1].clamp(0.0, 1.0), color[2].clamp(0.0, 1.0), 1.0),
                        None,
                    );
                    paint.set_alpha_f(clamp_opacity(opacity * f64::from(color[3].clamp(0.0, 1.0))));
                    return;
                }
                if stops.iter().any(|(_, color)| color.iter().any(|value| !value.is_finite())) {
                    return;
                }
                let colors: Vec<Color4f> = stops
                    .iter()
                    .map(|(_, color)| {
                        Color4f::new(
                            color[0].clamp(0.0, 1.0),
                            color[1].clamp(0.0, 1.0),
                            color[2].clamp(0.0, 1.0),
                            color[3].clamp(0.0, 1.0),
                        )
                    })
                    .collect();
                let positions: Vec<f32> = stops.iter().map(|(offset, _)| *offset).collect();
                let spec = Gradient::new(
                    GradientColors::new(&colors, Some(&positions), skia_safe::TileMode::Clamp, None),
                    Interpolation::default(),
                );
                let shader = if *radial {
                    let radius = ((to[0] - from[0]).powi(2) + (to[1] - from[1]).powi(2)).sqrt() as f32;
                    shaders::radial_gradient((Point::new(from[0] as f32, from[1] as f32), radius), &spec, None)
                } else {
                    if from[0] == to[0] && from[1] == to[1] {
                        None
                    } else {
                        shaders::linear_gradient(
                            (Point::new(from[0] as f32, from[1] as f32), Point::new(to[0] as f32, to[1] as f32)),
                            &spec,
                            None,
                        )
                    }
                };
                if let Some(shader) = shader {
                    paint.set_shader(shader);
                    paint.set_alpha_f(clamp_opacity(opacity));
                }
            }
        }
    }

    fn draw_text(&self, doc: &TextDoc, world: &Mat, alpha: f64) {
        let canvas = self.canvas;
        canvas.save();
        canvas.concat(&to_skia_matrix(&self.root_world(world)));
        let font = font_for(&doc.font, doc.size);
        let color = color_override(&doc.color, &self.scene.options.colors);
        let mut paint = SkPaint::default();
        paint.set_anti_alias(true);
        paint.set_color4f(Color4f::new(color[0], color[1], color[2], 1.0), None);
        paint.set_alpha_f(clamp_opacity(alpha * f64::from(color[3])));
        let spacing = (doc.tracking / 1000.0) * doc.size;
        for (row, line) in doc.text.split('\n').enumerate() {
            let line = line.strip_suffix('\r').unwrap_or(line);
            let glyphs: Vec<char> = line.chars().collect();
            let advances: Vec<f64> = glyphs
                .iter()
                .map(|glyph| {
                    let mut buffer = [0u8; 4];
                    let text = glyph.encode_utf8(&mut buffer);
                    font.measure_text(&*text, None).0 as f64
                })
                .collect();
            let width = advances.iter().sum::<f64>() + spacing * glyphs.len().saturating_sub(1) as f64;
            let mut x = if doc.justify == 2.0 {
                -width / 2.0
            } else if doc.justify == 1.0 {
                -width
            } else {
                0.0
            };
            let y = row as f64 * doc.leading;
            for (index, glyph) in glyphs.iter().enumerate() {
                let mut buffer = [0u8; 4];
                let text = glyph.encode_utf8(&mut buffer);
                canvas.draw_str(text, Point::new(x as f32, y as f32), &font, &paint);
                x += advances[index] + spacing;
            }
        }
        canvas.restore();
    }
}

fn text_at(docs: &[TextDoc], time: f64) -> Option<&TextDoc> {
    let mut found = docs.first();
    for doc in docs {
        if doc.time <= time {
            found = Some(doc);
        }
    }
    found
}

static LOTTIE_SCENES: LazyLock<Mutex<GpuScenes>> = LazyLock::new(Mutex::default);
const FIRST_PRUNE: usize = 16;

#[derive(Default)]
struct GpuScenes {
    held: FxHashMap<usize, (Weak<Pixels>, Arc<LottieScene>)>,
    prune_at: usize,
}

pub fn hold_for_gpu(pixels: &Arc<Pixels>, scene: LottieScene) {
    let mut scenes = LOTTIE_SCENES.lock().unwrap_or_else(PoisonError::into_inner);
    if scenes.held.len() >= scenes.prune_at {
        scenes.held.retain(|_, (held, _)| held.strong_count() > 0);
        scenes.prune_at = (scenes.held.len() * 2).max(FIRST_PRUNE);
    }
    scenes.held.insert(Arc::as_ptr(pixels) as usize, (Arc::downgrade(pixels), Arc::new(scene)));
}

pub struct LottieImages;

impl SkiaImageSource for LottieImages {
    fn image(&self, pixels: &Arc<Pixels>, ctx: &mut SkiaImageContext<'_>) -> Option<Result<Image, String>> {
        let scene = {
            let scenes = LOTTIE_SCENES.lock().unwrap_or_else(PoisonError::into_inner);
            scenes
                .held
                .get(&(Arc::as_ptr(pixels) as usize))
                .filter(|(held, _)| held.upgrade().is_some_and(|held| Arc::ptr_eq(&held, pixels)))
                .map(|(_, scene)| scene.clone())?
        };
        Some(scene.render_on_gpu(ctx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expect_error<T>(result: Result<T, String>) -> String {
        match result {
            Ok(_) => panic!("expected an error"),
            Err(error) => error,
        }
    }

    fn shape_animation(shapes: Value) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "v": "5.7.4", "fr": 30, "ip": 0, "op": 30, "w": 16, "h": 16, "ddd": 0, "assets": [],
            "layers": [{
                "ddd": 0, "ind": 1, "ty": 4, "nm": "Shapes", "sr": 1, "ip": 0, "op": 30, "st": 0,
                "ks": {
                    "o": {"a": 0, "k": 100}, "r": {"a": 0, "k": 0}, "p": {"a": 0, "k": [0, 0]},
                    "a": {"a": 0, "k": [0, 0]}, "s": {"a": 0, "k": [100, 100]},
                    "sk": {"a": 0, "k": 0}, "sa": {"a": 0, "k": 0}
                },
                "shapes": shapes
            }]
        }))
        .unwrap()
    }

    fn scene_for(animation: Arc<LottieAnimation>) -> LottieScene {
        LottieScene { animation, frame: 0.0, fps: 30.0, options: LottieOptions::default(), pixel_size: (16, 16) }
    }

    #[test]
    fn parse_rejects_invalid_json_and_precomp_cycles() {
        let invalid = expect_error(parse_animation(b"{ nope", None, None));
        assert!(invalid.contains("JSON"), "{invalid}");
        let cycle = serde_json::json!({
            "v": "5.7.4", "fr": 30, "ip": 0, "op": 1, "w": 64, "h": 64, "ddd": 0,
            "assets": [{"id": "a", "layers": [{"ddd": 0, "ind": 1, "ty": 0, "nm": "Loop", "refId": "a", "sr": 1, "ip": 0, "op": 1, "st": 0}]}],
            "layers": [{"ddd": 0, "ind": 1, "ty": 0, "nm": "Loop", "refId": "a", "sr": 1, "ip": 0, "op": 1, "st": 0}]
        });
        let bytes = serde_json::to_vec(&cycle).unwrap();
        let error = expect_error(parse_animation(&bytes, None, None));
        assert!(error.contains("contains itself"), "{error}");
        let oversized = expect_error(inspect(&vec![b' '; MAX_JSON_BYTES + 1]));
        assert!(oversized.contains("limit"), "{oversized}");
    }

    #[test]
    fn inspect_reads_metadata_and_markers() {
        let bytes = serde_json::json!({
            "v": "5.7.4", "fr": 30, "ip": 10, "op": 130, "w": 640, "h": 360, "ddd": 0, "assets": [],
            "markers": [{"cm": "start", "tm": 20, "dr": 5}],
            "layers": []
        });
        let info = inspect(&serde_json::to_vec(&bytes).unwrap()).expect("inspect");
        assert_eq!(info.width, 640.0);
        assert_eq!(info.fps, 30.0);
        assert_eq!(info.frames, 120.0);
        assert_eq!(info.duration, 4.0);
        assert_eq!(info.markers.len(), 1);
        assert_eq!(info.markers[0].name, "start");
        assert_eq!(info.markers[0].frame, 10.0);
        assert_eq!(info.markers[0].duration_in_frames, 5.0);
    }

    #[test]
    fn inspect_keeps_f64_precision_for_metadata() {
        let bytes = serde_json::json!({
            "v": "5.7.4", "fr": 29.97002997, "ip": 0, "op": 3000.000001, "w": 640.123456789, "h": 360.987654321,
            "ddd": 0, "assets": [], "layers": []
        });
        let info = inspect(&serde_json::to_vec(&bytes).unwrap()).expect("inspect");
        assert!((info.width - 640.123456789).abs() < 1e-9, "{info:?}");
        assert!((info.height - 360.987654321).abs() < 1e-9, "{info:?}");
        assert!((info.fps - 29.97002997).abs() < 1e-9, "{info:?}");
        assert!((info.frames - 3000.000001).abs() < 1e-9, "{info:?}");
    }

    #[test]
    fn gradient_stop_count_is_bounded() {
        let gradient = serde_json::json!([
            {"ty": "rc", "p": {"a": 0, "k": [8, 8]}, "s": {"a": 0, "k": [16, 16]}, "r": {"a": 0, "k": 0}},
            {"ty": "gf", "o": {"a": 0, "k": 100}, "r": 1, "s": {"a": 0, "k": [0, 0]}, "e": {"a": 0, "k": [16, 0]}, "t": 1,
             "g": {"p": 1000000000.0, "k": {"a": 0, "k": [0, 1, 0, 0, 1, 0, 0, 1]}}}
        ]);
        let bytes = shape_animation(gradient);
        let error = expect_error(parse_animation(&bytes, None, None));
        assert!(error.contains("gradient") || error.contains("stop") || error.contains("limit"), "{error}");
        let short = serde_json::json!([
            {"ty": "rc", "p": {"a": 0, "k": [8, 8]}, "s": {"a": 0, "k": [16, 16]}, "r": {"a": 0, "k": 0}},
            {"ty": "gf", "o": {"a": 0, "k": 100}, "r": 1, "s": {"a": 0, "k": [0, 0]}, "e": {"a": 0, "k": [16, 0]}, "t": 1,
             "g": {"p": 1000, "k": {"a": 0, "k": [0, 1, 0, 0, 1, 0, 0, 1]}}}
        ]);
        let error = expect_error(parse_animation(&shape_animation(short), None, None));
        assert!(error.contains("gradient") || error.contains("stop"), "{error}");
    }

    #[test]
    fn polystar_point_count_is_bounded() {
        let star = serde_json::json!([
            {"ty": "sr", "sy": 1, "p": {"a": 0, "k": [8, 8]}, "or": {"a": 0, "k": [8]},
             "ir": {"a": 0, "k": [4]}, "pt": {"a": 0, "k": [1000000000.0]}, "r": {"a": 0, "k": [0]}},
            {"ty": "fl", "c": {"a": 0, "k": [1, 1, 1]}, "o": {"a": 0, "k": 100}, "r": 1}
        ]);
        let error = expect_error(parse_animation(&shape_animation(star), None, None));
        assert!(
            error.contains("polystar") || error.contains("star") || error.contains("point") || error.contains("limit"),
            "{error}"
        );
        let negative = serde_json::json!([
            {"ty": "sr", "sy": 1, "p": {"a": 0, "k": [8, 8]}, "or": {"a": 0, "k": [8]},
             "ir": {"a": 0, "k": [4]}, "pt": {"a": 0, "k": [-3]}, "r": {"a": 0, "k": [0]}},
            {"ty": "fl", "c": {"a": 0, "k": [1, 1, 1]}, "o": {"a": 0, "k": 100}, "r": 1}
        ]);
        let error = expect_error(parse_animation(&shape_animation(negative), None, None));
        assert!(error.contains("polystar") || error.contains("star") || error.contains("point"), "{error}");
    }

    #[test]
    fn nested_repeaters_stay_within_the_render_budget() {
        let repeat = || {
            serde_json::json!({
                "ty": "rp", "m": 1, "c": {"a": 0, "k": 100}, "o": {"a": 0, "k": 0},
                "tr": {
                    "a": {"a": 0, "k": [0, 0]}, "p": {"a": 0, "k": [1, 0]}, "s": {"a": 0, "k": [100, 100]},
                    "r": {"a": 0, "k": 0}, "so": {"a": 0, "k": 100}, "eo": {"a": 0, "k": 100}
                }
            })
        };
        let shapes = serde_json::json!([
            {"ty": "sh", "ks": {"a": 0, "k": {"c": false, "v": [[0, 0]], "i": [[0, 0]], "o": [[0, 0]]}}},
            repeat(), repeat(), repeat(),
            {"ty": "fl", "c": {"a": 0, "k": [1, 1, 1]}, "o": {"a": 0, "k": 100}, "r": 1}
        ]);
        let animation = parse_animation(&shape_animation(shapes), None, None).expect("parses");
        let error = expect_error(scene_for(animation).render_rgba());
        assert!(error.contains("repeat") || error.contains("budget") || error.contains("limit"), "{error}");
    }

    #[test]
    fn cache_keys_hash_the_exact_f64_time() {
        let bytes = serde_json::json!({
            "v": "5.7.4", "fr": 1, "ip": 0, "op": 1000, "w": 16, "h": 16, "ddd": 0, "assets": [], "layers": []
        });
        let animation = parse_animation(&serde_json::to_vec(&bytes).unwrap(), None, None).expect("parses");
        let mut a = scene_for(animation.clone());
        let mut b = scene_for(animation);
        a.fps = 1.0;
        b.fps = 1.0;
        a.frame = 100.0;
        b.frame = 100.000001;
        assert_ne!(a.root_time().unwrap(), b.root_time().unwrap());
        assert_ne!(a.cache_key().unwrap(), b.cache_key().unwrap());
    }

    #[test]
    fn font_lookup_keys_exact_sizes_and_ignores_invalid_sizes() {
        let small = font_for("sans-serif", 12.0);
        let slightly = font_for("sans-serif", 12.004);
        assert_eq!(small.size(), 12.0);
        assert_eq!(slightly.size(), 12.004);
        assert!(!font_for("sans-serif", f64::NAN).size().is_nan());
        assert!(!font_for("sans-serif", 0.0).size().is_nan());
    }

    #[test]
    fn gradient_stops_are_clamped_and_non_finite_values_are_rejected() {
        let clamped = gradient_stops(&[0.0, 2.0, -1.0, 0.5, 0.0, 1.0, 1.0, 0.0], 1).expect("clamped");
        assert_eq!(clamped.len(), 1);
        assert_eq!(clamped[0].1, [1.0, 0.0, 0.5, 1.0]);
        let items = vec![ShapeItem::Fill {
            color: ColorDef::Gradient {
                radial: false,
                count: 1,
                stops: VecProp::Const(vec![0.0, f64::NAN, 0.0, 0.0]),
                start: VecProp::Const(vec![0.0, 0.0]),
                end: VecProp::Const(vec![1.0, 0.0]),
            },
            opacity: VecProp::Const(vec![100.0]),
            even_odd: false,
        }];
        let budget = Cell::new(0usize);
        assert!(evaluate_paints(&items, 0.0, &BTreeMap::new(), &budget).is_err());
        assert!(gradient_stops(&[0.0, 1.0, 0.0, 0.0], 2).is_err());
    }

    #[test]
    fn trim_is_clamped_and_slice_cubic_guards_division() {
        let animation = parse_animation(
            &shape_animation(serde_json::json!([
                {"ty": "rc", "p": {"a": 0, "k": [8, 8]}, "s": {"a": 0, "k": [8, 8]}, "r": {"a": 0, "k": 0}},
                {"ty": "tm", "s": {"a": 0, "k": 100}, "e": {"a": 0, "k": 200}, "o": {"a": 0, "k": 0}, "m": 1},
                {"ty": "fl", "c": {"a": 0, "k": [1, 1, 1]}, "o": {"a": 0, "k": 100}, "r": 1}
            ])),
            None,
            None,
        )
        .expect("parses");
        let rgba = scene_for(animation).render_rgba().expect("renders");
        assert_eq!(rgba[(8 * 16 + 8) * 4 + 3], 0, "a trim from 100 to 200 is clamped to an empty span");
        let (start, curve) = slice_cubic([0.0, 0.0], &[0.0, 0.0, 1.0, 1.0, 2.0, 2.0], 1.0, 1.0);
        assert!(start.iter().all(|value| value.is_finite()));
        assert!(curve.iter().all(|value| value.is_finite()));
    }

    #[test]
    fn repeats_skip_non_finite_transforms_under_negative_scale() {
        let c = |value: f64| VecProp::Const(vec![value]);
        let pair = || VecProp::Const(vec![0.0, 0.0]);
        let repeat = RepeatDef {
            copies: c(2.0),
            offset: c(0.5),
            above: true,
            anchor: pair(),
            position: pair(),
            scale: VecProp::Const(vec![-100.0, 100.0]),
            rotation: c(0.0),
            start: c(100.0),
            end: c(100.0),
        };
        let copies = copies_of(&repeat, 0.0).expect("copies");
        assert!(copies.is_empty(), "fractional powers of a negative scale are skipped");
        let integer_scale = RepeatDef { offset: c(0.0), ..repeat };
        let copies = copies_of(&integer_scale, 0.0).expect("integer copies");
        assert_eq!(copies.len(), 2);
        assert!(
            copies.iter().all(|(matrix, opacity)| matrix.iter().all(|value| value.is_finite()) && opacity.is_finite())
        );
    }

    #[test]
    fn stroke_dashes_drop_non_positive_and_non_finite_intervals() {
        let c = |value: f64| VecProp::Const(vec![value]);
        let stroke = StrokeDef {
            width: c(1.0),
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter: 4.0,
            dashes: vec![('d', c(0.0)), ('g', c(-2.0)), ('d', c(f64::NAN))],
        };
        assert!(stroke_style_of(&stroke, 0.0).dash.is_empty());
        let mixed = StrokeDef { dashes: vec![('d', c(10.0)), ('g', c(0.0)), ('d', c(-2.0)), ('g', c(5.0))], ..stroke };
        assert_eq!(stroke_style_of(&mixed, 0.0).dash, vec![10.0, 5.0]);
    }

    #[test]
    fn join_path_collapses_slashes_in_one_pass() {
        assert_eq!(join_path(&["a", "", "b//c", "/d"]), "a/b/c/d");
        assert_eq!(join_path(&["", "a///b"]), "a/b");
        assert_eq!(join_path(&["a/", "/b"]), "a/b");
    }
}
