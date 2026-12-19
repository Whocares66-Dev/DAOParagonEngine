//! The keys' drive, as the exe runs it: the command the steering queues or refreshes, and the sub-action that gives the
//! movement controller its direction each frame.
//!
//! Read in DAOrigins.exe (GOG); the address library's names (CSSubActionHandler::Drive ID 19880, Commands::DriveStart
//! 17709):
//! - `PlayerSteering::ApplySteering` 0x007636A0 ends in `CCCreature::SteerDrive` 0x006ADCF0 (heading, facing, yaw,
//!   run), where the steering changed or the creature is not driven (the host's side: paragon's movement/steer.rs).
//!   SteerDrive flips the formation's side when the creature's facing is more than 90 degrees from the heading
//!   (`FlipFormationSide`), then either refreshes the drive already under way in place (the current command is of type
//!   0x21 and holds a drive sub-action: its floats 0 to 2 are set, its flag 1 the run, its flag 2 "refreshed") or
//!   queues a new drive command, `CCCreature::QueueDriveCommand` 0x006A21C0.
//! - `QueueDriveCommand` makes command 0x21 (commands.gda row 33, "Drive": AddBehavior and AddBehaviorSelf both 2, a
//!   hard clear) with the creature's position as vector 0, floats (heading, facing, yaw), flag 0 clear ("set up") and
//!   flag 1 the run (the decompile names it `playerIssued`; `Drive` reads it into `SetMoving`), the record's +0x10 set
//!   (a player's command: the engine raises PLAYER_COMMAND_ADDED, `player_issued` here), and `QueueCommand` 0x0073CD10
//!   at the back, override -1.
//! - `Commands::DriveStart` (0x00745870) adds sub-action 16 and records the weapon mode in integer 2.
//!   Steering refreshes this copy, leaving the original command intact.
//! - `CSSubActionHandler::Drive` (0x007A8C20) runs during the creature's command step.

use crate::ai::movement::{Motion, creature_stamps};
use crate::game::Game;

pub mod steering;

use crate::game::approach;
use crate::game::carry_out::{Answer, CommandHost, Entry, StepCx, SubAction};
use crate::game::combat::modal;
use crate::game::commands;
use crate::game::commands::{CommandData, FLAG_RUN, INVALID_DATA};
use crate::game::data_arrays::DataArrays;
use crate::game::party::follow;
use crate::game::party::selection;
use crate::math::angle::{HALF_TURN, wrap_degrees};
use crate::math::{Vec2, Vec3};
use crate::world::World;

pub use crate::game::commands::DRIVE;

/// commands.gda row 33's AddBehavior and AddBehaviorSelf: a hard clear before the drive is queued.
pub const ADD_BEHAVIOUR: i32 = 2;

/// The data's float indices (`CDataArrays::SetFloat` 0 to 2 of `QueueDriveCommand`; the third, the yaw, `Drive` never
/// reads).
const HEADING: usize = 0;
const FACING: usize = 1;
/// The data's flag 0: the sub-action's set-up has run (`Drive` sets it at 0x007A8DC2's block).
pub(crate) const FLAG_STARTED: usize = 0;
/// The data's flag 2: a refresh the sub-action has yet to take (`SteerDrive` sets it, `Drive` clears it).
pub(crate) const FLAG_REFRESHED: usize = 2;

/// What the steering gives `SteerDrive`: angles in the engine's degrees (0 along +y, counter-clockwise).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Steer {
    pub heading: f32,
    pub facing: f32,
    pub yaw: f32,
    pub run: bool,
}

/// How far the creature's facing may be from the heading before the formation changes its side, degrees (the float at
/// 0x00B00618, compared at 0x006ADD35; the same float as [`IDLE_TURN`]).
pub const FLIP_SIDE_ANGLE: f32 = 90.0;

