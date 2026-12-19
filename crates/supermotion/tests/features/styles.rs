use std::path::PathBuf;

use nsh_core::{ApproxTextEngine, MountItem, Points, Size};
use supermotion::{Driver, DriverOptions, StillJob, compile, render_still};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/styles/styles.tsx")
}

fn texts(id: &str) -> Vec<String> {
    let bundle = compile(&fixture()).expect("compiles");
    let mut driver = Driver::start_with(
        &bundle,
        Size::new(Points(640.0), Points(360.0)),
        1.0,
        ApproxTextEngine,
        DriverOptions::default(),
    )
    .expect("starts");
    driver.select(Some(id)).expect("selects");
    let batches = driver.step(0).expect("steps").batches;
    batches
        .iter()
        .flat_map(|batch| batch.items.iter())
        .filter_map(|item| match item {
            MountItem::Text { text, .. } => Some(text.text.clone()),
            _ => None,
        })
        .collect()
}

fn pixels(id: &str, frame: u32) -> Vec<u8> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let output = dir.path().join("frame.png");
    let mut job = StillJob::new(fixture(), &output);
    job.composition = Some(id.to_owned());
    job.frame = frame;
    render_still(&job).expect("renders");
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&output).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut pixels).expect("pixels");
    pixels.truncate(info.buffer_size());
    pixels
}

#[test]
fn the_style_presets_pass_their_own_checks() {
    assert_eq!(texts("check"), ["ok"]);
}

#[test]
fn use_theme_reads_the_nearest_theme_provider() {
    assert_eq!(texts("inside"), ["broadside-poster"]);
}

#[test]
fn a_theme_provider_styles_blocks_as_the_block_adapter_does() {
    let themed = pixels("card-themed", 40);
    assert!(themed == pixels("card-explicit", 40), "the provider paints what toBlockTheme paints");
    assert!(themed != pixels("card-plain", 40), "the provider changes the card");
}

#[test]
fn charts_take_a_style_from_a_provider_a_preset_or_a_palette() {
    let themed = pixels("bars-themed", 0);
    assert!(themed == pixels("bars-preset", 0), "a preset as theme paints what the provider paints");
    assert!(themed == pixels("bars-palette", 0), "toChartTheme paints what the provider paints");
    assert!(themed != pixels("bars-dark", 0), "the style changes the chart");
    assert!(pixels("bars-dark-in-provider", 0) == pixels("bars-dark", 0), "an explicit theme wins over the provider");
    assert!(pixels("bars-plain", 0) == pixels("bars-dark", 0), "without a provider a chart stays dark");
}

#[test]
fn maps_and_diagrams_take_the_provider_style() {
    let themed = pixels("map-themed", 0);
    assert!(themed == pixels("map-explicit", 0), "the provider paints what toGeoTheme paints");
    assert!(themed != pixels("map-plain", 0), "the provider changes the map");
    assert!(pixels("flow-themed", 30) != pixels("flow-plain", 30), "the provider changes the flow chart");
}

#[test]
fn a_boxed_caption_mode_draws_the_active_word_in_the_style_box_ink() {
    let frame = pixels("captions-boxed", 15);
    let near = |pixel: &[u8], hex: [u8; 3]| pixel.iter().zip(hex).all(|(&channel, want)| channel.abs_diff(want) <= 12);
    let width = 640;
    let pixel = |x: usize, y: usize| &frame[(y * width + x) * 4..(y * width + x) * 4 + 3];
    let boxed: Vec<(usize, usize)> = (0..360)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .filter(|&(x, y)| near(pixel(x, y), [0x9e, 0x2a, 0x1f]))
        .collect();
    assert!(!boxed.is_empty(), "the active word has its box");
    let (left, right) = (boxed.iter().map(|p| p.0).min().unwrap(), boxed.iter().map(|p| p.0).max().unwrap());
    let (top, bottom) = (boxed.iter().map(|p| p.1).min().unwrap(), boxed.iter().map(|p| p.1).max().unwrap());
    let ink = (top..=bottom)
        .flat_map(|y| (left..=right).map(move |x| (x, y)))
        .filter(|&(x, y)| near(pixel(x, y), [0xfb, 0xf8, 0xf1]))
        .count();
    let area = (right - left + 1) * (bottom - top + 1);
    assert!(ink * 20 > area, "{ink} ink pixels in a {area}-pixel box");
}

#[test]
fn captions_take_a_style_preset_prop_or_the_provider_style() {
    let styled = pixels("captions-style", 15);
    assert!(styled == pixels("captions-themed", 15), "stylePreset paints what the provider paints");
    assert!(styled != pixels("captions-plain", 15), "the style changes the captions");
    assert!(
        pixels("captions-preset-wins", 15) == pixels("captions-plain", 15),
        "an explicit preset wins over the provider"
    );
}
