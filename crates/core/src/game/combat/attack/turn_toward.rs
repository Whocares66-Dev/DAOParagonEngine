//! `CSSubActionHandler::TurnToward`, `TurnToObject`, `TurnToPoint` and `AttackPendingTurn`.

use crate::game::combat::attack::COMMAND_PENDING;
use crate::game::combat::attack::FAILED;
use crate::game::combat::attack::TARGET_DESTROYED;
use crate::game::combat::attack::swing::FLAG_SWING_DISABLED;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::events::EventData;

/// The bit of `GetEffectsFlags` that fails a turn (`CSSubActionHandler::TurnToward` 0x007A51F0, `& 2`): movement disabled.
pub(crate) const FLAG_TURN_DISABLED: i32 = 2;

/// The turn's failure, -8 (the same code as the swing's, `ability::DISABLED`).
pub const TURN_DISABLED: i32 = crate::game::combat::ability::DISABLED;

/// Whether the creature's effects forbid its turn to face (`TurnToward`, asked only when the angle is over a degree).
pub fn turn_disabled(f: &mut Functions<'_>, object: u32) -> bool {
    crate::game::effects::queries::effects_flags(f.world, f.data, object) & FLAG_TURN_DISABLED != 0
}

/// The angle within which `CSSubActionHandler::TurnToward` (0x007A51F0) is done, degrees: the float 1.0 at 0x00B596AC, read at
/// 0x007A52C6, 0x007A52F5 and 0x007A53F8 (not `SetDesiredFacing`'s own start test, the cosine at 0x00B596E0).
pub const TURN_TOWARD_DONE: f32 = 1.0;

/// The squared length of the way to the turn's goal under which `CSSubActionHandler::TurnToward` (0x007A51F0) is done at
/// once: the float 1e-6 at 0x00B21168 (the compare at 0x007A521F, of the way's three components).
pub const TURN_NO_WAY_SQUARED: f32 = 1e-6;

/// What one run of `TurnToward` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnRun {
    /// 1: facing the way (within [`TURN_TOWARD_DONE`]), or a way of no length.
    Done,
    /// 0: still turning; the movement controller is given the way again (`SetDesiredFacing`, and for a turn to an object
    /// `SetMoveTarget`, so each update turns toward the object where it now is).
    Turning,
    /// -8: over the angle with the effects' bit 2 set.
    Disabled,
}

/// One run of `CSSubActionHandler::TurnToward` (0x007A51F0), every caller's (the turn to an object 39, to a point 40, to a
/// facing 42): a `way` whose squared length is under 1e-6 is done at once (0x007A522A, the float at 0x00B21168); else the angle
/// is |Wrap(ToAngle(normalize(way.x, way.y, 0)) - `facing`, -180, 180)| (0x004EE570, 0x004EDD70), `facing` the object's in the
/// game's degrees. Within [`TURN_TOWARD_DONE`] it is done, on the first run (0x007A52D3) as on a later one (0x007A53F8, where
/// the controller's move target is cleared and its turn stopped); over it, a creature whose effects' flags have bit 2 fails
/// (0x007A52F5 not taken, 0x007A5301: `TURN_DISABLED`) on every run, else it turns on, as does an angle that is not a number
/// (the jump at 0x007A52F5 taken on unordered, the effects not asked). The run's turn step itself (0x007A534E,
/// a creature not drawn) is the host's.
pub fn turn_toward_run(f: &mut Functions<'_>, object: u32, way: Vec3, facing: f32) -> TurnRun {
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
    if angle <= TURN_TOWARD_DONE {
        return TurnRun::Done;
    }
    // 0x007A52F5 (`TEST AH, 0x5; JP 0x007a5311`): the effects are asked only for an angle over the degree. An angle that is
    // not a number (unordered) is neither within it nor over it: it skips the effects and turns on (0x007A53F8 to 0x007A543F).
    if angle > TURN_TOWARD_DONE && turn_disabled(f, object) {
        return TurnRun::Disabled;
    }
    TurnRun::Turning
}

