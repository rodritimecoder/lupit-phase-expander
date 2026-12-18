//! Dual-stage phase-inversion expander.
//!
//! Ported from `legacy-juce/LupitDspCore.h`. The signal path is deliberately wideband: the
//! detector is high-passed, the audio is not. Two identical expanders run in series, each one
//! computing an anti-phase cancellation coefficient and applying it as a plain gain:
//!
//! ```text
//! y[n] = x[n] + (-1 * x[n] * G_inv[n]) = x[n] * (1 - G_inv[n]) = x[n] * G_net[n]
//! ```
//!
//! Everything here is allocation-free and per-sample.

/// Anything at or below this is treated as silence.
pub const SILENCE_DB: f32 = -120.0;

#[inline]
pub fn db_to_gain(db: f32) -> f32 {
    (db * std::f32::consts::LN_10 * 0.05).exp()
}

#[inline]
pub fn gain_to_db(gain: f32) -> f32 {
    if gain > 1.0e-6 {
        20.0 * gain.log10()
    } else {
        SILENCE_DB
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageParams {
    pub threshold_db: f32,
    pub floor_db: f32,
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub knee_db: f32,
}

impl Default for StageParams {
    fn default() -> Self {
        Self {
            threshold_db: -32.0,
            floor_db: -14.0,
            ratio: 3.0,
            attack_ms: 1.5,
            release_ms: 80.0,
            knee_db: 4.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DspParams {
    pub sc_hpf_on: bool,
    pub sc_hpf_hz: f32,
    pub stereo_link: bool,
    pub stage1: StageParams,
    pub stage2: StageParams,
    pub output_db: f32,
}

impl Default for DspParams {
    fn default() -> Self {
        Self {
            sc_hpf_on: true,
            sc_hpf_hz: 90.0,
            stereo_link: true,
            stage1: StageParams::default(),
            stage2: StageParams {
                threshold_db: -42.0,
                floor_db: -10.0,
                ratio: 2.0,
                attack_ms: 4.0,
                release_ms: 160.0,
                knee_db: 6.0,
            },
            output_db: 0.0,
        }
    }
}

/// Static transfer curve: gain reduction in dB for a detector level in dB.
///
/// `0` above the knee, a quadratic join inside the knee, and `ratio - 1` dB per dB below it,
/// clamped at `floor_db`.
pub fn target_gr_db(p: &StageParams, detector_db: f32) -> f32 {
    let slope = p.ratio.max(1.0) - 1.0;
    let knee = p.knee_db.max(0.0);
    let half = knee * 0.5;

    if knee <= 0.0 || detector_db >= p.threshold_db + half {
        if detector_db >= p.threshold_db {
            return 0.0;
        }
        return (detector_db - p.threshold_db)
            .mul_add(slope, 0.0)
            .max(p.floor_db);
    }

    if detector_db <= p.threshold_db - half {
        return (detector_db - p.threshold_db)
            .mul_add(slope, 0.0)
            .max(p.floor_db);
    }

    // x runs 0..knee from the bottom edge of the knee to the top edge. At x = 0 the curve
    // must equal the linear branch, at x = knee it must reach 0 with the same slope.
    let x = detector_db - p.threshold_db + half;
    let gr = slope * (x * x - knee * knee) / (2.0 * knee);
    gr.max(p.floor_db)
}

/// One expander stage: peak detector with separate attack/release, then a smoothed gain.
pub struct Stage {
    params: StageParams,
    att_coeff: f32,
    rel_coeff: f32,
    smooth_coeff: f32,
    env_db: f32,
    gain: f32,
}

impl Stage {
    /// Gain changes are smoothed over 0.5 ms. Raw peak tracking would modulate vowels at the
    /// fundamental rate and buzz.
    const GAIN_SMOOTH_MS: f32 = 0.5;

    pub fn new(sample_rate: f32) -> Self {
        let mut stage = Self {
            params: StageParams::default(),
            att_coeff: 0.0,
            rel_coeff: 0.0,
            smooth_coeff: 0.0,
            env_db: SILENCE_DB,
            gain: 1.0,
        };
        stage.set_sample_rate(sample_rate);
        stage
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.att_coeff = Self::coeff(sample_rate, self.params.attack_ms);
        self.rel_coeff = Self::coeff(sample_rate, self.params.release_ms);
        self.smooth_coeff = Self::coeff(sample_rate, Self::GAIN_SMOOTH_MS);
    }

    #[inline]
    fn coeff(sample_rate: f32, ms: f32) -> f32 {
        (-1.0 / (sample_rate * (ms * 0.001).max(1.0e-4))).exp()
    }

    pub fn set_params(&mut self, params: StageParams, sample_rate: f32) {
        self.params = params;
        self.set_sample_rate(sample_rate);
    }

    pub fn reset(&mut self) {
        self.env_db = SILENCE_DB;
        self.gain = 1.0;
    }

    /// Feeds one detector sample and returns the linear gain for this sample.
    #[inline]
    pub fn process(&mut self, detector: f32) -> f32 {
        let sample_db = gain_to_db(detector.abs());
        let coeff = if sample_db > self.env_db {
            self.att_coeff
        } else {
            self.rel_coeff
        };
        self.env_db = coeff * self.env_db + (1.0 - coeff) * sample_db;

        let target = db_to_gain(target_gr_db(&self.params, self.env_db));
        self.gain = self.smooth_coeff * self.gain + (1.0 - self.smooth_coeff) * target;
        self.gain
    }

    pub fn gain(&self) -> f32 {
        self.gain
    }
}

/// 2nd-order Butterworth high-pass, direct form II transposed. Detector sidechain only.
#[derive(Clone, Copy)]
pub struct Highpass {
    cutoff_hz: f32,
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    s1: f32,
    s2: f32,
}

impl Highpass {
    pub fn new(sample_rate: f32, cutoff_hz: f32) -> Self {
        let mut hpf = Self {
            cutoff_hz: 0.0,
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            s1: 0.0,
            s2: 0.0,
        };
        hpf.set_cutoff(sample_rate, cutoff_hz);
        hpf
    }

    pub fn set_cutoff(&mut self, sample_rate: f32, cutoff_hz: f32) {
        let hz = cutoff_hz.clamp(10.0, 0.45 * sample_rate);
        if (hz - self.cutoff_hz).abs() < 0.01 {
            return;
        }
        self.cutoff_hz = hz;

        let omega = std::f32::consts::TAU * (hz / sample_rate);
        let sn = omega.sin();
        let cs = omega.cos();
        let alpha = sn * std::f32::consts::FRAC_1_SQRT_2;

        let a0 = 1.0 + alpha;
        let inv = 1.0 / a0;
        self.b0 = ((1.0 + cs) * 0.5) * inv;
        self.b1 = -(1.0 + cs) * inv;
        self.b2 = ((1.0 + cs) * 0.5) * inv;
        self.a1 = (-2.0 * cs) * inv;
        self.a2 = (1.0 - alpha) * inv;
    }

    pub fn reset(&mut self) {
        self.s1 = 0.0;
        self.s2 = 0.0;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0.mul_add(x, self.s1);
        self.s1 = self.b1.mul_add(x, self.s2) - self.a1 * y;
        self.s2 = self.b2 * x - self.a2 * y;
        y
    }
}

#[inline]
fn detector(hpf: &mut Highpass, sample: f32, on: bool) -> f32 {
    if on {
        hpf.process(sample).abs()
    } else {
        sample.abs()
    }
}

pub struct LupitDsp {
    sample_rate: f32,
    params: DspParams,
    hpf1: [Highpass; 2],
    hpf2: [Highpass; 2],
    stages1: [Stage; 2],
    stages2: [Stage; 2],
    out_gain: f32,
    meter1_db: f32,
    meter2_db: f32,
    input_db: f32,
}

impl LupitDsp {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            params: DspParams::default(),
            hpf1: [
                Highpass::new(sample_rate, DspParams::default().sc_hpf_hz),
                Highpass::new(sample_rate, DspParams::default().sc_hpf_hz),
            ],
            hpf2: [
                Highpass::new(sample_rate, DspParams::default().sc_hpf_hz),
                Highpass::new(sample_rate, DspParams::default().sc_hpf_hz),
            ],
            stages1: [Stage::new(sample_rate), Stage::new(sample_rate)],
            stages2: [Stage::new(sample_rate), Stage::new(sample_rate)],
            out_gain: 1.0,
            meter1_db: 0.0,
            meter2_db: 0.0,
            input_db: 0.0,
        }
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        for hpf in self.hpf1.iter_mut().chain(self.hpf2.iter_mut()) {
            hpf.cutoff_hz = 0.0;
            hpf.set_cutoff(sample_rate, self.params.sc_hpf_hz);
        }
        for stage in self.stages1.iter_mut().chain(self.stages2.iter_mut()) {
            stage.set_sample_rate(sample_rate);
        }
        self.reset();
    }

    pub fn reset(&mut self) {
        for hpf in self.hpf1.iter_mut().chain(self.hpf2.iter_mut()) {
            hpf.reset();
        }
        for stage in self.stages1.iter_mut().chain(self.stages2.iter_mut()) {
            stage.reset();
        }
        self.meter1_db = 0.0;
        self.meter2_db = 0.0;
        self.input_db = 0.0;
    }

    pub fn set_params(&mut self, params: &DspParams) {
        self.params = *params;
        for hpf in self.hpf1.iter_mut().chain(self.hpf2.iter_mut()) {
            hpf.set_cutoff(self.sample_rate, params.sc_hpf_hz);
        }
        for stage in self.stages1.iter_mut() {
            stage.set_params(params.stage1, self.sample_rate);
        }
        for stage in self.stages2.iter_mut() {
            stage.set_params(params.stage2, self.sample_rate);
        }
        self.out_gain = db_to_gain(params.output_db);
    }

    pub fn stage1_gr_db(&self) -> f32 {
        self.meter1_db
    }

    pub fn stage2_gr_db(&self) -> f32 {
        self.meter2_db
    }

    /// Peak input level of the last processed block, in dBFS.
    pub fn input_db(&self) -> f32 {
        self.input_db
    }

    /// Processes one block. `channels` holds one or two equal-length buffers.
    pub fn process(&mut self, channels: &mut [&mut [f32]], params: &DspParams) {
        if channels.is_empty() {
            return;
        }
        self.set_params(params);

        let frames = channels[0].len();
        if frames == 0 {
            return;
        }

        let p = self.params;
        let (left_slot, rest) = channels.split_at_mut(1);
        let left: &mut [f32] = &mut *left_slot[0];
        let right: Option<&mut [f32]> = rest
            .first_mut()
            .filter(|buf| buf.len() >= frames)
            .map(|buf| &mut **buf);

        let mut min1 = 1.0f32;
        let mut min2 = 1.0f32;
        let mut peak = 0.0f32;

        match right {
            Some(right) => {
                for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                    let mut in_l = *l;
                    let mut in_r = *r;
                    peak = peak.max(in_l.abs()).max(in_r.abs());

                    let (g1l, g1r) = self.detect1(in_l, in_r, &p);
                    in_l *= g1l;
                    in_r *= g1r;

                    let (g2l, g2r) = self.detect2(in_l, in_r, &p);
                    in_l *= g2l;
                    in_r *= g2r;

                    *l = in_l * self.out_gain;
                    *r = in_r * self.out_gain;

                    min1 = min1.min(g1l.min(g1r));
                    min2 = min2.min(g2l.min(g2r));
                }
            }
            None => {
                for m in left.iter_mut() {
                    let mut sample = *m;
                    peak = peak.max(sample.abs());

                    let g1 = self.detect1(sample, sample, &p).0;
                    sample *= g1;

                    let g2 = self.detect2(sample, sample, &p).0;
                    sample *= g2;

                    *m = sample * self.out_gain;

                    min1 = min1.min(g1);
                    min2 = min2.min(g2);
                }
            }
        }

        self.meter1_db = gain_to_db(min1);
        self.meter2_db = gain_to_db(min2);
        self.input_db = gain_to_db(peak);
    }

    #[inline]
    fn detect1(&mut self, l: f32, r: f32, p: &DspParams) -> (f32, f32) {
        let det_l = detector(&mut self.hpf1[0], l, p.sc_hpf_on);
        let det_r = detector(&mut self.hpf1[1], r, p.sc_hpf_on);
        track(&mut self.stages1, det_l, det_r, p.stereo_link)
    }

    #[inline]
    fn detect2(&mut self, l: f32, r: f32, p: &DspParams) -> (f32, f32) {
        let det_l = detector(&mut self.hpf2[0], l, p.sc_hpf_on);
        let det_r = detector(&mut self.hpf2[1], r, p.sc_hpf_on);
        track(&mut self.stages2, det_l, det_r, p.stereo_link)
    }
}

#[inline]
fn track(stages: &mut [Stage; 2], det_l: f32, det_r: f32, link: bool) -> (f32, f32) {
    if link {
        let peak = det_l.max(det_r);
        let gain = stages[0].process(peak);
        (gain, gain)
    } else {
        (stages[0].process(det_l), stages[1].process(det_r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(params: &StageParams, detector: f32, sample_rate: f32) -> f32 {
        let mut stage = Stage::new(sample_rate);
        stage.set_params(*params, sample_rate);
        let mut gain = 1.0;
        for _ in 0..(sample_rate as usize / 4) {
            gain = stage.process(detector);
        }
        gain
    }

    #[test]
    fn knee_is_continuous_and_non_positive() {
        let p = StageParams {
            threshold_db: -30.0,
            floor_db: -40.0,
            ratio: 3.0,
            attack_ms: 1.0,
            release_ms: 50.0,
            knee_db: 4.0,
        };
        let half = p.knee_db * 0.5;
        let slope = p.ratio - 1.0;

        let above = target_gr_db(&p, p.threshold_db + half + 1e-3);
        let below = target_gr_db(&p, p.threshold_db - half);
        assert!(above.abs() < 1e-4, "above knee must be 0, got {above}");
        assert!(
            (below - (-half * slope)).abs() < 1e-3,
            "below knee must equal the linear branch, got {below}"
        );

        // Both knee edges must join without a step. This is the bug the C++ prototype had:
        // its knee polynomial was mirrored, so it produced up to +1 dB of *upward* expansion
        // inside the knee and a 4 dB step at the lower edge.
        let step = 0.01;
        let mut previous = target_gr_db(&p, -60.0);
        let mut db = -60.0;
        while db < 0.0 {
            db += step;
            let gr = target_gr_db(&p, db);
            let allowed = slope * step + 1e-4;
            assert!(
                (gr - previous).abs() <= allowed,
                "step at {db} dB: {previous} -> {gr} (allowed {allowed})"
            );
            previous = gr;
        }

        let mut previous = f32::NEG_INFINITY;
        for step in 0..=1200 {
            let db = -60.0 + step as f32 * 0.05;
            let gr = target_gr_db(&p, db);
            assert!(
                gr <= 1e-6,
                "gain reduction must never be positive at {db} dB: {gr}"
            );
            assert!(
                gr >= p.floor_db - 1e-6,
                "gain reduction must clamp at the floor: {gr}"
            );
            assert!(
                gr >= previous - 1e-6,
                "curve must rise monotonically towards 0 dB at {db} dB: {previous} -> {gr}"
            );
            previous = gr;
        }
    }

    #[test]
    fn floor_clamps_steady_state_gain() {
        for floor in [-40.0, -18.0, -6.0, -3.0] {
            let p = StageParams {
                threshold_db: -20.0,
                floor_db: floor,
                ratio: 4.0,
                attack_ms: 1.0,
                release_ms: 10.0,
                knee_db: 0.0,
            };
            let gain = settle(&p, 1.0e-5, 48_000.0);
            let db = gain_to_db(gain);
            assert!(
                (db - floor).abs() < 0.6,
                "floor {floor} dB produced {db} dB of attenuation"
            );
        }
    }

    #[test]
    fn loud_signal_passes_through_unity() {
        let p = StageParams {
            threshold_db: -30.0,
            floor_db: -14.0,
            ratio: 3.0,
            attack_ms: 1.0,
            release_ms: 50.0,
            knee_db: 4.0,
        };
        let gain = settle(&p, 0.5, 48_000.0);
        assert!((gain_to_db(gain)).abs() < 0.01, "gain {gain}");
    }

    #[test]
    fn stereo_link_applies_one_gain_to_both_channels() {
        let mut dsp = LupitDsp::new(48_000.0);
        let params = DspParams {
            stereo_link: true,
            ..Default::default()
        };

        let loud = 0.25f32;
        let quiet = 1.0e-4f32;
        let mut left = [loud; 480];
        let mut right = [quiet; 480];

        let mut channels = [&mut left[..], &mut right[..]];
        dsp.process(&mut channels, &params);

        for i in 0..480 {
            let gain_l = left[i] / loud;
            let gain_r = right[i] / quiet;
            assert!(
                (gain_l - gain_r).abs() < 1e-4,
                "linked channels got different gains at {i}: {gain_l} vs {gain_r}"
            );
        }
    }

    #[test]
    fn unlinked_channels_are_attenuated_independently() {
        let mut linked = LupitDsp::new(48_000.0);
        let mut unlinked = LupitDsp::new(48_000.0);
        let on = DspParams {
            stereo_link: true,
            ..Default::default()
        };
        let off = DspParams {
            stereo_link: false,
            ..Default::default()
        };

        let loud = 0.25f32;
        let quiet = 1.0e-4f32;
        let mut left_l = [loud; 480];
        let mut right_l = [quiet; 480];
        let mut left_u = [loud; 480];
        let mut right_u = [quiet; 480];

        let mut channels = [&mut left_l[..], &mut right_l[..]];
        linked.process(&mut channels, &on);
        let mut channels = [&mut left_u[..], &mut right_u[..]];
        unlinked.process(&mut channels, &off);

        let quiet_gain_linked = right_l[479] / quiet;
        let quiet_gain_unlinked = right_u[479] / quiet;
        assert!(
            quiet_gain_linked - quiet_gain_unlinked > 0.1,
            "the quiet channel should be opened by the linked detector: {quiet_gain_linked} vs {quiet_gain_unlinked}"
        );
        assert!(left_u[479] > 0.0);
    }

    #[test]
    fn silence_stays_silent() {
        let mut dsp = LupitDsp::new(44_100.0);
        let mut left = [0.0f32; 1024];
        let mut right = [0.0f32; 1024];
        let mut channels = [&mut left[..], &mut right[..]];
        dsp.process(&mut channels, &DspParams::default());
        assert!(left.iter().all(|x| *x == 0.0));
        assert!(right.iter().all(|x| *x == 0.0));
    }

    #[test]
    fn highpass_rejects_dc_and_keeps_audio() {
        let mut hpf = Highpass::new(48_000.0, 90.0);
        let mut last = 0.0;
        for _ in 0..48_000 {
            last = hpf.process(1.0);
        }
        assert!(last.abs() < 1e-3, "DC leaked through: {last}");

        let mut hpf = Highpass::new(48_000.0, 90.0);
        let mut peak: f32 = 0.0;
        for n in 0..48_000 {
            let x = (std::f32::consts::TAU * 1000.0 * n as f32 / 48_000.0).sin();
            peak = peak.max(hpf.process(x).abs());
        }
        assert!(peak > 0.95, "1 kHz was attenuated to {peak}");
    }

    /// A 1 kHz tone, `start` samples into an endless wave so consecutive passes stay continuous.
    fn tone(amplitude: f32, start: usize, len: usize, fs: f32) -> Vec<f32> {
        (0..len)
            .map(|i| {
                // 1 kHz is well above the 90 Hz detector high-pass, so the level survives.
                let phase = std::f32::consts::TAU * 1_000.0 * (start + i) as f32 / fs;
                amplitude * phase.sin()
            })
            .collect()
    }

    /// Unlinked detection gives each channel its own gain. The meters must report the worst of the
    /// two, otherwise a loud left channel masks a quiet, fully expanded right one.
    #[test]
    fn unlinked_right_channel_drives_the_meters() {
        let params = DspParams {
            stereo_link: false,
            ..Default::default()
        };
        let fs = 48_000.0f32;
        let loud = 0.5f32;
        let quiet = 1.0e-4f32;
        let len = 4_800;

        let mut dsp = LupitDsp::new(fs);
        let mut meters = (0.0f32, 0.0f32);
        let mut ratios = (0.0f32, 0.0f32);

        // The first block carries the detector's start-up dip, so settle on it and read the meters
        // from the block after it.
        for pass in 0..2 {
            let mut left = tone(loud, pass * len, len, fs);
            let mut right = tone(quiet, pass * len, len, fs);
            let (in_l, in_r) = (left[len - 1], right[len - 1]);
            let mut channels = [&mut left[..], &mut right[..]];
            dsp.process(&mut channels, &params);
            if pass == 1 {
                meters = (dsp.stage1_gr_db(), dsp.stage2_gr_db());
                ratios = (left[len - 1] / in_l, right[len - 1] / in_r);
            }
        }

        let (g1, g2) = meters;
        assert!(
            g1 < -10.0,
            "stage 1 meter ignored the unlinked right channel: {g1:.2} dB"
        );
        assert!(
            g2 < -5.0,
            "stage 2 meter ignored the unlinked right channel: {g2:.2} dB"
        );
        assert!(
            ratios.0 > 0.99,
            "the loud left channel should still pass at unity, got {:.3}",
            ratios.0
        );
        assert!(
            ratios.1 < 0.2,
            "the quiet right channel should be expanded towards the floor, got {:.3}",
            ratios.1
        );
    }

    /// `prepare()` at a rate the instance was not built for must discard every filter and envelope,
    /// and the coefficients recomputed for that rate must still clamp at the configured floors.
    #[test]
    fn prepare_at_96k_resets_state_and_keeps_the_floor() {
        let params = DspParams::default();
        let mut dsp = LupitDsp::new(48_000.0);

        let mut left = [1.0e-4f32; 4_800];
        let mut right = [1.0e-4f32; 4_800];
        let mut channels = [&mut left[..], &mut right[..]];
        dsp.process(&mut channels, &params);
        assert!(
            dsp.stage1_gr_db() < -1.0,
            "the 48 kHz pass should have left reduction in the state"
        );

        dsp.prepare(96_000.0);
        assert_eq!(dsp.stage1_gr_db(), 0.0, "prepare must clear the meters");
        assert_eq!(dsp.stage2_gr_db(), 0.0, "prepare must clear the meters");

        let fs = 96_000.0f32;
        let mut left = [0.0f32; 96_000];
        let mut right = [0.0f32; 96_000];
        for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            let s = 1.0e-4 * (std::f32::consts::TAU * 1_000.0 * i as f32 / fs).sin();
            *l = s;
            *r = s;
        }
        let mut channels = [&mut left[..], &mut right[..]];
        dsp.process(&mut channels, &params);

        let g1 = dsp.stage1_gr_db();
        let g2 = dsp.stage2_gr_db();
        assert!(
            (g1 - params.stage1.floor_db).abs() < 0.5,
            "stage 1 settled at {g1:.2} dB at 96 kHz, expected {:.2} dB",
            params.stage1.floor_db
        );
        assert!(
            (g2 - params.stage2.floor_db).abs() < 0.5,
            "stage 2 settled at {g2:.2} dB at 96 kHz, expected {:.2} dB",
            params.stage2.floor_db
        );
    }
}
