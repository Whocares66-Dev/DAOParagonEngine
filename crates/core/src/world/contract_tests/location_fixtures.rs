//! Script locations, facing, and movement between areas.

use super::area_object_fixtures::set_location_in_mode;
use super::{bare_world, call, functions, object};
use crate::game::commands::{LOCATION, Location};
use crate::math::Vec3;
use crate::math::angle::DEGREES_PER_RADIAN;
use crate::scripting::commands::names::{GET_FACING, LOCATION as LOCATION_COMMAND, SET_FACING};
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

/// Fixture: an id no object has.
pub(super) const MISSING: u32 = 0x0012_3456;

/// Fixture: the place a test's move puts its object.
pub(super) const GIVEN: Vec3 = Vec3::new(1.0, 2.0, 0.0);

/// The objects of a test of places: a creature `c` in `area`, a second area `there`, a placeable, a world map and a pin
/// in `area`, three creatures `l` that listen, and a party object.
pub(super) struct Places {
    pub(super) w: World,
    pub(super) c: u32,
    pub(super) area: u32,
    pub(super) there: u32,
    pub(super) placeable: u32,
    pub(super) l: [u32; 3],
}

/// Who a case row names, made an id by [`Places::id`].
#[derive(Clone, Copy, Debug)]
pub(super) enum Who {
    C,
    Area,
    There,
    Module,
    Party,
    Placeable,
    L0,
    Missing,
    Invalid,
}

pub(super) fn places() -> Places {
    let mut w = bare_world();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let placeable = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.add(ObjectType::Map, "m", "m", area, Vec3::ZERO);
    w.add(ObjectType::MapPatch, "pin", "pin", area, Vec3::ZERO);
    let l = [0, 1, 2].map(|i| w.add(ObjectType::Creature, &format!("l{i}"), "l", area, Vec3::ZERO));
    w.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
    Places {
        w,
        c,
        area,
        there,
        placeable,
        l,
    }
}

impl Places {
    pub(super) fn id(&self, who: Who) -> u32 {
        match who {
            Who::C => self.c,
            Who::Area => self.area,
            Who::There => self.there,
            Who::Module => self.w.module(),
            Who::Party => self.w.party(),
            Who::Placeable => self.placeable,
            Who::L0 => self.l[0],
            Who::Missing => MISSING,
            Who::Invalid => OBJECT_INVALID,
        }
    }

    /// One script command run by `c`: what it left on the stack.
    pub(super) fn cmd(&mut self, command: u16, args: &[Value]) -> Vec<Value> {
        call(&mut self.w, self.c, command, args)
    }

    /// A location kept for a script.
    pub(super) fn keep(l: Location) -> Value {
        crate::game::commands::script_commands::location_value(l)
    }
}

