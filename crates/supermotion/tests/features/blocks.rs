use std::collections::HashSet;
use std::path::{Path, PathBuf};

use supermotion::init::{Aspect, Template, scaffold, scaffold_with};
use supermotion::{Error, StillJob, render_still};

const TEMPLATES: [Template; 6] =
    [Template::Blank, Template::Captions, Template::Explainer, Template::Chart, Template::Social, Template::Product];

const ASPECTS: [(Aspect, u32, u32); 3] =
    [(Aspect::Landscape, 1920, 1080), (Aspect::Portrait, 1080, 1920), (Aspect::Square, 1080, 1080)];

#[derive(Debug)]
struct Image {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Image {
    fn at(&self, x: u32, y: u32) -> [u8; 3] {
        let index = ((y * self.width + x) * 4) as usize;
        [self.pixels[index], self.pixels[index + 1], self.pixels[index + 2]]
    }

    fn count(&self, matches: impl Fn([u8; 3]) -> bool) -> usize {
        (0..self.height)
            .flat_map(|y| (0..self.width).map(move |x| (x, y)))
            .filter(|&(x, y)| matches(self.at(x, y)))
            .count()
    }

    fn accent(&self) -> usize {
        self.count(is_accent)
    }

    fn rightmost(&self, matches: impl Fn([u8; 3]) -> bool) -> Option<u32> {
        (0..self.width).rev().find(|&x| (0..self.height).any(|y| matches(self.at(x, y))))
    }

    fn leftmost(&self, matches: impl Fn([u8; 3]) -> bool) -> Option<u32> {
        (0..self.width).find(|&x| (0..self.height).any(|y| matches(self.at(x, y))))
    }

    fn span_in(&self, rows: std::ops::Range<u32>, matches: impl Fn([u8; 3]) -> bool) -> Option<(u32, u32)> {
        let columns: Vec<u32> = (0..self.width).filter(|&x| rows.clone().any(|y| matches(self.at(x, y)))).collect();
        Some((*columns.first()?, *columns.last()?))
    }
}

fn is_accent(pixel: [u8; 3]) -> bool {
    pixel[1] > 200 && pixel[0] < 60 && pixel[2] < 60
}

fn is_white(pixel: [u8; 3]) -> bool {
    pixel.iter().all(|&channel| channel > 200)
}

fn is_dark(pixel: [u8; 3]) -> bool {
    pixel[0] < 128
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/blocks").join(name)
}

fn decode(path: &Path) -> Image {
    let file = std::io::BufReader::new(std::fs::File::open(path).expect("the still"));
    let mut reader = png::Decoder::new(file).read_info().expect("a PNG header");
    let mut pixels = vec![0; reader.output_buffer_size().expect("a buffer size")];
    let info = reader.next_frame(&mut pixels).expect("PNG pixels");
    assert_eq!(info.color_type, png::ColorType::Rgba);
    Image { width: info.width, height: info.height, pixels }
}

fn still(composition: &str, frame: u32) -> Result<Image, Error> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("still.png");
    let mut job = StillJob::new(fixture("blocks.tsx"), &out);
    job.composition = Some(composition.to_owned());
    job.frame = frame;
    render_still(&job)?;
    Ok(decode(&out))
}

#[test]
fn every_template_renders_in_every_aspect() {
    for template in TEMPLATES {
        for (aspect, width, height) in ASPECTS {
            let dir = tempfile::tempdir().expect("a temp dir");
            let project = dir.path().join("app");
            scaffold_with(&project, false, template, aspect).expect("scaffolds");
            let out = dir.path().join("frame.png");
            let mut job = StillJob::new(project.join("video.tsx"), &out);
            job.frame = 40;
            job.scale = 0.25;
            render_still(&job).unwrap_or_else(|error| panic!("{template:?} at {aspect:?}: {error}"));
            let image = decode(&out);
            assert_eq!((image.width, image.height), (width / 4, height / 4), "{template:?} at {aspect:?}");
            let colors: HashSet<[u8; 3]> = (0..image.height)
                .step_by(8)
                .flat_map(|y| (0..image.width).step_by(8).map(move |x| (x, y)))
                .map(|(x, y)| image.at(x, y))
                .collect();
            assert!(colors.len() > 4, "{template:?} at {aspect:?} paints {} colors", colors.len());
        }
    }
}

