//! The game mode as Bevy's state (#532): core's controller decides every switch and owns the current mode
//! (`paragon_core::game_modes::game_mode_controller`), and the app publishes each switch it made as [`Mode`], at the
//! switch's own point of the frame ([`publish_switch`], from the frame's head at `HostPart::Switched`), for the app to read.
//!
//! Why the switch itself is not Bevy's: `bevy_state` writes `State` before any `OnExit` runs, while the exe's leave runs
//! under the old mode; the mode finally entered is chosen only after the leave (the switch's second take); and scripts run
//! inside the take, the leave, the enter and event 60 (`SwitchMode` 0x00641D30). So the controller stays one exclusive
//! rule in core, and `State<Mode>` is its published view: it changes where core's mode changes, in the frame of the switch
//! and before that frame's client pass, and a frame with no switch runs no transition.
//!
//! What the state gives the app: `OnEnter`/`OnExit` of a mode, and of [`ExploreOrCombat`], for what follows a mode's enter
//! and leave; `StateTransitionEvent<Mode>` for what needs the mode left and the mode entered together; `PreviousState<Mode>`
//! for the mode left; `run_if(in_state(..))` for a system that runs only in a mode.
//!
//! The rules for what reads it:
//! - No system of a transition schedule (`OnEnter`, `OnExit` or `OnTransition` of [`Mode`] or [`ExploreOrCombat`], or a
//!   reader of `StateTransitionEvent<Mode>` in `StateTransition`) takes `ResMut<ScriptWorld>`: the switch's scripts and
//!   random draws are core's, inside the switch, in the exe's order.
//! - Event 60 (`GAMEMODE_CHANGE`) stays core's, delivered inside the switch after the HUD (0x00641F72): never a reader of
//!   `StateTransitionEvent`, which `OnTransition` precedes and the enter's scripts would have run before.
//! - A system that reads messages is not gated by `run_if` on the mode: its messages would wait unread while it is off and
//!   be handled late when the mode comes back. Its gate stays in its body.
//! - `NextState<Mode>` is written by [`publish_switch`] alone, and never with `PendingIfDifferent`: the take has already
//!   dropped an unforced request for the current mode, so a switch it made, a forced re-entry of the current mode
//!   included, is a leave and an enter.

use crate::scripting::ScriptWorld;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use paragon_core::game_modes::game_mode_controller::Switch;
use paragon_core::gui::GameMode;

/// The current game mode as the controller's last switch left it (core's `GameModeController::mode`), published at the
/// switch. A newtype because neither `States` nor `GameMode` is the app's.
#[derive(States, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Mode(pub GameMode);

/// Explore or combat (`GameMode::is_explore_or_combat`): combat's enter is explore's (`GameModeExplore::Enter` 0x0070E820,
/// which `GameModeCombat` runs), and leaving explore for combat is explore's leave, so a switch between the two runs this
/// state's `OnExit` and `OnEnter` (`ALLOW_SAME_STATE_TRANSITIONS`, Bevy's default).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ExploreOrCombat;

impl ComputedStates for ExploreOrCombat {
    type SourceStates = Mode;

    fn compute(mode: Mode) -> Option<Self> {
        mode.0.is_explore_or_combat().then_some(ExploreOrCombat)
    }
}

/// [`Mode`] and [`ExploreOrCombat`], the first in the mode the script world is in when the plugin is added (explore with
/// none): its first transition, at the start, stands for the game's start.
pub struct ModesPlugin;

impl Plugin for ModesPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<StatesPlugin>() {
            app.add_plugins(StatesPlugin);
        }
        let mode = app
            .world()
            .get_resource::<ScriptWorld>()
            .map(|w| w.0.game_mode_controller.mode())
            .unwrap_or_default();
        app.insert_state(Mode(mode)).add_computed_state::<ExploreOrCombat>();
    }
}

