//! The scripting page's requirements of the AI master's queue: where an event is put (`AddEventDeltaTime` 0x0064ACE0),
//! when the frame drains it (`World_Update` 0x0064B010, `AIMaster::Update` 0x0064AF00, `UpdateState` 0x0064AE30) and in
//! which order, and the script commands that queue (`SignalEvent` 0x00657E40, `DelayEvent` 0x00657F30): the page's
//! properties 6 and 7.

use super::*;
use crate::gui::GameMode;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    DELAY_EVENT, EVENT, GET_CURRENT_EVENT, GET_EVENT_TYPE, GET_LOCAL_INT, SET_LOCAL_INT, SIGNAL_EVENT,
};
use crate::world::state::timer::DAY_SECONDS;

/// Fixture: an id no object has.
const STRAY: u32 = 0xDEAD;
/// The frame the tests' slice opens, milliseconds.
const FRAME_MS: f32 = 16.0;

/// When a script the drain runs queues an event with no delay, the AI master shall deliver it in that same drain, in
/// this order: every event already due, then it. [UpdateState 0x0064AE30: `EventPending` 0x0064A850 asked again after
/// each event at 0x0064AEE7; Update 0x0064AF00 reads the world time once at 0x0064AF26; AddEventNow 0x0064A630; World_Update
/// 0x0064B010, the drain at 0x0064B047]
#[test]
fn an_event_a_drained_script_queues_is_delivered_in_that_drain_after_those_due() {
    let mut w = world();
    let a = area(&mut w);
    let [first, second, third] =
        ["a", "b", "c"].map(|script| object_in(&mut w, a, ObjectType::Creature, script, script));
    let mut ops = vec![
        i(0),
        i(SCRIPTS_OTHER),
        action(EVENT, 1),
        Op::Const(O(third)),
        action(SIGNAL_EVENT, 3),
    ];
    ops.push(Op::Retn);
    let mut book = reporters(&["b", "c"]).with("a", ops);
    queue(&mut w, first, 0, event(SCRIPTS_OWN, OBJECT_INVALID, OBJECT_INVALID));
    queue(&mut w, second, 0, event(SCRIPTS_OWN, OBJECT_INVALID, OBJECT_INVALID));
    let done = drain(&mut w, &mut book);
    assert_eq!(
        ran(&done),
        [
            ("a", first, SCRIPTS_OWN),
            ("b", second, SCRIPTS_OWN),
            ("c", third, SCRIPTS_OTHER)
        ]
    );
    assert!(queued(&w).is_empty());
}

/// When an object's update queues an event with no delay, the AI master shall deliver it at the next frame's drain and
/// never inside the objects' update. [World_Update 0x0064B010: the drain at 0x0064B047 before the levels' walk;
/// AddEventDeltaTime 0x0064ACE0, AddEventNow 0x0064A630]
#[test]
fn an_event_the_objects_update_queues_waits_for_the_next_frames_drain() {
    let mut w = world();
    let c = creature(&mut w, "rec");
    let mut book = Book::default().with("rec", [keep_type("GOT"), vec![Op::Retn]].concat());
    let mut stepped = 0;
    let during = {
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.scripts = Some(&mut book);
        let mut step = |f: &mut Functions<'_>, id: u32| {
            if id == c {
                stepped += 1;
                queue(f.game.world, c, 0, event(SCRIPTS_OWN, c, OBJECT_INVALID));
            }
        };
        crate::frame::update_creatures(&mut f, FRAME_MS, false, &crate::frame::OpenHost, &mut step)
    };
    assert_eq!(stepped, 1, "the creature's update ran its step");
    assert!(
        ran(&during).iter().all(|r| r.2 != SCRIPTS_OWN),
        "not inside the update pass"
    );
    assert_eq!(local_int(&w, c, "GOT"), None);
    let for_c: Vec<(u32, i32)> = queued(&w).into_iter().filter(|(to, _)| *to == c).collect();
    assert_eq!(for_c, [(c, SCRIPTS_OWN)], "queued for the next drain");
    let next = frame_drain(&mut w, &mut book);
    assert_eq!(ran(&next), [("rec", c, SCRIPTS_OWN)]);
    assert_eq!(local_int(&w, c, "GOT"), Some(SCRIPTS_OWN));
}

