use std::path::{Path, PathBuf};

use nsh_motion::{FrameRange, FramesJob, StillJob, render_frames, render_still};

#[derive(Debug)]
struct Still {
    width: usize,
    pixels: Vec<u8>,
}

impl Still {
    fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let start = (y * self.width + x) * 4;
        [self.pixels[start], self.pixels[start + 1], self.pixels[start + 2]]
    }

    fn lit(&self, x: usize, y: usize) -> bool {
        self.at(x, y).iter().any(|channel| *channel > 60)
    }

    fn matching(&self, colour: fn([u8; 3]) -> bool) -> Vec<(usize, usize)> {
        self.pixels
            .chunks(4)
            .enumerate()
            .filter(|(_, pixel)| colour([pixel[0], pixel[1], pixel[2]]))
            .map(|(index, _)| (index % self.width, index / self.width))
            .collect()
    }
}

fn orange(pixel: [u8; 3]) -> bool {
    pixel[0] > 200 && (90..140).contains(&pixel[1]) && pixel[2] < 60
}

fn red(pixel: [u8; 3]) -> bool {
    pixel[0] > 200 && pixel[1] < 60 && pixel[2] < 60
}

fn green(pixel: [u8; 3]) -> bool {
    pixel[1] > 150 && pixel[0] < 100 && pixel[2] < 150
}

fn yellow(pixel: [u8; 3]) -> bool {
    pixel[0] > 200 && pixel[1] > 180 && pixel[2] < 150
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/lottie").join(name)
}

fn decode(path: &Path) -> Still {
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let width = reader.info().width as usize;
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    reader.next_frame(&mut pixels).expect("pixels");
    Still { width, pixels }
}

fn still(entry: &str, frame: u32, props: Option<serde_json::Value>) -> Result<Still, nsh_motion::Error> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("lottie.png");
    let mut job = StillJob::new(fixture(entry), &out);
    job.frame = frame;
    job.props = props;
    render_still(&job)?;
    Ok(decode(&out))
}

#[test]
fn an_ease_moves_the_dot_by_the_bezier_solved_by_hand() {
    let start = still("ease.tsx", 0, None).expect("renders").matching(orange);
    let middle = still("ease.tsx", 15, None).expect("renders").matching(orange);
    let end = still("ease.tsx", 30, None).expect("renders").matching(orange);
    let centre =
        |points: &[(usize, usize)]| points.iter().map(|point| point.0 as f64).sum::<f64>() / points.len() as f64;
    assert!((centre(&start) + 0.5 - 100.0).abs() < 0.5, "the dot starts at x 100");
    assert!((centre(&end) + 0.5 - 300.0).abs() < 0.5, "the dot ends at x 300");
    let x = centre(&middle) + 0.5;
    assert!(
        (x - 185.0).abs() < 0.5,
        "x(0.5) with control points (0.25, 0.2) and (0.75, 0.6) is 0.425 of the way: 185, got {x}"
    );
}

#[test]
fn a_trim_path_paints_only_the_share_it_keeps() {
    let still = still("trim_half.tsx", 0, None).expect("renders");
    assert!(still.lit(120, 180), "the line is painted from its start");
    assert!(still.lit(200, 180), "the line is painted to the middle of its length");
    assert!(!still.lit(320, 180), "the line stops at half its length (x 300)");
    assert!(!still.lit(440, 180), "the rest of the line is cut away");
}

#[test]
fn a_repeater_paints_its_count_of_copies() {
    let copies = still("repeat.tsx", 0, None).expect("renders").matching(green);
    let xs: Vec<usize> = copies.iter().map(|point| point.0).collect();
    assert_eq!(xs.iter().copied().min(), Some(90), "the first square is 20 wide, centred on x 100");
    assert_eq!(xs.iter().copied().max(), Some(309), "five copies 50 apart end at x 300");
    assert!(!xs.iter().any(|x| *x > 310), "a sixth copy is not drawn");
}

#[test]
fn an_alpha_matte_keeps_only_the_shape_of_the_layer_above() {
    let still = still("matte.tsx", 10, None).expect("renders");
    assert!(still.matching(red).len() > 30_000, "the disc of radius 100 is painted");
    assert!(still.at(320, 180)[0] > 200, "the centre of the matte is painted");
    assert!(still.at(440, 180)[0] < 60, "the red rectangle outside the disc is not painted");
    assert!(still.at(20, 20).iter().all(|channel| *channel < 60), "a corner of the frame is empty");
}

