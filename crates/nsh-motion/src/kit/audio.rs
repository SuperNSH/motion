mod beats;
mod fft;

use std::sync::Arc;

use nsh_media::{Pcm, decode_mono};
use serde_json::{Value, json};

use super::Kit;
use crate::render::resolve_media;

const RATE: u32 = 22_050;
const BANDS_MAX: usize = 64;
const POINTS_MAX: usize = 4096;
const FRAMES_MAX: u64 = 1 << 20;
const BAND_LOW_HZ: f64 = 40.0;
const BAND_HIGH_HZ: f64 = 16_000.0;
const TILT_DB_PER_OCTAVE: f32 = 3.0;
const FLOOR_DB: f32 = -60.0;
const SILENCE_WINDOW_SECONDS: f64 = 0.01;

pub(super) fn run(name: &str, args: &Value, kit: &Kit) -> Option<Result<Value, String>> {
    let answer = match name {
        "audio-data" => audio_data(args, kit),
        "audio-waveform" => audio_waveform(args, kit),
        "audio-beats" => audio_beats(args, kit),
        "audio-silences" => audio_silences(args, kit),
        _ => return None,
    };
    Some(answer)
}

fn audio_data(args: &Value, kit: &Kit) -> Result<Value, String> {
    const NAME: &str = "audio-data";
    let pcm = source(args, NAME, kit)?;
    let fps = number(args, "fps", NAME)?;
    if !(fps > 0.0 && fps <= 240.0) {
        return Err(format!("{NAME}: `fps` must be above 0 and at most 240, got {fps}"));
    }
    let bands = count(args, "bands", NAME, 1, BANDS_MAX)?;
    let total = (pcm.seconds() * fps).ceil() as u64;
    let from = frame_arg(args, "from", NAME)?.unwrap_or(0);
    let to = frame_arg(args, "to", NAME)?.unwrap_or(total);
    if to < from {
        return Err(format!("{NAME}: `to` ({to}) is before `from` ({from})"));
    }
    if to - from > FRAMES_MAX {
        return Err(format!("{NAME}: {} frames is more than one call reads ({FRAMES_MAX})", to - from));
    }
    let frames = analyse(&pcm, fps, from, to, bands);
    Ok(json!({
        "frames": to - from,
        "bands": bands,
        "volume": frames.volume,
        "peak": frames.peak,
        "spectrum": frames.spectrum,
    }))
}

fn audio_waveform(args: &Value, kit: &Kit) -> Result<Value, String> {
    const NAME: &str = "audio-waveform";
    let pcm = source(args, NAME, kit)?;
    let points = count(args, "points", NAME, 1, POINTS_MAX)?;
    Ok(json!({ "points": points, "seconds": pcm.seconds(), "peaks": waveform(&pcm.samples, points) }))
}

fn waveform(samples: &[f32], points: usize) -> Vec<u8> {
    let mut peaks = Vec::with_capacity(points * 2);
    for point in 0..points {
        let start = point * samples.len() / points;
        let end = (point + 1) * samples.len() / points;
        let (low, high) =
            samples[start..end].iter().fold((0f32, 0f32), |(low, high), &sample| (low.min(sample), high.max(sample)));
        peaks.push(signed_byte(low));
        peaks.push(signed_byte(high));
    }
    peaks
}

fn audio_beats(args: &Value, kit: &Kit) -> Result<Value, String> {
    let pcm = source(args, "audio-beats", kit)?;
    let beats = beats::track(&pcm.samples, pcm.sample_rate);
    let times: Vec<f64> = beats.times.iter().map(|&time| round(time, 1000.0)).collect();
    Ok(json!({ "bpm": round(beats.bpm, 100.0), "beats": times }))
}

pub(crate) struct FileBeats {
    pub(crate) seconds: f64,
    pub(crate) bpm: f64,
    pub(crate) beats: Vec<f64>,
    pub(crate) onsets: Vec<f64>,
}

pub(crate) fn file_beats(path: &std::path::Path) -> Result<FileBeats, nsh_media::MediaError> {
    let pcm = decode_mono(path, RATE)?;
    let tracked = beats::track(&pcm.samples, pcm.sample_rate);
    Ok(FileBeats {
        seconds: pcm.seconds(),
        bpm: round(tracked.bpm, 100.0),
        beats: tracked.times.iter().map(|&time| round(time, 1000.0)).collect(),
        onsets: beats::onsets(&pcm.samples, pcm.sample_rate).iter().map(|&time| round(time, 1000.0)).collect(),
    })
}

