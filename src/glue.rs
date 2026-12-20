//! The "glue": a gentle compression of the level sent to the tape.
//!
//! A tape pushed hard evens out a mix, which the saturation alone only does on the very peaks. This
//! stage does the rest, as the electronics and the engineer riding the level did: a low ratio, a
//! soft knee, and a release that depends on the programme. A lone hit is let go at once; a dense
//! passage is held down steadily, so that the level does not pump.
//!
//! The level it is given is that of the track above 100 Hz (the filter is in [`crate::machine`]): a
//! bass note or a kick drum does not pull the whole mix down, and the gain does not ripple with a
//! low waveform.
//!
//! It is a design choice, not a model of something that happens on the oxide.

/// Level above which the compression sets in, in decibels over the peak of a sine at 0 VU. Music
/// that reads 0 VU on a meter peaks some 10 dB above it.
const THRESHOLD_DB: f64 = 3.0;
/// Width of the zone, centred on the threshold, where the ratio comes in progressively.
const KNEE_DB: f64 = 12.0;
/// Ratio with the control at 100 %.
const MAX_RATIO: f64 = 3.0;
/// The gain made up afterwards is half the reduction of a level this far above the threshold.
const MAKEUP_REFERENCE_DB: f64 = 6.0;

pub struct Glue {
    /// Gain reduction in decibels (0 or less): one that lets go quickly, one that only builds up
    /// under a sustained level and lets go slowly. The deeper of the two is applied.
    fast: f64,
    slow: f64,
    attack: f64,
    release: f64,
    slow_attack: f64,
    slow_release: f64,
}

impl Glue {
    pub fn new(sample_rate: f64) -> Self {
        let step = |seconds: f64| 1.0 - (-1.0 / (seconds * sample_rate)).exp();
        Self {
            fast: 0.0,
            slow: 0.0,
            // 3 ms: the very start of a hit passes, and is left to the tape to round off.
            attack: step(0.003),
            release: step(0.120),
            slow_attack: step(0.300),
            slow_release: step(1.2),
        }
    }

    pub fn reset(&mut self) {
        self.fast = 0.0;
        self.slow = 0.0;
    }

    /// Gain reduction being applied, in decibels (0 or less), before the make-up gain.
    pub fn reduction_db(&self) -> f64 {
        self.fast.min(self.slow)
    }

    /// Reduction a steady level calls for, in decibels. `level_db` is relative to the peak of a
    /// sine at 0 VU, `amount` is the control (0 to 1).
    pub fn static_reduction_db(level_db: f64, amount: f64) -> f64 {
        let over = level_db - THRESHOLD_DB;
        let above = if over <= -KNEE_DB / 2.0 {
            0.0
        } else if over >= KNEE_DB / 2.0 {
            over
        } else {
            (over + KNEE_DB / 2.0).powi(2) / (2.0 * KNEE_DB)
        };
        let ratio = 1.0 + (MAX_RATIO - 1.0) * amount.clamp(0.0, 1.0);
        -above * (1.0 - 1.0 / ratio)
    }

    /// Gain made up after the compression, in decibels.
    pub fn makeup_db(amount: f64) -> f64 {
        -0.5 * Self::static_reduction_db(THRESHOLD_DB + MAKEUP_REFERENCE_DB, amount)
    }

