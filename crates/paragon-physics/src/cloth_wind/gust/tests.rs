use super::*;

fn block() -> ClothWindBlock {
    // Redcliffe's (lak200d_13380.wnd, read with ghilana): response 10, limit 7, strength 0, gusts of 2 for 0.1 to
    // 0.2 s every 0.1 to 0.2 s, direction change 0.15, axis ratio (1, 1, 0.2), the wind (-0.877, -0.481, 0).
    ClothWindBlock {
        response: 10.0,
        response_limit: 7.0,
        strength: 0.0,
        gust_strength: [2.0, 2.0],
        gust_duration: [0.1, 0.2],
        gust_interval: [0.1, 0.2],
        gust_direction_change: 0.15,
        gust_axis_ratio: [1.0, 1.0, 0.2],
        world_strength: 1.0,
        world_direction: [-0.877, -0.481, 0.0],
    }
}

/// A train whose channels stand at these currents (and targets elsewhere).
fn train_at(axes: [f32; 3], strength: f32) -> GustTrain {
    let mut train = GustTrain::new(block());
    for (channel, value) in train.axes.iter_mut().zip(axes) {
        channel.current = value;
        channel.target = 100.0;
    }
    train.strength.current = strength;
    train.strength.target = 100.0;
    train
}

// GetWindVector 0x005865B0 uses currents only. A short direction stays short.
#[test]
fn wind_uses_smoothed_axes_and_strength_without_renormalizing() {
    for (axes, strength, expected) in [
        ([0.3, -0.7, 1.9], 2.5, [0.75, -1.75, 4.75]),
        ([0., 1., 0.], 3., [0., 3., 0.]),
        ([0.3, 0.4, 0.], 2., [0.6, 0.8, 0.]),
    ] {
        let mut train = train_at(axes, strength);
        assert_eq!(train.get_wind_vector().to_array(), expected);
        for channel in &mut train.axes {
            channel.target = -50.;
        }
        train.strength.target = 0.;
        assert_eq!(train.get_wind_vector().to_array(), expected);
    }
}

// RandomFloatInRange 0x00586770. The 15-bit draw is stored at 0x0058679A,
// then the x87 interpolation rounds once. The last two seeds give 0 and 32767.
#[test]
fn range_draws_cover_fractional_reversed_and_endpoint_values() {
    for (seed, range, expected) in [
        (1, [0., 1.], 0x3aa4_0148),
        (12345, [0., 1.], 0x3e6d_01da),
        (0xdead_beef, [0., 1.], 0x3f0f_431f),
        (1, [0.1, 0.7], 0x3dce_566a),
        (777, [0.1, 0.7], 0x3e16_aec7),
        (0x1234_5678, [0.1, 0.7], 0x3eaf_c9c6),
        (1, [0.7, 0.1], 0x3f33_01ff),
        (99, [0.7, 0.1], 0x3f31_81fc),
        (0xcafe_f00d, [0.7, 0.1], 0x3f04_4e08),
        (0xa170_f641, [0.1, 0.2], 0x3dcc_cccd),
        (0xf01b_f641, [0.1, 0.2], 0x3e4c_cccd),
    ] {
        assert_eq!(
            ClothRandom(seed).random_float_in_range(range).to_bits(),
            expected,
            "seed {seed:#x}"
        );
    }
}

// 0x00586771–0x00586781 advances once per call. Seed 1 gives 41 then 18467.
#[test]
fn consecutive_ranges_consume_consecutive_draws() {
    let mut random = ClothRandom(1);
    assert_eq!(random.random_float_in_range([0., 1.]).to_bits(), 0x3aa4_0148);
    assert_eq!(random.0, 0x0029_e2c0);
    assert_eq!(random.random_float_in_range([3., 5.]).to_bits(), 0x4084_11c8);
    assert_eq!(random.0, 0xc823_f683);
}

#[test]
fn redcliffe_blows_only_in_gusts() {
    let mut train = GustTrain::new(block());
    let mut random = ClothRandom::default();
    let mut most = 0.0f32;
    for _ in 0..600 {
        train.update(1.0 / 60.0, &mut random);
        most = most.max(train.get_wind_vector().length());
    }
    // The base is the level's strength times the block's, 0: only the gusts move it, and the smoothing keeps them
    // below the gust's own strength.
    assert!(most > 0.1 && most <= 2.05, "{most}");
    assert_eq!(train.base_strength, 0.0);
}

