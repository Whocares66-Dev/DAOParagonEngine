//! The scripting page's requirements of the receiver: the object, area or module an event reaches, which script it runs
//! and with which event current (`AIMaster::ProcessEvent` 0x0064A8C0, `CCObject::EventHandler` 0x00698A50,
//! `RunEventScript` 0x00698960, `DeliverEventScript` 0x006985F0, `CCArea::RunEventScript` 0x0067BFB0, `CCModule`
//! 0x005FEB00), an event delivered now (`AIMaster::DeliverNow` 0x0064AD80) and one handed on (`HandleEvent` 0x006586D0,
//! `HandleEvent_String` 0x006588E0), and the script an object runs (`SetEventScript` 0x00658AA0): the page's properties
//! 8 and 9.

use super::*;
use crate::scripting::commands::names::{
    ADD_TACTIC_PRESET_ID, DELAY_EVENT, DEPRECATED_EXECUTE_SCRIPT, EVENT, GET_CURRENT_EVENT, GET_EVENT_INTEGER,
    GET_EVENT_TARGET, HANDLE_EVENT, HANDLE_EVENT_STRING, INT_TO_STRING, IS_EVENT_VALID, PRINT_OBJECT, PRINT_STRING,
    SET_EVENT_SCRIPT, SET_LOCAL_INT, SET_TACTIC_PRESET_ID, SIGNAL_EVENT,
};
use crate::scripting::events::{LISTENER, event_script, run_event_now};
use crate::world::state::ai_master::NAMED_SCRIPT_EVENT;

/// engineevents.gda's number among the rules tables (m2da_base 114): a script by event type.
const ENGINE_EVENTS: i32 = 114;

/// engineevents.gda with `script` as its Script for event type `kind`.
fn engine_events(kind: i32, script: &str) -> TableRows {
    TableRows::default().text(ENGINE_EVENTS, "Script", kind, script)
}

/// A script that prints the current event's target (PrintObject's line, the id in hex).
fn target_printer() -> Vec<Op> {
    vec![
        i(0),
        action(GET_CURRENT_EVENT, 0),
        action(GET_EVENT_TARGET, 1),
        action(PRINT_OBJECT, 2),
        Op::Retn,
    ]
}

/// An id's line as PrintObject prints it.
fn hex(id: u32) -> String {
    format!("{id:x}")
}

/// A reporter's first line for an event of `kind` (its type before its name).
fn reported(kind: i32, name: &str) -> String {
    format!("{kind}{name}")
}

/// When a queued event falls due, the receiver shall run the script of the object it was queued to, whatever its
/// creator and target, and run nothing for a map, a pin or an id of nothing. [ProcessEvent 0x0064A8C0: the addressee
/// +0x10 at 0x0064A8E4, 0x0064A90C, slot 0x18 at 0x0064A926, 0x0064A950, type 4 at 0x0064A95F, 0x0064A97B, type 3 at
/// 0x0064A98A, 0x0064A9A6, freed at 0x0064A9B5]
#[test]
fn a_due_event_reaches_the_object_it_was_queued_to() {
    #[derive(Clone, Copy)]
    enum To {
        Creature,
        Placeable,
        Area,
        Module,
        Map,
        Pin,
        Destroyed,
    }
    struct Row {
        case: &'static str,
        to: To,
        runs: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a creature", to: To::Creature, runs: true },
        Row { case: "a placeable", to: To::Placeable, runs: true },
        Row { case: "an area", to: To::Area, runs: true },
        Row { case: "the module", to: To::Module, runs: true },
        Row { case: "a world map", to: To::Map, runs: false },
        Row { case: "a pin", to: To::Pin, runs: false },
        Row { case: "an object destroyed since", to: To::Destroyed, runs: false },
    ];
    for Row { case, to, runs } in rows {
        let mut w = world();
        let a = area(&mut w);
        let creator = object_in(&mut w, a, ObjectType::Creature, "maker", "rec");
        let named = object_in(&mut w, a, ObjectType::Creature, "named", "rec");
        let receiver = match to {
            To::Creature | To::Destroyed => object_in(&mut w, a, ObjectType::Creature, "c", "rec"),
            To::Placeable => object_in(&mut w, a, ObjectType::Placeable, "p", "rec"),
            To::Area => a,
            To::Module => w.module(),
            To::Map => object_in(&mut w, a, ObjectType::Map, "m", "rec"),
            To::Pin => object_in(&mut w, a, ObjectType::MapPatch, "pin", "rec"),
        };
        w.script_state_mut(receiver).unwrap().script = "rec".into();
        queue(&mut w, receiver, 0, event(SCRIPTS_OWN, creator, named));
        if matches!(to, To::Destroyed) {
            w.destroy(receiver);
        }
        let done = drain(&mut w, &mut reporters(&["rec"]));
        let want: Vec<(&str, u32, i32)> = if runs {
            vec![("rec", receiver, SCRIPTS_OWN)]
        } else {
            vec![]
        };
        assert_eq!(ran(&done), want, "{case}");
        assert!(queued(&w).is_empty(), "{case}: the event is spent");
    }
}

/// If a creature is unloaded when its event falls due, then the AI master shall drop the event and run nothing; an
/// event due after the creature is rebuilt under its id shall reach it. [ProcessEvent 0x0064A8C0: `GetGameObjectById`
/// 0x005D5840 gives 0, the `JZ` at 0x0064A9B5; the area swap leaves the queue alone]
#[test]
fn an_event_for_an_unloaded_creature_reaches_the_rebuilt_one_unless_due_while_absent() {
    let mut w = world();
    let a = w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
    let c = object_in(&mut w, a, ObjectType::Creature, "c", "rec");
    let mut book = reporters(&["rec"]);
    // One falls due at 5 s, while the creature is away; one at 20 s, after it is back.
    for at in [5.0, 20.0].map(|s| crate::test_support::ms_at(&w, s)) {
        w.queue(Queued {
            at,
            event: event(100, OBJECT_INVALID, c),
            script: None,
        });
    }
    w.unload(&[c, a]);
    assert_eq!(queued(&w).len(), 2, "the area swap does not touch the queue");
    w.clock_mut().now = 10.0;
    assert!(drain(&mut w, &mut book).ran.is_empty());
    assert_eq!(
        queued(&w).len(),
        1,
        "the one due while absent is dropped, the later kept"
    );
    let a = w.add_as(Some(a), ObjectType::Area, "a", "a", 0, Vec3::ZERO);
    let again = w.add_as(Some(c), ObjectType::Creature, "c", "c", a, Vec3::ZERO);
    assert_eq!(again, c);
    w.script_state_mut(again).unwrap().script = "rec".into();
    w.clock_mut().now = 25.0;
    assert_eq!(
        ran(&drain(&mut w, &mut book)),
        [("rec", c, 100)],
        "the later event reaches the rebuilt creature"
    );
}

