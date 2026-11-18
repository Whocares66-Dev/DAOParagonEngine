//! The world state's contract (the area page's part 5) and the frame's (the game's page, part 1), a property a test, at
//! the boundary a script or a save observes: the world's time, the event queue's order and its gates, an object's turn.
//! Each property is exact (an order, a yes or no, a whole millisecond) unless its test says otherwise.

use crate::gui::GameMode;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    DESTROY_OBJECT, GET_LOCAL_FLOAT, GET_LOCAL_INT, IS_OBJECT_VALID, SET_DESTROYABLE, SET_LOCAL_INT, SET_OBJECT_ACTIVE,
};
use crate::scripting::events::{EventData, Queued, Scripts, dispatch_budgeted};
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::Value;
use crate::test_support::{call, creature, world};
use crate::world::World;
use crate::world::state::ai_master::{ReadEvent, ReadScriptEvent};
use crate::world::state::object::ObjectType;
use crate::world::state::script_variables::SavedVar;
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
    w.set_game_mode(GameMode::Dead, false);
    w.tick(1.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Dead);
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
    w.set_game_mode(GameMode::PartyPicker, false);
    assert!(!w.update_held(c), "asked for, not entered: the world still runs");
    w.tick(1.0);
    assert!(w.update_held(c), "entered at the head of this update");
    w.finish_party_picker();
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
fn an_engine_event_queued_for_now_waits_in_a_frame_that_does_not_drain() {
    let mut w = World::default();
    let hero = w.hero();
    due(&mut w);
    w.game_mode_controller.set_mode_for_test(GameMode::Movie);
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
    w.game_mode_controller.set_mode_for_test(GameMode::Movie);
    dispatch_budgeted(&mut w, &mut NoScripts, None);
    assert_eq!(w.queue_len(), 1);
}

/// The bridge's third limit (`AIMaster::DeliverNow` 0x0064AD80 calls the target's handler before it returns; the
/// switch's event 60 at 0x00641F72): a delivery at once has been made when the call that raised it returns, in every
/// mode, so none is left on the queue for a later frame.
#[test]
fn a_delivery_at_once_is_made_inside_the_call_that_raises_it() {
    for mode in [GameMode::Dead, GameMode::Movie, GameMode::PartyPicker] {
        let mut w = World::default();
        due(&mut w);
        w.set_game_mode(mode, false);
        w.tick(1.0);
        assert_eq!(w.game_mode_controller.mode(), mode);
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

/// `CCObject::QueueCommand` (0x0073CD10) makes its modal check inside the queueing (`CheckModalAbilities`, the CALL at
/// 0x0073CEF3, for a creature given a command of type 0x19) with no test of the pause or of the stopped clocks: a
/// use-ability command queued while the game is paused has asked off the mode of its condition group
/// (`SwitchModalAbilityOff` 0x006B9970 runs COMMAND_PENDING on the creature's script) when the call returns.
#[test]
fn a_queued_abilitys_modal_check_is_made_in_a_paused_frame() {
    /// Fixture: the ability ordered and the mode in force, two rows of abi_base.
    const ORDERED: i32 = 1;
    const MODE: i32 = 2;
    /// Fixture: both rows in one condition group.
    static ABILITIES: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[(crate::TABLE_ABILITIES, "Condition_Group", crate::test_support::ANY, 7)],
        ..crate::test_support::Tables::NONE
    };
    /// The scripts asked for by name, none of them there.
    struct Asked(Vec<String>);
    impl Scripts for Asked {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.push(name.to_owned());
            None
        }
    }
    let mut w = World::default();
    let hero = w.hero();
    let asked = crate::test_support::install_scripts(&mut w, Asked(Vec::new()), Some(&ABILITIES));
    let o = w.get_mut(hero).unwrap();
    o.script = "hero_core".into();
    o.creature.modal.push(MODE);
    w.set_paused(true);
    asked.inner().0.clear();
    let order = crate::game::commands::CommandData {
        kind: crate::game::commands::USE_ABILITY,
        ints: vec![ORDERED],
        ..Default::default()
    };
    assert!(w.add_command(hero, order));
    assert_eq!(
        asked.inner().0,
        ["hero_core"],
        "the creature's script is run for the mode's switch-off inside the queueing, in the pause"
    );
}

