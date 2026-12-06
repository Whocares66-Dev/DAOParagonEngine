//! An object's local variables as the scripts set and read them (an int, a float, a string, an object and an event, each
//! under its type's own table), as an area's and an instance's VarTable are read into them, and as a save writes them.

use super::*;
use crate::scripting::commands::names::{
    GET_LOCAL_EVENT, GET_LOCAL_FLOAT, GET_LOCAL_INT, SET_LOCAL_EVENT, SET_LOCAL_INT,
};
use crate::world::area::{AREA_VARS_CHANGED, INSTANCE_VARS_CHANGED};
use crate::world::state::script_variables::{Locals, SavedVar};

/// A type of local as the script commands name it: its getter and setter, two values a script sets in turn, what a get
/// answers where the type's table holds nothing under the name, a value as a template or a save's load holds it, and a
/// cell of another type, which the setter's pop refuses.
#[derive(Debug, Clone)]
struct Typed {
    name: &'static str,
    get: u16,
    set: u16,
    values: [Value; 2],
    default: Value,
    held: SavedVar,
    wrong: Value,
}

/// The four types whose getters and setters share one rule: int, float, string and object (the event's has its own).
#[rustfmt::skip]
fn typed() -> [Typed; 4] {
    use crate::scripting::commands::names::{
        GET_LOCAL_OBJECT, GET_LOCAL_STRING, SET_LOCAL_FLOAT, SET_LOCAL_OBJECT, SET_LOCAL_STRING,
    };
    [
        Typed { name: "an int", get: GET_LOCAL_INT, set: SET_LOCAL_INT, values: [I(-7), I(i32::MIN)], default: I(0), held: SavedVar::Int(3), wrong: F(1.0) },
        Typed { name: "a float", get: GET_LOCAL_FLOAT, set: SET_LOCAL_FLOAT, values: [F(-0.25), F(2.5)], default: F(0.0), held: SavedVar::Float(0.5), wrong: I(1) },
        Typed { name: "a string", get: GET_LOCAL_STRING, set: SET_LOCAL_STRING, values: [text(" Hello, Warden "), text("")], default: text(""), held: SavedVar::Text("held".into()), wrong: I(1) },
        Typed { name: "an object, a number no object has", get: GET_LOCAL_OBJECT, set: SET_LOCAL_OBJECT, values: [O(MISSING), O(OBJECT_INVALID)], default: O(OBJECT_INVALID), held: SavedVar::Object(0x42), wrong: I(1) },
    ]
}

/// The cell a script reads of a value as it is held.
fn cell_of(held: &SavedVar) -> Value {
    match held {
        SavedVar::Int(v) => I(*v),
        SavedVar::Float(v) => F(*v),
        SavedVar::Text(v) => text(v),
        SavedVar::Object(v) => O(*v),
        SavedVar::Resource(v) => Value::Resource(Arc::from(v.as_str())),
    }
}

/// The objects that hold no variable table, and ids that name no object: what a get or set of a local finds no table
/// of.
fn no_table(w: &mut World, area: u32) -> Vec<(&'static str, u32)> {
    let mut asked = tableless(w).to_vec();
    asked.extend([
        ("a destroyed object", gone(w, area)),
        ("an id never made", MISSING),
        ("OBJECT_INVALID", OBJECT_INVALID),
    ]);
    asked
}

#[derive(Debug)]
struct Undeclared {
    name: &'static str,
    variable: &'static str,
}

/// If a script sets a local on a name the object's template does not declare under the setter's type, then the variable
/// table shall store nothing, so the getter answers its type's default and a variable of that name of another type
/// stands. [`ScriptVariableTable::FindOrCreateVariable` 0x00703BF0 asked with create 0: SETLOCALINT 0x00656120 at
/// 0x0065624B, SETLOCALFLOAT 0x00656420 at 0x0065654B, SETLOCALSTRING 0x00656750 at 0x0065687A, SETLOCALOBJECT
/// 0x00656A50 at 0x00656B7B, SETLOCALEVENT 0x00657380 at 0x006574AD; the setters' `JZ` 0x00703DC3, 0x00703E03,
/// 0x00703E46, 0x00703E83]
#[test]
fn a_set_on_an_undeclared_variable_stores_nothing() {
    let rows = [
        Undeclared {
            name: "a name no type declares",
            variable: "NEW",
        },
        Undeclared {
            name: "a name declared under another type alone",
            variable: "OTHER",
        },
    ];
    let types = typed();
    for (i, t) in types.iter().enumerate() {
        let other = &types[(i + 1) % types.len()];
        for row in &rows {
            let (mut w, c) = declared_creature();
            declared_local(&mut w, c, "OTHER", other.held.clone());
            let name = text(row.variable);
            call_declared(&mut w, t.set, &[O(c), name.clone(), t.values[0].clone()]);
            let got = call_declared(&mut w, t.get, &[O(c), name.clone()]);
            assert_eq!(got, vec![t.default.clone()], "{}: {}", t.name, row.name);
            let stands = call_declared(&mut w, other.get, &[O(c), text("OTHER")]);
            assert_eq!(
                stands,
                [cell_of(&other.held)],
                "{}: {}: {} stands",
                t.name,
                row.name,
                other.name
            );
        }
    }
    let (mut w, c) = declared_creature();
    declared_local(&mut w, c, "OTHER", SavedVar::Int(3));
    for row in &rows {
        let event = event_holding(&mut w, 7, 1);
        call_declared(&mut w, SET_LOCAL_EVENT, &[O(c), text(row.variable), event]);
        let got = call_declared(&mut w, GET_LOCAL_EVENT, &[O(c), text(row.variable)]);
        let kind = event_held(&got[0]).map(|e| e.kind);
        assert_eq!(kind, Some(0), "an event: {}: the default event", row.name);
    }
    let stands = call_declared(&mut w, GET_LOCAL_INT, &[O(c), text("OTHER")]);
    assert_eq!(stands, [I(3)], "an event: the int stands");
}

