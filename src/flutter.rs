//! Wow and flutter: the tape never runs at a perfectly steady speed. The signal goes through a
//! short delay whose length wanders, which bends the pitch by a few hundredths of a percent.

use std::f64::consts::TAU;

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

        let swing = (amount * depth * offset * self.sample_rate).clamp(3.0 - base, base - 3.0);
        base + swing
    }
}

/// The delay itself, one per track.
pub struct DelayLine {
    buffer: Vec<f64>,
    mask: usize,
    position: usize,
}

impl DelayLine {
    /// Holds at least `capacity` samples.
    pub fn new(capacity: usize) -> Self {
        let length = (capacity + 4).next_power_of_two();
        Self {
            buffer: vec![0.0; length],
            mask: length - 1,
            position: 0,
        }
    }

    pub fn reset(&mut self) {
        self.buffer.fill(0.0);
    }

    #[inline]
    pub fn push(&mut self, x: f64) {
        self.position = (self.position + 1) & self.mask;
        self.buffer[self.position] = x;
    }

    /// The sample pushed `delay` samples ago (0 is the last one). Fractional delays are
    /// interpolated over four points; `delay` must be at least 1.
    #[inline]
    pub fn read(&self, delay: f64) -> f64 {
        let whole = delay.floor();
        let f = delay - whole;
        let index = self.position.wrapping_sub(whole as usize);
        let at = |back: usize| self.buffer[index.wrapping_sub(back).wrapping_add(1) & self.mask];
        // `at(1)` is `whole` samples back, `at(2)` one more; `at(0)` and `at(3)` surround them.
        let (y0, y1, y2, y3) = (at(0), at(1), at(2), at(3));
        let c0 = -f * (f - 1.0) * (f - 2.0) / 6.0;
        let c1 = (f + 1.0) * (f - 1.0) * (f - 2.0) / 2.0;
        let c2 = -(f + 1.0) * f * (f - 2.0) / 2.0;
        let c3 = (f + 1.0) * f * (f - 1.0) / 6.0;
        c0 * y0 + c1 * y1 + c2 * y2 + c3 * y3
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_delay_returns_the_exact_sample() {
        let mut line = DelayLine::new(100);
        for n in 0..300 {
            line.push(n as f64);
            if n >= 100 {
                assert_eq!(line.read(0.0 + 1.0), (n - 1) as f64);
                assert_eq!(line.read(96.0), (n - 96) as f64);
            }
        }
    }

    #[test]
    fn a_fractional_delay_falls_between_the_samples() {
        let mut line = DelayLine::new(64);
        // A ramp is interpolated exactly.
        for n in 0..200 {
            line.push(n as f64 * 0.5);
        }
        assert!((line.read(10.25) - (199.0 - 10.25) * 0.5).abs() < 1e-9);
        assert!((line.read(33.9) - (199.0 - 33.9) * 0.5).abs() < 1e-9);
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
                assert!(delay >= 3.0 && delay <= 2.0 * base - 3.0);
                if n > 0 {
                    steepest = steepest.max((delay - previous).abs());
                }
                widest = widest.max((delay - base).abs());
                previous = delay;
            }
            // The slope of the delay is the speed error: a few tenths of a percent at most.
            assert!(steepest > 0.001 * depth && steepest < 0.005 * depth, "{steepest}");
            // The swing never reaches the limits, where it would be clipped.
            assert!(widest < base - 4.0, "{widest}");
        }
    }
}
