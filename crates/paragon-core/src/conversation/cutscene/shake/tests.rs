use super::*;

/// The white noise from seed 1 (the first samples read from the engine's formula, `rand() / 16383.5 - 1`), a run of
/// one second.
#[test]
fn white_noise_is_the_generators_values_scaled() {
    let table = noise(1.0, 1, 10.0, 0, false, 0.0, 0.0, 0.0, &mut Randoms::default()).expect("white");
    assert_eq!(table.len(), 101);
    for (got, want) in table.iter().zip([-0.997_497_5, 0.127_170_62, -0.613_391_5]) {
        assert!((got - want).abs() < 1e-6, "{got} against {want}");
    }
    // An undefined type has no table.
    assert!(noise(1.0, 1, 10.0, 3, false, 0.0, 0.0, 0.0, &mut Randoms::default()).is_none());
}

/// The other noises and the ramps are checked against reader a's transcription of the routine (not a live table of
/// the game): shapes and sizes, and values to within what the x87 arithmetic leaves.
#[test]
fn the_other_noises_agree_with_the_readers_transcription() {
    // Type 2, correlated, run 2 s, seed 7, frequency 4, roughness 0.5, ramps 0.2 and 0.3.
    let fractal = noise(2.0, 7, 4.0, 2, true, 0.5, 0.2, 0.3, &mut Randoms::default()).expect("fractal");
    assert_eq!(fractal.len(), 201);
    assert_eq!((fractal[0], fractal[200]), (0.0, 0.0), "the ramps' ends");
    for (at, want) in [(50, 0.339_787_42), (100, -0.087_006_35)] {
        assert!(
            (fractal[at] - want).abs() < 1e-4,
            "{at}: {} against {want}",
            fractal[at]
        );
    }
    // Type 1, one octave, no ramps.
    let smooth = noise(2.0, 7, 4.0, 1, false, 0.0, 0.0, 0.0, &mut Randoms::default()).expect("smooth");
    for (at, want) in [(0, -0.985_534_25), (50, 0.807_184_04), (200, -0.887_142_5)] {
        assert!((smooth[at] - want).abs() < 1e-4, "{at}: {} against {want}", smooth[at]);
    }
    // Type 0 correlated: the filtered white, its amplitude below the white's.
    let correlated = noise(1.0, 3, 20.0, 0, true, 0.0, 0.0, 0.0, &mut Randoms::default()).expect("correlated");
    for (at, want) in [(0, -0.067_980_565), (50, -0.145_937_87)] {
        assert!(
            (correlated[at] - want).abs() < 1e-4,
            "{at}: {} against {want}",
            correlated[at]
        );
    }
}

/// At x = 0 the cosine is 1 and the weight on the second value 0: the first value comes back whole. At x = 1 the
/// angle is pi's float, whose cosine stored as a float is -1: the second value comes back. At x = 0.5 the weights
/// are a half each (to what pi's float leaves): the mean. x is not clamped: past 1 the cosine goes on, back to the
/// first value at 2 through the mean at 1.5. At 0.5 the float cosine of float(pi / 2) is kept, not rounded away.
#[test]
fn the_interpolation_runs_from_the_first_value_to_the_second_and_on() {
    for (x, want, slack) in [
        (0.0, 3.0, 0.0),
        (1.0, -7.0, 0.0),
        (2.0, 3.0, 0.0),
        (0.5, -2.0, 1e-5),
        (1.5, -2.0, 1e-4),
    ] {
        let got = cutscene_shake_cosine_interpolate(3.0, -7.0, x);
        assert!((got - want).abs() <= slack, "{x}: {got}");
    }
    // Between 2 and 4: the mean at a half within 1e-6, and again past 1, at 1.5, within 1e-5.
    for (x, slack) in [(0.5, 1e-6), (1.5, 1e-5)] {
        let got = cutscene_shake_cosine_interpolate(2.0, 4.0, x);
        assert!((got - 3.0).abs() < slack, "{x}: {got}");
    }
    let cos = f64::from(std::f32::consts::FRAC_PI_2).cos() as f32;
    assert_eq!(cutscene_shake_cosine_interpolate(1.0, -1.0, 0.5), cos);
}

