//! The game modes' requirements: the frame, in the order `GameModeController::Update` (0x00641F90) runs it: the
//! switch, then where the mode runs the world the client pass and the objects' update, then the mode's own update.

use super::*;
use crate::math::Vec3;
use crate::scripting::events::{EventData, dispatch_budgeted};
use crate::world::state::object::ObjectType;

/// A case of a mode current and whether the frame runs the part asked of it there.
struct Runs {
    current: GameMode,
    runs: bool,
}

/// Fixture: a frame's seconds.
const FRAME: f32 = 0.016;

/// The switch's host, which records the conversation's deletion.
#[derive(Default)]
struct Passes {
    calls: Vec<&'static str>,
}

impl FrameHost for Passes {
    fn delete_conversation(&mut self, _: &mut World) {
        self.calls.push("delete conversation");
    }
}

/// One frame of the game's walk ([`crate::frame::walk_frame`]) with `host` the switch's: what the switch called on it,
/// then "client pass" where the client pass's host part found its walk running, "update objects" where the pass took an
/// object, "mode update" where a mode was current for its update. `at_step` is told the game at each creature's step.
fn frame(w: &mut World, host: &mut Passes, at_step: &mut dyn FnMut(&World, u32)) {
    let mut parts = Vec::new();
    let mut f = crate::scripting::delivery::functions(w);
    crate::frame::walk_frame(
        &mut f.game,
        host,
        0.0,
        FRAME,
        &crate::frame::OpenHost,
        &mut |f, part| match part {
            crate::frame::HostPart::Client if !f.world.client_update_held() => parts.push("client pass"),
            crate::frame::HostPart::Step(turn) => at_step(f.world, turn.id),
            _ => {}
        },
    );
    if !w.slice().order().is_empty() {
        parts.push("update objects");
    }
    if w.game_mode_controller().mode() != GameMode::Invalid {
        parts.push("mode update");
    }
    host.calls.extend(parts);
}

/// The hero listed in the AI's level 0, active, so the objects' pass takes it.
fn hero_listed(mut w: World) -> World {
    let hero = w.hero();
    if let Some(o) = w.activity_mut(hero) {
        o.active = true;
    }
    crate::ai::ai_level::store_ai_level(&mut w, hero, 0);
    w
}

/// A move order, as a click's handler or the mode's update gives the controlled creature one.
fn move_order() -> crate::game::commands::CommandData {
    crate::game::commands::CommandData {
        kind: crate::game::commands::MOVE_TO_LOCATION,
        ..Default::default()
    }
}

/// A case of a frame: the world it starts in, the passes that run, in order.
struct Frame {
    case: &'static str,
    start: fn() -> World,
    calls: &'static [&'static str],
}

/// When a frame runs, the game mode controller shall in this order: switch, run the client pass and the objects'
/// update where the new mode runs the world, run that mode's update; with no mode, none.
/// [Update 0x00641F90: SwitchMode at 0x00641F9A, slot +0x48 at 0x00641FA8, ClientAIMaster::Update 0x0064A2D0,
/// AIMaster::UpdateObjects 0x0064B010, the mode's slot 8]
#[test]
fn a_frame_switches_then_runs_the_passes_then_the_modes_update() {
    #[rustfmt::skip]
    let cases = [
        Frame { case: "a finished conversation left at the frame's head", start: || { let mut w = world_in(GameMode::Dialog); w.mark_dialogue_finished(); w }, calls: &["delete conversation", "client pass", "update objects", "mode update"] },
        Frame { case: "a conversation", start: || world_in(GameMode::Dialog), calls: &["client pass", "update objects", "mode update"] },
        Frame { case: "the party picker entered at the frame's head", start: || { let mut w = world(); w.set_game_mode(GameMode::PartyPicker, false); w }, calls: &["mode update"] },
        Frame { case: "the picker left for explore at the frame's head", start: || { let mut w = world_in(GameMode::PartyPicker); w.finish_party_picker(); w }, calls: &["client pass", "update objects", "mode update"] },
        Frame { case: "no mode", start: || { let mut w = world(); w.game_mode_controller_mut().set_mode_for_test(GameMode::Invalid); w }, calls: &[] },
    ];
    for Frame { case, start, calls } in cases {
        let mut w = hero_listed(start());
        let mut host = Passes::default();
        frame(&mut w, &mut host, &mut |_, _| {});
        assert_eq!(host.calls, calls, "{case}");
    }
}

