//! The player's steering over the leader (`PlayerSteering`, #337): `drive_leader`, which reads the keys and the camera
//! and drives the leader by core's rules ([`paragon_core::ai::drive::steering`]: `ReadInput` 0x00763A00,
//! `UpdateDirection` 0x00763CD0, `LimitTurnRate` 0x00763850, `ApplySteering` 0x007636A0), and what it gives the
//! movement controller.
//!
//! `UpdateDirection` also latches the player's camera turning (the act button with the mouse moving, or A or D); when
//! it ends and the creature stands, with no command and no move (the mover's state +0xB20 is 0, `GetCurrentCommandType`
//! 0x0073C600 is 0), and faces more than 90 degrees (0x00B00618) from the camera's way, it is turned to that way by
//! command 0x29 (0x006ADE40 → 0x006A22D0).

use crate::scripting::rules;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::hero::Walker;
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use paragon_core::ai::drive::steering::{PlayerSteering, read_direction, read_input};
use paragon_core::ai::drive::{camera_latch, turn_to_angle, turning_camera, turns_to_camera};
use paragon_core::input::tables::NumberedInput;

/// The camera's way as the steering takes it, degrees (`Vector3::ToAngle` 0x004EE570 of its level forward: from the
/// pivot away from the camera, the yaw being the way from the pivot to the camera).
fn camera_angle(yaw: f32) -> f32 {
    paragon_core::math::Vec3::new(-yaw.cos(), -yaw.sin(), 0.0).to_angle()
}

/// W, S, Q and E (`RunCharacter*`, inputs 2 to 5) drive the leader relative to the camera, as the game's keys do
/// (steer.rs: `PlayerSteering` 0x00764150): a walk a step ahead each frame along the steering's direction, what it was
/// doing cleared as the keys go down. The steering's read (0x00763A00): forward with `RunCharacterForward` or
/// `LookAndRunForward` (input 6, both mouse buttons), and with the act button held (input 14) `MoveCameraLeft`/`Right`
/// (A, D) strafing as Q and E; each way counts 1.0 when the party runs, else 0.5, the direction is normalized and eased
/// (360 degrees a second, a turn of 100 degrees or more at once) and a length above 0.95 runs. When the player stops
/// turning the camera (the act button with the mouse moving, or A or D) and the leader stands with no command, facing
/// more than 90 degrees from the camera's way, it is turned to it by command 0x29 (0x00763CD0, 0x006ADE40). While
/// `FreeLookMode` (25) is down the heading stays on the camera's yaw as last taken (`ApplySteering` 0x007636A0, its
/// +0x30): the camera turns and the walk doesn't; no default binding gives it a key (`ResetKeys` 0x006EA9F0), but a
/// player's KeyBindings.ini can. The latch (0x00763CD0, +0x3E) is set while the act button is down without 25 and the
/// mouse's x (input 11) has moved this frame, or while A or D is down; once neither holds, it is cleared, and past 90
/// degrees the creature turns if it stands with no command. While it is moving (+0xB20 not 0) the latch stays, to ask
/// again. The drive (`ApplySteering` 0x007636A0 to `CCCreature::SteerDrive` 0x006ADCF0, which queues or refreshes the
/// drive command, 0x21, `QueueDriveCommand` 0x006A21C0; its sub-action 16, `CSSubActionHandler::Drive` 0x007A8C20: each
/// frame it gives the controller the desired direction and facing and `SetMoving(run)`, and ends when the controller is
/// idle again) is core's `drive` module, called from here: the command queued or refreshed in place, the sub-action
/// stepped each frame, the controller given its direction ([`give`]) as `StepPosition` takes it. The keys let go is
/// `StopMoving` ([`stop_drive`]). The keys let go: `PlayerSteering::Update` (0x00764150), its steering gone to nothing
/// while the creature is driven (+0xB24), calls `StopMoving` (0x00763810), which asks the movement controller for state
/// 3 (`SetState(3)` when it is neither 0 nor 3): the controller's own stop, with the stop clip a run names and the
/// pause to follow, the drive's sub-action (0x007A8C20) ending when the controller is idle again. Here that is core's
/// `stop_moving`, which also drops the drive's direction, so the controller never keeps a state with no way. A way
/// ahead that cannot be walked is met by the capsule controller as any step is (`StepPosition`), the drive going on
/// against it as the exe's does.
fn stop_drive(walker: &mut Walker) {
    walker.stop_moving();
}

