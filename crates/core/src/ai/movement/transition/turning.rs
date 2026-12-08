use crate::ai::movement::root_motion;
use crate::math::angle::{HALF_TURN, wrap_degrees};
use crate::math::{Quat, TOLERANCE, Vec3};

/// The standing turn's least angle for a clip, degrees (`EnterTurnInPlace` 0x00A6AFF0, the literal 30.0).
const TURN_CLIP_ANGLE: f32 = 30.0;

/// The standing turn's clip row (`EnterTurnInPlace`): none at 30 degrees or under; over, 61 `turnl90` to the left (turn
/// bit 4), 59 `turnr90` to the right, whatever the angle (the 180s, 58 and 60, are never used).
pub fn turn_row(angle: f32, left: bool) -> Option<i32> {
    (angle > TURN_CLIP_ANGLE).then_some(if left { 61 } else { 59 })
}

/// The degrees a turn clip's length is made to turn by a second out of combat (`EnterTurnInPlace`, the float at
/// 0x00B59A78).
const TURN_DEGREES_PER_SECOND: f32 = 120.0;
/// The same with the anim controller's combat byte (+0x6C), the float at 0x00B59A7C.
const COMBAT_TURN_DEGREES_PER_SECOND: f32 = 240.0;
/// The most a turn clip plays at out of combat (the float at 0x00B59AD0).
const TURN_MOST_RATE: f32 = 1.3;
/// The same with the combat byte (the float at 0x00AE7130).
const COMBAT_TURN_MOST_RATE: f32 = 3.0;

/// The turn clip's play rate (`EnterTurnInPlace`, 0x00A6B068..0x00A6B0C2): the clip's whole milliseconds (`GetLengthMs`
/// 0x00A38ED0) times the double at 0x00AE7118 ([`SECONDS_PER_MS`](crate::ai::ai_slice::SECONDS_PER_MS), `FMUL` at
/// 0x00A6B0A7) times [`TURN_DEGREES_PER_SECOND`] over `angle`, so that it lasts
/// `angle` / 120 seconds, at most [`TURN_MOST_RATE`]; with the combat byte [`COMBAT_TURN_DEGREES_PER_SECOND`] and
/// [`COMBAT_TURN_MOST_RATE`]. The product is the FPU's, rounded to a float only as it is stored; the cap takes the rate
/// only where the most is below it (`FCOM`, `TEST AH, 5`, `JP` at 0x00A6B0B3..0x00A6B0BA), so a NaN rate is kept.
pub fn turn_rate(length_ms: i32, angle: f32, combat: bool) -> f32 {
    let (base, most) = if combat {
        (COMBAT_TURN_DEGREES_PER_SECOND, COMBAT_TURN_MOST_RATE)
    } else {
        (TURN_DEGREES_PER_SECOND, TURN_MOST_RATE)
    };
    let rate = f64::from(length_ms) * crate::ai::ai_slice::SECONDS_PER_MS * (f64::from(base) / f64::from(angle));
    if f64::from(most) < rate { most } else { rate as f32 }
}

/// A standing turn's clip as `EnterTurnInPlace` plays it: its play rate (`PlayTransition` 0x00A6A300) and the root
/// motion's yaw scale (`RootMotion::SetYawScale` 0x00A65D10).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TurnClip {
    pub rate: f32,
    pub yaw_scale: f32,
}

/// `MovementAnimController::EnterTurnInPlace` (0x00A6AFF0) for the clip found for the turn's row ([`turn_row`], then
/// `AnimBase::GetNodeById` 0x00A5E390; none found, or 30 degrees or under, or no turn bit, is `EndTransition`
/// 0x00A6BF70, the caller's): `angle` is `Vector3::AngleBetween` (0x004D4C90) of the anim input's facing and desired
/// facing, `combat` the anim controller's combat byte (+0x6C). The rate is [`turn_rate`] of the clip's whole
/// milliseconds (`GetLengthMs`); the yaw scale [`turn_yaw_scale`] of the yaw (`Quaternion::Yaw` 0x004EE310) of the
/// clip's gob rotation at those milliseconds (`AnimClip::GetGobRotation` 0x00A38F70, the identity where it has no
/// track).
pub fn enter_turn_in_place(clip: &impl root_motion::GobClip, angle: f32, combat: bool) -> TurnClip {
    let length_ms = root_motion::length_ms(clip);
    let end_yaw = root_motion::rotation_ms(clip, length_ms).yaw();
    TurnClip {
        rate: turn_rate(length_ms, angle, combat),
        yaw_scale: turn_yaw_scale(angle, end_yaw),
    }
}

/// The turn clip's yaw scale (`EnterTurnInPlace`): its end turn made the angle, |angle / end yaw|; 0 for a clip with no
/// turn, its end yaw within the float [`TOLERANCE`] either way (the floats at 0x00B59AB8 and 0x00B0F380, 0x00A6B10F to
/// 0x00A6B131).
pub fn turn_yaw_scale(angle: f32, end_yaw: f32) -> f32 {
    if end_yaw.abs() > TOLERANCE as f32 {
        (angle / end_yaw).abs()
    } else {
        0.0
    }
}

/// The controller's fast turn (`MovementController::TurnTowardMovement` 0x00A63B20), run in every state but idle: the
/// creature's `orientation` (its frame's +0x10) turned toward the desired facing `toward`. A zero `toward` turns
/// nothing (0x00A63B6A..0x00A63B9C). The angle is `Angle::Wrap` (0x004EDD70, to -180 and 180) of the two's
/// `Vector3::ToAngle` (0x004EE570) bearings' difference; at or under 1e-6 (the float at 0x00B596B8) nothing turns. Else
/// the turn is at most dt x 180 degrees / (0.4 - 0.28 |angle| / 180) seconds
/// ([`crate::game_modes::staging::turn_step`]), never past the angle, made by `Quaternion::FromYawPitchRoll`
/// (0x004EE200) of it, `RotateVector` (0x004CB6D0) of the orientation and `Vector3::Normalized` (0x00451A30), which the
/// frame keeps (0x00A63CC3..0x00A63CD1). `ms` is the frame's whole milliseconds (the frame's +0x30, `FILD` at
/// 0x00A63C1D), made seconds by the double 0.001 (0x00AE7118) and stored as a float (0x00A63C26):
/// [`crate::ai::movement::ms_seconds`].
pub fn fast_turn(orientation: Vec3, toward: Vec3, ms: i32) -> Vec3 {
    if toward == Vec3::ZERO {
        return orientation;
    }
    let angle = wrap_degrees(toward.to_angle() - orientation.to_angle(), -HALF_TURN, HALF_TURN);
    if angle.abs() <= TOLERANCE as f32 {
        return orientation;
    }
    let step = crate::game_modes::staging::turn_step(angle, crate::ai::movement::ms_seconds(ms));
    Quat::from_yaw_pitch_roll(step, 0.0, 0.0)
        .rotate(orientation)
        .normalized()
}

/// The side a transition turns to (`MovementAnimController::ComputeMoveFlags` 0x00A6A0B0, 0x00A6A0BD..0x00A6A127): to
/// the left, bit 4, where the z of `facing` x `toward` (`Vector3::Cross` 0x00451AF0) is above 0; else to the right,
/// bit 8.
pub fn turns_left(facing: Vec3, toward: Vec3) -> bool {
    facing.cross(toward).z > 0.0
}

#[cfg(test)]
mod tests;
