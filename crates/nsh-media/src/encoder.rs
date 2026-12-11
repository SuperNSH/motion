//! The encoder a render writes through: the ffmpeg subprocess everywhere, and the platform's own encoder with
//! `Backend::Native`: AVFoundation on macOS, Media Foundation on Windows and GStreamer on Linux.

#[cfg(target_os = "macos")]
use crate::apple::{AppleCancel, AppleEncoder};
#[cfg(target_os = "linux")]
use crate::gstreamer::GStreamerEncoder;
#[cfg(target_os = "windows")]
use crate::windows::WindowsEncoder;
use crate::{
    Codec, EncodeSummary, EncoderConfig, FfmpegEncoder, FfmpegProcess, Frame, FrameLayout, Hardware, MediaError,
};
#[cfg(target_os = "windows")]
use std::sync::{Arc, atomic::AtomicBool};

/// Which encoder writes the video.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backend {
    /// ffmpeg when it is installed. Without ffmpeg and with `FFMPEG` unset, the platform's native encoder when
    /// it supports the codec.
    #[default]
    Auto,
    /// The ffmpeg subprocess only.
    Ffmpeg,
    /// The platform's own encoder: AVFoundation on macOS (H.264, HEVC, HEVC with alpha to .mov, ProRes), Media Foundation on Windows
    /// (H.264, HEVC) and GStreamer on Linux (H.264, HEVC, VP9). It writes AAC or Opus audio.
    Native,
}

/// A running video encoder. The ordered writer drives it from one thread.
pub enum Encoder {
    Ffmpeg(FfmpegEncoder),
    #[cfg(target_os = "macos")]
    Apple(AppleEncoder),
    #[cfg(target_os = "windows")]
    Windows(WindowsEncoder),
    #[cfg(target_os = "linux")]
    GStreamer(GStreamerEncoder),
}

impl Encoder {
    /// Starts the encoder that `config.backend` names.
    ///
    /// `Backend::Auto` tries ffmpeg first and falls back to the native encoder only when ffmpeg is not
    /// installed and the native encoder supports the codec. Any other ffmpeg failure is returned as is.
    pub fn spawn(config: EncoderConfig) -> Result<Self, MediaError> {
        match config.backend {
            Backend::Ffmpeg => FfmpegEncoder::spawn(config).map(Self::Ffmpeg),
            Backend::Native => {
                check_backend(Backend::Native, config.codec)?;
                reject_ffmpeg_only(&config)?;
                check_native_audio(&config)?;
                native(config)
            }
            Backend::Auto => {
                let native_supported = native_codec_supported(config.codec);
                let mut fallback = config.clone();
                fallback.input = FrameLayout::Rgba;
                match FfmpegEncoder::spawn(config) {
                    Ok(encoder) => Ok(Self::Ffmpeg(encoder)),
                    Err(MediaError::FfmpegNotFound { .. }) if native_supported && ffmpeg_path_unset() => {
                        if fallback.hardware == Hardware::Auto {
                            reject_ffmpeg_only(&fallback)?;
                            check_native_audio(&fallback)?;
                            native(fallback)
                        } else {
                            Err(MediaError::invalid_config(
                                "--hardware needs ffmpeg, which is not installed; install ffmpeg, or drop --hardware to use the native encoder",
                            ))
                        }
                    }
                    Err(error) => Err(error),
                }
            }
        }
    }

    pub fn config(&self) -> &EncoderConfig {
        match self {
            Self::Ffmpeg(encoder) => encoder.config(),
            #[cfg(target_os = "macos")]
            Self::Apple(encoder) => encoder.config(),
            #[cfg(target_os = "windows")]
            Self::Windows(encoder) => encoder.config(),
            #[cfg(target_os = "linux")]
            Self::GStreamer(encoder) => encoder.config(),
        }
    }

    /// Writes one frame at the next output index.
    pub fn write_frame(&mut self, frame: &Frame) -> Result<(), MediaError> {
        match self {
            Self::Ffmpeg(encoder) => encoder.write_frame(frame),
            _ if frame.layout() != FrameLayout::Rgba => {
                Err(MediaError::invalid_frame("the native encoders take straight RGBA frames"))
            }
            #[cfg(target_os = "macos")]
            Self::Apple(encoder) => encoder.write_frame(frame),
            #[cfg(target_os = "windows")]
            Self::Windows(encoder) => encoder.write_frame(frame),
            #[cfg(target_os = "linux")]
            Self::GStreamer(encoder) => encoder.write_frame(frame),
        }
    }

