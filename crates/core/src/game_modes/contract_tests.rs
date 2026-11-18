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

use super::game_mode_controller::{FrameHost, GAMEMODE_CHANGE};

/// The events due, each as its kind and ints, taken off the queue.
fn due_events(w: &mut World) -> Vec<(i32, Vec<i32>)> {
    let mut due = Vec::new();
    while let Some((_, q)) = w.next_given_to() {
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
    w.set_game_mode(GameMode::Movie, false);
    w.set_game_mode(GameMode::PartyPicker, false);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Explore, "nothing in the call");
    assert!(due_events(&mut w).is_empty(), "no event in the call");
    w.tick(1.0);
    assert_eq!(
        w.game_mode_controller.mode(),
        GameMode::Movie,
        "the oldest request, and only it"
    );
    assert_eq!(
        mode_changes(&due_events(&mut w)),
        [(GameMode::Movie as i32, GameMode::Explore as i32)]
    );
    w.tick(2.0);
    assert_eq!(
        w.game_mode_controller.mode(),
        GameMode::PartyPicker,
        "the next update's switch"
    );
}

/// Property 1's one exception (0x006416B2): a base mode that turns saving off does so when it is asked for, before any
/// switch.
#[test]
fn a_no_saving_base_mode_turns_saving_off_when_asked() {
    for mode in [GameMode::Combat, GameMode::Dead] {
        let mut w = World::default();
        w.interface.saving_flag = true;
        w.set_game_mode(mode, false);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore, "{mode:?}");
        assert!(!w.interface.saving_flag, "{mode:?}");
    }
}

/// Property 1 for what the host asks and reports (`SetGameMode` 0x006414A0 never switches; a mode's finished answer,
/// its slot +0x2C, is read by the take; every switch is the update's, 0x00641F9A): a base mode asked for, a screen
/// opened and closed, a load asked for and over, a cut's player done, a movie finished. In each the mode stands and the
/// module hears nothing in the call; the next update enters the mode asked or the one the finished mode gives way to.
#[test]
fn a_mode_the_host_asks_for_is_entered_by_the_next_update() {
    fn stands(w: &mut World, mode: GameMode, what: &str) {
        assert_eq!(w.game_mode_controller.mode(), mode, "{what}: nothing in the call");
        assert!(mode_changes(&due_events(w)).is_empty(), "{what}: no event in the call");
    }
    fn update_enters(w: &mut World, now: f64, mode: GameMode, what: &str) {
        w.tick(now);
        assert_eq!(w.game_mode_controller.mode(), mode, "{what}: the update's switch");
        due_events(w);
    }

    let mut w = World::default();
    due_events(&mut w);
    w.set_game_mode(GameMode::Combat, false);
    stands(&mut w, GameMode::Explore, "a base mode asked for");
    update_enters(&mut w, 1.0, GameMode::Combat, "a base mode asked for");

    let mut w = World::default();
    due_events(&mut w);
    w.ask_gui_mode();
    stands(&mut w, GameMode::Explore, "a screen opened");
    update_enters(&mut w, 1.0, GameMode::Gui, "a screen opened");
    assert!(w.finish_gui_mode(), "the mode is the GUI's");
    stands(&mut w, GameMode::Gui, "the last screen closed");
    update_enters(&mut w, 2.0, GameMode::Explore, "the last screen closed");

    let mut w = World::default();
    due_events(&mut w);
    w.ask_game_load();
    stands(&mut w, GameMode::Explore, "a load asked for");
    update_enters(&mut w, 1.0, GameMode::Loading, "a load asked for");
    w.set_game_mode(GameMode::Explore, true);
    w.mark_loading_finished();
    stands(&mut w, GameMode::Loading, "the load over");
    update_enters(&mut w, 2.0, GameMode::Explore, "the load over");

    let mut w = World::default();
    due_events(&mut w);
    w.load_cutscene("cut".to_owned(), Vec::new());
    update_enters(&mut w, 1.0, GameMode::Cutscene, "a cut loaded");
    assert!(w.mark_cutscene_finished());
    stands(&mut w, GameMode::Cutscene, "the cut's player done");
    update_enters(&mut w, 2.0, GameMode::Explore, "the cut's player done");

    let mut w = World::default();
    due_events(&mut w);
    w.play_movie();
    stands(&mut w, GameMode::Explore, "a movie asked for");
    update_enters(&mut w, 1.0, GameMode::Movie, "a movie asked for");
    w.finish_movie();
    stands(&mut w, GameMode::Movie, "the movie finished");
    update_enters(&mut w, 2.0, GameMode::Explore, "the movie finished");
}

/// Property 2 (0x00641D30): a switch records the mode left and sends the module event 60 with the mode entered and the
/// mode left; with no module the switch is made and no event sent (`GetModule` 0 at 0x00641EE7).
#[test]
fn a_switch_tells_the_module_the_mode_entered_and_the_mode_left() {
    let mut w = World::default();
    due_events(&mut w);
    w.set_game_mode(GameMode::Dead, false);
    w.tick(1.0);
    assert_eq!(w.game_mode_controller.previous_mode(), GameMode::Explore);
    assert_eq!(
        mode_changes(&due_events(&mut w)),
        [(GameMode::Dead as i32, GameMode::Explore as i32)]
    );

    let mut w = World::default();
    due_events(&mut w);
    w.module = OBJECT_INVALID;
    w.set_game_mode(GameMode::Dead, false);
    w.tick(1.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Dead);
    assert!(due_events(&mut w).is_empty());
}

