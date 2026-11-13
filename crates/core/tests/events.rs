//! The event queue's and the event delivery's contracts: where `AIMaster::AddEventDeltaTime` (0x0064ACE0) puts an event
//! among those due with it, `AIMaster::DeliverNow` (0x0064AD80) running one inside the call, and how
//! `CCObject::DeliverEventScript` (0x006985F0) tells an object's listeners.

mod common;

use paragon_core::script_commands::{
    ADD_TACTIC_PRESET_ID, DELAY_EVENT, DEPRECATED_EXECUTE_SCRIPT, ENABLEV_EVENT, EVENT as EVENT_COMMAND,
    GET_CURRENT_EVENT, GET_EVENT_TARGET, IS_EVENT_VALID, SET_LOCAL_INT, SET_LOCAL_OBJECT, SET_TACTIC_PRESET_ID,
    SIGNAL_EVENT,
};
use std::collections::HashMap;
use std::sync::Arc;

use common::{creature, world};
use paragon_core::Value::{Int as I, Object as O, String as S};
use paragon_core::{
    DAY_SECONDS, EventData, Functions, Machine, ObjectType, Op, Script, Scripts, Value, World, dispatch,
};

/// Scripts by name.
#[derive(Default)]
struct Table(HashMap<String, Arc<Script>>);

impl Table {
    fn with(mut self, name: &str, ops: Vec<Op>) -> Self {
        let mut ops = ops;
        ops.push(Op::Retn);
        self.0.insert(name.into(), Arc::new(Script::assemble(name, ops)));
        self
    }
}

impl Scripts for Table {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

fn text(t: &str) -> Value {
    S(Arc::from(t))
}

/// `SetLocalInt(object, name, value)` (64) as a script's ops.
fn set_int(object: u32, name: &str, value: i32) -> Vec<Op> {
    vec![
        Op::Const(I(value)),
        Op::Const(text(name)),
        Op::Const(O(object)),
        Op::Action {
            command: SET_LOCAL_INT,
            args: 3,
        },
    ]
}

/// `SetLocalObject(object, name, GetEventTarget(GetCurrentEvent()))` (108, 126, 73).
fn keep_target(object: u32, name: &str) -> Vec<Op> {
    vec![
        Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        },
        Op::Action {
            command: GET_EVENT_TARGET,
            args: 1,
        },
        Op::Const(text(name)),
        Op::Const(O(object)),
        Op::Action {
            command: SET_LOCAL_OBJECT,
            args: 3,
        },
    ]
}

/// `EnablevEvent(object, FALSE, kind)` (123): the object switches `kind` off.
fn switch_off(object: u32, kind: i32) -> Vec<Op> {
    vec![
        Op::Const(I(kind)),
        Op::Const(I(0)),
        Op::Const(O(object)),
        Op::Action {
            command: ENABLEV_EVENT,
            args: 3,
        },
    ]
}

fn local(w: &World, o: u32, name: &str) -> i32 {
    w.get(o).unwrap().locals.ints.get(name).copied().unwrap_or(0)
}

/// Runs `ops` as a script of `caller`'s with `scripts` to run the events it delivers at once.
fn run(w: &mut World, scripts: &mut Table, caller: u32, mut ops: Vec<Op>) {
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("caller", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut f = Functions::new(w);
    f.scripts = Some(scripts);
    machine.run(&script, &mut f).unwrap();
}

/// The kinds of the events waiting, front first.
fn queued_kinds(w: &World) -> Vec<i32> {
    w.pending_events().iter().map(|(_, q)| q.event.kind).collect()
}

/// `AddEventDeltaTime` 0x0064AD56 (`TEST EDI, EDI; JBE`): the milliseconds alone choose the end of its time an event goes
/// to. None goes behind the events due with it (`AddEventNow` 0x0064A630) whatever the days, so two queued a whole day on
/// come out in the order queued; a negative count is due in the past and, not none, goes in front (`AddEventLater`
/// 0x0064A740), before an event due now. A count of a day's milliseconds or more queues nothing (0x0064AD32).
#[test]
fn add_event_delta_time_0x0064ace0_chooses_the_end_by_the_milliseconds_alone() {
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, [0.0; 3]);
    assert!(w.add_event_delta_time(me, 1, 0, EventData::new(1), None));
    assert!(w.add_event_delta_time(me, 1, 0, EventData::new(2), None));
    assert!(w.add_event_delta_time(me, 0, 0, EventData::new(3), None));
    assert!(w.add_event_delta_time(me, 0, -100, EventData::new(4), None));
    assert!(!w.add_event_delta_time(me, 0, (DAY_SECONDS * 1000.0) as i32, EventData::new(5), None));
    assert_eq!(queued_kinds(&w), [4, 3, 1, 2]);
}

