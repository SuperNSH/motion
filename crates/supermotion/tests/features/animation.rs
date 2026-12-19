use std::{fs::File, io::BufReader, path::PathBuf};

use serde_json::json;
use supermotion::{StillJob, render_still};

#[derive(Debug)]
struct Picture {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Picture {
    fn at(&self, x: usize, y: usize) -> [u8; 4] {
        let offset = (y * self.width + x) * 4;
        [self.pixels[offset], self.pixels[offset + 1], self.pixels[offset + 2], self.pixels[offset + 3]]
    }

    fn lit_columns(&self, y: usize) -> usize {
        (0..self.width).filter(|&x| self.at(x, y)[0] > 128).count()
    }

    fn lit_rows(&self, x: usize) -> usize {
        (0..self.height).filter(|&y| self.at(x, y)[0] > 128).count()
    }

    fn first_lit(&self, y: usize) -> Option<usize> {
        (0..self.width).find(|&x| self.at(x, y)[0] > 128)
    }
}

fn render(fixture: &str, frame: u32, props: Option<serde_json::Value>) -> Result<Picture, supermotion::Error> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("still.png");
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/animation").join(fixture);
    let mut job = StillJob::new(entry, &out);
    job.frame = frame;
    job.props = props;
    render_still(&job)?;
    let mut reader =
        png::Decoder::new(BufReader::new(File::open(&out).expect("the still"))).read_info().expect("a PNG");
    let (width, height, colour) =
        (reader.info().width as usize, reader.info().height as usize, reader.info().color_type);
    let mut buffer = vec![0; reader.output_buffer_size().expect("a size")];
    reader.next_frame(&mut buffer).expect("pixels");
    let pixels = match colour {
        png::ColorType::Rgba => buffer,
        png::ColorType::Rgb => buffer.chunks(3).flat_map(|pixel| [pixel[0], pixel[1], pixel[2], 255]).collect(),
        other => panic!("an unexpected PNG colour type: {other:?}"),
    };
    Ok(Picture { width, height, pixels })
}

#[test]
fn easings_land_on_their_values() {
    let picture = render("easing.tsx", 0, None).expect("renders");
    let expected = [75.0, 356.25, 250.0, 465.85, 62.5, 14.92];
    for (row, want) in expected.iter().enumerate() {
        let found = picture.first_lit(row * 20 + 10).expect("a marker") as f64;
        assert!((found - want).abs() <= 1.5, "row {row}: the marker is at {found}, expected {want}");
    }
}

#[test]
fn springs_wait_for_their_delay_take_their_velocity_and_settle() {
    let early = render("spring.tsx", 2, None).expect("renders");
    assert_eq!(early.lit_columns(10), 0, "a delayed spring is at rest before its delay");
    let kicked = early.lit_columns(40);
    let rest = early.lit_columns(100);
    assert!(kicked > rest + 20, "a velocity of 3 is ahead of a spring at rest: {kicked} against {rest}");
    let stretched = render("spring.tsx", 30, None).expect("renders");
    assert!(stretched.lit_columns(70).abs_diff(300) <= 1, "durationInFrames reaches the target on its last frame");
    let settled = render("spring.tsx", 120, None).expect("renders");
    assert!(settled.lit_columns(10).abs_diff(300) <= 2, "a delayed spring settles on its target");
}

#[test]
fn keyframes_hold_at_both_ends_and_blend_between_them() {
    let early = render("keyframes.tsx", 5, None).expect("renders");
    assert_eq!(early.lit_columns(10), 50, "a number keyframe is linear between its frames");
    assert_eq!(early.lit_columns(70), 40, "of two keyframes at one frame, the later one holds");
    let colour = early.at(50, 40);
    assert!(colour[0].abs_diff(128) <= 2 && colour[2].abs_diff(128) <= 2 && colour[1] == 0, "{colour:?}");
    let middle = render("keyframes.tsx", 10, None).expect("renders");
    assert_eq!(middle.lit_columns(70), 60, "a later keyframe blends from the held value");
    let late = render("keyframes.tsx", 20, None).expect("renders");
    assert_eq!(late.lit_columns(10), 100, "the last value holds after its frame");
}