/// Which drain a budget row makes.
#[derive(Clone, Copy, Debug)]
enum Drain {
    /// The frame's, in explore.
    Frame,
    /// The loading mode's, at its area steps.
    Loading,
    /// Character creation's, the game paused.
    CharGen,
}

/// The hero, whose script reports itself, with `count` events of types 1000 up queued for now; the frame's slice open
/// and its clock giving `readings` in order, the last one repeated.
fn budgeted(count: usize, readings: &'static [i64]) -> (World, u32, Book) {
    let mut w = world();
    crate::ai::ai_slice::begin_frame(&mut w, FRAME_MS, false);
    let hero = w.hero();
    w.get_mut(hero).unwrap().script = "rec".into();
    for n in 0..count {
        queue(&mut w, hero, 0, event(1000 + n as i32, OBJECT_INVALID, OBJECT_INVALID));
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    w.slice.set_clock(move || {
        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        readings[i.min(readings.len() - 1)]
    });
    (w, hero, reporters(&["rec"]))
}

/// When the frame's drain is past its budget of 1000 + 100 x (queued / 10) us, the AI master shall leave the rest for
/// the next frame in their order, the first event always run. [UpdateState 0x0064AE30: 0x0064AE33, the 500 of
/// 0x00C0137C at 0x0064AE4A, 0x0064AE65..0x0064AE76, the first event 0x0064AEA9, `CMP EAX, EDI; JA` at 0x0064AEBE;
/// GameModeCharGen::Update 0x007193C0]
#[test]
fn the_frames_drain_stops_strictly_past_its_budget_and_goes_on_next_frame_in_order() {
    struct Row {
        case: &'static str,
        queued: usize,
        /// The clock's readings: the drain's start, then one before each event after the first.
        readings: &'static [i64],
        drain: Drain,
        ran: usize,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "the first runs whatever the clock", queued: 20, readings: &[0, 1_000_000], drain: Drain::Frame, ran: 1 },
        Row { case: "exactly the budget runs, a microsecond past stops", queued: 20, readings: &[500, 1700, 1701], drain: Drain::Frame, ran: 2 },
        Row { case: "300 us a reading over 20 queued: five", queued: 20, readings: &[300, 600, 900, 1200, 1500, 1800], drain: Drain::Frame, ran: 5 },
        Row { case: "a stopped clock never passes it", queued: 20, readings: &[0], drain: Drain::Frame, ran: 20 },
        Row { case: "9 queued: 1050 us is past 1000", queued: 9, readings: &[0, 1050], drain: Drain::Frame, ran: 1 },
        Row { case: "10 queued: 1050 us is within 1100", queued: 10, readings: &[0, 1050], drain: Drain::Frame, ran: 10 },
        Row { case: "500 queued: budgeted", queued: 500, readings: &[0, 1_000_000], drain: Drain::Frame, ran: 1 },
        Row { case: "501 queued: unbudgeted", queued: 501, readings: &[0, 1_000_000], drain: Drain::Frame, ran: 501 },
        Row { case: "the loading mode's area steps: unbudgeted", queued: 20, readings: &[0, 1_000_000], drain: Drain::Loading, ran: 20 },
        Row { case: "character creation, paused: unbudgeted", queued: 20, readings: &[0, 1_000_000], drain: Drain::CharGen, ran: 20 },
    ];
    for Row {
        case,
        queued: count,
        readings,
        drain,
        ran: runs,
    } in rows
    {
        let (mut w, hero, mut book) = budgeted(count, readings);
        match drain {
            Drain::Frame => {}
            Drain::Loading => {
                w.begin_loading(crate::gui::mode_effects::LoadKind::AreaLoadSteps as i32);
            }
            Drain::CharGen => {
                w.enter_mode(GameMode::CharGen);
                assert!(w.set_paused(true), "{case}");
            }
        }
        let kinds = |d: &Dispatched| ran(d).iter().map(|r| r.2).collect::<Vec<_>>();
        let first = frame_drain(&mut w, &mut book);
        assert_eq!(kinds(&first), (1000..1000 + runs as i32).collect::<Vec<_>>(), "{case}");
        assert_eq!(queued(&w).len(), count - runs, "{case}: the rest wait");
        w.slice.set_clock(|| 0);
        let next = frame_drain(&mut w, &mut book);
        assert_eq!(
            kinds(&next),
            (1000 + runs as i32..1000 + count as i32).collect::<Vec<_>>(),
            "{case}: in order"
        );
        assert!(ran(&next).iter().all(|r| r.1 == hero), "{case}");
    }
    // A due destroy is counted as any other event: behind one the budget stops at, its object stays a frame more.
    let (mut w, _, mut book) = budgeted(1, &[0, 1_000_000]);
    let a = area(&mut w);
    let p = object_in(&mut w, a, ObjectType::Placeable, "p", "");
    crate::world::destroy::queue(&mut w, p, 0.0);
    frame_drain(&mut w, &mut book);
    assert!(w.get(p).is_some(), "the clock is past the budget after the first event");
    frame_drain(&mut w, &mut book);
    assert!(w.get(p).is_none(), "the next frame's first event is the destroy");
}

