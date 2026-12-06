//! Tests of the weapon sets: the combat statistics read, the style and the switch.

use super::*;

/// GetWeaponStrengthModifier's case (0x2BD) in `ScriptCommand::GetWeaponCombatStat` (0x0066A3B0) gates its call to
/// `CCCreature::GetHandWeaponStrengthModifier` (0x006A8770) on `GetCreatureById(0xFFFFFFFF)`, a target it never popped
/// and so never finds: a creature with weapons in both hands answers the handler's default -0.1 (0x00B0839C) for
/// either hand, never the hand's StrengthModifier nor that function's 0.0.
#[test]
fn a_creature_holding_weapons_gets_the_default_strength_modifier_for_either_hand() {
    let mut w = World::default();
    let c = creature(&mut w);
    let main = item(&mut w, c, false);
    let off = item(&mut w, c, false);
    let o = w.holdings_mut(c).unwrap();
    o.inventory.retain(|&x| x != main && x != off);
    o.equipped.insert(crate::game::items::SLOT_MAIN, main);
    o.equipped.insert(crate::game::items::SLOT_OFFHAND, off);
    for hand in [0, 1, 2] {
        assert_eq!(
            call(&mut w, c, GET_WEAPON_STRENGTH_MODIFIER, &[O(c), I(hand)]),
            [F(-0.1)],
            "hand {hand}"
        );
    }
}

/// `ScriptCommand::GetWeaponCombatStat` (0x0066A3B0) by its cases: an attacker that is no creature (`GetCreatureById`
/// 0x005D58C0 answers none) keeps the handler's default, the float -0.1 (0x00B0839C) or the int -1 (EDI's, set at
/// 0x0066A3C8); a creature reaches the creature's own call, whose empty hand answers 0.
#[test]
fn get_weapon_combat_stat_0x0066a3b0_answers_by_case() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let d = w.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let i = item(&mut w, c, false);
    let none = OBJECT_INVALID;
    // (case, command, arguments, answer)
    let mut rows = Vec::new();
    for hand in [1, 0] {
        // GetWeaponAttackRating (0x2B5): no creature keeps -0.1 (the skip at 0x0066A43E); a creature's empty hand
        // answers `CCCreature::GetWeaponCombatRating`'s 0.0 (FLDZ at 0x006A8683).
        for o in [p, i, none] {
            rows.push((
                "attack rating, no creature",
                GET_WEAPON_ATTACK_RATING,
                vec![O(o), I(hand)],
                F(WEAPON_DEFAULT),
            ));
        }
        rows.push((
            "attack rating, an empty hand",
            GET_WEAPON_ATTACK_RATING,
            vec![O(c), I(hand)],
            F(0.0),
        ));
        // GetWeaponBaseDamage (699), an int (0x0066A486): a creature reaches `CCCreature::GetWeaponBaseDamage` (the
        // call at 0x0066A478), whose empty hand answers 0 (0x006A86FD).
        rows.push((
            "base damage, an empty hand",
            GET_WEAPON_BASE_DAMAGE,
            vec![O(c), I(hand)],
            I(0),
        ));
        // GetWeaponArmorPenetration (0x2BF): the attacker, the target (0x0066A4F7), the hand (0x0066A50B); two
        // creatures reach `CCCreature::GetHandWeaponArmourPenetration` (0x006A87E0), whose empty hand answers 0.0, the
        // creature itself a target as well as another.
        for target in [c, d] {
            let args = vec![O(c), O(target), I(hand)];
            rows.push((
                "armour penetration, two creatures",
                GET_WEAPON_ARMOR_PENETRATION,
                args,
                F(0.0),
            ));
        }
    }
    for o in [p, none] {
        // GetWeaponBaseDamage: -1 for no creature (the call skipped at 0x0066A46F).
        rows.push((
            "base damage, no creature",
            GET_WEAPON_BASE_DAMAGE,
            vec![O(o), I(1)],
            I(-1),
        ));
        // DEPRECATED_GetCreatureStrengthModifier (700, 0x0066A490): only the object popped; -1 for no creature.
        rows.push((
            "deprecated strength, no creature",
            DEPRECATED_GET_CREATURE_STRENGTH_MODIFIER,
            vec![O(o)],
            I(-1),
        ));
    }
    // DEPRECATED_GetCreatureStrengthModifier: 0 for a creature (its attribute at +0x7C4 set, 0x0066A4A3).
    rows.push((
        "deprecated strength, a creature",
        DEPRECATED_GET_CREATURE_STRENGTH_MODIFIER,
        vec![O(c)],
        I(0),
    ));
    // GetWeaponStrengthModifier (0x2BD): the target looked up at 0x0066A4D1 is handle -1, never found: -0.1 for all.
    for o in [c, p, none] {
        rows.push((
            "strength modifier",
            GET_WEAPON_STRENGTH_MODIFIER,
            vec![O(o), I(1)],
            F(WEAPON_DEFAULT),
        ));
    }
    // GetWeaponArmorPenetration: either side no creature (the tests at 0x0066A533 and 0x0066A537) keeps -0.1.
    for (attacker, target) in [(c, p), (p, c), (c, none), (none, c), (p, p)] {
        let args = vec![O(attacker), O(target), I(1)];
        rows.push((
            "armour penetration, no creature",
            GET_WEAPON_ARMOR_PENETRATION,
            args,
            F(WEAPON_DEFAULT),
        ));
    }
    for (case, command, args, answer) in rows {
        assert_eq!(call(&mut w, c, command, &args), [answer], "{case}: {args:?}");
    }
}

