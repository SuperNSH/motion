use nsh_scene::{
    DisplayItem,
    display::{
        Affine, BorderStroke, ClipSegment, ClipShape, LayerBlend, LayerFilter, Point, Rect as SceneRect, Shadow,
        TextItem,
    },
};
use skia_safe::{Canvas, Rect as SkRect};

use crate::text::SkiaTextLayout;

const EDGE: f32 = 2.0;
const SIGMA_REACH: f32 = 3.0;
const MAX_BLUR_DEVICE_SIGMA: f32 = 100.0;
const DEFAULT_FONT_SIZE: f32 = 16.0;
const GLYPH_REACH: f32 = 1.5;
const MIN_SCALE: f32 = 0.01;
const EMPTY: Span = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];

pub(crate) type Span = [f32; 4];

#[derive(Clone, Copy)]
struct Map {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
}

impl Map {
    fn from_canvas(matrix: &skia_safe::Matrix) -> Option<Self> {
        if !matrix.is_finite() {
            return None;
        }
        let mut m = [0.0; 9];
        matrix.get_9(&mut m);
        (m[6] == 0.0 && m[7] == 0.0 && m[8] == 1.0).then_some(Self {
            a: m[0],
            b: m[3],
            c: m[1],
            d: m[4],
            e: m[2],
            f: m[5],
        })
    }

    fn from_affine(affine: Affine) -> Self {
        Self {
            a: affine.scale_x,
            b: affine.skew_y,
            c: affine.skew_x,
            d: affine.scale_y,
            e: affine.trans_x,
            f: affine.trans_y,
        }
    }

    fn translation(x: f32, y: f32) -> Self {
        Self { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: x, f: y }
    }

    fn then(self, inner: Self) -> Self {
        Self {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            e: self.a * inner.e + self.c * inner.f + self.e,
            f: self.b * inner.e + self.d * inner.f + self.f,
        }
    }

    fn apply(self, x: f32, y: f32) -> (f32, f32) {
        (self.a * x + self.c * y + self.e, self.b * x + self.d * y + self.f)
    }

    fn is_scale_translate(self) -> bool {
        self.b == 0.0 && self.c == 0.0
    }

    fn inverse_scale_translate(self) -> Option<Self> {
        (self.is_scale_translate() && self.a != 0.0 && self.d != 0.0).then(|| Self {
            a: 1.0 / self.a,
            b: 0.0,
            c: 0.0,
            d: 1.0 / self.d,
            e: -self.e / self.a,
            f: -self.f / self.d,
        })
    }

    fn scales(self) -> (f32, f32) {
        let sum = (self.a + self.d).hypot(self.b - self.c);
        let diff = (self.a - self.d).hypot(self.b + self.c);
        (0.5 * (sum - diff).abs(), 0.5 * (sum + diff))
    }
}

fn include(span: Span, x: f32, y: f32) -> Span {
    [span[0].min(x), span[1].min(y), span[2].max(x), span[3].max(y)]
}

