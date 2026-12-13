//! The driver's contract: compositions register, frames step on a manual
//! clock, sequences rebase and unmount, waits gate deterministically, and
//! separate drivers see the same batches.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use nsh_core::{
    ApproxTextEngine, Color, MountBatch, MountItem, Points, Size,
    animation::{AnimationOp, Animator},
};
use nsh_motion::{
    AudioClip, CompileOptions, DEFAULT_SEED, Driver, DriverOptions, Error, Extensions, MotionBlur, compile,
    compile_with,
};
use serde_json::json;

const WIDTH: f32 = 640.0;
const HEIGHT: f32 = 360.0;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn start(name: &str) -> Driver<ApproxTextEngine> {
    start_with(name, DriverOptions::default())
}

fn start_with(name: &str, options: DriverOptions) -> Driver<ApproxTextEngine> {
    let bundle = compile(&fixture(name)).expect("compiles");
    Driver::start_with(&bundle, Size::new(Points(WIDTH), Points(HEIGHT)), 1.0, ApproxTextEngine, options)
        .expect("starts")
}

fn texts(batches: &[MountBatch]) -> Vec<String> {
    let mut out = Vec::new();
    for batch in batches {
        for item in &batch.items {
            if let MountItem::Text { text, .. } = item {
                out.push(text.text.clone());
            }
        }
    }
    out
}

fn images(batches: &[MountBatch]) -> usize {
    batches.iter().flat_map(|batch| batch.items.iter()).filter(|item| matches!(item, MountItem::Image { .. })).count()
}

fn step_texts(driver: &mut Driver<ApproxTextEngine>, frame: u32) -> Vec<String> {
    texts(&driver.step(frame).expect("steps").batches)
}

fn stream(driver: &mut Driver<ApproxTextEngine>, frames: u32) -> Vec<String> {
    (0..frames).map(|frame| format!("{:?}", driver.step(frame).expect("steps").batches)).collect()
}

/// The prelude's first `Math.random()` draw for `seed`, by the same xorshift32.
fn first_draw(seed: u64) -> f64 {
    let mut state = if seed == 0 { 0x9e37_79b9 } else { seed as u32 };
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    let first = f64::from(next());
    let second = f64::from(next() >> 11);
    (first * 2_097_152.0 + second) / 9_007_199_254_740_992.0
}

#[test]
fn composition_metadata_is_registered_at_mount() {
    let driver = start("basic.tsx");
    let compositions = driver.compositions();
    assert_eq!(compositions.len(), 1);
    let meta = &compositions[0];
    assert_eq!(meta.id, "main");
    assert_eq!((meta.width, meta.height), (640, 360));
    assert_eq!(meta.fps, 30.0);
    assert_eq!(meta.duration_in_frames, 60);
    assert_eq!(meta.seed, None);
    assert_eq!(meta.time(45), 1.5);
}

#[test]
fn img_passes_through_to_an_image_item() {
    let mut driver = start("basic.tsx");
    driver.select(None).expect("selects");
    let output = driver.step(0).expect("steps");
    assert_eq!(images(&output.batches), 1);
}

#[test]
fn a_composition_seed_reseeds_math_random() {
    let draw = |name: &str| -> String {
        let mut driver = start(name);
        driver.select(None).expect("selects");
        for frame in 0..3 {
            let texts = step_texts(&mut driver, frame);
            if frame == 3 - 1 {
                return texts.iter().find(|text| text.starts_with("r ")).expect("a draw").clone();
            }
        }
        unreachable!()
    };
    assert_ne!(draw("random.tsx"), draw("seed.tsx"));
    assert_eq!(draw("seed.tsx"), draw("seed.tsx"), "a seed is stable across drivers");
}

#[test]
fn frames_deliver_relative_offsets_and_sequences_mount_and_unmount() {
    let mut driver = start("basic.tsx");
    let meta = driver.select(None).expect("selects");
    assert_eq!(meta.id, "main");
    assert_eq!(driver.viewport(), Size::new(Points(WIDTH), Points(HEIGHT)));

    let mut mounted = Vec::new();
    for frame in 0..60 {
        let texts = step_texts(&mut driver, frame);
        let absolute = format!("hello frame {frame} of 60");
        assert!(texts.contains(&absolute), "frame {frame}: {texts:?}");
        let inside = texts.iter().find(|text| text.starts_with("inside ")).cloned();
        let expected = (10..30).contains(&frame).then(|| format!("inside {}", frame - 10));
        assert_eq!(inside, expected, "frame {frame}");
        let nested = texts.iter().find(|text| text.starts_with("nested ")).cloned();
        let expected = (15..20).contains(&frame).then(|| format!("nested {}", frame - 15));
        assert_eq!(nested, expected, "frame {frame}");
        if inside.is_some() {
            mounted.push(frame);
        }
    }
    assert_eq!(mounted, (10..30).collect::<Vec<_>>());
}

#[test]
fn a_sequence_rebases_component_children_but_not_inline_expressions() {
    let mut driver = start("sequence-inline.tsx");
    driver.select(None).expect("selects");
    for frame in 0..30 {
        let mut texts = step_texts(&mut driver, frame);
        texts.sort();
        let mut expected = if (20..30).contains(&frame) {
            // Only a component that calls the hook in its own body sees the local frame.
            vec![format!("root {frame}"), format!("child {}", frame - 20), format!("inline {frame}")]
        } else {
            vec![format!("root {frame}")]
        };
        expected.sort();
        assert_eq!(texts, expected, "frame {frame}");
    }
}

#[test]
fn math_helpers_are_pure_functions_of_the_frame() {
    let mut driver = start("math.tsx");
    driver.select(None).expect("selects");

    let mut spring = 0.0;
    let mut stretched = 0.0;
    let mut clamped = false;
    for frame in 0..=30 {
        let texts = step_texts(&mut driver, frame);
        match frame {
            0 => {
                assert!(texts.contains(&"interp 0".to_owned()), "{texts:?}");
                assert!(texts.contains(&"spring 0".to_owned()), "{texts:?}");
            }
            15 => {
                assert!(texts.contains(&"interp 25".to_owned()), "{texts:?}");
                assert!(texts.contains(&"bezier 0.5 stagger 30".to_owned()), "{texts:?}");
            }
            30 => assert!(texts.contains(&"interp 100".to_owned()), "{texts:?}"),
            _ => {}
        }
        let text = texts.iter().find(|text| text.starts_with("spring ")).expect("a spring").clone();
        spring = text.trim_start_matches("spring ").parse().expect("a number");
        // Overshoot clamping holds it at exactly 1, which emits no new Text
        // item once the text stops changing.
        if let Some(text) = texts.iter().find(|text| text.starts_with("springd ")) {
            stretched = text.trim_start_matches("springd ").parse().expect("a number");
            clamped |= stretched == 1.0;
        }
    }
    assert!(spring > 0.99 && spring < 1.01, "settled spring: {spring}");
    assert!(clamped, "overshoot clamping holds the peak at 1");
    // `durationInFrames` is exact at its end, not within the settle tolerance.
    assert_eq!(stretched, 1.0, "a stretched spring reaches the target");
}

#[test]
fn math_helpers_pass_their_own_checks() {
    let mut driver = start("math-check.tsx");
    driver.select(None).expect("selects");
    assert_eq!(step_texts(&mut driver, 0), ["ok"]);
}

