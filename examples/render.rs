//! Runs a WAV file through a preset and reports what changed: the level on the tape, how much of
//! the output differs from the input, and the balance by frequency band. Handy to check on a real
//! recording whether a setting does anything audible before trusting one's ears or blaming them.
//!
//! `cargo run --release --example render -- <in.wav> <preset number> [input dB] [out.wav] [iron]`
//!
//! The presets are numbered from 0 in the order of the menu. The gain link is on, as in the plugin
//! by default.

use bobine::filters::{Biquad, Coeffs};
use bobine::machine::{Machine, Settings, ZERO_VU};
use bobine::presets::PRESETS;
use std::{env, fs};

/// The channels of a WAV file (the first two at most) and its sample rate.
fn read_wav(path: &str) -> (Vec<Vec<f32>>, f32) {
    let bytes = fs::read(path).expect("cannot read the file");
    let u16_at = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]) as usize;
    let u32_at = |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]) as usize;
    let (mut format, mut channels, mut rate, mut bits) = (1, 1, 48_000, 16);
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let (id, size) = (&bytes[at..at + 4], u32_at(at + 4));
        let body = at + 8;
        if id == b"fmt " {
            format = u16_at(body);
            channels = u16_at(body + 2);
            rate = u32_at(body + 4);
            bits = u16_at(body + 14);
            if format == 0xFFFE {
                format = u16_at(body + 24);
            }
        } else if id == b"data" {
            let end = (body + size).min(bytes.len());
            let width = bits / 8;
            let mut samples = vec![Vec::new(); channels.min(2)];
            for frame in bytes[body..end].chunks_exact(width * channels) {
                for (channel, sample) in samples.iter_mut().zip(frame.chunks_exact(width)) {
                    channel.push(match (format, bits) {
                        (1, 16) => i16::from_le_bytes([sample[0], sample[1]]) as f32 / 32768.0,
                        (1, 24) => (i32::from_le_bytes([0, sample[0], sample[1], sample[2]]) >> 8) as f32 / 8_388_608.0,
                        (1, 32) => i32::from_le_bytes(sample.try_into().unwrap()) as f32 / 2_147_483_648.0,
                        (3, 32) => f32::from_le_bytes(sample.try_into().unwrap()),
                        other => panic!("unsupported format {other:?}"),
                    });
                }
            }
            println!(
                "{path}: format {format}, {channels} ch, {rate} Hz, {bits} bits, {:.1} s",
                samples[0].len() as f32 / rate as f32
            );
            return (samples, rate as f32);
        }
        at = body + size + (size & 1);
    }
    panic!("no data chunk");
}

