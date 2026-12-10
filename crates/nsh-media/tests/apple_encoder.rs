//! Native AVFoundation encoder tests. They run on macOS only, and skip with a note when ffmpeg or ffprobe
//! is missing or the machine has no H.264 encoder (checked by encoding a frame). Every test runs under a
//! watchdog, so a stalled encoder fails the test instead of hanging the run.
#![cfg(target_os = "macos")]

use std::{
    path::Path,
    process::{Command, Stdio},
    sync::{
        OnceLock,
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use nsh_media::{
    AudioInput, Backend, Codec, EncodeSummary, Encoder, EncoderConfig, Fps, Frame, FrameSize, MediaError, code, probe,
};

const WATCHDOG: Duration = Duration::from_secs(60);

/// Runs `test` on a thread and fails if it does not finish within `WATCHDOG`.
fn watchdog(test: impl FnOnce() + Send + 'static) {
    let (done, finished) = mpsc::channel::<()>();
    let handle = thread::spawn(move || {
        test();
        let _ = done.send(());
    });
    match finished.recv_timeout(WATCHDOG) {
        Ok(()) => {
            let _ = handle.join();
        }
        // The test panicked before it sent: pass the panic on.
        Err(RecvTimeoutError::Disconnected) => {
            if let Err(payload) = handle.join() {
                std::panic::resume_unwind(payload);
            }
        }
        Err(RecvTimeoutError::Timeout) => panic!("the encode did not finish within {WATCHDOG:?}"),
    }
}

fn tool_available(binary: &str) -> bool {
    Command::new(binary)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn tools_available() -> bool {
    tool_available(&nsh_media::ffmpeg_binary()) && tool_available(&nsh_media::ffprobe_binary())
}

/// Whether the native encoder can encode here. Detected by encoding one frame, once per run.
fn native_available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        let size = FrameSize::new(64, 64);
        let config = native_config(&dir.path().join("probe.mp4"), size, Fps::new(30, 1), 1, Codec::H264);
        match Encoder::spawn(config) {
            Ok(mut encoder) => {
                encoder.write_frame(&Frame::filled(size, [0, 0, 0, 255])).is_ok() && encoder.finish().is_ok()
            }
            Err(_) => false,
        }
    })
}

/// Returns from the calling test, with a note, when the test cannot run here.
macro_rules! require_native {
    ($name:literal) => {
        if !tools_available() {
            eprintln!("note: skipping {}: ffmpeg or ffprobe is not on PATH", $name);
            return;
        }
        if !native_available() {
            eprintln!("note: skipping {}: no AVFoundation H.264 encoder", $name);
            return;
        }
    };
}

fn native_config(output: &Path, size: FrameSize, fps: Fps, frames: u64, codec: Codec) -> EncoderConfig {
    let mut config = EncoderConfig::new(output, size, fps, frames, codec);
    config.backend = Backend::Native;
    config
}

/// A moving gradient, with a different value in every frame, so that the encoder has real work.
fn gradient(size: FrameSize, index: usize) -> Frame {
    let mut data = Vec::with_capacity(size.rgba_len());
    for y in 0..size.height {
        for x in 0..size.width {
            data.extend_from_slice(&[
                (x as u8).wrapping_add(index as u8),
                (y as u8).wrapping_add((index * 3) as u8),
                ((x + y) as u8).wrapping_add((index * 7) as u8),
                255,
            ]);
        }
    }
    Frame::new(size, data).unwrap()
}

fn encode(config: EncoderConfig, frames: impl IntoIterator<Item = Frame>) -> Result<EncodeSummary, MediaError> {
    let mut encoder = Encoder::spawn(config)?;
    for frame in frames {
        encoder.write_frame(&frame)?;
    }
    encoder.finish()
}

/// The first frame of `path`, decoded by ffmpeg to straight RGBA.
fn first_frame_rgba(path: &Path, size: FrameSize) -> Vec<u8> {
    let output = Command::new(nsh_media::ffmpeg_binary())
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .output()
        .unwrap();
    assert!(output.status.success(), "ffmpeg could not decode {}", path.display());
    assert_eq!(output.stdout.len(), size.rgba_len(), "decoded frame size");
    output.stdout
}

