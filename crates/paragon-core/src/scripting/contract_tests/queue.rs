//! The scripting page's requirements of the AI master's queue: where an event is put (`AddEventDeltaTime` 0x0064ACE0),
//! when the frame drains it (`World_Update` 0x0064B010, `AIMaster::Update` 0x0064AF00, `UpdateState` 0x0064AE30) and in
//! which order, and the script commands that queue (`SignalEvent` 0x00657E40, `DelayEvent` 0x00657F30): the page's
//! properties 6 and 7.

use super::*;
use crate::game::Game;
use crate::gui::GameMode;
use crate::scripting::commands::names::{
    DELAY_EVENT, EVENT, FLOAT_TO_INT, GET_CURRENT_EVENT, GET_EVENT_TYPE, GET_LOCAL_INT, GET_REMAINING_COOLDOWN,
    SET_LOCAL_INT, SIGNAL_EVENT,
};

/// The frame the tests' slice opens, milliseconds.
const FRAME_MS: f32 = 16.0;

/// When a script the drain runs queues an event with no delay, the AI master shall deliver it in that same drain, in
/// this order: every event already due, then it. [UpdateState 0x0064AE30: `EventPending` 0x0064A850 asked again after
/// each event at 0x0064AEE7; Update 0x0064AF00 reads the world time once at 0x0064AF26; AddEventNow 0x0064A630;
/// World_Update 0x0064B010, the drain at 0x0064B047]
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
    crate::test_support::declare_ints(&mut w, c, &["GOT"]);
    let mut book = Book::default().with("rec", [keep_type("GOT"), vec![Op::Retn]].concat());
    let mut stepped = 0;
    let during = {
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.scripts = Some(&mut book);
        let mut step = |f: &mut Game<'_>, id: u32| {
            if id == c {
                stepped += 1;
                queue(f.world, c, 0, event(SCRIPTS_OWN, c, OBJECT_INVALID));
            }
        };
        crate::frame::update_creatures(&mut f.game, FRAME_MS, false, &crate::frame::OpenHost, &mut step)
    };
    assert_eq!(stepped, 1, "the creature's update ran its step");
    assert!(
        ran(&during).iter().all(|r| r.2 != SCRIPTS_OWN),
        "not inside the update pass"
    );
    assert_eq!(local_int(&w, c, "GOT"), Some(0), "the declared value as it was");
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
    crate::ai::ai_slice::begin_frame(&mut w, false, true);
    let hero = w.hero();
    w.script_state_mut(hero).unwrap().script = "rec".into();
    for n in 0..count {
        queue(&mut w, hero, 0, event(1000 + n as i32, OBJECT_INVALID, OBJECT_INVALID));
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    w.slice_mut().set_clock(move || {
        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        readings[i.min(readings.len() - 1)]
    });
    (w, hero, reporters(&["rec"]))
}

/// Fixture: an ability a creature's timer runs for.
const COOLING: i32 = 10;