#[test]
fn an_out_animation_is_timed_to_the_end_of_its_sequence() {
    let whole = render("animate-exit.tsx", 5, None).expect("renders");
    assert_eq!(whole.at(50, 50)[0], 255, "the picture is whole before its exit starts");
    let exiting = render("animate-exit.tsx", 18, None).expect("renders");
    assert!(exiting.at(50, 50)[0].abs_diff(26) <= 3, "the exit is at 0.9 of its way on the frame before the last");
    let ended = render("animate-exit.tsx", 19, None).expect("renders");
    assert_eq!(ended.at(50, 50)[0], 0, "the exit reaches its end on the sequence's last frame");
    let over = render("animate-exit.tsx", 25, None).expect("renders");
    assert_eq!(over.at(50, 50)[0], 0, "nothing shows after the sequence");
}

#[test]
fn stagger_starts_each_child_one_step_after_the_one_before() {
    let early = render("stagger.tsx", 5, None).expect("renders");
    let box_at = |picture: &Picture, index: usize| picture.at(20 + 60 * index + 20, 40)[0];
    assert!(box_at(&early, 0).abs_diff(128) <= 3, "the first child is half way in");
    assert_eq!(box_at(&early, 1), 0, "the second child has not started");
    assert_eq!(box_at(&early, 2), 0, "the third child has not started");
    let later = render("stagger.tsx", 15, None).expect("renders");
    assert!(box_at(&later, 2).abs_diff(128) <= 3, "the third child starts at frame 10");
}

#[test]
fn idle_spin_turns_the_shape_once_per_period() {
    let upright = render("idle.tsx", 0, None).expect("renders");
    assert_eq!(upright.at(150, 100)[0], 255, "the bar lies along x at frame 0");
    assert_eq!(upright.at(100, 150)[0], 0);
    let turned = render("idle.tsx", 1, None).expect("renders");
    assert_eq!(turned.at(150, 100)[0], 0, "a quarter of the period later the bar has turned");
    assert_eq!(turned.at(100, 150)[0], 255);
}

#[test]
fn baked_curves_follow_their_function() {
    let before_step = render("baked.tsx", 10, None).expect("renders");
    assert_eq!(before_step.at(10, 30)[0], 255, "the square sits at 0 before the step");
    assert_eq!(before_step.at(210, 30)[0], 0);
    let after_step = render("baked.tsx", 40, None).expect("renders");
    assert_eq!(after_step.at(210, 30)[0], 255, "the square has jumped to 200 after the step");
    let wave = render("baked.tsx", 300, None).expect("renders");
    let want = 100.0 + 100.0 * (300.0_f64 * 0.1).sin();
    let found = wave.first_lit(70).expect("the square") as f64;
    assert!((found - want).abs() <= 1.5, "the square is at {found}, expected {want}");
}

#[test]
fn colour_blends_follow_their_space() {
    let picture = render("colours.tsx", 0, None).expect("renders");
    let rgb = picture.at(50, 50);
    assert!(rgb[..3].iter().all(|channel| channel.abs_diff(128) <= 2), "rgb mid is grey: {rgb:?}");
    let oklab = picture.at(150, 50);
    assert!(
        rgb[..3].iter().zip(&oklab[..3]).any(|(a, b)| a.abs_diff(*b) >= 10),
        "oklab mid is not the rgb mid: {oklab:?}"
    );
    let fade = picture.at(250, 50);
    assert!(
        fade[0].abs_diff(128) <= 2 && fade[1] <= 2 && fade[2] <= 2,
        "a fade from transparent keeps the hue: {fade:?}"
    );
    let hue = picture.at(350, 50);
    assert!(
        hue[..3].iter().zip([128, 0, 128]).any(|(a, b)| a.abs_diff(b) >= 15),
        "oklch mid differs from the rgb mid: {hue:?}"
    );
}