#[test]
fn a_held_animation_stops_on_its_last_frame() {
    let last = still("bounce.tsx", 119, None).expect("renders");
    let held = still("bounce.tsx", 150, None).expect("renders");
    assert_eq!(last.pixels, held.pixels, "past its end, the animation shows its last frame");
}

#[test]
fn loop_wraps_to_the_first_frame_and_reverse_starts_at_the_last() {
    let first = still("bounce.tsx", 10, None).expect("renders");
    let wrapped = still("bounce.tsx", 130, Some(serde_json::json!({ "loop": true }))).expect("renders");
    assert_eq!(first.pixels, wrapped.pixels, "frame 130 of a 120 frame loop is frame 10");
    let last = still("bounce.tsx", 119, None).expect("renders");
    let reversed = still("bounce.tsx", 0, Some(serde_json::json!({ "direction": "reverse" }))).expect("renders");
    assert_eq!(last.pixels, reversed.pixels, "reverse starts on the last frame");
}

#[test]
fn colors_recolour_the_fills_named_by_their_source_colour() {
    let plain = still("bounce.tsx", 0, None).expect("renders");
    assert!(!plain.matching(orange).is_empty(), "the ball is orange in the file");
    let recoloured = still("bounce.tsx", 0, Some(serde_json::json!({ "recolor": true }))).expect("renders");
    assert!(recoloured.matching(orange).is_empty(), "no orange is left");
    assert!(!recoloured.matching(green).is_empty(), "the ball is green");
}

#[test]
fn an_expression_on_a_property_fails_the_render_by_name() {
    let error = still("expression.tsx", 10, None).expect_err("expressions are not evaluated");
    let message = error.to_string();
    assert!(message.contains("expression") && message.contains("Ball"), "{message}");
}

#[test]
fn get_lottie_info_reads_the_frame_count_and_markers() {
    let still = still("info.tsx", 0, None).expect("renders");
    assert!(still.lit(119, 5) && !still.lit(120, 5), "the animation has 120 frames");
    assert!(still.lit(19, 25) && !still.lit(20, 25), "the file has two markers");
}

#[test]
fn a_text_layer_paints_its_glyphs_centred_on_its_anchor() {
    let glyphs = still("text.tsx", 20, None).expect("renders").matching(yellow);
    assert!(glyphs.len() > 500, "the title is painted");
    let mean = glyphs.iter().map(|point| point.0 as f64).sum::<f64>() / glyphs.len() as f64;
    assert!((mean - 320.0).abs() < 4.0, "centre justification centres the title on x 320, got {mean}");
}

#[test]
fn the_sample_animations_paint_their_frames() {
    for name in ["bounce", "burst", "precomp", "trim"] {
        let frame = still("samples.tsx", 60, Some(serde_json::json!({ "name": name }))).expect("renders");
        let painted = frame.pixels.chunks(4).filter(|pixel| pixel[..3].iter().any(|channel| *channel > 60)).count();
        assert!(painted > 500, "the {name} sample paints its frame 60, got {painted} lit pixels");
    }
}

#[test]
fn the_same_frame_alone_and_in_a_render_is_identical() {
    let alone = still("bounce.tsx", 40, None).expect("renders");
    let mut hashes = Vec::new();
    for concurrency in [1, 3] {
        let dir = tempfile::tempdir().expect("a temp dir");
        let output = dir.path().join("frames");
        let mut job = FramesJob::new(fixture("bounce.tsx"), &output);
        job.frames = Some(FrameRange::new(38, 42).expect("a range").into());
        job.concurrency = Some(concurrency);
        render_frames(&job, |_| {}).expect("renders");
        let frames: Vec<Vec<u8>> =
            (38..=42).map(|index| decode(&output.join(format!("frame-{index:05}.png"))).pixels).collect();
        assert_eq!(frames[2], alone.pixels, "frame 40 in a render matches frame 40 alone");
        hashes.push(frames);
    }
    assert_eq!(hashes[0], hashes[1], "one painter and three painters paint the same frames");
}

#[test]
fn a_rounded_rectangle_cuts_its_corners() {
    let still = still("rounded.tsx", 0, None).expect("renders");
    assert!(still.lit(320, 180), "the middle of the card is filled");
    assert!(still.lit(320, 133), "the top edge is filled between the corners");
    assert!(!still.lit(272, 132), "the corner outside the radius of 30 is cut away");
}

