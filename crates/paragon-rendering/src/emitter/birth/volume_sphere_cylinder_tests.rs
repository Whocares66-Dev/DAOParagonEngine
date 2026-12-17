//! Tests for owner-shape capsule sampling and sphere / cylinder spawn volumes.

use super::super::blueprint::{ShapeKind, SpawnVolume};
use super::super::sim::{Lcg, WorldShape};
use super::super::test_frames::assert_close;
use super::sample_shape;
use super::test_support::rewound;
use super::volume::sample_volume;
use paragon_math::math::{Vec2, Vec3};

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

/// 0x0053E380 uses a yaw and pitch draw, preceded by a radius draw only inside.
#[test]
fn sphere_samples_use_the_radius_before_the_two_angles() {
    for (seed, within, radius, direction, end) in [
        (
            0x0000_0001,
            false,
            2.5,
            Vec3::new(0.0077054696, -0.98008436, -0.19843206),
            0xC823_F683,
        ),
        (
            0x0000_0007,
            false,
            2.5,
            Vec3::new(0.011638755, -0.99497926, -0.09940225),
            0xC40E_66B9,
        ),
        (
            0x0000_3039,
            false,
            2.5,
            Vec3::new(0.95813304, -0.11216838, -0.26343742),
            0x4ADC_687B,
        ),
        (
            0xDEAD_BEEF,
            false,
            2.5,
            Vec3::new(-0.3654051, 0.9294276, -0.05141389),
            0x4218_5CE1,
        ),
        (
            0x8000_0001,
            false,
            2.5,
            Vec3::new(0.0077054696, -0.98008436, -0.19843206),
            0x4823_F683,
        ),
        (
            0x0000_0001,
            true,
            0.0031281472,
            Vec3::new(-0.22196244, 0.5257001, 0.8212016),
            0x18BE_873A,
        ),
        (
            0x0000_0063,
            true,
            0.027542954,
            Vec3::new(-0.8991219, 0.23630075, -0.3684315),
            0xCF5F_54E4,
        ),
        (
            0x1234_5678,
            true,
            1.0139011,
            Vec3::new(-0.93066406, 0.2210757, -0.29153025),
            0xCC0D_DCAD,
        ),
    ] {
        let mut rng = Lcg(seed);
        let (p, n) = sample_volume(&sphere(within, true, false), &mut rng);
        assert_eq!(rng.0, end);
        assert!((n - direction).length() < 1e-5, "{seed:x} {n:?}");
        assert!((p - direction * radius).length() < 1e-4, "{seed:x} {p:?}");
        assert!((p.length() - radius).abs() < 1e-4);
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
    let (_, n) = sample_volume(&v, &mut rewound(0x3FFF_0000, 2));
    assert!(
        (n - Vec3::new(0.70338655, 0.71080756, 4.912_25e-5)).length() < 1e-5,
        "{n:?}"
    );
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

/// 0x0053E540 draws height, optional radius and finally the angle around the axis.
#[test]
fn cylinder_draws_the_angle_last() {
    let z = [0.0, 0.0, 1.0];
    for (seed, within, want, end) in [
        (0x0000_000D, false, Vec3::new(-0.999999, 0.001438053, 0.0), 0xBFF8_D6EF),
        (0x0000_000D, true, Vec3::new(-0.09176866, -0.99578035, 0.0), 0x5E20_95F6),
        (0x0000_07E8, false, Vec3::new(0.6441046, 0.76493746, 0.0), 0x11BE_15A2),
        (0x0000_07E8, true, Vec3::new(0.8917475, 0.45253336, 0.0), 0x8991_65DD),
        (0x5A5A_1234, false, Vec3::new(-0.093296, 0.99563843, 0.0), 0x21E7_524E),
        (0x5A5A_1234, true, Vec3::new(0.9875733, 0.15715887, 0.0), 0x0337_5FD9),
        (0x0000_0001, false, Vec3::new(-0.9212484, -0.38897488, 0.0), 0xC823_F683),
        (0x0000_0001, true, Vec3::new(0.34874338, 0.93721825, 0.0), 0x18BE_873A),
        (0x0000_004D, false, Vec3::new(-0.9989632, 0.045525458, 0.0), 0x3F12_D92F),
        (0x0000_004D, true, Vec3::new(-0.70116675, -0.7129973, 0.0), 0xD02B_8F36),
        (0xCAFE_F00D, false, Vec3::new(-0.84314746, 0.5376824, 0.0), 0xB46F_46EF),
        (0xCAFE_F00D, true, Vec3::new(-0.9496754, -0.31323576, 0.0), 0x467D_45F6),
    ] {
        let mut rng = Lcg(seed);
        let (_, n) = sample_volume(&cylinder(z, within, true, false), &mut rng);
        assert_eq!(rng.0, end);
        assert!((n - want).length() < 1e-5, "{seed:x} {n:?}");
    }
    let (_, n) = sample_volume(&cylinder(z, false, true, false), &mut rewound(0x7FFF_0000, 2));
    assert!((n - Vec3::X).length() < 1e-5, "{n:?}");
}

/// 0x0053E577-0x0053E59D: the height is (rand * the double at 0x00AF7EB8 - 1) * length * 0.5, from -length/2 to
/// +length/2; that double holds 2/32767 as a float.
#[test]
fn the_cylinders_first_draw_is_its_height_across_the_length() {
    let v = cylinder([0.0, 0.0, 1.0], false, true, false);
    let (p, _) = sample_volume(&v, &mut rewound(0x0000_1234, 1));
    assert_eq!(p.z, -2.0, "a draw of 0 is the bottom");
    let (p, _) = sample_volume(&v, &mut rewound(0x7FFF_0000, 1));
    assert_eq!(p.z, 2.0, "a draw of 32767 is the top");
    for (seed, h) in [
        (0x0000_0003, -1.9941404),
        (0x0000_1000, -0.36249885),
        (0x0BAD_CAFE, 1.2503433),
    ] {
        let (p, _) = sample_volume(&v, &mut Lcg(seed));
        assert_close!(p.z, h);
        assert!(p.z.abs() <= 2.0);
    }
}

/// 0x0053E5A1-0x0053E5D5: on the side the point is at the radius; within, the radius times a second draw's u, the
/// draw times the double at 0x00AF7EB0, which holds 1/32767 as a float.
#[test]
fn within_the_cylinder_a_second_draw_scales_the_radius() {
    for (seed, r) in [
        (0x0000_0005, 1.7513351),
        (0x0000_0258, 0.08954131),
        (0x1357_9BDF, 0.15735343),
    ] {
        let (p, _) = sample_volume(&cylinder([0.0, 0.0, 1.0], false, true, false), &mut Lcg(seed));
        assert!((p.xy().length() - 2.0).abs() < 1e-5, "{p:?}");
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
    let long = Vec3::new(-0.83206666, 0.55467564, 0.0);
    let unit = Vec3::new(-4.796585e-05, 1.0, 0.0);
    let (_, n) = sample_volume(
        &cylinder([0.0, 0.0, 2.0], false, true, false),
        &mut rewound(raw << 16, 2),
    );
    assert!((n - long).length() < 1e-5, "{n:?} against {long:?}");
    assert!((n - unit).length() > 0.5, "not the unit axis's turn");
    // About the unit axis it is the plain turn.
    let (_, n) = sample_volume(
        &cylinder([0.0, 0.0, 1.0], false, true, false),
        &mut rewound(raw << 16, 2),
    );
    assert!((n - unit).length() < 1e-5, "{n:?}");
    // A slanted unit axis: the turned across, unit and square to the axis.
    let axis = Vec3::new(1.0, 2.0, 2.0) * (1.0 / 3.0);
    for (seed, turned) in [
        (0x0000_0009, Vec3::new(-0.6167479, -0.38063765, 0.6890116)),
        (0x0000_03E8, Vec3::new(-0.29312104, -0.59878373, 0.7453443)),
        (0x2468_ACE0, Vec3::new(-0.7291398, 0.63055915, -0.26598927)),
    ] {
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
    for (seed, h, inner) in [
        (0x0000_000B, -1.9909666, 1.6875515),
        (0x0000_00DE, -1.9068575, 0.10992767),
        (0x0F0F_F0F0, 1.0555131, 0.93508714),
    ] {
        for (within, r) in [(false, 2.0), (true, inner)] {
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
