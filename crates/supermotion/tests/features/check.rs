use std::{
    io::BufReader,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use supermotion::{
    Cancel, RenderJob, render,
    review::{self, CheckReport, DiffJob, Finding, Sampling, Severity, Source, StripJob},
};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/check").join(name)
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("supermotion-check-{name}-")).tempdir().expect("a temp dir")
}

fn source(entry: PathBuf) -> Source {
    let mut source = Source::new(entry);
    source.scale = 1.0;
    source
}

fn check(entry: PathBuf) -> CheckReport {
    review::check(&source(entry)).expect("the composition checks")
}

fn one<'a>(report: &'a CheckReport, code: &str, severity: Severity) -> &'a Finding {
    let found: Vec<&Finding> = report.findings.iter().filter(|finding| finding.code == code).collect();
    assert_eq!(found.len(), 1, "expected one {code} in {:?}", report.findings);
    assert_eq!(found[0].severity, severity);
    found[0]
}

fn sine_wav(path: &Path, seconds: u32) {
    let rate = 44_100u32;
    let data_len = rate * seconds * 2;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for index in 0..rate * seconds {
        let phase = 2.0 * std::f64::consts::PI * 440.0 * f64::from(index) / f64::from(rate);
        wav.extend_from_slice(&((phase.sin() * 8000.0) as i16).to_le_bytes());
    }
    std::fs::write(path, wav).expect("the WAV is written");
}

fn audio_entry(dir: &Path, frames: u32, audio_seconds: u32, audio_props: &str) -> PathBuf {
    sine_wav(&dir.join("tone.wav"), audio_seconds);
    let entry = dir.join("video.tsx");
    std::fs::write(
        &entry,
        format!(
            r##"import {{ mount, Text }} from "nsh";
import {{ AbsoluteFill, Audio, Composition, useCurrentFrame }} from "supermotion";

function Scene() {{
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{{{ backgroundColor: "#0b1220" }}}}>
      <Text style={{{{ color: "#f8fafc" }}}}>{{`frame ${{frame()}}`}}</Text>
      <Audio src="tone.wav" volume={{0.5}} {audio_props} />
    </AbsoluteFill>
  );
}}

mount(() => <Composition id="main" width={{320}} height={{180}} fps={{30}} durationInFrames={{{frames}}} component={{Scene}} />);
"##
        ),
    )
    .expect("the composition is written");
    entry
}

#[test]
fn a_clean_scene_has_no_findings() {
    let report = check(fixture("clean.tsx"));
    assert_eq!(report.frames, 90);
    assert!(report.findings.is_empty(), "{:?}", report.findings);
}

#[test]
fn text_past_the_frame_edge_is_an_error_naming_the_text() {
    let report = check(fixture("clipped.tsx"));
    let finding = one(&report, "MOTION_E001", Severity::Error);
    assert_eq!(finding.node.as_deref(), Some("Overflowing title"));
    assert!(finding.fix.as_deref().is_some_and(|fix| fix.contains("maxWidth")), "{:?}", finding.fix);
    assert_eq!(report.errors(), 1);
}

#[test]
fn text_under_two_percent_of_the_height_is_a_warning() {
    let report = check(fixture("small-text.tsx"));
    let finding = one(&report, "MOTION_W005", Severity::Warning);
    assert_eq!(finding.node.as_deref(), Some("tiny text"));
    assert_eq!(finding.fix.as_deref(), Some("raise the fontSize to at least 4px"));
}

#[test]
fn low_contrast_text_is_a_warning() {
    let report = check(fixture("low-contrast.tsx"));
    let finding = one(&report, "MOTION_W006", Severity::Warning);
    let color = finding.suggested_color.as_deref().expect("a passing color");
    assert_eq!(finding.fix, Some(format!("set the text color to {color}")));
}

#[test]
fn a_web_view_from_nsh_is_an_unpainted_error_with_a_fix() {
    let report = check(fixture("web-view.tsx"));
    let finding = one(&report, "MOTION_E006", Severity::Error);
    assert!(finding.message.contains("not painted"), "{}", finding.message);
    assert!(finding.fix.as_deref().is_some_and(|fix| fix.contains("<Video>")), "{:?}", finding.fix);
}

#[test]
fn a_span_with_only_the_background_is_blank_from_its_first_frame() {
    let report = check(fixture("blank.tsx"));
    let finding = one(&report, "MOTION_W001", Severity::Warning);
    let frames = finding.frames.expect("a frame range");
    assert_eq!(frames.start, 0);
    assert!(frames.end + 1 - frames.start >= 30, "{frames:?} is under a second");
}