/// 0x00586712-0x0058672F: the base direction is the gust offset plus the world's direction, normalised.
#[test]
fn the_base_direction_is_the_offset_plus_the_worlds_normalised() {
    let mut train = GustTrain::new(block());
    train.offset = Vec3::new(0.0, 0.0, 2.0);
    train.sample_world_wind();
    assert!((train.direction - Vec3::new(-0.392_187_06, -0.215_099_19, 0.894_383_3)).length() < 1e-6);
}

/// `Vector3::Normalized` (0x00451A30): a sum of squared length 1e-6 or less is (1, 0, 0), not zero.
#[test]
fn a_vanishing_wind_points_along_x() {
    for way in [[0.0, 0.0, 0.0], [0.0, 0.0, 5e-4]] {
        let mut train = GustTrain::new(ClothWindBlock {
            world_direction: way,
            ..block()
        });
        train.direction = Vec3::new(0.0, 1.0, 0.0);
        train.sample_world_wind();
        assert_eq!(train.direction, Vec3::X, "{way:?}");
        assert_eq!(
            [train.axes[0].target, train.axes[1].target, train.axes[2].target],
            [1.0, 0.0, 0.0]
        );
    }
}

/// 0x00586732-0x00586749: the direction's x, y and z become the three channels' targets; their currents stay.
#[test]
fn the_direction_becomes_the_channels_targets_only() {
    let mut train = GustTrain::new(ClothWindBlock {
        world_direction: [0.0, 3.0, 4.0],
        ..block()
    });
    for (i, channel) in train.axes.iter_mut().enumerate() {
        channel.current = i as f32 + 0.5;
    }
    train.sample_world_wind();
    let targets = train.axes.map(|c| c.target);
    let currents = train.axes.map(|c| c.current);
    assert!((targets[0]).abs() < 1e-6 && (targets[1] - 0.6).abs() < 1e-6 && (targets[2] - 0.8).abs() < 1e-6);
    assert_eq!(currents, [0.5, 1.5, 2.5]);
}

// Constructor 0x005867C0 and Reset 0x005864E0. The first positive update
// starts a gust before the first channel step.
#[test]
fn reset_wind_starts_with_a_gust() {
    let mut train = GustTrain::new(block());
    assert_eq!(train.get_wind_vector(), Vec3::ZERO);
    train.update(0.016, &mut ClothRandom(1));
    assert!(train.in_gust);
    assert_eq!(train.extra, 2.);
    assert_eq!(train.strength.current, 0.320_000_02);
}

/// `Reset` (0x0058651C): the sample countdown is 0, so a first update with a positive dt samples the level, and an
/// update over no time neither samples nor draws.
#[test]
fn a_new_wind_samples_on_its_first_step() {
    let mut still = GustTrain::new(block());
    let mut random = ClothRandom(7);
    still.update(0.0, &mut random);
    assert_eq!(still.sample_in, 0.0);
    assert_eq!(still.direction, Vec3::ZERO);
    assert_eq!(random.0, 7);
    assert_eq!(still.get_wind_vector(), Vec3::ZERO);

    let mut train = GustTrain::new(ClothWindBlock {
        strength: 2.0,
        world_strength: 3.0,
        ..block()
    });
    train.update(0.016, &mut ClothRandom::default());
    assert_eq!(train.sample_in, 10_000.0);
    assert_eq!(train.base_strength, 6.0);
    assert!((train.direction - Vec3::new(-0.876_785_16, -0.480_882_2, 0.)).length() < 1e-6);
}

/// 0x0095BA40 and `ClothWindChannel::Reset` (0x005863E9-0x005863EE): no last step or dt, so the first step of a
/// new wind is taken whole, not held to the response limit.
#[test]
fn a_new_wind_takes_its_first_step_whole() {
    let mut train = GustTrain::new(ClothWindBlock {
        strength: 100.0,
        world_strength: 1.0,
        ..block()
    });
    train.update(0.016, &mut ClothRandom::default());
    // The target is the base 100 plus the gust's 2; a held step would be 7 * 0.016.
    let whole = 16.320_002;
    assert_eq!(train.strength.current, whole);
    assert_eq!((train.strength.last_step, train.strength.last_dt), (whole, 0.016));
}