/// When a new game's module has loaded the campaign's variables, a script's SetLocalObject of one of its object
/// variables shall be kept, and GetLocalObject shall answer OBJECT_INVALID before it. [`ReadFromListField17000`
/// 0x00704F60 declares singleplayer.cif's kind-4 variables (`case 4`, -1 for a value that is no U32); SETLOCALOBJECT
/// 0x00656A50 then finds the name (create 0, 0x00656B7B)]
#[test]
fn a_campaign_object_variable_is_declared_so_a_set_of_it_is_kept() {
    use crate::scripting::commands::names::{GET_LOCAL_OBJECT, SET_LOCAL_OBJECT};
    use crate::world::campaign::{CampaignVar, declare_module_variables};
    let (mut w, area) = world();
    let leader = creature(&mut w, area, "leader", Vec3::ZERO);
    let campaign = [("PARTY_LEADER_STORE".to_owned(), CampaignVar::Object(OBJECT_INVALID))];
    declare_module_variables(&mut w, &[], &campaign);
    let module = w.module();
    let name = text("PARTY_LEADER_STORE");
    let before = call_declared(&mut w, GET_LOCAL_OBJECT, &[O(module), name.clone()]);
    assert_eq!(before, [O(OBJECT_INVALID)], "declared as OBJECT_INVALID");
    call_declared(&mut w, SET_LOCAL_OBJECT, &[O(module), name.clone(), O(leader)]);
    let after = call_declared(&mut w, GET_LOCAL_OBJECT, &[O(module), name]);
    assert_eq!(after, [O(leader)], "the set is kept");
}

/// When a script gets a local, the variable table shall immediately answer the value held under that name in the
/// getter's type's table, as held, from the object's own table, an area's or the module's. [GETLOCALINT 0x00655FA0,
/// GETLOCALFLOAT 0x00656290, GETLOCALSTRING 0x00656590, GETLOCALOBJECT 0x006568D0: an area's table (type byte 4), the
/// module's (3), else the object's slot 0x18's +0x2E0; `ForScript_GetLocalInt` 0x00702E90, `ForScript_GetLocalFloat`
/// 0x00702EC0, `ForScript_GetLocalString` 0x00702EF0, `ForScript_GetLocalObject` 0x00702FB0 answering the variable's
/// +0xC]
#[test]
fn a_get_answers_the_value_held_under_its_types_name() {
    for t in typed() {
        let (mut w, area) = world();
        let hero = w.hero();
        for (holder, o) in variable_holders(&mut w, area) {
            local_loaded(&mut w, o, "N", t.held.clone());
            let got = call(&mut w, hero, t.get, &[O(o), text("N")]);
            assert_eq!(got, [cell_of(&t.held)], "{} of {holder}", t.name);
        }
    }
}

/// If a script gets a local whose name the getter's type's table does not hold, then the variable table shall
/// immediately answer that type's default, whatever the other types hold under the name. [`FindVariable` 0x00702D50
/// searching the getter's type alone (1, 2, 3, 4); the defaults: 0 at 0x00702E98, FLDZ at 0x00702EC5, `g_emptyString`
/// 0x00C2BE00 at 0x00702F63, OBJECT_INVALID from 0x00B5940C at 0x00702FD3]
#[test]
fn a_get_of_a_name_its_type_does_not_hold_answers_the_types_default() {
    let types = typed();
    for t in &types {
        let (mut w, c) = declared_creature();
        for other in types.iter().filter(|u| u.get != t.get) {
            local_loaded(&mut w, c, "SHARED", other.held.clone());
        }
        for (case, name) in [
            ("a name nothing holds", "NOT_THERE"),
            ("the empty name", ""),
            ("a name the other types hold", "SHARED"),
        ] {
            let got = call(&mut w, c, t.get, &[O(c), text(name)]);
            assert_eq!(got, vec![t.default.clone()], "{}: {case}", t.name);
        }
    }
}

/// If a script gets a local of an id that names no object, or of the party, a world map or a pin, which hold no variable
/// table, then the variable table shall immediately answer the getter's type's default, whatever is held under the name.
/// [GETLOCALINT 0x00655FA0: no object at 0x00656051, no table at 0x00656085; GETLOCALFLOAT 0x00656290: 0x00656341,
/// 0x00656375; GETLOCALSTRING 0x00656590: 0x00656641, 0x00656679, the string made empty at 0x006565D3; GETLOCALOBJECT
/// 0x006568D0: 0x00656981, 0x006569B5, the -1 at 0x006569C6]
#[test]
fn a_get_of_no_table_answers_the_types_default() {
    for t in typed() {
        let (mut w, area) = world();
        let hero = w.hero();
        let asked = no_table(&mut w, area);
        let present: Vec<u32> = asked.iter().map(|&(_, o)| o).filter(|&o| exists(&w, o)).collect();
        for o in present {
            local_loaded(&mut w, o, "N", t.held.clone());
        }
        for (case, o) in asked {
            let got = call(&mut w, hero, t.get, &[O(o), text("N")]);
            assert_eq!(got, vec![t.default.clone()], "{}: {case}", t.name);
        }
    }
}

