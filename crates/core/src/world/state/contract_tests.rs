//! The world state's contract (the area page's part 5) and the frame's (the game's page, part 1), a property a test, at
//! the boundary a script or a save observes: the world's time, the event queue's order and its gates, an object's turn.
//! Each property is exact (an order, a yes or no, a whole millisecond) unless its test says otherwise.

use crate::gui::GameMode;
use crate::math::Vec3;
use crate::scripting::events::{EventData, Queued, Scripts, dispatch_budgeted};
use crate::scripting::machine::Script;
use crate::world::World;
use crate::world::state::ai_master::{ReadEvent, ReadScriptEvent};
use crate::world::state::object::ObjectType;
use std::sync::Arc;

/// The kinds of the events due now, taken off the queue in the order the drain would deliver them.
fn due(w: &mut World) -> Vec<i32> {
    std::iter::from_fn(|| w.next_due_to())
        .map(|(_, q)| q.event.kind)
        .collect()
}

/// An event of `kind` for `target`, as a script's SignalEvent makes one.
fn event(kind: i32, target: u32) -> EventData {
    let mut event = EventData::new(kind);
    event.target = target;
    event
}

/// No script by any name: a drain over it runs none and still takes each due event off the queue.
struct NoScripts;

impl Scripts for NoScripts {
    fn load(&mut self, _name: &str) -> Option<Arc<Script>> {
        None
    }
}

/// Property 1 (`EC::WorldTimer`: 0x00A35DE0 freezes, 0x00A35E20 lets go): while a cutscene holds the clocks the world's
/// time does not move, however long the hold lasts, and goes on from where it stood.
#[test]
fn the_world_time_stands_while_the_clocks_are_held_and_goes_on_from_there() {
    let mut w = World::default();
    w.tick(1.0);
    let stood = w.world_timer();
    w.set_held(true);
    w.tick(5.0);
    assert_eq!(w.now, 1.0);
    assert_eq!(w.world_timer(), stood, "four seconds of hold moved nothing");
    w.set_held(false);
    w.tick(6.0);
    assert_eq!(w.now, 2.0, "one second after the hold, one second on");
}

/// Property 1 (0x00A358F0: a day is 7,200 s of the world's time): 7,200 s on, the timer answers the next day at the
/// same millisecond.
#[test]
fn a_game_day_is_7200_seconds_of_world_time() {
    let mut w = World::default();
    w.tick(1.0);
    let (day, ms) = w.world_timer();
    w.tick(7201.0);
    assert_eq!(w.world_timer(), (day + 1, ms));
}

/// Property 2 (0x0064B01C): with the clocks stopped, by a cutscene's hold or by the pause, no object is updated; and a
/// queued event waits out a hold and is delivered once the clocks run (0x0064AE30 is reached only from the pass).
#[test]
fn stopped_clocks_update_no_object_and_deliver_no_queued_event() {
    let mut w = World::default();
    let hero = w.hero();
    let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
    due(&mut w);
    assert!(!w.update_held(c));
    w.set_paused(true);
    assert!(w.update_held(c), "paused");
    w.set_paused(false);
    w.set_held(true);
    assert!(w.update_held(c), "held");
    assert!(w.add_event_delta_time(hero, 0, 0, event(100, hero), None));
    assert!(due(&mut w).is_empty(), "queued, and the clocks stopped");
    w.set_held(false);
    assert_eq!(due(&mut w), [100]);
}

/// Property 2 with property 3's immediate half (`AIMaster::DeliverNow` 0x0064AD80 does not ask whether the clocks are
/// stopped; `AddEventNow` 0x0064A630 only files): in a paused frame the mode switch's event 60, which the exe runs at
/// once inside `SwitchMode` (0x00641F72), has been delivered, and an event a script queued with no delay
/// (`AddEventDeltaTime(0, 0, ...)` 0x0064ACE0) still waits.
#[test]
fn a_paused_frame_makes_the_delivery_at_once_and_keeps_what_was_queued() {
    let mut w = World::default();
    let hero = w.hero();
    due(&mut w);
    w.set_paused(true);
    w.interface.set_game_mode(GameMode::Dead, false);
    w.tick(1.0);
    assert_eq!(w.interface.game_mode, GameMode::Dead);
    assert!(w.add_event_delta_time(hero, 0, 0, event(100, hero), None));
    dispatch_budgeted(&mut w, &mut NoScripts, None);
    let waiting: Vec<i32> = w.pending_events().iter().map(|(_, q)| q.event.kind).collect();
    assert_eq!(waiting, [100], "event 60 made, the queued event kept");
}

