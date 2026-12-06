//! Tests of a creature's property writes: the modifiers, the current, and the notifications they raise.

use super::*;

/// `CCCreatureStats::NotifyPropertyChanged` (0x00719A00) returns at once with no creature behind the stats (stats+0x5C,
/// `TEST ECX, ECX; JZ` at 0x00719A03): a placeable's property 8 falling from above 0 to 0 raises no MANA_STAM_DEPLETED,
/// and its health written to 0 gets no death effect.
#[test]
fn notify_property_changed_0x00719a00_of_a_non_creature_notifies_nothing() {
    use crate::world::properties::{BASE, CURRENT};
    let (mut w, c) = mana_world(true);
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let props = w.properties_mut(p).unwrap();
    props.store(MANA_STAMINA, BASE, 30.0);
    props.store(MANA_STAMINA, CURRENT, 0.0);
    props.store(HEALTH, BASE, 50.0);
    props.store(HEALTH, CURRENT, 50.0);
    life::mana_changed(&mut w, &crate::game::NoTables, p, MANA_STAMINA, 10.0);
    assert!(depleted_creators(&mut w, p).is_empty());
    life::set_property(
        &mut crate::scripting::delivery::functions(&mut w).game,
        p,
        HEALTH,
        CURRENT,
        0.0,
    );
    assert_eq!(death_effects(&w, p), 0);
}

/// `CCCreatureStats::NotifyPropertyChanged` (0x00719A00): property 7 goes to `OnHealthChanged` (0x006BC4B0) with the
/// writer's flag (0x00719A25-0x00719A32). `SetCreatureProperty`'s flag 1 kills with a death effect; an update with flag
/// 0 takes the health to 0 without one.
#[test]
fn notify_property_changed_0x00719a00_hands_health_its_flag() {
    // (an update with the flag 0, else a set with the flag 1; the death effects after)
    for (update, effects) in [(true, 0), (false, 1)] {
        let mut w = World::default();
        let c = creature(&mut w);
        set_property(&mut w, c, HEALTH, BASE, 50.0);
        set_property(&mut w, c, HEALTH, CURRENT, 50.0);
        if update {
            life::update_property(
                &mut crate::scripting::delivery::functions(&mut w).game,
                c,
                HEALTH,
                CURRENT,
                -100.0,
            );
        } else {
            set_property(&mut w, c, HEALTH, CURRENT, 0.0);
        }
        assert!(w.creature_dead(c), "update {update}");
        assert_eq!(death_effects(&w, c), effects, "update {update}");
    }
}

/// `CCCreatureStats::NotifyPropertyChanged` (0x00719A00): property 8 goes to `OnManaStaminaChanged` (0x006AFB90) with
/// the old value (0x00719A10-0x00719A1D): an update taking a creature's current from above 0 to 0 raises
/// MANA_STAM_DEPLETED once.
#[test]
fn notify_property_changed_0x00719a00_hands_mana_its_old_value() {
    let (mut w, c) = mana_world(true);
    set_property(&mut w, c, MANA_STAMINA, CURRENT, 30.0);
    assert!(depleted_creators(&mut w, c).is_empty());
    life::update_property(
        &mut crate::scripting::delivery::functions(&mut w).game,
        c,
        MANA_STAMINA,
        crate::world::properties::CURRENT,
        -30.0,
    );
    assert_eq!(depleted_creators(&mut w, c), [c]);
}

/// `CCCreatureStats::NotifyPropertyChanged` (0x00719A00): a property neither 7 nor 8 notifies nothing (`SUB EAX, 1;
/// JNZ` at 0x00719A13): with the mana and health currents already at 0, a write of another property raises no
/// MANA_STAM_DEPLETED and applies no death effect.
#[test]
fn notify_property_changed_0x00719a00_of_another_property_notifies_nothing() {
    use crate::world::properties::{BASE, CURRENT};
    let (mut w, c) = mana_world(true);
    let props = w.properties_mut(c).unwrap();
    props.store(MANA_STAMINA, CURRENT, 0.0);
    props.store(HEALTH, BASE, 50.0);
    props.store(HEALTH, CURRENT, 0.0);
    life::set_property(&mut crate::scripting::delivery::functions(&mut w).game, c, 1, BASE, 0.0);
    life::mana_changed(&mut w, &crate::game::NoTables, c, 1, 10.0);
    assert!(depleted_creators(&mut w, c).is_empty());
    assert_eq!(death_effects(&w, c), 0);
}

