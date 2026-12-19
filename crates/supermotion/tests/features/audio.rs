use std::{
    path::{Path, PathBuf},
    process::Command,
};

use nsh_core::{ApproxTextEngine, Points, Size};
use nsh_media::{AudioInput, Duck, LoopCurve, ffmpeg_binary};
use serde_json::json;
use supermotion::{AudioClip, ClipMix, Driver, FrameRange, MixClip, RenderJob, compile, render, render_audio};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/audio").join(name)
}

fn driver(name: &str) -> Driver<ApproxTextEngine> {
    let bundle = compile(&fixture(name)).expect("compiles");
    Driver::start(&bundle, Size::new(Points(320.0), Points(180.0)), 1.0, ApproxTextEngine).expect("starts")
}

fn clips_of(name: &str, props: serde_json::Value) -> Vec<AudioClip> {
    let mut driver = driver(name);
    driver.set_props(props).expect("sets props");
    driver.select(None).expect("selects");
    driver.step(0).expect("steps");
    driver.audio_clips()
}

fn error_of(name: &str, props: serde_json::Value) -> String {
    let mut driver = driver(name);
    driver.set_props(props).expect("sets props");
    match driver.select(None) {
        Ok(_) => driver.step(0).expect_err("the element throws").to_string(),
        Err(error) => error.to_string(),
    }
}

fn envelope_gain(points: &[(f64, f64)], time: f64) -> f64 {
    let index = points.iter().rposition(|&(point, _)| point <= time).expect("a point at or before");
    match points.get(index + 1) {
        None => points[index].1,
        Some(&(next_time, next_gain)) => {
            let (point_time, point_gain) = points[index];
            point_gain + (next_gain - point_gain) * (time - point_time) / (next_time - point_time)
        }
    }
}

#[test]
fn a_duck_drops_the_clip_under_its_spans_and_fades_back() {
    let clips = clips_of("duck.tsx", json!({}));
    let envelope = &clips[0].envelope;
    assert!(envelope_gain(envelope, 0.0) > 1.0 - 1e-6, "{envelope:?}");
    assert!((envelope_gain(envelope, 15.0 / 30.0) - 0.2).abs() < 1e-6, "{envelope:?}");
    assert!((envelope_gain(envelope, 8.0 / 30.0) - 0.6).abs() < 0.02, "{envelope:?}");
    assert!((envelope_gain(envelope, 22.0 / 30.0) - 0.6).abs() < 0.02, "{envelope:?}");
}

#[test]
fn a_loop_posts_one_clip_per_pass_from_the_frame_each_pass_starts() {
    let clips = clips_of("loop.tsx", json!({}));
    assert_eq!(clips.len(), 3, "{clips:?}");
    for (pass, clip) in clips.iter().enumerate() {
        let pass = pass as f64;
        assert!((clip.start_s - (pass * 10.0 + 2.0) / 30.0).abs() < 1e-9, "{clip:?}");
        assert!((clip.end_s.expect("an end") - (pass * 10.0 + 10.0) / 30.0).abs() < 1e-9, "{clip:?}");
        assert_eq!(clip.volume, 0.5);
        assert!(!clip.looped && !clip.from_video);
    }
}

#[test]
fn a_loop_without_a_pass_count_plays_until_the_composition_ends() {
    let clips = clips_of("loop-open.tsx", json!({}));
    assert_eq!(clips.len(), 3, "{clips:?}");
    assert_eq!(clips[2].end_s, Some(1.0));
}

fn clips_over(name: &str, frames: u32) -> Vec<AudioClip> {
    let mut driver = driver(name);
    driver.select(None).expect("selects");
    for frame in 0..frames {
        driver.step(frame).expect("steps");
    }
    driver.audio_clips()
}

#[test]
fn a_sequence_in_a_loop_posts_its_window_in_every_pass() {
    let clips = clips_over("loop-sequence.tsx", 90);
    assert_eq!(clips.len(), 3, "{clips:?}");
    for (pass, clip) in clips.iter().enumerate() {
        let pass = pass as f64;
        assert!((clip.start_s - (pass * 30.0 + 10.0) / 30.0).abs() < 1e-9, "{clip:?}");
        assert!((clip.end_s.expect("an end") - (pass * 30.0 + 30.0) / 30.0).abs() < 1e-9, "{clip:?}");
    }
}

