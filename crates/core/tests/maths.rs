//! The game's maths contracts, through core's public API. Each test is named for the exe function whose behaviour it holds.

use paragon_core::angle::{
    DEGREES_PER_RADIAN, RADIANS_PER_DEGREE, degrees_to_radians, elevation, normalized, to_angle,
};
use paragon_core::animation::quat::Quat;

/// Vector3::Normalized 0x00451A30: a squared length of 1e-6 or less, zero included, gives (1, 0, 0) (0x00451A64).
#[test]
fn vector3_normalized_0x00451a30_gives_unit_x_below_1e_6() {
    assert_eq!(normalized([0.0; 3]), [1.0, 0.0, 0.0]);
    assert_eq!(normalized([0.0, 0.0, 5e-4]), [1.0, 0.0, 0.0]);
    assert_eq!(normalized([0.0, 3e-4, 0.0]), [1.0, 0.0, 0.0]);
}

/// Vector3::Normalized 0x00451A30: a longer vector is multiplied by the float reciprocal of its length (0x00451AB1).
#[test]
fn vector3_normalized_0x00451a30_scales_a_long_vector_by_the_reciprocal() {
    let k = 1.0 / 5.0_f32;
    assert_eq!(normalized([3.0, 4.0, 0.0]), [k * 3.0, k * 4.0, 0.0]);
    let n = normalized([0.0, 0.0, 0.01]);
    assert!((n[2] - 1.0).abs() < 1e-6);
}

/// Vector3::Elevation 0x004EE5A0: degrees by the double at 0x00AF0E50, atan2 of z over the float length of x and y.
#[test]
fn vector3_elevation_0x004ee5a0_is_in_degrees_by_the_exes_factor() {
    assert_eq!(elevation([1.0, 0.0, 0.0]), 0.0);
    assert!((elevation([1.0, 0.0, 1.0]) - 45.0).abs() < 1e-4);
    assert!((elevation([0.0, 3.0, -3.0]) + 45.0).abs() < 1e-4);
    let up = (f64::from(std::f64::consts::FRAC_PI_2 as f32) * DEGREES_PER_RADIAN) as f32;
    assert_eq!(elevation([0.0, 0.0, 1.0]), up);
}

/// Vector3::ToAngle 0x004EE570: the bearing atan2(-x, y) in degrees, 0 along +y, 90 along -x.
#[test]
fn vector3_to_angle_0x004ee570_is_the_bearing_in_degrees() {
    assert_eq!(to_angle([0.0, 1.0, 0.0]), 0.0);
    assert!((to_angle([-1.0, 0.0, 0.0]) - 90.0).abs() < 1e-4);
    assert!((to_angle([1.0, 0.0, 0.0]) + 90.0).abs() < 1e-4);
}

/// Quaternion::FromYawPitchRoll 0x004EE200: the degrees go to radians by the double at 0x00AF14C0, not pi / 180.
#[test]
fn quaternion_from_yaw_pitch_roll_0x004ee200_turns_degrees_by_the_exes_factor() {
    assert_eq!(degrees_to_radians(90.0), (90.0_f64 * RADIANS_PER_DEGREE) as f32);
    assert_ne!(degrees_to_radians(90.0), 90.0_f32.to_radians());
}

/// Quaternion::FromYawPitchRoll 0x004EE200: yaw about z, then pitch about x, then roll about y.
#[test]
fn quaternion_from_yaw_pitch_roll_0x004ee200_multiplies_yaw_pitch_roll() {
    let q = Quat::from_yaw_pitch_roll(30.0, 20.0, 10.0);
    let expected = Quat::from_rotation_z(degrees_to_radians(30.0))
        * Quat::from_rotation_x(degrees_to_radians(20.0))
        * Quat::from_rotation_y(degrees_to_radians(10.0));
    assert_eq!(q, expected);
    let ahead = Quat::from_yaw_pitch_roll(90.0, 0.0, 0.0).rotate([0.0, 1.0, 0.0]);
    assert!(
        (ahead[0] + 1.0).abs() < 1e-5,
        "+y turned 90 degrees about z points along -x"
    );
}

/// Quaternion::Normalize 0x0068CB00: a squared length under 1e-6 is the identity (0x0068CB63).
#[test]
fn quaternion_normalize_0x0068cb00_gives_the_identity_below_1e_6() {
    assert_eq!(Quat::from_xyzw(0.0, 0.0, 0.0, 0.0).normalize(), Quat::IDENTITY);
    assert_eq!(Quat::from_xyzw(0.0, 0.0, 5e-4, 0.0).normalize(), Quat::IDENTITY);
    let q = Quat::from_xyzw(1.0, 2.0, 3.0, 4.0).normalize();
    assert!((q.dot(q) - 1.0).abs() < 1e-6);
}

/// `Vector3::AngleBetween` (0x004D4C90, through `AngleBetweenRadians`): both vectors on the ground (z 0) and normalised,
/// a vector too short for that being (1, 0, 0); the answer in degrees.
#[test]
fn vector3_angle_between_0x004d4c90_takes_both_on_the_ground() {
    use paragon_core::angle::angle_between;
    /// Fixture: east, tilted well up.
    const EAST_UP: [f32; 3] = [1.0, 0.0, 5.0];
    /// Fixture: north, tilted well down.
    const NORTH_DOWN: [f32; 3] = [0.0, 1.0, -7.0];
    /// Fixture: a right angle in degrees, and the tolerance it is met to.
    const RIGHT: f32 = 90.0;
    /// Fixture: the tolerance.
    const NEAR: f32 = 1e-3;
    assert!((angle_between([0.0, 1.0, 0.0], EAST_UP) - RIGHT).abs() < NEAR);
    assert_eq!(angle_between([0.0, 1.0, 0.0], NORTH_DOWN), 0.0);
    assert_eq!(
        angle_between([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
        0.0,
        "straight up is (1, 0, 0) on the ground"
    );
}