/// When a script event reaches an object, the receiver shall run engineevents.gda's Script for its type where one is
/// named, else the event's own script, else the object's. [RunEventScript 0x00698960: `g_rules` 0x006989B8, `FindTable
/// (0x72)` 0x006989BF..0x006989E6, the event's own +0x2C where +0x40 is not 0 at 0x006989EE, the object's +0x26C at
/// 0x006989F0; DelayEvent 0x00657F30 sets the own script at 0x00658023]
#[test]
fn an_objects_event_runs_the_tables_script_else_its_own_else_the_objects() {
    struct Row {
        case: &'static str,
        /// The table's Script for the event's type, none for no tables.
        table: Option<&'static str>,
        /// The type the table names it for.
        table_type: i32,
        own: Option<&'static str>,
        runs: &'static str,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "the table's first", table: Some("rules"), table_type: 100, own: Some("own"), runs: "rules" },
        Row { case: "another type's row names none", table: Some("rules"), table_type: 101, own: Some("own"), runs: "own" },
        Row { case: "an empty Script: the event's own", table: Some(""), table_type: 100, own: Some("own"), runs: "own" },
        Row { case: "an empty own: the object's", table: Some(""), table_type: 100, own: Some(""), runs: "obj" },
        Row { case: "no own: the object's", table: Some("rules"), table_type: 101, own: None, runs: "obj" },
        Row { case: "no tables: the event's own", table: None, table_type: 100, own: Some("own"), runs: "own" },
        Row { case: "no tables, no own: the object's", table: None, table_type: 100, own: None, runs: "obj" },
    ];
    for Row {
        case,
        table,
        table_type,
        own,
        runs,
    } in rows
    {
        let mut w = world();
        let o = creature(&mut w, "obj");
        let mut book = reporters(&["rules", "own", "obj"]);
        assert!(w.add_event_delta_time(
            o,
            0,
            0,
            event(100, OBJECT_INVALID, OBJECT_INVALID),
            own.map(str::to_owned)
        ));
        let done = match table {
            Some(script) => drain_with(&mut w, &mut book, &engine_events(table_type, script)),
            None => drain(&mut w, &mut book),
        };
        assert_eq!(ran(&done), [(runs, o, 100)], "{case}");
    }
}

#[test]
fn campaign_item_acquired_reaches_add_ins_in_order_on_both_delivery_paths() {
    let mut w = world();
    let module = w.module();
    let creator = area(&mut w);
    w.script_state_mut(module).unwrap().script = "base".into();
    w.module_lists_mut().add_in_scripts = vec!["first".into(), "second".into()];
    let mut book = reporters(&["base", "first", "second"]);
    let mut event = EventData::new(1020);
    event.creator = creator;
    let expected = ["base", "first", "second"]
        .into_iter()
        .flat_map(|name| [format!("1020{name}"), hex(creator)])
        .collect::<Vec<_>>();
    assert_eq!(delivered_now(&mut w, &mut book, module, event.clone()), expected);
    assert!(w.add_event_delta_time(module, 0, 0, event, None));
    assert_eq!(drain_with(&mut w, &mut book, &TableRows::default()).log, expected);
}

/// When an event reaches an area or the module, the receiver shall run its own script alone, whatever the table, the
/// event's own script, a switched-off type or a listener, the event's target left as made. [CCArea::EventHandler
/// 0x0067F180: `RunAreaEventScript` 0x0067D6D0 at 0x0067F1B4, `CCArea::RunEventScript` 0x0067BFB0;
/// CCModule::EventHandler 0x005FF850: `RunEventScripts` 0x005FEB00, `CCModule::RunEventScript` 0x005FE840]
#[test]
fn an_area_or_the_module_runs_its_own_script_alone() {
    /// Fixture: an event type the scripts do not otherwise send.
    const KIND: i32 = 100;
    #[derive(Clone, Copy, Debug)]
    enum Reached {
        Queued,
        Now,
        /// Handed on by a script the receiver runs, HandleEvent naming "own".
        Handed,
    }
    struct Row {
        case: &'static str,
        module: bool,
        reached: Reached,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "an area, queued", module: false, reached: Reached::Queued },
        Row { case: "an area, at once", module: false, reached: Reached::Now },
        Row { case: "an area, handed on", module: false, reached: Reached::Handed },
        Row { case: "the module, queued", module: true, reached: Reached::Queued },
        Row { case: "the module, at once", module: true, reached: Reached::Now },
        Row { case: "the module, handed on", module: true, reached: Reached::Handed },
    ];
    for Row { case, module, reached } in rows {
        let mut w = world();
        let a = area(&mut w);
        let receiver = if module { w.module() } else { a };
        let listener = object_in(&mut w, a, ObjectType::Creature, "l", "heard");
        w.script_state_mut(receiver).unwrap().script = "own".into();
        w.script_state_mut(receiver).unwrap().disabled_events.insert(KIND);
        w.listen(receiver, listener, KIND);
        let mut book = reporters(&["rules", "named", "heard"]).with("own", target_printer());
        let table = engine_events(KIND, "rules");
        let done = match reached {
            Reached::Queued => {
                assert!(w.add_event_delta_time(receiver, 0, 0, EventData::new(KIND), Some("named".to_owned())));
                drain_with(&mut w, &mut book, &table)
            }
            Reached::Now => {
                let mut done = Dispatched::default();
                let tables: &dyn crate::world::game::Data = &table;
                run_event_now(&mut w, &mut book, tables, &mut done, receiver, EventData::new(KIND));
                done
            }
            Reached::Handed => {
                let ops = vec![
                    Op::Const(res("own")),
                    i(KIND),
                    action(EVENT, 1),
                    action(HANDLE_EVENT, 2),
                    Op::Retn,
                ];
                // A handed event is made by its caller, its target OBJECT_INVALID as made; no listener runs.
                assert_eq!(
                    run_with(&mut w, &mut book, receiver, ops).printed,
                    [hex(OBJECT_INVALID)],
                    "{case}"
                );
                continue;
            }
        };
        assert_eq!(ran(&done), [("own", receiver, KIND)], "{case}");
        assert_eq!(done.log, [hex(OBJECT_INVALID)], "{case}: the target not filled in");
    }
}

