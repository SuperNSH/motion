use std::path::{Path, PathBuf};

use supermotion::{FrameRange, FramesJob, Renderer, StillJob, render_frames, render_still};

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

fn still(entry: &str, frame: u32, props: Option<serde_json::Value>) -> Result<Still, supermotion::Error> {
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
fn use_lottie_info_reads_frame_count_and_markers_from_the_native_kit() {
    let dir = tempfile::tempdir().expect("a temp dir");
    std::fs::copy(fixture("info_src.tsx"), dir.path().join("info_src.tsx")).expect("the entry");
    std::fs::copy(fixture("bounce.json"), dir.path().join("bounce.json")).expect("the animation");
    let out = dir.path().join("info.png");
    render_still(&StillJob::new(dir.path().join("info_src.tsx"), &out)).expect("renders");
    let still = decode(&out);
    assert!(still.lit(119, 5) && !still.lit(120, 5), "the animation has 120 frames");
    assert!(still.lit(19, 25) && !still.lit(20, 25), "the file has two markers");
}

#[test]
fn lottie_renders_crisp_at_scale_two() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let one_out = dir.path().join("one.png");
    let two_out = dir.path().join("two.png");
    let mut one_job = StillJob::new(fixture("bounce.tsx"), &one_out);
    one_job.frame = 15;
    one_job.scale = 1.0;
    render_still(&one_job).expect("1x");
    let mut two_job = StillJob::new(fixture("bounce.tsx"), &two_out);
    two_job.frame = 15;
    two_job.scale = 2.0;
    render_still(&two_job).expect("2x");
    let one = decode(&one_out);
    let two = decode(&two_out);
    assert_eq!(two.width, one.width * 2, "scale 2 doubles the device width");
    assert_eq!(two.pixels.len(), one.pixels.len() * 4, "scale 2 quadruples the pixel area");
    let one_ball = one.matching(orange);
    let two_ball = two.matching(orange);
    let one_x = one_ball.iter().map(|point| point.0).min().expect("ball");
    let two_x = two_ball.iter().map(|point| point.0).min().expect("ball");
    assert!(
        (two_x as i64 - (one_x * 2) as i64).abs() <= 2,
        "the 2x edge lands at twice the 1x position: {one_x} vs {two_x}"
    );
    assert!(two_ball.len() > one_ball.len() * 3, "the 2x ball paints about four times the pixels");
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

fn still_with(
    entry: &str,
    frame: u32,
    props: Option<serde_json::Value>,
    renderer: Renderer,
) -> Result<Still, supermotion::Error> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("lottie.png");
    let mut job = StillJob::new(fixture(entry), &out);
    job.frame = frame;
    job.props = props;
    job.renderer = renderer;
    render_still(&job)?;
    Ok(decode(&out))
}

fn psnr_db(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let mse = a
        .iter()
        .zip(b.iter())
        .map(|(&x, &y)| {
            let d = f64::from(x) - f64::from(y);
            d * d
        })
        .sum::<f64>()
        / a.len() as f64;
    if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0_f64 * 255.0 / mse).log10() }
}

fn sequence_pixels(
    entry: &Path,
    renderer: Renderer,
    concurrency: usize,
    props: Option<serde_json::Value>,
) -> Vec<Vec<u8>> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let output = dir.path().join("frames");
    let mut job = FramesJob::new(entry, &output);
    job.frames = Some(FrameRange::new(12, 16).expect("a range").into());
    job.concurrency = Some(concurrency);
    job.renderer = renderer;
    job.props = props;
    render_frames(&job, |_| {}).expect("renders");
    (12..=16).map(|index| decode(&output.join(format!("frame-{index:05}.png"))).pixels).collect()
}

