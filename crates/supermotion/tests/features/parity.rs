use std::path::PathBuf;

use serde_json::{Value, json};
use supermotion::{StillJob, render_still};

struct Picture {
    width: usize,
    pixels: Vec<u8>,
}

impl Picture {
    fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let index = (y * self.width + x) * 4;
        [self.pixels[index], self.pixels[index + 1], self.pixels[index + 2]]
    }
}

fn still(name: &str, props: Value, frame: u32) -> Result<Picture, supermotion::Error> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("still.png");
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/parity").join(name);
    let mut job = StillJob::new(entry, &out);
    job.props = Some(props);
    job.frame = frame;
    render_still(&job)?;
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&out).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let width = reader.info().width as usize;
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    reader.next_frame(&mut pixels).expect("pixels");
    Ok(Picture { width, pixels })
}

#[test]
fn a_sequence_with_layout_none_takes_its_place_in_the_parent_flow() {
    let shot = still("sequence.tsx", json!({ "mode": "layout" }), 0).expect("renders");
    assert_eq!(shot.at(25, 25), [255, 0, 0], "the sequence's box comes first");
    assert_eq!(shot.at(75, 25), [0, 255, 0], "the sibling follows it");
}

#[test]
fn a_loop_with_layout_none_takes_its_place_in_the_parent_flow() {
    let shot = still("sequence.tsx", json!({ "mode": "loop" }), 0).expect("renders");
    assert_eq!(shot.at(25, 25), [255, 0, 0], "the loop's box comes first");
    assert_eq!(shot.at(75, 25), [0, 255, 0], "the sibling follows it");
}

#[test]
fn a_series_item_with_layout_none_takes_its_place_in_the_parent_flow() {
    let shot = still("sequence.tsx", json!({ "mode": "series" }), 0).expect("renders");
    assert_eq!(shot.at(25, 25), [255, 0, 0], "the series item's box comes first");
    assert_eq!(shot.at(75, 25), [0, 255, 0], "the sibling follows it");
}

#[test]
fn a_premounted_or_postmounted_sequence_draws_nothing_outside_its_range() {
    let red = |frame| still("sequence.tsx", json!({ "mode": "premount" }), frame).expect("renders").at(25, 25);
    assert_eq!(red(2), [0, 0, 0], "premounted, hidden");
    assert_eq!(red(5), [255, 0, 0], "in range, shown");
    assert_eq!(red(9), [255, 0, 0], "last frame, shown");
    assert_eq!(red(12), [0, 0, 0], "postmounted, hidden");
}

#[test]
fn the_parity_helpers_pass_their_own_checks() {
    let shot = still("check.tsx", json!({}), 0).expect("renders");
    assert_eq!(shot.at(10, 10), [0, 255, 0], "a check failed: render tests/fixtures/parity/check.tsx to read which");
}