fn audio_silences(args: &Value, kit: &Kit) -> Result<Value, String> {
    const NAME: &str = "audio-silences";
    let pcm = source(args, NAME, kit)?;
    let threshold = number(args, "threshold", NAME)?;
    if threshold > 0.0 {
        return Err(format!("{NAME}: `threshold` is a level in dB at or below 0, got {threshold}"));
    }
    let min_seconds = number(args, "minSeconds", NAME)?;
    if min_seconds < 0.0 {
        return Err(format!("{NAME}: `minSeconds` must not be negative, got {min_seconds}"));
    }
    let spans: Vec<Value> = silences(&pcm, threshold, min_seconds)
        .into_iter()
        .map(|(start, end)| json!({ "start": round(start, 1000.0), "end": round(end, 1000.0) }))
        .collect();
    Ok(json!({ "spans": spans }))
}

fn source(args: &Value, name: &str, kit: &Kit) -> Result<Arc<Pcm>, String> {
    let src = args["src"].as_str().ok_or_else(|| format!("{name} needs a `src`"))?;
    let path = resolve_media(src, &kit.assets, "audio").map_err(|error| error.to_string())?;
    decode_mono(&path, RATE).map_err(|error| error.to_string())
}

fn number(args: &Value, key: &str, name: &str) -> Result<f64, String> {
    args[key]
        .as_f64()
        .filter(|value| value.is_finite())
        .ok_or_else(|| format!("{name} needs a finite `{key}`, got {}", args[key]))
}

fn count(args: &Value, key: &str, name: &str, min: usize, max: usize) -> Result<usize, String> {
    args[key]
        .as_u64()
        .filter(|value| (min as u64..=max as u64).contains(value))
        .map(|value| value as usize)
        .ok_or_else(|| format!("{name}: `{key}` must be a whole number from {min} to {max}, got {}", args[key]))
}

fn frame_arg(args: &Value, key: &str, name: &str) -> Result<Option<u64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            value.as_u64().map(Some).ok_or_else(|| format!("{name}: `{key}` must be a whole frame number, got {value}"))
        }
    }
}

fn round(value: f64, scale: f64) -> f64 {
    (value * scale).round() / scale
}

