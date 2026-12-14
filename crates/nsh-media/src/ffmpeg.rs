#[cfg(target_os = "macos")]
use std::net::Shutdown;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::os::fd::AsRawFd;
#[cfg(target_os = "macos")]
use std::os::fd::OwnedFd;
#[cfg(target_os = "macos")]
use std::os::unix::net::UnixStream;
#[cfg(unix)]
use std::os::unix::process::CommandExt;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    collections::{HashMap, HashSet},
    f64::consts::{FRAC_PI_2, FRAC_PI_4, SQRT_2},
    ffi::{OsStr, OsString},
    fmt,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, ExitStatus, Stdio},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use tempfile::TempPath;

use crate::{
    Backend, Duck, Fps, Frame, FrameLayout, FrameSize, LoopCurve, MediaError,
    duck::{MIN_RAMP_S, ducker_for, voice_spans},
    probe::{StreamShape, audio_stream},
    util::{env_binary, stderr_tail},
};

pub fn ffmpeg_binary() -> String {
    env_binary("FFMPEG", "ffmpeg")
}

pub fn ffmpeg_installed() -> bool {
    let binary = PathBuf::from(ffmpeg_binary());
    if binary.components().count() > 1 {
        return binary.is_file();
    }
    let name = binary.with_extension(std::env::consts::EXE_EXTENSION);
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(&name).is_file()))
}

fn ffmpeg_encoders() -> Option<&'static HashSet<String>> {
    static ENCODERS: OnceLock<Option<HashSet<String>>> = OnceLock::new();
    ENCODERS
        .get_or_init(|| {
            let output = Command::new(ffmpeg_binary())
                .args(["-hide_banner", "-encoders"])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .ok()?;
            output.status.success().then(|| parse_encoders(&output.stdout))
        })
        .as_ref()
}

fn parse_encoders(listing: &[u8]) -> HashSet<String> {
    String::from_utf8_lossy(listing)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let flags = fields.next()?;
            if flags.len() != 6 || !matches!(flags.as_bytes()[0], b'V' | b'A' | b'S') {
                return None;
            }
            fields.next().filter(|name| *name != "=").map(str::to_string)
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    Hevc,
    HevcAlpha,
    ProRes422,
    ProRes422Standard,
    ProResLt,
    ProResProxy,
    ProRes4444,
    Vp9,
    Av1,
    WebpAnim,
    Apng,
    Gif,
}

impl Codec {
    pub fn default_pix_fmt(self) -> PixelFormat {
        match self {
            Self::H264 | Self::Hevc | Self::Vp9 | Self::Av1 => PixelFormat::Yuv420p,
            Self::HevcAlpha => PixelFormat::Ayuv,
            Self::ProRes422 | Self::ProRes422Standard | Self::ProResLt | Self::ProResProxy => PixelFormat::Yuv422p10le,
            Self::ProRes4444 => PixelFormat::Yuva444p10le,
            Self::WebpAnim | Self::Apng => PixelFormat::Rgba,
            Self::Gif => PixelFormat::Pal8,
        }
    }

    fn default_crf(self) -> Option<u8> {
        match self {
            Self::H264 | Self::Hevc => Some(18),
            Self::Vp9 | Self::Av1 => Some(32),
            Self::HevcAlpha
            | Self::ProRes422
            | Self::ProRes422Standard
            | Self::ProResLt
            | Self::ProResProxy
            | Self::ProRes4444
            | Self::WebpAnim
            | Self::Apng
            | Self::Gif => None,
        }
    }

    fn accepts(self, container: Container) -> bool {
        match self {
            Self::H264 | Self::Hevc => matches!(container, Container::Mp4 | Container::Mov | Container::Matroska),
            Self::HevcAlpha => matches!(container, Container::Mp4 | Container::Mov),
            Self::ProRes422 | Self::ProRes422Standard | Self::ProResLt | Self::ProResProxy | Self::ProRes4444 => {
                container == Container::Mov
            }
            Self::Vp9 => matches!(container, Container::WebM | Container::Matroska),
            Self::Av1 => matches!(container, Container::Mp4 | Container::WebM | Container::Matroska),
            Self::WebpAnim => container == Container::WebP,
            Self::Apng => container == Container::APng,
            Self::Gif => container == Container::Gif,
        }
    }

    fn containers(self) -> &'static str {
        match self {
            Self::H264 | Self::Hevc => ".mp4, .mov or .mkv",
            Self::HevcAlpha => ".mp4 or .mov",
            Self::ProRes422 | Self::ProRes422Standard | Self::ProResLt | Self::ProResProxy | Self::ProRes4444 => ".mov",
            Self::Vp9 => ".webm or .mkv",
            Self::Av1 => ".mp4, .mkv or .webm",
            Self::WebpAnim => ".webp",
            Self::Apng => ".apng",
            Self::Gif => ".gif",
        }
    }

    fn has_sound(self) -> bool {
        !matches!(self, Self::WebpAnim | Self::Apng | Self::Gif)
    }

    fn accepts_pixel_format(self, pix_fmt: PixelFormat) -> bool {
        match self {
            Self::H264 | Self::Hevc => matches!(
                pix_fmt,
                PixelFormat::Yuv420p | PixelFormat::Yuv420p10le | PixelFormat::Yuv422p10le | PixelFormat::Yuv444p
            ),
            Self::Vp9 => matches!(
                pix_fmt,
                PixelFormat::Yuv420p
                    | PixelFormat::Yuva420p
                    | PixelFormat::Yuv420p10le
                    | PixelFormat::Yuv422p10le
                    | PixelFormat::Yuv444p
            ),
            Self::Av1 => matches!(pix_fmt, PixelFormat::Yuv420p | PixelFormat::Yuv420p10le),
            _ => pix_fmt == self.default_pix_fmt(),
        }
    }
}

impl fmt::Display for Codec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::H264 => "H.264",
            Self::Hevc => "HEVC",
            Self::HevcAlpha => "HEVC with alpha",
            Self::ProRes422 => "ProRes 422 HQ",
            Self::ProRes422Standard => "ProRes 422",
            Self::ProResLt => "ProRes LT",
            Self::ProResProxy => "ProRes Proxy",
            Self::ProRes4444 => "ProRes 4444",
            Self::Vp9 => "VP9",
            Self::Av1 => "AV1",
            Self::WebpAnim => "animated WebP",
            Self::Apng => "APNG",
            Self::Gif => "GIF",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    Yuv420p,
    Yuva420p,
    Yuv420p10le,
    Yuv422p10le,
    Yuv444p,
    Yuva444p10le,
    Ayuv,
    Pal8,
    Rgba,
}

impl PixelFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Yuv420p => "yuv420p",
            Self::Yuva420p => "yuva420p",
            Self::Yuv420p10le => "yuv420p10le",
            Self::Yuv422p10le => "yuv422p10le",
            Self::Yuv444p => "yuv444p",
            Self::Yuva444p10le => "yuva444p10le",
            Self::Ayuv => "ayuv",
            Self::Pal8 => "pal8",
            Self::Rgba => "rgba",
        }
    }

    fn even_dimensions(self) -> (bool, bool) {
        match self {
            Self::Yuv420p | Self::Yuva420p | Self::Yuv420p10le | Self::Ayuv => (true, true),
            Self::Yuv422p10le => (true, false),
            Self::Yuv444p | Self::Yuva444p10le | Self::Pal8 | Self::Rgba => (false, false),
        }
    }

    fn subsampling(self) -> &'static str {
        match self {
            Self::Yuv420p | Self::Yuva420p | Self::Yuv420p10le => "4:2:0",
            Self::Ayuv => "4:2:0 colour",
            Self::Yuv422p10le => "4:2:2",
            Self::Yuv444p | Self::Yuva444p10le => "4:4:4",
            Self::Pal8 => "palette",
            Self::Rgba => "RGBA",
        }
    }
}

impl fmt::Display for PixelFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

const OUTPUT_EXTENSIONS: &str = ".mp4, .mov, .mkv, .webm, .gif, .webp, .apng, .wav, .mp3 or .m4a";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Container {
    Mp4,
    Mov,
    WebM,
    Gif,
    Matroska,
    WebP,
    APng,
    Wav,
    Mp3,
    M4a,
}

impl Container {
    pub fn from_path(path: impl AsRef<std::path::Path>) -> Result<Self, MediaError> {
        let path = path.as_ref();
        let extension = path.extension().and_then(OsStr::to_str).map(str::to_ascii_lowercase);
        match extension.as_deref() {
            Some("mp4") => Ok(Self::Mp4),
            Some("mov") => Ok(Self::Mov),
            Some("webm") => Ok(Self::WebM),
            Some("gif") => Ok(Self::Gif),
            Some("mkv") => Ok(Self::Matroska),
            Some("webp") => Ok(Self::WebP),
            Some("apng") => Ok(Self::APng),
            Some("wav") => Ok(Self::Wav),
            Some("mp3") => Ok(Self::Mp3),
            Some("m4a") => Ok(Self::M4a),
            Some(other) => Err(MediaError::invalid_config(format!(
                "unsupported output extension .{other}; use {OUTPUT_EXTENSIONS}"
            ))),
            None => Err(MediaError::invalid_config(format!("output path has no extension; use {OUTPUT_EXTENSIONS}"))),
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mov => "mov",
            Self::WebM => "webm",
            Self::Gif => "gif",
            Self::Matroska => "mkv",
            Self::WebP => "webp",
            Self::APng => "apng",
            Self::Wav => "wav",
            Self::Mp3 => "mp3",
            Self::M4a => "m4a",
        }
    }

    pub fn audio_codec(self) -> &'static str {
        match self {
            Self::WebM => "libopus",
            Self::Wav => "pcm_s16le",
            Self::Mp3 => "libmp3lame",
            Self::Mp4 | Self::Mov | Self::Gif | Self::Matroska | Self::WebP | Self::APng | Self::M4a => "aac",
        }
    }

    pub fn audio_bitrate(self) -> &'static str {
        match self {
            Self::WebM => "160k",
            Self::Wav => "1536k",
            Self::Mp3 | Self::Mp4 | Self::Mov | Self::Gif | Self::Matroska | Self::WebP | Self::APng | Self::M4a => {
                "192k"
            }
        }
    }

    pub fn is_audio_only(self) -> bool {
        matches!(self, Self::Wav | Self::Mp3 | Self::M4a)
    }

    pub fn temp_audio_extension(self) -> &'static str {
        match self {
            Self::WebM => "webm",
            _ => "m4a",
        }
    }

    fn supports_faststart(self) -> bool {
        matches!(self, Self::Mp4 | Self::Mov | Self::M4a)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    UltraFast,
    SuperFast,
    VeryFast,
    Faster,
    Fast,
    Medium,
    Slow,
    Slower,
    VerySlow,
}

