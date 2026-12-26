//! The whole tape machine, independent of the plugin framework.
//!
//! Signal path of each track:
//!
//! 1. input gain: how hard the tape is driven, and the glue, which holds that level, the same on
//!    every track: either a gentle compression ([`crate::glue`]) or a valve limiter of the late
//!    fifties ([`crate::valve`]), oversampled;
//! 2. record equalisation, which lifts the highs before the tape, so that they saturate first;
//! 3. the tape itself ([`crate::tape`]), oversampled;
//! 4. playback equalisation, the exact opposite of step 2;
//! 5. the playback amplifier, which is where the warmth of a machine comes from as much as from
//!    the tape: body in the low mids, softer top, and (in step 3) even harmonics;
//! 6. the playback head: a rolloff in the extreme highs (done with the tape, at its rate), a bump
//!    in the lows and a rolloff below it;
//! 7. tape hiss;
//! 8. wow and flutter ([`crate::flutter`]);
//! 9. blend with the untouched signal (delayed by as much, wow and flutter included), then output
//!    gain.

use crate::filters::{Biquad, Coeffs};
use crate::flutter::{DelayLine, Interpolator, Transport, BASE_DELAY_SECONDS};
use crate::glue::Glue;
use crate::oversample::{Oversampler, MAX_FACTOR};
use crate::tape::{Tape, TapeParams};
use crate::valve::{Circuit, Sidechain, Stage, NETWORKS, ZERO_VU_VOLTS};

/// Peak amplitude of a sine at 0 VU: −18 dBFS.
pub const ZERO_VU: f64 = 0.125_892_541;

/// Field on the tape per unit of input for the reference tape: about 0.8 % of third harmonic at
/// 0 VU and 2.7 % nine decibels above (measured through the whole machine).
const DRIVE: f64 = 3.8;

/// The controls are followed in steps of this many samples.
const BLOCK: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    /// 7.5 inches per second: deep bump, soft highs, more hiss and wow.
    Slow,
    /// 15 inches per second, the usual studio speed.
    Medium,
    /// 30 inches per second: cleaner and more open, with a higher bump and lighter deep lows.
    Fast,
}

impl Speed {
    pub fn inches_per_second(self) -> f64 {
        match self {
            Speed::Slow => 7.5,
            Speed::Medium => 15.0,
            Speed::Fast => 30.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Formula {
    /// High-output tape of the late eighties and after: more headroom, less hiss.
    Modern,
    /// The studio standard of the seventies and eighties.
    Classic,
    /// An older oxide: saturates sooner, more even harmonics, more hiss, softer highs.
    Vintage,
}

/// What the glue is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limiter {
    /// A gentle compressor with a wide knee, which lets the attacks through.
    Soft,
    /// A valve limiter, with its time-constant switch on one of the six positions (0 to 5). The
    /// glue control is its threshold.
    Valve(usize),
}

/// Position of every control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Level sent to the tape, in decibels.
    pub input_db: f64,
    /// Level after the machine, in decibels.
    pub output_db: f64,
    pub speed: Speed,
    pub formula: Formula,
    /// Head bump, 0 to 1.
    pub bump: f64,
    /// Playback highs, −1 (dark) to 1 (bright).
    pub highs: f64,
    /// Wow and flutter, 0 to 1.
    pub flutter: f64,
    /// Tape hiss, 0 (none) to 1.
    pub hiss: f64,
    /// Share of the processed signal, 0 to 1.
    pub mix: f64,
    /// Colour of the electronics, 0 (none) to 1: fuller low mids, softer highs, more even
    /// harmonics.
    pub warmth: f64,
    /// Compression of the level sent to the tape, 0 (none) to 1.
    pub glue: f64,
    pub limiter: Limiter,
    /// How hard the iron of the transformers of the valve limiter is pushed: 0 (none), 1 (the
    /// real cores) to 8 (cores eight times smaller).
    pub iron: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            input_db: 0.0,
            output_db: 0.0,
            speed: Speed::Medium,
            formula: Formula::Classic,
            bump: 0.5,
            highs: 0.0,
            flutter: 0.15,
            hiss: 0.1,
            mix: 1.0,
            warmth: 0.3,
            glue: 0.2,
            limiter: Limiter::Soft,
            iron: 1.0,
        }
    }
}

/// With the warmth at 100 %: lift of the low mids and cut of the highs, in decibels, and offset
/// added to the working point of the tape.
const WARMTH_BODY_DB: f64 = 4.0;
const WARMTH_TOP_DB: f64 = -3.5;
const WARMTH_ASYMMETRY: f64 = 0.3;

/// What the controls come down to. Every value glides to its target, so that turning a knob or
/// switching the speed makes no click.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Voicing {
    drive: f64,
    reversible: f64,
    asymmetry: f64,
    emphasis_hz: f64,
    emphasis_db: f64,
    bump_hz: f64,
    bump_db: f64,
    loss_hz: f64,
    highs_db: f64,
    warmth: f64,
    glue: f64,
    hiss: f64,
    flutter: f64,
    flutter_rate: f64,
    flutter_depth: f64,
    /// Gain after the tape that brings a sine at 0 VU back to the level it came in with.
    makeup: f64,
}

/// What a kind of tape changes: the tape itself, its hiss (dB) and the share of the highs it keeps.
fn formula_tape(formula: Formula) -> (TapeParams, f64, f64) {
    // (headroom, dB) (reversible share) (asymmetry) (hiss, dB) (highs kept)
    let (headroom_db, reversible, asymmetry, hiss_db, loss_scale) = match formula {
        Formula::Modern => (3.0, 0.94, 0.015, -3.0, 1.0),
        Formula::Classic => (0.0, 0.90, 0.04, 0.0, 1.0),
        Formula::Vintage => (-3.0, 0.82, 0.08, 3.0, 0.85),
    };
    let tape = TapeParams {
        drive: DRIVE * db_to_gain(-headroom_db),
        reversible,
        asymmetry,
    };
    (tape, hiss_db, loss_scale)
}

/// Gain that brings a sine at 0 VU back to the level it came in with, for each kind of tape.
fn makeup_gains() -> [f64; 3] {
    [Formula::Modern, Formula::Classic, Formula::Vintage]
        .map(|formula| 1.0 / crate::tape::gain_at(&formula_tape(formula).0, ZERO_VU))
}

impl Voicing {
    fn of(settings: &Settings, makeup: &[f64; 3]) -> Self {
        // (record emphasis: corner, gain) (bump) (playback loss) (hiss, dB) (flutter: rate, depth)
        let (emphasis_hz, emphasis_db, bump_hz, loss_hz, speed_hiss_db, flutter_rate, flutter_depth) =
            match settings.speed {
                Speed::Slow => (2_500.0, 8.0, 28.0, 13_000.0, 3.0, 0.7, 1.4),
                Speed::Medium => (4_000.0, 5.0, 55.0, 25_000.0, 0.0, 1.0, 1.0),
                Speed::Fast => (6_000.0, 3.0, 110.0, 32_000.0, -2.0, 1.4, 0.6),
            };
        let (tape, formula_hiss_db, loss_scale) = formula_tape(settings.formula);
        let hiss = if settings.hiss <= 0.0 {
            0.0
        } else {
            // From −96 dBFS to −56 dBFS (RMS) across the control.
            db_to_gain(-96.0 + 40.0 * settings.hiss.min(1.0) + speed_hiss_db + formula_hiss_db)
        };
        Voicing {
            drive: tape.drive,
            reversible: tape.reversible,
            asymmetry: tape.asymmetry + WARMTH_ASYMMETRY * settings.warmth.clamp(0.0, 1.0),
            makeup: makeup[settings.formula as usize],
            emphasis_hz,
            emphasis_db,
            bump_hz,
            bump_db: 3.5 * settings.bump.clamp(0.0, 1.0),
            loss_hz: loss_hz * loss_scale,
            highs_db: 6.0 * settings.highs.clamp(-1.0, 1.0),
            warmth: settings.warmth.clamp(0.0, 1.0),
            glue: settings.glue.clamp(0.0, 1.0),
            hiss,
            flutter: settings.flutter.clamp(0.0, 1.0),
            flutter_rate,
            flutter_depth,
        }
    }

    /// Moves every value by `step` (0 to 1) of the way to `target`, and onto it once close enough.
    fn approach(&mut self, target: &Voicing, step: f64) {
        macro_rules! glide {
            ($($field:ident),*) => { $( self.$field = glide(self.$field, target.$field, step); )* };
        }
        glide!(
            drive,
            reversible,
            asymmetry,
            emphasis_hz,
            emphasis_db,
            bump_hz,
            bump_db,
            loss_hz,
            highs_db,
            warmth,
            glue,
            hiss,
            flutter,
            flutter_rate,
            flutter_depth,
            makeup
        );
    }
}

