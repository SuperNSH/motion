use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use nsh_core::canvas as cv;
use nsh_core::shader::{Shader, ShaderRole};
use nsh_core::{
    AttributedText, BlendMode, Color, DecorationStyle, EllipsizeMode, FontSmoothing, ResolvedTextStyle, TextAlign,
    TextDecoration, TextLayout, TextShadow, TextTransform,
};

const HASH_VERSION: u32 = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const TRANSPARENT: Self = Self::new(0, 0, 0, 0);
    pub const BLACK: Self = Self::new(0, 0, 0, 255);
    pub const WHITE: Self = Self::new(255, 255, 255, 255);

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn from_color(color: Color) -> Self {
        let c = color.0;
        Self::new((c >> 24) as u8, (c >> 16) as u8, (c >> 8) as u8, c as u8)
    }

    pub fn is_transparent(self) -> bool {
        self.a == 0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }

    pub fn left(self) -> f32 {
        self.x
    }

    pub fn top(self) -> f32 {
        self.y
    }

    pub fn right(self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    pub fn translated(self, dx: f32, dy: f32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.width, self.height)
    }

    pub fn inset(self, inset: f32) -> Self {
        Self::new(
            self.x + inset,
            self.y + inset,
            (self.width - 2.0 * inset).max(0.0),
            (self.height - 2.0 * inset).max(0.0),
        )
    }

    pub fn inset_edges(self, edges: [f32; 4]) -> Self {
        let [top, right, bottom, left] = edges;
        Self::new(
            self.x + left,
            self.y + top,
            (self.width - left - right).max(0.0),
            (self.height - top - bottom).max(0.0),
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Radii {
    pub top_left: f32,
    pub top_right: f32,
    pub bottom_right: f32,
    pub bottom_left: f32,
}

impl Radii {
    pub const fn uniform(radius: f32) -> Self {
        Self { top_left: radius, top_right: radius, bottom_right: radius, bottom_left: radius }
    }

    pub fn is_zero(&self) -> bool {
        self.top_left == 0.0 && self.top_right == 0.0 && self.bottom_right == 0.0 && self.bottom_left == 0.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix(pub [f32; 16]);

impl Matrix {
    pub const IDENTITY: Matrix =
        Matrix([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);

    pub fn from_core(matrix: &nsh_core::Matrix) -> Self {
        let mut out = [0.0; 16];
        for (out, v) in out.iter_mut().zip(matrix.0) {
            *out = v as f32;
        }
        Self(out)
    }

    pub fn is_identity(&self) -> bool {
        self.0 == Self::IDENTITY.0
    }

    pub fn affine(&self) -> Option<Affine> {
        let m = &self.0;
        let zero = |v: f32| v.abs() < 1e-6;
        let flat = zero(m[2]) && zero(m[3]) && zero(m[6]) && zero(m[7]) && zero(m[8]) && zero(m[9]);
        let no_depth = (m[10] - 1.0).abs() < 1e-6 && zero(m[11]) && zero(m[14]) && (m[15] - 1.0).abs() < 1e-6;
        (flat && no_depth).then_some(Affine {
            scale_x: m[0],
            skew_x: m[4],
            trans_x: m[12],
            skew_y: m[1],
            scale_y: m[5],
            trans_y: m[13],
        })
    }
}

impl Default for Matrix {
    fn default() -> Self {
        Self::IDENTITY
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub scale_x: f32,
    pub skew_x: f32,
    pub trans_x: f32,
    pub skew_y: f32,
    pub scale_y: f32,
    pub trans_y: f32,
}

impl Affine {
    pub const IDENTITY: Self =
        Self { scale_x: 1.0, skew_x: 0.0, trans_x: 0.0, skew_y: 0.0, scale_y: 1.0, trans_y: 0.0 };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientStop {
    pub offset: f32,
    pub color: Rgba,
}

impl GradientStop {
    pub const fn new(offset: f32, color: Rgba) -> Self {
        Self { offset, color }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LinearGradient {
    pub start: Point,
    pub end: Point,
    pub stops: Vec<GradientStop>,
    pub repeat: Option<(f32, f32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RadialGradient {
    pub center: Point,
    pub radius_x: f32,
    pub radius_y: f32,
    pub stops: Vec<GradientStop>,
    pub repeat: Option<(f32, f32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConicGradient {
    pub center: Point,
    pub start_angle: f32,
    pub stops: Vec<GradientStop>,
    pub repeat: Option<(f32, f32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    Solid(Rgba),
    Linear(LinearGradient),
    Radial(RadialGradient),
    Conic(ConicGradient),
}

impl Paint {
    pub fn solid(color: Rgba) -> Self {
        Self::Solid(color)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BorderStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BorderStroke {
    pub widths: [f32; 4],
    pub colors: [Rgba; 4],
    pub style: BorderStyle,
}

impl BorderStroke {
    pub fn uniform(width: f32, color: Rgba) -> Self {
        Self { widths: [width; 4], colors: [color; 4], style: BorderStyle::Solid }
    }

    pub fn is_uniform(&self) -> bool {
        let [w, ..] = self.widths;
        let [c, ..] = self.colors;
        self.widths.iter().all(|x| *x == w) && self.colors.iter().all(|x| *x == c)
    }

    pub fn is_empty(&self) -> bool {
        (0..4).all(|i| self.widths[i] <= 0.0 || self.colors[i].is_transparent())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub rect: Rect,
    pub radii: Radii,
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Rgba,
    pub inset: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AxisOffset {
    Fraction(f32),
    Points(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AxisPosition {
    pub from_end: bool,
    pub offset: AxisOffset,
}

impl AxisPosition {
    pub const CENTER: Self = Self { from_end: false, offset: AxisOffset::Fraction(0.5) };

    pub fn resolve(&self, free: f32) -> f32 {
        let d = match self.offset {
            AxisOffset::Fraction(fraction) => fraction * free,
            AxisOffset::Points(points) => points,
        };
        if self.from_end { free - d } else { d }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImageFit {
    #[default]
    Cover,
    Contain,
    Stretch,
    Center,
    ScaleDown,
}

#[derive(Clone)]
pub struct TextItem {
    pub origin: Point,
    pub size: Size,
    pub scale: f32,
    pub layout: TextLayout,
    pub text: Arc<AttributedText>,
    pub color: Option<Rgba>,
    pub opacity: f32,
    pub center_y: bool,
}

impl std::fmt::Debug for TextItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextItem")
            .field("origin", &self.origin)
            .field("size", &self.size)
            .field("scale", &self.scale)
            .field("text", &self.text.text)
            .field("color", &self.color)
            .field("opacity", &self.opacity)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: PixelBytes,
    pub premultiplied: bool,
}

impl std::fmt::Debug for Pixels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pixels")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("rgba", &self.rgba)
            .finish()
    }
}

type MakePixels = Box<dyn FnOnce() -> Result<Vec<u8>, String> + Send>;

struct LazyBytes {
    make: Mutex<Option<MakePixels>>,
    made: OnceLock<Result<Arc<Vec<u8>>, String>>,
}

#[derive(Clone)]
pub struct PixelBytes(PixelSource);

#[derive(Clone)]
enum PixelSource {
    Ready(Arc<Vec<u8>>),
    Lazy(Arc<LazyBytes>),
}

impl PixelBytes {
    pub fn lazy(make: impl FnOnce() -> Result<Vec<u8>, String> + Send + 'static) -> Self {
        Self(PixelSource::Lazy(Arc::new(LazyBytes { make: Mutex::new(Some(Box::new(make))), made: OnceLock::new() })))
    }

    pub fn load(&self) -> Result<&Arc<Vec<u8>>, &str> {
        match &self.0 {
            PixelSource::Ready(bytes) => Ok(bytes),
            PixelSource::Lazy(lazy) => lazy
                .made
                .get_or_init(|| {
                    let make = lazy.make.lock().unwrap_or_else(PoisonError::into_inner).take();
                    make.map_or_else(|| Err("the pixels were not made".to_owned()), |make| make().map(Arc::new))
                })
                .as_ref()
                .map_err(String::as_str),
        }
    }
}

impl From<Arc<Vec<u8>>> for PixelBytes {
    fn from(bytes: Arc<Vec<u8>>) -> Self {
        Self(PixelSource::Ready(bytes))
    }
}

impl From<Vec<u8>> for PixelBytes {
    fn from(bytes: Vec<u8>) -> Self {
        Arc::new(bytes).into()
    }
}

impl PartialEq for PixelBytes {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (PixelSource::Ready(a), PixelSource::Ready(b)) => a == b,
            (PixelSource::Lazy(a), PixelSource::Lazy(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl Eq for PixelBytes {}

impl std::fmt::Debug for PixelBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            PixelSource::Ready(bytes) => write!(f, "{} bytes", bytes.len()),
            PixelSource::Lazy(_) => f.write_str("lazy bytes"),
        }
    }
}

#[derive(Clone)]
pub struct ImageItem {
    pub rect: Rect,
    pub radii: Radii,
    pub key: Arc<str>,
    pub data: Option<Arc<[u8]>>,
    pub fit: ImageFit,
    pub natural_size: Option<Size>,
    pub position_x: AxisPosition,
    pub position_y: AxisPosition,
    pub opacity: f32,
    pub tint: Option<Rgba>,
    pub blur: f32,
    pub pixels: Option<Arc<Pixels>>,
}

impl std::fmt::Debug for ImageItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageItem")
            .field("rect", &self.rect)
            .field("radii", &self.radii)
            .field("key", &self.key)
            .field("data_len", &self.data.as_ref().map(|d| d.len()))
            .field("fit", &self.fit)
            .field("natural_size", &self.natural_size)
            .field("position_x", &self.position_x)
            .field("position_y", &self.position_y)
            .field("opacity", &self.opacity)
            .field("tint", &self.tint)
            .field("blur", &self.blur)
            .field("pixels", &self.pixels)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LayerFilter {
    Blur { sigma: f32 },
    DropShadow { offset_x: f32, offset_y: f32, sigma: f32, color: Rgba },
    ColorMatrix([f32; 20]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerBlend {
    Css(BlendMode),
    DestinationIn,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ClipSegment {
    Move(Point),
    Line(Point),
    Cubic([Point; 3]),
    Close,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClipShape {
    pub segments: Vec<ClipSegment>,
    pub even_odd: bool,
    pub anti_alias: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CanvasValue {
    Number(f32),
    Color(Rgba),
}

#[derive(Clone, Debug)]
pub struct CanvasItem {
    pub size: Size,
    pub pixel_ratio: f32,
    pub drawing: Arc<cv::Drawing>,
    pub slots: Vec<CanvasValue>,
    pub rtl: bool,
}

#[derive(Clone, Debug)]
pub struct ShaderItem {
    pub shader: Shader,
    pub words: Arc<[u32]>,
    pub size: Size,
    pub scale: f32,
    pub time_s: f32,
    pub progress: f32,
    pub overflow: f32,
    pub render_scale: f32,
    pub role: ShaderRole,
    pub from: Option<Arc<DisplayList>>,
    pub clear: Rgba,
}

#[derive(Clone, Debug)]
pub enum DisplayItem {
    Save,
    Restore,
    Translate { x: f32, y: f32 },
    Concat(Matrix),
    ClipRect(Rect),
    ClipRRect { rect: Rect, radii: Radii },
    SaveLayerAlpha { alpha: f32 },
    SaveLayerFilter { filters: Vec<LayerFilter> },
    FillRect { rect: Rect, paint: Paint },
    FillRRect { rect: Rect, radii: Radii, paint: Paint },
    StrokeRRect { rect: Rect, radii: Radii, stroke: BorderStroke },
    BoxShadow(Shadow),
    Text(TextItem),
    Image(Box<ImageItem>),
    SaveLayerBlend { alpha: f32, blend: LayerBlend },
    BackdropFilter { filters: Vec<LayerFilter>, alpha: f32 },
    ClipPath { shape: ClipShape },
    FillPath { shape: ClipShape, paint: Paint },
    Canvas(Box<CanvasItem>),
    ShaderFill { item: Box<ShaderItem>, radii: Radii },
    ShaderBackdrop { item: Box<ShaderItem> },
    SaveLayerShader { item: Box<ShaderItem> },
    RestoreLayer,
}

#[derive(Clone, Debug)]
pub struct DisplayList {
    size: Size,
    pixel_ratio: f32,
    background: Rgba,
    items: Arc<Vec<DisplayItem>>,
    fonts: u32,
}

impl DisplayList {
    pub fn new(size: Size, pixel_ratio: f32, background: Rgba) -> Self {
        Self::with_capacity(size, pixel_ratio, background, 0)
    }

    pub fn with_capacity(size: Size, pixel_ratio: f32, background: Rgba, capacity: usize) -> Self {
        Self { size, pixel_ratio, background, items: Arc::new(Vec::with_capacity(capacity)), fonts: 0 }
    }

    #[cfg(test)]
    pub(crate) fn capacity(&self) -> usize {
        self.items.capacity()
    }

    pub fn shared_items(&self) -> Arc<Vec<DisplayItem>> {
        Arc::clone(&self.items)
    }

    pub fn fonts(&self) -> u32 {
        self.fonts
    }

    pub fn set_fonts(&mut self, version: u32) {
        self.fonts = version;
    }

    pub fn size(&self) -> Size {
        self.size
    }

    pub fn pixel_ratio(&self) -> f32 {
        self.pixel_ratio
    }

    pub fn background(&self) -> Rgba {
        self.background
    }

    pub fn set_background(&mut self, background: Rgba) {
        self.background = background;
    }

    pub fn items(&self) -> &[DisplayItem] {
        &self.items
    }

    pub fn items_mut(&mut self) -> &mut [DisplayItem] {
        Arc::make_mut(&mut self.items).as_mut_slice()
    }

    pub fn visit(&self, f: &mut impl FnMut(&DisplayItem)) {
        for item in self.items.iter() {
            f(item);
            if let Some(from) = shader_from(item) {
                from.visit(f);
            }
        }
    }

    pub fn visit_mut(&mut self, f: &mut impl FnMut(&mut DisplayItem)) {
        for item in Arc::make_mut(&mut self.items) {
            f(item);
            if let Some(from) = shader_from_mut(item) {
                Arc::make_mut(from).visit_mut(f);
            }
        }
    }

    pub fn push(&mut self, item: DisplayItem) {
        Arc::make_mut(&mut self.items).push(item);
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn hash(&self) -> [u8; 32] {
        let mut h = HashWriter::new();
        h.u32(HASH_VERSION);
        h.size(self.size);
        h.f32(self.pixel_ratio);
        h.rgba(self.background);
        h.u32(self.items.len() as u32);
        for item in self.items.iter() {
            hash_item(&mut h, item);
        }
        h.u32(self.fonts);
        h.finish()
    }
}

const HASH_STAGE: usize = 4096;

struct HashWriter {
    hasher: blake3::Hasher,
    stage: [u8; HASH_STAGE],
    staged: usize,
}

impl HashWriter {
    fn new() -> Self {
        Self { hasher: blake3::Hasher::new(), stage: [0; HASH_STAGE], staged: 0 }
    }

    fn update(&mut self, bytes: &[u8]) {
        if self.staged + bytes.len() > HASH_STAGE {
            self.hasher.update(&self.stage[..self.staged]);
            self.staged = 0;
            if bytes.len() > HASH_STAGE {
                self.hasher.update(bytes);
                return;
            }
        }
        self.stage[self.staged..self.staged + bytes.len()].copy_from_slice(bytes);
        self.staged += bytes.len();
    }

    fn finish(mut self) -> [u8; 32] {
        self.hasher.update(&self.stage[..self.staged]);
        *self.hasher.finalize().as_bytes()
    }

    fn u8(&mut self, v: u8) {
        self.update(&[v]);
    }

    fn u32(&mut self, v: u32) {
        self.update(&v.to_le_bytes());
    }

    fn u64(&mut self, v: u64) {
        self.update(&v.to_le_bytes());
    }

    fn f32(&mut self, v: f32) {
        self.update(&v.to_bits().to_le_bytes());
    }

    fn bool(&mut self, v: bool) {
        self.u8(u8::from(v));
    }

    fn bytes(&mut self, v: &[u8]) {
        self.u32(v.len() as u32);
        self.update(v);
    }

    fn str(&mut self, v: &str) {
        self.bytes(v.as_bytes());
    }

    fn point(&mut self, v: Point) {
        self.f32(v.x);
        self.f32(v.y);
    }

    fn size(&mut self, v: Size) {
        self.f32(v.width);
        self.f32(v.height);
    }

    fn rect(&mut self, v: Rect) {
        self.f32(v.x);
        self.f32(v.y);
        self.f32(v.width);
        self.f32(v.height);
    }

    fn radii(&mut self, v: Radii) {
        self.f32(v.top_left);
        self.f32(v.top_right);
        self.f32(v.bottom_right);
        self.f32(v.bottom_left);
    }

    fn rgba(&mut self, v: Rgba) {
        self.update(&[v.r, v.g, v.b, v.a]);
    }

    fn matrix(&mut self, v: Matrix) {
        for entry in v.0 {
            self.f32(entry);
        }
    }
}

fn hash_item(h: &mut HashWriter, item: &DisplayItem) {
    match item {
        DisplayItem::Save => h.u8(1),
        DisplayItem::Restore => h.u8(2),
        DisplayItem::Translate { x, y } => {
            h.u8(3);
            h.f32(*x);
            h.f32(*y);
        }
        DisplayItem::Concat(matrix) => {
            h.u8(4);
            h.matrix(*matrix);
        }
        DisplayItem::ClipRect(rect) => {
            h.u8(5);
            h.rect(*rect);
        }
        DisplayItem::ClipRRect { rect, radii } => {
            h.u8(6);
            h.rect(*rect);
            h.radii(*radii);
        }
        DisplayItem::SaveLayerAlpha { alpha } => {
            h.u8(7);
            h.f32(*alpha);
        }
        DisplayItem::SaveLayerFilter { filters } => {
            h.u8(8);
            hash_filters(h, filters);
        }
        DisplayItem::FillRect { rect, paint } => {
            h.u8(9);
            h.rect(*rect);
            hash_paint(h, paint);
        }
        DisplayItem::FillRRect { rect, radii, paint } => {
            h.u8(10);
            h.rect(*rect);
            h.radii(*radii);
            hash_paint(h, paint);
        }
        DisplayItem::StrokeRRect { rect, radii, stroke } => {
            h.u8(11);
            h.rect(*rect);
            h.radii(*radii);
            for width in stroke.widths {
                h.f32(width);
            }
            for color in stroke.colors {
                h.rgba(color);
            }
            h.u8(match stroke.style {
                BorderStyle::Solid => 0,
                BorderStyle::Dashed => 1,
                BorderStyle::Dotted => 2,
            });
        }
        DisplayItem::BoxShadow(shadow) => {
            h.u8(12);
            h.rect(shadow.rect);
            h.radii(shadow.radii);
            h.f32(shadow.offset_x);
            h.f32(shadow.offset_y);
            h.f32(shadow.blur);
            h.f32(shadow.spread);
            h.rgba(shadow.color);
            h.bool(shadow.inset);
        }
        DisplayItem::Text(text) => {
            h.u8(13);
            h.point(text.origin);
            h.size(text.size);
            h.f32(text.scale);
            match text.color {
                Some(color) => {
                    h.bool(true);
                    h.rgba(color);
                }
                None => h.bool(false),
            }
            h.f32(text.opacity);
            h.bool(text.center_y);
            hash_attributed(h, &text.text);
        }
        DisplayItem::Image(image) => {
            h.u8(14);
            h.rect(image.rect);
            h.radii(image.radii);
            h.str(&image.key);
            h.u8(match image.fit {
                ImageFit::Cover => 0,
                ImageFit::Contain => 1,
                ImageFit::Stretch => 2,
                ImageFit::Center => 3,
                ImageFit::ScaleDown => 4,
            });
            match image.natural_size {
                Some(size) => {
                    h.bool(true);
                    h.size(size);
                }
                None => h.bool(false),
            }
            hash_axis(h, image.position_x);
            hash_axis(h, image.position_y);
            h.f32(image.opacity);
            match image.tint {
                Some(tint) => {
                    h.bool(true);
                    h.rgba(tint);
                }
                None => h.bool(false),
            }
            h.f32(image.blur);
            match &image.pixels {
                Some(pixels) => {
                    h.bool(true);
                    h.u32(pixels.width);
                    h.u32(pixels.height);
                    h.bool(pixels.premultiplied);
                }
                None => h.bool(false),
            }
        }
        DisplayItem::SaveLayerBlend { alpha, blend } => {
            h.u8(15);
            h.f32(*alpha);
            hash_blend(h, *blend);
        }
        DisplayItem::BackdropFilter { filters, alpha } => {
            h.u8(16);
            hash_filters(h, filters);
            h.f32(*alpha);
        }
        DisplayItem::ClipPath { shape } => {
            h.u8(17);
            hash_clip_shape(h, shape);
        }
        DisplayItem::FillPath { shape, paint } => {
            h.u8(18);
            hash_clip_shape(h, shape);
            hash_paint(h, paint);
        }
        DisplayItem::ShaderFill { item, radii } => {
            h.u8(20);
            hash_shader(h, item);
            h.radii(*radii);
        }
        DisplayItem::SaveLayerShader { item } => {
            h.u8(21);
            hash_shader(h, item);
        }
        DisplayItem::RestoreLayer => h.u8(22),
        DisplayItem::ShaderBackdrop { item } => {
            h.u8(23);
            hash_shader(h, item);
        }
        DisplayItem::Canvas(canvas) => {
            h.u8(19);
            h.bool(canvas.rtl);
            h.size(canvas.size);
            h.f32(canvas.pixel_ratio);
            hash_drawing(h, &canvas.drawing);
            h.u32(canvas.slots.len() as u32);
            for value in &canvas.slots {
                match *value {
                    CanvasValue::Number(number) => {
                        h.u8(0);
                        h.f32(number);
                    }
                    CanvasValue::Color(color) => {
                        h.u8(1);
                        h.rgba(color);
                    }
                }
            }
        }
    }
}

fn shader_from(item: &DisplayItem) -> Option<&Arc<DisplayList>> {
    match item {
        DisplayItem::ShaderFill { item, .. }
        | DisplayItem::SaveLayerShader { item }
        | DisplayItem::ShaderBackdrop { item } => item.from.as_ref(),
        _ => None,
    }
}

fn shader_from_mut(item: &mut DisplayItem) -> Option<&mut Arc<DisplayList>> {
    match item {
        DisplayItem::ShaderFill { item, .. }
        | DisplayItem::SaveLayerShader { item }
        | DisplayItem::ShaderBackdrop { item } => item.from.as_mut(),
        _ => None,
    }
}

fn hash_shader(h: &mut HashWriter, item: &ShaderItem) {
    h.u64(item.shader.hash());
    h.u32(item.words.len() as u32);
    for word in item.words.iter() {
        h.u32(*word);
    }
    h.size(item.size);
    h.rgba(item.clear);
    h.f32(item.scale);
    let animated = item.shader.animated();
    h.bool(animated);
    if animated {
        h.f32(item.time_s);
    }
    h.f32(item.progress);
    h.f32(item.overflow);
    h.f32(item.render_scale);
    h.u8(match item.role {
        ShaderRole::Fill => 0,
        ShaderRole::Effect => 1,
        ShaderRole::Transition => 2,
        ShaderRole::Screen => 3,
        ShaderRole::ScreenTransition => 4,
        _ => 0xff,
    });
    match &item.from {
        Some(from) => {
            h.bool(true);
            h.bytes(&from.hash());
        }
        None => h.bool(false),
    }
}

fn hash_drawing(h: &mut HashWriter, drawing: &cv::Drawing) {
    h.u32(drawing.ops.len() as u32);
    for op in &drawing.ops {
        hash_canvas_op(h, op);
    }
}

fn hash_canvas_op(h: &mut HashWriter, op: &cv::CanvasOp) {
    use cv::CanvasOp as Op;
    match op {
        Op::Save => h.u8(1),
        Op::Restore => h.u8(2),
        Op::Translate(x, y) => {
            h.u8(3);
            hash_nums(h, &[*x, *y]);
        }
        Op::Scale(x, y) => {
            h.u8(4);
            hash_nums(h, &[*x, *y]);
        }
        Op::Rotate(angle) => {
            h.u8(5);
            hash_num(h, *angle);
        }
        Op::Transform(matrix) => {
            h.u8(6);
            hash_nums(h, matrix);
        }
        Op::SetTransform(matrix) => {
            h.u8(7);
            hash_nums(h, matrix);
        }
        Op::BeginPath => h.u8(8),
        Op::Path(path) => {
            h.u8(9);
            hash_path_op(h, path);
        }
        Op::Fill(path, rule) => {
            h.u8(10);
            hash_opt_path(h, path);
            h.u8(*rule as u8);
        }
        Op::Stroke(path) => {
            h.u8(11);
            hash_opt_path(h, path);
        }
        Op::Clip(path, rule) => {
            h.u8(12);
            hash_opt_path(h, path);
            h.u8(*rule as u8);
        }
        Op::FillRect(rect) => {
            h.u8(13);
            hash_nums(h, rect);
        }
        Op::StrokeRect(rect) => {
            h.u8(14);
            hash_nums(h, rect);
        }
        Op::ClearRect(rect) => {
            h.u8(15);
            hash_nums(h, rect);
        }
        Op::FillStyle(paint) => {
            h.u8(16);
            hash_canvas_paint(h, paint);
        }
        Op::StrokeStyle(paint) => {
            h.u8(17);
            hash_canvas_paint(h, paint);
        }
        Op::LineWidth(width) => {
            h.u8(18);
            hash_num(h, *width);
        }
        Op::LineCap(cap) => {
            h.u8(19);
            h.u8(*cap as u8);
        }
        Op::LineJoin(join) => {
            h.u8(20);
            h.u8(*join as u8);
        }
        Op::MiterLimit(limit) => {
            h.u8(21);
            h.f32(*limit);
        }
        Op::LineDash(segments) => {
            h.u8(22);
            h.u32(segments.len() as u32);
            for segment in segments.iter() {
                h.f32(segment.0);
            }
        }
        Op::LineDashOffset(offset) => {
            h.u8(23);
            hash_num(h, *offset);
        }
        Op::GlobalAlpha(alpha) => {
            h.u8(24);
            hash_num(h, *alpha);
        }
        Op::Composite(composite) => {
            h.u8(25);
            h.u8(*composite as u8);
        }
        Op::ShadowColor(color) => {
            h.u8(26);
            h.u32(color.0);
        }
        Op::ShadowBlur(blur) => {
            h.u8(27);
            h.f32(blur.0);
        }
        Op::ShadowOffset(offset) => {
            h.u8(28);
            h.f32(offset.x.0);
            h.f32(offset.y.0);
        }
        Op::Font(font) => {
            h.u8(29);
            hash_canvas_font(h, font);
        }
        Op::FontVariantNumeric(numeric) => {
            h.u8(30);
            h.u8(numeric.0);
        }
        Op::TextAlign(align) => {
            h.u8(31);
            h.u8(*align as u8);
        }
        Op::TextBaseline(baseline) => {
            h.u8(32);
            h.u8(*baseline as u8);
        }
        Op::FillText { text, x, y, max_width } => {
            h.u8(33);
            hash_text(h, text, *x, *y, *max_width);
        }
        Op::StrokeText { text, x, y, max_width } => {
            h.u8(34);
            hash_text(h, text, *x, *y, *max_width);
        }
        Op::DrawImage { image, source, dest } => {
            h.u8(35);
            h.str(&image.uri);
            match source {
                Some(source) => {
                    h.bool(true);
                    h.f32(source.origin.x.0);
                    h.f32(source.origin.y.0);
                    h.f32(source.size.width.0);
                    h.f32(source.size.height.0);
                }
                None => h.bool(false),
            }
            hash_nums(h, dest);
        }
    }
}

fn hash_num(h: &mut HashWriter, num: cv::Num) {
    match num {
        cv::Num::Const(value) => {
            h.u8(0);
            h.f32(value);
        }
        cv::Num::Slot(slot) => {
            h.u8(1);
            h.u32(u32::from(slot));
        }
    }
}

fn hash_nums(h: &mut HashWriter, nums: &[cv::Num]) {
    for num in nums {
        hash_num(h, *num);
    }
}

fn hash_text(h: &mut HashWriter, text: &str, x: cv::Num, y: cv::Num, max_width: Option<nsh_core::geometry::Points>) {
    h.str(text);
    hash_num(h, x);
    hash_num(h, y);
    match max_width {
        Some(width) => {
            h.bool(true);
            h.f32(width.0);
        }
        None => h.bool(false),
    }
}

fn hash_canvas_font(h: &mut HashWriter, font: &cv::CanvasFont) {
    h.f32(font.size.0);
    h.u32(u32::from(font.weight));
    h.bool(font.italic);
    match &font.family {
        Some(family) => {
            h.bool(true);
            h.str(family);
        }
        None => h.bool(false),
    }
    h.u8(font.variant.0);
}

fn hash_opt_path(h: &mut HashWriter, path: &Option<cv::Path>) {
    match path {
        Some(path) => {
            h.bool(true);
            h.u32(path.len() as u32);
            for op in path.iter() {
                hash_path_op(h, op);
            }
        }
        None => h.bool(false),
    }
}

fn hash_path_op(h: &mut HashWriter, op: &cv::PathOp) {
    match op {
        cv::PathOp::MoveTo(x, y) => {
            h.u8(1);
            hash_nums(h, &[*x, *y]);
        }
        cv::PathOp::LineTo(x, y) => {
            h.u8(2);
            hash_nums(h, &[*x, *y]);
        }
        cv::PathOp::QuadTo(values) => {
            h.u8(3);
            hash_nums(h, values);
        }
        cv::PathOp::CubicTo(values) => {
            h.u8(4);
            hash_nums(h, values);
        }
        cv::PathOp::Arc { x, y, radius, start, end, ccw } => {
            h.u8(5);
            hash_nums(h, &[*x, *y, *radius, *start, *end]);
            h.bool(*ccw);
        }
        cv::PathOp::ArcTo(values) => {
            h.u8(6);
            hash_nums(h, values);
        }
        cv::PathOp::Ellipse { geometry, start, end, ccw } => {
            h.u8(7);
            hash_nums(h, geometry);
            hash_nums(h, &[*start, *end]);
            h.bool(*ccw);
        }
        cv::PathOp::Rect(values) => {
            h.u8(8);
            hash_nums(h, values);
        }
        cv::PathOp::RoundRect(corners, radii) => {
            h.u8(9);
            hash_nums(h, corners);
            hash_nums(h, radii);
        }
        cv::PathOp::Close => h.u8(10),
    }
}

fn hash_canvas_paint(h: &mut HashWriter, paint: &cv::Paint) {
    match paint {
        cv::Paint::Color(color) => {
            h.u8(0);
            h.u32(color.0);
        }
        cv::Paint::Slot(slot) => {
            h.u8(1);
            h.u32(u32::from(*slot));
        }
        cv::Paint::Gradient(gradient) => {
            h.u8(2);
            hash_canvas_gradient(h, gradient);
        }
    }
}

fn hash_canvas_gradient(h: &mut HashWriter, gradient: &cv::CanvasGradient) {
    match gradient.shape {
        cv::GradientShape::Linear { start, end } => {
            h.u8(0);
            h.f32(start.x.0);
            h.f32(start.y.0);
            h.f32(end.x.0);
            h.f32(end.y.0);
        }
        cv::GradientShape::Radial { start, start_radius, end, end_radius } => {
            h.u8(1);
            h.f32(start.x.0);
            h.f32(start.y.0);
            h.f32(start_radius.0);
            h.f32(end.x.0);
            h.f32(end.y.0);
            h.f32(end_radius.0);
        }
        cv::GradientShape::Conic { start_angle, center } => {
            h.u8(2);
            h.f32(start_angle.0);
            h.f32(center.x.0);
            h.f32(center.y.0);
        }
    }
    h.u32(gradient.stops.len() as u32);
    for (offset, color) in &gradient.stops {
        h.f32(offset.0);
        h.u32(color.0);
    }
}

fn hash_axis(h: &mut HashWriter, axis: AxisPosition) {
    h.bool(axis.from_end);
    match axis.offset {
        AxisOffset::Fraction(fraction) => {
            h.u8(0);
            h.f32(fraction);
        }
        AxisOffset::Points(points) => {
            h.u8(1);
            h.f32(points);
        }
    }
}

fn hash_paint(h: &mut HashWriter, paint: &Paint) {
    match paint {
        Paint::Solid(color) => {
            h.u8(1);
            h.rgba(*color);
        }
        Paint::Linear(gradient) => {
            h.u8(2);
            h.point(gradient.start);
            h.point(gradient.end);
            hash_stops(h, &gradient.stops);
            hash_repeat(h, gradient.repeat);
        }
        Paint::Radial(gradient) => {
            h.u8(3);
            h.point(gradient.center);
            h.f32(gradient.radius_x);
            h.f32(gradient.radius_y);
            hash_stops(h, &gradient.stops);
            hash_repeat(h, gradient.repeat);
        }
        Paint::Conic(gradient) => {
            h.u8(4);
            h.point(gradient.center);
            h.f32(gradient.start_angle);
            hash_stops(h, &gradient.stops);
            hash_repeat(h, gradient.repeat);
        }
    }
}

fn hash_repeat(h: &mut HashWriter, repeat: Option<(f32, f32)>) {
    match repeat {
        Some((first, last)) => {
            h.bool(true);
            h.f32(first);
            h.f32(last);
        }
        None => h.bool(false),
    }
}

fn hash_filters(h: &mut HashWriter, filters: &[LayerFilter]) {
    h.u32(filters.len() as u32);
    for filter in filters {
        match *filter {
            LayerFilter::Blur { sigma } => {
                h.u8(1);
                h.f32(sigma);
            }
            LayerFilter::DropShadow { offset_x, offset_y, sigma, color } => {
                h.u8(2);
                h.f32(offset_x);
                h.f32(offset_y);
                h.f32(sigma);
                h.rgba(color);
            }
            LayerFilter::ColorMatrix(matrix) => {
                h.u8(3);
                for entry in matrix {
                    h.f32(entry);
                }
            }
        }
    }
}

fn hash_blend(h: &mut HashWriter, blend: LayerBlend) {
    match blend {
        LayerBlend::Css(mode) => {
            h.u8(1);
            h.str(mode.name());
        }
        LayerBlend::DestinationIn => h.u8(2),
    }
}

fn hash_clip_shape(h: &mut HashWriter, shape: &ClipShape) {
    h.u32(shape.segments.len() as u32);
    for segment in &shape.segments {
        match *segment {
            ClipSegment::Move(p) => {
                h.u8(1);
                h.point(p);
            }
            ClipSegment::Line(p) => {
                h.u8(2);
                h.point(p);
            }
            ClipSegment::Cubic(points) => {
                h.u8(3);
                for p in points {
                    h.point(p);
                }
            }
            ClipSegment::Close => h.u8(4),
        }
    }
    h.bool(shape.even_odd);
    h.bool(shape.anti_alias);
}

fn hash_stops(h: &mut HashWriter, stops: &[GradientStop]) {
    h.u32(stops.len() as u32);
    for stop in stops {
        h.f32(stop.offset);
        h.rgba(stop.color);
    }
}

fn hash_attributed(h: &mut HashWriter, text: &AttributedText) {
    h.str(&text.text);
    h.u32(text.spans.len() as u32);
    for span in &text.spans {
        h.u32(span.start);
        h.u32(span.end);
        hash_style(h, &span.style);
    }
    h.u8(match text.align {
        TextAlign::Auto => 0,
        TextAlign::Left => 1,
        TextAlign::Center => 2,
        TextAlign::Right => 3,
        TextAlign::Justify => 4,
    });
    h.u32(text.max_lines);
    h.u8(match text.ellipsize {
        EllipsizeMode::Tail => 0,
        EllipsizeMode::Head => 1,
        EllipsizeMode::Middle => 2,
        EllipsizeMode::Clip => 3,
    });
    h.bool(text.no_wrap);
    h.bool(text.rtl);
    h.u8(match text.writing_direction {
        Some(true) => 1,
        Some(false) => 2,
        None => 0,
    });
    match &text.locale {
        Some(locale) => {
            h.bool(true);
            h.str(locale.as_str());
        }
        None => h.bool(false),
    }
    match &text.shadow {
        Some(shadow) => {
            h.bool(true);
            hash_shadow(h, shadow);
        }
        None => h.bool(false),
    }
    match &text.paragraph_strut {
        Some(strut) => {
            h.bool(true);
            hash_style(h, strut);
        }
        None => h.bool(false),
    }
    h.u32(text.attachments.len() as u32);
    for attachment in &text.attachments {
        h.u32(attachment.index);
        h.f32(attachment.width.0);
        h.f32(attachment.height.0);
    }
}

fn hash_shadow(h: &mut HashWriter, shadow: &TextShadow) {
    h.u32(shadow.color.0);
    h.f32(shadow.offset_x.0);
    h.f32(shadow.offset_y.0);
    h.f32(shadow.radius.0);
}

fn hash_style(h: &mut HashWriter, style: &ResolvedTextStyle) {
    h.u32(style.color.0);
    h.f32(style.font_size.0);
    h.u32(u32::from(style.font_weight));
    h.f32(style.line_height.0);
    match style.font_family {
        Some(family) => {
            h.bool(true);
            h.str(&family.name());
        }
        None => h.bool(false),
    }
    h.bool(style.italic);
    h.f32(style.letter_spacing.0);
    h.f32(style.line_height_multiple);
    hash_decoration(h, style.decoration);
    match style.decoration_color {
        Some(color) => {
            h.bool(true);
            h.u32(color.0);
        }
        None => h.bool(false),
    }
    h.u8(match style.decoration_style {
        DecorationStyle::Solid => 0,
        DecorationStyle::Double => 1,
        DecorationStyle::Dotted => 2,
        DecorationStyle::Dashed => 3,
        DecorationStyle::Wavy => 4,
    });
    match style.decoration_thickness {
        Some(thickness) => {
            h.bool(true);
            h.f32(thickness.0);
        }
        None => h.bool(false),
    }
    match style.underline_offset {
        Some(offset) => {
            h.bool(true);
            h.f32(offset.0);
        }
        None => h.bool(false),
    }
    h.u8(match style.transform {
        TextTransform::None => 0,
        TextTransform::Uppercase => 1,
        TextTransform::Lowercase => 2,
        TextTransform::Capitalize => 3,
    });
    h.u8(style.font_variant.0);
    h.str(style.font_feature_settings.css());
    h.u8(match style.font_smoothing {
        None => 0,
        Some(FontSmoothing::Auto) => 1,
        Some(FontSmoothing::Antialiased) => 2,
        Some(_) => 3,
    });
    match style.background {
        Some(background) => {
            h.bool(true);
            h.u32(background.color.0);
            h.f32(background.radius.0);
            h.f32(background.top.0);
            h.f32(background.bottom.0);
        }
        None => h.bool(false),
    }
    h.bool(style.hidden);
}

fn hash_decoration(h: &mut HashWriter, decoration: TextDecoration) {
    h.bool(decoration.underline);
    h.bool(decoration.line_through);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_list(color: Rgba) -> DisplayList {
        let mut list = DisplayList::new(Size::new(1920.0, 1080.0), 1.0, Rgba::BLACK);
        list.push(DisplayItem::Save);
        list.push(DisplayItem::Translate { x: 10.0, y: 20.0 });
        list.push(DisplayItem::FillRRect {
            rect: Rect::new(0.0, 0.0, 100.0, 50.0),
            radii: Radii::uniform(8.0),
            paint: Paint::solid(color),
        });
        list.push(DisplayItem::SaveLayerAlpha { alpha: 0.5 });
        list.push(DisplayItem::Restore);
        list.push(DisplayItem::Restore);
        list
    }

    fn text_list(text: &str) -> DisplayList {
        let mut list = DisplayList::new(Size::new(10.0, 10.0), 1.0, Rgba::BLACK);
        list.push(DisplayItem::Text(TextItem {
            origin: Point::new(1.0, 2.0),
            size: Size::new(3.0, 4.0),
            scale: 1.0,
            layout: TextLayout(Arc::new(text.to_owned())),
            text: Arc::new(AttributedText { text: text.to_owned(), ..Default::default() }),
            color: None,
            opacity: 1.0,
            center_y: false,
        }));
        list
    }

    #[test]
    fn equal_lists_hash_equal() {
        assert_eq!(sample_list(Rgba::WHITE).hash(), sample_list(Rgba::WHITE).hash());
    }

    #[test]
    fn a_changed_color_changes_the_hash() {
        assert_ne!(sample_list(Rgba::WHITE).hash(), sample_list(Rgba::new(1, 2, 3, 255)).hash());
    }

    #[test]
    fn text_hashes_its_content_not_its_layout_payload() {
        assert_eq!(text_list("same").hash(), text_list("same").hash());
        assert_ne!(text_list("same").hash(), text_list("other").hash());
    }

    #[test]
    fn a_font_registration_changes_the_hash_of_a_list_with_text() {
        let mut list = text_list("same");
        let before = list.hash();
        list.set_fonts(1);
        assert_ne!(before, list.hash());
    }

    #[test]
    fn a_font_registration_changes_the_hash_of_an_svg_image() {
        let image = ImageItem {
            rect: Rect::default(),
            radii: Radii::default(),
            key: Arc::from("text.svg"),
            data: Some(Arc::from(&b"<svg xmlns=\"http://www.w3.org/2000/svg\"><text>Hi</text></svg>"[..])),
            fit: ImageFit::default(),
            natural_size: None,
            position_x: AxisPosition::CENTER,
            position_y: AxisPosition::CENTER,
            opacity: 1.0,
            tint: None,
            blur: 0.0,
            pixels: None,
        };
        let mut list = DisplayList::new(Size::new(10.0, 10.0), 1.0, Rgba::BLACK);
        list.push(DisplayItem::Image(Box::new(image)));
        let before = list.hash();
        list.set_fonts(1);
        assert_ne!(before, list.hash());
    }

    #[test]
    fn a_font_registration_changes_the_hash_of_any_list() {
        let mut list = DisplayList::new(Size::new(10.0, 10.0), 1.0, Rgba::BLACK);
        let before = list.hash();
        list.set_fonts(1);
        assert_ne!(before, list.hash(), "an SVG image's text can draw with a registered font too");
        assert_eq!(list.fonts(), 1);
    }

    #[test]
    fn text_hashes_its_locale() {
        let list = |locale: Option<nsh_core::platform::Locale>| {
            let mut list = DisplayList::new(Size::new(10.0, 10.0), 1.0, Rgba::BLACK);
            list.push(DisplayItem::Text(TextItem {
                origin: Point::new(0.0, 0.0),
                size: Size::new(10.0, 10.0),
                scale: 1.0,
                layout: TextLayout(Arc::new(locale)),
                text: Arc::new(AttributedText { text: "漢".to_owned(), locale, ..Default::default() }),
                color: None,
                opacity: 1.0,
                center_y: false,
            }));
            list.hash()
        };
        let en = nsh_core::platform::Locale::parse("en-US");
        let ja = nsh_core::platform::Locale::parse("ja-JP");
        assert!(en.is_some() && ja.is_some());
        assert_ne!(list(en), list(ja));
        assert_ne!(list(en), list(None));
    }

    #[test]
    fn matrix_affine_maps_row_vector_points() {
        let mut m = Matrix::IDENTITY.0;
        m[0] = 2.0;
        m[4] = 0.5;
        m[12] = 3.0;
        m[1] = 0.25;
        m[5] = 4.0;
        m[13] = -1.0;
        let affine = Matrix(m).affine().expect("2d");
        assert_eq!(
            affine,
            Affine { scale_x: 2.0, skew_x: 0.5, trans_x: 3.0, skew_y: 0.25, scale_y: 4.0, trans_y: -1.0 }
        );
    }

    #[test]
    fn perspective_is_not_affine() {
        let mut m = Matrix::IDENTITY.0;
        m[11] = -0.001;
        assert!(Matrix(m).affine().is_none());
    }

    fn one_item(item: DisplayItem) -> DisplayList {
        let mut list = DisplayList::new(Size::new(10.0, 10.0), 1.0, Rgba::BLACK);
        list.push(item);
        list
    }

    #[test]
    fn layer_items_hash_their_values() {
        let filter = |f: LayerFilter| one_item(DisplayItem::SaveLayerFilter { filters: vec![f] }).hash();
        assert_ne!(filter(LayerFilter::Blur { sigma: 1.0 }), filter(LayerFilter::Blur { sigma: 2.0 }));
        assert_ne!(filter(LayerFilter::Blur { sigma: 1.0 }), filter(LayerFilter::ColorMatrix([0.0; 20])));
        let shadow = |color| filter(LayerFilter::DropShadow { offset_x: 1.0, offset_y: 0.0, sigma: 1.0, color });
        assert_ne!(shadow(Rgba::BLACK), shadow(Rgba::WHITE));
        let mut matrix = [0.0; 20];
        matrix[18] = 1.0;
        let mut other = matrix;
        other[4] = 0.5;
        assert_ne!(filter(LayerFilter::ColorMatrix(matrix)), filter(LayerFilter::ColorMatrix(other)));

        let blend = |blend| one_item(DisplayItem::SaveLayerBlend { alpha: 1.0, blend }).hash();
        assert_ne!(blend(LayerBlend::Css(BlendMode::Multiply)), blend(LayerBlend::Css(BlendMode::Screen)));
        assert_ne!(blend(LayerBlend::DestinationIn), blend(LayerBlend::Css(BlendMode::Normal)));
        let faded = DisplayItem::SaveLayerBlend { alpha: 0.5, blend: LayerBlend::Css(BlendMode::Normal) };
        assert_ne!(blend(LayerBlend::Css(BlendMode::Normal)), one_item(faded).hash());
    }

    #[test]
    fn backdrop_clip_and_path_items_hash_their_values() {
        let backdrop = |sigma, alpha| {
            one_item(DisplayItem::BackdropFilter { filters: vec![LayerFilter::Blur { sigma }], alpha }).hash()
        };
        assert_ne!(backdrop(1.0, 1.0), backdrop(2.0, 1.0));
        assert_ne!(backdrop(1.0, 1.0), backdrop(1.0, 0.5));

        let shape = |x: f32, even_odd: bool| ClipShape {
            segments: vec![
                ClipSegment::Move(Point::new(x, 0.0)),
                ClipSegment::Line(Point::new(5.0, 5.0)),
                ClipSegment::Close,
            ],
            even_odd,
            anti_alias: true,
        };
        let clip = |shape| one_item(DisplayItem::ClipPath { shape }).hash();
        assert_ne!(clip(shape(0.0, false)), clip(shape(1.0, false)));
        assert_ne!(clip(shape(0.0, false)), clip(shape(0.0, true)));
        let fill =
            |color| one_item(DisplayItem::FillPath { shape: shape(0.0, false), paint: Paint::solid(color) }).hash();
        assert_ne!(fill(Rgba::BLACK), fill(Rgba::WHITE));
    }

    #[test]
    fn repeating_gradients_hash_their_span() {
        let linear = |repeat| {
            one_item(DisplayItem::FillRect {
                rect: Rect::new(0.0, 0.0, 10.0, 10.0),
                paint: Paint::Linear(LinearGradient {
                    start: Point::new(0.0, 0.0),
                    end: Point::new(10.0, 0.0),
                    stops: vec![GradientStop::new(0.0, Rgba::BLACK), GradientStop::new(1.0, Rgba::WHITE)],
                    repeat,
                }),
            })
            .hash()
        };
        assert_ne!(linear(None), linear(Some((0.0, 0.5))));
        assert_ne!(linear(Some((0.0, 0.5))), linear(Some((0.0, 0.25))));
    }

    #[test]
    fn display_list_is_send() {
        fn assert_send<T: Send>() {}
        assert_send::<DisplayList>();
    }

    fn canvas_hash(ops: Vec<cv::CanvasOp>, slots: Vec<CanvasValue>) -> [u8; 32] {
        let mut list = DisplayList::new(Size::new(10.0, 10.0), 1.0, Rgba::BLACK);
        list.push(DisplayItem::Canvas(Box::new(CanvasItem {
            size: Size::new(10.0, 10.0),
            pixel_ratio: 1.0,
            drawing: Arc::new(cv::Drawing { ops, ..Default::default() }),
            slots,
            rtl: false,
        })));
        list.hash()
    }

    #[test]
    fn every_canvas_and_path_operation_hashes_each_argument() {
        use cv::{
            CanvasFont, CanvasGradient, CanvasImage, CanvasOp as Op, CanvasTextAlign, CanvasTextBaseline, Composite,
            FillRule, LineCap, LineJoin, Num, Paint as CPaint, PathOp as P,
        };
        use nsh_core::{
            FontVariant,
            geometry::{Bounds, Percentage, Points, ScaledPixels, Size as GSize, point},
        };
        let c = Num::Const;
        let s = Num::Slot;
        let p = Points;
        let red = Color::rgba(255, 0, 0, 255);
        let blue = Color::rgba(0, 0, 255, 255);
        let grad = |end: f32, stop: Color| {
            let mut g = CanvasGradient::linear(point(Points(0.0), Points(0.0)), point(Points(end), Points(0.0)));
            g.stops = vec![(Percentage(0.0), stop)];
            CPaint::Gradient(Arc::new(g))
        };
        let path = |ops: Vec<P>| -> Option<cv::Path> { Some(Arc::from(ops)) };
        let rect = |x: f32| [c(x), c(0.0), c(1.0), c(1.0)];
        let source = |x: f32| {
            Some(Bounds::new(
                point(ScaledPixels(x), ScaledPixels(0.0)),
                GSize::new(ScaledPixels(1.0), ScaledPixels(1.0)),
            ))
        };
        let font = |size: f32| CanvasFont { size: p(size), ..Default::default() };
        let text = |text: &str, x: f32, max: Option<f32>| Op::FillText {
            text: Arc::from(text),
            x: c(x),
            y: c(0.0),
            max_width: max.map(p),
        };
        let mut pairs: Vec<(Op, Op)> = vec![
            (Op::Save, Op::Restore),
            (Op::Translate(c(1.0), c(2.0)), Op::Translate(c(1.0), c(3.0))),
            (Op::Scale(c(1.0), c(2.0)), Op::Scale(c(1.0), c(3.0))),
            (Op::Rotate(c(1.0)), Op::Rotate(c(2.0))),
            (
                Op::Transform([c(1.0), c(0.0), c(0.0), c(1.0), c(0.0), c(0.0)]),
                Op::Transform([c(1.0), c(0.0), c(0.0), c(1.0), c(0.0), c(1.0)]),
            ),
            (
                Op::SetTransform([c(1.0), c(0.0), c(0.0), c(1.0), c(0.0), c(0.0)]),
                Op::SetTransform([c(1.0), c(0.0), c(0.0), c(1.0), c(0.0), c(1.0)]),
            ),
            (Op::BeginPath, Op::Restore),
            (Op::Fill(None, FillRule::NonZero), Op::Fill(None, FillRule::EvenOdd)),
            (Op::Fill(path(vec![P::Close]), FillRule::NonZero), Op::Fill(None, FillRule::NonZero)),
            (Op::Stroke(None), Op::Stroke(path(vec![P::Close]))),
            (Op::Clip(None, FillRule::NonZero), Op::Clip(None, FillRule::EvenOdd)),
            (Op::FillRect(rect(0.0)), Op::FillRect(rect(1.0))),
            (Op::StrokeRect(rect(0.0)), Op::StrokeRect(rect(1.0))),
            (Op::ClearRect(rect(0.0)), Op::ClearRect(rect(1.0))),
            (Op::FillStyle(CPaint::Color(red)), Op::FillStyle(CPaint::Color(blue))),
            (Op::FillStyle(CPaint::Slot(0)), Op::FillStyle(CPaint::Slot(1))),
            (Op::FillStyle(grad(1.0, red)), Op::FillStyle(grad(2.0, red))),
            (Op::FillStyle(grad(1.0, red)), Op::FillStyle(grad(1.0, blue))),
            (Op::StrokeStyle(CPaint::Color(red)), Op::StrokeStyle(CPaint::Color(blue))),
            (Op::LineWidth(c(1.0)), Op::LineWidth(s(0))),
            (Op::LineCap(LineCap::Butt), Op::LineCap(LineCap::Round)),
            (Op::LineJoin(LineJoin::Miter), Op::LineJoin(LineJoin::Bevel)),
            (Op::MiterLimit(1.0), Op::MiterLimit(2.0)),
            (Op::LineDash(Arc::from(vec![p(1.0), p(2.0)])), Op::LineDash(Arc::from(vec![p(1.0), p(2.0), p(3.0)]))),
            (Op::LineDash(Arc::from(vec![p(1.0), p(2.0)])), Op::LineDash(Arc::from(vec![p(1.0), p(3.0)]))),
            (Op::LineDashOffset(c(1.0)), Op::LineDashOffset(c(2.0))),
            (Op::GlobalAlpha(c(0.5)), Op::GlobalAlpha(c(0.6))),
            (Op::Composite(Composite::SourceOver), Op::Composite(Composite::Multiply)),
            (Op::ShadowColor(red), Op::ShadowColor(blue)),
            (Op::ShadowBlur(p(1.0)), Op::ShadowBlur(p(2.0))),
            (Op::ShadowOffset(point(p(1.0), p(0.0))), Op::ShadowOffset(point(p(2.0), p(0.0)))),
            (Op::Font(font(10.0)), Op::Font(font(11.0))),
            (Op::Font(font(10.0)), Op::Font(CanvasFont { family: Some(Arc::from("Inter")), ..font(10.0) })),
            (Op::Font(font(10.0)), Op::Font(CanvasFont { weight: 700, ..font(10.0) })),
            (Op::Font(font(10.0)), Op::Font(CanvasFont { italic: true, ..font(10.0) })),
            (Op::Font(font(10.0)), Op::Font(CanvasFont { variant: FontVariant(1), ..font(10.0) })),
            (Op::FontVariantNumeric(FontVariant(0)), Op::FontVariantNumeric(FontVariant(1))),
            (Op::TextAlign(CanvasTextAlign::Start), Op::TextAlign(CanvasTextAlign::Center)),
            (Op::TextBaseline(CanvasTextBaseline::Alphabetic), Op::TextBaseline(CanvasTextBaseline::Top)),
            (text("a", 0.0, None), text("b", 0.0, None)),
            (text("a", 0.0, None), text("a", 1.0, None)),
            (text("a", 0.0, None), text("a", 0.0, Some(5.0))),
            (
                Op::StrokeText { text: Arc::from("a"), x: c(0.0), y: c(0.0), max_width: None },
                Op::StrokeText { text: Arc::from("a"), x: c(0.0), y: c(0.0), max_width: Some(p(5.0)) },
            ),
            (
                Op::DrawImage { image: CanvasImage { uri: Arc::from("a.png") }, source: None, dest: rect(0.0) },
                Op::DrawImage { image: CanvasImage { uri: Arc::from("b.png") }, source: None, dest: rect(0.0) },
            ),
            (
                Op::DrawImage { image: CanvasImage { uri: Arc::from("a.png") }, source: None, dest: rect(0.0) },
                Op::DrawImage { image: CanvasImage { uri: Arc::from("a.png") }, source: source(0.0), dest: rect(0.0) },
            ),
            (
                Op::DrawImage { image: CanvasImage { uri: Arc::from("a.png") }, source: source(0.0), dest: rect(0.0) },
                Op::DrawImage { image: CanvasImage { uri: Arc::from("a.png") }, source: source(1.0), dest: rect(0.0) },
            ),
            (
                Op::DrawImage { image: CanvasImage { uri: Arc::from("a.png") }, source: None, dest: rect(0.0) },
                Op::DrawImage { image: CanvasImage { uri: Arc::from("a.png") }, source: None, dest: rect(1.0) },
            ),
        ];
        let path_ops: Vec<(P, P)> = vec![
            (P::MoveTo(c(1.0), c(2.0)), P::MoveTo(c(1.0), c(3.0))),
            (P::LineTo(c(1.0), c(2.0)), P::LineTo(c(1.0), c(3.0))),
            (P::QuadTo([c(1.0), c(2.0), c(3.0), c(4.0)]), P::QuadTo([c(1.0), c(2.0), c(3.0), c(5.0)])),
            (
                P::CubicTo([c(1.0), c(2.0), c(3.0), c(4.0), c(5.0), c(6.0)]),
                P::CubicTo([c(1.0), c(2.0), c(3.0), c(4.0), c(5.0), c(7.0)]),
            ),
            (
                P::Arc { x: c(0.0), y: c(0.0), radius: c(1.0), start: c(0.0), end: c(1.0), ccw: false },
                P::Arc { x: c(0.0), y: c(0.0), radius: c(1.0), start: c(0.0), end: c(1.0), ccw: true },
            ),
            (P::ArcTo([c(1.0), c(2.0), c(3.0), c(4.0), c(5.0)]), P::ArcTo([c(1.0), c(2.0), c(3.0), c(4.0), c(6.0)])),
            (
                P::Ellipse {
                    geometry: [c(0.0), c(0.0), c(1.0), c(2.0), c(0.0)],
                    start: c(0.0),
                    end: c(1.0),
                    ccw: false,
                },
                P::Ellipse {
                    geometry: [c(0.0), c(0.0), c(1.0), c(3.0), c(0.0)],
                    start: c(0.0),
                    end: c(1.0),
                    ccw: false,
                },
            ),
            (
                P::Ellipse {
                    geometry: [c(0.0), c(0.0), c(1.0), c(2.0), c(0.0)],
                    start: c(0.0),
                    end: c(1.0),
                    ccw: false,
                },
                P::Ellipse {
                    geometry: [c(0.0), c(0.0), c(1.0), c(2.0), c(0.0)],
                    start: c(0.0),
                    end: c(1.0),
                    ccw: true,
                },
            ),
            (P::Rect([c(0.0), c(0.0), c(1.0), c(1.0)]), P::Rect([c(0.0), c(0.0), c(1.0), c(2.0)])),
            (
                P::RoundRect([c(0.0), c(0.0), c(1.0), c(1.0)], [c(1.0); 4]),
                P::RoundRect([c(0.0), c(0.0), c(1.0), c(1.0)], [c(2.0); 4]),
            ),
            (P::Close, P::MoveTo(c(0.0), c(0.0))),
        ];
        pairs.extend(path_ops.into_iter().map(|(a, b)| (Op::Path(a), Op::Path(b))));
        for (a, b) in &pairs {
            assert_ne!(
                canvas_hash(vec![a.clone()], vec![]),
                canvas_hash(vec![b.clone()], vec![]),
                "{a:?} and {b:?} hash alike"
            );
            assert_eq!(
                canvas_hash(vec![a.clone()], vec![]),
                canvas_hash(vec![a.clone()], vec![]),
                "{a:?} hashes unequal to itself"
            );
        }
    }

    #[test]
    fn a_color_slot_value_changes_the_hash() {
        let ops = vec![cv::CanvasOp::FillStyle(cv::Paint::Slot(0))];
        let red = CanvasValue::Color(Rgba::new(255, 0, 0, 255));
        let blue = CanvasValue::Color(Rgba::new(0, 0, 255, 255));
        assert_ne!(canvas_hash(ops.clone(), vec![red]), canvas_hash(ops.clone(), vec![blue]));
        assert_eq!(canvas_hash(ops.clone(), vec![red]), canvas_hash(ops, vec![red]));
    }

    fn pixel_list(pixels: Option<Pixels>) -> DisplayList {
        let image = ImageItem {
            rect: Rect::new(0.0, 0.0, 10.0, 10.0),
            radii: Radii::default(),
            key: Arc::from("supermotion-video:{\"t\":0}"),
            data: None,
            fit: ImageFit::default(),
            natural_size: None,
            position_x: AxisPosition::CENTER,
            position_y: AxisPosition::CENTER,
            opacity: 1.0,
            tint: None,
            blur: 0.0,
            pixels: pixels.map(Arc::new),
        };
        let mut list = DisplayList::new(Size::new(10.0, 10.0), 1.0, Rgba::BLACK);
        list.push(DisplayItem::Image(Box::new(image)));
        list
    }

    #[test]
    fn image_pixels_hash_by_presence_and_size_not_by_their_bytes() {
        let red =
            Pixels { width: 2, height: 2, rgba: Arc::new([255, 0, 0, 255].repeat(4)).into(), premultiplied: false };
        let blue =
            Pixels { width: 2, height: 2, rgba: Arc::new([0, 0, 255, 255].repeat(4)).into(), premultiplied: false };
        let wide =
            Pixels { width: 4, height: 1, rgba: Arc::new([255, 0, 0, 255].repeat(4)).into(), premultiplied: false };
        assert_eq!(pixel_list(Some(red.clone())).hash(), pixel_list(Some(blue)).hash());
        assert_ne!(pixel_list(Some(red.clone())).hash(), pixel_list(None).hash());
        assert_ne!(pixel_list(Some(red)).hash(), pixel_list(Some(wide)).hash());
    }

    #[test]
    fn premultiplied_pixels_hash_apart_from_straight_ones() {
        let straight =
            Pixels { width: 2, height: 2, rgba: Arc::new([128, 0, 0, 128].repeat(4)).into(), premultiplied: false };
        let premultiplied = Pixels { premultiplied: true, ..straight.clone() };
        assert_ne!(pixel_list(Some(straight)).hash(), pixel_list(Some(premultiplied)).hash());
    }

    #[test]
    fn pixels_debug_shows_the_byte_count_not_the_bytes() {
        let pixels = Pixels { width: 2, height: 1, rgba: Arc::new(vec![7; 8]).into(), premultiplied: false };
        let shown = format!("{pixels:?}");
        assert!(shown.contains("8 bytes"), "{shown}");
        assert!(!shown.contains('7'), "{shown}");
    }

    fn golden_sample(images: usize, rects: usize) -> DisplayList {
        let mut list = DisplayList::new(Size::new(320.0, 200.0), 2.0, Rgba::new(1, 2, 3, 255));
        for index in 0..rects {
            let f = index as f32;
            list.push(DisplayItem::FillRect {
                rect: Rect::new(f, f * 0.5, 10.0 + f, 4.0),
                paint: Paint::solid(Rgba::new(index as u8, 9, 9, 200)),
            });
        }
        for index in 0..images {
            let data: Vec<u8> = (0..5000 + index * 3000).map(|byte| (byte * 31 + index) as u8).collect();
            list.push(DisplayItem::Image(Box::new(ImageItem {
                rect: Rect::new(0.0, 0.0, 64.0, 64.0),
                radii: Radii::default(),
                key: Arc::from(format!("memory://{index}")),
                data: Some(Arc::from(data)),
                fit: ImageFit::Stretch,
                natural_size: None,
                position_x: AxisPosition::CENTER,
                position_y: AxisPosition::CENTER,
                opacity: 1.0,
                tint: None,
                blur: 0.0,
                pixels: None,
            })));
        }
        list
    }

    #[test]
    fn the_staged_hash_is_the_digest_master_computed_byte_by_byte() {
        let golden = [
            (0, 1, "ca6e4d26ae94690ea2dc8ffd6a867901cdaebd0f5a6d37b8718bd91aa2dbc442"),
            (0, 400, "9e2cb18196d57fcfdf70ff88acbbb94a0bd639f78d7336680e5c54906ab26e12"),
            (2, 3, "80a337864d8770c12682670a836acbbcc8819b525a663d5de23cbde7c9871df4"),
            (3, 300, "99f72970470d08fd574bde82596af3c2b80b91242ddd977c66b03145fb3f40da"),
        ];
        for (images, rects, expected) in golden {
            let hash: String = golden_sample(images, rects).hash().iter().map(|byte| format!("{byte:02x}")).collect();
            assert_eq!(hash, expected, "{images} images, {rects} rects");
        }
    }

    #[test]
    fn a_display_item_is_at_most_104_bytes_and_a_clone_of_a_list_shares_its_items() {
        assert!(std::mem::size_of::<DisplayItem>() <= 104, "{} bytes", std::mem::size_of::<DisplayItem>());
        let list = golden_sample(1, 4);
        let copy = list.clone();
        assert!(Arc::ptr_eq(&list.shared_items(), &copy.shared_items()));
        let mut changed = copy.clone();
        changed.push(DisplayItem::Save);
        assert_eq!((list.len(), changed.len()), (5, 6), "a push copies only the list it changes");
    }
}
