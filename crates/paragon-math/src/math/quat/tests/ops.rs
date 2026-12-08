//! Multiplication, vector rotation, conjugation, fast trig, and slerp tests for [`Quat`].

use super::super::Quat;
use super::super::trig::{FAST_ATAN_QUARTER_TURN, fast_atan2, fast_sin};
use super::near;
use crate::math::Vec3;

/// 0x004CB640: the right operand's turn first; a quarter turn about z after one about x is not the other order.
#[test]
fn multiply_applies_the_right_operand_first() {
    let quarter = std::f32::consts::FRAC_PI_2;
    let (about_z, about_x) = (Quat::from_rotation_z(quarter), Quat::from_rotation_x(quarter));
    let v = Vec3::Y;
    let both = (about_z * about_x).rotate(v);
    let one_by_one = about_z.rotate(about_x.rotate(v));
    assert!((both - one_by_one).length() < 1e-6);
    assert!(((about_x * about_z).rotate(v) - both).length() > 0.5);
}

/// 0x004CB640: the identity on either side gives the other operand, to the bit.
#[test]
fn multiply_by_the_identity_is_the_other_operand() {
    let q = Quat::from_xyzw(0.1, -0.7, 0.3, 0.64);
    assert_eq!(Quat::IDENTITY * q, q);
    assert_eq!(q * Quat::IDENTITY, q);
}

/// 0x004CB640 is the Hamilton product: i j = k, j i = -k, j k = i, k i = j, i i = -1.
#[test]
fn multiply_is_the_hamilton_product() {
    let (i, j, k) = (
        Quat::from_xyzw(1.0, 0.0, 0.0, 0.0),
        Quat::from_xyzw(0.0, 1.0, 0.0, 0.0),
        Quat::from_xyzw(0.0, 0.0, 1.0, 0.0),
    );
    assert_eq!(i * j, k);
    assert_eq!(j * i, Quat::from_xyzw(0.0, 0.0, -1.0, 0.0));
    assert_eq!(j * k, i);
    assert_eq!(k * i, j);
    assert_eq!(i * i, Quat::from_xyzw(0.0, 0.0, 0.0, -1.0));
    let (a, b) = (Quat::from_xyzw(1.0, 2.0, 3.0, 4.0), Quat::from_xyzw(5.0, 6.0, 7.0, 8.0));
    assert_eq!(a * b, Quat::from_xyzw(24.0, 48.0, 48.0, -6.0));
}

/// 0x004CB640: each component's four products summed in the disassembly's order (stores at 0x004CB668, 0x004CB686,
/// 0x004CB6A5, 0x004CB6C4), every product and sum a float's, to the bit.
#[test]
fn multiply_sums_floats_in_the_exes_order() {
    for (a, b) in [
        (
            Quat::from_xyzw(0.1, -0.7, 0.3, 0.64),
            Quat::from_xyzw(-0.45, 0.2, 0.81, 0.3),
        ),
        (
            Quat::from_xyzw(0.377, 0.513, -0.291, 0.715),
            Quat::from_xyzw(0.623, -0.119, 0.457, 0.624),
        ),
    ] {
        let [x, y, z, w] = a.to_array();
        let [rx, ry, rz, rw] = b.to_array();
        assert_eq!(
            (a * b).to_array().map(f32::to_bits),
            [
                (((x * rw + rx * w) + y * rz) - z * ry).to_bits(),
                (((ry * w - rz * x) + y * rw) + z * rx).to_bits(),
                (((rz * w + ry * x) - y * rx) + z * rw).to_bits(),
                (((w * rw - x * rx) - ry * y) - z * rz).to_bits(),
            ]
        );
    }
}

/// 0x004CB640 with `Conjugate` (0x004CBCB0), as `GetStageLocalOrientation` pairs them (0x007CF71D): a unit
/// quaternion times its conjugate is no turn, to float tolerance.
#[test]
fn multiply_by_the_conjugate_is_no_turn() {
    let q = Quat::from_yaw_pitch_roll(40.0, -25.0, 10.0);
    assert!(near(q * q.conjugate(), Quat::IDENTITY, 1e-6));
    assert!(near(q.conjugate() * q, Quat::IDENTITY, 1e-6));
}

/// 0x004CB640 normalises nothing: the product's length is the product of the lengths.
#[test]
fn multiply_takes_the_quaternions_as_given() {
    assert_eq!(
        Quat::from_xyzw(0.0, 0.0, 0.0, 2.0) * Quat::from_xyzw(0.0, 0.0, 0.0, 3.0),
        Quat::from_xyzw(0.0, 0.0, 0.0, 6.0)
    );
    assert_eq!(
        Quat::from_xyzw(2.0, 0.0, 0.0, 0.0) * Quat::from_xyzw(0.0, 3.0, 0.0, 0.0),
        Quat::from_xyzw(0.0, 0.0, 6.0, 0.0)
    );
}

