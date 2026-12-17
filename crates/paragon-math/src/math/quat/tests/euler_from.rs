//! `FromYawPitchRoll` (degrees 0x004EE200 and radians 0x0052E6D0) tests for [`Quat`].

use super::super::Quat;
use super::near;
use crate::math::Vec3;

/// 0x004EE200 converts with 0x00AF14C0 and composes Z(yaw) * X(pitch) * Y(roll).
/// The mixed case also checks the product rounding at 0x004EE2EB and 0x004EE2F9.
#[test]
fn degree_turns_use_the_games_scale_and_product_order() {
    for ((yaw, pitch, roll), expected) in [
        ((0.0, 0.0, 0.0), [0, 0, 0, 0x3F80_0000]),
        ((90.0, 0.0, 0.0), [0, 0, 0x3F35_04EC, 0x3F35_04FA]),
        ((0.0, 37.0, 0.0), [0x3EA2_75BA, 0, 0, 0x3F72_C558]),
        ((30.0, 20.0, 10.0), [0x3E14_5AEA, 0x3E02_BE5E, 0x3E89_7D81, 0x3F71_9745]),
    ] {
        let q = Quat::from_yaw_pitch_roll(yaw, pitch, roll);
        assert_eq!(q.to_array().map(f32::to_bits), expected, "{yaw} {pitch} {roll}");
    }
}

/// 0x004EE200: roll acts first, then pitch and yaw.
#[test]
fn degree_turns_apply_roll_then_pitch_then_yaw() {
    let c = 0.866_025_4;
    for ((yaw, pitch, roll), input, expected, tolerance) in [
        ((30.0, 0.0, 0.0), Vec3::Y, Vec3::new(-0.5, c, 0.0), 1e-5),
        ((90.0, 0.0, 0.0), Vec3::Y, -Vec3::X, 1e-5),
        ((0.0, 30.0, 0.0), Vec3::Y, Vec3::new(0.0, c, 0.5), 1e-5),
        ((0.0, 0.0, 30.0), Vec3::Z, Vec3::new(0.5, 0.0, c), 1e-5),
        ((0.0, 0.0, 30.0), Vec3::Y, Vec3::Y, 1e-6),
        ((90.0, 90.0, 0.0), Vec3::Y, Vec3::Z, 1e-5),
        ((90.0, 0.0, 90.0), Vec3::Z, Vec3::Y, 1e-5),
    ] {
        let turned = Quat::from_yaw_pitch_roll(yaw, pitch, roll).rotate(input);
        assert!(
            (turned - expected).length() < tolerance,
            "{yaw} {pitch} {roll}: {turned:?}"
        );
    }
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
    for ((x, y, z), expected) in [
        ((0.7, -0.4, 1.1), [0x3E41_7D86, 0xBEAB_655C, 0x3ED8_A509, 0x3F52_0B1B]),
        ((0.2, 0.9, -1.3), [0xBE42_ECCC, 0x3ECC_4226, 0xBF01_F523, 0x3F3D_51D5]),
    ] {
        let q = Quat::from_yaw_pitch_roll_radians(x, y, z);
        assert_eq!(q.to_array().map(f32::to_bits), expected);
        assert!((q.dot(q) - 1.0).abs() < 1e-6);
    }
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
