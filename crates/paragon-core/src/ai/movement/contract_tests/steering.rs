//! The player's steering (`PlayerSteering`, `GameModeExplore::Update` 0x00764150 and its helpers): the keys it reads
//! (`ReadInput` 0x00763A00), the direction it makes and keeps (`UpdateDirection` 0x00763CD0, `LimitTurnRate`
//! 0x00763850), and the drive it asks (`ApplySteering` 0x007636A0).

use super::*;
use crate::ai::drive::runs;
use crate::ai::drive::steering::{PlayerSteering, read_direction, read_input};
use crate::camera::Trail;
use crate::input::tables::NumberedInput::{
    self, CameraControlMode, LookAndRunForward, MoveCameraLeft, MoveCameraRight, MoveCharacterBackward,
    MoveCharacterForward, MoveCharacterLeft, MoveCharacterRight,
};
use crate::math::angle::{HALF_TURN, wrap_degrees};

/// How close a float heading or an eased angle must come, degrees: the float sums of `ToAngle` and the wrap.
const ANGLE_TOLERANCE: f32 = 1e-3;

/// `Input::IsDown` answering true for the inputs given.
fn held(keys: &[NumberedInput]) -> impl Fn(NumberedInput) -> bool + '_ {
    move |input| keys.contains(&input)
}

/// A steering whose kept direction is `direction`.
fn kept(direction: Vec3) -> PlayerSteering {
    PlayerSteering {
        direction,
        ..PlayerSteering::default()
    }
}

/// A steering that keeps `direction` at `length`, asked once at `yaw` with the changed flag cleared after, as `Update`
/// (0x00764150, 0x007641C3) clears it.
fn settled(direction: Vec3, length: f32, yaw: f32) -> PlayerSteering {
    let mut s = PlayerSteering::default();
    s.keep_direction(direction, length);
    s.apply_steering(Some(yaw), false);
    s.changed = false;
    s
}

