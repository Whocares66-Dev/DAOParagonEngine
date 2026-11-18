//! The keys' drive, as the exe runs it: the command the steering queues or refreshes, and the sub-action that gives the movement
//! controller its direction each frame.
//!
//! Read in DAOrigins.exe (GOG); the address library's names (CSSubActionHandler::Drive ID 19880, Commands::DriveStart 17709):
//! - `PlayerSteering::ApplySteering` 0x007636A0 ends in `CCCreature::SteerDrive` 0x006ADCF0 (heading, facing, yaw, run), where
//!   the steering changed or the creature is not driven (the host's side: paragon's movement/steer.rs). SteerDrive flips the
//!   formation's side when the creature's facing is more than 90 degrees from the heading (`FlipFormationSide`), then either
//!   refreshes the drive already under way in place (the current command is of type 0x21 and holds a drive sub-action: its
//!   floats 0 to 2 are set, its flag 1 the run, its flag 2 "refreshed") or queues a new drive command,
//!   `CCCreature::QueueDriveCommand` 0x006A21C0.
//! - `QueueDriveCommand` makes command 0x21 (commands.gda row 33, "Drive": AddBehavior and AddBehaviorSelf both 2, a hard clear)
//!   with the creature's position as vector 0, floats (heading, facing, yaw), flag 0 clear ("set up") and flag 1 the run (the
//!   decompile names it `playerIssued`; `Drive` reads it into `SetMoving`), the record's +0x10 set (a player's command: the
//!   engine raises PLAYER_COMMAND_ADDED, `player_issued` here), and `QueueCommand` 0x0073CD10 at the back, override -1.
//! - Its start is `Commands::DriveStart` 0x00745870: for a creature, sub-action 16 with a copy of the command's data (and the
//!   weapon-state argument `CSCommandHandler::GetMovementMode` 0x00745250 as integer 2: [`drive_start`], whose mode [`drive`]
//!   hands on at the first run). The host keeps no list of
//!   sub-actions, so the command's own data stands for its sub-action's (`CommandData::floats` and `flags`).
//! - `CSSubActionHandler::Drive` 0x007A8C20, each frame: [`step`](crate::ai::in_way::step).

use crate::game::Game;

pub mod steering;

use crate::game::approach;
use crate::game::combat::modal;
use crate::game::commands;
use crate::game::commands::{CommandData, FLAG_RUN, SUCCESSFUL};
use crate::game::party::follow;
use crate::game::party::membership;
use crate::game::party::selection;
use crate::math::{Vec2, Vec3};
use crate::world::World;

/// script.ldf's COMMAND_TYPE for the drive, commands.gda's row 33 (0x21).
pub const DRIVE: i32 = 33;

/// commands.gda row 33's AddBehavior and AddBehaviorSelf: a hard clear before the drive is queued.
pub const ADD_BEHAVIOUR: i32 = 2;

/// The data's float indices (`CDataArrays::SetFloat` 0 to 2 of `QueueDriveCommand`; the third, the yaw, `Drive` never reads).
const HEADING: usize = 0;
const FACING: usize = 1;
/// The data's flag 0: the sub-action's set-up has run (`Drive` sets it at 0x007A8DC2's block).
const FLAG_STARTED: usize = 0;
/// The data's flag 2: a refresh the sub-action has yet to take (`SteerDrive` sets it, `Drive` clears it).
const FLAG_REFRESHED: usize = 2;

/// What the steering gives `SteerDrive`: angles in the engine's degrees (0 along +y, counter-clockwise).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Steer {
    pub heading: f32,
    pub facing: f32,
    pub yaw: f32,
    pub run: bool,
}

/// The movement controller's state as the drive reads it (the creature's +0xB20): 0 idle, 1 or 2 moving, 3 stopping, 4 a
/// standing turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mover {
    Idle,
    Moving,
    Stopping,
    Turning,
}

/// An angle wrapped into -180 to 180 degrees (`Angle::Wrap` 0x004EDD70, core's `wrap_degrees`: -180 stays -180).
pub fn wrap(angle: f32) -> f32 {
    crate::math::angle::wrap_degrees(angle, -crate::math::angle::HALF_TURN, crate::math::angle::HALF_TURN)
}

/// How far the creature's facing may be from the heading before the formation changes its side, degrees (the float at
/// 0x00B00618, compared at 0x006ADD35; the same float as [`IDLE_TURN`]).
pub const FLIP_SIDE_ANGLE: f32 = 90.0;

/// `CCCreature::SteerDrive` (0x006ADCF0). `creature_facing` is the creature's own, in engine degrees (`ToAngle` of its
/// orientation +0x130, 0x006ADD0F). It is wrapped into 0 to 360 (`Angle::Wrap(facing, 0, [0x00AF2670])`, 0x006ADD17: the range
/// the steering's heading is in, [`steering::STEERING_WRAP_MIN`] and [`steering::STEERING_WRAP_MAX`]). Where its plain
/// difference from the heading, not wrapped again, is more than [`FLIP_SIDE_ANGLE`] (so 350 and 10 are 340 apart), the
/// party's formation changes its side (`CCParty::FlipFormationSide` 0x0062EB50, rate-limited as
/// [`crate::game::party::follow::flip_sides`] is). Then the command begun is asked: the record at +0x2DC, which holds the command
/// `StartNextCommand` (0x0073C7D0) popped off the queue (+0x2CC) and its sub-actions (+0xC), and is null with none begun,
/// whatever is queued (`StepCommands` 0x0073D35A). Where it is a drive (0x21, 0x006ADD64), the drive sub-action it holds
/// (type 0x10 with its data, 0x006ADD94) is refreshed in place: floats 0 to 2 the heading, facing and yaw, flag 1 the run,
/// flag 2 set (0x006ADDBD to 0x006ADE05). A drive begun that holds none (one that has finished and waits to be ended) takes
/// nothing, and the steering of that frame is lost, as the exe's is (0x006ADDB5). Where no command is begun or the one begun
/// is not a drive (0x006ADD5E, 0x006ADD68), a new drive is queued at the back with the table's hard clear
/// (`QueueDriveCommand` 0x006A21C0, 0x006ADE33): a drive queued and not yet begun is cleared by it and replaced.
///
/// Left out: the sub-action list's walk for the first type-0x10 entry (0x006ADDA7), as `DriveStart` (0x00745870) adds
/// exactly one and the command's own data stands for it here (the module doc); and `GetParty`'s null (0x005D57C6), as the
/// one caller (`PlayerSteering::ApplySteering` 0x007636A0) steers the controlled creature, which a game without a party
/// does not have.
pub fn steer_drive(world: &mut World, object: u32, creature_facing: f32, steer: Steer) {
    let facing = crate::math::angle::wrap_degrees(
        creature_facing,
        steering::STEERING_WRAP_MIN,
        steering::STEERING_WRAP_MAX,
    );
    if (facing - steer.heading).abs() > FLIP_SIDE_ANGLE {
        follow::flip_sides(world);
    }
    let finished = world.finished(object);
    let Some(o) = world.get_mut(object) else { return };
    if let Some(c) = o.current.as_mut().filter(|c| c.kind == DRIVE) {
        if !finished {
            c.floats = vec![steer.heading, steer.facing, steer.yaw];
            c.set_flag(FLAG_RUN, steer.run);
            c.set_flag(FLAG_REFRESHED, true);
        }
        return;
    }
    let mut command = CommandData {
        kind: DRIVE,
        floats: vec![steer.heading, steer.facing, steer.yaw],
        ..CommandData::default()
    };
    command.set_flag(FLAG_STARTED, false);
    command.set_flag(FLAG_RUN, steer.run);
    command.player_issued = true;
    crate::game::commands::queue::queue_command_back(world, object, command, ADD_BEHAVIOUR);
}

/// What a frame's drive asks of the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    /// The direction of the heading (`FromAngle`), which the creatures in its way are asked about every frame (0x007A8F3A).
    pub direction: Vec2,
    /// The controller's desired direction and facing and whether it runs, to be given it (`SetDesiredDirection` 0x007A23C0,
    /// `SetDesiredFacing`, `SetMoving`): where the drive sets them, as it does the frame it is refreshed or first run and
    /// while the controller moves; the controlled creature's alone where the party has it. With them the creature is driven
    /// (+0xB24) and takes its move target (0x007A8EF9: the host's strafe rule).
    pub apply: Option<Apply>,
    /// The drive ended this frame: the controller was idle (the command completes with success).
    pub ended: bool,
    /// The first run's weapon state (`SetWeaponState` 0x007A4F90 with its overlay set, 0x007A8DC2's block): the mode
    /// [`movement_mode`] gave the command, 1 draws, 2 sheathes. The host plays the draw or sheathe over the legs.
    pub weapon_mode: Option<i32>,
}

