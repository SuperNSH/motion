use std::{path::PathBuf, process::Command};

use nsh_media::{Hardware, ffmpeg_binary};
use nsh_motion::{RenderJob, StillJob, render, render_still};
use nsh_render::Gpu;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/effects").join(name)
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("nsh-motion-effects-{name}-")).tempdir().expect("a temp dir")
}

fn require_gpu() -> bool {
    std::env::var_os("NSH_REQUIRE_GPU").is_some_and(|value| !value.is_empty())
}

fn have_gpu() -> bool {
    if Gpu::lazy().available() {
        return true;
    }
    assert!(!require_gpu(), "NSH_REQUIRE_GPU is set, and this machine has no GPU adapter");
    eprintln!("skipping: no GPU adapter on this machine");
    false
}

fn have_ffmpeg() -> bool {
    if Command::new(ffmpeg_binary()).arg("-version").output().map(|output| output.status.success()).unwrap_or(false) {
        true
    } else {
        eprintln!("skipping: ffmpeg is not available");
        false
    }
}

struct Still {
    width: u32,
    pixels: Vec<u8>,
}

impl Still {
    fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let offset = ((y * self.width + x) * 4) as usize;
        self.pixels[offset..offset + 4].try_into().expect("four bytes")
    }
}

fn still(entry: &str, frame: u32) -> Result<Still, nsh_motion::Error> {
    let dir = scratch("still");
    let output = dir.path().join("frame.png");
    let mut job = StillJob::new(fixture(entry), &output);
    job.frame = frame;
    render_still(&job)?;
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&output).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("a buffer size")];
    let info = reader.next_frame(&mut pixels).expect("PNG pixels");
    assert_eq!(info.color_type, png::ColorType::Rgba);
    pixels.truncate(info.buffer_size());
    Ok(Still { width: info.width, pixels })
}

fn near(actual: [u8; 4], expected: [u8; 4], tolerance: i32) -> bool {
    actual.iter().zip(expected).all(|(a, e)| (i32::from(*a) - i32::from(e)).abs() <= tolerance)
}

fn hashes(entry: &str, workers: usize) -> Vec<String> {
    let dir = scratch("hashes");
    let output = dir.path().join("out.mp4");
    let hashes = dir.path().join("hashes.txt");
    let mut job = RenderJob::new(fixture(entry), &output);
    job.concurrency = Some(workers);
    job.frame_hashes = Some(hashes.clone());
    job.hardware = Hardware::Software;
    render(&job, |_| {}).expect("renders");
    std::fs::read_to_string(&hashes).expect("the hash file").lines().map(str::to_owned).collect()
}

#[test]
fn css_filters_apply_in_chain_order_and_leave_the_next_child_alone() {
    let frame = still("css.tsx", 0).expect("renders");
    assert!(near(frame.at(20, 20), [128, 255, 255, 255], 2), "brightness then invert: {:?}", frame.at(20, 20));
    assert!(near(frame.at(70, 20), [0, 255, 0, 255], 2), "an empty chain: {:?}", frame.at(70, 20));
}

#[test]
fn an_empty_chain_draws_its_children_exactly_as_no_wrapper_does() {
    let plain = still("plain.tsx", 0).expect("renders");
    let wrapped = still("empty_chain.tsx", 0).expect("renders");
    assert_eq!(plain.pixels, wrapped.pixels);
}

#[test]
fn a_bad_argument_fails_the_render_and_names_the_builder_and_value() {
    match still("bad_blur.tsx", 0) {
        Ok(_) => panic!("Fx.blur(-1) must fail the render"),
        Err(error) => {
            let text = error.to_string();
            assert!(text.contains("Fx.blur") && text.contains("-1"), "{text}");
        }
    }
}

