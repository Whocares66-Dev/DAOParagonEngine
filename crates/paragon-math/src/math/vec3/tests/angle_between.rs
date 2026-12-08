//! `AngleBetweenUnit`, `AngleBetween`, and `SignedAngleBetween` tests for [`Vec3`].

use super::super::{NO_DIRECTION_SQUARED, Vec3};
use super::quarter_degrees;
use crate::math::angle::DEGREES_PER_RADIAN;

/// 0x004D4BF0: the unit vectors' angle in degrees by the exe's factor; a dot at or past 1 either way is 0 or pi
/// exactly.
#[test]
fn the_angle_between_unit_vectors_in_degrees() {
    let quarter = Vec3::X.angle_between_unit_degrees(Vec3::Y);
    assert_eq!(quarter, quarter_degrees());
    assert!((quarter - 90.0).abs() < 1e-3);
    assert_eq!(Vec3::X.angle_between_unit_degrees(Vec3::X), 0.0);
    assert!((Vec3::X.angle_between_unit_degrees(-Vec3::X) - 180.0).abs() < 1e-3);
    assert_eq!(
        Vec3::Z.angle_between_unit_degrees(Vec3::Y),
        quarter,
        "three components count"
    );
}

/// 0x004D4B80: a dot of 1 or more is exactly 0 (`FLDZ` at 0x004D4BBD, kept by `TEST AH, 0x41`), not acos of a
/// rounded dot; a dot of -1 or less is exactly the float pi at 0x00AF0E40 (0x004D4BCC).
#[test]
fn angle_between_unit_0x004d4b80_is_zero_or_pi_at_a_dot_of_one_or_more() {
    let pi = std::f32::consts::PI;
    assert_eq!(Vec3::X.angle_between_unit(Vec3::X), 0.0);
    let v = Vec3::new(0.6, 0.0, 0.8);
    assert_eq!(v.angle_between_unit(v), 0.0);
    assert_eq!(Vec3::new(2.0, 0.0, 0.0).angle_between_unit(Vec3::X), 0.0);
    assert_eq!(Vec3::X.angle_between_unit(-Vec3::X), pi);
    assert_eq!(Vec3::new(0.0, -3.0, 0.0).angle_between_unit(Vec3::Y), pi);
}

/// 0x004D4B80: a dot below 1 in size goes to `_CIacos` (CALL 0x008E5ED0 at 0x004D4BDB): acos of the dot rounded to
/// a float (y, then x, then z, stored at 0x004D4B9C), the result rounded to a float (0x004D4BE0).
#[test]
fn angle_between_unit_0x004d4b80_is_acos_of_the_float_dot_below_one() {
    assert_eq!(Vec3::X.angle_between_unit(Vec3::Y), std::f32::consts::FRAC_PI_2);
    let sixty = Vec3::new(0.5, 0.75f32.sqrt(), 0.0);
    let angle = sixty.angle_between_unit(Vec3::X);
    assert_eq!(angle, 0.5f64.acos() as f32);
    assert!((angle - std::f32::consts::FRAC_PI_3).abs() < 1e-6);
    let (a, b) = (Vec3::new(0.6, 0.0, 0.8), Vec3::new(0.0, 0.6, 0.8));
    let dot = a.y * b.y + a.x * b.x + a.z * b.z;
    assert_eq!(a.angle_between_unit(b), f64::from(dot).acos() as f32);
}

/// 0x004D4B80 does not normalise: the raw dot decides, so the zero vector is acos(0), a right angle, and a long
/// vector's dot past 1 is 0 or pi whatever its true angle.
#[test]
fn angle_between_unit_0x004d4b80_takes_the_raw_dot_unnormalised() {
    assert_eq!(Vec3::ZERO.angle_between_unit(Vec3::Y), std::f32::consts::FRAC_PI_2);
    assert_eq!(Vec3::ZERO.angle_between_unit(Vec3::ZERO), std::f32::consts::FRAC_PI_2);
    assert_eq!(Vec3::new(3.0, 3.0, 0.0).angle_between_unit(Vec3::X), 0.0);
    assert_eq!(
        Vec3::new(-3.0, 3.0, 0.0).angle_between_unit(Vec3::X),
        std::f32::consts::PI
    );
    let half = Vec3::new(0.5, 0.0, 0.0);
    assert_eq!(half.angle_between_unit(Vec3::X), 0.5f64.acos() as f32);
}

