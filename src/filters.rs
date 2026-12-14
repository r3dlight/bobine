//! Small filters used around the tape: first-order shelves for the record and playback
//! equalisation, biquads for the head bump and the playback losses.

use std::f64::consts::PI;

/// Coefficients of a filter of order two or less, normalised so that `a0` is 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coeffs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

/// Keeps a frequency inside what the bilinear transform can represent.
fn clamp_frequency(sample_rate: f64, frequency: f64) -> f64 {
    frequency.clamp(1.0, 0.49 * sample_rate)
}

impl Coeffs {
    pub const IDENTITY: Coeffs = Coeffs {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    fn normalised(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Self {
        Coeffs {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }

    pub fn lowpass(sample_rate: f64, frequency: f64, q: f64) -> Self {
        let w = 2.0 * PI * clamp_frequency(sample_rate, frequency) / sample_rate;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2.0 * q);
        Self::normalised(
            (1.0 - cos) / 2.0,
            1.0 - cos,
            (1.0 - cos) / 2.0,
            1.0 + alpha,
            -2.0 * cos,
            1.0 - alpha,
        )
    }

    pub fn highpass(sample_rate: f64, frequency: f64, q: f64) -> Self {
        let w = 2.0 * PI * clamp_frequency(sample_rate, frequency) / sample_rate;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2.0 * q);
        Self::normalised(
            (1.0 + cos) / 2.0,
            -(1.0 + cos),
            (1.0 + cos) / 2.0,
            1.0 + alpha,
            -2.0 * cos,
            1.0 - alpha,
        )
    }

    /// Bell of `gain_db` around `frequency`.
    pub fn peak(sample_rate: f64, frequency: f64, q: f64, gain_db: f64) -> Self {
        let a = 10f64.powf(gain_db / 40.0);
        let w = 2.0 * PI * clamp_frequency(sample_rate, frequency) / sample_rate;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2.0 * q);
        Self::normalised(
            1.0 + alpha * a,
            -2.0 * cos,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * cos,
            1.0 - alpha / a,
        )
    }

    /// Second-order shelf: `gain_db` above `frequency`, nothing below.
    pub fn high_shelf(sample_rate: f64, frequency: f64, gain_db: f64) -> Self {
        let a = 10f64.powf(gain_db / 40.0);
        let w = 2.0 * PI * clamp_frequency(sample_rate, frequency) / sample_rate;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / 2.0 * 2f64.sqrt();
        let root = 2.0 * a.sqrt() * alpha;
        Self::normalised(
            a * ((a + 1.0) + (a - 1.0) * cos + root),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
            a * ((a + 1.0) + (a - 1.0) * cos - root),
            (a + 1.0) - (a - 1.0) * cos + root,
            2.0 * ((a - 1.0) - (a + 1.0) * cos),
            (a + 1.0) - (a - 1.0) * cos - root,
        )
    }

    /// First-order shelf: `gain_db` well above `frequency`, nothing well below, half of it at
    /// `frequency`. Its [`inverse`](Self::inverse) undoes it exactly.
    pub fn shelf1(sample_rate: f64, frequency: f64, gain_db: f64) -> Self {
        let root = 10f64.powf(gain_db / 40.0);
        let k = (PI * clamp_frequency(sample_rate, frequency) / sample_rate).tan();
        // Analog prototype (1 + s·root) / (1 + s/root), frequencies relative to `frequency`.
        Self::normalised(k + root, k - root, 0.0, k + 1.0 / root, k - 1.0 / root, 0.0)
    }

    /// The filter that cancels this one. Only meaningful for [`shelf1`](Self::shelf1), whose zero
    /// lies inside the unit circle.
    pub fn inverse(&self) -> Self {
        debug_assert!(self.b2 == 0.0 && self.a2 == 0.0);
        Coeffs {
            b0: 1.0 / self.b0,
            b1: self.a1 / self.b0,
            b2: 0.0,
            a1: self.b1 / self.b0,
            a2: 0.0,
        }
    }

    /// Gain of the filter at `frequency`, as an amplitude ratio.
    pub fn gain_at(&self, sample_rate: f64, frequency: f64) -> f64 {
        let w = 2.0 * PI * frequency / sample_rate;
        let (sin1, cos1) = w.sin_cos();
        let (sin2, cos2) = (2.0 * w).sin_cos();
        let numerator = (self.b0 + self.b1 * cos1 + self.b2 * cos2).hypot(self.b1 * sin1 + self.b2 * sin2);
        let denominator = (1.0 + self.a1 * cos1 + self.a2 * cos2).hypot(self.a1 * sin1 + self.a2 * sin2);
        numerator / denominator
    }
}

/// State of one filter (transposed direct form II). The coefficients are passed at each sample so
/// that they can follow the controls.
#[derive(Clone, Copy, Debug, Default)]
pub struct Biquad {
    s1: f64,
    s2: f64,
}

impl Biquad {
    #[inline]
    pub fn process(&mut self, c: &Coeffs, x: f64) -> f64 {
        let y = c.b0 * x + self.s1;
        self.s1 = c.b1 * x - c.a1 * y + self.s2;
        self.s2 = c.b2 * x - c.a2 * y;
        y
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db(gain: f64) -> f64 {
        20.0 * gain.log10()
    }

    #[test]
    fn shelves_reach_their_gain_and_leave_the_other_side_alone() {
        let first = Coeffs::shelf1(48_000.0, 4_000.0, 6.0);
        assert!(db(first.gain_at(48_000.0, 20.0)).abs() < 0.05);
        assert!((db(first.gain_at(48_000.0, 4_000.0)) - 3.0).abs() < 0.1);
        assert!((db(first.gain_at(48_000.0, 23_900.0)) - 6.0).abs() < 0.1);
        let second = Coeffs::high_shelf(48_000.0, 6_000.0, -4.0);
        assert!(db(second.gain_at(48_000.0, 50.0)).abs() < 0.05);
        assert!((db(second.gain_at(48_000.0, 20_000.0)) + 4.0).abs() < 0.2);
    }

    #[test]
    fn the_inverse_of_a_shelf_cancels_it() {
        let shelf = Coeffs::shelf1(44_100.0, 2_500.0, 8.0);
        let inverse = shelf.inverse();
        let (mut a, mut b) = (Biquad::default(), Biquad::default());
        let mut seed = 1u32;
        for _ in 0..2_000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let x = seed as f64 / u32::MAX as f64 - 0.5;
            let y = b.process(&inverse, a.process(&shelf, x));
            assert!((x - y).abs() < 1e-9);
        }
    }

    #[test]
    fn bell_and_cut_filters_do_what_they_say() {
        let peak = Coeffs::peak(48_000.0, 55.0, 1.0, 3.0);
        assert!((db(peak.gain_at(48_000.0, 55.0)) - 3.0).abs() < 0.01);
        assert!(db(peak.gain_at(48_000.0, 2_000.0)).abs() < 0.01);
        let low = Coeffs::lowpass(48_000.0, 10_000.0, 0.707);
        assert!((db(low.gain_at(48_000.0, 10_000.0)) + 3.0).abs() < 0.1);
        let high = Coeffs::highpass(48_000.0, 20.0, 0.707);
        assert!((db(high.gain_at(48_000.0, 20.0)) + 3.0).abs() < 0.1);
        assert!(db(high.gain_at(48_000.0, 1_000.0)).abs() < 0.01);
    }
}