/// When a script gets a local, the variable table shall immediately leave the one value it answers in place of the
/// object and the name, over what was beneath them, and make no variable of the name. [the getters' two pops and one
/// push: GETLOCALINT 0x00655FA0, GETLOCALFLOAT 0x00656290, GETLOCALSTRING 0x006566E3, GETLOCALOBJECT 0x006569FE,
/// GETLOCALEVENT 0x006571F0; `FindVariable` 0x00702D50 makes nothing]
#[test]
fn a_get_leaves_one_value_and_makes_no_variable() {
    let below = F(1.5);
    for t in typed() {
        let (mut w, c) = declared_creature();
        let (ran, stack) = run_cells(&mut w, c, t.get, &[below.clone(), text("X"), O(c)], 2);
        assert!(ran, "{}", t.name);
        assert_eq!(stack, [below.clone(), t.default.clone()], "{}", t.name);
        call_declared(&mut w, t.set, &[O(c), text("X"), t.values[0].clone()]);
        let got = call(&mut w, c, t.get, &[O(c), text("X")]);
        assert_eq!(
            got,
            vec![t.default.clone()],
            "{}: no variable made for a set to find",
            t.name
        );
    }
    let (mut w, c) = declared_creature();
    let (ran, stack) = run_cells(&mut w, c, GET_LOCAL_EVENT, &[below.clone(), text("X"), O(c)], 2);
    assert!(ran && stack.len() == 2 && stack[0] == below, "an event: {stack:?}");
    assert_eq!(
        event_held(&stack[1]).map(|e| e.kind),
        Some(0),
        "an event: the default event"
    );
    let event = event_holding(&mut w, 7, 1);
    call_declared(&mut w, SET_LOCAL_EVENT, &[O(c), text("X"), event]);
    let got = call(&mut w, c, GET_LOCAL_EVENT, &[O(c), text("X")]);
    assert_eq!(
        event_held(&got[0]).map(|e| e.kind),
        Some(0),
        "an event: no variable made"
    );
}

#[derive(Debug)]
struct Refused {
    name: &'static str,
    command: u16,
    cells: Vec<Value>,
    args: u8,
}

/// If a script's local get or set pops an argument of the wrong type, then the variable table shall immediately fail the
/// script and store nothing, the set's value being popped before its object is looked up. [the pops, -639 at each:
/// GETLOCALINT 0x00656006, 0x00656031; GETLOCALFLOAT 0x006562F6, 0x00656321; GETLOCALSTRING 0x006565E8, 0x00656624;
/// GETLOCALOBJECT 0x0065691C, 0x00656947; SETLOCALINT 0x00656185, 0x006561B0, 0x006561CC; SETLOCALFLOAT 0x00656485,
/// 0x006564B0, 0x006564CC; SETLOCALSTRING 0x006567A8, 0x006567E4, 0x006567F8; SETLOCALOBJECT 0x00656A9B, 0x00656AC6,
/// 0x00656AF5; GETLOCALEVENT 0x00657258, 0x00657283; SETLOCALEVENT 0x006573E5, 0x00657410, 0x0065742E; the lookups after
/// them: 0x006561D9, 0x0065743B]
#[test]
fn a_wrongly_typed_argument_fails_the_script() {
    for t in typed() {
        let (mut w, c) = declared_creature();
        declared_local(&mut w, c, "N", t.held.clone());
        let v = t.values[0].clone();
        #[rustfmt::skip]
        let rows = [
            Refused { name: "the get given no object", command: t.get, cells: vec![text("N"), I(1)], args: 2 },
            Refused { name: "the get given no name", command: t.get, cells: vec![I(1), O(c)], args: 2 },
            Refused { name: "the get an argument short", command: t.get, cells: vec![O(c)], args: 2 },
            Refused { name: "the set given no object", command: t.set, cells: vec![v.clone(), text("N"), I(1)], args: 3 },
            Refused { name: "the set given no name", command: t.set, cells: vec![v.clone(), I(1), O(c)], args: 3 },
            Refused { name: "the set given another type", command: t.set, cells: vec![t.wrong.clone(), text("N"), O(c)], args: 3 },
            Refused { name: "the set given another type, of no object", command: t.set, cells: vec![t.wrong.clone(), text("N"), O(OBJECT_INVALID)], args: 3 },
        ];
        for row in rows {
            let (ran, _) = run_cells(&mut w, c, row.command, &row.cells, row.args);
            assert!(!ran, "{}: {}", t.name, row.name);
        }
        let got = call(&mut w, c, t.get, &[O(c), text("N")]);
        assert_eq!(got, [cell_of(&t.held)], "{}: nothing stored", t.name);
    }
    let (mut w, c) = declared_creature();
    declared_event(&mut w, c, "E");
    let event = event_holding(&mut w, 7, 1);
    #[rustfmt::skip]
    let rows = [
        Refused { name: "the get given no object", command: GET_LOCAL_EVENT, cells: vec![text("E"), I(1)], args: 2 },
        Refused { name: "the get given no name", command: GET_LOCAL_EVENT, cells: vec![I(1), O(c)], args: 2 },
        Refused { name: "the get an argument short", command: GET_LOCAL_EVENT, cells: vec![O(c)], args: 2 },
        Refused { name: "the set given no object", command: SET_LOCAL_EVENT, cells: vec![event.clone(), text("E"), I(1)], args: 3 },
        Refused { name: "the set given no name", command: SET_LOCAL_EVENT, cells: vec![event.clone(), I(1), O(c)], args: 3 },
        Refused { name: "the set given no event", command: SET_LOCAL_EVENT, cells: vec![I(1), text("E"), O(c)], args: 3 },
        Refused { name: "the set given no name, of no object", command: SET_LOCAL_EVENT, cells: vec![event, I(1), O(OBJECT_INVALID)], args: 3 },
        Refused { name: "the set given no event, of no object", command: SET_LOCAL_EVENT, cells: vec![I(1), text("E"), O(OBJECT_INVALID)], args: 3 },
    ];
    for row in rows {
        let (ran, _) = run_cells(&mut w, c, row.command, &row.cells, row.args);
        assert!(!ran, "an event: {}", row.name);
    }
    let got = call(&mut w, c, GET_LOCAL_EVENT, &[O(c), text("E")]);
    assert_eq!(event_held(&got[0]).map(|e| e.kind), Some(0), "an event: nothing stored");
}

