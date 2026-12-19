use std::path::PathBuf;

use serde_json::{Value, json};
use supermotion::{FrameRange, FramesJob, StillJob, render_frames, render_still};

struct Image {
    width: usize,
    pixels: Vec<u8>,
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/charts").join(name)
}

fn still(name: &str, props: Option<Value>, frame: u32) -> Result<Image, supermotion::Error> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("chart.png");
    let mut job = StillJob::new(fixture(name), &out);
    job.props = props;
    job.frame = frame;
    render_still(&job)?;
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&out).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut pixels).expect("pixels");
    pixels.truncate(info.buffer_size());
    Ok(Image { width: info.width as usize, pixels })
}

#[test]
fn a_plotted_function_that_reads_the_frame_is_sampled_again_each_frame() {
    let first = still("live-fn.tsx", None, 0).expect("renders");
    let later = still("live-fn.tsx", None, 30).expect("renders");
    assert!(first.pixels != later.pixels, "the cached layout follows the frame the function reads");
    let again = still("live-fn.tsx", None, 30).expect("renders");
    assert!(later.pixels == again.pixels, "the same frame paints the same pixels");
}

fn ink_pixels(image: &Image) -> usize {
    let background = &image.pixels[..4];
    image.pixels.chunks(4).filter(|pixel| *pixel != background).count()
}

fn red(pixel: &[u8]) -> bool {
    pixel[3] > 200 && pixel[0] > 200 && pixel[1] < 60 && pixel[2] < 60
}

fn red_count(image: &Image) -> usize {
    image.pixels.chunks(4).filter(|pixel| red(pixel)).count()
}

fn red_mean_y(image: &Image, left: bool) -> f64 {
    let mut total = 0.0;
    let mut count = 0.0;
    for (index, pixel) in image.pixels.chunks(4).enumerate() {
        let x = index % image.width;
        let y = index / image.width;
        if red(pixel) && (x < image.width / 2) == left {
            total += y as f64;
            count += 1.0;
        }
    }
    assert!(count > 0.0, "red pixels on the {} half", if left { "left" } else { "right" });
    total / count
}

fn surface_inside_red(image: &Image) -> usize {
    let places: Vec<(usize, usize)> = image
        .pixels
        .chunks(4)
        .enumerate()
        .filter(|(_, pixel)| red(pixel))
        .map(|(index, _)| (index % image.width, index / image.width))
        .collect();
    let left = places.iter().map(|place| place.0).min().expect("red pixels");
    let right = places.iter().map(|place| place.0).max().expect("red pixels");
    let top = places.iter().map(|place| place.1).min().expect("red pixels");
    let bottom = places.iter().map(|place| place.1).max().expect("red pixels");
    let mut count = 0;
    for y in top..=bottom {
        for x in left..=right {
            let at = (y * image.width + x) * 4;
            if image.pixels[at..at + 3] == [25, 25, 25] {
                count += 1;
            }
        }
    }
    count
}

