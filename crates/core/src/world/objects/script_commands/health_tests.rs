//! `ScriptCommand::SETHEALTH` (0x0065A250), SetPlaceableHealth: the object found by `GetObjectById` (0x005D5BE0), its
//! slot 0x124 called with the value's low 16 bits and the flag 1; nothing pushed.
//!
//! `ScriptCommand::GETMAXHEALTH` (0x0065A2C0), Deprecated_GetMaxHealth: the object found by `GetObjectById`
//! (0x005D5BE0), its slot 0x128's int pushed; -1 (0x0065A2E8) where none is found.

use crate::game::combat::HEALTH;
use crate::game::effects::DURATION_DEATH;
use crate::math::Vec3;
use crate::scripting::commands::names::{DEPRECATED_GET_MAX_HEALTH, GET_HEALTH, SET_PLACEABLE_HEALTH};
use crate::scripting::machine::Machine;
use crate::scripting::machine::Op;
use crate::scripting::machine::Script;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value;
use crate::test_support::{call, creature, world};
use crate::world::World;
use crate::world::properties::definitions::Row;
use crate::world::properties::definitions::Rows;
use crate::world::properties::property::Kind;
use crate::world::properties::{BASE, CURRENT, MODIFIER};
use crate::world::state::object::ObjectType;
use std::sync::Arc;

/// A world whose health is a depletable from 0 to 999.
fn health_world() -> (World, u32) {
    let (mut w, area) = world();
    let mut rows = Rows::new();
    rows.insert(
        HEALTH,
        Row {
            kind: Kind::Depletable,
            min: 0.0,
            max: 999.0,
            link: 0,
            regen: 0,
            regen_combat: 0,
        },
    );
    w.set_property_rows(rows);
    (w, area)
}

/// A world whose health is a depletable from 0 to 999, and a creature at 50 of 50.
fn creature_world() -> (World, u32, u32) {
    let (mut w, area) = health_world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let mut f = crate::scripting::delivery::functions(&mut w);
    crate::world::creature::life::set_property(&mut f.game, c, HEALTH, BASE, 50.0);
    crate::world::creature::life::set_property(&mut f.game, c, HEALTH, CURRENT, 50.0);
    (w, area, c)
}

fn set_health(w: &mut World, o: u32, v: i32) -> Vec<Value> {
    let hero = w.hero();
    call(w, hero, SET_PLACEABLE_HEALTH, &[Value::Object(o), Value::Int(v)])
}

fn get_health(w: &mut World, o: u32) -> Vec<Value> {
    let hero = w.hero();
    call(w, hero, GET_HEALTH, &[Value::Object(o)])
}

fn death_effects(w: &World, o: u32) -> usize {
    w.effects(o)
        .unwrap()
        .iter()
        .filter(|e| e.duration_type == DURATION_DEATH)
        .count()
}

/// `CCCreature::SetCurrentHealth` (0x006A7DD0): property 7's current, which GetHealth reads; alive above 0.
#[test]
fn set_health_sets_a_creatures_current_health() {
    let (mut w, _, c) = creature_world();
    set_health(&mut w, c, 30);
    assert_eq!(get_health(&mut w, c), [Value::Int(30)]);
    assert_eq!(
        crate::world::creature::life::property(&mut w, &crate::game::NoTables, c, HEALTH, BASE),
        Some(50.0)
    );
    assert!(!w.creature_dead(c));
    assert_eq!(death_effects(&w, c), 0);
}

/// The flag 1 (0x0065A2A5) into `SetCurrent`: a creature set to 0 dies, its death effect applied.
#[test]
fn set_health_to_0_kills_a_creature() {
    let (mut w, _, c) = creature_world();
    set_health(&mut w, c, 0);
    assert!(w.creature_dead(c));
    assert_eq!(death_effects(&w, c), 1);
}

/// `MOVSX ECX, word` at 0x0065A298: the low 16 bits, sign-extended: 65537 is 1, 40000 is -25536.
#[test]
fn set_health_takes_the_values_low_16_bits() {
    let (mut w, area, c) = creature_world();
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    set_health(&mut w, p, 65537);
    assert_eq!(get_health(&mut w, p), [Value::Int(1)]);
    set_health(&mut w, p, 40000);
    assert_eq!(get_health(&mut w, p), [Value::Int(-25536)]);
    set_health(&mut w, c, 65537);
    assert_eq!(get_health(&mut w, c), [Value::Int(1)]);
    assert!(!w.creature_dead(c));
    set_health(&mut w, c, 40000);
    assert!(w.creature_dead(c));
}