#[test]
fn a_picture_that_holds_still_for_two_seconds_is_frozen() {
    let report = check(fixture("frozen.tsx"));
    let finding = one(&report, "MOTION_W002", Severity::Warning);
    let frames = finding.frames.expect("a frame range");
    assert!(frames.end + 1 - frames.start >= 60, "{frames:?} is under two seconds");
}

#[test]
fn a_full_frame_hard_cut_is_not_a_pop() {
    let report = check(fixture("pop.tsx"));
    assert!(report.findings.iter().all(|finding| finding.code != "MOTION_W003"), "{:?}", report.findings);
}

#[test]
fn a_box_that_appears_in_one_frame_is_a_pop_with_a_crop_around_it() {
    let report = check(fixture("local-pop.tsx"));
    let finding = one(&report, "MOTION_W003", Severity::Warning);
    assert_eq!(finding.frames.expect("a frame").start, 45);
    let area = finding.region.expect("a crop");
    assert!(area.x <= 200 && area.x + area.width >= 248 && area.y <= 40, "{area:?}");
    assert!(area.width * area.height < 320 * 180 / 4, "{area:?}");
    assert!(finding.message.contains(&format!("--crop {},{},{},{}", area.x, area.y, area.width, area.height)));
}

#[test]
fn an_eased_move_that_starts_from_rest_is_not_a_pop() {
    let report = check(fixture("eased.tsx"));
    assert!(report.findings.iter().all(|finding| finding.code != "MOTION_W003"), "{:?}", report.findings);
}

#[test]
fn text_that_slides_in_from_off_the_edge_is_a_warning_not_an_error() {
    let report = check(fixture("slide-in.tsx"));
    let finding = one(&report, "MOTION_W009", Severity::Warning);
    assert_eq!(finding.node.as_deref(), Some("Sliding title"));
    assert_eq!(report.errors(), 0);
}

#[test]
fn a_black_first_frame_is_a_warning() {
    let report = check(fixture("black-start.tsx"));
    let finding = one(&report, "MOTION_W004", Severity::Warning);
    assert!(finding.fix.as_deref().is_some_and(|fix| fix.contains("frame 0")), "{:?}", finding.fix);
}

#[test]
fn a_character_no_font_draws_is_a_warning_with_its_code_point() {
    let report = check(fixture("glyph.tsx"));
    let finding = one(&report, "MOTION_W007", Severity::Warning);
    assert!(finding.message.contains("U+4E2D"), "{}", finding.message);
    assert!(finding.fix.as_deref().is_some_and(|fix| fix.contains("fonts add")), "{:?}", finding.fix);
}

#[test]
fn audio_trimmed_to_run_past_the_video_is_an_error() {
    let dir = scratch("audio-long");
    let report = check(audio_entry(dir.path(), 30, 3, "trimEnd={2.5}"));
    let finding = one(&report, "MOTION_E002", Severity::Error);
    assert_eq!(finding.fix.as_deref(), Some("set trimEnd=1.00 on the clip, or raise durationInFrames to 75"));
}

#[test]
fn unbounded_audio_longer_than_the_video_is_a_warning_the_render_cuts() {
    let dir = scratch("audio-cut");
    let report = check(audio_entry(dir.path(), 30, 3, ""));
    one(&report, "MOTION_W010", Severity::Warning);
    assert_eq!(report.errors(), 0);
}

#[test]
fn audio_that_ends_before_the_video_is_a_warning() {
    let dir = scratch("audio-short");
    let report = check(audio_entry(dir.path(), 90, 1, ""));
    let finding = one(&report, "MOTION_W008", Severity::Warning);
    assert!(finding.fix.as_deref().is_some_and(|fix| fix.contains("durationInFrames to 30")), "{:?}", finding.fix);
    assert_eq!(report.errors(), 0);
}

#[test]
fn a_changed_playback_rate_scales_how_long_the_audio_plays() {
    let audio = |report: &CheckReport| {
        report
            .findings
            .iter()
            .filter(|finding| {
                finding.code == "MOTION_E002" || finding.code == "MOTION_W008" || finding.code == "MOTION_W010"
            })
            .count()
    };
    let slow = scratch("audio-slow");
    let report = check(audio_entry(slow.path(), 60, 1, "playbackRate={0.5}"));
    assert_eq!(audio(&report), 0, "one second at half speed fills the two-second video: {:?}", report.findings);
    let fast = scratch("audio-fast");
    let report = check(audio_entry(fast.path(), 30, 3, "trimEnd={2} playbackRate={2}"));
    assert_eq!(audio(&report), 0, "two seconds at double speed fill the one-second video: {:?}", report.findings);
}

