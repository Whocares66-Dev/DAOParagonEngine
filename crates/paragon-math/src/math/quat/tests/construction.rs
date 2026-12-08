//! Normalization, `FromAxisAngle`, and `FromTo` tests for [`Quat`].

use super::super::{FROM_TO_OPPOSITE_DOT, HALF_ANGLE, Quat, TOLERANCE, Vec3};
use super::near;

/// `Quaternion::Normalize` 0x0068CB00: a squared length under 1e-6 is the identity (0x0068CB63), a zero one
/// included; a longer one is scaled to unit length.
#[test]
fn a_tiny_quaternion_normalizes_to_the_identity_and_a_long_one_to_unit_length() {
    assert_eq!(Quat::from_xyzw(0.0, 0.0, 0.0, 0.0).normalize(), Quat::IDENTITY);
    assert_eq!(Quat::from_xyzw(0.0, 0.0, 5e-4, 0.0).normalize(), Quat::IDENTITY);
    let q = Quat::from_xyzw(1.0, 2.0, 3.0, 4.0).normalize();
    assert!((q.dot(q) - 1.0).abs() < 1e-6);
    assert!((q.w / q.x - 4.0).abs() < 1e-5);
    let nan = Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0).normalize();
    assert!(nan.x.is_nan(), "a NaN is scaled, not replaced (0x0068CB5F)");
}

/// `Quaternion::FromTo` (0x004EDF80), its opposite case (0x004EE097-0x004EE104): from exactly +y a half turn about
/// z, else about y; otherwise the turn takes `from` onto `to`.
#[test]
fn from_to_opposite_is_a_half_turn_about_z_from_y_else_about_y() {
    let xyzw = |q: Quat| [q.x, q.y, q.z, q.w];
    assert_eq!(
        xyzw(Quat::from_to(Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, -1.0, 0.0))),
        [0.0, 0.0, 1.0, 0.0]
    );
    assert_eq!(
        xyzw(Quat::from_to(Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.0, 0.0, -1.0))),
        [0.0, 1.0, 0.0, 0.0]
    );
    assert_eq!(
        xyzw(Quat::from_to(Vec3::new(0.0, 2.0, 0.0), Vec3::new(0.0, -1.0, 0.0))),
        [0.0, 1.0, 0.0, 0.0]
    );
    let turned = Quat::from_to(Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 3.0, 0.0)).rotate(Vec3::new(1.0, 0.0, 0.0));
    assert!(
        (turned.x).abs() < 1e-6 && (turned.y - 1.0).abs() < 1e-6 && turned.z.abs() < 1e-6,
        "{turned:?}"
    );
}

/// 0x004EE000, 0x004EE015: both vectors are made unit by `Vector3::NormalizedOrXAxis` (0x004EDE50) first, so a
/// vector's length does not matter and a zero vector is +x.
#[test]
fn from_to_normalizes_both_vectors_first_and_a_zero_one_is_x() {
    assert_eq!(
        Quat::from_to(Vec3::new(0.0, 0.0, 3.0), Vec3::new(4.0, 0.0, 0.0)),
        Quat::from_to(Vec3::Z, Vec3::X)
    );
    assert_eq!(Quat::from_to(Vec3::ZERO, Vec3::Y), Quat::from_to(Vec3::X, Vec3::Y));
    assert_eq!(Quat::from_to(Vec3::Y, Vec3::ZERO), Quat::from_to(Vec3::Y, Vec3::X));
    // A zero `from` is +x, so against -x the two are opposite, and being no UnitY, the half turn is about +y.
    assert_eq!(
        Quat::from_to(Vec3::ZERO, Vec3::new(-1.0, 0.0, 0.0)),
        Quat::from_xyzw(0.0, 1.0, 0.0, 0.0)
    );
}

