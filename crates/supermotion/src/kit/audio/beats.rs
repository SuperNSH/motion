use super::fft::{BINS, SIZE, Spectrum, fill_window};

const HOP: usize = 256;
const TEMPO_MIN_BPM: f64 = 60.0;
const TEMPO_MAX_BPM: f64 = 180.0;
const TEMPO_PRIOR_BPM: f64 = 120.0;
const TEMPO_PRIOR_OCTAVES: f64 = 1.0;
const OCTAVE_RATIO: f64 = 0.9;
const FLUX_LOW_HZ: f64 = 30.0;
const FLUX_HIGH_HZ: f64 = 8000.0;
const COMPRESSION: f32 = 1000.0;
const AUDIBLE_POWER: f32 = 1e-5;
const TRACKING_WEIGHT: f64 = 100.0;
const REFINE_WINDOW: usize = 256;
const REFINE_HOP: usize = 64;
const REFINE_BEFORE_SECONDS: f64 = 0.06;
const REFINE_AFTER_SECONDS: f64 = 0.06;
const ONSET_THRESHOLD: f32 = 0.1;
const ONSET_WINDOW: usize = 8;
const ONSET_MIN_GAP_SECONDS: f64 = 0.05;

pub(super) struct Beats {
    pub(super) bpm: f64,
    pub(super) times: Vec<f64>,
}

pub(crate) fn onsets(samples: &[f32], rate: u32) -> Vec<f64> {
    let envelope = onset_envelope(samples, rate);
    let flux = &envelope.flux;
    let min_gap = (ONSET_MIN_GAP_SECONDS * f64::from(rate) / HOP as f64).ceil() as usize;
    let mut frames: Vec<usize> = Vec::new();
    for (frame, &value) in flux.iter().enumerate() {
        let before = frame.checked_sub(1).map_or(0.0, |earlier| flux[earlier]);
        let after = flux.get(frame + 1).copied().unwrap_or(0.0);
        let around = &flux[frame.saturating_sub(ONSET_WINDOW)..(frame + ONSET_WINDOW + 1).min(flux.len())];
        let local = around.iter().sum::<f32>() / around.len() as f32;
        let peak = value >= before && value >= after && value > ONSET_THRESHOLD && value > local + ONSET_THRESHOLD;
        if envelope.audible[frame] && peak && frames.last().is_none_or(|&last| frame - last >= min_gap) {
            frames.push(frame);
        }
    }
    let times: Vec<f64> = frames.iter().map(|&frame| frame as f64 * HOP as f64 / f64::from(rate)).collect();
    refine(samples, rate, &times)
}

pub(super) fn track(samples: &[f32], rate: u32) -> Beats {
    let frame_rate = f64::from(rate) / HOP as f64;
    let onsets = onset_envelope(samples, rate);
    let Some(period) = tempo_period(&onsets.flux, frame_rate) else {
        return Beats { bpm: 0.0, times: Vec::new() };
    };
    let frames = track_beats(&onsets, period);
    let times: Vec<f64> = frames.iter().map(|&frame| frame as f64 * HOP as f64 / f64::from(rate)).collect();
    Beats { bpm: 60.0 * frame_rate / period, times: refine(samples, rate, &times) }
}

struct Onsets {
    flux: Vec<f32>,
    audible: Vec<bool>,
}

fn onset_envelope(samples: &[f32], rate: u32) -> Onsets {
    let bin_hz = f64::from(rate) / SIZE as f64;
    let low = (FLUX_LOW_HZ / bin_hz).ceil() as usize;
    let high = ((FLUX_HIGH_HZ / bin_hz).floor() as usize).min(BINS - 1);
    let frames = samples.len().div_ceil(HOP);
    let mut spectrum = Spectrum::new();
    let mut window = vec![0f32; SIZE];
    let mut amplitudes = vec![0f32; BINS];
    let mut previous = vec![0f32; BINS];
    let mut flux = Vec::with_capacity(frames);
    let mut audible = Vec::with_capacity(frames);
    for frame in 0..frames {
        fill_window(samples, (frame * HOP) as i64 - (SIZE / 2) as i64, &mut window);
        let power = window.iter().map(|sample| sample * sample).sum::<f32>() / SIZE as f32;
        audible.push(power >= AUDIBLE_POWER);
        spectrum.amplitudes(&window, &mut amplitudes);
        let rise: f32 = (low..=high)
            .map(|bin| {
                let compressed = (1.0 + COMPRESSION * amplitudes[bin]).ln();
                let rise = (compressed - previous[bin]).max(0.0);
                previous[bin] = compressed;
                rise
            })
            .sum();
        flux.push(rise);
    }
    let largest = flux.iter().copied().fold(0f32, f32::max);
    if largest > 0.0 {
        flux.iter_mut().for_each(|onset| *onset /= largest);
    }
    Onsets { flux, audible }
}

