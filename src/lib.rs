//! Lupit Phase Expander — a zero-latency dual-stage phase-inversion downward expander.
//!
//! The signal path is a straight time-domain line: detector high-pass, envelope, gain reduction,
//! twice. No FFT, no lookahead, no latency compensation.

pub mod dsp;
pub mod editor;
mod params;
pub mod tokens;

use dsp::LupitDsp;
use editor::{LupitEditor, HEIGHT, WIDTH};
use nice_plug::editor::dpi::{LogicalSize, Size};
use nice_plug::prelude::*;
use nice_plug_egui::{
    create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, RepaintNotifier,
};
use params::LupitParams;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Parameter chunk. Coefficients refresh every 32 samples, so a knob drag steps by at most
/// 1/75 of its sweep on a 48 kHz host.
const CHUNK: usize = 32;

/// Written on the audio thread, read by the editor. No locks.
pub struct Meters {
    pub gr1: AtomicF32,
    pub gr2: AtomicF32,
    pub in_db: AtomicF32,
}

impl Default for Meters {
    fn default() -> Self {
        Self {
            gr1: AtomicF32::new(0.0),
            gr2: AtomicF32::new(0.0),
            in_db: AtomicF32::new(0.0),
        }
    }
}

pub struct LupitPhaseExpander {
    params: Arc<LupitParams>,
    dsp: LupitDsp,
    egui_state: Arc<EguiEditorState>,
    meters: Arc<Meters>,
    /// True while the previous block ran bypassed. The first block out of bypass flushes the
    /// engine so no detector filter or envelope from before the switch survives.
    was_bypassed: bool,
}

impl Default for LupitPhaseExpander {
    fn default() -> Self {
        Self {
            params: Arc::new(LupitParams::default()),
            dsp: LupitDsp::new(48_000.0),
            egui_state: EguiEditorState::from_size(
                Size::Logical(LogicalSize::new(WIDTH as f64, HEIGHT as f64)),
                1.0,
            ),
            meters: Arc::new(Meters::default()),
            was_bypassed: false,
        }
    }
}

impl Plugin for LupitPhaseExpander {
    const NAME: &'static str = "Lupit Phase Expander";
    const VENDOR: &'static str = "Lupit Audio";
    const URL: &'static str = "https://github.com/rodritimecoder/lupit-phase-expander";
    const EMAIL: &'static str = "hello@lupitaudio.com";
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

    type Editor = EguiEditor<LupitEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        let settings = EguiNiceSettings::new().with_tile(Self::NAME);
        create_egui_editor(
            self.egui_state.clone(),
            RepaintNotifier::new(),
            settings,
            LupitEditor::new(self.params.clone(), self.meters.clone()),
        )
    }

    fn activate(
        &mut self,
        _layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl ActivateContext<Self>,
    ) -> bool {
        self.dsp.prepare(buffer_config.sample_rate);
        true
    }

    fn reset(&mut self) {
        self.dsp.reset();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let channels: &mut [&mut [f32]] = buffer.as_slice();
        self.process_channels(channels);
        ProcessStatus::Normal
    }
}

impl LupitPhaseExpander {
    /// The audio-thread body, split out of [`Plugin::process`] so it can be driven by tests
    /// without a host. `channels` holds one or two equal-length buffers; only the first two are
    /// processed.
    fn process_channels(&mut self, channels: &mut [&mut [f32]]) {
        let frames = channels.first().map_or(0, |buffer| buffer.len());
        if frames == 0 {
            return;
        }

        if self.params.bypass.value() {
            // Parameters keep moving while the engine is out of circuit, so switching bypass off
            // does not jump the floor, threshold or trim. Everything the engine holds is flushed
            // on the same schedule; bypassed audio is left exactly as the host delivered it.
            self.advance_smoothers(frames);
            self.dsp.reset();
            self.meters.gr1.store(0.0, Ordering::Relaxed);
            self.meters.gr2.store(0.0, Ordering::Relaxed);
            self.meters.in_db.store(0.0, Ordering::Relaxed);
            self.was_bypassed = true;
            return;
        }

        if self.was_bypassed {
            self.was_bypassed = false;
            self.dsp.reset();
        }

        let mut floor1 = [0.0f32; CHUNK];
        let mut floor2 = [0.0f32; CHUNK];
        let mut thresh1 = [0.0f32; CHUNK];
        let mut thresh2 = [0.0f32; CHUNK];
        let mut output = [0.0f32; CHUNK];

        let mut pos = 0;

        while pos < frames {
            let len = CHUNK.min(frames - pos);

            self.params
                .s1_floor
                .smoothed
                .next_block(&mut floor1[..len], len);
            self.params
                .s2_floor
                .smoothed
                .next_block(&mut floor2[..len], len);
            self.params
                .s1_thresh
                .smoothed
                .next_block(&mut thresh1[..len], len);
            self.params
                .s2_thresh
                .smoothed
                .next_block(&mut thresh2[..len], len);
            self.params
                .out_gain
                .smoothed
                .next_block(&mut output[..len], len);

            let mut p = self.params.snapshot();
            p.stage1.floor_db = floor1[0];
            p.stage1.threshold_db = thresh1[0];
            p.stage2.floor_db = floor2[0];
            p.stage2.threshold_db = thresh2[0];
            p.output_db = output[0];

            if channels.len() >= 2 {
                let (head, tail) = channels.split_at_mut(1);
                let mut chunk = [&mut head[0][pos..pos + len], &mut tail[0][pos..pos + len]];
                self.dsp.process(&mut chunk, &p);
            } else {
                let mut chunk = [&mut channels[0][pos..pos + len]];
                self.dsp.process(&mut chunk, &p);
            }

            pos += len;
        }

        self.meters
            .gr1
            .store(self.dsp.stage1_gr_db(), Ordering::Relaxed);
        self.meters
            .gr2
            .store(self.dsp.stage2_gr_db(), Ordering::Relaxed);
        self.meters
            .in_db
            .store(self.dsp.input_db(), Ordering::Relaxed);
    }

