//! `Yaw`, `Pitch`, `Roll`, and `GetYAxis` extraction tests for [`Quat`].

use super::super::Quat;
use super::bits;
use crate::math::Vec3;
use crate::math::angle::{DEGREES_PER_RADIAN, degrees_to_radians};

/// 0x004EE310, 0x004EE370 and 0x004EE420: identity has no turn on any axis.
#[test]
fn identity_has_no_yaw_pitch_or_roll() {
    let q = Quat::IDENTITY;
    assert_eq!((q.yaw(), q.pitch(), q.roll()), (0.0, 0.0, 0.0));
}

/// 0x004EE420: a turn about +y alone is its own roll, atan2(-X.z, X.x) of the turned +x; a positive roll puts the
/// right side (+x) down.
#[test]
fn a_turn_about_y_alone_is_its_roll_and_positive_puts_the_right_side_down() {
    for r in [30.0_f32, -30.0, 120.0, -170.0] {
        let q = Quat::from_rotation_y(degrees_to_radians(r));
        assert!((q.roll() - r).abs() < 1e-3, "{r}: {}", q.roll());
    }
    let right = Quat::from_rotation_y(degrees_to_radians(30.0)).rotate(Vec3::new(1.0, 0.0, 0.0));
    assert!(right.z < 0.0, "a roll of +30 takes +x below the ground plane");
}

/// 0x004EE420, 0x004EE45F to 0x004EE48B: the yaw is taken off first, about +z, multiplied on the left, so a yaw
/// added on the left leaves the roll as it was.
#[test]
fn a_yaw_added_on_the_left_leaves_the_roll() {
    let q = Quat::from_yaw_pitch_roll(0.0, 20.0, 30.0);
    for a in [45.0_f32, -120.0, 170.0] {
        let turned = Quat::from_rotation_z(degrees_to_radians(a)) * q;
        assert!((turned.roll() - q.roll()).abs() < 1e-3, "{a}: {}", turned.roll());
    }
    assert!((q.roll() - 30.0).abs() < 1e-3);
}

/// 0x004EE420 removes yaw and pitch before measuring the residual turn of +X.
#[test]
fn roll_of_a_mixed_rotation() {
    let q = Quat::from_xyzw(0.3, -0.2, 0.5, 0.78).normalize();
    assert_eq!(q.roll().to_bits(), 0xC220_25D3);
}

/// 0x004EE310, 0x004EE370 and 0x004EE420 undo 0x004EE200 inside the pitch limits.
#[test]
fn mixed_turns_round_trip_inside_a_quarter_turn_of_pitch() {
    for (yaw, pitch, roll) in [
        (30.0, 20.0, 10.0),
        (-150.0, -60.0, 75.0),
        (90.0, 85.0, -120.0),
        (100.0, 85.0, -120.0),
        (10.0, 0.0, 170.0),
    ] {
        let q = Quat::from_yaw_pitch_roll(yaw, pitch, roll);
        assert!((q.yaw() - yaw).abs() < 1e-2, "{q:?}");
        assert!((q.pitch() - pitch).abs() < 1e-2, "{q:?}");
        assert!((q.roll() - roll).abs() < 1e-2, "{q:?}");
    }
}

/// 0x004EE420: the roll is atan2's range in degrees, a half turn at most either way.
#[test]
fn the_roll_is_a_half_turn_at_most() {
    let half = (std::f64::consts::PI as f32 as f64 * DEGREES_PER_RADIAN) as f32;
    for r in [-180.0_f32, -179.0, 0.0, 179.0, 180.0, 270.0] {
        for p in [-80.0_f32, 0.0, 45.0] {
            let roll = Quat::from_yaw_pitch_roll(40.0, p, r).roll();
            assert!(roll.abs() <= half, "{p} {r}: {roll}");
        }
    }
    assert!((Quat::from_yaw_pitch_roll(0.0, 0.0, 270.0).roll() + 90.0).abs() < 1e-2);
}

/// 0x004EE310: a turn about +z alone is its own yaw in degrees, counterclockwise positive.
#[test]
fn a_turn_about_z_alone_is_its_yaw() {
    for a in [90.0_f32, -90.0, 30.0, -150.0, 179.0] {
        let q = Quat::from_rotation_z(degrees_to_radians(a));
        assert!((q.yaw() - a).abs() < 1e-3, "{a}: {}", q.yaw());
    }
}

