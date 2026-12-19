use std::path::PathBuf;

use serde_json::json;
use supermotion::{FrameRange, FramesJob, render_frames};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn frames(kind: &str, live: bool, at: u32) -> Vec<Vec<u8>> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("frames");
    let src = fixture("audio_data/tone-1k.wav").display().to_string();
    let mut job = FramesJob::new(fixture("reactivity/props.tsx"), &out);
    job.frames = Some(FrameRange::new(at - 1, at).expect("a range").into());
    job.concurrency = Some(1);
    job.props = Some(json!({ "kind": kind, "live": live, "at": at, "src": src }));
    render_frames(&job, |_| {}).expect("renders");
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(&out).expect("the frames").map(|entry| entry.expect("an entry").path()).collect();
    files.sort();
    files
        .iter()
        .map(|path| {
            let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).expect("a frame")));
            let mut reader = decoder.read_info().expect("a PNG");
            let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
            let info = reader.next_frame(&mut pixels).expect("pixels");
            pixels.truncate(info.buffer_size());
            pixels
        })
        .collect()
}

fn follows(kind: &str, at: u32) {
    let live = frames(kind, true, at);
    let fixed = frames(kind, false, at);
    assert_eq!(live.len(), 2, "{kind}: two frames");
    assert!(live[0] != fixed[0], "{kind}: the first and second values paint alike, so the case proves nothing");
    assert!(live[1] == fixed[1], "{kind}: the mounted component kept the value it had at mount");
}

#[test]
fn shapes_circle_follows_its_props_after_mount() {
    follows("circle", 2);
}

#[test]
fn shapes_line_follows_its_props_after_mount() {
    follows("line", 2);
}

#[test]
fn shapes_arrow_follows_its_props_after_mount() {
    follows("arrow", 2);
}

#[test]
fn shapes_morph_follows_its_props_after_mount() {
    follows("morph", 2);
}

#[test]
fn shapes_rough_follows_its_props_after_mount() {
    follows("rough", 2);
}

#[test]
fn text_counter_follows_its_props_after_mount() {
    follows("counter", 2);
}

#[test]
fn text_animated_follows_its_props_after_mount() {
    follows("animated", 2);
}

#[test]
fn text_gradient_follows_its_props_after_mount() {
    follows("gradient", 2);
}

#[test]
fn text_outline_follows_its_props_after_mount() {
    follows("outline", 2);
}

#[test]
fn text_highlight_follows_its_props_after_mount() {
    follows("highlight", 2);
}

#[test]
fn text_underline_follows_its_props_after_mount() {
    follows("underline", 2);
}

#[test]
fn text_typewriter_follows_its_props_after_mount() {
    follows("typewriter", 2);
}

#[test]
fn text_scramble_follows_its_props_after_mount() {
    follows("scramble", 2);
}

#[test]
fn text_wheel_follows_its_props_after_mount() {
    follows("wheel", 2);
}

#[test]
fn text_rolling_follows_its_props_after_mount() {
    follows("rolling", 2);
}

#[test]
fn text_fit_follows_its_props_after_mount() {
    follows("fit", 2);
}

#[test]
fn text_textpath_follows_its_props_after_mount() {
    follows("textpath", 2);
}

#[test]
fn morph_marker_follows_its_props_after_mount() {
    follows("marker", 2);
}

#[test]
fn morph_marker_strike_follows_its_props_after_mount() {
    follows("marker-strike", 2);
}

#[test]
fn morph_marker_highlight_follows_its_props_after_mount() {
    follows("marker-highlight", 2);
}

#[test]
fn morph_zoom_follows_its_props_after_mount() {
    follows("zoom", 2);
}

#[test]
fn morph_parallax_follows_its_props_after_mount() {
    follows("parallax", 2);
}

#[test]
fn morph_countflip_follows_its_props_after_mount() {
    follows("countflip", 2);
}

#[test]
fn effects_clip_follows_its_props_after_mount() {
    follows("clip", 2);
}

#[test]
fn effects_rays_follows_its_props_after_mount() {
    follows("rays", 2);
}

#[test]
fn effects_sparks_follows_its_props_after_mount() {
    follows("sparks", 2);
}

#[test]
fn effects_snow_follows_its_props_after_mount() {
    follows("snow", 2);
}

#[test]
fn captions_captions_offset_follows_its_props_after_mount() {
    follows("captions-offset", 2);
}

#[test]
fn captions_captions_mode_follows_its_props_after_mount() {
    follows("captions-mode", 2);
}

#[test]
fn captions_captions_preset_follows_its_props_after_mount() {
    follows("captions-preset", 2);
}

#[test]
fn captions_captions_words_follows_its_props_after_mount() {
    follows("captions-words", 2);
}

#[test]
fn captions_captions_maxwords_follows_its_props_after_mount() {
    follows("captions-maxwords", 2);
}

#[test]
fn captions_captions_maxgap_follows_its_props_after_mount() {
    follows("captions-maxgap", 2);
}

#[test]
fn captions_captions_maxlines_follows_its_props_after_mount() {
    follows("captions-maxlines", 2);
}

#[test]
fn captions_captions_wordstyle_follows_its_props_after_mount() {
    follows("captions-wordstyle", 2);
}

#[test]
fn captions_captions_activestyle_follows_its_props_after_mount() {
    follows("captions-activestyle", 2);
}

#[test]
fn audio_data_spectrum_follows_its_props_after_mount() {
    follows("spectrum", 15);
}

#[test]
fn audio_data_meter_follows_its_props_after_mount() {
    follows("meter", 15);
}

#[test]
fn audio_data_waveform_follows_its_props_after_mount() {
    follows("waveform", 15);
}

#[test]
fn audio_data_pulse_follows_its_props_after_mount() {
    follows("pulse", 15);
}
