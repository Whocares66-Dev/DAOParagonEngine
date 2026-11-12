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
//!   engine raises PLAYER_COMMAND_ADDED, `FLAG_PLAYER` here), and `QueueCommand` 0x0073CD10 at the back, override -1.
//! - Its start is `Commands::DriveStart` 0x00745870: for a creature, sub-action 16 with a copy of the command's data (and the
//!   weapon-state argument `CSCommandHandler::GetMovementMode` 0x00745250 as integer 2: [`movement_mode`], which [`step`] asks at the
//!   first run). The host keeps no list of
//!   sub-actions, so the command's own data stands for its sub-action's (`CommandData::floats` and `flags`).
//! - `CSSubActionHandler::Drive` 0x007A8C20, each frame: [`step`].

use crate::commands::{CommandData, FLAG_PLAYER, FLAG_RUN, SUCCESSFUL};
use crate::vm::functions::Functions;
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

/// A frame's wrap of an angle into -180 to 180 (`Angle::Wrap`).
fn wrap(angle: f32) -> f32 {
    crate::angle::wrap_degrees(angle, -180.0, 180.0)
}

/// The unit direction of an engine angle (`Vector3::FromAngle`): (-sin, cos).
pub fn from_angle(degrees: f32) -> [f32; 2] {
    let a = degrees.to_radians();
    [-a.sin(), a.cos()]
}

