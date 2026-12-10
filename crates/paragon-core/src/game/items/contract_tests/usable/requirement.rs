//! An item's requirements as the can-use rule asks them of a creature: the property and value of each, the material's
//! mod, strength read as magic, the global that ignores them, and who is bound by them.

use super::*;
use crate::game::abilities::held::AbilityType;
use crate::game::items::can_use::ignores_requirements;

/// Who is asked: a creature of the party's pool (the hero) or one outside the party.
#[derive(Clone, Copy)]
enum Who {
    Pool,
    Outside,
}

const TOTALS: [(&str, Who, f32, f32, bool); 5] = [
    ("short of strength", Who::Pool, 12.0, 10.0, REFUSED),
    ("short of dexterity", Who::Pool, 12.9, 9.0, REFUSED),
    ("the totals asked", Who::Pool, 12.9, 10.0, USABLE),
    ("nothing at all", Who::Pool, 0.0, 0.0, USABLE),
    ("outside the pool", Who::Outside, 5.0, 5.0, USABLE),
];

/// When CanUseItem is asked of a party-pool member whose total of a required property is below the requirement, the
/// creature shall immediately refuse the item. [`CCCreature::MeetsItemRequirement` 0x006ACEB0; `ForScript_CanUseItem`
/// 0x006AE8B0 at 0x006AE974..0x006AE97B]
#[test]
fn a_pool_member_cannot_use_an_item_whose_requirement_it_does_not_meet() {
    for (case, who, strength, dexterity, usable) in TOTALS {
        let mut g = usable_game();
        let creature = match who {
            Who::Pool => g.w.hero(),
            Who::Outside => g.stranger(),
        };
        let item = g.loose("sword");
        set_total(&mut g, creature, STRENGTH, strength);
        set_total(&mut g, creature, DEXTERITY, dexterity);
        assert_eq!(can_use(&mut g, &sheets(), creature, item), usable, "{case}");
    }
}

/// A material of the rule 3 in [`sheets`].
const RULED: i32 = 7;
/// A material no rule is given for.
const UNRULED: i32 = 5;

const MADE: [(&str, i32, f32, f32, bool); 4] = [
    ("raises strength", RULED, 14.0, 12.0, REFUSED),
    ("raises dexterity", RULED, 15.0, 11.0, REFUSED),
    ("raises both", RULED, 15.0, 12.0, USABLE),
    ("no rule", UNRULED, 12.9, 10.0, USABLE),
];

/// When CanUseItem is asked of a pool member, the creature shall immediately require each requirement's value raised by
/// its material's ReqProp1Mod. [`CCItem::GetRequirement` 0x00755270 at 0x00755333, 0x00755339]
#[test]
fn a_materials_first_mod_raises_either_requirement() {
    for (case, material, strength, dexterity, usable) in MADE {
        let mut g = usable_game();
        let hero = g.w.hero();
        let item = g.loose("sword");
        g.data(item).material = material;
        set_total(&mut g, hero, STRENGTH, strength);
        set_total(&mut g, hero, DEXTERITY, dexterity);
        assert_eq!(can_use(&mut g, &sheets(), hero, item), usable, "{case}");
    }
}

/// Whether the creature has Combat Magic.
const COMBAT_MAGIC_HELD: bool = true;
const NO_COMBAT_MAGIC: bool = false;

/// A creature's Combat Magic and totals of strength, magic and dexterity, and the answer for [`DEMANDING_BASE`].
struct Reads {
    case: &'static str,
    combat_magic: bool,
    strength: f32,
    magic: f32,
    dexterity: f32,
    usable: bool,
}

const fn reads(
    case: &'static str,
    combat_magic: bool,
    strength: f32,
    magic: f32,
    dexterity: f32,
    usable: bool,
) -> Reads {
    Reads {
        case,
        combat_magic,
        strength,
        magic,
        dexterity,
        usable,
    }
}

const READS: [Reads; 5] = [
    reads("more magic", COMBAT_MAGIC_HELD, 5.0, 20.0, 10.0, USABLE),
    reads("no Combat Magic", NO_COMBAT_MAGIC, 5.0, 20.0, 10.0, REFUSED),
    reads("equal magic", COMBAT_MAGIC_HELD, 5.0, 5.0, 10.0, REFUSED),
    reads("less magic", COMBAT_MAGIC_HELD, 5.0, 3.0, 10.0, REFUSED),
    reads("dexterity stays", COMBAT_MAGIC_HELD, 5.0, 20.0, 5.0, REFUSED),
];