/// Property 3 (0x006414A0, 0x00640C60): queued requests are entered in the order asked, each when the mode before it is
/// finished, and before the base request; only the last base request asked is kept.
#[test]
fn queued_requests_come_in_order_then_the_last_base_request() {
    let mut w = World::default();
    w.set_game_mode(GameMode::Combat, false);
    w.set_game_mode(GameMode::Dead, false);
    w.play_movie();
    w.set_game_mode(GameMode::PartyPicker, false);
    w.tick(1.0);
    assert_eq!(
        w.game_mode_controller.mode(),
        GameMode::Movie,
        "the queue before the base request"
    );
    w.tick(2.0);
    assert_eq!(
        w.game_mode_controller.mode(),
        GameMode::Movie,
        "a movie playing takes no request"
    );
    w.interface.movie.finish();
    w.tick(3.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::PartyPicker);
    w.tick(4.0);
    assert_eq!(
        w.game_mode_controller.mode(),
        GameMode::PartyPicker,
        "the picker takes none until finished"
    );
    w.finish_party_picker();
    w.tick(5.0);
    assert_eq!(
        w.game_mode_controller.mode(),
        GameMode::Dead,
        "the last base request asked"
    );
    assert_eq!(
        w.game_mode_controller.previous_mode(),
        GameMode::PartyPicker,
        "combat was never entered"
    );
}

/// Property 3 (0x00640C60, the drop at 0x00640D45): an unforced request for the mode already current is dropped, and
/// the take goes on to the next queued request.
#[test]
fn an_unforced_request_for_the_current_mode_is_dropped() {
    let mut w = World::default();
    w.set_game_mode(GameMode::PartyPicker, false);
    w.tick(1.0);
    w.set_game_mode(GameMode::PartyPicker, false);
    w.set_game_mode(GameMode::Movie, false);
    w.finish_party_picker();
    w.tick(2.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Movie);
    assert!(w.game_mode_controller.requests().is_empty());
}

/// Property 3 (0x00640C60, the gate at 0x00640C80): under an interruptible mode (the front end) a base request waits
/// and a queued request is taken at the next update.
#[test]
fn under_the_front_end_a_base_request_waits_and_a_queued_one_is_taken() {
    let mut w = World::default();
    w.set_game_mode(GameMode::Pregame, false);
    w.tick(1.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Pregame);
    w.set_game_mode(GameMode::Combat, false);
    w.tick(2.0);
    assert_eq!(
        w.game_mode_controller.mode(),
        GameMode::Pregame,
        "the base request waits"
    );
    w.set_game_mode(GameMode::Movie, false);
    w.tick(3.0);
    assert_eq!(
        w.game_mode_controller.mode(),
        GameMode::Movie,
        "the queued request is taken"
    );
}

/// Property 3 (0x00641EAB): entering the front end discards everything queued.
#[test]
fn entering_the_front_end_discards_the_queued_requests() {
    let mut w = World::default();
    w.set_game_mode(GameMode::Pregame, false);
    w.set_game_mode(GameMode::Movie, false);
    w.set_game_mode(GameMode::PartyPicker, false);
    w.tick(1.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Pregame);
    assert!(w.game_mode_controller.requests().is_empty());
    w.tick(2.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Pregame);
}

/// Property 3's data rule (`TakeRequest` 0x00640C60, the `return 0` after slot 0x24): a request for a mode that takes
/// data, filed with none, is dropped and no switch is made that update; the request behind it is the next update's.
#[test]
fn a_data_modes_request_with_no_data_is_dropped_and_ends_the_take() {
    let mut w = World::default();
    w.set_game_mode(GameMode::Cutscene, true);
    w.set_game_mode(GameMode::Movie, false);
    w.tick(1.0);
    assert_eq!(
        w.game_mode_controller.mode(),
        GameMode::Explore,
        "no switch this update"
    );
    assert_eq!(
        w.game_mode_controller.requests().len(),
        1,
        "the cut's request dropped, the movie's kept"
    );
    w.tick(2.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Movie);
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
        w.game_mode_controller.set_mode_for_test(mode);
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
        w.game_mode_controller.set_mode_for_test(mode);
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
        assert_eq!(w.game_mode_controller.mode(), GameMode::Gui);
        assert_eq!(w.leave_gui_mode(), unpause, "paused before: {paused_before}");
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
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
            w.set_game_mode(mode, false);
            // A base mode's request has turned the flag off already; the flag as it stands when the mode is entered.
            if !mode.is_base() {
                w.interface.saving_flag = before;
            }
            w.tick(1.0);
            assert_eq!(w.game_mode_controller.mode(), mode);
            let expected = after.unwrap_or(before);
            if !mode.is_base() || after.is_some() {
                assert_eq!(w.interface.saving_flag, expected, "{mode:?} from {before}");
            }
        }
    }
    // Explore entered again turns it on: from Dead, by a forced base request.
    let mut w = World::default();
    w.set_game_mode(GameMode::Dead, false);
    w.tick(1.0);
    assert!(!w.interface.saving_flag);
    w.set_game_mode(GameMode::Explore, false);
    w.tick(2.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
    assert!(w.interface.saving_flag);
}