/// 0x004D4B80: a NaN dot makes the compare at 0x004D4BB0 unordered, C0 set, so it goes to acos and gives NaN.
#[test]
fn angle_between_unit_0x004d4b80_gives_nan_for_a_nan_dot() {
    assert!(Vec3::new(f32::NAN, 0.0, 0.0).angle_between_unit(Vec3::X).is_nan());
    assert!(Vec3::X.angle_between_unit(Vec3::new(0.0, 0.0, f32::NAN)).is_nan());
}

/// 0x004D4D10: the radians of 0x004D4CC0 times the double at 0x00AF0E50 (FMUL 0x004D4D20), rounded to a float (FSTP
/// 0x004D4D26), so a quarter turn is not exactly 90. It keeps the radians' sign: counterclockwise from a to b
/// positive, clockwise negative.
#[test]
fn signed_angle_between_is_the_radians_times_the_exe_constant() {
    let b = Vec3::new(0.6, 0.8, 0.0);
    for (a, b) in [
        (Vec3::X, Vec3::Y),
        (Vec3::X, b),
        (Vec3::Y, Vec3::X),
        (Vec3::X, Vec3::new(0.6, -0.8, 0.0)),
    ] {
        let radians = a.signed_angle_between_radians(b);
        assert_eq!(
            a.signed_angle_between(b),
            (f64::from(radians) * DEGREES_PER_RADIAN) as f32,
            "{a:?} {b:?}"
        );
    }
    assert_eq!(Vec3::X.signed_angle_between(Vec3::Y), quarter_degrees());
    assert_eq!(Vec3::Y.signed_angle_between(Vec3::X), -quarter_degrees());
    assert_ne!(Vec3::X.signed_angle_between(Vec3::Y), 90.0);
}

/// 0x004D4CC0's size is AngleBetweenUnit's (0x004D4B80): acos of the 3D dot, rounded to a float.
#[test]
fn the_signed_angles_size_is_the_acos_of_the_dot() {
    let b = Vec3::new(0.6, 0.8, 0.0);
    assert_eq!(
        Vec3::X.signed_angle_between_radians(b),
        f64::from(0.6_f32).acos() as f32
    );
    assert_eq!(
        Vec3::X.signed_angle_between_radians(Vec3::Y),
        std::f64::consts::FRAC_PI_2 as f32
    );
}

/// AngleBetweenUnit's ends (0x004D4BB0): a dot of magnitude 1 or more is 0 or pi exactly, never a NaN, and pi comes
/// back positive (the cross of two opposite ground vectors is 0).
#[test]
fn a_dot_past_one_is_zero_or_pi_exactly() {
    let long = Vec3::new(1.001, 0.0, 0.0);
    assert_eq!(long.signed_angle_between_radians(long), 0.0);
    assert_eq!(
        long.signed_angle_between_radians(Vec3::new(-1.001, 0.0, 0.0)),
        std::f32::consts::PI
    );
}

/// The angle is negated exactly when the xy cross b.y*a.x - a.y*b.x is below 0 (FCHS 0x004D4CF7): counterclockwise
/// from a to b is positive, clockwise negative.
#[test]
fn the_signed_angle_is_negative_clockwise() {
    let quarter = std::f64::consts::FRAC_PI_2 as f32;
    assert_eq!(Vec3::X.signed_angle_between_radians(Vec3::Y), quarter);
    assert_eq!(Vec3::Y.signed_angle_between_radians(Vec3::X), -quarter);
    assert_eq!(
        Vec3::X.signed_angle_between_radians(Vec3::new(0.6, -0.8, 0.0)),
        -(f64::from(0.6_f32).acos() as f32)
    );
    assert_eq!(
        Vec3::Y.signed_angle_between_radians(Vec3::new(-0.6, 0.8, 0.0)),
        f64::from(0.8_f32).acos() as f32
    );
}

