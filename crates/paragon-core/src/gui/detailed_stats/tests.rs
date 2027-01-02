use std::collections::HashMap;
use std::sync::Arc;

use crate::game::abilities::held::AbilityType;
use crate::game::abilities::passives::WeaponStyle;
use crate::game::data_arrays::{Float, Int};
use crate::game::effects::{
    DURATION_EQUIPPED, DURATION_PERMANENT, DURATION_TEMPORARY, EffectData, TYPE_DECREASE_PROPERTY, TYPE_MODIFY_PROPERTY,
};
use crate::game::items::{ItemData, ItemTemplate, SLOT_CHEST};
use crate::math::Vec3;
use crate::scripting::commands::names::{EFFECT_MODIFY_PROPERTY, ENGINE_APPLY_EFFECT_ON_OBJECT, HAS_ABILITY};
use crate::scripting::events::Scripts;
use crate::scripting::machine::{Op, Script};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::tables::{
    abi_base, cla_data, injuries, item_sets, itemstatdefines, itemstats, materialrules, materialtypes,
    passive_abilities, properties, ranges,
};
use crate::test_support::TableRows;
use crate::world::World;
use crate::world::game::Data;
use crate::world::properties::definitions::{Row, Rows};
use crate::world::properties::property::Kind;
use crate::world::properties::{BASE, MODIFIER};
use crate::world::state::object::{ObjectType, TlkString};

use super::breakdown::stat_breakdown;
use super::format::{colored_delta, format_property_delta};
use super::props::PROP_RANGED_AIM_SPEED;
use super::{
    DetailedStats, TooltipTheme, annotate_tlk_string, annotate_tlk_string_themed, deduplicate_breakdown_summary_lines,
    format_stat_breakdown_html, item_set_bonus_html,
};

const PROP_STR: i32 = 1;
const PROP_DEX: i32 = 2;
const PROP_ATTACK: i32 = 9;
const PROP_DEFENSE: i32 = 10;
const PROP_ARMOR: i32 = 11;
const PROP_ATTACK_SPEED: i32 = 31;
const PROP_FATIGUE: i32 = 41;
const PROP_FIRE_RES: i32 = 42;

const STR_ARMOR_DESC: u32 = 377_758;
const STR_DEFENSE_DESC: u32 = 377_759;
const STR_SHIELD_DEF_DESC: u32 = 500_001;
const STR_SHIELD_EXP_DESC: u32 = 500_002;
const STR_INJURY_DESC: u32 = 500_003;
const STR_SPEC_DESC: u32 = 500_004;
const STR_SET_TIP: u32 = 384_278;

const ABILITY_SHIELD_DEFENSE: i32 = 4001;
const ABILITY_SHIELD_EXPERTISE: i32 = 4002;
const ABILITY_ROCK_ARMOR: i32 = 4003;
const ABILITY_PASSIVE_TOUGH: i32 = 4004;
const ABILITY_SPEC_PASSIVE: i32 = 4005;
const ABILITY_ITEM_SET: i32 = 200_253;

fn make_world_with_props() -> (World, u32, u32) {
    let mut w = World::default();
    let attr = |min, max, link| Row {
        kind: Kind::Attribute,
        min,
        max,
        link,
        regen: 0,
        regen_combat: 0,
    };
    let rows: Rows = HashMap::from([
        (PROP_STR, attr(0.0, 100.0, 0)),
        (PROP_DEX, attr(0.0, 100.0, 0)),
        (paragon_types::constants::property::WILLPOWER, attr(0.0, 100.0, 0)),
        (paragon_types::constants::property::CUNNING, attr(0.0, 100.0, 0)),
        (paragon_types::constants::property::CONSTITUTION, attr(0.0, 100.0, 0)),
        (paragon_types::constants::property::MANA_STAMINA, attr(0.0, 1000.0, 7)),
        (PROP_ATTACK, attr(0.0, 500.0, 1)),
        (PROP_DEFENSE, attr(0.0, 100.0, 2)),
        (PROP_ARMOR, attr(0.0, 200.0, 0)),
        (13, attr(0.0, 200.0, 0)),
        (14, attr(-100.0, 100.0, 0)),
        (
            paragon_types::constants::property::MELEE_CRIT_CHANCE,
            attr(0.0, 100.0, 0),
        ),
        (27, attr(0.0, 10.0, 0)),
        (PROP_ATTACK_SPEED, attr(-0.5, 0.5, 0)),
        (PROP_FATIGUE, attr(-100.0, 200.0, 0)),
        (PROP_FIRE_RES, attr(-100.0, 75.0, 0)),
    ]);
    w.set_property_rows(rows);
    let area = w.add(ObjectType::Area, "area", "", OBJECT_INVALID, Vec3::ZERO);
    let hero = w.add(ObjectType::Creature, "hero", "", area, Vec3::ZERO);
    (w, area, hero)
}

#[derive(Default)]
struct TestData {
    rows: TableRows,
    strings: HashMap<i32, String>,
}

impl TestData {
    fn string(mut self, id: i32, text: &str) -> Self {
        self.strings.insert(id, text.to_owned());
        self
    }
}

impl Data for TestData {
    fn m2da_int(&self, table: i32, column: &str, row: i32, extra: &str) -> Option<i32> {
        self.rows.m2da_int(table, column, row, extra)
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, extra: &str) -> Option<f32> {
        self.rows.m2da_float(table, column, row, extra)
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, extra: &str) -> Option<String> {
        self.rows.m2da_string(table, column, row, extra)
    }
    fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
        self.rows.m2da_int_hashed(table, column_hash, row)
    }
    fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
        self.rows.m2da_float_hashed(table, column_hash, row)
    }
    fn m2da_string_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<String> {
        self.rows.m2da_string_hashed(table, column_hash, row)
    }
    fn m2da_rows(&self, table: i32, extra: &str) -> Option<i32> {
        self.rows.m2da_rows(table, extra)
    }
    fn m2da_row_id(&self, table: i32, index: i32, extra: &str) -> Option<i32> {
        self.rows.m2da_row_id(table, index, extra)
    }
    fn string(&self, id: i32) -> Option<String> {
        self.strings.get(&id).cloned()
    }
}

fn make_tables() -> TestData {
    let rows = TableRows::default()
        // Properties table
        .ids(
            properties::ID,
            &[
                PROP_STR,
                PROP_DEX,
                PROP_ATTACK,
                PROP_DEFENSE,
                PROP_ARMOR,
                PROP_ATTACK_SPEED,
                PROP_FATIGUE,
                PROP_FIRE_RES,
            ],
        )
        .int(properties::ID, "NameStrID", PROP_STR, 1001)
        .int(properties::ID, "NameStrID", PROP_DEX, 1002)
        .int(properties::ID, "NameStrID", PROP_ATTACK, 1009)
        .int(properties::ID, "NameStrID", PROP_DEFENSE, 1010)
        .int(properties::ID, "NameStrID", PROP_ARMOR, 1011)
        .int(properties::ID, "NameStrID", PROP_FATIGUE, 1041)
        .int(properties::ID, "NameStrID", PROP_FIRE_RES, 1042)
        .int(properties::ID, "DescStrID", PROP_ARMOR, STR_ARMOR_DESC as i32)
        .int(properties::ID, "DescStrID", PROP_DEFENSE, STR_DEFENSE_DESC as i32)
        // Item stat tables: base_item 10, material_type 1 -> material 1 -> +12.5 Armor
        .ids(itemstatdefines::ID, &[1])
        .text(itemstatdefines::ID, "Label", 1, "Armor")
        .int(itemstatdefines::ID, "CreatureProp", 1, PROP_ARMOR)
        .int(materialtypes::ID, "Material", 1, 1)
        .float(itemstats::ID, "Armor", 10, 10.0)
        .float(materialrules::ID, "Armor", 1, 1.25)
        // Abilities
        .ids(
            abi_base::ID,
            &[
                ABILITY_SHIELD_DEFENSE,
                ABILITY_SHIELD_EXPERTISE,
                ABILITY_ROCK_ARMOR,
                ABILITY_PASSIVE_TOUGH,
                ABILITY_SPEC_PASSIVE,
                ABILITY_ITEM_SET,
            ],
        )
        .int(abi_base::ID, "TooltipStrRef", ABILITY_ITEM_SET, STR_SET_TIP as i32)
        .int(abi_base::ID, "NameStrRef", ABILITY_SHIELD_DEFENSE, 2001)
        .int(
            abi_base::ID,
            "DescStrRef",
            ABILITY_SHIELD_DEFENSE,
            STR_SHIELD_DEF_DESC as i32,
        )
        .int(abi_base::ID, "AbilityType", ABILITY_SHIELD_DEFENSE, 1)
        .int(abi_base::ID, "UseType", ABILITY_SHIELD_DEFENSE, 2)
        .float(abi_base::ID, "Cost", ABILITY_SHIELD_DEFENSE, 30.0)
        .float(abi_base::ID, "CostUpkeep", ABILITY_SHIELD_DEFENSE, 50.0)
        .float(abi_base::ID, "Cooldown", ABILITY_SHIELD_DEFENSE, 10.0)
        .int(abi_base::ID, "Range", ABILITY_SHIELD_DEFENSE, 1)
        .text(
            abi_base::ID,
            "SpellScript",
            ABILITY_SHIELD_DEFENSE,
            "test_shield_modal.ncs",
        )
        .int(abi_base::ID, "NameStrRef", ABILITY_SHIELD_EXPERTISE, 2002)
        .int(
            abi_base::ID,
            "DescStrRef",
            ABILITY_SHIELD_EXPERTISE,
            STR_SHIELD_EXP_DESC as i32,
        )
        .int(abi_base::ID, "AbilityType", ABILITY_SHIELD_EXPERTISE, 1)
        .int(abi_base::ID, "UseType", ABILITY_SHIELD_EXPERTISE, 3)
        .int(abi_base::ID, "NameStrRef", ABILITY_ROCK_ARMOR, 2003)
        .int(abi_base::ID, "NameStrRef", ABILITY_PASSIVE_TOUGH, 2004)
        .int(abi_base::ID, "AbilityType", ABILITY_PASSIVE_TOUGH, 1)
        .int(abi_base::ID, "Passive_ID", ABILITY_PASSIVE_TOUGH, 1)
        .int(abi_base::ID, "Passive_ID", ABILITY_SPEC_PASSIVE, 2)
        // Passive abilities
        .int(passive_abilities::ID, "Conditional", 1, 0)
        .int(passive_abilities::ID, "Prop1", 1, PROP_ARMOR)
        .float(passive_abilities::ID, "Modifier1", 1, 3.0)
        .int(passive_abilities::ID, "Conditional", 2, 0)
        .int(passive_abilities::ID, "Prop1", 2, PROP_DEFENSE)
        .float(passive_abilities::ID, "Modifier1", 2, 4.0)
        // Ranges
        .float(ranges::ID, "PrimaryRange", 1, 5.0)
        // Injuries
        .ids(injuries::ID, &[2])
        .int(injuries::ID, "Effect", 2, TYPE_MODIFY_PROPERTY)
        .int(injuries::ID, "effect_int1", 2, PROP_ATTACK_SPEED)
        .float(injuries::ID, "effect_float1", 2, 0.2)
        .int(injuries::ID, "NameStrRef", 2, 3001)
        .int(injuries::ID, "TooltipStrRef", 2, STR_INJURY_DESC as i32)
        // Specialization
        .ids(cla_data::ID, &[10])
        .int(cla_data::ID, "DescStrRef", 10, STR_SPEC_DESC as i32)
        .int(cla_data::ID, "StartingAbility1", 10, ABILITY_SPEC_PASSIVE)
        // Item set
        .ids(item_sets::ID, &[2])
        .text(item_sets::ID, "Label", 2, "Effort")
        .int(item_sets::ID, "Prop1", 2, PROP_FATIGUE)
        .float(item_sets::ID, "Prop1Value", 2, -10.0);

    TestData {
        rows,
        strings: HashMap::new(),
    }
    .string(1001, "Strength")
    .string(1002, "Dexterity")
    .string(1009, "Attack")
    .string(1010, "Defense")
    .string(1011, "Armor")
    .string(1041, "Fatigue")
    .string(1042, "Fire Resistance")
    .string(2001, "Shield Defense")
    .string(2002, "Shield Expertise")
    .string(2003, "Rock Armor")
    .string(2004, "Iron Skin")
    .string(3001, "Wrenched Limb")
}

#[test]
fn disabled_by_default_and_leaves_text_unchanged() {
    let (mut w, _, hero) = make_world_with_props();
    let tables = make_tables();
    assert!(!w.detailed_stats());
    let text = annotate_tlk_string(&mut w, &tables, None, Some(hero), STR_ARMOR_DESC, "Base desc.".into());
    assert_eq!(text, "Base desc.");
}

#[test]
fn live_armor_breakdown_reconciles_all_sources_to_exact_total() {
    let (mut w, area, hero) = make_world_with_props();
    let tables = make_tables();
    w.set_detailed_stats(true);

    // Base armor = 2.0
    w.store_property(hero, PROP_ARMOR, BASE, 2.0);

    // Equipped chest armor: base_item 10, material 1 -> +12.5 Armor
    let chest = w.add(ObjectType::Item, "plate", "", area, Vec3::ZERO);
    w.get_mut(chest).unwrap().name = TlkString {
        strref: None,
        text: Some("Juggernaut Plate".to_owned()),
    };
    w.insert_part(
        chest,
        ItemData::of(&ItemTemplate {
            base_item: 10,
            material: 1,
            ..ItemTemplate::default()
        }),
    );
    w.holdings_mut(hero).unwrap().equipped.insert(SLOT_CHEST, chest);

    // Equipped item bonus property effect (+2.0 Armor from chest)
    let mut item_eff = EffectData {
        id: 1,
        kind: TYPE_MODIFY_PROPERTY,
        creator: chest,
        duration_type: DURATION_EQUIPPED,
        ..EffectData::default()
    };
    item_eff.script.set(Int::at(0), PROP_ARMOR);
    item_eff.script.set(Float::at(0), 2.0);
    w.effects_mut(hero).unwrap().with_invalid_mut().push(item_eff);

    // Sustained spell effect: Rock Armor (+5.0 Armor)
    let mut spell_eff = EffectData {
        id: 2,
        kind: TYPE_MODIFY_PROPERTY,
        creator: hero,
        ability: ABILITY_ROCK_ARMOR,
        duration_type: DURATION_PERMANENT,
        ..EffectData::default()
    };
    spell_eff.script.set(Int::at(0), PROP_ARMOR);
    spell_eff.script.set(Float::at(0), 5.0);
    w.effects_mut(hero).unwrap().with_invalid_mut().push(spell_eff);

    // Passive ability: Iron Skin (+3.0 Armor)
    w.abilities_mut(hero)
        .unwrap()
        .give(AbilityType::Talent, ABILITY_PASSIVE_TOUGH);
    w.abilities_mut(hero).unwrap().stand_at(WeaponStyle::OneWeapon);

    // Total modifier = 12.5 + 2.0 + 5.0 + 3.0 + 1.5 (unexplained "Other" bonus) = 24.0; Total = 26.0
    w.store_property(hero, PROP_ARMOR, MODIFIER, 24.0);

    let bd = stat_breakdown(&w, &tables, hero, PROP_ARMOR).expect("breakdown");
    assert!((bd.base - 2.0).abs() < 0.01);
    assert!((bd.total - 26.0).abs() < 0.01);
    let sum: f32 = bd.base
        + bd.contributions
            .iter()
            .map(super::breakdown::StatContribution::combined_amount)
            .sum::<f32>();
    assert!((sum - bd.total).abs() < 0.01, "rows must sum to total: {bd:?}");
    // Equipped item bonus (+2.0) is grouped directly onto Juggernaut Plate (+12.5) and sorted descending by combined
    // contribution (Juggernaut Plate 14.5 -> Rock Armor 5.0 -> Iron Skin 3.0 -> Other 1.5).
    let labels: Vec<&str> = bd.contributions.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["Juggernaut Plate", "Rock Armor", "Iron Skin", "Other"]);
    assert!((bd.contributions[0].amount - 12.5).abs() < 0.01);
    assert_eq!(bd.contributions[0].bonus, Some(2.0));
    assert!((bd.contributions[1].amount - 5.0).abs() < 0.01);
    assert!((bd.contributions[2].amount - 3.0).abs() < 0.01);
    assert!((bd.contributions[3].amount - 1.5).abs() < 0.01);

    let html = annotate_tlk_string(
        &mut w,
        &tables,
        None,
        Some(hero),
        STR_ARMOR_DESC,
        "Reduces damage.".into(),
    );
    assert!(
        html.ends_with("<br><br>Reduces damage."),
        "primary breakdown sits before original prose: {html}"
    );
    assert!(
        html.starts_with("<paragon-total title='Armor' value='26' tone='good'/>"),
        "{html}"
    );
    assert!(
        !html.contains("<font size='12'>Armor"),
        "primary stat title must not be repeated: {html}"
    );
    assert!(!html.contains("Total\t"), "total lives in header parens: {html}");
    assert!(html.contains("<textformat tabstops='"), "{html}");
    // Finalizing with the tooltip's `<header>Armor</header>` hoists green `(26)` as one span into the header and strips the marker.
    let finalized = deduplicate_breakdown_summary_lines(&format!("<header>Armor</header>{html}"));
    assert!(
        finalized.starts_with("<header>Armor<font color='#6BE06B'> (26)</font></header><textformat ")
            && !finalized.contains("paragon-total"),
        "header must receive green (26) as a single unit without duplicating Armor: {finalized}"
    );
    // Unmodified stat still hoists a neutral `(total)` into `<header>` without emitting breakdown rows.
    let unmod = deduplicate_breakdown_summary_lines(
        "<header>Health</header><paragon-total value='140'/>How much damage a character can sustain.",
    );
    assert_eq!(
        unmod,
        "<header>Health (140)</header>How much damage a character can sustain."
    );
    // Penalized stat colors the whole `(total)` unit red.
    let penalized = deduplicate_breakdown_summary_lines(
        "<header>Fatigue</header><paragon-total value='3.6%' tone='bad'/>Increases cost.",
    );
    assert_eq!(
        penalized,
        "<header>Fatigue<font color='#E05555'> (3.6%)</font></header>Increases cost."
    );
    // Fatigue header total stays red whenever total Fatigue > 0 even when `-Fatigue` talents reduce armor's
    // `EquipmentBase` fatigue (e.g. 23.2% armor + 2% Threaten - 10% Powerful + 6.32% Other = 21.52% -> red, not green).
    let fatigue_bd = super::breakdown::StatBreakdown {
        property: PROP_FATIGUE,
        is_percent: true,
        base: 0.0,
        contributions: vec![
            super::breakdown::StatContribution {
                kind: super::breakdown::ContributionKind::EquipmentBase,
                label: "Wade's Superior Heavy Dragonscale".into(),
                amount: 18.2,
                detail: None,
                bonus: None,
            },
            super::breakdown::StatContribution {
                kind: super::breakdown::ContributionKind::EquipmentBase,
                label: "Boots of Diligence".into(),
                amount: 2.81,
                detail: None,
                bonus: None,
            },
            super::breakdown::StatContribution {
                kind: super::breakdown::ContributionKind::EquipmentBase,
                label: "Gloves of Diligence".into(),
                amount: 2.19,
                detail: None,
                bonus: None,
            },
            super::breakdown::StatContribution {
                kind: super::breakdown::ContributionKind::Source,
                label: "Threaten".into(),
                amount: 2.0,
                detail: None,
                bonus: None,
            },
            super::breakdown::StatContribution {
                kind: super::breakdown::ContributionKind::Source,
                label: "Powerful".into(),
                amount: -10.0,
                detail: None,
                bonus: None,
            },
            super::breakdown::StatContribution {
                kind: super::breakdown::ContributionKind::Other,
                label: "Other".into(),
                amount: 6.32,
                detail: None,
                bonus: None,
            },
        ],
        raw_total: 21.52,
        total: 21.52,
        clamped_from: None,
    };
    assert_eq!(
        super::format::breakdown_header_total(&fatigue_bd),
        ("21.52%".to_owned(), Some(false)),
        "positive net Fatigue must be red even when modifiers partially offset armor EquipmentBase"
    );
    let mut neg_fatigue_bd = fatigue_bd.clone();
    neg_fatigue_bd.total = -5.0;
    neg_fatigue_bd.raw_total = -5.0;
    assert_eq!(
        super::format::breakdown_header_total(&neg_fatigue_bd),
        ("-5%".to_owned(), Some(true)),
        "net negative Fatigue is beneficial and should be green"
    );
    let mut zero_fatigue_bd = fatigue_bd;
    zero_fatigue_bd.total = 0.0;
    zero_fatigue_bd.raw_total = 0.0;
    assert_eq!(
        super::format::breakdown_header_total(&zero_fatigue_bd),
        ("0%".to_owned(), None),
        "0% net Fatigue should be neutral"
    );
    // Negative totals use a non-breaking en-dash inside the colored `(–total)` unit so Ruffle never splits after `-`.
    let neg_res = deduplicate_breakdown_summary_lines(
        "<paragon-total title='Odolnost proti mentálnímu poškození' value='-21%' tone='bad'/>Desc.",
    );
    assert_eq!(
        neg_res,
        "<header>Odolnost proti mentálnímu poškození<font color='#E05555'> (\u{2013}21%)</font></header>Desc."
    );
    // Grouped bonus sits directly beneath Juggernaut Plate with consistent 1-decimal formatting across the column.
    let plate_pos = html.find("Juggernaut Plate").expect("plate");
    let bonus_pos = html.find("  Bonus").expect("grouped bonus");
    let rock_pos = html.find("Rock Armor").expect("rock armor");
    assert!(plate_pos < bonus_pos && bonus_pos < rock_pos, "{html}");
    // Equipped item base stat renders unsigned in default color (`12.5`), while its grouped bonus (`+2.0`) and
    // ability bonuses render green with `+`.
    assert!(
        html.contains("\t12.5</textformat>")
            && !html.contains("+12.5")
            && html.contains("<font color='#6BE06B'>+2.0</font>"),
        "{html}"
    );

    // Base-only breakdown with no modifiers is skipped cleanly.
    let bare = super::breakdown::StatBreakdown {
        property: 50,
        is_percent: false,
        base: 44.88,
        contributions: Vec::new(),
        raw_total: 44.88,
        total: 44.88,
        clamped_from: None,
    };
    assert_eq!(format_stat_breakdown_html(&bare), "");
}