/// What a host saw of the controller's update: each call in order, and the world's state inside the conversation's deletion.
#[derive(Default)]
struct Seen {
    calls: Vec<&'static str>,
    /// Inside the deletion: the mode, whether a frozen participant still counts as one, the mode changes already filed.
    at_deletion: Option<(GameMode, bool, usize)>,
    participant: u32,
    /// A mode the conversation's end action asks for.
    asks: Option<GameMode>,
}

impl FrameHost for Seen {
    fn delete_conversation(&mut self, w: &mut World) {
        self.calls.push("delete conversation");
        let filed = w
            .pending_events()
            .iter()
            .filter(|(_, q)| q.event.kind == GAMEMODE_CHANGE)
            .count();
        self.at_deletion = Some((w.game_mode_controller.mode(), w.is_participant(self.participant), filed));
        if let Some(mode) = self.asks {
            w.set_game_mode(mode, false);
        }
    }
    fn client_pass(&mut self, _: &mut World) {
        self.calls.push("client pass");
    }
    fn update_objects(&mut self, _: &mut World) {
        self.calls.push("update objects");
    }
    fn mode_update(&mut self, w: &mut World, _: f32) {
        self.calls.push(if w.game_mode_controller.mode() == GameMode::Dialog {
            "dialogue update"
        } else {
            "mode update"
        });
    }
}

/// The dialogue mode's leave (`GameModeDialog::MarkFinished` 0x0068D810, `GameModeController::Update` 0x00641F90,
/// `GameModeDialog::Leave` 0x006910D0, `Conversation::~Conversation` 0x007F0F50): a conversation that ends only marks the
/// mode finished; the controller's next update leaves the mode, and the leave deletes the conversation, so its end action
/// runs with the mode still 4, its participants no longer counted as the scene's, and no mode change yet told; event 60
/// (the mode entered, 4) follows the deletion.
#[test]
fn a_finished_conversation_is_deleted_by_the_dialogue_modes_leave_at_the_next_update() {
    let mut w = World::default();
    let speaker = w.add(
        crate::world::state::object::ObjectType::Creature,
        "speaker",
        "",
        w.module(),
        crate::math::Vec3::ZERO,
    );
    w.switch_mode_at_once(GameMode::Dialog, true);
    w.frozen.insert(speaker);
    due_events(&mut w);
    let mut host = Seen {
        participant: speaker,
        ..Seen::default()
    };
    assert!(w.is_participant(speaker));
    assert!(w.mark_dialogue_finished());
    assert_eq!(w.game_mode_controller.mode(), GameMode::Dialog, "marked, not left");
    assert!(host.calls.is_empty() && due_events(&mut w).is_empty());

    w.update_game_mode(&mut host);
    assert_eq!(host.calls, ["delete conversation"]);
    assert_eq!(host.at_deletion, Some((GameMode::Dialog, false, 0)));
    assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
    assert!(!w.dialogue_finished());
    assert_eq!(
        mode_changes(&due_events(&mut w)),
        [(GameMode::Explore as i32, GameMode::Dialog as i32)]
    );
    // The leave is made once: a later update deletes nothing.
    w.update_game_mode(&mut host);
    assert_eq!(host.calls, ["delete conversation"]);
}

/// A mode the conversation's end action asks for is on the stack when the leave's take is made (`SwitchMode` 0x00641D30,
/// its second take at 0x00641DE9), so it follows the conversation directly: one event 60, (the mode asked, 4).
#[test]
fn a_mode_the_end_action_asks_for_follows_the_conversation_directly() {
    let mut w = World::default();
    w.switch_mode_at_once(GameMode::Dialog, true);
    due_events(&mut w);
    let mut host = Seen {
        asks: Some(GameMode::Movie),
        ..Seen::default()
    };
    w.mark_dialogue_finished();
    w.update_game_mode(&mut host);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Movie);
    assert_eq!(
        mode_changes(&due_events(&mut w)),
        [(GameMode::Movie as i32, GameMode::Dialog as i32)]
    );
}

/// The finished byte is the dialogue mode's (`GameModeDialog` +0x2BC): in another mode there is none to set, and the
/// update takes requests as it does without it.
#[test]
fn only_the_dialogue_mode_is_marked_finished() {
    let mut w = World::default();
    assert!(!w.mark_dialogue_finished());
    assert!(!w.dialogue_finished());
    let mut host = Seen::default();
    w.update_game_mode(&mut host);
    assert!(host.calls.is_empty());
    assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
}