/// The location a script value holds.
pub(super) fn location_of(v: &Value) -> Location {
    match v {
        Value::Engine(Engine {
            kind: LOCATION,
            data: id,
        }) => match id.as_deref() {
            Some(EngineData::Location(l)) => *l,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// A script that pushes `cells` (the last pushed on top) and calls `command` with `args` arguments, run by `caller`:
/// whether it ran without an error, and the stack it left.
pub(super) fn run(w: &mut World, caller: u32, command: u16, args: u8, cells: &[Value]) -> (bool, Vec<Value>) {
    let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
    ops.push(Op::Action { command, args });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("places", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let ok = machine.run(&script, &mut functions(w)).is_ok();
    (ok, machine.stack().to_vec())
}

/// `Location(area, position, facing)` run by a script for `caller`: the stack it leaves.
pub(super) fn location_command(w: &mut World, caller: u32, area: u32, position: Vec3, facing: f32) -> Vec<Value> {
    let cells = [F(facing), F(position.x), F(position.y), F(position.z), O(area)];
    let (ok, stack) = run(w, caller, LOCATION_COMMAND, 3, &cells);
    assert!(ok, "{stack:?}");
    stack
}

/// The degrees `Vector3::ToAngle` (0x004EE570) gives for an arctangent of `radians`: the float times the exe's degrees
/// per radian (the double at 0x00AF0E50), rounded to a float; a quarter turn is 90.00008.
pub(super) fn exe_degrees(radians: f32) -> f32 {
    (f64::from(radians) * DEGREES_PER_RADIAN) as f32
}

/// The degrees ToAngle gives for an arctangent of `turns_of_pi` times pi.
pub(super) fn bearing(turns_of_pi: f64) -> f32 {
    exe_degrees((turns_of_pi * std::f64::consts::PI) as f32)
}

/// The orientation the script command Location makes from a script facing (`FromAngle` with its y negated, 0x0065ADBA).
pub(super) fn script_vector(facing: f32) -> Vec3 {
    let v = Vec3::from_angle(facing);
    Vec3::new(v.x, -v.y, v.z)
}

/// A location in no area at the origin whose orientation vector is `v`, kept as it is.
pub(super) fn oriented(v: Vec3) -> Location {
    Location {
        area: OBJECT_INVALID,
        position: Vec3::ZERO,
        facing: 0.0,
        orientation: Some(v),
    }
}

/// A location in `area` at `position` held by its engine facing alone.
pub(in crate::world) fn faced(area: u32, position: Vec3, facing: f32) -> Location {
    Location {
        area,
        position,
        facing,
        orientation: None,
    }
}

/// The one float a script command pushed.
pub(super) fn float(stack: &[Value]) -> f32 {
    match stack {
        [F(f)] => *f,
        other => panic!("{other:?}"),
    }
}

/// `(x, y, z)` as a script command pushes a vector.
pub(super) fn floats(v: Vec3) -> Vec<Value> {
    vec![F(v.x), F(v.y), F(v.z)]
}

/// The hero, controlled, put in an area of its own `here`, with a second area `there`: (world, hero, here, there).
pub(in crate::world) fn controlled_in_area() -> (World, u32, u32, u32) {
    let mut w = bare_world();
    let c = w.hero();
    let here = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    w.put_in_area(c, here);
    (w, c, here, there)
}

/// The class's SetLocation of `object` (`CCObject::SetLocation` 0x00696F90 and the class's own) with the mode given.
pub(in crate::world) fn class_set_location(w: &mut World, object: u32, area: u32, at: Vec3, mode: i32) {
    set_location_in_mode(w, object, area, at, mode);
}

/// What GetFacing(c, mirror) pushes for a creature whose orientation is `v`.
pub(super) fn get_facing_of(v: Vec3, mirror: i32) -> f32 {
    let mut p = places();
    let c = p.c;
    p.w.place_mut(c).unwrap().orientation = v;
    float(&p.cmd(GET_FACING, &[O(c), I(mirror)]))
}

/// What an inactive creature's orientation is after SetFacing(c, facing, mirror), which stores the direction as it is.
pub(super) fn set_facing_stored(facing: f32, mirror: i32) -> Vec3 {
    let mut p = places();
    let c = p.c;
    p.w.activity_mut(c).unwrap().active = false;
    assert_eq!(p.cmd(SET_FACING, &[O(c), F(facing), I(mirror)]), [], "nothing pushed");
    p.w.place(c).unwrap().orientation
}

/// Who a row of `CCObject::SetLocation` moves.
#[derive(Clone, Copy, Debug)]
pub(super) enum Mover {
    /// The controlled creature.
    Hero,
    /// Another creature of the area.
    Creature,
    /// A placeable of the area.
    Placeable,
}

/// Where a row of `CCObject::SetLocation` sends its object: its own area, the other, or none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum To {
    Here,
    There,
    Nowhere,
}

/// The object a row's [`Mover`] names in [`controlled_in_area`]'s world: the hero, or one made in `here` for the row.
pub(super) fn mover(w: &mut World, mover: Mover, hero: u32, here: u32) -> u32 {
    match mover {
        Mover::Hero => hero,
        Mover::Creature => object(w, here, ObjectType::Creature, "d", Vec3::ZERO),
        Mover::Placeable => object(w, here, ObjectType::Placeable, "p", Vec3::ZERO),
    }
}

/// The area a row's [`To`] names.
pub(super) fn to_area(to: To, here: u32, there: u32) -> u32 {
    match to {
        To::Here => here,
        To::There => there,
        To::Nowhere => OBJECT_INVALID,
    }
}

/// `o` put at `at` behind any script's back, as a load leaves it.
pub(in crate::world) fn stand_at(w: &mut World, o: u32, at: Vec3) {
    w.place_mut(o).expect("the object").position = at;
}

/// `id`'s area, position and orientation vector, if it is an object of the world.
pub(super) fn place_of(w: &World, id: u32) -> Option<(u32, Vec3, Vec3)> {
    w.place(id).map(|o| (o.area, o.position, o.orientation))
}

/// `id`'s orientation vector, if it is an object of the world.
pub(super) fn held_vector(w: &World, id: u32) -> Option<Vec3> {
    w.place(id).map(|o| o.orientation)
}

/// Whether `o` is in `area`'s scene (the creatures the area's scene holds).
pub(super) fn in_area_scene(w: &World, area: u32, o: u32) -> bool {
    w.scene_creatures().of(area).contains(&o)
}

/// The objects the host has been told were placed since the last look, in the order of their ids, taken.
pub(super) fn told_placed(w: &mut World) -> Vec<u32> {
    w.take_placed()
}
