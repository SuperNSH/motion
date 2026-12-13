use std::{
    io::BufReader,
    path::{Path, PathBuf},
    process::Command,
};

use nsh_motion::init::{Aspect, Style, Template, scaffold_styled, scaffold_with};
use nsh_motion::render::StillSummary;
use nsh_motion::review::{self, Source};
use nsh_motion::{StillJob, render_still};

const SHAPES: [(Aspect, &str); 3] = [(Aspect::Landscape, "16x9"), (Aspect::Portrait, "9x16"), (Aspect::Square, "1x1")];
const SCALE: f32 = 0.15;

fn decode_png(path: &Path) -> (u32, u32, Vec<u8>) {
    let file = BufReader::new(std::fs::File::open(path).expect("the PNG"));
    let mut reader = png::Decoder::new(file).read_info().expect("a PNG header");
    let mut buffer = vec![0; reader.output_buffer_size().expect("a buffer size")];
    let info = reader.next_frame(&mut buffer).expect("PNG pixels");
    assert_eq!(info.color_type, png::ColorType::Rgba);
    buffer.truncate(info.buffer_size());
    (info.width, info.height, buffer)
}

fn paints_something(pixels: &[u8]) -> bool {
    let corner = &pixels[..4];
    let differing = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel.iter().zip(corner).any(|(value, base)| value.abs_diff(*base) > 8))
        .count();
    differing * 100 >= pixels.len() / 4
}

fn middle_frame(template: Template, shape: Aspect, dir: &Path) -> (PathBuf, StillSummary) {
    let info = template.info();
    let project = dir.join(format!("{}-{shape:?}", info.name));
    scaffold_with(&project, false, template, shape).unwrap_or_else(|error| panic!("{}: {error}", info.name));
    let still = project.join("middle.png");
    let mut job = StillJob::new(project.join("video.tsx"), &still);
    job.frame = info.frames / 2;
    job.scale = SCALE;
    let summary = render_still(&job).unwrap_or_else(|error| panic!("{} at {shape:?}: {error}", info.name));
    (still, summary)
}

#[test]
fn every_template_paints_its_middle_frame_in_every_shape() {
    let dir = tempfile::tempdir().expect("a temp dir");
    for template in Template::ALL {
        for (shape, label) in SHAPES {
            let name = template.info().name;
            let (still, summary) = middle_frame(template, shape, dir.path());
            let oriented = match shape {
                Aspect::Landscape => summary.width > summary.height,
                Aspect::Portrait => summary.height > summary.width,
                Aspect::Square => summary.width == summary.height,
                _ => false,
            };
            assert!(oriented, "{name} at {label} is {}x{}", summary.width, summary.height);
            let (width, height, pixels) = decode_png(&still);
            assert_eq!((width, height), (summary.width, summary.height), "{name} at {label}");
            assert!(paints_something(&pixels), "{name} at {label}: the middle frame is blank");
        }
    }
}

const STYLED: [&str; 10] =
    ["quote", "news", "code", "pitch", "lyrics", "event", "social", "listicle", "explainer", "stats"];

#[test]
fn the_styled_templates_draw_from_style_presets_and_bundled_fonts() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("templates");
    let mut defaults = Vec::new();
    for name in STYLED {
        let source = std::fs::read_to_string(root.join(format!("{name}.tsx"))).expect("the template");
        assert!(source.contains("stylePresets[STYLE]"), "{name} reads its style from stylePresets");
        assert!(source.contains("<ThemeProvider theme={STYLE}>"), "{name} gives its style to the blocks");
        for navy in ["#0b1220", "#0f172a", "#111827", "#111c31", "#05070d"] {
            assert!(!source.contains(navy), "{name} hardcodes {navy}");
        }
        let line = source.lines().find(|line| line.starts_with("const STYLE: StyleId = ")).expect("a style line");
        defaults.push(line.to_owned());
    }
    defaults.sort();
    defaults.dedup();
    assert!(defaults.len() >= 8, "the styled templates default to at least eight styles: {defaults:?}");
}