/// When a script sets a declared local, the variable table shall immediately hold the value as popped under the name in
/// the setter's type's table, over the one held, a variable of that name of another type standing; an area's and the
/// module's in their own tables. [SETLOCALINT 0x00656120, SETLOCALFLOAT 0x00656420, SETLOCALSTRING 0x00656750,
/// SETLOCALOBJECT 0x00656A50: an area's table (type byte 4), the module's (3), else slot 0x18's +0x2E0;
/// `ForScript_SetLocalInt` 0x00703DB0, `ForScript_SetLocalFloat` 0x00703DF0, `ForScript_SetLocalString` 0x00703E30,
/// `ForScript_SetLocalObject` 0x00703E70 storing at +0xC, the object's id as popped (0x00656B75, 0x00703E8E)]
#[test]
fn a_set_holds_the_value_as_popped_in_its_types_table() {
    let types = typed();
    for t in &types {
        let (mut w, area) = world();
        let hero = w.hero();
        for (holder, o) in variable_holders(&mut w, area) {
            for u in &types {
                declared_local(&mut w, o, "N", u.held.clone());
            }
            for v in &t.values {
                call_declared(&mut w, t.set, &[O(o), text("N"), v.clone()]);
                let got = call(&mut w, hero, t.get, &[O(o), text("N")]);
                assert_eq!(got, vec![v.clone()], "{} on {holder}", t.name);
            }
            for u in types.iter().filter(|u| u.get != t.get) {
                let stands = call(&mut w, hero, u.get, &[O(o), text("N")]);
                assert_eq!(stands, [cell_of(&u.held)], "{} on {holder}: {} stands", t.name, u.name);
            }
        }
    }
}

/// If a script sets a local of an id that names no object, or of the party, a world map or a pin, then the variable table
/// shall immediately write nothing and let the script go on. [SETLOCALINT 0x00656120: 0x006561E2, `JZ` at 0x00656214;
/// SETLOCALFLOAT 0x00656420: 0x006564E2, 0x00656514; SETLOCALSTRING 0x00656750: 0x00656815, 0x00656847; SETLOCALOBJECT
/// 0x00656A50: 0x00656B12, 0x00656B44; SETLOCALEVENT 0x00657380: 0x00657444, 0x00657476]
#[test]
fn a_set_of_no_table_writes_nothing() {
    for t in typed() {
        let (mut w, area) = world();
        let hero = w.hero();
        for (case, o) in no_table(&mut w, area) {
            let (ran, _) = run_cells(&mut w, hero, t.set, &[t.values[0].clone(), text("N"), O(o)], 3);
            assert!(ran, "{}: {case}", t.name);
            if exists(&w, o) {
                assert!(saved_vars(&w, o).is_empty(), "{}: {case}", t.name);
            }
        }
    }
    let (mut w, area) = world();
    let hero = w.hero();
    for (case, o) in no_table(&mut w, area) {
        let event = event_holding(&mut w, 7, 1);
        let (ran, _) = run_cells(&mut w, hero, SET_LOCAL_EVENT, &[event, text("E"), O(o)], 3);
        assert!(ran, "an event: {case}");
    }
}

/// When a script sets a local, the variable table shall immediately leave nothing in place of the object, the name and
/// the value, what was beneath them as it was. [no push: SETLOCALINT 0x00656120, SETLOCALFLOAT 0x00656420,
/// SETLOCALSTRING EAX 0 at 0x006568AA, SETLOCALOBJECT 0x00656B9B, SETLOCALEVENT `XOR EAX,EAX` at 0x006574DD]
#[test]
fn a_set_leaves_nothing() {
    let below = I(4);
    for t in typed() {
        let (mut w, c) = declared_creature();
        declared_local(&mut w, c, "N", t.held.clone());
        let (ran, stack) = run_cells(
            &mut w,
            c,
            t.set,
            &[below.clone(), t.values[0].clone(), text("N"), O(c)],
            3,
        );
        assert!(ran, "{}", t.name);
        assert_eq!(stack, vec![below.clone()], "{}", t.name);
    }
    let (mut w, c) = declared_creature();
    declared_event(&mut w, c, "E");
    let event = event_holding(&mut w, 7, 1);
    let (ran, stack) = run_cells(&mut w, c, SET_LOCAL_EVENT, &[below.clone(), event, text("E"), O(c)], 3);
    assert!(ran, "an event");
    assert_eq!(stack, [below], "an event");
}

/// When a script gets a local event, the variable table shall immediately answer a copy of the event held under the
/// name, so changing what it answered leaves the one held; an area's and the module's from their own tables.
/// [GETLOCALEVENT 0x006571F0: the object popped at 0x0065723E, the name at 0x00657269, an area's table at 0x006572B3, the
/// module's at 0x006572C6; `ForScript_GetLocalEvent` 0x007030C0's `CScriptEvent_copy`]
#[test]
fn a_local_event_is_answered_as_a_copy() {
    let (mut w, area) = world();
    let hero = w.hero();
    for (holder, o) in variable_holders(&mut w, area) {
        declared_event(&mut w, o, "E");
        let event = event_holding(&mut w, 7, 1);
        let given = event_held(&event);
        call_declared(&mut w, SET_LOCAL_EVENT, &[O(o), text("E"), event]);
        let got = call(&mut w, hero, GET_LOCAL_EVENT, &[O(o), text("E")]);
        assert_eq!(event_held(&got[0]), given, "{holder}");
        event_set_int(&mut w, got[0].clone(), 99);
        let again = call(&mut w, hero, GET_LOCAL_EVENT, &[O(o), text("E")]);
        assert_eq!(event_held(&again[0]), given, "{holder}: the one held unchanged");
    }
}

