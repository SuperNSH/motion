#[cfg(unix)]
use std::os::unix::process::CommandExt;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    fmt,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, ExitStatus, Stdio},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use crate::{
    Backend, Fps, Frame, FrameSize, MediaError,
    util::{env_binary, stderr_tail},
};

/// The ffmpeg binary: `$FFMPEG` when set, else `ffmpeg` on `PATH`.
pub fn ffmpeg_binary() -> String {
    env_binary("FFMPEG", "ffmpeg")
}

/// Encoder names from `ffmpeg -hide_banner -encoders`, probed once per process.
///
/// `FFMPEG` is read on the first probe; changing it later does not refresh this list.
fn ffmpeg_encoders() -> Option<&'static HashSet<String>> {
    static ENCODERS: OnceLock<Option<HashSet<String>>> = OnceLock::new();
    ENCODERS
        .get_or_init(|| {
            let output = Command::new(ffmpeg_binary())
                .args(["-hide_banner", "-encoders"])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .ok()?;
            output.status.success().then(|| parse_encoders(&output.stdout))
        })
        .as_ref()
}

fn parse_encoders(listing: &[u8]) -> HashSet<String> {
    String::from_utf8_lossy(listing)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let flags = fields.next()?;
            if flags.len() != 6 || !matches!(flags.as_bytes()[0], b'V' | b'A' | b'S') {
                return None;
            }
            fields.next().filter(|name| *name != "=").map(str::to_string)
        })
        .collect()
}

/// Video codecs supported by the ffmpeg backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    Hevc,
    /// Apple's HEVC with an alpha layer. Only VideoToolbox encodes it, so it needs macOS.
    HevcAlpha,
    ProRes422,
    ProRes4444,
    Vp9,
    Gif,
}

impl Codec {
    pub fn default_pix_fmt(self) -> PixelFormat {
        match self {
            Self::H264 | Self::Hevc | Self::Vp9 => PixelFormat::Yuv420p,
            Self::HevcAlpha => PixelFormat::Ayuv,
            Self::ProRes422 => PixelFormat::Yuv422p10le,
            Self::ProRes4444 => PixelFormat::Yuva444p10le,
            Self::Gif => PixelFormat::Pal8,
        }
    }

    fn default_crf(self) -> Option<u8> {
        match self {
            Self::H264 | Self::Hevc => Some(18),
            Self::Vp9 => Some(32),
            Self::ProRes422 | Self::ProRes4444 | Self::HevcAlpha | Self::Gif => None,
        }
    }

    fn accepts(self, container: Container) -> bool {
        match self {
            Self::H264 | Self::Hevc | Self::HevcAlpha => matches!(container, Container::Mp4 | Container::Mov),
            Self::ProRes422 | Self::ProRes4444 => container == Container::Mov,
            Self::Vp9 => container == Container::WebM,
            Self::Gif => container == Container::Gif,
        }
    }

    fn containers(self) -> &'static str {
        match self {
            Self::H264 | Self::Hevc | Self::HevcAlpha => ".mp4 or .mov",
            Self::ProRes422 | Self::ProRes4444 => ".mov",
            Self::Vp9 => ".webm",
            Self::Gif => ".gif",
        }
    }
}

impl fmt::Display for Codec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::H264 => "H.264",
            Self::Hevc => "HEVC",
            Self::HevcAlpha => "HEVC with alpha",
            Self::ProRes422 => "ProRes 422",
            Self::ProRes4444 => "ProRes 4444",
            Self::Vp9 => "VP9",
            Self::Gif => "GIF",
        })
    }
}

/// Pixel format of the encoded video stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    Yuv420p,
    Yuva420p,
    Yuv422p10le,
    Yuva444p10le,
    /// The HEVC with alpha input: 4:2:0 colour in the encoder, with a full-size alpha layer.
    Ayuv,
    Pal8,
}

impl PixelFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Yuv420p => "yuv420p",
            Self::Yuva420p => "yuva420p",
            Self::Yuv422p10le => "yuv422p10le",
            Self::Yuva444p10le => "yuva444p10le",
            Self::Ayuv => "ayuv",
            Self::Pal8 => "pal8",
        }
    }

    /// Which dimensions chroma subsampling needs to be even: width first, then height.
    fn even_dimensions(self) -> (bool, bool) {
        match self {
            Self::Yuv420p | Self::Yuva420p | Self::Ayuv => (true, true),
            Self::Yuv422p10le => (true, false),
            Self::Yuva444p10le => (false, false),
            Self::Pal8 => (false, false),
        }
    }

    fn subsampling(self) -> &'static str {
        match self {
            Self::Yuv420p | Self::Yuva420p => "4:2:0",
            Self::Ayuv => "4:2:0 colour",
            Self::Yuv422p10le => "4:2:2",
            Self::Pal8 => "palette",
            Self::Yuva444p10le => "4:4:4",
        }
    }
}

impl fmt::Display for PixelFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Output container, inferred from the output path's extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Container {
    Mp4,
    Mov,
    WebM,
    Gif,
}

impl Container {
    pub fn from_path(path: impl AsRef<std::path::Path>) -> Result<Self, MediaError> {
        let path = path.as_ref();
        let extension = path.extension().and_then(OsStr::to_str).map(str::to_ascii_lowercase);
        match extension.as_deref() {
            Some("mp4") => Ok(Self::Mp4),
            Some("mov") => Ok(Self::Mov),
            Some("webm") => Ok(Self::WebM),
            Some("gif") => Ok(Self::Gif),
            Some(other) => Err(MediaError::invalid_config(format!(
                "unsupported output extension .{other}; use .mp4, .mov, .webm or .gif"
            ))),
            None => Err(MediaError::invalid_config("output path has no extension; use .mp4, .mov, .webm or .gif")),
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mov => "mov",
            Self::WebM => "webm",
            Self::Gif => "gif",
        }
    }

    pub fn audio_codec(self) -> &'static str {
        match self {
            Self::WebM => "libopus",
            Self::Mp4 | Self::Mov | Self::Gif => "aac",
        }
    }

    pub fn audio_bitrate(self) -> &'static str {
        match self {
            Self::WebM => "160k",
            Self::Mp4 | Self::Mov | Self::Gif => "192k",
        }
    }

    fn supports_faststart(self) -> bool {
        !matches!(self, Self::WebM | Self::Gif)
    }
}

/// Encoder family.
///
/// `Auto` picks VideoToolbox for H.264/HEVC on macOS when the ffmpeg build lists that encoder,
/// and software otherwise (or on other platforms).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hardware {
    #[default]
    Auto,
    Software,
    VideoToolbox,
}

/// One audio clip mixed into the output.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioInput {
    pub path: PathBuf,
    /// Timeline position where the clip starts, in seconds.
    pub start_s: f64,
    /// Offset into the source file where playback starts, in seconds.
    pub trim_start_s: f64,
    /// Offset into the source file where playback stops; `None` plays to the end.
    pub trim_end_s: Option<f64>,
    /// Linear gain; `1.0` is unchanged.
    pub volume: f64,
    /// Gain over the clip's time from `start_s`: (seconds, gain) points joined by straight lines, times `volume`.
    pub envelope: Vec<(f64, f64)>,
    /// Repeats `trim_start_s..trim_end_s` (to the source's end when unset) until `loop_length_s` runs out.
    pub looped: bool,
    /// Seconds after `start_s` where a looped clip stops; `None` runs to the end of the output.
    pub loop_length_s: Option<f64>,
    /// Seconds into the loop where a looped clip starts playing; a render that begins mid-loop sets it.
    pub loop_offset_s: f64,
}

