# Lupit Phase Expander

A real-time, zero-latency dual-stage phase-inversion expander for voice, faithfully modeling the
Lupit Ableton Live Envelope Follower → inverted Utility chain in a single Rust VST3 + CLAP plugin.

![Lupit Phase Expander](assets/ui-preview.png)

## How it works

Each stage runs a dry mic pass-through in parallel with a phase-inverted copy whose gain is driven
inversely by a fast-attack Envelope Follower (`0.5 ms` rise / `50 ms` fall) through Ableton Live 11's
calibrated Utility Gain taper (`u^3.6`, `0% = -inf dB`, `50% = 0.0 dB`):

```text
y[n] = x[n] + (-1 · x[n] · G_inv[n]) = x[n] · (1 - G_inv[n])
```

- **At or below the stage's noise-floor knob**: the inverted Utility reaches `0.0 dB` (`G_inv = 1.0`),
  giving full phase cancellation in silence gaps.
- **Above the noise-floor knob**: the inverted copy glides smoothly over Ableton's `28 dB` window down
  to `-inf dB` (`G_inv = 0.0`), leaving active speech 100% dry and transparent.
- **Two series stages**: Stage 1 knocks out the room's noise floor; Stage 2 cleans up any residual
  word tails right behind it. Because everything runs sample-by-sample in the time domain, there is
  no FFT, no lookahead, and **0 samples latency**.

## Controls

The studio-dark, Ableton-inspired interface keeps performance down to the **two knobs** you actually
touch when dialing in Lupit's rack:

- **`STAGE 1` (`NOISE FLOOR`, `-72.0 .. 0.0 dB`, default `-40.0 dB`)** — set slightly above your
  mic's noise floor on the `IN` meter. Adjustable via the rotary knob, the cyan triangle beside the
  `IN` meter, or the cyan ring on the transfer curve.
- **`STAGE 2` (`FINE CLEANUP`, `-72.0 .. 0.0 dB`, default `-50.0 dB`)** — set slightly above any
  residual noise or word tail left after Stage 1. Adjustable via the rotary knob, the amber triangle
  beside the `IN` meter, or the amber ring on the transfer curve.
- **Center display**:
  - **Transfer Curve (`LOG`)** — log-warped I/O plot showing both individual stage curves, the
    combined curve, vertical noise-floor guides, and the live amber operating point.
  - **Activity History (`ENV`)** — toggleable scrolling trace of `IN`, `OUT`, and top-down `GR`
    against both dashed noise-floor lines.
  - **Meters** — stereo `IN` (`-72..0 dB`), top-down `GR` (`0..-60 dB` with Stage 1 / Stage 2 split
    marker), and stereo `OUT`.
- **Right rail**:
  - **`LINK`** — stereo-linked detection (one shared cancellation gain across L/R).
  - **`HPF 90 Hz`** — 2nd-order Butterworth high-pass on the detector sidechain only (frequency
    `20..250 Hz` exposed to the host; audio path remains wideband).
  - **`OUT TRIM`** — bipolar output trim (`-12.0 .. +12.0 dB`).
- **Gestures**: drag vertically on knobs, hold `Shift` for fine adjustment, double-click or
  `Cmd`/`Ctrl`-click to reset, hover + arrow keys to step.

## Why Rust + `nice-plug`

The original prototype was a JUCE 7 build (preserved in git history prior to v2). Moving to
[`nice-plug`](https://codeberg.org/RustAudio/nice-plug) (ISC) + `nice-plug-egui` + `egui` replaced
CMake/FetchContent, OS font drift, and GPL/commercial licensing with a single `cargo` build,
MIT/ISC licensing, embedded `FantasqueSansM Nerd Font Mono` (`assets/`, OFL), and native VST3 + CLAP
bundles.

## Build & Install

```sh
cargo clippy --all-targets --features preview -- -D warnings
cargo test --release --all-targets
cargo run --release --example measure
cargo nice-plug bundle lupit-phase-expander --release
```

This produces:

```text
target/bundled/lupit-phase-expander.vst3
target/bundled/lupit-phase-expander.clap
```

Install by copying them into `~/.vst3` and `~/.clap` (Linux),
`~/Library/Audio/Plug-Ins/{VST3,CLAP}` (macOS), or `%COMMONPROGRAMFILES%\VST3` and
`%LOCALAPPDATA%\Programs\Common\CLAP` (Windows).

To render the UI off-screen without a DAW:

```sh
cargo run --example preview --features preview
# writes target/ui-preview.png and target/ui-preview-activity.png at 2x
```

## Verification

```text
cargo clippy --all-targets --features preview -- -D warnings
  clean   library, examples and tests compile with zero warnings

cargo test --release --all-targets
  dsp     10 passed  curve monotonicity & full cancellation, unity passthrough, fast 0.5 ms rise,
                     stereo link, unlinked channels/meters, 96 kHz prepare, HPF, silence
  ui       9 passed  layout containment & non-overlap, stage & output knob drag, curve handle drag,
                     meter triangle drag, LINK/HPF toggles, activity history toggle, shift fine &
                     double-click reset, arrow keys, dynamic HPF Hz label
  tokens   2 passed  WCAG 4.5:1 text contrast on window, dimmed-green legibility
  lib      4 passed  face ranges vs parameters, defaults, preview host, bypass pass-through

cargo run --release --example measure
  latency 0 samples · -120.00 dB cancellation below floor · unity +0.000 dB
  stereo link Δ 7.45e-9 · curve continuity worst step 0.000285 · noise finite, peak 0.199

cargo run --release --example host_probe -- target/bundled/lupit-phase-expander.clap
  descriptor com.lupitaudio.phaseexpander · silence all-zero · tone +0.000 dB
  expansion -180.00 dB on a -60 dBFS tone · finite · vst3 GetPluginFactory=true
```

`host_probe` is a minimal CLAP host that `dlopen`s the built `.clap`, activates at 48 kHz, runs
real audio blocks through `process`, and verifies the sibling `.vst3` exports `GetPluginFactory`.

## Files

| Path | What it is |
| :--- | :--- |
| [`src/dsp.rs`](src/dsp.rs) | 2-stage Ableton phase-inversion engine, detector HPF, static curve, 10 unit tests |
| [`src/params.rs`](src/params.rs) | 7 exposed host parameters (`s1_thresh`, `s2_thresh`, `out_gain`, `sc_hpf`, `sc_hpf_on`, `stereo_link`, `bypass`) |
| [`src/editor.rs`](src/editor.rs) | studio-dark Ableton-layout UI, transfer curve, activity history, plugin host adapter |
| [`src/tokens.rs`](src/tokens.rs) | palette, type scale, embedded fonts, WCAG contrast tests |
| [`tests/ui.rs`](tests/ui.rs) | headless geometry and pointer interaction tests |
| [`examples/measure.rs`](examples/measure.rs) | 6 measured DSP checks (non-zero exit on failure) |
| [`examples/host_probe.rs`](examples/host_probe.rs) | minimal CLAP host + VST3 factory probe |
| [`examples/preview.rs`](examples/preview.rs) | off-screen `egui_kittest` + wgpu preview renderer |