/// 0x004EE105-0x004EE1F6: off the opposite case, (from x to) / sqrt(2(dot + 1)) and w = sqrt(2(dot + 1)) / 2, a
/// unit turn with w not negative that takes the unit `from` onto the unit `to`.
#[test]
fn from_to_is_the_shortest_arc_taking_from_onto_to() {
    for (from, to) in [
        (Vec3::new(1.0, 2.0, 3.0), Vec3::new(-2.0, 0.5, 1.0)),
        (Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.3, -0.4, 0.8)),
        (Vec3::new(-1.0, 0.2, 0.0), Vec3::new(0.9, 0.1, -0.5)),
    ] {
        let q = Quat::from_to(from, to);
        let (f, t) = (from.normalized_or_x_axis(), to.normalized_or_x_axis());
        let turned = q.rotate(f);
        assert!((turned - t).length() < 1e-5, "{from:?} {to:?}: {turned:?}");
        assert!((q.dot(q) - 1.0).abs() < 1e-5, "unit: {q:?}");
        let d = f64::from(f.dot(t));
        let scale = (2.0 * (d + 1.0)).sqrt();
        assert!((f64::from(q.w) - scale / 2.0).abs() < 1e-6, "w: {q:?}");
        let cross = f.cross(t);
        for (got, c) in [(q.x, cross.x), (q.y, cross.y), (q.z, cross.z)] {
            assert!((f64::from(got) - f64::from(c) / scale).abs() < 1e-6, "{q:?}");
        }
    }
}

/// 0x004EE142-0x004EE16C: the cross is (fy tz - ty fz, fz tx - fx tz, ty fx - fy tx), so +x onto +y is a quarter
/// turn counter-clockwise about +z, not about -z.
#[test]
fn from_to_x_onto_y_is_a_quarter_turn_about_plus_z() {
    let q = Quat::from_to(Vec3::X, Vec3::Y);
    let half = std::f32::consts::FRAC_1_SQRT_2;
    assert_eq!((q.x, q.y), (0.0, 0.0));
    assert!((q.z - half).abs() < 1e-6 && (q.w - half).abs() < 1e-6, "{q:?}");
    let q = Quat::from_to(Vec3::Y, Vec3::Z);
    assert!(
        (q.x - half).abs() < 1e-6 && q.y == 0.0 && q.z == 0.0,
        "+y onto +z is about +x: {q:?}"
    );
}

/// 0x004EE105: the same direction is dot 1, f 4, a zero cross: the identity, to the bit where both are unit
/// exactly.
#[test]
fn from_to_the_same_direction_is_the_identity() {
    assert_eq!(Quat::from_to(Vec3::Z, Vec3::new(0.0, 0.0, 5.0)), Quat::IDENTITY);
    assert_eq!(Quat::from_to(Vec3::X, Vec3::X), Quat::IDENTITY);
    assert!(near(
        Quat::from_to(Vec3::new(1.0, 2.0, 3.0), Vec3::new(2.0, 4.0, 6.0)),
        Quat::IDENTITY,
        1e-6
    ));
}

/// 0x004EE069-0x004EE095: within the double at 0x00AE09B0 (`TOLERANCE`, the float 1e-6 widened) of
/// `FROM_TO_OPPOSITE_DOT` the two are opposite and the result is a fixed half turn; a dot further off -1 is turned
/// onto as usual.
#[test]
fn from_to_is_opposite_only_within_the_tolerance_of_minus_one() {
    assert_eq!(FROM_TO_OPPOSITE_DOT, -1.0);
    assert_eq!(TOLERANCE, f64::from(1e-6_f32));
    // dot about -1 + 5e-9: within the tolerance, so the half turn about +y, not a turn onto `to`.
    assert_eq!(
        Quat::from_to(Vec3::X, Vec3::new(-1.0, 1e-4, 0.0)),
        Quat::from_xyzw(0.0, 1.0, 0.0, 0.0)
    );
    // dot about -1 + 5e-5: outside it, so a turn about +z, not the fixed half turn about +y. So near -1 the dot
    // stored as a float (0x004EE061) leaves f = 2(dot + 1) only a few good bits, so this turn is not checked onto
    // `to`.
    let q = Quat::from_to(Vec3::X, Vec3::new(-1.0, 0.01, 0.0));
    assert!(q.z > 0.9 && q.x == 0.0 && q.y == 0.0, "{q:?}");
    // dot about -0.995: a turn about +z that takes +x onto `to`.
    let to = Vec3::new(-1.0, 0.1, 0.0);
    let q = Quat::from_to(Vec3::X, to);
    assert!(q.z > 0.9 && q.x == 0.0 && q.y == 0.0, "{q:?}");
    assert!((q.rotate(Vec3::X) - to.normalized_or_x_axis()).length() < 1e-4);
}

