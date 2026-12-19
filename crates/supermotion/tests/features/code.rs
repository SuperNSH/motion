use std::path::PathBuf;

use serde_json::{Value, json};
use supermotion::{FrameRange, FramesJob, StillJob, render_frames, render_still};

const DARK_BACKGROUND: [u8; 3] = [17, 24, 39];
const DARK_ACTIVE: [u8; 3] = [30, 41, 59];
const DARK_KEYWORD: [u8; 3] = [192, 132, 252];
const DARK_FUNCTION: [u8; 3] = [147, 197, 253];
const DARK_ADDED: [u8; 3] = [20, 55, 42];
const DARK_REMOVED: [u8; 3] = [59, 22, 32];

const PAD: usize = 26;
const LINE_HEIGHT: usize = 39;

#[derive(Debug)]
struct Still {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Still {
    fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let index = (y * self.width + x) * 4;
        [self.pixels[index], self.pixels[index + 1], self.pixels[index + 2]]
    }

    fn count_near(&self, area: (usize, usize, usize, usize), color: [u8; 3]) -> usize {
        let (x0, y0, x1, y1) = area;
        (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|&(x, y)| near(self.at(x, y), color, 24)).count()
    }

    fn ink(&self, area: (usize, usize, usize, usize), background: [u8; 3]) -> usize {
        let (x0, y0, x1, y1) = area;
        (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .filter(|&(x, y)| !near(self.at(x, y), background, 16))
            .count()
    }

    fn brightest(&self, area: (usize, usize, usize, usize)) -> u32 {
        let (x0, y0, x1, y1) = area;
        (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .map(|(x, y)| self.at(x, y).iter().map(|&channel| u32::from(channel)).sum::<u32>())
            .max()
            .unwrap_or(0)
    }
}

fn near(pixel: [u8; 3], color: [u8; 3], tolerance: i32) -> bool {
    pixel.iter().zip(color).all(|(&a, b)| (i32::from(a) - i32::from(b)).abs() <= tolerance)
}

fn same_pixels(left: &Still, right: &Still, area: (usize, usize, usize, usize)) -> bool {
    let (x0, y0, x1, y1) = area;
    (y0..y1).all(|y| (x0..x1).all(|x| left.at(x, y) == right.at(x, y)))
}

fn still(fixture: &str, props: Value, frame: u32) -> Result<Still, supermotion::Error> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("code.png");
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/code").join(fixture);
    let mut job = StillJob::new(entry, &out);
    job.props = Some(props);
    job.frame = frame;
    render_still(&job)?;
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&out).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let (width, height) = (reader.info().width as usize, reader.info().height as usize);
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    reader.next_frame(&mut pixels).expect("pixels");
    Ok(Still { width, height, pixels })
}

fn listing(props: Value) -> Still {
    still("listing.tsx", props, 0).expect("the listing renders")
}

#[test]
fn a_listing_paints_its_background_and_keyword_colours() {
    let shot = listing(json!({}));
    assert!(near(shot.at(200, 3), DARK_BACKGROUND, 2), "background {:?}", shot.at(200, 3));
    assert!(shot.count_near((0, 0, shot.width, shot.height), DARK_KEYWORD) > 15, "keywords are coloured");
    assert!(shot.count_near((0, 0, shot.width, shot.height), DARK_FUNCTION) > 0, "function names are coloured");
}

#[test]
fn highlight_changes_only_the_highlighted_line() {
    let plain = listing(json!({}));
    let marked = listing(json!({ "highlight": "3" }));
    assert!(near(marked.at(390, 110), DARK_ACTIVE, 2), "line 3 takes the active colour: {:?}", marked.at(390, 110));
    assert!(near(plain.at(390, 110), DARK_BACKGROUND, 2));
    let changed: Vec<usize> =
        (0..plain.height).filter(|&y| (0..plain.width).any(|x| plain.at(x, y) != marked.at(x, y))).collect();
    assert!(!changed.is_empty());
    assert!(changed.iter().all(|y| (PAD + 2 * LINE_HEIGHT..PAD + 3 * LINE_HEIGHT).contains(y)), "rows {changed:?}");
}

