//! The creature's requirements: its health as scripts ask it (`GetHealth`, `IsDead` and `GetMaxHealth`, the object's
//! slots +0x120 and +0x128).

use super::*;
use crate::scripting::commands::names::{DEPRECATED_GET_MAX_HEALTH, GET_HEALTH};
use Life::{Alive, Dead};
use Thing::{Creature, Item, NoHealthRow, Placeable, Waypoint};

/// An object's life as IsDead answers it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Life {
    Alive,
    Dead,
}

fn life(w: &mut World, o: u32) -> Life {
    if is_dead(w, o) { Dead } else { Alive }
}

/// A case of a health asked: the object, the answer.
struct Asked<T> {
    name: &'static str,
    of: Thing,
    answer: T,
}

fn asked<T>(name: &'static str, of: Thing, answer: T) -> Asked<T> {
    Asked { name, of, answer }
}

/// When a script asks an object's health, the creature shall immediately answer its health current truncated toward 0,
/// a placeable its health as set, a waypoint 1 and any other object -1. [`CCCreature::GetHealth` 0x006AB4B0
/// (`_ftol2_sse` at 0x006AB511, FLDZ at 0x006AB516), `CCPlaceable::GetHealth` 0x00750F50, GetHealth 0x0065A1E0]
#[test]
fn get_health_answers_the_objects_health_as_an_int() {
    #[rustfmt::skip]
    let cases = [
        asked("a creature's current", Creature(Some(25.0)), 25),
        asked("truncated, not rounded", Creature(Some(25.9)), 25),
        asked("under 1: 0", Creature(Some(0.4)), 0),
        asked("a negative current toward 0: -0.5", Creature(Some(-0.5)), 0),
        asked("a negative current toward 0: -3.7", Creature(Some(-3.7)), -3),
        asked("a current never written: its row's default, Min 1", Creature(None), 1),
        asked("a creature with no health row: 0", NoHealthRow(40.0), 0),
        asked("a placeable's health as set", Placeable(Some(5)), 5),
        asked("a placeable with none set: 0", Placeable(None), 0),
        asked("a waypoint: 1", Waypoint, 1),
        asked("an item: -1", Item, -1),
    ];
    for case in cases {
        let (mut w, o) = thing(case.of);
        assert_eq!(int(&mut w, o, GET_HEALTH, &[O(o)]), case.answer, "{}", case.name);
    }
}

/// A step of a creature's health written by a script: the write, whether it is dead after.
struct Step {
    name: &'static str,
    write: Write,
    life: Life,
}

fn step(name: &'static str, write: Write, life: Life) -> Step {
    Step { name, write, life }
}

/// When a script asks IsDead of an object, the creature shall immediately answer 1 exactly when the object's health as
/// GetHealth answers it is 0 or less, whatever wrote it. [`CCObject::ForScript_IsDead` 0x00695300 (SETLE at
/// 0x0069530E), IsDead 0x0065A3A0]
#[test]
fn is_dead_is_health_at_or_below_0() {
    #[rustfmt::skip]
    let cases = [
        asked("a creature at 1", Creature(Some(1.0)), Alive),
        asked("a creature under 1", Creature(Some(0.99)), Dead),
        asked("a creature at 0", Creature(Some(0.0)), Dead),
        asked("a creature with no health row", NoHealthRow(40.0), Dead),
        asked("a placeable with health", Placeable(Some(5)), Alive),
        asked("a placeable with none set", Placeable(None), Dead),
        asked("a waypoint, never", Waypoint, Alive),
        asked("an item, always", Item, Dead),
    ];
    for case in cases {
        let (mut w, o) = thing(case.of);
        assert_eq!(life(&mut w, o), case.answer, "{}", case.name);
    }

    // Written by a script, in this order: health above 0 brings a dead creature back, 0 makes it dead, and a base
    // write leaves it dead.
    #[rustfmt::skip]
    let steps = [
        step("health 0", Write::Set(CURRENT, 0.0), Dead),
        step("health above 0", Write::Set(CURRENT, 25.0), Alive),
        step("health 0 again", Write::Set(CURRENT, 0.0), Dead),
        step("a base raised while dead", Write::Set(BASE, 120.0), Dead),
        step("health under 1", Write::Set(CURRENT, 0.4), Dead),
    ];
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    for s in steps {
        write(&mut w, c, HEALTH, s.write);
        assert_eq!(life(&mut w, c), s.life, "{}", s.name);
    }
}

/// A case of the maximum health: health's row given or taken out, CON, health's base and modifier, the answer.
struct Maximum {
    name: &'static str,
    health_row: Option<Row>,
    con: f32,
    written: (f32, f32),
    max: i32,
}

fn maximum(name: &'static str, health_row: Option<Row>, con: f32, written: (f32, f32), max: i32) -> Maximum {
    Maximum {
        name,
        health_row,
        con,
        written,
        max,
    }
}

/// When a script asks a creature's maximum health, the creature shall immediately answer its health's total truncated
/// toward 0, and 0 where it has no health property. [`CCCreature::GetMaxHealth` 0x006AB530 (`_ftol2_sse` 0x008E34F0,
/// FLDZ at 0x006AB596), Deprecated_GetMaxHealth 0x0065A2C0]
#[test]
fn the_maximum_health_is_healths_total_truncated() {
    let health = Some(row(Kind::Depletable, 1.0, 1000.0, LINK_HEALTH));
    #[rustfmt::skip]
    let cases = [
        maximum("the base and CON's share", health, 12.0, (50.0, 0.0), 60),
        maximum("truncated", health, 0.0, (50.7, 0.0), 50),
        maximum("a modifier, held at the Min", health, 0.0, (10.0, -20.0), 1),
        maximum("no health property", None, 0.0, (50.0, 0.0), 0),
    ];
    for case in cases {
        let (mut w, area) = world_with(&[(HEALTH, case.health_row)]);
        let c = template_creature(&mut w, area, 0, Vec3::ZERO);
        set(&mut w, c, CON, BASE, case.con);
        set(&mut w, c, HEALTH, BASE, case.written.0);
        set(&mut w, c, HEALTH, MODIFIER, case.written.1);
        assert_eq!(
            int(&mut w, c, DEPRECATED_GET_MAX_HEALTH, &[O(c)]),
            case.max,
            "{}",
            case.name
        );
    }
}
