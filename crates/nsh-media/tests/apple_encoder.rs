//! AVFoundation tests: ProRes, colour round trips, cancel during finish and AVFoundation's refusals. The general
//! native tests are in `native_encoder.rs`.
#![cfg(target_os = "macos")]

mod common;

use std::{
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use common::{
    audio_clip, audio_duration, can_run, encode, first_frame_rgba, first_frame_rgba_hevc_alpha, gradient,
    hevc_alpha_decode_gap, native_config, sine_wav, watchdog,
};
use nsh_media::{AudioInput, Codec, Encoder, Fps, Frame, FrameSize, MediaError, code, probe};

fn peak_db_from(path: &Path, from: f64) -> f64 {
    let output = Command::new(nsh_media::ffmpeg_binary())
        .args(["-hide_banner", "-i"])
        .arg(path)
        .args(["-map", "0:a", "-af"])
        .arg(format!("atrim=start={from},volumedetect"))
        .args(["-f", "null", "-"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    stderr
        .lines()
        .find_map(|line| line.split("max_volume:").nth(1))
        .and_then(|value| value.trim().trim_end_matches(" dB").parse().ok())
        .expect("a max_volume line")
}

#[test]
fn prores_422_encodes_sixty_frames() {
    if !can_run("prores_422_encodes_sixty_frames", Codec::ProRes422) {
        return;
    }
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        let size = FrameSize::new(320, 180);
        let output = dir.path().join("prores.mov");
        let config = native_config(&output, size, Fps::new(30, 1), 60, Codec::ProRes422);
        let summary = encode(config, (0..60).map(|index| gradient(size, index))).unwrap();
        assert_eq!(summary.frames, 60);
        let info = probe(&output).unwrap();
        assert_eq!(info.codec, "prores");
        assert_eq!(info.pix_fmt, "yuv422p10le");
        assert_eq!(info.frames, 60);
        assert!((info.duration - 2.0).abs() < 0.05, "duration {}", info.duration);
        assert_eq!(info.color_space.as_deref(), Some("bt709"));
        assert_eq!(info.color_primaries.as_deref(), Some("bt709"));
        assert_eq!(info.color_transfer.as_deref(), Some("bt709"));
    });
}

#[test]
fn first_frame_colours_survive_the_round_trip_for_each_codec() {
    if !can_run("first_frame_colours_survive_the_round_trip_for_each_codec", Codec::H264) {
        return;
    }
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        let size = FrameSize::new(64, 64);
        let colours = [
            ("red", [255, 0, 0, 255]),
            ("green", [0, 255, 0, 255]),
            ("blue", [0, 0, 255, 255]),
            ("white", [255, 255, 255, 255]),
            ("grey", [128, 128, 128, 255]),
        ];
        for (codec, extension) in [(Codec::H264, "mp4"), (Codec::Hevc, "mp4"), (Codec::ProRes422, "mov")] {
            for (name, rgba) in colours {
                let output = dir.path().join(format!("{name}-{codec}.{extension}"));
                let config = native_config(&output, size, Fps::new(30, 1), 1, codec);
                encode(config, [Frame::filled(size, rgba)]).unwrap();
                let pixels = first_frame_rgba(&output, size);
                let centre = (32 * 64 + 32) * 4;
                for channel in 0..3 {
                    let got = pixels[centre + channel];
                    assert!(
                        got.abs_diff(rgba[channel]) <= 4,
                        "{codec} {name}: channel {channel} is {got}, expected {}",
                        rgba[channel]
                    );
                }
            }
        }
    });
}

