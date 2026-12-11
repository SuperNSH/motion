use nsh_core::BlendMode;
use nsh_scene::{
    DisplayItem,
    display::{
        Affine, BorderStroke, ClipSegment, ClipShape, LayerBlend, LayerFilter, Point, Rect as SceneRect, Shadow,
    },
};
use skia_safe::{Canvas, Rect as SkRect};

const EDGE: f32 = 2.0;
const SIGMA_REACH: f32 = 3.0;
const MAX_BLUR_DEVICE_SIGMA: f32 = 100.0;
const MARGIN: f32 = 1.0;
const EMPTY: Span = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];

type Span = [f32; 4];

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
        (matrix.persp_x() == 0.0 && matrix.persp_y() == 0.0).then(|| Self {
            a: matrix.scale_x(),
            b: matrix.skew_y(),
            c: matrix.skew_x(),
            d: matrix.scale_y(),
            e: matrix.translate_x(),
            f: matrix.translate_y(),
        })
    }

    fn is_translation(self) -> bool {
        self.a == 1.0 && self.b == 0.0 && self.c == 0.0 && self.d == 1.0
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

    fn scale(self) -> f32 {
        (self.a * self.a + self.b * self.b + self.c * self.c + self.d * self.d).sqrt()
    }
}

fn include(span: Span, x: f32, y: f32) -> Span {
    [span[0].min(x), span[1].min(y), span[2].max(x), span[3].max(y)]
}

