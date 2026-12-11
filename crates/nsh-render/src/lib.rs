//! Skia painter and text engine for NSH Motion display lists.

mod canvas;
mod error;
mod fonts;
mod gpu;
mod gpu_view;
mod hash;
mod painter;
mod text;

pub use error::{RenderError, code};
pub use fonts::{DEFAULT_FONT_FAMILY, FontRegistry};
pub use gpu::{Gpu, NO_ADAPTER, Picture};
pub use gpu_view::{GpuViews, ViewsDevice};
pub use painter::Painter;
pub use text::{
    ShapedBox, ShapedLine, ShapedText, SkiaPrepared, SkiaTextEngine, SkiaTextLayout, TextShape, TextShaper,
};
