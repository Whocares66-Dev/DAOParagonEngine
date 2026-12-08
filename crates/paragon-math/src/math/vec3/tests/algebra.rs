//! Equality, length, distance, dot/cross, arithmetic operators, rotation, projection, and lerp tests for [`Vec3`].

use super::super::Vec3;
use super::near;
use crate::math::Vec2;

/// 0x004D4EB0: three float compares, so a NaN component equals nothing and the two zeros are equal.
#[test]
fn equality_is_three_float_compares() {
    assert_eq!(Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, 2.0, 3.0));
    assert_ne!(Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, 2.0, 3.5));
    assert_eq!(Vec3::new(0.0, -0.0, 0.0), Vec3::ZERO);
    let nan = Vec3::new(f32::NAN, 0.0, 0.0);
    assert_ne!(nan, nan);
}

/// 0x00451990: sqrt((y² + x²) + z²), and 0 for the zero vector (no guard, no fallback).
#[test]
fn magnitude_is_the_root_of_the_squares_and_zero_for_zero() {
    assert_eq!(Vec3::new(3.0, 4.0, 12.0).length(), 13.0);
    assert_eq!(Vec3::ZERO.length(), 0.0);
    assert!(Vec3::new(f32::NAN, 0.0, 0.0).length().is_nan());
}

/// 0x00451990 sums x's and y's squares before z's (`FADDP` at 0x004519A6, then 0x004519AA): the last bit is that
/// order's, not z-first's.
#[test]
fn magnitude_sums_x_and_y_before_z() {
    let v = Vec3::new(1.0e4, 3.0e-1, 4.0e-1);
    let [x, y, z] = v.to_array().map(f64::from);
    assert_eq!(
        v.length().to_bits(),
        (((y * y + x * x) + z * z) as f32).sqrt().to_bits()
    );
}

/// 0x004519D0 and 0x0045B080: the difference in single precision first, then the same sum as the magnitude's.
#[test]
fn distance_is_the_magnitude_of_the_float_difference() {
    let (a, b) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 6.0, 15.0));
    assert_eq!(a.distance(b), 13.0);
    assert_eq!(a.distance_squared(b), 169.0);
    assert_eq!(a.distance(b), b.distance(a));
    assert_eq!(a.distance(a), 0.0);
    let (p, q) = (Vec3::new(1.0e8, 0.0, 0.0), Vec3::new(1.0e8 + 8.0, 3.0, 0.0));
    assert_eq!(
        p.distance(q),
        (q - p).length(),
        "the difference is rounded to floats before it is squared"
    );
}

/// 0x008D8B60: the 3-D dot product, z counted. Each product is the same pair's, so the order of the vectors is
/// nothing. There is no test: a NaN anywhere is a NaN, a zero vector gives 0.
#[test]
fn dot3_is_the_symmetric_unguarded_dot_product_in_3d() {
    let (a, b) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, -5.0, 6.0));
    assert_eq!(a.dot(b), 12.0);
    assert_eq!(Vec3::Z.dot(Vec3::Z), 1.0);
    assert_eq!(Vec3::X.dot(Vec3::Y), 0.0);
    let (a, b) = (Vec3::new(3.0e-4, 1.0e4, 7.0e-4), Vec3::new(0.3, -1.7, 2.9));
    assert_eq!(a.dot(b).to_bits(), b.dot(a).to_bits());
    let v = Vec3::new(1.0, 2.0, 3.0);
    assert!(Vec3::new(0.0, 0.0, f32::NAN).dot(v).is_nan());
    assert!(v.dot(Vec3::new(f32::NAN, 0.0, 0.0)).is_nan());
    assert_eq!(Vec3::ZERO.dot(v), 0.0);
}

/// 0x008D8B72 adds y*y' and x*x' before z*z' joins at 0x008D8B7A: where y and x cancel, a z of 1 survives, which
/// z joined to either first would lose.
#[test]
fn dot3_sums_y_and_x_before_z() {
    let big = 2.0_f32.powi(60);
    let a = Vec3::new(-big, big, 1.0);
    assert_eq!(a.dot(Vec3::new(1.0, 1.0, 1.0)), 1.0);
}

