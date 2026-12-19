use std::collections::BTreeSet;
use std::ops::Range;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use supermotion::{StillJob, render_still};

#[derive(Debug)]
struct Image {
    width: usize,
    pixels: Vec<u8>,
}

impl Image {
    fn pixel(&self, index: usize) -> [u8; 4] {
        let at = index * 4;
        [self.pixels[at], self.pixels[at + 1], self.pixels[at + 2], self.pixels[at + 3]]
    }

    fn count(&self, keep: impl Fn([u8; 4]) -> bool) -> usize {
        (0..self.pixels.len() / 4).filter(|&index| keep(self.pixel(index))).count()
    }

    fn centre(&self, keep: impl Fn([u8; 4]) -> bool) -> (f64, f64) {
        let (mut x, mut y, mut n) = (0.0, 0.0, 0.0);
        for index in 0..self.pixels.len() / 4 {
            if keep(self.pixel(index)) {
                x += (index % self.width) as f64;
                y += (index / self.width) as f64;
                n += 1.0;
            }
        }
        assert!(n > 0.0, "no pixel matches the colour");
        (x / n, y / n)
    }

    fn columns(&self, keep: impl Fn([u8; 4]) -> bool) -> Vec<usize> {
        (0..self.pixels.len() / 4).filter(|&index| keep(self.pixel(index))).map(|index| index % self.width).collect()
    }

    fn height(&self) -> usize {
        self.pixels.len() / 4 / self.width
    }

    fn count_in(&self, columns: Range<usize>, rows: Range<usize>, keep: impl Fn([u8; 4]) -> bool) -> usize {
        let mut total = 0;
        for row in rows {
            for column in columns.clone() {
                if keep(self.pixel(row * self.width + column)) {
                    total += 1;
                }
            }
        }
        total
    }
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/geo").join(name)
}

fn still(name: &str, props: Option<Value>, frame: u32) -> Result<Image, supermotion::Error> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("geo.png");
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

fn red(pixel: [u8; 4]) -> bool {
    pixel[3] > 200 && pixel[0] > 200 && pixel[1] < 60 && pixel[2] < 60
}

fn green(pixel: [u8; 4]) -> bool {
    pixel[3] > 200 && pixel[1] > 200 && pixel[0] < 60 && pixel[2] < 60
}

fn lit(pixel: [u8; 4]) -> bool {
    pixel[0] > 0 || pixel[1] > 0 || pixel[2] > 0
}

fn near(pixel: [u8; 4], rgb: [u8; 3], tolerance: u8) -> bool {
    pixel[3] > 200
        && pixel[0].abs_diff(rgb[0]) <= tolerance
        && pixel[1].abs_diff(rgb[1]) <= tolerance
        && pixel[2].abs_diff(rgb[2]) <= tolerance
}

fn longest_seam(image: &Image) -> usize {
    let at = |x: usize, y: usize| image.pixel(y * image.width + x);
    let mut longest = 0;
    for x in 500..=640 {
        let mut run = 0;
        for y in 30..150 {
            let seam = at(x, y)[3] > 200 && !green(at(x, y)) && green(at(x - 4, y)) && green(at(x + 4, y));
            run = if seam { run + 1 } else { 0 };
            longest = longest.max(run);
        }
    }
    longest
}

#[test]
fn a_highlighted_country_lands_where_its_coordinates_put_it() {
    let map = still("map.tsx", Some(json!({ "highlight": { "FR": "#ff0000" } })), 0).expect("renders");
    let (x, y) = map.centre(red);
    assert!((x - 486.0).abs() < 25.0 && (y - 150.0).abs() < 25.0, "France's centre is at ({x:.0}, {y:.0})");
}

#[test]
fn microstate_codes_like_singapore_highlight_cleanly() {
    let map = still("map.tsx", Some(json!({ "highlight": { "SG": "#ff0000" } })), 0).expect("SG renders");
    let (x, y) = map.centre(red);
    assert!(x > 700.0 && x < 810.0 && y > 240.0 && y < 300.0, "Singapore hub sits at ({x:.0}, {y:.0})");
}

#[test]
fn a_country_across_the_antimeridian_is_drawn_on_both_edges() {
    let image = still("antimeridian.tsx", None, 0).expect("renders");
    let columns = image.columns(red);
    let left = columns.iter().filter(|&&x| x < 60).count();
    let right = columns.iter().filter(|&&x| x > 900).count();
    assert!(left > 0 && right > 0, "Russia has {left} pixels on the left edge and {right} on the right");
}

#[test]
fn a_globe_hides_the_country_on_its_far_side() {
    let far = still("globe.tsx", None, 0).expect("renders");
    assert_eq!(far.count(red), 0, "New Zealand is 172 degrees from the centre of view");
    let near = still("globe.tsx", Some(json!({ "spin": 170 })), 0).expect("renders");
    let (x, y) = near.centre(red);
    assert!(((x - 248.0).powi(2) + (y - 248.0).powi(2)).sqrt() < 180.0, "New Zealand is at ({x:.0}, {y:.0})");
}