#[test]
fn seeded_noise_and_random_repeat_per_seed() {
    let first = render("noise.tsx", 0, None).expect("renders");
    let again = render("noise.tsx", 0, None).expect("renders");
    assert!(first.pixels == again.pixels, "the same seed draws the same picture");
    let other = render("noise.tsx", 0, Some(json!({ "seed": "b" }))).expect("renders");
    assert!(first.pixels != other.pixels, "another seed draws another picture");
}

#[test]
fn all_twenty_one_presets_enter_and_render() {
    let start = render("all-presets.tsx", 0, None).expect("renders");
    assert_eq!(start.at(4, 14)[0], 0, "the first preset starts hidden");
    assert_eq!(start.at(204, 14)[0], 0, "the last preset starts hidden");
    let middle = render("all-presets.tsx", 5, None).expect("renders");
    assert!(
        middle.at(4, 14)[0].abs_diff(223) <= 2,
        "the first preset is half way in at frame 5: {:?}",
        middle.at(4, 14)
    );
    assert_eq!(middle.at(14, 12)[0], 0, "fade-up starts 5 px lower, so row 12 is still empty");
    assert!(middle.at(14, 20)[0].abs_diff(223) <= 2, "fade-up is at its opacity half way in: {:?}", middle.at(14, 20));
    assert_eq!(middle.at(54, 20)[0], 255, "slide-up is 5 px down, still inside its box");
    assert_eq!(middle.at(54, 12)[0], 0, "slide-up starts 5 px lower, so row 12 is still empty");
    assert!(middle.at(94, 14)[0].abs_diff(223) <= 2, "zoom is at its opacity half way in: {:?}", middle.at(94, 14));
    let entered = render("all-presets.tsx", 10, None).expect("renders");
    assert_eq!(entered.at(4, 14)[0], 255, "the first preset is at rest");
    assert_eq!(entered.at(204, 14)[0], 255, "the last preset is at rest");
}

#[test]
fn an_unknown_preset_fails_the_render_by_name() {
    let error = render("bad-preset.tsx", 0, None).expect_err("there is no such preset");
    assert!(error.to_string().contains("slide-sideways"), "{error}");
}

#[test]
fn keyframes_of_different_kinds_fail_the_render() {
    let error = render("bad-keyframes.tsx", 0, None).expect_err("a number and an array do not blend");
    assert!(error.to_string().contains("keyframes"), "{error}");
}

#[test]
fn style_overrides_survive_the_animation() {
    let picture = render("style-override.tsx", 10, None).expect("renders");
    let kept = picture.at(40, 40);
    assert!(kept[0].abs_diff(128) <= 2, "the caller's opacity of 0.5 is kept: {kept:?}");
    assert_eq!(picture.at(95, 40)[0], 0, "the caller's translateX moves the box to x 110");
    assert_eq!(picture.at(130, 40)[0], 255, "the moved box is whole once it has entered");
}

#[test]
fn an_inner_stagger_does_not_compound_with_the_outer_one() {
    let picture = render("stagger-nested.tsx", 15, None).expect("renders");
    let found: [u8; 3] = [40, 100, 160].map(|x| picture.at(x, 40)[0]);
    let want: [u8; 3] = [128, 85, 43];
    for index in 0..3 {
        assert!(
            found[index].abs_diff(want[index]) <= 2,
            "child {index} is at {}, expected {}",
            found[index],
            want[index]
        );
    }
}

