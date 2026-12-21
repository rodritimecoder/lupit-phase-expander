//! Measured behaviour of the shipped DSP. Exits non-zero if a claim does not hold.
//!
//! `cargo run --release --example measure`

use lupit_phase_expander::dsp::{db_to_gain, gain_to_db, stage_net_gain, DspParams, LupitDsp};

const FS: f32 = 48_000.0;

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

fn process(dsp: &mut LupitDsp, params: &DspParams, input: &[f32]) -> Vec<f32> {
    let mut out = input.to_vec();
    let mut channels = [&mut out[..]];
    dsp.process(&mut channels, params);
    out
}

fn main() {
    let mut failures: Vec<String> = Vec::new();

    // ── 1 · zero latency: the first sample already responds ──────────────────────────
    {
        let mut dsp = LupitDsp::new(FS);
        let params = DspParams {
            stage1_db: -72.0,
            stage2_db: -72.0,
            ..Default::default()
        };
        let mut input = vec![0.0f32; 64];
        input[0] = 0.5;
        let out = process(&mut dsp, &params, &input);
        let ok = out[0].abs() > 1e-4;
        println!(
            "latency            first sample out = {:+.6} ({})",
            out[0],
            if ok { "0 samples" } else { "DELAYED" }
        );
        if !ok {
            failures.push("the output does not respond on the first sample".into());
        }
    }

    // ── 2 · noise below Stage 1 & Stage 2 thresholds cancels deeply ──────────────────
    println!("\n  stage 1   stage 2   input      measured");
    for (s1, s2, in_db) in [(-40.0f32, -50.0f32, -45.0f32), (-32.0, -42.0, -40.0), (-54.0, -62.0, -60.0)] {
        let mut dsp = LupitDsp::new(FS);
        let params = DspParams {
            stage1_db: s1,
            stage2_db: s2,
            sc_hpf_on: false,
            ..Default::default()
        };

        let amp = db_to_gain(in_db);
        let input = vec![amp; 96_000];
        let out = process(&mut dsp, &params, &input);
        let tail = &out[out.len() / 2..];
        let measured = gain_to_db(rms(tail) / rms(&input[..]));
        let ok = measured < -60.0;
        println!(
            "  {s1:6.1}   {s2:6.1}   {in_db:6.1} dB   {measured:7.2} dB{}",
            if ok { "" } else { "  FAIL" }
        );
        if !ok {
            failures.push(format!(
                "thresholds {s1}/{s2} on {in_db} dB input measured {measured:.2} dB (expected < -60 dB)"
            ));
        }
    }

    // ── 3 · a loud signal passes through untouched ───────────────────────────────────
    {
        let mut dsp = LupitDsp::new(FS);
        let params = DspParams::default();
        let mut input = vec![0.0f32; 48_000];
        for (i, sample) in input.iter_mut().enumerate() {
            *sample = 0.5 * (std::f32::consts::TAU * 1000.0 * i as f32 / FS).sin();
        }
        let out = process(&mut dsp, &params, &input);
        let measured = gain_to_db(rms(&out[out.len() / 2..]) / rms(&input[..]));
        let ok = measured.abs() < 0.05;
        println!(
            "\nunity passthrough  {measured:+.3} dB{}",
            if ok { "" } else { "  FAIL" }
        );
        if !ok {
            failures.push(format!("loud signal was changed by {measured:+.3} dB"));
        }
    }

    // ── 4 · stereo link applies one gain to both channels ────────────────────────────
    {
        let mut dsp = LupitDsp::new(FS);
        let params = DspParams::default();
        let loud = 0.25f32;
        let quiet = 1.0e-4f32;
        let mut left = vec![loud; 4_800];
        let mut right = vec![quiet; 4_800];
        let mut channels = [&mut left[..], &mut right[..]];
        dsp.process(&mut channels, &params);
        let gain_l = left[4_799] / loud;
        let gain_r = right[4_799] / quiet;
        let ok = (gain_l - gain_r).abs() < 1e-3;
        println!(
            "stereo link        L {gain_l:.6}  R {gain_r:.6}  Δ {:.2e}{}",
            (gain_l - gain_r).abs(),
            if ok { "" } else { "  FAIL" }
        );
        if !ok {
            failures.push("linked channels received different gains".into());
        }
    }

    // ── 5 · the Utility glide curve is smooth and monotonic ──────────────────────────
    {
        let mut worst: f32 = 0.0;
        let mut previous = stage_net_gain(-40.0, db_to_gain(-72.0));
        for step in 1..=14_400 {
            let db = -72.0 + step as f32 * 0.005;
            let g = stage_net_gain(-40.0, db_to_gain(db));
            worst = worst.max((g - previous).abs());
            if g + 1e-6 < previous {
                failures.push(format!("curve dipped at {db:.3} dB: {previous} -> {g}"));
                break;
            }
            previous = g;
        }
        let ok = worst < 0.01;
        println!(
            "curve continuity   worst step {worst:.6} over 0.005 dB{}",
            if ok { "" } else { "  FAIL" }
        );
        if !ok {
            failures.push(format!("curve step of {worst:.6}"));
        }
    }

    // ── 6 · ten seconds of noise never produces NaN or clipping gusts ────────────────
    {
        let mut dsp = LupitDsp::new(FS);
        let params = DspParams::default();
        let mut state = 0x1234_5678u32;
        let mut input = vec![0.0f32; 480_000];
        for sample in input.iter_mut() {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *sample = (state as f32 / u32::MAX as f32 - 0.5) * 0.4;
        }
        let out = process(&mut dsp, &params, &input);
        let finite = out.iter().all(|v| v.is_finite());
        let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let ok = finite && peak < 1.0;
        println!(
            "noise              finite={finite} peak={peak:.3}{}",
            if ok { "" } else { "  FAIL" }
        );
        if !ok {
            failures.push("noise produced non-finite samples or overs".into());
        }
    }

    if failures.is_empty() {
        println!("\nPASS · 6 checks");
    } else {
        println!("\nFAIL · {} check(s)", failures.len());
        for failure in &failures {
            println!("  - {failure}");
        }
        std::process::exit(1);
    }
}
