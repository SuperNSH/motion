use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use nsh_core::{ApproxTextEngine, Points, Size};
use nsh_media::LoopCurve;
#[cfg(unix)]
use serde_json::Value;
use serde_json::json;
use supermotion::{Driver, StillJob, compile, compositions, render_still};

struct Picture {
    width: usize,
    channels: usize,
    pixels: Vec<u8>,
}

impl Picture {
    fn rgb(&self, x: usize, y: usize) -> [u8; 3] {
        let offset = (y * self.width + x) * self.channels;
        [self.pixels[offset], self.pixels[offset + 1], self.pixels[offset + 2]]
    }
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/voice").join(name)
}

fn scratch() -> tempfile::TempDir {
    tempfile::Builder::new().prefix("supermotion-test-voice-").tempdir().expect("a temp dir")
}

fn cli(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_supermotion")).current_dir(dir).args(args).output().expect("the CLI starts")
}

fn words_of(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

fn write_script(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).expect("the script is written");
}

#[cfg(unix)]
fn fake_engine(dir: &Path) -> String {
    std::fs::copy(fixture("tone.wav"), dir.join("tone.wav")).expect("the tone is copied");
    let script = "#!/bin/sh\nprintf '%s|%s\\n' \"$2\" \"$3\" >> \"$1\"\ncp \"$(dirname \"$0\")/tone.wav\" \"$4\"\n";
    std::fs::write(dir.join("fake-engine.sh"), script).expect("the fake engine is written");
    format!("sh {}/fake-engine.sh {}/calls.log {{voice}} {{text}} {{out}}", dir.display(), dir.display())
}

#[cfg(unix)]
fn calls(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join("calls.log")).unwrap_or_default().lines().map(str::to_owned).collect()
}

#[cfg(unix)]
fn timings_of(dir: &Path) -> Value {
    let text = std::fs::read_to_string(dir.join("voice.json")).expect("the timings are written");
    serde_json::from_str(&text).expect("the timings are JSON")
}

#[cfg(unix)]
#[test]
fn scenes_are_joined_with_pauses_and_timed_from_the_audio() {
    let dir = scratch();
    let template = fake_engine(dir.path());
    write_script(dir.path(), "talk.txt", "Hello there, friend.\n\nSecond scene here.\n");
    let output =
        cli(dir.path(), &["voice", "talk.txt", "-o", "voice.wav", "--engine", "command", "--command", &template]);
    assert!(output.status.success(), "{}", words_of(&output));
    assert_eq!(calls(dir.path()), ["|Hello there, friend.", "|Second scene here."]);
    let timings = timings_of(dir.path());
    let duration = timings["duration"].as_f64().expect("a duration");
    assert!((duration - 1.1).abs() < 0.01, "0.3 s, a 0.5 s pause and 0.3 s: {timings}");
    let scenes = timings["scenes"].as_array().expect("scenes");
    assert_eq!(scenes.len(), 2);
    assert_eq!(scenes[0]["id"], "scene-1");
    let second_start = scenes[1]["start"].as_f64().expect("a start");
    assert!((second_start - 0.8).abs() < 0.01, "{timings}");
    let words = scenes[0]["words"].as_array().expect("words");
    assert_eq!(words.len(), 3, "{timings}");
    assert_eq!(words[0]["text"], "Hello");
    assert_eq!(words[0]["startMs"], 0);
    let wav = std::fs::read(dir.path().join("voice.wav")).expect("the WAV");
    assert_eq!(&wav[0..4], b"RIFF");
    assert_eq!(wav.len(), 44 + 52_800 * 2, "48 kHz mono 16-bit for 1.1 s");
}