/// CosineInterpolate (0x00A3C0C0) rounds the angle to float. The last angle rounds from 39530385 to 39530384.
#[test]
fn cosine_easing_uses_the_float_angle_even_outside_the_interval() {
    for (a, b, x, expected, slack) in [
        (0.0, 1.0, 0.25, 0.146_446_6, 1e-6),
        (1.0, 0.0, 0.25, 0.853_553_4, 1e-6),
        (0.0, 1.0, 12_582_912.0, 0.002_499_6, 1e-4),
    ] {
        let got = cutscene_shake_cosine_interpolate(a, b, x);
        assert!((got - expected).abs() < slack, "{x}: {got}");
    }
}

/// At 1 Hz, seed 7 gives the first coarse value and a quarter-cycle sample (0x00A3C1E0, 0x00A3C0C0).
#[test]
fn the_fractal_noise_reads_its_coarse_values_by_the_interpolation() {
    let table = noise(2.0, 7, 1.0, 1, false, 0.0, 0.0, 0.0, &mut Randoms::default()).expect("smooth");

    assert_eq!(table[0], -0.985_534_25);
    assert_eq!(table[25], -0.916_036_1);
}

fn make(duration: f32, seed: u32, freq: f32, correlated: bool, roughness: f32, octaves: usize, n: usize) -> Vec<f32> {
    fractal(
        &mut Randoms::default(),
        duration,
        seed,
        freq,
        correlated,
        roughness,
        octaves,
        n,
    )
}

/// The table has exactly `count` samples.
#[test]
fn the_table_holds_count_samples() {
    assert_eq!(make(2.0, 7, 1.0, false, 0.5, 2, 7).len(), 7);
    assert!(make(2.0, 7, 1.0, false, 0.5, 2, 0).is_empty());
}

/// Reference samples from MakeOctaveNoise (0x00A3C1E0), using the CRT draws scaled by FillRandom
/// (0x00A3C030) and the rounded angle of CosineInterpolate (0x00A3C0C0). The last octave is included.
#[test]
fn octave_samples_follow_frequency_persistence_and_smoothing() {
    // (duration, seed, Hz, smooth, persistence, last octave, sample count, index, expected)
    for (duration, seed, hz, smooth, persistence, last, count, at, expected) in [
        (2.0, 7, 1.0, false, 1.0, 0, 201, 0, -0.985_534_25),
        (2.0, 7, 1.0, false, 1.0, 1, 201, 0, -0.510_696_77),
        (2.0, 7, 1.0, false, 1.0, 1, 201, 100, -0.267_708_4),
        // At half a second the second octave has reached its next key.
        (2.0, 5, 1.0, false, 1.0, 1, 201, 50, 0.913_998_9),
        (1.0, 9, 0.1, false, 0.7, 3, 101, 0, -0.701_003_43),
        // Smoothing uses the original neighbours, including the extra coarse sample.
        (2.0, 3, 1.0, true, 0.0, 0, 201, 200, 0.468_230_25),
        (1.0, 4, 1.0, true, 0.0, 0, 151, 0, -0.508_423_1),
        (1.0, 4, 1.0, true, 0.0, 0, 151, 100, 0.193_456_84),
        (1.0, 4, 1.0, true, 0.0, 0, 151, 150, 0.176_740_32),
        (1.0, 4, 1.0, false, 0.0, 0, 101, 0, -0.987_487_44),
        (1.0, 4, 1.0, false, 0.0, 0, 101, 100, 0.928_769_8),
        // At 3 Hz the rounded period puts this just short of halfway between keys 1 and 2.
        (1.0, 8, 3.0, false, 0.0, 0, 101, 50, -0.232_337_45),
    ] {
        let table = make(duration, seed, hz, smooth, persistence, last, count);
        assert_eq!(
            table[at], expected,
            "seed {seed}, octave {last}, smooth {smooth}, sample {at}"
        );
    }
}