/// If an object has switched an event's type off, then the receiver shall run no script for that event on it and tell
/// none of its listeners, queued, delivered now or handed on. [IsEventEnabled 0x00698490; DeliverEventScript
/// 0x006985F0: 0x00698633, the `JNZ` at 0x0069863C; RunEventScript 0x00698960 at 0x00698A0E; HandleEvent 0x006586D0 at
/// 0x0065880E]
#[test]
fn an_objects_switched_off_type_runs_nothing() {
    #[derive(Clone, Copy, Debug)]
    enum Reached {
        Queued,
        Now,
        Handed,
    }
    for reached in [Reached::Queued, Reached::Now, Reached::Handed] {
        let mut w = world();
        let a = area(&mut w);
        let c = object_in(&mut w, a, ObjectType::Creature, "c", "obj");
        let listener = object_in(&mut w, a, ObjectType::Creature, "l", "heard");
        w.listen(c, listener, SCRIPTS_OWN);
        w.set_event_enabled(c, SCRIPTS_OWN, false);
        let mut book = reporters(&["obj", "heard"]);
        let printed = match reached {
            Reached::Queued => {
                queue(&mut w, c, 0, event(SCRIPTS_OWN, OBJECT_INVALID, OBJECT_INVALID));
                drain(&mut w, &mut book).log
            }
            Reached::Now => {
                let mut done = Dispatched::default();
                run_event_now(
                    &mut w,
                    &mut book,
                    &crate::game::NO_TABLES,
                    &mut done,
                    c,
                    EventData::new(SCRIPTS_OWN),
                );
                done.log
            }
            Reached::Handed => handed(&mut w, &mut book, c, HANDLE_EVENT, "obj"),
        };
        assert!(
            printed.iter().all(|l| !l.starts_with(&SCRIPTS_OWN.to_string())),
            "{reached:?}: {printed:?}"
        );
        assert!(queued(&w).is_empty(), "{reached:?}");
    }
}

/// While its script runs, the receiver shall hold the event as its current event, a target of OBJECT_INVALID filled
/// with an object receiver, and after it put back the previous one. [DeliverEventScript 0x006985F0: 0x00698669, the
/// target at 0x0069867B, put back at 0x00698828; CCArea::RunEventScript 0x0067BFB0 sets none;
/// ForScript_SetTacticPresetID 0x007ADB40 through DeliverNow at 0x007ADC8F]
#[test]
fn during_its_script_the_event_is_current_with_the_object_its_target() {
    #[derive(Clone, Copy, Debug)]
    enum Reached {
        /// Queued to the creature, its target unset.
        Queued,
        /// Queued to the creature, its target another object.
        QueuedTargeted,
        /// HandleEvent by the creature, by the area.
        Handed,
        HandedByArea,
        /// HandleEvent_String by the creature, by the area.
        HandedString,
        HandedStringByArea,
    }
    struct Row {
        case: &'static str,
        reached: Reached,
        /// Who the target printed is: the creature, the other object, none.
        target: Option<bool>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "queued: filled with the creature", reached: Reached::Queued, target: Some(true) },
        Row { case: "queued with a target: kept", reached: Reached::QueuedTargeted, target: Some(false) },
        Row { case: "handed on by the creature", reached: Reached::Handed, target: Some(true) },
        Row { case: "handed on by the area: left unset", reached: Reached::HandedByArea, target: None },
        Row { case: "handed on as a string by the creature", reached: Reached::HandedString, target: Some(true) },
        Row { case: "handed on as a string by the area: left unset", reached: Reached::HandedStringByArea, target: None },
    ];
    for Row { case, reached, target } in rows {
        let mut w = world();
        let a = area(&mut w);
        let c = object_in(&mut w, a, ObjectType::Creature, "c", "t_core");
        let other = object_in(&mut w, a, ObjectType::Creature, "o", "");
        let mut book = Book::default().with("t_core", target_printer());
        let printed = match reached {
            Reached::Queued => {
                queue(&mut w, c, 0, event(SCRIPTS_OWN, OBJECT_INVALID, OBJECT_INVALID));
                drain(&mut w, &mut book).log
            }
            Reached::QueuedTargeted => {
                queue(&mut w, c, 0, event(SCRIPTS_OWN, OBJECT_INVALID, other));
                drain(&mut w, &mut book).log
            }
            Reached::Handed => handed(&mut w, &mut book, c, HANDLE_EVENT, "t_core"),
            Reached::HandedByArea => handed(&mut w, &mut book, a, HANDLE_EVENT, "t_core"),
            Reached::HandedString => handed(&mut w, &mut book, c, HANDLE_EVENT_STRING, "t_core"),
            Reached::HandedStringByArea => handed(&mut w, &mut book, a, HANDLE_EVENT_STRING, "t_core"),
        };
        let want = match target {
            Some(true) => hex(c),
            Some(false) => hex(other),
            None => hex(OBJECT_INVALID),
        };
        assert_eq!(printed.first(), Some(&want), "{case}: {printed:?}");
        assert!(current_event(&w, c).is_none(), "{case}: put back after");
    }
    // The tactics preset's load event, delivered now to the creature, names it its target.
    let mut w = world();
    let c = creature(&mut w, "t");
    crate::game::party::membership::set_follower_state(&mut w, c, 1);
    let mut book = Book::default().with("t", target_printer());
    let ops = [
        calling(ADD_TACTIC_PRESET_ID, 2, &[O(c), I(7)]),
        calling(SET_TACTIC_PRESET_ID, 2, &[O(c), I(7)]),
    ]
    .concat();
    let printed = run_with(&mut w, &mut book, c, [ops, vec![Op::Retn]].concat()).printed;
    assert_eq!(printed, [hex(c)]);
}

