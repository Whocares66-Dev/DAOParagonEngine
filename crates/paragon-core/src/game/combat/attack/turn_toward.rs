//! `CSSubActionHandler::TurnToward`, `TurnToObject`, `TurnToPoint` and `AttackPendingTurn`.

use crate::game::Game;
use crate::game::combat::attack::FAILED;
use crate::game::combat::attack::TARGET_DESTROYED;
use crate::game::combat::attack::swing::FLAG_SWING_DISABLED;
use crate::game::combat::melee_ring;
use crate::game::effects::queries;
use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;

/// The bit of `GetEffectsFlags` that fails a turn (`CSSubActionHandler::TurnToward` 0x007A51F0, `& 2`): movement
/// disabled.
pub(crate) const FLAG_TURN_DISABLED: i32 = 2;

/// The turn's failure, -8 (the same code as the swing's, `ability::DISABLED`).
pub const TURN_DISABLED: i32 = crate::game::combat::ability::DISABLED;

/// Whether the creature's effects forbid its turn to face (`TurnToward`, asked only when the angle is over a degree).
fn turn_disabled(world: &World, tables: &dyn Data, object: u32) -> bool {
    queries::effects_flags(world, tables, object) & FLAG_TURN_DISABLED != 0
}

/// The angle within which `CSSubActionHandler::TurnToward` (0x007A51F0) is done, degrees: the float 1.0 at 0x00B596AC,
/// read at 0x007A52C6, 0x007A52F5 and 0x007A53F8 (not `SetDesiredFacing`'s own start test, the cosine at 0x00B596E0).
pub const TURN_TOWARD_DONE: f32 = 1.0;

/// The squared length of the way to the turn's goal under which `CSSubActionHandler::TurnToward` (0x007A51F0) is done
/// at once: the float 1e-6 at 0x00B21168 (the compare at 0x007A521F, of the way's three components).
pub const TURN_NO_WAY_SQUARED: f32 = 1e-6;

/// What one run of `TurnToward` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnRun {
    /// 1: facing the way (within [`TURN_TOWARD_DONE`]), or a way of no length.
    Done,
    /// 0: still turning; the movement controller is given the way again (`SetDesiredFacing`, and for a turn to an
    /// object `SetMoveTarget`, so each update turns toward the object where it now is).
    Turning,
    /// -8: over the angle with the effects' bit 2 set.
    Disabled,
}

/// `CSSubActionHandler::TurnToward` (0x007A51F0) for all turns (to an object 39, to a point 40,
/// to a facing 42): a `way` whose squared length is under 1e-6 is done at once (0x007A522A, the float at 0x00B21168);
/// else the angle is |Wrap(ToAngle(normalize(way.x, way.y, 0)) - `facing`, -180, 180)| (0x004EE570, 0x004EDD70),
/// `facing` the object's in the game's degrees. Within [`TURN_TOWARD_DONE`] it is done, on the first run (0x007A52D3)
/// as on a later one (0x007A53F8, where the controller's move target is cleared and its turn stopped); over it, a
/// creature whose effects' flags have bit 2 fails (0x007A52F5 not taken, 0x007A5301: `TURN_DISABLED`) on every run,
/// else it turns on, as does an angle that is not a number (the jump at 0x007A52F5 taken on unordered, the effects not
/// asked). The run's turn step itself (0x007A534E, a creature not drawn) is the host's.
pub(crate) fn turn_toward(
    world: &World,
    tables: &dyn Data,
    object: u32,
    way: Vec3,
    facing: f32,
    begun: &mut bool,
    step: impl FnOnce(bool, bool),
) -> TurnRun {
    // 0x007A521F `FCOMP float [0x00b21168]`: the squared length below it.
    if way.length_squared() < TURN_NO_WAY_SQUARED {
        return TurnRun::Done;
    }
    let desired = Vec3::new(way.x, way.y, 0.0).normalized().to_angle();
    // `TurnToward` 0x007A51F0: `Angle::Wrap` (0x004EDD70) of the difference to -180 and 180, made absolute.
    let angle = crate::math::angle::wrap_degrees(
        desired - facing,
        -crate::math::angle::HALF_TURN,
        crate::math::angle::HALF_TURN,
    )
    .abs();
    let done = angle <= TURN_TOWARD_DONE;
    if done && !*begun {
        return TurnRun::Done;
    }
    // 0x007A52F5 (`TEST AH, 0x5; JP 0x007a5311`): the effects are asked only for an angle over the degree. An angle
    // that is not a number (unordered) is neither within it nor over it: it skips the effects and turns on (0x007A53F8
    // to 0x007A543F).
    if angle > TURN_TOWARD_DONE && turn_disabled(world, tables, object) {
        return TurnRun::Disabled;
    }
    // Even a completed turn takes its last step if it had started (0x007A53F8).
    *begun = true;
    step(crate::world::objects::scene::controller_drawn(world, object), done);
    if done { TurnRun::Done } else { TurnRun::Turning }
}