/// Each octave is reseeded from its own draw after srand(seed): the same arguments give the same table, another
/// seed another.
#[test]
fn each_octave_is_reseeded_from_the_seeds_draws() {
    let table = make(2.0, 11, 1.0, false, 1.0, 1, 201);
    assert_eq!(table, make(2.0, 11, 1.0, false, 1.0, 1, 201));
    assert_ne!(table, make(2.0, 12, 1.0, false, 1.0, 1, 201));
    assert_eq!(table[200], 0.366_466_28);
}

/// With one octave the persistence does nothing: octave 0's amplitude is 1.
#[test]
fn one_octave_ignores_the_persistence() {
    assert_eq!(
        make(2.0, 6, 4.0, true, 0.3, 0, 201),
        make(2.0, 6, 4.0, true, 0.9, 0, 201)
    );
}

/// The CRT's generator, written out: srand(seed), then each rand() as `x = x * 0x343FD + 0x269EC3`, bits 16 to 30.
fn crt(seed: u32) -> impl FnMut() -> u32 {
    let mut x = seed;
    move || {
        x = x.wrapping_mul(0x343FD).wrapping_add(0x269EC3);
        (x >> 16) & 0x7FFF
    }
}

/// `count` white values from srand(seed): rand() / 16383.5 - 1 (0x00A3C030).
fn crt_white(seed: u32, count: usize) -> Vec<f32> {
    let mut rand = crt(seed);
    (0..count).map(|_| (f64::from(rand()) / 16383.5 - 1.0) as f32).collect()
}

/// 0x00A3C53B..0x00A3C553: n = trunc(duration / DT) + 1 samples, DT the float 0.01 widened (the double at
/// 0x00B58D30, 0xBF847AE140000000, negated): 0.7 s is 70.0000004 of them, so 71 samples, where the decimal 0.01
/// would give 70.
#[test]
fn make_noise_0x00a3c530_has_a_sample_every_hundredth_and_one_more() {
    for (duration, n) in [(1.0, 101), (0.5, 51), (2.0, 201), (0.0, 1), (0.015, 2), (0.7, 71)] {
        for kind in [0, 1, 2] {
            let table = noise(duration, 3, 10.0, kind, false, 0.5, 0.0, 0.0, &mut Randoms::default()).expect("a table");
            assert_eq!(table.len(), n, "{duration} s, type {kind}");
        }
    }
}

/// 0x00A3C659, 0x00A3C66A: type 0, uncorrelated, is n white values from srand(seed).
#[test]
fn make_noise_0x00a3c530_type_0_is_white_from_the_seed() {
    assert_eq!(
        noise(1.0, 9, 10.0, 0, false, 0.5, 0.0, 0.0, &mut Randoms::default()),
        Some(crt_white(9, 101))
    );
    assert_eq!(
        noise(0.5, 1234, 3.0, 0, false, 0.0, 0.0, 0.0, &mut Randoms::default()),
        Some(crt_white(1234, 51))
    );
}

/// 0x00A3C674..0x00A3C6C9: correlated, n + 2m white values are filtered, m = max(1, trunc(1 / (0.01 f))). At
/// frequency 100, m is 1: two weights, exp(-1) on value k and 1 on value k + 1, the sum over 2.
#[test]
fn make_noise_0x00a3c530_type_0_correlated_is_the_filtered_white() {
    let white = crt_white(5, 101 + 2);
    let e = (-1.0f64).exp() as f32;
    let table = noise(1.0, 5, 100.0, 0, true, 0.0, 0.0, 0.0, &mut Randoms::default()).expect("correlated");
    assert_eq!(table.len(), 101);
    for (k, got) in table.iter().enumerate() {
        assert_eq!(*got, (e * white[k] + white[k + 1]) / 2.0, "sample {k}");
    }
    // Past 100 Hz, 1 / (0.01 f) truncates to 0, and m is held at 1.
    assert_eq!(
        noise(1.0, 5, 1000.0, 0, true, 0.0, 0.0, 0.0, &mut Randoms::default()),
        Some(table)
    );
}

