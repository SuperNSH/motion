use std::{
    f32::consts::{FRAC_PI_2, TAU},
    path::PathBuf,
    sync::Arc,
};

use nsh_core::{
    Color,
    canvas::{
        CanvasFont, CanvasGradient, CanvasImage, CanvasOp, CanvasTextAlign, Composite, Drawing, FillRule, Num,
        Paint as CanvasPaint, PathOp,
    },
    geometry::{Bounds, Percentage, Points, Radians, ScaledPixels, Size as GSize, point},
};
use nsh_render::{Painter, code};
use nsh_scene::{
    DisplayItem, DisplayList,
    display::{
        AxisPosition, CanvasItem, CanvasValue, ImageFit, ImageItem, Matrix, Paint, Radii, Rect, Rgba, Size as ListSize,
    },
};

const WIDTH: u32 = 100;
const HEIGHT: u32 = 100;

fn n(value: f32) -> Num {
    Num::Const(value)
}

fn rgb(r: u8, g: u8, b: u8) -> CanvasPaint {
    CanvasPaint::Color(Color::rgba(r, g, b, 255))
}

fn white() -> CanvasPaint {
    rgb(255, 255, 255)
}

fn drawing(ops: Vec<CanvasOp>) -> Drawing {
    Drawing { ops, ..Default::default() }
}

fn item(size: f32, pixel_ratio: f32, rtl: bool, drawing: Drawing) -> CanvasItem {
    CanvasItem { size: ListSize::new(size, size), pixel_ratio, drawing: Arc::new(drawing), slots: Vec::new(), rtl }
}

fn canvas_list(background: Option<Rgba>, canvas: Drawing) -> DisplayList {
    let mut list = DisplayList::new(ListSize::new(WIDTH as f32, HEIGHT as f32), 1.0, Rgba::BLACK);
    if let Some(color) = background {
        list.push(DisplayItem::FillRect {
            rect: Rect::new(0.0, 0.0, WIDTH as f32, HEIGHT as f32),
            paint: Paint::solid(color),
        });
    }
    list.push(DisplayItem::Canvas(Box::new(item(WIDTH as f32, 1.0, false, canvas))));
    list
}

fn paint(list: &DisplayList) -> Vec<u8> {
    let mut painter = Painter::new();
    assert!(painter.preload(list).is_empty());
    let mut out = vec![0; WIDTH as usize * HEIGHT as usize * 4];
    painter.paint(list, &mut out).expect("paint");
    out
}

fn pixel(frame: &[u8], x: u32, y: u32) -> [u8; 4] {
    let index = ((y * WIDTH + x) * 4) as usize;
    [frame[index], frame[index + 1], frame[index + 2], frame[index + 3]]
}

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];

fn assert_channels_near(actual: [u8; 4], expected: [u8; 4], tolerance: i32) {
    for (a, e) in actual.iter().zip(expected.iter()) {
        assert!(
            (i32::from(*a) - i32::from(*e)).abs() <= tolerance,
            "pixel {actual:?} is not within {tolerance} of {expected:?}"
        );
    }
}

fn is_ink(pixel: [u8; 4]) -> bool {
    pixel[0] > 100 || pixel[1] > 100 || pixel[2] > 100
}

fn assets(name: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("canvas-assets-{name}"));
    let images = root.join("images");
    std::fs::create_dir_all(&images).unwrap();
    let mut surface = skia_safe::surfaces::raster_n32_premul((8, 8)).unwrap();
    surface.canvas().clear(skia_safe::Color::BLUE);
    let mut red = skia_safe::Paint::default();
    red.set_color(skia_safe::Color::RED);
    surface.canvas().draw_rect(skia_safe::Rect::new(0.0, 0.0, 4.0, 8.0), &red);
    let png = surface.image_snapshot().encode(None, skia_safe::EncodedImageFormat::PNG, 100).expect("png");
    std::fs::write(images.join("split.png"), png.as_bytes()).unwrap();
    std::fs::write(images.join("split.svg"), SPLIT_SVG).unwrap();
    root
}

const SPLIT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 10 10"><rect width="5" height="10" fill="#ff0000"/></svg>"##;

fn painter_with(root: PathBuf) -> Painter {
    let mut painter = Painter::new();
    painter.set_asset_root(Some(root));
    painter
}

fn draw_image(uri: &str, source: Option<Bounds<ScaledPixels>>, dest: [f32; 4]) -> CanvasOp {
    CanvasOp::DrawImage { image: CanvasImage { uri: Arc::from(uri) }, source, dest: dest.map(n) }
}

#[test]
fn fill_rect_paints_exact_pixels() {
    let frame = paint(&canvas_list(
        None,
        drawing(vec![CanvasOp::FillStyle(rgb(255, 0, 0)), CanvasOp::FillRect([n(10.0), n(10.0), n(20.0), n(20.0)])]),
    ));
    assert_eq!(pixel(&frame, 10, 10), RED, "first pixel of the rectangle");
    assert_eq!(pixel(&frame, 29, 29), RED, "last pixel of the rectangle");
    assert_eq!(pixel(&frame, 9, 10), BLACK, "one pixel left of it");
    assert_eq!(pixel(&frame, 30, 30), BLACK, "one pixel past it");
}

#[test]
fn stroke_width_is_the_line_width_centered_on_the_path() {
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::LineWidth(n(4.0)),
            CanvasOp::StrokeStyle(white()),
            CanvasOp::StrokeRect([n(20.0), n(20.0), n(40.0), n(40.0)]),
        ]),
    ));
    assert_eq!(pixel(&frame, 19, 30), WHITE, "inside the stroke, left of the edge");
    assert_eq!(pixel(&frame, 21, 30), WHITE, "inside the stroke, right of the edge");
    assert_eq!(pixel(&frame, 16, 30), BLACK, "outside the stroke");
    assert_eq!(pixel(&frame, 24, 30), BLACK, "inside the rectangle, past the stroke");
}

fn ring(rule: FillRule) -> Drawing {
    drawing(vec![
        CanvasOp::FillStyle(white()),
        CanvasOp::BeginPath,
        CanvasOp::Path(PathOp::Rect([n(10.0), n(10.0), n(80.0), n(80.0)])),
        CanvasOp::Path(PathOp::Rect([n(30.0), n(30.0), n(40.0), n(40.0)])),
        CanvasOp::Fill(None, rule),
    ])
}

#[test]
fn a_hole_is_unfilled_under_evenodd_and_filled_under_nonzero() {
    let nonzero = paint(&canvas_list(None, ring(FillRule::NonZero)));
    assert_eq!(pixel(&nonzero, 50, 50), WHITE, "nonzero fills the inner rectangle too");
    let evenodd = paint(&canvas_list(None, ring(FillRule::EvenOdd)));
    assert_eq!(pixel(&evenodd, 50, 50), BLACK, "evenodd leaves the inner rectangle empty");
    assert_eq!(pixel(&evenodd, 20, 20), WHITE, "the ring is filled");
}

#[test]
fn a_transform_between_two_line_tos_does_not_move_the_earlier_point() {
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::FillStyle(white()),
            CanvasOp::BeginPath,
            CanvasOp::Path(PathOp::MoveTo(n(10.0), n(10.0))),
            CanvasOp::Path(PathOp::LineTo(n(50.0), n(10.0))),
            CanvasOp::Translate(n(0.0), n(30.0)),
            CanvasOp::Path(PathOp::LineTo(n(50.0), n(10.0))),
            CanvasOp::Path(PathOp::Close),
            CanvasOp::Fill(None, FillRule::NonZero),
        ]),
    ));
    assert_eq!(pixel(&frame, 30, 20), WHITE, "inside the triangle");
    assert_eq!(pixel(&frame, 20, 35), BLACK, "outside it, left of the slanted edge");
}

#[test]
fn save_and_restore_keep_the_fill_style() {
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::FillStyle(rgb(255, 0, 0)),
            CanvasOp::Save,
            CanvasOp::FillStyle(rgb(0, 0, 255)),
            CanvasOp::FillRect([n(0.0), n(0.0), n(10.0), n(10.0)]),
            CanvasOp::Restore,
            CanvasOp::FillRect([n(20.0), n(0.0), n(10.0), n(10.0)]),
        ]),
    ));
    assert_eq!(pixel(&frame, 5, 5), BLUE, "fill inside the save");
    assert_eq!(pixel(&frame, 25, 5), RED, "the restored fill");
}

