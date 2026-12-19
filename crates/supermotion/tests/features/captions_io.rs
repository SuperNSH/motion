use std::path::{Path, PathBuf};

use nsh_core::{ApproxTextEngine, MountBatch, MountItem, Points, Size};
use supermotion::{Driver, DriverOptions, StillJob, compile, render_still};

const BACKGROUND: [u8; 4] = [0x1e, 0x29, 0x3b, 255];
const WORD_GAP_COLUMNS: usize = 6;
const SIDE_MARGIN: usize = 20;
const EDGE_COLUMNS: usize = 1;
const LINE_GAP_ROWS: usize = 4;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn start(name: &str) -> Driver<ApproxTextEngine> {
    let bundle = compile(&fixture(name)).expect("compiles");
    Driver::start_with(
        &bundle,
        Size::new(Points(640.0), Points(360.0)),
        1.0,
        ApproxTextEngine,
        DriverOptions::default(),
    )
    .expect("starts")
}

fn texts(batches: &[MountBatch]) -> Vec<String> {
    batches
        .iter()
        .flat_map(|batch| batch.items.iter())
        .filter_map(|item| match item {
            MountItem::Text { text, .. } => Some(text.text.clone()),
            _ => None,
        })
        .collect()
}

struct Picture {
    width: usize,
    pixels: Vec<u8>,
}

impl Picture {
    fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        let offset = (y * self.width + x) * 4;
        self.pixels[offset..offset + 4].try_into().expect("four bytes")
    }

    fn height(&self) -> usize {
        self.pixels.len() / (self.width * 4)
    }

    fn painted(&self) -> Vec<bool> {
        (0..self.pixels.len() / 4)
            .map(|index| {
                let pixel = self.pixel(index % self.width, index / self.width);
                pixel != BACKGROUND
            })
            .collect()
    }

    fn columns(&self, matches: impl Fn([u8; 4]) -> bool) -> Vec<bool> {
        (0..self.width).map(|x| (0..self.height()).any(|y| matches(self.pixel(x, y)))).collect()
    }

    fn rows(&self, matches: impl Fn([u8; 4]) -> bool) -> Vec<usize> {
        (0..self.height()).filter(|&y| (0..self.width).any(|x| matches(self.pixel(x, y)))).collect()
    }
}

fn still(entry: &str, id: &str, frame: u32) -> Picture {
    let dir = tempfile::tempdir().expect("a temp dir");
    let output = dir.path().join("frame.png");
    let mut job = StillJob::new(fixture(entry), &output);
    job.composition = Some(id.to_owned());
    job.frame = frame;
    render_still(&job).expect("renders");
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&output).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let width = reader.info().width as usize;
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    reader.next_frame(&mut pixels).expect("pixels");
    Picture { width, pixels }
}

fn runs(columns: &[bool]) -> Vec<(usize, usize)> {
    let mut found: Vec<(usize, usize)> = Vec::new();
    for (x, _) in columns.iter().enumerate().filter(|(_, painted)| **painted) {
        match found.last_mut() {
            Some((_, last)) if x - *last <= WORD_GAP_COLUMNS + 1 => *last = x,
            _ => found.push((x, x)),
        }
    }
    found
}

fn bright(pixel: [u8; 4]) -> bool {
    u32::from(pixel[0]) + u32::from(pixel[1]) + u32::from(pixel[2]) > 200
}

fn yellow(pixel: [u8; 4]) -> bool {
    pixel[0] > 200 && pixel[1] > 170 && pixel[2] < 90
}

fn red(pixel: [u8; 4]) -> bool {
    pixel[0] > 200 && pixel[1] < 60 && pixel[2] < 60
}

#[test]
fn caption_io_helpers_pass_their_own_checks() {
    let mut driver = start("captions_io/io-check.tsx");
    driver.select(None).expect("selects");
    let batches = driver.step(0).expect("steps").batches;
    assert_eq!(texts(&batches), ["ok"], "the io checks report what failed");
}

