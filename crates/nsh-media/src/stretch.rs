use std::{collections::VecDeque, f32::consts::PI};

use crate::MediaError;

type Pull<'a> = dyn FnMut() -> Result<Option<[f32; 2]>, MediaError> + 'a;

const FRAME: usize = 1024;
const HOP: usize = FRAME / 2;
const SEEK: i64 = 192;

pub(crate) struct Stretch {
    varispeed: Option<Varispeed>,
    tempo: Option<Tempo>,
}

impl Stretch {
    pub(crate) fn new(varispeed: f64, tempo: f64) -> Option<Self> {
        let varispeed = (varispeed != 1.0).then(|| Varispeed::new(varispeed));
        let tempo = (tempo != 1.0).then(|| Tempo::new(tempo));
        (varispeed.is_some() || tempo.is_some()).then_some(Self { varispeed, tempo })
    }

    pub(crate) fn reset(&mut self) {
        if let Some(varispeed) = &mut self.varispeed {
            *varispeed = Varispeed::new(varispeed.step);
        }
        if let Some(tempo) = &mut self.tempo {
            *tempo = Tempo::new(tempo.ratio);
        }
    }

    pub(crate) fn next(&mut self, pull: &mut Pull<'_>) -> Result<Option<[f32; 2]>, MediaError> {
        match (&mut self.varispeed, &mut self.tempo) {
            (Some(varispeed), Some(tempo)) => tempo.next(&mut || varispeed.next(pull)),
            (Some(varispeed), None) => varispeed.next(pull),
            (None, Some(tempo)) => tempo.next(pull),
            (None, None) => pull(),
        }
    }
}

struct Varispeed {
    step: f64,
    history: VecDeque<[f32; 2]>,
    base: u64,
    read: u64,
    ended: bool,
    written: u64,
}

impl Varispeed {
    fn new(step: f64) -> Self {
        Self { step, history: VecDeque::new(), base: 0, read: 0, ended: false, written: 0 }
    }

    fn next(&mut self, pull: &mut Pull<'_>) -> Result<Option<[f32; 2]>, MediaError> {
        let position = self.written as f64 * self.step;
        let whole = position.floor() as u64;
        let fraction = (position - whole as f64) as f32;
        while !self.ended && self.read <= whole + 2 {
            match pull()? {
                Some(frame) => {
                    self.history.push_back(frame);
                    self.read += 1;
                }
                None => self.ended = true,
            }
        }
        if whole >= self.read {
            return Ok(None);
        }
        while self.base + 1 < whole && !self.history.is_empty() {
            self.history.pop_front();
            self.base += 1;
        }
        let at = |index: i64| -> [f32; 2] {
            if index < self.base as i64 || index >= self.read as i64 {
                [0.0; 2]
            } else {
                self.history[(index - self.base as i64) as usize]
            }
        };
        let whole = whole as i64;
        let (p0, p1, p2, p3) = (at(whole - 1), at(whole), at(whole + 1), at(whole + 2));
        let mut out = [0.0f32; 2];
        for channel in 0..2 {
            let (a, b, c, d) = (p0[channel], p1[channel], p2[channel], p3[channel]);
            let t = fraction;
            out[channel] = b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)));
        }
        self.written += 1;
        Ok(Some(out))
    }
}

struct Tempo {
    ratio: f64,
    window: Vec<f32>,
    input: VecDeque<[f32; 2]>,
    input_base: i64,
    available: i64,
    pad: i64,
    ended: bool,
    frame: u64,
    previous: Option<i64>,
    sum: Vec<[f32; 2]>,
    ready: VecDeque<[f32; 2]>,
    dropped: usize,
    finished: bool,
}

impl Tempo {
    fn new(ratio: f64) -> Self {
        let window = (0..FRAME).map(|index| 0.5 - 0.5 * (2.0 * PI * index as f32 / FRAME as f32).cos()).collect();
        let pad = (HOP as f64 * ratio).round() as i64;
        Self {
            ratio,
            window,
            input: VecDeque::new(),
            input_base: 0,
            available: pad,
            pad,
            ended: false,
            frame: 0,
            previous: None,
            sum: vec![[0.0; 2]; FRAME],
            ready: VecDeque::new(),
            dropped: 0,
            finished: false,
        }
    }

    fn next(&mut self, pull: &mut Pull<'_>) -> Result<Option<[f32; 2]>, MediaError> {
        loop {
            if let Some(frame) = self.ready.pop_front() {
                return Ok(Some(frame));
            }
            if self.finished {
                return Ok(None);
            }
            self.step(pull)?;
        }
    }

    fn sample(&self, index: i64) -> [f32; 2] {
        if index < self.pad {
            return [0.0; 2];
        }
        let offset = index - self.pad - self.input_base;
        if offset < 0 || offset >= self.input.len() as i64 {
            return [0.0; 2];
        }
        self.input[offset as usize]
    }

    fn fill(&mut self, upto: i64, pull: &mut Pull<'_>) -> Result<(), MediaError> {
        while !self.ended && self.available < upto {
            match pull()? {
                Some(frame) => {
                    self.input.push_back(frame);
                    self.available += 1;
                }
                None => self.ended = true,
            }
        }
        Ok(())
    }

    fn step(&mut self, pull: &mut Pull<'_>) -> Result<(), MediaError> {
        let nominal = (self.frame as f64 * HOP as f64 * self.ratio).round() as i64;
        self.fill(nominal + FRAME as i64 + SEEK, pull)?;
        if self.ended && nominal >= self.available {
            let tail: Vec<[f32; 2]> = self.sum[..HOP].to_vec();
            self.emit(&tail);
            self.finished = true;
            return Ok(());
        }
        let position = match self.previous {
            None => nominal,
            Some(previous) => self.best_offset(nominal, previous + HOP as i64),
        };
        for index in 0..FRAME {
            let [left, right] = self.sample(position + index as i64);
            let weight = self.window[index];
            self.sum[index][0] += weight * left;
            self.sum[index][1] += weight * right;
        }
        let done: Vec<[f32; 2]> = self.sum[..HOP].to_vec();
        self.emit(&done);
        self.sum.copy_within(HOP.., 0);
        self.sum[FRAME - HOP..].fill([0.0; 2]);
        self.previous = Some(position);
        self.frame += 1;
        let next_nominal = (self.frame as f64 * HOP as f64 * self.ratio).round() as i64;
        let keep_from = (next_nominal - SEEK).min(position + HOP as i64) - self.pad;
        while self.input_base < keep_from && !self.input.is_empty() {
            self.input.pop_front();
            self.input_base += 1;
        }
        Ok(())
    }

    fn best_offset(&self, nominal: i64, natural: i64) -> i64 {
        let mono = |index: i64| {
            let [left, right] = self.sample(index);
            left + right
        };
        let mut best = (f32::NEG_INFINITY, nominal);
        for shift in -SEEK..=SEEK {
            let candidate = nominal + shift;
            if candidate < 0 {
                continue;
            }
            let score: f32 =
                (0..HOP as i64).step_by(2).map(|index| mono(candidate + index) * mono(natural + index)).sum();
            if score > best.0 {
                best = (score, candidate);
            }
        }
        best.1
    }

    fn emit(&mut self, frames: &[[f32; 2]]) {
        for &frame in frames {
            if self.dropped < HOP {
                self.dropped += 1;
            } else {
                self.ready.push_back(frame);
            }
        }
    }
}
