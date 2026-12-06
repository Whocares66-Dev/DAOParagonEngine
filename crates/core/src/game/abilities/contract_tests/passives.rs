//! The passives' requirements: what an ability's passive adds to the properties as it is given and taken
//! (`CCCreatureStats::ApplyPassive` 0x0071B600), the weapon style the hands give (`GetWeaponStyleCondition` 0x0071A0C0)
//! and the passives moved when an equip or unequip changes it (`ReapplyPassivesForCondition` 0x0071B970).

use super::*;
use crate::game::abilities::passives::WeaponStyle;
use crate::game::items::{SLOT_MAIN, SLOT_OFFHAND};
use crate::scripting::commands::names::{CLEAR_CREATURE_PROPERTIES, DEPRECATED_GET_MAX_HEALTH, SET_CREATURE_PROPERTY};

/// A talent of passive 4 (Conditional 12, bits 4 and 8: the attack 3), one of passive 5 (Prop1 the attack with no
/// Modifier1, Prop2 the defence +2), one of passive 6 (TRAIT_FRAGILE's: health -20, the defence -10, spellpower -5),
/// one of passive 7 (health +20 alone), one whose Passive_ID is 0, one of passive 8 (health +0), one of passive 9
/// (Conditional 8: health +20 on dual weapons), and an item's ability of passive 2 (the attack 5 on dual weapons).
const TWO_BITS: i32 = 13;
const NO_MODIFIER: i32 = 14;
const FRAGILE: i32 = 15;
const HEARTY: i32 = 16;
const PASSIVE_ID_0: i32 = 17;
const HEALTH_NOUGHT: i32 = 18;
const DUAL_HEARTY: i32 = 19;
const ITEM_FINESSE: i32 = 41;
/// properties.gda's defence (10).
const DEFENSE: i32 = 10;
/// bitm_base rows of the hands: a bow (Type 6), a staff (5), a two-handed sword (Type 2, EquippableSlots 1), an item of
/// Type 0 and one of Type 4. The one-handed sword is [`MELEE`] (EquippableSlots 3) and the shield [`SHIELD`].
const BOW: i32 = 3;
const STAFF: i32 = 4;
const GREATSWORD: i32 = 5;
const TYPE_0: i32 = 6;
const TYPE_4: i32 = 7;

/// [`rows`] with the abilities above and the hands' bases.
fn passive_rows() -> TableRows {
    let mut rows = rows();
    for (ability, kind, passive) in [
        (TWO_BITS, 1, 4),
        (NO_MODIFIER, 1, 5),
        (FRAGILE, 1, 6),
        (HEARTY, 1, 7),
        (PASSIVE_ID_0, 1, 0),
        (HEALTH_NOUGHT, 1, 8),
        (DUAL_HEARTY, 1, 9),
        (ITEM_FINESSE, 4, 2),
    ] {
        rows = rows
            .int(abi_base::ID, "AbilityType", ability, kind)
            .int(abi_base::ID, "Passive_ID", ability, passive);
    }
    rows.int(passive_abilities::ID, "Conditional", 4, 12)
        .int(passive_abilities::ID, "Prop1", 4, ATTACK)
        .float(passive_abilities::ID, "Modifier1", 4, 3.0)
        .int(passive_abilities::ID, "Prop1", 5, ATTACK)
        .int(passive_abilities::ID, "Prop2", 5, DEFENSE)
        .float(passive_abilities::ID, "Modifier2", 5, 2.0)
        .int(passive_abilities::ID, "Conditional", 6, 0)
        .int(passive_abilities::ID, "Prop1", 6, HEALTH)
        .float(passive_abilities::ID, "Modifier1", 6, -20.0)
        .int(passive_abilities::ID, "Prop2", 6, DEFENSE)
        .float(passive_abilities::ID, "Modifier2", 6, -10.0)
        .int(passive_abilities::ID, "Prop3", 6, SPELLPOWER)
        .float(passive_abilities::ID, "Modifier3", 6, -5.0)
        .int(passive_abilities::ID, "Conditional", 7, 0)
        .int(passive_abilities::ID, "Prop1", 7, HEALTH)
        .float(passive_abilities::ID, "Modifier1", 7, 20.0)
        .int(passive_abilities::ID, "Conditional", 8, 0)
        .int(passive_abilities::ID, "Prop1", 8, HEALTH)
        .float(passive_abilities::ID, "Modifier1", 8, 0.0)
        .int(passive_abilities::ID, "Conditional", 9, 8)
        .int(passive_abilities::ID, "Prop1", 9, HEALTH)
        .float(passive_abilities::ID, "Modifier1", 9, 20.0)
        .int(bitm_base::ID, "Type", BOW, 6)
        .int(bitm_base::ID, "Type", STAFF, 5)
        .int(bitm_base::ID, "Type", GREATSWORD, 2)
        .int(bitm_base::ID, "EquippableSlots", GREATSWORD, 1)
        .int(bitm_base::ID, "EquippableSlots", MELEE, 3)
        .int(bitm_base::ID, "EquippableSlots", SHIELD, 2)
        .int(bitm_base::ID, "Type", TYPE_0, 0)
        .int(bitm_base::ID, "Type", TYPE_4, 4)
}