#[test]
fn focus_dims_the_lines_outside_the_highlight() {
    let area = (PAD, PAD, 300, PAD + LINE_HEIGHT);
    let lit = listing(json!({ "highlight": "3" })).brightest(area);
    let dimmed = listing(json!({ "highlight": "3", "focus": true })).brightest(area);
    assert!(lit > 0 && dimmed * 10 < lit * 6, "focus must dim line 1: {dimmed} against {lit}");
}

#[test]
fn a_diff_tints_added_and_removed_lines() {
    let source = "+const a = 1;\n-const b = 2;\n // the widest line keeps the panel wide enough to sample";
    let shot = listing(json!({ "source": source, "lang": "diff", "diff": true }));
    assert!(near(shot.at(300, PAD + LINE_HEIGHT / 2), DARK_ADDED, 2), "{:?}", shot.at(300, 45));
    assert!(near(shot.at(300, PAD + LINE_HEIGHT + LINE_HEIGHT / 2), DARK_REMOVED, 2), "{:?}", shot.at(300, 84));
}

fn left_ink(shot: &Still, top: usize) -> Option<usize> {
    (0..shot.width).find(|&x| (top..top + LINE_HEIGHT).any(|y| !near(shot.at(x, y), DARK_BACKGROUND, 16)))
}

#[test]
fn indent_is_the_same_whether_a_line_starts_with_a_plain_or_a_keyword_token() {
    let source = "def f():\n    x = 1\n    return 1\n";
    let shot = still("listing.tsx", json!({ "source": source, "lang": "python" }), 0).expect("the listing renders");
    let plain = left_ink(&shot, PAD + LINE_HEIGHT).expect("line 2 has ink");
    let keyword = left_ink(&shot, PAD + 2 * LINE_HEIGHT).expect("line 3 has ink");
    assert!(plain.abs_diff(keyword) <= 6, "plain {plain} and keyword {keyword} indents differ");
    let four_columns = PAD + 62;
    assert!(plain >= four_columns && plain <= four_columns + 6, "four columns at {four_columns}, ink at {plain}");
}

#[test]
fn tabs_and_crlf_draw_like_spaces_and_lf() {
    let tabs = listing(json!({ "source": "\tconst a = 1;\r\n", "lang": "ts" }));
    let spaces = listing(json!({ "source": "    const a = 1;\n", "lang": "ts" }));
    assert_eq!(tabs.pixels, spaces.pixels);
}

#[test]
fn an_unknown_language_is_plain_text() {
    let shot = listing(json!({ "lang": "cobol" }));
    let area = (0, 0, shot.width, shot.height);
    assert_eq!(shot.count_near(area, DARK_KEYWORD), 0, "no keyword colour in plain text");
    assert!(shot.ink(area, DARK_BACKGROUND) > 100, "the text is drawn");
}

#[test]
fn a_source_that_is_not_text_fails_naming_the_prop() {
    let error = still("listing.tsx", json!({ "source": 5 }), 0).expect_err("a number is not a source");
    assert!(error.to_string().contains("Code: source must be a string, not 5"), "{error}");
}

#[test]
fn a_listing_over_500_lines_fails_the_render() {
    let error = still("long.tsx", json!({}), 0).expect_err("501 lines is over the cap");
    assert!(error.to_string().contains("500-line limit"), "{error}");
}

#[test]
fn a_bad_highlight_fails_naming_the_value() {
    let error = still("listing.tsx", json!({ "highlight": "9-3" }), 0).expect_err("a backwards range");
    assert!(error.to_string().contains("9-3"), "{error}");
}

#[test]
fn morph_at_zero_draws_like_code() {
    let morph = still("morph.tsx", json!({ "mode": "morph", "at": 0 }), 0).expect("morph renders");
    let code = still("morph.tsx", json!({ "mode": "code" }), 0).expect("code renders");
    assert_eq!(morph.pixels, code.pixels);
}

