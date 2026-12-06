//! Tests of the script commands that read and write a creature's health and its dead flag.

use super::*;

/// `ScriptCommand::SETMAXHEALTH` (0x0065A330) pops its object and its integer (0x0065A33D, 0x0065A35C) and pushes
/// nothing, whatever the object is: a creature, a placeable, another kind, or none.
#[test]
fn set_max_health_0x0065a330_takes_its_two_arguments_and_pushes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    for o in [c, p, item, OBJECT_INVALID] {
        assert!(call(&mut w, c, SET_MAX_HEALTH, &[O(o), I(7)]).is_empty(), "object {o}");
    }
}

/// `ScriptCommand::SETMAXHEALTH` (0x0065A330) hands the object its integer's low 16 bits, sign-extended (the MOVSX at
/// 0x0065A378): read back from a placeable, whose slot stores it as given (0x00750F70).
#[test]
fn set_max_health_0x0065a330_passes_the_low_sixteen_bits_sign_extended() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for (given, kept) in [
        (65536 + 20, 20),
        (32767, 32767),
        (32768, -32768),
        (65535, -1),
        (-65536 - 3, -3),
    ] {
        call(&mut w, c, SET_MAX_HEALTH, &[O(p), I(given)]);
        assert_eq!(
            call(&mut w, c, DEPRECATED_GET_MAX_HEALTH, &[O(p)]),
            [I(kept)],
            "given {given}"
        );
    }
}

/// `ScriptCommand::SETMAXHEALTH` (0x0065A330) on a creature is `CCCreature::SetHealth` (0x006AB5B0): the health's
/// current set within its minimum and its total (the depletable's SetCurrent, 0x0079C8D0), the base and the total as
/// they were; the integer's low 16 bits (the MOVSX at 0x0065A378), on a creature too.
#[test]
fn set_max_health_0x0065a330_sets_a_creatures_current_health_within_its_total() {
    let mut w = World::default();
    let c = creature(&mut w);
    call(
        &mut w,
        c,
        SET_CREATURE_PROPERTY,
        &[O(c), I(HEALTH), F(50.0), I(BASE.number())],
    );
    for (given, current) in [(30, 30), (80, 50), (50, 50), (-5, 0), (1, 1), (65536 + 20, 20)] {
        call(&mut w, c, SET_MAX_HEALTH, &[O(c), I(given)]);
        assert_eq!(call(&mut w, c, GET_HEALTH, &[O(c)]), [I(current)], "given {given}");
        assert_eq!(
            call(&mut w, c, DEPRECATED_GET_MAX_HEALTH, &[O(c)]),
            [I(50)],
            "the maximum, given {given}"
        );
        assert_eq!(
            w.properties(c).map(|o| o.value(HEALTH, BASE)),
            Some(50.0),
            "the base, given {given}"
        );
    }
}

/// A creature for the `CCCreature::SetHealth` tests, its health's base given (the built-in property rows).
fn health_based(w: &mut World, base: f32) -> u32 {
    let c = creature(w);
    call(
        w,
        c,
        SET_CREATURE_PROPERTY,
        &[O(c), I(HEALTH), F(base), I(BASE.number())],
    );
    c
}

/// The creature's health property's value of the kind given.
fn health_value(w: &World, c: u32, kind: crate::world::properties::PropertyValue) -> f32 {
    w.properties(c).unwrap().value(HEALTH, kind)
}

/// `CCCreature::SetHealth` (0x006AB5B0): the value, made a float (FILD at 0x006AB5C2), is the health's current through
/// its own SetCurrent (slot +0x2C, 0x006AB612), the depletable's SetCurrent (0x0079C8D0): within the total it is stored
/// as given, and GetHealth reads it back; a value above the total is held to the total, a negative value to the minimum
/// (+0x78), 0; an immortal creature's minimum is 1 (`Engine_SetImmortal`), so 0 and below are held to 1.
#[test]
fn set_health_0x006ab5b0_stores_the_value_within_the_minimum_and_the_total() {
    // (immortal, value, the current after)
    #[rustfmt::skip]
    let rows = [
        (false, 30, 30.0), (false, 1, 1.0), (false, 50, 50.0), (false, 0, 0.0), (false, 17, 17.0),
        (false, 51, 50.0), (false, 80, 50.0), (false, 32767, 50.0),
        (false, -1, 0.0), (false, -5, 0.0), (false, -32768, 0.0),
        (true, 0, 1.0), (true, -10, 1.0), (true, 1, 1.0), (true, 12, 12.0),
    ];
    for (immortal, value, current) in rows {
        let mut w = World::default();
        let c = health_based(&mut w, 50.0);
        if immortal {
            w.properties_mut(c).unwrap().set_minimum_current(HEALTH, 1.0);
        }
        life::set_health(&mut w, c, 20);
        life::set_health(&mut w, c, value);
        assert_eq!(
            health_value(&w, c, CURRENT),
            current,
            "immortal {immortal}, value {value}"
        );
        assert_eq!(
            w.health_of(c),
            current as i32,
            "GetHealth, immortal {immortal}, value {value}"
        );
    }
}

