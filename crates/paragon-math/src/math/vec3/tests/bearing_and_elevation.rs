//! `FromAngle`, `ToAngle`, and `Elevation` tests for [`Vec3`].

use super::super::Vec3;
use super::QUARTER_DEGREES;

/// 0x004EAE30: x is the sine of the negated bearing, y its cosine: 0 is +y, 90 is -x, 180 is -y, 270 is +x. z is
/// always exactly 0 (0x004EAE76).
#[test]
fn from_angle_is_minus_sine_and_cosine_of_the_bearing() {
    assert_eq!(Vec3::from_angle(0.0), Vec3::Y);
    let near = |v: Vec3, x: f32, y: f32| (v.x - x).abs() < 1e-5 && (v.y - y).abs() < 1e-5;
    // The exe's factor is a little under pi / 180, so a quarter turn's cosine is about 1e-6, not 0.
    assert!(near(Vec3::from_angle(90.0), -1.0, 0.0));
    assert!(near(Vec3::from_angle(180.0), 0.0, -1.0));
    assert!(near(Vec3::from_angle(270.0), 1.0, 0.0));
    let a = 30.0f32.to_radians();
    assert!(near(Vec3::from_angle(30.0), -a.sin(), a.cos()));
    for degrees in [-720.0f32, -90.0, 0.0, 45.0, 123.4, 359.0, 10000.0] {
        assert_eq!(Vec3::from_angle(degrees).z, 0.0);
    }
}

/// 0x004EAE40/0x004EAE4F: the radians are -degrees times the double at 0x00AF14C0, rounded to a float, before
/// the sine and cosine are taken; each is then rounded to a float.
#[test]
fn from_angle_rounds_the_exes_radians_to_a_float_first() {
    for (degrees, x, y) in [
        (0.0, 0x8000_0000, 0x3F80_0000),
        (1.0, 0xBC8E_F852, 0x3F7F_F605),
        (90.0, 0xBF80_0000, 0x359A_2217),
        (137.5, 0xBF2C_F392, 0xBF3C_BE1F),
        (-63.25, 0x3F64_9A3E, 0x3EE6_7368),
        (300.0, 0x3F5D_B3F8, 0x3EFF_FF8E),
    ] {
        let v = Vec3::from_angle(degrees);
        assert_eq!((v.x.to_bits(), v.y.to_bits()), (x, y), "{degrees}");
    }
}

/// 0x004EAE30 makes a unit vector on the ground, and 0x004EE570 of it gives the bearing back.
#[test]
fn from_angle_is_unit_and_to_angles_inverse() {
    for degrees in [-170.0f32, -45.0, 10.0, 135.0] {
        let v = Vec3::from_angle(degrees);
        assert!((v.x * v.x + v.y * v.y - 1.0).abs() < 1e-6);
        assert!((v.to_angle() - degrees).abs() < 1e-3);
    }
}

/// 0x004EE570: the bearing is atan2(-x, y) in degrees: +y is 0, -x is 90, +x is -90, -y is a half turn. The
/// negation (FCHS 0x004EE576) makes an x of +0 a -0, so (0, -1) is minus the half turn and (-0, -1) the half turn:
/// pi as a float times the double at 0x00AF0E50, a little over 180 since that double is over 180 / pi.
#[test]
fn to_angle_is_the_bearing_atan2_of_minus_x_over_y() {
    assert_eq!(Vec3::Y.to_angle(), 0.0);
    assert!((Vec3::new(-1.0, 0.0, 0.0).to_angle() - 90.0).abs() < 1e-3);
    assert!((Vec3::X.to_angle() + 90.0).abs() < 1e-3);
    let half_turn = f32::from_bits(0x4334_000A);
    assert_eq!(Vec3::new(0.0, -1.0, 0.0).to_angle(), -half_turn);
    assert_eq!(Vec3::new(-0.0, -1.0, 0.0).to_angle(), half_turn);
    assert!((Vec3::new(-1.0, 1.0, 0.0).to_angle() - 45.0).abs() < 1e-4);
}

