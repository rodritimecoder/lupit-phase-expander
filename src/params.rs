//! Exposed parameters — pure 2-knob Lupit Phase Expander.
//!
//! Each stage exposes its single noise-floor threshold (`s1_thresh`, `s2_thresh`), mirroring
//! the two Ableton Envelope Follower → inverted Utility stages without redundant floor/ratio
//! controls.

use crate::dsp::DspParams;
use nice_plug::prelude::*;
use std::sync::Arc;

fn db_text(v: f32) -> String {
    format!("{v:+.1} dB")
}

fn hz_text(v: f32) -> String {
    format!("{v:.0} Hz")
}

#[derive(Params)]
pub struct LupitParams {
    #[id = "s1_thresh"]
    pub s1_thresh: FloatParam,

    #[id = "s2_thresh"]
    pub s2_thresh: FloatParam,

    #[id = "out_gain"]
    pub out_gain: FloatParam,

    #[id = "sc_hpf"]
    pub sc_hpf: FloatParam,
    #[id = "sc_hpf_on"]
    pub sc_hpf_on: BoolParam,
    #[id = "stereo_link"]
    pub stereo_link: BoolParam,

    #[id = "bypass"]
    pub bypass: BoolParam,
}

impl LupitParams {
    pub fn snapshot(&self) -> DspParams {
        DspParams {
            sc_hpf_on: self.sc_hpf_on.value(),
            sc_hpf_hz: self.sc_hpf.value(),
            stereo_link: self.stereo_link.value(),
            stage1_db: self.s1_thresh.value(),
            stage2_db: self.s2_thresh.value(),
            output_db: self.out_gain.value(),
        }
    }
}

fn db_param(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_unit(" dB")
        .with_value_to_string(Arc::new(db_text))
        .with_string_to_value(Arc::new(|s| {
            s.trim().trim_end_matches("dB").trim().parse::<f32>().ok()
        }))
}

impl Default for LupitParams {
    fn default() -> Self {
        Self {
            s1_thresh: db_param("Stage 1 Floor", -40.0, -72.0, 0.0),
            s2_thresh: db_param("Stage 2 Floor", -50.0, -72.0, 0.0),
            out_gain: db_param("Output Trim", 0.0, -12.0, 12.0),

            sc_hpf: FloatParam::new(
                "Detector HPF",
                90.0,
                FloatRange::Skewed {
                    min: 20.0,
                    max: 250.0,
                    factor: 0.46,
                },
            )
            .with_step_size(1.0)
            .with_unit(" Hz")
            .with_value_to_string(Arc::new(hz_text)),

            sc_hpf_on: BoolParam::new("Detector HPF On", true),
            stereo_link: BoolParam::new("Stereo Link", true),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