/// GetWeaponStyle of a placeable answers 0; SetAbilityResult writes nothing with no command under way, else the cast
/// record, which the impact gives back in its int 1.
#[test]
fn weapon_style_and_the_cast_record() {
    let mut w = World::default();
    let c = creature(&mut w);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    assert_eq!(call(&mut w, c, GET_WEAPON_STYLE, &[O(p)]), [I(0)]);
    call(&mut w, c, SET_ABILITY_RESULT, &[O(c), I(3), I(1)]);
    assert_eq!(w.creature_data(c).cast, CastRecord::RESET);
    w.orders_mut(c).unwrap().current = Some(crate::game::commands::CommandData {
        ints: vec![10500],
        ..Default::default()
    });
    call(&mut w, c, SET_ABILITY_RESULT, &[O(c), I(3), I(1)]);
    let record = w.creature_data(c).cast;
    assert_eq!(
        record,
        CastRecord {
            ability: 10500,
            target: OBJECT_INVALID,
            resistance: 3,
            hits: 1,
            projectile_target: 1,
            ..CastRecord::RESET
        }
    );
    crate::game::combat::ability::cast_impact(&mut crate::scripting::delivery::functions(&mut w).game, c);
    let (_, q) = w.next_due_to().unwrap();
    assert_eq!(q.event.data.ints(), [10500, 3]);
}

/// SwitchWeaponSet(`o`, `set`) run by `c` over the tables a sword's equip reads ([`crate::test_support::SWORD_SLOTS`]):
/// a switch's equips test the slot (`CCCreature::CanEquipItemInSlot` 0x006AF630). What it left on the stack.
fn switch(w: &mut World, c: u32, o: u32, set: i32) -> Vec<Value> {
    run(
        w,
        c,
        Some(&crate::test_support::SWORD_SLOTS),
        SWITCH_WEAPON_SET,
        &[O(o), I(set)],
        2,
    )
    .unwrap()
}

/// The handler answers 0 with nothing pushed (0x0065CD14), switched or not, for a creature, another object or none.
#[test]
fn switch_weapon_set_0x0065ccc0_pushes_nothing() {
    let (mut w, c, ..) = two_sets();
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::X);
    for (o, set) in [(c, 1), (c, 5), (p, 0), (OBJECT_INVALID, 0)] {
        assert!(switch(&mut w, c, o, set).is_empty(), "{o} {set}");
    }
}

/// A creature with a sword in hand in set 0 and another stored in set 1: (world, creature, first, second).
fn two_sets() -> (World, u32, u32, u32) {
    use crate::game::items::{ItemData, ItemTemplate, SLOT_MAIN};
    let mut w = World::default();
    let c = creature(&mut w);
    let sword = |w: &mut World| {
        let id = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate {
            base_item: 2,
            stack: 1,
            ability: -1,
            ..ItemTemplate::default()
        });
        // No item ability (200000, the shipped items' none).
        data.ability = 200_000;
        w.insert_part(id, data);
        id
    };
    let (first, second) = (sword(&mut w), sword(&mut w));
    {
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&crate::test_support::SWORD_SLOTS);
        assert!(crate::game::items::equipment::equip(
            &mut f.game,
            c,
            first,
            SLOT_MAIN,
            -1
        ));
        assert!(crate::game::items::equipment::equip(
            &mut f.game,
            c,
            second,
            SLOT_MAIN,
            1
        ));
    }
    (w, c, first, second)
}

