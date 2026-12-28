#![allow(semicolon_in_expressions_from_non_local_macros)] // nih-plug's VST3 macro

//! Bobine: a tape machine for the master bus or any track. Saturation and compression of the tape,
//! head bump, soft highs, wow and flutter, hiss. The sound itself is in [`machine`]; this file
//! exposes it as a plugin.

mod editor;
pub mod filters;
pub mod flutter;
pub mod glue;
pub mod i18n;
pub mod machine;
pub mod oversample;
pub mod presets;
pub mod tape;
pub mod valve;

use machine::{Formula, Limiter, Machine, Settings, Speed};
use nih_plug::prelude::*;
use nih_plug_egui::EguiState;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// What the audio thread shows to the interface.
#[derive(Default)]
pub struct Meters {
    /// Level sent to the tape on each track; 1 is 0 VU.
    pub vu: [AtomicF32; 2],
    /// Highest level sent to the tape lately on each track; 1 is full scale.
    pub peak: [AtomicF32; 2],
    /// Whether the plugin processes one channel only.
    pub mono: AtomicBool,
    /// Whether the host is playing, or sound is coming in.
    pub rolling: AtomicBool,
    /// How loud the loud passages of the track are, before the input gain; 1 is 0 VU, 0 until
    /// something was played.
    pub source: AtomicF32,
    /// Deepest gain reduction of the glue lately, in decibels (0 or less).
    pub reduction: AtomicF32,
    /// Highest level at the output lately on each track; 1 is full scale.
    pub output: [AtomicF32; 2],
}

pub struct Bobine {
    params: Arc<BobineParams>,
    machine: Machine,
    meters: Arc<Meters>,
}

#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeedParam {
    #[id = "7.5"]
    #[name = "7.5 ips"]
    Slow,
    #[id = "15"]
    #[name = "15 ips"]
    Medium,
    #[id = "30"]
    #[name = "30 ips"]
    Fast,
}

#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormulaParam {
    #[id = "modern"]
    Modern,
    #[id = "classic"]
    Classic,
    #[id = "vintage"]
    Vintage,
}

#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimiterParam {
    #[id = "soft"]
    Soft,
    #[id = "valve1"]
    #[name = "Valves 1"]
    Valve1,
    #[id = "valve2"]
    #[name = "Valves 2"]
    Valve2,
    #[id = "valve3"]
    #[name = "Valves 3"]
    Valve3,
    #[id = "valve4"]
    #[name = "Valves 4"]
    Valve4,
    #[id = "valve5"]
    #[name = "Valves 5"]
    Valve5,
    #[id = "valve6"]
    #[name = "Valves 6"]
    Valve6,
}

impl From<Limiter> for LimiterParam {
    fn from(limiter: Limiter) -> Self {
        match limiter {
            Limiter::Soft => LimiterParam::Soft,
            Limiter::Valve(position) => LimiterParam::from_index(position.min(5) + 1),
        }
    }
}

impl From<LimiterParam> for Limiter {
    fn from(limiter: LimiterParam) -> Self {
        match limiter.to_index() {
            0 => Limiter::Soft,
            index => Limiter::Valve(index - 1),
        }
    }
}

impl From<Speed> for SpeedParam {
    fn from(speed: Speed) -> Self {
        match speed {
            Speed::Slow => SpeedParam::Slow,
            Speed::Medium => SpeedParam::Medium,
            Speed::Fast => SpeedParam::Fast,
        }
    }
}

impl From<Formula> for FormulaParam {
    fn from(formula: Formula) -> Self {
        match formula {
            Formula::Modern => FormulaParam::Modern,
            Formula::Classic => FormulaParam::Classic,
            Formula::Vintage => FormulaParam::Vintage,
        }
    }
}

#[derive(Params)]
pub struct BobineParams {
    // Not the key of the versions with a narrower window: a project saved with one of them
    // would bring its size back and cut the right of this one.
    #[persist = "editor-state-996"]
    editor_state: Arc<EguiState>,
    /// Interface language (`fr`, `en`); empty until the user chooses, in which case the system
    /// language is followed.
    #[persist = "language"]
    language: Arc<parking_lot::RwLock<String>>,

