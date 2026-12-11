//! Audio for the native encoder. Each clip is inserted into an AVMutableComposition at its start time and
//! mixed at its volume; the mix is read back as 48 kHz stereo 16-bit PCM and appended to an AAC input.
//!
//! The encoder feeds this input between video frames, so the two inputs never wait on each other for
//! more than one frame.

use std::ffi::OsStr;

use objc2::{rc::Retained, runtime::AnyObject};
use objc2_av_foundation::{
    AVAsset, AVAssetReader, AVAssetReaderAudioMixOutput, AVAssetReaderStatus, AVAssetTrack, AVAssetWriter,
    AVAssetWriterInput, AVAssetWriterStatus, AVMediaTypeAudio, AVMutableAudioMix, AVMutableAudioMixInputParameters,
    AVMutableComposition, AVURLAsset,
};
use objc2_avf_audio::{
    AVEncoderBitRateKey, AVFormatIDKey, AVLinearPCMBitDepthKey, AVLinearPCMIsBigEndianKey, AVLinearPCMIsFloatKey,
    AVLinearPCMIsNonInterleaved, AVNumberOfChannelsKey, AVSampleRateKey,
};
use objc2_core_media::{CMSampleBuffer, CMTime, CMTimeRange};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, NSURL};

use super::{dictionary, native_error, number, writer_failure};
use crate::{AudioInput, MediaError};

/// The time scale of every time this module builds: one tick per sample of the 48 kHz output.
const TIMESCALE: i32 = 48_000;
const CHANNELS: i32 = 2;
const AAC_BIT_RATE: i32 = 192_000;
/// Format identifiers from CoreAudio: 'lpcm' (kAudioFormatLinearPCM) and 'aac ' (kAudioFormatMPEG4AAC).
const LINEAR_PCM: u32 = 0x6C70_636D;
const MPEG4_AAC: u32 = 0x6161_6320;

/// The reader side of one encode's audio, and the AAC input it feeds.
pub(super) struct AudioFeed {
    reader: Retained<AVAssetReader>,
    output: Retained<AVAssetReaderAudioMixOutput>,
    input: Retained<AVAssetWriterInput>,
    /// A sample read ahead of the video, waiting for its start time to pass.
    pending: Option<Retained<CMSampleBuffer>>,
    /// The reader has no more samples in its time range.
    done: bool,
    /// The input has been marked finished; it is marked once.
    marked: bool,
}