/// `CCCreature::SetHealth` (0x006AB5B0) calls the property's slot +0x2C alone (0x006AB612): its base, modifier and
/// total (the maximum) stay as they were, whatever the value.
#[test]
fn set_health_0x006ab5b0_leaves_the_base_modifier_and_total() {
    let mut w = World::default();
    let c = health_based(&mut w, 50.0);
    call(
        &mut w,
        c,
        SET_CREATURE_PROPERTY,
        &[O(c), I(HEALTH), F(5.0), I(crate::world::properties::MODIFIER.number())],
    );
    let total = health_value(&w, c, crate::world::properties::TOTAL);
    for value in [10, 0, 100, -3] {
        life::set_health(&mut w, c, value);
        assert_eq!(
            health_value(&w, c, crate::world::properties::BASE),
            50.0,
            "base, value {value}"
        );
        assert_eq!(
            health_value(&w, c, crate::world::properties::MODIFIER),
            5.0,
            "modifier, value {value}"
        );
        assert_eq!(
            health_value(&w, c, crate::world::properties::TOTAL),
            total,
            "total, value {value}"
        );
    }
}

/// `CCCreature::SetHealth` (0x006AB5B0) raises no health change (no CCCreatureStats::SetCurrent, no
/// NotifyPropertyChanged): health set to 0 applies no death effect, and set above 0 again on a creature holding one
/// does not take it away.
#[test]
fn set_health_0x006ab5b0_raises_no_health_change_so_zero_is_no_death() {
    let mut w = World::default();
    let c = health_based(&mut w, 50.0);
    life::set_health(&mut w, c, 20);
    life::set_health(&mut w, c, 0);
    assert_eq!(w.health_of(c), 0);
    assert!(w.effects(c).unwrap().is_empty(), "no death effect");
    let death = crate::game::effects::EffectData {
        duration_type: 6,
        ..Default::default()
    };
    w.effects_mut(c).unwrap().push(death);
    life::set_health(&mut w, c, 30);
    assert_eq!(w.health_of(c), 30);
    assert_eq!(w.effects(c).unwrap().len(), 1, "no revive: the death effect stays");
}

/// `ScriptCommand::SETMAXHEALTH` (0x0065A330) on a placeable is `CCPlaceable::SetMaxHealth` (0x00750F70): one store of
/// the maximum (+0x670), replaced by each call; the health (+0x66C) is not touched, a maximum below it included.
#[test]
fn set_max_health_0x0065a330_stores_a_placeables_maximum_and_leaves_its_health() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    if let Some(h) = w.placeable_mut(p) {
        h.durability.health = 40;
    }
    for maximum in [70, 10, 0, -4] {
        call(&mut w, c, SET_MAX_HEALTH, &[O(p), I(maximum)]);
        assert_eq!(call(&mut w, c, DEPRECATED_GET_MAX_HEALTH, &[O(p)]), [I(maximum)]);
        assert_eq!(
            call(&mut w, c, GET_HEALTH, &[O(p)]),
            [I(40)],
            "the health, maximum {maximum}"
        );
    }
    assert!(w.properties(p).unwrap().is_empty(), "no creature property made");
}

/// `ScriptCommand::SETMAXHEALTH` (0x0065A330) on any other kind of object calls the plain CCObject's slot +0x12C,
/// `Stub::NoOp_4` (0x00455850, a bare `RET 0x4`): nothing is kept, and its health and maximum read as before.
#[test]
fn set_max_health_0x0065a330_does_nothing_to_an_object_that_is_no_creature_or_placeable() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    for (kind, health) in [
        (ObjectType::Item, -1),
        (ObjectType::Trigger, -1),
        (ObjectType::Waypoint, 1),
    ] {
        let o = w.add(kind, "o", "o", area, Vec3::ZERO);
        call(&mut w, c, SET_MAX_HEALTH, &[O(o), I(5)]);
        assert_eq!(call(&mut w, c, GET_HEALTH, &[O(o)]), [I(health)], "{kind:?}");
        assert_eq!(call(&mut w, c, DEPRECATED_GET_MAX_HEALTH, &[O(o)]), [I(-1)], "{kind:?}");
        assert!(w.properties(o).unwrap().is_empty(), "{kind:?}");
        assert!(
            !w.placeable(o).map(|h| h.durability.max_health).is_some_and(|v| v != 0),
            "{kind:?}"
        );
    }
}