fn join(a: Span, b: Span) -> Span {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

fn intersect(a: Span, b: Span) -> Span {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}

fn grow(span: Span, by: f32) -> Span {
    [span[0] - by, span[1] - by, span[2] + by, span[3] + by]
}

fn overlaps(a: Span, b: Span) -> bool {
    a[0] < b[2] && a[2] > b[0] && a[1] < b[3] && a[3] > b[1]
}

fn contains(outer: Span, inner: Span) -> bool {
    outer[0] <= inner[0] && outer[1] <= inner[1] && outer[2] >= inner[2] && outer[3] >= inner[3]
}

fn is_empty(span: Span) -> bool {
    span[0] > span[2] || span[1] > span[3]
}

fn span_xywh(x: f32, y: f32, width: f32, height: f32) -> Span {
    [x.min(x + width), y.min(y + height), x.max(x + width), y.max(y + height)]
}

fn span_of(rect: SceneRect) -> Span {
    span_xywh(rect.x, rect.y, rect.width, rect.height)
}

fn mapped(map: Map, span: Span) -> Span {
    let [left, top, right, bottom] = span;
    [(left, top), (right, top), (left, bottom), (right, bottom)].into_iter().fold(EMPTY, |bounds, (x, y)| {
        let (x, y) = map.apply(x, y);
        include(bounds, x, y)
    })
}

fn snapped(root: Map, local: Span) -> Option<Span> {
    let inverse = root.inverse_scale_translate()?;
    let [left, top, right, bottom] = mapped(root, local);
    let snapped = mapped(inverse, [left.floor(), top.floor(), right.ceil(), bottom.ceil()]);
    (snapped.iter().all(|value| value.is_finite()) && contains(snapped, local)).then_some(snapped)
}

pub(crate) fn keeps_what_is_below(blend: LayerBlend) -> bool {
    matches!(blend, LayerBlend::Css(_))
}

pub(crate) fn has_spatial_filter(filters: &[LayerFilter]) -> bool {
    filters.iter().any(|filter| match *filter {
        LayerFilter::Blur { sigma } => sigma > 0.01,
        LayerFilter::DropShadow { .. } => true,
        LayerFilter::ColorMatrix(_) => false,
    })
}

fn has_drop_shadow(filters: &[LayerFilter]) -> bool {
    filters.iter().any(|filter| matches!(filter, LayerFilter::DropShadow { .. }))
}

fn has_amplifying_filter(filters: &[LayerFilter]) -> bool {
    filters.iter().any(|filter| match filter {
        LayerFilter::Blur { .. } => false,
        LayerFilter::DropShadow { .. } => true,
        LayerFilter::ColorMatrix(matrix) => {
            matrix.as_chunks::<5>().0.iter().any(|row| row[..4].iter().copied().map(f32::abs).sum::<f32>() > 1.0001)
        }
    })
}

fn blur_reach(sigma: f32, device_scale: f32, reach_scale: f32, pixel_pad: f32) -> Option<f32> {
    if !sigma.is_finite() || sigma * device_scale > MAX_BLUR_DEVICE_SIGMA {
        return None;
    }
    Some((sigma * reach_scale).max(0.0) * SIGMA_REACH + pixel_pad)
}

fn filter_reach(
    filters: &[LayerFilter],
    device_scale: f32,
    offset_scale: f32,
    blur_scale: f32,
    pixel_pad: f32,
) -> Option<f32> {
    let mut reach = 0.0;
    for filter in filters {
        reach += match *filter {
            LayerFilter::Blur { sigma } if sigma > 0.01 => blur_reach(sigma, device_scale, blur_scale, pixel_pad)?,
            LayerFilter::Blur { sigma } => {
                if !sigma.is_finite() {
                    return None;
                }
                0.0
            }
            LayerFilter::DropShadow { offset_x, offset_y, sigma, .. } => {
                (offset_x.abs() + offset_y.abs()) * offset_scale
                    + blur_reach(sigma, device_scale, blur_scale, pixel_pad)?
            }
            LayerFilter::ColorMatrix(matrix) => {
                if !matrix.iter().all(|v| v.is_finite())
                    || [matrix[4], matrix[9], matrix[14], matrix[19]].iter().any(|offset| *offset != 0.0)
                {
                    return None;
                }
                0.0
            }
        };
    }
    reach.is_finite().then_some(reach)
}

fn stroke_reach(stroke: &BorderStroke) -> f32 {
    stroke.widths.iter().fold(0.0_f32, |widest, width| widest.max(*width)) * 0.5
}

fn shape_span(shape: &ClipShape) -> Option<Span> {
    let mut span = EMPTY;
    for segment in &shape.segments {
        let points: &[Point] = match segment {
            ClipSegment::Move(point) | ClipSegment::Line(point) => std::slice::from_ref(point),
            ClipSegment::Cubic(points) => points,
            ClipSegment::Close => &[],
        };
        for point in points {
            span = include(span, point.x, point.y);
        }
    }
    (!is_empty(span)).then_some(span)
}

pub(crate) fn restore_of(items: &[DisplayItem]) -> Option<usize> {
    let mut depth = 0usize;
    for (index, item) in items.iter().enumerate() {
        match item {
            DisplayItem::Save
            | DisplayItem::SaveLayerAlpha { .. }
            | DisplayItem::SaveLayerFilter { .. }
            | DisplayItem::SaveLayerBlend { .. }
            | DisplayItem::BackdropFilter { .. } => depth += 1,
            DisplayItem::Restore => match depth.checked_sub(1) {
                Some(outer) => depth = outer,
                None => return Some(index),
            },
            DisplayItem::SaveLayerShader { .. } | DisplayItem::RestoreLayer => return None,
            _ => {}
        }
    }
    None
}

struct Walk {
    outer: Map,
    outer_least: f32,
    map: Option<Map>,
    frames: Vec<Frame>,
    root: Span,
    clips: Vec<Span>,
    clip_active: bool,
    clip: Option<Span>,
}

struct Frame {
    saved: Option<Map>,
    saved_clip: Option<Span>,
    layer: Option<Layer>,
}

struct Layer {
    bounds: Span,
    reach: f32,
    adds: bool,
}

impl Walk {
    fn new(outer: Map, outer_least: f32) -> Self {
        Self {
            outer,
            outer_least,
            map: Some(Map::translation(0.0, 0.0)),
            frames: Vec::new(),
            root: EMPTY,
            clips: Vec::new(),
            clip_active: false,
            clip: None,
        }
    }

    fn new_clipped(outer: Map, outer_least: f32) -> Self {
        Self { clip_active: true, ..Self::new(outer, outer_least) }
    }

    fn apply_clip(&mut self, local: Span) -> Option<()> {
        if !self.clip_active {
            return Some(());
        }
        let Some(map) = self.map else {
            return Some(());
        };
        let mapped_clip = grow(mapped(map, local), EDGE / self.outer_least.min(1.0));
        if !mapped_clip.iter().all(|value| value.is_finite()) {
            return None;
        }
        self.clip = Some(match self.clip {
            Some(prev) => intersect(prev, mapped_clip),
            None => mapped_clip,
        });
        Some(())
    }

    fn item(&mut self, item: &DisplayItem) -> Option<()> {
        match item {
            DisplayItem::Save => self.save(),
            DisplayItem::Restore => self.close()?,
            DisplayItem::Translate { x, y } => self.map = self.map.map(|map| map.then(Map::translation(*x, *y))),
            DisplayItem::Concat(matrix) => {
                self.map = match (self.map, matrix.affine()) {
                    (Some(map), Some(affine)) => Some(map.then(Map::from_affine(affine))),
                    _ => None,
                };
            }
            DisplayItem::ClipRect(rect) => {
                let map = self.map?;
                let span = span_of(*rect);
                if !self.outer.then(map).is_scale_translate() {
                    self.clip_span(span)?;
                }
                self.apply_clip(span)?;
            }
            DisplayItem::ClipRRect { rect, radii } => {
                let map = self.map?;
                let span = span_of(*rect);
                if !radii.is_zero() || !self.outer.then(map).is_scale_translate() {
                    self.clip_span(span)?;
                }
                self.apply_clip(span)?;
            }
            DisplayItem::ClipPath { shape } => {
                self.map?;
                if let Some(span) = shape_span(shape) {
                    self.clip_span(span)?;
                    self.apply_clip(span)?;
                } else if self.clip_active {
                    self.clip = Some(EMPTY);
                }
            }
            DisplayItem::SaveLayerAlpha { alpha } => {
                if !alpha.is_finite() {
                    return None;
                }
                if *alpha >= 1.0 {
                    self.save();
                } else {
                    self.open(0.0)?;
                }
            }
            DisplayItem::SaveLayerFilter { filters } => {
                let inner = self.map?;
                let (_, local_scale) = inner.scales();
                let dev_map = self.outer.then(inner);
                let (dev_least, device_scale) = dev_map.scales();
                if !local_scale.is_finite() || !device_scale.is_finite() || !dev_least.is_finite() {
                    return None;
                }
                if has_amplifying_filter(filters) && !dev_map.is_scale_translate() {
                    return None;
                }
                let (blur_scale, pixel_pad) = if !has_spatial_filter(filters) {
                    (0.0, 0.0)
                } else if dev_least < MIN_SCALE {
                    return None;
                } else if dev_map.is_scale_translate() && self.outer.is_scale_translate() {
                    (local_scale, 2.0 / self.outer_least.min(1.0))
                } else {
                    let pad_scale = (local_scale / dev_least).max(1.0 / self.outer_least.min(1.0));
                    (local_scale * std::f32::consts::SQRT_2, 2.0 * std::f32::consts::SQRT_2 * pad_scale)
                };
                let reach = filter_reach(filters, device_scale, local_scale, blur_scale, pixel_pad)?;
                self.open(reach)?;
            }
            DisplayItem::SaveLayerBlend { alpha, blend } => {
                if !alpha.is_finite() {
                    return None;
                }
                if *blend == LayerBlend::DestinationIn {
                    self.mask();
                } else if *blend == LayerBlend::Css(nsh_core::BlendMode::Normal)
                    || (keeps_what_is_below(*blend) && self.outer.then(self.map?).is_scale_translate())
                {
                    self.open(0.0)?;
                } else {
                    return None;
                }
            }
            DisplayItem::BackdropFilter { .. }
            | DisplayItem::ShaderBackdrop { .. }
            | DisplayItem::ShaderFill { .. }
            | DisplayItem::SaveLayerShader { .. }
            | DisplayItem::RestoreLayer => return None,
            DisplayItem::Text(text) => self.text(text)?,
            DisplayItem::FillRect { rect, .. } | DisplayItem::FillRRect { rect, .. } => {
                self.draw(span_of(*rect))?;
            }
            DisplayItem::StrokeRRect { rect, stroke, .. } => self.draw(grow(span_of(*rect), stroke_reach(stroke)))?,
            DisplayItem::BoxShadow(shadow) => self.shadow(shadow)?,
            DisplayItem::Image(image) => {
                if image.blur > 0.01 {
                    return None;
                }
                self.draw(span_of(image.rect))?;
            }
            DisplayItem::Canvas(drawing) => {
                self.draw(span_xywh(0.0, 0.0, drawing.size.width, drawing.size.height))?;
            }
            DisplayItem::FillPath { shape, .. } => {
                if let Some(span) = shape_span(shape) {
                    self.draw(span)?;
                }
            }
        }
        Some(())
    }

    fn clip_span(&mut self, local: Span) -> Option<()> {
        let device = grow(mapped(self.map?, local), 1.0 / self.outer_least.min(1.0));
        if !device.iter().all(|value| value.is_finite()) {
            return None;
        }
        self.clips.push(device);
        Some(())
    }

    fn draw(&mut self, local: Span) -> Option<()> {
        let mut device = grow(mapped(self.map?, local), EDGE);
        if !device.iter().all(|value| value.is_finite()) {
            return None;
        }
        if self.clip_active
            && let Some(clip) = self.clip
        {
            device = intersect(device, clip);
            if is_empty(device) {
                return Some(());
            }
        }
        self.add(device);
        Some(())
    }

    fn shadow(&mut self, shadow: &Shadow) -> Option<()> {
        let rect = span_of(shadow.rect);
        if shadow.inset {
            return self.draw(rect);
        }
        if shadow.rect.width + 2.0 * shadow.spread <= 0.0 || shadow.rect.height + 2.0 * shadow.spread <= 0.0 {
            return Some(());
        }
        let sigma = (shadow.blur * 0.5).max(0.0);
        let pad = (sigma * SIGMA_REACH).ceil() + 1.0;
        let [left, top, right, bottom] = rect;
        let spread = shadow.spread;
        let shape = [
            left + shadow.offset_x - spread,
            top + shadow.offset_y - spread,
            right + shadow.offset_x + spread,
            bottom + shadow.offset_y + spread,
        ];
        self.draw(grow(shape, pad + 1.0))
    }

    fn text(&mut self, item: &TextItem) -> Option<()> {
        let scale = if item.scale > 0.0 { item.scale } else { 1.0 };
        let layout = item.layout.downcast::<SkiaTextLayout>()?;
        if layout.wrap_width.max(layout.text_width) * scale > item.size.width + 1.0 {
            return None;
        }
        let font = item.text.spans.iter().map(|span| span.style.font_size.0).fold(DEFAULT_FONT_SIZE, f32::max);
        let shadow = item.text.shadow.map_or(0.0, |shadow| {
            shadow.offset_x.0.abs().max(shadow.offset_y.0.abs()) + shadow.radius.0.max(0.0) * 0.5 * SIGMA_REACH
        });
        let area =
            span_xywh(item.origin.x, item.origin.y, item.size.width, item.size.height.max(layout.text_height * scale));
        self.draw(grow(area, (font * GLYPH_REACH + shadow) * scale))
    }

    fn add(&mut self, device: Span) {
        match self.frames.iter_mut().rev().find_map(|frame| frame.layer.as_mut()) {
            Some(layer) => layer.bounds = join(layer.bounds, device),
            None => self.root = join(self.root, device),
        }
    }

    fn save(&mut self) {
        self.frames.push(Frame { saved: self.map, saved_clip: self.clip, layer: None });
    }

    fn open(&mut self, reach: f32) -> Option<()> {
        if !reach.is_finite() {
            return None;
        }
        self.frames.push(Frame {
            saved: self.map,
            saved_clip: self.clip,
            layer: Some(Layer { bounds: EMPTY, reach, adds: true }),
        });
        Some(())
    }

    fn mask(&mut self) {
        self.frames.push(Frame {
            saved: self.map,
            saved_clip: self.clip,
            layer: Some(Layer { bounds: EMPTY, reach: 0.0, adds: false }),
        });
    }

    fn close(&mut self) -> Option<()> {
        let frame = self.frames.pop()?;
        self.map = frame.saved;
        self.clip = frame.saved_clip;
        if let Some(layer) = frame.layer
            && layer.adds
            && !is_empty(layer.bounds)
        {
            let mut grown = grow(layer.bounds, layer.reach);
            if self.clip_active
                && let Some(clip) = self.clip
            {
                grown = intersect(grown, clip);
                if is_empty(grown) {
                    return Some(());
                }
            }
            self.add(grown);
        }
        Some(())
    }
}

pub(crate) fn content_span(items: &[DisplayItem]) -> Option<Span> {
    let identity = Map::translation(0.0, 0.0);
    let mut walk = Walk::new_clipped(identity, 1.0);
    for item in items {
        walk.item(item)?;
    }
    if !walk.frames.is_empty() || is_empty(walk.root) {
        return None;
    }
    walk.root.iter().all(|value| value.is_finite()).then_some(walk.root)
}

pub(crate) fn filtered_extent(filters: &[LayerFilter], content: &[DisplayItem], scale: (f32, f32)) -> Option<Span> {
    let (x, y) = scale;
    let least = x.min(y);
    if !x.is_finite() || !y.is_finite() || least < MIN_SCALE {
        return None;
    }
    let outer = Map { a: x, b: 0.0, c: 0.0, d: y, e: 0.0, f: 0.0 };
    let mut walk = Walk::new_clipped(outer, least);
    walk.item(&DisplayItem::SaveLayerFilter { filters: filters.to_vec() })?;
    for item in content {
        walk.item(item)?;
    }
    walk.close()?;
    if !walk.frames.is_empty() || is_empty(walk.root) {
        return None;
    }
    let extent = mapped(outer, grow(walk.root, EDGE / least));
    extent.iter().all(|value| value.is_finite()).then_some(extent)
}

pub(crate) fn layer(canvas: &Canvas, filters: &[LayerFilter], content: &[DisplayItem]) -> Option<SkRect> {
    // why: Skia chooses a different blitter when bounded layers fall inside a non-rect clip.
    if !canvas.is_clip_rect() {
        return None;
    }
    let base = canvas.base_layer_size();
    let clip = canvas.device_clip_bounds()?;
    // why: Skia expands outer spatial filters past the root surface, shifting nested device origins and AA edges.
    if clip.left < 0 || clip.top < 0 || clip.right > base.width || clip.bottom > base.height {
        return None;
    }
    let root = Map::from_canvas(&canvas.local_to_device_as_3x3())?;
    let (least, largest) = root.scales();
    if !least.is_finite() || !largest.is_finite() || least < MIN_SCALE {
        return None;
    }
    // why: Skia decomposes rotated spatial filters and runs shader decal cropping when bounded.
    if has_spatial_filter(filters) && !root.is_scale_translate() {
        return None;
    }
    // why: Skia crops a bounded layer at its bounds, and a crop off the pixel grid shifts AA that color gains amplify.
    if has_amplifying_filter(filters) && !root.is_scale_translate() {
        return None;
    }
    // why: Skia composites a bounded drop shadow's blur over its source off by one LSB, even on whole pixels.
    if has_drop_shadow(filters) {
        return None;
    }
    filter_reach(filters, largest, 1.0, 1.0, 2.0 / least.min(1.0))?;
    let end = restore_of(content)?;
    let mut walk = Walk::new(root, least);
    for item in &content[..end] {
        walk.item(item)?;
    }
    if !walk.frames.is_empty() || is_empty(walk.root) {
        return None;
    }
    let grown = grow(walk.root, EDGE / least);
    let bounds = if root.is_scale_translate() { snapped(root, grown)? } else { grown };
    // why: slicing a curved or diagonal clip at bounds alters SkEdgeClipper subdivision inside the layer.
    if walk.clips.iter().any(|clip| overlaps(bounds, *clip) && !contains(bounds, *clip)) {
        return None;
    }
    let [left, top, right, bottom] = bounds;
    Some(SkRect::new(left, top, right, bottom))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use nsh_core::{
        BlendMode, Color,
        canvas::{CanvasOp, Drawing, Num, Paint as CanvasPaint},
    };
    use nsh_scene::{
        DisplayItem, DisplayList,
        display::{
            AxisPosition, BorderStroke, CanvasItem, ClipSegment, ClipShape, ImageFit, ImageItem, LayerBlend,
            LayerFilter, Matrix, Paint, Pixels, Point, Radii, Rect as SceneRect, Rgba, Shadow, Size,
        },
    };
    use skia_safe::{ClipOp, Rect as SkRect, surfaces::raster_n32_premul};

    use super::layer;
    use crate::painter::Painter;

    const WIDTH: u32 = 96;
    const HEIGHT: u32 = 80;
    const TREES: u32 = 500;
    const ROUNDING: u8 = 1;
    const SIZES: [(u32, u32); 3] = [(96, 80), (200, 120), (64, 128)];
    const SEEDS: [u64; 2] = [0x2545_f491_4f6c_dd1d, 0x9e37_79b9_7f4a_7c15];
    const TILE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="12" viewBox="0 0 20 12"><rect x="2" y="2" width="14" height="8" fill="#3366ff"/></svg>"##;

    fn surface() -> skia_safe::Surface {
        raster_n32_premul((WIDTH as i32, HEIGHT as i32)).expect("a surface")
    }

    fn fill(rect: SceneRect) -> DisplayItem {
        DisplayItem::FillRect { rect, paint: Paint::solid(Rgba::WHITE) }
    }

    fn assert_contains(bounds: SkRect, rect: SceneRect) {
        assert!(
            bounds.left <= rect.x
                && bounds.top <= rect.y
                && bounds.right >= rect.x + rect.width
                && bounds.bottom >= rect.y + rect.height,
            "{bounds:?} does not hold {rect:?}"
        );
    }

    #[test]
    fn a_fade_is_bounded_by_what_it_draws() {
        let mut surface = surface();
        let rect = SceneRect::new(10.0, 10.0, 20.0, 20.0);
        let bounds = layer(surface.canvas(), &[], &[fill(rect), DisplayItem::Restore]).expect("bounded");
        assert_contains(bounds, rect);
        assert!(bounds.left > 0.0 && bounds.top > 0.0, "{bounds:?}");
        assert!(bounds.right < 40.0 && bounds.bottom < 40.0, "{bounds:?}");
    }

    #[test]
    fn a_stroke_reaches_half_its_width_past_its_box() {
        let mut surface = surface();
        let rect = SceneRect::new(10.0, 10.0, 20.0, 20.0);
        let stroke = BorderStroke::uniform(8.0, Rgba::WHITE);
        let content = [DisplayItem::StrokeRRect { rect, radii: Radii::uniform(0.0), stroke }, DisplayItem::Restore];
        let bounds = layer(surface.canvas(), &[], &content).expect("bounded");
        assert!(bounds.right >= 34.0 && bounds.bottom >= 34.0, "{bounds:?}");
    }

    #[test]
    fn a_blurred_image_stays_unbounded() {
        let mut surface = surface();
        let image = ImageItem {
            rect: SceneRect::new(10.0, 10.0, 20.0, 20.0),
            radii: Radii::uniform(0.0),
            key: Arc::from("pixels"),
            data: None,
            fit: ImageFit::Stretch,
            natural_size: None,
            position_x: AxisPosition::CENTER,
            position_y: AxisPosition::CENTER,
            opacity: 1.0,
            tint: None,
            blur: 2.0,
            pixels: Some(Arc::new(Pixels {
                width: 1,
                height: 1,
                rgba: Arc::new(vec![0, 0, 0, 255]).into(),
                premultiplied: false,
            })),
        };
        assert!(layer(surface.canvas(), &[], &[DisplayItem::Image(Box::new(image)), DisplayItem::Restore]).is_none());
    }

    #[test]
    fn a_nested_blur_past_the_sigma_limit_stays_unbounded() {
        let mut surface = surface();
        let rect = SceneRect::new(10.0, 10.0, 20.0, 20.0);
        let content = [
            DisplayItem::SaveLayerAlpha { alpha: 0.5 },
            DisplayItem::SaveLayerFilter { filters: vec![LayerFilter::Blur { sigma: 120.0 }] },
            fill(rect),
            DisplayItem::Restore,
            DisplayItem::Restore,
        ];
        assert!(layer(surface.canvas(), &[], &content).is_none());
    }

    #[test]
    fn a_shadow_reaches_past_its_box() {
        let mut surface = surface();
        let shadow = Shadow {
            rect: SceneRect::new(20.0, 20.0, 30.0, 30.0),
            radii: Radii::uniform(0.0),
            offset_x: 4.0,
            offset_y: 6.0,
            blur: 10.0,
            spread: 2.0,
            color: Rgba::BLACK,
            inset: false,
        };
        let bounds =
            layer(surface.canvas(), &[], &[DisplayItem::BoxShadow(shadow), DisplayItem::Restore]).expect("bounded");
        assert!(bounds.left <= 7.0 && bounds.bottom >= 73.0, "{bounds:?}");
    }

    #[test]
    fn a_path_of_control_points_bounds_its_curve() {
        let mut surface = surface();
        let points = [Point::new(5.0, 5.0), Point::new(40.0, 60.0), Point::new(70.0, 5.0)];
        let shape = ClipShape {
            segments: vec![
                ClipSegment::Move(points[0]),
                ClipSegment::Cubic([points[1], points[2], points[0]]),
                ClipSegment::Close,
            ],
            even_odd: false,
            anti_alias: true,
        };
        let content = [DisplayItem::FillPath { shape, paint: Paint::solid(Rgba::WHITE) }, DisplayItem::Restore];
        let bounds = layer(surface.canvas(), &[], &content).expect("bounded");
        assert!(bounds.left <= 5.0 && bounds.top <= 5.0 && bounds.right >= 70.0 && bounds.bottom >= 60.0, "{bounds:?}");
    }

    struct Random {
        state: u64,
        width: f32,
        height: f32,
    }

    impl Random {
        fn next(&mut self) -> u64 {
            self.state ^= self.state << 13;
            self.state ^= self.state >> 7;
            self.state ^= self.state << 17;
            self.state
        }

        fn below(&mut self, bound: u32) -> u32 {
            (self.next() % u64::from(bound)) as u32
        }

        fn span(&mut self, low: f32, high: f32) -> f32 {
            low + (high - low) * (self.below(10_000) as f32 / 10_000.0)
        }

        fn color(&mut self) -> Rgba {
            Rgba::new(self.below(256) as u8, self.below(256) as u8, self.below(256) as u8, self.below(256) as u8)
        }

        fn rect(&mut self) -> SceneRect {
            SceneRect::new(
                self.span(-12.0, self.width - 6.0),
                self.span(-12.0, self.height - 8.0),
                self.span(2.0, 64.0),
                self.span(2.0, 48.0),
            )
        }

        fn radii(&mut self) -> Radii {
            Radii {
                top_left: self.span(0.0, 18.0),
                top_right: self.span(0.0, 18.0),
                bottom_right: self.span(0.0, 18.0),
                bottom_left: self.span(0.0, 18.0),
            }
        }

        fn matrix(&mut self) -> Matrix {
            let (sin, cos) = self.span(-3.2, 3.2).sin_cos();
            let flip_x = if self.below(4) == 0 { -1.0 } else { 1.0 };
            let flip_y = if self.below(4) == 0 { -1.0 } else { 1.0 };
            let (sx, sy) = (flip_x * self.span(0.6, 1.5), flip_y * self.span(0.6, 1.5));
            let (a, b, c, d) = (cos * sx, sin * sx, -sin * sy, cos * sy);
            let (e, f) = (self.span(-24.0, 24.0), self.span(-24.0, 24.0));
            let mut columns = [a, b, 0.0, 0.0, c, d, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, e, f, 0.0, 1.0];
            if self.below(6) == 0 {
                columns[11] = self.span(-0.004, 0.004);
            }
            Matrix(columns)
        }

        fn filters(&mut self) -> Vec<LayerFilter> {
            let count = 1 + self.below(2);
            (0..count)
                .map(|_| match self.below(3) {
                    0 => LayerFilter::Blur { sigma: self.span(0.5, 9.0) },
                    1 => LayerFilter::DropShadow {
                        offset_x: self.span(-8.0, 8.0),
                        offset_y: self.span(-8.0, 8.0),
                        sigma: self.span(0.0, 8.0),
                        color: self.color(),
                    },
                    _ => {
                        let mut matrix = [0.0f32; 20];
                        matrix[0] = self.span(0.5, 1.5);
                        matrix[6] = 1.0;
                        matrix[12] = 1.0;
                        matrix[18] = 1.0;
                        if self.below(3) == 0 {
                            matrix[4] = self.span(-0.2, 0.2);
                        }
                        LayerFilter::ColorMatrix(matrix)
                    }
                })
                .collect()
        }

        fn image(&mut self) -> ImageItem {
            let (width, height) = (1 + self.below(12), 1 + self.below(12));
            let rgba: Vec<u8> = (0..width * height * 4).map(|_| self.below(256) as u8).collect();
            ImageItem {
                rect: self.rect(),
                radii: self.radii(),
                key: Arc::from("pixels"),
                data: None,
                fit: ImageFit::Stretch,
                natural_size: None,
                position_x: AxisPosition::CENTER,
                position_y: AxisPosition::CENTER,
                opacity: self.span(0.3, 1.0),
                tint: (self.below(4) == 0).then(|| self.color()),
                blur: if self.below(3) == 0 { self.span(0.02, 3.0) } else { 0.0 },
                pixels: Some(Arc::new(Pixels { width, height, rgba: Arc::new(rgba).into(), premultiplied: false })),
            }
        }

        fn leaf(&mut self) -> DisplayItem {
            match self.below(8) {
                0 => fill(self.rect()),
                1 => {
                    DisplayItem::FillRRect { rect: self.rect(), radii: self.radii(), paint: Paint::solid(self.color()) }
                }
                2 => DisplayItem::StrokeRRect {
                    rect: self.rect(),
                    radii: self.radii(),
                    stroke: BorderStroke::uniform(self.span(1.0, 5.0), self.color()),
                },
                3 => DisplayItem::BoxShadow(Shadow {
                    rect: self.rect(),
                    radii: self.radii(),
                    offset_x: self.span(-8.0, 8.0),
                    offset_y: self.span(-8.0, 8.0),
                    blur: self.span(0.0, 12.0),
                    spread: self.span(-4.0, 6.0),
                    color: self.color(),
                    inset: self.below(4) == 0,
                }),
                4 => DisplayItem::Image(Box::new(self.image())),
                5 => {
                    let points = [self.rect(), self.rect(), self.rect()];
                    let corner = |rect: SceneRect| Point::new(rect.x, rect.y);
                    let shape = ClipShape {
                        segments: vec![
                            ClipSegment::Move(corner(points[0])),
                            ClipSegment::Line(corner(points[1])),
                            ClipSegment::Cubic([corner(points[2]), corner(points[0]), corner(points[1])]),
                            ClipSegment::Close,
                        ],
                        even_odd: self.below(2) == 0,
                        anti_alias: true,
                    };
                    DisplayItem::FillPath { shape, paint: Paint::solid(self.color()) }
                }
                6 => self.svg(),
                _ => self.canvas(),
            }
        }

        fn svg(&mut self) -> DisplayItem {
            DisplayItem::Image(Box::new(ImageItem {
                rect: self.rect(),
                radii: self.radii(),
                key: Arc::from("memory://tile"),
                data: Some(Arc::from(TILE.as_bytes())),
                fit: ImageFit::Stretch,
                natural_size: None,
                position_x: AxisPosition::CENTER,
                position_y: AxisPosition::CENTER,
                opacity: self.span(0.3, 1.0),
                tint: None,
                blur: 0.0,
                pixels: None,
            }))
        }

        fn canvas(&mut self) -> DisplayItem {
            let fill = CanvasPaint::Color(Color::rgba(
                self.below(256) as u8,
                self.below(256) as u8,
                self.below(256) as u8,
                255,
            ));
            let (fill_width, fill_height) = (self.span(4.0, 60.0), self.span(4.0, 48.0));
            DisplayItem::Canvas(Box::new(CanvasItem {
                size: Size::new(self.span(8.0, 60.0), self.span(8.0, 48.0)),
                pixel_ratio: 1.0,
                drawing: Arc::new(Drawing {
                    ops: vec![
                        CanvasOp::FillStyle(fill),
                        CanvasOp::FillRect([
                            Num::Const(0.0),
                            Num::Const(0.0),
                            Num::Const(fill_width),
                            Num::Const(fill_height),
                        ]),
                    ],
                    ..Default::default()
                }),
                slots: Vec::new(),
                rtl: false,
            }))
        }

        fn group(&mut self, list: &mut DisplayList, depth: u32, budget: &mut u32, opening: Vec<DisplayItem>) {
            for item in opening {
                list.push(item);
            }
            for _ in 0..1 + self.below(3) {
                self.node(list, depth + 1, budget);
            }
            list.push(DisplayItem::Restore);
        }

        fn node(&mut self, list: &mut DisplayList, depth: u32, budget: &mut u32) {
            *budget = budget.saturating_sub(1);
            let leaf = depth >= 4 || *budget == 0;
            let kind = self.below(if leaf { 6 } else { 15 });
            if kind < 6 {
                let item = self.leaf();
                list.push(item);
                return;
            }
            let opening = match kind {
                6 => vec![DisplayItem::Save],
                7 => vec![DisplayItem::SaveLayerAlpha { alpha: self.span(0.2, 0.95) }],
                8 => vec![DisplayItem::SaveLayerFilter { filters: self.filters() }],
                9 => vec![DisplayItem::SaveLayerBlend { alpha: self.span(0.3, 1.0), blend: self.blend() }],
                10 => vec![DisplayItem::Save, DisplayItem::ClipRRect { rect: self.rect(), radii: self.radii() }],
                11 => vec![DisplayItem::Save, DisplayItem::ClipRect(self.rect())],
                12 => vec![DisplayItem::Save, DisplayItem::Concat(self.matrix())],
                13 => {
                    vec![DisplayItem::SaveLayerAlpha { alpha: self.span(0.2, 0.9) }, DisplayItem::Concat(self.matrix())]
                }
                _ => vec![
                    DisplayItem::SaveLayerFilter { filters: self.filters() },
                    DisplayItem::Translate { x: self.span(-20.0, 20.0), y: self.span(-20.0, 20.0) },
                ],
            };
            self.group(list, depth, budget, opening);
        }

        fn blend(&mut self) -> LayerBlend {
            const MODES: [BlendMode; 18] = [
                BlendMode::Multiply,
                BlendMode::Screen,
                BlendMode::Overlay,
                BlendMode::Darken,
                BlendMode::Lighten,
                BlendMode::ColorDodge,
                BlendMode::ColorBurn,
                BlendMode::HardLight,
                BlendMode::SoftLight,
                BlendMode::Difference,
                BlendMode::Exclusion,
                BlendMode::Hue,
                BlendMode::Saturation,
                BlendMode::Color,
                BlendMode::Luminosity,
                BlendMode::PlusLighter,
                BlendMode::PlusDarker,
                BlendMode::Normal,
            ];
            match self.below(4) {
                0 => LayerBlend::Css(MODES[self.below(MODES.len() as u32) as usize]),
                1 => LayerBlend::DestinationIn,
                _ => LayerBlend::Css(BlendMode::Normal),
            }
        }

        fn list(&mut self) -> DisplayList {
            let background = if self.below(2) == 0 { Rgba::TRANSPARENT } else { self.color() };
            let mut list = DisplayList::new(Size::new(self.width, self.height), 1.0, background);
            let mut budget = 40 + self.below(60);
            while budget > 0 {
                self.node(&mut list, 0, &mut budget);
            }
            list
        }
    }

    #[test]
    fn rotated_blur_stays_unbounded_while_rotated_color_matrix_and_scaled_blur_bound() {
        let mut surface = surface();
        let canvas = surface.canvas();
        let content = [fill(SceneRect::new(10.0, 10.0, 20.0, 20.0)), DisplayItem::Restore];
        let blur = [LayerFilter::Blur { sigma: 4.0 }];
        let mut tint = [0.0f32; 20];
        tint[0] = 0.5;
        tint[6] = 1.0;
        tint[12] = 1.0;
        tint[18] = 1.0;
        let color = [LayerFilter::ColorMatrix(tint)];

        assert!(layer(canvas, &blur, &content).is_some());
        canvas.save();
        canvas.scale((2.0, 2.0));
        assert!(layer(canvas, &[LayerFilter::Blur { sigma: 60.0 }], &content).is_none());
        canvas.restore();

        canvas.rotate(30.0, None);
        assert!(layer(canvas, &blur, &content).is_none());
        assert!(layer(canvas, &color, &content).is_some());
    }

    #[test]
    fn anti_aliased_clip_stays_unbounded() {
        let mut surface = surface();
        let canvas = surface.canvas();
        let content = [fill(SceneRect::new(10.0, 10.0, 20.0, 20.0)), DisplayItem::Restore];
        canvas.clip_rect(SkRect::new(5.5, 5.5, 60.0, 60.0), ClipOp::Intersect, true);
        assert!(layer(canvas, &[], &content).is_none());
    }

    #[test]
    fn sliced_curved_clip_stays_unbounded_while_contained_clip_bounds() {
        let mut surface = surface();
        let canvas = surface.canvas();
        let radii = Radii::uniform(12.0);
        let sliced = [
            DisplayItem::Save,
            DisplayItem::ClipRRect { rect: SceneRect::new(10.0, 10.0, 40.0, 40.0), radii },
            fill(SceneRect::new(20.0, 20.0, 25.0, 25.0)),
            DisplayItem::Restore,
            DisplayItem::Restore,
        ];
        assert!(layer(canvas, &[], &sliced).is_none());

        let contained = [
            DisplayItem::Save,
            DisplayItem::ClipRRect { rect: SceneRect::new(10.0, 10.0, 40.0, 40.0), radii },
            fill(SceneRect::new(10.0, 10.0, 40.0, 40.0)),
            DisplayItem::Restore,
            DisplayItem::Restore,
        ];
        assert!(layer(canvas, &[], &contained).is_some());
    }

    #[test]
    fn nested_rotated_blur_expands_by_diagonal_reach() {
        let mut surface = surface();
        let canvas = surface.canvas();
        let (sin, cos) = std::f32::consts::FRAC_PI_4.sin_cos();
        let rotate = Matrix([cos, sin, 0.0, 0.0, -sin, cos, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 40.0, 40.0, 0.0, 1.0]);
        let content = [
            DisplayItem::Save,
            DisplayItem::Concat(rotate),
            DisplayItem::SaveLayerFilter { filters: vec![LayerFilter::Blur { sigma: 8.0 }] },
            fill(SceneRect::new(-1.0, -1.0, 2.0, 2.0)),
            DisplayItem::Restore,
            DisplayItem::Restore,
            DisplayItem::Restore,
        ];
        let bounds = layer(canvas, &[], &content).expect("bounded");
        let reach = 24.0 * std::f32::consts::SQRT_2;
        assert!(bounds.top <= 40.0 - reach, "{bounds:?}");
        assert!(bounds.bottom >= 40.0 + reach, "{bounds:?}");
    }

    #[test]
    fn layer_inside_expanded_spatial_filter_stays_unbounded() {
        let mut surface = surface();
        let canvas = surface.canvas();
        let mut paint = skia_safe::Paint::default();
        paint.set_image_filter(skia_safe::image_filters::blur((4.0, 4.0), None, None, None));
        canvas.rotate(25.0, None);
        canvas.save_layer(&skia_safe::canvas::SaveLayerRec::default().paint(&paint));
        let content = [fill(SceneRect::new(10.0, 10.0, 20.0, 20.0)), DisplayItem::Restore];
        assert!(layer(canvas, &[], &content).is_none());
        canvas.restore();
    }

    fn on_device_pixels(canvas: &skia_safe::Canvas, bounds: SkRect) -> bool {
        let device = canvas.local_to_device_as_3x3().map_rect(bounds).0;
        [device.left, device.top, device.right, device.bottom].iter().all(|side| (side - side.round()).abs() < 1e-3)
    }

    #[test]
    fn color_gains_and_nested_shadows_bound_on_whole_device_pixels_unless_rotated() {
        let mut surface = surface();
        let canvas = surface.canvas();
        let content = [fill(SceneRect::new(10.3, 10.6, 20.0, 20.0)), DisplayItem::Restore];
        let shadow = [LayerFilter::DropShadow { offset_x: 4.0, offset_y: 4.0, sigma: 3.0, color: Rgba::BLACK }];
        let mut gain = [0.0f32; 20];
        gain[0] = 1.4;
        gain[6] = 1.0;
        gain[12] = 1.0;
        gain[18] = 1.0;
        let nested = [
            DisplayItem::SaveLayerFilter { filters: shadow.to_vec() },
            fill(SceneRect::new(10.0, 10.0, 20.0, 20.0)),
            DisplayItem::Restore,
            DisplayItem::Restore,
        ];
        canvas.translate((0.25, 0.5));
        canvas.scale((1.5, 1.5));
        for bounds in [
            layer(canvas, &[LayerFilter::ColorMatrix(gain)], &content).expect("a color gain bounds"),
            layer(canvas, &[], &nested).expect("a nested shadow bounds"),
            layer(canvas, &[], &content).expect("a fade bounds"),
        ] {
            assert!(on_device_pixels(canvas, bounds), "{bounds:?} is off the device pixel grid");
        }
        assert!(layer(canvas, &shadow, &content).is_none(), "a drop shadow's own layer stays unbounded");
        canvas.rotate(20.0, None);
        assert!(layer(canvas, &[LayerFilter::ColorMatrix(gain)], &content).is_none());
        assert!(layer(canvas, &[], &nested).is_none());
    }

    #[test]
    fn a_nested_matte_and_blend_modes_keep_their_parent_bounded() {
        let mut surface = surface();
        let canvas = surface.canvas();
        let rect = SceneRect::new(10.0, 10.0, 20.0, 20.0);
        for blend in
            [LayerBlend::DestinationIn, LayerBlend::Css(BlendMode::Screen), LayerBlend::Css(BlendMode::PlusLighter)]
        {
            let content = [
                fill(rect),
                DisplayItem::SaveLayerBlend { alpha: 1.0, blend },
                fill(SceneRect::new(0.0, 0.0, 60.0, 60.0)),
                DisplayItem::Restore,
                DisplayItem::Restore,
            ];
            let bounds = layer(canvas, &[], &content).expect("bounded");
            assert_contains(bounds, rect);
            if blend == LayerBlend::DestinationIn {
                assert!(bounds.right < 40.0, "a matte adds nothing to its parent: {bounds:?}");
            }
        }
    }

    #[test]
    fn filtered_extent_clips_oversized_shadow_to_enclosing_clip() {
        let shadow = Shadow {
            rect: SceneRect::new(0.0, 0.0, 200.0, 100.0),
            radii: Radii::uniform(12.0),
            offset_x: 0.0,
            offset_y: 20.0,
            blur: 60.0,
            spread: 0.0,
            color: Rgba::BLACK,
            inset: false,
        };
        let content = [
            DisplayItem::Save,
            DisplayItem::ClipRect(SceneRect::new(10.0, 10.0, 180.0, 80.0)),
            DisplayItem::BoxShadow(shadow),
            fill(SceneRect::new(0.0, 0.0, 200.0, 100.0)),
            DisplayItem::Restore,
        ];
        let filters = [LayerFilter::DropShadow { offset_x: 0.0, offset_y: 10.0, sigma: 8.0, color: Rgba::BLACK }];
        let extent = super::filtered_extent(&filters, &content, (1.0, 1.0)).expect("extent");
        let width = extent[2] - extent[0];
        let height = extent[3] - extent[1];
        assert!(width < 280.0 && height < 180.0, "expected clipped extent, got {extent:?} ({width}x{height})");
    }

    #[test]
    fn bounded_layers_paint_the_same_pixels_as_unbounded_ones() {
        for (width, height) in SIZES {
            for seed in SEEDS {
                let mut bounded = Painter::new();
                let mut unbounded = Painter::new();
                unbounded.set_bounded_layers(false);
                let mut random = Random { state: seed, width: width as f32, height: height as f32 };
                for tree in 0..TREES {
                    let list = random.list();
                    let mut with = vec![0u8; (width * height * 4) as usize];
                    let mut without = vec![0u8; with.len()];
                    // why: Skia unpremul readback amplifies 1-LSB premul rounding by 255 / alpha at low alpha.
                    bounded.paint_premultiplied(&list, &mut with).expect("the bounded list paints");
                    unbounded.paint_premultiplied(&list, &mut without).expect("the unbounded list paints");
                    let off = with.iter().zip(&without).filter(|(a, b)| a.abs_diff(**b) > ROUNDING).count();
                    assert_eq!(off, 0, "{width}x{height}, seed {seed:#x}, tree {tree}: {off} bytes differ");
                }
            }
        }
    }
}
