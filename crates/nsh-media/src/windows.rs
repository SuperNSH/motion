//! The native Windows encoder: Media Foundation's sink writer, with H.264 or HEVC video and AAC audio in an MP4.
//! Frames are converted to NV12 (BT.709, limited range) in `yuv.rs`, and the audio comes from `mix.rs`.
//!
//! COM and Media Foundation start on the writer thread, with the first frame, and shut down when the encoder is
//! dropped there. `spawn` creates no Media Foundation object, so the encoder moves to that thread empty.

use std::{
    iter::once,
    os::windows::ffi::OsStrExt,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use windows::{
    Win32::{
        Media::MediaFoundation::{
            IMFAttributes, IMFByteStream, IMFMediaType, IMFSample, IMFSinkWriter, MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
            MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS,
            MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
            MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_MPEG2_PROFILE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE,
            MF_MT_TRANSFER_FUNCTION, MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_VIDEO_PRIMARIES, MF_MT_YUV_MATRIX,
            MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SINK_WRITER_DISABLE_THROTTLING, MF_VERSION, MFAudioFormat_AAC,
            MFAudioFormat_PCM, MFCreateAttributes, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
            MFCreateSinkWriterFromURL, MFMediaType_Audio, MFMediaType_Video, MFNominalRange_16_235, MFSTARTUP_FULL,
            MFShutdown, MFStartup, MFVideoFormat_H264, MFVideoFormat_HEVC, MFVideoFormat_NV12,
            MFVideoInterlace_Progressive, MFVideoPrimaries_BT709, MFVideoTransFunc_709, MFVideoTransferMatrix_BT709,
        },
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
    },
    core::{GUID, PCWSTR},
};

use crate::{
    Codec, Container, EncodeSummary, EncoderConfig, Fps, Frame, Hardware, MediaError,
    mix::{MIX_RATE, Mixer, to_i16},
    yuv,
};

/// AAC at 192 kbit/s, the rate of the other paths.
const AAC_BYTES_PER_SECOND: u32 = 24_000;
/// The H.264 High profile (eAVEncH264VProfile_High).
const H264_PROFILE_HIGH: u32 = 100;
/// The audio is written this far ahead of each video frame, so that the file's streams stay interleaved.
const AUDIO_LEAD_FRAMES: u64 = MIX_RATE as u64 / 2;

/// A video encode through Media Foundation's sink writer. See the module comment for threads.
pub struct WindowsEncoder {
    config: EncoderConfig,
    cancel: Arc<AtomicBool>,
    /// Created by the first `write_frame`, on the thread that writes the file.
    sink: Option<Sink>,
    frames_written: u64,
    finished: bool,
}

// SAFETY: `spawn` creates no Media Foundation or COM object. The sink is created by the first `write_frame`,
// on the writer thread that owns the encoder from then on, so no COM object crosses a thread.
unsafe impl Send for WindowsEncoder {}

impl WindowsEncoder {
    /// Checks what Media Foundation is not asked for at start-up: the codec, the container and the pixel format.
    pub(crate) fn new(config: EncoderConfig) -> Result<Self, MediaError> {
        config.validate()?;
        if !matches!(config.codec, Codec::H264 | Codec::Hevc) {
            return Err(MediaError::invalid_config(format!(
                "{} is not supported by Media Foundation; use --encoder ffmpeg",
                config.codec
            )));
        }
        if config.container()? != Container::Mp4 {
            return Err(MediaError::invalid_config(
                "Media Foundation writes .mp4 only; use an .mp4 output or --encoder ffmpeg",
            ));
        }
        if config.pix_fmt.is_some_and(|format| format != config.codec.default_pix_fmt()) {
            return Err(MediaError::invalid_config(format!(
                "the native encoder chooses the pixel format for {}; leave pix_fmt unset",
                config.codec
            )));
        }
        Ok(Self { config, cancel: Arc::new(AtomicBool::new(false)), sink: None, frames_written: 0, finished: false })
    }

    pub(crate) fn config(&self) -> &EncoderConfig {
        &self.config
    }

    /// The flag that cancels this encode; set from another thread.
    pub(crate) fn cancel_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel)
    }

    /// Writes one frame. Audio up to half a second past the frame's time is written first.
    pub fn write_frame(&mut self, frame: &Frame) -> Result<(), MediaError> {
        if self.finished {
            return Err(MediaError::Writer("the encoder is already finishing".into()));
        }
        if self.frames_written >= self.config.frames {
            return Err(MediaError::Writer(format!(
                "frame {} exceeds the configured {} frames",
                self.frames_written, self.config.frames
            )));
        }
        if frame.size() != self.config.size {
            return Err(MediaError::invalid_frame(format!("frame is {}, expected {}", frame.size(), self.config.size)));
        }
        if self.cancel.load(Ordering::Acquire) {
            return Err(MediaError::Writer("the encode was cancelled".into()));
        }
        let index = self.frames_written;
        if self.sink.is_none() {
            self.sink = Some(Sink::open(&self.config, Arc::clone(&self.cancel))?);
        }
        let sink = self.sink.as_mut().ok_or_else(|| MediaError::Writer("the sink is missing".into()))?;
        let fps = self.config.fps;
        sink.write_audio_to(audio_target(index, fps))?;
        sink.write_video(index, frame, fps)?;
        self.frames_written += 1;
        Ok(())
    }

    /// Writes the rest of the audio, finalises the file and reports it.
    pub fn finish(mut self) -> Result<EncodeSummary, MediaError> {
        self.finished = true;
        if self.frames_written != self.config.frames {
            return Err(MediaError::Writer(format!(
                "the encoder received {} of {} frames",
                self.frames_written, self.config.frames
            )));
        }
        let Some(mut sink) = self.sink.take() else {
            return Err(MediaError::Writer("the encoder received no frames".into()));
        };
        sink.write_audio_to(u64::MAX)?;
        // SAFETY: every sample has been written and the writer is not used after this call.
        unsafe { sink.writer.Finalize() }.map_err(|error| native("finishing the file", error))?;
        drop(sink);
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
}

