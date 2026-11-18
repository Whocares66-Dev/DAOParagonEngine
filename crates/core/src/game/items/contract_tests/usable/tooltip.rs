//! What the interface's tooltip asks of an item: `GuiFSCommand::GetItemRequirements`, the lines of its requirements, its restrictions
//! and the slot test, as the movie reads them. Lodged here, the interface's at its rollout.

use super::*;
use crate::game::abilities::held::AbilityType;
use crate::game::items::ITEM_PROPERTIES;
use crate::game::items::can_use::{CANNOT_EQUIP_ON_CREATURE, RequirementsCreature, get_item_requirements};
use crate::gui::views::{ItemView, Member};

/// The item the movie names.
fn item(base_item: i32, properties: &[i32], slots: i32) -> ItemView {
    ItemView {
        base_item,
        properties: properties.to_vec(),
        slots,
        ..Default::default()
    }
}

/// A party member of the tag, with these totals of properties.
fn member(tag: &str, totals: &[(i32, f32)]) -> Member {
    Member {
        tag: tag.into(),
        attributes: totals.iter().map(|&(p, t)| (p, (-1.0, t))).collect(),
        ..Default::default()
    }
}

/// `GetItemRequirements` for `item`, asked for `creature` (the member and whether it is of the pool) or for none. A
/// restriction's script answers yes for [`RESTRICTION_PROPERTY`] alone.
fn answer(d: &Sheets, item: &ItemView, creature: Option<(&Member, bool)>) -> String {
    let condition = |p: i32| p == RESTRICTION_PROPERTY;
    let creature = creature.map(|(member, in_pool)| RequirementsCreature {
        member,
        in_pool,
        condition: &condition,
    });
    get_item_requirements(d, Some(item), creature)
}

/// Both lines of [`DEMANDING_BASE`], each met.
const BOTH_MET: &str = "1;Requires: 12 Strength;1;Requires: 10 ?(Dex);";

/// A base item and the lines for no creature.
struct Plain {
    case: &'static str,
    base: i32,
    text: &'static str,
}

const fn plain(case: &'static str, base: i32, text: &'static str) -> Plain {
    Plain { case, base, text }
}

const PLAINS: [Plain; 2] = [
    plain("two requirements", DEMANDING_BASE, BOTH_MET),
    plain("none", PLAIN_BASE, ""),
];

/// When the interface asks GetItemRequirements for an item and no creature, the item shall immediately answer one line
/// "1;Requires: <value> <name>;" for each requirement. [`GuiFSCommand:: GetItemRequirements` 0x00715440 at
/// 0x0071562E..0x0071584F, 0x00715652, 0x007156A7]
/// Lodged here, the interface's at its rollout.
#[test]
fn each_requirement_is_a_line_with_its_value_and_its_property() {
    for Plain { case, base, text } in PLAINS {
        assert_eq!(answer(&sheets(), &item(base, &[], 0), None), text, "{case}");
    }
}

/// If no properties table is there when the interface asks GetItemRequirements, then the item shall end each
/// requirement's line at its value. [`GuiFSCommand::GetItemRequirements` 0x00715440 at 0x007156A7]
/// Lodged here, the interface's at its rollout.
#[test]
fn without_the_properties_table_a_line_ends_at_its_value() {
    let mut d = sheets();
    d.rows.remove(&crate::game::items::can_use::PROPERTIES);
    assert_eq!(
        answer(&d, &item(DEMANDING_BASE, &[], 0), None),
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
        let mut who = member("hero", &[(STRENGTH, strength), (DEXTERITY, dexterity), (MAGIC, magic)]);
        if combat_magic {
            who.abilities.give(AbilityType::Talent, COMBAT_MAGIC);
        }
        let got = answer(&sheets(), &item(DEMANDING_BASE, &[], 0), Some((&who, in_pool)));
        assert_eq!(got, text, "{case}");
    }
}

/// An item's properties, whether a creature is asked about, and the lines.
struct Restrictions {
    case: &'static str,
    with_creature: bool,
    text: &'static str,
}

const fn restrictions(case: &'static str, with_creature: bool, text: &'static str) -> Restrictions {
    Restrictions {
        case,
        with_creature,
        text,
    }
}

const WITH_CREATURE: bool = true;
const WITHOUT_CREATURE: bool = false;

const RESTRICTIONS: [Restrictions; 2] = [
    restrictions("no creature", WITHOUT_CREATURE, "1;?(Lbl);1;Mages only;"),
    restrictions("a creature", WITH_CREATURE, "0;?(Lbl);1;Mages only;"),
];