fn join(a: Span, b: Span) -> Span {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

fn grow(span: Span, by: f32) -> Span {
    [span[0] - by, span[1] - by, span[2] + by, span[3] + by]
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

fn blur_reach(sigma: f32, scale: f32) -> Option<f32> {
    let device = sigma * scale;
    (sigma.is_finite() && device <= MAX_BLUR_DEVICE_SIGMA).then(|| device.max(0.0) * SIGMA_REACH + 1.0)
}

fn filter_reach(filters: &[LayerFilter], scale: f32) -> Option<f32> {
    let mut reach = 0.0;
    for filter in filters {
        reach += match *filter {
            LayerFilter::Blur { sigma } => blur_reach(sigma, scale)?,
            LayerFilter::DropShadow { offset_x, offset_y, sigma, .. } => {
                (offset_x.abs() + offset_y.abs()) * scale + blur_reach(sigma, scale)?
            }
            LayerFilter::ColorMatrix(matrix) => {
                if [matrix[4], matrix[9], matrix[14], matrix[19]].iter().any(|offset| *offset != 0.0) {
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

fn restore_of(items: &[DisplayItem]) -> Option<usize> {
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

fn clip_at_origin(canvas: &Canvas) -> bool {
    canvas.device_clip_bounds().is_some_and(|clip| clip.left == 0 && clip.top == 0)
}

struct Walk {
    map: Option<Map>,
    frames: Vec<Frame>,
    root: Span,
}

struct Frame {
    saved: Option<Map>,
    layer: Option<Layer>,
}

struct Layer {
    bounds: Span,
    reach: f32,
}

impl Walk {
    fn new(map: Map) -> Self {
        Self { map: Some(map), frames: Vec::new(), root: EMPTY }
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
            DisplayItem::ClipRect(_) | DisplayItem::ClipRRect { .. } | DisplayItem::ClipPath { .. } => {}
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
                let scale = self.map?.scale().max(1.0);
                self.open(filter_reach(filters, scale)?)?;
            }
            DisplayItem::SaveLayerBlend { alpha, blend } => {
                if !alpha.is_finite() || *blend != LayerBlend::Css(BlendMode::Normal) {
                    return None;
                }
                self.open(0.0)?;
            }
            DisplayItem::BackdropFilter { .. }
            | DisplayItem::ShaderBackdrop { .. }
            | DisplayItem::ShaderFill { .. }
            | DisplayItem::SaveLayerShader { .. }
            | DisplayItem::RestoreLayer
            | DisplayItem::Text(_) => return None,
            DisplayItem::FillRect { rect, .. } | DisplayItem::FillRRect { rect, .. } => {
                self.draw(span_of(*rect))?;
            }
            DisplayItem::StrokeRRect { rect, stroke, .. } => self.draw_by(span_of(*rect), stroke_reach(stroke))?,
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

    fn draw(&mut self, local: Span) -> Option<()> {
        self.draw_by(local, 0.0)
    }

    fn draw_by(&mut self, local: Span, by: f32) -> Option<()> {
        let device = grow(mapped(self.map?, local), EDGE + by);
        if !device.iter().all(|value| value.is_finite()) {
            return None;
        }
        self.add(device);
        Some(())
    }

    fn shadow(&mut self, shadow: &Shadow) -> Option<()> {
        if shadow.inset {
            return None;
        }
        let rect = span_of(shadow.rect);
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

    fn add(&mut self, device: Span) {
        match self.frames.iter_mut().rev().find_map(|frame| frame.layer.as_mut()) {
            Some(layer) => layer.bounds = join(layer.bounds, device),
            None => self.root = join(self.root, device),
        }
    }

    fn save(&mut self) {
        self.frames.push(Frame { saved: self.map, layer: None });
    }

    fn open(&mut self, reach: f32) -> Option<()> {
        if !reach.is_finite() {
            return None;
        }
        self.frames.push(Frame { saved: self.map, layer: Some(Layer { bounds: EMPTY, reach }) });
        Some(())
    }

    fn close(&mut self) -> Option<()> {
        let frame = self.frames.pop()?;
        self.map = frame.saved;
        if let Some(layer) = frame.layer
            && !is_empty(layer.bounds)
        {
            self.add(grow(layer.bounds, layer.reach));
        }
        Some(())
    }
}

pub(crate) fn layer(canvas: &Canvas, filters: &[LayerFilter], content: &[DisplayItem]) -> Option<SkRect> {
    let root = Map::from_canvas(&canvas.local_to_device_as_3x3())?;
    if !root.is_translation() || !clip_at_origin(canvas) {
        return None;
    }
    if filter_reach(filters, 1.0)? > 0.0 {
        return None;
    }
    let end = restore_of(content)?;
    let mut walk = Walk::new(root);
    for item in &content[..end] {
        walk.item(item)?;
    }
    if !walk.frames.is_empty() || is_empty(walk.root) {
        return None;
    }
    let right = walk.root[2] + MARGIN;
    let bottom = walk.root[3] + MARGIN;
    if !(right > 0.0 && bottom > 0.0 && right.is_finite() && bottom.is_finite()) {
        return None;
    }
    Some(SkRect::new(-root.e, -root.f, right - root.e, bottom - root.f))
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
        assert_eq!((bounds.left, bounds.top), (0.0, 0.0), "{bounds:?}");
        assert!(bounds.right < 40.0 && bounds.bottom < 40.0, "{bounds:?}");
    }

    #[test]
    fn a_blur_layer_stays_unbounded() {
        let mut surface = surface();
        let rect = SceneRect::new(10.0, 10.0, 20.0, 20.0);
        let filters = [LayerFilter::Blur { sigma: 4.0 }];
        assert!(layer(surface.canvas(), &filters, &[fill(rect), DisplayItem::Restore]).is_none());
    }

    #[test]
    fn a_translated_fade_is_bounded_from_the_canvas_origin() {
        let mut surface = surface();
        let canvas = surface.canvas();
        canvas.translate((20.0, 10.0));
        let rect = SceneRect::new(10.0, 10.0, 20.0, 20.0);
        let bounds = layer(canvas, &[], &[fill(rect), DisplayItem::Restore]).expect("bounded");
        assert_eq!((bounds.left, bounds.top), (-20.0, -10.0), "{bounds:?}");
        assert!(bounds.right + 20.0 >= 50.0 && bounds.bottom + 10.0 >= 40.0, "{bounds:?}");
    }

    #[test]
    fn a_layer_scaled_or_clipped_away_from_the_origin_stays_unbounded() {
        let mut surface = surface();
        let canvas = surface.canvas();
        let rect = SceneRect::new(10.0, 10.0, 20.0, 20.0);
        let content = [fill(rect), DisplayItem::Restore];
        canvas.scale((2.0, 2.0));
        assert!(layer(canvas, &[], &content).is_none());
        canvas.reset_matrix();
        canvas.clip_rect(SkRect::new(5.0, 5.0, 60.0, 60.0), ClipOp::Intersect, true);
        assert!(layer(canvas, &[], &content).is_none());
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
                rgba: Arc::new(vec![0, 0, 0, 255]),
                premultiplied: false,
            })),
        };
        assert!(layer(surface.canvas(), &[], &[DisplayItem::Image(image), DisplayItem::Restore]).is_none());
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
        assert!(bounds.left <= 6.0 && bounds.bottom >= 74.0, "{bounds:?}");
    }

    #[test]
    fn backdrops_text_free_shaders_and_mixing_stay_unbounded() {
        let mut surface = surface();
        let canvas = surface.canvas();
        let backdrop = DisplayItem::BackdropFilter { filters: Vec::new(), alpha: 1.0 };
        assert!(layer(canvas, &[], &[backdrop, DisplayItem::Restore]).is_none());
        let mix = DisplayItem::SaveLayerBlend { alpha: 1.0, blend: LayerBlend::DestinationIn };
        assert!(
            layer(
                canvas,
                &[],
                &[mix, fill(SceneRect::new(0.0, 0.0, 9.0, 9.0)), DisplayItem::Restore, DisplayItem::Restore]
            )
            .is_none()
        );
        let multiply = DisplayItem::SaveLayerBlend { alpha: 1.0, blend: LayerBlend::Css(BlendMode::Multiply) };
        assert!(layer(canvas, &[], &[multiply, DisplayItem::Restore]).is_none());
        let mut offset = [0.0f32; 20];
        offset[0] = 1.0;
        offset[6] = 1.0;
        offset[12] = 1.0;
        offset[18] = 1.0;
        offset[19] = 0.5;
        let lifted = [LayerFilter::ColorMatrix(offset)];
        assert!(layer(canvas, &lifted, &[fill(SceneRect::new(0.0, 0.0, 9.0, 9.0)), DisplayItem::Restore]).is_none());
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
                pixels: Some(Arc::new(Pixels { width, height, rgba: Arc::new(rgba), premultiplied: false })),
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
                4 => DisplayItem::Image(self.image()),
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
            DisplayItem::Image(ImageItem {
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
            })
        }

        fn canvas(&mut self) -> DisplayItem {
            let fill = CanvasPaint::Color(Color::rgba(
                self.below(256) as u8,
                self.below(256) as u8,
                self.below(256) as u8,
                255,
            ));
            let (fill_width, fill_height) = (self.span(4.0, 60.0), self.span(4.0, 48.0));
            DisplayItem::Canvas(CanvasItem {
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
            })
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
            match self.below(4) {
                0 => LayerBlend::Css(BlendMode::Multiply),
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
                    bounded.paint(&list, &mut with).expect("the bounded list paints");
                    unbounded.paint(&list, &mut without).expect("the unbounded list paints");
                    assert!(
                        with == without,
                        "{width}x{height}, seed {seed:#x}, tree {tree}: bounded layers changed the pixels"
                    );
                }
            }
        }
    }
}