#[test]
fn defense_breakdown_shows_dexterity_engine_link_timed_debuff_and_cap() {
    let (mut w, _, hero) = make_world_with_props();
    let tables = make_tables();
    w.set_detailed_stats(true);

    w.store_property(hero, PROP_DEX, BASE, 24.0); // +14 Defense from Dexterity
    w.store_property(hero, PROP_DEFENSE, BASE, 90.0);
    // Temporary debuff (-5 Defense, 12s left)
    let mut debuff = EffectData {
        id: 10,
        kind: TYPE_DECREASE_PROPERTY,
        creator: hero,
        ability: ABILITY_ROCK_ARMOR,
        duration_type: DURATION_TEMPORARY,
        duration_ms: 20_000,
        elapsed_ms: 8_000,
        ..EffectData::default()
    };
    debuff.script.set(Int::at(0), PROP_DEFENSE);
    debuff.script.set(Float::at(0), -5.0);
    w.effects_mut(hero).unwrap().with_invalid_mut().push(debuff);
    // Add +10 modifier so raw_total = 90 + 14 + 10 = 114, capped at max 100!
    w.store_property(hero, PROP_DEFENSE, MODIFIER, 10.0);

    let bd = stat_breakdown(&w, &tables, hero, PROP_DEFENSE).expect("breakdown");
    assert!(
        bd.contributions
            .iter()
            .any(|c| c.label == "Dexterity" && c.detail.as_deref() == Some("24") && (c.amount - 14.0).abs() < 0.01)
    );
    assert!(
        bd.contributions
            .iter()
            .any(|c| c.detail.as_deref() == Some("12s") && (c.amount + 5.0).abs() < 0.01)
    );
    assert_eq!(bd.total, 100.0);
    assert_eq!(bd.clamped_from, Some(114.0));
}

#[test]
fn gda_details_cover_injuries_specializations_ability_fatigue_cost_and_item_sets() {
    let (mut w, area, hero) = make_world_with_props();
    let tables = make_tables();
    w.set_detailed_stats(true);
    w.store_property(hero, PROP_FATIGUE, MODIFIER, 20.0);

    // Injury: Wrenched Limb (+0.20 AttackSpeedModifier -> 1/1.2 - 1 = -16.7% Attack Speed)
    let injury_html = annotate_tlk_string(&mut w, &tables, None, Some(hero), STR_INJURY_DESC, "Hurt.".into());
    assert!(injury_html.contains("Attack speed"), "{injury_html}");
    assert!(injury_html.contains("-16.7%"), "{injury_html}");

    // Specialization bonus
    let spec_html = annotate_tlk_string(&mut w, &tables, None, Some(hero), STR_SPEC_DESC, "Spec.".into());
    assert!(spec_html.contains("Specialization Bonus"), "{spec_html}");
    assert!(spec_html.contains("Defense"), "{spec_html}");
    assert!(spec_html.contains("+4"), "{spec_html}");

    // Ability GDA details omit redundant Cost/Upkeep/Fatigue/Cooldown/Range (DAO already displays them at the top)
    // and show only non-redundant details such as passive bonuses and AoE radius.
    let abi_html = annotate_tlk_string(&mut w, &tables, None, Some(hero), STR_SHIELD_DEF_DESC, "Defend.".into());
    assert!(!abi_html.contains("Upkeep"), "must not duplicate Upkeep: {abi_html}");
    assert!(
        !abi_html.contains("Cooldown"),
        "must not duplicate Cooldown: {abi_html}"
    );
    assert!(!abi_html.contains("Range"), "must not duplicate Range: {abi_html}");

    // Item set bonus via ITEM_SET local variable: clean `Set Bonus` header (no designer label parenthetical)
    // formatted separately for hover tooltips (`Dark`) and item examine (`ItemExamine`).
    let boots = w.add(ObjectType::Item, "effort_boots", "", area, Vec3::ZERO);
    w.script_state_mut(boots)
        .unwrap()
        .locals
        .ints
        .insert("ITEM_SET".to_owned(), 2);
    let tooltip_html = item_set_bonus_html(&w, &tables, boots, TooltipTheme::Dark);
    assert!(tooltip_html.contains(">Set Bonus</font>"), "{tooltip_html}");
    assert!(
        !tooltip_html.contains("(Effort)"),
        "must not emit internal GDA label: {tooltip_html}"
    );
    assert!(tooltip_html.contains("tooltip_linebreak"), "{tooltip_html}");
    assert!(tooltip_html.contains("Fatigue"), "{tooltip_html}");
    assert!(tooltip_html.contains("-10%"), "{tooltip_html}");

    let examine_html = item_set_bonus_html(&w, &tables, boots, TooltipTheme::ItemExamine);
    assert!(examine_html.contains(">Set Bonus</font>"), "{examine_html}");
    assert!(examine_html.contains("itemexamine_linebreak"), "{examine_html}");
    assert!(examine_html.contains("Fatigue"), "{examine_html}");
    assert!(examine_html.contains("-10%"), "{examine_html}");

    // Effect-type item set bonus (val == 0.0 -> Effect(prop), e.g. Griffon 1050 = Flanking immunity).
    let tables_with_effect = TestData {
        rows: TableRows::default()
            .ids(item_sets::ID, &[1])
            .text(item_sets::ID, "Label", 1, "Griffon")
            .int(item_sets::ID, "Prop1", 1, 1050)
            .float(item_sets::ID, "Prop1Value", 1, 0.0),
        strings: HashMap::new(),
    };
    let griffon = w.add(ObjectType::Item, "griffon_helm", "", area, Vec3::ZERO);
    w.script_state_mut(griffon)
        .unwrap()
        .locals
        .ints
        .insert("ITEM_SET".to_owned(), 1);
    let griffon_html = item_set_bonus_html(&w, &tables_with_effect, griffon, TooltipTheme::ItemExamine);
    assert!(griffon_html.contains(">Set Bonus</font>"), "{griffon_html}");
    assert!(griffon_html.contains("Immune"), "{griffon_html}");
    assert!(griffon_html.contains("Flanking"), "{griffon_html}");
}

struct MapScripts(HashMap<String, Arc<Script>>);

impl Scripts for MapScripts {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(&name.to_ascii_lowercase()).cloned()
    }
}

/// Builds a synthetic modal script mimicking `Shield Defense`:
/// always applies `+10 Defense` to `OBJECT_SELF`, and if `HasAbility(OBJECT_SELF, SHIELD_EXPERTISE)` is true,
/// applies an additional `+5 Defense`.
fn shield_defense_script() -> Script {
    // Engine_ApplyEffectOnObject pops: arg0=durType(top), arg1=effect, arg2=target, arg3=dur, arg4=creator, arg5=ability
    // EffectModifyProperty always pops 6 args: arg0=prop1(top), arg1=val1, arg2=prop2, arg3=val2, arg4=prop3, arg5=val3
    let apply_def = |amount: f32| -> Vec<Op> {
        vec![
            Op::Const(Value::Int(ABILITY_SHIELD_DEFENSE)),
            Op::SelfObject,
            Op::Const(Value::Float(0.0)),
            Op::SelfObject,
            Op::Const(Value::Float(0.0)),
            Op::Const(Value::Int(0)),
            Op::Const(Value::Float(0.0)),
            Op::Const(Value::Int(0)),
            Op::Const(Value::Float(amount)),
            Op::Const(Value::Int(PROP_DEFENSE)),
            Op::Action {
                command: EFFECT_MODIFY_PROPERTY,
                args: 6,
            },
            Op::Const(Value::Int(DURATION_PERMANENT)),
            Op::Action {
                command: ENGINE_APPLY_EFFECT_ON_OBJECT,
                args: 6,
            },
        ]
    };

    let mut ops = apply_def(10.0);
    // Check HasAbility(OBJECT_SELF, ABILITY_SHIELD_EXPERTISE): pops arg0=object(top), arg1=ability
    ops.extend([
        Op::Const(Value::Int(ABILITY_SHIELD_EXPERTISE)),
        Op::SelfObject,
        Op::Action {
            command: HAS_ABILITY,
            args: 2,
        },
    ]);

    let bonus_body = apply_def(5.0);
    let body_bytes: i32 = bonus_body.iter().map(|o| o.encoded_size() as i32).sum();
    // Jz itself is 6 bytes, so jumping past Jz + bonus_body is 6 + body_bytes.
    ops.push(Op::Jz(6 + body_bytes));
    ops.extend(bonus_body);
    ops.push(Op::Retn);

    Script::assemble("test_shield_modal", ops)
}

#[test]
fn sandbox_probe_discovers_modal_effects_and_shield_expertise_reverse_synergy() {
    let (mut w, _, hero) = make_world_with_props();
    let tables = make_tables();
    w.set_detailed_stats(true);

    let mut scripts = MapScripts(HashMap::from([(
        "test_shield_modal".to_owned(),
        Arc::new(shield_defense_script()),
    )]));

    // 1. Hovering Shield Defense (caster does NOT yet have Shield Expertise):
    //    Shows +10 Defense (exact live effect for this character, without unlearned "(If learned)" clutter).
    let sd_html = annotate_tlk_string(
        &mut w,
        &tables,
        Some(&mut scripts),
        Some(hero),
        STR_SHIELD_DEF_DESC,
        "Defensive stance.".into(),
    );
    assert!(sd_html.contains("Defense"), "{sd_html}");
    assert!(sd_html.contains("+10"), "{sd_html}");
    assert!(!sd_html.contains("If learned"), "{sd_html}");
    assert!(!sd_html.contains("Scales with"), "{sd_html}");

    // 2. Learning Shield Expertise updates Shield Defense's live effect to +15 Defense.
    w.abilities_mut(hero)
        .unwrap()
        .give(AbilityType::Talent, ABILITY_SHIELD_EXPERTISE);
    let sd_learned_html = annotate_tlk_string(
        &mut w,
        &tables,
        Some(&mut scripts),
        Some(hero),
        STR_SHIELD_DEF_DESC,
        "Defensive stance.".into(),
    );
    assert!(sd_learned_html.contains("+15"), "{sd_learned_html}");

    // 3. Hovering Shield Expertise (a passive with NO SpellScript of its own!):
    //    Reverse synergy index discovers `Effects` -> `Shield Defense` -> `  Defense +5` with legible parchment colors
    //    and no muted gray text!
    let se_html = annotate_tlk_string_themed(
        &mut w,
        &tables,
        Some(&mut scripts),
        Some(hero),
        STR_SHIELD_EXP_DESC,
        "Improves shield abilities.".into(),
        TooltipTheme::Parchment,
    );
    assert!(se_html.contains("<font size='14'>Effects (Self)</font>"), "{se_html}");
    assert!(!se_html.contains("Synergy Effects"), "{se_html}");
    assert!(!se_html.contains("Active:"), "{se_html}");
    assert!(!se_html.contains("#A8A090"), "must not use gray muted font: {se_html}");
    let sd_group = se_html.find("Shield Defense").expect("grouped under Shield Defense");
    let def_row = se_html.find("  Defense").expect("indented Defense row");
    assert!(sd_group < def_row, "{se_html}");
    assert!(
        se_html.contains("<font color='#1E6B24'>+5</font>"),
        "expected parchment forest green for +5: {se_html}"
    );
}

#[test]
fn ranged_aim_speed_treats_negative_as_good_and_themes_use_legible_colors() {
    // Ranged Aim Speed is aim time in seconds: negative (-1s) is faster/good, positive (+1.5s) is slower/bad.
    let (neg_val, neg_good) = format_property_delta(PROP_RANGED_AIM_SPEED, -1.0);
    assert_eq!(neg_val, "-1s");
    assert!(neg_good, "negative aim time is faster/beneficial");

    let (pos_val, pos_good) = format_property_delta(PROP_RANGED_AIM_SPEED, 1.5);
    assert_eq!(pos_val, "+1.5s");
    assert!(!pos_good, "positive aim time is slower/detrimental");

    assert_eq!(
        colored_delta(&neg_val, neg_good, TooltipTheme::Parchment),
        "<font color='#1E6B24'>-1s</font>"
    );
    assert_eq!(
        colored_delta(&pos_val, pos_good, TooltipTheme::Parchment),
        "<font color='#990000'>+1.5s</font>"
    );
    assert_eq!(
        colored_delta(&neg_val, neg_good, TooltipTheme::Dark),
        "<font color='#6BE06B'>-1s</font>"
    );
    assert_eq!(
        colored_delta(&pos_val, pos_good, TooltipTheme::Dark),
        "<font color='#E05555'>+1.5s</font>"
    );
    assert_eq!(
        colored_delta(&neg_val, neg_good, TooltipTheme::ConsolePanel),
        "<font color='#6BE06B'>-1s</font>"
    );
    assert_eq!(
        colored_delta(&pos_val, pos_good, TooltipTheme::ConsolePanel),
        "<font color='#E05555'>+1.5s</font>"
    );
}

#[test]
fn console_panel_theme_uses_18pt_columns_gold_header_and_no_formula_underline() {
    let html = super::format::format_section_html(
        "Effects (Area)",
        &[
            ("Fire damage".into(), "69.8".into(), "69.8".into()),
            ("Duration".into(), "5.5s".into(), "5.5s".into()),
            ("Cone length".into(), "10m".into(), "10m".into()),
        ],
        TooltipTheme::ConsolePanel,
    );
    assert!(
        html.contains("<font size='20' color='#CEB874'>Effects (Area)</font>"),
        "console section header must be 20pt gold above 18pt body: {html}"
    );
    assert!(
        html.contains("<img src='img://daogp_abilities_IB2'"),
        "console section must use native console header divider: {html}"
    );
    // Extract Fire damage tabstop and ensure it clears the 18pt label (~116px) with comfortable margin.
    let marker = "<textformat tabstops='";
    let start = html.find(marker).expect("tabstops") + marker.len();
    let end = start + html[start..].find('\'').expect("closing quote");
    let stop: f32 = html[start..end].parse().expect("float tabstop");
    assert!(
        stop >= 140.0,
        "18pt 'Fire damage' tabstop must leave clear separation before '69.8', got {stop}: {html}"
    );
    assert_eq!(
        super::specs::wrap_formula("69.8".to_owned(), Some("100 + Spellpower"), TooltipTheme::ConsolePanel),
        "69.8",
        "console panel must not add mouse-hover formula underlines"
    );
}