/// 0x008D8B6B to 0x008D8B7A under the game's single-precision x87 (no D3DCREATE_FPU_PRESERVE, 0x00865610): each
/// product and each sum is rounded to a float. 2^24 + 1 is 2^24 as a float, and 1 more is lost again, where sums
/// kept wider would end at 2^24 + 2; (1 + 2^-12)² loses its 2^-24 as a float, so less 1 + 2^-11 it is 0.
#[test]
fn dot3_rounds_each_product_and_sum_to_a_float() {
    let a = Vec3::new(1.0, 16_777_216.0, 1.0);
    assert_eq!(a.dot(Vec3::new(1.0, 1.0, 1.0)), 16_777_216.0);
    let x = 1.0 + 2.0_f32.powi(-12);
    let a = Vec3::new(x, 1.0 + 2.0_f32.powi(-11), 0.0);
    assert_eq!(a.dot(Vec3::new(x, -1.0, 0.0)), 0.0);
    let (a, b) = (Vec3::new(3.0e-4, 1.0e4, 7.0e-4), Vec3::new(0.3, -1.7, 2.9));
    assert_eq!(a.dot(b).to_bits(), (a.y * b.y + a.x * b.x + a.z * b.z).to_bits());
}

/// 0x00451AF0: right-handed, x cross y is z, and a vector crossed with itself is zero.
#[test]
fn cross_is_right_handed() {
    assert_eq!(Vec3::X.cross(Vec3::Y), Vec3::Z);
    assert_eq!(Vec3::Y.cross(Vec3::Z), Vec3::X);
    assert_eq!(Vec3::Z.cross(Vec3::X), Vec3::Y);
    assert_eq!(Vec3::Y.cross(Vec3::X), -Vec3::Z);
    let v = Vec3::new(1.5, -2.0, 0.25);
    assert_eq!(v.cross(v), Vec3::ZERO);
}

/// The inlined operations: component by component in single precision.
#[test]
fn add_sub_scale_and_negate_work_by_component() {
    let (a, b) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.5, -1.0, 4.0));
    assert_eq!(a + b, Vec3::new(1.5, 1.0, 7.0));
    assert_eq!(a - b, Vec3::new(0.5, 3.0, -1.0));
    assert_eq!(a * 2.0, Vec3::new(2.0, 4.0, 6.0));
    assert_eq!(-a, Vec3::new(-1.0, -2.0, -3.0));
    let mut c = a;
    c += b;
    c -= a;
    c *= 2.0;
    assert_eq!(c, Vec3::new(1.0, -2.0, 8.0));
    assert_eq!(a.xy(), Vec2::new(1.0, 2.0));
    assert_eq!(Vec3::from_array(a.to_array()), a);
}

/// `Vector3::Scale3` (0x008D8B00): each of x, y and z times the scalar, the exact product rounded once to a float
/// (`FSTP float` at 0x008D8B14, 0x008D8B1B and 0x008D8B21). With `out` the same vector as `v`, each part is read
/// (0x008D8B04, 0x008D8B16, 0x008D8B1E) before its own store, so scaling in place gives what scaling into a fresh
/// vector does.
#[test]
fn scale3_0x008d8b00_scales_each_component_rounded_once_to_a_float() {
    assert_eq!(Vec3::new(1.0, -2.0, 3.0) * 2.5, Vec3::new(2.5, -5.0, 7.5));
    let (v, s) = (Vec3::new(1.1, 2.2, -3.3), 0.7_f32);
    let once = |c: f32| (f64::from(c) * f64::from(s)) as f32;
    assert_eq!(v * s, Vec3::new(once(v.x), once(v.y), once(v.z)));
    assert_eq!(Vec3::new(1.0, 2.0, 3.0) * 0.0, Vec3::ZERO);
    let mut in_place = v;
    in_place *= 0.7;
    assert_eq!(in_place, v * 0.7);
    assert_eq!(in_place.to_array(), [1.1_f32 * 0.7, 2.2_f32 * 0.7, -3.3_f32 * 0.7]);
}