/// A write taking a creature's health from above 0 to 0 notifies `OnHealthChanged` (0x006BC4B0) with the health from
/// before it and the writer's flag 1: the creature dies with a death effect.
/// - `SetModifier` 0x0071B280: the health read before the write (GetCurrent, 0x0071B292) is handed to
///   `NotifyPropertyChanged(7, old, 1)` (0x0071B2BB).
/// - `AddModifier` 0x0071B2D0: the health read before the add (GetCurrent 0x0071B2E2) is handed to
///   `NotifyPropertyChanged(7, old, flag)` (0x0071B30B), `UpdateCreatureProperty`'s flag 1.
/// - `SetCurrentHealth` (0x006A7DD0): `SetCurrent` (0x0071B320) hands the health from before the write to
///   `NotifyPropertyChanged` (0x0071B35B) with the caller's flag (`death_hold`, 0x006BE769 `PUSH 0x1; PUSH 0x0`).
/// - `UpdateCreatureProperty` (0x006699C0): both kinds notify with the flag 1 (`PUSH 1` at 0x00669A61 and 0x00669A87),
///   by the current and by the modifier alike.
#[test]
fn a_write_taking_health_to_zero_kills_with_a_death_effect() {
    for (how, value) in [
        (Write::SetModifier, -50.0),
        (Write::AddModifier(true), -50.0),
        (Write::SetCurrent, 0.0),
        (Write::Update(CURRENT), -50.0),
        (Write::Update(MODIFIER), -50.0),
    ] {
        let (mut w, c) = set_modifier_world();
        write(&mut w, c, HEALTH, how, value);
        assert_eq!(current(&mut w, c, HEALTH), 0.0, "{how:?}");
        assert!(w.creature_dead(c), "{how:?}");
        assert_eq!(death_effects(&w, c), 1, "{how:?}");
        assert_eq!(call(&mut w, c, HAS_DEATH_EFFECT, &[O(c), I(0)]), [I(1)], "{how:?}");
    }
}

/// `AddModifier` (0x0071B2FF-0x0071B303) and `AddToCurrent` (0x0071B3A3) hand their caller's flag to
/// `NotifyPropertyChanged`: with the engine's flag 0, health taken to 0 leaves the creature dead, but `OnHealthChanged`
/// (0x006BC4F7) applies no death effect.
#[test]
fn a_write_with_the_flag_0_kills_without_a_death_effect() {
    for how in [Write::AddModifier(false), Write::AddToCurrent(false)] {
        let (mut w, c) = set_modifier_world();
        write(&mut w, c, HEALTH, how, -50.0);
        assert!(w.creature_dead(c), "{how:?}");
        assert_eq!(death_effects(&w, c), 0, "{how:?}");
    }
}

/// `OnHealthChanged` (0x006BC4B0, FCOM at 0x006BC4D2) compares the old health as the float the writer read
/// (`SetModifier`, `AddModifier`; `AddToCurrent`'s FSTP at 0x0071B387) against the new health as an int (slot 0x120): a
/// creature at 0.5 is alive before the write and reads 0 after it, so even a write that leaves its current where it is
/// kills it, as does 0.5 falling to 0.3.
#[test]
fn a_write_compares_the_old_health_as_a_float() {
    // (writer, value, the current after where asserted exactly)
    for (how, value, after) in [
        (Write::SetModifier, 0.0, Some(0.5)),
        (Write::SetModifier, -49.7, None),
        (Write::AddModifier(true), 0.0, Some(0.5)),
        (Write::AddToCurrent(true), 0.0, None),
    ] {
        let (mut w, c) = set_modifier_world();
        w.properties_mut(c).unwrap().store(HEALTH, CURRENT, 0.5);
        write(&mut w, c, HEALTH, how, value);
        let now = current(&mut w, c, HEALTH);
        assert!(now > 0.0, "{how:?} {value}");
        if let Some(after) = after {
            assert_eq!(now, after, "{how:?} {value}");
        }
        assert_eq!(death_effects(&w, c), 1, "{how:?} {value}");
    }
}