fn quantize(level: f32) -> u8 {
    (level.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn signed_byte(sample: f32) -> u8 {
    quantize((sample.clamp(-1.0, 1.0) + 1.0) / 2.0)
}

struct Frames {
    volume: Vec<u8>,
    peak: Vec<u8>,
    spectrum: Vec<u8>,
}

fn analyse(pcm: &Pcm, fps: f64, from: u64, to: u64, bands: usize) -> Frames {
    let rate = f64::from(pcm.sample_rate);
    let layout = band_layout(pcm.sample_rate, bands);
    let mut spectrum = fft::Spectrum::new();
    let mut amplitudes = vec![0f32; fft::BINS];
    let mut window = vec![0f32; fft::SIZE];
    let count = (to - from) as usize;
    let mut frames = Frames {
        volume: Vec::with_capacity(count),
        peak: Vec::with_capacity(count),
        spectrum: Vec::with_capacity(count * bands),
    };
    for frame in from..to {
        let start = (frame as f64 * rate / fps).round() as i64;
        let end = ((frame + 1) as f64 * rate / fps).round() as i64;
        let (rms, peak) = loudness(&pcm.samples, start, end);
        frames.volume.push(quantize(rms));
        frames.peak.push(quantize(peak));
        let centre = ((frame as f64 + 0.5) * rate / fps).round() as i64;
        fft::fill_window(&pcm.samples, centre - (fft::SIZE / 2) as i64, &mut window);
        spectrum.amplitudes(&window, &mut amplitudes);
        frames.spectrum.extend(layout.iter().map(|band| quantize(band.level(&amplitudes))));
    }
    frames
}

fn loudness(samples: &[f32], start: i64, end: i64) -> (f32, f32) {
    let start = start.clamp(0, samples.len() as i64) as usize;
    let end = (end.max(0) as usize).clamp(start, samples.len());
    let span = &samples[start..end];
    if span.is_empty() {
        return (0.0, 0.0);
    }
    let square: f32 = span.iter().map(|sample| sample * sample).sum();
    let peak = span.iter().fold(0f32, |peak, sample| peak.max(sample.abs()));
    ((square / span.len() as f32).sqrt(), peak)
}

struct Band {
    first: usize,
    end: usize,
    centre_hz: f32,
}

impl Band {
    fn level(&self, amplitudes: &[f32]) -> f32 {
        let bins = &amplitudes[self.first..self.end];
        let power = bins.iter().map(|amplitude| amplitude * amplitude).sum::<f32>() / bins.len() as f32;
        let decibels = 10.0 * power.max(1e-12).log10() + TILT_DB_PER_OCTAVE * (self.centre_hz / 1000.0).log2();
        ((decibels - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0)
    }
}

fn band_layout(rate: u32, bands: usize) -> Vec<Band> {
    let bin_hz = f64::from(rate) / fft::SIZE as f64;
    let low = BAND_LOW_HZ;
    let high = BAND_HIGH_HZ.min(f64::from(rate) / 2.0);
    let edge = |index: usize| low * (high / low).powf(index as f64 / bands as f64);
    (0..bands)
        .map(|index| {
            let (lower, upper) = (edge(index), edge(index + 1));
            let first = ((lower / bin_hz).floor() as usize).max(1);
            let end = ((upper / bin_hz).ceil() as usize).max(first + 1).min(fft::BINS);
            Band { first, end, centre_hz: (lower * upper).sqrt() as f32 }
        })
        .collect()
}

fn silences(pcm: &Pcm, threshold_db: f64, min_seconds: f64) -> Vec<(f64, f64)> {
    let rate = f64::from(pcm.sample_rate);
    let window = (rate * SILENCE_WINDOW_SECONDS) as usize;
    let windows = pcm.samples.len() / window;
    let mut spans = Vec::new();
    let mut open: Option<usize> = None;
    for index in 0..windows {
        let span = &pcm.samples[index * window..(index + 1) * window];
        let power = span.iter().map(|&sample| f64::from(sample * sample)).sum::<f64>() / window as f64;
        let quiet = 10.0 * power.max(1e-20).log10() < threshold_db;
        match (quiet, open) {
            (true, None) => open = Some(index),
            (false, Some(start)) => {
                spans.push((start, index));
                open = None;
            }
            _ => {}
        }
    }
    if let Some(start) = open {
        spans.push((start, windows));
    }
    let seconds = |index: usize| index as f64 * window as f64 / rate;
    spans
        .into_iter()
        .map(|(start, end)| (seconds(start), seconds(end)))
        .filter(|(start, end)| end - start >= min_seconds)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;

    fn tone(frequency: f64, amplitude: f64, seconds: f64) -> Pcm {
        let count = (seconds * f64::from(RATE)) as usize;
        let samples = (0..count)
            .map(|n| (amplitude * (2.0 * PI * frequency * n as f64 / f64::from(RATE)).sin()) as f32)
            .collect();
        Pcm { sample_rate: RATE, samples }
    }

    #[test]
    fn a_sine_reads_its_rms_and_its_peak() {
        let frames = analyse(&tone(440.0, 0.5, 1.0), 30.0, 10, 20, 16);
        assert_eq!(frames.volume.len(), 10);
        assert!(frames.volume.iter().all(|&volume| (i32::from(volume) - 90).abs() <= 2), "{:?}", frames.volume);
        assert!(frames.peak.iter().all(|&peak| (i32::from(peak) - 128).abs() <= 2), "{:?}", frames.peak);
    }

    #[test]
    fn the_band_of_a_tone_is_the_loudest_and_the_top_band_is_quiet() {
        let frames = analyse(&tone(1000.0, 0.5, 1.0), 30.0, 10, 11, 32);
        let spectrum = &frames.spectrum;
        let (loudest, &level) = spectrum.iter().enumerate().max_by_key(|(_, level)| **level).expect("bands");
        assert!(level >= 150, "{level}");
        let layout = band_layout(RATE, 32);
        let bin_hz = f64::from(RATE) / fft::SIZE as f64;
        let band = &layout[loudest];
        assert!(band.first as f64 * bin_hz <= 1000.0 && band.end as f64 * bin_hz > 1000.0, "band {loudest}");
        assert!(spectrum[31] < 40, "{}", spectrum[31]);
    }

    #[test]
    fn frames_past_the_sound_are_silent() {
        let frames = analyse(&tone(440.0, 0.5, 0.5), 30.0, 20, 25, 8);
        assert!(frames.volume.iter().all(|&volume| volume == 0), "{:?}", frames.volume);
        assert!(frames.spectrum.iter().all(|&level| level == 0), "{:?}", frames.spectrum);
    }

    #[test]
    fn a_waveform_gives_each_point_its_lowest_and_highest_sample() {
        let peaks = waveform(&[-1.0, 0.5, 0.25, -0.5], 2);
        assert_eq!(peaks, vec![0, 191, 64, 159]);
    }

    #[test]
    fn silence_spans_keep_only_the_long_enough_quiet_runs() {
        let mut samples = vec![0.0; RATE as usize];
        samples.extend(std::iter::repeat_n(0.5f32, RATE as usize));
        samples.extend(std::iter::repeat_n(0.0f32, RATE as usize / 10));
        let pcm = Pcm { sample_rate: RATE, samples };
        let spans = silences(&pcm, -50.0, 0.5);
        assert_eq!(spans.len(), 1, "{spans:?}");
        assert!((spans[0].0 - 0.0).abs() < 0.01 && (spans[0].1 - 1.0).abs() < 0.02, "{spans:?}");
        assert!(silences(&pcm, -50.0, 2.0).is_empty());
    }
}