#[test]
fn a_video_without_an_audio_stream_adds_no_audio_findings() {
    let dir = scratch("video-silent");
    let clip = dir.path().join("clip.mp4");
    let mut render_job = RenderJob::new(fixture("clean.tsx"), &clip);
    render_job.scale = 1.0;
    render(&render_job, |_| {}).expect("the clip renders");
    let entry = dir.path().join("video.tsx");
    std::fs::write(
        &entry,
        r##"import { mount } from "nsh";
import { AbsoluteFill, Composition, Video } from "supermotion";
import clip from "./clip.mp4";

function Scene() {
  return (
    <AbsoluteFill>
      <Video src={clip} style={{ width: 320, height: 180 }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={30} component={Scene} />);
"##,
    )
    .expect("the composition is written");
    let report = check(entry);
    assert!(report.findings.iter().all(|finding| finding.code != "MOTION_E002" && finding.code != "MOTION_W010"));
    assert_eq!(report.errors(), 0);
}

#[test]
fn strip_writes_the_sampled_frames_on_a_sheet_of_the_expected_size() {
    let dir = scratch("strip");
    let output = dir.path().join("sheet.png");
    let mut job = StripJob::new(fixture("clean.tsx"), &output);
    job.source.scale = 1.0;
    job.sampling = Sampling::Count(4);
    job.columns = 2;
    let summary = review::strip(&job).expect("the sheet is written");
    assert_eq!(summary.frames, vec![0, 30, 59, 89]);
    assert_eq!((summary.width, summary.height), (664, 436));
    let decoder = png::Decoder::new(BufReader::new(std::fs::File::open(&output).expect("the sheet exists")));
    let reader = decoder.read_info().expect("a PNG");
    assert_eq!(reader.info().size(), (664, 436));
}

fn write_frames(dir: &Path, colours: &[[u8; 3]]) -> PathBuf {
    let numbered: Vec<(u32, [u8; 3])> =
        colours.iter().enumerate().map(|(index, colour)| (index as u32, *colour)).collect();
    write_numbered(dir, &numbered, png::ColorType::Rgba)
}

fn write_numbered(dir: &Path, frames: &[(u32, [u8; 3])], color: png::ColorType) -> PathBuf {
    std::fs::create_dir_all(dir).expect("a frame directory");
    for (number, colour) in frames {
        let file = std::fs::File::create(dir.join(format!("frame-{number:05}.png"))).expect("a PNG file");
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), 8, 6);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("a PNG header");
        let pixels: Vec<u8> = (0..8 * 6)
            .flat_map(|_| match color {
                png::ColorType::Rgb => colour.to_vec(),
                _ => vec![colour[0], colour[1], colour[2], 255],
            })
            .collect();
        writer.write_image_data(&pixels).expect("PNG pixels");
    }
    dir.to_path_buf()
}

#[test]
fn identical_frame_directories_pass_the_diff() {
    let dir = scratch("diff-same");
    let a = write_frames(&dir.path().join("a"), &[[10, 20, 30], [200, 100, 50]]);
    let b = write_frames(&dir.path().join("b"), &[[10, 20, 30], [200, 100, 50]]);
    let mut job = DiffJob::new(a, b);
    job.output = dir.path().join("worst.png");
    let report = review::diff(&job).expect("the frames compare");
    assert!(report.passed());
    assert_eq!(report.similarities, vec![1.0, 1.0]);
    assert!(report.image.is_none());
    assert!(!dir.path().join("worst.png").exists());
}

#[test]
fn frames_are_paired_by_their_number_and_an_unpaired_frame_fails() {
    let dir = scratch("diff-numbered");
    let a = write_numbered(
        &dir.path().join("a"),
        &[(0, [10, 20, 30]), (1, [10, 20, 30]), (2, [10, 20, 30])],
        png::ColorType::Rgba,
    );
    let b = write_numbered(&dir.path().join("b"), &[(1, [10, 20, 30]), (2, [10, 20, 30])], png::ColorType::Rgba);
    let mut job = DiffJob::new(a, b);
    job.output = dir.path().join("worst.png");
    let report = review::diff(&job).expect("the frames compare");
    assert_eq!(report.similarities.len(), 2);
    assert_eq!((report.frames_a, report.frames_b, report.unmatched), (3, 2, 1));
    assert!(!report.passed());
}

#[test]
fn rgb_frames_compare_with_rgba_frames() {
    let dir = scratch("diff-rgb");
    let a = write_numbered(&dir.path().join("a"), &[(0, [10, 20, 30])], png::ColorType::Rgba);
    let b = write_numbered(&dir.path().join("b"), &[(0, [10, 20, 30])], png::ColorType::Rgb);
    let report = review::diff(&DiffJob::new(a, b)).expect("RGB frames are read");
    assert!(report.passed());
    assert_eq!(report.similarities, vec![1.0]);
}

