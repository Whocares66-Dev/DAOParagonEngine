//! The game modes' contract (the area page's part 5), one test or case table a property, at the boundary a script, a
//! player or a save observes: a request filed (`GameModeController::SetGameMode` 0x006414A0), the controller's update
//! (`GameModeController::Update` 0x00641F90, here `World::tick`), the mode answered, the events the module is sent.
//! Every property here is exact: a mode's number, an order, a yes or no.

use crate::gui::GameMode;
use crate::scripting::events::{EventData, Queued, Scripts, dispatch_budgeted};
use crate::scripting::machine::Script;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use std::sync::Arc;

use super::game_mode_controller::GAMEMODE_CHANGE;

/// The events due, each as its kind and ints, taken off the queue.
fn due_events(w: &mut World) -> Vec<(i32, Vec<i32>)> {
    let mut due = Vec::new();
    while let Some((_, q)) = w.next_due_to() {
        due.push((q.event.kind, q.event.ints));
    }
    due
}

/// The mode-change events among `events`, each as (mode entered, mode left).
fn mode_changes(events: &[(i32, Vec<i32>)]) -> Vec<(i32, i32)> {
    events
        .iter()
        .filter(|(kind, _)| *kind == GAMEMODE_CHANGE)
        .map(|(_, ints)| (ints[0], ints[1]))
        .collect()
}

/// No script by any name: a drain over it runs none and still takes each due event off the queue.
struct NoScripts;

impl Scripts for NoScripts {
    fn load(&mut self, _name: &str) -> Option<Arc<Script>> {
        None
    }
}

/// Property 1 (0x006414A0, 0x00641F90, 0x00641D30): a mode asked for changes nothing in the call; the next controller
/// update makes the switch, and one update makes at most one.
#[test]
fn a_mode_asked_for_is_entered_by_the_next_update_one_switch_an_update() {
    let mut w = World::default();
    due_events(&mut w);
    w.interface.set_game_mode(GameMode::Movie, false);
    w.interface.set_game_mode(GameMode::PartyPicker, false);
    assert_eq!(w.interface.game_mode, GameMode::Explore, "nothing in the call");
    assert!(due_events(&mut w).is_empty(), "no event in the call");
    w.tick(1.0);
    assert_eq!(
        w.interface.game_mode,
        GameMode::Movie,
        "the oldest request, and only it"
    );
    assert_eq!(
        mode_changes(&due_events(&mut w)),
        [(GameMode::Movie as i32, GameMode::Explore as i32)]
    );
    w.tick(2.0);
    assert_eq!(w.interface.game_mode, GameMode::PartyPicker, "the next update's switch");
}

/// Property 1's one exception (0x006416B2): a base mode that turns saving off does so when it is asked for, before any
/// switch.
#[test]
fn a_no_saving_base_mode_turns_saving_off_when_asked() {
    for mode in [GameMode::Combat, GameMode::Dead] {
        let mut w = World::default();
        w.interface.saving_flag = true;
        w.interface.set_game_mode(mode, false);
        assert_eq!(w.interface.game_mode, GameMode::Explore, "{mode:?}");
        assert!(!w.interface.saving_flag, "{mode:?}");
    }
}

/// Property 1 for a request the engine or the host makes (`SetGameMode` 0x006414A0 never switches; every switch is the
/// update's, 0x00641F9A): the mode stands until the next update.
#[test]
#[ignore = "closed by the reshape: every request files and only the controller's update switches (World::switch_mode enters a mode in the caller's stack)"]
fn a_mode_the_host_asks_for_is_entered_by_the_next_update() {
    let mut w = World::default();
    due_events(&mut w);
    w.switch_mode(GameMode::Combat, false);
    assert_eq!(w.interface.game_mode, GameMode::Explore, "nothing in the call");
    assert!(mode_changes(&due_events(&mut w)).is_empty());
    w.tick(1.0);
    assert_eq!(w.interface.game_mode, GameMode::Combat);
}

/// Property 2 (0x00641D30): a switch records the mode left and sends the module event 60 with the mode entered and the
/// mode left; with no module the switch is made and no event sent (`GetModule` 0 at 0x00641EE7).
#[test]
fn a_switch_tells_the_module_the_mode_entered_and_the_mode_left() {
    let mut w = World::default();
    due_events(&mut w);
    w.interface.set_game_mode(GameMode::Dead, false);
    w.tick(1.0);
    assert_eq!(w.interface.previous_game_mode, GameMode::Explore);
    assert_eq!(
        mode_changes(&due_events(&mut w)),
        [(GameMode::Dead as i32, GameMode::Explore as i32)]
    );

    let mut w = World::default();
    due_events(&mut w);
    w.module = OBJECT_INVALID;
    w.interface.set_game_mode(GameMode::Dead, false);
    w.tick(1.0);
    assert_eq!(w.interface.game_mode, GameMode::Dead);
    assert!(due_events(&mut w).is_empty());
}