impl Preset {
    pub fn name(self) -> &'static str {
        match self {
            Self::UltraFast => "ultrafast",
            Self::SuperFast => "superfast",
            Self::VeryFast => "veryfast",
            Self::Faster => "faster",
            Self::Fast => "fast",
            Self::Medium => "medium",
            Self::Slow => "slow",
            Self::Slower => "slower",
            Self::VerySlow => "veryslow",
        }
    }

    fn svt_av1(self) -> u8 {
        match self {
            Self::UltraFast => 12,
            Self::SuperFast => 11,
            Self::VeryFast => 10,
            Self::Faster => 9,
            Self::Fast => 8,
            Self::Medium => 6,
            Self::Slow => 4,
            Self::Slower => 2,
            Self::VerySlow => 0,
        }
    }

    fn cpu_used(self) -> u8 {
        match self {
            Self::UltraFast => 8,
            Self::SuperFast => 7,
            Self::VeryFast => 6,
            Self::Faster => 5,
            Self::Fast => 4,
            Self::Medium => 3,
            Self::Slow => 2,
            Self::Slower => 1,
            Self::VerySlow => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tune {
    Film,
    Animation,
    Grain,
    StillImage,
    FastDecode,
    ZeroLatency,
}

impl Tune {
    pub fn name(self) -> &'static str {
        match self {
            Self::Film => "film",
            Self::Animation => "animation",
            Self::Grain => "grain",
            Self::StillImage => "stillimage",
            Self::FastDecode => "fastdecode",
            Self::ZeroLatency => "zerolatency",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hardware {
    #[default]
    Auto,
    Software,
    VideoToolbox,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioInput {
    pub path: PathBuf,
    pub start_s: f64,
    pub trim_start_s: f64,
    pub trim_end_s: Option<f64>,
    pub volume: f64,
    pub envelope: Vec<(f64, f64)>,
    pub looped: bool,
    pub loop_length_s: Option<f64>,
    pub loop_offset_s: f64,
    pub pan: f64,
    pub playback_rate: f64,
    pub pitch_semitones: f64,
    pub lowpass_hz: Option<f64>,
    pub highpass_hz: Option<f64>,
    pub preserve_pitch: bool,
    pub loop_curve: LoopCurve,
    pub stream_index: usize,
    pub voice: bool,
    pub duck: Option<Duck>,
}

const MAX_ENVELOPE_POINTS: usize = 64;

impl AudioInput {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            start_s: 0.0,
            trim_start_s: 0.0,
            trim_end_s: None,
            volume: 1.0,
            envelope: Vec::new(),
            looped: false,
            loop_length_s: None,
            loop_offset_s: 0.0,
            pan: 0.0,
            playback_rate: 1.0,
            pitch_semitones: 0.0,
            lowpass_hz: None,
            highpass_hz: None,
            preserve_pitch: true,
            loop_curve: LoopCurve::Extend,
            stream_index: 0,
            voice: false,
            duck: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EncoderConfig {
    pub output: PathBuf,
    pub size: FrameSize,
    pub fps: Fps,
    pub frames: u64,
    pub codec: Codec,
    pub crf: Option<u8>,
    pub bitrate: Option<u64>,
    pub hardware: Hardware,
    pub pix_fmt: Option<PixelFormat>,
    pub input: FrameLayout,
    pub audio: Vec<AudioInput>,
    pub loudness: Option<f64>,
    pub backend: Backend,
    pub preset: Option<Preset>,
    pub tune: Option<Tune>,
    pub gop: Option<u32>,
    pub max_rate: Option<u64>,
    pub audio_bitrate: Option<u64>,
    pub loop_count: Option<u16>,
    pub draft: bool,
    pub threads: Option<u32>,
    pub faststart: bool,
}

impl EncoderConfig {
    const VP9_THREADS: u32 = 4;
    // why: ffmpeg keeps a bit rate and its doubled buffer as signed 64-bit integers.
    const MAX_RATE: u64 = i64::MAX as u64 / 2;
    pub fn new(output: impl Into<PathBuf>, size: FrameSize, fps: Fps, frames: u64, codec: Codec) -> Self {
        Self {
            output: output.into(),
            size,
            fps,
            frames,
            codec,
            crf: codec.default_crf(),
            bitrate: None,
            hardware: Hardware::default(),
            pix_fmt: None,
            input: FrameLayout::Rgba,
            audio: Vec::new(),
            loudness: None,
            backend: Backend::Auto,
            preset: None,
            tune: None,
            gop: None,
            max_rate: None,
            audio_bitrate: None,
            loop_count: None,
            draft: false,
            threads: None,
            faststart: true,
        }
    }

    pub fn container(&self) -> Result<Container, MediaError> {
        Container::from_path(&self.output)
    }

    pub fn duration_s(&self) -> f64 {
        self.fps.duration_s(self.frames)
    }

    pub fn resolved_pix_fmt(&self) -> PixelFormat {
        self.pix_fmt.unwrap_or_else(|| self.codec.default_pix_fmt())
    }

    pub fn ffmpeg_only_option(&self) -> Option<&'static str> {
        let vp9_alpha = self.codec == Codec::Vp9 && self.pix_fmt == Some(PixelFormat::Yuva420p);
        if self.preset.is_some() {
            Some("--preset")
        } else if self.tune.is_some() {
            Some("--tune")
        } else if self.gop.is_some() {
            Some("--gop")
        } else if self.max_rate.is_some() {
            Some("--max-rate")
        } else if self.audio_bitrate.is_some() {
            Some("--audio-bitrate")
        } else if self.loop_count.is_some() {
            Some("--loop-count")
        } else if self.pix_fmt.is_some_and(|format| format != self.codec.default_pix_fmt()) && !vp9_alpha {
            Some("--pixel-format")
        } else {
            None
        }
    }

    pub fn validate(&self) -> Result<(), MediaError> {
        if self.size.width == 0 || self.size.height == 0 {
            return Err(MediaError::invalid_config(format!("frame size must be non-zero, got {}", self.size)));
        }
        if self.frames == 0 {
            return Err(MediaError::invalid_config("frame count must be non-zero"));
        }
        if self.fps.num() == 0 || self.fps.den() == 0 {
            return Err(MediaError::invalid_config(format!("fps must be positive, got {}", self.fps.as_arg())));
        }
        let container = self.container()?;
        if !self.codec.accepts(container) {
            return Err(MediaError::invalid_config(format!(
                "{} cannot be written to .{}; use {}",
                self.codec,
                container.extension(),
                self.codec.containers()
            )));
        }
        if self.codec == Codec::Gif {
            // why: GIF stores each frame's delay in hundredths of a second, so players slow the animation above 50 fps.
            if u64::from(self.fps.num()) > 50 * u64::from(self.fps.den()) {
                return Err(MediaError::invalid_config(format!(
                    "GIF cannot play faster than 50 fps, got {}; pass --fps 50 or lower. --fps keeps the frame count, so the video's length changes with it",
                    self.fps.as_arg()
                )));
            }
            if self.pix_fmt.is_some() {
                return Err(MediaError::invalid_config("GIF chooses its own palette; leave pix_fmt unset"));
            }
        }
        if !self.codec.has_sound() && !self.audio.is_empty() {
            return Err(MediaError::invalid_config(format!(
                "{} has no sound; remove the audio inputs or write an .mp4",
                self.codec
            )));
        }
        if let Some(format) = self.pix_fmt
            && !self.codec.accepts_pixel_format(format)
        {
            return Err(MediaError::invalid_config(format!(
                "{} cannot be encoded as {format}; leave --pixel-format unset or pick one the codec takes",
                self.codec
            )));
        }
        if self.input.is_4_2_0() {
            let layout = self.input.as_str();
            if !matches!(self.codec, Codec::H264 | Codec::Hevc | Codec::Vp9 | Codec::Av1) {
                return Err(MediaError::invalid_config(format!(
                    "{layout} frames are for H.264, HEVC, VP9 and AV1, not {}",
                    self.codec
                )));
            }
            if self.resolved_pix_fmt() != PixelFormat::Yuv420p {
                return Err(MediaError::invalid_config(format!(
                    "{layout} frames are 8-bit 4:2:0, so the pixel format must be yuv420p"
                )));
            }
            if !(self.size.width.is_multiple_of(2) && self.size.height.is_multiple_of(2)) {
                return Err(MediaError::invalid_config(format!(
                    "{layout} frames need an even width and height, got {}",
                    self.size
                )));
            }
        }
        if let Some(preset) = self.preset
            && !matches!(self.codec, Codec::H264 | Codec::Hevc | Codec::Vp9 | Codec::Av1)
        {
            return Err(MediaError::invalid_config(format!(
                "--preset {} applies to H.264, HEVC, VP9 and AV1, not {}",
                preset.name(),
                self.codec
            )));
        }
        if let Some(tune) = self.tune {
            match self.codec {
                Codec::H264 => {}
                Codec::Hevc if matches!(tune, Tune::Film | Tune::StillImage) => {
                    return Err(MediaError::invalid_config(format!(
                        "--tune {} is not an HEVC tune; HEVC takes animation, grain, fastdecode or zerolatency",
                        tune.name()
                    )));
                }
                Codec::Hevc => {}
                _ => {
                    return Err(MediaError::invalid_config(format!(
                        "--tune applies to H.264 and HEVC, not {}",
                        self.codec
                    )));
                }
            }
        }
        if self.gop == Some(0) {
            return Err(MediaError::invalid_config("--gop must be at least 1"));
        }
        if self.gop.is_some() && !matches!(self.codec, Codec::H264 | Codec::Hevc | Codec::Vp9 | Codec::Av1) {
            return Err(MediaError::invalid_config(format!(
                "--gop applies to H.264, HEVC, VP9 and AV1, not {}",
                self.codec
            )));
        }
        if self.max_rate == Some(0) {
            return Err(MediaError::invalid_config("--max-rate must be positive"));
        }
        if let Some(rate) = self.max_rate
            && rate > Self::MAX_RATE
        {
            return Err(MediaError::invalid_config(format!(
                "--max-rate must be at most {}, got {rate}",
                Self::MAX_RATE
            )));
        }
        if self.max_rate.is_some() && !matches!(self.codec, Codec::H264 | Codec::Hevc) {
            return Err(MediaError::invalid_config(format!(
                "--max-rate applies to H.264 and HEVC, not {}",
                self.codec
            )));
        }
        if self.loop_count.is_some() && !matches!(self.codec, Codec::Gif | Codec::WebpAnim | Codec::Apng) {
            return Err(MediaError::invalid_config(format!(
                "--loop-count applies to GIF, animated WebP and APNG, not {}",
                self.codec
            )));
        }
        if self.audio_bitrate == Some(0) {
            return Err(MediaError::invalid_config("--audio-bitrate must be positive"));
        }
        if self.audio_bitrate.is_some() && container == Container::Wav {
            return Err(MediaError::invalid_config("WAV is uncompressed; --audio-bitrate does not apply"));
        }
        match self.codec {
            Codec::Av1 if av1_encoder().is_none() => {
                return Err(MediaError::invalid_config(
                    "this ffmpeg has no AV1 encoder: AV1 needs libsvtav1 or libaom-av1; install an ffmpeg built with one, or point FFMPEG at one that has it",
                ));
            }
            Codec::WebpAnim => ensure_encoder("libwebp_anim", "animated WebP")?,
            Codec::Apng => ensure_encoder("apng", "APNG")?,
            _ => {}
        }
        let pix_fmt = self.resolved_pix_fmt();
        let (even_width, even_height) = pix_fmt.even_dimensions();
        let odd = |value: u32| !value.is_multiple_of(2);
        if (even_width && odd(self.size.width)) || (even_height && odd(self.size.height)) {
            if self.codec == Codec::HevcAlpha {
                return Err(MediaError::invalid_config(format!(
                    "HEVC with alpha needs an even width and height, got {}",
                    self.size
                )));
            }
            let requirement = if even_height { "even width and height" } else { "an even width" };
            return Err(MediaError::invalid_config(format!(
                "{pix_fmt} ({}) needs {requirement}, got {}",
                pix_fmt.subsampling(),
                self.size
            )));
        }
        validate_audio_inputs(&self.audio)?;
        if let Some(target) = self.loudness
            && !(-70.0..=-5.0).contains(&target)
        {
            return Err(MediaError::invalid_config(format!("loudness must be from -70 to -5 LUFS, got {target}")));
        }
        self.effective_hardware()?;
        Ok(())
    }

    fn normalize_filter(&self, measured: Option<LoudnessMeasure>) -> Result<Option<String>, MediaError> {
        match (self.loudness, self.audio.is_empty()) {
            (Some(target), false) => match measured {
                Some(measured) => Ok(Some(loudness_apply_filter(target, measured))),
                None => {
                    Err(MediaError::invalid_config("loudness is applied after a measuring pass: spawn the encoder"))
                }
            },
            _ => Ok(None),
        }
    }

    pub fn arguments(&self) -> Result<Vec<OsString>, MediaError> {
        let filter = self.filtergraph(None)?.map(AudioFilter::Inline);
        self.arguments_with(filter.as_ref())
    }

    fn arguments_with(&self, filter: Option<&AudioFilter>) -> Result<Vec<OsString>, MediaError> {
        self.validate()?;
        let container = self.container()?;
        let hardware = self.resolved_hardware()?;
        let pix_fmt = self.resolved_pix_fmt();
        let mut args = Vec::new();

        for name in ["-hide_banner", "-loglevel", "error", "-y"] {
            flag(&mut args, name);
        }
        pair(&mut args, "-f", "rawvideo");
        pair(&mut args, "-pix_fmt", self.input.as_str());
        pair(&mut args, "-s", self.size.to_string());
        pair(&mut args, "-r", self.fps.as_arg());
        pair(&mut args, "-i", "pipe:0");
        push_audio_inputs(&mut args, &self.audio);
        if self.audio.is_empty() {
            flag(&mut args, "-an");
        }

        match self.codec {
            Codec::Gif => {
                pair(&mut args, "-filter_complex", gif_palette_graph(self.size, self.frames));
                self.push_codec_args(&mut args, hardware);
            }
            Codec::WebpAnim | Codec::Apng => {
                self.push_codec_args(&mut args, hardware);
                pair(&mut args, "-pix_fmt", pix_fmt.as_str());
            }
            _ => {
                pair(&mut args, "-vf", video_filter(self.codec, pix_fmt, self.input));
                self.push_codec_args(&mut args, hardware);
                pair(&mut args, "-pix_fmt", pix_fmt.as_str());
                pair(&mut args, "-colorspace", "bt709");
                pair(&mut args, "-color_primaries", "bt709");
                pair(&mut args, "-color_trc", "bt709");
                pair(&mut args, "-color_range", "tv");
            }
        }

        if let Some(filter) = filter {
            filter.push(&mut args);
            pair(&mut args, "-map", "0:v:0");
            pair(&mut args, "-map", "[aout]");
            pair(&mut args, "-c:a", container.audio_codec());
            pair(
                &mut args,
                "-b:a",
                self.audio_bitrate.map_or_else(|| container.audio_bitrate().to_owned(), |rate| rate.to_string()),
            );
            pair(&mut args, "-t", seconds(self.duration_s()));
        }
        if self.faststart && container.supports_faststart() {
            pair(&mut args, "-movflags", "+faststart");
        }
        args.push(self.output.as_os_str().to_owned());
        Ok(args)
    }

    fn join_arguments_with_audio(&self, list: &Path, audio: &Path) -> Result<Vec<OsString>, MediaError> {
        let container = self.container()?;
        let mut args = Vec::new();
        for name in ["-hide_banner", "-loglevel", "error", "-y"] {
            flag(&mut args, name);
        }
        pair(&mut args, "-f", "concat");
        pair(&mut args, "-safe", "0");
        pair(&mut args, "-i", list.as_os_str().to_owned());
        pair(&mut args, "-i", audio.as_os_str().to_owned());
        pair(&mut args, "-map", "0:v:0");
        pair(&mut args, "-map", "1:a:0");
        pair(&mut args, "-c:v", "copy");
        pair(&mut args, "-c:a", "copy");
        if self.faststart && container.supports_faststart() {
            pair(&mut args, "-movflags", "+faststart");
        }
        args.push(self.output.as_os_str().to_owned());
        Ok(args)
    }

    fn join_arguments(&self, list: &Path, filter: Option<&AudioFilter>) -> Result<Vec<OsString>, MediaError> {
        let container = self.container()?;
        let mut args = Vec::new();
        for name in ["-hide_banner", "-loglevel", "error", "-y"] {
            flag(&mut args, name);
        }
        pair(&mut args, "-f", "concat");
        pair(&mut args, "-safe", "0");
        pair(&mut args, "-i", list.as_os_str().to_owned());
        push_audio_inputs(&mut args, &self.audio);
        pair(&mut args, "-c:v", "copy");
        if let Some(filter) = filter {
            filter.push(&mut args);
            pair(&mut args, "-map", "0:v:0");
            pair(&mut args, "-map", "[aout]");
            pair(&mut args, "-c:a", container.audio_codec());
            pair(
                &mut args,
                "-b:a",
                self.audio_bitrate.map_or_else(|| container.audio_bitrate().to_owned(), |rate| rate.to_string()),
            );
            pair(&mut args, "-t", seconds(self.duration_s()));
        }
        if container.supports_faststart() {
            pair(&mut args, "-movflags", "+faststart");
        }
        args.push(self.output.as_os_str().to_owned());
        Ok(args)
    }

    fn needs_software(&self) -> bool {
        self.preset.is_some()
            || self.tune.is_some()
            || self.gop.is_some()
            || self.max_rate.is_some()
            || self.pix_fmt.is_some()
    }

    fn hardware_request(&self) -> Result<Hardware, MediaError> {
        if !self.needs_software() {
            return Ok(self.hardware);
        }
        if self.hardware == Hardware::VideoToolbox {
            return Err(MediaError::invalid_config(
                "--preset, --tune, --gop, --max-rate and --pixel-format need the software encoder; use --hardware software",
            ));
        }
        Ok(Hardware::Software)
    }

    fn filtergraph(&self, measured: Option<LoudnessMeasure>) -> Result<Option<String>, MediaError> {
        if self.audio.is_empty() {
            return Ok(None);
        }
        let normalize = self.normalize_filter(measured)?;
        Ok(Some(audio_graph(&self.audio, &stream_shapes(&self.audio), self.duration_s(), 1, normalize.as_deref())))
    }

    fn effective_hardware(&self) -> Result<Hardware, MediaError> {
        requested_hardware(self.codec, self.hardware_request()?)
    }

    fn resolved_hardware(&self) -> Result<Hardware, MediaError> {
        resolve_hardware(self.codec, self.hardware_request()?)
    }

    fn preset_or(&self, default: Preset) -> Preset {
        self.preset.or(self.draft.then_some(Preset::UltraFast)).unwrap_or(default)
    }

    fn push_codec_args(&self, args: &mut Vec<OsString>, hardware: Hardware) {
        let videotoolbox = hardware == Hardware::VideoToolbox;
        match self.codec {
            Codec::H264 if videotoolbox => {
                pair(args, "-c:v", "h264_videotoolbox");
                pair(args, "-b:v", self.videotoolbox_bitrate());
            }
            Codec::H264 => {
                pair(args, "-c:v", "libx264");
                pair(args, "-preset", self.preset_or(Preset::VeryFast).name());
                self.push_threads(args);
                self.push_tune(args);
                self.push_gop(args);
                self.push_rate_args(args);
            }
            Codec::Hevc if videotoolbox => {
                pair(args, "-c:v", "hevc_videotoolbox");
                pair(args, "-b:v", self.videotoolbox_bitrate());
                pair(args, "-tag:v", "hvc1");
            }
            Codec::Hevc => {
                pair(args, "-c:v", "libx265");
                pair(args, "-preset", self.preset_or(Preset::VeryFast).name());
                self.push_threads(args);
                self.push_tune(args);
                self.push_gop(args);
                self.push_rate_args(args);
                pair(args, "-tag:v", "hvc1");
            }
            Codec::HevcAlpha => {
                pair(args, "-c:v", "hevc_videotoolbox");
                pair(args, "-alpha_quality", "1");
                pair(args, "-b:v", self.videotoolbox_bitrate());
                pair(args, "-tag:v", "hvc1");
            }
            Codec::ProResProxy => push_prores(args, "0"),
            Codec::ProResLt => push_prores(args, "1"),
            Codec::ProRes422Standard => push_prores(args, "2"),
            Codec::ProRes422 => push_prores(args, "3"),
            Codec::ProRes4444 => push_prores(args, "4"),
            Codec::Vp9 => {
                pair(args, "-c:v", "libvpx-vp9");
                pair(args, "-row-mt", "1");
                pair(args, "-threads", self.threads.unwrap_or(Self::VP9_THREADS).to_string());
                pair(args, "-tile-columns", "2");
                pair(args, "-cpu-used", self.preset_or(Preset::Fast).cpu_used().to_string());
                self.push_gop(args);
                self.push_rate_args(args);
            }
            Codec::Av1 => {
                match av1_encoder() {
                    Some("libaom-av1") => {
                        pair(args, "-c:v", "libaom-av1");
                        pair(args, "-cpu-used", self.preset_or(Preset::Fast).cpu_used().to_string());
                        pair(args, "-row-mt", "1");
                    }
                    _ => {
                        pair(args, "-c:v", "libsvtav1");
                        pair(args, "-preset", self.preset_or(Preset::Fast).svt_av1().to_string());
                    }
                }
                self.push_threads(args);
                self.push_gop(args);
                self.push_rate_args(args);
            }
            Codec::WebpAnim => {
                pair(args, "-c:v", "libwebp_anim");
                pair(args, "-lossless", "0");
                pair(args, "-quality", "90");
                pair(args, "-loop", self.loop_count.unwrap_or(0).to_string());
            }
            Codec::Apng => {
                pair(args, "-c:v", "apng");
                pair(args, "-pred", "mixed");
                pair(args, "-plays", self.loop_count.unwrap_or(0).to_string());
            }
            Codec::Gif => {
                pair(args, "-c:v", "gif");
                // why: GIF counts repeats, not plays; -loop -1 writes no loop block, so the GIF plays once.
                pair(args, "-loop", gif_loop(self.loop_count).to_string());
            }
        }
    }

    fn push_threads(&self, args: &mut Vec<OsString>) {
        if let Some(threads) = self.threads {
            pair(args, "-threads", threads.to_string());
        }
    }

    fn push_tune(&self, args: &mut Vec<OsString>) {
        if let Some(tune) = self.tune {
            pair(args, "-tune", tune.name());
        }
    }

    fn push_gop(&self, args: &mut Vec<OsString>) {
        if let Some(gop) = self.gop {
            pair(args, "-g", gop.to_string());
        }
    }

    fn push_rate_args(&self, args: &mut Vec<OsString>) {
        if let Some(rate) = self.max_rate {
            pair(args, "-maxrate", rate.to_string());
            pair(args, "-bufsize", (rate * 2).to_string());
        }
        if let Some(bitrate) = self.bitrate {
            pair(args, "-b:v", bitrate.to_string());
            return;
        }
        if let Some(crf) = self.crf.or_else(|| self.codec.default_crf()) {
            pair(args, "-crf", crf.to_string());
            if matches!(self.codec, Codec::Vp9 | Codec::Av1) {
                pair(args, "-b:v", "0");
            }
        }
    }

    fn videotoolbox_bitrate(&self) -> String {
        self.bitrate.unwrap_or(12_000_000).to_string()
    }
}

fn push_prores(args: &mut Vec<OsString>, profile: &str) {
    pair(args, "-c:v", "prores_ks");
    pair(args, "-profile:v", profile);
}

fn av1_encoder() -> Option<&'static str> {
    match ffmpeg_encoders() {
        Some(listed) => ["libsvtav1", "libaom-av1"].into_iter().find(|name| listed.contains(*name)),
        None => Some("libsvtav1"),
    }
}

fn ensure_encoder(name: &str, purpose: &str) -> Result<(), MediaError> {
    match ffmpeg_encoders() {
        Some(listed) if !listed.contains(name) => Err(MediaError::invalid_config(format!(
            "this ffmpeg has no {name} encoder, which {purpose} needs; install an ffmpeg built with it, or point FFMPEG at one that has it"
        ))),
        _ => Ok(()),
    }
}

fn requested_hardware(codec: Codec, hardware: Hardware) -> Result<Hardware, MediaError> {
    if codec == Codec::HevcAlpha {
        if !cfg!(target_os = "macos") {
            return Err(MediaError::invalid_config("HEVC with alpha needs macOS"));
        }
        if hardware == Hardware::Software {
            return Err(MediaError::invalid_config("HEVC with alpha needs VideoToolbox; software cannot encode it"));
        }
        return Ok(Hardware::VideoToolbox);
    }
    match hardware {
        Hardware::Software => Ok(Hardware::Software),
        Hardware::VideoToolbox => {
            if !cfg!(target_os = "macos") {
                return Err(MediaError::invalid_config("VideoToolbox is only available on macOS"));
            }
            if !matches!(codec, Codec::H264 | Codec::Hevc) {
                return Err(MediaError::invalid_config(format!("VideoToolbox cannot encode {codec}; use software")));
            }
            Ok(Hardware::VideoToolbox)
        }
        Hardware::Auto => {
            if cfg!(target_os = "macos") && matches!(codec, Codec::H264 | Codec::Hevc) {
                Ok(Hardware::VideoToolbox)
            } else {
                Ok(Hardware::Software)
            }
        }
    }
}

const X264_OUTRUNS_HARDWARE_CORES: usize = 8;

pub fn resolve_hardware(codec: Codec, requested: Hardware) -> Result<Hardware, MediaError> {
    let hardware = requested_hardware(codec, requested)?;
    if codec == Codec::HevcAlpha {
        return match ffmpeg_encoders() {
            Some(listed) if !listed.contains("hevc_videotoolbox") => Err(MediaError::invalid_config(
                "this ffmpeg has no hevc_videotoolbox encoder, which HEVC with alpha needs; use a newer ffmpeg or --encoder native",
            )),
            _ => Ok(hardware),
        };
    }
    if requested != Hardware::Auto || hardware != Hardware::VideoToolbox {
        return Ok(hardware);
    }
    let cores = thread::available_parallelism().map_or(1, std::num::NonZero::get);
    if codec == Codec::H264 && cores >= X264_OUTRUNS_HARDWARE_CORES {
        return Ok(Hardware::Software);
    }
    Ok(choose_auto_hardware(videotoolbox_encoder(codec), ffmpeg_encoders()))
}

fn videotoolbox_encoder(codec: Codec) -> Option<&'static str> {
    match codec {
        Codec::H264 => Some("h264_videotoolbox"),
        Codec::Hevc | Codec::HevcAlpha => Some("hevc_videotoolbox"),
        Codec::ProRes422
        | Codec::ProRes422Standard
        | Codec::ProResLt
        | Codec::ProResProxy
        | Codec::ProRes4444
        | Codec::Vp9
        | Codec::Av1
        | Codec::WebpAnim
        | Codec::Apng
        | Codec::Gif => None,
    }
}

fn choose_auto_hardware(encoder: Option<&str>, listed: Option<&HashSet<String>>) -> Hardware {
    match (encoder, listed) {
        (Some(name), Some(encoders)) if encoders.contains(name) => Hardware::VideoToolbox,
        _ => Hardware::Software,
    }
}

#[derive(Clone, Debug)]
pub struct FfmpegProcess(Arc<Mutex<Child>>);

impl FfmpegProcess {
    pub(crate) fn new(child: Child) -> Self {
        Self(Arc::new(Mutex::new(child)))
    }

    fn lock(&self) -> MutexGuard<'_, Child> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn try_status(&self) -> std::io::Result<Option<ExitStatus>> {
        self.lock().try_wait()
    }

    pub fn kill(&self) {
        let _ = self.lock().kill();
    }

    pub(crate) fn wait(&self, limit: Option<Duration>) -> std::io::Result<ExitStatus> {
        let deadline = limit.map(|limit| Instant::now() + limit);
        let mut pause = Duration::from_millis(1);
        loop {
            let status = self.lock().try_wait()?;
            if let Some(status) = status {
                return Ok(status);
            }
            if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                self.kill();
            }
            thread::sleep(pause);
            pause = (pause * 2).min(Duration::from_millis(10));
        }
    }
}

enum FfmpegStdin {
    Pipe(ChildStdin),
    #[cfg(target_os = "macos")]
    Unix(UnixStream),
}

impl FfmpegStdin {
    fn write_all(&mut self, data: &[u8]) -> std::io::Result<()> {
        match self {
            Self::Pipe(pipe) => pipe.write_all(data),
            #[cfg(target_os = "macos")]
            Self::Unix(stream) => stream.write_all(data),
        }
    }
}

#[cfg(target_os = "macos")]
fn open_socket_stdin() -> Option<(FfmpegStdin, Stdio)> {
    const SOL_SOCKET: i32 = 0xffff;
    const SO_SNDBUF: i32 = 0x1001;
    const SO_RCVBUF: i32 = 0x1002;
    const SO_NOSIGPIPE: i32 = 0x1022;
    const SOCKET_BUF_BYTES: i32 = 1 << 20;

    unsafe extern "C" {
        fn setsockopt(socket: i32, level: i32, name: i32, value: *const std::ffi::c_void, len: u32) -> i32;
    }

    let (writer, reader) = UnixStream::pair().ok()?;
    let buf_size = SOCKET_BUF_BYTES;
    let no_sigpipe = 1i32;
    // SAFETY: writer and reader are valid open socket file descriptors; pointers reference live stack i32 values.
    unsafe {
        setsockopt(
            writer.as_raw_fd(),
            SOL_SOCKET,
            SO_SNDBUF,
            (&raw const buf_size).cast(),
            std::mem::size_of::<i32>() as u32,
        );
        setsockopt(
            writer.as_raw_fd(),
            SOL_SOCKET,
            SO_NOSIGPIPE,
            (&raw const no_sigpipe).cast(),
            std::mem::size_of::<i32>() as u32,
        );
        setsockopt(
            reader.as_raw_fd(),
            SOL_SOCKET,
            SO_RCVBUF,
            (&raw const buf_size).cast(),
            std::mem::size_of::<i32>() as u32,
        );
    }
    let _ = writer.shutdown(Shutdown::Read);
    let _ = reader.shutdown(Shutdown::Write);
    let owned: OwnedFd = reader.into();
    Some((FfmpegStdin::Unix(writer), Stdio::from(owned)))
}

#[cfg(target_os = "linux")]
fn enlarge_linux_pipe(pipe: &ChildStdin) {
    const F_SETPIPE_SZ: i32 = 1031;
    const PIPE_BUF_BYTES: i32 = 1 << 20;

    unsafe extern "C" {
        fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    }

    // SAFETY: pipe is an open pipe fd and F_SETPIPE_SZ takes a single c_int buffer size argument.
    unsafe {
        let _ = fcntl(pipe.as_raw_fd(), F_SETPIPE_SZ, PIPE_BUF_BYTES);
    }
}

pub struct FfmpegEncoder {
    config: EncoderConfig,
    process: FfmpegProcess,
    stdin: Option<FfmpegStdin>,
    stderr: Option<JoinHandle<String>>,
    frames_written: u64,
    finished: bool,
    _filter: Option<AudioFilter>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EncodeSummary {
    pub output: PathBuf,
    pub frames: u64,
    pub duration_s: f64,
    pub bytes: u64,
}

impl FfmpegEncoder {
    pub fn spawn(config: EncoderConfig) -> Result<Self, MediaError> {
        config.validate()?;
        let measured = match config.loudness {
            Some(target) if !config.audio.is_empty() => {
                Some(measure_loudness(&config.audio, config.duration_s(), target)?)
            }
            _ => None,
        };
        let filter = config.filtergraph(measured)?.map(AudioFilter::new).transpose()?;
        let args = config.arguments_with(filter.as_ref())?;
        let binary = ffmpeg_binary();
        let mut command = Command::new(&binary);
        #[cfg(target_os = "macos")]
        let socket_stdin = open_socket_stdin();
        #[cfg(not(target_os = "macos"))]
        let socket_stdin: Option<(FfmpegStdin, Stdio)> = None;
        let (pre_stdin, stdin_stdio) = match socket_stdin {
            Some((writer, stdio)) => (Some(writer), stdio),
            None => (None, Stdio::piped()),
        };
        command.args(&args).stdin(stdin_stdio).stdout(Stdio::null()).stderr(Stdio::piped());
        #[cfg(unix)]
        command.process_group(0);
        #[cfg(windows)]
        command.creation_flags(CREATE_NEW_PROCESS_GROUP);
        let mut child = command.spawn().map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                if config.codec == Codec::Gif {
                    MediaError::gif_needs_ffmpeg(&binary)
                } else {
                    MediaError::ffmpeg_not_found(&binary)
                }
            } else {
                MediaError::io(format!("spawn {binary}"), error)
            }
        })?;
        let stdin = match pre_stdin {
            Some(writer) => writer,
            None => {
                let pipe = child
                    .stdin
                    .take()
                    .ok_or_else(|| MediaError::io("ffmpeg stdin", std::io::Error::other("stdin was not piped")))?;
                #[cfg(target_os = "linux")]
                enlarge_linux_pipe(&pipe);
                FfmpegStdin::Pipe(pipe)
            }
        };
        let stderr_pipe = child
            .stderr
            .take()
            .ok_or_else(|| MediaError::io("ffmpeg stderr", std::io::Error::other("stderr was not piped")))?;
        let process = FfmpegProcess::new(child);
        let stderr =
            match thread::Builder::new().name("nsh-media-ffmpeg-stderr".into()).spawn(move || read_stderr(stderr_pipe))
            {
                Ok(handle) => handle,
                Err(error) => {
                    process.kill();
                    let _ = process.wait(None);
                    return Err(MediaError::io("spawn the ffmpeg stderr thread", error));
                }
            };
        Ok(Self {
            config,
            process,
            stdin: Some(stdin),
            stderr: Some(stderr),
            frames_written: 0,
            finished: false,
            _filter: filter,
        })
    }

    pub fn config(&self) -> &EncoderConfig {
        &self.config
    }

    pub fn process(&self) -> FfmpegProcess {
        self.process.clone()
    }

    pub fn write_frame(&mut self, frame: &Frame) -> Result<(), MediaError> {
        if self.frames_written >= self.config.frames {
            return Err(MediaError::Writer(format!(
                "frame {} exceeds the configured {} frames",
                self.frames_written, self.config.frames
            )));
        }
        if frame.size() != self.config.size {
            return Err(MediaError::invalid_frame(format!("frame is {}, expected {}", frame.size(), self.config.size)));
        }
        if frame.layout() != self.config.input {
            return Err(MediaError::invalid_frame(format!(
                "frame is {} and the encoder takes {}",
                frame.layout().as_str(),
                self.config.input.as_str()
            )));
        }
        let Some(stdin) = self.stdin.as_mut() else {
            return Err(MediaError::Writer("the encoder is already finishing".into()));
        };
        match stdin.write_all(frame.data()) {
            Ok(()) => {
                self.frames_written += 1;
                Ok(())
            }
            Err(error) => Err(self.stop_after(error)),
        }
    }

    pub fn finish(mut self) -> Result<EncodeSummary, MediaError> {
        drop(self.stdin.take());
        let status = self.process.wait(None).map_err(|error| MediaError::io("wait for ffmpeg", error))?;
        let stderr = self.take_stderr();
        self.finished = true;
        if !status.success() {
            return Err(MediaError::FfmpegFailed { status: status.to_string(), stderr_tail: stderr_tail(&stderr) });
        }
        if self.frames_written != self.config.frames {
            return Err(MediaError::Writer(format!(
                "the encoder received {} of {} frames",
                self.frames_written, self.config.frames
            )));
        }
        let bytes = std::fs::metadata(&self.config.output)
            .map_err(|error| MediaError::io(format!("stat {}", self.config.output.display()), error))?
            .len();
        Ok(EncodeSummary {
            output: self.config.output.clone(),
            frames: self.frames_written,
            duration_s: self.config.duration_s(),
            bytes,
        })
    }

    fn stop_after(&mut self, error: std::io::Error) -> MediaError {
        self.finished = true;
        drop(self.stdin.take());
        let status = self.process.wait(None);
        let stderr = self.take_stderr();
        match status {
            Ok(status) if !status.success() => {
                MediaError::FfmpegFailed { status: status.to_string(), stderr_tail: stderr_tail(&stderr) }
            }
            _ => MediaError::io("write to ffmpeg's stdin", error),
        }
    }

    fn take_stderr(&mut self) -> String {
        self.stderr.take().and_then(|handle| handle.join().ok()).unwrap_or_default()
    }
}

