use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

use nsh_scene::display::Pixels;
use skia_safe::{
    AlphaType, BlendMode, Color, ColorType, Data, FilterMode, Image, ImageInfo, Matrix, MipmapMode, Paint, Rect,
    RuntimeEffect, SamplingOptions, Surface, TileMode,
    image::CachingHint,
    runtime_effect::{ChildPtr, ChildType, Uniform, uniform},
    surfaces::raster_n32_premul,
    svg,
};

use crate::{
    canvas,
    fonts::{FontRegistry, FontSet},
    painter::{SkiaImageContext, pixel_image},
};

const EFFECT_CACHE_LIMIT: usize = 64;
const MAX_DIMENSION: u32 = 16_384;

#[derive(Debug, Clone, PartialEq)]
pub enum UniformValue {
    Float(f32),
    Float2([f32; 2]),
    Float3([f32; 3]),
    Float4([f32; 4]),
    Int(i32),
    Int2([i32; 2]),
    Int3([i32; 3]),
    Int4([i32; 4]),
    FloatArray(Vec<f32>),
    IntArray(Vec<i32>),
    Color([f32; 4]),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UniformType {
    Float,
    Float2,
    Float3,
    Float4,
    Float2x2,
    Float3x3,
    Float4x4,
    Int,
    Int2,
    Int3,
    Int4,
}

impl UniformType {
    fn from_skia(ty: uniform::Type) -> Self {
        match ty {
            uniform::Type::Float => Self::Float,
            uniform::Type::Float2 => Self::Float2,
            uniform::Type::Float3 => Self::Float3,
            uniform::Type::Float4 => Self::Float4,
            uniform::Type::Float2x2 => Self::Float2x2,
            uniform::Type::Float3x3 => Self::Float3x3,
            uniform::Type::Float4x4 => Self::Float4x4,
            uniform::Type::Int => Self::Int,
            uniform::Type::Int2 => Self::Int2,
            uniform::Type::Int3 => Self::Int3,
            uniform::Type::Int4 => Self::Int4,
        }
    }

    pub fn lanes(self) -> usize {
        match self {
            Self::Float | Self::Int => 1,
            Self::Float2 | Self::Int2 => 2,
            Self::Float3 | Self::Int3 => 3,
            Self::Float4 | Self::Float2x2 | Self::Int4 => 4,
            Self::Float3x3 => 9,
            Self::Float4x4 => 16,
        }
    }

