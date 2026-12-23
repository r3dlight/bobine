//! Oversampling around the tape saturation, so that the harmonics it creates above the audio band
//! are filtered out instead of folding back into it.
//!
//! One linear-phase filter (windowed sinc) is used on the way up and on the way down. Its length is
//! chosen so that the whole round trip delays the signal by a whole number of samples.

use std::f64::consts::PI;

/// Half the number of input samples the filter spans. The round trip delays by twice as many.
const HALF_SPAN: usize = 24;
/// Highest oversampling factor.
pub const MAX_FACTOR: usize = 8;
/// Stopband attenuation the Kaiser window is designed for, in decibels.
const ATTENUATION_DB: f64 = 90.0;

pub struct Oversampler {
    factor: usize,
    /// Input samples each upsampling phase looks at.
    span: usize,
    /// `factor` phases of `span` taps, each stored oldest sample first.
    up_taps: Vec<f64>,
    /// The last `span` inputs, written twice so that they can be read as one slice.
    up_history: Vec<f64>,
    up_position: usize,
    down_taps: Vec<f64>,
    down_history: Vec<f64>,
    down_position: usize,
}

/// Modified Bessel function of the first kind, order zero.
fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let half = x / 2.0;
    for k in 1..60 {
        term *= (half / k as f64) * (half / k as f64);
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

#[inline]
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

impl Oversampler {
    /// `factor` 1 does nothing; 2, 4 or 8 process at that many times the sample rate.
    pub fn new(factor: usize) -> Self {
        let factor = factor.clamp(1, MAX_FACTOR);
        if factor == 1 {
            return Self {
                factor,
                span: 0,
                up_taps: Vec::new(),
                up_history: Vec::new(),
                up_position: 0,
                down_taps: Vec::new(),
                down_history: Vec::new(),
                down_position: 0,
            };
        }
        // Lowpass at the original Nyquist frequency, centred on tap `middle`.
        let middle = HALF_SPAN * factor;
        let length = 2 * middle + 1;
        let beta = 0.1102 * (ATTENUATION_DB - 8.7);
        let taps: Vec<f64> = (0..length)
            .map(|n| {
                let t = n as f64 - middle as f64;
                let sinc = if t == 0.0 {
                    1.0
                } else {
                    (PI * t / factor as f64).sin() / (PI * t / factor as f64)
                };
                let r = t / middle as f64;
                let window = bessel_i0(beta * (1.0 - r * r).max(0.0).sqrt()) / bessel_i0(beta);
                sinc * window / factor as f64
            })
            .collect();
        // Exact unity gain at 0 Hz.
        let sum: f64 = taps.iter().sum();
        let taps: Vec<f64> = taps.iter().map(|tap| tap / sum).collect();

        let span = 2 * HALF_SPAN + 1;
        let mut up_taps = vec![0.0; factor * span];
        for phase in 0..factor {
            for j in 0..span {
                let n = phase + factor * j;
                if n < length {
                    // The gain of `factor` makes up for the zeros inserted between the samples.
                    up_taps[phase * span + (span - 1 - j)] = taps[n] * factor as f64;
                }
            }
        }
        Self {
            factor,
            span,
            up_taps,
            up_history: vec![0.0; 2 * span],
            up_position: 0,
            down_history: vec![0.0; 2 * length],
            down_taps: taps,
            down_position: 0,
        }
    }

    pub fn factor(&self) -> usize {
        self.factor
    }

    /// Delay of the round trip, in samples at the original rate.
    pub fn latency(&self) -> usize {
        if self.factor == 1 {
            0
        } else {
            2 * HALF_SPAN
        }
    }

    pub fn reset(&mut self) {
        self.up_history.fill(0.0);
        self.down_history.fill(0.0);
    }

    /// Takes one sample, runs `f` on each of the oversampled samples it becomes and returns one
    /// sample back at the original rate.
    #[inline]
    pub fn process(&mut self, x: f64, mut f: impl FnMut(f64) -> f64) -> f64 {
        if self.factor == 1 {
            return f(x);
        }
        let mut samples = [0.0; MAX_FACTOR];
        let samples = &mut samples[..self.factor];
        self.up(x, samples);
        for sample in samples.iter_mut() {
            *sample = f(*sample);
        }
        self.down(samples)
    }

    /// The first half of [`process`](Self::process): one sample becomes the `factor` first ones
    /// of `samples`.
    #[inline]
    pub fn up(&mut self, x: f64, samples: &mut [f64]) {
        if self.factor == 1 {
            samples[0] = x;
            return;
        }
        let span = self.span;
        self.up_history[self.up_position] = x;
        self.up_history[self.up_position + span] = x;
        self.up_position = (self.up_position + 1) % span;
        let history = &self.up_history[self.up_position..self.up_position + span];
        for (phase, sample) in samples[..self.factor].iter_mut().enumerate() {
            *sample = dot(history, &self.up_taps[phase * span..(phase + 1) * span]);
        }
    }

    /// The second half: the `factor` first of `samples` become one sample at the original rate.
    #[inline]
    pub fn down(&mut self, samples: &[f64]) -> f64 {
        if self.factor == 1 {
            return samples[0];
        }
        let length = self.down_taps.len();
        let mut output = 0.0;
        for (phase, &y) in samples[..self.factor].iter().enumerate() {
            self.down_history[self.down_position] = y;
            self.down_history[self.down_position + length] = y;
            self.down_position = (self.down_position + 1) % length;
            // The output is taken on the sample aligned with the input, which keeps the delay of
            // the round trip a whole number of samples.
            if phase == 0 {
                output = dot(
                    &self.down_history[self.down_position..self.down_position + length],
                    &self.down_taps,
                );
            }
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_gain(factor: usize, sample_rate: f64, frequency: f64) -> f64 {
        let mut oversampler = Oversampler::new(factor);
        let (mut input, mut output) = (0.0, 0.0);
        // One second is measured, a whole number of periods of every frequency tried.
        let settle = 2_000;
        for n in 0..settle + sample_rate as usize {
            let x = (2.0 * PI * frequency * n as f64 / sample_rate).sin();
            let y = oversampler.process(x, |v| v);
            if n >= settle {
                input += x * x;
                output += y * y;
            }
        }
        (output / input).sqrt()
    }

    #[test]
    fn an_impulse_comes_back_after_the_announced_delay() {
        for factor in [2, 4, 8] {
            let mut oversampler = Oversampler::new(factor);
            let latency = oversampler.latency();
            let response: Vec<f64> = (0..200)
                .map(|n| oversampler.process(if n == 0 { 1.0 } else { 0.0 }, |v| v))
                .collect();
            let (peak, value) = response
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                .unwrap();
            assert_eq!(peak, latency, "factor {factor}");
            // Not quite 1: the two filters in a row shave the last kilohertz below Nyquist.
            assert!(*value > 0.95 && *value < 1.0, "factor {factor}: {value}");
            // Symmetrical around the peak: the filter adds no phase distortion.
            for k in 1..20 {
                assert!((response[peak - k] - response[peak + k]).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn the_audio_band_passes_unchanged() {
        for factor in [2, 4] {
            for frequency in [30.0, 1_000.0, 10_000.0, 18_000.0] {
                let gain = sine_gain(factor, 48_000.0, frequency);
                assert!((gain - 1.0).abs() < 0.003, "factor {factor}, {frequency} Hz: {gain}");
            }
        }
    }

    #[test]
    fn harmonics_above_the_band_do_not_fold_back() {
        // A cube creates a third harmonic: at 15 kHz it lands on 45 kHz, which would fold to 3 kHz
        // at 48 kHz without oversampling.
        let sample_rate = 48_000.0;
        let mut oversampler = Oversampler::new(4);
        let count = 9_600;
        let output: Vec<f64> = (0..count + 1_000)
            .map(|n| {
                let x = 0.8 * (2.0 * PI * 15_000.0 * n as f64 / sample_rate).sin();
                oversampler.process(x, |v| v * v * v)
            })
            .skip(1_000)
            .collect();
        let level = |frequency: f64| {
            let (mut re, mut im) = (0.0, 0.0);
            for (n, y) in output.iter().enumerate() {
                let phase = 2.0 * PI * frequency * n as f64 / sample_rate;
                re += y * phase.cos();
                im += y * phase.sin();
            }
            2.0 * re.hypot(im) / count as f64
        };
        assert!(level(15_000.0) > 0.3);
        assert!(level(3_000.0) < 1e-4, "alias at {}", level(3_000.0));
    }

    #[test]
    fn a_factor_of_one_is_transparent() {
        let mut oversampler = Oversampler::new(1);
        assert_eq!(oversampler.latency(), 0);
        assert_eq!(oversampler.process(0.25, |v| v * 2.0), 0.5);
    }
}
