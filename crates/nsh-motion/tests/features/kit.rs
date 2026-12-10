use std::path::PathBuf;

use nsh_motion::{StillJob, render_still};

fn still(props: Option<serde_json::Value>) -> Result<Vec<u8>, nsh_motion::Error> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("kit.png");
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/render/kit.tsx");
    let mut job = StillJob::new(entry, &out);
    job.props = props;
    render_still(&job)?;
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(out).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    reader.next_frame(&mut pixels).expect("pixels");
    Ok(pixels)
}

#[test]
fn the_first_frame_already_has_the_answer() {
    let tone = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/showcase/assets/tone.wav");
    let pixels = still(Some(serde_json::json!({ "src": tone }))).expect("renders");
    let lit = pixels[..320 * 4].chunks(4).filter(|pixel| pixel[0] > 128).count();
    assert!(lit > 0, "the bar's width comes from the sound's length");
}

#[test]
fn a_question_that_fails_fails_the_render() {
    let error = still(Some(serde_json::json!({ "src": "missing.wav" }))).expect_err("there is no such file");
    assert!(error.to_string().contains("missing.wav"), "{error}");
}