#[test]
fn console_examine_hoists_totals_strips_math_prefix_and_tightens_columns() {
    // 1. Attribute (`Strength`): hoists colored `(16)` as one span into header and drops redundant `14 + 2` prefix.
    let (hdr, body) = super::finalize_console_examine(
        Some("Strength"),
        "14 <font color='#00FF00'>+ 2</font>\n\n<paragon-total title='Strength' value='16' tone='good'/><textformat tabstops='160.0'>Base\t14</textformat><br><br>Strength measures prowess.",
    );
    assert_eq!(hdr.as_deref(), Some("Strength<font color='#6BE06B'> (16)</font>"));
    assert!(
        !body.contains("14 <font") && body.starts_with("<textformat"),
        "redundant 14 + 2 prefix must be stripped cleanly: {body}"
    );

    // 2. Resistance (`Physical Resistance`): hoists `(32)` into header.
    let (hdr, body) = super::finalize_console_examine(
        Some("Physical Resistance"),
        "<paragon-total title='Physical Resistance' value='32'/>Resists knockback.",
    );
    assert_eq!(hdr.as_deref(), Some("Physical Resistance (32)"));
    assert_eq!(body, "Resists knockback.");

    // 3. Mana / Health: collapses 4-space `"    ("` gap and keeps `(45 / 146)` ratio intact.
    let (hdr, body) = super::finalize_console_examine(
        Some("Mana    (45 / 146)"),
        "<paragon-total title='Mana' value='146' tone='bad'/>Base\t211",
    );
    assert_eq!(hdr.as_deref(), Some("Mana (45 / 146)"));
    assert_eq!(body, "Base\t211");

    // 4. Console stat breakdown columns fit content tightly rather than pinning numbers out to 315px.
    let bd = super::breakdown::StatBreakdown {
        property: paragon_types::constants::property::STRENGTH,
        base: 14.0,
        contributions: vec![super::breakdown::StatContribution {
            kind: super::breakdown::ContributionKind::Equipment,
            label: "Lloyd's Magic Ring".into(),
            amount: 2.0,
            detail: None,
            bonus: None,
        }],
        raw_total: 16.0,
        total: 16.0,
        clamped_from: None,
        is_percent: false,
    };
    let rows = super::format::format_stat_breakdown_inline_html(&bd, TooltipTheme::ConsolePanel).expect("rows");
    let marker = "<textformat tabstops='";
    let start = rows.find(marker).expect("tabstops") + marker.len();
    let end = start + rows[start..].find('\'').expect("quote");
    let stop: f32 = rows[start..end].parse().expect("float");
    assert!(
        (140.0..=230.0).contains(&stop),
        "console stat breakdown tabstop should sit near widest label instead of 315px edge, got {stop}: {rows}"
    );
}

#[test]
fn status_icon_tooltip_reads_live_active_effects_on_creature() {
    let (mut w, _, hero) = make_world_with_props();
    let tables = make_tables();
    w.set_detailed_stats(true);

    let mut eff = EffectData {
        id: 50,
        kind: TYPE_MODIFY_PROPERTY,
        creator: hero,
        ability: ABILITY_ITEM_SET,
        duration_type: DURATION_TEMPORARY,
        duration_ms: 15_000,
        elapsed_ms: 3_000,
        ..EffectData::default()
    };
    eff.script.set(Int::at(0), PROP_ARMOR);
    eff.script.set(Float::at(0), 4.0);
    eff.script.set(Int::at(1), PROP_FATIGUE);
    eff.script.set(Float::at(1), -10.0);
    w.effects_mut(hero).unwrap().with_invalid_mut().push(eff);

    let html = annotate_tlk_string(
        &mut w,
        &tables,
        None,
        Some(hero),
        STR_SET_TIP,
        "Matching equipment is providing an item-set bonus.".into(),
    );
    assert!(
        html.contains("<font size='12' color='#CEB874'>Effects</font><br><img src='tooltip_linebreak'"),
        "dark tooltips must draw gold Effects header + divider line: {html}"
    );
    assert!(html.contains("Armor") && html.contains("+4"), "{html}");
    assert!(html.contains("Fatigue") && html.contains("-10%"), "{html}");
    assert!(html.contains("Duration") && html.contains("12s"), "{html}");
}

#[test]
fn deduplicates_trailing_character_sheet_summary_lines_when_breakdown_present() {
    let both = concat!(
        "<header>Damage (main hand)</header>Desc.",
        "<br><br><font size='14'>Melee critical chance (11.2%)</font><br><img src='tooltip_linebreak' align='baseline' vspace='8'/><br>",
        "<textformat tabstops='154.0'>Precise Striking\t+8.0%</textformat>",
        "<br><br><font size='14'>Armor penetration (8)</font><br><img src='tooltip_linebreak' align='baseline' vspace='8'/><br>",
        "<textformat tabstops='179.9'>The Wicked Oath\t+1</textformat>",
        "\n\nMelee critical chance: 11.20%\nArmor penetration: 8"
    );
    let cleaned = deduplicate_breakdown_summary_lines(both);
    assert!(!cleaned.contains("Melee critical chance: 11.20%"), "{cleaned}");
    assert!(!cleaned.contains("Armor penetration: 8"), "{cleaned}");
    assert!(cleaned.ends_with("The Wicked Oath\t+1</textformat>"), "{cleaned}");

    // When only Armor penetration has a breakdown, Melee critical chance's summary line stays.
    let one = concat!(
        "<header>Damage (main hand)</header>Desc.",
        "<br><br><font size='14'>Armor penetration (8)</font><br><img src='tooltip_linebreak' align='baseline' vspace='8'/><br>",
        "<textformat tabstops='179.9'>The Wicked Oath\t+1</textformat>",
        "\n\nMelee critical chance: 5.00%\nArmor penetration: 8"
    );
    let partial = deduplicate_breakdown_summary_lines(one);
    assert!(partial.contains("Melee critical chance: 5.00%"), "{partial}");
    assert!(!partial.contains("Armor penetration: 8"), "{partial}");

    // Defense tooltip strips DAO's `(46 + 6)` from header and drops trailing `Missile deflection: 52`.
    let def = concat!(
        "<header>Defense (46 <font color='#00FF00'>+ 6</font>)</header>",
        "<paragon-total title='Defense' value='52' tone='good'/>",
        "<textformat tabstops='174.0'>Base\t40</textformat><br><br>Desc.",
        "<br><br><font size='12'>Missile deflection (52)</font><br><img src='tooltip_linebreak' align='baseline' vspace='8'/><br>",
        "<textformat tabstops='174.0'>Defense\t52</textformat>",
        "\n\nMissile deflection: 52"
    );
    let cleaned_def = deduplicate_breakdown_summary_lines(def);
    assert!(
        cleaned_def.starts_with("<header>Defense<font color='#6BE06B'> (52)</font></header>")
            && !cleaned_def.contains("46 + 6")
            && !cleaned_def.contains("Missile deflection: 52"),
        "Defense header must drop (46 + 6) and replace tiny Missile deflection line: {cleaned_def}"
    );

    // Damage (main hand) keeps its non-numeric `(main hand)` qualifier.
    let dmg = "<header>Damage (main hand)</header><paragon-total title='Damage' value='22.8' tone='good'/>Desc.";
    let cleaned_dmg = deduplicate_breakdown_summary_lines(dmg);
    assert!(
        cleaned_dmg.starts_with("<header>Damage (main hand)<font color='#6BE06B'> (22.8)</font></header>"),
        "Damage header must keep (main hand): {cleaned_dmg}"
    );

    // Dual-wielding Damage replaces combined `Damage (main hand) / Damage (offhand)` header with `Damage (main hand) (15.7)`.
    let dw_dmg = concat!(
        "<header>Damage (main hand) / Damage (offhand)</header>",
        "<paragon-total title='Damage (main hand)' value='15.7' tone='good' replace-header='1'/>",
        "<textformat tabstops='174.0'>Oathkeeper\t8.50</textformat>",
        "<br><br><font size='14' color='#CEB874'>Damage (offhand)<font color='#6BE06B'> (9.8)</font></font>",
        "<br><img src='tooltip_linebreak' align='baseline' vspace='8'/><br>",
        "<textformat tabstops='174.0'>Dagger\t5.00</textformat><br><br>Desc."
    );
    let cleaned_dw = deduplicate_breakdown_summary_lines(dw_dmg);
    assert!(
        cleaned_dw.starts_with("<header>Damage (main hand)<font color='#6BE06B'> (15.7)</font></header><textformat")
            && cleaned_dw.contains("Damage (offhand)<font color='#6BE06B'> (9.8)</font>")
            && !cleaned_dw.contains("/ Damage (offhand)"),
        "Dual-wielding Damage must split main hand and offhand into separate headers: {cleaned_dw}"
    );

    // Attribute tooltip replaces tiny `14 + 2` prefix with native `<header>Dexterity (16)</header>`.
    let dex = concat!(
        "14 <font color='#00FF00'>+ 2</font><br><br>",
        "<paragon-total title='Dexterity' value='16' tone='good'/>",
        "<textformat tabstops='174.0'>Base\t14</textformat><br><br>Dexterity desc."
    );
    let cleaned_dex = deduplicate_breakdown_summary_lines(dex);
    assert!(
        cleaned_dex.starts_with("<header>Dexterity<font color='#6BE06B'> (16)</font></header><textformat")
            && !cleaned_dex.contains("14 <font"),
        "Dexterity must replace tiny 14 + 2 with native header: {cleaned_dex}"
    );

    // Resistance tooltip without a header synthesizes `<header>Mental resistance check (32)</header>`.
    let mres = concat!(
        "<paragon-total title='Mental resistance check' value='32' tone='good'/>",
        "<textformat tabstops='168.0'>Magic (49)\t+19.5</textformat><br><br>Measures mental resist."
    );
    let cleaned_mres = deduplicate_breakdown_summary_lines(mres);
    assert!(
        cleaned_mres
            .starts_with("<header>Mental resistance check<font color='#6BE06B'> (32)</font></header><textformat"),
        "Mental resistance check must synthesize native header: {cleaned_mres}"
    );

    // Secondary breakdown section with colored `(total)` still strips matching trailing summary line.
    let colored_sub = concat!(
        "<header>Defense<font color='#6BE06B'> (52)</font></header>Desc.",
        "<br><br><font size='14' color='#CEB874'>Missile deflection<font color='#6BE06B'> (52)</font></font>",
        "<br><img src='tooltip_linebreak' align='baseline' vspace='8'/><br>",
        "<textformat tabstops='174.0'>Defense\t52</textformat>",
        "\n\nMissile deflection: 52"
    );
    let cleaned_colored_sub = deduplicate_breakdown_summary_lines(colored_sub);
    assert!(
        !cleaned_colored_sub.contains("Missile deflection: 52"),
        "colored section header total must still deduplicate trailing summary line: {cleaned_colored_sub}"
    );
}

#[test]
fn breakdown_orders_by_tier_then_value_descending_then_alphabetical() {
    let (mut w, area, hero) = make_world_with_props();
    let tables = make_tables();
    w.set_detailed_stats(true);

    // Attack engine link 1: Strength + Dexterity -> Stats tier (even smaller Dex comes before Equipment/Talents).
    w.store_property(hero, PROP_STR, BASE, 30.0); // +10
    w.store_property(hero, PROP_DEX, BASE, 14.0); // +2
    w.store_property(hero, PROP_ATTACK, BASE, 50.0);

    // Equipment tier: two rings with +1 Attack (same value -> alphabetical: Alpha Ring before Zebra Ring),
    // both smaller than a +10 talent yet grouped BEFORE Talents.
    for (idx, (slot, name)) in [
        (crate::game::items::SLOT_MAIN, "Zebra Ring"),
        (SLOT_CHEST, "Alpha Ring"),
    ]
    .into_iter()
    .enumerate()
    {
        let ring = w.add(ObjectType::Item, name, "", area, Vec3::ZERO);
        w.get_mut(ring).unwrap().name = TlkString {
            strref: None,
            text: Some(name.to_owned()),
        };
        w.insert_part(ring, ItemData::of(&ItemTemplate::default()));
        w.holdings_mut(hero).unwrap().equipped.insert(slot, ring);
        let mut eff = EffectData {
            id: 100 + idx as i32,
            kind: TYPE_MODIFY_PROPERTY,
            creator: ring,
            duration_type: DURATION_EQUIPPED,
            ..EffectData::default()
        };
        eff.script.set(Int::at(0), PROP_ATTACK);
        eff.script.set(Float::at(0), 1.0);
        w.effects_mut(hero).unwrap().with_invalid_mut().push(eff);
    }

    // Talents/Effects tier: Rock Armor (+10 Attack) — larger value than rings, comes AFTER Equipment tier.
    let mut buff = EffectData {
        id: 200,
        kind: TYPE_MODIFY_PROPERTY,
        creator: hero,
        ability: ABILITY_ROCK_ARMOR,
        duration_type: DURATION_PERMANENT,
        ..EffectData::default()
    };
    buff.script.set(Int::at(0), PROP_ATTACK);
    buff.script.set(Float::at(0), 10.0);
    w.effects_mut(hero).unwrap().with_invalid_mut().push(buff);

    w.store_property(hero, PROP_ATTACK, MODIFIER, 12.0);
    let bd = stat_breakdown(&w, &tables, hero, PROP_ATTACK).expect("attack breakdown");
    let labels: Vec<&str> = bd.contributions.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(
        labels,
        ["Strength", "Dexterity", "Alpha Ring", "Zebra Ring", "Rock Armor"],
        "must order Stats -> Equipment (desc, alpha) -> Talents/Effects: {bd:?}"
    );
}

#[test]
fn effects_gda_immunities_format_live_probed_and_synergy_rows() {
    let (mut w, _, hero) = make_world_with_props();
    let tables = make_tables();
    w.set_detailed_stats(true);

    // Live status effects carrying 1050 (Flanking), 1053 (Spells), and 1054 (Damage) immunities.
    for (id, kind, duration_type, duration_ms) in [
        (301, 1050, 3, 0),      // permanent flank immunity
        (302, 1053, 2, 10_000), // 10s spell ward
        (303, 1054, 2, 15_000), // 15s damage ward
    ] {
        let eff = EffectData {
            id,
            kind,
            creator: hero,
            ability: ABILITY_ROCK_ARMOR,
            duration_type,
            duration_ms,
            ..EffectData::default()
        };
        w.effects_mut(hero).unwrap().with_invalid_mut().push(eff);
    }

    let live = super::probe::summarize_live_effects(&w, &tables, hero, &[ABILITY_ROCK_ARMOR])
        .expect("immunity effects should summarize");
    let html = super::specs::format_probed_single_section_html(
        &w,
        &tables,
        Some(hero),
        &live,
        None,
        "Effects",
        TooltipTheme::Dark,
    );
    assert!(
        html.contains("Flanking\t<font color='#6BE06B'>Immune</font>"),
        "expected Flanking Immune: {html}"
    );
    assert!(
        html.contains("Spells (10s)\t<font color='#6BE06B'>Immune</font>"),
        "expected Spells (10s) Immune: {html}"
    );
    assert!(
        html.contains("Damage (15s)\t<font color='#6BE06B'>Immune</font>"),
        "expected Damage (15s) Immune: {html}"
    );

    // Single timed immunity folds its duration into the indented Duration footer.
    let single = super::probe::ProbedAbility {
        immunities: vec![super::probe::ProbedImmunity {
            target: super::probe::ProbeTarget::Self_,
            name: "Spells",
            duration_secs: Some(10.0),
        }],
        ..Default::default()
    };
    let single_html = super::specs::format_probed_single_section_html(
        &w,
        &tables,
        Some(hero),
        &single,
        None,
        "Effects (Self)",
        TooltipTheme::Parchment,
    );
    assert!(
        single_html.contains("Spells\t<font color='#1E6B24'>Immune</font>") && single_html.contains("  Duration\t10s"),
        "single timed immunity should fold Duration underneath: {single_html}"
    );

    // Reverse synergy adding an immunity formats under the active ability.
    let syn_html = super::specs::format_reverse_synergies_html(
        &w,
        &tables,
        Some(hero),
        &[super::probe::ReverseSynergy {
            active_ability: ABILITY_ROCK_ARMOR,
            modifier_deltas: Vec::new(),
            damage_delta: None,
            added_statuses: Vec::new(),
            added_immunities: vec![super::probe::ProbedImmunity {
                target: super::probe::ProbeTarget::Self_,
                name: "Flanking",
                duration_secs: None,
            }],
            threat_delta: None,
        }],
        TooltipTheme::Parchment,
    );
    assert!(
        syn_html.contains("Rock Armor") && syn_html.contains("  Flanking\t<font color='#1E6B24'>Immune</font>"),
        "reverse synergy should show added immunity: {syn_html}"
    );
}

#[test]
fn unload_module_preserves_detailed_stats_enabled_and_clears_cache() {
    let (mut w, _, hero) = make_world_with_props();
    let tables = make_tables();
    w.set_detailed_stats(true);
    let _ = annotate_tlk_string(&mut w, &tables, None, Some(hero), STR_INJURY_DESC, "Hurt.".into());
    assert!(w.ecs().resource::<DetailedStats>().cache.index.is_some());

    w.unload_module(World::default());
    assert!(w.detailed_stats(), "enabled setting survives UnloadModule");
    assert!(
        w.ecs().resource::<DetailedStats>().cache.index.is_none(),
        "stale table/probe cache cleared on UnloadModule"
    );
}

