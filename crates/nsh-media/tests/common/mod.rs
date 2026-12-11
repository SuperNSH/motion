//! Helpers for the native encoder tests: `native_encoder.rs` runs everywhere, `apple_encoder.rs` on macOS. Each
//! test binary uses part of this module.
#![allow(dead_code, reason = "each test binary uses a different part of this module")]

use std::{
    path::Path,
    process::{Command, Stdio},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::Duration,
};

use nsh_media::{AudioInput, Backend, Codec, EncodeSummary, Encoder, EncoderConfig, Fps, Frame, FrameSize, MediaError};

/// A test that has not finished by then has hung, so it fails instead of blocking the run.
pub const WATCHDOG: Duration = Duration::from_secs(240);

/// Runs `test` on a thread and fails if it does not finish within `WATCHDOG`.
pub fn watchdog(test: impl FnOnce() + Send + 'static) {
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

pub fn tools_available() -> bool {
    tool_available(&nsh_media::ffmpeg_binary()) && tool_available(&nsh_media::ffprobe_binary())
}

/// The codecs this platform's native encoder takes in these tests. ProRes is in `apple_encoder.rs`.
pub fn platform_codecs() -> Vec<Codec> {
    if cfg!(target_os = "linux") { vec![Codec::H264, Codec::Hevc, Codec::Vp9] } else { vec![Codec::H264, Codec::Hevc] }
}

/// The container a codec is written to in these tests.
pub fn extension(codec: Codec) -> &'static str {
    match codec {
        Codec::Vp9 => "webm",
        Codec::ProRes422
        | Codec::ProRes422Standard
        | Codec::ProResLt
        | Codec::ProResProxy
        | Codec::ProRes4444
        | Codec::HevcAlpha => "mov",
        Codec::H264 | Codec::Hevc => "mp4",
        Codec::Av1 => "mkv",
        Codec::WebpAnim => "webp",
        Codec::Apng => "apng",
        Codec::Gif => "gif",
    }
}

/// Encodes one frame with `codec`. `Err` carries the reason the native encoder cannot write it here.
pub fn native_available(codec: Codec) -> Result<(), String> {
    let dir = tempfile::tempdir().unwrap();
    let size = FrameSize::new(64, 64);
    let output = dir.path().join(format!("probe.{}", extension(codec)));
    let config = native_config(&output, size, Fps::new(30, 1), 1, codec);
    let mut encoder = Encoder::spawn(config).map_err(|error| error.to_string())?;
    encoder.write_frame(&Frame::filled(size, [0, 0, 0, 255])).map_err(|error| error.to_string())?;
    encoder.finish().map(|_| ()).map_err(|error| error.to_string())
}

/// Whether `test` can run for `codec`; prints why when it cannot. Under CI, a missing H.264 encoder on Linux or
/// Windows panics instead, since the runners must have it.
pub fn can_run(test: &str, codec: Codec) -> bool {
    if !tools_available() {
        eprintln!("note: skipping {test}: ffmpeg or ffprobe is not on PATH");
        return false;
    }
    match native_available(codec) {
        Ok(()) => true,
        Err(why) => {
            if ci_must_have(codec) {
                panic!("{test}: the native {codec} encoder is missing on this CI runner: {why}");
            }
            eprintln!("note: skipping {test}: the native encoder cannot write {codec} here: {why}");
            false
        }
    }
}

/// Under CI, whether a missing encoder for `codec` fails the test. H.264 must exist on Linux and Windows. On Linux,
/// HEVC and VP9 may be absent only when `gst-inspect-1.0 --exists` says their element is not installed.
fn ci_must_have(codec: Codec) -> bool {
    if std::env::var_os("CI").is_none() {
        return false;
    }
    match codec {
        Codec::H264 => cfg!(target_os = "linux") || cfg!(target_os = "windows"),
        Codec::Hevc | Codec::Vp9 if cfg!(target_os = "linux") => {
            let element = if codec == Codec::Hevc { "x265enc" } else { "vp9enc" };
            gst_element_installed(element) != Some(false)
        }
        _ => false,
    }
}