/// When the keys are read, the steering shall immediately give x as right less left and y as forward less back, each
/// way 1.0 running and 0.5 walking, and z 0. [ReadInput 0x00763A00: 0x00763A4B-0x00763C02; the walk scale 0x00AE7104]
#[test]
fn the_keys_give_right_less_left_and_forward_less_back_at_the_gaits_value() {
    struct Case {
        name: &'static str,
        keys: &'static [NumberedInput],
        run: bool,
        read: Vec3,
    }
    let w = 0.5;
    #[rustfmt::skip]
    let cases = [
        Case { name: "forward is input 2", keys: &[MoveCharacterForward], run: true, read: Vec3::new(0.0, 1.0, 0.0) },
        Case { name: "or input 6", keys: &[LookAndRunForward], run: true, read: Vec3::new(0.0, 1.0, 0.0) },
        Case { name: "2 and 6: one way, not two", keys: &[MoveCharacterForward, LookAndRunForward], run: true, read: Vec3::new(0.0, 1.0, 0.0) },
        Case { name: "back is input 3", keys: &[MoveCharacterBackward], run: true, read: Vec3::new(0.0, -1.0, 0.0) },
        Case { name: "forward and back cancel", keys: &[MoveCharacterForward, MoveCharacterBackward], run: true, read: Vec3::ZERO },
        Case { name: "6 and back cancel", keys: &[LookAndRunForward, MoveCharacterBackward], run: true, read: Vec3::ZERO },
        Case { name: "nothing held", keys: &[], run: true, read: Vec3::ZERO },
        Case { name: "right is input 5", keys: &[MoveCharacterRight], run: true, read: Vec3::new(1.0, 0.0, 0.0) },
        Case { name: "left is input 4", keys: &[MoveCharacterLeft], run: true, read: Vec3::new(-1.0, 0.0, 0.0) },
        Case { name: "right and left cancel", keys: &[MoveCharacterRight, MoveCharacterLeft], run: true, read: Vec3::ZERO },
        Case { name: "27 alone strafes nothing", keys: &[MoveCameraRight], run: true, read: Vec3::ZERO },
        Case { name: "26 alone strafes nothing", keys: &[MoveCameraLeft], run: true, read: Vec3::ZERO },
        Case { name: "14 alone moves nothing", keys: &[CameraControlMode], run: true, read: Vec3::ZERO },
        Case { name: "27 with 14 strafes right", keys: &[MoveCameraRight, CameraControlMode], run: true, read: Vec3::new(1.0, 0.0, 0.0) },
        Case { name: "26 with 14 strafes left", keys: &[MoveCameraLeft, CameraControlMode], run: true, read: Vec3::new(-1.0, 0.0, 0.0) },
        Case { name: "5 or 27: one way", keys: &[MoveCameraRight, MoveCharacterRight, CameraControlMode], run: true, read: Vec3::new(1.0, 0.0, 0.0) },
        Case { name: "26 with 14 against 5", keys: &[MoveCameraLeft, MoveCharacterRight, CameraControlMode], run: true, read: Vec3::ZERO },
        Case { name: "walking: the walk scale", keys: &[MoveCharacterForward], run: false, read: Vec3::new(0.0, w, 0.0) },
        Case { name: "walking back and left", keys: &[MoveCharacterBackward, MoveCharacterLeft], run: false, read: Vec3::new(-w, -w, 0.0) },
        Case { name: "walking, nothing held", keys: &[], run: false, read: Vec3::ZERO },
        Case { name: "a walked diagonal", keys: &[MoveCharacterForward, MoveCharacterRight], run: false, read: Vec3::new(w, w, 0.0) },
        Case { name: "a run diagonal", keys: &[MoveCharacterForward, MoveCharacterRight], run: true, read: Vec3::new(1.0, 1.0, 0.0) },
        Case { name: "6 and 26 with 14", keys: &[LookAndRunForward, MoveCameraLeft, CameraControlMode], run: true, read: Vec3::new(-1.0, 1.0, 0.0) },
    ];
    for case in cases {
        assert_eq!(read_input(held(case.keys), case.run, 0), case.read, "{}", case.name);
    }
    // Whatever is held, z stays the caller's zero.
    let all = [
        MoveCharacterForward,
        MoveCharacterBackward,
        MoveCharacterLeft,
        MoveCharacterRight,
        LookAndRunForward,
        CameraControlMode,
        MoveCameraLeft,
        MoveCameraRight,
    ];
    for n in 0..1usize << all.len() {
        let keys: Vec<_> = all
            .iter()
            .enumerate()
            .filter(|(i, _)| n & (1 << i) != 0)
            .map(|(_, k)| *k)
            .collect();
        for run in [false, true] {
            assert_eq!(read_input(held(&keys), run, 0).z, 0.0, "{keys:?}");
        }
    }
}

/// Whenever the creature's effect flags meet 0x81 (DISABLE_MOVEMENT or DISABLE_INPUT), the steering shall read no key,
/// leaving the caller's zero vector. [ReadInput 0x00763A00, TEST AL, 0x81 at 0x00763A1D]
#[test]
fn no_key_is_read_under_the_disabling_flags() {
    let keys = [MoveCharacterForward, MoveCharacterRight];
    for flags in [
        crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED,
        crate::game::effects::FLAG_DISABLE_INPUT,
        0x81,
        -1,
    ] {
        assert_eq!(read_input(held(&keys), true, flags), Vec3::ZERO, "{flags:#x}");
    }
    assert_eq!(
        read_input(held(&keys), true, !0x81),
        Vec3::new(1.0, 1.0, 0.0),
        "any other flag reads"
    );
}