#[test]
fn formula_hover_links_roundtrip_and_only_emit_on_parchment() {
    assert_eq!(super::format_formula_tooltip_html("https://example.com"), None);
    assert_eq!(
        super::format_formula_tooltip_html("paragon-formula:(100 + SP) x 0.3%0AMin: 10%0AMax: 20"),
        Some("<header>Formula</header>(100 + SP) x 0.3<br>Min: 10<br>Max: 20".to_owned())
    );

    let (mut w, _, hero) = make_world_with_props();
    let tables = make_tables();
    w.store_property(hero, 13, BASE, 40.0); // Spellpower = 40
    let snap = super::probe::CasterSnapshot::from_world(&w, Some(hero));

    // Rock Armor (11002): Spellpower * 0.25 = 10, clamped [2, 12.25].
    let parchment =
        super::specs::format_ability_spec_html(&w, &tables, Some(hero), &snap, 11_002, None, TooltipTheme::Parchment)
            .expect("Rock Armor spec");
    assert!(
        parchment.contains("<a href='paragon-formula:Spellpower x 0.25%0AMin: 2%0AMax: 12.25'><u>")
            && parchment.contains("+10"),
        "Parchment must emit hoverable formula link: {parchment}"
    );

    let dark = super::specs::format_ability_spec_html(&w, &tables, Some(hero), &snap, 11_002, None, TooltipTheme::Dark)
        .expect("Rock Armor dark spec");
    assert!(
        !dark.contains("paragon-formula:") && dark.contains("+10"),
        "Dark tooltips must stay plain without links: {dark}"
    );

    // Cleansing Aura (10507): separates Effects (Self) and Effects (Allies), shows Injuries -1 in green.
    let aura =
        super::specs::format_ability_spec_html(&w, &tables, Some(hero), &snap, 10_507, None, TooltipTheme::Parchment)
            .expect("Cleansing Aura spec");
    assert!(
        aura.contains("Effects (Self)")
            && aura.contains("Effects (Allies)")
            && aura.contains("Health\t")
            && aura.contains("+42 / 5s")
            && aura.contains("  Radius\t10m")
            && aura.contains("Injuries\t<font color='#1E6B24'>-1</font>")
            && aura.contains("  Radius\t5m"),
        "Cleansing Aura should split Effects (Self)/Effects (Allies), fold Radius 5m under Injuries, and color Injuries -1 green: {aura}"
    );

    // Status-bar spec filtering:
    // - Mage (hero) hovering Leliana's Song of Valor (3045) uses Leliana's Cunning for math and Mage's class for
    //   Mana regen labels.
    // - Non-caster ally hovering Haste (10208) sees only Effects (Party), not caster's Effects (Self) regen penalty.
    // - Caster hovering their own Vessel of the Spirit (10510) sees Effects (Self) and hides Effects (Enemies).
    let leliana = w.add(ObjectType::Creature, "leliana", "", 1, Vec3::ZERO);
    w.store_property(leliana, 27, BASE, 3.0); // Rogue
    w.store_property(leliana, paragon_types::constants::property::CUNNING, BASE, 28.0); // 2 + 18 * 0.04 = 2.72
    w.store_property(hero, 27, BASE, 2.0); // Mage
    let leliana_snap = super::probe::CasterSnapshot::from_world(&w, Some(leliana));
    let sov_on_mage = super::specs::format_ability_spec_html_scoped(
        &w,
        &tables,
        Some(leliana),
        Some(hero),
        &leliana_snap,
        3045,
        None,
        TooltipTheme::Dark,
        super::specs::EffectScopeFilter::StatusAlly,
    )
    .expect("Song of Valor spec");
    assert!(
        sov_on_mage.contains("Mana regen") && sov_on_mage.contains("+2.72") && !sov_on_mage.contains("Stamina regen"),
        "Mage receiving Rogue's Song of Valor must use caster Cunning and recipient Mana labels: {sov_on_mage}"
    );

    let haste_ally = super::specs::format_ability_spec_html_scoped(
        &w,
        &tables,
        Some(hero),
        Some(leliana),
        &snap,
        10_208,
        None,
        TooltipTheme::Dark,
        super::specs::EffectScopeFilter::StatusAlly,
    )
    .expect("Haste ally spec");
    assert!(
        haste_ally.contains("Effects (Party)") && !haste_ally.contains("Effects (Self)"),
        "Non-caster ally hovering Haste must only see Effects (Party): {haste_ally}"
    );

    let vots_caster = super::specs::format_ability_spec_html_scoped(
        &w,
        &tables,
        Some(hero),
        Some(hero),
        &snap,
        10_510,
        None,
        TooltipTheme::Dark,
        super::specs::EffectScopeFilter::StatusCaster,
    )
    .expect("Vessel of the Spirit caster spec");
    assert!(
        vots_caster.contains("Effects (Self)") && !vots_caster.contains("Effects (Area)"),
        "Caster hovering active Vessel of the Spirit must hide Effects (Area): {vots_caster}"
    );
    let vots_ally = super::specs::format_ability_spec_html_scoped(
        &w,
        &tables,
        Some(hero),
        Some(leliana),
        &snap,
        10_510,
        None,
        TooltipTheme::Dark,
        super::specs::EffectScopeFilter::StatusAlly,
    )
    .expect("Vessel of the Spirit ally spec");
    assert!(
        vots_ally.contains("Effects (Area)")
            && vots_ally.contains("Disorient")
            && !vots_ally.contains("Effects (Self)"),
        "Non-caster ally hit by Vessel of the Spirit friendly fire must only see Effects (Area): {vots_ally}"
    );

    // Cross-section column alignment: Righteous Strike (23) shares identical tabstops across Effects (Self) and
    // Effects (Target), and Holy Smite (25) shows exact numeric bonus Spirit damage aligned across sections.
    let rs = super::specs::format_ability_spec_html(&w, &tables, Some(hero), &snap, 23, None, TooltipTheme::Parchment)
        .expect("Righteous Strike spec");
    let rs_stops: Vec<&str> = rs
        .match_indices("tabstops='")
        .filter_map(|(i, _)| rs[i + 10..].split('\'').next())
        .collect();
    assert_eq!(rs_stops.len(), 2, "expected 2 rows in Righteous Strike: {rs}");
    assert_eq!(
        rs_stops[0], rs_stops[1],
        "Righteous Strike values must share exact tabstop across sections: {rs}"
    );

    let hs = super::specs::format_ability_spec_html(&w, &tables, Some(hero), &snap, 25, None, TooltipTheme::Parchment)
        .expect("Holy Smite spec");
    assert!(
        hs.contains("  Spirit damage\t") && hs.contains("50%25 of drained Mana"),
        "Holy Smite must show indented Spirit damage with 50% of drained Mana formula tooltip: {hs}"
    );
}

#[test]
fn synthetic_injury_approval_and_item_set_effect_names_resolve_cleanly() {
    use paragon_types::constants::property::CONSTITUTION;
    let (mut w, _, hero) = make_world_with_props();
    let mut tables = make_tables().string(398_952, "Mauled");
    tables.rows = tables
        .rows
        .int(injuries::ID, "NameStrRef", 10, 398_952)
        .text(injuries::ID, "Label", 10, "Mauled");

    // Injury tagged with DAO's synthetic ability ID `500000 + row` (500010 -> Mauled, Injury).
    w.store_property(hero, CONSTITUTION, BASE, 10.0);
    w.store_property(hero, CONSTITUTION, MODIFIER, -3.0);
    let mut inj = EffectData {
        id: 77,
        kind: TYPE_MODIFY_PROPERTY,
        creator: hero,
        ability: 500_010,
        duration_type: DURATION_PERMANENT,
        ..EffectData::default()
    };
    inj.script.set(Int::at(0), CONSTITUTION);
    inj.script.set(Float::at(0), -3.0);
    w.effects_mut(hero).unwrap().with_invalid_mut().push(inj);

    let bd = stat_breakdown(&w, &tables, hero, CONSTITUTION).expect("Constitution breakdown");
    assert_eq!(bd.contributions.len(), 1);
    assert_eq!(bd.contributions[0].label, "Mauled");
    assert_eq!(bd.contributions[0].detail.as_deref(), Some("Injury"));

    assert_eq!(super::breakdown::ability_display_name(&tables, 500_010), "Mauled");
    assert_eq!(super::breakdown::ability_display_name(&tables, 90_226), "Approval");
    assert_eq!(
        super::breakdown::ability_display_name(&tables, 310_000),
        "Power of Blood"
    );
    assert_eq!(super::format::property_name(&tables, 51), "Healing received");
    assert_eq!(super::format::property_name(&tables, 54), "Critical damage");
}

#[test]
fn rules_core_direct_modifier_effects_attribute_without_other() {
    use crate::game::effects::TYPE_UPKEEP;
    use paragon_types::constants::property::{CONSTITUTION, MANA_STAMINA, MELEE_CRIT_CHANCE, WILLPOWER};

    let (mut w, _, hero) = make_world_with_props();
    let mut tables = make_tables()
        .string(610_510, "Vessel of the Spirit")
        .string(610_001, "Shield Wall")
        .string(610_002, "Dirty Fighting");
    tables.rows = tables
        .rows
        .int(abi_base::ID, "NameStrRef", 10_510, 610_510)
        .int(abi_base::ID, "NameStrRef", 4099, 610_001)
        .float(abi_base::ID, "Fatigue", 4099, 15.0)
        .int(abi_base::ID, "NameStrRef", 4010, 610_002)
        // `m2da_base` row 173 (`effect_regeneration`), row 1 (`Health_High`): prop 14 (+2.0)
        .int(173, "property1", 1, 14)
        .float(173, "modifier1", 1, 2.0);

    // 1. EFFECT_TYPE_DAZE (1020) from Vessel of the Spirit (10510, 6s remaining): -5 Attack, -5 Defense.
    w.store_property(hero, PROP_DEX, BASE, 41.0);
    w.store_property(hero, PROP_DEFENSE, BASE, 50.0);
    w.store_property(hero, PROP_DEFENSE, MODIFIER, -5.0);
    w.store_property(hero, PROP_ATTACK, BASE, 50.0);
    w.store_property(hero, PROP_ATTACK, MODIFIER, -5.0);
    w.effects_mut(hero).unwrap().with_invalid_mut().push(EffectData {
        id: 1,
        kind: 1020,
        creator: hero,
        ability: 10_510,
        duration_type: DURATION_TEMPORARY,
        duration_ms: 6000,
        elapsed_ms: 0,
        ..EffectData::default()
    });

    let def = stat_breakdown(&w, &tables, hero, PROP_DEFENSE).expect("Defense breakdown");
    assert!(
        def.contributions.iter().all(|c| c.label != "Other"),
        "Disorient from Vessel of the Spirit must not fall into Other: {:?}",
        def.contributions
    );
    let vots_def = def
        .contributions
        .iter()
        .find(|c| c.label == "Vessel of the Spirit")
        .expect("Vessel of the Spirit entry on Defense");
    assert_eq!(vots_def.amount, -5.0);
    assert_eq!(vots_def.detail.as_deref(), Some("6s"));

    let atk = stat_breakdown(&w, &tables, hero, PROP_ATTACK).expect("Attack breakdown");
    assert!(atk.contributions.iter().all(|c| c.label != "Other"));
    assert!(
        atk.contributions
            .iter()
            .any(|c| c.label == "Vessel of the Spirit" && c.amount == -5.0)
    );

    // 2. EFFECT_TYPE_UPKEEP (1016): -40 Mana/Stamina and +10 Fatigue (overrides abi_base 15 without double counting).
    w.store_property(hero, WILLPOWER, BASE, 10.0);
    w.store_property(hero, MANA_STAMINA, BASE, 150.0);
    w.store_property(hero, MANA_STAMINA, MODIFIER, -40.0);
    w.store_property(hero, PROP_FATIGUE, BASE, 0.0);
    w.store_property(hero, PROP_FATIGUE, MODIFIER, 10.0);
    let mut upkeep = EffectData {
        id: 2,
        kind: TYPE_UPKEEP,
        creator: hero,
        ability: 0, // tests fallback to script.ints[0] as in rules_core 0xce51
        duration_type: DURATION_PERMANENT,
        ..EffectData::default()
    };
    upkeep.script.set(Int::at(0), 4099);
    upkeep.script.set(Float::at(0), -40.0);
    upkeep.script.set(Float::at(1), 10.0);
    w.effects_mut(hero).unwrap().with_invalid_mut().push(upkeep);
    w.creature_mut(hero).unwrap().modal.push(4099);

    let mp = stat_breakdown(&w, &tables, hero, MANA_STAMINA).expect("Mana/Stamina breakdown");
    assert_eq!(mp.contributions.len(), 1);
    assert_eq!(mp.contributions[0].label, "Shield Wall");
    assert_eq!(mp.contributions[0].amount, -40.0);

    let fat = stat_breakdown(&w, &tables, hero, PROP_FATIGUE).expect("Fatigue breakdown");
    assert_eq!(fat.contributions.len(), 1);
    assert_eq!(fat.contributions[0].label, "Shield Wall");
    assert_eq!(fat.contributions[0].amount, 10.0);

    // 3. EFFECT_TYPE_STUN (1027): -1000 Dexterity.
    w.store_property(hero, PROP_DEX, MODIFIER, -1000.0);
    w.effects_mut(hero).unwrap().with_invalid_mut().push(EffectData {
        id: 3,
        kind: 1027,
        creator: hero,
        ability: 4010,
        duration_type: DURATION_TEMPORARY,
        duration_ms: 4000,
        ..EffectData::default()
    });
    let dex = stat_breakdown(&w, &tables, hero, PROP_DEX).expect("Dexterity breakdown");
    assert_eq!(dex.contributions.len(), 1);
    assert_eq!(dex.contributions[0].label, "Dirty Fighting");
    assert_eq!(dex.contributions[0].amount, -1000.0);
    assert_eq!(dex.contributions[0].detail.as_deref(), Some("4s"));

    // 4. EFFECT_TYPE_MABARI_DOMINANCE (1068): +2 Str, +2 Wil, +2 Con (unnamed -> "Dominance").
    w.store_property(hero, PROP_STR, BASE, 14.0);
    w.store_property(hero, PROP_STR, MODIFIER, 2.0);
    w.store_property(hero, WILLPOWER, MODIFIER, 2.0);
    w.store_property(hero, CONSTITUTION, BASE, 12.0);
    w.store_property(hero, CONSTITUTION, MODIFIER, 2.0);
    w.effects_mut(hero).unwrap().with_invalid_mut().push(EffectData {
        id: 4,
        kind: 1068,
        creator: hero,
        ability: 0,
        duration_type: DURATION_PERMANENT,
        ..EffectData::default()
    });
    for prop in [PROP_STR, WILLPOWER, CONSTITUTION] {
        let bd = stat_breakdown(&w, &tables, hero, prop).expect("Dominance breakdown");
        assert_eq!(bd.contributions.len(), 1);
        assert_eq!(bd.contributions[0].label, "Dominance");
        assert_eq!(bd.contributions[0].amount, 2.0);
    }

    // 5. EFFECT_TYPE_MODIFYATTRIBUTE (1015), EFFECT_TYPE_MODIFY_CRIT_CHANCE (1022), EFFECT_REGENERATION (1026).
    w.store_property(hero, MELEE_CRIT_CHANCE, BASE, 3.0);
    w.store_property(hero, MELEE_CRIT_CHANCE, MODIFIER, 5.0);
    let mut crit = EffectData {
        id: 5,
        kind: 1022,
        creator: hero,
        ability: 4099,
        duration_type: DURATION_PERMANENT,
        ..EffectData::default()
    };
    crit.script.set(Int::at(0), MELEE_CRIT_CHANCE);
    crit.script.set(Float::at(0), 5.0);
    w.effects_mut(hero).unwrap().with_invalid_mut().push(crit);
    let crit_bd = stat_breakdown(&w, &tables, hero, MELEE_CRIT_CHANCE).expect("Crit breakdown");
    assert_eq!(crit_bd.contributions.len(), 1);
    assert_eq!(crit_bd.contributions[0].label, "Shield Wall");
    assert_eq!(crit_bd.contributions[0].amount, 5.0);

    w.store_property(hero, 14, BASE, 0.0);
    w.store_property(hero, 14, MODIFIER, 2.0);
    let mut regen = EffectData {
        id: 6,
        kind: 1026,
        creator: hero,
        ability: 0,
        duration_type: DURATION_PERMANENT,
        ..EffectData::default()
    };
    regen.script.set(Int::at(0), 1);
    w.effects_mut(hero).unwrap().with_invalid_mut().push(regen);
    let regen_bd = stat_breakdown(&w, &tables, hero, 14).expect("Regen breakdown");
    assert_eq!(regen_bd.contributions.len(), 1);
    assert_eq!(regen_bd.contributions[0].label, "Regeneration");
    assert_eq!(regen_bd.contributions[0].amount, 2.0);

    w.store_property(hero, PROP_STR, MODIFIER, 5.0); // +2 Dominance + 3 ModifyAttribute
    let mut mod_attr = EffectData {
        id: 7,
        kind: 1015,
        creator: hero,
        ability: 4099,
        duration_type: DURATION_PERMANENT,
        ..EffectData::default()
    };
    mod_attr.script.set(Int::at(0), PROP_STR);
    mod_attr.script.set(Int::at(1), 3);
    w.effects_mut(hero).unwrap().with_invalid_mut().push(mod_attr);
    let str_bd = stat_breakdown(&w, &tables, hero, PROP_STR).expect("Str breakdown");
    assert!(str_bd.contributions.iter().all(|c| c.label != "Other"));
    assert!(
        str_bd
            .contributions
            .iter()
            .any(|c| c.label == "Shield Wall" && c.amount == 3.0)
    );
}