/// `ScriptCommand::SETMAXHEALTH` (0x0065A330) with an id that names no object (`GetObjectById` null, the JZ at
/// 0x0065A376) writes nothing and still completes: the objects that are there keep their health and maximum.
#[test]
fn set_max_health_0x0065a330_of_no_object_writes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    call(
        &mut w,
        c,
        SET_CREATURE_PROPERTY,
        &[O(c), I(HEALTH), F(50.0), I(BASE.number())],
    );
    call(&mut w, c, SET_MAX_HEALTH, &[O(c), I(30)]);
    call(&mut w, c, SET_MAX_HEALTH, &[O(p), I(70)]);
    assert!(call(&mut w, c, SET_MAX_HEALTH, &[O(OBJECT_INVALID), I(9)]).is_empty());
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(c)]), [I(30)]);
    assert_eq!(call(&mut w, c, DEPRECATED_GET_MAX_HEALTH, &[O(c)]), [I(50)]);
    assert_eq!(call(&mut w, c, DEPRECATED_GET_MAX_HEALTH, &[O(p)]), [I(70)]);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(p)]), [I(0)]);
}

/// GetHealth (0x0065A1E0): a creature's slot +0x120 (0x0065A21E) answers its health's current truncated toward
/// zero; with none stored, the properties' default 1. It pops its one object (0x0065A1EB) and pushes one int
/// (0x0065A229): the stack holds the answer alone.
#[test]
fn get_health_of_a_creature_is_its_current_truncated() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(c)]), [I(1)]);
    w.properties_mut(c).unwrap().store(HEALTH, BASE, 50.0);
    w.properties_mut(c).unwrap().store(HEALTH, CURRENT, 7.9);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(c)]), [I(7)]);
    w.properties_mut(c).unwrap().store(HEALTH, CURRENT, 0.4);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(c)]), [I(0)]);
}

/// GetHealth (0x0065A1E0): the slot +0x120 of each other kind: a placeable its health (+0x66C, 0 unset, not its
/// maximum), a waypoint 1, an item or a trigger the plain object's -1; an id naming no object keeps the handler's -1
/// (`OR ESI, 0xffffffff` at 0x0065A208, GetObjectById's null at 0x0065A212).
#[test]
fn get_health_of_other_kinds_is_their_slot() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let wp = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(p)]), [I(0)]);
    call(&mut w, c, SET_MAX_HEALTH, &[O(p), I(70)]);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(p)]), [I(0)]);
    w.placeable_mut(p).unwrap().durability.health = 30;
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(p)]), [I(30)]);
    for (o, health) in [(wp, 1), (item, -1), (trigger, -1), (OBJECT_INVALID, -1), (c + 1000, -1)] {
        assert_eq!(call(&mut w, c, GET_HEALTH, &[O(o)]), [I(health)], "object {o}");
    }
}

/// GetHealth (0x0065A1E0): a failed object pop answers -0x27F (0x0065A1F4) before anything is pushed: the script
/// aborts with an error.
#[test]
fn get_health_with_no_object_to_pop_aborts() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert!(run(&mut w, c, None, GET_HEALTH, &[I(5)], 1).is_err());
}

/// IsDead 0x0065A3A0 of a creature: its current health truncated to an int at or below 0 (0x00695300's SETLE on slot
/// +0x120); 0.4 is dead, a negative health too, 12 is alive; one nothing has given health has the default, alive.
#[test]
fn is_dead_0x0065a3a0_of_a_creature_is_its_truncated_health_at_or_below_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(call(&mut w, c, IS_DEAD, &[O(c)]), [I(0)], "no health set");
    w.properties_mut(c).unwrap().store(HEALTH, BASE, 50.0);
    for (health, dead) in [(0.4, 1), (0.0, 1), (-3.0, 1), (1.0, 0), (12.0, 0)] {
        w.properties_mut(c).unwrap().store(HEALTH, CURRENT, health);
        assert_eq!(call(&mut w, c, IS_DEAD, &[O(c)]), [I(dead)], "health {health}");
    }
}

/// IsDead 0x0065A3A0 of another object is its slot +0x120 at or below 0: a placeable its health (0 with none set,
/// dead), a waypoint's 1 never dead, any other kind's -1 (an item, a trigger) dead; an id that is no object leaves 0
/// (GetObjectById's null, 0x0065A3D1).
#[test]
fn is_dead_0x0065a3a0_of_another_object_is_its_slot_at_or_below_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for (health, dead) in [(None, 1), (Some(30), 0), (Some(-2), 1)] {
        if let Some(health) = health {
            w.placeable_mut(p).unwrap().durability.health = health;
        }
        assert_eq!(
            call(&mut w, c, IS_DEAD, &[O(p)]),
            [I(dead)],
            "a placeable of health {health:?}"
        );
    }
    for (kind, dead) in [
        (ObjectType::Waypoint, 0),
        (ObjectType::Item, 1),
        (ObjectType::Trigger, 1),
    ] {
        let o = w.add(kind, "o", "o", area, Vec3::ZERO);
        assert_eq!(call(&mut w, c, IS_DEAD, &[O(o)]), [I(dead)], "{kind:?}");
    }
    for o in [OBJECT_INVALID, 0x7FFF_0000] {
        assert_eq!(call(&mut w, c, IS_DEAD, &[O(o)]), [I(0)], "no object {o:#x}");
    }
    // The world's own reads agree: the living creature is not dead; an item is no dead creature, but dead by its slot.
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    assert!(!w.creature_dead(c) && !w.creature_dead(item) && w.is_dead(item));
}