/// A write notifies property 8 with the mana or stamina from before it (`NotifyPropertyChanged(8, old, flag)`:
/// `SetModifier` at 0x0071B2BB, `AddModifier`, `AddToCurrent`): one taking it from above 0 to 0 raises
/// MANA_STAM_DEPLETED once (`OnManaStaminaChanged` 0x006AFB90); one leaving it above 0 raises nothing.
#[test]
fn a_write_taking_mana_to_zero_raises_depleted() {
    // (writer, a first write leaving it above 0, a second taking it to 0)
    for (how, first, second) in [
        (Write::SetModifier, -10.0, -30.0),
        (Write::AddModifier(false), -10.0, -20.0),
        (Write::AddToCurrent(false), -10.0, -20.0),
    ] {
        let (mut w, c) = set_modifier_world();
        write(&mut w, c, MANA_STAMINA, how, first);
        assert!(depleted_creators(&mut w, c).is_empty(), "{how:?}");
        write(&mut w, c, MANA_STAMINA, how, second);
        assert_eq!(current(&mut w, c, MANA_STAMINA), 0.0, "{how:?}");
        assert_eq!(depleted_creators(&mut w, c), [c], "{how:?}");
    }
}

/// A writer notifies the property it wrote, and `NotifyPropertyChanged` (0x00719A0B-0x00719A13) handles only 7 and 8: a
/// write of another property (`SetModifier` 0x0071B280, `AddModifier` 0x0071B2D0, `AddToCurrent` 0x0071B370 at
/// 0x0071B3AB) neither kills a creature at 0.5 health, which would die were health notified, nor raises
/// MANA_STAM_DEPLETED. `AddToCurrent` of an attribute, which keeps no current, stores nothing (`AddCurrent`).
#[test]
fn a_write_of_another_property_notifies_neither_health_nor_mana() {
    for how in [Write::SetModifier, Write::AddModifier(true), Write::AddToCurrent(true)] {
        let (mut w, c) = set_modifier_world();
        w.properties_mut(c).unwrap().store(HEALTH, CURRENT, 0.5);
        write(&mut w, c, SET_MODIFIER_OTHER, how, 5.0);
        match how {
            Write::SetModifier => assert_eq!(
                life::property(&mut w, &crate::game::NoTables, c, SET_MODIFIER_OTHER, MODIFIER),
                Some(5.0)
            ),
            Write::AddToCurrent(_) => assert_eq!(
                w.property(c, SET_MODIFIER_OTHER, CURRENT),
                -1.0,
                "an attribute keeps no current"
            ),
            _ => {}
        }
        assert_eq!(death_effects(&w, c), 0, "{how:?}");
        assert!(depleted_creators(&mut w, c).is_empty(), "{how:?}");
    }
}