/// `CCCreature::SteerDrive` (0x006ADCF0). `creature_facing` is the creature's own, in engine degrees (`ToAngle` of its
/// orientation +0x130, 0x006ADD0F). It is wrapped into 0 to 360 (`Angle::Wrap(facing, 0, [0x00AF2670])`, 0x006ADD17:
/// the range the steering's heading is in, [`steering::STEERING_WRAP_MIN`] and [`steering::STEERING_WRAP_MAX`]). Where
/// its plain difference from the heading, not wrapped again, is more than [`FLIP_SIDE_ANGLE`] (so 350 and 10 are 340
/// apart), the party's formation changes its side (`CCParty::FlipFormationSide` 0x0062EB50, rate-limited as
/// [`crate::game::party::follow::flip_sides`] is). Then the command begun is asked: the record at +0x2DC, which holds
/// the command `StartNextCommand` (0x0073C7D0) popped off the queue (+0x2CC) and its sub-actions (+0xC), and is null
/// with none begun, whatever is queued (`StepCommands` 0x0073D35A). Where it is a drive (0x21, 0x006ADD64), the drive
/// sub-action it holds (type 0x10 with its data, 0x006ADD94) is refreshed in place: floats 0 to 2 the heading, facing
/// and yaw, flag 1 the run, flag 2 set (0x006ADDBD to 0x006ADE05). A drive begun that holds none (one that has finished
/// and waits to be ended) takes nothing, and the steering of that frame is lost, as the exe's is (0x006ADDB5). Where no
/// command is begun or the one begun is not a drive (0x006ADD5E, 0x006ADD68), a new drive is queued at the back with
/// the table's hard clear (`QueueDriveCommand` 0x006A21C0, 0x006ADE33): a drive queued and not yet begun is cleared by
/// it and replaced.
pub fn steer_drive(world: &mut World, object: u32, creature_facing: f32, steer: Steer) {
    steer_formation(&mut world.party_state_mut().follow, creature_facing, steer);
    let Some(orders) = world.orders_mut(object) else { return };
    if orders.current.as_ref().is_some_and(|c| c.kind == DRIVE) {
        if let Some(step) = orders
            .sub_actions
            .entries_mut()
            .iter_mut()
            .find(|e| matches!(e.action, SubAction::Drive))
        {
            let data = &mut step.record.data;
            data.set_float(HEADING, steer.heading);
            data.set_float(FACING, steer.facing);
            data.set_float(2, steer.yaw);
            data.set_flag(FLAG_RUN, i32::from(steer.run));
            data.set_flag(FLAG_REFRESHED, 1);
        }
        return;
    }
    let Some(place) = world.place(object) else { return };
    let command = CommandData {
        kind: DRIVE,
        vectors: vec![place.position],
        floats: vec![steer.heading, steer.facing, steer.yaw],
        flags: vec![false, steer.run],
        player_issued: true,
        ..CommandData::default()
    };
    commands::queue::queue_command_back(world, object, command, ADD_BEHAVIOUR);
}

/// Update the party formation for a creature's steering heading.
fn steer_formation(state: &mut follow::FollowState, creature_facing: f32, steer: Steer) {
    let facing = wrap_degrees(
        creature_facing,
        steering::STEERING_WRAP_MIN,
        steering::STEERING_WRAP_MAX,
    );
    if (facing - steer.heading).abs() > FLIP_SIDE_ANGLE {
        follow::flip_formation(state);
    }
}

/// `CSCommandHandler::GetMovementMode` (0x00745250) for the drive (command type 0x21, one of the six the handler's
/// `Initialize` 0x00747480 lists: 0x12, 0x14, 0x16, 0x15, 0x1F, 0x21; any other type gets 0): 1 (draw) in combat, else
/// the creature's template `WeaponsDrawn` (`CCCombatData` +0x0A) decides, 1 where it is set and 2 (sheathe) where not.
/// `Commands::DriveStart` (0x00745870) stores it as the command's integer 2, `Drive` hands it to `SetWeaponState`.
pub fn movement_mode(fighting: bool, template_drawn: bool) -> i32 {
    // 0x00745250: in combat `return 1`, else `2 - (CombatData +0x0A != 0)`.
    if fighting { 1 } else { 2 - i32::from(template_drawn) }
}

/// [`movement_mode`] of a creature as it stands: whether it is in combat, and its template's `WeaponsDrawn`
/// ([`crate::game::combat::combat_data::CombatData::keeps_weapons_drawn`]). The starts of the listed types ask it
/// (`Commands::DriveStart` 0x00745870, `Commands::MoveToPointsStart` 0x007457C0) and store it as their sub-action's
/// integer 2.
pub fn creature_movement_mode(world: &World, object: u32) -> i32 {
    let template = world.creature(object).is_some_and(|o| o.combat.keeps_weapons_drawn());
    movement_mode(approach::is_in_combat(world, object), template)
}

/// The data's integer that holds the weapon-state mode (`SetInteger(2, ..)` at 0x007458EA), which `Drive` hands to
/// `SetWeaponState` at its first run.
pub const MOVEMENT_MODE: usize = 2;