/// More than this many events queued and the drain has no budget (`UpdateState::s_unboundedQueueLength`, compared at
/// 0x0064AE4A: at this many the budget still holds).
const UNBUDGETED_ABOVE: usize = 500;
/// Fixture: a second of real time in microseconds, past any budget the drain can have below [`UNBUDGETED_ABOVE`] events.
const PAST_ANY_BUDGET_US: i64 = 1_000_000;

/// A world whose frame the host runs, `count` events queued for now, and a real clock that has moved a second on at every
/// reading: a budgeted drain is out of time at its first test.
fn out_of_time(count: usize) -> World {
    let mut w = World::default();
    let hero = w.hero();
    due(&mut w);
    crate::ai::ai_slice::begin_frame(&mut w, 16.0, false);
    for _ in 0..count {
        assert!(w.add_event_delta_time(hero, 0, 0, event(100, hero), None));
    }
    let now = std::sync::atomic::AtomicI64::new(0);
    w.slice
        .set_clock(move || now.fetch_add(PAST_ANY_BUDGET_US, std::sync::atomic::Ordering::Relaxed));
    w
}

/// Property 5 (`AIMaster::UpdateState` 0x0064AE30: the first event is delivered with no reading of the clock, each later
/// one only while the real time spent is within the budget): with more due than the budget allows the first is
/// delivered and the rest wait, one more a frame; in the loading mode (`AIMaster::UpdateObjects` 0x0064B010 passes
/// "not mode 9" as the budget's flag) and with more than 500 queued (0x0064AE4A) all due are delivered.
#[test]
fn a_drain_out_of_time_delivers_one_event_a_frame_unless_loading_or_over_500_queued() {
    let mut w = out_of_time(3);
    dispatch_budgeted(&mut w, &mut NoScripts, None);
    assert_eq!(w.queue_len(), 2, "the first, whatever the clock");
    dispatch_budgeted(&mut w, &mut NoScripts, None);
    assert_eq!(w.queue_len(), 1, "the next frame's first");

    let mut w = out_of_time(3);
    w.begin_loading(crate::gui::mode_effects::LoadKind::AreaLoadSteps as i32);
    dispatch_budgeted(&mut w, &mut NoScripts, None);
    assert_eq!(w.queue_len(), 0, "the loading mode has no budget");

    let mut w = out_of_time(UNBUDGETED_ABOVE);
    dispatch_budgeted(&mut w, &mut NoScripts, None);
    assert_eq!(w.queue_len(), UNBUDGETED_ABOVE - 1, "500 queued are still budgeted");

    let mut w = out_of_time(UNBUDGETED_ABOVE + 1);
    dispatch_budgeted(&mut w, &mut NoScripts, None);
    assert_eq!(w.queue_len(), 0, "more than 500 queued: all due");
}

/// Whether a script's IsObjectValid answers true for `o`.
fn is_valid(w: &mut World, o: u32) -> bool {
    let hero = w.hero();
    call(w, hero, IS_OBJECT_VALID, &[Value::Object(o)]) == [Value::Int(1)]
}

/// A script's DestroyObject(o, ms).
fn destroy_object(w: &mut World, o: u32, ms: i32) {
    let hero = w.hero();
    call(w, hero, DESTROY_OBJECT, &[Value::Object(o), Value::Int(ms)]);
}

/// A script's SetDestroyable(o, yes).
fn set_destroyable(w: &mut World, o: u32, yes: bool) {
    let hero = w.hero();
    call(w, hero, SET_DESTROYABLE, &[Value::Object(o), Value::Int(yes.into())]);
}

