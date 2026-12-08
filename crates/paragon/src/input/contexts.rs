//! The gate's groups as the frame hands them to core (paragon_core::input::explore and ::contexts hold the rules; the
//! mode switch moves the game mode's group, the post-cutscene filter and the aim inside the world):
//!
//! - **The interface's** ([`interface`]): the movies' fscommands on the groups ([`ContextCommand`]), sent from their
//!   hosts as they run and applied at the next frame's start.
//! - **The tutorial's** ([`training`]): `TrainingTutorialMode` pushed as a training session begins in explore or combat
//!   and popped as it ends (`SetTrainingMode` 0x00692E90).
//! - **The effects'** ([`effect_groups`]): a disabled controlled creature's two groups (0x0069F200), on the party's
//!   ask.
//! - **The cursor's** ([`cursor`]), each frame after the mode's update: what the pick found handed to core's
//!   `update_cursor_input_context` (0x00710120 in explore and combat, 0x00694730 in the others).
//! - **What follows a mode change outside the gate** ([`mode_changed`]): the scene camera's clip planes and its resets,
//!   at the switch (crate::modes).

use crate::input::controls::{DragBox, Orbit, UnderCursor};
use crate::scripting::install_data::{InstallData, as_data};
use crate::scripting::rules;
use bevy::prelude::*;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::GameMode;
use paragon_core::gui::mode_effects::{enter_clears_pull_in, loading_enter_retargets_camera};
use paragon_core::input::InputState;
use paragon_core::input::contexts::{
    ContextCommand, ExploreCursor, apply, explore_update_input_context, training_group, update_input_context,
};
use paragon_core::input::modes::Slot;
use paragon_core::input::tables::Group;
use paragon_core::world::WorldState;
use std::sync::{Arc, Mutex};

/// The movies' commands since the last frame, shared with the interface's hosts (gui.rs), which run apart.
#[derive(Resource, Clone, Default)]
pub struct ContextCommands(Arc<Mutex<Vec<ContextCommand>>>);

#[cfg(any(feature = "gui", test))]
impl ContextCommands {
    pub fn send(&self, command: ContextCommand) {
        self.0.lock().unwrap().push(command);
    }
}

/// The movies' commands applied to the world's gate, in the order they came ([`apply`]).
pub fn interface(
    commands: Res<ContextCommands>,
    mut input: ResMut<InputState>,
    mut pending: Local<Vec<ContextCommand>>,
) {
    std::mem::swap(&mut *pending, &mut *commands.0.lock().unwrap());
    for command in pending.drain(..) {
        debug!("input context: {command:?}");
        apply(&mut input.modes, command);
    }
}

/// What follows a switch outside the gate ([`mode_changed`]), in `StateTransition` after the mode's enter hooks
/// (crate::modes).
pub(crate) fn add_mode_hooks(app: &mut App) {
    app.add_systems(
        StateTransition,
        mode_changed
            .in_set(bevy::state::state::StateTransitionSystems::EnterSchedules)
            .after(EnterSchedules::<GameMode>::default()),
    );
}

/// The training session the tutorial's group last followed.
#[derive(Resource, Debug, Default)]
pub struct ModeContext {
    training: i32,
}

