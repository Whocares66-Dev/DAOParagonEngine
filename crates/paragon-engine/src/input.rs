//! The player's hands: the keyboard and mouse as the engine reads them (#352, DAOLib dev/INPUT.md), the mouse in
//! the world, the cursor and aiming an ability. The rules are core's (`paragon_core::input`); the world keeps the gate,
//! the explore mode's input state and the aim, and the mode switch moves them.
//!
//! The engine's input is read whole and built here as one plugin ([`InputPlugin`]), each frame in `PreUpdate` after
//! Bevy's own input, in the order of `EclipseGame::Update` (0x00412EB0: the prior frame's contexts, then the dispatch,
//! then the mode's update):
//!
//! 1. [`InputSet::Contexts`]: applies the prior `Update`'s movie commands, effect-group refreshes, and cursor context
//!    changes (`PointerOverGui`, targeting, and mode switches) before the frame's input is gated.
//! 2. [`InputSet::Read`]: the devices' events, each event's messages through the gate, sent as [`KeyMessage`]s, and
//!    each numbered input's state through the gate, kept in [`Inputs`] (bindings.rs, from tables.rs, the exe's
//!    registrations).
//! 3. [`clicks::ClickMessages`]: the clicks' messages handled by the explore mode (clicks.rs), on the last update's
//!    pick.
//! 4. The mode's update reads them: the camera's look, the cursor's pick and the drag box (`GameModeExplore::Update`
//!    0x00712F90 calls `UpdateCursor` and `UpdateDragSelect`, which read `AxisPair(CursorPosition)` and `IsDown`).
//! 5. [`contexts::CursorContext`]: refreshes the cursor's group and disarms `s_movePressed` from this frame's pick,
//!    look latch, and drag box before cursor shape selection (`GameMode::Update`'s `UpdateInputContext`, slot 0x74).
//!
//! Systems read [`Inputs`] and [`KeyMessage`] in place of the keyboard and mouse.
//!
//! Bevy's picking is switched off (main.rs): the cursor's pick is the exe's walk over the ray's hits with verdicts made
//! per pick (core's `input::pick`), not a hover over entities, and its clicks would come past the gate.

pub mod aim;
pub mod bindings;
pub mod clicks;
pub mod contexts;
pub mod controls;
pub mod cursor;
pub mod target_cycle;
pub mod word;

pub use bindings::{ActionKeys, Inputs};
pub use controls::UnderCursor;
pub use paragon_core::input::bindings::KeyMessage;

use crate::scripting::rules;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::gui::tutorials::user_set_paused;
use paragon_core::world::state::object_table::Objects;
use paragon_core::world::state::timer::WorldClock;

/// The input's two steps, in `PreUpdate`.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum InputSet {
    /// Applies pending context updates (movies, effect groups, cursor) before the frame's input is gated.
    Contexts,
    /// The frame's messages and numbered inputs, through the gate.
    Read,
}

/// The actions' keys are inserted by the caller ([`ActionKeys::load`], which needs the install).
pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        contexts::add_mode_hooks(app);
        bindings::add_systems(app);
        app.init_resource::<contexts::ContextCommands>()
            .add_systems(
                Update,
                (
                    target_cycle::cycle
                        .pipe(target_cycle::select_cycled)
                        .run_if(on_message::<KeyMessage>),
                    target_cycle::perform_actions,
                )
                    .chain()
                    // The input's messages are handled before the world's frame (`DispatchInput`, 0x00412EB0).
                    .in_set(crate::frame::InputDispatchSet)
                    .run_if(resource_exists::<crate::world::level::Install>),
            )
            // PreUpdate order: Contexts (prior Update mutations) -> Read -> ClickMessages -> controls (read_look,
            // update_cursor, drag_box) -> CursorContext (post-pick cursor group & disarm) -> cursor::choose.
            .configure_sets(
                PreUpdate,
                (InputSet::Contexts, InputSet::Read, clicks::ClickMessages).chain(),
            )
            .configure_sets(
                PreUpdate,
                contexts::CursorContext
                    .after(clicks::ClickMessages)
                    .after(controls::read_look)
                    .after(controls::update_cursor)
                    .after(controls::drag_box),
            )
            .add_systems(PreUpdate, clicks::handle.in_set(clicks::ClickMessages))
            .add_systems(
                PreUpdate,
                (contexts::interface, contexts::effect_groups, contexts::cursor)
                    .chain()
                    .in_set(InputSet::Contexts),
            )
            .add_systems(PreUpdate, contexts::cursor_after_pick.in_set(contexts::CursorContext))
            .add_systems(
                Update,
                game_mode_explore::update
                    .run_if(in_state(crate::modes::ExploreOrCombat))
                    .in_set(crate::frame::ModeUpdateSet)
                    .before(crate::movement::steer::drive_leader),
            )
            // `UserTogglePauseMessage` is handled as the input is dispatched (0x00412EB0), so the frame's world timer
            // and world pass already find the game paused (`FrameUpdate` 0x005D757E).
            .add_systems(
                Update,
                user_pause
                    .run_if(resource_exists::<Install>)
                    .run_if(resource_exists::<Objects>)
                    .in_set(crate::frame::InputDispatchSet),
            );
        controls::register(app);
        cursor::register(app);
        aim::register(app);
    }
}

