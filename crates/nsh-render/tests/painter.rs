use std::{path::PathBuf, sync::Arc};

use nsh_core::{
    AttributedText, Color, FontFamily, ResolvedTextStyle, TextAlign, TextBackground, TextEngine, TextSpan,
    geometry::{Points, Size, px},
};
use nsh_media::{Frame, FrameSize, write_png};
use nsh_render::{FontRegistry, Painter, RenderError, SkiaTextEngine, SkiaTextLayout, code};
use nsh_scene::{
    DisplayItem, DisplayList,
    display::{
        AxisPosition, BorderStroke, ClipSegment, ClipShape, ConicGradient, GradientStop, ImageFit, ImageItem,
        LayerBlend, LayerFilter, LinearGradient, Paint, Pixels, Point, RadialGradient, Radii, Rect, Rgba, Shadow,
        Size as ListSize, TextItem,
    },
};
use skia_safe::{Color as SkColor, EncodedImageFormat};

const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;

fn utf16_len(text: &str) -> u32 {
    text.chars().map(|c| c.len_utf16() as u32).sum()
}

fn magenta_png() -> Vec<u8> {
    let mut surface = skia_safe::surfaces::raster_n32_premul((8, 8)).unwrap();
    surface.canvas().clear(SkColor::MAGENTA);
    surface.image_snapshot().encode(None, EncodedImageFormat::PNG, 100).expect("encode png").as_bytes().to_vec()
}

fn text_item(origin: Point) -> TextItem {
    let content = "Hello, motion";
    let style = ResolvedTextStyle { font_size: px(28.0), color: Color::rgba(255, 255, 255, 255), ..Default::default() };
    let text = AttributedText {
        text: content.to_owned(),
        spans: vec![TextSpan { start: 0, end: utf16_len(content), style }],
        ..Default::default()
    };
    let engine = SkiaTextEngine::new();
    let prepared = engine.prepare(&text);
    let size = Size::new(px(200.0), px(60.0));
    let layout = engine.layout(&prepared, size);
    TextItem {
        origin,
        size: ListSize::new(size.width.0, size.height.0),
        scale: 1.0,
        layout,
        text: Arc::new(text),
        color: None,
        opacity: 1.0,
        center_y: false,
    }
}

/// How a test text block is laid out.
#[derive(Clone, Copy)]
struct Layout {
    align: TextAlign,
    no_wrap: bool,
    rtl: bool,
}

impl Layout {
    fn plain() -> Self {
        Self { align: TextAlign::Auto, no_wrap: false, rtl: false }
    }

    fn nowrap(align: TextAlign) -> Self {
        Self { align, no_wrap: true, rtl: false }
    }

    fn rtl(mut self) -> Self {
        self.rtl = true;
        self
    }
}

fn text_item_in(content: &str, font_size: f32, layout: Layout, width: f32, height: f32) -> TextItem {
    let style =
        ResolvedTextStyle { font_size: px(font_size), color: Color::rgba(255, 255, 255, 255), ..Default::default() };
    let text = AttributedText {
        text: content.to_owned(),
        spans: vec![TextSpan { start: 0, end: utf16_len(content), style }],
        align: layout.align,
        no_wrap: layout.no_wrap,
        rtl: layout.rtl,
        ..Default::default()
    };
    let engine = SkiaTextEngine::new();
    let prepared = engine.prepare(&text);
    let layout = engine.layout(&prepared, Size::new(px(width), px(height)));
    TextItem {
        origin: Point::new(0.0, 0.0),
        size: ListSize::new(width, height),
        scale: 1.0,
        layout,
        text: Arc::new(text),
        color: None,
        opacity: 1.0,
        center_y: false,
    }
}

fn image_item(key: &str, rect: Rect) -> ImageItem {
    ImageItem {
        rect,
        radii: Radii::default(),
        key: Arc::from(key),
        data: None,
        fit: ImageFit::Stretch,
        natural_size: None,
        position_x: AxisPosition::CENTER,
        position_y: AxisPosition::CENTER,
        opacity: 1.0,
        tint: None,
        blur: 0.0,
        pixels: None,
    }
}

fn paint_any(list: &DisplayList) -> Vec<u8> {
    let width = list.size().width.round().max(1.0) as usize;
    let height = list.size().height.round().max(1.0) as usize;
    let mut frame = vec![0; width * height * 4];
    let mut painter = Painter::new();
    painter.paint(list, &mut frame).expect("paint");
    frame
}

fn is_ink(pixel: [u8; 4]) -> bool {
    pixel[0] > 100 || pixel[1] > 100 || pixel[2] > 100
}

fn ink_bounds(frame: &[u8], width: u32, x0: u32, y0: u32, x1: u32, y1: u32) -> (f32, f32) {
    let (mut min, mut max) = (f32::MAX, f32::MIN);
    for y in y0..y1 {
        for x in x0..x1 {
            if is_ink(pixel_at(frame, width, x, y)) {
                min = min.min(x as f32);
                max = max.max(x as f32);
            }
        }
    }
    assert!(min < f32::MAX, "no ink in {x0}..{x1}x{y0}..{y1}");
    (min, max)
}

fn ink_bottom(frame: &[u8], width: u32, height: u32) -> f32 {
    let mut bottom = -1.0;
    for y in 0..height {
        for x in 0..width {
            if is_ink(pixel_at(frame, width, x, y)) {
                bottom = y as f32;
                break;
            }
        }
    }
    assert!(bottom >= 0.0, "no ink");
    bottom
}

fn sample_list() -> DisplayList {
    let mut list = DisplayList::new(ListSize::new(WIDTH as f32, HEIGHT as f32), 1.0, Rgba::new(18, 18, 22, 255));
    list.push(DisplayItem::FillRect {
        rect: Rect::new(10.0, 10.0, 40.0, 30.0),
        paint: Paint::solid(Rgba::new(255, 0, 0, 255)),
    });
    list.push(DisplayItem::FillRRect {
        rect: Rect::new(60.0, 10.0, 60.0, 30.0),
        radii: Radii::uniform(8.0),
        paint: Paint::solid(Rgba::new(0, 220, 80, 255)),
    });
    list.push(DisplayItem::StrokeRRect {
        rect: Rect::new(60.0, 10.0, 60.0, 30.0),
        radii: Radii::uniform(8.0),
        stroke: BorderStroke::uniform(4.0, Rgba::WHITE),
    });
    list.push(DisplayItem::FillRect {
        rect: Rect::new(130.0, 10.0, 60.0, 30.0),
        paint: Paint::Linear(LinearGradient {
            start: Point::new(130.0, 10.0),
            end: Point::new(190.0, 40.0),
            stops: vec![
                GradientStop::new(0.0, Rgba::new(255, 0, 0, 255)),
                GradientStop::new(1.0, Rgba::new(0, 0, 255, 255)),
            ],
            repeat: None,
        }),
    });
    list.push(DisplayItem::BoxShadow(Shadow {
        rect: Rect::new(10.0, 60.0, 40.0, 30.0),
        radii: Radii::uniform(6.0),
        offset_x: 0.0,
        offset_y: 6.0,
        blur: 12.0,
        spread: 0.0,
        color: Rgba::new(0, 0, 0, 160),
        inset: false,
    }));
    list.push(DisplayItem::FillRRect {
        rect: Rect::new(10.0, 60.0, 40.0, 30.0),
        radii: Radii::uniform(6.0),
        paint: Paint::solid(Rgba::new(240, 240, 245, 255)),
    });
    list.push(DisplayItem::SaveLayerAlpha { alpha: 0.5 });
    list.push(DisplayItem::FillRect { rect: Rect::new(60.0, 60.0, 40.0, 30.0), paint: Paint::solid(Rgba::WHITE) });
    list.push(DisplayItem::Restore);
    list.push(DisplayItem::Text(text_item(Point::new(10.0, 110.0))));
    list.push(DisplayItem::Image(ImageItem {
        rect: Rect::new(200.0, 100.0, 80.0, 80.0),
        radii: Radii::uniform(8.0),
        key: Arc::from("memory://magenta"),
        data: Some(Arc::from(magenta_png())),
        fit: ImageFit::Cover,
        natural_size: None,
        position_x: AxisPosition::CENTER,
        position_y: AxisPosition::CENTER,
        opacity: 1.0,
        tint: None,
        blur: 0.0,
        pixels: None,
    }));
    list
}

fn paint(list: &DisplayList) -> Vec<u8> {
    let mut painter = Painter::new();
    assert!(painter.preload(list).is_empty());
    let mut out = vec![0; WIDTH as usize * HEIGHT as usize * 4];
    painter.paint(list, &mut out).expect("paint");
    assert_eq!(painter.skipped(), 0);
    out
}

fn pixel(frame: &[u8], x: u32, y: u32) -> [u8; 4] {
    let index = ((y * WIDTH + x) * 4) as usize;
    [frame[index], frame[index + 1], frame[index + 2], frame[index + 3]]
}

fn assert_near(actual: [u8; 4], expected: [u8; 4], tolerance: i32) {
    for (a, e) in actual.iter().zip(expected.iter()) {
        assert!(
            (i32::from(*a) - i32::from(*e)).abs() <= tolerance,
            "pixel {actual:?} is not within {tolerance} of {expected:?}"
        );
    }
}

#[test]
fn paints_expected_pixels() {
    let list = sample_list();
    let frame = paint(&list);

    assert_eq!(pixel(&frame, 5, 5), [18, 18, 22, 255], "background");
    assert_eq!(pixel(&frame, 20, 20), [255, 0, 0, 255], "solid red fill");
    assert_eq!(pixel(&frame, 90, 25), [0, 220, 80, 255], "rounded fill interior");
    assert_eq!(pixel(&frame, 62, 25), [255, 255, 255, 255], "4px white border");
    let left = pixel(&frame, 136, 25);
    let right = pixel(&frame, 184, 25);
    assert!(left[0] > 110 && left[0] > left[2], "gradient start {left:?}");
    assert!(right[2] > 110 && right[2] > right[0], "gradient end {right:?}");
    let shadow = pixel(&frame, 30, 93);
    assert!(shadow[0] < 18 && shadow[3] == 255, "shadow darkens {shadow:?}");
    assert_near(pixel(&frame, 70, 70), [136, 136, 139, 255], 3);
    let mut brightest = 0;
    for x in 10..210 {
        for y in 110..170 {
            brightest = brightest.max(pixel(&frame, x, y)[0]);
        }
    }
    assert!(brightest > 200, "text drew a bright glyph (max {brightest})");
    assert_eq!(pixel(&frame, 240, 140), [255, 0, 255, 255], "image center");
    assert_eq!(pixel(&frame, 210, 110), [255, 0, 255, 255], "image inside rounded clip");
}

#[test]
fn two_painters_on_two_threads_are_bit_identical() {
    let list = sample_list();
    let first_list = list.clone();
    let second_list = list;
    let first = std::thread::spawn(move || paint(&first_list)).join().unwrap();
    let second = std::thread::spawn(move || paint(&second_list)).join().unwrap();
    assert_eq!(first, second);
}

#[test]
fn repainting_the_same_painter_is_bit_identical() {
    let list = sample_list();
    let mut painter = Painter::new();
    let mut first = vec![0; WIDTH as usize * HEIGHT as usize * 4];
    let mut second = vec![0; WIDTH as usize * HEIGHT as usize * 4];
    painter.paint(&list, &mut first).unwrap();
    painter.paint(&list, &mut second).unwrap();
    assert_eq!(first, second);
}

#[test]
fn preload_reports_undecodable_images() {
    let mut list = sample_list();
    list.push(DisplayItem::Image(ImageItem {
        rect: Rect::new(0.0, 0.0, 10.0, 10.0),
        radii: Radii::default(),
        key: Arc::from("memory://broken"),
        data: Some(Arc::from(&b"not a png"[..])),
        fit: ImageFit::Stretch,
        natural_size: None,
        position_x: AxisPosition::CENTER,
        position_y: AxisPosition::CENTER,
        opacity: 1.0,
        tint: None,
        blur: 0.0,
        pixels: None,
    }));
    let mut painter = Painter::new();
    let errors = painter.preload(&list);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code(), code::IMAGE_DECODE);
    let mut out = vec![0; WIDTH as usize * HEIGHT as usize * 4];
    painter.paint(&list, &mut out).unwrap();
    assert_eq!(painter.skipped(), 1);
}