/// What a mode change does outside the gate (the gate's own share is the switch's, in core), for each switch as it is
/// published (crate::modes; the game's start is a switch from no mode): the fly camera's Enter (0x0076D4A0) and Leave
/// (0x0076D560) set the scene camera's clip planes; leaving a movie or a cutscene asks the explore camera to reset
/// (`RequestCameraReset` 0x006949C0, from 0x006DBE20 and the cutscene's leave: the controller's reset byte alone,
/// [`crate::camera::CameraTarget::Reset`]); the enters of the loading mode, character creation, the dialogue, the
/// cutscene, the death mode and the fly camera clear the camera's pull-in (`SetCollisionMode(0, true)` 0x006C2890,
/// core's `enter_clears_pull_in`); a load of kind 3 entered from a dialogue or a cutscene re-targets the camera
/// (0x006C59BB). Run in `StateTransition`, after the mode's enter hooks.
pub fn mode_changed(
    mut switches: MessageReader<StateTransitionEvent<GameMode>>,
    interface: Res<paragon_core::gui::Interface>,
    mut camera: MessageWriter<crate::camera::CameraTarget>,
    mut clip: ResMut<crate::camera::projection::SceneClip>,
) {
    for switch in switches.read() {
        let Some(mode) = switch.entered else {
            continue;
        };
        let previous = switch.exited;
        if let Some((near, far)) = paragon_core::gui::mode_effects::fly_cam_clip_change(previous, mode) {
            *clip = crate::camera::projection::SceneClip { near, far };
        }
        if previous.is_some_and(paragon_core::gui::mode_effects::leave_resets_camera) {
            camera.write(crate::camera::CameraTarget::Reset);
        }
        if enter_clears_pull_in(mode) {
            camera.write(crate::camera::CameraTarget::ClearPullIn);
        }
        if mode == GameMode::Loading {
            let (left, kind) = (previous.unwrap_or(GameMode::Explore), interface.loading_kind);
            if loading_enter_retargets_camera(left, kind) {
                camera.write(crate::camera::CameraTarget::Entered);
            }
        }
    }
}

/// `SetTrainingMode` (0x00692E90): a session begun in explore or combat pushes `TrainingTutorialMode` (0x00692FBE), its
/// end pops it (0x006930A2), as the world's training session changes ([`training_group`]).
pub fn training(
    interface: Res<paragon_core::gui::Interface>,
    controller: Res<GameModeController>,
    mut input: ResMut<InputState>,
    mut context: ResMut<ModeContext>,
) {
    let session = interface.training_mode;
    if session == context.training {
        return;
    }
    match training_group(false, controller.mode(), session, context.training) {
        Some(true) => input.modes.push(Group::TrainingTutorialMode),
        Some(false) => input.modes.pop(Group::TrainingTutorialMode),
        None => {}
    }
    context.training = session;
}

/// `CCCreature::RefreshInputEffectGroups` (0x0069F200) on the gate for each creature the party asked it of (core's
/// `World::refresh_input_effect_groups`), with the install's tables. Every frame, its list nearly always empty.
pub fn effect_groups(mut commands: Commands, state: Option<Res<WorldState>>) {
    if state.is_some() {
        // Core keeps the pending refreshes private to the party's selection state.
        commands.queue(|world: &mut World| {
            let refreshes = paragon_core::game::party::selection::take_input_group_refreshes(rules::rules_mut(world));
            if refreshes.is_empty() {
                return;
            }
            let install = crate::world::level::Install::of(world);
            let data = InstallData::of(install.as_deref());
            let mut modes = std::mem::take(&mut world.resource_mut::<InputState>().modes);
            for id in refreshes {
                paragon_core::game::creature_update::refresh_input_effect_groups(
                    rules::rules(world),
                    as_data(data.as_ref()),
                    id,
                    &mut modes,
                );
            }
            world.resource_mut::<InputState>().modes = modes;
        });
    }
}