/// When the keys' direction is taken, the steering shall immediately keep its length as read and make it a unit only
/// when that length is over 1e-6, by Normalized, whose floor answers (1, 0, 0). [UpdateDirection 0x00763CD0:
/// 0x00763D99-0x00763DF4; Normalized 0x00451A30]
#[test]
fn the_direction_is_made_a_unit_above_a_millionth_and_its_length_kept_as_read() {
    struct Case {
        name: &'static str,
        read: Vec3,
        unit: Vec3,
        length: f32,
    }
    let tiny = Vec3::new(0.0, 0.5e-6, 0.0);
    let d = 0.5f32.sqrt();
    #[rustfmt::skip]
    let cases = [
        Case { name: "a walk forward", read: Vec3::new(0.0, 0.5, 0.0), unit: Vec3::Y, length: 0.5 },
        Case { name: "a run left", read: Vec3::new(-1.0, 0.0, 0.0), unit: -Vec3::X, length: 1.0 },
        Case { name: "a run diagonal", read: Vec3::new(1.0, 1.0, 0.0), unit: Vec3::new(d, d, 0.0), length: 2.0f32.sqrt() },
        Case { name: "a walked diagonal", read: Vec3::new(0.5, 0.5, 0.0), unit: Vec3::new(d, d, 0.0), length: d },
        Case { name: "just above the threshold: Normalized's (1, 0, 0)", read: Vec3::new(0.0, 2e-6, 0.0), unit: Vec3::X, length: 2e-6 },
        Case { name: "under it: kept as read", read: tiny, unit: tiny, length: 0.5e-6 },
        Case { name: "nothing", read: Vec3::ZERO, unit: Vec3::ZERO, length: 0.0 },
    ];
    for case in cases {
        let (unit, length) = read_direction(case.read, Vec3::ZERO, &mut Trail::default());
        assert!((unit - case.unit).length() < 1e-6, "{}: {unit:?}", case.name);
        assert!((length - case.length).abs() < 1e-6, "{}: {length}", case.name);
    }
}

/// When a key gives a direction, the steering shall immediately clear the camera's trail (following off, countdown -1);
/// no key direction leaves it as it was. [UpdateDirection 0x00763CD0: 0x00763D89-0x00763D97]
#[test]
fn a_key_direction_clears_the_cameras_trail() {
    struct Case {
        name: &'static str,
        trail: Trail,
        read: Vec3,
        after: Trail,
    }
    let cleared = Trail {
        following: false,
        wait: -1.0,
    };
    #[rustfmt::skip]
    let cases = [
        Case { name: "following: cleared", trail: Trail { following: true, wait: 0.25 }, read: Vec3::new(0.0, 0.5, 0.0), after: cleared },
        Case { name: "counting down: cleared", trail: Trail { following: false, wait: 0.25 }, read: Vec3::new(-1.0, 0.0, 0.0), after: cleared },
        Case { name: "no key direction: left", trail: Trail { following: true, wait: 0.25 }, read: Vec3::ZERO, after: Trail { following: true, wait: 0.25 } },
    ];
    for case in cases {
        let mut trail = case.trail;
        read_direction(case.read, Vec3::ZERO, &mut trail);
        assert_eq!(trail, case.after, "{}", case.name);
    }
}

/// UpdateDirection (0x00763CD0): the stick starts the trail once and the first key direction cancels it.
#[test]
fn stick_arms_camera_trail_until_keys_take_over() {
    let mut trail = Trail::default();
    let stick = Vec3::new(0.0, -0.5, 0.0);
    assert_eq!(read_direction(Vec3::ZERO, stick, &mut trail), (-Vec3::Y, 0.5));
    assert_eq!(trail.wait, 0.5);
    trail.step(0.25);
    read_direction(Vec3::ZERO, stick, &mut trail);
    assert_eq!(trail.wait, 0.25);
    assert_eq!(read_direction(Vec3::X, stick, &mut trail), (Vec3::X, 1.0));
    assert_eq!(trail, Trail::default());
}