/// When the interface asks GetItemRequirements for an item, the item shall immediately answer a line "<ok>;<name>;" for
/// each restriction, ok by its script for a creature. [`GuiFSCommand:: GetItemRequirements` 0x00715440 at
/// 0x00715949..0x00715B33, 0x00715AB5]
/// Lodged here, the interface's at its rollout.
#[test]
fn each_restriction_is_a_line_with_its_scripts_answer() {
    for Restrictions {
        case,
        with_creature,
        text,
    } in RESTRICTIONS
    {
        let staff = item(PLAIN_BASE, &[NOT_A_RESTRICTION, 501, RESTRICTION_PROPERTY], 0);
        let hero = member("hero", &[]);
        let creature = with_creature.then_some((&hero, POOL));
        assert_eq!(answer(&sheets(), &staff, creature), text, "{case}");
    }
}

/// If no itemprps table is there when the interface asks GetItemRequirements, then the item shall list no restriction,
/// the slot test still answered. [`GuiFSCommand::GetItemRequirements` 0x00715440 at 0x007158E2, 0x00715BB7]
/// Lodged here, the interface's at its rollout.
#[test]
fn without_the_itemprps_table_no_restriction_is_listed() {
    let mut d = sheets();
    d.rows.remove(&ITEM_PROPERTIES);
    let staff = item(PLAIN_BASE, &[RESTRICTION_PROPERTY, 501], 0x10);
    assert_eq!(answer(&d, &staff, None), "");
    let dog = member("dog", &[]);
    assert_eq!(answer(&d, &staff, Some((&dog, POOL))), CANNOT_EQUIP_ON_CREATURE);
}

/// The id globals.gda gives the ignoring property, the property an item holds, and the lines for no creature.
struct Ignores {
    case: &'static str,
    cell: f32,
    held: i32,
    text: &'static str,
}

const fn ignores(case: &'static str, cell: f32, held: i32, text: &'static str) -> Ignores {
    Ignores { case, cell, held, text }
}

const IGNORES_ROWS: [Ignores; 3] = [
    ignores("the shipped id", IGNORES as f32, IGNORES, ""),
    ignores("another id, held", 7.0, 7, ""),
    ignores("another id, the shipped one", 7.0, IGNORES, BOTH_MET),
];

/// When the interface asks GetItemRequirements for an item that holds the ignoring property, the item shall immediately
/// answer no requirement line. [`GuiFSCommand::GetItemRequirements` 0x00715440 at 0x007155E7;
/// `CCItem::IgnoresRequirements` 0x00755E50]
/// Lodged here, the interface's at its rollout.
#[test]
fn an_item_with_the_ignoring_property_lists_no_requirement() {
    for Ignores { case, cell, held, text } in IGNORES_ROWS {
        let mut d = sheets();
        set_ignore_global(&mut d, cell);
        assert_eq!(answer(&d, &item(DEMANDING_BASE, &[held], 0), None), text, "{case}");
    }
}

/// When the interface asks GetItemRequirements for an item that ignores requirements, the item shall immediately still
/// list its restrictions and the slot test. [`GuiFSCommand::GetItemRequirements` 0x00715440 at 0x007155E7, 0x00715949,
/// 0x00715BB7]
/// Lodged here, the interface's at its rollout.
#[test]
fn an_item_that_ignores_requirements_still_lists_its_restrictions_and_its_slot_test() {
    let sword = item(DEMANDING_BASE, &[IGNORES, RESTRICTION_PROPERTY], 0x10);
    assert_eq!(answer(&sheets(), &sword, None), "1;Mages only;");
    let dog = member("dog", &[]);
    assert_eq!(
        answer(&sheets(), &sword, Some((&dog, POOL))),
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
        // Strength and dexterity enough for the base item's requirements.
        let who = member(tag.unwrap_or(""), &[(STRENGTH, 20.0), (DEXTERITY, 20.0)]);
        let creature = tag.map(|_| (&who, POOL));
        assert_eq!(answer(&sheets(), &item(base, &[], slots), creature), text, "{case}");
    }
}

/// When the interface asks GetItemRequirements for no item, the item shall immediately answer the empty string.
/// [`GuiFSCommand::GetItemRequirements` 0x00715440 at 0x007155D8; `GetItemById` 0x005D5870]
/// Lodged here, the interface's at its rollout.
#[test]
fn no_item_is_the_empty_answer() {
    let d = sheets();
    let hero = member("hero", &[]);
    let condition = |_: i32| false;
    let creature = RequirementsCreature {
        member: &hero,
        in_pool: POOL,
        condition: &condition,
    };
    assert_eq!(get_item_requirements(&d, None, Some(creature)), "");
    assert_eq!(get_item_requirements(&d, None, None), "");
}