/// The frame's order (`GameModeController::Update` 0x00641F90): the switch first (0x00641F9A); then, asked of the mode
/// just entered (its slot +0x48, 0x00641FA8), the client pass (`ClientAIMaster::Update` 0x0064A2D0) and after it the
/// world's update (`AIMaster::UpdateObjects` 0x0064B010); then that mode's update. A mode that does not run the world
/// gets its update alone; with no mode nothing runs.
#[test]
fn a_frame_switches_then_runs_the_client_pass_the_worlds_update_and_the_modes_update() {
    // A dialogue finished: left at the head of the frame, so the passes run this same frame under the mode entered.
    let mut w = World::default();
    w.switch_mode_at_once(GameMode::Dialog, true);
    w.mark_dialogue_finished();
    let mut host = Seen::default();
    w.game_mode_controller_update(&mut host, 0.016);
    assert_eq!(
        host.calls,
        ["delete conversation", "client pass", "update objects", "mode update"]
    );

    // A dialogue not finished runs the world too, then its own update.
    let mut w = World::default();
    w.switch_mode_at_once(GameMode::Dialog, true);
    let mut host = Seen::default();
    w.game_mode_controller_update(&mut host, 0.016);
    assert_eq!(host.calls, ["client pass", "update objects", "dialogue update"]);

    // The party picker, entered at this frame's head, does not run the world: its update alone.
    let mut w = World::default();
    w.set_game_mode(GameMode::PartyPicker, false);
    let mut host = Seen::default();
    w.game_mode_controller_update(&mut host, 0.016);
    assert_eq!(w.game_mode_controller.mode(), GameMode::PartyPicker);
    assert_eq!(host.calls, ["mode update"]);

    // No mode: no mode object, so no pass and no update.
    let mut w = World::default();
    w.game_mode_controller.set_mode_for_test(GameMode::Invalid);
    let mut host = Seen::default();
    w.game_mode_controller_update(&mut host, 0.016);
    assert!(host.calls.is_empty());
}

/// Property 5 for a conversation (`GameModeDialog::Enter` 0x0068FE40 keeps the app's paused flag in the mode and calls
/// `SetPaused(0)`; `GameModeDialog::Leave` 0x006910D0 calls `SetPaused(1)` where the kept flag is set): a conversation
/// entered while the game is paused runs unpaused, and the pause comes back when it is left.
#[test]
fn a_conversation_entered_while_paused_runs_unpaused_and_the_pause_comes_back() {
    let mut w = World::default();
    assert!(w.set_paused(true));
    crate::world::state::tests_support::ask_conversation(&mut w);
    w.update_game_mode(&mut Seen::default());
    assert_eq!(w.game_mode_controller.mode(), GameMode::Dialog);
    assert!(!w.paused(), "the conversation runs unpaused");
    w.mark_dialogue_finished();
    w.update_game_mode(&mut Seen::default());
    assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
    assert!(w.paused(), "the pause comes back with the leave");
}

/// Property 5 for character creation (`GameModeCharGen::Enter` 0x00719540 keeps the paused flag and calls `SetPaused(1)`;
/// `GameModeCharGen::Leave` 0x00719690 calls `SetPaused(0)` where the game is paused and was not when the mode was
/// entered): the game is paused while character creation lasts, and on leaving it is unpaused only if it was not paused
/// before.
#[test]
fn character_creation_pauses_the_game_and_unpauses_on_leaving_only_if_it_was_not_paused() {
    for paused_before in [false, true] {
        let mut w = World::default();
        assert!(w.set_paused(paused_before));
        w.set_game_mode(GameMode::CharGen, false);
        w.tick(1.0);
        assert_eq!(w.game_mode_controller.mode(), GameMode::CharGen);
        assert!(w.paused(), "paused while it lasts, paused before: {paused_before}");
        assert!(w.finish_chargen(true));
        w.tick(2.0);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
        assert_eq!(w.paused(), paused_before, "after the leave");
    }
}

/// Fixture: the loading kind of an area transition (`GameModeLoadingData`'s kind 7) and of a saved game's load (2).
const AREA_TRANSITION: i32 = crate::gui::mode_effects::LoadKind::AreaTransition as i32;
const GAME_LOAD: i32 = crate::gui::mode_effects::LoadKind::GameLoad as i32;

/// Property 6's refusal (`GameModeLoading::AcceptData` 0x006C6D90: the read of the controller's +0x8C at 0x006C6DEE and
/// the test of that mode's +0x69 at 0x006C6DFE): a save is judged by the mode of the base request, not by the current
/// mode. Under a panel over explore the base request is still explore and the save is taken; in explore, once a
/// script has asked for combat, the base request is combat and the save is refused before combat is entered, and
/// after; asked back to explore it is taken again, the mode still combat until the update.
#[test]
fn a_save_is_judged_by_the_mode_of_the_base_request_not_the_current_mode() {
    use crate::gui::mode_effects::{LoadKind, LoadRequest, accepts_load_request};
    let save = LoadRequest::for_kind(LoadKind::Save as i32, crate::save::ask::SaveKind::Manual.number());

    let mut w = World::default();
    w.enter_gui_mode(false);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Gui);
    assert!(
        accepts_load_request(save, &w.game_mode_controller),
        "a panel over explore"
    );

    let mut w = World::default();
    w.set_game_mode(GameMode::Combat, false);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
    assert!(
        !accepts_load_request(save, &w.game_mode_controller),
        "combat asked for, explore current"
    );
    w.tick(1.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Combat);
    assert!(!accepts_load_request(save, &w.game_mode_controller), "in combat");
    w.set_game_mode(GameMode::Explore, false);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Combat);
    assert!(
        accepts_load_request(save, &w.game_mode_controller),
        "explore asked for, combat current"
    );
}