#[test]
fn a_clip_applies_until_it_is_restored() {
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::Save,
            CanvasOp::BeginPath,
            CanvasOp::Path(PathOp::Rect([n(0.0), n(0.0), n(20.0), n(20.0)])),
            CanvasOp::Clip(None, FillRule::NonZero),
            CanvasOp::FillStyle(white()),
            CanvasOp::FillRect([n(0.0), n(0.0), n(50.0), n(50.0)]),
            CanvasOp::Restore,
        ]),
    ));
    assert_eq!(pixel(&frame, 10, 10), WHITE, "inside the clip");
    assert_eq!(pixel(&frame, 30, 30), BLACK, "outside the clip");
}

#[test]
fn a_clip_with_a_path_argument_clips_to_that_path() {
    let rect = Arc::from(vec![PathOp::Rect([n(0.0), n(0.0), n(20.0), n(20.0)])]);
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::Save,
            CanvasOp::Clip(Some(rect), FillRule::NonZero),
            CanvasOp::FillStyle(white()),
            CanvasOp::FillRect([n(0.0), n(0.0), n(50.0), n(50.0)]),
            CanvasOp::Restore,
        ]),
    ));
    assert_eq!(pixel(&frame, 10, 10), WHITE, "inside the path");
    assert_eq!(pixel(&frame, 30, 30), BLACK, "outside the path");
}

#[test]
fn global_alpha_blends_over_what_is_behind() {
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::GlobalAlpha(n(0.5)),
            CanvasOp::FillStyle(white()),
            CanvasOp::FillRect([n(0.0), n(0.0), n(50.0), n(50.0)]),
        ]),
    ));
    assert_channels_near(pixel(&frame, 10, 10), [128, 128, 128, 255], 2);
}

#[test]
fn a_linear_gradient_runs_between_its_points() {
    let mut gradient = CanvasGradient::linear(point(Points(0.0), Points(0.0)), point(Points(100.0), Points(0.0)));
    gradient.stops =
        vec![(Percentage(0.0), Color::rgba(0, 0, 0, 255)), (Percentage(1.0), Color::rgba(255, 255, 255, 255))];
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::FillStyle(CanvasPaint::Gradient(Arc::new(gradient))),
            CanvasOp::FillRect([n(0.0), n(0.0), n(100.0), n(10.0)]),
        ]),
    ));
    assert!(pixel(&frame, 5, 5)[0] < 40, "dark at the start: {:?}", pixel(&frame, 5, 5));
    assert!(pixel(&frame, 95, 5)[0] > 215, "bright at the end: {:?}", pixel(&frame, 95, 5));
}

#[test]
fn a_radial_gradient_runs_from_its_inner_circle_to_its_outer_one() {
    let mut gradient = CanvasGradient::radial(
        point(Points(50.0), Points(50.0)),
        Points(0.0),
        point(Points(50.0), Points(50.0)),
        Points(50.0),
    );
    gradient.stops =
        vec![(Percentage(0.0), Color::rgba(255, 0, 0, 255)), (Percentage(1.0), Color::rgba(0, 0, 255, 255))];
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::FillStyle(CanvasPaint::Gradient(Arc::new(gradient))),
            CanvasOp::FillRect([n(0.0), n(0.0), n(100.0), n(100.0)]),
        ]),
    ));
    assert!(pixel(&frame, 50, 50)[0] > 240, "red at the center: {:?}", pixel(&frame, 50, 50));
    let far = pixel(&frame, 95, 50);
    assert!(far[2] > 200 && far[0] < 40, "blue at radius 45 of 50: {far:?}");
}

#[test]
fn a_conic_gradient_turns_from_its_start_angle() {
    let mut gradient = CanvasGradient::conic(Radians(0.0), point(Points(50.0), Points(50.0)));
    gradient.stops =
        vec![(Percentage(0.0), Color::rgba(255, 0, 0, 255)), (Percentage(0.5), Color::rgba(0, 0, 255, 255))];
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::FillStyle(CanvasPaint::Gradient(Arc::new(gradient))),
            CanvasOp::FillRect([n(0.0), n(0.0), n(100.0), n(100.0)]),
        ]),
    ));
    let start = pixel(&frame, 80, 51);
    assert!(start[0] > 200 && start[2] < 60, "red just past the start angle: {start:?}");
    let half = pixel(&frame, 20, 49);
    assert!(half[2] > 200 && half[0] < 60, "blue at half a turn: {half:?}");
}

#[test]
fn a_conic_gradient_with_a_start_angle_starts_there() {
    let mut gradient = CanvasGradient::conic(Radians(FRAC_PI_2), point(Points(50.0), Points(50.0)));
    gradient.stops =
        vec![(Percentage(0.0), Color::rgba(255, 0, 0, 255)), (Percentage(0.5), Color::rgba(0, 0, 255, 255))];
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::FillStyle(CanvasPaint::Gradient(Arc::new(gradient))),
            CanvasOp::FillRect([n(0.0), n(0.0), n(100.0), n(100.0)]),
        ]),
    ));
    let start = pixel(&frame, 49, 82);
    assert!(start[0] > 200 && start[2] < 60, "red below the center, where the start angle is: {start:?}");
    let half = pixel(&frame, 50, 18);
    assert!(half[2] > 200 && half[0] < 60, "blue above it, half a turn on: {half:?}");
}

#[test]
fn destination_out_leaves_the_background_behind_the_canvas() {
    let frame = paint(&canvas_list(
        Some(Rgba::new(0, 255, 0, 255)),
        drawing(vec![
            CanvasOp::FillStyle(white()),
            CanvasOp::FillRect([n(0.0), n(0.0), n(50.0), n(50.0)]),
            CanvasOp::Composite(Composite::DestinationOut),
            CanvasOp::FillRect([n(0.0), n(0.0), n(25.0), n(25.0)]),
        ]),
    ));
    assert_eq!(pixel(&frame, 10, 10), GREEN, "the background shows where the canvas erased itself");
    assert_eq!(pixel(&frame, 30, 30), WHITE, "the canvas keeps what it did not erase");
}

#[test]
fn destination_in_keeps_only_the_shape_across_the_whole_clip() {
    let frame = paint(&canvas_list(
        Some(Rgba::new(0, 255, 0, 255)),
        drawing(vec![
            CanvasOp::FillStyle(white()),
            CanvasOp::FillRect([n(0.0), n(0.0), n(100.0), n(100.0)]),
            CanvasOp::Composite(Composite::DestinationIn),
            CanvasOp::FillRect([n(0.0), n(0.0), n(50.0), n(50.0)]),
        ]),
    ));
    assert_eq!(pixel(&frame, 10, 10), WHITE, "the top left quadrant stays");
    assert_eq!(pixel(&frame, 75, 75), GREEN, "the background shows elsewhere");
}

#[test]
fn copy_replaces_the_whole_clip_with_the_shape() {
    let frame = paint(&canvas_list(
        Some(Rgba::new(0, 255, 0, 255)),
        drawing(vec![
            CanvasOp::FillStyle(white()),
            CanvasOp::FillRect([n(0.0), n(0.0), n(100.0), n(100.0)]),
            CanvasOp::Composite(Composite::Copy),
            CanvasOp::FillStyle(rgb(255, 0, 0)),
            CanvasOp::FillRect([n(0.0), n(0.0), n(50.0), n(50.0)]),
        ]),
    ));
    assert_eq!(pixel(&frame, 10, 10), RED, "the shape");
    assert_eq!(pixel(&frame, 75, 75), GREEN, "what the shape does not cover is gone");
}

#[test]
fn source_in_keeps_the_shape_only_where_the_canvas_had_paint() {
    let frame = paint(&canvas_list(
        Some(Rgba::new(0, 255, 0, 255)),
        drawing(vec![
            CanvasOp::FillStyle(white()),
            CanvasOp::FillRect([n(0.0), n(0.0), n(100.0), n(100.0)]),
            CanvasOp::Composite(Composite::SourceIn),
            CanvasOp::FillStyle(rgb(255, 0, 0)),
            CanvasOp::FillRect([n(0.0), n(0.0), n(50.0), n(50.0)]),
        ]),
    ));
    assert_eq!(pixel(&frame, 10, 10), RED, "the shape over paint");
    assert_eq!(pixel(&frame, 75, 75), GREEN, "no paint outside the shape, so the background shows");
}

#[test]
fn clear_rect_shows_the_background_through() {
    let frame = paint(&canvas_list(
        Some(Rgba::new(0, 255, 0, 255)),
        drawing(vec![
            CanvasOp::FillStyle(white()),
            CanvasOp::FillRect([n(0.0), n(0.0), n(50.0), n(50.0)]),
            CanvasOp::ClearRect([n(0.0), n(0.0), n(25.0), n(25.0)]),
        ]),
    ));
    assert_eq!(pixel(&frame, 10, 10), GREEN, "cleared to transparent");
    assert_eq!(pixel(&frame, 30, 30), WHITE, "not cleared");
}