/// The point `CSSubActionHandler::TurnToObject` (sub-action 39, 0x007A69E0) turns the owner toward: the target's position when the
/// owner holds a ranged weapon, else the target's strike point as seen from the owner (`GetStrikePoint`, slot 29, 0x006A4EA0;
/// [`crate::game::combat::melee_ring::striking_point`]). None where the owner is not a live creature or the target is gone (the
/// answer -1). The ranged test is the owner's `HasRangedWeapon` (0x007A6A76 `JNZ` on its answer). `TurnToPoint` (40, 0x007A6AF0) turns
/// toward its data's point.
pub fn turn_goal(f: &Functions<'_>, owner: u32, target: u32) -> Option<Vec3> {
    let o = f.world.get(owner)?;
    if o.kind != crate::world::state::object::ObjectType::Creature || f.world.is_dead(owner) {
        return None;
    }
    let here = o.position;
    let t = f.world.get(target)?;
    if f.ranged_attack_range(owner).is_some() {
        Some(t.position)
    } else {
        Some(crate::game::combat::melee_ring::striking_point(f, target, here))
    }
}

/// The way `CSSubActionHandler::TurnToObject` (0x007A69E0) hands `TurnToward` (0x007A51F0, the call at 0x007A6AD2): from the
/// owner at `here` to its [`turn_goal`] (`SUBPS` at 0x007A6AAC), made unit by `Vector3::Normalized` (0x00451A30, the call at
/// 0x007A6AB5). So the way always has a length: a goal within 0.001 m of the owner is the way +x (`Normalized`'s answer for a
/// vector of no length), which is turned toward, not done at once as `TurnToward`'s own test (0x007A521F) would leave it.
pub fn turn_to_object_way(goal: Vec3, here: Vec3) -> Vec3 {
    (goal - here).normalized()
}

/// The way `CSSubActionHandler::TurnToPoint` (sub-action 40, 0x007A6AF0) hands `TurnToward` (0x007A51F0, the call at
/// 0x007A6B79): from the owner at `here` (its +0x120) to the sub-action's vector 0 `point` (`CDataArrays::GetVector`
/// 0x00A59F10; `SUBPS` at 0x007A6B5B), made unit by `Vector3::Normalized` (0x00451A30, the call at 0x007A6B64), as
/// [`turn_to_object_way`] makes its own. A point within 0.001 m of the owner is so the way +x, turned toward, not done at
/// once by `TurnToward`'s test of a way of no length.
pub fn turn_to_point_way(point: Vec3, here: Vec3) -> Vec3 {
    (point - here).normalized()
}

/// The clips of `AttackPendingTurn`'s turn: 179 for a target on the right, 180 on the left.
pub const PENDING_TURN_RIGHT: i32 = 0xB3;
pub const PENDING_TURN_LEFT: i32 = 0xB4;
/// Its float 1 (the float 0.25 at 0x00AFF3E8, loaded at 0x007A36B7 for `SetFloat(1, ..)`): the share of the clip the placement's yaw eases
/// over (`PlayAnimation` 0x007A4390 passes float 1 to `ApplyAnimationPlacement` 0x007A3370), not a blend.
pub const PENDING_TURN_BLEND: f32 = 0.25;

/// The turn `CSSubActionHandler::AttackPendingTurn` (sub-action 13, added by `AttackPrepare` 0x007A6150) asks for: a sub-action 37
/// playing `clip` with flag 2, the angle `facing` (the turned-to direction, `Vector::ToAngle`) and the placement's share
/// [`PENDING_TURN_BLEND`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PendingTurn {
    pub clip: i32,
    pub facing: f32,
}

