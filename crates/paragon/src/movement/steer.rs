//! The player's steering over the leader (`PlayerSteering`, #337): `drive_leader`, which reads the keys and the camera and
//! drives the leader by core's rules ([`paragon_core::drive::steering`]: `ReadInput` 0x00763A00, `UpdateDirection`
//! 0x00763CD0, `LimitTurnRate` 0x00763850, `ApplySteering` 0x007636A0), and what it gives the movement controller.
//!
//! `UpdateDirection` also latches the player's camera turning (the act button with the mouse moving, or A or D); when it
//! ends and the creature stands, with no command and no move (the mover's state +0xB20 is 0, `GetCurrentCommandType`
//! 0x0073C600 is 0), and faces more than 90 degrees (0x00B00618) from the camera's way, it is turned to that way by command
//! 0x29 (0x006ADE40 → 0x006A22D0).

use paragon_core::input::tables::NumberedInput;
use crate::vector::{ToCore, ToGlam};
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use paragon_core::drive::steering::{PlayerSteering, read_direction, read_input};
use paragon_core::drive::{camera_latch, turn_to_angle, turning_camera, turns_to_camera};

/// The camera's way as the steering takes it, degrees (`Vector3::ToAngle` 0x004EE570 of its level forward).
fn camera_angle(yaw: f32) -> f32 {
    paragon_core::camera::flat_forward(yaw).extend(0.0).to_angle()
}

/// W, S, Q and E (`RunCharacter*`, inputs 2 to 5) drive the leader relative to the camera, as the game's keys do (steer.rs:
/// `PlayerSteering` 0x00764150): a walk a step ahead each frame along the steering's direction, what it was doing cleared as
/// the keys go down. The steering's read (0x00763A00): forward with `RunCharacterForward` or `LookAndRunForward` (input
/// 6, both mouse buttons), and with the act button held (input 14) `MoveCameraLeft`/`Right` (A, D) strafing as Q and E;
/// each way counts 1.0 when the party runs, else 0.5, the direction is normalized and eased (360 degrees a second, a turn of
/// 100 degrees or more at once) and a length above 0.95 runs. When the player stops turning the camera (the act button with
/// the mouse moving, or A or D) and the leader stands with no command, facing more than 90 degrees from the camera's way, it
/// is turned to it by command 0x29 (0x00763CD0, 0x006ADE40).
/// While `FreeLookMode` (25) is down the heading stays on the camera's yaw as last taken (`ApplySteering` 0x007636A0, its
/// +0x30): the camera turns and the walk doesn't; no default binding gives it a key (`ResetKeys` 0x006EA9F0), but a player's
/// KeyBindings.ini can. The latch (0x00763CD0, +0x3E) is set while the act button is down without 25 and the mouse's x
/// (input 11) has moved this frame, or while A or D is down; once neither holds, it is cleared, and past 90 degrees the
/// creature turns if it stands with no command. While it is moving (+0xB20 not 0) the latch stays, to ask again.
/// The drive (`ApplySteering` 0x007636A0 to `CCCreature::SteerDrive` 0x006ADCF0, which queues or refreshes the drive command,
/// 0x21, `QueueDriveCommand` 0x006A21C0; its sub-action 16, `CSSubActionHandler::Drive` 0x007A8C20: each frame it gives the
/// controller the desired direction and facing and `SetMoving(run)`, and ends when the controller is idle again) is core's
/// `drive` module, called from here: the command queued or refreshed in place, the sub-action stepped each frame, the
/// controller given its direction ([`give`]) as `StepPosition` takes it. The keys let go is `StopMoving` ([`stop_drive`]).
/// The keys let go: `PlayerSteering::Update` (0x00764150), its steering gone to nothing while the creature is driven (+0xB24),
/// calls `StopMoving` (0x00763810), which asks the movement controller for state 3 (`SetState(3)` when it is neither 0 nor
/// 3): the controller's own stop, with the stop clip a run names and the pause to follow, the drive's sub-action (0x007A8C20)
/// ending when the controller is idle again. Here that is [`Walker::stop`], the one place that drops a walk and asks for the
/// stop, so the controller never keeps a state with no path. A way ahead that cannot be walked is met by the capsule
/// controller as any step is (`StepPosition`), the drive going on against it as the exe's does.
fn stop_drive(walker: &mut crate::world::level::Walker) {
    walker.stop_movement(true);
}