/// [`passive_rows`] with every placeable's state offering a primary action (a body bag's use, which
/// `HasLootableBodyBag` 0x006AB100 asks).
struct BagUsable(TableRows);

impl crate::world::game::Data for BagUsable {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        self.0.m2da_int(table, column, row, file)
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
        self.0.m2da_float(table, column, row, file)
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
        self.0.m2da_string(table, column, row, file)
    }
    fn placeable_state(&self, _: i32, _: i32) -> Option<[i32; 7]> {
        /// The placeables.gda action of a body bag's use.
        const USE: i32 = 3;
        Some([USE, 0, 0, 0, 0, 0, 0])
    }
}

/// `ability` given as the scripts' AddAbility gives it, with [`passive_rows`].
fn give_p(w: &mut World, c: u32, ability: i32) {
    run_with(w, &passive_rows(), OBJECT_INVALID, ADD_ABILITY, &[O(c), I(ability)]);
}

/// `ability` taken as the scripts' RemoveAbility takes it, with [`passive_rows`].
fn take_p(w: &mut World, c: u32, ability: i32) {
    run_with(w, &passive_rows(), OBJECT_INVALID, REMOVE_ABILITY, &[O(c), I(ability)]);
}

/// Items of `main` and `off` (0 an empty hand) put straight in `c`'s active set's hands, then the equip handler's call,
/// with [`passive_rows`].
fn hands(w: &mut World, c: u32, main: i32, off: i32) {
    for (slot, base) in [(SLOT_MAIN, main), (SLOT_OFFHAND, off)] {
        if base == 0 {
            w.holdings_mut(c).unwrap().equipped.remove(&slot);
        } else {
            let i = item(w, "i", base);
            in_slot(w, c, slot, i);
        }
    }
    rule_with(w, &passive_rows(), |f| {
        crate::game::abilities::passives::reapply_passives_for_weapons(&mut f.game, c)
    });
}

/// The style of `o`'s hands now, as the equip handler works it out, with [`passive_rows`].
fn style_of_hands(w: &mut World, o: u32) -> WeaponStyle {
    rule_with(w, &passive_rows(), |f| {
        crate::game::abilities::passives::weapon_style_of_hands(f.game.world, f.game.tables(), o)
    })
}

/// Health's rows replaced by one with a Min of 0 and no engine link, so a passive can take its total to 0.
fn health_from_zero(w: &mut World) {
    use crate::world::properties::definitions::{Row, Rows};
    let mut rows = Rows::new();
    let row = Row {
        kind: crate::world::properties::property::Kind::Depletable,
        min: 0.0,
        max: 9999.0,
        link: 0,
        regen: 0,
        regen_combat: 0,
    };
    rows.insert(HEALTH, row);
    w.set_property_rows(rows);
}

