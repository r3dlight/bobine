<img src="docs/logo.svg" alt="Bobine" width="230">

# Bobine

*English · [Français](README.fr.md)*

A **tape machine** for Linux, as a CLAP and VST3 plugin: the saturation and gentle compression of
the tape, the low-end bump of the playback head, softened highs, wow and flutter, hiss. It is meant
for the master bus, a group or a single track, when a mix sounds too clean and needs the warmth of
a 1970s or 1980s studio recorder.

![The Bobine interface](docs/bobine.png)

## Project status

Bobine is new. What has been verified so far:

- By the automated tests and by measurement (`examples/measure.rs`): level and distortion against
  the input level, frequency response at each speed, hiss level, wow and flutter depth, alignment of
  the dry signal, behaviour at 44.1, 48, 96 and 192 kHz, extreme settings.
- By hand: the interface, in the standalone binary.
- In Bitwig Studio on Linux (CLAP): the plugin loads, on several tracks at once.
- **Still being tuned by ear.** The voicing (how much of each effect the controls give) started from
  figures published for studio machines. The first listening found the presets inaudible on quiet
  tracks: the input is now set from the measured level of the track, the presets drive the tape
  harder and the Warmth control was added. The Glue control came after. None of this has been
  listened to yet.
- **Three later fixes change the sound, and have not been listened to either.** The tables of the
  voicing were left alone, but:
  - with Wow above 0 %, the highs are no longer dulled: the previous reading of the wow and flutter
    delay lost 1.4 dB at 15 kHz and 3.3 dB at 20 kHz on average (at 48 kHz), and the loss fluttered.
    The default setting (Wow at 15 %) is therefore a little brighter at the very top;
  - Glue no longer listens below 100 Hz, so it holds a bass-heavy mix down less than before: more
    level reaches the tape, which saturates more on the lows;
  - with Mix between 0 and 100 % and Wow above 0 %, the dry signal now wanders in pitch with the
    processed one. Nothing combs, but the dry part is no longer the input sample for sample: a null
    test against the untouched track does not cancel any more (it still does at 0 %).
- **The valve limiter is the latest addition, and has hardly been listened to.** A first listening
  on a master bus in Bitwig Studio found it decent; its three presets are not tuned by ear, and
  the Iron control, added since, has not been listened to. The rest was checked by computation: its band and its distortion are within the figures of the Fairchild 670
  instruction manual, its static curves are within 1.2 dB (root mean square) of those of that
  manual, and its release times are those of the circuit. It was not compared with a real unit.
  It was measured beside a commercial emulation of the same unit, with the same signals: the two
  limiting curves at the highest threshold are within 0.5 dB of each other. To make room for it,
  the latency went from 144 to 192 samples at 48 kHz, whichever limiter is chosen.

## What it does

The signal follows the path of a real machine:

