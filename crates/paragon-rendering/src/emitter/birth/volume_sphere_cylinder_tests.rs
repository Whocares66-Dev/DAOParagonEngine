//! Tests for owner-shape capsule sampling and sphere / cylinder spawn volumes.

use super::super::blueprint::{ShapeKind, SpawnVolume};
use super::super::sim::{Lcg, WorldShape};
use super::super::test_frames::{assert_close, state_before};
use super::sample_shape;
use super::test_support::{CYLINDER_PI, draw_of, rewound, s_of};
use super::volume::{CYLINDER_HALF, SPHERE_PITCH_SPAN, SPHERE_YAW_SPAN, sample_volume};
use paragon_math::math::{Quat, Vec2, Vec3};

#[test]
fn a_capsules_surface_points_lie_on_it() {
    let shape = WorldShape {
        kind: ShapeKind::Capsule,
        a: Vec3::new(0.0, 0.0, 0.0),
        b: Vec3::new(0.0, 0.0, 1.0),
        radius: 0.25,
        half: Vec3::ZERO,
        axes: [Vec3::X, Vec3::Y, Vec3::Z],
        volume: 1.0,
    };
    let mut random = Lcg::default();
    for _ in 0..200 {
        let (p, n) = sample_shape(&shape, true, &mut random);
        let k = Vec3::new(0.0, 0.0, p.z.clamp(0.0, 1.0));
        assert!(((p - k).length() - 0.25).abs() < 1e-4, "{p:?}");
        assert!((n.length() - 1.0).abs() < 1e-4);
    }
}

fn sphere(within: bool, as_direction: bool, invert: bool) -> SpawnVolume {
    SpawnVolume {
        kind: 1,
        within,
        normals_as_direction: as_direction,
        invert_normals: invert,
        radius: 2.5,
        ..Default::default()
    }
}

/// Unit z turned by a yaw of `yaw` degrees about z after a pitch of `pitch` degrees about x.
fn turned_z(yaw: f32, pitch: f32) -> Vec3 {
    let (sy, cy) = yaw.to_radians().sin_cos();
    let (sp, cp) = pitch.to_radians().sin_cos();
    Vec3::new(sy * sp, -cy * sp, cp)
}

/// 0x0053E3D1-0x0053E43C: on the surface, two draws, a yaw of u * 360 and a pitch of u * 180 degrees turning unit
/// z; the point is that direction times the radius.
#[test]
fn the_spheres_surface_point_is_unit_z_turned_by_two_draws_times_the_radius() {
    let v = sphere(false, true, false);
    for seed in [1u32, 7, 12345, 0xDEAD_BEEF, 0x8000_0001] {
        let mut random = Lcg(seed);
        let mut expected = Lcg(seed);
        let yaw = (f64::from(expected.unit()) * f64::from(SPHERE_YAW_SPAN)) as f32;
        let pitch = (f64::from(expected.unit()) * f64::from(SPHERE_PITCH_SPAN)) as f32;
        let (p, n) = sample_volume(&v, &mut random);
        assert_eq!(random.0, expected.0, "two draws, no more");
        let d = turned_z(yaw, pitch);
        assert!((n - d).length() < 1e-5, "{n:?} against {d:?}");
        assert!((p - d * 2.5).length() < 1e-4, "{p:?}");
        assert!((p.length() - 2.5).abs() < 1e-4);
    }
}

/// 0x0053E3A1-0x0053E3CD: within, a first draw scales the radius, and the angles take the next two.
#[test]
fn within_the_sphere_a_first_draw_scales_the_radius() {
    let v = sphere(true, true, false);
    for seed in [1u32, 99, 0x1234_5678] {
        let mut random = Lcg(seed);
        let mut expected = Lcg(seed);
        let r = 2.5 * expected.unit();
        let yaw = (f64::from(expected.unit()) * f64::from(SPHERE_YAW_SPAN)) as f32;
        let pitch = (f64::from(expected.unit()) * f64::from(SPHERE_PITCH_SPAN)) as f32;
        let (p, n) = sample_volume(&v, &mut random);
        assert_eq!(random.0, expected.0, "three draws");
        let d = turned_z(yaw, pitch);
        assert!((n - d).length() < 1e-5);
        assert!((p - d * r).length() < 1e-4, "{p:?} against {:?}", d * r);
    }
}