    /// Ends the stream and waits for the file to be complete.
    pub fn finish(self) -> Result<EncodeSummary, MediaError> {
        match self {
            Self::Ffmpeg(encoder) => encoder.finish(),
            #[cfg(target_os = "macos")]
            Self::Apple(encoder) => encoder.finish(),
            #[cfg(target_os = "windows")]
            Self::Windows(encoder) => encoder.finish(),
            #[cfg(target_os = "linux")]
            Self::GStreamer(encoder) => encoder.finish(),
        }
    }

    #[cfg(target_os = "macos")]
    pub fn zero_copy_pool(&self) -> Option<crate::ApplePixelPool> {
        match self {
            Self::Apple(encoder) => encoder.zero_copy_pool(),
            _ => None,
        }
    }

    /// A handle another thread can use to stop this encode.
    pub fn cancel_handle(&self) -> EncoderCancel {
        match self {
            Self::Ffmpeg(encoder) => EncoderCancel::Ffmpeg(encoder.process()),
            #[cfg(target_os = "macos")]
            Self::Apple(encoder) => EncoderCancel::Apple(encoder.cancel_handle()),
            #[cfg(target_os = "windows")]
            Self::Windows(encoder) => EncoderCancel::Windows(encoder.cancel_flag()),
            #[cfg(target_os = "linux")]
            Self::GStreamer(encoder) => EncoderCancel::GStreamer(encoder.process()),
        }
    }
}

impl From<FfmpegEncoder> for Encoder {
    fn from(encoder: FfmpegEncoder) -> Self {
        Self::Ffmpeg(encoder)
    }
}

/// Stops a running encode from another thread. ffmpeg and GStreamer are killed; AVFoundation and Media Foundation
/// check a flag, so a write already blocked in the OS is only interrupted on the AVFoundation side.
#[derive(Clone, Debug)]
pub enum EncoderCancel {
    Ffmpeg(FfmpegProcess),
    #[cfg(target_os = "macos")]
    Apple(AppleCancel),
    #[cfg(target_os = "windows")]
    Windows(Arc<AtomicBool>),
    #[cfg(target_os = "linux")]
    GStreamer(FfmpegProcess),
}

impl EncoderCancel {
    /// Stops the encode. Safe from any thread, at any time.
    pub fn kill(&self) {
        match self {
            Self::Ffmpeg(process) => process.kill(),
            #[cfg(target_os = "macos")]
            Self::Apple(cancel) => cancel.kill(),
            #[cfg(target_os = "windows")]
            Self::Windows(flag) => flag.store(true, std::sync::atomic::Ordering::Release),
            #[cfg(target_os = "linux")]
            Self::GStreamer(process) => process.kill(),
        }
    }
}

fn reject_ffmpeg_only(config: &EncoderConfig) -> Result<(), MediaError> {
    if config.input != FrameLayout::Rgba {
        return Err(MediaError::invalid_config("NV12 frames need the ffmpeg encoder; use --encoder ffmpeg"));
    }
    match config.ffmpeg_only_option() {
        Some(flag) => Err(MediaError::invalid_config(format!("{flag} needs ffmpeg; use --encoder ffmpeg"))),
        None => Ok(()),
    }
}

/// Whether `FFMPEG` is unset or empty. A set path that does not work stays an error, so that a typo is not
/// silently routed to the native encoder.
fn ffmpeg_path_unset() -> bool {
    std::env::var_os("FFMPEG").is_none_or(|value| value.is_empty())
}

/// Whether this build has a native encoder at all.
const NATIVE_PLATFORM: bool = cfg!(any(target_os = "macos", target_os = "windows", target_os = "linux"));

