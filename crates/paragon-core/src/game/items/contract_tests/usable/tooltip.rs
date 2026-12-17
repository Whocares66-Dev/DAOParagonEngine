//! What the interface's tooltip asks of an item: `GuiFSCommand::GetItemRequirements`, the lines of its requirements,
//! its restrictions and the slot test, as the movie reads them. Lodged here, the interface's at its rollout.

use super::*;
use crate::game::abilities::held::AbilityType;
use crate::game::items::can_use::{CANNOT_EQUIP_ON_CREATURE, get_item_requirements};
use crate::tables::{bitm_base, itemprps};

fn answer(g: &mut Bench, d: &Sheets, item: u32, creature: u32) -> String {
    g.with_tables(Some(d), |f| get_item_requirements(&mut f.game, item, creature))
}

/// Both lines of [`DEMANDING_BASE`], each met.
const BOTH_MET: &str = "1;Requires: 12 Strength;1;Requires: 10 ?(Dex);";

const PLAINS: [(&str, i32, &str); 2] = [("two requirements", DEMANDING_BASE, BOTH_MET), ("none", PLAIN_BASE, "")];

/// When the interface asks GetItemRequirements for an item and no creature, the item shall immediately answer one line
/// "1;Requires: <value> <name>;" for each requirement. [`GuiFSCommand:: GetItemRequirements` 0x00715440 at
/// 0x0071562E..0x0071584F, 0x00715652, 0x007156A7]
/// Lodged here, the interface's at its rollout.
#[test]
fn each_requirement_is_a_line_with_its_value_and_its_property() {
    for (case, base, text) in PLAINS {
        let mut g = usable_game();
        let item = g.item_of(base);
        assert_eq!(answer(&mut g, &sheets(), item, OBJECT_INVALID), text, "{case}");
    }
}

/// If no properties table is there when the interface asks GetItemRequirements, then the item shall end each
/// requirement's line at its value. [`GuiFSCommand::GetItemRequirements` 0x00715440 at 0x007156A7]
/// Lodged here, the interface's at its rollout.
#[test]
fn without_the_properties_table_a_line_ends_at_its_value() {
    let mut d = sheets();
    d.rows.remove(&crate::tables::properties::ID);
    let mut g = usable_game();
    let item = g.item_of(DEMANDING_BASE);
    assert_eq!(
        answer(&mut g, &d, item, OBJECT_INVALID),
        "1;Requires: 12;1;Requires: 10;"
    );
}

/// A creature's totals, Combat Magic, whether it is of the pool, and the lines.
struct Of {
    case: &'static str,
    strength: f32,
    dexterity: f32,
    magic: f32,
    combat_magic: bool,
    in_pool: bool,
    text: &'static str,
}

const fn of(case: &'static str, totals: (f32, f32, f32), combat_magic: bool, in_pool: bool, text: &'static str) -> Of {
    Of {
        case,
        strength: totals.0,
        dexterity: totals.1,
        magic: totals.2,
        combat_magic,
        in_pool,
        text,
    }
}

const POOL: bool = true;
const OUTSIDE: bool = false;
const COMBAT_MAGIC_GIVEN: bool = true;
const NONE_GIVEN: bool = false;
/// A mage's totals of strength, dexterity and magic.
const MAGE: (f32, f32, f32) = (5.0, 10.0, 20.0);
const NEITHER_MET: &str = "0;Requires: 12 Strength;0;Requires: 10 ?(Dex);";
const MAGIC_MET: &str = "1;Requires: 12 Magic;1;Requires: 10 ?(Dex);";
const STRENGTH_UNMET: &str = "0;Requires: 12 Strength;1;Requires: 10 ?(Dex);";

const OFS: [Of; 6] = [
    of("short of both", (12.0, 9.0, 0.0), NONE_GIVEN, POOL, NEITHER_MET),
    of("enough of both", (12.9, 10.0, 0.0), NONE_GIVEN, POOL, BOTH_MET),
    of("nothing at all", (0.0, 0.0, 0.0), NONE_GIVEN, POOL, BOTH_MET),
    of("outside the pool", (12.0, 9.0, 0.0), NONE_GIVEN, OUTSIDE, BOTH_MET),
    of("magic as strength", MAGE, COMBAT_MAGIC_GIVEN, POOL, MAGIC_MET),
    of("no Combat Magic", MAGE, NONE_GIVEN, POOL, STRENGTH_UNMET),
];