#[test]
fn morph_at_the_last_step_draws_like_code_of_that_step() {
    let morph = still("morph.tsx", json!({ "mode": "morph", "at": 1 }), 0).expect("morph renders");
    let code =
        still("morph.tsx", json!({ "mode": "code", "source": "let sum = 0;\nlet ok = 1;" }), 0).expect("code renders");
    assert!(
        same_pixels(&morph, &code, (0, 0, 200, PAD + 2 * LINE_HEIGHT)),
        "the last step's tokens sit where Code draws them"
    );
}

#[test]
fn morph_midway_differs_from_both_ends() {
    let start = still("morph.tsx", json!({ "mode": "morph", "at": 0 }), 0).expect("morph renders");
    let middle = still("morph.tsx", json!({ "mode": "morph", "at": 0.5 }), 0).expect("morph renders");
    let end = still("morph.tsx", json!({ "mode": "morph", "at": 1 }), 0).expect("morph renders");
    assert_ne!(start.pixels, middle.pixels);
    assert_ne!(middle.pixels, end.pixels);
}

#[test]
fn typing_reveals_characters_over_time() {
    let area = (0, 0, 640, 300);
    let early = still("typing.tsx", json!({}), 0).expect("typing renders");
    let later = still("typing.tsx", json!({}), 60).expect("typing renders");
    let before = early.ink(area, DARK_BACKGROUND);
    let after = later.ink(area, DARK_BACKGROUND);
    assert!(after > before + 1000, "ink {before} at frame 0 and {after} at frame 60");
}

#[test]
fn a_terminal_prints_its_output_after_the_command() {
    let area = (0, 0, 640, 300);
    let early = still("terminal.tsx", json!({}), 0).expect("terminal renders");
    let later = still("terminal.tsx", json!({}), 90).expect("terminal renders");
    let before = early.ink(area, DARK_BACKGROUND);
    let after = later.ink(area, DARK_BACKGROUND);
    assert!(after > before + 1000, "ink {before} at frame 0 and {after} at frame 90");
    assert!(later.count_near(area, DARK_FUNCTION) > 0, "the prompt is coloured");
}

fn decode(path: &std::path::Path) -> Still {
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).expect("the frame")));
    let mut reader = decoder.read_info().expect("a PNG");
    let (width, height) = (reader.info().width as usize, reader.info().height as usize);
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    reader.next_frame(&mut pixels).expect("pixels");
    Still { width, height, pixels }
}

fn second_frame(kind: &str) -> Still {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("frames");
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/code/reactive.tsx");
    let mut job = FramesJob::new(entry, &out);
    job.props = Some(json!({ "kind": kind }));
    job.frames = Some(FrameRange::new(0, 1).expect("a range").into());
    render_frames(&job, |_| {}).expect("renders");
    decode(&out.join("frame-00001.png"))
}

#[test]
fn every_code_component_follows_props_that_change_between_frames() {
    for kind in ["code", "activeLine", "window", "morph", "typing", "terminal"] {
        let animated = second_frame(kind);
        let settled = still("reactive.tsx", json!({ "kind": kind, "late": true }), 1).expect("renders");
        let early = still("reactive.tsx", json!({ "kind": kind, "late": false }), 1).expect("renders");
        assert_ne!(settled.pixels, early.pixels, "{kind}: the props change the picture");
        assert!(animated.pixels == settled.pixels, "{kind}: frame 1 draws the props it has at frame 1");
    }
}

#[test]
fn dimmed_tokens_take_short_and_translucent_hex_colours() {
    let short = still("palette.tsx", json!({ "keyword": "#c0f" }), 0).expect("#rgb renders");
    let long = still("palette.tsx", json!({ "keyword": "#cc00ff" }), 0).expect("#rrggbb renders");
    let opaque = still("palette.tsx", json!({ "keyword": "#cc00ffff" }), 0).expect("#rrggbbaa renders");
    let half = still("palette.tsx", json!({ "keyword": "#cc00ff80" }), 0).expect("#rrggbbaa renders");
    assert!(short.pixels == long.pixels, "#c0f is #cc00ff");
    assert!(opaque.pixels == long.pixels, "an opaque alpha byte changes nothing");
    assert!(half.pixels != long.pixels, "a translucent keyword is dimmed further");
}