#[test]
fn prores_4444_keeps_straight_alpha() {
    if !can_run("prores_4444_keeps_straight_alpha", Codec::ProRes4444) {
        return;
    }
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        let size = FrameSize::new(64, 64);
        // Left half: opaque red. Right half: pure red at alpha 128, which must come back as straight colour.
        let mut data = Vec::with_capacity(size.rgba_len());
        for _ in 0..64 {
            for x in 0..64 {
                data.extend_from_slice(if x < 32 { &[255, 0, 0, 255] } else { &[255, 0, 0, 128] });
            }
        }
        let output = dir.path().join("alpha.mov");
        let config = native_config(&output, size, Fps::new(30, 1), 1, Codec::ProRes4444);
        encode(config, [Frame::new(size, data).unwrap()]).unwrap();

        let info = probe(&output).unwrap();
        assert!(info.pix_fmt.starts_with("yuva444p"), "pix_fmt {}", info.pix_fmt);
        let pixels = first_frame_rgba(&output, size);
        let row = 32 * 64 * 4;
        let opaque = &pixels[row + 8 * 4..row + 8 * 4 + 4];
        let half = &pixels[row + 56 * 4..row + 56 * 4 + 4];
        assert!(opaque[3].abs_diff(255) <= 8, "opaque alpha {}", opaque[3]);
        for (channel, expected) in [(0, 255u8), (1, 0), (2, 0), (3, 128)] {
            assert!(half[channel].abs_diff(expected) <= 8, "half pixel {half:?}, channel {channel}");
        }
    });
}

#[test]
fn a_cancel_during_finish_waits_for_the_writer_and_leaves_no_file() {
    if !can_run("a_cancel_during_finish_waits_for_the_writer_and_leaves_no_file", Codec::ProRes422) {
        return;
    }
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        let size = FrameSize::new(1280, 720);
        let output = dir.path().join("finishing.mov");
        let config = native_config(&output, size, Fps::new(30, 1), 120, Codec::ProRes422);
        let mut encoder = Encoder::spawn(config).unwrap();
        for index in 0..120 {
            encoder.write_frame(&gradient(size, index)).unwrap();
        }
        let cancel = encoder.cancel_handle();
        let finishing = thread::spawn(move || encoder.finish());
        cancel.kill();
        let killed = Instant::now();
        let result = finishing.join().expect("the finish thread does not panic");
        // Finishing faster than the cancel is also fine: then the result is Ok.
        assert!(killed.elapsed() < Duration::from_secs(5), "the cancelled finish took {:?}", killed.elapsed());
        if let Err(error) = &result {
            assert!(matches!(error, MediaError::Writer(_)), "{error}");
        }
        // The render removes its partial file after a cancel; a write that finishes later would re-create it.
        let _ = std::fs::remove_file(&output);
        thread::sleep(Duration::from_secs(2));
        assert!(!output.exists(), "the output was written again after the cancel");
    });
}

#[test]
fn a_missing_output_directory_is_a_typed_error() {
    if !can_run("a_missing_output_directory_is_a_typed_error", Codec::H264) {
        return;
    }
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("no-such-dir").join("out.mp4");
        let size = FrameSize::new(64, 64);
        let config = native_config(&output, size, Fps::new(30, 1), 1, Codec::H264);
        match encode(config, [Frame::filled(size, [0, 0, 0, 255])]) {
            Ok(_) => panic!("a video was written into a directory that does not exist"),
            Err(error) => assert_eq!(error.code(), code::NATIVE, "{error}"),
        }
        assert!(!output.exists());
    });
}

#[test]
fn a_30_point_envelope_at_29_97_fps_encodes() {
    if !can_run("a_30_point_envelope_at_29_97_fps_encodes", Codec::H264) {
        return;
    }
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        let tone = dir.path().join("tone.wav");
        sine_wav(&tone, 440, 2);
        let size = FrameSize::new(320, 180);
        let fps = Fps::new(30000, 1001);
        let mut clip = audio_clip(&tone, 0.0, 1.0);
        clip.envelope = (0..30).map(|index| (f64::from(index) * 1001.0 / 30000.0, f64::from(index) / 29.0)).collect();
        let output = dir.path().join("ramp.mp4");
        let mut config = native_config(&output, size, fps, 30, Codec::H264);
        config.audio = vec![clip];
        let summary = encode(config, (0..30).map(|index| gradient(size, index))).unwrap();
        assert_eq!(summary.frames, 30);
        let info = probe(&output).unwrap();
        assert!(info.has_audio);
        assert_eq!(info.frames, 30);
    });
}