#[test]
fn native_lottie_features_render_cpu_and_gpu_with_determinism() {
    let recolor = serde_json::json!({ "recolor": true });
    let cpu = still_with("native_features.tsx", 15, Some(recolor.clone()), Renderer::Cpu).expect("renders");
    let mul = cpu.at(20, 25);
    assert!(mul[0] > 200 && mul[1] < 60 && mul[2] < 60, "multiply blend is red: {mul:?}");
    let diff = cpu.at(60, 25);
    assert!(diff[0] < 60 && diff[1] > 200 && diff[2] > 200, "difference blend is cyan: {diff:?}");
    assert!(cpu.at(95, 15).iter().all(|c| *c > 200), "merge subtract keeps the outer rect");
    assert!(cpu.at(120, 40).iter().all(|c| *c < 60), "merge subtract cuts the inner rect");
    let grad = cpu.at(175, 40);
    assert!(grad[0] > 200 && grad[2] < 60, "gradient start is opaque red: {grad:?}");
    assert!(cpu.at(225, 40).iter().all(|c| *c < 60), "gradient end fades to transparent");
    let ring = cpu.at(280, 22);
    assert!(ring[0] > 200 && ring[1] < 60, "luma matte keeps the stroked ring: {ring:?}");
    assert!(cpu.at(280, 40).iter().all(|c| *c < 60), "luma matte hides the ring centre");
    let remapped = cpu.at(40, 140);
    assert!(orange(remapped), "time remap moves the precomp dot to x 40: {remapped:?}");
    assert!(!orange(cpu.at(15, 140)), "time remap moves the dot off its first position");
    assert!(cpu.at(120, 120).iter().all(|c| *c > 200), "auto-orient turns the bar vertical");
    let recolored = cpu.at(200, 150);
    assert!(green(recolored), "colour override repaints the orange rect green: {recolored:?}");
    assert!(cpu.at(280, 150).iter().all(|c| *c > 200), "merge intersect keeps the inner rect");
    assert!(cpu.at(265, 150).iter().all(|c| *c < 60), "merge intersect cuts the outer rect");

    let plain = still_with("native_features.tsx", 15, None, Renderer::Cpu).expect("renders");
    assert!(orange(plain.at(200, 150)), "without overrides the rect stays orange");
    assert!(!green(plain.at(200, 150)));

    let entry = fixture("native_features.tsx");
    let cpu_1t = sequence_pixels(&entry, Renderer::Cpu, 1, Some(recolor.clone()));
    let cpu_4t = sequence_pixels(&entry, Renderer::Cpu, 4, Some(recolor.clone()));
    assert_eq!(cpu_1t, cpu_4t, "CPU 1T and 4T are bit-identical");
    assert_ne!(cpu_1t[0], cpu_1t[4], "the fixture animates across frames");

    if let Ok(gpu) = still_with("native_features.tsx", 15, Some(recolor.clone()), Renderer::Gpu) {
        let psnr = psnr_db(&cpu.pixels, &gpu.pixels);
        assert!(psnr > 40.0, "CPU vs GPU PSNR too low: {psnr:.2} dB");
        let gpu_1t = sequence_pixels(&entry, Renderer::Gpu, 1, Some(recolor.clone()));
        let gpu_4t = sequence_pixels(&entry, Renderer::Gpu, 4, Some(recolor));
        assert_eq!(gpu_1t, gpu_4t, "GPU 1T and 4T are bit-identical");
    }
}

#[test]
fn merge_path_modes_add_intersect_and_exclude_render() {
    let frame = still("native_merge_modes.tsx", 0, None).expect("renders");
    assert!(frame.at(30, 50)[0] > 200, "union keeps the left rect");
    assert!(frame.at(55, 50)[0] > 200, "union keeps the overlap");
    assert!(frame.at(80, 50)[0] > 200, "union keeps the right rect");
    assert!(frame.at(150, 50)[0] > 200, "intersect keeps the shared area");
    assert!(frame.at(135, 50)[0] < 60, "intersect cuts the outer area");
    assert!(frame.at(230, 50)[0] > 200, "exclude keeps the left only area");
    assert!(frame.at(250, 50)[0] < 60, "exclude cuts the overlap");
    assert!(frame.at(270, 50)[0] > 200, "exclude keeps the right only area");
}