/// Property 6 for the modes entered with data (their constructors set the disables-saving byte +0x68: the dialogue
/// mode's 0x00690E70 at 0x006910AD, the cutscene mode's 0x00692840 at 0x00692910, the loading mode's 0x006C57C0 at
/// 0x006C5874; `GameMode::Enter` 0x00694AE0 clears the saving flag by it): saving is not allowed after a conversation,
/// a cutscene or a load is entered.
#[test]
fn entering_a_conversation_a_cutscene_or_a_load_turns_saving_off() {
    let mut w = World::default();
    w.interface.saving_flag = true;
    crate::world::state::tests_support::ask_conversation(&mut w);
    w.tick(1.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Dialog);
    assert!(!w.interface.saving_flag, "a conversation");

    let mut w = World::default();
    w.interface.saving_flag = true;
    w.load_cutscene("cut".to_owned(), Vec::new());
    w.tick(1.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Cutscene);
    assert!(!w.interface.saving_flag, "a cutscene");

    let mut w = World::default();
    w.interface.saving_flag = true;
    w.begin_loading(AREA_TRANSITION);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Loading);
    assert!(!w.interface.saving_flag, "a load");
}

/// A move order, as a click's handler or the mode's update gives the controlled creature one.
fn move_order() -> crate::game::commands::CommandData {
    crate::game::commands::CommandData {
        kind: crate::game::commands::MOVE_TO_LOCATION,
        ..Default::default()
    }
}

/// A host whose mode update gives the creature an order, and whose object pass notes how many orders it found on it.
struct Orders {
    creature: u32,
    met: Vec<usize>,
}

impl FrameHost for Orders {
    fn update_objects(&mut self, w: &mut World) {
        self.met.push(w.get(self.creature).map_or(0, |c| c.commands.len()));
    }
    fn mode_update(&mut self, w: &mut World, _: f32) {
        w.add_command(self.creature, move_order());
    }
}

/// Property 7 (`GameModeController::Update` 0x00641F90: `ClientAIMaster::Update` and `AIMaster::UpdateObjects`, then the
/// mode's slot 8; `EclipseGame::Update` 0x00412EB0 dispatches input before `CClientExoApp::FrameUpdate` 0x005D7560 calls
/// it): an order an input handler gave before the controller's update is met by that frame's object pass, and an order
/// the mode's update gives is first met by the next frame's.
#[test]
fn an_order_given_by_the_modes_update_is_first_met_by_the_next_frames_object_pass() {
    /// Fixture: a frame's seconds.
    const FRAME: f32 = 0.016;
    let mut w = World::default();
    let hero = w.hero();
    let mut host = Orders {
        creature: hero,
        met: Vec::new(),
    };
    w.add_command(hero, move_order());
    w.game_mode_controller_update(&mut host, FRAME);
    assert_eq!(host.met, [1], "the handler's order, in the frame it was given");
    w.game_mode_controller_update(&mut host, FRAME);
    assert_eq!(host.met, [1, 2], "the mode's order of the first frame, in the second");
}

/// The script of an arrival's area: at each event it prints the event's type, the game mode, and whether `watched` is
/// an object yet.
struct AreaScript(Arc<Script>);

/// Fixture: the name of the area's script.
const AREA_SCRIPT: &str = "area";
/// Fixture: the template of the area's pool.
const POOL_TEMPLATE: &str = "wolf.utc";

impl AreaScript {
    fn watching(watched: u32) -> Self {
        use crate::scripting::commands::names::{
            GET_CURRENT_EVENT, GET_EVENT_TYPE, GET_GAME_MODE, INT_TO_STRING, IS_OBJECT_VALID, PRINT_STRING,
        };
        use crate::scripting::machine::Op;
        use crate::scripting::value::Value;
        let int = |i| Op::Const(Value::Int(i));
        let action = |command, args| Op::Action { command, args };
        let ops = vec![
            int(0),
            action(GET_CURRENT_EVENT, 0),
            action(GET_EVENT_TYPE, 1),
            action(INT_TO_STRING, 1),
            action(PRINT_STRING, 2),
            int(0),
            action(GET_GAME_MODE, 0),
            action(INT_TO_STRING, 1),
            action(PRINT_STRING, 2),
            int(0),
            Op::Const(Value::Object(watched)),
            action(IS_OBJECT_VALID, 1),
            action(INT_TO_STRING, 1),
            action(PRINT_STRING, 2),
            Op::Retn,
        ];
        AreaScript(Arc::new(Script::assemble(AREA_SCRIPT, ops)))
    }
}

