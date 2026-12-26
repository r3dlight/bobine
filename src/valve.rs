//! The valve limiter: the other way of holding the level sent to the tape.
//!
//! It follows the circuit of the variable-mu limiters of the late fifties, the ones a tape machine
//! was fed through in the studios of the sixties, as described by P. Raffensperger, "Toward a Wave
//! Digital Filter Model of the Fairchild 670 Limiter", DAFx-12, 2012:
//!
//! - the input transformer steps the line up to the grids. Its leakage inductance and the
//!   capacitance of its secondary set the top of the band, its magnetising inductance the bottom,
//!   and its core takes its magnetising current through the resistance of the line;
//! - the signal goes through a push-pull pair of remote-cutoff triodes (6386), whose gain falls as
//!   their grids are biased more negative. The plate current follows the formula fitted in the
//!   paper to the data sheet of the valve;
//! - the plates work into the output transformer, which reflects the 600 Ω line onto them. The
//!   plate voltages swing with the signal, against the plate current: this local feedback sets the
//!   gain of the stage and most of its distortion, and it is solved at every sample together with
//!   the valves. The magnetising inductance of the transformer shunts the lows, the more so as
//!   the valves are biased back and their plate resistance rises;
//! - the cores of both transformers saturate and have hysteresis ([`Iron`]), which colours the
//!   lows, the more so as they go down;
//! - the control amplifier listens to the output (a feedback design) through its own transformer:
//!   a stage that ignores what is under a threshold, a gain, a rectifier that charges a capacitor
//!   through a small resistance (the attack), which empties through a large one (the release);
//! - the six positions of the time-constant switch are the six networks of the paper. In the last
//!   two, more capacitors fill slowly under a sustained level and hold the gain down for seconds.
//!
//! Where the figures come from: the valve, the transformers (turns, inductances, capacitances)
//! and the control amplifier are those of the paper; the turns agree with the replacement parts
//! sold for the original (1+1:9+9 in, 9+9:1+1 out, 1:17+17 to the control amplifier), whose
//! published figures give the resistance of the windings and the level each core takes. Three
//! things are not from the circuit and are marked below: the gain of the control amplifier, the
//! position of its inner trimmer, and what the iron of the cores is like.
//!
//! What is not modelled: the capacitor between the cathodes, taken as a perfect bypass (with the
//! values of the paper the lows would fall by 3 dB at 40 Hz, where the instruction manual gives
//! 1 dB); the top of the band of the output transformer; the power supply; the mismatch between
//! the two halves, hence any even harmonic; and the lateral/vertical mode. One control voltage
//! serves both channels: the stereo image does not move.
//!
//! Voltages are those of the circuit. A sine at 0 VU is +4 dBm on the line, 1.228 V RMS.

use crate::filters::{Biquad, Coeffs};
use std::f64::consts::TAU;
use std::sync::OnceLock;

/// Peak voltage on the line of a sine at 0 VU (+4 dBm in 600 ohms).
pub const ZERO_VU_VOLTS: f64 = 1.736_6;

/// The 6386 triode (equation 1 and table 1 of the paper).
const P: [f64; 8] = [3.981e-8, 2.383, 0.5, 0.1, 1.8, 0.5, -0.03922, 0.2];

/// What the grid voltage of a triode makes of its plate current, whatever the plate voltage.
#[derive(Clone, Copy)]
struct Grid {
    scale: f64,
    lift: f64,
}

impl Grid {
    #[inline]
    fn at(grid: f64) -> Self {
        // The formula is fitted to a grid below the cathode. A grid driven up to the cathode
        // starts to draw current, which holds it there: it is bent, not cut.
        let grid = if grid > -4.0 {
            -0.5 * soft_plus(-2.0 * grid)
        } else {
            grid
        };
        Self {
            scale: P[0] / (P[2] - P[3] * grid).powf(P[4]),
            lift: (-P[7] * grid).exp(),
        }
    }

    /// Plate current of one triode, in amperes, and how much it grows per volt on the plate.
    #[inline]
    fn current(self, plate: f64) -> (f64, f64) {
        let plate = plate.max(1.0);
        let bend = self.lift * (P[6] * plate).exp();
        let current = self.scale * plate.powf(P[1]) / (P[5] + bend);
        (current, current * (P[1] / plate - P[6] * bend / (P[5] + bend)))
    }
}

/// Plate current of one 6386 triode, in amperes, and how much it grows per volt on the plate.
#[inline]
fn triode(grid: f64, plate: f64) -> (f64, f64) {
    Grid::at(grid).current(plate)
}

/// Supply of the plates, bias of the grids with no limiting, and the cathode circuit: a resistor
/// to a negative voltage, shared by the two valves of a half.
const PLATE_VOLTS: f64 = 240.0;
const BIAS_VOLTS: f64 = -7.2;
const CATHODE_VOLTS: f64 = -3.1;
const CATHODE_OHMS: f64 = 705.0;
/// Each half of the stage is two triodes side by side.
const TRIODES: f64 = 2.0;
/// Passes of Newton's method on the voltage of the primary at each sample.
const PASSES: usize = 2;
/// The cathode voltage moves towards its new value as through a filter with this corner.
const CATHODE_SETTLING_HZ: f64 = 13_000.0;