/// When a new direction is eased from the kept one, the steering shall immediately turn it the short way by at most 360
/// degrees a second of the frame's time, unless the two are 100 or more apart. [LimitTurnRate 0x00763850:
/// 0x00763898-0x007639E6]
#[test]
fn the_direction_turns_at_most_360_degrees_a_second_unless_it_snaps() {
    struct Case {
        name: &'static str,
        from: Vec3,
        to: Vec3,
        dt: f32,
        angle: f32,
    }
    let at = Vec3::from_angle;
    #[rustfmt::skip]
    let cases = [
        Case { name: "90 to the right in 0.05 s: 18", from: Vec3::Y, to: Vec3::X, dt: 0.05, angle: -18.0 },
        Case { name: "90 to the left in 0.05 s", from: Vec3::Y, to: -Vec3::X, dt: 0.05, angle: 18.0 },
        Case { name: "a small turn is reached", from: Vec3::Y, to: at(-5.0), dt: 0.05, angle: -5.0 },
        Case { name: "10 within a 0.1 s step", from: Vec3::Y, to: at(10.0), dt: 0.1, angle: 10.0 },
        Case { name: "-10 within a 0.1 s step", from: Vec3::Y, to: at(-10.0), dt: 0.1, angle: -10.0 },
        Case { name: "a positive turn held", from: Vec3::Y, to: at(60.0), dt: 0.05, angle: 18.0 },
        Case { name: "a negative turn held", from: at(20.0), to: at(-40.0), dt: 0.05, angle: 20.0 - 18.0 },
        Case { name: "across the seam from 170 to -170: +", from: at(170.0), to: at(-170.0), dt: 0.01, angle: 170.0 + 3.6 },
        Case { name: "across the seam from -170 to 170: -", from: at(-170.0), to: at(170.0), dt: 0.01, angle: -170.0 - 3.6 },
        Case { name: "99 is eased", from: Vec3::Y, to: at(99.0), dt: 0.01, angle: 3.6 },
        Case { name: "100 snaps", from: Vec3::Y, to: at(100.0), dt: 0.01, angle: 100.0 },
        Case { name: "a frame of 0.01 s", from: Vec3::Y, to: Vec3::X, dt: 0.01, angle: -3.6 },
        Case { name: "a frame of 0.02 s", from: Vec3::Y, to: Vec3::X, dt: 0.02, angle: -7.2 },
        Case { name: "a frame of 0.1 s", from: Vec3::Y, to: Vec3::X, dt: 0.1, angle: -36.0 },
    ];
    for case in cases {
        let eased = kept(case.from).limit_turn_rate(case.to, case.dt);
        let turn = wrap_degrees(eased.to_angle() - case.angle, -HALF_TURN, HALF_TURN);
        assert!(turn.abs() < ANGLE_TOLERANCE, "{}: {}", case.name, eased.to_angle());
    }
    // The eased direction is FromAngle's: unit in x and y, z 0, whatever z the new one had.
    let eased = kept(Vec3::Y).limit_turn_rate(Vec3::new(-0.5, 0.5, 0.7).normalized(), 0.05);
    assert_eq!(eased.z, 0.0);
    assert!((eased - Vec3::from_angle(18.0)).length() < 1e-5);
}

/// When a new direction is eased and either it or the kept one is zero, or the two are the same or opposite, the
/// steering shall immediately take the new one as it is. [LimitTurnRate 0x00763850: 0x00763898, 0x007638C6, 0x0076391E]
#[test]
fn a_zero_same_or_opposite_direction_is_taken_as_it_is() {
    struct Case {
        name: &'static str,
        from: Vec3,
        to: Vec3,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a zero new one, from x", from: Vec3::X, to: Vec3::ZERO },
        Case { name: "a zero new one, from y", from: Vec3::Y, to: Vec3::ZERO },
        Case { name: "a zero new one, from 45", from: Vec3::from_angle(45.0), to: Vec3::ZERO },
        Case { name: "nothing kept, 30", from: Vec3::ZERO, to: Vec3::from_angle(30.0) },
        Case { name: "nothing kept, x", from: Vec3::ZERO, to: Vec3::X },
        Case { name: "the same, y", from: Vec3::Y, to: Vec3::Y },
        Case { name: "the same, -x", from: -Vec3::X, to: -Vec3::X },
        Case { name: "the same, x", from: Vec3::X, to: Vec3::X },
        Case { name: "opposite: snaps", from: Vec3::Y, to: -Vec3::Y },
    ];
    for case in cases {
        assert_eq!(kept(case.from).limit_turn_rate(case.to, 0.01), case.to, "{}", case.name);
    }
}