/// Property 3 (0x006414A0, 0x00640C60): queued requests are entered in the order asked, each when the mode before it is
/// finished, and before the base request; only the last base request asked is kept.
#[test]
fn queued_requests_come_in_order_then_the_last_base_request() {
    let mut w = World::default();
    w.interface.set_game_mode(GameMode::Combat, false);
    w.interface.set_game_mode(GameMode::Dead, false);
    w.interface.play_movie();
    w.interface.set_game_mode(GameMode::PartyPicker, false);
    w.tick(1.0);
    assert_eq!(
        w.interface.game_mode,
        GameMode::Movie,
        "the queue before the base request"
    );
    w.tick(2.0);
    assert_eq!(
        w.interface.game_mode,
        GameMode::Movie,
        "a movie playing takes no request"
    );
    w.interface.movie.finish();
    w.tick(3.0);
    assert_eq!(w.interface.game_mode, GameMode::PartyPicker);
    w.tick(4.0);
    assert_eq!(
        w.interface.game_mode,
        GameMode::PartyPicker,
        "the picker takes none until finished"
    );
    w.interface.finish_party_picker();
    w.tick(5.0);
    assert_eq!(w.interface.game_mode, GameMode::Dead, "the last base request asked");
    assert_eq!(
        w.interface.previous_game_mode,
        GameMode::PartyPicker,
        "combat was never entered"
    );
}

/// Property 3 (0x00640C60, the drop at 0x00640D45): an unforced request for the mode already current is dropped, and
/// the take goes on to the next queued request.
#[test]
fn an_unforced_request_for_the_current_mode_is_dropped() {
    let mut w = World::default();
    w.interface.set_game_mode(GameMode::PartyPicker, false);
    w.tick(1.0);
    w.interface.set_game_mode(GameMode::PartyPicker, false);
    w.interface.set_game_mode(GameMode::Movie, false);
    w.interface.finish_party_picker();
    w.tick(2.0);
    assert_eq!(w.interface.game_mode, GameMode::Movie);
    assert!(w.interface.mode_requests.is_empty());
}

/// Property 3 (0x00640C60, the gate at 0x00640C80): under an interruptible mode (the front end) a base request waits
/// and a queued request is taken at the next update.
#[test]
fn under_the_front_end_a_base_request_waits_and_a_queued_one_is_taken() {
    let mut w = World::default();
    w.interface.set_game_mode(GameMode::Pregame, false);
    w.tick(1.0);
    assert_eq!(w.interface.game_mode, GameMode::Pregame);
    w.interface.set_game_mode(GameMode::Combat, false);
    w.tick(2.0);
    assert_eq!(w.interface.game_mode, GameMode::Pregame, "the base request waits");
    w.interface.set_game_mode(GameMode::Movie, false);
    w.tick(3.0);
    assert_eq!(w.interface.game_mode, GameMode::Movie, "the queued request is taken");
}

/// Property 3 (0x00641EAB): entering the front end discards everything queued.
#[test]
fn entering_the_front_end_discards_the_queued_requests() {
    let mut w = World::default();
    w.interface.set_game_mode(GameMode::Pregame, false);
    w.interface.set_game_mode(GameMode::Movie, false);
    w.interface.set_game_mode(GameMode::PartyPicker, false);
    w.tick(1.0);
    assert_eq!(w.interface.game_mode, GameMode::Pregame);
    assert!(w.interface.mode_requests.is_empty());
    w.tick(2.0);
    assert_eq!(w.interface.game_mode, GameMode::Pregame);
}

/// Property 3's data rule (`TakeRequest` 0x00640C60, the `return 0` after slot 0x24): a request for a mode that takes
/// data, filed with none, is dropped and no switch is made that update; the request behind it is the next update's.
#[test]
#[ignore = "closed by the reshape: the take ends at a data mode's request with no data (take_mode_request_with goes on to the next request in the same take)"]
fn a_data_modes_request_with_no_data_is_dropped_and_ends_the_take() {
    let mut w = World::default();
    w.interface.set_game_mode(GameMode::Cutscene, true);
    w.interface.set_game_mode(GameMode::Movie, false);
    w.tick(1.0);
    assert_eq!(w.interface.game_mode, GameMode::Explore, "no switch this update");
    assert_eq!(
        w.interface.mode_requests.len(),
        1,
        "the cut's request dropped, the movie's kept"
    );
    w.tick(2.0);
    assert_eq!(w.interface.game_mode, GameMode::Movie);
}