mod game_mode_explore {
    use super::*;

    /// Part of `GameModeExplore::Update` (0x00712F90): core's `game_mode_explore_update` run with the install's
    /// scripts and tables, the mode's seconds (which the game's pause does not stop) and whether a pausing input is down
    /// (`paragon_core::input::target_mode_down`), in explore or combat alone (its run condition, crate::modes), after
    /// the pick and before the steering. Before the script host stands, it runs with no scripts or tables.
    pub(super) fn update(
        mut commands: Commands,
        object_table: Option<Res<Objects>>,
        clock: Option<Res<Time<crate::frame::Frame>>>,
        inputs: Option<Res<Inputs>>,
    ) {
        let (Some(_), Some(clock), Some(inputs)) = (object_table, clock, inputs) else {
            return;
        };
        let seconds = clock.delta_secs();
        let pausing = paragon_core::input::target_mode_down(|input| inputs.is_down(input));
        commands.queue(move |world: &mut World| {
            let update = |f: &mut paragon_core::scripting::commands::Functions<'_>| {
                paragon_core::input::explore::game_mode_explore_update(&mut f.game, seconds, pausing);
            };
            let updated = rules::with_scripts(world, |rules, install, cache, talks| {
                crate::scripting::with_world_functions(rules, install, cache, talks, update);
            });
            if updated.is_none() && world.contains_resource::<paragon_core::world::ActiveModule>() {
                update(&mut paragon_core::scripting::delivery::functions(
                    paragon_core::world::World::from_ecs_mut(world),
                ));
            }
        });
    }
}