    #[id = "input"]
    pub input: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
    /// Takes off the output what the input adds.
    #[id = "link"]
    pub link: BoolParam,
    #[id = "speed"]
    pub speed: EnumParam<SpeedParam>,
    #[id = "formula"]
    pub formula: EnumParam<FormulaParam>,
    #[id = "lows"]
    pub lows: FloatParam,
    #[id = "highs"]
    pub highs: FloatParam,
    #[id = "flutter"]
    pub flutter: FloatParam,
    #[id = "hiss"]
    pub hiss: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "warmth"]
    pub warmth: FloatParam,
    #[id = "glue"]
    pub glue: FloatParam,
    /// What the glue is made of.
    #[id = "limiter"]
    pub limiter: EnumParam<LimiterParam>,
    /// How hard the iron of the transformers of the valve limiter is pushed, 1 for the real ones.
    #[id = "iron"]
    pub iron: FloatParam,
}

fn decibels(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_unit(" dB")
        .with_value_to_string(Arc::new(|value| {
            // No "-0.0".
            let rounded = (value * 10.0).round() / 10.0;
            if rounded > 0.0 {
                format!("+{rounded:.1}")
            } else {
                format!("{:.1}", rounded + 0.0)
            }
        }))
}

fn percent(name: &str, default: f32, min: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max: 1.0 })
        .with_unit(" %")
        .with_value_to_string(Arc::new(|value| format!("{:.0}", (value * 100.0).round() + 0.0)))
        .with_string_to_value(Arc::new(|text| {
            let number: f32 = text.trim().trim_end_matches('%').trim().parse().ok()?;
            Some(number / 100.0)
        }))
}

impl Default for BobineParams {
    fn default() -> Self {
        let defaults = Settings::default();
        Self {
            editor_state: EguiState::from_size(editor::WIDTH, editor::HEIGHT),
            language: Arc::default(),
            input: decibels("Input", defaults.input_db as f32, -12.0, 24.0),
            output: decibels("Output", defaults.output_db as f32, -24.0, 12.0),
            link: BoolParam::new("Gain link", true),
            speed: EnumParam::new("Speed", SpeedParam::Medium),
            formula: EnumParam::new("Tape", FormulaParam::Classic),
            lows: percent("Head bump", defaults.bump as f32, 0.0),
            highs: percent("Highs", defaults.highs as f32, -1.0),
            flutter: percent("Wow and flutter", defaults.flutter as f32, 0.0),
            hiss: percent("Hiss", defaults.hiss as f32, 0.0),
            mix: percent("Mix", defaults.mix as f32, 0.0),
            warmth: percent("Warmth", defaults.warmth as f32, 0.0),
            glue: percent("Glue", defaults.glue as f32, 0.0),
            limiter: EnumParam::new("Glue type", LimiterParam::Soft),
            // The real cores sit a third of the way up, and half of the travel is under twice.
            iron: FloatParam::new(
                "Iron",
                defaults.iron as f32,
                FloatRange::Skewed {
                    min: 0.0,
                    max: 8.0,
                    factor: 0.5,
                },
            )
            .with_value_to_string(Arc::new(|value| format!("×{:.1}", (value * 10.0).round() / 10.0 + 0.0)))
            .with_string_to_value(Arc::new(|text| {
                text.trim().trim_start_matches(['×', 'x', 'X']).trim().parse().ok()
            })),
        }
    }
}

impl BobineParams {
    /// The controls as the machine wants them.
    pub(crate) fn settings(&self) -> Settings {
        let input_db = self.input.value() as f64;
        let compensation = if self.link.value() { -input_db } else { 0.0 };
        Settings {
            input_db,
            output_db: self.output.value() as f64 + compensation,
            speed: match self.speed.value() {
                SpeedParam::Slow => Speed::Slow,
                SpeedParam::Medium => Speed::Medium,
                SpeedParam::Fast => Speed::Fast,
            },
            formula: match self.formula.value() {
                FormulaParam::Modern => Formula::Modern,
                FormulaParam::Classic => Formula::Classic,
                FormulaParam::Vintage => Formula::Vintage,
            },
            bump: self.lows.value() as f64,
            highs: self.highs.value() as f64,
            flutter: self.flutter.value() as f64,
            hiss: self.hiss.value() as f64,
            mix: self.mix.value() as f64,
            warmth: self.warmth.value() as f64,
            glue: self.glue.value() as f64,
            limiter: self.limiter.value().into(),
            iron: self.iron.value() as f64,
        }
    }
}