/// When a script queues an event and then destroys the object with no delay, the AI master shall deliver both in the
/// order queued, the script running on the object before it is destroyed. [UpdateState 0x0064AE30: `PopEvent` at
/// 0x0064AEC4, `ProcessEvent` 0x0064A8C0 at 0x0064AED4; `CCObject::ForScript_DestroyObject` 0x00696A60; the destroy's
/// kind 0xB in `CCObject::EventHandler` 0x00698A50]
#[test]
fn a_destroy_is_delivered_at_its_place_in_the_queue() {
    let mut w = world();
    let a = area(&mut w);
    let p = object_in(&mut w, a, ObjectType::Placeable, "p", "rec");
    queue(&mut w, p, 0, event(SCRIPTS_OWN, OBJECT_INVALID, OBJECT_INVALID));
    crate::world::destroy::queue(&mut w, p, 0.0);
    let done = drain(&mut w, &mut reporters(&["rec"]));
    assert_eq!(
        ran(&done),
        [("rec", p, SCRIPTS_OWN)],
        "the event queued first runs on the object"
    );
    assert!(
        w.get(p).is_none(),
        "and the destroy behind it is delivered in the same drain"
    );
}

/// When the queue is drained, the AI master shall deliver the events from the front while the front one is due by the
/// world time read once, stopping at the first not yet due, whatever is behind it. [Update 0x0064AF00: `WorldTime`
/// 0x00A35AF0 at 0x0064AF26; `EventPending` 0x0064A850 (`CompareTimes` <= 0); UpdateState 0x0064AE30: 0x0064AE95,
/// 0x0064AE9C; AIMaster::Load 0x0064AAD0 appends as read]
#[test]
fn the_drain_delivers_from_the_front_while_it_is_due() {
    struct Row {
        case: &'static str,
        /// The events as the queue holds them, front first: (type, seconds from now).
        held: &'static [(i32, f64)],
        delivered: &'static [i32],
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "one past, one due now, one later", held: &[(1, -1.0), (2, 0.0), (3, 1.0)], delivered: &[1, 2] },
        Row { case: "a due one behind a front not yet due waits", held: &[(1, 1.0), (2, 0.0)], delivered: &[] },
        Row { case: "none due", held: &[(1, 1000.0)], delivered: &[] },
    ];
    for Row { case, held, delivered } in rows {
        let mut w = world();
        let c = creature(&mut w, "rec");
        let now = w.now;
        for &(kind, after) in held {
            let e = event(kind, OBJECT_INVALID, c);
            w.queue_restored(
                c,
                Queued {
                    at: now + after,
                    event: e,
                    script: None,
                },
            );
        }
        let done = drain(&mut w, &mut reporters(&["rec"]));
        assert_eq!(ran(&done).iter().map(|r| r.2).collect::<Vec<_>>(), delivered, "{case}");
        assert_eq!(queued(&w).len(), held.len() - delivered.len(), "{case}");
    }
    // Twenty due, however long the clock says the unbudgeted drain took: all.
    let (mut w, _, mut book) = budgeted(20, &[100_000, 200_000, 300_000]);
    assert_eq!(ran(&drain(&mut w, &mut book)).len(), 20);
}