/// When the interface asks GetItemRequirements for an item and a creature, the item shall immediately mark each
/// requirement line as the creature's rule meets it. [`GuiFSCommand::GetItemRequirements` 0x00715440 at 0x00715625,
/// 0x00715640; `CCCreature::MeetsItemRequirement` 0x006ACEB0]
/// Lodged here, the interface's at its rollout.
#[test]
fn a_requirement_is_met_as_the_creatures_rule_says() {
    for Of {
        case,
        strength,
        dexterity,
        magic,
        combat_magic,
        in_pool,
        text,
    } in OFS
    {
        let mut g = usable_game();
        let who = if in_pool { g.w.hero() } else { g.stranger() };
        set_total(&mut g, who, STRENGTH, strength);
        set_total(&mut g, who, DEXTERITY, dexterity);
        set_total(&mut g, who, MAGIC, magic);
        if combat_magic {
            g.w.abilities_mut(who).unwrap().give(AbilityType::Talent, COMBAT_MAGIC);
        }
        let item = g.item_of(DEMANDING_BASE);
        let got = answer(&mut g, &sheets(), item, who);
        assert_eq!(got, text, "{case}");
    }
}

const WITH_CREATURE: bool = true;
const WITHOUT_CREATURE: bool = false;

const RESTRICTIONS: [(&str, bool, &str); 2] = [
    ("no creature", WITHOUT_CREATURE, "1;?(Lbl);1;Mages only;"),
    ("a creature", WITH_CREATURE, "0;?(Lbl);1;Mages only;"),
];

/// When the interface asks GetItemRequirements for an item, the item shall immediately answer a line "<ok>;<name>;" for
/// each restriction, ok by its script for a creature. [`GuiFSCommand:: GetItemRequirements` 0x00715440 at
/// 0x00715949..0x00715B33, 0x00715AB5]
/// Lodged here, the interface's at its rollout.
#[test]
fn each_restriction_is_a_line_with_its_scripts_answer() {
    for (case, with_creature, text) in RESTRICTIONS {
        let mut g = usable_game();
        let staff = g.item_of(PLAIN_BASE);
        g.data(staff).props.properties = vec![NOT_A_RESTRICTION, 501, RESTRICTION_PROPERTY];
        let hero = g.w.hero();
        g.scripts.add("cond_500", sets_can_use(hero, 1));
        let creature = if with_creature { hero } else { OBJECT_INVALID };
        assert_eq!(answer(&mut g, &sheets(), staff, creature), text, "{case}");
    }
}

/// If no itemprps table is there when the interface asks GetItemRequirements, then the item shall list no restriction,
/// the slot test still answered. [`GuiFSCommand::GetItemRequirements` 0x00715440 at 0x007158E2, 0x00715BB7]
/// Lodged here, the interface's at its rollout.
#[test]
fn without_the_itemprps_table_no_restriction_is_listed() {
    let mut d = sheets();
    d.rows.remove(&itemprps::ID);
    d.ints.insert((bitm_base::ID, "EquippableSlots", PLAIN_BASE), ARMOUR);
    let mut g = usable_game();
    let staff = g.item_of(PLAIN_BASE);
    g.data(staff).props.properties = vec![RESTRICTION_PROPERTY, 501];
    assert_eq!(answer(&mut g, &d, staff, OBJECT_INVALID), "");
    let dog = g.w.hero();
    g.w.get_mut(dog).unwrap().tag = "dog".into();
    assert_eq!(answer(&mut g, &d, staff, dog), CANNOT_EQUIP_ON_CREATURE);
}

const IGNORES_ROWS: [(&str, f32, i32, &str); 3] = [
    ("the shipped id", IGNORES as f32, IGNORES, ""),
    ("another id, held", 7.0, 7, ""),
    ("another id, the shipped one", 7.0, IGNORES, BOTH_MET),
];

/// When the interface asks GetItemRequirements for an item that holds the ignoring property, the item shall immediately
/// answer no requirement line. [`GuiFSCommand::GetItemRequirements` 0x00715440 at 0x007155E7;
/// `CCItem::IgnoresRequirements` 0x00755E50]
/// Lodged here, the interface's at its rollout.
#[test]
fn an_item_with_the_ignoring_property_lists_no_requirement() {
    for (case, cell, held, text) in IGNORES_ROWS {
        let mut d = sheets();
        set_ignore_global(&mut d, cell);
        let mut g = usable_game();
        let item = g.item_of(DEMANDING_BASE);
        g.data(item).props.properties = vec![held];
        assert_eq!(answer(&mut g, &d, item, OBJECT_INVALID), text, "{case}");
    }
}