/// Writes `rgba` as `name` into the directory `$NSH_RENDER_EVIDENCE` names, for the rendered evidence in the docs.
/// A test run without the variable writes nothing, so the source tree stays as it was.
fn write_evidence(name: &str, width: u32, height: u32, rgba: Vec<u8>) {
    let Some(dir) = std::env::var_os("NSH_RENDER_EVIDENCE") else {
        return;
    };
    let dir = PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let frame = Frame::new(FrameSize::new(width, height), rgba).unwrap();
    write_png(&path, &frame).unwrap();
    println!("wrote {}", path.display());
}

/// Each channel of `actual` is within `tolerance` of `expected`.
fn assert_close(actual: [u8; 4], expected: [u8; 4], tolerance: i32, what: &str) {
    for (a, e) in actual.iter().zip(expected) {
        assert!((i32::from(*a) - i32::from(e)).abs() <= tolerance, "{what}: {actual:?} is not {expected:?}");
    }
}

#[test]
fn writes_the_evidence_still() {
    let frame = paint(&sample_list());
    // The red box is solid, and the corner is the list's background.
    assert_eq!(pixel_at(&frame, WIDTH, 20, 20), [255, 0, 0, 255], "the red box");
    assert_eq!(pixel_at(&frame, WIDTH, 5, 5), [18, 18, 22, 255], "the background");
    write_evidence("render-basic.png", WIDTH, HEIGHT, frame);
}

#[test]
fn text_layout_payload_is_our_own() {
    let item = text_item(Point::new(0.0, 0.0));
    assert!(item.layout.downcast::<SkiaTextLayout>().is_some());
}

fn pixel_at(frame: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let index = ((y * width + x) * 4) as usize;
    [frame[index], frame[index + 1], frame[index + 2], frame[index + 3]]
}

#[test]
fn text_color_override_and_opacity() {
    let mut overridden = text_item(Point::new(10.0, 10.0));
    overridden.color = Some(Rgba::new(255, 0, 0, 255));
    let mut list = DisplayList::new(ListSize::new(200.0, 60.0), 1.0, Rgba::BLACK);
    list.push(DisplayItem::Text(overridden));
    let mut frame = vec![0; 200 * 60 * 4];
    let mut painter = Painter::new();
    painter.paint(&list, &mut frame).unwrap();
    let mut reddest = [0u8; 4];
    for y in 0..60 {
        for x in 0..200 {
            let pixel = pixel_at(&frame, 200, x, y);
            if pixel[0] > reddest[0] {
                reddest = pixel;
            }
        }
    }
    assert!(reddest[0] > 180 && reddest[1] < 80, "override is red: {reddest:?}");

    let mut full = text_item(Point::new(10.0, 10.0));
    full.color = None;
    let mut half = full.clone();
    half.opacity = 0.5;
    let mut full_list = DisplayList::new(ListSize::new(200.0, 60.0), 1.0, Rgba::BLACK);
    full_list.push(DisplayItem::Text(full));
    let mut half_list = DisplayList::new(ListSize::new(200.0, 60.0), 1.0, Rgba::BLACK);
    half_list.push(DisplayItem::Text(half));
    let mut full_frame = vec![0; 200 * 60 * 4];
    let mut half_frame = vec![0; 200 * 60 * 4];
    painter.paint(&full_list, &mut full_frame).unwrap();
    painter.paint(&half_list, &mut half_frame).unwrap();
    let brightest = |frame: &[u8]| {
        (0..60)
            .flat_map(|y| (0..200).map(move |x| (x, y)))
            .map(|(x, y)| pixel_at(frame, 200, x, y)[0])
            .max()
            .unwrap_or(0)
    };
    let full_max = brightest(&full_frame);
    let half_max = brightest(&half_frame);
    assert!(full_max > 200, "full text is bright ({full_max})");
    assert!(half_max < full_max - 60, "half opacity dims text ({half_max} vs {full_max})");
}

#[test]
fn image_contain_letterboxes_and_tint_recolors() {
    let mut list = DisplayList::new(ListSize::new(120.0, 80.0), 1.0, Rgba::BLACK);
    list.push(DisplayItem::Image(ImageItem {
        rect: Rect::new(10.0, 10.0, 80.0, 40.0),
        radii: Radii::default(),
        key: Arc::from("memory://magenta-square"),
        data: Some(Arc::from(magenta_png())),
        fit: ImageFit::Contain,
        natural_size: None,
        position_x: AxisPosition::CENTER,
        position_y: AxisPosition::CENTER,
        opacity: 1.0,
        tint: Some(Rgba::new(255, 0, 0, 255)),
        blur: 0.0,
        pixels: None,
    }));
    let mut frame = vec![0; 120 * 80 * 4];
    let mut painter = Painter::new();
    painter.preload(&list);
    painter.paint(&list, &mut frame).unwrap();
    // Contain fits the 8x8 square to 40x40 and centers it: x 30..70, y 10..50.
    assert_eq!(pixel_at(&frame, 120, 50, 30), [255, 0, 0, 255], "tinted contained image centre");
    assert_eq!(pixel_at(&frame, 120, 15, 30), [0, 0, 0, 255], "letterboxed corner stays background");
}

#[test]
fn radial_gradient_paints_its_center_and_edge() {
    let mut list = DisplayList::new(ListSize::new(400.0, 240.0), 1.0, Rgba::BLACK);
    list.push(DisplayItem::FillRect {
        rect: Rect::new(20.0, 20.0, 160.0, 120.0),
        paint: Paint::Radial(RadialGradient {
            center: Point::new(100.0, 80.0),
            radius_x: 60.0,
            radius_y: 40.0,
            stops: vec![
                GradientStop::new(0.0, Rgba::new(255, 0, 0, 255)),
                GradientStop::new(1.0, Rgba::new(0, 0, 255, 255)),
            ],
            repeat: None,
        }),
    });
    let mut frame = vec![0; 400 * 240 * 4];
    let mut painter = Painter::new();
    painter.paint(&list, &mut frame).unwrap();
    let centre = pixel_at(&frame, 400, 100, 80);
    assert!(centre[0] > 200 && centre[2] < 80, "centre is the first stop: {centre:?}");
    let middle = pixel_at(&frame, 400, 130, 80);
    assert!(middle[0] > 60 && middle[2] > 60, "halfway is a blend: {middle:?}");
    let edge = pixel_at(&frame, 400, 155, 80);
    assert!(edge[2] > 180 && edge[0] < 80, "the far edge is the last stop: {edge:?}");
    let outside = pixel_at(&frame, 400, 30, 80);
    assert!(outside[2] > 200 && outside[0] < 40, "outside the ellipse clamps to the last stop: {outside:?}");
}

#[test]
fn conic_gradient_paints_a_full_turn() {
    let mut list = DisplayList::new(ListSize::new(400.0, 240.0), 1.0, Rgba::BLACK);
    list.push(DisplayItem::FillRect {
        rect: Rect::new(0.0, 0.0, 400.0, 240.0),
        paint: Paint::Conic(ConicGradient {
            center: Point::new(200.0, 120.0),
            start_angle: 0.0,
            stops: vec![
                GradientStop::new(0.0, Rgba::new(255, 0, 0, 255)),
                GradientStop::new(1.0, Rgba::new(0, 0, 255, 255)),
            ],
            repeat: None,
        }),
    });
    let mut frame = vec![0; 400 * 240 * 4];
    let mut painter = Painter::new();
    painter.paint(&list, &mut frame).unwrap();
    let right = pixel_at(&frame, 400, 280, 120);
    assert!(right[0] > 150 && right[2] < 110, "a quarter turn is 25 %: {right:?}");
    let down = pixel_at(&frame, 400, 200, 200);
    assert!(down[0] > 100 && down[0] < 160 && down[2] > 100 && down[2] < 160, "half a turn: {down:?}");
    let left = pixel_at(&frame, 400, 120, 120);
    assert!(left[2] > 150 && left[0] < 110, "three quarters: {left:?}");
}

#[test]
fn nowrap_center_and_rtl_text_stay_inside_the_item() {
    let mut list = DisplayList::new(ListSize::new(400.0, 240.0), 1.0, Rgba::BLACK);
    let mut centred = text_item_in("CENTER", 24.0, Layout::nowrap(TextAlign::Center), 300.0, 60.0);
    centred.origin = Point::new(20.0, 40.0);
    list.push(DisplayItem::Text(centred));
    let mut rtl = text_item_in("RTLLEFT", 24.0, Layout::nowrap(TextAlign::Auto).rtl(), 300.0, 60.0);
    rtl.origin = Point::new(20.0, 140.0);
    list.push(DisplayItem::Text(rtl));
    let frame = paint_any(&list);
    let (centred_min, centred_max) = ink_bounds(&frame, 400, 0, 40, 400, 100);
    assert!(centred_min >= 20.0 && centred_max <= 320.0, "centred ink {centred_min}..{centred_max}");
    let centred_middle = (centred_min + centred_max) / 2.0;
    assert!((centred_middle - 170.0).abs() < 12.0, "centred ink is centred ({centred_middle})");
    let (rtl_min, rtl_max) = ink_bounds(&frame, 400, 0, 140, 400, 200);
    assert!(rtl_min >= 20.0 && rtl_max <= 320.0, "rtl ink {rtl_min}..{rtl_max}");
    let rtl_middle = (rtl_min + rtl_max) / 2.0;
    assert!(rtl_middle > 170.0, "rtl ink sits to the right ({rtl_middle})");
}

#[test]
fn text_opacity_layer_does_not_clip_overflowing_glyphs() {
    let content = "M\nM\nM\nM\nM\nM\nM\nM\nM\nM";
    let mut full = text_item_in(content, 24.0, Layout::plain(), 120.0, 40.0);
    full.origin = Point::new(10.0, 10.0);
    let mut half = full.clone();
    half.opacity = 0.5;
    let mut full_list = DisplayList::new(ListSize::new(200.0, 240.0), 1.0, Rgba::BLACK);
    full_list.push(DisplayItem::Text(full));
    let mut half_list = DisplayList::new(ListSize::new(200.0, 240.0), 1.0, Rgba::BLACK);
    half_list.push(DisplayItem::Text(half));
    let full_frame = paint_any(&full_list);
    let half_frame = paint_any(&half_list);
    let full_bottom = ink_bottom(&full_frame, 200, 240);
    let half_bottom = ink_bottom(&half_frame, 200, 240);
    assert!(full_bottom >= 150.0, "the ten lines overflow the 40 pt box ({full_bottom})");
    assert!(half_bottom + 4.0 >= full_bottom, "half opacity keeps the overflow ({half_bottom} vs {full_bottom})");
}

#[test]
fn transparent_fills_and_closed_gradients_are_not_skipped() {
    let mut list = DisplayList::new(ListSize::new(80.0, 80.0), 1.0, Rgba::new(10, 20, 30, 255));
    list.push(DisplayItem::FillRect { rect: Rect::new(0.0, 0.0, 80.0, 80.0), paint: Paint::solid(Rgba::TRANSPARENT) });
    list.push(DisplayItem::FillRRect {
        rect: Rect::new(0.0, 0.0, 60.0, 60.0),
        radii: Radii::uniform(8.0),
        paint: Paint::solid(Rgba::TRANSPARENT),
    });
    list.push(DisplayItem::FillRect {
        rect: Rect::new(20.0, 20.0, 40.0, 40.0),
        paint: Paint::Linear(LinearGradient {
            start: Point::new(40.0, 40.0),
            end: Point::new(40.0, 40.0),
            stops: vec![GradientStop::new(0.0, Rgba::new(255, 0, 0, 255)), GradientStop::new(1.0, Rgba::TRANSPARENT)],
            repeat: None,
        }),
    });
    let mut frame = vec![0; 80 * 80 * 4];
    let mut painter = Painter::new();
    painter.paint(&list, &mut frame).unwrap();
    assert_eq!(painter.skipped(), 0, "harmless no-ops are not skips");
    assert_eq!(pixel_at(&frame, 80, 40, 40), [10, 20, 30, 255], "nothing painted");
}