/// While the world is held, the AI master shall read the world time frozen at the hold, so an event falls due as far on
/// from the thaw as it was from the freeze. [`WorldTimer::Freeze` 0x00A35DE0; `WorldTime` 0x00A35AF0: the frozen reading
/// +0x58 at 0x00A35AFF]
#[test]
fn a_held_world_time_stands_at_the_freeze() {
    let mut w = world();
    let c = creature(&mut w, "rec");
    let mut book = reporters(&["rec"]);
    w.tick(10.0);
    queue(&mut w, c, 1000, event(1, OBJECT_INVALID, OBJECT_INVALID));
    w.set_held(true);
    let frozen = w.world_timer();
    w.tick(20.0);
    assert_eq!(w.world_timer(), frozen);
    assert!(drain(&mut w, &mut book).ran.is_empty(), "the timer stood at the freeze");
    w.set_held(false);
    w.tick(20.5);
    assert!(drain(&mut w, &mut book).ran.is_empty(), "half a second after the thaw");
    w.tick(21.0);
    assert_eq!(
        ran(&drain(&mut w, &mut book)),
        [("rec", c, 1)],
        "a second after the thaw"
    );
}

/// When an event is queued, the AI master shall immediately put it behind the events of its time for 0 milliseconds and
/// in front of them for any other count; a day's milliseconds or more, nowhere. [AddEventDeltaTime 0x0064ACE0:
/// 0x0064AD32, `TEST EDI, EDI; JBE` at 0x0064AD56; AddEventNow 0x0064A630; AddEventLater 0x0064A740]
#[test]
fn an_events_milliseconds_alone_choose_its_end_of_its_time() {
    let mut w = world();
    let me = creature(&mut w, "");
    let day_ms = (DAY_SECONDS * 1000.0) as i32;
    assert!(w.add_event_delta_time(me, 1, 0, EventData::new(1), None));
    assert!(w.add_event_delta_time(me, 1, 0, EventData::new(2), None));
    assert!(w.add_event_delta_time(me, 0, 0, EventData::new(3), None));
    assert!(w.add_event_delta_time(me, 0, -100, EventData::new(4), None));
    assert!(!w.add_event_delta_time(me, 0, day_ms, EventData::new(5), None));
    assert_eq!(queued(&w).iter().map(|q| q.1).collect::<Vec<_>>(), [4, 3, 1, 2]);
}

/// When a script delays an event by a day's seconds or a multiple, DelayEvent shall immediately queue it that many days on
/// with no milliseconds, behind an event due then. [DelayEvent 0x00657F30: `SecondsToDays` 0x00A35D80,
/// `SecondsToDayMilliseconds` 0x00A35CF0, the equal counts let in at 0x00A35D1A and 0x00A35D95; 0x0064AD56]
#[test]
fn delay_event_splits_its_seconds_into_days_and_milliseconds() {
    let mut w = world();
    let me = creature(&mut w, "");
    let delay = |w: &mut World, kind: i32, seconds: f32| {
        let mut ops = vec![
            s(""),
            i(kind),
            action(EVENT, 1),
            Op::Const(O(me)),
            Op::Const(F(seconds)),
        ];
        ops.extend([action(DELAY_EVENT, 4), Op::Retn]);
        assert!(run(w, me, ops).ok());
    };
    let now = w.now;
    delay(&mut w, 1, DAY_SECONDS);
    let due: Vec<f64> = w.pending_events().iter().map(|(_, q)| q.at - now).collect();
    assert_eq!(
        due,
        [f64::from(DAY_SECONDS)],
        "one day's seconds queue the event a day on"
    );
    w.add_event_delta_time(me, 2, 0, EventData::new(2), None);
    delay(&mut w, 3, 2.0 * DAY_SECONDS);
    assert_eq!(queued(&w).iter().map(|q| q.1).collect::<Vec<_>>(), [1, 2, 3]);
}

