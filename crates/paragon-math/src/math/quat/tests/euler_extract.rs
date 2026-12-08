//! `Yaw`, `Pitch`, `Roll`, and `GetYAxis` extraction tests for [`Quat`].

use super::super::Quat;
use super::bits;
use crate::math::Vec3;
use crate::math::angle::{DEGREES_PER_RADIAN, RADIANS_PER_DEGREE, degrees_to_radians};

/// `Quaternion::Roll` 0x004EE420: the identity has no roll.
#[test]
fn the_identity_has_no_roll() {
    assert_eq!(Quat::IDENTITY.roll(), 0.0);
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

/// 0x004EE420 step by step: the yaw (0x004EE310) off on the left about +z by its degrees times the double at
/// 0x00AF14C0 rounded to a float (`FromAxisAngle` 0x004CBC40, `Multiply` 0x004CB640 at 0x004EE48B), then the pitch
/// of that (0x004EE370 at 0x004EE4D5) off about +x the same way (0x004EE501), then atan2(-X.z, X.x) of `GetXAxis`
/// 0x004CBCE0 in double, rounded to a float, times the double at 0x00AF0E50 and rounded again.
#[test]
fn the_roll_takes_off_the_yaw_then_the_pitch_of_what_is_left_then_reads_x() {
    let radians = |degrees: f32| (f64::from(degrees) * RADIANS_PER_DEGREE) as f32;
    let q = Quat::from_xyzw(0.3, -0.2, 0.5, 0.78).normalize();
    let unyawed = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), radians(-q.yaw())) * q;
    let level = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), radians(-unyawed.pitch())) * unyawed;
    let Quat { x, y, z, w } = level;
    let x_axis = [
        1.0 - (y * y + z * z) * 2.0,
        (w * z + y * x) * 2.0,
        (x * z - y * w) * 2.0,
    ];
    let atan = f64::from(-x_axis[2]).atan2(f64::from(x_axis[0])) as f32;
    assert_eq!(q.roll(), (f64::from(atan) * DEGREES_PER_RADIAN) as f32);
    assert!(
        level.yaw().abs() < 1e-3 && level.pitch().abs() < 1e-3,
        "what is left is only a roll"
    );
}

