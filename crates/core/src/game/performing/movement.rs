//! Locomotion transition rows and walk-or-run decisions.

use crate::game::commands::{
    ATTACK, CommandData, FLAG_RUN, MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS, START_CONVERSATION, USE_ABILITY,
    USE_OBJECT,
};
use crate::math::Vec3;

/// The movement tree's transition clips (movement.anb's Transition node; lib-agent-2, animmove and
/// anim2-move): the stops of a run, `runpausefl` (anim_base 74) and `runpausefr` (75), which play in
/// place as the creature comes to rest, on the foot that is down; the starts of a run, `pauserunf` (84,
/// 0.2 s) and the turned ones, 91 and 87 (right 90, 180) and 92 and 88 (left); and the standing turns,
/// `turnr90` (59) and `turnl90` (61); and `shuffle` (97), the stop a start clip names before its run's foot. The
/// movement controller plays them (movement/walk.rs, movement/transition.rs).
pub const TRANSITIONS: [i32; 10] = [74, 75, 84, 87, 88, 91, 92, 59, 61, 97];

/// #34, #277: flag 1 (run) of the sub-action a command walks by, as each command's start sets it (read 2026-10-25):
/// - a move to a location (sub-action 14 on a copy of the command's data), to an object (0x00746F00, sub-action 4 or 15
///   on a copy) and to several places (sub-action 52 on a copy, 0x007457C0): the command's flag 1, the script's bRun
///   (CommandMoveToLocation's int 0 holds it too, Paragon's own), the follow's always 1 (DAOLib dev/PARTY.md:344);
/// - an attack (`Commands::AttackStep` 0x00742FD0): 1 for the melee approach (sub-action 4); the ranged one (15) sets
///   none, which the attack's approach gives itself, so this is the melee's;
/// - an ability (0x00743F50): 1 for each approach, 4, 14 and 15;
/// - a use (`Commands::UseObjectStart` 0x00745920, sub-action 4) and a conversation (0x007452A0, sub-action 15 or 14):
///   1;
/// - an interaction's reposition (0x00743690, sub-action 15 or 14) sets none, and nothing else walks.
pub fn run_flag(command: &CommandData) -> bool {
    match command.kind {
        MOVE_TO_LOCATION => command.flag(FLAG_RUN) || command.ints.first().is_some_and(|r| *r != 0),
        MOVE_TO_OBJECT | MOVE_TO_POINTS => command.flag(FLAG_RUN),
        ATTACK | USE_ABILITY | USE_OBJECT | START_CONVERSATION => true,
        _ => false,
    }
}

/// The limit the walk's start gives `IsLongPath` (0x00A62E00), in metres.
pub(super) const LONG_PATH_LIMIT: f32 = 2.0;

/// #277: whether a walk runs, as the move update decides it when it starts the walk on a new path
/// (`CSSubActionHandler::MoveUpdate` 0x007A9130, at 0x007A9370..0x007A93D0): `SetMoving(run)` (0x00A639C0: movement
/// state 2, run, else 1, walk) with run = (the sub-action's flag 1, or the creature's combat state, the first dword of
/// its combat data +0xC60, non-zero) and its byte +0xB25 clear and the path long ([`is_long_path`] with 2.0). In combat
/// the speed is the combat one whichever (`Mover::GetSpeed` 0x00A63120 takes Game_CbtSpeed for states 1 and 2 once the
/// combat trees are on, 0x00A631D0 from 0x006A7F30), which the stance's walk and run both are here. `start` and `goal`
/// are the walk's ends the path holds (`MovementPath::SetStart`, `SetGoal`). Byte +0xB25 is the controller's +0xF5,
/// written only by its constructor, so it never blocks a run (DAOLib dc0d73b).
pub fn runs<P: Copy + Into<Vec3>>(flag: bool, fighting: bool, start: Vec3, goal: Vec3, path: &[P]) -> bool {
    (flag || fighting) && is_long_path(start, goal, path, LONG_PATH_LIMIT)
}

/// `MovementPath::IsLongPath` (0x00A62E00, `limit`; the creature's MovementPath at [creature+0xA40], ID 33580; DAOLib
/// PATHFINDING.md): 5 waypoints or more is long; under 2 is not; else the path's stored start (+0x60, `SetStart`
/// 0x00A62990, the walk's own start) more than `limit` from its stored goal (+0x30, `SetGoal` 0x00A629C0) on the ground
/// (`MOVAPS` of +0x60 and +0x30 at 0x00A62E50, not the first and last waypoints), or the squares of the waypoint legs'
/// ground lengths summed past limit squared (sic: the squares summed, 0x00A62EA8..0x00A62F16), each leg added and
/// tested in turn.
pub(super) fn is_long_path<P: Copy + Into<Vec3>>(start: Vec3, goal: Vec3, path: &[P], limit: f32) -> bool {
    let n = path.len();
    if n >= 5 {
        return true;
    }
    if n < 2 {
        return false;
    }
    let flat = |a: Vec3, b: Vec3| {
        let (dx, dy) = (a.x - b.x, a.y - b.y);
        dx * dx + dy * dy
    };
    let limit = limit * limit;
    if flat(start, goal) > limit {
        return true;
    }
    let mut sum = 0.0;
    for leg in path.windows(2) {
        sum += flat(leg[0].into(), leg[1].into());
        if sum > limit {
            return true;
        }
    }
    false
}
