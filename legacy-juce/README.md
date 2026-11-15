# legacy-juce

The JUCE 7.0.12 implementation of the Lupit Phase Expander, kept verbatim so the DSP port can be
diffed against it. It is not built by CI and is not maintained.

- `LupitDspCore.h` — the original engine. `src/dsp.rs` is a line-by-line port, with two fixes
  documented in the top-level README: the knee polynomial and the shared stage-2 sidechain filter.
- `PluginProcessor.*`, `PluginEditor.*` — the JUCE wrapper and the five-knob editor.
- `CMakeLists.txt`, `Containerfile`, `test_dsp.cpp` — the old build and its standalone check.

To build it anyway, follow the instructions in git history at tag/commit `0bec981`, or:

```sh
cd legacy-juce && cmake -B build -DCMAKE_BUILD_TYPE=Release && cmake --build build -j"$(nproc)"
```
