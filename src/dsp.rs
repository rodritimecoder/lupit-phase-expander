//! Dual-stage Ableton-style phase-inversion expander.
//!
//! Models Lupit's two-rack Ableton Live 11 chain in pure zero-latency time-domain DSP:
//! each stage runs a dry pass-through in parallel with a phase-inverted copy whose gain is
//! driven inversely by a fast-attack Envelope Follower (`0.5 ms` rise / `50 ms` fall) through
//! Ableton Live 11's calibrated Utility Gain taper (`u^3.6`, `0% = -inf`, `50% = 0.0 dB`):
//!
//! ```text
//! y[n] = x[n] + (-1 * x[n] * G_inv[n]) = x[n] * (1 - G_inv[n])
//! ```
//!
//! Each stage takes a single control — its noise-floor threshold (`stage1_db`, `stage2_db`):
//! - At or below the knob's dB level, the inverted Utility hits `0.0 dB` (`G_inv = 1.0`) for
//!   full phase cancellation.
//! - Above it, the Utility glides smoothly over Ableton's `28 dB` window down to `-inf dB`
//!   (`G_inv = 0.0`), leaving active speech 100% dry and untouched.
//!
//! Everything here is allocation-free, per-sample, and strictly 0 samples latency.

/// Anything at or below this is treated as silence.
pub const SILENCE_DB: f32 = -120.0;

/// Calibrated Ableton Live 11 Utility Gain exponent (`0% = -inf`, `50% = 0.0 dB`).
pub const UTILITY_EXP: f32 = 3.6;

/// Resting Envelope Follower map endpoint (Lupit's `52%`, clamped cleanly at `50%` = `0.0 dB`
/// so silence achieves exact phase cancellation without overshooting polarity).
pub const MAP_REST_NORM: f32 = 0.52;
pub const UTILITY_UNITY_NORM: f32 = 0.50;

/// Smooth glide window from full phase cancellation (`floor_db`) to 100% dry voice
/// (`floor_db + GLIDE_WINDOW_DB`). Matches Ableton's `52% -> 0%` envelope sweep.
pub const GLIDE_WINDOW_DB: f32 = 28.0;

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