#[test]
fn init_style_scaffolds_a_template_in_that_art_style() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut stills = Vec::new();
    for style in ["editorial-folio", "kinetic-broadcast"] {
        let project = dir.path().join(style);
        let output = Command::new(env!("CARGO_BIN_EXE_nsh-motion"))
            .args(["init", "--template", "product", "--style", style])
            .arg(&project)
            .output()
            .expect("the CLI starts");
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let source = std::fs::read_to_string(project.join("video.tsx")).expect("video.tsx");
        assert!(source.contains(&format!("const STYLE: StyleId = \"{style}\";")), "{source}");
        let still = project.join("middle.png");
        let mut job = StillJob::new(project.join("video.tsx"), &still);
        job.frame = Template::Product.info().frames / 2;
        job.scale = SCALE;
        render_still(&job).unwrap_or_else(|error| panic!("{style}: {error}"));
        stills.push(decode_png(&still).2);
    }
    assert!(stills[0] != stills[1], "two styles paint two different frames");
    let refused = Command::new(env!("CARGO_BIN_EXE_nsh-motion"))
        .args(["init", "--style", "vaporwave"])
        .arg(dir.path().join("refused"))
        .output()
        .expect("the CLI starts");
    assert!(!refused.status.success(), "an unknown style is refused");
    assert!(String::from_utf8_lossy(&refused.stderr).contains("tactile-candy"), "the error lists the styles");
}

#[test]
fn init_list_prints_each_template_with_its_description_and_writes_nothing() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let output = Command::new(env!("CARGO_BIN_EXE_nsh-motion"))
        .current_dir(dir.path())
        .args(["init", "--list"])
        .output()
        .expect("the CLI starts");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), Template::ALL.len(), "{stdout}");
    for template in Template::ALL {
        let info = template.info();
        let line = lines
            .iter()
            .find(|line| line.split_whitespace().next() == Some(info.name))
            .unwrap_or_else(|| panic!("{} is listed in {stdout}", info.name));
        assert!(line.contains(info.description), "{line}");
    }
    assert!(!dir.path().join("video.tsx").exists());
}

#[test]
fn the_readme_table_lists_every_template_as_init_list_prints_it() {
    let readme = include_str!("../../../../README.md");
    for template in Template::ALL {
        let info = template.info();
        let length = if info.frames % 30 == 0 {
            format!("{} s", info.frames / 30)
        } else {
            format!("{:.1} s", f64::from(info.frames) / 30.0)
        };
        let row = format!("| `{}` | {length} | {} |", info.name, info.description);
        assert!(readme.lines().any(|line| line == row), "the README has no row `{row}`");
    }
}

#[test]
fn init_template_podcast_scaffolds_a_16_9_video_of_480_frames() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let output = Command::new(env!("CARGO_BIN_EXE_nsh-motion"))
        .current_dir(dir.path())
        .args(["init", "--template", "podcast"])
        .output()
        .expect("the CLI starts");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let video = std::fs::read_to_string(dir.path().join("video.tsx")).expect("the scaffolded video");
    assert!(video.contains("const WIDTH = 1920;\nconst HEIGHT = 1080;"), "{video}");
    assert!(video.contains("const DURATION = 480;"), "{video}");
}

#[test]
fn the_changelog_kind_labels_read_in_every_style() {
    let mut low = Vec::new();
    for style in Style::ALL {
        let dir = tempfile::tempdir().expect("a temp dir");
        scaffold_styled(dir.path(), false, Template::Changelog, Aspect::Landscape, Some(style)).expect("scaffolds");
        let report = review::check(&Source::new(dir.path().join("video.tsx"))).expect("checks");
        low.extend(
            report
                .findings
                .iter()
                .filter(|finding| finding.code == "MOTION_W006")
                .filter(|finding| finding.frames.is_none_or(|frames| frames.end - frames.start >= 2))
                .map(|finding| {
                    format!("{}: {:?} {:?} {}", style.name(), finding.frames, finding.node, finding.message)
                }),
        );
    }
    assert!(low.is_empty(), "{low:#?}");
}

#[test]
fn the_template_reference_shows_the_countdown_template_as_it_ships() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let page = std::fs::read_to_string(root.join("../../skills/nsh-motion/reference/templates.md")).expect("the page");
    let source = std::fs::read_to_string(root.join("templates/countdown.tsx")).expect("the template");
    assert!(page.contains(source.trim_end()), "templates.md shows an old countdown.tsx");
}