/// When the direction and length are kept, the steering shall immediately store them as given and set its changed flag
/// on any bit's difference, a NaN length included, never clearing it there. [UpdateDirection 0x00763CD0:
/// 0x00763E15-0x00763E54]
#[test]
fn keeping_a_direction_sets_the_changed_flag_on_any_difference() {
    struct Case {
        name: &'static str,
        direction: Vec3,
        length: f32,
        changed: bool,
    }
    let below_one = f32::from_bits(1.0f32.to_bits() - 1);
    #[rustfmt::skip]
    let cases = [
        Case { name: "the same", direction: Vec3::Y, length: 1.0, changed: false },
        Case { name: "a float step off", direction: Vec3::new(0.0, below_one, 0.0), length: 1.0, changed: true },
        Case { name: "a length that differs", direction: Vec3::Y, length: 0.5, changed: true },
        Case { name: "a NaN length", direction: Vec3::Y, length: f32::NAN, changed: true },
    ];
    for case in cases {
        let mut s = PlayerSteering::default();
        s.keep_direction(Vec3::Y, 1.0);
        s.changed = false;
        s.keep_direction(case.direction, case.length);
        assert_eq!(s.changed, case.changed, "{}", case.name);
        assert_eq!(s.direction, case.direction, "{}", case.name);
    }
    let mut s = PlayerSteering::default();
    s.keep_direction(Vec3::Y, f32::NAN);
    s.changed = false;
    s.keep_direction(Vec3::Y, f32::NAN);
    assert!(s.changed, "NaN against NaN differs");
    let mut s = PlayerSteering::default();
    s.keep_direction(Vec3::Y, 1.0);
    s.keep_direction(Vec3::Y, 1.0);
    assert!(s.changed, "only OR-ed: a frame like the last leaves it set");
    s.keep_direction(Vec3::X, 0.5);
    assert_eq!((s.direction, s.length), (Vec3::X, 0.5));
    s.keep_direction(Vec3::ZERO, 0.0);
    assert_eq!((s.direction, s.length), (Vec3::ZERO, 0.0));
}

/// When the steering is applied, the steering shall immediately keep the camera's yaw wrapped into 0..360 (its last
/// under free look), setting the changed flag when the wrapped yaw differs, NaN too. [ApplySteering 0x007636A0:
/// 0x007636BF-0x0076370A]
#[test]
fn the_cameras_yaw_is_kept_wrapped_and_a_new_one_is_a_change() {
    struct Case {
        name: &'static str,
        yaw: Option<f32>,
        kept_yaw: f32,
        changed: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "the same", yaw: Some(40.0), kept_yaw: 40.0, changed: false },
        Case { name: "41", yaw: Some(41.0), kept_yaw: 41.0, changed: true },
        Case { name: "400 is the 40 kept", yaw: Some(400.0), kept_yaw: 40.0, changed: false },
        Case { name: "free look keeps the last", yaw: None, kept_yaw: 40.0, changed: false },
    ];
    for case in cases {
        let mut s = settled(Vec3::Y, 1.0, 40.0);
        s.apply_steering(case.yaw, true);
        assert_eq!((s.yaw, s.changed), (case.kept_yaw, case.changed), "{}", case.name);
    }
    let mut s = settled(Vec3::Y, 1.0, 40.0);
    assert!(
        s.apply_steering(Some(f32::NAN), true).is_some(),
        "a NaN yaw is a change"
    );
    assert!(s.yaw.is_nan());
    let mut s = PlayerSteering::default();
    s.keep_direction(Vec3::Y, 1.0);
    s.apply_steering(Some(-90.0), false);
    assert_eq!(s.yaw, 270.0, "-90 kept as 270");
}