#[test]
fn a_half_transparent_pixel_keeps_its_alpha_through_a_fused_pass() {
    if !have_gpu() {
        return;
    }
    let frame = still("premultiplied.tsx", 0).expect("renders");
    assert!(near(frame.at(100, 100), [64, 14, 0, 255], 2), "red at alpha 0.5: {:?}", frame.at(100, 100));
    assert!(near(frame.at(500, 100), [6, 54, 13, 255], 2), "green at alpha 0.3: {:?}", frame.at(500, 100));
}

#[test]
fn a_fused_pass_matches_the_same_colour_effects_run_as_separate_passes() {
    if !have_gpu() {
        return;
    }
    let fused = still("fused.tsx", 2).expect("renders");
    let unfused = still("unfused.tsx", 2).expect("renders");
    let worst = fused
        .pixels
        .iter()
        .zip(&unfused.pixels)
        .enumerate()
        .filter(|(index, _)| index % 4 != 3)
        .map(|(_, (a, b))| (i32::from(*a) - i32::from(*b)).abs())
        .max()
        .unwrap_or(0);
    assert!(worst <= 2, "the 8-bit intermediates of the separate passes differ by at most two levels, got {worst}");
}

#[test]
fn a_reveal_shows_its_child_only_behind_the_moving_edge() {
    let frame = still("reveal.tsx", 15).expect("renders");
    assert!(near(frame.at(20, 50), [255, 0, 0, 255], 2), "behind the edge: {:?}", frame.at(20, 50));
    assert!(near(frame.at(180, 50), [0, 0, 0, 255], 2), "ahead of the edge: {:?}", frame.at(180, 50));
}

#[test]
fn clip_to_a_circle_and_a_rounded_box_masks_the_corners() {
    let frame = still("clip.tsx", 0).expect("renders");
    assert!(near(frame.at(100, 100), [255, 0, 0, 255], 2), "circle centre: {:?}", frame.at(100, 100));
    assert!(near(frame.at(5, 5), [0, 0, 0, 255], 2), "circle corner: {:?}", frame.at(5, 5));
    assert!(near(frame.at(300, 100), [255, 0, 0, 255], 2), "rounded centre: {:?}", frame.at(300, 100));
    assert!(near(frame.at(203, 3), [0, 0, 0, 255], 2), "rounded corner: {:?}", frame.at(203, 3));
}

#[test]
fn clip_to_a_path_keeps_the_inside_of_the_outline() {
    if !have_gpu() {
        return;
    }
    let frame = still("clip_path.tsx", 0).expect("renders");
    assert!(near(frame.at(500, 150), [255, 0, 0, 255], 2), "inside the triangle: {:?}", frame.at(500, 150));
    assert!(near(frame.at(410, 150), [0, 0, 0, 255], 2), "outside the triangle: {:?}", frame.at(410, 150));
}

#[test]
fn particles_move_with_the_frame_and_repeat_exactly() {
    let first = still("particles.tsx", 0).expect("renders");
    let later = still("particles.tsx", 20).expect("renders");
    let again = still("particles.tsx", 20).expect("renders");
    assert_ne!(first.pixels, later.pixels, "the confetti moves between frames");
    assert_eq!(later.pixels, again.pixels, "a frame is a pure function of its number");
}

#[test]
fn a_fill_moves_with_the_frame_clock_and_is_the_same_for_any_worker_count() {
    if !have_gpu() || !have_ffmpeg() {
        return;
    }
    assert_ne!(still("plasma.tsx", 0).expect("renders").pixels, still("plasma.tsx", 5).expect("renders").pixels);
    let one = hashes("plasma.tsx", 1);
    assert_eq!(one.len(), 12);
    assert_eq!(one, hashes("plasma.tsx", 4));
}