/// `CSSubActionHandler::AttackPendingTurn` (0x007A3440): -3 for an owner that is not a creature; -8 where its effects' flags say it
/// cannot swing (bit 4) or turn (bit 2); -7 for a target that is gone. Then `COMMAND_PENDING` (35) runs on the owner's script
/// (ints 1 and 1, objects the owner and the target, as [`attack_pending`]'s) and the owner's command result (+0x3D4, what
/// `SetCommandResult` last left, not reset here) must be 1, else -1. Then the turn: the direction to the target's strike point,
/// its side against the owner's right (facing x up) picking the clip (right 179, left 180), and the facing the perpendicular to
/// it that `ToAngle` reads (`atan2(-x, y)`).
///
/// The turn reads the owner's place (+0x120) and orientation vector (+0x130) after the script has run (0x007A35BB, 0x007A35D1).
/// The direction (strike point - place) is `Vector3::Normalized`'s, (1, 0, 0) when it is too short (0x007A35FC); the right is
/// `Cross(+0x130, UnitZ)` of the raw vector (0x007A35DD), so an upright vector has no right. A `Dot3` of the two over 0
/// (0x007A3614 `FLDZ; FCOMP`, `TEST AH, 0x5; JP`) picks 179 and `Cross(UnitZ, d)`; zero, less or NaN picks 180 and
/// `Cross(d, UnitZ)` (0x007A363B).
pub fn attack_pending_turn(f: &mut Functions<'_>, owner: u32, target: u32) -> Result<PendingTurn, i32> {
    use crate::world::state::object::ObjectType;
    if f.world.get(owner).is_none_or(|o| o.kind != ObjectType::Creature) {
        return Err(-3);
    }
    let flags = crate::game::effects::queries::effects_flags(f.world, f.data, owner);
    if flags & (FLAG_SWING_DISABLED | FLAG_TURN_DISABLED) != 0 {
        return Err(crate::game::combat::ability::DISABLED);
    }
    if f.world.get(target).is_none() {
        return Err(TARGET_DESTROYED);
    }
    let mut e = EventData::new(COMMAND_PENDING);
    e.creator = owner;
    e.target = owner;
    e.ints = vec![crate::game::commands::ATTACK, 1];
    e.objects = vec![owner, target];
    if let Err(error) = f.run_on_object(owner, e) {
        f.log.push(format!("COMMAND_PENDING of {owner}: {error}"));
    }
    let Some((here, orientation)) = f
        .world
        .get(owner)
        .filter(|o| o.command_result == 1)
        .map(|o| (o.position, o.orientation))
    else {
        return Err(FAILED);
    };
    let aim = crate::game::combat::melee_ring::striking_point(f, target, here);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::combat::attack::tests_support::command_result;
    use crate::game::combat::attack::tests_support::pending_ran;
    use crate::game::combat::attack::tests_support::turn;
    use crate::game::combat::attack::tests_support::turn_scene;
    use crate::game::effects::EffectData;
    use crate::scripting::machine::Op;
    use crate::scripting::value::Value;
    use crate::world::state::object::ObjectType;

    fn close(turned: PendingTurn, clip: i32, facing: f32) {
        assert_eq!(turned.clip, clip, "{turned:?}");
        assert!((turned.facing - facing).abs() < 1e-3, "{turned:?}, wanted {facing}");
    }

    /// 0x007A347B: an owner that is not a creature (slot +0x10 null) answers -3 and runs no event.
    #[test]
    fn a_pending_turn_of_an_owner_not_a_creature_is_minus_three_without_an_event() {
        let (mut world, mut scripts, _, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        let area = world.get(target).unwrap().area;
        let post = world.add(ObjectType::Placeable, "post", "post", area, Vec3::ZERO);
        world.get_mut(post).unwrap().script = "owner_core".into();
        assert_eq!(turn(&mut world, &mut scripts, post, target), Err(-3));
        assert!(!pending_ran(&world, post));
        assert_eq!(turn(&mut world, &mut scripts, 9999, target), Err(-3), "no owner at all");
    }

    /// 0x007A34A1 (bit 4) and 0x007A34C6 (bit 2): an owner that may not swing or may not turn answers -8, before the target is
    /// looked up and before any event.
    #[test]
    fn a_pending_turn_of_an_owner_that_cannot_swing_or_turn_is_minus_eight_first() {
        for flags in [FLAG_SWING_DISABLED, FLAG_TURN_DISABLED] {
            let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
            world.get_mut(owner).unwrap().effects.push(EffectData {
                flags,
                ..EffectData::default()
            });
            assert_eq!(
                turn(&mut world, &mut scripts, owner, target),
                Err(crate::game::combat::ability::DISABLED)
            );
            world.destroy(target);
            assert_eq!(
                turn(&mut world, &mut scripts, owner, target),
                Err(crate::game::combat::ability::DISABLED),
                "the flags are tested before the target"
            );
            assert!(!pending_ran(&world, owner));
        }
    }

    /// 0x007A34E9: a target that is gone answers -7, and no event runs.
    #[test]
    fn a_pending_turn_at_a_target_gone_is_minus_seven_without_an_event() {
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        world.destroy(target);
        assert_eq!(turn(&mut world, &mut scripts, owner, target), Err(TARGET_DESTROYED));
        assert!(!pending_ran(&world, owner));
    }

    /// 0x007A353D-0x007A3590: COMMAND_PENDING (35) runs on the owner's script, its creator the owner, ints 1 and 1, objects the
    /// owner and the target.
    #[test]
    fn a_pending_turn_runs_command_pending_with_ints_one_one_and_owner_then_target() {
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        assert!(turn(&mut world, &mut scripts, owner, target).is_ok());
        let locals = &world.get(owner).unwrap().locals;
        assert_eq!(locals.ints.get("kind"), Some(&COMMAND_PENDING));
        assert_eq!(
            (locals.ints.get("i0"), locals.ints.get("i1")),
            (Some(&crate::game::commands::ATTACK), Some(&1))
        );
        assert_eq!(
            (locals.objects.get("o0"), locals.objects.get("o1")),
            (Some(&owner), Some(&target))
        );
        assert_eq!(locals.objects.get("creator"), Some(&owner));
    }

    /// 0x007A3595: after the event the command result (+0x3D4) must be 1, else -1. The function does not reset it, so a 1 left
    /// from before and not changed by the script passes.
    #[test]
    fn a_pending_turn_fails_minus_one_unless_the_command_result_is_one_and_never_resets_it() {
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(0));
        world.get_mut(owner).unwrap().command_result = 1;
        assert_eq!(
            turn(&mut world, &mut scripts, owner, target),
            Err(FAILED),
            "the script answers 0"
        );
        assert!(pending_ran(&world, owner));
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), Vec::new());
        assert_eq!(
            turn(&mut world, &mut scripts, owner, target),
            Err(FAILED),
            "0 left, none set"
        );
        world.get_mut(owner).unwrap().command_result = 1;
        assert!(
            turn(&mut world, &mut scripts, owner, target).is_ok(),
            "1 left, none set"
        );
        assert_eq!(world.get(owner).unwrap().command_result, 1);
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(2));
        assert_eq!(
            turn(&mut world, &mut scripts, owner, target),
            Err(FAILED),
            "only 1 passes"
        );
    }

    /// 0x007A35BB, 0x007A35D1: the owner's place and orientation vector are read after the script has run, so a script that
    /// turns the owner turns the side it strikes to.
    #[test]
    fn a_pending_turn_reads_the_owner_as_its_script_left_it() {
        // SetFacing(OBJECT_SELF, 180, FALSE): the engine angle 180, facing -y, its right -x.
        let mut tail = vec![
            Op::Const(Value::Int(0)),
            Op::Const(Value::Float(180.0)),
            Op::SelfObject,
            Op::Action {
                command: crate::scripting::commands::names::SET_FACING,
                args: 3,
            },
        ];
        tail.extend(command_result(1));
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), tail);
        let turned = turn(&mut world, &mut scripts, owner, target).unwrap();
        assert_eq!(
            turned.clip, PENDING_TURN_LEFT,
            "the target is on the right of +y but the left of -y"
        );
    }

    /// 0x007A3614-0x007A3650: a target on the owner's right (Dot3 of the direction and Cross(+0x130, UnitZ) over 0) picks 179
    /// and the facing ToAngle(Cross(UnitZ, d)), here 45 degrees for a target ahead and to the right.
    #[test]
    fn a_pending_turn_at_a_target_on_the_right_plays_179_and_faces_up_cross_the_direction() {
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 2.0, 0.0), command_result(1));
        let turned = turn(&mut world, &mut scripts, owner, target).unwrap();
        close(turned, PENDING_TURN_RIGHT, 45.0);
        // Cross(UnitZ, d) is d turned a quarter counter-clockwise: (-k, k), whose ToAngle atan2(k, k) is 45.
        let k = std::f32::consts::FRAC_1_SQRT_2;
        assert_eq!(turned.facing, Vec3::Z.cross(Vec3::new(k, k, 0.0)).to_angle());
    }

    /// 0x007A363B: a target on the left (the Dot3 under 0) picks 180 and the facing ToAngle(Cross(d, UnitZ)), here -45 degrees
    /// for a target ahead and to the left.
    #[test]
    fn a_pending_turn_at_a_target_on_the_left_plays_180_and_faces_the_direction_cross_up() {
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(-2.0, 2.0, 0.0), command_result(1));
        close(
            turn(&mut world, &mut scripts, owner, target).unwrap(),
            PENDING_TURN_LEFT,
            -45.0,
        );
        // Behind and to the left: d (-k, -k), Cross(d, UnitZ) (-k, k), 45 degrees.
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(-2.0, -2.0, 0.0), command_result(1));
        close(
            turn(&mut world, &mut scripts, owner, target).unwrap(),
            PENDING_TURN_LEFT,
            45.0,
        );
    }

    /// 0x004EE570: the facing is ToAngle's atan2(-x, y) of the perpendicular in degrees, not atan2(-x, -y): a target straight to
    /// the right turns to 0 (+y), not 180; one behind and to the right, d (k, -k) and Cross(UnitZ, d) (k, k), to -45, not -135.
    #[test]
    fn a_pending_turns_facing_is_to_angle_atan2_of_minus_x_and_y() {
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        close(
            turn(&mut world, &mut scripts, owner, target).unwrap(),
            PENDING_TURN_RIGHT,
            0.0,
        );
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, -2.0, 0.0), command_result(1));
        close(
            turn(&mut world, &mut scripts, owner, target).unwrap(),
            PENDING_TURN_RIGHT,
            -45.0,
        );
    }

    /// 0x007A361F `TEST AH, 0x5; JP`: a Dot3 of exactly 0, a target straight ahead, is not over 0 and picks 180, the facing
    /// ToAngle(Cross((0, 1, 0), UnitZ)) = ToAngle((1, 0, 0)) = -90.
    #[test]
    fn a_pending_turn_at_a_target_straight_ahead_plays_180() {
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(0.0, 2.0, 0.0), command_result(1));
        close(
            turn(&mut world, &mut scripts, owner, target).unwrap(),
            PENDING_TURN_LEFT,
            -90.0,
        );
    }

    /// 0x007A35FC `Vector3::Normalized` (0x00451A30): a strike point on the owner's place gives the direction (1, 0, 0), not
    /// none, which is on the right of +y: 179, the facing ToAngle((0, 1, 0)) = 0.
    #[test]
    fn a_pending_turn_at_a_strike_point_on_the_owner_takes_the_direction_plus_x() {
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(0.0, 0.0, 0.0), command_result(1));
        close(
            turn(&mut world, &mut scripts, owner, target).unwrap(),
            PENDING_TURN_RIGHT,
            0.0,
        );
        // Facing -x, the right is (0, 1, 0) and (1, 0, 0) is straight behind: a Dot3 of 0, so 180.
        world.get_mut(owner).unwrap().orientation = Vec3::new(-1.0, 0.0, 0.0);
        world.get_mut(owner).unwrap().command_result = 1;
        assert_eq!(
            turn(&mut world, &mut scripts, owner, target).unwrap().clip,
            PENDING_TURN_LEFT
        );
    }

    /// 0x007A35DD: the right is Cross(+0x130, UnitZ) of the raw vector: an upright one has none, so the Dot3 is 0 and the clip
    /// 180 even for a target to the side; a long or tilted vector keeps its side.
    #[test]
    fn a_pending_turn_of_an_owner_with_an_upright_orientation_plays_180() {
        let (mut world, mut scripts, owner, target) = turn_scene(Vec3::new(2.0, 2.0, 0.0), command_result(1));
        world.get_mut(owner).unwrap().orientation = Vec3::new(0.0, 0.0, 1.0);
        // d (k, k) on the right of +y, but no right: Cross(d, UnitZ) (k, -k), ToAngle -135.
        close(
            turn(&mut world, &mut scripts, owner, target).unwrap(),
            PENDING_TURN_LEFT,
            -135.0,
        );
        world.get_mut(owner).unwrap().orientation = Vec3::new(0.0, 3.0, 0.5);
        assert_eq!(
            turn(&mut world, &mut scripts, owner, target).unwrap().clip,
            PENDING_TURN_RIGHT
        );
    }

    /// 0x007A35C9 (the target's slot 0x74, its strike point): a placeable is struck at its crust hook 1, not its place, so a
    /// door placed on the right whose hook is on the left is turned to on the left.
    #[test]
    fn a_pending_turn_aims_at_the_targets_strike_point_not_its_place() {
        let (mut world, mut scripts, owner, _) = turn_scene(Vec3::new(2.0, 0.0, 0.0), command_result(1));
        let area = world.get(owner).unwrap().area;
        let door = world.add(ObjectType::Placeable, "door", "door", area, Vec3::new(2.0, 0.0, 0.0));
        world.get_mut(door).unwrap().creature.crust_nodes = vec![(1, Vec3::new(-2.0, 2.0, 0.0))];
        close(
            turn(&mut world, &mut scripts, owner, door).unwrap(),
            PENDING_TURN_LEFT,
            -45.0,
        );
    }

    /// 0x007A36B7: the turn's sub-action 37 takes float 1 from the float 0.25 at 0x00AFF3E8; its int 0 is the clip, 0xB3 for the
    /// right and 0xB4 for the left (0x007A3629, 0x007A363B).
    #[test]
    fn a_pending_turns_sub_action_rows_and_share_are_the_exes() {
        assert_eq!(PENDING_TURN_BLEND, 0.25);
        assert_eq!((PENDING_TURN_RIGHT, PENDING_TURN_LEFT), (179, 180));
    }
}

