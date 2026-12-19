use std::path::PathBuf;

use supermotion::{StillJob, render_still};

#[derive(Debug)]
struct Still {
    width: usize,
    pixels: Vec<u8>,
}

impl Still {
    fn at(&self, x: usize, y: usize) -> [u8; 4] {
        let start = (y * self.width + x) * 4;
        [self.pixels[start], self.pixels[start + 1], self.pixels[start + 2], self.pixels[start + 3]]
    }

    fn painted(&self) -> bool {
        self.pixels.chunks(4).any(|pixel| pixel[3] > 0)
    }
}

fn red(pixel: [u8; 4]) -> bool {
    pixel[3] > 200 && pixel[0] > 200 && pixel[1] < 40 && pixel[2] < 40
}

fn green(pixel: [u8; 4]) -> bool {
    pixel[3] > 200 && pixel[0] < 40 && pixel[1] > 200 && pixel[2] < 40
}

fn blue(pixel: [u8; 4]) -> bool {
    pixel[3] > 200 && pixel[0] < 40 && pixel[1] < 40 && pixel[2] > 200
}

fn still(entry: &str, props: Option<serde_json::Value>, frame: u32) -> Result<Still, supermotion::Error> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("shape.png");
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/shapes").join(entry);
    let mut job = StillJob::new(entry, &out);
    job.props = props;
    job.frame = frame;
    render_still(&job)?;
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&out).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut pixels).expect("pixels");
    assert_eq!(info.color_type, png::ColorType::Rgba, "stills keep their alpha");
    Ok(Still { width: info.width as usize, pixels })
}

#[test]
fn geometry_matches_its_known_answers() {
    still("geometry.tsx", None, 0).expect("every known answer holds");
}

#[test]
fn a_wrong_answer_fails_the_render() {
    let error = still("geometry-fails.tsx", None, 0).expect_err("the fixture cancels its render");
    assert!(error.to_string().contains("the deliberate failure reached the render"), "{error}");
}

#[test]
fn a_zero_draw_paints_nothing_even_with_round_caps() {
    let frame = still("paint.tsx", Some(serde_json::json!({ "kind": "zero", "draw": 0 })), 0).expect("renders");
    assert!(!frame.painted(), "draw 0 leaves every pixel transparent");
}

#[test]
fn a_half_drawn_line_paints_its_first_half_only() {
    let frame = still("paint.tsx", Some(serde_json::json!({ "kind": "half", "draw": 0.5 })), 0).expect("renders");
    assert!(red(frame.at(100, 50)), "the first half is painted");
    assert!(red(frame.at(150, 50)), "the drawn part reaches x 160");
    assert_eq!(frame.at(170, 50)[3], 0, "the undrawn part is not painted");
    assert_eq!(frame.at(250, 50)[3], 0, "the undrawn part is not painted");
}

#[test]
fn the_canvas_is_padded_by_the_stroke() {
    let frame = still("paint.tsx", Some(serde_json::json!({ "kind": "padded", "draw": 1 })), 0).expect("renders");
    assert!(red(frame.at(82, 50)), "the round cap past the left end is not clipped");
    assert!(red(frame.at(218, 50)), "the round cap past the right end is not clipped");
    assert_eq!(frame.at(77, 50)[3], 0, "nothing is painted beyond the cap");
    assert!(red(frame.at(150, 31)), "the stroke is 40 points wide around the line");
}

#[test]
fn an_accessor_draw_paints_what_the_number_does() {
    let accessor = still("paint.tsx", Some(serde_json::json!({ "kind": "accessor" })), 37).expect("renders");
    let number = still("paint.tsx", Some(serde_json::json!({ "kind": "number", "draw": 0.37 })), 0).expect("renders");
    assert!(accessor.painted(), "the accessor at frame 37 draws 0.37 of the line");
    assert!(accessor.pixels == number.pixels, "the accessor and the number paint equal pixels");
}

#[test]
fn an_svg_fills_only_after_it_is_drawn() {
    let half = still("paint.tsx", Some(serde_json::json!({ "kind": "svg", "draw": 0.5 })), 0).expect("renders");
    assert_eq!(half.at(160, 50)[3], 0, "the fill waits for the outline to finish");
    assert!(half.painted(), "the outline is drawn part way");
    let whole = still("paint.tsx", Some(serde_json::json!({ "kind": "svg", "draw": 1 })), 0).expect("renders");
    assert!(red(whole.at(160, 50)), "the completed svg is filled");
}

#[test]
fn a_stroke_stays_whole_on_a_filled_path() {
    let frame = still("paint.tsx", Some(serde_json::json!({ "kind": "filled", "draw": 1 })), 0).expect("renders");
    assert!(red(frame.at(85, 50)), "the inner half of the 20 point stroke is not covered by the fill");
    assert!(red(frame.at(75, 50)), "the outer half of the stroke is painted");
    assert!(blue(frame.at(150, 50)), "the interior is filled");
}

#[test]
fn a_fill_only_svg_is_not_outlined_at_rest() {
    let rest = still("paint.tsx", Some(serde_json::json!({ "kind": "fillOnly", "draw": 1 })), 0).expect("renders");
    assert_eq!(rest.at(133, 50)[3], 0, "nothing is painted outside the fill");
    assert!(red(rest.at(150, 50)), "the completed svg is filled");
    let half = still("paint.tsx", Some(serde_json::json!({ "kind": "fillOnly", "draw": 0.5 })), 0).expect("renders");
    let alpha = half.at(150, 50)[3];
    assert!(alpha > 0 && alpha < 255, "the fill fades in while the svg draws on, got alpha {alpha}");
}

#[test]
fn an_svg_stroke_keeps_its_round_caps_while_drawn() {
    let frame = still("paint.tsx", Some(serde_json::json!({ "kind": "linecap", "draw": 0.5 })), 0).expect("renders");
    assert!(green(frame.at(124, 50)), "the drawn line starts at x 128");
    assert!(green(frame.at(165, 50)), "the round cap reaches past the drawn end at x 160");
    assert_eq!(frame.at(175, 50)[3], 0, "the undrawn part is not painted");
}

#[test]
fn draw_on_an_svg_that_cannot_be_drawn_is_an_error() {
    let error = still("paint.tsx", Some(serde_json::json!({ "kind": "unsupported", "draw": 0.5 })), 0)
        .expect_err("draw cannot apply to this svg");
    assert!(error.to_string().contains("Svg: draw needs SVG that can be drawn on"), "{error}");
}

#[test]
fn svg_follows_reactive_src_accessor() {
    let first = still("reactive-svg.tsx", None, 0).expect("frame 0 renders");
    let second = still("reactive-svg.tsx", None, 1).expect("frame 1 renders");
    assert!(red(first.at(50, 50)), "frame 0 paints the red svg: {:?}", first.at(50, 50));
    assert!(blue(second.at(50, 50)), "frame 1 paints the blue svg: {:?}", second.at(50, 50));
}