fn sine_wav(path: &Path, frequency: u32, seconds: u32) {
    let status = Command::new(nsh_media::ffmpeg_binary())
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("sine=frequency={frequency}:duration={seconds}"))
        .args(["-c:a", "pcm_s16le"])
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success(), "failed to generate {}", path.display());
}

/// The duration of the first audio stream, as ffprobe reports it.
fn audio_duration(path: &Path) -> f64 {
    let output = Command::new(nsh_media::ffprobe_binary())
        .args(["-v", "error", "-select_streams", "a:0", "-show_entries", "stream=duration", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().parse().unwrap()
}

fn audio_clip(path: &Path, start_s: f64, volume: f64) -> AudioInput {
    let mut input = AudioInput::new(path);
    input.start_s = start_s;
    input.volume = volume;
    input
}

#[test]
fn encodes_sixty_frames_with_each_codec() {
    require_native!("encodes_sixty_frames_with_each_codec");
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        let size = FrameSize::new(320, 180);
        let cases = [
            (Codec::H264, "h264.mp4", "h264", "yuv420p"),
            (Codec::Hevc, "hevc.mp4", "hevc", "yuv420p"),
            (Codec::ProRes422, "prores.mov", "prores", "yuv422p10le"),
        ];
        for (codec, name, expected_codec, pix_fmt) in cases {
            let output = dir.path().join(name);
            let config = native_config(&output, size, Fps::new(30, 1), 60, codec);
            let summary = encode(config, (0..60).map(|index| gradient(size, index))).unwrap();
            assert_eq!(summary.frames, 60, "{name}");
            assert!(summary.bytes > 0, "{name}");
            let info = probe(&output).unwrap();
            assert_eq!(info.codec, expected_codec, "{name}");
            assert_eq!((info.width, info.height), (320, 180), "{name}");
            assert_eq!(info.frames, 60, "{name}");
            assert_eq!(info.pix_fmt, pix_fmt, "{name}");
            assert!((info.duration - 2.0).abs() < 0.05, "{name}: duration {}", info.duration);
            assert_eq!(info.color_space.as_deref(), Some("bt709"), "{name}");
            assert_eq!(info.color_primaries.as_deref(), Some("bt709"), "{name}");
            assert_eq!(info.color_transfer.as_deref(), Some("bt709"), "{name}");
        }
    });
}

#[test]
fn first_frame_colours_survive_the_round_trip() {
    require_native!("first_frame_colours_survive_the_round_trip");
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
    require_native!("prores_4444_keeps_straight_alpha");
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
fn ntsc_frame_rate_is_exact() {
    require_native!("ntsc_frame_rate_is_exact");
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        let size = FrameSize::new(320, 180);
        let fps = Fps::new(30_000, 1001);
        let output = dir.path().join("ntsc.mp4");
        let config = native_config(&output, size, fps, 60, Codec::H264);
        encode(config, (0..60).map(|index| gradient(size, index))).unwrap();
        let info = probe(&output).unwrap();
        assert_eq!(info.fps, fps);
        assert_eq!(info.frames, 60);
        // 60 frames at 30000/1001 is 2.002 s; a rounded 30 fps timeline would be 2.0 s.
        assert!((info.duration - 2.002).abs() < 0.03, "duration {}", info.duration);
    });
}

#[test]
fn two_audio_clips_at_different_starts_mix_without_stalling() {
    require_native!("two_audio_clips_at_different_starts_mix_without_stalling");
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first.wav");
        let second = dir.path().join("second.wav");
        sine_wav(&first, 440, 2);
        sine_wav(&second, 880, 2);
        let size = FrameSize::new(320, 180);
        let output = dir.path().join("mix.mp4");
        let mut config = native_config(&output, size, Fps::new(30, 1), 150, Codec::H264);
        config.audio = vec![audio_clip(&first, 0.0, 1.0), audio_clip(&second, 1.5, 0.5)];
        let summary = encode(config, (0..150).map(|index| gradient(size, index))).unwrap();
        assert_eq!(summary.frames, 150);

        let info = probe(&output).unwrap();
        assert!(info.has_audio);
        assert_eq!(info.frames, 150);
        assert!((info.duration - 5.0).abs() < 0.1, "video duration {}", info.duration);
        // The second clip ends at 1.5 s + 2 s; ffmpeg's amix ends the mix at the longest input too.
        let audio = audio_duration(&output);
        assert!((audio - 3.5).abs() < 0.1, "audio duration {audio}");
    });
}