#[test]
fn the_default_scaffold_is_the_blank_template_in_16_9() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let default = scaffold(&dir.path().join("default"), false).expect("scaffolds");
    let explicit =
        scaffold_with(&dir.path().join("explicit"), false, Template::Blank, Aspect::Landscape).expect("scaffolds");
    let video = |files: &[PathBuf]| std::fs::read(&files[0]).expect("video.tsx");
    assert_eq!(video(&default.files), video(&explicit.files));
    let text = String::from_utf8(video(&default.files)).expect("UTF-8");
    assert!(text.contains("const WIDTH = 1920;\nconst HEIGHT = 1080;"), "{text}");
}

#[test]
fn a_badge_shows_its_accent_and_leaves_when_its_duration_ends() {
    assert_eq!(still("badge", 0).expect("renders").accent(), 0, "the badge fades in from nothing");
    assert!(still("badge", 20).expect("renders").accent() > 4000, "the pill is painted in the accent");
    assert!(still("badge-leaves", 10).expect("renders").accent() > 4000);
    assert_eq!(still("badge-leaves", 45).expect("renders").accent(), 0, "the badge is gone after its duration");
}

#[test]
fn a_lower_third_draws_its_accent_bar_on_the_left_with_text_in_the_foreground() {
    let image = still("lower-third", 40).expect("renders");
    let bar = image.count(is_accent);
    assert!(bar > 200, "the accent bar is painted: {bar}");
    assert!(image.rightmost(is_accent).expect("an accent pixel") < image.width / 2, "the bar sits on the left");
    assert!(
        image.count(|pixel| pixel[0] > 200 && pixel[2] > 200 && pixel[1] < 60) > 500,
        "the name uses the foreground"
    );
}

#[test]
fn a_progress_bar_fills_across_the_composition() {
    assert_eq!(still("progress", 0).expect("renders").accent(), 0, "nothing is filled at the first frame");
    let middle = still("progress", 60).expect("renders");
    let half = middle.rightmost(is_accent).expect("a filled edge") as f64 / f64::from(middle.width);
    assert!((0.45..0.55).contains(&half), "halfway through, the bar fills half the width: {half}");
    let last = still("progress", 119).expect("renders");
    assert!(last.rightmost(is_accent).expect("a filled edge") >= last.width - 4, "the last frame fills the width");
}

#[test]
fn a_cursor_moves_along_its_path() {
    let start = still("cursor", 0).expect("renders");
    let near = |image: &Image, x0: u32, y0: u32| {
        (x0..x0 + 32).flat_map(|x| (y0..y0 + 40).map(move |y| (x, y))).any(|(x, y)| is_white(image.at(x, y)))
    };
    assert!(near(&start, 100, 100), "the arrow starts at its first point");
    assert!(!near(&start, 400, 200), "the arrow is not yet at its last point");
    let end = still("cursor", 60).expect("renders");
    assert!(near(&end, 400, 200), "the arrow reaches its last point");
}

#[test]
fn a_connector_draws_its_line_over_time() {
    let early = still("connector", 5).expect("renders");
    let late = still("connector", 30).expect("renders");
    assert!(!is_accent(early.at(1000, 540)), "the line is still being drawn at frame 5");
    assert!(is_accent(late.at(1000, 540)), "the line is complete at frame 30");
    assert!(early.accent() < late.accent());
}