/// 0x004EE310 on the game thread after CreateDevice (0x00865D67 without
/// FPU_PRESERVE). With e = 1 + 2^-12, (e / 64) * e loses its low bit,
/// so the first atan2 argument is -2^-16. The same cancellation matters
/// in ordinary mixed rotations.
#[test]
fn yaw_rounds_products_before_subtraction() {
    let e = 1.0 + 1.0 / 4096.0;
    for (q, expected) in [
        (Quat::from_xyzw(e / 64.0, e, 1.0 / 64.0, 1.0), 0xBA65_684B),
        (Quat::from_xyzw(0.3, -0.2, 0.5, 0.78).normalize(), 0x428E_2B9D),
        (Quat::from_xyzw(-0.61, 0.13, 0.37, -0.44), 0xC2C0_4DCE),
    ] {
        assert_eq!(q.yaw().to_bits(), expected, "{q:?}");
    }
}

/// 0x004EE310 does not normalize: (0, 0, 1, 1) reads atan2(2, -1), not the 90 degrees of its unit form.
#[test]
fn the_yaw_is_taken_of_the_quaternion_as_given() {
    let raw = Quat::from_xyzw(0.0, 0.0, 1.0, 1.0);
    let radians = 2.0f64.atan2(-1.0) as f32;
    assert_eq!(raw.yaw(), (f64::from(radians) * DEGREES_PER_RADIAN) as f32);
    assert!((raw.normalize().yaw() - 90.0).abs() < 1e-3);
}

/// 0x004EE310: a half turn about +z gives xy - wz = +0, times -2.0 (0x00AF2660) a -0, so atan2(-0, -1) is -180
/// degrees.
#[test]
fn a_half_turn_about_z_is_minus_a_half_turn() {
    let half = (std::f64::consts::PI as f32 as f64 * DEGREES_PER_RADIAN) as f32;
    assert_eq!(Quat::from_xyzw(0.0, 0.0, 1.0, 0.0).yaw(), -half);
}

/// 0x004EE370: a turn about +x alone inside a quarter turn is its own pitch in degrees, +y tilting up toward +z
/// positive.
#[test]
fn a_turn_about_x_alone_is_its_pitch() {
    for a in [30.0_f32, -30.0, 60.0, -75.0, 89.0] {
        let q = Quat::from_rotation_x(degrees_to_radians(a));
        assert!((q.pitch() - a).abs() < 1e-3, "{a}: {}", q.pitch());
    }
}

/// 0x004EE370: a turn about +z alone keeps +y in the xy plane, so it has no pitch.
#[test]
fn a_turn_about_z_alone_has_no_pitch() {
    for a in [90.0_f32, -45.0, 150.0, -179.0] {
        let q = Quat::from_rotation_z(degrees_to_radians(a));
        assert!(q.pitch().abs() < 1e-4, "{a}: {}", q.pitch());
    }
}

/// 0x004EE370 does not normalize: it reads the elevation of `GetYAxis`'s (0x004CBD30) axis as given. (1, 0, 0, 1)
/// turns +y to (0, -1, 2), atan2(2, 1), not the 90 degrees of its unit form.
#[test]
fn the_pitch_is_the_elevation_of_the_y_axis_of_the_quaternion_as_given() {
    let raw = Quat::from_xyzw(1.0, 0.0, 0.0, 1.0);
    assert_eq!(raw.y_axis(), Vec3::new(0.0, -1.0, 2.0));
    let radians = 2.0f64.atan2(1.0) as f32;
    assert_eq!(raw.pitch(), (f64::from(radians) * DEGREES_PER_RADIAN) as f32);
    assert!((raw.normalize().pitch() - 90.0).abs() < 1e-3);
    for q in [
        Quat::from_xyzw(0.3, -0.2, 0.5, 0.78),
        Quat::from_xyzw(-0.61, 0.13, 0.37, -0.44),
    ] {
        let axis = q.y_axis();
        let expected = f64::from(axis.z).atan2(f64::from(axis.x).hypot(f64::from(axis.y))) * DEGREES_PER_RADIAN;
        assert!((f64::from(q.pitch()) - expected).abs() < 1e-3, "{q:?}");
    }
}

/// 0x004EE370 rounds the horizontal length, atan2 and degree conversion.
#[test]
fn pitch_uses_the_float_horizontal_length() {
    for (q, expected) in [
        (Quat::from_xyzw(0.3, -0.2, 0.5, 0.78).normalize(), 0x417B_B813),
        (Quat::from_xyzw(0.1, 0.7, -0.3, 0.2).normalize(), 0xC214_63FB),
        (Quat::from_xyzw(-0.61, 0.13, 0.37, -0.44), 0x4296_4730),
        (Quat::from_yaw_pitch_roll(33.3, -12.7, 81.9), 0xC14B_3333),
        (Quat::from_yaw_pitch_roll(-140.0, 47.1, -5.5), 0x423C_6668),
    ] {
        assert_eq!(q.pitch().to_bits(), expected, "{q:?}");
    }
}