#[test]
fn clear_rect_and_destination_out_work_on_a_canvas_placed_away_from_the_origin() {
    let canvas_at_30 = |ops: Vec<CanvasOp>| {
        let mut list = DisplayList::new(ListSize::new(WIDTH as f32, HEIGHT as f32), 1.0, Rgba::BLACK);
        list.push(DisplayItem::FillRect {
            rect: Rect::new(0.0, 0.0, WIDTH as f32, HEIGHT as f32),
            paint: Paint::solid(Rgba::new(0, 255, 0, 255)),
        });
        list.push(DisplayItem::Save);
        list.push(DisplayItem::Translate { x: 30.0, y: 30.0 });
        list.push(DisplayItem::Canvas(Box::new(item(60.0, 1.0, false, drawing(ops)))));
        list.push(DisplayItem::Restore);
        paint(&list)
    };
    let cleared = canvas_at_30(vec![
        CanvasOp::FillStyle(white()),
        CanvasOp::FillRect([n(0.0), n(0.0), n(50.0), n(50.0)]),
        CanvasOp::ClearRect([n(0.0), n(0.0), n(25.0), n(25.0)]),
    ]);
    assert_eq!(pixel(&cleared, 40, 40), GREEN, "cleared at (40,40) in the frame");
    assert_eq!(pixel(&cleared, 70, 70), WHITE, "the rest of the fill is at (70,70)");
    let out = canvas_at_30(vec![
        CanvasOp::FillStyle(white()),
        CanvasOp::FillRect([n(0.0), n(0.0), n(50.0), n(50.0)]),
        CanvasOp::Composite(Composite::DestinationOut),
        CanvasOp::FillRect([n(0.0), n(0.0), n(25.0), n(25.0)]),
    ]);
    assert_eq!(pixel(&out, 40, 40), GREEN, "destination-out erased it, the background shows");
    assert_eq!(pixel(&out, 70, 70), WHITE, "destination-out kept the rest");
}

#[test]
fn a_full_circle_arc_fills_a_whole_disc() {
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::FillStyle(white()),
            CanvasOp::BeginPath,
            CanvasOp::Path(PathOp::Arc {
                x: n(50.0),
                y: n(50.0),
                radius: n(30.0),
                start: n(0.0),
                end: n(TAU),
                ccw: false,
            }),
            CanvasOp::Fill(None, FillRule::NonZero),
        ]),
    ));
    assert_eq!(pixel(&frame, 50, 50), WHITE, "the center");
    assert_eq!(pixel(&frame, 78, 50), WHITE, "the right extreme");
    assert_eq!(pixel(&frame, 22, 50), WHITE, "the left extreme");
    assert_eq!(pixel(&frame, 50, 78), WHITE, "the bottom extreme");
    assert_eq!(pixel(&frame, 50, 22), WHITE, "the top extreme");
    assert_eq!(pixel(&frame, 85, 50), BLACK, "outside the disc");
}

#[test]
fn a_rotated_ellipse_turns_its_radii() {
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::FillStyle(white()),
            CanvasOp::BeginPath,
            CanvasOp::Path(PathOp::Ellipse {
                geometry: [n(50.0), n(50.0), n(30.0), n(10.0), n(FRAC_PI_2)],
                start: n(0.0),
                end: n(TAU),
                ccw: false,
            }),
            CanvasOp::Fill(None, FillRule::NonZero),
        ]),
    ));
    assert_eq!(pixel(&frame, 50, 78), WHITE, "the long radius now runs down");
    assert_eq!(pixel(&frame, 50, 15), BLACK, "beyond it");
    assert_eq!(pixel(&frame, 55, 50), WHITE, "the short radius runs across");
    assert_eq!(pixel(&frame, 65, 50), BLACK, "beyond the short radius");
}

#[test]
fn arc_to_rounds_the_corner_between_its_two_lines() {
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::FillStyle(white()),
            CanvasOp::BeginPath,
            CanvasOp::Path(PathOp::MoveTo(n(10.0), n(90.0))),
            CanvasOp::Path(PathOp::LineTo(n(10.0), n(10.0))),
            CanvasOp::Path(PathOp::ArcTo([n(90.0), n(10.0), n(90.0), n(90.0), n(20.0)])),
            CanvasOp::Path(PathOp::LineTo(n(90.0), n(90.0))),
            CanvasOp::Path(PathOp::Close),
            CanvasOp::Fill(None, FillRule::NonZero),
        ]),
    ));
    assert_eq!(pixel(&frame, 70, 50), WHITE, "the inside");
    assert_eq!(pixel(&frame, 60, 15), WHITE, "along the top, before the curve");
    assert_eq!(pixel(&frame, 88, 12), BLACK, "the corner the arc cut away");
}

#[test]
fn round_rect_rounds_its_corners() {
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::FillStyle(white()),
            CanvasOp::BeginPath,
            CanvasOp::Path(PathOp::RoundRect(
                [n(10.0), n(10.0), n(80.0), n(80.0)],
                [n(20.0), n(20.0), n(20.0), n(20.0)],
            )),
            CanvasOp::Fill(None, FillRule::NonZero),
        ]),
    ));
    assert_eq!(pixel(&frame, 12, 12), BLACK, "the corner is cut away");
    assert_eq!(pixel(&frame, 50, 50), WHITE, "the inside");
    assert_eq!(pixel(&frame, 50, 12), WHITE, "the top edge between the corners");
}

#[test]
fn a_dash_pattern_alternates_on_and_off() {
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::LineWidth(n(4.0)),
            CanvasOp::StrokeStyle(white()),
            CanvasOp::LineDash(Arc::from(vec![Points(10.0), Points(10.0)])),
            CanvasOp::BeginPath,
            CanvasOp::Path(PathOp::MoveTo(n(0.0), n(50.0))),
            CanvasOp::Path(PathOp::LineTo(n(100.0), n(50.0))),
            CanvasOp::Stroke(None),
        ]),
    ));
    assert_eq!(pixel(&frame, 5, 50), WHITE, "the first dash");
    assert_eq!(pixel(&frame, 15, 50), BLACK, "the first gap");
    assert_eq!(pixel(&frame, 25, 50), WHITE, "the second dash");
}

#[test]
fn a_pixel_ratio_of_two_scales_fills_and_strokes() {
    let mut list = DisplayList::new(ListSize::new(WIDTH as f32, HEIGHT as f32), 2.0, Rgba::BLACK);
    list.push(DisplayItem::Canvas(Box::new(item(
        100.0,
        2.0,
        false,
        drawing(vec![
            CanvasOp::FillStyle(white()),
            CanvasOp::FillRect([n(10.0), n(10.0), n(10.0), n(10.0)]),
            CanvasOp::LineWidth(n(2.0)),
            CanvasOp::StrokeStyle(white()),
            CanvasOp::StrokeRect([n(20.0), n(20.0), n(20.0), n(20.0)]),
        ]),
    ))));
    let frame = paint(&list);
    assert_eq!(pixel(&frame, 25, 25), WHITE, "the point (10,10) is device (20,20)");
    assert_eq!(pixel(&frame, 45, 25), BLACK, "past the filled square");
    assert_eq!(pixel(&frame, 39, 60), WHITE, "the stroke is 4 device pixels wide at x = 40");
    assert_eq!(pixel(&frame, 36, 60), BLACK, "outside the stroke");
    assert_eq!(pixel(&frame, 60, 60), BLACK, "inside the stroked rectangle");
}

#[test]
fn a_fill_shadow_is_offset_and_unblurred() {
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::ShadowColor(Color::rgba(255, 0, 0, 255)),
            CanvasOp::ShadowOffset(point(Points(10.0), Points(0.0))),
            CanvasOp::FillStyle(white()),
            CanvasOp::FillRect([n(10.0), n(10.0), n(20.0), n(20.0)]),
        ]),
    ));
    assert_eq!(pixel(&frame, 35, 20), RED, "the shadow past the shape's right edge");
    assert_eq!(pixel(&frame, 20, 20), WHITE, "the shape itself");
    assert_eq!(pixel(&frame, 45, 20), BLACK, "past the shadow");
}

#[test]
fn a_stroke_shadow_follows_the_outline() {
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::ShadowColor(Color::rgba(255, 0, 0, 255)),
            CanvasOp::ShadowOffset(point(Points(10.0), Points(0.0))),
            CanvasOp::LineWidth(n(4.0)),
            CanvasOp::StrokeStyle(white()),
            CanvasOp::StrokeRect([n(20.0), n(20.0), n(20.0), n(20.0)]),
        ]),
    ));
    assert_eq!(pixel(&frame, 50, 30), RED, "the shadow of the right edge, shifted by 10");
    assert_eq!(pixel(&frame, 40, 30), WHITE, "the shape's right edge");
}