#[test]
fn an_icon_path_fills_its_box() {
    let image = still("icon", 20).expect("renders");
    assert!(is_accent(image.at(240, 240)), "the centre of the filled box is in the icon colour");
    assert!(!is_accent(image.at(600, 600)), "outside the box is untouched");
}

#[test]
fn a_comparison_splits_at_its_fraction() {
    let image = still("comparison", 20).expect("renders");
    assert_eq!(image.at(480, 540), [255, 0, 0], "the left half shows the before panel");
    assert_eq!(image.at(1440, 540), [0, 0, 255], "the right half shows the after panel");
}

#[test]
fn a_badge_centres_itself_in_a_centred_parent() {
    let image = still("badge-centred", 30).expect("renders");
    let left = image.leftmost(is_accent).expect("the badge is painted");
    let right = image.rightmost(is_accent).expect("the badge is painted");
    assert!(left > image.width / 3 && right < image.width * 2 / 3, "the badge spans {left}..{right}, not the width");
}

#[test]
fn a_spotlight_moves_its_hole_with_its_position() {
    let early = still("spotlight", 20).expect("renders");
    assert!(is_white(early.at(500, 200)), "the hole is at x = 500 at frame 20");
    assert!(is_dark(early.at(900, 200)), "the rest is dimmed");
    let late = still("spotlight", 60).expect("renders");
    assert!(is_white(late.at(900, 200)), "the hole has moved to x = 900 at frame 60");
    assert!(is_dark(late.at(500, 200)), "the old position is dimmed again");
}

#[test]
fn an_animated_block_changes_between_frames_and_repeats_its_frames() {
    let first = still("marquee", 0).expect("renders");
    let later = still("marquee", 30).expect("renders");
    assert_ne!(first.pixels, later.pixels, "the marquee moves");
    assert_eq!(later.pixels, still("marquee", 30).expect("renders").pixels, "the same frame paints the same pixels");
}

#[test]
fn a_qr_code_draws_the_verified_module_grid() {
    let image = still("qr", 20).expect("renders");
    let expected: Vec<Vec<bool>> = std::fs::read_to_string(fixture("qr-matrix.txt"))
        .expect("the matrix")
        .lines()
        .map(|row| row.chars().map(|cell| cell == '1').collect())
        .collect();
    let modules = expected.len() as u32;
    let mut left = u32::MAX;
    let mut right = 0;
    let mut top = u32::MAX;
    let mut bottom = 0;
    for y in 0..image.height {
        for x in 0..image.width {
            if is_dark(image.at(x, y)) {
                left = left.min(x);
                right = right.max(x);
                top = top.min(y);
                bottom = bottom.max(y);
            }
        }
    }
    let cell = f64::from(right - left + 1) / f64::from(modules);
    for (row, cells) in expected.iter().enumerate() {
        for (column, &dark) in cells.iter().enumerate() {
            let x = left + ((column as f64 + 0.5) * cell) as u32;
            let y = top + ((row as f64 + 0.5) * cell) as u32;
            assert_eq!(is_dark(image.at(x, y)), dark, "module ({column}, {row})");
        }
    }
    assert_eq!(bottom - top + 1, right - left + 1, "the symbol is square");
}

#[test]
fn the_captions_template_centres_its_caption_in_the_bottom_of_the_frame() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let project = dir.path().join("app");
    scaffold_with(&project, false, Template::Captions, Aspect::Landscape).expect("scaffolds");
    let out = dir.path().join("frame.png");
    let mut job = StillJob::new(project.join("video.tsx"), &out);
    job.frame = 160;
    render_still(&job).expect("renders");
    let image = decode(&out);
    let (left, right) = image
        .span_in(image.height * 3 / 5..image.height, is_white)
        .expect("the caption is painted in the bottom 40 per cent");
    let centre = f64::from(left + right) / 2.0 / f64::from(image.width);
    assert!((0.45..0.55).contains(&centre), "the caption centre is at {centre} of the width");
}