impl Scripts for AreaScript {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        (name == AREA_SCRIPT).then(|| self.0.clone())
    }
}

/// Game data with the pool's creature template and nothing else.
struct PoolTemplate;

impl crate::world::game::Data for PoolTemplate {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn object_template(&self, resref: &str) -> Option<crate::world::game::ObjectTemplate> {
        (resref == POOL_TEMPLATE).then(Default::default)
    }
}

/// A load of `kind` come to its area's steps: the loading mode entered, the hero controlled in the area, the area's
/// script named, what the load queued so far taken off.
fn arrival(kind: i32) -> (World, u32) {
    let (mut w, area) = crate::test_support::world();
    let hero = w.hero();
    assert!(crate::game::party::selection::set_selection_list(&mut w, &[hero], true));
    w.get_mut(area).unwrap().script = AREA_SCRIPT.into();
    w.begin_loading(kind);
    w.begin_area_load_steps();
    due_events(&mut w);
    (w, area)
}

/// Property 8 (`GameModeLoading::AreaLoadSteps` 0x006C8EF0: step 4 queues and drains the area-load event, 0x26 or
/// 0x2A after a saved game's load; step 5 runs one world update and `CCArea::CreatePoolCreatures`; step 8 queues and
/// drains the post-load event, 0x27 or 0x2B): the area's script sees the area-load event with the pool's creature not
/// yet made, then the post-load event with it made, both under the loading mode.
#[test]
fn an_arrivals_area_sees_its_load_event_then_the_pools_creatures_then_its_post_load_event() {
    use crate::world::area::{AREALOAD_POSTLOADEXIT, AREALOAD_PRELOADEXIT, SAVED_LOAD_STEP, area_load_steps};
    use crate::world::state::object::ObjectType;
    for (kind, saved) in [(AREA_TRANSITION, false), (GAME_LOAD, true)] {
        let (mut w, area) = arrival(kind);
        assert!(w.create_pool(area, POOL_TEMPLATE, 1));
        // The pool's creature takes the id after the last given (`WorldDatabase::TakeNextId` 0x004D5DC0).
        let last = w.add(ObjectType::Waypoint, "last", "", area, crate::math::Vec3::ZERO);
        let pooled = last + 1;
        area_load_steps(&mut w, area, saved, &mut crate::world::area::queue_handed_on);
        let done = dispatch_budgeted(&mut w, &mut AreaScript::watching(pooled), Some(&PoolTemplate));
        assert_eq!(w.pool(area, POOL_TEMPLATE), Some(&[pooled][..]), "the pool's creature");

        let step = SAVED_LOAD_STEP * i32::from(saved);
        let loading = (GameMode::Loading as i32).to_string();
        let load = (AREALOAD_PRELOADEXIT + step).to_string();
        let post = (AREALOAD_POSTLOADEXIT + step).to_string();
        // The script prints numbers alone; the log's other lines are the engine's own (a template that names no items).
        let printed: Vec<String> = done
            .log
            .iter()
            .filter(|line| line.parse::<i32>().is_ok())
            .cloned()
            .collect();
        let exits: Vec<&[String]> = printed
            .chunks(3)
            .filter(|line| line[0] == load || line[0] == post)
            .collect();
        assert_eq!(
            exits,
            [
                &[load.clone(), loading.clone(), "0".to_owned()][..],
                &[post.clone(), loading.clone(), "1".to_owned()][..]
            ],
            "saved: {saved}, all the script printed: {:?}",
            done.log
        );
    }
}

/// Property 8's end (`GameModeLoading::AreaLoadSteps` 0x006C8EF0: step 1 files Explore forced, `SetGameMode(0, 1, 0)`
/// at 0x006C8F91; step 8 sets the load kind 1 at 0x006C9357, which finishes the mode; `TakeRequest` 0x00640C60 then takes
/// the queue's oldest, else the base request): only after the post-load event is a mode other than Loading entered, by
/// the controller's next update: what was queued meanwhile first, else Explore.
#[test]
fn after_the_post_load_event_the_next_update_enters_what_was_queued_else_explore() {
    for queued in [None, Some(GameMode::Movie)] {
        let (mut w, area) = arrival(AREA_TRANSITION);
        crate::world::area::area_load_steps(&mut w, area, false, &mut crate::world::area::queue_handed_on);
        if let Some(mode) = queued {
            w.set_game_mode(mode, false);
        }
        w.tick(1.0);
        assert_eq!(
            w.game_mode_controller.mode(),
            GameMode::Loading,
            "not before the post-load event"
        );
        w.update_loading_mode();
        assert_eq!(
            w.game_mode_controller.mode(),
            GameMode::Loading,
            "the steps' events still queued"
        );
        dispatch_budgeted(&mut w, &mut NoScripts, None);
        w.update_loading_mode();
        w.tick(2.0);
        assert_eq!(w.game_mode_controller.mode(), queued.unwrap_or(GameMode::Explore));
    }
}