/// 0x004CB6D0: a unit quaternion turns right-handed, a quarter turn about +Z taking +X to +Y, and keeps the length.
#[test]
fn rotate_vector_turns_right_handed_and_keeps_the_length() {
    let s = std::f32::consts::FRAC_1_SQRT_2;
    let quarter_z = Quat::from_xyzw(0.0, 0.0, s, s);
    let turned = quarter_z.rotate(Vec3::X);
    assert!((turned - Vec3::Y).length() < 1e-6, "{turned:?}");
    let turned = quarter_z.rotate(Vec3::Y);
    assert!((turned + Vec3::X).length() < 1e-6, "{turned:?}");
    let q = Quat::from_yaw_pitch_roll(40.0, -25.0, 10.0);
    let v = Vec3::new(0.3, -2.0, 1.5);
    assert!((q.rotate(v).length() - v.length()).abs() < 1e-5);
}

/// 0x004CB6D0: the identity's matrix is the identity, to the bit.
#[test]
fn rotate_vector_by_the_identity_is_the_vector() {
    let v = Vec3::new(0.3, -2.0, 1.5);
    assert_eq!(Quat::IDENTITY.rotate(v), v);
}

/// 0x004CB6D0: the products of two components each stored as a float (0x004CB6DB..0x004CB729), the rest in the
/// x87's width, each row summed in the exe's order and stored as a float once (0x004CB76E, 0x004CB7A4, 0x004CB7E2).
#[test]
fn rotate_vector_is_the_matrix_rounded_once_in_the_exes_order() {
    let q = Quat::from_xyzw(0.1, -0.7, 0.3, 0.64);
    let v = Vec3::new(0.3, -2.0, 1.5);
    let p = |a: f32, b: f32| f64::from(a * b);
    let (xx, yy, zz) = (p(q.x, q.x), p(q.y, q.y), p(q.z, q.z));
    let (xy, xz, xw) = (p(q.y, q.x), p(q.z, q.x), p(q.w, q.x));
    let (yz, yw, zw) = (p(q.z, q.y), p(q.w, q.y), p(q.z, q.w));
    let (vx, vy, vz) = (f64::from(v.x), f64::from(v.y), f64::from(v.z));
    let x = ((1.0 - (yy + zz) * 2.0) * vx + (xy - zw) * 2.0 * vy + (yw + xz) * 2.0 * vz) as f32;
    let y = ((1.0 - (xx + zz) * 2.0) * vy + (xy + zw) * 2.0 * vx + (yz - xw) * 2.0 * vz) as f32;
    let z = ((xz - yw) * 2.0 * vx + (yz + xw) * 2.0 * vy + (1.0 - (xx + yy) * 2.0) * vz) as f32;
    let r = q.rotate(v);
    assert_eq!(
        [r.x.to_bits(), r.y.to_bits(), r.z.to_bits()],
        [x.to_bits(), y.to_bits(), z.to_bits()]
    );
}

/// 0x004CB6D0: the unit axes turned are the matrix's columns, the ones `GetXAxis`, `GetYAxis` and `GetZAxis` give
/// (0x004CBCE0, 0x004CBD30, 0x004CBD80).
#[test]
fn rotate_vector_of_the_unit_axes_gives_the_quaternions_axes() {
    let unit = Quat::from_yaw_pitch_roll(40.0, -25.0, 10.0);
    assert!((unit.rotate(Vec3::X) - unit.x_axis()).length() < 1e-6);
    assert!((unit.rotate(Vec3::Y) - unit.y_axis()).length() < 1e-6);
    assert!((unit.rotate(Vec3::Z) - unit.z_axis()).length() < 1e-6);
}

/// 0x004CB6D0 does not normalise: w alone never enters the diagonal, and a long x scales 1 - 2x² into y.
#[test]
fn rotate_vector_takes_the_quaternion_as_given() {
    let v = Vec3::new(0.3, -2.0, 1.5);
    assert_eq!(Quat::from_xyzw(0.0, 0.0, 0.0, 2.0).rotate(v), v);
    assert_eq!(
        Quat::from_xyzw(2.0, 0.0, 0.0, 0.0).rotate(Vec3::Y),
        Vec3::new(0.0, -7.0, 0.0)
    );
    assert_eq!(
        Quat::from_xyzw(0.0, 0.0, 2.0, 0.0).rotate(Vec3::X),
        Vec3::new(-7.0, 0.0, 0.0)
    );
}