#[test]
fn math_helpers_reject_inputs_they_cannot_evaluate() {
    let mut driver = start("invalid.tsx");
    driver.select(None).expect("selects");
    let text = step_texts(&mut driver, 0);
    assert_eq!(
        text,
        [concat!(
            "interpolate input: interpolate: input must be a finite number\n",
            "interpolate range: interpolate: inputRange values must be finite\n",
            "bezier x: Easing.bezier: x1 and x2 must be finite and between 0 and 1\n",
            "bezier y: Easing.bezier: y1 and y2 must be finite\n",
            "spring frame: spring: frame must be a finite number\n",
            "spring mass: spring: config.mass must be finite and positive\n",
            "spring stiffness: spring: config.stiffness must be finite and positive\n",
            "spring duration: spring: durationInFrames must be finite and positive",
        )]
    );
}

#[test]
fn separate_drivers_produce_identical_batch_streams() {
    let mut first = start("random.tsx");
    first.select(None).expect("selects");
    let left = stream(&mut first, 40);

    let mut second = start("random.tsx");
    second.select(None).expect("selects");
    let right = stream(&mut second, 40);

    assert_eq!(left, right, "two drivers diverged");
    // Math.random is seeded, so the stream is not the constant one.
    assert!(left[0].contains("r 0."), "seeded draw: {}", left[0]);
}

#[test]
fn the_prelude_seeds_math_random_before_the_app_module() {
    let mut driver = start("prelude.tsx");
    driver.select(None).expect("selects");
    let expected = format!("r {} f 0", first_draw(DEFAULT_SEED));
    assert_eq!(step_texts(&mut driver, 0), [expected]);
}

#[test]
fn a_throwing_component_reports_its_app_source_line() {
    let mut driver = start("throw.tsx");
    let error = match driver.select(None) {
        Ok(_) => driver.step(0).expect_err("the scene throws"),
        Err(error) => error,
    };
    // The source map follows the prelude: the frame is the app's line, not
    // one shifted by the prelude's ten.
    let message = error.to_string();
    assert!(message.contains("throw.tsx:5:"), "{message}");
}

#[test]
fn delay_render_holds_the_frame_until_continue_render() {
    let mut driver = start("delay.tsx");
    // Registered at mount and still open: starting does not gate frames.
    assert_eq!(driver.pending_delays(), ["test-load"]);
    // Selecting gates until the timeout releases the handle.
    driver.select(None).expect("selects");
    assert!(driver.pending_delays().is_empty());

    let texts = step_texts(&mut driver, 0);
    assert!(texts.contains(&"ready 0".to_owned()), "{texts:?}");
}

#[test]
fn an_unreleased_delay_render_times_out() {
    let mut driver = start("hang.tsx");
    driver.set_delay_timeout(Duration::from_millis(100));
    let error = driver.select(None).expect_err("the gate times out");
    match error {
        Error::DelayRenderTimeout { labels, .. } => assert_eq!(labels, ["never"]),
        other => panic!("unexpected error: {other}"),
    }
}

#[test]
fn one_released_handle_does_not_release_another() {
    let mut driver = start("two-hang.tsx");
    driver.set_delay_timeout(Duration::from_millis(200));
    let error = driver.select(None).expect_err("the `never` handle still holds");
    match error {
        Error::DelayRenderTimeout { labels, .. } => assert_eq!(labels, ["never"]),
        other => panic!("unexpected error: {other}"),
    }
}

#[test]
fn a_delay_render_can_be_released_from_a_frame_callback() {
    let mut driver = start("raf.tsx");
    assert_eq!(driver.pending_delays(), ["raf-release"]);
    driver.select(None).expect("the frame callback releases the handle");
    assert!(driver.pending_delays().is_empty());
    assert_eq!(step_texts(&mut driver, 0), ["ready 0"]);
}

#[test]
fn an_app_error_ends_a_gated_frame_at_once() {
    let mut driver = start("error-gate.tsx");
    driver.set_delay_timeout(Duration::from_secs(30));
    let started = Instant::now();
    let error = driver.select(None).expect_err("the scene throws");
    assert!(started.elapsed() < Duration::from_secs(5), "the error is not waited out");
    assert_eq!(error.code(), "ERR_MOTION_ENGINE");
    assert!(error.to_string().contains("gate boom"), "{error}");
}

#[test]
fn a_delay_render_gate_shifts_the_clock_once_and_frames_stay_even() {
    let mut driver = start("gated-timer.tsx");
    let started = Instant::now();
    driver.select(None).expect("selects");
    assert!(started.elapsed() < Duration::from_secs(5), "the gate jumps to the release timer");
    // The 1 s handle ran the app's 200 ms timer during the wait; the clock
    // stands at the release when the frame renders.
    let texts = step_texts(&mut driver, 0);
    assert_eq!(texts.last().map(String::as_str), Some("t true f 0 p 200.000"), "{texts:?}");
    // Frames are exactly one interval apart after the gate, not stuck on it.
    assert_eq!(step_texts(&mut driver, 1), ["t true f 1 p 1033.333"]);
    assert_eq!(step_texts(&mut driver, 2), ["t true f 2 p 1066.667"]);
}

#[test]
fn a_timer_fires_on_the_frame_whose_time_reaches_it() {
    let mut driver = start("timer.tsx");
    driver.select(None).expect("selects");
    for frame in 0..6 {
        let texts = step_texts(&mut driver, frame);
        assert!(texts[0].starts_with(&format!("t false f {frame} ")), "frame {frame}: {texts:?}");
    }
    // The 200 ms timer fires while the clock moves to frame 6: its commit
    // reads frame 5, then the frame message re-renders at frame 6.
    let texts = step_texts(&mut driver, 6);
    assert_eq!(texts.last().map(String::as_str), Some("t true f 6 p 200.000"), "{texts:?}");
    assert_eq!(step_texts(&mut driver, 7), ["t true f 7 p 233.333"]);
}

#[test]
fn the_ready_hook_waits_in_real_time_without_moving_the_clock() {
    let mut driver = start("clock.tsx");
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let deadline = Instant::now() + Duration::from_millis(20);
    driver.set_ready_hook(move || {
        seen.fetch_add(1, Ordering::Relaxed);
        Instant::now() >= deadline
    });
    driver.select(None).expect("selects");
    // The hook held selection for 20 ms of real time; the video clock did
    // not move, so frame 0 is still at 0.
    assert_eq!(step_texts(&mut driver, 0), ["f 0 p 0.000"]);
    assert_eq!(step_texts(&mut driver, 1), ["f 1 p 33.333"]);
    assert_eq!(step_texts(&mut driver, 2), ["f 2 p 66.667"]);
    let calls = calls.load(Ordering::Relaxed);
    assert!(calls > 1, "the hook was checked again: {calls}");
    assert!(calls < 400, "the hook is polled, not spun: {calls} calls");
}

#[test]
fn more_than_eight_chained_animation_finishes_feed_back_in_one_tick() {
    let mut driver = start("chain.tsx");
    driver.select(None).expect("selects");
    let mut texts = Vec::new();
    for frame in 0..4 {
        texts = step_texts(&mut driver, frame);
    }
    // Twelve zero-duration timings resolved at t = 0, so the 100 ms timing
    // started at 0 and ended at 100 ms (frame 3), not a frame later.
    assert_eq!(texts.last().map(String::as_str), Some("done 13 f 3"), "{texts:?}");
}

