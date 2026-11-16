# Lupit Phase Expander

A real-time, zero-latency dual-stage downward expander for voice, built from the Lupit
phase-inversion method. Rust, `nice-plug`, VST3 + CLAP.

Ten seconds of the idea: mirror the input, attenuate the mirror with an envelope follower, sum it
back. Silence cancels; speech passes. Because it is a plain gain in the time domain there is no FFT,
no lookahead, and no latency to report to the host.

```
y[n] = x[n] + (-1 · x[n] · G_inv[n]) = x[n] · (1 - G_inv[n]) = x[n] · G_net[n]
```

## Why this is Rust and not JUCE 7

The first version of this plugin was a JUCE 7.0.12 build (kept in [`legacy-juce/`](legacy-juce)).
The DSP was already framework-free C++; what JUCE contributed was a `FetchContent` clone, a CMake
graph, a GUI toolkit whose widgets fought the design brief, and GPL-or-pay licensing. Moving to
[`nice-plug`](https://codeberg.org/RustAudio/nice-plug) (ISC) replaced all four:

| | JUCE 7 build | this build |
| :--- | :--- | :--- |
| Build system | CMake + FetchContent clone of JUCE at configure time | `cargo build` |
| Formats | VST3, Standalone | VST3, CLAP |
| GUI | JUCE Components, OS-resolved fonts | `egui`, fonts embedded in the binary |
| Licence | GPLv3 or a paid JUCE tier | MIT plugin, ISC framework |
| DSP | `LupitDspCore.h` | [`src/dsp.rs`](src/dsp.rs), same algorithm |

The editor is the same stack already proven locally in [Pairfield](../binaural-monitor):
`nice-plug 0.4.2` + `nice-plug-egui 0.6.0` + `egui 0.37`.

### What changed in the port

1. **The knee was fixed.** The C++ knee polynomial was mirrored, so inside a 4 dB knee it produced
   up to **+1 dB of upward expansion** and then a **4 dB step** at the lower knee edge. The Rust
   curve joins the linear branch with matching slope on both edges; `knee_is_continuous_and_non_positive`
   and `measure` both fail if it regresses.
2. **Stage 2 has its own detector filters.** The C++ reused the stage-1 high-pass instances for
   stage 2, so the second detector ran through a filter whose state already contained the stage-1
   input. Now `hpf1` and `hpf2` are separate.
3. **Parameters are smoothed** over 20 ms, and coefficients refresh every 32 samples, so dragging a
   floor cannot step the gain audibly.
4. **State does not migrate.** A JUCE session restores its own XML into the old binary; this
   version starts from defaults. Parameter *IDs* are unchanged (`s1_floor`, …), but a v2 project
   should be saved fresh. The VST3 class ID is also new, so hosts list it as a separate plugin.
5. **Defaults follow the specification**, not the prototype: stage 1 threshold/floor `-32/-14 dB`,
   stage 2 `-42/-10 dB`, detector HPF `90 Hz`, stereo link on.

## The design brief

The editor applies the `glitch-console` design pack
(`~/src/my-agent-skills/multimodal/design-pack/looks/glitch-console`). Every colour, type size,
spacing step, radius and frame duration in [`src/tokens.rs`](src/tokens.rs) is sampled from that
pack's `tokens.css`; `cargo test` re-measures its contrast pairs and fails on drift.

The pack's load-bearing rule is that **a terminal has six primitives and no seventh**, and none of
them is a slider. So there are no rotary knobs here:

| Pack primitive | Where it is used |
| :--- | :--- |
| `.win` `--paper` | cream titlebar with three square dots and an ink `2-STAGE` chip |
| `.rule` | window border, card outlines, dashed hero divider, footer rule |
| `.bar` | the two floor ladders (20 cells), the three trim ladders (12), both GR meters (14) |
| `.chip` | `LINK` and `HPF 90` toggles in the footer |
| `.line` | the signal-flow column (`in x[n] → s1 coarse → s2 trim → out y[n]`) |
| `.sprite` | not used — this plugin has no agents to animate |

Type is `FantasqueSansM Nerd Font Mono`, embedded at build time (regular + bold under
`assets/`, OFL). Motion is 30 fps `request_repaint_after(33 ms)`; nothing eases.

Coral is stage 1, blue is stage 2 — the pack's conductor/frontend accents, one worker per stage.
Meters read mint → yellow → pink as reduction deepens. The pack's trap (`coral` on `paper` is
2.63:1) is covered by `coral_on_paper_is_rejected`.