#[test]
fn frame_too_large_is_a_frame_size_error_not_an_overflow() {
    let list = DisplayList::new(ListSize::new(100_000.0, 100_000.0), 1.0, Rgba::BLACK);
    let mut painter = Painter::new();
    let mut frame = Vec::new();
    let error = painter.paint(&list, &mut frame).unwrap_err();
    assert_eq!(error.code(), code::FRAME_SIZE);
    assert_eq!(error, RenderError::FrameSize { expected: 40_000_000_000, actual: 0 });
}

#[test]
fn images_load_from_the_asset_root_and_file_uris() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("p1-c-assets");
    let images = root.join("images");
    std::fs::create_dir_all(&images).unwrap();
    std::fs::write(images.join("dot.png"), magenta_png()).unwrap();

    let mut painter = Painter::new();
    let mut asset_list = DisplayList::new(ListSize::new(40.0, 40.0), 1.0, Rgba::BLACK);
    asset_list.push(DisplayItem::Image(image_item("asset:/images/dot.png", Rect::new(0.0, 0.0, 40.0, 40.0))));
    let mut without_root = Painter::new();
    let errors = without_root.preload(&asset_list);
    assert_eq!(errors.len(), 1);
    assert!(
        matches!(&errors[0], RenderError::ImageDecode { message, .. } if message.contains("set_asset_root")),
        "a missing root names the fix: {errors:?}"
    );
    painter.set_asset_root(Some(root.clone()));
    assert!(painter.preload(&asset_list).is_empty());
    let mut frame = vec![0; 40 * 40 * 4];
    painter.paint(&asset_list, &mut frame).unwrap();
    assert_eq!(pixel_at(&frame, 40, 20, 20), [255, 0, 255, 255], "asset:/ image");

    let mut relative = DisplayList::new(ListSize::new(40.0, 40.0), 1.0, Rgba::BLACK);
    relative.push(DisplayItem::Image(image_item("images/dot.png", Rect::new(0.0, 0.0, 40.0, 40.0))));
    assert!(painter.preload(&relative).is_empty(), "relative key under the root");

    let uri = format!("file://{}", images.join("dot.png").display());
    let mut file_list = DisplayList::new(ListSize::new(40.0, 40.0), 1.0, Rgba::BLACK);
    file_list.push(DisplayItem::Image(image_item(&uri, Rect::new(0.0, 0.0, 40.0, 40.0))));
    assert!(painter.preload(&file_list).is_empty(), "file:// URI");

    let mut remote = DisplayList::new(ListSize::new(40.0, 40.0), 1.0, Rgba::BLACK);
    remote.push(DisplayItem::Image(image_item("https://example.com/dot.png", Rect::new(0.0, 0.0, 40.0, 40.0))));
    let errors = painter.preload(&remote);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code(), code::IMAGE_DECODE);
    assert!(
        matches!(&errors[0], RenderError::ImageDecode { message, .. } if message.contains("not supported in v1")),
        "{errors:?}"
    );
}

#[test]
fn nested_text_background_is_painted_behind_the_glyphs() {
    let background = TextBackground {
        color: Color::rgba(0, 200, 80, 255),
        radius: Points::ZERO,
        node: 7,
        top: px(2.0),
        bottom: px(2.0),
    };
    let style = ResolvedTextStyle {
        font_size: px(40.0),
        color: Color::rgba(255, 255, 255, 255),
        background: Some(background),
        ..Default::default()
    };
    let content = "MMMM";
    let text = AttributedText {
        text: content.to_owned(),
        spans: vec![TextSpan { start: 0, end: utf16_len(content), style }],
        ..Default::default()
    };
    let engine = SkiaTextEngine::new();
    let prepared = engine.prepare(&text);
    let size = Size::new(px(200.0), px(70.0));
    let layout = engine.layout(&prepared, size);
    let item = TextItem {
        origin: Point::new(10.0, 10.0),
        size: ListSize::new(200.0, 70.0),
        scale: 1.0,
        layout,
        text: Arc::new(text),
        color: None,
        opacity: 1.0,
        center_y: false,
    };
    let mut list = DisplayList::new(ListSize::new(220.0, 90.0), 1.0, Rgba::BLACK);
    list.push(DisplayItem::Text(item));
    let frame = paint_any(&list);
    let mut green = 0;
    let mut white = 0;
    for y in 10..80 {
        for x in 10..210 {
            let pixel = pixel_at(&frame, 220, x, y);
            if pixel[1] > 150 && pixel[0] < 80 && pixel[2] < 120 {
                green += 1;
            } else if pixel[0] > 200 && pixel[1] > 200 && pixel[2] > 200 {
                white += 1;
            }
        }
    }
    assert!(green > 200, "the span background is painted ({green} px)");
    assert!(white > 50, "the glyphs still draw over it ({white} px)");
}

#[test]
fn writes_the_gradients_evidence() {
    let mut list = DisplayList::new(ListSize::new(480.0, 240.0), 1.0, Rgba::new(16, 16, 20, 255));
    list.push(DisplayItem::FillRect {
        rect: Rect::new(40.0, 40.0, 160.0, 120.0),
        paint: Paint::Radial(RadialGradient {
            center: Point::new(120.0, 100.0),
            radius_x: 80.0,
            radius_y: 60.0,
            stops: vec![
                GradientStop::new(0.0, Rgba::new(255, 64, 64, 255)),
                GradientStop::new(0.55, Rgba::new(180, 32, 160, 255)),
                GradientStop::new(1.0, Rgba::new(32, 40, 220, 255)),
            ],
            repeat: None,
        }),
    });
    list.push(DisplayItem::FillRect {
        rect: Rect::new(260.0, 20.0, 200.0, 160.0),
        paint: Paint::Conic(ConicGradient {
            center: Point::new(360.0, 100.0),
            start_angle: 0.0,
            stops: vec![
                GradientStop::new(0.0, Rgba::new(255, 64, 64, 255)),
                GradientStop::new(0.25, Rgba::new(64, 220, 96, 255)),
                GradientStop::new(0.5, Rgba::new(48, 96, 255, 255)),
                GradientStop::new(0.75, Rgba::new(255, 208, 48, 255)),
                GradientStop::new(1.0, Rgba::new(255, 64, 64, 255)),
            ],
            repeat: None,
        }),
    });
    let mut heading = text_item_in("Centered nowrap heading", 28.0, Layout::nowrap(TextAlign::Center), 440.0, 40.0);
    heading.origin = Point::new(20.0, 192.0);
    list.push(DisplayItem::Text(heading));
    let frame = paint_any(&list);
    // The radial gradient's centre is its first stop, and the corner is the background.
    assert_close(pixel_at(&frame, 480, 120, 100), [255, 64, 64, 255], 16, "the radial centre");
    assert_eq!(pixel_at(&frame, 480, 5, 5), [16, 16, 20, 255], "the background");
    write_evidence("render-gradients.png", 480, 240, frame);
}

fn plain(background: Rgba, size: f32) -> DisplayList {
    DisplayList::new(ListSize::new(size, size), 1.0, background)
}

fn solid_rect(x: f32, y: f32, width: f32, height: f32, color: Rgba) -> DisplayItem {
    DisplayItem::FillRect { rect: Rect::new(x, y, width, height), paint: Paint::solid(color) }
}

#[test]
fn a_plain_layer_and_fill_keep_their_hand_computed_pixels() {
    let mut list = plain(Rgba::BLACK, 100.0);
    list.push(solid_rect(0.0, 0.0, 50.0, 100.0, Rgba::new(255, 0, 0, 255)));
    list.push(DisplayItem::SaveLayerAlpha { alpha: 0.5 });
    list.push(solid_rect(50.0, 0.0, 50.0, 100.0, Rgba::WHITE));
    list.push(DisplayItem::Restore);
    let frame = paint_any(&list);
    assert_eq!(pixel_at(&frame, 100, 10, 10), [255, 0, 0, 255], "red fill");
    assert_near(pixel_at(&frame, 100, 75, 10), [128, 128, 128, 255], 2);
}

#[test]
fn a_color_matrix_filter_inverts_the_layer() {
    let mut list = plain(Rgba::BLACK, 100.0);
    let invert = nsh_core::Filter::Invert(1.0).color_matrix().expect("a color matrix");
    list.push(DisplayItem::SaveLayerFilter { filters: vec![LayerFilter::ColorMatrix(invert)] });
    list.push(solid_rect(0.0, 0.0, 50.0, 50.0, Rgba::new(255, 0, 0, 255)));
    list.push(DisplayItem::Restore);
    let frame = paint_any(&list);
    assert_near(pixel_at(&frame, 100, 10, 10), [0, 255, 255, 255], 2);
}

#[test]
fn a_drop_shadow_is_a_blurred_copy_offset_under_the_content() {
    let mut list = plain(Rgba::WHITE, 100.0);
    let shadow = LayerFilter::DropShadow { offset_x: 10.0, offset_y: 0.0, sigma: 0.5, color: Rgba::BLACK };
    list.push(DisplayItem::SaveLayerFilter { filters: vec![shadow] });
    list.push(solid_rect(20.0, 20.0, 10.0, 10.0, Rgba::new(255, 0, 0, 255)));
    list.push(DisplayItem::Restore);
    let frame = paint_any(&list);
    assert_eq!(pixel_at(&frame, 100, 25, 25), [255, 0, 0, 255], "the content");
    assert_near(pixel_at(&frame, 100, 35, 25), [0, 0, 0, 255], 2);
    assert_near(pixel_at(&frame, 100, 45, 25), [255, 255, 255, 255], 2);
}

#[test]
fn multiply_darkens_what_is_behind_and_honors_the_opacity() {
    let mut list = plain(Rgba::BLACK, 100.0);
    list.push(solid_rect(0.0, 0.0, 100.0, 100.0, Rgba::new(255, 0, 0, 255)));
    list.push(DisplayItem::SaveLayerBlend { alpha: 1.0, blend: LayerBlend::Css(nsh_core::BlendMode::Multiply) });
    list.push(solid_rect(0.0, 0.0, 50.0, 100.0, Rgba::new(0, 0, 255, 255)));
    list.push(DisplayItem::Restore);
    list.push(DisplayItem::SaveLayerBlend { alpha: 0.5, blend: LayerBlend::Css(nsh_core::BlendMode::Multiply) });
    list.push(solid_rect(50.0, 0.0, 50.0, 100.0, Rgba::new(0, 0, 255, 255)));
    list.push(DisplayItem::Restore);
    let frame = paint_any(&list);
    assert_eq!(pixel_at(&frame, 100, 10, 10), [0, 0, 0, 255], "red times blue");
    assert_near(pixel_at(&frame, 100, 90, 10), [128, 0, 0, 255], 3);
}

#[test]
fn a_clip_path_with_even_odd_leaves_the_inner_square_out() {
    let square = |a: f32, b: f32| {
        vec![
            ClipSegment::Move(Point::new(a, a)),
            ClipSegment::Line(Point::new(b, a)),
            ClipSegment::Line(Point::new(b, b)),
            ClipSegment::Line(Point::new(a, b)),
            ClipSegment::Close,
        ]
    };
    let mut segments = square(10.0, 90.0);
    segments.extend(square(30.0, 70.0));
    let shape = ClipShape { segments, even_odd: true, anti_alias: false };
    let mut list = plain(Rgba::BLACK, 100.0);
    list.push(DisplayItem::Save);
    list.push(DisplayItem::ClipPath { shape });
    list.push(solid_rect(0.0, 0.0, 100.0, 100.0, Rgba::new(0, 255, 0, 255)));
    list.push(DisplayItem::Restore);
    let frame = paint_any(&list);
    assert_eq!(pixel_at(&frame, 100, 20, 20), [0, 255, 0, 255], "inside the outer square");
    assert_eq!(pixel_at(&frame, 100, 50, 50), [0, 0, 0, 255], "the even-odd hole");
    assert_eq!(pixel_at(&frame, 100, 5, 5), [0, 0, 0, 255], "outside the clip");
}

