//! Media for NSH Motion: straight RGBA frames, stills, image sequences, and video encoding with audio.
//! Video goes through an ffmpeg subprocess, or on macOS through AVFoundation (`Backend::Native`).
//!
//! Frames are 8-bit straight (unpremultiplied) RGBA, the layout of a Skia `RGBA8888` /
//! `Unpremul` readback and of ffmpeg's `rawvideo` input. `ffmpeg` and `ffprobe` are runtime
//! dependencies, never linked; the `FFMPEG` and `FFPROBE` environment variables override their
//! binary paths.

#[cfg(target_os = "macos")]
mod apple;
mod decode;
mod encoder;
mod error;
mod ffmpeg;
mod frame;
mod probe;
mod still;
mod time;
mod util;
mod writer;

#[cfg(target_os = "macos")]
pub use apple::{AppleCancel, AppleEncoder};
pub use decode::{DecoderKill, Decoders, Picture, SourceInfo, VideoSource, probe_source};
pub use encoder::{Backend, Encoder, EncoderCancel, check_backend};
pub use error::{MediaError, code};
pub use ffmpeg::{
    AudioInput, Codec, Container, EncodeSummary, EncoderConfig, FfmpegEncoder, FfmpegProcess, Hardware, PixelFormat,
    encode_audio, ffmpeg_binary, resolve_hardware,
};
pub use frame::Frame;
pub use probe::{ProbeInfo, ffprobe_binary, probe};
pub use still::{ImageSequence, encode_jpeg, encode_png, flatten_over_black, write_jpeg, write_png};
pub use time::{Fps, FrameSize};
pub use writer::{FrameSender, OrderedWriter, WRITER_STOPPED};
