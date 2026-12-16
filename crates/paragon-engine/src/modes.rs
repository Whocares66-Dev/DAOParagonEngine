//! The game mode as Bevy's state (#532): core's controller decides every switch and owns the current mode
//! (`paragon_core::game_modes::game_mode_controller`), and each switch it made is published as `State<GameMode>`, at
//! the switch's own point of the frame ([`publish_switch`], core's, from the frame's head at `HostPart::Switched`), for
//! the app to read. `GameMode` is the state itself and [`ExploreOrCombat`] the state computed from it, both core's;
//! this module is the app's side: the plugin that installs them, and a run condition.
//!
//! Why the switch itself is not Bevy's: `bevy_state` writes `State` before any `OnExit` runs, while the exe's leave
//! runs under the old mode; the mode finally entered is chosen only after the leave (the switch's second take); and
//! scripts run inside the take, the leave, the enter and event 60 (`SwitchMode` 0x00641D30). So the controller stays
//! one exclusive rule in core, and `State<GameMode>` is its published view: it changes where core's mode changes, in
//! the frame of the switch and before that frame's client pass, and a frame with no switch runs no transition.
//!
//! What the state gives the app: `OnEnter`/`OnExit` of a mode, and of [`ExploreOrCombat`], for what follows a mode's
//! enter and leave; `StateTransitionEvent<GameMode>` for what needs the mode left and the mode entered together, or
//! what follows every switch of a kind (the camera rig cleared and the idle cursor seeded on a switch into a mode,
//! `GameMode::has_enter`; the party's area slots let go on a scene's, `GameMode::releases_party_area_slots`);
//! `PreviousState<GameMode>` for the mode left; `run_if(in_state(..))` for a system that runs only in a mode.
//!
//! The rules for what reads it:
//! - No system of a transition schedule (`OnEnter`, `OnExit` or `OnTransition` of `GameMode` or [`ExploreOrCombat`], or
//!   a reader of `StateTransitionEvent<GameMode>` in `StateTransition`) writes the rules' world (a `ResMut` of their
//!   state or of one of their resources): the switch's scripts and random draws
//!   are core's, inside the switch, in the exe's order.
//! - Event 60 (`GAMEMODE_CHANGE`) stays core's, delivered inside the switch after the HUD (0x00641F72): never a reader
//!   of `StateTransitionEvent`, which `OnTransition` precedes and the enter's scripts would have run before.
//! - A system that reads messages is not gated by `run_if` on the mode: its messages would wait unread while it is off
//!   and be handled late when the mode comes back. Its gate stays in its body.
//! - `NextState<GameMode>` is written by [`publish_switch`] alone, and never with `PendingIfDifferent`: the take has
//!   already dropped an unforced request for the current mode, so a switch it made, a forced re-entry of the current
//!   mode included, is a leave and an enter.

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use paragon_core::game_modes::game_mode_controller::GameModeController;
pub use paragon_core::game_modes::game_mode_controller::publish_switch;
pub use paragon_core::gui::ExploreOrCombat;
use paragon_core::gui::GameMode;

/// `GameMode` as Bevy's state and [`ExploreOrCombat`], the first in the mode the script world is in when the plugin is
/// added (explore with none): its first transition, at the start, stands for the game's start.
pub struct ModesPlugin;

impl Plugin for ModesPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<StatesPlugin>() {
            app.add_plugins(StatesPlugin);
        }
        let mode = app
            .world()
            .get_resource::<GameModeController>()
            .map_or_default(GameModeController::mode);
        app.insert_state(mode).add_computed_state::<ExploreOrCombat>();
    }
}

/// A run condition: the published mode answers `rule`, one of core's answers of a mode (`GameMode`); false with no
/// published mode.
pub fn mode_is(rule: fn(GameMode) -> bool) -> impl FnMut(Option<Res<State<GameMode>>>) -> bool + Clone {
    move |mode: Option<Res<State<GameMode>>>| mode.is_some_and(|mode| rule(*mode.get()))
}

/// For tests: `mode` made current in core with no leave, no enter and no event (`set_mode_for_test`), and published as
/// a switch to it, so the app's hooks for the mode run.
#[cfg(test)]
pub fn enter_for_test(world: &mut World, mode: GameMode) {
    let left = {
        let mut controller = world.resource_mut::<GameModeController>();
        let left = controller.mode();
        controller.set_mode_for_test(mode);
        left
    };
    publish_switch(
        world,
        paragon_core::game_modes::game_mode_controller::Switch { entered: mode, left },
    );
}