#[test]
fn detailed_stats_specs_comply_with_style_guide() {
    // Automated enforcement of `dev/DETAILED_STATS.md` across all spec source files so future edits cannot silently
    // reintroduce forbidden abbreviations, `(Within Xm)` prose, section ordering errors, or non-canonical terminology.
    let spec_files: &[(&str, &str)] = &[
        ("talents.rs", include_str!("specs/talents.rs")),
        ("spells.rs", include_str!("specs/spells.rs")),
        ("specializations.rs", include_str!("specs/specializations.rs")),
        ("skills.rs", include_str!("specs/skills.rs")),
        ("items.rs", include_str!("specs/items.rs")),
        ("awakening.rs", include_str!("specs/awakening.rs")),
        ("dlc.rs", include_str!("specs/dlc.rs")),
    ];
    let forbidden_literals: &[(&str, &str)] = &[
        ("\"(Within ", "use structured `Radius  Xm` row instead of `(Within Xm)`"),
        ("HP\"", "spell out `Health` instead of `HP`"),
        ("HP ", "spell out `Health` instead of `HP`"),
        ("\"Daze", "use `Disorient` instead of `Daze`"),
        ("\"(On resist)\"", "use `(If resisted)` or `(On resisted spell)`"),
        ("\"(Normal rank only)\"", "use `(Normal rank)`"),
        ("\"(Normal rank or weaker)\"", "use `(Normal rank)`"),
        ("\"(Normal or lower)\"", "use `(Normal rank)`"),
        ("\"Normal or lower\"", "use `Normal rank`"),
        ("\"(Bosses immune)\"", "use `(Non-boss)`"),
        ("\"2x crit\"", "spell out `2x critical hit`"),
        ("\"Guaranteed crit\"", "spell out `Guaranteed critical hit`"),
        ("\"Guaranteed Crit\"", "spell out `Guaranteed critical hit`"),
        ("Mana Regen\"", "use sentence-case `Mana regen`"),
        ("Stamina Regen\"", "use sentence-case `Stamina regen`"),
        ("Health Regen\"", "use sentence-case `Health regen`"),
        ("\"Injuries\", \"All\"", "use `-All` for curing all injuries"),
        ("vanilla", "report actual mechanics only, never mention vanilla/bugs"),
        ("Vanilla", "report actual mechanics only, never mention vanilla/bugs"),
        ("Bugged", "report actual mechanics only, never mention bugs"),
        ("script bug", "report actual mechanics only, never mention bugs"),
        (
            "Intended:",
            "report actual mechanics only, never mention intended behavior",
        ),
        (
            "\"No effect\"",
            "leave the spec empty so no Effects section is rendered instead of printing `No effect`",
        ),
    ];
    let section_rank = |variant: &str| -> Option<u8> {
        match variant {
            "Self_" => Some(0),
            "Ally" => Some(1),
            "Allies" => Some(2),
            "FallenAllies" => Some(3),
            "Party" => Some(4),
            "Target" => Some(5),
            "Enemies" => Some(6),
            "OtherEnemies" => Some(7),
            "Area" => Some(8),
            _ => None,
        }
    };

    let mut violations = Vec::new();
    for &(file, src) in spec_files {
        let mut last_rank: Option<(usize, u8, String)> = None;
        for (idx, line) in src.lines().enumerate() {
            let lineno = idx + 1;
            let trimmed = line.trim();
            if trimmed.starts_with("//") {
                continue;
            }
            for &(needle, reason) in forbidden_literals {
                if trimmed.contains(needle) {
                    violations.push(format!("{file}:{lineno}: forbidden `{needle}` ({reason}) -> {trimmed}"));
                }
            }
            // Forbid unprobed positive `b.prop(ATTACK, ...)` / `b.prop(ARMOR_PENETRATION, ...)` calls, which were
            // previously used for attacker strike-roll bonuses inside `Effects (Target)` and read as target buffs.
            // Attacker strike bonuses must use `b.hit_prop(...)` beneath `b.weapon_hit(...)`.
            for prop in ["ATTACK", "ARMOR_PENETRATION"] {
                let prefix = format!("b.prop({prop}, ");
                if let Some(rest) = trimmed.strip_prefix(&prefix)
                    && !rest.starts_with('-')
                    && !rest.starts_with("b.ctx.probed_mod")
                    && !rest.starts_with("ctx.probed_mod")
                {
                    violations.push(format!(
                        "{file}:{lineno}: unprobed `b.prop({prop}, ...)` must use `b.hit_prop(...)` beneath a weapon hit or `probed_mod` -> {trimmed}"
                    ));
                }
            }
            // Forbid cramming multiple properties into one comma-separated parenthetical sub-line.
            for call in ["b.sub_note(\"(", "b.sub_sub_note(\"("] {
                if let Some(rest) = trimmed.strip_prefix(call)
                    && let Some((body, _)) = rest.split_once("\")")
                    && body.contains(',')
                {
                    violations.push(format!(
                        "{file}:{lineno}: split comma-joined parenthetical sub-line into separate properties -> {trimmed}"
                    ));
                }
            }
            // Enforce single canonical code paths for Threat and Damage taken across all specs.
            for raw_threat in [
                "b.signed(\"Threat\"",
                "b.bad(\"Threat\"",
                "b.good(\"Threat\"",
                "b.plain(\"Threat\"",
                "b.sub_bad(\"Threat on pull\"",
            ] {
                if trimmed.contains(raw_threat) {
                    violations.push(format!(
                        "{file}:{lineno}: use `b.self_threat*` (or `b.target_threat_cleared` for target threat tables) instead of `{raw_threat}` -> {trimmed}"
                    ));
                }
            }
            for raw_dt in [
                "b.good(\"Damage taken\"",
                "b.bad(\"Damage taken\"",
                "b.signed(\"Damage taken\"",
            ] {
                if trimmed.contains(raw_dt) {
                    violations.push(format!(
                        "{file}:{lineno}: use `b.damage_taken(...)` instead of `{raw_dt}` -> {trimmed}"
                    ));
                }
            }
            // Reset section-order tracking on each helper function or match arm (`12345 => {`).
            if trimmed.starts_with("fn ")
                || trimmed.starts_with("pub(super) fn ")
                || (trimmed.contains(" => {") && !trimmed.starts_with("if "))
            {
                last_rank = None;
            }
            if let Some(rest) = trimmed.strip_prefix("b.section(EffectSection::")
                && let Some(end) = rest.find(')')
            {
                let variant = &rest[..end];
                match section_rank(variant) {
                    None => violations.push(format!("{file}:{lineno}: non-canonical section variant `{variant}`")),
                    Some(rank) => {
                        if let Some((prev_line, prev_rank, ref prev_hdr)) = last_rank
                            && rank < prev_rank
                        {
                            violations.push(format!(
                                "{file}:{lineno}: section `{variant}` must appear before `{prev_hdr}` (L{prev_line})"
                            ));
                        }
                        last_rank = Some((lineno, rank, variant.to_owned()));
                    }
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "dev/DETAILED_STATS.md style violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn modded_probed_specs_and_dains_fixes_dfopts_adapt_dynamically() {
    use super::dains_fixes::{
        OPT_CRUSHING_PRISON_BOSSES, OPT_DUAL_STRIKING_ANIM_SPEED, OPT_EVASION_NO_INTERRUPT, OPT_TRUE_DISPLAY_DAMAGE,
        TABLE_DFOPTS, true_display_damage_enabled,
    };
    use super::probe::{
        CasterSnapshot, DamageHand, ProbeTarget, ProbedAbility, ProbedDamage, ProbedManaStamina, ProbedModifier,
        ProbedMovement,
    };
    use super::props::{PROP_ATTACK_SPEED, PROP_COMBAT_MANA_REGEN, PROP_DAMAGE_BONUS, PROP_RANGED_AIM_SPEED};
    use super::specs::{EffectScopeFilter, format_ability_spec_html_scoped};

    let mut tables = make_tables();
    tables.rows = tables
        .rows
        .int(properties::ID, "NameStrID", PROP_RANGED_AIM_SPEED, 9001)
        .text(properties::ID, "Stat", PROP_RANGED_AIM_SPEED, "Ranged_Aim_Speed")
        .int(properties::ID, "NameStrID", PROP_DAMAGE_BONUS, 9002)
        .text(properties::ID, "Stat", PROP_DAMAGE_BONUS, "Damage_Bonus");
    tables.strings.insert(9001, "Ranged Aim Speed".to_owned());
    tables.strings.insert(9002, "Damage bonus".to_owned());

    let mut world = World::default();
    let hero = world.add(ObjectType::Creature, "hero", "", OBJECT_INVALID, Vec3::ZERO);
    world.store_property(hero, 13, BASE, 30.0); // Spellpower 30
    let snap = CasterSnapshot::from_world(&world, Some(hero));

    // 1. Haste (10208): probed without Ranged Aim Speed omits it; probed with -0.2 renders green -0.2s.
    let haste_no_aim = ProbedAbility {
        movement_pcts: vec![ProbedMovement {
            target: ProbeTarget::Self_,
            pct: 30.0,
            duration_secs: None,
        }],
        modifiers: vec![
            ProbedModifier {
                target: ProbeTarget::Self_,
                property: PROP_COMBAT_MANA_REGEN,
                amount: -3.0,
                duration_secs: None,
            },
            ProbedModifier {
                target: ProbeTarget::Self_,
                property: PROP_ATTACK_SPEED,
                amount: -0.25,
                duration_secs: None,
            },
        ],
        ..ProbedAbility::default()
    };
    let html = format_ability_spec_html_scoped(
        &world,
        &tables,
        Some(hero),
        Some(hero),
        &snap,
        10_208,
        Some(&haste_no_aim),
        TooltipTheme::Parchment,
        EffectScopeFilter::All,
    )
    .unwrap();
    assert!(
        !html.contains("Ranged Aim Speed"),
        "removed aim speed must be omitted: {html}"
    );

    let mut haste_fast_aim = haste_no_aim;
    haste_fast_aim.modifiers.push(ProbedModifier {
        target: ProbeTarget::Self_,
        property: PROP_RANGED_AIM_SPEED,
        amount: -0.2,
        duration_secs: None,
    });
    let html = format_ability_spec_html_scoped(
        &world,
        &tables,
        Some(hero),
        Some(hero),
        &snap,
        10_208,
        Some(&haste_fast_aim),
        TooltipTheme::Parchment,
        EffectScopeFilter::All,
    )
    .unwrap();
    assert!(
        html.contains("Ranged Aim Speed") && html.contains("-0.2s") && html.contains("#1E6B24"),
        "fixed Haste aim speed must render green -0.2s: {html}"
    );

    // 2. Mana Cleanse (11004): negative probed mana drain flips from green +52 to red -52.
    let cleanse_drain = ProbedAbility {
        mana_stamina: vec![ProbedManaStamina {
            target: ProbeTarget::Enemy,
            amount: -52.0,
            label: "Mana",
        }],
        ..ProbedAbility::default()
    };
    let html = format_ability_spec_html_scoped(
        &world,
        &tables,
        Some(hero),
        Some(hero),
        &snap,
        11_004,
        Some(&cleanse_drain),
        TooltipTheme::Parchment,
        EffectScopeFilter::All,
    )
    .unwrap();
    assert!(
        html.contains("-52") && html.contains("#990000"),
        "draining Mana Cleanse must render red -52: {html}"
    );

    // 3. Dispel Coating (430050) & Elemental Coating (430051) driven by live on-hit probe.
    let disp_probed = ProbedAbility {
        dispelled: true,
        ..ProbedAbility::default()
    };
    let html = format_ability_spec_html_scoped(
        &world,
        &tables,
        Some(hero),
        Some(hero),
        &snap,
        430_050,
        Some(&disp_probed),
        TooltipTheme::Parchment,
        EffectScopeFilter::All,
    )
    .unwrap();
    assert!(
        html.contains("Dispels magical effects") && html.contains("(On hit)"),
        "fixed Dispel Coating must show dispel on hit: {html}"
    );

    let elem_probed = ProbedAbility {
        damages: vec![
            ProbedDamage {
                target: ProbeTarget::Enemy,
                amount: 2.0,
                damage_type: 2,
                hand: DamageHand::Any,
            },
            ProbedDamage {
                target: ProbeTarget::Enemy,
                amount: 2.0,
                damage_type: 3,
                hand: DamageHand::Any,
            },
        ],
        ..ProbedAbility::default()
    };
    let html = format_ability_spec_html_scoped(
        &world,
        &tables,
        Some(hero),
        Some(hero),
        &snap,
        430_051,
        Some(&elem_probed),
        TooltipTheme::Parchment,
        EffectScopeFilter::All,
    )
    .unwrap();
    assert!(
        html.contains("Melee fire damage") && html.contains("Melee cold damage") && !html.contains("Dispels"),
        "fixed Elemental Coating must show probed melee elemental damages: {html}"
    );

    // 4. Shield Wall (12) extra probed modifier + Mighty Blow (3028) probed movement slow.
    let sw_probed = ProbedAbility {
        modifiers: vec![
            ProbedModifier {
                target: ProbeTarget::Self_,
                property: PROP_ARMOR,
                amount: 5.0,
                duration_secs: None,
            },
            ProbedModifier {
                target: ProbeTarget::Self_,
                property: PROP_DAMAGE_BONUS,
                amount: -4.25,
                duration_secs: None,
            },
        ],
        ..ProbedAbility::default()
    };
    let html = format_ability_spec_html_scoped(
        &world,
        &tables,
        Some(hero),
        Some(hero),
        &snap,
        12,
        Some(&sw_probed),
        TooltipTheme::Parchment,
        EffectScopeFilter::All,
    )
    .unwrap();
    assert!(
        html.contains("Damage bonus") && html.contains("-4.25"),
        "Shield Wall must surface extra probed Damage bonus: {html}"
    );

    let mb_probed = ProbedAbility {
        movement_pcts: vec![ProbedMovement {
            target: ProbeTarget::Enemy,
            pct: -50.0,
            duration_secs: Some(8.0),
        }],
        ..ProbedAbility::default()
    };
    let html = format_ability_spec_html_scoped(
        &world,
        &tables,
        Some(hero),
        Some(hero),
        &snap,
        3028,
        Some(&mb_probed),
        TooltipTheme::Parchment,
        EffectScopeFilter::All,
    )
    .unwrap();
    assert!(
        html.contains("Movement speed") && html.contains("-50%") && html.contains("8s"),
        "Mighty Blow must surface probed Movement speed slow: {html}"
    );

    // 5. Dain's Fixes `dfopts` hooks (off by default, active when Enabled == 1).
    assert!(!true_display_damage_enabled(&tables));
    let cp_vanilla = format_ability_spec_html_scoped(
        &world,
        &tables,
        Some(hero),
        Some(hero),
        &snap,
        11_123,
        None,
        TooltipTheme::Parchment,
        EffectScopeFilter::All,
    )
    .unwrap();
    assert!(cp_vanilla.contains("(Non-boss)"));

    let mut df_tables = tables;
    df_tables.rows = df_tables
        .rows
        .int(TABLE_DFOPTS, "Enabled", OPT_CRUSHING_PRISON_BOSSES, 1)
        .int(TABLE_DFOPTS, "Enabled", OPT_DUAL_STRIKING_ANIM_SPEED, 1)
        .int(TABLE_DFOPTS, "Enabled", OPT_EVASION_NO_INTERRUPT, 1)
        .int(TABLE_DFOPTS, "Enabled", OPT_TRUE_DISPLAY_DAMAGE, 1);
    assert!(true_display_damage_enabled(&df_tables));

    let cp_df = format_ability_spec_html_scoped(
        &world,
        &df_tables,
        Some(hero),
        Some(hero),
        &snap,
        11_123,
        None,
        TooltipTheme::Parchment,
        EffectScopeFilter::All,
    )
    .unwrap();
    assert!(!cp_df.contains("(Non-boss)"));

    let ds_df = format_ability_spec_html_scoped(
        &world,
        &df_tables,
        Some(hero),
        Some(hero),
        &snap,
        11,
        None,
        TooltipTheme::Parchment,
        EffectScopeFilter::All,
    )
    .unwrap();
    assert!(
        ds_df.contains("Attack speed") && ds_df.contains("-33.3%"),
        "Dain's Fixes Dual Striking tweak must show -33.3% Attack speed without Mastery: {ds_df}"
    );
    world
        .abilities_mut(hero)
        .unwrap()
        .give(crate::game::abilities::held::AbilityType::Talent, 3036); // Dual-Weapon Mastery
    let snap_mastery = CasterSnapshot::from_world(&world, Some(hero));
    let ds_df_mastery = format_ability_spec_html_scoped(
        &world,
        &df_tables,
        Some(hero),
        Some(hero),
        &snap_mastery,
        11,
        None,
        TooltipTheme::Parchment,
        EffectScopeFilter::All,
    )
    .unwrap();
    assert!(
        ds_df_mastery.contains("Attack speed")
            && ds_df_mastery.contains("-20%")
            && ds_df_mastery.contains("paragon-formula:"),
        "Dain's Fixes Dual Striking tweak must show -20% Attack speed with formula hover under Dual-Weapon Mastery: {ds_df_mastery}"
    );

    let eva_df = format_ability_spec_html_scoped(
        &world,
        &df_tables,
        Some(hero),
        Some(hero),
        &snap,
        3069,
        None,
        TooltipTheme::Parchment,
        EffectScopeFilter::All,
    )
    .unwrap();
    assert!(!eva_df.contains("Stun / knockdown / slip dodge"));
}

#[test]
fn generic_target_scaling_infers_arbitrary_curves_and_rank_multipliers() {
    use super::probe::{LevelDiffOutcome as O, ProbedTargetScaling, RankLevelProfile, describe_target_scaling};

    // 1. Vanilla Arrow of Slaying: (25..50) x (diff XOR 2), Boss 10%, Elite Boss 0.
    let xor = describe_target_scaling(&ProbedTargetScaling {
        higher_level_damage: 90.0,
        normal: RankLevelProfile {
            diffs: [
                O::Bonus(50.0, 100.0),
                O::Bonus(75.0, 150.0),
                O::None,
                O::Bonus(25.0, 50.0),
                O::Bonus(150.0, 300.0),
            ],
        },
        boss: RankLevelProfile {
            diffs: [
                O::Bonus(5.0, 10.0),
                O::Bonus(7.5, 15.0),
                O::None,
                O::Bonus(2.5, 5.0),
                O::Bonus(15.0, 30.0),
            ],
        },
        elite_boss: RankLevelProfile::NONE,
    });
    assert!(xor.instant_kill_notes.is_empty());
    let (headline, formula, notes) = xor.bonus.expect("xor bonus");
    assert_eq!(headline, "+50-100");
    assert!(formula.starts_with("(25 to 50) x ((Level - Target Level) XOR 2)"));
    assert!(notes.contains(&"(Same level)".to_owned()));
    assert!(notes.contains(&"(Boss: 10%)".to_owned()));
    assert!(notes.contains(&"(Elite Boss: 0)".to_owned()));

    // 2. Dain's Fixes Arrow of Slaying: lower-level non-boss Instant kill, Boss (2.5..5) x diff^2, Elite Boss 0.
    let dains = describe_target_scaling(&ProbedTargetScaling {
        higher_level_damage: 90.0,
        normal: RankLevelProfile {
            diffs: [O::None, O::InstantKill, O::InstantKill, O::InstantKill, O::InstantKill],
        },
        boss: RankLevelProfile {
            diffs: [
                O::None,
                O::Bonus(2.5, 5.0),
                O::Bonus(10.0, 20.0),
                O::Bonus(22.5, 45.0),
                O::Bonus(40.0, 80.0),
            ],
        },
        elite_boss: RankLevelProfile::NONE,
    });
    assert_eq!(
        dains.instant_kill_notes,
        vec!["(Non-boss)", "(Lower level than caster)"]
    );
    let (headline, formula, notes) = dains.bonus.expect("dains bonus");
    assert_eq!(headline, "+22.5-45");
    assert!(formula.starts_with("(2.5 to 5) x (Level - Target Level)^2"));
    assert!(formula.ends_with("\nBoss only"));
    assert_eq!(notes, vec!["(Boss, 3 levels lower)"]);

    // 3. Hypothetical linear mod: (15..30) x diff, Boss 25%, Elite Boss 10%.
    let linear = describe_target_scaling(&ProbedTargetScaling {
        higher_level_damage: 50.0,
        normal: RankLevelProfile {
            diffs: [
                O::None,
                O::Bonus(15.0, 30.0),
                O::Bonus(30.0, 60.0),
                O::Bonus(45.0, 90.0),
                O::Bonus(60.0, 120.0),
            ],
        },
        boss: RankLevelProfile {
            diffs: [
                O::None,
                O::Bonus(3.75, 7.5),
                O::Bonus(7.5, 15.0),
                O::Bonus(11.25, 22.5),
                O::Bonus(15.0, 30.0),
            ],
        },
        elite_boss: RankLevelProfile {
            diffs: [
                O::None,
                O::Bonus(1.5, 3.0),
                O::Bonus(3.0, 6.0),
                O::Bonus(4.5, 9.0),
                O::Bonus(6.0, 12.0),
            ],
        },
    });
    let (headline, formula, notes) = linear.bonus.expect("linear bonus");
    assert_eq!(headline, "+45-90");
    assert!(formula.starts_with("(15 to 30) x (Level - Target Level)\n"));
    assert!(notes.contains(&"(3 levels lower)".to_owned()));
    assert!(notes.contains(&"(Boss: 25%)".to_owned()));
    assert!(notes.contains(&"(Elite Boss: 10%)".to_owned()));

    // 4. Arbitrary custom step table [0, 20, 50, 100, 200] that fits no standard polynomial basis:
    //    must still emit exact measured per-level values cleanly without guessing a wrong formula.
    let custom = describe_target_scaling(&ProbedTargetScaling {
        higher_level_damage: 40.0,
        normal: RankLevelProfile {
            diffs: [
                O::None,
                O::Bonus(20.0, 20.0),
                O::Bonus(50.0, 50.0),
                O::Bonus(100.0, 100.0),
                O::Bonus(200.0, 200.0),
            ],
        },
        boss: RankLevelProfile {
            diffs: [
                O::None,
                O::Bonus(10.0, 10.0),
                O::Bonus(25.0, 25.0),
                O::Bonus(50.0, 50.0),
                O::Bonus(100.0, 100.0),
            ],
        },
        elite_boss: RankLevelProfile::NONE,
    });
    let (headline, formula, notes) = custom.bonus.expect("custom bonus");
    assert_eq!(headline, "+100");
    assert!(formula.contains("1 level lower: 20\n2 levels lower: 50\n3 levels lower: 100\n4 levels lower: 200"));
    assert!(notes.contains(&"(Boss: 50%)".to_owned()));
    assert!(notes.contains(&"(Elite Boss: 0)".to_owned()));
}

#[test]
fn renewed_assault_positive_enemy_stats_render_green() {
    use super::probe::{CasterSnapshot, ProbeTarget, ProbedAbility, ProbedModifier, ProbedMovement};
    use super::specs::{EffectScopeFilter, format_ability_spec_html_scoped};
    use paragon_types::constants::property::{ATTACK, DEFENSE};

    let tables = make_tables();
    let mut world = World::default();
    let shale = world.add(ObjectType::Creature, "shale", "", OBJECT_INVALID, Vec3::ZERO);
    world.abilities_mut(shale).unwrap().give(AbilityType::Talent, 300_400); // Stone Aura
    world.abilities_mut(shale).unwrap().give(AbilityType::Talent, 300_402); // Renewed Assault
    let snap = CasterSnapshot::from_world(&world, Some(shale));

    for ability in [300_400, 300_402] {
        let html = format_ability_spec_html_scoped(
            &world,
            &tables,
            Some(shale),
            Some(shale),
            &snap,
            ability,
            None,
            TooltipTheme::Parchment,
            EffectScopeFilter::All,
        )
        .unwrap();
        let (_, enemies_section) = html
            .split_once("Effects (Enemies)")
            .expect("must have Effects (Enemies) section");
        assert!(
            enemies_section.contains("Attack\t<font color='#1E6B24'>+5</font>")
                && enemies_section.contains("Defense\t<font color='#1E6B24'>+5</font>"),
            "ability {ability}: positive enemy Attack/Defense (+5) must render green: {enemies_section}"
        );
        assert!(
            !enemies_section.contains("#990000'>+5</font>"),
            "ability {ability}: positive enemy Attack/Defense (+5) must not render red: {enemies_section}"
        );
        assert!(
            enemies_section.contains("Movement speed\t<font color='#990000'>-25%</font>"),
            "ability {ability}: enemy Movement speed (-25%) must remain red: {enemies_section}"
        );

        // When a live probe observes a fixed/modded script (Self -50 Def, Ally +10 Atk, Enemy -5 Atk/-5 Def/-35% Move),
        // target-scoped probing must separate Self/Ally/Enemy cleanly and flip enemy Attack/Defense to red -5.
        let fixed_probe = ProbedAbility {
            modifiers: vec![
                ProbedModifier {
                    target: ProbeTarget::Self_,
                    property: DEFENSE,
                    amount: -50.0,
                    duration_secs: None,
                },
                ProbedModifier {
                    target: ProbeTarget::Ally,
                    property: ATTACK,
                    amount: 10.0,
                    duration_secs: None,
                },
                ProbedModifier {
                    target: ProbeTarget::Enemy,
                    property: ATTACK,
                    amount: -5.0,
                    duration_secs: None,
                },
                ProbedModifier {
                    target: ProbeTarget::Enemy,
                    property: DEFENSE,
                    amount: -5.0,
                    duration_secs: None,
                },
            ],
            movement_pcts: vec![ProbedMovement {
                target: ProbeTarget::Enemy,
                pct: -35.0,
                duration_secs: None,
            }],
            ..ProbedAbility::default()
        };
        let modded_html = format_ability_spec_html_scoped(
            &world,
            &tables,
            Some(shale),
            Some(shale),
            &snap,
            ability,
            Some(&fixed_probe),
            TooltipTheme::Parchment,
            EffectScopeFilter::All,
        )
        .unwrap();
        let (_, modded_enemies) = modded_html
            .split_once("Effects (Enemies)")
            .expect("must have Effects (Enemies) section");
        assert!(
            modded_enemies.contains("Attack\t<font color='#990000'>-5</font>")
                && modded_enemies.contains("Defense\t<font color='#990000'>-5</font>")
                && modded_enemies.contains("Movement speed\t<font color='#990000'>-35%</font>"),
            "ability {ability}: probed fixed enemy stats must render red -5/-5/-35%: {modded_enemies}"
        );
    }
}

#[test]
fn weapon_strike_modifiers_nest_under_hits_not_as_target_buffs() {
    use super::probe::{CasterSnapshot, DamageHand, ProbeTarget, ProbedAbility, ProbedDamage, ProbedStatus};
    use super::specs::{EffectScopeFilter, format_ability_spec_html_scoped};
    use crate::game::combat::ability::TARGET_HOSTILE;
    use paragon_types::constants::property::{ARMOR_PENETRATION, ATTACK};

    let mut tables = make_tables();
    tables.rows = tables
        .rows
        .int(properties::ID, "NameStrID", ATTACK, 9101)
        .text(properties::ID, "Stat", ATTACK, "Attack")
        .int(properties::ID, "NameStrID", ARMOR_PENETRATION, 9102)
        .text(properties::ID, "Stat", ARMOR_PENETRATION, "Armor_Penetration");
    tables.strings.insert(9101, "Attack".to_owned());
    tables.strings.insert(9102, "Armor penetration".to_owned());
    for ability in [
        1, 3, 10, 38, 617, 708, 802, 804, 805, 3026, 3028, 3072, 460_003, 480_007,
    ] {
        tables.rows = tables.rows.int(abi_base::ID, "usetype", ability, 1).int(
            abi_base::ID,
            "targettype",
            ability,
            TARGET_HOSTILE,
        );
    }

    let mut world = World::default();
    let hero = world.add(ObjectType::Creature, "hero", "", OBJECT_INVALID, Vec3::ZERO);
    let snap = CasterSnapshot::from_world(&world, Some(hero));

    let render = |ability: i32, probed: &ProbedAbility| {
        format_ability_spec_html_scoped(
            &world,
            &tables,
            Some(hero),
            Some(hero),
            &snap,
            ability,
            Some(probed),
            TooltipTheme::Parchment,
            EffectScopeFilter::All,
        )
        .unwrap()
    };

    // 1. Shield Pummel (1): +10 Attack nests under Hit 1 (main hand) and Hits 2-3 (shield, Automatic + +2 Armor pen),
    //    never as a flush `Attack\t+10` buff under `Effects (Target)`.
    let pummel_probe = ProbedAbility {
        damages: vec![
            ProbedDamage {
                target: ProbeTarget::Enemy,
                damage_type: 1,
                amount: 45.95,
                hand: DamageHand::Main,
            },
            ProbedDamage {
                target: ProbeTarget::Enemy,
                damage_type: 1,
                amount: 45.95,
                hand: DamageHand::Off,
            },
            ProbedDamage {
                target: ProbeTarget::Enemy,
                damage_type: 1,
                amount: 36.12,
                hand: DamageHand::Off,
            },
        ],
        statuses: vec![ProbedStatus {
            target: ProbeTarget::Enemy,
            name: "Stun",
            duration_secs: Some(4.0),
        }],
        ..ProbedAbility::default()
    };
    let pummel = render(1, &pummel_probe);
    assert!(
        pummel.contains("Effects (Target)")
            && !pummel.contains("Attack\t")
            && !pummel.contains("Armor penetration\t")
            && pummel.matches("  (+10 Attack)").count() == 3
            && pummel.matches("  (Automatic)").count() == 2
            && pummel.matches("  (+2 Armor penetration)").count() == 2,
        "Shield Pummel must nest +10 Attack on all 3 strikes and +2 Armor penetration on both shield strikes: {pummel}"
    );

    // 2. Cripple (10) & Crippling Shot (805): attacker +5 Attack nests under the strike, while the target -10 Attack
    //    debuff remains a flush target row.
    let single_hit = ProbedAbility {
        damages: vec![ProbedDamage {
            target: ProbeTarget::Enemy,
            damage_type: 1,
            amount: 40.0,
            hand: DamageHand::Main,
        }],
        ..ProbedAbility::default()
    };
    for ability in [10, 805] {
        let html = render(ability, &single_hit);
        assert!(
            html.contains("  (+5 Attack)")
                && html.contains("Attack\t<font color='#990000'>-10</font>")
                && !html.contains("Attack\t<font color='#006600'>"),
            "ability {ability} must nest +5 Attack under the hit and keep only -10 Attack as a target debuff: {html}"
        );
    }

    // 3. Assault (38): +8 Attack and +3 Armor penetration nest under every one of its 4 main-hand strikes.
    let assault_probe = ProbedAbility {
        damages: vec![
            ProbedDamage {
                target: ProbeTarget::Enemy,
                damage_type: 1,
                amount: 27.5,
                hand: DamageHand::Main,
            };
            4
        ],
        ..ProbedAbility::default()
    };
    let assault = render(38, &assault_probe);
    assert!(
        !assault.contains("Attack\t")
            && !assault.contains("Armor penetration\t")
            && assault.matches("  (+8 Attack)").count() == 4
            && assault.matches("  (+3 Armor penetration)").count() == 4,
        "Assault must nest +8 Attack and +3 Armor penetration under all 4 strikes: {assault}"
    );

    // 4. All other single-hit weapon talents with Attack / Armor penetration strike modifiers must never emit
    //    flush positive Attack or Armor penetration rows inside `Effects (Target)`.
    for ability in [3, 617, 708, 802, 804, 3026, 3028, 3072, 460_003, 480_007] {
        let html = render(ability, &single_hit);
        let (_, target_sec) = html.split_once("Effects (Target)").unwrap();
        assert!(
            !target_sec.contains("Attack\t") && !target_sec.contains("Armor penetration\t"),
            "ability {ability} leaked flush Attack/Armor penetration row into Effects (Target): {target_sec}"
        );
    }
}

#[test]
fn unified_threat_sections_poisons_and_generic_prober_routing() {
    use super::probe::{
        CasterSnapshot, DamageHand, ProbeTarget, ProbedAbility, ProbedDamage, ProbedDot, ProbedEnchantDamage,
        ProbedHeal, ProbedImmunity, ProbedManaStamina, ProbedModifier, ProbedMovement, ProbedStatus,
    };
    use super::specs::{EffectScopeFilter, format_ability_spec_html_scoped, format_probed_ability_spec_html};
    use crate::game::combat::ability::{TARGET_HOSTILE, TARGET_SELF};
    use paragon_types::constants::property::{ARMOR, ATTACK, DEFENSE};

    let mut tables = make_tables();
    tables.rows = tables
        .rows
        .int(properties::ID, "NameStrID", ATTACK, 9201)
        .text(properties::ID, "Stat", ATTACK, "Attack")
        .int(properties::ID, "NameStrID", DEFENSE, 9202)
        .text(properties::ID, "Stat", DEFENSE, "Defense")
        .int(properties::ID, "NameStrID", ARMOR, 9203)
        .text(properties::ID, "Stat", ARMOR, "Armor");
    tables.strings.insert(9201, "Attack".to_owned());
    tables.strings.insert(9202, "Defense".to_owned());
    tables.strings.insert(9203, "Armor".to_owned());

    // Mirror real `abi_base.gda` flags that previously caused section misclassifications:
    // - Self-AoE abilities (`TARGET_SELF` + `aoe_type=1`): Taunt (3041), Disengage (3016), Devour (3065), Cleanse Area (3017)
    for ability in [3041, 3016, 3065, 3017] {
        tables.rows = tables
            .rows
            .int(abi_base::ID, "usetype", ability, 4)
            .int(abi_base::ID, "targettype", ability, TARGET_SELF)
            .int(abi_base::ID, "aoe_type", ability, 1);
    }
    // - Weapon poisons (`TARGET_SELF` + `aoe_idx=300`)
    for ability in [200_235, 200_236, 200_238, 200_240, 200_241, 200_243, 200_249] {
        tables.rows = tables
            .rows
            .int(abi_base::ID, "usetype", ability, 4)
            .int(abi_base::ID, "targettype", ability, TARGET_SELF)
            .int(abi_base::ID, "aoe_idx", ability, 300);
    }
    // - Suppressing Fire (801): modal (`usetype=2`, `TARGET_SELF`)
    tables.rows = tables
        .rows
        .int(abi_base::ID, "usetype", 801, 2)
        .int(abi_base::ID, "targettype", 801, TARGET_SELF);
    // - Frightening Appearance (3066), Mark of Death (3060), Distraction (701), Force Field (17019)
    for ability in [3066, 3060, 701, 17_019] {
        tables.rows = tables.rows.int(abi_base::ID, "usetype", ability, 4).int(
            abi_base::ID,
            "targettype",
            ability,
            TARGET_HOSTILE,
        );
    }
    // - Custom unspec'd modded ability (999_999): single-target hostile
    tables.rows =
        tables
            .rows
            .int(abi_base::ID, "usetype", 999_999, 4)
            .int(abi_base::ID, "targettype", 999_999, TARGET_HOSTILE);

    let mut world = World::default();
    let hero = world.add(ObjectType::Creature, "hero", "", OBJECT_INVALID, Vec3::ZERO);
    let snap = CasterSnapshot::from_world(&world, Some(hero));

    let render = |ability: i32| {
        format_ability_spec_html_scoped(
            &world,
            &tables,
            Some(hero),
            Some(hero),
            &snap,
            ability,
            None,
            TooltipTheme::Parchment,
            EffectScopeFilter::All,
        )
        .unwrap()
    };

    // 1. ALL caster threat abilities route Threat into `Effects (Self)`, never `Effects (Enemies)` or `Effects (Target)`.
    for ability in [
        808, 3016, 3023, 3041, 12_006, 300_200, 400_002, 401_113, 401_310, 402_302, 480_023,
    ] {
        let html = render(ability);
        let (_, after_self) = html
            .split_once("Effects (Self)")
            .unwrap_or_else(|| panic!("ability {ability} must have Effects (Self): {html}"));
        let self_only = after_self
            .split_once("Effects (")
            .map_or(after_self, |(before, _)| before);
        assert!(
            self_only.contains("Threat"),
            "ability {ability} must emit Threat inside Effects (Self): {html}"
        );
        if let Some((_, rest)) = after_self.split_once("Effects (") {
            assert!(
                !rest.contains("Threat"),
                "ability {ability} must not emit Threat outside Effects (Self): {html}"
            );
        }
    }

    // 2. Genuine target-threat clearing (Force Field & Distraction) stays inside `Effects (Target)`.
    for ability in [701, 17_019] {
        let html = render(ability);
        let (_, target_sec) = html.split_once("Effects (Target)").unwrap();
        assert!(
            target_sec.contains("Threat") && target_sec.contains("Cleared"),
            "ability {ability} must keep target Threat Cleared inside Effects (Target): {html}"
        );
    }

    // 3. Devour -> Effects (Self); Cleanse Area -> Effects (Area); Suppressing Fire -> Effects (Target).
    let devour = render(3065);
    assert!(
        devour.contains("Effects (Self)") && !devour.contains("Effects (Enemies)"),
        "Devour must render under Effects (Self), not Effects (Enemies): {devour}"
    );
    let cleanse = render(3017);
    assert!(
        cleanse.contains("Effects (Area)") && !cleanse.contains("Effects (Enemies)"),
        "Cleanse Area must render under Effects (Area): {cleanse}"
    );
    let suppress = render(801);
    assert!(
        suppress.contains("Effects (Target)") && !suppress.contains("Effects (Self)"),
        "Suppressing Fire must render under Effects (Target): {suppress}"
    );

    // 4. Frightening Appearance splits Taunt passive synergy into Effects (Self) and Fear into Effects (Target).
    let fright = render(3066);
    assert!(
        fright.contains("Effects (Self)")
            && fright.contains("Effects (Target)")
            && fright.find("Effects (Self)").unwrap() < fright.find("Effects (Target)").unwrap(),
        "Frightening Appearance must place Taunt synergy under Effects (Self) before Effects (Target): {fright}"
    );

    // 5. Mark of Death colors +20% Damage taken red (recipient-relative polarity, matching Weak Points / Blood Thirst).
    let mark = render(3060);
    assert!(
        mark.contains("Damage taken\t<font color='#990000'>+20%</font>"),
        "Mark of Death must color +20% Damage taken red: {mark}"
    );

    // 6. Weapon poisons never fall into Effects (Enemies) despite `aoe_idx=300`: coatings live in Effects (Self)
    //    and on-hit enemy procs live in Effects (Target).
    let venom = render(200_235);
    assert!(
        venom.contains("Effects (Self)") && venom.contains("Effects (Target)") && !venom.contains("Effects (Enemies)"),
        "Venom must split Effects (Self) coating and Effects (Target) slow: {venom}"
    );
    let demonic = render(200_243);
    assert!(
        demonic.contains("Effects (Self)") && !demonic.contains("Effects (Enemies)"),
        "Demonic Poison must render under Effects (Self), not Effects (Enemies): {demonic}"
    );
    let sb = render(200_240);
    assert!(
        sb.contains("Effects (Target)") && !sb.contains("Effects (Enemies)"),
        "Soldier's Bane must render on-hit Stamina effect under Effects (Target): {sb}"
    );

    // 7. Generic probed abilities (unspec'd/modded) use the exact same SpecBuilder sectioning + caster threat path.
    let modded_probe = ProbedAbility {
        enchant_damages: vec![ProbedEnchantDamage {
            target: ProbeTarget::Self_,
            damage_type: 2,
            amount: 5.0,
            duration_secs: Some(60.0),
        }],
        mana_stamina: vec![ProbedManaStamina {
            target: ProbeTarget::Enemy,
            label: "Mana",
            amount: -25.0,
        }],
        threat_flat: Some(250.0),
        movement_pcts: vec![ProbedMovement {
            target: ProbeTarget::Enemy,
            pct: -30.0,
            duration_secs: Some(10.0),
        }],
        modifiers: vec![
            ProbedModifier {
                target: ProbeTarget::Self_,
                property: ARMOR,
                amount: 5.0,
                duration_secs: Some(20.0),
            },
            ProbedModifier {
                target: ProbeTarget::Ally,
                property: DEFENSE,
                amount: 10.0,
                duration_secs: Some(20.0),
            },
            ProbedModifier {
                target: ProbeTarget::Enemy,
                property: ATTACK,
                amount: -15.0,
                duration_secs: Some(10.0),
            },
        ],
        ..ProbedAbility::default()
    };
    let generic_html = format_probed_ability_spec_html(
        &world,
        &tables,
        Some(hero),
        999_999,
        &modded_probe,
        None,
        TooltipTheme::Parchment,
    );
    let self_pos = generic_html.find("Effects (Self)").expect("must have Effects (Self)");
    let ally_pos = generic_html.find("Effects (Ally)").expect("must have Effects (Ally)");
    let target_pos = generic_html
        .find("Effects (Target)")
        .expect("must have Effects (Target)");
    assert!(
        self_pos < ally_pos && ally_pos < target_pos,
        "generic prober must order Effects (Self) < Effects (Ally) < Effects (Target): {generic_html}"
    );
    let self_chunk = &generic_html[self_pos..ally_pos];
    let ally_chunk = &generic_html[ally_pos..target_pos];
    let target_chunk = &generic_html[target_pos..];
    assert!(
        self_chunk.contains("Threat")
            && self_chunk.contains("+250")
            && self_chunk.contains("Armor")
            && self_chunk.contains("Melee fire damage"),
        "Self section must hold Threat, Armor, and weapon coating: {self_chunk}"
    );
    assert!(
        ally_chunk.contains("Defense") && ally_chunk.contains("+10"),
        "Ally section must hold Ally Defense buff: {ally_chunk}"
    );
    assert!(
        target_chunk.contains("Attack")
            && target_chunk.contains("-15")
            && target_chunk.contains("Mana")
            && target_chunk.contains("-25")
            && target_chunk.contains("Movement speed")
            && target_chunk.contains("-30%")
            && !target_chunk.contains("Threat"),
        "Target section must hold enemy debuffs only (no Threat): {target_chunk}"
    );

    // 8. Generic probed party aura (identical `Self_` + `Ally` heal, enchant, immunity, modifier, movement, plus a
    //    caster-only upkeep penalty) coalesces every shared effect type into `Effects (Party)` through ONE code path.
    tables.rows =
        tables
            .rows
            .int(abi_base::ID, "usetype", 999_998, 2)
            .int(abi_base::ID, "targettype", 999_998, TARGET_SELF);
    let party_probe = ProbedAbility {
        heals: vec![
            ProbedHeal {
                target: ProbeTarget::Self_,
                amount: 60.0,
            },
            ProbedHeal {
                target: ProbeTarget::Ally,
                amount: 60.0,
            },
        ],
        enchant_damages: vec![
            ProbedEnchantDamage {
                target: ProbeTarget::Self_,
                damage_type: 2,
                amount: 8.0,
                duration_secs: None,
            },
            ProbedEnchantDamage {
                target: ProbeTarget::Ally,
                damage_type: 2,
                amount: 8.0,
                duration_secs: None,
            },
        ],
        immunities: vec![
            ProbedImmunity {
                target: ProbeTarget::Self_,
                name: "Flanking",
                duration_secs: None,
            },
            ProbedImmunity {
                target: ProbeTarget::Ally,
                name: "Flanking",
                duration_secs: None,
            },
        ],
        movement_pcts: vec![
            ProbedMovement {
                target: ProbeTarget::Self_,
                pct: 25.0,
                duration_secs: None,
            },
            ProbedMovement {
                target: ProbeTarget::Ally,
                pct: 25.0,
                duration_secs: None,
            },
        ],
        modifiers: vec![
            ProbedModifier {
                target: ProbeTarget::Self_,
                property: ARMOR,
                amount: -5.0,
                duration_secs: None,
            },
            ProbedModifier {
                target: ProbeTarget::Self_,
                property: DEFENSE,
                amount: 10.0,
                duration_secs: None,
            },
            ProbedModifier {
                target: ProbeTarget::Ally,
                property: DEFENSE,
                amount: 10.0,
                duration_secs: None,
            },
        ],
        ..ProbedAbility::default()
    };
    let party_html = format_probed_ability_spec_html(
        &world,
        &tables,
        Some(hero),
        999_998,
        &party_probe,
        Some(("Radius", 10.0)),
        TooltipTheme::Parchment,
    );
    let (self_part, party_part) = party_html
        .split_once("Effects (Party)")
        .expect("shared Self+Ally buffs must coalesce into Effects (Party)");
    assert!(
        self_part.contains("Effects (Self)")
            && self_part.contains("Armor")
            && self_part.contains("-5")
            && !self_part.contains("Defense")
            && !self_part.contains("Movement speed")
            && !self_part.contains("Health")
            && !self_part.contains("Flanking"),
        "Self section must hold caster-only penalty only: {self_part}"
    );
    assert!(
        !party_html.contains("Effects (Ally)")
            && party_part.contains("Health")
            && party_part.contains("+60")
            && party_part.contains("Melee fire damage")
            && party_part.contains("+8")
            && party_part.contains("Flanking")
            && party_part.contains("Immune")
            && party_part.contains("Defense")
            && party_part.contains("+10")
            && party_part.contains("Movement speed")
            && party_part.contains("+25%")
            && party_part.contains("Radius")
            && party_part.contains("10m"),
        "Party section must hold coalesced heal/enchant/immunity/mod/movement + Radius: {party_part}"
    );

    // 9. AoE ally-only effect (excluding caster) routes to `Effects (Allies)`, NOT `Effects (Ally)` or `Effects (Party)`.
    tables.rows = tables
        .rows
        .int(abi_base::ID, "usetype", 999_997, 1)
        .int(abi_base::ID, "targettype", 999_997, TARGET_SELF)
        .int(abi_base::ID, "aoe_type", 999_997, 1);
    let allies_probe = ProbedAbility {
        heals: vec![ProbedHeal {
            target: ProbeTarget::Ally,
            amount: 45.0,
        }],
        statuses: vec![ProbedStatus {
            target: ProbeTarget::Self_,
            name: "Paralyze",
            duration_secs: Some(6.0),
        }],
        ..ProbedAbility::default()
    };
    let allies_html = format_probed_ability_spec_html(
        &world,
        &tables,
        Some(hero),
        999_997,
        &allies_probe,
        Some(("Radius", 8.0)),
        TooltipTheme::Parchment,
    );
    let (allies_self, allies_rest) = allies_html
        .split_once("Effects (Allies)")
        .expect("AoE ally-only heal must route to Effects (Allies)");
    assert!(
        allies_self.contains("Effects (Self)") && allies_self.contains("Paralyze"),
        "self-status must route to Effects (Self): {allies_self}"
    );
    assert!(
        allies_rest.contains("Health")
            && allies_rest.contains("+45")
            && allies_rest.contains("Radius")
            && allies_rest.contains("8m")
            && !allies_html.contains("Effects (Party)"),
        "Effects (Allies) must hold ally-only AoE heal + Radius: {allies_rest}"
    );

    // 10. AoE enemy-only damage routes to `Effects (Enemies)`, and repeated identical hits on the SAME participant
    //     (multi-hit attacks) stay separate rows instead of being falsely coalesced.
    tables.rows = tables
        .rows
        .int(abi_base::ID, "usetype", 999_996, 1)
        .int(abi_base::ID, "targettype", 999_996, TARGET_HOSTILE)
        .int(abi_base::ID, "aoe_type", 999_996, 1);
    let enemies_probe = ProbedAbility {
        damages: vec![
            ProbedDamage {
                target: ProbeTarget::Enemy,
                damage_type: 2,
                amount: 30.0,
                hand: DamageHand::Any,
            },
            ProbedDamage {
                target: ProbeTarget::Enemy,
                damage_type: 2,
                amount: 30.0,
                hand: DamageHand::Any,
            },
        ],
        ..ProbedAbility::default()
    };
    let enemies_html = format_probed_ability_spec_html(
        &world,
        &tables,
        Some(hero),
        999_996,
        &enemies_probe,
        Some(("Radius", 6.0)),
        TooltipTheme::Parchment,
    );
    assert!(
        enemies_html.contains("Effects (Enemies)")
            && !enemies_html.contains("Effects (Target)")
            && enemies_html.matches("Fire damage\t30").count() == 2
            && enemies_html.contains("Radius")
            && enemies_html.contains("6m"),
        "AoE enemy-only multi-hit must route to Effects (Enemies) with both hits preserved: {enemies_html}"
    );

    // 11. Friendly-fire AoE hitting both `Ally` and `Enemy` (damage, DoT, status) coalesces into `Effects (Area)`
    //     with Radius attached to `Effects (Area)` rather than duplicating across `Allies` and `Enemies`.
    let area_probe = ProbedAbility {
        damages: vec![
            ProbedDamage {
                target: ProbeTarget::Ally,
                damage_type: 2,
                amount: 55.0,
                hand: DamageHand::Any,
            },
            ProbedDamage {
                target: ProbeTarget::Enemy,
                damage_type: 2,
                amount: 55.0,
                hand: DamageHand::Any,
            },
        ],
        dots: vec![
            ProbedDot {
                target: ProbeTarget::Ally,
                damage_type: 2,
                amount: 12.0,
                duration_secs: Some(10.0),
            },
            ProbedDot {
                target: ProbeTarget::Enemy,
                damage_type: 2,
                amount: 12.0,
                duration_secs: Some(10.0),
            },
        ],
        statuses: vec![
            ProbedStatus {
                target: ProbeTarget::Ally,
                name: "Knockdown",
                duration_secs: None,
            },
            ProbedStatus {
                target: ProbeTarget::Enemy,
                name: "Knockdown",
                duration_secs: None,
            },
        ],
        ..ProbedAbility::default()
    };
    let area_html = format_probed_ability_spec_html(
        &world,
        &tables,
        Some(hero),
        999_996,
        &area_probe,
        Some(("Radius", 10.0)),
        TooltipTheme::Parchment,
    );
    assert!(
        area_html.contains("Effects (Area)")
            && !area_html.contains("Effects (Enemies)")
            && !area_html.contains("Effects (Allies)")
            && area_html.matches("Fire damage\t55").count() == 1
            && area_html.matches("12/s").count() == 1
            && area_html.matches("Knockdown").count() == 1
            && area_html.contains("Radius")
            && area_html.contains("10m"),
        "friendly-fire AoE must coalesce Ally+Enemy damage/DoT/status into Effects (Area): {area_html}"
    );
}

#[test]
fn cleanup_regressions_damage_taken_fallback_merge_apostrophe_and_quake_scaling() {
    use super::format::{escape_marker_attr, finalize_console_examine, format_property_delta};
    use super::probe::{
        CasterSnapshot, DamageHand, ProbeTarget, ProbedAbility, ProbedDamage, ProbedModifier, ReverseSynergy,
    };
    use super::props::{PROP_DAMAGE_TAKEN, PROP_FATIGUE};
    use super::specs::{
        EffectScopeFilter, format_ability_spec_html_scoped, format_fallback_ability_html, format_reverse_synergies_html,
    };

    // 1. PROP_DAMAGE_TAKEN formats fractional values as signed percentages with lower-is-better polarity.
    let (pos_dt, pos_good) = format_property_delta(PROP_DAMAGE_TAKEN, 0.25);
    assert_eq!(pos_dt, "+25%");
    assert!(!pos_good, "increasing damage taken must be red/bad");
    let (neg_dt, neg_good) = format_property_delta(PROP_DAMAGE_TAKEN, -0.15);
    assert_eq!(neg_dt, "-15%");
    assert!(neg_good, "reducing damage taken must be green/good");

    // 2. <paragon-total> marker escaping round-trips apostrophes cleanly through finalize_console_examine.
    let title = "Alistair's Armor";
    let escaped = escape_marker_attr(title);
    let html = format!("<paragon-total title='{escaped}' value='15' replace-header='1'/>Body");
    let (hdr, body) = finalize_console_examine(Some("Old Header"), &html);
    assert_eq!(hdr.as_deref(), Some("Alistair's Armor (15)"));
    assert_eq!(body, "Body");

    // 3. Fatigue EquipmentBase rows use signed red polarity (not neutral white), matching lower-is-better total.
    let bd = super::breakdown::StatBreakdown {
        property: PROP_FATIGUE,
        is_percent: true,
        base: 0.0,
        contributions: vec![super::breakdown::StatContribution {
            kind: super::breakdown::ContributionKind::EquipmentBase,
            label: "Massive Plate".to_owned(),
            amount: 12.5,
            detail: None,
            bonus: None,
        }],
        raw_total: 12.5,
        total: 12.5,
        clamped_from: None,
    };
    let fatigue_html = format_stat_breakdown_html(&bd);
    assert!(
        fatigue_html.contains("+12.5%") && fatigue_html.contains("#E05555"),
        "Fatigue EquipmentBase should render signed red +12.5%: {fatigue_html}"
    );

    // 4. Reverse synergies format negative damage deltas without double sign and color threat consistently.
    let mut world = World::default();
    let hero = world.add(ObjectType::Creature, "hero", "", OBJECT_INVALID, Vec3::ZERO);
    let mut tables = make_tables();
    tables.rows = tables
        .rows
        .ids(abi_base::ID, &[900_001, 900_002])
        .int(abi_base::ID, "NameStrRef", 900_001, 9101)
        .int(abi_base::ID, "Passive_ID", 900_002, 501)
        .ids(passive_abilities::ID, &[501])
        .int(passive_abilities::ID, "Conditional", 501, 0)
        .int(passive_abilities::ID, "Prop1", 501, PROP_ARMOR)
        .float(passive_abilities::ID, "Modifier1", 501, 4.0);
    tables.strings.insert(9101, "Test Strike".to_owned());

    let syn = ReverseSynergy {
        active_ability: 900_001,
        modifier_deltas: Vec::new(),
        damage_delta: Some((1, -5.0)),
        added_statuses: Vec::new(),
        added_immunities: Vec::new(),
        threat_delta: Some(25.0),
    };
    let syn_html = format_reverse_synergies_html(
        &world,
        &tables,
        Some(hero),
        std::slice::from_ref(&syn),
        TooltipTheme::Parchment,
    );
    assert!(
        syn_html.contains("  Physical damage\t<font color='#990000'>-5</font>")
            && !syn_html.contains("+-5")
            && syn_html.contains("  Threat\t<font color='#990000'>+25</font>"),
        "reverse synergy must format negative damage cleanly and color +Threat red: {syn_html}"
    );

    // 5. Unified fallback merges passive_abilities + probed self modifiers + reverse synergies under ONE Effects (Self).
    let snap = CasterSnapshot::from_world(&world, Some(hero));
    let self_probe = ProbedAbility {
        modifiers: vec![ProbedModifier {
            target: ProbeTarget::Self_,
            property: PROP_DEFENSE,
            amount: 6.0,
            duration_secs: None,
        }],
        ..ProbedAbility::default()
    };
    let fallback_html = format_fallback_ability_html(
        &world,
        &tables,
        Some(hero),
        &snap,
        900_002,
        Some(&self_probe),
        &[syn],
        None,
        TooltipTheme::Parchment,
    );
    assert_eq!(
        fallback_html.matches("Effects (Self)").count(),
        1,
        "fallback must merge passive + probed + reverse synergies into a single Effects (Self) header: {fallback_html}"
    );
    assert!(
        fallback_html.contains("Armor")
            && fallback_html.contains("+4")
            && fallback_html.contains("Defense")
            && fallback_html.contains("+6")
            && fallback_html.contains("Test Strike"),
        "merged fallback must preserve all three sources: {fallback_html}"
    );

    // 6. Runic Golem Quake (480009) & Ogre Stomp (460002) display live probed damage directly without re-scaling.
    let hit_probe = ProbedAbility {
        damages: vec![ProbedDamage {
            target: ProbeTarget::Enemy,
            damage_type: 1,
            amount: 40.0,
            hand: DamageHand::Main,
        }],
        ..ProbedAbility::default()
    };
    for abi in [480_009, 460_002] {
        let html = format_ability_spec_html_scoped(
            &world,
            &tables,
            Some(hero),
            Some(hero),
            &snap,
            abi,
            Some(&hit_probe),
            TooltipTheme::Parchment,
            EffectScopeFilter::All,
        )
        .expect("spec must render");
        assert!(
            html.contains("Physical damage\t40") && !html.contains("\t20") && !html.contains("\t30"),
            "ability {abi} must not double-scale already-scaled probed damage: {html}"
        );
    }
}

#[test]
fn audit_regressions_party_coalesce_aoe_durations_status_ally_traps_and_dfopts() {
    use crate::game::combat::ability::{TARGET_FRIENDLY, TARGET_HOSTILE};

    use super::dains_fixes::{
        OPT_CRUSHING_PRISON_BOSSES, OPT_TRUE_DISPLAY_DAMAGE, TABLE_DFOPTS, crushing_prison_disables_bosses,
        true_display_damage_enabled,
    };
    use super::probe::{CasterSnapshot, ProbeTarget, ProbedAbility, ProbedManaStamina, ProbedModifier, ProbedMovement};
    use super::specs::{
        EffectScopeFilter, format_ability_spec_html_scoped, format_fallback_ability_html,
        format_probed_ability_spec_html,
    };

    // 1. Dain's Fixes dfopts: boolean options use `!= 0`, True display damage matches `1 | 2` only.
    let mut df_tables = make_tables();
    df_tables.rows = df_tables
        .rows
        .ids(TABLE_DFOPTS, &[OPT_CRUSHING_PRISON_BOSSES, OPT_TRUE_DISPLAY_DAMAGE])
        .int(TABLE_DFOPTS, "Enabled", OPT_CRUSHING_PRISON_BOSSES, -1)
        .int(TABLE_DFOPTS, "Enabled", OPT_TRUE_DISPLAY_DAMAGE, 3);
    assert!(
        crushing_prison_disables_bosses(&df_tables),
        "boolean dfopts follow JZ (!= 0)"
    );
    assert!(
        !true_display_damage_enabled(&df_tables),
        "opt 7 only enables on explicit 1 or 2"
    );
    let mut df_tables_dps = make_tables();
    df_tables_dps.rows = df_tables_dps.rows.ids(TABLE_DFOPTS, &[OPT_TRUE_DISPLAY_DAMAGE]).int(
        TABLE_DFOPTS,
        "Enabled",
        OPT_TRUE_DISPLAY_DAMAGE,
        2,
    );
    assert!(true_display_damage_enabled(&df_tables_dps));

    let mut world = World::default();
    let hero = world.add(ObjectType::Creature, "hero", "", OBJECT_INVALID, Vec3::ZERO);
    let ally = world.add(ObjectType::Creature, "ally", "", OBJECT_INVALID, Vec3::ZERO);
    let snap = CasterSnapshot::from_world(&world, Some(hero));
    let mut tables = make_tables();

    // 2. Dual-target Force Field (17019) cast on an ally still renders under StatusAlly.
    tables.rows = tables.rows.ids(abi_base::ID, &[17_019]).int(
        abi_base::ID,
        "TargetType",
        17_019,
        TARGET_FRIENDLY | TARGET_HOSTILE,
    );
    let ff_ally = format_ability_spec_html_scoped(
        &world,
        &tables,
        Some(hero),
        Some(ally),
        &snap,
        17_019,
        None,
        TooltipTheme::Dark,
        EffectScopeFilter::StatusAlly,
    )
    .expect("Force Field spec must render");
    assert!(
        ff_ally.contains("Effects (Target)") && ff_ally.contains("Immune") && ff_ally.contains("Paralyze"),
        "Force Field on an ally must preserve Effects (Target) under StatusAlly: {ff_ally}"
    );

    // 3. Party Mana/Stamina coalesces class-specific Self_ ("Mana") with Ally ("Mana / Stamina") into Effects (Party).
    let party_ms_probe = ProbedAbility {
        mana_stamina: vec![
            ProbedManaStamina {
                target: ProbeTarget::Self_,
                amount: 40.0,
                label: "Mana",
            },
            ProbedManaStamina {
                target: ProbeTarget::Ally,
                amount: 40.0,
                label: "Mana / Stamina",
            },
        ],
        ..ProbedAbility::default()
    };
    let party_ms_html = format_probed_ability_spec_html(
        &world,
        &tables,
        Some(hero),
        999_991,
        &party_ms_probe,
        None,
        TooltipTheme::Parchment,
    );
    assert!(
        party_ms_html.contains("Effects (Party)")
            && !party_ms_html.contains("Effects (Self)")
            && !party_ms_html.contains("Effects (Allies)")
            && party_ms_html.contains("Mana / Stamina")
            && party_ms_html.contains("+40"),
        "Self_ Mana + Ally Mana/Stamina must coalesce into Effects (Party): {party_ms_html}"
    );

    // 4. Persistent AoE with matching timed modifier & movement emits ONE footer Duration (no duplicates).
    tables.rows = tables
        .rows
        .ids(abi_base::ID, &[999_992, 999_993, 401_113, 430_060, 430_061])
        .int(abi_base::ID, "TargetType", 999_992, TARGET_HOSTILE)
        .int(abi_base::ID, "AOE_Type", 999_992, 1)
        .float(abi_base::ID, "AOE_Param1", 999_992, 6.0)
        .int(abi_base::ID, "TargetType", 999_993, TARGET_HOSTILE)
        .int(abi_base::ID, "AOE_Type", 999_993, 1)
        .float(abi_base::ID, "AOE_Param1", 999_993, 7.5)
        .int(abi_base::ID, "Passive_ID", 999_993, 502)
        .ids(passive_abilities::ID, &[502])
        .int(passive_abilities::ID, "Conditional", 502, 0)
        .int(passive_abilities::ID, "Prop1", 502, PROP_ARMOR)
        .float(passive_abilities::ID, "Modifier1", 502, 2.0)
        // Threat impact on Aura of the Stalwart Defender (401113) must not duplicate `Threat on pull`.
        .float(abi_base::ID, "threat_impact", 401_113, 5.0)
        // Trigger footprint 2.5m on Dispel/Elemental Trap must NOT override script's hardcoded 5m detonation radius.
        .int(abi_base::ID, "AOE_Type", 430_060, 1)
        .float(abi_base::ID, "AOE_Param1", 430_060, 2.5)
        .int(abi_base::ID, "AOE_Type", 430_061, 1)
        .float(abi_base::ID, "AOE_Param1", 430_061, 2.5);

    let aoe_probe = ProbedAbility {
        modifiers: vec![ProbedModifier {
            target: ProbeTarget::Enemy,
            property: PROP_DEFENSE,
            amount: -10.0,
            duration_secs: Some(20.0),
        }],
        movement_pcts: vec![ProbedMovement {
            target: ProbeTarget::Enemy,
            pct: -30.0,
            duration_secs: Some(20.0),
        }],
        aoe_duration_secs: Some(20.0),
        spawned_aoe: true,
        ..ProbedAbility::default()
    };
    let aoe_html = format_probed_ability_spec_html(
        &world,
        &tables,
        Some(hero),
        999_992,
        &aoe_probe,
        Some(("Radius", 6.0)),
        TooltipTheme::Parchment,
    );
    assert_eq!(
        aoe_html.matches("Duration").count(),
        1,
        "persistent AoE must not emit duplicate Duration rows for matching timed effects: {aoe_html}"
    );

    // 5. Fallback with passive rows + duration-only AoE probe keeps passive under Self and AoE under Enemies/Area.
    let dur_only_probe = ProbedAbility {
        aoe_duration_secs: Some(15.0),
        spawned_aoe: true,
        ..ProbedAbility::default()
    };
    let fb_html = format_fallback_ability_html(
        &world,
        &tables,
        Some(hero),
        &snap,
        999_993,
        Some(&dur_only_probe),
        &[],
        Some(("Radius", 7.5)),
        TooltipTheme::Parchment,
    );
    assert!(
        fb_html.contains("Effects (Self)")
            && fb_html.contains("Armor")
            && fb_html.contains("Effects (Enemies)")
            && fb_html.contains("7.5m")
            && fb_html.contains("15s"),
        "fallback must keep passive rows in Self and AoE Radius/Duration in target section: {fb_html}"
    );

    // 6. `self_threat_labeled` ("Threat on pull") prevents duplicate auto-injected `abi_base::threat_impact`.
    let aotd = format_ability_spec_html_scoped(
        &world,
        &tables,
        Some(hero),
        Some(hero),
        &snap,
        401_113,
        None,
        TooltipTheme::Parchment,
        EffectScopeFilter::All,
    )
    .expect("Aura of the Stalwart Defender must render");
    assert!(
        aotd.contains("Threat on pull") && !aotd.contains("Threat\t"),
        "self_threat_labeled must suppress duplicate auto-threat row: {aotd}"
    );

    // 7. Dispel Trap (430060) & Elemental Trap (430061) render 5m even when abi_base AOE_Param1 is 2.5m.
    for trap in [430_060, 430_061] {
        let html = format_ability_spec_html_scoped(
            &world,
            &tables,
            Some(hero),
            Some(hero),
            &snap,
            trap,
            None,
            TooltipTheme::Parchment,
            EffectScopeFilter::All,
        )
        .expect("trap spec must render");
        assert!(
            html.contains("Radius\t5m") && !html.contains("2.5m"),
            "trap {trap} must show script's 5m detonation radius, not 2.5m trigger footprint: {html}"
        );
    }

    // 8. Haste (10208) routes extra probed modifiers via unified RecipientMask: Self_-only lands in Effects (Self),
    //    and Self_+Ally lands once under Effects (Party) with zero duplication.
    let haste_extra = ProbedAbility {
        modifiers: vec![
            ProbedModifier {
                target: ProbeTarget::Self_,
                property: PROP_ARMOR,
                amount: -5.0,
                duration_secs: None,
            },
            ProbedModifier {
                target: ProbeTarget::Self_,
                property: PROP_DEFENSE,
                amount: 10.0,
                duration_secs: None,
            },
            ProbedModifier {
                target: ProbeTarget::Ally,
                property: PROP_DEFENSE,
                amount: 10.0,
                duration_secs: None,
            },
        ],
        ..ProbedAbility::default()
    };
    let haste_html = format_ability_spec_html_scoped(
        &world,
        &tables,
        Some(hero),
        Some(hero),
        &snap,
        10_208,
        Some(&haste_extra),
        TooltipTheme::Parchment,
        EffectScopeFilter::All,
    )
    .expect("Haste must render");
    let (haste_self, haste_party) = haste_html
        .split_once("Effects (Party)")
        .expect("Haste must have Self and Party sections");
    assert!(
        haste_self.contains("Armor")
            && haste_self.contains("-5")
            && !haste_party.contains("Armor")
            && !haste_self.contains("Defense")
            && haste_party.matches("Defense").count() == 1,
        "Haste extra mods must route Self_-only to Self and Self_+Ally once to Party: {haste_html}"
    );
}

#[test]
fn numeric_alignment_handles_parentheticals_ranges_and_long_suffixes() {
    use super::format::{format_section_html, format_sections_html, split_numeric_value};

    // 1. split_numeric_value accepts parenthetical qualifiers, ranges, and numeric ratios, while rejecting prose.
    assert_eq!(split_numeric_value("+5m (15m)"), Some(("+5", "m (15m)")));
    assert_eq!(
        split_numeric_value("+2 (+10 Spellpower)"),
        Some(("+2", " (+10 Spellpower)"))
    );
    assert_eq!(
        split_numeric_value("0.3x (up from 0.2x)"),
        Some(("0", ".3x (up from 0.2x)"))
    );
    assert_eq!(split_numeric_value("+5-10"), Some(("+5", "-10")));
    assert_eq!(split_numeric_value("1.5-4s"), Some(("1", ".5-4s")));
    assert_eq!(split_numeric_value("50% / 25%"), Some(("50", "% / 25%")));
    assert_eq!(split_numeric_value("58.88 / 4.05s"), Some(("58", ".88 / 4.05s")));
    assert_eq!(split_numeric_value("2x critical hit"), None);
    assert_eq!(split_numeric_value("50% of hit (4s)"), None);
    assert_eq!(split_numeric_value("+20% Max Health"), None);
    assert_eq!(split_numeric_value("10 + Remaining Stamina x 0.6"), None);
    assert_eq!(split_numeric_value("Immune (15s)"), None);

    let extract_stops = |html: &str| -> Vec<(String, f32)> {
        html.split("<textformat tabstops='")
            .skip(1)
            .map(|seg| {
                let (stop_str, rest) = seg.split_once("'>").expect("tabstops close");
                let stop: f32 = stop_str.parse().expect("numeric tabstop");
                let rest = rest.strip_prefix("<font color='#CEB874'>").unwrap_or(rest);
                let (label, _) = rest.split_once('\t').expect("tab separator");
                (label.to_owned(), stop)
            })
            .collect()
    };

    // 2. Supernatural Resilience layout: `+5m (15m)` aligns pixel-for-pixel with `+5`, `+5%`, and `+3` on both themes.
    let sections = vec![
        (
            "Effects (Self)".to_owned(),
            vec![
                ("Stone Aura".to_owned(), String::new(), String::new()),
                ("  Armor".to_owned(), "+5".to_owned(), "+5".to_owned()),
                ("  Spell resistance".to_owned(), "+10%".to_owned(), "+10%".to_owned()),
            ],
        ),
        (
            "Effects (Party)".to_owned(),
            vec![
                ("Stone Aura".to_owned(), String::new(), String::new()),
                ("  Combat health regen".to_owned(), "+2".to_owned(), "+2".to_owned()),
                ("  Spellpower".to_owned(), "+5".to_owned(), "+5".to_owned()),
                ("  Spell resistance".to_owned(), "+5%".to_owned(), "+5%".to_owned()),
                ("  Damage bonus".to_owned(), "+3".to_owned(), "+3".to_owned()),
                ("  Radius".to_owned(), "+5m (15m)".to_owned(), "+5m (15m)".to_owned()),
            ],
        ),
    ];
    for theme in [TooltipTheme::Parchment, TooltipTheme::Dark] {
        let html = format_sections_html(&sections, theme);
        let stops = extract_stops(&html);
        let stop_of = |lbl: &str| stops.iter().find(|(l, _)| l == lbl).expect(lbl).1;
        assert!(
            (stop_of("  Radius") - stop_of("  Spellpower")).abs() < 0.05,
            "{theme:?}: `+5m (15m)` must share the exact tabstop of `+5`: {stops:?}"
        );
        assert!(
            (stop_of("  Radius") - stop_of("  Armor")).abs() < 0.05,
            "{theme:?}: `+5m (15m)` must align across Effects (Self) and Effects (Party): {stops:?}"
        );
        assert!(
            stop_of("  Radius") > stop_of("  Spell resistance"),
            "{theme:?}: single-digit `+5m (15m)` must sit right of two-digit `+10%`: {stops:?}"
        );
    }

    // 3. Narrow Dark tooltip with one long parenthetical suffix (`0.3x (up from 0.2x)`) must NOT stagger sibling rows.
    let vuln_rows = vec![
        ("Elemental resistances".to_owned(), "-20%".to_owned(), "-20%".to_owned()),
        ("Mental resistance".to_owned(), "-20".to_owned(), "-20".to_owned()),
        ("Duration".to_owned(), "20s".to_owned(), "20s".to_owned()),
        (
            "  Drain multiplier".to_owned(),
            "0.3x (up from 0.2x)".to_owned(),
            "0.3x (up from 0.2x)".to_owned(),
        ),
    ];
    let vuln_html = format_section_html("Effects (Target)", &vuln_rows, TooltipTheme::Dark);
    let vuln_stops = extract_stops(&vuln_html);
    let stop_of = |lbl: &str| vuln_stops.iter().find(|(l, _)| l == lbl).expect(lbl).1;
    assert!(
        (stop_of("Elemental resistances") - stop_of("Mental resistance")).abs() < 0.05,
        "Dark: `-20%` and `-20` must stay aligned despite long parenthetical on Drain multiplier: {vuln_stops:?}"
    );
}