/// 0x004EE580-0x004EE596: atan2's range in degrees, no wrapping after it, so the result stays in -180..180.
#[test]
fn to_angle_stays_within_a_half_turn_either_way() {
    for i in 0..72 {
        let a = (i as f32 * 5.0).to_radians();
        let bearing = Vec3::new(a.cos(), a.sin(), 0.0).to_angle();
        assert!((-180.001..=180.001).contains(&bearing), "{bearing}");
    }
    // Just past -y on the +x side is near -180, not 180.
    assert!(Vec3::new(0.01, -1.0, 0.0).to_angle() < -179.0);
    assert!(Vec3::new(-0.01, -1.0, 0.0).to_angle() > 179.0);
}

/// 0x004EE574/0x004EE578: only x and y are read, so z and the length do not change the bearing.
#[test]
fn to_angle_ignores_z_and_length() {
    let v = Vec3::new(-1.0, 2.0, 0.0);
    assert_eq!(Vec3::new(-1.0, 2.0, 7.0).to_angle(), v.to_angle());
    assert_eq!(Vec3::new(-1.0, 2.0, -3.0).to_angle(), v.to_angle());
    assert_eq!(Vec3::new(-4.0, 8.0, 0.0).to_angle(), v.to_angle());
}

/// 0x004EE580/0x004EE58E: the radians rounded to a float, times the double at 0x00AF0E50, rounded again.
#[test]
fn to_angle_rounds_the_radians_then_scales_by_the_exes_factor() {
    for (x, y, expected) in [
        (-1.0, 0.0, 0x42B4_000A),
        (0.3, 0.7, 0xC1B9_96C1),
        (-2.0, -5.0, 0x431E_32DF),
        (4.0, 1.0, 0xC297_ED7A),
    ] {
        assert_eq!(Vec3::new(x, y, 0.0).to_angle().to_bits(), expected, "{x},{y}");
    }
}

/// Vector3::Elevation 0x004EE5A0: atan2(z, h) rounded to a float (0x004EE5F5), h the float square root (0x004EE5E5)
/// of the float sum of x*x and y*y, times the double at 0x00AF0E50 and rounded (0x004EE603): (1, 0, 1) is not
/// exactly 45.
#[test]
fn elevation_is_the_float_atan2_times_the_exe_constant() {
    assert_eq!(Vec3::new(1.0, 0.0, 1.0).elevation().to_bits(), 0x4234_000A);
    assert_eq!(Vec3::new(1.0, 1.0, 1.0).elevation().to_bits(), 0x420D_0EC4);
}

/// Vector3::Elevation 0x004EE5A0: signed by z, above positive, below negative alike, on the ground 0; straight up
/// is atan2(z, 0) = pi/2 by the constant, straight down its negative; the zero vector is atan2(0, 0), 0.
#[test]
fn elevation_is_signed_by_z() {
    let rising = Vec3::new(3.0, 4.0, 2.0).elevation();
    assert!(rising > 0.0);
    assert_eq!(Vec3::new(3.0, 4.0, -2.0).elevation(), -rising);
    assert_eq!(Vec3::new(3.0, 4.0, 0.0).elevation(), 0.0);
    assert_eq!(Vec3::X.elevation(), 0.0);
    assert_eq!(Vec3::ZERO.elevation(), 0.0);
    assert_eq!(Vec3::Z.elevation(), QUARTER_DEGREES);
    assert_eq!(Vec3::new(0.0, 0.0, 5.0).elevation(), QUARTER_DEGREES);
    assert_eq!(Vec3::new(0.0, 0.0, -5.0).elevation(), -QUARTER_DEGREES);
}

/// Vector3::Elevation 0x004EE5A0: the direction alone counts: a longer vector, or the same ground length at another
/// bearing, has the same elevation.
#[test]
fn elevation_reads_the_direction_not_the_length_or_bearing() {
    let e = Vec3::new(1.0, 0.0, 1.0).elevation();
    for v in [(2.0, 0.0, 2.0), (0.0, 1.0, 1.0), (-1.0, 0.0, 1.0), (0.0, -1.0, 1.0)] {
        assert_eq!(Vec3::new(v.0, v.1, v.2).elevation(), e, "{v:?}");
    }
}
