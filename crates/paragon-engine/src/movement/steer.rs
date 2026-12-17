//! The player's steering over the leader (`PlayerSteering`, #337): `drive_leader`, which reads the keys and the camera
//! and drives the leader by core's rules ([`paragon_core::ai::drive::steering`]: `ReadInput` 0x00763A00,
//! `UpdateDirection` 0x00763CD0, `LimitTurnRate` 0x00763850, `ApplySteering` 0x007636A0), and what it gives the
//! movement controller.
//!
//! `UpdateDirection` also latches the player's camera turning (the act button with the mouse moving, or A or D); when
//! it ends and the creature stands, with no command and no move (the mover's state +0xB20 is 0, `GetCurrentCommandType`
//! 0x0073C600 is 0), and faces more than 90 degrees (0x00B00618) from the camera's way, it is turned to that way by
//! command 0x29 (0x006ADE40 → 0x006A22D0).

use crate::scripting::install_data::{InstallData, as_data};
use crate::scripting::performer::combat_moves::drive_weapon_state;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::hero::Walker;
use bevy::ecs::system::SystemParam;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use paragon_core::ai::drive::steering::{PlayerSteering, read_direction, read_input};
use paragon_core::ai::drive::{self, Steer, camera_latch, turn_to_angle, turning_camera, turns_to_camera};
use paragon_core::game::commands::queue::Orders;
use paragon_core::game::party::PartyData;
use paragon_core::input::tables::NumberedInput;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::World as ScriptWorld;
use paragon_core::world::properties::{is_dead_creature, set::CreatureProperties};
use paragon_core::world::state::effects_holder::Effects;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object_table::Objects;
use paragon_core::world::state::timer::WorldClock;

