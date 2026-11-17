//! What the crate's tests share: a world with an area the hero stands in (so its creatures are in an AI level list and
//! updated), a script command run as a script runs it, and the events queued.
#![allow(dead_code)] // the helpers serve tests in many modules; not every test build uses each

use crate::math::Vec3;
use std::sync::Arc;

use crate::scripting::functions::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::machine::Op;
use crate::scripting::machine::Script;
use crate::scripting::value::Value;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A world, its area, and the hero in it, inactive (it perceives and is perceived by none, and takes no turn of its own).
pub(crate) fn world() -> (World, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.get_mut(hero).unwrap().area = area;
    w.get_mut(hero).unwrap().active = false;
    (w, area)
}

/// A creature of `group` at `at` in `area`.
pub(crate) fn creature(w: &mut World, area: u32, group: i32, at: Vec3) -> u32 {
    let c = w.add(ObjectType::Creature, "c", "c", area, at);
    w.get_mut(c).unwrap().state.insert("group", group);
    c
}

/// A creature's current health (property 7, value kind 3, `PROPERTY_VALUE_CURRENT`).
pub(crate) fn set_health(w: &mut World, c: u32, health: f32) {
    w.get_mut(c)
        .unwrap()
        .properties
        .insert((crate::game::combat::HEALTH, 3), health);
}

/// A script command run by `caller` with `args`, as a script's ACTION runs it; what it leaves on the stack.
pub(crate) fn call(w: &mut World, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
    call_counted(w, caller, command, args, args.len() as u8)
}

/// [`call`] with the argument count given apart from the cells (a vector is three cells and one argument).
pub(crate) fn call_counted(w: &mut World, caller: u32, command: u16, cells: &[Value], args: u8) -> Vec<Value> {
    let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action { command, args });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    machine.run(&script, &mut Functions::new(w)).unwrap();
    machine.stack().to_vec()
}

/// The events due, in the order queued: (to whom, kind, object 0, ints).
pub(crate) fn events(w: &mut World) -> Vec<(u32, i32, u32, Vec<i32>)> {
    std::iter::from_fn(|| w.next_due_to())
        .map(|(to, q)| {
            let object = q.event.objects.first().copied().unwrap_or(u32::MAX);
            (to, q.event.kind, object, q.event.ints)
        })
        .collect()
}