/// The controller's switch published (`SwitchMode` 0x00641D30, the frame's head at 0x00641F9A): [`Mode`] set to the mode
/// entered, and the transition run now, so the mode's leave and enter hooks run at the switch's point, before the frame's
/// client pass, and the commands they queue are applied by the end of it. A switch to the mode it left runs its leave and
/// enter too. Nothing where the app has no [`ModesPlugin`].
pub fn publish_switch(world: &mut World, switch: Switch) {
    let Some(mut next) = world.get_resource_mut::<NextState<Mode>>() else {
        return;
    };
    next.set(Mode(switch.entered));
    world.run_schedule(StateTransition);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::world_pass::{
        ClientPass, ClientProjectiles, CreatureStatue, CreatureStep, CreatureTwitch, FrameSwitched,
    };

    /// What the probes saw: the enters of the picker's mode, the transitions, and the mode the client pass found.
    #[derive(Resource, Default)]
    struct Seen {
        enters: usize,
        transitions: usize,
        /// Per client pass: the published mode, core's mode, and the picker's enters run by then.
        client: Vec<(GameMode, GameMode, usize)>,
    }

    /// The world's frame alone over the install, the script world in character creation (which takes a queued request,
    /// and like the picker runs no objects' pass), the host parts' schedules empty but for the client pass's probe.
    fn frame_app(install: std::sync::Arc<daolib_sys::Index>) -> App {
        let mut world = paragon_core::world::World::default();
        world.game_mode_controller.set_mode_for_test(GameMode::CharGen);
        let mut app = App::new();
        app.add_plugins(bevy::time::TimePlugin)
            .insert_resource(crate::world::level::Install(install))
            .insert_resource(ScriptWorld(world))
            .init_resource::<crate::scripting::ScriptCache>()
            .init_resource::<crate::scripting::ScriptTrace>()
            .add_plugins(ModesPlugin)
            .init_resource::<Seen>()
            .init_schedule(FrameSwitched)
            .init_schedule(ClientProjectiles)
            .init_schedule(CreatureTwitch)
            .init_schedule(CreatureStatue)
            .init_schedule(CreatureStep)
            .add_systems(
                OnEnter(Mode(GameMode::PartyPicker)),
                |mut seen: ResMut<Seen>| seen.enters += 1,
            )
            .add_systems(
                ClientPass,
                |state: Res<State<Mode>>, world: Res<ScriptWorld>, mut seen: ResMut<Seen>| {
                    let enters = seen.enters;
                    seen.client
                        .push((state.get().0, world.0.game_mode_controller.mode(), enters));
                },
            )
            .add_systems(
                Last,
                |mut transitions: MessageReader<StateTransitionEvent<Mode>>, mut seen: ResMut<Seen>| {
                    seen.transitions += transitions.read().count();
                },
            )
            .add_systems(Update, crate::scripting::world_pass::world_frame);
        app
    }

    /// When the frame's switch enters a mode, `State<Mode>` shall equal core's mode and the mode's `OnEnter` shall have run
    /// before that frame's client pass (`SwitchMode` at 0x00641F9A, before `ClientAIMaster::Update` at 0x00641FC0); a frame
    /// with no switch shall run no transition.
    #[test]
    fn a_switch_is_published_and_its_enter_run_before_its_frames_client_pass() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut app = frame_app(install);
        app.update();
        {
            let seen = app.world().resource::<Seen>();
            assert_eq!(seen.transitions, 1, "the start's alone");
            assert_eq!(seen.client, [(GameMode::CharGen, GameMode::CharGen, 0)], "no request: no switch");
        }
        app.world_mut()
            .resource_mut::<ScriptWorld>()
            .0
            .set_game_mode(GameMode::PartyPicker, false);
        app.update();
        {
            let seen = app.world().resource::<Seen>();
            assert_eq!(seen.enters, 1);
            assert_eq!(seen.transitions, 2);
            assert_eq!(
                seen.client[1],
                (GameMode::PartyPicker, GameMode::PartyPicker, 1),
                "published, and entered, before the client pass of the switch's frame"
            );
        }
        app.update();
        let seen = app.world().resource::<Seen>();
        assert_eq!((seen.enters, seen.transitions), (1, 2), "a frame with no switch runs no transition");
        assert_eq!(seen.client[2], (GameMode::PartyPicker, GameMode::PartyPicker, 1));
    }
}
