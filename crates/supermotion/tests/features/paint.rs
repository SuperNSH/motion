use std::path::{Path, PathBuf};

use supermotion::{StillJob, render_still};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/paint").join(name)
}

fn render(entry: &Path, frame: u32, composition: Option<&str>) -> (usize, Vec<u8>) {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("paint.png");
    let mut job = StillJob::new(entry, &out);
    job.frame = frame;
    job.composition = composition.map(str::to_owned);
    render_still(&job).expect("renders");
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&out).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let width = reader.info().width as usize;
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    reader.next_frame(&mut pixels).expect("pixels");
    (width, pixels)
}

fn at(width: usize, pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
    let offset = (y * width + x) * 4;
    [pixels[offset], pixels[offset + 1], pixels[offset + 2], pixels[offset + 3]]
}

fn fnv1a(pixels: &[u8]) -> u64 {
    pixels.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3))
}

#[test]
fn a_faded_shadow_is_painted_past_its_box() {
    let (width, pixels) = render(&fixture("glow.tsx"), 0, None);
    assert!(at(width, &pixels, 94, 100)[0] > 0, "the glow 6 points outside the faded box is painted");
    assert_eq!(at(width, &pixels, 80, 100)[0], 7, "the glow is still painted 20 points out");
    assert_eq!(at(width, &pixels, 10, 100)[0], 0, "the glow stops where its blur does");
    assert!(at(width, &pixels, 160, 100)[0].abs_diff(128) <= 2, "the box is half opaque over black");
    assert_eq!(at(width, &pixels, 239, 100)[0], 7, "the glow is still painted 20 points out on the right");
    assert_eq!(at(width, &pixels, 160, 160)[0], 6, "the glow is still painted 20 points below");
    assert_eq!(fnv1a(&pixels), 0xcf4d_0298_7d74_e435, "the frame paints as it did before the layer bounds");
}

#[test]
fn a_blur_filter_spreads_past_its_box() {
    let (width, pixels) = render(&fixture("blur.tsx"), 0, None);
    assert!(at(width, &pixels, 90, 100)[0] > 0, "the blur reaches 20 points past the box");
    assert_eq!(at(width, &pixels, 40, 100)[0], 0, "the blur stops short of 70 points");
    assert!(at(width, &pixels, 229, 100)[0] > 0, "the blur reaches 20 points past the box's right edge");
    assert_eq!(at(width, &pixels, 279, 100)[0], 0, "the blur stops short of 70 points on the right");
    assert!(at(width, &pixels, 160, 180)[0] > 0, "the blur reaches 30 points past the box's bottom edge");
}

#[test]
fn a_shadow_of_a_faded_box_reaches_past_its_right_and_bottom_edges() {
    let (width, pixels) = render(&fixture("fade.tsx"), 0, None);
    assert_eq!(width, 640);
    assert_eq!(at(width, &pixels, 560, 265)[0], 2, "the shadow 20 points right of the box");
    assert_eq!(at(width, &pixels, 565, 265)[0], 0, "the shadow stops 25 points right of the box");
    assert_eq!(at(width, &pixels, 460, 320)[0], 2, "the shadow 20 points below the box");
    assert_eq!(fnv1a(&pixels), 0xb6a1_2748_ba92_6435, "the frame paints as it did before the layer bounds");
}

#[test]
fn a_rotated_and_mirrored_fade_is_painted_where_its_box_is() {
    let (width, pixels) = render(&fixture("rotated.tsx"), 0, None);
    assert!(at(width, &pixels, 380, 180)[0].abs_diff(128) <= 2, "a point inside the box");
    assert!(at(width, &pixels, 260, 180)[0].abs_diff(128) <= 2, "the mirrored point inside the box");
    assert_eq!(at(width, &pixels, 432, 245), [0, 0, 0, 255], "a point beyond the box's edge is clear");
}

#[test]
fn a_repeated_photo_paints_the_same_pixels_each_time() {
    let (width, pixels) = render(&fixture("photos.tsx"), 0, None);
    let painted = (0..120)
        .step_by(3)
        .flat_map(|dy| (0..120).step_by(3).map(move |dx| (dx, dy)))
        .filter(|&(dx, dy)| at(width, &pixels, 40 + dx, 100 + dy)[3] > 0);
    let mut count = 0;
    for (dx, dy) in painted {
        count += 1;
        assert_eq!(
            at(width, &pixels, 40 + dx, 100 + dy),
            at(width, &pixels, 190 + dx, 100 + dy),
            "the second copy differs at ({dx}, {dy})"
        );
    }
    assert!(count > 100, "the photo covers its box: {count} painted samples");
}

#[test]
fn the_reel_shows_its_progress_bar_up_to_the_frame() {
    let example = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/features/paint.tsx");
    let (width, pixels) = render(&example, 290, Some("paint"));
    assert_eq!(width, 1920);
    assert!(at(width, &pixels, 1700, 980)[2] > 200, "the bar is filled at x = 1700");
    assert!(at(width, &pixels, 1800, 980)[2] < 100, "the bar's track is unfilled at x = 1800");
}
