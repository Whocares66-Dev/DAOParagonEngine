use super::*;

/// A clip as `EnterTurnInPlace` reads it: its length and its gob rotation (none: no rotation track), the same at
/// any time.
struct TurnFixture {
    seconds: f32,
    rotation: Option<Quat>,
}

impl crate::ai::movement::root_motion::GobClip for TurnFixture {
    fn length(&self) -> f32 {
        self.seconds
    }
    fn translation_at(&self, _: f32) -> Option<Vec3> {
        None
    }
    fn rotation_at(&self, _: f32) -> Option<Quat> {
        self.rotation
    }
}

fn turning_clip(seconds: f32, end_yaw: f32) -> TurnFixture {
    TurnFixture {
        seconds,
        rotation: Some(Quat::from_yaw_pitch_roll(end_yaw, 0.0, 0.0)),
    }
}

/// `EnterTurnInPlace` 0x00A6AFF0's row: 0x00A6B016..0x00A6B021, `angle > 30.0` or the transition ends, so 30 itself
/// and a NaN play no clip; 0x00A6B027..0x00A6B046, the left bit (4) takes 0x3D, the right (8) 0x3B, whatever the
/// angle over 30.
#[test]
fn enter_turn_in_place_0x00a6aff0_row() {
    #[rustfmt::skip]
    let cases = [
        ("30 degrees", TURN_CLIP_ANGLE, None, None),
        ("10 degrees", 10.0, None, None),
        ("a NaN angle", f32::NAN, None, None),
        ("just over 30", 30.01, Some(0x3D), Some(0x3B)),
        ("31 degrees", 31.0, Some(0x3D), Some(0x3B)),
        ("90 degrees", 90.0, Some(0x3D), Some(0x3B)),
        ("179 degrees", 179.0, Some(0x3D), Some(0x3B)),
    ];
    for (case, angle, row_left, row_right) in cases {
        assert_eq!(turn_row(angle, true), row_left, "{case}, left");
        assert_eq!(turn_row(angle, false), row_right, "{case}, right");
    }
}

/// 0x00A6B09B..0x00A6B0AD: a 0.8 s clip is made to last angle / 120 seconds: 90 degrees at 0.8 / 0.75, 180 at 0.8 /
/// 1.5.
#[test]
fn enter_turn_in_place_0x00a6aff0_rate_makes_the_clip_last_angle_over_120() {
    let clip = turning_clip(0.8, 90.0);
    let turn = enter_turn_in_place(&clip, 90.0, false);
    assert!((turn.rate - 0.8 / 0.75).abs() < 1e-5, "{turn:?}");
    let turn = enter_turn_in_place(&clip, 180.0, false);
    assert!((turn.rate - 0.8 / 1.5).abs() < 1e-5, "{turn:?}");
    assert!((turn_rate(800, 170.0, false) - 0.8 * TURN_DEGREES_PER_SECOND / 170.0).abs() < 1e-5);
}

/// 0x00A6B0AF..0x00A6B0C2: out of combat the rate is at most 1.3: a 0.8 s clip turned 45 degrees would be 2.13.
#[test]
fn enter_turn_in_place_0x00a6aff0_rate_is_at_most_1_3() {
    assert_eq!(
        enter_turn_in_place(&turning_clip(0.8, 90.0), 45.0, false).rate,
        TURN_MOST_RATE
    );
    assert_eq!(turn_rate(5000, 90.0, false), TURN_MOST_RATE);
}

/// 0x00A6B068..0x00A6B097: with the combat byte the base is 240 and the cap 3.0.
#[test]
fn enter_turn_in_place_0x00a6aff0_combat_takes_240_and_3() {
    let clip = turning_clip(0.8, 90.0);
    let turn = enter_turn_in_place(&clip, 180.0, true);
    assert!(
        (turn.rate - 0.8 * COMBAT_TURN_DEGREES_PER_SECOND / 180.0).abs() < 1e-5,
        "{turn:?}"
    );
    assert_eq!(enter_turn_in_place(&clip, 45.0, true).rate, COMBAT_TURN_MOST_RATE);
    // Out of combat the same turn is capped at 1.3.
    assert_eq!(enter_turn_in_place(&clip, 45.0, false).rate, TURN_MOST_RATE);
}

/// `GetLengthMs` (0x00A38ED0): the length is whole milliseconds, the fraction dropped: 0.9005 s is 900 ms.
#[test]
fn enter_turn_in_place_0x00a6aff0_takes_the_clips_whole_milliseconds() {
    let turn = enter_turn_in_place(&turning_clip(0.9005, 90.0), 90.0, false);
    assert!((turn.rate - 900.0 * 0.001 * 120.0 / 90.0).abs() < 1e-6, "{turn:?}");
    assert_eq!(turn.rate, turn_rate(900, 90.0, false));
}

