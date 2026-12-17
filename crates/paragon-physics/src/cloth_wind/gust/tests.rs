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

/// 0x005865B0-0x005865DD: each axis's current times the strength's current, one float product each.
#[test]
fn the_wind_is_each_axis_times_the_strength() {
    let train = train_at([0.3, -0.7, 1.9], 2.5);
    assert_eq!(train.get_wind_vector(), Vec3::new(0.3 * 2.5, -0.7 * 2.5, 1.9 * 2.5));
}

/// 0x005865B0-0x005865DD: the targets are never read; a target the current has not reached does not show.
#[test]
fn the_targets_do_not_show() {
    let mut train = train_at([0.0, 1.0, 0.0], 3.0);
    let before = train.get_wind_vector();
    for channel in &mut train.axes {
        channel.target = -50.0;
    }
    train.strength.target = 0.0;
    assert_eq!(train.get_wind_vector(), before);
    assert_eq!(before, Vec3::new(0.0, 3.0, 0.0));
}

/// 0x005865B0-0x005865DD: the direction is not renormalised; a short direction gives a short wind.
#[test]
fn the_direction_is_not_renormalised() {
    let train = train_at([0.3, 0.4, 0.0], 2.0);
    let wind = train.get_wind_vector();
    assert_eq!(wind, Vec3::new(0.3 * 2.0, 0.4 * 2.0, 0.0));
    assert!((wind.length() - 1.0).abs() < 1e-6, "{wind:?}");
}

/// MSVC's `rand` step (0x00586776-0x0058677C).
fn next_seed(seed: u32) -> u32 {
    seed.wrapping_mul(0x343FD).wrapping_add(0x269EC3)
}

/// The seed whose next step is `next`: the step undone with the multiplier's inverse mod 2^32.
fn seed_before(next: u32) -> u32 {
    let mut inverse: u32 = 0x343FD;
    for _ in 0..5 {
        inverse = inverse.wrapping_mul(2u32.wrapping_sub(0x343FD_u32.wrapping_mul(inverse)));
    }
    next.wrapping_sub(0x269EC3).wrapping_mul(inverse)
}

/// 0x00586791-0x0058679A: the 15 bits of `seed` times 1/32767 in double, kept as a float.
fn unit_of(seed: u32) -> f32 {
    (f64::from((seed >> 16) & 0x7FFF) * paragon_math::random::UNIT_SCALE) as f32
}

/// 0x00586771-0x00586781: each call steps the stream once.
#[test]
fn each_draw_steps_the_stream_once() {
    let mut random = ClothRandom(1);
    random.random_float_in_range([0.0, 1.0]);
    assert_eq!(random.0, next_seed(1));
    random.random_float_in_range([3.0, 5.0]);
    assert_eq!(random.0, next_seed(next_seed(1)));
}

/// 0x00586786-0x0058679A: the draw is bits 16-30 of the new seed times 1/32767, kept as a float.
#[test]
fn the_draw_is_fifteen_bits_over_32767() {
    for seed in [1u32, 12345, 0xDEAD_BEEF] {
        let mut random = ClothRandom(seed);
        assert_eq!(random.random_float_in_range([0.0, 1.0]), unit_of(next_seed(seed)));
    }
}

/// 0x0058679D-0x005867B0: `(hi - lo) * unit + lo`, rounded to a float once.
#[test]
fn the_range_is_lerped_and_rounded_once() {
    for seed in [1u32, 777, 0x1234_5678] {
        let (lo, hi) = (0.1f32, 0.7f32);
        let unit = unit_of(next_seed(seed));
        let wide = ((f64::from(hi) - f64::from(lo)) * f64::from(unit) + f64::from(lo)) as f32;
        assert_eq!(ClothRandom(seed).random_float_in_range([lo, hi]), wide);
    }
}