#[test]
fn idle_float_pulse_and_shake_move_their_shapes() {
    let rest = render("idle-kinds.tsx", 0, None).expect("renders");
    assert_eq!(rest.at(30, 25)[0], 255, "the float box sits on its rest row at frame 0");
    assert_eq!(rest.at(119, 40)[0], 0, "the pulse box is at its rest size at frame 0");
    let moved = render("idle-kinds.tsx", 15, None).expect("renders");
    assert_eq!(moved.at(30, 25)[0], 0, "the float box has dropped 10 px at frame 15");
    assert_eq!(moved.at(30, 65)[0], 255, "the float box is 10 px lower at frame 15");
    assert_eq!(moved.at(119, 40)[0], 255, "the pulse box has grown to 1.05 times its size at frame 15");
    assert_eq!(moved.at(204, 40)[0], 0, "the shake box has moved off column 204 at frame 15");
    assert_eq!(moved.at(206, 40)[0], 255, "the shake box covers column 206 at frame 15");
}

#[test]
fn colour_stops_blend_through_their_own_segment() {
    let picture = render("colour-stops.tsx", 0, None).expect("renders");
    let oklch = picture.at(50, 50);
    assert!(
        oklch[..3].iter().zip([116, 163, 255]).all(|(channel, want)| channel.abs_diff(want) <= 3),
        "a white stop between red and blue takes blue's hue in oklch: {oklch:?}"
    );
    let hsl = picture.at(150, 50);
    assert!(
        hsl[..3].iter().zip([159, 159, 223]).all(|(channel, want)| channel.abs_diff(want) <= 3),
        "a white stop between red and blue takes blue's hue in hsl: {hsl:?}"
    );
}

#[test]
fn colour_spaces_do_not_invent_a_hue_for_greys_and_black() {
    let picture = render("colour-hue.tsx", 0, None).expect("renders");
    let cases: [(usize, [u8; 3]); 4] =
        [(50, [116, 163, 255]), (150, [159, 159, 223]), (250, [64, 191, 64]), (350, [34, 0, 0])];
    for (x, want) in cases {
        let found = picture.at(x, 50);
        assert!(
            found[..3].iter().zip(want).all(|(channel, expected)| channel.abs_diff(expected) <= 3),
            "the swatch at x {x} is {found:?}, expected {want:?}"
        );
    }
}

#[test]
fn seeded_noise_random_and_interpolated_style_hold_their_values() {
    let picture = render("values.tsx", 5, None).expect("renders");
    let heights: [usize; 7] = [64, 39, 54, 30, 20, 33, 40];
    for (index, want) in heights.iter().enumerate() {
        let found = picture.lit_rows(30 + 30 * index);
        assert!(found.abs_diff(*want) <= 1, "bar {index} is {found} tall, expected {want}");
    }
    assert_eq!(picture.at(45, 155)[0], 0);
    assert_eq!(picture.at(55, 155)[0], 255, "the interpolated translate moves the box to x 50");
    assert_eq!(picture.at(65, 155)[0], 0);
}

#[test]
fn a_bad_keyframe_colour_fails_when_the_keyframes_are_built() {
    let error = render("bad-colour-keyframe.tsx", 0, None).expect_err("blue-ish is not a colour");
    assert!(error.to_string().contains("keyframes: keyframe 1"), "{error}");
    assert!(error.to_string().contains("blue-ish"), "{error}");
}

#[test]
fn a_keyframe_unit_that_differs_from_the_first_fails_the_render_by_name() {
    let error = render("bad-unit-keyframe.tsx", 0, None).expect_err("5em is not in px");
    assert!(error.to_string().contains("keyframes: keyframe 1"), "{error}");
    assert!(error.to_string().contains("5em"), "{error}");
}

#[test]
fn a_fractional_noise_seed_fails_the_render_by_name() {
    let error = render("bad-seed.tsx", 0, None).expect_err("0.5 is not a seed");
    assert!(error.to_string().contains("noise2D: seed must be an integer"), "{error}");
}

#[test]
fn a_bake_longer_than_its_cap_fails_by_name() {
    let error = render("bad-bake.tsx", 0, None).expect_err("30001 frames is over the cap");
    assert!(error.to_string().contains("20000"), "{error}");
}