#[test]
fn a_caller_animator_reports_finishes_with_animation_tracking_off() {
    let options = DriverOptions { track_animations: false, ..DriverOptions::default() };
    let mut driver = start_with("chain.tsx", options);
    driver.select(None).expect("selects");
    let mut animator = Animator::default();
    let mut last = String::new();
    for frame in 0..20 {
        let output = driver.step(frame).expect("steps");
        for batch in &output.batches {
            for item in &batch.items {
                animator.apply(item);
            }
        }
        animator.tick(output.time);
        driver.report_finished(std::mem::take(&mut animator.finished)).expect("reports finishes");
        if let Some(text) = texts(&output.batches).into_iter().find(|text| text.starts_with("done ")) {
            last = text;
        }
    }
    // With tracking off the caller's ticks resolve the promises one frame
    // later, which the chain still completes in.
    assert!(last.starts_with("done 13 "), "the chain resolved: {last}");
}

#[test]
fn set_props_overrides_the_default_props_before_selection() {
    let mut driver = start("props.tsx");
    driver.select(None).expect("selects");
    assert_eq!(step_texts(&mut driver, 0), ["label default"]);

    let mut driver = start("props.tsx");
    driver.set_props(json!({ "label": "override" })).expect("sets props");
    driver.select(None).expect("selects");
    assert_eq!(step_texts(&mut driver, 0), ["label override"]);

    let mut driver = start("props.tsx");
    driver.select(None).expect("selects");
    let error = driver.set_props(json!({ "label": "late" })).expect_err("props come before selection");
    assert!(matches!(&error, Error::Composition(message) if message.contains("before")), "{error}");
}

#[test]
fn audio_clips_account_for_the_enclosing_sequence() {
    let mut driver = start("audio.tsx");
    driver.select(None).expect("selects");
    assert!(driver.audio_clips().is_empty());
    for frame in 0..=10 {
        driver.step(frame).expect("steps");
    }
    let clips = driver.audio_clips();
    assert_eq!(clips.len(), 1, "{clips:?}");
    let clip = &clips[0];
    assert_eq!(clip.src, "clip.wav");
    assert_eq!(clip.start_s, 0.5);
    assert_eq!(clip.end_s, Some(1.0));
    assert_eq!(clip.trim_start_s, 1.0);
    assert_eq!(clip.trim_end_s, Some(3.0));
    assert_eq!(clip.volume, 0.5);
}

#[test]
fn an_audio_clip_nsh_media_cannot_play_fails_at_registration() {
    for (patch, needle) in [
        (json!({ "trimStart": -1 }), "trimStart"),
        (json!({ "trimEnd": 0 }), "trimEnd"),
        (json!({ "trimEnd": 0.5, "trimStart": 1 }), "trimEnd"),
        (json!({ "volume": 5 }), "volume"),
    ] {
        let mut driver = start("audio-invalid.tsx");
        driver.set_props(patch.clone()).expect("sets props");
        let error = driver.select(None).expect_err("the clip is rejected");
        assert!(error.to_string().contains(needle), "{patch}: {error}");
    }
}

fn volume_clip(mode: &str, looped: bool) -> AudioClip {
    let mut driver = start("audio-volume.tsx");
    driver.set_props(json!({ "mode": mode, "loop": looped })).expect("sets props");
    driver.select(None).expect("selects");
    driver.step(0).expect("steps");
    let mut clips = driver.audio_clips();
    assert_eq!(clips.len(), 1, "{clips:?}");
    clips.remove(0)
}

#[test]
fn a_linear_volume_function_posts_its_two_end_points() {
    let clip = volume_clip("fade", false);
    assert_eq!(clip.volume, 1.0);
    assert_eq!(clip.envelope.len(), 2, "{:?}", clip.envelope);
    assert_eq!(clip.envelope[0], (0.0, 0.0));
    let (time, gain) = clip.envelope[1];
    assert!((time - 999.0 / 30.0).abs() < 1e-9 && gain == 1.0, "{:?}", clip.envelope);
    assert!(!clip.looped);
}

#[test]
fn a_constant_volume_function_posts_a_plain_number() {
    let clip = volume_clip("constant", false);
    assert_eq!(clip.volume, 0.5);
    assert!(clip.envelope.is_empty(), "{:?}", clip.envelope);
}

#[test]
fn a_wild_volume_function_posts_between_30_and_64_points_and_a_loop() {
    let clip = volume_clip("wild", true);
    assert!(clip.looped);
    assert!((31..=64).contains(&clip.envelope.len()), "{}", clip.envelope.len());
    assert_eq!(clip.envelope[0].0, 0.0);
    assert!(clip.envelope.windows(2).all(|pair| pair[0].0 < pair[1].0), "{:?}", clip.envelope);
}

#[test]
fn a_sine_ducking_curve_is_followed_within_0_05_at_every_frame() {
    let clip = volume_clip("sine", false);
    assert!(clip.envelope.len() <= 64, "{}", clip.envelope.len());
    for frame in 0..900 {
        let time = frame as f64 / 30.0;
        let index = clip.envelope.iter().rposition(|&(point, _)| point <= time).expect("a point at or before");
        let gain = match clip.envelope.get(index + 1) {
            None => clip.envelope[index].1,
            Some(&(next_time, next_gain)) => {
                let (point_time, point_gain) = clip.envelope[index];
                point_gain + (next_gain - point_gain) * (time - point_time) / (next_time - point_time)
            }
        };
        let expected = 0.5 + 0.5 * (frame as f64 / 30.0).sin();
        assert!((gain - expected).abs() <= 0.05, "frame {frame}: {gain} against {expected}");
    }
}

#[test]
fn a_volume_function_that_returns_outside_zero_to_one_throws_with_its_frame() {
    let mut driver = start("audio-volume.tsx");
    driver.set_props(json!({ "mode": "bad", "loop": false })).expect("sets props");
    let error = match driver.select(None) {
        Ok(_) => driver.step(0).expect_err("the function throws"),
        Err(error) => error,
    };
    let text = error.to_string();
    assert!(text.contains("volume") && text.contains("frame 3") && text.contains("4.5"), "{text}");
}

#[test]
fn a_driver_selects_one_composition_by_id() {
    let driver = start("multi.tsx");
    let ids: Vec<String> = driver.compositions().into_iter().map(|meta| meta.id).collect();
    assert_eq!(ids, ["first", "second"]);

    let mut default = start("multi.tsx");
    default.select(None).expect("selects");
    assert_eq!(step_texts(&mut default, 0), ["first"]);

    let mut chosen = start("multi.tsx");
    chosen.select(Some("second")).expect("selects");
    assert_eq!(step_texts(&mut chosen, 0), ["second"]);
}

#[test]
fn select_and_step_reject_misuse() {
    let mut driver = start("basic.tsx");
    let unknown = driver.select(Some("nope")).expect_err("no such composition");
    assert!(matches!(unknown, Error::Composition(message) if message.contains("main")));

    let mut driver = start("basic.tsx");
    let order = driver.step(1).expect_err("frames start at 0");
    assert!(matches!(order, Error::FrameOrder { expected: 0, got: 1 }));
}

#[test]
fn duplicate_composition_ids_fail_the_build() {
    let bundle = compile(&fixture("dup.tsx")).expect("compiles");
    let error = Driver::start(&bundle, Size::new(Points(WIDTH), Points(HEIGHT)), 1.0, ApproxTextEngine)
        .err()
        .expect("two compositions share an id");
    assert!(matches!(&error, Error::Composition(message) if message.contains("two compositions")), "{error}");
}

