//! An item's requirements as the can-use rule asks them of a creature: the property and value of each, the material's mod,
//! strength read as magic, the global that ignores them, and who is bound by them.

use super::*;
use crate::game::abilities::held::AbilityType;
use crate::game::items::can_use::ignores_requirements;

/// Who is asked: a creature of the party's pool (the hero) or one outside the party.
#[derive(Clone, Copy)]
enum Who {
    Pool,
    Outside,
}

/// A creature's totals of strength and dexterity, and the answer for [`DEMANDING_BASE`] (12.9 strength, 10 dexterity).
struct Totals {
    case: &'static str,
    who: Who,
    strength: f32,
    dexterity: f32,
    usable: bool,
}

const fn totals(case: &'static str, who: Who, strength: f32, dexterity: f32, usable: bool) -> Totals {
    Totals {
        case,
        who,
        strength,
        dexterity,
        usable,
    }
}

const TOTALS: [Totals; 5] = [
    totals("short of strength", Who::Pool, 12.0, 10.0, REFUSED),
    totals("short of dexterity", Who::Pool, 12.9, 9.0, REFUSED),
    totals("the totals asked", Who::Pool, 12.9, 10.0, USABLE),
    totals("nothing at all", Who::Pool, 0.0, 0.0, USABLE),
    totals("outside the pool", Who::Outside, 5.0, 5.0, USABLE),
];

/// When CanUseItem is asked of a party-pool member whose total of a required property is below the requirement, the
/// creature shall immediately refuse the item. [`CCCreature::MeetsItemRequirement` 0x006ACEB0; `ForScript_CanUseItem`
/// 0x006AE8B0 at 0x006AE974..0x006AE97B]
#[test]
fn a_pool_member_cannot_use_an_item_whose_requirement_it_does_not_meet() {
    for Totals {
        case,
        who,
        strength,
        dexterity,
        usable,
    } in TOTALS
    {
        let mut g = usable_game();
        let creature = match who {
            Who::Pool => g.w.hero(),
            Who::Outside => g.stranger(),
        };
        let item = g.loose("sword");
        set_total(&mut g, creature, STRENGTH, strength);
        set_total(&mut g, creature, DEXTERITY, dexterity);
        assert_eq!(
            can_use(&mut g, &sheets(), &mut Conditions::default(), creature, item),
            usable,
            "{case}"
        );
    }
}

/// An item's material and a pool member's totals, for the material rule whose first mod adds 2 to either requirement.
struct Made {
    case: &'static str,
    material: i32,
    strength: f32,
    dexterity: f32,
    usable: bool,
}

const fn made(case: &'static str, material: i32, strength: f32, dexterity: f32, usable: bool) -> Made {
    Made {
        case,
        material,
        strength,
        dexterity,
        usable,
    }
}

/// A material of the rule 3 in [`sheets`].
const RULED: i32 = 7;
/// A material no rule is given for.
const UNRULED: i32 = 5;

const MADE: [Made; 4] = [
    made("raises strength", RULED, 14.0, 12.0, REFUSED),
    made("raises dexterity", RULED, 15.0, 11.0, REFUSED),
    made("raises both", RULED, 15.0, 12.0, USABLE),
    made("no rule", UNRULED, 12.9, 10.0, USABLE),
];

/// When CanUseItem is asked of a pool member, the creature shall immediately require each requirement's value raised by
/// its material's ReqProp1Mod. [`CCItem::GetRequirement` 0x00755270 at 0x00755333, 0x00755339]
#[test]
fn a_materials_first_mod_raises_either_requirement() {
    for Made {
        case,
        material,
        strength,
        dexterity,
        usable,
    } in MADE
    {
        let mut g = usable_game();
        let hero = g.w.hero();
        let item = g.loose("sword");
        g.data(item).material = material;
        set_total(&mut g, hero, STRENGTH, strength);
        set_total(&mut g, hero, DEXTERITY, dexterity);
        assert_eq!(
            can_use(&mut g, &sheets(), &mut Conditions::default(), hero, item),
            usable,
            "{case}"
        );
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
            g.w.get_mut(hero)
                .unwrap()
                .abilities
                .give(AbilityType::Talent, COMBAT_MAGIC);
        }
        set_total(&mut g, hero, STRENGTH, strength);
        set_total(&mut g, hero, MAGIC, magic);
        set_total(&mut g, hero, DEXTERITY, dexterity);
        assert_eq!(
            can_use(&mut g, &sheets(), &mut Conditions::default(), hero, item),
            usable,
            "{case}"
        );
    }
}