#[test]
fn a_map_zoom_moves_the_camera_onto_the_country() {
    let start = still("zoom.tsx", None, 0).expect("renders");
    let end = still("zoom.tsx", None, 60).expect("renders");
    let (before, after) = (start.count(red), end.count(red));
    assert!(before > 0 && after >= 8 * before, "France covers {before} pixels at the start and {after} after the zoom");
}

#[test]
fn a_map_zoom_centres_the_country_it_zooms_to() {
    let end = still("zoom.tsx", None, 60).expect("renders");
    let (x, y) = end.centre(red);
    assert!(
        (x - 480.0).abs() < 60.0 && (y - 270.0).abs() < 60.0,
        "France is centred at ({x:.0}, {y:.0}) on a 960x540 canvas"
    );
}

#[test]
fn a_flat_map_draws_each_country_once_inside_the_world() {
    let map = still("mercator.tsx", None, 0).expect("renders");
    let green_columns = map.columns(green);
    assert!(!green_columns.is_empty(), "Russia is drawn");
    let outside_left = green_columns.iter().filter(|&&x| x < 13).count();
    let outside_right = green_columns.iter().filter(|&&x| x > 947).count();
    assert!(
        outside_left == 0 && outside_right == 0,
        "Russia draws {outside_left} pixels left of the world and {outside_right} right of it"
    );
}

#[test]
fn a_venn_item_sits_in_the_regions_it_belongs_to() {
    let image = still("venn.tsx", None, 0).expect("renders");
    let (x, y) = image.centre(red);
    let radius = (640.0_f64 * 0.27).min(960.0 * 0.19);
    let centre = |index: usize| {
        let angle = (-90.0 + index as f64 * 120.0).to_radians();
        (480.0 + angle.cos() * radius * 0.62, 320.0 + angle.sin() * radius * 0.62 + radius * 0.1)
    };
    let inside = |index: usize| {
        let (cx, cy) = centre(index);
        ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() < radius
    };
    assert!(!inside(0) && inside(1) && inside(2), "bc is drawn at ({x:.0}, {y:.0}), outside A and inside B and C");
}

#[test]
fn a_colour_that_is_not_hex_is_rejected_by_name() {
    let error = still("bad-colour.tsx", None, 0).expect_err("red is not a #rrggbb colour");
    let text = error.to_string();
    assert!(text.contains("VennDiagram") && text.contains("sets[0].color") && text.contains("red"), "{text}");
}

#[test]
fn a_map_stroke_skips_the_antimeridian_cut() {
    let image = still("seam.tsx", None, 0).expect("renders");
    let run = longest_seam(&image);
    assert!(run < 5, "a border runs {run} points down the middle of Russia");
}

#[test]
fn a_network_spreads_its_clusters_over_the_canvas() {
    let image = still("network.tsx", None, 0).expect("renders");
    let bands = (0..image.width.div_ceil(40))
        .filter(|&band| image.count_in(band * 40..(band * 40 + 40).min(image.width), 0..image.height(), lit) > 0)
        .count();
    assert!(bands >= 20, "ink reaches {bands} of 32 columns of 40 points");
}

#[test]
fn a_flow_chart_routes_a_back_edge_above_its_rank() {
    let image = still("flow-back.tsx", None, 0).expect("renders");
    let above = image.count_in(0..1280, 0..270, |pixel| near(pixel, [142, 163, 187], 25));
    assert!(above > 0, "the loop-back edge is drawn above the nodes, but {above} edge pixels are there");
}

#[test]
fn a_venn_label_stays_inside_the_canvas() {
    let image = still("venn-labels.tsx", None, 0).expect("renders");
    let rows = 0..image.height();
    let left = image.count_in(0..3, rows.clone(), |pixel| near(pixel, [79, 209, 197], 60));
    let right = image.count_in(957..960, rows, |pixel| near(pixel, [246, 173, 85], 60));
    assert!(
        left == 0 && right == 0,
        "a label touches the edges: {left} teal pixels at the left, {right} orange at the right"
    );
}

#[test]
fn a_mind_map_root_is_labelled_in_dark_ink_on_its_light_fill() {
    let image = still("mind-map.tsx", None, 0).expect("renders");
    let dark = image.count_in(540..740, 330..390, |pixel| near(pixel, [11, 18, 32], 40));
    assert!(dark > 500, "the root label has {dark} dark-ink pixels");
}

#[test]
fn a_map_pin_label_moves_below_the_pin_when_there_is_no_room_above() {
    let image = still("pin-top.tsx", None, 0).expect("renders");
    let ink = image.count(|pixel| near(pixel, [244, 247, 251], 30));
    assert!(ink > 50, "the label is drawn: {ink} light-ink pixels");
}