/// Property 9, the auto-level half (`GameModeExplore::Enter` 0x0070E820 calls `AutoLevelUpParty` 0x0070D760 unless the
/// mode's number is 1, the test at 0x0070E95E; the combat mode's enter runs the same function): a party member that
/// can level up and is set to auto-level is sent its level-up when Explore is entered, not when Combat is.
#[test]
fn entering_explore_auto_levels_the_party_and_entering_combat_does_not() {
    let mut w = World::default();
    let hero = w.hero();
    w.interface.can_level_up.insert(hero);
    w.interface.auto_level_up.insert(hero, 1);
    w.set_game_mode(GameMode::Combat, false);
    w.tick(1.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Combat);
    assert!(w.interface.auto_level_requests.is_empty());
    w.set_game_mode(GameMode::Explore, false);
    w.tick(2.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
    assert_eq!(w.interface.auto_level_requests, [hero]);
}

/// A host whose dialogue mode accepts conversations, and that records what the switch asked of it: the mode current at
/// each call, by name; a cut its end script loads.
#[derive(Default)]
struct Modes {
    calls: Vec<(&'static str, GameMode)>,
    end_loads: Option<&'static str>,
}

impl FrameHost for Modes {
    fn accept_conversation(&mut self, w: &mut World, _: crate::gui::ConversationRequest) -> bool {
        self.calls.push(("accept", w.game_mode_controller.mode()));
        true
    }
    fn enter_dialogue(&mut self, w: &mut World) {
        self.calls.push(("start line", w.game_mode_controller.mode()));
    }
    fn delete_conversation(&mut self, w: &mut World) {
        self.calls.push(("delete conversation", w.game_mode_controller.mode()));
    }
    fn end_cutscene(&mut self, w: &mut World) {
        self.calls.push(("end cutscene", w.game_mode_controller.mode()));
        if let Some(cut) = self.end_loads.take() {
            w.load_cutscene(cut.to_owned(), Vec::new());
        }
    }
}

/// Properties 1 and 2 for a conversation (`TakeRequest` 0x00640C60 asking `GameModeDialog::AcceptData` 0x0068FDA0 at
/// 0x00640DC6; `GameModeDialog::Enter` 0x0068FE40 playing the start line at 0x0068FE81; `SwitchMode` 0x00641D30): a
/// conversation asked for changes nothing in the call; the next update offers it to the dialogue mode with the old mode
/// still current, then enters mode 4, whose enter plays the start line before the module hears event 60.
#[test]
fn a_conversation_is_accepted_inside_the_take_and_its_start_line_played_by_the_enter() {
    let mut w = World::default();
    due_events(&mut w);
    crate::world::state::tests_support::ask_conversation(&mut w);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Explore, "asked, not taken");
    let mut host = Modes::default();
    w.update_game_mode(&mut host);
    assert_eq!(
        host.calls,
        [("accept", GameMode::Explore), ("start line", GameMode::Dialog)]
    );
    assert_eq!(
        mode_changes(&due_events(&mut w)),
        [(GameMode::Dialog as i32, GameMode::Explore as i32)]
    );
}

/// Property 3 for a cut's end (`GameModeCutscene::MarkFinished` 0x00691F40, `GameModeCutscene::Leave` 0x00692450,
/// `SwitchMode` 0x00641D30's second take at 0x00641DE9): a cut that ends only marks its mode; the next update leaves it,
/// the leave runs the end script with the mode still 5, and a cut the end script loads is entered in that same switch,
/// with no explore between: one event 60, (5, 5).
#[test]
fn a_cut_its_end_script_loads_follows_the_cut_directly() {
    let mut w = World::default();
    w.load_cutscene("first".to_owned(), Vec::new());
    w.tick(1.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Cutscene);
    due_events(&mut w);
    let mut host = Modes {
        end_loads: Some("second"),
        ..Modes::default()
    };
    assert!(w.mark_cutscene_finished());
    assert!(host.calls.is_empty(), "marked, not left");
    w.update_game_mode(&mut host);
    assert_eq!(host.calls, [("end cutscene", GameMode::Cutscene)]);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Cutscene);
    assert!(w.world_held(), "the second cut holds the world");
    assert_eq!(
        mode_changes(&due_events(&mut w)),
        [(GameMode::Cutscene as i32, GameMode::Cutscene as i32)]
    );
}

/// Property 7's head (`CClientExoApp::FrameUpdate` 0x005D7560: `EC::WorldTimer::Advance` 0x00A35A10 before
/// `GameModeController::Update` 0x00641F90): the frame's clock is advanced before the switch, so a cut entered in a
/// frame holds the world from that frame's time on.
#[test]
fn the_frames_clock_advances_before_the_switch() {
    let mut w = World::default();
    w.tick(1.0);
    w.load_cutscene("cut".to_owned(), Vec::new());
    w.tick(2.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Cutscene);
    assert_eq!(w.now, 2.0, "the frame that entered the cut advanced first");
    w.tick(3.0);
    assert_eq!(w.now, 2.0, "held from then");
}

