//! The encoder a render writes through: the ffmpeg subprocess everywhere, and AVFoundation on macOS.

#[cfg(target_os = "macos")]
use crate::apple::{AppleCancel, AppleEncoder};
use crate::{Codec, EncodeSummary, EncoderConfig, FfmpegEncoder, FfmpegProcess, Frame, Hardware, MediaError};

/// Which encoder writes the video.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backend {
    /// ffmpeg when it is installed. Without ffmpeg and with `FFMPEG` unset, the native encoder on macOS when it
    /// supports the codec.
    #[default]
    Auto,
    /// The ffmpeg subprocess only.
    Ffmpeg,
    /// AVFoundation only. macOS only; H.264, HEVC and ProRes, with audio.
    Native,
}

/// A running video encoder. The ordered writer drives it from one thread.
pub enum Encoder {
    Ffmpeg(FfmpegEncoder),
    #[cfg(target_os = "macos")]
    Apple(AppleEncoder),
}

impl Encoder {
    /// Starts the encoder that `config.backend` names.
    ///
    /// `Backend::Auto` tries ffmpeg first and falls back to the native encoder only when ffmpeg is not
    /// installed and the native encoder supports the codec. Any other ffmpeg failure is returned as is.
    pub fn spawn(config: EncoderConfig) -> Result<Self, MediaError> {
        match config.backend {
            Backend::Ffmpeg => FfmpegEncoder::spawn(config).map(Self::Ffmpeg),
            Backend::Native => native(config),
            Backend::Auto => {
                let native_supported = native_supports(&config);
                let fallback = config.clone();
                match FfmpegEncoder::spawn(config) {
                    Ok(encoder) => Ok(Self::Ffmpeg(encoder)),
                    Err(MediaError::FfmpegNotFound { .. }) if native_supported && ffmpeg_path_unset() => {
                        if fallback.hardware == Hardware::Auto {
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
        }
    }

    /// Writes one frame at the next output index.
    pub fn write_frame(&mut self, frame: &Frame) -> Result<(), MediaError> {
        match self {
            Self::Ffmpeg(encoder) => encoder.write_frame(frame),
            #[cfg(target_os = "macos")]
            Self::Apple(encoder) => encoder.write_frame(frame),
        }
    }

    /// Ends the stream and waits for the file to be complete.
    pub fn finish(self) -> Result<EncodeSummary, MediaError> {
        match self {
            Self::Ffmpeg(encoder) => encoder.finish(),
            #[cfg(target_os = "macos")]
            Self::Apple(encoder) => encoder.finish(),
        }
    }

    /// A handle another thread can use to stop this encode.
    pub fn cancel_handle(&self) -> EncoderCancel {
        match self {
            Self::Ffmpeg(encoder) => EncoderCancel::Ffmpeg(encoder.process()),
            #[cfg(target_os = "macos")]
            Self::Apple(encoder) => EncoderCancel::Apple(encoder.cancel_handle()),
        }
    }
}

impl From<FfmpegEncoder> for Encoder {
    fn from(encoder: FfmpegEncoder) -> Self {
        Self::Ffmpeg(encoder)
    }
}

/// Stops a running encode from another thread.
///
/// For ffmpeg this kills the process. For the native encoder the writer thread notices within a
/// millisecond, cancels AVAssetWriter and returns an error from the write or finish in progress.
#[derive(Clone, Debug)]
pub enum EncoderCancel {
    Ffmpeg(FfmpegProcess),
    #[cfg(target_os = "macos")]
    Apple(AppleCancel),
}

impl EncoderCancel {
    /// Stops the encode. Safe from any thread, at any time.
    pub fn kill(&self) {
        match self {
            Self::Ffmpeg(process) => process.kill(),
            #[cfg(target_os = "macos")]
            Self::Apple(cancel) => cancel.kill(),
        }
    }
}

/// Whether `FFMPEG` is unset or empty. A set path that does not work stays an error, so that a typo is not
/// silently routed to the native encoder.
fn ffmpeg_path_unset() -> bool {
    std::env::var_os("FFMPEG").is_none_or(|value| value.is_empty())
}

/// Refuses a backend that cannot encode `codec` on this platform. It starts nothing, so a render can fail
/// before the engine runs.
pub fn check_backend(backend: Backend, codec: Codec) -> Result<(), MediaError> {
    if backend != Backend::Native {
        return Ok(());
    }
    if !cfg!(target_os = "macos") {
        return Err(MediaError::invalid_config("the native encoder is only available on macOS; use --encoder ffmpeg"));
    }
    if codec == Codec::Vp9 {
        return Err(MediaError::invalid_config("VP9 is not supported by the native encoder; use --encoder ffmpeg"));
    }
    Ok(())
}

/// Whether the native encoder can take this codec on this platform. The container and the rest of
/// the configuration are checked when it starts.
fn native_supports(config: &EncoderConfig) -> bool {
    cfg!(target_os = "macos")
        && matches!(config.codec, Codec::H264 | Codec::Hevc | Codec::ProRes422 | Codec::ProRes4444)
}

#[cfg(target_os = "macos")]
fn native(config: EncoderConfig) -> Result<Encoder, MediaError> {
    AppleEncoder::new(config).map(Encoder::Apple)
}

#[cfg(not(target_os = "macos"))]
fn native(_config: EncoderConfig) -> Result<Encoder, MediaError> {
    Err(MediaError::invalid_config("the native encoder is only available on macOS; use --encoder ffmpeg"))
}