/// Fixture: a destroy's delay in milliseconds, and the same in seconds of the world's time.
const DESTROY_DELAY_MS: i32 = 1000;
const DESTROY_DELAY_S: f64 = 1.0;

/// Property 7 (`CCObject::ForScript_DestroyObject` 0x00696A60 marks the object requested and queues event 0xB to it;
/// `CCObject::EventHandler` 0x00698A50 destroys it at delivery): the object exists and answers IsObjectValid until its
/// event is delivered, and a second DestroyObject meanwhile does nothing, so the first delay stands.
#[test]
fn destroy_object_leaves_the_object_until_its_event_and_a_second_ask_does_nothing() {
    let (mut w, area) = world();
    due(&mut w);
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    destroy_object(&mut w, p, DESTROY_DELAY_MS);
    assert!(is_valid(&mut w, p), "not inside the call");
    destroy_object(&mut w, p, 0);
    due(&mut w);
    assert!(is_valid(&mut w, p), "the second ask, with no delay, queued nothing");
    w.now += DESTROY_DELAY_S;
    due(&mut w);
    assert!(!is_valid(&mut w, p), "destroyed when its event came");
    assert!(w.get(p).is_none());
}

/// Property 7 (`CCObject::EventHandler` 0x00698A50 reads the destroyable byte when event 0xB arrives; 0x00696A60 leaves
/// the requested byte set): the object is destroyed only if it is destroyable at delivery, whatever it was when asked,
/// and after a refused destroy no later DestroyObject does anything.
#[test]
fn a_destroy_is_decided_by_destroyable_at_delivery_and_a_refused_one_is_final() {
    let (mut w, area) = world();
    due(&mut w);
    let [kept, gone, refused] =
        ["kept", "gone", "refused"].map(|tag| w.add(ObjectType::Placeable, tag, "p", area, Vec3::ZERO));
    // Destroyable when asked, not when the event comes: kept.
    destroy_object(&mut w, kept, DESTROY_DELAY_MS);
    set_destroyable(&mut w, kept, false);
    // Not destroyable when asked, destroyable when the event comes: destroyed.
    set_destroyable(&mut w, gone, false);
    destroy_object(&mut w, gone, DESTROY_DELAY_MS);
    set_destroyable(&mut w, gone, true);
    w.now += DESTROY_DELAY_S;
    due(&mut w);
    assert!(is_valid(&mut w, kept));
    assert!(!is_valid(&mut w, gone));

    // Refused once, then made destroyable and asked again: nothing is queued, the object stays.
    set_destroyable(&mut w, refused, false);
    destroy_object(&mut w, refused, 0);
    due(&mut w);
    assert!(is_valid(&mut w, refused), "refused at delivery");
    set_destroyable(&mut w, refused, true);
    destroy_object(&mut w, refused, 0);
    assert_eq!(
        w.queue_len(),
        0,
        "the request stands from the refused destroy: no event"
    );
    due(&mut w);
    assert!(is_valid(&mut w, refused));
}

/// Property 7, the hero's exemption (`CCCreature::EventHandler` 0x006A25C0 returns at event 0xB for the creature of
/// character type 1 before the base handler is reached): the hero is never destroyed.
#[test]
fn destroy_object_never_destroys_the_hero() {
    let (mut w, _) = world();
    due(&mut w);
    let hero = w.hero();
    destroy_object(&mut w, hero, 0);
    due(&mut w);
    assert!(is_valid(&mut w, hero));
}

/// A waypoint made with the id `asked`, or with none asked.
fn waypoint(w: &mut World, asked: Option<u32>) -> u32 {
    let module = w.module();
    w.add_as(asked, ObjectType::Waypoint, "w", "w", module, Vec3::ZERO)
}

/// Fixture: how far past the last id given a saved id lies.
const SAVED_ID_AHEAD: u32 = 100;