#[test]
fn a_mask_keeps_the_content_where_the_gradient_is_opaque() {
    let mut list = plain(Rgba::WHITE, 100.0);
    list.push(DisplayItem::SaveLayerBlend { alpha: 1.0, blend: LayerBlend::Css(nsh_core::BlendMode::Normal) });
    list.push(solid_rect(0.0, 0.0, 100.0, 100.0, Rgba::new(255, 0, 0, 255)));
    list.push(DisplayItem::SaveLayerBlend { alpha: 1.0, blend: LayerBlend::DestinationIn });
    list.push(DisplayItem::FillRect {
        rect: Rect::new(0.0, 0.0, 100.0, 100.0),
        paint: Paint::Linear(LinearGradient {
            start: Point::new(0.0, 0.0),
            end: Point::new(100.0, 0.0),
            stops: vec![GradientStop::new(0.0, Rgba::BLACK), GradientStop::new(1.0, Rgba::TRANSPARENT)],
            repeat: None,
        }),
    });
    list.push(DisplayItem::Restore);
    list.push(DisplayItem::Restore);
    let frame = paint_any(&list);
    let left = pixel_at(&frame, 100, 2, 50);
    let right = pixel_at(&frame, 100, 97, 50);
    assert!(left[1] < 20 && left[2] < 20, "opaque mask keeps the red: {left:?}");
    assert!(right[1] > 235 && right[2] > 235, "transparent mask shows the white behind: {right:?}");
}

#[test]
fn two_overlapping_half_masks_add_source_over_to_three_quarters() {
    // Two 50% black masks over white content: 1 - 0.5 * 0.5 = 0.75 of the white shows, 191 of 255.
    let mut list = plain(Rgba::BLACK, 100.0);
    list.push(DisplayItem::SaveLayerBlend { alpha: 1.0, blend: LayerBlend::Css(nsh_core::BlendMode::Normal) });
    list.push(solid_rect(0.0, 0.0, 100.0, 100.0, Rgba::WHITE));
    list.push(DisplayItem::SaveLayerBlend { alpha: 1.0, blend: LayerBlend::DestinationIn });
    let half = Rgba::new(0, 0, 0, 128);
    list.push(solid_rect(0.0, 0.0, 100.0, 100.0, half));
    list.push(solid_rect(0.0, 0.0, 100.0, 100.0, half));
    list.push(DisplayItem::Restore);
    list.push(DisplayItem::Restore);
    let frame = paint_any(&list);
    assert_near(pixel_at(&frame, 100, 50, 50), [191, 191, 191, 255], 2);
}

#[test]
fn a_backdrop_filter_blurs_what_is_behind_with_clamped_edges() {
    let mut list = plain(Rgba::BLACK, 100.0);
    list.push(solid_rect(0.0, 0.0, 50.0, 100.0, Rgba::new(255, 0, 0, 255)));
    list.push(solid_rect(50.0, 0.0, 50.0, 100.0, Rgba::new(0, 0, 255, 255)));
    list.push(DisplayItem::Save);
    list.push(DisplayItem::ClipRect(Rect::new(0.0, 0.0, 100.0, 100.0)));
    list.push(DisplayItem::BackdropFilter { filters: vec![LayerFilter::Blur { sigma: 4.0 }], alpha: 1.0 });
    list.push(DisplayItem::Restore);
    list.push(DisplayItem::Restore);
    let frame = paint_any(&list);
    let edge = pixel_at(&frame, 100, 0, 50);
    assert!(edge[0] >= 250 && edge[2] < 5, "the clamped edge keeps its red: {edge:?}");
    let seam = pixel_at(&frame, 100, 49, 50);
    assert!(seam[0] > 60 && seam[0] < 200 && seam[2] > 60 && seam[2] < 200, "the seam is blended: {seam:?}");
    assert!(pixel_at(&frame, 100, 10, 50)[0] >= 250, "far from the seam stays red");
}

/// A red | blue seam with a backdrop blur at `alpha` on its right half, in a `Save`/`Restore` clip.
fn seam_backdrop(alpha: f32, masked: bool) -> Vec<u8> {
    let mut list = plain(Rgba::BLACK, 100.0);
    list.push(solid_rect(0.0, 0.0, 50.0, 100.0, Rgba::new(255, 0, 0, 255)));
    list.push(solid_rect(50.0, 0.0, 50.0, 100.0, Rgba::new(0, 0, 255, 255)));
    list.push(DisplayItem::Save);
    list.push(DisplayItem::ClipRect(Rect::new(0.0, 0.0, 100.0, 100.0)));
    list.push(DisplayItem::BackdropFilter { filters: vec![LayerFilter::Blur { sigma: 4.0 }], alpha });
    if masked {
        let stops = vec![
            GradientStop::new(0.0, Rgba::BLACK),
            GradientStop::new(0.5, Rgba::BLACK),
            GradientStop::new(0.5, Rgba::TRANSPARENT),
            GradientStop::new(1.0, Rgba::TRANSPARENT),
        ];
        list.push(DisplayItem::SaveLayerBlend { alpha: 1.0, blend: LayerBlend::DestinationIn });
        list.push(DisplayItem::FillRect {
            rect: Rect::new(0.0, 0.0, 100.0, 100.0),
            paint: Paint::Linear(LinearGradient {
                start: Point::new(0.0, 0.0),
                end: Point::new(100.0, 0.0),
                stops,
                repeat: None,
            }),
        });
        list.push(DisplayItem::Restore);
    }
    list.push(DisplayItem::Restore);
    list.push(DisplayItem::Restore);
    paint_any(&list)
}

#[test]
fn a_backdrop_filter_at_half_opacity_is_halfway_between_filtered_and_plain() {
    let plain_seam = seam_backdrop(0.0, false);
    let blurred = seam_backdrop(1.0, false);
    let half = seam_backdrop(0.5, false);
    assert_eq!(pixel_at(&plain_seam, 100, 49, 50), [255, 0, 0, 255], "alpha 0 is the unfiltered backdrop");
    let (p, b, h) = (pixel_at(&plain_seam, 100, 49, 50), pixel_at(&blurred, 100, 49, 50), pixel_at(&half, 100, 49, 50));
    for channel in 0..3 {
        let halfway = (i32::from(p[channel]) + i32::from(b[channel])) / 2;
        assert!(
            (i32::from(h[channel]) - halfway).abs() <= 3,
            "channel {channel}: {h:?} is not halfway between {p:?} and {b:?}"
        );
    }
}

#[test]
fn a_masked_backdrop_is_unfiltered_where_the_mask_is_transparent() {
    let frame = seam_backdrop(1.0, true);
    assert_eq!(pixel_at(&frame, 100, 50, 50), [0, 0, 255, 255], "transparent mask: the plain blue backdrop");
    let seam = pixel_at(&frame, 100, 49, 50);
    assert!(seam[0] > 60 && seam[0] < 200 && seam[2] > 60 && seam[2] < 200, "opaque mask: blurred: {seam:?}");
}

#[test]
fn a_repeating_linear_gradient_repeats_its_span() {
    let stops =
        vec![GradientStop::new(0.0, Rgba::new(255, 0, 0, 255)), GradientStop::new(0.25, Rgba::new(0, 0, 255, 255))];
    let gradient = |repeat| {
        let mut list = plain(Rgba::BLACK, 100.0);
        list.push(DisplayItem::FillRect {
            rect: Rect::new(0.0, 0.0, 100.0, 100.0),
            paint: Paint::Linear(LinearGradient {
                start: Point::new(0.0, 0.0),
                end: Point::new(100.0, 0.0),
                stops: stops.clone(),
                repeat,
            }),
        });
        paint_any(&list)
    };
    let repeating = gradient(Some((0.0, 0.25)));
    assert_near(pixel_at(&repeating, 100, 35, 50), pixel_at(&repeating, 100, 10, 50), 3);
    assert!(pixel_at(&gradient(None), 100, 35, 50)[2] > 240, "without repeat the last stop holds");
}

#[test]
fn a_repeating_radial_gradient_repeats_its_span_from_the_first_stop() {
    let mut list = plain(Rgba::BLACK, 200.0);
    list.push(DisplayItem::FillRect {
        rect: Rect::new(0.0, 0.0, 200.0, 200.0),
        paint: Paint::Radial(RadialGradient {
            center: Point::new(100.0, 100.0),
            radius_x: 100.0,
            radius_y: 100.0,
            stops: vec![
                GradientStop::new(0.0, Rgba::new(255, 0, 0, 255)),
                GradientStop::new(0.5, Rgba::new(0, 0, 255, 255)),
            ],
            repeat: Some((0.0, 0.5)),
        }),
    });
    // 75.5 px from the center is 0.755 of the radius: 0.51 of the second period.
    let p = pixel_at(&paint_any(&list), 200, 175, 99);
    assert!(p[0] > 100 && p[0] < 155 && p[2] > 100 && p[2] < 155, "mid-period color {p:?}");
}

#[test]
fn a_repeating_conic_gradient_repeats_its_span_from_the_top() {
    let mut list = plain(Rgba::BLACK, 200.0);
    list.push(DisplayItem::FillRect {
        rect: Rect::new(0.0, 0.0, 200.0, 200.0),
        paint: Paint::Conic(ConicGradient {
            center: Point::new(100.0, 100.0),
            start_angle: 0.0,
            stops: vec![
                GradientStop::new(0.0, Rgba::new(255, 0, 0, 255)),
                GradientStop::new(0.25, Rgba::new(0, 0, 255, 255)),
            ],
            repeat: Some((0.0, 0.25)),
        }),
    });
    // 135 degrees clockwise from the top is 0.375 of a turn: 0.5 of the second quarter-turn period.
    let p = pixel_at(&paint_any(&list), 200, 135, 135);
    assert!(p[0] > 100 && p[0] < 155 && p[2] > 100 && p[2] < 155, "mid-period color {p:?}");
}

#[test]
fn an_outline_band_sits_beyond_the_box_with_a_gap() {
    // A 40 × 40 box at (20, 20) with a 4 px outline 2 px out: the band is x 14..18.
    let mut list = plain(Rgba::BLACK, 100.0);
    list.push(solid_rect(20.0, 20.0, 40.0, 40.0, Rgba::WHITE));
    list.push(DisplayItem::StrokeRRect {
        rect: Rect::new(14.0, 14.0, 52.0, 52.0),
        radii: Radii::default(),
        stroke: BorderStroke::uniform(4.0, Rgba::new(0, 255, 0, 255)),
    });
    let frame = paint_any(&list);
    assert_eq!(pixel_at(&frame, 100, 25, 30), [255, 255, 255, 255], "the box");
    assert_eq!(pixel_at(&frame, 100, 15, 30), [0, 255, 0, 255], "the outline band");
    assert_eq!(pixel_at(&frame, 100, 19, 30), [0, 0, 0, 255], "the gap between box and outline");
    assert_eq!(pixel_at(&frame, 100, 12, 30), [0, 0, 0, 255], "outside the band");
}

fn continuous_or_circular(continuous: bool) -> ClipShape {
    use nsh_core::geometry::{Bounds, Corners, Point as CorePoint, Points, Size as CoreSize};
    use nsh_core::shape::{Segment, rounded_rect};
    let corner = CoreSize::new(Points(20.0), Points(20.0));
    let rect = Bounds::new(CorePoint::new(Points(0.0), Points(0.0)), CoreSize::new(Points(100.0), Points(100.0)));
    let corners = Corners { top_left: corner, top_right: corner, bottom_right: corner, bottom_left: corner };
    let mut segments = Vec::new();
    rounded_rect(rect, corners, continuous, false, &mut |segment| {
        let p = |q: CorePoint<Points>| Point::new(q.x.0, q.y.0);
        segments.push(match segment {
            Segment::Move(a) => ClipSegment::Move(p(a)),
            Segment::Line(a) => ClipSegment::Line(p(a)),
            Segment::Cubic([a, b, c]) => ClipSegment::Cubic([p(a), p(b), p(c)]),
            Segment::Close => ClipSegment::Close,
        });
    });
    ClipShape { segments, even_odd: false, anti_alias: true }
}

