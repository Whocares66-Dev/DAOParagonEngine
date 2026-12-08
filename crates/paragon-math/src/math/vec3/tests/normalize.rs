//! Normalization (`normalized`, `normalized_or_x_axis`, `normalized_unguarded`) tests for [`Vec3`].

use super::super::{NO_DIRECTION_SQUARED, NORMALIZE_MIN_LENGTH_SQUARED, Vec3};
use super::near;

/// The squared length as 0x00451A30 stores it (0x00451A4D): x² + y² summed, then z² added, each a float's result.
fn normalized_squared(v: Vec3) -> f32 {
    (v.x * v.x + v.y * v.y) + v.z * v.z
}

/// 0x00451A61-0x00451AB0: a squared length under [`NO_DIRECTION_SQUARED`] (0x00AE7094), zero included, gives
/// exactly (1, 0, 0), whatever way the vector pointed.
#[test]
fn normalized_0x00451a30_is_x_under_the_epsilon() {
    assert_eq!(Vec3::ZERO.normalized(), Vec3::X);
    for v in [
        Vec3::new(0.0, 0.0, 5e-4),
        Vec3::new(0.0, -3e-4, 0.0),
        Vec3::new(-5e-4, 5e-4, -5e-4),
        Vec3::new(-1e-4, 0.0, 0.0),
    ] {
        assert!(normalized_squared(v) < NO_DIRECTION_SQUARED);
        assert_eq!(v.normalized(), Vec3::X, "{v:?}");
    }
}

/// 0x00451A64: a squared length equal to the epsilon sets C3 alone, odd parity, so the `JP` is not taken: (1, 0,
/// 0). The next float up is scaled.
#[test]
fn normalized_0x00451a30_is_x_exactly_at_the_epsilon() {
    let s = NO_DIRECTION_SQUARED.sqrt();
    let near_s = |i: i32| f32::from_bits((s.to_bits() as i32 + i) as u32);
    let at = (-8..=8)
        .flat_map(|i| (0..=16).map(move |j| Vec3::new(0.0, near_s(i), j as f32 * 2.5e-8)))
        .find(|v| normalized_squared(*v) == NO_DIRECTION_SQUARED)
        .expect("a vector squaring to the epsilon exactly");
    assert_eq!(at.normalized(), Vec3::X);
    let above = Vec3::new(0.0, near_s(9), 0.0);
    assert!(normalized_squared(above) > NO_DIRECTION_SQUARED);
    assert!(near(above.normalized(), Vec3::Y));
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
    for v in [
        Vec3::new(3.0, 4.0, 0.0),
        Vec3::new(2.0, 3.0, 6.0),
        Vec3::new(1.0, 1.0, 1.0),
        Vec3::new(-0.3, 0.7, 1.1),
    ] {
        let k = 1.0 / normalized_squared(v).sqrt();
        assert_eq!(v.normalized(), Vec3::new(k * v.x, k * v.y, k * v.z), "{v:?}");
    }
}

/// 0x00451A5B-0x00451A64 (`normalized`) and 0x004EDE85-0x004EDE8E (`normalized_or_x_axis`): a NaN makes the compare
/// unordered (C0, C2 and C3 set, even parity), so the `JP` is taken and the vector is scaled: NaN, not (1, 0, 0).
#[test]
fn both_normalizes_scale_a_nan() {
    for normalize in [Vec3::normalized, Vec3::normalized_or_x_axis] {
        let n = normalize(Vec3::new(f32::NAN, 1.0, 0.0));
        assert!(n.x.is_nan() && n.y.is_nan());
        let n = normalize(Vec3::new(0.0, 0.0, f32::NAN));
        assert!(n.z.is_nan());
        assert_ne!(n, Vec3::X);
    }
    assert!(Vec3::new(f32::NAN, 1.0, 0.0).normalized().z.is_nan());
}

/// The squared length as 0x004EDE50 takes it: y² + x², then z², rounded once to a float (0x004EDE77).
fn exe_squared(v: Vec3) -> f32 {
    let [x, y, z] = v.to_array().map(f64::from);
    ((y * y + x * x) + z * z) as f32
}

/// 0x004EDE50: a squared length at or under the float 1e-6 (0x00AF264C) is exactly (1, 0, 0), the zero vector too.
#[test]
fn normalized_or_x_axis_0x004ede50_is_x_at_or_under_the_minimum() {
    assert_eq!(Vec3::ZERO.normalized_or_x_axis(), Vec3::X);
    let v = Vec3::new(0.0, 5e-4, -5e-4);
    assert!(exe_squared(v) <= NORMALIZE_MIN_LENGTH_SQUARED);
    assert_eq!(v.normalized_or_x_axis(), Vec3::X);
    assert_eq!(
        Vec3::new(-1e-4, 0.0, 0.0).normalized_or_x_axis(),
        Vec3::X,
        "not the vector's own sign"
    );
}

/// 0x004EDE8E: a squared length equal to the minimum has C3 alone set, odd parity, so the `JP` is not taken: X.
#[test]
fn normalized_or_x_axis_0x004ede50_is_x_exactly_at_the_minimum() {
    let s = NORMALIZE_MIN_LENGTH_SQUARED.sqrt();
    let near_s = |i: i32| f32::from_bits((s.to_bits() as i32 + i) as u32);
    let at = (-8..=8)
        .flat_map(|i| [0.0f32, 1e-7, 1.5e-7, 2e-7, 2.5e-7, 3e-7].map(move |z| Vec3::new(0.0, near_s(i), z)))
        .find(|v| exe_squared(*v) == NORMALIZE_MIN_LENGTH_SQUARED)
        .expect("a vector squaring to the minimum exactly");
    assert_eq!(at.normalized_or_x_axis(), Vec3::X);
    let above = Vec3::new(0.0, near_s(9), 0.0);
    assert!(exe_squared(above) > NORMALIZE_MIN_LENGTH_SQUARED);
    assert!(near(above.normalized_or_x_axis(), Vec3::Y));
}

/// 0x004EDE50 tests the squared length: a vector just over 0.001 long is made unit; one 0.0005 long is X.
#[test]
fn normalized_or_x_axis_0x004ede50_tests_the_float_squared_length() {
    assert!(near(Vec3::new(0.0, 0.0011, 0.0).normalized_or_x_axis(), Vec3::Y));
    assert!(near(
        Vec3::new(0.0, 0.0008, 0.0008).normalized_or_x_axis(),
        Vec3::new(0.0, 0.5f32.sqrt(), 0.5f32.sqrt())
    ));
    assert_eq!(Vec3::new(0.0, 0.0, 0.0005).normalized_or_x_axis(), Vec3::X);
}

/// 0x0057BEC0: no guard, so the zero vector is NaN, where 0x00451A30 gives (1, 0, 0).
#[test]
fn the_unguarded_normalize_makes_zero_a_nan() {
    assert!(Vec3::ZERO.normalized_unguarded().x.is_nan());
    let unit = Vec3::new(0.0, 3.0, 4.0).normalized_unguarded();
    assert!((unit.length() - 1.0).abs() < 1e-6);
}
