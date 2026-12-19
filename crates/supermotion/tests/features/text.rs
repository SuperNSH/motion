use std::path::PathBuf;

use serde_json::{Value, json};
use supermotion::{StillJob, render_still};

const PRESETS: [&str; 10] = ["rise", "fade", "drop", "scale", "blur", "wave", "flip", "slide", "typewriter", "bounce"];

struct Picture {
    width: usize,
    pixels: Vec<u8>,
}

fn still(name: &str, props: Value, frame: u32) -> Picture {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("text.png");
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/text").join(name);
    let mut job = StillJob::new(entry, &out);
    job.props = Some(props);
    job.frame = frame;
    render_still(&job).expect("the still renders");
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&out).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let width = reader.info().width as usize;
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    reader.next_frame(&mut pixels).expect("pixels");
    Picture { width, pixels }
}

fn lit(pixel: &[u8]) -> bool {
    pixel[0].max(pixel[1]).max(pixel[2]) > 96
}

fn ink(picture: &Picture) -> usize {
    picture.pixels.chunks(4).filter(|pixel| lit(pixel)).count()
}

fn differing(left: &Picture, right: &Picture) -> usize {
    assert_eq!(left.pixels.len(), right.pixels.len(), "the stills differ in size");
    left.pixels
        .chunks(4)
        .zip(right.pixels.chunks(4))
        .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 64))
        .count()
}

fn rightmost_ink(picture: &Picture) -> Option<usize> {
    picture.pixels.chunks(4).enumerate().filter(|(_, pixel)| lit(pixel)).map(|(index, _)| index % picture.width).max()
}

fn assert_matches(plain: &Picture, animated: &Picture, what: &str) {
    assert!(ink(plain) > 0, "{what}: the plain text paints nothing");
    let changed = differing(plain, animated);
    let allowed = plain.pixels.len() / 4 / 100;
    assert!(changed <= allowed, "{what}: {changed} pixels differ from the plain text (allowed {allowed})");
}

#[test]
fn settled_animated_text_matches_plain_text_for_every_preset() {
    for preset in PRESETS {
        let plain = still("presets.tsx", json!({ "mode": "plain", "preset": preset }), 120);
        let animated = still("presets.tsx", json!({ "mode": "animated", "preset": preset }), 120);
        assert_matches(&plain, &animated, preset);
    }
}

#[test]
fn a_centred_animated_text_settles_where_a_centred_plain_text_does() {
    let plain = still("centred.tsx", json!({ "mode": "plain" }), 120);
    let animated = still("centred.tsx", json!({ "mode": "animated" }), 120);
    assert_matches(&plain, &animated, "centred lines");
}

#[test]
fn an_animated_text_is_still_moving_before_it_settles() {
    let early = still("presets.tsx", json!({ "mode": "animated", "preset": "rise" }), 2);
    let settled = still("presets.tsx", json!({ "mode": "animated", "preset": "rise" }), 120);
    assert!(differing(&early, &settled) > 0, "the first frames show the words before they arrive");
    assert!(ink(&early) < ink(&settled), "fewer pixels are lit before the words arrive");
}

#[test]
fn fit_text_never_overflows_the_width_it_is_given() {
    let picture = still("fit.tsx", json!({}), 0);
    let right = rightmost_ink(&picture).expect("the headline paints");
    assert!(right <= 302, "the headline reaches column {right}, past its 300 point width");
    assert!(right > 150, "the headline is far smaller than its width: column {right}");
}

#[test]
fn a_counter_settles_on_the_text_it_formats() {
    let plain = still("counter.tsx", json!({ "mode": "plain" }), 90);
    let counted = still("counter.tsx", json!({ "mode": "animated" }), 90);
    assert_matches(&plain, &counted, "Counter");
}

#[test]
fn a_counter_starts_below_its_target() {
    let start = still("counter.tsx", json!({ "mode": "animated" }), 0);
    let end = still("counter.tsx", json!({ "mode": "animated" }), 90);
    assert!(differing(&start, &end) > 0, "the count changes between its first and last frame");
}

#[test]
fn scramble_ends_on_the_plain_text() {
    let plain = still("scramble.tsx", json!({ "mode": "plain" }), 60);
    let scrambled = still("scramble.tsx", json!({ "mode": "animated" }), 60);
    assert_matches(&plain, &scrambled, "Scramble");
    let early = still("scramble.tsx", json!({ "mode": "animated" }), 3);
    assert!(differing(&early, &scrambled) > 0, "the characters change before they settle");
}

#[test]
fn a_typewriter_keeps_the_layout_of_the_full_text() {
    let plain = still("typewriter.tsx", json!({ "mode": "plain" }), 149);
    let typed = still("typewriter.tsx", json!({ "mode": "animated" }), 149);
    assert_matches(&plain, &typed, "Typewriter");
    let partial = still("typewriter.tsx", json!({ "mode": "animated" }), 20);
    assert!(ink(&partial) < ink(&typed), "fewer characters are lit while typing");
}

#[test]
fn every_effect_paints_ink() {
    for which in ["outline", "gradient", "highlight", "underline", "rolling", "path"] {
        let picture = still("effects.tsx", json!({ "which": which }), 45);
        assert!(ink(&picture) > 500, "{which} paints {} lit pixels", ink(&picture));
    }
}

#[test]
fn a_measured_width_is_the_width_the_text_paints() {
    let bar = still("measure.tsx", json!({ "mode": "bar" }), 0);
    let text = still("measure.tsx", json!({ "mode": "text" }), 0);
    let bar_right = rightmost_ink(&bar).expect("the bar paints");
    let text_right = rightmost_ink(&text).expect("the text paints");
    assert!(
        bar_right.abs_diff(text_right) <= 4,
        "the measured bar ends at column {bar_right}, the text at {text_right}"
    );
}

#[test]
fn number_wheel_rejects_pixel_like_digit_width() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("wheel.png");
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/text/wheel-bad.tsx");
    let mut job = StillJob::new(entry, &out);
    job.props = Some(json!({ "digitWidth": 34 }));
    let error = render_still(&job).expect_err("digitWidth 34 is rejected");
    let message = error.to_string();
    assert!(message.contains("em-multiplier") && message.contains("0.62") && message.contains("34"), "{message}");
}