/// When the interface asks GetItemRequirements for an item that ignores requirements, the item shall immediately still
/// list its restrictions and the slot test. [`GuiFSCommand::GetItemRequirements` 0x00715440 at 0x007155E7, 0x00715949,
/// 0x00715BB7]
/// Lodged here, the interface's at its rollout.
#[test]
fn an_item_that_ignores_requirements_still_lists_its_restrictions_and_its_slot_test() {
    let mut d = sheets();
    d.ints
        .insert((bitm_base::ID, "EquippableSlots", DEMANDING_BASE), ARMOUR);
    let mut g = usable_game();
    let sword = g.item_of(DEMANDING_BASE);
    g.data(sword).props.properties = vec![IGNORES, RESTRICTION_PROPERTY];
    assert_eq!(answer(&mut g, &d, sword, OBJECT_INVALID), "1;Mages only;");
    let dog = g.w.hero();
    g.w.get_mut(dog).unwrap().tag = "dog".into();
    g.scripts.add("cond_500", sets_can_use(dog, 1));
    assert_eq!(
        answer(&mut g, &d, sword, dog),
        format!("1;Mages only;{CANNOT_EQUIP_ON_CREATURE}")
    );
}

/// An item's base and EquippableSlots, the creature's tag (none for no creature), and the lines.
struct Slots {
    case: &'static str,
    base: i32,
    slots: i32,
    tag: Option<&'static str>,
    text: &'static str,
}

const fn slots(case: &'static str, base: i32, slots: i32, tag: Option<&'static str>, text: &'static str) -> Slots {
    Slots {
        case,
        base,
        slots,
        tag,
        text,
    }
}

const ARMOUR: i32 = 0x10;
const WITH_CANNOT: &str = "1;Requires: 12 Strength;1;Requires: 10 ?(Dex);0;CANNOT_EQUIP_ON_CREATURE;";

const SLOTS: [Slots; 4] = [
    slots("no armour slot", DEMANDING_BASE, ARMOUR, Some("dog"), WITH_CANNOT),
    slots("an armour slot", DEMANDING_BASE, ARMOUR, Some("hero"), BOTH_MET),
    slots("no slot asked", PLAIN_BASE, 0, Some("dog"), ""),
    slots("no creature", PLAIN_BASE, ARMOUR, None, ""),
];

/// When the interface asks GetItemRequirements for an item and a creature with none of the item's equippable slots, the
/// item shall immediately end its answer with "0;CANNOT_EQUIP_ON_CREATURE;". [`GuiFSCommand::GetItemRequirements`
/// 0x00715440 at 0x00715BB7..0x00715BE2, 0x00715BD6]
/// Lodged here, the interface's at its rollout.
#[test]
fn an_item_no_slot_of_the_creature_takes_ends_with_cannot_equip() {
    for Slots {
        case,
        base,
        slots,
        tag,
        text,
    } in SLOTS
    {
        let mut d = sheets();
        d.ints.insert((bitm_base::ID, "EquippableSlots", base), slots);
        let mut g = usable_game();
        let item = g.item_of(base);
        let creature = tag.map_or(OBJECT_INVALID, |tag| {
            let who = g.w.hero();
            g.w.get_mut(who).unwrap().tag = tag.into();
            set_total(&mut g, who, STRENGTH, 20.0);
            set_total(&mut g, who, DEXTERITY, 20.0);
            who
        });
        assert_eq!(answer(&mut g, &d, item, creature), text, "{case}");
    }
}

/// When the interface asks GetItemRequirements for no item, the item shall immediately answer the empty string.
/// [`GuiFSCommand::GetItemRequirements` 0x00715440 at 0x007155D8; `GetItemById` 0x005D5870]
/// Lodged here, the interface's at its rollout.
#[test]
fn no_item_is_the_empty_answer() {
    let d = sheets();
    let mut g = usable_game();
    let hero = g.w.hero();
    assert_eq!(answer(&mut g, &d, OBJECT_INVALID, hero), "");
    assert_eq!(answer(&mut g, &d, OBJECT_INVALID, OBJECT_INVALID), "");
}