/// Whenever the world is held, the game is paused or the mode runs no world, the AI master shall never deliver a queued
/// event in a frame, character creation excepted. [World_Update 0x0064B010: the stopped byte at 0x0064B01C, `JNZ`
/// 0x0064B027; GameModeController::Update 0x00641F90: 0x00641FA4, slot +0x48 at 0x00641FAB; `SetPaused` 0x005D6740;
/// GameModeCharGen::Update 0x007193C0]
#[test]
fn the_frame_delivers_no_queued_event_where_it_does_not_drain() {
    struct Row {
        case: &'static str,
        stop: fn(&mut World),
        delivers: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "held", stop: |w| { w.set_held(true); }, delivers: false },
        Row { case: "paused", stop: |w| assert!(w.set_paused(true)), delivers: false },
        Row { case: "a movie", stop: |w| { w.game_mode_controller.set_mode_for_test(GameMode::Movie); }, delivers: false },
        Row { case: "the party picker", stop: |w| { w.game_mode_controller.set_mode_for_test(GameMode::PartyPicker); }, delivers: false },
        Row { case: "the fixed camera", stop: |w| { w.game_mode_controller.set_mode_for_test(GameMode::Fixed); }, delivers: false },
        Row { case: "no mode", stop: |w| { w.game_mode_controller.set_mode_for_test(GameMode::Invalid); }, delivers: false },
        Row { case: "character creation", stop: |w| { w.enter_mode(GameMode::CharGen); }, delivers: true },
    ];
    for Row { case, stop, delivers } in rows {
        let mut w = world();
        let hero = w.hero();
        w.get_mut(hero).unwrap().script = "rec".into();
        let mut book = reporters(&["rec"]);
        queue(&mut w, hero, 0, event(SCRIPTS_OWN, OBJECT_INVALID, OBJECT_INVALID));
        stop(&mut w);
        assert_eq!(!frame_drain(&mut w, &mut book).ran.is_empty(), delivers, "{case}");
        // The hold, the pause and the mode lifted: the first frame delivers it.
        w.set_held(false);
        w.set_paused(false);
        w.game_mode_controller.set_mode_for_test(GameMode::Explore);
        frame_drain(&mut w, &mut book);
        assert!(queued(&w).is_empty(), "{case}: delivered once the world runs");
    }
}

/// When the engine raises an event through AddEventDeltaTime, the AI master shall queue it, running no script inside
/// the raise, and deliver it at the next drain the world runs, in the order raised. [AddEventDeltaTime 0x0064ACE0 from
/// a creature's add to area 0x006B6C7F, a placeable's 0x00750BB1, the swing 0x006A615F, `UpdateMemberGuiStats`
/// 0x0062FF57, `ApplyPartyChanges` 0x00767033]
#[test]
fn an_engine_raise_is_queued_and_waits_for_a_held_world() {
    use crate::game::combat::attack::attack_record::{Hand, Swing};
    use crate::game::party::member_gui_stats::{PARTY_MONEY_CHANGED, announce_money};
    use crate::game_modes::screens::{PARTYPICKER_CLOSED, picker_submit};
    struct Row {
        case: &'static str,
        /// The raise, made with the world held: the (receiver, type) pairs it raised, in order.
        raise: fn(&mut World) -> Vec<(u32, i32)>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a placeable's SPAWN", raise: |w| {
            let a = area(w);
            let p = object_in(w, a, ObjectType::Placeable, "p", "rec");
            w.add_to_area(p);
            vec![(p, crate::scripting::events::SPAWN)]
        } },
        Row { case: "an attack's impact", raise: |w| {
            let a = area(w);
            let attacker = object_in(w, a, ObjectType::Creature, "c", "rec");
            let target = object_in(w, a, ObjectType::Creature, "t", "");
            while w.next_due().is_some() {}
            let hit = Hand { result: 1, target, effect: -1 };
            crate::game::combat::attack::swing::attack_impact(w, attacker, target, &Swing { hands: [hit, Hand::RESET], left: false });
            vec![(attacker, crate::game::combat::attack::ATTACK_IMPACT)]
        } },
        Row { case: "the screens' events to the module", raise: |w| {
            let (module, hero) = (w.module(), w.hero());
            w.get_mut(module).unwrap().script = "rec".into();
            announce_money(w, hero);
            picker_submit(w, &[], &[]);
            vec![(module, PARTY_MONEY_CHANGED), (module, PARTYPICKER_CLOSED)]
        } },
    ];
    for Row { case, raise } in rows {
        let mut w = world();
        let mut book = reporters(&["rec"]);
        w.set_held(true);
        let raised = raise(&mut w);
        assert!(drain(&mut w, &mut book).ran.is_empty(), "{case}: held, it waits");
        w.set_held(false);
        let done = drain(&mut w, &mut book);
        let got: Vec<(u32, i32)> = ran(&done).iter().map(|r| (r.1, r.2)).collect();
        assert_eq!(got, raised, "{case}");
    }
}