#[test]
fn a_text_shadow_is_drawn_in_its_color() {
    let font = CanvasFont { size: Points(40.0), ..Default::default() };
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::Font(font),
            CanvasOp::ShadowColor(Color::rgba(255, 0, 0, 255)),
            CanvasOp::ShadowOffset(point(Points(6.0), Points(0.0))),
            CanvasOp::FillStyle(white()),
            CanvasOp::FillText { text: Arc::from("I"), x: n(50.0), y: n(70.0), max_width: None },
        ]),
    ));
    let red = (0..WIDTH)
        .flat_map(|x| (0..HEIGHT).map(move |y| (x, y)))
        .filter(|&(x, y)| {
            let p = pixel(&frame, x, y);
            p[0] > 200 && p[1] < 60 && p[2] < 60
        })
        .count();
    assert!(red > 0, "the text's shadow is drawn in red");
}

#[test]
fn an_image_shadow_is_drawn_in_its_color() {
    let root = assets("image-shadow");
    let frame_list = canvas_list(
        None,
        drawing(vec![
            CanvasOp::ShadowColor(Color::rgba(0, 255, 0, 255)),
            CanvasOp::ShadowOffset(point(Points(10.0), Points(0.0))),
            draw_image("asset:/images/split.png", None, [0.0, 0.0, 20.0, 20.0]),
        ]),
    );
    let mut painter = painter_with(root);
    assert!(painter.preload(&frame_list).is_empty());
    let mut out = vec![0; WIDTH as usize * HEIGHT as usize * 4];
    painter.paint(&frame_list, &mut out).expect("paint");
    let shadow = pixel(&out, 25, 10);
    assert!(shadow[1] > 200 && shadow[0] < 60, "the image's shadow, past its right edge: {shadow:?}");
}

#[test]
fn stroke_text_strokes_the_outline_in_the_stroke_color() {
    let font = CanvasFont { size: Points(40.0), ..Default::default() };
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::Font(font),
            CanvasOp::LineWidth(n(2.0)),
            CanvasOp::StrokeStyle(rgb(255, 0, 0)),
            CanvasOp::StrokeText { text: Arc::from("I"), x: n(50.0), y: n(70.0), max_width: None },
        ]),
    ));
    let red = (0..WIDTH)
        .flat_map(|x| (0..HEIGHT).map(move |y| (x, y)))
        .filter(|&(x, y)| {
            let p = pixel(&frame, x, y);
            p[0] > 200 && p[1] < 60 && p[2] < 60
        })
        .count();
    assert!(red > 0, "the outline is red");
    let inside =
        (0..WIDTH).flat_map(|x| (0..HEIGHT).map(move |y| (x, y))).filter(|&(x, y)| is_ink(pixel(&frame, x, y))).count();
    assert!(inside < 200, "only the outline is drawn, not the glyph filled: {inside} pixels");
}

#[test]
fn fill_text_aligns_its_ink_to_the_x_it_is_given() {
    let font = CanvasFont { size: Points(20.0), ..Default::default() };
    let ink_columns = |align: CanvasTextAlign, rtl: bool| {
        let mut list = DisplayList::new(ListSize::new(WIDTH as f32, HEIGHT as f32), 1.0, Rgba::BLACK);
        list.push(DisplayItem::Canvas(Box::new(item(
            WIDTH as f32,
            1.0,
            rtl,
            drawing(vec![
                CanvasOp::Font(font.clone()),
                CanvasOp::FillStyle(white()),
                CanvasOp::TextAlign(align),
                CanvasOp::FillText { text: Arc::from("Hi"), x: n(50.0), y: n(60.0), max_width: None },
            ]),
        ))));
        let frame = paint(&list);
        let columns: Vec<u32> = (0..WIDTH).filter(|&x| (0..HEIGHT).any(|y| is_ink(pixel(&frame, x, y)))).collect();
        assert!(!columns.is_empty(), "text ink for {align:?}");
        (*columns.first().unwrap(), *columns.last().unwrap())
    };
    let (left_start, _) = ink_columns(CanvasTextAlign::Left, false);
    assert!(left_start >= 49, "left-aligned ink starts at x: {left_start}");
    let (_, right_end) = ink_columns(CanvasTextAlign::Right, false);
    assert!(right_end <= 51, "right-aligned ink ends at x: {right_end}");
    let (center_start, center_end) = ink_columns(CanvasTextAlign::Center, false);
    assert!(center_start < 50 && center_end > 50, "centered ink spans x: {center_start}..{center_end}");
    let (_, start_rtl_end) = ink_columns(CanvasTextAlign::Start, true);
    assert!(start_rtl_end <= 51, "start under right-to-left ends at x: {start_rtl_end}");
}

#[test]
fn draw_image_copies_the_source_rectangle_into_the_destination() {
    let mut painter = painter_with(assets("source-rect"));
    let frame_list = |source: Option<Bounds<ScaledPixels>>| {
        canvas_list(None, drawing(vec![draw_image("asset:/images/split.png", source, [0.0, 0.0, 40.0, 40.0])]))
    };
    let whole = frame_list(None);
    let mut out = vec![0; WIDTH as usize * HEIGHT as usize * 4];
    assert!(painter.preload(&whole).is_empty());
    painter.paint(&whole, &mut out).expect("paint");
    assert_eq!(pixel(&out, 10, 10), RED, "the whole image's left half");

    let blue_only = frame_list(Some(Bounds::new(
        point(ScaledPixels(4.0), ScaledPixels(0.0)),
        GSize::new(ScaledPixels(4.0), ScaledPixels(8.0)),
    )));
    let mut out = vec![0; WIDTH as usize * HEIGHT as usize * 4];
    painter.paint(&blue_only, &mut out).expect("paint");
    assert_eq!(pixel(&out, 10, 10), BLUE, "the source rectangle's right half");
    assert_eq!(painter.skipped(), 0);
}

#[test]
fn a_negative_destination_width_draws_the_box_the_other_way() {
    let mut painter = painter_with(assets("negative-dest"));
    let list = canvas_list(None, drawing(vec![draw_image("asset:/images/split.png", None, [40.0, 0.0, -40.0, 40.0])]));
    let mut out = vec![0; WIDTH as usize * HEIGHT as usize * 4];
    painter.paint(&list, &mut out).expect("paint");
    assert_eq!(pixel(&out, 10, 10), RED, "the box runs from 0 to 40, as the Windows replay draws it");
}

#[test]
fn a_non_finite_destination_draws_nothing() {
    let mut painter = painter_with(assets("non-finite-dest"));
    let list = canvas_list(
        None,
        drawing(vec![
            draw_image("asset:/images/split.png", None, [0.0, 0.0, f32::NEG_INFINITY, 40.0]),
            draw_image("asset:/images/split.png", None, [0.0, 0.0, f32::INFINITY, 40.0]),
        ]),
    );
    let mut out = vec![0; WIDTH as usize * HEIGHT as usize * 4];
    painter.paint(&list, &mut out).expect("paint");
    assert_eq!(pixel(&out, 10, 10), BLACK, "neither infinite width is drawn");
}

#[test]
fn an_svg_draw_image_needs_no_preload_on_a_fresh_painter() {
    let list = canvas_list(None, drawing(vec![draw_image("asset:/images/split.svg", None, [0.0, 0.0, 40.0, 40.0])]));
    let mut painter = painter_with(assets("fresh-svg"));
    let mut out = vec![0; WIDTH as usize * HEIGHT as usize * 4];
    painter.paint(&list, &mut out).expect("paint");
    assert_eq!(painter.skipped(), 0, "the SVG is decoded where it is drawn");
    assert_eq!(pixel(&out, 10, 10), RED, "the SVG's left half");
    assert_eq!(pixel(&out, 30, 10), BLACK, "the SVG's empty right half");
}

#[test]
fn preload_reports_a_canvas_image_that_is_missing() {
    let list = canvas_list(None, drawing(vec![draw_image("asset:/missing.png", None, [0.0, 0.0, 10.0, 10.0])]));
    let errors = Painter::new().preload(&list);
    assert_eq!(errors.len(), 1, "one missing image is one error");
    assert_eq!(errors[0].code(), code::IMAGE_DECODE);
}

