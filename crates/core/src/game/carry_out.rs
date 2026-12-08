//! A creature's current command carried out: the command step itself ([`step_commands`], `CCObject::StepCommands`
//! 0x0073D320) over the list of its sub-actions ([`SubActionList`]), the body's fields its commands share
//! ([`Carrying`]) and the walks' state and path search ([`Walk`]), and the rules it applies: the starts of the commands
//! that walk (a conversation, a use, a move to an object, a jump, a turn, a move through points), the events a
//! conversation and a use send, a wait's end, and the sub-actions a save keeps of a command under way and what a load
//! makes of them. What the step asks of the creature's body (its clips, its root motion, its drawn place) and of the
//! level is its [`CommandHost`]'s, which the app answers with Bevy's players and the install.

mod carrying;
mod fly;
mod step;
pub(crate) mod sub_actions;
mod talk;
mod use_object;
mod walk;

#[cfg(test)]
pub(crate) mod tests;

pub use carrying::Carrying;
pub(crate) use fly::fly_at;
#[cfg(test)]
pub(crate) use fly::{
    FLY_CLIP, FLY_DEFAULT_EVENT_FRACTION, FLY_MAX_DISTANCE, FLY_MEDIUM_TURN_DEGREES, FLY_SMALL_TURN_DEGREES,
    FLY_TURN_CLIP, FLY_TURN_MAX_DISTANCE,
};
pub use fly::{Fly, FlyClip, fly};
pub use step::approach_ranged::ApproachRanged;
pub use step::deathblow::DeathblowFigures;
pub use step::move_to_location::MoveToLocation;
pub use step::move_to_points::PointsWalk;
pub use step::play_animation::{PlayAddedBy, PlayAnimationStep};
pub use step::turn::{Toward, Turning};
pub use step::use_object::ApproachMelee;
pub use step::{CommandHost, StepCx, step_commands, step_object_commands};
pub use sub_actions::{Answer, DrawOn, Entry, SubAction, SubActionList, queue_temporary_trees_removal};
pub use talk::TalkApproach;
#[cfg(test)]
pub(crate) use talk::{EVENT_TYPE_DIALOGUE, TALK_REACH};
pub(crate) use talk::{speak_to, talk_approach, talk_waits};
#[cfg(test)]
pub(crate) use use_object::USE_INVALID_DATA;
pub(crate) use use_object::use_check;
pub use use_object::use_object;
pub use walk::{Growing, Search, Searching, Walk};

use crate::game::combat::melee_ring;
use crate::game::commands::{
    CommandData, JUMP_TO_LOCATION, MOVE_TO_LOCATION, MOVE_TO_OBJECT, SUBACTION_MOVE_POINTS, SUCCESSFUL,
};
use crate::math::{Vec2, Vec3};

/// The status of a move or a jump with no target to go to: CommandMoveToObject's start (0x00746F00) with an id that
/// names no object adds no sub-action, and a command with none ends in success (DAOLib
/// dev/script_commands/commands.md); the others fail.
pub(crate) fn no_target_status(kind: i32) -> i32 {
    if kind == MOVE_TO_OBJECT {
        SUCCESSFUL
    } else {
        crate::game::combat::attack::FAILED
    }
}

/// Whether a move to an object that is no placeable searches for its way at its start: unless the creature is in range
/// already or flees (0x007A5450's straight walk: the goal's RequestPath answers 1 at once). Its approach (sub-action
/// 15, `MoveToObjectStart` 0x00746F00; a placeable's is sub-action 4, the use spot's walk) runs the move update
/// 0x007A9130 from its first run (0x007AA200).
pub(crate) fn approach_searches(flees: bool, here: Vec2, there: Vec2, range: f32, least: f32) -> bool {
    !flees && !melee_ring::within_band(here, there, range, least)
}