/// When a script sets a declared local event, the variable table shall immediately hold a copy of the event given over
/// the one held, its kind and arrays alike, so changing the script's event afterwards leaves the one held.
/// [SETLOCALEVENT 0x00657380: the pops at 0x006573CB, 0x006573F6, 0x00657427; `ForScript_SetLocalEvent` 0x00703F80:
/// `CScriptEvent_copy`, or `CScriptEvent::operator=` at 0x00703FF6 over the one held]
#[test]
fn a_local_event_set_holds_a_copy() {
    let (mut w, c) = declared_creature();
    declared_event(&mut w, c, "E");
    let first = event_holding(&mut w, 7, 1);
    let given = event_held(&first);
    call_declared(&mut w, SET_LOCAL_EVENT, &[O(c), text("E"), first.clone()]);
    event_set_int(&mut w, first, 99);
    let held = call(&mut w, c, GET_LOCAL_EVENT, &[O(c), text("E")]);
    assert_eq!(event_held(&held[0]), given, "the script's change leaves the one held");
    let second = event_holding(&mut w, 8, 2);
    let replacing = event_held(&second);
    call_declared(&mut w, SET_LOCAL_EVENT, &[O(c), text("E"), second]);
    let held = call(&mut w, c, GET_LOCAL_EVENT, &[O(c), text("E")]);
    assert_eq!(event_held(&held[0]), replacing, "a second set replaces it");
}

/// If a script gets a local event whose name the event table does not hold, then the variable table shall immediately
/// answer a new default event (type 0, creator and target OBJECT_INVALID, its first int 0), not the null event, whatever
/// the other types hold under the name. [`ForScript_GetLocalEvent` 0x007030C0: `FindVariable` 0x00702D50 with type 8
/// (`PUSH 0x8` at 0x007030E5), `CScriptEvent()` 0x0069BAC0]
#[test]
fn a_local_event_not_held_is_the_default_event() {
    let (mut w, c) = declared_creature();
    for t in typed() {
        local_loaded(&mut w, c, "SHARED", t.held);
    }
    for (case, name) in [("a name nothing holds", "X"), ("a name the other types hold", "SHARED")] {
        let got = call(&mut w, c, GET_LOCAL_EVENT, &[O(c), text(name)]);
        let e = event_held(&got[0]).expect("not the null event");
        assert_eq!(
            (e.kind, e.creator, e.target),
            (0, OBJECT_INVALID, OBJECT_INVALID),
            "{case}"
        );
        assert_eq!(event_int(&mut w, got[0].clone()), I(0), "{case}");
    }
}

/// If a script gets a local event of an id that names no object, or of the party, a world map or a pin, then the variable
/// table shall immediately answer the null event, whose first int GetEventInteger answers -1, whatever is held under the
/// name. [GETLOCALEVENT 0x006571F0: no object `JZ` at 0x006572A1, no table `JZ` at 0x006572D5,
/// `StackPushEngineStructure(0, null)` at 0x0065731D]
#[test]
fn a_local_event_of_no_table_is_the_null_event() {
    let (mut w, area) = world();
    let hero = w.hero();
    let asked = no_table(&mut w, area);
    let present: Vec<u32> = asked.iter().map(|&(_, o)| o).filter(|&o| exists(&w, o)).collect();
    for o in present {
        declared_event(&mut w, o, "E");
    }
    for (case, o) in asked {
        let got = call(&mut w, hero, GET_LOCAL_EVENT, &[O(o), text("E")]);
        assert_eq!(event_held(&got[0]), None, "{case}");
        assert_eq!(event_int(&mut w, got[0].clone()), I(-1), "{case}");
    }
}

/// When a save writes an object's variables, the variable table shall write those a script has set, to the value held too,
/// and no other.
/// [`ScriptVariableTable::WriteToSave` 0x00705A70 writes the records whose changed byte is set; `GetSaveLabelForType`
/// 0x007024A0]
#[test]
fn a_save_holds_only_the_variables_scripts_set() {
    let (mut w, c) = declared_creature();
    let object = Value::Object(c);
    call_declared(&mut w, SET_LOCAL_INT, &[object.clone(), text("NEW"), Value::Int(7)]);
    assert!(saved_vars(&w, c).is_empty(), "nothing set, nothing saved");
    call_declared(&mut w, SET_LOCAL_INT, &[object.clone(), text("COUNT"), Value::Int(5)]);
    assert_eq!(
        call_declared(&mut w, GET_LOCAL_INT, &[object.clone(), text("COUNT")]),
        [Value::Int(5)]
    );
    assert_eq!(saved_vars(&w, c), [("COUNT".to_owned(), SavedVar::Int(5))]);
    call_declared(&mut w, SET_LOCAL_INT, &[object, text("UNTOUCHED"), Value::Int(2)]);
    let saved = saved_vars(&w, c);
    assert!(
        saved.contains(&("UNTOUCHED".to_owned(), SavedVar::Int(2))),
        "set to the value it held: {saved:?}"
    );
    assert_eq!(saved.len(), 2, "the float RATE of no set not written");
}

#[derive(Debug)]
struct Written {
    name: &'static str,
    set: u16,
    value: Value,
    saved: Option<SavedVar>,
}