## Controls

- **Two hero ladders**: `STAGE 1 FLOOR` (−40…−3 dB) and `STAGE 2 FLOOR` (−30…−2 dB). Drag, or
  click the ladder; shift-drag trims finely; double-click or Cmd-click resets; arrow keys step when
  hovered.
- **One strip each**: `THRESH 1`, `THRESH 2`, `OUTPUT TRIM`.
- **Two meters**: per-stage gain reduction, 0…30 dB.
- **Two chips**: `LINK` (stereo-linked detection) and `HPF 90` (detector high-pass, 90 Hz).
- Ratio, attack, release and the HPF frequency are exposed to the host and appear in its generic
  editor, but stay off the face: they are tuning, not performance.

## Build

```sh
cargo clippy --all-targets -- -D warnings  # library, examples and tests, no warnings
cargo test --release                     # DSP + layout + interaction + contrast gates
cargo run --release --example measure    # 6 measured claims, exits non-zero on failure
cargo nice-plug bundle lupit-phase-expander --release
```

produces:

```
target/bundled/lupit-phase-expander.vst3
target/bundled/lupit-phase-expander.clap
```

Install by copying those into `~/.vst3` and `~/.clap` (Linux), `~/Library/Audio/Plug-Ins/{VST3,CLAP}`
(macOS), or `%COMMONPROGRAMFILES%\VST3` and `%LOCALAPPDATA%\Programs\Common\CLAP` (Windows).

To look at the UI without a DAW:

```sh
cargo run --example preview --features preview   # writes target/ui-preview.png at 2x
```

## Verified, not asserted

```
cargo clippy --all-targets -- -D warnings
  clean   library, examples and tests compile with no warnings
cargo test --release
  dsp        9 passed   knee continuity, floor clamp, unity passthrough, link, unlinked meters,
                        96 kHz prepare, HPF, silence
  ui         8 passed   layout containment/overlap, floor drag, strip click, chip toggle
  tokens     3 passed   8 measured contrast pairs, coral-on-paper trap, glyph legibility
  lib        4 passed   face ranges vs parameters, defaults, preview host, bypass pass-through
cargo run --release --example measure
  latency 0 samples · floors sum to -24.0/-30.0/-42.0 dB · unity -0.000 dB
  link Δ 0.00e0 · knee worst step 0.010 dB · noise finite, peak 0.200
cargo run --example host_probe -- target/bundled/lupit-phase-expander.clap
  descriptor com.lupitaudio.phaseexpander · silence all-zero · tone -0.000 dB
  expansion -24.000 dB on a -60 dBFS tone · finite · vst3 GetPluginFactory=true
```

`host_probe` is a minimal CLAP host: it `dlopen`s the shipped bundle, calls the factory, activates
at 48 kHz and pushes real buffers through `process`. It exits non-zero if silence stops being
silent, a loud tone is altered by more than 0.05 dB, a -60 dBFS tone is not pulled down by the
default floors (about -24 dB), or a sample is not finite. It also `dlopen`s the sibling `.vst3`
shared library and fails if `GetPluginFactory` is missing; pass `--vst3 <bundle-or-.so>` to point it
somewhere else, and note that a missing sibling is reported as `skipped`, not as a failure, so a
lone `.clap` probe still passes.

The preview PNG at `target/ui-preview.png` is rendered by the same `draw()` the plugin calls,
through `egui_kittest` + wgpu off-screen.

## Files

| Path | What it is |
| :--- | :--- |
| `src/dsp.rs` | expander engine, high-pass, transfer curve, 9 invariants |
| `src/params.rs` | 15 host parameters, IDs matching the JUCE build |
| `src/editor.rs` | layout, interaction, painting, plugin host adapter |
| `src/tokens.rs` | the design pack as constants, fonts, contrast maths |
| `tests/ui.rs` | headless geometry + pointer tests |
| `examples/measure.rs` | measured behaviour, non-zero exit on failure |
| `examples/preview.rs` | off-screen render to PNG |
| `legacy-juce/` | the JUCE 7 implementation this replaces, unmodified |