/// `UserTogglePauseMessage` (`GameModeController::HandleMessage` 0x006403C0): `CClientExoApp::SetPaused(!paused, user)`
/// (0x005D6740), one flag for the game whoever paused, which the game's clock follows at the next frame's head (the
/// pause's sound event, `OnGamePause`, is ducking.rs's). The gate lets it through in the modes that take it. It is the
/// one caller that passes byPlayer (0x006403C7): the world takes the unpause (or refuses it, in a training mode whose
/// step does not wait for event 1069; the popup is refreshed from the world's list, not here). The training script
/// can change the whole world, so apply the toggles through a command before the world pass.
fn user_pause(
    mut commands: Commands,
    mut messages: MessageReader<KeyMessage>,
    pause_gate: Option<Res<paragon_plugin::hooks::ModPauseGate>>,
    mut pause_pressed: Option<MessageWriter<paragon_plugin::hooks::PauseKeyPressed>>,
) {
    let intercept = pause_gate.is_some_and(|g| g.intercept_pause_key);
    for message in messages.read() {
        match message {
            KeyMessage::UserTogglePause if intercept => {
                if let Some(writer) = &mut pause_pressed {
                    writer.write(paragon_plugin::hooks::PauseKeyPressed);
                }
            }
            KeyMessage::UserTogglePause => commands.queue(|world: &mut World| {
                if world.contains_resource::<paragon_core::world::ActiveModule>() {
                    let pause = !world.resource::<WorldClock>().paused();
                    rules::with_game(world, |f| user_set_paused(&mut f.game, pause));
                    info!("user pause: {}", world.resource::<WorldClock>().paused());
                }
            }),
            // GameModeController::HandleMessage (0x00640120) on the pad's targeting shoulder press.
            KeyMessage::Other("UnpauseMessage") if !intercept => commands.queue(|world: &mut World| {
                if world.contains_resource::<paragon_core::world::ActiveModule>() {
                    rules::rules_mut(world).set_paused(false, false);
                }
            }),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{FrameOrderPlugin, InputDispatchSet, WorldPassSet};

    #[test]
    fn the_world_pass_sees_the_pause_from_the_same_frames_input() {
        let mut app = App::new();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/empty-install");
        let install = paragon_assets::Index::build(&path, None, None).unwrap();
        paragon_core::world::World::install(app.world_mut());
        app.add_plugins(FrameOrderPlugin)
            .insert_resource(Install(std::sync::Arc::new(install)))
            .init_resource::<crate::scripting::ScriptCache>()
            .add_message::<KeyMessage>()
            .add_systems(Update, user_pause.in_set(InputDispatchSet))
            .add_systems(
                Update,
                (|clock: Res<WorldClock>, mut ran: Local<bool>| {
                    assert_eq!(clock.paused(), !*ran);
                    *ran = true;
                })
                .in_set(WorldPassSet),
            );

        app.world_mut().write_message(KeyMessage::UserTogglePause);
        app.world_mut().run_schedule(Update);
        app.world_mut().write_message(KeyMessage::UserTogglePause);
        app.world_mut().run_schedule(Update);
        app.world_mut().run_schedule(Update);
    }

    #[test]
    fn targeting_shoulder_unpauses_without_toggling_a_running_world() {
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.add_message::<KeyMessage>().add_systems(Update, user_pause);
        assert!(rules::rules_mut(app.world_mut()).set_paused(true, false));
        for _ in 0..2 {
            app.world_mut().write_message(KeyMessage::Other("UnpauseMessage"));
            app.update();
            assert!(!app.world().resource::<WorldClock>().paused());
        }
    }

    #[test]
    fn mixer_sees_switch_and_pause_in_same_update() {
        use crate::audio::{ducking, mixer, music::Music};
        use crate::scripting::world_pass::{
            self, ClientPass, ClientProjectiles, CreatureStatue, CreatureStep, CreatureTwitch, FrameSwitched,
        };
        use paragon_core::audio::ducking::{ON_CUTSCENE, ON_GAME_PAUSE};
        use paragon_core::game_modes::game_mode_controller::GameModeController;
        use paragon_core::gui::GameMode;

        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/empty-install");
        let install = std::sync::Arc::new(paragon_assets::Index::build(&path, None, None).unwrap());
        let mut observed = Vec::new();
        for pause in [false, true] {
            // The manager plays the ducking events as it plays any other (`PlayOneShot` 0x005BC7F0).
            let mixer = mixer::tests::test_mixer();
            let duck = |path| mixer::tests::event_named(path, &["#duck:music,1,0,1,-6"]);
            let mut project = duck(ON_CUTSCENE).fev;
            std::sync::Arc::make_mut(&mut project)
                .events
                .push(duck(ON_GAME_PAUSE).fev.events[0].clone());
            mixer.bank.cache_test_project("audio_categories", project);
            let mut app = App::new();
            paragon_core::world::World::install(app.world_mut());
            app.add_plugins((
                MinimalPlugins,
                bevy::asset::AssetPlugin::default(),
                FrameOrderPlugin,
                crate::modes::ModesPlugin,
            ))
            .insert_resource(Install(install.clone()))
            .init_resource::<crate::scripting::ScriptCache>()
            .init_resource::<Music>()
            .insert_resource(mixer)
            .init_schedule(PreUpdate)
            .init_schedule(FrameSwitched)
            .init_schedule(ClientPass)
            .init_schedule(ClientProjectiles)
            .init_schedule(CreatureStatue)
            .init_schedule(CreatureStep)
            .init_schedule(CreatureTwitch)
            .add_message::<KeyMessage>()
            .add_systems(Update, user_pause.in_set(InputDispatchSet))
            .add_systems(Update, world_pass::world_frame.in_set(WorldPassSet));
            mixer::register(&mut app);
            ducking::register(&mut app);
            let world = app.world_mut();
            assert_eq!(world.resource::<GameModeController>().mode(), GameMode::Explore);
            if pause {
                world.write_message(KeyMessage::UserTogglePause);
            } else {
                rules::rules_mut(world).load_cutscene("scene".into(), Vec::new());
            }
            world.run_schedule(PreUpdate);
            world.run_schedule(Update);
            assert_eq!(world.resource::<WorldClock>().paused(), pause);
            assert_eq!(
                world.resource::<GameModeController>().mode(),
                if pause { GameMode::Explore } else { GameMode::Cutscene }
            );
            observed.push((
                world.resource::<mixer::Mixer>().mode,
                world
                    .resource::<mixer::Mixer>()
                    .ducking_events()
                    .iter()
                    .map(|(_, e)| e.path().to_owned())
                    .collect(),
            ));
        }
        assert_eq!(
            observed,
            [
                (GameMode::Cutscene, vec![ON_CUTSCENE.to_owned()]),
                (GameMode::Explore, vec![ON_GAME_PAUSE.to_owned()])
            ]
        );
    }
}