/// First-run status for the command and attack contract tests.
#[cfg(test)]
pub(crate) fn turn_toward_run(world: &World, tables: &dyn Data, object: u32, way: Vec3, facing: f32) -> TurnRun {
    turn_toward(world, tables, object, way, facing, &mut false, |_, _| {})
}

/// The point `CSSubActionHandler::TurnToObject` (sub-action 39, 0x007A69E0) turns the owner toward: the target's
/// position when the owner holds a ranged weapon, else the target's strike point as seen from the owner
/// (`GetStrikePoint`, slot 29, 0x006A4EA0; [`crate::game::combat::melee_ring::striking_point`]). None where the owner
/// is not a live creature or the target is gone (the answer -1). The ranged test is the owner's `HasRangedWeapon`
/// (0x007A6A76 `JNZ` on its answer). `TurnToPoint` (40, 0x007A6AF0) turns toward its data's point.
pub fn turn_goal(game: &mut Game<'_>, owner: u32, target: u32) -> Option<Vec3> {
    let o = game.world.get(owner)?;
    let place = game.world.place(owner)?;
    if o.kind != crate::world::state::object::ObjectType::Creature || game.world.is_dead(owner) {
        return None;
    }
    let here = place.position;
    let there = game.world.place(target)?.position;
    if crate::game::items::equipment::ranged_attack_range(game.world, game.tables, owner).is_some() {
        Some(there)
    } else {
        Some(melee_ring::striking_point(game.world, target, here))
    }
}

/// The way `CSSubActionHandler::TurnToObject` (0x007A69E0) hands `TurnToward` (0x007A51F0, the call at 0x007A6AD2):
/// from the owner at `here` to its [`turn_goal`] (`SUBPS` at 0x007A6AAC), made unit by `Vector3::Normalized`
/// (0x00451A30, the call at 0x007A6AB5). So the way always has a length: a goal within 0.001 m of the owner is the way
/// +x (`Normalized`'s answer for a vector of no length), which is turned toward, not done at once as `TurnToward`'s own
/// test (0x007A521F) would leave it.
pub fn turn_to_object_way(goal: Vec3, here: Vec3) -> Vec3 {
    (goal - here).normalized()
}

/// The way `CSSubActionHandler::TurnToPoint` (sub-action 40, 0x007A6AF0) hands `TurnToward` (0x007A51F0, the call at
/// 0x007A6B79): from the owner at `here` (its +0x120) to the sub-action's vector 0 `point` (`CDataArrays::GetVector`
/// 0x00A59F10; `SUBPS` at 0x007A6B5B), made unit by `Vector3::Normalized` (0x00451A30, the call at 0x007A6B64), as
/// [`turn_to_object_way`] makes its own. A point within 0.001 m of the owner is so the way +x, turned toward, not done
/// at once by `TurnToward`'s test of a way of no length.
pub fn turn_to_point_way(point: Vec3, here: Vec3) -> Vec3 {
    (point - here).normalized()
}