#[test]
fn a_sequence_with_a_duration_in_a_loop_plays_its_span_in_every_pass() {
    let clips = clips_over("loop-sequence-duration.tsx", 90);
    assert_eq!(clips.len(), 3, "{clips:?}");
    for (pass, clip) in clips.iter().enumerate() {
        let pass = pass as f64;
        assert!((clip.start_s - (pass * 30.0 + 10.0) / 30.0).abs() < 1e-9, "{clip:?}");
        assert!((clip.end_s.expect("an end") - (pass * 30.0 + 18.0) / 30.0).abs() < 1e-9, "{clip:?}");
    }
}

#[test]
fn a_loop_posts_only_the_passes_the_composition_fits_whatever_its_times() {
    let clips = clips_of("loop-many-passes.tsx", json!({}));
    assert_eq!(clips.len(), 100, "{clips:?}");
}

#[test]
fn a_loop_of_more_than_a_thousand_passes_is_refused_with_its_count() {
    let text = error_of("loop-cap.tsx", json!({}));
    assert!(text.contains("2000") && text.contains("1000"), "{text}");
}

#[test]
fn a_loop_refuses_a_sound_that_starts_after_its_pass_and_names_the_element() {
    let text = error_of("loop-late-sound.tsx", json!({}));
    assert!(text.contains("<Audio>") && text.contains("35") && text.contains("30"), "{text}");
}

#[test]
fn a_fade_out_on_a_looped_clip_with_a_trim_ends_at_the_end_of_the_window() {
    let clips = clips_of("fade-out-loop.tsx", json!({}));
    assert_eq!(clips.len(), 1, "{clips:?}");
    let clip = &clips[0];
    assert!(clip.looped, "{clip:?}");
    assert!(envelope_gain(&clip.envelope, 1.5) > 1.0 - 1e-6, "{:?}", clip.envelope);
    assert!(envelope_gain(&clip.envelope, 2.9) < 0.5, "{:?}", clip.envelope);
    assert!(envelope_gain(&clip.envelope, 2.99) < 0.05, "{:?}", clip.envelope);
}

#[test]
fn a_crossfade_fades_the_outgoing_clip_out_and_the_incoming_one_in_with_equal_power() {
    let clips = clips_of("crossfade.tsx", json!({}));
    assert_eq!(clips.len(), 2, "{clips:?}");
    let (outgoing, incoming) = (&clips[0], &clips[1]);
    let middle = std::f64::consts::FRAC_1_SQRT_2;
    assert!(envelope_gain(&outgoing.envelope, 5.0 / 30.0) > 1.0 - 1e-6, "{:?}", outgoing.envelope);
    assert!((envelope_gain(&outgoing.envelope, 20.0 / 30.0) - middle).abs() < 0.02, "{:?}", outgoing.envelope);
    assert!(envelope_gain(&outgoing.envelope, 30.0 / 30.0) < 1e-6, "{:?}", outgoing.envelope);
    assert!(envelope_gain(&incoming.envelope, 5.0 / 30.0) < 1e-6, "{:?}", incoming.envelope);
    assert!((envelope_gain(&incoming.envelope, 20.0 / 30.0) - middle).abs() < 0.02, "{:?}", incoming.envelope);
    assert!(envelope_gain(&incoming.envelope, 30.0 / 30.0) > 1.0 - 1e-6, "{:?}", incoming.envelope);
}

#[test]
fn a_fade_folds_into_an_envelope_that_starts_and_ends_silent() {
    let clips = clips_of("fade.tsx", json!({}));
    assert_eq!(clips.len(), 1);
    let clip = &clips[0];
    assert_eq!(clip.volume, 1.0, "a fade needs no volume of its own");
    assert!(envelope_gain(&clip.envelope, 0.0) < 1e-9, "{:?}", clip.envelope);
    assert!((envelope_gain(&clip.envelope, 0.5) - 1.0).abs() < 1e-6, "{:?}", clip.envelope);
    assert!(envelope_gain(&clip.envelope, 29.0 / 30.0) < 1e-6, "{:?}", clip.envelope);
}

#[test]
fn volume_goes_up_to_four_and_no_further() {
    let clips = clips_of("props.tsx", json!({ "volume": 4 }));
    assert_eq!(clips[0].volume, 4.0);
    let text = error_of("props.tsx", json!({ "volume": 4.5 }));
    assert!(text.contains("<Audio>") && text.contains("volume"), "{text}");
}

