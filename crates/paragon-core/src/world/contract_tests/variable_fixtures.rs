//! Script variables, event cells, and serialized variable tables.

use super::event_fixtures::event_cell;
use super::{call, creature, object, world};
use crate::math::Vec3;
use crate::scripting::value::{Engine, Value};
use crate::world::World;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;

/// A script command run by the module; what it leaves on the stack.
pub(super) fn call_declared(w: &mut World, command: u16, args: &[Value]) -> Vec<Value> {
    let module = w.module();
    call(w, module, command, args)
}

/// A script command run by `caller` over an install whose every template loads
/// ([`crate::test_support::EveryTemplate`]), as CreateObject needs one; what it leaves on the stack.
pub(super) fn call_made(w: &mut World, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
    let data = Some(&crate::test_support::EveryTemplate as &dyn crate::world::game::Data);
    let (ran, stack) = crate::test_support::call_with_data(w, data, caller, command, args, args.len() as u8);
    ran.expect("the command runs");
    stack
}

/// `c`'s template declaring its local int `name` as `value`, as the template's load leaves it.
pub(super) fn declared_int(w: &mut World, c: u32, name: &str, value: i32) {
    w.script_state_mut(c)
        .expect("the object")
        .locals
        .ints
        .declare(name.to_owned(), value);
}

/// `c`'s template declaring its local float `name` as `value`.
pub(super) fn declared_float(w: &mut World, c: u32, name: &str, value: f32) {
    w.script_state_mut(c)
        .expect("the object")
        .locals
        .floats
        .declare(name.to_owned(), value);
}

/// `o`'s template declaring its local `name` as `value`, under the value's type, as the template's load leaves it.
pub(super) fn declared_local(
    w: &mut World,
    o: u32,
    name: &str,
    value: crate::world::state::script_variables::SavedVar,
) {
    use crate::world::state::script_variables::SavedVar;
    let l = &mut w.script_state_mut(o).expect("the object").locals;
    let name = name.to_owned();
    match value {
        SavedVar::Int(v) => l.ints.declare(name, v).map(drop),
        SavedVar::Float(v) => l.floats.declare(name, v).map(drop),
        SavedVar::Text(v) => l.strings.declare(name, v).map(drop),
        SavedVar::Object(v) => l.objects.declare(name, v).map(drop),
        SavedVar::Resource(v) => l.resources.declare(name, v).map(drop),
    };
}

/// `o`'s template declaring its local event `name`, holding the default event, as the template's load leaves it.
pub(super) fn declared_event(w: &mut World, o: u32, name: &str) {
    let events = &mut w.script_state_mut(o).expect("the object").locals.events;
    events.insert(name.to_owned(), crate::scripting::events::EventData::new(0));
}

/// The event `cell` stands for with `n` in its first int, as a script's SetEventInteger(e, 0, n) answers it.
pub(super) fn event_set_int(w: &mut World, cell: Value, n: i32) -> Value {
    let hero = w.hero();
    let args = [cell, Value::Int(0), Value::Int(n)];
    let set = call(w, hero, crate::scripting::commands::names::SET_EVENT_INTEGER, &args);
    set.into_iter().next().expect("SetEventInteger leaves its event")
}

/// An event cell of `kind` holding `n` as its first int, as a script's Event(kind) then SetEventInteger(e, 0, n) make
/// it.
pub(super) fn event_holding(w: &mut World, kind: i32, n: i32) -> Value {
    let made = event_cell(w, kind);
    event_set_int(w, made, n)
}

/// The event an event cell stands for, `None` for the null event (the handle 0).
pub(super) fn event_held(cell: &Value) -> Option<crate::scripting::events::EventData> {
    match cell {
        Value::Engine(Engine { data: id, .. }) => match id.as_deref() {
            Some(EngineData::Event(e)) => Some(e.clone()),
            _ => None,
        },
        v => panic!("a cell that is no engine structure: {v:?}"),
    }
}

/// The first int of the event a cell stands for, as a script's GetEventInteger(e, 0) answers it.
pub(super) fn event_int(w: &mut World, cell: Value) -> Value {
    let hero = w.hero();
    let args = [cell, Value::Int(0)];
    call(w, hero, crate::scripting::commands::names::GET_EVENT_INTEGER, &args)[0].clone()
}