/// `CCCreature::SteerDrive` (0x006ADCF0). `creature_facing` is the creature's own, in engine degrees (its orientation +0x130).
/// The party's formation changes its side when that is more than 90 degrees from the heading (`CCParty::FlipFormationSide`,
/// rate-limited as [`crate::party::follow::flip_sides`] is); then the drive under way is refreshed in place, or a new one is
/// queued at the back with the table's hard clear. A drive that has finished and waits to be ended holds no sub-action, so
/// the steering of that frame is lost, as the exe's is.
pub fn steer_drive(world: &mut World, object: u32, creature_facing: f32, steer: Steer) {
    if (wrap(creature_facing) - steer.heading).abs() > 90.0 {
        crate::party::follow::flip_sides(world);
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
    command.set_flag(FLAG_PLAYER, true);
    crate::commands::queue::queue_command_back(world, object, command, ADD_BEHAVIOUR);
}

/// What a frame's drive asks of the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    /// The direction of the heading (`FromAngle`), which the creatures in its way are asked about every frame (0x007A8F3A).
    pub direction: [f32; 2],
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Apply {
    pub direction: [f32; 2],
    pub facing: [f32; 2],
    pub run: bool,
}

/// `CSSubActionHandler::Drive` (0x007A8C20), for the creature whose current command is a drive under way; none otherwise.
/// - A creature whose moves are held back (`MoveBlockedByHoldPosition` 0x007A2AE0, at 0x007A8C89: [`crate::move_blocked_by_hold_position`];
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
pub fn drive(f: &mut Functions<'_>, object: u32, mover: Mover) -> Option<Step> {
    let live = f.world.under_way(object).filter(|c| c.kind == DRIVE)?.clone();
    if crate::commands::queue::move_blocked_by_hold_position(f.world, f.data, object) {
        f.world.complete(object, crate::combat::ability::DISABLED);
        return None;
    }
    let started = live.flag(FLAG_STARTED);
    let refreshed = live.flag(FLAG_REFRESHED);
    let mut apply = refreshed || !started || matches!(mover, Mover::Moving);
    if crate::party::in_party(f.world, object) {
        apply &= crate::party::controlled(f.world) == object;
    }
    if let Some(c) = f.world.get_mut(object).and_then(|o| o.current.as_mut()) {
        c.set_flag(FLAG_REFRESHED, false);
        c.set_flag(FLAG_STARTED, true);
    }
    let in_party = crate::party::in_party(f.world, object);
    let weapon_mode = (!started).then(|| {
        let template = f.world.get(object).is_some_and(|o| {
            o.state
                .get(crate::world::creature::TEMPLATE_DRAWN)
                .copied()
                .unwrap_or(0)
                != 0
        });
        movement_mode(crate::approach::is_in_combat(f.world, object), template)
    });
    if !started {
        f.cancel_auto_modals(object);
        if in_party {
            crate::party::follow::replan(f.world);
        }
    }
    let heading = live.floats.get(HEADING).copied().unwrap_or(0.0);
    let facing = live.floats.get(FACING).copied().unwrap_or(heading);
    let direction = from_angle(heading);
    let apply = apply.then(|| Apply {
        direction,
        facing: from_angle(facing),
        run: live.flag(FLAG_RUN),
    });
    // `SetMoving` (0x007A8E7E) has made the controller move in the same call where the direction was given.
    let ended = mover == Mover::Idle && apply.is_none();
    if ended {
        if in_party {
            crate::party::follow::replan(f.world);
        }
        f.world.complete(object, SUCCESSFUL);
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
pub fn analog_axes(movement_disabled: bool, lateral: f32, forward: f32) -> [f32; 3] {
    if movement_disabled {
        [0.0; 3]
    } else {
        [lateral, forward, 0.0]
    }
}

/// The direction the steering takes (`PlayerSteering::UpdateDirection` 0x00763CD0): what the keys give (`ReadInput`
/// 0x00763A00), and only where that is nothing, the analog axes ([`analog_axes`]).
pub fn steering_input(keys: [f32; 3], analog: [f32; 3]) -> [f32; 3] {
    if keys == [0.0; 3] { analog } else { keys }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{ObjectType, World};

    fn creature(world: &mut World) -> u32 {
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        world.add(ObjectType::Creature, "c", "c", area, [1.0, 2.0, 0.0])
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
        let _ = world.start_next(object);
    }

    #[test]
    fn a_drive_asked_again_refreshes_in_place_and_does_not_stack() {
        let mut world = World::default();
        let a = creature(&mut world);
        steer_drive(&mut world, a, 0.0, steer(10.0, false));
        steer_drive(&mut world, a, 0.0, steer(20.0, true));
        // Still queued, not current: the second hard-cleared the first and took its place.
        assert_eq!(world.get(a).unwrap().commands.len(), 1);
        assert!(
            world.get(a).unwrap().commands[0].flag(FLAG_PLAYER),
            "a player's command"
        );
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

    #[test]
    fn a_drive_gives_the_controller_its_heading_and_ends_when_it_is_idle() {
        let mut world = World::default();
        let a = creature(&mut world);
        steer_drive(&mut world, a, 0.0, steer(90.0, true));
        started(&mut world, a);
        let mut f = Functions::new(&mut world);
        // First run: the direction given though the controller is still idle (SetMoving is what makes it move), so no end.
        let first = drive(&mut f, a, Mover::Idle).unwrap();
        let apply = first.apply.expect("the first run gives the direction");
        assert!(
            (apply.direction[0] + 1.0).abs() < 1e-5 && apply.direction[1].abs() < 1e-5,
            "{apply:?}"
        );
        assert!(apply.run && !first.ended);
        // Moving: given again each frame; stopping: left alone.
        assert!(drive(&mut f, a, Mover::Moving).unwrap().apply.is_some());
        assert!(drive(&mut f, a, Mover::Stopping).unwrap().apply.is_none());
        // A refresh is taken even while stopping, once.
        let w: &mut World = f.world;
        steer_drive(w, a, 90.0, steer(0.0, false));
        let mut f = Functions::new(&mut world);
        let refreshed = drive(&mut f, a, Mover::Stopping).unwrap();
        assert!((refreshed.apply.unwrap().direction[1] - 1.0).abs() < 1e-5);
        assert!(drive(&mut f, a, Mover::Stopping).unwrap().apply.is_none());
        // Idle ends it with success.
        let last = drive(&mut f, a, Mover::Idle).unwrap();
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
        let mut f = Functions::new(&mut w);
        let first = drive(&mut f, c, Mover::Idle).expect("a drive");
        assert_eq!(first.weapon_mode, Some(2), "out of combat, no template draw: sheathe");
        let second = drive(&mut f, c, Mover::Moving).expect("a drive");
        assert_eq!(second.weapon_mode, None, "only the first run");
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

    /// The keys come first: the analog axes steer only while no key does, and never while movement is disabled
    /// (0x00763CD0, 0x00763C10).
    #[test]
    fn the_analog_axes_steer_only_where_no_key_does() {
        let stick = analog_axes(false, 0.5, -1.0);
        assert_eq!(steering_input([0.0; 3], stick), [0.5, -1.0, 0.0]);
        assert_eq!(steering_input([0.0, 1.0, 0.0], stick), [0.0, 1.0, 0.0]);
        assert_eq!(steering_input([0.0; 3], analog_axes(true, 0.5, -1.0)), [0.0; 3]);
    }
}
