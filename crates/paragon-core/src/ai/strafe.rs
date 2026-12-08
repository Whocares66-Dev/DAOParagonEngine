//! A creature that moves in combat facing its target: the movement controller's move target and the combat movement
//! tree's strafe weights, as the exe has them (read in the GOG exe; DAOLib dev/ANIMATION.md, "Movement animation").
//!
//! - `CCCreature::IsWithinCombatApproachRange` (0x006A8380) decides, for the drive (0x007A8EF9, with the point a tenth
//!   of a metre ahead along its facing and the facing checked) and for a move's walk (0x007A9430, with the move's
//!   point), whether the creature takes its attack target as its move target (`MovementController::SetMoveTarget`
//!   0x007A3400, +0xF8) or clears it (`ClearMoveTarget` 0x00742D30): [`within_approach_range`].
//! - With a move target the controller steps along its desired direction and turns to the target (`StepPosition`
//!   0x00A63D50, `TurnTowardMovement` 0x00A63B20: `DirectionToTarget` 0x00A63770), at `Game_CbtStrFSpeed` (`GetSpeed`
//!   0x00A63120).
//! - The animation controller (0x00A6A0B0, `ComputeMoveFlags`) takes the angle between the move direction and the
//!   facing for the strafe's forward or backward flag and the weight `s`, and its side by the sign of their cross
//!   product; `UpdateStrafeWeights` (0x00A6B9B0) sets the six leaves of the combat movement tree by them: [`weights`].

mod animation;
mod target;

pub use animation::{
    STRAFE_BACK_FULL, STRAFE_BACKWARD_OVER, STRAFE_FORWARD_UNDER, STRAFE_RIGHT_ANGLE, Strafe, strafe, weights,
};
pub use target::{
    APPROACH_EXTRA, APPROACH_HYSTERESIS, DRIVE_AHEAD, MOVE_TARGET_POINT, aim_point, direction_to_target,
    walk_takes_no_move_target, within_approach_range,
};