/// The most envelope points one clip may have: ffmpeg's expression parser runs out of memory on longer sums.
const MAX_ENVELOPE_POINTS: usize = 64;

impl AudioInput {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            start_s: 0.0,
            trim_start_s: 0.0,
            trim_end_s: None,
            volume: 1.0,
            envelope: Vec::new(),
            looped: false,
            loop_length_s: None,
            loop_offset_s: 0.0,
        }
    }
}

/// Everything needed to start an ffmpeg encode of straight RGBA frames.
#[derive(Clone, Debug, PartialEq)]
pub struct EncoderConfig {
    /// Output file; the container comes from its extension.
    pub output: PathBuf,
    pub size: FrameSize,
    pub fps: Fps,
    /// Total frame count. The writer rejects any other count and audio muxing uses it for `-t`.
    pub frames: u64,
    pub codec: Codec,
    /// x264, x265 and VP9 quality. `None` selects the codec default; ignored when `bitrate` is set.
    pub crf: Option<u8>,
    /// Target video bitrate in bits per second. Wins over `crf`; VideoToolbox always uses a bitrate.
    pub bitrate: Option<u64>,
    /// The ffmpeg VideoToolbox and software paths only; the native encoder ignores it.
    pub hardware: Hardware,
    /// Output pixel format. `None` uses ProRes 4444's YUVA, HEVC with alpha's AYUV, and opaque YUV 4:2:0 for the others;
    /// set `Yuva420p` to carry alpha in VP9. The native encoder accepts only the codec default.
    pub pix_fmt: Option<PixelFormat>,
    pub audio: Vec<AudioInput>,
    /// Which encoder writes the video. `Auto` uses ffmpeg when it is installed.
    pub backend: Backend,
}

impl EncoderConfig {
    pub fn new(output: impl Into<PathBuf>, size: FrameSize, fps: Fps, frames: u64, codec: Codec) -> Self {
        Self {
            output: output.into(),
            size,
            fps,
            frames,
            codec,
            crf: codec.default_crf(),
            bitrate: None,
            hardware: Hardware::default(),
            pix_fmt: None,
            audio: Vec::new(),
            backend: Backend::Auto,
        }
    }

    pub fn container(&self) -> Result<Container, MediaError> {
        Container::from_path(&self.output)
    }

    pub fn duration_s(&self) -> f64 {
        self.fps.duration_s(self.frames)
    }

    pub fn resolved_pix_fmt(&self) -> PixelFormat {
        self.pix_fmt.unwrap_or_else(|| self.codec.default_pix_fmt())
    }

    /// Rejects combinations ffmpeg would only fail on after the first frame.
    pub fn validate(&self) -> Result<(), MediaError> {
        if self.size.width == 0 || self.size.height == 0 {
            return Err(MediaError::invalid_config(format!("frame size must be non-zero, got {}", self.size)));
        }
        if self.frames == 0 {
            return Err(MediaError::invalid_config("frame count must be non-zero"));
        }
        if self.fps.num() == 0 || self.fps.den() == 0 {
            return Err(MediaError::invalid_config(format!("fps must be positive, got {}", self.fps.as_arg())));
        }
        let container = self.container()?;
        if !self.codec.accepts(container) {
            return Err(MediaError::invalid_config(format!(
                "{} cannot be written to .{}; use {}",
                self.codec,
                container.extension(),
                self.codec.containers()
            )));
        }
        if self.codec == Codec::Gif {
            // why: GIF stores each frame's delay in hundredths of a second, so players slow the animation above 50 fps.
            if u64::from(self.fps.num()) > 50 * u64::from(self.fps.den()) {
                return Err(MediaError::invalid_config(format!(
                    "GIF cannot play faster than 50 fps, got {}; pass --fps 50 or lower. --fps keeps the frame count, so the video's length changes with it",
                    self.fps.as_arg()
                )));
            }
            if self.pix_fmt.is_some() {
                return Err(MediaError::invalid_config("GIF chooses its own palette; leave pix_fmt unset"));
            }
            if !self.audio.is_empty() {
                return Err(MediaError::invalid_config("GIF has no sound; remove the audio inputs or write an .mp4"));
            }
        }
        let pix_fmt = self.resolved_pix_fmt();
        let (even_width, even_height) = pix_fmt.even_dimensions();
        let odd = |value: u32| !value.is_multiple_of(2);
        if (even_width && odd(self.size.width)) || (even_height && odd(self.size.height)) {
            if self.codec == Codec::HevcAlpha {
                return Err(MediaError::invalid_config(format!(
                    "HEVC with alpha needs an even width and height, got {}",
                    self.size
                )));
            }
            let requirement = if even_height { "even width and height" } else { "an even width" };
            return Err(MediaError::invalid_config(format!(
                "{pix_fmt} ({}) needs {requirement}, got {}",
                pix_fmt.subsampling(),
                self.size
            )));
        }
        for (index, audio) in self.audio.iter().enumerate() {
            let reject = |field: &str, value: f64| {
                Err(MediaError::invalid_config(format!(
                    "audio input {index}: {field} must be finite and non-negative, got {value}"
                )))
            };
            if !audio.start_s.is_finite() || audio.start_s < 0.0 {
                return reject("start_s", audio.start_s);
            }
            if !audio.trim_start_s.is_finite() || audio.trim_start_s < 0.0 {
                return reject("trim_start_s", audio.trim_start_s);
            }
            if !audio.volume.is_finite() || audio.volume < 0.0 {
                return reject("volume", audio.volume);
            }
            if audio.envelope.len() > MAX_ENVELOPE_POINTS {
                return Err(MediaError::invalid_config(format!(
                    "audio input {index}: the envelope has {} points: at most {MAX_ENVELOPE_POINTS} are allowed",
                    audio.envelope.len()
                )));
            }
            if audio.envelope.first().is_some_and(|&(time, _)| time != 0.0) {
                return Err(MediaError::invalid_config(format!(
                    "audio input {index}: the envelope must start at time 0, got {}",
                    audio.envelope[0].0
                )));
            }
            let mut previous: Option<f64> = None;
            for &(time, gain) in &audio.envelope {
                if !time.is_finite() || time < 0.0 || previous.is_some_and(|last| time <= last) {
                    return Err(MediaError::invalid_config(format!(
                        "audio input {index}: envelope times must be finite, non-negative and increasing, got {time}"
                    )));
                }
                if !gain.is_finite() || gain < 0.0 {
                    return reject("envelope gain", gain);
                }
                previous = Some(time);
            }
            if !audio.loop_offset_s.is_finite() || audio.loop_offset_s < 0.0 {
                return reject("loop_offset_s", audio.loop_offset_s);
            }
            if let Some(length) = audio.loop_length_s
                && (!length.is_finite() || length < 0.0)
            {
                return reject("loop_length_s", length);
            }
            if let Some(end) = audio.trim_end_s
                && (!end.is_finite() || end <= audio.trim_start_s)
            {
                return Err(MediaError::invalid_config(format!(
                    "audio input {index}: trim_end_s must be greater than trim_start_s, got {end}"
                )));
            }
        }
        self.effective_hardware()?;
        Ok(())
    }

