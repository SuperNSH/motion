use std::fmt;

/// Stable error codes, one per [`RenderError`] variant.
pub mod code {
    pub const IMAGE_DECODE: &str = "ERR_RENDER_IMAGE_DECODE";
    pub const FRAME_SIZE: &str = "ERR_RENDER_FRAME_SIZE";
    pub const FRAME_TOO_LARGE: &str = "ERR_RENDER_FRAME_TOO_LARGE";
    pub const SURFACE: &str = "ERR_RENDER_SURFACE";
    pub const READBACK: &str = "ERR_RENDER_READBACK";
    pub const FONTS: &str = "ERR_RENDER_FONTS";
    pub const SHADER: &str = "ERR_RENDER_SHADER";
    pub const GPU_VIEW: &str = "ERR_RENDER_GPU_VIEW";
    pub const GPU_RENDERER: &str = "ERR_RENDER_GPU_RENDERER";
}

/// What painting can refuse: a frame buffer of the wrong length, an unusable surface, or an image
/// that does not decode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderError {
    /// The image behind `key` could not be read or decoded.
    ImageDecode {
        /// The image's cache key (its URI).
        key: String,
        /// What went wrong.
        message: String,
    },
    /// The caller's buffer does not match the display list's size.
    FrameSize {
        /// Bytes the list's size requires.
        expected: usize,
        /// Bytes the buffer holds.
        actual: usize,
    },
    /// The display list's frame does not fit in a buffer of this machine's address space.
    FrameTooLarge {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
    },
    /// Skia could not create a raster surface of this size.
    Surface {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
    },
    /// Skia painted the surface but could not copy it into the caller's buffer.
    Readback {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
    },
    /// The display list was built with more registered fonts than the painter's registry holds.
    Fonts {
        /// The registry version the list was built with.
        version: u32,
        /// The fonts the registry holds.
        registered: u32,
    },
    /// A shader could not draw: the GPU refused its program, or it failed on the device.
    Shader {
        /// What went wrong, in the program's terms where the GPU gave them.
        message: String,
    },
    /// A GPU view could not draw its frame: its renderer or the device refused it.
    GpuView {
        /// The view's id (its node id).
        id: u32,
        /// What went wrong, in wgpu's words where it gave them.
        message: String,
    },
    GpuRenderer {
        message: String,
    },
}

impl RenderError {
    /// The stable `ERR_RENDER_*` code for this error.
    pub fn code(&self) -> &'static str {
        match self {
            Self::ImageDecode { .. } => code::IMAGE_DECODE,
            Self::FrameSize { .. } => code::FRAME_SIZE,
            Self::FrameTooLarge { .. } => code::FRAME_TOO_LARGE,
            Self::Surface { .. } => code::SURFACE,
            Self::Readback { .. } => code::READBACK,
            Self::Fonts { .. } => code::FONTS,
            Self::Shader { .. } => code::SHADER,
            Self::GpuView { .. } => code::GPU_VIEW,
            Self::GpuRenderer { .. } => code::GPU_RENDERER,
        }
    }

    pub(crate) fn image_decode(key: &str, message: impl Into<String>) -> Self {
        Self::ImageDecode { key: key.to_string(), message: message.into() }
    }

    pub(crate) fn shader(message: impl Into<String>) -> Self {
        Self::Shader { message: message.into() }
    }
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let code = self.code();
        match self {
            Self::ImageDecode { key, message } => write!(f, "{code}: image {key:?}: {message}"),
            Self::FrameSize { expected, actual } => {
                write!(f, "{code}: the frame buffer is {actual} bytes, expected {expected}")
            }
            Self::FrameTooLarge { width, height } => {
                write!(f, "{code}: a {width}x{height} frame is too large for this machine")
            }
            Self::Surface { width, height } => write!(f, "{code}: cannot create a {width}x{height} raster surface"),
            Self::Readback { width, height } => {
                write!(f, "{code}: cannot read a {width}x{height} raster surface into the frame buffer")
            }
            Self::Fonts { version, registered } => {
                write!(f, "{code}: the list uses {version} registered fonts, the registry holds {registered}")
            }
            Self::Shader { message } => write!(f, "{code}: {message}"),
            Self::GpuView { id, message } => write!(f, "{code}: GPU view {id}: {message}"),
            Self::GpuRenderer { message } => write!(f, "{code}: {message}"),
        }
    }
}

impl std::error::Error for RenderError {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_variant_has_its_own_code() {
        let errors = [
            RenderError::image_decode("k", "m"),
            RenderError::FrameSize { expected: 4, actual: 0 },
            RenderError::FrameTooLarge { width: 1, height: 1 },
            RenderError::Surface { width: 1, height: 1 },
            RenderError::Readback { width: 1, height: 1 },
            RenderError::Fonts { version: 1, registered: 0 },
            RenderError::shader("m"),
            RenderError::GpuView { id: 1, message: "m".to_owned() },
            RenderError::GpuRenderer { message: "m".to_owned() },
        ];
        let codes: HashSet<&str> = errors.iter().map(RenderError::code).collect();
        assert_eq!(codes.len(), errors.len());
    }
}