#[test]
fn continuous_corners_start_their_straight_edge_further_from_the_corner() {
    // Apple's corner leaves the straight edge at 1.6 radii instead of 1, so it cuts a little more off.
    let covered = |continuous: bool| {
        let mut list = plain(Rgba::BLACK, 100.0);
        list.push(DisplayItem::FillPath {
            shape: continuous_or_circular(continuous),
            paint: Paint::solid(Rgba::WHITE),
        });
        let frame = paint_any(&list);
        (0..32u32)
            .flat_map(|y| (0..32u32).map(move |x| (x, y)))
            .map(|(x, y)| u32::from(pixel_at(&frame, 100, x, y)[0]))
            .sum::<u32>()
    };
    let (continuous, circular) = (covered(true), covered(false));
    assert!(continuous < circular, "continuous {continuous} covers less of the corner than circular {circular}");
}

#[test]
fn a_conic_repeat_restarts_at_twelve_oclock_not_three() {
    // Span 0.6 turn: red 0-0.3, blue 0.3-0.6. Skia's own seam is at 3 o'clock, which would restart
    // the pattern there; CSS restarts it at 12 o'clock.
    let mut list = plain(Rgba::BLACK, 200.0);
    list.push(DisplayItem::FillRect {
        rect: Rect::new(0.0, 0.0, 200.0, 200.0),
        paint: Paint::Conic(ConicGradient {
            center: Point::new(100.0, 100.0),
            start_angle: 0.0,
            stops: vec![
                GradientStop::new(0.0, Rgba::new(255, 0, 0, 255)),
                GradientStop::new(0.3, Rgba::new(255, 0, 0, 255)),
                GradientStop::new(0.3, Rgba::new(0, 0, 255, 255)),
                GradientStop::new(0.6, Rgba::new(0, 0, 255, 255)),
            ],
            repeat: Some((0.0, 0.6)),
        }),
    });
    let frame = paint_any(&list);
    // One degree clockwise of 12 o'clock is 1/216 of the span: red.
    let after = pixel_at(&frame, 200, 101, 20);
    assert!(after[0] > 200 && after[2] < 60, "1 degree clockwise of 12 is red: {after:?}");
    // One degree counter-clockwise is 359 degrees, 0.997 of a turn. 0.997 mod 0.6 is 0.397 of a turn,
    // which is 0.66 of the span: blue.
    let before = pixel_at(&frame, 200, 98, 20);
    assert!(before[2] > 200 && before[0] < 60, "1 degree counter-clockwise of 12 is blue: {before:?}");
}

#[test]
fn a_conic_without_repeat_blends_between_twelve_and_three_oclock() {
    let mut list = plain(Rgba::BLACK, 200.0);
    list.push(DisplayItem::FillRect {
        rect: Rect::new(0.0, 0.0, 200.0, 200.0),
        paint: Paint::Conic(ConicGradient {
            center: Point::new(100.0, 100.0),
            start_angle: 0.0,
            stops: vec![
                GradientStop::new(0.0, Rgba::new(255, 0, 0, 255)),
                GradientStop::new(0.25, Rgba::new(0, 0, 255, 255)),
            ],
            repeat: None,
        }),
    });
    // 45 degrees clockwise of 12 o'clock is 0.125 turn: halfway from red to blue.
    let p = pixel_at(&paint_any(&list), 200, 156, 43);
    assert!(p[0] > 110 && p[0] < 145 && p[2] > 110 && p[2] < 145, "halfway at 1:30: {p:?}");
}

#[test]
fn a_radial_repeat_with_a_negative_first_stop_draws_its_periods() {
    // Stops at -0.1 (red) and 0.1 (blue) of the radius: the span 0.2 repeats. The circles' radii are
    // shifted up by whole periods so none is negative; at 0.755 of the radius the span is 0.275 in.
    let mut list = plain(Rgba::BLACK, 200.0);
    list.push(DisplayItem::FillRect {
        rect: Rect::new(0.0, 0.0, 200.0, 200.0),
        paint: Paint::Radial(RadialGradient {
            center: Point::new(100.0, 100.0),
            radius_x: 100.0,
            radius_y: 100.0,
            stops: vec![
                GradientStop::new(-0.1, Rgba::new(255, 0, 0, 255)),
                GradientStop::new(0.1, Rgba::new(0, 0, 255, 255)),
            ],
            repeat: Some((-0.1, 0.1)),
        }),
    });
    let p = pixel_at(&paint_any(&list), 200, 175, 99);
    assert!(p[0] > 165 && p[0] < 205 && p[2] > 55 && p[2] < 85, "period position 0.275: {p:?}");
}

fn rect_shape(x0: f32, y0: f32, x1: f32, y1: f32) -> ClipShape {
    ClipShape {
        segments: vec![
            ClipSegment::Move(Point::new(x0, y0)),
            ClipSegment::Line(Point::new(x1, y0)),
            ClipSegment::Line(Point::new(x1, y1)),
            ClipSegment::Line(Point::new(x0, y1)),
            ClipSegment::Close,
        ],
        even_odd: false,
        anti_alias: true,
    }
}

/// A white 100 × 100 box on black, blurred by 8 px, inside a clip inset `inset` px from its edges.
fn clipped_blur(inset: f32) -> Vec<u8> {
    let mut list = plain(Rgba::BLACK, 200.0);
    list.push(DisplayItem::Save);
    list.push(DisplayItem::ClipPath { shape: rect_shape(50.0 + inset, 50.0 + inset, 150.0 - inset, 150.0 - inset) });
    list.push(DisplayItem::SaveLayerFilter { filters: vec![LayerFilter::Blur { sigma: 8.0 }] });
    list.push(solid_rect(50.0, 50.0, 100.0, 100.0, Rgba::WHITE));
    list.push(DisplayItem::Restore);
    list.push(DisplayItem::Restore);
    paint_any(&list)
}

#[test]
fn a_clip_inset_zero_cuts_a_blurred_box_at_its_edge() {
    let frame = clipped_blur(0.0);
    let inside = pixel_at(&frame, 200, 51, 100)[0];
    assert!(inside > 100 && inside < 155, "1 px inside the edge is about half of the blurred edge: {inside}");
    assert_eq!(pixel_at(&frame, 200, 48, 100), [0, 0, 0, 255], "2 px outside is the background");
}

#[test]
fn a_clip_inset_twenty_cuts_a_blurred_box_inside_its_edge() {
    let frame = clipped_blur(20.0);
    let inside = pixel_at(&frame, 200, 72, 100);
    assert!(inside[0] > 235, "2 px inside the clip is still the box: {inside:?}");
    assert_eq!(pixel_at(&frame, 200, 68, 100), [0, 0, 0, 255], "2 px outside the clip is the background");
}

#[test]
fn a_flipped_view_is_skipped_with_its_subtree() {
    use nsh_core::geometry::px;
    use nsh_core::{Color, MountBatch, MountItem, ROOT_ID, Transform, TransformKind, ViewKind, ViewStyle};
    use nsh_scene::Scene;
    let paint_flipped = |angle: f32| {
        let mut transform = Transform::IDENTITY;
        transform.push(TransformKind::RotateY, angle);
        let mut scene = Scene::new(nsh_core::geometry::Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&MountBatch {
            items: vec![
                MountItem::Create { id: 2, kind: ViewKind::View },
                MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
                MountItem::Frame {
                    id: 2,
                    frame: nsh_core::geometry::Bounds::new(
                        nsh_core::geometry::Point::new(px(0.0), px(0.0)),
                        nsh_core::geometry::Size::new(px(100.0), px(100.0)),
                    ),
                },
                MountItem::ViewStyle {
                    id: 2,
                    style: Box::new(ViewStyle {
                        transform,
                        backface_hidden: true,
                        background_color: Color::rgba(255, 0, 0, 255),
                        ..Default::default()
                    }),
                },
            ],
        });
        paint_any(&scene.display_list())
    };
    assert_eq!(pixel_at(&paint_flipped(0.0), 100, 50, 50), [255, 0, 0, 255], "front face");
    assert_eq!(pixel_at(&paint_flipped(180.0), 100, 50, 50), [0, 0, 0, 255], "back face is skipped");
}

fn frame_bounds(x: f32, y: f32, width: f32, height: f32) -> nsh_core::geometry::Bounds<Points> {
    use nsh_core::geometry::{Bounds, Point as CorePoint, Size as CoreSize};
    Bounds::new(CorePoint::new(px(x), px(y)), CoreSize::new(px(width), px(height)))
}

/// A 100 × 100 scene with a view (its effects picked by the bits of `bits`, as in the scene tests) and
/// a child.
fn effects_scene(bits: u32) -> DisplayList {
    use nsh_core::geometry::deg;
    use nsh_core::{
        BlendMode, ClipInset, ColorStop, Effects, Filter, Gradient, GradientKind, MountBatch, MountItem, Outline,
        ROOT_ID, ViewKind, ViewStyle,
    };
    let on = |bit: u32| bits & (1 << bit) != 0;
    let mask = Gradient {
        kind: GradientKind::Linear { angle: deg(90.0) },
        stops: vec![
            ColorStop { color: Color::rgba(0, 0, 0, 255), position: None },
            ColorStop { color: Color::rgba(0, 0, 0, 0), position: None },
        ],
        repeating: false,
    };
    let mut effects = Effects::default();
    if on(2) {
        effects.filters = vec![
            Filter::Blur(px(2.0)),
            Filter::DropShadow { offset_x: px(2.0), offset_y: px(2.0), blur: px(4.0), color: Color::BLACK },
        ];
    }
    if on(3) {
        effects.backdrop_filters = vec![Filter::Blur(px(3.0))];
    }
    if on(4) {
        effects.mask_images = vec![mask.clone(), mask];
    }
    if on(5) {
        let mut clip = ClipInset::new();
        clip.offsets.top = px(2.0);
        effects.clip_path = Some(clip);
    }
    if on(9) {
        effects.box_shadows = vec![nsh_core::BoxShadow {
            offset_x: px(2.0),
            offset_y: px(3.0),
            blur: px(4.0),
            spread: px(0.0),
            color: Color::BLACK,
            inset: false,
        }];
    }
    let style = ViewStyle {
        background_color: Color::rgba(255, 0, 0, 255),
        opacity: if on(0) { 0.5 } else { 1.0 },
        blend_mode: if on(1) { BlendMode::Multiply } else { BlendMode::Normal },
        overflow_hidden: on(6),
        outline: if on(7) {
            Outline { width: px(2.0), color: Color::rgba(255, 255, 255, 255), ..Default::default() }
        } else {
            Outline::NONE
        },
        border_radius: if on(8) { px(6.0) } else { px(0.0) },
        effects: Some(std::sync::Arc::new(effects)),
        ..Default::default()
    };
    let mut scene = nsh_scene::Scene::new(nsh_core::geometry::Size::new(px(100.0), px(100.0)), 1.0);
    scene.apply(&MountBatch {
        items: vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame_bounds(10.0, 10.0, 60.0, 40.0) },
            MountItem::ViewStyle { id: 2, style: Box::new(style) },
            MountItem::Create { id: 3, kind: ViewKind::View },
            MountItem::Insert { parent: 2, child: 3, before: None },
            MountItem::Frame { id: 3, frame: frame_bounds(5.0, 5.0, 20.0, 10.0) },
            MountItem::ViewStyle {
                id: 3,
                style: Box::new(ViewStyle { background_color: Color::rgba(0, 0, 255, 255), ..Default::default() }),
            },
        ],
    });
    scene.display_list()
}

#[test]
fn a_painter_reused_after_every_effect_paints_like_a_fresh_one() {
    let busy = effects_scene(0b11_1111_1111);
    let next = effects_scene(0b00_0000_1000);
    let mut reused = Painter::new();
    let mut scratch = vec![0; 100 * 100 * 4];
    reused.paint(&busy, &mut scratch).expect("paint");
    let mut second = vec![0; 100 * 100 * 4];
    reused.paint(&next, &mut second).expect("paint");
    let mut fresh = vec![0; 100 * 100 * 4];
    Painter::new().paint(&next, &mut fresh).expect("paint");
    assert_eq!(second, fresh);
}

