use std::{fmt, path::PathBuf, time::Duration};

/// Stable error codes, one per [`Error`] variant family.
pub mod code {
    pub const BUNDLE: &str = "ERR_MOTION_BUNDLE";
    pub const ENGINE: &str = "ERR_MOTION_ENGINE";
    pub const COMPOSITION: &str = "ERR_MOTION_COMPOSITION";
    pub const METADATA: &str = "ERR_MOTION_METADATA";
    pub const FRAME_ORDER: &str = "ERR_MOTION_FRAME_ORDER";
    pub const DELAY_RENDER: &str = "ERR_MOTION_DELAY_RENDER";
    pub const IO: &str = "ERR_MOTION_IO";
    pub const INVALID: &str = "ERR_MOTION_INVALID";
    pub const CANCELLED: &str = "ERR_MOTION_CANCELLED";
    pub const RUNNER: &str = "ERR_MOTION_RUNNER";
    pub const BATCH: &str = "ERR_MOTION_BATCH";
}

/// Everything that can go wrong compiling a composition or driving its frames.
#[derive(Debug)]
pub enum Error {
    /// The TSX entry did not build.
    Bundle {
        entry: PathBuf,
        message: String,
    },
    /// The engine failed to start, stopped, or never settled.
    Engine(String),
    /// No composition registered, a duplicate id, or an unknown id.
    Composition(String),
    Metadata(String),
    /// Frames must be stepped in order from 0.
    FrameOrder {
        expected: u32,
        got: u32,
    },
    /// A `delayRender` handle (with its labels) or the ready hook held the
    /// gate past the timeout.
    DelayRenderTimeout {
        labels: Vec<String>,
        waited: Duration,
    },
    Io {
        context: String,
        source: std::io::Error,
    },
    /// A render job is inconsistent: a bad scale, frame range or audio source.
    Invalid(String),
    /// An app's Rust runner could not be written, built or started.
    Runner(String),
    /// ffmpeg/ffprobe, a still writer or the frame writer failed.
    Media(nsh_media::MediaError),
    /// Skia could not paint or decode an image.
    Render(nsh_render::RenderError),
    /// The render was stopped through its [`Cancel`](crate::Cancel) handle; no output was kept.
    Cancelled,
    Batch {
        failed: usize,
        rows: usize,
    },
}

impl Error {
    /// The stable `ERR_MOTION_*` code for this error.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Bundle { .. } => code::BUNDLE,
            Self::Engine(_) => code::ENGINE,
            Self::Composition(_) => code::COMPOSITION,
            Self::Metadata(_) => code::METADATA,
            Self::FrameOrder { .. } => code::FRAME_ORDER,
            Self::DelayRenderTimeout { .. } => code::DELAY_RENDER,
            Self::Io { .. } => code::IO,
            Self::Invalid(_) => code::INVALID,
            Self::Runner(_) => code::RUNNER,
            Self::Media(error) => error.code(),
            Self::Render(error) => error.code(),
            Self::Cancelled => code::CANCELLED,
            Self::Batch { .. } => code::BATCH,
        }
    }

    pub(crate) fn bundle(entry: &std::path::Path, message: impl fmt::Display) -> Self {
        Self::Bundle { entry: entry.to_path_buf(), message: message.to_string() }
    }

    /// Wraps an engine failure (start, settle or a reported app error).
    pub fn engine(message: impl Into<String>) -> Self {
        Self::Engine(message.into())
    }

    pub(crate) fn composition(message: impl Into<String>) -> Self {
        Self::Composition(message.into())
    }

    /// Wraps an I/O failure with the context of what was read or written.
    pub fn io(context: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io { context: context.into(), source }
    }

    /// A render job or command line that cannot be run as given.
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::Invalid(message.into())
    }

    pub(crate) fn runner(message: impl Into<String>) -> Self {
        Self::Runner(message.into())
    }
}

impl From<nsh_media::MediaError> for Error {
    fn from(error: nsh_media::MediaError) -> Self {
        Self::Media(error)
    }
}

impl From<nsh_render::RenderError> for Error {
    fn from(error: nsh_render::RenderError) -> Self {
        Self::Render(error)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let code = self.code();
        match self {
            Self::Bundle { entry, message } => write!(f, "{code}: {}: {message}", entry.display()),
            Self::Engine(message) | Self::Composition(message) | Self::Metadata(message) => {
                write!(f, "{code}: {message}")
            }
            Self::FrameOrder { expected, got } => {
                write!(f, "{code}: expected frame {expected}, got {got}: step frames in order from 0")
            }
            Self::DelayRenderTimeout { labels, waited } if labels.is_empty() => {
                write!(f, "{code}: the ready hook held the gate for {} ms", waited.as_millis())
            }
            Self::DelayRenderTimeout { labels, waited } => write!(
                f,
                "{code}: delayRender held the gate for {} ms (labels: {})",
                waited.as_millis(),
                labels.join(", ")
            ),
            Self::Io { context, source } if context.is_empty() => write!(f, "{code}: {source}"),
            Self::Io { context, source } => write!(f, "{code}: {context}: {source}"),
            Self::Invalid(message) | Self::Runner(message) => write!(f, "{code}: {message}"),
            // The inner error's Display already starts with its own code.
            Self::Media(error) => write!(f, "{error}"),
            Self::Render(error) => write!(f, "{error}"),
            Self::Cancelled => write!(f, "{code}: the render was cancelled"),
            Self::Batch { failed, rows } => write!(f, "{code}: {failed} of {rows} rows failed"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Media(error) => Some(error),
            Self::Render(error) => Some(error),
            _ => None,
        }
    }
}