#[test]
fn the_sound_options_reach_the_clip_as_given() {
    let clips = clips_of(
        "props.tsx",
        json!({ "pan": -0.5, "playbackRate": 0.5, "pitch": 3, "lowpass": 8000, "highpass": 120 }),
    );
    let clip = &clips[0];
    assert_eq!((clip.pan, clip.playback_rate, clip.pitch_semitones), (-0.5, 0.5, 3.0));
    assert_eq!((clip.lowpass_hz, clip.highpass_hz), (Some(8000.0), Some(120.0)));
}

#[test]
fn a_sound_option_out_of_range_names_the_element_the_option_and_the_value() {
    for (patch, needle) in [
        (json!({ "pan": 2 }), "pan"),
        (json!({ "playbackRate": 200 }), "playbackRate"),
        (json!({ "audioStreamIndex": -1 }), "audioStreamIndex"),
        (json!({ "loopVolumeCurveBehavior": "bounce" }), "loopVolumeCurveBehavior"),
        (json!({ "duckUnderVoice": { "depthDb": 5 } }), "depthDb"),
        (json!({ "pitch": 13 }), "pitch"),
        (json!({ "lowpass": 0 }), "lowpass"),
        (json!({ "fadeIn": -1 }), "fadeIn"),
    ] {
        let text = error_of("props.tsx", patch.clone());
        assert!(text.contains("<Audio>") && text.contains(needle), "{patch}: {text}");
    }
}

fn mix_of(props: serde_json::Value) -> Vec<MixClip> {
    let mut driver = driver("props.tsx");
    driver.set_props(props).expect("sets props");
    driver.select(None).expect("selects");
    driver.step(0).expect("steps");
    driver.mix_clips()
}

#[test]
fn rates_beyond_half_and_double_reach_the_clip() {
    for rate in [0.25, 4.0] {
        let clips = clips_of("props.tsx", json!({ "playbackRate": rate }));
        assert_eq!(clips[0].playback_rate, rate);
    }
}

#[test]
fn the_mix_options_and_voice_ducking_reach_the_clip() {
    assert_eq!(mix_of(json!({}))[0].mix, ClipMix::default());
    let given = mix_of(json!({
        "preservePitch": false,
        "loopVolumeCurveBehavior": "repeat",
        "audioStreamIndex": 1,
        "voice": true,
    }));
    let mix = &given[0].mix;
    assert!(!mix.preserve_pitch && mix.voice && mix.stream_index == 1 && mix.duck.is_none(), "{mix:?}");
    assert_eq!(mix.loop_curve, LoopCurve::Repeat);
    assert_eq!(mix_of(json!({ "duckUnderVoice": true }))[0].mix.duck, Some(Duck::default()));
    let custom = mix_of(json!({ "duckUnderVoice": { "depthDb": -20, "release": 1.5 } }));
    assert_eq!(custom[0].mix.duck, Some(Duck { depth_db: -20.0, release_s: 1.5, ..Duck::default() }));
    assert_eq!(mix_of(json!({ "duckUnderVoice": false }))[0].mix.duck, None);
}

#[test]
fn a_composition_loudness_reaches_its_meta() {
    let mut driver = driver("loudness.tsx");
    assert_eq!(driver.select(None).expect("selects").loudness, Some(-14.0));
}

#[test]
fn a_loudness_outside_minus_seventy_to_minus_five_is_refused() {
    let bundle = compile(&fixture("loudness-invalid.tsx")).expect("compiles");
    let size = Size::new(Points(320.0), Points(180.0));
    let text = match Driver::start(&bundle, size, 1.0, ApproxTextEngine) {
        Ok(_) => panic!("a loudness of 3 is refused"),
        Err(error) => error.to_string(),
    };
    assert!(text.contains("loudness") && text.contains("-70"), "{text}");
}

fn have_ffmpeg() -> bool {
    Command::new(ffmpeg_binary()).arg("-version").output().map(|output| output.status.success()).unwrap_or(false)
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("supermotion-test-audio-{name}-")).tempdir().expect("a temp dir")
}