/// Property 4 (`AddEventNow` 0x0064A630, `AddEventLater` 0x0064A740, times compared by `CompareTimes` 0x00A35BE0): due
/// events are delivered earliest first; among events for the same time those queued with a delay of 0 come out in the
/// order queued, and one queued with any other delay comes out before every event already queued for that time.
#[test]
fn due_events_come_earliest_first_and_ties_by_the_insert_rule() {
    let mut w = World::default();
    let hero = w.hero();
    due(&mut w);
    w.now = 10.0;
    // Three with no delay: the order queued.
    for kind in [1, 2, 3] {
        assert!(w.add_event_delta_time(hero, 0, 0, event(kind, hero), None));
    }
    // Two for one second on, by a delay: the later queued comes first.
    assert!(w.add_event_delta_time(hero, 0, 1000, event(4, hero), None));
    assert!(w.add_event_delta_time(hero, 0, 1000, event(5, hero), None));
    // One for half a second on: before both.
    assert!(w.add_event_delta_time(hero, 0, 500, event(6, hero), None));
    assert_eq!(due(&mut w), [1, 2, 3]);
    w.now = 11.0;
    assert_eq!(due(&mut w), [6, 5, 4]);
}

/// Property 6 (`AIMaster::ProcessEvent` 0x0064A8C0): an event whose target does not exist at its turn is taken off the
/// queue and nothing runs.
#[test]
fn an_event_for_an_object_that_is_gone_runs_nothing() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
    due(&mut w);
    assert!(w.add_event_delta_time(c, 0, 0, event(100, c), None));
    w.unload(&[c]);
    let done = dispatch_budgeted(&mut w, &mut NoScripts, None);
    assert!(done.ran.is_empty());
    assert_eq!(w.queue_len(), 0);
}

/// The game page's step 3 (`GameModeController::Update` 0x00641F90: `SwitchMode` at 0x00641F9A, the mode's slot +0x48
/// asked after it at 0x00641FA8): the frame whose update enters a mode that does not run the world updates no object,
/// and the frame whose update leaves it does.
#[test]
fn the_switch_comes_before_the_worlds_gate_is_asked() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
    w.interface.set_game_mode(GameMode::PartyPicker, false);
    assert!(!w.update_held(c), "asked for, not entered: the world still runs");
    w.tick(1.0);
    assert!(w.update_held(c), "entered at the head of this update");
    w.interface.finish_party_picker();
    w.tick(2.0);
    assert!(!w.update_held(c), "left at the head of this update");
}

/// Property 11 (`AIMaster::Save` 0x0064A9D0, `CAIEvent::WriteToSave` 0x0079BF10): a save writes the queue in its order,
/// the front first, each event with the object it goes to.
#[test]
fn a_save_writes_the_queue_in_its_order() {
    let mut w = World::default();
    let hero = w.hero();
    due(&mut w);
    w.now = 10.0;
    assert!(w.add_event_delta_time(hero, 0, 2000, event(2, hero), None));
    assert!(w.add_event_delta_time(hero, 0, 1000, event(1, hero), None));
    assert!(w.add_event_delta_time(hero, 0, 3000, event(3, hero), None));
    let written: Vec<(u32, i32)> = w.pending_events().iter().map(|(to, q)| (*to, q.event.kind)).collect();
    assert_eq!(written, [(hero, 1), (hero, 2), (hero, 3)]);
}

/// The bridge's first limit (`AddEventNow` 0x0064A630 only files; the frame's drain 0x0064AE30 is reached only from
/// `AIMaster::UpdateObjects` 0x0064B010, which a mode that does not run the world never calls, 0x00641FA8): an event
/// the engine queues with no delay, a creature's SPAWN among them, waits in a frame that does not drain.
#[test]
#[ignore = "closed by the reshape: with one owner of run-this-event-now, an engine event queued for now is the exe's queued entry and no frame that does not drain makes it"]
fn an_engine_event_queued_for_now_waits_in_a_frame_that_does_not_drain() {
    let mut w = World::default();
    let hero = w.hero();
    due(&mut w);
    w.interface.game_mode = GameMode::Movie;
    let at = w.now;
    w.queue(Queued {
        at,
        event: event(crate::scripting::events::SPAWN, hero),
        script: None,
    });
    dispatch_budgeted(&mut w, &mut NoScripts, None);
    assert_eq!(w.queue_len(), 1);
}

