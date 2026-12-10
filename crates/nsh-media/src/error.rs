use std::fmt;

/// Stable error codes, one per [`MediaError`] variant family.
pub mod code {
    pub const FFMPEG_NOT_FOUND: &str = "ERR_MEDIA_FFMPEG_NOT_FOUND";
    pub const FFMPEG_FAILED: &str = "ERR_MEDIA_FFMPEG_FAILED";
    pub const FFPROBE_NOT_FOUND: &str = "ERR_MEDIA_FFPROBE_NOT_FOUND";
    pub const FFPROBE_FAILED: &str = "ERR_MEDIA_FFPROBE_FAILED";
    pub const INVALID_CONFIG: &str = "ERR_MEDIA_INVALID_CONFIG";
    pub const INVALID_FRAME: &str = "ERR_MEDIA_INVALID_FRAME";
    pub const IO: &str = "ERR_MEDIA_IO";
    pub const WRITER: &str = "ERR_MEDIA_WRITER";
    pub const PNG: &str = "ERR_MEDIA_PNG";
    pub const JPEG: &str = "ERR_MEDIA_JPEG";
    pub const NATIVE: &str = "ERR_MEDIA_NATIVE";
    pub const NO_VIDEO_STREAM: &str = "ERR_MEDIA_NO_VIDEO_STREAM";
    pub const AUDIO: &str = "ERR_MEDIA_AUDIO";
}

/// Everything that can go wrong while writing stills, encoding video or probing a file.
#[derive(Debug)]
pub enum MediaError {
    FfmpegNotFound {
        binary: String,
        hint: String,
    },
    FfmpegFailed {
        status: String,
        stderr_tail: String,
    },
    FfprobeNotFound {
        binary: String,
        hint: String,
    },
    FfprobeFailed {
        message: String,
        stderr_tail: String,
    },
    InvalidConfig(String),
    InvalidFrame(String),
    Io {
        context: String,
        source: std::io::Error,
    },
    Writer(String),
    Png(png::EncodingError),
    Jpeg(jpeg_encoder::EncodingError),
    Native {
        message: String,
    },
    NoVideoStream {
        path: String,
    },
    /// An audio clip the mixer cannot read; `path` names the file.
    Audio {
        path: String,
        message: String,
    },
}

impl MediaError {
    /// The stable `ERR_MEDIA_*` code for this error.
    pub fn code(&self) -> &'static str {
        match self {
            Self::FfmpegNotFound { .. } => code::FFMPEG_NOT_FOUND,
            Self::FfmpegFailed { .. } => code::FFMPEG_FAILED,
            Self::FfprobeNotFound { .. } => code::FFPROBE_NOT_FOUND,
            Self::FfprobeFailed { .. } => code::FFPROBE_FAILED,
            Self::InvalidConfig(_) => code::INVALID_CONFIG,
            Self::InvalidFrame(_) => code::INVALID_FRAME,
            Self::Io { .. } => code::IO,
            Self::Writer(_) => code::WRITER,
            Self::Png(_) => code::PNG,
            Self::Jpeg(_) => code::JPEG,
            Self::Native { .. } => code::NATIVE,
            Self::NoVideoStream { .. } => code::NO_VIDEO_STREAM,
            Self::Audio { .. } => code::AUDIO,
        }
    }

    pub(crate) fn ffmpeg_not_found(binary: &str) -> Self {
        Self::FfmpegNotFound { binary: binary.to_string(), hint: ffmpeg_hint() }
    }

    pub(crate) fn gif_needs_ffmpeg(binary: &str) -> Self {
        Self::FfmpegNotFound { binary: binary.to_string(), hint: format!("GIF needs ffmpeg; {FFMPEG_INSTALL}") }
    }

    pub(crate) fn ffprobe_not_found(binary: &str) -> Self {
        Self::FfprobeNotFound {
            binary: binary.to_string(),
            hint:
                "install ffmpeg's probe tool (macOS: brew install ffmpeg; Debian/Ubuntu: sudo apt-get install ffmpeg) \
                   or set FFPROBE to the binary path"
                    .to_string(),
        }
    }

    pub(crate) fn invalid_config(message: impl Into<String>) -> Self {
        Self::InvalidConfig(message.into())
    }

    pub(crate) fn invalid_frame(message: impl Into<String>) -> Self {
        Self::InvalidFrame(message.into())
    }

    pub(crate) fn io(context: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io { context: context.into(), source }
    }
}

const FFMPEG_INSTALL: &str = "install ffmpeg (macOS: brew install ffmpeg; Debian/Ubuntu: sudo apt-get install ffmpeg) \
                              or set FFMPEG to the binary path";

/// The hint for a missing ffmpeg. It names the native encoder of this platform, where there is one.
fn ffmpeg_hint() -> String {
    let base = FFMPEG_INSTALL;
    if cfg!(target_os = "macos") {
        format!("{base}; H.264, HEVC and ProRes also encode without ffmpeg with --encoder native")
    } else if cfg!(target_os = "windows") {
        format!("{base}; H.264 and HEVC also encode without ffmpeg with --encoder native (Media Foundation)")
    } else if cfg!(target_os = "linux") {
        format!(
            "{base}; H.264, HEVC and VP9 also encode without ffmpeg with --encoder native (GStreamer, \
             gstreamer1.0-tools and the plugin packages)"
        )
    } else {
        base.to_string()
    }
}

impl fmt::Display for MediaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let code = self.code();
        match self {
            Self::FfmpegNotFound { binary, hint } => write!(f, "{code}: {binary:?} was not found; {hint}"),
            Self::FfmpegFailed { status, stderr_tail } => {
                write!(f, "{code}: ffmpeg failed ({status})")?;
                if !stderr_tail.is_empty() {
                    write!(f, "\n{stderr_tail}")?;
                }
                Ok(())
            }
            Self::FfprobeNotFound { binary, hint } => write!(f, "{code}: {binary:?} was not found; {hint}"),
            Self::FfprobeFailed { message, stderr_tail } => {
                write!(f, "{code}: {message}")?;
                if !stderr_tail.is_empty() {
                    write!(f, "\n{stderr_tail}")?;
                }
                Ok(())
            }
            Self::InvalidConfig(message) => write!(f, "{code}: {message}"),
            Self::InvalidFrame(message) => write!(f, "{code}: {message}"),
            Self::Io { context, source } if context.is_empty() => write!(f, "{code}: {source}"),
            Self::Io { context, source } => write!(f, "{code}: {context}: {source}"),
            Self::Writer(message) => write!(f, "{code}: {message}"),
            Self::Png(error) => write!(f, "{code}: {error}"),
            Self::Jpeg(error) => write!(f, "{code}: {error}"),
            Self::Native { message } => write!(f, "{code}: {message}"),
            Self::NoVideoStream { path } => write!(f, "{code}: {path} has no video stream"),
            Self::Audio { path, message } => write!(f, "{code}: {path}: {message}"),
        }
    }
}

impl std::error::Error for MediaError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Png(error) => Some(error),
            Self::Jpeg(error) => Some(error),
            _ => None,
        }
    }
}

impl From<std::io::Error> for MediaError {
    fn from(source: std::io::Error) -> Self {
        Self::Io { context: String::new(), source }
    }
}