/// `ClothWind::Update` (0x00586850) samples before it starts the first gust: the gust turns the sampled direction.
#[test]
fn the_first_gust_turns_the_sampled_direction() {
    let mut train = GustTrain::new(ClothWindBlock {
        world_direction: [0.0, 1.0, 0.0],
        ..block()
    });
    train.update(0.016, &mut ClothRandom(1));
    assert_eq!(train.direction, Vec3::Y);
    assert_eq!(targets_of(&train), [0.034_214_053, 0.999_109_57, -0.024_687_426]);
}

fn targets_of(train: &GustTrain) -> [f32; 3] {
    [train.axes[0].target, train.axes[1].target, train.axes[2].target]
}

/// A train that has sampled the level and will not sample again for a while.
fn sampled(block: ClothWindBlock) -> GustTrain {
    let mut train = GustTrain::new(block);
    train.sample_world_wind();
    train.sample_in = 100.0;
    train
}

/// 0x00586883-0x005868AB: the countdown goes down by dt; only below 0 is the level sampled and the countdown
/// restarted; at 0 or NaN nothing is sampled.
#[test]
fn the_level_is_sampled_only_below_zero() {
    let mut train = GustTrain::new(block());
    let mut random = ClothRandom::default();
    // No gust, so no offset joins the sample.
    train.left = 100.0;
    train.sample_in = 0.5;
    train.update(0.5, &mut random);
    assert_eq!(train.sample_in, 0.0);
    assert_eq!(train.direction, Vec3::ZERO);
    train.update(0.25, &mut random);
    assert_eq!(train.sample_in, 10_000.0);
    assert_eq!(train.direction.to_array(), [-0.876_785_16, -0.480_882_2, 0.]);

    let mut train = GustTrain::new(block());
    train.sample_in = f32::NAN;
    train.update(0.25, &mut random);
    assert_eq!(train.direction, Vec3::ZERO);
    assert!(train.sample_in.is_nan());
}

/// 0x005868B4-0x005868BC: time left of exactly 0 or NaN ends nothing: no draw, no switch, the targets kept.
#[test]
fn a_gust_ends_only_below_zero() {
    for left in [0.5, f32::NAN] {
        let mut train = sampled(block());
        train.left = left;
        let mut random = ClothRandom(7);
        train.update(0.5, &mut random);
        assert_eq!(random.0, 7);
        assert!(!train.in_gust);
        assert_eq!((train.extra, train.offset), (0.0, Vec3::ZERO));
        assert_eq!(targets_of(&train), train.direction.to_array());
    }
}

/// 0x005868CD-0x0058690F: a gust's end zeroes the extra and the offset, turns the targets back to the base
/// direction and draws the calm's length from the interval, one draw.
#[test]
fn a_gust_ends_in_a_calm() {
    let block = ClothWindBlock {
        gust_interval: [0.3, 0.9],
        ..block()
    };
    let mut train = sampled(block);
    train.in_gust = true;
    train.extra = 5.0;
    train.offset = Vec3::new(1.0, 2.0, 3.0);
    for channel in &mut train.axes {
        channel.target = 9.0;
    }
    let mut random = ClothRandom(7);
    train.update(0.01, &mut random);
    assert_eq!(random.0, 0x003d_7aae);
    assert_eq!(train.left, 0.301_117);
    assert!(!train.in_gust);
    assert_eq!((train.extra, train.offset), (0.0, Vec3::ZERO));
    assert_eq!(targets_of(&train), train.direction.to_array());
}

/// 0x00586919-0x00586945: a calm's end draws the gust's strength, then its length, and is in a gust.
#[test]
fn a_calm_ends_in_a_gust() {
    let block = ClothWindBlock {
        gust_strength: [1.0, 3.0],
        gust_duration: [0.3, 0.9],
        ..block()
    };
    let mut train = sampled(block);
    let mut random = ClothRandom(7);
    train.update(0.01, &mut random);
    assert_eq!(train.extra, 1.003_723_3);
    assert_eq!(train.left, 0.619_016_05);
    assert!(train.in_gust);
    // Seed 7 draws 61, 17422, then three more for the direction.
    assert_eq!(random.0, 0xbca1_51d2);
}

/// 0x0058694D-0x005869F2: the third draw times the ratio's x, the second its y, the first its z, each draw
/// `r * 2/32767 - 1` rounded once.
#[test]
fn the_gust_direction_takes_the_draws_backwards() {
    let ratio = [1.0, 0.5, 0.2];
    let block = ClothWindBlock {
        gust_axis_ratio: ratio,
        gust_direction_change: 1.0,
        ..block()
    };
    let mut train = sampled(block);
    train.update(0.01, &mut ClothRandom(7));
    // Seed 7: after strength and duration, draws 15215, 7040, 15521 go to z, y, x.
    assert_eq!(train.offset.to_array(), [-0.181_332_92, -0.982_193_65, -0.049_133_334]);
}

