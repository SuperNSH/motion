#[cfg(target_os = "macos")]
use crate::apple::{AppleCancel, AppleEncoder};
#[cfg(target_os = "linux")]
use crate::gstreamer::GStreamerEncoder;
#[cfg(target_os = "windows")]
use crate::windows::WindowsEncoder;
use crate::{
    Codec, EncodeSummary, EncoderConfig, FfmpegEncoder, FfmpegProcess, Frame, FrameLayout, Hardware, LoopCurve,
    MediaError,
};
#[cfg(target_os = "windows")]
use std::sync::{Arc, atomic::AtomicBool};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backend {
    #[default]
    Auto,
    Ffmpeg,
    Native,
}

pub enum Encoder {
    Ffmpeg(Box<FfmpegEncoder>),
    #[cfg(target_os = "macos")]
    Apple(Box<AppleEncoder>),
    #[cfg(target_os = "windows")]
    Windows(Box<WindowsEncoder>),
    #[cfg(target_os = "linux")]
    GStreamer(Box<GStreamerEncoder>),
}

impl Encoder {
    pub fn spawn(config: EncoderConfig) -> Result<Self, MediaError> {
        match config.backend {
            Backend::Ffmpeg => FfmpegEncoder::spawn(config).map(|encoder| Self::Ffmpeg(Box::new(encoder))),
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
                    Ok(encoder) => Ok(Self::Ffmpeg(Box::new(encoder))),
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
        Self::Ffmpeg(Box::new(encoder))
    }
}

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
        return Err(MediaError::invalid_config(format!(
            "{} frames need the ffmpeg encoder; use --encoder ffmpeg",
            config.input.as_str()
        )));
    }
    match config.ffmpeg_only_option() {
        Some(flag) => Err(MediaError::invalid_config(format!("{flag} needs ffmpeg; use --encoder ffmpeg"))),
        None => Ok(()),
    }
}

fn ffmpeg_path_unset() -> bool {
    std::env::var_os("FFMPEG").is_none_or(|value| value.is_empty())
}

const APPLE_MIX: bool = cfg!(target_os = "macos");

const NATIVE_PLATFORM: bool = cfg!(any(target_os = "macos", target_os = "windows", target_os = "linux"));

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
        if clip.lowpass_hz.is_some() || clip.highpass_hz.is_some() {
            return Err(MediaError::invalid_config(format!(
                "audio input {index} uses a lowpass or highpass filter, which only ffmpeg mixes; use --encoder ffmpeg"
            )));
        }
        let mixer_only = clip.changes_speed()
            || clip.duck.is_some()
            || clip.stream_index > 0
            || (clip.looped && clip.loop_curve == LoopCurve::Repeat);
        if APPLE_MIX && mixer_only {
            return Err(MediaError::invalid_config(format!(
                "audio input {index} uses a playbackRate, pitch, duckUnderVoice, audioStreamIndex or a repeating loop curve, which the macOS encoder cannot mix; use --encoder ffmpeg"
            )));
        }
    }
    if config.loudness.is_some() && !config.audio.is_empty() {
        return Err(MediaError::invalid_config("loudness normalization is only mixed by ffmpeg; use --encoder ffmpeg"));
    }
    Ok(())
}

pub fn check_backend(backend: Backend, codec: Codec) -> Result<(), MediaError> {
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
    AppleEncoder::new(config).map(|encoder| Encoder::Apple(Box::new(encoder)))
}

#[cfg(target_os = "windows")]
fn native(config: EncoderConfig) -> Result<Encoder, MediaError> {
    WindowsEncoder::new(config).map(|encoder| Encoder::Windows(Box::new(encoder)))
}

#[cfg(target_os = "linux")]
fn native(config: EncoderConfig) -> Result<Encoder, MediaError> {
    GStreamerEncoder::new(config).map(|encoder| Encoder::GStreamer(Box::new(encoder)))
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn native(_config: EncoderConfig) -> Result<Encoder, MediaError> {
    Err(MediaError::invalid_config("the native encoder needs macOS, Windows or Linux; use --encoder ffmpeg"))
}

#[cfg(test)]
mod tests {
    use crate::{AudioInput, Codec, EncoderConfig, Fps, FrameSize};

    use super::{check_native_audio, reject_ffmpeg_only};

    #[test]
    fn a_native_encoder_names_the_yuv_layout_it_cannot_take() {
        let mut config = EncoderConfig::new("out.mp4", FrameSize::new(320, 240), Fps::new(30, 1), 30, Codec::H264);
        assert!(reject_ffmpeg_only(&config).is_ok());
        for layout in [crate::FrameLayout::Nv12, crate::FrameLayout::Yuv420p] {
            config.input = layout;
            let message = reject_ffmpeg_only(&config).unwrap_err().to_string();
            assert!(message.contains(layout.as_str()) && message.contains("--encoder ffmpeg"), "{message}");
        }
    }

    #[test]
    fn native_encoders_refuse_filters_and_loudness_and_only_the_mixer_plays_speed_and_ducking() {
        let mut config = EncoderConfig::new("out.mp4", FrameSize::new(320, 240), Fps::new(30, 1), 30, Codec::H264);
        config.audio = vec![AudioInput::new("a.wav")];
        assert!(check_native_audio(&config).is_ok());
        config.audio[0].playback_rate = 4.0;
        config.audio[0].duck = Some(crate::Duck::default());
        config.audio[0].stream_index = 1;
        let mixed = check_native_audio(&config);
        if cfg!(target_os = "macos") {
            assert!(mixed.unwrap_err().to_string().contains("--encoder ffmpeg"));
        } else {
            assert!(mixed.is_ok(), "{mixed:?}");
        }
        config.audio[0] = AudioInput::new("a.wav");
        config.audio[0].lowpass_hz = Some(8000.0);
        assert!(check_native_audio(&config).is_err());
        config.audio[0].lowpass_hz = None;
        config.loudness = Some(-14.0);
        assert!(check_native_audio(&config).is_err());
    }
}