#[test]
fn an_unbalanced_save_does_not_reach_the_views_after_it() {
    let mut list = DisplayList::new(ListSize::new(WIDTH as f32, HEIGHT as f32), 1.0, Rgba::BLACK);
    list.push(DisplayItem::Save);
    list.push(DisplayItem::Translate { x: 30.0, y: 30.0 });
    list.push(DisplayItem::Canvas(Box::new(item(
        60.0,
        1.0,
        false,
        drawing(vec![
            CanvasOp::Save,
            CanvasOp::Translate(n(10.0), n(10.0)),
            CanvasOp::FillStyle(rgb(255, 0, 0)),
            CanvasOp::FillRect([n(0.0), n(0.0), n(10.0), n(10.0)]),
        ]),
    ))));
    list.push(DisplayItem::Restore);
    list.push(DisplayItem::FillRect {
        rect: Rect::new(0.0, 0.0, 10.0, 10.0),
        paint: Paint::solid(Rgba::new(0, 255, 0, 255)),
    });
    let frame = paint(&list);
    assert_eq!(pixel(&frame, 45, 45), RED, "the canvas's own translation applies inside it");
    assert_eq!(pixel(&frame, 5, 5), GREEN, "the view after it is at the origin, not moved by the leaked save");
}

#[test]
fn a_nan_argument_is_ignored_and_the_next_call_paints() {
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::Translate(n(f32::NAN), n(0.0)),
            CanvasOp::FillStyle(white()),
            CanvasOp::FillRect([n(10.0), n(10.0), n(10.0), n(10.0)]),
            CanvasOp::FillRect([n(f32::NAN), n(50.0), n(10.0), n(10.0)]),
        ]),
    ));
    assert_eq!(pixel(&frame, 15, 15), WHITE, "the translation with NaN was ignored");
    assert_eq!(pixel(&frame, 55, 55), BLACK, "a rectangle with NaN paints nothing");
}

#[test]
fn scale_to_zero_paints_nothing_and_does_not_panic() {
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::Scale(n(0.0), n(1.0)),
            CanvasOp::FillStyle(white()),
            CanvasOp::FillRect([n(0.0), n(0.0), n(50.0), n(50.0)]),
        ]),
    ));
    assert_eq!(pixel(&frame, 10, 10), BLACK, "a singular transform draws nothing");
}

#[test]
fn animated_slots_read_their_values() {
    let mut list = DisplayList::new(ListSize::new(WIDTH as f32, HEIGHT as f32), 1.0, Rgba::BLACK);
    let mut canvas = item(
        WIDTH as f32,
        1.0,
        false,
        drawing(vec![
            CanvasOp::FillStyle(CanvasPaint::Slot(1)),
            CanvasOp::FillRect([n(0.0), n(0.0), Num::Slot(0), n(10.0)]),
        ]),
    );
    canvas.slots = vec![CanvasValue::Number(20.0), CanvasValue::Color(Rgba::new(255, 0, 0, 255))];
    list.push(DisplayItem::Canvas(Box::new(canvas)));
    let frame = paint(&list);
    assert_eq!(pixel(&frame, 10, 5), RED, "the color slot paints the fill");
    assert_eq!(pixel(&frame, 30, 5), BLACK, "the number slot is the rectangle's width of 20");
}

#[test]
fn an_svg_image_fits_by_cover_and_by_center() {
    let svg_item = |fit: ImageFit| ImageItem {
        rect: Rect::new(0.0, 0.0, 20.0, 40.0),
        radii: Radii::default(),
        key: Arc::from("memory://split-svg"),
        data: Some(Arc::from(SPLIT_SVG.as_bytes())),
        fit,
        natural_size: None,
        position_x: AxisPosition::CENTER,
        position_y: AxisPosition::CENTER,
        opacity: 1.0,
        tint: None,
        blur: 0.0,
        pixels: None,
    };
    let frame_of = |fit: ImageFit| {
        let mut list = DisplayList::new(ListSize::new(20.0, 40.0), 1.0, Rgba::BLACK);
        list.push(DisplayItem::Image(Box::new(svg_item(fit))));
        let mut out = vec![0; 20 * 40 * 4];
        let mut painter = Painter::new();
        assert!(painter.preload(&list).is_empty());
        painter.paint(&list, &mut out).expect("paint");
        out
    };
    let cover = frame_of(ImageFit::Cover);
    assert_eq!(pixel_in(&cover, 20, 5, 20), RED, "cover scales the picture to the width and crops its height");
    assert_eq!(pixel_in(&cover, 20, 15, 20), BLACK, "cover's right side is past the red half");
    let center = frame_of(ImageFit::Center);
    assert_eq!(pixel_in(&center, 20, 7, 20), RED, "center keeps the natural size, at the middle");
    assert_eq!(pixel_in(&center, 20, 12, 20), BLACK, "center's right half is past the middle");
    assert_eq!(pixel_in(&center, 20, 2, 20), BLACK, "center leaves the edges empty");
}

fn pixel_in(frame: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let index = ((y * width + x) * 4) as usize;
    [frame[index], frame[index + 1], frame[index + 2], frame[index + 3]]
}

#[test]
fn a_canvas_inside_a_scale_scales_its_shadow() {
    let mut list = DisplayList::new(ListSize::new(WIDTH as f32, HEIGHT as f32), 1.0, Rgba::BLACK);
    list.push(DisplayItem::FillRect {
        rect: Rect::new(0.0, 0.0, WIDTH as f32, HEIGHT as f32),
        paint: Paint::solid(Rgba::WHITE),
    });
    list.push(DisplayItem::Save);
    let mut scale = Matrix::IDENTITY.0;
    scale[0] = 2.0;
    scale[5] = 2.0;
    list.push(DisplayItem::Concat(Matrix(scale)));
    list.push(DisplayItem::Canvas(Box::new(item(
        50.0,
        1.0,
        false,
        drawing(vec![
            CanvasOp::ShadowColor(Color::rgba(255, 0, 0, 255)),
            CanvasOp::ShadowOffset(point(Points(10.0), Points(0.0))),
            CanvasOp::FillStyle(white()),
            CanvasOp::FillRect([n(5.0), n(5.0), n(10.0), n(10.0)]),
        ]),
    ))));
    list.push(DisplayItem::Restore);
    let frame = paint(&list);
    assert_eq!(
        pixel(&frame, 45, 20),
        RED,
        "the shadow's edge is 20 device pixels from the shape's (the element's scale 2 applies)"
    );
    assert_eq!(pixel(&frame, 55, 20), WHITE, "past the shadow");
}

#[test]
fn a_canvas_with_a_transform_set_is_relative_to_its_own_origin() {
    let mut list = DisplayList::new(ListSize::new(WIDTH as f32, HEIGHT as f32), 1.0, Rgba::BLACK);
    list.push(DisplayItem::Save);
    list.push(DisplayItem::Translate { x: 30.0, y: 30.0 });
    list.push(DisplayItem::Canvas(Box::new(item(
        60.0,
        1.0,
        false,
        drawing(vec![
            CanvasOp::Translate(n(50.0), n(50.0)),
            CanvasOp::SetTransform([n(1.0), n(0.0), n(0.0), n(1.0), n(10.0), n(10.0)]),
            CanvasOp::FillStyle(white()),
            CanvasOp::FillRect([n(0.0), n(0.0), n(10.0), n(10.0)]),
        ]),
    ))));
    list.push(DisplayItem::Restore);
    let frame = paint(&list);
    assert_eq!(pixel(&frame, 45, 45), WHITE, "set relative to the canvas's origin, at (40,40) in the frame");
    assert_eq!(pixel(&frame, 65, 65), BLACK, "the earlier translation was replaced");
    assert_eq!(pixel(&frame, 25, 25), BLACK, "the surface's origin is not the canvas's");
}

#[test]
fn a_shape_with_its_own_composite_leaves_the_background_outside_it() {
    let frame = paint(&canvas_list(
        Some(Rgba::new(0, 255, 0, 255)),
        drawing(vec![
            CanvasOp::FillStyle(white()),
            CanvasOp::Composite(Composite::Lighter),
            CanvasOp::FillRect([n(0.0), n(0.0), n(20.0), n(20.0)]),
        ]),
    ));
    assert_eq!(pixel(&frame, 10, 10), WHITE, "lighter adds the white to the green");
    assert_eq!(pixel(&frame, 50, 50), GREEN, "outside the shape the background is untouched");
}

#[test]
fn an_arc_radius_of_zero_is_a_point_not_a_crash() {
    let frame = paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::FillStyle(white()),
            CanvasOp::BeginPath,
            CanvasOp::Path(PathOp::Arc {
                x: n(50.0),
                y: n(50.0),
                radius: n(0.0),
                start: n(0.0),
                end: n(FRAC_PI_2),
                ccw: false,
            }),
            CanvasOp::Fill(None, FillRule::NonZero),
        ]),
    ));
    assert_eq!(pixel(&frame, 50, 50), BLACK, "nothing is filled");
}