/// The input transformer, seen from its primary (table 2 of the paper; 1+1:9+9 turns, 600 Ω from
/// the line, the two grid resistors of 100 kΩ across the secondary).
mod input {
    pub const TURNS: f64 = 9.0;
    pub const SOURCE_OHMS: f64 = 600.0;
    /// Resistance of the two windings together, seen from the primary: the figure of the
    /// replacement part (the paper has 10 Ω and 50 Ω, 10.6 Ω in all, and notes that its
    /// transformers lose less than the real ones).
    pub const WINDING_OHMS: f64 = 65.0;
    pub const PRIMARY_LEAK_HENRYS: f64 = 4e-3;
    pub const SECONDARY_LEAK_HENRYS: f64 = 1e-3;
    pub const WINDING_FARADS: f64 = 210e-12;
    pub const LOAD_OHMS: f64 = 200e3;
    pub const CORE_OHMS: f64 = 10e3;
    pub const MAGNETISING_HENRYS: f64 = 35.7;
    /// The core. The replacement part takes +24 dBu at 50 Hz: 17.4 V peak on the primary, which
    /// is this flux. Not from the circuit: the kind of iron, taken as a nickel alloy, as in most
    /// line input transformers (a narrow loop).
    pub const IRON: super::Iron = super::Iron::new(MAGNETISING_HENRYS, 0.0553, 0.05, 0.2);
}

/// The output transformer, seen from one half of its primary (9+9:1+1 turns: 4.5 from a half to
/// the line), loaded by the line and by the control amplifier.
mod output {
    /// Turns of one half of the primary for one of the secondary.
    pub const TURNS: f64 = 4.5;
    pub const LINE_OHMS: f64 = 600.0;
    pub const SIDECHAIN_OHMS: f64 = 1000.0;
    /// Resistance of the windings: 940 Ω seen from the whole primary for the replacement part,
    /// a quarter of it seen from a half (the paper has 5 Ω and 1 Ω).
    pub const WINDING_OHMS: f64 = 235.0;
    pub const CORE_OHMS: f64 = 10e3;
    pub const MAGNETISING_HENRYS: f64 = 35.7;
    /// The core. The replacement part gives +30 dBu at 50 Hz: 34.6 V peak on the line, 156 V on
    /// a half primary, which is this flux; its core is silicon steel (M6), whose loop is wider
    /// than that of a nickel alloy and whose permeability falls at low levels. Not from the
    /// circuit: how wide and how much, set from what such steel does.
    pub const IRON: super::Iron = super::Iron::new(MAGNETISING_HENRYS, 0.496, 0.15, 0.5);
}

/// The iron of a transformer: what magnetising current a flux calls for.
///
/// Two things add up. The first depends on the flux alone: the current of the inductance, which
/// grows much faster once the core nears saturation. The second is the hysteresis: a current
/// that goes with the direction in which the flux moves, and turns round over a short stretch of
/// flux when that direction changes. It is the irreversible part of the model of Jiles and
/// Atherton (the magnetisation lags behind and catches up at a pace set by the distance left),
/// written with the flux as what is given, since a winding fed by a voltage sets the flux. It does
/// not depend on the speed, only on the path: the loop, its smaller loops inside, and a
/// permeability that falls at low levels all come from it.
#[derive(Clone, Copy, Debug)]
pub struct Iron {
    /// Amperes per weber of the part that depends on the flux alone.
    per_weber: f64,
    /// Flux at which the core takes twice the current its inductance calls for.
    knee: f64,
    /// The current the hysteresis ends up at, in amperes, on either side.
    coercive: f64,
    /// Stretch of flux over which it turns round, in webers.
    reach: f64,
    /// Amperes per weber on a signal too small to turn the hysteresis round.
    small: f64,
}

impl Iron {
    /// `henrys` is the inductance on a small signal, the one a bridge measures. `coercive` is
    /// given as a share of the current of that inductance at the knee. `stiff` is the share of
    /// the small-signal current that the hysteresis takes: loops too small to turn it round see
    /// it as more inductance to feed, so the larger ones find the core easier, by that share.
    pub const fn new(henrys: f64, knee: f64, coercive: f64, stiff: f64) -> Self {
        let coercive = coercive * knee / henrys;
        Self {
            per_weber: (1.0 - stiff) / henrys,
            knee,
            coercive,
            reach: coercive * henrys / stiff,
            small: 1.0 / henrys,
        }
    }