fn tempo_period(onsets: &[f32], frame_rate: f64) -> Option<f64> {
    let count = onsets.len();
    if count == 0 {
        return None;
    }
    let mean = onsets.iter().map(|&onset| f64::from(onset)).sum::<f64>() / count as f64;
    let centred: Vec<f64> = onsets.iter().map(|&onset| f64::from(onset) - mean).collect();
    let min_lag = (frame_rate * 60.0 / TEMPO_MAX_BPM).floor() as usize;
    let max_lag = (frame_rate * 60.0 / TEMPO_MIN_BPM).ceil() as usize;
    if count <= 2 * max_lag {
        return None;
    }
    let correlation = |lag: usize| {
        let pairs = count - lag;
        let sum: f64 = centred[..pairs].iter().zip(&centred[lag..]).map(|(a, b)| a * b).sum();
        (sum / pairs as f64).max(0.0)
    };
    let prior = |lag: usize| {
        let bpm = 60.0 * frame_rate / lag as f64;
        (-0.5 * ((bpm / TEMPO_PRIOR_BPM).log2() / TEMPO_PRIOR_OCTAVES).powi(2)).exp()
    };
    let raw: Vec<f64> = (min_lag..=max_lag).map(correlation).collect();
    let scores: Vec<f64> = (min_lag..=max_lag).zip(&raw).map(|(lag, value)| value * prior(lag)).collect();
    let (mut best, &peak) = scores
        .iter()
        .enumerate()
        .fold((0, &0.0), |best, (index, value)| if *value > *best.1 { (index, value) } else { best });
    if peak <= 0.0 {
        return None;
    }
    let half = ((min_lag + best) as f64 / 2.0 + 0.5).floor() as usize;
    if (min_lag..=max_lag).contains(&half) {
        let faster = half.saturating_sub(1).max(min_lag)..=(half + 1).min(max_lag);
        if let Some(fast) = faster.max_by(|&a, &b| raw[a - min_lag].total_cmp(&raw[b - min_lag]))
            && raw[fast - min_lag] >= OCTAVE_RATIO * raw[best]
        {
            best = fast - min_lag;
        }
    }
    let mut lag = (min_lag + best) as f64;
    if best > 0 && best + 1 < scores.len() {
        let (left, centre, right) = (scores[best - 1], scores[best], scores[best + 1]);
        let curvature = left - 2.0 * centre + right;
        if curvature < 0.0 {
            lag += (0.5 * (left - right) / curvature).clamp(-0.5, 0.5);
        }
    }
    Some(lag)
}

fn track_beats(onsets: &Onsets, period: f64) -> Vec<usize> {
    const NONE: usize = usize::MAX;
    let count = onsets.flux.len();
    let min_gap = (period / 2.0).ceil() as usize;
    let max_gap = (2.0 * period).floor() as usize;
    let penalty: Vec<f64> = (min_gap..=max_gap)
        .map(|gap| {
            let deviation = (gap as f64 / period).ln();
            TRACKING_WEIGHT * deviation * deviation
        })
        .collect();
    let mut score = vec![f64::NEG_INFINITY; count];
    let mut previous = vec![NONE; count];
    for frame in 0..count {
        if !onsets.audible[frame] {
            continue;
        }
        let mut best = (0f64, NONE);
        for (gap, cost) in (min_gap..=max_gap).zip(&penalty) {
            let Some(earlier) = frame.checked_sub(gap) else { break };
            let candidate = score[earlier] - cost;
            if candidate > best.0 {
                best = (candidate, earlier);
            }
        }
        score[frame] = f64::from(onsets.flux[frame]) + best.0;
        previous[frame] = best.1;
    }
    let finite = score.iter().copied().enumerate().filter(|(_, value)| value.is_finite());
    let Some((mut frame, _)) = finite.reduce(|best, candidate| if candidate.1 > best.1 { candidate } else { best })
    else {
        return Vec::new();
    };
    let mut beats = vec![frame];
    while previous[frame] != NONE {
        frame = previous[frame];
        beats.push(frame);
    }
    beats.reverse();
    beats
}

