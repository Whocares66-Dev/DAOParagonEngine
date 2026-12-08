//! `FromYawPitchRoll` (degrees 0x004EE200 and radians 0x0052E6D0) tests for [`Quat`].

use super::super::Quat;
use super::{exe_multiply, near};
use crate::math::Vec3;
use crate::math::angle::RADIANS_PER_DEGREE;

/// `Quaternion::FromYawPitchRoll` 0x004EE200: each angle in degrees times the double at 0x00AF14C0, rounded to a
/// float (0x004EE21C, 0x004EE226, 0x004EE22E), then halved for its axis-angle turn.
#[test]
fn yaw_pitch_roll_turns_degrees_by_the_exes_factor_rounded_to_a_float() {
    let radians = (f64::from(90.0f32) * RADIANS_PER_DEGREE) as f32;
    let (s, c) = (f64::from(radians) * 0.5).sin_cos();
    assert_eq!(
        Quat::from_yaw_pitch_roll(90.0, 0.0, 0.0),
        Quat::from_xyzw(0.0, 0.0, s as f32, c as f32)
    );
    assert_eq!(
        Quat::from_yaw_pitch_roll(0.0, 37.0, 0.0),
        Quat::from_axis_angle(Vec3::X, (f64::from(37.0f32) * RADIANS_PER_DEGREE) as f32)
    );
}

/// 0x004EE200: (Z(yaw) * X(pitch)) * Y(roll), the Multiplys at 0x004EE2EB then 0x004EE2F9, to the bit.
#[test]
fn yaw_pitch_roll_multiplies_yaw_by_pitch_then_by_roll() {
    let (yaw, pitch, roll) = (30.0f32, 20.0f32, 10.0f32);
    let r = |d: f32| (f64::from(d) * RADIANS_PER_DEGREE) as f32;
    let expected = exe_multiply(
        exe_multiply(
            Quat::from_axis_angle(Vec3::Z, r(yaw)),
            Quat::from_axis_angle(Vec3::X, r(pitch)),
        ),
        Quat::from_axis_angle(Vec3::Y, r(roll)),
    );
    assert_eq!(
        Quat::from_yaw_pitch_roll(yaw, pitch, roll).to_array().map(f32::to_bits),
        expected.to_array().map(f32::to_bits)
    );
}

/// 0x004EE200: a positive yaw turns counter-clockwise about +Z, +Y to (-sin, cos, 0).
#[test]
fn yaw_pitch_roll_yaw_turns_counter_clockwise_about_z() {
    let turned = Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0).rotate(Vec3::Y);
    let a = 30.0f32.to_radians();
    assert!(
        (turned - Vec3::new(-a.sin(), a.cos(), 0.0)).length() < 1e-5,
        "{turned:?}"
    );
    let turned = Quat::from_yaw_pitch_roll(90.0, 0.0, 0.0).rotate(Vec3::Y);
    assert!((turned + Vec3::X).length() < 1e-5, "{turned:?}");
}

/// 0x004EE200: a positive pitch turns about +X, raising +Y towards +Z.
#[test]
fn yaw_pitch_roll_pitch_raises_y_towards_z() {
    let turned = Quat::from_yaw_pitch_roll(0.0, 30.0, 0.0).rotate(Vec3::Y);
    let a = 30.0f32.to_radians();
    assert!(
        (turned - Vec3::new(0.0, a.cos(), a.sin())).length() < 1e-5,
        "{turned:?}"
    );
}

/// 0x004EE200: a positive roll turns about +Y, +Z towards +X.
#[test]
fn yaw_pitch_roll_roll_turns_z_towards_x() {
    let turned = Quat::from_yaw_pitch_roll(0.0, 0.0, 30.0).rotate(Vec3::Z);
    let a = 30.0f32.to_radians();
    assert!(
        (turned - Vec3::new(a.sin(), 0.0, a.cos())).length() < 1e-5,
        "{turned:?}"
    );
    assert!((Quat::from_yaw_pitch_roll(0.0, 0.0, 30.0).rotate(Vec3::Y) - Vec3::Y).length() < 1e-6);
}

/// 0x004EE200: the roll acts first, then the pitch, then the yaw: yaw 90 and pitch 90 take +Y up to +Z, which the
/// yaw leaves; yaw first would give -X.
#[test]
fn yaw_pitch_roll_applies_roll_then_pitch_then_yaw() {
    let turned = Quat::from_yaw_pitch_roll(90.0, 90.0, 0.0).rotate(Vec3::Y);
    assert!((turned - Vec3::Z).length() < 1e-5, "{turned:?}");
    let turned = Quat::from_yaw_pitch_roll(90.0, 0.0, 90.0).rotate(Vec3::Z);
    assert!(
        (turned - Vec3::Y).length() < 1e-5,
        "roll takes +Z to +X, the yaw then to +Y: {turned:?}"
    );
}

/// 0x004EE200 of three zeroes is the identity, to the bit.
#[test]
fn yaw_pitch_roll_of_zeroes_is_the_identity() {
    assert_eq!(Quat::from_yaw_pitch_roll(0.0, 0.0, 0.0), Quat::IDENTITY);
}