/// `AddToCurrent` (0x0071B370) and `SetCurrentHealth` (0x006A7DD0) hand `NotifyPropertyChanged` the current read
/// before the write (the add's 0x0071B382, notified at 0x0071B3AB; `GetCurrent` at 0x0071B332 before `SetCurrent` at
/// 0x0071B346): health taken from 50 to 0 is a death, one death effect; a further write at 0 is no new death; one back
/// above 0 with the flag 1 revives, the death effect removed.
#[test]
fn a_write_notifies_with_the_health_from_before() {
    // (writer, its values: to 0, again at 0, back to 20)
    for (how, values) in [
        (Write::AddToCurrent(true), [-50.0, -10.0, 20.0]),
        (Write::SetCurrent, [0.0, 0.0, 20.0]),
    ] {
        let (mut w, c) = set_modifier_world();
        write(&mut w, c, HEALTH, how, values[0]);
        assert!(w.creature_dead(c), "{how:?}");
        assert_eq!(death_effects(&w, c), 1, "{how:?}");
        write(&mut w, c, HEALTH, how, values[1]);
        assert_eq!(
            death_effects(&w, c),
            1,
            "{how:?}: dead before the write, no death again"
        );
        write(&mut w, c, HEALTH, how, values[2]);
        assert_eq!(w.health_of(c), 20, "{how:?}");
        assert!(!w.creature_dead(c), "{how:?}");
        assert_eq!(
            death_effects(&w, c),
            0,
            "{how:?}: revived with the flag 1, the death effect removed"
        );
    }
}

/// `CCCreatureStats::SetModifier` 0x0071B280 writes the modifier through `CreatureProperties::SetModifier`
/// (0x0071B2A6), and a depletable's current is then kept within its new total.
#[test]
fn set_modifier_0x0071b280_writes_the_modifier_and_keeps_the_current_within_the_total() {
    use crate::world::properties::{MODIFIER, TOTAL};
    let (mut w, c) = set_modifier_world();
    write(&mut w, c, HEALTH, Write::SetModifier, -20.0);
    let f = crate::scripting::delivery::functions(&mut w);
    assert_eq!(
        life::property(f.game.world, f.game.tables(), c, HEALTH, MODIFIER),
        Some(-20.0)
    );
    assert_eq!(
        life::property(f.game.world, f.game.tables(), c, HEALTH, TOTAL),
        Some(30.0)
    );
    assert_eq!(current(&mut w, c, HEALTH), 30.0);
    assert_eq!(death_effects(&w, c), 0);
}

/// `CCCreatureStats::SetModifier` 0x0071B280 never raises a health from 0: a depletable's current is only clamped down
/// to its total. So a dead creature's health old value is 0, its new one 0, and `OnHealthChanged` (0x006BC4B0) goes
/// down neither branch: no death effect is added and the creature stays dead.
#[test]
fn set_modifier_0x0071b280_leaves_a_dead_creature_dead_without_another_death() {
    let (mut w, c) = set_modifier_world();
    w.properties_mut(c)
        .unwrap()
        .store(HEALTH, crate::world::properties::CURRENT, 0.0);
    write(&mut w, c, HEALTH, Write::SetModifier, 100.0);
    assert_eq!(current(&mut w, c, HEALTH), 0.0);
    assert!(w.creature_dead(c));
    assert_eq!(death_effects(&w, c), 0);
}

/// `CCCreatureStats::AddModifier` 0x0071B2D0 adds to the modifier (`CreatureProperties::AddModifier` 0x0071B2F6), so
/// two adds accumulate, and a depletable's current is kept within its new total.
#[test]
fn add_modifier_0x0071b2d0_accumulates_and_keeps_the_current_within_the_total() {
    use crate::world::properties::{MODIFIER, TOTAL};
    let (mut w, c) = set_modifier_world();
    write(&mut w, c, HEALTH, Write::AddModifier(true), -10.0);
    write(&mut w, c, HEALTH, Write::AddModifier(true), -15.0);
    let f = crate::scripting::delivery::functions(&mut w);
    assert_eq!(
        life::property(f.game.world, f.game.tables(), c, HEALTH, MODIFIER),
        Some(-25.0)
    );
    assert_eq!(
        life::property(f.game.world, f.game.tables(), c, HEALTH, TOTAL),
        Some(25.0)
    );
    assert_eq!(current(&mut w, c, HEALTH), 25.0);
    assert_eq!(death_effects(&w, c), 0);
}