/// While an object handles an event, the receiver shall answer GetCurrentEvent with that event for a script run on it,
/// and with the null event for one run on an object handling none. [GetCurrentEvent 0x00658210: the running object's
/// +0x2A8; DeliverEventScript 0x006985F0 sets it at 0x00698669 and puts it back at 0x00698828]
#[test]
fn the_current_event_is_the_running_objects_own() {
    let mut w = world();
    let a = area(&mut w);
    let me = object_in(&mut w, a, ObjectType::Creature, "me", "handler");
    let other = object_in(&mut w, a, ObjectType::Creature, "other", "");
    crate::test_support::declare_ints(&mut w, me, &["own", "other"]);
    // IsEventValid(GetCurrentEvent()) kept on `me` as `name`.
    let keep_valid = |name: &str| {
        let mut ops = vec![
            action(GET_CURRENT_EVENT, 0),
            action(IS_EVENT_VALID, 1),
            s(name),
            Op::Const(O(me)),
        ];
        ops.extend([action(SET_LOCAL_INT, 3), Op::Retn]);
        ops
    };
    let execute = |script: &str, target: u32| calling(DEPRECATED_EXECUTE_SCRIPT, 2, &[st(script), O(target)]);
    let handler = [execute("on_me", me), execute("on_other", other), vec![Op::Retn]].concat();
    let mut book = Book::default()
        .with("handler", handler)
        .with("on_me", keep_valid("own"))
        .with("on_other", keep_valid("other"));
    let ops = [calling(EVENT, 1, &[I(SCRIPTS_OWN)]), vec![Op::Const(O(me))]].concat();
    let signal = [vec![i(1)], ops, vec![action(SIGNAL_EVENT, 3), Op::Retn]].concat();
    assert!(run_with(&mut w, &mut book, other, signal).ok());
    assert_eq!(
        local_int(&w, me, "own"),
        Some(1),
        "the object handling the event reads it"
    );
    assert_eq!(
        local_int(&w, me, "other"),
        Some(0),
        "an object with none reads the null event"
    );
    assert!(
        current_event(&w, me).is_none(),
        "the slot is put back after the delivery"
    );
}

/// `AIMaster::DeliverNow` as Paragon makes it, through the script functions' `run_event_script`: what the receiver's
/// scripts printed.
fn delivered_now(w: &mut World, book: &mut Book, to: u32, e: EventData) -> Vec<String> {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.scripts = Some(book);
    f.run_event_script(to, e);
    f.game.take_printed()
}

#[test]
fn kal_hirol_ambient_fights_own_their_apparitions_activation() {
    use crate::scripting::commands::names::SET_OBJECT_ACTIVE;
    use crate::scripting::event_types::region::ENTER;
    let scene = "ltl300tr_ap0_ambient_fight";
    let ghost = "ltl300cr_apparition_core";
    for (owner, actor, forward, expected) in [
        (scene, ghost, true, false),
        (scene, ghost, false, true),
        ("other_trigger", ghost, true, true),
        (scene, "creature_core", true, true),
    ] {
        let mut w = world();
        let a = area(&mut w);
        let trigger = object_in(&mut w, a, ObjectType::Trigger, "scene", owner);
        let target = object_in(&mut w, a, ObjectType::Creature, "actor", actor);
        w.activity_mut(target).unwrap().active = false;
        let wake = vec![
            i(1),
            Op::Const(Value::Object(target)),
            action(SET_OBJECT_ACTIVE, 2),
            i(0),
            s("finished"),
            action(PRINT_STRING, 2),
            Op::Retn,
        ];
        let mut book = if forward {
            let delegate = vec![
                r("trigger_core.ncs"),
                action(GET_CURRENT_EVENT, 0),
                action(HANDLE_EVENT, 2),
                Op::Retn,
            ];
            Book::default().with(owner, delegate).with("trigger_core", wake)
        } else {
            Book::default().with(owner, wake)
        };
        assert_eq!(
            delivered_now(&mut w, &mut book, trigger, EventData::new(ENTER)),
            ["finished"]
        );
        assert_eq!(
            w.activity(target).unwrap().is_active(),
            expected,
            "{owner} {actor} {forward}"
        );
    }
}

/// When the engine or a script delivers an event now, the receiver shall run its script before the call returns, held,
/// paused or not, ahead of any event queued, queuing nothing; for no object or the party, nothing.
/// [AIMaster::DeliverNow 0x0064AD80: 0x0064ADD0, ProcessEvent 0x0064A8C0 at 0x0064AE06; the creator +0xC at 0x0064ADDF,
/// the type +0x14 at 0x0064ADED, the data +0x18 at 0x0064ADF4; ProcessEvent 0x0064A915, 0x0064A91D, 0x0064A95F,
/// 0x0064A98A, 0x0064A9BF]
#[test]
fn an_event_delivered_now_runs_before_the_call_returns() {
    #[derive(Clone, Copy, Debug)]
    enum To {
        Creature,
        Area,
        Module,
        Party,
        Destroyed,
    }
    struct Row {
        case: &'static str,
        to: To,
        held: bool,
        runs: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a creature", to: To::Creature, held: false, runs: true },
        Row { case: "a creature, the world held", to: To::Creature, held: true, runs: true },
        Row { case: "an area", to: To::Area, held: false, runs: true },
        Row { case: "the module", to: To::Module, held: false, runs: true },
        Row { case: "the party", to: To::Party, held: false, runs: false },
        Row { case: "an object destroyed", to: To::Destroyed, held: false, runs: false },
    ];
    for Row { case, to, held, runs } in rows {
        let mut w = world();
        let a = area(&mut w);
        let maker = object_in(&mut w, a, ObjectType::Creature, "m", "");
        let other = object_in(&mut w, a, ObjectType::Creature, "o", "rec");
        let receiver = match to {
            To::Creature | To::Destroyed => object_in(&mut w, a, ObjectType::Creature, "c", "rec"),
            To::Area => a,
            To::Module => w.module(),
            To::Party => w.party(),
        };
        w.script_state_mut(receiver).unwrap().script = "rec".into();
        if matches!(to, To::Destroyed) {
            w.destroy(receiver);
        }
        w.set_held(held);
        let mut book = reporters(&["rec"]);
        let printed = delivered_now(&mut w, &mut book, receiver, event(SCRIPTS_OWN, maker, OBJECT_INVALID));
        let want = if runs {
            vec![reported(SCRIPTS_OWN, "rec"), hex(maker)]
        } else {
            vec![]
        };
        assert_eq!(printed, want, "{case}: only the receiver's, inside the call");
        assert!(queued(&w).is_empty(), "{case}: nothing queued");
        assert!(!printed.contains(&hex(other)), "{case}");
    }
    // Ahead of an event already queued for now, which waits for the drain; the event's data reaches the script.
    let mut w = world();
    let c = creature(&mut w, "d_core");
    let int_printer = vec![i(0), i(0), action(GET_CURRENT_EVENT, 0), action(GET_EVENT_INTEGER, 2)];
    let int_printer = [
        int_printer,
        vec![action(INT_TO_STRING, 1), action(PRINT_STRING, 2), Op::Retn],
    ]
    .concat();
    let mut book = Book::default().with("d_core", int_printer);
    let mut queued_event = event(SCRIPTS_OTHER, OBJECT_INVALID, OBJECT_INVALID);
    queued_event.data.set_ints(vec![7]);
    queue(&mut w, c, 0, queued_event);
    let mut now = event(SCRIPTS_OWN, OBJECT_INVALID, OBJECT_INVALID);
    now.data.set_ints(vec![42]);
    assert_eq!(delivered_now(&mut w, &mut book, c, now), ["42"]);
    assert_eq!(queued(&w), [(c, SCRIPTS_OTHER)]);
    assert_eq!(drain(&mut w, &mut book).log, ["7"]);
    // Through the installed machine, the game paused.
    let mut w = world();
    let hero = w.hero();
    w.script_state_mut(hero).unwrap().script = "rec".into();
    crate::test_support::install_scripts(&mut w, reporters(&["rec"]), None);
    assert!(w.set_paused(true, false));
    w.take_delivered_now();
    w.deliver_now(hero, EventData::new(SCRIPTS_OWN), None);
    assert_eq!(
        ran(&w.take_delivered_now()),
        [("rec", hero, SCRIPTS_OWN)],
        "inside the call, in the pause"
    );
    assert!(queued(&w).is_empty(), "nothing of it on the queue");
    // An object's run at once, its listener after it.
    let mut w = world();
    let a = area(&mut w);
    let o = object_in(&mut w, a, ObjectType::Creature, "o", "obj");
    let listener = object_in(&mut w, a, ObjectType::Creature, "l", "heard");
    w.listen(o, listener, 100);
    let mut done = Dispatched::default();
    run_event_now(
        &mut w,
        &mut reporters(&["obj", "heard"]),
        &crate::game::NO_TABLES,
        &mut done,
        o,
        EventData::new(100),
    );
    assert_eq!(ran(&done), [("obj", o, 100), ("heard", listener, LISTENER)]);
    assert!(queued(&w).is_empty());
}

