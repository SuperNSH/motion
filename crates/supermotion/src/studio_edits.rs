use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::UNIX_EPOCH,
};

use nsh_core::canvas::{CanvasOp, Drawing, FillRule, LineCap, LineJoin, Num, Paint as Ink, PathOp};
use nsh_core::{
    AttributedText, BlendMode, FontFamily, Matrix as CoreMatrix, ResolvedTextStyle, Size, TextAlign, TextDecoration,
    TextEngine, TextShadow, TextSpan, TextTransform, TransformKind, geometry::px, picker::image_size,
};
use nsh_render::SkiaTextEngine;
use nsh_scene::display::GradientStop as SceneStop;
use nsh_scene::display::{
    AxisPosition, BorderStroke, CanvasItem, ClipSegment, ClipShape, DisplayItem, DisplayList, ImageFit, ImageItem,
    LayerBlend, LayerFilter, LinearGradient, Matrix, Paint, Point, Radii, Rect, Rgba, Shadow as ShadowItem,
    Size as DSize, TextItem,
};
use serde_json::{Map, Value, json};

use crate::render::Stepped;

pub const MAX_LAYERS: usize = 1024;
pub const MAX_DOCUMENT_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_UNDO: usize = 100;
pub const SIDECAR_FORMAT: u64 = 1;
pub const MAX_KEYFRAMES: usize = 512;
pub const MAX_TRANSITION: u32 = 240;
pub const DEFAULT_TRANSITION: u32 = 12;
pub const MAX_HIDDEN: usize = 16;
pub const MAX_MARKER_LABEL: usize = 120;
const BLUR_SIGMA: f32 = 24.0;
const CSS_BLUR_RADIUS_PER_SIGMA: f32 = 1.0;
const MAX_COORDINATE: f32 = 100_000.0;
const MAX_ROTATION: f32 = 36_000.0;
const MAX_FRAMES: u32 = 10_000_000;
const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_IMAGE_SRC: usize = 512;

const FAMILIES: [&str; 5] = ["Inter", "Space Grotesk", "Newsreader", "Oswald", "JetBrains Mono"];
// why: nsh-render embeds these faces privately, so the preview serves the same files by path and keeps one copy.
const BUNDLED_FONTS: [(&str, &[u8]); 5] = [
    ("Inter", include_bytes!("../../nsh-render/fonts/Inter-Regular.ttf")),
    ("JetBrains Mono", include_bytes!("../../nsh-render/fonts/JetBrainsMono-400.ttf")),
    ("Newsreader", include_bytes!("../../nsh-render/fonts/Newsreader-400.ttf")),
    ("Oswald", include_bytes!("../../nsh-render/fonts/Oswald-700.ttf")),
    ("Space Grotesk", include_bytes!("../../nsh-render/fonts/SpaceGrotesk-500.ttf")),
];
const IMAGE_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];
const BACK_TENSION: f32 = 1.70158;
const DEFAULT_STAR_POINTS: u32 = 5;
const DEFAULT_STAR_INNER: f32 = 0.45;
const DEFAULT_HEAD_LENGTH: f32 = 24.0;
const DEFAULT_HEAD_ANGLE: f32 = 30.0;
const CIRCLE_K: f32 = 0.5522848;
const TAU: f32 = std::f32::consts::TAU;
const LINE_WIDTH: f32 = 4.0;
const LINE_COLOR: u32 = 0xffffffff;
const TSX_INDENT: &str = "    ";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Shape,
    Badge,
    Image,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Shape => "shape",
            Self::Badge => "badge",
            Self::Image => "image",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "text" => Some(Self::Text),
            "shape" => Some(Self::Shape),
            "badge" => Some(Self::Badge),
            "image" => Some(Self::Image),
            _ => None,
        }
    }

    fn has_text(self) -> bool {
        matches!(self, Self::Text | Self::Badge)
    }

    fn has_box(self) -> bool {
        self != Self::Text
    }

    fn rounds_box(self) -> bool {
        matches!(self, Self::Badge | Self::Image)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Rect,
    Ellipse,
    Triangle,
    Star,
    Line,
    Arrow,
}

