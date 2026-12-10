//! The audio mixer for the native Windows and Linux encoders. Each clip is decoded with symphonia, resampled to
//! 48 kHz, downmixed to stereo and summed at its volume, then clamped to -1..1, as ffmpeg's amix with normalize=0
//! sums them. A clip is opened when it starts and dropped when it ends, so only the clips that play are open.

use std::{
    collections::VecDeque,
    f64::consts::PI,
    ffi::OsStr,
    fs::File,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use symphonia::{
    core::{
        audio::{AudioBufferRef, Channels, SampleBuffer, SignalSpec},
        codecs::{CODEC_TYPE_NULL, Decoder, DecoderOptions},
        errors::Error as SymphoniaError,
        formats::{FormatOptions, FormatReader},
        io::MediaSourceStream,
        meta::MetadataOptions,
        probe::Hint,
    },
    default::{get_codecs, get_probe},
};

use crate::{AudioInput, MediaError};

/// The sample rate of the mix, which is the rate of the AAC input.
pub(crate) const MIX_RATE: u32 = 48_000;

/// Frames per block from [`Mixer::next_block`], except the last one.
const BLOCK_FRAMES: usize = 1024;

/// Fractional positions the resampling kernel is tabulated at. A source frame's position is rounded down to this
/// grid, which moves a sample by at most 1/256 of a source period.
const PHASES: usize = 256;

/// Half the kernel width in samples of the lower of the two rates.
const KERNEL_HALF_WIDTH: f64 = 16.0;

/// Stereo audio for a video of a fixed length, pulled one block at a time.
pub(crate) struct Mixer {
    clips: Vec<Clip>,
    total_frames: u64,
    next_frame: u64,
}

impl Mixer {
    /// Checks every clip's file and format now, so a bad clip fails before anything is encoded.
    pub(crate) fn new(clips: &[AudioInput], duration_s: f64) -> Result<Self, MediaError> {
        if !duration_s.is_finite() || duration_s < 0.0 {
            return Err(MediaError::invalid_config(format!(
                "audio duration must be finite and non-negative, got {duration_s}"
            )));
        }
        let mut mixed = Vec::with_capacity(clips.len());
        for clip in clips {
            // Opened to check the file and its format; the decoder is dropped here and opened again when the clip starts.
            Source::open(&clip.path)?;
            let first = frames_at(clip.trim_start_s);
            let start = frames_at(clip.start_s);
            let end = match clip.trim_end_s {
                Some(trim_end) => {
                    let span = frames_at(trim_end).saturating_sub(first);
                    if span == 0 {
                        continue;
                    }
                    Some(start + span)
                }
                None => None,
            };
            mixed.push(Clip {
                path: clip.path.clone(),
                start,
                first,
                end,
                volume: clip.volume as f32,
                state: State::Waiting,
            });
        }
        Ok(Self { clips: mixed, total_frames: frames_at(duration_s), next_frame: 0 })
    }

    /// The length of the mix in 48 kHz frames.
    #[cfg(any(target_os = "linux", test))]
    pub(crate) fn total_frames(&self) -> u64 {
        self.total_frames
    }

    /// Mixes the next block into `out` as interleaved stereo and returns its frame count. The count is 0 once the
    /// video's length is reached.
    pub(crate) fn next_block(&mut self, out: &mut Vec<f32>) -> Result<usize, MediaError> {
        let start = self.next_frame;
        let end = (start + BLOCK_FRAMES as u64).min(self.total_frames);
        out.clear();
        if end <= start {
            return Ok(0);
        }
        out.resize((end - start) as usize * 2, 0.0);
        for clip in &mut self.clips {
            clip.mix_into(start, end, out)?;
        }
        for sample in out.iter_mut() {
            *sample = sample.clamp(-1.0, 1.0);
        }
        self.next_frame = end;
        Ok((end - start) as usize)
    }
}

/// A mixed sample as 16-bit PCM, rounded. The mixer has already clamped it to -1..1.
pub(crate) fn to_i16(sample: f32) -> i16 {
    (sample * 32767.0).round() as i16
}

/// The 48 kHz frame at `seconds`, rounded to the nearest frame.
fn frames_at(seconds: f64) -> u64 {
    (seconds * f64::from(MIX_RATE)).round() as u64
}

enum State {
    Waiting,
    Playing(Source),
    Done,
}

/// One clip on the timeline. `start` and `end` are timeline frames; `first` is the 48 kHz frame of the source
/// where playback starts, so the clip's frame k plays source frame `first + k`.
struct Clip {
    path: PathBuf,
    start: u64,
    first: u64,
    end: Option<u64>,
    volume: f32,
    state: State,
}

impl Clip {
    /// Adds this clip's samples for the timeline frames `block_start..block_end` into `out`.
    fn mix_into(&mut self, block_start: u64, block_end: u64, out: &mut [f32]) -> Result<(), MediaError> {
        if matches!(self.state, State::Done) || self.start >= block_end {
            return Ok(());
        }
        let stop = self.end.unwrap_or(u64::MAX);
        if stop <= block_start {
            self.state = State::Done;
            return Ok(());
        }
        if matches!(self.state, State::Waiting) {
            self.state = State::Playing(Source::open(&self.path)?);
        }
        let (start, first, volume) = (self.start, self.first, self.volume);
        let (from, to) = (start.max(block_start), block_end.min(stop));
        let mut exhausted = false;
        if let State::Playing(source) = &mut self.state {
            for timeline in from..to {
                match source.frame(first + (timeline - start))? {
                    Some([left, right]) => {
                        let offset = (timeline - block_start) as usize * 2;
                        out[offset] += left * volume;
                        out[offset + 1] += right * volume;
                    }
                    None => {
                        exhausted = true;
                        break;
                    }
                }
            }
        }
        if exhausted || to == stop {
            self.state = State::Done;
        }
        Ok(())
    }
}

/// One clip's decoder at its own rate, and the 48 kHz frames it yields. Frames are asked for in increasing order.
struct Source {
    path: PathBuf,
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track_id: u32,
    /// The stereo weight of each source channel, as (left, right).
    mix: Vec<(f32, f32)>,
    buffer: Option<SampleBuffer<f32>>,
    /// Source frames at the source rate, from index `window_start` up to `decoded`.
    window: VecDeque<[f32; 2]>,
    window_start: u64,
    decoded: u64,
    ended: bool,
    /// Present when the source rate is not 48 kHz.
    kernel: Option<Kernel>,
    rate: u32,
    /// Frames below this index are dropped as they are decoded, so a long trim does not fill the window.
    keep_from: u64,
}

impl Source {
    fn open(path: &Path) -> Result<Self, MediaError> {
        let file = File::open(path).map_err(|error| MediaError::io(format!("open audio {}", path.display()), error))?;
        let mut hint = Hint::new();
        if let Some(extension) = path.extension().and_then(OsStr::to_str) {
            hint.with_extension(extension);
        }
        // Gapless playback: the decoder reports the encoder delay and padding of each packet to trim.
        let options = FormatOptions { enable_gapless: true, ..Default::default() };
        let probed = get_probe()
            .format(
                &hint,
                MediaSourceStream::new(Box::new(file), Default::default()),
                &options,
                &MetadataOptions::default(),
            )
            .map_err(|error| audio_failure(path, &error.to_string()))?;
        let reader = probed.format;
        let (track_id, params) = {
            let track = reader
                .default_track()
                .filter(|track| track.codec_params.codec != CODEC_TYPE_NULL)
                .ok_or_else(|| audio_failure(path, "the file has no audio track"))?;
            (track.id, track.codec_params.clone())
        };
        let rate = params
            .sample_rate
            .filter(|rate| *rate > 0)
            .ok_or_else(|| audio_failure(path, "the sample rate is unknown"))?;
        let channels = params.channels.ok_or_else(|| audio_failure(path, "the channel layout is unknown"))?;
        let mix = downmix_weights(channels)
            .ok_or_else(|| audio_failure(path, "the channel layout cannot be mixed to stereo"))?;
        let decoder = get_codecs()
            .make(&params, &DecoderOptions::default())
            .map_err(|error| audio_failure(path, &format!("no decoder for this codec: {error}")))?;
        Ok(Self {
            path: path.to_path_buf(),
            reader,
            decoder,
            track_id,
            mix,
            buffer: None,
            window: VecDeque::new(),
            window_start: 0,
            decoded: 0,
            ended: false,
            kernel: (rate != MIX_RATE).then(|| Kernel::new(rate)),
            rate,
            keep_from: 0,
        })
    }

    /// The stereo frame at 48 kHz index `index`, or `None` once the source has run out.
    fn frame(&mut self, index: u64) -> Result<Option<[f32; 2]>, MediaError> {
        let Some(kernel_half) = self.kernel.as_ref().map(|kernel| kernel.half) else {
            self.keep_from = index;
            self.ensure(index)?;
            if index >= self.decoded {
                return Ok(None);
            }
            let frame = self.frame_at(index as i64);
            self.forget_before(index);
            return Ok(Some(frame));
        };
        // The output time is `position / MIX_RATE` source frames: `whole` plus a fraction on the phase grid.
        let position = u128::from(index) * u128::from(self.rate);
        let whole = (position / u128::from(MIX_RATE)) as u64;
        let phase = ((position % u128::from(MIX_RATE)) * PHASES as u128 / u128::from(MIX_RATE)) as usize;
        self.keep_from = (whole + 1).saturating_sub(kernel_half);
        self.ensure(whole + kernel_half)?;
        if self.ended && whole >= self.decoded {
            return Ok(None);
        }
        let mut out = [0.0f32; 2];
        if let Some(kernel) = self.kernel.as_ref() {
            for (tap, weight) in kernel.row(phase).iter().enumerate() {
                let source = whole as i64 + tap as i64 - (kernel_half as i64 - 1);
                let [left, right] = self.frame_at(source);
                out[0] += weight * left;
                out[1] += weight * right;
            }
        }
        self.forget_before((whole + 1).saturating_sub(kernel_half));
        Ok(Some(out))
    }

    /// Decodes until source frame `upto` is available, or the source ends.
    fn ensure(&mut self, upto: u64) -> Result<(), MediaError> {
        while !self.ended && self.decoded <= upto {
            self.decode_packet()?;
        }
        Ok(())
    }

    /// The stereo source frame at `index`; zero outside the decoded window.
    fn frame_at(&self, index: i64) -> [f32; 2] {
        match u64::try_from(index) {
            Ok(index) if (self.window_start..self.decoded).contains(&index) => {
                self.window[(index - self.window_start) as usize]
            }
            _ => [0.0; 2],
        }
    }

    /// Drops source frames before `index`. Later requests never look back past this point.
    fn forget_before(&mut self, index: u64) {
        let target = index.min(self.decoded);
        while self.window_start < target {
            self.window.pop_front();
            self.window_start += 1;
        }
    }

    /// Decodes one packet of the audio track, or sets `ended` at the end of the stream.
    fn decode_packet(&mut self) -> Result<(), MediaError> {
        loop {
            let packet = match self.reader.next_packet() {
                Ok(packet) => packet,
                Err(SymphoniaError::IoError(error)) if error.kind() == ErrorKind::UnexpectedEof => {
                    self.ended = true;
                    return Ok(());
                }
                Err(error) => return Err(audio_error(&self.path, error)),
            };
            if packet.track_id() != self.track_id {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(decoded) => {
                    let pushed = push_frames(
                        &mut self.buffer,
                        &mut self.window,
                        &self.mix,
                        packet.trim_start,
                        packet.trim_end,
                        decoded,
                    );
                    self.decoded += pushed;
                    self.forget_before(self.keep_from);
                    return Ok(());
                }
                // A damaged packet is skipped rather than ending the clip.
                Err(SymphoniaError::DecodeError(_)) => continue,
                Err(SymphoniaError::ResetRequired) => self.decoder.reset(),
                Err(error) => return Err(audio_error(&self.path, error)),
            }
        }
    }
}

/// Appends the frames of `decoded` that gapless trimming keeps, as stereo, and returns how many there are.
fn push_frames(
    buffer: &mut Option<SampleBuffer<f32>>,
    window: &mut VecDeque<[f32; 2]>,
    mix: &[(f32, f32)],
    trim_start: u32,
    trim_end: u32,
    decoded: AudioBufferRef<'_>,
) -> u64 {
    let spec = SignalSpec::new(decoded.spec().rate, decoded.spec().channels);
    let channels = spec.channels.count();
    let frames = decoded.frames();
    let capacity = decoded.capacity();
    let buffer = match buffer {
        Some(existing) if existing.capacity() >= capacity * channels => existing,
        slot => slot.insert(SampleBuffer::new(capacity as u64, spec)),
    };
    buffer.copy_interleaved_ref(decoded);
    let samples = buffer.samples();
    let skip = (trim_start as usize).min(frames);
    let end = frames - (trim_end as usize).min(frames - skip);
    for frame in skip..end {
        let (mut left, mut right) = (0.0f32, 0.0f32);
        for (sample, (weight_left, weight_right)) in samples[frame * channels..(frame + 1) * channels].iter().zip(mix) {
            left += sample * weight_left;
            right += sample * weight_right;
        }
        window.push_back([left, right]);
    }
    (end - skip) as u64
}

/// Stereo weights of each channel in the order the decoder interleaves them. A centre or surround channel goes to
/// both sides at 1/sqrt(2). When a side's weights add up above 1 they are scaled down, as swresample does, so that
/// full-scale input does not clip. `None` for a layout that has no front left and right.
fn downmix_weights(channels: Channels) -> Option<Vec<(f32, f32)>> {
    const CENTRE: f32 = std::f32::consts::FRAC_1_SQRT_2;
    match channels.count() {
        1 => return Some(vec![(1.0, 1.0)]),
        2 => return Some(vec![(1.0, 0.0), (0.0, 1.0)]),
        _ => {}
    }
    if !channels.contains(Channels::FRONT_LEFT) || !channels.contains(Channels::FRONT_RIGHT) {
        return None;
    }
    let mut weights: Vec<(f32, f32)> = channels
        .iter()
        .map(|channel| {
            if channel.contains(Channels::FRONT_LEFT) {
                (1.0, 0.0)
            } else if channel.contains(Channels::FRONT_RIGHT) {
                (0.0, 1.0)
            } else if channel.contains(Channels::FRONT_CENTRE) {
                (CENTRE, CENTRE)
            } else if channel.contains(Channels::REAR_LEFT) || channel.contains(Channels::SIDE_LEFT) {
                (CENTRE, 0.0)
            } else if channel.contains(Channels::REAR_RIGHT) || channel.contains(Channels::SIDE_RIGHT) {
                (0.0, CENTRE)
            } else {
                // The LFE channel and any position this downmix does not place.
                (0.0, 0.0)
            }
        })
        .collect();
    let left: f32 = weights.iter().map(|weight| weight.0).sum();
    let right: f32 = weights.iter().map(|weight| weight.1).sum();
    let scale = 1.0 / left.max(right).max(1.0);
    for weight in &mut weights {
        weight.0 *= scale;
        weight.1 *= scale;
    }
    Some(weights)
}

/// A windowed-sinc resampling kernel for one source rate: `PHASES` rows of `2 * half` taps, each row summing to 1.
/// The cutoff is the lower of the two Nyquist frequencies, and the window is Blackman.
struct Kernel {
    half: u64,
    taps: usize,
    table: Vec<f32>,
}

impl Kernel {
    fn new(rate: u32) -> Self {
        let cutoff = (f64::from(MIX_RATE) / f64::from(rate)).min(1.0);
        let half = (KERNEL_HALF_WIDTH / cutoff).ceil() as usize;
        let taps = 2 * half;
        let mut table = Vec::with_capacity(PHASES * taps);
        for phase in 0..PHASES {
            let fraction = phase as f64 / PHASES as f64;
            let row: Vec<f64> = (0..taps)
                .map(|tap| {
                    // Distance from the output time to the source frame at `tap`, in source frames.
                    let distance = (tap as f64 - (half as f64 - 1.0)) - fraction;
                    if distance.abs() >= half as f64 {
                        return 0.0;
                    }
                    let x = distance / half as f64;
                    let window = 0.42 + 0.5 * (PI * x).cos() + 0.08 * (2.0 * PI * x).cos();
                    cutoff * sinc(cutoff * distance) * window
                })
                .collect();
            let sum: f64 = row.iter().sum();
            table.extend(row.iter().map(|weight| (weight / sum) as f32));
        }
        Self { half: half as u64, taps, table }
    }

    fn row(&self, phase: usize) -> &[f32] {
        &self.table[phase * self.taps..(phase + 1) * self.taps]
    }
}

fn sinc(x: f64) -> f64 {
    if x == 0.0 { 1.0 } else { (PI * x).sin() / (PI * x) }
}

fn audio_error(path: &Path, error: SymphoniaError) -> MediaError {
    match error {
        SymphoniaError::IoError(error) => MediaError::io(format!("read audio {}", path.display()), error),
        other => audio_failure(path, &other.to_string()),
    }
}

fn audio_failure(path: &Path, message: &str) -> MediaError {
    MediaError::Audio { path: path.display().to_string(), message: message.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code;
    use std::process::Command;

    /// Writes a 16-bit PCM WAV file with `samples` (interleaved) at `rate`.
    fn write_wav(path: &Path, rate: u32, channels: u16, samples: &[i16]) {
        let data_len = (samples.len() * 2) as u32;
        let mut bytes = Vec::with_capacity(44 + samples.len() * 2);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * u32::from(channels) * 2).to_le_bytes());
        bytes.extend_from_slice(&(channels * 2).to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for sample in samples {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        std::fs::write(path, bytes).unwrap();
    }

    /// Mixes the whole video of `duration_s` into one buffer of interleaved stereo.
    fn mix_all(clips: &[AudioInput], duration_s: f64) -> Vec<f32> {
        let mut mixer = Mixer::new(clips, duration_s).unwrap();
        let (mut all, mut block) = (Vec::new(), Vec::new());
        loop {
            let frames = mixer.next_block(&mut block).unwrap();
            if frames == 0 {
                return all;
            }
            all.extend_from_slice(&block);
        }
    }

    /// The amplitude of a sine at `frequency` Hz in the stereo left channel, by a DFT over the whole buffer.
    fn amplitude_at(mixed: &[f32], frequency: f64) -> f64 {
        let (mut cos_sum, mut sin_sum) = (0.0f64, 0.0f64);
        for (index, frame) in mixed.chunks_exact(2).enumerate() {
            let phase = 2.0 * PI * frequency * index as f64 / f64::from(MIX_RATE);
            cos_sum += f64::from(frame[0]) * phase.cos();
            sin_sum += f64::from(frame[0]) * phase.sin();
        }
        2.0 * (cos_sum * cos_sum + sin_sum * sin_sum).sqrt() / (mixed.len() / 2) as f64
    }

    fn clip(path: &Path) -> AudioInput {
        AudioInput::new(path)
    }

    #[test]
    fn silence_without_clips() {
        assert_eq!(Mixer::new(&[], 0.5).unwrap().total_frames(), 24_000);
        let mixed = mix_all(&[], 0.5);
        assert_eq!(mixed.len(), 48_000);
        assert!(mixed.iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn one_clip_at_volume_half() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("half.wav");
        write_wav(&path, 48_000, 1, &vec![16_384; 48_000]);
        let mut input = clip(&path);
        input.volume = 0.5;
        let mixed = mix_all(&[input], 1.0);
        // 0.5 in the file, at half volume, on both channels of a mono source.
        assert!((mixed[0] - 0.25).abs() < 1e-6 && (mixed[1] - 0.25).abs() < 1e-6, "{:?}", &mixed[..4]);
        assert!((mixed[mixed.len() - 1] - 0.25).abs() < 1e-6);
    }

    #[test]
    fn stereo_keeps_its_channels_apart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stereo.wav");
        let samples: Vec<i16> = (0..48_000).flat_map(|_| [16_384i16, 8_192]).collect();
        write_wav(&path, 48_000, 2, &samples);
        let mixed = mix_all(&[clip(&path)], 1.0);
        assert!((mixed[0] - 0.5).abs() < 1e-6 && (mixed[1] - 0.25).abs() < 1e-6, "{:?}", &mixed[..2]);
    }

    #[test]
    fn a_clip_starts_at_its_exact_frame() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("late.wav");
        write_wav(&path, 48_000, 1, &vec![16_384; 48_000]);
        let mut input = clip(&path);
        input.start_s = 0.25;
        let mixed = mix_all(&[input], 1.0);
        assert_eq!(mixed[12_000 * 2 - 2], 0.0, "frame 11999 must be silent");
        assert_eq!(mixed[12_000 * 2 - 1], 0.0, "frame 11999 must be silent on the right too");
        assert!((mixed[12_000 * 2] - 0.5).abs() < 1e-6, "frame 12000 starts the clip");
    }

    #[test]
    fn trims_are_applied_in_the_source_time() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ramp.wav");
        // Each sample is distinct within 1000 frames, so a wrong offset shows.
        let samples: Vec<i16> = (0..48_000).map(|index| ((index % 1000) as i16 - 500) * 60).collect();
        write_wav(&path, 48_000, 1, &samples);
        let mut input = clip(&path);
        input.trim_start_s = 0.1;
        input.trim_end_s = Some(0.2);
        let mixed = mix_all(&[input], 0.3);
        assert_eq!(mixed.len(), 2 * 14_400);
        for frame in 0..4_800 {
            let expected = f32::from(samples[4_800 + frame]) / 32_768.0;
            assert!((mixed[2 * frame] - expected).abs() < 1e-6, "frame {frame}");
        }
        assert!(mixed[2 * 4_800..].iter().all(|sample| *sample == 0.0), "the trimmed clip ends at 0.1 s");
    }

    #[test]
    fn overlapping_clips_sum() {
        let dir = tempfile::tempdir().unwrap();
        let (first, second) = (dir.path().join("a.wav"), dir.path().join("b.wav"));
        write_wav(&first, 48_000, 1, &vec![8_192; 48_000]);
        write_wav(&second, 48_000, 1, &vec![16_384; 48_000]);
        let mut late = clip(&second);
        late.start_s = 0.5;
        let mixed = mix_all(&[clip(&first), late], 1.0);
        assert!((mixed[2 * 100] - 0.25).abs() < 1e-6);
        assert!((mixed[2 * 30_000] - 0.75).abs() < 1e-6);
    }

    #[test]
    fn the_sum_is_clamped_to_full_scale() {
        let dir = tempfile::tempdir().unwrap();
        let (first, second) = (dir.path().join("a.wav"), dir.path().join("b.wav"));
        write_wav(&first, 48_000, 1, &vec![29_491; 48_000]);
        write_wav(&second, 48_000, 1, &vec![29_491; 48_000]);
        let mixed = mix_all(&[clip(&first), clip(&second)], 0.1);
        assert!(mixed.iter().all(|sample| *sample == 1.0), "0.9 + 0.9 clamps to 1.0");
    }

    #[test]
    fn a_clip_longer_than_the_video_is_cut() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("long.wav");
        write_wav(&path, 48_000, 1, &vec![16_384; 3 * 48_000]);
        let mixed = mix_all(&[clip(&path)], 1.0);
        assert_eq!(mixed.len(), 2 * 48_000);
    }

    #[test]
    fn a_44_1_khz_sine_comes_out_as_a_48_khz_sine() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sine44k.wav");
        let amplitude = 0.5f64;
        let samples: Vec<i16> = (0..44_100)
            .map(|index| {
                let value = amplitude * (2.0 * PI * 1000.0 * index as f64 / 44_100.0).sin();
                (value * 32_768.0).round() as i16
            })
            .collect();
        write_wav(&path, 44_100, 1, &samples);
        let mixed = mix_all(&[clip(&path)], 1.0);
        let level = amplitude_at(&mixed, 1000.0);
        assert!((level - amplitude).abs() / amplitude < 0.01, "level {level}");
        // The first peak is a quarter period in: 12 frames at 48 kHz.
        let peak = (0..48).max_by(|a, b| mixed[2 * a].total_cmp(&mixed[2 * b])).unwrap();
        assert_eq!(peak, 12);
        for frame in 100..47_800 {
            let ideal = amplitude * (2.0 * PI * 1000.0 * frame as f64 / 48_000.0).sin();
            assert!((f64::from(mixed[2 * frame]) - ideal).abs() < 0.005, "frame {frame}");
        }
    }

    #[test]
    fn surround_downmix_is_normalised_so_full_scale_does_not_clip() {
        let channels = Channels::FRONT_LEFT
            | Channels::FRONT_RIGHT
            | Channels::FRONT_CENTRE
            | Channels::LFE1
            | Channels::REAR_LEFT
            | Channels::REAR_RIGHT;
        let weights = downmix_weights(channels).unwrap();
        // Left: 1 + 0.7071 + 0.7071 = 2.414, scaled to 1.
        let scale = 1.0 / 2.414_213_6;
        assert!((weights[0].0 - scale).abs() < 1e-5 && weights[0].1 == 0.0);
        assert!((weights[2].0 - 0.707_106_8 * scale).abs() < 1e-5 && (weights[2].1 - 0.707_106_8 * scale).abs() < 1e-5);
        assert_eq!(weights[3], (0.0, 0.0), "LFE is dropped");
        assert!(downmix_weights(Channels::FRONT_CENTRE).is_none());
    }

    #[test]
    fn a_missing_file_is_an_io_error_with_the_path() {
        let error = Mixer::new(&[AudioInput::new("/nonexistent/nsh-media/missing.wav")], 1.0).err().unwrap();
        assert_eq!(error.code(), code::IO);
        assert!(error.to_string().contains("missing.wav"), "{error}");
    }

    #[test]
    fn a_file_that_is_not_audio_is_an_audio_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.wav");
        std::fs::write(&path, "This is a text file, not audio. ".repeat(64)).unwrap();
        let error = Mixer::new(&[clip(&path)], 1.0).err().unwrap();
        assert_eq!(error.code(), code::AUDIO);
        assert!(error.to_string().contains("notes.wav"), "{error}");
    }

    /// An mp3 and an m4a that ffmpeg made from the same 1 kHz sine decode to that sine: level within 1 % and the first
    /// peak within 1 ms (48 frames) of where it is in the source.
    #[test]
    fn ffmpeg_made_mp3_and_m4a_decode_in_time() {
        let ffmpeg_present = Command::new(nsh_media::ffmpeg_binary())
            .arg("-version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        if !ffmpeg_present {
            eprintln!("note: skipping ffmpeg_made_mp3_and_m4a_decode_in_time: ffmpeg is not on PATH");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let encodings: [(&str, &[&str]); 2] =
            [("sine.mp3", &["-c:a", "libmp3lame", "-b:a", "192k"]), ("sine.m4a", &["-c:a", "aac", "-b:a", "192k"])];
        for (name, codec_args) in encodings {
            let path = dir.path().join(name);
            let status = Command::new(nsh_media::ffmpeg_binary())
                .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i"])
                .arg("aevalsrc=0.5*sin(2*PI*1000*t):s=44100:d=1")
                .args(codec_args)
                .arg(&path)
                .status()
                .unwrap();
            if !status.success() {
                eprintln!("note: skipping {name}: this ffmpeg cannot encode it");
                continue;
            }
            let mixed = mix_all(&[clip(&path)], 1.0);
            let level = amplitude_at(&mixed, 1000.0);
            assert!((level - 0.5).abs() / 0.5 < 0.01, "{name}: level {level}");
            let peak = (0..96).max_by(|a, b| mixed[2 * a].total_cmp(&mixed[2 * b])).unwrap();
            assert!(peak.abs_diff(12) <= 48, "{name}: the first peak is at frame {peak}, expected 12");
        }
    }

    #[test]
    fn to_i16_rounds_full_scale_symmetrically() {
        assert_eq!(to_i16(1.0), 32_767);
        assert_eq!(to_i16(-1.0), -32_767);
        assert_eq!(to_i16(0.0), 0);
    }
}