    /// Walks every smoothed parameter to its current value without touching audio.
    fn advance_smoothers(&mut self, frames: usize) {
        let mut scratch = [0.0f32; CHUNK];
        let smoothers = [
            &self.params.s1_floor.smoothed,
            &self.params.s2_floor.smoothed,
            &self.params.s1_thresh.smoothed,
            &self.params.s2_thresh.smoothed,
            &self.params.out_gain.smoothed,
        ];

        let mut pos = 0;
        while pos < frames {
            let len = CHUNK.min(frames - pos);
            for smoother in smoothers {
                smoother.next_block(&mut scratch[..len], len);
            }
            pos += len;
        }
    }
}

impl Vst3Plugin for LupitPhaseExpander {
    const VST3_CLASS_ID: [u8; 16] = *b"LupitPhaseExp2__";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Tools];
}

impl ClapPlugin for LupitPhaseExpander {
    const CLAP_ID: &'static str = "com.lupitaudio.phaseexpander";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Zero-latency dual-stage phase-inversion downward expander for voice");
    const CLAP_MANUAL_URL: Option<&'static str> = Some(Self::URL);
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Stereo,
        ClapFeature::Mono,
        ClapFeature::Utility,
    ];
}

nice_export_vst3!(LupitPhaseExpander);
nice_export_clap!(LupitPhaseExpander);

#[cfg(test)]
mod tests {
    use super::LupitPhaseExpander;
    use crate::dsp::DspParams;
    use crate::editor::{ParamId, PreviewHost, UiHost};
    use crate::params::LupitParams;
    use nice_plug::params::InternalParamMut;
    use nice_plug::prelude::{FloatRange, Param};
    use std::sync::atomic::Ordering;

    fn linear_range(param: &nice_plug::prelude::FloatParam) -> (f32, f32) {
        match param.range() {
            FloatRange::Linear { min, max } => (min, max),
            other => panic!("expected a linear range, got {other:?}"),
        }
    }

    /// The face duplicates each range so a mock host works without a plugin instance. If the
    /// real parameter moves, this fails instead of the ladder silently lying.
    #[test]
    fn face_ranges_match_the_parameters() {
        let params = LupitParams::default();
        let pairs = [
            (ParamId::S1Floor, &params.s1_floor),
            (ParamId::S2Floor, &params.s2_floor),
            (ParamId::S1Thresh, &params.s1_thresh),
            (ParamId::S2Thresh, &params.s2_thresh),
            (ParamId::OutGain, &params.out_gain),
        ];
        for (id, param) in pairs {
            let (min, max) = linear_range(param);
            assert_eq!(
                (id.range().0, id.range().1),
                (min, max),
                "{id:?} range drifted from the parameter"
            );
            assert!(
                (param.default_plain_value() - id.default_plain()).abs() < 1e-4,
                "{id:?} default drifted from the parameter"
            );
        }
    }

    #[test]
    fn snapshot_defaults_match_the_specification() {
        let p = LupitParams::default().snapshot();
        let d = DspParams::default();
        assert_eq!(p.stage1.floor_db, d.stage1.floor_db);
        assert_eq!(p.stage2.floor_db, d.stage2.floor_db);
        assert_eq!(p.stage1.threshold_db, d.stage1.threshold_db);
        assert_eq!(p.stage2.threshold_db, d.stage2.threshold_db);
        assert_eq!(p.sc_hpf_hz, d.sc_hpf_hz);
        assert!(p.stereo_link);
    }

