//! The valve limiter: the other way of holding the level sent to the tape.
//!
//! It follows the circuit of the variable-mu limiters of the late fifties, the ones a tape machine
//! was fed through in the studios of the sixties, as described by P. Raffensperger, "Toward a Wave
//! Digital Filter Model of the Fairchild 670 Limiter", DAFx-12, 2012:
//!
//! - the signal goes through a push-pull pair of remote-cutoff triodes (6386), whose gain falls as
//!   their grids are biased more negative. The plate current follows the formula fitted in the
//!   paper to the data sheet of the valve. The two halves cancel the even harmonics; the odd ones
//!   grow with the level and with the gain reduction;
//! - the control amplifier listens to the output (a feedback design): a stage that ignores what is
//!   under a threshold, a gain, a rectifier that charges a capacitor through a small resistance
//!   (the attack), which empties through a large one (the release);
//! - the six positions of the time-constant switch are the six networks of the paper. In the last
//!   two, more capacitors fill slowly under a sustained level and hold the gain down for seconds.
//!
//! What is not modelled: the transformers, hence the load they put on the plates, which are held
//! at the supply voltage here (in the circuit they swing with the signal, which changes the gain
//! and the shape of the distortion); the power supply; the mismatch between the two halves; and
//! the lateral/vertical mode. One control voltage serves both channels, where the original has one per channel: the
//! stereo image does not move.
//!
//! Voltages are those of the circuit. A sine at 0 VU is +4 dBm on the line, 1.228 V RMS.

/// Peak voltage on the line of a sine at 0 VU (+4 dBm in 600 ohms).
pub const ZERO_VU_VOLTS: f64 = 1.736_6;

/// Plate current of one 6386 triode, in amperes (equation 1 and table 1 of the paper).
#[inline]
pub fn plate_current(grid: f64, plate: f64) -> f64 {
    const P: [f64; 8] = [3.981e-8, 2.383, 0.5, 0.1, 1.8, 0.5, -0.03922, 0.2];
    // The formula is fitted to a grid below the cathode, and a plate above it. A grid driven up
    // to the cathode starts to draw current, which holds it there: it is bent, not cut.
    let grid = if grid > -4.0 {
        -0.5 * soft_plus(-2.0 * grid)
    } else {
        grid
    };
    let plate = plate.max(1.0);
    P[0] * plate.powf(P[1]) / ((P[2] - P[3] * grid).powf(P[4]) * (P[5] + (P[6] * plate - P[7] * grid).exp()))
}

/// Supply of the plates, bias of the grids with no limiting, and the cathode circuit: a resistor
/// to a negative voltage, shared by the two valves of a half.
const PLATE_VOLTS: f64 = 240.0;
const BIAS_VOLTS: f64 = -7.2;
const CATHODE_VOLTS: f64 = -3.1;
const CATHODE_OHMS: f64 = 705.0;
/// Each half of the stage is two triodes side by side.
const TRIODES: f64 = 2.0;
/// Share of the way the cathode voltage moves towards its new value at each sample.
const CATHODE_SETTLING: f64 = 0.35;

/// Signal on each grid, in volts per volt on the line: the step attenuator at the input and the
/// transformer after it. The original leaves it to the engineer; it decides how hard the valves
/// are driven, hence how much they colour. Set here for a third harmonic around 0.1 % on a sine at
/// 0 VU with no limiting.
const GRID_DRIVE: f64 = 1.6;

/// The control amplifier. Its input is the output of the limiter through a transformer and the
/// threshold control (the "AC threshold" of the original, 0 to 1). The transformer steps up 17
/// times; fed from 600 Ω into 1380 Ω beside its load of 152 kΩ (526 Ω seen from the line), it
/// gives 6.6 times the output, and each half of the amplifier gets half of that.
const DETECTOR_GAIN: f64 = 3.3;
/// Dead zone of the first stage, in volts, set by a trimmer inside the original (the "DC
/// threshold", 0 to 1): 12.2 × (position + 0.1).
const DEAD_ZONE_VOLTS: f64 = dead_zone(0.3);