/// When an area or the module runs its script for an event, the receiver shall run it with the receiver as
/// OBJECT_SELF and the event current, and after it put back the event the receiver held before. [CCArea::RunEventScript
/// 0x0067BFB0: EBX at 0x0067BFB9, +0x3C4 at 0x0067BFBF, its id at 0x0067BFCE, put back at 0x0067BFF8;
/// CCModule::RunEventScript 0x005FE840: 0x005FE849, +0x390 at 0x005FE84F, its id at 0x005FE85E, put back at 0x005FE886]
#[test]
fn an_area_or_the_module_runs_its_script_as_itself_with_the_event_current() {
    struct Row {
        case: &'static str,
        module: bool,
        /// The type of the event the receiver held before, none for none.
        before: Option<i32>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "an area holding none", module: false, before: None },
        Row { case: "an area holding an outer event", module: false, before: Some(7) },
        Row { case: "the module holding none", module: true, before: None },
        Row { case: "the module holding an outer event", module: true, before: Some(7) },
    ];
    for Row { case, module, before } in rows {
        let mut w = world();
        let a = area(&mut w);
        let receiver = if module { w.module() } else { a };
        if let Some(kind) = before {
            w.script_state_mut(receiver)
                .unwrap()
                .replace_current_event(EventData::new(kind));
        } else {
            w.script_state_mut(receiver).unwrap().current_event = None;
        }
        let me = [vec![i(0), Op::SelfObject, action(PRINT_OBJECT, 2)], reporter("m_self")].concat();
        let mut book = Book::default().with("m_self", me);
        let printed = handed(&mut w, &mut book, receiver, HANDLE_EVENT, "m_self");
        let want = [
            hex(receiver),
            reported(SCRIPTS_OWN, "m_self"),
            hex(receiver),
            "after".into(),
        ];
        assert_eq!(printed, want, "{case}");
        assert_eq!(current_event(&w, receiver).map(|e| e.kind), before, "{case}: put back");
    }
}

/// `HandleEvent(Event(1001), name)` (a resource), or HandleEvent_String with a string, then PrintString("after"), run
/// by `caller`: what it printed, the handed script's lines first.
fn handed(w: &mut World, book: &mut Book, caller: u32, command: u16, name: &str) -> Vec<String> {
    let name = if command == HANDLE_EVENT { res(name) } else { st(name) };
    let mut ops = vec![Op::Const(name), i(SCRIPTS_OWN), action(EVENT, 1), action(command, 2)];
    ops.extend([i(0), s("after"), action(PRINT_STRING, 2), Op::Retn]);
    let ran = run_with(w, book, caller, ops);
    assert!(ran.ok(), "the caller goes on: {:?}", ran.result);
    ran.printed
}