/// `CCCreatureStats::AddModifier` 0x0071B2D0 on a non-creature: `NotifyPropertyChanged` returns with no creature behind
/// the stats (0x00719A03). A placeable's health and mana taken to 0 by an add get no death effect and raise nothing.
#[test]
fn add_modifier_0x0071b2d0_of_a_non_creature_notifies_nothing() {
    use crate::world::properties::{BASE, CURRENT};
    let (mut w, c) = set_modifier_world();
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let props = w.properties_mut(p).unwrap();
    props.store(HEALTH, BASE, 50.0);
    props.store(HEALTH, CURRENT, 50.0);
    props.store(MANA_STAMINA, BASE, 30.0);
    props.store(MANA_STAMINA, CURRENT, 30.0);
    write(&mut w, p, HEALTH, Write::AddModifier(true), -50.0);
    write(&mut w, p, MANA_STAMINA, Write::AddModifier(true), -30.0);
    assert_eq!(current(&mut w, p, HEALTH), 0.0);
    assert_eq!(current(&mut w, p, MANA_STAMINA), 0.0);
    assert_eq!(death_effects(&w, p), 0);
    assert!(depleted_creators(&mut w, p).is_empty());
}

/// `CCCreatureStats::AddToCurrent` 0x0071B370 adds the value to the current (`CreatureProperties::AddCurrent`
/// 0x0071A710 at 0x0071B396): two adds accumulate, the sum is kept within 0 and the total, and the base and modifier
/// stay.
#[test]
fn add_to_current_0x0071b370_adds_to_the_current_within_the_total() {
    use crate::world::properties::{BASE, MODIFIER};
    let (mut w, c) = set_modifier_world();
    write(&mut w, c, HEALTH, Write::AddToCurrent(true), -15.0);
    write(&mut w, c, HEALTH, Write::AddToCurrent(true), -5.0);
    assert_eq!(current(&mut w, c, HEALTH), 30.0);
    write(&mut w, c, HEALTH, Write::AddToCurrent(true), 100.0);
    assert_eq!(current(&mut w, c, HEALTH), 50.0, "held at the total");
    write(&mut w, c, MANA_STAMINA, Write::AddToCurrent(true), -100.0);
    assert_eq!(current(&mut w, c, MANA_STAMINA), 0.0, "held at 0");
    let f = crate::scripting::delivery::functions(&mut w);
    assert_eq!(
        life::property(f.game.world, f.game.tables(), c, HEALTH, BASE),
        Some(50.0)
    );
    assert_eq!(
        life::property(f.game.world, f.game.tables(), c, HEALTH, MODIFIER).unwrap_or(0.0),
        0.0
    );
}

/// `UpdateCreatureProperty` (0x006699C0) calls `AddModifier` only for kind 4 and `AddToCurrent` only for kind 3; any
/// other kind returns at 0x00669A57 without a write or a notification. A creature at 0.5 health is not killed by an
/// update of its base, its total or a kind past 4, and nothing moves.
#[test]
fn update_creature_property_0x006699c0_of_another_kind_neither_writes_nor_notifies() {
    use crate::world::properties::{BASE, CURRENT, MODIFIER, TOTAL};
    let (mut w, c) = set_modifier_world();
    w.properties_mut(c).unwrap().store(HEALTH, CURRENT, 0.5);
    for kind in [BASE.number(), TOTAL.number(), 0, 5] {
        call(
            &mut w,
            c,
            UPDATE_CREATURE_PROPERTY,
            &[O(c), I(HEALTH), F(-10.0), I(kind)],
        );
    }
    let f = crate::scripting::delivery::functions(&mut w);
    assert_eq!(
        life::property(f.game.world, f.game.tables(), c, HEALTH, BASE),
        Some(50.0)
    );
    assert_eq!(
        life::property(f.game.world, f.game.tables(), c, HEALTH, MODIFIER).unwrap_or(0.0),
        0.0
    );
    assert_eq!(current(&mut w, c, HEALTH), 0.5);
    assert_eq!(death_effects(&w, c), 0);
}