/// The ops of `SetLocalInt(OBJECT_SELF, name, GetEventType(GetCurrentEvent()))`.
fn keep_type(name: &str) -> Vec<Op> {
    vec![
        action(GET_CURRENT_EVENT, 0),
        action(GET_EVENT_TYPE, 1),
        s(name),
        Op::SelfObject,
        action(SET_LOCAL_INT, 3),
    ]
}

/// A creature in an area whose script "recv" keeps its event's type as its local GOT; "own" sets its local OWN to 1.
fn receiver(w: &mut World) -> (u32, Book) {
    let c = creature(w, "recv");
    let own = vec![i(1), s("OWN"), Op::SelfObject, action(SET_LOCAL_INT, 3), Op::Retn];
    (
        c,
        Book::default()
            .with("recv", [keep_type("GOT"), vec![Op::Retn]].concat())
            .with("own", own),
    )
}

/// When a script calls SignalEvent, the script command shall immediately run the receiver's script where
/// bProcessImmediate is given and not 0, else queue the event for the drain, pushing nothing in either case.
/// [SignalEvent 0x00657E40: the count's `CMP argc,2 / JLE` at 0x00657E84, 0 at 0x00657E51, AddEventDeltaTime(0, 0) at
/// 0x00657EDE, AIMaster::DeliverNow 0x0064AD80 at 0x00657EFC, `XOR EAX,EAX` at 0x00657EE3 and 0x00657F01]
#[test]
fn signal_event_runs_the_receiver_inside_the_call_only_when_immediate() {
    struct Row {
        case: &'static str,
        immediate: Option<i32>,
        inside: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "immediate", immediate: Some(1), inside: true },
        Row { case: "not immediate", immediate: Some(0), inside: false },
        Row { case: "two arguments: not immediate", immediate: None, inside: false },
    ];
    for Row {
        case,
        immediate,
        inside,
    } in rows
    {
        let mut w = world();
        let (c, mut book) = receiver(&mut w);
        let mut ops = vec![Op::Const(F(1.5))];
        ops.extend(immediate.map(i));
        ops.extend([
            i(5),
            action(EVENT, 1),
            Op::Const(O(c)),
            action(SIGNAL_EVENT, 2 + u8::from(immediate.is_some())),
        ]);
        ops.extend([s("GOT"), Op::Const(O(c)), action(GET_LOCAL_INT, 2), Op::Retn]);
        let module = w.module();
        let ran_ = run_with(&mut w, &mut book, module, ops);
        let read = if inside { 5 } else { 0 };
        assert_eq!(
            ran_.stack,
            [F(1.5), I(read)],
            "{case}: the cell under kept, nothing pushed"
        );
        assert_eq!(queued(&w).len(), usize::from(!inside), "{case}");
        drain(&mut w, &mut book);
        assert_eq!(
            local_int(&w, c, "GOT"),
            Some(5),
            "{case}: delivered by the drain at the latest"
        );
    }
}

