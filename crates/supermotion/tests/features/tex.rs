use std::path::{Path, PathBuf};

use supermotion::{StillJob, render_still};

struct Picture {
    pixels: Vec<u8>,
    width: usize,
}

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tex/tex.tsx")
}

fn still(id: &str, frame: u32) -> Result<Picture, supermotion::Error> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let output = dir.path().join("tex.png");
    let mut job = StillJob::new(fixture(), &output);
    job.composition = Some(id.to_owned());
    job.frame = frame;
    render_still(&job)?;
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&output).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let width = reader.info().width as usize;
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    reader.next_frame(&mut pixels).expect("pixels");
    Ok(Picture { pixels, width })
}

fn pixels(picture: &Picture) -> impl Iterator<Item = &[u8]> {
    picture.pixels.chunks(4)
}

fn ink(picture: &Picture) -> usize {
    pixels(picture).filter(|pixel| pixel[0] > 128 || pixel[1] > 128 || pixel[2] > 128).count()
}

fn is_red(pixel: &[u8]) -> bool {
    pixel[0] > 200 && pixel[1] < 80 && pixel[2] < 80
}

fn red(picture: &Picture) -> usize {
    pixels(picture).filter(|pixel| is_red(pixel)).count()
}

fn red_centre(picture: &Picture) -> Option<(f64, f64)> {
    let mut total = (0.0, 0.0, 0usize);
    for (index, pixel) in pixels(picture).enumerate() {
        if is_red(pixel) {
            total.0 += (index % picture.width) as f64;
            total.1 += (index / picture.width) as f64;
            total.2 += 1;
        }
    }
    (total.2 > 0).then(|| (total.0 / total.2 as f64, total.1 / total.2 as f64))
}

#[test]
fn a_formula_draws_its_glyphs_and_its_fraction_bar() {
    let picture = still("static", 0).expect("renders");
    assert!(ink(&picture) > 300, "the fraction is inked: {}", ink(&picture));
}

#[test]
fn a_write_on_draws_glyph_by_glyph_from_its_start_frame() {
    assert_eq!(ink(&still("written", 0).expect("renders")), 0, "nothing is written before the start frame");
    let early = ink(&still("written", 40).expect("renders"));
    let late = ink(&still("written", 149).expect("renders"));
    assert!(early > 0, "the first glyphs are drawn by frame 40");
    assert!(late > early, "later frames have more written: {early} then {late}");
}

#[test]
fn a_morph_glides_a_matched_glyph_from_one_step_to_the_next() {
    let before = still("morphing", 10).expect("renders");
    let middle = still("morphing", 40).expect("renders");
    let after = still("morphing", 60).expect("renders");
    assert!(ink(&before) > 0 && ink(&after) > 0, "both steps are inked");
    let start = red_centre(&before).expect("the a is red in the first step");
    let end = red_centre(&after).expect("the a is red in the second step");
    let mid = red_centre(&middle).expect("the a is red mid-morph");
    assert!((start.0 - end.0).abs() > 20.0, "the a moves between the steps: {start:?} then {end:?}");
    assert!(
        (start.0.min(end.0)..=start.0.max(end.0)).contains(&mid.0),
        "mid-morph the a is between its two places: {start:?}, {mid:?}, {end:?}"
    );
    assert!(
        red(&middle) * 10 >= red(&before) * 9,
        "the matched a keeps its ink while it glides: {} and {}",
        red(&middle),
        red(&before)
    );
}

#[test]
fn an_empty_source_fails_the_render_and_names_the_component() {
    let error = still("empty", 0).err().expect("an empty TeX source is rejected");
    let message = error.to_string();
    assert!(message.contains("Tex") && message.contains("non-empty"), "{message}");
}

#[test]
fn a_width_narrower_than_the_formula_fails_the_render() {
    let error = still("narrow", 0).err().expect("a narrow width is rejected");
    let message = error.to_string();
    assert!(message.contains("width"), "{message}");
}

#[test]
fn a_texcolors_key_tints_its_token_and_only_that_token() {
    let picture = still("coloured", 0).expect("renders");
    assert!(red(&picture) > 20, "the x is red: {}", red(&picture));
    assert!(ink(&picture) > red(&picture) * 2, "the plus and the y keep the base colour");
}

#[test]
fn an_unknown_command_fails_the_render_and_names_it_with_its_position() {
    let error = still("unknown", 0).err().expect("\\foo is not a TeX command");
    let message = error.to_string();
    assert!(message.contains("\\foo"), "{message}");
    assert!(message.contains("position"), "{message}");
}

#[test]
fn a_formula_frame_is_bit_identical_when_rendered_again() {
    let first = still("static", 0).expect("renders");
    let again = still("static", 0).expect("renders");
    assert!(first.pixels == again.pixels, "the same frame renders the same bytes");
}

#[test]
fn every_export_of_the_tex_module_is_in_the_reference_page() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let page = std::fs::read_to_string(root.join("skills/supermotion/reference/blocks.md")).expect("the page");
    let source = std::fs::read_to_string(root.join("tsx/tex.tsx")).expect("the module");
    for line in source.lines() {
        let Some(rest) = line.strip_prefix("export ") else { continue };
        let Some(rest) = rest.strip_prefix("function ").or_else(|| rest.strip_prefix("const ")) else { continue };
        let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        assert!(
            page.contains(&format!("`{name}`")),
            "tsx/tex.tsx exports `{name}`, which the reference page does not name"
        );
    }
}