/// What the steering reads of the app and writes to it: the buttons and keys, the mouse's motion, the clock, the
/// camera, the conversation, and the controlled creature (#34: follow.rs, not the hero alone) with the entity of its
/// clips, for the draw or sheathe over the legs a drive's first run asks.
#[derive(SystemParam)]
pub(crate) struct Steering<'w, 's> {
    mouse: Res<'w, ButtonInput<MouseButton>>,
    inputs: Res<'w, crate::input::Inputs>,
    buttons: Res<'w, crate::input::controls::MouseButtons>,
    motion: Res<'w, AccumulatedMouseMotion>,
    time: Res<'w, Time>,
    game: ResMut<'w, crate::camera::GameCamera>,
    dialogue: Res<'w, crate::conversation::dialogue::open_conversation::Dialogue>,
    walkers: Query<
        'w,
        's,
        (Entity, &'static Transform, Option<&'static crate::scripting::Draws>),
        (With<Walker>, With<crate::movement::follow::Controlled>),
    >,
    ids: Query<'w, 's, &'static paragon_core::world::state::object_table::ObjectId>,
    stances: Query<
        'w,
        's,
        Entity,
        (
            With<crate::scripting::performer::Performer>,
            With<AnimationPlayer>,
            With<crate::movement::follow::Controlled>,
        ),
    >,
}