/// For tests: the controller's update with no host (`World::update_game_mode`), and the switch it made published as the
/// frame's head publishes it.
#[cfg(test)]
pub fn update_for_test(world: &mut World) {
    let switch = paragon_core::world::World::from_ecs_mut(world)
        .update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
    if let Some(switch) = switch {
        publish_switch(world, switch);
    }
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
    fn frame_app(install: std::sync::Arc<paragon_assets::Index>) -> App {
        let mut world = paragon_core::world::World::default();
        world.game_mode_controller_mut().set_mode_for_test(GameMode::CharGen);
        let mut app = App::new();
        world.move_into(app.world_mut());
        app.add_plugins(bevy::time::TimePlugin)
            .insert_resource(crate::world::level::Install(install))
            .init_resource::<crate::scripting::ScriptCache>()
            .init_resource::<crate::scripting::ScriptTrace>()
            .init_resource::<Time<crate::frame::Frame>>()
            .add_plugins(ModesPlugin)
            .init_resource::<Seen>()
            .init_schedule(FrameSwitched)
            .init_schedule(ClientProjectiles)
            .init_schedule(CreatureTwitch)
            .init_schedule(CreatureStatue)
            .init_schedule(CreatureStep)
            .add_systems(OnEnter(GameMode::PartyPicker), |mut seen: ResMut<Seen>| {
                seen.enters += 1;
            })
            .add_systems(
                ClientPass,
                |state: Res<State<GameMode>>, controller: Res<GameModeController>, mut seen: ResMut<Seen>| {
                    let enters = seen.enters;
                    seen.client.push((*state.get(), controller.mode(), enters));
                },
            )
            .add_systems(
                Last,
                |mut transitions: MessageReader<StateTransitionEvent<GameMode>>, mut seen: ResMut<Seen>| {
                    seen.transitions += transitions.read().count();
                },
            )
            .add_systems(Update, crate::scripting::world_pass::world_frame);
        app
    }

    /// When the frame's switch enters a mode, `State<GameMode>` shall equal core's mode and the mode's `OnEnter` shall
    /// have run before that frame's client pass (`SwitchMode` at 0x00641F9A, before `ClientAIMaster::Update` at
    /// 0x00641FC0); a frame with no switch shall run no transition.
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
            assert_eq!(
                seen.client,
                [(GameMode::CharGen, GameMode::CharGen, 0)],
                "no request: no switch"
            );
        }
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_game_mode(GameMode::PartyPicker, false, None);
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
        assert_eq!(
            (seen.enters, seen.transitions),
            (1, 2),
            "a frame with no switch runs no transition"
        );
        assert_eq!(seen.client[2], (GameMode::PartyPicker, GameMode::PartyPicker, 1));
    }

    /// What the hooks of a switch ran, in order.
    #[derive(Resource, Default)]
    struct Hooks(Vec<&'static str>);

    /// A switch between explore and combat shall run the hooks of [`ExploreOrCombat`]'s exit and enter, as the combat
    /// mode's own `Enter` and `Leave` run the explore mode's (`GameModeCombat::Enter` 0x0076E5B0, `Leave` 0x0076E630):
    /// each transition of the mode is one of the computed state too, its value the same included.
    #[test]
    fn a_switch_between_explore_and_combat_runs_the_explore_or_combat_hooks() {
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.add_plugins(ModesPlugin)
            .init_resource::<Hooks>()
            .add_systems(OnExit(ExploreOrCombat), |mut h: ResMut<Hooks>| {
                h.0.push("leave");
            })
            .add_systems(OnEnter(ExploreOrCombat), |mut h: ResMut<Hooks>| {
                h.0.push("enter");
            });
        app.update();
        for mode in [GameMode::Explore, GameMode::Combat, GameMode::Explore] {
            app.world_mut()
                .resource_mut::<GameModeController>()
                .set_game_mode(mode, true, None);
            update_for_test(app.world_mut());
            assert_eq!(*app.world().resource::<State<GameMode>>().get(), mode);
        }
        app.world_mut().resource_mut::<Hooks>().0.clear();
        for mode in [GameMode::Combat, GameMode::Explore] {
            app.world_mut()
                .resource_mut::<GameModeController>()
                .set_game_mode(mode, true, None);
            update_for_test(app.world_mut());
        }
        assert_eq!(app.world().resource::<Hooks>().0, ["leave", "enter", "leave", "enter"]);
    }

    /// When a forced request for the current mode is taken, the switch shall run that mode's leave hooks, then its
    /// enter hooks, once each, at the switch: the exe leaves and enters again (`TakeRequest` takes a forced request for
    /// the current mode, 0x00640D3E; `SwitchMode` 0x00641D30 calls the Leave at 0x00641DB0 and the Enter at
    /// 0x00641E8B), where a mode compared with the last frame's sees no change.
    #[test]
    fn a_forced_request_for_the_current_mode_runs_its_leave_and_enter_hooks_once() {
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.add_plugins(ModesPlugin)
            .init_resource::<Hooks>()
            .add_systems(OnExit(ExploreOrCombat), |mut h: ResMut<Hooks>| {
                h.0.push("leave explore or combat");
            })
            .add_systems(OnExit(GameMode::Explore), |mut h: ResMut<Hooks>| {
                h.0.push("leave explore");
            })
            .add_systems(OnEnter(GameMode::Explore), |mut h: ResMut<Hooks>| {
                h.0.push("enter explore");
            })
            .add_systems(OnEnter(ExploreOrCombat), |mut h: ResMut<Hooks>| {
                h.0.push("enter explore or combat");
            });
        app.update();
        app.world_mut().resource_mut::<Hooks>().0.clear();
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_game_mode(GameMode::Explore, true, None);
        update_for_test(app.world_mut());
        assert_eq!(
            app.world().resource::<Hooks>().0,
            [
                "leave explore or combat",
                "leave explore",
                "enter explore",
                "enter explore or combat"
            ]
        );
        app.update();
        update_for_test(app.world_mut());
        assert_eq!(app.world().resource::<Hooks>().0.len(), 4, "once: the force is used up");
    }

    /// The pairs of systems of a transition schedule that touch the same data, one writing it, with no order between
    /// them.
    fn conflicts(world: &mut World, label: impl bevy::ecs::schedule::ScheduleLabel) -> Vec<(String, String)> {
        world
            .try_schedule_scope(label, |world, schedule| {
                if let Err(error) = schedule.initialize(world) {
                    panic!("the schedule does not build: {error}");
                }
                let names: bevy::platform::collections::HashMap<_, String> = schedule
                    .systems()
                    .map_or_default(|systems| systems.map(|(key, system)| (key, system.name().to_string())).collect());
                schedule
                    .graph()
                    .conflicting_systems()
                    .0
                    .iter()
                    .map(|(a, b, _)| {
                        (
                            names.get(a).cloned().unwrap_or_default(),
                            names.get(b).cloned().unwrap_or_default(),
                        )
                    })
                    .collect()
            })
            .expect("the hooks' schedule is registered")
    }

    /// The hooks of one enter or leave run in no order among themselves, where the exe's enter runs its acts in one
    /// (`GameModeExplore::Enter` 0x0070E820: the default character 0x0070E959, the glow's key 0x0070E9E1, the pending
    /// target +0xBC), so no two hooks of one transition shall touch the same state with one of them writing it: each
    /// transition schedule the real plugins fill shall build with no such pair.
    #[test]
    fn the_hooks_of_one_transition_write_disjoint_state() {
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.add_plugins((ModesPlugin, crate::input::InputPlugin, crate::render::glow::GlowPlugin));
        #[cfg(feature = "gui")]
        {
            crate::ui::gui::add_mode_hooks(&mut app);
            let pairs = conflicts(app.world_mut(), OnEnter(GameMode::PartyPicker));
            assert!(pairs.is_empty(), "the picker's enter: {pairs:?}");
        }
        let pairs = conflicts(app.world_mut(), OnEnter(ExploreOrCombat));
        assert!(pairs.is_empty(), "explore's enter: {pairs:?}");
        let pairs = conflicts(app.world_mut(), OnExit(ExploreOrCombat));
        assert!(pairs.is_empty(), "explore's leave: {pairs:?}");
    }

    /// A frame's host for the agreement test: it refuses conversations while `refuse` is set, and a conversation's
    /// leave files `during_leave`'s request (an end action asking for a mode).
    #[derive(Default)]
    struct Host {
        refuse: bool,
        during_leave: Option<GameMode>,
    }

    impl paragon_core::game_modes::game_mode_controller::FrameHost for Host {
        fn accept_conversation(
            &mut self,
            _world: &mut paragon_core::world::World,
            _request: paragon_core::gui::ConversationRequest,
        ) -> bool {
            !self.refuse
        }

        fn delete_conversation(&mut self, world: &mut paragon_core::world::World) {
            if let Some(mode) = self.during_leave.take() {
                world.set_game_mode(mode, false);
            }
        }
    }

    /// A frame as the frame's head runs it: `ask` files what the frame's requests are, the controller's update with
    /// `host`, its switch published, then the app's frame. Asserts the published mode is core's, and the mode left
    /// core's too where there was a switch; answers the mode.
    fn frame(app: &mut App, host: &mut Host, ask: impl FnOnce(&mut paragon_core::world::World)) -> GameMode {
        let rules = paragon_core::world::World::from_ecs_mut(app.world_mut());
        ask(rules);
        let switch = rules.update_game_mode(host);
        if let Some(switch) = switch {
            publish_switch(app.world_mut(), switch);
        }
        app.update();
        let controller = app.world().resource::<GameModeController>();
        let (mode, left) = (controller.mode(), controller.previous_mode());
        assert_eq!(
            *app.world().resource::<State<GameMode>>().get(),
            mode,
            "the published mode"
        );
        if switch.is_some() {
            assert_eq!(
                *app.world().resource::<PreviousState<GameMode>>().get(),
                left,
                "the mode left"
            );
        }
        mode
    }

    /// After a run of frames with requests of every kind (queued, base, forced, refused, merged by a leave's request),
    /// the published mode shall equal core's mode at the end of every frame, and the mode left core's after each
    /// switch: `SwitchMode` (0x00641D30) is the one place the mode changes, storing the mode left (+0x88, 0x00641DA4)
    /// and the mode entered (+0x78, 0x00641E2C).
    #[test]
    fn the_published_mode_agrees_with_cores_after_every_kind_of_request() {
        use GameMode::{Dialog, Explore, Gui};
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.add_plugins(ModesPlugin);
        app.update();
        let mut host = Host::default();
        let talk = |w: &mut paragon_core::world::World| {
            let owner = w.hero();
            w.ask_conversation(paragon_core::gui::ConversationRequest {
                owner,
                other: paragon_core::scripting::value::OBJECT_INVALID,
                tag: "talker".to_owned(),
                file: "talk".to_owned(),
                forced: false,
            });
        };
        assert_eq!(frame(&mut app, &mut host, |_| {}), Explore, "nothing asked");
        assert_eq!(
            frame(&mut app, &mut host, paragon_core::world::World::ask_gui_mode),
            Gui,
            "queued"
        );
        assert_eq!(
            frame(&mut app, &mut host, |w| assert!(w.finish_gui_mode())),
            Explore,
            "the base"
        );
        assert_eq!(
            frame(&mut app, &mut host, |w| w.set_game_mode(Explore, true)),
            Explore,
            "forced"
        );
        host.refuse = true;
        let refused = |w: &mut paragon_core::world::World| {
            talk(w);
            w.set_game_mode(Gui, false);
        };
        assert_eq!(frame(&mut app, &mut host, refused), Gui, "refused, the next taken");
        assert_eq!(frame(&mut app, &mut host, |w| assert!(w.finish_gui_mode())), Explore);
        host.refuse = false;
        assert_eq!(frame(&mut app, &mut host, talk), Dialog, "accepted");
        assert_eq!(frame(&mut app, &mut host, |_| {}), Dialog, "not finished");
        host.during_leave = Some(Gui);
        assert_eq!(
            frame(&mut app, &mut host, |w| assert!(w.mark_dialogue_finished())),
            Gui,
            "the leave's request merged into the switch"
        );
        assert_eq!(frame(&mut app, &mut host, |w| assert!(w.finish_gui_mode())), Explore);
    }
}