/// Writes the channels as 32-bit floats, so that nothing is lost on the way out.
fn write_wav(path: &str, channels: &[Vec<f32>], rate: f32) {
    let mut out = Vec::new();
    let count = channels.len() as u32;
    let data = channels[0].len() as u32 * count * 4;
    out.extend(b"RIFF");
    out.extend((36 + data).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(3u16.to_le_bytes());
    out.extend((count as u16).to_le_bytes());
    out.extend((rate as u32).to_le_bytes());
    out.extend((rate as u32 * count * 4).to_le_bytes());
    out.extend((count as u16 * 4).to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend(b"data");
    out.extend(data.to_le_bytes());
    for index in 0..channels[0].len() {
        for channel in channels {
            out.extend(channel[index].to_le_bytes());
        }
    }
    fs::write(path, out).expect("cannot write the file");
}

fn rms_db(signal: &[f32]) -> f64 {
    let power = signal.iter().map(|&x| (x as f64).powi(2)).sum::<f64>() / signal.len().max(1) as f64;
    10.0 * power.max(1e-20).log10()
}

/// The part of `signal` between two frequencies (0 for no limit on that side).
fn band(signal: &[f32], rate: f64, low: f64, high: f64) -> Vec<f32> {
    let mut stages = Vec::new();
    if low > 0.0 {
        stages.push(Coeffs::highpass(rate, low, 0.707));
        stages.push(Coeffs::highpass(rate, low, 0.707));
    }
    if high > 0.0 {
        stages.push(Coeffs::lowpass(rate, high, 0.707));
        stages.push(Coeffs::lowpass(rate, high, 0.707));
    }
    let mut states = vec![Biquad::default(); stages.len()];
    signal
        .iter()
        .map(|&x| {
            let mut y = x as f64;
            for (state, stage) in states.iter_mut().zip(&stages) {
                y = state.process(stage, y);
            }
            y as f32
        })
        .collect()
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: render <in.wav> <preset number> [input dB] [out.wav] [iron]");
        std::process::exit(2);
    }
    let (input, rate) = read_wav(&args[1]);
    let preset = PRESETS[args[2].parse::<usize>().expect("preset number")];
    let input_db = args
        .get(3)
        .and_then(|arg| arg.parse().ok())
        .unwrap_or(preset.input_db as f64);
    let settings = Settings {
        input_db,
        output_db: -input_db,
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
        iron: args.get(5).and_then(|arg| arg.parse().ok()).unwrap_or(1.0),
    };

    let mut machine = Machine::new(rate as f64, input.len());
    let latency = machine.latency();
    let mut output = input.clone();
    // The loudest channel is the one reported: a take is often on one side of a stereo file only.
    let loudest = (0..input.len())
        .max_by(|&a, &b| rms_db(&input[a]).total_cmp(&rms_db(&input[b])))
        .unwrap_or(0);
    // What its meter shows, block after block.
    let mut readings = Vec::new();
    let length = output[0].len();
    let mut start = 0;
    while start < length {
        let end = (start + 512).min(length);
        let mut slices: Vec<&mut [f32]> = output.iter_mut().map(|channel| &mut channel[start..end]).collect();
        machine.process(&settings, &mut slices);
        readings.push(20.0 * (machine.vu(loudest) as f64).max(1e-6).log10());
        start = end;
    }

    let source = &input[loudest];
    if input.len() > 1 {
        println!("channel {} of {} is reported, the loudest", loudest + 1, input.len());
    }
    println!(
        "input: {:.1} dBFS RMS, peak {:.1} dBFS",
        rms_db(source),
        20.0 * source.iter().fold(0f32, |m, x| m.max(x.abs())).max(1e-9).log10()
    );
    readings.sort_by(|a, b| a.total_cmp(b));
    let at = |share: f64| readings[((readings.len() - 1) as f64 * share) as usize];
    println!(
        "level on the tape with Input at {input_db:+.1} dB: median {:+.1} VU, loud passages {:+.1} VU, highest {:+.1} VU",
        at(0.5),
        at(0.9),
        at(1.0)
    );
    println!(
        "(0 VU is a sine at {:.0} dBFS; the tape colours from about 0 VU and saturates above +6)",
        20.0 * ZERO_VU.log10()
    );

    // The output is late by the latency: line both up before comparing.
    let processed = &output[loudest][latency..];
    let original = &source[..processed.len()];
    println!(
        "\noutput level: {:+.2} dB against the input",
        rms_db(processed) - rms_db(original)
    );
    let residue: Vec<f32> = processed.iter().zip(original).map(|(y, x)| y - x).collect();
    println!(
        "what changed (output minus input): {:.1} dB below the signal",
        rms_db(original) - rms_db(&residue)
    );

    println!("\nbalance by band (dB against the input)");
    for (name, low, high) in [
        ("below 80 Hz", 0.0, 80.0),
        ("80 to 250 Hz", 80.0, 250.0),
        ("250 Hz to 2 kHz", 250.0, 2_000.0),
        ("2 to 6 kHz", 2_000.0, 6_000.0),
        ("above 6 kHz", 6_000.0, 0.0),
    ] {
        let before = rms_db(&band(original, rate as f64, low, high));
        let after = rms_db(&band(processed, rate as f64, low, high));
        println!("{name:>16}: {:+.2}   (the band is at {before:.0} dBFS)", after - before);
    }

    if let Some(path) = args.get(4) {
        write_wav(path, &output, rate);
        println!("\nwritten to {path}");
    }
}
