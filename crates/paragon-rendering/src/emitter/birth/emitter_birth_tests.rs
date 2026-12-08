//! Tests for `ObjectNodeEmitter::Birth` (0x0053F980): placement, target tracking, spreads, speed, inheritance.

use super::super::blueprint::{Emitter, SpawnVolume};
use super::super::sim::{Lcg, Live};
use super::super::test_frames::{assert_close, from_translation};
use super::test_support::{born, emitting, rewound, s_of, turned_node};
use super::volume::sample_volume;
use paragon_math::math::{Quat, Vec2, Vec3};

/// A birth with no volume, given the origin and the direction z, on the identity.
fn born_along_z(e: &(Emitter, Live), random: &mut Lcg) -> (Vec3, Vec3) {
    born(
        e,
        Some((Vec3::ZERO, Vec3::Z)),
        Default::default(),
        None,
        Vec3::ZERO,
        random,
    )
}

/// The birth's draw: rand * 2/32767 - 1 as a float.
fn signed_of(random: &mut Lcg) -> f32 {
    s_of(random.raw()) as f32
}

/// 0x0053F9C4-0x0053FA58: with a volume, its sample through the node's matrix, the normal turned by its rotation
/// alone; a volume wins over a place and direction given.
#[test]
fn a_volumes_sample_goes_through_the_nodes_matrix_and_its_normal_through_its_turn() {
    // A box of one point, (1, 0, 0), within, its normal as direction along the nearer face: + x (a tie).
    let volume = SpawnVolume {
        kind: 3,
        within: true,
        normals_as_direction: true,
        box_min: [1.0, 0.0, 0.0],
        box_max: [1.0, 0.0, 0.0],
        ..Default::default()
    };
    let e = emitting(1.0, 0.0, Some(volume.clone()));
    for seed in [1u32, 99, 0x0BAD_F00D] {
        let (n, expected_draws) = {
            let mut r = Lcg(seed);
            let (_, n) = sample_volume(&volume, &mut r);
            r.raw();
            (n, r.0)
        };
        let mut random = Lcg(seed);
        let given = Some((Vec3::new(9.0, 9.0, 9.0), Vec3::Y));
        let (p, v) = born(&e, given, turned_node(), None, Vec3::ZERO, &mut random);
        assert!(
            (p - Vec3::new(3.0, 2.0, 3.0)).length() < 1e-5,
            "(1, 0, 0) scaled by 2 and moved: {p:?}"
        );
        let turned = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2).rotate(n);
        assert!(
            (v - turned).length() < 1e-5,
            "{v:?} against {turned:?}: turned, not scaled"
        );
        assert_eq!(random.0, expected_draws, "the volume's draws, then the speed's");
    }
}

/// 0x0053FA5A-0x0053FA6B: with no volume, the place given and the direction given, whatever the node's matrix.
#[test]
fn without_a_volume_the_given_place_and_direction_are_taken() {
    let e = emitting(1.5, 0.0, None);
    let (p, v) = born(
        &e,
        Some((Vec3::new(7.0, 8.0, 9.0), Vec3::X)),
        turned_node(),
        None,
        Vec3::ZERO,
        &mut Lcg(5),
    );
    assert_eq!(p, Vec3::new(7.0, 8.0, 9.0));
    assert_eq!(v, Vec3::X * 1.5);
}

/// 0x0053FA72-0x0053FA95: with no volume and no direction given, the node's z column, not normalised (a w of 0 is
/// divided by as 1, 0x004D4650).
#[test]
fn without_a_direction_the_nodes_z_is_taken_unnormalised() {
    let e = emitting(1.5, 0.0, None);
    let (p, v) = born(&e, None, turned_node(), None, Vec3::ZERO, &mut Lcg(5));
    assert_eq!(p, Vec3::new(-5.0, 0.0, 5.0), "the place on the move");
    assert!(
        (v - Vec3::new(0.0, -2.0, 0.0) * 1.5).length() < 1e-5,
        "z turned to -y, twice as long: {v:?}"
    );
}