/// 0x00A3C61F..0x00A3C645: type 1 is one octave with roughness 0: the coarse values of the octave seeded by the
/// first draw after srand(seed), sample 0 the first of them. The call passes 0 octaves (0x00A3C633) and the
/// constant 0 as the roughness (FLDZ at 0x00A3C635) in place of the action's, so two roughnesses give the same
/// table.
#[test]
fn make_noise_0x00a3c530_type_1_is_one_octave_ignoring_the_roughness() {
    let table = noise(2.0, 7, 1.0, 1, false, 0.3, 0.0, 0.0, &mut Randoms::default()).expect("smooth");
    let octave_seed = crt(7)();
    assert_eq!(table[0], crt_white(octave_seed, 1)[0]);
    // At 1 Hz sample 100 is on coarse value 1.
    assert_eq!(table[100], crt_white(octave_seed, 2)[1]);
    assert_eq!(
        Some(table),
        noise(2.0, 7, 1.0, 1, false, 0.9, 0.0, 0.0, &mut Randoms::default())
    );
}

/// 0x00A3C597..0x00A3C612: type 2 is the same octave noise with more octaves and the action's roughness: with
/// roughness 0 every octave past the first adds nothing and it is type 1; with a roughness they add.
#[test]
fn make_noise_0x00a3c530_type_2_is_the_octave_noise_with_the_roughness() {
    let one = noise(2.0, 7, 1.0, 1, false, 0.0, 0.0, 0.0, &mut Randoms::default());
    assert_eq!(
        noise(2.0, 7, 1.0, 2, false, 0.0, 0.0, 0.0, &mut Randoms::default()),
        one
    );
    assert_ne!(
        noise(2.0, 7, 1.0, 2, false, 0.5, 0.0, 0.0, &mut Randoms::default()),
        one
    );
}

/// MakeNoise (0x00A3C530) stores both logs as floats and clamps the octave count after truncation.
#[test]
fn octave_count_uses_rounded_logs_and_clamps_to_three_through_one_hundred() {
    for (hz, expected) in [
        (12.5, 4),
        (12.500_001, 4),
        (1.0, 7),
        (0.1, 10),
        (25.0, 3),
        (50.0, 3),
        (1000.0, 3),
        (1e-30, 100),
        (0.0, 3),
        (-1.0, 3),
    ] {
        assert_eq!(octave_count(hz), expected, "{hz} Hz");
    }
}

/// MakeNoise (0x00A3C530) uses a one-sample half width for a short or unrepresentable period.
#[test]
fn correlated_half_width_is_at_least_one_sample() {
    for (hz, expected) in [
        (1.0, 100),
        (3.0, 33),
        (50.0, 2),
        (100.0, 1),
        (1000.0, 1),
        (0.0, 1),
        (1e-12, 1),
        (-5.0, 1),
    ] {
        assert_eq!(correlated_half_width(hz), expected, "{hz} Hz");
    }
    assert_eq!(
        noise(1.0, 5, 0.0, 0, true, 0.0, 0.0, 0.0, &mut Randoms::default()),
        noise(1.0, 5, 100.0, 0, true, 0.0, 0.0, 0.0, &mut Randoms::default())
    );
}

