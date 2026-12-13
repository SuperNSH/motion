use std::process::Command;

use crate::{
    Fps, MediaError,
    util::{env_binary, stderr_tail},
};

/// The ffprobe binary: `$FFPROBE` when set, else `ffprobe` on `PATH`.
pub fn ffprobe_binary() -> String {
    env_binary("FFPROBE", "ffprobe")
}

/// What ffprobe reports about a media file.
#[derive(Clone, Debug, PartialEq)]
pub struct ProbeInfo {
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub frames: u64,
    pub fps: Fps,
    pub pix_fmt: String,
    pub duration: f64,
    pub has_audio: bool,
    pub color_space: Option<String>,
    pub color_primaries: Option<String>,
    pub color_transfer: Option<String>,
    pub color_range: Option<String>,
}

const ENTRIES: &str = "stream=codec_type,codec_name,width,height,pix_fmt,r_frame_rate,avg_frame_rate,nb_read_frames,nb_frames,color_space,color_primaries,color_transfer,color_range:format=duration";

/// Probes a file with ffprobe. Frames are counted, which decodes the whole video.
pub fn probe(path: impl AsRef<std::path::Path>) -> Result<ProbeInfo, MediaError> {
    let binary = ffprobe_binary();
    let output = Command::new(&binary)
        .args(["-v", "error", "-count_frames", "-show_entries", ENTRIES, "-of", "json"])
        .arg(path.as_ref())
        .output()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                MediaError::ffprobe_not_found(&binary)
            } else {
                MediaError::io(format!("run {binary}"), error)
            }
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(MediaError::FfprobeFailed {
            message: format!("{binary} exited with {}", output.status),
            stderr_tail: stderr_tail(&stderr),
        });
    }
    parse(&output.stdout)
}

/// What a file's header says about it; nothing is decoded.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaInfo {
    /// Seconds.
    pub duration: f64,
    pub has_audio: bool,
    pub has_video: bool,
    pub width: u32,
    pub height: u32,
    pub fps: Option<f64>,
}

/// Reads a video or sound file's header with ffprobe.
pub fn media_info(path: impl AsRef<std::path::Path>) -> Result<MediaInfo, MediaError> {
    let binary = ffprobe_binary();
    let output = Command::new(&binary)
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,width,height,avg_frame_rate,r_frame_rate:format=duration",
            "-of",
            "json",
        ])
        .arg(path.as_ref())
        .output()
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => MediaError::ffprobe_not_found(&binary),
            _ => MediaError::io(format!("run {binary}"), error),
        })?;
    if !output.status.success() {
        return Err(MediaError::FfprobeFailed {
            message: format!("{binary} exited with {}", output.status),
            stderr_tail: stderr_tail(&String::from_utf8_lossy(&output.stderr)),
        });
    }
    parse_info(&output.stdout, || {
        crate::probe_source(path.as_ref(), &crate::DecoderKill::default())?.duration().ok_or_else(|| {
            ffprobe_error(format!(
                "{} has no duration: ffprobe reports none and its frames span no time",
                path.as_ref().display()
            ))
        })
    })
}

fn parse_info(json: &[u8], frame_duration: impl FnOnce() -> Result<f64, MediaError>) -> Result<MediaInfo, MediaError> {
    let value: serde_json::Value =
        serde_json::from_slice(json).map_err(|error| ffprobe_error(format!("invalid ffprobe JSON: {error}")))?;
    let streams = value["streams"].as_array().ok_or_else(|| ffprobe_error("ffprobe returned no streams"))?;
    let of = |kind: &str| streams.iter().find(|stream| stream["codec_type"].as_str() == Some(kind));
    let video = of("video");
    let duration = match number_f64(&value["format"], "duration") {
        Some(duration) => duration,
        None => frame_duration()?,
    };
    Ok(MediaInfo {
        duration,
        has_audio: of("audio").is_some(),
        has_video: video.is_some(),
        width: video.and_then(|stream| number(stream, "width")).unwrap_or(0) as u32,
        height: video.and_then(|stream| number(stream, "height")).unwrap_or(0) as u32,
        fps: video.and_then(parse_fps).map(|fps| fps.as_f64()),
    })
}