/// Dead zone for a position of the inner trimmer, 0 to 1.
const fn dead_zone(trimmer: f64) -> f64 {
    12.2 * (trimmer + 0.1)
}
/// The paper gives 8.4 for the two stages that follow. With the signal stage used here, simpler
/// and driven less hard than in the paper, that leaves the limiting too shallow: four times as
/// much brings the three curves of the instruction manual of the original within 1.5 dB (root
/// mean square; see the tests).
const AMPLIFIER_GAIN: f64 = 4.0 * 8.4;
const AMPLIFIER_SWING_VOLTS: f64 = 100.0;
/// The rectifier: two germanium diodes and the output resistance of the amplifier.
const DIODE_VOLTS: f64 = 0.3;
const RECTIFIER_OHMS: f64 = 160.0;
const RECTIFIER_SHAPE: f64 = 10.0;
const RECTIFIER_AMPERES: f64 = 0.5;

/// One position of the time-constant switch (table 3 of the paper): the capacitor the rectifier
/// charges and the resistor that empties it, then two more capacitors behind resistors, which
/// only matter under a sustained level. Farads and ohms; an open branch has no conductance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Network {
    capacitor: f64,
    resistor: f64,
    /// Conductance of the resistor between the first capacitor and the second one, and between
    /// the first and the third.
    second: f64,
    third: f64,
}

/// What empties a capacitor whose resistor is switched out: as much as that resistor (100 kΩ).
const OPEN_BRANCH_SIEMENS: f64 = 1.0 / 100e3;

const SECOND_FARADS: f64 = 8e-6;
const THIRD_FARADS: f64 = 20e-6;

pub const POSITIONS: usize = 6;

pub const NETWORKS: [Network; POSITIONS] = [
    Network {
        capacitor: 2e-6,
        resistor: 51.9e3,
        second: 0.0,
        third: 0.0,
    },
    Network {
        capacitor: 2e-6,
        resistor: 149.9e3,
        second: 0.0,
        third: 0.0,
    },
    Network {
        capacitor: 4e-6,
        resistor: 220e3,
        second: 0.0,
        third: 0.0,
    },
    Network {
        capacitor: 8e-6,
        resistor: 220e3,
        second: 0.0,
        third: 0.0,
    },
    Network {
        capacitor: 4e-6,
        resistor: 220e3,
        second: 1.0 / 100e3,
        third: 0.0,
    },
    Network {
        capacitor: 2e-6,
        resistor: 220e3,
        second: 1.0 / 100e3,
        third: 1.0 / 100e3,
    },
];

/// The two halves of the signal amplifier of one channel.
#[derive(Clone, Copy, Debug)]
pub struct Stage {
    /// Voltage of the cathodes, which follows the current of the valves.
    cathode: f64,
}

impl Default for Stage {
    fn default() -> Self {
        Self {
            cathode: resting_cathode(0.0),
        }
    }
}

/// Cathode voltage the stage settles on with no signal and this control voltage (0 or less).
fn resting_cathode(control: f64) -> f64 {
    let mut cathode = 8.0;
    for _ in 0..60 {
        let current = TRIODES * plate_current(BIAS_VOLTS + control - cathode, PLATE_VOLTS - cathode);
        cathode += 0.5 * (CATHODE_VOLTS + CATHODE_OHMS * current - cathode);
    }
    cathode
}

/// Difference between the currents of the two halves per volt on the line, for a small signal,
/// with this control voltage: what the gain of the stage is proportional to.
fn transconductance(control: f64) -> f64 {
    let cathode = resting_cathode(control);
    let grid = BIAS_VOLTS + control - cathode;
    let step = 1e-3;
    let slope = (plate_current(grid + step, PLATE_VOLTS - cathode) - plate_current(grid - step, PLATE_VOLTS - cathode))
        / (2.0 * step);
    2.0 * TRIODES * slope * GRID_DRIVE
}

/// Lowest control voltage of [`gain_db`], where the valves are cut off.
const DEEPEST_CONTROL: usize = 120;

/// Gain of the stage on a small signal for each volt of control voltage, in decibels (0 or less).
fn gains() -> &'static [f64; DEEPEST_CONTROL + 1] {
    use std::sync::OnceLock;
    static GAINS: OnceLock<[f64; DEEPEST_CONTROL + 1]> = OnceLock::new();
    GAINS.get_or_init(|| {
        let ohms = output_ohms();
        std::array::from_fn(|volts| 20.0 * (transconductance(-(volts as f64)) * ohms).max(1e-7).log10())
    })
}

/// Gain of the stage on a small signal with this control voltage (0 or less), in decibels.
fn gain_db(control: f64) -> f64 {
    let gains = gains();
    let at = (-control).clamp(0.0, DEEPEST_CONTROL as f64 - 1e-9);
    let below = at as usize;
    gains[below] + (gains[below + 1] - gains[below]) * (at - below as f64)
}