/// Whenever the current mode is Cutscene, Fixed, Loading, Movie, CharGen or PartyPicker, the game mode controller shall
/// never update an object in a frame; in every other mode it shall. [Update 0x00641F90: slot +0x48 at 0x00641FA8, each
/// mode's slot 18]
#[test]
fn the_frame_updates_objects_only_in_a_mode_that_runs_the_world() {
    use GameMode::*;
    let mut w = world();
    let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
    #[rustfmt::skip]
    let cases = [
        Runs { current: Explore, runs: true },
        Runs { current: Combat, runs: true },
        Runs { current: Dead, runs: true },
        Runs { current: Gui, runs: true },
        Runs { current: Dialog, runs: true },
        Runs { current: Pregame, runs: true },
        Runs { current: FlyCam, runs: true },
        Runs { current: Cutscene, runs: false },
        Runs { current: Fixed, runs: false },
        Runs { current: Loading, runs: false },
        Runs { current: Movie, runs: false },
        Runs { current: CharGen, runs: false },
        Runs { current: PartyPicker, runs: false },
    ];
    for Runs { current, runs } in cases {
        w.game_mode_controller_mut().set_mode_for_test(current);
        assert_eq!(!w.update_held(c), runs, "the objects' update, {current:?}");
        assert_eq!(!w.client_update_held(), runs, "the client pass, {current:?}");
    }
}

/// Whenever the current mode is Fixed, Movie or PartyPicker, the game mode controller shall never deliver a queued
/// event; where the world runs, and in CharGen, it shall deliver it in that frame. [Update 0x00641F90 at 0x00641FA8;
/// GameModeCharGen's own drain 0x007193C0]
#[test]
fn the_frame_delivers_queued_events_only_where_the_world_runs_and_in_character_creation() {
    use GameMode::*;
    #[rustfmt::skip]
    let cases = [
        Runs { current: Explore, runs: true },
        Runs { current: Combat, runs: true },
        Runs { current: Dead, runs: true },
        Runs { current: Gui, runs: true },
        Runs { current: Dialog, runs: true },
        Runs { current: Pregame, runs: true },
        Runs { current: CharGen, runs: true },
        Runs { current: Fixed, runs: false },
        Runs { current: Movie, runs: false },
        Runs { current: PartyPicker, runs: false },
    ];
    for Runs {
        current,
        runs: delivers,
    } in cases
    {
        let mut w = world();
        w.game_mode_controller_mut().set_mode_for_test(current);
        let mut event = EventData::new(100);
        event.target = w.hero();
        w.add_event_now(event.target, event);
        dispatch_budgeted(&mut w, &mut NoScripts, &crate::game::NO_TABLES);
        assert_eq!(w.queue_len() == 0, delivers, "{current:?}");
    }
}

/// When a mode's update gives an order, the game mode controller shall first step it in the next frame's object pass;
/// an order an input handler gave before the frame is stepped in that frame. [EclipseGame::Update 0x00412EB0: input
/// before CClientExoApp::FrameUpdate 0x005D7560; Update 0x00641F90: UpdateObjects, then the mode's slot 8]
#[test]
fn an_order_the_modes_update_gives_is_met_by_the_next_frames_object_pass() {
    let mut w = hero_listed(world());
    let hero = w.hero();
    let mut host = Passes::default();
    let mut met = Vec::new();
    w.add_command(hero, move_order());
    for _ in 0..2 {
        frame(&mut w, &mut host, &mut |w, id| {
            if id == hero {
                met.push(w.orders(id).map_or(0, |o| o.commands.len()));
            }
        });
        // The mode's update, after the walk, gives the controlled creature a move.
        w.add_command(hero, move_order());
    }
    assert_eq!(
        met,
        [1, 2],
        "the handler's order in its own frame, the mode's in the next"
    );
}