fn parse(json: &[u8]) -> Result<ProbeInfo, MediaError> {
    let value: serde_json::Value =
        serde_json::from_slice(json).map_err(|error| ffprobe_error(format!("invalid ffprobe JSON: {error}")))?;
    let streams = value["streams"].as_array().ok_or_else(|| ffprobe_error("ffprobe returned no streams"))?;
    let video = streams
        .iter()
        .find(|stream| stream["codec_type"].as_str() == Some("video"))
        .ok_or_else(|| ffprobe_error("the file has no video stream"))?;
    let frames = number(video, "nb_read_frames").or_else(|| number(video, "nb_frames")).unwrap_or(0);
    Ok(ProbeInfo {
        codec: text(video, "codec_name").unwrap_or_default(),
        width: number(video, "width").unwrap_or(0) as u32,
        height: number(video, "height").unwrap_or(0) as u32,
        frames,
        fps: parse_fps(video).ok_or_else(|| ffprobe_error("ffprobe reported no usable frame rate"))?,
        pix_fmt: text(video, "pix_fmt").unwrap_or_default(),
        duration: number_f64(&value["format"], "duration").unwrap_or(0.0),
        has_audio: streams.iter().any(|stream| stream["codec_type"].as_str() == Some("audio")),
        color_space: text(video, "color_space"),
        color_primaries: text(video, "color_primaries"),
        color_transfer: text(video, "color_transfer"),
        color_range: text(video, "color_range"),
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct StreamShape {
    pub(crate) channels: Option<u32>,
    pub(crate) seconds: Option<f64>,
}

impl StreamShape {
    pub(crate) fn is_mono(self) -> bool {
        self.channels == Some(1)
    }
}

pub(crate) fn audio_stream(path: &std::path::Path, stream: usize) -> StreamShape {
    let output = Command::new(ffprobe_binary())
        .args(["-v", "error", "-select_streams"])
        .arg(format!("a:{stream}"))
        .args(["-show_entries", "stream=channels,duration:format=duration", "-of", "json"])
        .arg(path)
        .output();
    match output {
        Ok(output) if output.status.success() => parse_stream_shape(&output.stdout),
        _ => StreamShape::default(),
    }
}

fn parse_stream_shape(json: &[u8]) -> StreamShape {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(json) else {
        return StreamShape::default();
    };
    let stream = &value["streams"][0];
    StreamShape {
        channels: number(stream, "channels").map(|channels| channels as u32),
        seconds: number_f64(stream, "duration").or_else(|| number_f64(&value["format"], "duration")),
    }
}

pub(crate) fn ffprobe_error(message: impl Into<String>) -> MediaError {
    MediaError::FfprobeFailed { message: message.into(), stderr_tail: String::new() }
}

pub(crate) fn text(value: &serde_json::Value, key: &str) -> Option<String> {
    value[key].as_str().map(str::to_string)
}

pub(crate) fn number(value: &serde_json::Value, key: &str) -> Option<u64> {
    value[key].as_u64().or_else(|| value[key].as_str().and_then(|text| text.parse().ok()))
}

pub(crate) fn number_f64(value: &serde_json::Value, key: &str) -> Option<f64> {
    value[key].as_f64().or_else(|| value[key].as_str().and_then(|text| text.parse().ok()))
}

pub(crate) fn parse_fps(stream: &serde_json::Value) -> Option<Fps> {
    ["avg_frame_rate", "r_frame_rate"].into_iter().find_map(|key| {
        let (num, den) = stream[key].as_str()?.split_once('/')?;
        let num: u32 = num.parse().ok()?;
        let den: u32 = den.parse().ok()?;
        (num > 0 && den > 0).then(|| Fps::new(num, den))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ffprobe_json() {
        let json = br#"{
            "streams": [
                {
                    "codec_name": "h264",
                    "codec_type": "video",
                    "width": 320,
                    "height": 240,
                    "pix_fmt": "yuv420p",
                    "color_range": "tv",
                    "color_space": "bt709",
                    "color_transfer": "bt709",
                    "color_primaries": "bt709",
                    "avg_frame_rate": "30000/1001",
                    "nb_read_frames": "30"
                },
                { "codec_name": "aac", "codec_type": "audio", "nb_read_frames": "22" }
            ],
            "format": { "duration": "1.001000" }
        }"#;
        let info = parse(json).unwrap();
        assert_eq!(info.codec, "h264");
        assert_eq!(info.width, 320);
        assert_eq!(info.height, 240);
        assert_eq!(info.frames, 30);
        assert_eq!(info.fps, Fps::new(30_000, 1001));
        assert_eq!(info.pix_fmt, "yuv420p");
        assert_eq!(info.duration, 1.001);
        assert!(info.has_audio);
        assert_eq!(info.color_space.as_deref(), Some("bt709"));
        assert_eq!(info.color_primaries.as_deref(), Some("bt709"));
        assert_eq!(info.color_transfer.as_deref(), Some("bt709"));
        assert_eq!(info.color_range.as_deref(), Some("tv"));
    }

    #[test]
    fn rejects_json_without_video() {
        let error = parse(br#"{ "streams": [], "format": {} }"#).unwrap_err();
        assert_eq!(error.code(), crate::code::FFPROBE_FAILED);
    }
}