    /// The exact ffmpeg argument list, without the binary name.
    ///
    /// Resolving `Hardware::Auto` probes `ffmpeg -encoders` the first time in a process.
    pub fn arguments(&self) -> Result<Vec<OsString>, MediaError> {
        self.validate()?;
        let container = self.container()?;
        let hardware = self.resolved_hardware()?;
        let pix_fmt = self.resolved_pix_fmt();
        let mut args = Vec::new();

        for name in ["-hide_banner", "-loglevel", "error", "-y"] {
            flag(&mut args, name);
        }
        pair(&mut args, "-f", "rawvideo");
        pair(&mut args, "-pix_fmt", "rgba");
        pair(&mut args, "-s", self.size.to_string());
        pair(&mut args, "-r", self.fps.as_arg());
        pair(&mut args, "-i", "pipe:0");
        for audio in &self.audio {
            pair(&mut args, "-i", audio.path.as_os_str());
        }
        if self.audio.is_empty() {
            flag(&mut args, "-an");
        }

        if self.codec == Codec::Gif {
            pair(&mut args, "-filter_complex", gif_palette_graph(self.size, self.frames));
            self.push_codec_args(&mut args, hardware);
        } else {
            pair(&mut args, "-vf", video_filter(self.codec, pix_fmt));
            self.push_codec_args(&mut args, hardware);
            pair(&mut args, "-pix_fmt", pix_fmt.as_str());
            pair(&mut args, "-colorspace", "bt709");
            pair(&mut args, "-color_primaries", "bt709");
            pair(&mut args, "-color_trc", "bt709");
            pair(&mut args, "-color_range", "tv");
        }

        if !self.audio.is_empty() {
            let (graph, label) = audio_graph(&self.audio, 1);
            pair(&mut args, "-filter_complex", graph);
            pair(&mut args, "-map", "0:v:0");
            pair(&mut args, "-map", format!("[{label}]"));
            pair(&mut args, "-c:a", container.audio_codec());
            pair(&mut args, "-b:a", container.audio_bitrate());
            pair(&mut args, "-t", seconds(self.duration_s()));
        }
        if container.supports_faststart() {
            pair(&mut args, "-movflags", "+faststart");
        }
        args.push(self.output.as_os_str().to_owned());
        Ok(args)
    }

    /// The requested hardware, checked against what this codec and platform can encode with.
    fn effective_hardware(&self) -> Result<Hardware, MediaError> {
        requested_hardware(self.codec, self.hardware)
    }

    /// The backend `arguments` uses: `Auto` resolves to VideoToolbox only when ffmpeg lists it.
    fn resolved_hardware(&self) -> Result<Hardware, MediaError> {
        resolve_hardware(self.codec, self.hardware)
    }

    fn push_codec_args(&self, args: &mut Vec<OsString>, hardware: Hardware) {
        let videotoolbox = hardware == Hardware::VideoToolbox;
        match self.codec {
            Codec::H264 if videotoolbox => {
                pair(args, "-c:v", "h264_videotoolbox");
                pair(args, "-b:v", self.videotoolbox_bitrate());
            }
            Codec::H264 => {
                pair(args, "-c:v", "libx264");
                pair(args, "-preset", "veryfast");
                self.push_rate_args(args);
            }
            Codec::Hevc if videotoolbox => {
                pair(args, "-c:v", "hevc_videotoolbox");
                pair(args, "-b:v", self.videotoolbox_bitrate());
                pair(args, "-tag:v", "hvc1");
            }
            Codec::Hevc => {
                pair(args, "-c:v", "libx265");
                pair(args, "-preset", "veryfast");
                self.push_rate_args(args);
                pair(args, "-tag:v", "hvc1");
            }
            Codec::HevcAlpha => {
                pair(args, "-c:v", "hevc_videotoolbox");
                pair(args, "-alpha_quality", "1");
                pair(args, "-b:v", self.videotoolbox_bitrate());
                pair(args, "-tag:v", "hvc1");
            }
            Codec::ProRes422 => {
                pair(args, "-c:v", "prores_ks");
                pair(args, "-profile:v", "3");
            }
            Codec::ProRes4444 => {
                pair(args, "-c:v", "prores_ks");
                pair(args, "-profile:v", "4");
            }
            Codec::Vp9 => {
                pair(args, "-c:v", "libvpx-vp9");
                pair(args, "-row-mt", "1");
                self.push_rate_args(args);
            }
            Codec::Gif => {
                pair(args, "-c:v", "gif");
                pair(args, "-loop", "0");
            }
        }
    }

    fn push_rate_args(&self, args: &mut Vec<OsString>) {
        if let Some(bitrate) = self.bitrate {
            pair(args, "-b:v", bitrate.to_string());
            return;
        }
        if let Some(crf) = self.crf.or_else(|| self.codec.default_crf()) {
            pair(args, "-crf", crf.to_string());
            if self.codec == Codec::Vp9 {
                pair(args, "-b:v", "0");
            }
        }
    }

    fn videotoolbox_bitrate(&self) -> String {
        self.bitrate.unwrap_or(12_000_000).to_string()
    }
}

/// The hardware a request names, before checking that this ffmpeg build has the encoder.
fn requested_hardware(codec: Codec, hardware: Hardware) -> Result<Hardware, MediaError> {
    // Apple's HEVC with alpha exists only in VideoToolbox, so there is no software path to fall back to.
    if codec == Codec::HevcAlpha {
        if !cfg!(target_os = "macos") {
            return Err(MediaError::invalid_config("HEVC with alpha needs macOS"));
        }
        if hardware == Hardware::Software {
            return Err(MediaError::invalid_config("HEVC with alpha needs VideoToolbox; software cannot encode it"));
        }
        return Ok(Hardware::VideoToolbox);
    }
    match hardware {
        Hardware::Software => Ok(Hardware::Software),
        Hardware::VideoToolbox => {
            if !cfg!(target_os = "macos") {
                return Err(MediaError::invalid_config("VideoToolbox is only available on macOS"));
            }
            if !matches!(codec, Codec::H264 | Codec::Hevc) {
                return Err(MediaError::invalid_config(format!("VideoToolbox cannot encode {codec}; use software")));
            }
            Ok(Hardware::VideoToolbox)
        }
        Hardware::Auto => {
            if cfg!(target_os = "macos") && matches!(codec, Codec::H264 | Codec::Hevc) {
                Ok(Hardware::VideoToolbox)
            } else {
                Ok(Hardware::Software)
            }
        }
    }
}

/// The encoder backend an encode with `codec` and `requested` uses. `Auto` probes ffmpeg's encoder
/// list once per process, so the answer is the one `EncoderConfig::arguments` acts on.
pub fn resolve_hardware(codec: Codec, requested: Hardware) -> Result<Hardware, MediaError> {
    let hardware = requested_hardware(codec, requested)?;
    // HEVC with alpha needs ffmpeg's VideoToolbox encoder for an explicit request too. Without ffmpeg the spawn
    // reports that, and Backend::Auto then takes the native encoder.
    if codec == Codec::HevcAlpha {
        return match ffmpeg_encoders() {
            Some(listed) if !listed.contains("hevc_videotoolbox") => Err(MediaError::invalid_config(
                "this ffmpeg has no hevc_videotoolbox encoder, which HEVC with alpha needs; use a newer ffmpeg or --encoder native",
            )),
            _ => Ok(hardware),
        };
    }
    if requested != Hardware::Auto || hardware != Hardware::VideoToolbox {
        return Ok(hardware);
    }
    Ok(choose_auto_hardware(videotoolbox_encoder(codec), ffmpeg_encoders()))
}

fn videotoolbox_encoder(codec: Codec) -> Option<&'static str> {
    match codec {
        Codec::H264 => Some("h264_videotoolbox"),
        Codec::Hevc | Codec::HevcAlpha => Some("hevc_videotoolbox"),
        Codec::ProRes422 | Codec::ProRes4444 | Codec::Vp9 | Codec::Gif => None,
    }
}