/// Property 8 (`WorldDatabase::AddObjectWithId` 0x004D6610, `TakeNextId` 0x004D5DC0, `TakeId` 0x004D5E60, the counters
/// saved and read by 0x004D5AD0 and 0x004D5D00): an object made with no id asked gets one more than the last given; a
/// saved id is kept, above the counter (which moves up to it) or below it and free (the counter stays); a saved id
/// already held gives the next instead; and after a save and load the ids go on from the saved counters.
#[test]
fn ids_go_up_by_one_a_saved_id_is_kept_and_a_load_goes_on_from_the_saved_counters() {
    let mut w = World::default();
    let first = waypoint(&mut w, None);
    assert_eq!(waypoint(&mut w, None), first + 1);

    let saved = first + SAVED_ID_AHEAD;
    assert_eq!(waypoint(&mut w, Some(saved)), saved, "kept");
    assert_eq!(waypoint(&mut w, None), saved + 1, "later ids are above it");

    assert!(w.destroy(first).is_some());
    assert_eq!(waypoint(&mut w, Some(first)), first, "below the counter and free: kept");
    assert_eq!(waypoint(&mut w, None), saved + 2, "and the counter stayed");
    assert_eq!(waypoint(&mut w, Some(saved)), saved + 3, "held already: the next id");

    let mut loaded = World::default();
    for (pool, counter) in w.world_database_write_to_save() {
        loaded.load_id_pool(pool, counter);
    }
    assert_eq!(waypoint(&mut loaded, None), saved + 4);
}

/// Property 8, the lookup (`CClientExoApp::GetObjectById` 0x005D5BE0 casts what the table finds through its slot +0x18):
/// a lookup for "an object" answers a creature and never an area, the module or the party, which the table holds.
#[test]
fn a_lookup_for_an_object_never_answers_an_area_the_module_or_the_party() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    assert!(w.object(c).is_some());
    for id in [area, w.module(), w.party()] {
        assert!(w.get(id).is_some(), "{id:#x}: in the table");
        assert!(w.object(id).is_none(), "{id:#x}");
    }
}

/// Gives the world's time slice a clock the test moves (microseconds).
fn slice_clock(w: &mut World) -> Arc<std::sync::atomic::AtomicI64> {
    let clock = Arc::new(std::sync::atomic::AtomicI64::new(0));
    let read = clock.clone();
    w.slice
        .set_clock(move || read.load(std::sync::atomic::Ordering::Relaxed));
    clock
}

/// A creature in the hero's area on the update list of `level`.
fn listed(w: &mut World, level: i32) -> u32 {
    let area = w.get(w.hero()).unwrap().area;
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    crate::ai::ai_level::store_ai_level(w, c, level);
    c
}

/// One frame of `ms` milliseconds of world time: the level pass, each object's update costing `cost_us` of real time;
/// the objects updated but the hero, in order, each with the milliseconds its update was told.
fn level_pass(
    w: &mut World,
    clock: &std::sync::atomic::AtomicI64,
    ms: f32,
    loading: bool,
    cost_us: i64,
) -> Vec<(u32, f32)> {
    let mut ran = Vec::new();
    crate::ai::ai_slice::run_pass(w, ms, loading, &mut |w, id| {
        if id != w.hero() {
            ran.push((id, w.update_ms(id, ms)));
            clock.fetch_add(cost_us, std::sync::atomic::Ordering::Relaxed);
        }
    });
    ran
}

/// Fixture: an update's cost in microseconds past the budget of the lowest level (`AIMaster::UpdateObjects` 0x0064B010
/// reads the budgets from the table ending at 0x00B06B0C): after one such update the level's time is spent.
const OVER_LEVEL_0_US: i64 = crate::ai::ai_slice::LEVEL_BUDGET_US[0] + 1;

