mod app_log;
pub mod assets;
mod audio_qa;
mod batch;
pub mod bundle;
pub mod capture;
#[doc(hidden)]
pub mod cli;
mod doctor;
pub mod driver;
pub mod error;
pub mod exact;
mod gpu_views;
pub mod init;
mod inspect;
mod kit;
mod lottie;
mod mcp;
pub mod preview;
mod preview_3d;
pub mod remote;
pub mod render;
mod report;
pub mod review;
mod runner;
mod skill;
mod sksl;
pub mod studio_edits;
mod three;
pub mod timespec;
mod video;
mod voice;
pub mod watch;
mod waveform;
mod webgpu_views;

pub use assets::AssetResolver;
pub use bundle::{Bundle, CompileOptions, DEFAULT_SEED, Extensions, compile, compile_with};
pub use driver::{AudioClip, ClipMix, CompositionMeta, Driver, DriverOptions, FrameOutput, MixClip, MotionBlur};
pub use error::Error;
pub use init::{Scaffold, scaffold};
pub use render::{
    AudioSummary, Cancel, Crop, Encoding, FrameBound, FrameRange, FrameSpan, FramesJob, FramesSummary, ImageFormat,
    Progress, RenderJob, RenderSummary, Renderer, Segments, StillJob, StillSummary, compositions, compositions_with,
    partial_path, render, render_audio, render_frames, render_still, scale_to,
};
pub use studio_edits::{
    EditDocument, ImageCache, Kind, Layer, MAX_UNDO, SIDECAR_FORMAT, bundled_font, check_images, composite, fonts,
    measured, overlay, parse_hide, project_root, to_tsx,
};