/// A jump's reach, GetSafeLocation's largest radius: `CSSubActionHandler::JumpToLocation` 0x007A4100's 20 m (the float
/// at 0xAE72FC), JumpToObject's 5 m (0xAE7308, pushed at 0x007A3F29; DAOLib dev/PATHFINDING.md, "B.
/// CommandJumpToObject").
pub(crate) fn jump_reach(kind: i32) -> f32 {
    if kind == JUMP_TO_LOCATION {
        JUMP_TO_LOCATION_REACH
    } else {
        JUMP_TO_OBJECT_REACH
    }
}

/// JumpToLocation's GetSafeLocation radius, metres: the float at 0xAE72FC (0x007A4100).
const JUMP_TO_LOCATION_REACH: f32 = 20.0;

/// JumpToObject's GetSafeLocation radius, metres: the float at 0xAE7308 (pushed at 0x007A3F29).
const JUMP_TO_OBJECT_REACH: f32 = 5.0;

/// Whether a jump's safe spot must be reachable: a jump to a location asks its command's flag 0 (0x007A4166, kept
/// 0x007A4178, pushed 0x007A4272..0x007A427D), which CommandJumpToLocation sets (0x00670010); a jump to an object asks
/// 0 (`push 0` at 0x007A3F20). DAOLib PATHFINDING.md a91beef.
pub(crate) fn jump_reachable(command: &CommandData) -> bool {
    command.kind == JUMP_TO_LOCATION && command.flag(0)
}

/// A turn to a facing: the way it turns to, CommandTurn's vector 0 (0x0066E9D0 builds (-sin a, -cos a) of the script
/// facing, [`crate::game::commands::command_turn`]), as `TurnToward` (0x007A51F0) takes it; the zero vector where the
/// command has none.
pub(crate) fn turn_to(command: &CommandData) -> Vec3 {
    command.vectors.first().copied().unwrap_or_default()
}

/// PARAGON_MOVE="tag,x,y": the tag and the place, none where the spec is not that.
pub fn parse_move(spec: &str) -> Option<(&str, f32, f32)> {
    let mut parts = spec.split(',');
    let tag = parts.next()?;
    let x = parts.next()?.trim().parse::<f32>().ok()?;
    let y = parts.next()?.trim().parse::<f32>().ok()?;
    Some((tag, x, y))
}

/// The CommandMoveToLocation PARAGON_MOVE gives the creature, for trying moves where no script asks for one.
pub(crate) fn test_move_command(area: u32, x: f32, y: f32) -> CommandData {
    CommandData {
        kind: MOVE_TO_LOCATION,
        ints: vec![0, 0],
        location: Some(crate::game::commands::Location {
            area,
            position: Vec3::new(x, y, 0.0),
            facing: 0.0,
            orientation: Some(Vec3::ZERO),
        }),
        ..CommandData::default()
    }
}

/// The types whose flag 0 `SubAction::Write` (0x00743C70) writes cleared (0x00743C9F..0x00743CB9: `iVar1 == 0xE, 0xF, 4
/// or 0x34`, then `SetFlag(0, 0)` before `WriteToSave` and the old value put back after, 0x00743D6A): a move to an
/// object (4), the animation (14, 15) and the move through places (52, [`SUBACTION_MOVE_POINTS`]) are set up again on a
/// load.
const FLAG_0_CLEARED_ON_SAVE: [u32; 4] = [0xE, 0xF, 4, SUBACTION_MOVE_POINTS];

/// A sub-action's flags as `SubAction::Write` (0x00743C70) writes them, as the save's ints: flag 0 cleared for a type
/// of [`FLAG_0_CLEARED_ON_SAVE`], the live sub-action keeping it.
pub fn saved_subaction_flags(kind: u32, flags: &[i32]) -> Vec<i32> {
    let mut bools: Vec<i32> = flags.to_vec();
    if FLAG_0_CLEARED_ON_SAVE.contains(&kind) {
        // `CDataArrays::SetFlag(0, 0)`: the array reaches flag 0 if it did not, as every setter of the arrays does.
        match bools.first_mut() {
            Some(flag) => *flag = 0,
            None => bools.push(0),
        }
    }
    bools
}
