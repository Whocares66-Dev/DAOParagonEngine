//! The abilities' and the passives' requirements at a save: the lists and properties a save writes
//! (`CCCreatureStats::SaveToStruct` 0x0071BA40) and what the creature holds after a save's read (`LoadFromStruct`
//! 0x0071EDC0, `CCCreature::Load` 0x006ABDC0, the restored equipment's on-equip).

use super::*;
use crate::game::abilities::lists::load_from_struct;
use crate::game::abilities::passives::{WeaponStyle, properties_loaded};
use crate::game::items::{SLOT_MAIN, SLOT_OFFHAND};

/// The tables with the templates a save's items are made from: "sword", a one-handed melee weapon ([`MELEE`]).
struct WithSwords(TableRows);

impl crate::world::game::Data for WithSwords {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        self.0.m2da_int(table, column, row, file)
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
        self.0.m2da_float(table, column, row, file)
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
        self.0.m2da_string(table, column, row, file)
    }
    fn item_template(&self, resref: &str) -> Option<crate::game::items::ItemTemplate> {
        (resref == "sword").then(|| crate::game::items::ItemTemplate {
            base_item: MELEE,
            stack: 1,
            ability: -1,
            ..Default::default()
        })
    }
}

/// A creature holding SKILL, DUAL_FINESSE, SPELL and TOUGH (given in that order) and an item's POTION, dual-wielding.
fn saved_creature() -> (World, u32) {
    let (mut w, c) = scene();
    health(&mut w, c, 100.0, 100.0);
    for ability in [SKILL, DUAL_FINESSE, SPELL, TOUGH] {
        give(&mut w, c, ability);
    }
    let potion = item(&mut w, "pot", 0);
    give_with_item(&mut w, c, POTION, potion);
    wield(&mut w, c, SLOT_MAIN, MELEE);
    wield(&mut w, c, SLOT_OFFHAND, MELEE);
    set_cooldown(&mut w, c, TOUGH, 30.0, "");
    (w, c)
}

/// When a creature is saved, the abilities shall write its talents, its spells and its skills, each in its list's
/// order, and no item ability. [`SaveToStruct` 0x0071BA40: the fields 0x3FB2, 0x3FB1, 0x3FB3 at 0x00B17490, their
/// enable bytes 1, 1, 1, 0 at 0x00B174A0]
#[test]
fn a_save_writes_the_three_lists_in_order() {
    let (w, c) = saved_creature();
    assert_eq!(
        lists_written(&w, c),
        [vec![DUAL_FINESSE, TOUGH], vec![SPELL], vec![SKILL]]
    );
}

/// When a creature is saved, the passives shall write its properties with the unconditional passives in the modifiers
/// and the conditional ones out, the live creature unchanged. [`SaveToStruct` 0x0071BA40: 0x0071BB0D, 0x0071BB3D, the
/// currents put back after the write; `ApplyPassive` 0x0071B600]
#[test]
fn a_save_writes_the_unconditional_passives_alone() {
    let (w, c) = saved_creature();
    let saved = as_saved(&w, &rows(), c);
    assert_eq!(written(&saved, ATTACK, MODIFIER), 0.0, "the conditional passive out");
    assert_eq!(written(&saved, ARMOUR, MODIFIER), 11.0, "the unconditional ones in");
    assert_eq!(modifier(&w, c, ATTACK), 5.0, "the live creature as it was");
    // A health passive's swap: taken off clamps the current to the lower total, put back on at full raises it again; a
    // conditional mana passive taken off clamps mana's current.
    let swap = TableRows::default()
        .int(abi_base::ID, "Passive_ID", 1, 1)
        .int(passive_abilities::ID, "Conditional", 1, 0)
        .int(passive_abilities::ID, "Prop1", 1, HEALTH)
        .float(passive_abilities::ID, "Modifier1", 1, 20.0)
        .int(abi_base::ID, "Passive_ID", 2, 2)
        .int(passive_abilities::ID, "Conditional", 2, 8)
        .int(passive_abilities::ID, "Prop1", 2, MANA_STAMINA)
        .float(passive_abilities::ID, "Modifier1", 2, 10.0);
    struct Case {
        name: &'static str,
        health: f32,
        written_health: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "one short of full: written full by the top-up", health: 119.0, written_health: 120.0 },
        Case { name: "full: written full", health: 120.0, written_health: 120.0 },
        Case { name: "below the passive's amount: clamped, not topped up", health: 90.0, written_health: 90.0 },
    ];
    for case in cases {
        let (mut w, c) = scene();
        listed(&mut w, c, AbilityType::Talent, 1);
        listed(&mut w, c, AbilityType::Talent, 2);
        standing_at(&mut w, c, WeaponStyle::DualWeapons);
        health(&mut w, c, 100.0, 100.0);
        add_modifier(&mut w, c, HEALTH, 20.0);
        health(&mut w, c, 100.0, case.health);
        mana(&mut w, c, 50.0, 50.0);
        add_modifier(&mut w, c, MANA_STAMINA, 10.0);
        mana(&mut w, c, 50.0, 60.0);
        let saved = as_saved(&w, &swap, c);
        assert_eq!(written(&saved, HEALTH, CURRENT), case.written_health, "{}", case.name);
        assert_eq!(
            written(&saved, MANA_STAMINA, MODIFIER),
            0.0,
            "{}: the conditional passive out",
            case.name
        );
        assert_eq!(
            written(&saved, MANA_STAMINA, CURRENT),
            50.0,
            "{}: clamped by its taking off",
            case.name
        );
        assert_eq!(
            (current(&w, c, HEALTH), current(&w, c, MANA_STAMINA)),
            (case.health, 60.0),
            "{}: live",
            case.name
        );
    }
}