1. **Input** sets how hard the tape is driven. **Glue** then compresses that level gently, the
   same way on both channels: a ratio of 3:1 at most, a soft knee, a 3 ms attack that lets the very
   start of a hit through, and a release that depends on the programme (a lone hit is let go in a
   tenth of a second, a dense passage is held for about a second, so the level does not pump). It
   does not listen below 100 Hz, so a bass note or a kick drum does not pull the mix down. This
   stage is a design choice, not something that happens on the oxide.
   Instead of this gentle compression, **Limiter** puts in a valve limiter of the late 50s, the one
   vocals and drums went through before the tape in the studios of the 60s: see
   [The valve limiter](#the-valve-limiter).
2. The record equalisation lifts the highs before the tape, so that they saturate first. This is
   what softens cymbals and sibilance when a tape is pushed.
3. **The tape.** A biased tape follows the smooth saturation curve of its oxide, and part of its
   magnetisation lags behind (hysteresis, after the Jiles-Atherton model). The result is mostly
   third harmonic, a little second, and a compression that sets in gradually. This stage runs at
   176.4 kHz or more, so that the harmonics do not fold back into the audio band.
4. The playback equalisation undoes step 2.
5. **The playback amplifier** (Warmth) fills the low mids, softens the top and, by shifting the
   working point of the tape, adds even harmonics. On a voice or a guitar this is what is heard
   first: the head bump sits too low to touch them.
6. **The playback head** rolls off the extreme highs, raises a bump in the lows and lets the lowest
   octave fade. All three move with the tape speed.
7. **Hiss**, different on each channel.
8. **Wow and flutter**, the same on both channels, as they share the transport.

Figures for the reference tape ("Classic") at 15 ips with Warmth and Glue at 0 %, measured with `examples/measure.rs`:

| Level on the tape | Gain | Third harmonic |
|---|---|---|
| 0 VU (−18 dBFS) | 0.0 dB | 0.8 % |
| +6 VU | −0.1 dB | 1.7 % |
| +9 VU | −0.4 dB | 2.7 % |
| +12 VU | −0.9 dB | 4.5 % |
| +18 VU | −3.4 dB | 10.8 % |

### The valve limiter

Positions 1 to 6 of **Limiter** follow the circuit of the Fairchild 670 as P. Raffensperger
describes it in "Toward a Wave Digital Filter Model of the Fairchild 670 Limiter" (DAFx-12, 2012):
the valve, the transformers (turns, inductances, capacitances), the control amplifier and the six
time-constant networks come from that paper. The turns ratios agree with those of the replacement
transformers sold for the unit (1+1:9+9 in, 9+9:1+1 out, 1:17+17 to the control amplifier), whose
published figures give the resistance of the windings and the level each core takes (+24 dBu at
50 Hz in, +30 dBu out, on silicon steel). The code was written for Bobine; nothing is taken from another plugin.

- **The input transformer** steps the line up to the grids. Its leakage inductance and the
  capacitance of its secondary set the top of the band, its magnetising inductance the bottom.
  Its core takes its magnetising current through the 600 Ω of the line: what the iron does to
  that current is missing on the grids, so the lower the note, the more it is coloured.
- **The valves.** Two symmetrical halves of variable-mu triodes (6386), whose gain falls as their
  grid is biased more negative. The plate current follows the formula the paper fits to the data
  sheet of the valve.
- **The output transformer** reflects the 600 Ω line onto the plates. The plate voltages therefore
  swing with the signal, against the current: this local feedback sets the gain of the stage and
  most of its distortion. It is solved at every sample together with the valves (Newton's method),
  at 176.4 kHz or more. Its magnetising inductance shunts the lows, the more so as the valves are
  held back (their plate resistance rises): under deep limiting, the bottom lightens by half a
  decibel at 20 Hz. Its core is solved with the valves, in the same equation.
- **The iron of both transformers.** A core does two things to the current it takes. It saturates:
  past a certain flux the current shoots up. And it has hysteresis: part of the current goes with
  the direction the flux moves in, and turns round over a short stretch when that direction
  changes, which draws the loop of the iron, with its smaller loops inside. This is the
  irreversible part of the Jiles-Atherton model, written with the flux as what is given. It does
  not depend on the speed, so its effect follows the flux, which is the voltage divided by the
  frequency: a third harmonic of 0.3 % at 30 Hz and 0.1 % at 50 Hz at 0 VU, nothing measurable
  from the iron at 1 kHz; ten decibels less in, ten less of it against the tone; 0.9 % at 30 Hz at
  +18 dBm, and a few percent at 50 Hz past the level the input core is given for. Small signals
  also find the cores a little stiffer than large ones, as with real steel. These figures are
  those of the limiter alone; **Iron** takes the cores for smaller ones, to hear more of it.
- **The control amplifier** listens to the *output* through its own transformer (the loudest
  channel, and holds both alike): a stage that ignores what is under its threshold, a gain, a
  rectifier that charges a capacitor through a small resistance (the attack, 0.2 to 0.4 ms), which
  empties into a large one (the release). There is no fixed ratio: the curve bends more and more,
  up to true limiting.
- **The six positions** are the six networks of the paper. The release times published for the
  original unit: 0.3 s, 0.8 s, 2 s, 5 s; on 5, 2 s after a peak and up to 10 s if the level stays
  high; on 6, 0.3 s after a peak and up to 25 s. Measured on the model, to come back two thirds of
  the way: 0.13 s, 0.36 s, 1.05 s, 2.1 s; on 5, from 0.5 s (after 50 ms of signal) to 3.1 s (after
  10 s); on 6, from 0.11 s to 7.9 s.

What this gives, measured on the model alone:

| | Model | Manual of the unit |
|---|---|---|
| Band | −0.2 dB at 40 Hz, −0.7 dB at 15 kHz (−0.6 dB at 20 Hz, −2.2 dB at 20 kHz) | 40 Hz to 15 kHz within ±1 dB |
| Third harmonic at 1 kHz, no limiting | 0.02 % at 0 VU, 0.5 % at +18 dBm | less than 1 % up to +18 dBm |
| Third harmonic at 30 Hz, no limiting | 0.3 % at 0 VU, 0.9 % at +18 dBm | |
| Third harmonic at 1 kHz, held 9 dB down | 0.3 % | |
| Even harmonics | none | |
| Limiting curves | within 1.2 dB (root mean square, 3.0 dB at worst) of the three curves of the manual, read by eye off a figure of the paper | |

**Glue is its threshold.** Under the threshold the limiter has a gain of one: no gain is made up,
**Output** does that. Reduction measured on a steady sine at 1 kHz:

| Glue | 0 VU | +4 VU | +8 VU | +12 VU |
|---|---|---|---|---|
| 25 % | 0.0 dB | 0.2 dB | 1.5 dB | 4.3 dB |
| 50 % | 0.1 dB | 1.0 dB | 3.5 dB | 6.7 dB |
| 75 % | 0.3 dB | 2.0 dB | 4.9 dB | 8.0 dB |
| 100 % | 0.7 dB | 2.8 dB | 5.9 dB | 8.8 dB |

At 100 %, the limiting sets in a decibel under 0 VU and holds the output around +3 VU.

Three things do not come from the circuit and are choices of mine:

- the gain of the control amplifier, eight times that of the paper, which brings the curves of the
  manual as close as they come;
- the position of the inner threshold trimmer ("DC threshold"), which the manual leaves to whoever
  lines the unit up; the knob also follows the square root of Glue, without which its lower half
  would do next to nothing;
- the iron itself: the kind of each core (a nickel alloy in, with a narrow loop; silicon steel
  out, as in the replacement part, with a wider one), the width of the loops and how sharply the
  cores saturate. They are set from what such irons do, for want of a measurement on the
  original; only the flux at which each saturates comes from published figures.

Not modelled: the capacitor between the cathodes, taken as a perfect bypass (with the values of
the paper the lows would fall by 3 dB at 40 Hz, where the manual gives 1 dB); the top of the band
of the output transformer; the power supply; the mismatch between the two halves, hence any even harmonic; the
lateral/vertical mode. Unlike the soft glue, this limiter hears the whole spectrum: a kick drum
pulls the whole mix down, as on the original. At 0 %, the valves and their transformers are out of
the circuit.

**The tape stays behind it.** The valve limiter alone is clean (0.02 % at 1 kHz at 0 VU); the tape that
follows is not (0.8 % at 0 VU, plus its head bump, Warmth, the wow and the hiss). To hear mostly
the limiter, set Warmth, Lows, Wow and Hiss to 0 %, the tape to Modern at 30 ips, and keep the
needles under 0 VU.

## Controls

| Control | Effect |
|---|---|
| **Input** | Level sent to the tape, −12 to +24 dB. The meters show it: around 0 VU for a light colour, +3 and above to saturate. The lamp of a meter lights up when the peaks reach 16 dB above 0 VU (−2 dBFS on the tape): off at the working level, on when the tape is pushed hard. **If the needles stay to the left, the tape does almost nothing**: raise Input, or click **Auto**. |
| **Gain link** | Takes off the output what the input adds, so that the saturation can be set without changing the volume. On by default. |
| **Speed** | 7.5 ips: bump at 28 Hz, soft highs (−4 dB at 15 kHz), more hiss and wow. 15 ips: bump at 55 Hz, highs almost flat. 30 ips: bump at 110 Hz, open highs, lighter deep lows (−4 dB at 30 Hz). |
| **Tape** | Modern: 3 dB more headroom, less hiss. Classic: the reference. Vintage: 3 dB less headroom, more second harmonic, more hiss, softer highs. |
| **Limiter** | What holds the level when Glue is turned up. Soft: the light compression described above. 1 to 6: the valve limiter, on one of the six positions of its release time switch, recalled beside the title. It can be switched while playing. |
| **Glue** | With the soft limiter: compression of the level sent to the tape, from none to 3:1, with the gain made up (2 dB at 100 %). With the valve limiter: its threshold, with no gain made up. Either way it does more as Input goes up. The bar under the knob shows the reduction (full at 12 dB), and holds the deepest for a moment with its figure. |
| **Iron** | The iron of the transformers of the valve limiter. ×1 (the mark): the real cores. Above, cores that many times smaller, up to ×8: they saturate sooner and their hysteresis weighs more, so the bottom thickens, then gets dirty. Below, less and less of them, down to ×0: no iron at all. It only acts under about 100 Hz, and the tape behind distorts as much on its own: on a mix with bass and kick drum, ×1 moves the sound by less than a hundredth (42 dB under it), ×8 by about four hundredths (28 dB under). Does nothing with the limiter on Soft. |
| **Warmth** | Colour of the electronics. At 100 %: +3.8 dB around 200 Hz (a wide bell, still +2 dB at 80 and 400 Hz), −3.7 dB above 5 kHz, and about 2.5 % of second harmonic at +6 VU. At 0 % only the tape is left. |
| **Lows** | Height of the head bump, up to 3.5 dB. |
| **Highs** | Playback equalisation above 6 kHz, ±6 dB. |
| **Wow** | Wow and flutter. At 100 % the speed wanders by about 0.3 %; 15 % is a machine in good order. |
| **Hiss** | From about −96 dBFS to −56 dBFS. At 0 % it is switched off. |
| **Mix** | Share of the processed signal. The dry signal is delayed by as much and, once blended in, follows the same wow and flutter, so nothing combs. At 0 % it comes out untouched; when Mix leaves 0 % or comes back to it, the dry signal takes a third of a second to fall in step, so that the change makes no click. |
| **Output** | Output level, −24 to +12 dB. The meter under the knob shows the peak level of each channel from −48 to 0 dBFS and holds the highest for a moment; its red light stays on once the output has gone over 0 dBFS, until it is clicked. |

Drag a knob up or down to turn it; hold Shift for a fine setting; double-click for the default
value; the mouse wheel moves step by step. Every control can be automated by the host.

### Presets

The menu at the top offers ready-made settings, and the arrows beside it step through them. A
preset leaves **Output** and **Gain link** alone, and puts **Iron** back on ×1.

How hard the tape is driven depends on how loud the track is, so a preset does not carry a fixed
input gain. The plugin measures the level of what is played, before the input gain, and a preset
sets **Input** so that the loud passages reach the level given in its "Tape level" column. **Play
a loud passage for a few seconds before choosing a preset**; with nothing measured yet, the figure
is used as a gain in decibels, which is only right for a track around 0 VU (−18 dBFS). The **Auto**
button under the Input knob does the same adjustment again at any time (towards 0 VU when the
controls are on no preset). The menu keeps showing the name of the preset when Input moves, and
shows "Custom" as soon as another control does.

| Preset | Speed | Tape | Tape level | Glue | Warmth | Lows | Highs | Wow | Hiss | Mix |
|---|---|---|---|---|---|---|---|---|---|---|
| Default | 15 | Classic | 0 VU | 20 % | 30 % | 50 % | 0 % | 15 % | 10 % | 100 % |
| Master: light glue | 15 | Classic | +2 VU | 45 % | 25 % | 40 % | 0 % | 10 % | 0 % | 100 % |
| Master: clean, 30 ips | 30 | Modern | 0 VU | 10 % | 10 % | 30 % | +10 % | 5 % | 0 % | 100 % |
| 1970s warmth | 15 | Vintage | +6 VU | 40 % | 70 % | 75 % | −35 % | 25 % | 20 % | 100 % |
| 1980s polish | 30 | Classic | +4 VU | 35 % | 35 % | 45 % | +15 % | 8 % | 5 % | 100 % |
| Soft acoustic | 15 | Classic | +4 VU | 30 % | 55 % | 35 % | −20 % | 12 % | 8 % | 100 % |
| Velvet vocal | 15 | Classic | +6 VU | 30 % | 80 % | 20 % | −40 % | 8 % | 0 % | 100 % |
| Pushed drums | 30 | Classic | +10 VU | 55 % | 30 % | 60 % | 0 % | 5 % | 0 % | 100 % |
| Round bass | 15 | Vintage | +7 VU | 45 % | 60 % | 80 % | −30 % | 5 % | 0 % | 100 % |
| Parallel saturation | 15 | Vintage | +14 VU | 70 % | 50 % | 50 % | 0 % | 10 % | 0 % | 40 % |
| Lo-fi, 7.5 ips | 7.5 | Vintage | +8 VU | 40 % | 60 % | 70 % | −40 % | 60 % | 45 % | 100 % |
| Worn tape | 7.5 | Vintage | +4 VU | 30 % | 50 % | 50 % | −60 % | 85 % | 30 % | 100 % |
| Valves: vocal | 15 | Classic | +4 VU | 75 %, valves 2 | 50 % | 30 % | −10 % | 8 % | 0 % | 100 % |
| Valves: squashed drums | 30 | Classic | +8 VU | 100 %, valves 1 | 30 % | 50 % | 0 % | 5 % | 0 % | 100 % |
| Valves: master | 15 | Classic | +2 VU | 60 %, valves 5 | 25 % | 40 % | 0 % | 10 % | 0 % | 100 % |

The presets are in `src/presets.rs` and their names in `src/i18n.rs`. Like the rest of the voicing,
they were set from figures and have not been tuned by ear yet.

## Limits

- **Latency.** The plugin reports 184 samples at 44.1 kHz, 192 at 48 kHz (4 ms), which the host
  compensates, and which does not change with the controls. It is not meant for monitoring while recording.
- **Sample rate.** The tape and the valve limiter run four times faster than the host up to 48 kHz,
  twice up to 96 kHz, and at the host rate above.
- **Processor use.** The valve limiter triples that of the plugin (from 4 % to 13.5 % of a core
  in stereo at 48 kHz on the development machine): its valves and the cores of its transformers
  are solved at every oversampled sample.
- **No model of a particular tape machine.** Bobine reproduces what tape machines have in common,
  with orders of magnitude taken from studio recorders. It does not claim to match any of them. The
  valve limiter follows one particular circuit, but was compared with no unit: it is not a
  certified copy.
- **Sample peaks.** The lamps of the VU meters, the output meter and its clip light read the
  highest sample, not the true peak between the samples, which can be a little higher.
- No crosstalk between channels, no print-through, no noise reduction.

## Compatibility

Bobine is a CLAP and VST3 plugin for mono and stereo tracks. **Only Linux x86-64 has been built**,
and the only host tried is Bitwig Studio, with the CLAP plugin (see the project status above); the
VST3 plugin has not been loaded in any host. X11 or XWayland is required, and OpenGL. The continuous
integration also builds the plugin for Windows x86-64 (see Development); nobody has run that build
in a host. macOS is not built.

## Installation from source

Requirements: [Rust](https://rustup.rs) 1.88 or later, and the development packages below (Debian,
Ubuntu, Pop!_OS names).

```sh
sudo apt install build-essential pkg-config \
    libx11-dev libx11-xcb-dev libxcursor-dev libxcb1-dev libxcb-icccm4-dev libxcb-dri2-0-dev \
    libxkbcommon-dev libgl-dev libasound2-dev libjack-jackd2-dev
```

```sh
cargo xtask bundle bobine --release
cp packaging/install.sh target/bundled/ && target/bundled/install.sh        # CLAP, into ~/.clap
# or: target/bundled/install.sh vst3                                        # VST3, into ~/.vst3
```

Install only one of the two formats, or the host will list the plugin twice, then rescan the
plugins.

## Development

```sh
cargo test --lib                              # the tests
cargo run --release --example measure 48000   # response, distortion, noise and processor use
cargo run --release --example render -- take.wav 3 [input dB] [out.wav] [iron]   # a preset on a recording
BOBINE_DEMO=1 cargo run --release --bin bobine-standalone -- --backend dummy   # the interface alone
```

The sound is in `src/machine.rs` (the signal path and the voicing tables), `src/tape.rs` (the
magnetisation), `src/glue.rs` and `src/valve.rs` (the two limiters), `src/oversample.rs`, `src/flutter.rs` and `src/filters.rs`. None of them depends on
the plugin framework. `src/lib.rs` declares the parameters and `src/editor.rs` draws the interface.

### Continuous integration

`.github/workflows/ci.yml` runs on every push and pull request. On Linux x86-64 it checks the
formatting and the lints, runs the tests, bundles the plugins, validates the CLAP build with
clap-validator and uploads an archive with both plugins, the installation script, the licence and
the READMEs. On Windows x86-64 it runs the tests, bundles, validates and uploads a zip archive, which holds
`install.bat`: double-clicking it copies the CLAP plugin to `%LOCALAPPDATA%\Programs\Common\CLAP`,
the folder of the current user, without administrator rights (`install.bat vst3` for the VST3
plugin, `install.bat uninstall` to remove both). **Nobody has run the Windows build in a host, and
that script has never been run on a Windows machine.** Pushing a tag such as `v0.1.0`, which must match the version in
`Cargo.toml`, also publishes a release with these archives and their checksums. The Linux build
decides: if Windows fails, the release goes out without its archive. macOS is not built.

## To do

- Listen in Bitwig Studio on real mixes and adjust the voicing.
- Tune the valve limiter and its three presets by ear, and listen to the Iron control.
- Try the VST3 plugin and the Windows build in a host.
- Plugin URL and a first tagged release.

## Licence

GPL-3.0-or-later, see [LICENSE](LICENSE).