/// Property 9 (`AIMaster::UpdateObjects` 0x0064B010 walks the level lists from 4 down and calls slot +0x15C only where
/// the active byte +0x2C5 is set): an object on an update list takes its turn in its level's, the higher level first,
/// and only while active.
#[test]
fn an_object_is_updated_in_its_levels_turn_and_only_while_active() {
    let mut w = World::default();
    let clock = slice_clock(&mut w);
    let low = listed(&mut w, 0);
    let high = listed(&mut w, 3);
    let inactive = listed(&mut w, 3);
    w.get_mut(inactive).unwrap().active = false;
    let ran: Vec<u32> = level_pass(&mut w, &clock, 16.0, false, 0)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(ran, [high, low]);
}

/// Property 9 (`ObjectTimer::Update` 0x006FA1D0: the first call only sets the timer, each later one stores the world
/// time since the last; the pass hands down no time): an object served every other frame is told both frames' time at
/// its turn, not the frame's own. Two objects on a level whose budget one update spends are served round robin, one a
/// frame (the level's first always, 0x0064B0C0); in the loading mode both are served.
#[test]
fn an_object_is_told_the_world_time_since_its_own_last_update() {
    let mut w = World::default();
    let clock = slice_clock(&mut w);
    let a = listed(&mut w, 0);
    let b = listed(&mut w, 0);
    let mut told = Vec::new();
    for ms in [10.0, 20.0, 30.0, 40.0] {
        let ran = level_pass(&mut w, &clock, ms, false, OVER_LEVEL_0_US);
        assert_eq!(ran.len(), 1, "one update spends the level's budget");
        told.extend(ran);
    }
    // The list's cursor steps before it reads (`LevelList::NextObject` 0x0064AC10): the second listed goes first.
    assert_eq!(told, [(b, 0.0), (a, 0.0), (b, 50.0), (a, 70.0)]);

    let ran: Vec<u32> = level_pass(&mut w, &clock, 16.0, true, OVER_LEVEL_0_US)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(ran.len(), 2, "the loading mode serves all");
    assert!(ran.contains(&a) && ran.contains(&b));
}

/// Property 9 (`CCObject::SetActive` 0x00698CD0 steps the object's timer at each change of the active byte): the time
/// an object spent inactive is not handed to it; its first update after it is made active again is told the time since
/// then.
#[test]
fn time_spent_inactive_is_not_handed_to_an_object() {
    let mut w = World::default();
    let clock = slice_clock(&mut w);
    let hero = w.hero();
    let c = listed(&mut w, 2);
    let active = |w: &mut World, on: bool| {
        let args = [Value::Object(c), Value::Int(on.into()), Value::Int(0), Value::Int(0)];
        call(w, hero, SET_OBJECT_ACTIVE, &args);
        assert_eq!(w.get(c).unwrap().active, on);
    };
    let told = |w: &mut World, ms: f32| {
        level_pass(w, &clock, ms, false, 0)
            .into_iter()
            .find(|(id, _)| *id == c)
            .map(|(_, dt)| dt)
    };
    assert_eq!(told(&mut w, 16.0), Some(0.0), "the first update sets its timer");
    assert_eq!(told(&mut w, 16.0), Some(16.0));
    active(&mut w, false);
    assert_eq!(told(&mut w, 16.0), None, "inactive: no update");
    assert_eq!(told(&mut w, 16.0), None);
    active(&mut w, true);
    assert_eq!(
        told(&mut w, 16.0),
        Some(16.0),
        "the one frame since it was made active, not three"
    );
}