fn choose_auto_hardware(encoder: Option<&str>, listed: Option<&HashSet<String>>) -> Hardware {
    match (encoder, listed) {
        (Some(name), Some(encoders)) if encoders.contains(name) => Hardware::VideoToolbox,
        _ => Hardware::Software,
    }
}

/// The ffmpeg child, shared so that another thread can kill it. The lock is held only for `try_wait`
/// and `kill`, never across a write or a blocking wait.
#[derive(Clone, Debug)]
pub struct FfmpegProcess(Arc<Mutex<Child>>);

impl FfmpegProcess {
    /// Wraps a running child. The GStreamer encoder shares this process type.
    pub(crate) fn new(child: Child) -> Self {
        Self(Arc::new(Mutex::new(child)))
    }

    fn lock(&self) -> MutexGuard<'_, Child> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The exit status once the process has ended, without waiting or killing it.
    #[cfg(target_os = "linux")]
    pub(crate) fn try_status(&self) -> std::io::Result<Option<ExitStatus>> {
        self.lock().try_wait()
    }

    /// Kills ffmpeg if it is still running. Safe from any thread, at any time.
    pub fn kill(&self) {
        let _ = self.lock().kill();
    }

    /// Waits for ffmpeg to exit and kills it once `limit` has passed. It polls `try_wait`, so the
    /// lock is free for `kill` while the wait runs.
    pub(crate) fn wait(&self, limit: Option<Duration>) -> std::io::Result<ExitStatus> {
        let deadline = limit.map(|limit| Instant::now() + limit);
        loop {
            let status = self.lock().try_wait()?;
            if let Some(status) = status {
                return Ok(status);
            }
            if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                self.kill();
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

/// A running ffmpeg process fed straight RGBA frames on stdin.
pub struct FfmpegEncoder {
    config: EncoderConfig,
    process: FfmpegProcess,
    /// Kept outside the process lock, so a blocked write never holds it.
    stdin: Option<ChildStdin>,
    stderr: Option<JoinHandle<String>>,
    frames_written: u64,
    finished: bool,
}

/// What a finished encode produced.
#[derive(Clone, Debug, PartialEq)]
pub struct EncodeSummary {
    pub output: PathBuf,
    pub frames: u64,
    pub duration_s: f64,
    pub bytes: u64,
}

impl FfmpegEncoder {
    pub fn spawn(config: EncoderConfig) -> Result<Self, MediaError> {
        let args = config.arguments()?;
        let binary = ffmpeg_binary();
        let mut command = Command::new(&binary);
        command.args(&args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
        // A terminal Ctrl-C must reach nsh-motion only: ffmpeg is stopped by closing its stdin.
        #[cfg(unix)]
        command.process_group(0);
        #[cfg(windows)]
        command.creation_flags(CREATE_NEW_PROCESS_GROUP);
        let mut child = command.spawn().map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                if config.codec == Codec::Gif {
                    MediaError::gif_needs_ffmpeg(&binary)
                } else {
                    MediaError::ffmpeg_not_found(&binary)
                }
            } else {
                MediaError::io(format!("spawn {binary}"), error)
            }
        })?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| MediaError::io("ffmpeg stdin", std::io::Error::other("stdin was not piped")))?;
        let stderr_pipe = child
            .stderr
            .take()
            .ok_or_else(|| MediaError::io("ffmpeg stderr", std::io::Error::other("stderr was not piped")))?;
        let process = FfmpegProcess::new(child);
        let stderr =
            match thread::Builder::new().name("nsh-media-ffmpeg-stderr".into()).spawn(move || read_stderr(stderr_pipe))
            {
                Ok(handle) => handle,
                Err(error) => {
                    process.kill();
                    let _ = process.wait(None);
                    return Err(MediaError::io("spawn the ffmpeg stderr thread", error));
                }
            };
        Ok(Self { config, process, stdin: Some(stdin), stderr: Some(stderr), frames_written: 0, finished: false })
    }

    pub fn config(&self) -> &EncoderConfig {
        &self.config
    }

    /// The child's kill handle, for another thread to stop ffmpeg when the stream stalls.
    pub fn process(&self) -> FfmpegProcess {
        self.process.clone()
    }

    /// Writes one frame. Blocks while ffmpeg's pipe is full.
    pub fn write_frame(&mut self, frame: &Frame) -> Result<(), MediaError> {
        if self.frames_written >= self.config.frames {
            return Err(MediaError::Writer(format!(
                "frame {} exceeds the configured {} frames",
                self.frames_written, self.config.frames
            )));
        }
        if frame.size() != self.config.size {
            return Err(MediaError::invalid_frame(format!("frame is {}, expected {}", frame.size(), self.config.size)));
        }
        let Some(stdin) = self.stdin.as_mut() else {
            return Err(MediaError::Writer("the encoder is already finishing".into()));
        };
        match stdin.write_all(frame.data()) {
            Ok(()) => {
                self.frames_written += 1;
                Ok(())
            }
            Err(error) => Err(self.stop_after(error)),
        }
    }

    /// Closes stdin, waits for ffmpeg and checks the frame count and exit status.
    pub fn finish(mut self) -> Result<EncodeSummary, MediaError> {
        drop(self.stdin.take());
        let status = self.process.wait(None).map_err(|error| MediaError::io("wait for ffmpeg", error))?;
        // Joined after the wait: the reader ends when ffmpeg closes its stderr.
        let stderr = self.take_stderr();
        self.finished = true;
        if !status.success() {
            return Err(MediaError::FfmpegFailed { status: status.to_string(), stderr_tail: stderr_tail(&stderr) });
        }
        if self.frames_written != self.config.frames {
            return Err(MediaError::Writer(format!(
                "the encoder received {} of {} frames",
                self.frames_written, self.config.frames
            )));
        }
        let bytes = std::fs::metadata(&self.config.output)
            .map_err(|error| MediaError::io(format!("stat {}", self.config.output.display()), error))?
            .len();
        Ok(EncodeSummary {
            output: self.config.output.clone(),
            frames: self.frames_written,
            duration_s: self.config.duration_s(),
            bytes,
        })
    }

    /// Reports a failed write: ffmpeg's exit status and stderr name the cause when it died.
    fn stop_after(&mut self, error: std::io::Error) -> MediaError {
        self.finished = true;
        drop(self.stdin.take());
        let status = self.process.wait(None);
        let stderr = self.take_stderr();
        match status {
            Ok(status) if !status.success() => {
                MediaError::FfmpegFailed { status: status.to_string(), stderr_tail: stderr_tail(&stderr) }
            }
            _ => MediaError::io("write to ffmpeg's stdin", error),
        }
    }

    fn take_stderr(&mut self) -> String {
        self.stderr.take().and_then(|handle| handle.join().ok()).unwrap_or_default()
    }
}

impl Drop for FfmpegEncoder {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        drop(self.stdin.take());
        self.process.kill();
        let _ = self.process.wait(None);
        if let Some(handle) = self.stderr.take() {
            let _ = handle.join();
        }
    }
}

/// ffmpeg messages can contain non-UTF-8 bytes (typically in paths); a lossy read keeps them.
pub(crate) fn read_stderr(mut pipe: impl Read) -> String {
    let mut bytes = Vec::new();
    let _ = pipe.read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(windows)]
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

fn flag(args: &mut Vec<OsString>, name: &str) {
    args.push(OsString::from(name));
}

fn pair(args: &mut Vec<OsString>, name: &str, value: impl Into<OsString>) {
    args.push(OsString::from(name));
    args.push(value.into());
}

