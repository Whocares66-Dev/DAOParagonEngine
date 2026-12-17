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
//! - Its start is `Commands::DriveStart` 0x00745870: for a creature, sub-action 16 with a copy of the command's data
//!   (and the weapon-state argument `CSCommandHandler::GetMovementMode` 0x00745250 as integer 2: [`drive_start`], whose
//!   mode [`drive`] hands on at the first run). The host keeps no list of sub-actions, so the command's own data stands
//!   for its sub-action's (`CommandData::floats` and `flags`).
//! - `CSSubActionHandler::Drive` 0x007A8C20, each frame: [`drive`].

use crate::game::Game;

pub mod steering;

use crate::game::approach;
use crate::game::combat::modal;
use crate::game::commands;
use crate::game::commands::{CommandData, FLAG_RUN, SUCCESSFUL};
use crate::game::party::follow;
use crate::game::party::membership;
use crate::game::party::selection;
use crate::math::angle::{HALF_TURN, wrap_degrees};
use crate::math::{Vec2, Vec3};
use crate::world::World;

/// script.ldf's COMMAND_TYPE for the drive, commands.gda's row 33 (0x21).
pub const DRIVE: i32 = 33;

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

/// The movement controller's state as the drive reads it (the creature's +0xB20): 0 idle, 1 or 2 moving, 3 stopping, 4
/// a standing turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mover {
    Idle,
    Moving,
    Stopping,
    Turning,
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
///
/// Left out: the sub-action list's walk for the first type-0x10 entry (0x006ADDA7), as `DriveStart` (0x00745870) adds
/// exactly one and the command's own data stands for it here (the module doc); and `GetParty`'s null (0x005D57C6), as
/// the one caller (`PlayerSteering::ApplySteering` 0x007636A0) steers the controlled creature, which a game without a
/// party does not have.
pub fn steer_drive(world: &mut World, object: u32, creature_facing: f32, steer: Steer) {
    steer_formation(&mut world.party_state_mut().follow, creature_facing, steer);
    if let Some(command) = world.orders_mut(object).and_then(|orders| steer_orders(orders, steer)) {
        commands::queue::queue_command_back(world, object, command, ADD_BEHAVIOUR);
    }
}

/// Update the party formation for a creature's steering heading.
pub fn steer_formation(state: &mut follow::FollowState, creature_facing: f32, steer: Steer) {
    let facing = wrap_degrees(
        creature_facing,
        steering::STEERING_WRAP_MIN,
        steering::STEERING_WRAP_MAX,
    );
    if (facing - steer.heading).abs() > FLIP_SIDE_ANGLE {
        follow::flip_formation(state);
    }
}

/// Refresh the drive in progress, or return a drive command to queue with [`ADD_BEHAVIOUR`].
/// A finished drive absorbs steering until its command ends.
pub fn steer_orders(orders: &mut commands::queue::Orders, steer: Steer) -> Option<CommandData> {
    if let Some(c) = orders.current.as_mut().filter(|c| c.kind == DRIVE) {
        if !orders.sub_actions.is_empty() {
            c.floats = vec![steer.heading, steer.facing, steer.yaw];
            c.set_flag(FLAG_RUN, steer.run);
            c.set_flag(FLAG_REFRESHED, true);
        }
        return None;
    }
    let mut command = CommandData {
        kind: DRIVE,
        floats: vec![steer.heading, steer.facing, steer.yaw],
        ..CommandData::default()
    };
    command.set_flag(FLAG_STARTED, false);
    command.set_flag(FLAG_RUN, steer.run);
    command.player_issued = true;
    Some(command)
}

/// What a frame's drive asks of the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    /// The direction of the heading (`FromAngle`), which the creatures in its way are asked about every frame
    /// (0x007A8F3A).
    pub direction: Vec2,
    /// The controller's desired direction and facing and whether it runs, to be given it (`SetDesiredDirection`
    /// 0x007A23C0, `SetDesiredFacing`, `SetMoving`): where the drive sets them, as it does the frame it is refreshed or
    /// first run and while the controller moves; the controlled creature's alone where the party has it. With them the
    /// creature is driven (+0xB24) and takes its move target (0x007A8EF9: the host's strafe rule).
    pub apply: Option<Apply>,
    /// The drive ended this frame: the controller was idle (the command completes with success).
    pub ended: bool,
    /// The first run's weapon state (`SetWeaponState` 0x007A4F90 with its overlay set, 0x007A8DC2's block): the mode
    /// [`movement_mode`] gave the command, 1 draws, 2 sheathes. The host plays the draw or sheathe over the legs.
    pub weapon_mode: Option<i32>,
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

