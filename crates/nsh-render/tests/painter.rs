use std::{path::PathBuf, sync::Arc};

use nsh_core::{
    AttributedText, Color, ResolvedTextStyle, TextAlign, TextBackground, TextEngine, TextSpan,
    geometry::{Points, Size, px},
};
use nsh_media::{Frame, FrameSize, write_png};
use nsh_render::{Painter, RenderError, SkiaTextEngine, SkiaTextLayout, code};
use nsh_scene::{
    DisplayItem, DisplayList,
    display::{
        AxisPosition, BorderStroke, ConicGradient, GradientStop, ImageFit, ImageItem, LinearGradient, Paint, Point,
        RadialGradient, Radii, Rect, Rgba, Shadow, Size as ListSize, TextItem,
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
    }));
    let mut painter = Painter::new();
    let errors = painter.preload(&list);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code(), code::IMAGE_DECODE);
    let mut out = vec![0; WIDTH as usize * HEIGHT as usize * 4];
    painter.paint(&list, &mut out).unwrap();
    assert_eq!(painter.skipped(), 1);
}

#[test]
fn writes_the_evidence_still() {
    let list = sample_list();
    let frame = paint(&list);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/evidence/render-basic.png");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let frame = Frame::new(FrameSize::new(WIDTH, HEIGHT), frame).unwrap();
    write_png(&path, &frame).unwrap();
    assert!(path.is_file());
    println!("wrote {}", path.display());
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
        }),
    });
    let mut heading = text_item_in("Centered nowrap heading", 28.0, Layout::nowrap(TextAlign::Center), 440.0, 40.0);
    heading.origin = Point::new(20.0, 192.0);
    list.push(DisplayItem::Text(heading));
    let frame = paint_any(&list);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/evidence/render-gradients.png");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let frame = Frame::new(FrameSize::new(480, 240), frame).unwrap();
    write_png(&path, &frame).unwrap();
    assert!(path.is_file());
    println!("wrote {}", path.display());
}