fn seconds(value: f64) -> String {
    format!("{value:.6}")
}

const GIF_SHARED_PALETTE: &str =
    "split[a][b];[a]palettegen[p];[b][p]paletteuse=dither=bayer:bayer_scale=3:diff_mode=rectangle";
const GIF_PALETTE_PER_FRAME: &str =
    "split[a][b];[a]palettegen=stats_mode=single[p];[b][p]paletteuse=new=1:dither=bayer:bayer_scale=3";
const GIF_BUFFER_LIMIT_BYTES: u64 = 1 << 30;

// why: ffmpeg holds every RGBA frame in memory until a shared palette is ready, but that file is far smaller.
fn gif_palette_graph(size: FrameSize, frames: u64) -> &'static str {
    let buffered = size.rgba_len() as u64 * frames;
    if buffered <= GIF_BUFFER_LIMIT_BYTES { GIF_SHARED_PALETTE } else { GIF_PALETTE_PER_FRAME }
}

/// The filter chain from straight RGBA to the encoder's YUV. HEVC with alpha premultiplies first, as Apple's alpha
/// layer holds premultiplied colour.
fn video_filter(codec: Codec, pix_fmt: PixelFormat) -> String {
    let chain = format!(
        "scale=out_color_matrix=bt709:out_range=tv,format={},setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv",
        pix_fmt.as_str()
    );
    if codec == Codec::HevcAlpha {
        return format!("premultiply=inplace=1,{chain}");
    }
    chain
}

/// The filter chains that mix `audio`. Its inputs are numbered from `first_input`: 1 after the video pipe.
fn audio_graph(audio: &[AudioInput], first_input: usize) -> (String, String) {
    let mut chains = Vec::with_capacity(audio.len() + 1);
    for (index, input) in audio.iter().enumerate() {
        let mut chain = format!("[{}:a]atrim=start={}", first_input + index, seconds(input.trim_start_s));
        if let Some(end) = input.trim_end_s {
            chain.push_str(&format!(":end={}", seconds(end)));
        }
        chain.push_str(",asetpts=PTS-STARTPTS");
        if input.looped {
            chain.push_str(&loop_filters(input));
        }
        chain.push_str(",aformat=sample_rates=48000:channel_layouts=stereo");
        if input.envelope.is_empty() {
            chain.push_str(&format!(",volume={}", seconds(input.volume)));
        } else {
            chain.push_str(&format!(
                ",asetnsamples=n=256:p=0,volume='{}':eval=frame",
                gain_expression(&input.envelope, input.volume)
            ));
        }
        chain.push_str(&format!(",adelay={}:all=1[a{index}]", (input.start_s * 1000.0).round() as u64));
        chains.push(chain);
    }
    let inputs: String = (0..audio.len()).map(|index| format!("[a{index}]")).collect();
    chains.push(format!("{inputs}amix=inputs={}:normalize=0:dropout_transition=0[aout]", audio.len()));
    (chains.join(";"), "aout".to_string())
}

fn loop_filters(input: &AudioInput) -> String {
    let mut filters = String::from(",aformat=sample_rates=48000,aloop=loop=-1:size=2147483647,asetpts=N/SR/TB");
    let offset = input.loop_offset_s;
    match (offset > 0.0, input.loop_length_s) {
        (false, Some(length)) => filters.push_str(&format!(",atrim=end={}", seconds(length))),
        (false, None) => {}
        (true, Some(length)) => filters.push_str(&format!(
            ",atrim=start={}:end={},asetpts=PTS-STARTPTS",
            seconds(offset),
            seconds(offset + length)
        )),
        (true, None) => filters.push_str(&format!(",atrim=start={},asetpts=PTS-STARTPTS", seconds(offset))),
    }
    filters
}

fn gain_expression(points: &[(f64, f64)], volume: f64) -> String {
    let mut terms: Vec<String> = points
        .windows(2)
        .map(|pair| {
            let ((start, from), (end, to)) = (pair[0], pair[1]);
            let (from, to) = (from * volume, to * volume);
            format!(
                "gte(t,{})*lt(t,{})*({from:.6}+({:.6})*(t-{})/({}))",
                seconds(start),
                seconds(end),
                to - from,
                seconds(start),
                seconds(end - start)
            )
        })
        .collect();
    if let Some(&(time, gain)) = points.last() {
        terms.push(format!("gte(t,{})*{:.6}", seconds(time), gain * volume));
    }
    terms.chunks(16).map(|group| format!("({})", group.join("+"))).collect::<Vec<_>>().join("+")
}

/// Mixes `audio` into an AAC file at `output` (an `.m4a`), `duration_s` long. The caller checks the clips exist first.
/// ffmpeg is killed and reaped when `cancelled` returns true; the caller removes the partial file.
pub fn encode_audio(
    output: impl AsRef<Path>,
    audio: &[AudioInput],
    duration_s: f64,
    cancelled: impl Fn() -> bool,
) -> Result<(), MediaError> {
    let binary = ffmpeg_binary();
    let args = audio_only_arguments(output.as_ref(), audio, duration_s);
    let mut command = Command::new(&binary);
    command.args(&args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    // As the encoder does: a terminal Ctrl-C reaches the caller, not ffmpeg.
    #[cfg(unix)]
    command.process_group(0);
    #[cfg(windows)]
    command.creation_flags(CREATE_NEW_PROCESS_GROUP);
    let mut child = command.spawn().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            MediaError::ffmpeg_not_found(&binary)
        } else {
            MediaError::io(format!("spawn {binary}"), error)
        }
    })?;
    let stderr_pipe = child
        .stderr
        .take()
        .ok_or_else(|| MediaError::io("ffmpeg stderr", std::io::Error::other("stderr was not piped")))?;
    let stderr = thread::Builder::new()
        .name("nsh-media-ffmpeg-audio".into())
        .spawn(move || read_stderr(stderr_pipe))
        .map_err(|error| MediaError::io("spawn the ffmpeg stderr thread", error))?;
    let process = FfmpegProcess::new(child);
    let status = loop {
        if cancelled() {
            process.kill();
            let _ = process.wait(None);
            let _ = stderr.join();
            return Err(MediaError::FfmpegFailed { status: "cancelled".into(), stderr_tail: String::new() });
        }
        let polled = process.lock().try_wait().map_err(|error| MediaError::io("wait for ffmpeg", error))?;
        if let Some(status) = polled {
            break status;
        }
        thread::sleep(Duration::from_millis(20));
    };
    let stderr = stderr.join().unwrap_or_default();
    if status.success() {
        return Ok(());
    }
    Err(MediaError::FfmpegFailed { status: status.to_string(), stderr_tail: stderr_tail(&stderr) })
}