/// When a script hands its event on, the receiver shall run, nested before the caller's next instruction, the named
/// script (HandleEvent's cut at its first dot), or its own for an empty name. [HandleEvent 0x006586D0: `find` at
/// 0x0065878A, `Left` at 0x00658799, the size tests at 0x006587EA, 0x00658828, 0x00658860; HandleEvent_String
/// 0x006588E0: 0x006589AF, 0x006589ED, 0x00658A25; LoadScript 0x00A2DC10 appends `.ncs`]
#[test]
fn a_handed_event_runs_the_named_script_before_the_callers_next_instruction() {
    #[derive(Clone, Copy, Debug)]
    enum By {
        Creature,
        Area,
        Module,
    }
    struct Row {
        case: &'static str,
        by: By,
        command: u16,
        name: &'static str,
        /// The script run, none for a name no source has.
        runs: Option<&'static str>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "cut at the first dot", by: By::Area, command: HANDLE_EVENT, name: "a_core.x.ncs", runs: Some("a_core") },
        Row { case: "a script's file name", by: By::Area, command: HANDLE_EVENT, name: "a_core.ncs", runs: Some("a_core") },
        Row { case: "an extension in capitals", by: By::Area, command: HANDLE_EVENT, name: "a_core.NCS", runs: Some("a_core") },
        Row { case: "empty after the cut: the creature's own", by: By::Creature, command: HANDLE_EVENT, name: ".ncs", runs: Some("c_core") },
        Row { case: "empty after the cut: the area's own", by: By::Area, command: HANDLE_EVENT, name: ".ncs", runs: Some("a_core") },
        Row { case: "empty after the cut: the module's own", by: By::Module, command: HANDLE_EVENT, name: ".ncs", runs: Some("m_core") },
        Row { case: "empty: the creature's own", by: By::Creature, command: HANDLE_EVENT, name: "", runs: Some("c_core") },
        Row { case: "as a string, uncut: no source has a_core.ncs", by: By::Area, command: HANDLE_EVENT_STRING, name: "a_core.ncs", runs: None },
        Row { case: "as a string", by: By::Area, command: HANDLE_EVENT_STRING, name: "a_core", runs: Some("a_core") },
        Row { case: "as a string, the module's", by: By::Module, command: HANDLE_EVENT_STRING, name: "m_core", runs: Some("m_core") },
        Row { case: "an empty string: the creature's own", by: By::Creature, command: HANDLE_EVENT_STRING, name: "", runs: Some("c_core") },
        Row { case: "an empty string: the area's own", by: By::Area, command: HANDLE_EVENT_STRING, name: "", runs: Some("a_core") },
        Row { case: "an empty string: the module's own", by: By::Module, command: HANDLE_EVENT_STRING, name: "", runs: Some("m_core") },
    ];
    for Row {
        case,
        by,
        command,
        name,
        runs,
    } in rows
    {
        let mut w = world();
        let module = w.module();
        let a = area(&mut w);
        let c = object_in(&mut w, a, ObjectType::Creature, "c", "c_core");
        w.script_state_mut(a).unwrap().script = "a_core".into();
        w.script_state_mut(module).unwrap().script = "m_core".into();
        let mut book = reporters(&["c_core", "a_core", "m_core"]);
        let caller = match by {
            By::Creature => c,
            By::Area => a,
            By::Module => module,
        };
        let printed = handed(&mut w, &mut book, caller, command, name);
        let want: Vec<String> = match runs {
            Some(script) => vec![reported(SCRIPTS_OWN, script), hex(caller), "after".into()],
            None => vec!["after".into()],
        };
        let got: Vec<String> = printed.into_iter().filter(|l| !l.starts_with("no script")).collect();
        assert_eq!(got, want, "{case}");
    }
}

/// If the script an event is handed to is missing or fails, then the receiver shall let the caller go on at its next
/// instruction, an object receiver's listeners told after the failed script as after any other. [HandleEvent 0x006586D0
/// answers 0 at 0x006588BF; HandleEvent_String 0x006588E0 at 0x00658A77; RunScript's answer dropped at 0x0067BFDF and
/// 0x006986A0; the listeners at 0x006986B8]
#[test]
fn a_caller_goes_on_after_a_handed_script_misses_or_fails() {
    struct Row {
        case: &'static str,
        command: u16,
        name: &'static str,
        by_area: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "HandleEvent, failing, by a creature", command: HANDLE_EVENT, name: "failing", by_area: false },
        Row { case: "HandleEvent, failing, by an area", command: HANDLE_EVENT, name: "failing", by_area: true },
        Row { case: "HandleEvent_String, failing, by a creature", command: HANDLE_EVENT_STRING, name: "failing", by_area: false },
        Row { case: "HandleEvent_String, failing, by an area", command: HANDLE_EVENT_STRING, name: "failing", by_area: true },
        Row { case: "HandleEvent, missing, by a creature", command: HANDLE_EVENT, name: "zz_missing", by_area: false },
        Row { case: "HandleEvent, missing, by an area", command: HANDLE_EVENT, name: "zz_missing.ncs", by_area: true },
        Row { case: "HandleEvent_String, missing, by an area", command: HANDLE_EVENT_STRING, name: "zz_missing", by_area: true },
    ];
    for Row {
        case,
        command,
        name,
        by_area,
    } in rows
    {
        let mut w = world();
        let a = area(&mut w);
        let c = object_in(&mut w, a, ObjectType::Creature, "c", "");
        let listener = object_in(&mut w, a, ObjectType::Creature, "l", "l_core");
        w.listen(c, listener, SCRIPTS_OWN);
        w.listen(a, listener, SCRIPTS_OWN);
        // A division by zero: the run fails.
        let failing = vec![i(1), i(0), Op::Div(Pair::IntInt), Op::Retn];
        let mut book = reporters(&["l_core"]).with("failing", failing);
        let printed = handed(&mut w, &mut book, if by_area { a } else { c }, command, name);
        assert_eq!(printed.last().map(String::as_str), Some("after"), "{case}");
        let heard = printed.contains(&reported(LISTENER, "l_core"));
        assert_eq!(
            heard, !by_area,
            "{case}: the creature's listener told, the area's not: {printed:?}"
        );
    }
    // The module: a name no source has, and its own script where it has none.
    for name in ["zz_missing", ""] {
        let mut w = world();
        let module = w.module();
        let printed = handed(&mut w, &mut Book::default(), module, HANDLE_EVENT, name);
        assert_eq!(
            printed.last().map(String::as_str),
            Some("after"),
            "the module, {name:?}"
        );
        assert!(
            !printed.iter().any(|l| l.starts_with(&SCRIPTS_OWN.to_string())),
            "the module, {name:?}"
        );
    }
}

/// If an event is handed to the party, a world map, a pin or an id of nothing, then the receiver shall run no script,
/// named or own, and the caller shall go on. [HandleEvent 0x006586D0: the `JZ` at 0x006587CE, the `JNZ` at 0x00658855;
/// HandleEvent_String 0x006588E0: the `JZ` at 0x00658993, the `JNZ` at 0x00658A1A]
#[test]
fn an_event_handed_to_no_receiver_runs_nothing() {
    for command in [HANDLE_EVENT, HANDLE_EVENT_STRING] {
        let mut w = world();
        let a = area(&mut w);
        let party = w.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
        let map = w.add(ObjectType::Map, "m", "m", OBJECT_INVALID, Vec3::ZERO);
        let pin = object_in(&mut w, a, ObjectType::MapPatch, "p", "own_core");
        for o in [party, map] {
            w.script_state_mut(o).unwrap().script = "own_core".into();
        }
        let mut book = reporters(&["x_core", "own_core"]);
        for (who, receiver) in [
            ("the party", party),
            ("a map", map),
            ("a pin", pin),
            ("nothing", 0x7777),
        ] {
            for name in ["x_core", ""] {
                let printed = handed(&mut w, &mut book, receiver, command, name);
                assert_eq!(printed, ["after"], "{command} to {who}, {name:?}");
            }
        }
    }
}