/// When a creature is given an ability it does not hold, the passives shall immediately add its row's amounts to the
/// modifiers for the style it stands at, once. [`AddAbility` 0x0071EAC0: 0x0071EB21, `ApplyPassive(ability, stats
/// +0x1B8, 1)` at 0x0071EC8C; `ApplyPassive` 0x0071B600]
#[test]
fn a_new_abilitys_passive_goes_on_for_the_present_style() {
    struct Case {
        name: &'static str,
        style: WeaponStyle,
        before: f32,
        given: &'static [i32],
        property: i32,
        modifier: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "unconditional, empty hands", style: WeaponStyle::NoStyle, before: 0.0, given: &[TOUGH], property: ARMOUR, modifier: 10.0 },
        Case { name: "on the modifier already there", style: WeaponStyle::NoStyle, before: 13.0, given: &[TOUGH], property: ARMOUR, modifier: 23.0 },
        Case { name: "given twice: on once", style: WeaponStyle::NoStyle, before: 0.0, given: &[TOUGH, TOUGH], property: ARMOUR, modifier: 10.0 },
        Case { name: "conditional on dual weapons, empty hands", style: WeaponStyle::NoStyle, before: 0.0, given: &[DUAL_FINESSE], property: ATTACK, modifier: 0.0 },
        Case { name: "conditional, given while dual-wielding", style: WeaponStyle::DualWeapons, before: 0.0, given: &[DUAL_FINESSE], property: ATTACK, modifier: 5.0 },
        Case { name: "a talent with no Passive_ID", style: WeaponStyle::NoStyle, before: 0.0, given: &[PLAIN_TALENT], property: ARMOUR, modifier: 0.0 },
        Case { name: "a Passive_ID of 0", style: WeaponStyle::NoStyle, before: 0.0, given: &[PASSIVE_ID_0], property: ARMOUR, modifier: 0.0 },
        Case { name: "another's passive is its own", style: WeaponStyle::NoStyle, before: 0.0, given: &[TOUGH, SPELL], property: ARMOUR, modifier: 11.0 },
    ];
    for c in cases {
        let (mut w, cr) = scene();
        standing_at(&mut w, cr, c.style);
        add_modifier(&mut w, cr, c.property, c.before);
        for &a in c.given {
            give_p(&mut w, cr, a);
        }
        assert_eq!(modifier(&w, cr, c.property), c.modifier, "{}", c.name);
    }
}

/// When an ability a creature holds is taken, the passives shall immediately take its row's amounts off the modifiers
/// for the style it stands at. [`RemoveAbility` 0x0071EF00: `ApplyPassive(ability, stats +0x1B8, 0)`; `ApplyPassive`
/// 0x0071B600]
#[test]
fn a_taken_abilitys_passive_comes_off_for_the_present_style() {
    struct Case {
        name: &'static str,
        style: WeaponStyle,
        before: f32,
        ability: i32,
        property: i32,
        after: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "unconditional: back to what was there", style: WeaponStyle::NoStyle, before: 13.0, ability: TOUGH, property: ARMOUR, after: 13.0 },
        Case { name: "its other pair", style: WeaponStyle::NoStyle, before: 4.0, ability: FRAGILE, property: DEFENSE, after: 4.0 },
        Case { name: "conditional, taken while dual-wielding", style: WeaponStyle::DualWeapons, before: 0.0, ability: DUAL_FINESSE, property: ATTACK, after: 0.0 },
        Case { name: "conditional, taken with one weapon", style: WeaponStyle::OneWeapon, before: 0.0, ability: DUAL_FINESSE, property: ATTACK, after: 0.0 },
    ];
    for c in cases {
        let (mut w, cr) = scene();
        health(&mut w, cr, 100.0, 100.0);
        standing_at(&mut w, cr, c.style);
        add_modifier(&mut w, cr, c.property, c.before);
        give_p(&mut w, cr, c.ability);
        take_p(&mut w, cr, c.ability);
        assert_eq!(modifier(&w, cr, c.property), c.after, "{}", c.name);
    }
    let (mut w, cr) = scene();
    give_p(&mut w, cr, TOUGH);
    take_p(&mut w, cr, TOUGH);
    give_p(&mut w, cr, TOUGH);
    assert_eq!(modifier(&w, cr, ARMOUR), 10.0, "given again: on again, once");
}

/// When a passive goes on, the passives shall immediately add its pairs in this order: Prop1, Prop2, Prop3, ending at
/// the first Prop of 0 or the first Modifier whose read fails. [`ApplyPassive` 0x0071B600: 0x0071B664, 0x0071B7DA,
/// 0x0071B7F8]
#[test]
fn a_passives_pairs_end_at_the_first_empty_prop() {
    struct Case {
        name: &'static str,
        ability: i32,
        property: i32,
        modifier: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "Prop1 given", ability: SPELL, property: ARMOUR, modifier: 1.0 },
        Case { name: "Prop3 past an empty Prop2: never", ability: SPELL, property: SPELLPOWER, modifier: 0.0 },
        Case { name: "Prop1 with no Modifier1: nothing", ability: NO_MODIFIER, property: ATTACK, modifier: 0.0 },
        Case { name: "Prop2 past an unread Modifier1: never", ability: NO_MODIFIER, property: DEFENSE, modifier: 0.0 },
        Case { name: "all three of a full row", ability: FRAGILE, property: SPELLPOWER, modifier: -5.0 },
    ];
    for c in cases {
        let (mut w, cr) = scene();
        health(&mut w, cr, 100.0, 100.0);
        give_p(&mut w, cr, c.ability);
        assert_eq!(modifier(&w, cr, c.property), c.modifier, "{}", c.name);
    }
}