/// The clips of `AttackPendingTurn`'s turn: 179 for a target on the right, 180 on the left.
pub const PENDING_TURN_RIGHT: i32 = 0xB3;
pub const PENDING_TURN_LEFT: i32 = 0xB4;
/// Its float 1 (the float 0.25 at 0x00AFF3E8, loaded at 0x007A36B7 for `SetFloat(1, ..)`): the share of the clip the
/// placement's yaw eases over (`PlayAnimation` 0x007A4390 passes float 1 to `ApplyAnimationPlacement` 0x007A3370), not
/// a blend.
pub const PENDING_TURN_BLEND: f32 = 0.25;

/// The turn `CSSubActionHandler::AttackPendingTurn` (sub-action 13, added by `AttackPrepare` 0x007A6150) asks for: a
/// sub-action 37 playing `clip` with flag 2, the angle `facing` (the turned-to direction, `Vector::ToAngle`) and the
/// placement's share [`PENDING_TURN_BLEND`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PendingTurn {
    pub clip: i32,
    pub facing: f32,
}

/// `CSSubActionHandler::AttackPendingTurn` (0x007A3440): -3 for an owner that is not a creature; -8 where its effects'
/// flags say it cannot swing (bit 4) or turn (bit 2); -7 for a target that is gone. Then `COMMAND_PENDING` (35) runs on
/// the owner's script (ints 1 and 1, objects the owner and the target, as
/// [`attack_pending`](crate::game::combat::attack::swing::attack_pending)'s) and the owner's command result (+0x3D4,
/// what `SetCommandResult` last left, not reset here) must be 1, else -1. Then the turn: the direction to the target's
/// strike point, its side against the owner's right (facing x up) picking the clip (right 179, left 180), and the
/// facing the perpendicular to it that `ToAngle` reads (`atan2(-x, y)`).
///
/// The turn reads the owner's place (+0x120) and orientation vector (+0x130) after the script has run (0x007A35BB,
/// 0x007A35D1). The direction (strike point - place) is `Vector3::Normalized`'s, (1, 0, 0) when it is too short
/// (0x007A35FC); the right is `Cross(+0x130, UnitZ)` of the raw vector (0x007A35DD), so an upright vector has no right.
/// A `Dot3` of the two over 0 (0x007A3614 `FLDZ; FCOMP`, `TEST AH, 0x5; JP`) picks 179 and `Cross(UnitZ, d)`; zero,
/// less or NaN picks 180 and `Cross(d, UnitZ)` (0x007A363B).
pub fn attack_pending_turn(game: &mut Game<'_>, owner: u32, target: u32) -> Result<PendingTurn, i32> {
    if !crate::game::combat::is_creature(game.world, owner) {
        return Err(crate::game::commands::INVALID_DATA);
    }
    let flags = queries::effects_flags(game.world, game.tables, owner);
    if flags & (FLAG_SWING_DISABLED | FLAG_TURN_DISABLED) != 0 {
        return Err(crate::game::combat::ability::DISABLED);
    }
    if game.world.get(target).is_none() {
        return Err(TARGET_DESTROYED);
    }
    let e = crate::scripting::event_types::command_pending::attack(owner, target);
    crate::game::combat::run_object_event(game, owner, e, format_args!("COMMAND_PENDING of {owner}"));
    let Some((here, orientation)) = game
        .world
        .orders(owner)
        .filter(|q| q.command_result == 1)
        .and(game.world.get(owner))
        .and(game.world.place(owner))
        .map(|o| (o.position, o.orientation))
    else {
        return Err(FAILED);
    };
    let aim = melee_ring::striking_point(game.world, target, here);
    let d = (aim - here).normalized();
    let right = orientation.cross(Vec3::Z);
    let (clip, out) = if d.dot(right) > 0.0 {
        (PENDING_TURN_RIGHT, Vec3::Z.cross(d))
    } else {
        (PENDING_TURN_LEFT, d.cross(Vec3::Z))
    };
    Ok(PendingTurn {
        clip,
        facing: out.to_angle(),
    })
}
