//! Prints what the machine does to test tones: frequency response, level and distortion against
//! the input level, noise floor. Handy to check a change of voicing by numbers before listening.
//!
//! `cargo run --release --example measure [sample rate]`

use bobine::machine::{Formula, Machine, Settings, Speed, ZERO_VU};
use std::f64::consts::TAU;

fn tone(settings: &Settings, sample_rate: f64, frequency: f64, amplitude: f64) -> Vec<f32> {
    let mut machine = Machine::new(sample_rate, 1);
    let mut signal: Vec<f32> = (0..(1.5 * sample_rate) as usize)
        .map(|n| (amplitude * (TAU * frequency * n as f64 / sample_rate).sin()) as f32)
        .collect();
    for chunk in signal.chunks_mut(256) {
        machine.process(settings, &mut [chunk]);
    }
    // The last second: a whole number of periods of any whole frequency.
    signal.split_off((0.5 * sample_rate) as usize)
}

fn level(signal: &[f32], sample_rate: f64, frequency: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (n, &y) in signal.iter().enumerate() {
        let phase = TAU * frequency * n as f64 / sample_rate;
        re += y as f64 * phase.cos();
        im += y as f64 * phase.sin();
    }
    2.0 * re.hypot(im) / signal.len() as f64
}

fn db(ratio: f64) -> f64 {
    20.0 * ratio.max(1e-12).log10()
}

fn main() {
    let sample_rate: f64 = std::env::args()
        .nth(1)
        .and_then(|arg| arg.parse().ok())
        .unwrap_or(48_000.0);
    let clean = Settings {
        warmth: 0.0,
        glue: 0.0,
        flutter: 0.0,
        hiss: 0.0,
        ..Settings::default()
    };
    println!(
        "Sample rate {sample_rate} Hz, latency {} samples",
        Machine::new(sample_rate, 2).latency()
    );

    println!("\nFrequency response at -40 dBFS, Lows 50 %, Highs 0 %, Warmth 0 % (dB relative to 1 kHz)");
    let frequencies = [
        20.0, 30.0, 40.0, 55.0, 80.0, 110.0, 200.0, 500.0, 1_000.0, 5_000.0, 10_000.0, 15_000.0, 18_000.0, 20_000.0,
    ];
    print!("{:>10}", "Hz");
    for frequency in frequencies {
        print!("{frequency:>7}");
    }
    println!();
    for speed in [Speed::Slow, Speed::Medium, Speed::Fast] {
        let settings = Settings { speed, ..clean };
        let reference = level(&tone(&settings, sample_rate, 1_000.0, 0.01), sample_rate, 1_000.0);
        print!("{:>6} ips", speed.inches_per_second());
        for frequency in frequencies {
            let output = level(&tone(&settings, sample_rate, frequency, 0.01), sample_rate, frequency);
            print!("{:>7.1}", db(output / reference));
        }
        println!();
    }

    println!("\nWhat Warmth adds at 15 ips (dB)");
    print!("{:>10}", "Hz");
    for frequency in frequencies {
        print!("{frequency:>7}");
    }
    println!();
    for warmth in [0.3, 0.6, 1.0] {
        let settings = Settings { warmth, ..clean };
        print!("{:>8.0} %", warmth * 100.0);
        for frequency in frequencies {
            let with = level(&tone(&settings, sample_rate, frequency, 0.01), sample_rate, frequency);
            let without = level(&tone(&clean, sample_rate, frequency, 0.01), sample_rate, frequency);
            print!("{:>7.1}", db(with / without));
        }
        let output = tone(&settings, sample_rate, 1_000.0, ZERO_VU * 2.0);
        println!(
            "   H2 at +6 VU: {:.2} %",
            100.0 * level(&output, sample_rate, 2_000.0) / level(&output, sample_rate, 1_000.0)
        );
    }

    println!("\n1 kHz at 15 ips against the level sent to the tape (no bump, no warmth)");
    println!(
        "{:>8} {:>9} {:>9} {:>9} {:>9}",
        "VU", "formula", "gain dB", "H2 %", "H3 %"
    );
    for formula in [Formula::Modern, Formula::Classic, Formula::Vintage] {
        for vu in [-40.0, -20.0, -10.0, 0.0, 3.0, 6.0, 9.0, 12.0, 18.0] {
            let amplitude = ZERO_VU * 10f64.powf(vu / 20.0);
            let settings = Settings {
                formula,
                bump: 0.0,
                ..clean
            };
            let output = tone(&settings, sample_rate, 1_000.0, amplitude);
            let fundamental = level(&output, sample_rate, 1_000.0);
            println!(
                "{:>8} {:>9} {:>9.2} {:>9.3} {:>9.3}",
                vu,
                format!("{formula:?}"),
                db(fundamental / amplitude),
                100.0 * level(&output, sample_rate, 2_000.0) / fundamental,
                100.0 * level(&output, sample_rate, 3_000.0) / fundamental,
            );
        }
    }

    println!("\nHighs against the level, Classic at 15 ips (gain in dB)");
    println!("{:>8} {:>9} {:>9} {:>9}", "VU", "1 kHz", "5 kHz", "10 kHz");
    for vu in [0.0, 6.0, 12.0] {
        let amplitude = ZERO_VU * 10f64.powf(vu / 20.0);
        print!("{vu:>8}");
        for frequency in [1_000.0, 5_000.0, 10_000.0] {
            let quiet = level(&tone(&clean, sample_rate, frequency, 0.001), sample_rate, frequency) / 0.001;
            let output = level(&tone(&clean, sample_rate, frequency, amplitude), sample_rate, frequency);
            print!(" {:>9.2}", db(output / amplitude / quiet));
        }
        println!();
    }

    // Ten seconds of stereo noise, to see how much processor the machine takes.
    let mut machine = Machine::new(sample_rate, 2);
    let mut seed = 1u32;
    let mut noise = || -> Vec<f32> {
        (0..(10.0 * sample_rate) as usize)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed as f32 / u32::MAX as f32 - 0.5) * 0.5
            })
            .collect()
    };
    let (mut left, mut right) = (noise(), noise());
    let started = std::time::Instant::now();
    for (left, right) in left.chunks_mut(512).zip(right.chunks_mut(512)) {
        machine.process(&Settings::default(), &mut [left, right]);
    }
    let elapsed = started.elapsed().as_secs_f64();
    println!(
        "\nProcessor: {:.1} % of one core for a stereo track",
        elapsed / 10.0 * 100.0
    );

    println!("\nHiss with no input (dBFS RMS)");
    for hiss in [0.1, 0.5, 1.0] {
        let settings = Settings { hiss, ..clean };
        let output = tone(&settings, sample_rate, 1_000.0, 0.0);
        let rms = (output.iter().map(|&x| (x as f64).powi(2)).sum::<f64>() / output.len() as f64).sqrt();
        println!("{:>7.0} % {:>8.1}", hiss * 100.0, db(rms));
    }
}