#[test]
fn an_effect_parameter_read_from_the_frame_changes_between_frames() {
    let start = still("animated.tsx", 0).expect("renders");
    let end = still("animated.tsx", 30).expect("renders");
    assert!(near(start.at(10, 10), [255, 0, 0, 255], 2), "invert(0) keeps the red: {:?}", start.at(10, 10));
    assert!(near(end.at(10, 10), [0, 255, 255, 255], 2), "invert(1) makes it cyan: {:?}", end.at(10, 10));
    assert!(near(start.at(80, 24), [0, 0, 0, 255], 2), "a circle of 0.1 leaves the spot dark: {:?}", start.at(80, 24));
    let grown = still("animated.tsx", 60).expect("renders");
    assert!(near(grown.at(80, 24), [0, 255, 0, 255], 2), "a circle of 0.4 covers it: {:?}", grown.at(80, 24));
}

#[test]
fn a_path_command_the_clip_cannot_draw_fails_the_render() {
    match still("path_smooth.tsx", 0) {
        Ok(_) => panic!("a smooth curve must fail the render"),
        Err(error) => {
            let text = error.to_string();
            assert!(text.contains("path command \"S\" is not supported"), "{text}");
        }
    }
}

#[test]
fn a_resample_effect_takes_the_edge_pixel_at_the_border() {
    if !have_gpu() {
        return;
    }
    let frame = still("edge.tsx", 0).expect("renders");
    assert!(near(frame.at(0, 48), [255, 0, 0, 255], 2), "left edge: {:?}", frame.at(0, 48));
    assert!(near(frame.at(95, 48), [255, 0, 0, 255], 2), "right edge: {:?}", frame.at(95, 48));
}

#[test]
fn a_chain_longer_than_one_uniform_block_splits_into_passes_and_keeps_its_order() {
    if !have_gpu() {
        return;
    }
    let frame = still("long_chain.tsx", 0).expect("renders");
    assert!(
        near(frame.at(10, 10), [0, 0, 54, 255], 2),
        "the last tint runs after 200 identity tints: {:?}",
        frame.at(10, 10)
    );
}

#[test]
fn a_zero_radius_circle_hides_its_child() {
    let frame = still("circle_zero.tsx", 0).expect("renders");
    assert!(near(frame.at(48, 48), [0, 0, 0, 255], 2), "a radius of 0 shows nothing: {:?}", frame.at(48, 48));
}

#[test]
fn a_path_with_exponent_numbers_clips_to_its_outline() {
    if !have_gpu() {
        return;
    }
    let frame = still("path_exponent.tsx", 0).expect("renders");
    assert!(near(frame.at(50, 50), [255, 0, 0, 255], 2), "inside the square: {:?}", frame.at(50, 50));
    assert!(near(frame.at(5, 5), [0, 0, 0, 255], 2), "outside the square: {:?}", frame.at(5, 5));
}

#[test]
fn a_path_must_start_with_a_move() {
    match still("path_no_move.tsx", 0) {
        Ok(_) => panic!("a path without M must fail the render"),
        Err(error) => {
            let text = error.to_string();
            assert!(text.contains("the path must start with M"), "{text}");
        }
    }
}

#[test]
fn a_chain_that_gains_a_step_after_mount_fails_the_render() {
    match still("chain_changes.tsx", 7) {
        Ok(_) => panic!("a chain that changes shape must fail the render"),
        Err(error) => {
            let text = error.to_string();
            assert!(text.contains("the chain changed from 1 to 2 steps"), "{text}");
        }
    }
}

#[test]
fn a_bloom_lights_the_transparent_pixels_around_a_white_square() {
    if !have_gpu() {
        return;
    }
    let frame = still("bloom_halo.tsx", 0).expect("renders");
    let halo = frame.at(74, 100);
    assert!(halo[0] > 30 && halo[0] == halo[2], "the glow spills past the square's edge: {halo:?}");
    assert!(near(frame.at(5, 5), [0, 0, 0, 255], 2), "far from the square stays dark: {:?}", frame.at(5, 5));
}