/// Filter coefficients of the current voicing, shared by the tracks.
#[derive(Clone, Copy)]
struct Curves {
    tape: TapeParams,
    record: Coeffs,
    playback: Coeffs,
    rumble: Coeffs,
    bump: Coeffs,
    dip: Coeffs,
    loss: Coeffs,
    highs: Coeffs,
    body: Coeffs,
    top: Coeffs,
}

impl Curves {
    fn of(voicing: &Voicing, sample_rate: f64) -> Self {
        // The losses of the head are filtered at the rate the tape runs at, far enough above the
        // audio band for the curve to be the same at every sample rate of the host.
        let tape_rate = sample_rate * oversampling_for(sample_rate) as f64;
        let record = Coeffs::shelf1(sample_rate, voicing.emphasis_hz, voicing.emphasis_db);
        Curves {
            tape: TapeParams {
                drive: voicing.drive,
                reversible: voicing.reversible,
                asymmetry: voicing.asymmetry,
            },
            record,
            playback: record.inverse(),
            // The head stops reading below the bump: the lowest octave fades out.
            rumble: Coeffs::highpass(sample_rate, 0.3 * voicing.bump_hz, 0.707),
            bump: Coeffs::peak(sample_rate, voicing.bump_hz, 1.0, voicing.bump_db),
            // A real head bump is followed by a shallow dip about an octave above.
            dip: Coeffs::peak(sample_rate, 2.4 * voicing.bump_hz, 0.9, -0.28 * voicing.bump_db),
            loss: Coeffs::lowpass(tape_rate, voicing.loss_hz, 0.707),
            highs: Coeffs::high_shelf(sample_rate, 6_000.0, voicing.highs_db),
            // A wide bell: +4 dB at 180 Hz still gives 2 dB at 80 and 400 Hz.
            body: Coeffs::peak(sample_rate, 180.0, 0.5, WARMTH_BODY_DB * voicing.warmth),
            top: Coeffs::high_shelf(sample_rate, 4_500.0, WARMTH_TOP_DB * voicing.warmth),
        }
    }
}

/// Tape hiss: white noise tilted towards the highs.
struct Hiss {
    seed: u32,
    low: f64,
    smoothing: f64,
    /// Brings the tilted noise to an RMS level of 1.
    scale: f64,
}

impl Hiss {
    fn new(sample_rate: f64, seed: u32) -> Self {
        let mut hiss = Hiss {
            seed,
            low: 0.0,
            smoothing: 1.0 - (-std::f64::consts::TAU * 4_000.0 / sample_rate).exp(),
            scale: 1.0,
        };
        let count = 1 << 15;
        let power: f64 = (0..count).map(|_| hiss.next().powi(2)).sum();
        hiss.scale = (count as f64 / power).sqrt();
        hiss.seed = seed;
        hiss.low = 0.0;
        hiss
    }

    #[inline]
    fn next(&mut self) -> f64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        let white = self.seed as f64 / u32::MAX as f64 * 2.0 - 1.0;
        self.low += self.smoothing * (white - self.low);
        (0.3 * white + (white - self.low)) * self.scale
    }
}

/// One track of the tape.
struct Track {
    oversampler: Oversampler,
    tape: Tape,
    record: Biquad,
    playback: Biquad,
    rumble: Biquad,
    bump: Biquad,
    dip: Biquad,
    loss: Biquad,
    highs: Biquad,
    body: Biquad,
    top: Biquad,
    hiss: Hiss,
    /// What the glue hears of this track.
    detector: Biquad,
    /// The valve limiter: its two halves, the oversampling around them, the oversampled samples
    /// of the moment and what came out of it during the block.
    valve: Stage,
    valve_oversampler: Oversampler,
    phases: [f64; MAX_FACTOR],
    limited: [f64; BLOCK],
    /// The level held by the soft glue waits here for as long as the oversampling of the valves
    /// takes, so that the delay of the machine is the same with either.
    soft: DelayLine,
    flutter: DelayLine,
    /// The untouched signal, delayed like the processed one.
    dry: DelayLine,
    /// Level sent to the tape, as a VU meter would show it (1 is 0 VU).
    vu: f64,
    /// The same reading before the input gain: how loud the track itself is.
    source_vu: f64,
}

impl Track {
    fn reset(&mut self, tape: &TapeParams) {
        self.oversampler.reset();
        self.tape.reset(tape);
        for filter in [
            &mut self.record,
            &mut self.playback,
            &mut self.rumble,
            &mut self.bump,
            &mut self.dip,
            &mut self.loss,
            &mut self.highs,
            &mut self.body,
            &mut self.top,
            &mut self.detector,
        ] {
            filter.reset();
        }
        self.reset_valve();
        self.soft.reset();
        self.flutter.reset();
        self.dry.reset();
        self.vu = 0.0;
        self.source_vu = 0.0;
    }

    fn reset_valve(&mut self) {
        self.valve.reset();
        self.valve_oversampler.reset();
        self.limited = [0.0; BLOCK];
    }
}

pub struct Machine {
    sample_rate: f64,
    tracks: Vec<Track>,
    transport: Transport,
    interpolator: Interpolator,
    latency: usize,
    /// Delay the wow and flutter swing around, in samples.
    flutter_delay: f64,
    makeup: [f64; 3],
    /// The voicing and its curves, which follow the controls once every [`BLOCK`] samples. `None`
    /// until the first block, which starts on its target instead of gliding to it.
    control: Option<(Voicing, Curves)>,
    /// Samples left before they are brought up to date. It runs on from one call to the next, so
    /// that the size of the buffers of the host changes nothing.
    remaining: usize,
    input_gain: f64,
    output_gain: f64,
    mix: f64,
    /// How far the untouched signal follows the swing of the transport: 0 with Mix at 0 %, where it
    /// keeps a fixed delay and comes out as it went in, 1 otherwise. It moves in a straight line
    /// and is eased when it is used, see [`DRY_FOLLOW_SECONDS`].
    dry_follow: f64,
    /// Highest level sent to the tape during the last call to [`process`](Self::process), per track
    /// (1 is full scale).
    peaks: [f32; 2],
    /// Highest level at the output during the last call to [`process`](Self::process), per track
    /// (1 is full scale).
    output_peaks: [f32; 2],
    /// How loud the loud passages of the track are, before the input gain (1 is 0 VU).
    loud: f64,
    glue: Glue,
    /// The glue does not hear the lows: a bass note or a kick drum would otherwise pull the whole
    /// mix down with it, and its own waveform would ripple the gain.
    detector: Coeffs,
    /// Deepest gain reduction of the glue during the last call to [`process`](Self::process), in
    /// decibels.
    reduction: f32,
    /// The valve limiter: what its circuit comes down to at the rate it runs at, and its control
    /// amplifier, which listens to the loudest track.
    circuit: Circuit,
    sidechain: Sidechain,
    /// Share of the valve limiter in the level sent to the tape, 0 (the soft glue) to 1. It moves
    /// in a straight line and is eased when it is used, see [`LIMITER_SWITCH_SECONDS`].
    valve_share: f64,
    /// How hard the iron of the transformers is pushed, which glides like the gains.
    iron: f64,
    /// Whether the valves were working on the last sample.
    valve_running: bool,
}

/// Seconds one kind of glue takes to give way to the other. The valves start from rest: the
/// millisecond their oversampling needs to fill up is over before they are heard.
const LIMITER_SWITCH_SECONDS: f64 = 0.03;

/// Corner of the high-pass filter (12 dB per octave) in front of the detector of the glue.
const GLUE_LISTENS_ABOVE_HZ: f64 = 100.0;

/// Seconds the untouched signal takes to fall in step with the wow and flutter once Mix is above
/// 0 %, and to come back to its fixed delay once Mix is at 0 %. Its delay then moves by up to a
/// millisecond: over less time than this the pitch would be heard to bend, and over a few
/// milliseconds it would click.
const DRY_FOLLOW_SECONDS: f64 = 0.3;

/// Below this reading (−50 VU) the track is considered silent.
pub const SILENCE: f64 = 0.003;