/// 0x0053DFA0: the right-handed turn c v + (1 - c)(a.v) a + s (a x v) about the axis as given; the cosine and 1 - c
/// are rounded to floats, so a float quarter turn (cosine -4.4e-8, 1 - c rounding to 1) lands exactly on the axis.
/// About a unit axis the vector turns by the angle, its length and its part along the axis kept.
#[test]
fn rotate_about_axis_is_the_right_handed_rodrigues_turn() {
    let quarter = std::f32::consts::FRAC_PI_2;
    assert_eq!(
        Vec3::Y.rotate_about_axis(Vec3::X, quarter),
        Vec3::Z,
        "+y to +z about +x"
    );
    assert_eq!(
        Vec3::X.rotate_about_axis(Vec3::Z, quarter),
        Vec3::Y,
        "+x to +y about +z"
    );
    assert!(near(Vec3::Z.rotate_about_axis(Vec3::Y, quarter), Vec3::X));
    let (v, a, angle) = (Vec3::new(0.3, -0.2, 0.9), Vec3::new(0.6, 0.0, 0.8), 0.7f32);
    assert_eq!(v.rotate_about_axis(a, 0.0), v, "no turn");
    assert_eq!(
        Vec3::X.rotate_about_axis(Vec3::new(0.0, 0.0, 2.0), quarter),
        Vec3::new(0.0, 2.0, 0.0),
        "the axis is not normalised"
    );
    let (s, c) = (f64::from(angle).sin(), f64::from(angle).cos());
    let [vx, vy, vz] = v.to_array().map(f64::from);
    let [ax, ay, az] = a.to_array().map(f64::from);
    let dot = ax * vx + ay * vy + az * vz;
    let x = [ay * vz - az * vy, az * vx - ax * vz, ax * vy - ay * vx];
    let got = v.rotate_about_axis(a, angle).to_array();
    for i in 0..3 {
        let want = c * [vx, vy, vz][i] + (1.0 - c) * dot * [ax, ay, az][i] + s * x[i];
        assert!((f64::from(got[i]) - want).abs() < 1e-6, "{got:?} {want}");
    }
    let v = Vec3::new(1.0, 2.0, 3.0);
    let axis = Vec3::new(1.0, 1.0, 0.0).normalized();
    let turned = v.rotate_about_axis(axis, 0.7);
    assert!((turned.length_squared() - v.length_squared()).abs() < 1e-4);
    assert!((turned.dot(axis) - v.dot(axis)).abs() < 1e-5);
}

/// `Vector3::RotateAboutAxis` 0x0053DFA0: the axis as given; a zero axis leaves the diagonal `1 - (1 - cos)`, the
/// vector scaled by the cosine.
#[test]
fn rotate_about_a_zero_axis_scales_by_the_cosine() {
    let angle = 1.0_f32;
    let t = (1.0 - f64::from(angle.cos())) as f32;
    let scale = (1.0 - f64::from(t)) as f32;
    let turned = Vec3::new(1.0, 2.0, 3.0).rotate_about_axis(Vec3::ZERO, angle).to_array();
    for (got, v) in turned.iter().zip([1.0_f32, 2.0, 3.0]) {
        assert!((got - v * scale).abs() < 1e-6, "{turned:?}");
    }
}

/// 0x004D47E0: the vector times the float reciprocal of the scalar, which is not each component divided.
#[test]
fn divide_scalar_multiplies_by_the_float_reciprocal() {
    let k = 1.0 / 3.0_f32;
    assert_eq!(
        Vec3::new(10.0, -7.0, 0.1).divide_scalar(3.0),
        Vec3::new(10.0 * k, -7.0 * k, 0.1 * k)
    );
    assert_ne!(Vec3::new(10.0, 0.0, 0.0).divide_scalar(3.0).x, 10.0 / 3.0_f32);
    assert_eq!(Vec3::new(2.0, 4.0, 8.0).divide_scalar(0.5), Vec3::new(4.0, 8.0, 16.0));
}