/// 0x00A6B0F2..0x00A6B13F: the yaw scale is |angle / end yaw|, either side's yaw.
#[test]
fn enter_turn_in_place_0x00a6aff0_yaw_scale_makes_the_clips_turn_the_angle() {
    let turn = enter_turn_in_place(&turning_clip(0.8, 90.0), 45.0, false);
    assert!((turn.yaw_scale - 0.5).abs() < 1e-4, "{turn:?}");
    let turn = enter_turn_in_place(&turning_clip(0.8, -90.0), 135.0, false);
    assert!((turn.yaw_scale - 1.5).abs() < 1e-4, "{turn:?}");
    assert!((turn_yaw_scale(170.0, 90.0) - 170.0 / 90.0).abs() < 1e-6);
    assert!((turn_yaw_scale(45.0, -90.0) - 0.5).abs() < 1e-6);
}

/// 0x00A6B105..0x00A6B131: an end yaw within 1e-6 either way scales by 0; past it, either side, it does not.
#[test]
fn enter_turn_in_place_0x00a6aff0_no_end_yaw_scales_by_zero() {
    assert_eq!(enter_turn_in_place(&turning_clip(0.8, 0.0), 90.0, false).yaw_scale, 0.0);
    assert_eq!(turn_yaw_scale(90.0, 0.0), 0.0);
    assert_eq!(turn_yaw_scale(90.0, TOLERANCE as f32), 0.0);
    assert_eq!(turn_yaw_scale(90.0, -(TOLERANCE as f32)), 0.0);
    assert!(turn_yaw_scale(90.0, 0.001) > 0.0);
    assert!(turn_yaw_scale(90.0, -0.001) > 0.0);
}

/// 0x00A6B0D6..0x00A6B0F2: `GetGobRotation` leaves the caller's identity for a clip with no rotation track: its yaw
/// is 0 and the scale 0, the rate still the clip's.
#[test]
fn enter_turn_in_place_0x00a6aff0_no_rotation_track_scales_by_zero() {
    let flat = TurnFixture {
        seconds: 0.8,
        rotation: None,
    };
    let turn = enter_turn_in_place(&flat, 90.0, false);
    assert_eq!(turn.yaw_scale, 0.0);
    assert_eq!(turn.rate, turn_rate(800, 90.0, false));
}

/// A clip whose gob yaw grows by 100 degrees a second.
struct Winding(f32);

impl crate::ai::movement::root_motion::GobClip for Winding {
    fn length(&self) -> f32 {
        self.0
    }
    fn translation_at(&self, _: f32) -> Option<Vec3> {
        None
    }
    fn rotation_at(&self, seconds: f32) -> Option<Quat> {
        Some(Quat::from_yaw_pitch_roll(seconds * 100.0, 0.0, 0.0))
    }
}

/// 0x00A6B0E9..0x00A6B0F2: the gob rotation is sampled at the clip's whole milliseconds (EBX, `GetLengthMs`): a
/// 0.9005 s clip at 900 ms, where this one has turned 90 degrees, not at its start.
#[test]
fn enter_turn_in_place_0x00a6aff0_end_yaw_is_sampled_at_the_clips_whole_milliseconds() {
    let turn = enter_turn_in_place(&Winding(0.9005), 45.0, false);
    assert!((turn.yaw_scale - 0.5).abs() < 1e-4, "{turn:?}");
    let turn = enter_turn_in_place(&Winding(0.5), 90.0, false);
    assert!((turn.yaw_scale - 1.8).abs() < 1e-3, "{turn:?}");
}

#[test]
fn the_fast_turn_never_overshoots() {
    // A 60 Hz frame as the controller takes it: 16 whole milliseconds.
    let ms = FIXTURE_FRAME_MS;
    // 90 degrees to the left: 692 degrees a second at first (0x00A63C04..0x00A63C81).
    let after = fast_turn(Vec3::Y, Vec3::from_angle(90.0), ms);
    let dt = crate::ai::movement::ms_seconds(ms);
    assert!((after.to_angle() - 692.3 * dt).abs() < 0.1, "{}", after.to_angle());
    let target = Vec3::from_angle(57.0);
    let mut o = Vec3::Y;
    for _ in 0..60 {
        o = fast_turn(o, target, ms);
    }
    assert!(o.angle_between(target) < 1e-3, "{o:?}");
}