/// When a save writes an object's variables, the variable table shall write each set int, float, string, object and
/// resource under its name as set, its value as held, no other type. [`ScriptVariableTable:: WriteToSave` 0x00705A70;
/// `GetSaveLabelForType` 0x007024A0; `WriteValueField` 0x00702BC0: type 1 0x00702BDE, 2 0x00702BFB, 3 0x00702C2D, 4
/// 0x00702C10, 0xC the string's slot, the default 0x00702C3F; `ScriptVariableKey::GetName` 0x00702930]
#[test]
fn a_save_writes_the_five_types_as_held() {
    use crate::scripting::commands::names::{
        SET_LOCAL_EVENT, SET_LOCAL_FLOAT, SET_LOCAL_LOCATION, SET_LOCAL_OBJECT, SET_LOCAL_PLAYER, SET_LOCAL_RESOURCE,
        SET_LOCAL_STRING,
    };
    use crate::scripting::value::{Engine, OBJECT_INVALID};
    #[rustfmt::skip]
    let rows = [
        Written { name: "a negative int", set: SET_LOCAL_INT, value: Value::Int(-7), saved: Some(SavedVar::Int(-7)) },
        Written { name: "the lowest int", set: SET_LOCAL_INT, value: Value::Int(i32::MIN), saved: Some(SavedVar::Int(i32::MIN)) },
        Written { name: "a float", set: SET_LOCAL_FLOAT, value: Value::Float(-0.25), saved: Some(SavedVar::Float(-0.25)) },
        Written { name: "a string", set: SET_LOCAL_STRING, value: text("some text"), saved: Some(SavedVar::Text("some text".into())) },
        Written { name: "a resource keeps its kind", set: SET_LOCAL_RESOURCE, value: Value::Resource(Arc::from("some_res")), saved: Some(SavedVar::Resource("some_res".into())) },
        Written { name: "an object", set: SET_LOCAL_OBJECT, value: Value::Object(42), saved: Some(SavedVar::Object(42)) },
        Written { name: "the invalid object, unsigned", set: SET_LOCAL_OBJECT, value: Value::Object(OBJECT_INVALID), saved: Some(SavedVar::Object(OBJECT_INVALID)) },
        Written { name: "a player", set: SET_LOCAL_PLAYER, value: Value::Engine(Engine::player(9)), saved: None },
    ];
    // `name` declared on `c` in the table of the setter `set`, as a template declares a variable.
    let declare = |w: &mut World, c: u32, set: u16, name: &str| {
        let l = &mut w.script_state_mut(c).expect("the object").locals;
        let name = name.to_owned();
        match set {
            SET_LOCAL_INT => _ = l.ints.declare(name, 0),
            SET_LOCAL_FLOAT => _ = l.floats.declare(name, 0.0),
            SET_LOCAL_STRING => _ = l.strings.declare(name, String::new()),
            SET_LOCAL_RESOURCE => _ = l.resources.declare(name, String::new()),
            SET_LOCAL_OBJECT => _ = l.objects.declare(name, OBJECT_INVALID),
            SET_LOCAL_PLAYER => _ = l.players.insert(name, Value::Engine(Engine::player(0))),
            SET_LOCAL_LOCATION => _ = l.locations.insert(name, crate::game::commands::Location::empty()),
            SET_LOCAL_EVENT => _ = l.events.insert(name, crate::scripting::events::EventData::new(0)),
            _ => unreachable!("a setter of the test's"),
        }
    };
    for row in rows {
        let (mut w, c) = declared_creature();
        let name = "pLaCe_name";
        declare(&mut w, c, row.set, name);
        call(&mut w, c, row.set, &[Value::Object(c), text(name), row.value.clone()]);
        let written: Vec<_> = saved_vars(&w, c)
            .into_iter()
            .filter(|(n, _)| n == name)
            .map(|(_, v)| v)
            .collect();
        assert_eq!(written, row.saved.into_iter().collect::<Vec<_>>(), "{}", row.name);
    }
    // One name an int and a float apart: an int set under the float RATE's name is written as an int alone.
    let (mut w, c) = declared_creature();
    declare(&mut w, c, SET_LOCAL_INT, "RATE");
    call(
        &mut w,
        c,
        SET_LOCAL_INT,
        &[Value::Object(c), text("RATE"), Value::Int(3)],
    );
    assert_eq!(saved_vars(&w, c), [("RATE".to_owned(), SavedVar::Int(3))]);
    // A location and an event set by a script are not written either.
    let (mut w, c) = declared_creature();
    let hero = w.hero();
    let area = area_of(&w, c);
    let at = location_command(&mut w, hero, area, Vec3::ZERO, 0.0);
    declare(&mut w, c, SET_LOCAL_LOCATION, "L");
    declare(&mut w, c, SET_LOCAL_EVENT, "E");
    call(
        &mut w,
        c,
        SET_LOCAL_LOCATION,
        &[Value::Object(c), text("L"), at[0].clone()],
    );
    let event = event_cell(&mut w, 1);
    call(&mut w, c, SET_LOCAL_EVENT, &[Value::Object(c), text("E"), event]);
    assert!(saved_vars(&w, c).is_empty());
}

/// When the engine writes an object's local, the variable table shall mark it changed as a script's set does, so a save
/// writes it. [`ScriptBackend::ForScript_SetLocalInt` 0x00703DB0 with the flag 1; the conversation's end restoring the
/// ambient pattern]
#[test]
fn an_engine_written_local_is_saved() {
    let (mut w, c) = declared_creature();
    ambient_restored(&mut w, c);
    let names: Vec<String> = saved_vars(&w, c).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names, ["AMBIENT_SYSTEM_STATE", "AMBIENT_ANIM_PATTERN"]);
}