/// Builds the audio path for `clips` and adds its AAC input to `writer`. The audio lasts no longer than
/// `duration_s`, the video. Returns `None` when no clip has audio inside the video, so the file has no
/// audio track.
// The synchronous `tracks` and `duration` reads are deprecated for remote assets. These are local files,
// which AVFoundation loads at once on first access, so the asynchronous loading API adds nothing here.
#[allow(deprecated, reason = "local files load synchronously; see the comment above")]
pub(super) fn prepare(
    writer: &AVAssetWriter,
    clips: &[AudioInput],
    duration_s: f64,
) -> Result<Option<AudioFeed>, MediaError> {
    if clips.is_empty() {
        return Ok(None);
    }
    let media_type = constant!(AVMediaTypeAudio);
    // SAFETY: constructors with no arguments; the composition and the mix are owned by this function.
    let (composition, mix) = unsafe { (AVMutableComposition::composition(), AVMutableAudioMix::audioMix()) };
    let mut parameters = Vec::new();
    for clip in clips {
        check_clip(clip)?;
        let url = NSURL::from_file_path(&clip.path).ok_or_else(|| {
            MediaError::invalid_config(format!("audio path {} is not a file path", clip.path.display()))
        })?;
        // SAFETY: the URL is live, and no asset options are passed.
        let asset = unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) };
        // SAFETY: a read of the asset's tracks for this media type.
        let tracks = unsafe { asset.tracksWithMediaType(media_type) };
        let source = tracks.firstObject().ok_or_else(|| MediaError::Native {
            message: format!(
                "no audio track in {}; AVFoundation reads wav, mp3, m4a, aiff and flac",
                clip.path.display()
            ),
        })?;
        // SAFETY: a read of the asset's duration.
        let length = seconds(unsafe { asset.duration() });
        if !length.is_finite() || length <= 0.0 {
            return Err(MediaError::Native { message: format!("cannot read the duration of {}", clip.path.display()) });
        }
        // The same window as the ffmpeg filter graph: trim_start, then trim_end, clamped to the file.
        let end = clip.trim_end_s.map_or(length, |end| end.min(length));
        let span = end - clip.trim_start_s;
        if span <= 0.0 {
            continue;
        }
        // SAFETY: a new track on a composition that this function owns; 0 asks AVFoundation for an id.
        let track = unsafe { composition.addMutableTrackWithMediaType_preferredTrackID(media_type, 0) }
            .ok_or_else(|| MediaError::Native { message: "AVMutableComposition refused an audio track".into() })?;
        for (source_frame, count, at) in pieces(clip, span, duration_s) {
            // SAFETY: the source range lies inside the asset, and the start time is on the composition's timeline.
            let range = unsafe { CMTimeRange::new(frame_time(source_frame), frame_time(count)) };
            // SAFETY: the range was built above; the track belongs to the composition this function owns.
            unsafe { track.insertTimeRange_ofTrack_atTime_error(range, &source, frame_time(at)) }
                .map_err(|error| native_error(&format!("placing {} on the timeline", clip.path.display()), &error))?;
        }
        let track_ref: &AVAssetTrack = &track;
        // SAFETY: the track is part of the composition, which outlives the parameters.
        let params = unsafe { AVMutableAudioMixInputParameters::audioMixInputParametersWithTrack(Some(track_ref)) };
        set_gain(&params, clip);
        parameters.push(params.into_super());
    }
    if parameters.is_empty() {
        return Ok(None);
    }
    let parameter_array = NSArray::from_retained_slice(&parameters);
    // SAFETY: the mix and its parameters are live; the array holds one entry per audible track.
    unsafe { mix.setInputParameters(&parameter_array) };

    let asset: &AVAsset = &composition;
    // SAFETY: the composition is a live asset; the reader is owned by the returned feed.
    let reader = unsafe { AVAssetReader::assetReaderWithAsset_error(asset) }
        .map_err(|error| native_error("creating the audio reader", &error))?;
    // SAFETY: the reader is not started yet; the range is the video's duration.
    unsafe { reader.setTimeRange(CMTimeRange::new(time(0.0), time(duration_s))) };
    // SAFETY: a read of the asset's tracks, which are all audio tracks of the composition.
    let tracks: Retained<NSArray<AVAssetTrack>> = unsafe { asset.tracks() };
    let pcm = pcm_settings()?;
    // SAFETY: the tracks and the settings are live; the output is added to the reader before reading starts.
    let output = unsafe {
        AVAssetReaderAudioMixOutput::assetReaderAudioMixOutputWithAudioTracks_audioSettings(&tracks, Some(&pcm))
    };
    // SAFETY: the output is live and not yet added to a reader.
    unsafe { output.setAudioMix(Some(&mix)) };
    // SAFETY: canAddOutput is checked before addOutput, and the reader has not started.
    if !unsafe { reader.canAddOutput(&output) } {
        return Err(MediaError::Native { message: "AVAssetReader refuses the audio output".into() });
    }
    // SAFETY: canAddOutput was checked above, and the reader has not started.
    unsafe { reader.addOutput(&output) };
    // SAFETY: startReading runs once, after the output was added.
    if !unsafe { reader.startReading() } {
        return Err(reader_failure(&reader));
    }

    let aac = aac_settings()?;
    // SAFETY: the settings are checked by canApply before the input is created, so the writer does not raise.
    if !unsafe { writer.canApplyOutputSettings_forMediaType(Some(&aac), media_type) } {
        return Err(MediaError::Native { message: "AVAssetWriter refuses the AAC audio settings".into() });
    }
    // SAFETY: the media type and the settings were just checked.
    let input = unsafe { AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(media_type, Some(&aac)) };
    // SAFETY: a live input; audio is appended as fast as it is read.
    unsafe { input.setExpectsMediaDataInRealTime(false) };
    // SAFETY: canAddInput is checked before addInput, and the writer has not started.
    if !unsafe { writer.canAddInput(&input) } {
        return Err(MediaError::Native { message: "AVAssetWriter does not accept the audio input".into() });
    }
    // SAFETY: canAddInput was checked above, and the writer has not started.
    unsafe { writer.addInput(&input) };
    Ok(Some(AudioFeed { reader, output, input, pending: None, done: false, marked: false }))
}