#[test]
fn cancel_mid_encode_returns_quickly_and_keeps_other_files() {
    require_native!("cancel_mid_encode_returns_quickly_and_keeps_other_files");
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("other.txt");
        std::fs::write(&other, "keep").unwrap();
        let size = FrameSize::new(320, 180);
        let output = dir.path().join("cancelled.mp4");
        let config = native_config(&output, size, Fps::new(30, 1), 300, Codec::H264);
        let mut encoder = Encoder::spawn(config).unwrap();
        for index in 0..10 {
            encoder.write_frame(&gradient(size, index)).unwrap();
        }
        encoder.cancel_handle().kill();
        let started = Instant::now();
        let error = encoder.write_frame(&gradient(size, 10)).unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(5), "the cancelled write took {:?}", started.elapsed());
        assert!(matches!(error, MediaError::Writer(_)), "{error}");
        drop(encoder);
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "keep");
    });
}

#[test]
fn unreadable_audio_is_a_typed_error() {
    require_native!("unreadable_audio_is_a_typed_error");
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("bad.wav");
        std::fs::write(&bad, b"not audio at all").unwrap();
        let size = FrameSize::new(320, 180);
        let mut config = native_config(&dir.path().join("out.mp4"), size, Fps::new(30, 1), 30, Codec::H264);
        config.audio = vec![AudioInput::new(&bad)];
        match Encoder::spawn(config) {
            Ok(_) => panic!("an unreadable audio file was accepted"),
            Err(error) => assert_eq!(error.code(), code::NATIVE, "{error}"),
        }
    });
}

#[test]
fn ogg_audio_and_vp9_are_refused_with_a_hint() {
    require_native!("ogg_audio_and_vp9_are_refused_with_a_hint");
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
        let vp9 = native_config(&dir.path().join("out.webm"), size, Fps::new(30, 1), 30, Codec::Vp9);
        match Encoder::spawn(vp9) {
            Ok(_) => panic!("VP9 was accepted by the native encoder"),
            Err(error) => assert_eq!(error.code(), code::INVALID_CONFIG, "{error}"),
        }
    });
}

/// A 16-bit WAV from a lavfi source, with extra encoder arguments (for example the sample rate and channels).
fn sine_wav_with(path: &Path, frequency: u32, seconds: u32, extra: &[&str]) {
    let status = Command::new(nsh_media::ffmpeg_binary())
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("sine=frequency={frequency}:duration={seconds}"))
        .args(["-c:a", "pcm_s16le"])
        .args(extra)
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success(), "failed to generate {}", path.display());
}

/// A video config with the given audio clips, at 320x180 and 30 fps.
fn av_config(output: &Path, frames: u64, audio: Vec<AudioInput>) -> EncoderConfig {
    let mut config = native_config(output, FrameSize::new(320, 180), Fps::new(30, 1), frames, Codec::H264);
    config.audio = audio;
    config
}

#[test]
fn late_audio_clips_finish_with_audio() {
    require_native!("late_audio_clips_finish_with_audio");
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        let (first, second) = (dir.path().join("first.wav"), dir.path().join("second.wav"));
        sine_wav(&first, 440, 2);
        sine_wav(&second, 880, 2);
        let size = FrameSize::new(320, 180);
        let output = dir.path().join("late.mp4");
        let audio = vec![audio_clip(&first, 3.0, 1.0), audio_clip(&second, 4.5, 1.0)];
        encode(av_config(&output, 150, audio), (0..150).map(|index| gradient(size, index))).unwrap();
        let info = probe(&output).unwrap();
        assert!(info.has_audio);
        assert!((info.duration - 5.0).abs() < 0.1, "video duration {}", info.duration);
        // The first clip ends at 5.0 s; the second is cut by the video's end.
        let audio = audio_duration(&output);
        assert!((audio - 5.0).abs() < 0.15, "audio duration {audio}");
    });
}