#[cfg(unix)]
#[test]
fn a_json_scene_sets_its_pause_and_its_voice_reaches_the_engine() {
    let dir = scratch();
    let template = fake_engine(dir.path());
    write_script(
        dir.path(),
        "talk.json",
        r#"[{"id":"one","text":"First line.","pauseAfter":2},{"id":"two","text":"Second line.","voice":"Alex"}]"#,
    );
    let output =
        cli(dir.path(), &["voice", "talk.json", "-o", "voice.wav", "--engine", "command", "--command", &template]);
    assert!(output.status.success(), "{}", words_of(&output));
    assert_eq!(calls(dir.path()), ["|First line.", "Alex|Second line."]);
    let timings = timings_of(dir.path());
    let scenes = timings["scenes"].as_array().expect("scenes");
    assert_eq!(scenes[0]["id"], "one");
    let second_start = scenes[1]["start"].as_f64().expect("a start");
    assert!((second_start - 2.3).abs() < 0.01, "0.3 s, then the 2 s pause: {timings}");
}

#[cfg(unix)]
#[test]
fn an_unchanged_scene_is_read_from_the_cache_and_not_synthesised_again() {
    let dir = scratch();
    let template = fake_engine(dir.path());
    write_script(dir.path(), "talk.txt", "Cached line here.\n");
    let run =
        || cli(dir.path(), &["voice", "talk.txt", "-o", "voice.wav", "--engine", "command", "--command", &template]);
    let first = run();
    assert!(first.status.success(), "{}", words_of(&first));
    assert!(words_of(&first).contains("0 from the cache"), "{}", words_of(&first));
    let fresh_wav = std::fs::read(dir.path().join("voice.wav")).expect("the first WAV");
    let second = run();
    assert!(second.status.success(), "{}", words_of(&second));
    assert!(words_of(&second).contains("1 from the cache"), "{}", words_of(&second));
    assert_eq!(calls(dir.path()), ["|Cached line here."]);
    let cached_wav = std::fs::read(dir.path().join("voice.wav")).expect("the second WAV");
    assert_eq!(cached_wav, fresh_wav, "a scene from the cache gives the same WAV as a fresh one");
    let entries: Vec<String> = std::fs::read_dir(dir.path().join(".supermotion/voice-cache"))
        .expect("the cache lives in .supermotion")
        .map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert!(entries[0].ends_with(".wav") && !entries[0].ends_with(".synth.wav"), "{entries:?}");
}

#[cfg(unix)]
#[test]
fn a_failed_engine_run_leaves_no_audio_behind_in_the_cache() {
    let dir = scratch();
    std::fs::copy(fixture("tone.wav"), dir.path().join("tone.wav")).expect("the tone is copied");
    let script = "#!/bin/sh\ncp \"$(dirname \"$0\")/tone.wav\" \"$3\"\nexit 3\n";
    std::fs::write(dir.path().join("failing-engine.sh"), script).expect("the failing engine is written");
    let template = format!("sh {}/failing-engine.sh {{voice}} {{text}} {{out}}", dir.path().display());
    write_script(dir.path(), "talk.txt", "This engine fails.\n");
    let output =
        cli(dir.path(), &["voice", "talk.txt", "-o", "voice.wav", "--engine", "command", "--command", &template]);
    assert!(!output.status.success());
    assert!(!dir.path().join("voice.wav").exists());
    let leftovers = std::fs::read_dir(dir.path().join(".supermotion/voice-cache"))
        .expect("the cache lives in .supermotion")
        .count();
    assert_eq!(leftovers, 0, "a failed run must not leave its raw audio in the cache");
}

#[test]
fn the_wav_and_the_timings_must_be_other_files_than_the_script() {
    let dir = scratch();
    write_script(dir.path(), "talk.txt", "Words here.\n");
    let over_script = cli(dir.path(), &["voice", "talk.txt", "-o", "talk.txt"]);
    assert!(!over_script.status.success());
    assert!(words_of(&over_script).contains("is the script"), "{}", words_of(&over_script));
    let timings_over_script = cli(dir.path(), &["voice", "talk.txt", "-o", "voice.wav", "--timings", "./talk.txt"]);
    assert!(!timings_over_script.status.success());
    assert!(words_of(&timings_over_script).contains("is the script"), "{}", words_of(&timings_over_script));
    let same_file = cli(dir.path(), &["voice", "talk.txt", "-o", "voice.json", "--timings", "voice.json"]);
    assert!(!same_file.status.success());
    assert!(words_of(&same_file).contains("same file"), "{}", words_of(&same_file));
    assert_eq!(std::fs::read_to_string(dir.path().join("talk.txt")).expect("the script"), "Words here.\n");
    assert!(!dir.path().join("voice.wav").exists());
}