/// The attack command's contracts: how `Commands::AttackStart` (0x00742FD0) chooses the approach and its range
/// (`CCCreature::HasRangedWeapon` 0x006A2AD0), a creature's personal space (`CCCreature::PersonalSpace` 0x006A21A0), the turn to
/// face (`CSSubActionHandler::TurnToward` 0x007A51F0), the swing's every-run tests (`CSSubActionHandler::Swing` 0x007A87C0) and
/// the melee ring's claim (`CCCreature::MeleeRingSpot` 0x006A8EE0).
#[cfg(test)]
mod combat_tests {
    use crate::game::combat::attack::tests_support::PLAIN;
    use crate::game::combat::attack::tests_support::Tables;
    use crate::game::combat::attack::tests_support::armed;
    use crate::game::combat::attack::turn_toward::TURN_DISABLED;
    use crate::game::combat::attack::turn_toward::TurnRun;
    use crate::game::combat::attack::turn_toward::turn_toward_run;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::test_support::set_health;
    use crate::test_support::world;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// `CSSubActionHandler::TurnToward` (0x007A51F0), each run: a way of no length is done (0x007A522A); within 1.0 degree (the
    /// float at 0x00B596AC; 0x007A52C6 at the first run, 0x007A52D3, and 0x007A53F8 later) done; over it the effects' bit 2 fails
    /// -8 (0x007A52F5, 0x007A5301) on every run, else it turns on. The way is the caller's each run (0x007A5345, `SetDesiredFacing`
    /// and `SetMoveTarget` again), so a target that moves is followed. Its first-run flag (0x007A52C0) changes no answer; the
    /// object that is no creature (0x007A531C, 0x007A543D) and the step of one not drawn (0x007A534E) are the host's.
    #[test]
    fn turn_toward_is_done_within_a_degree_and_fails_disabled_over_it() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, None);
        let held = armed(&mut w, area, 4, None);
        let disabled = Tables { flags: 2 };
        let run = |w: &mut World, c: u32, facing: f32, way: Vec3| {
            let mut f = Functions::new(w);
            f.data = Some(&disabled);
            turn_toward_run(&mut f, c, way, facing)
        };
        let ahead = Vec3::new(0.0, 1.0, 0.0);
        assert_eq!(run(&mut w, me, -1.0, ahead), TurnRun::Done);
        assert_eq!(run(&mut w, me, -1.5, ahead), TurnRun::Turning);
        assert_eq!(run(&mut w, me, 90.0, Vec3::ZERO), TurnRun::Done);
        assert_eq!(run(&mut w, held, -0.5, ahead), TurnRun::Done);
        assert_eq!(run(&mut w, held, -1.5, ahead), TurnRun::Disabled);
        // The target moved round to the left: the same facing is now off by 90 degrees.
        assert_eq!(run(&mut w, me, 0.0, Vec3::new(-1.0, 0.0, 0.0)), TurnRun::Turning);
        assert_eq!(TURN_DISABLED, -8);
    }

    /// `turn_goal` of `owner` toward `target` over the plain tables.
    fn goal_of(w: &mut World, owner: u32, target: u32) -> Option<Vec3> {
        let mut f = Functions::new(w);
        f.data = Some(&PLAIN);
        crate::game::combat::attack::turn_toward::turn_goal(&f, owner, target)
    }

    /// A placeable at (5, 6, 7) whose crust hook 1 is at (1, 2, 3): its strike point is not its place.
    fn hooked(w: &mut World, area: u32) -> u32 {
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(5.0, 6.0, 7.0));
        w.get_mut(p).unwrap().creature.crust_nodes = vec![(1, Vec3::new(1.0, 2.0, 3.0))];
        p
    }

    /// `CSSubActionHandler::TurnToObject` (0x007A69E0): an owner that is no creature (slot +0x10 null, 0x007A6A01) has no goal,
    /// the -1 at 0x007A6AE0.
    #[test]
    fn turn_to_object_0x007a69e0_an_owner_not_a_creature_has_no_goal() {
        let (mut w, area) = world();
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        let target = armed(&mut w, area, 1, None);
        assert_eq!(goal_of(&mut w, chest, target), None);
    }

    /// 0x007A6A16 (`CMP EAX, 0x1; JZ 0x007a6ae0`): a dead owner has no goal (-1).
    #[test]
    fn turn_to_object_0x007a69e0_a_dead_owner_has_no_goal() {
        let (mut w, area) = world();
        let owner = armed(&mut w, area, 1, Some(10));
        let target = hooked(&mut w, area);
        set_health(&mut w, owner, 0.0);
        assert_eq!(goal_of(&mut w, owner, target), None);
    }

    /// 0x007A6A44 (`TEST EDI, EDI; JZ 0x007a6ae0`): a target that is no object has no goal (-1).
    #[test]
    fn turn_to_object_0x007a69e0_a_target_gone_has_no_goal() {
        let (mut w, area) = world();
        let owner = armed(&mut w, area, 1, Some(10));
        assert_eq!(goal_of(&mut w, owner, OBJECT_INVALID), None);
    }

    /// 0x007A6A76 `JNZ 0x007a6a97`: an owner with a ranged weapon (a bow, or a staff) turns toward the target's position
    /// (+0x120, 0x007A6A4A), not its strike point.
    #[test]
    fn turn_to_object_0x007a69e0_a_ranged_owner_turns_to_the_targets_position() {
        let (mut w, area) = world();
        let bow = armed(&mut w, area, 1, Some(10));
        let staff = armed(&mut w, area, 1, Some(12));
        let target = hooked(&mut w, area);
        assert_eq!(goal_of(&mut w, bow, target), Some(Vec3::new(5.0, 6.0, 7.0)));
        assert_eq!(goal_of(&mut w, staff, target), Some(Vec3::new(5.0, 6.0, 7.0)));
    }

    /// 0x007A6A78..0x007A6A8B: an owner with no ranged weapon (a sword, an empty hand, a bow held by a beast, which
    /// `HasRangedWeapon` does not count) turns toward the target's strike point (slot +0x74): the placeable's crust hook.
    #[test]
    fn turn_to_object_0x007a69e0_a_melee_owner_turns_to_the_strike_point() {
        let (mut w, area) = world();
        let sword = armed(&mut w, area, 1, Some(13));
        let empty = armed(&mut w, area, 1, None);
        let beast = armed(&mut w, area, 2, Some(10));
        let target = hooked(&mut w, area);
        for owner in [sword, empty, beast] {
            assert_eq!(
                goal_of(&mut w, owner, target),
                Some(Vec3::new(1.0, 2.0, 3.0)),
                "{owner}"
            );
        }
    }

    /// 0x007A6AAC `SUBPS` then 0x007A6AB5 `Vector3::Normalized`: the way handed to `TurnToward` is the goal less the owner's
    /// place, made unit, its z kept.
    #[test]
    fn turn_to_object_0x007a69e0_the_way_is_the_unit_way_from_the_owner() {
        let way = crate::game::combat::attack::turn_toward::turn_to_object_way(
            Vec3::new(4.0, 6.0, 1.0),
            Vec3::new(1.0, 2.0, 1.0),
        );
        assert!((way - Vec3::new(0.6, 0.8, 0.0)).length() < 1e-6, "{way:?}");
        let up = crate::game::combat::attack::turn_toward::turn_to_object_way(
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(1.0, 2.0, 1.0),
        );
        assert!((up - Vec3::new(0.0, 0.0, 1.0)).length() < 1e-6, "{up:?}");
    }

    /// `Vector3::Normalized` (0x00451A30) answers +x for a way of squared length 1e-6 or less, so a goal on the owner (or within
    /// 0.001 m of it) is the way +x and `TurnToward` turns toward it: not done at once, as its 1e-6 test (0x007A521F) leaves a
    /// way of no length.
    #[test]
    fn turn_to_object_0x007a69e0_a_goal_on_the_owner_turns_toward_plus_x() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, None);
        let here = Vec3::new(2.0, 3.0, 0.0);
        assert_eq!(
            crate::game::combat::attack::turn_toward::turn_to_object_way(here, here),
            Vec3::X
        );
        assert_eq!(
            crate::game::combat::attack::turn_toward::turn_to_object_way(here + Vec3::new(0.0, 0.0005, 0.0), here),
            Vec3::X
        );
        let mut f = Functions::new(&mut w);
        f.data = Some(&PLAIN);
        let way = crate::game::combat::attack::turn_toward::turn_to_object_way(here, here);
        // Facing +y: +x is a quarter turn off.
        assert_eq!(turn_toward_run(&mut f, me, way, Vec3::Y.to_angle()), TurnRun::Turning);
        assert_eq!(turn_toward_run(&mut f, me, way, Vec3::X.to_angle()), TurnRun::Done);
        assert_eq!(
            turn_toward_run(&mut f, me, here - here, Vec3::Y.to_angle()),
            TurnRun::Done
        );
    }

    /// 0x007A6AD2: the answer is `TurnToward`'s over the unit way to the goal: 1 facing it within a degree, 0 turning, -8
    /// over a degree with the effects' bit 2.
    #[test]
    fn turn_to_object_0x007a69e0_answers_what_turn_toward_answers() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, None);
        let held = armed(&mut w, area, 4, None);
        // A placeable with no crust node: its strike point is its place.
        let target = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(0.0, 5.0, 0.0));
        let disabled = Tables { flags: 2 };
        let mut f = Functions::new(&mut w);
        f.data = Some(&disabled);
        let goal = crate::game::combat::attack::turn_toward::turn_goal(&f, me, target).unwrap();
        let way = crate::game::combat::attack::turn_toward::turn_to_object_way(goal, Vec3::ZERO);
        assert_eq!(turn_toward_run(&mut f, me, way, Vec3::Y.to_angle()), TurnRun::Done);
        assert_eq!(turn_toward_run(&mut f, me, way, Vec3::X.to_angle()), TurnRun::Turning);
        assert_eq!(
            turn_toward_run(&mut f, held, way, Vec3::X.to_angle()),
            TurnRun::Disabled
        );
    }

    /// `TurnToPoint` (0x007A6AF0): the way handed to `TurnToward` is vector 0 less the owner's place (`SUBPS` at 0x007A6B5B),
    /// made unit by `Vector3::Normalized` (0x007A6B64) with its z kept, so a point above the owner shortens its level part.
    #[test]
    fn turn_to_point_0x007a6af0_the_way_is_the_unit_way_from_the_owner() {
        let way = crate::game::combat::attack::turn_toward::turn_to_point_way(
            Vec3::new(4.0, 6.0, 1.0),
            Vec3::new(1.0, 2.0, 1.0),
        );
        assert!((way - Vec3::new(0.6, 0.8, 0.0)).length() < 1e-6, "{way:?}");
        let far = crate::game::combat::attack::turn_toward::turn_to_point_way(
            Vec3::new(31.0, 42.0, 1.0),
            Vec3::new(1.0, 2.0, 1.0),
        );
        assert!((far - Vec3::new(0.6, 0.8, 0.0)).length() < 1e-6, "{far:?}");
        let slant = crate::game::combat::attack::turn_toward::turn_to_point_way(
            Vec3::new(4.0, 2.0, 5.0),
            Vec3::new(1.0, 2.0, 1.0),
        );
        assert!((slant - Vec3::new(0.6, 0.0, 0.8)).length() < 1e-6, "{slant:?}");
    }

    /// `TurnToPoint` (0x007A6AF0): a point on the owner, or within 0.001 m of it, is the way +x (`Normalized`'s answer for a
    /// squared length of 1e-6 or less), and `TurnToward` turns toward it rather than being done at once as it is for a way
    /// of no length (0x007A521F).
    #[test]
    fn turn_to_point_0x007a6af0_a_point_on_the_owner_turns_toward_plus_x() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, None);
        let here = Vec3::new(2.0, 3.0, 0.0);
        assert_eq!(
            crate::game::combat::attack::turn_toward::turn_to_point_way(here, here),
            Vec3::X
        );
        assert_eq!(
            crate::game::combat::attack::turn_toward::turn_to_point_way(here + Vec3::new(0.0005, 0.0, 0.0005), here),
            Vec3::X
        );
        let mut f = Functions::new(&mut w);
        f.data = Some(&PLAIN);
        let way = crate::game::combat::attack::turn_toward::turn_to_point_way(here, here);
        assert_eq!(turn_toward_run(&mut f, me, way, Vec3::Y.to_angle()), TurnRun::Turning);
        assert_eq!(turn_toward_run(&mut f, me, way, Vec3::X.to_angle()), TurnRun::Done);
    }

    /// `TurnToPoint` (0x007A6AF0) answers what `TurnToward` (the call at 0x007A6B79) answers over the unit way to its point:
    /// done facing it within a degree, turning over one, -8 over one with the effects' bit 2.
    #[test]
    fn turn_to_point_0x007a6af0_answers_what_turn_toward_answers() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, None);
        let held = armed(&mut w, area, 4, None);
        let disabled = Tables { flags: 2 };
        let mut f = Functions::new(&mut w);
        f.data = Some(&disabled);
        let way = crate::game::combat::attack::turn_toward::turn_to_point_way(Vec3::new(0.0, 5.0, 0.0), Vec3::ZERO);
        assert_eq!(turn_toward_run(&mut f, me, way, Vec3::Y.to_angle()), TurnRun::Done);
        assert_eq!(turn_toward_run(&mut f, me, way, Vec3::X.to_angle()), TurnRun::Turning);
        assert_eq!(
            turn_toward_run(&mut f, held, way, Vec3::X.to_angle()),
            TurnRun::Disabled
        );
    }
}