/// Level of the sine the make-up gain is worked out on, above 0 VU: the loud passages of a mix
/// whose average sits around 0 VU.
const MAKEUP_REFERENCE_DB: f64 = 6.0;
const MAKEUP_STEPS: usize = 10;

/// Gain made up after the limiter for a position of the threshold control (0 to 1), in decibels:
/// half of what a steady sine at [`MAKEUP_REFERENCE_DB`] loses, as the glue does.
pub fn makeup_db(threshold: f64) -> f64 {
    use std::sync::OnceLock;
    static LOST: OnceLock<[f64; MAKEUP_STEPS + 1]> = OnceLock::new();
    let lost = LOST.get_or_init(|| {
        const RATE: f64 = 192_000.0;
        let peak = ZERO_VU_VOLTS * 10f64.powf(MAKEUP_REFERENCE_DB / 20.0);
        std::array::from_fn(|index| {
            let threshold = index as f64 / MAKEUP_STEPS as f64;
            let mut sidechain = Sidechain::new(RATE);
            let mut stage = Stage::default();
            // A 1 kHz sine, long enough for the first position to settle.
            for n in 0..(0.25 * RATE) as usize {
                let line = peak * (std::f64::consts::TAU * 1000.0 * n as f64 / RATE).sin();
                let output = stage.process(line, sidechain.control(), sidechain.ohms);
                sidechain.step(output, threshold, &NETWORKS[0]);
            }
            sidechain.reduction_db()
        })
    });
    let at = threshold.clamp(0.0, 1.0) * MAKEUP_STEPS as f64;
    let below = (at as usize).min(MAKEUP_STEPS - 1);
    -0.5 * (lost[below] + (lost[below + 1] - lost[below]) * (at - below as f64))
}

/// Volts at the output per ampere of difference between the two halves: what makes the gain of
/// the stage one with no limiting, as the original can be set.
fn output_ohms() -> f64 {
    use std::sync::OnceLock;
    static OHMS: OnceLock<f64> = OnceLock::new();
    *OHMS.get_or_init(|| 1.0 / transconductance(0.0))
}

impl Stage {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// One sample through the valves. `line` is the input in volts on the line, `control` the
    /// control voltage (0 or less). The output is in volts.
    #[inline]
    pub fn process(&mut self, line: f64, control: f64, ohms: f64) -> f64 {
        let grid = BIAS_VOLTS + control - self.cathode;
        let plate = PLATE_VOLTS - self.cathode;
        let swing = GRID_DRIVE * line;
        let push = TRIODES * plate_current(grid + swing, plate);
        let pull = TRIODES * plate_current(grid - swing, plate);
        // The capacitor between the cathodes takes the signal off them: they follow the mean
        // current of the two halves. The voltage of the sample before is used, as in the paper,
        // and moved only part of the way: more current raises the cathodes, which lowers the
        // current, and the full step would overshoot and ring.
        self.cathode += CATHODE_SETTLING * (CATHODE_VOLTS + CATHODE_OHMS * 0.5 * (push + pull) - self.cathode);
        (push - pull) * ohms
    }
}

/// The control amplifier and its time-constant network, for all the channels together.
#[derive(Clone, Copy, Debug)]
pub struct Sidechain {
    /// Voltages across the three capacitors (0 or more; the grids get the first one, negated).
    charge: [f64; 3],
    /// Seconds per sample.
    step: f64,
    ohms: f64,
}

impl Sidechain {
    /// `sample_rate` is the rate the stage runs at, oversampling included.
    pub fn new(sample_rate: f64) -> Self {
        // Worked out once, here and not while the audio runs.
        gains();
        Self {
            charge: [0.0; 3],
            step: 1.0 / sample_rate,
            ohms: output_ohms(),
        }
    }

    pub fn reset(&mut self) {
        self.charge = [0.0; 3];
    }

    /// Control voltage for the grids, 0 or less.
    #[inline]
    pub fn control(&self) -> f64 {
        -self.charge[0]
    }

    pub fn output_ohms(&self) -> f64 {
        self.ohms
    }

    /// Takes the output of the limiter, in volts (the loudest channel), and moves the control
    /// voltage on by one sample. `threshold` is the threshold control, 0 (no limiting) to 1.
    #[inline]
    pub fn step(&mut self, output: f64, threshold: f64, network: &Network) {
        self.step_with(output, threshold, DEAD_ZONE_VOLTS, network);
    }