impl Drop for AudioFeed {
    fn drop(&mut self) {
        // SAFETY: a read of the reader's state.
        if unsafe { self.reader.status() } == AVAssetReaderStatus::Reading {
            // SAFETY: the reader is reading, the state cancelReading requires.
            unsafe { self.reader.cancelReading() };
        }
    }
}

impl AudioFeed {
    /// Appends samples for as long as the input is ready. Returns whether any was appended. When the reader
    /// runs out, the input is marked finished (once), so the writer never waits on it.
    pub(super) fn feed(&mut self, writer: &AVAssetWriter) -> Result<bool, MediaError> {
        let mut progressed = false;
        while !self.done {
            if self.pending.is_none() {
                // SAFETY: the reader is reading; nil means the end of its range or a failure.
                match unsafe { self.output.copyNextSampleBuffer() } {
                    Some(sample) => self.pending = Some(sample),
                    None => {
                        // SAFETY: a read of the reader's state.
                        if unsafe { self.reader.status() } == AVAssetReaderStatus::Failed {
                            return Err(reader_failure(&self.reader));
                        }
                        self.done = true;
                        self.finish_input(writer)?;
                    }
                }
                continue;
            }
            // SAFETY: a read of the input's readiness.
            if !unsafe { self.input.isReadyForMoreMediaData() } {
                break;
            }
            // SAFETY: a read of the writer's state, before each append.
            if unsafe { writer.status() } != AVAssetWriterStatus::Writing {
                return Err(writer_failure(writer, "writing the audio"));
            }
            let Some(sample) = self.pending.take() else {
                break;
            };
            // SAFETY: the writer is writing and the input is ready; the input retains the sample.
            if !unsafe { self.input.appendSampleBuffer(&sample) } {
                return Err(writer_failure(writer, "appending an audio sample"));
            }
            progressed = true;
        }
        Ok(progressed)
    }

    /// Marks the input finished, once. The writer must still be writing: marking a finished writer raises.
    fn finish_input(&mut self, writer: &AVAssetWriter) -> Result<(), MediaError> {
        if self.marked {
            return Ok(());
        }
        // SAFETY: a read of the writer's state.
        if unsafe { writer.status() } != AVAssetWriterStatus::Writing {
            return Err(writer_failure(writer, "finishing the audio input"));
        }
        self.marked = true;
        // SAFETY: the writer is writing (checked above), and the input is marked once.
        unsafe { self.input.markAsFinished() };
        Ok(())
    }

    pub(super) fn is_done(&self) -> bool {
        self.done
    }
}

/// Rejects a clip the native encoder cannot mix, before any composition work.
fn check_clip(clip: &AudioInput) -> Result<(), MediaError> {
    let extension = clip.path.extension().and_then(OsStr::to_str).map(str::to_ascii_lowercase);
    if matches!(extension.as_deref(), Some("ogg" | "oga" | "opus")) {
        return Err(MediaError::invalid_config(format!(
            "{} is Ogg/Opus, which AVFoundation cannot read; use --encoder ffmpeg",
            clip.path.display()
        )));
    }
    if clip.volume > 1.0 {
        return Err(MediaError::invalid_config(format!(
            "audio {} has volume {}; the native encoder mixes at 1.0 or below; use --encoder ffmpeg",
            clip.path.display(),
            clip.volume
        )));
    }
    if clip.envelope.iter().any(|&(_, gain)| gain > 1.0) {
        return Err(MediaError::invalid_config(format!(
            "audio {} has a volume envelope above 1.0; the native encoder mixes at 1.0 or below; use --encoder ffmpeg",
            clip.path.display()
        )));
    }
    if clip.pan != 0.0 {
        return Err(MediaError::invalid_config(format!(
            "audio {} is panned; the native macOS encoder cannot pan; use --encoder ffmpeg",
            clip.path.display()
        )));
    }
    std::fs::metadata(&clip.path)
        .map_err(|error| MediaError::io(format!("reading audio {}", clip.path.display()), error))?;
    Ok(())
}