/// 0x0053E508-0x0053E533: without NormalsAsDirection the normal is unit z, inverted or not.
#[test]
fn without_normals_as_direction_the_spheres_normal_is_unit_z() {
    for invert in [false, true] {
        let mut random = Lcg(4242);
        let (_, n) = sample_volume(&sphere(false, false, invert), &mut random);
        assert_eq!(n, Vec3::Z);
    }
}

/// 0x0053E4D7: with NormalsAsDirection and no invert, the normal is the point's direction.
#[test]
fn the_spheres_normal_as_direction_points_out() {
    let mut random = Lcg(31337);
    let (p, n) = sample_volume(&sphere(false, true, false), &mut random);
    assert!((n.length() - 1.0).abs() < 1e-5);
    assert!((p * (1.0 / 2.5) - n).length() < 1e-5);
}

/// 0x0053E4DF-0x0053E4FE: inverted, the normal is the direction negated, toward the centre.
#[test]
fn the_spheres_inverted_normal_points_in() {
    let (mut a, mut b) = (Lcg(31337), Lcg(31337));
    let (p, n) = sample_volume(&sphere(false, true, true), &mut a);
    let (q, m) = sample_volume(&sphere(false, true, false), &mut b);
    assert_eq!(p, q, "the point does not depend on the invert");
    assert_eq!(n, -m);
    assert!((p * (1.0 / 2.5) + n).length() < 1e-5);
}

/// FromYawPitchRoll (0x004EE200) turns by yaw about z after pitch about x: a pitch draw of 0 leaves unit z whatever
/// the yaw, one of 32767 (180 degrees) turns it to -z.
#[test]
fn the_spheres_pitch_draw_tilts_unit_z_and_the_yaw_only_turns_about_it() {
    let v = sphere(false, true, false);
    // The pitch's draw is 0: the state after its step has zero high bits.
    let mut random = rewound(0x0000_1234, 2);
    let (p, n) = sample_volume(&v, &mut random);
    assert_eq!(n, Vec3::Z);
    assert_eq!(p, Vec3::new(0.0, 0.0, 2.5));
    // The pitch's draw is 32767.
    let mut random = rewound(0x7FFF_0000, 2);
    let (_, n) = sample_volume(&v, &mut random);
    assert!((n - (-Vec3::Z)).length() < 1e-5, "{n:?}");
    // A pitch draw of 16383 (about 90 degrees): the yaw turns the tipped direction about z, leaving its height.
    let pitch_state = 0x3FFF_0000u32;
    let yaw_state = state_before(pitch_state);
    let mut random = rewound(yaw_state, 1);
    let yaw = (f64::from(((yaw_state >> 16) & 0x7FFF) as f32 / 32767.0) * f64::from(SPHERE_YAW_SPAN)) as f32;
    let (_, n) = sample_volume(&v, &mut random);
    let pitch = (f64::from(16383.0f32 / 32767.0) * f64::from(SPHERE_PITCH_SPAN)) as f32;
    assert!((n - turned_z(yaw, pitch)).length() < 1e-5, "{n:?}");
    assert!((n.z - pitch.to_radians().cos()).abs() < 1e-5, "the yaw leaves z alone");
}

fn cylinder(axis: [f32; 3], within: bool, as_direction: bool, invert: bool) -> SpawnVolume {
    SpawnVolume {
        kind: 2,
        within,
        normals_as_direction: as_direction,
        invert_normals: invert,
        radius: 2.0,
        cylinder_length: 4.0,
        cylinder_axis: axis,
        ..Default::default()
    }
}

/// The cylinder's angle for a draw: (u + u) * pi, u = the draw scaled and rounded to a float
/// (0x0053E5D9-0x0053E610).
fn cylinder_angle(raw: u32) -> f32 {
    let u = (f64::from(raw) * paragon_math::random::UNIT_SCALE) as f32;
    (f64::from(u + u) * CYLINDER_PI) as f32
}