/// `CSCommandHandler::GetMovementMode` (0x00745250) for the drive (command type 0x21, one of the six the handler's
/// `Initialize` 0x00747480 lists: 0x12, 0x14, 0x16, 0x15, 0x1F, 0x21; any other type gets 0): 1 (draw) in combat, else the
/// creature's template `WeaponsDrawn` (`CCCombatData` +0x0A) decides, 1 where it is set and 2 (sheathe) where not. `Commands::DriveStart`
/// (0x00745870) stores it as the command's integer 2, `Drive` hands it to `SetWeaponState`.
pub fn movement_mode(fighting: bool, template_drawn: bool) -> i32 {
    // 0x00745250: in combat `return 1`, else `2 - (CombatData +0x0A != 0)`.
    if fighting { 1 } else { 2 - i32::from(template_drawn) }
}

/// [`movement_mode`] of a creature as it stands: whether it is in combat, and its template's `WeaponsDrawn`
/// ([`crate::game::combat::combat_data::CombatData::keeps_weapons_drawn`]). The starts of the listed types ask it (`Commands::DriveStart` 0x00745870,
/// `Commands::MoveToPointsStart` 0x007457C0) and store it as their sub-action's integer 2.
pub fn creature_movement_mode(world: &World, object: u32) -> i32 {
    let template = world
        .get(object)
        .is_some_and(|o| o.creature.combat.keeps_weapons_drawn());
    movement_mode(approach::is_in_combat(world, object), template)
}

/// The data's integer that holds the weapon-state mode (`SetInteger(2, ..)` at 0x007458EA), which `Drive` hands to
/// `SetWeaponState` at its first run.
pub const MOVEMENT_MODE: usize = 2;

