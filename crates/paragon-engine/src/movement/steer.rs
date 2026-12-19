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
use crate::world::level::hero::Walker;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::ai::drive::steering::{PlayerSteering, read_direction, read_input};
use paragon_core::ai::drive::{self, Steer, camera_latch, turn_to_angle, turning_camera, turns_to_camera};
use paragon_core::game::party::PartyData;
use paragon_core::input::tables::NumberedInput;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::World as ScriptWorld;
use paragon_core::world::properties::{is_dead_creature, set::CreatureProperties};
use paragon_core::world::state::effects_holder::Effects;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::model_state::ModelState;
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
/// again. SteerDrive (0x006ADCF0) only queues or refreshes DRIVE. The next creature command step runs its
/// sub-action (0x007A8C20) after the client pass. With the keys released, PlayerSteering::Update (0x00764150),
/// while the creature is driven (+0xB24), calls `StopMoving` (0x00763810), which asks the movement controller for state
/// 3 (`SetState(3)` when it is neither 0 nor 3): the controller's own stop, with the stop clip a run names and the
/// pause to follow, the drive's sub-action (0x007A8C20) ending when the controller is idle again. Here that is core's
/// `stop_moving`, which also drops the drive's direction, so the controller never keeps a state with no way. A way
/// ahead that cannot be walked is met by the capsule controller as any step is (`StepPosition`), the drive going on
/// against it as the exe's does.
fn stop_drive(walker: &mut Walker) {
    walker.stop_moving();
}

/// The controlled creature's steering input and camera.
#[derive(SystemParam)]
pub(crate) struct Steering<'w, 's> {
    inputs: Res<'w, crate::input::Inputs>,
    time: Res<'w, Time<crate::frame::Frame>>,
    game: ResMut<'w, crate::camera::GameCamera>,
    dialogue: Res<'w, crate::conversation::dialogue::open_conversation::Dialogue>,
    driver: Driver<'w, 's>,
    steering: Query<'w, 's, &'static mut PlayerSteering>,
}

/// The world pass may change selection after the input pass marked the camera target.
/// Only a walker without a script object takes its control directly from that marker.
#[derive(SystemParam)]
pub(crate) struct Driver<'w, 's> {
    drawings: crate::scripting::ObjectDrawings<'w, 's>,
    local: Query<
        'w,
        's,
        Entity,
        (
            With<crate::movement::follow::Controlled>,
            Without<crate::scripting::Draws>,
            With<Walker>,
        ),
    >,
    walkers: Query<'w, 's, (Option<&'static crate::scripting::Draws>, &'static mut Walker)>,
}

impl Driver<'_, '_> {
    fn entity(&self, party: &PartyData) -> Option<Entity> {
        self.drawings
            .live(paragon_core::game::party::selection::controlled(party))
            .or_else(|| self.local.single().ok())
    }
}

/// Read-only rules components on the steered creature's object entity.
type SteeredObject = (
    &'static paragon_core::world::state::object_table::ObjectId,
    &'static Object,
    Option<&'static CreatureProperties>,
    &'static Effects,
    Option<&'static ModelState>,
);