/// 0x0053E5FC-0x0053E610: the angle is the last draw's u, doubled, times the double at 0x00AF14C8, which holds pi's
/// float; about a unit z axis the normal is (cos, sin, 0) of it, and within the radius's draw comes before it.
#[test]
fn the_cylinders_angle_is_the_last_draw_doubled_times_pis_float() {
    assert_eq!(CYLINDER_PI, f64::from(std::f32::consts::PI), "pi's float, widened");
    let z = [0.0, 0.0, 1.0];
    for seed in [13u32, 2024, 0x5A5A_1234] {
        let mut expected = Lcg(seed);
        expected.raw();
        let theta = cylinder_angle(expected.raw());
        let (_, n) = sample_volume(&cylinder(z, false, true, false), &mut Lcg(seed));
        assert!((n - Vec3::new(theta.cos(), theta.sin(), 0.0)).length() < 1e-5, "{n:?}");
        let theta = cylinder_angle(expected.raw());
        let (_, n) = sample_volume(&cylinder(z, true, true, false), &mut Lcg(seed));
        assert!((n - Vec3::new(theta.cos(), theta.sin(), 0.0)).length() < 1e-5, "{n:?}");
    }
    // The greatest draw is a whole turn of pi's float, back at the start.
    assert_eq!(cylinder_angle(32767), std::f32::consts::TAU);
    let (_, n) = sample_volume(&cylinder(z, false, true, false), &mut rewound(0x7FFF_0000, 2));
    assert!((n - Vec3::X).length() < 1e-5, "{n:?}");
}

/// 0x0053E549-0x0053E5E4: the height and the angle are two draws; within, the radius's draw comes between them.
#[test]
fn the_cylinder_draws_twice_and_once_more_within() {
    for seed in [1u32, 77, 0xCAFE_F00D] {
        let mut random = Lcg(seed);
        let mut expected = Lcg(seed);
        expected.raw();
        expected.raw();
        sample_volume(&cylinder([0.0, 0.0, 1.0], false, true, false), &mut random);
        assert_eq!(random.0, expected.0, "two draws on the side");
        let mut random = Lcg(seed);
        expected.raw();
        sample_volume(&cylinder([0.0, 0.0, 1.0], true, true, false), &mut random);
        assert_eq!(random.0, expected.0, "three draws within");
    }
}

/// 0x0053E577-0x0053E59D: the height is (rand * the double at 0x00AF7EB8 - 1) * length * 0.5, from -length/2 to
/// +length/2; that double holds 2/32767 as a float.
#[test]
fn the_cylinders_first_draw_is_its_height_across_the_length() {
    assert_eq!(
        paragon_math::random::SIGNED_UNIT_SCALE,
        f64::from((2.0f64 / 32767.0) as f32),
        "the float, widened"
    );
    const {
        assert!(
            paragon_math::random::SIGNED_UNIT_SCALE < 2.0 / 32767.0,
            "under the double 2/32767"
        );
    };
    let v = cylinder([0.0, 0.0, 1.0], false, true, false);
    let (p, _) = sample_volume(&v, &mut rewound(0x0000_1234, 1));
    assert_eq!(p.z, -2.0, "a draw of 0 is the bottom");
    let (p, _) = sample_volume(&v, &mut rewound(0x7FFF_0000, 1));
    assert_eq!(p.z, 2.0, "a draw of 32767 is the top");
    for seed in [3u32, 4096, 0x0BAD_CAFE] {
        let raw = draw_of(Lcg(seed).0.wrapping_mul(0x343FD).wrapping_add(0x269EC3));
        let s = s_of(raw) as f32;
        let h = (f64::from(s) * 4.0 * f64::from(CYLINDER_HALF)) as f32;
        let (p, _) = sample_volume(&v, &mut Lcg(seed));
        assert_close!(p.z, h);
        assert!(p.z.abs() <= 2.0);
    }
}