/// When a load stores a saved variable, the variable table shall mark it changed, so the next save writes it again.
/// [`ScriptVariableTable::ReadFromSave` 0x00705E90, 0x007053D0]
#[test]
fn a_loaded_variable_is_written_again() {
    let (mut w, c) = declared_creature();
    local_loaded(&mut w, c, "LOADED", SavedVar::Int(2));
    let names: Vec<String> = saved_vars(&w, c).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names, ["LOADED"]);
}

/// When a script asks a local by its name, the variable table shall immediately answer the one set under exactly that
/// name, any length and case kept, and the type's default for any other. [`ScriptVariableKey::ScriptVariableKey_wstring`
/// 0x004E8960, the name's buffer under 8 at 0x004E8964 or on the heap]
#[test]
fn a_local_is_found_by_exactly_its_name() {
    use crate::scripting::commands::names::{GET_LOCAL_PLAYER, SET_LOCAL_PLAYER};
    use crate::scripting::value::Engine;
    let (mut w, c) = declared_creature();
    let names = [
        "N",
        "SEVEN_7",
        "EIGHT__8",
        "A_MUCH_LONGER_VARIABLE_NAME_THAN_THE_BUFFER",
    ];
    crate::test_support::declare_ints(&mut w, c, &names);
    for (i, name) in names.iter().enumerate() {
        call(
            &mut w,
            c,
            SET_LOCAL_INT,
            &[Value::Object(c), text(name), Value::Int(i as i32 + 1)],
        );
    }
    for (i, name) in names.iter().enumerate() {
        let got = call(&mut w, c, GET_LOCAL_INT, &[Value::Object(c), text(name)]);
        assert_eq!(got, [Value::Int(i as i32 + 1)], "{name}");
    }
    for other in ["n", "EIGHT__", "EIGHT__8_"] {
        assert_eq!(
            call(&mut w, c, GET_LOCAL_INT, &[Value::Object(c), text(other)]),
            [Value::Int(0)],
            "{other}"
        );
    }
    let player = |id| Value::Engine(Engine::player(id));
    w.script_state_mut(c)
        .unwrap()
        .locals
        .players
        .insert("P".into(), player(0));
    call(&mut w, c, SET_LOCAL_PLAYER, &[Value::Object(c), text("P"), player(9)]);
    assert_eq!(
        call(&mut w, c, GET_LOCAL_PLAYER, &[Value::Object(c), text("P")]),
        [player(9)]
    );
    assert_eq!(
        call(&mut w, c, GET_LOCAL_PLAYER, &[Value::Object(c), text("X")]),
        [player(0)],
        "the default player"
    );
}

/// If a script asks GetLocalItemProperty or SetLocalItemProperty, then the variable table shall immediately fail the
/// script with nothing popped, the two commands having no handler. [`PUSH 0x0 / PUSH 0x5d` at 0x00675AA1, `PUSH 0x0 /
/// PUSH 0x5e` at 0x00675AB1; `ExecuteCommand` 0x0064DD60 answers -642]
#[test]
fn the_item_property_locals_fail_with_nothing_popped() {
    use crate::scripting::commands::names::{GET_LOCAL_ITEM_PROPERTY, SET_LOCAL_ITEM_PROPERTY};
    let (mut w, c) = declared_creature();
    let property = crate::test_support::structure(crate::world::objects::script_commands::ITEM_PROPERTY, 4);
    #[rustfmt::skip]
    let asks = [
        (SET_LOCAL_ITEM_PROPERTY, vec![property, text("I"), Value::Object(c)], 3),
        (GET_LOCAL_ITEM_PROPERTY, vec![text("I"), Value::Object(c)], 2),
    ];
    for (command, cells, args) in asks {
        let (ran, stack) = run_cells(&mut w, c, command, &cells, args);
        assert!(!ran, "{command}");
        assert_eq!(stack, cells, "{command}: nothing popped");
    }
}

/// When a script reads a location local, the variable table shall immediately answer a copy, so changing what it answered
/// leaves the local, and a local never set answers the default location, of no area. [`GETLOCALLOCATION` 0x00656BC0 ->
/// `ScriptBackend::ForScript_GetLocalLocation` 0x00702FE0; `SETLOCATIONAREA` 0x00651000]
#[test]
fn a_location_local_is_a_value() {
    use crate::scripting::commands::names::{GET_LOCAL_LOCATION, SET_LOCAL_LOCATION, SET_LOCATION_AREA};
    use crate::scripting::value::OBJECT_INVALID;
    let (mut w, c) = declared_creature();
    let hero = w.hero();
    let here = area_of(&w, c);
    let other = area(&mut w, "other");
    let at = location_command(&mut w, hero, here, Vec3::new(1.0, 2.0, 0.0), 90.0);
    w.script_state_mut(c)
        .unwrap()
        .locals
        .locations
        .insert("L".into(), crate::game::commands::Location::empty());
    call(
        &mut w,
        c,
        SET_LOCAL_LOCATION,
        &[Value::Object(c), text("L"), at[0].clone()],
    );
    let got = call(&mut w, c, GET_LOCAL_LOCATION, &[Value::Object(c), text("L")]);
    let moved = call(&mut w, c, SET_LOCATION_AREA, &[got[0].clone(), Value::Object(other)]);
    let l = location_of(&moved[0]);
    assert_eq!((l.area, l.position), (other, Vec3::new(1.0, 2.0, 0.0)));
    let kept = call(&mut w, c, GET_LOCAL_LOCATION, &[Value::Object(c), text("L")]);
    assert_eq!(location_of(&kept[0]).area, here, "the local unchanged");
    let never = call(&mut w, c, GET_LOCAL_LOCATION, &[Value::Object(c), text("NONE")]);
    assert_eq!(location_of(&never[0]).area, OBJECT_INVALID);
}