/// Property 9, the client half (`ClientAIMaster::Update` 0x0064A2D0 calls slot +0x160 for every object of its list with
/// its own timer's step, the call at 0x0064A463, under no budget; with the clocks stopped it runs only the paused walk):
/// an object on the shown list gets its client update every frame the world runs, with the frame's step, whether or
/// not the level pass reached it; an object off the list gets none.
#[test]
fn a_shown_object_gets_its_client_update_every_frame_outside_the_levels() {
    /// Fixture: the client master's step this frame, in seconds.
    const STEP: f32 = 0.016;
    let mut w = World::default();
    let clock = slice_clock(&mut w);
    let a = listed(&mut w, 0);
    let b = listed(&mut w, 0);
    let ran = level_pass(&mut w, &clock, 16.0, false, OVER_LEVEL_0_US);
    assert_eq!(ran.len(), 1, "the level pass reached one of the two");
    assert_eq!(w.client_secs(a, STEP), Some(STEP));
    assert_eq!(w.client_secs(b, STEP), Some(STEP));

    crate::world::objects::scene::set_visibility_immediate(&mut w, b, false);
    assert_eq!(w.client_secs(b, STEP), None, "off the shown list");
    w.set_paused(true);
    assert_eq!(w.client_secs(a, STEP), None, "the clocks stopped");
}

/// A host whose objects' variables are declared by their templates before any script runs, as the game's are.
struct Declared;

impl crate::world::game::Data for Declared {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn locals_declared_first(&self) -> bool {
        true
    }
}

/// A script command run by the module against [`Declared`]'s data; what it leaves on the stack.
fn call_declared(w: &mut World, command: u16, args: &[Value]) -> Vec<Value> {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = w.module();
    let mut functions = Functions::new(w);
    functions.data = Some(&Declared);
    machine.run(&script, &mut functions).unwrap();
    machine.stack().to_vec()
}

/// Property 10 (the SetLocal handlers ask `ScriptVariableTable::FindOrCreateVariable` 0x00703BF0 with create 0, as
/// SetLocalInt 0x00656120 does at 0x0065624B, so a name the table does not hold under that type gets nothing;
/// `ScriptVariableTable::WriteToSave` 0x00705A70 writes only the records whose changed byte is set): a set on a name
/// the template does not declare for that type stores nothing and the get answers the type's default; a save holds only
/// the variables a script has set. The save's value has the five kinds alone (`SavedVar`: int, float, string, object,
/// resource, the five `GetSaveLabelForType` 0x007024A0 answers for).
#[test]
fn a_set_on_an_undeclared_variable_stores_nothing_and_a_save_holds_only_what_scripts_set() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let name = |n: &str| Value::String(n.into());
    let object = Value::Object(c);
    let locals = &mut w.get_mut(c).unwrap().locals;
    locals.ints.declare("COUNT".to_owned(), 1);
    locals.ints.declare("UNTOUCHED".to_owned(), 2);
    locals.floats.declare("RATE".to_owned(), 1.5);

    // A name no type declares, and a name declared as a float alone set as an int: nothing is stored.
    call_declared(&mut w, SET_LOCAL_INT, &[object.clone(), name("NEW"), Value::Int(7)]);
    call_declared(&mut w, SET_LOCAL_INT, &[object.clone(), name("RATE"), Value::Int(7)]);
    assert_eq!(
        call_declared(&mut w, GET_LOCAL_INT, &[object.clone(), name("NEW")]),
        [Value::Int(0)]
    );
    assert_eq!(
        call_declared(&mut w, GET_LOCAL_INT, &[object.clone(), name("RATE")]),
        [Value::Int(0)]
    );
    assert_eq!(
        call_declared(&mut w, GET_LOCAL_FLOAT, &[object.clone(), name("RATE")]),
        [Value::Float(1.5)],
        "the float the template declared stands"
    );
    assert!(
        w.get(c).unwrap().locals.write_to_save().is_empty(),
        "nothing set, nothing saved"
    );

    // A declared name set: stored, read back, and the one variable the save holds.
    call_declared(&mut w, SET_LOCAL_INT, &[object.clone(), name("COUNT"), Value::Int(5)]);
    assert_eq!(
        call_declared(&mut w, GET_LOCAL_INT, &[object, name("COUNT")]),
        [Value::Int(5)]
    );
    assert_eq!(
        w.get(c).unwrap().locals.write_to_save(),
        [("COUNT".to_owned(), SavedVar::Int(5))]
    );
}