fn conic_frame(start: f32) -> Vec<u8> {
    let mut gradient = CanvasGradient::conic(Radians(start), point(Points(50.0), Points(50.0)));
    gradient.stops =
        vec![(Percentage(0.0), Color::rgba(255, 0, 0, 255)), (Percentage(1.0), Color::rgba(0, 0, 255, 255))];
    paint(&canvas_list(
        None,
        drawing(vec![
            CanvasOp::FillStyle(CanvasPaint::Gradient(Arc::new(gradient))),
            CanvasOp::FillRect([n(0.0), n(0.0), n(100.0), n(100.0)]),
        ]),
    ))
}

fn around(frame: &[u8], degrees: f32) -> [u8; 4] {
    let a = degrees.to_radians();
    pixel(frame, (50.0 + 40.0 * a.cos()) as u32, (50.0 + 40.0 * a.sin()) as u32)
}

#[test]
fn a_conic_gradient_with_a_negative_quarter_turn_starts_there() {
    let frame = conic_frame(-FRAC_PI_2);
    let after_start = around(&frame, -80.0);
    assert!(after_start[0] > 235 && after_start[2] < 20, "red 10 degrees past the start: {after_start:?}");
    let opposite = around(&frame, 90.0);
    assert!(
        opposite[0] > 90 && opposite[0] < 170 && (opposite[0] as i32 - opposite[2] as i32).abs() < 40,
        "halfway at the opposite side: {opposite:?}"
    );
    let before_end = around(&frame, -100.0);
    assert!(before_end[2] > 235 && before_end[0] < 20, "blue 10 degrees before the end: {before_end:?}");
}

#[test]
fn a_conic_gradient_with_a_quarter_turn_starts_there() {
    let frame = conic_frame(FRAC_PI_2);
    let after_start = around(&frame, 100.0);
    assert!(after_start[0] > 235 && after_start[2] < 20, "red 10 degrees past the start: {after_start:?}");
    let opposite = around(&frame, -90.0);
    assert!(
        opposite[0] > 90 && opposite[0] < 170 && (opposite[0] as i32 - opposite[2] as i32).abs() < 40,
        "halfway at the opposite side: {opposite:?}"
    );
    let before_end = around(&frame, 80.0);
    assert!(before_end[2] > 235 && before_end[0] < 20, "blue 10 degrees before the end: {before_end:?}");
}

fn cleared_by(ops: Vec<CanvasOp>) -> Vec<u8> {
    let mut all = vec![CanvasOp::FillStyle(white()), CanvasOp::FillRect([n(0.0), n(0.0), n(100.0), n(100.0)])];
    all.extend(ops);
    paint(&canvas_list(Some(Rgba::new(0, 255, 0, 255)), drawing(all)))
}

#[test]
fn copy_with_a_transparent_fill_clears_the_whole_clip() {
    let frame = cleared_by(vec![
        CanvasOp::Composite(Composite::Copy),
        CanvasOp::FillStyle(CanvasPaint::Color(Color::rgba(0, 0, 0, 0))),
        CanvasOp::FillRect([n(0.0), n(0.0), n(10.0), n(10.0)]),
    ]);
    assert_eq!(pixel(&frame, 50, 50), GREEN, "copy with nothing to copy clears the rest of the canvas");
    assert_eq!(pixel(&frame, 5, 5), GREEN, "and the rectangle it was asked to fill");
}

#[test]
fn destination_in_with_a_transparent_fill_clears_the_whole_clip() {
    let frame = cleared_by(vec![
        CanvasOp::Composite(Composite::DestinationIn),
        CanvasOp::FillStyle(CanvasPaint::Color(Color::rgba(0, 0, 0, 0))),
        CanvasOp::FillRect([n(0.0), n(0.0), n(10.0), n(10.0)]),
    ]);
    assert_eq!(pixel(&frame, 50, 50), GREEN, "destination-in keeps only what the source covers");
}

#[test]
fn copy_with_transparent_text_clears_the_whole_clip() {
    let frame = cleared_by(vec![
        CanvasOp::Font(CanvasFont { size: Points(40.0), ..Default::default() }),
        CanvasOp::Composite(Composite::Copy),
        CanvasOp::FillStyle(CanvasPaint::Color(Color::rgba(0, 0, 0, 0))),
        CanvasOp::FillText { text: Arc::from("I"), x: n(50.0), y: n(70.0), max_width: None },
    ]);
    assert_eq!(pixel(&frame, 50, 50), GREEN, "copy of transparent text clears the canvas");
    assert_eq!(pixel(&frame, 5, 5), GREEN, "the rest of the canvas too");
}

#[test]
fn copy_with_a_gradient_without_stops_clears_the_whole_clip() {
    let gradient = CanvasGradient::linear(point(Points(0.0), Points(0.0)), point(Points(10.0), Points(0.0)));
    let frame = cleared_by(vec![
        CanvasOp::Composite(Composite::Copy),
        CanvasOp::FillStyle(CanvasPaint::Gradient(Arc::new(gradient))),
        CanvasOp::FillRect([n(0.0), n(0.0), n(10.0), n(10.0)]),
    ]);
    assert_eq!(pixel(&frame, 50, 50), GREEN, "a gradient that paints nothing still copies nothing");
}

#[test]
fn source_over_with_a_transparent_paint_changes_nothing() {
    let frame = cleared_by(vec![
        CanvasOp::FillStyle(CanvasPaint::Color(Color::rgba(0, 0, 0, 0))),
        CanvasOp::FillRect([n(0.0), n(0.0), n(10.0), n(10.0)]),
        CanvasOp::FillText { text: Arc::from("I"), x: n(50.0), y: n(70.0), max_width: None },
    ]);
    assert_eq!(pixel(&frame, 5, 5), WHITE, "a transparent fill under source-over leaves the canvas as it was");
    assert_eq!(pixel(&frame, 50, 50), WHITE, "so does transparent text");
}

#[test]
fn a_shadowed_gradient_text_under_destination_in_keeps_the_shadow_too() {
    let text = |shadow: bool| {
        let mut ops = vec![
            CanvasOp::FillStyle(white()),
            CanvasOp::FillRect([n(0.0), n(0.0), n(100.0), n(100.0)]),
            CanvasOp::Composite(Composite::DestinationIn),
            CanvasOp::Font(CanvasFont { size: Points(40.0), ..Default::default() }),
        ];
        let mut gradient = CanvasGradient::linear(point(Points(0.0), Points(0.0)), point(Points(100.0), Points(0.0)));
        gradient.stops =
            vec![(Percentage(0.0), Color::rgba(255, 0, 0, 255)), (Percentage(1.0), Color::rgba(0, 0, 255, 255))];
        if shadow {
            ops.push(CanvasOp::ShadowColor(Color::rgba(0, 255, 0, 255)));
            ops.push(CanvasOp::ShadowOffset(point(Points(8.0), Points(0.0))));
        }
        ops.push(CanvasOp::FillStyle(CanvasPaint::Gradient(Arc::new(gradient))));
        ops.push(CanvasOp::FillText { text: Arc::from("I"), x: n(50.0), y: n(70.0), max_width: None });
        paint(&canvas_list(None, drawing(ops)))
    };
    let white_count = |frame: &[u8]| {
        (0..WIDTH)
            .flat_map(|x| (0..HEIGHT).map(move |y| (x, y)))
            .filter(|&(x, y)| {
                let p = pixel(frame, x, y);
                p[0] > 200 && p[1] > 200 && p[2] > 200
            })
            .count()
    };
    let text_only = white_count(&text(false));
    let with_shadow = white_count(&text(true));
    assert!(text_only > 0, "the text keeps some of the white under it");
    assert!(with_shadow > text_only, "the shadow, past the glyph, is kept too: {with_shadow} vs {text_only}");
}

#[test]
fn an_svg_draw_image_takes_its_source_rectangle() {
    let list = canvas_list(
        None,
        drawing(vec![draw_image("asset:/images/split.svg", svg_source(0.0, 0.0, 2.0, 10.0), [0.0, 0.0, 40.0, 40.0])]),
    );
    let mut painter = painter_with(assets("svg-source-rect"));
    let mut out = vec![0; WIDTH as usize * HEIGHT as usize * 4];
    painter.paint(&list, &mut out).expect("paint");
    assert_eq!(painter.skipped(), 0, "a source rectangle of an SVG is drawn, not skipped");
    assert_eq!(pixel(&out, 30, 20), RED, "the source's red fills the destination");
    assert_eq!(pixel(&out, 60, 20), BLACK, "past the destination is the background");
}

#[test]
fn an_svg_draw_image_casts_its_shadow() {
    let list = canvas_list(
        None,
        drawing(vec![
            CanvasOp::ShadowColor(Color::rgba(0, 255, 0, 255)),
            CanvasOp::ShadowOffset(point(Points(10.0), Points(0.0))),
            draw_image("asset:/images/split.svg", None, [0.0, 0.0, 20.0, 20.0]),
        ]),
    );
    let mut painter = painter_with(assets("svg-shadow"));
    let mut out = vec![0; WIDTH as usize * HEIGHT as usize * 4];
    painter.paint(&list, &mut out).expect("paint");
    let shadow = pixel(&out, 15, 10);
    assert!(shadow[1] > 200 && shadow[0] < 60, "the SVG's shadow past its red half: {shadow:?}");
}