/// When a passive goes on, the passives shall immediately add every pair its walk reaches, one worth 0 too (an amount of
/// 0, or a conditional row's for a style it lacks), so a health current above its total is put back within it. [`ApplyPassive`
/// 0x0071B600: the factor 0.0 or 1.0, 0x0071B6B5..0x0071B6E8, `AddModifier(id, modifier * factor, 1)` for each pair;
/// `CCCreatureStats::AddModifier` 0x0071B2D0; `CreaturePropertyDepletable`'s current held within its total 0x0079C8B0]
#[test]
fn a_passives_pair_worth_0_still_holds_the_current_within_its_total() {
    /// Fixture: a health current above its total, as a save's read may leave it (`ReadFromSave` 0x0079D230 stores the
    /// saved current unclamped).
    const ABOVE: f32 = 150.0;
    struct Case {
        name: &'static str,
        ability: i32,
        after: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a pair of health +0", ability: HEALTH_NOUGHT, after: 100.0 },
        Case { name: "a conditional pair at no style", ability: DUAL_HEARTY, after: 100.0 },
        Case { name: "no Passive_ID: no pair, nothing added", ability: PLAIN_TALENT, after: ABOVE },
    ];
    for c in cases {
        let (mut w, cr) = scene();
        health(&mut w, cr, 100.0, 100.0);
        w.properties_mut(cr).unwrap().store(HEALTH, CURRENT, ABOVE);
        give_p(&mut w, cr, c.ability);
        assert_eq!(
            (total(&w, cr, HEALTH), current(&w, cr, HEALTH)),
            (100.0, c.after),
            "{}",
            c.name
        );
    }
}

/// Whenever a creature stands at a weapon style, the passives shall count a row of Conditional 0, and a conditional row
/// only for a style of one bit that its Conditional has. [`ApplyPassive` 0x0071B600: 0x0071B6B5..0x0071B6E8, the jump
/// table's default 0x0071B6C4]
#[test]
fn a_conditional_row_counts_only_for_a_single_bit_it_has() {
    use WeaponStyle::{DualWeapons, NoStyle, OneWeapon, RangedOrStaff, TwoHanded, WeaponAndShield};
    struct Case {
        name: &'static str,
        style: WeaponStyle,
        ability: i32,
        property: i32,
        modifier: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "Conditional 0, one weapon", style: OneWeapon, ability: TOUGH, property: ARMOUR, modifier: 10.0 },
        Case { name: "Conditional 0, ranged", style: RangedOrStaff, ability: TOUGH, property: ARMOUR, modifier: 10.0 },
        Case { name: "Conditional 0, no style", style: NoStyle, ability: TOUGH, property: ARMOUR, modifier: 10.0 },
        Case { name: "Conditional 8, dual weapons", style: DualWeapons, ability: DUAL_FINESSE, property: ATTACK, modifier: 5.0 },
        Case { name: "Conditional 8, one weapon", style: OneWeapon, ability: DUAL_FINESSE, property: ATTACK, modifier: 0.0 },
        Case { name: "Conditional 8, weapon and shield", style: WeaponAndShield, ability: DUAL_FINESSE, property: ATTACK, modifier: 0.0 },
        Case { name: "Conditional 8, no style", style: NoStyle, ability: DUAL_FINESSE, property: ATTACK, modifier: 0.0 },
        Case { name: "Conditional 12, two-handed (4)", style: TwoHanded, ability: TWO_BITS, property: ATTACK, modifier: 3.0 },
        Case { name: "Conditional 12, dual weapons (8)", style: DualWeapons, ability: TWO_BITS, property: ATTACK, modifier: 3.0 },
        Case { name: "Conditional 12, ranged (16)", style: RangedOrStaff, ability: TWO_BITS, property: ATTACK, modifier: 0.0 },
        Case { name: "Conditional 12, no style", style: NoStyle, ability: TWO_BITS, property: ATTACK, modifier: 0.0 },
    ];
    for c in cases {
        let (mut w, cr) = scene();
        standing_at(&mut w, cr, c.style);
        give_p(&mut w, cr, c.ability);
        assert_eq!(modifier(&w, cr, c.property), c.modifier, "{}", c.name);
    }
}