/// The ffmpeg arguments of `encode_audio`: the clips mixed as `audio_graph` mixes them, no video, AAC, `duration_s` long.
fn audio_only_arguments(output: &Path, audio: &[AudioInput], duration_s: f64) -> Vec<OsString> {
    let mut args = Vec::new();
    for name in ["-hide_banner", "-loglevel", "error", "-y"] {
        flag(&mut args, name);
    }
    for input in audio {
        pair(&mut args, "-i", input.path.as_os_str());
    }
    let (graph, label) = audio_graph(audio, 0);
    pair(&mut args, "-filter_complex", graph);
    pair(&mut args, "-map", format!("[{label}]"));
    flag(&mut args, "-vn");
    pair(&mut args, "-c:a", Container::Mp4.audio_codec());
    pair(&mut args, "-b:a", Container::Mp4.audio_bitrate());
    pair(&mut args, "-t", seconds(duration_s));
    pair(&mut args, "-movflags", "+faststart");
    args.push(output.as_os_str().to_owned());
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    const H264_FILTER: &str = "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv";

    fn config(codec: Codec, output: &str) -> EncoderConfig {
        let mut config = EncoderConfig::new(output, FrameSize::new(320, 240), Fps::new(30, 1), 30, codec);
        config.hardware = Hardware::Software;
        config
    }

    fn args(config: &EncoderConfig) -> Vec<String> {
        config.arguments().unwrap().into_iter().map(|arg| arg.to_string_lossy().into_owned()).collect()
    }

    fn has_pair(args: &[String], flag: &str, value: &str) -> bool {
        args.windows(2).any(|pair| pair[0] == flag && pair[1] == value)
    }

    fn value_of<'a>(args: &'a [String], flag: &str) -> &'a str {
        &args[args.iter().position(|arg| arg == flag).unwrap_or_else(|| panic!("{flag} missing")) + 1]
    }

    #[test]
    fn h264_software_mp4() {
        let args = args(&config(Codec::H264, "out.mp4"));
        assert!(has_pair(&args, "-c:v", "libx264"));
        assert!(has_pair(&args, "-preset", "veryfast"));
        assert!(has_pair(&args, "-crf", "18"));
        assert_eq!(value_of(&args, "-vf"), H264_FILTER);
        assert!(has_pair(&args, "-s", "320x240"));
        assert!(has_pair(&args, "-r", "30/1"));
        assert!(has_pair(&args, "-colorspace", "bt709"));
        assert!(has_pair(&args, "-color_primaries", "bt709"));
        assert!(has_pair(&args, "-color_trc", "bt709"));
        assert!(has_pair(&args, "-color_range", "tv"));
        assert!(has_pair(&args, "-movflags", "+faststart"));
        assert!(args.contains(&"-an".to_string()));
        assert!(has_pair(&args, "-pix_fmt", "rgba"));
        assert_eq!(args.last().unwrap(), "out.mp4");
    }

    #[test]
    fn hevc_software_mp4_tags_hvc1() {
        let args = args(&config(Codec::Hevc, "out.mp4"));
        assert!(has_pair(&args, "-c:v", "libx265"));
        assert!(has_pair(&args, "-crf", "18"));
        assert!(has_pair(&args, "-tag:v", "hvc1"));
    }

    #[test]
    fn prores_422_mov() {
        let args = args(&config(Codec::ProRes422, "out.mov"));
        assert!(has_pair(&args, "-c:v", "prores_ks"));
        assert!(has_pair(&args, "-profile:v", "3"));
        assert!(has_pair(&args, "-pix_fmt", "yuv422p10le"));
        assert!(has_pair(&args, "-movflags", "+faststart"));
        assert!(!args.contains(&"-crf".to_string()));
    }

    #[test]
    fn prores_4444_keeps_alpha() {
        let args = args(&config(Codec::ProRes4444, "out.mov"));
        assert!(has_pair(&args, "-profile:v", "4"));
        assert!(has_pair(&args, "-pix_fmt", "yuva444p10le"));
    }

    #[test]
    fn vp9_webm() {
        let args = args(&config(Codec::Vp9, "out.webm"));
        assert!(has_pair(&args, "-c:v", "libvpx-vp9"));
        assert!(has_pair(&args, "-row-mt", "1"));
        assert!(has_pair(&args, "-crf", "32"));
        assert!(has_pair(&args, "-b:v", "0"));
        assert!(!args.contains(&"-movflags".to_string()));
    }

    #[test]
    fn gif_loops_forever_with_a_palette_made_from_the_whole_file() {
        let args = args(&config(Codec::Gif, "out.gif"));
        assert_eq!(
            args,
            [
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
                "-s",
                "320x240",
                "-r",
                "30/1",
                "-i",
                "pipe:0",
                "-an",
                "-filter_complex",
                "split[a][b];[a]palettegen[p];[b][p]paletteuse=dither=bayer:bayer_scale=3:diff_mode=rectangle",
                "-c:v",
                "gif",
                "-loop",
                "0",
                "out.gif",
            ]
        );
    }

    #[test]
    fn a_gif_too_long_to_hold_in_memory_gets_a_palette_per_frame() {
        let full_hd = FrameSize::new(1920, 1080);
        assert_eq!(gif_palette_graph(full_hd, 129), GIF_SHARED_PALETTE);
        assert_eq!(gif_palette_graph(full_hd, 130), GIF_PALETTE_PER_FRAME);
    }

    #[test]
    fn gif_accepts_odd_sizes() {
        let mut config = config(Codec::Gif, "out.gif");
        config.size = FrameSize::new(319, 239);
        config.validate().unwrap();
    }

    #[test]
    fn gif_above_50_fps_is_rejected() {
        let mut config = config(Codec::Gif, "out.gif");
        config.fps = Fps::new(60, 1);
        let error = config.validate().unwrap_err();
        assert!(error.to_string().contains("pass --fps 50 or lower"), "{error}");
        assert!(error.to_string().contains("the video's length changes"), "{error}");
        config.fps = Fps::new(50, 1);
        config.validate().unwrap();
    }

    #[test]
    fn gif_pairs_only_with_the_gif_container() {
        assert!(config(Codec::Gif, "out.mp4").validate().is_err());
        assert!(config(Codec::H264, "out.gif").validate().is_err());
        config(Codec::Gif, "out.gif").validate().unwrap();
        assert_eq!(Container::from_path("a.GIF").unwrap(), Container::Gif);
    }

    #[test]
    fn gif_refuses_sound_a_pixel_format_and_videotoolbox() {
        let mut with_sound = config(Codec::Gif, "out.gif");
        with_sound.audio = vec![AudioInput::new("a.wav")];
        let error = with_sound.validate().unwrap_err();
        assert!(error.to_string().contains("GIF has no sound"), "{error}");
        let mut with_pix_fmt = config(Codec::Gif, "out.gif");
        with_pix_fmt.pix_fmt = Some(PixelFormat::Yuv420p);
        let error = with_pix_fmt.validate().unwrap_err();
        assert!(error.to_string().contains("pix_fmt"), "{error}");
        let mut toolbox = config(Codec::Gif, "out.gif");
        toolbox.hardware = Hardware::VideoToolbox;
        assert!(toolbox.validate().is_err());
    }

    #[test]
    fn vp9_alpha_uses_yuva420p() {
        let mut config = config(Codec::Vp9, "out.webm");
        config.pix_fmt = Some(PixelFormat::Yuva420p);
        let args = args(&config);
        assert!(has_pair(&args, "-pix_fmt", "yuva420p"));
        assert!(
            value_of(&args, "-vf")
                .contains("format=yuva420p,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv")
        );
    }

    #[test]
    fn videotoolbox_uses_bitrate() {
        if !cfg!(target_os = "macos") {
            return;
        }
        let mut config = config(Codec::H264, "out.mp4");
        config.hardware = Hardware::VideoToolbox;
        let args = args(&config);
        assert!(has_pair(&args, "-c:v", "h264_videotoolbox"));
        assert!(has_pair(&args, "-b:v", "12000000"));
        assert!(!args.contains(&"-crf".to_string()));
    }

    #[test]
    fn videotoolbox_runs_on_non_macos_are_rejected() {
        if cfg!(target_os = "macos") {
            return;
        }
        let mut config = config(Codec::H264, "out.mp4");
        config.hardware = Hardware::VideoToolbox;
        assert!(config.validate().is_err());
    }

    #[test]
    fn bitrate_wins_over_crf() {
        let mut config = config(Codec::H264, "out.mp4");
        config.bitrate = Some(8_000_000);
        let args = args(&config);
        assert!(has_pair(&args, "-b:v", "8000000"));
        assert!(!args.contains(&"-crf".to_string()));
    }

    #[test]
    fn audio_only_mix_is_aac_without_video() {
        let mut clip = AudioInput::new("tone.wav");
        clip.start_s = 0.25;
        let args: Vec<String> = audio_only_arguments(Path::new("out.m4a"), &[clip], 2.0)
            .into_iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(args.iter().any(|arg| arg == "-vn"));
        assert!(has_pair(&args, "-i", "tone.wav"));
        assert!(has_pair(&args, "-map", "[aout]"));
        assert!(has_pair(&args, "-c:a", "aac"));
        assert!(has_pair(&args, "-t", "2.000000"));
        assert_eq!(args.last().map(String::as_str), Some("out.m4a"));
    }

    #[test]
    fn audio_inputs_are_trimmed_delayed_and_mixed() {
        let mut config = config(Codec::H264, "out.mp4");
        let mut first = AudioInput::new("/tmp/a.wav");
        first.start_s = 0.5;
        first.trim_start_s = 0.25;
        first.trim_end_s = Some(1.5);
        first.volume = 0.8;
        config.audio = vec![first, AudioInput::new("/tmp/b.wav")];
        let args = args(&config);
        assert!(has_pair(&args, "-c:a", "aac"));
        assert!(has_pair(&args, "-b:a", "192k"));
        assert!(has_pair(&args, "-t", "1.000000"));
        assert!(has_pair(&args, "-map", "0:v:0"));
        assert!(has_pair(&args, "-map", "[aout]"));
        assert!(has_pair(&args, "-i", "/tmp/a.wav"));
        assert!(has_pair(&args, "-i", "/tmp/b.wav"));
        let graph = value_of(&args, "-filter_complex");
        assert!(graph.contains("[1:a]atrim=start=0.250000:end=1.500000"));
        assert!(graph.contains(",volume=0.800000,adelay=500:all=1[a0]"));
        assert!(graph.contains("[2:a]atrim=start=0.000000"));
        assert!(graph.contains("amix=inputs=2:normalize=0:dropout_transition=0[aout]"));
    }

    #[test]
    fn webm_audio_uses_opus() {
        let mut config = config(Codec::Vp9, "out.webm");
        config.audio = vec![AudioInput::new("/tmp/a.wav")];
        let args = args(&config);
        assert!(has_pair(&args, "-c:a", "libopus"));
        assert!(has_pair(&args, "-b:a", "160k"));
    }

    #[test]
    fn rejects_codec_container_mismatch() {
        assert!(config(Codec::Vp9, "out.mp4").validate().is_err());
        assert!(config(Codec::ProRes422, "out.mp4").validate().is_err());
        assert!(config(Codec::H264, "out.webm").validate().is_err());
        assert!(config(Codec::H264, "out.avi").validate().is_err());
        assert!(config(Codec::H264, "out").validate().is_err());
    }

    #[test]
    fn rejects_odd_dimensions_for_subsampled_formats() {
        let mut config = config(Codec::H264, "out.mp4");
        config.size = FrameSize::new(319, 239);
        assert!(config.validate().is_err());
    }

    #[test]
    fn rejects_negative_audio_values() {
        let mut config = config(Codec::H264, "out.mp4");
        let mut audio = AudioInput::new("a.wav");
        audio.volume = -1.0;
        config.audio = vec![audio];
        assert!(config.validate().is_err());
    }

    #[test]
    fn rejects_envelopes_and_loop_values_the_filters_cannot_play() {
        let with = |edit: fn(&mut AudioInput)| {
            let mut config = config(Codec::H264, "out.mp4");
            let mut audio = AudioInput::new("a.wav");
            edit(&mut audio);
            config.audio = vec![audio];
            config.validate()
        };
        assert!(with(|audio| audio.envelope = vec![(0.5, 1.0)]).is_err(), "an envelope starts at time 0");
        assert!(with(|audio| audio.envelope = vec![(0.0, 1.0), (0.0, 0.5)]).is_err(), "times increase");
        assert!(with(|audio| audio.envelope = vec![(0.0, f64::NAN)]).is_err(), "gains are finite");
        assert!(with(|audio| audio.envelope = vec![(0.0, -0.5)]).is_err(), "gains are not negative");
        assert!(with(|audio| audio.envelope = (0..65).map(|i| (f64::from(i), 0.5)).collect()).is_err(), "at most 64");
        assert!(with(|audio| audio.loop_offset_s = -1.0).is_err(), "an offset is not negative");
        assert!(with(|audio| audio.loop_length_s = Some(f64::INFINITY)).is_err(), "a loop length is finite");
        assert!(with(|audio| audio.envelope = vec![(0.0, 0.0), (1.0, 1.5)]).is_ok());
    }

    #[test]
    fn a_fade_is_one_flat_sum_of_segments() {
        let mut config = config(Codec::H264, "out.mp4");
        let mut fade = AudioInput::new("/tmp/a.wav");
        fade.envelope = vec![(0.0, 0.0), (1.0, 1.0)];
        config.audio = vec![fade];
        let args = args(&config);
        let graph = value_of(&args, "-filter_complex");
        assert_eq!(
            graph,
            "[1:a]atrim=start=0.000000,asetpts=PTS-STARTPTS,aformat=sample_rates=48000:channel_layouts=stereo,\
             asetnsamples=n=256:p=0,volume='(gte(t,0.000000)*lt(t,1.000000)*(0.000000+(1.000000)*(t-0.000000)/(1.000000))\
             +gte(t,1.000000)*1.000000)':eval=frame,adelay=0:all=1[a0];[a0]amix=inputs=1:normalize=0:dropout_transition=0[aout]"
        );
    }

    #[test]
    fn a_loop_repeats_its_trim_for_the_length_of_the_clip() {
        let mut config = config(Codec::H264, "out.mp4");
        let mut click = AudioInput::new("/tmp/a.wav");
        click.trim_start_s = 0.25;
        click.trim_end_s = Some(0.5);
        click.looped = true;
        click.loop_length_s = Some(2.0);
        config.audio = vec![click];
        let args = args(&config);
        assert_eq!(
            value_of(&args, "-filter_complex"),
            "[1:a]atrim=start=0.250000:end=0.500000,asetpts=PTS-STARTPTS,aformat=sample_rates=48000,\
             aloop=loop=-1:size=2147483647,asetpts=N/SR/TB,atrim=end=2.000000,aformat=sample_rates=48000:channel_layouts=stereo,\
             volume=1.000000,adelay=0:all=1[a0];[a0]amix=inputs=1:normalize=0:dropout_transition=0[aout]"
        );
    }

    #[test]
    fn a_loop_that_starts_mid_loop_skips_its_offset_after_the_repeat() {
        let mut clip = AudioInput::new("/tmp/a.wav");
        clip.trim_start_s = 0.25;
        clip.looped = true;
        clip.loop_offset_s = 0.1;
        let (graph, _) = audio_graph(&[clip], 1);
        assert_eq!(
            graph,
            "[1:a]atrim=start=0.250000,asetpts=PTS-STARTPTS,aformat=sample_rates=48000,\
             aloop=loop=-1:size=2147483647,asetpts=N/SR/TB,atrim=start=0.100000,asetpts=PTS-STARTPTS,\
             aformat=sample_rates=48000:channel_layouts=stereo,volume=1.000000,adelay=0:all=1[a0];\
             [a0]amix=inputs=1:normalize=0:dropout_transition=0[aout]"
        );
    }

    #[test]
    fn a_loop_with_an_envelope_and_an_offset_keeps_the_envelope_on_the_clip_time() {
        let mut clip = AudioInput::new("/tmp/a.wav");
        clip.looped = true;
        clip.loop_length_s = Some(1.0);
        clip.loop_offset_s = 0.5;
        clip.envelope = vec![(0.0, 1.0), (1.0, 0.0)];
        let (graph, _) = audio_graph(&[clip], 1);
        assert_eq!(
            graph,
            "[1:a]atrim=start=0.000000,asetpts=PTS-STARTPTS,aformat=sample_rates=48000,\
             aloop=loop=-1:size=2147483647,asetpts=N/SR/TB,atrim=start=0.500000:end=1.500000,asetpts=PTS-STARTPTS,\
             aformat=sample_rates=48000:channel_layouts=stereo,asetnsamples=n=256:p=0,\
             volume='(gte(t,0.000000)*lt(t,1.000000)*(1.000000+(-1.000000)*(t-0.000000)/(1.000000))\
             +gte(t,1.000000)*0.000000)':eval=frame,adelay=0:all=1[a0];[a0]amix=inputs=1:normalize=0:dropout_transition=0[aout]"
        );
    }

    #[test]
    fn a_64_point_envelope_is_a_sum_of_groups_of_16_terms() {
        let mut clip = AudioInput::new("/tmp/a.wav");
        clip.envelope = (0..64).map(|index| (f64::from(index) * 0.1, f64::from(index) / 63.0)).collect();
        let (graph, _) = audio_graph(&[clip], 1);
        let start = graph.find("volume='").expect("a volume expression") + "volume='".len();
        let expression = &graph[start..];
        let expression = &expression[..expression.find("':eval=frame").expect("the end of the expression")];
        let groups: Vec<&str> = expression.split(")+(").collect();
        assert_eq!(groups.len(), 4, "{expression}");
        assert!(expression.starts_with('(') && expression.ends_with(')'), "{expression}");
        for group in groups {
            assert_eq!(group.matches("gte(").count(), 16, "{group}");
        }
    }

    #[test]
    fn container_infers_from_extension() {
        assert_eq!(Container::from_path("a.mp4").unwrap(), Container::Mp4);
        assert_eq!(Container::from_path("a.MOV").unwrap(), Container::Mov);
        assert_eq!(Container::from_path("a.webm").unwrap(), Container::WebM);
    }

    #[test]
    fn prores_422_needs_only_an_even_width() {
        let mut config = config(Codec::ProRes422, "out.mov");
        config.size = FrameSize::new(320, 241);
        config.validate().unwrap();
        config.size = FrameSize::new(319, 240);
        let error = config.validate().unwrap_err();
        assert_eq!(error.code(), crate::code::INVALID_CONFIG);
        assert!(error.to_string().contains("yuv422p10le (4:2:2) needs an even width"), "{error}");
    }

    #[test]
    fn yuv420_needs_even_width_and_height() {
        let mut config = config(Codec::H264, "out.mp4");
        config.size = FrameSize::new(320, 241);
        let error = config.validate().unwrap_err();
        assert!(error.to_string().contains("yuv420p (4:2:0) needs even width and height"), "{error}");
        config.size = FrameSize::new(319, 240);
        assert!(config.validate().is_err());
    }

    #[test]
    fn parses_the_encoder_listing() {
        let listing = b"Encoders:\n V..... = Video\n A..... = Audio\n S..... = Subtitle\n ------\n \
                        V....D libx264             libx264 H.264 (codec h264)\n \
                        V....D h264_videotoolbox   VideoToolbox H.264 Encoder (codec h264)\n \
                        VF...D prores              Apple ProRes\n";
        let encoders = parse_encoders(listing);
        assert!(encoders.contains("libx264"));
        assert!(encoders.contains("h264_videotoolbox"));
        assert!(encoders.contains("prores"));
        assert!(!encoders.contains("="));
        assert!(!encoders.contains("------"));
    }

    #[test]
    fn hevc_alpha_software_is_refused_everywhere() {
        let mut config = EncoderConfig::new("out.mov", FrameSize::new(320, 240), Fps::new(30, 1), 30, Codec::HevcAlpha);
        config.hardware = Hardware::Software;
        let error = config.arguments().unwrap_err();
        assert!(error.to_string().contains("HEVC with alpha needs"), "{error}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn hevc_alpha_premultiplies_before_the_yuv_conversion() {
        let mut config = EncoderConfig::new("out.mov", FrameSize::new(320, 240), Fps::new(30, 1), 30, Codec::HevcAlpha);
        config.hardware = Hardware::VideoToolbox;
        let args = args(&config);
        assert!(has_pair(&args, "-c:v", "hevc_videotoolbox"));
        assert!(has_pair(&args, "-alpha_quality", "1"));
        assert!(has_pair(&args, "-b:v", "12000000"));
        assert!(has_pair(&args, "-tag:v", "hvc1"));
        assert!(has_pair(&args, "-pix_fmt", "ayuv"));
        assert!(!args.contains(&"-crf".to_string()));
        assert_eq!(
            value_of(&args, "-vf"),
            "premultiply=inplace=1,scale=out_color_matrix=bt709:out_range=tv,format=ayuv,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn hevc_alpha_needs_even_width_and_height() {
        let mut config = EncoderConfig::new("out.mov", FrameSize::new(319, 240), Fps::new(30, 1), 30, Codec::HevcAlpha);
        config.hardware = Hardware::VideoToolbox;
        let error = config.validate().unwrap_err();
        assert!(error.to_string().contains("HEVC with alpha needs an even width and height, got 319x240"), "{error}");
    }

    #[test]
    fn auto_hardware_needs_the_encoder_in_the_listing() {
        let mut encoders = HashSet::from(["libx264".to_string()]);
        assert_eq!(choose_auto_hardware(Some("h264_videotoolbox"), Some(&encoders)), Hardware::Software);
        encoders.insert("h264_videotoolbox".to_string());
        assert_eq!(choose_auto_hardware(Some("h264_videotoolbox"), Some(&encoders)), Hardware::VideoToolbox);
        assert_eq!(choose_auto_hardware(None, Some(&encoders)), Hardware::Software);
        assert_eq!(choose_auto_hardware(Some("h264_videotoolbox"), None), Hardware::Software);
    }

    #[cfg(unix)]
    #[test]
    fn a_child_past_its_limit_is_killed() {
        let child = Command::new("sleep").arg("30").spawn().unwrap();
        let started = Instant::now();
        let status = FfmpegProcess::new(child).wait(Some(Duration::from_millis(50))).unwrap();
        assert!(!status.success());
        assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
    }

    #[cfg(windows)]
    #[test]
    fn a_child_past_its_limit_is_killed() {
        let child = Command::new("cmd").args(["/C", "ping -n 30 127.0.0.1 > nul"]).spawn().unwrap();
        let started = Instant::now();
        let status = FfmpegProcess::new(child).wait(Some(Duration::from_millis(50))).unwrap();
        assert!(!status.success());
        assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
    }

    #[test]
    fn stderr_keeps_the_message_after_invalid_utf8() {
        let text = read_stderr(&b"bad \xff path\nboom"[..]);
        assert!(text.contains("bad \u{fffd} path"), "{text:?}");
        assert!(text.contains("boom"), "{text:?}");
    }
}