fn svg_source(x: f32, y: f32, w: f32, h: f32) -> Option<Bounds<ScaledPixels>> {
    Some(Bounds::new(point(ScaledPixels(x), ScaledPixels(y)), GSize::new(ScaledPixels(w), ScaledPixels(h))))
}

fn render(painter: &mut Painter, list: &DisplayList) -> Vec<u8> {
    let mut out = vec![0; WIDTH as usize * HEIGHT as usize * 4];
    painter.paint(list, &mut out).expect("paint");
    out
}

#[test]
fn an_svg_source_with_negative_sizes_is_normalised_as_a_bitmap_source_is() {
    let dest = [0.0, 0.0, 40.0, 40.0];
    let plain =
        canvas_list(None, drawing(vec![draw_image("asset:/images/split.svg", svg_source(0.0, 0.0, 5.0, 10.0), dest)]));
    let flipped = canvas_list(
        None,
        drawing(vec![draw_image("asset:/images/split.svg", svg_source(5.0, 10.0, -5.0, -10.0), dest)]),
    );
    let mut painter = painter_with(assets("svg-source-flip"));
    assert_eq!(render(&mut painter, &plain), render(&mut painter, &flipped));
}

#[test]
fn an_svg_source_with_a_nan_is_refused() {
    let list = canvas_list(
        None,
        drawing(vec![draw_image(
            "asset:/images/split.svg",
            svg_source(f32::NAN, 0.0, 5.0, 10.0),
            [0.0, 0.0, 40.0, 40.0],
        )]),
    );
    let mut painter = painter_with(assets("svg-source-nan"));
    let out = render(&mut painter, &list);
    assert_eq!(pixel(&out, 10, 10), BLACK, "a NaN source draws nothing");
}

#[test]
fn an_svg_source_outside_the_image_draws_only_the_part_inside() {
    let list = canvas_list(
        None,
        drawing(vec![draw_image("asset:/images/split.svg", svg_source(-5.0, 0.0, 10.0, 10.0), [0.0, 0.0, 40.0, 40.0])]),
    );
    let mut painter = painter_with(assets("svg-source-outside"));
    let out = render(&mut painter, &list);
    assert_eq!(pixel(&out, 10, 20), BLACK, "the SVG's left edge is at x = 20");
    assert_eq!(pixel(&out, 30, 20), RED, "the SVG's red half is drawn from x = 20");
}

#[test]
fn an_svg_shadow_is_clipped_by_its_own_source_rectangle() {
    let list = canvas_list(
        None,
        drawing(vec![
            CanvasOp::ShadowColor(Color::rgba(0, 255, 0, 255)),
            CanvasOp::ShadowOffset(point(Points(10.0), Points(0.0))),
            draw_image("asset:/images/split.svg", svg_source(0.0, 0.0, 5.0, 10.0), [0.0, 0.0, 20.0, 20.0]),
        ]),
    );
    let mut painter = painter_with(assets("svg-shadow-source"));
    let out = render(&mut painter, &list);
    let shadow = pixel(&out, 25, 10);
    assert!(shadow[1] > 200 && shadow[0] < 60, "the shadow of the source, past the drawing: {shadow:?}");
}

fn svg_shadow_green(pixel_ratio: f32) -> usize {
    let side = (100.0 * pixel_ratio).round() as u32;
    let mut list = DisplayList::new(ListSize::new(side as f32, side as f32), pixel_ratio, Rgba::BLACK);
    list.push(DisplayItem::Canvas(Box::new(item(
        100.0,
        pixel_ratio,
        false,
        drawing(vec![
            CanvasOp::ShadowColor(Color::rgba(0, 255, 0, 255)),
            CanvasOp::ShadowOffset(point(Points(10.0), Points(0.0))),
            CanvasOp::ShadowBlur(Points(8.0)),
            draw_image("asset:/images/split.svg", None, [0.0, 0.0, 20.0, 20.0]),
        ]),
    ))));
    let mut painter = painter_with(assets("svg-shadow-ratio"));
    assert!(painter.preload(&list).is_empty());
    let out = render_sized(&mut painter, &list, side);
    let row = (10.0 * pixel_ratio) as u32;
    (0..side).filter(|&x| out[((row * side + x) * 4 + 1) as usize] > 8).count()
}

fn render_sized(painter: &mut Painter, list: &DisplayList, side: u32) -> Vec<u8> {
    let mut out = vec![0; (side * side * 4) as usize];
    painter.paint(list, &mut out).expect("paint");
    out
}

#[test]
fn an_svg_shadow_blur_is_read_in_device_pixels_at_any_pixel_ratio() {
    let one = svg_shadow_green(1.0);
    let two = svg_shadow_green(2.0);
    assert!(two.abs_diff(2 * one) <= 4 + one / 5, "ratio 2 shows {two} green pixels, ratio 1 shows {one}");
}

#[test]
fn an_svg_shadow_shares_the_layer_of_a_whole_canvas_composite() {
    let list = canvas_list(
        None,
        drawing(vec![
            CanvasOp::ShadowColor(Color::rgba(0, 255, 0, 255)),
            CanvasOp::ShadowOffset(point(Points(10.0), Points(0.0))),
            CanvasOp::Composite(Composite::Copy),
            draw_image("asset:/images/split.svg", None, [0.0, 0.0, 20.0, 20.0]),
        ]),
    );
    let mut painter = painter_with(assets("svg-shadow-copy"));
    let out = render(&mut painter, &list);
    assert_eq!(pixel(&out, 5, 10), RED, "the copy keeps the image");
    assert_eq!(pixel(&out, 15, 10), GREEN, "the copy keeps the shadow");
}

#[test]
fn an_svg_shadow_is_not_cut_at_the_clip_edge() {
    let list = canvas_list(
        None,
        drawing(vec![
            CanvasOp::ShadowColor(Color::rgba(0, 255, 0, 255)),
            CanvasOp::ShadowOffset(point(Points(10.0), Points(0.0))),
            CanvasOp::ShadowBlur(Points(8.0)),
            draw_image("asset:/images/split.svg", svg_source(0.0, 0.0, 5.0, 10.0), [0.0, 0.0, 20.0, 20.0]),
        ]),
    );
    let mut painter = painter_with(assets("svg-shadow-blur-clip"));
    let out = render(&mut painter, &list);
    assert!(pixel(&out, 33, 10)[1] > 20, "the blur beyond the clip's edge is green: {:?}", pixel(&out, 33, 10));
}