/// When the steering is applied, the steering shall immediately make its heading and facing the kept direction's angle
/// plus the yaw, wrapped into 0..360, the changed flag set if the heading differs. [ApplySteering 0x007636A0:
/// 0x00763712-0x007637B3; ToAngle 0x004EE570]
#[test]
fn the_heading_and_facing_are_the_direction_turned_by_the_yaw() {
    struct Case {
        name: &'static str,
        direction: Vec3,
        yaw: f32,
        heading: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "ahead under -90: 270", direction: Vec3::Y, yaw: -90.0, heading: 270.0 },
        Case { name: "left (90) under 300: 30", direction: -Vec3::X, yaw: 300.0, heading: 30.0 },
        Case { name: "right (-90) under 10: 280", direction: Vec3::X, yaw: 10.0, heading: 280.0 },
        Case { name: "back toward the camera under 20: 200", direction: -Vec3::Y, yaw: 20.0, heading: 200.0 },
    ];
    for case in cases {
        let mut s = PlayerSteering::default();
        s.keep_direction(case.direction, 1.0);
        let steer = s.apply_steering(Some(case.yaw), false).unwrap();
        assert!(
            (steer.heading - case.heading).abs() < ANGLE_TOLERANCE,
            "{}: {}",
            case.name,
            steer.heading
        );
        assert_eq!(
            (s.heading, s.facing, steer.facing),
            (steer.heading, steer.heading, steer.heading),
            "{}",
            case.name
        );
    }
    // The direction turned, the yaw alone unchanged: a change.
    let mut s = settled(Vec3::Y, 1.0, 40.0);
    s.direction = -Vec3::X;
    let steer = s.apply_steering(Some(40.0), true).expect("the heading changed");
    assert!((s.heading - 130.0).abs() < ANGLE_TOLERANCE && steer.heading == s.heading);
    // The engine's angles: 0 along +y, counter-clockwise; Wrap keeps -180 and 180.
    assert!(Vec3::Y.to_angle().abs() < 1e-4 && ((-Vec3::X).to_angle() - 90.0).abs() < 1e-4);
    assert!((Vec3::X.to_angle() + 90.0).abs() < 1e-4 && (Vec3::from_angle(90.0) - -Vec3::X).length() < 1e-5);
    let signed = |angle| wrap_degrees(angle, -HALF_TURN, HALF_TURN);
    assert!((signed(270.0) + 90.0).abs() < 1e-4);
    assert_eq!((signed(-180.0), signed(180.0)), (-180.0, 180.0));
}