#[test]
fn a_masked_overflow_clip_cuts_a_box_shadow_outside_the_box() {
    // The shadow falls 6 px below the box, outside its rounded overflow clip. The mask is transparent
    // there (and outside the border box), so the shadow must vanish; the masked content stays red
    // on the left and shows the white page on the right.
    use nsh_core::{
        BoxShadow, ColorStop, Effects, Gradient, GradientKind, MountBatch, MountItem, ROOT_ID, ViewKind, ViewStyle,
    };
    let mask = Gradient {
        kind: GradientKind::Linear { angle: nsh_core::geometry::deg(90.0) },
        stops: vec![
            ColorStop {
                color: Color::rgba(0, 0, 0, 255),
                position: Some(nsh_core::geometry::DefiniteLength::Fraction(nsh_core::geometry::percentage(0.0))),
            },
            ColorStop {
                color: Color::rgba(0, 0, 0, 0),
                position: Some(nsh_core::geometry::DefiniteLength::Fraction(nsh_core::geometry::percentage(0.5))),
            },
        ],
        repeating: false,
    };
    let effects = Effects {
        mask_images: vec![mask],
        box_shadows: vec![BoxShadow {
            offset_x: px(0.0),
            offset_y: px(6.0),
            blur: px(0.0),
            spread: px(0.0),
            color: Color::rgba(0, 0, 0, 255),
            inset: false,
        }],
        ..Default::default()
    };
    let style = ViewStyle {
        background_color: Color::rgba(255, 0, 0, 255),
        border_radius: px(8.0),
        overflow_hidden: true,
        effects: Some(std::sync::Arc::new(effects)),
        ..Default::default()
    };
    let mut scene = nsh_scene::Scene::new(nsh_core::geometry::Size::new(px(100.0), px(100.0)), 1.0);
    scene.set_background(Color::rgba(255, 255, 255, 255));
    scene.apply(&MountBatch {
        items: vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame_bounds(10.0, 10.0, 60.0, 40.0) },
            MountItem::ViewStyle { id: 2, style: Box::new(style) },
        ],
    });
    let list = scene.display_list();
    let frame = paint_any(&list);
    let kept = pixel_at(&frame, 100, 20, 30);
    assert!(kept[0] > 240 && kept[1] < 120 && kept[2] < 120, "the masked content stays mostly red: {kept:?}");
    assert_eq!(pixel_at(&frame, 100, 60, 30), [255, 255, 255, 255], "transparent mask shows the page");
    assert_eq!(pixel_at(&frame, 100, 30, 53), [255, 255, 255, 255], "the shadow outside the box is masked");
}

/// Inter Bold, registered under another family name by the registered-font tests.
const CUSTOM_FONT: &[u8] = include_bytes!("../../nsh-motion/tests/fixtures/fonts/Custom.ttf");
/// A second, different font file: its family is Inter, so it adds a face to the bundled family.
const INTER_SEMIBOLD: &[u8] = include_bytes!("../fonts/Inter-SemiBold.ttf");

/// A 320x100 list with one line of text, laid out by `engine` now and built with `version` fonts.
fn text_list(engine: &SkiaTextEngine, version: u32, family: Option<&str>, weight: u16, italic: bool) -> DisplayList {
    styled_list(engine, "Hello, motion", version, family, weight, italic)
}

fn styled_list(
    engine: &SkiaTextEngine,
    content: &str,
    version: u32,
    family: Option<&str>,
    weight: u16,
    italic: bool,
) -> DisplayList {
    let style = ResolvedTextStyle {
        font_size: px(40.0),
        font_weight: weight,
        italic,
        font_family: family.map(FontFamily::new),
        color: Color::rgba(255, 255, 255, 255),
        ..Default::default()
    };
    let text = AttributedText {
        text: content.to_owned(),
        spans: vec![TextSpan { start: 0, end: utf16_len(content), style }],
        ..Default::default()
    };
    let prepared = engine.prepare(&text);
    let layout = engine.layout(&prepared, Size::new(px(300.0), px(80.0)));
    let mut list = DisplayList::new(ListSize::new(320.0, 100.0), 1.0, Rgba::BLACK);
    list.set_fonts(version);
    list.push(DisplayItem::Text(TextItem {
        center_y: false,
        origin: Point::new(10.0, 10.0),
        size: ListSize::new(300.0, 80.0),
        scale: 1.0,
        layout,
        text: Arc::new(text),
        color: None,
        opacity: 1.0,
    }));
    list
}

fn paint_on(painter: &mut Painter, list: &DisplayList) -> Vec<u8> {
    let mut frame = vec![0; 320 * 100 * 4];
    painter.paint(list, &mut frame).expect("paint");
    frame
}

fn paint_with(registry: &Arc<FontRegistry>, list: &DisplayList) -> Vec<u8> {
    let mut painter = Painter::new();
    painter.set_font_registry(registry.clone());
    paint_on(&mut painter, list)
}

#[test]
fn a_registered_family_paints_the_face_it_names() {
    let registry = Arc::new(FontRegistry::new(false));
    registry.register(CUSTOM_FONT).expect("a font");
    let engine = SkiaTextEngine::with_fonts(registry.clone());
    let custom = paint_with(&registry, &text_list(&engine, 1, Some("custom"), 400, false));
    let bold = paint_with(&registry, &text_list(&engine, 1, Some("Inter"), 700, false));
    assert_eq!(custom, bold, "a family of Inter Bold paints Inter Bold's outlines");
    assert!(custom.chunks(4).any(|pixel| pixel[0] > 200), "the text is painted");
}

#[test]
fn a_frame_paints_with_the_fonts_it_was_built_with() {
    let registry = Arc::new(FontRegistry::new(false));
    let engine = SkiaTextEngine::with_fonts(registry.clone());
    let before = text_list(&engine, 0, Some("Custom"), 400, false);
    engine.register_font(CUSTOM_FONT).expect("the font registers");
    let after = text_list(&engine, 1, Some("Custom"), 400, false);

    // One painter for all four paints: the cache and the font set are shared across the registration.
    let mut painter = Painter::new();
    painter.set_font_registry(registry.clone());
    let first_after = paint_on(&mut painter, &after);
    let late_before = paint_on(&mut painter, &before);
    let again_after = paint_on(&mut painter, &after);
    assert_ne!(first_after, late_before, "the registration changes the text");
    assert_eq!(late_before, paint_with(&registry, &before), "a frame built before it paints as it did");
    assert_eq!(again_after, first_after, "a frame built after it keeps its fonts");
}

#[test]
fn a_list_built_with_fonts_its_painter_lacks_is_refused() {
    let mut list = DisplayList::new(ListSize::new(8.0, 8.0), 1.0, Rgba::BLACK);
    list.set_fonts(2);
    let mut frame = vec![0; 8 * 8 * 4];
    let error = Painter::new().paint(&list, &mut frame).expect_err("the registry is empty");
    assert_eq!(error, RenderError::Fonts { version: 2, registered: 0 });
    assert_eq!(error.code(), code::FONTS);
}

#[test]
fn an_uninstalled_family_draws_inter_with_system_fonts_on() {
    let registry = Arc::new(FontRegistry::new(true));
    let engine = SkiaTextEngine::with_fonts(registry.clone());
    let missing = text_list(&engine, 0, Some("NoSuchFamilyForNshTests"), 400, false);
    let inter = text_list(&engine, 0, None, 400, false);
    assert_eq!(paint_with(&registry, &missing), paint_with(&registry, &inter));
}

#[test]
fn bundled_weights_and_italic_paint_the_nearest_face_and_a_slant() {
    let registry = Arc::new(FontRegistry::new(false));
    let engine = SkiaTextEngine::new();
    let paint =
        |weight: u16, italic: bool| paint_with(&registry, &text_list(&engine, 0, Some("Inter"), weight, italic));
    assert_eq!(paint(800, false), paint(700, false), "800 takes Bold");
    let (medium, regular, semibold) = (paint(500, false), paint(400, false), paint(600, false));
    assert!(medium == regular || medium == semibold, "500 takes Regular or SemiBold");
    assert_ne!(paint(400, true), paint(400, false), "italic slants the upright face");
}

#[test]
fn a_character_inter_lacks_comes_from_a_registered_font() {
    let registry = Arc::new(FontRegistry::new(false));
    let engine = SkiaTextEngine::with_fonts(registry.clone());
    let line = |content: &str, family: Option<&str>| {
        let style =
            ResolvedTextStyle { font_size: px(40.0), font_family: family.map(FontFamily::new), ..Default::default() };
        let text = AttributedText {
            text: content.to_owned(),
            spans: vec![TextSpan { start: 0, end: content.encode_utf16().count() as u32, style }],
            ..Default::default()
        };
        let prepared = engine.prepare(&text);
        engine.measure(&prepared, None).width.0
    };
    let missing = line("漢", None);
    engine.register_font(CUSTOM_FONT).expect("the font registers");
    let fallback = line("漢", None);
    assert_eq!(fallback, line("M", Some("Custom")), "the registered font's glyph is drawn");
    assert_ne!(fallback, missing, "Inter alone has no glyph for it");
    assert_ne!(line("M", None), fallback, "a character Inter has stays Inter's");
}

#[test]
fn a_frame_paints_with_the_fonts_registered_before_it() {
    let registry = Arc::new(FontRegistry::new(false));
    let engine = SkiaTextEngine::with_fonts(registry.clone());
    let v0 = text_list(&engine, 0, Some("Custom"), 400, false);
    engine.register_font(CUSTOM_FONT).expect("Custom registers");
    let v1 = text_list(&engine, 1, Some("Custom"), 400, false);
    engine.register_font(INTER_SEMIBOLD).expect("SemiBold registers");
    let v2 = text_list(&engine, 2, Some("Custom"), 400, false);

    // One painter moves between versions 2, 0, 1, 2 and 0: each frame paints with the fonts it names.
    let mut painter = Painter::new();
    painter.set_font_registry(registry.clone());
    let frames = [&v2, &v0, &v1, &v2, &v0].map(|list| paint_on(&mut painter, list));
    assert_ne!(frames[0], frames[1], "the registered Custom changes the text");
    assert_eq!(frames[0], frames[2], "a font of another family leaves Custom as it was");
    assert_eq!(frames[1], paint_with(&registry, &v0), "a frame built before the registrations paints as it did");
    assert_eq!(frames[3], frames[0]);
    assert_eq!(frames[4], frames[1]);
}

/// A 2 x 1 image: a red pixel, then a green one. It is drawn with no file behind its key.
fn red_green_pixels(key: &str, rect: Rect, fit: ImageFit, radii: Radii) -> DisplayList {
    let pixels =
        Pixels { width: 2, height: 1, rgba: Arc::new(vec![255, 0, 0, 255, 0, 255, 0, 255]), premultiplied: false };
    let mut list = DisplayList::new(ListSize::new(60.0, 60.0), 1.0, Rgba::BLACK);
    list.push(DisplayItem::Image(ImageItem {
        rect,
        radii,
        key: Arc::from(key),
        data: None,
        fit,
        natural_size: None,
        position_x: AxisPosition::CENTER,
        position_y: AxisPosition::CENTER,
        opacity: 1.0,
        tint: None,
        blur: 0.0,
        pixels: Some(Arc::new(pixels)),
    }));
    list
}

#[test]
fn pixel_images_stretch_into_their_box_and_keep_the_radius() {
    let list = red_green_pixels(
        "nsh-motion-video:stretch",
        Rect::new(10.0, 10.0, 40.0, 40.0),
        ImageFit::Stretch,
        Radii::uniform(8.0),
    );
    // Preload skips a pixel image: its key names no file.
    let mut painter = Painter::new();
    assert!(painter.preload(&list).is_empty());
    let mut frame = vec![0; 60 * 60 * 4];
    painter.paint(&list, &mut frame).unwrap();
    assert_eq!(painter.skipped(), 0);
    assert_eq!(pixel_at(&frame, 60, 15, 30), [255, 0, 0, 255], "the left half of the box is the red pixel");
    assert_eq!(pixel_at(&frame, 60, 45, 30), [0, 255, 0, 255], "the right half is the green pixel");
    // The corner lies outside the 8 px radius (about 9.9 px from the arc's centre).
    assert_eq!(pixel_at(&frame, 60, 11, 11), [0, 0, 0, 255], "the radius cuts the corner");
}