/// When a frame enters a cut, the game mode controller shall hold the world clock at that frame's time, the frame's
/// clock being advanced before the switch. [CClientExoApp::FrameUpdate 0x005D7560: EC::WorldTimer::Advance 0x00A35A10
/// before Update 0x00641F90]
#[test]
fn the_frames_clock_advances_before_the_switch() {
    let mut w = world();
    update(&mut w, 1.0);
    w.load_cutscene("cut".to_owned(), Vec::new());
    update(&mut w, 2.0);
    assert_eq!(mode(&w), GameMode::Cutscene);
    assert_eq!(w.clock().now, 2.0, "the frame that entered the cut advanced first");
    update(&mut w, 3.0);
    assert_eq!(w.clock().now, 2.0, "held from then");
}

/// Whenever the current mode is Invalid, Loading, GUI or PartyPicker, a mode's update shall never reach
/// `CCModule::Update` (the plot actions' cooldowns); in every other mode (`Explore`, `Combat`, `Dead`, `Dialog`,
/// `Cutscene`, `FlyCam`, `Fixed`, `Pregame`, `Movie`, `CharGen`) the frame's `ModeUpdate` step shall update the module
/// by the frame's seconds after the objects' pass, even when the mode runs no world.
/// [GameModeController::Update 0x00641F90: slot +0x20 at 0x00641FEA; GameMode::Update 0x00694640: the module at
/// 0x006946AC, slot 0x50 at 0x006946B9; UpdateCooldowns 0x006FC7B0]
#[test]
fn the_module_is_updated_only_where_the_mode_allows() {
    use GameMode::*;

    let mut w = hero_listed(world());
    let hero = w.hero();
    w.party_state_mut().selection.put(&[hero]);
    w.plots_mut().actions.load_table([(1, 1)]);
    // Only a shown action counts down (UpdateCooldowns 0x006FC7B0 walks the shown list, 0x006FC7F2).
    w.plots_mut().actions.set_state(1, 1);
    w.plots_mut().actions.set_set(1);
    w.plots_mut().actions.set_plot_action_cooldown(1, 30.0, 7, 0, 0, "");
    for Runs { current, runs } in [
        Runs {
            current: Invalid,
            runs: false,
        },
        Runs {
            current: Explore,
            runs: true,
        },
        Runs {
            current: Combat,
            runs: true,
        },
        Runs {
            current: Dead,
            runs: true,
        },
        Runs {
            current: Gui,
            runs: false,
        },
        Runs {
            current: Dialog,
            runs: true,
        },
        Runs {
            current: Cutscene,
            runs: true,
        },
        Runs {
            current: FlyCam,
            runs: true,
        },
        Runs {
            current: Fixed,
            runs: true,
        },
        Runs {
            current: Pregame,
            runs: true,
        },
        Runs {
            current: Loading,
            runs: false,
        },
        Runs {
            current: Movie,
            runs: true,
        },
        Runs {
            current: CharGen,
            runs: true,
        },
        Runs {
            current: PartyPicker,
            runs: false,
        },
    ] {
        if current == Loading {
            w.ask_game_load();
            w.update_game_mode(&mut NoHost);
        } else {
            w.game_mode_controller_mut().set_mode_for_test(current);
        }
        let before = w.plots().actions.cooldowns[&1].remaining;
        let mut at_step = None;
        let mut host = Passes::default();
        frame(&mut w, &mut host, &mut |w, id| {
            if id == hero {
                at_step = Some(w.plots().actions.cooldowns[&1].remaining);
            }
        });
        if let Some(step_val) = at_step {
            assert_eq!(step_val, before, "{current:?}: not before objects' step");
        }
        let after = w.plots().actions.cooldowns[&1].remaining;
        let expected = if runs { FRAME } else { 0.0 };
        assert!(
            ((before - after) - expected).abs() < 1e-6,
            "{current:?}: delta {}, expected {expected}",
            before - after
        );
    }
}