/// 0x0053FA9C-0x0053FAD5: tracking the target replaces the direction with the way to it normalised, (1, 0, 0) for a
/// target at the place (`Vector3::Normalized` 0x00451A30), with a volume too.
#[test]
fn tracking_a_target_points_at_it_and_a_target_at_the_place_gives_unit_x() {
    let e = emitting(1.0, 0.0, None);
    let place = Vec3::new(1.0, 1.0, 1.0);
    let (_, v) = born(
        &e,
        Some((place, Vec3::Y)),
        Default::default(),
        Some(Vec3::new(1.0, 1.0, 5.0)),
        Vec3::ZERO,
        &mut Lcg(3),
    );
    assert!((v - Vec3::Z).length() < 1e-6, "{v:?}");
    let (_, v) = born(
        &e,
        Some((place, Vec3::Y)),
        Default::default(),
        Some(place),
        Vec3::ZERO,
        &mut Lcg(3),
    );
    assert_eq!(v, Vec3::X);
    // With an empty mesh volume (the origin, no draw) on a moved node: toward the target from the moved place.
    let volume = SpawnVolume {
        kind: 0,
        ..Default::default()
    };
    let e = emitting(1.0, 0.0, Some(volume));
    let (p, v) = born(
        &e,
        None,
        from_translation(Vec3::new(0.0, 4.0, 0.0)),
        Some(Vec3::ZERO),
        Vec3::ZERO,
        &mut Lcg(3),
    );
    assert_eq!(p, Vec3::new(0.0, 4.0, 0.0));
    assert!((v - (-Vec3::Y)).length() < 1e-6, "{v:?}");
}

/// 0x0053FADA-0x0053FB92: an X spread other than 0 draws s and turns the direction by s * spread about the node's
/// x; a spread of 0 draws nothing, a NaN spreads.
#[test]
fn the_x_spread_turns_about_the_nodes_x_by_a_draw() {
    let mut e = emitting(1.0, 0.0, None);
    e.1.spawn_spread = (Vec2::new(0.5, 0.0)).to_array();
    for seed in [2u32, 2000, 0x2222_0000] {
        let mut expected = Lcg(seed);
        let a = signed_of(&mut expected) * 0.5;
        expected.raw();
        let mut random = Lcg(seed);
        let (_, v) = born_along_z(&e, &mut random);
        assert_eq!(random.0, expected.0, "the spread's draw and the speed's");
        let want = Vec3::new(0.0, -a.sin(), a.cos());
        assert!((v - want).length() < 1e-5, "{v:?} against {want:?}");
        let exact = Vec3::Z.rotate_about_axis(Vec3::X, a);
        assert_close!(v, exact, "by RotateAboutAxis (0x0053DFA0), the speed 1");
    }
}

/// 0x0053FADA-0x0053FAEA, 0x0053FB97-0x0053FBA2: a spread of exactly 0 draws nothing and turns nothing; a NaN
/// spreads.
#[test]
fn a_zero_spread_draws_nothing_and_a_nan_one_spreads() {
    let mut e = emitting(1.0, 0.0, None);
    let mut random = Lcg(2);
    let (_, v) = born_along_z(&e, &mut random);
    assert_eq!(v, Vec3::Z, "not turned");
    let mut once = Lcg(2);
    once.raw();
    assert_eq!(random.0, once.0, "the speed's draw alone");
    e.1.spawn_spread = (Vec2::new(0.0, -0.0)).to_array();
    let mut random = Lcg(2);
    born_along_z(&e, &mut random);
    assert_eq!(random.0, once.0, "a spread of -0 is 0 too");
    e.1.spawn_spread = (Vec2::new(f32::NAN, 0.0)).to_array();
    let mut random = Lcg(2);
    born_along_z(&e, &mut random);
    once.raw();
    assert_eq!(random.0, once.0, "a NaN spread draws");
}

/// 0x0053FB97-0x0053FC48: the Y spread draws after the X and turns what the X left about the node's y.
#[test]
fn the_y_spread_turns_after_the_x() {
    let mut e = emitting(1.0, 0.0, None);
    e.1.spawn_spread = (Vec2::new(0.4, 0.7)).to_array();
    for seed in [4u32, 44, 0x4444_4444] {
        let mut expected = Lcg(seed);
        let a = signed_of(&mut expected) * 0.4;
        let b = signed_of(&mut expected) * 0.7;
        expected.raw();
        let mut random = Lcg(seed);
        let (_, v) = born_along_z(&e, &mut random);
        assert_eq!(random.0, expected.0, "three draws");
        // About y by b of (0, -sin a, cos a).
        let want = Vec3::new(a.cos() * b.sin(), -a.sin(), a.cos() * b.cos());
        assert!((v - want).length() < 1e-5, "{v:?} against {want:?}");
    }
    // Only the Y: about the node's y, here a turned node's (its y is +z).
    e.1.spawn_spread = (Vec2::new(0.0, 0.7)).to_array();
    let mut expected = Lcg(9);
    let b = signed_of(&mut expected) * 0.7;
    let (_, v) = born(
        &e,
        Some((Vec3::ZERO, Vec3::X)),
        turned_node(),
        None,
        Vec3::ZERO,
        &mut Lcg(9),
    );
    let want = Vec3::new(b.cos(), b.sin(), 0.0);
    assert!((v - want).length() < 1e-5, "{v:?} against {want:?}");
}