#[test]
fn init_takes_a_template_and_a_frame_shape() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let run = |name: &str, args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_supermotion"))
            .arg("init")
            .arg(dir.path().join(name))
            .args(args)
            .output()
            .expect("runs supermotion")
    };
    let stderr = |output: &std::process::Output| String::from_utf8_lossy(&output.stderr).into_owned();
    let template = run("template", &["--template", "bogus"]);
    assert!(!template.status.success(), "an unknown template is refused");
    assert!(stderr(&template).contains("bogus"), "{}", stderr(&template));
    let format = run("format", &["--format", "4:3"]);
    assert!(!format.status.success(), "an unknown frame shape is refused");
    assert!(stderr(&format).contains("4:3"), "{}", stderr(&format));
    let social = run("social", &["--template", "social", "--format", "9:16"]);
    assert!(social.status.success(), "{}", stderr(&social));
    let video = std::fs::read_to_string(dir.path().join("social/video.tsx")).expect("video.tsx");
    assert!(video.contains("const WIDTH = 1080;\nconst HEIGHT = 1920;"), "{video}");
}

#[test]
fn invalid_props_fail_naming_the_block_and_the_value() {
    let countdown = still("bad-countdown", 0).expect_err("a negative countdown is refused");
    assert!(countdown.to_string().contains("Countdown: seconds must be a finite number"), "{countdown}");
    assert!(countdown.to_string().contains("got -1"), "{countdown}");
    let icon = still("bad-icon", 0).expect_err("an icon with path and svg is refused");
    assert!(icon.to_string().contains("Icon: give exactly one of path"), "{icon}");
}

#[test]
fn compact_stat_card_fits_numeral_without_clipping() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("stat.png");
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/blocks/compact-stat.tsx");
    let mut job = StillJob::new(entry, &out);
    job.frame = 9;
    render_still(&job).expect("renders compact stat");
    let image = decode(&out);
    let card_top = (0..image.height)
        .find(|&y| (800..1120).any(|x| image.at(x, y)[0] > 40 || image.at(x, y)[1] > 40 || image.at(x, y)[2] > 60))
        .expect("card renders");
    let card_bottom = (0..image.height)
        .rev()
        .find(|&y| (800..1120).any(|x| image.at(x, y)[0] > 40 || image.at(x, y)[1] > 40 || image.at(x, y)[2] > 60))
        .expect("card renders");
    let card_height = card_bottom - card_top + 1;
    assert!(card_height <= 192, "compact StatCard must respect height 186, got {card_height}");
    let white_rows: Vec<u32> =
        (card_top..=card_bottom).filter(|&y| (840..1080).any(|x| is_white(image.at(x, y)))).collect();
    assert!(!white_rows.is_empty(), "numeral renders");
    let numeral_height = white_rows.last().unwrap() - white_rows.first().unwrap() + 1;
    assert!(numeral_height < 90, "numeral should fit on one line, not wrap ({numeral_height}px tall)");
}

fn still_fixture(file: &str, composition: &str, frame: u32) -> Result<Image, Error> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("still.png");
    let mut job = StillJob::new(fixture(file), &out);
    job.composition = Some(composition.to_owned());
    job.frame = frame;
    render_still(&job)?;
    Ok(decode(&out))
}

