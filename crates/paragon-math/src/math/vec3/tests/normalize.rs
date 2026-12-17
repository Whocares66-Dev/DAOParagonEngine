//! Normalization (`normalized`, `normalized_or_x_axis`, `normalized_unguarded`) tests for [`Vec3`].

use super::super::Vec3;
use super::near;

/// 0x00451A30 and 0x004EDE50 both fall back at squared length 1e-6, inclusive.
/// The last pair rounds to that float. Increasing y by one ULP crosses the threshold.
#[test]
fn both_normalizations_use_x_through_the_cutoff() {
    for normalize in [Vec3::normalized, Vec3::normalized_or_x_axis] {
        for v in [
            Vec3::ZERO,
            Vec3::new(0.0, 0.0, 5e-4),
            Vec3::new(0.0, -3e-4, 0.0),
            Vec3::new(-5e-4, 5e-4, -5e-4),
            Vec3::new(-1e-4, 0.0, 0.0),
            Vec3::new(0.0, 5e-4, -5e-4),
            Vec3::new(0.0, f32::from_bits(0x3A83_126E), 3e-7),
        ] {
            assert_eq!(normalize(v), Vec3::X, "{v:?}");
        }
        for y in [f32::from_bits(0x3A83_126F), f32::from_bits(0x3A83_1278), 0.0011] {
            assert!(near(normalize(Vec3::new(0.0, y, 0.0)), Vec3::Y));
        }
        assert!(near(
            normalize(Vec3::new(0.0, 0.0008, 0.0008)),
            Vec3::new(0.0, 0.707_106_77, 0.707_106_77)
        ));
    }
}

/// 0x00451AB1-0x00451AE4 (`normalized`) and 0x004EDF13-0x004EDF32 (`normalized_or_x_axis`): over the epsilon the
/// vector is made unit, its direction and signs kept.
#[test]
fn both_normalizes_scale_to_unit_over_the_epsilon() {
    for normalize in [Vec3::normalized, Vec3::normalized_or_x_axis] {
        assert!(near(normalize(Vec3::new(0.0, 3.0, 4.0)), Vec3::new(0.0, 0.6, 0.8)));
        assert!(near(normalize(Vec3::new(0.0, 0.0, 0.002)), Vec3::Z));
        assert!(near(normalize(Vec3::new(-7.0, 0.0, 0.0)), -Vec3::X));
        let u = normalize(Vec3::new(1.5, -2.0, 0.25));
        assert!((u.length() - 1.0).abs() < 1e-6);
        assert!(u.x > 0.0 && u.y < 0.0 && u.z > 0.0);
        assert!((u.x / u.y - 1.5 / -2.0).abs() < 1e-6);
    }
}

/// 0x00451AB6-0x00451AE4: the float root, then its float reciprocal (`FDIVRP`, stored at 0x00451AC6), multiplied
/// into each component: k * c, not c / length.
#[test]
fn normalized_0x00451a30_multiplies_by_the_float_reciprocal() {
    for (v, expected) in [
        (Vec3::new(3.0, 4.0, 0.0), [0x3F19_999A, 0x3F4C_CCCD, 0]),
        (Vec3::new(2.0, 3.0, 6.0), [0x3E92_4925, 0x3EDB_6DB8, 0x3F5B_6DB8]),
        (Vec3::new(1.0, 1.0, 1.0), [0x3F13_CD3A; 3]),
        (Vec3::new(-0.3, 0.7, 1.1), [0xBE65_9CB2, 0x3F05_F0BD, 0x3F52_7A4D]),
    ] {
        assert_eq!(v.normalized().to_array().map(f32::to_bits), expected, "{v:?}");
    }
}

/// 0x00451A5B-0x00451A64 (`normalized`) and 0x004EDE85-0x004EDE8E (`normalized_or_x_axis`): a NaN makes the compare
/// unordered (C0, C2 and C3 set, even parity), so the `JP` is taken and the vector is scaled: NaN, not (1, 0, 0).
#[test]
fn both_normalizes_scale_a_nan() {
    for normalize in [Vec3::normalized, Vec3::normalized_or_x_axis] {
        for v in [Vec3::new(f32::NAN, 1.0, 0.0), Vec3::new(0.0, 0.0, f32::NAN)] {
            assert!(normalize(v).to_array().into_iter().all(f32::is_nan));
        }
    }
}

/// 0x0057BEC0: no guard, so the zero vector is NaN, where 0x00451A30 gives (1, 0, 0).
#[test]
fn the_unguarded_normalize_makes_zero_a_nan() {
    assert!(Vec3::ZERO.normalized_unguarded().x.is_nan());
    let unit = Vec3::new(0.0, 3.0, 4.0).normalized_unguarded();
    assert!((unit.length() - 1.0).abs() < 1e-6);
}