fn refine(samples: &[f32], rate: u32, times: &[f64]) -> Vec<f64> {
    let rate = f64::from(rate);
    let Some(last_window) = samples.len().checked_sub(REFINE_WINDOW) else {
        return times.to_vec();
    };
    let last = (last_window / REFINE_HOP) as f64;
    let mut levels = vec![None; last_window / REFINE_HOP + 1];
    let mut decibels = |index: usize| {
        *levels[index].get_or_insert_with(|| {
            let start = index * REFINE_HOP;
            let power = samples[start..start + REFINE_WINDOW].iter().map(|&s| f64::from(s * s)).sum::<f64>()
                / REFINE_WINDOW as f64;
            10.0 * (power + 1e-12).log10()
        })
    };
    let mut gain = |index: usize| decibels(index) - decibels(index - 1);
    let window_end = |index: usize| (index * REFINE_HOP + REFINE_WINDOW) as f64 / rate;
    times
        .iter()
        .map(|&time| {
            let first = ((time - REFINE_BEFORE_SECONDS) * rate - REFINE_WINDOW as f64) / REFINE_HOP as f64;
            let end = ((time + REFINE_AFTER_SECONDS) * rate - REFINE_WINDOW as f64) / REFINE_HOP as f64;
            let first = first.ceil().max(1.0);
            let end = end.floor().min(last);
            if end < first {
                return time;
            }
            let (first, end) = (first as usize, end as usize);
            match (first..=end).map(|index| (index, gain(index))).max_by(|a, b| a.1.total_cmp(&b.1)) {
                Some((index, rise)) if rise > 0.0 => window_end(index),
                _ => time,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;

    const RATE: u32 = 22_050;

    fn clicks(bpm: f64, seconds: f64) -> Vec<f32> {
        let mut samples = vec![0f32; (seconds * f64::from(RATE)) as usize];
        let interval = 60.0 / bpm * f64::from(RATE);
        let mut at = 0.0;
        while at < samples.len() as f64 {
            let start = at.round() as usize;
            for offset in 0..220.min(samples.len() - start) {
                let t = offset as f32 / RATE as f32;
                samples[start + offset] += 0.9 * (2.0 * PI * 1000.0 * t).sin() * (-t * 400.0).exp();
            }
            at += interval;
        }
        samples
    }

    #[test]
    fn a_click_track_gives_its_tempo_and_lands_its_beats_on_the_clicks() {
        let beats = track(&clicks(120.0, 10.0), RATE);
        assert!((beats.bpm - 120.0).abs() < 0.5, "{} BPM", beats.bpm);
        for click in (2..18).map(|k| f64::from(k) * 0.5) {
            let nearest = beats.times.iter().map(|time| (time - click).abs()).fold(f64::INFINITY, f64::min);
            assert!(nearest < 0.01, "no beat within 10 ms of the click at {click} s: {nearest}");
        }
    }

    #[test]
    fn a_click_at_the_very_start_is_a_beat_at_zero() {
        let beats = track(&clicks(120.0, 10.0), RATE);
        assert!(beats.times.first().is_some_and(|&time| time < 0.01), "{:?}", beats.times.first());
    }

    #[test]
    fn fast_click_tracks_keep_their_tempo() {
        for bpm in [150.0, 170.0, 180.0] {
            let beats = track(&clicks(bpm, 10.0), RATE);
            assert!((beats.bpm - bpm).abs() < 1.0, "{bpm} BPM read as {}", beats.bpm);
        }
    }

    #[test]
    fn a_silent_gap_ends_the_beats() {
        let mut samples = clicks(120.0, 4.0);
        samples.resize(RATE as usize * 6, 0.0);
        let beats = track(&samples, RATE);
        assert!(!beats.times.is_empty());
        assert!(beats.times.iter().all(|&time| time < 4.0), "{:?}", beats.times);
    }

    #[test]
    fn every_click_is_one_onset_at_its_start() {
        let found = onsets(&clicks(120.0, 4.0), RATE);
        assert_eq!(found.len(), 8, "{found:?}");
        for (onset, click) in found.iter().zip((0..8).map(|k| f64::from(k) * 0.5)) {
            assert!((onset - click).abs() < 0.015, "{onset} for the click at {click}");
        }
        assert!(onsets(&vec![0f32; RATE as usize], RATE).is_empty());
    }

    #[test]
    fn silence_has_no_tempo_and_no_beats() {
        let beats = track(&vec![0f32; RATE as usize * 4], RATE);
        assert_eq!(beats.bpm, 0.0);
        assert!(beats.times.is_empty());
    }
}