/// The active set (`Gear::active_weapon_set`, 0 as made) and what the main hand holds.
fn active_and_hand(w: &World, c: u32) -> (i32, Option<u32>) {
    (
        w.creature_data(c).gear.active_weapon_set,
        w.holdings(c)
            .unwrap()
            .equipped
            .get(&crate::game::items::SLOT_MAIN)
            .copied(),
    )
}

/// `ScriptCommand::SWITCHWEAPONSET` (0x0065CCC0) pops the object (0x0065CCCD) and then the set (0x0065CCEC): the
/// creature given first and 1 after it switch to set 1. In the other order the object pop fails and the script aborts,
/// and nothing is switched.
#[test]
fn switch_weapon_set_0x0065ccc0_pops_the_object_then_the_set() {
    let (mut w, c, first, second) = two_sets();
    assert!(run(&mut w, c, None, SWITCH_WEAPON_SET, &[I(1), O(c)], 2).is_err());
    assert_eq!(active_and_hand(&w, c), (0, Some(first)));
    switch(&mut w, c, c, 1);
    assert_eq!(active_and_hand(&w, c), (1, Some(second)));
}

/// A set below the count is switched to (`ForScript_SwitchWeaponSet` 0x006A8FA0, `SwitchToSet` at 0x006A8FE4): the hand
/// takes the new set's weapon and the old one is stored in its set; 0 switches back.
#[test]
fn switch_weapon_set_0x0065ccc0_switches_a_creature_to_the_set_asked() {
    let (mut w, c, first, second) = two_sets();
    switch(&mut w, c, c, 1);
    assert_eq!(active_and_hand(&w, c), (1, Some(second)));
    assert_eq!(
        w.holdings(c)
            .unwrap()
            .weapon_sets
            .get(&(0, crate::game::items::SLOT_MAIN)),
        Some(&first)
    );
    switch(&mut w, c, c, 0);
    assert_eq!(active_and_hand(&w, c), (0, Some(first)));
}

/// -1 is the set after the active one, wrapping from the last back to 0 ((active + 1) % GetSetCount,
/// 0x006A8FBB-0x006A8FD4).
#[test]
fn switch_weapon_set_0x0065ccc0_minus_one_is_the_next_set_wrapping() {
    let (mut w, c, first, second) = two_sets();
    switch(&mut w, c, c, -1);
    assert_eq!(active_and_hand(&w, c), (1, Some(second)));
    switch(&mut w, c, c, -1);
    assert_eq!(active_and_hand(&w, c), (0, Some(first)));
}

/// A set not below the count, or a negative one other than -1, changes nothing (compared unsigned, the JNC at
/// 0x006A8FDF).
#[test]
fn switch_weapon_set_0x0065ccc0_a_set_out_of_range_changes_nothing() {
    for set in [2, 7, -5, i32::MIN] {
        let (mut w, c, first, second) = two_sets();
        switch(&mut w, c, c, set);
        assert_eq!(active_and_hand(&w, c), (0, Some(first)), "set {set}");
        assert_eq!(
            w.holdings(c)
                .unwrap()
                .weapon_sets
                .get(&(1, crate::game::items::SLOT_MAIN)),
            Some(&second),
            "set {set}"
        );
    }
}

/// An object `GetCreatureById` (0x005D58C0 at 0x0065CCFF) does not find is skipped (the JZ at 0x0065CD06): a placeable
/// is given no weapon set, and no object goes on with nothing changed.
#[test]
fn switch_weapon_set_0x0065ccc0_skips_an_object_not_a_creature() {
    let (mut w, c, first, _) = two_sets();
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::X);
    for set in [1, -1] {
        switch(&mut w, c, p, set);
        assert!(w.creature(p).is_none_or(|c| c.gear.active_weapon_set == 0), "set {set}");
    }
    assert!(run(&mut w, c, None, SWITCH_WEAPON_SET, &[O(OBJECT_INVALID), I(1)], 2).is_ok());
    assert_eq!(active_and_hand(&w, c), (0, Some(first)));
}