/// When the frame runs `ModeUpdate`, the explore mode's colour fade shall advance only in `Explore` and `Combat`, after
/// the objects' pass; in every other mode the colour fade value stays unchanged.
/// [GameModeExplore::Update 0x00712F90 at 0x0071318F..0x00713238; GameModeCombat::Update 0x0076E6C0]
#[test]
fn the_explore_colour_fade_steps_in_mode_update_only_for_explore_and_combat() {
    use GameMode::*;

    const HOLD_AND_FADE: f32 = 2.5;
    for current in [
        Invalid,
        Explore,
        Combat,
        Dead,
        Gui,
        Dialog,
        Cutscene,
        FlyCam,
        Fixed,
        Pregame,
        Loading,
        Movie,
        CharGen,
        PartyPicker,
    ] {
        let mut w = hero_listed(world());
        let hero = w.hero();
        match current {
            Loading => {
                w.ask_game_load();
                w.update_game_mode(&mut NoHost);
            }
            Movie => {
                w.play_movie("intro.bik");
                w.update_game_mode(&mut NoHost);
            }
            other => w.game_mode_controller_mut().set_mode_for_test(other),
        }
        w.frame_effects_mut().set_colour_fade(1.0);
        let mut at_step = None;
        let mut f = crate::scripting::delivery::functions(&mut w);
        crate::frame::walk_frame(
            &mut f.game,
            &mut NoHost,
            0.0,
            HOLD_AND_FADE,
            &crate::frame::OpenHost,
            &mut |f, part| {
                if matches!(part, crate::frame::HostPart::Step(turn) if turn.id == hero) {
                    at_step = Some(f.world.frame_effects().colour_fade());
                }
            },
        );
        if let Some(step_val) = at_step {
            assert_eq!(step_val, 1.0, "{current:?}: fade unchanged during objects' step");
        }
        let expected = if current.is_explore_or_combat() { 0.75 } else { 1.0 };
        assert_eq!(w.frame_effects().colour_fade(), expected, "{current:?}");
    }
}

/// Whenever the current mode is `Dialog` or `Cutscene`, `GameMode::Update`'s tail shall update LOD only while no movie
/// plays; in `Loading` only while its LOD gate is set; and in every other mode always.
/// [GameMode::Update 0x00694640 at 0x00694659; GameModeDialog::ShouldUpdateLod 0x00692200;
/// GameModeLoading::ShouldUpdateLod 0x006C58E0; Stub::ReturnTrue 0x004137C0]
#[test]
fn the_lod_pass_runs_only_where_the_modes_slot_allows() {
    use GameMode::*;

    for mode in [
        Explore,
        Combat,
        Dead,
        Gui,
        FlyCam,
        Fixed,
        Pregame,
        Movie,
        CharGen,
        PartyPicker,
    ] {
        for movie_playing in [false, true] {
            for loading_lod in [false, true] {
                assert!(
                    mode.should_update_lod(movie_playing, loading_lod),
                    "{mode:?} movie={movie_playing} lod={loading_lod}"
                );
            }
        }
    }
    for scene in [Dialog, Cutscene] {
        for loading_lod in [false, true] {
            assert!(scene.should_update_lod(false, loading_lod), "{scene:?} no movie");
            assert!(!scene.should_update_lod(true, loading_lod), "{scene:?} movie playing");
        }
    }
    for movie_playing in [false, true] {
        assert!(!Loading.should_update_lod(movie_playing, false), "loading gate off");
        assert!(Loading.should_update_lod(movie_playing, true), "loading gate on");
    }
}

/// Across every mode, perception and ambient barks shall run only in `Explore` and `Combat`, the resting look shall
/// follow the camera only in `Explore`, and the floaty layer shall update in every mode except `Loading`.
/// [GameModeExplore::RunsPerception 0x0070B690; RunsAmbientDialog 0x0070B6A0; UpdateLookAtOffset 0x0070B7D0;
/// CClientExoApp::UpdateGUI 0x005D5460 at 0x005D5492]
#[test]
fn the_modes_slots_gate_perception_barks_floaty_layer_and_resting_look() {
    use GameMode::*;

    for mode in [
        Invalid,
        Explore,
        Combat,
        Dead,
        Gui,
        Dialog,
        Cutscene,
        FlyCam,
        Fixed,
        Pregame,
        Loading,
        Movie,
        CharGen,
        PartyPicker,
    ] {
        let explore_or_combat = matches!(mode, Explore | Combat);
        assert_eq!(mode.perceives(), explore_or_combat, "perceives {mode:?}");
        assert_eq!(mode.ambient_barks(), explore_or_combat, "barks {mode:?}");
        assert_eq!(mode.updates_look_at_offset(), mode == Explore, "look_at {mode:?}");
        assert_eq!(mode.floaty_layer_updates(), mode != Loading, "floaty {mode:?}");
    }
}