impl Drop for FfmpegEncoder {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        drop(self.stdin.take());
        self.process.kill();
        let _ = self.process.wait(None);
        if let Some(handle) = self.stderr.take() {
            let _ = handle.join();
        }
    }
}

pub(crate) fn read_stderr(mut pipe: impl Read) -> String {
    let mut bytes = Vec::new();
    let _ = pipe.read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(windows)]
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

fn flag(args: &mut Vec<OsString>, name: &str) {
    args.push(OsString::from(name));
}

fn pair(args: &mut Vec<OsString>, name: &str, value: impl Into<OsString>) {
    args.push(OsString::from(name));
    args.push(value.into());
}

fn seconds(value: f64) -> String {
    format!("{value:.6}")
}

fn gif_loop(loop_count: Option<u16>) -> i32 {
    match loop_count.unwrap_or(0) {
        0 => 0,
        1 => -1,
        plays => i32::from(plays) - 1,
    }
}

const GIF_SHARED_PALETTE: &str =
    "split[a][b];[a]palettegen[p];[b][p]paletteuse=dither=bayer:bayer_scale=3:diff_mode=rectangle";
const GIF_PALETTE_PER_FRAME: &str =
    "split[a][b];[a]palettegen=stats_mode=single[p];[b][p]paletteuse=new=1:dither=bayer:bayer_scale=3";
const GIF_BUFFER_LIMIT_BYTES: u64 = 1 << 30;

// why: ffmpeg holds every RGBA frame in memory until a shared palette is ready, but that file is far smaller.
fn gif_palette_graph(size: FrameSize, frames: u64) -> &'static str {
    let buffered = size.rgba_len() as u64 * frames;
    if buffered <= GIF_BUFFER_LIMIT_BYTES { GIF_SHARED_PALETTE } else { GIF_PALETTE_PER_FRAME }
}

pub fn join_segments(config: &EncoderConfig, segments: &[PathBuf], list: &Path) -> Result<(), MediaError> {
    join_segments_with_audio(config, segments, list, None)
}

pub fn join_segments_with_audio(
    config: &EncoderConfig,
    segments: &[PathBuf],
    list: &Path,
    pre_encoded_audio: Option<&Path>,
) -> Result<(), MediaError> {
    config.validate()?;
    let mut text = String::new();
    for segment in segments {
        let quoted = segment.to_string_lossy().replace('\'', "'\\''");
        text.push_str(&format!("file '{quoted}'\n"));
    }
    std::fs::write(list, text).map_err(|error| MediaError::io(format!("writing {}", list.display()), error))?;
    let mut _filter: Option<AudioFilter> = None;
    let args = if let Some(audio_path) = pre_encoded_audio {
        config.join_arguments_with_audio(list, audio_path)?
    } else {
        let measured = match config.loudness {
            Some(target) if !config.audio.is_empty() => {
                Some(measure_loudness(&config.audio, config.duration_s(), target)?)
            }
            _ => None,
        };
        _filter = config.filtergraph(measured)?.map(AudioFilter::new).transpose()?;
        config.join_arguments(list, _filter.as_ref())?
    };
    let binary = ffmpeg_binary();
    let output = Command::new(&binary)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                MediaError::ffmpeg_not_found(&binary)
            } else {
                MediaError::io(format!("spawn {binary}"), error)
            }
        })?;
    if !output.status.success() {
        return Err(MediaError::FfmpegFailed {
            status: output.status.to_string(),
            stderr_tail: stderr_tail(&String::from_utf8_lossy(&output.stderr)),
        });
    }
    Ok(())
}

pub fn encode_segment_audio(
    output: &Path,
    container: Container,
    audio: &[AudioInput],
    duration_s: f64,
    bitrate: Option<u64>,
    loudness: Option<f64>,
    cancelled: impl Fn() -> bool,
) -> Result<(), MediaError> {
    validate_audio_inputs(audio)?;
    if let Some(target) = loudness
        && !(-70.0..=-5.0).contains(&target)
    {
        return Err(MediaError::invalid_config(format!("loudness must be from -70 to -5 LUFS, got {target}")));
    }
    let normalize = match loudness {
        Some(target) if !audio.is_empty() => {
            Some(loudness_apply_filter(target, measure_loudness(audio, duration_s, target)?))
        }
        _ => None,
    };
    let binary = ffmpeg_binary();
    let filter = AudioFilter::new(audio_graph(audio, &stream_shapes(audio), duration_s, 0, normalize.as_deref()))?;
    let mut args = Vec::new();
    for name in ["-hide_banner", "-loglevel", "error", "-y"] {
        flag(&mut args, name);
    }
    push_audio_inputs(&mut args, audio);
    filter.push(&mut args);
    pair(&mut args, "-map", "[aout]");
    flag(&mut args, "-vn");
    pair(&mut args, "-c:a", container.audio_codec());
    pair(&mut args, "-b:a", bitrate.map_or_else(|| container.audio_bitrate().to_owned(), |rate| rate.to_string()));
    pair(&mut args, "-t", seconds(duration_s));
    args.push(output.as_os_str().to_owned());
    let mut command = Command::new(&binary);
    command.args(&args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(unix)]
    command.process_group(0);
    #[cfg(windows)]
    command.creation_flags(CREATE_NEW_PROCESS_GROUP);
    let mut child = command.spawn().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            MediaError::ffmpeg_not_found(&binary)
        } else {
            MediaError::io(format!("spawn {binary}"), error)
        }
    })?;
    let stderr_pipe = child
        .stderr
        .take()
        .ok_or_else(|| MediaError::io("ffmpeg stderr", std::io::Error::other("stderr was not piped")))?;
    let stderr = thread::Builder::new()
        .name("nsh-media-ffmpeg-seg-audio".into())
        .spawn(move || read_stderr(stderr_pipe))
        .map_err(|error| MediaError::io("spawn the ffmpeg stderr thread", error))?;
    let process = FfmpegProcess::new(child);
    let status = loop {
        if cancelled() {
            process.kill();
            let _ = process.wait(None);
            let _ = stderr.join();
            return Err(MediaError::FfmpegFailed { status: "cancelled".into(), stderr_tail: String::new() });
        }
        let polled = process.lock().try_wait().map_err(|error| MediaError::io("wait for ffmpeg", error))?;
        if let Some(status) = polled {
            break status;
        }
        thread::sleep(Duration::from_millis(5));
    };
    let stderr = stderr.join().unwrap_or_default();
    if status.success() {
        return Ok(());
    }
    Err(MediaError::FfmpegFailed { status: status.to_string(), stderr_tail: stderr_tail(&stderr) })
}

