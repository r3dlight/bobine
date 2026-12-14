//! Magnetisation of the tape.
//!
//! A tape recorded with a high-frequency bias follows the *anhysteretic* curve of its oxide: a
//! smooth, symmetrical saturation (here the Langevin function of the Jiles-Atherton model). On top
//! of it, part of the magnetisation lags behind the field, as in the same model: the domains only
//! move towards the curve while the field pushes them that way, and the further the field travels
//! the closer they get. That lag is what gives the tape its memory, and a small loop instead of a
//! single curve.
//!
//! The lag is integrated exactly over each step (an exponential of the distance travelled by the
//! field), so the model cannot blow up, whatever the level and the frequency.

/// Field travelled for the lagging part to cover 63 % of its way to the curve, in the units of the
/// Langevin function. Small next to the working level, so that quiet passages stay clean.
const PINNING: f64 = 0.25;

/// Langevin function `coth(q) − 1/q`: slope 1/3 at the origin, saturates at ±1.
#[inline]
pub fn langevin(q: f64) -> f64 {
    if q.abs() < 1e-2 {
        let q2 = q * q;
        q * (1.0 / 3.0 - q2 / 45.0 + 2.0 * q2 * q2 / 945.0)
    } else {
        1.0 / q.tanh() - 1.0 / q
    }
}

/// What the kind of tape and the input level set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TapeParams {
    /// Field per unit of input: how hard a given level drives the tape.
    pub drive: f64,
    /// Share of the magnetisation that follows the curve at once (1 is a tape with no memory).
    pub reversible: f64,
    /// Offset of the working point. It makes the curve slightly lopsided, which adds even
    /// harmonics, as the electronics of a machine do.
    pub asymmetry: f64,
}

/// Magnetic state of one track.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tape {
    lagging: f64,
    field: f64,
}

impl Tape {
    pub fn reset(&mut self, params: &TapeParams) {
        self.field = params.asymmetry;
        self.lagging = langevin(params.asymmetry);
    }

    /// One (oversampled) sample through the tape. Small signals come out at about the level they
    /// went in with.
    #[inline]
    pub fn process(&mut self, params: &TapeParams, x: f64) -> f64 {
        let field = x * params.drive + params.asymmetry;
        let curve = langevin(field);
        let travel = field - self.field;
        let gap = curve - self.lagging;
        if travel * gap > 0.0 {
            self.lagging += gap * (1.0 - (-travel.abs() / PINNING).exp());
        }
        self.field = field;
        let magnetisation = params.reversible * curve + (1.0 - params.reversible) * self.lagging;
        (magnetisation - langevin(params.asymmetry)) * 3.0 / params.drive
    }
}

/// Gain of the tape for a 1 kHz sine of peak amplitude `amplitude`, as an amplitude ratio. Used to
/// make up for the little the tape takes away at the working level.
pub fn gain_at(params: &TapeParams, amplitude: f64) -> f64 {
    // Two periods at 192 kHz: one to settle, one to measure.
    const PERIOD: usize = 192;
    let mut tape = Tape::default();
    tape.reset(params);
    let (mut re, mut im) = (0.0, 0.0);
    for n in 0..2 * PERIOD {
        let (sin, cos) = (std::f64::consts::TAU * n as f64 / PERIOD as f64).sin_cos();
        let y = tape.process(params, amplitude * sin);
        if n >= PERIOD {
            re += y * cos;
            im += y * sin;
        }
    }
    2.0 * re.hypot(im) / PERIOD as f64 / amplitude
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    const PARAMS: TapeParams = TapeParams {
        drive: 3.8,
        reversible: 0.9,
        asymmetry: 0.0,
    };

    /// Level of the output at `frequency` and at its harmonics 2 to 5, for a sine of `amplitude`.
    fn harmonics(params: &TapeParams, amplitude: f64) -> [f64; 5] {
        let (rate, frequency, count) = (192_000.0, 1_000.0, 19_200);
        let mut tape = Tape::default();
        tape.reset(params);
        let output: Vec<f64> = (0..2 * count)
            .map(|n| tape.process(params, amplitude * (TAU * frequency * n as f64 / rate).sin()))
            .skip(count)
            .collect();
        std::array::from_fn(|h| {
            let (mut re, mut im) = (0.0, 0.0);
            for (n, y) in output.iter().enumerate() {
                let phase = TAU * frequency * (h + 1) as f64 * n as f64 / rate;
                re += y * phase.cos();
                im += y * phase.sin();
            }
            2.0 * re.hypot(im) / count as f64
        })
    }

    #[test]
    fn the_langevin_function_is_continuous_and_saturates() {
        assert!((langevin(1e-2 - 1e-9) - langevin(1e-2 + 1e-9)).abs() < 1e-9);
        assert!((langevin(1e-4) - 1e-4 / 3.0).abs() < 1e-10);
        assert!(langevin(50.0) > 0.97 && langevin(50.0) < 1.0);
        assert_eq!(langevin(-3.0), -langevin(3.0));
    }

    #[test]
    fn the_working_level_passes_at_unity_with_little_distortion() {
        // 0 VU: a sine that peaks at −18 dBFS.
        let h = harmonics(&PARAMS, 0.126);
        let gain_db = 20.0 * (h[0] / 0.126).log10();
        assert!(gain_db.abs() < 1.0, "gain {gain_db} dB");
        assert!((gain_at(&PARAMS, 0.126) - h[0] / 0.126).abs() < 1e-3);
        let third = h[2] / h[0];
        assert!(third > 0.001 && third < 0.01, "third harmonic {third}");
        // A symmetrical curve makes no even harmonics.
        assert!(h[1] / h[0] < 1e-4);
    }

    #[test]
    fn a_hot_level_is_compressed_and_distorts_more() {
        let quiet = harmonics(&PARAMS, 0.126);
        let hot = harmonics(&PARAMS, 1.0);
        assert!(hot[0] / 1.0 < 0.8 * quiet[0] / 0.126);
        assert!(hot[2] / hot[0] > 0.05);
    }

    #[test]
    fn an_offset_working_point_adds_a_second_harmonic() {
        let lopsided = TapeParams {
            asymmetry: 0.08,
            ..PARAMS
        };
        let h = harmonics(&lopsided, 0.126);
        assert!(h[1] / h[0] > 0.001, "second harmonic {}", h[1] / h[0]);
    }

    #[test]
    fn the_output_stays_bounded_whatever_comes_in() {
        let mut tape = Tape::default();
        tape.reset(&PARAMS);
        let limit = 3.0 / PARAMS.drive + 1e-9;
        let mut seed = 7u32;
        for n in 0..50_000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = seed as f64 / u32::MAX as f64 * 2.0 - 1.0;
            // Full-scale noise, then far too hot, then a stuck value.
            let x = match n {
                0..=19_999 => noise,
                20_000..=39_999 => noise * 1e6,
                _ => 1e12,
            };
            let y = tape.process(&PARAMS, x);
            assert!(y.is_finite() && y.abs() <= limit, "sample {n}: {y}");
        }
    }
}