/// `value` moved by `step` (0 to 1) of the way to `target`. A glide of this kind never arrives: the
/// value is put on its target once it is a millionth away, 120 dB below anything that can be heard,
/// so that a control brought back to zero does switch its stage off.
#[inline]
fn glide(value: f64, target: f64, step: f64) -> f64 {
    let gap = target - value;
    if gap.abs() <= 1e-9 + 1e-6 * target.abs() {
        target
    } else {
        value + gap * step
    }
}

pub fn db_to_gain(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// Oversampling used at a given sample rate: the tape always runs at 176.4 kHz or more.
pub fn oversampling_for(sample_rate: f64) -> usize {
    if sample_rate < 50_000.0 {
        4
    } else if sample_rate < 100_000.0 {
        2
    } else {
        1
    }
}

impl Machine {
    pub fn new(sample_rate: f64, channels: usize) -> Self {
        let factor = oversampling_for(sample_rate);
        // The valve limiter runs at the rate of the tape: at half of it, what the fifth and seventh
        // harmonics of loud highs fold back into the band comes 20 dB higher.
        let valve_factor = factor;
        let flutter_delay = (BASE_DELAY_SECONDS * sample_rate).round() as usize;
        let tracks: Vec<Track> = (0..channels.max(1))
            .map(|index| {
                let oversampler = Oversampler::new(factor);
                let valve_oversampler = Oversampler::new(valve_factor);
                let latency = valve_oversampler.latency() + oversampler.latency() + flutter_delay;
                Track {
                    oversampler,
                    tape: Tape::default(),
                    record: Biquad::default(),
                    playback: Biquad::default(),
                    rumble: Biquad::default(),
                    bump: Biquad::default(),
                    dip: Biquad::default(),
                    loss: Biquad::default(),
                    highs: Biquad::default(),
                    body: Biquad::default(),
                    top: Biquad::default(),
                    // Each track has its own hiss, as on a real tape.
                    hiss: Hiss::new(sample_rate, 0x9E37_79B9 ^ (index as u32 + 1).wrapping_mul(0x85EB_CA6B)),
                    detector: Biquad::default(),
                    valve: Stage::default(),
                    soft: DelayLine::new(valve_oversampler.latency()),
                    valve_oversampler,
                    phases: [0.0; MAX_FACTOR],
                    limited: [0.0; BLOCK],
                    flutter: DelayLine::new(2 * flutter_delay),
                    // Long enough to follow the swing of the transport.
                    dry: DelayLine::new(latency + flutter_delay),
                    vu: 0.0,
                    source_vu: 0.0,
                }
            })
            .collect();
        let latency = tracks[0].valve_oversampler.latency() + tracks[0].oversampler.latency() + flutter_delay;
        let mut machine = Machine {
            sample_rate,
            tracks,
            transport: Transport::new(sample_rate),
            interpolator: Interpolator::new(),
            latency,
            flutter_delay: flutter_delay as f64,
            makeup: makeup_gains(),
            control: None,
            remaining: 0,
            input_gain: 1.0,
            output_gain: 1.0,
            mix: 1.0,
            dry_follow: 1.0,
            peaks: [0.0; 2],
            output_peaks: [0.0; 2],
            loud: 0.0,
            glue: Glue::new(sample_rate),
            detector: Coeffs::highpass(sample_rate, GLUE_LISTENS_ABOVE_HZ, 0.707),
            reduction: 0.0,
            circuit: Circuit::new(sample_rate * valve_factor as f64),
            sidechain: Sidechain::new(sample_rate * valve_factor as f64),
            valve_share: 0.0,
            iron: 1.0,
            valve_running: false,
        };
        machine.reset();
        machine
    }

    /// Delay of the machine, in samples. The untouched part of the blend is delayed by as much.
    pub fn latency(&self) -> usize {
        self.latency
    }

    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    /// Clears everything the machine remembers of the audio.
    pub fn reset(&mut self) {
        let tape = formula_tape(Settings::default().formula).0;
        for track in &mut self.tracks {
            track.reset(&tape);
        }
        self.transport.reset();
        self.control = None;
        self.remaining = 0;
        self.peaks = [0.0; 2];
        self.output_peaks = [0.0; 2];
        self.loud = 0.0;
        self.glue.reset();
        self.reduction = 0.0;
        self.sidechain.reset();
        self.valve_share = 0.0;
        self.valve_running = false;
    }

    /// Level sent to the tape on a track, on a VU scale: 1 is 0 VU (a sine at −18 dBFS).
    pub fn vu(&self, track: usize) -> f32 {
        self.tracks.get(track).map_or(0.0, |track| track.vu as f32)
    }

    /// Highest level sent to the tape on a track during the last call to
    /// [`process`](Self::process); 1 is full scale.
    /// Level of the loud passages of the track itself, before the input gain, on a VU scale (1 is
    /// 0 VU). It follows a louder passage within a couple of seconds, comes down slowly afterwards
    /// and stays put during silence. 0 until something was played.
    pub fn source_level(&self) -> f32 {
        self.loud as f32
    }

    /// Deepest gain reduction of the glue during the last call to [`process`](Self::process), in
    /// decibels (0 or less).
    pub fn gain_reduction_db(&self) -> f32 {
        self.reduction
    }

    pub fn peak(&self, track: usize) -> f32 {
        self.peaks.get(track).copied().unwrap_or(0.0)
    }

    /// Highest level at the output of a track during the last call to [`process`](Self::process);
    /// 1 is full scale.
    pub fn output_peak(&self, track: usize) -> f32 {
        self.output_peaks.get(track).copied().unwrap_or(0.0)
    }

    /// Processes the channels in place. Channels beyond the number the machine was built for are
    /// left untouched.
    pub fn process(&mut self, settings: &Settings, channels: &mut [&mut [f32]]) {
        let length = channels.iter().map(|channel| channel.len()).min().unwrap_or(0);
        // A sample that is not a number would stay in the filters for ever: it is taken as silence.
        for channel in channels.iter_mut().take(self.tracks.len()) {
            for sample in channel.iter_mut().filter(|sample| !sample.is_finite()) {
                *sample = 0.0;
            }
        }
        let target = Voicing::of(settings, &self.makeup);
        let input_target = db_to_gain(settings.input_db);
        let output_target = db_to_gain(settings.output_db);
        let mix_target = settings.mix.clamp(0.0, 1.0);
        let follow_target = if mix_target > 0.0 { 1.0 } else { 0.0 };
        // With the glue at zero the valves are out of the way, like the soft glue.
        let (network, valve_target) = match settings.limiter {
            Limiter::Valve(position) if settings.glue > 0.0 => (&NETWORKS[position.min(NETWORKS.len() - 1)], 1.0),
            Limiter::Valve(position) => (&NETWORKS[position.min(NETWORKS.len() - 1)], 0.0),
            Limiter::Soft => (&NETWORKS[0], 0.0),
        };
        let iron_target = settings.iron.clamp(0.0, 8.0);
        if self.control.is_none() {
            self.valve_share = valve_target;
            self.iron = iron_target;
        }
        let (mut voicing, mut curves) = self.control.unwrap_or_else(|| {
            (self.input_gain, self.output_gain, self.mix) = (input_target, output_target, mix_target);
            self.dry_follow = follow_target;
            let curves = Curves::of(&target, self.sample_rate);
            for track in &mut self.tracks {
                track.tape.reset(&curves.tape);
            }
            self.remaining = BLOCK;
            (target, curves)
        });

        // The voicing glides in 40 ms, block by block; the gains in 20 ms, sample by sample.
        let block_step = 1.0 - (-(BLOCK as f64) / (0.040 * self.sample_rate)).exp();
        let gain_step = 1.0 - (-1.0 / (0.020 * self.sample_rate)).exp();
        // A VU meter averages the rectified signal and takes 300 ms to settle.
        let follow_step = 1.0 / (DRY_FOLLOW_SECONDS * self.sample_rate);
        let valve_step = 1.0 / (LIMITER_SWITCH_SECONDS * self.sample_rate);
        let to_volts = ZERO_VU_VOLTS / ZERO_VU;
        let factor = self.tracks[0].valve_oversampler.factor();
        let wait = self.tracks[0].valve_oversampler.latency() as f64;
        let mut shares = [0.0; BLOCK];
        let vu_step = 1.0 - (-1.0 / (0.065 * self.sample_rate)).exp();
        let vu_scale = std::f64::consts::FRAC_PI_2 / ZERO_VU;
        // The loud passages: up in 2 s, down in 20 s, block by block.
        let loud_up = 1.0 - (-(BLOCK as f64) / (2.0 * self.sample_rate)).exp();
        let loud_down = 1.0 - (-(BLOCK as f64) / (20.0 * self.sample_rate)).exp();
        let mut delays = [0.0; BLOCK];
        let mut gains = [(0.0, 0.0, 0.0, 0.0); BLOCK];
        let mut squeeze = [1.0; BLOCK];
        self.peaks = [0.0; 2];
        self.output_peaks = [0.0; 2];
        self.reduction = 0.0;

        let mut start = 0;
        while start < length {
            if self.remaining == 0 {
                // Nothing to work out again while the controls stay where they are.
                if voicing != target {
                    voicing.approach(&target, block_step);
                    curves = Curves::of(&voicing, self.sample_rate);
                }
                self.remaining = BLOCK;
            }
            let count = self.remaining.min(length - start);
            let end = start + count;
            // The transport and the gains are the same for every track.
            for n in 0..count {
                delays[n] = self
                    .transport
                    .next(voicing.flutter, voicing.flutter_rate, voicing.flutter_depth);
                self.input_gain = glide(self.input_gain, input_target, gain_step);
                self.output_gain = glide(self.output_gain, output_target, gain_step);
                self.mix = glide(self.mix, mix_target, gain_step);
                self.iron = glide(self.iron, iron_target, gain_step);
                self.circuit.set_iron(self.iron);
                self.dry_follow = if follow_target > self.dry_follow {
                    (self.dry_follow + follow_step).min(1.0)
                } else {
                    (self.dry_follow - follow_step).max(0.0)
                };
                // Eased at both ends, and exactly 0 and 1 there.
                let follow = self.dry_follow * self.dry_follow * (3.0 - 2.0 * self.dry_follow);
                gains[n] = (self.input_gain, self.output_gain, self.mix, follow);
                // The glue listens to the loudest track and treats them all alike, so that the
                // stereo image does not move.
                let mut level = 0.0f64;
                for (track, channel) in self.tracks.iter_mut().zip(channels.iter()) {
                    let heard = track.detector.process(&self.detector, channel[start + n] as f64);
                    level = level.max(heard.abs());
                }
                squeeze[n] = self.glue.next(level * self.input_gain / ZERO_VU, voicing.glue);

                self.valve_share = if valve_target > self.valve_share {
                    (self.valve_share + valve_step).min(1.0)
                } else {
                    (self.valve_share - valve_step).max(0.0)
                };
                shares[n] = self.valve_share * self.valve_share * (3.0 - 2.0 * self.valve_share);
                if self.valve_share > 0.0 {
                    if !self.valve_running {
                        self.valve_running = true;
                        self.sidechain.reset();
                        for track in &mut self.tracks {
                            track.reset_valve();
                        }
                    }
                    let used = self.tracks.len().min(channels.len());
                    for (track, channel) in self.tracks.iter_mut().zip(channels.iter()) {
                        let line = channel[start + n] as f64 * self.input_gain * to_volts;
                        track.valve_oversampler.up(line, &mut track.phases);
                    }
                    // The control amplifier listens to what comes out of the valves, the loudest
                    // track, and holds them all alike.
                    for phase in 0..factor {
                        let control = self.sidechain.control();
                        let mut loudest = 0.0f64;
                        for track in &mut self.tracks[..used] {
                            track.phases[phase] = track.valve.process(&self.circuit, track.phases[phase], control);
                            loudest = loudest.max(track.valve.heard().abs());
                        }
                        // The threshold control follows the square root of the knob: turned straight,
                        // its lower half would do next to nothing.
                        self.sidechain.step(loudest, voicing.glue.sqrt(), network);
                    }
                    // No gain is made up: under its threshold the limiter has a gain of one, as the
                    // original has, and the output control does the rest.
                    for track in &mut self.tracks[..used] {
                        track.limited[n] = track.valve_oversampler.down(&track.phases) / to_volts;
                    }
                } else {
                    self.valve_running = false;
                }
                // The meter shows the one that is heard.
                let reduction = if self.valve_share >= 0.5 {
                    self.sidechain.reduction_db()
                } else {
                    self.glue.reduction_db()
                };
                self.reduction = self.reduction.min(reduction as f32);
            }

            let latency = self.latency as f64;
            let base = self.flutter_delay;
            let interpolator = &self.interpolator;
            for (index, (track, channel)) in self.tracks.iter_mut().zip(channels.iter_mut()).enumerate() {
                let mut peak: f64 = 0.0;
                let mut output_peak: f32 = 0.0;
                for (n, sample) in channel[start..end].iter_mut().enumerate() {
                    let (input_gain, output_gain, mix, follow) = gains[n];
                    let dry = *sample as f64;
                    track.dry.push(dry);

                    track.soft.push(dry * input_gain * squeeze[n]);
                    let mut x = track.soft.read(interpolator, wait);
                    if shares[n] > 0.0 {
                        x += shares[n] * (track.limited[n] - x);
                    }
                    peak = peak.max(x.abs());
                    track.vu += (x.abs() * vu_scale - track.vu) * vu_step;
                    track.source_vu += (dry.abs() * vu_scale - track.source_vu) * vu_step;

                    x = track.record.process(&curves.record, x);
                    let (tape, loss) = (&mut track.tape, &mut track.loss);
                    x = track
                        .oversampler
                        .process(x, |v| loss.process(&curves.loss, tape.process(&curves.tape, v)));
                    x *= voicing.makeup;
                    x = track.playback.process(&curves.playback, x);
                    x = track.body.process(&curves.body, x);
                    x = track.top.process(&curves.top, x);

                    x = track.rumble.process(&curves.rumble, x);
                    x = track.bump.process(&curves.bump, x);
                    x = track.dip.process(&curves.dip, x);
                    x += track.hiss.next() * voicing.hiss;
                    x = track.highs.process(&curves.highs, x);

                    // Both delays count from the sample that was just pushed.
                    track.flutter.push(x);
                    let wet = track.flutter.read(interpolator, delays[n]);
                    // Blended with the processed signal, the untouched one follows the same swing
                    // of the transport: a fixed delay against a wandering one would comb.
                    let dry = if mix < 1.0 {
                        track.dry.read(interpolator, latency + follow * (delays[n] - base))
                    } else {
                        // Not heard.
                        0.0
                    };
                    *sample = (output_gain * (dry + (wet - dry) * mix)) as f32;
                    output_peak = output_peak.max(sample.abs());
                }
                if let Some(slot) = self.peaks.get_mut(index) {
                    *slot = slot.max(peak as f32);
                }
                if let Some(slot) = self.output_peaks.get_mut(index) {
                    *slot = slot.max(output_peak);
                }
            }
            self.remaining -= count;
            if self.remaining == 0 {
                let source = self
                    .tracks
                    .iter()
                    .fold(0.0f64, |loudest, track| loudest.max(track.source_vu));
                if source > self.loud {
                    self.loud += (source - self.loud) * loud_up;
                } else if source > SILENCE {
                    self.loud += (source - self.loud) * loud_down;
                }
            }
            start = end;
        }
        self.control = Some((voicing, curves));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    /// Settings with nothing but the tape: no bump, no warmth, no hiss, a steady transport.
    fn plain() -> Settings {
        Settings {
            warmth: 0.0,
            glue: 0.0,
            bump: 0.0,
            flutter: 0.0,
            hiss: 0.0,
            ..Settings::default()
        }
    }

    fn run(machine: &mut Machine, settings: &Settings, input: &[f32]) -> Vec<f32> {
        let mut output = input.to_vec();
        // Odd block sizes, as a host may send.
        for chunk in output.chunks_mut(113) {
            machine.process(settings, &mut [chunk]);
        }
        output
    }

    fn sine(sample_rate: f64, frequency: f64, amplitude: f64, seconds: f64) -> Vec<f32> {
        (0..(seconds * sample_rate) as usize)
            .map(|n| (amplitude * (TAU * frequency * n as f64 / sample_rate).sin()) as f32)
            .collect()
    }

    /// Amplitude of `signal` at `frequency`, over its second half.
    fn level(signal: &[f32], sample_rate: f64, frequency: f64) -> f64 {
        let tail = &signal[signal.len() / 2..];
        let (mut re, mut im) = (0.0, 0.0);
        for (n, &y) in tail.iter().enumerate() {
            let phase = TAU * frequency * n as f64 / sample_rate;
            re += y as f64 * phase.cos();
            im += y as f64 * phase.sin();
        }
        2.0 * re.hypot(im) / tail.len() as f64
    }

    fn gain_db(settings: &Settings, sample_rate: f64, frequency: f64, amplitude: f64) -> f64 {
        let mut machine = Machine::new(sample_rate, 1);
        let output = run(&mut machine, settings, &sine(sample_rate, frequency, amplitude, 1.0));
        20.0 * (level(&output, sample_rate, frequency) / amplitude).log10()
    }

    #[test]
    fn the_dry_signal_comes_out_untouched_after_the_latency() {
        for sample_rate in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
            let mut machine = Machine::new(sample_rate, 1);
            let latency = machine.latency();
            let input = sine(sample_rate, 440.0, 0.5, 0.2);
            let settings = Settings {
                mix: 0.0,
                ..Settings::default()
            };
            let output = run(&mut machine, &settings, &input);
            for n in latency..input.len() {
                assert_eq!(output[n], input[n - latency], "{sample_rate} Hz, sample {n}");
            }
        }
    }

    /// Lowest and highest level of `signal` over windows of 10 ms, in its second half.
    fn envelope(signal: &[f32], sample_rate: f64) -> (f64, f64) {
        let window = (0.010 * sample_rate) as usize;
        signal[signal.len() / 2..]
            .chunks_exact(window)
            .map(|chunk| (chunk.iter().map(|&y| (y as f64).powi(2)).sum::<f64>() / window as f64).sqrt())
            .fold((f64::MAX, 0.0f64), |(low, high), rms| (low.min(rms), high.max(rms)))
    }

    #[test]
    fn a_partial_blend_does_not_comb_under_wow_and_flutter() {
        // The swing of the transport reaches tens of samples: against a dry signal with a fixed
        // delay, a notch would sweep through 8 kHz and the level would dip by more than 10 dB.
        let sample_rate = 48_000.0;
        let settings = Settings {
            flutter: 1.0,
            mix: 0.4,
            ..plain()
        };
        let mut machine = Machine::new(sample_rate, 1);
        let output = run(&mut machine, &settings, &sine(sample_rate, 8_000.0, 0.01, 6.0));
        let (low, high) = envelope(&output, sample_rate);
        let ripple = 20.0 * (high / low).log10();
        assert!(ripple < 1.0, "the level moves by {ripple} dB");
    }

    /// Highest level above 6 kHz, relative to `amplitude` and in decibels, of a 500 Hz sine while
    /// Mix jumps from `from` to `to`, whenever in the swing of the transport the jump comes.
    fn splash_of_a_mix_jump_db(from: f64, to: f64) -> f64 {
        let sample_rate = 48_000.0;
        let amplitude = 0.01;
        let input = sine(sample_rate, 500.0, amplitude, 7.0);
        let before = Settings {
            flutter: 1.0,
            speed: Speed::Slow,
            mix: from,
            ..plain()
        };
        let after = Settings { mix: to, ..before };
        let highs = Coeffs::highpass(sample_rate, 6_000.0, 0.707);
        let mut worst: f64 = 0.0;
        for moment in 0..25 {
            let jump = (sample_rate * (1.0 + 0.21 * moment as f64)) as usize;
            let mut machine = Machine::new(sample_rate, 1);
            let mut output = input[..jump + 24_000].to_vec();
            let (first, second) = output.split_at_mut(jump);
            for chunk in first.chunks_mut(64) {
                machine.process(&before, &mut [chunk]);
            }
            for chunk in second.chunks_mut(64) {
                machine.process(&after, &mut [chunk]);
            }
            // Three filters in a row: 36 dB per octave, the sine itself is far below what is left.
            let mut filters = [Biquad::default(); 3];
            for (n, &y) in output.iter().enumerate().skip(jump - 4_800) {
                let high = filters.iter_mut().fold(y as f64, |y, filter| filter.process(&highs, y));
                if n >= jump {
                    worst = worst.max(high.abs());
                }
            }
        }
        20.0 * (worst / amplitude).log10()
    }

    #[test]
    fn mix_leaves_and_reaches_zero_without_a_click_under_wow_and_flutter() {
        // The delay of the dry signal goes from fixed to wandering: moved over in a millisecond, it
        // would splash the highs 37 dB under the signal.
        for (from, to) in [(0.0, 1.0), (0.0, 0.5), (0.0, 0.03), (1.0, 0.0), (0.5, 0.0)] {
            let splash = splash_of_a_mix_jump_db(from, to);
            assert!(splash < -60.0, "Mix from {from} to {to}: {splash} dB");
        }
    }

    #[test]
    fn a_trace_of_the_processed_signal_does_not_comb_either() {
        let sample_rate = 48_000.0;
        for mix in [0.01, 0.02, 0.03, 0.04] {
            let settings = Settings {
                flutter: 1.0,
                speed: Speed::Slow,
                mix,
                ..plain()
            };
            let mut machine = Machine::new(sample_rate, 1);
            let output = run(&mut machine, &settings, &sine(sample_rate, 8_000.0, 0.01, 8.0));
            let (low, high) = envelope(&output, sample_rate);
            let ripple = 20.0 * (high / low).log10();
            assert!(ripple < 0.1, "Mix at {mix}: the level moves by {ripple} dB");
        }
    }

    #[test]
    fn the_processed_signal_is_aligned_with_the_dry_one() {
        // With a clean, quiet signal the machine is almost a delay: what is left after subtracting
        // the delayed input is far below it.
        for sample_rate in [44_100.0, 48_000.0, 96_000.0] {
            let mut machine = Machine::new(sample_rate, 1);
            let latency = machine.latency();
            let input = sine(sample_rate, 1_000.0, 0.01, 0.5);
            let output = run(&mut machine, &plain(), &input);
            let from = input.len() / 2;
            let residue: f64 = (from..input.len())
                .map(|n| (output[n] - input[n - latency]) as f64)
                .map(|d| d * d)
                .sum::<f64>()
                .sqrt();
            let reference: f64 = input[from..].iter().map(|&x| (x as f64).powi(2)).sum::<f64>().sqrt();
            assert!(residue / reference < 0.15, "{sample_rate} Hz: {}", residue / reference);
        }
    }

    #[test]
    fn the_working_level_passes_at_unity() {
        for formula in [Formula::Modern, Formula::Classic, Formula::Vintage] {
            let settings = Settings { formula, ..plain() };
            let gain = gain_db(&settings, 48_000.0, 1_000.0, ZERO_VU);
            assert!(gain.abs() < 0.15, "{formula:?}: {gain} dB");
        }
    }

    #[test]
    fn driving_the_tape_harder_compresses_and_distorts() {
        let sample_rate = 48_000.0;
        let thd = |input_db: f64| {
            let settings = Settings { input_db, ..plain() };
            let mut machine = Machine::new(sample_rate, 1);
            let output = run(&mut machine, &settings, &sine(sample_rate, 1_000.0, ZERO_VU, 1.0));
            level(&output, sample_rate, 3_000.0) / level(&output, sample_rate, 1_000.0)
        };
        let (calm, hot) = (thd(0.0), thd(9.0));
        assert!(calm > 0.001 && calm < 0.01, "0 VU: {calm}");
        assert!(hot > 0.015 && hot < 0.06, "+9 VU: {hot}");
        let pushed = Settings {
            input_db: 18.0,
            ..plain()
        };
        // 18 dB more at the input, clearly less than that at the output.
        let gain = gain_db(&pushed, sample_rate, 1_000.0, ZERO_VU);
        assert!(gain < 15.0 && gain > 6.0, "{gain} dB");
    }

    #[test]
    fn the_highs_saturate_before_the_mids() {
        let hot = Settings {
            input_db: 12.0,
            ..plain()
        };
        let mids = gain_db(&hot, 48_000.0, 500.0, ZERO_VU) - gain_db(&plain(), 48_000.0, 500.0, ZERO_VU);
        let highs = gain_db(&hot, 48_000.0, 8_000.0, ZERO_VU) - gain_db(&plain(), 48_000.0, 8_000.0, ZERO_VU);
        assert!(highs < mids - 0.5, "mids {mids} dB, highs {highs} dB");
    }

    #[test]
    fn the_head_bump_follows_the_speed() {
        let quiet = 0.01;
        for (speed, bump) in [(Speed::Slow, 28.0), (Speed::Medium, 55.0), (Speed::Fast, 110.0)] {
            let settings = Settings {
                speed,
                bump: 1.0,
                ..plain()
            };
            let reference = gain_db(&settings, 48_000.0, 1_000.0, quiet);
            let at_bump = gain_db(&settings, 48_000.0, bump, quiet) - reference;
            let far_above = gain_db(&settings, 48_000.0, bump * 8.0, quiet) - reference;
            assert!(at_bump > 2.0 && at_bump < 4.0, "{speed:?}: {at_bump} dB");
            assert!(far_above.abs() < 0.5, "{speed:?}: {far_above} dB");
        }
    }

    #[test]
    fn warmth_fills_the_low_mids_softens_the_top_and_adds_a_second_harmonic() {
        let sample_rate = 48_000.0;
        let warm = Settings { warmth: 1.0, ..plain() };
        let change = |frequency: f64| {
            gain_db(&warm, sample_rate, frequency, 0.01) - gain_db(&plain(), sample_rate, frequency, 0.01)
        };
        let (body, middle, top) = (change(180.0), change(1_500.0), change(10_000.0));
        assert!(body > 3.0 && body < 4.5, "180 Hz: {body} dB");
        assert!(middle.abs() < 0.8, "1.5 kHz: {middle} dB");
        assert!(top < -2.5 && top > -4.5, "10 kHz: {top} dB");

        let second = |settings: &Settings| {
            let mut machine = Machine::new(sample_rate, 1);
            let output = run(&mut machine, settings, &sine(sample_rate, 1_000.0, ZERO_VU * 2.0, 1.0));
            level(&output, sample_rate, 2_000.0) / level(&output, sample_rate, 1_000.0)
        };
        let (cold, hot) = (second(&plain()), second(&warm));
        assert!(hot > 0.015 && hot > 4.0 * cold, "second harmonic {cold} then {hot}");
    }

    #[test]
    fn the_glue_holds_down_a_loud_level_on_the_meter_and_on_every_track() {
        let sample_rate = 48_000.0;
        let glued = Settings { glue: 1.0, ..plain() };
        // A sine 12 dB over 0 VU: 9 dB over the threshold, of which the 3:1 ratio keeps 3, and the
        // make-up gain gives 2 back.
        let loud = sine(sample_rate, 1_000.0, ZERO_VU * 3.981, 3.0);
        let mut machine = Machine::new(sample_rate, 1);
        run(&mut machine, &glued, &loud);
        let reading = 20.0 * (machine.vu(0) as f64).log10();
        assert!((reading - 8.0).abs() < 0.8, "{reading} VU");
        assert!(
            (machine.gain_reduction_db() + 6.0).abs() < 0.8,
            "{} dB",
            machine.gain_reduction_db()
        );
        // Without it the meter reads the 12 dB.
        let mut machine = Machine::new(sample_rate, 1);
        run(&mut machine, &plain(), &loud);
        assert!((20.0 * (machine.vu(0) as f64).log10() - 12.0).abs() < 0.2);
        assert_eq!(machine.gain_reduction_db(), 0.0);

        // A quiet right channel goes down with a loud left one.
        let quiet = sine(sample_rate, 700.0, ZERO_VU * 0.1, 3.0);
        let mut machine = Machine::new(sample_rate, 2);
        let (mut left, mut right) = (loud.clone(), quiet.clone());
        machine.process(&glued, &mut [&mut left, &mut right]);
        let together = level(&right, sample_rate, 700.0);
        let mut machine = Machine::new(sample_rate, 2);
        let (mut left, mut right) = (quiet.clone(), quiet.clone());
        machine.process(&glued, &mut [&mut left, &mut right]);
        let alone = level(&right, sample_rate, 700.0);
        let difference = 20.0 * (together / alone).log10();
        assert!((difference + 6.0).abs() < 1.0, "{difference} dB");
    }

    #[test]
    fn the_glue_does_not_follow_the_bass() {
        let sample_rate = 48_000.0;
        let glued = Settings { glue: 1.0, ..plain() };
        // 12 dB over 0 VU, which a note in the mids is held down 6 dB for.
        let reduction = |frequency: f64| {
            let mut machine = Machine::new(sample_rate, 1);
            run(
                &mut machine,
                &glued,
                &sine(sample_rate, frequency, ZERO_VU * 3.981, 2.0),
            );
            machine.gain_reduction_db()
        };
        assert!(reduction(40.0) > -0.3, "40 Hz: {} dB", reduction(40.0));
        assert!(reduction(60.0) > -2.0, "60 Hz: {} dB", reduction(60.0));
        assert!((reduction(400.0) + 6.0).abs() < 0.8, "400 Hz: {} dB", reduction(400.0));
    }

    fn valves(glue: f64, position: usize) -> Settings {
        Settings {
            glue,
            limiter: Limiter::Valve(position),
            ..plain()
        }
    }

    #[test]
    fn the_valve_limiter_holds_the_loud_passages_and_leaves_the_quiet_ones() {
        for sample_rate in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
            let none = Settings { glue: 0.0, ..plain() };
            for position in [0, 3, 5] {
                // 20 dB under 0 VU: nothing changes.
                let quiet = gain_db(&valves(0.6, position), sample_rate, 1_000.0, 0.1 * ZERO_VU)
                    - gain_db(&none, sample_rate, 1_000.0, 0.1 * ZERO_VU);
                assert!(quiet.abs() < 0.3, "{sample_rate} Hz {position}: {quiet} dB");
                // 8 dB over: held down, and all the more as the threshold is turned up.
                let loud = |glue: f64| {
                    gain_db(&valves(glue, position), sample_rate, 1_000.0, 2.5 * ZERO_VU)
                        - gain_db(&none, sample_rate, 1_000.0, 2.5 * ZERO_VU)
                };
                let (some, more, most) = (loud(0.3), loud(0.6), loud(1.0));
                assert!(
                    some < -0.5 && more < some - 1.2 && most < more - 1.2,
                    "{sample_rate} Hz: {some} {more} {most}"
                );
                assert!(most > -14.0, "{sample_rate} Hz: {most}");
            }
        }
    }

    #[test]
    fn pushing_the_iron_changes_the_lows_and_leaves_the_rest_alone() {
        let sample_rate = 48_000.0;
        // Through the valve limiter with its threshold barely open.
        let played = |iron: f64, frequency: f64| {
            let settings = Settings {
                iron,
                glue: 0.01,
                limiter: Limiter::Valve(2),
                ..plain()
            };
            let mut machine = Machine::new(sample_rate, 1);
            let input = sine(sample_rate, frequency, ZERO_VU, 2.0);
            run(&mut machine, &settings, &input)
        };
        // How far under a signal another one differs from it, in decibels.
        let apart = |one: &[f32], other: &[f32]| {
            let half = one.len() / 2;
            let power: f64 = one[half..].iter().map(|&y| (y as f64).powi(2)).sum();
            let difference: f64 = one[half..]
                .iter()
                .zip(&other[half..])
                .map(|(&a, &b)| (a as f64 - b as f64).powi(2))
                .sum();
            10.0 * (power / difference.max(1e-30)).log10()
        };
        // On a low note, the real cores move the sound by a hundredth, cores eight times smaller
        // by several hundredths. The tape behind them distorts as much on its own, so this is
        // measured as a difference, not as a harmonic.
        let low = [0.0, 1.0, 8.0].map(|iron| played(iron, 40.0));
        let (real, pushed) = (apart(&low[0], &low[1]), apart(&low[0], &low[2]));
        assert!((35.0..50.0).contains(&real), "{real}");
        assert!((15.0..30.0).contains(&pushed), "{pushed}");
        // In the middle of the band there is nothing of it.
        let middle = [0.0, 8.0].map(|iron| played(iron, 1_000.0));
        assert!(apart(&middle[0], &middle[1]) > 60.0);
    }

    #[test]
    fn the_valve_limiter_at_zero_is_out_of_the_way() {
        let sample_rate = 48_000.0;
        let input = sine(sample_rate, 440.0, 3.0 * ZERO_VU, 0.5);
        let mut soft = Machine::new(sample_rate, 1);
        let mut valve = Machine::new(sample_rate, 1);
        let expected = run(&mut soft, &Settings { glue: 0.0, ..plain() }, &input);
        let output = run(&mut valve, &valves(0.0, 2), &input);
        assert_eq!(output, expected);
        assert_eq!(valve.gain_reduction_db(), 0.0);
    }

    #[test]
    fn the_delay_is_the_same_with_either_glue() {
        for sample_rate in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
            // A click, quiet enough for nothing to bend it: it comes out at the same sample.
            let mut input = vec![0.0f32; 4_000];
            input[100] = 0.01;
            let peak_at = |settings: &Settings| {
                let mut machine = Machine::new(sample_rate, 1);
                let output = run(&mut machine, settings, &input);
                let (at, _) =
                    output.iter().enumerate().fold(
                        (0, 0.0f32),
                        |best, (n, y)| if y.abs() > best.1 { (n, y.abs()) } else { best },
                    );
                (at, machine.latency())
            };
            let (soft, latency) = peak_at(&Settings { glue: 0.5, ..plain() });
            let (valve, same) = peak_at(&valves(0.5, 0));
            assert_eq!(latency, same);
            // The input transformer of the valve limiter is a filter with its corner at 21 kHz,
            // late by ten microseconds as any such filter: the click may fall that much later.
            let late = (15e-6 * sample_rate).ceil() as usize;
            assert!(
                (soft..=soft + late).contains(&valve),
                "{sample_rate} Hz: {soft} {valve}"
            );
            assert!(
                (soft as i64 - 100 - latency as i64).abs() <= 2,
                "{sample_rate} Hz: {soft} for {latency}"
            );
        }
    }

    #[test]
    fn switching_the_glue_while_playing_does_not_click() {
        let sample_rate = 48_000.0;
        let input = sine(sample_rate, 100.0, 2.0 * ZERO_VU, 1.5);
        let mut machine = Machine::new(sample_rate, 1);
        let mut output = Vec::new();
        for (index, chunk) in input.chunks(12_000).enumerate() {
            let settings = if index % 2 == 0 {
                Settings { glue: 0.6, ..plain() }
            } else {
                valves(0.6, 1)
            };
            let mut block = chunk.to_vec();
            machine.process(&settings, &mut [&mut block]);
            output.extend(block);
        }
        // A 100 Hz sine moves by 1.3 % of its amplitude from one sample to the next at most.
        let peak = output[24_000..].iter().fold(0.0f32, |peak, y| peak.max(y.abs()));
        let jump = output[6_000..]
            .windows(2)
            .fold(0.0f32, |jump, pair| jump.max((pair[1] - pair[0]).abs()));
        assert!(jump < 0.03 * peak, "a jump of {jump} for a peak of {peak}");
    }

    #[test]
    fn the_valve_limiter_does_the_same_whatever_the_size_of_the_buffers() {
        let sample_rate = 48_000.0;
        // Bursts on the left, a steady tone on the right, and a switch of glue on the way.
        let left: Vec<f32> = sine(sample_rate, 220.0, 4.0 * ZERO_VU, 0.6)
            .iter()
            .enumerate()
            .map(|(n, y)| if (n / 4_800) % 2 == 0 { *y } else { 0.05 * y })
            .collect();
        let right = sine(sample_rate, 3_000.0, ZERO_VU, 0.6);
        let render = |size: usize| {
            let mut machine = Machine::new(sample_rate, 2);
            let (mut left, mut right) = (left.clone(), right.clone());
            let mut done = 0;
            for (l, r) in left.chunks_mut(size).zip(right.chunks_mut(size)) {
                let settings = if done < 9_600 {
                    Settings { glue: 0.7, ..plain() }
                } else {
                    valves(0.7, 5)
                };
                done += l.len();
                machine.process(&settings, &mut [l, r]);
            }
            (left, right)
        };
        // 9 600 is a multiple of each size, so the switch falls on the same sample.
        let reference = render(9_600);
        for size in [1, 32, 50, 480] {
            assert_eq!(render(size), reference, "buffers of {size}");
        }
    }

    #[test]
    fn the_valve_limiter_holds_both_tracks_alike() {
        let sample_rate = 48_000.0;
        let mut machine = Machine::new(sample_rate, 2);
        // Loud on the left, quiet on the right: the right goes down with the left.
        let mut left = sine(sample_rate, 1_000.0, 3.0 * ZERO_VU, 1.0);
        let mut right = sine(sample_rate, 1_000.0, 0.05 * ZERO_VU, 1.0);
        machine.process(&valves(1.0, 0), &mut [&mut left, &mut right]);
        let held = level(&right, sample_rate, 1_000.0);
        assert!(machine.gain_reduction_db() < -6.0, "{}", machine.gain_reduction_db());
        let mut machine = Machine::new(sample_rate, 2);
        let mut left = sine(sample_rate, 1_000.0, 0.05 * ZERO_VU, 1.0);
        let mut right = sine(sample_rate, 1_000.0, 0.05 * ZERO_VU, 1.0);
        machine.process(&valves(1.0, 0), &mut [&mut left, &mut right]);
        let free = level(&right, sample_rate, 1_000.0);
        let difference = 20.0 * (held / free).log10();
        assert!(difference < -6.0, "{difference} dB");
        assert!(machine.gain_reduction_db() > -0.1);
    }

    #[test]
    fn a_slower_tape_has_softer_highs() {
        let at = |speed| {
            let settings = Settings { speed, ..plain() };
            gain_db(&settings, 48_000.0, 15_000.0, 0.01) - gain_db(&settings, 48_000.0, 1_000.0, 0.01)
        };
        let (slow, medium, fast) = (at(Speed::Slow), at(Speed::Medium), at(Speed::Fast));
        assert!(slow < medium - 1.0 && medium <= fast + 0.1, "{slow} {medium} {fast}");
        assert!(medium > -1.5, "15 ips: {medium} dB at 15 kHz");
    }

    #[test]
    fn hiss_has_the_announced_level_and_can_be_switched_off() {
        let sample_rate = 48_000.0;
        let silence = vec![0.0f32; 48_000];
        let rms = |hiss: f64| {
            let settings = Settings { hiss, ..plain() };
            let mut machine = Machine::new(sample_rate, 1);
            let output = run(&mut machine, &settings, &silence);
            let tail = &output[output.len() / 2..];
            (tail.iter().map(|&x| (x as f64).powi(2)).sum::<f64>() / tail.len() as f64).sqrt()
        };
        assert_eq!(rms(0.0), 0.0);
        let loudest = 20.0 * rms(1.0).log10();
        assert!((loudest + 56.0).abs() < 2.5, "{loudest} dBFS");
        let default = 20.0 * rms(Settings::default().hiss).log10();
        assert!(default < -88.0, "{default} dBFS");
    }

    #[test]
    fn wow_and_flutter_bend_the_pitch_only_slightly() {
        let sample_rate = 48_000.0;
        let settings = Settings {
            flutter: 1.0,
            ..plain()
        };
        let mut machine = Machine::new(sample_rate, 1);
        let output = run(&mut machine, &settings, &sine(sample_rate, 1_000.0, 0.05, 4.0));
        // Period by period, from the upward zero crossings.
        let mut crossings = Vec::new();
        for n in 48_000..output.len() - 1 {
            if output[n] <= 0.0 && output[n + 1] > 0.0 {
                let fraction = output[n] as f64 / (output[n] as f64 - output[n + 1] as f64);
                crossings.push(n as f64 + fraction);
            }
        }
        let periods: Vec<f64> = crossings.windows(2).map(|pair| pair[1] - pair[0]).collect();
        let (shortest, longest) = periods
            .iter()
            .fold((f64::MAX, 0.0f64), |(low, high), &p| (low.min(p), high.max(p)));
        let deviation = (longest - shortest) / 48.0 / 2.0;
        assert!(deviation > 0.0005 && deviation < 0.006, "deviation {deviation}");
    }

    #[test]
    fn wow_and_flutter_leave_the_level_of_the_highs_steady() {
        // Read between two samples, the highs must be what they are on the samples: otherwise
        // their level follows the wandering delay.
        for sample_rate in [44_100.0, 48_000.0] {
            let settings = Settings {
                flutter: 1.0,
                ..plain()
            };
            let mut machine = Machine::new(sample_rate, 1);
            let output = run(&mut machine, &settings, &sine(sample_rate, 15_000.0, 0.01, 6.0));
            let (low, high) = envelope(&output, sample_rate);
            let ripple = 20.0 * (high / low).log10();
            assert!(ripple < 0.5, "{sample_rate} Hz: the level moves by {ripple} dB");
        }
    }

    #[test]
    fn both_tracks_share_the_transport_but_not_the_hiss() {
        let sample_rate = 48_000.0;
        let mut machine = Machine::new(sample_rate, 2);
        let settings = Settings {
            flutter: 1.0,
            hiss: 0.0,
            ..Settings::default()
        };
        let mut left = sine(sample_rate, 700.0, 0.1, 0.5);
        let mut right = left.clone();
        machine.process(&settings, &mut [&mut left, &mut right]);
        assert_eq!(left, right);

        let noisy = Settings {
            hiss: 1.0,
            ..Settings::default()
        };
        let mut machine = Machine::new(sample_rate, 2);
        let (mut left, mut right) = (vec![0.0f32; 4_800], vec![0.0f32; 4_800]);
        machine.process(&noisy, &mut [&mut left, &mut right]);
        assert_ne!(left, right);
    }

    #[test]
    fn the_meter_reads_zero_vu_at_the_reference_level() {
        let sample_rate = 48_000.0;
        let mut machine = Machine::new(sample_rate, 1);
        run(&mut machine, &plain(), &sine(sample_rate, 1_000.0, ZERO_VU, 1.0));
        assert!((machine.vu(0) - 1.0).abs() < 0.02, "{}", machine.vu(0));
        assert!((machine.peak(0) as f64 - ZERO_VU).abs() < 0.002);
        // 6 dB more at the input reads 6 dB higher.
        let louder = Settings {
            input_db: 6.0,
            ..plain()
        };
        let mut machine = Machine::new(sample_rate, 1);
        run(&mut machine, &louder, &sine(sample_rate, 1_000.0, ZERO_VU, 1.0));
        assert!((20.0 * (machine.vu(0) as f64).log10() - 6.0).abs() < 0.2);
    }

    #[test]
    fn the_output_peak_is_that_of_the_last_call() {
        let sample_rate = 48_000.0;
        let settings = Settings {
            output_db: 6.0,
            ..plain()
        };
        let mut machine = Machine::new(sample_rate, 2);
        let mut left = sine(sample_rate, 1_000.0, 0.5, 0.5);
        let mut right = vec![0.0f32; left.len()];
        machine.process(&settings, &mut [&mut left, &mut right]);
        let highest = left.iter().fold(0.0f32, |peak, y| peak.max(y.abs()));
        assert!(highest > 0.7, "{highest}");
        assert_eq!(machine.output_peak(0), highest);
        assert_eq!(machine.output_peak(1), 0.0);
        // The peak to the tape is also the highest of the whole call, not of its last block.
        assert!((machine.peak(0) - 0.5).abs() < 1e-3, "{}", machine.peak(0));
        machine.process(&settings, &mut [&mut [0.0; 64], &mut [0.0; 64]]);
        assert!(machine.output_peak(0) < highest);
    }

    #[test]
    fn the_level_of_the_track_is_measured_before_the_input_gain_and_kept_through_silence() {
        let sample_rate = 48_000.0;
        // A track at −12 VU, with the input pushed: the reading is that of the track.
        let pushed = Settings {
            input_db: 15.0,
            ..plain()
        };
        let mut machine = Machine::new(sample_rate, 1);
        assert_eq!(machine.source_level(), 0.0);
        run(&mut machine, &pushed, &sine(sample_rate, 1_000.0, ZERO_VU * 0.25, 10.0));
        let level = 20.0 * (machine.source_level() as f64).log10();
        assert!((level + 12.0).abs() < 0.5, "{level} VU");
        // A minute of silence changes nothing.
        run(&mut machine, &pushed, &vec![0.0; 48_000 * 60]);
        let after = 20.0 * (machine.source_level() as f64).log10();
        assert!((after - level).abs() < 0.3, "{after} VU");
    }

    #[test]
    fn the_size_of_the_buffers_changes_nothing() {
        // The controls move halfway through, so that everything is gliding. Mix starts at 0 % for
        // the dry signal to be falling in step with the transport as well.
        let before = Settings {
            mix: 0.0,
            ..Settings::default()
        };
        let after = Settings {
            input_db: 9.0,
            output_db: -9.0,
            speed: Speed::Slow,
            formula: Formula::Vintage,
            bump: 1.0,
            highs: -0.5,
            flutter: 0.8,
            hiss: 0.5,
            mix: 0.5,
            warmth: 0.9,
            glue: 0.9,
            limiter: Limiter::Soft,
            iron: 3.0,
        };
        for sample_rate in [44_100.0, 48_000.0] {
            // Two different tracks, the louder one on the right.
            let input = [
                sine(sample_rate, 300.0, 0.3, 0.4),
                sine(sample_rate, 1_700.0, 0.45, 0.4),
            ];
            let turn = input[0].len() / 2 + 5;
            let render = |size: usize| {
                let mut machine = Machine::new(sample_rate, 2);
                let [mut left, mut right] = input.clone();
                // What the meters read at the end of each stretch, whatever the last call was.
                let mut readings = Vec::new();
                for (settings, range) in [(&before, 0..turn), (&after, turn..left.len())] {
                    let chunks = left[range.clone()].chunks_mut(size).zip(right[range].chunks_mut(size));
                    for (left, right) in chunks {
                        machine.process(settings, &mut [left, right]);
                    }
                    readings.push((machine.vu(0), machine.vu(1), machine.source_level()));
                }
                (left, right, readings)
            };
            let reference = render(512);
            assert!(reference
                .2
                .iter()
                .all(|&(left, right, source)| left > 0.0 && right > left && source > 0.0));
            for size in [1, 7, 16, 113] {
                assert!(render(size) == reference, "{sample_rate} Hz, buffers of {size} samples");
            }
        }
    }

    #[test]
    fn the_controls_arrive_where_they_are_sent() {
        let sample_rate = 48_000.0;
        let mut machine = Machine::new(sample_rate, 1);
        let silence = vec![0.0f32; 48_000];
        let busy = Settings {
            input_db: 6.0,
            output_db: 3.0,
            flutter: 1.0,
            hiss: 1.0,
            mix: 0.5,
            glue: 1.0,
            ..Settings::default()
        };
        run(&mut machine, &busy, &silence);
        // Everything back to nothing: a second later the stages are switched off for good.
        let bare = Settings { mix: 1.0, ..plain() };
        run(&mut machine, &bare, &silence);
        assert_eq!(machine.control.unwrap().0, Voicing::of(&bare, &machine.makeup));
        assert_eq!((machine.input_gain, machine.output_gain, machine.mix), (1.0, 1.0, 1.0));
        assert_eq!(machine.gain_reduction_db(), 0.0);
    }

    #[test]
    fn samples_that_are_not_numbers_are_taken_as_silence() {
        let sample_rate = 48_000.0;
        let settings = Settings {
            glue: 1.0,
            ..Settings::default()
        };
        let clean = sine(sample_rate, 440.0, 0.3, 0.5);
        let mut broken = clean.clone();
        let mut silenced = clean.clone();
        for (n, bad) in [(5_000, f32::NAN), (5_001, f32::INFINITY), (9_000, f32::NEG_INFINITY)] {
            broken[n] = bad;
            silenced[n] = 0.0;
        }
        let mut machine = Machine::new(sample_rate, 1);
        let output = run(&mut machine, &settings, &broken);
        assert!(output.iter().all(|y| y.is_finite()));
        assert!(machine.vu(0).is_finite() && machine.peak(0).is_finite());
        assert!(machine.source_level().is_finite() && machine.gain_reduction_db().is_finite());
        // Nothing else than a sample of silence went through.
        let mut machine = Machine::new(sample_rate, 1);
        assert_eq!(output, run(&mut machine, &settings, &silenced));
    }

    #[test]
    fn extreme_settings_and_levels_never_break_the_output() {
        for sample_rate in [44_100.0, 96_000.0, 192_000.0] {
            let mut machine = Machine::new(sample_rate, 2);
            let mut seed = 3u32;
            let mut noise = |scale: f32| -> Vec<f32> {
                (0..20_000)
                    .map(|_| {
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        (seed as f32 / u32::MAX as f32 * 2.0 - 1.0) * scale
                    })
                    .collect()
            };
            for (speed, formula, scale, limiter) in [
                (Speed::Slow, Formula::Vintage, 1.0, Limiter::Soft),
                (Speed::Fast, Formula::Modern, 30.0, Limiter::Valve(5)),
                (Speed::Medium, Formula::Classic, 0.0, Limiter::Valve(0)),
                (Speed::Medium, Formula::Classic, 30.0, Limiter::Valve(2)),
            ] {
                let settings = Settings {
                    input_db: 24.0,
                    output_db: 0.0,
                    speed,
                    formula,
                    bump: 1.0,
                    highs: 1.0,
                    flutter: 1.0,
                    hiss: 1.0,
                    mix: 1.0,
                    warmth: 1.0,
                    glue: 1.0,
                    limiter,
                    iron: 8.0,
                };
                let (mut left, mut right) = (noise(scale), noise(scale));
                machine.process(&settings, &mut [&mut left, &mut right]);
                for &y in left.iter().chain(&right) {
                    assert!(
                        y.is_finite() && y.abs() < 8.0,
                        "{sample_rate} Hz {speed:?} {formula:?}: {y}"
                    );
                }
            }
        }
    }
}