/// `DELAYEVENT` (0x00657F30) passes `SecondsToDays` (0x00A35D80) and `SecondsToDayMilliseconds` (0x00A35CF0) of its seconds:
/// exactly one day's seconds is one day and no milliseconds (both let an equal count into their loops, 0x00A35D1A and
/// 0x00A35D95), queued a day on; two days are two days and none, queued behind an event due then (0x0064AD56).
#[test]
fn delay_event_0x00657f30_splits_its_seconds_as_the_timer_does() {
    let delay = |w: &mut World, me: u32, kind: i32, seconds: f32| {
        let ops = vec![
            Op::Const(text("")),
            Op::Const(I(kind)),
            Op::Action {
                command: EVENT_COMMAND,
                args: 1,
            },
            Op::Const(O(me)),
            Op::Const(Value::Float(seconds)),
            Op::Action {
                command: DELAY_EVENT,
                args: 4,
            },
        ];
        run(w, &mut Table::default(), me, ops);
    };
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, [0.0; 3]);
    let now = w.now;
    delay(&mut w, me, 1, DAY_SECONDS);
    let due: Vec<f64> = w.pending_events().iter().map(|(_, q)| q.at - now).collect();
    assert_eq!(
        due,
        [f64::from(DAY_SECONDS)],
        "one day's seconds queue the event a day on"
    );
    w.add_event_delta_time(me, 2, 0, EventData::new(2), None);
    delay(&mut w, me, 3, 2.0 * DAY_SECONDS);
    assert_eq!(queued_kinds(&w), [1, 2, 3]);
}

/// `SignalEvent` with bProcessImmediate goes through `AIMaster::DeliverNow` (0x0064AD80), which processes the event before
/// it returns (0x0064ADD0): the target's script has run when the calling script goes on, and nothing waits on the queue.
/// Without it the event waits for the next drain (AddEventDeltaTime(0, 0), 0x00657EDE). (The record's allocation, 0x0064ADBC, has
/// no failure to take in Rust.)
#[test]
fn deliver_now_0x0064ad80_runs_a_signalled_event_inside_the_call() {
    for immediate in [1, 0] {
        let (mut w, area) = world();
        let caller = creature(&mut w, area, 0, [0.0; 3]);
        let target = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
        w.get_mut(target).unwrap().script = "t".into();
        let mut scripts = Table::default().with("t", set_int(target, "heard", 1));
        let ops = vec![
            Op::Const(I(immediate)),
            Op::Const(I(1001)),
            Op::Action {
                command: EVENT_COMMAND,
                args: 1,
            },
            Op::Const(O(target)),
            Op::Action {
                command: SIGNAL_EVENT,
                args: 3,
            },
        ];
        run(&mut w, &mut scripts, caller, ops);
        assert_eq!(local(&w, target, "heard"), immediate, "bProcessImmediate {immediate}");
        assert_eq!(queued_kinds(&w).len(), 1 - immediate as usize);
    }
}

/// `DeliverEventScript` asks the object's LISTENER gate before each listener (0x00698724) and reads the list again at each
/// pass (0x0069880E): a listener whose script switches EVENT_TYPE_LISTENER off on the object stops the listeners after it.
/// A listener that is no object is passed over (0x00698712). The listeners are told only once the object's own script has
/// run (0x0069863C the type on, 0x00698661 a script, 0x0069867B its target set to the object, 0x006986C1 and 0x006986D0 its
/// listener record, 0x006986E3 one there), each through a new event (0x0069873E), an object's as its own event (0x00698778).
/// The event is the caller's own value, so the null-pointer tests (0x00698621, 0x00698640, 0x00698818) have no case in Rust.
#[test]
fn deliver_event_script_0x006985f0_asks_the_listener_gate_before_each_listener() {
    let (mut w, area) = world();
    let source = creature(&mut w, area, 0, [0.0; 3]);
    let first = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    let second = creature(&mut w, area, 0, [2.0, 0.0, 0.0]);
    w.get_mut(source).unwrap().script = "s".into();
    w.get_mut(first).unwrap().script = "a".into();
    w.get_mut(second).unwrap().script = "b".into();
    let mut a = set_int(first, "heard", 1);
    a.extend(switch_off(source, 21));
    let mut scripts = Table::default()
        .with("s", set_int(source, "ran", 1))
        .with("a", a)
        .with("b", set_int(second, "heard", 1));
    w.listen(source, 9999, 1001);
    w.listen(source, first, 1001);
    w.listen(source, second, 1001);
    let mut e = EventData::new(1001);
    e.target = source;
    let at = w.now;
    w.queue_to(
        source,
        paragon_core::Queued {
            at,
            event: e,
            script: None,
        },
    );
    dispatch(&mut w, &mut scripts, None);
    assert_eq!(local(&w, source, "ran"), 1);
    assert_eq!(local(&w, first, "heard"), 1);
    assert_eq!(
        local(&w, second, "heard"),
        0,
        "the gate was switched off by the listener before it"
    );
}

