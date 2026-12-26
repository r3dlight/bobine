//! Ready-made settings, offered in the menu at the top of the interface.
//!
//! A preset sets everything that shapes the sound. It leaves the output level and the gain link
//! alone. Its input level is the level its loud passages should reach on the tape, in VU: how hard
//! the tape is driven depends on how loud the track is, so the interface sets the input gain from
//! the level it measured on the track, and only falls back on the figure as a gain when nothing was
//! played yet. That is also why a preset is still recognised after the input was changed.
//!
//! The names are in [`crate::i18n::Strings::presets`], in the same order.

use crate::machine::{Formula, Limiter, Settings, Speed};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preset {
    /// Level the loud passages should reach on the tape, in VU. Also the input gain, in decibels,
    /// for a track whose loud passages are at 0 VU.
    pub input_db: f32,
    pub speed: Speed,
    pub formula: Formula,
    /// Head bump, 0 to 1.
    pub lows: f32,
    /// Playback highs, −1 to 1.
    pub highs: f32,
    pub flutter: f32,
    pub hiss: f32,
    pub mix: f32,
    /// Colour of the electronics, 0 to 1.
    pub warmth: f32,
    /// Compression of the level sent to the tape, 0 to 1.
    pub glue: f32,
    pub limiter: Limiter,
}

impl Preset {
    /// The same with the valve limiter, its time-constant switch on `position` (1 to 6).
    const fn valves(mut self, position: usize) -> Preset {
        self.limiter = Limiter::Valve(position - 1);
        self
    }
}

// One line per preset in the table below is worth the long list of arguments.
#[allow(clippy::too_many_arguments)]
const fn preset(
    input_db: f32,
    speed: Speed,
    formula: Formula,
    lows: f32,
    highs: f32,
    flutter: f32,
    hiss: f32,
    mix: f32,
    warmth: f32,
    glue: f32,
) -> Preset {
    Preset {
        input_db,
        speed,
        formula,
        lows,
        highs,
        flutter,
        hiss,
        mix,
        warmth,
        glue,
        limiter: Limiter::Soft,
    }
}

pub const COUNT: usize = 15;

#[rustfmt::skip]
pub const PRESETS: [Preset; COUNT] = [
    // The controls as they are when the plugin is first loaded.
    preset(0.0, Speed::Medium, Formula::Classic, 0.50, 0.00, 0.15, 0.10, 1.0, 0.30, 0.20),
    // Master: light glue.
    preset(2.0, Speed::Medium, Formula::Classic, 0.40, 0.00, 0.10, 0.00, 1.0, 0.25, 0.45),
    // Master: clean, 30 ips.
    preset(0.0, Speed::Fast, Formula::Modern, 0.30, 0.10, 0.05, 0.00, 1.0, 0.10, 0.10),
    // 1970s warmth.
    preset(6.0, Speed::Medium, Formula::Vintage, 0.75, -0.35, 0.25, 0.20, 1.0, 0.70, 0.40),
    // 1980s polish.
    preset(4.0, Speed::Fast, Formula::Classic, 0.45, 0.15, 0.08, 0.05, 1.0, 0.35, 0.35),
    // Soft acoustic.
    preset(4.0, Speed::Medium, Formula::Classic, 0.35, -0.20, 0.12, 0.08, 1.0, 0.55, 0.30),
    // Velvet vocal.
    preset(6.0, Speed::Medium, Formula::Classic, 0.20, -0.40, 0.08, 0.00, 1.0, 0.80, 0.30),
    // Pushed drums.
    preset(10.0, Speed::Fast, Formula::Classic, 0.60, 0.00, 0.05, 0.00, 1.0, 0.30, 0.55),
    // Round bass.
    preset(7.0, Speed::Medium, Formula::Vintage, 0.80, -0.30, 0.05, 0.00, 1.0, 0.60, 0.45),
    // Parallel saturation.
    preset(14.0, Speed::Medium, Formula::Vintage, 0.50, 0.00, 0.10, 0.00, 0.4, 0.50, 0.70),
    // Lo-fi, 7.5 ips.
    preset(8.0, Speed::Slow, Formula::Vintage, 0.70, -0.40, 0.60, 0.45, 1.0, 0.60, 0.40),
    // Worn tape.
    preset(4.0, Speed::Slow, Formula::Vintage, 0.50, -0.60, 0.85, 0.30, 1.0, 0.50, 0.30),
    // Valves: vocal. A quick release that follows the phrases.
    preset(4.0, Speed::Medium, Formula::Classic, 0.30, -0.10, 0.08, 0.00, 1.0, 0.50, 0.75).valves(2),
    // Valves: squashed drums. The fastest position, pushed hard.
    preset(8.0, Speed::Fast, Formula::Classic, 0.50, 0.00, 0.05, 0.00, 1.0, 0.30, 1.00).valves(1),
    // Valves: master. A release that lengthens when the music stays loud.
    preset(2.0, Speed::Medium, Formula::Classic, 0.40, 0.00, 0.10, 0.00, 1.0, 0.25, 0.60).valves(5),
];

