use std::collections::VecDeque;

pub(crate) const MASTER_RATE: u32 = 48_000;

pub(crate) const DECLICK_FRAMES: u64 = MASTER_RATE as u64 / 200;

const LIMIT_CEILING_DB: f64 = -1.0;

pub(crate) const LIMIT_LOOKAHEAD_FRAMES: usize = MASTER_RATE as usize / 200;

const LIMIT_RELEASE_S: f64 = 0.080;

pub(crate) struct Limiter {
    ceiling: f64,
    release: f64,
    delay: VecDeque<[f32; 2]>,
    window: VecDeque<(u64, f64)>,
    minima: VecDeque<f64>,
    minima_sum: f64,
    reduced: usize,
    envelope: f64,
    pushed: u64,
    out: VecDeque<[f32; 2]>,
}

impl Limiter {
    pub(crate) fn new() -> Self {
        Self {
            ceiling: 10f64.powf(LIMIT_CEILING_DB / 20.0),
            release: (-1.0 / (LIMIT_RELEASE_S * f64::from(MASTER_RATE))).exp(),
            delay: VecDeque::with_capacity(LIMIT_LOOKAHEAD_FRAMES + 1),
            window: VecDeque::new(),
            minima: VecDeque::with_capacity(LIMIT_LOOKAHEAD_FRAMES + 1),
            minima_sum: 0.0,
            reduced: 0,
            envelope: 1.0,
            pushed: 0,
            out: VecDeque::new(),
        }
    }

    pub(crate) fn ready(&self) -> usize {
        self.out.len()
    }

    pub(crate) fn pop(&mut self, frames: usize, out: &mut Vec<f32>) {
        for frame in self.out.drain(..frames) {
            out.extend_from_slice(&frame);
        }
    }

    pub(crate) fn push(&mut self, frame: [f32; 2]) {
        let peak = f64::from(frame[0].abs().max(frame[1].abs()));
        let needed = if peak > self.ceiling { self.ceiling / peak } else { 1.0 };
        let index = self.pushed;
        self.pushed += 1;
        while self.window.back().is_some_and(|&(_, gain)| gain >= needed) {
            self.window.pop_back();
        }
        self.window.push_back((index, needed));
        let lookahead = LIMIT_LOOKAHEAD_FRAMES as u64;
        while self.window.front().is_some_and(|&(at, _)| at + lookahead < index) {
            self.window.pop_front();
        }
        self.delay.push_back(frame);
        let minimum = self.window.front().map_or(1.0, |&(_, gain)| gain);
        self.minima.push_back(minimum);
        self.minima_sum += minimum;
        if minimum < 1.0 {
            self.reduced += 1;
        }
        if self.minima.len() > LIMIT_LOOKAHEAD_FRAMES + 1
            && let Some(old) = self.minima.pop_front()
        {
            self.minima_sum -= old;
            if old < 1.0 {
                self.reduced -= 1;
            }
        }
        if self.reduced == 0 {
            self.minima_sum = self.minima.len() as f64;
        }
        if index < lookahead {
            return;
        }
        let target = if self.reduced == 0 { 1.0 } else { self.minima_sum / (LIMIT_LOOKAHEAD_FRAMES + 1) as f64 };
        self.envelope = if target < self.envelope { target } else { target - (target - self.envelope) * self.release };
        let Some([left, right]) = self.delay.pop_front() else {
            return;
        };
        if self.envelope >= 1.0 {
            self.out.push_back([left, right]);
            return;
        }
        let ceiling = self.ceiling as f32;
        let gain = self.envelope as f32;
        self.out.push_back([(left * gain).clamp(-ceiling, ceiling), (right * gain).clamp(-ceiling, ceiling)]);
    }
}

pub(crate) fn declick(played: u64, fade_in: bool, left: u64) -> f32 {
    let mut gain = 1.0;
    if fade_in && played < DECLICK_FRAMES {
        gain = played as f32 / DECLICK_FRAMES as f32;
    }
    if left < DECLICK_FRAMES {
        gain *= left as f32 / DECLICK_FRAMES as f32;
    }
    gain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loud_sound_from_the_first_frame_is_turned_down_rather_than_clipped() {
        let mut limiter = Limiter::new();
        let input: Vec<f32> =
            (0..2000).map(|frame| 1.5 * (std::f32::consts::TAU * frame as f32 / 48.0).sin()).collect();
        for &sample in &input {
            limiter.push([sample, sample]);
        }
        let mut out = Vec::new();
        limiter.pop(limiter.ready(), &mut out);
        let gain = limiter.ceiling as f32 / 1.5;
        for frame in 12..480 {
            let expected = input[frame] * gain;
            assert!((out[frame * 2] - expected).abs() < 1e-3, "frame {frame}: {} against {expected}", out[frame * 2]);
        }
    }

    #[test]
    fn declick_ramps_both_cut_edges_over_five_milliseconds() {
        assert_eq!(declick(0, true, 1_000), 0.0);
        assert_eq!(declick(120, true, 1_000), 0.5);
        assert_eq!(declick(0, false, 1_000), 1.0);
        assert_eq!(declick(1_000, true, 0), 0.0);
        assert_eq!(declick(1_000, false, 120), 0.5);
    }
}