/// When a frame runs the world, the AI master shall drain after the client pass: a script it delivers reads a cooldown
/// as that frame's tick left it. [GameModeController::Update 0x00641F90: ClientAIMaster::Update 0x0064A2D0 at
/// 0x00641FC0, then AIMaster::UpdateObjects 0x0064B010 and its drain at 0x0064B047; TickCooldowns 0x0071CA70]
#[test]
fn the_frames_drain_comes_after_the_client_pass() {
    let mut w = world();
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
    let c = creature(&mut w, "rec");
    crate::test_support::declare_ints(&mut w, c, &["LEFT"]);
    w.abilities_mut(c)
        .unwrap()
        .cooldowns_mut()
        .running(COOLING, "", 4.0, 4.0);
    // SetLocalInt(OBJECT_SELF, "LEFT", FloatToInt(GetRemainingCooldown(OBJECT_SELF, COOLING, "") * 1000.0)).
    let reads_the_cooldown = vec![
        s(""),
        i(COOLING),
        Op::SelfObject,
        action(GET_REMAINING_COOLDOWN, 3),
        Op::Const(F(1000.0)),
        Op::Mul(Pair::FloatFloat),
        action(FLOAT_TO_INT, 1),
        s("LEFT"),
        Op::SelfObject,
        action(SET_LOCAL_INT, 3),
        Op::Retn,
    ];
    let mut book = Book::default().with("rec", reads_the_cooldown);
    queue(&mut w, c, 0, event(SCRIPTS_OWN, c, OBJECT_INVALID));
    w.slice_mut().set_client_pass([(c, Some(1.0))]);
    let now = w.clock().now;
    let done = {
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.scripts = Some(&mut book);
        crate::frame::walk_frame(
            &mut f.game,
            &mut crate::game_modes::game_mode_controller::NoHost,
            now,
            1.0,
            &crate::frame::OpenHost,
            &mut |_, _| {},
        )
    };
    assert_eq!(ran(&done), [("rec", c, SCRIPTS_OWN)]);
    assert_eq!(
        local_int(&w, c, "LEFT"),
        Some(3000),
        "the second the client pass took off, seen by the script"
    );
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
                assert!(w.set_paused(true, false), "{case}");
            }
        }
        let kinds = |d: &Dispatched| ran(d).iter().map(|r| r.2).collect::<Vec<_>>();
        let first = frame_drain(&mut w, &mut book);
        assert_eq!(kinds(&first), (1000..1000 + runs as i32).collect::<Vec<_>>(), "{case}");
        assert_eq!(queued(&w).len(), count - runs, "{case}: the rest wait");
        w.slice_mut().set_clock(|| 0);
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
    crate::world::destroy::queue(&mut w, p, 0);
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
    crate::world::destroy::queue(&mut w, p, 0);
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
            vec![(attacker, crate::scripting::event_types::attack_impact::KIND)]
        } },
        Row { case: "the screens' events to the module", raise: |w| {
            let (module, hero) = (w.module(), w.hero());
            w.script_state_mut(module).unwrap().script = "rec".into();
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

/// A creature in an area whose script "recv" keeps its event's type as its local GOT; "own" sets its local OWN to 1;
/// both declared at 0, as its template declares its variables.
fn receiver(w: &mut World) -> (u32, Book) {
    let c = creature(w, "recv");
    crate::test_support::declare_ints(w, c, &["GOT", "OWN"]);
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
            (Some(0), Some(0)),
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
            (Some(5), Some(0))
        } else {
            (Some(0), Some(1))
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
                To::Stray => MISSING,
                To::Invalid => OBJECT_INVALID,
                To::Party => w.party(),
                To::Map => w.add(ObjectType::Map, "m", "m", module, Vec3::ZERO),
                To::Pin => w.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO),
            };
            if let Some(o) = w.script_state_mut(receiver) {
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

#[test]
fn null_event_handles_never_execute_a_receiver() {
    use crate::scripting::commands::names::{GET_EVENT_INTEGER, GET_LOCAL_EVENT};

    let mut w = world();
    let receiver = creature(&mut w, "reporter");
    let caller = w.hero();
    let mut book = reporters(&["reporter"]);
    let null = one(&call(
        &mut w,
        caller,
        GET_LOCAL_EVENT,
        &[O(OBJECT_INVALID), st("missing")],
    ))
    .clone();
    let zero = one(&call(&mut w, caller, EVENT, &[I(0)])).clone();
    for (handle, integer, runs) in [(zero, 0, 1), (null, -1, 0)] {
        assert_eq!(
            one(&call(&mut w, caller, GET_EVENT_INTEGER, &[handle.clone(), I(0)])),
            &I(integer)
        );
        let deliveries = [
            (SIGNAL_EVENT, vec![O(receiver), handle.clone(), I(1)]),
            (SIGNAL_EVENT, vec![O(receiver), handle.clone(), I(0)]),
            (DELAY_EVENT, vec![F(0.0), O(receiver), handle, st("reporter")]),
        ]
        .map(|(command, args)| {
            let mut ops = calling(command, args.len() as u8, &args);
            ops.push(Op::Retn);
            let sent = run_with(&mut w, &mut book, caller, ops);
            assert!(sent.ok() && sent.stack.is_empty(), "{sent:?}");
            let done = drain(&mut w, &mut book);
            sent.printed
                .iter()
                .chain(&done.log)
                .filter(|line| *line == "0reporter")
                .count()
        });
        assert_eq!(deliveries, [runs; 3], "immediate, queued and delayed");
    }
}

/// AIMaster::UpdateObjects (0x0064B010) tests worldClocksStopped once, before AIMaster::Update
/// (0x0064AF00). ToggleGamePause (0x0066A7A0) in the drain cannot cancel the walk already entered.
#[test]
fn ecs_proof_pause_in_drain_finishes_this_object_pass() {
    use crate::frame::{HostPart, OpenHost, walk_frame};
    use crate::game_modes::game_mode_controller::NoHost;
    use crate::scripting::commands::names::TOGGLE_GAME_PAUSE;

    let mut w = world();
    let c = creature(&mut w, "pause");
    crate::ai::ai_level::store_ai_level(&mut w, c, 4);
    let mut book = Book::default().with("pause", vec![i(1), action(TOGGLE_GAME_PAUSE, 1), Op::Retn]);
    queue(&mut w, c, 0, event(SCRIPTS_OWN, c, OBJECT_INVALID));
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.scripts = Some(&mut book);
    let mut steps = Vec::new();
    walk_frame(&mut f.game, &mut NoHost, 0.016, 0.016, &OpenHost, &mut |game, part| {
        if let HostPart::Step(turn) = part
            && turn.id == c
        {
            steps.push(game.world.paused());
        }
    });
    assert!(w.paused(), "the queued script paused the game");
    assert_eq!(steps, [true]);
}

/// An unbudgeted drain (over 500 queued, `AIMaster::UpdateState` 0x0064AE30) shall deliver at most the dispatch's
/// limit and return, the rest left queued. [Improvement over the exe, which loops while any event is due: a
/// self-signalling script held its frame (`MOST_EVENTS_A_DISPATCH`)]
#[test]
fn an_unbudgeted_drain_stops_at_the_dispatch_limit() {
    let (mut w, _, mut book) = budgeted(10_001, &[0]);
    let done = frame_drain(&mut w, &mut book);
    assert_eq!((done.ran.len(), w.queue_len()), (10_000, 1));
}

/// AIMaster::UpdateObjects (0x0064B010) asks for a budget outside loading even on its first
/// call. UpdateState (0x0064AE30) checks the 1000 us allowance before the second event.
#[test]
fn ecs_proof_first_explore_frame_already_budgets_the_drain() {
    use crate::frame::{OpenHost, walk_frame};
    use crate::game_modes::game_mode_controller::NoHost;

    let mut w = world();
    let c = creature(&mut w, "rec");
    let mut book = reporters(&["rec"]);
    for _ in 0..2 {
        queue(&mut w, c, 0, event(SCRIPTS_OWN, c, OBJECT_INVALID));
    }
    let reading = std::sync::atomic::AtomicI64::new(0);
    w.slice_mut()
        .set_clock(move || reading.fetch_add(1001, std::sync::atomic::Ordering::Relaxed));
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.scripts = Some(&mut book);
    let done = walk_frame(&mut f.game, &mut NoHost, 0.016, 0.016, &OpenHost, &mut |_, _| {});
    assert_eq!(ran(&done), [("rec", c, SCRIPTS_OWN)]);
}
