//! `ScriptCommand::SETHEALTH` (0x0065A250), SetPlaceableHealth: the object found by `GetObjectById` (0x005D5BE0), its
//! slot 0x124 called with the value's low 16 bits and the flag 1; nothing pushed.
//!
//! `ScriptCommand::GETMAXHEALTH` (0x0065A2C0), Deprecated_GetMaxHealth: the object found by `GetObjectById`
//! (0x005D5BE0), its slot 0x128's int pushed; -1 (0x0065A2E8) where none is found.

use crate::game::combat::HEALTH;
use crate::game::effects::DURATION_DEATH;
use crate::math::Vec3;
use crate::scripting::commands::names::{DEPRECATED_GET_MAX_HEALTH, GET_HEALTH, SET_PLACEABLE_HEALTH};
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value;
use crate::test_support::{call, call_with_data, creature, world};
use crate::world::World;
use crate::world::properties::definitions::Row;
use crate::world::properties::definitions::Rows;
use crate::world::properties::property::Kind;
use crate::world::properties::{BASE, CURRENT, MODIFIER};
use crate::world::state::object::ObjectType;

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

/// SETHEALTH (0x0065A250) calls CCCreature::SetCurrentHealth (0x006A7DD0) with
/// playEffects enabled. The maximum stays fixed and reaching zero triggers death.
#[test]
fn set_health_changes_current_health_and_kills_at_zero() {
    for (value, dead, deaths) in [(30, false, 0), (0, true, 1)] {
        let (mut w, _, c) = creature_world();
        assert_eq!(set_health(&mut w, c, value), []);
        assert_eq!(get_health(&mut w, c), [Value::Int(value)]);
        assert_eq!(
            crate::world::creature::life::property(&mut w, &crate::game::NoTables, c, HEALTH, BASE),
            Some(50.0)
        );
        assert_eq!(w.creature_dead(c), dead, "health {value}");
        assert_eq!(death_effects(&w, c), deaths, "health {value}");
    }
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

/// GetObjectById (0x005D5BE0) excludes the module, area and party. Like a missing id
/// they receive no SetCurrentHealth call (0x0065A250) and GetHealth (0x0065A1E0) returns -1.
#[test]
fn set_health_ignores_targets_that_do_not_resolve_to_objects() {
    let (mut w, area, c) = creature_world();
    let party = w.add(ObjectType::Party, "party", "party", OBJECT_INVALID, Vec3::ZERO);
    for (o, interactive) in [
        (area, Some(true)),
        (w.module(), Some(true)),
        (party, Some(true)),
        (c + 1000, None),
    ] {
        assert_eq!(set_health(&mut w, o, 0), [], "{o}");
        assert_eq!(get_health(&mut w, o), [Value::Int(-1)], "{o}");
        assert_eq!(get_health(&mut w, c), [Value::Int(50)], "{o}");
        // Killing an empty placeable would disable interaction (0x0074E8E0).
        assert_eq!(w.standing(o).map(|s| s.interaction.interactive), interactive, "{o}");
    }
}

/// 0x0065A25D, 0x0065A27C: the object popped first, then the int, nothing pushed, the stack below left alone; with
/// the int on top the object's pop fails and the call with it (0x0065A264).
#[test]
fn set_health_pops_the_object_then_the_int() {
    let (mut w, area) = world();
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let hero = w.hero();
    let run = |w: &mut World, top: Value, under: Value| {
        let cells = [top, under, Value::Int(5)];
        call_with_data(w, None, hero, SET_PLACEABLE_HEALTH, &cells, 2)
    };
    assert!(run(&mut w, Value::Int(7), Value::Object(p)).0.is_err());
    assert_eq!(get_health(&mut w, p), [Value::Int(0)]);
    let (ran, stack) = run(&mut w, Value::Object(p), Value::Int(7));
    ran.unwrap();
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
    w.placeable_mut(p).unwrap().durability.max_health = 9;
    let hero = w.hero();
    let run =
        |w: &mut World, top: Value| call_with_data(w, None, hero, DEPRECATED_GET_MAX_HEALTH, &[top, Value::Int(5)], 1);
    let (ran, stack) = run(&mut w, Value::Object(p));
    ran.unwrap();
    assert_eq!(stack, [Value::Int(5), Value::Int(9)]);
    assert!(run(&mut w, Value::Int(3)).0.is_err());
}