#[cfg(unix)]
#[test]
fn a_symlink_to_the_script_is_refused_as_the_output() {
    let dir = scratch();
    write_script(dir.path(), "talk.txt", "Words here.\n");
    std::os::unix::fs::symlink(dir.path().join("talk.txt"), dir.path().join("link.txt")).expect("the symlink is made");
    let output = cli(dir.path(), &["voice", "talk.txt", "-o", "link.txt"]);
    assert!(!output.status.success());
    assert!(words_of(&output).contains("is the script"), "{}", words_of(&output));
    assert_eq!(std::fs::read_to_string(dir.path().join("talk.txt")).expect("the script"), "Words here.\n");
}

#[test]
fn a_script_is_not_overwritten_by_default_timings_that_differ_only_in_case() {
    let dir = scratch();
    let script = r#"[{"id":"a","text":"Words here."}]"#;
    write_script(dir.path(), "Talk.JSON", script);
    if !dir.path().join("talk.json").exists() {
        return;
    }
    let output = cli(dir.path(), &["voice", "Talk.JSON", "-o", "talk.wav"]);
    assert!(!output.status.success());
    assert!(words_of(&output).contains("is the script"), "{}", words_of(&output));
    assert_eq!(std::fs::read_to_string(dir.path().join("Talk.JSON")).expect("the script"), script);
}

#[cfg(target_os = "macos")]
#[test]
fn say_takes_a_listed_voice_by_its_short_name_in_any_case() {
    let dir = scratch();
    write_script(dir.path(), "talk.txt", "Words here.\n");
    let output = cli(dir.path(), &["voice", "talk.txt", "-o", "voice.wav", "--engine", "say", "--voice", "samantha"]);
    assert!(output.status.success(), "{}", words_of(&output));
    assert!(dir.path().join("voice.wav").is_file());
}

#[cfg(target_os = "macos")]
#[test]
fn say_refuses_a_voice_it_does_not_have_before_it_writes_anything() {
    let dir = scratch();
    write_script(dir.path(), "talk.txt", "Words here.\n");
    let output =
        cli(dir.path(), &["voice", "talk.txt", "-o", "voice.wav", "--engine", "say", "--voice", "NoSuchVoiceXyz"]);
    assert!(!output.status.success());
    assert!(words_of(&output).contains("NoSuchVoiceXyz"), "{}", words_of(&output));
    assert!(!dir.path().join("voice.wav").exists());
}

#[cfg(unix)]
#[test]
fn text_with_quotes_and_command_substitution_reaches_the_engine_as_plain_text() {
    let dir = scratch();
    let template = fake_engine(dir.path());
    let line = r#"He said "hi"; then $(touch pwned) and more ok."#;
    write_script(dir.path(), "talk.txt", &format!("{line}\n"));
    let output =
        cli(dir.path(), &["voice", "talk.txt", "-o", "voice.wav", "--engine", "command", "--command", &template]);
    assert!(output.status.success(), "{}", words_of(&output));
    assert_eq!(calls(dir.path()), [format!("|{line}")]);
    assert!(!dir.path().join("pwned").exists(), "the text was run as a command");
}

#[test]
fn a_rate_outside_the_engines_range_is_refused_before_anything_is_written() {
    let dir = scratch();
    write_script(dir.path(), "talk.txt", "Words here.\n");
    let output = cli(dir.path(), &["voice", "talk.txt", "-o", "voice.wav", "--rate", "5"]);
    assert!(!output.status.success());
    assert!(words_of(&output).contains("from 50 to 600"), "{}", words_of(&output));
    assert!(!dir.path().join("voice.wav").exists());
}