/// The loads, part 7's rows for `begin_loading` (`CCModule::ForScript_DoAreaTransition` 0x00600A40, `SetGameMode`
/// 0x006414A0, `TakeRequest` 0x00640C60): an area transition asked during a conversation changes nothing in the call and
/// waits for the conversation's end; the controller's next update then enters the loading mode with the transition's
/// arrival, and the mode's update names the transition's routine. Exact.
#[test]
fn a_load_asked_during_a_conversation_waits_for_its_end() {
    use crate::game_modes::game_mode_loading::{ArrivalPoint, LoadRoutine};
    let mut w = World::default();
    w.ask_conversation(crate::gui::ConversationRequest {
        owner: OBJECT_INVALID,
        other: OBJECT_INVALID,
        tag: String::new(),
        file: "talk".into(),
        forced: true,
    });
    w.tick(1.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Dialog);
    w.ask_area_transition("far", "wp", 7);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Dialog, "asked, not taken");
    w.tick(2.0);
    assert_eq!(
        w.game_mode_controller.mode(),
        GameMode::Dialog,
        "the conversation takes none"
    );
    assert_eq!(w.loading_routine(), None);
    assert!(w.mark_dialogue_finished());
    w.tick(3.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Loading);
    let arrival = ArrivalPoint {
        area: "far".into(),
        waypoint: "wp".into(),
        caller: 7,
    };
    assert_eq!(w.loading_routine(), Some(LoadRoutine::AreaTransition(arrival)));
}

/// `SetGameMode` (0x006414A0, the loop 0x00641534 to 0x006415A7): a transition asked while another waits on the queue
/// replaces it in its place, so only the newer is carried out. Exact.
#[test]
fn a_transition_asked_while_another_waits_replaces_it() {
    let mut w = World::default();
    w.set_game_mode(GameMode::Movie, false);
    w.ask_area_transition("first", "wp", OBJECT_INVALID);
    w.ask_area_transition("second", "wp", OBJECT_INVALID);
    let modes: Vec<GameMode> = w.game_mode_controller.requests().iter().map(|r| r.mode).collect();
    assert_eq!(modes, [GameMode::Movie, GameMode::Loading]);
    assert_eq!(w.transition_asked(), Some(("second".into(), "wp".into())));
}

/// `GameModeLoading::Update` (0x006C9680, its switch on the kind) and `AcceptData` (0x006C6D90): each load's request,
/// taken, has the mode run its own routine (a saved game's load, a save's worker, a transition), the area's load steps
/// after; and a frame in the loading mode delivers no queued event before those steps (their own drains, 0x006C8EF0).
/// Exact.
#[test]
fn the_loading_mode_runs_the_routine_of_the_load_it_took_and_drains_only_at_its_area_steps() {
    use crate::game_modes::game_mode_loading::LoadRoutine;
    let mut w = World::default();
    w.ask_game_load();
    w.tick(1.0);
    assert_eq!(w.loading_routine(), Some(LoadRoutine::GameLoad));
    assert!(w.save_marks.loaded_from_save());
    let mut waiting = EventData::new(1001);
    waiting.target = w.module();
    let at = w.now;
    w.queue_delayed(Queued {
        at,
        event: waiting,
        script: None,
    });
    dispatch_budgeted(&mut w, &mut NoScripts, None);
    assert!(w.has_queued(1001), "nothing drained before the area steps");
    w.begin_area_load_steps();
    assert_eq!(w.loading_routine(), Some(LoadRoutine::AreaLoadSteps));
    dispatch_budgeted(&mut w, &mut NoScripts, None);
    assert!(!w.has_queued(1001), "the area steps drain");

    let mut w = World::default();
    w.ask_save(crate::save::ask::SaveAsked {
        kind: crate::save::ask::SaveKind::Manual,
        slot: 1,
        description: String::new(),
    });
    w.tick(1.0);
    assert_eq!(w.loading_routine(), Some(LoadRoutine::Save));
    assert!(w.save_worker_mut().is_some());
}

/// The start menu's New Game (`GuiFSCommand::LoadModule` 0x0051B8D0 into `CClientExoApp::LoadModule` 0x005D95C0 with the
/// from-a-save flag clear): a kind 8 request the controller takes from the pregame mode at its next update, whose routine is
/// the game load's (`UpdateGameLoad` 0x006C76F0) with the from-a-save mark clear, so the module hears MODULE_START. Exact.
#[test]
fn a_new_game_is_a_load_of_the_module_taken_from_the_start_menu_with_no_save_mark() {
    use crate::game_modes::game_mode_loading::LoadRoutine;
    let mut w = World::default();
    w.switch_mode_at_once(GameMode::Pregame, true);
    w.ask_new_game();
    assert_eq!(w.game_mode_controller.mode(), GameMode::Pregame, "asked, not switched");
    w.tick(1.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Loading);
    assert_eq!(
        w.interface.loading_kind,
        crate::gui::mode_effects::LoadKind::NewGame as i32
    );
    assert_eq!(w.loading_routine(), Some(LoadRoutine::GameLoad));
    assert!(!w.save_marks.loaded_from_save());
}