    /// With the flux at `flux`, coming from the state of `core`: the magnetising current, how
    /// much it grows per weber, and the current of the hysteresis to keep if the step is taken.
    ///
    /// `pushed` is how hard the iron is pushed. Above 1, the core is taken to be that many times
    /// smaller than the real one: it meets the same flux with that much less iron, so it
    /// saturates that much sooner and its loop weighs that much more, while a small signal finds
    /// the same inductance. Below 1, that share of the real core is mixed with an inductance and
    /// nothing else, which is all that is left at 0.
    #[inline]
    fn at(&self, core: &Core, flux: f64, pushed: f64) -> (f64, f64, f64) {
        let smaller = pushed.max(1.0);
        let scaled = flux * smaller;
        let bent = (scaled / self.knee).powi(4);
        let (lag, turning) = self.turn(core, flux, pushed);
        let current = (scaled * self.per_weber * (1.0 + bent) + lag) / smaller;
        let slope = self.per_weber * (1.0 + 5.0 * bent) + turning;
        let share = pushed.min(1.0);
        (
            share * current + (1.0 - share) * flux * self.small,
            share * slope + (1.0 - share) * self.small,
            lag,
        )
    }

    /// The current of the hysteresis once the flux is at `flux`, in the amperes of the core as
    /// `pushed` takes it, and how much it grows per weber.
    #[inline]
    fn turn(&self, core: &Core, flux: f64, pushed: f64) -> (f64, f64) {
        let moved = (flux - core.flux) * pushed.max(1.0);
        let (towards, sign) = if moved >= 0.0 {
            (self.coercive, 1.0)
        } else {
            (-self.coercive, -1.0)
        };
        // exp(-x) for the way left, by a quotient that is cheaper, never negative and falls
        // like it.
        let way = moved.abs() / self.reach;
        let left = 1.0 / (1.0 + way + 0.5 * way * way);
        (
            towards + (core.lag - towards) * left,
            (towards - core.lag) * sign * (1.0 + way) * left * left / self.reach,
        )
    }
}

/// What a core remembers: its flux, in volt-seconds on the winding, and where its hysteresis is.
#[derive(Clone, Copy, Debug, Default)]
struct Core {
    flux: f64,
    lag: f64,
}

/// What the line loads one half of the primary with, in ohms, and the share of the voltage of a
/// half primary that reaches the line, turns included.
fn output_load() -> (f64, f64) {
    let line = 1.0 / (1.0 / output::LINE_OHMS + 1.0 / output::SIDECHAIN_OHMS);
    let turns = output::TURNS * output::TURNS;
    let series = output::WINDING_OHMS + turns * line;
    (series, turns * line / series / output::TURNS)
}

/// The control amplifier. Its input is the output of the limiter through a transformer and the
/// threshold control (the "AC threshold" of the original, 0 to 1). The transformer steps up 17
/// times; fed from 600 Ω into 1380 Ω beside its load of 152 kΩ (526 Ω seen from the line), it
/// gives 6.6 times the output, and each half of the amplifier gets half of that.
const DETECTOR_GAIN: f64 = 3.3;
/// That transformer does not pass the very bottom: its magnetising inductance (5.7 H) against the
/// 418 Ω it is fed from.
const DETECTOR_ABOVE_HZ: f64 = 418.0 / (TAU * 5.7);
/// Dead zone of the first stage, in volts, set by a trimmer inside the original (the "DC
/// threshold", 0 to 1): 12.2 × (position + 0.1).
const fn dead_zone(trimmer: f64) -> f64 {
    12.2 * (trimmer + 0.1)
}
/// Where the trimmer is left. Not from the circuit: the instruction manual gives curves for
/// several positions and leaves the choice to whoever lines the unit up. Here, with the threshold
/// control at its highest, the limiting sets in a decibel under 0 VU and holds the output
/// around +3 VU.
const TRIMMER: f64 = 0.6;
/// The paper gives 8.4 for the two stages that follow. Not from the circuit as it stands: it is
/// multiplied by eight, which brings the three curves of the instruction manual as close as they
/// come (1.2 dB root mean square, see the tests).
const AMPLIFIER_GAIN: f64 = 8.0 * 8.4;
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

/// Cathode voltage the stage settles on with no signal and this control voltage (0 or less).
fn resting_cathode(control: f64) -> f64 {
    let mut cathode = 8.0;
    for _ in 0..60 {
        let (current, _) = triode(BIAS_VOLTS + control - cathode, PLATE_VOLTS - cathode);
        cathode += 0.5 * (CATHODE_VOLTS + CATHODE_OHMS * TRIODES * current - cathode);
    }
    cathode
}

/// Volts on the line per volt of signal on each grid, in the middle of the band, with this
/// control voltage: the two halves pull the primary apart, against the load of the line and
/// against their own plates.
fn stage_gain(control: f64) -> f64 {
    let cathode = resting_cathode(control);
    let (grid, plate) = (BIAS_VOLTS + control - cathode, PLATE_VOLTS - cathode);
    let step = 1e-3;
    let transconductance = (triode(grid + step, plate).0 - triode(grid - step, plate).0) / (2.0 * step);
    let (_, plate_slope) = triode(grid, plate);
    let (series, to_line) = output_load();
    let load = 1.0 / series + 1.0 / output::CORE_OHMS;
    2.0 * TRIODES * transconductance / (load + 2.0 * TRIODES * plate_slope) * to_line
}

/// Lowest control voltage of [`gain_db`], where the valves are cut off.
const DEEPEST_CONTROL: usize = 120;

