//! Tests of objects: their script functions, place and shapes, creating them, placeables and plot actions.

mod area_effects;
mod clusters;
mod conversations;
mod creation;
mod destruction;
mod events;
mod placeables;
mod placement;
mod spatial_queries;

use crate::game::commands::Location;
use crate::math::Vec3;
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::{Engine, Value};
use crate::world::World;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

fn s(text: &str) -> Op {
    Op::Const(Value::String(Arc::from(text)))
}

fn int(i: i32) -> Op {
    Op::Const(Value::Int(i))
}

fn float(f: f32) -> Op {
    Op::Const(Value::Float(f))
}

fn object(o: u32) -> Op {
    // 0 is the script's OBJECT_SELF (the decoder makes it `Op::SelfObject`).
    if o == 0 {
        Op::SelfObject
    } else {
        Op::Const(Value::Object(o))
    }
}

/// Runs the instructions for `caller` over the host's data `data` (none: the world's own) and gives what they left on
/// the stack.
fn run_with(
    world: &mut World,
    data: Option<&dyn crate::world::game::Data>,
    caller: u32,
    mut ops: Vec<Op>,
) -> Vec<Value> {
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut functions = crate::scripting::delivery::functions(world);
    functions.game.tables = data.unwrap_or(&crate::game::NO_TABLES);
    machine.run(&script, &mut functions).unwrap();
    machine.stack().to_vec()
}

/// Runs the instructions for `caller` and gives what they left on the stack.
fn run(world: &mut World, caller: u32, ops: Vec<Op>) -> Vec<Value> {
    run_with(world, None, caller, ops)
}

fn area_with(world: &mut World) -> u32 {
    let area = world.add(ObjectType::Area, "area", "area", world.module(), Vec3::ZERO);
    controlled_in(world, area);
    area
}

/// The party's controlled creature in an area, as CreateObject needs one for its area (0x00669550 makes nothing
/// without).
fn controlled_in(world: &mut World, area: u32) -> u32 {
    let hero = world.add(ObjectType::Creature, "hero", "hero", area, Vec3::new(500.0, 500.0, 0.0));
    crate::game::party::selection::select(&mut crate::scripting::delivery::functions(world).game, hero, false);
    hero
}

/// The location a handle on a stack stands for.
fn location_of(v: &Value) -> Location {
    match v {
        Value::Engine(Engine { data: id, .. }) => match id.as_deref() {
            Some(EngineData::Location(l)) => *l,
            d => panic!("{d:?}"),
        },
        v => panic!("{v:?}"),
    }
}