/// When a health passive goes on, the passives shall immediately raise health's current by its amount exactly when the
/// truncated maximum moved and the current equals the old maximum. [`ApplyPassive` 0x0071B600: 0x0071B873..0x0071B897,
/// `SetCurrent` at 0x0071B8C3; `CCCreature::GetMaxHealth` 0x006AB530]
#[test]
fn a_full_creature_stays_full_as_a_health_passive_goes_on() {
    struct Case {
        name: &'static str,
        max: f32,
        current: f32,
        ability: i32,
        total: f32,
        after: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "full: raised with the maximum", max: 100.0, current: 100.0, ability: HEARTY, total: 120.0, after: 120.0 },
        Case { name: "full, health the second pair", max: 100.0, current: 100.0, ability: TOUGH, total: 120.0, after: 120.0 },
        Case { name: "not full: the current stays", max: 100.0, current: 50.0, ability: HEARTY, total: 120.0, after: 50.0 },
        Case { name: "one short of full: the current stays", max: 100.0, current: 99.0, ability: HEARTY, total: 120.0, after: 99.0 },
        Case { name: "a lower maximum: clamped to it, not lowered again", max: 100.0, current: 100.0, ability: FRAGILE, total: 80.0, after: 80.0 },
    ];
    for c in cases {
        let (mut w, cr) = scene();
        health(&mut w, cr, c.max, c.current);
        give_p(&mut w, cr, c.ability);
        assert_eq!(
            (total(&w, cr, HEALTH), current(&w, cr, HEALTH)),
            (c.total, c.after),
            "{}",
            c.name
        );
    }
}

/// When a creature whose health stands at its Min of 1 is given a passive of health -20, the passives shall immediately
/// leave it alive at 1, the maximum unmoved by the clamp. [`ApplyPassive` 0x0071B600: 0x0071B873..0x0071B897;
/// `CCCreature::GetMaxHealth` 0x006AB530]
#[test]
fn a_template_creature_at_its_health_min_lives_through_a_lowering_passive() {
    let (mut w, cr) = scene();
    give_p(&mut w, cr, FRAGILE);
    assert_eq!(
        (modifier(&w, cr, HEALTH), total(&w, cr, HEALTH), current(&w, cr, HEALTH)),
        (-20.0, 1.0, 1.0)
    );
    assert!(!dead(&w, cr));
    run(
        &mut w,
        SET_CREATURE_PROPERTY,
        &[O(cr), I(HEALTH), F(100.0), I(BASE.number())],
    );
    run(
        &mut w,
        SET_CREATURE_PROPERTY,
        &[O(cr), I(HEALTH), F(80.0), I(CURRENT.number())],
    );
    assert_eq!(
        (total(&w, cr, HEALTH), current(&w, cr, HEALTH)),
        (80.0, 80.0),
        "the spawn's scaling after it"
    );
}

/// When a passive is taken off, the passives shall never raise health's current: a maximum raised from 80 to 100 leaves
/// a current of 80. [`ApplyPassive` 0x0071B600: the direction tested at 0x0071B873]
#[test]
fn a_passive_taken_off_never_tops_up() {
    let (mut w, cr) = scene();
    health(&mut w, cr, 100.0, 100.0);
    give_p(&mut w, cr, FRAGILE);
    assert_eq!(current(&w, cr, HEALTH), 80.0);
    take_p(&mut w, cr, FRAGILE);
    assert_eq!((total(&w, cr, HEALTH), current(&w, cr, HEALTH)), (100.0, 80.0));
}

/// If a passive put on or taken off takes health from above 0 to 0, then the passives shall immediately kill the
/// creature, with one death effect. [`ApplyPassive` 0x0071B600: `AddModifier(p, v, 1)`, the flag pushed at 0x0071B82F;
/// `AddModifier` 0x0071B2D0; `CCCreature::OnHealthChanged` 0x006BC4B0]
#[test]
fn a_passive_that_takes_health_to_0_kills() {
    struct Case {
        name: &'static str,
        ability: i32,
        take_off: bool,
        base_after: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "health -20 put on a health of 20", ability: FRAGILE, take_off: false, base_after: 20.0 },
        Case { name: "health +20 taken off a base of 0", ability: HEARTY, take_off: true, base_after: 0.0 },
    ];
    for c in cases {
        let (mut w, cr) = scene();
        health_from_zero(&mut w);
        health(&mut w, cr, 20.0, 20.0);
        if c.take_off {
            give_p(&mut w, cr, c.ability);
            health(&mut w, cr, c.base_after, 20.0);
            assert_eq!(
                (death_effects(&w, cr), current(&w, cr, HEALTH)),
                (0, 20.0),
                "{}: alive before",
                c.name
            );
            take_p(&mut w, cr, c.ability);
        } else {
            give_p(&mut w, cr, c.ability);
        }
        assert_eq!(current(&w, cr, HEALTH), 0.0, "{}", c.name);
        assert!(dead(&w, cr), "{}", c.name);
        assert_eq!(death_effects(&w, cr), 1, "{}", c.name);
    }
}