/// When a script calls DelayEvent, the script command shall never run a script inside the call: it shall queue the
/// event its seconds on, even at 0, with the script named for a count of 4, and push nothing. [DelayEvent 0x00657F30:
/// `CMP argc,4 / JL` at 0x00657FAA, AddEventDeltaTime 0x0064ACE0 at 0x0065806F, the script at 0x00658023, `XOR EAX,EAX`
/// at 0x0065809F]
#[test]
fn delay_event_queues_its_event_its_seconds_on() {
    struct Row {
        case: &'static str,
        seconds: f32,
        /// The script named, none for a call of three.
        script: Option<&'static str>,
        /// The locals the delivery sets.
        sets: &'static str,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "three arguments at 0 s: the object's script", seconds: 0.0, script: None, sets: "GOT" },
        Row { case: "an empty name: the object's script", seconds: 0.0, script: Some(""), sets: "GOT" },
        Row { case: "a name: that script", seconds: 0.0, script: Some("own"), sets: "OWN" },
        Row { case: "two seconds", seconds: 2.0, script: Some(""), sets: "GOT" },
    ];
    for Row {
        case,
        seconds,
        script,
        sets,
    } in rows
    {
        let mut w = world();
        let (c, mut book) = receiver(&mut w);
        let mut ops = vec![Op::Const(F(1.5))];
        ops.extend(script.map(s));
        ops.extend([i(5), action(EVENT, 1), Op::Const(O(c)), Op::Const(F(seconds))]);
        ops.extend([action(DELAY_EVENT, 3 + u8::from(script.is_some())), Op::Retn]);
        let module = w.module();
        assert_eq!(
            run_with(&mut w, &mut book, module, ops).stack,
            [F(1.5)],
            "{case}: nothing pushed"
        );
        assert_eq!(queued(&w).len(), 1, "{case}: queued");
        assert_eq!(
            (local_int(&w, c, "GOT"), local_int(&w, c, "OWN")),
            (None, None),
            "{case}: nothing ran inside"
        );
        if seconds > 0.0 {
            assert!(
                drain(&mut w, &mut book).ran.is_empty(),
                "{case}: not due before its seconds"
            );
            later(&mut w, (seconds * 1000.0) as u32);
        }
        drain(&mut w, &mut book);
        let want = if sets == "GOT" {
            (Some(5), None)
        } else {
            (None, Some(1))
        };
        assert_eq!((local_int(&w, c, "GOT"), local_int(&w, c, "OWN")), want, "{case}");
    }
}

/// If SignalEvent or DelayEvent names an id that is no object, the party or OBJECT_INVALID, or a world map or a pin,
/// then the script command shall run no script for it, at once or at a drain. [SignalEvent 0x00657E40: the `JZ` at
/// 0x00657EB1, 0x00657F18; DelayEvent 0x00657F30: the `JZ` at 0x00657FFA, 0x00658084; ProcessEvent 0x0064A8C0 for a
/// map or a pin]
#[test]
fn an_event_signalled_or_delayed_to_no_receiver_runs_nothing() {
    #[derive(Clone, Copy)]
    enum To {
        Stray,
        Invalid,
        Party,
        Map,
        Pin,
    }
    struct Row {
        case: &'static str,
        to: To,
        /// Whether the command queues the event for the drain to drop.
        queues: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "an id of nothing", to: To::Stray, queues: false },
        Row { case: "OBJECT_INVALID", to: To::Invalid, queues: false },
        Row { case: "the party", to: To::Party, queues: false },
        Row { case: "a world map", to: To::Map, queues: true },
        Row { case: "a pin", to: To::Pin, queues: true },
    ];
    for Row { case, to, queues } in rows {
        for (command, flag) in [(SIGNAL_EVENT, Some(0)), (SIGNAL_EVENT, Some(1)), (DELAY_EVENT, None)] {
            let mut w = world();
            let module = w.module();
            let receiver = match to {
                To::Stray => STRAY,
                To::Invalid => OBJECT_INVALID,
                To::Party => w.party(),
                To::Map => w.add(ObjectType::Map, "m", "m", module, Vec3::ZERO),
                To::Pin => w.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO),
            };
            if let Some(o) = w.get_mut(receiver) {
                o.script = "recv".into();
            }
            let mut book = Book::default().with("recv", [keep_type("GOT"), vec![Op::Retn]].concat());
            let ops = match flag {
                Some(immediate) => vec![
                    i(immediate),
                    i(5),
                    action(EVENT, 1),
                    Op::Const(O(receiver)),
                    action(command, 3),
                ],
                None => vec![
                    s(""),
                    i(5),
                    action(EVENT, 1),
                    Op::Const(O(receiver)),
                    Op::Const(F(0.0)),
                    action(command, 4),
                ],
            };
            let ran_ = run_with(&mut w, &mut book, module, [ops, vec![Op::Retn]].concat());
            assert!(ran_.ok(), "{case}");
            let immediate = flag == Some(1);
            assert_eq!(
                queued(&w).len(),
                usize::from(queues && !immediate),
                "{case} {command} {flag:?}"
            );
            assert!(drain(&mut w, &mut book).ran.is_empty(), "{case} {command} {flag:?}");
            assert_eq!(local_int(&w, receiver, "GOT"), None, "{case} {command} {flag:?}");
        }
    }
}