/// When a named-script event (0x1D) falls due on an object, the receiver shall run the script its string 0 names (none
/// for no name), as the current event as queued, past the gate and telling no listener. [CCObject::EventHandler
/// 0x00698A50: `CMP EAX, 0x1d` at 0x00698B2D, the current event at 0x00698B36, `GetString(0)` at 0x00698BDD,
/// `RunScript` 0x00A31E70 at 0x00698BE9, the return at 0x00698BEE; RunScript returns on an empty name at 0x00A31EA8]
#[test]
fn a_named_script_event_runs_the_script_it_names() {
    struct Row {
        case: &'static str,
        name: Option<&'static str>,
        /// Its type switched off on the object.
        switched_off: bool,
        runs: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "the named script, not the object's", name: Some("named"), switched_off: false, runs: true },
        Row { case: "past the gate", name: Some("named"), switched_off: true, runs: true },
        Row { case: "no name: nothing", name: None, switched_off: false, runs: false },
        Row { case: "an empty name: nothing", name: Some(""), switched_off: false, runs: false },
    ];
    for Row {
        case,
        name,
        switched_off,
        runs,
    } in rows
    {
        let mut w = world();
        let a = area(&mut w);
        let c = object_in(&mut w, a, ObjectType::Creature, "c", "own");
        let other = object_in(&mut w, a, ObjectType::Creature, "o", "");
        let listener = object_in(&mut w, a, ObjectType::Creature, "l", "heard");
        w.listen(c, listener, 1066);
        if switched_off {
            w.set_event_enabled(c, 1066, false);
        }
        let mut book = reporters(&["own", "heard"]).with("named", target_printer());
        let mut e = event(1066, OBJECT_INVALID, other);
        e.data.set_strings(name.map(str::to_owned).into_iter().collect());
        e.plain = Some(NAMED_SCRIPT_EVENT);
        w.add_event_now(c, e);
        let done = drain(&mut w, &mut book);
        let want: Vec<(&str, u32, i32)> = if runs { vec![("named", c, 1066)] } else { vec![] };
        assert_eq!(ran(&done), want, "{case}");
        if runs {
            assert_eq!(done.log, [hex(other)], "{case}: the event's own target, not filled in");
        }
        assert!(queued(&w).is_empty(), "{case}: the event is spent");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// An object's script, moved whole from the command chain's places.rs.

/// When a script sets an object's event script, SetEventScript shall immediately store the name cut at its first `.`,
/// for a `CCObject`, an area or the module, and push nothing. [SetEventScript 0x00658AA0: find at 0x00658B55, Left at
/// 0x00658B64, +0x26C at 0x00658BBF, the area's +0x38C at 0x00658BE2, the module's +0x1F8 at 0x00658BFC]
#[test]
fn set_event_script_stores_the_name_cut_at_its_first_dot() {
    struct Row {
        case: &'static str,
        who: Who,
        name: &'static str,
        after: &'static str,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a script's file", who: Who::C, name: "creature_core.ncs", after: "creature_core" },
        Row { case: "cut at the first dot", who: Who::C, name: "a.b.ncs", after: "a" },
        Row { case: "cut at the only dot", who: Who::C, name: "a.b", after: "a" },
        Row { case: "no dot, kept whole", who: Who::C, name: "my_script", after: "my_script" },
        Row { case: "empty clears it", who: Who::C, name: "", after: "" },
        Row { case: "an area", who: Who::Area, name: "area_core.ncs", after: "area_core" },
        Row { case: "the module", who: Who::Module, name: "module_core.ncs", after: "module_core" },
    ];
    for Row { case, who, name, after } in rows {
        let mut p = stage();
        let id = p.id(who);
        p.w.script_state_mut(id).unwrap().script = "before".into();
        assert_eq!(p.cmd(SET_EVENT_SCRIPT, &[O(id), res(name)]), [], "{case}");
        assert_eq!(p.w.script_state(id).unwrap().script, after, "{case}");
    }
}

/// If the object is none of a `CCObject`, an area or the module (the party, a world map, a pin, an id of nothing), then
/// SetEventScript shall immediately change no script and push nothing. [SetEventScript 0x00658AA0: the `JZ` at
/// 0x00658B9A, the `JNZ` at 0x00658BEC]
#[test]
fn set_event_script_of_what_holds_no_script_changes_nothing() {
    for who in [Who::PartyObject, Who::Map, Who::Pin, Who::Missing] {
        let mut p: Stage = stage();
        let id = p.id(who);
        let holders = [p.party_object, p.map, p.pin, p.c];
        for o in holders {
            p.w.script_state_mut(o).unwrap().script = "kept".into();
        }
        assert_eq!(p.cmd(SET_EVENT_SCRIPT, &[O(id), res("other.ncs")]), [], "{who:?}");
        for o in holders {
            assert_eq!(p.w.script_state(o).unwrap().script, "kept", "{who:?}: {o:#x}");
        }
    }
}

/// After SetEventScript, an event queued before it with no script of its own shall run the new script when delivered,
/// the name not checked to exist. [SetEventScript 0x00658AA0; `RunEventScript` 0x00698960 reads +0x26C at the delivery]
#[test]
fn an_event_queued_before_set_event_script_runs_the_new_script() {
    let mut p = stage();
    let c = p.c;
    let ev = kept_event(&mut p.w, event(SCRIPTS_OWN, c, OBJECT_INVALID));
    p.cmd(DELAY_EVENT, &[F(0.0), O(c), ev, st("")]);
    p.cmd(SET_EVENT_SCRIPT, &[O(c), res("no_such_script.ncs")]);
    let queued = p.w.next_given().expect("the event is queued");
    let own = queued.script.as_deref();
    assert_eq!(
        event_script(&p.w, &crate::game::NO_TABLES, c, queued.event.kind, own),
        "no_such_script"
    );
}

#[test]
fn nested_effect_rejection_belongs_to_the_callers_current_application() {
    use crate::game::effects::DURATION_PERMANENT;
    use crate::scripting::commands::names::{EFFECT, ENGINE_APPLY_EFFECT_ON_OBJECT, SET_IS_CURRENT_EFFECT_VALID};

    let mut w = world();
    let area = area(&mut w);
    let a = object_in(&mut w, area, ObjectType::Creature, "a", "apply_b");
    let b = object_in(&mut w, area, ObjectType::Creature, "b", "call_a");
    for holder in [a, b] {
        w.script_state_mut(holder)
            .unwrap()
            .replace_current_event(event(SCRIPTS_OWN, holder, holder));
    }
    let apply = |target, kind| {
        vec![
            Op::SelfObject,
            Op::Const(F(0.0)),
            Op::Const(O(target)),
            i(kind),
            action(EFFECT, 1),
            i(DURATION_PERMANENT),
            action(ENGINE_APPLY_EFFECT_ON_OBJECT, 5),
            Op::Retn,
        ]
    };
    let mut call_a = calling(DEPRECATED_EXECUTE_SCRIPT, 2, &[st("reject_a"), O(a)]);
    call_a.push(Op::Retn);
    let mut book = Book::default()
        .with("apply_b", apply(b, 2002))
        .with("call_a", call_a)
        .with("reject_a", vec![i(0), action(SET_IS_CURRENT_EFFECT_VALID, 1), Op::Retn]);
    let result = run_with(&mut w, &mut book, a, apply(a, 2001));
    assert!(result.ok(), "{result:?}");
    for holder in [a, b] {
        assert_eq!(current_event(&w, holder), Some(event(SCRIPTS_OWN, holder, holder)));
    }
    let effects = [a, b].map(|holder| {
        let e = &w.effects(holder).unwrap().with_invalid()[0];
        (e.kind, e.invalid)
    });
    assert_eq!(effects, [(2001, true), (2002, false)]);
}

#[test]
fn forwarding_a_named_impact_uses_an_ordinary_script_event() {
    forward_impact(false);
}

#[test]
fn forwarding_a_named_impact_honors_the_delay_event_override() {
    forward_impact(true);
}

fn forward_impact(delayed: bool) {
    use crate::game::commands::{Location, script_commands::location_value};
    use crate::scripting::commands::names::SET_INDIVIDUAL_IMPACT_AOE_EVENT;
    use crate::scripting::events::deliver;

    let mut w = world();
    let area = area(&mut w);
    let a = object_in(&mut w, area, ObjectType::Creature, "a", "");
    let b = object_in(&mut w, area, ObjectType::Creature, "b", "receiver");
    let location = location_value(Location {
        area,
        position: Vec3::X,
        ..Location::empty()
    });
    assert!(
        call(
            &mut w,
            a,
            SET_INDIVIDUAL_IMPACT_AOE_EVENT,
            &[O(a), O(b), I(42), location]
        )
        .ok()
    );
    later(&mut w, 200);
    let (to, impact) = w.next_due_to().unwrap();
    assert_eq!((to, impact.event.plain), (a, Some(NAMED_SCRIPT_EVENT)));
    let mut payload = impact.event.clone();
    payload.plain = None;
    let forward = if delayed {
        vec![
            s("override"),
            action(GET_CURRENT_EVENT, 0),
            Op::Const(O(b)),
            Op::Const(F(0.0)),
            action(DELAY_EVENT, 4),
            Op::Retn,
        ]
    } else {
        vec![
            action(GET_CURRENT_EVENT, 0),
            Op::Const(O(b)),
            action(SIGNAL_EVENT, 2),
            Op::Retn,
        ]
    };
    let mut book = Book::default().with("test", forward);
    let mut done = Dispatched::default();
    deliver(&mut w, &mut book, &crate::game::NO_TABLES, &mut done, to, impact);
    assert_eq!(ran(&done), [("test", a, 1066)]);
    let forwarded = w.pending_events()[0].1.event.clone();
    let mut receivers = reporters(&["override", "receiver", "test"]);
    let done = drain(&mut w, &mut receivers);
    let expected = if delayed { "override" } else { "receiver" };
    assert_eq!((forwarded, ran(&done)), (payload, vec![(expected, b, 1066)]));
}

#[test]
fn jump_completion_reports_its_area_to_scripts_and_mods() {
    use crate::game::NO_TABLES;
    use crate::game::carry_out::tests::{Bare, step_with_tables};
    use crate::game::commands::{CLEARED, COMMAND_COMPLETE, Location, SUCCESSFUL, script_commands::location_value};
    use crate::scripting::commands::names::{
        ADD_COMMAND, COMMAND_JUMP_TO_LOCATION, GET_COMMAND_OBJECT, GET_PREVIOUS_COMMAND,
    };
    use crate::scripting::events::end_finished_command;

    let targets = [SUCCESSFUL, CLEARED].map(|status| {
        let mut w = world();
        let area = area(&mut w);
        let c = object_in(&mut w, area, ObjectType::Creature, "jumper", "");
        w.activity_mut(c).unwrap().active = true;
        crate::test_support::set_health(&mut w, c, 10.0);
        let loc = location_value(Location {
            area,
            position: Vec3::X,
            ..Location::empty()
        });
        let jump = one(&call(&mut w, c, COMMAND_JUMP_TO_LOCATION, &[loc])).clone();
        assert_eq!(one(&call(&mut w, c, ADD_COMMAND, &[O(c), jump, I(0), I(0)])), &I(1));
        step_with_tables(&mut w, &mut Bare::default(), c, 0.0, None);
        assert_eq!(w.place(c).unwrap().position, Vec3::X);
        if status == SUCCESSFUL {
            end_finished_command(&mut w, &NO_TABLES, c);
        } else {
            assert!(w.clear_current_command(&NO_TABLES, c, true, false));
        }
        let previous = one(&call(&mut w, c, GET_PREVIOUS_COMMAND, &[O(c)])).clone();
        assert_eq!(one(&call(&mut w, c, GET_COMMAND_OBJECT, &[previous, I(0)])), &O(area));
        let event = std::iter::from_fn(|| w.next_given())
            .find(|q| q.event.kind == COMMAND_COMPLETE)
            .unwrap()
            .event;
        assert_eq!(event.data.ints()[1], status);
        let ended = w.mod_core_events_mut().take_command_ended();
        assert_eq!(ended.len(), 1);
        (area, event.data.objects()[1], ended[0].target)
    });
    for (area, script, plugin) in targets {
        assert_eq!((script, plugin), (area, area));
    }
}
