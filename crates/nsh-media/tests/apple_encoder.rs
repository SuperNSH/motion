//! AVFoundation tests for the macOS native encoder: the ProRes codecs (which only this encoder has among the native
//! ones), straight alpha, and the refusals specific to AVFoundation. The general native tests are in
//! `native_encoder.rs`. These skip with a note when ffmpeg or ffprobe is missing or AVFoundation cannot write the codec.
#![cfg(target_os = "macos")]

mod common;

use common::{can_run, encode, first_frame_rgba, gradient, native_config, watchdog};
use nsh_media::{AudioInput, Codec, Encoder, Fps, Frame, FrameSize, code, probe};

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