#[test]
fn trim_modes_trim_each_path_or_the_joined_length() {
    let still = still("trim_modes.tsx", 0, None).expect("renders");
    assert!(
        still.lit(200, 40) && !still.lit(350, 40),
        "simultaneously, each path is trimmed to its own half, x 100 to 300"
    );
    assert!(
        still.lit(200, 80) && !still.lit(350, 80),
        "simultaneously, the second path is trimmed to its own half too"
    );
    assert!(still.lit(480, 130), "individually, the first path takes the first half of the joined length");
    assert!(!still.lit(200, 170), "individually, the second path lies past the half and is not drawn");
    assert!(still.lit(290, 220) && !still.lit(350, 220), "a trim after its stroke still trims the path under it");
    assert!(
        still.lit(380, 290) && !still.lit(300, 260),
        "a rectangle trim starts at its top right corner and runs down"
    );
    assert!(
        still.lit(365, 320) && !still.lit(330, 320),
        "a quarter of the rectangle reaches 30 px along its bottom edge"
    );
}

#[test]
fn a_reversed_rectangle_runs_its_trim_the_other_way_round() {
    let still = still("rect_reversed.tsx", 0, None).expect("renders");
    assert!(still.lit(300, 130), "the trim runs left along the top edge from its corner");
    assert!(!still.lit(420, 180), "the right edge, reached first by a clockwise rectangle, is not drawn");
}

#[test]
fn a_repeater_copies_the_shape_for_a_fill_below_it() {
    let still = still("repeat_order.tsx", 0, None).expect("renders");
    for x in [100, 150, 200, 250] {
        assert!(still.lit(x, 180), "copy at x {x} is drawn");
    }
    assert!(!still.lit(300, 180), "there are four copies, not five");
}

#[test]
fn a_spatial_tangent_bends_the_path_between_its_keyframes() {
    let dot = still("spatial.tsx", 15, None).expect("renders").matching(orange);
    let count = dot.len() as f64;
    let x = dot.iter().map(|point| point.0 as f64).sum::<f64>() / count + 0.5;
    let y = dot.iter().map(|point| point.1 as f64).sum::<f64>() / count + 0.5;
    assert!(
        (x - 200.0).abs() < 0.5 && (y - 175.0).abs() < 0.5,
        "the out tangent of the first key and the in tangent of the second bend the midpoint to (200, 175), got ({x}, {y})"
    );
}

#[test]
fn a_layer_style_fails_the_render_by_name() {
    let error = still("layer_style.tsx", 0, None).expect_err("layer styles are not drawn");
    let message = error.to_string();
    assert!(message.contains("Card") && message.contains("Drop Shadow"), "{message}");
}

#[test]
fn an_animated_path_and_an_animated_mask_follow_their_keyframes() {
    let start = still("animated_path.tsx", 0, None).expect("renders");
    let middle = still("animated_path.tsx", 15, None).expect("renders");
    let line_y = |still: &Still| {
        let points = still.matching(orange);
        points.iter().map(|point| point.1 as f64).sum::<f64>() / points.len() as f64
    };
    assert!((line_y(&start) - 100.0).abs() < 1.0, "the path starts at y 100, got {}", line_y(&start));
    assert!((line_y(&middle) - 175.0).abs() < 1.0, "halfway through its linear keyframes the path is at y 175");
    assert!(start.at(240, 240)[0] < 60, "the mask is 100 to 200 at its first keyframe");
    assert!(middle.at(240, 240)[0] > 200, "the mask reaches 250 halfway, so (240, 240) is inside");
    assert!(middle.at(270, 270)[0] < 60, "(270, 270) is outside the mask halfway");
}

#[test]
fn an_embedded_image_is_written_out_and_drawn_at_its_size() {
    let dir = tempfile::tempdir().expect("a temp dir");
    std::fs::copy(fixture("image.tsx"), dir.path().join("image.tsx")).expect("the entry");
    std::fs::copy(fixture("image.json"), dir.path().join("image.json")).expect("the animation");
    let out = dir.path().join("image.png");
    render_still(&StillJob::new(dir.path().join("image.tsx"), &out)).expect("renders");
    let picture = decode(&out);
    let red_count = picture.matching(red).len();
    assert!(red_count > 5_000, "the 8 by 8 picture is scaled to 80 by 80 pixels, got {red_count} red pixels");
    assert!(picture.at(320, 180)[0] > 200, "the picture is centred on x 320, y 180");
}
