use super::*;

fn hall() -> ReverbProps {
    ReverbProps {
        room: -1000,
        room_hf: -450,
        decay_time: 3.9,
        decay_hf_ratio: 0.7,
        reflections: -2300,
        reflect_delay: 0.02,
        reverb: -1400,
        reverb_delay: 0.03,
        diffusion: 100.0,
        density: 100.0,
        hf_reference: 5000.0,
        ..ReverbProps::OFF
    }
}

#[test]
fn the_off_preset_is_silent_and_a_room_is_not() {
    assert!(ReverbProps::OFF.is_off() && !ReverbDesign::of(&ReverbProps::OFF).active);
    assert!(ReverbDesign::of(&hall()).active);
}

#[test]
fn early_and_late_levels_are_relative_to_the_room_in_millibels() {
    let d = ReverbDesign::of(&hall());
    // -1000 - 2300 mB is -33 dB; -1000 - 1400 mB is -24 dB.
    assert!((d.early_gain - 0.022_387_212).abs() < 1e-6, "{}", d.early_gain);
    assert!((d.late_gain - 0.063_095_73).abs() < 1e-6, "{}", d.late_gain);
    assert!((d.late_delay - 0.05).abs() < 1e-6 && (d.early_delay - 0.02).abs() < 1e-6);
}

#[test]
fn a_line_loses_sixty_decibels_in_the_decay_time_and_high_frequencies_decay_by_the_ratio() {
    let d = ReverbDesign::of(&hall());
    let (lo, hi) = d.loop_gains(3.9);
    assert!((lo - 1e-3).abs() < 1e-6, "{lo}");
    // A ratio under 1 makes the high band decay sooner: a smaller loop gain.
    assert!(hi < lo);
    assert_eq!(d.loop_gains(0.0).0, 1.0);
}

#[test]
fn density_scales_the_network_cubically_and_diffusion_strengthens_the_allpass() {
    // Verified against `fmodex.dll` `DSPSFXReverb::SetDensity` (0x10051d23..0x10051dc7):
    // `scale = clamp(0.1 + 0.9 * (density / 100)^3, 0.1, 1.0)`.
    let mut p = hall();
    p.density = 0.0;
    p.diffusion = 0.0;
    let d = ReverbDesign::of(&p);
    assert!((d.length_scale - 0.1).abs() < 1e-6 && d.diffusion == 0.0);
    assert_eq!(ReverbDesign::of(&hall()).length_scale, 1.0);
    assert!((ReverbDesign::of(&hall()).diffusion - 0.7).abs() < 1e-6);
}

#[test]
fn fmod_parameter_clamps_prevent_hf_boost_and_runaway_delays() {
    // Matches `DA custom cathedral` / `DA custom large hall` / `DA custom small room` in `master_reverb.fev`.
    let custom = ReverbProps {
        room: -200,
        room_hf: -1000,
        decay_time: 3.5,
        decay_hf_ratio: 2.6,
        reflections: 0,
        reflect_delay: 0.500,
        reverb: 500,
        reverb_delay: 19.8,
        diffusion: 100.0,
        density: 100.0,
        hf_reference: 2798.0,
        ..ReverbProps::OFF
    };
    let d = ReverbDesign::of(&custom);
    assert!((d.early_delay - 0.300).abs() < 1e-6);
    assert!((d.late_delay - 0.400).abs() < 1e-6);
    let (lo, hi) = d.loop_gains(0.05);
    assert_eq!(
        hi, lo,
        "DecayHFRatio >= 1.0 clamps to flat damping per fmodex.dll 0x100514c1"
    );
}