#[test]
fn a_code_window_clips_its_body_and_centres_its_title_in_the_bar() {
    let shot = still("window.tsx", json!({}), 0).expect("the window renders");
    let black = [0, 0, 0];
    assert_eq!(shot.ink((345, 0, 640, 360), black), 0, "nothing draws right of the window");
    assert_eq!(shot.ink((0, 225, 640, 360), black), 0, "nothing draws below the window");
    let chrome = shot.at(150, 22);
    let rows: Vec<usize> = (20..76).filter(|&y| (120..240).any(|x| !near(shot.at(x, y), chrome, 40))).collect();
    let (top, bottom) = (*rows.first().expect("title ink"), *rows.last().expect("title ink"));
    let centre = (top + bottom) / 2;
    assert!(centre.abs_diff(20 + 28) <= 2, "title ink rows {top}..{bottom} centre on the bar's middle");
    let columns: Vec<usize> = (40..340).filter(|&x| (top..=bottom).any(|y| !near(shot.at(x, y), chrome, 40))).collect();
    let middle = (columns.iter().copied().filter(|&x| x > 120).min().unwrap() + columns.last().unwrap()) / 2;
    assert!(middle.abs_diff(180) <= 2, "title ink centres on the window's middle, at {middle}");
}

#[test]
fn a_bundled_monospace_line_draws_like_one_text_run_with_its_ligatures() {
    let code = still("mono.tsx", json!({ "mode": "code" }), 0).expect("the listing renders");
    let text = still("mono.tsx", json!({ "mode": "text" }), 0).expect("the text renders");
    assert!(code.ink((0, 0, 640, 91), DARK_BACKGROUND) > 500, "the line is drawn");
    assert!(same_pixels(&code, &text, (20, 20, 88, 70)), "the listing's glyphs are one shaped run");
}

#[test]
fn active_line_glides_a_smooth_highlight_and_accent_bar() {
    let accent = [232, 62, 107];
    let shot = listing(json!({ "activeLine": 2.5, "activeLineSpan": 1.5, "accentColor": "#e83e6b" }));
    let start_y = PAD + (LINE_HEIGHT * 3) / 2;
    let mid_y = start_y + LINE_HEIGHT / 2;
    assert!(near(shot.at(2, mid_y), accent, 16), "accent bar at fractional line 2.5: {:?}", shot.at(2, mid_y));
    assert!(!near(shot.at(2, PAD + 4), accent, 16), "line 1 has no accent bar");
    assert!(!near(shot.at(390, mid_y), DARK_BACKGROUND, 4), "gliding highlight tints the row");
}

#[test]
fn code_window_auto_theme_follows_theme_provider_with_badge_and_status() {
    let shot = still("themed_window.tsx", json!({}), 0).expect("themed window renders");
    let cobalt = [27, 58, 158];
    let riso_pink = [232, 62, 107];
    assert!(near(shot.at(300, 48), cobalt, 20), "titlebar inherits risograph-cobalt ink: {:?}", shot.at(300, 48));
    assert!(shot.count_near((450, 24, 616, 84), riso_pink) > 100, "titlebar badge uses style accent");
    assert!(shot.ink((32, 290, 600, 330), [255, 255, 255]) > 40, "bottom status bar renders");
}

#[test]
fn code_auto_theme_gutter_meets_contrast_and_glides_active_line() {
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/code/auto_contrast.tsx");
    let mut source = supermotion::review::Source::new(entry);
    source.scale = 1.0;
    let report = supermotion::review::check(&source).expect("checks auto contrast");
    let low_contrast: Vec<_> = report.findings.iter().filter(|f| f.code == "MOTION_W006").collect();
    assert!(low_contrast.is_empty(), "auto-theme gutter must meet contrast: {low_contrast:?}");
    let frame0 = still("auto_contrast.tsx", json!({}), 0).expect("frame 0");
    let frame2 = still("auto_contrast.tsx", json!({}), 2).expect("frame 2");
    assert_ne!(frame0.pixels, frame2.pixels, "gliding activeLine updates between frames");
}