/// `Commands::DriveStart` (0x00745870) copies the order (call to `CDataArrays`'s copy
/// constructor 0x00A5B4A0 at 0x007458C9), then sets weapon mode on sub-action 16 alone.
/// Its record holds the live input, including across saves.
pub(crate) fn drive_start(world: &World, object: u32, command: &CommandData) -> Entry {
    let mut step = Entry::giving_way(SubAction::Drive);
    step.record.data = command.to_saved().data;
    step.record
        .data
        .set_int(MOVEMENT_MODE, creature_movement_mode(world, object));
    step
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Apply {
    pub direction: Vec2,
    pub facing: Vec2,
    pub run: bool,
}

/// `CSSubActionHandler::Drive` (0x007A8C20). Steering only queues or refreshes the command.
/// It may be cancelled before the creature's turn, in which case it neither lifts the obstacle
/// nor cancels modal abilities or pushes other creatures out of the way.
pub(crate) fn drive<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, live: &mut DataArrays) -> Answer {
    use crate::ai::strafe;
    let object = cx.object;
    let game = &mut cx.game;
    if commands::queue::move_blocked_by_hold_position(game.world, game.tables, object) {
        return Answer::Failed(crate::game::combat::ability::DISABLED);
    }
    if game.world.area(object).is_none() {
        return Answer::Failed(INVALID_DATA);
    }
    // GetParty (0x006A2CC0) reads the player's party even for an outsider.
    let controlled = selection::controlled(game.world.party_state()) == object;
    let started = live.is_flag_set(FLAG_STARTED);
    let steer = controlled && (!started || live.is_flag_set(FLAG_REFRESHED) || host.parts().1.motion == Motion::Moving);
    let heading = live.floats().get(HEADING).copied().unwrap_or(0.0);
    let facing = live.floats().get(FACING).copied().unwrap_or(heading);
    let run = live.is_flag_set(FLAG_RUN);
    let at = host.here();
    live.set_flag(FLAG_REFRESHED, 0);
    if !started {
        live.set_flag(FLAG_STARTED, 1);
        let mode = live.ints().get(MOVEMENT_MODE).copied().unwrap_or(0);
        creature_stamps::lift_obstacle(game.world, object); // 0x007A8DD8
        host.set_weapon_state(game.world, object, mode);
        modal::cancel_auto_modals(game, object);
        follow::replan(game.world);
    }
    let direction = Vec3::from_angle(heading);
    if steer {
        let facing = Vec3::from_angle(facing);
        // SetDesiredDirection (0x007A23C0), SetDesiredFacing and SetMoving, in the Drive call at 0x007A8E5F.
        host.controller_mut().give_drive(&Apply {
            direction: direction.xy(),
            facing: facing.xy(),
            run,
        });
        // IsWithinCombatApproachRange uses a point just ahead, testing the facing (0x007A8EEC).
        let target = strafe::within_approach_range(
            game.world,
            game.tables,
            object,
            at + facing * strafe::DRIVE_AHEAD,
            true,
            host.parts().1.move_target.is_some(),
        );
        host.controller_mut().take_move_target(target);
    }
    // Probe along the heading even while stopping (0x007A8F3A).
    crate::ai::in_way::step(
        game,
        object,
        at,
        direction,
        false,
        false,
        None,
        &approach::is_in_combat,
        &|w, a, b| host.views(w, a, b),
    );
    live.set_vector(0, at);
    if host.parts().1.motion != Motion::Idle {
        return Answer::GoingOn;
    }
    follow::replan(game.world);
    creature_stamps::place_current_obstacle(game.world, game.tables, object, Some(Motion::Idle)); // 0x007A8F74
    host.controller_mut().clear_move_target();
    Answer::Done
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

/// The creature standing turns to the camera's way when it faces farther than this from it, degrees (0x00B00618, the
/// float [`FLIP_SIDE_ANGLE`] is).
pub const IDLE_TURN: f32 = FLIP_SIDE_ANGLE;

/// A length above this runs (0x007636A0's test of +0x20).
pub const RUN_LENGTH: f32 = 0.95;

/// Whether a steering of this length (before it was normalized) runs.
pub fn runs(length: f32) -> bool {
    length > RUN_LENGTH
}

/// Whether a standing creature facing `facing` is turned to the camera's way `camera` (both engine degrees).
pub fn turns_to_camera(camera: f32, facing: f32) -> bool {
    wrap_degrees(camera - facing, -HALF_TURN, HALF_TURN).abs() > IDLE_TURN
}

/// Whether the player turns the camera this frame (0x00763CD0, 0x00763E71..0x00763F0B): the act button (input 14) down
/// without free look (25) and the mouse's x (input 11's `IntValue`) not 0, or `MoveCameraLeft` (26) or
/// `MoveCameraRight` (27) down.
pub fn turning_camera(act: bool, free_look: bool, mouse_x: i32, camera_left: bool, camera_right: bool) -> bool {
    (act && !free_look && mouse_x != 0) || camera_left || camera_right
}

/// `CCCreature::TurnToAngle` (0x006ADE40): the creature turned to the engine angle `angle` (degrees), the way given as
/// `Vector3::FromAngle` (-sin a, cos a, 0; the `FSINCOS` at 0x006ADE71). A turn it already has takes the new way
/// instead of a second one being queued: where the command under way (the `CurrentActionQueue`'s first word, +0x2DC) is
/// none or not a turn (0x29, 0x006ADEA3), the first queued turn (the list +0x2CC, 0x006ADF35) has its vector 0 set
/// (`SetVector(0)`, 0x006ADEFF). Where a turn is under way, the exe looks among its sub-actions for a 0x28
/// (0x006ADED4); a turn runs a 0x2A (`TurnStart` 0x00742200), so none is found and nothing is turned. Else
/// [`queue_turn_command`] (0x006A22D0, CALL 0x006ADF5F).
pub fn turn_to_angle(game: &mut Game<'_>, o: u32, angle: f32) {
    let way = Vec3::from_angle(angle);
    let Some(object) = game.world.orders_mut(o) else {
        return;
    };
    let turning = object.current.as_ref().is_some_and(|c| c.kind == commands::TURN);
    if !turning && let Some(queued) = object.commands.iter_mut().find(|c| c.kind == commands::TURN) {
        match queued.vectors.first_mut() {
            Some(v) => *v = way,
            None => queued.vectors.push(way),
        }
        return;
    }
    queue_turn_command(game, o, angle);
}

/// `CCCreature::QueueTurnCommand` (0x006A22D0): where the creature has no command (`GetCurrentCommandType` 0x0073C600
/// is 0, 0x006A2307), a turn (0x29, commands.gda's row 41, `SetType` at 0x006A23AA) queued at the back with override -1
/// (`QueueCommand` 0x0073CD10, 0x006A23C0), not static (+0xC zeroed at 0x006A23B9). Its one datum is vector 0, the
/// engine angle's way: `Vector3::FromAngle(angle)` worked inline (the negated angle times the double at 0x00AF14C0
/// rounded to a float, `FSINCOS` at 0x006A2330, so (-sin a, cos a, 0)). Whether it queued one is its answer.
pub fn queue_turn_command(game: &mut Game<'_>, o: u32, angle: f32) -> bool {
    if commands::current_command_type(game.world, o) != 0 {
        return false;
    }
    let command = CommandData {
        kind: commands::TURN,
        vectors: vec![Vec3::from_angle(angle)],
        ..CommandData::default()
    };
    commands::queue::queue_new_command(game, o, command, -1, false);
    true
}

/// The latch of the player's camera turning (0x00763CD0, +0x3E), this frame: whether the creature is turned to the
/// camera's way now. With `GameModeExplore::s_steeringReset` (0x00C371B8) set, the latch cleared and no turn
/// (0x00763E64). Set while `turning`; once not, cleared, and with the facing `past` 90 degrees either the turn (when
/// the creature is not `moving`) or the latch set again, to ask next frame (the mover's state +0xB20 not 0). Left out,
/// as nothing reaches them: the exe's second test of the creature's slot 0x1D0 (dead, 0x00763FE0), which
/// `PlayerSteering::Update` (0x00764150) has already made before it calls this, as `drive_leader` has; and its return
/// for no controlled creature or no camera (0x00763F48, 0x00763F50), both of which `drive_leader` holds while it runs.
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
    use crate::game::carry_out::tests::Bare;
    use crate::game::combat::combat_data::CombatState;
    use crate::world::state::object::ObjectType;

    /// `CSSubActionHandler::Drive` (0x007A8C20:3121-3129) sets `move_target` unconditionally, regardless of
    /// `host.strafes()`. It steers the party's controlled creature alone (`ControlledCreatureId`, :3091), so the driven
    /// creature is the selection; its attack target stands ahead along the facing, inside the approach range of both
    /// the creature and the point [`strafe::DRIVE_AHEAD`](crate::ai::strafe::DRIVE_AHEAD) in front of it.
    #[test]
    fn drive_sets_move_target_without_strafes_gate() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let foe = w.add(ObjectType::Creature, "foe", "foe", area, Vec3::new(0.0, 1.0, 0.0));
        w.set_dead_for_test(c, false);
        w.set_dead_for_test(foe, false);
        w.creature_data_mut(c).combat.set_state(CombatState::InCombat);
        w.creature_data_mut(c).combat.set_attack_target(Some(foe));
        w.party_state_mut().selection.put(&[c]);

        let mut host = Bare::default();
        assert!(!host.strafes);
        let mut live = DataArrays::default();
        live.set_flag(FLAG_REFRESHED, 1);
        live.set_float(HEADING, 0.0);
        live.set_float(FACING, 0.0);

        let mut f = crate::scripting::delivery::functions(&mut w);
        let mut cx = StepCx {
            game: &mut f.game,
            ctx: crate::ai::move_update::PathContext {
                scene: None,
                focus: None,
            },
            object: c,
            now: 0.0,
            frame_ms: 50.0,
            update_ms: 50.0,
        };
        assert_eq!(drive(&mut cx, &mut host, &mut live), Answer::GoingOn);
        assert_eq!(host.controller.move_target, Some(foe));
    }
}