    #[inline]
    fn step_with(&mut self, output: f64, threshold: f64, dead_zone: f64, network: &Network) {
        let [first, second, third] = self.charge;
        // The first stage does nothing of what is under its dead zone (equation 10); both halves
        // of the wave count, so the absolute value is enough.
        let wiper = DETECTOR_GAIN * threshold * output.abs();
        let stage = soft_plus(wiper - dead_zone) - soft_plus(-wiper - dead_zone);
        let swing = (AMPLIFIER_GAIN * stage).min(AMPLIFIER_SWING_VOLTS);
        // The rectifier conducts once the amplifier is above the capacitor by the drop of its
        // diodes (equations 12 to 14), up to the current the amplifier can give.
        let over = swing - first;
        let bend = RECTIFIER_SHAPE * over / (2.0 * DIODE_VOLTS) - RECTIFIER_SHAPE;
        let nominal = 2.0 * DIODE_VOLTS / (RECTIFIER_SHAPE * RECTIFIER_OHMS) * soft_plus(bend);
        let current = nominal - RECTIFIER_AMPERES / 10.0 * soft_plus(10.0 * nominal / RECTIFIER_AMPERES - 10.0);
        // The first capacitor: charged by the rectifier, emptied by the resistor, and levelling
        // with the two others through their resistors. The charging is taken as a conductance and
        // solved with the new voltage, which keeps the step stable whatever the sample rate.
        let charging = if over > 1e-9 { current / over } else { 0.0 };
        let leak = 1.0 / network.resistor;
        let pace = self.step / network.capacitor;
        // Each of the two other capacitors hangs from the first one by its own resistor (figure 8).
        // One whose resistor is switched out empties instead, as if through that resistor: left
        // charged, it would pull the gain down when a later position connects it again.
        let branch = |conductance: f64, charge: f64| {
            if conductance > 0.0 {
                conductance * (first - charge)
            } else {
                -OPEN_BRANCH_SIEMENS * charge
            }
        };
        let (into_second, into_third) = (branch(network.second, second), branch(network.third, third));
        let taken = network.second * (first - second) + network.third * (first - third);
        let new_first = (first + pace * (charging * swing - taken)) / (1.0 + pace * (charging + leak));
        let new_second = second + self.step / SECOND_FARADS * into_second;
        let new_third = third + self.step / THIRD_FARADS * into_third;
        // Nothing is left to trail down for ever towards zero.
        let settle = |charge: f64| if charge > 1e-9 { charge } else { 0.0 };
        self.charge = [settle(new_first), settle(new_second), settle(new_third)];
    }

    /// Gain reduction the control voltage stands for, in decibels (0 or less), on a small signal.
    pub fn reduction_db(&self) -> f64 {
        gain_db(self.control())
    }
}