/// Gain of the stage on a small signal for each volt of control voltage, in decibels (0 or less).
fn gains() -> &'static [f64; DEEPEST_CONTROL + 1] {
    static GAINS: OnceLock<[f64; DEEPEST_CONTROL + 1]> = OnceLock::new();
    GAINS.get_or_init(|| {
        let open = stage_gain(0.0);
        std::array::from_fn(|volts| 20.0 * (stage_gain(-(volts as f64)) / open).max(1e-7).log10())
    })
}

/// Gain of the stage on a small signal with this control voltage (0 or less), in decibels.
fn gain_db(control: f64) -> f64 {
    let gains = gains();
    let at = (-control).clamp(0.0, DEEPEST_CONTROL as f64 - 1e-9);
    let below = at as usize;
    gains[below] + (gains[below + 1] - gains[below]) * (at - below as f64)
}

/// What does not change from one sample to the next, for a given sample rate.
#[derive(Clone, Copy, Debug)]
pub struct Circuit {
    /// Seconds per sample.
    step: f64,
    /// The top of the band of the input transformer.
    input_top: Coeffs,
    /// What the core of the input transformer sees, in ohms, and the resistance it is fed
    /// through.
    input_seen: f64,
    input_series: f64,
    /// Share of a step in the level that the transformer of the control amplifier still passes
    /// one sample later.
    detector_bottom: f64,
    /// Share of the way the cathode voltage moves towards its new value at each sample.
    cathode_settling: f64,
    /// Volts on each grid per volt on the line: the step attenuator of the original, set so that
    /// the limiter has a gain of one with no limiting.
    drive: f64,
    /// What loads a half primary besides the valves and the magnetising current, in siemens, and
    /// the share of its voltage that reaches the line.
    load: f64,
    to_line: f64,
    /// How hard the cores of the transformers are pushed: 1 for the real ones (see [`Iron`]).
    iron: f64,
}

impl Circuit {
    /// `sample_rate` is the rate the stage runs at, oversampling included.
    pub fn new(sample_rate: f64) -> Self {
        // The top: the leakage inductances in series, into the capacitance of the secondary and
        // the grid resistors, all brought to the primary. A filter of order two.
        let turns = input::TURNS * input::TURNS;
        let series = input::SOURCE_OHMS + input::WINDING_OHMS;
        let leak = input::PRIMARY_LEAK_HENRYS + input::SECONDARY_LEAK_HENRYS / turns;
        let capacitance = input::WINDING_FARADS * turns;
        let load = input::LOAD_OHMS / turns;
        let resonance = ((1.0 + series / load) / (leak * capacitance)).sqrt();
        let damping = series / leak + 1.0 / (load * capacitance);
        // The bottom: the magnetising inductance against everything it sees.
        let seen = 1.0 / (1.0 / series + 1.0 / input::CORE_OHMS + 1.0 / load);
        let (series, to_line) = output_load();
        // Worked out once, here and not while the audio runs.
        gains();
        Self {
            step: 1.0 / sample_rate,
            input_top: Coeffs::lowpass(sample_rate, resonance / TAU, resonance / damping),
            input_seen: seen,
            input_series: series,
            detector_bottom: 1.0 / (1.0 + TAU * DETECTOR_ABOVE_HZ / sample_rate),
            cathode_settling: 1.0 - (-TAU * CATHODE_SETTLING_HZ / sample_rate).exp(),
            drive: 1.0 / stage_gain(0.0),
            load: 1.0 / series + 1.0 / output::CORE_OHMS,
            to_line,
            iron: 1.0,
        }
    }

    /// How many times smaller than the real ones the cores of the transformers are taken to be:
    /// 0 (no iron at all) to 8.
    pub fn set_iron(&mut self, pushed: f64) {
        self.iron = pushed.clamp(0.0, 8.0);
    }
}

/// A filter of order one that lets everything through but the very bottom.
#[derive(Clone, Copy, Debug, Default)]
struct Bottom {
    input: f64,
    output: f64,
}

impl Bottom {
    #[inline]
    fn process(&mut self, kept: f64, x: f64) -> f64 {
        self.output = kept * (self.output + x - self.input);
        self.input = x;
        self.output
    }
}

/// The signal amplifier of one channel: the input transformer, the two halves of valves and the
/// output transformer.
#[derive(Clone, Copy, Debug)]
pub struct Stage {
    input_top: Biquad,
    /// The core of the input transformer, and the voltage across it.
    input_core: Core,
    input_volts: f64,
    /// Voltage of the cathodes, which follows the current of the valves.
    cathode: f64,
    /// Voltage across a half primary: one plate goes down by as much as the other goes up.
    primary: f64,
    /// The core of the output transformer; its flux is in volt-seconds on a half primary.
    core: Core,
    detector_bottom: Bottom,
    heard: f64,
}

impl Default for Stage {
    fn default() -> Self {
        Self {
            input_top: Biquad::default(),
            input_core: Core::default(),
            input_volts: 0.0,
            cathode: resting_cathode(0.0),
            primary: 0.0,
            core: Core::default(),
            detector_bottom: Bottom::default(),
            heard: 0.0,
        }
    }
}