    pub fn is_int(self) -> bool {
        matches!(self, Self::Int | Self::Int2 | Self::Int3 | Self::Int4)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Float => "float",
            Self::Float2 => "vec2",
            Self::Float3 => "vec3",
            Self::Float4 => "vec4",
            Self::Float2x2 => "mat2",
            Self::Float3x3 => "mat3",
            Self::Float4x4 => "mat4",
            Self::Int => "int",
            Self::Int2 => "ivec2",
            Self::Int3 => "ivec3",
            Self::Int4 => "ivec4",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UniformDesc {
    pub ty: UniformType,
    pub count: usize,
    pub is_array: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Tile {
    #[default]
    Clamp,
    Repeat,
    Mirror,
    Decal,
}

impl Tile {
    fn to_skia(self) -> TileMode {
        match self {
            Self::Clamp => TileMode::Clamp,
            Self::Repeat => TileMode::Repeat,
            Self::Mirror => TileMode::Mirror,
            Self::Decal => TileMode::Decal,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Filter {
    #[default]
    Linear,
    Nearest,
}

impl Filter {
    fn to_skia(self) -> SamplingOptions {
        let mode = match self {
            Self::Linear => FilterMode::Linear,
            Self::Nearest => FilterMode::Nearest,
        };
        SamplingOptions::new(mode, MipmapMode::None)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum CoordSpace {
    #[default]
    Output,
    Normalized,
    Pixels,
}

#[derive(Clone)]
pub struct ChildImage {
    pub pixels: Arc<Pixels>,
    pub tile: Tile,
    pub filter: Filter,
    pub coords: CoordSpace,
}

#[derive(Clone)]
pub struct RuntimeShaderSpec {
    pub source: Arc<str>,
    pub logical_size: (f32, f32),
    pub pixel_size: (u32, u32),
    pub uniforms: BTreeMap<String, UniformValue>,
    pub children: BTreeMap<String, ChildImage>,
}

struct CachedEffect {
    source: Arc<str>,
    effect: RuntimeEffect,
    used: u64,
}

struct EffectCache {
    entries: HashMap<[u8; 32], CachedEffect>,
    clock: u64,
}

impl EffectCache {
    fn new() -> Self {
        Self { entries: HashMap::new(), clock: 0 }
    }

    fn get_or_compile(&mut self, source: &str) -> Result<RuntimeEffect, String> {
        let key: [u8; 32] = blake3::hash(source.as_bytes()).into();
        self.clock = self.clock.wrapping_add(1);
        let now = self.clock;
        if let Some(entry) = self.entries.get_mut(&key)
            && entry.source.as_ref() == source
        {
            entry.used = now;
            return Ok(entry.effect.clone());
        }
        let effect = RuntimeEffect::make_for_shader(source, None)
            .map_err(|error| format!("RuntimeShader: SkSL compile error: {}", error.trim()))?;
        if self.entries.len() >= EFFECT_CACHE_LIMIT
            && let Some(oldest_key) = self.entries.iter().min_by_key(|(_, entry)| entry.used).map(|(k, _)| *k)
        {
            self.entries.remove(&oldest_key);
        }
        self.entries.insert(key, CachedEffect { source: Arc::from(source), effect: effect.clone(), used: now });
        Ok(effect)
    }
}

// why: Skia's RuntimeEffect is not Send/Sync, so each thread maintains a small bounded LRU cache.
thread_local! {
    static EFFECT_CACHE: RefCell<EffectCache> = RefCell::new(EffectCache::new());
}

pub fn compile_effect(source: &str) -> Result<RuntimeEffect, String> {
    EFFECT_CACHE.with(|cache| cache.borrow_mut().get_or_compile(source))
}

pub fn inspect_uniforms(source: &str) -> Result<(BTreeMap<String, UniformDesc>, Vec<String>), String> {
    let effect = compile_effect(source)?;
    let mut uniforms = BTreeMap::new();
    for uniform in effect.uniforms() {
        let ty = UniformType::from_skia(uniform.ty());
        let count = usize::try_from(uniform.count()).unwrap_or(1).max(1);
        uniforms.insert(uniform.name().to_owned(), UniformDesc { ty, count, is_array: uniform.is_array() });
    }
    let mut children = Vec::new();
    for child in effect.children() {
        if child.ty() != ChildType::Shader {
            return Err(format!(
                "RuntimeShader: child {:?} has unsupported type {:?}; only `uniform shader` children are supported",
                child.name(),
                child.ty()
            ));
        }
        children.push(child.name().to_owned());
    }
    Ok((uniforms, children))
}

pub fn validate(spec: &RuntimeShaderSpec) -> Result<(), String> {
    check_sizes(spec)?;
    let effect = compile_effect(&spec.source)?;
    let _ = build_uniform_data(&effect, &spec.uniforms)?;
    validate_children(&effect, &spec.children)?;
    Ok(())
}

pub fn render_into_surface(
    spec: &RuntimeShaderSpec,
    surface: &mut Surface,
    resolve_child: &mut dyn FnMut(&Arc<Pixels>) -> Option<Image>,
) -> Result<(), String> {
    check_sizes(spec)?;
    let effect = compile_effect(&spec.source)?;
    let uniform_data = build_uniform_data(&effect, &spec.uniforms)?;
    validate_children(&effect, &spec.children)?;

    let mut child_ptrs = Vec::with_capacity(effect.children().len());
    for child in effect.children() {
        let name = child.name();
        let input = spec
            .children
            .get(name)
            .ok_or_else(|| format!("RuntimeShader: missing image input for `uniform shader {name}`"))?;
        let image = resolve_child(&input.pixels)
            .ok_or_else(|| format!("RuntimeShader: failed to prepare image for `uniform shader {name}`"))?;
        let local_matrix = child_matrix(input.coords, spec.logical_size, (image.width(), image.height()));
        let tile = input.tile.to_skia();
        let shader = image
            .to_shader((tile, tile), input.filter.to_skia(), local_matrix.as_ref())
            .ok_or_else(|| format!("RuntimeShader: failed to build texture sampler for `{name}`"))?;
        child_ptrs.push(ChildPtr::Shader(shader));
    }

    let shader = effect
        .make_shader(uniform_data, &child_ptrs, None)
        .ok_or_else(|| "RuntimeShader: Skia refused to build shader from uniforms and child inputs".to_owned())?;

    let (logical_w, logical_h) = spec.logical_size;
    let (pixel_w, pixel_h) = spec.pixel_size;
    let canvas = surface.canvas();
    canvas.save();
    canvas.reset_matrix();
    canvas.clear(Color::TRANSPARENT);
    canvas.scale((pixel_w as f32 / logical_w, pixel_h as f32 / logical_h));
    let mut paint = Paint::default();
    paint.set_blend_mode(BlendMode::Src);
    paint.set_shader(shader);
    canvas.draw_rect(Rect::new(0.0, 0.0, logical_w, logical_h), &paint);
    canvas.restore();
    Ok(())
}

pub fn render_rgba(spec: &RuntimeShaderSpec) -> Result<Vec<u8>, String> {
    check_sizes(spec)?;
    let (width, height) = spec.pixel_size;
    let mut surface = raster_n32_premul((width as i32, height as i32))
        .ok_or_else(|| format!("RuntimeShader: cannot allocate {width}x{height} raster surface"))?;
    render_into_surface(spec, &mut surface, &mut |pixels| pixel_image(pixels))?;
    read_surface_rgba(&mut surface, width, height)
}

pub fn render_on_gpu(spec: &RuntimeShaderSpec, ctx: &mut SkiaImageContext<'_>) -> Result<Image, String> {
    check_sizes(spec)?;
    let (width, height) = spec.pixel_size;
    let mut surface = ctx
        .surface(width as i32, height as i32)
        .ok_or_else(|| format!("RuntimeShader: cannot allocate {width}x{height} GPU surface"))?;
    render_into_surface(spec, &mut surface, &mut |pixels| ctx.upload_pixels(pixels))?;
    Ok(surface.image_snapshot())
}

pub fn parse_color(text: &str) -> Result<[f32; 4], String> {
    let trimmed = text.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower == "transparent" {
        return Ok([0.0, 0.0, 0.0, 0.0]);
    }
    if let Some(color) = named_color(&lower) {
        return Ok(color);
    }
    if let Some(hex) = trimmed.strip_prefix('#') {
        return parse_hex(hex, trimmed);
    }
    if let Some(inner) = strip_func(trimmed, "rgba") {
        return parse_rgb_function(inner, true, trimmed);
    }
    if let Some(inner) = strip_func(trimmed, "rgb") {
        return parse_rgb_function(inner, false, trimmed);
    }
    if let Some(inner) = strip_func(trimmed, "hsla") {
        return parse_hsl_function(inner, true, trimmed);
    }
    if let Some(inner) = strip_func(trimmed, "hsl") {
        return parse_hsl_function(inner, false, trimmed);
    }
    Err(format!("RuntimeShader: invalid color {trimmed:?}"))
}

fn color_parts<'a>(inner: &'a str, with_alpha: bool, raw: &str) -> Result<([&'a str; 3], Option<&'a str>), String> {
    let invalid = || format!("RuntimeShader: invalid color {raw:?}");
    let inner = inner.trim();
    if inner.contains(',') {
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        if parts.iter().any(|part| part.is_empty()) {
            return Err(invalid());
        }
        match (parts.len(), with_alpha) {
            (3, false) => Ok(([parts[0], parts[1], parts[2]], None)),
            (4, true) => Ok(([parts[0], parts[1], parts[2]], Some(parts[3]))),
            _ => Err(invalid()),
        }
    } else {
        let (colors, alpha) = match inner.split_once('/') {
            Some((colors, alpha)) => (colors.trim(), Some(alpha.trim())),
            None => (inner, None),
        };
        if alpha.is_some_and(str::is_empty) || (alpha.is_some() && !with_alpha) {
            return Err(invalid());
        }
        let parts: Vec<&str> = colors.split_whitespace().collect();
        if parts.len() != 3 {
            return Err(invalid());
        }
        Ok(([parts[0], parts[1], parts[2]], alpha))
    }
}

fn parse_rgb_function(inner: &str, with_alpha: bool, raw: &str) -> Result<[f32; 4], String> {
    let (parts, alpha) = color_parts(inner, with_alpha, raw)?;
    Ok([
        parse_channel_255(parts[0], raw)?,
        parse_channel_255(parts[1], raw)?,
        parse_channel_255(parts[2], raw)?,
        match alpha {
            Some(alpha) => parse_alpha(alpha, raw)?,
            None => 1.0,
        },
    ])
}

fn parse_hsl_function(inner: &str, with_alpha: bool, raw: &str) -> Result<[f32; 4], String> {
    let (parts, alpha) = color_parts(inner, with_alpha, raw)?;
    let hue = parse_hue(parts[0], raw)?;
    let saturation = parse_percentage(parts[1], raw)?;
    let lightness = parse_percentage(parts[2], raw)?;
    let alpha = match alpha {
        Some(alpha) => parse_alpha(alpha, raw)?,
        None => 1.0,
    };
    let [r, g, b] = hsl_to_rgb(hue, saturation, lightness);
    Ok([r, g, b, alpha])
}

fn parse_hue(part: &str, raw: &str) -> Result<f64, String> {
    let lower = part.to_ascii_lowercase();
    let (number, scale) = if let Some(number) = lower.strip_suffix("deg") {
        (number, 1.0)
    } else if let Some(number) = lower.strip_suffix("grad") {
        (number, 0.9)
    } else if let Some(number) = lower.strip_suffix("rad") {
        (number, 180.0 / std::f64::consts::PI)
    } else if let Some(number) = lower.strip_suffix("turn") {
        (number, 360.0)
    } else {
        (lower.as_str(), 1.0)
    };
    let value: f64 = number.parse().map_err(|_| format!("RuntimeShader: invalid color {raw:?}"))?;
    if !value.is_finite() {
        return Err(format!("RuntimeShader: invalid color {raw:?}"));
    }
    Ok((value * scale).rem_euclid(360.0))
}

fn parse_percentage(part: &str, raw: &str) -> Result<f64, String> {
    let number = part.strip_suffix('%').unwrap_or(part);
    let value: f64 = number.parse().map_err(|_| format!("RuntimeShader: invalid color {raw:?}"))?;
    if !value.is_finite() {
        return Err(format!("RuntimeShader: invalid color {raw:?}"));
    }
    Ok((value / 100.0).clamp(0.0, 1.0))
}

fn hsl_to_rgb(hue: f64, saturation: f64, lightness: f64) -> [f32; 3] {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = hue / 60.0;
    let x = chroma * (1.0 - ((sector % 2.0) - 1.0).abs());
    let (r, g, b) = match sector.floor() as i32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        5 => (chroma, 0.0, x),
        _ => (0.0, 0.0, 0.0),
    };
    let m = lightness - chroma / 2.0;
    [(r + m) as f32, (g + m) as f32, (b + m) as f32]
}

fn named_color(name: &str) -> Option<[f32; 4]> {
    let rgb = match name {
        "aliceblue" => 0xf0f8ff,
        "antiquewhite" => 0xfaebd7,
        "aqua" | "cyan" => 0x00ffff,
        "aquamarine" => 0x7fffd4,
        "azure" => 0xf0ffff,
        "beige" => 0xf5f5dc,
        "bisque" => 0xffe4c4,
        "black" => 0x000000,
        "blanchedalmond" => 0xffebcd,
        "blue" => 0x0000ff,
        "blueviolet" => 0x8a2be2,
        "brown" => 0xa52a2a,
        "burlywood" => 0xdeb887,
        "cadetblue" => 0x5f9ea0,
        "chartreuse" => 0x7fff00,
        "chocolate" => 0xd2691e,
        "coral" => 0xff7f50,
        "cornflowerblue" => 0x6495ed,
        "cornsilk" => 0xfff8dc,
        "crimson" => 0xdc143c,
        "darkblue" => 0x00008b,
        "darkcyan" => 0x008b8b,
        "darkgoldenrod" => 0xb8860b,
        "darkgray" | "darkgrey" => 0xa9a9a9,
        "darkgreen" => 0x006400,
        "darkkhaki" => 0xbdb76b,
        "darkmagenta" => 0x8b008b,
        "darkolivegreen" => 0x556b2f,
        "darkorange" => 0xff8c00,
        "darkorchid" => 0x9932cc,
        "darkred" => 0x8b0000,
        "darksalmon" => 0xe9967a,
        "darkseagreen" => 0x8fbc8f,
        "darkslateblue" => 0x483d8b,
        "darkslategray" | "darkslategrey" => 0x2f4f4f,
        "darkturquoise" => 0x00ced1,
        "darkviolet" => 0x9400d3,
        "deeppink" => 0xff1493,
        "deepskyblue" => 0x00bfff,
        "dimgray" | "dimgrey" => 0x696969,
        "dodgerblue" => 0x1e90ff,
        "firebrick" => 0xb22222,
        "floralwhite" => 0xfffaf0,
        "forestgreen" => 0x228b22,
        "fuchsia" | "magenta" => 0xff00ff,
        "gainsboro" => 0xdcdcdc,
        "ghostwhite" => 0xf8f8ff,
        "gold" => 0xffd700,
        "goldenrod" => 0xdaa520,
        "gray" | "grey" => 0x808080,
        "green" => 0x008000,
        "greenyellow" => 0xadff2f,
        "honeydew" => 0xf0fff0,
        "hotpink" => 0xff69b4,
        "indianred" => 0xcd5c5c,
        "indigo" => 0x4b0082,
        "ivory" => 0xfffff0,
        "khaki" => 0xf0e68c,
        "lavender" => 0xe6e6fa,
        "lavenderblush" => 0xfff0f5,
        "lawngreen" => 0x7cfc00,
        "lemonchiffon" => 0xfffacd,
        "lightblue" => 0xadd8e6,
        "lightcoral" => 0xf08080,
        "lightcyan" => 0xe0ffff,
        "lightgoldenrodyellow" => 0xfafad2,
        "lightgray" | "lightgrey" => 0xd3d3d3,
        "lightgreen" => 0x90ee90,
        "lightpink" => 0xffb6c1,
        "lightsalmon" => 0xffa07a,
        "lightseagreen" => 0x20b2aa,
        "lightskyblue" => 0x87cefa,
        "lightslategray" | "lightslategrey" => 0x778899,
        "lightsteelblue" => 0xb0c4de,
        "lightyellow" => 0xffffe0,
        "lime" => 0x00ff00,
        "limegreen" => 0x32cd32,
        "linen" => 0xfaf0e6,
        "maroon" => 0x800000,
        "mediumaquamarine" => 0x66cdaa,
        "mediumblue" => 0x0000cd,
        "mediumorchid" => 0xba55d3,
        "mediumpurple" => 0x9370db,
        "mediumseagreen" => 0x3cb371,
        "mediumslateblue" => 0x7b68ee,
        "mediumspringgreen" => 0x00fa9a,
        "mediumturquoise" => 0x48d1cc,
        "mediumvioletred" => 0xc71585,
        "midnightblue" => 0x191970,
        "mintcream" => 0xf5fffa,
        "mistyrose" => 0xffe4e1,
        "moccasin" => 0xffe4b5,
        "navajowhite" => 0xffdead,
        "navy" => 0x000080,
        "oldlace" => 0xfdf5e6,
        "olive" => 0x808000,
        "olivedrab" => 0x6b8e23,
        "orange" => 0xffa500,
        "orangered" => 0xff4500,
        "orchid" => 0xda70d6,
        "palegoldenrod" => 0xeee8aa,
        "palegreen" => 0x98fb98,
        "paleturquoise" => 0xafeeee,
        "palevioletred" => 0xdb7093,
        "papayawhip" => 0xffefd5,
        "peachpuff" => 0xffdab9,
        "peru" => 0xcd853f,
        "pink" => 0xffc0cb,
        "plum" => 0xdda0dd,
        "powderblue" => 0xb0e0e6,
        "purple" => 0x800080,
        "rebeccapurple" => 0x663399,
        "red" => 0xff0000,
        "rosybrown" => 0xbc8f8f,
        "royalblue" => 0x4169e1,
        "saddlebrown" => 0x8b4513,
        "salmon" => 0xfa8072,
        "sandybrown" => 0xf4a460,
        "seagreen" => 0x2e8b57,
        "seashell" => 0xfff5ee,
        "sienna" => 0xa0522d,
        "silver" => 0xc0c0c0,
        "skyblue" => 0x87ceeb,
        "slateblue" => 0x6a5acd,
        "slategray" | "slategrey" => 0x708090,
        "snow" => 0xfffafa,
        "springgreen" => 0x00ff7f,
        "steelblue" => 0x4682b4,
        "tan" => 0xd2b48c,
        "teal" => 0x008080,
        "thistle" => 0xd8bfd8,
        "tomato" => 0xff6347,
        "turquoise" => 0x40e0d0,
        "violet" => 0xee82ee,
        "wheat" => 0xf5deb3,
        "white" => 0xffffff,
        "whitesmoke" => 0xf5f5f5,
        "yellow" => 0xffff00,
        "yellowgreen" => 0x9acd32,
        _ => return None,
    };
    Some([((rgb >> 16) & 0xff) as f32 / 255.0, ((rgb >> 8) & 0xff) as f32 / 255.0, (rgb & 0xff) as f32 / 255.0, 1.0])
}

pub fn decode_image_pixels(
    bytes: &[u8],
    fonts: Option<&FontRegistry>,
    target_size: Option<(u32, u32)>,
) -> Result<Pixels, String> {
    if bytes.starts_with(&[0x1f, 0x8b]) || nsh_core::svg::sniff(bytes) {
        return rasterize_svg_pixels(bytes, fonts, target_size);
    }
    let image = Image::from_encoded(Data::new_copy(bytes))
        .ok_or_else(|| format!("RuntimeShader: {} bytes are not a decodable image", bytes.len()))?;
    let width = u32::try_from(image.width()).ok().filter(|&w| w > 0).ok_or("RuntimeShader: image has zero width")?;
    let height = u32::try_from(image.height()).ok().filter(|&h| h > 0).ok_or("RuntimeShader: image has zero height")?;
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(format!("RuntimeShader: image {width}x{height} exceeds {MAX_DIMENSION}x{MAX_DIMENSION}"));
    }
    let row_bytes = width as usize * 4;
    let info = ImageInfo::new((width as i32, height as i32), ColorType::RGBA8888, AlphaType::Premul, None);
    let mut out = vec![0u8; row_bytes * height as usize];
    if !image.read_pixels(&info, &mut out, row_bytes, (0, 0), CachingHint::Disallow) {
        return Err(format!("RuntimeShader: failed to decode {width}x{height} image pixels"));
    }
    Ok(Pixels { width, height, rgba: Arc::new(out).into(), premultiplied: true })
}

pub fn rasterize_svg_pixels(
    svg_bytes: &[u8],
    fonts: Option<&FontRegistry>,
    target_size: Option<(u32, u32)>,
) -> Result<Pixels, String> {
    let raw: Cow<'_, [u8]> = if svg_bytes.starts_with(&[0x1f, 0x8b]) {
        Cow::Owned(canvas::decompress_svgz(svg_bytes)?)
    } else {
        Cow::Borrowed(svg_bytes)
    };
    let font_mgr = match fonts {
        Some(registry) => registry.svg_font_mgr(&raw),
        None => FontSet::new(false).svg_font_mgr_for(&raw),
    };
    let mut dom = svg::Dom::from_bytes(&raw, font_mgr).map_err(|_| "RuntimeShader: invalid SVG document".to_owned())?;
    let (src_w, src_h) = svg_intrinsic_size(&dom)?;
    let (width, height) = match target_size {
        Some((w, h)) if w > 0 && h > 0 => (w, h),
        Some((w, h)) => {
            return Err(format!("RuntimeShader: SVG size must be positive, got {w}x{h}"));
        }
        None => (src_w.round().max(1.0) as u32, src_h.round().max(1.0) as u32),
    };
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(format!("RuntimeShader: SVG size {width}x{height} exceeds {MAX_DIMENSION}x{MAX_DIMENSION}"));
    }
    dom.set_container_size((src_w, src_h));
    let mut surface = raster_n32_premul((width as i32, height as i32))
        .ok_or_else(|| format!("RuntimeShader: cannot allocate {width}x{height} SVG surface"))?;
    {
        let canvas = surface.canvas();
        canvas.clear(Color::TRANSPARENT);
        canvas.scale((width as f32 / src_w, height as f32 / src_h));
        dom.render(canvas);
    }
    let rgba = read_surface_rgba(&mut surface, width, height)?;
    Ok(Pixels { width, height, rgba: Arc::new(rgba).into(), premultiplied: true })
}

fn svg_intrinsic_size(dom: &svg::Dom) -> Result<(f32, f32), String> {
    let root = dom.root();
    let intrinsic = root.intrinsic_size();
    if intrinsic.width.is_finite() && intrinsic.height.is_finite() && intrinsic.width > 0.0 && intrinsic.height > 0.0 {
        return Ok((intrinsic.width, intrinsic.height));
    }
    if let Some(vb) = root.view_box()
        && vb.width().is_finite()
        && vb.height().is_finite()
        && vb.width() > 0.0
        && vb.height() > 0.0
    {
        return Ok((vb.width(), vb.height()));
    }
    Err("RuntimeShader: SVG needs explicit width/height or viewBox".to_owned())
}

fn read_surface_rgba(surface: &mut Surface, width: u32, height: u32) -> Result<Vec<u8>, String> {
    let row_bytes = width as usize * 4;
    let info = ImageInfo::new((width as i32, height as i32), ColorType::RGBA8888, AlphaType::Premul, None);
    let mut out = vec![0u8; row_bytes * height as usize];
    if !surface.read_pixels(&info, &mut out, row_bytes, (0, 0)) {
        return Err(format!("RuntimeShader: cannot read {width}x{height} surface"));
    }
    Ok(out)
}

fn check_sizes(spec: &RuntimeShaderSpec) -> Result<(), String> {
    let (lw, lh) = spec.logical_size;
    let (pw, ph) = spec.pixel_size;
    if !lw.is_finite() || !lh.is_finite() || lw <= 0.0 || lh <= 0.0 {
        return Err(format!("RuntimeShader: logical size must be positive and finite, got {lw}x{lh}"));
    }
    if pw == 0 || ph == 0 || pw > MAX_DIMENSION || ph > MAX_DIMENSION {
        return Err(format!("RuntimeShader: pixel size must be 1..={MAX_DIMENSION}, got {pw}x{ph}"));
    }
    Ok(())
}

fn validate_children(effect: &RuntimeEffect, children: &BTreeMap<String, ChildImage>) -> Result<(), String> {
    for child in effect.children() {
        if child.ty() != ChildType::Shader {
            return Err(format!(
                "RuntimeShader: child {:?} has unsupported type {:?}; only `uniform shader` children are supported",
                child.name(),
                child.ty()
            ));
        }
        if !children.contains_key(child.name()) {
            return Err(format!("RuntimeShader: missing image input for `uniform shader {}`", child.name()));
        }
    }
    Ok(())
}

fn child_matrix(coords: CoordSpace, (logical_w, logical_h): (f32, f32), (img_w, img_h): (i32, i32)) -> Option<Matrix> {
    let (iw, ih) = (img_w.max(1) as f32, img_h.max(1) as f32);
    match coords {
        CoordSpace::Output => Some(Matrix::scale((logical_w / iw, logical_h / ih))),
        CoordSpace::Normalized => Some(Matrix::scale((1.0 / iw, 1.0 / ih))),
        CoordSpace::Pixels => None,
    }
}

fn build_uniform_data(effect: &RuntimeEffect, values: &BTreeMap<String, UniformValue>) -> Result<Data, String> {
    let mut buf = vec![0u8; effect.uniform_size()];
    for uniform in effect.uniforms() {
        let name = uniform.name();
        let ty = UniformType::from_skia(uniform.ty());
        let value = values.get(name).ok_or_else(|| {
            if uniform.is_array() {
                format!(
                    "RuntimeShader: missing required uniform {name:?} (expected {}[{}])",
                    ty.label(),
                    uniform.count()
                )
            } else {
                format!("RuntimeShader: missing required uniform {name:?} (expected {})", ty.label())
            }
        })?;
        write_uniform(&mut buf, uniform, ty, value)?;
    }
    Ok(Data::new_copy(&buf))
}

fn write_uniform(buf: &mut [u8], uniform: &Uniform, ty: UniformType, value: &UniformValue) -> Result<(), String> {
    let name = uniform.name();
    let offset = uniform.offset();
    let expected_bytes = uniform.size_in_bytes();
    let count = usize::try_from(uniform.count()).unwrap_or(1).max(1);
    let total_lanes = ty.lanes() * count;

    if offset + expected_bytes > buf.len() {
        return Err(format!("RuntimeShader: uniform {name:?} buffer layout out of bounds"));
    }

    if ty.is_int() {
        let ints = extract_ints(name, ty, count, uniform.is_array(), value)?;
        if ints.len() != total_lanes || ints.len() * 4 != expected_bytes {
            return Err(format!(
                "RuntimeShader: uniform {name:?} expects {} ({} int{}), got {}",
                ty.label(),
                total_lanes,
                if total_lanes == 1 { "" } else { "s" },
                ints.len()
            ));
        }
        for (i, &v) in ints.iter().enumerate() {
            let start = offset + i * 4;
            buf[start..start + 4].copy_from_slice(&v.to_ne_bytes());
        }
        return Ok(());
    }

    let floats = extract_floats(name, ty, count, uniform.is_array(), value)?;
    if floats.len() != total_lanes || floats.len() * 4 != expected_bytes {
        return Err(format!(
            "RuntimeShader: uniform {name:?} expects {} ({} float{}), got {}",
            ty.label(),
            total_lanes,
            if total_lanes == 1 { "" } else { "s" },
            floats.len()
        ));
    }
    for &v in floats.iter() {
        if !v.is_finite() {
            return Err(format!("RuntimeShader: uniform {name:?} contains a non-finite number"));
        }
    }
    for (i, &v) in floats.iter().enumerate() {
        let start = offset + i * 4;
        buf[start..start + 4].copy_from_slice(&v.to_ne_bytes());
    }
    Ok(())
}

fn extract_floats<'a>(
    name: &str,
    ty: UniformType,
    count: usize,
    is_array: bool,
    value: &'a UniformValue,
) -> Result<Cow<'a, [f32]>, String> {
    if is_array {
        return match value {
            UniformValue::FloatArray(v) => Ok(Cow::Borrowed(v.as_slice())),
            other => Err(format!(
                "RuntimeShader: uniform {name:?} expects {}[{count}] float array, got {}",
                ty.label(),
                value_kind(other)
            )),
        };
    }
    match (ty, value) {
        (UniformType::Float, UniformValue::Float(v)) => Ok(Cow::Owned(vec![*v])),
        (UniformType::Float2, UniformValue::Float2(v)) => Ok(Cow::Borrowed(v.as_slice())),
        (UniformType::Float3, UniformValue::Float3(v)) => Ok(Cow::Borrowed(v.as_slice())),
        (UniformType::Float3, UniformValue::Color(c)) => Ok(Cow::Owned(vec![c[0], c[1], c[2]])),
        (UniformType::Float4, UniformValue::Float4(v)) => Ok(Cow::Borrowed(v.as_slice())),
        (UniformType::Float4, UniformValue::Color(c)) => Ok(Cow::Borrowed(c.as_slice())),
        (
            UniformType::Float2
            | UniformType::Float3
            | UniformType::Float4
            | UniformType::Float2x2
            | UniformType::Float3x3
            | UniformType::Float4x4,
            UniformValue::FloatArray(v),
        ) => Ok(Cow::Borrowed(v.as_slice())),
        (_, other) => Err(format!("RuntimeShader: uniform {name:?} expects {}, got {}", ty.label(), value_kind(other))),
    }
}

fn extract_ints<'a>(
    name: &str,
    ty: UniformType,
    count: usize,
    is_array: bool,
    value: &'a UniformValue,
) -> Result<Cow<'a, [i32]>, String> {
    if is_array {
        return match value {
            UniformValue::IntArray(v) => Ok(Cow::Borrowed(v.as_slice())),
            other => Err(format!(
                "RuntimeShader: uniform {name:?} expects {}[{count}] int array, got {}",
                ty.label(),
                value_kind(other)
            )),
        };
    }
    match (ty, value) {
        (UniformType::Int, UniformValue::Int(v)) => Ok(Cow::Owned(vec![*v])),
        (UniformType::Int2, UniformValue::Int2(v)) => Ok(Cow::Borrowed(v.as_slice())),
        (UniformType::Int3, UniformValue::Int3(v)) => Ok(Cow::Borrowed(v.as_slice())),
        (UniformType::Int4, UniformValue::Int4(v)) => Ok(Cow::Borrowed(v.as_slice())),
        (UniformType::Int2 | UniformType::Int3 | UniformType::Int4, UniformValue::IntArray(v)) => {
            Ok(Cow::Borrowed(v.as_slice()))
        }
        (_, other) => Err(format!("RuntimeShader: uniform {name:?} expects {}, got {}", ty.label(), value_kind(other))),
    }
}

fn value_kind(value: &UniformValue) -> &'static str {
    match value {
        UniformValue::Float(_) => "float",
        UniformValue::Float2(_) => "vec2",
        UniformValue::Float3(_) => "vec3",
        UniformValue::Float4(_) => "vec4",
        UniformValue::Int(_) => "int",
        UniformValue::Int2(_) => "ivec2",
        UniformValue::Int3(_) => "ivec3",
        UniformValue::Int4(_) => "ivec4",
        UniformValue::FloatArray(_) => "float array",
        UniformValue::IntArray(_) => "int array",
        UniformValue::Color(_) => "color",
    }
}