/// `Quaternion::FromYawPitchRoll` 0x0052E6D0 takes radians as they are: the angle reaches `FromAxisAngle` with no
/// factor (0x0052E744), so a half radian is a quarter radian's sine and cosine.
#[test]
fn radians_yaw_pitch_roll_takes_the_angles_unscaled() {
    let q = Quat::from_yaw_pitch_roll_radians(0.5, 0.0, 0.0);
    assert!(near(q, Quat::from_xyzw(0.25f32.sin(), 0.0, 0.0, 0.25f32.cos()), 1e-6));
    let degrees_version = Quat::from_yaw_pitch_roll(0.0, 0.5, 0.0);
    assert!(
        !near(q, degrees_version, 1e-6),
        "no degrees factor (0x00AF14C0) is applied"
    );
}

/// 0x0052E6D0: x turns about +X (0x00C31840), y about +Y (0x00C31830), z about +Z (0x00C31820), each by the half
/// angle.
#[test]
fn radians_yaw_pitch_roll_turns_x_y_z_about_their_own_axes() {
    let (s, c) = (0.3f32.sin(), 0.3f32.cos());
    assert!(near(
        Quat::from_yaw_pitch_roll_radians(0.6, 0.0, 0.0),
        Quat::from_xyzw(s, 0.0, 0.0, c),
        1e-6
    ));
    assert!(near(
        Quat::from_yaw_pitch_roll_radians(0.0, 0.6, 0.0),
        Quat::from_xyzw(0.0, s, 0.0, c),
        1e-6
    ));
    assert!(near(
        Quat::from_yaw_pitch_roll_radians(0.0, 0.0, 0.6),
        Quat::from_xyzw(0.0, 0.0, s, c),
        1e-6
    ));
}

/// 0x0052E6D0: out = qX * qY (0x0052E794), then out * qZ (0x0052E7BA), in `Multiply`'s (0x004CB640) order; not the
/// z, x, y order of the degrees version 0x004EE200.
#[test]
fn radians_yaw_pitch_roll_multiplies_x_by_y_then_by_z() {
    let (x, y, z) = (0.7, -0.4, 1.1);
    let qx = Quat::from_xyzw((x * 0.5f32).sin(), 0.0, 0.0, (x * 0.5f32).cos());
    let qy = Quat::from_xyzw(0.0, (y * 0.5f32).sin(), 0.0, (y * 0.5f32).cos());
    let qz = Quat::from_xyzw(0.0, 0.0, (z * 0.5f32).sin(), (z * 0.5f32).cos());
    let q = Quat::from_yaw_pitch_roll_radians(x, y, z);
    assert!(near(q, exe_multiply(exe_multiply(qx, qy), qz), 1e-6));
    assert!(
        !near(q, exe_multiply(exe_multiply(qz, qx), qy), 1e-6),
        "not 0x004EE200's z * x * y"
    );
    assert!(
        !near(q, exe_multiply(qz, exe_multiply(qy, qx)), 1e-6),
        "not the reverse order"
    );
}

/// 0x0052E6D0: no angles is the identity, and (0, 0, yaw), as `SpeedTreeInstance::UpdateRenderTransform`
/// (0x005317A0) passes a tree's yaw, is the turn about +Z alone.
#[test]
fn radians_yaw_pitch_roll_of_zeroes_is_the_identity_and_of_a_yaw_alone_a_turn_about_z() {
    assert_eq!(Quat::from_yaw_pitch_roll_radians(0.0, 0.0, 0.0), Quat::IDENTITY);
    let yaw = std::f32::consts::FRAC_PI_2;
    let tree = Quat::from_yaw_pitch_roll_radians(0.0, 0.0, yaw);
    assert!(near(tree, Quat::from_rotation_z(yaw), 1e-6));
    let forward = tree.rotate(Vec3::new(0.0, 1.0, 0.0));
    assert!((forward.x + 1.0).abs() < 1e-5 && forward.y.abs() < 1e-5 && forward.z.abs() < 1e-5);
}

/// 0x0052E6D0 reads nothing of what out held: the x turn is written over it (0x0052E758) and all four components of
/// the product are stored (0x0052E7BF to 0x0052E7D7), so the same angles always give the same whole quaternion.
#[test]
fn radians_yaw_pitch_roll_depends_on_the_angles_alone() {
    let first = Quat::from_yaw_pitch_roll_radians(0.2, 0.9, -1.3);
    let _other = Quat::from_yaw_pitch_roll_radians(2.0, -0.5, 0.4);
    let again = Quat::from_yaw_pitch_roll_radians(0.2, 0.9, -1.3);
    assert_eq!(first, again);
    assert!(
        (first.dot(first) - 1.0).abs() < 1e-6,
        "a whole unit quaternion, w included"
    );
    assert!(first.x != 0.0 && first.y != 0.0 && first.z != 0.0 && first.w != 0.0);
}