/// 0x004EE420 undoes `FromYawPitchRoll` 0x004EE200 (z, then x, then y): for a pitch inside a quarter turn the roll
/// comes back.
#[test]
fn the_roll_of_yaw_pitch_roll_is_its_roll() {
    for (yaw, pitch, roll) in [
        (30.0, 20.0, 10.0),
        (-150.0, -60.0, 75.0),
        (90.0, 85.0, -120.0),
        (10.0, 0.0, 170.0),
    ] {
        let q = Quat::from_yaw_pitch_roll(yaw, pitch, roll);
        assert!((q.roll() - roll).abs() < 1e-2, "{yaw} {pitch} {roll}: {}", q.roll());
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

/// 0x004EE420 works on its own copy of the quaternion ([EBP+8]): the caller's is not changed.
#[test]
fn the_roll_leaves_the_quaternion_as_it_was() {
    let q = Quat::from_xyzw(0.1, 0.2, 0.3, 0.9).normalize();
    let before = q;
    let _ = q.roll();
    assert_eq!(q, before);
}

/// `Quaternion::Yaw` 0x004EE310 as the exe computes it: each atan2 argument kept wide and rounded to a float once
/// (0x004EE32C, 0x004EE346), the atan2 rounded to a float (0x004EE353), times the double at 0x00AF0E50 rounded
/// again.
fn exe_yaw(q: Quat) -> f32 {
    let [x, y, z, w] = [q.x, q.y, q.z, q.w].map(f64::from);
    let across = ((x * y - w * z) * -2.0) as f32;
    let along = (1.0 - (x * x + z * z) * 2.0) as f32;
    let radians = f64::from(across).atan2(f64::from(along)) as f32;
    (f64::from(radians) * DEGREES_PER_RADIAN) as f32
}

/// 0x004EE310: the identity has no yaw.
#[test]
fn the_identity_has_no_yaw() {
    assert_eq!(Quat::IDENTITY.yaw(), 0.0);
}

/// 0x004EE310: a turn about +z alone is its own yaw in degrees, counterclockwise positive.
#[test]
fn a_turn_about_z_alone_is_its_yaw() {
    for a in [90.0_f32, -90.0, 30.0, -150.0, 179.0] {
        let q = Quat::from_rotation_z(degrees_to_radians(a));
        assert!((q.yaw() - a).abs() < 1e-3, "{a}: {}", q.yaw());
    }
}

/// 0x004EE310: atan2(-2(xy - wz), 1 - 2(x² + z²)) times [`DEGREES_PER_RADIAN`], with the exe's roundings.
#[test]
fn the_yaw_rounds_each_argument_once_then_the_atan2_then_the_degrees() {
    for q in [
        Quat::from_xyzw(0.3, -0.2, 0.5, 0.78).normalize(),
        Quat::from_xyzw(0.1, 0.7, -0.3, 0.2).normalize(),
        Quat::from_xyzw(-0.61, 0.13, 0.37, -0.44),
        Quat::from_yaw_pitch_roll(33.3, -12.7, 81.9),
    ] {
        assert_eq!(q.yaw(), exe_yaw(q), "{q:?}");
    }
}

/// 0x004EE310 keeps xy and wz wide until their difference times -2.0 is stored (0x004EE32C), where `GetYAxis`
/// (0x004CBD30) has float products. With e = 1 + 2^-12 and (x, y, z, w) = (e/64, e, 1/64, 1), xy is
/// (1 + 2^-11 + 2^-24)/64, whose last bit a float product drops: the exe's argument is -(2^-16 + 2^-29), the float
/// reading's -2^-16. The other argument is 1 - 2^-10 - 2^-22 either way.
#[test]
fn the_yaw_keeps_the_products_wide_until_each_argument_is_stored() {
    let e = 1.0_f32 + 1.0 / 4096.0;
    let q = Quat::from_xyzw(e / 64.0, e, 1.0 / 64.0, 1.0);
    let across = -(2.0_f32.powi(-16) + 2.0_f32.powi(-29));
    let along = 1.0_f32 - 2.0_f32.powi(-10) - 2.0_f32.powi(-22);
    let radians = f64::from(across).atan2(f64::from(along)) as f32;
    assert_eq!(q.yaw(), (f64::from(radians) * DEGREES_PER_RADIAN) as f32);
    let narrow = f64::from(-(2.0_f32.powi(-16))).atan2(f64::from(along)) as f32;
    assert_ne!(
        q.yaw(),
        (f64::from(narrow) * DEGREES_PER_RADIAN) as f32,
        "not the yaw of float products"
    );
}

/// 0x004EE310 does not normalize: (0, 0, 1, 1) reads atan2(2, -1), not the 90 degrees of its unit form.
#[test]
fn the_yaw_is_taken_of_the_quaternion_as_given() {
    let raw = Quat::from_xyzw(0.0, 0.0, 1.0, 1.0);
    let radians = 2.0f64.atan2(-1.0) as f32;
    assert_eq!(raw.yaw(), (f64::from(radians) * DEGREES_PER_RADIAN) as f32);
    assert!((raw.normalize().yaw() - 90.0).abs() < 1e-3);
}

/// 0x004EE310 reads the bearing of the turned +y: a pitch inside a quarter turn and any roll after the yaw
/// (`FromYawPitchRoll` 0x004EE200) leave it.
#[test]
fn a_pitch_and_a_roll_after_the_yaw_leave_it() {
    for (yaw, pitch, roll) in [(30.0, 20.0, 10.0), (-150.0, -60.0, 75.0), (100.0, 85.0, -120.0)] {
        let q = Quat::from_yaw_pitch_roll(yaw, pitch, roll);
        assert!((q.yaw() - yaw).abs() < 1e-2, "{yaw} {pitch} {roll}: {}", q.yaw());
    }
}

/// 0x004EE310: a half turn about +z gives xy - wz = +0, times -2.0 (0x00AF2660) a -0, so atan2(-0, -1) is -180
/// degrees.
#[test]
fn a_half_turn_about_z_is_minus_a_half_turn() {
    let half = (std::f64::consts::PI as f32 as f64 * DEGREES_PER_RADIAN) as f32;
    assert_eq!(Quat::from_xyzw(0.0, 0.0, 1.0, 0.0).yaw(), -half);
}

/// `Quaternion::Pitch` 0x004EE370 as the exe computes it, from the turned +y (`GetYAxis` 0x004CBD30): y*y and x*x
/// each stored as a float (0x004EE3CF, 0x004EE3DD), their sum (0x004EE3E5) and its root (0x004EE3F2) too, atan2 of
/// the double z and that root rounded to a float (0x004EE403), times the double at 0x00AF0E50 rounded again
/// (0x004EE411).
fn exe_pitch(q: Quat) -> f32 {
    let axis = q.y_axis();
    let yy = axis.y * axis.y;
    let xx = axis.x * axis.x;
    let root = f64::from(yy + xx).sqrt() as f32;
    let radians = f64::from(axis.z).atan2(f64::from(root)) as f32;
    (f64::from(radians) * DEGREES_PER_RADIAN) as f32
}

/// 0x004EE370: the identity's +y is (0, 1, 0), so its pitch is atan2(0, 1), none.
#[test]
fn the_identity_has_no_pitch() {
    assert_eq!(Quat::IDENTITY.pitch(), 0.0);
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

/// 0x004EE370: each square, their sum and its root are floats, the atan2 rounded to a float, then times
/// [`DEGREES_PER_RADIAN`] rounded again.
#[test]
fn the_pitch_rounds_the_squares_the_sum_the_root_the_atan2_and_the_degrees() {
    for q in [
        Quat::from_xyzw(0.3, -0.2, 0.5, 0.78).normalize(),
        Quat::from_xyzw(0.1, 0.7, -0.3, 0.2).normalize(),
        Quat::from_xyzw(-0.61, 0.13, 0.37, -0.44),
        Quat::from_yaw_pitch_roll(33.3, -12.7, 81.9),
        Quat::from_yaw_pitch_roll(-140.0, 47.1, -5.5),
    ] {
        assert_eq!(q.pitch(), exe_pitch(q), "{q:?}");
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

/// 0x004EE370 reads the elevation of the turned +y, so a yaw before it and a roll after it (`FromYawPitchRoll`
/// 0x004EE200) leave it: the pitch inside a quarter turn comes back.
#[test]
fn a_yaw_before_and_a_roll_after_leave_the_pitch() {
    for (yaw, pitch, roll) in [(30.0, 20.0, 10.0), (-150.0, -60.0, 75.0), (100.0, 85.0, -120.0)] {
        let q = Quat::from_yaw_pitch_roll(yaw, pitch, roll);
        assert!((q.pitch() - pitch).abs() < 1e-2, "{yaw} {pitch} {roll}: {}", q.pitch());
    }
}

/// `Quaternion::GetYAxis` 0x004CBD30 as the exe computes it, in its order, every step a float's (the game thread's
/// x87 at single precision).
fn exe_y_axis(q: Quat) -> Vec3 {
    let Quat { x, y, z, w } = q;
    let zz = z * z;
    let xx = x * x;
    Vec3::new((x * y - w * z) * 2.0, 1.0 - (zz + xx) * 2.0, (x * w + z * y) * 2.0)
}

/// 0x004CBD30-0x004CBD4B: x*y and w*z each a float, their difference a float, doubled. With e = 1 + 2^-12,
/// (e/64)*e = (1 + 2^-11 + 2^-24)/64 loses its last bit, so the x is 2^-16, not 2^-16 + 2^-29.
#[test]
fn the_y_axis_x_is_twice_xy_less_wz_in_floats() {
    let e = 1.0_f32 + 1.0 / 4096.0;
    let q = Quat::from_xyzw(e / 64.0, e, 1.0 / 64.0, 1.0);
    assert_eq!(q.y_axis().x, 2.0_f32.powi(-16));
    assert_eq!(q.y_axis().x.to_bits(), exe_y_axis(q).x.to_bits());
}

/// 0x004CBD4D-0x004CBD60: 1 - (z² + x²)*2, each step a float. With z = 1 + 2^-12, z² = 1 + 2^-11 + 2^-24 drops its
/// last bit, so the y is -(1 + 2^-10 + 2^-11), not -(1 + 2^-10 + 2^-11 + 2^-23).
#[test]
fn the_y_axis_y_is_one_less_twice_x2_plus_z2_in_floats() {
    let e = 1.0_f32 + 1.0 / 4096.0;
    let q = Quat::from_xyzw(1.0 / 64.0, 0.0, e, 1.0);
    assert_eq!(q.y_axis().y, -(1.0 + 2.0_f32.powi(-10) + 2.0_f32.powi(-11)));
    assert_eq!(q.y_axis().y.to_bits(), exe_y_axis(q).y.to_bits());
}

/// 0x004CBD63-0x004CBD72: (x*w + z*y)*2, each step a float. With x = w = 1 + 2^-12 and z = 2^-24, y = 1, x*w rounds
/// to 1 + 2^-11 and adding 2^-24 is a tie to even that keeps it, so the z is 2 + 2^-10, not 2 + 2^-10 + 2^-22.
#[test]
fn the_y_axis_z_is_twice_xw_plus_zy_in_floats() {
    let e = 1.0_f32 + 1.0 / 4096.0;
    let q = Quat::from_xyzw(e, 1.0, 2.0_f32.powi(-24), e);
    assert_eq!(q.y_axis().z, 2.0 + 2.0_f32.powi(-10));
    assert_eq!(q.y_axis().z.to_bits(), exe_y_axis(q).z.to_bits());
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
    for q in [
        Quat::from_xyzw(0.3, -0.2, 0.5, 0.78),
        Quat::from_xyzw(-0.61, 0.13, 0.37, -0.44),
        Quat::from_xyzw(2.0, -1.5, 0.25, 3.0),
    ] {
        assert_eq!(bits(q.y_axis()), bits(exe_y_axis(q)), "{q:?}");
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