    #[test]
    fn preview_host_round_trips_normalized_values() {
        let mut host = PreviewHost::default();
        host.set_normalized(ParamId::S1Floor, 0.5);
        assert!((host.normalized(ParamId::S1Floor) - 0.5).abs() < 1e-6);
        assert_eq!(host.text(ParamId::S1Floor), "-21.5 dB");
        host.toggle(ParamId::Link);
        assert!(!host.on(ParamId::Link));
        host.reset(ParamId::Link);
        assert!(host.on(ParamId::Link));
    }

    fn set_bypass(plugin: &LupitPhaseExpander, bypassed: bool) {
        unsafe { plugin.params.bypass._internal_set_plain_value(bypassed) };
    }

    /// What the wrapper does on activation: reset the engine and point every smoother at its
    /// parameter's current value. Without it the smoothers still read their `0.0` default target.
    fn activate(plugin: &mut LupitPhaseExpander) {
        plugin.dsp.prepare(48_000.0);
        for param in [
            &plugin.params.s1_floor,
            &plugin.params.s2_floor,
            &plugin.params.s1_thresh,
            &plugin.params.s2_thresh,
            &plugin.params.out_gain,
        ] {
            unsafe { param._internal_update_smoother(48_000.0, true) };
        }
    }

    /// Bypass is a pass-through, not a mute: audio must come out bit-identical, the meters must
    /// read zero, the smoothers must keep walking, and switching it off must leave no stale
    /// detector or envelope state behind.
    #[test]
    fn bypass_passes_audio_and_flushes_the_engine() {
        let quiet = 1.0e-4f32;
        let mut plugin = LupitPhaseExpander::default();
        activate(&mut plugin);

        // Warm the engine so there is state for the transition to throw away.
        let mut left = [quiet; 512];
        let mut right = [quiet; 512];
        plugin.process_channels(&mut [&mut left[..], &mut right[..]]);
        assert!(
            plugin.meters.gr1.load(Ordering::Relaxed) < -1.0,
            "a quiet block should be expanded before bypass"
        );
        assert!(!plugin.was_bypassed);

        set_bypass(&plugin, true);

        let mut left = [0.5f32; 512];
        let mut right = [-0.25f32; 512];
        let (dry_left, dry_right) = (left, right);
        plugin.process_channels(&mut [&mut left[..], &mut right[..]]);
        assert_eq!(left, dry_left, "bypass must not touch the left channel");
        assert_eq!(right, dry_right, "bypass must not touch the right channel");
        assert_eq!(plugin.meters.gr1.load(Ordering::Relaxed), 0.0);
        assert_eq!(plugin.meters.gr2.load(Ordering::Relaxed), 0.0);
        assert!(plugin.was_bypassed, "the bypass latch should be set");
        assert_eq!(
            plugin.dsp.stage1_gr_db(),
            0.0,
            "entering bypass must flush the engine"
        );
        assert_eq!(plugin.dsp.stage2_gr_db(), 0.0);

        // A parameter moved while bypassed has to reach its target before audio returns.
        unsafe {
            plugin.params.s1_floor._internal_set_plain_value(-30.0);
            plugin
                .params
                .s1_floor
                ._internal_update_smoother(48_000.0, false);
        }
        let mut left = [0.0f32; 2_048];
        let mut right = [0.0f32; 2_048];
        plugin.process_channels(&mut [&mut left[..], &mut right[..]]);
        assert!(
            !plugin.params.s1_floor.smoothed.is_smoothing(),
            "the floor smoother should have finished moving during bypass"
        );
        assert!(
            (plugin.params.s1_floor.smoothed.previous_value() + 30.0).abs() < 1e-3,
            "the floor smoother settled at {} dB, expected -30 dB",
            plugin.params.s1_floor.smoothed.previous_value()
        );

        set_bypass(&plugin, false);

        let mut left = [quiet; 512];
        let mut right = [quiet; 512];
        plugin.process_channels(&mut [&mut left[..], &mut right[..]]);
        assert!(!plugin.was_bypassed, "leaving bypass must clear the latch");
        assert!(
            left[0] / quiet > 0.85,
            "unbypassing must start from a reset engine, first sample gain {:.3}",
            left[0] / quiet
        );
        assert!(
            plugin.meters.gr1.load(Ordering::Relaxed) < -1.0,
            "the engine should expand again after bypass"
        );
    }
}