/// 0x0053E5A1-0x0053E5D5: on the side the point is at the radius; within, the radius times a second draw's u, the
/// draw times the double at 0x00AF7EB0, which holds 1/32767 as a float.
#[test]
fn within_the_cylinder_a_second_draw_scales_the_radius() {
    assert_eq!(
        paragon_math::random::UNIT_SCALE,
        f64::from((1.0f64 / 32767.0) as f32),
        "the float, widened"
    );
    const {
        assert!(
            paragon_math::random::UNIT_SCALE < 1.0 / 32767.0,
            "under the double 1/32767"
        );
    };
    for seed in [5u32, 600, 0x1357_9BDF] {
        let (p, _) = sample_volume(&cylinder([0.0, 0.0, 1.0], false, true, false), &mut Lcg(seed));
        assert!((p.xy().length() - 2.0).abs() < 1e-5, "{p:?}");
        let mut expected = Lcg(seed);
        expected.raw();
        let r = 2.0 * (f64::from(expected.raw()) * paragon_math::random::UNIT_SCALE) as f32;
        let (p, _) = sample_volume(&cylinder([0.0, 0.0, 1.0], true, true, false), &mut Lcg(seed));
        assert!((p.xy().length() - r).abs() < 1e-5, "{p:?} against {r}");
    }
    // A radius draw of 0 puts the point on the axis.
    let (p, _) = sample_volume(
        &cylinder([0.0, 0.0, 1.0], true, true, false),
        &mut rewound(0x0000_0042, 2),
    );
    assert_eq!(p.xy(), Vec2::ZERO);
}

/// 0x0053E637-0x0053E68A: unturned (an angle draw of 0), the normal is unit z x axis normalised, and (1, 0, 0) for
/// an axis along z, whose cross has no direction (`Vector3::Normalized` 0x00451A30).
#[test]
fn the_cylinders_unturned_normal_is_unit_z_across_the_axis() {
    let unturned = || rewound(0x0000_5555, 2);
    for (axis, n) in [
        ([0.0, 0.0, 1.0], Vec3::X),
        ([0.0, 0.0, -3.0], Vec3::X),
        ([1.0, 0.0, 0.0], Vec3::Y),
        ([0.0, 3.0, 0.0], (-Vec3::X)),
        ([3.0, 4.0, 7.0], Vec3::new(-0.8, 0.6, 0.0)),
    ] {
        let (_, got) = sample_volume(&cylinder(axis, false, true, false), &mut unturned());
        assert!((got - n).length() < 1e-6, "{axis:?}: {got:?}");
    }
}

/// 0x0053E69E-0x0053E6BD with 0x004CBC40 and 0x004CB6D0: the turn is about the axis as stored, not normalised, so a
/// long axis turns the normal farther than its angle before the normalise; a unit axis turns it by the angle,
/// square to the axis.
#[test]
fn the_cylinder_turns_about_its_unnormalised_axis() {
    // An angle draw of 8192: about a quarter turn.
    let raw = 8192;
    let theta = cylinder_angle(raw);
    let (s, c) = (theta * 0.5).sin_cos();
    // About (0, 0, 2) the quaternion is (0, 0, 2s, c): (1, 0, 0) goes to (1 - 8s^2, 4sc, 0), then normalised.
    let long = Vec3::new(1.0 - 8.0 * s * s, 4.0 * s * c, 0.0).normalized();
    let (_, n) = sample_volume(
        &cylinder([0.0, 0.0, 2.0], false, true, false),
        &mut rewound(raw << 16, 2),
    );
    assert!((n - long).length() < 1e-5, "{n:?} against {long:?}");
    assert!(
        (n - Vec3::new(theta.cos(), theta.sin(), 0.0)).length() > 0.5,
        "not the unit axis's turn"
    );
    // About the unit axis it is the plain turn.
    let (_, n) = sample_volume(
        &cylinder([0.0, 0.0, 1.0], false, true, false),
        &mut rewound(raw << 16, 2),
    );
    assert!((n - Vec3::new(theta.cos(), theta.sin(), 0.0)).length() < 1e-5, "{n:?}");
    // A slanted unit axis: the turned across, unit and square to the axis.
    let axis = Vec3::new(1.0, 2.0, 2.0) * (1.0 / 3.0);
    for seed in [9u32, 1000, 0x2468_ACE0] {
        let mut expected = Lcg(seed);
        expected.raw();
        let theta = cylinder_angle(expected.raw());
        let across = Vec3::Z.cross(axis).normalized();
        let turned = Quat::from_axis_angle(axis, theta).rotate(across);
        let (_, n) = sample_volume(&cylinder(axis.to_array(), false, true, false), &mut Lcg(seed));
        assert!((n - turned).length() < 1e-5, "{n:?} against {turned:?}");
        assert!((n.length() - 1.0).abs() < 1e-5 && n.dot(axis).abs() < 1e-5);
    }
}