/// The writer and its streams. Field order matters: the writer is released before `startup` shuts Media Foundation
/// and COM down.
struct Sink {
    writer: IMFSinkWriter,
    video_stream: u32,
    audio: Option<AudioOut>,
    cancel: Arc<AtomicBool>,
    _startup: Startup,
}

struct AudioOut {
    stream: u32,
    mixer: Mixer,
    /// Frames written so far, at 48 kHz.
    written: u64,
    block: Vec<f32>,
}

impl Sink {
    fn open(config: &EncoderConfig, cancel: Arc<AtomicBool>) -> Result<Self, MediaError> {
        remove_reserved(&config.output)?;
        // The mixer checks every audio file first, so a bad clip fails before the file is created.
        let mixer = if config.audio.is_empty() { None } else { Some(Mixer::new(&config.audio, config.duration_s())?) };
        let startup = Startup::new()?;
        let attributes = sink_attributes(config)?;
        let url: Vec<u16> = config.output.as_os_str().encode_wide().chain(once(0)).collect();
        // SAFETY: the URL is a NUL-terminated UTF-16 string that lives for the call; no byte stream is given.
        let writer = unsafe { MFCreateSinkWriterFromURL(PCWSTR(url.as_ptr()), None::<&IMFByteStream>, &attributes) }
            .map_err(|error| native("creating the sink writer", error))?;
        let video_stream = add_video_streams(&writer, config)?;
        let audio = match mixer {
            Some(mixer) => Some(AudioOut { stream: add_audio_streams(&writer)?, mixer, written: 0, block: Vec::new() }),
            None => None,
        };
        // SAFETY: every stream is set up and no sample has been written.
        unsafe { writer.BeginWriting() }.map_err(|error| native("starting the writer", error))?;
        Ok(Self { writer, video_stream, audio, cancel, _startup: startup })
    }

    /// Writes the audio blocks that start before `target` (48 kHz frames) and have not been written yet.
    fn write_audio_to(&mut self, target: u64) -> Result<(), MediaError> {
        let Some(audio) = self.audio.as_mut() else {
            return Ok(());
        };
        while audio.written < target {
            let frames = audio.mixer.next_block(&mut audio.block)?;
            if frames == 0 {
                break;
            }
            let bytes: Vec<u8> = audio.block.iter().flat_map(|sample| to_i16(*sample).to_le_bytes()).collect();
            let start = audio_time(audio.written);
            let end = audio_time(audio.written + frames as u64);
            let sample = sample_from(&bytes, start, end - start)?;
            write_sample(&self.writer, audio.stream, &sample, &self.cancel)?;
            audio.written += frames as u64;
        }
        Ok(())
    }

