// why: AVAudioMix slews every volume change over about 50 ms, too slow for 5 ms de-click fades.

use std::{
    collections::VecDeque,
    ffi::OsStr,
    path::PathBuf,
    ptr::{self, NonNull},
};

use objc2::{rc::Retained, runtime::AnyObject};
use objc2_av_foundation::{
    AVAsset, AVAssetReader, AVAssetReaderAudioMixOutput, AVAssetReaderStatus, AVAssetTrack, AVAssetWriter,
    AVAssetWriterInput, AVAssetWriterStatus, AVMediaTypeAudio, AVMutableComposition, AVURLAsset,
};
use objc2_avf_audio::{
    AVEncoderBitRateKey, AVFormatIDKey, AVLinearPCMBitDepthKey, AVLinearPCMIsBigEndianKey, AVLinearPCMIsFloatKey,
    AVLinearPCMIsNonInterleaved, AVNumberOfChannelsKey, AVSampleRateKey,
};
use objc2_core_audio_types::{AudioStreamBasicDescription, kAudioFormatFlagIsFloat, kAudioFormatFlagIsPacked};
use objc2_core_foundation::CFRetained;
use objc2_core_media::{
    CMAudioFormatDescriptionCreate, CMAudioSampleBufferCreateReadyWithPacketDescriptions, CMBlockBuffer,
    CMFormatDescription, CMSampleBuffer, CMTime, CMTimeRange, kCMBlockBufferAssureMemoryNowFlag,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, NSURL};

use super::{dictionary, native_error, number, writer_failure};
use crate::{
    AudioInput, MediaError,
    master::{Limiter, declick},
};

const TIMESCALE: i32 = 48_000;
const CHANNELS: i32 = 2;
const FRAME_BYTES: usize = CHANNELS as usize * size_of::<f32>();
const BLOCK_FRAMES: usize = 1024;
const AAC_BIT_RATE: i32 = 192_000;
// why: CoreAudio's four-char codes for 'lpcm' and 'aac '.
const LINEAR_PCM: u32 = 0x6C70_636D;
const MPEG4_AAC: u32 = 0x6161_6320;

pub(super) struct AudioFeed {
    mix: Box<Mix>,
    input: Retained<AVAssetWriterInput>,
    format: CFRetained<CMFormatDescription>,
    pcm: Vec<f32>,
    pending: Option<CFRetained<CMSampleBuffer>>,
    done: bool,
    marked: bool,
}

pub(super) fn prepare(
    writer: &AVAssetWriter,
    clips: &[AudioInput],
    duration_s: f64,
) -> Result<Option<AudioFeed>, MediaError> {
    let Some(mix) = Mix::new(clips, duration_s)? else {
        return Ok(None);
    };
    let media_type = constant!(AVMediaTypeAudio);
    let aac = aac_settings()?;
    // SAFETY: the settings are checked by canApply before the input is created, so the writer does not raise.
    if !unsafe { writer.canApplyOutputSettings_forMediaType(Some(&aac), media_type) } {
        return Err(MediaError::Native { message: "AVAssetWriter refuses the AAC audio settings".into() });
    }
    // SAFETY: the media type and the settings were just checked.
    let input = unsafe { AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(media_type, Some(&aac)) };
    // SAFETY: a live input; audio is appended as fast as it is mixed.
    unsafe { input.setExpectsMediaDataInRealTime(false) };
    // SAFETY: canAddInput is checked before addInput, and the writer has not started.
    if !unsafe { writer.canAddInput(&input) } {
        return Err(MediaError::Native { message: "AVAssetWriter does not accept the audio input".into() });
    }
    // SAFETY: canAddInput was checked above, and the writer has not started.
    unsafe { writer.addInput(&input) };
    let format = pcm_format()?;
    Ok(Some(AudioFeed {
        mix: Box::new(mix),
        input,
        format,
        pcm: Vec::new(),
        pending: None,
        done: false,
        marked: false,
    }))
}