/// `Commands::DriveStart` (0x00745870), for a creature (the start adds nothing for any other object: `starts_empty`):
/// sub-action 16 with a copy of the command's data, its integer [`MOVEMENT_MODE`] the creature's
/// `CSCommandHandler::GetMovementMode` (0x00745250, CALL at 0x007458E0) of the drive as it is begun:
/// [`creature_movement_mode`]. The command's own data stands for the sub-action's (the module doc), so the mode is
/// written into it.
///
/// Left out: the copy's allocation and its null (`operator_new(0x20)` 0x007458AB, the JZ at 0x007458C1), as the data is
/// a value here; and the copy itself (`CDataArrays_copy` 0x00A5B4A0, CALL 0x007458C9), as no list of sub-actions is
/// kept and `SteerDrive`'s refresh and `Drive`'s reads both go to the command's one record.
pub fn drive_start(world: &World, object: u32, command: &mut CommandData) {
    command.set_int(MOVEMENT_MODE, creature_movement_mode(world, object));
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Apply {
    pub direction: Vec2,
    pub facing: Vec2,
    pub run: bool,
}

/// A drive that still has a sub-action to run, whether player-controlled or left stopping.
pub fn live_drive(orders: &commands::queue::Orders) -> Option<&CommandData> {
    orders
        .current
        .as_ref()
        .filter(|c| c.kind == DRIVE && !orders.sub_actions.is_empty())
}

/// `CSSubActionHandler::Drive` (0x007A8C20), for the creature whose current command is a drive under way; none
/// otherwise.
/// - A creature whose moves are held back (`MoveBlockedByHoldPosition` 0x007A2AE0, at 0x007A8C89:
///   [`commands::queue::move_blocked_by_hold_position`]; the drive's row has `RespectHoldPosition` 0, so for it only
///   the effects' bit 0 holds) fails the command with -8.
/// - The direction is given on a refresh (flag 2, cleared here), the first run (flag 0 clear: it is set, the modes
///   whose AutoCancel has bit 0 are switched off, the party asked to replan) and each frame the controller is moving
///   (state 1 or 2), where the creature is not in a party or is its controlled one.
/// - The command ends with success when the controller is idle (state 0) and was not just set moving, the party asked
///   to replan again (0x007A8FBC).
///
/// The first run (flag 0 clear) also calls `SetWeaponState` (0x007A8E06) with the command's mode ([`movement_mode`])
/// and its overlay set, before `CheckModalAbilities` ([`Step::weapon_mode`] for the host's draw or sheathe over the
/// legs). Hand-off to paragon-agent-2's `RequestPath` port: `MovementPath::LiftObstacle` and `PlaceObstacle` (the walk
/// grid's own stamps are the host's). The vector 0 write of the position is never read by anything.
pub fn drive(
    game: &mut Game<'_>,
    object: u32,
    mover: Mover,
    at: Vec3,
    view: &dyn Fn(&World, u32, u32) -> bool,
) -> Option<Step> {
    let live = live_drive(game.world.orders(object)?)?;
    let tables = game.tables;
    if commands::queue::move_blocked_by_hold_position(game.world, tables, object) {
        game.world
            .complete(tables, object, crate::game::combat::ability::DISABLED);
        return None;
    }
    let started = live.flag(FLAG_STARTED);
    let refreshed = live.flag(FLAG_REFRESHED);
    let in_party = membership::in_party(game.world, object);
    let mut apply = refreshed || !started || matches!(mover, Mover::Moving);
    if in_party {
        apply &= selection::controlled(game.world.party_state()) == object;
    }
    let weapon_mode = (!started).then(|| live.ints.get(MOVEMENT_MODE).copied().unwrap_or(0));
    let heading = live.floats.get(HEADING).copied().unwrap_or(0.0);
    let facing = live.floats.get(FACING).copied().unwrap_or(heading);
    let direction = Vec3::from_angle(heading).xy();
    let apply = apply.then(|| Apply {
        direction,
        facing: Vec3::from_angle(facing).xy(),
        run: live.flag(FLAG_RUN),
    });
    if let Some(c) = game.world.orders_mut(object).and_then(|o| o.current.as_mut()) {
        c.set_flag(FLAG_REFRESHED, false);
        c.set_flag(FLAG_STARTED, true);
    }
    if !started {
        modal::cancel_auto_modals(game, object);
        if in_party {
            follow::replan(game.world);
        }
    }
    // Probe along the heading every frame, including while stopping (0x007A8F3A).
    crate::ai::in_way::step(
        game,
        object,
        at,
        direction.extend(0.0),
        false,
        false,
        None,
        &approach::is_in_combat,
        view,
    );
    // `SetMoving` (0x007A8E7E) has made the controller move in the same call where the direction was given.
    let ended = mover == Mover::Idle && apply.is_none();
    if ended {
        if in_party {
            follow::replan(game.world);
        }
        game.world.complete(tables, object, SUCCESSFUL);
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