    /// Gain for the next sample, make-up included. `level` is the instantaneous level of the
    /// loudest channel, where 1 is the peak of a sine at 0 VU.
    #[inline]
    pub fn next(&mut self, level: f64, amount: f64) -> f64 {
        if amount <= 0.0 && self.fast > -1e-4 && self.slow > -1e-4 {
            return 1.0;
        }
        let target = Self::static_reduction_db(20.0 * level.max(1e-6).log10(), amount);
        let step = if target < self.fast { self.attack } else { self.release };
        self.fast += (target - self.fast) * step;
        let step = if target < self.slow {
            self.slow_attack
        } else {
            self.slow_release
        };
        self.slow += (target - self.slow) * step;
        10f64.powf((self.reduction_db() + Self::makeup_db(amount)) / 20.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;

    /// Feeds a constant level for `seconds`.
    fn hold(glue: &mut Glue, level: f64, amount: f64, seconds: f64) -> f64 {
        let mut gain = 1.0;
        for _ in 0..(seconds * RATE) as usize {
            gain = glue.next(level, amount);
        }
        gain
    }

    #[test]
    fn the_curve_is_soft_around_the_threshold_and_follows_the_ratio_above() {
        assert_eq!(Glue::static_reduction_db(-20.0, 1.0), 0.0);
        // Continuous at both ends of the knee.
        let low = THRESHOLD_DB - KNEE_DB / 2.0;
        let high = THRESHOLD_DB + KNEE_DB / 2.0;
        assert!(Glue::static_reduction_db(low + 1e-6, 1.0).abs() < 1e-6);
        let edge = Glue::static_reduction_db(high - 1e-6, 1.0) - Glue::static_reduction_db(high + 1e-6, 1.0);
        assert!(edge.abs() < 1e-5);
        // 12 dB over the threshold at 3:1 leaves 4 dB over it.
        assert!((Glue::static_reduction_db(THRESHOLD_DB + 12.0, 1.0) + 8.0).abs() < 1e-9);
        // No control, no compression.
        assert_eq!(Glue::static_reduction_db(30.0, 0.0), 0.0);
        assert_eq!(Glue::makeup_db(0.0), 0.0);
    }

    #[test]
    fn switched_off_it_does_nothing() {
        let mut glue = Glue::new(RATE);
        assert_eq!(hold(&mut glue, 8.0, 0.0, 0.5), 1.0);
        assert_eq!(glue.reduction_db(), 0.0);
    }

    #[test]
    fn a_sustained_level_settles_on_the_curve() {
        let mut glue = Glue::new(RATE);
        // 15 dB over 0 VU, held for three seconds.
        let level = 10f64.powf(15.0 / 20.0);
        hold(&mut glue, level, 1.0, 3.0);
        let expected = Glue::static_reduction_db(15.0, 1.0);
        assert!((glue.reduction_db() - expected).abs() < 0.1, "{}", glue.reduction_db());
    }

    #[test]
    fn a_lone_hit_is_let_go_quickly_but_a_dense_passage_is_held() {
        let loud = 10f64.powf(15.0 / 20.0);
        // A hit of 30 ms, then silence.
        let mut glue = Glue::new(RATE);
        hold(&mut glue, loud, 1.0, 0.030);
        assert!(glue.reduction_db() < -5.0, "the hit is caught: {}", glue.reduction_db());
        hold(&mut glue, 0.01, 1.0, 0.4);
        let after_hit = glue.reduction_db();
        assert!(after_hit > -0.6, "{after_hit} dB left 400 ms after a hit");

        // Three seconds of the same level, then the same silence.
        let mut glue = Glue::new(RATE);
        hold(&mut glue, loud, 1.0, 3.0);
        hold(&mut glue, 0.01, 1.0, 0.4);
        let after_passage = glue.reduction_db();
        assert!(after_passage < -4.0, "{after_passage} dB left 400 ms after a passage");
        // And it does come back.
        hold(&mut glue, 0.01, 1.0, 8.0);
        assert!(glue.reduction_db() > -0.1);
    }

    #[test]
    fn the_start_of_a_hit_passes_before_the_gain_comes_down() {
        let mut glue = Glue::new(RATE);
        let loud = 10f64.powf(15.0 / 20.0);
        let first = glue.next(loud, 1.0);
        let makeup = 10f64.powf(Glue::makeup_db(1.0) / 20.0);
        // The first sample is hardly reduced; 20 ms later most of the reduction is in.
        assert!(first > 0.95 * makeup, "{first}");
        let later = hold(&mut glue, loud, 1.0, 0.020);
        assert!(later < 0.6 * makeup, "{later}");
    }
}