/// The camera's way as the steering takes it, degrees (`Vector3::ToAngle` 0x004EE570 of its level forward: from the
/// pivot away from the camera, the yaw being the way from the pivot to the camera).
fn camera_angle(yaw: f32) -> f32 {
    CoreVec3::new(-yaw.cos(), -yaw.sin(), 0.0).to_angle()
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
        (
            Entity,
            &'static Transform,
            Option<&'static crate::scripting::Draws>,
            &'static mut Walker,
        ),
        With<crate::movement::follow::Controlled>,
    >,
    steering: Query<'w, 's, &'static mut PlayerSteering>,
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

/// Read-only rules components on the steered creature's object entity.
type SteeredObject = (
    &'static paragon_core::world::state::object_table::ObjectId,
    &'static Object,
    Option<&'static CreatureProperties>,
    &'static Effects,
    Option<&'static ModelState>,
    &'static Orders,
);

/// `GameModeExplore::OnPausedChanged` (0x0070B950) calls `PlayerSteering::StopIfNoInput`
/// on the selected creature at 0x0070B969, before the deferred Controlled marker change.
pub(crate) fn stop_on_unpause(
    change: On<paragon_core::world::state::timer::PauseChanged>,
    party: Option<Res<PartyData>>,
    drawings: crate::scripting::ObjectDrawings,
    steering: Query<&PlayerSteering>,
    mut walkers: Query<(&crate::scripting::Draws, &mut Walker)>,
) {
    if change.paused || !change.mode.is_explore_or_combat() {
        return;
    }
    let Some(party) = party else { return };
    let controlled = paragon_core::game::party::selection::controlled(&party);
    if let Some(entity) = drawings.live(controlled)
        && let Ok((drawn, mut walker)) = walkers.get_mut(entity)
    {
        let direction = steering.get(drawn.0).map_or(CoreVec3::ZERO, |s| s.direction);
        walker.stop_if_no_input(direction);
    }
}

/// Optional read-only rules resources consulted by [`drive_leader`].
#[derive(SystemParam)]
pub(crate) struct SteeringRules<'w, 's> {
    objects: Query<'w, 's, SteeredObject>,
    clock: Option<Res<'w, WorldClock>>,
    party: Option<Res<'w, PartyData>>,
    mode: Option<Res<'w, paragon_core::game_modes::game_mode_controller::GameModeController>>,
    install: Option<Res<'w, crate::world::level::Install>>,
}

// GameModeExplore::UpdatePlayerSteering (0x0070BE60) gives the controlled walker its input.
pub(crate) fn drive_leader(scene: Option<Steering>, rules: SteeringRules, mut commands: Commands) {
    let (Some(mut scene), Some(clock), Some(party), Some(mode)) = (
        scene,
        rules.clock.as_deref(),
        rules.party.as_deref(),
        rules.mode.as_deref(),
    ) else {
        return;
    };
    if !scene.game.is_on() {
        return;
    }
    let Ok((entity, at, drawn, mut walker)) = scene.walkers.single_mut() else {
        return;
    };
    // The explore mode does not steer through a conversation, a cut's hold, or a pause.
    if scene.dialogue.is_playing() {
        if walker.driven {
            stop_drive(&mut walker);
        }
        return;
    }
    if clock.world_held() {
        return;
    }
    if clock.paused() {
        return;
    }
    let (object, flags, driving) = if let Some(drawn) = drawn {
        let Ok((id, obj, properties, effects, model, orders)) = rules.objects.get(drawn.0) else {
            return;
        };
        if is_dead_creature(obj, properties) {
            return;
        }
        let data = InstallData::of(rules.install.as_deref().map(|i| i.0.as_ref()));
        let flags = paragon_core::game::effects::queries::flags_from_parts(
            as_data(data.as_ref()).unwrap_or(&paragon_core::game::NO_TABLES),
            obj.kind,
            model,
            effects,
        );
        (Some(id.0), flags, drive::live_drive(orders).is_some())
    } else {
        (None, 0, false)
    };
    let explore_or_combat = mode.mode().is_explore_or_combat();
    let free_look = scene.inputs.is_down(NumberedInput::FreeLookMode);
    let look = explore_or_combat && scene.mouse.pressed(scene.buttons.act);
    let down = |input| scene.inputs.is_down(input);
    let keys = |input| match input {
        NumberedInput::CameraControlMode => look,
        input => down(input),
    };
    let wanted = read_input(keys, party.run, flags);
    let analog = drive::analog_axes(
        down(NumberedInput::DisableMovement),
        scene.inputs.float_value(NumberedInput::AccelerateCharacterLateral),
        scene.inputs.float_value(NumberedInput::AccelerateCharacterForward),
    );
    let turning = self::turning_camera(
        look,
        free_look,
        scene.motion.delta.x.round() as i32,
        down(NumberedInput::MoveCameraLeft),
        down(NumberedInput::MoveCameraRight),
    );
    let mut trail = scene.game.rig.trail;
    let (unit, length) = read_direction(wanted, analog, &mut trail);
    if trail != scene.game.rig.trail {
        scene.game.rig.trail = trail;
    }
    // GameModeExplore reads the controlled creature's own steering (+0x764, 0x0070BE6E).
    // Keep it across drawing replacements. Unscripted walkers own their input directly.
    let owner = drawn.map_or(entity, |drawn| drawn.0);
    let previous = scene.steering.get_mut(owner).ok();
    let mut kept = previous.as_deref().copied().unwrap_or_default();
    let direction = kept.limit_turn_rate(unit, scene.time.delta_secs());
    kept.keep_direction(direction, length);
    let camera = camera_angle(scene.game.yaw());
    let moving = walker.mover() != drive::Mover::Idle;
    let past = turns_to_camera(camera, walker.facing());
    let turn = camera_latch(&mut kept.turning_camera, mode.steering_reset, turning, past, moving).then_some(camera);
    let steer = if direction == CoreVec3::ZERO {
        if PlayerSteering::update_ends_drive(direction, walker.driven, clock.world_clocks_stopped()) {
            stop_drive(&mut walker);
        }
        None
    } else {
        kept.apply_steering((!free_look).then_some(camera), walker.driven)
    };
    kept.changed = false;
    if let Some(mut previous) = previous {
        previous.set_if_neq(kept);
    } else if kept != PlayerSteering::default() {
        commands.entity(owner).insert(kept);
    }
    if let Some(object) = object {
        if steer.is_none() && turn.is_none() && !driving {
            return;
        }
        let at = at.translation;
        let stance = scene.stances.single().ok();
        commands.queue(move |world: &mut World| {
            drive_scripted(world, entity, object, at, stance, turn, steer);
        });
    } else {
        if let Some(camera) = turn {
            let facing = CoreVec3::from_angle(camera);
            if walker.turning != Some(facing) {
                walker.turning = Some(facing);
            }
        }
        if let Some(steer) = steer {
            let heading = CoreVec3::from_angle(steer.heading).xy();
            walker.give_drive(&drive::Apply {
                direction: heading,
                facing: heading,
                run: steer.run,
            });
        }
    }
}

/// Schedule [`step_drive_sub_action`] for a drawn creature outside [`drive_leader`],
/// e.g. a companion whose control was switched away while a drive was stopping, or one restored from a save with a
/// live `DRIVE` command. Without stepping its sub-action here, `SubAction::Drive` stays `GoingOn` forever and blocks
/// `PartyFollow::ShouldMove` and queued commands.
pub(crate) fn step_uncontrolled_drive(
    pass: Option<Res<crate::scripting::world_pass::PassCreature>>,
    table: Option<Res<Objects>>,
    objects: Query<(
        &Object,
        Option<&CreatureProperties>,
        Option<&paragon_core::world::state::activity::Activity>,
        Option<&Orders>,
    )>,
    walkers: Query<
        (
            &Transform,
            Has<crate::scripting::performer::Performer>,
            Has<AnimationPlayer>,
        ),
        (With<Walker>, Without<crate::movement::follow::Controlled>),
    >,
    mut commands: Commands,
) {
    let Some(pass) = pass else { return };
    let Some(entity) = pass.entity else { return };
    let object = pass.id;
    let Some(obj_entity) = table.as_deref().and_then(|t| t.entity(object)) else {
        return;
    };
    let Ok((obj, properties, activity, Some(orders))) = objects.get(obj_entity) else {
        return;
    };
    if !activity.is_some_and(|a| a.active) || is_dead_creature(obj, properties) || drive::live_drive(orders).is_none() {
        return;
    }
    let Ok((at, has_performer, has_anim)) = walkers.get(entity) else {
        return;
    };
    let at = at.translation;
    let stance = (has_performer && has_anim).then_some(entity);
    commands.queue(move |world: &mut World| {
        step_drive_sub_action(world, entity, object, at, stance);
    });
}

/// Queue or refresh the scripted drive and run its sub-action. Command delivery can run arbitrary scripts.
fn drive_scripted(
    world: &mut World,
    entity: Entity,
    object: u32,
    at: Vec3,
    stance: Option<Entity>,
    turn: Option<f32>,
    steer: Option<Steer>,
) {
    let Some(walker) = world.get::<Walker>(entity) else {
        return;
    };
    let facing = walker.facing();
    let install = crate::world::level::Install::of(world);
    let data = InstallData::of(install.as_deref());
    let tables = as_data(data.as_ref());
    if let Some(camera) = turn {
        let mut f = paragon_core::scripting::delivery::functions(ScriptWorld::from_ecs_mut(world));
        f.game.tables = tables.unwrap_or(&paragon_core::game::NO_TABLES);
        turn_to_angle(&mut f.game, object, camera);
    }
    if let Some(steer) = steer {
        drive::steer_formation(&mut world.resource_mut::<PartyData>().follow, facing, steer);
        let script = ScriptWorld::from_ecs_mut(world);
        if let Some(command) = script
            .orders_mut(object)
            .and_then(|orders| drive::steer_orders(orders, steer))
        {
            script.with_installed_tables(|f| {
                paragon_core::game::commands::queue::queue_new_command(f, object, command, drive::ADD_BEHAVIOUR, false);
            });
        }
        if script.orders(object).is_some_and(|orders| orders.current.is_none()) {
            script.start_next(object, tables.unwrap_or(&paragon_core::game::NoTables));
        }
    }
    step_drive_sub_action(world, entity, object, at, stance);
}

/// Carry out `CSSubActionHandler::Drive` (0x007A8C20) for a creature whose current command is `DRIVE`.
fn step_drive_sub_action(world: &mut World, entity: Entity, object: u32, at: Vec3, stance: Option<Entity>) {
    // Drive runs outside the normal command step. Deliver the previous command's end
    // before Drive reads the controller or sets the new direction (0x007A8E5F).
    let script = ScriptWorld::from_ecs_mut(world);
    let ends = (!script.command_ends(object).is_empty()).then(|| script.take_command_ends(object));
    let Some(mut walker) = world.get_mut::<Walker>(entity) else {
        return;
    };
    if let Some(ends) = ends {
        super::command_end::end_walker(&ends, &mut walker);
    }
    let mover = walker.mover();
    let install = crate::world::level::Install::of(world);
    let data = InstallData::of(install.as_deref());
    let tables = as_data(data.as_ref());
    // The creatures' clock (`scripting::creature_clock`): the world's time.
    let now = world.get_resource::<WorldClock>().map_or(0.0, |c| c.now as f32);
    // The level's sight, held apart from the world for the calls (a copy of its scene's handle).
    let ground = world.get_resource::<crate::movement::ground::Ground>().cloned();
    let step = {
        let mut f = paragon_core::scripting::delivery::functions(ScriptWorld::from_ecs_mut(world));
        f.game.tables = tables.unwrap_or(&paragon_core::game::NO_TABLES);
        drive::drive(&mut f.game, object, mover, at.core(), &|w, a, b| {
            ground.as_ref().is_none_or(|g| g.views(w, a, b))
        })
    };
    let Some(step) = step else {
        return;
    };
    // `Drive`'s first run (0x007A8DC2): `SetWeaponState` (0x007A4F90) with the command's mode and its overlay set:
    // a creature out of combat whose template does not have its weapons drawn sheathes them over the legs as the
    // walk begins; one in combat or whose template draws takes them out. `CheckModalAbilities` follows (core's
    // `step`).
    if let Some(mode) = step.weapon_mode
        && let Some(stance) = stance
    {
        drive_weapon_state(world, stance, object, mode, now);
    }
    if let Some(apply) = &step.apply
        && let Some(mut walker) = world.get_mut::<Walker>(entity)
    {
        walker.give_drive(apply);
    }
    // `Drive` (0x007A8EF9), where it gave the direction, asks whether the creature takes its attack target as its
    // move target: the point a tenth of a metre ahead along its facing, the facing checked
    // (`IsWithinCombatApproachRange` 0x006A8380); else it clears it. Only a creature with the strafe clips takes
    // one.
    if let Some(apply) = &step.apply
        && let Some(walker) = world.get::<Walker>(entity)
    {
        let ahead = at + apply.facing.glam().extend(0.0) * paragon_core::ai::strafe::DRIVE_AHEAD;
        let target = walker.strafe.and_then(|_| {
            paragon_core::ai::strafe::within_approach_range(
                ScriptWorld::from_ecs(world),
                tables.unwrap_or(&paragon_core::game::NoTables),
                object,
                ahead.core(),
                true,
                walker.move_target.is_some(),
            )
        });
        if let Some(mut walker) = world.get_mut::<Walker>(entity) {
            let before = walker.move_target;
            walker.bypass_change_detection().take_move_target(target);
            if walker.move_target != before {
                walker.set_changed();
            }
        }
    }
    if step.ended
        && let Some(mut walker) = world.get_mut::<Walker>(entity)
        && walker.move_target.is_some()
    {
        walker.clear_move_target();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::movement::follow::Controlled;
    use paragon_core::ai::movement::Motion;
    use paragon_core::world::state::object::ObjectType;

    /// Fixture: the explore camera on, no conversation, the world not held, the game not paused, no key down, and the
    /// steering's system.
    fn app() -> App {
        let mut camera = crate::camera::GameCamera::default();
        camera.set_on(true);
        let mut app = App::new();
        ScriptWorld::install(app.world_mut());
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
            .add_observer(stop_on_unpause)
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
        let script = ScriptWorld::from_ecs_mut(app.world_mut());
        let id = script.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "c",
            "c",
            0,
            CoreVec3::ZERO,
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

    // Begin a forward drive and select the hero, before the Controlled marker catches up.
    fn switch_mid_drive() -> (App, Entity, Entity) {
        use paragon_core::game::party::selection::set_selection;
        let (mut app, first) = with_creature(false);
        let id = crate::scripting::objects::drawn_id(app.world(), first).unwrap();
        let script = ScriptWorld::from_ecs_mut(app.world_mut());
        assert!(set_selection(script, id, false));
        let hero = script.hero();
        let second =
            crate::scripting::objects::spawn_drawing(app.world_mut(), hero, (Transform::default(), driven_walker()));
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(16));
        app.world_mut()
            .resource_mut::<crate::input::Inputs>()
            .hold(NumberedInput::MoveCharacterForward);
        app.update();
        assert!(app.world().get::<Walker>(first).unwrap().driving().is_some());
        assert!(set_selection(ScriptWorld::from_ecs_mut(app.world_mut()), hero, false));
        (app, first, second)
    }

    /// UpdatePlayerSteering (0x0070BE6E) applies the turn limit to this creature's previous
    /// direction. Its first rightward input has no prior heading to ease away from.
    #[test]
    fn selecting_a_companion_does_not_carry_over_the_previous_turn() {
        let (mut app, first, second) = switch_mid_drive();
        app.world_mut().entity_mut(first).remove::<Controlled>();
        app.world_mut().entity_mut(second).insert(Controlled);
        let mut input = crate::input::Inputs::default();
        input.hold(NumberedInput::MoveCharacterRight);
        app.insert_resource(input);
        app.update();
        let forward = app.world().get::<Walker>(first).unwrap().driving().unwrap();
        let right = app.world().get::<Walker>(second).unwrap().driving().unwrap();
        assert!(forward.dot(right).abs() < 0.001, "forward {forward:?}, right {right:?}");
    }

    /// OnPausedChanged (0x0070B969) reads the currently selected creature synchronously.
    #[test]
    fn unpause_reads_the_new_selection_before_the_marker_moves() {
        let (mut app, first, second) = switch_mid_drive();
        let w = ScriptWorld::from_ecs_mut(app.world_mut());
        assert!(w.set_paused(true, false));
        assert!(w.set_paused(false, false));
        assert_eq!(app.world().get::<Walker>(second).unwrap().motion, Motion::Stopping);
        assert_eq!(app.world().get::<Walker>(first).unwrap().motion, Motion::Moving);
    }

    /// SetPaused (0x005D6740) calls GameModeExplore::OnPausedChanged (0x0070B950)
    /// synchronously. StopIfNoInput (0x00763C90) precedes the next client movement update.
    #[test]
    fn ecs_proof_unpause_stops_an_inputless_drive_before_the_client_pass() {
        let (mut app, entity) = with_creature(false);
        let id = crate::scripting::objects::drawn_id(app.world(), entity).unwrap();
        let w = ScriptWorld::from_ecs_mut(app.world_mut());
        assert!(paragon_core::game::party::selection::set_selection(w, id, false));
        assert!(w.set_paused(true, false));
        app.update();
        assert_eq!(app.world().get::<Walker>(entity).unwrap().motion, Motion::Moving);
        assert!(ScriptWorld::from_ecs_mut(app.world_mut()).set_paused(false, false));
        assert_eq!(app.world().get::<Walker>(entity).unwrap().motion, Motion::Stopping);
    }

    /// Drive through real input registration and ECS schedules, including a frame without the pad.
    #[test]
    fn stick_drives_the_controlled_creature_through_the_numbered_inputs() {
        use bevy::window::PrimaryWindow;
        use paragon_core::input::{InputState, tables::Group};

        let (mut app, creature) = with_creature(false);
        crate::input::bindings::test_bindings(&mut app);
        let window = app
            .world_mut()
            .spawn((
                Window {
                    focused: true,
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        let mut pad = Gamepad::default();
        pad.analog_mut().set(GamepadAxis::LeftStickX, -0.5);
        let pad = app.world_mut().spawn(pad).id();
        app.update();

        let walker = app.world().get::<Walker>(creature).unwrap();
        assert!(walker.driving().is_some());
        assert!(!walker.running);
        let owner = app.world().get::<crate::scripting::Draws>(creature).unwrap().0;
        assert_eq!(
            app.world().get::<PlayerSteering>(owner).unwrap().direction,
            -CoreVec3::X
        );
        assert_eq!(app.world().resource::<crate::camera::GameCamera>().rig.trail.wait, 0.5);

        app.world_mut()
            .get_mut::<Gamepad>(pad)
            .unwrap()
            .analog_mut()
            .set(GamepadAxis::LeftStickX, -1.0);
        app.update();
        assert!(app.world().get::<Walker>(creature).unwrap().running);

        let lateral = |app: &App| {
            app.world()
                .resource::<crate::input::Inputs>()
                .float_value(NumberedInput::AccelerateCharacterLateral)
        };
        app.world_mut()
            .resource_mut::<InputState>()
            .modes
            .push(Group::EffectDisableMovement);
        app.update();
        assert_eq!(lateral(&app), 0.0);
        assert_eq!(app.world().get::<PlayerSteering>(owner).unwrap().length, 0.0);
        app.world_mut()
            .resource_mut::<InputState>()
            .modes
            .pop(Group::EffectDisableMovement);
        app.world_mut().get_mut::<Window>(window).unwrap().focused = false;
        app.update();
        assert_eq!(lateral(&app), 0.0);
        app.world_mut().get_mut::<Window>(window).unwrap().focused = true;
        app.world_mut()
            .get_mut::<Gamepad>(pad)
            .unwrap()
            .digital_mut()
            .press(GamepadButton::LeftTrigger);
        app.update();
        assert_eq!(lateral(&app), -1.0);
        assert_eq!(app.world().get::<PlayerSteering>(owner).unwrap().length, 0.0);

        app.world_mut().despawn(pad);
        app.update();
        assert_eq!(lateral(&app), 0.0);
    }

    /// QueueDriveCommand hard-clears the click. Its MoveToLocationEnd must reach
    /// the controller before Drive sets a new direction (0x007A8C20).
    #[test]
    fn a_drive_replacing_a_click_survives_the_client_pass() {
        let (mut app, entity) = with_creature(false);
        let id = crate::scripting::objects::drawn_id(app.world(), entity).unwrap();
        let w = ScriptWorld::from_ecs_mut(app.world_mut());
        assert!(paragon_core::game::party::selection::set_selection(w, id, false));
        paragon_core::game::party::follow::group_move(&mut paragon_core::game::Game::bare(w), CoreVec3::X * 10.0, true);
        w.start_next(id, &paragon_core::game::NO_TABLES).unwrap();
        let mut walker = app.world_mut().get_mut::<Walker>(entity).unwrap();
        walker.driven = false;
        walker.path = vec![CoreVec3::ZERO, CoreVec3::X * 10.0];

        app.add_systems(
            Update,
            crate::movement::command_end::apply_command_ends.after(drive_leader),
        );
        app.world_mut()
            .resource_mut::<crate::input::Inputs>()
            .hold(NumberedInput::MoveCharacterForward);
        app.update();
        let w = ScriptWorld::from_ecs(app.world());
        assert!(drive::live_drive(w.orders(id).unwrap()).is_some());
        assert!(w.command_ends(id).is_empty());
        let walker = app.world().get::<Walker>(entity).unwrap();
        assert!(walker.driving().is_some(), "the click's DropWalk stopped the new drive");
        assert_eq!(walker.motion, Motion::Moving);
    }

    #[test]
    fn scripted_steering_starts_and_refreshes_the_drive_in_the_same_frame() {
        let (mut app, entity) = with_creature(false);
        let id = crate::scripting::objects::drawn_id(app.world(), entity).unwrap();
        let drive_id = |world: &World| {
            let creature = world.resource::<Objects>().entity(id).unwrap();
            let order = world.get::<Orders>(creature).unwrap().current.as_ref().unwrap();
            assert_eq!(order.kind, drive::DRIVE);
            order.id
        };
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs(1));
        app.world_mut()
            .resource_mut::<crate::input::Inputs>()
            .hold(NumberedInput::MoveCharacterForward);
        app.update();
        let command = drive_id(app.world());
        let heading = app.world().get::<Walker>(entity).unwrap().driving().unwrap();

        app.world_mut()
            .resource_mut::<crate::input::Inputs>()
            .hold(NumberedInput::MoveCharacterRight);
        app.update();
        assert_eq!(drive_id(app.world()), command);
        assert_ne!(app.world().get::<Walker>(entity).unwrap().driving(), Some(heading));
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
        app.world_mut().resource_mut::<WorldClock>().set_held(true);
        app.update();
        assert_eq!(app.world().get::<Walker>(controlled).unwrap().motion, Motion::Moving);
        app.world_mut().resource_mut::<WorldClock>().set_held(false);
        app.update();
        assert_eq!(app.world().get::<Walker>(controlled).unwrap().motion, Motion::Stopping);
    }

    #[test]
    fn idle_steering_does_not_dirty_camera_or_walker() {
        let mut app = app();
        let controlled = app
            .world_mut()
            .spawn((Transform::default(), Walker::default(), Controlled))
            .id();
        app.update();
        app.world_mut().clear_trackers();
        app.update();
        assert!(
            !app.world().is_resource_changed::<crate::camera::GameCamera>(),
            "no steering input leaves GameCamera unchanged"
        );
        assert_eq!(
            app.world_mut()
                .query_filtered::<Entity, Changed<Walker>>()
                .iter(app.world())
                .count(),
            0,
            "no steering input leaves Walker unchanged"
        );
        assert!(app.world().get::<Walker>(controlled).is_some());
    }

    /// A non-controlled party member left with a live `DRIVE` command (after switching control away mid-drive, or
    /// restored from a save) must still step `CSSubActionHandler::Drive` (0x007A8C20) in `CreatureStep`: it stays
    /// open while its stop plays out (`Motion::Stopping`), then completes once `Motion::Idle` so party follow can
    /// resume. A `Controlled` creature is left to [`drive_leader`] alone.
    #[test]
    fn uncontrolled_drive_completes_once_idle_and_skips_controlled() {
        use crate::scripting::world_pass::{CreatureStep, PassCreature, schedule};
        use paragon_core::game::carry_out::{Entry, SubAction, SubActionList};
        use paragon_core::game::commands::CommandData;

        let mut app = app();
        app.add_schedule(schedule(CreatureStep))
            .add_systems(CreatureStep, step_uncontrolled_drive);

        let (hero, companion) = {
            let script = ScriptWorld::from_ecs_mut(app.world_mut());
            paragon_core::game::party::membership::join_new_game(script);
            let hero = script.hero();
            let companion = script.add(ObjectType::Creature, "gen00fl_morrigan", "Morrigan", 0, CoreVec3::ZERO);
            paragon_core::world::objects::script_commands::set_health(
                &mut paragon_core::scripting::delivery::functions(script).game,
                companion,
                5,
            );
            paragon_core::game::party::membership::set_follower_state(script, companion, 1);
            let mut cmd = CommandData {
                kind: drive::DRIVE,
                floats: vec![317.0, 317.0, 317.0],
                player_issued: true,
                ..CommandData::default()
            };
            cmd.set_flag(0, true); // FLAG_STARTED
            cmd.set_flag(1, true); // FLAG_RUN
            for id in [hero, companion] {
                let orders = script.orders_mut(id).unwrap();
                orders.current = Some(cmd.clone());
                orders.sub_actions = SubActionList::of(vec![Entry::new(SubAction::Drive, false)]);
            }
            (hero, companion)
        };

        let hero_draw = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            hero,
            (Transform::default(), Walker::default(), Controlled),
        );
        let stopping_walker = Walker {
            controller: paragon_core::ai::movement::movement_controller::MovementController {
                motion: Motion::Stopping,
                move_target: Some(99),
                ..Default::default()
            },
            ..Walker::default()
        };
        let comp_draw = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            companion,
            (Transform::default(), stopping_walker),
        );

        // 1. Controlled hero is untouched by step_uncontrolled_drive.
        app.world_mut().insert_resource(PassCreature {
            id: hero,
            entity: Some(hero_draw),
            ..Default::default()
        });
        app.world_mut().run_schedule(CreatureStep);
        assert!(
            !ScriptWorld::from_ecs(app.world()).finished(hero),
            "Controlled creature must be left to drive_leader"
        );

        // 2. Non-controlled companion still in Motion::Stopping stays active (no premature complete, no re-drive).
        app.world_mut().insert_resource(PassCreature {
            id: companion,
            entity: Some(comp_draw),
            ..Default::default()
        });
        app.world_mut().run_schedule(CreatureStep);
        assert!(
            !ScriptWorld::from_ecs(app.world()).finished(companion),
            "Drive must wait for Motion::Stopping to finish"
        );
        assert!(
            !app.world().get::<Walker>(comp_draw).unwrap().driven,
            "Non-controlled party member must not be re-driven"
        );

        // 3. Once the stop finishes (Motion::Idle), DRIVE completes, clears move_target, and asks follow to replan.
        app.world_mut().get_mut::<Walker>(comp_draw).unwrap().motion = Motion::Idle;
        app.world_mut().resource_mut::<PartyData>().follow.timer = 0.0;
        app.world_mut().run_schedule(CreatureStep);
        assert!(
            ScriptWorld::from_ecs(app.world()).finished(companion),
            "Non-controlled DRIVE must finish once Walker is Idle"
        );
        assert_eq!(app.world().get::<Walker>(comp_draw).unwrap().move_target, None);
        assert!(
            app.world().resource::<PartyData>().follow.timer > 0.0,
            "Completing DRIVE should trigger party follow replan"
        );
    }
}