/// 0x00A3C6F5..0x00A3C816: sample k is multiplied by float(k x 0.01) / rampIn while k x 0.01 (the double) is under
/// rampIn. With a ramp of 0.05 that is samples 0 to 5, for 5 x 0.01 is 0.0499999988, under the float 0.05's
/// 0.0500000007.
#[test]
fn make_noise_0x00a3c530_ramps_in_over_its_first_samples() {
    let white = crt_white(2, 101);
    let table = noise(1.0, 2, 10.0, 0, false, 0.0, 0.05, 0.0, &mut Randoms::default()).expect("white");
    for k in 0..=5 {
        assert_eq!(table[k], (k as f64 * DT) as f32 / 0.05 * white[k], "sample {k}");
    }
    assert_eq!(table[6..], white[6..]);
}

/// 0x00A3C831..0x00A3C977: from the end, while k x 0.01 > duration - rampOut, sample k is multiplied by
/// float((duration - float(k x 0.01)) / rampOut), the difference not rounded first. A ramp of 0.6 over a second.
#[test]
fn make_noise_0x00a3c530_ramps_out_over_its_last_samples() {
    let white = crt_white(2, 101);
    let table = noise(1.0, 2, 10.0, 0, false, 0.0, 0.0, 0.6, &mut Randoms::default()).expect("white");
    let from = 1.0 - f64::from(0.6f32);
    for (k, (got, v)) in table.iter().zip(&white).enumerate() {
        let at = k as f64 * DT;
        let want = if at > from {
            ((1.0 - f64::from(at as f32)) / f64::from(0.6f32)) as f32 * v
        } else {
            *v
        };
        assert_eq!(*got, want, "sample {k}");
    }
    assert_eq!(table[100], 0.0, "the last sample is at the run's end");
    assert_eq!(table[39], white[39]);
}

/// 0x00A3C7FA..0x00A3C816, 0x00A3C977: a ramp longer than the run stops at the table's end: every sample is ramped,
/// and no more. Three samples (0.025 s) under ramps of half a second.
#[test]
fn make_noise_0x00a3c530_a_ramp_longer_than_the_run_stops_at_the_tables_end() {
    let white = crt_white(8, 3);
    let ramped_in = noise(0.025, 8, 10.0, 0, false, 0.0, 0.5, 0.0, &mut Randoms::default()).expect("white");
    let ramped_out = noise(0.025, 8, 10.0, 0, false, 0.0, 0.0, 0.5, &mut Randoms::default()).expect("white");
    assert_eq!((ramped_in.len(), ramped_out.len()), (3, 3));
    for k in 0..3 {
        let at = (k as f64 * DT) as f32;
        assert_eq!(ramped_in[k], at / 0.5 * white[k], "in, sample {k}");
        let out = ((f64::from(0.025f32) - f64::from(at)) / 0.5) as f32;
        assert_eq!(ramped_out[k], out * white[k], "out, sample {k}");
    }
}

/// The ramp in is applied first, then the ramp out: a sample under both carries both factors, each rounded as
/// stored.
#[test]
fn make_noise_0x00a3c530_a_sample_under_both_ramps_takes_both() {
    let white = crt_white(4, 101);
    let table = noise(1.0, 4, 10.0, 0, false, 0.0, 0.7, 0.7, &mut Randoms::default()).expect("white");
    let k = 50;
    let at = (k as f64 * DT) as f32;
    let ramped_in = at / 0.7 * white[k];
    let want = ((1.0 - f64::from(at)) / f64::from(0.7f32)) as f32 * ramped_in;
    assert_eq!(table[k], want);
}