/// When a VarTable is read, the variable table shall immediately store its entries in the list's order, each by its
/// type, so a later entry of one name and type wins. [`ScriptVariableTable::ReadFromGff3` 0x00704240: the jumps
/// 0x00704314, 0x00704333; 0x00704442, 0x00704480, 0x00704511, 0x007047CF; the loop 0x00704340..0x00704800]
#[test]
fn a_vartables_entries_are_stored_by_type_in_the_lists_order() {
    let mut l = Locals::default();
    l.ints.declare("A".into(), 1);
    l.floats.declare("F".into(), 0.5);
    l.ints.insert("SET".into(), 1);
    read_vartable(&mut l, (&[], &[], &[]), INSTANCE_VARS_CHANGED);
    assert_eq!(
        (l.ints.len(), l.floats.len(), l.strings.len(), l.resources.len()),
        (2, 1, 0, 0),
        "empty: as it was"
    );
    let table: VarTable<'_> = (
        &[("A", 5), ("B", 2), ("C", 1), ("C", 9)],
        &[("F", 1.5), ("G", -2.0)],
        &[
            ("S", STRING_TEXT, "first"),
            ("S", STRING_TEXT, "last"),
            ("R", RESOURCE_TEXT, "res"),
        ],
    );
    read_vartable(&mut l, table, AREA_VARS_CHANGED);
    assert_eq!((l.ints["A"], l.ints["B"], l.ints["C"]), (5, 2, 9));
    assert_eq!((l.floats["F"], l.floats["G"]), (1.5, -2.0));
    assert_eq!((l.strings["S"].as_str(), l.resources["R"].as_str()), ("last", "res"));
    assert!(!l.resources.contains_key("S") && !l.strings.contains_key("R") && !l.ints.contains_key("F"));
}

/// When an area's own VarTable is read, the variable table shall immediately store each value with its changed byte as it was,
/// so a save writes only the variables a script set. [`CCArea::ReadFromSave` 0x006882C0 reading with changed 0 at 0x00688323,
/// the setters' `JZ` 0x00703DD1, `ForScript_SetLocalResource` 0x00704200's `JZ` 0x0070422A; `WriteToSave` 0x00705A70]
#[test]
fn an_areas_own_variables_are_stored_unchanged() {
    let mut l = Locals::default();
    l.ints.insert("SCRIPT_SET".into(), 1);
    l.resources.declare("DECLARED".into(), "old.ncs".into());
    l.resources.insert("SCRIPT_SET_R".into(), "old.dlg".into());
    let table: VarTable<'_> = (
        &[("SCRIPT_SET", 4), ("I", 2)],
        &[("F", 1.5)],
        &[
            ("S", STRING_TEXT, "text"),
            ("DECLARED", RESOURCE_TEXT, "new.ncs"),
            ("SCRIPT_SET_R", RESOURCE_TEXT, "new.dlg"),
        ],
    );
    read_vartable(&mut l, table, AREA_VARS_CHANGED);
    assert_eq!(l.resources["DECLARED"], "new.ncs");
    assert_eq!(
        saved_locals(&l),
        [
            ("SCRIPT_SET".to_owned(), SavedVar::Int(4)),
            ("SCRIPT_SET_R".to_owned(), SavedVar::Resource("new.dlg".into())),
        ]
    );
}

/// When an area instance's VarTable is read, the variable table shall immediately mark every value it stores changed,
/// so a save writes each, and none of the template's declared ones it does not name. [`CCObject::ReadFields`'
/// `(flags & 1) != 1` at 0x0069B1DC with the instance loaders' flags 2, 0x0069B1E3; the changed byte 0x00703DD3;
/// `WriteToSave` 0x00705A70]
#[test]
fn an_instances_variables_are_stored_changed_and_saved() {
    let mut l = Locals::default();
    l.ints.declare("TEMPLATE_ONLY".into(), 7);
    l.ints.declare("I".into(), 0);
    let table: VarTable<'_> = (
        &[("I", 2)],
        &[("F", 1.5)],
        &[("S", STRING_TEXT, "text"), ("R", RESOURCE_TEXT, "res")],
    );
    read_vartable(&mut l, table, INSTANCE_VARS_CHANGED);
    assert_eq!(
        saved_locals(&l),
        [
            ("I".to_owned(), SavedVar::Int(2)),
            ("F".to_owned(), SavedVar::Float(1.5)),
            ("S".to_owned(), SavedVar::Text("text".into())),
            ("R".to_owned(), SavedVar::Resource("res".into())),
        ]
    );
}

/// When an area's object is made, the variable table shall immediately hold its file's VarTable and AREA_ID (where the area has
/// a row) as declared, unchanged, so a fresh area's save writes no variable. [`CCArea::ReadFromSave` 0x006882C0: 0x00688323,
/// AREA_ID read at 0x00688340]
#[test]
fn a_fresh_areas_declared_variables_write_nothing_to_a_save() {
    let table: VarTable<'_> = (&[("AREA_PARTY_CAMP", 1)], &[("F", 0.5)], &[("S", STRING_TEXT, "t")]);
    let l = area_locals(table, Some(54));
    assert_eq!((l.ints["AREA_PARTY_CAMP"], l.ints["AREA_ID"]), (1, 54));
    assert!(saved_locals(&l).is_empty());
    assert!(
        !area_locals((&[], &[], &[]), None).ints.contains_key("AREA_ID"),
        "no row, no AREA_ID"
    );
}