/// A listener that is an area or the module is told through its own script with no gate and no target (0x006987A6 an area:
/// `RunAreaEventScript` 0x0067D6D0; 0x006987D1 the module: `RunEventScripts` 0x005FEB00), as an object's own delivery would
/// not: the area hears it with EVENT_TYPE_LISTENER switched off on it, and its event's target stays OBJECT_INVALID; an object
/// listener's event names it as the target (its own delivery, 0x0069867B). The event leaves the object's own script
/// whatever the listeners do (0x00698818).
#[test]
fn deliver_event_script_0x006985f0_tells_an_area_through_its_own_script() {
    let (mut w, area) = world();
    let source = creature(&mut w, area, 0, [0.0; 3]);
    let watcher = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    let keeper = creature(&mut w, area, 0, [2.0, 0.0, 0.0]);
    w.get_mut(source).unwrap().script = "s".into();
    w.get_mut(area).unwrap().script = "ar".into();
    w.get_mut(watcher).unwrap().script = "w".into();
    w.get_mut(area).unwrap().disabled_events.insert(21);
    let mut scripts = Table::default()
        .with("s", Vec::new())
        .with("ar", keep_target(keeper, "area_target"))
        .with("w", keep_target(keeper, "watcher_target"));
    w.listen(source, area, 1001);
    w.listen(source, watcher, 1001);
    let mut e = EventData::new(1001);
    e.target = source;
    let at = w.now;
    w.queue_to(
        source,
        paragon_core::Queued {
            at,
            event: e,
            script: None,
        },
    );
    dispatch(&mut w, &mut scripts, None);
    let kept = &w.get(keeper).unwrap().locals.objects;
    assert_eq!(kept.get("area_target"), Some(&paragon_core::OBJECT_INVALID));
    assert_eq!(kept.get("watcher_target"), Some(&watcher));
    assert_eq!(w.get(area).unwrap().kind, ObjectType::Area);
}

/// `CCArea::RemoveObject` 0x0068B050: the controlled creature leaving sends EXIT to the area, unless it is dead
/// (0x0068B0DC jumps over it when `IsDead` answers nonzero).
#[test]
fn remove_object_0x0068b050_sends_no_exit_for_a_dead_controlled_creature() {
    let (mut w, area) = world();
    w.get_mut(area).unwrap().script = "rec".into();
    let hero = w.hero();
    let mut scripts = Table::default().with("rec", Vec::new());
    let alive = paragon_core::controlled_exits_area(&mut w, &mut scripts, None);
    assert_eq!(
        alive.ran.len(),
        1,
        "a living controlled creature's leaving runs the area's EXIT"
    );
    common::set_health(&mut w, hero, 0.0);
    let dead = paragon_core::controlled_exits_area(&mut w, &mut scripts, None);
    assert!(dead.ran.is_empty(), "a dead one sends none");
}