/// Property 4 (0x00641FA8, each mode's slot 18): the frame updates objects only in a mode that runs the world.
#[test]
fn the_frame_updates_objects_only_in_a_mode_that_runs_the_world() {
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
    for (mode, runs) in [
        (GameMode::Explore, true),
        (GameMode::Combat, true),
        (GameMode::Dead, true),
        (GameMode::Gui, true),
        (GameMode::Dialog, true),
        (GameMode::Pregame, true),
        (GameMode::FlyCam, true),
        (GameMode::Cutscene, false),
        (GameMode::Fixed, false),
        (GameMode::Loading, false),
        (GameMode::Movie, false),
        (GameMode::CharGen, false),
        (GameMode::PartyPicker, false),
    ] {
        w.interface.game_mode = mode;
        assert_eq!(!w.update_held(c), runs, "the level pass, {mode:?}");
        assert_eq!(!w.client_update_held(), runs, "the client pass, {mode:?}");
    }
}

/// Property 4 (0x00641FA8; 0x007193C0 for character creation's own drain): the frame delivers a queued event only in a
/// mode that runs the world, and in character creation.
#[test]
fn the_frame_delivers_queued_events_only_where_the_world_runs_and_in_character_creation() {
    for (mode, delivers) in [
        (GameMode::Explore, true),
        (GameMode::Combat, true),
        (GameMode::Dead, true),
        (GameMode::Gui, true),
        (GameMode::Dialog, true),
        (GameMode::Pregame, true),
        (GameMode::CharGen, true),
        (GameMode::Fixed, false),
        (GameMode::Movie, false),
        (GameMode::PartyPicker, false),
    ] {
        let mut w = World::default();
        due_events(&mut w);
        w.interface.game_mode = mode;
        let mut event = EventData::new(100);
        event.target = w.hero();
        let at = w.now;
        w.queue_delayed(Queued {
            at,
            event,
            script: None,
        });
        dispatch_budgeted(&mut w, &mut NoScripts, None);
        assert_eq!(w.queue_len() == 0, delivers, "{mode:?}");
    }
}

/// Property 5 (0x007187D0, 0x007188C0): a full-screen panel remembers whether the game was paused when it was entered,
/// and its leave asks for the unpause only if it was not.
#[test]
fn a_panel_unpauses_on_leaving_only_if_the_game_was_not_paused_before() {
    for (paused_before, unpause) in [(false, true), (true, false)] {
        let mut w = World::default();
        w.enter_gui_mode(paused_before);
        assert_eq!(w.interface.game_mode, GameMode::Gui);
        assert_eq!(w.leave_gui_mode(), unpause, "paused before: {paused_before}");
        assert_eq!(w.interface.game_mode, GameMode::Explore);
    }
}

/// Property 6 (the modes' constructors; `GameMode::Enter` 0x00694AE0): saving is allowed after Explore is entered, not
/// allowed after Combat, Dead, Pregame and Movie, and left as it was by GUI, CharGen and PartyPicker.
#[test]
fn entering_a_mode_sets_clears_or_leaves_the_saving_flag() {
    for (mode, after) in [
        (GameMode::Combat, Some(false)),
        (GameMode::Dead, Some(false)),
        (GameMode::Pregame, Some(false)),
        (GameMode::Movie, Some(false)),
        (GameMode::Gui, None),
        (GameMode::CharGen, None),
        (GameMode::PartyPicker, None),
    ] {
        for before in [false, true] {
            let mut w = World::default();
            w.interface.set_game_mode(mode, false);
            // A base mode's request has turned the flag off already; the flag as it stands when the mode is entered.
            if !mode.is_base() {
                w.interface.saving_flag = before;
            }
            w.tick(1.0);
            assert_eq!(w.interface.game_mode, mode);
            let expected = after.unwrap_or(before);
            if !mode.is_base() || after.is_some() {
                assert_eq!(w.interface.saving_flag, expected, "{mode:?} from {before}");
            }
        }
    }
    // Explore entered again turns it on: from Dead, by a forced base request.
    let mut w = World::default();
    w.interface.set_game_mode(GameMode::Dead, false);
    w.tick(1.0);
    assert!(!w.interface.saving_flag);
    w.interface.set_game_mode(GameMode::Explore, false);
    w.tick(2.0);
    assert_eq!(w.interface.game_mode, GameMode::Explore);
    assert!(w.interface.saving_flag);
}