impl Stage {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// One sample through the limiter. `line` is the input in volts on the line, `control` the
    /// control voltage (0 or less). The output is in volts on the line.
    #[inline]
    pub fn process(&mut self, circuit: &Circuit, line: f64, control: f64) -> f64 {
        let line = self.input_top.process(&circuit.input_top, line);
        // The core of the input transformer takes its magnetising current through the
        // resistance of the line and of the windings: what is lost there is missing on the grids.
        // The voltage across the core is the one at which that current is the one its flux calls
        // for, the flux being what this voltage adds up to.
        let half_step = 0.5 * circuit.step;
        let fed = circuit.input_seen / circuit.input_series;
        let mut across = self.input_volts;
        for _ in 0..PASSES {
            let flux = self.input_core.flux + half_step * (across + self.input_volts);
            let (current, slope, _) = input::IRON.at(&self.input_core, flux, circuit.iron);
            let excess = across - fed * line + circuit.input_seen * current;
            across -= excess / (1.0 + circuit.input_seen * slope * half_step);
        }
        if across.is_finite() {
            // The hysteresis is left where the voltage found puts it.
            let flux = self.input_core.flux + half_step * (across + self.input_volts);
            let (lag, _) = input::IRON.turn(&self.input_core, flux, circuit.iron);
            self.input_core = Core { flux, lag };
        } else {
            (across, self.input_core) = (0.0, Core::default());
        }
        self.input_volts = across;
        // What is across the core is what the line gives, less what the magnetising current
        // loses in the resistance it comes through.
        let swing = circuit.drive * across / fed;
        let grid = BIAS_VOLTS + control - self.cathode;
        let plate = PLATE_VOLTS - self.cathode;
        // The voltage across the half primary is the one at which the difference between the
        // currents of the two halves is what the line, the core and the magnetising inductance
        // take. The plates move with it, so the currents depend on it: Newton's method, from the
        // voltage of the sample before, which is never far.
        let (pushing, pulling) = (Grid::at(grid + swing), Grid::at(grid - swing));
        let mut primary = self.primary;
        let mut sum = 0.0;
        for _ in 0..PASSES {
            let (push, push_slope) = pushing.current(plate - primary);
            let (pull, pull_slope) = pulling.current(plate + primary);
            let flux = self.core.flux + half_step * (primary + self.primary);
            let (magnetising, magnetising_slope, _) = output::IRON.at(&self.core, flux, circuit.iron);
            let excess = TRIODES * (push - pull) - circuit.load * primary - magnetising;
            let slope = -TRIODES * (push_slope + pull_slope) - circuit.load - half_step * magnetising_slope;
            primary -= excess / slope;
            sum = TRIODES * (push + pull);
        }
        if primary.is_finite() {
            let flux = self.core.flux + half_step * (primary + self.primary);
            let (lag, _) = output::IRON.turn(&self.core, flux, circuit.iron);
            self.core = Core { flux, lag };
        } else {
            (primary, self.core) = (0.0, Core::default());
        }
        self.primary = primary;
        // The capacitor between the cathodes takes the signal off them: they follow the mean
        // current of the two halves. The voltage of the sample before is used, as in the paper,
        // and moved only part of the way: more current raises the cathodes, which lowers the
        // current, and the full step would overshoot and ring.
        self.cathode += circuit.cathode_settling * (CATHODE_VOLTS + CATHODE_OHMS * 0.5 * sum - self.cathode);
        let output = primary * circuit.to_line;
        self.heard = self.detector_bottom.process(circuit.detector_bottom, output);
        output
    }

    /// What the control amplifier gets of the last output, in volts on the line.
    #[inline]
    pub fn heard(&self) -> f64 {
        self.heard
    }
}

/// The control amplifier and its time-constant network, for all the channels together.
#[derive(Clone, Copy, Debug)]
pub struct Sidechain {
    /// Voltages across the three capacitors (0 or more; the grids get the first one, negated).
    charge: [f64; 3],
    /// Seconds per sample.
    step: f64,
    gain: f64,
    dead_zone: f64,
}