/// `PlayerSteering::StopIfNoInput` (0x00763C90, from `GameModeExplore::OnPausedChanged` 0x0070B950, call at 0x0070B96F when the game goes on): a
/// creature that is driven (+0xB24 is 1) with the steering's kept direction zero is stopped. The direction is the one the
/// last update kept, not the keys now: during a pause none ran.
pub fn stop_if_no_input(walker: &mut crate::world::level::Walker, kept: paragon_core::math::Vec3) {
    if PlayerSteering::ends_drive(kept, walker.driven) {
        stop_drive(walker);
    }
}

// `GameModeExplore::UpdatePlayerSteering` (0x0070BE60, from the mode's update at 0x00713161): `PlayerSteering::Update` for the controlled
// creature, nothing without one.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(crate) fn drive_leader(
    (mouse, inputs, buttons): (
        Res<ButtonInput<MouseButton>>,
        Res<crate::input::Inputs>,
        Res<crate::input::controls::MouseButtons>,
    ),
    motion: Res<AccumulatedMouseMotion>,
    time: Res<Time>,
    clock: Res<Time<Virtual>>,
    mut game: ResMut<crate::camera::GameCamera>,
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
    mut world: ResMut<crate::scripting::ScriptWorld>,
    // The controlled creature's clips, for the draw or sheathe over the legs a drive's first run asks.
    mut stances: Query<
        (&mut crate::scripting::performer::Performer, &mut AnimationPlayer),
        With<crate::movement::follow::Controlled>,
    >,
    install: Option<Res<crate::world::level::Install>>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut walkers: Query<
        (
            &Transform,
            &mut crate::world::level::Walker,
            Option<&crate::scripting::ScriptObject>,
        ),
        // #34: the controlled creature (follow.rs), not the hero alone.
        With<crate::movement::follow::Controlled>,
    >,
    // What the steering keeps (+0x10 to +0x38, +0x25), and whether the camera was being turned (+0x3E).
    mut kept: Local<PlayerSteering>,
    mut turning_camera: Local<bool>,
    // Whether the game was paused when the steering last ran (`GameModeExplore::OnPausedChanged`, 0x0070B96F).
    mut was_paused: Local<bool>,
    // `GameModeExplore::s_steeringReset` (0x00C371B8): set by `FlagSteeringReset` (0x0070AB00, from `RetargetCamera` 0x0070BDF0,
    // from `Explore::Enter` 0x0070E820), which nothing clears: from the first time explore is entered (combat's enter calls
    // it too) `UpdateDirection` leaves the camera-turn latch alone and never turns a standing leader to the camera's way.
    mut steering_reset: Local<bool>,
) {
    if !game.is_on() {
        return;
    }
    let Ok((at, mut walker, object)) = walkers.single_mut() else {
        return;
    };
    // A conversation takes the creature from the keys: the explore mode's steering does not run, and a drive left going would
    // step on for ever (it has no path to end). INFERRED (#169): stopped as the keys let go (`StopMoving`); what the exe's
    // conversation start does to a driven mover (its command cancels the drive command, +0xB24 stays) is not read.
    if dialogue.is_playing() {
        if walker.driven {
            stop_drive(&mut walker);
        }
        return;
    }
    // `GameModeExplore::Update` runs `UpdatePlayerSteering` only where `CClientExoApp` byte +0x100 is 0 (the test at 0x0071314E,
    // the jump at 0x00713155): that byte is `SetWorldClocksStopped`'s (0x005D5540), set by a script cutscene's enter and by a pause.
    if world.0.world_held() {
        return;
    }
    // The explore mode updates no steering in a pause; the game going on again, `StopIfNoInput` (0x00763C90).
    let paused = clock.is_paused();
    if paused {
        *was_paused = true;
        return;
    }
    if std::mem::take(&mut *was_paused) {
        stop_if_no_input(&mut walker, kept.direction);
    }
    // `PlayerSteering::Update` (0x00764150) does nothing for a creature whose virtual 0x1D0 answers (a dead one: the same
    // test `UpdateMovement` 0x006BB890 makes), neither the keys nor the camera's latch.
    if let Some(object) = object
        && world.0.creature_dead(object.0)
    {
        return;
    }
    if world.0.interface.game_mode.is_explore_or_combat() {
        *steering_reset = true;
    }
    let free_look = inputs.is_down(NumberedInput::FreeLookMode);
    // The act button is the camera's CameraControlMode (input 14), which the explore and combat modes' groups allow alone.
    let look = world.0.interface.game_mode.is_explore_or_combat() && mouse.pressed(buttons.act);
    let down = |input| inputs.is_down(input);
    let driving = [
        down(NumberedInput::MoveCharacterForward) || down(NumberedInput::LookAndRunForward),
        down(NumberedInput::MoveCharacterBackward),
        down(NumberedInput::MoveCharacterRight) || (look && down(NumberedInput::MoveCameraRight)),
        down(NumberedInput::MoveCharacterLeft) || (look && down(NumberedInput::MoveCameraLeft)),
    ];
    // `ReadInput` (0x00763A00) reads nothing for a creature whose effects' flags have bit 0 (`Effect_DisableMovement`) or bit 7
    // (`Effect_DisableInput`) set (`GetEffectsFlags` 0x00A64740), whatever keys are down.
    let disabled = object.is_some_and(|o| {
        let data = install
            .as_deref()
            .map(|i| crate::scripting::install_data::InstallData::new(&i.0, None));
        paragon_core::effects_flags(&world.0, data.as_ref().map(|d| d as &dyn paragon_core::Data), o.0) & 0x81 != 0
    });
    let wanted = if disabled {
        paragon_core::math::Vec3::ZERO
    } else {
        read_input(driving, world.0.party_state.run)
    };
    let (unit, length) = read_direction(wanted, &mut game.trail);
    let direction = kept.limit_turn_rate(unit, time.delta_secs());
    kept.keep_direction(direction, length);
    // The camera's way and the player's turning of it (0x00763CD0): when that ends with the leader standing, past 90 degrees
    // from the camera's way, the leader turns to it. With `s_steeringReset` set (the first explore enter, for good) the latch
    // is cleared and the function returns before all of that.
    let camera = camera_angle(game.yaw());
    let turning = self::turning_camera(
        look,
        free_look,
        motion.delta.x.round() as i32,
        down(NumberedInput::MoveCameraLeft),
        down(NumberedInput::MoveCameraRight),
    );
    // The latch asks the creature's mover state (+0xB20, 0x00763CD0 at its `*(this_00 + 0xb20) == 0` test), nothing else.
    let moving = mover_of(&walker) != paragon_core::drive::Mover::Idle;
    let past = turns_to_camera(camera, walker.facing());
    let turn = camera_latch(&mut turning_camera, *steering_reset, turning, past, moving);
    if turn {
        match object {
            Some(object) => {
                let data = install
                    .as_ref()
                    .map(|i| crate::scripting::install_data::InstallData::new(&i.0, None));
                let mut f = paragon_core::Functions::new(&mut world.0);
                f.data = data.as_ref().map(|d| d as &dyn paragon_core::Data);
                turn_to_angle(&mut f, object.0, camera);
            }
            None => walker.turning = Some(paragon_core::math::Vec3::from_angle(camera)),
        }
    }
    if direction == paragon_core::math::Vec3::ZERO {
        if PlayerSteering::ends_drive(direction, walker.driven) {
            stop_drive(&mut walker);
        }
    } else {
        // `ApplySteering` (0x007636A0): the heading is the steering's direction turned by the camera's yaw (taken unless free look
        // holds the last), the facing the heading (S is a way 180 degrees from the camera's, never a backward walk), and the
        // drive is asked for again when anything the steering keeps changed (the direction, its length, the yaw, the heading) or
        // the creature is not driven (+0xB24); else the drive goes on as it was given. The gait is a length above 0.95 (the run
        // flag), so a toggle of run and walk with a key held asks again too.
        let yaw = (!free_look).then(|| camera_angle(game.yaw()));
        if let Some(steer) = kept.apply_steering(yaw, walker.driven) {
            match object {
                Some(object) => {
                    // `SteerDrive` (0x006ADCF0) refreshes the drive under way or queues one: core's `drive`. A queued drive
                    // is begun at once when the creature has nothing under way, as the commands' step would.
                    paragon_core::drive::steer_drive(&mut world.0, object.0, walker.facing(), steer);
                    if world.0.get(object.0).is_some_and(|o| o.current.is_none()) {
                        world.0.start_next(object.0);
                    }
                }
                // No script object (a level shown alone): the controller is given the drive directly.
                None => give(
                    &mut walker,
                    &paragon_core::drive::Apply {
                        direction: paragon_core::math::Vec3::from_angle(steer.heading).xy(),
                        facing: paragon_core::math::Vec3::from_angle(steer.heading).xy(),
                        run: steer.run,
                    },
                ),
            }
        }
    }
    kept.changed = false;
    let Some(object) = object else { return };
    // `CSSubActionHandler::Drive` (0x007A8C20), each frame the creature's current command is a drive.
    let data = install
        .as_deref()
        .map(|install| crate::scripting::install_data::InstallData::new(&install.0, None));
    // `IsInCombat` (0x006A2580) as the move update asks it of the creatures in the way, CALL 0x007A959B in 0x007A9130.
    let in_combat = |w: &paragon_core::World, o: u32| paragon_core::approach::is_in_combat(w, o); // CALL 0x007A959B
    let now = crate::scripting::creature_clock(&world);
    let mut f = paragon_core::Functions::new(&mut world.0);
    if let Some(data) = data.as_ref() {
        f.data = Some(data);
    }
    let Some(step) = paragon_core::drive::drive(&mut f, object.0, mover_of(&walker)) else {
        return;
    };
    // `Drive`'s first run (0x007A8DC2): `SetWeaponState` (0x007A4F90) with the command's mode and its overlay set: a creature out
    // of combat whose template does not have its weapons drawn sheathes them over the legs as the walk begins; one in combat
    // or whose template draws takes them out. `CheckModalAbilities` follows (core's `step`).
    if let Some(mode) = step.weapon_mode
        && let Ok((mut performer, mut player)) = stances.single_mut()
    {
        crate::scripting::performer::set_weapon_state(f.world, &mut performer, &mut player, object.0, mode, now);
    }
    if let Some(apply) = &step.apply {
        give(&mut walker, apply);
    }
    // `Drive` (0x007A8C20, 0x007A8F3A) asks 0x007A3810 about the creatures in the way of its direction each frame: a party
    // member there is pushed aside (a move to a safe spot beside the line), as for a move's walk (`in_way::judge`).
    paragon_core::in_way::drive(
        &mut f,
        object.0,
        at.translation.core(),
        step.direction.extend(0.0),
        &in_combat,
        &|w, a, b| ground.as_deref().is_none_or(|g| g.views(w, a, b)),
    );
    // `Drive` (0x007A8EF9), where it gave the direction, asks whether the creature takes its attack target as its move target:
    // the point a tenth of a metre ahead along its facing, the facing checked (`IsWithinCombatApproachRange` 0x006A8380); else
    // it clears it. Only a creature with the strafe clips takes one.
    if let Some(apply) = &step.apply {
        let ahead = at.translation + apply.facing.glam().extend(0.0) * paragon_core::strafe::DRIVE_AHEAD;
        walker.move_target = walker.strafe.and_then(|_| {
            paragon_core::strafe::within_approach_range(&f, object.0, ahead.core(), true, walker.move_target.is_some())
        });
    }
    if step.ended {
        walker.move_target = None;
    }
}