/// 0x00A3C6E8, 0x00A3C822: a ramp is applied only above the double 0.001. 0.0009 leaves the noise; the float 0.001
/// is 0.00100000005, above it, so it ramps sample 0 (at 0 s) to 0 and the last (at the end) to 0.
#[test]
fn make_noise_0x00a3c530_a_ramp_of_a_thousandth_or_less_does_nothing() {
    let white = crt_white(6, 101);
    assert_eq!(
        noise(1.0, 6, 10.0, 0, false, 0.0, 0.0009, 0.0009, &mut Randoms::default()),
        Some(white.clone())
    );
    assert_eq!(
        noise(1.0, 6, 10.0, 0, false, 0.0, 0.0, 0.0, &mut Randoms::default()),
        Some(white.clone())
    );
    let table = noise(1.0, 6, 10.0, 0, false, 0.0, 0.001, 0.001, &mut Randoms::default()).expect("white");
    assert_eq!((table[0], table[100]), (0.0, 0.0));
    assert_eq!(table[1..100], white[1..100]);
}

/// A white shake: seed 7, frequency 10, no ramps.
fn white_shake() -> ShakeNoise {
    ShakeNoise {
        seed: 7,
        frequency: 10.0,
        ..Default::default()
    }
}

/// 0x007DAB6E: the table list is resized to the curve count, one table a curve, whatever their number.
#[test]
fn action_shake_0x007da990_makes_one_table_for_each_curve() {
    for curves in [0, 1, 3, 4] {
        let tables = action_shake(2.0, 3.0, curves, &white_shake(), &mut Randoms::default(), |_, _| 1.0);
        assert_eq!(tables.len(), curves);
        assert!(tables.iter().all(|t| t.len() == 101));
    }
}

/// 0x007DABEF: every table is the noise remade from the same seed over stop - start; with every curve 1 they are
/// all it.
#[test]
fn action_shake_0x007da990_every_table_is_the_same_noise_over_the_actions_run() {
    let shake = ShakeNoise {
        seed: 5,
        frequency: 4.0,
        noise_type: 2,
        correlated: true,
        roughness: 0.5,
        ramp_in: 0.2,
        ramp_out: 0.3,
    };
    let want = noise(1.0, 5, 4.0, 2, true, 0.5, 0.2, 0.3, &mut Randoms::default()).expect("fractal");
    let tables = action_shake(2.0, 3.0, 3, &shake, &mut Randoms::default(), |_, _| 1.0);
    assert_eq!(tables.len(), 3);
    for table in &tables {
        assert_eq!(table, &want);
    }
}

/// 0x007DAC22..0x007DAC4E: sample k is multiplied, as a float, by the curve read at float(k x 0.01) into the action
/// (which `EvalCurve` 0x007D30B0 adds to the start).
#[test]
fn action_shake_0x007da990_multiplies_sample_k_by_the_curve_at_k_hundredths() {
    let base = crt_white(7, 101);
    let tables = action_shake(2.0, 3.0, 1, &white_shake(), &mut Randoms::default(), |_, local| local);
    for (k, (got, v)) in tables[0].iter().zip(&base).enumerate() {
        assert_eq!(*got, v * (k as f64 * DT) as f32, "sample {k}");
    }
    assert_eq!(tables[0][0], 0.0);
}

/// 0x007DAC40: `EvalCurve(curveIndex, ..)`: table i is shaped by curve i and by no other.
#[test]
fn action_shake_0x007da990_table_i_is_shaped_by_curve_i() {
    let base = crt_white(7, 101);
    let tables = action_shake(2.0, 3.0, 3, &white_shake(), &mut Randoms::default(), |i, _| {
        [2.0, 0.0, -0.5][i]
    });
    for (table, scale) in tables.iter().zip([2.0f32, 0.0, -0.5]) {
        let want: Vec<f32> = base.iter().map(|v| v * scale).collect();
        assert_eq!(table, &want);
    }
}

/// 0x007D0ED0 reads tables 0 to 2 where there are three or more: a fourth curve's table is never read.
#[test]
fn a_shake_of_four_curves_is_read_from_its_first_three_tables() {
    let tables = action_shake(2.0, 3.0, 4, &white_shake(), &mut Randoms::default(), |i, _| {
        (i + 1) as f32
    });
    let base = crt_white(7, 101);
    assert_eq!(
        sample(&tables, 0.25),
        Some(Vec3::new(base[25], base[25] * 2.0, base[25] * 3.0))
    );
}