fn video_filter(codec: Codec, pix_fmt: PixelFormat, input: FrameLayout) -> String {
    const TAGS: &str = "setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv";
    match input {
        FrameLayout::Yuv420p => return TAGS.to_owned(),
        FrameLayout::Nv12 => return format!("{TAGS},format={}", pix_fmt.as_str()),
        FrameLayout::Rgba => {}
    }
    let chain = format!(
        "scale=out_color_matrix=bt709:out_range=tv,format={},setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv",
        pix_fmt.as_str()
    );
    if codec == Codec::HevcAlpha {
        return format!("premultiply=inplace=1,{chain}");
    }
    chain
}

fn audio_graph(
    audio: &[AudioInput],
    shapes: &[StreamShape],
    duration_s: f64,
    first_input: usize,
    normalize: Option<&str>,
) -> String {
    let (_, file_of_clip) = audio_files(audio);
    let mut streams: Vec<(usize, usize)> = Vec::new();
    let stream_of_clip: Vec<usize> = audio
        .iter()
        .zip(&file_of_clip)
        .map(|(input, &file)| {
            let key = (file, input.stream_index);
            streams.iter().position(|known| *known == key).unwrap_or_else(|| {
                streams.push(key);
                streams.len() - 1
            })
        })
        .collect();
    let mut uses = vec![0usize; streams.len()];
    for &stream in &stream_of_clip {
        uses[stream] += 1;
    }
    let label = |stream: usize| {
        let (file, index) = streams[stream];
        if index == 0 { format!("{}:a", first_input + file) } else { format!("{}:a:{index}", first_input + file) }
    };
    let mut chains = Vec::with_capacity(audio.len() + streams.len() + 2);
    for (stream, &count) in uses.iter().enumerate() {
        if count > 1 {
            let outputs: String = (0..count).map(|copy| format!("[s{stream}_{copy}]")).collect();
            chains.push(format!("[{}]asplit={count}{outputs}", label(stream)));
        }
    }
    let lengths: Vec<Option<f64>> = shapes.iter().map(|shape| shape.seconds).collect();
    let voices = voice_spans(audio, &lengths, duration_s);
    let mut served = vec![0usize; streams.len()];
    for (index, input) in audio.iter().enumerate() {
        let stream = stream_of_clip[index];
        let source = if uses[stream] > 1 {
            served[stream] += 1;
            format!("s{stream}_{}", served[stream] - 1)
        } else {
            label(stream)
        };
        let mut chain = format!("[{source}]atrim=start={}", seconds(input.trim_start_s));
        if let Some(end) = input.trim_end_s {
            chain.push_str(&format!(":end={}", seconds(end)));
        }
        chain.push_str(",asetpts=PTS-STARTPTS");
        if input.changes_speed() {
            chain.push_str(&speed_filters(input));
        }
        let repeats_curve = input.looped && input.loop_curve == LoopCurve::Repeat && !input.envelope.is_empty();
        if repeats_curve {
            chain.push_str(&envelope_filter(input));
        }
        if input.looped {
            chain.push_str(&loop_filters(input));
        }
        chain.push_str(",aformat=sample_rates=48000:channel_layouts=stereo");
        if input.pan != 0.0 {
            let mono = shapes.get(index).copied().unwrap_or_default().is_mono();
            let [left, right] = pan_gains(input.pan, mono);
            chain.push_str(&format!(",pan=stereo|c0={}*c0|c1={}*c1", seconds(left), seconds(right)));
        }
        if let Some(cutoff) = input.highpass_hz {
            chain.push_str(&format!(",highpass=f={}", seconds(cutoff)));
        }
        if let Some(cutoff) = input.lowpass_hz {
            chain.push_str(&format!(",lowpass=f={}", seconds(cutoff)));
        }
        if input.envelope.is_empty() {
            chain.push_str(&format!(",volume={}", seconds(input.volume)));
        } else if !repeats_curve {
            chain.push_str(&envelope_filter(input));
        }
        chain.push_str(&declick_filters(input, duration_s));
        chain.push_str(&format!(",adelay={}S:all=1", (input.start_s * MIX_RATE_HZ).round() as u64));
        if let Some(ducker) = ducker_for(input, &voices) {
            chain.push_str(&format!(",asetnsamples=n=64:p=0,volume='{}':eval=frame", ducker.expression()));
        }
        chain.push_str(&format!("[a{index}]"));
        chains.push(chain);
    }
    let inputs: String = (0..audio.len()).map(|index| format!("[a{index}]")).collect();
    let mix = format!("{inputs}amix=inputs={}:normalize=0:dropout_transition=0", audio.len());
    match normalize {
        None => chains.push(format!("{mix},{MASTER_LIMITER}[aout]")),
        Some(filter) => {
            chains.push(format!("{mix}[mix]"));
            chains.push(format!("[mix]{filter},{MASTER_LIMITER}[aout]"));
        }
    }
    chains.join(";")
}

fn envelope_filter(input: &AudioInput) -> String {
    format!(",asetnsamples=n=256:p=0,volume='{}':eval=frame", gain_expression(&input.envelope, input.volume))
}

const MASTER_LIMITER: &str = "alimiter=limit=0.891251:attack=5:release=80:level=disabled:latency=1";

const DECLICK_S: f64 = 0.005;

fn declick_filters(input: &AudioInput, duration_s: f64) -> String {
    let mut filters = String::new();
    if if input.looped { input.loop_offset_s > 0.0 } else { input.trim_start_s > 0.0 } {
        filters.push_str(&format!(",afade=t=in:d={}", seconds(DECLICK_S)));
    }
    let own_end = if input.looped {
        input.loop_length_s
    } else {
        input.trim_end_s.map(|end| (end - input.trim_start_s) / input.playback_rate)
    };
    let end = own_end.unwrap_or(f64::INFINITY).min(duration_s - input.start_s);
    if end.is_finite() && end >= MIN_RAMP_S {
        let fade = end.min(DECLICK_S);
        filters.push_str(&format!(",afade=t=out:st={}:d={}", seconds(end - fade), seconds(fade)));
    }
    filters
}

const MIX_RATE_HZ: f64 = 48_000.0;

fn audio_files(audio: &[AudioInput]) -> (Vec<&Path>, Vec<usize>) {
    let mut files: Vec<&Path> = Vec::new();
    let mut index_of: HashMap<&Path, usize> = HashMap::new();
    let indices = audio
        .iter()
        .map(|clip| {
            *index_of.entry(clip.path.as_path()).or_insert_with(|| {
                files.push(clip.path.as_path());
                files.len() - 1
            })
        })
        .collect();
    (files, indices)
}

fn push_audio_inputs(args: &mut Vec<OsString>, audio: &[AudioInput]) {
    for file in audio_files(audio).0 {
        pair(args, "-i", file.as_os_str());
    }
}

impl AudioInput {
    pub(crate) fn changes_speed(&self) -> bool {
        self.playback_rate != 1.0 || self.pitch_semitones != 0.0
    }

    pub(crate) fn varispeed(&self) -> f64 {
        let shift = 2f64.powf(self.pitch_semitones / 12.0);
        if self.preserve_pitch { shift } else { shift * self.playback_rate }
    }
}

fn speed_filters(input: &AudioInput) -> String {
    let mut filters = String::new();
    let varispeed = input.varispeed();
    if varispeed != 1.0 {
        filters.push_str(&format!(
            ",aformat=sample_rates=48000:channel_layouts=stereo,asetrate={},aresample=48000",
            (MIX_RATE_HZ * varispeed).round() as u64
        ));
    }
    for tempo in tempo_factors(input.playback_rate / varispeed) {
        filters.push_str(&format!(",atempo={}", seconds(tempo)));
    }
    filters
}

fn tempo_factors(mut factor: f64) -> Vec<f64> {
    let mut factors = Vec::new();
    if !(factor.is_finite() && factor > 0.0) {
        return factors;
    }
    while factor < 0.5 {
        factors.push(0.5);
        factor /= 0.5;
    }
    while factor > 2.0 {
        factors.push(2.0);
        factor /= 2.0;
    }
    if factor != 1.0 {
        factors.push(factor);
    }
    factors
}

pub(crate) fn pan_gains(pan: f64, mono: bool) -> [f64; 2] {
    if pan == 0.0 {
        return [1.0, 1.0];
    }
    if mono {
        let angle = (pan + 1.0) * FRAC_PI_4;
        return [SQRT_2 * angle.cos(), SQRT_2 * angle.sin()];
    }
    let far = if pan.abs() >= 1.0 { 0.0 } else { (pan.abs() * FRAC_PI_2).cos() };
    if pan < 0.0 { [1.0, far] } else { [far, 1.0] }
}

fn stream_shapes(audio: &[AudioInput]) -> Vec<StreamShape> {
    let mut known: HashMap<(&Path, usize), StreamShape> = HashMap::new();
    audio
        .iter()
        .map(|clip| {
            if clip.pan == 0.0 && !clip.voice {
                return StreamShape::default();
            }
            *known
                .entry((clip.path.as_path(), clip.stream_index))
                .or_insert_with(|| audio_stream(&clip.path, clip.stream_index))
        })
        .collect()
}

pub const MIN_PLAYBACK_RATE: f64 = 0.01;
pub const MAX_PLAYBACK_RATE: f64 = 100.0;

fn validate_audio_inputs(audio: &[AudioInput]) -> Result<(), MediaError> {
    for (index, audio) in audio.iter().enumerate() {
        let reject = |field: &str, value: f64| {
            Err(MediaError::invalid_config(format!(
                "audio input {index}: {field} must be finite and non-negative, got {value}"
            )))
        };
        if !audio.start_s.is_finite() || audio.start_s < 0.0 {
            return reject("start_s", audio.start_s);
        }
        if !audio.trim_start_s.is_finite() || audio.trim_start_s < 0.0 {
            return reject("trim_start_s", audio.trim_start_s);
        }
        if !audio.volume.is_finite() || audio.volume < 0.0 {
            return reject("volume", audio.volume);
        }
        if audio.envelope.len() > MAX_ENVELOPE_POINTS {
            return Err(MediaError::invalid_config(format!(
                "audio input {index}: the envelope has {} points: at most {MAX_ENVELOPE_POINTS} are allowed",
                audio.envelope.len()
            )));
        }
        if audio.envelope.first().is_some_and(|&(time, _)| time != 0.0) {
            return Err(MediaError::invalid_config(format!(
                "audio input {index}: the envelope must start at time 0, got {}",
                audio.envelope[0].0
            )));
        }
        let mut previous: Option<f64> = None;
        for &(time, gain) in &audio.envelope {
            if !time.is_finite() || time < 0.0 || previous.is_some_and(|last| time <= last) {
                return Err(MediaError::invalid_config(format!(
                    "audio input {index}: envelope times must be finite, non-negative and increasing, got {time}"
                )));
            }
            if !gain.is_finite() || gain < 0.0 {
                return reject("envelope gain", gain);
            }
            previous = Some(time);
        }
        if !audio.loop_offset_s.is_finite() || audio.loop_offset_s < 0.0 {
            return reject("loop_offset_s", audio.loop_offset_s);
        }
        if let Some(length) = audio.loop_length_s
            && (!length.is_finite() || length < 0.0)
        {
            return reject("loop_length_s", length);
        }
        if let Some(end) = audio.trim_end_s
            && (!end.is_finite() || end <= audio.trim_start_s)
        {
            return Err(MediaError::invalid_config(format!(
                "audio input {index}: trim_end_s must be greater than trim_start_s, got {end}"
            )));
        }
        validate_audio_processing(index, audio)?;
    }
    Ok(())
}

fn validate_audio_processing(index: usize, audio: &AudioInput) -> Result<(), MediaError> {
    let reject = |message: String| -> Result<(), MediaError> {
        Err(MediaError::invalid_config(format!("audio input {index}: {message}")))
    };
    if !(-1.0..=1.0).contains(&audio.pan) {
        return reject(format!("pan must be between -1 and 1, got {}", audio.pan));
    }
    if !(MIN_PLAYBACK_RATE..=MAX_PLAYBACK_RATE).contains(&audio.playback_rate) {
        return reject(format!(
            "playback_rate must be from {MIN_PLAYBACK_RATE} to {MAX_PLAYBACK_RATE}, got {}",
            audio.playback_rate
        ));
    }
    if let Some(duck) = audio.duck {
        let Duck { depth_db, attack_s, hold_s, release_s, merge_gap_s } = duck;
        if !(-60.0..=0.0).contains(&depth_db) {
            return reject(format!("the duck depth must be from -60 to 0 dB, got {depth_db}"));
        }
        for (name, value) in [("attack", attack_s), ("hold", hold_s), ("release", release_s), ("mergeGap", merge_gap_s)]
        {
            if !(0.0..=60.0).contains(&value) {
                return reject(format!("the duck {name} must be from 0 to 60 seconds, got {value}"));
            }
        }
    }
    if !(-12.0..=12.0).contains(&audio.pitch_semitones) {
        return reject(format!("pitch_semitones must be between -12 and 12, got {}", audio.pitch_semitones));
    }
    for (name, cutoff) in [("lowpass_hz", audio.lowpass_hz), ("highpass_hz", audio.highpass_hz)] {
        if let Some(hz) = cutoff
            && !(hz > 0.0 && hz < 24_000.0)
        {
            return reject(format!("{name} must be above 0 and below 24000, got {hz}"));
        }
    }
    Ok(())
}

const LOUDNESS_TRUE_PEAK_DBTP: f64 = -1.5;
const LOUDNESS_RANGE_LU: f64 = 11.0;
const SHORT_MIX_PAD_S: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct LoudnessMeasure {
    integrated_lufs: f64,
    range_lu: f64,
    true_peak_dbtp: f64,
    threshold_lufs: f64,
    offset_db: f64,
}

const MAX_INLINE_GRAPH_BYTES: usize = 16 * 1024;

enum AudioFilter {
    Inline(String),
    Script(TempPath),
}

impl AudioFilter {
    fn new(graph: String) -> Result<Self, MediaError> {
        if graph.len() <= MAX_INLINE_GRAPH_BYTES {
            return Ok(Self::Inline(graph));
        }
        let mut file = tempfile::Builder::new()
            .prefix("nsh-media-graph-")
            .suffix(".ffscript")
            .tempfile()
            .map_err(|error| MediaError::io("create the ffmpeg filter script", error))?;
        file.write_all(graph.as_bytes())
            .and_then(|()| file.flush())
            .map_err(|error| MediaError::io("write the ffmpeg filter script", error))?;
        Ok(Self::Script(file.into_temp_path()))
    }

    fn push(&self, args: &mut Vec<OsString>) {
        match self {
            Self::Inline(graph) => pair(args, "-filter_complex", graph),
            Self::Script(path) => pair(args, "-/filter_complex", path),
        }
    }
}

fn loudness_measure_filter(target: f64, pad_s: f64) -> String {
    let pad = if pad_s > 0.0 { format!("apad=pad_dur={pad_s:.2},") } else { String::new() };
    format!("{pad}loudnorm=I={target:.2}:TP={LOUDNESS_TRUE_PEAK_DBTP:.2}:LRA={LOUDNESS_RANGE_LU:.2}:print_format=json")
}

fn loudness_apply_filter(target: f64, measured: LoudnessMeasure) -> String {
    format!(
        "loudnorm=I={target:.2}:TP={LOUDNESS_TRUE_PEAK_DBTP:.2}:LRA={LOUDNESS_RANGE_LU:.2}:measured_I={:.2}:measured_TP={:.2}:measured_LRA={:.2}:measured_thresh={:.2}:offset={:.2}:linear=true,aresample=48000",
        measured.integrated_lufs,
        measured.true_peak_dbtp,
        measured.range_lu,
        measured.threshold_lufs,
        measured.offset_db
    )
}

fn measure_loudness(audio: &[AudioInput], duration_s: f64, target: f64) -> Result<LoudnessMeasure, MediaError> {
    if let Some(measured) = run_loudness_measure(audio, duration_s, &loudness_measure_filter(target, 0.0))? {
        return Ok(measured);
    }
    run_loudness_measure(audio, duration_s.max(SHORT_MIX_PAD_S), &loudness_measure_filter(target, SHORT_MIX_PAD_S))?
        .ok_or_else(|| {
            MediaError::invalid_config(
                "the mix is silent, so its loudness cannot be normalized; remove the loudness target or add sound",
            )
        })
}