#[test]
fn a_chromatic_aberration_draws_its_fringe_past_the_edge_of_the_alpha() {
    if !have_gpu() {
        return;
    }
    let frame = still("chromatic_alpha.tsx", 0).expect("renders");
    assert!(near(frame.at(34, 60), [0, 0, 255, 255], 2), "the blue fringe left of the square: {:?}", frame.at(34, 60));
}

#[test]
fn an_edge_weighs_a_nearly_transparent_neighbour_by_its_alpha() {
    if !have_gpu() {
        return;
    }
    let frame = still("edge_alpha.tsx", 0).expect("renders");
    let border = frame.at(100, 50);
    assert!(border[0] < 80, "a 4% white neighbour draws no strong edge on the black square: {border:?}");
}

#[test]
fn an_emboss_weighs_a_nearly_transparent_neighbour_by_its_alpha() {
    if !have_gpu() {
        return;
    }
    let frame = still("emboss_alpha.tsx", 0).expect("renders");
    let border = frame.at(100, 50);
    assert!(border[0] < 170, "a 4% white neighbour barely lifts the relief: {border:?}");
}

#[test]
fn a_cube_lut_maps_colours_through_its_3d_and_1d_tables() {
    if !have_gpu() {
        return;
    }
    let frame = still("lut.tsx", 0).expect("renders");
    assert!(near(frame.at(50, 50), [0, 255, 255, 255], 2), "the invert cube turns red cyan: {:?}", frame.at(50, 50));
    assert!(
        near(frame.at(150, 50), [128, 128, 128, 255], 2),
        "half intensity mixes white and black: {:?}",
        frame.at(150, 50)
    );
    assert!(near(frame.at(250, 50), [255, 255, 0, 255], 2), "the 1D table drops blue: {:?}", frame.at(250, 50));
    let plain = still("lut_plain.tsx", 0).expect("renders");
    let mut worst = 0;
    for y in 0..100 {
        for x in 300..400 {
            let (graded, source) = (frame.at(x, y), plain.at(x, y));
            for channel in 0..3 {
                worst = worst.max((i32::from(graded[channel]) - (255 - i32::from(source[channel]))).abs());
            }
        }
    }
    assert!(worst <= 3, "a 33-point invert cube, resampled to fit the shader, inverts the gradient: off by {worst}");
}

#[test]
fn a_malformed_cube_fails_the_render_and_names_the_builder() {
    match still("lut_bad.tsx", 0) {
        Ok(_) => panic!("a cube with too few rows must fail"),
        Err(error) => {
            let text = error.to_string();
            assert!(text.contains("Fx.lut") && text.contains("8 rows"), "{text}");
        }
    }
}

#[test]
fn levels_remap_the_input_range_gamma_and_output_range() {
    if !have_gpu() {
        return;
    }
    let frame = still("levels.tsx", 0).expect("renders");
    assert!(near(frame.at(50, 50), [0, 0, 0, 255], 2), "a black point of 0.5 crushes mid grey: {:?}", frame.at(50, 50));
    assert!(
        near(frame.at(150, 50), [128, 128, 128, 255], 2),
        "a white point of 0.5 doubles 0.25: {:?}",
        frame.at(150, 50)
    );
    assert!(
        near(frame.at(250, 50), [128, 128, 128, 255], 2),
        "a gamma of 2 lifts 0.25 to 0.5: {:?}",
        frame.at(250, 50)
    );
    assert!(near(frame.at(325, 50), [51, 51, 51, 255], 2), "black maps to the output black: {:?}", frame.at(325, 50));
    assert!(
        near(frame.at(375, 50), [153, 153, 153, 255], 2),
        "white maps to the output white: {:?}",
        frame.at(375, 50)
    );
}