#[test]
fn audio_with_a_gap_keeps_its_timing() {
    require_native!("audio_with_a_gap_keeps_its_timing");
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        let (first, second) = (dir.path().join("first.wav"), dir.path().join("second.wav"));
        sine_wav(&first, 440, 2);
        sine_wav(&second, 880, 2);
        let size = FrameSize::new(320, 180);
        let output = dir.path().join("gap.mp4");
        let audio = vec![audio_clip(&first, 0.0, 1.0), audio_clip(&second, 6.0, 1.0)];
        encode(av_config(&output, 300, audio), (0..300).map(|index| gradient(size, index))).unwrap();
        let info = probe(&output).unwrap();
        assert!((info.duration - 10.0).abs() < 0.1, "video duration {}", info.duration);
        // The second clip ends at 8 s, so the mix ends there.
        let audio = audio_duration(&output);
        assert!((audio - 8.0).abs() < 0.15, "audio duration {audio}");
    });
}

#[test]
fn audio_longer_than_the_video_is_cut_to_the_video() {
    require_native!("audio_longer_than_the_video_is_cut_to_the_video");
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        let long = dir.path().join("long.wav");
        sine_wav(&long, 440, 5);
        let size = FrameSize::new(320, 180);
        let output = dir.path().join("cut.mp4");
        encode(av_config(&output, 60, vec![audio_clip(&long, 0.0, 1.0)]), (0..60).map(|index| gradient(size, index)))
            .unwrap();
        let info = probe(&output).unwrap();
        assert!(info.has_audio);
        assert!((info.duration - 2.0).abs() < 0.1, "video duration {}", info.duration);
        let audio = audio_duration(&output);
        assert!((audio - 2.0).abs() < 0.1, "audio duration {audio}");
    });
}

#[test]
fn one_frame_of_video_with_audio() {
    require_native!("one_frame_of_video_with_audio");
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        let tone = dir.path().join("tone.wav");
        sine_wav(&tone, 440, 1);
        let size = FrameSize::new(320, 180);
        let output = dir.path().join("one.mp4");
        let summary = encode(av_config(&output, 1, vec![audio_clip(&tone, 0.0, 1.0)]), [gradient(size, 0)]).unwrap();
        assert_eq!(summary.frames, 1);
        let info = probe(&output).unwrap();
        assert_eq!(info.frames, 1);
        assert!(info.has_audio);
    });
}

#[test]
fn odd_row_stride_keeps_colours() {
    require_native!("odd_row_stride_keeps_colours");
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        // 98 pixels is 392 bytes a row: the buffer's stride is padded, so a wrong stride scrambles the picture.
        let size = FrameSize::new(98, 62);
        let mut data = Vec::with_capacity(size.rgba_len());
        for _ in 0..62 {
            for x in 0..98 {
                data.extend_from_slice(if x < 49 { &[255, 0, 0, 255] } else { &[0, 0, 255, 255] });
            }
        }
        let output = dir.path().join("stride.mp4");
        let config = native_config(&output, size, Fps::new(30, 1), 1, Codec::H264);
        encode(config, [Frame::new(size, data).unwrap()]).unwrap();
        let pixels = first_frame_rgba(&output, size);
        let left = (30 * 98 + 10) * 4;
        let right = (30 * 98 + 80) * 4;
        for (name, index, expected) in [("left", left, [255u8, 0, 0]), ("right", right, [0, 0, 255])] {
            for channel in 0..3 {
                let got = pixels[index + channel];
                assert!(got.abs_diff(expected[channel]) <= 4, "{name} channel {channel} is {got}");
            }
        }
    });
}

#[test]
fn mono_44_1_khz_source_is_mixed() {
    require_native!("mono_44_1_khz_source_is_mixed");
    watchdog(|| {
        let dir = tempfile::tempdir().unwrap();
        let mono = dir.path().join("mono.wav");
        sine_wav_with(&mono, 440, 2, &["-ar", "44100", "-ac", "1"]);
        let size = FrameSize::new(320, 180);
        let output = dir.path().join("mono.mp4");
        encode(av_config(&output, 60, vec![audio_clip(&mono, 0.0, 1.0)]), (0..60).map(|index| gradient(size, index)))
            .unwrap();
        let info = probe(&output).unwrap();
        assert!(info.has_audio);
        let audio = audio_duration(&output);
        assert!((audio - 2.0).abs() < 0.15, "audio duration {audio}");
    });
}

#[test]
fn a_cancel_during_finish_waits_for_the_writer_and_leaves_no_file() {
    require_native!("a_cancel_during_finish_waits_for_the_writer_and_leaves_no_file");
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
    require_native!("a_missing_output_directory_is_a_typed_error");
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