/// 0x004EE370: the root under the atan2 is never negative, so the pitch stays within a quarter turn either way; a
/// turn about +x past it reads as its supplement.
#[test]
fn the_pitch_stays_within_a_quarter_turn() {
    let q = Quat::from_rotation_x(degrees_to_radians(120.0));
    assert!((q.pitch() - 60.0).abs() < 1e-3, "{}", q.pitch());
    let q = Quat::from_rotation_x(degrees_to_radians(-150.0));
    assert!((q.pitch() + 30.0).abs() < 1e-3, "{}", q.pitch());
    for (yaw, pitch, roll) in [(10.0, 170.0, 20.0), (-80.0, -100.0, 45.0)] {
        let p = Quat::from_yaw_pitch_roll(yaw, pitch, roll).pitch();
        assert!((-90.0..=90.0).contains(&p), "{yaw} {pitch} {roll}: {p}");
    }
}

/// 0x004CBD30: products and sums round to 24 bits, including the low
/// bit of (1 + 2^-12)^2 and the tie when adding 2^-24 to that product.
#[test]
fn y_axis_rounds_each_component_in_single_precision() {
    let e = 1.0 + 1.0 / 4096.0;
    for (q, lane, expected) in [
        (Quat::from_xyzw(e / 64.0, e, 1.0 / 64.0, 1.0), 0, 2.0_f32.powi(-16)),
        (
            Quat::from_xyzw(1.0 / 64.0, 0.0, e, 1.0),
            1,
            -(1.0 + 2.0_f32.powi(-10) + 2.0_f32.powi(-11)),
        ),
        (
            Quat::from_xyzw(e, 1.0, 2.0_f32.powi(-24), e),
            2,
            2.0 + 2.0_f32.powi(-10),
        ),
    ] {
        assert_eq!(q.y_axis().to_array()[lane], expected, "{q:?}");
    }
}

/// 0x004CBD30 takes the quaternion as given: (1, 0, 0, 1) gives (0, -1, 2), of length sqrt(5), and a long w alone
/// changes nothing on the diagonal.
#[test]
fn the_y_axis_does_not_normalize() {
    let raw = Quat::from_xyzw(1.0, 0.0, 0.0, 1.0);
    assert_eq!(bits(raw.y_axis()), bits(Vec3::new(0.0, -1.0, 2.0)));
    assert_eq!(
        bits(Quat::from_xyzw(0.0, 0.0, 0.0, 5.0).y_axis()),
        bits(Vec3::new(0.0, 1.0, 0.0))
    );
    for (q, expected) in [
        (
            Quat::from_xyzw(0.3, -0.2, 0.5, 0.78),
            [0xBF66_6666, 0x3EA3_D70A, 0x3E89_374C],
        ),
        (
            Quat::from_xyzw(-0.61, 0.13, 0.37, -0.44),
            [0x3E2B_020C, 0xBC93_7500, 0x3F22_0C4A],
        ),
        (
            Quat::from_xyzw(2.0, -1.5, 0.25, 3.0),
            [0xC0F0_0000, 0xC0E4_0000, 0x4134_0000],
        ),
    ] {
        assert_eq!(bits(q.y_axis()), expected, "{q:?}");
    }
}

/// 0x004CBD30 of a unit quaternion is +y turned by it; the identity's is +y itself.
#[test]
fn the_y_axis_of_a_unit_quaternion_is_y_turned() {
    assert_eq!(bits(Quat::from_xyzw(0.0, 0.0, 0.0, 1.0).y_axis()), bits(Vec3::Y));
    for (yaw, pitch, roll) in [(40.0, -25.0, 10.0), (-150.0, 60.0, 75.0), (90.0, 0.0, 0.0)] {
        let q = Quat::from_yaw_pitch_roll(yaw, pitch, roll);
        assert!((q.y_axis() - q.rotate(Vec3::Y)).length() < 1e-6, "{yaw} {pitch} {roll}");
    }
    // In radians: `degrees_to_radians` scales by the exe's RADIANS_PER_DEGREE, not pi / 180, and 90 of its degrees
    // miss a quarter turn by about 1.2e-6.
    let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    assert!((quarter.y_axis() - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-6);
}

/// 0x004CBD30 tests nothing: a NaN component is NaN in every output component that reads it. A NaN w reaches x and
/// z (w*z, x*w) but not y.
#[test]
fn the_y_axis_carries_a_nan() {
    let a = Quat::from_xyzw(0.0, 0.0, 0.0, f32::NAN).y_axis();
    assert!(a.x.is_nan() && a.z.is_nan());
    assert_eq!(a.y, 1.0);
    let b = Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0).y_axis();
    assert!(b.x.is_nan() && b.y.is_nan() && b.z.is_nan());
}