#[test]
fn nsh_base_components_are_served() {
    let mut driver = start("base.tsx");
    driver.select(None).expect("selects");
    let texts = step_texts(&mut driver, 0);
    assert!(texts.iter().any(|text| text == "from nsh/base"), "{texts:?}");
}

#[test]
fn an_app_directory_resolves_its_entry_and_keeps_its_capabilities() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/app");
    let bundle = compile(&dir).expect("compiles the app directory");
    assert_eq!(bundle.entry(), plain_path(&dir.join("video.tsx")));

    let config: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(bundle.scratch_dir().join("nsh.json")).expect("the merged config"),
    )
    .expect("valid JSON");
    let host = config["capabilities"]["host"].as_array().expect("a host grant");
    assert!(host.iter().any(|name| name == "nsh-motion:*"), "{host:?}");
    assert_eq!(config["capabilities"]["network"]["hosts"], serde_json::json!(["example.com"]));
    // Paths in the merged config resolve from the scratch app, so they name
    // the user's files absolutely.
    let alias = config["resolve"]["alias"]["@lib"].as_str().expect("the alias");
    assert_eq!(
        Path::new(alias).canonicalize().expect("the aliased file"),
        dir.join("lib/hello.tsx").canonicalize().expect("the aliased file"),
    );
    let theme = config["theme"].as_str().expect("the theme file");
    assert_eq!(
        Path::new(theme).canonicalize().expect("the theme file"),
        dir.join("theme.json").canonicalize().expect("the theme file"),
    );
    // The translations are read from the config's directory: they follow it.
    let locales = std::fs::read_to_string(bundle.scratch_dir().join("locales/en.json")).expect("the copied locale");
    assert_eq!(locales.trim(), r#"{ "greeting": "hello from locales" }"#);

    let mut driver =
        Driver::start(&bundle, Size::new(Points(100.0), Points(100.0)), 1.0, ApproxTextEngine).expect("starts");
    driver.select(None).expect("selects");
    assert_eq!(driver.viewport(), Size::new(Points(320.0), Points(180.0)));
    let texts = step_texts(&mut driver, 0);
    assert!(texts.contains(&"app entry".to_owned()), "{texts:?}");
    assert!(texts.contains(&"from the alias".to_owned()), "the alias resolved: {texts:?}");
    assert!(
        texts.iter().any(|text| text == "hello from locales #7c3aedff"),
        "the translations and the theme applied: {texts:?}"
    );
}

#[test]
fn a_missing_entry_is_an_io_error() {
    let error = compile(&fixture("missing.tsx")).expect_err("no such file");
    assert_eq!(error.code(), "ERR_MOTION_IO");
}

fn view_styles(batches: &[MountBatch]) -> usize {
    batches
        .iter()
        .flat_map(|batch| batch.items.iter())
        .filter(|item| matches!(item, MountItem::ViewStyle { .. }))
        .count()
}

/// The removals a frame's batches commit: nodes that left the tree.
fn removals(batches: &[MountBatch]) -> usize {
    batches
        .iter()
        .flat_map(|batch| batch.items.iter())
        .filter(|item| matches!(item, MountItem::Remove { .. } | MountItem::Delete { .. }))
        .count()
}

#[test]
fn still_is_a_one_frame_composition_at_30_fps() {
    let mut driver = start("still.tsx");
    let compositions = driver.compositions();
    assert_eq!(compositions.len(), 1);
    let meta = &compositions[0];
    assert_eq!(meta.id, "poster");
    assert_eq!((meta.width, meta.height), (320, 180));
    assert_eq!(meta.fps, 30.0);
    assert_eq!(meta.duration_in_frames, 1);
    driver.select(Some("poster")).expect("selects");
    assert_eq!(step_texts(&mut driver, 0), ["poster 0"]);
}

#[test]
fn a_sequence_takes_a_render_function_child() {
    let mut driver = start("sequence-render.tsx");
    driver.select(None).expect("selects");
    for frame in 0..30 {
        let output = driver.step(frame).expect("steps");
        let mut committed = texts(&output.batches);
        committed.sort();
        // A text is committed when it mounts or changes: the static one shows at its mount frame only.
        let mut expected = vec![format!("root {frame}")];
        if (20..25).contains(&frame) {
            expected.push(format!("local {}", frame - 20));
        }
        if frame == 10 {
            expected.push("plain".to_owned());
        }
        expected.sort();
        assert_eq!(committed, expected, "frame {frame}");
        // The sequences end at 13 (plain) and 25 (the function child): their nodes leave the tree then.
        let removed = removals(&output.batches);
        assert_eq!(removed > 0, frame == 13 || frame == 25, "removals at frame {frame}: {removed}");
    }
}

#[test]
fn an_animated_frame_sets_no_styles_after_mount() {
    let mut driver = start("animated-frame.tsx");
    driver.select(None).expect("selects");
    let first = driver.step(0).expect("steps");
    assert!(view_styles(&first.batches) > 0, "the mount sets the box's style");
    // Frames past the composition's end hold the value, and set nothing either.
    for frame in 1..=12 {
        let output = driver.step(frame).expect("steps");
        assert_eq!(view_styles(&output.batches), 0, "frame {frame} set a style");
    }
}

#[test]
fn a_loop_repeats_its_children_with_a_wrapping_frame() {
    let mut driver = start("loop.tsx");
    driver.select(None).expect("selects");
    for frame in 0..10 {
        let texts = step_texts(&mut driver, frame);
        assert!(texts.contains(&format!("root {frame}")), "frame {frame}: {texts:?}");
        let pass = texts.iter().find(|text| text.starts_with("pass ")).cloned();
        let expected = (frame < 6).then(|| format!("pass {}", frame % 3));
        assert_eq!(pass, expected, "frame {frame}");
    }
}