fn tone(dir: &Path, name: &str, frequency: f64, seconds: f64) -> PathBuf {
    let path = dir.join(name);
    let status = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("sine=frequency={frequency}:duration={seconds}"))
        .args(["-ac", "2", "-ar", "48000", "-c:a", "pcm_s16le"])
        .arg(&path)
        .status()
        .expect("ffmpeg runs");
    assert!(status.success(), "the tone is made");
    path
}

fn write_composition(dir: &Path, body: &str, frames: u32, loudness: Option<f64>) {
    let audio = loudness.map_or(String::new(), |lufs| format!(" audio={{{{ loudness: {lufs} }}}}"));
    let source = format!(
        "import {{ mount }} from \"nsh\";\nimport {{ AbsoluteFill, Audio, Composition }} from \"supermotion\";\n\nfunction Scene() {{\n  return <AbsoluteFill style={{{{ backgroundColor: \"#000000\" }}}}>{body}</AbsoluteFill>;\n}}\n\nmount(() => <Composition id=\"mix\" width={{320}} height={{180}} fps={{30}} durationInFrames={{{frames}}}{audio} component={{Scene}} />);\n"
    );
    std::fs::write(dir.join("video.tsx"), source).expect("writes the composition");
}

fn render_video(dir: &Path, output: &Path, frames: u32) {
    let mut job = RenderJob::new(dir.join("video.tsx"), output);
    job.frames = Some(FrameRange::new(0, frames - 1).expect("a range").into());
    render(&job, |_| {}).expect("renders");
}

