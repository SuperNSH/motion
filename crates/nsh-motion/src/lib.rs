//! Headless video for Native Shell (NSH) apps: a TSX authoring API (`tsx/`)
//! compiled into the app, a frame driver that steps a composition on an
//! `nsh-engine` `LocalEngine` with a manual clock, and the render pipeline that
//! paints display lists with Skia and encodes them with ffmpeg.

pub mod assets;
pub mod bundle;
pub mod driver;
pub mod error;
pub mod exact;
pub mod init;
pub mod preview;
pub mod render;
pub mod watch;

pub use assets::DirectoryAssets;
pub use bundle::{Bundle, CompileOptions, DEFAULT_SEED, compile, compile_with};
pub use driver::{AudioClip, CompositionMeta, Driver, DriverOptions, FrameOutput, MotionBlur};
pub use error::Error;
pub use init::{Scaffold, scaffold};
pub use render::{
    Cancel, FrameRange, FramesJob, FramesSummary, ImageFormat, Progress, RenderJob, RenderSummary, StillJob,
    StillSummary, compositions, partial_path, render, render_frames, render_still,
};