impl Shape {
    fn name(self) -> &'static str {
        match self {
            Self::Rect => "rect",
            Self::Ellipse => "ellipse",
            Self::Triangle => "triangle",
            Self::Star => "star",
            Self::Line => "line",
            Self::Arrow => "arrow",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "rect" => Some(Self::Rect),
            "ellipse" => Some(Self::Ellipse),
            "triangle" => Some(Self::Triangle),
            "star" => Some(Self::Star),
            "line" => Some(Self::Line),
            "arrow" => Some(Self::Arrow),
            _ => None,
        }
    }

    fn is_stroke(self) -> bool {
        matches!(self, Self::Line | Self::Arrow)
    }

    fn tag(self) -> &'static str {
        match self {
            Self::Rect => "Rect",
            Self::Ellipse => "Ellipse",
            Self::Triangle => "Triangle",
            Self::Star => "Star",
            Self::Line => "Line",
            Self::Arrow => "Arrow",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

impl Align {
    fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "left" => Some(Self::Left),
            "center" => Some(Self::Center),
            "right" => Some(Self::Right),
            _ => None,
        }
    }

    fn text_align(self) -> TextAlign {
        match self {
            Self::Left => TextAlign::Left,
            Self::Center => TextAlign::Center,
            Self::Right => TextAlign::Right,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Easing {
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    Spring,
}

impl Easing {
    fn name(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::EaseIn => "easeIn",
            Self::EaseOut => "easeOut",
            Self::EaseInOut => "easeInOut",
            Self::Spring => "spring",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "linear" => Some(Self::Linear),
            "easeIn" => Some(Self::EaseIn),
            "easeOut" => Some(Self::EaseOut),
            "easeInOut" => Some(Self::EaseInOut),
            "spring" => Some(Self::Spring),
            _ => None,
        }
    }
}

const EASING_NAMES: &str = "linear, easeIn, easeOut, easeInOut or spring";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransitionKind {
    Fade,
    SlideUp,
    SlideDown,
    SlideLeft,
    SlideRight,
    ScalePop,
    Blur,
    Wipe,
    CircleIris,
}

impl TransitionKind {
    fn name(self) -> &'static str {
        match self {
            Self::Fade => "fade",
            Self::SlideUp => "slideUp",
            Self::SlideDown => "slideDown",
            Self::SlideLeft => "slideLeft",
            Self::SlideRight => "slideRight",
            Self::ScalePop => "scalePop",
            Self::Blur => "blur",
            Self::Wipe => "wipe",
            Self::CircleIris => "circleIris",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "fade" => Some(Self::Fade),
            "slideUp" => Some(Self::SlideUp),
            "slideDown" => Some(Self::SlideDown),
            "slideLeft" => Some(Self::SlideLeft),
            "slideRight" => Some(Self::SlideRight),
            "scalePop" => Some(Self::ScalePop),
            "blur" => Some(Self::Blur),
            "wipe" => Some(Self::Wipe),
            "circleIris" => Some(Self::CircleIris),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Fill,
    Cover,
    Contain,
    None,
    ScaleDown,
}

impl Fit {
    fn name(self) -> &'static str {
        match self {
            Self::Fill => "fill",
            Self::Cover => "cover",
            Self::Contain => "contain",
            Self::None => "none",
            Self::ScaleDown => "scale-down",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "fill" => Some(Self::Fill),
            "cover" => Some(Self::Cover),
            "contain" => Some(Self::Contain),
            "none" => Some(Self::None),
            "scale-down" => Some(Self::ScaleDown),
            _ => None,
        }
    }

    fn scene(self) -> ImageFit {
        match self {
            Self::Fill => ImageFit::Stretch,
            Self::Cover => ImageFit::Cover,
            Self::Contain => ImageFit::Contain,
            Self::None => ImageFit::Center,
            Self::ScaleDown => ImageFit::ScaleDown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontStyle {
    Normal,
    Italic,
}

impl FontStyle {
    fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Italic => "italic",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "normal" => Some(Self::Normal),
            "italic" => Some(Self::Italic),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decoration {
    None,
    Underline,
    LineThrough,
}

impl Decoration {
    fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Underline => "underline",
            Self::LineThrough => "line-through",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "none" => Some(Self::None),
            "underline" => Some(Self::Underline),
            "line-through" => Some(Self::LineThrough),
            _ => None,
        }
    }

    fn core(self) -> TextDecoration {
        match self {
            Self::None => TextDecoration::default(),
            Self::Underline => TextDecoration { underline: true, line_through: false },
            Self::LineThrough => TextDecoration { underline: false, line_through: true },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub u32);

impl Color {
    pub fn parse(text: &str) -> Option<Self> {
        let hex = text.strip_prefix('#')?;
        let (rgb, alpha) = match hex.len() {
            6 => (hex, "ff"),
            8 => hex.split_at(6),
            _ => return None,
        };
        if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        Some(Self((u32::from_str_radix(rgb, 16).ok()? << 8) | u32::from_str_radix(alpha, 16).ok()?))
    }

    pub fn hex(self) -> String {
        if self.0 & 0xff == 0xff { format!("#{:06x}", self.0 >> 8) } else { format!("#{:08x}", self.0) }
    }

    fn rgba(self) -> Rgba {
        Rgba::new((self.0 >> 24) as u8, (self.0 >> 16) as u8, (self.0 >> 8) as u8, self.0 as u8)
    }

    fn core(self) -> nsh_core::Color {
        nsh_core::Color(self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    pub at: f32,
    pub color: Color,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    pub angle: f32,
    pub stops: Vec<Stop>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fill {
    Solid(Color),
    Gradient(Gradient),
}

impl Fill {
    fn parse(value: &Value, at: &str) -> Result<Self, String> {
        if value.is_string() {
            return color_value(value, at).map(Self::Solid);
        }
        let fields = object(value, at)?;
        no_unknown(fields, &["angle", "stops"], at)?;
        let angle = ranged(
            fields.get("angle").ok_or_else(|| format!("{at}.angle is required"))?,
            &format!("{at}.angle"),
            0.0,
            360.0,
        )?;
        let stops = fields
            .get("stops")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{at}.stops must be an array of 2 to 8 stops"))?;
        if !(2..=8).contains(&stops.len()) {
            return Err(format!("{at}.stops must hold 2 to 8 stops, got {}", stops.len()));
        }
        let mut parsed = Vec::with_capacity(stops.len());
        for (index, stop) in stops.iter().enumerate() {
            let at = format!("{at}.stops[{index}]");
            let fields = object(stop, &at)?;
            no_unknown(fields, &["at", "color"], &at)?;
            let position =
                ranged(fields.get("at").ok_or_else(|| format!("{at}.at is required"))?, &format!("{at}.at"), 0.0, 1.0)?;
            let color = color_value(
                fields.get("color").ok_or_else(|| format!("{at}.color is required"))?,
                &format!("{at}.color"),
            )?;
            parsed.push(Stop { at: position, color });
        }
        if parsed.first().is_some_and(|stop| stop.at != 0.0) || parsed.last().is_some_and(|stop| stop.at != 1.0) {
            return Err(format!("{at}.stops must start at 0 and end at 1"));
        }
        if parsed.windows(2).any(|pair| pair[0].at >= pair[1].at) {
            return Err(format!("{at}.stops must increase from 0 to 1"));
        }
        Ok(Self::Gradient(Gradient { angle, stops: parsed }))
    }

    fn value(&self) -> Value {
        match self {
            Self::Solid(color) => json!(color.hex()),
            Self::Gradient(gradient) => json!({
                "angle": f32_value(gradient.angle),
                "stops": gradient.stops.iter().map(|stop| json!({ "at": f32_value(stop.at), "color": stop.color.hex() })).collect::<Vec<_>>(),
            }),
        }
    }

    fn css(&self) -> Option<String> {
        let Self::Gradient(gradient) = self else { return None };
        let stops = gradient
            .stops
            .iter()
            .map(|stop| format!("{} {}%", stop.color.hex(), num(stop.at * 100.0)))
            .collect::<Vec<_>>()
            .join(", ");
        Some(format!("linear-gradient({}deg, {stops})", num(gradient.angle)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keyframe {
    pub frame: u32,
    pub value: f32,
    pub easing: Easing,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keyframes {
    pub x: Vec<Keyframe>,
    pub y: Vec<Keyframe>,
    pub scale: Vec<Keyframe>,
    pub rotation: Vec<Keyframe>,
    pub opacity: Vec<Keyframe>,
}

impl Keyframes {
    fn of(&self, property: &str) -> &[Keyframe] {
        match property {
            "x" => &self.x,
            "y" => &self.y,
            "scale" => &self.scale,
            "rotation" => &self.rotation,
            _ => &self.opacity,
        }
    }

    fn beyond(&self, duration: u32) -> Option<(&'static str, usize)> {
        [
            ("x", &self.x),
            ("y", &self.y),
            ("scale", &self.scale),
            ("rotation", &self.rotation),
            ("opacity", &self.opacity),
        ]
        .into_iter()
        .find_map(|(name, frames)| {
            frames.iter().position(|keyframe| keyframe.frame >= duration).map(|index| (name, index))
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transition {
    pub kind: TransitionKind,
    pub duration: u32,
    pub easing: Easing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub color: Color,
    pub x: f32,
    pub y: f32,
    pub blur: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    pub text: String,
    pub font_family: String,
    pub font_size: f32,
    pub font_weight: u16,
    pub letter_spacing: f32,
    pub line_height: f32,
    pub align: Align,
    pub color: Color,
    pub style: FontStyle,
    pub transform: TextTransform,
    pub decoration: Decoration,
    pub max_width: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoxStyle {
    pub fill: Option<Fill>,
    pub stroke: Option<Color>,
    pub stroke_width: f32,
    pub radius: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marker {
    pub frame: u32,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub from: u32,
    pub duration: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub rotation: f32,
    pub opacity: f32,
    pub scale: f32,
    pub blend: BlendMode,
    pub blur: f32,
    pub backdrop_blur: f32,
    pub src: Option<String>,
    pub fit: Fit,
    pub star_points: u32,
    pub star_inner: f32,
    pub head_length: f32,
    pub head_angle: f32,
    pub text: Option<TextStyle>,
    pub box_style: Option<BoxStyle>,
    pub shape: Option<Shape>,
    pub padding: Option<f32>,
    pub shadow: Option<Shadow>,
    pub keyframes: Keyframes,
    pub transition_in: Option<Transition>,
    pub transition_out: Option<Transition>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditDocument {
    pub layers: Vec<Layer>,
    pub markers: Vec<Marker>,
}

fn object<'a>(value: &'a Value, at: &str) -> Result<&'a Map<String, Value>, String> {
    value.as_object().ok_or_else(|| format!("{at} must be a JSON object"))
}

fn number(value: &Value, at: &str) -> Result<f32, String> {
    let raw = value.as_f64().ok_or_else(|| format!("{at} must be a number"))?;
    let number = raw as f32;
    if !raw.is_finite() || !number.is_finite() {
        return Err(format!("{at} must be a finite number"));
    }
    Ok(number)
}

fn ranged(value: &Value, at: &str, min: f32, max: f32) -> Result<f32, String> {
    let number = number(value, at)?;
    if number < min || number > max {
        return Err(format!("{at} must be between {min} and {max}, got {number}"));
    }
    Ok(number)
}

fn positive(value: &Value, at: &str) -> Result<f32, String> {
    let number = number(value, at)?;
    if number <= 0.0 {
        return Err(format!("{at} must be above 0, got {number}"));
    }
    Ok(number)
}

fn unsigned(value: &Value, at: &str) -> Result<u32, String> {
    value
        .as_u64()
        .filter(|value| *value <= u64::from(u32::MAX))
        .map(|value| value as u32)
        .ok_or_else(|| format!("{at} must be a whole number"))
}

fn frames_value(value: &Value, at: &str) -> Result<u32, String> {
    let frames = unsigned(value, at)?;
    if frames > MAX_FRAMES {
        return Err(format!("{at} must be at most {MAX_FRAMES}, got {frames}"));
    }
    Ok(frames)
}

fn boolean(value: &Value, at: &str) -> Result<bool, String> {
    value.as_bool().ok_or_else(|| format!("{at} must be true or false"))
}

fn text(value: &Value, at: &str, min: usize, max: usize) -> Result<String, String> {
    let text = value.as_str().ok_or_else(|| format!("{at} must be a string"))?;
    let length = text.chars().count();
    if !(min..=max).contains(&length) {
        return Err(format!("{at} must be {min} to {max} characters, got {length}"));
    }
    Ok(text.to_owned())
}

fn printable(value: &Value, at: &str, max: usize) -> Result<String, String> {
    let text = text(value, at, 1, max)?;
    if text.chars().any(char::is_control) {
        return Err(format!("{at} must hold printable characters only"));
    }
    Ok(text)
}

fn color_value(value: &Value, at: &str) -> Result<Color, String> {
    let text = value.as_str().ok_or_else(|| format!("{at} must be a color"))?;
    Color::parse(text).ok_or_else(|| format!("{at} must be #RRGGBB or #RRGGBBAA, got {text:?}"))
}

fn enum_value<T>(value: &Value, at: &str, parse: fn(&str) -> Option<T>, names: &str) -> Result<T, String> {
    let text = value.as_str().ok_or_else(|| format!("{at} must be one of {names}"))?;
    parse(text).ok_or_else(|| format!("{at} must be one of {names}, got {text:?}"))
}

fn no_unknown(object: &Map<String, Value>, allowed: &[&str], at: &str) -> Result<(), String> {
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("{at}.{key} is not a studio document field"));
        }
    }
    Ok(())
}

fn f32_value(number: f32) -> Value {
    let shortest = format!("{}", if number == 0.0 { 0.0 } else { number });
    let value: f64 = shortest.parse().unwrap_or(0.0);
    if value.fract() == 0.0 && value.abs() < 9.0e15 { json!(value as i64) } else { json!(value) }
}

pub fn ease(easing: Easing, p: f32) -> f32 {
    match easing {
        Easing::Linear => p,
        Easing::EaseIn => p * p * p,
        Easing::EaseOut => 1.0 - (1.0 - p).powi(3),
        Easing::EaseInOut => {
            if p < 0.5 {
                4.0 * p * p * p
            } else {
                1.0 - (-2.0 * p + 2.0).powi(3) / 2.0
            }
        }
        Easing::Spring => 1.0 - (-6.0 * p).exp() * (2.5 * std::f32::consts::PI * p).cos(),
    }
}

pub fn sample(keyframes: &[Keyframe], frame: u32, fallback: f32) -> f32 {
    let Some(first) = keyframes.first() else {
        return fallback;
    };
    let Some(last) = keyframes.last() else {
        return fallback;
    };
    if frame <= first.frame {
        return first.value;
    }
    if frame >= last.frame {
        return last.value;
    }
    let index = keyframes.partition_point(|keyframe| keyframe.frame <= frame) - 1;
    let (from, to) = (&keyframes[index], &keyframes[index + 1]);
    let p = (frame - from.frame) as f32 / (to.frame - from.frame) as f32;
    from.value + (to.value - from.value) * ease(from.easing, p)
}

pub fn transition_progress(transition: &Transition, local: u32, duration: u32, out: bool) -> Option<f32> {
    let window = transition.duration.min(duration);
    let start = if out { duration - window } else { 0 };
    if local < start || local - start >= window {
        return None;
    }
    let q = (local - start) as f32 / window as f32;
    Some(if out { 1.0 - ease(transition.easing, q) } else { ease(transition.easing, q) })
}

pub fn valid_layer_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

pub fn parse_hide(query: &str) -> Option<Vec<String>> {
    let Some(list) = query_value(query, "hide") else { return Some(Vec::new()) };
    if list.is_empty() {
        return Some(Vec::new());
    }
    let mut ids: Vec<String> = list.split(',').map(str::to_owned).collect();
    if ids.len() > MAX_HIDDEN || ids.iter().any(|id| !valid_layer_id(id)) {
        return None;
    }
    ids.sort();
    ids.dedup();
    Some(ids)
}

fn query_value<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query.split('&').find_map(|pair| pair.split_once('=').filter(|(key, _)| *key == name).map(|(_, value)| value))
}

pub fn fonts() -> Vec<&'static str> {
    let mut families = FAMILIES.to_vec();
    families.sort_unstable();
    families
}

pub fn bundled_font(family: &str) -> Option<&'static [u8]> {
    BUNDLED_FONTS.iter().find(|(name, _)| *name == family).map(|(_, bytes)| *bytes)
}

impl Marker {
    fn from_value(value: &Value, at: &str) -> Result<Self, String> {
        let fields = object(value, at)?;
        no_unknown(fields, &["frame", "label"], at)?;
        let frame = frames_value(
            fields.get("frame").ok_or_else(|| format!("{at}.frame is required"))?,
            &format!("{at}.frame"),
        )?;
        let label = match fields.get("label") {
            None | Some(Value::Null) => String::new(),
            Some(value) => {
                let label = text(value, &format!("{at}.label"), 0, MAX_MARKER_LABEL)?;
                if label.chars().any(char::is_control) {
                    return Err(format!("{at}.label must hold no control characters"));
                }
                label
            }
        };
        Ok(Self { frame, label })
    }

    fn to_value(&self) -> Value {
        json!({ "frame": self.frame, "label": self.label })
    }
}

fn parse_markers(value: &Value, at: &str) -> Result<Vec<Marker>, String> {
    let list = value.as_array().ok_or_else(|| format!("{at} must be an array of markers"))?;
    if list.len() > MAX_LAYERS {
        return Err(format!("{at} holds more than {MAX_LAYERS} markers"));
    }
    let mut markers = Vec::with_capacity(list.len());
    for (index, value) in list.iter().enumerate() {
        markers.push(Marker::from_value(value, &format!("{at}[{index}]"))?);
    }
    markers.sort_by_key(|marker| marker.frame);
    if let Some(pair) = markers.windows(2).position(|pair| pair[0].frame == pair[1].frame) {
        return Err(format!("{at}[{}] is on the frame of {at}[{}]", pair + 1, pair));
    }
    Ok(markers)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Clip {
    Wipe(f32),
    Iris(f32),
}

impl Clip {
    fn is_empty(self) -> bool {
        matches!(self, Clip::Wipe(0.0) | Clip::Iris(0.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub rotation: f32,
    pub scale: f32,
    pub opacity: f32,
    pub blur: f32,
    pub clips: [Option<Clip>; 2],
}

fn is_image_name(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| IMAGE_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str()))
}

fn project_relative_path(value: &Value, at: &str) -> Result<String, String> {
    let path = printable(value, at, MAX_IMAGE_SRC)?;
    let invalid = || {
        format!("{at} must be a project-relative POSIX path to a png, jpg, jpeg, webp, gif or bmp file, got {path:?}")
    };
    if path.starts_with('/') || path.contains(['\\', ':']) {
        return Err(invalid());
    }
    let segments: Vec<&str> = path.split('/').collect();
    if segments.iter().any(|segment| segment.is_empty() || *segment == ".." || *segment == ".") {
        return Err(invalid());
    }
    if !is_image_name(&path) {
        return Err(invalid());
    }
    Ok(path)
}

impl Layer {
    fn with_kind(kind: Kind, fps: f64) -> Self {
        let text = kind.has_text().then(|| TextStyle {
            text: if kind == Kind::Badge { "Badge" } else { "Text" }.to_owned(),
            font_family: "Inter".to_owned(),
            font_size: if kind == Kind::Text { 48.0 } else { 20.0 },
            font_weight: if kind == Kind::Text { 700 } else { 600 },
            letter_spacing: 0.0,
            line_height: 1.2,
            align: if kind == Kind::Text { Align::Left } else { Align::Center },
            color: if kind == Kind::Text { Color(0xffffffff) } else { Color(0x0b0d11ff) },
            style: FontStyle::Normal,
            transform: TextTransform::None,
            decoration: Decoration::None,
            max_width: None,
        });
        let box_style = kind.has_box().then(|| BoxStyle {
            fill: matches!(kind, Kind::Shape | Kind::Badge)
                .then(|| Fill::Solid(if kind == Kind::Badge { Color(0xffffffff) } else { Color(0x86aaffff) })),
            stroke: None,
            stroke_width: 0.0,
            radius: Some(if kind == Kind::Badge { 8.0 } else { 12.0 }),
        });
        Self {
            id: String::new(),
            kind,
            name: match kind {
                Kind::Text => "Text",
                Kind::Shape => "Shape",
                Kind::Badge => "Badge",
                Kind::Image => "Image",
            }
            .to_owned(),
            visible: true,
            locked: false,
            from: 0,
            duration: (fps.round() as u32).max(1),
            x: 0.0,
            y: 0.0,
            width: match kind {
                Kind::Text => 320.0,
                Kind::Shape => 240.0,
                Kind::Badge => 360.0,
                Kind::Image => 240.0,
            },
            height: match kind {
                Kind::Text => 80.0,
                Kind::Shape | Kind::Image => 240.0,
                Kind::Badge => 56.0,
            },
            rotation: 0.0,
            opacity: 1.0,
            scale: 1.0,
            blend: BlendMode::Normal,
            blur: 0.0,
            backdrop_blur: 0.0,
            src: None,
            fit: Fit::Fill,
            star_points: DEFAULT_STAR_POINTS,
            star_inner: DEFAULT_STAR_INNER,
            head_length: DEFAULT_HEAD_LENGTH,
            head_angle: DEFAULT_HEAD_ANGLE,
            text,
            box_style,
            shape: (kind == Kind::Shape).then_some(Shape::Rect),
            padding: (kind == Kind::Badge).then_some(16.0),
            shadow: None,
            keyframes: Keyframes::default(),
            transition_in: None,
            transition_out: None,
        }
    }

    fn from_value(value: &Value, at: &str, fps: f64) -> Result<Self, String> {
        let fields = object(value, at)?;
        let kind = match fields.get("kind") {
            Some(Value::String(text)) => Kind::parse(text)
                .ok_or_else(|| format!("{at}.kind must be text, shape, badge or image, got {text:?}"))?,
            _ => return Err(format!("{at}.kind must be text, shape, badge or image")),
        };
        let mut layer = Self::with_kind(kind, fps);
        let mut keyframes = None;
        let mut transitions = [None, None];
        let mut radius = None;
        let mut fill = None;
        let styled = |kind: Kind| matches!(kind, Kind::Text | Kind::Badge);
        let boxed = |kind: Kind| matches!(kind, Kind::Shape | Kind::Badge);
        for (key, value) in fields {
            let field = format!("{at}.{key}");
            match (key.as_str(), kind) {
                ("kind", _) => {}
                ("id", _) => {
                    layer.id = text(value, &field, 1, 64)?;
                    if !valid_layer_id(&layer.id) {
                        return Err(format!("{field} may use letters, digits, _ and - only, got {:?}", layer.id));
                    }
                }
                ("name", _) => layer.name = text(value, &field, 1, 80)?,
                ("visible", _) => layer.visible = boolean(value, &field)?,
                ("locked", _) => layer.locked = boolean(value, &field)?,
                ("from", _) => layer.from = frames_value(value, &field)?,
                ("duration", _) => {
                    layer.duration = frames_value(value, &field)?;
                    if layer.duration < 1 {
                        return Err(format!("{field} must be at least 1"));
                    }
                }
                ("x", _) => layer.x = ranged(value, &field, -MAX_COORDINATE, MAX_COORDINATE)?,
                ("y", _) => layer.y = ranged(value, &field, -MAX_COORDINATE, MAX_COORDINATE)?,
                ("width", _) => layer.width = positive(value, &field)?,
                ("height", _) => layer.height = positive(value, &field)?,
                ("rotation", _) => layer.rotation = ranged(value, &field, -MAX_ROTATION, MAX_ROTATION)?,
                ("opacity", _) => layer.opacity = ranged(value, &field, 0.0, 1.0)?,
                ("scale", _) => layer.scale = ranged(value, &field, 0.01, 100.0)?,
                ("blend", _) => {
                    layer.blend = enum_value(value, &field, BlendMode::parse, "a CSS mix-blend-mode name")?;
                }
                ("blur", _) => layer.blur = ranged(value, &field, 0.0, 100.0)?,
                ("backdropBlur", _) if boxed(kind) => layer.backdrop_blur = ranged(value, &field, 0.0, 100.0)?,
                ("src", Kind::Image) => layer.src = Some(project_relative_path(value, &field)?),
                ("fit", Kind::Image) => {
                    layer.fit = enum_value(value, &field, Fit::parse, "fill, cover, contain, none or scale-down")?
                }
                ("starPoints", Kind::Shape) => {
                    layer.star_points = unsigned(value, &field)?;
                    if !(3..=24).contains(&layer.star_points) {
                        return Err(format!("{field} must be 3 to 24, got {}", layer.star_points));
                    }
                }
                ("starInner", Kind::Shape) => layer.star_inner = ranged(value, &field, 0.05, 0.95)?,
                ("headLength", Kind::Shape) => layer.head_length = ranged(value, &field, 4.0, 120.0)?,
                ("headAngle", Kind::Shape) => layer.head_angle = ranged(value, &field, 5.0, 80.0)?,
                ("text", _) if styled(kind) => {
                    layer.text.as_mut().expect("a text-bearing kind").text = text(value, &field, 0, 4000)?
                }
                ("fontFamily", _) if styled(kind) => {
                    let family = printable(value, &field, 40)?;
                    layer.text.as_mut().expect("a text-bearing kind").font_family = family;
                }
                ("fontStyle", _) if styled(kind) => {
                    layer.text.as_mut().expect("a text-bearing kind").style =
                        enum_value(value, &field, FontStyle::parse, "normal or italic")?
                }
                ("textTransform", _) if styled(kind) => {
                    layer.text.as_mut().expect("a text-bearing kind").transform =
                        enum_value(value, &field, parse_transform, "none, uppercase, lowercase or capitalize")?
                }
                ("textDecoration", _) if styled(kind) => {
                    layer.text.as_mut().expect("a text-bearing kind").decoration =
                        enum_value(value, &field, Decoration::parse, "none, underline or line-through")?
                }
                ("maxWidth", _) if styled(kind) => {
                    layer.text.as_mut().expect("a text-bearing kind").max_width =
                        Some(ranged(value, &field, 1.0, 100_000.0)?)
                }
                ("fontSize", _) if styled(kind) => {
                    layer.text.as_mut().expect("a text-bearing kind").font_size = ranged(value, &field, 1.0, 2000.0)?
                }
                ("fontWeight", _) if styled(kind) => {
                    let weight = unsigned(value, &field)?;
                    if !(100..=900).contains(&weight) || weight % 100 != 0 {
                        return Err(format!("{field} must be 100 to 900 in steps of 100, got {weight}"));
                    }
                    layer.text.as_mut().expect("a text-bearing kind").font_weight = weight as u16;
                }
                ("letterSpacing", _) if styled(kind) => {
                    layer.text.as_mut().expect("a text-bearing kind").letter_spacing =
                        ranged(value, &field, -20.0, 40.0)?
                }
                ("lineHeight", _) if styled(kind) => {
                    layer.text.as_mut().expect("a text-bearing kind").line_height = ranged(value, &field, 0.5, 3.0)?
                }
                ("align", _) if styled(kind) => {
                    layer.text.as_mut().expect("a text-bearing kind").align =
                        enum_value(value, &field, Align::parse, "left, center or right")?
                }
                ("color", _) if styled(kind) => {
                    layer.text.as_mut().expect("a text-bearing kind").color = color_value(value, &field)?
                }
                ("fill", _) if boxed(kind) => {
                    fill = Some(if value.is_null() { None } else { Some(Fill::parse(value, &field)?) });
                }
                ("stroke", _) if kind.has_box() => {
                    layer.box_style.as_mut().expect("a box-bearing kind").stroke =
                        if value.is_null() { None } else { Some(color_value(value, &field)?) }
                }
                ("strokeWidth", _) if kind.has_box() => {
                    layer.box_style.as_mut().expect("a box-bearing kind").stroke_width =
                        ranged(value, &field, 0.0, 200.0)?
                }
                ("radius", _) if kind.has_box() => {
                    radius = Some(if value.is_null() { 0.0 } else { ranged(value, &field, 0.0, 400.0)? });
                }
                ("shape", Kind::Shape) => {
                    layer.shape =
                        Some(enum_value(value, &field, Shape::parse, "rect, ellipse, triangle, star, line or arrow")?)
                }
                ("padding", Kind::Badge) => {
                    layer.padding = Some(if value.is_null() { 0.0 } else { ranged(value, &field, 0.0, 400.0)? });
                }
                ("shadow", _) => {
                    layer.shadow = parse_shadow(value, &field)?;
                    if let Some(shadow) = layer.shadow
                        && !(0.0..=200.0).contains(&shadow.blur)
                    {
                        return Err(format!("{field}.blur must be between 0 and 200, got {}", shadow.blur));
                    }
                }
                ("keyframes", _) => keyframes = Some(parse_keyframes(value, &field)?),
                ("transitionIn", _) => transitions[0] = parse_transition(value, &field)?,
                ("transitionOut", _) => transitions[1] = parse_transition(value, &field)?,
                (
                    "text" | "fontFamily" | "fontSize" | "fontWeight" | "letterSpacing" | "lineHeight" | "align"
                    | "color" | "fill" | "stroke" | "strokeWidth" | "radius" | "shape" | "padding" | "src" | "fit"
                    | "starPoints" | "starInner" | "headLength" | "headAngle" | "fontStyle" | "textTransform"
                    | "textDecoration" | "maxWidth" | "backdropBlur",
                    _,
                ) => {}
                _ => return Err(format!("{field} is not a layer field")),
            }
        }
        if layer.id.is_empty() {
            return Err(format!("{at}.id is required"));
        }
        if kind == Kind::Image && layer.src.is_none() {
            return Err(format!("{at}.src is required on an image layer"));
        }
        let [transition_in, transition_out] = transitions;
        layer.transition_in = transition_in;
        layer.transition_out = transition_out;
        layer.keyframes = keyframes.unwrap_or_default();
        if let Some((property, index)) = layer.keyframes.beyond(layer.duration) {
            return Err(format!("{at}.keyframes.{property}[{index}].frame is beyond the layer's duration"));
        }
        let rounds = kind.rounds_box() || layer.shape == Some(Shape::Rect);
        let gradient = matches!(fill, Some(Some(Fill::Gradient(_))));
        if gradient && !rounds {
            return Err(format!("{at}.fill gradients are for rect and badge"));
        }
        if let Some(style) = layer.box_style.as_mut() {
            if let Some(fill) = fill {
                style.fill = fill;
            }
            style.radius = if rounds { radius.or(style.radius) } else { None };
        }
        if !rounds {
            layer.backdrop_blur = 0.0;
        }
        Ok(layer)
    }

    pub fn to_value(&self) -> Value {
        let mut layer = json!({
            "id": self.id,
            "kind": self.kind.name(),
            "name": self.name,
            "visible": self.visible,
            "locked": self.locked,
            "from": self.from,
            "duration": self.duration,
            "x": f32_value(self.x),
            "y": f32_value(self.y),
            "width": f32_value(self.width),
            "height": f32_value(self.height),
            "rotation": f32_value(self.rotation),
            "opacity": f32_value(self.opacity),
            "scale": f32_value(self.scale),
            "shadow": match self.shadow {
                Some(shadow) => json!({
                    "color": shadow.color.hex(),
                    "x": f32_value(shadow.x),
                    "y": f32_value(shadow.y),
                    "blur": f32_value(shadow.blur),
                }),
                None => Value::Null,
            },
            "keyframes": keyframes_value(&self.keyframes),
            "transitionIn": self.transition_in.map_or(Value::Null, transition_value),
            "transitionOut": self.transition_out.map_or(Value::Null, transition_value),
        });
        if self.blend != BlendMode::Normal {
            layer["blend"] = json!(self.blend.name());
        }
        if self.blur > 0.0 {
            layer["blur"] = f32_value(self.blur);
        }
        if self.backdrop_blur > 0.0 {
            layer["backdropBlur"] = f32_value(self.backdrop_blur);
        }
        if let Some(text) = &self.text {
            layer["text"] = json!(text.text);
            layer["fontFamily"] = json!(text.font_family);
            layer["fontSize"] = f32_value(text.font_size);
            layer["fontWeight"] = json!(text.font_weight);
            layer["letterSpacing"] = f32_value(text.letter_spacing);
            layer["lineHeight"] = f32_value(text.line_height);
            layer["align"] = json!(text.align.name());
            layer["color"] = json!(text.color.hex());
            if text.style != FontStyle::Normal {
                layer["fontStyle"] = json!(text.style.name());
            }
            if text.transform != TextTransform::None {
                layer["textTransform"] = json!(transform_name(text.transform));
            }
            if text.decoration != Decoration::None {
                layer["textDecoration"] = json!(text.decoration.name());
            }
            if let Some(max_width) = text.max_width {
                layer["maxWidth"] = f32_value(max_width);
            }
        }
        if let Some(style) = &self.box_style {
            layer["fill"] = style.fill.as_ref().map_or(Value::Null, Fill::value);
            layer["stroke"] = style.stroke.map_or(Value::Null, |color| json!(color.hex()));
            layer["strokeWidth"] = f32_value(style.stroke_width);
            if let Some(radius) = style.radius {
                layer["radius"] = f32_value(radius);
            }
        }
        if let Some(shape) = self.shape {
            layer["shape"] = json!(shape.name());
            match shape {
                Shape::Star => {
                    layer["starPoints"] = json!(self.star_points);
                    layer["starInner"] = f32_value(self.star_inner);
                }
                Shape::Arrow => {
                    layer["headLength"] = f32_value(self.head_length);
                    layer["headAngle"] = f32_value(self.head_angle);
                }
                _ => {}
            }
        }
        if let Some(padding) = self.padding {
            layer["padding"] = f32_value(padding);
        }
        if let Some(src) = &self.src {
            layer["src"] = json!(src);
            layer["fit"] = json!(self.fit.name());
        }
        layer
    }

    pub fn radius(&self, width: f32, height: f32) -> f32 {
        self.box_style
            .as_ref()
            .and_then(|style| style.radius)
            .map_or(0.0, |radius| radius.min(width / 2.0).min(height / 2.0))
    }

    fn line(&self) -> (Color, f32) {
        let style = self.box_style.as_ref().expect("a shape box");
        let color = style.stroke.or(style.fill.as_ref().and_then(Fill::solid)).unwrap_or(Color(LINE_COLOR));
        let width = if style.stroke.is_some() && style.stroke_width > 0.0 { style.stroke_width } else { LINE_WIDTH };
        (color, width)
    }

    fn border(&self) -> Option<(Color, f32)> {
        let style = self.box_style.as_ref()?;
        let color = style.stroke.filter(|_| style.stroke_width > 0.0)?;
        Some((color, style.stroke_width))
    }
}

impl Fill {
    fn solid(&self) -> Option<Color> {
        match self {
            Self::Solid(color) => Some(*color),
            Self::Gradient(_) => None,
        }
    }
}

fn parse_transform(text: &str) -> Option<TextTransform> {
    match text {
        "none" => Some(TextTransform::None),
        "uppercase" => Some(TextTransform::Uppercase),
        "lowercase" => Some(TextTransform::Lowercase),
        "capitalize" => Some(TextTransform::Capitalize),
        _ => None,
    }
}

fn transform_name(transform: TextTransform) -> &'static str {
    match transform {
        TextTransform::None => "none",
        TextTransform::Uppercase => "uppercase",
        TextTransform::Lowercase => "lowercase",
        TextTransform::Capitalize => "capitalize",
    }
}

fn parse_shadow(value: &Value, at: &str) -> Result<Option<Shadow>, String> {
    if value.is_null() {
        return Ok(None);
    }
    let fields = object(value, at)?;
    no_unknown(fields, &["color", "x", "y", "blur"], at)?;
    let coordinate = |name: &str| -> Result<f32, String> {
        match fields.get(name) {
            None | Some(Value::Null) => Ok(0.0),
            Some(value) => ranged(value, &format!("{at}.{name}"), -MAX_COORDINATE, MAX_COORDINATE),
        }
    };
    Ok(Some(Shadow {
        color: color_value(
            fields.get("color").ok_or_else(|| format!("{at}.color is required"))?,
            &format!("{at}.color"),
        )?,
        x: coordinate("x")?,
        y: coordinate("y")?,
        blur: coordinate("blur")?,
    }))
}

fn parse_keyframes(value: &Value, at: &str) -> Result<Keyframes, String> {
    let fields = object(value, at)?;
    let mut out = Keyframes::default();
    for (key, value) in fields {
        let field = format!("{at}.{key}");
        if !matches!(key.as_str(), "x" | "y" | "scale" | "rotation" | "opacity") {
            return Err(format!("{field} is not a keyframed property"));
        }
        let list = value.as_array().ok_or_else(|| format!("{field} must be an array of keyframes"))?;
        if list.is_empty() || list.len() > MAX_KEYFRAMES {
            return Err(format!("{field} must hold 1 to {MAX_KEYFRAMES} keyframes, got {}", list.len()));
        }
        let mut keyframes = Vec::with_capacity(list.len());
        for (index, value) in list.iter().enumerate() {
            let at = format!("{field}[{index}]");
            let fields = object(value, &at)?;
            no_unknown(fields, &["frame", "value", "easing"], &at)?;
            let frame = frames_value(
                fields.get("frame").ok_or_else(|| format!("{at}.frame is required"))?,
                &format!("{at}.frame"),
            )?;
            let value =
                number(fields.get("value").ok_or_else(|| format!("{at}.value is required"))?, &format!("{at}.value"))?;
            let easing = match fields.get("easing") {
                None | Some(Value::Null) => Easing::Linear,
                Some(value) => enum_value(value, &format!("{at}.easing"), Easing::parse, EASING_NAMES)?,
            };
            keyframes.push(Keyframe { frame, value, easing });
        }
        keyframes.sort_by_key(|keyframe| keyframe.frame);
        if keyframes.windows(2).any(|pair| pair[0].frame == pair[1].frame) {
            return Err(format!("{field} holds two keyframes at one frame"));
        }
        if key == "opacity" && keyframes.iter().any(|keyframe| !(0.0..=1.0).contains(&keyframe.value)) {
            return Err(format!("{field} values must be between 0 and 1"));
        }
        if key == "scale" && keyframes.iter().any(|keyframe| !(0.01..=100.0).contains(&keyframe.value)) {
            return Err(format!("{field} values must be between 0.01 and 100"));
        }
        match key.as_str() {
            "x" => out.x = keyframes,
            "y" => out.y = keyframes,
            "scale" => out.scale = keyframes,
            "rotation" => out.rotation = keyframes,
            _ => out.opacity = keyframes,
        }
    }
    Ok(out)
}

fn parse_transition(value: &Value, at: &str) -> Result<Option<Transition>, String> {
    if value.is_null() {
        return Ok(None);
    }
    let fields = object(value, at)?;
    no_unknown(fields, &["kind", "duration", "easing"], at)?;
    let kind = enum_value(
        fields.get("kind").ok_or_else(|| format!("{at}.kind is required"))?,
        &format!("{at}.kind"),
        TransitionKind::parse,
        "fade, slideUp, slideDown, slideLeft, slideRight, scalePop, blur, wipe or circleIris",
    )?;
    let duration = match fields.get("duration") {
        None | Some(Value::Null) => DEFAULT_TRANSITION,
        Some(value) => {
            let duration = unsigned(value, &format!("{at}.duration"))?;
            if !(1..=MAX_TRANSITION).contains(&duration) {
                return Err(format!("{at}.duration must be 1 to {MAX_TRANSITION} frames, got {duration}"));
            }
            duration
        }
    };
    let easing = match fields.get("easing") {
        None | Some(Value::Null) => Easing::EaseOut,
        Some(value) => enum_value(value, &format!("{at}.easing"), Easing::parse, EASING_NAMES)?,
    };
    Ok(Some(Transition { kind, duration, easing }))
}

fn keyframes_value(keyframes: &Keyframes) -> Value {
    let list = |frames: &[Keyframe]| -> Value {
        frames
            .iter()
            .map(|keyframe| json!({ "frame": keyframe.frame, "value": f32_value(keyframe.value), "easing": keyframe.easing.name() }))
            .collect()
    };
    let mut out = Map::new();
    for (name, frames) in [
        ("x", &keyframes.x),
        ("y", &keyframes.y),
        ("scale", &keyframes.scale),
        ("rotation", &keyframes.rotation),
        ("opacity", &keyframes.opacity),
    ] {
        if !frames.is_empty() {
            out.insert(name.to_owned(), list(frames));
        }
    }
    Value::Object(out)
}

fn transition_value(transition: Transition) -> Value {
    json!({ "kind": transition.kind.name(), "duration": transition.duration, "easing": transition.easing.name() })
}

pub struct CachedImage {
    pub bytes: Arc<[u8]>,
    pub size: Option<(u32, u32)>,
    pub stamp: String,
}

#[derive(Default)]
struct ImageFiles {
    root: Option<PathBuf>,
    files: BTreeMap<String, Arc<CachedImage>>,
}

pub struct ImageCache(Mutex<ImageFiles>);

impl Default for ImageCache {
    fn default() -> Self {
        Self::new(Path::new("."))
    }
}

impl ImageCache {
    pub fn new(root: impl AsRef<Path>) -> Self {
        let root = std::fs::canonicalize(root.as_ref()).unwrap_or_else(|_| root.as_ref().to_path_buf());
        Self(Mutex::new(ImageFiles { root: Some(root), files: BTreeMap::new() }))
    }

    pub fn load(&self, src: &str) -> Result<Arc<CachedImage>, String> {
        let mut files = lock(&self.0);
        let (path, stamp) = locate(&files.root, src)?;
        if let Some(cached) = files.files.get(src).filter(|cached| cached.stamp == stamp) {
            return Ok(cached.clone());
        }
        let bytes = std::fs::read(&path).map_err(|error| format!("{src}: {error}"))?;
        let size = image_size(&bytes).map(|size| (size.width.0.max(0) as u32, size.height.0.max(0) as u32));
        let image = Arc::new(CachedImage { bytes: bytes.into(), size, stamp });
        files.files.insert(src.to_owned(), image.clone());
        Ok(image)
    }

    pub fn exists(&self, src: &str) -> Result<(), String> {
        locate(&lock(&self.0).root, src).map(|_| ())
    }
}

fn locate(root: &Option<PathBuf>, src: &str) -> Result<(PathBuf, String), String> {
    if !is_image_name(src) {
        return Err(format!("{src} is not a png, jpg, jpeg, webp, gif or bmp file"));
    }
    let root = root.clone().unwrap_or_else(|| PathBuf::from("."));
    let path = root.join(src);
    let metadata = std::fs::metadata(&path).map_err(|error| format!("{src}: {error}"))?;
    if !metadata.file_type().is_file() {
        return Err(format!("{src} is not a regular file"));
    }
    if metadata.len() > MAX_IMAGE_BYTES {
        return Err(format!("{src} is larger than {} MiB", MAX_IMAGE_BYTES / (1024 * 1024)));
    }
    let real = std::fs::canonicalize(&path).map_err(|error| format!("{src}: {error}"))?;
    if !real.starts_with(&root) {
        return Err(format!("{src} leads outside the project"));
    }
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos());
    Ok((path, format!("{modified}:{}", metadata.len())))
}

pub struct MissingImage {
    pub id: String,
    pub message: String,
}

pub fn missing_images(document: &EditDocument, images: &ImageCache) -> Vec<MissingImage> {
    document
        .layers
        .iter()
        .enumerate()
        .filter_map(|(index, layer)| {
            if layer.kind != Kind::Image {
                return None;
            }
            let src = layer.src.as_deref().expect("an image source");
            images.exists(src).err().map(|error| MissingImage {
                id: layer.id.clone(),
                message: format!("layers[{index}].src names no image in the project: {error}"),
            })
        })
        .collect()
}

pub fn check_images(document: &EditDocument, root: &Path) -> Result<(), String> {
    missing_images(document, &ImageCache::new(root)).into_iter().next().map_or(Ok(()), |missing| Err(missing.message))
}

pub fn project_root(entry: &Path) -> PathBuf {
    let directory = if entry.is_dir() {
        entry
    } else {
        entry.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."))
    };
    directory.canonicalize().unwrap_or_else(|_| directory.to_path_buf())
}

impl EditDocument {
    pub fn from_value(value: &Value, fps: f64) -> Result<Self, String> {
        let fields = object(value, "document")?;
        no_unknown(fields, &["layers", "markers"], "document")?;
        let layers = match fields.get("layers") {
            None | Some(Value::Null) => &[][..],
            Some(value) => value.as_array().ok_or("document.layers must be an array")?,
        };
        if layers.len() > MAX_LAYERS {
            return Err(format!("document.layers holds more than {MAX_LAYERS} layers"));
        }
        let mut ids = Vec::with_capacity(layers.len());
        let mut parsed = Vec::with_capacity(layers.len());
        for (index, value) in layers.iter().enumerate() {
            let layer = Layer::from_value(value, &format!("layers[{index}]"), fps)?;
            if ids.contains(&layer.id) {
                return Err(format!("layers[{index}].id {:?} is used by an earlier layer", layer.id));
            }
            ids.push(layer.id.clone());
            parsed.push(layer);
        }
        let markers = match fields.get("markers") {
            None | Some(Value::Null) => Vec::new(),
            Some(value) => parse_markers(value, "document.markers")?,
        };
        Ok(Self { layers: parsed, markers })
    }

    pub fn from_json(text: &str, fps: f64) -> Result<Self, String> {
        if text.len() > MAX_DOCUMENT_BYTES {
            return Err(format!("the document is larger than {MAX_DOCUMENT_BYTES} bytes"));
        }
        let value: Value = serde_json::from_str(text).map_err(|error| format!("the document is not JSON: {error}"))?;
        Self::from_value(&value, fps)
    }

    pub fn to_value(&self) -> Value {
        let mut document = json!({ "layers": self.layers.iter().map(Layer::to_value).collect::<Vec<_>>() });
        if !self.markers.is_empty() {
            document["markers"] = self.markers.iter().map(Marker::to_value).collect();
        }
        document
    }

    pub fn is_empty(&self) -> bool {
        self.layers.is_empty() && self.markers.is_empty()
    }

    pub fn sidecar_value(compositions: &BTreeMap<String, EditDocument>) -> Value {
        json!({
            "format": SIDECAR_FORMAT,
            "compositions": compositions.iter().map(|(id, document)| (id, document.to_value())).collect::<BTreeMap<_, _>>(),
        })
    }

    pub fn read_sidecar(text: &str, fps_of: impl Fn(&str) -> f64) -> Result<BTreeMap<String, EditDocument>, String> {
        let value: Value = serde_json::from_str(text).map_err(|error| format!("the sidecar is not JSON: {error}"))?;
        let fields = object(&value, "sidecar")?;
        if fields.get("format").and_then(Value::as_u64) != Some(SIDECAR_FORMAT) {
            return Err(format!("the sidecar's format must be {SIDECAR_FORMAT}"));
        }
        let compositions =
            fields.get("compositions").and_then(Value::as_object).ok_or("the sidecar names no compositions")?;
        let mut out = BTreeMap::new();
        for (id, document) in compositions {
            out.insert(
                id.clone(),
                EditDocument::from_value(document, fps_of(id)).map_err(|error| format!("{id}: {error}"))?,
            );
        }
        Ok(out)
    }
}

pub fn sidecar_path(entry: &Path) -> Result<std::path::PathBuf, crate::Error> {
    let entry = crate::bundle::resolve_entry(entry)?;
    let stem = entry.file_stem().and_then(|stem| stem.to_str()).unwrap_or("index");
    Ok(entry.with_file_name(format!("{stem}.studio.json")))
}

pub fn composite(list: &DisplayList, overlay: &DisplayList) -> DisplayList {
    let mut merged = list.clone();
    for item in overlay.items() {
        merged.push(item.clone());
    }
    merged
}

pub(crate) fn stepped_with(stepped: &Stepped, overlay: &DisplayList) -> Stepped {
    Stepped {
        key: stepped.key,
        parts: stepped.parts.iter().map(|(list, weight)| (composite(list, overlay), *weight)).collect(),
        total: stepped.total,
    }
}

pub fn overlay(
    document: &EditDocument,
    frame: u32,
    width: f32,
    height: f32,
    scale: f32,
    engine: &SkiaTextEngine,
    images: &ImageCache,
    hidden: &[String],
) -> Result<DisplayList, String> {
    let mut list = DisplayList::new(DSize::new(width * scale, height * scale), scale, Rgba::TRANSPARENT);
    overlay_each(document, frame, width, height, scale, engine, images, hidden, |_, part| {
        for item in part.items() {
            list.push(item.clone());
        }
    })?;
    Ok(list)
}

pub(crate) fn overlay_each(
    document: &EditDocument,
    frame: u32,
    width: f32,
    height: f32,
    scale: f32,
    engine: &SkiaTextEngine,
    images: &ImageCache,
    hidden: &[String],
    mut visit: impl FnMut(&str, DisplayList),
) -> Result<(), String> {
    for layer in &document.layers {
        if hidden.contains(&layer.id) || empty_text(layer) {
            continue;
        }
        let Some(local) = frame.checked_sub(layer.from).filter(|_| layer.visible) else { continue };
        if local >= layer.duration {
            continue;
        }
        let Some(placed) = place(layer, local, width, height, engine) else { continue };
        let mut list = DisplayList::new(DSize::new(width * scale, height * scale), scale, Rgba::TRANSPARENT);
        paint_layer(&mut list, layer, &placed, scale, engine, images)?;
        visit(&layer.name, list);
    }
    Ok(())
}

fn empty_text(layer: &Layer) -> bool {
    layer.kind.has_text() && layer.text.as_ref().is_none_or(|text| text.text.is_empty())
}

pub fn place(layer: &Layer, local: u32, width: f32, height: f32, engine: &SkiaTextEngine) -> Option<Placed> {
    let x = sample(&layer.keyframes.x, local, layer.x);
    let y = sample(&layer.keyframes.y, local, layer.y);
    let mut scale = sample(&layer.keyframes.scale, local, layer.scale);
    let rotation = sample(&layer.keyframes.rotation, local, layer.rotation);
    let mut opacity = sample(&layer.keyframes.opacity, local, layer.opacity);
    let (mut dx, mut dy, mut blur) = (0.0, 0.0, layer.blur);
    let mut clips = [None, None];
    let (box_width, box_height) = box_size(layer, engine);
    for (transition, out) in [(&layer.transition_in, false), (&layer.transition_out, true)] {
        let Some(transition) = transition else { continue };
        let Some(p) = transition_progress(transition, local, layer.duration, out) else { continue };
        let clip = &mut clips[usize::from(out)];
        match transition.kind {
            TransitionKind::Fade => opacity *= p,
            TransitionKind::SlideUp => {
                dy += (1.0 - p) * (height - y);
                opacity *= (2.0 * p).min(1.0);
            }
            TransitionKind::SlideDown => {
                dy -= (1.0 - p) * (y + box_height);
                opacity *= (2.0 * p).min(1.0);
            }
            TransitionKind::SlideLeft => {
                dx += (1.0 - p) * (width - x);
                opacity *= (2.0 * p).min(1.0);
            }
            TransitionKind::SlideRight => {
                dx -= (1.0 - p) * (x + box_width);
                opacity *= (2.0 * p).min(1.0);
            }
            TransitionKind::ScalePop => {
                let u = p - 1.0;
                scale *= 1.0 + (BACK_TENSION + 1.0) * u * u * u + BACK_TENSION * u * u;
                opacity *= (2.5 * p).min(1.0);
            }
            TransitionKind::Blur => {
                blur += (1.0 - p) * BLUR_SIGMA;
                opacity *= (1.5 * p).min(1.0);
            }
            TransitionKind::Wipe => *clip = Some(Clip::Wipe(p)),
            TransitionKind::CircleIris => *clip = Some(Clip::Iris(p * (box_width / 2.0).hypot(box_height / 2.0))),
        }
    }
    // why: a wipe or iris at p = 0 clips to nothing, so the layer is left out rather than drawn empty.
    if clips.iter().flatten().any(|clip| clip.is_empty()) || opacity <= 0.0 {
        return None;
    }
    Some(Placed {
        left: x + dx,
        top: y + dy,
        width: box_width,
        height: box_height,
        rotation,
        scale,
        opacity: opacity.clamp(0.0, 1.0),
        blur: blur.max(0.0),
        clips,
    })
}

fn box_size(layer: &Layer, engine: &SkiaTextEngine) -> (f32, f32) {
    if layer.kind == Kind::Badge { badge_size(layer, engine) } else { (layer.width, layer.height) }
}

pub fn badge_size(layer: &Layer, engine: &SkiaTextEngine) -> (f32, f32) {
    let padding = layer.padding.unwrap_or(0.0);
    let Some(text) = &layer.text else { return (layer.width, layer.height) };
    let attributed = attributed(text, &text.text, None);
    let prepared = engine.prepare(&attributed);
    let wrap = text.max_width.map(|max| (max - 2.0 * padding).max(1.0));
    let measured = engine.measure(&prepared, wrap.map(px));
    let width = layer.width.max(measured.width.0 + 2.0 * padding);
    (text.max_width.map_or(width, |max| width.min(max)), layer.height.max(measured.height.0 + 2.0 * padding))
}

pub fn measured(document: &EditDocument, engine: &SkiaTextEngine) -> BTreeMap<String, (f32, f32)> {
    document
        .layers
        .iter()
        .filter_map(|layer| {
            let text = layer.text.as_ref()?;
            let size = if layer.kind == Kind::Badge {
                badge_size(layer, engine)
            } else {
                let attributed = attributed(text, &text.text, None);
                let prepared = engine.prepare(&attributed);
                let width = text.max_width.map_or(layer.width, |max| layer.width.min(max));
                let size = engine.measure(&prepared, Some(px(width.max(1.0))));
                (size.width.0, size.height.0)
            };
            Some((layer.id.clone(), size))
        })
        .collect()
}

fn attributed(style: &TextStyle, text: &str, shadow: Option<Shadow>) -> AttributedText {
    let resolved = ResolvedTextStyle {
        color: style.color.core(),
        font_size: px(style.font_size),
        font_weight: style.font_weight,
        font_family: Some(FontFamily::new(&style.font_family)),
        letter_spacing: px(style.letter_spacing),
        line_height_multiple: style.line_height,
        italic: style.style == FontStyle::Italic,
        decoration: style.decoration.core(),
        ..Default::default()
    };
    let text = style.transform.apply(text);
    let end: u32 = text.chars().map(|c| c.len_utf16() as u32).sum();
    AttributedText {
        text: text.into_owned(),
        spans: vec![TextSpan { start: 0, end, style: resolved }],
        align: style.align.text_align(),
        shadow: shadow.map(|shadow| TextShadow {
            color: shadow.color.core(),
            offset_x: px(shadow.x),
            offset_y: px(shadow.y),
            radius: px(shadow.blur),
        }),
        ..Default::default()
    }
}

fn text_item(
    style: &TextStyle,
    text: &str,
    rect: Rect,
    max_width: Option<f32>,
    pr: f32,
    engine: &SkiaTextEngine,
    shadow: Option<Shadow>,
) -> TextItem {
    let attributed = attributed(style, text, shadow);
    let prepared = engine.prepare(&attributed);
    let width = max_width.map_or(rect.width, |max| rect.width.min(max * pr));
    let layout = engine.layout(&prepared, Size::new(px(width / pr), px(rect.height / pr)));
    let block = engine.measure(&prepared, Some(px(width / pr)));
    let top = rect.y + (rect.height - block.height.0 * pr) / 2.0;
    TextItem {
        origin: Point::new(rect.x, top),
        size: DSize::new(rect.width, rect.height),
        scale: pr,
        layout,
        text: Arc::new(attributed),
        color: Some(style.color.rgba()),
        opacity: 1.0,
        center_y: false,
    }
}

fn translation(x: f32, y: f32) -> CoreMatrix {
    let mut matrix = CoreMatrix::IDENTITY;
    matrix.0[12] = f64::from(x);
    matrix.0[13] = f64::from(y);
    matrix
}

fn transform(placed: &Placed, pr: f32) -> Matrix {
    let (cx, cy) = (placed.left + placed.width / 2.0, placed.top + placed.height / 2.0);
    let mut matrix = translation(-cx, -cy);
    if placed.rotation != 0.0 {
        matrix = matrix.mul(&CoreMatrix::of(TransformKind::Rotate, f64::from(placed.rotation)));
    }
    if placed.scale != 1.0 {
        matrix = matrix.mul(&CoreMatrix::of(TransformKind::Scale, f64::from(placed.scale)));
    }
    matrix = matrix.mul(&translation(cx, cy));
    let mut out = Matrix::from_core(&matrix);
    out.0[12] *= pr;
    out.0[13] *= pr;
    out
}

fn circle(rect: Rect, radius: f32) -> ClipShape {
    let (cx, cy) = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    let k = CIRCLE_K * radius;
    let point = |x: f32, y: f32| Point::new(x, y);
    ClipShape {
        segments: vec![
            ClipSegment::Move(point(cx + radius, cy)),
            ClipSegment::Cubic([point(cx + radius, cy + k), point(cx + k, cy + radius), point(cx, cy + radius)]),
            ClipSegment::Cubic([point(cx - k, cy + radius), point(cx - radius, cy + k), point(cx - radius, cy)]),
            ClipSegment::Cubic([point(cx - radius, cy - k), point(cx - k, cy - radius), point(cx, cy - radius)]),
            ClipSegment::Cubic([point(cx + k, cy - radius), point(cx + radius, cy - k), point(cx + radius, cy)]),
            ClipSegment::Close,
        ],
        even_odd: false,
        anti_alias: true,
    }
}

fn linear_paint(gradient: &Gradient, rect: Rect) -> Paint {
    let angle = gradient.angle.to_radians();
    let (sin, cos) = angle.sin_cos();
    let length = (rect.width * sin.abs() + rect.height * cos.abs()).max(f32::EPSILON);
    let (cx, cy) = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    let (dx, dy) = (sin, -cos);
    Paint::Linear(LinearGradient {
        start: Point::new(cx - dx * length / 2.0, cy - dy * length / 2.0),
        end: Point::new(cx + dx * length / 2.0, cy + dy * length / 2.0),
        stops: gradient.stops.iter().map(|stop| SceneStop::new(stop.at, stop.color.rgba())).collect(),
        repeat: None,
    })
}

fn paint_layer(
    list: &mut DisplayList,
    layer: &Layer,
    placed: &Placed,
    pr: f32,
    engine: &SkiaTextEngine,
    images: &ImageCache,
) -> Result<(), String> {
    let rect = Rect::new(placed.left * pr, placed.top * pr, placed.width * pr, placed.height * pr);
    let mut opened = 0usize;
    list.push(DisplayItem::Save);
    let matrix = transform(placed, pr);
    if !matrix.is_identity() {
        list.push(DisplayItem::Concat(matrix));
    }
    for clip in placed.clips.into_iter().flatten() {
        match clip {
            Clip::Wipe(p) => list.push(DisplayItem::ClipRect(Rect::new(rect.x, rect.y, rect.width * p, rect.height))),
            Clip::Iris(radius) => list.push(DisplayItem::ClipPath { shape: circle(rect, radius * pr) }),
        }
    }
    if layer.backdrop_blur > 0.0 {
        // why: nsh-render paints BackdropFilter as a save_layer, so the group needs both restores or its Save leaks.
        list.push(DisplayItem::Save);
        list.push(DisplayItem::ClipRRect {
            rect,
            radii: Radii::uniform(layer.radius(placed.width, placed.height) * pr),
        });
        list.push(DisplayItem::BackdropFilter {
            filters: vec![LayerFilter::Blur { sigma: layer.backdrop_blur * pr }],
            alpha: placed.opacity,
        });
        list.push(DisplayItem::Restore);
        list.push(DisplayItem::Restore);
    }
    if layer.blend != BlendMode::Normal {
        list.push(DisplayItem::SaveLayerBlend { alpha: placed.opacity, blend: LayerBlend::Css(layer.blend) });
        opened += 1;
    } else if placed.opacity < 1.0 {
        list.push(DisplayItem::SaveLayerAlpha { alpha: placed.opacity });
        opened += 1;
    }
    if placed.blur > 0.0 {
        list.push(DisplayItem::SaveLayerFilter { filters: vec![LayerFilter::Blur { sigma: placed.blur * pr }] });
        opened += 1;
    }
    match layer.kind {
        Kind::Text => {
            let style = layer.text.as_ref().expect("a text layer");
            list.push(DisplayItem::Text(text_item(
                style,
                &style.text,
                rect,
                style.max_width,
                pr,
                engine,
                layer.shadow,
            )));
        }
        Kind::Shape => paint_shape(list, layer, &rect, pr),
        Kind::Badge => paint_badge(list, layer, &rect, pr, engine),
        Kind::Image => paint_image(list, layer, &rect, pr, images)?,
    }
    list.push(DisplayItem::Restore);
    for _ in 0..opened {
        list.push(DisplayItem::Restore);
    }
    Ok(())
}

fn paint_box(
    list: &mut DisplayList,
    rect: Rect,
    radii: f32,
    fill: Option<&Fill>,
    stroke: Option<(Color, f32)>,
    shadow: Option<Shadow>,
) {
    let radii = Radii::uniform(radii);
    if let Some(shadow) = shadow {
        list.push(DisplayItem::BoxShadow(ShadowItem {
            rect,
            radii,
            offset_x: shadow.x,
            offset_y: shadow.y,
            blur: shadow.blur,
            spread: 0.0,
            color: shadow.color.rgba(),
            inset: false,
        }));
    }
    if let Some(fill) = fill {
        let paint = match fill {
            Fill::Solid(color) => Paint::solid(color.rgba()),
            Fill::Gradient(gradient) => linear_paint(gradient, rect),
        };
        if radii.is_zero() {
            list.push(DisplayItem::FillRect { rect, paint });
        } else {
            list.push(DisplayItem::FillRRect { rect, radii, paint });
        }
    }
    if let Some((color, width)) = stroke
        && width > 0.0
    {
        list.push(DisplayItem::StrokeRRect { rect, radii, stroke: BorderStroke::uniform(width, color.rgba()) });
    }
}

fn scaled_shadow(layer: &Layer, pr: f32) -> Option<Shadow> {
    layer.shadow.map(|shadow| Shadow {
        color: shadow.color,
        x: shadow.x * pr,
        y: shadow.y * pr,
        blur: shadow.blur * pr,
    })
}

fn border_stroke(layer: &Layer, pr: f32) -> Option<(Color, f32)> {
    layer.border().map(|(color, width)| (color, width * pr))
}

fn paint_badge(list: &mut DisplayList, layer: &Layer, rect: &Rect, pr: f32, engine: &SkiaTextEngine) {
    let style = layer.box_style.as_ref().expect("a badge box");
    paint_box(
        list,
        *rect,
        scaled_radius(layer, rect, pr),
        style.fill.as_ref(),
        border_stroke(layer, pr),
        scaled_shadow(layer, pr),
    );
    let text = layer.text.as_ref().expect("a badge text");
    let inner = rect.inset(layer.padding.unwrap_or(0.0) * pr);
    list.push(DisplayItem::Text(text_item(text, &text.text, inner, text.max_width, pr, engine, None)));
}

fn scaled_radius(layer: &Layer, rect: &Rect, pr: f32) -> f32 {
    layer.radius(rect.width / pr, rect.height / pr) * pr
}

fn paint_image(list: &mut DisplayList, layer: &Layer, rect: &Rect, pr: f32, images: &ImageCache) -> Result<(), String> {
    let src = layer.src.as_deref().expect("an image source");
    let image = images.load(src)?;
    let radii = Radii::uniform(scaled_radius(layer, rect, pr));
    if let Some(shadow) = scaled_shadow(layer, pr) {
        list.push(DisplayItem::BoxShadow(ShadowItem {
            rect: *rect,
            radii,
            offset_x: shadow.x,
            offset_y: shadow.y,
            blur: shadow.blur,
            spread: 0.0,
            color: shadow.color.rgba(),
            inset: false,
        }));
    }
    let border = layer.border().map_or(0.0, |(_, width)| width) * pr;
    list.push(DisplayItem::Image(Box::new(ImageItem {
        rect: rect.inset(border),
        radii: Radii::uniform((radii.top_left - border).max(0.0)),
        key: format!("{src}@{}", image.stamp).into(),
        data: Some(image.bytes.clone()),
        fit: layer.fit.scene(),
        natural_size: image.size.map(|(width, height)| DSize::new(width as f32 * pr, height as f32 * pr)),
        position_x: AxisPosition::CENTER,
        position_y: AxisPosition::CENTER,
        opacity: 1.0,
        tint: None,
        blur: 0.0,
        pixels: None,
    })));
    if let Some((color, width)) = border_stroke(layer, pr) {
        list.push(DisplayItem::StrokeRRect { rect: *rect, radii, stroke: BorderStroke::uniform(width, color.rgba()) });
    }
    Ok(())
}

fn paint_shape(list: &mut DisplayList, layer: &Layer, rect: &Rect, pr: f32) {
    let shape = layer.shape.unwrap_or(Shape::Rect);
    let style = layer.box_style.as_ref().expect("a shape box");
    if shape == Shape::Rect {
        paint_box(
            list,
            *rect,
            scaled_radius(layer, rect, pr),
            style.fill.as_ref(),
            border_stroke(layer, pr),
            scaled_shadow(layer, pr),
        );
        return;
    }
    let (width, height) = (rect.width / pr, rect.height / pr);
    let stroke = if shape.is_stroke() {
        let (color, width) = layer.line();
        Some((color.0, width))
    } else {
        layer.border().map(|(color, width)| (color.0, width))
    };
    let fill = (!shape.is_stroke()).then_some(style.fill.as_ref()).flatten().and_then(Fill::solid).map(|color| color.0);
    let (left, top, right, bottom) = shape_extents(shape, width, height, layer);
    let pad = stroke.map_or(0.0, |(_, width)| width);
    let (x0, x1) = (device_pixel(rect.x + (left - pad) * pr), device_pixel(rect.x + (right + pad) * pr));
    let (y0, y1) = (device_pixel(rect.y + (top - pad) * pr), device_pixel(rect.y + (bottom + pad) * pr));
    let canvas = DisplayItem::Canvas(Box::new(CanvasItem {
        size: DSize::new(x1 - x0, y1 - y0),
        pixel_ratio: pr,
        drawing: Arc::new(shape_drawing(shape, (pad - left, pad - top), width, height, fill, stroke, layer)),
        slots: Vec::new(),
        rtl: false,
    }));
    let shadow = scaled_shadow(layer, pr);
    list.push(DisplayItem::Save);
    if let Some(shadow) = shadow {
        list.push(DisplayItem::SaveLayerFilter {
            filters: vec![LayerFilter::DropShadow {
                offset_x: shadow.x,
                offset_y: shadow.y,
                sigma: shadow.blur * 0.5,
                color: shadow.color.rgba(),
            }],
        });
    }
    list.push(DisplayItem::Translate { x: x0, y: y0 });
    list.push(canvas);
    if shadow.is_some() {
        list.push(DisplayItem::Restore);
    }
    list.push(DisplayItem::Restore);
}

// why: nsh rounds every view frame to whole device pixels, so a canvas is placed where its rounded frame lands.
fn device_pixel(value: f32) -> f32 {
    ((f64::from(value) * 64.0).round() / 64.0 + 0.5).floor() as f32
}

fn shape_extents(shape: Shape, width: f32, height: f32, layer: &Layer) -> (f32, f32, f32, f32) {
    let (cx, cy) = (width / 2.0, height / 2.0);
    match shape {
        Shape::Rect | Shape::Ellipse | Shape::Triangle => (0.0, 0.0, width, height),
        Shape::Star => {
            let outer = width.min(height) / 2.0;
            let step = 180.0 / layer.star_points as f32;
            let mut bounds = (cx, cy, cx, cy);
            for index in 0..layer.star_points * 2 {
                let radius = if index % 2 == 0 { outer } else { outer * layer.star_inner };
                let angle = (-90.0 + step * index as f32).to_radians();
                bounds.0 = bounds.0.min(cx + radius * angle.cos());
                bounds.1 = bounds.1.min(cy + radius * angle.sin());
                bounds.2 = bounds.2.max(cx + radius * angle.cos());
                bounds.3 = bounds.3.max(cy + radius * angle.sin());
            }
            bounds
        }
        Shape::Line => (0.0, cy, width, cy),
        Shape::Arrow => {
            let angle = layer.head_angle.to_radians();
            let side = layer.head_length * angle.sin();
            ((width - layer.head_length * angle.cos()).min(0.0), (cy - side).min(cy), width, (cy + side).max(cy))
        }
    }
}

fn shape_drawing(
    shape: Shape,
    origin: (f32, f32),
    width: f32,
    height: f32,
    fill: Option<u32>,
    stroke: Option<(u32, f32)>,
    layer: &Layer,
) -> Drawing {
    let (ox, oy) = origin;
    let (cx, cy) = (ox + width / 2.0, oy + height / 2.0);
    let c = |value: f32| Num::Const(value);
    let point = |x: f32, y: f32| CanvasOp::Path(PathOp::MoveTo(c(x), c(y)));
    let line = |x: f32, y: f32| CanvasOp::Path(PathOp::LineTo(c(x), c(y)));
    let mut ops = vec![];
    match shape {
        Shape::Ellipse => ops.push(CanvasOp::Path(PathOp::Ellipse {
            geometry: [c(cx), c(cy), c(width / 2.0), c(height / 2.0), c(0.0)],
            start: c(0.0),
            end: c(TAU),
            ccw: false,
        })),
        Shape::Triangle => {
            ops.push(point(cx, oy));
            ops.push(line(ox + width, oy + height));
            ops.push(line(ox, oy + height));
            ops.push(CanvasOp::Path(PathOp::Close));
        }
        Shape::Star => {
            let outer = width.min(height) / 2.0;
            let step = 180.0 / layer.star_points as f32;
            for index in 0..layer.star_points * 2 {
                let radius = if index % 2 == 0 { outer } else { outer * layer.star_inner };
                let angle = (-90.0 + step * index as f32).to_radians();
                let (x, y) = (cx + radius * angle.cos(), cy + radius * angle.sin());
                ops.push(if index == 0 { point(x, y) } else { line(x, y) });
            }
            ops.push(CanvasOp::Path(PathOp::Close));
        }
        Shape::Line => {
            ops.push(point(ox, cy));
            ops.push(line(ox + width, cy));
        }
        Shape::Arrow => {
            let (tip_x, tip_y) = (ox + width, cy);
            let head_angle = layer.head_angle.to_radians();
            let wing = |sign: f32| {
                (
                    tip_x - layer.head_length * (head_angle * sign).cos(),
                    tip_y - layer.head_length * (head_angle * sign).sin(),
                )
            };
            let (lx, ly) = wing(1.0);
            let (rx, ry) = wing(-1.0);
            ops.push(point(ox, cy));
            ops.push(line(tip_x, tip_y));
            ops.push(point(lx, ly));
            ops.push(line(tip_x, tip_y));
            ops.push(line(rx, ry));
        }
        Shape::Rect => {}
    }
    if let Some(fill) = fill {
        ops.push(CanvasOp::FillStyle(Ink::Color(nsh_core::Color(fill))));
        ops.push(CanvasOp::Fill(None, FillRule::NonZero));
    }
    if let Some((color, width)) = stroke {
        ops.push(CanvasOp::StrokeStyle(Ink::Color(nsh_core::Color(color))));
        ops.push(CanvasOp::LineWidth(c(width)));
        ops.push(CanvasOp::LineCap(LineCap::Round));
        ops.push(CanvasOp::LineJoin(LineJoin::Round));
        ops.push(CanvasOp::Stroke(None));
    }
    Drawing { ops, ..Default::default() }
}

pub fn component_names(layers: &[&Layer]) -> Vec<String> {
    let mut names: Vec<String> = Vec::with_capacity(layers.len());
    for layer in layers {
        let stem: String = format!(
            "Layer_{}",
            layer
                .name
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect::<String>()
                .trim_end_matches('_')
                .to_owned()
        );
        let stem = if stem == "Layer_" { "Layer_Unnamed".to_owned() } else { stem };
        let mut name = stem.clone();
        let mut suffix = 2u32;
        while names.contains(&name) {
            name = format!("{stem}_{suffix}");
            suffix += 1;
        }
        names.push(name);
    }
    names
}

pub fn to_tsx(document: &EditDocument, width: u32, height: u32, engine: &SkiaTextEngine) -> String {
    let layers: Vec<&Layer> = document.layers.iter().collect();
    if layers.is_empty() {
        return "export function StudioOverlay() {\n  return null;\n}\n".to_owned();
    }
    let names = component_names(&layers);
    let mut imports = BTreeSet::new();
    let mut uses_text = false;
    let mut uses_image = false;
    let mut body = String::new();
    for (layer, name) in layers.iter().zip(&names) {
        uses_text |= layer.kind.has_text();
        uses_image |= layer.kind == Kind::Image;
        body.push_str(&layer_component(layer, name, width, height, engine, &mut imports));
    }
    let mut out = String::new();
    out.push_str(&format!("import {{ {} }} from \"nsh\";\n", if uses_text { "Text, View" } else { "View" }));
    let mut motion: Vec<&str> = vec!["AbsoluteFill", "Sequence"];
    if uses_image {
        motion.push("Img");
    }
    motion.extend(imports.iter().copied());
    out.push_str(&format!("import {{ {} }} from \"supermotion\";\n", motion.join(", ")));
    if imports.contains(&"Easing") {
        out.push_str("\nconst EASE = {\n  linear: Easing.linear,\n  easeIn: Easing.in(Easing.cubic),\n  easeOut: Easing.out(Easing.cubic),\n  easeInOut: Easing.inOut(Easing.cubic),\n  spring: (t: number) => 1 - Math.exp(-6 * t) * Math.cos(2.5 * Math.PI * t),\n};\n");
    }
    out.push('\n');
    out.push_str(&body);
    out.push_str("export function StudioOverlay() {\n  return (\n    <AbsoluteFill>\n");
    for (layer, name) in layers.iter().zip(&names) {
        out.push_str(&format!(
            "      <Sequence from={{{}}} durationInFrames={{{}}} name={{{}}}>\n        <{} />\n      </Sequence>\n",
            layer.from,
            layer.duration,
            serde_json::to_string(&layer.name).expect("a name"),
            name
        ));
    }
    out.push_str("    </AbsoluteFill>\n  );\n}\n");
    out
}

struct Component<'a> {
    layer: &'a Layer,
    imports: &'a mut BTreeSet<&'static str>,
    consts: String,
    needs_frame: bool,
}

// why: NSH runs component bodies untracked, so frame-dependent values are read through closures inside the JSX.
impl Component<'_> {
    fn value(&mut self, property: &str, fallback: f32) -> String {
        let frames = self.layer.keyframes.of(property);
        if frames.is_empty() {
            return num(fallback);
        }
        self.needs_frame = true;
        self.imports.extend(["keyframes", "useCurrentFrame", "Easing"]);
        let list = frames
            .iter()
            .map(|keyframe| {
                let easing = match keyframe.easing {
                    Easing::Linear => String::new(),
                    easing => format!(", easing: EASE.{}", easing.name()),
                };
                format!("{{ at: {}, value: {}{easing} }}", keyframe.frame, num(keyframe.value))
            })
            .collect::<Vec<_>>()
            .join(", ");
        self.consts.push_str(&format!("  const {property}At = keyframes([{list}]);\n"));
        format!("{property}At(frame())")
    }

    fn progress(&mut self, transition: &Transition, out: bool) -> String {
        let window = transition.duration.min(self.layer.duration);
        let (start, name) = if out { (self.layer.duration - window, "leave") } else { (0, "enter") };
        self.needs_frame = true;
        self.imports.extend(["interpolate", "Easing", "useCurrentFrame"]);
        let eased = format!(
            "{{ easing: EASE.{}, extrapolateLeft: \"clamp\", extrapolateRight: \"clamp\" }}",
            transition.easing.name()
        );
        let call = format!("interpolate(frame(), [{start}, {}], [0, 1], {eased})", start + window);
        self.consts.push_str(&format!("  const {name} = () => {}{call};\n", if out { "1 - " } else { "" }));
        format!("{name}()")
    }
}

fn clamp(expression: &str) -> String {
    format!("Math.max(0, Math.min(1, {expression}))")
}

fn slide(offset: &str, extent: f32, progress: &str) -> String {
    if offset == "0" {
        format!("(1 - {progress}) * {}", num(extent))
    } else {
        format!("{offset} + (1 - {progress}) * ({} - {offset})", num(extent))
    }
}

fn slide_back(offset: &str, extent: &str, progress: &str) -> String {
    if offset == "0" {
        format!("-(1 - {progress}) * {extent}")
    } else {
        format!("{offset} - (1 - {progress}) * ({offset} + {extent})")
    }
}

fn num(value: f32) -> String {
    if value == 0.0 { "0".to_owned() } else { format!("{value}") }
}

fn layer_component(
    layer: &Layer,
    name: &str,
    width: u32,
    height: u32,
    engine: &SkiaTextEngine,
    imports: &mut BTreeSet<&'static str>,
) -> String {
    let mut code = Component { layer, imports, consts: String::new(), needs_frame: false };
    let x = code.value("x", layer.x);
    let y = code.value("y", layer.y);
    let scale = code.value("scale", layer.scale);
    let rotation = code.value("rotation", layer.rotation);
    let opacity = code.value("opacity", layer.opacity);
    let (mut left, mut top) = (x.clone(), y.clone());
    let mut factors = Vec::new();
    let mut scales = Vec::new();
    let mut blurs = Vec::new();
    let mut clips: [Option<TsxClip>; 2] = [None, None];
    let (box_width, box_height) = box_size(layer, engine);
    for (transition, out) in [(&layer.transition_in, false), (&layer.transition_out, true)] {
        let Some(transition) = transition else { continue };
        let p = code.progress(transition, out);
        let clip = &mut clips[usize::from(out)];
        match transition.kind {
            TransitionKind::Fade => factors.push(p),
            TransitionKind::SlideUp => {
                top = slide(&top, height as f32, &p);
                factors.push(clamp(&format!("2 * {p}")));
            }
            TransitionKind::SlideDown => {
                top = slide_back(&top, &num(box_height), &p);
                factors.push(clamp(&format!("2 * {p}")));
            }
            TransitionKind::SlideLeft => {
                left = slide(&left, width as f32, &p);
                factors.push(clamp(&format!("2 * {p}")));
            }
            TransitionKind::SlideRight => {
                left = slide_back(&left, &num(box_width), &p);
                factors.push(clamp(&format!("2 * {p}")));
            }
            TransitionKind::ScalePop => {
                let pop = format!("pop{}", if out { "Leave" } else { "Enter" });
                code.consts.push_str(&format!(
                    "  const {pop} = () => 1 + 2.70158 * Math.pow({p} - 1, 3) + 1.70158 * Math.pow({p} - 1, 2);\n"
                ));
                scales.push(format!("{pop}()"));
                factors.push(clamp(&format!("2.5 * {p}")));
            }
            TransitionKind::Blur => {
                blurs.push(format!("(1 - {p}) * {}", num(BLUR_SIGMA * CSS_BLUR_RADIUS_PER_SIGMA)));
                factors.push(clamp(&format!("1.5 * {p}")));
            }
            TransitionKind::Wipe => *clip = Some(TsxClip::Wipe(format!("`inset(0 ${{(1 - {p}) * 100}}% 0 0)`"))),
            TransitionKind::CircleIris => {
                let iris = format!("iris{}", if out { "Leave" } else { "Enter" });
                let (half_w, half_h) = (num(box_width / 2.0), num(box_height / 2.0));
                code.consts.push_str(&format!("  const {iris} = () => {p} * Math.hypot({half_w}, {half_h});\n"));
                *clip = Some(TsxClip::Iris(iris));
            }
        }
    }
    let mut style = vec!["position: \"absolute\"".to_owned()];
    if !layer.visible {
        style.push("display: \"none\"".to_owned());
    }
    style.extend([
        format!("left: {left}"),
        format!("top: {top}"),
        format!("width: {}", num(box_width)),
        format!("height: {}", num(box_height)),
    ]);
    let mut opacity_parts = Vec::new();
    if opacity != "1" || factors.is_empty() {
        opacity_parts.push(opacity.clone());
    }
    opacity_parts.extend(factors);
    if opacity_parts.iter().any(|part| part != "1") {
        style.push(format!("opacity: {}", opacity_parts.join(" * ")));
    }
    let literal = |expression: &str| {
        let bare = expression.starts_with(['-', '.']) || expression.starts_with(|c: char| c.is_ascii_digit());
        if bare { expression.to_owned() } else { format!("${{{expression}}}") }
    };
    let rotate = (rotation != "0").then(|| format!("rotate({}deg)", literal(&rotation)));
    let scale_factor = if scales.is_empty() { String::new() } else { format!(" * {}", scales.join(" * ")) };
    let scaled =
        (scale != "1" || !scales.is_empty()).then(|| format!("scale({})", literal(&format!("{scale}{scale_factor}"))));
    let parts: Vec<String> = rotate.into_iter().chain(scaled).collect();
    if !parts.is_empty() {
        style.push(format!("transform: `{}`", parts.join(" ")));
    }
    if layer.blur > 0.0 || !blurs.is_empty() {
        let static_blur = (layer.blur > 0.0).then(|| num(layer.blur * CSS_BLUR_RADIUS_PER_SIGMA));
        let terms: Vec<String> = static_blur.into_iter().chain(blurs).collect();
        if terms.iter().all(|term| !term.contains('(')) {
            style.push(format!("filter: \"blur({}px)\"", terms.join(" + ")));
        } else {
            style.push(format!("filter: `blur(${{{}}}px)`", terms.join(" + ")));
        }
    }
    if layer.blend != BlendMode::Normal {
        style.push(format!("mixBlendMode: \"{}\"", layer.blend.name()));
    }
    let clips: Vec<TsxClip> = clips.into_iter().flatten().collect();
    let mut out = format!("function {name}() {{\n");
    if code.needs_frame {
        out.push_str("  const frame = useCurrentFrame();\n");
    }
    out.push_str(&code.consts);
    out.push_str("  return (\n");
    out.push_str(&layer_jsx(layer, TSX_INDENT, &style, &clips, imports, box_width, box_height));
    out.push_str("  );\n}\n\n");
    out
}

enum TsxClip {
    Wipe(String),
    Iris(String),
}

#[derive(Clone)]
struct Offset {
    constant: f32,
    terms: Vec<(bool, String)>,
}

impl Offset {
    fn at(constant: f32) -> Self {
        Self { constant, terms: Vec::new() }
    }

    fn shift(self, plus: bool, term: String) -> Self {
        Self { constant: self.constant, terms: self.terms.into_iter().chain(Some((plus, term))).collect() }
    }

    fn add(self, other: Self) -> Self {
        Self { constant: self.constant + other.constant, terms: self.terms.into_iter().chain(other.terms).collect() }
    }

    fn render(&self) -> String {
        let mut out = if self.constant == 0.0 && !self.terms.is_empty() { String::new() } else { num(self.constant) };
        for (index, (plus, term)) in self.terms.iter().enumerate() {
            if index > 0 || self.constant != 0.0 {
                out.push_str(if *plus { " + " } else { " - " });
            } else if !plus {
                out.push('-');
            }
            out.push_str(term);
        }
        out
    }
}

fn layer_jsx(
    layer: &Layer,
    indent: &str,
    frame: &[String],
    clips: &[TsxClip],
    imports: &mut BTreeSet<&'static str>,
    width: f32,
    height: f32,
) -> String {
    let mut box_props = Vec::new();
    let shape = layer.shape.unwrap_or(Shape::Rect);
    let rect = layer.kind == Kind::Shape && shape == Shape::Rect;
    if rect || (layer.kind == Kind::Badge && !empty_text(layer)) {
        let style = layer.box_style.as_ref().expect("a box");
        match style.fill.as_ref() {
            Some(Fill::Solid(color)) => box_props.push(format!("backgroundColor: \"{}\"", color.hex())),
            Some(fill @ Fill::Gradient(_)) => {
                if let Some(css) = fill.css() {
                    box_props.push(format!("backgroundImage: \"{}\"", css));
                }
            }
            None => {}
        }
        if style.radius.is_some() {
            box_props.push(format!("borderRadius: {}", num(layer.radius(layer.width, layer.height))));
        }
        if let Some((color, width)) = layer.border() {
            box_props.push(format!("borderWidth: {}", num(width)));
            box_props.push(format!("borderColor: \"{}\"", color.hex()));
        }
        if let Some(shadow) = layer.shadow {
            box_props.push(format!("boxShadow: \"{}\"", shadow_css(shadow)));
        }
        if layer.backdrop_blur > 0.0 {
            box_props
                .push(format!("backdropFilter: \"blur({}px)\"", num(layer.backdrop_blur * CSS_BLUR_RADIUS_PER_SIGMA)));
        }
    }
    if layer.kind == Kind::Badge && !empty_text(layer) {
        box_props.push(format!("padding: {}", num(layer.padding.unwrap_or(0.0))));
        if let Some(max_width) = layer.text.as_ref().and_then(|text| text.max_width) {
            box_props.push(format!("maxWidth: {}", num(max_width)));
        }
    }
    if layer.kind == Kind::Image {
        let style = layer.box_style.as_ref().expect("an image box");
        box_props.push("overflow: \"hidden\"".to_owned());
        if style.radius.is_some() {
            box_props.push(format!("borderRadius: {}", num(layer.radius(layer.width, layer.height))));
        }
        if let Some((color, width)) = layer.border() {
            box_props.push(format!("borderWidth: {}", num(width)));
            box_props.push(format!("borderColor: \"{}\"", color.hex()));
        }
        if let Some(shadow) = layer.shadow {
            box_props.push(format!("boxShadow: \"{}\"", shadow_css(shadow)));
        }
    }
    if layer.kind != Kind::Shape {
        box_props.push("justifyContent: \"center\"".to_owned());
    }
    let children = match layer.kind {
        Kind::Text | Kind::Badge => text_jsx(layer),
        Kind::Image => image_jsx(layer),
        Kind::Shape if rect => Vec::new(),
        Kind::Shape => shape_jsx(layer, imports),
    };
    let mut out = String::new();
    out.push_str(indent);
    out.push_str("<View\n");
    out.push_str(indent);
    out.push_str("  style={{\n");
    let shown: Vec<&String> =
        if clips.is_empty() { frame.iter().chain(box_props.iter()).collect() } else { frame.iter().collect() };
    for prop in shown {
        out.push_str(&format!("{indent}    {prop},\n"));
    }
    out.push_str(indent);
    out.push_str("  }}\n");
    out.push_str(indent);
    if children.is_empty() && clips.is_empty() {
        out.push_str("/>\n");
        return out;
    }
    out.push_str(">\n");
    let mut origin = (Offset::at(0.0), Offset::at(0.0));
    let mut level = indent.to_owned();
    let mut depth = 0usize;
    for clip in clips {
        let inner = format!("{level}  ");
        let style = match clip {
            TsxClip::Wipe(expression) => {
                let style = format!(
                    "position: \"absolute\", left: {}, top: {}, width: {}, height: {}, clipPath: {expression}",
                    origin.0.render(),
                    origin.1.render(),
                    num(width),
                    num(height)
                );
                origin = (Offset::at(0.0), Offset::at(0.0));
                style
            }
            TsxClip::Iris(iris) => {
                let call = format!("{iris}()");
                let style = format!(
                    "position: \"absolute\", left: {}, top: {}, borderRadius: {call}, width: {call} * 2, height: {call} * 2, overflow: \"hidden\"",
                    origin
                        .0
                        .clone()
                        .add(Offset::at(width / 2.0))
                        .add(Offset::at(0.0).shift(false, call.clone()))
                        .render(),
                    origin
                        .1
                        .clone()
                        .add(Offset::at(height / 2.0))
                        .add(Offset::at(0.0).shift(false, call.clone()))
                        .render(),
                );
                origin = (
                    Offset::at(-(width / 2.0)).shift(true, call.clone()),
                    Offset::at(-(height / 2.0)).shift(true, call),
                );
                style
            }
        };
        out.push_str(&format!("{inner}<View style={{{{ {style} }}}}>\n"));
        level = format!("{inner}  ");
        depth += 1;
    }
    let inner = format!("{level}  ");
    if clips.is_empty() {
        for child in children {
            out.push_str(&format!("{inner}{child}\n"));
        }
    } else {
        let mut props = vec![
            "position: \"absolute\"".to_owned(),
            format!("left: {}", origin.0.render()),
            format!("top: {}", origin.1.render()),
            format!("width: {}", num(width)),
            format!("height: {}", num(height)),
        ];
        props.extend(box_props);
        out.push_str(&format!("{inner}<View\n{inner}  style={{{{"));
        if props.is_empty() {
            out.push_str("}}}}\n");
        } else {
            out.push('\n');
            for prop in &props {
                out.push_str(&format!("{inner}    {prop},\n"));
            }
            out.push_str(&format!("{inner}  }}}}\n"));
        }
        if children.is_empty() {
            out.push_str(&format!("{inner}/>\n"));
        } else {
            out.push_str(&format!("{inner}>\n"));
            for child in children {
                out.push_str(&format!("{inner}  {child}\n"));
            }
            out.push_str(&format!("{inner}</View>\n"));
        }
        for _ in 0..depth {
            level = level.strip_prefix("  ").unwrap_or("").to_owned();
            out.push_str(&format!("{level}</View>\n"));
        }
    }
    out.push_str(indent);
    out.push_str("</View>\n");
    out
}

fn text_jsx(layer: &Layer) -> Vec<String> {
    let text = layer.text.as_ref().expect("a text");
    let mut props = Vec::new();
    // why: the painter lays a text out at its max width inside the layer's own box and transforms that box.
    if layer.kind == Kind::Text
        && let Some(max_width) = text.max_width
    {
        props.push(format!("width: {}", num(layer.width.min(max_width))));
    }
    props.extend([
        format!("fontSize: {}", num(text.font_size)),
        format!("fontFamily: {}", serde_json::to_string(&text.font_family).expect("a family")),
        format!("fontWeight: {}", text.font_weight),
    ]);
    if text.style != FontStyle::Normal {
        props.push(format!("fontStyle: \"{}\"", text.style.name()));
    }
    if text.transform != TextTransform::None {
        props.push(format!("textTransform: \"{}\"", transform_name(text.transform)));
    }
    if text.decoration != Decoration::None {
        props.push(format!("textDecorationLine: \"{}\"", text.decoration.name()));
    }
    if text.letter_spacing != 0.0 {
        props.push(format!("letterSpacing: {}", num(text.letter_spacing)));
    }
    // why: nsh reads a numeric lineHeight as points (nsh-core's line_height_numbers_are_points), not as a multiple of the font size.
    props.push(format!("lineHeight: {}", num(text.font_size * text.line_height)));
    props.push(format!("textAlign: \"{}\"", text.align.name()));
    props.push(format!("color: \"{}\"", text.color.hex()));
    if let Some(shadow) = layer.shadow.filter(|_| layer.kind == Kind::Text) {
        props.push(format!("textShadow: \"{}\"", shadow_css(shadow)));
    }
    let quoted = serde_json::to_string(&text.text).expect("text");
    vec![format!("<Text style={{{{ {} }}}}>", props.join(", ")) + "{" + &quoted + "}</Text>"]
}

fn image_jsx(layer: &Layer) -> Vec<String> {
    let src = format!("asset:/{}", layer.src.as_deref().expect("an image source"));
    let mut style = vec![
        "width: \"100%\"".to_owned(),
        "height: \"100%\"".to_owned(),
        format!("objectFit: \"{}\"", layer.fit.name()),
    ];
    if layer.box_style.as_ref().and_then(|style| style.radius).is_some() {
        let inner = layer.radius(layer.width, layer.height) - layer.border().map_or(0.0, |(_, width)| width);
        style.push(format!("borderRadius: {}", num(inner.max(0.0))));
    }
    vec![format!("<Img src={} style={{{{ {} }}}} />", serde_json::to_string(&src).expect("a source"), style.join(", "))]
}

fn shape_jsx(layer: &Layer, imports: &mut BTreeSet<&'static str>) -> Vec<String> {
    let shape = layer.shape.unwrap_or(Shape::Rect);
    imports.insert(shape.tag());
    let style = layer.box_style.as_ref().expect("a shape box");
    let (fill, stroke, stroke_width) = if shape.is_stroke() {
        let (color, width) = layer.line();
        ("none".to_owned(), color.hex(), width)
    } else {
        (
            style.fill.as_ref().and_then(Fill::solid).map_or("none".to_owned(), |color| color.hex()),
            style.stroke.map_or("none".to_owned(), |color| color.hex()),
            if style.stroke.is_some() { style.stroke_width } else { 0.0 },
        )
    };
    let (half_w, half_h) = (num(layer.width / 2.0), num(layer.height / 2.0));
    let (full_w, full_h) = (num(layer.width), num(layer.height));
    let mut props = match shape {
        Shape::Rect => vec![format!("x={{0}} y={{0}} width={{{full_w}}} height={{{full_h}}}")],
        Shape::Ellipse => vec![format!("cx={{{half_w}}} cy={{{half_h}}} radiusX={{{half_w}}} radiusY={{{half_h}}}")],
        Shape::Triangle => vec![format!("x={{0}} y={{0}} width={{{full_w}}} height={{{full_h}}}")],
        Shape::Star => {
            let outer = layer.width.min(layer.height) / 2.0;
            vec![
                format!(
                    "cx={{{half_w}}} cy={{{half_h}}} outerRadius={{{}}} innerRadius={{{}}}",
                    num(outer),
                    num(outer * layer.star_inner)
                ),
                format!("points={{{}}}", layer.star_points),
            ]
        }
        Shape::Line | Shape::Arrow => vec![format!("from={{[0, {half_h}]}} to={{[{full_w}, {half_h}]}}")],
    };
    if shape == Shape::Arrow {
        props.push(format!("headLength={{{}}} headAngle={{{}}}", num(layer.head_length), num(layer.head_angle)));
    }
    props.insert(0, format!("fill=\"{fill}\""));
    if stroke_width > 0.0 {
        props.push(format!("stroke=\"{stroke}\""));
        props.push(format!("strokeWidth={{{}}}", num(stroke_width)));
    } else {
        props.push("stroke=\"none\"".to_owned());
    }
    if shape.is_stroke() {
        props.push("cap=\"round\"".to_owned());
    }
    if shape == Shape::Arrow {
        props.push("join=\"round\"".to_owned());
    }
    if let Some(shadow) = layer.shadow {
        props.push(format!("style={{{{ filter: \"drop-shadow({})\" }}}}", shadow_css(shadow)));
    }
    vec![format!("<{} {} />", shape.tag(), props.join(" "))]
}

fn shadow_css(shadow: Shadow) -> String {
    format!("{}px {}px {}px {}", num(shadow.x), num(shadow.y), num(shadow.blur), shadow.color.hex())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_render::{FontRegistry, Painter};

    fn engine() -> (Arc<FontRegistry>, SkiaTextEngine) {
        let fonts = Arc::new(FontRegistry::new(false));
        let engine = SkiaTextEngine::with_fonts(fonts.clone()).warnings(false);
        (fonts, engine)
    }

    fn layer(kind: &str, id: &str) -> Value {
        let mut layer = json!({ "id": id, "kind": kind });
        match kind {
            "text" => layer["text"] = json!("Hi"),
            "shape" => layer["shape"] = json!("ellipse"),
            "image" => layer["src"] = json!("assets/logo.png"),
            _ => layer["text"] = json!("Badge"),
        }
        layer
    }

    fn paint(list: &DisplayList, fonts: &Arc<FontRegistry>) -> Vec<u8> {
        let mut out = vec![0; (list.size().width * list.size().height * 4.0) as usize];
        let mut painter = Painter::new();
        painter.set_font_registry(fonts.clone());
        painter.paint(list, &mut out).expect("paints");
        out
    }

    fn document(layers: Vec<Value>) -> EditDocument {
        EditDocument::from_value(&json!({ "layers": layers }), 30.0).expect("a document")
    }

    fn no_images() -> ImageCache {
        ImageCache::new(std::env::temp_dir())
    }

    fn overlay_of(document: &EditDocument, frame: u32, scale: f32, engine: &SkiaTextEngine) -> DisplayList {
        overlay(document, frame, 200.0, 100.0, scale, engine, &no_images(), &[]).expect("an overlay")
    }

    fn kinds(list: &DisplayList) -> Vec<&'static str> {
        list.items()
            .iter()
            .map(|item| match item {
                DisplayItem::BoxShadow(_) => "shadow",
                DisplayItem::Text(_) => "text",
                DisplayItem::Canvas(_) => "canvas",
                DisplayItem::StrokeRRect { .. } => "stroke",
                DisplayItem::Concat(_) => "concat",
                DisplayItem::ClipRect(_) => "clip-rect",
                DisplayItem::ClipPath { .. } => "clip-path",
                DisplayItem::ClipRRect { .. } => "clip-rrect",
                DisplayItem::SaveLayerAlpha { .. } => "alpha",
                DisplayItem::SaveLayerFilter { filters } => match filters[0] {
                    LayerFilter::Blur { .. } => "blur",
                    LayerFilter::DropShadow { .. } => "drop-shadow",
                    _ => "filter",
                },
                DisplayItem::SaveLayerBlend { .. } => "blend",
                DisplayItem::BackdropFilter { .. } => "backdrop",
                DisplayItem::Save => "save",
                DisplayItem::Restore => "restore",
                DisplayItem::Translate { .. } => "translate",
                DisplayItem::Image(_) => "image",
                DisplayItem::FillRect { .. } => "fill-rect",
                DisplayItem::FillRRect { .. } => "fill-rrect",
                _ => "other",
            })
            .collect()
    }

    #[test]
    fn parsing_fills_the_contract_defaults_per_kind_and_strips_inapplicable_fields() {
        let doc =
            document(vec![layer("text", "l_1"), layer("shape", "l_2"), layer("badge", "l_3"), layer("image", "l_4")]);
        let text = &doc.layers[0];
        assert_eq!(
            (text.name.as_str(), text.visible, text.locked, text.from, text.duration),
            ("Text", true, false, 0, 30)
        );
        assert_eq!((text.x, text.y, text.width, text.height), (0.0, 0.0, 320.0, 80.0));
        let text = text.text.as_ref().unwrap();
        assert_eq!(
            (text.text.as_str(), text.font_family.as_str(), text.font_size, text.font_weight),
            ("Hi", "Inter", 48.0, 700)
        );
        assert_eq!((text.letter_spacing, text.line_height, text.align, text.color.hex()).3, "#ffffff");
        assert_eq!(
            (text.style, text.transform, text.decoration, text.max_width),
            (FontStyle::Normal, TextTransform::None, Decoration::None, None)
        );
        let shape = &doc.layers[1];
        assert_eq!(
            (shape.width, shape.height, shape.shape, shape.name.as_str()),
            (240.0, 240.0, Some(Shape::Ellipse), "Shape")
        );
        assert_eq!(shape.box_style.as_ref().unwrap().fill, Some(Fill::Solid(Color(0x86aaffff))));
        assert!(shape.text.is_none() && shape.padding.is_none() && shape.box_style.as_ref().unwrap().radius.is_none());
        assert_eq!((shape.blend, shape.blur, shape.backdrop_blur), (BlendMode::Normal, 0.0, 0.0));
        let badge = &doc.layers[2];
        assert_eq!((badge.width, badge.height, badge.padding), (360.0, 56.0, Some(16.0)));
        assert_eq!(badge.box_style.as_ref().unwrap().radius, Some(8.0));
        assert_eq!(badge.text.as_ref().unwrap().align, Align::Center);
        let image = &doc.layers[3];
        assert_eq!(
            (image.width, image.height, image.src.as_deref(), image.fit),
            (240.0, 240.0, Some("assets/logo.png"), Fit::Fill)
        );
        assert_eq!(image.box_style.as_ref().unwrap().radius, Some(12.0));
        assert!(image.box_style.as_ref().unwrap().fill.is_none() && image.text.is_none() && image.padding.is_none());
        let value = doc.to_value();
        let shape = &value["layers"][1];
        assert!(
            shape.get("text").is_none() && shape.get("padding").is_none() && shape.get("radius").is_none(),
            "{shape}"
        );
        assert_eq!(shape["fill"], "#86aaff");
        assert!(shape.get("blend").is_none() && shape.get("blur").is_none() && shape.get("starPoints").is_none());
        assert_eq!(value["layers"][0]["text"], "Hi");
        assert_eq!(value["layers"][0]["shadow"], Value::Null);
        assert_eq!(value["layers"][0]["keyframes"], json!({}));
        assert_eq!(value["layers"][3]["src"], "assets/logo.png");
        assert_eq!(value["layers"][3]["fit"], "fill");
        assert!(value.get("markers").is_none(), "no markers, no field");
        assert_eq!(EditDocument::from_value(&value, 30.0).unwrap(), doc, "the stored document round-trips");
    }

    #[test]
    fn parsing_rejects_each_violation_naming_the_field() {
        let fps = 30.0;
        let cases: Vec<(Value, &str)> = vec![
            (json!({ "layers": [], "extra": 1 }), "document.extra"),
            (json!({ "layers": {} }), "document.layers"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "colour": "#fff" }] }), "layers[0].colour"),
            (json!({ "layers": [{ "id": "l_1", "kind": "label" }] }), "layers[0].kind"),
            (json!({ "layers": [{ "id": "l_1" }] }), "layers[0].kind"),
            (json!({ "layers": [{ "kind": "text" }] }), "layers[0].id"),
            (json!({ "layers": [{ "id": "bad id!", "kind": "text" }] }), "layers[0].id"),
            (json!({ "layers": [layer("text", "l_1"), layer("shape", "l_1")] }), "layers[1].id"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "opacity": 1.5 }] }), "layers[0].opacity"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "opacity": -0.1 }] }), "layers[0].opacity"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "scale": 0.001 }] }), "layers[0].scale"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "scale": 101 }] }), "layers[0].scale"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "width": 0 }] }), "layers[0].width"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "x": 1e39 }] }), "layers[0].x"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "x": 100_001 }] }), "layers[0].x"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "y": -100_001 }] }), "layers[0].y"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "rotation": 36_001 }] }), "layers[0].rotation"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "x": null }] }), "layers[0].x"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "y": "12" }] }), "layers[0].y"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "duration": 0 }] }), "layers[0].duration"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "duration": 10_000_001 }] }), "layers[0].duration"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "from": 10_000_001 }] }), "layers[0].from"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "from": -1 }] }), "layers[0].from"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "fontWeight": 650 }] }), "layers[0].fontWeight"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "fontWeight": 50 }] }), "layers[0].fontWeight"),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "text", "fontFamily": "Comic\nSans" }] }),
                "layers[0].fontFamily",
            ),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "fontFamily": "" }] }), "layers[0].fontFamily"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "fontFamily": 42 }] }), "layers[0].fontFamily"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "fontSize": 0 }] }), "layers[0].fontSize"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "fontSize": 2001 }] }), "layers[0].fontSize"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "letterSpacing": 41 }] }), "layers[0].letterSpacing"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "lineHeight": 0.4 }] }), "layers[0].lineHeight"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "align": "justify" }] }), "layers[0].align"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "color": "#fff" }] }), "layers[0].color"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "text": 5 }] }), "layers[0].text"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "text": "a".repeat(4001) }] }), "layers[0].text"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "fontStyle": "bold" }] }), "layers[0].fontStyle"),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "text", "textTransform": "small-caps" }] }),
                "layers[0].textTransform",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "text", "textDecoration": "overline" }] }),
                "layers[0].textDecoration",
            ),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "maxWidth": 0 }] }), "layers[0].maxWidth"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "visible": "yes" }] }), "layers[0].visible"),
            (json!({ "layers": [{ "id": "l_1", "kind": "shape", "shape": "hexagon" }] }), "layers[0].shape"),
            (json!({ "layers": [{ "id": "l_1", "kind": "shape", "strokeWidth": 201 }] }), "layers[0].strokeWidth"),
            (json!({ "layers": [{ "id": "l_1", "kind": "badge", "padding": 401 }] }), "layers[0].padding"),
            (json!({ "layers": [{ "id": "l_1", "kind": "shape", "radius": 401 }] }), "layers[0].radius"),
            (json!({ "layers": [{ "id": "l_1", "kind": "shape", "fill": "red" }] }), "layers[0].fill"),
            (json!({ "layers": [{ "id": "l_1", "kind": "shape", "fill": { "stops": [] } }] }), "layers[0].fill.angle"),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "shape", "fill": { "angle": 361, "stops": [] } }] }),
                "layers[0].fill.angle",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "shape", "fill": { "angle": 90, "stops": [{ "at": 0, "color": "#f00" }] } }] }),
                "layers[0].fill.stops",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "shape", "fill": { "angle": 90, "stops": [{ "at": 0.2, "color": "#f00" }, { "at": 1, "color": "#00f" }] } }] }),
                "layers[0].fill.stops",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "shape", "fill": { "angle": 90, "stops": [{ "at": 0, "color": "#f00" }, { "at": 0, "color": "#00f" }, { "at": 1, "color": "#0f0" }] } }] }),
                "layers[0].fill.stops",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "shape", "fill": { "angle": 90, "stops": [{ "at": 0, "color": "#f00" }, { "at": 1, "color": "#00f" }, { "at": 1, "color": "#0f0" }, { "at": 1, "color": "#0ff" }, { "at": 1, "color": "#ff0" }, { "at": 1, "color": "#fff" }, { "at": 1, "color": "#000" }, { "at": 1, "color": "#888" }, { "at": 1, "color": "#444" }] } }] }),
                "layers[0].fill.stops",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "shape", "fill": { "angle": 90, "stops": [{ "at": 0, "color": "red" }, { "at": 1, "color": "#00f" }] } }] }),
                "layers[0].fill.stops[0].color",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "shape", "shape": "ellipse", "fill": { "angle": 90, "stops": [{ "at": 0, "color": "#ff0000" }, { "at": 1, "color": "#0000ff" }] } }] }),
                "layers[0].fill gradients are for rect and badge",
            ),
            (json!({ "layers": [{ "id": "l_1", "kind": "shape", "blend": "divide" }] }), "layers[0].blend"),
            (json!({ "layers": [{ "id": "l_1", "kind": "shape", "blur": 101 }] }), "layers[0].blur"),
            (json!({ "layers": [{ "id": "l_1", "kind": "shape", "backdropBlur": 101 }] }), "layers[0].backdropBlur"),
            (json!({ "layers": [{ "id": "l_1", "kind": "shape", "starPoints": 2 }] }), "layers[0].starPoints"),
            (json!({ "layers": [{ "id": "l_1", "kind": "shape", "starInner": 0.96 }] }), "layers[0].starInner"),
            (json!({ "layers": [{ "id": "l_1", "kind": "shape", "headLength": 3 }] }), "layers[0].headLength"),
            (json!({ "layers": [{ "id": "l_1", "kind": "shape", "headAngle": 81 }] }), "layers[0].headAngle"),
            (json!({ "layers": [{ "id": "l_1", "kind": "image", "src": "../x.png" }] }), "layers[0].src"),
            (json!({ "layers": [{ "id": "l_1", "kind": "image", "src": "/etc/x.png" }] }), "layers[0].src"),
            (json!({ "layers": [{ "id": "l_1", "kind": "image", "src": "assets//x.png" }] }), "layers[0].src"),
            (json!({ "layers": [{ "id": "l_1", "kind": "image", "src": "assets/../../x.png" }] }), "layers[0].src"),
            (json!({ "layers": [{ "id": "l_1", "kind": "image", "src": "assets\\x.png" }] }), "layers[0].src"),
            (json!({ "layers": [{ "id": "l_1", "kind": "image", "src": "assets/x.txt" }] }), "layers[0].src"),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "image", "src": "http://evil.example/x.png" }] }),
                "layers[0].src",
            ),
            (json!({ "layers": [{ "id": "l_1", "kind": "image", "fit": "stretch" }] }), "layers[0].fit"),
            (json!({ "layers": [{ "id": "l_1", "kind": "image" }] }), "layers[0].src"),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "shape", "shadow": { "color": "#000000", "blur": 201 } }] }),
                "layers[0].shadow.blur",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "shape", "shadow": { "color": "#000000", "spread": 1 } }] }),
                "layers[0].shadow.spread",
            ),
            (json!({ "layers": [{ "id": "l_1", "kind": "shape", "shadow": { "x": 1 } }] }), "layers[0].shadow.color"),
            (json!({ "layers": [{ "id": "l_1", "kind": "shape", "shadow": 5 }] }), "layers[0].shadow"),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "text", "keyframes": { "x": [{ "frame": 0, "value": 0 }, { "frame": 0, "value": 1 }] } }] }),
                "layers[0].keyframes.x",
            ),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "keyframes": { "x": [] } }] }), "layers[0].keyframes.x"),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "text", "keyframes": { "left": [] } }] }),
                "layers[0].keyframes.left",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "text", "keyframes": { "x": [{ "frame": 0 }] } }] }),
                "layers[0].keyframes.x[0].value",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "text", "duration": 10, "keyframes": { "x": [{ "frame": 0, "value": 1 }, { "frame": 10, "value": 2 }] } }] }),
                "layers[0].keyframes.x[1].frame is beyond the layer's duration",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "text", "keyframes": { "x": [{ "frame": 0, "value": 1, "ease": "spring" }] } }] }),
                "layers[0].keyframes.x[0].ease",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "text", "keyframes": { "opacity": [{ "frame": 0, "value": 2 }] } }] }),
                "layers[0].keyframes.opacity",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "text", "keyframes": { "scale": [{ "frame": 0, "value": 0 }] } }] }),
                "layers[0].keyframes.scale",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "text", "keyframes": { "x": [{ "frame": 0, "value": 0, "easing": "bounce" }] } }] }),
                "layers[0].keyframes.x[0].easing",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "text", "transitionIn": { "kind": "zoom" } }] }),
                "layers[0].transitionIn.kind",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "text", "transitionIn": { "kind": "fade", "duration": 0 } }] }),
                "layers[0].transitionIn.duration",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "text", "transitionIn": { "kind": "fade", "duration": 241 } }] }),
                "layers[0].transitionIn.duration",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "text", "transitionIn": { "kind": "fade", "speed": 2 } }] }),
                "layers[0].transitionIn.speed",
            ),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "transitionIn": "fade" }] }), "layers[0].transitionIn"),
            (json!("[]"), "document"),
            (json!({ "layers": [], "markers": {} }), "document.markers"),
            (
                json!({ "layers": [], "markers": [{ "frame": 3, "label": "a" }, { "frame": 3, "label": "b" }] }),
                "document.markers[1] is on the frame of document.markers[0]",
            ),
            (json!({ "layers": [], "markers": [{ "frame": -1 }] }), "document.markers[0].frame"),
            (json!({ "layers": [], "markers": [{ "frame": 10_000_001 }] }), "document.markers[0].frame"),
            (json!({ "layers": [], "markers": [{}] }), "document.markers[0].frame"),
            (json!({ "layers": [], "markers": [{ "frame": 1, "label": "a\u{7}b" }] }), "document.markers[0].label"),
            (
                json!({ "layers": [], "markers": [{ "frame": 1, "label": "x".repeat(121) }] }),
                "document.markers[0].label",
            ),
            (json!({ "layers": [], "markers": [{ "frame": 1, "color": "#fff" }] }), "document.markers[0].color"),
        ];
        for (value, field) in cases {
            match EditDocument::from_value(&value, fps) {
                Ok(parsed) => panic!("{value} was accepted as {}", parsed.to_value()),
                Err(error) => assert!(error.contains(field), "{value}: {error:?} does not name {field}"),
            }
        }
        let many = vec![layer("text", "l_1"); MAX_LAYERS + 1];
        assert!(EditDocument::from_value(&json!({ "layers": many }), fps).unwrap_err().contains("1024"));
        let markers = vec![json!({ "frame": 1 }); MAX_LAYERS + 1];
        assert!(EditDocument::from_value(&json!({ "layers": [], "markers": markers }), fps).is_err());
    }

    #[test]
    fn the_new_limits_admit_a_thousand_layers_and_long_values() {
        let many: Vec<Value> = (0..MAX_LAYERS).map(|index| layer("text", &format!("l_{index}"))).collect();
        assert_eq!(document(many).layers.len(), MAX_LAYERS);
        let keyframes: Vec<Value> = (0..MAX_KEYFRAMES).map(|frame| json!({ "frame": frame, "value": frame })).collect();
        let doc = document(vec![json!({
            "id": "l_1", "kind": "text", "text": "a".repeat(4000), "fontFamily": "Comic Sans", "x": -100_000, "y": 100_000,
            "rotation": -36_000, "scale": 100, "fontSize": 2000, "duration": 512,
            "keyframes": { "x": keyframes }
        })]);
        assert_eq!(doc.layers[0].text.as_ref().unwrap().font_family, "Comic Sans");
        assert_eq!(doc.layers[0].keyframes.x.len(), MAX_KEYFRAMES);
        let badge = document(vec![
            json!({ "id": "l_1", "kind": "badge", "strokeWidth": 200, "padding": 400, "shadow": { "color": "#000000", "blur": 200 }, "text": "" }),
        ]);
        assert_eq!(badge.layers[0].box_style.as_ref().unwrap().stroke_width, 200.0);
        assert_eq!(badge.layers[0].padding, Some(400.0));
        assert_eq!(badge.layers[0].text.as_ref().unwrap().text, "");
    }

    #[test]
    fn markers_are_sorted_kept_on_the_sidecar_and_counted_by_is_empty() {
        let doc = EditDocument::from_value(
            &json!({ "layers": [], "markers": [{ "frame": 40, "label": "Outro" }, { "frame": 12 }, { "frame": 5, "label": "Intro" }] }),
            30.0,
        )
        .expect("a document");
        assert_eq!(
            doc.markers,
            vec![
                Marker { frame: 5, label: "Intro".into() },
                Marker { frame: 12, label: String::new() },
                Marker { frame: 40, label: "Outro".into() }
            ]
        );
        assert!(doc.to_value()["markers"][0]["label"] == "Intro" && doc.to_value()["markers"][1]["label"] == "");
        assert!(!doc.is_empty(), "markers alone make a document");
        let mut compositions = BTreeMap::from([("animated".to_owned(), doc.clone())]);
        let text = EditDocument::sidecar_value(&compositions).to_string();
        assert_eq!(EditDocument::read_sidecar(&text, |_| 30.0).unwrap(), compositions);
        assert!(
            EditDocument::read_sidecar("{\"format\": 1, \"compositions\": {\"a\": {\"layers\": []}}}", |_| 30.0)
                .unwrap()["a"]
                .markers
                .is_empty()
        );
        compositions.get_mut("animated").unwrap().markers.clear();
        assert!(EditDocument::sidecar_value(&compositions)["compositions"]["animated"].get("markers").is_none());
        assert!(compositions["animated"].is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn image_sources_are_read_once_and_never_outside_the_project() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let root = dir.path().canonicalize().expect("the root");
        std::fs::create_dir_all(root.join("assets")).unwrap();
        let png = tiny_png();
        std::fs::write(root.join("assets/logo.png"), &png).unwrap();
        std::fs::write(root.join("assets/notes.txt"), b"nope").unwrap();
        let elsewhere = tempfile::tempdir().expect("another temp dir");
        std::fs::write(elsewhere.path().join("secret.png"), &png).unwrap();
        std::os::unix::fs::symlink(elsewhere.path().join("secret.png"), root.join("assets/link.png")).unwrap();
        std::os::unix::fs::symlink(root.join("assets/logo.png"), root.join("assets/inside.png")).unwrap();
        let cache = ImageCache::new(&root);
        let image = cache.load("assets/logo.png").expect("the logo");
        assert_eq!(image.size, Some((2, 2)));
        assert_eq!(image.bytes.as_ref(), png.as_slice());
        assert!(Arc::ptr_eq(&image, &cache.load("assets/logo.png").unwrap()), "the bytes are read once");
        assert!(cache.load("assets/inside.png").is_ok(), "a link that stays inside the project is fine");
        for (src, reason) in [
            ("../secret.png", "traversal"),
            ("assets/missing.png", "missing"),
            ("assets/notes.txt", "not an image"),
            ("assets/link.png", "a link out of the project"),
            ("assets", "a directory"),
        ] {
            let error = cache.load(src).err().unwrap_or_else(|| panic!("{src} was read"));
            assert!(!error.is_empty(), "{reason}");
        }
        assert!(ImageCache::new(root.join("nowhere")).load("assets/logo.png").is_err());
        let good =
            document(vec![json!({ "id": "l_1", "kind": "image", "src": "assets/logo.png" }), layer("text", "l_2")]);
        assert_eq!(check_images(&good, &root), Ok(()));
        let bad = document(vec![
            json!({ "id": "l_1", "kind": "image", "src": "assets/logo.png" }),
            json!({ "id": "l_2", "kind": "image", "src": "assets/missing.png" }),
        ]);
        let error = check_images(&bad, &root).unwrap_err();
        assert!(error.starts_with("layers[1].src names no image in the project"), "{error}");
        let mut changed = png.clone();
        changed.extend_from_slice(b"\0\0\0\0\0\0\0\0");
        std::fs::write(root.join("assets/logo.png"), &changed).unwrap();
        let again = cache.load("assets/logo.png").unwrap();
        assert_ne!(again.stamp, image.stamp, "a rewritten file is read again");
        assert_eq!(again.bytes.len(), changed.len());
    }

    #[test]
    fn a_vanished_image_is_listed_with_its_layer_and_hides_like_the_hide_list() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let root = dir.path().canonicalize().expect("the root");
        std::fs::create_dir_all(root.join("assets")).unwrap();
        std::fs::write(root.join("assets/logo.png"), tiny_png()).unwrap();
        let (_, engine) = engine();
        let logo = json!({ "id": "l_1", "kind": "image", "src": "assets/logo.png", "x": 10, "y": 10, "width": 40, "height": 20 });
        let card = json!({ "id": "l_2", "kind": "shape", "shape": "rect", "x": 100, "y": 100, "width": 40, "height": 40, "fill": "#ff8800" });
        let doc = document(vec![
            logo.clone(),
            card.clone(),
            json!({ "id": "l_3", "kind": "image", "src": "assets/gone.png", "x": 60, "y": 60, "width": 40, "height": 20 }),
        ]);
        let cache = ImageCache::new(&root);
        let missing = missing_images(&doc, &cache);
        assert_eq!(missing.len(), 1, "only the vanished file is listed");
        assert_eq!(missing[0].id, "l_3");
        assert!(
            missing[0].message.starts_with("layers[2].src names no image in the project: assets/gone.png:"),
            "{}",
            missing[0].message
        );
        assert_eq!(check_images(&doc, &root), Err(missing[0].message.clone()), "render, still and check still refuse");
        let hidden: Vec<String> = missing.iter().map(|missing| missing.id.clone()).collect();
        let with_gone = overlay(&doc, 3, 200.0, 100.0, 1.0, &engine, &cache, &hidden).unwrap();
        let without = overlay(&document(vec![logo, card]), 3, 200.0, 100.0, 1.0, &engine, &cache, &[]).unwrap();
        assert_eq!(with_gone.hash(), without.hash(), "a vanished image paints as if its layer were hidden");
        assert!(cache.exists("assets/logo.png").is_ok() && cache.exists("assets/gone.png").is_err());

        std::fs::remove_file(root.join("assets/logo.png")).unwrap();
        let missing = missing_images(&doc, &cache);
        assert_eq!(
            missing.iter().map(|missing| missing.id.as_str()).collect::<Vec<_>>(),
            ["l_1", "l_3"],
            "the first broken layer comes first"
        );
        assert!(
            missing[0].message.starts_with("layers[0].src names no image in the project: assets/logo.png"),
            "{}",
            missing[0].message
        );
        std::fs::write(root.join("assets/logo.png"), tiny_png()).unwrap();
        assert_eq!(missing_images(&doc, &cache).len(), 1, "a restored file clears its layer");
    }

    fn tiny_png() -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, 2, 2);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255])
            .unwrap();
        out
    }

    #[test]
    fn hidden_ids_leave_the_other_layers_untouched() {
        let (_, engine) = engine();
        let doc = document(vec![
            json!({ "id": "l_1", "kind": "shape", "shape": "rect", "x": 4, "y": 4, "width": 20, "height": 20 }),
            json!({ "id": "l_2", "kind": "shape", "shape": "rect", "x": 60, "y": 4, "width": 20, "height": 20, "fill": "#ff8800" }),
        ]);
        let all = overlay_of(&doc, 3, 1.0, &engine);
        let hidden = overlay(&doc, 3, 200.0, 100.0, 1.0, &engine, &no_images(), &["l_2".to_owned()]).unwrap();
        assert_eq!(kinds(&hidden).iter().filter(|kind| **kind == "fill-rrect").count(), 1, "{:?}", kinds(&hidden));
        assert_eq!(kinds(&all).iter().filter(|kind| **kind == "fill-rrect").count(), 2);
        let only =
            overlay(&doc, 3, 200.0, 100.0, 1.0, &engine, &no_images(), &["l_2".to_owned(), "l_1".to_owned()]).unwrap();
        assert_eq!(only.len(), 0, "every layer hidden paints nothing");
        assert_eq!(
            hidden.hash(),
            overlay(&doc, 3, 200.0, 100.0, 1.0, &engine, &no_images(), &["l_2".to_owned()]).unwrap().hash()
        );
        assert_ne!(hidden.hash(), all.hash());
    }

    #[test]
    fn hide_lists_up_to_sixteen_layer_ids() {
        assert_eq!(parse_hide(""), Some(Vec::new()));
        assert_eq!(parse_hide("scale=0.5"), Some(Vec::new()));
        assert_eq!(parse_hide("hide=l_1,l_2"), Some(vec!["l_1".to_owned(), "l_2".to_owned()]));
        assert_eq!(parse_hide("hide=a"), Some(vec!["a".to_owned()]));
        assert_eq!(parse_hide("hide=l_1,l_1"), Some(vec!["l_1".to_owned()]), "duplicates collapse");
        assert!(valid_layer_id(&"a".repeat(64)) && !valid_layer_id(&"a".repeat(65)));
        for bad in [
            "hide=l_1,",
            "hide=l_1;;l_2",
            "hide=l l",
            "hide=../../etc",
            "hide=%20",
            "hide=l_1,l_2,l_3,l_4,l_5,l_6,l_7,l_8,l_9,l_10,l_11,l_12,l_13,l_14,l_15,l_16,l_17",
        ] {
            assert_eq!(parse_hide(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_badge_with_empty_text_paints_nothing_in_the_overlay_and_the_tsx() {
        let (fonts, engine) = engine();
        let doc = document(vec![
            json!({ "id": "l_1", "kind": "badge", "name": "Hollow", "text": "" }),
            json!({ "id": "l_2", "kind": "badge", "name": "Label", "text": "NEW" }),
        ]);
        let both = overlay_of(&doc, 0, 1.0, &engine);
        let painted: Vec<&str> = kinds(&both).into_iter().filter(|kind| !matches!(*kind, "save" | "restore")).collect();
        assert_eq!(painted, ["fill-rrect", "text"], "only the badge with text paints");
        let labelled = document(vec![json!({ "id": "l_2", "kind": "badge", "name": "Label", "text": "NEW" })]);
        assert_eq!(
            paint(&both, &fonts),
            paint(&overlay_of(&labelled, 0, 1.0, &engine), &fonts),
            "the empty badge leaves no box"
        );
        let tsx = to_tsx(&doc, 320, 180, &engine);
        let hollow = tsx.split("function Layer_Hollow").nth(1).unwrap().split("function Layer_Label").next().unwrap();
        assert!(
            hollow.contains(r#"{""}"#) && !hollow.contains("backgroundColor") && !hollow.contains("padding"),
            "{hollow}"
        );
    }

    #[test]
    fn measured_reports_the_badge_and_text_sizes_the_overlay_paints() {
        let (_, engine) = engine();
        let doc = document(vec![
            json!({ "id": "l_1", "kind": "badge", "text": "NEW", "padding": 30 }),
            json!({ "id": "l_2", "kind": "badge", "text": "A longer badge label that wraps", "padding": 12, "maxWidth": 160 }),
            json!({ "id": "l_3", "kind": "text", "text": "First line\nSecond line", "width": 300, "fontSize": 28 }),
            json!({ "id": "l_4", "kind": "text", "text": "A line that is wrapped by a max width", "width": 300, "fontSize": 32, "maxWidth": 180 }),
            json!({ "id": "l_5", "kind": "shape", "shape": "rect" }),
        ]);
        let sizes = measured(&doc, &engine);
        assert_eq!(sizes.len(), 4, "shapes are not measured");
        assert_eq!(sizes["l_1"], badge_size(&doc.layers[0], &engine));
        assert_eq!(sizes["l_1"].0, 360.0, "the badge keeps its minimum width");
        assert!(sizes["l_1"].1 > 56.0, "the padding grows the badge: {:?}", sizes["l_1"]);
        let wrapped = sizes["l_2"];
        assert!(wrapped.0 <= 160.0 && wrapped.1 > 56.0 + 24.0, "a badge wraps at maxWidth: {wrapped:?}");
        assert!(sizes["l_3"].0 <= 300.0 && sizes["l_3"].1 > 56.0, "two lines are taller than one: {:?}", sizes["l_3"]);
        assert!(
            sizes["l_4"].0 <= 180.0 && sizes["l_4"].1 > sizes["l_3"].1,
            "the text wraps at maxWidth: {:?}",
            sizes["l_4"]
        );
        let single = measured(
            &document(vec![json!({ "id": "l_1", "kind": "text", "text": "First line", "width": 300, "fontSize": 28 })]),
            &engine,
        );
        assert!(single["l_1"].1 < sizes["l_3"].1);
    }

    #[test]
    fn component_names_come_from_the_layer_names_and_never_collide() {
        let doc = document(vec![
            json!({ "id": "l_ab12", "kind": "text", "name": "Headline" }),
            json!({ "id": "l_2", "kind": "text", "name": "My Box!" }),
            json!({ "id": "l_3", "kind": "text", "name": "My Box" }),
            json!({ "id": "l_4", "kind": "text", "name": "Headline" }),
            json!({ "id": "l_5", "kind": "text", "name": "///" }),
            json!({ "id": "l_6", "kind": "text", "name": "2B" }),
        ]);
        let layers: Vec<&Layer> = doc.layers.iter().collect();
        assert_eq!(
            component_names(&layers),
            vec!["Layer_Headline", "Layer_My_Box", "Layer_My_Box_2", "Layer_Headline_2", "Layer_Unnamed", "Layer_2B"]
        );
        let tsx = to_tsx(&doc, 320, 180, &engine().1);
        assert!(tsx.contains("function Layer_My_Box_2()") && !tsx.contains("Layer_l_"), "{tsx}");
    }

    #[test]
    fn a_corner_radius_and_the_stroke_follow_the_pixel_ratio() {
        let (_, engine) = engine();
        let doc = document(vec![
            json!({ "id": "l_1", "kind": "shape", "shape": "rect", "x": 0, "y": 0, "width": 40, "height": 40, "radius": 60, "stroke": "#000000", "strokeWidth": 4 }),
        ]);
        for (scale, expected) in [(0.5, 10.0), (1.0, 20.0), (2.0, 40.0)] {
            let list = overlay_of(&doc, 0, scale, &engine);
            let fill = list
                .items()
                .iter()
                .find_map(|item| match item {
                    DisplayItem::FillRRect { radii, .. } => Some(radii.top_left),
                    _ => None,
                })
                .expect("a rounded fill");
            assert_eq!(fill, expected, "scale {scale}");
            let stroke = list
                .items()
                .iter()
                .find_map(|item| match item {
                    DisplayItem::StrokeRRect { stroke, .. } => Some(stroke.widths[0]),
                    _ => None,
                })
                .expect("a stroke");
            assert_eq!(stroke, 4.0 * scale);
        }
        let badge = document(vec![json!({ "id": "l_1", "kind": "badge", "text": "NEW", "radius": 20, "padding": 2 })]);
        let list = overlay_of(&badge, 0, 2.0, &engine);
        let radii = list
            .items()
            .iter()
            .find_map(|item| match item {
                DisplayItem::FillRRect { radii, .. } => Some(radii.top_left),
                _ => None,
            })
            .expect("a rounded badge");
        assert_eq!(radii, 40.0, "the radius is in points, doubled at pixel ratio 2");
        let clamped =
            document(vec![json!({ "id": "l_1", "kind": "badge", "text": "NEW", "radius": 30, "padding": 2 })]);
        let list = overlay_of(&clamped, 0, 2.0, &engine);
        let radii = list
            .items()
            .iter()
            .find_map(|item| match item {
                DisplayItem::FillRRect { radii, .. } => Some(radii.top_left),
                _ => None,
            })
            .expect("a rounded badge");
        assert_eq!(radii, 56.0, "a badge clamps the radius to half its measured height");
    }

    #[test]
    fn a_text_block_is_centred_even_when_it_overflows_its_box() {
        let (_, engine) = engine();
        let doc = document(vec![
            json!({ "id": "l_1", "kind": "text", "text": "One\nTwo\nThree\nFour", "x": 10, "y": 20, "width": 300, "height": 60, "fontSize": 32 }),
        ]);
        let list = overlay_of(&doc, 0, 2.0, &engine);
        let text = list
            .items()
            .iter()
            .find_map(|item| match item {
                DisplayItem::Text(text) => Some((text.origin.y, text.size.height, text.center_y)),
                _ => None,
            })
            .expect("a text item");
        assert!(!text.2, "the overlay centres the block itself");
        assert!(text.0 < 40.0, "a block taller than its 60 pt box starts above the box: {:?}", text);
    }

    #[test]
    fn keyframes_are_sorted_and_static_values_win_without_them() {
        let doc = document(vec![json!({
            "id": "l_1", "kind": "text", "x": 50,
            "keyframes": { "x": [
                { "frame": 24, "value": 400, "easing": "linear" },
                { "frame": 0, "value": 100, "easing": "easeOut" }
            ] }
        })]);
        let x = &doc.layers[0].keyframes.x;
        assert_eq!(
            x.iter().map(|keyframe| (keyframe.frame, keyframe.value, keyframe.easing)).collect::<Vec<_>>(),
            vec![(0, 100.0, Easing::EaseOut), (24, 400.0, Easing::Linear)]
        );
        assert_eq!(sample(x, 0, 50.0), 100.0);
        assert_eq!(sample(x, 12, 50.0), 100.0 + 300.0 * ease(Easing::EaseOut, 0.5));
        assert_eq!(sample(x, 24, 50.0), 400.0);
        assert_eq!(sample(x, 40, 50.0), 400.0);
        assert_eq!(sample(&doc.layers[0].keyframes.y, 3, 50.0), 50.0, "no keyframes keeps the static value");
        assert_eq!(doc.to_value()["layers"][0]["keyframes"]["x"][0]["frame"], 0);
    }

    #[test]
    fn easing_matches_the_contract_formulas() {
        assert_eq!(ease(Easing::Linear, 0.5), 0.5);
        assert_eq!(ease(Easing::EaseIn, 0.0), 0.0);
        assert_eq!(ease(Easing::EaseIn, 0.5), 0.125);
        assert_eq!(ease(Easing::EaseIn, 1.0), 1.0);
        assert_eq!(ease(Easing::EaseOut, 0.0), 0.0);
        assert_eq!(ease(Easing::EaseOut, 0.5), 0.875);
        assert_eq!(ease(Easing::EaseOut, 1.0), 1.0);
        assert_eq!(ease(Easing::EaseInOut, 0.0), 0.0);
        assert_eq!(ease(Easing::EaseInOut, 0.25), 0.0625);
        assert_eq!(ease(Easing::EaseInOut, 0.5), 0.5);
        assert_eq!(ease(Easing::EaseInOut, 0.75), 1.0 - 0.125 / 2.0);
        assert_eq!(ease(Easing::EaseInOut, 1.0), 1.0);
        assert_eq!(ease(Easing::Spring, 0.0), 0.0);
        assert_eq!(ease(Easing::Spring, 1.0), 1.0);
        let spring = ease(Easing::Spring, 0.5);
        assert!((spring - 1.0).abs() < 0.06, "spring at 0.5 is {spring}");
        assert!(ease(Easing::Spring, 0.4) > 1.0, "the spring overshoots");
    }

    #[test]
    fn transition_progress_runs_over_the_window_and_reverses_for_out() {
        let transition = Transition { kind: TransitionKind::Fade, duration: 6, easing: Easing::Linear };
        assert_eq!(transition_progress(&transition, 0, 20, false), Some(0.0));
        assert_eq!(transition_progress(&transition, 3, 20, false), Some(0.5));
        assert_eq!(transition_progress(&transition, 6, 20, false), None);
        assert_eq!(transition_progress(&transition, 13, 20, true), None);
        assert_eq!(transition_progress(&transition, 14, 20, true), Some(1.0));
        assert_eq!(transition_progress(&transition, 15, 20, true), Some(5.0 / 6.0));
        assert_eq!(transition_progress(&transition, 17, 20, true), Some(0.5));
        assert!((transition_progress(&transition, 19, 20, true).unwrap() - 1.0 / 6.0).abs() < 1e-6);
        assert_eq!(
            transition_progress(&Transition { duration: 40, ..transition }, 0, 20, true),
            Some(1.0),
            "clamped to the layer"
        );
        assert_eq!(transition_progress(&Transition { duration: 40, ..transition }, 10, 20, true), Some(0.5));
    }

    #[test]
    fn the_overlay_changes_over_the_keyframes_and_a_slide_and_is_stable() {
        let (_fonts, engine) = engine();
        let doc = document(vec![json!({
            "id": "l_1", "kind": "text", "text": "Headline", "x": 20, "y": 40,
            "keyframes": { "x": [{ "frame": 0, "value": 20, "easing": "easeOut" }, { "frame": 24, "value": 220, "easing": "linear" }] },
            "transitionIn": { "kind": "slideUp", "duration": 12, "easing": "easeOut" }
        })]);
        let lists = [0, 6, 12].map(|frame| overlay_of(&doc, frame, 1.0, &engine));
        assert_eq!(lists[0].len(), 0, "a slide at p = 0 is fully transparent");
        let hashes: Vec<[u8; 32]> = lists.iter().map(DisplayList::hash).collect();
        assert_ne!(hashes[1], hashes[2]);
        let again = overlay_of(&doc, 6, 1.0, &engine);
        assert_eq!(again.hash(), hashes[1], "the same inputs give the same list");
        assert_eq!(format!("{:?}", again.items()), format!("{:?}", lists[1].items()));
        let six = place(&doc.layers[0], 6, 320.0, 180.0, &engine).unwrap();
        assert!((six.top - (40.0 + 0.125 * 140.0)).abs() < 1e-4, "{:?}", six.top);
        assert!((six.left - (20.0 + 200.0 * ease(Easing::EaseOut, 0.25))).abs() < 1e-4, "{:?}", six.left);
        assert!((six.opacity - 1.0).abs() < 1e-6);
    }

    #[test]
    fn slide_down_and_slide_right_start_beyond_the_opposite_edges() {
        let (_, engine) = engine();
        let doc = document(vec![json!({
            "id": "l_1", "kind": "shape", "shape": "rect", "x": 50, "y": 60, "width": 80, "height": 40,
            "transitionIn": { "kind": "slideDown", "duration": 4, "easing": "linear" },
            "transitionOut": { "kind": "slideRight", "duration": 4, "easing": "linear" }
        })]);
        let down = place(&doc.layers[0], 1, 320.0, 180.0, &engine).unwrap();
        assert!((down.top - (60.0 - 0.75 * 100.0)).abs() < 1e-4, "{:?}", down);
        assert!((down.left - 50.0).abs() < 1e-4 && (down.opacity - 0.5).abs() < 1e-6, "{:?}", down);
        let right = place(&doc.layers[0], 30 - 2, 320.0, 180.0, &engine).unwrap();
        assert!((right.left - (50.0 - 0.5 * 130.0)).abs() < 1e-4, "{:?}", right);
        assert!((right.top - 60.0).abs() < 1e-4, "{:?}", right);
    }

    #[test]
    fn compositing_is_bit_identical_and_leaves_the_frame_alone_when_nothing_is_visible() {
        let (fonts, engine) = engine();
        let mut base = DisplayList::new(DSize::new(64.0, 48.0), 1.0, Rgba::new(10, 20, 30, 255));
        base.push(DisplayItem::FillRect { rect: Rect::new(4.0, 4.0, 32.0, 24.0), paint: Paint::solid(Rgba::WHITE) });
        let doc = document(vec![
            json!({ "id": "l_1", "kind": "shape", "shape": "rect", "from": 4, "x": 8, "y": 8, "width": 40, "height": 20 }),
        ]);
        let merged = composite(&base, &overlay_of(&doc, 5, 1.0, &engine));
        assert_eq!(merged.len(), base.len() + 3);
        let first = paint(&merged, &fonts);
        let second = paint(&composite(&base, &overlay_of(&doc, 5, 1.0, &engine)), &fonts);
        assert_eq!(first, second, "two composites give the same pixels");
        assert_ne!(first, paint(&base, &fonts), "the layer changes the frame");
        for untouched in [
            composite(&base, &overlay_of(&EditDocument::default(), 5, 1.0, &engine)),
            composite(&base, &overlay_of(&doc, 3, 1.0, &engine)),
            composite(&base, &overlay_of(&doc, 4 + 30, 1.0, &engine)),
        ] {
            assert_eq!(untouched.len(), base.len());
            assert_eq!(paint(&untouched, &fonts), paint(&base, &fonts));
        }
        let empty_text = document(vec![json!({ "id": "l_1", "kind": "text", "text": "" })]);
        assert_eq!(overlay_of(&empty_text, 0, 1.0, &engine).len(), 0, "an empty text paints nothing");
    }

    #[test]
    fn every_kind_paints_and_the_shadow_stroke_gradient_blend_and_backdrop_reach_the_list() {
        let (fonts, engine) = engine();
        let doc = document(vec![
            json!({ "id": "l_1", "kind": "badge", "text": "New", "x": 4, "y": 4, "shadow": { "color": "#00000080", "x": 2, "y": 3, "blur": 4 }, "stroke": "#ff8800", "strokeWidth": 2 }),
            json!({ "id": "l_2", "kind": "shape", "shape": "arrow", "x": 4, "y": 40, "width": 100, "height": 20 }),
            json!({ "id": "l_3", "kind": "shape", "shape": "star", "x": 120, "y": 4, "width": 60, "height": 60, "rotation": 15, "scale": 1.5, "transitionIn": { "kind": "wipe", "duration": 6 } }),
            json!({ "id": "l_4", "kind": "text", "text": "Blurred", "transitionIn": { "kind": "blur", "duration": 6 }, "opacity": 0.5 }),
            json!({ "id": "l_5", "kind": "text", "text": "Hidden", "visible": false }),
            json!({ "id": "l_6", "kind": "shape", "shape": "ellipse", "transitionIn": { "kind": "circleIris", "duration": 6 }, "shadow": { "color": "#ff0000", "x": 0, "y": 0, "blur": 8 } }),
            json!({ "id": "l_7", "kind": "shape", "shape": "rect", "x": 180, "y": 4, "width": 16, "height": 16, "fill": { "angle": 90, "stops": [{ "at": 0, "color": "#ff0000" }, { "at": 1, "color": "#0000ff" }] }, "blend": "multiply", "backdropBlur": 4 }),
        ]);
        for frame in [0, 2, 5] {
            let list = overlay_of(&doc, frame, 2.0, &engine);
            let pixels = paint(&list, &fonts);
            assert_eq!(pixels.len(), 400 * 200 * 4);
            let again = paint(&overlay_of(&doc, frame, 2.0, &engine), &fonts);
            assert_eq!(pixels, again, "frame {frame}");
        }
        let list = overlay_of(&doc, 2, 2.0, &engine);
        let kinds = kinds(&list);
        for kind in [
            "shadow",
            "text",
            "canvas",
            "stroke",
            "concat",
            "clip-rect",
            "clip-path",
            "alpha",
            "blur",
            "drop-shadow",
            "fill-rrect",
            "blend",
            "backdrop",
            "clip-rrect",
        ] {
            assert!(kinds.contains(&kind), "{kind} is painted: {kinds:?}");
        }
        assert!(!kinds.contains(&"other"), "{kinds:?}");
        let gradient = list
            .items()
            .iter()
            .find_map(|item| match item {
                DisplayItem::FillRRect { paint: Paint::Linear(gradient), .. } => Some(gradient.clone()),
                _ => None,
            })
            .expect("a linear gradient");
        assert_eq!(gradient.stops.len(), 2);
        assert!(
            gradient.start.x < gradient.end.x && (gradient.start.y - gradient.end.y).abs() < 1e-4,
            "90deg runs left to right: {:?} {:?}",
            gradient.start,
            gradient.end
        );
        let blurred = place(&doc.layers[3], 3, 200.0, 100.0, &engine).unwrap();
        assert!(
            (blurred.blur - 24.0 * (1.0 - ease(Easing::EaseOut, 0.5))).abs() < 1e-4,
            "sigma 24 at the eased p = 0.5: {:?}",
            blurred.blur
        );
        let backdrop = list.items().iter().position(|item| matches!(item, DisplayItem::BackdropFilter { .. })).unwrap();
        let alpha = list.items().iter().position(|item| matches!(item, DisplayItem::SaveLayerBlend { .. })).unwrap();
        assert!(backdrop < alpha, "the backdrop is drawn outside the blend layer");
    }

    fn backdrop_document() -> EditDocument {
        document(vec![
            json!({ "id": "l_1", "kind": "shape", "shape": "rect", "x": 20, "y": 10, "width": 80, "height": 40, "fill": "#ffffff33", "stroke": "#ffffff80", "strokeWidth": 2, "radius": 12, "rotation": 10, "scale": 1.1, "backdropBlur": 12, "shadow": { "color": "#00000080", "x": 4, "y": 6, "blur": 8 } }),
            json!({ "id": "l_2", "kind": "badge", "text": "NEW", "x": 20, "y": 70, "padding": 8, "backdropBlur": 6, "shadow": { "color": "#ff0000", "x": 0, "y": 2, "blur": 4 } }),
            json!({ "id": "l_3", "kind": "shape", "shape": "rect", "x": 120, "y": 10, "width": 40, "height": 40, "fill": "#ff8800", "transitionIn": { "kind": "wipe", "duration": 6 }, "opacity": 0.5, "blur": 2, "blend": "multiply", "backdropBlur": 4 }),
        ])
    }

    #[test]
    fn a_backdrop_blur_layer_closes_its_group_so_no_save_or_rounded_clip_leaks_into_later_items() {
        let (_, engine) = engine();
        let doc = backdrop_document();
        for frame in [0, 3] {
            let list = overlay_of(&doc, frame, 1.0, &engine);
            let mut depth = 0usize;
            let mut rounded: Vec<bool> = Vec::new();
            for item in list.items() {
                match item {
                    DisplayItem::Save
                    | DisplayItem::SaveLayerAlpha { .. }
                    | DisplayItem::SaveLayerFilter { .. }
                    | DisplayItem::SaveLayerBlend { .. }
                    | DisplayItem::BackdropFilter { .. }
                    | DisplayItem::SaveLayerShader { .. } => {
                        depth += 1;
                        rounded.push(false);
                    }
                    DisplayItem::Restore | DisplayItem::RestoreLayer => {
                        depth =
                            depth.checked_sub(1).unwrap_or_else(|| panic!("frame {frame}: a Restore closes nothing"));
                        rounded.pop();
                    }
                    DisplayItem::ClipRRect { .. } => {
                        *rounded.last_mut().expect("a clip inside an open group") = true;
                    }
                    DisplayItem::BoxShadow(_)
                    | DisplayItem::StrokeRRect { .. }
                    | DisplayItem::FillRRect { .. }
                    | DisplayItem::FillRect { .. } => {
                        assert!(
                            !rounded.iter().any(|set| *set),
                            "frame {frame}: the backdrop's rounded clip is still active at {item:?}"
                        );
                    }
                    _ => {}
                }
            }
            assert_eq!(depth, 0, "frame {frame}: the list ends {depth} saves deep");
            let kinds = kinds(&list);
            assert!(
                kinds.contains(&"backdrop") && kinds.contains(&"clip-rrect") && kinds.contains(&"shadow"),
                "{kinds:?}"
            );
        }
    }

    #[test]
    fn a_backdrop_blur_frame_painted_after_another_frame_on_the_same_painter_is_the_fresh_frame() {
        let (fonts, engine) = engine();
        let doc = backdrop_document();
        let fresh = paint(&overlay_of(&doc, 3, 1.0, &engine), &fonts);
        let mut reused = vec![0; fresh.len()];
        let mut painter = Painter::new();
        painter.set_font_registry(fonts.clone());
        painter.paint(&overlay_of(&doc, 0, 1.0, &engine), &mut reused).expect("paints frame 0");
        painter.paint(&overlay_of(&doc, 3, 1.0, &engine), &mut reused).expect("paints frame 3");
        assert_eq!(reused, fresh, "frame 3 after frame 0 on one painter is the frame a fresh painter makes");
    }

    #[test]
    fn a_null_fill_stroke_radius_or_padding_clears_the_default_and_round_trips() {
        let (fonts, engine) = engine();
        let doc = document(vec![
            json!({ "id": "l_1", "kind": "shape", "name": "Outlined", "shape": "rect", "x": 10, "y": 10, "width": 40, "height": 20, "fill": null, "stroke": "#0b0d11", "strokeWidth": 3, "radius": null }),
            json!({ "id": "l_2", "kind": "badge", "name": "Tag", "text": "NEW", "x": 10, "y": 40, "fill": null, "padding": null, "radius": null }),
            json!({ "id": "l_3", "kind": "shape", "name": "Bare", "shape": "rect", "x": 10, "y": 60, "width": 40, "height": 20, "fill": null, "stroke": null, "shadow": null, "transitionIn": null }),
            json!({ "id": "l_4", "kind": "shape", "name": "Shadowed", "shape": "rect", "x": 60, "y": 10, "width": 40, "height": 20, "fill": null, "shadow": { "color": "#00000080", "x": 2, "y": 3, "blur": 4 } }),
            json!({ "id": "l_5", "kind": "shape", "name": "Ring", "shape": "ellipse", "x": 120, "y": 10, "width": 40, "height": 20, "fill": null, "stroke": "#ff8800", "strokeWidth": 2 }),
        ]);
        let outlined = &doc.layers[0];
        let outlined_box = outlined.box_style.as_ref().unwrap();
        assert!(outlined_box.fill.is_none(), "null clears the fill");
        assert_eq!((outlined_box.stroke, outlined_box.radius), (Some(Color(0x0b0d11ff)), Some(0.0)));
        assert_eq!(outlined.to_value()["fill"], Value::Null, "a cleared fill is written as null");
        assert_eq!(outlined.to_value()["radius"], 0, "a null radius is no radius");
        let tag = &doc.layers[1];
        assert_eq!(tag.box_style.as_ref().unwrap().fill, None, "a badge loses its plate");
        assert_eq!(tag.padding, Some(0.0), "a null padding is 0");
        assert_eq!((tag.to_value()["fill"].clone(), tag.to_value()["padding"].clone()), (Value::Null, json!(0)));
        let bare = &doc.layers[2];
        assert!(bare.box_style.as_ref().unwrap().fill.is_none() && bare.box_style.as_ref().unwrap().stroke.is_none());
        assert!(bare.shadow.is_none() && bare.transition_in.is_none() && bare.transition_out.is_none());
        assert_eq!((bare.to_value()["fill"].clone(), bare.to_value()["stroke"].clone()), (Value::Null, Value::Null));
        assert_eq!(EditDocument::from_value(&doc.to_value(), 30.0).unwrap(), doc, "the cleared fields round-trip");
        assert!(
            EditDocument::from_value(
                &json!({ "layers": [{ "id": "l_1", "kind": "text", "keyframes": { "x": null } }] }),
                30.0
            )
            .is_err(),
            "a null keyframe list stays refused"
        );

        let list = overlay_of(&doc, 0, 1.0, &engine);
        let kinds = kinds(&list);
        for kind in ["stroke", "shadow", "text", "canvas"] {
            assert!(kinds.contains(&kind), "{kind} is painted without a fill: {kinds:?}");
        }
        assert!(!kinds.contains(&"fill-rrect") && !kinds.contains(&"fill-rect"), "nothing is filled: {kinds:?}");
        let pixels = paint(&list, &fonts);
        let at =
            |x: usize, y: usize| -> [u8; 4] { pixels[(y * 200 + x) * 4..(y * 200 + x) * 4 + 4].try_into().unwrap() };
        assert_eq!(at(29, 19), [0, 0, 0, 0], "the outlined rect's centre is left to the composition");
        assert_eq!(at(11, 19), [0x0b, 0x0d, 0x11, 255], "its 3 pt stroke is painted");
        assert_eq!(at(29, 69), [0, 0, 0, 0], "a rect with no fill and no stroke paints nothing");
        assert_eq!(at(79, 19)[3], 128, "a rect with no fill still paints its shadow: {:?}", at(79, 19));
        assert_eq!(at(139, 19), [0, 0, 0, 0], "the ring's centre is left to the composition");
        assert_eq!(at(120, 20), [255, 136, 0, 255], "the ring's 2 pt stroke is painted: {:?}", at(120, 20));

        let tsx = to_tsx(&doc, 320, 180, &engine);
        let component = |name: &str| {
            tsx.split(&format!("function Layer_{name}()")).nth(1).expect(name).split("\n}\n").next().unwrap().to_owned()
        };
        let outlined = component("Outlined");
        assert!(outlined.contains("borderWidth: 3,") && outlined.contains("borderColor: \"#0b0d11\","), "{outlined}");
        assert!(outlined.contains("borderRadius: 0,"), "{outlined}");
        assert!(!outlined.contains("backgroundColor") && !outlined.contains("backgroundImage"), "{outlined}");
        let tag = component("Tag");
        assert!(tag.contains("<Text") && tag.contains("padding: 0,") && !tag.contains("backgroundColor"), "{tag}");
        assert!(!component("Bare").contains("backgroundColor") && !component("Shadowed").contains("backgroundColor"));
        assert!(component("Ring").contains("<Ellipse fill=\"none\""), "{}", component("Ring"));
    }

    #[test]
    fn both_clips_of_a_layer_are_intersected() {
        let (_, engine) = engine();
        let doc = document(vec![json!({
            "id": "l_1", "kind": "shape", "shape": "rect", "x": 0, "y": 0, "width": 80, "height": 40, "duration": 8,
            "transitionIn": { "kind": "wipe", "duration": 6, "easing": "linear" },
            "transitionOut": { "kind": "wipe", "duration": 6, "easing": "linear" }
        })]);
        let placed = place(&doc.layers[0], 3, 320.0, 180.0, &engine).unwrap();
        assert_eq!(placed.clips, [Some(Clip::Wipe(0.5)), Some(Clip::Wipe(5.0 / 6.0))]);
        let list = overlay_of(&doc, 3, 1.0, &engine);
        assert_eq!(kinds(&list).iter().filter(|kind| **kind == "clip-rect").count(), 2, "{:?}", kinds(&list));
        let tsx = to_tsx(&doc, 320, 180, &engine);
        assert!(
            tsx.contains("clipPath: `inset(0 ${(1 - enter()) * 100}% 0 0)`")
                && tsx.contains("clipPath: `inset(0 ${(1 - leave()) * 100}% 0 0)`"),
            "{tsx}"
        );
        assert_eq!(place(&doc.layers[0], 0, 320.0, 180.0, &engine), None, "a wipe at p = 0 hides the layer");
    }

    #[test]
    fn an_image_layer_paints_through_the_store_with_its_intrinsic_size() {
        let dir = tempfile::tempdir().expect("a temp dir");
        std::fs::create_dir_all(dir.path().join("assets")).unwrap();
        std::fs::write(dir.path().join("assets/logo.png"), tiny_png()).unwrap();
        let images = ImageCache::new(dir.path());
        let (_, engine) = engine();
        let doc = document(vec![
            json!({ "id": "l_1", "kind": "image", "src": "assets/logo.png", "x": 4, "y": 4, "width": 40, "height": 20, "fit": "cover", "stroke": "#000000", "strokeWidth": 2, "radius": 6 }),
        ]);
        let list = overlay(&doc, 0, 200.0, 100.0, 2.0, &engine, &images, &[]).expect("an overlay");
        let kinds = kinds(&list);
        assert!(kinds.contains(&"image") && kinds.contains(&"stroke"), "{kinds:?}");
        let image = list
            .items()
            .iter()
            .find_map(|item| match item {
                DisplayItem::Image(image) => Some(image.clone()),
                _ => None,
            })
            .expect("an image item");
        assert_eq!(image.fit, ImageFit::Cover);
        assert_eq!(image.natural_size, Some(DSize::new(4.0, 4.0)), "2 px at pixel ratio 2");
        assert_eq!(
            (image.rect.x, image.rect.y, image.rect.width, image.rect.height),
            (12.0, 12.0, 72.0, 32.0),
            "the content box sits inside the 2 pt border"
        );
        assert_eq!(image.radii.top_left, 8.0, "the radius loses the border");
        assert_eq!(image.data.as_deref(), Some(tiny_png().as_slice()));
        assert!(image.key.starts_with("assets/logo.png@"));
        assert!(
            overlay(&doc, 0, 200.0, 100.0, 1.0, &engine, &ImageCache::new(std::env::temp_dir()), &[]).is_err(),
            "a missing file is an error"
        );
    }

    #[test]
    fn the_sidecar_round_trips_every_composition() {
        let first = document(vec![layer("text", "l_1")]);
        let second = document(vec![layer("badge", "l_2")]);
        let mut compositions =
            BTreeMap::from([("animated".to_owned(), first.clone()), ("still".to_owned(), second.clone())]);
        let text = EditDocument::sidecar_value(&compositions).to_string();
        let loaded = EditDocument::read_sidecar(&text, |_| 30.0).expect("reads");
        assert_eq!(loaded, compositions);
        assert!(EditDocument::read_sidecar("{\"format\": 2, \"compositions\": {}}", |_| 30.0).is_err());
        assert!(EditDocument::read_sidecar("{\"compositions\": {}}", |_| 30.0).is_err());
        assert!(EditDocument::read_sidecar("{", |_| 30.0).is_err());
        compositions.clear();
        assert_eq!(
            EditDocument::read_sidecar(&EditDocument::sidecar_value(&compositions).to_string(), |_| 30.0)
                .unwrap()
                .len(),
            0
        );
    }

    #[test]
    fn the_tsx_export_names_each_layer_and_its_keyframes() {
        let (_, engine) = engine();
        let doc = document(vec![
            json!({
                "id": "l_ab12", "kind": "text", "name": "Headline", "text": "Hi\nthere", "from": 3, "x": 10,
                "keyframes": { "x": [{ "frame": 0, "value": 10, "easing": "easeOut" }, { "frame": 24, "value": 110 }] },
                "transitionIn": { "kind": "slideUp", "duration": 12, "easing": "spring" }
            }),
            json!({ "id": "9l", "kind": "shape", "name": "Star", "shape": "star", "scale": 1.5, "duration": 31, "shadow": { "color": "#00000080", "x": 2, "y": 3, "blur": 4 },
                     "keyframes": { "rotation": [{ "frame": 0, "value": 0 }, { "frame": 30, "value": 360, "easing": "spring" }] } }),
            json!({ "id": "l_3", "kind": "badge", "name": "Tag", "text": "New", "stroke": "#ff8800", "strokeWidth": 2, "shadow": { "color": "#00000040", "x": 0, "y": 4, "blur": 8 } }),
            json!({ "id": "l_4", "kind": "text", "name": "Hidden", "text": "Hidden", "visible": false }),
        ]);
        let tsx = to_tsx(&doc, 320, 180, &engine);
        assert_eq!(tsx.matches("<Sequence ").count(), 4, "{tsx}");
        for needle in [
            "function Layer_Headline()",
            "function Layer_Star()",
            "function Layer_Tag()",
            "function Layer_Hidden()",
            "import { Text, View } from \"nsh\";",
            "import { AbsoluteFill, Sequence, Easing, Star, interpolate, keyframes, useCurrentFrame } from \"supermotion\";",
            "const xAt = keyframes([{ at: 0, value: 10, easing: EASE.easeOut }, { at: 24, value: 110 }]);",
            "const enter = () => interpolate(frame(), [0, 12], [0, 1], { easing: EASE.spring, extrapolateLeft: \"clamp\", extrapolateRight: \"clamp\" });",
            "left: xAt(frame())",
            "top: (1 - enter()) * 180,",
            "opacity: Math.max(0, Math.min(1, 2 * enter())),",
            "<Sequence from={3} durationInFrames={30} name={\"Headline\"}>",
            "transform: `rotate(${rotationAt(frame())}deg) scale(1.5)`",
            "const rotationAt = keyframes([{ at: 0, value: 0 }, { at: 30, value: 360, easing: EASE.spring }]);",
            "<Star fill=\"#86aaff\" cx={120} cy={120} outerRadius={120} innerRadius={54} points={5} stroke=\"none\" style={{ filter: \"drop-shadow(2px 3px 4px #00000080)\" }} />",
            "borderWidth: 2,",
            "borderColor: \"#ff8800\",",
            "boxShadow: \"0px 4px 8px #00000040\"",
            "<Text style={{ fontSize: 20, fontFamily: \"Inter\", fontWeight: 600, lineHeight: 24, textAlign: \"center\", color: \"#0b0d11\" }}>{\"New\"}</Text>",
            "export function StudioOverlay()",
        ] {
            assert!(tsx.contains(needle), "{needle:?} is missing from\n{tsx}");
        }
        let hidden = tsx.split("function Layer_Hidden()").nth(1).expect("the hidden layer");
        assert!(hidden.contains("display: \"none\","), "a hidden layer is exported switched off:\n{hidden}");
        let empty = to_tsx(&EditDocument::default(), 320, 180, &engine);
        assert!(empty.contains("return null;") && !empty.contains("import"));
    }

    #[test]
    fn the_tsx_export_carries_the_new_styles() {
        let (_, engine) = engine();
        let doc = document(vec![
            json!({ "id": "l_1", "kind": "shape", "name": "Gradient", "shape": "rect", "fill": { "angle": 90, "stops": [{ "at": 0, "color": "#ff0000" }, { "at": 1, "color": "#0000ff" }] }, "blend": "multiply", "blur": 2, "backdropBlur": 4 }),
            json!({ "id": "l_2", "kind": "image", "name": "Logo", "src": "assets/logo.png", "fit": "cover", "radius": 8, "stroke": "#0b0d11", "strokeWidth": 2 }),
            json!({ "id": "l_3", "kind": "shape", "name": "Arrow", "shape": "arrow", "stroke": "#ffffff", "headLength": 40, "headAngle": 20 }),
            json!({ "id": "l_4", "kind": "shape", "name": "Star", "shape": "star", "starPoints": 6, "starInner": 0.3 }),
            json!({ "id": "l_5", "kind": "text", "name": "Styled", "text": "Hi", "fontStyle": "italic", "textTransform": "uppercase", "textDecoration": "underline", "maxWidth": 120, "transitionIn": { "kind": "blur", "duration": 6, "easing": "easeIn" }, "transitionOut": { "kind": "fade", "duration": 6, "easing": "easeOut" } }),
            json!({ "id": "l_6", "kind": "shape", "name": "Ellipse", "shape": "ellipse", "stroke": "#ffffff", "strokeWidth": 0, "transitionIn": { "kind": "slideDown", "duration": 6 }, "transitionOut": { "kind": "slideRight", "duration": 6 } }),
            json!({ "id": "l_10", "kind": "shape", "name": "Placed", "shape": "rect", "x": 50, "y": 50, "transitionIn": { "kind": "slideDown", "duration": 6 } }),
            json!({ "id": "l_7", "kind": "shape", "name": "Box", "shape": "rect", "blur": 3, "transitionIn": { "kind": "blur", "duration": 6 }, "transitionOut": { "kind": "blur", "duration": 6 } }),
            json!({ "id": "l_8", "kind": "shape", "name": "Iris", "shape": "rect", "width": 160, "height": 60, "transitionIn": { "kind": "circleIris", "duration": 6 }, "transitionOut": { "kind": "wipe", "duration": 6 } }),
            json!({ "id": "l_9", "kind": "text", "name": "Empty", "text": "" }),
        ]);
        let tsx = to_tsx(&doc, 320, 180, &engine);
        for needle in [
            "import { AbsoluteFill, Sequence, Img, Arrow, Easing, Ellipse, Star, interpolate, useCurrentFrame } from \"supermotion\";",
            "backgroundImage: \"linear-gradient(90deg, #ff0000 0%, #0000ff 100%)\"",
            "mixBlendMode: \"multiply\"",
            "filter: \"blur(2px)\"",
            "backdropFilter: \"blur(4px)\"",
            "src=\"asset:/assets/logo.png\" style={{ width: \"100%\", height: \"100%\", objectFit: \"cover\", borderRadius: 6 }} />",
            "overflow: \"hidden\"",
            "<Arrow fill=\"none\" from={[0, 120]} to={[240, 120]} headLength={40} headAngle={20} stroke=\"#ffffff\" strokeWidth={4} cap=\"round\" join=\"round\" />",
            "<Star fill=\"#86aaff\" cx={120} cy={120} outerRadius={120} innerRadius={36} points={6} stroke=\"none\" />",
            "fontStyle: \"italic\",",
            "textTransform: \"uppercase\",",
            "textDecorationLine: \"underline\",",
            "width: 120,",
            "easeIn: Easing.in(Easing.cubic),",
            "{ easing: EASE.easeIn, extrapolateLeft",
            "<Ellipse fill=\"#86aaff\" cx={120} cy={120} radiusX={120} radiusY={120} stroke=\"none\" />",
            "top: -(1 - enter()) * 240,",
            "left: -(1 - leave()) * 240,",
            "top: 50 - (1 - enter()) * (50 + 240),",
            "filter: `blur(${(1 - enter()) * 24}px)`",
            "filter: `blur(${3 + (1 - enter()) * 24 + (1 - leave()) * 24}px)`",
            "<View style={{ position: \"absolute\", left: 80 - irisEnter(), top: 30 - irisEnter(), borderRadius: irisEnter(), width: irisEnter() * 2, height: irisEnter() * 2, overflow: \"hidden\" }}>",
            "<View style={{ position: \"absolute\", left: -80 + irisEnter(), top: -30 + irisEnter(), width: 160, height: 60, clipPath: `inset(0 ${(1 - leave()) * 100}% 0 0)` }}>",
            "<Text style={{ fontSize: 48, fontFamily: \"Inter\", fontWeight: 700, lineHeight: 57.600002, textAlign: \"left\", color: \"#ffffff\" }}>{\"\"}</Text>",
        ] {
            assert!(tsx.contains(needle), "{needle:?} is missing from\n{tsx}");
        }
        assert!(
            !tsx.contains("backgroundColor: \"#ff0000\"")
                && !tsx.contains("backgroundColor: \"#0000ff\"")
                && !tsx.contains("maxWidth"),
            "{tsx}"
        );
        let names: Vec<&str> = tsx
            .lines()
            .filter_map(|line| line.strip_prefix("function ").map(|rest| rest.split('(').next().unwrap()))
            .collect();
        assert_eq!(
            names,
            [
                "Layer_Gradient",
                "Layer_Logo",
                "Layer_Arrow",
                "Layer_Star",
                "Layer_Styled",
                "Layer_Ellipse",
                "Layer_Placed",
                "Layer_Box",
                "Layer_Iris",
                "Layer_Empty"
            ]
        );
    }

    #[test]
    fn an_arrow_head_taller_than_its_box_is_painted_in_full() {
        let (fonts, engine) = engine();
        let doc = document(vec![json!({
            "id": "l_1", "kind": "shape", "name": "Arrow", "shape": "arrow", "x": 0, "y": 100, "width": 200, "height": 48,
            "stroke": "#ff8800", "strokeWidth": 4, "headLength": 60, "headAngle": 45,
        })]);
        let list = overlay(&doc, 0, 320.0, 200.0, 1.0, &engine, &no_images(), &[]).expect("an overlay");
        let (x, y) = list
            .items()
            .iter()
            .find_map(|item| match item {
                DisplayItem::Translate { x, y } => Some((*x, *y)),
                _ => None,
            })
            .expect("the canvas origin");
        assert_eq!((x, y), (-4.0, 78.0), "the frame is snapped to device pixels like nsh's layout");
        let canvas = list
            .items()
            .iter()
            .find_map(|item| match item {
                DisplayItem::Canvas(canvas) => Some((canvas.size.width, canvas.size.height)),
                _ => None,
            })
            .expect("a canvas");
        assert_eq!(canvas, (208.0, 92.0), "the canvas spans the head's bounds plus the stroke width: {canvas:?}");
        let pixels = paint(&list, &fonts);
        let at =
            |x: usize, y: usize| -> [u8; 4] { pixels[(y * 320 + x) * 4..(y * 320 + x) * 4 + 4].try_into().unwrap() };
        assert_eq!(at(168, 92), [255, 136, 0, 255], "the upper wing is painted above the box");
        assert_eq!(at(168, 156), [255, 136, 0, 255], "the lower wing is painted below the box");
        assert_eq!(at(168, 70), [0, 0, 0, 0], "nothing is painted beyond the wing tips");
    }

    #[test]
    fn an_image_export_rounds_the_img_inside_its_border() {
        let (_, engine) = engine();
        let doc = document(vec![
            json!({ "id": "l_1", "kind": "image", "name": "Plain", "src": "assets/logo.png" }),
            json!({ "id": "l_2", "kind": "image", "name": "Rounded", "src": "assets/logo.png", "fit": "scale-down", "radius": 8, "stroke": "#0b0d11", "strokeWidth": 2 }),
            json!({ "id": "l_3", "kind": "image", "name": "Thick", "src": "assets/logo.png", "radius": 2, "stroke": "#0b0d11", "strokeWidth": 4 }),
        ]);
        let tsx = to_tsx(&doc, 320, 180, &engine);
        let component = |name: &str| {
            tsx.split(&format!("function Layer_{name}()")).nth(1).expect(name).split("\n}\n").next().unwrap().to_owned()
        };
        assert!(
            component("Plain").contains("borderRadius: 12,")
                && component("Plain").contains("<Img src=\"asset:/assets/logo.png\" style={{ width: \"100%\", height: \"100%\", objectFit: \"fill\", borderRadius: 12 }} />"),
            "{}",
            component("Plain")
        );
        assert!(
            component("Rounded").contains("borderRadius: 8,")
                && component("Rounded").contains("<Img src=\"asset:/assets/logo.png\" style={{ width: \"100%\", height: \"100%\", objectFit: \"scale-down\", borderRadius: 6 }} />"),
            "{}",
            component("Rounded")
        );
        assert!(component("Thick").contains("objectFit: \"fill\", borderRadius: 0 }}"), "{}", component("Thick"));
    }

    #[test]
    fn the_bundled_fonts_are_served_by_family_and_the_defaults_are_sorted() {
        assert_eq!(fonts(), ["Inter", "JetBrains Mono", "Newsreader", "Oswald", "Space Grotesk"]);
        for family in FAMILIES {
            let bytes = bundled_font(family).expect("a bundled family");
            assert_eq!(&bytes[..4], &[0x00, 0x01, 0x00, 0x00], "a TrueType signature for {family}");
        }
        assert!(bundled_font("Comic Sans").is_none());
    }
}