/// The cursor's group each frame (`UpdateInputContext` 0x00710120 in the explore and combat modes, 0x00694730 in the
/// others), from this frame's pick, the camera's look latch, the drag box and the pointer over the interface.
pub fn cursor(
    mut commands: Commands,
    controller: Option<Res<GameModeController>>,
    state: Option<Res<WorldState>>,
    scene: Option<CursorScene>,
    mut access: ParamSet<(&World, ResMut<InputState>)>,
) {
    let (Some(controller), Some(_), Some(scene)) = (controller, state, scene) else {
        return;
    };
    if !controller.mode().is_explore_or_combat() {
        update_input_context(&mut access.p1().modes, scene.over.over);
        return;
    }
    let under = *scene.under;
    let w = rules::rules(access.p0());
    let portrait = scene.over.targeted_player.filter(|id| w.get(*id).is_some());
    let aim = w.input().aim.aim().map(|aim| {
        let record = paragon_core::gui::explore_targeting::aim_record_valid(
            w,
            aim.target_type,
            crate::input::aim::pointed(&under),
            portrait,
        );
        (record, aim.target_type)
    });
    let context = ExploreCursor {
        look: scene.orbit.latched,
        dragging: scene.drag.dragging(),
        over_gui: scene.over.over,
        object: under.object(),
        walkable_ground: under.walkable_ground(),
        aim,
    };
    let next = explore_update_input_context(w, &context);
    if next.disarm && w.input().explore.move_armed() {
        // Core's update also clears its private move-pressed state.
        commands.queue(move |world: &mut World| rules::rules_mut(world).update_cursor_input_context(&context));
    } else {
        access.p1().modes.activate(Slot::Cursor, next.group);
    }
}