/// When a script reads a creature's maximum health under a passive's health amount, the passives shall immediately have
/// moved it by that amount, not below health's Min of 1. [`Deprecated_GetMaxHealth` 0x0065A2C0; `CCCreature::
/// GetMaxHealth` 0x006AB530; `ApplyPassive` 0x0071B600]
#[test]
fn the_maximum_health_follows_a_passive_within_its_min() {
    for (base, expected) in [(100.0, 80), (10.0, 1)] {
        let (mut w, cr) = scene();
        run(
            &mut w,
            SET_CREATURE_PROPERTY,
            &[O(cr), I(HEALTH), F(base), I(BASE.number())],
        );
        give_p(&mut w, cr, FRAGILE);
        assert_eq!(
            run(&mut w, DEPRECATED_GET_MAX_HEALTH, &[O(cr)]),
            [I(expected)],
            "base {base}"
        );
    }
}

/// When a script clears a creature's properties, the passives' amounts shall stay in the modifiers, the bases back at
/// their defaults. [`ClearCreatureProperties`; `ApplyPassive` 0x0071B600]
#[test]
fn clearing_the_properties_keeps_the_passives() {
    let (mut w, cr) = scene();
    give_p(&mut w, cr, SPELL);
    give_p(&mut w, cr, TOUGH);
    run(
        &mut w,
        SET_CREATURE_PROPERTY,
        &[O(cr), I(ARMOUR), F(4.0), I(BASE.number())],
    );
    run(&mut w, CLEAR_CREATURE_PROPERTIES, &[O(cr)]);
    assert_eq!(base_value(&w, cr, ARMOUR), 0.0);
    assert_eq!(modifier(&w, cr, ARMOUR), 11.0);
}

/// When the equip handler asks a creature's weapon style, the passives shall immediately answer it from the active
/// set's main and off hands, none for anything but a creature. [`GetWeaponStyleCondition` 0x0071A0C0: 0x0071A0C8,
/// 0x0071A0D3, 0x0071A133..0x0071A186; `GetHandItems` 0x006A2B40; `CItem::IsTwoHanded` 0x00A664C0]
#[test]
fn the_hands_give_the_weapon_style() {
    use WeaponStyle::{DualWeapons, NoStyle, OneWeapon, RangedOrStaff, TwoHanded, WeaponAndShield};
    struct Case {
        name: &'static str,
        main: i32,
        off: i32,
        style: WeaponStyle,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a bow alone", main: BOW, off: 0, style: RangedOrStaff },
        Case { name: "a bow with a sword", main: BOW, off: MELEE, style: RangedOrStaff },
        Case { name: "a staff with a shield", main: STAFF, off: SHIELD, style: RangedOrStaff },
        Case { name: "a staff with a Type 4", main: STAFF, off: TYPE_4, style: RangedOrStaff },
        Case { name: "a two-handed sword", main: GREATSWORD, off: 0, style: TwoHanded },
        Case { name: "a sword alone", main: MELEE, off: 0, style: OneWeapon },
        Case { name: "an off hand of Type 0 is empty", main: GREATSWORD, off: TYPE_0, style: TwoHanded },
        Case { name: "a sword and a Type 0", main: MELEE, off: TYPE_0, style: OneWeapon },
        Case { name: "a sword and a shield", main: MELEE, off: SHIELD, style: WeaponAndShield },
        Case { name: "two-handed and a shield", main: GREATSWORD, off: SHIELD, style: WeaponAndShield },
        Case { name: "two swords", main: MELEE, off: MELEE, style: DualWeapons },
        Case { name: "two two-handed swords", main: GREATSWORD, off: GREATSWORD, style: DualWeapons },
        Case { name: "empty hands", main: 0, off: 0, style: NoStyle },
        Case { name: "an off-hand sword alone", main: 0, off: MELEE, style: NoStyle },
        Case { name: "an off-hand shield alone", main: 0, off: SHIELD, style: NoStyle },
        Case { name: "a shield in the main hand", main: SHIELD, off: 0, style: NoStyle },
        Case { name: "a Type 4 main hand", main: TYPE_4, off: MELEE, style: NoStyle },
        Case { name: "a Type 0 main hand", main: TYPE_0, off: MELEE, style: NoStyle },
        Case { name: "a sword and a bow", main: MELEE, off: BOW, style: NoStyle },
        Case { name: "a sword and a staff", main: MELEE, off: STAFF, style: NoStyle },
        Case { name: "a sword and a Type 4", main: MELEE, off: TYPE_4, style: NoStyle },
    ];
    for c in cases {
        let (mut w, cr) = scene();
        for (slot, base) in [(SLOT_MAIN, c.main), (SLOT_OFFHAND, c.off)] {
            if base != 0 {
                let i = item(&mut w, "i", base);
                in_slot(&mut w, cr, slot, i);
            }
        }
        assert_eq!(style_of_hands(&mut w, cr), c.style, "{}", c.name);
    }
    let (mut w, area) = world();
    let cr = creature(&mut w, area);
    let (sword, bow) = (item(&mut w, "s", MELEE), item(&mut w, "b", BOW));
    in_slot(&mut w, cr, SLOT_MAIN, sword);
    w.holdings_mut(cr).unwrap().weapon_sets.insert((1, SLOT_MAIN), bow);
    assert_eq!(
        style_of_hands(&mut w, cr),
        OneWeapon,
        "a bow in the other set does not count"
    );
    let p = placeable(&mut w, area);
    in_slot(&mut w, p, SLOT_MAIN, bow);
    assert_eq!(style_of_hands(&mut w, p), NoStyle, "a placeable: no style");
    assert_eq!(style_of_hands(&mut w, OBJECT_INVALID), NoStyle, "no object");
    let (w, cr) = scene();
    assert_eq!(style(&w, cr), NoStyle, "a creature just made stands at no style");
}