/// Whether GStreamer has `element`. None when gst-inspect-1.0 cannot run at all.
fn gst_element_installed(element: &str) -> Option<bool> {
    Command::new("gst-inspect-1.0")
        .args(["--exists", element])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()
        .map(|status| status.success())
}

pub fn native_config(output: &Path, size: FrameSize, fps: Fps, frames: u64, codec: Codec) -> EncoderConfig {
    let mut config = EncoderConfig::new(output, size, fps, frames, codec);
    config.backend = Backend::Native;
    config
}

/// A video config with the given audio clips, at 320x180 and 30 fps.
pub fn av_config(output: &Path, frames: u64, audio: Vec<AudioInput>) -> EncoderConfig {
    let mut config = native_config(output, FrameSize::new(320, 180), Fps::new(30, 1), frames, Codec::H264);
    config.audio = audio;
    config
}

/// A moving gradient, with a different value in every frame, so that the encoder has real work.
pub fn gradient(size: FrameSize, index: usize) -> Frame {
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

pub fn encode(config: EncoderConfig, frames: impl IntoIterator<Item = Frame>) -> Result<EncodeSummary, MediaError> {
    let mut encoder = Encoder::spawn(config)?;
    for frame in frames {
        encoder.write_frame(&frame)?;
    }
    encoder.finish()
}

/// The first frame of `path`, decoded by ffmpeg to straight RGBA.
pub fn first_frame_rgba(path: &Path, size: FrameSize) -> Vec<u8> {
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

/// Why HEVC with alpha cannot be checked here, or `None`. ffmpeg decodes the alpha layer from version 8; older
/// versions drop it, so a check on the alpha would fail for the wrong reason.
pub fn hevc_alpha_decode_gap() -> Option<String> {
    let version = Command::new(nsh_media::ffmpeg_binary()).arg("-version").output().ok().and_then(|output| {
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        text.split_whitespace().nth(2)?.split('.').next()?.parse::<u32>().ok()
    });
    match version {
        Some(major) if major >= 8 => None,
        Some(major) => {
            Some(format!("ffmpeg {major} drops the alpha layer of HEVC with alpha; ffmpeg 8 or later keeps it"))
        }
        None => Some("ffmpeg's version is not a release number, so its HEVC with alpha decoding is unknown".into()),
    }
}

/// The first frame of a HEVC with alpha file as straight RGBA: the alpha layer is decoded and the colour uses
/// BT.709, as the file is tagged.
pub fn first_frame_rgba_hevc_alpha(path: &Path, size: FrameSize) -> Vec<u8> {
    let output = Command::new(nsh_media::ffmpeg_binary())
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf", "scale=in_color_matrix=bt709:in_range=tv,format=rgba", "-f", "rawvideo", "-"])
        .output()
        .unwrap();
    assert!(output.status.success(), "ffmpeg could not decode {}", path.display());
    assert_eq!(output.stdout.len(), size.rgba_len(), "decoded frame size");
    output.stdout
}

/// A 16-bit WAV from a lavfi sine, with extra encoder arguments (for example the sample rate and channels).
pub fn sine_wav_with(path: &Path, frequency: u32, seconds: u32, extra: &[&str]) {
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

pub fn sine_wav(path: &Path, frequency: u32, seconds: u32) {
    sine_wav_with(path, frequency, seconds, &[]);
}

/// The duration of the first audio stream, as ffprobe reports it.
pub fn audio_duration(path: &Path) -> f64 {
    let output = Command::new(nsh_media::ffprobe_binary())
        .args(["-v", "error", "-select_streams", "a:0", "-show_entries", "stream=duration", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().parse().unwrap()
}

pub fn audio_clip(path: &Path, start_s: f64, volume: f64) -> AudioInput {
    let mut input = AudioInput::new(path);
    input.start_s = start_s;
    input.volume = volume;
    input
}