    fn write_video(&mut self, index: u64, frame: &Frame, fps: Fps) -> Result<(), MediaError> {
        let start = video_time(index, fps);
        let end = video_time(index + 1, fps);
        let sample = sample_from(&yuv::nv12(frame)?, start, end - start)?;
        write_sample(&self.writer, self.video_stream, &sample, &self.cancel)
    }
}

/// COM and Media Foundation for the thread that writes the file. Each start-up is undone by the matching shutdown.
struct Startup {
    com: bool,
    media_foundation: bool,
}

impl Startup {
    fn new() -> Result<Self, MediaError> {
        let mut startup = Self { com: false, media_foundation: false };
        // SAFETY: initialises COM on this thread; Drop undoes it on the same thread.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .map_err(|error| native("initialising COM", error))?;
        startup.com = true;
        // SAFETY: paired with MFShutdown in Drop.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.map_err(|error| native("starting Media Foundation", error))?;
        startup.media_foundation = true;
        Ok(startup)
    }
}

impl Drop for Startup {
    fn drop(&mut self) {
        if self.media_foundation {
            // SAFETY: balances the MFStartup in Startup::new; a failed shutdown has nothing left to undo.
            let _ = unsafe { MFShutdown() };
        }
        if self.com {
            // SAFETY: balances the successful CoInitializeEx in Startup::new, on the same thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// The sink writer's attributes: hardware transforms as the Hardware option asks, and throttling on.
fn sink_attributes(config: &EncoderConfig) -> Result<IMFAttributes, MediaError> {
    let mut attributes: Option<IMFAttributes> = None;
    // SAFETY: the out pointer is valid for one write of an optional object.
    unsafe { MFCreateAttributes(&mut attributes, 2) }
        .map_err(|error| native("creating the writer attributes", error))?;
    let attributes =
        attributes.ok_or_else(|| MediaError::Native { message: "MFCreateAttributes returned no object".into() })?;
    set_u32(&attributes, &MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, u32::from(config.hardware != Hardware::Software))?;
    // Throttling stays on: WriteSample waits while the encoder is behind, so frames are never queued without bound.
    set_u32(&attributes, &MF_SINK_WRITER_DISABLE_THROTTLING, 0)?;
    Ok(attributes)
}

/// Adds the H.264 or HEVC output stream and sets the NV12 input for it. Returns the stream index.
fn add_video_streams(writer: &IMFSinkWriter, config: &EncoderConfig) -> Result<u32, MediaError> {
    let (subtype, profile) = match config.codec {
        Codec::H264 => (MFVideoFormat_H264, Some(H264_PROFILE_HIGH)),
        Codec::Hevc => (MFVideoFormat_HEVC, None),
        other => return Err(MediaError::invalid_config(format!("Media Foundation cannot encode {other}"))),
    };
    let output = video_type(config, &subtype)?;
    set_u32(&output, &MF_MT_AVG_BITRATE, video_bitrate(config)?)?;
    if let Some(profile) = profile {
        set_u32(&output, &MF_MT_MPEG2_PROFILE, profile)?;
    }
    // SAFETY: the output type is complete; AddStream copies what it needs.
    let stream = unsafe { writer.AddStream(&output) }.map_err(|error| native("adding the video stream", error))?;
    let input = video_type(config, &MFVideoFormat_NV12)?;
    // SAFETY: the input type matches the NV12 frames that `write_video` writes.
    unsafe { writer.SetInputMediaType(stream, &input, None::<&IMFAttributes>) }
        .map_err(|error| native("setting the NV12 input", error))?;
    Ok(stream)
}

/// Adds the AAC output stream and sets 16-bit stereo 48 kHz PCM input for it. Returns the stream index.
fn add_audio_streams(writer: &IMFSinkWriter) -> Result<u32, MediaError> {
    let output = media_type()?;
    set_guid(&output, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
    set_guid(&output, &MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
    set_audio_common(&output, 0)?;
    set_u32(&output, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, AAC_BYTES_PER_SECOND)?;
    // SAFETY: the output type is complete; AddStream copies what it needs.
    let stream = unsafe { writer.AddStream(&output) }.map_err(|error| native("adding the audio stream", error))?;
    let input = media_type()?;
    set_guid(&input, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
    set_guid(&input, &MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
    set_audio_common(&input, 4)?;
    set_u32(&input, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MIX_RATE * 4)?;
    // SAFETY: the input type matches the PCM blocks that `write_audio_to` writes.
    unsafe { writer.SetInputMediaType(stream, &input, None::<&IMFAttributes>) }
        .map_err(|error| native("setting the PCM input", error))?;
    Ok(stream)
}

fn set_audio_common(media: &IMFMediaType, block_alignment: u32) -> Result<(), MediaError> {
    set_u32(media, &MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
    set_u32(media, &MF_MT_AUDIO_SAMPLES_PER_SECOND, MIX_RATE)?;
    set_u32(media, &MF_MT_AUDIO_NUM_CHANNELS, 2)?;
    if block_alignment > 0 {
        set_u32(media, &MF_MT_AUDIO_BLOCK_ALIGNMENT, block_alignment)?;
    }
    Ok(())
}

/// A video media type with the frame geometry and the BT.709 tags, for the output or the NV12 input.
fn video_type(config: &EncoderConfig, subtype: &GUID) -> Result<IMFMediaType, MediaError> {
    let media = media_type()?;
    set_guid(&media, &MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
    set_guid(&media, &MF_MT_SUBTYPE, subtype)?;
    set_u64(&media, &MF_MT_FRAME_SIZE, pack(config.size.width, config.size.height))?;
    set_u64(&media, &MF_MT_FRAME_RATE, pack(config.fps.num(), config.fps.den()))?;
    set_u64(&media, &MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
    set_u32(&media, &MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
    set_u32(&media, &MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
    set_u32(&media, &MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
    set_u32(&media, &MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
    set_u32(&media, &MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
    Ok(media)
}

/// The average bit rate in bits per second: the bit rate set, else the rate for the CRF, else 12 Mbit/s. The CRF
/// rate is 12 Mbit/s at CRF 18 and halves for every 6 steps higher, the x264 rule of thumb. It is not calibrated.
fn video_bitrate(config: &EncoderConfig) -> Result<u32, MediaError> {
    let bits = match (config.bitrate, config.crf) {
        (Some(bitrate), _) => bitrate,
        (None, Some(crf)) => (12_000_000.0 * 2f64.powf((18.0 - f64::from(crf)) / 6.0)).round() as u64,
        (None, None) => 12_000_000,
    };
    u32::try_from(bits).map_err(|_| MediaError::invalid_config(format!("bit rate {bits} is too large")))
}

/// The video frame `index` starts at, in 100 ns units. Computed from the index, so the times never drift.
fn video_time(index: u64, fps: Fps) -> i64 {
    (u128::from(index) * u128::from(fps.den()) * 10_000_000 / u128::from(fps.num())) as i64
}

/// The audio frame `index` starts at, in 100 ns units.
fn audio_time(index: u64) -> i64 {
    (u128::from(index) * 10_000_000 / u128::from(MIX_RATE)) as i64
}

/// The 48 kHz frame to write audio up to before video frame `index`: the frame's time plus the lead.
fn audio_target(index: u64, fps: Fps) -> u64 {
    (u128::from(index) * u128::from(fps.den()) * u128::from(MIX_RATE) / u128::from(fps.num())) as u64
        + AUDIO_LEAD_FRAMES
}

fn pack(high: u32, low: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

/// A sample holding `bytes`, at `time` for `duration` (100 ns units).
fn sample_from(bytes: &[u8], time: i64, duration: i64) -> Result<IMFSample, MediaError> {
    // SAFETY: a new buffer of the length of `bytes`.
    let buffer = unsafe { MFCreateMemoryBuffer(bytes.len() as u32) }
        .map_err(|error| native("creating a media buffer", error))?;
    let mut destination: *mut u8 = std::ptr::null_mut();
    // SAFETY: Lock gives a pointer to `bytes.len()` writable bytes until Unlock; the copy stays inside them.
    unsafe {
        buffer.Lock(&mut destination, None, None).map_err(|error| native("locking a media buffer", error))?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), destination, bytes.len());
        buffer.Unlock().map_err(|error| native("unlocking a media buffer", error))?;
        buffer.SetCurrentLength(bytes.len() as u32).map_err(|error| native("sizing a media buffer", error))?;
    }
    // SAFETY: a new sample; it keeps a reference to the buffer it is given.
    let sample = unsafe { MFCreateSample() }.map_err(|error| native("creating a sample", error))?;
    // SAFETY: the sample and the buffer are live; the times are in 100 ns units.
    unsafe {
        sample.AddBuffer(&buffer).map_err(|error| native("adding a buffer to a sample", error))?;
        sample.SetSampleTime(time).map_err(|error| native("setting a sample time", error))?;
        sample.SetSampleDuration(duration).map_err(|error| native("setting a sample duration", error))?;
    }
    Ok(sample)
}

fn write_sample(
    writer: &IMFSinkWriter,
    stream: u32,
    sample: &IMFSample,
    cancel: &AtomicBool,
) -> Result<(), MediaError> {
    if cancel.load(Ordering::Acquire) {
        return Err(MediaError::Writer("the encode was cancelled".into()));
    }
    // SAFETY: the writer is writing and the sample matches the stream's input type. With throttling on, this waits
    // while the encoder is behind.
    unsafe { writer.WriteSample(stream, sample) }.map_err(|error| native("writing a sample", error))
}

fn media_type() -> Result<IMFMediaType, MediaError> {
    // SAFETY: creates a new media type with no arguments.
    unsafe { MFCreateMediaType() }.map_err(|error| native("creating a media type", error))
}

fn set_u32(attributes: &IMFAttributes, key: &GUID, value: u32) -> Result<(), MediaError> {
    // SAFETY: the key is a live GUID for the duration of the call.
    unsafe { attributes.SetUINT32(key, value) }.map_err(|error| native("setting a media attribute", error))
}

fn set_u64(attributes: &IMFAttributes, key: &GUID, value: u64) -> Result<(), MediaError> {
    // SAFETY: the key is a live GUID for the duration of the call.
    unsafe { attributes.SetUINT64(key, value) }.map_err(|error| native("setting a media attribute", error))
}

fn set_guid(attributes: &IMFAttributes, key: &GUID, value: &GUID) -> Result<(), MediaError> {
    // SAFETY: both GUIDs are live for the duration of the call.
    unsafe { attributes.SetGUID(key, value) }.map_err(|error| native("setting a media attribute", error))
}

/// Removes the empty file the render reserved for the output. A file with content is kept, and the encode fails.
fn remove_reserved(output: &Path) -> Result<(), MediaError> {
    match std::fs::metadata(output) {
        Ok(metadata) if metadata.len() == 0 => std::fs::remove_file(output)
            .map_err(|error| MediaError::io(format!("removing the reserved file {}", output.display()), error)),
        Ok(_) => Err(MediaError::invalid_config(format!("{} already has content", output.display()))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(MediaError::io(format!("checking {}", output.display()), error)),
    }
}

/// A Media Foundation or COM failure with its context and the HRESULT.
fn native(context: &str, error: windows::core::Error) -> MediaError {
    MediaError::Native { message: format!("{context}: {error} (HRESULT 0x{:08X})", error.code().0 as u32) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ntsc_frame_times_are_exact_and_do_not_drift() {
        let fps = Fps::new(30_000, 1001);
        assert_eq!(video_time(0, fps), 0);
        assert_eq!(video_time(1, fps), 333_666);
        // 30000 frames are exactly 1001 seconds.
        assert_eq!(video_time(30_000, fps), 10_010_000_000);
    }

    #[test]
    fn audio_leads_the_video_by_half_a_second() {
        let fps = Fps::new(30, 1);
        assert_eq!(audio_target(0, fps), 24_000);
        assert_eq!(audio_target(30, fps), 48_000 + 24_000);
        assert_eq!(audio_time(48_000), 10_000_000);
    }

    #[test]
    fn bit_rate_from_crf_halves_every_six_steps() {
        let mut config = EncoderConfig::new("out.mp4", crate::FrameSize::new(2, 2), Fps::new(30, 1), 1, Codec::H264);
        assert_eq!(video_bitrate(&config).unwrap(), 12_000_000);
        config.crf = Some(24);
        assert_eq!(video_bitrate(&config).unwrap(), 6_000_000);
        config.bitrate = Some(8_000_000);
        assert_eq!(video_bitrate(&config).unwrap(), 8_000_000);
    }
}