/// When an equip or unequip changes a creature's weapon style, the passives shall immediately have each conditional
/// passive on exactly while its bit is the style, the new style kept. [`OnItemEquipped` 0x006C16E0 and
/// `OnItemUnequipped` 0x006C19F0 (the call at 0x006C1AD5) into `ReapplyPassivesForCondition` 0x0071B970:
/// 0x0071B9DD, 0x0071BA09, 0x0071BA2B]
#[test]
fn a_conditional_passive_follows_the_hands_on_equip_and_unequip() {
    let rows = passive_rows();
    let (mut w, cr) = scene();
    give_p(&mut w, cr, DUAL_FINESSE);
    let (sword, second, shield) = (
        carried_item(&mut w, cr, MELEE),
        carried_item(&mut w, cr, MELEE),
        carried_item(&mut w, cr, SHIELD),
    );
    let mut seen = Vec::new();
    let mut step = |w: &mut World, name: &'static str| seen.push((name, style(w, cr), modifier(w, cr, ATTACK)));
    step(&mut w, "nothing in hand");
    equip(&mut w, &rows, cr, sword, SLOT_MAIN);
    step(&mut w, "a sword");
    equip(&mut w, &rows, cr, second, SLOT_OFFHAND);
    step(&mut w, "a second sword");
    equip(&mut w, &rows, cr, shield, SLOT_OFFHAND);
    step(&mut w, "a shield instead");
    equip(&mut w, &rows, cr, second, SLOT_OFFHAND);
    step(&mut w, "the sword again");
    unequip(&mut w, &rows, cr, second);
    step(&mut w, "the off hand taken off");
    use WeaponStyle::{DualWeapons, NoStyle, OneWeapon, WeaponAndShield};
    #[rustfmt::skip]
    let expected = [
        ("nothing in hand", NoStyle, 0.0),
        ("a sword", OneWeapon, 0.0),
        ("a second sword", DualWeapons, 5.0),
        ("a shield instead", WeaponAndShield, 0.0),
        ("the sword again", DualWeapons, 5.0),
        ("the off hand taken off", OneWeapon, 0.0),
    ];
    assert_eq!(seen, expected);
}

/// When a lootable corpse's off-hand weapon is unequipped, the passives shall immediately move its passives for the new
/// style, though the unequip skips the block before the call. [`OnItemUnequipped` 0x006C19F0: 0x006C1A76 to 0x006C1ACC,
/// the call at 0x006C1AD5; `ReapplyPassivesForCondition` 0x0071B970]
#[test]
fn a_lootable_corpses_unequip_still_moves_the_passives() {
    use crate::animation::character::{NO_BASE_ITEM, slot_of_inventory_slot};
    let rows = passive_rows();
    let (mut w, area) = world();
    let cr = creature(&mut w, area);
    give_p(&mut w, cr, DUAL_FINESSE);
    let (sword, second) = (carried_item(&mut w, cr, MELEE), carried_item(&mut w, cr, MELEE));
    equip(&mut w, &rows, cr, sword, SLOT_MAIN);
    equip(&mut w, &rows, cr, second, SLOT_OFFHAND);
    let look = |w: &World| {
        w.creature_data(cr)
            .slot_looks
            .get_slot_base_item(slot_of_inventory_slot(SLOT_OFFHAND))
    };
    let worn = look(&w);
    assert_ne!(worn, NO_BASE_ITEM);
    let bag = placeable(&mut w, area);
    let loot = item(&mut w, "loot", MELEE);
    w.set_dead_for_test(cr, true);
    w.creature_data_mut(cr).corpse.body_bag = Some(bag);
    rule(&mut w, |f| {
        crate::game::items::inventory::put_in(&mut f.game, bag, loot)
    });
    let bag_usable = BagUsable(rows);
    assert!(
        rule_on(&mut w, Some(&bag_usable), None, |f| {
            crate::game::items::equipment::unequip(&mut f.game, cr, second)
        }),
        "the unequip was refused"
    );
    assert_eq!(look(&w), worn, "the skipped block: the look kept");
    assert_eq!((style(&w, cr), modifier(&w, cr, ATTACK)), (WeaponStyle::OneWeapon, 0.0));
}