impl AudioFeed {
    pub(super) fn feed(&mut self, writer: &AVAssetWriter) -> Result<bool, MediaError> {
        let mut progressed = false;
        while !self.done {
            if self.pending.is_none() {
                let first = self.mix.emitted;
                if self.mix.next_block(&mut self.pcm)? == 0 {
                    self.done = true;
                    self.finish_input(writer)?;
                } else {
                    self.pending = Some(pcm_sample(&self.format, &self.pcm, first)?);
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

struct Mix {
    clips: Vec<Clip>,
    total: i64,
    next: i64,
    emitted: i64,
    limiter: Limiter,
    raw: Vec<f32>,
}

impl Mix {
    fn new(clips: &[AudioInput], duration_s: f64) -> Result<Option<Self>, MediaError> {
        let total = frames(duration_s);
        let mut mixed = Vec::with_capacity(clips.len());
        for clip in clips {
            check_clip(clip)?;
            if let Some(clip) = Clip::new(clip, total)? {
                mixed.push(clip);
            }
        }
        // why: AVFoundation's audio track has always ended with the mix, not padded to the video's end.
        let Some(total) = mixed.iter().map(|clip| clip.stop).max() else {
            return Ok(None);
        };
        Ok(Some(Self { clips: mixed, total, next: 0, emitted: 0, limiter: Limiter::new(), raw: Vec::new() }))
    }

    fn next_block(&mut self, out: &mut Vec<f32>) -> Result<usize, MediaError> {
        let frames = (self.total - self.emitted).clamp(0, BLOCK_FRAMES as i64) as usize;
        out.clear();
        if frames == 0 {
            return Ok(0);
        }
        while self.limiter.ready() < frames {
            self.mix_raw()?;
        }
        self.limiter.pop(frames, out);
        self.emitted += frames as i64;
        Ok(frames)
    }

    fn mix_raw(&mut self) -> Result<(), MediaError> {
        let start = self.next;
        let end = start + BLOCK_FRAMES as i64;
        self.raw.clear();
        self.raw.resize(BLOCK_FRAMES * 2, 0.0);
        let mixed_end = end.min(self.total);
        if mixed_end > start {
            for clip in &mut self.clips {
                clip.mix_into(start, mixed_end, &mut self.raw)?;
            }
        }
        for frame in self.raw.as_chunks::<2>().0 {
            self.limiter.push(*frame);
        }
        self.next = end;
        Ok(())
    }
}

struct Clip {
    path: PathBuf,
    composition: Retained<AVMutableComposition>,
    start: i64,
    stop: i64,
    fade_in: bool,
    fade_end: i64,
    volume: f32,
    envelope: Vec<(f64, f64)>,
    reader: Option<(Retained<AVAssetReader>, Retained<AVAssetReaderAudioMixOutput>)>,
    frames: VecDeque<[f32; 2]>,
    at: i64,
    drained: bool,
    done: bool,
    scratch: Vec<f32>,
}

impl Clip {
    // why: the synchronous track and duration reads are deprecated only for remote assets; these are local files.
    #[allow(deprecated, reason = "local files load synchronously")]
    fn new(clip: &AudioInput, total: i64) -> Result<Option<Self>, MediaError> {
        let media_type = constant!(AVMediaTypeAudio);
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
        // why: the same window as the ffmpeg filter graph: trim_start, then trim_end, clamped to the file.
        let end = clip.trim_end_s.map_or(length, |end| end.min(length));
        let span = end - clip.trim_start_s;
        if span <= 0.0 {
            return Ok(None);
        }
        let pieces = pieces(clip, span, total as f64 / f64::from(TIMESCALE));
        let start = frames(clip.start_s);
        let stop = pieces.iter().map(|&(_, count, at)| at + count).max().unwrap_or(start).min(total);
        if stop <= start {
            return Ok(None);
        }
        // SAFETY: a constructor with no arguments; the composition is owned by the clip.
        let composition = unsafe { AVMutableComposition::composition() };
        // SAFETY: a new track on a composition that this function owns; 0 asks AVFoundation for an id.
        let track = unsafe { composition.addMutableTrackWithMediaType_preferredTrackID(media_type, 0) }
            .ok_or_else(|| MediaError::Native { message: "AVMutableComposition refused an audio track".into() })?;
        for (source_frame, count, at) in pieces {
            // SAFETY: the source range lies inside the asset, and the start time is on the composition's timeline.
            let range = unsafe { CMTimeRange::new(frame_time(source_frame), frame_time(count)) };
            // SAFETY: the range was built above; the track belongs to the composition this function owns.
            unsafe { track.insertTimeRange_ofTrack_atTime_error(range, &source, frame_time(at)) }
                .map_err(|error| native_error(&format!("placing {} on the timeline", clip.path.display()), &error))?;
        }
        let own_end = if clip.looped {
            clip.loop_length_s.map(|length| start + frames(length))
        } else {
            clip.trim_end_s.map(|_| start + frames(span))
        };
        Ok(Some(Self {
            path: clip.path.clone(),
            composition,
            start,
            stop,
            fade_in: if clip.looped { clip.loop_offset_s > 0.0 } else { clip.trim_start_s > 0.0 },
            fade_end: own_end.unwrap_or(i64::MAX).min(total),
            volume: clip.volume as f32,
            envelope: clip.envelope.clone(),
            reader: None,
            frames: VecDeque::new(),
            at: start,
            drained: false,
            done: false,
            scratch: Vec::new(),
        }))
    }

    fn mix_into(&mut self, block_start: i64, block_end: i64, out: &mut [f32]) -> Result<(), MediaError> {
        if self.done || self.start >= block_end {
            return Ok(());
        }
        if self.stop <= block_start {
            self.close();
            return Ok(());
        }
        if self.reader.is_none() {
            self.reader = Some(self.open()?);
        }
        let (from, to) = (self.start.max(block_start), block_end.min(self.stop));
        for timeline in from..to {
            let [left, right] = self.frame_at(timeline)?;
            let played = (timeline - self.start) as u64;
            let left_frames = u64::try_from(self.fade_end - timeline - 1).unwrap_or(0);
            let mut gain = self.volume * declick(played, self.fade_in, left_frames);
            if !self.envelope.is_empty() {
                gain *= envelope_at(&self.envelope, played as f64 / f64::from(TIMESCALE)) as f32;
            }
            let offset = (timeline - block_start) as usize * 2;
            out[offset] += left * gain;
            out[offset + 1] += right * gain;
        }
        if to == self.stop {
            self.close();
        }
        Ok(())
    }

    fn close(&mut self) {
        self.reader = None;
        self.frames = VecDeque::new();
        self.done = true;
    }

    #[allow(deprecated, reason = "the composition's tracks are local and load synchronously")]
    fn open(&self) -> Result<(Retained<AVAssetReader>, Retained<AVAssetReaderAudioMixOutput>), MediaError> {
        let asset: &AVAsset = &self.composition;
        // SAFETY: the composition is a live asset; the reader is owned by the clip.
        let reader = unsafe { AVAssetReader::assetReaderWithAsset_error(asset) }
            .map_err(|error| native_error(&format!("reading {}", self.path.display()), &error))?;
        // SAFETY: the reader is not started yet; the range is the clip's span of the timeline.
        unsafe { reader.setTimeRange(CMTimeRange::new(frame_time(self.start), frame_time(self.stop - self.start))) };
        // SAFETY: a read of the composition's tracks, its one audio track.
        let tracks: Retained<NSArray<AVAssetTrack>> = unsafe { asset.tracks() };
        let pcm = pcm_settings()?;
        // SAFETY: the tracks and the settings are live; the output is added to the reader before reading starts.
        let output = unsafe {
            AVAssetReaderAudioMixOutput::assetReaderAudioMixOutputWithAudioTracks_audioSettings(&tracks, Some(&pcm))
        };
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
        Ok((reader, output))
    }

    fn frame_at(&mut self, timeline: i64) -> Result<[f32; 2], MediaError> {
        while self.at + self.frames.len() as i64 <= timeline && !self.drained {
            self.read()?;
        }
        while self.at < timeline {
            self.frames.pop_front();
            self.at += 1;
        }
        self.at += 1;
        Ok(self.frames.pop_front().unwrap_or([0.0; 2]))
    }

    fn read(&mut self) -> Result<(), MediaError> {
        let Some((reader, output)) = &self.reader else {
            self.drained = true;
            return Ok(());
        };
        // SAFETY: the reader is reading; nil means the end of its range or a failure.
        let Some(sample) = (unsafe { output.copyNextSampleBuffer() }) else {
            // SAFETY: a read of the reader's state.
            if unsafe { reader.status() } == AVAssetReaderStatus::Failed {
                return Err(reader_failure(reader));
            }
            self.drained = true;
            return Ok(());
        };
        // SAFETY: a read of the sample's frame count and its start on the 48 kHz timeline.
        let (count, first) = unsafe { (sample.num_samples(), sample.presentation_time_stamp()) };
        let count = usize::try_from(count).unwrap_or(0);
        // SAFETY: a read of the sample's data buffer, retained by the binding.
        let block = unsafe { sample.data_buffer() }.ok_or_else(|| MediaError::Native {
            message: format!("a sample of {} has no data", self.path.display()),
        })?;
        // SAFETY: a read of the buffer's length.
        if unsafe { block.data_length() } != count * FRAME_BYTES {
            return Err(MediaError::Native {
                message: format!("a sample of {} is not {count} stereo float frames", self.path.display()),
            });
        }
        self.scratch.clear();
        self.scratch.resize(count * 2, 0.0);
        // SAFETY: the scratch holds exactly the buffer's bytes.
        let status =
            unsafe { block.copy_data_bytes(0, count * FRAME_BYTES, NonNull::from(&mut self.scratch[..]).cast()) };
        if status != 0 {
            return Err(MediaError::Native { message: format!("reading {} failed ({status})", self.path.display()) });
        }
        let mut end = self.at + self.frames.len() as i64;
        let first = seconds(first);
        let first = if first.is_finite() { frames(first) } else { end };
        while end < first {
            self.frames.push_back([0.0; 2]);
            end += 1;
        }
        let skip = usize::try_from(end - first).unwrap_or(0);
        self.frames.extend(self.scratch.as_chunks::<2>().0.iter().skip(skip).copied());
        Ok(())
    }
}

fn envelope_at(points: &[(f64, f64)], seconds: f64) -> f64 {
    let Some(index) = points.iter().rposition(|&(at, _)| at <= seconds).or((!points.is_empty()).then_some(0)) else {
        return 1.0;
    };
    let (at, gain) = points[index];
    match points.get(index + 1) {
        Some(&(next_at, next_gain)) => gain + (next_gain - gain) * (seconds - at) / (next_at - at),
        None => gain,
    }
}

fn pcm_sample(format: &CMFormatDescription, pcm: &[f32], first: i64) -> Result<CFRetained<CMSampleBuffer>, MediaError> {
    let bytes = size_of_val(pcm);
    let mut block: *mut CMBlockBuffer = ptr::null_mut();
    // SAFETY: CoreMedia allocates a block of `bytes` now; the out pointer is a live local.
    let status = unsafe {
        CMBlockBuffer::create_with_memory_block(
            None,
            ptr::null_mut(),
            bytes,
            None,
            ptr::null(),
            0,
            bytes,
            kCMBlockBufferAssureMemoryNowFlag,
            NonNull::from(&mut block),
        )
    };
    let block = NonNull::new(block)
        .filter(|_| status == 0)
        // SAFETY: a block created above with a +1 retain count, which CFRetained takes over.
        .map(|block| unsafe { CFRetained::from_raw(block) })
        .ok_or_else(|| MediaError::Native { message: format!("allocating an audio block failed ({status})") })?;
    // SAFETY: the block holds exactly `bytes`, and the source is the live slice.
    let status = unsafe { CMBlockBuffer::replace_data_bytes(NonNull::from(pcm).cast(), &block, 0, bytes) };
    if status != 0 {
        return Err(MediaError::Native { message: format!("filling an audio block failed ({status})") });
    }
    let mut sample: *mut CMSampleBuffer = ptr::null_mut();
    // SAFETY: the block and the format are live; linear PCM needs no packet descriptions.
    let status = unsafe {
        CMAudioSampleBufferCreateReadyWithPacketDescriptions(
            None,
            &block,
            format,
            (pcm.len() / 2) as isize,
            frame_time(first),
            ptr::null(),
            NonNull::from(&mut sample),
        )
    };
    NonNull::new(sample)
        .filter(|_| status == 0)
        // SAFETY: a sample created above with a +1 retain count, which CFRetained takes over.
        .map(|sample| unsafe { CFRetained::from_raw(sample) })
        .ok_or_else(|| MediaError::Native { message: format!("creating an audio sample failed ({status})") })
}

fn pcm_format() -> Result<CFRetained<CMFormatDescription>, MediaError> {
    let description = AudioStreamBasicDescription {
        mSampleRate: f64::from(TIMESCALE),
        mFormatID: LINEAR_PCM,
        mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
        mBytesPerPacket: FRAME_BYTES as u32,
        mFramesPerPacket: 1,
        mBytesPerFrame: FRAME_BYTES as u32,
        mChannelsPerFrame: CHANNELS as u32,
        mBitsPerChannel: 32,
        mReserved: 0,
    };
    let mut format: *const CMFormatDescription = ptr::null();
    // SAFETY: the description is a live local; no layout, cookie or extensions are passed.
    let status = unsafe {
        CMAudioFormatDescriptionCreate(
            None,
            NonNull::from(&description),
            0,
            ptr::null(),
            0,
            ptr::null(),
            None,
            NonNull::from(&mut format),
        )
    };
    NonNull::new(format.cast_mut())
        .filter(|_| status == 0)
        // SAFETY: a description created above with a +1 retain count, which CFRetained takes over.
        .map(|format| unsafe { CFRetained::from_raw(format) })
        .ok_or_else(|| MediaError::Native { message: format!("creating the audio format failed ({status})") })
}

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

fn frames(seconds: f64) -> i64 {
    (seconds * f64::from(TIMESCALE)).round() as i64
}

// why: float keeps peaks above full scale for the limiter instead of clipping them in the reader.
fn pcm_settings() -> Result<Retained<NSDictionary<NSString, AnyObject>>, MediaError> {
    Ok(dictionary(vec![
        (constant!(AVFormatIDKey), number(NSNumber::numberWithUnsignedInt(LINEAR_PCM))),
        (constant!(AVSampleRateKey), number(NSNumber::numberWithDouble(f64::from(TIMESCALE)))),
        (constant!(AVNumberOfChannelsKey), number(NSNumber::numberWithInt(CHANNELS))),
        (constant!(AVLinearPCMBitDepthKey), number(NSNumber::numberWithInt(32))),
        (constant!(AVLinearPCMIsFloatKey), number(NSNumber::numberWithBool(true))),
        (constant!(AVLinearPCMIsBigEndianKey), number(NSNumber::numberWithBool(false))),
        (constant!(AVLinearPCMIsNonInterleaved), number(NSNumber::numberWithBool(false))),
    ]))
}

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

fn frame_time(frames: i64) -> CMTime {
    // SAFETY: CMTimeMake only builds a value.
    unsafe { CMTime::new(frames, TIMESCALE) }
}

fn seconds(time: CMTime) -> f64 {
    // SAFETY: CMTimeGetSeconds is a pure conversion.
    unsafe { time.seconds() }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::mix::tests::{sine_wav, write_wav};

    fn mixed(clips: &[AudioInput], duration_s: f64) -> Vec<f32> {
        let mut mix = Mix::new(clips, duration_s).unwrap().unwrap();
        let (mut all, mut block) = (Vec::new(), Vec::new());
        while mix.next_block(&mut block).unwrap() > 0 {
            all.extend_from_slice(&block);
        }
        all
    }

    fn level_wav(path: &Path, seconds: f64) {
        write_wav(path, 48_000, 2, &vec![16_384; (96_000.0 * seconds) as usize]);
    }

    #[test]
    fn overlapping_loud_clips_are_limited_under_minus_one_dbfs() {
        let dir = tempfile::tempdir().unwrap();
        let (first, second) = (dir.path().join("a.wav"), dir.path().join("b.wav"));
        sine_wav(&first, 48_000, 440.0, 0.9, 1.0);
        sine_wav(&second, 48_000, 440.0, 0.9, 1.0);
        let mixed = mixed(&[AudioInput::new(&first), AudioInput::new(&second)], 1.0);
        assert_eq!(mixed.len(), 96_000);
        let ceiling = 10f32.powf(-1.0 / 20.0);
        let peak = mixed.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        assert!(peak <= ceiling, "peak {peak}");
        assert!(peak > ceiling * 0.98, "the limiter holds the peak at the ceiling, got {peak}");
    }

    #[test]
    fn a_trimmed_clip_fades_in_and_out_over_five_milliseconds() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("level.wav");
        level_wav(&path, 1.0);
        let mut input = AudioInput::new(&path);
        input.trim_start_s = 0.1;
        input.trim_end_s = Some(0.6);
        let mixed = mixed(&[input], 1.0);
        assert_eq!(mixed[0], 0.0, "the first trimmed sample is silent");
        assert!((mixed[2 * 120] - 0.25).abs() < 1e-6, "half way through the fade in, got {}", mixed[2 * 120]);
        assert_eq!(mixed[2 * 240], 0.5);
        assert_eq!(mixed[2 * (24_000 - 241)], 0.5);
        assert!(mixed[2 * (24_000 - 1)].abs() < 1e-6, "the last sample before the cut is silent");
        assert_eq!(mixed.len(), 2 * 24_000, "the cut clip ends the audio at 0.5 s");
    }

    #[test]
    fn a_quiet_untrimmed_clip_passes_through_bit_exact() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("quiet.wav");
        sine_wav(&path, 48_000, 440.0, 0.25, 0.5);
        let mut input = AudioInput::new(&path);
        input.start_s = 0.25;
        let mixed = mixed(&[input], 1.0);
        assert_eq!(mixed.len(), 2 * 36_000, "the audio ends with the mix");
        for frame in 0..36_000 {
            let expected = match frame {
                12_000..36_000 => {
                    let value = 0.25 * (2.0 * std::f64::consts::PI * 440.0 * (frame - 12_000) as f64 / 48_000.0).sin();
                    f32::from((value * 32_768.0).round() as i16) / 32_768.0
                }
                _ => 0.0,
            };
            assert_eq!(mixed[2 * frame], expected, "frame {frame}");
        }
    }

    #[test]
    fn two_mixes_of_the_same_clips_are_equal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        sine_wav(&path, 44_100, 330.0, 0.9, 0.7);
        let mut late = AudioInput::new(&path);
        late.start_s = 0.2;
        late.trim_start_s = 0.05;
        let clips = [AudioInput::new(&path), late];
        assert_eq!(mixed(&clips, 1.0), mixed(&clips, 1.0));
    }
}