#[test]
fn a_sound_inside_a_loop_nested_in_another_loop_is_rejected() {
    let mut driver = start("loop-nested-audio.tsx");
    let error = match driver.select(None) {
        Ok(_) => driver.step(0).expect_err("the clip throws"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("nested in another <Loop>"), "{error}");
}

#[test]
fn freeze_holds_the_frame_its_children_see() {
    let mut driver = start("freeze.tsx");
    driver.select(None).expect("selects");
    for frame in 0..8 {
        let output = driver.step(frame).expect("steps");
        let committed = texts(&output.batches);
        assert!(committed.contains(&format!("root {frame}")), "frame {frame}: {committed:?}");
        // "frozen 7" mounts at frame 4 and never changes. Had it followed the frame, frames 5 and 6
        // would commit "frozen 5" and "frozen 6" instead of nothing.
        let frozen = committed.iter().find(|text| text.starts_with("frozen ")).cloned();
        assert_eq!(frozen, (frame == 4).then(|| "frozen 7".to_owned()), "frame {frame}");
        // The sequence ends at frame 7, so its children leave the tree then.
        let removed = removals(&output.batches);
        assert_eq!(removed > 0, frame == 7, "removals at frame {frame}: {removed}");
    }
}

#[test]
fn series_lays_items_end_to_end_with_offsets() {
    let mut driver = start("series.tsx");
    driver.select(None).expect("selects");
    let expected = [
        Some("intro 0"),
        Some("intro 1"),
        Some("intro 2"),
        None,
        Some("body 0"),
        Some("body 1"),
        Some("outro 0"),
        Some("outro 1"),
        None,
        None,
    ];
    for (frame, expected) in expected.iter().enumerate() {
        let texts = step_texts(&mut driver, frame as u32);
        let found = texts
            .iter()
            .find(|text| text.starts_with("intro ") || text.starts_with("body ") || text.starts_with("outro "))
            .map(String::as_str);
        assert_eq!(found, *expected, "frame {frame}: {texts:?}");
        if frame == 0 {
            assert!(
                texts.contains(
                    &"series: item 0 needs a positive durationInFrames; series: item 0 would start before frame 0"
                        .to_owned()
                ),
                "{texts:?}"
            );
        }
    }
}

#[test]
fn the_composition_clock_reads_the_frame_and_holds_after_the_end() {
    let mut driver = start("animated-frame.tsx");
    driver.select(None).expect("selects");
    let mut animator = Animator::default();
    let mut clock = None;
    for frame in 0..13 {
        let output = driver.step(frame).expect("steps");
        for batch in &output.batches {
            for item in &batch.items {
                if clock.is_none()
                    && let MountItem::Animation(AnimationOp::CreateValue { node, .. }) = item
                {
                    clock = Some(*node);
                }
                animator.apply(item);
            }
        }
        animator.tick(output.time);
        let node = clock.expect("the composition creates its clock at mount");
        let value = f64::from(animator.value(node));
        // Frame k reads k; the clock is 10 frames long, so it holds 10 after the end.
        let expected = f64::from(frame.min(10));
        assert!((value - expected).abs() < 1e-3, "frame {frame}: {value}");
    }
}

/// Steps `id` and checks the one `in N` text against `shown(frame)` at every frame.
fn probe_locals(id: &str, frames: u32, shown: impl Fn(u32) -> Option<u32>) {
    let mut driver = start("loop-sequence.tsx");
    driver.select(Some(id)).expect("selects");
    for frame in 0..frames {
        let committed = step_texts(&mut driver, frame);
        let found = committed.iter().find(|text| text.starts_with("in ")).cloned();
        assert_eq!(found, shown(frame).map(|local| format!("in {local}")), "{id} frame {frame}");
    }
}

#[test]
fn a_sequence_inside_a_loop_wraps_with_the_loop() {
    // Shown at 2..=4 of each 10-frame pass, with the local frame counted from 2.
    probe_locals("inner", 25, |frame| (2..=4).contains(&(frame % 10)).then(|| frame % 10 - 2));
}

#[test]
fn a_loop_inside_a_sequence_wraps_from_the_sequence_start() {
    probe_locals("outer", 30, |frame| {
        let inside = (5..25).contains(&frame) && (2..=4).contains(&((frame - 5) % 10));
        inside.then(|| (frame - 5) % 10 - 2)
    });
}

#[test]
fn a_freeze_keeps_a_sequence_mounted() {
    let mut driver = start("freeze-sequence.tsx");
    driver.select(Some("freeze-sequence")).expect("selects");
    for frame in 0..8 {
        let output = driver.step(frame).expect("steps");
        let committed = texts(&output.batches);
        assert!(committed.contains(&format!("root {frame}")), "frame {frame}: {committed:?}");
        // The sequence starts at 4 and the freeze holds 5 inside it: shown at every frame, so the
        // probe commits once, at the frame it mounts, and nothing leaves the tree.
        let probe = committed.iter().find(|text| text.starts_with("in ")).cloned();
        assert_eq!(probe, (frame == 0).then(|| "in 1".to_owned()), "frame {frame}");
        assert_eq!(removals(&output.batches), 0, "frame {frame}");
    }
}

#[test]
fn a_composition_without_a_duration_fails_with_its_code() {
    let bundle = compile(&fixture("composition-no-duration.tsx")).expect("compiles");
    let error = match Driver::start(&bundle, Size::new(Points(WIDTH), Points(HEIGHT)), 1.0, ApproxTextEngine) {
        Ok(mut driver) => driver.select(None).expect_err("the composition has no duration"),
        Err(error) => error,
    };
    assert_eq!(error.code(), "ERR_MOTION_COMPOSITION", "{error}");
}

#[test]
fn sub_frames_step_after_their_frame_in_increasing_offset() {
    let mut driver = start("sub-frame.tsx");
    driver.select(None).expect("selects");
    assert_eq!(step_texts(&mut driver, 0), ["frame 0"]);
    let whole = driver.step_at(1, 0.0).expect("a frame's whole step");
    assert_eq!(texts(&whole.batches), ["frame 1"]);
    let half = driver.step_at(1, 0.5).expect("a sub-frame follows its frame's step");
    assert_eq!(texts(&half.batches), ["frame 1.5"], "the app sees the fractional frame");
    assert!((half.time - 1.5 / 30.0).abs() < 1e-12, "{}", half.time);
    assert!(matches!(driver.step_at(1, 0.25), Err(Error::Invalid(_))), "offsets must increase");
    assert!(matches!(driver.step_at(1, 1.0), Err(Error::Invalid(_))), "offsets stay below 1");
    assert!(matches!(driver.step_at(2, 0.5), Err(Error::Invalid(_))), "a sub-frame needs its frame's step");
    assert!(matches!(driver.step(1), Err(Error::FrameOrder { expected: 2, got: 1 })));
    assert_eq!(step_texts(&mut driver, 2), ["frame 2"]);
}

#[test]
fn background_and_motion_blur_are_registered_with_the_composition() {
    let driver = start("blur-meta.tsx");
    let compositions = driver.compositions();
    let blurred = compositions.iter().find(|meta| meta.id == "blurred").expect("registered");
    assert_eq!(blurred.background, Color::TRANSPARENT);
    assert_eq!(blurred.motion_blur, Some(MotionBlur { samples: 8, shutter_angle: 180.0 }));
    let plain = compositions.iter().find(|meta| meta.id == "plain").expect("registered");
    assert_eq!(plain.background, Color::BLACK, "black unless the composition set one");
    assert_eq!(plain.motion_blur, None, "motion blur is off unless the composition sets it");
}

#[test]
fn a_bad_background_or_motion_blur_fails_with_the_composition_code() {
    for name in ["bad-background.tsx", "bad-motion-blur.tsx"] {
        let bundle = compile(&fixture(name)).expect("compiles");
        let error = match Driver::start(&bundle, Size::new(Points(WIDTH), Points(HEIGHT)), 1.0, ApproxTextEngine) {
            Ok(mut driver) => driver.select(None).expect_err("the composition is rejected"),
            Err(error) => error,
        };
        assert_eq!(error.code(), "ERR_MOTION_COMPOSITION", "{name}: {error}");
    }
}

#[test]
fn a_transition_series_overlaps_its_items_by_the_transition_length() {
    let mut driver = start("transitions-text.tsx");
    let meta = driver.select(Some("series")).expect("selects");
    // Ten frames, then ten more entering over it for four, then ten more for four: 30 - 8 frames.
    assert_eq!(meta.duration_in_frames, 22);
    // B mounts at frame 6 and A leaves at 10; C mounts at 12 and B leaves at 16.
    let mounts = [(0, "A"), (6, "B"), (12, "C")];
    let removes = [10, 16];
    for frame in 0..22 {
        let output = driver.step(frame).expect("steps");
        let expected: Vec<&str> = mounts.iter().filter(|(at, _)| *at == frame).map(|(_, text)| *text).collect();
        assert_eq!(texts(&output.batches), expected, "frame {frame}");
        assert_eq!(removals(&output.batches) > 0, removes.contains(&frame), "frame {frame}");
    }
}

#[test]
fn a_transition_longer_than_a_neighbour_fails_the_composition() {
    let mut driver = start("transition-too-long.tsx");
    let error = match driver.select(None) {
        Ok(_) => driver.step(0).expect_err("the series throws"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("longer than a neighbour"), "{error}");
}

#[test]
fn a_series_item_counts_its_frame_from_its_own_start() {
    let mut driver = start("transition-frame.tsx");
    driver.select(Some("local")).expect("selects");
    for frame in 0..30u32 {
        let output = driver.step(frame).expect("steps");
        let committed = texts(&output.batches);
        if frame < 10 {
            assert!(!committed.iter().any(|text| text.starts_with("local ")), "frame {frame}: {committed:?}");
        } else {
            let expected = format!("local {}", frame - 10);
            assert!(committed.contains(&expected), "frame {frame}: {committed:?}");
        }
    }
}

#[test]
fn a_freeze_follows_a_frame_expression() {
    let mut driver = start("freeze-follow.tsx");
    driver.select(None).expect("selects");
    let mut animator = Animator::default();
    // The clock is the first animated value the bundle creates; the Freeze's is the second.
    let mut created = Vec::new();
    let mut shown: Option<String> = None;
    for frame in 0..=10u32 {
        let output = driver.step(frame).expect("steps");
        for batch in &output.batches {
            for item in &batch.items {
                if let MountItem::Animation(AnimationOp::CreateValue { node, .. }) = item {
                    created.push(*node);
                }
                animator.apply(item);
            }
        }
        animator.tick(output.time);
        if let Some(text) = texts(&output.batches).into_iter().rfind(|text| text.starts_with("in ")) {
            shown = Some(text);
        }
        let expected = frame.min(3);
        assert_eq!(shown, Some(format!("in {expected}")), "the text at frame {frame}");
        let value = f64::from(animator.value(created[1]));
        assert!((value - f64::from(expected)).abs() < 1e-3, "useAnimatedFrame at frame {frame}: {value}");
    }
}

#[test]
fn a_function_child_that_reads_its_frame_outside_jsx_is_not_rebuilt() {
    let mut driver = start("sequence-read.tsx");
    driver.select(None).expect("selects");
    for frame in 0..=5 {
        let output = driver.step(frame).expect("steps");
        // Frame 0 mounts the child. A rebuild on a later frame would remove and create it again.
        let structural = output
            .batches
            .iter()
            .flat_map(|batch| batch.items.iter())
            .filter(|item| {
                matches!(
                    item,
                    MountItem::Create { .. }
                        | MountItem::Insert { .. }
                        | MountItem::Remove { .. }
                        | MountItem::Delete { .. }
                )
            })
            .count();
        if frame > 0 {
            assert!(structural == 0, "frame {frame} rebuilt the function child: {structural} structural items");
        }
    }
}

#[test]
fn playback_helpers_pass_their_own_checks() {
    let mut driver = start("playback-check.tsx");
    driver.select(None).expect("selects");
    assert_eq!(step_texts(&mut driver, 0), ["ok"]);
}

#[test]
fn the_player_controller_and_marks_refuse_bad_input() {
    let mut driver = start("player-check.tsx");
    driver.select(None).expect("selects");
    assert_eq!(step_texts(&mut driver, 0), ["ok"]);
}

#[test]
fn caption_helpers_pass_their_own_checks() {
    let mut driver = start("captions-check.tsx");
    driver.select(None).expect("selects");
    assert_eq!(step_texts(&mut driver, 0), ["ok"]);
}

#[test]
fn captions_mount_each_word_once_while_the_active_word_moves() {
    let mut driver = start("captions.tsx");
    driver.select(Some("captions")).expect("selects");
    let mut mounted = Vec::new();
    let mut removed = 0;
    for frame in 0..60 {
        let output = driver.step(frame).expect("steps");
        mounted.extend(texts(&output.batches).into_iter().map(|text| (frame, text)));
        removed += removals(&output.batches);
    }
    let at = |frame: u32, text: &str| (frame, text.to_owned());
    assert_eq!(
        mounted,
        [at(0, "ONE"), at(0, "TWO"), at(30, "ONE"), at(30, "TWO")],
        "the words are restyled only when the active word changes"
    );
    assert_eq!(removed, 0, "the word rows stay mounted while the active word changes");
}

#[test]
fn captions_mount_the_words_of_a_new_page_when_the_page_changes() {
    let mut driver = start("captions.tsx");
    driver.select(Some("pages")).expect("selects");
    assert_eq!(step_texts(&mut driver, 0), ["one", "two", "three", "four"]);
    let mut removed = 0;
    for frame in 1..60 {
        removed += removals(&driver.step(frame).expect("steps").batches);
    }
    assert!(removed > 0, "the first page's words leave when it ends");
    assert_eq!(step_texts(&mut driver, 60), ["five", "six"]);
}

#[test]
fn captions_inside_a_sequence_count_from_its_start() {
    let mut driver = start("captions.tsx");
    driver.select(Some("sequence")).expect("selects");
    for frame in 0..30 {
        assert!(step_texts(&mut driver, frame).is_empty(), "frame {frame} is before the sequence");
    }
    assert_eq!(step_texts(&mut driver, 30), ["seq"], "the word starts at the sequence's frame 0");
}

fn plain_path(path: &Path) -> PathBuf {
    let path = path.canonicalize().expect("the path exists");
    let plain = path.to_str().and_then(|text| text.strip_prefix(r"\\?\")).map(PathBuf::from);
    plain.unwrap_or(path)
}

/// A temporary app holding the render fixture as its entry, and nothing else.
fn scratch_app(entry_fixture: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::Builder::new().prefix("nsh-motion-app-").tempdir().expect("a temp dir");
    let entry = dir.path().join("video.tsx");
    std::fs::write(&entry, std::fs::read_to_string(fixture(entry_fixture)).expect("the fixture")).unwrap();
    (dir, entry)
}

#[test]
fn the_registry_keeps_an_owner_and_drops_what_unregisters() {
    let mut driver = start("registry-check.tsx");
    driver.select(None).expect("selects");
    assert_eq!(step_texts(&mut driver, 0), ["ok"]);
}

#[test]
fn the_preview_entry_compiles_in_place_with_an_imported_image() {
    let (dir, entry) = scratch_app("preview-entry.tsx");
    std::fs::write(&entry, std::fs::read_to_string(fixture("preview-app/video.tsx")).unwrap()).unwrap();
    std::fs::copy(fixture("preview-app/orb.png"), dir.path().join("orb.png")).unwrap();
    std::fs::write(dir.path().join("nsh.json"), "{\"nsh\": \">=0.9.0\"}\n").unwrap();
    let prepared = nsh_motion::preview::prepare(&entry).expect("prepares the preview");
    let root = plain_path(dir.path());
    assert!(prepared.entry.starts_with(root.join(".nsh-motion")), "{}", prepared.entry.display());
    assert!(prepared.notice.is_some(), "the config gained the aliases");
    assert!(!root.join(".nsh-motion").join("nsh.json").exists(), "no config under .nsh-motion");
    // In place, as nsh run builds it: the image is inside the app, so the import resolves.
    let bundle = nsh_motion::bundle::compile_in_place(&prepared.entry).expect("the preview entry compiles");
    assert!(bundle.code().contains("Scrub the playhead"), "the preview window is in the bundle");
}

#[test]
fn the_preview_app_is_prepared_once_and_then_leaves_its_files_alone() {
    let (dir, entry) = scratch_app("preview-entry.tsx");
    let first = nsh_motion::preview::prepare(&entry).expect("prepares");
    assert!(first.notice.is_some(), "a new app gets its config created");
    let config = std::fs::read_to_string(dir.path().join("nsh.json")).expect("the created config");
    assert!(config.contains("./.nsh-motion/nsh-motion/index.tsx"), "{config}");
    let second = nsh_motion::preview::prepare(&entry).expect("prepares again");
    assert_eq!(second.entry, first.entry);
    assert_eq!(second.notice, None);
}

#[test]
fn the_preview_entry_imports_the_preview_module_before_the_entry() {
    let (_dir, entry) = scratch_app("preview-entry.tsx");
    let prepared = nsh_motion::preview::prepare(&entry).expect("prepares");
    let wrapper = std::fs::read_to_string(&prepared.entry).expect("the preview entry");
    let preview_at = wrapper.find("\"./nsh-motion/preview\"").expect("the preview import");
    let entry_at = wrapper.find("video.tsx").expect("the entry import");
    assert!(preview_at < entry_at, "{wrapper}");
    assert!(prepared.entry.parent().unwrap().join("nsh-motion/index.tsx").is_file());
    assert!(prepared.entry.parent().unwrap().join("nsh-motion/player.tsx").is_file());
}

#[test]
fn a_render_works_with_the_preview_aliases_when_no_preview_was_made() {
    let (dir, entry) = scratch_app("preview-entry.tsx");
    std::fs::write(
        dir.path().join("nsh.json"),
        r#"{"nsh": ">=0.9.0", "resolve": {"alias": {"nsh-motion": "./.nsh-motion/nsh-motion/index.tsx", "nsh-motion/player": "./.nsh-motion/nsh-motion/player.tsx"}}}"#,
    )
    .unwrap();
    assert!(!dir.path().join(".nsh-motion").exists());
    let bundle = compile(&entry).expect("compiles");
    let mut driver =
        Driver::start(&bundle, Size::new(Points(640.0), Points(360.0)), 1.0, ApproxTextEngine).expect("starts");
    assert!(step_texts(&mut driver, 0).iter().any(|text| text == "preview scene"));
}

#[test]
fn a_render_bundle_has_no_player_code() {
    let (_dir, entry) = scratch_app("preview-entry.tsx");
    let bundle = compile(&entry).expect("compiles");
    assert!(!bundle.code().contains("Scrub the playhead"), "the player is in a render");
    assert!(bundle.code().contains("preview scene"));
}

#[test]
fn a_render_has_no_preview_window() {
    let (_dir, entry) = scratch_app("preview-entry.tsx");
    let mut driver = Driver::start(
        &compile(&entry).expect("compiles"),
        Size::new(Points(640.0), Points(360.0)),
        1.0,
        ApproxTextEngine,
    )
    .expect("starts");
    let shown = step_texts(&mut driver, 0);
    assert!(shown.iter().any(|text| text == "preview scene"), "{shown:?}");
    assert!(!shown.iter().any(|text| text == "Play" || text.contains(" | ")), "{shown:?}");
}

#[test]
fn the_preview_window_shows_the_scene_and_its_controls() {
    let (dir, entry) = scratch_app("preview-entry.tsx");
    std::fs::write(&entry, std::fs::read_to_string(fixture("preview-app/video.tsx")).unwrap()).unwrap();
    std::fs::copy(fixture("preview-app/orb.png"), dir.path().join("orb.png")).unwrap();
    std::fs::write(dir.path().join("nsh.json"), "{\"capabilities\": {\"host\": [\"nsh-motion:*\"]}}\n").unwrap();
    let prepared = nsh_motion::preview::prepare(&entry).expect("prepares the preview");
    // The preview registers nothing with the driver, so this test registers a composition for it.
    let name = prepared.entry.file_name().unwrap().to_string_lossy().into_owned();
    let test_entry = prepared.entry.with_file_name("test.tsx");
    let post = "{ id: \"test\", width: 640, height: 360, fps: 30, durationInFrames: 10, seed: null }";
    let source = format!(
        "import {{ host }} from \"nsh\";\nimport \"./{name}\";\nhost.post(\"nsh-motion:composition\", {post});\n"
    );
    std::fs::write(&test_entry, source).unwrap();
    let bundle = nsh_motion::bundle::compile_in_place(&test_entry).expect("compiles");
    let mut driver =
        Driver::start(&bundle, Size::new(Points(1000.0), Points(800.0)), 1.0, ApproxTextEngine).expect("starts");
    driver.select(None).expect("selects");
    let shown = step_texts(&mut driver, 0);
    for text in ["preview scene", "00:00.00 | 0 / 10", "Play"] {
        assert!(shown.iter().any(|item| item == text), "{text}: {shown:?}");
    }
}

const PLAIN_CONFIG: &str = "{\n  \"nsh\": \">=0.9.0\"\n}\n";

/// The bytes of `text` as UTF-16LE, with the byte order mark Windows editors write.
fn utf16le_with_bom(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(text.encode_utf16().flat_map(|unit| unit.to_le_bytes()));
    bytes
}

/// Checks that `nsh.json` in `dir` was written back as plain UTF-8 with the preview aliases.
fn assert_plain_config_with_aliases(dir: &Path) {
    let text = std::fs::read_to_string(dir.join("nsh.json")).expect("plain UTF-8, no byte order mark");
    assert!(!text.starts_with('\u{feff}'), "{text:?}");
    let value: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    assert_eq!(value["nsh"], ">=0.9.0");
    assert_eq!(value["resolve"]["alias"]["nsh-motion"], "./.nsh-motion/nsh-motion/index.tsx");
    assert_eq!(value["resolve"]["alias"]["nsh-motion/player"], "./.nsh-motion/nsh-motion/player.tsx");
}

#[test]
fn a_bom_config_gains_the_aliases_and_is_written_as_plain_utf8() {
    let (dir, entry) = scratch_app("preview-entry.tsx");
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(PLAIN_CONFIG.as_bytes());
    std::fs::write(dir.path().join("nsh.json"), bytes).unwrap();
    let prepared = nsh_motion::preview::prepare(&entry).expect("prepares");
    assert!(prepared.notice.is_some());
    assert_plain_config_with_aliases(dir.path());
}

#[test]
fn a_utf16_config_gains_the_aliases_and_is_written_as_plain_utf8() {
    let (dir, entry) = scratch_app("preview-entry.tsx");
    std::fs::write(dir.path().join("nsh.json"), utf16le_with_bom(PLAIN_CONFIG)).unwrap();
    let prepared = nsh_motion::preview::prepare(&entry).expect("prepares");
    assert!(prepared.notice.is_some());
    assert_plain_config_with_aliases(dir.path());
}

#[test]
fn a_render_reads_a_bom_config() {
    let (dir, entry) = scratch_app("preview-entry.tsx");
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(PLAIN_CONFIG.as_bytes());
    std::fs::write(dir.path().join("nsh.json"), bytes).unwrap();
    let bundle = compile(&entry).expect("a render reads the BOM config");
    assert!(bundle.code().contains("preview scene"));
}

#[test]
fn the_preview_directory_ignores_itself_in_git() {
    let (dir, entry) = scratch_app("preview-entry.tsx");
    nsh_motion::preview::prepare(&entry).expect("prepares");
    let ignore = std::fs::read_to_string(dir.path().join(".nsh-motion").join(".gitignore")).expect("the ignore file");
    assert_eq!(ignore, "*\n");
}

#[test]
fn an_ignore_file_the_user_wrote_is_kept() {
    let (dir, entry) = scratch_app("preview-entry.tsx");
    std::fs::create_dir_all(dir.path().join(".nsh-motion")).unwrap();
    std::fs::write(dir.path().join(".nsh-motion").join(".gitignore"), "custom\n").unwrap();
    nsh_motion::preview::prepare(&entry).expect("prepares");
    let ignore = std::fs::read_to_string(dir.path().join(".nsh-motion").join(".gitignore")).unwrap();
    assert_eq!(ignore, "custom\n");
}

#[test]
fn the_config_is_replaced_without_a_temporary_file_left_behind() {
    let (dir, entry) = scratch_app("preview-entry.tsx");
    std::fs::write(dir.path().join("nsh.json"), PLAIN_CONFIG).unwrap();
    nsh_motion::preview::prepare(&entry).expect("prepares");
    let leftovers: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|item| item.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".tmp-"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    assert_plain_config_with_aliases(dir.path());
}

#[cfg(unix)]
#[test]
fn a_config_that_is_a_symlink_is_edited_where_it_points() {
    let (dir, entry) = scratch_app("preview-entry.tsx");
    std::fs::write(dir.path().join("real.json"), PLAIN_CONFIG).unwrap();
    std::os::unix::fs::symlink(dir.path().join("real.json"), dir.path().join("nsh.json")).unwrap();
    nsh_motion::preview::prepare(&entry).expect("prepares");
    assert!(std::fs::symlink_metadata(dir.path().join("nsh.json")).unwrap().file_type().is_symlink());
    assert_plain_config_with_aliases(dir.path());
}

#[test]
fn an_invalid_config_is_named_and_left_as_it_was() {
    let (dir, entry) = scratch_app("preview-entry.tsx");
    let broken = "{ \"nsh\": ";
    std::fs::write(dir.path().join("nsh.json"), broken).unwrap();
    let message = nsh_motion::preview::prepare(&entry).expect_err("invalid JSON").to_string();
    assert!(message.contains("nsh.json") && message.contains("not valid JSON"), "{message}");
    assert_eq!(std::fs::read_to_string(dir.path().join("nsh.json")).unwrap(), broken);
    assert!(!dir.path().join(".nsh-motion").exists());
}

/// A UI set the way an app's crate registers one: a component that shows its \`label\` prop as text.
mod native {
    use nsh_core::prelude::*;

    #[derive(Debug, Clone, PartialEq, Props)]
    pub struct GreetingProps {
        pub label: Prop<SharedString>,
    }

    #[component]
    pub fn Greeting(props: GreetingProps) -> impl IntoElement {
        text(move || props.label.get())
    }

    pub fn set() -> Registry {
        let mut registry = Registry::ui_set("test/native");
        registry.register::<Greeting>();
        registry
    }
}

#[test]
fn a_ui_set_the_entry_imports_reaches_the_bundler_and_the_engine() {
    let options =
        CompileOptions { extensions: Extensions::default().with_ui_set(native::set()), ..CompileOptions::default() };
    let bundle = compile_with(&fixture("native-import.tsx"), &options).expect("compiles with the set");
    let mut driver = Driver::start(&bundle, Size::new(Points(WIDTH), Points(HEIGHT)), 1.0, ApproxTextEngine)
        .expect("starts with the set");
    // The text the component mounted with is the prop the entry passed it.
    assert!(step_texts(&mut driver, 0).contains(&"from the crate".to_owned()));
}

#[test]
fn the_entry_does_not_compile_without_its_ui_set() {
    let error = compile_with(&fixture("native-import.tsx"), &CompileOptions::default())
        .expect_err("nothing serves test/native by default");
    assert!(error.to_string().contains("test/native"), "{error}");
}

#[test]
fn an_fps_override_replaces_the_composition_rate_everywhere() {
    let options = nsh_motion::CompileOptions { fps: Some(60.0), ..CompileOptions::default() };
    let bundle = nsh_motion::compile_with(&fixture("fps-override.tsx"), &options).expect("compiles");
    let mut driver =
        Driver::start(&bundle, Size::new(Points(320.0), Points(180.0)), 1.0, ApproxTextEngine).expect("starts");
    let registered = driver.compositions();
    assert_eq!(registered.len(), 1);
    assert_eq!(registered[0].fps, 60.0, "the registration carries the override");
    assert_eq!(registered[0].duration_in_frames, 30, "the frame count stays");
    driver.select(None).expect("selects");
    let shown = step_texts(&mut driver, 0);
    assert!(shown.iter().any(|text| text == "fps 60"), "useVideoConfig().fps is the override: {shown:?}");
}

#[test]
fn a_non_positive_fps_override_is_refused_as_a_composition_fps_is() {
    for fps in [0.0, -30.0, f64::NAN] {
        let options = nsh_motion::CompileOptions { fps: Some(fps), ..CompileOptions::default() };
        let error = nsh_motion::compile_with(&fixture("fps-override.tsx"), &options).expect_err("refused");
        assert_eq!(error.code(), "ERR_MOTION_COMPOSITION", "{fps}: {error}");
        assert!(error.to_string().contains("positive `fps`"), "{error}");
    }
}

#[test]
fn importing_the_player_makes_the_app_live_but_not_a_preview() {
    let mut driver = start("live-check.tsx");
    driver.select(None).expect("selects");
    assert_eq!(step_texts(&mut driver, 0), ["ok"]);
}

#[test]
fn a_premounted_sequence_mounts_early_on_its_first_frame_and_holds_its_last_until_it_unmounts() {
    let mut driver = start("sequence-premount.tsx");
    driver.select(None).expect("selects");
    let mut seen = Vec::new();
    let mut removed = Vec::new();
    for frame in 0..14 {
        let output = driver.step(frame).expect("steps");
        seen.push(texts(&output.batches).into_iter().filter(|text| text.starts_with("pre ")).collect::<Vec<_>>());
        removed.push(
            output
                .batches
                .iter()
                .flat_map(|batch| batch.items.iter())
                .any(|item| matches!(item, MountItem::Remove { .. } | MountItem::Delete { .. })),
        );
    }
    assert!(seen[0].is_empty() && seen[1].is_empty(), "{seen:?}");
    assert_eq!(seen[2], ["pre 0"], "mounted 3 frames early on its first frame");
    assert!(seen[3..=5].iter().all(Vec::is_empty), "{seen:?}");
    assert_eq!(seen[6], ["pre 1"]);
    assert_eq!(seen[9], ["pre 4"]);
    assert!(seen[10..].iter().all(Vec::is_empty), "held on its last frame: {seen:?}");
    assert!(!removed[10] && !removed[11], "still mounted while postmounted");
    assert!(removed[12], "unmounted after postmountFor");
}