/// What the drive gives the movement controller (`SetDesiredDirection` 0x007A23C0, `SetMoving` 0x007A8E7E, +0xB24 set at
/// 0x007A8E77): its direction, the gait, and the creature driven. The path of a click or a script the keys cut is dropped
/// (`StopMovement`, 0x006A9430). The desired facing (`SetDesiredFacing` 0x00A638B0) is the walk's own turn toward its way
/// (walk.rs): INFERRED (#169), a standing creature's turn to the heading before it sets off is not the controller's.
fn give(walker: &mut crate::world::level::Walker, apply: &paragon_core::drive::Apply) {
    let direction = apply.direction;
    walker.running = apply.run;
    if !walker.driven || walker.desired != Some(direction) {
        walker.path.clear();
        walker.next = 0;
    }
    walker.desired = Some(direction);
    // `Drive` gives the controller its direction (`SetDesiredDirection` 0x007A23C0, +0x7C) and its facing
    // (`SetDesiredFacing` 0x00A638B0, +0x8C).
    walker.move_dir = direction;
    walker.desired_facing = apply.facing;
    walker.driven = true;
}

/// The controller's state as the drive reads it (the creature's +0xB20): a drive given and not yet stepped (the walk system
/// takes the controller to its first state next) counts as moving, as `SetMoving` makes it at once.
fn mover_of(walker: &crate::world::level::Walker) -> paragon_core::drive::Mover {
    use paragon_core::movement::Motion;
    use paragon_core::drive::Mover;
    match walker.motion {
        Motion::Idle if walker.is_walking() => Mover::Moving,
        Motion::Idle => Mover::Idle,
        Motion::Moving => Mover::Moving,
        Motion::Stopping => Mover::Stopping,
        Motion::Turning => Mover::Turning,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drive let go, or blocked, leaves the controller stopping with no path (state 3), not `Moving` with nothing to follow.
    #[test]
    fn a_drive_let_go_stops_through_the_controller() {
        use paragon_core::movement::Motion;
        let mut walker = crate::world::level::Walker {
            controller: paragon_core::movement::movement_controller::MovementController {
                motion: Motion::Moving,
                speed: 4.0,
                path: vec![paragon_core::math::Vec3::ZERO, paragon_core::math::Vec3::X],
                next: 1,
                ..Default::default()
            },
            ..Default::default()
        };
        stop_drive(&mut walker);
        assert!(walker.path.is_empty());
        assert_eq!(walker.motion, Motion::Stopping);
        assert_eq!(walker.speed, 0.0);
        assert!(walker.stop_pending);
    }

    fn driven_walker() -> crate::world::level::Walker {
        use paragon_core::movement::Motion;
        crate::world::level::Walker {
            controller: paragon_core::movement::movement_controller::MovementController {
                motion: Motion::Moving,
                speed: 4.0,
                path: vec![paragon_core::math::Vec3::ZERO, paragon_core::math::Vec3::X],
                next: 1,
                driven: true,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// A walk a click gave the creature is not the keys': with the steering nothing it goes on (it was stopped on master, by
    /// the frame the keys went up).
    #[test]
    fn a_click_walk_is_not_stopped_by_no_input() {
        use paragon_core::movement::Motion;
        let mut walker = driven_walker();
        walker.driven = false;
        stop_if_no_input(&mut walker, paragon_core::math::Vec3::ZERO);
        assert_eq!(walker.motion, Motion::Moving);
        assert_eq!(walker.path.len(), 2);
        assert!(!walker.stop_pending);
    }

    /// `StopIfNoInput` (0x00763C90): driven and a kept direction of zero stops; a kept direction does not.
    #[test]
    fn the_game_going_on_stops_a_drive_the_keys_let_go_in_the_pause() {
        use paragon_core::movement::Motion;
        let mut walker = driven_walker();
        stop_if_no_input(&mut walker, paragon_core::math::Vec3::Y);
        assert_eq!(walker.motion, Motion::Moving);
        stop_if_no_input(&mut walker, paragon_core::math::Vec3::ZERO);
        assert_eq!(walker.motion, Motion::Stopping);
        assert!(walker.path.is_empty());
        assert!(walker.stop_pending);
    }

    /// `SetState(0)` clears the drive (0x00A63854), the stop (state 3) does not: the flag outlives the stop clip.
    #[test]
    fn the_drive_ends_with_the_controllers_idle() {
        use paragon_core::movement::Motion;
        let mut walker = driven_walker();
        stop_drive(&mut walker);
        assert_eq!(walker.motion, Motion::Stopping);
        assert!(walker.driven, "still driven while it stops");
        walker.set_state(Motion::Idle);
        assert!(!walker.driven);
        // And a new state never sets it.
        walker.set_state(Motion::Moving);
        assert!(!walker.driven);
    }

    /// `PlayerSteering::Reset` (0x00763830): a driven creature stops, another is left as it is.
    #[test]
    fn reset_stops_only_a_driven_creature() {
        use paragon_core::movement::Motion;
        let mut walker = driven_walker();
        walker.reset_steering();
        assert_eq!(walker.motion, Motion::Stopping);
        let mut walking = driven_walker();
        walking.driven = false;
        walking.reset_steering();
        assert_eq!(walking.motion, Motion::Moving);
        assert_eq!(walking.path.len(), 2);
    }

    /// The drive has no path: it is its desired direction, dropped by the stop (state 3 steps nothing), and the controller with
    /// it only while driven.
    #[test]
    fn the_drive_is_a_direction_and_the_stop_drops_it() {
        let mut walker = crate::world::level::Walker {
            controller: paragon_core::movement::movement_controller::MovementController {
                driven: true,
                desired: Some(paragon_core::math::Vec2::Y),
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(walker.driving(), Some(paragon_core::math::Vec2::Y));
        assert!(walker.is_walking());
        stop_drive(&mut walker);
        assert_eq!(walker.driving(), None);
        assert!(!walker.is_walking());
        // A direction left with no drive (the controller idle) steps nothing.
        walker.desired = Some(paragon_core::math::Vec2::Y);
        walker.driven = false;
        assert_eq!(walker.driving(), None);
    }
}