/// `GameModeExplore::OnPausedChanged` (0x0070B950) calls `PlayerSteering::StopIfNoInput`
/// on the selected creature at 0x0070B969, before the deferred Controlled marker change.
pub(crate) fn stop_on_unpause(
    change: On<paragon_core::world::state::timer::PauseChanged>,
    party: Option<Res<PartyData>>,
    mut driver: Driver,
    steering: Query<&PlayerSteering>,
) {
    if change.paused || !change.mode.is_explore_or_combat() {
        return;
    }
    let Some(party) = party else { return };
    if let Some(entity) = driver.entity(&party)
        && let Ok((drawn, mut walker)) = driver.walkers.get_mut(entity)
    {
        let owner = drawn.map_or(entity, |drawn| drawn.0);
        let direction = steering.get(owner).map_or(CoreVec3::ZERO, |s| s.direction);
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
    if !mode.mode().is_explore_or_combat() || !scene.game.is_on() {
        return;
    }
    let Some(entity) = scene.driver.entity(party) else {
        return;
    };
    let Ok((drawn, mut walker)) = scene.driver.walkers.get_mut(entity) else {
        return;
    };
    // The explore mode does not steer through a conversation, a cut's hold, or a pause.
    if scene.dialogue.is_playing() {
        if walker.driven {
            stop_drive(&mut walker);
        }
        return;
    }
    if clock.world_clocks_stopped() {
        return;
    }
    let (object, flags) = if let Some(drawn) = drawn {
        let Ok((id, obj, properties, effects, model)) = rules.objects.get(drawn.0) else {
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
        (Some(id.0), flags)
    } else {
        (None, 0)
    };
    let down = |input| scene.inputs.is_down(input);
    let free_look = down(NumberedInput::FreeLookMode);
    let look = down(NumberedInput::CameraControlMode);
    let wanted = read_input(down, party.run, flags);
    let analog = drive::analog_axes(
        down(NumberedInput::DisableMovement),
        scene.inputs.float_value(NumberedInput::AccelerateCharacterLateral),
        scene.inputs.float_value(NumberedInput::AccelerateCharacterForward),
    );
    let turning = self::turning_camera(
        look,
        free_look,
        scene.inputs.int_value(NumberedInput::CameraControlModeYaw),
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
    let moving = walker.motion != paragon_core::ai::movement::Motion::Idle;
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
        if steer.is_none() && turn.is_none() {
            return;
        }
        commands.queue(move |world: &mut World| {
            drive_scripted(world, entity, object, turn, steer);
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

/// Command delivery can run scripts. Leave the queued command for StepCommands (0x0073D320).
fn drive_scripted(world: &mut World, entity: Entity, object: u32, turn: Option<f32>, steer: Option<Steer>) {
    let Some(walker) = world.get::<Walker>(entity) else {
        return;
    };
    let facing = walker.facing();
    if let Some(camera) = turn {
        let install = crate::world::level::Install::of(world);
        let data = InstallData::of(install.as_deref());
        let mut f = paragon_core::scripting::delivery::functions(ScriptWorld::from_ecs_mut(world));
        f.game.tables = as_data(data.as_ref()).unwrap_or(&paragon_core::game::NO_TABLES);
        turn_to_angle(&mut f.game, object, camera);
    }
    if let Some(steer) = steer {
        drive::steer_drive(ScriptWorld::from_ecs_mut(world), object, facing, steer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::movement::follow::Controlled;
    use paragon_core::ai::movement::Motion;
    use paragon_core::game::commands::{CommandData, FLAG_RUN, MOVE_TO_LOCATION, queue::Orders};

    /// Fixture: the explore camera on, no conversation, the world not held, the game not paused, no key down, and the
    /// steering's system.
    fn app() -> App {
        let mut camera = crate::camera::GameCamera::default();
        camera.set_on(true);
        let mut app = App::new();
        ScriptWorld::install(app.world_mut());
        app.insert_resource(camera)
            .init_resource::<crate::conversation::dialogue::open_conversation::Dialogue>()
            .init_resource::<crate::input::Inputs>()
            .init_resource::<Time<crate::frame::Frame>>()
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

    #[test]
    fn a_walker_without_a_script_object_takes_input_directly() {
        let mut app = app();
        let entity = app
            .world_mut()
            .spawn((Transform::default(), Walker::default(), Controlled))
            .id();
        app.world_mut()
            .resource_mut::<crate::input::Inputs>()
            .hold(NumberedInput::MoveCharacterForward);
        app.update();
        assert!(app.world().get::<Walker>(entity).unwrap().driving().is_some());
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
        assert!(paragon_core::game::party::selection::set_selection(script, id, false));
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

    fn queued_drive(world: &World, drawing: Entity) -> &CommandData {
        let owner = world.get::<crate::scripting::Draws>(drawing).unwrap().0;
        let orders = world.get::<Orders>(owner).unwrap();
        assert!(orders.current.is_none());
        assert_eq!(orders.commands.len(), 1);
        let command = orders.commands.front().unwrap();
        assert_eq!(command.kind, drive::DRIVE);
        command
    }

    // Ask to drive forward and select the hero before the Controlled marker catches up.
    fn switch_mid_drive() -> (App, Entity, Entity) {
        use paragon_core::game::party::selection::set_selection;
        let (mut app, first) = with_creature(false);
        let script = ScriptWorld::from_ecs_mut(app.world_mut());
        let hero = script.hero();
        let second =
            crate::scripting::objects::spawn_drawing(app.world_mut(), hero, (Transform::default(), driven_walker()));
        app.world_mut()
            .resource_mut::<Time<crate::frame::Frame>>()
            .advance_by(std::time::Duration::from_millis(16));
        app.world_mut()
            .resource_mut::<crate::input::Inputs>()
            .hold(NumberedInput::MoveCharacterForward);
        app.update();
        assert!(set_selection(ScriptWorld::from_ecs_mut(app.world_mut()), hero, false));
        (app, first, second)
    }

    /// UpdatePlayerSteering (0x0070BE6E) applies the turn limit to this creature's previous
    /// direction. Its first rightward input has no prior heading to ease away from.
    #[test]
    fn selecting_a_companion_does_not_carry_over_the_previous_turn() {
        let (mut app, first, second) = switch_mid_drive();
        // Selection changed during the world pass. The marker still belongs to the previous driver.
        assert!(app.world().get::<Controlled>(first).is_some());
        assert!(app.world().get::<Controlled>(second).is_none());
        let mut input = crate::input::Inputs::default();
        input.hold(NumberedInput::MoveCharacterRight);
        app.insert_resource(input);
        app.update();
        let forward = CoreVec3::from_angle(queued_drive(app.world(), first).floats[0]);
        let right = CoreVec3::from_angle(queued_drive(app.world(), second).floats[0]);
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
        let w = ScriptWorld::from_ecs_mut(app.world_mut());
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

        assert!(!queued_drive(app.world(), creature).flag(FLAG_RUN));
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
        assert!(queued_drive(app.world(), creature).flag(FLAG_RUN));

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

    /// QueueDriveCommand hard-clears the click. Its DropWalk runs before the queued drive gets its first turn.
    #[test]
    fn steering_clears_the_walk_and_leaves_drive_queued_through_the_client_pass() {
        use crate::scripting::world_pass::{ClientPass, schedule};
        let (mut app, entity) = with_creature(false);
        let id = crate::scripting::objects::drawn_id(app.world(), entity).unwrap();
        let w = ScriptWorld::from_ecs_mut(app.world_mut());
        paragon_core::game::party::follow::group_move(&mut paragon_core::game::Game::bare(w), CoreVec3::X * 10.0, true);
        w.start_next(id, &paragon_core::game::NO_TABLES).unwrap();
        let mut walker = app.world_mut().get_mut::<Walker>(entity).unwrap();
        walker.driven = false;
        walker.path = vec![CoreVec3::ZERO, CoreVec3::X * 10.0];

        app.add_schedule(schedule(ClientPass))
            .add_systems(ClientPass, crate::movement::command_end::apply_command_ends);
        app.world_mut()
            .resource_mut::<crate::input::Inputs>()
            .hold(NumberedInput::MoveCharacterForward);
        app.update();
        queued_drive(app.world(), entity);
        assert!(
            ScriptWorld::from_ecs(app.world())
                .command_ends(id)
                .iter()
                .any(|end| end.drop_walk)
        );
        app.world_mut().run_schedule(ClientPass);
        queued_drive(app.world(), entity);
        assert!(ScriptWorld::from_ecs(app.world()).command_ends(id).is_empty());
        let walker = app.world().get::<Walker>(entity).unwrap();
        assert!(walker.path.is_empty());
        assert_eq!(walker.motion, Motion::Idle);
    }

    /// The next input dispatch can replace a one-frame tap before StepCommands starts it.
    #[test]
    fn a_click_after_a_tap_cancels_the_queued_drive_without_ending_one() {
        struct MoveTable;
        impl paragon_core::world::game::Data for MoveTable {
            fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
                (table == 94 && column == "AddBehavior" && row == MOVE_TO_LOCATION).then_some(2)
            }
        }

        let (mut app, entity) = with_creature(false);
        let id = crate::scripting::objects::drawn_id(app.world(), entity).unwrap();
        app.world_mut().entity_mut(entity).insert(Walker::default());
        app.world_mut()
            .resource_mut::<crate::input::Inputs>()
            .hold(NumberedInput::MoveCharacterForward);
        app.update();
        queued_drive(app.world(), entity);
        assert_eq!(app.world().get::<Walker>(entity).unwrap().motion, Motion::Idle);

        app.insert_resource(crate::input::Inputs::default());
        let w = ScriptWorld::from_ecs_mut(app.world_mut());
        let mut game = paragon_core::game::Game::bare(w);
        game.tables = &MoveTable;
        paragon_core::game::party::follow::move_click(&mut game, CoreVec3::X * 10.0);
        app.update();
        let w = ScriptWorld::from_ecs(app.world());
        let orders = w.orders(id).unwrap();
        assert_eq!(orders.commands.len(), 1);
        assert_eq!(orders.commands.front().unwrap().kind, MOVE_TO_LOCATION);
        assert!(orders.previous.is_none());
        assert!(w.command_ends(id).is_empty());
    }

    #[test]
    fn steering_refreshes_an_active_drive_without_stepping_it() {
        let (mut app, entity) = with_creature(false);
        let id = crate::scripting::objects::drawn_id(app.world(), entity).unwrap();
        app.world_mut()
            .resource_mut::<Time<crate::frame::Frame>>()
            .advance_by(std::time::Duration::from_secs(1));
        app.world_mut()
            .resource_mut::<crate::input::Inputs>()
            .hold(NumberedInput::MoveCharacterForward);
        app.update();
        let command = queued_drive(app.world(), entity);
        let (sequence, heading) = (command.id, command.floats[0]);
        ScriptWorld::from_ecs_mut(app.world_mut())
            .start_next(id, &paragon_core::game::NO_TABLES)
            .unwrap();

        app.world_mut()
            .resource_mut::<crate::input::Inputs>()
            .hold(NumberedInput::MoveCharacterRight);
        app.update();
        let orders = ScriptWorld::from_ecs(app.world()).orders(id).unwrap();
        let current = orders.current.as_ref().unwrap();
        assert_eq!(current.id, sequence);
        assert_eq!(current.floats[0], heading);
        assert_ne!(orders.sub_actions.entries()[0].record.data.floats()[0], heading);
        assert!(orders.commands.is_empty());
        assert!(app.world().get::<Walker>(entity).unwrap().driving().is_none());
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

    /// `PlayerSteering::ReadInput` (0x00763A00) and `UpdateDirection` (0x00763CD0) read gated `CameraControlMode`
    /// (0x0E) and `CameraControlModeYaw` (0x0B): when a blocking group (such as `Console`) is active, holding RMB and
    /// moving the mouse must neither latch `turning_camera` nor strafe.
    #[test]
    fn camera_control_inputs_are_gated_by_input_modes() {
        use bevy::input::mouse::AccumulatedMouseMotion;
        use paragon_core::input::{InputState, tables::Group};

        let (mut app, creature) = with_creature(false);
        app.world_mut().entity_mut(creature).insert(Walker::default());
        crate::input::bindings::test_bindings(&mut app);
        let owner = app.world().get::<crate::scripting::Draws>(creature).unwrap().0;

        // Block all explore inputs with Console while holding raw RMB and moving mouse X.
        app.world_mut().resource_mut::<InputState>().modes.push(Group::Console);
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        app.world_mut().resource_mut::<AccumulatedMouseMotion>().delta = Vec2::new(20.0, 0.0);
        app.update();
        assert!(
            app.world()
                .get::<PlayerSteering>(owner)
                .is_none_or(|s| !s.turning_camera),
            "Console must bar CameraControlMode and CameraControlModeYaw"
        );

        // Pop Console: gated CameraControlMode + CameraControlModeYaw now latch turning_camera.
        app.world_mut().resource_mut::<InputState>().modes.pop(Group::Console);
        app.update();
        assert!(
            app.world().get::<PlayerSteering>(owner).unwrap().turning_camera,
            "Explore mode must allow CameraControlMode and CameraControlModeYaw"
        );
    }

    /// `UpdatePlayerSteering` (0x0070BE60) is only called from `GameModeExplore::Update` (0x00712F90) and
    /// `GameModeCombat::Update`: outside explore/combat modes, steering must neither drive nor stop a walker.
    #[test]
    fn drive_leader_does_not_run_outside_explore_or_combat() {
        use paragon_core::game_modes::game_mode_controller::GameModeController;
        use paragon_core::gui::GameMode;

        for mode in [GameMode::Gui, GameMode::Dead, GameMode::FlyCam, GameMode::Fixed] {
            let mut app = app();
            let controlled = app
                .world_mut()
                .spawn((Transform::default(), driven_walker(), Controlled))
                .id();
            app.world_mut()
                .resource_mut::<GameModeController>()
                .set_mode_for_test(mode);
            app.update();
            assert_eq!(
                app.world().get::<Walker>(controlled).unwrap().motion,
                Motion::Moving,
                "{mode:?} must not run player steering"
            );
        }
    }

    /// `GameModeExplore::Update` (0x00712F90) passes frame delta time (`Time<Frame>`) to `LimitTurnRate`, not virtual
    /// game time: turn easing advances even when virtual time is absent or frozen.
    #[test]
    fn steering_turn_limit_uses_frame_clock() {
        let mut app = app();
        let entity = app
            .world_mut()
            .spawn((Transform::default(), Walker::default(), Controlled))
            .id();
        app.world_mut()
            .resource_mut::<Time<crate::frame::Frame>>()
            .advance_by(std::time::Duration::from_millis(16));
        app.world_mut()
            .resource_mut::<crate::input::Inputs>()
            .hold(NumberedInput::MoveCharacterForward);
        app.update();
        let initial = app.world().get::<PlayerSteering>(entity).unwrap().direction;
        assert_ne!(initial, CoreVec3::ZERO);

        let mut right = crate::input::Inputs::default();
        right.hold(NumberedInput::MoveCharacterRight);
        app.insert_resource(right);
        app.world_mut()
            .resource_mut::<Time<crate::frame::Frame>>()
            .advance_by(std::time::Duration::from_millis(50));
        app.update();
        let eased = app.world().get::<PlayerSteering>(entity).unwrap().direction;
        let dot = initial.dot(eased);
        assert!(
            dot > 0.1 && dot < 0.99,
            "expected partial turn-rate easing by 50ms of Frame clock, got initial={initial:?}, eased={eased:?}"
        );
    }
}
