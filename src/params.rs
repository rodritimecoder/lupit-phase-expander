//! Exposed parameters. IDs, ranges and defaults follow the VST3 specification and the JUCE
//! prototype, so a host that recorded automation for `s1_floor` still finds a parameter by that
//! name (the state blob itself is not compatible, see the README).

use crate::dsp::{DspParams, StageParams};
use nice_plug::prelude::*;
use std::sync::Arc;

fn db_text(v: f32) -> String {
    format!("{v:+.1} dB")
}

fn ms_text(v: f32) -> String {
    if v < 10.0 {
        format!("{v:.2} ms")
    } else {
        format!("{v:.0} ms")
    }
}

fn hz_text(v: f32) -> String {
    format!("{v:.0} Hz")
}

fn ratio_text(v: f32) -> String {
    format!("{v:.1}:1")
}

#[derive(Params)]
pub struct LupitParams {
    #[id = "s1_thresh"]
    pub s1_thresh: FloatParam,
    #[id = "s1_floor"]
    pub s1_floor: FloatParam,
    #[id = "s1_ratio"]
    pub s1_ratio: FloatParam,
    #[id = "s1_attack"]
    pub s1_attack: FloatParam,
    #[id = "s1_release"]
    pub s1_release: FloatParam,

    #[id = "s2_thresh"]
    pub s2_thresh: FloatParam,
    #[id = "s2_floor"]
    pub s2_floor: FloatParam,
    #[id = "s2_ratio"]
    pub s2_ratio: FloatParam,
    #[id = "s2_attack"]
    pub s2_attack: FloatParam,
    #[id = "s2_release"]
    pub s2_release: FloatParam,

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
            stage1: StageParams {
                threshold_db: self.s1_thresh.value(),
                floor_db: self.s1_floor.value(),
                ratio: self.s1_ratio.value(),
                attack_ms: self.s1_attack.value(),
                release_ms: self.s1_release.value(),
                knee_db: 4.0,
            },
            stage2: StageParams {
                threshold_db: self.s2_thresh.value(),
                floor_db: self.s2_floor.value(),
                ratio: self.s2_ratio.value(),
                attack_ms: self.s2_attack.value(),
                release_ms: self.s2_release.value(),
                knee_db: 6.0,
            },
            output_db: self.out_gain.value(),
        }
    }
}

fn db_param(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_smoother(SmoothingStyle::Linear(20.0))
        .with_step_size(0.1)
        .with_unit(" dB")
        .with_value_to_string(Arc::new(|v| db_text(v)))
        .with_string_to_value(Arc::new(|s| {
            s.trim().trim_end_matches("dB").trim().parse::<f32>().ok()
        }))
}

fn ms_param(name: &str, default: f32, min: f32, max: f32, skew: f32) -> FloatParam {
    FloatParam::new(
        name,
        default,
        FloatRange::Skewed {
            min,
            max,
            factor: skew,
        },
    )
    .with_step_size(0.01)
    .with_unit(" ms")
    .with_value_to_string(Arc::new(|v| ms_text(v)))
    .with_string_to_value(Arc::new(|s| {
        s.trim().trim_end_matches("ms").trim().parse::<f32>().ok()
    }))
}

impl Default for LupitParams {
    fn default() -> Self {
        Self {
            s1_thresh: db_param("Stage 1 Threshold", -32.0, -60.0, 0.0),
            s1_floor: db_param("Stage 1 Floor", -14.0, -40.0, -3.0),
            s1_ratio: FloatParam::new(
                "Stage 1 Ratio",
                3.0,
                FloatRange::Linear { min: 1.2, max: 8.0 },
            )
            .with_step_size(0.1)
            .with_unit(":1")
            .with_value_to_string(Arc::new(|v| ratio_text(v))),
            s1_attack: ms_param("Stage 1 Attack", 1.5, 0.1, 30.0, 0.24),
            s1_release: ms_param("Stage 1 Release", 80.0, 10.0, 500.0, 0.33),

            s2_thresh: db_param("Stage 2 Threshold", -42.0, -60.0, 0.0),
            s2_floor: db_param("Stage 2 Floor", -10.0, -30.0, -2.0),
            s2_ratio: FloatParam::new(
                "Stage 2 Ratio",
                2.0,
                FloatRange::Linear { min: 1.1, max: 4.0 },
            )
            .with_step_size(0.1)
            .with_unit(":1")
            .with_value_to_string(Arc::new(|v| ratio_text(v))),
            s2_attack: ms_param("Stage 2 Attack", 4.0, 0.5, 50.0, 0.29),
            s2_release: ms_param("Stage 2 Release", 160.0, 20.0, 800.0, 0.35),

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
            .with_value_to_string(Arc::new(|v| hz_text(v))),

            sc_hpf_on: BoolParam::new("Detector HPF On", true),
            stereo_link: BoolParam::new("Stereo Link", true),
            bypass: BoolParam::new("Bypass", false),
        }
    }
}