fn run_loudness_measure(
    audio: &[AudioInput],
    duration_s: f64,
    filter: &str,
) -> Result<Option<LoudnessMeasure>, MediaError> {
    let binary = ffmpeg_binary();
    let graph = AudioFilter::new(audio_graph(audio, &stream_shapes(audio), duration_s, 0, Some(filter)))?;
    let mut args: Vec<OsString> = Vec::new();
    for name in ["-hide_banner", "-nostats", "-v", "info", "-y"] {
        flag(&mut args, name);
    }
    push_audio_inputs(&mut args, audio);
    graph.push(&mut args);
    pair(&mut args, "-map", "[aout]");
    flag(&mut args, "-vn");
    pair(&mut args, "-t", seconds(duration_s));
    pair(&mut args, "-f", "null");
    args.push(OsString::from("-"));
    let output =
        Command::new(&binary).args(&args).stdin(Stdio::null()).stdout(Stdio::null()).output().map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                MediaError::ffmpeg_not_found(&binary)
            } else {
                MediaError::io(format!("spawn {binary}"), error)
            }
        })?;
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() {
        return Err(MediaError::FfmpegFailed { status: output.status.to_string(), stderr_tail: stderr_tail(&stderr) });
    }
    parse_loudness(&stderr)
}

fn parse_loudness(stderr: &str) -> Result<Option<LoudnessMeasure>, MediaError> {
    let unreadable =
        || MediaError::FfmpegFailed { status: "the loudness measurement".into(), stderr_tail: stderr_tail(stderr) };
    let block = stderr
        .rfind('{')
        .and_then(|open| stderr[open..].find('}').map(|close| &stderr[open..=open + close]))
        .ok_or_else(unreadable)?;
    let json: serde_json::Value = serde_json::from_str(block).map_err(|_| unreadable())?;
    // why: loudnorm reports -inf when no 400 ms gating block clears the gate: silence, or a span under 0.4 s.
    if json.get("input_i").and_then(serde_json::Value::as_str) == Some("-inf") {
        return Ok(None);
    }
    let field = |key: &str| -> Result<f64, MediaError> {
        json.get(key)
            .and_then(serde_json::Value::as_str)
            .and_then(|text| text.parse::<f64>().ok())
            .filter(|value| value.is_finite())
            .ok_or_else(unreadable)
    };
    Ok(Some(LoudnessMeasure {
        integrated_lufs: field("input_i")?,
        range_lu: field("input_lra")?,
        true_peak_dbtp: field("input_tp")?,
        threshold_lufs: field("input_thresh")?,
        offset_db: field("target_offset")?,
    }))
}

fn loop_filters(input: &AudioInput) -> String {
    let mut filters = String::from(",aformat=sample_rates=48000,aloop=loop=-1:size=2147483647,asetpts=N/SR/TB");
    let offset = input.loop_offset_s;
    match (offset > 0.0, input.loop_length_s) {
        (false, Some(length)) => filters.push_str(&format!(",atrim=end={}", seconds(length))),
        (false, None) => {}
        (true, Some(length)) => filters.push_str(&format!(
            ",atrim=start={}:end={},asetpts=PTS-STARTPTS",
            seconds(offset),
            seconds(offset + length)
        )),
        (true, None) => filters.push_str(&format!(",atrim=start={},asetpts=PTS-STARTPTS", seconds(offset))),
    }
    filters
}

fn gain_expression(points: &[(f64, f64)], volume: f64) -> String {
    let mut terms: Vec<String> = points
        .windows(2)
        .map(|pair| {
            let ((start, from), (end, to)) = (pair[0], pair[1]);
            let (from, to) = (from * volume, to * volume);
            if end - start < MIN_RAMP_S {
                return format!("gte(t,{})*lt(t,{})*{from:.6}", seconds(start), seconds(end));
            }
            format!(
                "gte(t,{})*lt(t,{})*({from:.6}+({:.6})*(t-{})/({}))",
                seconds(start),
                seconds(end),
                to - from,
                seconds(start),
                seconds(end - start)
            )
        })
        .collect();
    if let Some(&(time, gain)) = points.last() {
        terms.push(format!("gte(t,{})*{:.6}", seconds(time), gain * volume));
    }
    terms.chunks(16).map(|group| format!("({})", group.join("+"))).collect::<Vec<_>>().join("+")
}

pub fn encode_audio(
    output: impl AsRef<Path>,
    audio: &[AudioInput],
    duration_s: f64,
    bitrate: Option<u64>,
    loudness: Option<f64>,
    cancelled: impl Fn() -> bool,
) -> Result<(), MediaError> {
    let output = output.as_ref();
    validate_audio_inputs(audio)?;
    let container = Container::from_path(output)?;
    if !container.is_audio_only() {
        return Err(MediaError::invalid_config(format!(
            "audio is written to .wav, .mp3 or .m4a, not .{}",
            container.extension()
        )));
    }
    if container == Container::Wav && bitrate.is_some() {
        return Err(MediaError::invalid_config("WAV is uncompressed; --audio-bitrate does not apply"));
    }
    if container == Container::Mp3 {
        ensure_encoder("libmp3lame", "an .mp3 output")?;
    }
    if let Some(target) = loudness
        && !(-70.0..=-5.0).contains(&target)
    {
        return Err(MediaError::invalid_config(format!("loudness must be from -70 to -5 LUFS, got {target}")));
    }
    let normalize = match loudness {
        Some(target) if !audio.is_empty() => {
            Some(loudness_apply_filter(target, measure_loudness(audio, duration_s, target)?))
        }
        _ => None,
    };
    let binary = ffmpeg_binary();
    let filter = AudioFilter::new(audio_graph(audio, &stream_shapes(audio), duration_s, 0, normalize.as_deref()))?;
    let args = audio_only_arguments(output, audio, duration_s, container, bitrate, &filter);
    let mut command = Command::new(&binary);
    command.args(&args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(unix)]
    command.process_group(0);
    #[cfg(windows)]
    command.creation_flags(CREATE_NEW_PROCESS_GROUP);
    let mut child = command.spawn().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            MediaError::ffmpeg_not_found(&binary)
        } else {
            MediaError::io(format!("spawn {binary}"), error)
        }
    })?;
    let stderr_pipe = child
        .stderr
        .take()
        .ok_or_else(|| MediaError::io("ffmpeg stderr", std::io::Error::other("stderr was not piped")))?;
    let stderr = thread::Builder::new()
        .name("nsh-media-ffmpeg-audio".into())
        .spawn(move || read_stderr(stderr_pipe))
        .map_err(|error| MediaError::io("spawn the ffmpeg stderr thread", error))?;
    let process = FfmpegProcess::new(child);
    let status = loop {
        if cancelled() {
            process.kill();
            let _ = process.wait(None);
            let _ = stderr.join();
            return Err(MediaError::FfmpegFailed { status: "cancelled".into(), stderr_tail: String::new() });
        }
        let polled = process.lock().try_wait().map_err(|error| MediaError::io("wait for ffmpeg", error))?;
        if let Some(status) = polled {
            break status;
        }
        thread::sleep(Duration::from_millis(20));
    };
    let stderr = stderr.join().unwrap_or_default();
    if status.success() {
        return Ok(());
    }
    Err(MediaError::FfmpegFailed { status: status.to_string(), stderr_tail: stderr_tail(&stderr) })
}

fn audio_only_arguments(
    output: &Path,
    audio: &[AudioInput],
    duration_s: f64,
    container: Container,
    bitrate: Option<u64>,
    filter: &AudioFilter,
) -> Vec<OsString> {
    let mut args = Vec::new();
    for name in ["-hide_banner", "-loglevel", "error", "-y"] {
        flag(&mut args, name);
    }
    push_audio_inputs(&mut args, audio);
    filter.push(&mut args);
    pair(&mut args, "-map", "[aout]");
    flag(&mut args, "-vn");
    pair(&mut args, "-c:a", container.audio_codec());
    if container != Container::Wav {
        pair(&mut args, "-b:a", bitrate.map_or_else(|| container.audio_bitrate().to_owned(), |rate| rate.to_string()));
    }
    pair(&mut args, "-t", seconds(duration_s));
    if container.supports_faststart() {
        pair(&mut args, "-movflags", "+faststart");
    }
    args.push(output.as_os_str().to_owned());
    args
}

