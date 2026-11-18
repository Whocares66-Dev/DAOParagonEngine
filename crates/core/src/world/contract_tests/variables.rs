//! An object's local variables as the scripts set and read them, as an area's and an instance's VarTable are read into
//! them, and as a save writes them.

use super::*;
use crate::scripting::commands::names::{GET_LOCAL_FLOAT, GET_LOCAL_INT, SET_LOCAL_INT};
use crate::world::area::{AREA_VARS_CHANGED, INSTANCE_VARS_CHANGED};
use crate::world::state::script_variables::{Locals, SavedVar};

#[derive(Debug)]
struct Undeclared {
    name: &'static str,
    variable: &'static str,
    float_reads: f32,
}

/// If a script sets a local int on a name the object's template does not declare as an int, then the variable table shall
/// store nothing, so GetLocalInt answers 0 and a float of that name stands. [`ScriptVariableTable::FindOrCreateVariable`
/// 0x00703BF0 asked with create 0 by SetLocalInt 0x00656120 at 0x0065624B]
#[test]
fn a_set_on_an_undeclared_variable_stores_nothing() {
    let rows = [
        Undeclared {
            name: "a name no type declares",
            variable: "NEW",
            float_reads: 0.0,
        },
        Undeclared {
            name: "a name declared as a float alone",
            variable: "RATE",
            float_reads: 1.5,
        },
    ];
    for row in rows {
        let (mut w, c) = declared_creature();
        let (object, name) = (Value::Object(c), text(row.variable));
        call_declared(&mut w, SET_LOCAL_INT, &[object.clone(), name.clone(), Value::Int(7)]);
        assert_eq!(
            call_declared(&mut w, GET_LOCAL_INT, &[object.clone(), name.clone()]),
            [Value::Int(0)],
            "{}",
            row.name
        );
        let float = call_declared(&mut w, GET_LOCAL_FLOAT, &[object, name]);
        assert_eq!(float, [Value::Float(row.float_reads)], "{}: the float stands", row.name);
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
        Written { name: "a player", set: SET_LOCAL_PLAYER, value: Value::Engine(Engine { kind: crate::world::objects::script_commands::PLAYER, id: 9 }), saved: None },
    ];
    for row in rows {
        let (mut w, c) = declared_creature();
        let name = "pLaCe_name";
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
    assert_eq!(names, ["AMBIENT_ANIM_PATTERN", "AMBIENT_SYSTEM_STATE"]);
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
    let player = |id| {
        Value::Engine(Engine {
            kind: crate::world::objects::script_commands::PLAYER,
            id,
        })
    };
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
    use crate::scripting::value::Engine;
    let (mut w, c) = declared_creature();
    let property = Value::Engine(Engine {
        kind: crate::world::objects::script_commands::ITEM_PROPERTY,
        id: 4,
    });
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
    call(
        &mut w,
        c,
        SET_LOCAL_LOCATION,
        &[Value::Object(c), text("L"), at[0].clone()],
    );
    let got = call(&mut w, c, GET_LOCAL_LOCATION, &[Value::Object(c), text("L")]);
    let moved = call(&mut w, c, SET_LOCATION_AREA, &[got[0].clone(), Value::Object(other)]);
    let l = location_of(&w, &moved[0]);
    assert_eq!((l.area, l.position), (other, Vec3::new(1.0, 2.0, 0.0)));
    let kept = call(&mut w, c, GET_LOCAL_LOCATION, &[Value::Object(c), text("L")]);
    assert_eq!(location_of(&w, &kept[0]).area, here, "the local unchanged");
    let never = call(&mut w, c, GET_LOCAL_LOCATION, &[Value::Object(c), text("NONE")]);
    assert_eq!(location_of(&w, &never[0]).area, OBJECT_INVALID);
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
            ("F".to_owned(), SavedVar::Float(1.5)),
            ("I".to_owned(), SavedVar::Int(2)),
            ("R".to_owned(), SavedVar::Resource("res".into())),
            ("S".to_owned(), SavedVar::Text("text".into())),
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