/// 0x00A63B20: the turn is the orientation turned by `FromYawPitchRoll` and normalised (0x00451A30): it stays on
/// the ground and unit, whichever way it turns.
#[test]
fn turn_toward_movement_0x00a63b20_keeps_the_orientation_unit_on_the_ground() {
    let ms = 2 * FIXTURE_FRAME_MS;
    for (from, to) in [(0.0, 170.0), (10.0, -150.0), (-179.0, 179.0)] {
        let o = fast_turn(Vec3::from_angle(from), Vec3::from_angle(to), ms);
        assert!((o.length() - 1.0).abs() < 1e-6, "{from} to {to}: {o:?}");
        assert!(o.z.abs() < 1e-6, "{o:?}");
    }
    // Across the half turn the shorter way: from -179 to 179 is 2 degrees to the right, not 358 to the left.
    let o = fast_turn(Vec3::from_angle(-179.0), Vec3::from_angle(179.0), ms);
    assert!(wrap_degrees(o.to_angle() + 179.0, -HALF_TURN, HALF_TURN) < 0.0);
}

/// 0x00A63B6A..0x00A63B9C: a desired facing of zero turns nothing; 0x00A63C17: within 1e-6 degrees, nothing either.
#[test]
fn turn_toward_movement_0x00a63b20_turns_nothing_toward_zero_or_along_the_facing() {
    let o = Vec3::from_angle(33.0);
    assert_eq!(fast_turn(o, Vec3::ZERO, FIXTURE_SECOND_MS), o);
    assert_eq!(fast_turn(o, o, FIXTURE_SECOND_MS), o);
}

/// 0x00A63C2A..0x00A63C81: the most a frame turns is dt x 180 / (0.4 - 0.28 |angle| / 180) degrees, in the angle's
/// sign, and an angle under that is turned whole: a quarter turn over 16 ms is 0.016 x 180 / 0.26 degrees, either
/// way.
#[test]
fn turn_toward_movement_0x00a63b20_turns_at_most_the_frames_step_in_the_angles_sign() {
    let dt = crate::ai::movement::ms_seconds(FIXTURE_FRAME_MS);
    let most = dt * 180.0 / (0.4 - 0.28 * 90.0 / 180.0);
    let left = fast_turn(Vec3::Y, Vec3::from_angle(90.0), FIXTURE_FRAME_MS);
    assert!((left.to_angle() - most).abs() < 1e-3, "{}", left.to_angle());
    let right = fast_turn(Vec3::Y, Vec3::from_angle(-90.0), FIXTURE_FRAME_MS);
    assert!((right.to_angle() + most).abs() < 1e-3, "{}", right.to_angle());
    // Two degrees is under the frame's most: turned whole, not past.
    let near = fast_turn(Vec3::Y, Vec3::from_angle(2.0), FIXTURE_FRAME_MS);
    assert!((near.to_angle() - 2.0).abs() < 1e-3, "{}", near.to_angle());
    let near = fast_turn(Vec3::Y, Vec3::from_angle(-2.0), FIXTURE_FRAME_MS);
    assert!((near.to_angle() + 2.0).abs() < 1e-3, "{}", near.to_angle());
}

/// 0x00A63C17: only an angle at or under 1e-6 degrees ([`TOLERANCE`] as the float at 0x00B596B8) is not turned; a
/// hundredth of a degree is turned whole.
#[test]
fn turn_toward_movement_0x00a63b20_turns_any_angle_over_the_epsilon() {
    let o = Vec3::from_angle(0.0);
    assert_eq!(fast_turn(o, o, FIXTURE_FRAME_MS), o);
    let turned = fast_turn(o, Vec3::from_angle(0.01), FIXTURE_FRAME_MS);
    assert!(turned.to_angle() > TOLERANCE as f32, "{}", turned.to_angle());
    assert!((turned.to_angle() - 0.01).abs() < 1e-4, "{}", turned.to_angle());
}

/// 0x00A63C1D..0x00A63C26: the frame's time is its whole milliseconds times 0.001, so a turn over 16 ms is the turn
/// of `ms_seconds(16)` seconds, and none at all over 0 ms.
#[test]
fn turn_toward_movement_0x00a63b20_takes_the_frames_whole_milliseconds() {
    let target = Vec3::from_angle(90.0);
    let turned = fast_turn(Vec3::Y, target, FIXTURE_FRAME_MS);
    let step = crate::game_modes::staging::turn_step(90.0, crate::ai::movement::ms_seconds(FIXTURE_FRAME_MS));
    assert!(
        (turned.to_angle() - step).abs() < 1e-3,
        "{} against {step}",
        turned.to_angle()
    );
    assert!(fast_turn(Vec3::Y, target, 0).to_angle().abs() < 1e-6);
}

/// Fixture: a 60 Hz frame as the controller takes it, whole milliseconds.
const FIXTURE_FRAME_MS: i32 = 16;

/// Fixture: a second in whole milliseconds.
const FIXTURE_SECOND_MS: i32 = 1000;
