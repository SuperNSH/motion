use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};

use nsh_core::canvas::{CanvasOp, Drawing, FillRule, LineCap, LineJoin, Num, Paint as Ink, PathOp};
use nsh_core::{
    AttributedText, FontFamily, Matrix as CoreMatrix, ResolvedTextStyle, Size, TextAlign, TextEngine, TextShadow,
    TextSpan, TransformKind, geometry::px,
};
use nsh_render::SkiaTextEngine;
use nsh_scene::display::{
    BorderStroke, CanvasItem, ClipSegment, ClipShape, DisplayItem, DisplayList, LayerFilter, Matrix, Paint, Point,
    Radii, Rect, Rgba, Shadow as ShadowItem, Size as DSize, TextItem,
};
use serde_json::{Map, Value, json};

pub const MAX_LAYERS: usize = 256;
pub const MAX_DOCUMENT_BYTES: usize = 256 * 1024;
pub const MAX_UNDO: usize = 100;
pub const SIDECAR_FORMAT: u64 = 1;
pub const MAX_KEYFRAMES: usize = 64;
pub const MAX_TRANSITION: u32 = 240;
pub const DEFAULT_TRANSITION: u32 = 12;
const BLUR_SIGMA: f32 = 24.0;

const FAMILIES: [&str; 5] = ["Inter", "Space Grotesk", "Newsreader", "Oswald", "JetBrains Mono"];
const BACK_TENSION: f32 = 1.70158;
const STAR_INNER: f32 = 0.45;
const ARROW_HEAD: f32 = 24.0;
const ARROW_ANGLE: f32 = std::f32::consts::FRAC_PI_6;
const CANVAS_PAD: f32 = 2.0;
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
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Shape => "shape",
            Self::Badge => "badge",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "text" => Some(Self::Text),
            "shape" => Some(Self::Shape),
            "badge" => Some(Self::Badge),
            _ => None,
        }
    }

    fn has_text(self) -> bool {
        self != Self::Shape
    }

    fn has_box(self) -> bool {
        self != Self::Text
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

    fn flex_align(self) -> &'static str {
        match self {
            Self::Left => "flex-start",
            Self::Center => "center",
            Self::Right => "flex-end",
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransitionKind {
    Fade,
    SlideUp,
    SlideLeft,
    SlideDown,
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
            Self::SlideLeft => "slideLeft",
            Self::SlideDown => "slideDown",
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
            "slideLeft" => Some(Self::SlideLeft),
            "slideDown" => Some(Self::SlideDown),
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
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoxStyle {
    pub fill: Option<Color>,
    pub stroke: Option<Color>,
    pub stroke_width: f32,
    pub radius: Option<f32>,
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

fn color_value(value: &Value, at: &str) -> Result<Color, String> {
    let text = value.as_str().ok_or_else(|| format!("{at} must be a color"))?;
    Color::parse(text).ok_or_else(|| format!("{at} must be #RRGGBB or #RRGGBBAA, got {text:?}"))
}

fn opt_color(value: &Value, at: &str) -> Result<Option<Color>, String> {
    if value.is_null() {
        return Ok(None);
    }
    color_value(value, at).map(Some)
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
        Easing::EaseIn => p.powi(3),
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
    pub wipe_in: Option<f32>,
    pub wipe_out: Option<f32>,
    pub iris_in: Option<f32>,
    pub iris_out: Option<f32>,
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
        });
        let box_style = kind.has_box().then(|| BoxStyle {
            fill: (kind != Kind::Text).then_some(if kind == Kind::Badge {
                Color(0xffffffff)
            } else {
                Color(0x86aaffff)
            }),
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
            },
            height: match kind {
                Kind::Text => 80.0,
                Kind::Shape => 240.0,
                Kind::Badge => 56.0,
            },
            rotation: 0.0,
            opacity: 1.0,
            scale: 1.0,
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
            Some(Value::String(text)) => {
                Kind::parse(text).ok_or_else(|| format!("{at}.kind must be text, shape or badge, got {text:?}"))?
            }
            _ => return Err(format!("{at}.kind must be text, shape or badge")),
        };
        let mut layer = Self::with_kind(kind, fps);
        let mut keyframes = None;
        let mut transitions = [None, None];
        let mut radius = None;
        let styled = |kind: Kind| matches!(kind, Kind::Text | Kind::Badge);
        let boxed = |kind: Kind| matches!(kind, Kind::Shape | Kind::Badge);
        for (key, value) in fields {
            let field = format!("{at}.{key}");
            match (key.as_str(), kind) {
                ("kind", _) => {}
                ("id", _) => {
                    layer.id = text(value, &field, 1, 64)?;
                    if !layer.id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-') {
                        return Err(format!("{field} may use letters, digits, _ and - only, got {:?}", layer.id));
                    }
                }
                ("name", _) => layer.name = text(value, &field, 1, 80)?,
                ("visible", _) => layer.visible = boolean(value, &field)?,
                ("locked", _) => layer.locked = boolean(value, &field)?,
                ("from", _) => layer.from = unsigned(value, &field)?,
                ("duration", _) => {
                    layer.duration = unsigned(value, &field)?;
                    if layer.duration < 1 {
                        return Err(format!("{field} must be at least 1"));
                    }
                }
                ("x", _) => layer.x = number(value, &field)?,
                ("y", _) => layer.y = number(value, &field)?,
                ("width", _) => layer.width = positive(value, &field)?,
                ("height", _) => layer.height = positive(value, &field)?,
                ("rotation", _) => layer.rotation = number(value, &field)?,
                ("opacity", _) => layer.opacity = ranged(value, &field, 0.0, 1.0)?,
                ("scale", _) => layer.scale = positive(value, &field)?,
                ("text", _) if styled(kind) => {
                    layer.text.as_mut().expect("a text-bearing kind").text = text(value, &field, 1, 4000)?
                }
                ("fontFamily", _) if styled(kind) => {
                    let family = text(value, &field, 1, 40)?;
                    if !FAMILIES.contains(&family.as_str()) {
                        return Err(format!("{field} must be one of {}", FAMILIES.join(", ")));
                    }
                    layer.text.as_mut().expect("a text-bearing kind").font_family = family;
                }
                ("fontSize", _) if styled(kind) => {
                    layer.text.as_mut().expect("a text-bearing kind").font_size = positive(value, &field)?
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
                    layer.box_style.as_mut().expect("a box-bearing kind").fill = opt_color(value, &field)?
                }
                ("stroke", _) if boxed(kind) => {
                    layer.box_style.as_mut().expect("a box-bearing kind").stroke = opt_color(value, &field)?
                }
                ("strokeWidth", _) if boxed(kind) => {
                    layer.box_style.as_mut().expect("a box-bearing kind").stroke_width =
                        ranged(value, &field, 0.0, 40.0)?
                }
                ("radius", _) if boxed(kind) => radius = Some(ranged(value, &field, 0.0, 400.0)?),
                ("shape", Kind::Shape) => {
                    layer.shape =
                        Some(enum_value(value, &field, Shape::parse, "rect, ellipse, triangle, star, line or arrow")?)
                }
                ("padding", Kind::Badge) => layer.padding = Some(ranged(value, &field, 0.0, 200.0)?),
                ("shadow", _) => {
                    layer.shadow = parse_shadow(value, &field)?;
                    if let Some(shadow) = layer.shadow
                        && !(0.0..=100.0).contains(&shadow.blur)
                    {
                        return Err(format!("{field}.blur must be between 0 and 100, got {}", shadow.blur));
                    }
                }
                ("keyframes", _) => keyframes = Some(parse_keyframes(value, &field)?),
                ("transitionIn", _) => transitions[0] = parse_transition(value, &field)?,
                ("transitionOut", _) => transitions[1] = parse_transition(value, &field)?,
                (
                    "text" | "fontFamily" | "fontSize" | "fontWeight" | "letterSpacing" | "lineHeight" | "align"
                    | "color" | "fill" | "stroke" | "strokeWidth" | "radius" | "shape" | "padding",
                    _,
                ) => {}
                _ => return Err(format!("{field} is not a layer field")),
            }
        }
        if layer.id.is_empty() {
            return Err(format!("{at}.id is required"));
        }
        if let Some(style) = layer.box_style.as_mut() {
            if kind == Kind::Badge || layer.shape == Some(Shape::Rect) {
                style.radius = radius.or(style.radius);
            } else {
                style.radius = None;
            }
        }
        let [transition_in, transition_out] = transitions;
        layer.transition_in = transition_in;
        layer.transition_out = transition_out;
        layer.keyframes = keyframes.unwrap_or_default();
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
        if let Some(text) = &self.text {
            layer["text"] = json!(text.text);
            layer["fontFamily"] = json!(text.font_family);
            layer["fontSize"] = f32_value(text.font_size);
            layer["fontWeight"] = json!(text.font_weight);
            layer["letterSpacing"] = f32_value(text.letter_spacing);
            layer["lineHeight"] = f32_value(text.line_height);
            layer["align"] = json!(text.align.name());
            layer["color"] = json!(text.color.hex());
        }
        if let Some(style) = &self.box_style {
            layer["fill"] = style.fill.map_or(Value::Null, |color| json!(color.hex()));
            layer["stroke"] = style.stroke.map_or(Value::Null, |color| json!(color.hex()));
            layer["strokeWidth"] = f32_value(style.stroke_width);
            if let Some(radius) = style.radius {
                layer["radius"] = f32_value(radius);
            }
        }
        if let Some(shape) = self.shape {
            layer["shape"] = json!(shape.name());
        }
        if let Some(padding) = self.padding {
            layer["padding"] = f32_value(padding);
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
        let color = style.stroke.or(style.fill).unwrap_or(Color(LINE_COLOR));
        let width = if style.stroke.is_some() && style.stroke_width > 0.0 { style.stroke_width } else { LINE_WIDTH };
        (color, width)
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
            Some(value) => number(value, &format!("{at}.{name}")),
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
            let frame = unsigned(
                fields.get("frame").ok_or_else(|| format!("{at}.frame is required"))?,
                &format!("{at}.frame"),
            )?;
            let value =
                number(fields.get("value").ok_or_else(|| format!("{at}.value is required"))?, &format!("{at}.value"))?;
            let easing = match fields.get("easing") {
                None | Some(Value::Null) => Easing::Linear,
                Some(value) => enum_value(
                    value,
                    &format!("{at}.easing"),
                    Easing::parse,
                    "linear, easeIn, easeOut, easeInOut or spring",
                )?,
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
        if key == "scale" && keyframes.iter().any(|keyframe| keyframe.value <= 0.0) {
            return Err(format!("{field} values must be above 0"));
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
        Some(value) => {
            enum_value(value, &format!("{at}.easing"), Easing::parse, "linear, easeIn, easeOut, easeInOut or spring")?
        }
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

impl EditDocument {
    pub fn from_value(value: &Value, fps: f64) -> Result<Self, String> {
        let fields = object(value, "document")?;
        no_unknown(fields, &["layers"], "document")?;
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
        Ok(Self { layers: parsed })
    }

    pub fn from_json(text: &str, fps: f64) -> Result<Self, String> {
        if text.len() > MAX_DOCUMENT_BYTES {
            return Err(format!("the document is larger than {MAX_DOCUMENT_BYTES} bytes"));
        }
        let value: Value = serde_json::from_str(text).map_err(|error| format!("the document is not JSON: {error}"))?;
        Self::from_value(&value, fps)
    }

    pub fn to_value(&self) -> Value {
        json!({ "layers": self.layers.iter().map(Layer::to_value).collect::<Vec<_>>() })
    }

    pub fn is_empty(&self) -> bool {
        self.layers.is_empty()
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

pub fn overlay(
    document: &EditDocument,
    frame: u32,
    width: f32,
    height: f32,
    scale: f32,
    engine: &SkiaTextEngine,
) -> DisplayList {
    let mut list = DisplayList::new(DSize::new(width * scale, height * scale), scale, Rgba::TRANSPARENT);
    for layer in &document.layers {
        let Some(local) = frame.checked_sub(layer.from).filter(|_| layer.visible) else { continue };
        if local >= layer.duration {
            continue;
        }
        let Some(placed) = place(layer, local, width, height, engine) else { continue };
        paint_layer(&mut list, layer, &placed, scale, engine);
    }
    list
}

pub fn place(layer: &Layer, local: u32, width: f32, height: f32, engine: &SkiaTextEngine) -> Option<Placed> {
    let x = sample(&layer.keyframes.x, local, layer.x);
    let y = sample(&layer.keyframes.y, local, layer.y);
    let mut scale = sample(&layer.keyframes.scale, local, layer.scale);
    let rotation = sample(&layer.keyframes.rotation, local, layer.rotation);
    let mut opacity = sample(&layer.keyframes.opacity, local, layer.opacity);
    let (mut dx, mut dy, mut blur) = (0.0, 0.0, 0.0);
    let (mut wipe_in, mut wipe_out, mut iris_in, mut iris_out) = (None, None, None, None);
    for (transition, out) in [(&layer.transition_in, false), (&layer.transition_out, true)] {
        let Some(transition) = transition else { continue };
        let Some(p) = transition_progress(transition, local, layer.duration, out) else { continue };
        match transition.kind {
            TransitionKind::Fade => opacity *= p,
            TransitionKind::SlideUp => {
                dy += (1.0 - p) * (height - y);
                opacity *= (2.0 * p).min(1.0);
            }
            TransitionKind::SlideLeft => {
                dx += (1.0 - p) * (width - x);
                opacity *= (2.0 * p).min(1.0);
            }
            TransitionKind::SlideDown => {
                dy -= (1.0 - p) * (y + layer.height);
                opacity *= (2.0 * p).min(1.0);
            }
            TransitionKind::SlideRight => {
                dx -= (1.0 - p) * (x + layer.width);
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
            TransitionKind::Wipe => {
                if out {
                    wipe_out = Some(p)
                } else {
                    wipe_in = Some(p)
                }
            }
            TransitionKind::CircleIris => {
                let radius = p * (layer.width / 2.0).hypot(layer.height / 2.0);
                if out { iris_out = Some(radius) } else { iris_in = Some(radius) }
            }
        }
    }
    let (width, height) = match layer.kind {
        Kind::Badge => badge_size(layer, engine),
        _ => (layer.width, layer.height),
    };
    // why: a wipe or iris at p = 0 clips to nothing, so the layer is left out rather than drawn empty.
    if [wipe_in, wipe_out, iris_in, iris_out].contains(&Some(0.0)) || opacity <= 0.0 {
        return None;
    }
    Some(Placed {
        left: x + dx,
        top: y + dy,
        width,
        height,
        rotation,
        scale,
        opacity: opacity.clamp(0.0, 1.0),
        blur: blur.max(0.0),
        wipe_in,
        wipe_out,
        iris_in,
        iris_out,
    })
}

fn badge_inset(layer: &Layer) -> f32 {
    let border =
        layer.box_style.as_ref().map_or(0.0, |style| if style.stroke.is_some() { style.stroke_width } else { 0.0 });
    layer.padding.unwrap_or(0.0) + border
}

pub fn badge_size(layer: &Layer, engine: &SkiaTextEngine) -> (f32, f32) {
    let Some(text) = &layer.text else { return (layer.width, layer.height) };
    let inset = badge_inset(layer);
    let attributed = attributed(text, &text.text, None);
    let prepared = engine.prepare(&attributed);
    let measured = engine.measure(&prepared, None);
    (layer.width.max(measured.width.0 + 2.0 * inset), layer.height.max(measured.height.0 + 2.0 * inset))
}

fn attributed(style: &TextStyle, text: &str, shadow: Option<Shadow>) -> AttributedText {
    let resolved = ResolvedTextStyle {
        color: style.color.core(),
        font_size: px(style.font_size),
        font_weight: style.font_weight,
        font_family: Some(FontFamily::new(&style.font_family)),
        letter_spacing: px(style.letter_spacing),
        line_height_multiple: style.line_height,
        ..Default::default()
    };
    let end: u32 = text.chars().map(|c| c.len_utf16() as u32).sum();
    AttributedText {
        text: text.to_owned(),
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
    pr: f32,
    engine: &SkiaTextEngine,
    shadow: Option<Shadow>,
) -> TextItem {
    let attributed = attributed(style, text, shadow);
    let prepared = engine.prepare(&attributed);
    let layout = engine.layout(&prepared, Size::new(px(rect.width / pr), px(rect.height / pr)));
    TextItem {
        origin: Point::new(rect.x, rect.y),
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

fn iris_corner(smaller: f32, full: f32, radius: f32) -> f32 {
    if radius <= smaller { radius } else { (smaller * (full - radius) / (full - smaller)).max(0.0) }
}

fn iris_shape(rect: Rect, stored: DSize, radius: f32) -> ClipShape {
    let radius = radius.max(0.0);
    let (half_w, half_h) = (stored.width / 2.0, stored.height / 2.0);
    let smaller = half_w.min(half_h);
    let (reach_w, reach_h) = (half_w.min(radius), half_h.min(radius));
    if radius <= smaller && (rect.width, rect.height) == (stored.width, stored.height) {
        return circle(rect, radius);
    }
    let corner = iris_corner(smaller, half_w.hypot(half_h), radius);
    rounded_box(
        rect.x + half_w - reach_w,
        rect.y + half_h - reach_h,
        rect.x + (rect.width - half_w) + reach_w,
        rect.y + (rect.height - half_h) + reach_h,
        corner,
    )
}

fn rounded_box(x0: f32, y0: f32, x1: f32, y1: f32, corner: f32) -> ClipShape {
    let k = CIRCLE_K * corner;
    let point = |x: f32, y: f32| Point::new(x, y);
    ClipShape {
        segments: vec![
            ClipSegment::Move(point(x0 + corner, y0)),
            ClipSegment::Line(point(x1 - corner, y0)),
            ClipSegment::Cubic([point(x1 - corner + k, y0), point(x1, y0 + corner - k), point(x1, y0 + corner)]),
            ClipSegment::Line(point(x1, y1 - corner)),
            ClipSegment::Cubic([point(x1, y1 - corner + k), point(x1 - corner + k, y1), point(x1 - corner, y1)]),
            ClipSegment::Line(point(x0 + corner, y1)),
            ClipSegment::Cubic([point(x0 + corner - k, y1), point(x0, y1 - corner + k), point(x0, y1 - corner)]),
            ClipSegment::Line(point(x0, y0 + corner)),
            ClipSegment::Cubic([point(x0, y0 + corner - k), point(x0 + corner - k, y0), point(x0 + corner, y0)]),
            ClipSegment::Close,
        ],
        even_odd: false,
        anti_alias: true,
    }
}

fn paint_layer(list: &mut DisplayList, layer: &Layer, placed: &Placed, pr: f32, engine: &SkiaTextEngine) {
    let rect = Rect::new(placed.left * pr, placed.top * pr, placed.width * pr, placed.height * pr);
    let mut opened = 0usize;
    if placed.opacity < 1.0 {
        list.push(DisplayItem::SaveLayerAlpha { alpha: placed.opacity });
        opened += 1;
    }
    if placed.blur > 0.0 {
        list.push(DisplayItem::SaveLayerFilter { filters: vec![LayerFilter::Blur { sigma: placed.blur * pr }] });
        opened += 1;
    }
    list.push(DisplayItem::Save);
    let matrix = transform(placed, pr);
    if !matrix.is_identity() {
        list.push(DisplayItem::Concat(matrix));
    }
    let stored = DSize::new(layer.width * pr, layer.height * pr);
    let edges = [
        (&layer.transition_in, placed.wipe_in, placed.iris_in),
        (&layer.transition_out, placed.wipe_out, placed.iris_out),
    ];
    for (transition, wipe, radius) in edges {
        let clips =
            transition.as_ref().is_some_and(|t| matches!(t.kind, TransitionKind::Wipe | TransitionKind::CircleIris));
        match (wipe, radius) {
            (Some(p), _) => list.push(DisplayItem::ClipRect(Rect::new(rect.x, rect.y, rect.width * p, rect.height))),
            (_, Some(radius)) => list.push(DisplayItem::ClipPath { shape: iris_shape(rect, stored, radius * pr) }),
            _ if clips => list.push(DisplayItem::ClipRect(rect)),
            _ => {}
        }
    }
    match layer.kind {
        Kind::Text => {
            let style = layer.text.as_ref().expect("a text layer");
            list.push(DisplayItem::Text(text_item(style, &style.text, rect, pr, engine, layer.shadow)));
        }
        Kind::Shape => paint_shape(list, layer, &rect, pr),
        Kind::Badge => paint_badge(list, layer, &rect, pr, engine),
    }
    list.push(DisplayItem::Restore);
    for _ in 0..opened {
        list.push(DisplayItem::Restore);
    }
}

fn paint_box(
    list: &mut DisplayList,
    rect: Rect,
    radii: f32,
    fill: Option<Color>,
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
    if let Some(color) = fill {
        let paint = Paint::solid(color.rgba());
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

fn paint_badge(list: &mut DisplayList, layer: &Layer, rect: &Rect, pr: f32, engine: &SkiaTextEngine) {
    let style = layer.box_style.as_ref().expect("a badge box");
    let stroke = style.stroke.filter(|_| style.stroke_width > 0.0).map(|color| (color, style.stroke_width * pr));
    paint_box(list, *rect, layer.radius(rect.width, rect.height), style.fill, stroke, scaled_shadow(layer, pr));
    let text = layer.text.as_ref().expect("a badge text");
    let inner = rect.inset(badge_inset(layer) * pr);
    list.push(DisplayItem::Text(text_item(text, &text.text, inner, pr, engine, None)));
}

fn paint_shape(list: &mut DisplayList, layer: &Layer, rect: &Rect, pr: f32) {
    let shape = layer.shape.unwrap_or(Shape::Rect);
    let style = layer.box_style.as_ref().expect("a shape box");
    if shape == Shape::Rect {
        let stroke = style.stroke.filter(|_| style.stroke_width > 0.0).map(|color| (color, style.stroke_width * pr));
        paint_box(list, *rect, layer.radius(rect.width, rect.height), style.fill, stroke, scaled_shadow(layer, pr));
        return;
    }
    let (width, height) = (rect.width / pr, rect.height / pr);
    let stroke = if shape.is_stroke() {
        let (color, width) = layer.line();
        Some((color.0, width))
    } else {
        style.stroke.filter(|_| style.stroke_width > 0.0).map(|color| (color.0, style.stroke_width))
    };
    let fill = (!shape.is_stroke()).then_some(style.fill).flatten().map(|color| color.0);
    let pad = stroke.map_or(CANVAS_PAD, |(_, width)| width + CANVAS_PAD);
    let canvas = DisplayItem::Canvas(Box::new(CanvasItem {
        size: DSize::new(rect.width + pad * pr, rect.height + pad * pr),
        pixel_ratio: pr,
        drawing: Arc::new(shape_drawing(shape, width, height, pad, fill, stroke)),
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
    list.push(DisplayItem::Translate { x: rect.x - pad * pr / 2.0, y: rect.y - pad * pr / 2.0 });
    list.push(canvas);
    if shadow.is_some() {
        list.push(DisplayItem::Restore);
    }
    list.push(DisplayItem::Restore);
}

fn shape_drawing(
    shape: Shape,
    width: f32,
    height: f32,
    pad: f32,
    fill: Option<u32>,
    stroke: Option<(u32, f32)>,
) -> Drawing {
    let (ox, oy) = (pad / 2.0, pad / 2.0);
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
            for (index, radius) in
                (0..10).map(|index| if index % 2 == 0 { outer } else { outer * STAR_INNER }).enumerate()
            {
                let angle = (-90.0 + 36.0 * index as f32).to_radians();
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
            let wing = |sign: f32| {
                (tip_x - ARROW_HEAD * (ARROW_ANGLE * sign).cos(), tip_y + ARROW_HEAD * (ARROW_ANGLE * sign).sin())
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

pub fn to_tsx(document: &EditDocument, width: u32, height: u32) -> String {
    let layers: Vec<&Layer> = document.layers.iter().filter(|layer| layer.visible).collect();
    if layers.is_empty() {
        return "export function StudioOverlay() {\n  return null;\n}\n".to_owned();
    }
    let mut imports = BTreeSet::new();
    let mut uses_text = false;
    let mut names = Vec::new();
    let mut body = String::new();
    for layer in &layers {
        let mut name = format!("Layer_{}", layer.id.replace('-', "_"));
        if name.starts_with("Layer__") || name.chars().nth(6).is_some_and(|c| c.is_ascii_digit()) {
            name = format!("Layer_n{}", &name[6..]);
        }
        while names.contains(&name) {
            name.push('_');
        }
        uses_text |= layer.kind.has_text();
        body.push_str(&layer_component(layer, &name, width, height, &mut imports));
        names.push(name);
    }
    let mut out = String::new();
    out.push_str(&format!("import {{ {} }} from \"nsh\";\n", if uses_text { "Text, View" } else { "View" }));
    let mut motion: Vec<&str> = vec!["AbsoluteFill", "Sequence"];
    motion.extend(imports.iter().copied());
    out.push_str(&format!("import {{ {} }} from \"nsh-motion\";\n", motion.join(", ")));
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

fn slide(offset: &str, edge: f32, progress: &str) -> String {
    if offset == "0" {
        format!("(1 - {progress}) * {}", num(edge))
    } else {
        format!("{offset} + (1 - {progress}) * ({} - {offset})", num(edge))
    }
}

fn slide_from_before(offset: &str, extent: f32, progress: &str) -> String {
    if offset == "0" {
        format!("-(1 - {progress}) * {}", num(extent))
    } else {
        format!("{offset} - (1 - {progress}) * ({offset} + {})", num(extent))
    }
}

fn num(value: f32) -> String {
    if value == 0.0 { "0".to_owned() } else { format!("{value}") }
}

fn layer_component(layer: &Layer, name: &str, width: u32, height: u32, imports: &mut BTreeSet<&'static str>) -> String {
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
    let mut clip_in = None;
    let mut clip_out = None;
    for (transition, out) in [(&layer.transition_in, false), (&layer.transition_out, true)] {
        let Some(transition) = transition else { continue };
        let p = code.progress(transition, out);
        match transition.kind {
            TransitionKind::Fade => factors.push(p),
            TransitionKind::SlideUp => {
                top = slide(&top, height as f32, &p);
                factors.push(format!("Math.min(1, 2 * {p})"));
            }
            TransitionKind::SlideLeft => {
                left = slide(&left, width as f32, &p);
                factors.push(format!("Math.min(1, 2 * {p})"));
            }
            TransitionKind::SlideDown => {
                top = slide_from_before(&top, layer.height, &p);
                factors.push(format!("Math.min(1, 2 * {p})"));
            }
            TransitionKind::SlideRight => {
                left = slide_from_before(&left, layer.width, &p);
                factors.push(format!("Math.min(1, 2 * {p})"));
            }
            TransitionKind::ScalePop => {
                let pop = format!("pop{}", if out { "Leave" } else { "Enter" });
                code.consts.push_str(&format!(
                    "  const {pop} = () => 1 + 2.70158 * Math.pow({p} - 1, 3) + 1.70158 * Math.pow({p} - 1, 2);\n"
                ));
                scales.push(format!("{pop}()"));
                factors.push(format!("Math.min(1, 2.5 * {p})"));
            }
            TransitionKind::Blur => {
                blurs.push(format!("(1 - {p}) * {}", num(BLUR_SIGMA)));
                factors.push(format!("Math.min(1, 1.5 * {p})"));
            }
            TransitionKind::Wipe => {
                let clip = format!("`inset(0 ${{(1 - {p}) * 100}}% 0 0)`");
                if out { clip_out = Some(clip) } else { clip_in = Some(clip) }
            }
            TransitionKind::CircleIris => {
                let iris = format!("iris{}", if out { "Leave" } else { "Enter" });
                let (half_w, half_h) = (num(layer.width / 2.0), num(layer.height / 2.0));
                code.consts.push_str(&format!("  const {iris} = () => {p} * Math.hypot({half_w}, {half_h});\n"));
                let smaller = if half_w == half_h { half_w.clone() } else { format!("Math.min({half_w}, {half_h})") };
                code.consts.push_str(&format!(
                    "  const {iris}Round = () => {{ const r = {iris}(); const m = {smaller}; return Math.max(0, r <= m ? r : (m * (Math.hypot({half_w}, {half_h}) - r)) / (Math.hypot({half_w}, {half_h}) - m)); }};\n"
                ));
                let inset = |half: &str| format!("{half} - Math.min({half}, {iris}())");
                let clip = format!(
                    "`inset(${{{}}}px ${{{}}}px ${{{}}}px ${{{}}}px round ${{{iris}Round()}}px)`",
                    inset(&half_h),
                    inset(&half_w),
                    inset(&half_h),
                    inset(&half_w)
                );
                if out { clip_out = Some(clip) } else { clip_in = Some(clip) }
            }
        }
    }
    let (width_key, height_key) =
        if layer.kind == Kind::Badge { ("minWidth", "minHeight") } else { ("width", "height") };
    let placement = vec!["position: \"absolute\"".to_owned(), format!("left: {left}"), format!("top: {top}")];
    let sizing = vec![format!("{width_key}: {}", num(layer.width)), format!("{height_key}: {}", num(layer.height))];
    let mut effects = Vec::new();
    let mut opacity_parts = Vec::new();
    if opacity != "1" || factors.is_empty() {
        opacity_parts.push(opacity.clone());
    }
    opacity_parts.extend(factors);
    if opacity_parts.iter().any(|part| part != "1") {
        effects.push(format!("opacity: {}", opacity_parts.join(" * ")));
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
        effects.push(format!("transform: `{}`", parts.join(" ")));
    }
    if !blurs.is_empty() {
        effects.push(format!("filter: `blur(${{{}}}px)`", blurs.join(" + ")));
    }
    if let Some(clip) = clip_in.clone().or(clip_out.clone()) {
        effects.push(format!("clipPath: {clip}"));
    }
    let inner_clip = clip_out.filter(|_| clip_in.is_some());
    let mut out = format!("function {name}() {{\n");
    if code.needs_frame {
        out.push_str("  const frame = useCurrentFrame();\n");
    }
    out.push_str(&code.consts);
    out.push_str("  return (\n");
    out.push_str(&layer_jsx(layer, TSX_INDENT, &placement, &sizing, &effects, inner_clip, imports));
    out.push_str("  );\n}\n\n");
    out
}

fn view_jsx(indent: &str, props: &[String], children: Option<Vec<String>>) -> String {
    let mut out = String::new();
    out.push_str(indent);
    out.push_str("<View\n");
    out.push_str(indent);
    out.push_str("  style={{\n");
    for prop in props {
        out.push_str(&format!("{indent}    {prop},\n"));
    }
    out.push_str(indent);
    out.push_str("  }}\n");
    out.push_str(indent);
    let Some(children) = children else {
        out.push_str("/>\n");
        return out;
    };
    out.push_str(">\n");
    for child in children {
        out.push_str(&format!("{indent}  {child}\n"));
    }
    out.push_str(indent);
    out.push_str("</View>\n");
    out
}

fn layer_jsx(
    layer: &Layer,
    indent: &str,
    placement: &[String],
    sizing: &[String],
    effects: &[String],
    inner_clip: Option<String>,
    imports: &mut BTreeSet<&'static str>,
) -> String {
    let badge = layer.kind == Kind::Badge;
    let shape = layer.shape.unwrap_or(Shape::Rect);
    let rect = layer.kind == Kind::Shape && shape == Shape::Rect;
    let mut box_props = Vec::new();
    if rect || badge {
        let style = layer.box_style.as_ref().expect("a box");
        if let Some(fill) = style.fill {
            box_props.push(format!("backgroundColor: \"{}\"", fill.hex()));
        }
        if style.radius.is_some() {
            box_props.push(format!("borderRadius: {}", num(layer.radius(layer.width, layer.height))));
        }
        if let Some((width, color)) = border(layer) {
            box_props.push(format!("borderWidth: {width}"));
            box_props.push(format!("borderColor: \"{color}\""));
        }
        if let Some(shadow) = layer.shadow {
            box_props.push(format!("boxShadow: \"{}\"", shadow_css(shadow)));
        }
    }
    let mut content = Vec::new();
    if badge {
        let align = layer.text.as_ref().expect("a badge text").align.flex_align();
        content.push(format!("padding: {}", num(layer.padding.unwrap_or(0.0))));
        content.push(format!("alignItems: \"{align}\""));
        content.push("justifyContent: \"center\"".to_owned());
    }
    if layer.kind == Kind::Text {
        content.push("justifyContent: \"flex-start\"".to_owned());
    }
    let props = [placement, sizing, effects, &box_props, &content].concat();
    let inner = format!("{indent}  ");
    if let Some(clip) = inner_clip.as_ref().filter(|_| badge) {
        let plate = view_jsx(&format!("{inner}  "), &[sizing, &box_props, &content].concat(), Some(text_jsx(layer)));
        return view_jsx(
            indent,
            &[placement, effects].concat(),
            Some(vec![format!("<View style={{{{ clipPath: {clip} }}}}>\n{plate}{inner}</View>")]),
        );
    }
    let cover = "position: \"absolute\", left: 0, top: 0, width: \"100%\", height: \"100%\"";
    let boxed = rect && inner_clip.is_some();
    let children = match layer.kind {
        Kind::Text => Some(text_jsx(layer)),
        Kind::Badge => Some(text_jsx(layer)),
        Kind::Shape if rect => {
            boxed.then(|| vec![format!("<View style={{{{ {cover}, {} }}}} />", box_props.join(", "))])
        }
        Kind::Shape => Some(shape_jsx(layer, imports)),
    };
    let Some(clip) = inner_clip else {
        return view_jsx(indent, &props, children);
    };
    let wrapped =
        children.unwrap_or_default().iter().map(|child| format!("{inner}  {child}")).collect::<Vec<_>>().join("\n");
    view_jsx(
        indent,
        &if boxed { [placement, sizing, effects].concat() } else { props },
        Some(vec![format!("<View style={{{{ {cover}, clipPath: {clip} }}}}>\n{wrapped}\n{inner}</View>")]),
    )
}

fn text_jsx(layer: &Layer) -> Vec<String> {
    let text = layer.text.as_ref().expect("a text");
    let mut props = vec![
        format!("fontSize: {}", num(text.font_size)),
        format!("fontFamily: {}", serde_json::to_string(&text.font_family).expect("a family")),
        format!("fontWeight: {}", text.font_weight),
    ];
    if text.letter_spacing != 0.0 {
        props.push(format!("letterSpacing: {}", num(text.letter_spacing)));
    }
    let line_height = (text.font_size * text.line_height * 100.0).round() / 100.0;
    props.push(format!("lineHeight: {}", num(line_height)));
    props.push(format!("textAlign: \"{}\"", text.align.name()));
    props.push(format!("color: \"{}\"", text.color.hex()));
    if layer.kind == Kind::Badge {
        props.push("flexShrink: 0".to_owned());
    }
    if let Some(shadow) = layer.shadow.filter(|_| layer.kind == Kind::Text) {
        props.push(format!("textShadow: \"{}\"", shadow_css(shadow)));
    }
    let quoted = serde_json::to_string(&text.text).expect("text");
    vec![format!("<Text style={{{{ {} }}}}>", props.join(", ")) + "{" + &quoted + "}</Text>"]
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
            style.fill.map_or("none".to_owned(), |color| color.hex()),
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
            vec![format!(
                "cx={{{half_w}}} cy={{{half_h}}} outerRadius={{{}}} innerRadius={{{}}} points={{5}}",
                num(outer),
                num(outer * STAR_INNER)
            )]
        }
        Shape::Line | Shape::Arrow => vec![format!("from={{[0, {half_h}]}} to={{[{full_w}, {half_h}]}}")],
    };
    props.insert(0, format!("fill=\"{fill}\""));
    props.push(format!("stroke=\"{stroke}\""));
    if stroke_width > 0.0 {
        props.push(format!("strokeWidth={{{}}}", num(stroke_width)));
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

fn border(layer: &Layer) -> Option<(String, String)> {
    let style = layer.box_style.as_ref()?;
    let color = style.stroke.filter(|_| style.stroke_width > 0.0)?;
    Some((num(style.stroke_width), color.hex()))
}

fn shadow_css(shadow: Shadow) -> String {
    format!("{}px {}px {}px {}", num(shadow.x), num(shadow.y), num(shadow.blur), shadow.color.hex())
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

    #[test]
    fn parsing_fills_the_contract_defaults_per_kind_and_strips_inapplicable_fields() {
        let doc = document(vec![layer("text", "l_1"), layer("shape", "l_2"), layer("badge", "l_3")]);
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
        let shape = &doc.layers[1];
        assert_eq!(
            (shape.width, shape.height, shape.shape, shape.name.as_str()),
            (240.0, 240.0, Some(Shape::Ellipse), "Shape")
        );
        assert_eq!(shape.box_style.as_ref().unwrap().fill, Some(Color(0x86aaffff)));
        assert!(shape.text.is_none() && shape.padding.is_none() && shape.box_style.as_ref().unwrap().radius.is_none());
        let badge = &doc.layers[2];
        assert_eq!((badge.width, badge.height, badge.padding), (360.0, 56.0, Some(16.0)));
        assert_eq!(badge.box_style.as_ref().unwrap().radius, Some(8.0));
        assert_eq!(badge.text.as_ref().unwrap().align, Align::Center);
        let value = doc.to_value();
        let shape = &value["layers"][1];
        assert!(
            shape.get("text").is_none() && shape.get("padding").is_none() && shape.get("radius").is_none(),
            "{shape}"
        );
        assert_eq!(shape["fill"], "#86aaff");
        assert_eq!(value["layers"][0]["text"], "Hi");
        assert_eq!(value["layers"][0]["shadow"], Value::Null);
        assert_eq!(value["layers"][0]["keyframes"], json!({}));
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
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "scale": 0 }] }), "layers[0].scale"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "width": 0 }] }), "layers[0].width"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "x": 1e39 }] }), "layers[0].x"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "x": null }] }), "layers[0].x"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "y": "12" }] }), "layers[0].y"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "duration": 0 }] }), "layers[0].duration"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "from": -1 }] }), "layers[0].from"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "fontWeight": 650 }] }), "layers[0].fontWeight"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "fontWeight": 50 }] }), "layers[0].fontWeight"),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "text", "fontFamily": "Comic Sans" }] }),
                "layers[0].fontFamily",
            ),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "fontSize": 0 }] }), "layers[0].fontSize"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "letterSpacing": 41 }] }), "layers[0].letterSpacing"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "lineHeight": 0.4 }] }), "layers[0].lineHeight"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "align": "justify" }] }), "layers[0].align"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "color": "#fff" }] }), "layers[0].color"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "text": "" }] }), "layers[0].text"),
            (json!({ "layers": [{ "id": "l_1", "kind": "text", "visible": "yes" }] }), "layers[0].visible"),
            (json!({ "layers": [{ "id": "l_1", "kind": "shape", "shape": "hexagon" }] }), "layers[0].shape"),
            (json!({ "layers": [{ "id": "l_1", "kind": "shape", "strokeWidth": 41 }] }), "layers[0].strokeWidth"),
            (json!({ "layers": [{ "id": "l_1", "kind": "badge", "padding": 201 }] }), "layers[0].padding"),
            (json!({ "layers": [{ "id": "l_1", "kind": "shape", "radius": 401 }] }), "layers[0].radius"),
            (json!({ "layers": [{ "id": "l_1", "kind": "shape", "fill": "red" }] }), "layers[0].fill"),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "shape", "shadow": { "color": "#000000", "blur": 101 } }] }),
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
                json!({ "layers": [{ "id": "l_1", "kind": "text", "keyframes": { "x": [{ "frame": 0, "value": 1, "ease": "spring" }] } }] }),
                "layers[0].keyframes.x[0].ease",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "text", "keyframes": { "opacity": [{ "frame": 0, "value": 2 }] } }] }),
                "layers[0].keyframes.opacity",
            ),
            (
                json!({ "layers": [{ "id": "l_1", "kind": "text", "keyframes": { "scale": [{ "frame": 0, "value": -1 }] } }] }),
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
        ];
        for (value, field) in cases {
            match EditDocument::from_value(&value, fps) {
                Ok(parsed) => panic!("{value} was accepted as {}", parsed.to_value()),
                Err(error) => assert!(error.contains(field), "{value}: {error:?} does not name {field}"),
            }
        }
        let many = vec![layer("text", "l_1"); MAX_LAYERS + 1];
        assert!(EditDocument::from_value(&json!({ "layers": many }), fps).unwrap_err().contains("256"));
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
        let lists = [0, 6, 12].map(|frame| overlay(&doc, frame, 320.0, 180.0, 1.0, &engine));
        assert_eq!(lists[0].len(), 0, "a slide at p = 0 is fully transparent");
        let hashes: Vec<[u8; 32]> = lists.iter().map(DisplayList::hash).collect();
        assert_ne!(hashes[1], hashes[2]);
        let again = overlay(&doc, 6, 320.0, 180.0, 1.0, &engine);
        assert_eq!(again.hash(), hashes[1], "the same inputs give the same list");
        assert_eq!(format!("{:?}", again.items()), format!("{:?}", lists[1].items()));
        let six = place(&doc.layers[0], 6, 320.0, 180.0, &engine).unwrap();
        assert!((six.top - (40.0 + 0.125 * 140.0)).abs() < 1e-4, "{:?}", six.top);
        assert!((six.left - (20.0 + 200.0 * ease(Easing::EaseOut, 0.25))).abs() < 1e-4, "{:?}", six.left);
        assert!((six.opacity - 1.0).abs() < 1e-6);
    }

    #[test]
    fn compositing_is_bit_identical_and_leaves_the_frame_alone_when_nothing_is_visible() {
        let (fonts, engine) = engine();
        let mut base = DisplayList::new(DSize::new(64.0, 48.0), 1.0, Rgba::new(10, 20, 30, 255));
        base.push(DisplayItem::FillRect { rect: Rect::new(4.0, 4.0, 32.0, 24.0), paint: Paint::solid(Rgba::WHITE) });
        let doc = document(vec![
            json!({ "id": "l_1", "kind": "shape", "shape": "rect", "from": 4, "x": 8, "y": 8, "width": 40, "height": 20 }),
        ]);
        let merged = composite(&base, &overlay(&doc, 5, 64.0, 48.0, 1.0, &engine));
        assert_eq!(merged.len(), base.len() + 3);
        let first = paint(&merged, &fonts);
        let second = paint(&composite(&base, &overlay(&doc, 5, 64.0, 48.0, 1.0, &engine)), &fonts);
        assert_eq!(first, second, "two composites give the same pixels");
        assert_ne!(first, paint(&base, &fonts), "the layer changes the frame");
        for untouched in [
            composite(&base, &overlay(&EditDocument::default(), 5, 64.0, 48.0, 1.0, &engine)),
            composite(&base, &overlay(&doc, 3, 64.0, 48.0, 1.0, &engine)),
            composite(&base, &overlay(&doc, 4 + 30, 64.0, 48.0, 1.0, &engine)),
        ] {
            assert_eq!(untouched.len(), base.len());
            assert_eq!(paint(&untouched, &fonts), paint(&base, &fonts));
        }
    }

    #[test]
    fn every_kind_paints_and_the_shadow_and_stroke_reach_the_list() {
        let (fonts, engine) = engine();
        let doc = document(vec![
            json!({ "id": "l_1", "kind": "badge", "text": "New", "x": 4, "y": 4, "shadow": { "color": "#00000080", "x": 2, "y": 3, "blur": 4 }, "stroke": "#ff8800", "strokeWidth": 2 }),
            json!({ "id": "l_2", "kind": "shape", "shape": "arrow", "x": 4, "y": 40, "width": 100, "height": 20 }),
            json!({ "id": "l_3", "kind": "shape", "shape": "star", "x": 120, "y": 4, "width": 60, "height": 60, "rotation": 15, "scale": 1.5, "transitionIn": { "kind": "wipe", "duration": 6 } }),
            json!({ "id": "l_4", "kind": "text", "text": "Blurred", "transitionIn": { "kind": "blur", "duration": 6 }, "opacity": 0.5 }),
            json!({ "id": "l_5", "kind": "text", "text": "Hidden", "visible": false }),
            json!({ "id": "l_6", "kind": "shape", "shape": "ellipse", "transitionIn": { "kind": "circleIris", "duration": 6 }, "shadow": { "color": "#ff0000", "x": 0, "y": 0, "blur": 8 } }),
        ]);
        for frame in [0, 2, 5] {
            let list = overlay(&doc, frame, 200.0, 100.0, 2.0, &engine);
            let pixels = paint(&list, &fonts);
            assert_eq!(pixels.len(), 400 * 200 * 4);
            let again = paint(&overlay(&doc, frame, 200.0, 100.0, 2.0, &engine), &fonts);
            assert_eq!(pixels, again, "frame {frame}");
        }
        let list = overlay(&doc, 2, 200.0, 100.0, 2.0, &engine);
        let kinds: Vec<&str> = list
            .items()
            .iter()
            .map(|item| match item {
                DisplayItem::BoxShadow(_) => "shadow",
                DisplayItem::Text(_) => "text",
                DisplayItem::Canvas(_) => "canvas",
                DisplayItem::StrokeRRect { .. } => "stroke",
                DisplayItem::Concat(_) => "concat",
                DisplayItem::ClipRect(_) => "clip-rect",
                DisplayItem::ClipPath { .. } => "clip-path",
                DisplayItem::SaveLayerAlpha { .. } => "alpha",
                DisplayItem::SaveLayerFilter { filters } => match filters[0] {
                    LayerFilter::Blur { .. } => "blur",
                    LayerFilter::DropShadow { .. } => "drop-shadow",
                    _ => "filter",
                },
                DisplayItem::SaveLayerBlend { .. } => "blend",
                DisplayItem::Save => "save",
                DisplayItem::Restore => "restore",
                DisplayItem::Translate { .. } => "translate",
                DisplayItem::FillRect { .. } | DisplayItem::FillRRect { .. } => "fill",
                _ => "other",
            })
            .collect();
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
            "fill",
        ] {
            assert!(kinds.contains(&kind), "{kind} is painted: {kinds:?}");
        }
        assert!(!kinds.contains(&"other"), "{kinds:?}");
    }

    fn bounds(shape: &ClipShape) -> [f32; 4] {
        let mut points = Vec::new();
        for segment in &shape.segments {
            match segment {
                ClipSegment::Move(at) | ClipSegment::Line(at) => points.push(*at),
                ClipSegment::Cubic([a, b, c]) => points.extend([*a, *b, *c]),
                ClipSegment::Close => {}
            }
        }
        let xs = points.iter().map(|point| point.x);
        let ys = points.iter().map(|point| point.y);
        [
            xs.clone().fold(f32::MAX, f32::min),
            ys.clone().fold(f32::MAX, f32::min),
            xs.fold(f32::MIN, f32::max),
            ys.fold(f32::MIN, f32::max),
        ]
    }

    fn iris_clip(layer: &Layer, iris: f32, engine: &SkiaTextEngine) -> ClipShape {
        let mut placed = place(layer, 0, 1000.0, 1000.0, engine).expect("placed");
        placed.iris_out = Some(iris);
        let mut list = DisplayList::new(DSize::new(1000.0, 1000.0), 1.0, Rgba::TRANSPARENT);
        paint_layer(&mut list, layer, &placed, 1.0, engine);
        list.items()
            .iter()
            .find_map(|item| match item {
                DisplayItem::ClipPath { shape } => Some(shape.clone()),
                _ => None,
            })
            .expect("the iris clips")
    }

    fn corner(shape: &ClipShape) -> f32 {
        match shape.segments.first() {
            Some(ClipSegment::Move(at)) => at.x - bounds(shape)[0],
            first => panic!("the outline does not start on the top edge: {first:?}"),
        }
    }

    #[test]
    fn the_iris_clip_is_the_centred_rounded_rect_the_export_writes() {
        let (_, engine) = engine();
        let plate = document(vec![
            json!({ "id": "l_1", "kind": "shape", "shape": "rect", "x": 100, "y": 50, "width": 180, "height": 40 }),
        ]);
        let wide_shape = iris_clip(&plate.layers[0], 48.6, &engine);
        let wide = bounds(&wide_shape);
        assert!((wide[2] - wide[0] - 97.2).abs() < 1e-3 && (wide[3] - wide[1] - 40.0).abs() < 1e-3, "{wide:?}");
        assert!(
            ((wide[0] + wide[2]) / 2.0 - 190.0).abs() < 1e-3 && ((wide[1] + wide[3]) / 2.0 - 70.0).abs() < 1e-3,
            "{wide:?}"
        );
        assert!((corner(&wide_shape) - 12.077).abs() < 1e-3, "{}", corner(&wide_shape));
        let small = bounds(&iris_clip(&plate.layers[0], 12.0, &engine));
        assert!((small[2] - small[0] - 24.0).abs() < 1e-3 && (small[3] - small[1] - 24.0).abs() < 1e-3, "{small:?}");
        let square = document(vec![
            json!({ "id": "l_2", "kind": "shape", "shape": "rect", "x": 0, "y": 0, "width": 120, "height": 120 }),
        ]);
        let full_shape = iris_clip(&square.layers[0], 82.1, &engine);
        let full = bounds(&full_shape);
        assert!((full[2] - full[0] - 120.0).abs() < 1e-3 && (full[3] - full[1] - 120.0).abs() < 1e-3, "{full:?}");
        assert!((corner(&full_shape) - 6.646).abs() < 1e-3, "{}", corner(&full_shape));
        let circle = bounds(&iris_clip(&square.layers[0], 30.0, &engine));
        assert!(
            (circle[2] - circle[0] - 60.0).abs() < 1e-3 && (circle[3] - circle[1] - 60.0).abs() < 1e-3,
            "{circle:?}"
        );
        for iris in [92.195_45_f32, 100.5] {
            let whole_shape = iris_clip(&plate.layers[0], iris, &engine);
            let whole = bounds(&whole_shape);
            assert!(
                (whole[2] - whole[0] - 180.0).abs() < 1e-3 && (whole[3] - whole[1] - 40.0).abs() < 1e-3,
                "{whole:?} at {iris}"
            );
            assert_eq!(corner(&whole_shape), 0.0, "at {iris}");
        }
        let gone = bounds(&iris_clip(&plate.layers[0], -8.3, &engine));
        assert!((gone[2] - gone[0]).abs() < 1e-3 && (gone[3] - gone[1]).abs() < 1e-3, "{gone:?}");
    }

    #[test]
    fn the_iris_clip_on_a_badge_grown_past_its_box_insets_the_drawn_box_by_the_stored_halves() {
        let (_, engine) = engine();
        let badge = document(vec![json!({
            "id": "l_1", "kind": "badge", "text": "Iris badge", "fontSize": 30, "fontWeight": 800, "color": "#06281c",
            "x": 870, "y": 196, "width": 180, "height": 40, "padding": 14, "radius": 8, "fill": "#34d399"
        })]);
        let layer = &badge.layers[0];
        assert_eq!(badge_size(layer, &engine), (180.0, 64.0), "the text grows the stored 180x40 box");
        let grown_shape = iris_clip(layer, 23.0, &engine);
        let grown = bounds(&grown_shape);
        assert!((grown[2] - grown[0] - 46.0).abs() < 1e-3 && (grown[3] - grown[1] - 64.0).abs() < 1e-3, "{grown:?}");
        assert!(
            ((grown[0] + grown[2]) / 2.0 - 960.0).abs() < 1e-3 && ((grown[1] + grown[3]) / 2.0 - 228.0).abs() < 1e-3,
            "{grown:?}"
        );
        assert!((corner(&grown_shape) - 19.169).abs() < 1e-2, "{}", corner(&grown_shape));
        let plate = document(vec![
            json!({ "id": "l_2", "kind": "shape", "shape": "rect", "x": 870, "y": 196, "width": 180, "height": 40 }),
        ]);
        let plate_shape = iris_clip(&plate.layers[0], 23.0, &engine);
        let whole = bounds(&plate_shape);
        assert!((whole[2] - whole[0] - 46.0).abs() < 1e-3 && (whole[3] - whole[1] - 40.0).abs() < 1e-3, "{whole:?}");
        assert!((corner(&plate_shape) - 19.169).abs() < 1e-2, "{}", corner(&plate_shape));
        assert_eq!(
            iris_clip(&plate.layers[0], 12.0, &engine).segments.first(),
            Some(&ClipSegment::Move(Point::new(972.0, 216.0))),
            "an ungrown box keeps its circle while r stays within the smaller half"
        );
        let pill = DSize::new(103.0, 73.0);
        let (wide_shape, tall_shape) = (
            iris_shape(Rect::new(100.0, 850.0, 160.0, 73.0), pill, 18.9),
            iris_shape(Rect::new(100.0, 850.0, 160.0, 73.0), pill, 44.1),
        );
        let (wide, tall) = (bounds(&wide_shape), bounds(&tall_shape));
        assert!((wide[2] - wide[0] - 94.8).abs() < 1e-3 && (wide[3] - wide[1] - 37.8).abs() < 1e-3, "{wide:?}");
        assert!(
            (corner(&wide_shape) - 18.9).abs() < 1e-3,
            "the radius stays r while r is within the smaller half: {}",
            corner(&wide_shape)
        );
        assert!((tall[2] - tall[0] - 145.2).abs() < 1e-3 && (tall[3] - tall[1] - 73.0).abs() < 1e-3, "{tall:?}");
        assert!((corner(&tall_shape) - 26.08).abs() < 1e-2, "{}", corner(&tall_shape));
    }

    #[test]
    fn a_rect_with_a_clip_on_both_edges_exports_the_nested_clips_around_its_box() {
        let rect = json!({
            "id": "clip-rect", "kind": "shape", "shape": "rect", "x": 300, "y": 300, "width": 400, "height": 300, "duration": 15,
            "fill": "#86aaff", "stroke": null, "radius": 0,
            "transitionIn": { "kind": "wipe", "duration": 10, "easing": "linear" },
            "transitionOut": { "kind": "circleIris", "duration": 10, "easing": "linear" }
        });
        let tsx = to_tsx(&document(vec![rect.clone()]), 1920, 1080);
        assert_eq!(tsx.matches("clipPath:").count(), 2, "{tsx}");
        for needle in [
            "const enter = () => interpolate(frame(), [0, 10], [0, 1], { easing: EASE.linear, extrapolateLeft: \"clamp\", extrapolateRight: \"clamp\" });\n",
            "const leave = () => 1 - interpolate(frame(), [5, 15], [0, 1], { easing: EASE.linear, extrapolateLeft: \"clamp\", extrapolateRight: \"clamp\" });\n",
            "const irisLeave = () => leave() * Math.hypot(200, 150);\n",
            "const irisLeaveRound = () => { const r = irisLeave(); const m = Math.min(200, 150); return Math.max(0, r <= m ? r : (m * (Math.hypot(200, 150) - r)) / (Math.hypot(200, 150) - m)); };\n",
            "        clipPath: `inset(0 ${(1 - enter()) * 100}% 0 0)`,\n      }}\n    >\n      <View style={{ position: \"absolute\", left: 0, top: 0, width: \"100%\", height: \"100%\", clipPath: `inset(${150 - Math.min(150, irisLeave())}px ${200 - Math.min(200, irisLeave())}px ${150 - Math.min(150, irisLeave())}px ${200 - Math.min(200, irisLeave())}px round ${irisLeaveRound()}px)` }}>\n        <View style={{ position: \"absolute\", left: 0, top: 0, width: \"100%\", height: \"100%\", backgroundColor: \"#86aaff\", borderRadius: 0 }} />\n      </View>\n    </View>\n",
        ] {
            assert!(tsx.contains(needle), "{needle:?} is missing from\n{tsx}");
        }
        assert_eq!(tsx.matches("<View").count(), 3, "{tsx}");
        let mut wiped = rect.clone();
        wiped["transitionOut"] = Value::Null;
        let tsx = to_tsx(&document(vec![wiped]), 1920, 1080);
        assert_eq!(tsx.matches("clipPath:").count(), 1, "{tsx}");
        assert!(
            tsx.contains("        clipPath: `inset(0 ${(1 - enter()) * 100}% 0 0)`,\n        backgroundColor: \"#86aaff\",\n        borderRadius: 0,\n      }}\n    />\n"),
            "{tsx}"
        );
        assert!(!tsx.contains("irisLeave"), "{tsx}");
        let mut irised = rect;
        irised["transitionIn"] = Value::Null;
        let tsx = to_tsx(&document(vec![irised]), 1920, 1080);
        assert_eq!(tsx.matches("clipPath:").count(), 1, "{tsx}");
        assert!(
            tsx.contains("        clipPath: `inset(${150 - Math.min(150, irisLeave())}px ${200 - Math.min(200, irisLeave())}px ${150 - Math.min(150, irisLeave())}px ${200 - Math.min(200, irisLeave())}px round ${irisLeaveRound()}px)`,\n        backgroundColor: \"#86aaff\",\n        borderRadius: 0,\n      }}\n    />\n"),
            "{tsx}"
        );
        assert!(!tsx.contains("const enter"), "{tsx}");
    }

    #[test]
    fn a_badge_with_a_clip_on_both_edges_exports_its_cover_under_both_clips_before_the_text() {
        let badge = json!({
            "id": "clip-badge", "kind": "badge", "text": "Both", "x": 300, "y": 700, "width": 120, "height": 40, "duration": 15,
            "fill": "#f5b541", "stroke": "#00000040", "strokeWidth": 1, "radius": 8, "padding": 12, "shadow": { "color": "#00000080", "x": 2, "y": 3, "blur": 4 },
            "transitionIn": { "kind": "wipe", "duration": 10, "easing": "linear" },
            "transitionOut": { "kind": "circleIris", "duration": 10, "easing": "linear" }
        });
        let tsx = to_tsx(&document(vec![badge.clone()]), 1920, 1080);
        assert_eq!(tsx.matches("<View").count(), 3, "{tsx}");
        assert_eq!(tsx.matches("clipPath:").count(), 2, "{tsx}");
        let tag_order = [
            "clipPath: `inset(0 ${(1 - enter()) * 100}% 0 0)`",
            "clipPath: `inset(${20 - Math.min(20, irisLeave())}px",
            "backgroundColor: \"#f5b541\"",
            "<Text ",
        ]
        .map(|needle| tsx.find(needle).expect("a tag"));
        assert!(tag_order.windows(2).all(|pair| pair[0] < pair[1]), "{tag_order:?}\n{tsx}");
        for needle in [
            "        position: \"absolute\",\n        left: 300,\n        top: 700,\n        clipPath: `inset(0 ${(1 - enter()) * 100}% 0 0)`,\n      }}\n    >\n      <View style={{ clipPath: `inset(${20 - Math.min(20, irisLeave())}px ${60 - Math.min(60, irisLeave())}px ${20 - Math.min(20, irisLeave())}px ${60 - Math.min(60, irisLeave())}px round ${irisLeaveRound()}px)` }}>\n        <View\n          style={{\n            minWidth: 120,\n            minHeight: 40,\n            backgroundColor: \"#f5b541\",\n            borderRadius: 8,\n            borderWidth: 1,\n            borderColor: \"#00000040\",\n            boxShadow: \"2px 3px 4px #00000080\",\n            padding: 12,\n            alignItems: \"center\",\n            justifyContent: \"center\",\n          }}\n        >\n          <Text style={{ fontSize: 20, fontFamily: \"Inter\", fontWeight: 600, lineHeight: 24, textAlign: \"center\", color: \"#0b0d11\", flexShrink: 0 }}>{\"Both\"}</Text>\n        </View>\n      </View>\n    </View>\n",
            "const irisLeave = () => leave() * Math.hypot(60, 20);\n",
        ] {
            assert!(tsx.contains(needle), "{needle:?} is missing from\n{tsx}");
        }
        let mut single = badge;
        single["transitionOut"] = Value::Null;
        let tsx = to_tsx(&document(vec![single]), 1920, 1080);
        assert_eq!(tsx.matches("<View").count(), 1, "{tsx}");
        assert_eq!(tsx.matches("clipPath:").count(), 1, "{tsx}");
        assert!(
            tsx.contains("        clipPath: `inset(0 ${(1 - enter()) * 100}% 0 0)`,\n        backgroundColor: \"#f5b541\",\n        borderRadius: 8,\n        borderWidth: 1,\n        borderColor: \"#00000040\",\n        boxShadow: \"2px 3px 4px #00000080\",\n        padding: 12,\n"),
            "{tsx}"
        );
        assert!(!tsx.contains("irisLeave"), "{tsx}");
    }

    #[derive(Debug)]
    enum Clip {
        Rect(Rect),
        Path(ClipShape),
    }

    fn clips(layer: &Layer, local: u32, engine: &SkiaTextEngine) -> Vec<Clip> {
        let mut list = DisplayList::new(DSize::new(1000.0, 1000.0), 1.0, Rgba::TRANSPARENT);
        let placed = place(layer, local, 1000.0, 1000.0, engine).expect("placed");
        paint_layer(&mut list, layer, &placed, 1.0, engine);
        list.items()
            .iter()
            .filter_map(|item| match item {
                DisplayItem::ClipRect(rect) => Some(Clip::Rect(*rect)),
                DisplayItem::ClipPath { shape } => Some(Clip::Path(shape.clone())),
                _ => None,
            })
            .collect()
    }

    fn outline(clip: &Clip) -> ([f32; 4], f32) {
        match clip {
            Clip::Rect(rect) => ([rect.x, rect.y, rect.x + rect.width, rect.y + rect.height], 0.0),
            Clip::Path(shape) => {
                let bounds = bounds(shape);
                let Some(ClipSegment::Move(at)) = shape.segments.first() else {
                    panic!("the outline starts with a move: {shape:?}")
                };
                let radius = if at.y == bounds[1] { at.x - bounds[0] } else { (bounds[2] - bounds[0]) / 2.0 };
                (bounds, radius)
            }
        }
    }

    fn close(a: ([f32; 4], f32), b: ([f32; 4], f32)) -> bool {
        a.0.iter().zip(b.0).all(|(x, y)| (x - y).abs() < 1e-3) && (a.1 - b.1).abs() < 1e-3
    }

    fn exported(kind: TransitionKind, p: f32, rect: Rect) -> ([f32; 4], f32) {
        match kind {
            TransitionKind::Wipe => ([rect.x, rect.y, rect.x + rect.width * p, rect.y + rect.height], 0.0),
            TransitionKind::CircleIris => {
                let (half_w, half_h) = (rect.width / 2.0, rect.height / 2.0);
                let (smaller, full) = (half_w.min(half_h), half_w.hypot(half_h));
                let radius = p * full;
                let inset = |half: f32| half - half.min(radius);
                let round =
                    if radius <= smaller { radius } else { (smaller * (full - radius) / (full - smaller)).max(0.0) };
                (
                    [
                        rect.x + inset(half_w),
                        rect.y + inset(half_h),
                        rect.x + rect.width - inset(half_w),
                        rect.y + rect.height - inset(half_h),
                    ],
                    round,
                )
            }
            _ => panic!("only a wipe or an iris clips"),
        }
    }

    fn both_edges(in_kind: &str, out_kind: &str, window: u32) -> EditDocument {
        document(vec![json!({
            "id": "same", "kind": "shape", "shape": "rect", "x": 700, "y": 700, "width": 300, "height": 200, "duration": 15,
            "fill": "#2dd4bf", "stroke": null, "radius": 0,
            "transitionIn": { "kind": in_kind, "duration": window, "easing": "linear" },
            "transitionOut": { "kind": out_kind, "duration": window, "easing": "linear" }
        })])
    }

    fn assert_paints_the_exported_clips(layer: &Layer, window: u32, shapes: [&str; 3], engine: &SkiaTextEngine) {
        let rect = Rect::new(700.0, 700.0, 300.0, 200.0);
        let kind = |out: bool| {
            if out { &layer.transition_out } else { &layer.transition_in }.as_ref().expect("the transition").kind
        };
        let enter = |local: u32| (local as f32 / window as f32).min(1.0);
        let leave = |local: u32| 1.0 - local.saturating_sub(15 - window) as f32 / window as f32;
        for (local, shapes) in [5, 7, 12].into_iter().zip(shapes) {
            let painted = clips(layer, local, engine);
            assert_eq!(painted.len(), 2, "frame {local}: {painted:?}");
            let drawn: String = painted
                .iter()
                .map(|clip| match clip {
                    Clip::Rect(_) => 'r',
                    Clip::Path(_) => 'p',
                })
                .collect();
            assert_eq!(drawn, shapes, "frame {local}");
            for (clip, expected) in painted
                .iter()
                .zip([exported(kind(false), enter(local), rect), exported(kind(true), leave(local), rect)])
            {
                let painted = outline(clip);
                assert!(
                    close(painted, expected),
                    "frame {local}: {clip:?} reads {painted:?}; the export's inset reads {expected:?}"
                );
            }
        }
    }

    #[test]
    fn the_painter_pushes_each_edge_own_clip_when_the_same_kind_sits_on_both_edges() {
        let (_, engine) = engine();
        for (in_kind, out_kind, window, shapes) in [
            ("wipe", "wipe", 9, ["rr", "rr", "rr"]),
            ("circleIris", "circleIris", 10, ["pp", "pp", "rp"]),
            ("wipe", "circleIris", 10, ["rp", "rp", "rp"]),
        ] {
            let doc = both_edges(in_kind, out_kind, window);
            assert_paints_the_exported_clips(&doc.layers[0], window, shapes, &engine);
        }
        let wipes = &both_edges("wipe", "wipe", 9).layers[0];
        let wiped = |p: f32| ([700.0, 700.0, 700.0 + 300.0 * p, 900.0], 0.0);
        let full_box = ([700.0, 700.0, 1000.0, 900.0], 0.0);
        for (local, expected) in [
            (5, [wiped(5.0 / 9.0), full_box]),
            (7, [wiped(7.0 / 9.0), wiped(1.0 - 1.0 / 9.0)]),
            (12, [full_box, wiped(1.0 - 6.0 / 9.0)]),
        ] {
            let painted: Vec<([f32; 4], f32)> = clips(wipes, local, &engine).iter().map(outline).collect();
            assert!(painted.iter().zip(expected).all(|(a, b)| close(*a, b)), "frame {local}: {painted:?}");
        }
        let irises = &both_edges("circleIris", "circleIris", 10).layers[0];
        let full = 150.0_f32.hypot(100.0);
        let disc = |p: f32| ([850.0 - p * full, 800.0 - p * full, 850.0 + p * full, 800.0 + p * full], p * full);
        let at_five: Vec<([f32; 4], f32)> = clips(irises, 5, &engine).iter().map(outline).collect();
        assert!(
            close(at_five[0], disc(0.5)),
            "frame 5: the in iris is a circle of r = p_in * hypot(150, 100): {at_five:?}"
        );
        assert!(close(at_five[1], full_box), "frame 5: the out edge's full box before its window: {at_five:?}");
        let at_seven: Vec<([f32; 4], f32)> = clips(irises, 7, &engine).iter().map(outline).collect();
        let rounded = |p: f32| {
            let r = p * full;
            ([850.0 - r, 700.0, 850.0 + r, 900.0], 100.0 * (full - r) / (full - 100.0))
        };
        assert!(
            at_seven.iter().zip([rounded(0.7), rounded(0.8)]).all(|(a, b)| close(*a, b)),
            "frame 7: two irises of their own radius, both inside the box: {at_seven:?}"
        );
    }

    #[test]
    fn a_rect_with_the_same_clip_kind_on_both_edges_exports_two_nested_clips_the_painter_matches() {
        let (_, engine) = engine();
        let wipes = to_tsx(&both_edges("wipe", "wipe", 9), 1920, 1080);
        assert_eq!(wipes.matches("clipPath:").count(), 2, "{wipes}");
        for needle in [
            "const enter = () => interpolate(frame(), [0, 9], [0, 1], { easing: EASE.linear, extrapolateLeft: \"clamp\", extrapolateRight: \"clamp\" });\n",
            "const leave = () => 1 - interpolate(frame(), [6, 15], [0, 1], { easing: EASE.linear, extrapolateLeft: \"clamp\", extrapolateRight: \"clamp\" });\n",
            "        clipPath: `inset(0 ${(1 - enter()) * 100}% 0 0)`,\n      }}\n    >\n      <View style={{ position: \"absolute\", left: 0, top: 0, width: \"100%\", height: \"100%\", clipPath: `inset(0 ${(1 - leave()) * 100}% 0 0)` }}>\n",
        ] {
            assert!(wipes.contains(needle), "{needle:?} is missing from\n{wipes}");
        }
        assert_eq!(wipes.matches("<View").count(), 3, "{wipes}");
        let irises = to_tsx(&both_edges("circleIris", "circleIris", 9), 1920, 1080);
        assert_eq!(irises.matches("clipPath:").count(), 2, "{irises}");
        for needle in [
            "const irisEnter = () => enter() * Math.hypot(150, 100);\n",
            "const irisEnterRound = () => { const r = irisEnter(); const m = Math.min(150, 100); return Math.max(0, r <= m ? r : (m * (Math.hypot(150, 100) - r)) / (Math.hypot(150, 100) - m)); };\n",
            "const irisLeave = () => leave() * Math.hypot(150, 100);\n",
            "const irisLeaveRound = () => { const r = irisLeave(); const m = Math.min(150, 100); return Math.max(0, r <= m ? r : (m * (Math.hypot(150, 100) - r)) / (Math.hypot(150, 100) - m)); };\n",
            "        clipPath: `inset(${100 - Math.min(100, irisEnter())}px ${150 - Math.min(150, irisEnter())}px ${100 - Math.min(100, irisEnter())}px ${150 - Math.min(150, irisEnter())}px round ${irisEnterRound()}px)`,\n      }}\n    >\n      <View style={{ position: \"absolute\", left: 0, top: 0, width: \"100%\", height: \"100%\", clipPath: `inset(${100 - Math.min(100, irisLeave())}px ${150 - Math.min(150, irisLeave())}px ${100 - Math.min(100, irisLeave())}px ${150 - Math.min(150, irisLeave())}px round ${irisLeaveRound()}px)` }}>\n",
        ] {
            assert!(irises.contains(needle), "{needle:?} is missing from\n{irises}");
        }
        assert_eq!(irises.matches("<View").count(), 3, "{irises}");
        for (in_kind, out_kind, shapes) in
            [("wipe", "wipe", ["rr", "rr", "rr"]), ("circleIris", "circleIris", ["pr", "pp", "rp"])]
        {
            assert_paints_the_exported_clips(&both_edges(in_kind, out_kind, 9).layers[0], 9, shapes, &engine);
        }
    }

    #[test]
    fn a_stroke_layer_with_a_clip_transition_is_clipped_to_its_box_outside_the_window_like_the_export() {
        let (fonts, engine) = engine();
        let doc = document(vec![
            json!({ "id": "l_1", "kind": "shape", "shape": "arrow", "x": 50, "y": 30, "width": 288, "height": 32, "duration": 40, "fill": null, "stroke": "#a78bfa", "strokeWidth": 8,
                     "transitionOut": { "kind": "circleIris", "duration": 10, "easing": "linear" } }),
            json!({ "id": "l_2", "kind": "shape", "shape": "line", "x": 50, "y": 80, "width": 200, "height": 20, "duration": 40, "fill": null, "stroke": "#a78bfa", "strokeWidth": 4,
                     "transitionIn": { "kind": "wipe", "duration": 10, "easing": "linear" } }),
        ]);
        let plain = document(vec![
            json!({ "id": "l_3", "kind": "shape", "shape": "arrow", "x": 50, "y": 30, "width": 288, "height": 32, "duration": 40, "fill": null, "stroke": "#a78bfa", "strokeWidth": 8 }),
        ]);
        let ink_columns = |list: &DisplayList, (y0, y1): (usize, usize)| -> (usize, usize) {
            let width = list.size().width as usize;
            let pixels = paint(list, &fonts);
            let columns: Vec<usize> =
                (0..width).filter(|&x| (y0..y1).any(|y| pixels[(y * width + x) * 4 + 3] > 32)).collect();
            (*columns.first().expect("ink"), *columns.last().expect("ink"))
        };
        let before = overlay(&doc, 15, 400.0, 120.0, 1.0, &engine);
        assert_eq!(ink_columns(&before, (30, 62)), (50, 337), "the arrow is flush with its box before its iris window");
        assert_eq!(ink_columns(&before, (80, 100)), (50, 249), "the line is flush with its box after its wipe window");
        let unclipped = overlay(&plain, 15, 400.0, 120.0, 1.0, &engine);
        assert_eq!(
            ink_columns(&unclipped, (30, 62)),
            (46, 341),
            "without a clip transition the round caps overhang as the Path does"
        );
        let clips: Vec<Rect> = before
            .items()
            .iter()
            .filter_map(|item| match item {
                DisplayItem::ClipRect(rect) => Some(*rect),
                _ => None,
            })
            .collect();
        assert_eq!(clips, vec![Rect::new(50.0, 30.0, 288.0, 32.0), Rect::new(50.0, 80.0, 200.0, 20.0)], "{clips:?}");
    }

    #[test]
    fn the_stroke_path_keeps_the_path_geometry_the_exported_line_and_arrow_draw() {
        let points = |shape: Shape| -> Vec<(f32, f32)> {
            let drawing = shape_drawing(shape, 200.0, 20.0, 6.0, None, Some((0xa78bfa, 4.0)));
            drawing
                .ops
                .iter()
                .filter_map(|op| match op {
                    CanvasOp::Path(PathOp::MoveTo(Num::Const(x), Num::Const(y)))
                    | CanvasOp::Path(PathOp::LineTo(Num::Const(x), Num::Const(y))) => Some((*x - 3.0, *y - 3.0)),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(points(Shape::Line), vec![(0.0, 10.0), (200.0, 10.0)]);
        let arrow = points(Shape::Arrow);
        let (back, half) = (ARROW_HEAD * ARROW_ANGLE.cos(), ARROW_HEAD * ARROW_ANGLE.sin());
        for (point, expected) in arrow.iter().zip([
            (0.0, 10.0),
            (200.0, 10.0),
            (200.0 - back, 10.0 + half),
            (200.0, 10.0),
            (200.0 - back, 10.0 - half),
        ]) {
            assert!((point.0 - expected.0).abs() < 1e-4 && (point.1 - expected.1).abs() < 1e-4, "{arrow:?}");
        }
        assert_eq!(arrow.len(), 5, "{arrow:?}");
    }

    #[test]
    fn an_ungrown_box_keeps_yesterday_iris_clip_bit_for_bit() {
        let yesterday = |rect: Rect, radius: f32| {
            let radius = radius.max(0.0);
            let (half_w, half_h) = (rect.width / 2.0, rect.height / 2.0);
            let smaller = half_w.min(half_h);
            if radius <= smaller {
                return circle(rect, radius);
            }
            let full = half_w.hypot(half_h);
            let (reach_w, reach_h) = (half_w.min(radius), half_h.min(radius));
            rounded_box(
                rect.x + half_w - reach_w,
                rect.y + half_h - reach_h,
                rect.x + half_w + reach_w,
                rect.y + half_h + reach_h,
                (smaller * (full - radius) / (full - smaller)).max(0.0),
            )
        };
        for (x, y, w, h) in [
            (870.0, 196.0, 180.0, 40.0),
            (800.0, 100.0, 120.0, 120.0),
            (70.3, 51.41, 103.0, 73.0),
            (-5.5, 300.25, 1536.0, 130.0),
            (0.0, 0.0, 40.0, 180.0),
        ] {
            for radius in [-8.3, 0.0, 1.84, 12.0, 19.19, 23.0, 36.5, 48.6, 63.06, 82.1, 92.195, 100.5, 169.7, 849.4] {
                let rect = Rect::new(x, y, w, h);
                assert_eq!(iris_shape(rect, DSize::new(w, h), radius), yesterday(rect, radius), "{rect:?} at {radius}");
            }
        }
    }

    #[test]
    fn the_iris_export_rounds_by_the_smaller_half_falling_to_zero() {
        let mut reel = EditDocument::read_sidecar(SIDECAR, |_| 30.0)
            .expect("the shared fixture parses")
            .remove("reel")
            .expect("the reel");
        let badge = json!({ "layers": [
            { "id": "iris-badge", "kind": "badge", "name": "Iris badge", "text": "Iris badge", "x": 870, "y": 196, "width": 180, "height": 40, "duration": 60,
              "transitionOut": { "kind": "circleIris", "duration": 10, "easing": "linear" } }
        ] });
        reel.layers.extend(EditDocument::from_value(&badge, 30.0).expect("the badge").layers);
        let tsx = to_tsx(&reel, 1920, 1080);
        for needle in [
            "const irisLeave = () => leave() * Math.hypot(90, 20);\n",
            "const irisLeaveRound = () => { const r = irisLeave(); const m = Math.min(90, 20); return Math.max(0, r <= m ? r : (m * (Math.hypot(90, 20) - r)) / (Math.hypot(90, 20) - m)); };\n",
            "clipPath: `inset(${20 - Math.min(20, irisLeave())}px ${90 - Math.min(90, irisLeave())}px ${20 - Math.min(20, irisLeave())}px ${90 - Math.min(90, irisLeave())}px round ${irisLeaveRound()}px)`",
            "const irisEnterRound = () => { const r = irisEnter(); const m = 60; return Math.max(0, r <= m ? r : (m * (Math.hypot(60, 60) - r)) / (Math.hypot(60, 60) - m)); };\n",
            "clipPath: `inset(${60 - Math.min(60, irisEnter())}px ${60 - Math.min(60, irisEnter())}px ${60 - Math.min(60, irisEnter())}px ${60 - Math.min(60, irisEnter())}px round ${irisEnterRound()}px)`",
        ] {
            assert!(tsx.contains(needle), "{needle:?} is missing from\n{tsx}");
        }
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

    const SIDECAR: &str = include_str!("../tests/fixtures/studio/studio-sidecar.json");

    #[test]
    fn the_new_easings_and_slides_parse_place_and_export() {
        let (_, engine) = engine();
        let compositions = EditDocument::read_sidecar(SIDECAR, |_| 30.0).expect("the shared fixture parses");
        assert_eq!(compositions.len(), 2);
        let reel = &compositions["reel"];
        assert_eq!((reel.layers.len(), compositions["still"].layers.len()), (6, 1));
        assert_eq!(
            reel.layers[0]
                .keyframes
                .x
                .iter()
                .map(|keyframe| (keyframe.frame, keyframe.value, keyframe.easing))
                .collect::<Vec<_>>(),
            vec![(0, 40.0, Easing::EaseOut), (20, 120.0, Easing::EaseIn), (40, 200.0, Easing::Linear)]
        );
        let bar = reel.layers.iter().find(|layer| layer.id == "shape-1").expect("the bar");
        assert_eq!(
            bar.transition_in,
            Some(Transition { kind: TransitionKind::SlideDown, duration: 10, easing: Easing::EaseOut })
        );
        assert_eq!(
            bar.transition_out,
            Some(Transition { kind: TransitionKind::SlideRight, duration: 10, easing: Easing::EaseOut }),
            "a transition without an easing enters with easeOut"
        );
        assert_eq!(place(bar, 0, 1920.0, 1080.0, &engine), None, "a slide at p = 0 is fully transparent");
        let five = place(bar, 5, 1920.0, 1080.0, &engine).expect("placed");
        assert!((five.top - (500.0 - 0.125 * 524.0)).abs() < 1e-3, "{five:?}");
        assert!((five.opacity - 0.9).abs() < 1e-6, "the slide's factor is 1 at p = 0.875: {five:?}");
        let leaving = place(bar, 25, 1920.0, 1080.0, &engine).expect("placed");
        assert!((leaving.left - (20.0 - 0.875 * 320.0)).abs() < 1e-3, "p is 0.125 halfway out: {leaving:?}");
        assert!((leaving.opacity - 0.225).abs() < 1e-6, "{leaving:?}");
        let tsx = to_tsx(reel, 1920, 1080);
        for needle in [
            "  easeIn: Easing.in(Easing.cubic),\n",
            "top: 500 - (1 - enter()) * (500 + 24),",
            "left: 20 - (1 - leave()) * (20 + 300),",
            "opacity: 0.9 * Math.min(1, 2 * enter()) * Math.min(1, 2 * leave()),",
        ] {
            assert!(tsx.contains(needle), "{needle:?} is missing from\n{tsx}");
        }
    }

    fn keeps(stored: &Value, stated: &Value) -> bool {
        match (stored, stated) {
            (Value::Object(stored), Value::Object(stated)) => {
                stated.iter().all(|(key, value)| stored.get(key).is_some_and(|stored| keeps(stored, value)))
            }
            (Value::Array(stored), Value::Array(stated)) => {
                stored.len() == stated.len() && stored.iter().zip(stated).all(|(stored, stated)| keeps(stored, stated))
            }
            (Value::Number(stored), Value::Number(stated)) => stored.as_f64() == stated.as_f64(),
            _ => stored == stated,
        }
    }

    #[test]
    fn the_shared_fixture_round_trips_through_the_sidecar() {
        let first = EditDocument::read_sidecar(SIDECAR, |_| 30.0).expect("the shared fixture parses");
        let again =
            EditDocument::read_sidecar(&EditDocument::sidecar_value(&first).to_string(), |_| 30.0).expect("reads back");
        assert_eq!(first, again);
        let fixture: Value = serde_json::from_str(SIDECAR).expect("JSON");
        for (id, document) in &first {
            let stored = document.to_value()["layers"].clone();
            let stated = &fixture["compositions"][id]["layers"];
            assert!(keeps(&stored, stated), "{id}: what the fixture states is not all kept in {stored}");
        }
        let direct = EditDocument::from_value(&fixture["compositions"]["reel"], 30.0).expect("the reel document");
        assert_eq!(
            direct.to_value(),
            first["reel"].to_value(),
            "the sidecar read parses the reel as the document itself"
        );
    }

    const FIDELITY_SCENE: &str = r##"import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "nsh-motion";
OVERLAY_IMPORT
function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#101820" }}>
      <View style={{ position: "absolute", left: frame() * 8, top: 900, width: 40, height: 40, backgroundColor: "#38bdf8" }} />
      <Text style={{ position: "absolute", left: 1500, top: 1000, fontSize: 28, color: "#f8fafc" }}>{`frame ${frame()}`}</Text>
OVERLAY_LINE
    </AbsoluteFill>
  );
}

mount(() => <Composition id="reel" width={1920} height={1080} fps={30} durationInFrames={60} component={Scene} />);
"##;

    fn psnr(a: &[u8], b: &[u8]) -> f64 {
        let squared: f64 = a.iter().zip(b).map(|(&x, &y)| (f64::from(x) - f64::from(y)).powi(2)).sum();
        let mse = squared / a.len() as f64;
        if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0 * 255.0 / mse).log10() }
    }

    fn luma_at(width: usize, pixels: &[u8], x: usize, y: usize) -> u8 {
        let at = (y * width + x) * 4;
        (0.299 * f64::from(pixels[at]) + 0.587 * f64::from(pixels[at + 1]) + 0.114 * f64::from(pixels[at + 2])) as u8
    }

    fn dark_pixels(width: usize, pixels: &[u8], x0: usize, x1: usize, y0: usize, y1: usize) -> usize {
        (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .filter(|&(x, y)| luma_at(width, pixels, x, y) < 128)
            .count()
    }

    fn fidelity_still(entry: &Path, dir: &Path, frame: u32, studio: Option<&EditDocument>) -> (usize, Vec<u8>) {
        let output =
            dir.join(format!("{}-{frame}.png", entry.file_stem().and_then(|stem| stem.to_str()).unwrap_or("still")));
        let mut job = crate::StillJob::new(entry, &output);
        job.frame = frame;
        job.scale = 1.0;
        job.studio = studio.map(|document| ("reel".to_owned(), document.clone()));
        crate::render_still(&job).expect("renders the still");
        let bytes = std::fs::read(&output).expect("the PNG");
        let mut reader = png::Decoder::new(std::io::Cursor::new(&bytes)).read_info().expect("a PNG header");
        let mut buffer = vec![0; reader.output_buffer_size().expect("a buffer size")];
        let info = reader.next_frame(&mut buffer).expect("PNG pixels");
        buffer.truncate(info.buffer_size());
        (info.width as usize, buffer)
    }

    #[test]
    fn the_exported_tsx_reproduces_the_studio_render_of_the_fixture_with_a_wide_and_a_left_aligned_badge() {
        let dir = tempfile::Builder::new().prefix("nsh-motion-studio-fidelity-").tempdir().expect("a temp dir");
        let mut reel = EditDocument::read_sidecar(SIDECAR, |_| 30.0)
            .expect("the shared fixture parses")
            .remove("reel")
            .expect("the reel");
        let extra = json!({ "layers": [
            { "id": "wide", "kind": "badge", "name": "Wide", "text": "A BADGE WHOSE TEXT IS MUCH WIDER THAN ITS BOX", "x": 60, "y": 760, "width": 120, "height": 40, "align": "left", "from": 0, "duration": 60 },
            { "id": "left", "kind": "badge", "name": "Left", "text": "LEFT ALIGNED", "x": 60, "y": 860, "width": 360, "height": 56, "align": "left", "from": 0, "duration": 60 }
        ] });
        reel.layers.extend(EditDocument::from_value(&extra, 30.0).expect("the extra badges").layers);
        let base = dir.path().join("base.tsx");
        let check = dir.path().join("check.tsx");
        let plain = FIDELITY_SCENE.replace("OVERLAY_IMPORT\n", "").replace("OVERLAY_LINE\n", "");
        std::fs::write(&base, &plain).expect("writes the base entry");
        let exported = FIDELITY_SCENE
            .replace("OVERLAY_IMPORT", "import { StudioOverlay } from \"./studio-overlay\";")
            .replace("OVERLAY_LINE", "<StudioOverlay />");
        std::fs::write(&check, exported).expect("writes the export entry");
        std::fs::write(dir.path().join("studio-overlay.tsx"), to_tsx(&reel, 1920, 1080)).expect("writes the module");
        let mut worst = f64::INFINITY;
        for frame in [0, 3, 12, 25, 45, 58] {
            let (width, rendered) = fidelity_still(&base, dir.path(), frame, Some(&reel));
            let (other, exported) = fidelity_still(&check, dir.path(), frame, None);
            assert_eq!((width, other), (1920, 1920));
            let db = psnr(&rendered, &exported);
            worst = worst.min(db);
            assert!(db > 40.0, "frame {frame}: {db:.2} dB between the studio render and the exported TSX");
        }
        eprintln!("FIDELITY_PSNR min={worst:.2} dB over frames 0, 3, 12, 25, 45, 58 at 1920x1080");
        let (width, rendered) = fidelity_still(&base, dir.path(), 25, Some(&reel));
        let (_, exported) = fidelity_still(&check, dir.path(), 25, None);
        let pill_rows = |pixels: &[u8]| {
            let rows: Vec<usize> = (0..120).filter(|&y| luma_at(width, pixels, 305, y) > 100).collect();
            (rows[0], rows[rows.len() - 1])
        };
        for (name, pixels) in [("render", &rendered), ("export", &exported)] {
            assert_eq!(
                luma_at(width, pixels, 300, 765),
                255,
                "{name}: the wide badge's pill grows past its 120 px box"
            );
            assert_eq!(luma_at(width, pixels, 100, 765), 255, "{name}: the pill's top padding is white");
            let (left, right) =
                (dark_pixels(width, pixels, 76, 185, 870, 906), dark_pixels(width, pixels, 295, 404, 870, 906));
            assert!(
                left > 50 && right == 0,
                "{name}: LEFT ALIGNED sits at the pill's left edge: {left} dark pixels left, {right} right"
            );
        }
        assert_eq!(
            pill_rows(&rendered),
            pill_rows(&exported),
            "the bordered NEW badge is as tall in the render as in the export"
        );
        assert_eq!(pill_rows(&exported), (20, 69), "the export grows the badge to its text, padding and border");
    }

    #[test]
    fn the_tsx_export_names_each_layer_and_its_keyframes() {
        let doc = document(vec![
            json!({
                "id": "l_ab12", "kind": "text", "name": "Headline", "text": "Hi\nthere", "from": 3, "x": 10,
                "keyframes": { "x": [{ "frame": 0, "value": 10, "easing": "easeOut" }, { "frame": 24, "value": 110 }] },
                "transitionIn": { "kind": "slideUp", "duration": 12, "easing": "spring" }
            }),
            json!({ "id": "9l", "kind": "shape", "shape": "star", "scale": 1.5, "shadow": { "color": "#00000080", "x": 2, "y": 3, "blur": 4 },
                     "keyframes": { "rotation": [{ "frame": 0, "value": 0 }, { "frame": 30, "value": 360, "easing": "spring" }] } }),
            json!({ "id": "l_3", "kind": "badge", "text": "New", "stroke": "#ff8800", "strokeWidth": 2, "shadow": { "color": "#00000040", "x": 0, "y": 4, "blur": 8 } }),
            json!({ "id": "l_5", "kind": "badge", "text": "Left", "align": "left", "x": 10 }),
            json!({ "id": "l_4", "kind": "text", "text": "Hidden", "visible": false }),
        ]);
        let tsx = to_tsx(&doc, 320, 180);
        assert_eq!(tsx.matches("<Sequence ").count(), 4, "{tsx}");
        for needle in [
            "function Layer_l_ab12()",
            "function Layer_n9l()",
            "import { Text, View } from \"nsh\";",
            "import { AbsoluteFill, Sequence, Easing, Star, interpolate, keyframes, useCurrentFrame } from \"nsh-motion\";",
            "const xAt = keyframes([{ at: 0, value: 10, easing: EASE.easeOut }, { at: 24, value: 110 }]);",
            "const enter = () => interpolate(frame(), [0, 12], [0, 1], { easing: EASE.spring, extrapolateLeft: \"clamp\", extrapolateRight: \"clamp\" });",
            "left: xAt(frame())",
            "top: (1 - enter()) * 180,",
            "opacity: Math.min(1, 2 * enter()),",
            "<Sequence from={3} durationInFrames={30} name={\"Headline\"}>",
            "transform: `rotate(${rotationAt(frame())}deg) scale(1.5)`",
            "const rotationAt = keyframes([{ at: 0, value: 0 }, { at: 30, value: 360, easing: EASE.spring }]);",
            "<Star fill=\"#86aaff\" cx={120} cy={120} outerRadius={120} innerRadius={54} points={5} stroke=\"none\" style={{ filter: \"drop-shadow(2px 3px 4px #00000080)\" }} />",
            "borderWidth: 2,",
            "borderColor: \"#ff8800\",",
            "boxShadow: \"0px 4px 8px #00000040\"",
            "<Text style={{ fontSize: 20, fontFamily: \"Inter\", fontWeight: 600, lineHeight: 24, textAlign: \"center\", color: \"#0b0d11\", flexShrink: 0 }}>{\"New\"}</Text>",
            "minWidth: 360,\n        minHeight: 56,",
            "padding: 16,\n        alignItems: \"center\",\n        justifyContent: \"center\",",
            "export function StudioOverlay()",
        ] {
            assert!(tsx.contains(needle), "{needle:?} is missing from\n{tsx}");
        }
        let component = |name: &str| {
            let start = tsx.find(&format!("function {name}()")).expect("a component");
            let end = tsx[start + 1..].find("\nfunction ").map_or(tsx.len(), |offset| start + 1 + offset);
            &tsx[start..end]
        };
        assert!(
            component("Layer_l_5")
                .contains("padding: 16,\n        alignItems: \"flex-start\",\n        justifyContent: \"center\","),
            "{}",
            component("Layer_l_5")
        );
        let headline = component("Layer_l_ab12");
        assert!(headline.contains("justifyContent: \"flex-start\","), "{headline}");
        assert!(!headline.contains("justifyContent: \"center\""), "a text layer is anchored at the top: {headline}");
        assert!(!component("Layer_n9l").contains("justifyContent"), "a shape has no content to justify");
        assert!(!tsx.contains("Hidden"));
        let empty = to_tsx(&EditDocument::default(), 320, 180);
        assert!(empty.contains("return null;") && !empty.contains("import"));
    }
}