#[test]
fn a_fine_pixel_pattern_downscaled_averages_to_its_mean() {
    // A 400 x 400 checkerboard of 1 px squares, black and white, drawn into a 100 px box: each box pixel covers
    // about 4 x 4 source pixels, so the picture is mid-gray instead of the aliased black or white of a nearest sample.
    let size = 400usize;
    let mut rgba = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let value = if (x + y) % 2 == 0 { 255 } else { 0 };
            rgba.extend_from_slice(&[value, value, value, 255]);
        }
    }
    let mut list = DisplayList::new(ListSize::new(100.0, 100.0), 1.0, Rgba::BLACK);
    list.push(DisplayItem::Image(ImageItem {
        rect: Rect::new(0.0, 0.0, 100.0, 100.0),
        radii: Radii::default(),
        key: Arc::from("nsh-motion-video:checker"),
        data: None,
        fit: ImageFit::Stretch,
        natural_size: None,
        position_x: AxisPosition::CENTER,
        position_y: AxisPosition::CENTER,
        opacity: 1.0,
        tint: None,
        blur: 0.0,
        pixels: Some(Arc::new(Pixels {
            width: size as u32,
            height: size as u32,
            rgba: Arc::new(rgba),
            premultiplied: false,
        })),
    }));
    let mut frame = vec![0; 100 * 100 * 4];
    Painter::new().paint(&list, &mut frame).unwrap();
    for (x, y) in [(20, 20), (50, 50), (75, 30)] {
        let value = pixel_at(&frame, 100, x, y)[0];
        assert!((96..=160).contains(&value), "({x}, {y}) is {value}, not the mean of the checkerboard");
    }
}

#[test]
fn pixel_images_contain_and_letterbox_like_any_image() {
    let list = red_green_pixels(
        "nsh-motion-video:contain",
        Rect::new(10.0, 10.0, 40.0, 40.0),
        ImageFit::Contain,
        Radii::default(),
    );
    let mut frame = vec![0; 60 * 60 * 4];
    let mut painter = Painter::new();
    painter.paint(&list, &mut frame).unwrap();
    // Contain fits 2 x 1 into 40 x 40 as 40 x 20, centered: y 20..40.
    assert_eq!(pixel_at(&frame, 60, 15, 30), [255, 0, 0, 255], "the fitted image's left half");
    assert_eq!(pixel_at(&frame, 60, 25, 15), [0, 0, 0, 255], "above the fitted image is letterbox background");
}

#[test]
fn a_registered_face_of_a_bundled_family_paints_at_its_weight() {
    let mut bold_as_regular = include_bytes!("../fonts/Inter-Bold.ttf").to_vec();
    // The same edit as the text engine test: OS/2 weight class 400, head bold bit cleared.
    let tables = u16::from_be_bytes([bold_as_regular[4], bold_as_regular[5]]) as usize;
    let table = |tag: &[u8; 4]| {
        (0..tables)
            .map(|index| 12 + index * 16)
            .find(|&record| &bold_as_regular[record..record + 4] == tag)
            .map(|record| u32::from_be_bytes(bold_as_regular[record + 8..record + 12].try_into().unwrap()) as usize)
            .expect("the table is present")
    };
    let (os2, head) = (table(b"OS/2"), table(b"head"));
    bold_as_regular[os2 + 4..os2 + 6].copy_from_slice(&400u16.to_be_bytes());
    let style = u16::from_be_bytes([bold_as_regular[head + 44], bold_as_regular[head + 45]]) & !1;
    bold_as_regular[head + 44..head + 46].copy_from_slice(&style.to_be_bytes());

    let registry = Arc::new(FontRegistry::new(false));
    registry.register(&bold_as_regular).expect("the face registers");
    let engine = SkiaTextEngine::with_fonts(registry.clone());
    let registered = text_list(&engine, 1, Some("Inter"), 400, false);
    let bold = text_list(&engine, 1, Some("Inter"), 700, false);
    let (registered, bold) = (paint_with(&registry, &registered), paint_with(&registry, &bold));
    if cfg!(windows) {
        let regular =
            paint_with(&Arc::new(FontRegistry::new(false)), &text_list(&SkiaTextEngine::new(), 0, None, 400, false));
        let apart = |a: &[u8], b: &[u8]| -> u64 { a.iter().zip(b).map(|(a, b)| u64::from(a.abs_diff(*b))).sum() };
        assert!(apart(&registered, &bold) * 4 < apart(&registered, &regular), "the registered face is the bold one");
    } else {
        assert_eq!(registered, bold);
    }
}

#[test]
fn premultiplied_pixels_are_composited_as_premultiplied() {
    // Half-transparent red, premultiplied, over white: the red is 128 and the white shows through by 127.
    let pixels = Pixels { width: 1, height: 1, rgba: Arc::new(vec![128, 0, 0, 128]), premultiplied: true };
    let mut list = plain(Rgba::WHITE, 4.0);
    list.push(DisplayItem::Image(ImageItem {
        rect: Rect::new(0.0, 0.0, 4.0, 4.0),
        radii: Radii::uniform(0.0),
        key: Arc::from("gpu:premultiplied"),
        data: None,
        fit: ImageFit::Stretch,
        natural_size: None,
        position_x: AxisPosition::CENTER,
        position_y: AxisPosition::CENTER,
        opacity: 1.0,
        tint: None,
        blur: 0.0,
        pixels: Some(Arc::new(pixels)),
    }));
    let mut frame = vec![0; 4 * 4 * 4];
    Painter::new().paint(&list, &mut frame).unwrap();
    assert_near(pixel_at(&frame, 4, 2, 2), [255, 127, 127, 255], 1);
}

#[test]
fn a_stop_outside_the_range_shapes_the_colors_at_the_ends() {
    // The stops are red at -0.5 and transparent green at 1.5, so the ends are a quarter and three quarters
    // of the way between them. CSS interpolates premultiplied: the green adds no green to the red.
    let mut list = plain(Rgba::BLACK, 100.0);
    list.push(DisplayItem::FillRect {
        rect: Rect::new(0.0, 0.0, 100.0, 100.0),
        paint: Paint::Linear(LinearGradient {
            start: Point::new(0.0, 0.0),
            end: Point::new(100.0, 0.0),
            stops: vec![
                GradientStop::new(-0.5, Rgba::new(255, 0, 0, 255)),
                GradientStop::new(1.5, Rgba::new(0, 255, 0, 0)),
            ],
            repeat: None,
        }),
    });
    let frame = paint_any(&list);
    // Alpha 0.75 of red over black at the left edge, 0.25 at the right; no green either way.
    assert_near(pixel_at(&frame, 100, 0, 50), [191, 0, 0, 255], 4);
    assert_near(pixel_at(&frame, 100, 99, 50), [64, 0, 0, 255], 4);
}

/// CSS plus-darker on premultiplied colors, straight in and out: alpha min(1, as + ab), color
/// max(0, min(1, as + ab) - ((as - cs) + (ab - cb))).
fn plus_darker_formula(dst: [f32; 4], src: [f32; 4]) -> [f32; 4] {
    let (sa, da) = (src[3], dst[3]);
    let alpha = (sa + da).min(1.0);
    let premultiplied = |c: usize| (alpha - ((sa - src[c] * sa) + (da - dst[c] * da))).max(0.0);
    [premultiplied(0) / alpha, premultiplied(1) / alpha, premultiplied(2) / alpha, alpha]
}

#[test]
fn plus_darker_blends_as_css_defines_it() {
    // Opaque colors give max(0, Cs + Cb - 1); the half-transparent cases take the premultiplied form.
    let cases: [([u8; 4], [u8; 4]); 3] = [
        ([200, 100, 50, 255], [100, 150, 200, 255]),
        ([200, 100, 50, 128], [100, 150, 200, 128]),
        ([200, 100, 50, 255], [100, 150, 200, 128]),
    ];
    for (dst, src) in cases {
        let mut list = plain(Rgba::TRANSPARENT, 100.0);
        list.push(DisplayItem::FillRect {
            rect: Rect::new(0.0, 0.0, 100.0, 100.0),
            paint: Paint::solid(Rgba::new(dst[0], dst[1], dst[2], dst[3])),
        });
        list.push(DisplayItem::SaveLayerBlend { alpha: 1.0, blend: LayerBlend::Css(nsh_core::BlendMode::PlusDarker) });
        list.push(DisplayItem::FillRect {
            rect: Rect::new(0.0, 0.0, 100.0, 100.0),
            paint: Paint::solid(Rgba::new(src[0], src[1], src[2], src[3])),
        });
        list.push(DisplayItem::Restore);
        let frame = paint_any(&list);
        let expected = plus_darker_formula(dst.map(|c| f32::from(c) / 255.0), src.map(|c| f32::from(c) / 255.0))
            .map(|c| (c * 255.0).round() as u8);
        assert_near(pixel_at(&frame, 100, 50, 50), expected, 3);
    }
}

#[test]
fn a_variable_font_paints_each_weight_it_has() {
    // The macOS system font has a weight axis. The test reads it where it is installed and skips elsewhere;
    // its bytes are never copied into the repository.
    let Ok(bytes) = std::fs::read("/System/Library/Fonts/SFNS.ttf") else {
        eprintln!("skipped: /System/Library/Fonts/SFNS.ttf is not installed");
        return;
    };
    let family = nsh_core::font_family(&bytes).expect("the system font names a family");
    let registry = Arc::new(FontRegistry::new(false));
    registry.register(&bytes).expect("the face registers");
    let engine = SkiaTextEngine::with_fonts(registry.clone());
    // 300 and 500 are both under the weight where Skia emboldens a face itself, so only the wght axis differs.
    let at_weight = |weight: u16| paint_with(&registry, &text_list(&engine, 1, Some(&family), weight, false));
    assert_ne!(at_weight(300), at_weight(500), "weights 300 and 500 are different outlines of the variable font");
}

#[test]
fn a_backdrop_filter_in_a_translucent_group_samples_only_the_group() {
    // An opacity below 1 makes the group the backdrop root (filter-effects-2): its blur sees what is drawn
    // inside the group, which is nothing here, so the red | blue page behind shows unchanged. Sampling the page
    // instead would blur its seam into the group.
    let seam_page = |group: bool| {
        let mut list = plain(Rgba::BLACK, 100.0);
        list.push(solid_rect(0.0, 0.0, 50.0, 100.0, Rgba::new(255, 0, 0, 255)));
        list.push(solid_rect(50.0, 0.0, 50.0, 100.0, Rgba::new(0, 0, 255, 255)));
        if group {
            list.push(DisplayItem::SaveLayerAlpha { alpha: 0.5 });
            list.push(DisplayItem::Save);
            list.push(DisplayItem::ClipRect(Rect::new(0.0, 0.0, 100.0, 100.0)));
            list.push(DisplayItem::BackdropFilter { filters: vec![LayerFilter::Blur { sigma: 4.0 }], alpha: 1.0 });
            list.push(DisplayItem::Restore);
            list.push(DisplayItem::Restore);
        }
        paint_any(&list)
    };
    assert_eq!(seam_page(true), seam_page(false), "the group's backdrop is its own, empty, layer");
    assert_eq!(pixel_at(&seam_page(true), 100, 49, 50), [255, 0, 0, 255], "the seam is not blurred");
}

#[test]
fn a_registered_variable_font_leaves_inter_text_unchanged() {
    // Inter is the first family of this text, so the variable font must not change how it is laid out or drawn.
    let Ok(bytes) = std::fs::read("/System/Library/Fonts/SFNS.ttf") else {
        eprintln!("skipped: /System/Library/Fonts/SFNS.ttf is not installed");
        return;
    };
    let plain_registry = Arc::new(FontRegistry::new(false));
    let plain = text_list(&SkiaTextEngine::new(), 0, None, 400, false);
    let with_registry = Arc::new(FontRegistry::new(false));
    with_registry.register(&bytes).expect("the face registers");
    let with_engine = SkiaTextEngine::with_fonts(with_registry.clone());
    let with = text_list(&with_engine, 1, None, 400, false);
    assert_eq!(paint_with(&plain_registry, &plain), paint_with(&with_registry, &with));
}