fn svg_image_list(key: &str, svg: &str, width: f32, height: f32) -> DisplayList {
    let mut list = DisplayList::new(nsh_scene::display::Size::new(width, height), 1.0, Rgba::BLACK);
    list.push(DisplayItem::Image(Box::new(ImageItem {
        rect: Rect::new(0.0, 0.0, width, height),
        radii: Radii::default(),
        key: Arc::from(key),
        data: Some(Arc::from(svg.as_bytes())),
        fit: ImageFit::Contain,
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

fn paint_cpu_and_gpu(list: &DisplayList, side: u32) -> (Vec<u8>, Option<Vec<u8>>) {
    let store = nsh_render::ImageStore::default();
    let mut cpu = Painter::new();
    cpu.set_image_store(store.clone());
    let cpu_out = render_sized(&mut cpu, list, side);
    let gpu_out = match Painter::with_gpu() {
        Ok(mut gpu) => {
            gpu.set_image_store(store);
            Some(render_sized(&mut gpu, list, side))
        }
        Err(_) => None,
    };
    (cpu_out, gpu_out)
}

#[test]
fn svg_filter_blur_renders_on_cpu_and_gpu() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 80 80">
        <defs><filter id="b"><feGaussianBlur stdDeviation="6"/></filter></defs>
        <rect x="24" y="24" width="32" height="32" fill="#ff0000" filter="url(#b)"/>
    </svg>"##;
    let list = svg_image_list("memory://svg-filter-blur", svg, 80.0, 80.0);
    let (cpu, gpu) = paint_cpu_and_gpu(&list, 80);
    for (label, frame) in std::iter::once(("cpu", &cpu)).chain(gpu.as_ref().map(|g| ("gpu", g))) {
        let center = pixel_in(frame, 80, 40, 40);
        let halo = pixel_in(frame, 80, 20, 40);
        assert!(center[0] > 180, "{label}: blurred center is red: {center:?}");
        assert!(halo[0] > 20 && halo[0] < 230, "{label}: blur spreads outside rect: {halo:?}");
    }
}

#[test]
fn svg_text_renders_deterministically_with_bundled_fonts_on_cpu_and_gpu() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60" viewBox="0 0 120 60">
        <text x="10" y="44" font-family="Inter" font-size="36" fill="#ffffff">HI</text>
    </svg>"##;
    let list = svg_image_list("memory://svg-text", svg, 120.0, 60.0);
    let store = nsh_render::ImageStore::default();
    let render_once = |on_gpu: bool| -> Option<Vec<u8>> {
        let mut painter = if on_gpu { Painter::with_gpu().ok()? } else { Painter::new() };
        painter.set_image_store(store.clone());
        let mut out = vec![0u8; 120 * 60 * 4];
        painter.paint(&list, &mut out).expect("paint");
        Some(out)
    };
    let cpu = render_once(false).expect("cpu");
    let lit_cpu = cpu.as_chunks::<4>().0.iter().filter(|p| p[0] > 100 && p[1] > 100 && p[2] > 100).count();
    assert!(lit_cpu > 80, "cpu drew visible SVG text glyphs: {lit_cpu} lit pixels");

    let handles: Vec<_> = (0..4)
        .map(|_| {
            let list = list.clone();
            let store = store.clone();
            std::thread::spawn(move || {
                let mut painter = Painter::new();
                painter.set_image_store(store);
                let mut out = vec![0u8; 120 * 60 * 4];
                painter.paint(&list, &mut out).expect("paint");
                out
            })
        })
        .collect();
    for handle in handles {
        assert_eq!(handle.join().unwrap(), cpu, "parallel SVG text renders bit-identically");
    }

    if let Some(gpu) = render_once(true) {
        let lit_gpu = gpu.as_chunks::<4>().0.iter().filter(|p| p[0] > 100 && p[1] > 100 && p[2] > 100).count();
        assert!(lit_gpu > 80, "gpu drew visible SVG text glyphs: {lit_gpu} lit pixels");
        assert_eq!(render_once(true).unwrap(), gpu, "repeated GPU SVG text renders bit-identically");
    }
}

#[test]
fn svg_mask_and_pattern_and_style_render_on_cpu_and_gpu() {
    let masked = r##"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="80" viewBox="0 0 80 80">
        <defs>
            <mask id="m">
                <rect x="0" y="0" width="40" height="80" fill="#ffffff"/>
                <rect x="40" y="0" width="40" height="80" fill="#000000"/>
            </mask>
        </defs>
        <rect x="0" y="0" width="80" height="80" fill="#ff0000" mask="url(#m)"/>
    </svg>"##;
    let list = svg_image_list("memory://svg-mask", masked, 80.0, 80.0);
    let (cpu, gpu) = paint_cpu_and_gpu(&list, 80);
    for (label, frame) in std::iter::once(("cpu", &cpu)).chain(gpu.as_ref().map(|g| ("gpu", g))) {
        assert!(pixel_in(frame, 80, 20, 40)[0] > 200, "{label}: unmasked left half is red");
        assert!(pixel_in(frame, 80, 60, 40)[0] < 15, "{label}: masked right half is black");
    }

    let patterned = r##"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="80" viewBox="0 0 80 80">
        <defs>
            <pattern id="p" width="20" height="20" patternUnits="userSpaceOnUse">
                <rect x="0" y="0" width="10" height="10" fill="#00ff00"/>
            </pattern>
        </defs>
        <rect x="0" y="0" width="80" height="80" fill="url(#p)"/>
    </svg>"##;
    let list = svg_image_list("memory://svg-pattern", patterned, 80.0, 80.0);
    let (cpu, gpu) = paint_cpu_and_gpu(&list, 80);
    for (label, frame) in std::iter::once(("cpu", &cpu)).chain(gpu.as_ref().map(|g| ("gpu", g))) {
        assert!(pixel_in(frame, 80, 5, 5)[1] > 200, "{label}: pattern cell is green");
        assert!(pixel_in(frame, 80, 15, 15)[1] < 15, "{label}: empty pattern cell is black");
    }

    let styled = r##"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="80" viewBox="0 0 80 80">
        <style>.accent { fill: #0000ff; }</style>
        <rect class="accent" x="10" y="10" width="60" height="60"/>
    </svg>"##;
    let list = svg_image_list("memory://svg-style", styled, 80.0, 80.0);
    let (cpu, gpu) = paint_cpu_and_gpu(&list, 80);
    for (label, frame) in std::iter::once(("cpu", &cpu)).chain(gpu.as_ref().map(|g| ("gpu", g))) {
        assert!(pixel_in(frame, 80, 40, 40)[2] > 200, "{label}: CSS styled rect is blue");
    }
}

#[test]
fn svg_text_with_system_fonts_still_uses_bundled_fonts() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="60" viewBox="0 0 160 60">
        <text x="8" y="44" font-family="Newsreader" font-size="36" fill="#ffffff">Hi</text>
    </svg>"##;
    let list = svg_image_list("memory://svg-bundled-sys", svg, 160.0, 60.0);
    let mut bundled = Painter::new();
    bundled.set_font_registry(Arc::new(nsh_render::FontRegistry::new(false)));
    let mut bundled_out = vec![0u8; 160 * 60 * 4];
    bundled.paint(&list, &mut bundled_out).expect("bundled paint");

    let mut system = Painter::new();
    system.set_font_registry(Arc::new(nsh_render::FontRegistry::new(true)));
    let mut system_out = vec![0u8; 160 * 60 * 4];
    system.paint(&list, &mut system_out).expect("system paint");

    assert_eq!(system_out, bundled_out, "--system-fonts must still render bundled SVG fonts identically");
}

fn gzip_bytes(data: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(data).expect("gzip write");
    encoder.finish().expect("gzip finish")
}

fn bytes_image_list(key: &str, data: Vec<u8>, width: f32, height: f32) -> DisplayList {
    let mut list = DisplayList::new(ListSize::new(width, height), 1.0, Rgba::BLACK);
    list.push(DisplayItem::Image(Box::new(ImageItem {
        rect: Rect::new(0.0, 0.0, width, height),
        radii: Radii::default(),
        key: Arc::from(key),
        data: Some(Arc::from(data)),
        fit: ImageFit::Contain,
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

#[test]
fn svgz_renders_identically_to_uncompressed_svg() {
    let simple = r##"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="80" viewBox="0 0 80 80">
        <rect x="0" y="0" width="40" height="80" fill="#ff2020"/>
        <rect x="40" y="0" width="40" height="80" fill="#2040ff"/>
    </svg>"##;
    let plain_list = svg_image_list("memory://svgz-plain", simple, 80.0, 80.0);
    let gz_list = bytes_image_list("memory://svgz-compressed.svgz", gzip_bytes(simple.as_bytes()), 80.0, 80.0);

    let mut plain_painter = Painter::new();
    assert!(plain_painter.preload(&plain_list).is_empty());
    let mut plain_out = vec![0u8; 80 * 80 * 4];
    plain_painter.paint(&plain_list, &mut plain_out).expect("plain svg paint");

    let mut gz_painter = Painter::new();
    let preload_errors = gz_painter.preload(&gz_list);
    assert!(preload_errors.is_empty(), "svgz preload failed: {preload_errors:?}");
    let mut gz_out = vec![0u8; 80 * 80 * 4];
    gz_painter.paint(&gz_list, &mut gz_out).expect("svgz paint");
    assert_eq!(gz_out, plain_out, "svgz pixels must match uncompressed svg");
}

#[test]
fn svgz_rejects_invalid_gzip_and_oversized_payloads() {
    let corrupt = bytes_image_list("memory://corrupt.svgz", vec![0x1f, 0x8b, 0x08, 0x00, 0xff, 0xff, 0xff], 32.0, 32.0);
    let mut painter = Painter::new();
    let corrupt_errors = painter.preload(&corrupt);
    assert_eq!(corrupt_errors.len(), 1, "corrupt svgz must error cleanly");

    let mut huge = Vec::with_capacity((33 << 20) + 128);
    huge.extend_from_slice(br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><!--"#);
    huge.resize((33 << 20) + 64, b' ');
    huge.extend_from_slice(b"--></svg>");
    let oversized = bytes_image_list("memory://bomb.svgz", gzip_bytes(&huge), 32.0, 32.0);
    let bomb_errors = painter.preload(&oversized);
    assert_eq!(bomb_errors.len(), 1, "oversized svgz must be rejected");
    assert!(
        bomb_errors[0].to_string().contains("limit") || bomb_errors[0].to_string().contains("33554432"),
        "error should mention the size limit: {}",
        bomb_errors[0]
    );
}