#[test]
fn vibrance_saturates_muted_colours_more_than_grey_or_vivid_ones() {
    if !have_gpu() {
        return;
    }
    let frame = still("vibrance.tsx", 0).expect("renders");
    assert!(near(frame.at(50, 50), [128, 128, 128, 255], 2), "grey stays grey: {:?}", frame.at(50, 50));
    let muted = frame.at(150, 50);
    assert!(i32::from(muted[0]) - i32::from(muted[1]) > 48, "the muted red gains saturation: {muted:?}");
    assert!(near(frame.at(250, 50), [255, 0, 0, 255], 2), "pure red stays put: {:?}", frame.at(250, 50));
}

#[test]
fn a_tilt_shift_keeps_its_focus_band_sharp_and_blurs_away_from_it() {
    if !have_gpu() {
        return;
    }
    let frame = still("tilt_shift.tsx", 0).expect("renders");
    let sharp = frame.at(101, 100);
    assert!(sharp[0] < 8 || sharp[0] > 247, "inside the focus band the stripes stay crisp: {sharp:?}");
    let soft = frame.at(101, 5);
    assert!(soft[0] > 60 && soft[0] < 200, "far from the band the stripes blur to grey: {soft:?}");
    let lens = frame.at(301, 100);
    assert!(lens[0] > 60 && lens[0] < 200, "a lens blur blurs everywhere: {lens:?}");
}

#[test]
fn halftone_options_change_the_dots_and_the_defaults_draw_as_before() {
    if !have_gpu() {
        return;
    }
    let frame = still("halftone.tsx", 0).expect("renders");
    let shifted = |x0: u32| (0..120).flat_map(|y| (0..120).map(move |x| (x, y))).map(move |(x, y)| (x0 + x, y));
    let region = |x0: u32| shifted(x0).map(|(x, y)| frame.at(x, y)).collect::<Vec<_>>();
    assert_eq!(region(0), region(120), "spelling out the defaults draws the same dots");
    assert_ne!(region(0), region(240), "square dots differ from round ones");
    let solid = region(360);
    assert!(solid.iter().any(|p| p[0] > 200 && p[1] < 60 && p[2] < 60), "solid ink draws in its own colour");
}

#[test]
fn film_grain_follows_the_frame_and_spares_pure_black() {
    if !have_gpu() {
        return;
    }
    let first = still("film_grain.tsx", 0).expect("renders");
    let again = still("film_grain.tsx", 0).expect("renders");
    let later = still("film_grain.tsx", 1).expect("renders");
    assert_eq!(first.pixels, again.pixels, "a frame is a pure function of its number");
    assert_ne!(first.pixels, later.pixels, "the grain moves between frames");
    assert!((0..100).all(|x| near(first.at(x, 50), [0, 0, 0, 255], 1)), "black has no grain");
    assert!((100..200).any(|x| !near(first.at(x, 50), [128, 128, 128, 255], 4)), "mid grey has grain");
}

#[test]
fn an_anamorphic_flare_streaks_sideways_into_transparent_pixels() {
    if !have_gpu() {
        return;
    }
    let frame = still("anamorphic.tsx", 0).expect("renders");
    let side = frame.at(140, 50);
    assert!(side[2] > 30, "the streak reaches 35 points to the right: {side:?}");
    assert!(near(frame.at(100, 10), [0, 0, 0, 255], 4), "nothing streaks upward: {:?}", frame.at(100, 10));
}

#[test]
fn a_cube_domain_narrower_than_the_shader_can_print_fails_the_render() {
    match still("lut_narrow.tsx", 0) {
        Ok(_) => panic!("a domain of 4e-7 must fail rather than divide by zero"),
        Err(error) => {
            let text = error.to_string();
            assert!(text.contains("Fx.lut") && text.contains("DOMAIN_MAX"), "{text}");
        }
    }
}

#[test]
fn a_lut_followed_by_a_long_colour_chain_stays_under_the_shader_size_limit() {
    if !have_gpu() {
        return;
    }
    let frame = still("lut_long.tsx", 0).expect("renders");
    assert!(near(frame.at(50, 50), [0, 255, 255, 255], 3), "the LUT still inverts red: {:?}", frame.at(50, 50));
}
