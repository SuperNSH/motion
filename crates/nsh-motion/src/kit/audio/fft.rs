use std::f32::consts::PI;

pub(super) const SIZE: usize = 2048;
pub(super) const BINS: usize = SIZE / 2 + 1;

const HALF: usize = SIZE / 2;

pub(super) struct Spectrum {
    window: Vec<f32>,
    twiddles: Vec<(f32, f32)>,
    unpack: Vec<(f32, f32)>,
    reversed: Vec<usize>,
    re: Vec<f32>,
    im: Vec<f32>,
}

impl Spectrum {
    pub(super) fn new() -> Self {
        let bits = HALF.trailing_zeros();
        let turn = |k: usize, size: usize| 2.0 * PI * k as f32 / size as f32;
        let mut twiddles = Vec::with_capacity(HALF - 1);
        let mut size = 2;
        while size <= HALF {
            twiddles.extend((0..size / 2).map(|k| (turn(k, size).cos(), turn(k, size).sin())));
            size *= 2;
        }
        Self {
            window: (0..SIZE).map(|n| 0.5 - 0.5 * turn(n, SIZE).cos()).collect(),
            twiddles,
            unpack: (0..=HALF).map(|k| (turn(k, SIZE).cos(), turn(k, SIZE).sin())).collect(),
            reversed: (0..HALF).map(|n| n.reverse_bits() >> (usize::BITS - bits)).collect(),
            re: vec![0.0; HALF],
            im: vec![0.0; HALF],
        }
    }

    pub(super) fn amplitudes(&mut self, samples: &[f32], out: &mut [f32]) {
        let sample = |n: usize| samples.get(n).copied().unwrap_or(0.0);
        for (n, &position) in self.reversed.iter().enumerate() {
            self.re[position] = sample(2 * n) * self.window[2 * n];
            self.im[position] = sample(2 * n + 1) * self.window[2 * n + 1];
        }
        let mut size = 2;
        while size <= HALF {
            let half = size / 2;
            let twiddles = &self.twiddles[half - 1..size - 1];
            for start in (0..HALF).step_by(size) {
                for (k, &(cos, sin)) in twiddles.iter().enumerate() {
                    let (a, b) = (start + k, start + k + half);
                    let real = self.re[b] * cos + self.im[b] * sin;
                    let imaginary = self.im[b] * cos - self.re[b] * sin;
                    self.re[b] = self.re[a] - real;
                    self.im[b] = self.im[a] - imaginary;
                    self.re[a] += real;
                    self.im[a] += imaginary;
                }
            }
            size *= 2;
        }
        let scale = 4.0 / SIZE as f32;
        for (bin, slot) in out.iter_mut().take(BINS).enumerate() {
            let (front, back) = (bin % HALF, (HALF - bin) % HALF);
            let (zr, zi, cr, ci) = (self.re[front], self.im[front], self.re[back], -self.im[back]);
            let (even_re, even_im) = (0.5 * (zr + cr), 0.5 * (zi + ci));
            let (odd_re, odd_im) = (0.5 * (zi - ci), -0.5 * (zr - cr));
            let (cos, sin) = self.unpack[bin];
            let real = even_re + cos * odd_re + sin * odd_im;
            let imaginary = even_im + cos * odd_im - sin * odd_re;
            *slot = real.hypot(imaginary) * scale;
        }
    }
}

pub(super) fn fill_window(samples: &[f32], start: i64, out: &mut [f32]) {
    for (n, slot) in out.iter_mut().enumerate() {
        let index = start + n as i64;
        *slot = usize::try_from(index).ok().and_then(|index| samples.get(index)).copied().unwrap_or(0.0);
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI as PI64;

    use super::*;

    #[test]
    fn a_sine_on_a_bin_reads_its_amplitude() {
        let bin = 100;
        let samples: Vec<f32> =
            (0..SIZE).map(|n| 0.5 * (2.0 * PI * bin as f32 * n as f32 / SIZE as f32).sin()).collect();
        let mut out = vec![0.0; BINS];
        Spectrum::new().amplitudes(&samples, &mut out);
        assert!((out[bin] - 0.5).abs() < 0.005, "{}", out[bin]);
        assert!(out[bin + 20] < 1e-3, "{}", out[bin + 20]);
    }

    #[test]
    fn the_transform_matches_a_direct_sum() {
        let samples: Vec<f32> = (0..SIZE).map(|n| ((n * 7919) % 1000) as f32 / 1000.0 - 0.5).collect();
        let mut out = vec![0.0; BINS];
        Spectrum::new().amplitudes(&samples, &mut out);
        for bin in [0usize, 1, 37, 512, 1024] {
            let (mut real, mut imaginary) = (0f64, 0f64);
            for (n, &sample) in samples.iter().enumerate() {
                let window = 0.5 - 0.5 * (2.0 * PI64 * n as f64 / SIZE as f64).cos();
                let angle = 2.0 * PI64 * bin as f64 * n as f64 / SIZE as f64;
                real += f64::from(sample) * window * angle.cos();
                imaginary -= f64::from(sample) * window * angle.sin();
            }
            let expected = 4.0 * real.hypot(imaginary) / SIZE as f64;
            assert!((f64::from(out[bin]) - expected).abs() < 1e-3, "bin {bin}: {} vs {expected}", out[bin]);
        }
    }
}