fn error_of(result: Result<Image, supermotion::Error>) -> String {
    match result {
        Ok(_) => panic!("the chart should have been refused"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn default_progress_starts_empty_and_settles_in_45_frames() {
    let props = Some(json!({ "values": [10], "progress": null }));
    let start = still("bars.tsx", props.clone(), 0).expect("renders");
    assert_eq!(red_count(&start), 0, "nothing is drawn at frame 0");
    let middle = still("bars.tsx", props.clone(), 20).expect("renders");
    let settled = still("bars.tsx", props.clone(), 45).expect("renders");
    let full = still("bars.tsx", Some(json!({ "values": [10], "progress": 1 })), 0).expect("renders");
    assert!(
        red_count(&middle) > 0 && red_count(&middle) < red_count(&settled),
        "the bar grows between frames 0 and 45"
    );
    assert!(settled.pixels == full.pixels, "frame 45 is the finished chart");
}

#[test]
fn progress_scales_the_bar_height() {
    let full = still("bars.tsx", Some(json!({ "values": [10], "progress": 1 })), 0).expect("renders");
    let half = still("bars.tsx", Some(json!({ "values": [10], "progress": 0.5 })), 0).expect("renders");
    let ratio = red_count(&half) as f64 / red_count(&full) as f64;
    assert!(red_count(&full) > 500, "a finished bar has pixels");
    assert!((0.4..0.6).contains(&ratio), "half progress is about half the bar, got {ratio}");
}

#[test]
fn progress_one_is_the_static_chart_for_every_kind() {
    let finished = still("every.tsx", Some(json!({ "progress": 1, "accessor": false })), 120).expect("renders");
    let by_default = still("every.tsx", Some(json!({ "progress": null, "accessor": false })), 120).expect("renders");
    let by_accessor = still("every.tsx", Some(json!({ "progress": 1, "accessor": true })), 120).expect("renders");
    assert!(finished.pixels == by_default.pixels, "the default entrance has finished by frame 120");
    assert!(finished.pixels == by_accessor.pixels, "an accessor returning 1 draws the finished chart");
}

#[test]
fn nan_gap_breaks_the_line() {
    let with_gap = still("lines.tsx", Some(json!({ "values": [1, null, 3] })), 0).expect("renders");
    let joined = still("lines.tsx", Some(json!({ "values": [1, 2, 3] })), 0).expect("renders");
    assert!(red_count(&with_gap) > 0, "the points are drawn");
    assert!(red_count(&with_gap) < red_count(&joined), "the segments across the gap are not drawn");
}

#[test]
fn negative_values_hang_below_the_baseline() {
    let image = still("bars.tsx", Some(json!({ "values": [10, -10], "progress": 1 })), 0).expect("renders");
    let up = red_mean_y(&image, true);
    let down = red_mean_y(&image, false);
    assert!(up < down - 40.0, "the positive bar sits above the negative one: means {up} and {down}");
}

#[test]
fn a_zero_value_draws_nothing_and_one_row_draws_its_bar() {
    let zero = still("bars.tsx", Some(json!({ "values": [0], "progress": 1 })), 0).expect("renders");
    assert_eq!(red_count(&zero), 0, "a zero bar has no height");
    let one = still("bars.tsx", Some(json!({ "values": [5], "progress": 1 })), 0).expect("renders");
    assert!(red_count(&one) > 500, "a single row still draws its bar");
}

#[test]
fn a_pie_with_one_slice_fills_the_circle() {
    let image = still("pie.tsx", Some(json!({ "values": [3, 0] })), 0).expect("renders");
    assert!(red_count(&image) > 100_000, "the one slice with a value is the whole circle, got {}", red_count(&image));
}

#[test]
fn a_single_slice_pie_has_no_seam() {
    let single = still("pie.tsx", Some(json!({ "values": [3, 0] })), 0).expect("renders");
    assert_eq!(surface_inside_red(&single), 0, "a full circle has no seam line in the surface color");
    let split = still("pie.tsx", Some(json!({ "values": [3, 2] })), 0).expect("renders");
    assert!(surface_inside_red(&split) > 0, "two slices are divided by the seam in the surface color");
}

#[test]
fn a_function_plot_is_split_at_its_pole() {
    let image = still("reciprocal.tsx", None, 0).expect("renders");
    assert!(red_count(&image) > 0, "the curve is drawn");
    let mut per_column = vec![0usize; image.width];
    for (index, pixel) in image.pixels.chunks(4).enumerate() {
        if red(pixel) {
            per_column[index % image.width] += 1;
        }
    }
    let tallest = per_column.iter().copied().max().unwrap_or(0);
    assert!(tallest < 100, "no line joins the two sides of the pole, the tallest column has {tallest} red pixels");
}

#[test]
fn the_same_chart_gives_the_same_pixels() {
    let props = Some(json!({ "values": [4, -2, 7], "progress": 0.7 }));
    let first = still("bars.tsx", props.clone(), 0).expect("renders");
    let second = still("bars.tsx", props, 0).expect("renders");
    assert!(first.pixels == second.pixels, "two renders of one input differ");
}

#[test]
fn a_negative_pie_slice_is_refused_with_its_value() {
    let message = error_of(still("pie.tsx", Some(json!({ "values": [-1, 2] })), 0));
    assert!(message.contains("PieChart") && message.contains("-1"), "{message}");
}

#[test]
fn a_series_with_the_wrong_count_is_refused() {
    let message = error_of(still("bars.tsx", Some(json!({ "values": [1, 2, 3], "categories": ["a", "b"] })), 0));
    assert!(message.contains("BarChart") && message.contains("3 values for 2 categories"), "{message}");
}

#[test]
fn a_ninth_series_needs_its_own_color() {
    let message = error_of(still("nine.tsx", None, 0));
    assert!(message.contains("BarChart") && message.contains("series 9 has no color"), "{message}");
}

#[test]
fn a_ninth_pie_slice_and_treemap_item_need_their_own_color() {
    let pie = error_of(still("variants.tsx", Some(json!({ "kind": "pie-nine" })), 0));
    assert!(pie.contains("PieChart: slice 9 has no color"), "{pie}");
    let treemap = error_of(still("variants.tsx", Some(json!({ "kind": "treemap-nine" })), 0));
    assert!(treemap.contains("Treemap: item 9 has no color"), "{treemap}");
}

#[test]
fn a_flow_too_narrow_for_its_layers_names_the_width_it_needs() {
    let message = error_of(still("variants.tsx", Some(json!({ "kind": "flow-wide" })), 0));
    assert!(message.contains("FlowDiagram: 5 layers need a width of 1176 points"), "{message}");
}

#[test]
fn a_non_array_category_list_is_refused_by_name() {
    let message = error_of(still("variants.tsx", Some(json!({ "kind": "categories-text" })), 0));
    assert!(message.contains("BarChart: needs at least one category"), "{message}");
}

#[test]
fn a_small_pie_keeps_its_legend_beside_it() {
    still("variants.tsx", Some(json!({ "kind": "pie-three" })), 0).expect("a 560x300 pie with three slices renders");
}

#[test]
fn a_race_of_forty_entities_renders_its_top_eight() {
    let image = still("variants.tsx", Some(json!({ "kind": "race-forty" })), 30).expect("renders");
    assert!(ink_pixels(&image) > 50_000, "the top rows are drawn, got {} ink pixels", ink_pixels(&image));
}

#[test]
fn a_flow_edge_to_an_unknown_node_is_refused() {
    let message = error_of(still("flow-unknown.tsx", None, 0));
    assert!(message.contains("FlowDiagram") && message.contains("unknown node zz"), "{message}");
}

#[test]
fn a_value_read_from_the_frame_redraws_each_frame() {
    let props = Some(json!({ "kind": "live-gauge" }));
    let early = still("variants.tsx", props.clone(), 0).expect("renders");
    let later = still("variants.tsx", props, 40).expect("renders");
    assert!(early.pixels != later.pixels, "a gauge reading the frame moves between frames 0 and 40");
}

#[test]
fn the_light_theme_changes_the_chart() {
    let dark = still("bars.tsx", Some(json!({ "values": [10], "progress": 1, "theme": "dark" })), 0).expect("renders");
    let light =
        still("bars.tsx", Some(json!({ "values": [10], "progress": 1, "theme": "light" })), 0).expect("renders");
    assert!(dark.pixels != light.pixels, "the light theme draws its own ink");
    assert!(red_count(&light) > 500, "the series keeps its own color in the light theme");
}

#[test]
fn every_chart_draws_its_cell() {
    let image = still("every.tsx", Some(json!({ "progress": 1, "accessor": false })), 120).expect("renders");
    assert!(ink_pixels(&image) > 200_000, "the cells hold their charts, got {} ink pixels", ink_pixels(&image));
}

#[test]
fn the_frames_are_the_same_at_any_painter_count() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut sequences = Vec::new();
    for painters in [1, 8] {
        let output = dir.path().join(format!("painters-{painters}"));
        let mut job = FramesJob::new(fixture("bars.tsx"), &output);
        job.props = Some(json!({ "values": [4, -2, 7], "progress": null }));
        job.frames = Some(FrameRange::new(0, 5).expect("a range").into());
        job.concurrency = Some(painters);
        render_frames(&job, |_| {}).expect("renders");
        let mut paths: Vec<PathBuf> =
            std::fs::read_dir(&output).expect("the frames").map(|entry| entry.expect("an entry").path()).collect();
        paths.sort();
        sequences.push(paths.iter().map(|path| std::fs::read(path).expect("a frame")).collect::<Vec<_>>());
    }
    assert_eq!(sequences[0].len(), 6, "frames 0 to 5 are written");
    assert!(sequences[0] == sequences[1], "one painter and eight painters write the same frames");
}

#[test]
fn a_pie_under_its_minimum_diameter_is_refused() {
    let message = error_of(still("variants.tsx", Some(json!({ "kind": "small-pie" })), 0));
    assert!(message.contains("PieChart") && message.contains("minimum is 120"), "{message}");
}

#[test]
fn a_color_that_is_not_hex_is_refused() {
    let message = error_of(still("variants.tsx", Some(json!({ "kind": "bad-color" })), 0));
    assert!(message.contains("BarChart") && message.contains("notacolor"), "{message}");
}

#[test]
fn a_value_outside_an_explicit_domain_is_refused() {
    let message = error_of(still("variants.tsx", Some(json!({ "kind": "domain" })), 0));
    assert!(message.contains("BarChart") && message.contains("value 5 is outside the domain 0..1"), "{message}");
}

#[test]
fn a_negative_radar_value_is_refused() {
    let message = error_of(still("variants.tsx", Some(json!({ "kind": "radar" })), 0));
    assert!(message.contains("RadarChart") && message.contains("not -2"), "{message}");
}

#[test]
fn compact_line_and_bar_charts_with_title_and_legend_fit_their_plot() {
    let line = still("compact.tsx", Some(json!({ "kind": "line" })), 0)
        .expect("418x272 LineChart with title and legend renders");
    assert!(ink_pixels(&line) > 500, "compact LineChart draws its plot");
    let bar = still("compact.tsx", Some(json!({ "kind": "bar" })), 0)
        .expect("418x272 BarChart with title and legend renders");
    assert!(ink_pixels(&bar) > 500, "compact BarChart draws its plot");
    let bg = &bar.pixels[..4];
    let height = bar.pixels.len() / 4 / bar.width;
    let bottom_row_ink = (0..bar.width)
        .filter(|&x| {
            let offset = ((height - 1) * bar.width + x) * 4;
            &bar.pixels[offset..offset + 4] != bg
        })
        .count();
    assert_eq!(bottom_row_ink, 0, "compact BarChart category labels must stay inside the bottom margin");
}