#[test]
fn auto_without_a_speech_tool_names_the_way_out() {
    let dir = scratch();
    write_script(dir.path(), "talk.txt", "Words here.\n");
    let output = Command::new(env!("CARGO_BIN_EXE_supermotion"))
        .current_dir(dir.path())
        .env("PATH", "")
        .args(["voice", "talk.txt", "-o", "voice.wav"])
        .output()
        .expect("the CLI starts");
    assert!(!output.status.success());
    assert!(words_of(&output).contains("--engine command"), "{}", words_of(&output));
}

#[cfg(unix)]
#[test]
fn whisper_words_become_captions_in_each_format() {
    let dir = scratch();
    std::fs::copy(fixture("tone.wav"), dir.path().join("audio.wav")).expect("the audio is copied");
    std::fs::copy(fixture("whisper-cli.json"), dir.path().join("whisper-cli.json")).expect("the transcript is copied");
    let script = "#!/bin/sh\ncp \"$(dirname \"$0\")/whisper-cli.json\" \"$2\"\n";
    std::fs::write(dir.path().join("fake-transcriber.sh"), script).expect("the fake transcriber is written");
    let template = format!("sh {}/fake-transcriber.sh {{audio}} {{out}}", dir.path().display());
    let srt = cli(
        dir.path(),
        &["transcribe", "audio.wav", "-o", "captions.srt", "--engine", "command", "--command", &template],
    );
    assert!(srt.status.success(), "{}", words_of(&srt));
    let text = std::fs::read_to_string(dir.path().join("captions.srt")).expect("the SRT");
    assert!(text.contains("1\n00:00:00,120 --> 00:00:01,100\nHello world,\n"), "{text}");
    assert!(text.contains("2\n00:00:02,000 --> 00:00:02,600\nagain.\n"), "{text}");
    let vtt = cli(
        dir.path(),
        &["transcribe", "audio.wav", "-o", "captions.vtt", "--engine", "command", "--command", &template],
    );
    assert!(vtt.status.success(), "{}", words_of(&vtt));
    let text = std::fs::read_to_string(dir.path().join("captions.vtt")).expect("the WebVTT");
    assert!(text.starts_with("WEBVTT\n\n00:00:00.120 --> 00:00:01.100\n"), "{text}");
    let json = cli(
        dir.path(),
        &["transcribe", "audio.wav", "-o", "captions.json", "--engine", "command", "--command", &template],
    );
    assert!(json.status.success(), "{}", words_of(&json));
    let words: Value = serde_json::from_str(&std::fs::read_to_string(dir.path().join("captions.json")).expect("JSON"))
        .expect("the captions are JSON");
    assert_eq!(
        words,
        json!([
            {"text": "Hello", "startMs": 120, "endMs": 540},
            {"text": "world,", "startMs": 540, "endMs": 1100},
            {"text": "again.", "startMs": 2000, "endMs": 2600},
        ])
    );
}

#[test]
fn transcribe_without_a_transcriber_names_both_and_writes_nothing() {
    let dir = scratch();
    let audio = fixture("tone.wav");
    let output = Command::new(env!("CARGO_BIN_EXE_supermotion"))
        .current_dir(dir.path())
        .env("PATH", "")
        .args(["transcribe", audio.to_str().expect("a UTF-8 path"), "-o", "captions.json"])
        .output()
        .expect("the CLI starts");
    assert!(!output.status.success());
    let text = words_of(&output);
    assert!(text.contains("whisper-cli") && text.contains("openai whisper"), "{text}");
    assert!(!dir.path().join("captions.json").exists());
}

fn still(frame: u32, src: &Path) -> Picture {
    let dir = scratch();
    let out = dir.path().join("frame.png");
    let mut job = StillJob::new(fixture("narration.tsx"), &out);
    job.composition = Some("narration".to_owned());
    job.frame = frame;
    job.props = Some(json!({ "src": src.display().to_string() }));
    render_still(&job).expect("the still renders");
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&out).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let (width, height) = (reader.info().width as usize, reader.info().height as usize);
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    reader.next_frame(&mut pixels).expect("pixels");
    let channels = pixels.len() / (width * height);
    Picture { width, channels, pixels }
}