/// 0x004EE0CF: `Vector3::Equals` (0x004D4EB0) against `UnitY` compares floats, so a -0 x is still +y: the half turn
/// about +z.
#[test]
fn from_to_opposite_from_minus_zero_y_is_still_unit_y() {
    assert_eq!(
        Quat::from_to(Vec3::new(-0.0, 1.0, 0.0), Vec3::new(0.0, -1.0, 0.0)),
        Quat::from_xyzw(0.0, 0.0, 1.0, 0.0)
    );
}

/// 0x004CBC40: (axis sin(a/2), cos(a/2)), the axis as given: one of length 2 gives a quaternion that is not unit.
#[test]
fn from_axis_angle_scales_the_axis_as_given() {
    let q = Quat::from_axis_angle(Vec3::Z, std::f32::consts::FRAC_PI_2);
    assert!(near(
        q,
        Quat::from_xyzw(
            0.0,
            0.0,
            std::f32::consts::FRAC_1_SQRT_2,
            std::f32::consts::FRAC_1_SQRT_2
        ),
        1e-7
    ));
    let long = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 2.0), std::f32::consts::FRAC_PI_2);
    assert!(
        (long.z - 2.0 * q.z).abs() < 1e-6 && long.w == q.w,
        "the axis is not normalised"
    );
    assert_eq!(Quat::from_axis_angle(Vec3::X, 0.0), Quat::IDENTITY);
}

/// 0x004CBC40: (x, y, z) is the axis times the sine of the half angle.
#[test]
fn from_axis_angle_vector_part_is_the_axis_times_the_half_sine() {
    let axis = Vec3::new(0.6, 0.0, -0.8);
    let q = Quat::from_axis_angle(axis, 1.0);
    let s = 0.5f32.sin();
    assert!(
        (q.x - 0.6 * s).abs() < 1e-6 && q.y == 0.0 && (q.z + 0.8 * s).abs() < 1e-6,
        "{q:?}"
    );
    let quarter = Quat::from_axis_angle(Vec3::Z, std::f32::consts::FRAC_PI_2);
    assert!((quarter.z - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-7 && quarter.x == 0.0 && quarter.y == 0.0);
}

/// 0x004CBC40: w is the cosine of the angle halved by the double at 0x00AE70F8, in radians.
#[test]
fn from_axis_angle_w_is_the_cosine_of_the_half_angle() {
    for angle in [0.0f32, 0.5, 1.0, 2.0, -3.0, std::f32::consts::PI] {
        let q = Quat::from_axis_angle(Vec3::new(0.3, -0.4, 0.5), angle);
        assert_eq!(q.w, (f64::from(angle) * HALF_ANGLE).cos() as f32, "{angle}");
    }
    assert!(Quat::from_axis_angle(Vec3::Z, std::f32::consts::PI).w.abs() < 1e-7);
}

/// 0x004CBC40: the sine and cosine each stored as a float (0x004CBC6D, 0x004CBC73) and each axis component times
/// the float sine rounded once (0x004CBC8C, 0x004CBC93, 0x004CBC99), to the bit.
#[test]
fn from_axis_angle_rounds_the_sine_before_scaling_the_axis() {
    let (axis, angle) = (Vec3::new(0.3, -0.7, 1.9), 1.3f32);
    let (s, c) = (f64::from(angle) * HALF_ANGLE).sin_cos();
    let (s, c) = (s as f32, c as f32);
    let q = Quat::from_axis_angle(axis, angle);
    assert_eq!(
        q.to_array().map(f32::to_bits),
        [s * axis.x, s * axis.y, s * axis.z, c].map(f32::to_bits)
    );
}

/// 0x004CBC40 with `RotateVector` (0x004CB6D0): a positive angle about +Z turns +X towards +Y, right-handed.
#[test]
fn from_axis_angle_turns_right_handed() {
    let q = Quat::from_axis_angle(Vec3::Z, 0.5);
    let turned = q.rotate(Vec3::X);
    assert!(
        (turned - Vec3::new(0.5f32.cos(), 0.5f32.sin(), 0.0)).length() < 1e-6,
        "{turned:?}"
    );
    let turned = Quat::from_axis_angle(Vec3::X, std::f32::consts::FRAC_PI_2).rotate(Vec3::Y);
    assert!((turned - Vec3::Z).length() < 1e-6, "{turned:?}");
}