/// `Vector3::ProjectOnto` (0x0076EA20): b scaled by a.b / b.b, each component k times b's (0x0076EA6E..0x0076EA87).
/// Rows: the projection on b and on any multiple of it, of either sign, is the same vector; a perpendicular
/// projects to zero; a pointing away from b gives a negative factor, the result along -b; z is in the dot
/// (0x0076EA3C.. 0x0076EA43) and in b.b (0x0076EA5C), so a's z moves the result along a b with a z.
#[test]
fn project_onto_scales_b_by_the_dot_over_its_squared_length() {
    let v = Vec3::new;
    for (a, b, want) in [
        (v(2.0, 3.0, 7.0), v(1.0, 1.0, 0.0), v(2.5, 2.5, 0.0)),
        (Vec3::X, v(2.0, 0.0, 0.0), Vec3::X),
        (v(2.0, 3.0, 7.0), v(4.0, 4.0, 0.0), v(2.5, 2.5, 0.0)),
        (v(2.0, 3.0, 7.0), v(-2.0, -2.0, 0.0), v(2.5, 2.5, 0.0)),
        (v(1.0, -1.0, 5.0), v(1.0, 1.0, 0.0), Vec3::ZERO),
        (v(-3.0, -3.0, 0.0), v(1.0, 1.0, 0.0), v(-3.0, -3.0, 0.0)),
        (v(0.0, 2.0, 4.0), v(0.0, 1.0, 1.0), v(0.0, 3.0, 3.0)),
        (v(0.0, 2.0, 0.0), v(0.0, 1.0, 1.0), v(0.0, 1.0, 1.0)),
    ] {
        assert_eq!(a.project_onto(b), want, "{a:?} onto {b:?}");
    }
}

/// 0x0076EA20: no guard on b: a zero b is 0/0 at the FDIV (0x0076EA66), every component NaN.
#[test]
fn project_onto_a_zero_vector_is_nan() {
    let p = Vec3::new(1.0, 2.0, 3.0).project_onto(Vec3::ZERO);
    assert!(p.to_array().iter().all(|c| c.is_nan()));
}

/// 0x005B0DB0: each component is a times (1 - t) plus b times t, each term rounded to a float.
#[test]
fn vector3_lerp_weighs_each_end_by_its_share() {
    let (a, b, t) = (Vec3::new(3.0, -1.5, 0.2), Vec3::new(7.0, 2.25, -0.6), 0.3f32);
    let s = 1.0f32 - t;
    let want = Vec3::new(a.x * s + b.x * t, a.y * s + b.y * t, a.z * s + b.z * t);
    assert_eq!(a.lerp(b, t), want);
    // Not a + (b - a) * t: with a large a, at t = 1 that loses b, where the exe's form keeps it.
    let (a, b) = (Vec3::new(1e8, 1e8, 1e8), Vec3::new(1.0, 1.0, 1.0));
    assert_eq!(a + (b - a) * 1.0, Vec3::ZERO);
    assert_eq!(a.lerp(b, 1.0), b);
}

/// 0x005B0DB0: t 0 gives a and t 1 gives b, exactly; t is not clamped, so past either end the line goes on.
#[test]
fn vector3_lerp_is_exact_at_its_ends_and_extrapolates_past_them() {
    let (a, b) = (Vec3::new(0.1, 1e8, -3.7), Vec3::new(1e-3, 1.0, 9.9));
    assert_eq!(a.lerp(b, 0.0), a);
    assert_eq!(a.lerp(b, 1.0), b);
    assert_eq!(b.lerp(a, 1.0), a);
    let (a, b) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(2.0, 4.0, 7.0));
    assert_eq!(a.lerp(b, 2.0), Vec3::new(3.0, 6.0, 11.0));
    assert_eq!(a.lerp(b, -1.0), Vec3::new(0.0, 0.0, -1.0));
}

/// 0x005B0DB0: each output component comes from that component of a and b alone.
#[test]
fn vector3_lerp_keeps_its_components_apart() {
    let base = Vec3::new(1.0, 2.0, 3.0).lerp(Vec3::new(5.0, 6.0, 7.0), 0.25);
    let moved = Vec3::new(1.0, 100.0, 3.0).lerp(Vec3::new(5.0, -50.0, 7.0), 0.25);
    assert_eq!((moved.x, moved.z), (base.x, base.z));
    assert_eq!(base, Vec3::new(2.0, 3.0, 4.0));
}