#[test]
fn deep_precomp_nesting_and_invalid_json_fail_cleanly() {
    let dir = tempfile::tempdir().expect("a temp dir");
    std::fs::write(dir.path().join("nsh.json"), "{}").expect("an app file");
    std::fs::write(dir.path().join("bad.json"), b"{ nope").expect("bad json");
    let bad_entry = dir.path().join("bad.tsx");
    std::fs::write(
        &bad_entry,
        r#"import { mount } from "nsh";
import { Composition, Lottie } from "supermotion";
function Scene() { return <Lottie src="bad.json" />; }
mount(() => <Composition id="bad" width={64} height={64} fps={30} durationInFrames={1} component={Scene} />);
"#,
    )
    .expect("write entry");
    let out = dir.path().join("bad.png");
    let bad = render_still(&StillJob::new(&bad_entry, &out)).expect_err("invalid JSON fails");
    let message = bad.to_string();
    assert!(message.contains("JSON") || message.contains("json"), "{message}");

    let transform = serde_json::json!({
        "o": {"a": 0, "k": 100},
        "r": {"a": 0, "k": 0},
        "p": {"a": 0, "k": [32, 32]},
        "a": {"a": 0, "k": [0, 0]},
        "s": {"a": 0, "k": [100, 100]}
    });
    let mut assets = Vec::new();
    for index in 0..18 {
        let layer = if index == 17 {
            serde_json::json!({
                "ddd": 0, "ind": 1, "ty": 4, "nm": "Dot", "sr": 1, "ip": 0, "op": 1,
                "st": 0, "ks": transform,
                "shapes": [{"ty": "gr", "it": [
                    {"ty": "el", "p": {"a": 0, "k": [0, 0]}, "s": {"a": 0, "k": [8, 8]}, "d": 1},
                    {"ty": "fl", "c": {"a": 0, "k": [1, 1, 1]}, "o": {"a": 0, "k": 100}, "r": 1},
                    {"ty": "tr", "p": {"a": 0, "k": [0, 0]}, "a": {"a": 0, "k": [0, 0]}, "s": {"a": 0, "k": [100, 100]}, "r": {"a": 0, "k": 0}, "o": {"a": 0, "k": 100}, "sk": {"a": 0, "k": 0}, "sa": {"a": 0, "k": 0}}
                ]}]
            })
        } else {
            serde_json::json!({
                "ddd": 0, "ind": 1, "ty": 0, "nm": "Nested", "refId": format!("c{}", index + 1),
                "sr": 1, "ip": 0, "op": 1, "st": 0, "ks": transform
            })
        };
        assets.push(serde_json::json!({"id": format!("c{}", index), "layers": [layer]}));
    }
    let root = serde_json::json!({
        "v": "5.7.4", "fr": 30, "ip": 0, "op": 1, "w": 64, "h": 64, "ddd": 0, "assets": assets,
        "layers": [{"ddd": 0, "ind": 1, "ty": 0, "nm": "Nested", "refId": "c0", "sr": 1, "ip": 0, "op": 1, "st": 0, "ks": transform}]
    });
    std::fs::write(dir.path().join("deep.json"), serde_json::to_vec(&root).unwrap()).expect("deep json");
    let deep_entry = dir.path().join("deep.tsx");
    std::fs::write(
        &deep_entry,
        r#"import { mount } from "nsh";
import { Composition, Lottie } from "supermotion";
function Scene() { return <Lottie src="deep.json" />; }
mount(() => <Composition id="deep" width={64} height={64} fps={30} durationInFrames={1} component={Scene} />);
"#,
    )
    .expect("write deep entry");
    let deep_out = dir.path().join("deep.png");
    let deep = render_still(&StillJob::new(&deep_entry, &deep_out)).expect_err("depth is bounded");
    let message = deep.to_string();
    assert!(message.contains("nest") || message.contains("depth") || message.contains("precomp"), "{message}");
}