/// When the steering is applied, the steering shall immediately ask the drive, with the heading, facing and yaw kept
/// and a run past 0.95, if anything changed or the creature is not driven. [ApplySteering 0x007636A0:
/// 0x007637BB-0x00763805; the bound 0x00B1CEF0]
#[test]
fn the_drive_is_asked_on_a_change_or_when_not_driven() {
    struct Case {
        name: &'static str,
        length: f32,
        run: bool,
    }

    let mut s = settled(Vec3::Y, 1.0, 40.0);
    assert!(s.apply_steering(Some(40.0), true).is_none(), "driven, unchanged");
    assert!(
        s.apply_steering(Some(40.0), false).is_some(),
        "not driven: asked though unchanged"
    );
    s.changed = true;
    assert!(
        s.apply_steering(Some(40.0), true).is_some(),
        "changed: asked though driven"
    );
    let mut s = settled(Vec3::Y, 1.0, 40.0);
    s.direction = Vec3::X;
    let steer = s.apply_steering(Some(100.0), true).unwrap();
    assert_eq!((steer.heading, steer.facing, steer.yaw), (s.heading, s.facing, s.yaw));
    assert!(s.yaw == 100.0 && (s.heading - 10.0).abs() < ANGLE_TOLERANCE);
    #[rustfmt::skip]
    let cases = [
        Case { name: "0.95 itself walks", length: 0.95, run: false },
        Case { name: "a float above runs", length: f32::from_bits(0.95_f32.to_bits() + 1), run: true },
        Case { name: "a walk's 0.5", length: 0.5, run: false },
        Case { name: "a run's 1.0", length: 1.0, run: true },
        Case { name: "a walked diagonal's 0.707", length: read_input(held(&[MoveCharacterForward, MoveCharacterRight]), false, 0).length(), run: false },
        Case { name: "a run diagonal's 1.41", length: read_input(held(&[MoveCharacterForward, MoveCharacterRight]), true, 0).length(), run: true },
    ];
    for case in cases {
        let mut s = PlayerSteering::default();
        s.keep_direction(Vec3::Y, case.length);
        assert_eq!(
            s.apply_steering(Some(0.0), false).unwrap().run,
            case.run,
            "{}",
            case.name
        );
        assert_eq!(runs(case.length), case.run, "{}", case.name);
    }
}

/// While the creature is driven, the steering shall ask the drive again at exactly the updates where what it keeps
/// changed, its flag cleared after each update. [Update 0x00764150: 0x007641B2, 0x007641C3; ApplySteering 0x007636A0: a
/// length alone, a yaw, a direction after a release]
#[test]
fn a_driven_creatures_drive_is_asked_again_at_each_change_alone() {
    struct Frame {
        name: &'static str,
        direction: Vec3,
        length: f32,
        yaw: Option<f32>,
        driven: bool,
        asked: bool,
    }
    #[rustfmt::skip]
    let frames = [
        Frame { name: "W held, running, not yet driven", direction: Vec3::Y, length: 1.0, yaw: Some(10.0), driven: false, asked: true },
        Frame { name: "the same, driven", direction: Vec3::Y, length: 1.0, yaw: Some(10.0), driven: true, asked: false },
        Frame { name: "the run toggled to a walk: the length alone", direction: Vec3::Y, length: 0.5, yaw: Some(10.0), driven: true, asked: true },
        Frame { name: "the camera turned", direction: Vec3::Y, length: 0.5, yaw: Some(20.0), driven: true, asked: true },
        Frame { name: "free look holds the yaw", direction: Vec3::Y, length: 0.5, yaw: None, driven: true, asked: false },
        Frame { name: "released", direction: Vec3::ZERO, length: 0.0, yaw: Some(20.0), driven: true, asked: true },
        Frame { name: "pressed again", direction: Vec3::Y, length: 0.5, yaw: Some(20.0), driven: true, asked: true },
    ];
    let mut s = PlayerSteering::default();
    let mut asked = Vec::new();
    for f in &frames {
        s.keep_direction(f.direction, f.length);
        asked.push(s.apply_steering(f.yaw, f.driven).is_some());
        s.changed = false;
    }
    let want: Vec<bool> = frames.iter().map(|f| f.asked).collect();
    assert_eq!(asked, want, "{:?}", frames.iter().map(|f| f.name).collect::<Vec<_>>());
    // Left set, the flag would ask again every frame.
    let mut s = PlayerSteering::default();
    s.keep_direction(Vec3::Y, 1.0);
    s.apply_steering(Some(30.0), false);
    s.keep_direction(Vec3::Y, 1.0);
    assert!(s.apply_steering(Some(30.0), true).is_some(), "not cleared: asked again");
}