/// 0x0053E6C8-0x0053E71C: the point is axis * h + n * r, the axis's length scaling the height.
#[test]
fn the_cylinders_point_is_the_axis_times_the_height_plus_the_normal_times_the_radius() {
    // The top (a height draw of 32767) on an axis (0, 0, 3): 3 * 2 high.
    let (p, _) = sample_volume(
        &cylinder([0.0, 0.0, 3.0], false, true, false),
        &mut rewound(0x7FFF_0000, 1),
    );
    assert!((p.z - 6.0).abs() < 1e-6, "{p:?}");
    let axis = [0.5, -1.0, 2.0];
    for seed in [11u32, 222, 0x0F0F_F0F0] {
        for within in [false, true] {
            let mut expected = Lcg(seed);
            let s = s_of(expected.raw()) as f32;
            let h = (f64::from(s) * 4.0 * f64::from(CYLINDER_HALF)) as f32;
            let r = if within {
                2.0 * (f64::from(expected.raw()) * paragon_math::random::UNIT_SCALE) as f32
            } else {
                2.0
            };
            let (p, n) = sample_volume(&cylinder(axis, within, true, false), &mut Lcg(seed));
            let want = Vec3::from_array(axis) * h + n * r;
            assert!((p - want).length() < 1e-5, "{p:?} against {want:?}");
        }
    }
}

/// 0x0053E71F, 0x0053E752-0x0053E77F: without NormalsAsDirection the cylinder's normal is unit z, inverted or not,
/// within or not; the flags are read after every draw, so the point and the draws are as with it.
#[test]
fn without_normals_as_direction_the_cylinders_normal_is_unit_z() {
    for invert in [false, true] {
        for within in [false, true] {
            for axis in [[1.0, 0.0, 0.0], [0.3, 0.4, 0.5]] {
                let (mut plain, mut directed) = (Lcg(4242), Lcg(4242));
                let (p, n) = sample_volume(&cylinder(axis, within, false, invert), &mut plain);
                let (q, _) = sample_volume(&cylinder(axis, within, true, false), &mut directed);
                assert_eq!(n, Vec3::Z);
                assert_eq!(p, q);
                assert_eq!(plain.0, directed.0);
            }
        }
    }
}

/// 0x0053E6C2-0x0053E6C5, 0x0053E71F-0x0053E725: with NormalsAsDirection and no invert the normal is the unit n,
/// out from the axis.
#[test]
fn with_normals_as_direction_the_cylinders_normal_points_out_from_the_axis() {
    for seed in [21u32, 909, 0x1111_2222] {
        let (p, n) = sample_volume(&cylinder([0.0, 0.0, 1.0], false, true, false), &mut Lcg(seed));
        assert!((n.length() - 1.0).abs() < 1e-5, "{n:?}");
        assert_eq!(n.z, 0.0);
        assert!((p.xy() * 0.5 - n.xy()).length() < 1e-5, "{p:?} {n:?}");
    }
}

/// 0x0053E727-0x0053E746: with NormalsAsDirection and InvertNormals the normal is -n; the point is the same.
#[test]
fn the_cylinders_inverted_normal_is_negated_and_the_point_kept() {
    for axis in [[0.0, 0.0, 1.0], [1.0, 2.0, 2.0]] {
        for seed in [31337u32, 8, 0x7777_0001] {
            let (p, n) = sample_volume(&cylinder(axis, false, true, false), &mut Lcg(seed));
            let (q, m) = sample_volume(&cylinder(axis, false, true, true), &mut Lcg(seed));
            assert_eq!(p, q);
            assert_eq!(m, -n);
        }
    }
}
