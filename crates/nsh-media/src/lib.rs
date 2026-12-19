#[cfg(target_os = "macos")]
mod apple;
mod decode;
mod duck;
mod encoder;
mod error;
mod ffmpeg;
mod frame;
#[cfg(any(target_os = "linux", test))]
mod gstreamer;
mod master;
#[cfg(any(target_os = "linux", target_os = "windows", test))]
mod mix;
#[cfg(any(target_os = "linux", target_os = "windows", test))]
mod mp4;
mod pcm;
mod probe;
mod still;
#[cfg(any(target_os = "linux", target_os = "windows", test))]
mod stretch;
mod time;
mod util;
#[cfg(target_os = "windows")]
mod windows;
mod writer;
mod yuv;

#[cfg(target_os = "macos")]
pub use apple::{AppleCancel, AppleEncoder, ApplePixelBuffer, ApplePixelPool};
pub use decode::{DecoderKill, Decoders, HARD_DECODER_CAP, Picture, SourceInfo, VideoSource, probe_source};
pub use duck::{ActiveClip, Duck, LoopCurve, active_clips, source_seconds};
pub use encoder::{Backend, Encoder, EncoderCancel, check_backend};
pub use error::{MediaError, code};
pub use ffmpeg::{
    AudioInput, Codec, Container, EncodeSummary, EncoderConfig, FfmpegEncoder, FfmpegProcess, Hardware,
    MAX_PLAYBACK_RATE, MIN_PLAYBACK_RATE, PixelFormat, Preset, Tune, encode_audio, encode_segment_audio, encode_webp,
    ffmpeg_binary, ffmpeg_installed, join_segments, join_segments_with_audio, resolve_hardware,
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