/// 0x0053FC73-0x0053FC83: a signed draw is rand times the double at 0x00AF7EB8 less 1, as a float: -1 for a draw of
/// 0, 1 for 32767. Seen through a speed of 0 +- 1 along z.
#[test]
fn the_births_signed_draw_spans_minus_one_to_one() {
    let e = emitting(0.0, 1.0, None);
    let speed_at = |state: u32| {
        let given = Some((Vec3::ZERO, Vec3::Z));
        born(&e, given, Default::default(), None, Vec3::ZERO, &mut rewound(state, 1))
            .1
            .z
    };
    assert_eq!(speed_at(0), -1.0);
    assert_eq!(speed_at(0x7FFF_0000), 1.0);
    assert_eq!(speed_at(0x1234_0000), s_of(0x1234) as f32);
}

/// 0x0053FD0B, 0x0053FD23: the place written out is the first branch's; the target, the spreads, the speed and the
/// inheritance never move it.
#[test]
fn the_place_is_kept_through_the_direction_rules() {
    let mut e = emitting(2.0, 1.0, None);
    e.1.spawn_spread = (Vec2::new(0.5, 0.25)).to_array();
    let place = Vec3::new(-1.0, 4.0, 2.0);
    let (p, _) = born(
        &e,
        Some((place, Vec3::Y)),
        turned_node(),
        Some(Vec3::new(9.0, 9.0, 9.0)),
        Vec3::new(1.0, 1.0, 1.0),
        &mut Lcg(7),
    );
    assert_eq!(p, place);
}

/// 0x0053FC4C-0x0053FCB3: the speed is s * range + speed, one draw always, the direction times it.
#[test]
fn the_speed_is_a_draw_times_the_range_plus_the_speed() {
    let e = emitting(3.0, 0.5, None);
    for seed in [6u32, 66, 0x6006_6006] {
        let mut expected = Lcg(seed);
        let s = signed_of(&mut expected);
        let speed = (f64::from(s) * 0.5 + 3.0) as f32;
        let mut random = Lcg(seed);
        let (_, v) = born(
            &e,
            Some((Vec3::ZERO, Vec3::new(0.0, 0.6, 0.8))),
            Default::default(),
            None,
            Vec3::ZERO,
            &mut random,
        );
        assert_eq!(random.0, expected.0);
        assert_eq!(v, Vec3::new(0.0, 0.6, 0.8) * speed);
        assert!((2.5..=3.5).contains(&speed));
    }
    let e = emitting(3.0, 0.0, None);
    let mut random = Lcg(6);
    let (_, v) = born_along_z(&e, &mut random);
    let mut once = Lcg(6);
    once.raw();
    assert_eq!(random.0, once.0, "a range of 0 still draws");
    assert_eq!(v, Vec3::Z * 3.0);
}

/// 0x0053FCB8-0x0053FD11: the inherited move is added to the velocity after the speed; the place is not moved.
#[test]
fn the_inherited_velocity_is_added_after_the_speed() {
    let e = emitting(2.0, 0.0, None);
    let given = Some((Vec3::new(1.0, 2.0, 3.0), Vec3::Z));
    let (p, v) = born(
        &e,
        given,
        Default::default(),
        None,
        Vec3::new(10.0, 0.0, 1.0),
        &mut Lcg(8),
    );
    assert_eq!(p, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(
        v,
        Vec3::new(10.0, 0.0, 3.0),
        "z * 2, plus the move, not scaled by the speed"
    );
    let (q, w) = born(&e, given, Default::default(), None, Vec3::ZERO, &mut Lcg(8));
    assert_eq!((q, w), (p, Vec3::Z * 2.0));
}