pub fn encode_webp(frame: &Frame, quality: u8) -> Result<Vec<u8>, MediaError> {
    let binary = ffmpeg_binary();
    let mut child = Command::new(&binary)
        .args(["-hide_banner", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s"])
        .arg(frame.size().to_string())
        .args(["-i", "pipe:0", "-frames:v", "1", "-c:v", "libwebp", "-lossless", "0", "-quality"])
        .arg(quality.to_string())
        .args(["-f", "webp", "pipe:1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                MediaError::ffmpeg_not_found(&binary)
            } else {
                MediaError::io(format!("spawn {binary}"), error)
            }
        })?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| MediaError::io("ffmpeg stdin", std::io::Error::other("stdin was not piped")))?;
    let written = stdin.write_all(frame.data());
    drop(stdin);
    let output = child.wait_with_output().map_err(|error| MediaError::io("wait for ffmpeg", error))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        return Err(MediaError::FfmpegFailed { status: output.status.to_string(), stderr_tail: stderr_tail(&stderr) });
    }
    written.map_err(|error| MediaError::io("write to ffmpeg's stdin", error))?;
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    const H264_FILTER: &str = "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv";

    fn config(codec: Codec, output: &str) -> EncoderConfig {
        let mut config = EncoderConfig::new(output, FrameSize::new(320, 240), Fps::new(30, 1), 30, codec);
        config.hardware = Hardware::Software;
        config
    }

    fn args(config: &EncoderConfig) -> Vec<String> {
        config.arguments().unwrap().into_iter().map(|arg| arg.to_string_lossy().into_owned()).collect()
    }

    fn has_pair(args: &[String], flag: &str, value: &str) -> bool {
        args.windows(2).any(|pair| pair[0] == flag && pair[1] == value)
    }

    fn value_of<'a>(args: &'a [String], flag: &str) -> &'a str {
        &args[args.iter().position(|arg| arg == flag).unwrap_or_else(|| panic!("{flag} missing")) + 1]
    }

    #[test]
    fn h264_software_mp4() {
        let args = args(&config(Codec::H264, "out.mp4"));
        assert!(has_pair(&args, "-c:v", "libx264"));
        assert!(has_pair(&args, "-preset", "veryfast"));
        assert!(has_pair(&args, "-crf", "18"));
        assert_eq!(value_of(&args, "-vf"), H264_FILTER);
        assert!(has_pair(&args, "-s", "320x240"));
        assert!(has_pair(&args, "-r", "30/1"));
        assert!(has_pair(&args, "-colorspace", "bt709"));
        assert!(has_pair(&args, "-color_primaries", "bt709"));
        assert!(has_pair(&args, "-color_trc", "bt709"));
        assert!(has_pair(&args, "-color_range", "tv"));
        assert!(has_pair(&args, "-movflags", "+faststart"));
        assert!(args.contains(&"-an".to_string()));
        assert!(has_pair(&args, "-pix_fmt", "rgba"));
        assert_eq!(args.last().unwrap(), "out.mp4");
    }

    #[test]
    fn hevc_software_mp4_tags_hvc1() {
        let args = args(&config(Codec::Hevc, "out.mp4"));
        assert!(has_pair(&args, "-c:v", "libx265"));
        assert!(has_pair(&args, "-crf", "18"));
        assert!(has_pair(&args, "-tag:v", "hvc1"));
    }

    #[test]
    fn prores_422_mov() {
        let args = args(&config(Codec::ProRes422, "out.mov"));
        assert!(has_pair(&args, "-c:v", "prores_ks"));
        assert!(has_pair(&args, "-profile:v", "3"));
        assert!(has_pair(&args, "-pix_fmt", "yuv422p10le"));
        assert!(has_pair(&args, "-movflags", "+faststart"));
        assert!(!args.contains(&"-crf".to_string()));
    }

    #[test]
    fn prores_4444_keeps_alpha() {
        let args = args(&config(Codec::ProRes4444, "out.mov"));
        assert!(has_pair(&args, "-profile:v", "4"));
        assert!(has_pair(&args, "-pix_fmt", "yuva444p10le"));
    }

    #[test]
    fn vp9_webm() {
        let args = args(&config(Codec::Vp9, "out.webm"));
        assert!(has_pair(&args, "-c:v", "libvpx-vp9"));
        assert!(has_pair(&args, "-row-mt", "1"));
        assert!(has_pair(&args, "-crf", "32"));
        assert!(has_pair(&args, "-b:v", "0"));
        assert!(!args.contains(&"-movflags".to_string()));
    }

    #[test]
    fn gif_loops_forever_with_a_palette_made_from_the_whole_file() {
        let args = args(&config(Codec::Gif, "out.gif"));
        assert_eq!(
            args,
            [
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
                "-s",
                "320x240",
                "-r",
                "30/1",
                "-i",
                "pipe:0",
                "-an",
                "-filter_complex",
                "split[a][b];[a]palettegen[p];[b][p]paletteuse=dither=bayer:bayer_scale=3:diff_mode=rectangle",
                "-c:v",
                "gif",
                "-loop",
                "0",
                "out.gif",
            ]
        );
    }

    #[test]
    fn a_gif_too_long_to_hold_in_memory_gets_a_palette_per_frame() {
        let full_hd = FrameSize::new(1920, 1080);
        assert_eq!(gif_palette_graph(full_hd, 129), GIF_SHARED_PALETTE);
        assert_eq!(gif_palette_graph(full_hd, 130), GIF_PALETTE_PER_FRAME);
    }

    #[test]
    fn gif_accepts_odd_sizes() {
        let mut config = config(Codec::Gif, "out.gif");
        config.size = FrameSize::new(319, 239);
        config.validate().unwrap();
    }

    #[test]
    fn gif_above_50_fps_is_rejected() {
        let mut config = config(Codec::Gif, "out.gif");
        config.fps = Fps::new(60, 1);
        let error = config.validate().unwrap_err();
        assert!(error.to_string().contains("pass --fps 50 or lower"), "{error}");
        assert!(error.to_string().contains("the video's length changes"), "{error}");
        config.fps = Fps::new(50, 1);
        config.validate().unwrap();
    }

    #[test]
    fn gif_pairs_only_with_the_gif_container() {
        assert!(config(Codec::Gif, "out.mp4").validate().is_err());
        assert!(config(Codec::H264, "out.gif").validate().is_err());
        config(Codec::Gif, "out.gif").validate().unwrap();
        assert_eq!(Container::from_path("a.GIF").unwrap(), Container::Gif);
    }

    #[test]
    fn gif_refuses_sound_a_pixel_format_and_videotoolbox() {
        let mut with_sound = config(Codec::Gif, "out.gif");
        with_sound.audio = vec![AudioInput::new("a.wav")];
        let error = with_sound.validate().unwrap_err();
        assert!(error.to_string().contains("GIF has no sound"), "{error}");
        let mut with_pix_fmt = config(Codec::Gif, "out.gif");
        with_pix_fmt.pix_fmt = Some(PixelFormat::Yuv420p);
        let error = with_pix_fmt.validate().unwrap_err();
        assert!(error.to_string().contains("pix_fmt"), "{error}");
        let mut toolbox = config(Codec::Gif, "out.gif");
        toolbox.hardware = Hardware::VideoToolbox;
        assert!(toolbox.validate().is_err());
    }

    #[test]
    fn vp9_alpha_uses_yuva420p() {
        let mut config = config(Codec::Vp9, "out.webm");
        config.pix_fmt = Some(PixelFormat::Yuva420p);
        let args = args(&config);
        assert!(has_pair(&args, "-pix_fmt", "yuva420p"));
        assert!(
            value_of(&args, "-vf")
                .contains("format=yuva420p,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv")
        );
    }

    #[test]
    fn videotoolbox_uses_bitrate() {
        if !cfg!(target_os = "macos") {
            return;
        }
        let mut config = config(Codec::H264, "out.mp4");
        config.hardware = Hardware::VideoToolbox;
        let args = args(&config);
        assert!(has_pair(&args, "-c:v", "h264_videotoolbox"));
        assert!(has_pair(&args, "-b:v", "12000000"));
        assert!(!args.contains(&"-crf".to_string()));
    }

    #[test]
    fn videotoolbox_runs_on_non_macos_are_rejected() {
        if cfg!(target_os = "macos") {
            return;
        }
        let mut config = config(Codec::H264, "out.mp4");
        config.hardware = Hardware::VideoToolbox;
        assert!(config.validate().is_err());
    }

    #[test]
    fn bitrate_wins_over_crf() {
        let mut config = config(Codec::H264, "out.mp4");
        config.bitrate = Some(8_000_000);
        let args = args(&config);
        assert!(has_pair(&args, "-b:v", "8000000"));
        assert!(!args.contains(&"-crf".to_string()));
    }

    #[test]
    fn audio_only_mix_is_aac_without_video() {
        let mut clip = AudioInput::new("tone.wav");
        clip.start_s = 0.25;
        let filter = AudioFilter::Inline("[0:a]anull[aout]".into());
        let args: Vec<String> = audio_only_arguments(Path::new("out.m4a"), &[clip], 2.0, Container::M4a, None, &filter)
            .into_iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(args.iter().any(|arg| arg == "-vn"));
        assert!(has_pair(&args, "-i", "tone.wav"));
        assert!(has_pair(&args, "-filter_complex", "[0:a]anull[aout]"));
        assert!(has_pair(&args, "-map", "[aout]"));
        assert!(has_pair(&args, "-c:a", "aac"));
        assert!(has_pair(&args, "-t", "2.000000"));
        assert_eq!(args.last().map(String::as_str), Some("out.m4a"));
    }

    #[test]
    fn a_clip_shorter_than_the_declick_fades_out_over_its_whole_length() {
        let mut clip = AudioInput::new("tone.wav");
        clip.trim_start_s = 1.0;
        clip.trim_end_s = Some(1.003);
        assert_eq!(declick_filters(&clip, 10.0), ",afade=t=in:d=0.005000,afade=t=out:st=0.000000:d=0.003000");
    }

    #[test]
    fn ramps_shorter_than_a_microsecond_divide_by_nothing() {
        let expression = gain_expression(&[(0.0, 0.0), (4e-7, 1.0), (1.0, 1.0)], 1.0);
        assert!(!expression.contains("/(0.000000)"), "{expression}");
    }

    #[test]
    fn tempo_factors_of_a_rate_that_is_not_positive_and_finite_are_none() {
        for rate in [0.0, -1.0, f64::INFINITY, f64::NAN] {
            assert!(tempo_factors(rate).is_empty(), "{rate}");
        }
    }

    #[test]
    fn encode_audio_refuses_a_clip_it_cannot_mix() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let mut clip = AudioInput::new(dir.path().join("tone.wav"));
        clip.playback_rate = 0.0;
        let error = encode_audio(dir.path().join("out.wav"), &[clip], 1.0, None, None, || false)
            .expect_err("a rate of 0 is refused");
        assert!(error.to_string().contains("playback_rate"), "{error}");
    }

    #[test]
    fn audio_inputs_are_trimmed_delayed_and_mixed() {
        let mut config = config(Codec::H264, "out.mp4");
        let mut first = AudioInput::new("/tmp/a.wav");
        first.start_s = 0.5;
        first.trim_start_s = 0.25;
        first.trim_end_s = Some(1.5);
        first.volume = 0.8;
        config.audio = vec![first, AudioInput::new("/tmp/b.wav")];
        let args = args(&config);
        assert!(has_pair(&args, "-c:a", "aac"));
        assert!(has_pair(&args, "-b:a", "192k"));
        assert!(has_pair(&args, "-t", "1.000000"));
        assert!(has_pair(&args, "-map", "0:v:0"));
        assert!(has_pair(&args, "-map", "[aout]"));
        assert!(has_pair(&args, "-i", "/tmp/a.wav"));
        assert!(has_pair(&args, "-i", "/tmp/b.wav"));
        let graph = value_of(&args, "-filter_complex");
        assert!(graph.contains("[1:a]atrim=start=0.250000:end=1.500000"));
        assert!(graph.contains(
            ",volume=0.800000,afade=t=in:d=0.005000,afade=t=out:st=0.495000:d=0.005000,adelay=24000S:all=1[a0]"
        ));
        assert!(graph.contains("[2:a]atrim=start=0.000000"));
        assert!(graph.contains("amix=inputs=2:normalize=0:dropout_transition=0,alimiter=limit=0.891251:attack=5:release=80:level=disabled:latency=1[aout]"));
    }

    #[test]
    fn tempo_factors_stay_in_range_and_multiply_back() {
        for factor in [0.25, 0.5, 0.8, 1.0, 1.7, 2.0, 3.9] {
            let parts = tempo_factors(factor);
            assert!(parts.iter().all(|part| (0.5..=2.0).contains(part)), "{factor}: {parts:?}");
            let product: f64 = parts.iter().product();
            assert!((product - factor).abs() < 1e-9, "{factor}: {parts:?}");
        }
    }

    #[test]
    fn mono_pan_gains_are_unity_at_centre_and_keep_their_power() {
        assert_eq!(pan_gains(0.0, true), [1.0, 1.0]);
        for pan in [-1.0, -0.3, 0.4, 1.0] {
            let [left, right] = pan_gains(pan, true);
            assert!((left * left + right * right - 2.0).abs() < 1e-9, "{pan}");
        }
        let [left, right] = pan_gains(-1.0, true);
        assert!((left - SQRT_2).abs() < 1e-9 && right.abs() < 1e-9);
    }

    #[test]
    fn the_mix_is_limited_under_minus_one_dbfs_and_trimmed_clips_fade() {
        let mut clip = AudioInput::new("/tmp/a.wav");
        clip.trim_start_s = 0.5;
        clip.trim_end_s = Some(1.5);
        let graph = audio_graph(&[clip], &[], f64::INFINITY, 1, None);
        assert!(
            graph.ends_with(",alimiter=limit=0.891251:attack=5:release=80:level=disabled:latency=1[aout]"),
            "{graph}"
        );
        assert!(graph.contains(",afade=t=in:d=0.005000,afade=t=out:st=0.995000:d=0.005000,"), "{graph}");
        let plain = audio_graph(&[AudioInput::new("/tmp/a.wav")], &[], f64::INFINITY, 1, None);
        assert!(!plain.contains("afade"), "{plain}");
    }

    #[test]
    fn rates_beyond_half_and_double_chain_atempo_and_tape_speed_resamples() {
        let graph = |rate: f64, preserve_pitch: bool| {
            let mut clip = AudioInput::new("/tmp/a.wav");
            clip.playback_rate = rate;
            clip.preserve_pitch = preserve_pitch;
            audio_graph(&[clip], &[], f64::INFINITY, 1, None)
        };
        assert!(graph(4.0, true).contains(",atempo=2.000000,atempo=2.000000,"), "{}", graph(4.0, true));
        assert!(graph(0.25, true).contains(",atempo=0.500000,atempo=0.500000,"), "{}", graph(0.25, true));
        let tape = graph(0.25, false);
        assert!(tape.contains(",asetrate=12000,aresample=48000,") && !tape.contains("atempo"), "{tape}");
        let mut config = config(Codec::H264, "out.mp4");
        let mut fast = AudioInput::new("a.wav");
        fast.playback_rate = 4.0;
        config.audio = vec![fast];
        assert!(config.validate().is_ok(), "{:?}", config.validate());
        config.audio[0].playback_rate = 0.0;
        assert!(config.validate().is_err());
    }

    #[test]
    fn an_audio_stream_index_picks_that_stream_of_the_file() {
        let mut second = AudioInput::new("/tmp/a.wav");
        second.stream_index = 1;
        let graph = audio_graph(&[AudioInput::new("/tmp/a.wav"), second], &[], f64::INFINITY, 1, None);
        assert!(graph.contains("[1:a]atrim") && graph.contains("[1:a:1]atrim"), "{graph}");
        assert!(!graph.contains("asplit"), "{graph}");
    }

    #[test]
    fn a_repeating_loop_curve_shapes_every_pass_before_the_repeat() {
        let mut clip = AudioInput::new("/tmp/a.wav");
        clip.trim_end_s = Some(0.5);
        clip.looped = true;
        clip.loop_length_s = Some(2.0);
        clip.envelope = vec![(0.0, 0.0), (0.5, 1.0)];
        clip.loop_curve = LoopCurve::Repeat;
        let graph = audio_graph(&[clip], &[], f64::INFINITY, 1, None);
        let at = |needle: &str| graph.find(needle).unwrap_or_else(|| panic!("{needle} in {graph}"));
        assert!(at("volume='") < at("aloop="), "{graph}");
    }

    #[test]
    fn a_ducked_clip_dips_under_the_merged_voice_spans() {
        let mut first = AudioInput::new("/tmp/voice.wav");
        first.start_s = 1.0;
        first.trim_end_s = Some(1.0);
        first.voice = true;
        let mut second = first.clone();
        second.start_s = 2.5;
        second.trim_end_s = Some(0.5);
        let mut music = AudioInput::new("/tmp/music.wav");
        music.duck = Some(Duck::default());
        let graph = audio_graph(&[first, second, music], &[], 10.0, 1, None);
        let chain = graph.split(';').find(|chain| chain.starts_with("[2:a]")).expect("the music chain");
        assert!(chain.contains("adelay=0S:all=1,asetnsamples=n=64:p=0,volume='"), "{chain}");
        assert!(chain.contains("0.251189") && chain.contains("3.300000") && !chain.contains("2.300000"), "{chain}");
        let voice = graph.split(';').find(|chain| chain.starts_with("[1:a]")).expect("a voice chain");
        assert!(!voice.contains("asetnsamples=n=64"), "a voice is not ducked: {voice}");
    }

    #[test]
    fn a_clip_is_delayed_to_its_exact_48_khz_sample() {
        let mut clip = AudioInput::new("/tmp/a.wav");
        clip.start_s = 0.0123;
        let graph = audio_graph(&[clip], &[], f64::INFINITY, 1, None);
        assert!(graph.contains(",adelay=590S:all=1[a0]"), "{graph}");
    }

    fn stereo_wav(path: &Path) {
        let mut bytes = Vec::new();
        let frames = 4_800u32;
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + frames * 4).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        for value in [1u16, 2] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&48_000u32.to_le_bytes());
        bytes.extend_from_slice(&(48_000u32 * 4).to_le_bytes());
        for value in [4u16, 16] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(frames * 4).to_le_bytes());
        bytes.resize(bytes.len() + frames as usize * 4, 0);
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn a_panned_stereo_file_is_balanced_and_never_lifted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stereo.wav");
        stereo_wav(&path);
        let mut clip = AudioInput::new(&path);
        clip.pan = -1.0;
        let mut config = config(Codec::H264, "out.mp4");
        config.audio = vec![clip];
        let args = args(&config);
        let graph = value_of(&args, "-filter_complex");
        assert!(graph.contains(",pan=stereo|c0=1.000000*c0|c1=0.000000*c1"), "{graph}");
    }

    #[test]
    fn speed_pan_and_filters_are_written_only_when_set() {
        let plain = audio_graph(&[AudioInput::new("/tmp/a.wav")], &[], f64::INFINITY, 1, None);
        assert!(!plain.contains("pan=") && !plain.contains("atempo") && !plain.contains("pass"), "{plain}");
        let mut processed = AudioInput::new("/tmp/a.wav");
        processed.pan = -0.5;
        processed.playback_rate = 0.5;
        processed.pitch_semitones = 2.0;
        processed.lowpass_hz = Some(8000.0);
        processed.highpass_hz = Some(120.0);
        let graph = audio_graph(&[processed], &[], f64::INFINITY, 1, None);
        let at = |needle: &str| graph.find(needle).unwrap_or_else(|| panic!("{needle} in {graph}"));
        assert!(at("asetrate=") < at("atempo=0.500000"), "{graph}");
        assert!(at("atempo=0.500000") < at("pan=stereo|c0="), "{graph}");
        assert!(at("pan=stereo|c0=") < at("highpass=f=120.000000"), "{graph}");
        assert!(at("highpass=f=120.000000") < at("lowpass=f=8000.000000"), "{graph}");
        let normalized =
            audio_graph(&[AudioInput::new("/tmp/a.wav")], &[], f64::INFINITY, 1, Some("loudnorm=I=-14.00"));
        assert!(
            normalized.ends_with(&format!(
                "amix=inputs=1:normalize=0:dropout_transition=0[mix];[mix]loudnorm=I=-14.00,{MASTER_LIMITER}[aout]"
            )),
            "{normalized}"
        );
    }

    #[test]
    fn the_loudness_measurement_reads_the_json_block_and_refuses_silence() {
        let stderr = "[Parsed_loudnorm_0 @ 0x1] \n{\n\t\"input_i\" : \"-23.45\",\n\t\"input_tp\" : \"-4.10\",\n\t\"input_lra\" : \"7.20\",\n\t\"input_thresh\" : \"-33.90\",\n\t\"target_offset\" : \"0.12\"\n}\n";
        let measured = parse_loudness(stderr).unwrap().unwrap();
        assert_eq!((measured.integrated_lufs, measured.offset_db), (-23.45, 0.12));
        assert_eq!((measured.true_peak_dbtp, measured.range_lu), (-4.10, 7.20));
        assert!(parse_loudness("no json here").is_err());
        assert!(parse_loudness(&stderr.replace("-23.45", "-inf")).unwrap().is_none());
    }

    #[test]
    fn a_short_mix_is_measured_with_silence_after_it() {
        assert_eq!(loudness_measure_filter(-14.0, 0.0), "loudnorm=I=-14.00:TP=-1.50:LRA=11.00:print_format=json");
        assert!(loudness_measure_filter(-14.0, SHORT_MIX_PAD_S).starts_with("apad=pad_dur=1.00,loudnorm=I=-14.00"));
    }

    #[test]
    fn a_long_graph_goes_to_a_file_and_a_short_one_stays_inline() {
        assert!(matches!(AudioFilter::new("[0:a]anull[aout]".into()).unwrap(), AudioFilter::Inline(_)));
        let long = AudioFilter::new("x".repeat(MAX_INLINE_GRAPH_BYTES + 1)).unwrap();
        let AudioFilter::Script(path) = &long else { panic!("a long graph is written to a file") };
        assert_eq!(std::fs::read_to_string(path).unwrap().len(), MAX_INLINE_GRAPH_BYTES + 1);
        let mut args = Vec::new();
        long.push(&mut args);
        assert_eq!(args[0], "-/filter_complex");
        assert_eq!(PathBuf::from(&args[1]), path.to_path_buf());
    }

    #[test]
    fn a_long_mix_passes_its_graph_as_a_file_and_no_argument_holds_it() {
        let mut long = config(Codec::H264, "out.mp4");
        long.audio = (0..200)
            .map(|index| {
                let mut clip = AudioInput::new("tick.wav");
                clip.start_s = index as f64 * 0.1;
                clip
            })
            .collect();
        let filter = long.filtergraph(None).unwrap().map(AudioFilter::new).transpose().unwrap().unwrap();
        assert!(matches!(filter, AudioFilter::Script(_)));
        let args: Vec<String> = long
            .arguments_with(Some(&filter))
            .unwrap()
            .into_iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(!args.iter().any(|arg| arg == "-filter_complex"));
        assert!(args.iter().all(|arg| arg.len() < 4096), "the graph must not sit in one argument");
    }

    #[test]
    fn processing_fields_are_checked_and_loudness_needs_its_measuring_pass() {
        let rejects = |edit: fn(&mut AudioInput)| {
            let mut encoder = config(Codec::H264, "out.mp4");
            let mut audio = AudioInput::new("a.wav");
            edit(&mut audio);
            encoder.audio = vec![audio];
            encoder.validate().is_err()
        };
        assert!(rejects(|audio| audio.pan = 1.5));
        assert!(rejects(|audio| audio.playback_rate = 200.0));
        assert!(rejects(|audio| audio.pitch_semitones = -13.0));
        assert!(rejects(|audio| audio.lowpass_hz = Some(0.0)));
        assert!(rejects(|audio| audio.highpass_hz = Some(24_000.0)));
        let mut quiet = config(Codec::H264, "out.mp4");
        quiet.loudness = Some(-80.0);
        assert!(quiet.validate().is_err());
        let mut loud = config(Codec::H264, "out.mp4");
        loud.loudness = Some(-14.0);
        loud.audio = vec![AudioInput::new("a.wav")];
        assert!(loud.arguments().is_err(), "a loudness target is applied only after its measuring pass");
    }

    #[test]
    fn a_file_read_by_many_clips_is_opened_once_and_split_for_each() {
        let mut clips = Vec::new();
        for _ in 0..3 {
            clips.push(AudioInput::new("/tmp/tick.wav"));
        }
        clips.push(AudioInput::new("/tmp/pad.wav"));
        let graph = audio_graph(&clips, &[], f64::INFINITY, 1, None);
        assert!(graph.starts_with("[1:a]asplit=3[s0_0][s0_1][s0_2];"), "{graph}");
        assert!(graph.contains("[s0_2]atrim=start=0.000000") && graph.contains("[2:a]atrim=start=0.000000"), "{graph}");
        let mut args = Vec::new();
        push_audio_inputs(&mut args, &clips);
        let inputs: Vec<&OsStr> =
            args.iter().map(|arg| arg.as_os_str()).filter(|arg| *arg != OsStr::new("-i")).collect();
        assert_eq!(inputs, [OsStr::new("/tmp/tick.wav"), OsStr::new("/tmp/pad.wav")]);
    }

    #[test]
    fn webm_audio_uses_opus() {
        let mut config = config(Codec::Vp9, "out.webm");
        config.audio = vec![AudioInput::new("/tmp/a.wav")];
        let args = args(&config);
        assert!(has_pair(&args, "-c:a", "libopus"));
        assert!(has_pair(&args, "-b:a", "160k"));
    }

    #[test]
    fn rejects_codec_container_mismatch() {
        assert!(config(Codec::Vp9, "out.mp4").validate().is_err());
        assert!(config(Codec::ProRes422, "out.mp4").validate().is_err());
        assert!(config(Codec::H264, "out.webm").validate().is_err());
        assert!(config(Codec::H264, "out.avi").validate().is_err());
        assert!(config(Codec::H264, "out").validate().is_err());
    }

    #[test]
    fn rejects_odd_dimensions_for_subsampled_formats() {
        let mut config = config(Codec::H264, "out.mp4");
        config.size = FrameSize::new(319, 239);
        assert!(config.validate().is_err());
    }

    #[test]
    fn rejects_negative_audio_values() {
        let mut config = config(Codec::H264, "out.mp4");
        let mut audio = AudioInput::new("a.wav");
        audio.volume = -1.0;
        config.audio = vec![audio];
        assert!(config.validate().is_err());
    }

    #[test]
    fn rejects_envelopes_and_loop_values_the_filters_cannot_play() {
        let with = |edit: fn(&mut AudioInput)| {
            let mut config = config(Codec::H264, "out.mp4");
            let mut audio = AudioInput::new("a.wav");
            edit(&mut audio);
            config.audio = vec![audio];
            config.validate()
        };
        assert!(with(|audio| audio.envelope = vec![(0.5, 1.0)]).is_err(), "an envelope starts at time 0");
        assert!(with(|audio| audio.envelope = vec![(0.0, 1.0), (0.0, 0.5)]).is_err(), "times increase");
        assert!(with(|audio| audio.envelope = vec![(0.0, f64::NAN)]).is_err(), "gains are finite");
        assert!(with(|audio| audio.envelope = vec![(0.0, -0.5)]).is_err(), "gains are not negative");
        assert!(with(|audio| audio.envelope = (0..65).map(|i| (f64::from(i), 0.5)).collect()).is_err(), "at most 64");
        assert!(with(|audio| audio.loop_offset_s = -1.0).is_err(), "an offset is not negative");
        assert!(with(|audio| audio.loop_length_s = Some(f64::INFINITY)).is_err(), "a loop length is finite");
        assert!(with(|audio| audio.envelope = vec![(0.0, 0.0), (1.0, 1.5)]).is_ok());
    }

    #[test]
    fn a_fade_is_one_flat_sum_of_segments() {
        let mut config = config(Codec::H264, "out.mp4");
        let mut fade = AudioInput::new("/tmp/a.wav");
        fade.envelope = vec![(0.0, 0.0), (1.0, 1.0)];
        config.audio = vec![fade];
        let args = args(&config);
        let graph = value_of(&args, "-filter_complex");
        assert_eq!(
            graph,
            "[1:a]atrim=start=0.000000,asetpts=PTS-STARTPTS,aformat=sample_rates=48000:channel_layouts=stereo,\
             asetnsamples=n=256:p=0,volume='(gte(t,0.000000)*lt(t,1.000000)*(0.000000+(1.000000)*(t-0.000000)/(1.000000))\
             +gte(t,1.000000)*1.000000)':eval=frame,afade=t=out:st=0.995000:d=0.005000,adelay=0S:all=1[a0];\
             [a0]amix=inputs=1:normalize=0:dropout_transition=0,alimiter=limit=0.891251:attack=5:release=80:level=disabled:latency=1[aout]"
        );
    }

    #[test]
    fn a_loop_repeats_its_trim_for_the_length_of_the_clip() {
        let mut config = config(Codec::H264, "out.mp4");
        let mut click = AudioInput::new("/tmp/a.wav");
        click.trim_start_s = 0.25;
        click.trim_end_s = Some(0.5);
        click.looped = true;
        click.loop_length_s = Some(2.0);
        config.audio = vec![click];
        let args = args(&config);
        assert_eq!(
            value_of(&args, "-filter_complex"),
            "[1:a]atrim=start=0.250000:end=0.500000,asetpts=PTS-STARTPTS,aformat=sample_rates=48000,\
             aloop=loop=-1:size=2147483647,asetpts=N/SR/TB,atrim=end=2.000000,aformat=sample_rates=48000:channel_layouts=stereo,\
             volume=1.000000,afade=t=out:st=0.995000:d=0.005000,adelay=0S:all=1[a0];\
             [a0]amix=inputs=1:normalize=0:dropout_transition=0,alimiter=limit=0.891251:attack=5:release=80:level=disabled:latency=1[aout]"
        );
    }

    #[test]
    fn a_loop_that_starts_mid_loop_skips_its_offset_after_the_repeat() {
        let mut clip = AudioInput::new("/tmp/a.wav");
        clip.trim_start_s = 0.25;
        clip.looped = true;
        clip.loop_offset_s = 0.1;
        let graph = audio_graph(&[clip], &[], f64::INFINITY, 1, None);
        assert_eq!(
            graph,
            "[1:a]atrim=start=0.250000,asetpts=PTS-STARTPTS,aformat=sample_rates=48000,\
             aloop=loop=-1:size=2147483647,asetpts=N/SR/TB,atrim=start=0.100000,asetpts=PTS-STARTPTS,\
             aformat=sample_rates=48000:channel_layouts=stereo,volume=1.000000,afade=t=in:d=0.005000,adelay=0S:all=1[a0];\
             [a0]amix=inputs=1:normalize=0:dropout_transition=0,alimiter=limit=0.891251:attack=5:release=80:level=disabled:latency=1[aout]"
        );
    }

    #[test]
    fn a_loop_with_an_envelope_and_an_offset_keeps_the_envelope_on_the_clip_time() {
        let mut clip = AudioInput::new("/tmp/a.wav");
        clip.looped = true;
        clip.loop_length_s = Some(1.0);
        clip.loop_offset_s = 0.5;
        clip.envelope = vec![(0.0, 1.0), (1.0, 0.0)];
        let graph = audio_graph(&[clip], &[], f64::INFINITY, 1, None);
        assert_eq!(
            graph,
            "[1:a]atrim=start=0.000000,asetpts=PTS-STARTPTS,aformat=sample_rates=48000,\
             aloop=loop=-1:size=2147483647,asetpts=N/SR/TB,atrim=start=0.500000:end=1.500000,asetpts=PTS-STARTPTS,\
             aformat=sample_rates=48000:channel_layouts=stereo,asetnsamples=n=256:p=0,\
             volume='(gte(t,0.000000)*lt(t,1.000000)*(1.000000+(-1.000000)*(t-0.000000)/(1.000000))\
             +gte(t,1.000000)*0.000000)':eval=frame,afade=t=in:d=0.005000,afade=t=out:st=0.995000:d=0.005000,\
             adelay=0S:all=1[a0];[a0]amix=inputs=1:normalize=0:dropout_transition=0,alimiter=limit=0.891251:attack=5:release=80:level=disabled:latency=1[aout]"
        );
    }

    #[test]
    fn a_64_point_envelope_is_a_sum_of_groups_of_16_terms() {
        let mut clip = AudioInput::new("/tmp/a.wav");
        clip.envelope = (0..64).map(|index| (f64::from(index) * 0.1, f64::from(index) / 63.0)).collect();
        let graph = audio_graph(&[clip], &[], f64::INFINITY, 1, None);
        let start = graph.find("volume='").expect("a volume expression") + "volume='".len();
        let expression = &graph[start..];
        let expression = &expression[..expression.find("':eval=frame").expect("the end of the expression")];
        let groups: Vec<&str> = expression.split(")+(").collect();
        assert_eq!(groups.len(), 4, "{expression}");
        assert!(expression.starts_with('(') && expression.ends_with(')'), "{expression}");
        for group in groups {
            assert_eq!(group.matches("gte(").count(), 16, "{group}");
        }
    }

    #[test]
    fn container_infers_from_extension() {
        assert_eq!(Container::from_path("a.mp4").unwrap(), Container::Mp4);
        assert_eq!(Container::from_path("a.MOV").unwrap(), Container::Mov);
        assert_eq!(Container::from_path("a.webm").unwrap(), Container::WebM);
    }

    #[test]
    fn prores_422_needs_only_an_even_width() {
        let mut config = config(Codec::ProRes422, "out.mov");
        config.size = FrameSize::new(320, 241);
        config.validate().unwrap();
        config.size = FrameSize::new(319, 240);
        let error = config.validate().unwrap_err();
        assert_eq!(error.code(), crate::code::INVALID_CONFIG);
        assert!(error.to_string().contains("yuv422p10le (4:2:2) needs an even width"), "{error}");
    }

    #[test]
    fn yuv420_needs_even_width_and_height() {
        let mut config = config(Codec::H264, "out.mp4");
        config.size = FrameSize::new(320, 241);
        let error = config.validate().unwrap_err();
        assert!(error.to_string().contains("yuv420p (4:2:0) needs even width and height"), "{error}");
        config.size = FrameSize::new(319, 240);
        assert!(config.validate().is_err());
    }

    #[test]
    fn parses_the_encoder_listing() {
        let listing = b"Encoders:\n V..... = Video\n A..... = Audio\n S..... = Subtitle\n ------\n \
                        V....D libx264             libx264 H.264 (codec h264)\n \
                        V....D h264_videotoolbox   VideoToolbox H.264 Encoder (codec h264)\n \
                        VF...D prores              Apple ProRes\n";
        let encoders = parse_encoders(listing);
        assert!(encoders.contains("libx264"));
        assert!(encoders.contains("h264_videotoolbox"));
        assert!(encoders.contains("prores"));
        assert!(!encoders.contains("="));
        assert!(!encoders.contains("------"));
    }

    #[test]
    fn hevc_alpha_software_is_refused_everywhere() {
        let mut config = EncoderConfig::new("out.mov", FrameSize::new(320, 240), Fps::new(30, 1), 30, Codec::HevcAlpha);
        config.hardware = Hardware::Software;
        let error = config.arguments().unwrap_err();
        assert!(error.to_string().contains("HEVC with alpha needs"), "{error}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn hevc_alpha_premultiplies_before_the_yuv_conversion() {
        let mut config = EncoderConfig::new("out.mov", FrameSize::new(320, 240), Fps::new(30, 1), 30, Codec::HevcAlpha);
        config.hardware = Hardware::VideoToolbox;
        let args = args(&config);
        assert!(has_pair(&args, "-c:v", "hevc_videotoolbox"));
        assert!(has_pair(&args, "-alpha_quality", "1"));
        assert!(has_pair(&args, "-b:v", "12000000"));
        assert!(has_pair(&args, "-tag:v", "hvc1"));
        assert!(has_pair(&args, "-pix_fmt", "ayuv"));
        assert!(!args.contains(&"-crf".to_string()));
        assert_eq!(
            value_of(&args, "-vf"),
            "premultiply=inplace=1,scale=out_color_matrix=bt709:out_range=tv,format=ayuv,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn hevc_alpha_needs_even_width_and_height() {
        let mut config = EncoderConfig::new("out.mov", FrameSize::new(319, 240), Fps::new(30, 1), 30, Codec::HevcAlpha);
        config.hardware = Hardware::VideoToolbox;
        let error = config.validate().unwrap_err();
        assert!(error.to_string().contains("HEVC with alpha needs an even width and height, got 319x240"), "{error}");
    }

    #[test]
    fn auto_hardware_needs_the_encoder_in_the_listing() {
        let mut encoders = HashSet::from(["libx264".to_string()]);
        assert_eq!(choose_auto_hardware(Some("h264_videotoolbox"), Some(&encoders)), Hardware::Software);
        encoders.insert("h264_videotoolbox".to_string());
        assert_eq!(choose_auto_hardware(Some("h264_videotoolbox"), Some(&encoders)), Hardware::VideoToolbox);
        assert_eq!(choose_auto_hardware(None, Some(&encoders)), Hardware::Software);
        assert_eq!(choose_auto_hardware(Some("h264_videotoolbox"), None), Hardware::Software);
    }

    #[cfg(unix)]
    #[test]
    fn a_child_past_its_limit_is_killed() {
        let child = Command::new("sleep").arg("30").spawn().unwrap();
        let started = Instant::now();
        let status = FfmpegProcess::new(child).wait(Some(Duration::from_millis(50))).unwrap();
        assert!(!status.success());
        assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
    }

    #[cfg(windows)]
    #[test]
    fn a_child_past_its_limit_is_killed() {
        let child = Command::new("cmd").args(["/C", "ping -n 30 127.0.0.1 > nul"]).spawn().unwrap();
        let started = Instant::now();
        let status = FfmpegProcess::new(child).wait(Some(Duration::from_millis(50))).unwrap();
        assert!(!status.success());
        assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
    }

    #[test]
    fn stderr_keeps_the_message_after_invalid_utf8() {
        let text = read_stderr(&b"bad \xff path\nboom"[..]);
        assert!(text.contains("bad \u{fffd} path"), "{text:?}");
        assert!(text.contains("boom"), "{text:?}");
    }
    fn strings(args: Vec<OsString>) -> Vec<String> {
        args.into_iter().map(|arg| arg.to_string_lossy().into_owned()).collect()
    }

    fn args_of(config: &EncoderConfig, codec_args: impl FnOnce(&EncoderConfig, &mut Vec<OsString>)) -> Vec<String> {
        let mut out = Vec::new();
        codec_args(config, &mut out);
        out.into_iter().map(|arg| arg.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn presets_map_to_each_codecs_speed_setting() {
        let mut x264 = config(Codec::H264, "out.mkv");
        x264.preset = Some(Preset::UltraFast);
        assert!(has_pair(&args(&x264), "-preset", "ultrafast"));
        let mut x265 = config(Codec::Hevc, "out.mp4");
        x265.preset = Some(Preset::Slow);
        assert!(has_pair(&args(&x265), "-preset", "slow"));
        let mut vp9 = config(Codec::Vp9, "out.webm");
        vp9.preset = Some(Preset::VerySlow);
        assert!(has_pair(&args(&vp9), "-cpu-used", "0"));
        let mut av1 = config(Codec::Av1, "out.mkv");
        av1.preset = Some(Preset::Medium);
        let av1_args = args_of(&av1, |config, out| config.push_codec_args(out, Hardware::Software));
        assert!(has_pair(&av1_args, "-preset", "6") || has_pair(&av1_args, "-cpu-used", "3"));
    }

    #[test]
    fn draft_uses_the_fastest_preset_unless_one_is_named() {
        let mut draft = config(Codec::H264, "out.mp4");
        draft.draft = true;
        assert!(has_pair(&args(&draft), "-preset", "ultrafast"));
        draft.preset = Some(Preset::Slow);
        assert!(has_pair(&args(&draft), "-preset", "slow"));
    }

    #[test]
    fn tune_gop_and_max_rate_reach_x264() {
        let mut config = config(Codec::H264, "out.mp4");
        config.tune = Some(Tune::Animation);
        config.gop = Some(60);
        config.max_rate = Some(4_000_000);
        let args = args(&config);
        assert!(has_pair(&args, "-tune", "animation"));
        assert!(has_pair(&args, "-g", "60"));
        assert!(has_pair(&args, "-maxrate", "4000000"));
        assert!(has_pair(&args, "-bufsize", "8000000"));
        assert!(has_pair(&args, "-crf", "18"));
    }

    #[test]
    fn hevc_refuses_the_x264_only_tunes() {
        let mut config = config(Codec::Hevc, "out.mp4");
        config.tune = Some(Tune::Film);
        let error = config.validate().unwrap_err();
        assert!(error.to_string().contains("not an HEVC tune"), "{error}");
        config.tune = Some(Tune::Grain);
        config.validate().unwrap();
    }

    #[test]
    fn tune_and_max_rate_are_refused_where_they_do_not_apply() {
        let mut vp9 = config(Codec::Vp9, "out.webm");
        vp9.tune = Some(Tune::Film);
        assert!(vp9.validate().unwrap_err().to_string().contains("--tune applies to H.264 and HEVC"));
        let mut vp9_rate = config(Codec::Vp9, "out.webm");
        vp9_rate.max_rate = Some(1_000_000);
        assert!(vp9_rate.validate().unwrap_err().to_string().contains("--max-rate applies to H.264 and HEVC"));
        let mut gop = config(Codec::Gif, "out.gif");
        gop.gop = Some(10);
        assert!(gop.validate().is_err());
    }

    #[test]
    fn software_knobs_pick_software_and_refuse_videotoolbox() {
        let mut auto = config(Codec::H264, "out.mp4");
        auto.gop = Some(30);
        assert_eq!(auto.hardware_request().unwrap(), Hardware::Software);
        let mut toolbox = config(Codec::H264, "out.mp4");
        toolbox.hardware = Hardware::VideoToolbox;
        toolbox.preset = Some(Preset::Fast);
        let error = toolbox.validate().unwrap_err();
        assert!(error.to_string().contains("need the software encoder"), "{error}");
    }

    #[test]
    fn pixel_formats_are_checked_per_codec() {
        let mut ten_bit = config(Codec::H264, "out.mp4");
        ten_bit.pix_fmt = Some(PixelFormat::Yuv420p10le);
        assert!(has_pair(&args(&ten_bit), "-pix_fmt", "yuv420p10le"));
        let mut four_four_four = config(Codec::Hevc, "out.mp4");
        four_four_four.pix_fmt = Some(PixelFormat::Yuv444p);
        assert!(has_pair(&args(&four_four_four), "-pix_fmt", "yuv444p"));
        let mut av1_422 = config(Codec::Av1, "out.mkv");
        av1_422.pix_fmt = Some(PixelFormat::Yuv422p10le);
        assert!(av1_422.validate().unwrap_err().to_string().contains("cannot be encoded as yuv422p10le"));
        let mut prores = config(Codec::ProRes422, "out.mov");
        prores.pix_fmt = Some(PixelFormat::Yuv444p);
        assert!(prores.validate().is_err());
    }

    #[test]
    fn vp9_defaults_use_threads_tiles_and_a_faster_cpu_used() {
        let args = args(&config(Codec::Vp9, "out.webm"));
        assert!(has_pair(&args, "-tile-columns", "2"));
        assert!(has_pair(&args, "-cpu-used", "4"));
        assert!(has_pair(&args, "-threads", "4"));
    }

    #[test]
    fn prores_flavours_use_their_profiles() {
        let expected = [
            (Codec::ProResProxy, "0"),
            (Codec::ProResLt, "1"),
            (Codec::ProRes422Standard, "2"),
            (Codec::ProRes422, "3"),
            (Codec::ProRes4444, "4"),
        ];
        for (codec, profile) in expected {
            let mut config = config(codec, "out.mov");
            config.frames = 1;
            let args = args_of(&config, |config, out| config.push_codec_args(out, Hardware::Software));
            assert!(has_pair(&args, "-profile:v", profile), "{codec}");
            assert!(has_pair(&args, "-c:v", "prores_ks"), "{codec}");
        }
    }

    #[test]
    fn animated_outputs_loop_with_their_own_options() {
        let gif_loops = |loop_count: Option<u16>| {
            let mut gif = config(Codec::Gif, "out.gif");
            gif.loop_count = loop_count;
            args_of(&gif, |config, out| config.push_codec_args(out, Hardware::Software))
        };
        assert!(has_pair(&gif_loops(Some(3)), "-loop", "2"));
        assert!(has_pair(&gif_loops(Some(1)), "-loop", "-1"));
        assert!(has_pair(&gif_loops(Some(0)), "-loop", "0"));
        assert!(has_pair(&gif_loops(None), "-loop", "0"));
        let mut apng = config(Codec::Apng, "out.apng");
        apng.loop_count = Some(2);
        let apng_args = args_of(&apng, |config, out| config.push_codec_args(out, Hardware::Software));
        assert!(has_pair(&apng_args, "-plays", "2"));
        assert!(has_pair(&apng_args, "-c:v", "apng"));
        let webp = config(Codec::WebpAnim, "out.webp");
        let webp_args = args_of(&webp, |config, out| config.push_codec_args(out, Hardware::Software));
        assert!(has_pair(&webp_args, "-c:v", "libwebp_anim"));
        assert!(has_pair(&webp_args, "-loop", "0"));
    }

    #[test]
    fn max_rate_leaves_room_for_the_doubled_buffer() {
        let mut huge = config(Codec::H264, "out.mp4");
        huge.max_rate = Some(u64::MAX);
        assert!(huge.validate().unwrap_err().to_string().contains("--max-rate must be at most"));
    }

    #[test]
    fn animated_outputs_refuse_sound_and_the_wrong_container() {
        let mut webp = config(Codec::WebpAnim, "out.webp");
        webp.audio.push(AudioInput::new("tone.wav"));
        assert!(webp.validate().unwrap_err().to_string().contains("has no sound"));
        assert!(config(Codec::WebpAnim, "out.gif").validate().is_err());
        assert!(config(Codec::Apng, "out.webp").validate().is_err());
    }

    #[test]
    fn matroska_takes_video_and_prores_stays_in_mov() {
        config(Codec::H264, "out.mkv").validate().unwrap();
        config(Codec::Vp9, "out.mkv").validate().unwrap();
        assert!(config(Codec::ProResProxy, "out.mkv").validate().is_err());
    }

    #[test]
    fn audio_bitrate_sets_the_audio_codec_rate_and_wav_has_none() {
        let mut video = config(Codec::H264, "out.mp4");
        video.audio_bitrate = Some(128_000);
        video.audio.push(AudioInput::new("tone.wav"));
        assert!(has_pair(&args(&video), "-b:a", "128000"));
        let clip = AudioInput::new("tone.wav");
        let wav = strings(audio_only_arguments(
            Path::new("out.wav"),
            &[clip],
            2.0,
            Container::Wav,
            None,
            &AudioFilter::Inline("[0:a]anull[aout]".into()),
        ));
        assert!(!wav.iter().any(|arg| arg == "-b:a"));
        assert!(wav.iter().any(|arg| arg == "pcm_s16le"));
    }

    #[test]
    fn audio_only_outputs_pick_their_codecs() {
        let clip = || AudioInput::new("tone.wav");
        let mp3 = strings(audio_only_arguments(
            Path::new("out.mp3"),
            &[clip()],
            2.0,
            Container::Mp3,
            Some(96_000),
            &AudioFilter::Inline("[0:a]anull[aout]".into()),
        ));
        assert!(mp3.iter().any(|arg| arg == "libmp3lame"));
        assert!(mp3.iter().any(|arg| arg == "96000"));
        let m4a = strings(audio_only_arguments(
            Path::new("out.m4a"),
            &[clip()],
            2.0,
            Container::M4a,
            None,
            &AudioFilter::Inline("[0:a]anull[aout]".into()),
        ));
        assert!(m4a.iter().any(|arg| arg == "aac"));
    }

    #[test]
    fn encode_audio_refuses_video_containers_and_wav_bitrates_before_starting_ffmpeg() {
        let clip = [AudioInput::new("tone.wav")];
        assert!(encode_audio("out.mp4", &clip, 1.0, None, None, || false).is_err());
        assert!(encode_audio("out.wav", &clip, 1.0, Some(128_000), None, || false).is_err());
    }

    #[test]
    fn native_encoders_name_the_ffmpeg_only_option() {
        let mut config = config(Codec::H264, "out.mp4");
        assert_eq!(config.ffmpeg_only_option(), None);
        config.gop = Some(30);
        assert_eq!(config.ffmpeg_only_option(), Some("--gop"));
        let mut ten_bit = config_plain(Codec::H264, "out.mp4");
        ten_bit.pix_fmt = Some(PixelFormat::Yuv420p10le);
        assert_eq!(ten_bit.ffmpeg_only_option(), Some("--pixel-format"));
        let mut vp9_alpha = config_plain(Codec::Vp9, "out.webm");
        vp9_alpha.pix_fmt = Some(PixelFormat::Yuva420p);
        assert_eq!(vp9_alpha.ffmpeg_only_option(), None);
    }

    fn config_plain(codec: Codec, output: &str) -> EncoderConfig {
        EncoderConfig::new(output, FrameSize::new(320, 240), Fps::new(30, 1), 30, codec)
    }

    #[test]
    fn extensions_name_the_new_containers() {
        assert_eq!(Container::from_path("a.mkv").unwrap(), Container::Matroska);
        assert_eq!(Container::from_path("a.WEBP").unwrap(), Container::WebP);
        assert_eq!(Container::from_path("a.apng").unwrap(), Container::APng);
        assert_eq!(Container::from_path("a.wav").unwrap(), Container::Wav);
        assert_eq!(Container::from_path("a.mp3").unwrap(), Container::Mp3);
        assert_eq!(Container::from_path("a.m4a").unwrap(), Container::M4a);
        assert!(Container::Wav.is_audio_only() && !Container::Mp4.is_audio_only());
    }
}

#[cfg(test)]
mod nv12_and_segment_tests {
    use std::path::Path;

    use super::{AudioFilter, audio_graph};
    use crate::{
        AudioInput, Backend, Codec, EncoderConfig, FfmpegEncoder, Fps, Frame, FrameLayout, FrameSize, Hardware,
        PixelFormat, ffmpeg_binary, nv12_from_straight,
    };

    fn h264(output: &str) -> EncoderConfig {
        let mut config = EncoderConfig::new(output, FrameSize::new(320, 240), Fps::new(30, 1), 30, Codec::H264);
        config.hardware = Hardware::Software;
        config
    }

    fn strings(args: Vec<std::ffi::OsString>) -> Vec<String> {
        args.iter().map(|arg| arg.to_string_lossy().into_owned()).collect()
    }

    fn has_pair(args: &[String], flag: &str, value: &str) -> bool {
        args.windows(2).any(|pair| pair[0] == flag && pair[1] == value)
    }

    fn ffmpeg_has(name: &str) -> bool {
        std::process::Command::new(ffmpeg_binary())
            .args(["-hide_banner", "-encoders"])
            .output()
            .is_ok_and(|output| String::from_utf8_lossy(&output.stdout).split_whitespace().any(|word| word == name))
    }

    fn fixture(size: FrameSize, shift: usize) -> Frame {
        let (width, height) = (size.width as usize, size.height as usize);
        let mut data = Vec::with_capacity(size.rgba_len());
        for y in 0..height {
            for x in 0..width {
                let grey = ((x + shift * 3) * 255 / (width - 1)) as u8;
                let ink = (8..40).contains(&y) && (6..58).contains(&x) && !(x / 3 + y / 4 + shift).is_multiple_of(5);
                let value = if ink { 16 } else { grey };
                data.extend_from_slice(&[value, value, value, 255]);
            }
        }
        Frame::new(size, data).expect("a fixture frame")
    }

    fn colour_fixture(size: FrameSize, shift: usize) -> Frame {
        let (width, height) = (size.width as usize, size.height as usize);
        let mut data = Vec::with_capacity(size.rgba_len());
        for y in 0..height {
            for x in 0..width {
                let red = (x * 255 / (width - 1)) as u8;
                let green = (y * 255 / (height - 1)) as u8;
                let blue = ((x + shift * 3) * 255 / (width - 1) + 128) as u8;
                let ink = (8..40).contains(&y) && (6..58).contains(&x) && !(x / 3 + y / 4 + shift).is_multiple_of(5);
                let (red, green, blue) = if ink { (235, 235, 235) } else { (red, green, blue) };
                data.extend_from_slice(&[red, green, blue, 255]);
            }
        }
        Frame::new(size, data).expect("a fixture frame")
    }

    fn worst_nv12_difference(size: FrameSize, fixture_frame: fn(FrameSize, usize) -> Frame) -> i32 {
        let dir = tempfile::tempdir().expect("a temp dir");
        let (width, height) = (size.width as usize, size.height as usize);
        let rgba: Vec<Frame> = (0..3).map(|shift| fixture_frame(size, shift)).collect();
        let planar: Vec<Frame> = rgba
            .iter()
            .map(|frame| {
                let mut data = vec![0; size.pixel_count() * 3 / 2];
                nv12_from_straight(frame.data(), width, height, &mut data).expect("a conversion");
                Frame::nv12(size, data).expect("an NV12 frame")
            })
            .collect();
        let mut straight = EncoderConfig::new(dir.path().join("rgba.mp4"), size, Fps::new(30, 1), 3, Codec::H264);
        straight.hardware = Hardware::Software;
        straight.backend = Backend::Ffmpeg;
        straight.crf = Some(0);
        let mut nv12 = EncoderConfig::new(dir.path().join("nv12.mp4"), size, Fps::new(30, 1), 3, Codec::H264);
        nv12.hardware = Hardware::Software;
        nv12.backend = Backend::Ffmpeg;
        nv12.crf = Some(0);
        nv12.input = FrameLayout::Nv12;
        let (straight_path, nv12_path) = (straight.output.clone(), nv12.output.clone());
        encode(straight, &rgba);
        encode(nv12, &planar);
        let (from_rgba, from_nv12) = (decode(&straight_path), decode(&nv12_path));
        assert_eq!(from_rgba.len(), from_nv12.len());
        from_rgba.iter().zip(&from_nv12).map(|(a, b)| (i32::from(*a) - i32::from(*b)).abs()).max().unwrap_or(0)
    }

    fn encode(config: EncoderConfig, frames: &[Frame]) {
        let mut encoder = FfmpegEncoder::spawn(config).expect("ffmpeg starts");
        for frame in frames {
            encoder.write_frame(frame).expect("a frame is written");
        }
        encoder.finish().expect("the encode finishes");
    }

    fn decode(path: &Path) -> Vec<u8> {
        let output = std::process::Command::new(ffmpeg_binary())
            .args(["-v", "error", "-i"])
            .arg(path)
            .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
            .output()
            .expect("ffmpeg runs");
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        output.stdout
    }

    #[test]
    fn nv12_input_is_declared_to_ffmpeg_and_only_tagged() {
        let mut planar = h264("out.mp4");
        planar.input = FrameLayout::Nv12;
        let args = strings(planar.arguments().expect("arguments"));
        assert!(has_pair(&args, "-pix_fmt", "nv12"));
        let filter = args.iter().skip_while(|arg| arg.as_str() != "-vf").nth(1).cloned().unwrap_or_default();
        assert_eq!(filter, "setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv,format=yuv420p");
        assert!(has_pair(&args, "-colorspace", "bt709"));
        assert!(has_pair(&args, "-color_range", "tv"));
    }

    #[test]
    fn planar_yuv420p_input_skips_the_format_conversion() {
        let mut planar = h264("out.mp4");
        planar.input = FrameLayout::Yuv420p;
        let args = strings(planar.arguments().expect("arguments"));
        assert!(has_pair(&args, "-pix_fmt", "yuv420p"));
        let filter = args.iter().skip_while(|arg| arg.as_str() != "-vf").nth(1).cloned().unwrap_or_default();
        assert_eq!(filter, "setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv");
        let mut ten_bit = h264("out.mp4");
        ten_bit.input = FrameLayout::Yuv420p;
        ten_bit.pix_fmt = Some(PixelFormat::Yuv420p10le);
        assert!(ten_bit.validate().is_err());
    }

    #[test]
    fn nv12_frames_need_a_4_2_0_software_codec_and_even_sizes() {
        let mut prores = EncoderConfig::new("out.mov", FrameSize::new(320, 240), Fps::new(30, 1), 30, Codec::ProRes422);
        prores.input = FrameLayout::Nv12;
        assert!(prores.validate().is_err());
        let mut ten_bit = h264("out.mp4");
        ten_bit.input = FrameLayout::Nv12;
        ten_bit.pix_fmt = Some(PixelFormat::Yuv420p10le);
        assert!(ten_bit.validate().is_err());
        let mut odd = h264("out.mp4");
        odd.input = FrameLayout::Nv12;
        odd.size = FrameSize::new(321, 240);
        assert!(odd.validate().is_err());
        let mut plain = h264("out.mp4");
        plain.input = FrameLayout::Nv12;
        assert!(plain.validate().is_ok());
    }

    #[test]
    fn segment_encoder_knobs_control_faststart_threads_and_preencoded_audio_join() {
        let mut seg = h264("seg.mp4");
        seg.faststart = false;
        seg.threads = Some(6);
        let seg_args = strings(seg.arguments().expect("arguments"));
        assert!(!seg_args.iter().any(|arg| arg == "-movflags"), "{seg_args:?}");
        assert!(has_pair(&seg_args, "-threads", "6"), "{seg_args:?}");

        let joined = h264("out.mp4");
        let join_args = strings(
            joined.join_arguments_with_audio(Path::new("segments.txt"), Path::new("audio.m4a")).expect("arguments"),
        );
        assert!(has_pair(&join_args, "-f", "concat"));
        assert!(has_pair(&join_args, "-i", "segments.txt"));
        assert!(has_pair(&join_args, "-i", "audio.m4a"));
        assert!(has_pair(&join_args, "-map", "0:v:0"));
        assert!(has_pair(&join_args, "-map", "1:a:0"));
        assert!(has_pair(&join_args, "-c:v", "copy"));
        assert!(has_pair(&join_args, "-c:a", "copy"));
        assert!(has_pair(&join_args, "-movflags", "+faststart"));
    }

    #[test]
    fn a_segment_join_copies_the_video_and_muxes_the_sound_once() {
        let mut joined = h264("out.mp4");
        joined.audio = vec![AudioInput::new("a.wav")];
        let graph = joined.filtergraph(None).expect("a graph").expect("audio is mixed");
        let filter = AudioFilter::new(graph).expect("a filter");
        let args = strings(joined.join_arguments(Path::new("segments.txt"), Some(&filter)).expect("arguments"));
        assert!(has_pair(&args, "-f", "concat"));
        assert!(has_pair(&args, "-i", "segments.txt"));
        assert!(has_pair(&args, "-c:v", "copy"));
        assert!(has_pair(&args, "-map", "[aout]"));
        assert!(has_pair(&args, "-t", "1.000000"));
        assert_eq!(args.iter().filter(|arg| arg.as_str() == "-c:v").count(), 1);
        assert_eq!(args.last().map(String::as_str), Some("out.mp4"));
        assert!(audio_graph(&joined.audio, &[], f64::INFINITY, 1, None).contains("[1:a]"));
    }

    #[test]
    fn planar_yuv420p_frames_decode_to_the_same_bytes_as_nv12_frames() {
        let size = FrameSize::new(64, 48);
        let (width, height) = (size.width as usize, size.height as usize);
        let dir = tempfile::tempdir().expect("a temp dir");
        let mut decoded = Vec::new();
        for layout in [FrameLayout::Nv12, FrameLayout::Yuv420p] {
            let mut config = EncoderConfig::new(
                dir.path().join(format!("{}.mp4", layout.as_str())),
                size,
                Fps::new(30, 1),
                3,
                Codec::H264,
            );
            config.hardware = Hardware::Software;
            config.backend = Backend::Ffmpeg;
            config.crf = Some(0);
            config.input = layout;
            let path = config.output.clone();
            let frames: Vec<Frame> = (0..3)
                .map(|shift| {
                    let rgba = colour_fixture(size, shift);
                    let mut data = vec![0; size.pixel_count() * 3 / 2];
                    let convert =
                        if layout == FrameLayout::Nv12 { nv12_from_straight } else { crate::yuv420p_from_straight };
                    convert(rgba.data(), width, height, &mut data).expect("a conversion");
                    Frame::pooled(size, layout, data, &crate::BufferPool::default()).expect("a frame")
                })
                .collect();
            encode(config, &frames);
            decoded.push(decode(&path));
        }
        assert_eq!(decoded[0], decoded[1]);
    }

    #[test]
    fn nv12_frames_decode_within_two_levels_of_the_rgba_path() {
        if !ffmpeg_has("libx264") {
            eprintln!("skipping: this ffmpeg has no libx264");
            return;
        }
        let worst = worst_nv12_difference(FrameSize::new(64, 48), fixture);
        assert!(worst <= 2, "the NV12 path is {worst} levels from the RGBA path on grey");
    }

    #[test]
    fn nv12_frames_of_a_colour_gradient_stay_within_the_measured_tolerance() {
        if !ffmpeg_has("libx264") {
            eprintln!("skipping: this ffmpeg has no libx264");
            return;
        }
        let worst = worst_nv12_difference(FrameSize::new(64, 48), colour_fixture);
        assert!(
            worst <= 16,
            "the NV12 path is {worst} levels from the RGBA path on a colour gradient; the 2x2 chroma average \
             differs from swscale's chroma filter at colour edges, and this fixture measures 13"
        );
    }
}
