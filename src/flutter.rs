//! Wow and flutter: the tape never runs at a perfectly steady speed. The signal goes through a
//! short delay whose length wanders, which bends the pitch by a few hundredths of a percent.

use std::f64::consts::{PI, TAU};

/// Delay around which the modulation happens, in seconds. It is part of the plugin latency.
pub const BASE_DELAY_SECONDS: f64 = 0.002;

/// Slow components (wow) then fast ones (flutter): frequency in hertz at 15 ips, and peak speed
/// deviation with the control at 100 %.
const COMPONENTS: [(f64, f64); 4] = [(0.55, 0.0015), (1.3, 0.0008), (7.3, 0.0006), (11.7, 0.0003)];
/// Peak of the random drift added to them, in seconds of delay.
const DRIFT_SECONDS: f64 = 0.000_08;

/// The speed error of the transport, shared by every track of the tape.
pub struct Transport {
    sample_rate: f64,
    phases: [f64; 4],
    seed: u32,
    drift: [f64; 2],
}

impl Transport {
    pub fn new(sample_rate: f64) -> Self {
        Self {
            sample_rate,
            // Arbitrary starting points, so that the components do not all start in step.
            phases: [0.0, 0.31, 0.62, 0.17],
            seed: 0x2545_F491,
            drift: [0.0; 2],
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new(self.sample_rate);
    }

    /// Delay for the next sample, in samples. `amount` is the control (0 to 1); `rate` and `depth`
    /// depend on the tape speed.
    #[inline]
    pub fn next(&mut self, amount: f64, rate: f64, depth: f64) -> f64 {
        let base = (BASE_DELAY_SECONDS * self.sample_rate).round();
        let mut offset = 0.0;
        for (phase, (frequency, deviation)) in self.phases.iter_mut().zip(COMPONENTS) {
            let frequency = frequency * rate;
            *phase += frequency / self.sample_rate;
            *phase -= phase.floor();
            // A delay swinging by `a` at `f` hertz bends the speed by `a·2π·f`.
            offset += deviation / (TAU * frequency) * (*phase * TAU).sin();
        }
        // Noise smoothed twice below 1 Hz, brought back to about ±1.
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        let noise = self.seed as f64 / u32::MAX as f64 * 2.0 - 1.0;
        let smoothing = TAU * 0.7 / self.sample_rate;
        self.drift[0] += smoothing * (noise - self.drift[0]);
        self.drift[1] += smoothing * (self.drift[0] - self.drift[1]);
        let drift = (self.drift[1] / (0.5 * smoothing).sqrt() * 1.2).clamp(-2.0, 2.0);
        offset += DRIFT_SECONDS * drift;

        // The delay stays far enough from both ends of the line for the interpolation.
        let limit = (base - (HALF_TAPS + 1) as f64).max(0.0);
        let swing = (amount * depth * offset * self.sample_rate).clamp(-limit, limit);
        base + swing
    }
}

/// Half the number of samples a fractional delay is interpolated over.
pub const HALF_TAPS: usize = 24;
/// Fractions of a sample the interpolation filters are tabulated for; the filter for a fraction in
/// between is a blend of its two neighbours.
const PHASES: usize = 64;
/// Attenuation the Kaiser window of the filters is designed for, in decibels.
const INTERPOLATION_DB: f64 = 70.0;

/// Modified Bessel function of the first kind, order zero.
fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..60 {
        term *= (x / 2.0 / k as f64).powi(2);
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

/// Filters that read a delay line between two samples: windowed sincs, long enough to stay flat up
/// to 20 kHz at 44.1 kHz whatever the fraction. A shorter polynomial would dull the highs between
/// the samples and leave them alone on the samples, which the wandering delay of the transport
/// turns into a flutter of their level.
pub struct Interpolator {
    /// `PHASES + 1` filters of `2 * HALF_TAPS` taps, the oldest sample first.
    taps: Vec<f64>,
}

impl Interpolator {
    pub fn new() -> Self {
        let beta = 0.1102 * (INTERPOLATION_DB - 8.7);
        let mut taps = Vec::with_capacity((PHASES + 1) * 2 * HALF_TAPS);
        for phase in 0..=PHASES {
            let fraction = phase as f64 / PHASES as f64;
            let row: Vec<f64> = (0..2 * HALF_TAPS)
                .map(|tap| {
                    // Distance, in samples, from the point being read to this sample.
                    let t = HALF_TAPS as f64 - tap as f64 - fraction;
                    let sinc = if t.abs() < 1e-12 {
                        1.0
                    } else {
                        (PI * t).sin() / (PI * t)
                    };
                    let r = t / HALF_TAPS as f64;
                    sinc * bessel_i0(beta * (1.0 - r * r).max(0.0).sqrt()) / bessel_i0(beta)
                })
                .collect();
            // Exact unity gain at 0 Hz.
            let sum: f64 = row.iter().sum();
            taps.extend(row.iter().map(|tap| tap / sum));
        }
        Self { taps }
    }
}

impl Default for Interpolator {
    fn default() -> Self {
        Self::new()
    }
}

/// The delay itself, one per track.
pub struct DelayLine {
    /// Every sample is written twice, `length` apart, so that any run of samples is one slice.
    buffer: Vec<f64>,
    length: usize,
    position: usize,
}

impl DelayLine {
    /// Holds at least `capacity` samples: delays up to `capacity` can be read.
    pub fn new(capacity: usize) -> Self {
        let length = (capacity + HALF_TAPS + 1).next_power_of_two().max(4 * HALF_TAPS);
        Self {
            buffer: vec![0.0; 2 * length],
            length,
            position: 0,
        }
    }

    pub fn reset(&mut self) {
        self.buffer.fill(0.0);
    }

    #[inline]
    pub fn push(&mut self, x: f64) {
        self.position = (self.position + 1) & (self.length - 1);
        self.buffer[self.position] = x;
        self.buffer[self.position + self.length] = x;
    }

    /// The sample pushed `delay` samples ago (0 is the last one). A whole delay returns the sample
    /// itself; a fractional one is interpolated and must be at least [`HALF_TAPS`].
    #[inline]
    pub fn read(&self, interpolator: &Interpolator, delay: f64) -> f64 {
        let whole = delay.floor();
        let fraction = delay - whole;
        let index = self.position.wrapping_sub(whole as usize);
        if fraction == 0.0 {
            return self.buffer[index & (self.length - 1)];
        }
        let phase = fraction * PHASES as f64;
        let row = (phase as usize).min(PHASES - 1);
        let blend = phase - row as f64;
        let span = 2 * HALF_TAPS;
        let (near, far) = interpolator.taps[row * span..(row + 2) * span].split_at(span);
        // The oldest sample the filter looks at, and the run that starts there.
        let oldest = index.wrapping_sub(HALF_TAPS) & (self.length - 1);
        let samples = &self.buffer[oldest..oldest + span];
        // Four sums side by side, which the processor can run at once.
        let mut sums = [0.0; 4];
        let (samples, near, far) = (
            samples.as_chunks::<4>().0,
            near.as_chunks::<4>().0,
            far.as_chunks::<4>().0,
        );
        for ((x, a), b) in samples.iter().zip(near).zip(far) {
            for k in 0..4 {
                sums[k] += x[k] * (a[k] + blend * (b[k] - a[k]));
            }
        }
        (sums[0] + sums[1]) + (sums[2] + sums[3])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_delay_returns_the_exact_sample() {
        let interpolator = Interpolator::new();
        let mut line = DelayLine::new(100);
        for n in 0..300 {
            line.push(n as f64);
            if n >= 100 {
                assert_eq!(line.read(&interpolator, 0.0), n as f64);
                assert_eq!(line.read(&interpolator, 1.0), (n - 1) as f64);
                assert_eq!(line.read(&interpolator, 100.0), (n - 100) as f64);
            }
        }
    }

    #[test]
    fn a_fractional_delay_falls_between_the_samples() {
        let interpolator = Interpolator::new();
        let mut line = DelayLine::new(64);
        for n in 0..200 {
            line.push(n as f64 * 0.5);
        }
        // A ramp is followed, up to the last sample that was pushed.
        assert!((line.read(&interpolator, 30.25) - (199.0 - 30.25) * 0.5).abs() < 1e-3);
        assert!((line.read(&interpolator, 33.9) - (199.0 - 33.9) * 0.5).abs() < 1e-3);
        assert!((line.read(&interpolator, 63.999) - (199.0 - 63.999) * 0.5).abs() < 1e-3);
        assert!((line.read(&interpolator, HALF_TAPS as f64 - 0.5) - (199.5 - HALF_TAPS as f64) * 0.5).abs() < 1e-3);
    }

    /// Gain and delay error (in samples) of a read at `delay` for a sine at `frequency`.
    fn read_of_a_sine(interpolator: &Interpolator, sample_rate: f64, frequency: f64, delay: f64) -> (f64, f64) {
        let mut line = DelayLine::new(128);
        let (mut re, mut im) = (0.0, 0.0);
        let count = 4_800;
        let w = TAU * frequency / sample_rate;
        for n in 0..200 + count {
            line.push((w * n as f64).sin());
            if n >= 200 {
                // Against the sine the line would give with an ideal delay.
                let ideal = w * (n as f64 - delay);
                let y = line.read(interpolator, delay);
                re += y * ideal.sin();
                im += y * ideal.cos();
            }
        }
        (2.0 * re.hypot(im) / count as f64, im.atan2(re) / w)
    }

    #[test]
    fn the_highs_are_the_same_between_the_samples_as_on_them() {
        let interpolator = Interpolator::new();
        for (sample_rate, frequency, tolerance_db) in [
            (44_100.0, 15_000.0, 0.02),
            (48_000.0, 15_000.0, 0.02),
            (44_100.0, 20_000.0, 0.3),
            (48_000.0, 20_000.0, 0.05),
        ] {
            for step in 1..40 {
                // Fractions on the tabulated filters and between them.
                let delay = 40.0 + step as f64 / 40.0 + 0.003;
                let (gain, error) = read_of_a_sine(&interpolator, sample_rate, frequency, delay);
                let gain_db = 20.0 * gain.log10();
                assert!(
                    gain_db.abs() < tolerance_db,
                    "{frequency} Hz at {sample_rate} Hz, delay {delay}: {gain_db} dB"
                );
                assert!(
                    error.abs() < 0.01,
                    "{frequency} Hz, delay {delay}: off by {error} samples"
                );
            }
        }
    }

    #[test]
    fn the_delay_stays_around_its_base_and_bends_the_speed_as_announced() {
        for (rate, depth) in [(0.7, 1.4), (1.0, 1.0), (1.4, 0.6)] {
            let sample_rate = 48_000.0;
            let base = (BASE_DELAY_SECONDS * sample_rate).round();
            let mut still = Transport::new(sample_rate);
            let mut moving = Transport::new(sample_rate);
            let mut previous = base;
            let mut steepest: f64 = 0.0;
            let mut widest: f64 = 0.0;
            for n in 0..(20.0 * sample_rate) as usize {
                assert_eq!(still.next(0.0, rate, depth), base);
                let delay = moving.next(1.0, rate, depth);
                let limit = base - (HALF_TAPS + 1) as f64;
                assert!(delay >= base - limit && delay <= base + limit);
                if n > 0 {
                    steepest = steepest.max((delay - previous).abs());
                }
                widest = widest.max((delay - base).abs());
                previous = delay;
            }
            // The slope of the delay is the speed error: a few tenths of a percent at most.
            assert!(steepest > 0.001 * depth && steepest < 0.005 * depth, "{steepest}");
            // The swing never reaches the limits, where it would be clipped.
            assert!(widest < base - (HALF_TAPS + 2) as f64, "{widest}");
        }
    }
}