/// When an equip changes the hands' style, the passives shall immediately walk every held ability in this order:
/// talents, spells, skills, item abilities, each off then on before the next. [`ReapplyPassivesForCondition`
/// 0x0071B970: the JZ at 0x0071B982, 0x0071B9B0..0x0071BA1A, 0x0071BA2B]
#[test]
fn a_style_change_walks_every_held_ability_one_at_a_time() {
    struct Case {
        name: &'static str,
        style: WeaponStyle,
        given: &'static [i32],
        listed_unapplied: Option<i32>,
        main: i32,
        off: i32,
        property: i32,
        modifier: f32,
    }
    use WeaponStyle::{DualWeapons, NoStyle};
    #[rustfmt::skip]
    let cases = [
        Case { name: "unchanged: none walked, an unapplied passive stays off", style: DualWeapons, given: &[DUAL_FINESSE], listed_unapplied: Some(TOUGH), main: MELEE, off: MELEE, property: ARMOUR, modifier: 0.0 },
        Case { name: "unchanged: the conditional one stays on", style: DualWeapons, given: &[DUAL_FINESSE], listed_unapplied: Some(TOUGH), main: MELEE, off: MELEE, property: ATTACK, modifier: 5.0 },
        Case { name: "an unconditional passive nets to itself", style: NoStyle, given: &[TOUGH], listed_unapplied: None, main: MELEE, off: MELEE, property: ARMOUR, modifier: 10.0 },
        Case { name: "an item's ability is walked too", style: NoStyle, given: &[ITEM_FINESSE], listed_unapplied: None, main: MELEE, off: MELEE, property: ATTACK, modifier: 5.0 },
        Case { name: "full health stays full through the walk", style: NoStyle, given: &[HEARTY, ITEM_FINESSE], listed_unapplied: None, main: MELEE, off: MELEE, property: ATTACK, modifier: 5.0 },
    ];
    for c in cases {
        let (mut w, cr) = scene();
        health(&mut w, cr, 100.0, 100.0);
        standing_at(&mut w, cr, c.style);
        for &a in c.given {
            if a == ITEM_FINESSE {
                let ring = item(&mut w, "ring", 0);
                let how = crate::game::abilities::giving::Acquisition::Live;
                rule_with(&mut w, &passive_rows(), |f| {
                    crate::game::abilities::giving::add_ability(&mut f.game, cr, a, Some(ring), how)
                });
            } else {
                give_p(&mut w, cr, a);
            }
        }
        if let Some(a) = c.listed_unapplied {
            listed(&mut w, cr, AbilityType::Talent, a);
        }
        let full = current(&w, cr, HEALTH) == total(&w, cr, HEALTH);
        hands(&mut w, cr, c.main, c.off);
        assert_eq!(modifier(&w, cr, c.property), c.modifier, "{}", c.name);
        assert_eq!(style(&w, cr), DualWeapons, "{}: the new style kept", c.name);
        assert_eq!(
            current(&w, cr, HEALTH) == total(&w, cr, HEALTH),
            full,
            "{}: full stays full",
            c.name
        );
    }
    let (mut w, cr) = scene();
    give_p(&mut w, cr, DUAL_FINESSE);
    hands(&mut w, cr, MELEE, MELEE);
    hands(&mut w, cr, MELEE, MELEE);
    assert_eq!(modifier(&w, cr, ATTACK), 5.0, "the same hands again: nothing walked");
    hands(&mut w, cr, MELEE, 0);
    assert_eq!(
        (style(&w, cr), modifier(&w, cr, ATTACK)),
        (WeaponStyle::OneWeapon, 0.0),
        "the next change takes off what the last put on"
    );
}