/// 0x007D0ED0's `2 < count`: a shake of fewer than three curves has fewer tables and gives nothing.
#[test]
fn a_shake_of_fewer_than_three_curves_gives_nothing() {
    let tables = action_shake(2.0, 3.0, 2, &white_shake(), &mut Randoms::default(), |_, _| 1.0);
    assert_eq!(tables.len(), 2);
    assert_eq!(sample(&tables, 0.25), None);
}

/// A read samples the table at trunc(local / 0.01), and past its end the last sample.
#[test]
fn a_sample_is_the_table_entry_with_no_interpolation() {
    let tables = [vec![1.0, 2.0, 3.0], vec![4.0, 5.0, 6.0], vec![7.0, 8.0, 9.0]];
    assert_eq!(sample(&tables, 0.015), Some(Vec3::new(2.0, 5.0, 8.0)));
    assert_eq!(sample(&tables, 5.0), Some(Vec3::new(3.0, 6.0, 9.0)));
    assert_eq!(sample(&tables[..2], 0.0), None);
}

/// The shake's noise draws the process's CRT stream, not one of its own: made from a stream anywhere, it is the
/// same table (each type reseeds first: `srand` at 0x00A3C659 for a type 0, 0x00A3C1EB and 0x00A3C268 for types 1
/// and 2), and it leaves the stream where its last draw (`rand` 0x008E6A8E, 0x00A3C041) leaves it, which the next
/// caller of `rand` takes up. A type the exe makes nothing of leaves the stream as it was.
#[test]
fn make_noise_0x00a3c530_reseeds_and_draws_the_crt_stream() {
    let mut fresh = Randoms::default();
    let mut busy = Randoms::default();
    for _ in 0..17 {
        busy.crt_rand();
    }
    for kind in [0, 1, 2] {
        let (mut a, mut b) = (fresh, busy);
        assert_eq!(
            noise(1.0, 9, 10.0, kind, false, 0.5, 0.0, 0.0, &mut a),
            noise(1.0, 9, 10.0, kind, false, 0.5, 0.0, 0.0, &mut b),
            "type {kind}: the seed alone decides the table"
        );
        assert_eq!(a, b, "type {kind}: the stream is left where the seed's draws leave it");
    }
    // Type 0, uncorrelated: srand(9), then 101 draws; the stream's next draw is the 102nd of srand(9).
    let mut after = Randoms::default();
    noise(1.0, 9, 10.0, 0, false, 0.5, 0.0, 0.0, &mut after);
    let mut want = crt(9);
    for _ in 0..101 {
        want();
    }
    assert_eq!(after.crt_rand(), want());
    let before = fresh;
    assert!(noise(1.0, 9, 10.0, 3, false, 0.5, 0.0, 0.0, &mut fresh).is_none());
    assert_eq!(fresh, before, "a type of no table draws nothing");
}

/// 0x007DAB73..0x007DABEF: the constructor makes the noise once for each curve, each call reseeding the CRT stream
/// with the same seed: the stream after it is the stream after one noise, whatever the curves; with no curves no
/// noise is made and the stream is untouched.
#[test]
fn action_shake_0x007da990_leaves_the_crt_stream_as_one_noise_does() {
    let mut one = Randoms::default();
    noise(1.0, 7, 10.0, 0, false, 0.0, 0.0, 0.0, &mut one);
    for curves in [1, 3] {
        let mut random = Randoms::default();
        action_shake(2.0, 3.0, curves, &white_shake(), &mut random, |_, _| 1.0);
        assert_eq!(random, one, "{curves} curves");
    }
    let mut untouched = Randoms::default();
    untouched.crt_rand();
    let before = untouched;
    action_shake(2.0, 3.0, 0, &white_shake(), &mut untouched, |_, _| 1.0);
    assert_eq!(untouched, before);
}
