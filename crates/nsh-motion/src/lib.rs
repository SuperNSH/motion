//! Headless video for Native Shell (NSH) apps: a TSX authoring API (`tsx/`)
//! compiled into the app, a frame driver that steps a composition on an
//! `nsh-engine` `LocalEngine` with a manual clock, and the render pipeline that
//! paints display lists with Skia and encodes them with ffmpeg.

mod app_log;
pub mod assets;
pub mod bundle;
#[doc(hidden)]
pub mod cli;
pub mod driver;
pub mod error;
pub mod exact;
mod gpu_views;
pub mod init;
mod kit;
pub mod preview;
pub mod render;
pub mod review;
mod runner;
mod skill;
mod video;
pub mod watch;

pub use assets::AssetResolver;
pub use bundle::{Bundle, CompileOptions, DEFAULT_SEED, Extensions, compile, compile_with};
pub use driver::{AudioClip, CompositionMeta, Driver, DriverOptions, FrameOutput, MotionBlur};
pub use error::Error;
pub use init::{Scaffold, scaffold};
pub use render::{
    AudioSummary, Cancel, Crop, Encoding, FrameBound, FrameRange, FrameSpan, FramesJob, FramesSummary, ImageFormat,
    Progress, RenderJob, RenderSummary, StillJob, StillSummary, compositions, compositions_with, partial_path, render,
    render_audio, render_frames, render_still, scale_to,
};