/// 0x0065A296: `GetObjectById` answers null for an area, the module and the party: nothing stored.
#[test]
fn set_health_leaves_an_area_the_module_and_the_party_alone() {
    let (mut w, area) = world();
    let module = w.module();
    let party = w.add(ObjectType::Party, "party", "party", OBJECT_INVALID, Vec3::ZERO);
    for o in [area, module, party] {
        assert_eq!(set_health(&mut w, o, 0), [], "{o}");
        assert!(
            !w.placeable(o).map(|h| h.durability.health).is_some_and(|v| v != 0),
            "{o}"
        );
        assert!(w.standing(o).unwrap().interaction.interactive, "{o}");
    }
}

/// 0x0065A2AC: an id not found changes nothing, and the call succeeds with nothing pushed.
#[test]
fn set_health_does_nothing_for_an_id_not_there() {
    let (mut w, _, c) = creature_world();
    assert_eq!(set_health(&mut w, c + 1000, 0), []);
    assert_eq!(get_health(&mut w, c), [Value::Int(50)]);
}

/// 0x0065A25D, 0x0065A27C: the object popped first, then the int, nothing pushed, the stack below left alone; with
/// the int on top the object's pop fails and the call with it (0x0065A264).
#[test]
fn set_health_pops_the_object_then_the_int() {
    let (mut w, area) = world();
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let run = |w: &mut World, top: Value, under: Value| {
        #[rustfmt::skip]
        let ops = vec![
            Op::Const(Value::Int(5)),
            Op::Const(under),
            Op::Const(top),
            Op::Action { command: SET_PLACEABLE_HEALTH, args: 2 },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut crate::scripting::delivery::functions(w));
        ran.map(|_| machine.stack().to_vec())
    };
    assert!(run(&mut w, Value::Int(7), Value::Object(p)).is_err());
    assert_eq!(get_health(&mut w, p), [Value::Int(0)]);
    let stack = run(&mut w, Value::Object(p), Value::Int(7)).unwrap();
    assert_eq!(stack, [Value::Int(5)]);
    assert_eq!(get_health(&mut w, p), [Value::Int(7)]);
}

fn get_max_health(w: &mut World, o: u32) -> Vec<Value> {
    let hero = w.hero();
    call(w, hero, DEPRECATED_GET_MAX_HEALTH, &[Value::Object(o)])
}

/// `CCCreature::GetMaxHealth` (0x006AB530): Health's total, base and modifier, truncated (0x008E34F0); not the
/// current.
#[test]
fn get_max_health_is_a_creatures_health_total_truncated() {
    let (mut w, area) = health_world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let mut f = crate::scripting::delivery::functions(&mut w);
    crate::world::creature::life::set_property(&mut f.game, c, HEALTH, BASE, 40.7);
    crate::world::creature::life::set_property(&mut f.game, c, HEALTH, MODIFIER, 10.0);
    crate::world::creature::life::set_property(&mut f.game, c, HEALTH, CURRENT, 12.0);
    assert_eq!(get_max_health(&mut w, c), [Value::Int(50)]);
}

/// Slot 0x128 of any other object, a waypoint or an item: -1. 0x0065A2F2: `GetObjectById` answers null for an area,
/// the module and the party, and the -1 of 0x0065A2E8 is pushed; an id not found answers -1.
#[test]
fn get_max_health_is_minus_1_for_what_is_no_creature_or_placeable() {
    let (mut w, area) = world();
    let wp = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    let module = w.module();
    let party = w.add(ObjectType::Party, "party", "party", OBJECT_INVALID, Vec3::ZERO);
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let cases = [
        ("a waypoint", wp),
        ("an item", item),
        ("an area", area),
        ("the module", module),
        ("the party", party),
        ("an id not there", c + 1000),
    ];
    for (name, o) in cases {
        assert_eq!(get_max_health(&mut w, o), [Value::Int(-1)], "{name}");
    }
}

/// 0x0065A2CB, 0x0065A309: one object popped and one int pushed, the stack below left alone; with an int on top the
/// object's pop fails and the call with it (0x0065A2D4).
#[test]
fn get_max_health_pops_one_object_and_pushes_one_int() {
    let (mut w, area) = world();
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    if let Some(h) = w.placeable_mut(p) {
        h.durability.max_health = 9;
    }
    let run = |w: &mut World, top: Value| {
        #[rustfmt::skip]
        let ops = vec![
            Op::Const(Value::Int(5)),
            Op::Const(top),
            Op::Action { command: DEPRECATED_GET_MAX_HEALTH, args: 1 },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut crate::scripting::delivery::functions(w));
        ran.map(|_| machine.stack().to_vec())
    };
    assert_eq!(run(&mut w, Value::Object(p)).unwrap(), [Value::Int(5), Value::Int(9)]);
    assert!(run(&mut w, Value::Int(3)).is_err());
}