#[test]
fn a_render_word_replaces_the_text_of_each_word() {
    let mut driver = start("captions_io/modes.tsx");
    driver.select(Some("custom")).expect("selects");
    let batches = driver.step(0).expect("steps").batches;
    assert_eq!(texts(&batches), ["<ONE>", "<TWO>"], "renderWord returns each word's element");
}

#[test]
fn render_word_reads_the_speaker_metadata_and_elapsed_time_of_each_word() {
    let mut driver = start("captions_io/modes.tsx");
    driver.select(Some("metadata")).expect("selects");
    let batches = driver.step(0).expect("steps").batches;
    assert_eq!(texts(&batches), ["ONE:A:x:0", "TWO:-:-:-1000"], "each word's state at 0 ms");
}

#[test]
fn karaoke_fills_the_active_word_in_proportion_to_its_time() {
    let before = still("captions_io/modes.tsx", "karaoke", 0);
    let one = runs(&before.columns(bright))[0];
    let middle = still("captions_io/modes.tsx", "karaoke", 15);
    let lit = middle.columns(yellow);
    let inside: Vec<usize> = (one.0..=one.1).filter(|&x| lit[x]).collect();
    let (first, last) = (*inside.first().expect("ONE is partly filled"), *inside.last().expect("ONE is partly filled"));
    let fraction = (last - one.0) as f32 / (one.1 - one.0) as f32;
    assert!(first <= one.0 + 2, "the fill starts at the word's left edge: {first} in {one:?}");
    assert!((0.3..=0.7).contains(&fraction), "ONE is half filled at its half time: {fraction:.2}");
    let later = still("captions_io/modes.tsx", "karaoke", 45);
    let done = later.columns(yellow);
    let filled = (one.0..=one.1).rev().find(|&x| done[x]).expect("ONE is filled");
    assert!(filled as f32 >= one.1 as f32 - 2.0, "ONE is filled once it has ended: {filled} in {one:?}");
}

#[test]
fn karaoke_and_pill_keep_every_word_where_the_active_word_moves() {
    for id in ["karaoke", "pill"] {
        let first = still("captions_io/modes.tsx", id, 15).painted();
        let second = still("captions_io/modes.tsx", id, 45).painted();
        assert!(first == second, "{id}: the paint of the words is the same while the active word moves");
    }
}

#[test]
fn word_mode_shows_one_word_at_a_time() {
    let first = still("captions_io/modes.tsx", "word", 15);
    let second = still("captions_io/modes.tsx", "word", 45);
    assert_eq!(runs(&first.columns(|pixel| pixel != BACKGROUND)).len(), 1, "one word at frame 15");
    assert_eq!(runs(&second.columns(|pixel| pixel != BACKGROUND)).len(), 1, "one word at frame 45");
}

#[test]
fn reveal_shows_each_word_once_it_starts() {
    let none = still("captions_io/modes.tsx", "reveal", 0);
    assert!(!none.columns(|pixel| pixel != BACKGROUND).iter().any(|v| *v), "nothing shows before the first word");
    let one = still("captions_io/modes.tsx", "reveal", 15);
    assert_eq!(runs(&one.columns(bright)).len(), 1, "ONE shows, TWO has not started");
    let two = still("captions_io/modes.tsx", "reveal", 45);
    assert_eq!(runs(&two.columns(bright)).len(), 2, "both words show");
}

#[test]
fn placement_top_keeps_the_line_in_the_upper_half() {
    let top = still("captions_io/modes.tsx", "top", 15);
    let rows = top.rows(|pixel| pixel != BACKGROUND);
    assert!(rows.iter().all(|y| *y < top.height() / 2), "every painted row is above the middle: {rows:?}");
    let bottom = still("captions_io/modes.tsx", "page-default", 15);
    let rows = bottom.rows(|pixel| pixel != BACKGROUND);
    assert!(rows.iter().all(|y| *y >= bottom.height() / 2), "the default line sits in the lower half: {rows:?}");
}