/// 0x004CB6D0: every term a product of two components, so q and -q turn alike, to the bit.
#[test]
fn rotate_vector_by_the_negated_quaternion_is_the_same() {
    let q = Quat::from_xyzw(0.1, -0.7, 0.3, 0.64);
    let minus = Quat::from_xyzw(-q.x, -q.y, -q.z, -q.w);
    let v = Vec3::new(0.3, -2.0, 1.5);
    assert_eq!(q.rotate(v), minus.rotate(v));
}

/// 0x004CB6D0 with `Conjugate` (0x004CBCB0): the conjugate of a unit quaternion turns back.
#[test]
fn rotate_vector_by_the_conjugate_turns_back() {
    let q = Quat::from_yaw_pitch_roll(40.0, -25.0, 10.0);
    let v = Vec3::new(0.3, -2.0, 1.5);
    assert!((q.conjugate().rotate(q.rotate(v)) - v).length() < 1e-5);
}

/// 0x004CBCB0: x, y and z negated, w kept.
#[test]
fn conjugate_negates_the_vector_part() {
    assert_eq!(
        Quat::from_xyzw(1.0, -2.0, 3.0, 4.0).conjugate(),
        Quat::from_xyzw(-1.0, 2.0, -3.0, 4.0)
    );
}

/// 0x004CB3E0 and 0x004CB930 over a slerp's range: the exe's polynomials, near the true sine and angle but not
/// equal.
#[test]
fn the_fast_sine_and_arctangent_are_the_exes_polynomials() {
    assert_eq!(
        FAST_ATAN_QUARTER_TURN.to_bits(),
        u32::from_le_bytes([0xD0, 0x0F, 0xC9, 0x3F])
    );
    for x in [0.0f32, 0.1, 0.5, 1.0, 1.5] {
        assert!((fast_sin(x) - x.sin()).abs() < 2e-6, "sin {x}");
    }
    assert_eq!(fast_sin(0.0), 0.0);
    for (y, x) in [(0.0f32, 1.0f32), (0.3, 0.9), (0.7, 0.7), (0.9, 0.3), (1.0, 0.0)] {
        assert!((fast_atan2(y, x) - y.atan2(x)).abs() < 5e-6, "atan2 {y} {x}");
    }
    assert_eq!(fast_atan2(0.0, 1.0), 0.0);
    assert_eq!(
        fast_atan2(1.0, 0.0),
        FAST_ATAN_QUARTER_TURN,
        "the exe's quarter turn, under pi / 2"
    );
}

/// 0x004CBAA0: far apart, the weights are the sines' and the result follows the arc.
#[test]
fn slerp_follows_the_arc_between_two_turns() {
    let (a, b) = (Quat::from_rotation_z(0.2), Quat::from_rotation_z(1.4));
    for t in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
        let want = Quat::from_rotation_z(0.2 + 1.2 * t);
        assert!(near(a.slerp(b, t), want, 1e-5), "t {t}");
    }
    let mid = a.slerp(b, 0.5);
    assert!((mid.dot(mid) - 1.0).abs() < 1e-5);
}

/// 0x004CBBB5: a negative dot negates the end's weight, so the mix goes the short way and ends at -end.
#[test]
fn slerp_goes_the_short_way_round() {
    let a = Quat::from_rotation_z(0.2);
    let b = Quat::from_rotation_z(1.4);
    let minus_b = Quat::from_xyzw(-b.x, -b.y, -b.z, -b.w);
    assert!(a.dot(minus_b) < 0.0);
    for t in [0.0f32, 0.3, 1.0] {
        assert!(near(a.slerp(minus_b, t), a.slerp(b, t), 1e-6), "t {t}");
    }
}

/// 0x004CBAE9: with 1 - |dot| at or under 1e-6 the weights are 1 - t and t, and the result is left as the straight
/// line gives it, not made unit: two equal quaternions of length 2 mix to length 2.
#[test]
fn slerp_of_near_quaternions_is_a_straight_line_left_unnormalised() {
    let a = Quat::from_rotation_z(0.5);
    let mix = |c: f32| (f64::from(c) * 0.25 + 0.75 * f64::from(c)) as f32;
    assert_eq!(
        a.slerp(a, 0.25),
        Quat::from_xyzw(mix(a.x), mix(a.y), mix(a.z), mix(a.w))
    );
    let long = Quat::from_xyzw(0.0, 0.0, 0.0, 2.0);
    assert_eq!(
        long.slerp(long, 0.5),
        long,
        "the identity is not put back and the length not made 1"
    );
    let nan = Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0);
    let mixed = a.slerp(nan, 0.5);
    assert!(mixed.x.is_nan(), "the NaN component stays");
    assert_eq!(
        mixed.w,
        -0.5 * nan.w + a.w * 0.5,
        "a dot that does not compare takes the straight line, its end negated"
    );
}