/// The pops are object, property, delta, kind (0x006699CE to 0x00669A1C), and nothing is pushed (0x00669A9D): the
/// property named second is the one changed, by the float third, and the stack is left empty.
#[test]
fn update_creature_property_0x006699c0_pops_its_four_arguments_in_order_and_pushes_nothing() {
    let (mut w, c) = set_modifier_world();
    let stack = call(
        &mut w,
        c,
        UPDATE_CREATURE_PROPERTY,
        &[O(c), I(MANA_STAMINA), F(-7.0), I(CURRENT.number())],
    );
    assert!(stack.is_empty());
    assert_eq!(current(&mut w, c, MANA_STAMINA), 23.0);
    assert_eq!(current(&mut w, c, HEALTH), 50.0);
}

/// Kind 3 (`AddToCurrent` 0x0071B370, at 0x00669A97) adds the delta to the current; the base and modifier stay.
#[test]
fn update_creature_property_0x006699c0_kind_current_adds_to_the_current() {
    use crate::world::properties::{BASE, CURRENT, MODIFIER};
    let (mut w, c) = set_modifier_world();
    call(
        &mut w,
        c,
        UPDATE_CREATURE_PROPERTY,
        &[O(c), I(HEALTH), F(-20.0), I(CURRENT.number())],
    );
    assert_eq!(current(&mut w, c, HEALTH), 30.0);
    let f = crate::scripting::delivery::functions(&mut w);
    assert_eq!(
        life::property(f.game.world, f.game.tables(), c, HEALTH, BASE),
        Some(50.0)
    );
    assert_eq!(
        life::property(f.game.world, f.game.tables(), c, HEALTH, MODIFIER).unwrap_or(0.0),
        0.0
    );
}

/// Kind 4 (`AddModifier` 0x0071B2D0, at 0x00669A71) adds the delta to the modifier: two updates sum, and the total
/// falls.
#[test]
fn update_creature_property_0x006699c0_kind_modifier_adds_to_the_modifier() {
    use crate::world::properties::{BASE, MODIFIER, TOTAL};
    let (mut w, c) = set_modifier_world();
    call(
        &mut w,
        c,
        UPDATE_CREATURE_PROPERTY,
        &[O(c), I(HEALTH), F(-5.0), I(MODIFIER.number())],
    );
    call(
        &mut w,
        c,
        UPDATE_CREATURE_PROPERTY,
        &[O(c), I(HEALTH), F(-10.0), I(MODIFIER.number())],
    );
    let f = crate::scripting::delivery::functions(&mut w);
    assert_eq!(
        life::property(f.game.world, f.game.tables(), c, HEALTH, MODIFIER),
        Some(-15.0)
    );
    assert_eq!(
        life::property(f.game.world, f.game.tables(), c, HEALTH, BASE),
        Some(50.0)
    );
    assert_eq!(
        life::property(f.game.world, f.game.tables(), c, HEALTH, TOTAL),
        Some(35.0)
    );
}

/// Anything not a creature (`GetCreatureById` 0x005D58C0 null, 0x00669A37) is not updated, by either kind.
#[test]
fn update_creature_property_0x006699c0_leaves_anything_not_a_creature_alone() {
    use crate::world::properties::{BASE, CURRENT, MODIFIER};
    let (mut w, c) = set_modifier_world();
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let props = w.properties_mut(p).unwrap();
    props.store(HEALTH, BASE, 50.0);
    props.store(HEALTH, CURRENT, 50.0);
    call(
        &mut w,
        c,
        UPDATE_CREATURE_PROPERTY,
        &[O(p), I(HEALTH), F(-20.0), I(CURRENT.number())],
    );
    call(
        &mut w,
        c,
        UPDATE_CREATURE_PROPERTY,
        &[O(p), I(HEALTH), F(-20.0), I(MODIFIER.number())],
    );
    let props = w.properties(p).unwrap();
    assert_eq!(Some(&props.value(HEALTH, CURRENT)), Some(&50.0));
    assert_eq!(props.value(HEALTH, MODIFIER), 0.0);
}