impl Sidechain {
    /// `sample_rate` is the rate the stage runs at, oversampling included.
    pub fn new(sample_rate: f64) -> Self {
        Self {
            charge: [0.0; 3],
            step: 1.0 / sample_rate,
            gain: AMPLIFIER_GAIN,
            dead_zone: dead_zone(TRIMMER),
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

    /// Takes what the control amplifier gets of the output of the limiter, in volts (the loudest
    /// channel), and moves the control voltage on by one sample. `threshold` is the threshold
    /// control, 0 (no limiting) to 1.
    #[inline]
    pub fn step(&mut self, heard: f64, threshold: f64, network: &Network) {
        let [first, second, third] = self.charge;
        // The first stage does nothing of what is under its dead zone (equation 10); both halves
        // of the wave count, so the absolute value is enough.
        let wiper = DETECTOR_GAIN * threshold * heard.abs();
        let stage = soft_plus(wiper - self.dead_zone) - soft_plus(-wiper - self.dead_zone);
        let swing = (self.gain * stage).min(AMPLIFIER_SWING_VOLTS);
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

    const RATE: f64 = 192_000.0;

    fn dbm(volts_rms: f64) -> f64 {
        20.0 * (volts_rms / 0.7746).log10()
    }

    fn volts_peak(dbm: f64) -> f64 {
        0.7746 * 10f64.powf(dbm / 20.0) * std::f64::consts::SQRT_2
    }

    /// A limiter with one channel.
    struct Bench {
        circuit: Circuit,
        stage: Stage,
        sidechain: Sidechain,
        clock: usize,
    }

    impl Bench {
        fn new() -> Self {
            Self {
                circuit: Circuit::new(RATE),
                stage: Stage::default(),
                sidechain: Sidechain::new(RATE),
                clock: 0,
            }
        }

        fn with(trimmer: f64, gain: f64) -> Self {
            let mut bench = Self::new();
            bench.sidechain.dead_zone = dead_zone(trimmer);
            bench.sidechain.gain = gain;
            bench
        }

        /// A sine of `level` dBm at `frequency` for `seconds`; what comes out.
        fn sine(&mut self, level: f64, frequency: f64, threshold: f64, position: usize, seconds: f64) -> Vec<f64> {
            let peak = if level.is_finite() { volts_peak(level) } else { 0.0 };
            (0..(seconds * RATE) as usize)
                .map(|_| {
                    let line = peak * (TAU * frequency * self.clock as f64 / RATE).sin();
                    self.clock += 1;
                    let y = self.stage.process(&self.circuit, line, self.sidechain.control());
                    self.sidechain.step(self.stage.heard(), threshold, &NETWORKS[position]);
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

    /// Level of a harmonic of a sine of `frequency` against the fundamental, in decibels, over
    /// the last half of `signal`, which must start on a whole period.
    fn harmonic_db(signal: &[f64], frequency: f64, harmonic: f64) -> f64 {
        let size = |multiple: f64| {
            let (mut sine, mut cosine) = (0.0, 0.0);
            for (n, y) in signal.iter().enumerate().skip(signal.len() / 2) {
                let phase = TAU * frequency * multiple * n as f64 / RATE;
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
        let (mut error, mut worst) = (0.0, 0.0f64);
        for (threshold, trimmer, wanted) in sheet {
            for (level, wanted) in levels.iter().zip(wanted) {
                let mut bench = Bench::with(trimmer, AMPLIFIER_GAIN);
                let output = bench.sine(*level, 1000.0, threshold, 0, 0.3);
                let measured = rms_dbm(&output[output.len() * 2 / 3..]);
                worst = worst.max((measured - wanted).abs());
                error += (measured - wanted) * (measured - wanted);
            }
        }
        let rms = (error / 21.0f64).sqrt();
        assert!(rms < 1.3 && worst < 3.1, "{rms} {worst}");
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
    fn the_transformers_keep_the_band_of_the_instruction_manual() {
        // "40 cycles to 15 kc ± 1 db." Below and above, they let go.
        let gain = |frequency: f64| {
            let mut bench = Bench::new();
            let output = bench.sine(-20.0, frequency, 0.0, 0, 2.0);
            rms_dbm(&output[output.len() / 2..]) + 20.0
        };
        for frequency in [40.0, 100.0, 1_000.0, 5_000.0, 10_000.0, 15_000.0] {
            let gain = gain(frequency);
            assert!(gain.abs() < 0.8, "{frequency} Hz: {gain} dB");
        }
        let (bottom, lower, top) = (gain(10.0), gain(20.0), gain(20_000.0));
        assert!(
            (-3.0..-1.5).contains(&bottom) && (-1.0..-0.3).contains(&lower),
            "{bottom} {lower}"
        );
        assert!((-2.5..-1.0).contains(&top), "{top}");
    }

    #[test]
    fn the_lows_thin_out_a_little_under_deep_limiting() {
        // Biased back, the valves have a higher plate resistance, and the magnetising inductance
        // of the output transformer shunts more of the lows.
        let lows_against_mids = |threshold: f64| {
            let level = |frequency: f64| {
                let mut bench = Bench::new();
                // A loud tone in the middle of the band holds the gain down or not; the quiet one
                // rides on it.
                let quiet = volts_peak(-20.0);
                let loud = volts_peak(14.0);
                let count = (2.0 * RATE) as usize;
                let (mut sine, mut cosine) = (0.0, 0.0);
                for n in 0..count {
                    let time = n as f64 / RATE;
                    let line = loud * (TAU * 3_000.0 * time).sin() + quiet * (TAU * frequency * time).sin();
                    let y = bench.stage.process(&bench.circuit, line, bench.sidechain.control());
                    bench.sidechain.step(bench.stage.heard(), threshold, &NETWORKS[3]);
                    if n >= count / 2 {
                        sine += y * (TAU * frequency * time).sin();
                        cosine += y * (TAU * frequency * time).cos();
                    }
                }
                20.0 * sine.hypot(cosine).log10()
            };
            level(20.0) - level(400.0)
        };
        let (open, held) = (lows_against_mids(0.0), lows_against_mids(1.0));
        assert!(held < open - 0.3 && held > open - 3.0, "{open} {held}");
    }

    #[test]
    fn the_two_halves_cancel_the_even_harmonics_and_the_odd_ones_grow_with_the_level() {
        let third = |frequency: f64, level: f64, threshold: f64| {
            let mut bench = Bench::new();
            let output = bench.sine(level, frequency, threshold, 1, 2.0);
            // The cores keep a trace of how the tone started, which is all that is left of the
            // even harmonics.
            assert!(harmonic_db(&output, frequency, 2.0) < -110.0);
            let third = harmonic_db(&output, frequency, 3.0);
            (third, bench.sidechain.reduction_db())
        };
        // 0 VU with no limiting: a clean line amplifier, 0.02 %.
        let (clean, _) = third(1_000.0, 4.0, 0.0);
        assert!((-78.0..-70.0).contains(&clean), "{clean}");
        // "Less than 1 % at any level up to +18 dbm output."
        let (loud, _) = third(1_000.0, 18.0, 0.0);
        assert!(loud > clean + 20.0 && loud < -40.0, "{loud}");
        // The cores of the transformers add to it at the bottom of the band.
        let (low, _) = third(30.0, 18.0, 0.0);
        assert!(low > loud + 2.0 && low < -36.0, "{low}");
        // Held some 9 dB down, the valves work on the bent part of their curve.
        let (limited, reduction) = third(1_000.0, 16.0, 1.0);
        assert!((-12.0..-6.0).contains(&reduction), "{reduction}");
        assert!(limited > -60.0 && limited < -40.0, "{limited}");
    }

    /// The current a core takes over the last of `turns` turns of a sine of flux of this size.
    fn loop_of(iron: &Iron, size: f64, turns: usize) -> Vec<(f64, f64)> {
        let mut core = Core::default();
        let steps = 2_000;
        let mut traced = Vec::new();
        for n in 0..turns * steps {
            let flux = size * (TAU * n as f64 / steps as f64).sin();
            let (current, _, lag) = iron.at(&core, flux, 1.0);
            core = Core { flux, lag };
            if n >= (turns - 1) * steps {
                traced.push((flux, current));
            }
        }
        traced
    }

    #[test]
    fn a_core_draws_a_loop_and_loses_energy_in_it() {
        for iron in [input::IRON, output::IRON] {
            let traced = loop_of(&iron, 2.0 * iron.knee, 3);
            // Where the flux of a wide loop crosses zero the current is the coercive one, on the
            // side the flux is going to.
            let rising = traced
                .windows(2)
                .find(|pair| pair[0].0 < 0.0 && pair[1].0 >= 0.0)
                .unwrap()[1]
                .1;
            assert!((rising / iron.coercive - 1.0).abs() < 0.1, "{rising} {}", iron.coercive);
            // The next turn follows the same loop, and going round it costs energy: the integral
            // of the current over the flux.
            let again = loop_of(&iron, 2.0 * iron.knee, 4);
            assert!(traced
                .iter()
                .zip(&again)
                .all(|(one, other)| (one.1 - other.1).abs() < 1e-3 * iron.coercive));
            let lost: f64 = traced
                .windows(2)
                .map(|pair| 0.5 * (pair[0].1 + pair[1].1) * (pair[1].0 - pair[0].0))
                .sum();
            assert!(lost > 0.0);
            // A loop a hundred times smaller is thinner still for its size: it loses less than
            // a hundredth of a hundredth.
            let small = loop_of(&iron, 0.02 * iron.knee, 3);
            let lost_small: f64 = small
                .windows(2)
                .map(|pair| 0.5 * (pair[0].1 + pair[1].1) * (pair[1].0 - pair[0].0))
                .sum();
            assert!(lost_small > 0.0 && lost_small < lost * 1e-4, "{lost_small} {lost}");
        }
    }

    #[test]
    fn a_core_has_its_published_inductance_on_a_small_signal_and_is_easier_on_a_larger_one() {
        let henrys = |iron: &Iron, size: f64| {
            // The part of the current that follows the flux, over a turn.
            let traced = loop_of(iron, size, 3);
            let along: f64 = traced.iter().map(|(flux, current)| flux * current).sum();
            let flux: f64 = traced.iter().map(|(flux, _)| flux * flux).sum();
            flux / along
        };
        for iron in [input::IRON, output::IRON] {
            let small = henrys(&iron, 1e-4 * iron.knee);
            assert!((small / 35.7 - 1.0).abs() < 0.01, "{small}");
            let working = henrys(&iron, 0.5 * iron.knee);
            assert!(working > 1.05 * small, "{working}");
            // Past the knee it saturates: the inductance collapses.
            let saturated = henrys(&iron, 1.5 * iron.knee);
            assert!(saturated < 0.5 * small, "{saturated}");
        }
    }

    #[test]
    fn the_slope_given_with_the_current_is_the_right_one() {
        // Newton's method relies on it, in both transformers.
        for iron in [input::IRON, output::IRON] {
            for (held, lag) in [(0.0, 0.0), (0.3, 0.5), (-0.8, -1.0), (1.1, 0.2)] {
                let core = Core {
                    flux: held * iron.knee,
                    lag: lag * iron.coercive,
                };
                for moved in [-0.4, -0.01, 0.003, 0.2] {
                    let flux = core.flux + moved * iron.knee;
                    let step = 1e-7 * iron.knee;
                    let (_, slope, _) = iron.at(&core, flux, 1.0);
                    let measured =
                        (iron.at(&core, flux + step, 1.0).0 - iron.at(&core, flux - step, 1.0).0) / (2.0 * step);
                    assert!((slope / measured - 1.0).abs() < 1e-4, "{slope} {measured}");
                    assert!(slope > 0.0);
                }
            }
        }
    }

    #[test]
    fn turning_the_iron_down_on_a_magnetised_core_does_not_jolt_the_output() {
        // A loud low note leaves the hysteresis at its coercive current; the control then goes
        // from eight to nothing, as fast as the machine lets it, with the note still playing.
        let mut bench = Bench::new();
        let mut loudest = 0.0f64;
        let count = (2.0 * RATE) as usize;
        for n in 0..count {
            let time = n as f64 / RATE;
            let pushed = (8.0 * (1.0 - (time - 1.0) / 0.02)).clamp(0.0, 8.0);
            bench.circuit.set_iron(pushed);
            let line = volts_peak(10.0) * (TAU * 40.0 * time).sin();
            let y = bench.stage.process(&bench.circuit, line, 0.0);
            if time > 0.5 {
                loudest = loudest.max(y.abs());
            }
        }
        // Nothing sticks out of the note: it is never more than a decibel above itself.
        assert!(loudest < 1.12 * volts_peak(10.0), "{loudest}");
        // With no iron left, the stage is the clean one, whatever the cores remember.
        let mut clean = Bench::new();
        clean.circuit.set_iron(0.0);
        let (mut difference, mut power) = (0.0, 0.0);
        for n in 0..(0.5 * RATE) as usize {
            let line = volts_peak(10.0) * (TAU * 40.0 * (2.0 + n as f64 / RATE)).sin();
            let (one, other) = (
                bench.stage.process(&bench.circuit, line, 0.0),
                clean.stage.process(&clean.circuit, line, 0.0),
            );
            if n as f64 > 0.3 * RATE {
                difference += (one - other) * (one - other);
                power += other * other;
            }
        }
        assert!(difference < 1e-6 * power, "{}", difference / power);
    }

    #[test]
    fn the_iron_colours_the_lows_and_more_so_as_they_go_down() {
        let third = |frequency: f64, level: f64| {
            let mut bench = Bench::new();
            let output = bench.sine(level, frequency, 0.0, 1, 2.0);
            harmonic_db(&output, frequency, 3.0)
        };
        // At 0 VU: 0.3 % at 30 Hz, a third of it at 50 Hz, and nothing of the iron left at 1 kHz.
        let (deep, low, middle) = (third(30.0, 4.0), third(50.0, 4.0), third(1_000.0, 4.0));
        assert!((-54.0..-49.0).contains(&deep), "{deep}");
        assert!((-63.0..-58.0).contains(&low), "{low}");
        assert!(middle < low - 10.0, "{middle}");
        // Down there it is the hysteresis, which follows the level: ten decibels less in, ten
        // less of the third harmonic against the tone.
        let quiet = third(30.0, -16.0);
        assert!((quiet - (deep - 20.0)).abs() < 1.5, "{quiet} {deep}");
        // And the cores saturate where the replacement parts say they do: a few per cent at
        // 50 Hz once past +24 dBu on the input.
        let pushed = third(50.0, 26.0);
        assert!((-36.0..-28.0).contains(&pushed), "{pushed}");
    }

    /// Seconds a burst takes to bring the gain down by two thirds of where it settles, and
    /// seconds the gain takes to come back by two thirds once it stops.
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
        // for the voltage to fall by two thirds, which the literature of the original rounds to
        // 0.3, 0.8, 2 and 5 s for the whole of it).
        let wanted = [(0.2e-3, 0.13), (0.2e-3, 0.36), (0.25e-3, 1.05), (0.4e-3, 2.10)];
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
        assert!(fifth[0] < 0.7 && fifth[1] > 2.0 && fifth[2] > 2.8, "{fifth:?}");
        let sixth = [0.05, 1.0, 10.0].map(|held| times(5, held).1);
        assert!(sixth[0] < 0.2 && sixth[1] > 2.0 && sixth[2] > 7.0, "{sixth:?}");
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
    fn it_stays_finite_whatever_comes_in() {
        let mut bench = Bench::new();
        for line in [0.0, 1e3, -1e3, 1e9, -1e9, 1e-30, 0.0] {
            for _ in 0..2000 {
                let y = bench.stage.process(&bench.circuit, line, bench.sidechain.control());
                bench.sidechain.step(bench.stage.heard(), 1.0, &NETWORKS[5]);
                assert!(y.is_finite() && bench.sidechain.control().is_finite(), "{line}");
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