fn parse_hex(hex: &str, raw: &str) -> Result<[f32; 4], String> {
    let bytes = hex.as_bytes();
    let digit = |b: u8| -> Result<u8, String> {
        match b {
            b'0'..=b'9' => Ok(b - b'0'),
            b'a'..=b'f' => Ok(b - b'a' + 10),
            b'A'..=b'F' => Ok(b - b'A' + 10),
            _ => Err(format!("RuntimeShader: invalid hex color {raw:?}")),
        }
    };
    let pair = |hi: u8, lo: u8| -> Result<f32, String> { Ok(f32::from(digit(hi)? * 16 + digit(lo)?) / 255.0) };
    let dup = |nib: u8| -> Result<f32, String> {
        let d = digit(nib)?;
        Ok(f32::from(d * 17) / 255.0)
    };
    match bytes.len() {
        3 => Ok([dup(bytes[0])?, dup(bytes[1])?, dup(bytes[2])?, 1.0]),
        4 => Ok([dup(bytes[0])?, dup(bytes[1])?, dup(bytes[2])?, dup(bytes[3])?]),
        6 => Ok([pair(bytes[0], bytes[1])?, pair(bytes[2], bytes[3])?, pair(bytes[4], bytes[5])?, 1.0]),
        8 => Ok([
            pair(bytes[0], bytes[1])?,
            pair(bytes[2], bytes[3])?,
            pair(bytes[4], bytes[5])?,
            pair(bytes[6], bytes[7])?,
        ]),
        _ => Err(format!("RuntimeShader: invalid hex color {raw:?}")),
    }
}