fn pieces(clip: &AudioInput, span: f64, duration_s: f64) -> Vec<(i64, i64, i64)> {
    let trim = frames(clip.trim_start_s);
    let start = frames(clip.start_s);
    let length = frames(span);
    if !clip.looped {
        return vec![(trim, length, start)];
    }
    let length = length.max(1);
    let stop = clip
        .loop_length_s
        .map_or(frames(duration_s), |loop_length| (start + frames(loop_length)).min(frames(duration_s)));
    let skip = frames(clip.loop_offset_s) % length;
    let mut pieces = Vec::new();
    let (mut at, mut source, mut left) = (start, trim + skip, length - skip);
    while at < stop {
        pieces.push((source, left.min(stop - at), at));
        at += left;
        source = trim;
        left = length;
    }
    pieces
}

fn set_gain(params: &AVMutableAudioMixInputParameters, clip: &AudioInput) {
    if clip.envelope.is_empty() {
        // SAFETY: a volume at time zero; the clip's volume was checked to lie in 0.0..=1.0.
        unsafe { params.setVolume_atTime(clip.volume as f32, time(0.0)) };
        return;
    }
    let gain = |value: f64| (value * clip.volume) as f32;
    for (&(from, from_gain), &(to, to_gain)) in clip.envelope.iter().zip(clip.envelope.iter().skip(1)) {
        let (begin, end) = (frames(clip.start_s + from), frames(clip.start_s + to));
        if end <= begin {
            continue;
        }
        // SAFETY: a volume ramp on the parameters this function was given; the range is on the composition's timeline.
        unsafe {
            params.setVolumeRampFromStartVolume_toEndVolume_timeRange(
                gain(from_gain),
                gain(to_gain),
                CMTimeRange::new(frame_time(begin), frame_time(end - begin)),
            )
        };
    }
    if let Some(&(last, last_gain)) = clip.envelope.last() {
        // SAFETY: a volume set at the last point, which holds after it; the parameters outlive the call.
        unsafe { params.setVolume_atTime(gain(last_gain), time(clip.start_s + last)) };
    }
}

fn frames(seconds: f64) -> i64 {
    (seconds * f64::from(TIMESCALE)).round() as i64
}

/// Linear PCM, 48 kHz, stereo, 16-bit interleaved: what the AAC input is fed.
fn pcm_settings() -> Result<Retained<NSDictionary<NSString, AnyObject>>, MediaError> {
    Ok(dictionary(vec![
        (constant!(AVFormatIDKey), number(NSNumber::numberWithUnsignedInt(LINEAR_PCM))),
        (constant!(AVSampleRateKey), number(NSNumber::numberWithDouble(f64::from(TIMESCALE)))),
        (constant!(AVNumberOfChannelsKey), number(NSNumber::numberWithInt(CHANNELS))),
        (constant!(AVLinearPCMBitDepthKey), number(NSNumber::numberWithInt(16))),
        (constant!(AVLinearPCMIsFloatKey), number(NSNumber::numberWithBool(false))),
        (constant!(AVLinearPCMIsBigEndianKey), number(NSNumber::numberWithBool(false))),
        (constant!(AVLinearPCMIsNonInterleaved), number(NSNumber::numberWithBool(false))),
    ]))
}

/// AAC at 192 kbit/s, 48 kHz, stereo.
fn aac_settings() -> Result<Retained<NSDictionary<NSString, AnyObject>>, MediaError> {
    Ok(dictionary(vec![
        (constant!(AVFormatIDKey), number(NSNumber::numberWithUnsignedInt(MPEG4_AAC))),
        (constant!(AVSampleRateKey), number(NSNumber::numberWithDouble(f64::from(TIMESCALE)))),
        (constant!(AVNumberOfChannelsKey), number(NSNumber::numberWithInt(CHANNELS))),
        (constant!(AVEncoderBitRateKey), number(NSNumber::numberWithInt(AAC_BIT_RATE))),
    ]))
}

fn reader_failure(reader: &AVAssetReader) -> MediaError {
    // SAFETY: a read of the reader's error.
    match unsafe { reader.error() } {
        Some(error) => native_error("reading the audio", &error),
        None => MediaError::Native { message: "reading the audio failed".into() },
    }
}

/// A time on the 48 kHz grid.
fn time(seconds: f64) -> CMTime {
    frame_time(frames(seconds))
}

fn frame_time(frames: i64) -> CMTime {
    // SAFETY: CMTimeMake only builds a value.
    unsafe { CMTime::new(frames, TIMESCALE) }
}

/// The seconds a CMTime stands for; NaN when it is invalid.
fn seconds(time: CMTime) -> f64 {
    // SAFETY: CMTimeGetSeconds is a pure conversion.
    unsafe { time.seconds() }
}
