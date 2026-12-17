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
        ("30 degrees", 30.0, None, None),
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

/// EnterTurnInPlace (0x00A6AFF0) plays at 120 degrees/s capped at 1.3, or 240 capped
/// at 3 in combat. GetLengthMs (0x00A38ED0) truncates the clip length before scaling.
#[test]
fn enter_turn_in_place_rate_by_length_angle_and_combat() {
    for (seconds, angle, combat, expected) in [
        (0.8, 90.0, false, 1.066_666_7),
        (0.8, 180.0, false, 0.533_333_36),
        (0.8, 170.0, false, 0.564_705_9),
        (0.8, 45.0, false, 1.3),
        (5.0, 90.0, false, 1.3),
        (0.8, 180.0, true, 1.066_666_7),
        (0.8, 45.0, true, 3.0),
        (0.9005, 90.0, false, 1.2),
    ] {
        let turn = enter_turn_in_place(&turning_clip(seconds, 90.0), angle, combat);
        assert_eq!(turn.rate, expected, "{seconds}s {angle} degrees combat={combat}");
    }
}

/// 0x00A6B0F2..0x00A6B13F: the yaw scale is |angle / end yaw|, either side's yaw.
#[test]
fn enter_turn_in_place_0x00a6aff0_yaw_scale_makes_the_clips_turn_the_angle() {
    let turn = enter_turn_in_place(&turning_clip(0.8, 90.0), 45.0, false);
    assert!((turn.yaw_scale - 0.5).abs() < 1e-4, "{turn:?}");
    let turn = enter_turn_in_place(&turning_clip(0.8, -90.0), 135.0, false);
    assert!((turn.yaw_scale - 1.5).abs() < 1e-4, "{turn:?}");
    assert!((turn_yaw_scale(170.0, 90.0) - 1.888_888_8).abs() < 1e-6);
    assert!((turn_yaw_scale(45.0, -90.0) - 0.5).abs() < 1e-6);
}

/// 0x00A6B105..0x00A6B131: an end yaw within 1e-6 either way scales by 0; past it, either side, it does not.
#[test]
fn enter_turn_in_place_0x00a6aff0_no_end_yaw_scales_by_zero() {
    assert_eq!(enter_turn_in_place(&turning_clip(0.8, 0.0), 90.0, false).yaw_scale, 0.0);
    assert_eq!(turn_yaw_scale(90.0, 0.0), 0.0);
    assert_eq!(turn_yaw_scale(90.0, 1e-6), 0.0);
    assert_eq!(turn_yaw_scale(90.0, -1e-6), 0.0);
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
    assert_eq!(turn.rate, 1.066_666_7);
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

/// MovementController::TurnTowardMovement (0x00A63B20) converges and holds the target.
#[test]
fn the_fast_turn_reaches_the_target_and_stays_there() {
    let target = Vec3::from_angle(57.0);
    let mut o = Vec3::Y;
    for _ in 0..60 {
        o = fast_turn(o, target, 16);
        assert!(o.to_angle() <= 57.001, "{o:?}");
    }
    assert!(o.angle_between(target) < 1e-3, "{o:?}");
}

/// 0x00A63B20: the turn is the orientation turned by `FromYawPitchRoll` and normalised (0x00451A30): it stays on
/// the ground and unit, whichever way it turns.
#[test]
fn turn_toward_movement_0x00a63b20_keeps_the_orientation_unit_on_the_ground() {
    let ms = 32;
    for (from, to) in [(0.0, 170.0), (10.0, -150.0), (-179.0, 179.0)] {
        let o = fast_turn(Vec3::from_angle(from), Vec3::from_angle(to), ms);
        assert!((o.length() - 1.0).abs() < 1e-6, "{from} to {to}: {o:?}");
        assert!(o.z.abs() < 1e-6, "{o:?}");
    }
    // Across the half turn the shorter way: from -179 to 179 is 2 degrees to the right, not 358 to the left.
    let o = fast_turn(Vec3::from_angle(-179.0), Vec3::from_angle(179.0), ms);
    assert!(wrap_degrees(o.to_angle() + 179.0, -HALF_TURN, HALF_TURN) < 0.0);
}

/// TurnTowardMovement (0x00A63B20) leaves zero and aligned targets alone. A 90-degree
/// turn takes 0.26 s per half-turn, so 16 ms gives 11.076923 degrees in either direction.
/// Smaller angles end at the target, even for a hundredth of a degree.
#[test]
fn turn_toward_movement_stops_at_the_target_or_the_frames_limit() {
    let o = Vec3::from_angle(33.0);
    assert_eq!(fast_turn(o, Vec3::ZERO, 1000), o);
    assert_eq!(fast_turn(o, o, 1000), o);
    assert_eq!(fast_turn(Vec3::Y, Vec3::Y, 16), Vec3::Y);
    for (angle, ms, expected) in [
        (90.0, 16, 11.076_923),
        (-90.0, 16, -11.076_923),
        (2.0, 16, 2.0),
        (-2.0, 16, -2.0),
        (0.01, 16, 0.01),
    ] {
        let turned = fast_turn(Vec3::Y, Vec3::from_angle(angle), ms).to_angle();
        assert!((turned - expected).abs() < 1e-4, "{angle} in {ms} ms: {turned}");
    }
    assert!(fast_turn(Vec3::Y, Vec3::from_angle(90.0), 0).to_angle().abs() < 1e-6);
}