#[test]
fn a_looped_clip_is_audible_near_the_end_of_the_file() {
    if !can_run("a_looped_clip_is_audible_near_the_end_of_the_file", Codec::H264) {
        return;
    }
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        let tone = dir.path().join("tone.wav");
        sine_wav(&tone, 440, 1);
        let mut clip = audio_clip(&tone, 0.0, 1.0);
        clip.trim_end_s = Some(0.5);
        clip.looped = true;
        clip.loop_length_s = Some(3.0);
        let size = FrameSize::new(320, 180);
        let output = dir.path().join("loop.mp4");
        let mut config = native_config(&output, size, Fps::new(30, 1), 90, Codec::H264);
        config.audio = vec![clip];
        encode(config, (0..90).map(|index| gradient(size, index))).unwrap();
        let audio = audio_duration(&output);
        assert!((audio - 3.0).abs() < 0.1, "audio duration {audio}");
        let peak = peak_db_from(&output, 2.5);
        assert!(peak > -40.0, "the loop is silent at 2.5 s, peak {peak} dB");
    });
}

#[test]
fn ogg_audio_is_refused_with_a_hint() {
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        let ogg = dir.path().join("tone.ogg");
        std::fs::write(&ogg, b"OggS").unwrap();
        let size = FrameSize::new(320, 180);
        let mut config = native_config(&dir.path().join("out.mp4"), size, Fps::new(30, 1), 30, Codec::H264);
        config.audio = vec![AudioInput::new(&ogg)];
        match Encoder::spawn(config) {
            Ok(_) => panic!("an Ogg file was accepted"),
            Err(error) => {
                assert_eq!(error.code(), code::INVALID_CONFIG, "{error}");
                assert!(error.to_string().contains("--encoder ffmpeg"), "{error}");
            }
        }
    });
}

#[test]
fn hevc_alpha_keeps_premultiplied_alpha() {
    if !can_run("hevc_alpha_keeps_premultiplied_alpha", Codec::HevcAlpha) {
        return;
    }
    if let Some(why) = hevc_alpha_decode_gap() {
        eprintln!("note: skipping hevc_alpha_keeps_premultiplied_alpha: {why}");
        return;
    }
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        let size = FrameSize::new(64, 64);
        let output = dir.path().join("alpha.mov");
        let config = native_config(&output, size, Fps::new(30, 1), 1, Codec::HevcAlpha);
        // Straight red at alpha 128 is stored premultiplied, so the red reads back as about 128.
        encode(config, [Frame::filled(size, [255, 0, 0, 128])]).unwrap();
        assert_eq!(probe(&output).unwrap().codec, "hevc");
        let pixels = first_frame_rgba_hevc_alpha(&output, size);
        let centre = (32 * 64 + 32) * 4;
        for (channel, expected) in [(0, 128u8), (1, 0), (2, 0), (3, 128)] {
            let got = pixels[centre + channel];
            assert!(got.abs_diff(expected) <= 8, "channel {channel} is {got}, expected {expected}");
        }
    });
}

#[test]
fn hevc_alpha_to_mp4_is_refused_by_the_native_encoder() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("alpha.mp4");
    let config = native_config(&output, FrameSize::new(64, 64), Fps::new(30, 1), 1, Codec::HevcAlpha);
    let error = Encoder::spawn(config).err().expect("the native encoder refuses .mp4 for HEVC with alpha");
    assert_eq!(error.code(), code::INVALID_CONFIG, "{error}");
    assert!(error.to_string().contains(".mov"), "{error}");
    assert!(!output.exists(), "a refused encode left a file behind");
}
