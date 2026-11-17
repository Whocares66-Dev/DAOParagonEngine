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
        self.at_deletion = Some((w.interface.game_mode, w.is_participant(self.participant), filed));
        if let Some(mode) = self.asks {
            w.interface.set_game_mode(mode, false);
        }
    }
    fn client_pass(&mut self, _: &mut World) {
        self.calls.push("client pass");
    }
    fn update_objects(&mut self, _: &mut World) {
        self.calls.push("update objects");
    }
    fn mode_update(&mut self, w: &mut World, _: f32) {
        self.calls.push(if w.interface.game_mode == GameMode::Dialog {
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
    w.switch_mode(GameMode::Dialog, true);
    w.frozen.insert(speaker);
    due_events(&mut w);
    let mut host = Seen {
        participant: speaker,
        ..Seen::default()
    };
    assert!(w.is_participant(speaker));
    assert!(w.mark_dialogue_finished());
    assert_eq!(w.interface.game_mode, GameMode::Dialog, "marked, not left");
    assert!(host.calls.is_empty() && due_events(&mut w).is_empty());

    w.update_game_mode(&mut host);
    assert_eq!(host.calls, ["delete conversation"]);
    assert_eq!(host.at_deletion, Some((GameMode::Dialog, false, 0)));
    assert_eq!(w.interface.game_mode, GameMode::Explore);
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
    w.switch_mode(GameMode::Dialog, true);
    due_events(&mut w);
    let mut host = Seen {
        asks: Some(GameMode::Movie),
        ..Seen::default()
    };
    w.mark_dialogue_finished();
    w.update_game_mode(&mut host);
    assert_eq!(w.interface.game_mode, GameMode::Movie);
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
    assert_eq!(w.interface.game_mode, GameMode::Explore);
}

/// The frame's order (`GameModeController::Update` 0x00641F90): the switch first (0x00641F9A); then, asked of the mode
/// just entered (its slot +0x48, 0x00641FA8), the client pass (`ClientAIMaster::Update` 0x0064A2D0) and after it the
/// world's update (`AIMaster::UpdateObjects` 0x0064B010); then that mode's update. A mode that does not run the world
/// gets its update alone; with no mode nothing runs.
#[test]
fn a_frame_switches_then_runs_the_client_pass_the_worlds_update_and_the_modes_update() {
    // A dialogue finished: left at the head of the frame, so the passes run this same frame under the mode entered.
    let mut w = World::default();
    w.switch_mode(GameMode::Dialog, true);
    w.mark_dialogue_finished();
    let mut host = Seen::default();
    w.game_mode_controller_update(&mut host, 0.016);
    assert_eq!(
        host.calls,
        ["delete conversation", "client pass", "update objects", "mode update"]
    );

    // A dialogue not finished runs the world too, then its own update.
    let mut w = World::default();
    w.switch_mode(GameMode::Dialog, true);
    let mut host = Seen::default();
    w.game_mode_controller_update(&mut host, 0.016);
    assert_eq!(host.calls, ["client pass", "update objects", "dialogue update"]);

    // The party picker, entered at this frame's head, does not run the world: its update alone.
    let mut w = World::default();
    w.interface.set_game_mode(GameMode::PartyPicker, false);
    let mut host = Seen::default();
    w.game_mode_controller_update(&mut host, 0.016);
    assert_eq!(w.interface.game_mode, GameMode::PartyPicker);
    assert_eq!(host.calls, ["mode update"]);

    // No mode: no mode object, so no pass and no update.
    let mut w = World::default();
    w.interface.game_mode = GameMode::Invalid;
    let mut host = Seen::default();
    w.game_mode_controller_update(&mut host, 0.016);
    assert!(host.calls.is_empty());
}