/// What the cursor's group reads of the app: the pick, the pointer over the interface, the look's latch and the drag.
#[derive(bevy::ecs::system::SystemParam)]
pub struct CursorScene<'w> {
    under: Res<'w, UnderCursor>,
    over: Res<'w, crate::ui::hud::PointerOverGui>,
    orbit: Res<'w, Orbit>,
    drag: Res<'w, DragBox>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::CameraTarget;
    use crate::camera::projection::SceneClip;
    use paragon_core::gui::mode_effects::fly_cam_clip;

    /// The camera's messages the switches sent.
    #[derive(Resource, Default)]
    struct Targets(Vec<CameraTarget>);

    /// What a switch does outside the gate shall follow each switch as it is published, by the mode left and the mode
    /// entered: the fly camera's Enter (0x0076D4A0) and Leave (0x0076D560) set the clip planes, the fly camera's, the
    /// dialogue's (0x0068FEDB) and the cutscene's (`GameModeCutscene::Enter` 0x00692980) enters clear the pull-in, and
    /// a cutscene's leave resets the explore camera (`RequestCameraReset` 0x006949C0), a forced re-entry of the
    /// cutscene's mode too (`SwitchMode` 0x00641D30 leaves it at 0x00641DB0, then enters it again).
    #[test]
    fn a_switch_moves_the_camera_as_the_mode_left_and_the_mode_entered_ask() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.init_resource::<SceneClip>()
            .add_message::<CameraTarget>()
            .init_resource::<Targets>()
            .add_plugins(crate::modes::ModesPlugin)
            .add_systems(
                Update,
                |mut sent: MessageReader<CameraTarget>, mut t: ResMut<Targets>| t.0.extend(sent.read().copied()),
            );
        add_mode_hooks(&mut app);
        app.update();
        let mut switch = |mode: GameMode| -> (SceneClip, Vec<CameraTarget>) {
            crate::modes::enter_for_test(app.world_mut(), mode);
            app.update();
            let clip = *app.world().resource::<SceneClip>();
            (clip, std::mem::take(&mut app.world_mut().resource_mut::<Targets>().0))
        };
        let (near, far) = fly_cam_clip(true);
        assert_eq!(
            switch(GameMode::FlyCam),
            (SceneClip { near, far }, vec![CameraTarget::ClearPullIn])
        );
        let (near, far) = fly_cam_clip(false);
        assert_eq!(
            switch(GameMode::Dialog),
            (SceneClip { near, far }, vec![CameraTarget::ClearPullIn])
        );
        assert_eq!(switch(GameMode::Cutscene).1, [CameraTarget::ClearPullIn]);
        assert_eq!(
            switch(GameMode::Cutscene).1,
            [CameraTarget::Reset, CameraTarget::ClearPullIn],
            "a forced re-entry leaves it and enters it again"
        );
        assert_eq!(switch(GameMode::Explore).1, [CameraTarget::Reset]);
    }

    /// Fixture: a training session's number.
    const SESSION: i32 = 3;

    /// `SetTrainingMode` (0x00692E90): a session begun in explore pushes `TrainingTutorialMode` (0x00692FBE) and its
    /// end pops it (0x006930A2).
    #[test]
    fn a_training_session_pushes_the_tutorials_group_while_it_lasts() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.init_resource::<ModeContext>().add_systems(Update, training);
        let pushed = |app: &App| {
            rules::rules(app.world())
                .input()
                .modes
                .is_pushed(Group::TrainingTutorialMode)
        };
        app.update();
        assert!(!pushed(&app));
        rules::rules_mut(app.world_mut()).interface_mut().training_mode = SESSION;
        app.update();
        assert!(pushed(&app));
        rules::rules_mut(app.world_mut()).interface_mut().training_mode = 0;
        app.update();
        assert!(!pushed(&app));
    }

    /// Fixture: the group a movie's commands make and put on.
    const MOVIE_GROUP: &str = "TestMovieContext";

    /// The messages the frames' dispatch sent, in order.
    #[derive(Resource, Default)]
    struct Sent(Vec<crate::input::KeyMessage>);

    /// A key's record as the window reports it, and the key's state as Bevy's input keeps it, for the next frame.
    fn key(app: &mut App, code: KeyCode, state: bevy::input::ButtonState) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear();
        match state {
            bevy::input::ButtonState::Pressed => keys.press(code),
            bevy::input::ButtonState::Released => keys.release(code),
        }
        app.world_mut().write_message(bevy::window::WindowEvent::KeyboardInput(
            bevy::input::keyboard::KeyboardInput {
                key_code: code,
                logical_key: bevy::input::keyboard::Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
                state,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            },
        ));
    }

    /// A movie's command on the groups is applied after the frame's read, at the frame's Contexts step: the key pressed
    /// in the frame the command is applied in passes the groups as they were, and from the next frame the new groups
    /// gate it. [`InputMapper::Dispatch` 0x0087D690 gates a frame's events against the groups as the dispatch began;
    /// the movies' fscommands `BlockGameMessagesByDefault` 0x0051C390 and `PushContext` 0x005205A0 change them for the
    /// next]
    #[test]
    fn a_movies_context_command_gates_from_the_next_frame() {
        use crate::input::KeyMessage;
        let mut app = App::new();
        // The input's systems that need the install or the interface are passed over: the gate's read and the movies'
        // commands are asked.
        app.set_error_handler(bevy::ecs::error::ignore);
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.add_plugins(crate::input::InputPlugin)
            .insert_resource(crate::input::ActionKeys(
                paragon_core::input::bindings::ActionKeys::load(Vec::<(String, String)>::new(), None),
            ))
            .insert_resource(Time::<Real>::new(std::time::Instant::now()))
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<bevy::input::mouse::AccumulatedMouseMotion>()
            .init_resource::<Sent>()
            .add_message::<bevy::input::mouse::MouseWheel>()
            .add_message::<bevy::window::WindowEvent>()
            .add_systems(
                PreUpdate,
                (|mut messages: MessageReader<KeyMessage>, mut sent: ResMut<Sent>| sent.0.extend(messages.read()))
                    .after(crate::input::InputSet::Read),
            );
        let first = KeyMessage::SelectPartyMember {
            index: 0,
            inclusive: false,
        };
        let commands = app.world().resource::<ContextCommands>().clone();
        commands.send(ContextCommand::BlockByDefault(MOVIE_GROUP.into()));
        commands.send(ContextCommand::Push(MOVIE_GROUP.into()));
        key(&mut app, KeyCode::F1, bevy::input::ButtonState::Pressed);
        app.update();
        assert_eq!(
            app.world().resource::<Sent>().0,
            [first],
            "the frame the commands are applied in"
        );
        key(&mut app, KeyCode::F1, bevy::input::ButtonState::Released);
        app.update();
        key(&mut app, KeyCode::F1, bevy::input::ButtonState::Pressed);
        app.update();
        assert_eq!(app.world().resource::<Sent>().0, [first], "the next frames: barred");
    }
}