#[test]
fn browser_and_phone_frames_adapt_to_dark_theme_and_explicit_mode() {
    let dark = still_fixture("browser-theme.tsx", "browser-dark", 35).expect("dark browser renders");
    let titlebar = dark.at(950, 108);
    assert!(
        titlebar[0] < 35 && titlebar[1] < 45 && titlebar[2] < 65,
        "explicit theme=dark paints dark titlebar chrome, got {titlebar:?}"
    );
    let url_pill = dark.at(300, 110);
    assert!(
        url_pill[0] < 50 && url_pill[1] < 60 && url_pill[2] < 80 && url_pill != titlebar,
        "explicit theme=dark paints subtle dark URL pill distinct from titlebar: pill={url_pill:?} bar={titlebar:?}"
    );

    let auto_dark = still_fixture("browser-theme.tsx", "browser-auto-dark", 35).expect("auto dark browser renders");
    let auto_dark_bar = auto_dark.at(950, 108);
    assert!(
        auto_dark_bar[0] < 35 && auto_dark_bar[1] < 45 && auto_dark_bar[2] < 65,
        "BrowserFrame under kinetic-broadcast inherits dark chrome, got {auto_dark_bar:?}"
    );

    let auto_light = still_fixture("browser-theme.tsx", "browser-auto-light", 35).expect("auto light browser renders");
    let auto_light_bar = auto_light.at(950, 108);
    assert!(
        auto_light_bar[0] > 210 && auto_light_bar[1] > 215 && auto_light_bar[2] > 220,
        "BrowserFrame under editorial-folio inherits light chrome, got {auto_light_bar:?}"
    );

    let explicit_light =
        still_fixture("browser-theme.tsx", "browser-explicit-light", 35).expect("explicit light browser renders");
    let explicit_light_bar = explicit_light.at(950, 108);
    assert!(
        explicit_light_bar[0] > 210 && explicit_light_bar[1] > 215 && explicit_light_bar[2] > 220,
        "explicit theme=light overrides dark ThemeProvider, got {explicit_light_bar:?}"
    );

    let phone_dark = still_fixture("browser-theme.tsx", "phone-dark", 35).expect("dark phone renders");
    let phone_light = still_fixture("browser-theme.tsx", "phone-light", 35).expect("light phone renders");
    let dark_bezel = phone_dark.at(540, 70);
    let light_bezel = phone_light.at(540, 70);
    assert!(
        dark_bezel[0] < 40 && dark_bezel[1] < 45 && dark_bezel[2] < 55,
        "PhoneFrame theme=dark paints dark bezel, got {dark_bezel:?}"
    );
    assert!(
        light_bezel[0] > 190 && light_bezel[1] > 195 && light_bezel[2] > 205,
        "PhoneFrame theme=light paints light bezel, got {light_bezel:?}"
    );

    let bad = still_fixture("browser-theme.tsx", "browser-bad-theme", 0).expect_err("invalid theme string is refused");
    assert!(bad.to_string().contains("BrowserFrame") && bad.to_string().contains("theme"), "{bad}");
}

#[test]
fn stat_card_is_hairline_on_editorial_and_hard_shadow_on_neobrutal() {
    let editorial = still_fixture("stat-surface.tsx", "editorial", 35).expect("editorial stat card renders");
    let parchment = [243u8, 237, 226];
    for y in [420u32, 430, 445] {
        let pixel = editorial.at(500, y);
        assert!(
            pixel.iter().zip(parchment).all(|(a, b)| a.abs_diff(b) <= 4),
            "editorial StatCard must have no muddy drop shadow halo at y={y}, got {pixel:?}"
        );
    }

    let neobrutal = still_fixture("stat-surface.tsx", "neobrutal", 35).expect("neobrutal stat card renders");
    let below_shadow = neobrutal.at(500, 414);
    let right_shadow = neobrutal.at(704, 300);
    assert!(
        below_shadow[0] < 30 && below_shadow[1] < 30 && below_shadow[2] < 30,
        "neobrutal StatCard keeps hard bottom offset shadow, got {below_shadow:?}"
    );
    assert!(
        right_shadow[0] < 30 && right_shadow[1] < 30 && right_shadow[2] < 30,
        "neobrutal StatCard keeps hard right offset shadow, got {right_shadow:?}"
    );
    let outside = neobrutal.at(500, 432);
    assert!(
        outside[0] > 240 && outside[1] > 210 && outside[2] < 90,
        "outside neobrutal hard shadow stays clean ground, got {outside:?}"
    );
}