/// A creature, a placeable and an item in `area`, the area and the module: objects of each kind of variable table (the
/// object's own, slot 0x18's +0x2E0; an area's, type byte 4; the module's, 3).
pub(super) fn variable_holders(w: &mut World, area: u32) -> [(&'static str, u32); 5] {
    let c = creature(w, area, "c", Vec3::ZERO);
    let p = object(w, area, ObjectType::Placeable, "p", Vec3::ZERO);
    let i = object(w, area, ObjectType::Item, "i", Vec3::ZERO);
    let module = w.module();
    [
        ("a creature", c),
        ("a placeable", p),
        ("an item", i),
        ("an area", area),
        ("the module", module),
    ]
}

/// The party, a world map and a pin in the module: the objects with no variable table (the object's slot 0x18 null).
pub(super) fn tableless(w: &mut World) -> [(&'static str, u32); 3] {
    let module = w.module();
    let map = object(w, module, ObjectType::Map, "a_map", Vec3::ZERO);
    let pin = object(w, module, ObjectType::MapPatch, "a_pin", Vec3::ZERO);
    [("the party", w.party()), ("a world map", map), ("a pin", pin)]
}

/// The variables a save writes of `c` (`ScriptVariableTable::WriteToSave` 0x00705A70).
pub(super) fn saved_vars(w: &World, c: u32) -> Vec<(String, crate::world::state::script_variables::SavedVar)> {
    w.script_state(c).expect("the object").locals.write_to_save()
}

/// A creature whose template declares the local int COUNT (1) and UNTOUCHED (2) and the float RATE (1.5), in
/// [`world`]'s area.
pub(super) fn declared_creature() -> (World, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, "c", Vec3::ZERO);
    declared_int(&mut w, c, "COUNT", 1);
    declared_int(&mut w, c, "UNTOUCHED", 2);
    declared_float(&mut w, c, "RATE", 1.5);
    (w, c)
}

/// `o`'s locals as a load reads `name` from its save (`ScriptVariableTable::ReadFromSave` 0x00705E90).
pub(super) fn local_loaded(w: &mut World, o: u32, name: &str, value: crate::world::state::script_variables::SavedVar) {
    w.script_state_mut(o)
        .expect("the object")
        .locals
        .read_from_save(name, value);
}

/// A VarTable entry's `Type` for a string (`ScriptVariableTable::ReadFromGff3` 0x00704240's case 3, 0x0070448A).
pub(super) const STRING_TEXT: u8 = 3;

/// A VarTable entry's `Type` for a resource (case 12).
pub(super) const RESOURCE_TEXT: u8 = crate::world::area::RESOURCE_TEXT;

/// A VarTable's entries: ints, floats, and texts with their type.
pub(super) type VarTable<'a> = (&'a [(&'a str, i64)], &'a [(&'a str, f32)], &'a [(&'a str, u8, &'a str)]);

/// `locals` with `table` read over them (`ScriptVariableTable::ReadFromGff3` 0x00704240), the changed byte set as
/// `changed` asks (an instance's 1, an area's own 0).
pub(super) fn read_vartable(
    locals: &mut crate::world::state::script_variables::Locals,
    table: VarTable<'_>,
    changed: bool,
) {
    let ints: Vec<(String, i64)> = table.0.iter().map(|&(n, v)| (n.to_owned(), v)).collect();
    let floats: Vec<(String, f32)> = table.1.iter().map(|&(n, v)| (n.to_owned(), v)).collect();
    let texts: Vec<(String, u8, String)> = table
        .2
        .iter()
        .map(|&(n, t, v)| (n.to_owned(), t, v.to_owned()))
        .collect();
    crate::world::area::set_vars(locals, &ints, &floats, &texts, changed);
}

/// An area's variables as its object is made with them: its file's VarTable and its AREA_ID.
pub(super) fn area_locals(table: VarTable<'_>, area_id: Option<i32>) -> crate::world::state::script_variables::Locals {
    let ints: Vec<(String, i64)> = table.0.iter().map(|&(n, v)| (n.to_owned(), v)).collect();
    let floats: Vec<(String, f32)> = table.1.iter().map(|&(n, v)| (n.to_owned(), v)).collect();
    let texts: Vec<(String, u8, String)> = table
        .2
        .iter()
        .map(|&(n, t, v)| (n.to_owned(), t, v.to_owned()))
        .collect();
    crate::world::area::declared_locals(&ints, &floats, &texts, area_id)
}

/// What a save writes of `locals` (`ScriptVariableTable::WriteToSave` 0x00705A70).
pub(super) fn saved_locals(
    locals: &crate::world::state::script_variables::Locals,
) -> Vec<(String, crate::world::state::script_variables::SavedVar)> {
    locals.write_to_save()
}