/// After a creature is read from a save, the abilities shall hold the saved lists in order, no passive added, no event,
/// every cooldown at 0, and the modes on exactly the saved ones. [`LoadFromStruct` 0x0071EDC0: 0x0071EE48, 0x0071EE9E,
/// 0x0071EEC5; `CCCreature::Load` 0x006ABDC0 (the loading word, creature +0xC58), `AddAbility` 0x0071EC77]
#[test]
fn a_creature_read_from_a_save_holds_the_saved_lists_and_modes() {
    let (w, c) = saved_creature();
    let [talents, spells, skills] = lists_written(&w, c);
    let (mut w, c) = scene();
    in_modes(&mut w, c, &[BLOOD_MAGIC]);
    rule(&mut w, |f| {
        load_from_struct(&mut f.game, c, &talents, &spells, &skills, &[MODE])
    });
    assert_eq!(held(&w, c, AbilityType::Talent), [DUAL_FINESSE, TOUGH]);
    assert_eq!(held(&w, c, AbilityType::Spell), [SPELL]);
    assert_eq!(held(&w, c, AbilityType::Skill), [SKILL]);
    assert_eq!(left(&mut w, c, TOUGH, ""), 0.0, "no cooldown runs");
    assert_eq!(modes(&w, c), [MODE], "the saved modes, the list emptied first");
    assert_eq!(modifier(&w, c, ARMOUR), 0.0, "a save's lists add no passive");
    assert!(told(&mut w).is_empty(), "no event");
}

/// When a creature read from a save has its weapons restored, the passives shall immediately put on the conditional
/// passives of the hands' style, the unconditional ones already in the saved modifiers not again. [`SaveToStruct`
/// 0x0071BA40; `OnItemEquipped` 0x006C16E0 into `ReapplyPassivesForCondition` 0x0071B970; the stats' style 0xFF from
/// the constructor 0x0071EA8F]
#[test]
fn a_restored_creature_takes_its_conditional_passives_from_its_weapons() {
    use crate::game::items::saved::{Holding, SavedItem};
    let (mut w, c) = scene();
    restored_modifiers(&mut w, c, &[(ATTACK, 6.0), (ARMOUR, 10.0)]);
    let tables = WithSwords(rows());
    let how = crate::game::abilities::giving::Acquisition::FromSave;
    rule_on(&mut w, Some(&tables), None, |f| {
        for a in [DUAL_FINESSE, TOUGH] {
            crate::game::abilities::giving::add_ability(&mut f.game, c, a, None, how);
        }
        properties_loaded(f.game.world, c);
        for slot in [SLOT_MAIN, SLOT_OFFHAND] {
            let sword = SavedItem {
                resref: "sword".into(),
                stack: 1,
                ..Default::default()
            };
            crate::game::items::saved::restore_item(&mut f.game, c, &sword, Holding::Slot { slot, set: 0 });
        }
    });
    assert_eq!(style(&w, c), WeaponStyle::DualWeapons);
    assert_eq!(modifier(&w, c, ATTACK), 11.0, "the conditional passive on");
    assert_eq!(modifier(&w, c, ARMOUR), 10.0, "the unconditional one not again");
    give(&mut w, c, SPELL);
    assert_eq!(
        modifier(&w, c, ARMOUR),
        11.0,
        "an ability given after: its own passive alone"
    );
}