#[test]
fn the_default_is_the_bold_page_mode() {
    let default = still("captions_io/modes.tsx", "page-default", 15);
    let explicit = still("captions_io/modes.tsx", "page-explicit", 15);
    assert!(default.pixels == explicit.pixels, "mode=\"page\" preset=\"bold\" paints what the default paints");
}

#[test]
fn upcoming_style_colours_the_words_not_yet_spoken() {
    let first = still("captions_io/modes.tsx", "upcoming", 15);
    assert!(first.columns(red).iter().any(|v| *v), "TWO is red before it is spoken");
    let second = still("captions_io/modes.tsx", "upcoming", 45);
    assert!(!second.columns(red).iter().any(|v| *v), "no word is red once TWO is spoken");
}

fn assert_inside_side_margins(picture: &Picture, matches: impl Fn([u8; 4]) -> bool) {
    let columns = picture.columns(matches);
    let first = columns.iter().position(|painted| *painted).expect("the text paints");
    let last = columns.iter().rposition(|painted| *painted).expect("the text paints");
    assert!(
        first + EDGE_COLUMNS >= SIDE_MARGIN && last < picture.width - SIDE_MARGIN + EDGE_COLUMNS,
        "the words stay inside the side margins: {first}..={last}"
    );
}

#[test]
fn a_cjk_cue_wider_than_a_line_wraps_inside_the_side_margins() {
    let page = still("captions_io/modes.tsx", "cjk-page", 15);
    assert_inside_side_margins(&page, bright);
    let rows = page.rows(bright);
    let bands = rows.windows(2).filter(|pair| pair[1] - pair[0] > LINE_GAP_ROWS).count() + 1;
    assert!(bands >= 2, "the cue wraps onto a second line: {rows:?}");
    let pill = still("captions_io/modes.tsx", "cjk-pill", 15);
    assert_inside_side_margins(&pill, |pixel| pixel != BACKGROUND);
}

#[test]
fn every_export_of_the_caption_modules_is_in_the_reference_page() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let page = std::fs::read_to_string(root.join("skills/supermotion/reference/audio-captions.md")).expect("the page");
    for module in ["tsx/caption-io.ts", "tsx/captions.tsx"] {
        let source = std::fs::read_to_string(root.join(module)).expect("the module");
        for line in source.lines() {
            let Some(rest) = line.strip_prefix("export ") else { continue };
            let Some(rest) = rest.strip_prefix("function ").or_else(|| rest.strip_prefix("const ")) else { continue };
            let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            assert!(
                page.contains(&format!("`{name}`")),
                "{module} exports `{name}`, which the reference page does not name"
            );
        }
    }
}

#[test]
fn glass_preset_renders_dark_scrim_with_readable_active_word() {
    let frame = still("captions_io/modes.tsx", "glass", 15);
    let mut dark_scrim = 0usize;
    let mut bright_ink = 0usize;
    let mut neon_yellow = 0usize;
    for y in frame.height() / 2..frame.height() {
        for x in 0..frame.width {
            let p = frame.pixel(x, y);
            if p[0] < 75 && p[1] < 85 && p[2] < 105 {
                dark_scrim += 1;
            }
            if p[0] > 220 && p[1] > 225 && p[2] > 235 {
                bright_ink += 1;
            }
            if yellow(p) {
                neon_yellow += 1;
            }
        }
    }
    assert!(dark_scrim > 2000, "glass preset paints a dark translucent scrim bar: {dark_scrim}");
    assert!(bright_ink > 80, "glass preset paints crisp readable ink on the scrim: {bright_ink}");
    assert_eq!(neon_yellow, 0, "glass preset never paints screeching neon yellow: {neon_yellow}");
}