/// `GetCurrentEvent` (0x00658210) answers the event on the object running the script (the object by command +8, its slot
/// +0x2A8, set around its delivery by `DeliverEventScript` 0x00698669 and put back at 0x00698828), not the latest event
/// anywhere: a script `ExecuteScript` runs on the object handling an event sees that event, one run on another object that has
/// none sees the null event.
#[test]
fn get_current_event_0x00658210_reads_the_running_objects_own_event() {
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, [0.0; 3]);
    let other = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    w.get_mut(me).unwrap().script = "handler".into();
    // IsEventValid(GetCurrentEvent()) kept on `me` as `name`.
    let keep_valid = |name: &str| {
        vec![
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: IS_EVENT_VALID,
                args: 1,
            },
            Op::Const(text(name)),
            Op::Const(O(me)),
            Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
        ]
    };
    // ExecuteScript(script, target) (8): the target is pushed first, the name on top.
    let execute = |script: &str, target: u32| {
        vec![
            Op::Const(O(target)),
            Op::Const(text(script)),
            Op::Action {
                command: DEPRECATED_EXECUTE_SCRIPT,
                args: 2,
            },
        ]
    };
    let mut handler = execute("on_me", me);
    handler.extend(execute("on_other", other));
    let mut scripts = Table::default()
        .with("handler", handler)
        .with("on_me", keep_valid("own"))
        .with("on_other", keep_valid("other"));
    let ops = vec![
        Op::Const(I(1)),
        Op::Const(I(1001)),
        Op::Action {
            command: EVENT_COMMAND,
            args: 1,
        },
        Op::Const(O(me)),
        Op::Action {
            command: SIGNAL_EVENT,
            args: 3,
        },
    ];
    run(&mut w, &mut scripts, other, ops);
    assert_eq!(local(&w, me, "own"), 1, "the object handling the event reads it");
    assert_eq!(local(&w, me, "other"), 0, "an object with none reads the null event");
    assert!(
        w.get(me).unwrap().current_event.is_none(),
        "the slot is put back after the delivery"
    );
}

/// `ForScript_SetTacticPresetID` (0x007ADB40, from `SETTACTICPRESETID` 0x006516FC) delivers the LOAD_TACTICS_PRESET event
/// through `AIMaster::DeliverNow` (call 0x007ADC8F) and `DeliverEventScript`, which names the creature the event's target
/// (0x00698685): the creature's script reads GetEventTarget() as itself.
#[test]
fn set_tactic_preset_id_0x006516b0_load_event_names_the_creature_its_target() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    paragon_core::restore_follower_state(&mut w, c, 1);
    w.get_mut(c).unwrap().script = "t".into();
    let mut scripts = Table::default().with("t", keep_target(c, "target"));
    let ops = vec![
        Op::Const(I(7)),
        Op::Const(O(c)),
        Op::Action {
            command: ADD_TACTIC_PRESET_ID,
            args: 2,
        },
        Op::Const(I(7)),
        Op::Const(O(c)),
        Op::Action {
            command: SET_TACTIC_PRESET_ID,
            args: 2,
        },
    ];
    run(&mut w, &mut scripts, c, ops);
    assert_eq!(w.get(c).unwrap().locals.objects.get("target"), Some(&c));
}

/// `ArmyControl::UpdateCooldowns` (0x006FC7B0): a cooldown that reaches 0 delivers its event through `AIMaster::DeliverNow`
/// (0x006FCA11), so the target's script has run when the call returns and nothing waits on the queue; the event is sent
/// where the new cooldown is exactly 0 (FLDZ; FCOMP at 0x006FC941), not before.
#[test]
fn update_cooldowns_0x006fc7b0_delivers_the_ended_cooldown_at_once() {
    let (mut w, area) = world();
    let hero = creature(&mut w, area, 0, [0.0; 3]);
    let target = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    w.party_state.selection = vec![hero];
    w.get_mut(target).unwrap().script = "t".into();
    w.plot_actions.load_table([(1, 1)]);
    w.plot_actions.set_plot_action_cooldown(1, 2.0, 1001, hero, target, "");
    let mut scripts = Table::default().with("t", set_int(target, "heard", 1));
    let mut f = Functions::new(&mut w);
    f.scripts = Some(&mut scripts);
    f.update_army_cooldowns(1.0);
    assert_eq!(local(f.world, target, "heard"), 0, "time is left");
    f.update_army_cooldowns(5.0);
    assert_eq!(local(f.world, target, "heard"), 1, "delivered inside the call");
    assert!(queued_kinds(&w).is_empty(), "nothing waits on the queue");
}

/// `ArmyControl::HandleMessage_UsePlotActionMessage` 0x006FC480: the event (type 0x44) is made by the controlled creature (the
/// attribute at creature+4, 0x006FC535), carries the action's id as int 0 and leaves its target (+0x28) invalid.
#[test]
fn use_plot_action_message_0x006fc480_is_made_by_the_controlled_creature_with_no_target() {
    let (w, _) = world();
    let hero = w.hero();
    let e = paragon_core::use_plot_action_event(hero, 9);
    assert_eq!(e.kind, 0x44);
    assert_eq!(e.creator, hero, "0x006FC535");
    assert_eq!(e.target, paragon_core::OBJECT_INVALID);
    assert_eq!(e.ints, [9]);
}