impl Default for Bobine {
    fn default() -> Self {
        Self {
            params: Arc::new(BobineParams::default()),
            machine: Machine::new(48_000.0, 2),
            meters: Arc::new(Meters::default()),
        }
    }
}

impl Plugin for Bobine {
    const NAME: &'static str = "Bobine";
    const VENDOR: &'static str = "r3dlight";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(self.params.clone(), self.meters.clone())
    }

    fn initialize(
        &mut self,
        audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        let channels = audio_io_layout
            .main_input_channels
            .map_or(2, |count| count.get() as usize);
        self.machine = Machine::new(buffer_config.sample_rate as f64, channels);
        self.meters.mono.store(channels == 1, Ordering::Relaxed);
        // The oversampling filters and the wow and flutter delay: the host shifts the track back.
        context.set_latency_samples(self.machine.latency() as u32);
        true
    }

    fn reset(&mut self) {
        self.machine.reset();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let settings = self.params.settings();
        self.machine.process(&settings, buffer.as_slice());

        let mut sounding = false;
        for track in 0..2 {
            let vu = self.machine.vu(track);
            sounding |= vu > 0.003;
            self.meters.vu[track].store(vu, Ordering::Relaxed);
            // The interface takes the peaks and puts zero back, so that none is missed between two
            // of its frames.
            let peak = self.machine.peak(track);
            if peak > self.meters.peak[track].load(Ordering::Relaxed) {
                self.meters.peak[track].store(peak, Ordering::Relaxed);
            }
            let output = self.machine.output_peak(track);
            if output > self.meters.output[track].load(Ordering::Relaxed) {
                self.meters.output[track].store(output, Ordering::Relaxed);
            }
        }
        self.meters.source.store(self.machine.source_level(), Ordering::Relaxed);
        // Likewise for the deepest reduction.
        let reduction = self.machine.gain_reduction_db();
        if reduction < self.meters.reduction.load(Ordering::Relaxed) {
            self.meters.reduction.store(reduction, Ordering::Relaxed);
        }
        self.meters
            .rolling
            .store(context.transport().playing || sounding, Ordering::Relaxed);

        if settings.hiss > 0.0 {
            // The hiss never stops.
            ProcessStatus::KeepAlive
        } else {
            // What is still in the delays, and the lows that ring a little longer.
            ProcessStatus::Tail(self.machine.latency() as u32 + (self.machine.sample_rate() * 0.25) as u32)
        }
    }
}

impl ClapPlugin for Bobine {
    const CLAP_ID: &'static str = "org.r3dlight.bobine";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Tape machine: saturation, head bump, wow and flutter, hiss");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Distortion,
        ClapFeature::Mastering,
        ClapFeature::Stereo,
        ClapFeature::Mono,
    ];
}

impl Vst3Plugin for Bobine {
    const VST3_CLASS_ID: [u8; 16] = *b"BobineTapeMachin";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[
        Vst3SubCategory::Fx,
        Vst3SubCategory::Distortion,
        Vst3SubCategory::Mastering,
    ];
}

#[cfg(feature = "export")]
nih_export_clap!(Bobine);
#[cfg(feature = "export")]
nih_export_vst3!(Bobine);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linking_the_gains_takes_off_the_output_what_the_input_adds() {
        let params = BobineParams::default();
        let (settings, defaults) = (params.settings(), Settings::default());
        assert_eq!((settings.input_db, settings.output_db), (0.0, 0.0));
        assert_eq!((settings.speed, settings.formula), (defaults.speed, defaults.formula));
        assert!((settings.flutter - defaults.flutter).abs() < 1e-6 && (settings.hiss - defaults.hiss).abs() < 1e-6);
        // 6 dB more at the input is taken off the output, unless the link is switched off.
        let hotter = Settings {
            input_db: 6.0,
            output_db: -6.0,
            ..settings
        };
        assert_eq!(
            hotter.input_db + hotter.output_db,
            settings.input_db + settings.output_db
        );
        assert_eq!(params.input.normalized_value_to_string(0.5, true), "+6.0 dB");
        assert_eq!(params.input.normalized_value_to_string(1.0 / 3.0, true), "0.0 dB");
        assert_eq!(params.highs.normalized_value_to_string(0.25, true), "-50 %");
        assert_eq!(params.highs.string_to_normalized_value("50 %"), Some(0.75));
        assert_eq!(params.speed.normalized_value_to_string(0.0, true), "7.5 ips");
    }
}