/// A cross of exactly 0 is not negated (0x004D4CF5 jumps over FCHS on equal): the same vector is 0 and the opposite
/// one +pi, in either order, in radians and in degrees (0x004D4D10).
#[test]
fn a_zero_cross_leaves_the_angle_positive() {
    let pi = std::f32::consts::PI;
    let half = (f64::from(pi) * DEGREES_PER_RADIAN) as f32;
    let west = -Vec3::X;
    assert_eq!(Vec3::X.signed_angle_between_radians(Vec3::X), 0.0);
    assert_eq!(Vec3::X.signed_angle_between_radians(west), pi);
    assert_eq!(west.signed_angle_between_radians(Vec3::X), pi);
    assert_eq!(Vec3::Y.signed_angle_between_radians(-Vec3::Y), pi);
    assert_eq!(Vec3::X.signed_angle_between(Vec3::X), 0.0);
    assert_eq!(Vec3::X.signed_angle_between(west), half);
    assert_eq!(west.signed_angle_between(Vec3::X), half);
}

/// Only x and y decide the sign; z enters the size alone, through the 3D dot.
#[test]
fn z_changes_the_size_but_not_the_sign() {
    let size = f64::from(0.6_f32).acos() as f32;
    // Straight up from east: cross 0, dot 0.
    assert_eq!(
        Vec3::X.signed_angle_between_radians(Vec3::Z),
        std::f64::consts::FRAC_PI_2 as f32
    );
    // Tilted east: cross 0, so positive whatever the z's sign.
    assert_eq!(Vec3::X.signed_angle_between_radians(Vec3::new(0.6, 0.0, 0.8)), size);
    assert_eq!(Vec3::X.signed_angle_between_radians(Vec3::new(0.6, 0.0, -0.8)), size);
    // Tilted to the right of east, its z up or down: the dot 0.6, the cross -0.48, negative.
    assert_eq!(Vec3::X.signed_angle_between_radians(Vec3::new(0.6, -0.48, 0.64)), -size);
    assert_eq!(
        Vec3::X.signed_angle_between_radians(Vec3::new(0.6, -0.48, -0.64)),
        -size
    );
}

/// Swapping the vectors keeps the size (the dot is symmetric) and flips the sign of a nonzero cross.
#[test]
fn swapping_the_vectors_flips_the_sign() {
    let pairs = [
        (Vec3::X, Vec3::Y),
        (Vec3::new(0.6, 0.8, 0.0), Vec3::new(-0.8, 0.6, 0.0)),
        (Vec3::new(0.0, 0.6, 0.8), Vec3::new(0.8, 0.0, 0.6)),
    ];
    for (a, b) in pairs {
        let ab = a.signed_angle_between_radians(b);
        assert_ne!(ab, 0.0);
        assert_eq!(ab, -b.signed_angle_between_radians(a), "{a:?} {b:?}");
    }
}

/// 0x004D4C20 reads x and y alone: z is replaced by 0 (FLDZ 0x004D4C40), so any z, a NaN too, gives the ground
/// angle.
#[test]
fn angle_between_radians_ignores_z() {
    let flat = Vec3::new(0.6, 0.8, 0.0).angle_between_radians(Vec3::X);
    assert_eq!(
        Vec3::new(0.6, 0.8, 5.0).angle_between_radians(Vec3::new(1.0, 0.0, -3.0)),
        flat
    );
    assert_eq!(
        Vec3::new(0.6, 0.8, f32::NAN).angle_between_radians(Vec3::new(1.0, 0.0, f32::NAN)),
        flat
    );
    assert_eq!(
        Vec3::Z.angle_between_radians(Vec3::X),
        0.0,
        "straight up is no direction on the ground"
    );
    assert_eq!(
        Vec3::new(0.0, 1.0, 1.0).angle_between_radians(Vec3::X),
        std::f64::consts::FRAC_PI_2 as f32,
        "not the 3-D 45 degrees"
    );
}

/// A vector whose squared ground length is at or under 1e-6 (Normalized 0x00451A30) counts as +x: the angle from it
/// is the other vector's angle from +x, whatever way it pointed.
#[test]
fn angle_between_radians_takes_a_too_short_vector_as_plus_x() {
    let quarter = std::f64::consts::FRAC_PI_2 as f32;
    assert_eq!(Vec3::ZERO.angle_between_radians(Vec3::Y), quarter);
    assert_eq!(Vec3::Y.angle_between_radians(Vec3::ZERO), quarter);
    // Pointing down -y, but too short: +x, a quarter turn from +y, not pi.
    let tiny = (NO_DIRECTION_SQUARED * 0.25).sqrt();
    assert_eq!(Vec3::new(0.0, -tiny, 0.0).angle_between_radians(Vec3::Y), quarter);
    assert_eq!(Vec3::new(-tiny, 0.0, 0.0).angle_between_radians(Vec3::X), 0.0);
    // Long enough: its own direction.
    assert_eq!(
        Vec3::new(0.0, -0.5, 0.0).angle_between_radians(Vec3::Y),
        std::f32::consts::PI
    );
}