fn is_red(colour: [u8; 3]) -> bool {
    colour[0] > 200 && colour[1] < 60 && colour[2] < 60
}

fn is_green(colour: [u8; 3]) -> bool {
    colour[1] > 200 && colour[0] < 60 && colour[2] < 60
}

#[test]
fn each_narration_scene_mounts_only_in_its_own_frames() {
    let src = fixture("tone.wav");
    let red_box = (200, 200);
    let green_box = (500, 200);
    let first = still(0, &src);
    assert!(is_red(first.rgb(red_box.0, red_box.1)), "scene a shows at frame 0");
    assert!(!is_green(first.rgb(green_box.0, green_box.1)), "scene b waits for its frame");
    let last_of_a = still(29, &src);
    assert!(is_red(last_of_a.rgb(red_box.0, red_box.1)), "scene a runs through frame 29");
    assert!(!is_green(last_of_a.rgb(green_box.0, green_box.1)));
    let first_of_b = still(30, &src);
    assert!(is_green(first_of_b.rgb(green_box.0, green_box.1)), "scene b starts at frame 30 (1.0 s)");
    assert!(!is_red(first_of_b.rgb(red_box.0, red_box.1)), "scene a has ended");
    let end = still(59, &src);
    assert!(is_green(end.rgb(green_box.0, green_box.1)), "scene b runs through frame 59");
}

#[test]
fn the_voice_example_runs_as_long_as_its_narration() {
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/features/voice.tsx");
    let found = compositions(&example).expect("the example's compositions");
    let meta = found.iter().find(|meta| meta.id == "voice").expect("the voice composition");
    assert_eq!(meta.duration_in_frames, 91, "the 3.02 s narration rounds up to 91 frames");
}

#[test]
fn narration_duration_and_scene_sequence_size_their_compositions() {
    let found = compositions(&fixture("narration.tsx")).expect("the compositions");
    let length = |id: &str| {
        found.iter().find(|meta| meta.id == id).map(|meta| meta.duration_in_frames).expect("a composition by that id")
    };
    assert_eq!(length("narration-length"), 60, "2.0 s at 30 fps");
    assert_eq!(length("narration-series"), 70, "two 40-frame slots, the second starting at frame 30");
}

#[test]
fn narration_passes_its_mix_options_to_its_sound() {
    let bundle = compile(&fixture("narration-mix.tsx")).expect("compiles");
    let mut driver =
        Driver::start(&bundle, Size::new(Points(320.0), Points(180.0)), 1.0, ApproxTextEngine).expect("starts");
    driver.select(None).expect("selects");
    driver.step(0).expect("steps");
    let clips = driver.mix_clips();
    assert_eq!(clips.len(), 1, "one sound");
    let mix = &clips[0].mix;
    assert!(mix.voice && !mix.preserve_pitch, "{mix:?}");
    assert_eq!((mix.stream_index, mix.loop_curve), (1, LoopCurve::Repeat));
    assert_eq!(mix.duck.map(|duck| duck.depth_db), Some(-6.0));
}

#[test]
fn narration_defaults_voice_to_true_and_allows_omitting_timings() {
    let bundle = compile(&fixture("narration-bare.tsx")).expect("compiles");
    let mut driver =
        Driver::start(&bundle, Size::new(Points(320.0), Points(180.0)), 1.0, ApproxTextEngine).expect("starts");
    driver.select(Some("bare")).expect("selects bare");
    driver.step(0).expect("steps bare");
    let clips = driver.mix_clips();
    assert_eq!(clips.len(), 1, "one narration clip");
    assert!(clips[0].mix.voice, "Narration defaults voice to true");

    let mut non_voice =
        Driver::start(&bundle, Size::new(Points(320.0), Points(180.0)), 1.0, ApproxTextEngine).expect("starts");
    non_voice.select(Some("non-voice")).expect("selects non-voice");
    non_voice.step(0).expect("steps non-voice");
    let non_voice_clips = non_voice.mix_clips();
    assert_eq!(non_voice_clips.len(), 1, "one clip");
    assert!(!non_voice_clips[0].mix.voice, "explicit voice={{false}} is respected");
}