/// Calibrated Ableton Live 11 Utility linear gain for normalized knob position `norm in [0, 0.5]`.
/// `0.0 -> 0.0 (-inf dB)`, `0.5 -> 1.0 (0.0 dB)`.
#[inline]
pub fn ableton_utility_gain(norm: f32) -> f32 {
    let n = norm.clamp(0.0, UTILITY_UNITY_NORM);
    (n * 2.0).powf(UTILITY_EXP)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DspParams {
    pub sc_hpf_on: bool,
    pub sc_hpf_hz: f32,
    pub stereo_link: bool,
    /// Stage 1 noise-floor threshold (dBFS). Set slightly above your mic's noise floor.
    pub stage1_db: f32,
    /// Stage 2 cleanup threshold (dBFS). Set slightly above the residual after Stage 1.
    pub stage2_db: f32,
    pub output_db: f32,
}

impl Default for DspParams {
    fn default() -> Self {
        Self {
            sc_hpf_on: true,
            sc_hpf_hz: 90.0,
            stereo_link: true,
            stage1_db: -40.0,
            stage2_db: -50.0,
            output_db: 0.0,
        }
    }
}

/// Static linear net gain `(1 - G_inv)` of one Lupit stage for a detector level in linear units.
#[inline]
pub fn stage_net_gain(floor_db: f32, det_lin: f32) -> f32 {
    let open_lin = db_to_gain(floor_db + GLIDE_WINDOW_DB).max(1.0e-7);
    let env = (det_lin / open_lin).clamp(0.0, 1.0);
    let util_norm = (MAP_REST_NORM * (1.0 - env)).min(UTILITY_UNITY_NORM);
    let g_inv = ableton_utility_gain(util_norm);
    (1.0 - g_inv).clamp(0.0, 1.0)
}

/// Static gain reduction in dB (`<= 0.0`) of one Lupit stage for a detector level in dBFS.
pub fn stage_gr_db(floor_db: f32, detector_db: f32) -> f32 {
    gain_to_db(stage_net_gain(floor_db, db_to_gain(detector_db)))
}

/// One Lupit phase-inversion stage: fast-attack Envelope Follower (`0.5 ms` rise / `50 ms` fall)
/// driving an inverted Utility gain with `1.5 ms` anti-zipper smoothing.
pub struct Stage {
    floor_db: f32,
    att_coeff: f32,
    fall_coeff: f32,
    smooth_coeff: f32,
    env: f32,
    g_inv: f32,
}

impl Stage {
    /// Fast upward tracking (`0.5 ms`) preserves initial word transients without chopping.
    const RISE_MS: f32 = 0.5;
    /// Smooth downward decay (`50 ms`, matching Ableton Envelope Follower `Fall 2.00%`).
    const FALL_MS: f32 = 50.0;
    /// Utility anti-zipper gain smoother (`1.5 ms`).
    const SMOOTH_MS: f32 = 1.5;

    pub fn new(sample_rate: f32) -> Self {
        let mut stage = Self {
            floor_db: -40.0,
            att_coeff: 0.0,
            fall_coeff: 0.0,
            smooth_coeff: 0.0,
            env: 0.0,
            g_inv: 0.0,
        };
        stage.set_sample_rate(sample_rate);
        stage
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.att_coeff = Self::coeff(sample_rate, Self::RISE_MS);
        self.fall_coeff = Self::coeff(sample_rate, Self::FALL_MS);
        self.smooth_coeff = Self::coeff(sample_rate, Self::SMOOTH_MS);
    }

    #[inline]
    fn coeff(sample_rate: f32, ms: f32) -> f32 {
        (-1.0 / (sample_rate * (ms * 0.001).max(1.0e-4))).exp()
    }

    pub fn set_floor_db(&mut self, floor_db: f32) {
        self.floor_db = floor_db;
    }

    pub fn reset(&mut self) {
        self.env = 0.0;
        self.g_inv = 0.0;
    }

    /// Feeds one rectified detector sample and returns the smoothed inverted-Utility gain `G_inv`.
    #[inline]
    pub fn process_inv_gain(&mut self, detector: f32) -> f32 {
        let open_lin = db_to_gain(self.floor_db + GLIDE_WINDOW_DB).max(1.0e-7);
        let det = (detector.abs() / open_lin).clamp(0.0, 1.0);
        if det > self.env {
            self.env = self.att_coeff * self.env + (1.0 - self.att_coeff) * det;
        } else {
            self.env = self.fall_coeff * self.env + (1.0 - self.fall_coeff) * det;
        }
        let util_norm = (MAP_REST_NORM * (1.0 - self.env)).min(UTILITY_UNITY_NORM);
        let target_inv = ableton_utility_gain(util_norm);
        self.g_inv = self.smooth_coeff * self.g_inv + (1.0 - self.smooth_coeff) * target_inv;
        self.g_inv
    }

    /// Feeds one detector sample and returns the net linear gain `1 - G_inv`.
    #[inline]
    pub fn process(&mut self, detector: f32) -> f32 {
        1.0 - self.process_inv_gain(detector)
    }

    pub fn gain(&self) -> f32 {
        1.0 - self.g_inv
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
        let defaults = DspParams::default();
        Self {
            sample_rate,
            params: defaults,
            hpf1: [
                Highpass::new(sample_rate, defaults.sc_hpf_hz),
                Highpass::new(sample_rate, defaults.sc_hpf_hz),
            ],
            hpf2: [
                Highpass::new(sample_rate, defaults.sc_hpf_hz),
                Highpass::new(sample_rate, defaults.sc_hpf_hz),
            ],
            stages1: [Stage::new(sample_rate), Stage::new(sample_rate)],
            stages2: [Stage::new(sample_rate), Stage::new(sample_rate)],
            out_gain: 1.0,
            meter1_db: 0.0,
            meter2_db: 0.0,
            input_db: SILENCE_DB,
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
        self.input_db = SILENCE_DB;
    }

    pub fn set_params(&mut self, params: &DspParams) {
        self.params = *params;
        for hpf in self.hpf1.iter_mut().chain(self.hpf2.iter_mut()) {
            hpf.set_cutoff(self.sample_rate, params.sc_hpf_hz);
        }
        for stage in self.stages1.iter_mut() {
            stage.set_floor_db(params.stage1_db);
        }
        for stage in self.stages2.iter_mut() {
            stage.set_floor_db(params.stage2_db);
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
                    let in_l = *l;
                    let in_r = *r;
                    peak = peak.max(in_l.abs()).max(in_r.abs());

                    // Stage 1: literal dry pass-through + phase-inverted Utility copy
                    let (inv1l, inv1r) = self.detect1(in_l, in_r, &p);
                    let mid_l = in_l + (-in_l * inv1l);
                    let mid_r = in_r + (-in_r * inv1r);

                    // Stage 2: second phase-inversion pass on the Stage 1 output
                    let (inv2l, inv2r) = self.detect2(mid_l, mid_r, &p);
                    let out_l = mid_l + (-mid_l * inv2l);
                    let out_r = mid_r + (-mid_r * inv2r);

                    *l = out_l * self.out_gain;
                    *r = out_r * self.out_gain;

                    min1 = min1.min((1.0 - inv1l).min(1.0 - inv1r));
                    min2 = min2.min((1.0 - inv2l).min(1.0 - inv2r));
                }
            }
            None => {
                for m in left.iter_mut() {
                    let sample = *m;
                    peak = peak.max(sample.abs());

                    let inv1 = self.detect1(sample, sample, &p).0;
                    let mid = sample + (-sample * inv1);

                    let inv2 = self.detect2(mid, mid, &p).0;
                    let out = mid + (-mid * inv2);

                    *m = out * self.out_gain;

                    min1 = min1.min(1.0 - inv1);
                    min2 = min2.min(1.0 - inv2);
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
        let inv = stages[0].process_inv_gain(peak);
        (inv, inv)
    } else {
        (
            stages[0].process_inv_gain(det_l),
            stages[1].process_inv_gain(det_r),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(floor_db: f32, detector: f32, sample_rate: f32) -> f32 {
        let mut stage = Stage::new(sample_rate);
        stage.set_floor_db(floor_db);
        let mut gain = 1.0;
        for _ in 0..(sample_rate as usize / 2) {
            gain = stage.process(detector);
        }
        gain
    }

    #[test]
    fn curve_is_monotonic_unity_above_window_and_cancels_at_floor() {
        let floor = -40.0;
        // Above floor + 28 dB (-12 dB): untouched unity
        assert!(stage_gr_db(floor, -12.0).abs() < 1e-4);
        assert!(stage_gr_db(floor, 0.0).abs() < 1e-4);

        // Mid-glide (+12 dB above floor = -28 dB): gentle musical attenuation
        let mid = stage_gr_db(floor, -28.0);
        assert!(
            (-12.0..-5.0).contains(&mid),
            "expected gentle mid-glide attenuation, got {mid:.2} dB"
        );

        // Below noise floor (-42 dB): full phase cancellation
        let below = stage_gr_db(floor, -42.0);
        assert!(
            below <= -119.0,
            "expected full phase cancellation below floor, got {below:.2} dB"
        );

        // Monotonic and non-positive everywhere
        let mut prev = f32::NEG_INFINITY;
        for step in 0..=1440 {
            let db = -72.0 + step as f32 * 0.05;
            let gr = stage_gr_db(floor, db);
            assert!(gr <= 1e-5, "positive gain at {db} dB: {gr}");
            assert!(
                gr >= prev - 1e-5,
                "non-monotonic at {db} dB: {prev} -> {gr}"
            );
            prev = gr;
        }
    }

    #[test]
    fn loud_signal_passes_through_unity() {
        let gain = settle(-40.0, 0.5, 48_000.0);
        assert!(gain_to_db(gain).abs() < 0.01, "gain {gain}");
    }

    #[test]
    fn quiet_noise_below_floor_cancels_completely() {
        let gain = settle(-40.0, db_to_gain(-45.0), 48_000.0);
        let db = gain_to_db(gain);
        assert!(db < -60.0, "expected deep cancellation below floor, got {db:.2} dB");
    }

    #[test]
    fn fast_rise_preserves_word_transients() {
        let mut stage = Stage::new(48_000.0);
        stage.set_floor_db(-40.0);
        // Settle in silence (full cancellation)
        for _ in 0..24_000 {
            stage.process(0.0);
        }
        assert!(stage.gain() < 0.01);

        // Speech transient hits (-12 dB = 0.25): must open above -1 dB within 5 ms (240 samples)
        let mut gain = 0.0;
        for _ in 0..240 {
            gain = stage.process(0.25);
        }
        assert!(
            gain_to_db(gain) > -1.0,
            "transient opened too slowly: {:.2} dB after 5 ms",
            gain_to_db(gain)
        );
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

    fn tone(amplitude: f32, start: usize, len: usize, fs: f32) -> Vec<f32> {
        (0..len)
            .map(|i| {
                let phase = std::f32::consts::TAU * 1_000.0 * (start + i) as f32 / fs;
                amplitude * phase.sin()
            })
            .collect()
    }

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

        for pass in 0..3 {
            let mut left = tone(loud, pass * len, len, fs);
            let mut right = tone(quiet, pass * len, len, fs);
            let (in_l, in_r) = (left[len - 1], right[len - 1]);
            let mut channels = [&mut left[..], &mut right[..]];
            dsp.process(&mut channels, &params);
            if pass == 2 {
                meters = (dsp.stage1_gr_db(), dsp.stage2_gr_db());
                ratios = (left[len - 1] / in_l, right[len - 1] / in_r);
            }
        }

        let (g1, g2) = meters;
        assert!(g1 < -20.0, "stage 1 meter ignored quiet right: {g1:.2} dB");
        assert!(g2 < -20.0, "stage 2 meter ignored quiet right: {g2:.2} dB");
        assert!(ratios.0 > 0.99, "loud left altered: {:.3}", ratios.0);
        assert!(ratios.1 < 0.05, "quiet right not cancelled: {:.3}", ratios.1);
    }

    #[test]
    fn prepare_at_96k_resets_state_and_cancels_quiet_signal() {
        let params = DspParams::default();
        let mut dsp = LupitDsp::new(48_000.0);

        let mut left = [1.0e-4f32; 4_800];
        let mut right = [1.0e-4f32; 4_800];
        dsp.process(&mut [&mut left[..], &mut right[..]], &params);
        assert!(dsp.stage1_gr_db() < -1.0);

        dsp.prepare(96_000.0);
        assert_eq!(dsp.stage1_gr_db(), 0.0);
        assert_eq!(dsp.stage2_gr_db(), 0.0);

        let fs = 96_000.0f32;
        let len = 48_000;
        let mut left = tone(1.0e-4, 0, len, fs);
        let mut right = left.clone();
        dsp.process(&mut [&mut left[..], &mut right[..]], &params);
        let tail_rms =
            (left[len / 2..].iter().map(|v| v * v).sum::<f32>() / (len / 2) as f32).sqrt();
        let in_rms = 1.0e-4 / std::f32::consts::SQRT_2;
        let drop_db = gain_to_db(tail_rms / in_rms);
        assert!(
            drop_db < -60.0,
            "expected deep cancellation at 96 kHz, got {drop_db:.2} dB"
        );
    }
}