/// The bridge's second limit (`AIMaster::Load` 0x0064AAD0 appends each saved event to the list; every saved event is
/// one the exe queued): a restored event already due waits in a frame that does not drain.
#[test]
#[ignore = "closed by the reshape: a restored event is the exe's queued entry whatever its time"]
fn a_restored_events_due_time_does_not_make_it_a_delivery_at_once() {
    let mut w = World::default();
    let hero = w.hero();
    due(&mut w);
    let (day, time) = w.world_timer();
    let kept = w.load([ReadEvent {
        day,
        time,
        caller: hero,
        target: hero,
        id: 10,
        data: Some(ReadScriptEvent {
            event: event(100, hero),
            script: None,
        }),
    }]);
    assert_eq!(kept, 1);
    w.interface.game_mode = GameMode::Movie;
    dispatch_budgeted(&mut w, &mut NoScripts, None);
    assert_eq!(w.queue_len(), 1);
}

/// The bridge's third limit (`AIMaster::DeliverNow` 0x0064AD80 calls the target's handler before it returns; the
/// switch's event 60 at 0x00641F72): a delivery at once has been made when the call that raised it returns, in every
/// mode, so none is left on the queue for a later frame.
#[test]
#[ignore = "closed by the reshape: the switch's event 60 runs inside the switch through the one owner of run-this-event-now"]
fn a_delivery_at_once_is_made_inside_the_call_that_raises_it() {
    for mode in [GameMode::Dead, GameMode::Movie, GameMode::PartyPicker] {
        let mut w = World::default();
        due(&mut w);
        w.interface.set_game_mode(mode, false);
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, mode);
        assert_eq!(w.queue_len(), 0, "{mode:?}");
    }
}

/// Property 11's read half (`CAIEvent::ReadFromSave` 0x0079C0C0, `AIMaster::Load` 0x0064AAD0): of a save's events,
/// ids 10 and 0x18 come back with their data, ids 6, 7, 0xB, 0xC, 0xD, 0x10 and 0x1B without, and every other id is
/// dropped; the order is the file's.
#[test]
fn a_load_keeps_the_saved_events_by_their_id_in_the_files_order() {
    let mut w = World::default();
    let hero = w.hero();
    due(&mut w);
    let (day, time) = w.world_timer();
    let record = |id: i32, kind: i32| ReadEvent {
        day,
        time: time + 1000,
        caller: hero,
        target: hero,
        id,
        data: [10, 0x18].contains(&id).then(|| ReadScriptEvent {
            event: event(kind, hero),
            script: None,
        }),
    };
    // A delayed function (1) and a saved state (0x1C) are dropped.
    let kept = w.load([
        record(10, 100),
        record(1, 0),
        record(0xC, 0),
        record(0x1C, 0),
        record(10, 101),
    ]);
    assert_eq!(kept, 3);
    let kinds: Vec<i32> = w.pending_events().iter().map(|(_, q)| q.event.kind).collect();
    assert_eq!(kinds.len(), 3);
    assert_eq!((kinds[0], kinds[2]), (100, 101), "the file's order");
}

/// The bridge's fourth limit (`CCObject::QueueCommand` 0x0073CD10: `CheckModalAbilities` is called inside the queueing,
/// the CALL at 0x0073CEF3, with no test of the pause or of the stopped clocks): a use-ability command a host path queued
/// with no scripts at hand has its modal check owed, and the exe has made it by the time the call returns, in a pause as
/// in any frame. Ours makes it at the head of the next dispatch, so a paused frame's dispatch must make it.
#[test]
#[ignore = "closed by the reshape: the modal check a queued use-ability command owes is made inside the queueing by the one owner of run-this-now; today a frame that does not drain leaves it owed"]
fn a_queued_abilitys_modal_check_is_made_in_a_paused_frame() {
    let mut w = World::default();
    let hero = w.hero();
    w.set_paused(true);
    w.queued_abilities.push((hero, 1));
    dispatch_budgeted(&mut w, &mut NoScripts, None);
    assert!(w.queued_abilities.is_empty(), "the check owed is made in the pause");
}