/// `Commands::DriveStart` (0x00745870), for a creature (the start adds nothing for any other object: `starts_empty`):
/// sub-action 16 with a copy of the command's data, its integer [`MOVEMENT_MODE`] the creature's
/// `CSCommandHandler::GetMovementMode` (0x00745250, CALL at 0x007458E0) of the drive as it is begun:
/// [`creature_movement_mode`]. The command's own data stands for the sub-action's (the module doc), so the mode is written
/// into it.
///
/// Left out: the copy's allocation and its null (`operator_new(0x20)` 0x007458AB, the JZ at 0x007458C1), as the data is a
/// value here; and the copy itself (`CDataArrays_copy` 0x00A5B4A0, CALL 0x007458C9), as no list of sub-actions is kept and
/// `SteerDrive`'s refresh and `Drive`'s reads both go to the command's one record.
pub fn drive_start(world: &World, object: u32, command: &mut CommandData) {
    command.set_int(MOVEMENT_MODE, creature_movement_mode(world, object));
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Apply {
    pub direction: Vec2,
    pub facing: Vec2,
    pub run: bool,
}

/// `CSSubActionHandler::Drive` (0x007A8C20), for the creature whose current command is a drive under way; none otherwise.
/// - A creature whose moves are held back (`MoveBlockedByHoldPosition` 0x007A2AE0, at 0x007A8C89: [`crate::game::commands::queue::move_blocked_by_hold_position`];
///   the drive's row has `RespectHoldPosition` 0, so for it only the effects' bit 0 holds) fails the command with -8.
/// - The direction is given on a refresh (flag 2, cleared here), the first run (flag 0 clear: it is set, the modes whose
///   AutoCancel has bit 0 are switched off, the party asked to replan) and each frame the controller is moving (state 1 or 2),
///   where the creature is not in a party or is its controlled one.
/// - The command ends with success when the controller is idle (state 0) and was not just set moving, the party asked to replan again (0x007A8FBC).
///
/// The first run (flag 0 clear) also calls `SetWeaponState` (0x007A8E06) with the command's mode ([`movement_mode`]) and its
/// overlay set, before `CheckModalAbilities` ([`Step::weapon_mode`] for the host's draw or sheathe over the legs).
/// Hand-off to paragon-agent-2's `RequestPath` port: `MovementPath::LiftObstacle` and `PlaceObstacle` (the walk grid's own
/// stamps are the host's). The vector 0 write of the position is never read by anything.
pub fn drive(game: &mut Game<'_>, object: u32, mover: Mover) -> Option<Step> {
    let live = game.world.under_way(object).filter(|c| c.kind == DRIVE)?.clone();
    if crate::game::commands::queue::move_blocked_by_hold_position(game.world, game.tables(), object) {
        game.world.complete(object, crate::game::combat::ability::DISABLED);
        return None;
    }
    let started = live.flag(FLAG_STARTED);
    let refreshed = live.flag(FLAG_REFRESHED);
    let mut apply = refreshed || !started || matches!(mover, Mover::Moving);
    if membership::in_party(game.world, object) {
        apply &= selection::controlled(game.world) == object;
    }
    if let Some(c) = game.world.get_mut(object).and_then(|o| o.current.as_mut()) {
        c.set_flag(FLAG_REFRESHED, false);
        c.set_flag(FLAG_STARTED, true);
    }
    let in_party = membership::in_party(game.world, object);
    let weapon_mode = (!started).then(|| live.ints.get(MOVEMENT_MODE).copied().unwrap_or(0));
    if !started {
        modal::cancel_auto_modals(game, object);
        if in_party {
            follow::replan(game.world);
        }
    }
    let heading = live.floats.get(HEADING).copied().unwrap_or(0.0);
    let facing = live.floats.get(FACING).copied().unwrap_or(heading);
    let direction = Vec3::from_angle(heading).xy();
    let apply = apply.then(|| Apply {
        direction,
        facing: Vec3::from_angle(facing).xy(),
        run: live.flag(FLAG_RUN),
    });
    // `SetMoving` (0x007A8E7E) has made the controller move in the same call where the direction was given.
    let ended = mover == Mover::Idle && apply.is_none();
    if ended {
        if in_party {
            follow::replan(game.world);
        }
        game.world.complete(object, SUCCESSFUL);
    }
    Some(Step {
        direction,
        apply,
        ended,
        weapon_mode,
    })
}

/// The steering's analog axes (`PlayerSteering::ReadAnalogAxes` 0x00763C10): the lateral and forward values of inputs 0
/// (`AccelerateCharacterLateral`) and 1 (`AccelerateCharacterForward`) as x and y, nothing while input 57
/// (`DisableMovement`) is down.
pub fn analog_axes(movement_disabled: bool, lateral: f32, forward: f32) -> Vec3 {
    if movement_disabled {
        Vec3::ZERO
    } else {
        Vec3::new(lateral, forward, 0.0)
    }
}

/// The direction the steering takes (`PlayerSteering::UpdateDirection` 0x00763CD0): what the keys give (`ReadInput`
/// 0x00763A00), and only where that is nothing, the analog axes ([`analog_axes`]).
pub fn steering_input(keys: Vec3, analog: Vec3) -> Vec3 {
    if keys == Vec3::ZERO { analog } else { keys }
}

/// The creature standing turns to the camera's way when it faces farther than this from it, degrees (0x00B00618).
pub const IDLE_TURN: f32 = 90.0;

/// A length above this runs (0x007636A0's test of +0x20).
pub const RUN_LENGTH: f32 = 0.95;

/// Whether a steering of this length (before it was normalized) runs.
pub fn runs(length: f32) -> bool {
    length > RUN_LENGTH
}

/// Whether a standing creature facing `facing` is turned to the camera's way `camera` (both engine degrees).
pub fn turns_to_camera(camera: f32, facing: f32) -> bool {
    wrap(camera - facing).abs() > IDLE_TURN
}

/// Whether the player turns the camera this frame (0x00763CD0, 0x00763E71..0x00763F0B): the act button (input 14) down
/// without free look (25) and the mouse's x (input 11's `IntValue`) not 0, or `MoveCameraLeft` (26) or `MoveCameraRight`
/// (27) down.
pub fn turning_camera(act: bool, free_look: bool, mouse_x: i32, camera_left: bool, camera_right: bool) -> bool {
    (act && !free_look && mouse_x != 0) || camera_left || camera_right
}

/// `CCCreature::TurnToAngle` (0x006ADE40): the creature turned to the engine angle `angle` (degrees), the way given as
/// `Vector3::FromAngle` (-sin a, cos a, 0; the `FSINCOS` at 0x006ADE71). A turn it already has takes the new way instead
/// of a second one being queued: where the command under way (the `CurrentActionQueue`'s first word, +0x2DC) is none or
/// not a turn (0x29, 0x006ADEA3), the first queued turn (the list +0x2CC, 0x006ADF35) has its vector 0 set
/// (`SetVector(0)`, 0x006ADEFF). Where a turn is under way, the exe looks among its sub-actions for a 0x28 (0x006ADED4);
/// a turn runs a 0x2A (`TurnStart` 0x00742200), so none is found and nothing is turned. Else [`queue_turn_command`]
/// (0x006A22D0, CALL 0x006ADF5F).
pub fn turn_to_angle(game: &mut Game<'_>, o: u32, angle: f32) {
    let way = Vec3::from_angle(angle);
    let Some(object) = game.world.get_mut(o) else {
        return;
    };
    let turning = object
        .current
        .as_ref()
        .is_some_and(|c| c.kind == crate::game::commands::TURN);
    if !turning
        && let Some(queued) = object
            .commands
            .iter_mut()
            .find(|c| c.kind == crate::game::commands::TURN)
    {
        match queued.vectors.first_mut() {
            Some(v) => *v = way,
            None => queued.vectors.push(way),
        }
        return;
    }
    queue_turn_command(game, o, angle);
}

/// `CCCreature::QueueTurnCommand` (0x006A22D0): where the creature has no command (`GetCurrentCommandType` 0x0073C600 is
/// 0, 0x006A2307), a turn (0x29, commands.gda's row 41, `SetType` at 0x006A23AA) queued at the back with override -1
/// (`QueueCommand` 0x0073CD10, 0x006A23C0), not static (+0xC zeroed at 0x006A23B9). Its one datum is vector 0, the engine
/// angle's way: `Vector3::FromAngle(angle)` worked inline (the negated angle times the double at 0x00AF14C0 rounded to a
/// float, `FSINCOS` at 0x006A2330, so (-sin a, cos a, 0)). Whether it queued one is its answer.
pub fn queue_turn_command(game: &mut Game<'_>, o: u32, angle: f32) -> bool {
    if commands::current_command_type(game.world, o) != 0 {
        return false;
    }
    let command = CommandData {
        kind: crate::game::commands::TURN,
        vectors: vec![Vec3::from_angle(angle)],
        ..CommandData::default()
    };
    crate::game::commands::queue::queue_new_command(game, o, command, -1, false);
    true
}

/// The latch of the player's camera turning (0x00763CD0, +0x3E), this frame: whether the creature is turned to the camera's
/// way now. With `GameModeExplore::s_steeringReset` (0x00C371B8) set, the latch cleared and no turn (0x00763E64). Set while
/// `turning`; once not, cleared, and with the facing `past` 90 degrees either the turn (when the creature is not `moving`)
/// or the latch set again, to ask next frame (the mover's state +0xB20 not 0).
/// Left out, as nothing reaches them: the exe's second test of the creature's slot 0x1D0 (dead, 0x00763FE0), which
/// `PlayerSteering::Update` (0x00764150) has already made before it calls this, as `drive_leader` has; and its return for no
/// controlled creature or no camera (0x00763F48, 0x00763F50), both of which `drive_leader` holds while it runs.
pub fn camera_latch(latch: &mut bool, reset: bool, turning: bool, past: bool, moving: bool) -> bool {
    if reset {
        *latch = false;
        return false;
    }
    if turning {
        *latch = true;
        return false;
    }
    if !std::mem::take(latch) || !past {
        return false;
    }
    if moving {
        *latch = true;
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    fn creature(world: &mut World) -> u32 {
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        world.add(ObjectType::Creature, "c", "c", area, Vec3::new(1.0, 2.0, 0.0))
    }

    fn steer(heading: f32, run: bool) -> Steer {
        Steer {
            heading,
            facing: heading,
            yaw: 0.0,
            run,
        }
    }

    fn started(world: &mut World, object: u32) {
        let _ = world.start_next(object, &crate::game::NoTables);
    }

    #[test]
    fn a_drive_asked_again_refreshes_in_place_and_does_not_stack() {
        let mut world = World::default();
        let a = creature(&mut world);
        steer_drive(&mut world, a, 0.0, steer(10.0, false));
        steer_drive(&mut world, a, 0.0, steer(20.0, true));
        // Still queued, not begun: the second hard-cleared the first and took its place (0x006ADD5E to 0x006ADE33).
        assert_eq!(world.get(a).unwrap().commands.len(), 1);
        assert_eq!(world.get(a).unwrap().commands[0].floats[0], 20.0);
        assert!(world.get(a).unwrap().commands[0].player_issued, "a player's command");
        started(&mut world, a);
        steer_drive(&mut world, a, 0.0, steer(30.0, false));
        steer_drive(&mut world, a, 0.0, steer(40.0, true));
        let o = world.get(a).unwrap();
        assert!(o.commands.is_empty(), "the refresh queued nothing");
        let c = o.current.as_ref().unwrap();
        assert_eq!(c.kind, DRIVE);
        assert_eq!(c.floats[0], 40.0);
        assert!(c.flag(FLAG_RUN) && c.flag(FLAG_REFRESHED));
    }

    /// 0x007458A7: an object that is not a creature gets no sub-action: its drive is current with nothing to run, finished
    /// (it ends with success at the next step), no mode written, and the drive's first run never comes.
    #[test]
    fn drive_start_adds_nothing_for_an_object_that_is_not_a_creature() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        steer_drive(&mut world, p, 0.0, steer(10.0, true));
        assert!(world.start_next(p, &crate::game::NoTables).is_none());
        assert!(world.finished(p));
        let c = world.get(p).unwrap().current.as_ref().unwrap();
        assert_eq!(c.kind, DRIVE);
        assert!(c.ints.is_empty());
        let mut f = crate::scripting::delivery::functions(&mut world);
        assert!(crate::ai::drive::drive(&mut f.game, p, Mover::Idle).is_none());
    }

    /// 0x007458C9..0x007458FA: a creature's drive is begun on its own data: the steering's floats and flags as given, the
    /// drive under way.
    #[test]
    fn drive_start_begins_a_creatures_drive_on_the_commands_data() {
        let mut world = World::default();
        let a = creature(&mut world);
        let given = Steer {
            heading: 30.0,
            facing: 40.0,
            yaw: 50.0,
            run: true,
        };
        steer_drive(&mut world, a, 30.0, given);
        let queued = world.get(a).unwrap().commands[0].clone();
        let begun = world
            .start_next(a, &crate::game::NoTables)
            .cloned()
            .expect("a creature's drive is under way");
        assert!(!world.finished(a));
        assert_eq!(begun.id, queued.id);
        assert_eq!(begun.kind, DRIVE);
        assert_eq!(begun.floats, [30.0, 40.0, 50.0]);
        assert_eq!(begun.flags, queued.flags);
        assert!(begun.flag(FLAG_RUN) && !begun.flag(FLAG_STARTED));
    }

    /// 0x007458E0..0x007458EA: integer 2 is `GetMovementMode`: 1 in combat, else 1 with the template's weapons drawn, 2
    /// without; the integers before it 0.
    #[test]
    fn drive_start_stores_the_movement_mode_as_integer_two() {
        for (combat, drawn, mode) in [(false, false, 2), (false, true, 1), (true, false, 1), (true, true, 1)] {
            let mut world = World::default();
            let a = creature(&mut world);
            let o = world.get_mut(a).unwrap();
            if combat {
                o.creature
                    .combat
                    .set_state(crate::game::combat::combat_data::CombatState::InCombat);
            }
            if drawn {
                o.creature.combat.set_keeps_weapons_drawn(true);
            }
            assert_eq!(movement_mode(combat, drawn), mode);
            steer_drive(&mut world, a, 0.0, steer(0.0, false));
            let begun = world.start_next(a, &crate::game::NoTables).cloned().unwrap();
            assert_eq!(begun.ints.len(), MOVEMENT_MODE + 1);
            assert_eq!(begun.ints[MOVEMENT_MODE], mode, "combat {combat}, drawn {drawn}");
            assert!(begun.ints[..MOVEMENT_MODE].iter().all(|&i| i == 0));
            // `drive_start` itself, of the same creature.
            let mut c = CommandData {
                kind: DRIVE,
                ..CommandData::default()
            };
            drive_start(&world, a, &mut c);
            assert_eq!(c.ints, [0, 0, mode]);
        }
    }

    /// 0x007458EA, then `Drive`'s first run: the mode handed to `SetWeaponState` is the one stored at the start, not the
    /// creature's state at the first run.
    #[test]
    fn the_drives_first_run_hands_on_the_mode_of_its_start() {
        let mut world = World::default();
        let a = creature(&mut world);
        steer_drive(&mut world, a, 0.0, steer(0.0, false));
        started(&mut world, a);
        world
            .get_mut(a)
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        let mut f = crate::scripting::delivery::functions(&mut world);
        let first = crate::ai::drive::drive(&mut f.game, a, Mover::Idle).unwrap();
        assert_eq!(first.weapon_mode, Some(2), "begun out of combat: sheathe");

        let mut world = World::default();
        let a = creature(&mut world);
        world
            .get_mut(a)
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        steer_drive(&mut world, a, 0.0, steer(0.0, false));
        started(&mut world, a);
        world
            .get_mut(a)
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::Out);
        let mut f = crate::scripting::delivery::functions(&mut world);
        assert_eq!(
            crate::ai::drive::drive(&mut f.game, a, Mover::Idle)
                .unwrap()
                .weapon_mode,
            Some(1),
            "begun in combat: draw"
        );
    }

    /// Whether `SteerDrive` flips the formation's side for this facing and heading, on a creature with no command, the flip's
    /// rate limit long past.
    fn flips(facing: f32, heading: f32) -> bool {
        let mut world = World::default();
        let a = creature(&mut world);
        world.party_state.follow.since_flip = 10.0;
        steer_drive(&mut world, a, facing, steer(heading, false));
        world.party_state.follow.swapped
    }

    /// 0x006ADD0F..0x006ADD2B: the facing is wrapped into 0 to 360 (`Wrap(facing, 0, [0x00AF2670])`) and its plain difference
    /// from the heading taken: a facing past a whole turn comes back into the range, 360 itself stays 360.
    #[test]
    fn steer_drive_wraps_the_facing_into_a_whole_turn_before_it_measures() {
        assert!(!flips(370.0, 10.0), "370 is 10");
        assert!(!flips(-350.0, 10.0), "-350 is 10");
        assert!(!flips(-90.0, 270.0), "-90 is 270");
        assert!(flips(360.0, 0.0), "360 stays 360, a whole turn from 0");
        assert!(!flips(steering::STEERING_WRAP_MIN, 0.0));
    }

    /// 0x006ADD35..0x006ADD4F: more than 90 degrees flips the side, 90 itself does not, whatever the creature is doing.
    #[test]
    fn steer_drive_flips_the_side_past_ninety_degrees() {
        assert!(!flips(0.0, FLIP_SIDE_ANGLE));
        assert!(flips(0.0, FLIP_SIDE_ANGLE + 0.5));
        assert!(flips(200.0, 100.0 - 0.5));
        assert!(!flips(200.0, 110.0));
        assert!(!flips(f32::NAN, 0.0), "an unordered compare does not flip");
        // A drive under way being refreshed flips as well, before the commands are looked at.
        let mut world = World::default();
        let a = creature(&mut world);
        steer_drive(&mut world, a, 0.0, steer(0.0, false));
        started(&mut world, a);
        world.party_state.follow.since_flip = 10.0;
        steer_drive(&mut world, a, 0.0, steer(180.0, false));
        assert!(world.party_state.follow.swapped);
        assert_eq!(world.get(a).unwrap().current.as_ref().unwrap().floats[0], 180.0);
    }

    /// 0x006ADD17: the 0 to 360 frame, not -180 to 180: -170 (190) and 170 are 20 apart, 10 and 350 are 340.
    #[test]
    fn steer_drive_measures_in_the_steerings_frame() {
        assert!(!flips(-170.0, 170.0));
        assert!(flips(10.0, 350.0));
        assert!(flips(350.0, 10.0));
    }

    /// 0x006ADDBD..0x006ADE05: a drive under way takes the heading, facing and yaw as floats 0 to 2, the run as flag 1 and
    /// flag 2 set; nothing is queued, and the command is the same one.
    #[test]
    fn steer_drive_refreshes_the_drive_under_way_in_place() {
        let mut world = World::default();
        let a = creature(&mut world);
        steer_drive(&mut world, a, 0.0, steer(0.0, true));
        started(&mut world, a);
        let id = world.get(a).unwrap().current.as_ref().unwrap().id;
        // As `Drive`'s first run leaves it (0x007A8DC2's block): flag 0 set, flag 2 clear.
        let c = world.get_mut(a).unwrap().current.as_mut().unwrap();
        c.set_flag(FLAG_STARTED, true);
        c.set_flag(FLAG_REFRESHED, false);
        let given = Steer {
            heading: 30.0,
            facing: 40.0,
            yaw: 50.0,
            run: false,
        };
        steer_drive(&mut world, a, 30.0, given);
        let o = world.get(a).unwrap();
        assert!(o.commands.is_empty());
        let c = o.current.as_ref().unwrap();
        assert_eq!(c.id, id);
        assert_eq!(c.kind, DRIVE);
        assert_eq!(c.floats, [30.0, 40.0, 50.0]);
        assert!(!c.flag(FLAG_RUN), "the run is set to what is given, clear too");
        assert!(c.flag(FLAG_REFRESHED));
        assert!(c.flag(FLAG_STARTED), "flag 0 is not touched");
    }

    /// 0x006ADD5E: the command begun is the record at +0x2DC, null with none begun whatever is queued (+0x2CC). A drive
    /// queued and not yet begun is so not refreshed: `QueueDriveCommand` (0x006ADE33) hard-clears it and queues the new one,
    /// alone, with the new steering.
    #[test]
    fn steer_drive_replaces_a_drive_queued_and_not_yet_begun() {
        let mut world = World::default();
        let a = creature(&mut world);
        steer_drive(&mut world, a, 0.0, steer(10.0, false));
        let first = world.get(a).unwrap().commands[0].id;
        steer_drive(&mut world, a, 0.0, steer(20.0, true));
        let o = world.get(a).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.commands.len(), 1);
        let c = &o.commands[0];
        assert_ne!(c.id, first, "a new command, not the first refreshed");
        assert_eq!(c.kind, DRIVE);
        assert_eq!(c.floats, [20.0, 20.0, 0.0]);
        assert!(c.flag(FLAG_RUN));
        assert!(!c.flag(FLAG_STARTED) && !c.flag(FLAG_REFRESHED));
        assert!(c.player_issued);
    }

    /// 0x006ADD87..0x006ADDB5: a drive begun that holds no drive sub-action (finished and waiting to be ended) takes
    /// nothing, and nothing is queued.
    #[test]
    fn steer_drive_leaves_a_drive_that_holds_no_sub_action() {
        let mut world = World::default();
        let a = creature(&mut world);
        steer_drive(&mut world, a, 0.0, steer(10.0, false));
        started(&mut world, a);
        world.complete(a, SUCCESSFUL);
        assert!(world.finished(a));
        let before = world.get(a).unwrap().current.clone();
        steer_drive(&mut world, a, 0.0, steer(20.0, true));
        let o = world.get(a).unwrap();
        assert_eq!(o.current, before);
        assert!(o.commands.is_empty());
    }

    /// 0x006ADE33: with no command a drive is queued (`QueueDriveCommand`): type 0x21, floats (heading, facing, yaw), flag 0
    /// clear, flag 1 the run, the player's.
    #[test]
    fn steer_drive_queues_a_drive_for_a_creature_with_no_command() {
        let mut world = World::default();
        let a = creature(&mut world);
        let given = Steer {
            heading: 30.0,
            facing: 40.0,
            yaw: 50.0,
            run: true,
        };
        steer_drive(&mut world, a, 30.0, given);
        let o = world.get(a).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.commands.len(), 1);
        let c = &o.commands[0];
        assert_eq!(c.kind, DRIVE);
        assert_eq!(c.floats, [30.0, 40.0, 50.0]);
        assert!(!c.flag(FLAG_STARTED));
        assert!(c.flag(FLAG_RUN));
        assert!(!c.flag(FLAG_REFRESHED));
        assert!(c.player_issued);
    }

    /// 0x006ADD68..0x006ADE33: a command begun that is not a drive gets a new drive behind the table's hard clear
    /// ([`ADD_BEHAVIOUR`]): what the creature had queued is cleared, and the drive is all that is left queued; the command
    /// begun is not refreshed as a drive would be.
    #[test]
    fn steer_drive_hard_clears_a_command_begun_that_is_not_a_drive() {
        let mut world = World::default();
        let a = creature(&mut world);
        let wait = CommandData {
            kind: crate::game::commands::WAIT,
            ..CommandData::default()
        };
        let o = world.get_mut(a).unwrap();
        o.commands.push_back(wait.clone());
        o.commands.push_back(wait);
        started(&mut world, a);
        assert_eq!(
            world.get(a).unwrap().current.as_ref().unwrap().kind,
            crate::game::commands::WAIT
        );
        steer_drive(&mut world, a, 0.0, steer(10.0, true));
        let o = world.get(a).unwrap();
        assert_eq!(o.commands.len(), 1);
        assert_eq!(o.commands[0].kind, DRIVE);
        assert_eq!(o.commands[0].floats[0], 10.0);
        assert!(o.commands[0].flag(FLAG_RUN));
        assert!(
            o.current.as_ref().is_none_or(|c| c.kind == crate::game::commands::WAIT
                && c.floats.is_empty()
                && !c.flag(FLAG_REFRESHED)),
            "the wait takes none of the steering"
        );
    }

    #[test]
    fn a_drive_gives_the_controller_its_heading_and_ends_when_it_is_idle() {
        let mut world = World::default();
        let a = creature(&mut world);
        steer_drive(&mut world, a, 0.0, steer(90.0, true));
        started(&mut world, a);
        let mut f = crate::scripting::delivery::functions(&mut world);
        // First run: the direction given though the controller is still idle (SetMoving is what makes it move), so no end.
        let first = crate::ai::drive::drive(&mut f.game, a, Mover::Idle).unwrap();
        let apply = first.apply.expect("the first run gives the direction");
        assert!(
            (apply.direction.x + 1.0).abs() < 1e-5 && apply.direction.y.abs() < 1e-5,
            "{apply:?}"
        );
        assert!(apply.run && !first.ended);
        // Moving: given again each frame; stopping: left alone.
        assert!(
            crate::ai::drive::drive(&mut f.game, a, Mover::Moving)
                .unwrap()
                .apply
                .is_some()
        );
        assert!(
            crate::ai::drive::drive(&mut f.game, a, Mover::Stopping)
                .unwrap()
                .apply
                .is_none()
        );
        // A refresh is taken even while stopping, once.
        let w: &mut World = f.game.world;
        steer_drive(w, a, 90.0, steer(0.0, false));
        let mut f = crate::scripting::delivery::functions(&mut world);
        let refreshed = crate::ai::drive::drive(&mut f.game, a, Mover::Stopping).unwrap();
        assert!((refreshed.apply.unwrap().direction.y - 1.0).abs() < 1e-5);
        assert!(
            crate::ai::drive::drive(&mut f.game, a, Mover::Stopping)
                .unwrap()
                .apply
                .is_none()
        );
        // Idle ends it with success.
        let last = crate::ai::drive::drive(&mut f.game, a, Mover::Idle).unwrap();
        assert!(last.ended);
        assert!(world.finished(a));
    }

    /// `GetMovementMode` (0x00745250): combat draws, else the template's `WeaponsDrawn` draws and its absence sheathes; a
    /// drive's first run says it.
    #[test]
    fn a_drives_first_run_names_the_weapon_state() {
        assert_eq!(movement_mode(true, false), 1);
        assert_eq!(movement_mode(false, true), 1);
        assert_eq!(movement_mode(false, false), 2);
        let mut w = World::default();
        let c = creature(&mut w);
        steer_drive(&mut w, c, 0.0, steer(0.0, true));
        started(&mut w, c);
        let mut f = crate::scripting::delivery::functions(&mut w);
        let first = crate::ai::drive::drive(&mut f.game, c, Mover::Idle).expect("a drive");
        assert_eq!(first.weapon_mode, Some(2), "out of combat, no template draw: sheathe");
        let second = crate::ai::drive::drive(&mut f.game, c, Mover::Moving).expect("a drive");
        assert_eq!(second.weapon_mode, None, "only the first run");
    }

    /// A creature in the party (ACTIVE) that the player controls (the selection's first).
    fn controlled_member(world: &mut World) -> u32 {
        let c = creature(world);
        crate::game::party::membership::set_follower_state(world, c, crate::game::party::membership::ACTIVE);
        crate::game::party::selection::set_selection(world, c, false);
        c
    }

    /// A drive steered, begun, and run once (its first run) with the controller idle.
    fn first_run(world: &mut World, c: u32, s: Steer) {
        steer_drive(world, c, 0.0, s);
        started(world, c);
        let mut f = crate::scripting::delivery::functions(world);
        assert!(
            crate::ai::drive::drive(&mut f.game, c, Mover::Idle)
                .unwrap()
                .apply
                .is_some()
        );
    }

    /// The follow timer `ForceReplan` (0x0062EB90) leaves.
    fn replanned_timer() -> f32 {
        let mut w = World::default();
        crate::game::party::follow::replan(&mut w);
        w.party_state.follow.timer
    }

    /// Sub-action 16 is a drive's alone: no command, a drive queued but not begun, or another command under way, no step.
    #[test]
    fn drive_0x007a8c20_steps_nothing_without_a_drive_under_way() {
        let mut w = World::default();
        let c = creature(&mut w);
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert!(crate::ai::drive::drive(&mut f.game, c, Mover::Idle).is_none());
        steer_drive(&mut w, c, 0.0, steer(0.0, false));
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert!(
            crate::ai::drive::drive(&mut f.game, c, Mover::Idle).is_none(),
            "queued, not under way"
        );
        let mut w = World::default();
        let c = creature(&mut w);
        w.add_command(
            c,
            CommandData {
                kind: crate::game::commands::WAIT,
                ..CommandData::default()
            },
        );
        started(&mut w, c);
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert!(crate::ai::drive::drive(&mut f.game, c, Mover::Moving).is_none());
        assert_eq!(
            w.get(c).unwrap().current.as_ref().unwrap().kind,
            crate::game::commands::WAIT
        );
    }

    /// 0x007A8C89..0x007A8C92: a creature whose movement its effects disable fails the drive with -8 at once: nothing given,
    /// no first run (no replan).
    #[test]
    fn drive_0x007a8c20_fails_a_creature_held_from_moving() {
        let mut w = World::default();
        let c = controlled_member(&mut w);
        steer_drive(&mut w, c, 0.0, steer(0.0, true));
        started(&mut w, c);
        w.get_mut(c).unwrap().effects.push(crate::game::effects::EffectData {
            flags: crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED,
            ..Default::default()
        });
        w.party_state.follow.timer = -1.0;
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert!(crate::ai::drive::drive(&mut f.game, c, Mover::Idle).is_none());
        let o = w.get(c).unwrap();
        assert!(o.current.is_none(), "the failure ends the drive at once");
        assert!(!w.finished(c));
        assert_eq!(w.party_state.follow.timer, -1.0, "no first run's replan");
    }

    /// 0x007A8D5B, 0x007A8DCF: the first run gives the direction with the controller idle and sets flag 0; a second run
    /// with no refresh and the controller not moving gives nothing.
    #[test]
    fn drive_0x007a8c20_gives_the_direction_on_the_first_run_even_idle() {
        let mut w = World::default();
        let c = controlled_member(&mut w);
        steer_drive(&mut w, c, 0.0, steer(45.0, false));
        started(&mut w, c);
        assert!(!w.get(c).unwrap().current.as_ref().unwrap().flag(FLAG_STARTED));
        let mut f = crate::scripting::delivery::functions(&mut w);
        let first = crate::ai::drive::drive(&mut f.game, c, Mover::Idle).unwrap();
        assert!(first.apply.is_some());
        assert!(!first.ended, "given the direction, it was set moving");
        assert!(w.get(c).unwrap().current.as_ref().unwrap().flag(FLAG_STARTED));
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert!(
            crate::ai::drive::drive(&mut f.game, c, Mover::Stopping)
                .unwrap()
                .apply
                .is_none()
        );
    }

    /// 0x007A8DEE: the first run's weapon state is the movement mode: 1 (draw) where the template draws.
    #[test]
    fn drive_0x007a8c20_takes_the_weapon_state_on_the_first_run_alone() {
        let mut w = World::default();
        let c = controlled_member(&mut w);
        w.get_mut(c).unwrap().creature.combat.set_keeps_weapons_drawn(true);
        steer_drive(&mut w, c, 0.0, steer(0.0, false));
        started(&mut w, c);
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            crate::ai::drive::drive(&mut f.game, c, Mover::Idle)
                .unwrap()
                .weapon_mode,
            Some(movement_mode(false, true))
        );
        assert_eq!(
            crate::ai::drive::drive(&mut f.game, c, Mover::Moving)
                .unwrap()
                .weapon_mode,
            None
        );
        assert_eq!(
            crate::ai::drive::drive(&mut f.game, c, Mover::Moving)
                .unwrap()
                .weapon_mode,
            None
        );
    }

    /// 0x007A8E1F: the first run asks the party to replan; a later run that does not end does not.
    #[test]
    fn drive_0x007a8c20_replans_the_party_on_the_first_run() {
        let mut w = World::default();
        let c = controlled_member(&mut w);
        steer_drive(&mut w, c, 0.0, steer(0.0, false));
        started(&mut w, c);
        w.party_state.follow.timer = -1.0;
        let mut f = crate::scripting::delivery::functions(&mut w);
        crate::ai::drive::drive(&mut f.game, c, Mover::Idle).unwrap();
        assert_eq!(w.party_state.follow.timer, replanned_timer());
        w.party_state.follow.timer = -1.0;
        let mut f = crate::scripting::delivery::functions(&mut w);
        crate::ai::drive::drive(&mut f.game, c, Mover::Moving).unwrap();
        assert_eq!(w.party_state.follow.timer, -1.0);
    }

    /// 0x007A8D59, 0x007A8D81: a refresh gives the direction once whatever the controller's state, and its flag is cleared.
    #[test]
    fn drive_0x007a8c20_gives_a_refresh_once() {
        for mover in [Mover::Stopping, Mover::Turning, Mover::Idle] {
            let mut w = World::default();
            let c = controlled_member(&mut w);
            first_run(&mut w, c, steer(0.0, false));
            steer_drive(&mut w, c, 0.0, steer(90.0, true));
            assert!(w.get(c).unwrap().current.as_ref().unwrap().flag(FLAG_REFRESHED));
            let mut f = crate::scripting::delivery::functions(&mut w);
            let step = crate::ai::drive::drive(&mut f.game, c, mover).unwrap();
            let apply = step.apply.expect("the refresh is given");
            assert_eq!(apply.direction, Vec3::from_angle(90.0).xy(), "{mover:?}");
            assert!(apply.run);
            assert!(!step.ended, "{mover:?}");
            assert!(!w.get(c).unwrap().current.as_ref().unwrap().flag(FLAG_REFRESHED));
            let mut f = crate::scripting::delivery::functions(&mut w);
            assert!(
                crate::ai::drive::drive(&mut f.game, c, Mover::Stopping)
                    .unwrap()
                    .apply
                    .is_none(),
                "{mover:?}"
            );
        }
    }

    /// 0x007A8D67..0x007A8D6F: moving (1 or 2) gives the direction every frame; stopping (3) and turning (4) give none.
    #[test]
    fn drive_0x007a8c20_gives_the_direction_each_frame_while_moving() {
        let mut w = World::default();
        let c = controlled_member(&mut w);
        first_run(&mut w, c, steer(0.0, false));
        let mut f = crate::scripting::delivery::functions(&mut w);
        for _ in 0..3 {
            assert!(
                crate::ai::drive::drive(&mut f.game, c, Mover::Moving)
                    .unwrap()
                    .apply
                    .is_some()
            );
        }
        for mover in [Mover::Stopping, Mover::Turning] {
            let step = crate::ai::drive::drive(&mut f.game, c, mover).unwrap();
            assert!(step.apply.is_none() && !step.ended, "{mover:?}");
        }
    }

    /// 0x007A8E3C..0x007A8E7E: the desired direction is FromAngle(float 0), the facing FromAngle(float 1), the run flag 1.
    #[test]
    fn drive_0x007a8c20_gives_the_heading_the_facing_and_the_run() {
        let mut w = World::default();
        let c = controlled_member(&mut w);
        let s = Steer {
            heading: 30.0,
            facing: -60.0,
            yaw: 5.0,
            run: true,
        };
        steer_drive(&mut w, c, 30.0, s);
        started(&mut w, c);
        let mut f = crate::scripting::delivery::functions(&mut w);
        let apply = crate::ai::drive::drive(&mut f.game, c, Mover::Idle)
            .unwrap()
            .apply
            .unwrap();
        assert_eq!(apply.direction, Vec3::from_angle(30.0).xy());
        assert_eq!(apply.facing, Vec3::from_angle(-60.0).xy());
        assert!(apply.run);
        steer_drive(&mut w, c, 30.0, Steer { run: false, ..s });
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert!(
            !crate::ai::drive::drive(&mut f.game, c, Mover::Moving)
                .unwrap()
                .apply
                .unwrap()
                .run
        );
    }

    /// 0x007A8DB2: a party member the player does not control is given nothing, refreshed or moving.
    #[test]
    fn drive_0x007a8c20_gives_only_the_controlled_creature_the_direction() {
        let mut w = World::default();
        let c = controlled_member(&mut w);
        let other = creature(&mut w);
        crate::game::party::membership::set_follower_state(&mut w, other, crate::game::party::membership::ACTIVE);
        steer_drive(&mut w, c, 0.0, steer(0.0, false));
        started(&mut w, c);
        crate::game::party::selection::set_selection(&mut w, other, false);
        let mut f = crate::scripting::delivery::functions(&mut w);
        let first = crate::ai::drive::drive(&mut f.game, c, Mover::Moving).unwrap();
        assert!(first.apply.is_none(), "first run, not controlled");
        steer_drive(&mut w, c, 0.0, steer(10.0, false));
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert!(
            crate::ai::drive::drive(&mut f.game, c, Mover::Moving)
                .unwrap()
                .apply
                .is_none(),
            "refreshed and moving"
        );
    }

    /// 0x007A8F3A: the creatures in the way are asked about along FromAngle(heading) every frame, given or not.
    #[test]
    fn drive_0x007a8c20_names_the_heading_for_the_creatures_in_the_way_each_frame() {
        let mut w = World::default();
        let c = controlled_member(&mut w);
        first_run(&mut w, c, steer(120.0, false));
        let mut f = crate::scripting::delivery::functions(&mut w);
        let step = crate::ai::drive::drive(&mut f.game, c, Mover::Stopping).unwrap();
        assert!(step.apply.is_none());
        assert_eq!(step.direction, Vec3::from_angle(120.0).xy());
    }

    /// 0x007A8F50..0x007A8F89: idle with nothing given ends the drive with success and replans; idle but given (it was set
    /// moving) goes on.
    #[test]
    fn drive_0x007a8c20_ends_when_the_controller_is_idle_and_nothing_was_given() {
        let mut w = World::default();
        let c = controlled_member(&mut w);
        first_run(&mut w, c, steer(0.0, false));
        steer_drive(&mut w, c, 0.0, steer(10.0, false));
        let mut f = crate::scripting::delivery::functions(&mut w);
        let given = crate::ai::drive::drive(&mut f.game, c, Mover::Idle).unwrap();
        assert!(given.apply.is_some() && !given.ended);
        assert!(!w.finished(c));
        w.party_state.follow.timer = -1.0;
        let mut f = crate::scripting::delivery::functions(&mut w);
        let last = crate::ai::drive::drive(&mut f.game, c, Mover::Idle).unwrap();
        assert!(last.apply.is_none() && last.ended);
        assert!(w.finished(c), "a success: finished, ended at the next step");
        assert_eq!(w.party_state.follow.timer, replanned_timer());
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert!(
            crate::ai::drive::drive(&mut f.game, c, Mover::Idle).is_none(),
            "a finished drive runs no more"
        );
    }

    #[test]
    fn a_turn_past_ninety_degrees_flips_the_formation_side() {
        let mut world = World::default();
        let a = creature(&mut world);
        world.party_state.follow.since_flip = 10.0;
        steer_drive(&mut world, a, 0.0, steer(60.0, false));
        assert!(!world.party_state.follow.swapped);
        steer_drive(&mut world, a, 0.0, steer(120.0, false));
        assert!(world.party_state.follow.swapped);
    }

    /// 0x00763C19..0x00763C42: with `DisableMovement` (57) down the axes are zero, whatever inputs 0 and 1 hold.
    #[test]
    fn analog_axes_are_zero_while_movement_is_disabled() {
        assert_eq!(analog_axes(true, 0.5, -1.0), Vec3::ZERO);
        assert_eq!(analog_axes(true, 3.0, 7.0), Vec3::ZERO);
        assert_eq!(analog_axes(true, 0.0, 0.0), Vec3::ZERO);
    }

    /// 0x00763C58..0x00763C78: x is input 0's value, y input 1's, as given: not scaled, clamped or normalized.
    #[test]
    fn analog_axes_take_the_lateral_and_forward_values_as_given() {
        assert_eq!(analog_axes(false, 0.5, -1.0), Vec3::new(0.5, -1.0, 0.0));
        assert_eq!(analog_axes(false, 0.1, 0.2), Vec3::new(0.1, 0.2, 0.0));
        assert_eq!(
            analog_axes(false, 3.0, 4.0),
            Vec3::new(3.0, 4.0, 0.0),
            "not clamped or normalized"
        );
        assert_eq!(analog_axes(false, -2.0, 0.0), Vec3::new(-2.0, 0.0, 0.0));
    }

    /// 0x00763C29: z is 0, disabled or not.
    #[test]
    fn analog_axes_have_no_height() {
        assert_eq!(analog_axes(false, 1.0, 1.0).z, 0.0);
        assert_eq!(analog_axes(true, 1.0, 1.0).z, 0.0);
    }

    /// The keys come first: the analog axes steer only while no key does, and never while movement is disabled
    /// (0x00763CD0, 0x00763C10).
    #[test]
    fn the_analog_axes_steer_only_where_no_key_does() {
        let stick = analog_axes(false, 0.5, -1.0);
        assert_eq!(steering_input(Vec3::ZERO, stick), Vec3::new(0.5, -1.0, 0.0));
        assert_eq!(
            steering_input(Vec3::new(0.0, 1.0, 0.0), stick),
            Vec3::new(0.0, 1.0, 0.0)
        );
        assert_eq!(steering_input(Vec3::ZERO, analog_axes(true, 0.5, -1.0)), Vec3::ZERO);
    }

    /// 0x00763E71..0x00763F0B: the act button without free look and a mouse x not 0, or input 26 or 27.
    #[test]
    fn the_camera_is_turned_by_the_act_button_and_mouse_or_its_keys() {
        assert!(turning_camera(true, false, 1, false, false));
        assert!(turning_camera(true, false, -3, false, false));
        assert!(!turning_camera(true, false, 0, false, false), "no mouse x");
        assert!(!turning_camera(true, true, 1, false, false), "free look");
        assert!(!turning_camera(false, false, 1, false, false), "no act button");
        assert!(turning_camera(false, true, 0, true, false));
        assert!(turning_camera(false, true, 0, false, true));
        assert!(!turning_camera(false, false, 0, false, false));
    }

    /// 0x006A22D0 from 0x006ADF5F: a creature with no command is given a turn (0x29) to the angle's way (-sin a, cos a, 0).
    #[test]
    fn turn_to_angle_queues_a_turn_where_there_is_no_command() {
        let (mut w, c) = turn_world();
        let mut f = crate::scripting::delivery::functions(&mut w);
        crate::ai::drive::turn_to_angle(&mut f.game, c, 30.0);
        let o = w.get(c).unwrap();
        assert_eq!(o.commands.len(), 1);
        assert_eq!(o.commands[0].kind, crate::game::commands::TURN);
        assert!(
            near(o.commands[0].vectors[0], camera_way(30.0)),
            "{:?}",
            o.commands[0].vectors
        );
    }

    /// 0x006ADF31..0x006ADEFF: behind a head that is not a turn, a queued turn takes the new way, and nothing is queued.
    #[test]
    fn turn_to_angle_re_aims_a_queued_turn() {
        let (mut w, c) = turn_world();
        let o = w.get_mut(c).unwrap();
        o.commands.push_back(crate::game::commands::CommandData {
            kind: crate::game::commands::WAIT,
            ..Default::default()
        });
        o.commands.push_back(crate::game::commands::command_turn(0.0));
        let mut f = crate::scripting::delivery::functions(&mut w);
        crate::ai::drive::turn_to_angle(&mut f.game, c, -45.0);
        let o = w.get(c).unwrap();
        assert_eq!(o.commands.len(), 2);
        assert_eq!(o.commands[1].kind, crate::game::commands::TURN);
        assert!(near(o.commands[1].vectors[0], camera_way(-45.0)));
    }

    /// 0x006ADEA3..0x006ADF56 then 0x006A2307: a turn under way is not re-aimed (its sub-action is 0x2A, not 0x28), and
    /// with a command under way no turn is queued.
    #[test]
    fn turn_to_angle_leaves_a_turn_under_way_and_a_busy_creature() {
        let (mut w, c) = turn_world();
        let first = crate::game::commands::command_turn(0.0);
        w.get_mut(c).unwrap().current = Some(first.clone());
        let mut f = crate::scripting::delivery::functions(&mut w);
        crate::ai::drive::turn_to_angle(&mut f.game, c, 90.0);
        let o = w.get(c).unwrap();
        assert!(o.commands.is_empty());
        assert_eq!(o.current.as_ref().map(|q| q.vectors.clone()), Some(first.vectors));

        let (mut w, c) = turn_world();
        w.get_mut(c).unwrap().current = Some(crate::game::commands::CommandData {
            kind: crate::game::commands::WAIT,
            ..Default::default()
        });
        let mut f = crate::scripting::delivery::functions(&mut w);
        crate::ai::drive::turn_to_angle(&mut f.game, c, 90.0);
        let o = w.get(c).unwrap();
        assert!(o.commands.is_empty());
        assert_eq!(o.current.as_ref().map(|q| q.kind), Some(crate::game::commands::WAIT));
    }

    /// 0x006ADEA3: the test is of the command under way (+0x2DC), so a turn queued first with none begun is the queue's
    /// first turn (0x006ADF35) and takes the new way.
    #[test]
    fn turn_to_angle_re_aims_a_turn_queued_first_with_none_begun() {
        let (mut w, c) = turn_world();
        w.get_mut(c)
            .unwrap()
            .commands
            .push_back(crate::game::commands::command_turn(0.0));
        let mut f = crate::scripting::delivery::functions(&mut w);
        crate::ai::drive::turn_to_angle(&mut f.game, c, 90.0);
        let o = w.get(c).unwrap();
        assert_eq!(o.commands.len(), 1);
        assert!(near(o.commands[0].vectors[0], camera_way(90.0)));
    }

    fn wait() -> crate::game::commands::CommandData {
        crate::game::commands::CommandData {
            kind: crate::game::commands::WAIT,
            ..Default::default()
        }
    }

    /// 0x006ADE40..0x006ADE99, 0x006ADEFF: the way a queued turn takes is `Vector3::FromAngle` of the angle, to the bit:
    /// (-sin a, cos a, 0), so 90 degrees is about (-1, 0, 0).
    #[test]
    fn turn_to_angle_re_aims_to_from_angle_of_the_angle() {
        for angle in [0.0f32, 90.0, -135.0, 180.0] {
            let (mut w, c) = turn_world();
            let o = w.get_mut(c).unwrap();
            o.commands.push_back(wait());
            o.commands.push_back(crate::game::commands::command_turn(10.0));
            crate::ai::drive::turn_to_angle(&mut crate::scripting::delivery::functions(&mut w).game, c, angle);
            assert_eq!(
                w.get(c).unwrap().commands[1].vectors[0],
                Vec3::from_angle(angle),
                "angle {angle}"
            );
        }
        let west = Vec3::from_angle(90.0);
        assert!((west.x + 1.0).abs() < 1e-5 && west.y.abs() < 1e-5 && west.z == 0.0);
    }

    /// 0x006ADF31..0x006ADF3F: the search stops at the first queued turn; a later one keeps its way.
    #[test]
    fn turn_to_angle_re_aims_only_the_first_queued_turn() {
        let (mut w, c) = turn_world();
        let later = crate::game::commands::command_turn(20.0);
        let o = w.get_mut(c).unwrap();
        o.commands.push_back(wait());
        o.commands.push_back(crate::game::commands::command_turn(10.0));
        o.commands.push_back(later.clone());
        crate::ai::drive::turn_to_angle(&mut crate::scripting::delivery::functions(&mut w).game, c, 60.0);
        let o = w.get(c).unwrap();
        assert_eq!(o.commands.len(), 3);
        assert_eq!(o.commands[0].kind, crate::game::commands::WAIT);
        assert_eq!(o.commands[1].vectors[0], Vec3::from_angle(60.0));
        assert_eq!(o.commands[2], later);
    }

    /// 0x006ADEA3 then 0x006ADF31..0x006ADEFF: behind a command under way that is not a turn, the queued turn takes the
    /// way; the command under way is untouched and nothing is queued.
    #[test]
    fn turn_to_angle_re_aims_a_turn_behind_a_command_under_way() {
        let (mut w, c) = turn_world();
        let o = w.get_mut(c).unwrap();
        o.current = Some(wait());
        o.commands.push_back(crate::game::commands::command_turn(10.0));
        crate::ai::drive::turn_to_angle(&mut crate::scripting::delivery::functions(&mut w).game, c, -45.0);
        let o = w.get(c).unwrap();
        assert_eq!(o.current, Some(wait()));
        assert_eq!(o.commands.len(), 1);
        assert_eq!(o.commands[0].vectors[0], Vec3::from_angle(-45.0));
    }

    /// 0x006ADEA3..0x006ADEF4 then 0x006ADF5F: a turn under way has no 0x28 sub-action, so `QueueTurnCommand` is called,
    /// and with a command under way it queues nothing: the turn under way and a turn queued behind it keep their ways.
    #[test]
    fn turn_to_angle_leaves_a_turn_under_way_and_the_turns_behind_it() {
        let (mut w, c) = turn_world();
        let running = crate::game::commands::command_turn(0.0);
        let queued = crate::game::commands::command_turn(10.0);
        let o = w.get_mut(c).unwrap();
        o.current = Some(running.clone());
        o.commands.push_back(queued.clone());
        crate::ai::drive::turn_to_angle(&mut crate::scripting::delivery::functions(&mut w).game, c, 90.0);
        let o = w.get(c).unwrap();
        assert_eq!(o.current, Some(running));
        assert_eq!(o.commands.len(), 1);
        assert_eq!(o.commands[0], queued);
    }

    /// 0x006ADF2F/0x006ADF54 to 0x006ADF56, then 0x006A2307: a command under way that is not a turn and no turn queued:
    /// `QueueTurnCommand` queues nothing, and the commands are as they were.
    #[test]
    fn turn_to_angle_queues_nothing_behind_a_command_under_way_without_a_turn() {
        let (mut w, c) = turn_world();
        let o = w.get_mut(c).unwrap();
        o.current = Some(wait());
        o.commands.push_back(wait());
        crate::ai::drive::turn_to_angle(&mut crate::scripting::delivery::functions(&mut w).game, c, 30.0);
        let o = w.get(c).unwrap();
        assert_eq!(o.current, Some(wait()));
        assert_eq!(o.commands.len(), 1);
        assert_eq!(o.commands[0], wait());
    }

    #[test]
    fn the_idle_turn_is_past_ninety_degrees() {
        assert!(!turns_to_camera(0.0, 90.0));
        assert!(turns_to_camera(0.0, 91.0));
        assert!(!turns_to_camera(170.0, -170.0));
        assert!(turns_to_camera(-100.0, 100.0));
        assert!(turns_to_camera(0.0, -179.0));
    }

    /// 0x006A2307: a creature with a command under way is given no turn, and the answer is false.
    #[test]
    fn queue_turn_command_queues_nothing_for_a_busy_creature() {
        let (mut w, c) = turn_world();
        let wait = crate::game::commands::CommandData {
            kind: crate::game::commands::WAIT,
            ..Default::default()
        };
        w.get_mut(c).unwrap().current = Some(wait.clone());
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert!(!crate::ai::drive::queue_turn_command(&mut f.game, c, 30.0));
        let o = w.get(c).unwrap();
        assert!(o.commands.is_empty());
        assert_eq!(o.current.as_ref(), Some(&wait));
    }

    /// 0x006A2307 reads the command under way alone (`GetCurrentCommandType` 0x0073C600): a command queued and not begun
    /// does not stop the turn, which is queued behind it.
    #[test]
    fn queue_turn_command_queues_a_turn_behind_a_command_queued_and_not_begun() {
        let (mut w, c) = turn_world();
        let wait = crate::game::commands::CommandData {
            kind: crate::game::commands::WAIT,
            ..Default::default()
        };
        w.get_mut(c).unwrap().commands.push_back(wait);
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert!(crate::ai::drive::queue_turn_command(&mut f.game, c, 30.0));
        let kinds: Vec<i32> = w.get(c).unwrap().commands.iter().map(|q| q.kind).collect();
        assert_eq!(kinds, [crate::game::commands::WAIT, crate::game::commands::TURN]);
    }

    /// 0x006A23AA, 0x006A23C5: a creature with no command is given one turn (0x29), and the answer is true.
    #[test]
    fn queue_turn_command_queues_one_turn_for_an_idle_creature() {
        let (mut w, c) = turn_world();
        let mut f = crate::scripting::delivery::functions(&mut w);
        assert!(crate::ai::drive::queue_turn_command(&mut f.game, c, 30.0));
        let o = w.get(c).unwrap();
        assert_eq!(o.commands.len(), 1);
        assert_eq!(o.commands[0].kind, crate::game::commands::TURN);
        // The turn waits in the queue: none is under way until the creature's step starts it.
        assert_eq!(crate::game::commands::current_command_type(&w, c), 0);
    }

    /// 0x006A230D..0x006A238C: vector 0 is `FromAngle` of the engine angle worked inline: the negated angle times the
    /// double at 0x00AF14C0 rounded to a float, its sine and cosine each rounded to a float, z 0. No other datum.
    #[test]
    fn queue_turn_command_aims_the_turn_at_the_angles_way() {
        for angle in [0.0f32, 30.0, 90.0, -135.0, 180.0] {
            let (mut w, c) = turn_world();
            let mut f = crate::scripting::delivery::functions(&mut w);
            assert!(crate::ai::drive::queue_turn_command(&mut f.game, c, angle));
            let radians = (-f64::from(angle) * crate::math::angle::RADIANS_PER_DEGREE) as f32;
            let (s, co) = f64::from(radians).sin_cos();
            let way = Vec3::new(s as f32, co as f32, 0.0);
            let turn = &w.get(c).unwrap().commands[0];
            assert_eq!(turn.vectors, [way], "angle {angle}");
            assert!(near(way, camera_way(angle)), "(-sin a, cos a, 0) at {angle}");
            assert!(turn.ints.is_empty() && turn.floats.is_empty() && turn.objects.is_empty());
            assert!(turn.location.is_none());
        }
        let (mut w, c) = turn_world();
        let mut f = crate::scripting::delivery::functions(&mut w);
        crate::ai::drive::queue_turn_command(&mut f.game, c, 0.0);
        assert_eq!(w.get(c).unwrap().commands[0].vectors, [Vec3::Y]);
    }

    /// 0x006A23B9, 0x006A23C0: the turn is not static and not the player's, queued with override -1 as the only command.
    #[test]
    fn queue_turn_command_queues_a_plain_engine_turn() {
        let (mut w, c) = turn_world();
        let mut f = crate::scripting::delivery::functions(&mut w);
        crate::ai::drive::queue_turn_command(&mut f.game, c, -45.0);
        let o = w.get(c).unwrap();
        assert_eq!(o.commands.len(), 1);
        let turn = &o.commands[0];
        assert!(!turn.is_static);
        assert!(!turn.player_issued);
        assert_ne!(turn.id, 0, "QueueCommand numbers it");
    }

    /// 0x006ADF5F: `TurnToAngle` hands its angle to `QueueTurnCommand`, so its queued turn is the same one, to the bit.
    #[test]
    fn turn_to_angle_queues_what_queue_turn_command_does() {
        let (mut a, c) = turn_world();
        crate::ai::drive::turn_to_angle(&mut crate::scripting::delivery::functions(&mut a).game, c, 30.0);
        let (mut b, d) = turn_world();
        crate::ai::drive::queue_turn_command(&mut crate::scripting::delivery::functions(&mut b).game, d, 30.0);
        assert_eq!(
            a.get(c).unwrap().commands[0].vectors,
            b.get(d).unwrap().commands[0].vectors
        );
        assert_eq!(a.get(c).unwrap().commands[0].vectors, [Vec3::from_angle(30.0)]);
    }

    fn turn_world() -> (crate::world::World, u32) {
        let mut w = crate::world::World::default();
        let area = w.add(
            crate::world::state::object::ObjectType::Area,
            "a",
            "a",
            w.module(),
            Vec3::ZERO,
        );
        let c = w.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            area,
            Vec3::ZERO,
        );
        (w, c)
    }

    fn camera_way(angle: f32) -> Vec3 {
        let a = angle.to_radians();
        Vec3::new(-a.sin(), a.cos(), 0.0)
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        let d = a - b;
        d.x.abs() < 1e-5 && d.y.abs() < 1e-5 && d.z.abs() < 1e-5
    }

    /// 0x00763FD7..0x00764008: past 90 degrees with the mover not idle (+0xB20) the latch is set again, and the creature is
    /// turned once it stands.
    #[test]
    fn the_camera_latch_waits_for_the_creature_to_stand() {
        let mut latch = true;
        assert!(!camera_latch(&mut latch, false, false, true, true));
        assert!(latch);
        assert!(camera_latch(&mut latch, false, false, true, false));
        assert!(!latch);
    }

    /// 0x00763E5B..0x00763E6E: `s_steeringReset` set clears the latch and turns nothing, whatever else holds.
    #[test]
    fn the_steering_reset_clears_the_latch_and_turns_nothing() {
        let mut latch = true;
        assert!(!camera_latch(&mut latch, true, false, true, false));
        assert!(!latch);
        let mut latch = false;
        assert!(!camera_latch(&mut latch, true, true, true, false));
        assert!(!latch, "turning does not set it either");
    }

    /// 0x0070AB00 sets `s_steeringReset` (0x00C371B8) and nothing clears it: every update after it, a camera turned then let
    /// go with a standing leader past 90 degrees turns nothing, where the same updates without the flag turn the leader.
    #[test]
    fn the_flagged_steering_reset_keeps_every_later_update_from_turning() {
        let frames = [
            (true, true, false),
            (false, true, true),
            (false, true, false),
            (true, true, false),
            (false, true, false),
        ];
        let mut latch = false;
        for &(turning, past, moving) in &frames {
            assert!(!camera_latch(&mut latch, true, turning, past, moving));
            assert!(!latch);
        }
        let mut latch = false;
        let turns = frames
            .iter()
            .filter(|&&(turning, past, moving)| camera_latch(&mut latch, false, turning, past, moving))
            .count();
        assert_eq!(
            turns, 2,
            "unflagged, the leader turns as each camera turn ends with it standing"
        );
    }

    /// 0x00763F0D..0x00764008: while the camera is turned the latch is set and nothing is turned.
    #[test]
    fn turning_the_camera_sets_the_latch() {
        let mut latch = false;
        assert!(!camera_latch(&mut latch, false, true, true, false));
        assert!(latch);
        assert!(!camera_latch(&mut latch, false, true, true, false));
        assert!(latch);
    }

    /// 0x00763F24, 0x00763F2D, 0x00763FCA..0x00763FD5: not turning with the latch clear does nothing; with it set the latch
    /// is cleared, and within 90 degrees, or with a NaN angle, nothing is turned and it stays cleared.
    #[test]
    fn the_latch_ending_within_ninety_degrees_turns_nothing() {
        let mut latch = false;
        assert!(!camera_latch(&mut latch, false, false, true, false));
        assert!(!latch, "no latch, no turn");
        assert!(!turns_to_camera(0.0, IDLE_TURN), "90 degrees itself is within");
        assert!(turns_to_camera(0.0, IDLE_TURN + 1.0));
        assert!(
            !turns_to_camera(170.0, -170.0),
            "the difference is wrapped: 20 degrees apart"
        );
        assert!(!turns_to_camera(0.0, f32::NAN));
        assert!(!turns_to_camera(f32::NAN, 0.0));
        let mut latch = true;
        assert!(!camera_latch(&mut latch, false, false, false, false));
        assert!(!latch);
        let mut latch = true;
        assert!(!camera_latch(&mut latch, false, false, false, true));
        assert!(!latch, "a moving creature within 90 degrees does not set it again");
    }
}