/// The lengths do not count, only the directions: the angle is AngleBetweenUnit (0x004D4B80) of the two unit
/// vectors.
#[test]
fn angle_between_radians_does_not_depend_on_length() {
    let base = Vec3::new(3.0, 4.0, 0.0).angle_between_radians(Vec3::new(4.0, 0.0, 0.0));
    assert_eq!(Vec3::new(6.0, 8.0, 0.0).angle_between_radians(Vec3::X), base);
    assert_eq!(
        Vec3::new(0.75, 1.0, 0.0).angle_between_radians(Vec3::new(0.5, 0.0, 0.0)),
        base
    );
    assert!((f64::from(base) - 0.6f64.acos()).abs() < 1e-6, "{base}");
}

/// The angle is unsigned, in [0, pi], and the same either way round and either side (no cross sign, unlike
/// 0x004D4CC0).
#[test]
fn angle_between_radians_is_unsigned_and_symmetric() {
    let left = Vec3::new(0.6, 0.8, 0.0);
    let right = Vec3::new(0.6, -0.8, 0.0);
    let a = Vec3::X.angle_between_radians(left);
    assert!(a > 0.0 && a < std::f32::consts::PI);
    assert_eq!(left.angle_between_radians(Vec3::X), a);
    assert_eq!(Vec3::X.angle_between_radians(right), a);
    assert_eq!(right.angle_between_radians(Vec3::X), a);
    let (p, q) = (Vec3::new(-3.0, 1.0, 0.0), Vec3::new(2.0, -5.0, 0.0));
    let wide = p.angle_between_radians(q);
    assert_eq!(q.angle_between_radians(p), wide);
    assert!((0.0..=std::f32::consts::PI).contains(&wide));
}

/// Parallel vectors give exactly 0 and opposite ones exactly pi (AngleBetweenUnit's compare at 0x004D4BB0), never a
/// NaN.
#[test]
fn angle_between_radians_is_exactly_zero_or_pi_at_the_ends() {
    let pi = std::f32::consts::PI;
    assert_eq!(Vec3::X.angle_between_radians(Vec3::new(5.0, 0.0, 0.0)), 0.0);
    assert_eq!(Vec3::X.angle_between_radians(Vec3::new(-2.0, 0.0, 0.0)), pi);
    assert_eq!(Vec3::new(0.0, 3.0, 0.0).angle_between_radians(Vec3::Y), 0.0);
    assert_eq!(Vec3::Y.angle_between_radians(Vec3::new(0.0, -3.0, 0.0)), pi);
    assert_eq!(Vec3::ZERO.angle_between_radians(-Vec3::X), pi);
}

/// `Vector3::AngleBetween` (0x004D4C90, through `AngleBetweenRadians`) is these radians times the double at
/// 0x00AF0E50, rounded to a float: both vectors on the ground (z 0) and normalised, a vector too short for that
/// being (1, 0, 0).
#[test]
fn angle_between_is_the_radians_in_degrees_on_the_ground() {
    for (a, b) in [
        (Vec3::X, Vec3::Y),
        (Vec3::new(3.0, 4.0, 2.0), Vec3::new(-1.0, 0.5, 0.0)),
        (Vec3::ZERO, -Vec3::Y),
    ] {
        let radians = a.angle_between_radians(b);
        assert_eq!(a.angle_between(b), (f64::from(radians) * DEGREES_PER_RADIAN) as f32);
    }
    assert!((Vec3::Y.angle_between(Vec3::new(1.0, 0.0, 5.0)) - 90.0).abs() < 1e-3);
    assert_eq!(Vec3::Y.angle_between(Vec3::new(0.0, 1.0, -7.0)), 0.0);
    assert_eq!(
        Vec3::Z.angle_between(Vec3::X),
        0.0,
        "straight up is (1, 0, 0) on the ground"
    );
}