/// What else the item or its creature is asked about when the requirements are skipped.
#[derive(Clone, Copy)]
enum Setup {
    Plain,
    Refuses,
    NoSlot,
}

/// The properties an item holds, what else is asked, and the answer for a pool member short of strength.
struct Ignoring {
    case: &'static str,
    held: &'static [i32],
    setup: Setup,
    usable: bool,
}

const fn ignoring(case: &'static str, held: &'static [i32], setup: Setup, usable: bool) -> Ignoring {
    Ignoring {
        case,
        held,
        setup,
        usable,
    }
}

/// A property that is nobody's ignoring property.
const OTHER_PROPERTY: i32 = 9999;

const IGNORINGS: [Ignoring; 5] = [
    ignoring("holds it", &[IGNORES], Setup::Plain, USABLE),
    ignoring("does not hold it", &[], Setup::Plain, REFUSED),
    ignoring("another property", &[OTHER_PROPERTY], Setup::Plain, REFUSED),
    ignoring("restriction", &[IGNORES, RESTRICTION_PROPERTY], Setup::Refuses, REFUSED),
    ignoring("slot", &[IGNORES], Setup::NoSlot, REFUSED),
];

/// When CanUseItem is asked of a pool member for an item holding the ignoring property, the creature shall immediately
/// not ask the item's requirements. [`CCCreature::ForScript_CanUseItem` 0x006AE8B0 at 0x006AE95C, 0x006AEA16, 0x006AEB82;
/// `CCItem::IgnoresRequirements` 0x00755E50]
#[test]
fn an_item_holding_the_ignoring_property_is_not_asked_its_requirements() {
    for Ignoring {
        case,
        held,
        setup,
        usable,
    } in IGNORINGS
    {
        let mut g = usable_game();
        let hero = g.w.hero();
        let item = g.loose("sword");
        set_total(&mut g, hero, STRENGTH, 11.0);
        g.data(item).props.properties = held.to_vec();
        let mut sheets = sheets();
        let mut conditions = Conditions::default();
        match setup {
            Setup::Plain => {}
            Setup::Refuses => conditions = conditions.with("cond_500", sets_can_use(hero, 0)),
            Setup::NoSlot => {
                let key = (crate::game::items::BITM_BASE, "EquippableSlots", DEMANDING_BASE);
                sheets.ints.insert(key, 0x200);
            }
        }
        assert_eq!(can_use(&mut g, &sheets, &mut conditions, hero, item), usable, "{case}");
    }
}

/// The cell globals.gda holds for the ignoring property (none for no cell), a property an item holds, and whether it ignores.
struct Global {
    case: &'static str,
    cell: Option<f32>,
    property: i32,
    ignores: bool,
}

const fn global(case: &'static str, cell: Option<f32>, property: i32, ignores: bool) -> Global {
    Global {
        case,
        cell,
        property,
        ignores,
    }
}

const GLOBALS: [Global; 9] = [
    global("the shipped id", Some(10_000.0), 10_000, true),
    global("another id", Some(7.0), 7, true),
    global("the shipped id, another table", Some(7.0), 10_000, false),
    global("the cell truncated", Some(10_000.7), 10_000, true),
    global("not rounded up", Some(10_000.7), 10_001, false),
    global("truncated toward 0", Some(-2.7), -2, true),
    global("not toward minus", Some(-2.7), -3, false),
    global("no cell, id 0", None, 0, true),
    global("no cell, not 10000", None, 10_000, false),
];

/// When an item is asked whether it ignores requirements, the item shall immediately answer true exactly when its
/// properties hold the id globals row 18's Value gives, truncated, 0 with no cell. [`CCItem::IgnoresRequirements`
/// 0x00755E50 at 0x00755E5B, 0x00755E60, 0x00755E6C, 0x00755E95]
#[test]
fn an_item_ignores_requirements_by_the_id_the_global_table_names() {
    for Global {
        case,
        cell,
        property,
        ignores,
    } in GLOBALS
    {
        let mut d = Sheets::default();
        if let Some(value) = cell {
            set_ignore_global(&mut d, value);
        }
        assert_eq!(
            ignores_requirements(Some(&d), &[OTHER_PROPERTY, property]),
            ignores,
            "{case}"
        );
    }
}