fn strip_func<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = text.get(..prefix.len())?;
    if !rest.eq_ignore_ascii_case(prefix) {
        return None;
    }
    text.get(prefix.len()..)?.strip_prefix('(')?.strip_suffix(')')
}

fn parse_channel_255(part: &str, raw: &str) -> Result<f32, String> {
    if let Some(percent) = part.strip_suffix('%') {
        let v: f32 = percent.parse().map_err(|_| format!("RuntimeShader: invalid color {raw:?}"))?;
        if !v.is_finite() {
            return Err(format!("RuntimeShader: invalid color {raw:?}"));
        }
        return Ok((v / 100.0).clamp(0.0, 1.0));
    }
    let v: f32 = part.parse().map_err(|_| format!("RuntimeShader: invalid color {raw:?}"))?;
    if !v.is_finite() {
        return Err(format!("RuntimeShader: invalid color {raw:?}"));
    }
    Ok((v / 255.0).clamp(0.0, 1.0))
}

fn parse_alpha(part: &str, raw: &str) -> Result<f32, String> {
    if let Some(percent) = part.strip_suffix('%') {
        let v: f32 = percent.parse().map_err(|_| format!("RuntimeShader: invalid color {raw:?}"))?;
        if !v.is_finite() {
            return Err(format!("RuntimeShader: invalid color {raw:?}"));
        }
        return Ok((v / 100.0).clamp(0.0, 1.0));
    }
    let v: f32 = part.parse().map_err(|_| format!("RuntimeShader: invalid color {raw:?}"))?;
    if !v.is_finite() {
        return Err(format!("RuntimeShader: invalid color {raw:?}"));
    }
    Ok(v.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::parse_color;

    fn near(actual: [f32; 4], expected: [f32; 4]) -> bool {
        actual.iter().zip(expected).all(|(a, b)| (a - b).abs() <= 1.0 / 255.0 + 1e-6)
    }

    #[test]
    fn parse_color_accepts_css_named_hsl_and_functional_colors() {
        assert!(near(parse_color("red").expect("red"), [1.0, 0.0, 0.0, 1.0]));
        assert!(near(parse_color("RebeccaPurple").expect("named"), [102.0 / 255.0, 51.0 / 255.0, 153.0 / 255.0, 1.0]));
        assert!(near(parse_color("#0f8").expect("short hex"), [0.0, 1.0, 136.0 / 255.0, 1.0]));
        assert!(near(parse_color("#0f8a").expect("hex alpha"), [0.0, 1.0, 136.0 / 255.0, 170.0 / 255.0]));
        assert!(near(parse_color("rgb(255, 0, 128)").expect("rgb"), [1.0, 0.0, 128.0 / 255.0, 1.0]));
        assert!(near(parse_color("rgba(255 0 128 / 50%)").expect("modern rgba"), [1.0, 0.0, 128.0 / 255.0, 0.5]));
        assert!(near(parse_color("rgb(100% 0% 50%)").expect("percent rgb"), [1.0, 0.0, 0.5, 1.0]));
        assert!(near(parse_color("hsl(120, 100%, 50%)").expect("hsl"), [0.0, 1.0, 0.0, 1.0]));
        assert!(near(parse_color("hsla(240 100% 50% / 0.25)").expect("modern hsla"), [0.0, 0.0, 1.0, 0.25]));
        assert!(near(parse_color("transparent").expect("transparent"), [0.0, 0.0, 0.0, 0.0]));
        assert!(parse_color("not-a-colour").is_err());
    }
}