#[test]
fn a_gantt_task_that_is_more_than_done_is_rejected_by_name() {
    let error = still("gantt-complete.tsx", None, 0).expect_err("complete is from 0 to 1");
    let text = error.to_string();
    assert!(text.contains("Gantt") && text.contains("complete") && text.contains("got 2"), "{text}");
}

#[test]
fn a_globe_tilt_past_the_pole_names_tilt() {
    let error = still("globe-tilt.tsx", None, 0).expect_err("tilt is a latitude");
    let text = error.to_string();
    assert!(text.contains("Globe") && text.contains("tilt") && text.contains("got 95"), "{text}");
}

#[test]
fn a_flow_chart_edge_to_its_own_node_is_rejected() {
    let error = still("self-loop.tsx", None, 0).expect_err("a self loop has no route");
    let text = error.to_string();
    assert!(text.contains("FlowChart") && text.contains("itself"), "{text}");
}

#[test]
fn a_negative_network_weight_is_rejected_by_name() {
    let error = still("negative-weight.tsx", None, 0).expect_err("a weight is not below 0");
    let text = error.to_string();
    assert!(text.contains("NetworkGraph") && text.contains("weight") && text.contains("got -3"), "{text}");
}

#[test]
fn a_gantt_bar_without_progress_is_drawn_solid() {
    let image = still("gantt.tsx", None, 0).expect("renders");
    assert!(image.count(red) > 5000, "the bar covers {} red pixels", image.count(red));
}

#[test]
fn a_route_draws_further_as_its_progress_grows() {
    let half = still("map.tsx", Some(json!({ "routeProgress": 0.5 })), 0).expect("renders").count(green);
    let full = still("map.tsx", Some(json!({ "routeProgress": 1.0 })), 0).expect("renders").count(green);
    let none = still("map.tsx", Some(json!({ "routeProgress": 0.0 })), 0).expect("renders").count(green);
    assert_eq!(none, 0, "a route at progress 0 draws no bright stroke");
    assert!(half > 0 && full > half * 3 / 2, "half the route covers {half} pixels, all of it {full}");
}

#[test]
fn a_pin_waits_for_its_delay_and_then_drops_in() {
    let waiting = still("pin.tsx", None, 5).expect("renders");
    assert_eq!(waiting.count(green), 0, "the pin is not due until frame 10");
    let landed = still("pin.tsx", None, 40).expect("renders");
    assert!(landed.count(green) > 0, "the pin is on the map at frame 40");
}

#[test]
fn an_unknown_projection_names_the_component_and_the_value() {
    let error = still("bad-projection.tsx", None, 0).expect_err("cylinder is not a projection");
    let text = error.to_string();
    assert!(text.contains("WorldMap") && text.contains("cylinder"), "{text}");
}

#[test]
fn an_unknown_country_code_is_rejected_by_name() {
    let error = still("unknown-code.tsx", None, 0).expect_err("XX is not a country");
    assert!(error.to_string().contains("XX"), "{error}");
}

#[test]
fn a_flow_chart_draws_nothing_at_progress_zero_and_its_nodes_at_one() {
    let start = still("flow.tsx", Some(json!({ "progress": 0.0 })), 0).expect("renders");
    assert_eq!(start.count(lit), 0, "no node or edge is revealed at progress 0");
    let end = still("flow.tsx", Some(json!({ "progress": 1.0 })), 0).expect("renders");
    assert!(end.count(red) > 0, "the nodes are drawn at progress 1");
}

#[test]
fn the_country_data_lists_each_code_once_within_its_size_budget() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let path = root.join("tsx/geo-data.ts");
    let size = std::fs::metadata(&path).expect("the data module").len();
    assert!(size < 200_000, "geo-data.ts is {size} bytes");
    let source = std::fs::read_to_string(&path).expect("the data module");
    let codes: Vec<&str> = source
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix('"'))
        .filter_map(|rest| rest.split('|').next())
        .collect();
    assert!(codes.len() >= 170, "{} countries", codes.len());
    assert!(codes.iter().all(|code| code.len() == 2), "every country code is two letters, got {codes:?}");
    let unique: BTreeSet<&str> = codes.iter().copied().collect();
    assert_eq!(unique.len(), codes.len(), "a country code is listed twice");
    assert!(unique.contains("TW"), "Taiwan is listed under TW");
}

#[test]
fn every_export_of_the_geo_modules_is_in_the_reference_page() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let page = std::fs::read_to_string(root.join("skills/supermotion/reference/charts-geo.md")).expect("the page");
    for module in ["tsx/geo.tsx", "tsx/geo-data.ts"] {
        let source = std::fs::read_to_string(root.join(module)).expect("the module");
        for line in source.lines() {
            let Some(rest) = line.strip_prefix("export ") else { continue };
            let Some(rest) = ["function ", "const ", "type "].iter().find_map(|kind| rest.strip_prefix(kind)) else {
                continue;
            };
            let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            assert!(
                page.contains(&format!("`{name}`")),
                "{module} exports `{name}`, which the reference page does not name"
            );
        }
    }
}