#[test]
fn the_diff_names_the_worst_frame_and_writes_the_pair_side_by_side() {
    let dir = scratch("diff-changed");
    let a = write_frames(&dir.path().join("a"), &[[10, 20, 30], [200, 100, 50], [0, 0, 0]]);
    let b = write_frames(&dir.path().join("b"), &[[10, 20, 30], [90, 100, 50], [255, 255, 255]]);
    let mut job = DiffJob::new(a, b);
    job.output = dir.path().join("worst.png");
    job.threshold = 0.98;
    let report = review::diff(&job).expect("the frames compare");
    assert!(!report.passed());
    assert_eq!(report.below_threshold, 2);
    assert_eq!(report.worst.map(|(index, _)| index), Some(2));
    let reader =
        png::Decoder::new(BufReader::new(std::fs::File::open(dir.path().join("worst.png")).expect("the image")))
            .read_info()
            .expect("a PNG");
    assert_eq!(reader.info().size(), (3 * 8 + 2 * 8, 6));
}

#[test]
fn a_video_is_diffed_against_itself_and_not_against_a_directory() {
    let dir = scratch("diff-video");
    let video = dir.path().join("clean.mp4");
    let mut render_job = RenderJob::new(fixture("clean.tsx"), &video);
    render_job.scale = 1.0;
    render(&render_job, |_| {}).expect("the video renders");
    let mut same = DiffJob::new(&video, &video);
    same.output = dir.path().join("worst.png");
    let report = review::diff(&same).expect("a video compares with itself");
    assert!(report.passed());
    assert_eq!(report.similarities.len(), 90);
    let frames = write_frames(&dir.path().join("frames"), &[[0, 0, 0]]);
    assert!(review::diff(&DiffJob::new(&video, frames)).is_err());
}

#[test]
fn bench_renders_once_per_painter_count() {
    let rows = review::bench(&source(fixture("clean.tsx")), &[1, 2], &Cancel::new()).expect("the runs finish");
    assert_eq!(rows.iter().map(|row| row.concurrency).collect::<Vec<_>>(), vec![1, 2]);
    assert!(rows.iter().all(|row| row.frames == 90 && row.fps > 0.0));
}

#[test]
fn bench_rejects_a_painter_count_out_of_range_before_it_renders() {
    let error = review::bench(&source(fixture("clean.tsx")), &[1, 0], &Cancel::new()).expect_err("0 painters");
    assert!(error.to_string().contains("--concurrency"), "{error}");
}

fn run_cli(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_supermotion")).args(arguments).output().expect("the CLI starts")
}

#[test]
fn check_exits_one_on_an_error_and_prints_one_json_object() {
    let entry = fixture("clipped.tsx");
    let output = run_cli(&["check", entry.to_str().expect("a UTF-8 path"), "--json"]);
    assert_eq!(output.status.code(), Some(1), "{}", String::from_utf8_lossy(&output.stderr));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).expect("one JSON object");
    assert_eq!(report["errors"], 1);
    assert_eq!(report["findings"][0]["code"], "MOTION_E001");
    assert_eq!(report["findings"][0]["severity"], "error");
    assert!(report["findings"][0]["fix"].as_str().is_some_and(|fix| fix.contains("maxWidth")), "{report}");
}

#[test]
fn check_exits_zero_when_every_finding_is_a_warning() {
    let entry = fixture("local-pop.tsx");
    let output = run_cli(&["check", entry.to_str().expect("a UTF-8 path")]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stdout).contains("MOTION_W003"));
}

#[test]
fn check_prints_each_fix_under_its_finding() {
    let entry = fixture("small-text.tsx");
    let output = run_cli(&["check", entry.to_str().expect("a UTF-8 path"), "--scale", "1"]);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("fix: raise the fontSize to at least 4px"), "{text}");
}

#[test]
fn an_interval_of_zero_is_a_usage_error() {
    let dir = scratch("strip-usage");
    let sheet = dir.path().join("sheet.png");
    let output = run_cli(&[
        "strip",
        fixture("clean.tsx").to_str().expect("a UTF-8 path"),
        "-o",
        sheet.to_str().expect("a UTF-8 path"),
        "--every",
        "0s",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("positive time"));
}

#[test]
fn adjacent_code_tokens_do_not_report_overlap() {
    let entry = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/code/mono.tsx");
    let report = review::check(&source(entry)).expect("check runs on Code");
    let overlaps: Vec<_> = report
        .findings
        .iter()
        .filter(|finding| finding.code == "MOTION_W011" || finding.code == "MOTION_E003")
        .collect();
    assert!(overlaps.is_empty(), "{overlaps:?}");
}