#[test]
fn long_session_uptime_keeps_fdn_bit_exact_with_fresh_session() {
    // Regression for #684: `pos` > 2^27 (~53 min at 44.1 kHz) previously collapsed `pos as f32` into
    // 16-sample zero-order-hold aliasing.
    let mut fresh = Fdn::new();
    let mut aged = Fdn::new();
    let design = room(2.5);
    fresh.set_design(design);
    aged.set_design(design);
    aged.set_pos(140_000_000);
    for i in 0..8192 {
        let s = if i < 2000 {
            0.5 * (std::f32::consts::TAU * 440.0 * i as f32 / RATE).sin()
        } else {
            0.0
        };
        let a = fresh.tick_mono(s);
        let b = aged.tick_mono(s);
        assert!(
            (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6,
            "sample {i}: fresh={a:?} aged={b:?}"
        );
    }
}

#[test]
fn late_reverb_steady_state_energy_is_normalized_across_decay_times() {
    // Matches `fmodex.dll` `DSPSFXReverb::SetReverb` (0x10051718..0x1005182c): changing `decay_time`
    // must not blow up steady-state RMS gain.
    let rms_for = |decay: f32| {
        let mut f = Fdn::new();
        f.set_design(ReverbDesign::of(&ReverbProps {
            room: -1000,
            room_hf: 0,
            decay_time: decay,
            decay_hf_ratio: 1.0,
            reflections: -10000,
            reflect_delay: 0.0,
            reverb: 0,
            reverb_delay: 0.0,
            diffusion: 100.0,
            density: 100.0,
            hf_reference: 5000.0,
            ..ReverbProps::OFF
        }));
        // Pseudo-random deterministic broadband noise.
        let mut state = 0x1234_5678u32;
        let mut sum_sq = 0.0f64;
        let warmup = (RATE * 2.0) as usize;
        let measure = (RATE * 1.0) as usize;
        for i in 0..(warmup + measure) {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            let x = ((state >> 8) as f32 / (1u32 << 24) as f32) * 2.0 - 1.0;
            let o = f.tick_mono(x);
            if i >= warmup {
                sum_sq += f64::from(o[0] * o[0]);
            }
        }
        (sum_sq / measure as f64).sqrt()
    };
    let short = rms_for(1.0);
    let long = rms_for(8.0);
    let ratio = long / short;
    assert!(
        (0.75..1.35).contains(&ratio),
        "steady-state RMS diverged across decay times: short={short:.4} long={long:.4} ratio={ratio:.2}"
    );
}

#[test]
fn a_fade_blends_levels_and_decay_and_reaches_both_endpoints() {
    // UpdateFade (0x005C09A0) blends integer millibels alongside float seconds.
    let b = ReverbProps::blend(&ReverbProps::OFF, &hall(), 0.5);
    assert_eq!(
        (b.room, b.room_hf, b.reflections, b.reverb),
        (-5500, -5225, -2451, -600)
    );
    assert!((b.decay_time - 2.45).abs() < 1e-5);
    assert_eq!(ReverbProps::blend(&ReverbProps::OFF, &hall(), 1.0), hall());
    assert_eq!(ReverbProps::blend(&ReverbProps::OFF, &hall(), 0.0), ReverbProps::OFF);
}

#[test]
fn a_degenerate_decay_never_divides_by_zero() {
    let mut p = hall();
    p.decay_time = 0.0;
    p.decay_hf_ratio = 0.0;
    let d = ReverbDesign::of(&p);
    assert!(d.decay >= 0.05 && d.decay_hf >= 0.05);
    let (lo, hi) = d.loop_gains(0.03);
    assert!(lo.is_finite() && hi.is_finite());
    assert!(lo > 0.0 && lo < 1.0 && hi > 0.0 && hi < 1.0);
}

fn room(decay: f32) -> ReverbDesign {
    ReverbDesign::of(&ReverbProps {
        room: -500,
        room_hf: -200,
        decay_time: decay,
        decay_hf_ratio: 0.8,
        reflections: -1000,
        reflect_delay: 0.01,
        reverb: -500,
        reverb_delay: 0.02,
        diffusion: 100.0,
        density: 100.0,
        hf_reference: 5000.0,
        ..ReverbProps::OFF
    })
}

fn impulse_energy(decay: f32, from: f32, to: f32) -> f32 {
    let mut f = Fdn::new();
    f.set_design(room(decay));
    let mut e = 0.0;
    for i in 0..(RATE * (to + 0.1)) as usize {
        let o = f.tick(if i == 0 { [1.0, 1.0] } else { [0.0; 2] });
        if i as f32 >= from * RATE && (i as f32) < to * RATE {
            e += o[0] * o[0] + o[1] * o[1];
        }
    }
    e
}

#[test]
fn an_off_preset_gives_silence_and_a_room_rings_after_the_impulse() {
    let mut f = Fdn::new();
    assert!((0..2000).all(|i| f.tick(if i == 0 { [1.0; 2] } else { [0.0; 2] }) == [0.0; 2]));
    assert!(impulse_energy(2.0, 0.05, 0.5) > 1e-6);
}

#[test]
fn the_tail_decays_by_about_sixty_decibels_in_the_decay_time() {
    // Energy over 0.1 s windows, 1 s apart, for a decay of 1 s: some 60 dB (a diffuse network, so a wide band).
    let a = impulse_energy(1.0, 0.15, 0.25);
    let b = impulse_energy(1.0, 1.15, 1.25);
    let db = 10.0 * (a / b.max(1e-30)).log10();
    assert!((40.0..85.0).contains(&db), "{db}");
    // A longer decay holds its tail.
    let long = impulse_energy(4.0, 1.15, 1.25);
    assert!(long > b * 10.0);
}

#[test]
fn fdn_survives_nan_inf_and_flushes_denormals_to_exact_zero() {
    let mut f = Fdn::new();
    f.set_design(room(1.5));
    // Feed NaN, Inf, -Inf, and subnormal inputs; output must stay finite and recover cleanly.
    for bad in [
        [f32::NAN, 1.0],
        [f32::INFINITY, f32::NEG_INFINITY],
        [1e-40, -1e-40],
        [0.5, 0.5],
    ] {
        let out = f.tick(bad);
        assert!(out[0].is_finite() && out[1].is_finite(), "non-finite output: {out:?}");
    }
    let mut energy = 0.0;
    for _ in 0..(RATE * 0.4) as usize {
        let out = f.tick([0.0; 2]);
        assert!(out[0].is_finite() && out[1].is_finite());
        energy += out[0] * out[0] + out[1] * out[1];
    }
    assert!(energy > 1e-6, "reverb still rings normally after bad samples");

    // After a tiny impulse with short decay, subnormals are flushed to exact 0 rather than lingering.
    let mut g = Fdn::new();
    g.set_design(room(0.1));
    g.tick([1e-35, 1e-35]);
    for _ in 0..4096 {
        let out = g.tick([0.0; 2]);
        assert_eq!(out, [0.0; 2]);
    }
}

#[test]
fn pre_delay_changes_glide_smoothly_without_step_clicks() {
    let mut f = Fdn::new();
    let mut a = hall();
    a.room = 0;
    a.reflections = 0;
    a.reverb = -10000;
    a.reflect_delay = 0.005;
    a.reverb_delay = 0.010;
    let mut b = a;
    b.reflect_delay = 0.045;
    b.reverb_delay = 0.060;
    f.set_design(ReverbDesign::of(&a));

    // Warm up with a steady 220 Hz sine so the input delay ring holds a smooth continuous wave.
    let mut prev = [0.0f32; 2];
    for i in 0..4096 {
        let s = 0.5 * (std::f32::consts::TAU * 220.0 * i as f32 / RATE).sin();
        prev = f.tick_mono(s);
    }
    // Jump to the far pre-delay design and check sample-to-sample continuity across the glide.
    f.set_design(ReverbDesign::of(&b));
    let mut max_step = 0.0f32;
    for i in 4096..8192 {
        let s = 0.5 * (std::f32::consts::TAU * 220.0 * i as f32 / RATE).sin();
        let cur = f.tick_mono(s);
        max_step = max_step.max((cur[0] - prev[0]).abs()).max((cur[1] - prev[1]).abs());
        prev = cur;
    }
    assert!(
        max_step < 0.05,
        "pre-delay change caused a discontinuous click: max_step={max_step:.4}"
    );
}

#[test]
fn room_lf_attenuates_low_frequency_reverb_energy() {
    let measure_bass = |room_lf: i32| {
        let mut f = Fdn::with_sample_rate(48_000.0);
        let mut p = hall();
        p.room = 0;
        p.room_hf = 0;
        p.room_lf = room_lf;
        p.lf_reference = 250.0;
        p.reverb = 0;
        f.set_design(ReverbDesign::of(&p));
        let mut energy = 0.0f64;
        for i in 0..24_000 {
            let s = (std::f32::consts::TAU * 60.0 * i as f32 / 48_000.0).sin();
            let o = f.tick_mono(s);
            if i >= 12_000 {
                energy += f64::from(o[0] * o[0] + o[1] * o[1]);
            }
        }
        energy
    };
    let flat = measure_bass(0);
    let cut = measure_bass(-2000);
    assert!(
        cut < flat * 0.25,
        "RoomLF -2000 mB must strongly attenuate 60 Hz reverb energy: flat={flat:.4} cut={cut:.4}"
    );
}