/// ln(1 + exp(x)), without overflow.
#[inline]
fn soft_plus(x: f64) -> f64 {
    if x > 30.0 {
        x
    } else {
        x.exp().ln_1p()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    const RATE: f64 = 192_000.0;

    fn dbm(volts_rms: f64) -> f64 {
        20.0 * (volts_rms / 0.7746).log10()
    }

    fn volts_peak(dbm: f64) -> f64 {
        0.7746 * 10f64.powf(dbm / 20.0) * std::f64::consts::SQRT_2
    }

    /// A limiter with one channel, and the trimmer of the dead zone where the test wants it.
    struct Bench {
        stage: Stage,
        sidechain: Sidechain,
        trimmer: f64,
        clock: usize,
    }

    impl Bench {
        fn new() -> Self {
            Self {
                stage: Stage::default(),
                sidechain: Sidechain::new(RATE),
                trimmer: 0.3,
                clock: 0,
            }
        }

        /// A sine of `level` dBm at `frequency` for `seconds`; what comes out.
        fn sine(&mut self, level: f64, frequency: f64, threshold: f64, position: usize, seconds: f64) -> Vec<f64> {
            let ohms = self.sidechain.output_ohms();
            let peak = if level.is_finite() { volts_peak(level) } else { 0.0 };
            (0..(seconds * RATE) as usize)
                .map(|_| {
                    let line = peak * (TAU * frequency * self.clock as f64 / RATE).sin();
                    self.clock += 1;
                    let y = self.stage.process(line, self.sidechain.control(), ohms);
                    self.sidechain
                        .step_with(y, threshold, dead_zone(self.trimmer), &NETWORKS[position]);
                    y
                })
                .collect()
        }

        fn silence(&mut self, position: usize, seconds: f64) {
            self.sine(f64::NEG_INFINITY, 1000.0, 1.0, position, seconds);
        }
    }

    fn rms_dbm(signal: &[f64]) -> f64 {
        dbm((signal.iter().map(|y| y * y).sum::<f64>() / signal.len() as f64).sqrt())
    }

    /// Level of a harmonic of a 250 Hz sine against the fundamental, in decibels, over the last
    /// half of `signal`, which must start on a whole period.
    fn harmonic_db(signal: &[f64], harmonic: f64) -> f64 {
        let size = |multiple: f64| {
            let (mut sine, mut cosine) = (0.0, 0.0);
            for (n, y) in signal.iter().enumerate().skip(signal.len() / 2) {
                let phase = TAU * 250.0 * multiple * n as f64 / RATE;
                sine += y * phase.sin();
                cosine += y * phase.cos();
            }
            sine.hypot(cosine)
        };
        20.0 * (size(harmonic) / size(1.0)).log10()
    }

    #[test]
    fn the_static_curves_are_those_of_the_instruction_manual() {
        // Read off figure 12 (b) of the paper: output in dBm for inputs from −5 to 25 dBm, at
        // three positions of the threshold control and of the trimmer.
        let levels = [-5.0, 0.0, 5.0, 10.0, 15.0, 20.0, 25.0];
        let sheet = [
            (0.1, 0.0, [-5.0, -0.5, 4.0, 6.5, 8.5, 10.0, 11.0]),
            (1.0, 0.8, [-5.0, 0.0, 5.0, 9.3, 9.7, 10.0, 10.0]),
            (1.0, 0.2, [-8.0, -5.5, -3.0, -1.5, -0.5, 0.0, 0.0]),
        ];
        let mut error = 0.0;
        for (threshold, trimmer, wanted) in sheet {
            for (level, wanted) in levels.iter().zip(wanted) {
                let mut bench = Bench::new();
                bench.trimmer = trimmer;
                let output = bench.sine(*level, 1000.0, threshold, 0, 0.3);
                let measured = rms_dbm(&output[output.len() * 2 / 3..]);
                assert!(
                    (measured - wanted).abs() < 2.6,
                    "{threshold} {trimmer} {level}: {measured}"
                );
                error += (measured - wanted) * (measured - wanted);
            }
        }
        let rms = (error / 21.0f64).sqrt();
        assert!(rms < 1.6, "{rms}");
    }

    #[test]
    fn nothing_changes_the_level_with_the_threshold_at_zero() {
        for level in [-30.0, -10.0, 4.0] {
            let mut bench = Bench::new();
            let output = bench.sine(level, 1000.0, 0.0, 0, 0.2);
            let measured = rms_dbm(&output[output.len() / 2..]);
            assert!((measured - level).abs() < 0.05, "{level}: {measured}");
            assert_eq!(bench.sidechain.reduction_db(), 0.0);
        }
    }

    #[test]
    fn the_two_halves_cancel_the_even_harmonics_and_the_odd_ones_grow_with_the_limiting() {
        let third = |level: f64, threshold: f64| {
            let mut bench = Bench::new();
            let output = bench.sine(level, 250.0, threshold, 1, 1.0);
            assert!(harmonic_db(&output, 2.0) < -150.0);
            (harmonic_db(&output, 3.0), bench.sidechain.reduction_db())
        };
        // 0 VU with no limiting: a clean line amplifier.
        let (clean, _) = third(4.0, 0.0);
        assert!((-70.0..-55.0).contains(&clean), "{clean}");
        // Louder: more of it.
        let (loud, _) = third(14.0, 0.0);
        assert!(loud > clean + 10.0, "{loud}");
        // The same level held some 10 dB down: more again, although less comes out.
        let (limited, reduction) = third(14.0, 1.0);
        assert!((-13.0..-8.0).contains(&reduction), "{reduction}");
        assert!(limited > loud + 5.0, "{limited}");
        assert!(limited < -28.0, "{limited}");
    }

    /// Seconds a burst 10 dB over takes to bring the gain down by two thirds of where it settles,
    /// and seconds the gain takes to come back by two thirds once it stops.
    fn times(position: usize, held: f64) -> (f64, f64) {
        let mut bench = Bench::new();
        let slice = 0.000_05;
        let mut settled = Bench::new();
        settled.sine(14.0, 1000.0, 1.0, position, 3.0);
        let deepest = settled.sidechain.reduction_db();
        let mut attack = 0.0;
        while bench.sidechain.reduction_db() > deepest * 2.0 / 3.0 {
            bench.sine(14.0, 1000.0, 1.0, position, slice);
            attack += slice;
            assert!(attack < 1.0);
        }
        bench.sine(14.0, 1000.0, 1.0, position, held - attack);
        let from = bench.sidechain.reduction_db();
        let mut release = 0.0;
        while bench.sidechain.reduction_db() < from / 3.0 {
            bench.silence(position, 0.01);
            release += 0.01;
            assert!(release < 120.0);
        }
        (attack, release)
    }

    #[test]
    fn the_six_positions_have_the_published_times() {
        // The attack is the same small resistance into capacitors of 2, 4 or 8 microfarads; the
        // release of the first four is the capacitor into its resistor (0.1, 0.3, 0.9 and 1.8 s
        // for two thirds of the way, which the literature of the original rounds to 0.3, 0.8, 2
        // and 5 s for the whole of it).
        let wanted = [(0.2e-3, 0.14), (0.2e-3, 0.40), (0.2e-3, 1.17), (0.35e-3, 2.33)];
        for (position, (attack, release)) in wanted.into_iter().enumerate() {
            for held in [0.05, 2.0] {
                let measured = times(position, held);
                assert!((measured.0 - attack).abs() < 0.11e-3, "{position}: {measured:?}");
                assert!((measured.1 / release - 1.0).abs() < 0.1, "{position}: {measured:?}");
            }
        }
    }

    #[test]
    fn the_last_two_positions_hold_longer_after_a_sustained_level() {
        // Position 5: 2 s after a peak, 10 s after several. Position 6: 0.3 s after a peak, 10 s
        // after several, 25 s after sustained programme.
        let fifth = [0.05, 1.0, 10.0].map(|held| times(4, held).1);
        assert!(fifth[0] < 0.8 && fifth[1] > 2.0 && fifth[2] > 3.0, "{fifth:?}");
        let sixth = [0.05, 1.0, 10.0].map(|held| times(5, held).1);
        assert!(sixth[0] < 0.2 && sixth[1] > 2.5 && sixth[2] > 7.0, "{sixth:?}");
    }

    #[test]
    fn a_capacitor_switched_out_does_not_come_back_charged() {
        // The sixth position under a sustained level fills the slow capacitors; after ten seconds
        // on the first position they are empty, and going back to the sixth brings nothing down.
        let mut bench = Bench::new();
        bench.sine(14.0, 1000.0, 1.0, 5, 10.0);
        bench.silence(0, 10.0);
        assert!(bench.sidechain.reduction_db() > -0.01);
        bench.silence(5, 0.5);
        assert!(
            bench.sidechain.reduction_db() > -0.05,
            "{}",
            bench.sidechain.reduction_db()
        );
    }

    #[test]
    fn the_makeup_follows_the_threshold() {
        assert_eq!(makeup_db(0.0), 0.0);
        let steps: Vec<f64> = (0..=20).map(|step| makeup_db(step as f64 / 20.0)).collect();
        assert!(steps.windows(2).all(|pair| pair[1] >= pair[0]), "{steps:?}");
        assert!((3.5..5.0).contains(&steps[20]), "{steps:?}");
    }

    #[test]
    fn it_stays_finite_whatever_comes_in() {
        let mut bench = Bench::new();
        let ohms = bench.sidechain.output_ohms();
        for line in [0.0, 1e3, -1e3, 1e9, -1e9, 1e-30, 0.0] {
            for _ in 0..2000 {
                let y = bench.stage.process(line, bench.sidechain.control(), ohms);
                bench.sidechain.step(y, 1.0, &NETWORKS[5]);
                assert!(y.is_finite() && bench.sidechain.control().is_finite());
            }
        }
        // And it comes back.
        bench.silence(0, 5.0);
        assert!(
            bench.sidechain.reduction_db() > -0.5,
            "{}",
            bench.sidechain.reduction_db()
        );
        let output = bench.sine(-20.0, 1000.0, 1.0, 0, 0.1);
        assert!((rms_dbm(&output[output.len() / 2..]) + 20.0).abs() < 0.2);
    }
}