fn max_volume(path: &Path, filter: &str) -> f64 {
    let output = Command::new(ffmpeg_binary())
        .args(["-hide_banner", "-nostats", "-i"])
        .arg(path)
        .args(["-map", "0:a", "-af"])
        .arg(format!("{filter},volumedetect"))
        .args(["-f", "null", "-"])
        .output()
        .expect("ffmpeg runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let line = stderr.lines().find(|line| line.contains("max_volume:")).expect("a max_volume line");
    line.split("max_volume:").nth(1).expect("a value").trim().trim_end_matches("dB").trim().parse().expect("a number")
}

fn mono_samples(path: &Path) -> Vec<f32> {
    let output = Command::new(ffmpeg_binary())
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-map", "0:a:0", "-ac", "1", "-ar", "48000", "-f", "f32le", "-"])
        .output()
        .expect("ffmpeg runs");
    output.stdout.as_chunks::<4>().0.iter().map(|bytes| f32::from_le_bytes(*bytes)).collect()
}

fn crossings(samples: &[f32]) -> usize {
    samples.windows(2).filter(|pair| (pair[0] < 0.0) != (pair[1] < 0.0)).count()
}

#[test]
fn a_loudness_target_normalizes_the_mix_within_half_a_unit() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("loudness");
    tone(dir.path(), "tone.wav", 440.0, 2.0);
    write_composition(dir.path(), r#"<Audio src="tone.wav" />"#, 60, Some(-14.0));
    let output = dir.path().join("loud.mp4");
    render_video(dir.path(), &output, 60);
    let integrated = integrated_lufs(&output);
    assert!((integrated + 14.0).abs() <= 0.5, "integrated loudness {integrated} LUFS");
}

fn integrated_lufs(path: &Path) -> f64 {
    let measured = Command::new(ffmpeg_binary())
        .args(["-hide_banner", "-nostats", "-i"])
        .arg(path)
        .args(["-map", "0:a", "-af", "ebur128=peak=true", "-f", "null", "-"])
        .output()
        .expect("ffmpeg runs");
    let stderr = String::from_utf8_lossy(&measured.stderr);
    let summary = stderr.split("Integrated loudness:").nth(1).expect("an integrated loudness summary");
    let line = summary.lines().find(|line| line.contains("I:")).expect("an I line");
    line.split("I:").nth(1).expect("a value").trim().trim_end_matches("LUFS").trim().parse().expect("a number")
}

#[test]
fn an_audio_only_render_is_normalized_to_the_composition_loudness() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("audio-only-loudness");
    tone(dir.path(), "tone.wav", 440.0, 2.0);
    write_composition(dir.path(), r#"<Audio src="tone.wav" />"#, 60, Some(-14.0));
    let output = dir.path().join("loud.wav");
    render_audio(&RenderJob::new(dir.path().join("video.tsx"), &output)).expect("renders the sound");
    let integrated = integrated_lufs(&output);
    assert!((integrated + 14.0).abs() <= 0.5, "integrated loudness {integrated} LUFS");
}

#[test]
fn an_audio_only_render_writes_only_its_frame_range() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("audio-only-range");
    tone(dir.path(), "tone.wav", 440.0, 3.0);
    write_composition(dir.path(), r#"<Audio src="tone.wav" from={45} />"#, 90, None);
    let output = dir.path().join("range.wav");
    let mut job = RenderJob::new(dir.path().join("video.tsx"), &output);
    job.frames = Some(FrameRange::new(30, 59).expect("a range").into());
    let summary = render_audio(&job).expect("renders the range");
    assert!((summary.duration_s - 1.0).abs() < 1e-9, "{}", summary.duration_s);
    let samples = mono_samples(&output);
    assert!((samples.len() as f64 - 48_000.0).abs() < 480.0, "one second of sound: {}", samples.len());
    let quiet = samples[..23_000].iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    let loud = samples[25_000..47_000].iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    assert!(quiet < 1e-4 && loud > 0.05, "silent until frame 45, then the tone: {quiet} {loud}");
}

#[test]
fn a_loudness_target_on_a_mix_shorter_than_a_gating_block_still_renders_its_sound() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("short-loudness");
    tone(dir.path(), "tone.wav", 440.0, 0.3);
    write_composition(dir.path(), r#"<Audio src="tone.wav" />"#, 10, Some(-14.0));
    let output = dir.path().join("short.mp4");
    render_video(dir.path(), &output, 10);
    assert!(max_volume(&output, "anull") > -30.0, "the short mix keeps its sound");
}

#[test]
fn a_hard_pan_sends_the_sound_to_one_side() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("pan");
    tone(dir.path(), "tone.wav", 440.0, 1.0);
    write_composition(dir.path(), r#"<Audio src="tone.wav" pan={-1} />"#, 30, None);
    let output = dir.path().join("panned.mp4");
    render_video(dir.path(), &output, 30);
    let left = max_volume(&output, "pan=mono|c0=c0");
    let right = max_volume(&output, "pan=mono|c0=c1");
    assert!(left > -20.0 && right < left - 30.0, "left {left} dB, right {right} dB");
}

#[test]
fn a_playback_rate_shortens_the_sound_and_a_pitch_keeps_its_length() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("speed");
    let source = tone(dir.path(), "tone.wav", 440.0, 2.0);
    let fast = dir.path().join("fast.m4a");
    let mut doubled = AudioInput::new(&source);
    doubled.playback_rate = 2.0;
    nsh_media::encode_audio(&fast, &[doubled], 2.0, None, None, || false).expect("encodes");
    let length = mono_samples(&fast).len() as f64;
    assert!((length - 48_000.0).abs() < 4_800.0, "two source seconds at 2x end after one second: {length}");
    assert!(max_volume(&fast, "atrim=end=0.8") > -30.0, "the sound plays through the first second");

    let shifted = dir.path().join("shifted.m4a");
    let mut octave = AudioInput::new(&source);
    octave.pitch_semitones = 12.0;
    nsh_media::encode_audio(&shifted, &[octave], 2.0, None, None, || false).expect("encodes");
    let samples = mono_samples(&shifted);
    assert!((samples.len() as f64 - 96_000.0).abs() < 4_800.0, "the length is kept: {}", samples.len());
    let up = crossings(&samples) as f64;
    assert!((up - 3_520.0).abs() < 176.0, "an octave up doubles the 440 Hz crossings: {up}");
}

fn rms(samples: &[f32]) -> f64 {
    (samples.iter().map(|sample| f64::from(*sample).powi(2)).sum::<f64>() / samples.len() as f64).sqrt()
}