/// When CanUseItem is asked of a pool member with Combat Magic and more magic than strength, the creature shall
/// immediately meet a strength requirement with its magic. [`CCItem::GetRequirement` 0x00755270 at 0x00755349,
/// 0x00755368, 0x00755411]
#[test]
fn combat_magic_reads_a_strength_requirement_as_magic() {
    for Reads {
        case,
        combat_magic,
        strength,
        magic,
        dexterity,
        usable,
    } in READS
    {
        let mut g = usable_game();
        let hero = g.w.hero();
        let item = g.loose("sword");
        if combat_magic {
            g.w.abilities_mut(hero).unwrap().give(AbilityType::Talent, COMBAT_MAGIC);
        }
        set_total(&mut g, hero, STRENGTH, strength);
        set_total(&mut g, hero, MAGIC, magic);
        set_total(&mut g, hero, DEXTERITY, dexterity);
        assert_eq!(can_use(&mut g, &sheets(), hero, item), usable, "{case}");
    }
}

/// What else the item or its creature is asked about when the requirements are skipped.
#[derive(Clone, Copy)]
enum Setup {
    Plain,
    Refuses,
    NoSlot,
}

/// A property that is nobody's ignoring property.
const OTHER_PROPERTY: i32 = 9999;

const IGNORINGS: [(&str, &[i32], Setup, bool); 5] = [
    ("holds it", &[IGNORES], Setup::Plain, USABLE),
    ("does not hold it", &[], Setup::Plain, REFUSED),
    ("another property", &[OTHER_PROPERTY], Setup::Plain, REFUSED),
    ("restriction", &[IGNORES, RESTRICTION_PROPERTY], Setup::Refuses, REFUSED),
    ("slot", &[IGNORES], Setup::NoSlot, REFUSED),
];

/// When CanUseItem is asked of a pool member for an item holding the ignoring property, the creature shall immediately
/// not ask the item's requirements. [`CCCreature::ForScript_CanUseItem` 0x006AE8B0 at 0x006AE95C, 0x006AEA16,
/// 0x006AEB82; `CCItem::IgnoresRequirements` 0x00755E50]
#[test]
fn an_item_holding_the_ignoring_property_is_not_asked_its_requirements() {
    for (case, held, setup, usable) in IGNORINGS {
        let mut g = usable_game();
        let hero = g.w.hero();
        let item = g.loose("sword");
        set_total(&mut g, hero, STRENGTH, 11.0);
        g.data(item).props.properties = held.to_vec();
        let mut sheets = sheets();
        match setup {
            Setup::Plain => {}
            Setup::Refuses => g.scripts.add("cond_500", sets_can_use(hero, 0)),
            Setup::NoSlot => {
                let key = (crate::game::items::BITM_BASE, "EquippableSlots", DEMANDING_BASE);
                sheets.ints.insert(key, 0x200);
            }
        }
        assert_eq!(can_use(&mut g, &sheets, hero, item), usable, "{case}");
    }
}

/// CanUseItem follows the installed globals row 18 when an add-in changes the ignoring property.
#[test]
fn can_use_item_follows_the_installed_ignoring_property() {
    const CUSTOM_PROPERTY: i32 = 21_345;
    let mut g = usable_game();
    let hero = g.w.hero();
    let item = g.loose("sword");
    set_total(&mut g, hero, STRENGTH, 11.0);
    let mut sheets = sheets();
    set_ignore_global(&mut sheets, CUSTOM_PROPERTY as f32 + 0.75);

    g.data(item).props.properties = vec![IGNORES];
    assert_eq!(can_use(&mut g, &sheets, hero, item), REFUSED);
    g.data(item).props.properties = vec![CUSTOM_PROPERTY];
    assert_eq!(can_use(&mut g, &sheets, hero, item), USABLE);
}

const GLOBALS: [(&str, Option<f32>, i32, bool); 9] = [
    ("the shipped id", Some(10_000.0), 10_000, true),
    ("another id", Some(7.0), 7, true),
    ("the shipped id, another table", Some(7.0), 10_000, false),
    ("the cell truncated", Some(10_000.7), 10_000, true),
    ("not rounded up", Some(10_000.7), 10_001, false),
    ("truncated toward 0", Some(-2.7), -2, true),
    ("not toward minus", Some(-2.7), -3, false),
    ("no cell, id 0", None, 0, true),
    ("no cell, not 10000", None, 10_000, false),
];

/// When an item is asked whether it ignores requirements, the item shall immediately answer true exactly when its
/// properties hold the id globals row 18's Value gives, truncated, 0 with no cell. [`CCItem::IgnoresRequirements`
/// 0x00755E50 at 0x00755E5B, 0x00755E60, 0x00755E6C, 0x00755E95]
#[test]
fn an_item_ignores_requirements_by_the_id_the_global_table_names() {
    for (case, cell, property, ignores) in GLOBALS {
        let mut d = Sheets::default();
        if let Some(value) = cell {
            set_ignore_global(&mut d, value);
        }
        assert_eq!(ignores_requirements(&d, &[OTHER_PROPERTY, property]), ignores, "{case}");
    }
}