// 0x0058694D–0x00586A4A. Exercise the full weighted vector with a known stream,
// independently of the default seed used by the host.
#[test]
fn wind_gust_direction_uses_axis_ratios_and_reverse_random_draw_order() {
    let mut train = GustTrain::new(ClothWindBlock {
        response: 20.,
        strength: 2.,
        world_strength: 3.,
        world_direction: [0., 4., 0.],
        gust_strength: [2.; 2],
        gust_axis_ratio: [1., 2., 3.],
        gust_direction_change: 0.5,
        ..Default::default()
    });
    train.update(0.05, &mut ClothRandom(1));
    let expected = Vec3::new(0.227_702_35, 7.607_52, -2.464_507);
    assert!((train.get_wind_vector() - expected).length() < 2e-5);
}

/// 0x00586A02-0x00586A2F: the offset is the normalised vector ((1, 0, 0) when too short) times the direction
/// change, kept scaled: the next sample adds the scaled offset.
#[test]
fn the_offset_is_kept_scaled() {
    let block = ClothWindBlock {
        gust_axis_ratio: [0.0, 0.0, 0.0],
        gust_direction_change: 0.5,
        world_direction: [0.0, 1.0, 0.0],
        ..block()
    };
    let mut train = sampled(block);
    train.update(0.01, &mut ClothRandom(7));
    assert_eq!(train.offset, Vec3::new(0.5, 0.0, 0.0));
    train.sample_world_wind();
    assert_eq!(train.direction.to_array(), [0.447_213_6, 0.894_427_2, 0.]);
}

/// 0x00586A32-0x00586A79: the targets are the base direction plus the offset, normalised by `Vector3::Normalized`:
/// a sum that vanishes gives (1, 0, 0).
#[test]
fn the_gust_targets_are_the_turned_direction() {
    let block = ClothWindBlock {
        gust_axis_ratio: [0.0, 0.0, 0.0],
        gust_direction_change: 1.0,
        world_direction: [-1.0, 0.0, 0.0],
        ..block()
    };
    let mut train = sampled(block);
    assert_eq!(train.direction, -Vec3::X);
    train.update(0.01, &mut ClothRandom(7));
    assert_eq!(train.offset, Vec3::X);
    assert_eq!(targets_of(&train), [1.0, 0.0, 0.0]);
}

/// 0x00586A86-0x00586A95: the strength's target is the extra plus the base strength, every update.
#[test]
fn the_strength_target_is_the_extra_plus_the_base() {
    let mut train = GustTrain::new(ClothWindBlock {
        strength: 2.0,
        world_strength: 3.0,
        gust_strength: [1.5, 1.5],
        ..block()
    });
    let mut random = ClothRandom::default();
    train.update(0.01, &mut random);
    assert_eq!(train.strength.target, 7.5);
    train.left = 1.0;
    train.extra = 0.25;
    train.update(0.01, &mut random);
    assert_eq!(train.strength.target, 6.25);
}

/// 0x00586AAB-0x00586B11: all four channels advance by the update's dt with the block's response and limit.
#[test]
fn every_channel_advances_by_the_updates_dt() {
    let mut train = sampled(ClothWindBlock {
        strength: 2.0,
        world_strength: 3.0,
        response: 4.0,
        response_limit: 0.0,
        ..block()
    });
    train.left = 1.0;
    train.update(0.02, &mut ClothRandom(7));
    assert_eq!(train.strength.current, 0.48);
    assert_eq!(train.axes.map(|c| c.current), [-0.070_142_81, -0.038_470_575, 0.]);
    // A limit of 0 keeps no last step (`ClothWindChannel::Advance` 0x005862B0); the block's limit is passed.
    assert_eq!(train.strength.last_dt, 0.0);
}

/// RandomFloatInRange 0x00586770 advances the zero-initialized ClothWindRandomSeed at 0x00C32238.
#[test]
fn geometry_proof_cloth_first_draw_starts_from_zero() {
    let mut rng = ClothRandom::default();
    assert_eq!(rng.random_float_in_range([0.0, 1.0]), 38.0 * (1.0 / 32767.0));
}