/// A draw of 0 gives `lo` exactly; a draw of 0x7FFF gives `hi`.
#[test]
fn the_ends_are_reached() {
    let at_zero = seed_before(0);
    let at_top = seed_before(0x7FFF << 16);
    assert_eq!(next_seed(at_zero), 0);
    assert_eq!(next_seed(at_top) >> 16, 0x7FFF);
    assert_eq!(ClothRandom(at_zero).random_float_in_range([0.1, 0.2]), 0.1);
    assert_eq!(ClothRandom(at_top).random_float_in_range([0.1, 0.2]), 0.2);
}

/// Bounds high first are no error: the same formula lands between them.
#[test]
fn reversed_bounds_land_between() {
    for seed in [1u32, 99, 0xCAFE_F00D] {
        let unit = unit_of(next_seed(seed));
        let got = ClothRandom(seed).random_float_in_range([0.7, 0.1]);
        let wide = ((f64::from(0.1f32) - f64::from(0.7f32)) * f64::from(unit) + f64::from(0.7f32)) as f32;
        assert_eq!(got, wide);
        assert!((0.1..=0.7).contains(&got), "{got}");
    }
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
    let sum = Vec3::new(-0.877, -0.481, 2.0);
    let k = 1.0 / sum.length_squared().sqrt();
    assert!((train.direction - sum * k).length() < 1e-6, "{:?}", train.direction);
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

/// 0x00586701, 0x00586755-0x0058675B: the base strength is the world's strength times the block's.
#[test]
fn the_base_strength_is_the_worlds_times_the_blocks() {
    let mut train = GustTrain::new(ClothWindBlock {
        strength: 2.0,
        world_strength: 3.0,
        ..block()
    });
    train.sample_world_wind();
    assert_eq!(train.base_strength, 6.0);
}

/// `ClothWind::ClothWind` (0x005867C0, 0x0095BA40) and its `Reset` (0x00586525-0x0058655A): all four channels'
/// targets and currents are 0, so a new wind blows nothing.
#[test]
fn a_new_wind_blows_nothing() {
    let train = GustTrain::new(block());
    assert_eq!(train.get_wind_vector(), Vec3::ZERO);
    for channel in train.axes.iter().chain([&train.strength]) {
        assert_eq!((channel.target, channel.current), (0.0, 0.0));
    }
}

/// 0x005867C4-0x005867D1: the base direction is zero, not (1, 0, 0); `Reset` copies the zeroed +0x18 into the base
/// strength (0x005864F4-0x005864F8).
#[test]
fn a_new_wind_has_no_direction_or_strength() {
    let train = GustTrain::new(ClothWindBlock {
        strength: 3.0,
        world_strength: 2.0,
        ..block()
    });
    assert_eq!(train.direction, Vec3::ZERO);
    assert_eq!(train.base_strength, 0.0);
}

/// `Reset` (0x005864ED-0x00586518): no gust, no extra strength, no time left and no offset; so the first update
/// that moves time on starts a gust.
#[test]
fn a_new_wind_is_out_of_a_gust() {
    let mut train = GustTrain::new(block());
    assert!(!train.in_gust);
    assert_eq!((train.extra, train.left, train.offset), (0.0, 0.0, Vec3::ZERO));
    train.update(0.016, &mut ClothRandom::default());
    assert!(train.in_gust);
    assert_eq!(train.extra, 2.0);
}

/// `Reset` (0x0058651C): the sample countdown is 0, so a first update with a positive dt samples the level, and an
/// update over no time neither samples nor draws.
#[test]
fn a_new_wind_samples_on_its_first_step() {
    let mut still = GustTrain::new(block());
    let mut random = ClothRandom::default();
    still.update(0.0, &mut random);
    assert_eq!(still.sample_in, 0.0);
    assert_eq!(still.direction, Vec3::ZERO);
    assert_eq!(random.0, ClothRandom::default().0);
    assert_eq!(still.get_wind_vector(), Vec3::ZERO);

    let mut train = GustTrain::new(ClothWindBlock {
        strength: 2.0,
        world_strength: 3.0,
        ..block()
    });
    train.update(0.016, &mut ClothRandom::default());
    assert_eq!(train.sample_in, SAMPLE_INTERVAL);
    assert_eq!(train.base_strength, 6.0);
    assert!((train.direction - Vec3::new(-0.877, -0.481, 0.0).normalized()).length() < 1e-6);
}

/// 0x0095BA40 and `ClothWindChannel::Reset` (0x005863E9-0x005863EE): no last step or dt, so the first step of a
/// new wind is taken whole, not held to the response limit.
#[test]
fn a_new_wind_takes_its_first_step_whole() {
    let train = GustTrain::new(block());
    for channel in train.axes.iter().chain([&train.strength]) {
        assert_eq!((channel.last_step, channel.last_dt), (0.0, 0.0));
    }
    let mut train = GustTrain::new(ClothWindBlock {
        strength: 100.0,
        world_strength: 1.0,
        ..block()
    });
    train.update(0.016, &mut ClothRandom::default());
    // The target is the base 100 plus the gust's 2; a held step would be 7 * 0.016.
    let whole = ((f64::from(0.016f32) * 10.0) * 102.0) as f32;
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
    let mut random = ClothRandom::default();
    train.update(0.016, &mut random);
    assert_eq!(train.direction, Vec3::Y);
    // The offset is kept already scaled by the direction change (0x00586A2F).
    let turned = (train.offset + Vec3::Y).normalized();
    assert_eq!(targets_of(&train), turned.to_array());
}

fn targets_of(train: &GustTrain) -> [f32; 3] {
    [train.axes[0].target, train.axes[1].target, train.axes[2].target]
}

/// A gust direction component of the seed `seed` (0x00586983-0x005869EB): the 15 bits times 2/32767 in double, less
/// 1, rounded once.
fn signed_of(seed: u32) -> f32 {
    (f64::from((seed >> 16) & 0x7FFF) * paragon_math::random::SIGNED_UNIT_SCALE - 1.0) as f32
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
    assert_eq!(train.sample_in, SAMPLE_INTERVAL);
    assert_eq!(
        train.direction.to_array(),
        Vec3::from_array(block().world_direction).normalized().to_array()
    );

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
    assert_eq!(random.0, next_seed(7));
    assert_eq!(train.left, ClothRandom(7).random_float_in_range([0.3, 0.9]));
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
    let mut expected = ClothRandom(7);
    assert_eq!(train.extra, expected.random_float_in_range([1.0, 3.0]));
    assert_eq!(train.left, expected.random_float_in_range([0.3, 0.9]));
    assert!(train.in_gust);
    // Three more draws for the direction.
    assert_eq!(random.0, next_seed(next_seed(next_seed(expected.0))));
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
    let s1 = next_seed(next_seed(next_seed(7)));
    let (s2, s3) = (next_seed(s1), next_seed(next_seed(s1)));
    let raw = [
        signed_of(s3) * ratio[0],
        signed_of(s2) * ratio[1],
        signed_of(s1) * ratio[2],
    ];
    assert_eq!(train.offset.to_array(), Vec3::from_array(raw).normalized().to_array());
    assert_eq!(signed_of(0), -1.0);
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
    assert_eq!(
        train.direction.to_array(),
        Vec3::new(0.5, 1.0, 0.0).normalized().to_array()
    );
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
    let step = |target: f32| ((f64::from(0.02f32) * 4.0) * f64::from(target)) as f32;
    assert_eq!(train.strength.current, step(6.0));
    for channel in &train.axes {
        assert_eq!(channel.current, step(channel.target));
    }
    // A limit of 0 keeps no last step (`ClothWindChannel::Advance` 0x005862B0); the block's limit is passed.
    assert_eq!(train.strength.last_dt, 0.0);
}

/// RandomFloatInRange 0x00586770 advances the zero-initialized ClothWindRandomSeed at 0x00C32238.
#[test]
fn geometry_proof_cloth_first_draw_starts_from_zero() {
    let mut rng = ClothRandom::default();
    assert_eq!(rng.random_float_in_range([0.0, 1.0]), 38.0 * (1.0 / 32767.0));
}