/// SetDead has no handler in the exe: the calling script aborts (-642), as for 649 and 650.
#[test]
fn set_dead_aborts_the_script() {
    let mut w = World::default();
    let c = creature(&mut w);
    let error = run(&mut w, c, None, SET_DEAD, &[O(c), I(1)], 2).unwrap_err();
    assert!(error.what.contains("-642"), "{error}");
}

/// `SetCurrentHealth` (0x006A7DD0) writes the int value, made a float (FILD at 0x006A7DE6), as property 7's current;
/// the base stays as it is, and a creature still above 0 gets no death effect.
#[test]
fn set_current_health_0x006a7dd0_writes_the_current_health() {
    use crate::world::properties::BASE;
    let (mut w, c) = set_modifier_world();
    write(&mut w, c, HEALTH, Write::SetCurrent, 30.0);
    assert_eq!(current(&mut w, c, HEALTH), 30.0);
    assert_eq!(w.health_of(c), 30);
    assert_eq!(
        life::property(&mut w, &crate::game::NoTables, c, HEALTH, BASE),
        Some(50.0)
    );
    assert_eq!(death_effects(&w, c), 0);
}

/// No stats (`SmartData::Attribute::Get` 0, `JZ` at 0x006A7DE0): nothing is written and nothing notified. An object
/// that is not there writes nothing, and the creature beside it keeps its health.
#[test]
fn set_current_health_0x006a7dd0_without_stats_does_nothing() {
    let (mut w, c) = set_modifier_world();
    write(&mut w, OBJECT_INVALID, HEALTH, Write::SetCurrent, 0.0);
    assert_eq!(w.health_of(c), 50);
    assert_eq!(death_effects(&w, c), 0);
}

/// `ScriptCommand::SETMAXHEALTH` 0x0065A330 on a creature is `CCCreature::SetHealth` 0x006AB5B0: the health
/// property's own `SetCurrent` (slot +0x2C, 0x0079C8D0), not `CCCreatureStats::SetCurrent` 0x0071B320, so
/// `NotifyPropertyChanged` does not run and a health set to 0 is no death (no death effect); `SetCreatureProperty`
/// (0x00669890), which does notify with its flag 1, kills.
#[test]
fn set_max_health_0x0065a330_does_not_notify_a_health_change_as_set_creature_property_does() {
    use crate::scripting::commands::names::{SET_CREATURE_PROPERTY, SET_MAX_HEALTH};
    use crate::scripting::value::Value::{Float, Int, Object};
    use crate::test_support::{creature, set_health, world};
    /// Fixture: `PROPERTY_VALUE_CURRENT`, the value kind of a depletable's current.
    const CURRENT: crate::world::properties::PropertyValue = crate::world::properties::CURRENT;
    /// Fixture: the health before, and where the two creatures stand.
    const HEALTH_BEFORE: f32 = 25.0;
    const QUIET_AT: Vec3 = Vec3::new(1.0, 0.0, 0.0);
    const KILLED_AT: Vec3 = Vec3::new(2.0, 0.0, 0.0);
    let (mut w, area) = world();
    let hero = w.hero();
    let quiet = creature(&mut w, area, 0, QUIET_AT);
    set_health(&mut w, quiet, HEALTH_BEFORE);
    call(&mut w, hero, SET_MAX_HEALTH, &[Object(quiet), Int(0)]);
    assert_eq!(w.health_of(quiet), 0);
    assert!(
        w.effects(quiet).unwrap().is_empty(),
        "no OnHealthChanged: no death effect"
    );
    let killed = creature(&mut w, area, 0, KILLED_AT);
    set_health(&mut w, killed, HEALTH_BEFORE);
    call(
        &mut w,
        hero,
        SET_CREATURE_PROPERTY,
        &[
            Object(killed),
            Int(crate::game::combat::HEALTH),
            Float(0.0),
            Int(CURRENT.number()),
        ],
    );
    assert_eq!(w.health_of(killed), 0);
    assert!(
        !w.effects(killed).unwrap().is_empty(),
        "SetCreatureProperty notifies: the death effect"
    );
}