/// When the direction kept this update is zero, every component equal to 0 (a negative zero too, a NaN not), the
/// steering shall end a driven creature's drive, whatever the length kept. [Update 0x00764150: 0x0076416D-0x00764190]
#[test]
fn a_zero_direction_kept_this_update_ends_a_driven_creatures_drive() {
    struct Case {
        name: &'static str,
        direction: Vec3,
        driven: bool,
        ends: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "nothing, driven", direction: Vec3::ZERO, driven: true, ends: true },
        Case { name: "nothing, not driven", direction: Vec3::ZERO, driven: false, ends: false },
        Case { name: "y", direction: Vec3::Y, driven: true, ends: false },
        Case { name: "x", direction: Vec3::X, driven: true, ends: false },
        Case { name: "z", direction: Vec3::Z, driven: true, ends: false },
        Case { name: "-z, not driven", direction: Vec3::new(0.0, 0.0, -1.0), driven: false, ends: false },
        Case { name: "a NaN x is not zero", direction: Vec3::new(f32::NAN, 0.0, 0.0), driven: true, ends: false },
        Case { name: "a NaN y", direction: Vec3::new(0.0, f32::NAN, 0.0), driven: true, ends: false },
        Case { name: "a NaN z", direction: Vec3::new(0.0, 0.0, f32::NAN), driven: true, ends: false },
        Case { name: "negative zeros are zero", direction: Vec3::new(-0.0, -0.0, -0.0), driven: true, ends: true },
        Case { name: "some negative zeros", direction: Vec3::new(-0.0, 0.0, -0.0), driven: true, ends: true },
        Case { name: "negative zeros, not driven", direction: Vec3::new(-0.0, -0.0, -0.0), driven: false, ends: false },
    ];
    for case in cases {
        assert_eq!(
            PlayerSteering::ends_drive(case.direction, case.driven),
            case.ends,
            "{}",
            case.name
        );
    }
    // The length does not decide; and the direction tested is the one kept this update, eased from the last.
    let mut s = PlayerSteering::default();
    s.keep_direction(Vec3::ZERO, 1.0);
    assert!(PlayerSteering::ends_drive(s.direction, true));
    s.keep_direction(Vec3::Y, 0.0);
    assert!(!PlayerSteering::ends_drive(s.direction, true));
    let mut trail = Trail::default();
    let mut s = PlayerSteering::default();
    s.keep_direction(Vec3::Y, 1.0);
    for (read, ends) in [(Vec3::ZERO, true), (Vec3::Y, false)] {
        let (unit, length) = read_direction(read, Vec3::ZERO, &mut trail);
        let direction = s.limit_turn_rate(unit, 0.05);
        s.keep_direction(direction, length);
        assert_eq!(PlayerSteering::ends_drive(s.direction, true), ends, "{read:?}");
    }
    // The unit direction is eased from the kept one before it is kept.
    let mut s = PlayerSteering::default();
    s.keep_direction(Vec3::Y, 1.0);
    let (unit, length) = read_direction(Vec3::X, Vec3::ZERO, &mut trail);
    let eased = s.limit_turn_rate(unit, 0.05);
    s.keep_direction(eased, length);
    assert!((s.direction.to_angle() + 18.0).abs() < ANGLE_TOLERANCE && s.length == 1.0);
}

/// While the world's clocks are stopped, the steering's update shall not stop a driven creature whose keys were let go;
/// while they run it shall. [PlayerSteering::Update 0x00764150: 0x00764197, 0x007641A2; SetWorldClocksStopped
/// 0x005D5540]
#[test]
fn keys_let_go_while_the_clocks_are_stopped_do_not_stop_the_drive() {
    const DRIVEN: bool = true;
    assert!(PlayerSteering::update_ends_drive(Vec3::ZERO, DRIVEN, false));
    assert!(!PlayerSteering::update_ends_drive(Vec3::ZERO, DRIVEN, true));
    assert!(!PlayerSteering::update_ends_drive(Vec3::Y, DRIVEN, false), "keys held");
    assert!(
        !PlayerSteering::update_ends_drive(Vec3::ZERO, !DRIVEN, false),
        "not driven"
    );
}