// `GameModeExplore::UpdatePlayerSteering` (0x0070BE60, from the mode's update at 0x00713161): `PlayerSteering::Update`
// for the controlled creature, nothing without one. Exclusive: the drive is a rule over the whole world; the creature's
// walker is held out of the world for the update ([`rules::body_scope`]), what the steering reads of the app taken
// between the rules' calls.
pub(crate) fn drive_leader(
    world: &mut World,
    app: &mut SystemState<Steering>,
    // What the steering keeps (+0x10 to +0x38, +0x25), and whether the camera was being turned (+0x3E).
    mut kept: Local<PlayerSteering>,
    mut turning_camera: Local<bool>,
    // Whether the game was paused when the steering last ran (`GameModeExplore::OnPausedChanged`, 0x0070B96F).
    mut was_paused: Local<bool>,
    // `GameModeExplore::s_steeringReset` (0x00C371B8): set by `FlagSteeringReset` (0x0070AB00, from `RetargetCamera`
    // 0x0070BDF0, from `Explore::Enter` 0x0070E820), which nothing clears: from the first time explore is entered
    // (combat's enter calls it too) `UpdateDirection` leaves the camera-turn latch alone and never turns a standing
    // leader to the camera's way.
    mut steering_reset: Local<bool>,
) {
    if !rules::has_rules(world) {
        return;
    }
    let (entity, at, object, stance, playing) = {
        let Ok(scene) = app.get_mut(world) else {
            return;
        };
        if !scene.game.is_on() {
            return;
        }
        let Ok((entity, at, object)) = scene.walkers.single() else {
            return;
        };
        let stance = scene.stances.single().ok();
        (
            entity,
            at.translation,
            object.and_then(|o| scene.ids.get(o.0).ok()).map(|id| id.0),
            stance,
            scene.dialogue.is_playing(),
        )
    };
    rules::body_scope(world, entity, |world, walker: &mut Walker| {
        // A conversation takes the creature from the keys: the explore mode's steering does not run, and a drive left
        // going would step on for ever (it has no path to end). INFERRED (#169): stopped as the keys let go
        // (`StopMoving`); what the exe's conversation start does to a driven mover (its command cancels the drive
        // command, +0xB24 stays) is open on #169.
        if playing {
            if walker.driven {
                stop_drive(walker);
            }
            return;
        }
        let w = rules::rules(world);
        // `GameModeExplore::Update` runs `UpdatePlayerSteering` only where `CClientExoApp` byte +0x100 is 0 (the test
        // at 0x0071314E, the jump at 0x00713155): that byte is `SetWorldClocksStopped`'s (0x005D5540), set by a script
        // cutscene's enter and by a pause.
        if w.world_held() {
            return;
        }
        // The explore mode updates no steering in a pause; the game going on again, `StopIfNoInput` (0x00763C90).
        if w.paused() {
            *was_paused = true;
            return;
        }
        if std::mem::take(&mut *was_paused) {
            // `PlayerSteering::StopIfNoInput` (0x00763C90).
            walker.stop_if_no_input(kept.direction);
        }
        // `PlayerSteering::Update` (0x00764150) does nothing for a creature whose virtual 0x1D0 answers (a dead one:
        // the same test `UpdateMovement` 0x006BB890 makes), neither the keys nor the camera's latch.
        if let Some(object) = object
            && w.creature_dead(object)
        {
            return;
        }
        let explore_or_combat = w.game_mode_controller().mode().is_explore_or_combat();
        if explore_or_combat {
            *steering_reset = true;
        }
        let install = world
            .get_resource::<crate::world::level::Install>()
            .map(|i| i.0.clone());
        let data = install
            .as_deref()
            .map(|i| crate::scripting::install_data::InstallData::new(i, None));
        let tables = data.as_ref().map(|d| d as &dyn paragon_core::world::game::Data);
        // `ReadInput` (0x00763A00): the controlled creature's effects' flags (`GetEffectsFlags` 0x00A64740), none
        // without a script object; input 14 is the act button as `look` reads it.
        let flags = object.map_or(0, |o| paragon_core::game::effects::queries::effects_flags(w, tables, o));
        let run = w.party_state().run;
        let (direction, camera, yaw, turn) = {
            let Ok(mut scene) = app.get_mut(world) else {
                return;
            };
            let free_look = scene.inputs.is_down(NumberedInput::FreeLookMode);
            // The act button is the camera's CameraControlMode (input 14), which the explore and combat modes' groups
            // allow alone.
            let look = explore_or_combat && scene.mouse.pressed(scene.buttons.act);
            let inputs = &scene.inputs;
            let down = |input| inputs.is_down(input);
            let keys = |input| match input {
                NumberedInput::CameraControlMode => look,
                input => down(input),
            };
            let wanted = read_input(keys, run, flags);
            let (unit, length) = read_direction(wanted, &mut scene.game.rig.trail);
            let direction = kept.limit_turn_rate(unit, scene.time.delta_secs());
            kept.keep_direction(direction, length);
            // The camera's way and the player's turning of it (0x00763CD0): when that ends with the leader standing,
            // past 90 degrees from the camera's way, the leader turns to it. With `s_steeringReset` set (the first
            // explore enter, for good) the latch is cleared and the function returns before all of that.
            let camera = camera_angle(scene.game.yaw());
            let turning = self::turning_camera(
                look,
                free_look,
                scene.motion.delta.x.round() as i32,
                down(NumberedInput::MoveCameraLeft),
                down(NumberedInput::MoveCameraRight),
            );
            // The latch asks the creature's mover state (+0xB20, 0x00763CD0 at its `*(this_00 + 0xb20) == 0` test),
            // nothing else.
            let moving = walker.mover() != paragon_core::ai::drive::Mover::Idle;
            let past = turns_to_camera(camera, walker.facing());
            let turn = camera_latch(&mut turning_camera, *steering_reset, turning, past, moving);
            // The heading's yaw, the camera's unless free look holds the last (`ApplySteering` 0x007636A0).
            (direction, camera, (!free_look).then_some(camera), turn)
        };
        if turn {
            match object {
                Some(object) => {
                    let mut f = paragon_core::scripting::delivery::functions(rules::rules_mut(world));
                    f.game.tables = tables;
                    turn_to_angle(&mut f.game, object, camera);
                }
                None => walker.turning = Some(paragon_core::math::Vec3::from_angle(camera)),
            }
        }
        if direction == paragon_core::math::Vec3::ZERO {
            if PlayerSteering::update_ends_drive(direction, walker.driven, rules::rules(world).world_clocks_stopped()) {
                stop_drive(walker);
            }
        } else if let Some(steer) = kept.apply_steering(yaw, walker.driven) {
            // `ApplySteering` (0x007636A0): the heading is the steering's direction turned by the camera's yaw (taken
            // unless free look holds the last), the facing the heading (S is a way 180 degrees from the camera's, never
            // a backward walk), and the drive is asked for again when anything the steering keeps changed (the
            // direction, its length, the yaw, the heading) or the creature is not driven (+0xB24); else the drive goes
            // on as it was given. The gait is a length above 0.95 (the run flag), so a toggle of run and walk with a
            // key held asks again too.
            match object {
                Some(object) => {
                    // `SteerDrive` (0x006ADCF0) refreshes the drive under way or queues one: core's `drive`. A queued
                    // drive is begun at once when the creature has nothing under way, as the commands' step would.
                    let w = rules::rules_mut(world);
                    paragon_core::ai::drive::steer_drive(w, object, walker.facing(), steer);
                    if w.orders(object).is_some_and(|o| o.current.is_none()) {
                        let tables: &dyn paragon_core::world::game::Data = match &data {
                            Some(d) => d,
                            None => &paragon_core::game::NoTables,
                        };
                        w.start_next(object, tables);
                    }
                }
                // No script object (a level shown alone): the controller is given the drive directly.
                None => walker.give_drive(&paragon_core::ai::drive::Apply {
                    direction: paragon_core::math::Vec3::from_angle(steer.heading).xy(),
                    facing: paragon_core::math::Vec3::from_angle(steer.heading).xy(),
                    run: steer.run,
                }),
            }
        }
        kept.changed = false;
        let Some(object) = object else { return };
        // `CSSubActionHandler::Drive` (0x007A8C20), each frame the creature's current command is a drive. `IsInCombat`
        // (0x006A2580) as the move update asks it of the creatures in the way, CALL 0x007A959B in 0x007A9130.
        let in_combat = |w: &paragon_core::world::World, o: u32| paragon_core::game::approach::is_in_combat(w, o); // CALL 0x007A959B
        // The creatures' clock (`scripting::creature_clock`): the world's time.
        let now = rules::rules(world).clock().now as f32;
        // The level's sight, held apart from the world for the calls (a copy of its scene's handle).
        let ground = crate::movement::ground::Ground::walk_of(world).cloned();
        let step = {
            let mut f = paragon_core::scripting::delivery::functions(rules::rules_mut(world));
            f.game.tables = tables;
            paragon_core::ai::drive::drive(&mut f.game, object, walker.mover())
        };
        let Some(step) = step else {
            return;
        };
        // `Drive`'s first run (0x007A8DC2): `SetWeaponState` (0x007A4F90) with the command's mode and its overlay set:
        // a creature out of combat whose template does not have its weapons drawn sheathes them over the legs as the
        // walk begins; one in combat or whose template draws takes them out. `CheckModalAbilities` follows (core's
        // `step`). The clips are held out of the world for the call, the performer with a bare one in its place.
        if let Some(mode) = step.weapon_mode
            && let Some(stance) = stance
        {
            rules::body_scope(world, stance, |world, player: &mut AnimationPlayer| {
                let bare = crate::scripting::performer::Performer::new(AnimationNodeIndex::new(0), Default::default());
                rules::body_scope_or(world, stance, bare, |world, performer| {
                    crate::scripting::performer::weapons::set_weapon_state(
                        rules::rules_mut(world),
                        performer,
                        player,
                        object,
                        mode,
                        now,
                    );
                });
            });
        }
        if let Some(apply) = &step.apply {
            walker.give_drive(apply);
        }
        let mut f = paragon_core::scripting::delivery::functions(rules::rules_mut(world));
        f.game.tables = tables;
        // `Drive` (0x007A8C20, 0x007A8F3A) asks 0x007A3810 about the creatures in the way of its direction each frame:
        // a party member there is pushed aside (a move to a safe spot beside the line), as for a move's walk
        // (`in_way::judge`).
        paragon_core::ai::in_way::drive(
            &mut f.game,
            object,
            at.core(),
            step.direction.extend(0.0),
            &in_combat,
            &|w, a, b| ground.as_ref().is_none_or(|g| g.views(w, a, b)),
        );
        // `Drive` (0x007A8EF9), where it gave the direction, asks whether the creature takes its attack target as its
        // move target: the point a tenth of a metre ahead along its facing, the facing checked
        // (`IsWithinCombatApproachRange` 0x006A8380); else it clears it. Only a creature with the strafe clips takes
        // one.
        if let Some(apply) = &step.apply {
            let ahead = at + apply.facing.glam().extend(0.0) * paragon_core::ai::strafe::DRIVE_AHEAD;
            let target = walker.strafe.and_then(|_| {
                paragon_core::ai::strafe::within_approach_range(
                    f.game.world,
                    f.game.tables(),
                    object,
                    ahead.core(),
                    true,
                    walker.move_target.is_some(),
                )
            });
            walker.take_move_target(target);
        }
        if step.ended {
            walker.clear_move_target();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::movement::follow::Controlled;
    use paragon_core::ai::movement::Motion;

    /// Fixture: the explore camera on, no conversation, the world not held, the game not paused, no key down, and the
    /// steering's system.
    fn app() -> App {
        let mut camera = crate::camera::GameCamera::default();
        camera.set_on(true);
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.insert_resource(camera)
            .insert_resource(crate::input::controls::MouseButtons {
                act: MouseButton::Right,
                select: MouseButton::Left,
            })
            .init_resource::<crate::conversation::dialogue::open_conversation::Dialogue>()
            .init_resource::<crate::input::Inputs>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<Time>()
            .init_resource::<Time<Virtual>>()
            .add_systems(Update, drive_leader);
        app
    }

    /// Fixture: a walker the keys are driving (+0xB24 set, the controller moving).
    fn driven_walker() -> Walker {
        Walker {
            controller: paragon_core::ai::movement::movement_controller::MovementController {
                driven: true,
                motion: Motion::Moving,
                ..Default::default()
            },
            ..Walker::default()
        }
    }

    /// `GameModeExplore::UpdatePlayerSteering` (0x0070BE60, the test at 0x0070BE65): with no controlled creature no
    /// steering runs, so a creature the keys were driving, not controlled, is left moving.
    #[test]
    fn with_no_controlled_creature_no_steering_runs() {
        let mut app = app();
        let other = app.world_mut().spawn((Transform::default(), driven_walker())).id();
        app.update();
        let walker = app.world().get::<Walker>(other).unwrap();
        assert_eq!(walker.motion, Motion::Moving);
    }

    /// 0x0070BE6E: `PlayerSteering::Update` (0x00764150) runs on the controlled creature's own steering: with no key
    /// down it stops that creature's drive (`StopMoving` 0x00763810, state 3), and only that creature's.
    #[test]
    fn the_steering_updated_is_the_controlled_creatures() {
        let mut app = app();
        let controlled = app
            .world_mut()
            .spawn((Transform::default(), driven_walker(), Controlled))
            .id();
        let other = app.world_mut().spawn((Transform::default(), driven_walker())).id();
        app.update();
        assert_eq!(app.world().get::<Walker>(controlled).unwrap().motion, Motion::Stopping);
        assert_eq!(app.world().get::<Walker>(other).unwrap().motion, Motion::Moving);
    }

    /// Fixture: the app with a creature in its world, alive or dead (health current 0), controlled and driven.
    fn with_creature(dead: bool) -> (App, Entity) {
        let mut app = app();
        let script = rules::rules_mut(app.world_mut());
        let id = script.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "c",
            "c",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::world::objects::script_commands::set_health(
            &mut paragon_core::scripting::delivery::functions(script).game,
            id,
            if dead { 0 } else { 5 },
        );
        assert_eq!(script.creature_dead(id), dead);
        let controlled = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            id,
            (Transform::default(), driven_walker(), Controlled),
        );
        (app, controlled)
    }

    /// `PlayerSteering::Update` (0x00764150, 0x0076415D..0x00764161): a creature whose slot 0x1D0 answers (dead) is
    /// neither steered nor stopped: its drive is left as it is, with no key down; the same creature alive is stopped.
    #[test]
    fn player_steering_update_0x00764150_does_nothing_for_a_dead_creature() {
        let (mut app, controlled) = with_creature(true);
        app.update();
        assert_eq!(app.world().get::<Walker>(controlled).unwrap().motion, Motion::Moving);
        let (mut app, controlled) = with_creature(false);
        app.update();
        assert_eq!(app.world().get::<Walker>(controlled).unwrap().motion, Motion::Stopping);
    }

    /// `GameModeExplore::Update` (0x00712F90, 0x0071314E and 0x00713155): `UpdatePlayerSteering` runs only while the
    /// `CClientExoApp` byte +0x100, the world clocks stopped, is 0: with the world held the controlled creature's drive
    /// is left as it is, and once the world goes on the steering runs and stops it.
    #[test]
    fn game_mode_explore_update_0x00712f90_runs_no_steering_while_the_world_is_held() {
        let mut app = app();
        let controlled = app
            .world_mut()
            .spawn((Transform::default(), driven_walker(), Controlled))
            .id();
        rules::rules_mut(app.world_mut()).set_held(true);
        app.update();
        assert_eq!(app.world().get::<Walker>(controlled).unwrap().motion, Motion::Moving);
        rules::rules_mut(app.world_mut()).set_held(false);
        app.update();
        assert_eq!(app.world().get::<Walker>(controlled).unwrap().motion, Motion::Stopping);
    }
}