/// The pixels of a 100 x 100 list: a linear gradient from x = 0 to x = 100 over black.
fn linear_across(stops: Vec<GradientStop>) -> Vec<u8> {
    let mut list = plain(Rgba::BLACK, 100.0);
    list.push(DisplayItem::FillRect {
        rect: Rect::new(0.0, 0.0, 100.0, 100.0),
        paint: Paint::Linear(LinearGradient {
            start: Point::new(0.0, 0.0),
            end: Point::new(100.0, 0.0),
            stops,
            repeat: None,
        }),
    });
    paint_any(&list)
}

#[test]
fn a_css_gradient_interpolates_premultiplied() {
    // Red to transparent over white: premultiplied, the middle is half red over white, which is (255, 128, 128).
    let mut list = plain(Rgba::WHITE, 100.0);
    list.push(DisplayItem::FillRect {
        rect: Rect::new(0.0, 0.0, 100.0, 100.0),
        paint: Paint::Linear(LinearGradient {
            start: Point::new(0.0, 0.0),
            end: Point::new(100.0, 0.0),
            stops: vec![GradientStop::new(0.0, Rgba::new(255, 0, 0, 255)), GradientStop::new(1.0, Rgba::TRANSPARENT)],
            repeat: None,
        }),
    });
    assert_near(pixel_at(&paint_any(&list), 100, 50, 50), [255, 128, 128, 255], 3);
}

#[test]
fn a_gradient_with_every_stop_below_zero_shows_its_last_color() {
    let frame = linear_across(vec![
        GradientStop::new(-0.5, Rgba::new(255, 0, 0, 255)),
        GradientStop::new(-0.2, Rgba::new(0, 0, 255, 255)),
    ]);
    assert_near(pixel_at(&frame, 100, 50, 50), [0, 0, 255, 255], 3);
}

#[test]
fn a_gradient_with_every_stop_above_one_shows_its_first_color() {
    let frame = linear_across(vec![
        GradientStop::new(1.2, Rgba::new(255, 0, 0, 255)),
        GradientStop::new(1.5, Rgba::new(0, 0, 255, 255)),
    ]);
    assert_near(pixel_at(&frame, 100, 50, 50), [255, 0, 0, 255], 3);
}

#[test]
fn a_gradient_with_one_stop_is_that_color_everywhere() {
    let frame = linear_across(vec![GradientStop::new(0.5, Rgba::new(0, 255, 0, 255))]);
    assert_near(pixel_at(&frame, 100, 10, 50), [0, 255, 0, 255], 3);
    assert_near(pixel_at(&frame, 100, 90, 50), [0, 255, 0, 255], 3);
}

#[test]
fn stops_at_exactly_zero_and_one_are_the_two_ends() {
    let frame = linear_across(vec![
        GradientStop::new(0.0, Rgba::new(255, 0, 0, 255)),
        GradientStop::new(1.0, Rgba::new(0, 0, 255, 255)),
    ]);
    assert_near(pixel_at(&frame, 100, 0, 50), [255, 0, 0, 255], 3);
    assert_near(pixel_at(&frame, 100, 99, 50), [0, 0, 255, 255], 3);
}

#[test]
fn a_run_after_an_attachment_keeps_its_own_color() {
    // Red "a", a 10 x 10 attachment, then blue "b": no red may sit to the right of the blue.
    let engine = SkiaTextEngine::new();
    let red = ResolvedTextStyle { font_size: px(40.0), color: Color::rgba(255, 0, 0, 255), ..Default::default() };
    let blue = ResolvedTextStyle { color: Color::rgba(0, 0, 255, 255), ..red };
    let mut text = AttributedText::default();
    text.push("a", red);
    text.push_attachment(Size::new(px(10.0), px(10.0)), blue);
    text.push("b", blue);
    let prepared = engine.prepare(&text);
    let layout = engine.layout(&prepared, Size::new(px(200.0), px(60.0)));
    let mut list = DisplayList::new(ListSize::new(200.0, 60.0), 1.0, Rgba::BLACK);
    list.push(DisplayItem::Text(TextItem {
        origin: Point::new(0.0, 0.0),
        size: ListSize::new(200.0, 60.0),
        scale: 1.0,
        layout,
        text: Arc::new(text),
        color: None,
        opacity: 1.0,
        center_y: false,
    }));
    let frame = paint_any(&list);
    let columns = |is_color: fn([u8; 4]) -> bool| -> Vec<u32> {
        (0..200).filter(|&x| (0..60).any(|y| is_color(pixel_at(&frame, 200, x, y)))).collect()
    };
    let reds = columns(|p| p[0] > 200 && p[2] < 60);
    let blues = columns(|p| p[2] > 200 && p[0] < 60);
    assert!(!reds.is_empty() && !blues.is_empty(), "both runs are drawn");
    assert!(reds.last() < blues.first(), "red {reds:?} must stay left of blue {blues:?}");
}

const VARIABLE_FONT: &str = "/System/Library/Fonts/SFNS.ttf";

/// The frame of `text` painted white over black, laid out with the fonts of `registry`.
fn paragraph_frame(registry: &Arc<FontRegistry>, text: AttributedText) -> Vec<u8> {
    let engine = SkiaTextEngine::with_fonts(registry.clone());
    let prepared = engine.prepare(&text);
    let layout = engine.layout(&prepared, Size::new(px(320.0), px(100.0)));
    let mut list = DisplayList::new(ListSize::new(320.0, 100.0), 1.0, Rgba::BLACK);
    list.push(DisplayItem::Text(TextItem {
        origin: Point::new(0.0, 0.0),
        size: ListSize::new(320.0, 100.0),
        scale: 1.0,
        layout,
        text: Arc::new(text),
        color: Some(Rgba::WHITE),
        opacity: 1.0,
        center_y: false,
    }));
    paint_with(registry, &list)
}

/// The red channel summed over a frame: for white ink on black, the total coverage.
fn ink(frame: &[u8]) -> f64 {
    frame.iter().step_by(4).map(|&r| f64::from(r)).sum()
}

#[test]
fn an_italic_run_keeps_its_slant_after_a_variable_font_run() {
    // The first run is in the variable font. The italic run after it must be slanted as it is alone.
    let Ok(bytes) = std::fs::read(VARIABLE_FONT) else {
        eprintln!("skipped: {VARIABLE_FONT} is not installed");
        return;
    };
    let family = nsh_core::font_family(&bytes).expect("the system font names a family");
    let registry = Arc::new(FontRegistry::new(false));
    registry.register(&bytes).expect("the face registers");
    let style = |family: Option<&str>, italic: bool| ResolvedTextStyle {
        font_size: px(40.0),
        italic,
        font_family: family.map(FontFamily::new),
        ..Default::default()
    };
    let mut plain = AttributedText::default();
    plain.push("world", style(None, true));
    let mut mixed = AttributedText::default();
    mixed.push("\u{200B}", style(Some(family.as_str()), false));
    mixed.push("world", style(None, true));
    assert_eq!(paragraph_frame(&registry, mixed), paragraph_frame(&registry, plain));
}

#[test]
fn a_variable_font_is_not_emboldened_past_the_weight_where_skia_fakes_bold() {
    // Skia emboldens a wanted weight of 600 or more that is 200 above its face, by about a fifth of the ink. The wght
    // axis carries the weight here, so 590 and 600 are nearly the same picture and 900 is the heaviest.
    let Ok(bytes) = std::fs::read(VARIABLE_FONT) else {
        eprintln!("skipped: {VARIABLE_FONT} is not installed");
        return;
    };
    let family = nsh_core::font_family(&bytes).expect("the system font names a family");
    let registry = Arc::new(FontRegistry::new(false));
    registry.register(&bytes).expect("the face registers");
    let at_weight = |weight: u16| {
        let mut text = AttributedText::default();
        text.push(
            "IIII",
            ResolvedTextStyle {
                font_size: px(40.0),
                font_weight: weight,
                font_family: Some(FontFamily::new(family.as_str())),
                ..Default::default()
            },
        );
        ink(&paragraph_frame(&registry, text))
    };
    let (below, at, heaviest) = (at_weight(590), at_weight(600), at_weight(900));
    assert!((at - below).abs() <= 0.05 * below, "weight 590 has {below} of ink, 600 has {at}");
    assert!(heaviest > 1.1 * at, "weight 600 has {at} of ink, 900 has {heaviest}");
}

/// One list with Custom text and Inter Bold text, so a painter must draw both registered and bundled faces.
fn shared_font_list(engine: &SkiaTextEngine) -> DisplayList {
    let mut list = DisplayList::new(ListSize::new(320.0, 160.0), 1.0, Rgba::BLACK);
    list.set_fonts(1);
    for (family, weight, y) in [(Some("custom"), 400, 10.0), (Some("Inter"), 700, 80.0)] {
        let mut text = text_list(engine, 1, family, weight, false);
        let DisplayItem::Text(item) = &mut text.items_mut()[0] else { unreachable!("text_list pushes text") };
        item.origin = Point::new(10.0, y);
        list.push(text.items()[0].clone());
    }
    list
}

/// Paints `list` into a 320x160 frame, as the tests of shared fonts do.
fn paint_shared(painter: &mut Painter, list: &DisplayList) -> Vec<u8> {
    let mut frame = vec![0; 320 * 160 * 4];
    painter.paint(list, &mut frame).expect("paint");
    frame
}

#[test]
fn painters_on_many_threads_draw_shared_fonts_identically() {
    let registry = Arc::new(FontRegistry::new(false));
    registry.register(CUSTOM_FONT).expect("a font");
    let engine = SkiaTextEngine::with_fonts(registry.clone());
    let list = shared_font_list(&engine);
    let mut painter = Painter::new();
    painter.set_font_registry(registry.clone());
    let expected = paint_shared(&mut painter, &list);
    assert!(expected.chunks(4).any(|pixel| pixel[0] > 200), "the text is painted");
    assert!(expected.chunks(4).any(|pixel| pixel != &expected[..4]), "the picture is not one flat colour");

    let barrier = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let (registry, barrier, list) = (registry.clone(), &barrier, list.clone());
                scope.spawn(move || {
                    // Painter is not Send: each thread makes its own, then they all paint at once.
                    let mut painter = Painter::new();
                    painter.set_font_registry(registry);
                    barrier.wait();
                    paint_shared(&mut painter, &list)
                })
            })
            .collect();
        for handle in handles {
            assert!(handle.join().expect("painter thread") == expected, "a thread drew the fonts differently");
        }
    });
}

#[cfg(target_os = "macos")]
#[test]
fn a_character_no_registered_font_has_is_drawn_by_a_system_font() {
    let registry = Arc::new(FontRegistry::new(false));
    let engine = SkiaTextEngine::with_fonts(registry.clone());
    let han = paint_with(&registry, &styled_list(&engine, "漢", 0, None, 400, false));
    let box_only = paint_with(&registry, &styled_list(&engine, "\u{10FFFE}", 0, None, 400, false));
    assert!(han.chunks(4).any(|pixel| pixel[0] > 200), "the character is painted");
    assert_ne!(han, box_only, "a system font draws it; U+10FFFE, which no font has, stays a box");
}

#[test]
fn painters_on_many_threads_draw_system_fallback_text_identically() {
    let registry = Arc::new(FontRegistry::new(false));
    let engine = SkiaTextEngine::with_fonts(registry.clone());
    let list = styled_list(&engine, "漢字 text", 0, None, 400, false);
    let mut painter = Painter::new();
    painter.set_font_registry(registry.clone());
    let expected = paint_on(&mut painter, &list);

    let barrier = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let (registry, barrier, list) = (registry.clone(), &barrier, list.clone());
                scope.spawn(move || {
                    let mut painter = Painter::new();
                    painter.set_font_registry(registry);
                    barrier.wait();
                    paint_on(&mut painter, &list)
                })
            })
            .collect();
        for handle in handles {
            assert!(handle.join().expect("painter thread") == expected, "a thread drew the fallback text differently");
        }
    });
}