/// Whether this platform's native encoder takes `codec`. The container and the rest of the configuration are
/// checked when the encoder starts.
fn native_codec_supported(codec: Codec) -> bool {
    match codec {
        Codec::H264 | Codec::Hevc => NATIVE_PLATFORM,
        Codec::HevcAlpha | Codec::ProRes422 | Codec::ProRes4444 => cfg!(target_os = "macos"),
        Codec::Vp9 => cfg!(target_os = "linux"),
        Codec::ProResProxy
        | Codec::ProResLt
        | Codec::ProRes422Standard
        | Codec::Av1
        | Codec::WebpAnim
        | Codec::Apng
        | Codec::Gif => false,
    }
}

fn check_native_audio(config: &EncoderConfig) -> Result<(), MediaError> {
    for (index, clip) in config.audio.iter().enumerate() {
        if clip.changes_speed() || clip.lowpass_hz.is_some() || clip.highpass_hz.is_some() {
            return Err(MediaError::invalid_config(format!(
                "audio input {index} uses a playbackRate, pitch or filter, which only ffmpeg mixes; use --encoder ffmpeg"
            )));
        }
    }
    if config.loudness.is_some() && !config.audio.is_empty() {
        return Err(MediaError::invalid_config("loudness normalization is only mixed by ffmpeg; use --encoder ffmpeg"));
    }
    Ok(())
}

/// Refuses a backend that cannot encode `codec` on this platform. It starts nothing, so a render can fail
/// before the engine runs.
pub fn check_backend(backend: Backend, codec: Codec) -> Result<(), MediaError> {
    // Apple's HEVC with alpha is VideoToolbox's alone, so this refusal does not depend on the backend.
    if codec == Codec::HevcAlpha && !cfg!(target_os = "macos") {
        return Err(MediaError::invalid_config("HEVC with alpha needs macOS; use prores4444 for alpha elsewhere"));
    }
    if backend != Backend::Native {
        return Ok(());
    }
    if !NATIVE_PLATFORM {
        return Err(MediaError::invalid_config(
            "the native encoder needs macOS, Windows or Linux; use --encoder ffmpeg",
        ));
    }
    if native_codec_supported(codec) {
        return Ok(());
    }
    let platform = match codec {
        Codec::Vp9 => "VP9 is only supported by the native encoder on Linux".to_owned(),
        Codec::ProRes422 | Codec::ProRes4444 => {
            "ProRes 422 HQ and 4444 are only supported by the native encoder on macOS".to_owned()
        }
        other => format!("{other} is only written by ffmpeg"),
    };
    Err(MediaError::invalid_config(format!("{platform}; use --encoder ffmpeg")))
}

#[cfg(target_os = "macos")]
fn native(config: EncoderConfig) -> Result<Encoder, MediaError> {
    AppleEncoder::new(config).map(Encoder::Apple)
}

#[cfg(target_os = "windows")]
fn native(config: EncoderConfig) -> Result<Encoder, MediaError> {
    WindowsEncoder::new(config).map(Encoder::Windows)
}

#[cfg(target_os = "linux")]
fn native(config: EncoderConfig) -> Result<Encoder, MediaError> {
    GStreamerEncoder::new(config).map(Encoder::GStreamer)
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn native(_config: EncoderConfig) -> Result<Encoder, MediaError> {
    Err(MediaError::invalid_config("the native encoder needs macOS, Windows or Linux; use --encoder ffmpeg"))
}

#[cfg(test)]
mod tests {
    use crate::{AudioInput, Codec, EncoderConfig, Fps, FrameSize};

    use super::check_native_audio;

    #[test]
    fn native_encoders_refuse_speed_pitch_filters_and_loudness_but_mix_plain_audio() {
        let mut config = EncoderConfig::new("out.mp4", FrameSize::new(320, 240), Fps::new(30, 1), 30, Codec::H264);
        config.audio = vec![AudioInput::new("a.wav")];
        assert!(check_native_audio(&config).is_ok());
        config.audio[0].playback_rate = 2.0;
        assert!(check_native_audio(&config).unwrap_err().to_string().contains("--encoder ffmpeg"));
        config.audio[0].playback_rate = 1.0;
        config.audio[0].lowpass_hz = Some(8000.0);
        assert!(check_native_audio(&config).is_err());
        config.audio[0].lowpass_hz = None;
        config.loudness = Some(-14.0);
        assert!(check_native_audio(&config).is_err());
    }
}