#[test]
fn music_under_a_voice_ducks_by_its_depth_in_an_ffmpeg_render() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("ducking");
    tone(dir.path(), "music.wav", 440.0, 3.0);
    let status = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "1"])
        .arg(dir.path().join("voice.wav"))
        .status()
        .expect("ffmpeg runs");
    assert!(status.success());
    write_composition(
        dir.path(),
        r#"<Audio src="music.wav" duckUnderVoice /><Audio src="voice.wav" voice from={30} trimEnd={0.5} />"#,
        90,
        None,
    );
    let output = dir.path().join("ducked.wav");
    render_audio(&RenderJob::new(dir.path().join("video.tsx"), &output)).expect("renders the sound");
    let samples = mono_samples(&output);
    let open = rms(&samples[4_800..24_000]);
    let ducked = rms(&samples[52_800..67_200]);
    let decibels = 20.0 * (ducked / open).log10();
    assert!((decibels + 12.0).abs() < 0.5, "the music sits 12 dB down under the voice: {decibels:.2} dB");
    let back = rms(&samples[124_800..139_200]);
    assert!((20.0 * (back / open).log10()).abs() < 0.5, "the music comes back after the release");
}

#[test]
fn a_quarter_speed_tape_and_a_second_stream_render_through_ffmpeg() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("tape");
    let status = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=1"])
        .args(["-f", "lavfi", "-i", "sine=frequency=1760:duration=1", "-map", "0:a", "-map", "1:a", "-c:a", "aac"])
        .arg(dir.path().join("two.m4a"))
        .status()
        .expect("ffmpeg runs");
    assert!(status.success());
    write_composition(
        dir.path(),
        r#"<Audio src="two.m4a" audioStreamIndex={1} playbackRate={0.25} preservePitch={false} />"#,
        60,
        None,
    );
    let output = dir.path().join("tape.wav");
    render_audio(&RenderJob::new(dir.path().join("video.tsx"), &output)).expect("renders the sound");
    let samples = mono_samples(&output);
    let crossings = crossings(&samples[4_800..91_200]) as f64;
    assert!((crossings - 2.0 * 440.0 * 1.8).abs() < 40.0, "1760 Hz at quarter tape speed is 440 Hz: {crossings}");
}

#[test]
fn unknown_duck_under_voice_keys_fail_naming_valid_options() {
    let dir = scratch("bad-duck-key");
    tone(dir.path(), "music.wav", 440.0, 1.0);
    write_composition(
        dir.path(),
        r#"<Audio src="music.wav" duckUnderVoice={{ amountDb: -10 } as Record<string, number>} />"#,
        30,
        None,
    );
    let output = dir.path().join("bad.wav");
    let error = render_audio(&RenderJob::new(dir.path().join("video.tsx"), &output))
        .expect_err("unknown duckUnderVoice key is refused");
    let text = error.to_string();
    assert!(text.contains("amountDb") && text.contains("depthDb"), "{text}");
}

#[test]
fn audio_pass_preserves_audio_inside_visual_containers() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("audio-pass-containers");
    tone(dir.path(), "music.wav", 440.0, 1.0);
    let source = r##"import { mount } from "nsh";
import { AbsoluteFill, BarChart, Captions, Code, CodeWindow, Composition, Effects, Fx, Glass, Narration, Svg, Tex, WorldMap } from "supermotion";

const SVG = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect width="100" height="100" fill="#ff0000"/></svg>';

function Scene() {
  return (
    <AbsoluteFill>
      <Effects chain={[Fx.tint({ color: "#00ff00", amount: 0.5 })]}>
        <Glass>
          <CodeWindow title="demo.tsx" theme="auto" status="ok">
            <Narration src="music.wav" />
            <Code source="const x = 1;" lang="tsx" theme="auto" />
            <BarChart width={418} height={272} categories={["A", "B"]} series={[{ name: "S", values: [1, 2] }]} />
            <WorldMap width={400} height={200} highlight={{ SG: "#ff0000" }} />
            <Tex>{"x^2"}</Tex>
            <Captions words={[{ text: "Hi", startMs: 0, endMs: 500 }]} />
            <Svg src={SVG} width={50} height={50} />
          </CodeWindow>
        </Glass>
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={640} height={360} fps={30} durationInFrames={30} component={Scene} />);
"##;
    std::fs::write(dir.path().join("video.tsx"), source).expect("writes composition");
    let output = dir.path().join("out.wav");
    render_audio(&RenderJob::new(dir.path().join("video.tsx"), &output)).expect("renders audio from inside containers");
    let samples = mono_samples(&output);
    let level = rms(&samples[4_800..24_000]);
    assert!(
        level > 0.05,
        "audio inside Effects/Glass/CodeWindow is preserved during audio pass: rms={level}, len={}",
        samples.len()
    );
}