impl Preset {
    /// Whether the controls are where this preset puts them, whatever the input and output levels.
    pub fn matches(&self, settings: &Settings) -> bool {
        let close = |a: f32, b: f64| (a as f64 - b).abs() < 0.004;
        self.speed == settings.speed
            && self.formula == settings.formula
            && close(self.lows, settings.bump)
            && close(self.highs, settings.highs)
            && close(self.flutter, settings.flutter)
            && close(self.hiss, settings.hiss)
            && close(self.mix, settings.mix)
            && close(self.warmth, settings.warmth)
            && close(self.glue, settings.glue)
            && self.limiter == settings.limiter
            // Every preset leaves the iron of the valve limiter as it really is; with the soft
            // glue it is out of the circuit, wherever its control is.
            && (self.limiter == Limiter::Soft || (settings.iron - 1.0).abs() < 0.004)
    }
}

/// The preset the controls are on, if any.
pub fn current(settings: &Settings) -> Option<usize> {
    PRESETS.iter().position(|preset| preset.matches(settings))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_preset_is_the_default_settings() {
        assert_eq!(current(&Settings::default()), Some(0));
    }

    #[test]
    fn every_preset_is_within_range_and_told_apart_from_the_others() {
        for (index, preset) in PRESETS.iter().enumerate() {
            assert!((-12.0..=24.0).contains(&preset.input_db), "preset {index}");
            for value in [
                preset.lows,
                preset.flutter,
                preset.hiss,
                preset.mix,
                preset.warmth,
                preset.glue,
            ] {
                assert!((0.0..=1.0).contains(&value), "preset {index}");
            }
            assert!((-1.0..=1.0).contains(&preset.highs), "preset {index}");
            let settings = Settings {
                input_db: 11.0,
                output_db: -3.0,
                speed: preset.speed,
                formula: preset.formula,
                bump: preset.lows as f64,
                highs: preset.highs as f64,
                flutter: preset.flutter as f64,
                hiss: preset.hiss as f64,
                mix: preset.mix as f64,
                warmth: preset.warmth as f64,
                glue: preset.glue as f64,
                limiter: preset.limiter,
                iron: 1.0,
            };
            // Found again whatever the levels, and never mistaken for another one.
            assert_eq!(current(&settings), Some(index));
        }
    }

    #[test]
    fn the_iron_counts_with_the_valves_and_not_with_the_soft_glue() {
        let soft = Settings {
            iron: 4.0,
            ..Settings::default()
        };
        assert_eq!(current(&soft), Some(0));
        let valves = PRESETS
            .iter()
            .position(|preset| preset.limiter != Limiter::Soft)
            .unwrap();
        let preset = PRESETS[valves];
        let mut settings = Settings {
            speed: preset.speed,
            formula: preset.formula,
            bump: preset.lows as f64,
            highs: preset.highs as f64,
            flutter: preset.flutter as f64,
            hiss: preset.hiss as f64,
            mix: preset.mix as f64,
            warmth: preset.warmth as f64,
            glue: preset.glue as f64,
            limiter: preset.limiter,
            ..Settings::default()
        };
        assert_eq!(current(&settings), Some(valves));
        settings.iron = 2.0;
        assert_eq!(current(&settings), None);
    }

    #[test]
    fn a_setting_of_ones_own_is_no_preset() {
        let settings = Settings {
            bump: 0.47,
            ..Settings::default()
        };
        assert_eq!(current(&settings), None);
    }
}
