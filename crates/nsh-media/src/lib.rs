//! Media for NSH Motion: straight RGBA frames, stills, image sequences, and video encoding with audio.
//! Video goes through an ffmpeg subprocess, or through the platform's own encoder (`Backend::Native`): AVFoundation on
//! macOS, Media Foundation on Windows and GStreamer on Linux.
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
#[cfg(any(target_os = "linux", test))]
mod gstreamer;
#[cfg(any(target_os = "linux", target_os = "windows", test))]
mod mix;
#[cfg(any(target_os = "linux", target_os = "windows", test))]
mod mp4;
mod pcm;
mod probe;
mod still;
mod time;
mod util;
#[cfg(target_os = "windows")]
mod windows;
mod writer;
mod yuv;

#[cfg(target_os = "macos")]
pub use apple::{AppleCancel, AppleEncoder, ApplePixelBuffer, ApplePixelPool};
pub use decode::{DecoderKill, Decoders, HARD_DECODER_CAP, Picture, SourceInfo, VideoSource, probe_source};
pub use encoder::{Backend, Encoder, EncoderCancel, check_backend};
pub use error::{MediaError, code};
pub use ffmpeg::{
    AudioInput, Codec, Container, EncodeSummary, EncoderConfig, FfmpegEncoder, FfmpegProcess, Hardware, PixelFormat,
    Preset, Tune, encode_audio, encode_webp, ffmpeg_binary, ffmpeg_installed, join_segments, resolve_hardware,
};
pub use frame::{BufferPool, Frame, FrameLayout};
#[cfg(target_os = "linux")]
pub use gstreamer::GStreamerEncoder;
pub use pcm::{MAX_DECODE_SECONDS, Pcm, decode_mono};
pub use probe::{MediaInfo, ProbeInfo, ffprobe_binary, media_info, probe};
pub use still::{ImageSequence, crop, encode_jpeg, encode_png, flatten_over_black, write_jpeg, write_png};
pub use time::{Fps, FrameSize};
#[cfg(target_os = "windows")]
pub use windows::WindowsEncoder;
pub use writer::{FrameSender, OrderedWriter, WRITER_STOPPED};
pub use yuv::{nv12_from_premultiplied, nv12_from_straight, yuv420p_from_premultiplied, yuv420p_from_straight};
