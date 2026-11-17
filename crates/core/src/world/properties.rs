//! A creature's properties as the engine keeps them (DAOLib dev/PROPERTIES.md, read in the exe
//! by lib-agent-2): one per row of properties.gda (table 98), an ATTRIBUTE, a DEPLETABLE or a
//! SIMPLE one, each with a base and a modifier and, a depletable, a current. Its total is
//! worked out on every read: the base, the modifier (not a simple one's) and the engine's own
//! share by the row's EngineLink (attack, defense, spellpower, health's and mana's maximum and
//! the resistances follow the attributes), clamped to the row's Min and Max. Nothing derived is
//! stored. A property never set holds its default, max(Min, 0) within Max, as the template load
//! resets every one; the scripts' spawn (sys_autoscale_h) sets the rest. Health and mana or
//! stamina regenerate natively, each 3 s out of combat and 2 s in it.
//!
//! The exe's property classes, by the address of what this module does in their place (GOG):
//! - CreatureProperties::GetProperty 0x00642E20, GetTotal 0x006435C0, GetBase 0x006436B0, GetCurrent 0x006437A0, GetModifier
//!   0x00643890, SetBase 0x0066C870, SetCurrent 0x0066C960, SetModifier 0x0071A620, AddCurrent 0x0071A710, AddModifier
//!   0x0071A800: `get`, `set`, `update` and `party_get` (an id routed to the own, heroic or party-wide set).
//! - CreatureProperties::ResetToDefaultsFromTemplate 0x00795E20 and CloneDefaultProperties 0x00796170: `default`, every
//!   property resetting to it when a template loads.
//! - CreatureProperties::LoadDefinitions 0x007964F0 (a property per row of properties.gda, its Min and Max by `SetLimitsFromRow`,
//!   the regeneration properties from the NonCombatEffect and CombatEffect columns): `load_definitions`, through
//!   `Functions::property_rows`.
//! - CreaturePropertyAttribute::WriteToSave 0x0079CA00 and ReadFromSave 0x0079D200 (the modifier +0x54, field 16301 0x3FAD,
//!   after the simple property's base, 16300 0x3FAC): `saved_base`, `saved_modifier`, `restore_property`, the reader being
//!   DAOLib's.
//! - CreatureProperties::Load 0x00795E30, WriteToSave 0x00797000, WriteToSaveList 0x00796CD0 and the properties' ReadFromSave
//!   0x0079D1E0-0x0079D230, WriteToSave 0x0079C9E0-0x0079CA80: `restore_property`, `restore_regeneration`; the write's
//!   choice of properties, `write_to_save_list`, by their IsModified 0x0079C3F0-0x0079C510 (`is_modified`).
//! - CreaturePropertySimple::GetBase 0x00795A10, SetBase 0x0079C6B0, GetTotal 0x0079C6D0; CreaturePropertyAttribute::
//!   GetModifier 0x00795A20, AddModifier 0x00795A30, SetModifier 0x00795A40, GetTotal 0x0079C760; CreatureProperty::GetCurrent
//!   0x00795940, SetLimits 0x0079C370, SetLimitsFromRow 0x0079C390 (the row's Max and Min): `get`, `Row`, `row`.
//! - CreaturePropertyDepletable::SetBase 0x0079C860, SetModifier 0x0079C890, AddModifier 0x0079C8B0, SetCurrent 0x0079C8D0,
//!   AddCurrent 0x0079C4A0 (current + value through SetCurrent), SetRegenerationParameter 0x0079C4D0 (kinds 0 and 1 the
//!   regeneration ids, kind 2 the "don't regenerate" flag): `set`, `update`, `clamp_current`, `regenerate`.
//! - CCCreatureStats::RegenerateAll 0x00795BA0 (each property's step, slot 13): `regenerate`; SetBase 0x0071B230, SetCurrent
//!   0x0071B320, SetModifier 0x0071B280 (the property's set, then NotifyPropertyChanged 0x00719A00 for health and mana).

use std::collections::HashMap;
use std::sync::Arc;

use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::Object;
use crate::world::state::object::ObjectType;

/// script.ldf's `PROPERTY_VALUE_*`.
pub(crate) const TOTAL: i32 = 1;
pub(crate) const BASE: i32 = 2;
pub(crate) const CURRENT: i32 = 3;
pub(crate) const MODIFIER: i32 = 4;
/// A depletable's own regeneration properties, out of combat and in it, which a save restores (SavegameStatRegen 16304,
/// +0x64; SavegameStatComRegen 16303, +0x6C; DAOLib dev/PROPERTIES.md): kept beside the value kinds, the id as a float.
/// Without one the row's NonCombatEffect and CombatEffect stand, as a new property takes them.
const REGEN: i32 = 5;
const REGEN_COMBAT: i32 = 6;

/// properties.gda's number among the m2da tables.
const TABLE: i32 = 98;
/// [`TABLE`] for the crate's test fixtures that answer properties.gda's columns.
#[cfg(test)]
pub(crate) const PROPERTIES_TABLE: i32 = TABLE;

/// HeroicStats (table 269), whose rows are the creature's own statistics, ids 1000 and up, and HeroicPartyStats (table 270), the
/// party-wide ones, ids 2000 and up (`CreatureProperties::LoadHeroicDefinitions` 0x007966D0, 0x00796817-0x00796844).
const TABLE_HEROIC: i32 = 269;
const TABLE_HEROIC_PARTY: i32 = 270;
const HEROIC_FIRST: i32 = 1000;
/// An id of this or more goes to the one party-wide set, at index id - 2000 (`s_partyProperties` 0x00C3896C, in GetTotal,
/// GetBase, GetCurrent, GetModifier and the setters: 0x00643746-0x0064377D).
pub(crate) const PARTY_FIRST: i32 = 2000;

/// What GetCurrent, GetTotal, GetBase and GetModifier answer for an id the set holds no property for: FLDZ at 0x00643881
/// (GetCurrent, reached from the misses 0x0064381E and 0x00643849).
const MISSING_PROPERTY: f32 = 0.0;

/// `CreatureProperty::GetCurrent` (0x00795940) for a simple, attribute or derived property: the float at 0x00AE2E00. Only a
/// depletable overrides it (0x0054F7B0, its stored current).
const NON_DEPLETABLE_CURRENT: f32 = -1.0;

/// The milliseconds between two regeneration steps, out of combat and in it (`UpdateRegeneration`,
/// 0x0071B0E0).
const REGENERATE_EVERY: f32 = 3000.0;
const REGENERATE_EVERY_IN_COMBAT: f32 = 2000.0;

/// A property's kind, properties.gda's Type: the exe's four classes (`CreatureProperty::Create` 0x00796230 compares the upper-cased
/// string with ATTRIBUTE, SIMPLE, DEPLETABLE and DERIVED; any other makes a simple one). No shipped row is DERIVED. Its total is
/// `CreaturePropertyDerived::GetTotal` (0x0079C970, `DerivedFunctionality::Evaluate` clamped); here a derived property is totalled
/// as an attribute is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Attribute,
    Depletable,
    Simple,
    Derived,
}

/// `GetCreaturePropertyType`'s answer for an attribute: what the class's slot 0 (0x0079B310) returns.
const PROPERTY_TYPE_ATTRIBUTE: i32 = 1;
/// `GetCreaturePropertyType`'s answer for a simple property: what the class's slot 0 (0x004CCAE0) returns.
const PROPERTY_TYPE_SIMPLE: i32 = 2;
/// `GetCreaturePropertyType`'s answer for a depletable property: what the class's slot 0 (0x004CE240) returns.
const PROPERTY_TYPE_DEPLETABLE: i32 = 3;
/// `GetCreaturePropertyType`'s answer for a derived property: what the class's slot 0 (0x00A11120) returns.
const PROPERTY_TYPE_DERIVED: i32 = 4;

/// The type ids `GetCreaturePropertyType` answers, a class's vtable slot 0 (DAOLib dev/script_commands/stats.md: attribute 1,
/// simple 2, depletable 3, derived 4).
pub(crate) fn kind_id(kind: Kind) -> i32 {
    match kind {
        Kind::Attribute => PROPERTY_TYPE_ATTRIBUTE,
        Kind::Simple => PROPERTY_TYPE_SIMPLE,
        Kind::Depletable => PROPERTY_TYPE_DEPLETABLE,
        Kind::Derived => PROPERTY_TYPE_DERIVED,
    }
}

/// A row of properties.gda.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Row {
    pub kind: Kind,
    pub min: f32,
    pub max: f32,
    /// Which of the engine's formulas adds to its total (0 none).
    pub link: i32,
    /// A depletable's regeneration properties, out of combat and in it (0 none).
    pub regen: i32,
    pub regen_combat: i32,
}

/// properties.gda's rows by property id.
pub(crate) type Rows = HashMap<i32, Row>;

/// A property's row; where the table is not at hand (tests, a host with no data), health and
/// mana/stamina as depletables from 1 and 0, the rest attributes with no limits and no formula.
pub(crate) fn row(rows: &Rows, property: i32) -> Row {
    rows.get(&property).copied().unwrap_or(Row {
        kind: if matches!(property, 7 | 8) {
            Kind::Depletable
        } else {
            Kind::Attribute
        },
        min: if property == 7 { 1.0 } else { f32::MIN },
        max: f32::MAX,
        link: 0,
        regen: 0,
        regen_combat: 0,
    })
}

/// What a property holds before anything sets it: max(Min, 0) within Max (0x00795C10).
fn default(r: &Row) -> f32 {
    r.min.max(0.0).min(r.max)
}

/// An attribute's total less 10, not below 0 (the engine's formulas' "max0").
fn above_ten(rows: &Rows, o: &Object, attribute: i32) -> f32 {
    (get(rows, o, attribute, TOTAL) - 10.0).max(0.0)
}

/// The attributes' baseline the resistances count from: the double 10.0 at 0x00AE7D48, loaded once and subtracted three
/// times by `Formula_ResistanceMind` (0x0079D0B4) and `Formula_ResistancePhysical` (0x0079D1A4).
const RESISTANCE_BASELINE: f64 = 10.0;

/// `DerivedFunctionality::Formula_ResistanceMind` (0x0079D000): the mental resistance's engine share, from the totals of
/// MAG (4), WIL (3) and CUN (5), each 0 where the creature holds no such property (the FLDZ at 0x0079D03A, 0x0079D072,
/// 0x0079D0AA, as `get` answers). The sum is the x87's, in the exe's order: (WIL - 10) + (MAG - 10), plus CUN, less 10
/// (0x0079D0B1-0x0079D0CA), rounded to a float once as it is stored (0x0079D0CC), then halved (0x0079D0D4) and stored
/// again (0x0079D0DA). Not floored.
fn formula_resistance_mind(rows: &Rows, o: &Object) -> f32 {
    let total = |id| f64::from(get(rows, o, id, TOTAL));
    let (magic, willpower, cunning) = (total(4), total(3), total(5));
    let sum =
        ((willpower - RESISTANCE_BASELINE) + (magic - RESISTANCE_BASELINE) + cunning - RESISTANCE_BASELINE) as f32;
    sum * 0.5
}

/// `DerivedFunctionality::Formula_ResistancePhysical` (0x0079D0F0): the physical resistance's engine share, from the totals
/// of STR (1), CON (6) and DEX (2), each 0 where the creature holds no such property (the FLDZ at 0x0079D12A, 0x0079D162,
/// 0x0079D19A, as `get` answers). The sum is the x87's, in the exe's order: (CON - 10) + (STR - 10), plus DEX less 10
/// (0x0079D1A1-0x0079D1B8), rounded to a float once as it is stored (0x0079D1BA), then halved (0x0079D1C2) and stored
/// again (0x0079D1C8). Not floored.
fn formula_resistance_physical(rows: &Rows, o: &Object) -> f32 {
    let total = |id| f64::from(get(rows, o, id, TOTAL));
    let (strength, constitution, dexterity) = (total(1), total(6), total(2));
    let sum = ((constitution - RESISTANCE_BASELINE)
        + (strength - RESISTANCE_BASELINE)
        + (dexterity - RESISTANCE_BASELINE)) as f32;
    sum * 0.5
}

/// The engine's share of a total by EngineLink (the table at 0x00C0F604, read by `DerivedFunctionality::Evaluate` 0x0079C5B0,
/// which answers 0 for an index of 12 or more, for a link with no function and while the formula is already running): from
/// the attributes' totals, 1 STR, 2 DEX, 3 WIL, 4 MAG, 5 CUN, 6 CON. The links' functions: 1 `Formula_Attack` 0x0079CB30, 2
/// `Formula_Defense` 0x0079CC90, 4 `Formula_ApBonus` 0x0079CD40, 5 `Formula_SpellPower` 0x0079CDF0, 6 `Formula_Health`
/// 0x0079CEA0, 7 `Formula_ManaStamina` 0x0079CF50, 8 `Formula_ResistanceMind` 0x0079D000, 9 `Formula_ResistancePhysical`
/// 0x0079D0F0; the others share 0 (0x0083A430). Each reads a missing attribute as 0, which `get` does for one never set.
///
/// Not ported, as play does not reach them: Evaluate's null-container test (0x0079C5B9), since only the definitions'
/// templates have no container (EBX zeroed at 0x00796553 in LoadDefinitions) and totals are read of a creature's
/// properties alone; and its re-entry guard (0x0079C5CD), since the formulas read the attributes 1-6, whose rows have no
/// link, so none reads its own property.
fn engine_share(rows: &Rows, o: &Object, link: i32) -> f32 {
    let a = |id| above_ten(rows, o, id);
    match link {
        1 => a(1) * 0.5 + a(2) * 0.5, // attack
        2 => a(2),                    // defense
        4 => a(5) / 7.0,              // armour penetration
        5 => a(4),                    // spellpower
        6 => a(6) * 5.0,              // health
        7 => a(3) * 5.0,              // mana or stamina
        // The resistances: three attributes each less 10, summed and halved, not floored (0x0079D0B1-0x0079D0D4,
        // 0x0079D1A1-0x0079D1C2).
        8 => formula_resistance_mind(rows, o),
        9 => formula_resistance_physical(rows, o),
        _ => 0.0,
    }
}

/// A creature's property as a save keeps it (issue #20): its base, its modifier and, for a depletable,
/// its current value, set as they were with nothing derived or clamped.
pub fn restore_property(world: &mut World, o: u32, property: i32, base: f32, modifier: f32, current: Option<f32>) {
    let Some(x) = world.get_mut(o) else { return };
    x.properties.insert((property, BASE), base);
    x.properties.insert((property, MODIFIER), modifier);
    if let Some(c) = current {
        x.properties.insert((property, CURRENT), c);
    }
}

/// A creature's heroic property (the creature's own second vector, ids 1000 and up, `CreatureProperties` +0x14) as a save keeps it:
/// `CreatureProperties::Load` (0x00795E30) reads each element of the list 0x3FDF at the index its 0x3FE1 gives and calls that
/// property's `ReadFromSave` (slot 0x48, the CALL at 0x00795F85), an index past the vector's size skipped (0x00795F35). The
/// property is restored as [`restore_property`] restores the creature's own.
pub fn restore_heroic_property(world: &mut World, o: u32, index: i32, base: f32, modifier: f32, current: Option<f32>) {
    let property = HEROIC_FIRST + index;
    if index < 0
        || world
            .property_rows
            .as_ref()
            .is_some_and(|rows| !rows.contains_key(&property))
    {
        return;
    }
    restore_property(world, o, property, base, modifier, current);
}

/// An element of one of a save's three property lists as `CreatureProperties::Load` (0x00795E30) reads it: its index
/// (0x3FE1, a place in the vector its list restores) and what the property's `ReadFromSave` (slot 0x48) takes from it,
/// the base and modifier, a depletable's current and its two regeneration properties (0x3FB0, 0x3FAF at 0x0079D230).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SavedProperty {
    pub index: i32,
    pub base: f32,
    pub modifier: f32,
    pub current: Option<f32>,
    pub regen: Option<i32>,
    pub combat_regen: Option<i32>,
}

/// `CreatureProperties::Load` (0x00795E30): a creature's properties read from its saved stats, each element of a list
/// handed to the property at its index (0x3FE1) in the vector the list restores, an index past that vector skipped
/// (compared unsigned, so a negative one too). The own list (0x3FDE) goes to the creature's own vector (`JNC` at
/// 0x00795EF4, `ReadFromSave` at 0x00795F23), the heroic list (0x3FDF) to its second vector (`JNC` at 0x00796005, the
/// CALL at 0x00796032) and the party-wide list (0x3FE0) to `s_partyProperties` (`JNC` at 0x00796124, the CALL at
/// 0x0079614B), that last one only for a creature whose hero flag is set (+0x7D4 is 1, `IsHero` 0x00660A20: `CMP byte
/// [EBP+0xC], 1` at 0x00796058, the flag `CCCreatureStats::LoadFromStruct` 0x0071EDC0 hands it); another creature's
/// leaves the party's set alone. A property is restored as read, nothing derived or clamped.
pub fn load(world: &mut World, o: u32, own: &[SavedProperty], heroic: &[SavedProperty], party: &[SavedProperty]) {
    for s in own {
        if loads_own_property(world, s.index) {
            restore_property(world, o, s.index, s.base, s.modifier, s.current);
            restore_regeneration(world, o, s.index, s.regen, s.combat_regen);
        }
    }
    for s in heroic {
        restore_heroic_property(world, o, s.index, s.base, s.modifier, s.current);
    }
    if world.is_hero(o) {
        for s in party {
            restore_party_property(world, s.index, s.base);
        }
    }
}

/// Whether [`load`] reads an own-list element whose index is `property`: only one within the creature's own vector (the
/// unsigned `JNC` at 0x00795EF4 against the vector's size, 0x0067D390). That vector holds a property for each row of
/// properties.gda (ids 0 up; a heroic id is the second vector's), so an id the rows read have no row for is past it.
/// Without the table read (tests, a host with no data) every own id is held, as `row` says.
fn loads_own_property(world: &World, property: i32) -> bool {
    (0..HEROIC_FIRST).contains(&property)
        && !world
            .property_rows
            .as_ref()
            .is_some_and(|rows| holds_no_property(rows, property))
}

/// The three property vectors `CreatureProperties::WriteToSave` (0x00797000) hands `WriteToSaveList`, each with its list
/// of the save: the creature's own (list 0x3FDE), its heroic one (+0x10, list 0x3FDF) and, for the hero alone, the
/// party-wide `s_partyProperties` (0x00C3896C, list 0x3FE0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SaveList {
    Own,
    Heroic,
    Party,
}

impl SaveList {
    /// The ids of the vector's properties: its first is the id of its index 0.
    fn ids(self) -> std::ops::Range<i32> {
        match self {
            SaveList::Own => 0..HEROIC_FIRST,
            SaveList::Heroic => HEROIC_FIRST..PARTY_FIRST,
            SaveList::Party => PARTY_FIRST..i32::MAX,
        }
    }

    /// Whether the vector holds a property for the id (the null slot `WriteToSaveList` passes over, 0x00796D82): the test
    /// the list's load makes ([`loads_own_property`], [`restore_heroic_property`], [`restore_party_property`]).
    fn holds(self, world: &World, property: i32) -> bool {
        let Some(rows) = world.property_rows.as_ref() else {
            return true;
        };
        match self {
            SaveList::Own | SaveList::Heroic => !holds_no_property(rows, property),
            SaveList::Party => !world.party_rows_loaded || rows.contains_key(&property),
        }
    }

    /// Whether the vector's properties have had `CreatureProperties::ClearAllModified` (0x00795DA0) run over them. It
    /// walks the own vector only, from `CCCreatureStats::LoadFromTemplate` (0x0071F520, the CALL at 0x0071F547 under its
    /// flags' bit 1, which every template load sets: `CCCreature::LoadTemplate` 0x006A27B0 passes 1 or 9 at 0x006A286B)
    /// right after the reset to the defaults (0x0071F539). The heroic and the party-wide properties are made by `Create`
    /// (0x00796230) and never cleared.
    fn cleared(self) -> bool {
        self == SaveList::Own
    }
}

/// A property's `IsModified` (vtable slot 0x40, the CALL at 0x00796E6C): whether a field differs from the copy its
/// `ClearModified` (slot 0x4C) last took of it. By class, each asking its base class first:
/// - `CreatureProperty::IsModified` 0x0079C3F0 (a derived property's whole test): the Min (+0x2C against +0x30) and the
///   Max (+0x34 against +0x38).
/// - `CreaturePropertySimple::IsModified` 0x0079C430: then the base (+0x4C against +0x50).
/// - `CreaturePropertyAttribute::IsModified` 0x0079C460: then the modifier (+0x54 against +0x58).
/// - `CreaturePropertyDepletable::IsModified` 0x0079C510: then the current (+0x5C against +0x60) and the two regeneration
///   properties (+0x64 against +0x68, +0x6C against +0x70).
///
/// The copies of a `cleared` property are the template load's: the row's limits and regeneration properties, the base and
/// a depletable's current at the default (`ResetToDefaults` 0x00795C10) and no modifier. One never cleared still has
/// its constructor's zeros (`CreaturePropertySimple` 0x0079C660 stores FLDZ in +0x30, +0x38 and +0x50; `SetLimits`
/// 0x0079C370 writes the limits +0x2C and +0x34 alone), so limits that are not both 0 make it modified whatever it holds.
/// A value nothing stored is the copy's.
fn is_modified(r: &Row, stored: impl Fn(i32) -> Option<f32>, cleared: bool) -> bool {
    let (min, max, base, regen, regen_combat) = if cleared {
        (r.min, r.max, default(r), r.regen, r.regen_combat)
    } else {
        (0.0, 0.0, 0.0, 0, 0)
    };
    let differs = |kind, copy: f32| stored(kind).is_some_and(|value| value != copy);
    let limits = r.min != min || r.max != max;
    let simple = || limits || differs(BASE, base);
    let attribute = || simple() || differs(MODIFIER, 0.0);
    match r.kind {
        Kind::Derived => limits,
        Kind::Simple => simple(),
        Kind::Attribute => attribute(),
        Kind::Depletable => {
            attribute()
                || differs(CURRENT, base)
                || differs(REGEN, regen as f32)
                || differs(REGEN_COMBAT, regen_combat as f32)
        }
    }
}

/// `CreatureProperties::WriteToSaveList` (0x00796CD0): the properties of one vector that a save's list gets an element
/// for, by id in the vector's order. The list comes empty (a save's record is built anew), so each property the vector
/// holds is kept only where its `IsModified` says so ([`is_modified`], `TEST AL, AL` at 0x00796E6E); the kept ones are
/// then added at the list's end in index order (`ResizeList` 0x00796EDC), each a struct of its class's type (slot 0x3C,
/// `GetSaveStructType`) with its index (0x3FE1, the id less the vector's first) and what its `WriteToSave` (slot 0x44)
/// writes.
///
/// Left: an element the list already has for a property is written again whatever `IsModified` says (0x00796E43); no
/// save hands this a list with elements. And a heroic or party-wide property nothing has set is still written where its
/// row's limits are not both 0 (see [`is_modified`]): `stored` has no entry for it, and which creatures have a heroic
/// vector made (`LoadHeroicDefinitions` 0x007966D0, as each joins the pool) is not kept here.
fn write_to_save_list(world: &World, stored: &HashMap<(i32, i32), f32>, list: SaveList) -> Vec<i32> {
    let rows = world.property_rows.clone().unwrap_or_default();
    let mut properties: Vec<i32> = stored
        .keys()
        .map(|(property, _)| *property)
        .filter(|property| list.ids().contains(property) && list.holds(world, *property))
        .collect();
    properties.sort_unstable();
    properties.dedup();
    properties.retain(|&property| {
        let stored = |kind| stored.get(&(property, kind)).copied();
        is_modified(&row(&rows, property), stored, list.cleared())
    });
    properties
}

/// The three lists of a creature's save record as `CreatureProperties::WriteToSave` (0x00797000) fills them, each by
/// [`write_to_save_list`] from its own vector.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedProperties {
    /// The own properties' ids (list 0x3FDE, 0x00797024): [`saved_own_properties`].
    pub own: Vec<i32>,
    /// The heroic ones (list 0x3FDF, the vector at +0x10, 0x00797069): [`heroic_properties_saved`].
    pub heroic: Vec<(i32, f32, f32)>,
    /// The party-wide `s_partyProperties` (list 0x3FE0, 0x007970B6), the hero's record's alone: [`party_properties_saved`].
    pub party: Vec<(i32, f32)>,
}

/// `CreatureProperties::WriteToSave` (0x00797000): a creature's properties into its save record. The own vector goes to
/// the list 0x3FDE, the heroic one to 0x3FDF, and the party-wide set to 0x3FE0 only where `is_hero` (`CMP byte ptr
/// [ESP + 0x28], 0x0` at 0x0079707E; the caller `CCCreatureStats::SaveToStruct` 0x0071BA40 passes the creature's +0x7D4
/// being 1, at 0x0071BB5F), every other record's left empty. `o` is the creature as its properties are written
/// ([`save_to_struct`]): all three lists are read from that one object.
pub fn write_to_save(world: &World, o: &Object, is_hero: bool) -> SavedProperties {
    SavedProperties {
        own: saved_own_properties(world, o),
        heroic: heroic_properties_saved(world, o),
        party: if is_hero {
            party_properties_saved(world)
        } else {
            Vec::new()
        },
    }
}

/// The ids of a creature's own properties as a save lists them (the list 0x3FDE, [`write_to_save_list`]): each one the
/// template load's defaults no longer describe, in order of id. `o` is the creature as its properties are written
/// ([`save_to_struct`]).
pub fn saved_own_properties(world: &World, o: &Object) -> Vec<i32> {
    write_to_save_list(world, &o.properties, SaveList::Own)
}

/// A property's base as a save writes it (`CreaturePropertySimple::WriteToSave` 0x0079C9E0, the field +0x4C): as stored,
/// the default where nothing set it.
pub fn saved_base(world: &World, o: &Object, property: i32) -> f32 {
    let rows = world.property_rows.clone().unwrap_or_default();
    get(&rows, o, property, BASE)
}

/// A creature's heroic properties as a save writes them (the list 0x3FDF, [`write_to_save_list`]): the index (the id less
/// 1000), base and modifier of each, in index order.
pub fn heroic_properties_saved(world: &World, o: &Object) -> Vec<(i32, f32, f32)> {
    write_to_save_list(world, &o.properties, SaveList::Heroic)
        .into_iter()
        .map(|property| {
            let stored = |kind| o.properties.get(&(property, kind)).copied().unwrap_or(0.0);
            (property - HEROIC_FIRST, stored(BASE), stored(MODIFIER))
        })
        .collect()
}

/// `CreatureProperties::DeleteHeroicStatList` (0x00796FF0): the creature's heroic vector (`CreatureProperties` +0x10, which
/// `LoadHeroicDefinitions` 0x007966D0 fills as the creature joins the pool) is emptied, every heroic property with it, ids
/// 1000 to 1999: a later join makes them anew. The party-wide set (ids 2000 and up, the static `s_partyProperties`) is
/// not the creature's and stays.
pub(crate) fn delete_heroic_stat_list(world: &mut World, o: u32) {
    if let Some(x) = world.get_mut(o) {
        x.properties
            .retain(|(property, _), _| !(HEROIC_FIRST..PARTY_FIRST).contains(property));
    }
}

/// A depletable's regeneration properties a save kept (16304, 16303), set as they were: the load stores them without
/// clamping, as the property classes' ReadFromSave (vftable slot 18) does.
pub fn restore_regeneration(world: &mut World, o: u32, property: i32, regen: Option<i32>, combat_regen: Option<i32>) {
    let Some(x) = world.get_mut(o) else { return };
    if let Some(r) = regen {
        x.properties.insert((property, REGEN), r as f32);
    }
    if let Some(r) = combat_regen {
        x.properties.insert((property, REGEN_COMBAT), r as f32);
    }
}

/// A property's current as a save writes it: a depletable's always (`CreaturePropertyDepletable::WriteToSave` 0x0079CA80 writes
/// +0x5C as 0x3FAE with no test, `PUSH 0x3fae` at 0x0079CA92), the default where nothing set it; another kind's as stored.
pub fn saved_current(world: &World, o: &Object, property: i32) -> Option<f32> {
    if regeneration_of(world, o, property).is_some() {
        let rows = world.property_rows.clone().unwrap_or_default();
        return Some(get(&rows, o, property, CURRENT));
    }
    o.properties.get(&(property, CURRENT)).copied()
}

/// A property's modifier as a save writes it from the object `save_to_struct` answers (`CreaturePropertyAttribute::WriteToSave`
/// 0x0079CA00, the field +0x54 after the base): as stored, 0 where nothing set it. A simple property has no modifier field,
/// and `set` stores none for one, so its answer is 0.
pub fn saved_modifier(o: &Object, property: i32) -> f32 {
    o.properties.get(&(property, MODIFIER)).copied().unwrap_or(0.0)
}

/// A depletable's regeneration properties as a save writes them, out of combat and in it (`regen`, `combat_regen`): its
/// own where a load set them, else the row's; none for a property that is not a depletable or has no row.
pub fn regeneration_of(world: &World, o: &Object, property: i32) -> Option<(i32, i32)> {
    let row = world.property_rows.as_ref()?.get(&property)?;
    if row.kind != Kind::Depletable {
        return None;
    }
    Some(regeneration(o, property, row))
}

/// A depletable's regeneration properties: its own, or its row's.
fn regeneration(o: &Object, property: i32, row: &Row) -> (i32, i32) {
    let own = |k, fallback| o.properties.get(&(property, k)).map_or(fallback, |&v| v as i32);
    (own(REGEN, row.regen), own(REGEN_COMBAT, row.regen_combat))
}

/// A creature saved dead (a death effect on it, and no stats kept, as a creature never active has none): its health
/// current is 0 whatever the property's minimum, which is what its death effect's apply did (issue #20).
pub fn restore_dead(world: &mut World, o: u32) {
    let Some(x) = world.get_mut(o) else { return };
    x.properties.insert((crate::game::combat::HEALTH, CURRENT), 0.0);
}

/// A property of a value type, as `GetCreatureProperty` answers it: TOTAL base + modifier (not
/// a simple one's) + the engine's share, within Min and Max; BASE and MODIFIER as kept; CURRENT a
/// depletable's, -1 for any other kind.
pub(crate) fn get(rows: &Rows, o: &Object, property: i32, kind: i32) -> f32 {
    // An id the creature holds no property for (every row of properties.gda is in its array, 0x00795C10) answers 0.0, not a
    // computed value: GetCurrent's miss ends at FLDZ (0x0064381E -> 0x00643881), as GetTotal, GetBase and GetModifier's do.
    // Without the table read (tests, a host with no data) a made-up row stands in, as `row` says.
    if holds_no_property(rows, property) {
        return MISSING_PROPERTY;
    }
    let r = row(rows, property);
    let stored = |k| o.properties.get(&(property, k)).copied();
    let base = stored(BASE).unwrap_or_else(|| default(&r));
    let modifier = if r.kind == Kind::Simple {
        0.0
    } else {
        stored(MODIFIER).unwrap_or(0.0)
    };
    match kind {
        BASE => base,
        MODIFIER => modifier,
        // The stored current as it is (a depletable's slot 9 reads +0x5C, 0x0054F7B0). Only a set of the current, or of
        // this property's base or modifier (SetBase 0x0079C860, SetModifier 0x0079C890, AddModifier 0x0079C8B0: each sets
        // the current again), keeps it within the total. A total that falls through the engine link (an attribute's
        // modifier removed: CCCreatureStats::SetModifier 0x0071B280 only notifies) leaves it above.
        CURRENT if r.kind == Kind::Depletable => stored(CURRENT).unwrap_or_else(|| default(&r)),
        // CreatureProperty::GetCurrent (0x00795940, slot 0x24 called at 0x00643879): a simple, attribute or derived one.
        CURRENT => NON_DEPLETABLE_CURRENT,
        // `CreaturePropertySimple::GetTotal` (0x0079C6D0, `DerivedFunctionality::Evaluate` 0x0079C5B0 plus the base +0x4C)
        // and the attribute's (0x0079C760, its modifier too), each through `Math::Clamp` with the Max +0x34 and Min +0x2C.
        // The attribute's sum is the x87's: Evaluate's float share (kept as a double, 0x0079C77E) plus the base (slot 5,
        // GetBase 0x00795A10, FADD at 0x0079C79B) plus the modifier +0x54 (0x0079C7A0), rounded to a float once as it is
        // stored (0x0079C7A3). A simple one's single FADD rounds the same.
        _ => {
            let share = f64::from(engine_share(rows, o, r.link));
            let total = (share + f64::from(base) + f64::from(modifier)) as f32;
            math_clamp(total, r.max, r.min)
        }
    }
}

/// `Math::Clamp` (0x0079C2D0): the value raised to the minimum where it is not above it (0x0079C2DF), then the maximum
/// where that is not below it (0x0079C300, taken for an unordered compare too), else the value, or the minimum where the
/// value is not above it (0x0079C30B). So limits the wrong way round answer the maximum, and a NaN value answers the
/// minimum (or the maximum, where that is not above the minimum).
fn math_clamp(value: f32, maximum: f32, minimum: f32) -> f32 {
    let raised = if minimum < value { value } else { minimum };
    if maximum > raised {
        if value > minimum { value } else { minimum }
    } else {
        maximum
    }
}

/// Whether the set holds no property for the id: every row of the table read is in the creature's own array, the heroic
/// ones in its sub-set and the party's in `s_partyProperties` (table 270), so an id with no row is past the array or a
/// null slot, the miss each getter and setter tests (cited where each tests it). Without the table read (tests, a host
/// with no data) a made-up row stands in for every id, as `row` says.
fn holds_no_property(rows: &Rows, property: i32) -> bool {
    !rows.is_empty() && !rows.contains_key(&property)
}

/// A party-wide property (`s_partyProperties`: one set for the whole party, not per creature) as `GetCreatureProperty` answers
/// it. Its rows are table 270's, all SIMPLE, so the total is the base within Min and Max; a base never set holds the default.
pub(crate) fn party_get(rows: &Rows, shared: &HashMap<(i32, i32), f32>, property: i32, kind: i32) -> f32 {
    // An id past the party array (table 270's rows) answers 0.0 (JNC 0x00643881 at 0x00643849, a null slot at 0x00643865).
    if holds_no_property(rows, property) {
        return MISSING_PROPERTY;
    }
    let r = row(rows, property);
    let base = shared.get(&(property, BASE)).copied().unwrap_or_else(|| default(&r));
    match kind {
        BASE => base,
        MODIFIER => 0.0,
        CURRENT => NON_DEPLETABLE_CURRENT,
        // `CreaturePropertySimple::GetTotal` (0x0079C6D0): the base through `Math::Clamp`.
        _ => math_clamp(base, r.max, r.min),
    }
}

/// The party-wide set as a save keeps it (the hero's record, SavegameHeroicPartyStatList 16352, the list 0x3FE0 of
/// [`write_to_save_list`]): each base by index, the id less 2000, in index order.
pub fn party_properties_saved(world: &World) -> Vec<(i32, f32)> {
    write_to_save_list(world, &world.party_properties, SaveList::Party)
        .into_iter()
        .map(|property| {
            let base = world.party_properties.get(&(property, BASE)).copied().unwrap_or(0.0);
            (property - PARTY_FIRST, base)
        })
        .collect()
}

/// A saved party-wide property put back (the load reads the list for the player character only, after SetFollowerState has
/// built the set from table 270, and skips an index past the array: LoadFromStruct, DAOLib dev/PROPERTIES.md): its base as
/// read, not clamped. An index the table has no row for, where the party rows are read, is past the array.
pub fn restore_party_property(world: &mut World, index: i32, base: f32) {
    let property = PARTY_FIRST + index;
    if index < 0
        || world
            .property_rows
            .as_ref()
            .is_some_and(|rows| world.party_rows_loaded && !rows.contains_key(&property))
    {
        return;
    }
    world.party_properties.insert((property, BASE), base);
}

/// `SetCreatureProperty` on a party-wide property: TOTAL and BASE set the base (`CreatureProperties::SetBase` 0x0066C870, which
/// writes nothing for an id past the party array or a null slot, 0x0066C925 and 0x0066C941); a simple property keeps no modifier
/// or current.
pub(crate) fn party_set(rows: &Rows, shared: &mut HashMap<(i32, i32), f32>, property: i32, kind: i32, value: f32) {
    if matches!(kind, TOTAL | BASE) && !holds_no_property(rows, property) {
        shared.insert((property, BASE), value);
    }
}

/// A depletable's current kept within its minimum and its total, as each of the exe's setters
/// leaves it. The minimum (+0x78) is 0, but an immortal creature's Health's is 1, as
/// `Engine_SetImmortal` sets it (creature.rs's set_immortal; DAOLib dev/script_commands/objects.md).
///
/// `CreaturePropertyDepletable::SetCurrent` (0x0079C8D0) is `Math::Clamp` (0x0079C2D0) of the value with the total (slot
/// +0xC, `GetTotal` 0x0079C760) as its Max and +0x78 as its Min, so a total below the minimum is the answer. A current
/// nothing stored is the default the template load gave +0x5C (`ResetToDefaults` 0x00795C10), which `SetBase` (0x0079C860,
/// slot +0x2C with +0x5C at 0x0079C86F) clamps as it would a stored one; it is stored only where the clamp moves it.
fn clamp_current(rows: &Rows, o: &mut Object, property: i32) {
    let r = row(rows, property);
    if r.kind != Kind::Depletable {
        return;
    }
    let stored = o.properties.get(&(property, CURRENT)).copied();
    let current = stored.unwrap_or_else(|| default(&r));
    let total = get(rows, o, property, TOTAL);
    let minimum = if property == crate::game::combat::HEALTH
        && o.state
            .get(crate::world::creature::immortal::HEALTH_MINIMUM)
            .is_some_and(|&m| m != 0)
    {
        1.0
    } else {
        0.0
    };
    let clamped = math_clamp(current, total, minimum);
    if stored.is_some() || clamped != current {
        o.properties.insert((property, CURRENT), clamped);
    }
}

/// `SetCreatureProperty`: TOTAL and BASE set the base, CURRENT a depletable's current (within 0
/// and its total), MODIFIER the modifier; a depletable's current then within its new total.
pub(crate) fn set(rows: &Rows, o: &mut Object, property: i32, kind: i32, value: f32) {
    match kind {
        // CreatureProperties::SetBase (0x0066C870), SetCurrent (0x0066C960) and SetModifier (0x0071A620): nothing for an id the
        // set holds no property for (0x0066C893, 0x0066C8E6; 0x0066C983, 0x0066C9BE; past the array or a null slot at
        // 0x0071A643, 0x0071A64E, 0x0071A67E, 0x0071A68B, 0x0071A6BD, 0x0071A6D9). An id missing from its own range is not
        // looked for in another (an own or heroic miss ends at 0x0071A698).
        TOTAL | BASE | CURRENT | MODIFIER if holds_no_property(rows, property) => return,
        TOTAL | BASE => _ = o.properties.insert((property, BASE), value),
        // The property's slot +0x20 (the CALL at 0x0071A6F5). A simple property keeps no modifier: it is made 0x54 bytes
        // (`CreatureProperty::Create` 0x00796339), ending where an attribute's modifier (+0x54, 0x00795A40) begins, and its
        // GetModifier is `Stub::ReturnZeroFloat`; so nothing is stored for one, and a save writes none.
        MODIFIER if row(rows, property).kind == Kind::Simple => return,
        MODIFIER => _ = o.properties.insert((property, MODIFIER), value),
        // The property's slot +0x2C: a depletable's SetCurrent (0x0079C8D0) stores the value within its minimum and its total.
        CURRENT if row(rows, property).kind == Kind::Depletable => {
            o.properties.insert((property, CURRENT), value);
        }
        _ => return,
    }
    clamp_current(rows, o, property);
}

/// `CreatureProperties::ResetToDefaults` (0x00795C10): each property of the creature's own set (ids below 1000, the heroic
/// and party-wide sets untouched), in index order, given its default (max(Min, 0) within Max, 0x00795C43-0x00795D27) by
/// its SetBase (slot +0x10, 0x00795D5A) and then its SetCurrent (slot +0x2C, 0x00795D88): a depletable's current within
/// its minimum and its new total, the modifiers kept. The total is never under the default (it is held at the row's Min),
/// so the current ends at the default. Without the table read, the properties the creature holds stand in for the rows.
pub(crate) fn reset_to_defaults(rows: &Rows, o: &mut Object) {
    let mut ids: Vec<i32> = if rows.is_empty() {
        o.properties.keys().map(|&(p, _)| p).collect()
    } else {
        rows.keys().copied().collect()
    };
    ids.retain(|&p| p < HEROIC_FIRST);
    ids.sort_unstable();
    ids.dedup();
    for p in ids {
        let v = default(&row(rows, p));
        set(rows, o, p, BASE, v);
        set(rows, o, p, CURRENT, v);
    }
}

/// What the object's slot +0x120 answers, the int under both GetHealth (`ScriptCommand` 233,
/// 0x0065A1E0) and IsDead (237, 0x0065A3A0 into `CCObject::ForScript_IsDead` 0x00695300): read in
/// the exe's disassembly. A creature's health current, truncated to an int (0.4 is 0); a
/// placeable's health (+0x66C, `CCPlaceable::GetHealth` 0x00750F50; its maximum +0x670 `GetMaxHealth` 0x00750F60; as
/// SetPlaceableHealth keeps it; 0 where none was set: `InitFields` 0x0074EA90 stores 0, and
/// `ReadFields` 0x00750370 reads "Health" as a short defaulting to the current value);
/// a waypoint's slot answers 1; every other object, and no object, -1. A creature with no stored
/// current has properties.gda's default (`get`), so it is not dead before anything sets it.
pub fn health_of(world: &World, object: u32) -> i32 {
    let Some(o) = world.get(object) else { return -1 };
    match o.kind {
        ObjectType::Creature => {
            let rows = world.property_rows.clone().unwrap_or_default();
            get(&rows, o, crate::game::combat::HEALTH, CURRENT) as i32
        }
        ObjectType::Placeable => o.state.get("health").copied().unwrap_or(0),
        ObjectType::Waypoint => 1,
        _ => -1,
    }
}

impl World {
    /// `GetHealth`'s answer for an object (`health_of`).
    pub fn health_of(&self, object: u32) -> i32 {
        health_of(self, object)
    }

    /// `IsDead` (0x0065A3A0 -> 0x00695300, read): the slot +0x120's health at or below 0, for an
    /// object that exists, else FALSE. There is no dead flag; so a placeable with no health, an item
    /// or a trigger answers dead too (-1), as the exe's does. Code that means a creature dead asks
    /// `creature_dead`.
    pub fn is_dead(&self, object: u32) -> bool {
        self.get(object).is_some() && health_of(self, object) <= 0
    }

    /// For tests: the creature's health 0 (dead), or, with `false`, 5 (alive).
    #[cfg(test)]
    pub(crate) fn set_dead_for_test(&mut self, object: u32, dead: bool) {
        if let Some(o) = self.get_mut(object) {
            o.properties
                .insert((crate::game::combat::HEALTH, CURRENT), if dead { 0.0 } else { 5.0 });
        }
    }

    /// A creature that is dead (`is_dead`); false for any other object.
    pub fn creature_dead(&self, object: u32) -> bool {
        self.get(object).is_some_and(|o| o.kind == ObjectType::Creature) && health_of(self, object) <= 0
    }
}

/// `UpdateCreatureProperty`: adds to a current or a modifier; a base or total is not changed.
pub(crate) fn update(rows: &Rows, o: &mut Object, property: i32, kind: i32, delta: f32) {
    if matches!(kind, CURRENT | MODIFIER) {
        let v = get(rows, o, property, kind) + delta;
        set(rows, o, property, kind, v);
    }
}

/// A creature's current value of a property (GetCurrent 0x006437A0), for the host's bars.
pub fn property_current(world: &World, object: u32, property_id: i32) -> f32 {
    property(world, object, property_id, CURRENT)
}

/// A creature's total of a property (GetTotal 0x006435C0), worked out on every read, for the host's bars.
pub fn property_total(world: &World, object: u32, property_id: i32) -> f32 {
    property(world, object, property_id, TOTAL)
}

/// An object's property as `GetCreatureProperty` answers it, for the host (a HUD's bars): over
/// properties.gda's rows as read so far (`World.property_rows`, read on the scripts' first use);
/// 0 for no object.
pub fn property(world: &World, object: u32, property: i32, kind: i32) -> f32 {
    let rows = world.property_rows.clone().unwrap_or_default();
    // An id of 2000 or more reads the party set (JNC 0x00643646 after CMP EDI,0x7d0 at 0x00643606/0x0064360C).
    if property >= PARTY_FIRST {
        return world
            .get(object)
            .map_or(0.0, |_| party_get(&rows, &world.party_properties, property, kind));
    }
    world.get(object).map_or(0.0, |o| get(&rows, o, property, kind))
}

/// `CCCreature::UpdateCanLevelUp` (0x006ACA10): the creature's level-up flag (+0xB84) is whether its attribute, skill and talent
/// points (properties 34, 35, 36; a property it lacks counts 0) add to more than 0. Read by `GetCanLevelUp` (633) and the
/// party bar's `PortraitLevelUp` token. When the flag changes the engine calls `Notifications::SetLevelUp` (queued as
/// `level_up_notices`, for the alerts' mark). Run by `SetCanLevelUp` (760, its flag argument unused) and by the save's restore after the
/// stats (0x006BE980).
pub fn update_can_level_up(world: &mut World, creature: u32) {
    if world.get(creature).is_none_or(|o| o.kind != ObjectType::Creature) {
        return;
    }
    let points: f32 = [34, 35, 36].iter().map(|p| property(world, creature, *p, 1)).sum();
    let flag = points > 0.0;
    if flag == world.interface.can_level_up.contains(&creature) {
        return;
    }
    // A change tells the party's alerts (SetLevelUp with the flag for a member of the active party, else with 0), then
    // stores the flag.
    let marked = flag && crate::game::party::membership::in_party(world, creature);
    world.interface.level_up_notices.push((creature, marked));
    if flag {
        world.interface.can_level_up.insert(creature);
    } else {
        world.interface.can_level_up.remove(&creature);
    }
}

/// `CreatureProperties::LoadDefinitions` (0x007964F0, and the heroic tables' 0x007966D0): properties.gda's rows read when the
/// engine starts, not at a script's first use, so a host's reading of a creature's properties (the HUD's, the movies') sees
/// the kinds, the limits and the engine links from the first frame. Reads them once; none where there are no tables.
pub fn load_property_rows(f: &mut Functions<'_>) {
    f.property_rows();
}

/// A property's kind as GetCreaturePropertyType answers it (attribute 1, simple 2, depletable 3; 0 for a property the
/// rows do not have, or before they are read), over the rows as read so far.
pub fn property_kind(world: &World, property: i32) -> i32 {
    world
        .property_rows
        .as_ref()
        .and_then(|rows| rows.get(&property))
        .map_or(0, |r| kind_id(r.kind))
}

/// One element of a creature's attribute mirror, the interface's `Attributes.<id>` (a `CCreatureAttribute`: Base +0x58,
/// Current +0x68, Total +0x78, Modifier +0x88). A field the refresh does not write keeps the constructor's 0.0 (0x006A96C0).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CreatureAttribute {
    pub base: f32,
    pub current: f32,
    pub total: f32,
    pub modifier: f32,
}

/// `CCCreatureStats::RefreshCreatureAttributes` (0x0071E300) for one property: what it writes into the creature's mirror
/// element for `property`, by the property's type (`ForScript_GetCreaturePropertyType`, 0x0071E404). A depletable one (3)
/// gives Current (0x0071E449), Total (0x0071E49A) and Modifier (0x0071E4EE); an attribute (1) Base (0x0071E534), Total and
/// Modifier; any other, a property with no row too, its Total alone (0x0071E581). The party's mirrors of the heroic (1000
/// on, 0x0071E6B9) and the party-wide properties (2000 on, 0x0071E891) take Base and Total alone.
///
/// The exe copies into the mirror only while the stats' dirty byte (+0x1B0) is set, and every property write sets it; the
/// mirror is read here from the properties at once, so it is never behind them.
pub fn refresh_creature_attribute(world: &World, creature: u32, property: i32) -> CreatureAttribute {
    let value = |kind| self::property(world, creature, property, kind);
    let total = value(TOTAL);
    if property >= HEROIC_FIRST {
        return CreatureAttribute {
            base: value(BASE),
            total,
            ..Default::default()
        };
    }
    match property_kind(world, property) {
        PROPERTY_TYPE_DEPLETABLE => CreatureAttribute {
            current: value(CURRENT),
            total,
            modifier: value(MODIFIER),
            ..Default::default()
        },
        PROPERTY_TYPE_ATTRIBUTE => CreatureAttribute {
            base: value(BASE),
            total,
            modifier: value(MODIFIER),
            ..Default::default()
        },
        _ => CreatureAttribute {
            total,
            ..Default::default()
        },
    }
}

/// The ids of properties.gda's rows as read so far, the creature-own ones: every creature has all of them (a template's load
/// resets each, 0x00795C10), so a creature's mirror in the interface (CCreatureStats 0x0071E300) holds each, the engine-linked
/// ones' totals worked out from the attributes though nothing was ever stored.
pub fn property_ids(world: &World) -> Vec<i32> {
    world
        .property_rows
        .as_ref()
        .map(|rows| rows.keys().copied().filter(|p| *p < HEROIC_FIRST).collect())
        .unwrap_or_default()
}

/// What a creature's animation set is asked, for the host that has its figure to do in order: an
/// `ApplyAnimationTree(kind, name, 0)` (0x006B5B30; kind 0 apply, 2 remove) its abilities asked for, or the trees' move of an
/// `UpdateWeaponTrees` (0x006A56B0: at a draw `equip`, at a sheathe not).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeOrder {
    Apply { kind: i32, name: String },
    WeaponTrees { equip: bool },
}

/// The property `CreatureProperty::Create` (0x00796230) makes of a definitions table's row and `SetLimitsFromRow`
/// (0x0079C390) limits: its `Type` string giving the class (ATTRIBUTE, SIMPLE, DEPLETABLE or DERIVED; any other, an empty
/// cell too, a simple one), its `EngineLink` the link, and its Min and Max. `regen` is the creature table's own: its two
/// regeneration effect columns.
fn made_row(data: &dyn Data, table: i32, id: i32, regen: bool) -> Row {
    let kind = data.m2da_string(table, "Type", id, "").unwrap_or_default();
    let kind = match kind.to_ascii_uppercase().as_str() {
        "DEPLETABLE" => Kind::Depletable,
        "ATTRIBUTE" => Kind::Attribute,
        "DERIVED" => Kind::Derived,
        // Any other string, "SIMPLE" among them, makes a simple property (0x00796230's last branch).
        _ => Kind::Simple,
    };
    let int = |c| data.m2da_int(table, c, id, "").unwrap_or(0);
    Row {
        kind,
        min: data.m2da_float(table, "Min", id, "").unwrap_or(f32::MIN),
        max: data.m2da_float(table, "Max", id, "").unwrap_or(f32::MAX),
        link: int("EngineLink"),
        regen: if regen { int("NonCombatEffect") } else { 0 },
        regen_combat: if regen { int("CombatEffect") } else { 0 },
    }
}

/// `CreatureProperties::LoadDefinitions` (0x007964F0): a default property for each row of properties.gda in the table's
/// order, up to its row count (slot 0x14, CALL 0x0079653A), each pushed onto `s_defaultProperties` by `Create` (0x007965CC),
/// so a property's id is its row's index; a row's cells are read by its index (slots 0x40 and 0x48), here through the
/// row's ID. Each takes its row's Type, EngineLink, Min and Max, and its NonCombatEffect and CombatEffect (0x00796616 on;
/// both 0 leaves the constructor's 0, 0x0079CA4E).
fn load_definitions(data: &dyn Data, rows: &mut Rows) {
    made_rows(data, TABLE, 0, true, rows);
}

/// A property for each of a definitions table's rows up to its row count, made of the row ([`made_row`]) at `first` plus the
/// row's index: the order `Create` pushes them in (0x007965CC, 0x007967C2, 0x007968CC).
fn made_rows(data: &dyn Data, table: i32, first: i32, regen: bool, rows: &mut Rows) {
    for index in 0..data.m2da_rows(table, "").unwrap_or(0) {
        let id = data.m2da_row_id(table, index, "").unwrap_or(index);
        rows.insert(first + index, made_row(data, table, id, regen));
    }
}

/// `CreatureProperties::LoadHeroicDefinitions` (0x007966D0), its first half: the creature's heroic properties, one per row
/// of HeroicStats (table 0x10D, its row count at 0x0079672D) pushed onto the creature's second vector (+0x10) by `Create`
/// (0x007967C2), so its id is 1000 plus the row's index, its class, link and limits the row's as properties.gda's are made
/// (no regeneration columns are read). A row with no Type is a simple property, and a later row is still read.
fn load_heroic_definitions(data: &dyn Data, rows: &mut Rows) {
    made_rows(data, TABLE_HEROIC, HEROIC_FIRST, false, rows);
}

/// `CreatureProperties::LoadHeroicDefinitions` (0x007966D0), its second half, run only for the hero (`CMP byte [ESP+0xA4], 1`
/// at 0x00796809): HeroicPartyStats' rows (table 0x10E, its row count at 0x0079683A) pushed onto the one party-wide
/// `s_partyProperties` (0x007968CC), each id 2000 plus the row's index, made as the heroic ones are.
fn load_party_definitions(data: &dyn Data, rows: &mut Rows) {
    made_rows(data, TABLE_HEROIC_PARTY, PARTY_FIRST, false, rows);
}

impl Functions<'_> {
    /// properties.gda's rows, read once from the data tables and kept on the world; none where
    /// there are no tables (then `row`'s stand-ins).
    pub(crate) fn property_rows(&mut self) -> Arc<Rows> {
        let Some(data) = self.data else {
            return self.world.property_rows.clone().unwrap_or_default();
        };
        let mut rows = match &self.world.property_rows {
            Some(rows) => rows.clone(),
            None => {
                let mut rows = Rows::new();
                load_definitions(data, &mut rows);
                // The heroic definitions' rows (ids 1000 up), the creature's own set: read whatever the creature
                // (`LoadHeroicDefinitions` 0x007966D0, the table 0x10D loop from 0x00796720).
                load_heroic_definitions(data, &mut rows);
                Arc::new(rows)
            }
        };
        // The party-wide rows (ids 2000 up, table 0x10E into `s_partyProperties`) are read only where the creature being set up is
        // the hero (`isHero != 1` returns before them, 0x00796811, `JNZ`): until a hero is set up the set has none, then it is
        // filled once and kept, as the static vector is.
        let hero_set_up = self.world.is_hero(self.world.hero()); // `EnsurePartyData`'s isHero argument (0x0071CCD0)
        if !self.world.party_rows_loaded && hero_set_up {
            load_party_definitions(data, Arc::make_mut(&mut rows));
            self.world.party_rows_loaded = true;
        }
        self.world.property_rows = Some(rows.clone());
        rows
    }

    /// The property modifiers an ability's passive gives for a weapon condition, as
    /// `CCCreatureStats::ApplyPassive` (`0x0071B600`) works them out (read in the exe by
    /// lib-agent-2, 2026-10-18, lib-agent-2-scalepass.md): abi_base's Passive_ID, a row of
    /// passive_abilities (table 117), its Prop1-3 and Modifier1-3, the props not 0. A row with a
    /// Conditional (8, dual melee, in the shipped table: 5200 to 5202) gives them only where the
    /// condition is a single bit (1, 2, 4, 8 or 16; 0xFF none) that Conditional has.
    fn passive_of(&self, ability: i32, condition: i32) -> Vec<(i32, f32)> {
        let Some(data) = self.data else {
            return Vec::new();
        };
        let passive = data.m2da_int(TABLE_ABILITIES, "Passive_ID", ability, "").unwrap_or(0);
        if passive <= 0 {
            return Vec::new();
        }
        let conditional = data.m2da_int(TABLE_PASSIVES, "Conditional", passive, "").unwrap_or(0);
        if conditional != 0 && !(matches!(condition, 1 | 2 | 4 | 8 | 16) && conditional & condition != 0) {
            return Vec::new();
        }
        let mut given = Vec::new();
        // The three Prop/Modifier pairs of `ApplyPassive` (0x0071B600, the bound at 0x0071B8F0): the loop leaves at the first Prop that is 0 or whose Modifier cannot be read (0x0071B7DA,
        // 0x0071B7F8), so passive 30 (Prop1 11, Prop2 0, Prop3 45) gives its first property alone. A modifier of 0 changes nothing.
        for n in 1..=3 {
            let Some(p) = data
                .m2da_int(TABLE_PASSIVES, &format!("Prop{n}"), passive, "")
                .filter(|p| *p != 0)
            else {
                break;
            };
            let Some(v) = data.m2da_float(TABLE_PASSIVES, &format!("Modifier{n}"), passive, "") else {
                break;
            };
            if v != 0.0 {
                given.push((p, v));
            }
        }
        given
    }

    /// An ability's passive put on a creature's property modifiers for its weapon condition and
    /// kept (what it gave): `ApplyPassive(ability, condition, 1)` (`0x0071B600`, read for #223 at
    /// `0x0071B802`-`0x0071B8C3`). For Health it also moves the current by the modifier, but only
    /// where the creature's maximum health changed and the creature was full: the maximum is
    /// `CCCreature`'s vtable `+0x128` (`0x006AB530`: Health's TOTAL truncated by `0x008E34F0`),
    /// taken before the modifier goes on and after; the current is read after (the modifier's
    /// set has clamped it to the new total), truncated, and compared with the old maximum; then
    /// `SetCurrent(7, current + Modifier_i, 0)` (`0x0071B320`, clamped), the row's raw modifier (the
    /// value `passive_of` gives), not the change of the maximum. So TRAIT_FRAGILE (150001, passive
    /// 1001: health -20) on a template creature, whose health is still its Min of 1, leaves the
    /// maximum at 1 and the current at 1: it does not die before its spawn scales it (the estate's
    /// guards, #223; DAOLib 6a64eb6, dev/ABILITIES.md).
    fn apply_passive(&mut self, creature: u32, ability: i32) {
        let condition = self
            .world
            .get(creature)
            .and_then(|o| o.creature.passive_condition)
            .unwrap_or(NO_CONDITION);
        let given = self.passive_of(ability, condition);
        for &(p, v) in &given {
            let before = self.property(creature, HEALTH, TOTAL).map(|t| t as i32);
            // `AddModifier(p, v, 1)` (0x0071B840, its flag pushed at 0x0071B82F): a health it takes to 0 kills.
            self.update_property_flagged(creature, p, MODIFIER, v, true);
            let after = self.property(creature, HEALTH, TOTAL).map(|t| t as i32);
            let current = self.property(creature, HEALTH, CURRENT).map(|c| c as i32);
            if health_follows_its_maximum(p, before, after, current) {
                self.update_property(creature, p, CURRENT, v);
            }
        }
        // Conditional where the row gives nothing with no weapon condition (the passive_of rule above).
        let conditional = !given.is_empty() && self.passive_of(ability, NO_CONDITION).is_empty();
        if let Some(o) = self.world.get_mut(creature) {
            o.creature.passives.insert(ability, given);
            if conditional {
                o.creature.conditional_passives.insert(ability);
            } else {
                o.creature.conditional_passives.remove(&ability);
            }
        }
    }

    /// The animation tree an ability wants: abi_base's `GUIType` (0xDE32796D) names a row of guitypes (table 111) whose
    /// `BlendTree` (0x70F463FA) it is; a missing cell reads as row 0 and an empty name (`CRules::GetInt` and `GetString` leave their
    /// out values), as in `AddAbility` (0x0071EAC0) and `RemoveAbility` (0x0071EF00).
    fn ability_tree(&self, ability: i32) -> String {
        let Some(data) = self.data else { return String::new() };
        let row = data.m2da_int(1, "GUIType", ability, "").unwrap_or(0);
        data.m2da_string(111, "BlendTree", row, "").unwrap_or_default()
    }

    /// An ability gained (`AddAbility` 0x0071EAC0, at 0x0071EC2E): its tree is applied, kind 0, if no ability held wants it
    /// already, and counted.
    fn acquire_ability_tree(&mut self, creature: u32, ability: i32) {
        let name = self.ability_tree(ability);
        let Some(o) = self.world.get_mut(creature) else { return };
        let count = o.creature.tree_counts.entry(name.clone()).or_insert(0);
        *count += 1;
        if *count == 1 {
            o.creature.tree_orders.push(TreeOrder::Apply { kind: 0, name });
        }
    }

    /// An ability lost (`RemoveAbility` 0x0071EF00, at 0x0071EFE4): its tree counted down if it was counted, and removed, kind 2,
    /// with the last that wanted it.
    fn release_ability_tree(&mut self, creature: u32, ability: i32) {
        let name = self.ability_tree(ability);
        let Some(o) = self.world.get_mut(creature) else { return };
        let Some(count) = o.creature.tree_counts.get_mut(&name) else {
            return;
        };
        *count -= 1;
        if *count == 0 {
            o.creature.tree_counts.remove(&name);
            o.creature.tree_orders.push(TreeOrder::Apply { kind: 2, name });
        }
    }

    /// An applied passive taken off again (`ApplyPassive(ability, condition, 0)`): what it gave.
    fn remove_passive(&mut self, creature: u32, ability: i32) {
        let given = self
            .world
            .get_mut(creature)
            .and_then(|o| {
                o.creature.conditional_passives.remove(&ability);
                o.creature.passives.remove(&ability)
            })
            .unwrap_or_default();
        for (p, v) in given {
            // AddModifier's flag 1 (`PUSH 0x1` at 0x0071B82F), as for a put passive.
            self.update_property_flagged(creature, p, MODIFIER, -v, true);
        }
    }

    /// Brings a creature's passives in line with its abilities, as the engine's ability add
    /// (`0x0071EAC0`, which the template's ability lists and `AddAbility` both call; DAOLib
    /// dev/COMBAT.md) applies a new ability's passive (`0x0071EC8C`) and its removal
    /// (`0x0071EF00`, `RemoveAbility`) takes it off (`0x0071EF84`), both for the creature's
    /// current weapon condition (lib-agent-2-scalepass.md). The Fade's Spirit of Valor's
    /// GOLEM_PROPERTIES (90103, passive 17): armour +10, defense −10, physical resistance +50,
    /// seen in play (Eluvian, 2026-10-18: armour 23 of its items' 13, defense −6 of its shield's
    /// +4). Run on AddAbility, RemoveAbility and before a creature's EVENT_TYPE_SPAWN, so a
    /// template's abilities count before its scripts scale and heal it. Passives are modifiers,
    /// so ClearCreatureProperties, which resets the bases, keeps them.
    pub(crate) fn sync_passives(&mut self, creature: u32) {
        let Some(o) = self.world.get(creature) else { return };
        if o.kind != ObjectType::Creature {
            return;
        }
        let gone: Vec<i32> = o
            .creature
            .passives
            .keys()
            .filter(|a| !o.abilities.contains(a))
            .copied()
            .collect();
        let mut new: Vec<i32> = o
            .abilities
            .iter()
            .filter(|a| !o.creature.passives.contains_key(a))
            .copied()
            .collect();
        new.sort_unstable();
        for ability in gone {
            self.remove_passive(creature, ability);
            self.release_ability_tree(creature, ability);
        }
        for ability in new {
            self.apply_passive(creature, ability);
            self.acquire_ability_tree(creature, ability);
        }
    }

    /// The weapon condition of a creature's hands (`0x0071A0C0`, lib-agent-2-scalepass.md), by
    /// bitm_base's Type of the main and the off hand: a ranged weapon (6) or a staff (5) in the
    /// main hand 16; a melee weapon (2) alone 4 where two-handed (EquippableSlots 1), else 1; with
    /// a shield (3) 2; with a melee weapon 8, dual weapons; anything else 0xFF, none. An empty hand's Type is 0
    /// (`CCCreatureStats::GetWeaponStyleCondition` starts both at 0, EDI and EBP at 0x0071A0C8, and asks
    /// `GetBaseItemType` 0x00752C70 only of an item found), so an off-hand item of Type 0 counts as no off hand. Only a
    /// creature's stats ask: with no creature behind them (stats+0x5C, `JZ` at 0x0071A0D3) it is 0xFF.
    pub(crate) fn weapon_condition(&self, creature: u32) -> i32 {
        if !self.world.get(creature).is_some_and(|o| o.kind == ObjectType::Creature) {
            return NO_CONDITION;
        }
        match crate::game::items::hand_types(self.world, self.data, creature) {
            (5 | 6, _, _) => 16,
            (2, 0, true) => 4,
            (2, 0, false) => 1,
            (2, 3, _) => 2,
            (2, 2, _) => 8,
            _ => NO_CONDITION,
        }
    }

    /// The creature's weapon condition worked out again, as its item-equipped and -unequipped
    /// handlers do (`0x006C16E0`, `0x006C19F0` calling `0x0071B970`): where it changed, each
    /// passive comes off for the old condition and goes on for the new (the unconditional ones
    /// netting to nothing, the conditional ones following the hands). Only then: no per-frame
    /// test and no event. `CCCreatureStats::ReapplyPassivesForCondition` (0x0071B970) walks the
    /// four ability vectors in turn (stats +0x150 talents, then spells, skills and item abilities,
    /// 0x0071BA1C), each in its order, and for each ability takes its passive off and puts it on
    /// again before the next (0x0071B9DD, 0x0071BA09); the new condition is stored after the walk
    /// (0x0071BA2B). Here it is stored before, since `apply_passive` reads it from the creature and
    /// `remove_passive` takes off what was recorded, which is what the old condition gave
    /// (0x0071B9CF). In the exe every held ability's passive is on from its add (0x0071EAC0);
    /// here a template's wait for `sync_passives` before the spawn, so an ability whose passive
    /// is not on yet is left for it, which puts it on for the condition stored here together
    /// with its animation tree. The vector's shared default element (0x0071B9CA) is never read:
    /// the walk's bound is the vector's own size.
    pub(crate) fn weapons_changed(&mut self, creature: u32) {
        use crate::game::combat::abilities::{ITEM, SKILL, SPELL, TALENT};
        if self.world.get(creature).is_none_or(|o| o.kind != ObjectType::Creature) {
            return;
        }
        let condition = self.weapon_condition(creature);
        let data = self.data;
        let type_of = |a: i32| data.and_then(|d| d.m2da_int(TABLE_ABILITIES, "AbilityType", a, ""));
        let Some(o) = self.world.get_mut(creature) else { return };
        if o.creature.passive_condition.unwrap_or(NO_CONDITION) == condition {
            o.creature.passive_condition = Some(condition);
            return;
        }
        o.creature.passive_condition = Some(condition);
        let held: Vec<i32> = [TALENT, SPELL, SKILL, ITEM]
            .into_iter()
            .flat_map(|k| o.abilities.of_type(k, type_of))
            .filter(|a| o.creature.passives.contains_key(a))
            .collect();
        for ability in held {
            self.remove_passive(creature, ability);
            self.apply_passive(creature, ability);
        }
    }
}

/// A creature whose properties a save has just restored (`restore_property`): its passives stand as the save left
/// them, each ability's for no weapon condition, with nothing added to the modifiers. The engine's save
/// (`0x0071BA40`, from `0x006B256D`) takes every passive off for the creature's condition and puts it on for 0xFF
/// before it writes the properties, so the saved modifiers hold the unconditional passives and none of the
/// conditional ones (Dual-Weapon Finesse's attack and defense +5, passive 5200; DAOLib dev/ABILITIES.md). Its
/// restore (`0x006BE980`) adds the abilities through `0x0071EAC0` while creature +0xC58 is 1, which applies no
/// passive (dev/COMBAT.md), and `0x0071EDC0`, the stats' read, does not write the stats' +0x1B8. Then the equipment
/// loader's on-equip (`0x006C16E0`, run for each active-set item whatever +0xC58: its call to `0x0071B970` at
/// `0x006C18A8` sits outside the +0xC58 test that guards the item's stats) works the condition out from the hands
/// and puts the conditional passives on: `restore_item` does that through `weapons_changed` (#303). That +0x1B8 is
/// still the stats' constructor's 0xFF (`0x0071E940`) when the saved equipment is added is read: a search of the exe for
/// stores to the stats' +0x1B8 finds only the constructor (0x0071EA8F) and `ReapplyPassivesForCondition` 0x0071B970
/// (0x0071BA2B), whose callers are `OnItemEquipped` and `OnItemUnequipped`.
pub fn restore_passives(f: &mut Functions<'_>, creature: u32) {
    let Some(abilities) = f
        .world
        .get(creature)
        .map(|o| o.abilities.iter().copied().collect::<Vec<_>>())
    else {
        return;
    };
    let given: std::collections::BTreeMap<i32, Vec<(i32, f32)>> = abilities
        .into_iter()
        .map(|a| (a, f.passive_of(a, NO_CONDITION)))
        .collect();
    if let Some(o) = f.world.get_mut(creature) {
        o.creature.passives = given;
        o.creature.passive_condition = Some(NO_CONDITION);
    }
}

/// `ApplyPassive`'s health rule for a put passive (0x0071B87D-0x0071B8C3): the property is Health, the creature's maximum
/// (vtable +0x128, Health's TOTAL truncated) moved with the modifier, and the current after it, truncated, is the old maximum.
/// Then the current moves by the row's modifier too.
fn health_follows_its_maximum(property: i32, before: Option<i32>, after: Option<i32>, current: Option<i32>) -> bool {
    property == HEALTH && before != after && current == before
}

/// `CCCreatureStats::SaveToStruct` (0x0071BA40, from `CCCreature::SaveToStruct` 0x006B2470 at 0x006B256D): the creature
/// as its properties are written (`CreatureProperties::WriteToSave` 0x00797000, called at 0x0071BB75). Before the write each
/// ability of its four lists (0x0071BAC6-0x0071BB56), in turn, has its passive taken off for the creature's weapon condition
/// (`ApplyPassive(a, +0x1B8, 0)` 0x0071BB0D) and put on for 0xFF (`ApplyPassive(a, 0xFF, 1)` 0x0071BB3D), which gives a
/// conditional passive nothing. So the modifiers written hold the unconditional passives and none of the conditional ones,
/// and every current is as those modifier changes leave it: clamped by each take-off (`AddModifier` 0x0071B2D0 sets a
/// depletable's current again), and Health's moved with its maximum by each put-on that keeps it at the maximum
/// (`health_follows_its_maximum`), so a health one passive short of full is written full. After the write the engine
/// puts it all back (0x0071BCD5-0x0071BD66) and sets Health's and property 8's current to what they were before
/// (`SetCurrent(p, old, 1)` 0x0071BDE9 and 0x0071BE70, where they differ): the live creature is not touched here, the
/// object answered is a copy. The other parts of the write (the ability lists, the modal abilities 0x4054, the
/// quickbars 0x0062B1E0) are the save writer's.
pub fn save_to_struct(world: &World, o: &Object) -> Object {
    let rows = world.property_rows.clone().unwrap_or_default();
    let mut saved = o.clone();
    let maximum = |x: &Object| Some(get(&rows, x, HEALTH, TOTAL) as i32);
    for ability in o.abilities.iter() {
        let given = o.creature.passives.get(ability).map(Vec::as_slice).unwrap_or_default();
        for &(p, v) in given {
            update(&rows, &mut saved, p, MODIFIER, -v);
        }
        if o.creature.conditional_passives.contains(ability) {
            continue;
        }
        for &(p, v) in given {
            let before = maximum(&saved);
            update(&rows, &mut saved, p, MODIFIER, v);
            let current = Some(get(&rows, &saved, HEALTH, CURRENT) as i32);
            if health_follows_its_maximum(p, before, maximum(&saved), current) {
                update(&rows, &mut saved, p, CURRENT, v);
            }
        }
    }
    saved
}

/// The weapon condition of no hands that count (`0x0071A0C0`'s 0xFF).
const NO_CONDITION: i32 = 0xFF;

use crate::TABLE_ABILITIES;
use crate::game::combat::HEALTH;

/// passive_abilities' number among the m2da tables.
const TABLE_PASSIVES: i32 = 117;

/// The cooldowns' tick (`TickCooldowns` 0x0071CA70 -> `CooldownManager::Tick` 0x0071C840, which takes the time off each
/// remaining time, to no less than 0), in the creature's client update (slot 0x160, `CCCreature::UpdateClient` 0x006BD4D0,
/// its Combatant = 0 block) with that update's seconds: a creature off `ClientAIMaster`'s list or throttled this frame is
/// not ticked ([`World::client_secs`]), a conversation's participant is (slot 0x160 asks nothing of the dialogue), and
/// nothing is ticked in a mode whose slot +0x48 keeps the world still (`GameModeController::Update` 0x00641F90). A cooldown is
/// kept as its end on the world clock, so a creature not ticked has its ends moved on by the frame, and one ticked with
/// more than the frame (the throttle's gathered time) has them brought back by the difference.
pub fn tick_cooldowns(world: &mut World, seconds: f32) {
    for id in world.ids() {
        let Some(o) = world.get(id).filter(|o| !o.creature.cooldowns.is_empty()) else {
            continue;
        };
        let combatant = o.state.get("combatant").copied().unwrap_or(0) != 0;
        let ticked = if !combatant {
            world.client_secs(id, seconds)
        } else {
            None
        };
        let shift = seconds - ticked.unwrap_or(0.0);
        if shift == 0.0 {
            continue;
        }
        if let Some(o) = world.get_mut(id) {
            for cooldown in o.creature.cooldowns.values_mut() {
                cooldown.end += f64::from(shift);
            }
        }
    }
}

/// The engine's regeneration (`CCCreatureStats::UpdateRegeneration` 0x0071B0E0, `RegenerateAll`), in the statue block of
/// `CCCreature::Update` (0x006BE4B0: a statue, a non-combatant, a creature in no AI level list or whose update does not run
/// this frame, a conversation's participant among them, does not count): the update's milliseconds (`ObjectTimer` +8, all
/// the time since its last update) are added to its accumulator and, while that is strictly past the period (3 s out of
/// combat, 2 s in it, the combat state equal to 1), the period is taken off and, if the health's current is above 0, each
/// depletable's current gets the total of its regeneration property (properties.gda's NonCombatEffect or CombatEffect)
/// within its limits. Needs properties.gda's rows (the functions' data tables): with none, nothing regenerates. One
/// creature at its turn in the world pass, `seconds` the frame's (a world with no pass gives them); in a held world (a cutscene)
/// nothing runs.
pub fn regenerate_one(f: &mut Functions<'_>, id: u32, seconds: f32) {
    let rows = f.property_rows();
    if rows.is_empty() || f.world.world_held() {
        return;
    }
    let world = &mut *f.world;
    // The update's `ObjectTimer` milliseconds, as `UpdateRegeneration` adds them (an int there).
    let own_ms = world.update_ms(id, seconds * 1000.0);
    let Some(o) = world.get_mut(id) else { return };
    if o.kind != ObjectType::Creature {
        return;
    }
    // In combat is the combat state equal to 1, not merely set: CCCreature::Update hands
    // UpdateRegeneration `[[creature+0xC60]] == 1` (0x006BE80A..0x006BE81A, CMP dword [EAX],1; SETZ).
    let in_combat = o.state.get("combat_state").copied().unwrap_or(0) == 1;
    let every = if in_combat {
        REGENERATE_EVERY_IN_COMBAT
    } else {
        REGENERATE_EVERY
    };
    // 0x0071B0EB `ADD [EDI+0x58], EAX`; 0x0071B17D `CMP [EDI+0x58], EBP; JLE` and 0x0071B1EE `CMP; JG 0x0071B186`:
    // strictly past the period (EBP 0x7D0 in combat, 0xBB8 out, 0x0071B0F5 / 0x0071B101); 0x0071B1D2-0x0071B1DD the
    // health's current above 0 (`FCOMP`, `TEST AH, 0x5; JP` past the step) before `RegenerateAll` at 0x0071B1E2.
    o.creature.regenerate_ms += own_ms;
    // The currents of health and mana or stamina before the steps, 0 for one the creature lacks (0x0071B12F, 0x0071B167),
    // for the two notifications after them.
    let old_health = get(&rows, o, crate::game::combat::HEALTH, CURRENT);
    let old_mana = get(&rows, o, crate::game::combat::MANA_STAMINA, CURRENT);
    while o.creature.regenerate_ms > every {
        o.creature.regenerate_ms -= every;
        // Each step asks the health (property 7) first: a creature at 0 or below counts its time and gains nothing. Only a
        // current strictly above 0 steps (`FLDZ; FCOMP; TEST AH, 0x5; JP` at 0x0071B1D2-0x0071B1DD): a NaN compares
        // unordered, sets C0 and C2 both, and is skipped as 0 is.
        if get(&rows, o, crate::game::combat::HEALTH, CURRENT).partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
            continue;
        }
        for (p, r) in rows.iter().filter(|(_, r)| r.kind == Kind::Depletable) {
            let (regen, regen_combat) = regeneration(o, *p, r);
            let by = if in_combat { regen_combat } else { regen };
            // A depletable's step (`CreaturePropertyDepletable::Regenerate` 0x0079CAD0) skips while its "don't regenerate"
            // flag (+0x74, CMP at 0x0079CADA) is set: Health's, by SetPlot on a creature (creature.rs). It skips too for a
            // regeneration id not above 0 (`TEST; JLE` at 0x0079CAEC and 0x0079CB10), so a negative one adds nothing and
            // leaves the current unclamped, as 0 does.
            let held = *p == crate::game::combat::HEALTH
                && o.state
                    .get(crate::world::creature::immortal::HEALTH_NO_REGEN)
                    .is_some_and(|&v| v != 0);
            if by <= 0 || held {
                continue;
            }
            let step = get(&rows, o, by, TOTAL);
            let now = get(&rows, o, *p, CURRENT);
            set(&rows, o, *p, CURRENT, now + step);
        }
    }
    // After the loop, whether or not a step ran, `NotifyPropertyChanged(7, oldHealth, 1)` and `(8, oldMana, 1)`
    // (0x0071B201, 0x0071B214, 0x00719A00): the health handler, then the mana or stamina one, which raises
    // MANA_STAM_DEPLETED for a negative regeneration that took the current from above 0 to 0 or below. The stats' dirty
    // byte the step sets (stats+0x1B0) only tells `RefreshCreatureAttributes` (0x0071E300) to copy the
    // properties into the interface's attribute mirror; Paragon's readers read the properties themselves, so it has no
    // mirror to refresh.
    f.notify_property_changed(id, crate::game::combat::HEALTH, old_health, true);
    f.notify_property_changed(id, crate::game::combat::MANA_STAMINA, old_mana, true);
}

/// The cooldowns' tick and every creature's regeneration in the pass's order so far, then the rest by id: what a test of
/// the regeneration runs in place of the frame's client pass and the whole loop ([`crate::world_update`]).
#[cfg(test)]
pub(crate) fn regenerate(f: &mut Functions<'_>, seconds: f32) {
    tick_cooldowns(f.world, seconds);
    for id in f.world.update_order() {
        if crate::frame::turn_of(f.world, id).is_some_and(|t| t.statue_block) {
            regenerate_one(f, id, seconds);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::combat::MANA_STAMINA;
    use crate::gui::GameMode;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        ADD_ABILITY, CLEAR_CREATURE_PROPERTIES, CREATE_ITEM_ON_OBJECT, ENGINE_SET_IMMORTAL, EQUIP_ITEM, IS_IMMORTAL,
        IS_PLOT, REMOVE_ABILITY, SET_CREATURE_PROPERTY, SET_PLOT, UPDATE_CREATURE_PROPERTY,
    };
    use crate::scripting::value::Value;
    use crate::test_support::{events, world};

    fn rows() -> Rows {
        let attribute = |link| Row {
            kind: Kind::Attribute,
            min: 0.0,
            max: 1000.0,
            link,
            regen: 0,
            regen_combat: 0,
        };
        let mut rows: Rows = (1..=6).map(|id| (id, attribute(0))).collect();
        rows.insert(9, attribute(1));
        rows.insert(10, attribute(2));
        rows.insert(
            7,
            Row {
                kind: Kind::Depletable,
                min: 1.0,
                max: 9999.0,
                link: 6,
                regen: 14,
                regen_combat: 28,
            },
        );
        rows.insert(14, attribute(0));
        rows.insert(28, attribute(0));
        rows.insert(
            15,
            Row {
                kind: Kind::Simple,
                min: 0.0,
                max: 99.0,
                link: 0,
                regen: 0,
                regen_combat: 0,
            },
        );
        rows
    }

    fn creature(world: &mut World) -> u32 {
        // The hero in the same area: a creature in no AI level list is not updated (creature_update.rs).
        let (hero, module) = (world.hero(), world.module());
        world.get_mut(hero).unwrap().area = module;
        world.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO)
    }

    /// Fixture: a property id table 98 has no row for.
    const NO_ROW: i32 = 99;
    /// Fixture: a party id table 270 has no row for, in the party array's index space.
    const NO_PARTY_ROW: i32 = PARTY_FIRST + 40;

    /// Fixture: a derived property's id in mirrored()'s rows.
    const DERIVED: i32 = 40;
    /// Fixture: a depletable heroic property's id in mirrored()'s rows.
    const HEROIC_DEPLETABLE: i32 = HEROIC_FIRST + 6;
    /// Fixture: a party-wide property's id in mirrored()'s rows.
    const PARTY_SIMPLE: i32 = PARTY_FIRST + 3;

    /// A creature with rows() and a derived, a depletable heroic and a simple party-wide row besides, and a base 20, a
    /// current 5 and a modifier 3 stored for an attribute (1), the depletable (7), the simple one (15), the derived and the
    /// heroic one, the party-wide base 7: every field set, so a field the mirror leaves at 0 is told from one it copies.
    fn mirrored() -> (World, u32) {
        let mut w = World::default();
        let c = creature(&mut w);
        let row = |kind| Row {
            kind,
            min: 0.0,
            max: 100.0,
            link: 0,
            regen: 0,
            regen_combat: 0,
        };
        let mut r = rows();
        r.insert(DERIVED, row(Kind::Derived));
        r.insert(HEROIC_DEPLETABLE, row(Kind::Depletable));
        r.insert(PARTY_SIMPLE, row(Kind::Simple));
        w.property_rows = Some(Arc::new(r));
        let o = w.get_mut(c).unwrap();
        for p in [1, 7, 15, DERIVED, HEROIC_DEPLETABLE] {
            o.properties.insert((p, BASE), 20.0);
            o.properties.insert((p, CURRENT), 5.0);
            o.properties.insert((p, MODIFIER), 3.0);
        }
        w.party_properties.insert((PARTY_SIMPLE, BASE), 7.0);
        (w, c)
    }

    /// `CCCreatureStats::RefreshCreatureAttributes` (0x0071E300) writes a depletable property (type 3, 0x0071E409) its
    /// Current (0x0071E449), Total (0x0071E49A) and Modifier (0x0071E4EE); its Base is not written and stays 0.
    #[test]
    fn refresh_creature_attributes_0x0071e300_gives_a_depletable_current_total_and_modifier() {
        let (w, c) = mirrored();
        let total = property(&w, c, 7, TOTAL);
        assert!(
            total >= 23.0,
            "fixture: the total holds the base and the modifier, {total}"
        );
        assert_eq!(
            refresh_creature_attribute(&w, c, 7),
            CreatureAttribute {
                base: 0.0,
                current: 5.0,
                total,
                modifier: 3.0,
            }
        );
    }

    /// `CCCreatureStats::RefreshCreatureAttributes` (0x0071E300) writes an attribute (type 1, 0x0071E509) its Base
    /// (0x0071E534), Total (0x0071E49A) and Modifier (0x0071E4EE); its Current is not written and stays 0, not the
    /// getter's -1.
    #[test]
    fn refresh_creature_attributes_0x0071e300_gives_an_attribute_base_total_and_modifier() {
        let (w, c) = mirrored();
        assert_eq!(
            refresh_creature_attribute(&w, c, 1),
            CreatureAttribute {
                base: 20.0,
                current: 0.0,
                total: 23.0,
                modifier: 3.0,
            }
        );
    }

    /// `CCCreatureStats::RefreshCreatureAttributes` (0x0071E300) writes a property of any other type its Total alone
    /// (0x0071E581): a simple one (its total the base), a derived one, and an index with no property, whose type is 0
    /// (0x0066C862) and whose total is 0.
    #[test]
    fn refresh_creature_attributes_0x0071e300_gives_any_other_type_its_total_alone() {
        let (w, c) = mirrored();
        let total_alone = |total| CreatureAttribute {
            total,
            ..Default::default()
        };
        assert_eq!(refresh_creature_attribute(&w, c, 15), total_alone(20.0));
        assert_eq!(refresh_creature_attribute(&w, c, DERIVED), total_alone(23.0));
        assert_eq!(refresh_creature_attribute(&w, c, NO_ROW), total_alone(0.0));
    }

    /// `CCCreatureStats::RefreshCreatureAttributes` (0x0071E300) mirrors a heroic property (1000 on, 0x0071E6B9) with Base
    /// (0x0071E6C9) and Total (0x0071E71C) alone, whatever its type: a depletable one's Current and Modifier stay 0.
    #[test]
    fn refresh_creature_attributes_0x0071e300_gives_a_heroic_property_base_and_total_alone() {
        let (w, c) = mirrored();
        assert_eq!(
            refresh_creature_attribute(&w, c, HEROIC_DEPLETABLE),
            CreatureAttribute {
                base: 20.0,
                current: 0.0,
                total: 23.0,
                modifier: 0.0,
            }
        );
    }

    /// `CCCreatureStats::RefreshCreatureAttributes` (0x0071E300) mirrors a party-wide property (2000 on, 0x0071E891) with
    /// Base (0x0071E8A1) and Total (0x0071E8F6) alone, read from the one party-wide set: any creature's mirror has it, its
    /// Current 0 and not the getter's -1.
    #[test]
    fn refresh_creature_attributes_0x0071e300_gives_a_party_wide_property_base_and_total_alone() {
        let (mut w, c) = mirrored();
        let other = creature(&mut w);
        for creature in [c, other] {
            assert_eq!(
                refresh_creature_attribute(&w, creature, PARTY_SIMPLE),
                CreatureAttribute {
                    base: 7.0,
                    current: 0.0,
                    total: 7.0,
                    modifier: 0.0,
                }
            );
        }
    }

    #[test]
    fn get_current_of_a_missing_property_is_zero() {
        // GetCurrent 0x006437A0: a miss ends at FLDZ (0x0064381E -> 0x00643881).
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        assert_eq!(property_current(&w, c, NO_ROW), 0.0);
        assert_eq!(property_total(&w, c, NO_ROW), 0.0);
        // A simple or attribute property that exists answers CreatureProperty::GetCurrent's -1.0 (0x00795940).
        /// Fixture: a property id rows() gives a simple or attribute row.
        const PRESENT: i32 = 15;
        assert_eq!(property_current(&w, c, PRESENT), -1.0);
    }

    #[test]
    fn get_total_and_get_current_of_a_party_id_read_the_party_set() {
        // GetTotal 0x006435C0 (JNC 0x00643646 at 0x0064360C) and GetCurrent: id 2000 and up reads s_partyProperties,
        // past its array 0.0 (0x00643849).
        let mut w = World::default();
        let c = creature(&mut w);
        let mut r = rows();
        /// Fixture: how far into the party set the test's id is.
        const PARTY_OFFSET: i32 = 3;
        /// Fixture: the test row's maximum.
        const ROW_MAX: f32 = 100.0;
        let party = PARTY_FIRST + PARTY_OFFSET;
        r.insert(
            party,
            Row {
                kind: Kind::Simple,
                min: 0.0,
                max: ROW_MAX,
                link: 0,
                regen: 0,
                regen_combat: 0,
            },
        );
        w.property_rows = Some(Arc::new(r));
        /// Fixture: the party property's stored value.
        const STORED: f32 = 42.0;
        w.party_properties.insert((party, BASE), STORED);
        assert_eq!(property_total(&w, c, party), STORED);
        assert_eq!(property_current(&w, c, party), -1.0);
        assert_eq!(property_total(&w, c, NO_PARTY_ROW), 0.0);
        assert_eq!(property_current(&w, c, NO_PARTY_ROW), 0.0);
    }

    /// Fixture: rows() with a simple heroic row (`HEROIC_FIRST + 5`, Max 1000) and a simple party row (`PARTY_FIRST + 3`,
    /// Max 100), read into the world.
    fn set_base_world() -> (World, i32, i32) {
        let mut w = World::default();
        let simple = |max| Row {
            kind: Kind::Simple,
            min: 0.0,
            max,
            link: 0,
            regen: 0,
            regen_combat: 0,
        };
        let (heroic, party) = (HEROIC_FIRST + 5, PARTY_FIRST + 3);
        let mut r = rows();
        r.insert(heroic, simple(1000.0));
        r.insert(party, simple(100.0));
        w.property_rows = Some(Arc::new(r));
        (w, heroic, party)
    }

    /// `CreatureProperties::SetBase` (0x0066C870): an own id (below 1000) the set holds has its base set as given, not clamped
    /// (`CreaturePropertySimple::SetBase` 0x0079C6B0 stores +0x4C); only the total is clamped on the read.
    #[test]
    fn set_base_0x0066c870_sets_an_own_base_unclamped() {
        let (mut w, _, _) = set_base_world();
        let c = creature(&mut w);
        /// Fixture: rows()'s simple property, Min 0 and Max 99.
        const SIMPLE: i32 = 15;
        Functions::new(&mut w).set_property(c, SIMPLE, BASE, 150.0);
        assert_eq!(property(&w, c, SIMPLE, BASE), 150.0);
        assert_eq!(property_total(&w, c, SIMPLE), 99.0);
        Functions::new(&mut w).set_property(c, SIMPLE, BASE, -5.0);
        assert_eq!(property(&w, c, SIMPLE, BASE), -5.0);
        assert_eq!(property_total(&w, c, SIMPLE), 0.0);
    }

    /// `CreatureProperties::SetBase` (0x0066C870): an id from 1000 to 1999 sets the creature's own heroic property (+0x10, index
    /// id - 1000, 0x0066C8DE), so another creature's and the party set are left as they were.
    #[test]
    fn set_base_0x0066c870_sets_a_heroic_base_on_the_creature_alone() {
        let (mut w, heroic, _) = set_base_world();
        let (a, b) = (creature(&mut w), creature(&mut w));
        Functions::new(&mut w).set_property(a, heroic, BASE, 1500.0);
        assert_eq!(property(&w, a, heroic, BASE), 1500.0);
        assert_eq!(property_total(&w, a, heroic), 1000.0);
        assert_eq!(property(&w, b, heroic, BASE), 0.0);
        assert!(w.party_properties.is_empty());
    }

    /// `CreatureProperties::SetBase` (0x0066C870): an id of 2000 or more sets `s_partyProperties` (index id - 2000,
    /// 0x0066C91D), one base every creature reads, kept off the creature itself.
    #[test]
    fn set_base_0x0066c870_sets_the_one_party_base() {
        let (mut w, _, party) = set_base_world();
        let (a, b) = (creature(&mut w), creature(&mut w));
        Functions::new(&mut w).set_property(a, party, BASE, 42.0);
        assert_eq!(property(&w, a, party, BASE), 42.0);
        assert_eq!(property(&w, b, party, BASE), 42.0);
        assert!(!w.get(a).unwrap().properties.contains_key(&(party, BASE)));
        Functions::new(&mut w).set_property(b, party, BASE, 7.0);
        assert_eq!(property_total(&w, a, party), 7.0);
    }

    /// `CreatureProperties::SetBase` (0x0066C870): an id its routed set holds no property for, in the own (0x0066C893),
    /// heroic (0x0066C8E6) or party (0x0066C925) range, is written nowhere, so every later read still answers the miss.
    #[test]
    fn set_base_0x0066c870_writes_nothing_for_an_id_the_set_lacks() {
        let (mut w, _, _) = set_base_world();
        let c = creature(&mut w);
        for id in [NO_ROW, HEROIC_FIRST + 40, NO_PARTY_ROW] {
            Functions::new(&mut w).set_property(c, id, BASE, 7.0);
            assert_eq!(property(&w, c, id, BASE), MISSING_PROPERTY);
            assert_eq!(property_total(&w, c, id), MISSING_PROPERTY);
            assert!(!w.get(c).unwrap().properties.contains_key(&(id, BASE)));
        }
        assert!(w.party_properties.is_empty());
    }

    /// Fixture: rows() with a depletable heroic row (`HEROIC_FIRST + 6`, Min 0, Max 100) and a simple party row
    /// (`PARTY_FIRST + 3`), read into the world; rows() has no row 8. Health's total is its base (CON 10, no share).
    fn set_current_world() -> (World, i32, i32) {
        let (heroic, party) = (HEROIC_FIRST + 6, PARTY_FIRST + 3);
        let row = |kind| Row {
            kind,
            min: 0.0,
            max: 100.0,
            link: 0,
            regen: 0,
            regen_combat: 0,
        };
        let mut r = rows();
        r.insert(heroic, row(Kind::Depletable));
        r.insert(party, row(Kind::Simple));
        let w = World {
            property_rows: Some(Arc::new(r)),
            ..Default::default()
        };
        (w, heroic, party)
    }

    /// A creature in `set_current_world` with CON 10 and Health's base 50, so its total is 50.
    fn health_fifty(w: &mut World) -> u32 {
        let c = creature(w);
        let mut f = Functions::new(w);
        f.set_property(c, 6, BASE, 10.0);
        f.set_property(c, crate::game::combat::HEALTH, BASE, 50.0);
        c
    }

    /// `CreaturePropertyDepletable::AddCurrent` (0x0079C4A0) sets the sum through SetCurrent (slot +0x2C, 0x0079C8D0, the
    /// CALL EDX at 0x0079C4C0): a sum past the total is held at the total.
    #[test]
    fn add_current_0x0079c4a0_holds_a_sum_past_the_total_at_the_total() {
        let (mut w, _, _) = set_current_world();
        let c = health_fifty(&mut w);
        let health = crate::game::combat::HEALTH;
        Functions::new(&mut w).set_property(c, health, CURRENT, 40.0);
        Functions::new(&mut w).update_property(c, health, CURRENT, 25.0);
        assert_eq!(property_current(&w, c, health), 50.0);
    }

    /// `CreaturePropertyDepletable::AddCurrent` (0x0079C4A0) through SetCurrent (0x0079C8D0): a sum below the minimum (0
    /// for a mortal creature) is held at the minimum.
    #[test]
    fn add_current_0x0079c4a0_holds_a_sum_below_the_minimum_at_the_minimum() {
        let (mut w, _, _) = set_current_world();
        let c = health_fifty(&mut w);
        let health = crate::game::combat::HEALTH;
        Functions::new(&mut w).set_property(c, health, CURRENT, 20.0);
        Functions::new(&mut w).update_property(c, health, CURRENT, -30.0);
        assert_eq!(property_current(&w, c, health), 0.0);
    }

    /// `CreaturePropertyDepletable::AddCurrent` (0x0079C4A0) adds to the stored current (slot +0x24, `Stub::GetFloat_0x5C`),
    /// not the total: a current loaded above its total of 50 (80) less 10 is 70, then held at the total, 50.
    #[test]
    fn add_current_0x0079c4a0_adds_to_the_stored_current_not_the_total() {
        let (mut w, _, _) = set_current_world();
        let c = health_fifty(&mut w);
        let health = crate::game::combat::HEALTH;
        restore_property(&mut w, c, health, 50.0, 0.0, Some(80.0));
        assert_eq!(property_current(&w, c, health), 80.0, "fixture: stored as read");
        Functions::new(&mut w).update_property(c, health, CURRENT, -10.0);
        assert_eq!(property_current(&w, c, health), 50.0);
        Functions::new(&mut w).update_property(c, health, CURRENT, -10.0);
        assert_eq!(property_current(&w, c, health), 40.0);
    }

    /// Fixture: rows() with a simple property `SIMPLE_TOTAL` of the given limits and engine link, read into a world, and a
    /// creature of it.
    fn simple_total_world(min: f32, max: f32, link: i32) -> (World, u32) {
        let mut rows = rows();
        rows.insert(
            SIMPLE_TOTAL,
            Row {
                kind: Kind::Simple,
                min,
                max,
                link,
                regen: 0,
                regen_combat: 0,
            },
        );
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows));
        (w, c)
    }

    /// Fixture: the simple property of `simple_total_world`.
    const SIMPLE_TOTAL: i32 = 50;

    /// `CreaturePropertySimple::GetTotal` (0x0079C6D0): `DerivedFunctionality::Evaluate` (0x0079C5B0, the engine link's
    /// formula) plus the base (FADD +0x4C at 0x0079C6FE), no modifier: link 6 (`Formula_Health` 0x0079CEA0) gives CON 14's
    /// (14 - 10) * 5 = 20, so base 5 totals 25 whatever modifier is stored.
    #[test]
    fn get_total_0x0079c6d0_adds_the_engine_links_share_to_the_base_alone() {
        let (mut w, c) = simple_total_world(0.0, 1000.0, 6);
        restore_property(&mut w, c, 6, 14.0, 0.0, None);
        restore_property(&mut w, c, SIMPLE_TOTAL, 5.0, 10.0, None);
        assert_eq!(property_total(&w, c, SIMPLE_TOTAL), 25.0);
    }

    /// `CreaturePropertySimple::GetTotal` (0x0079C6D0) through `Math::Clamp` (0x0079C2D0, CALL at 0x0079C70D) with the Max
    /// (+0x34) and the Min (+0x2C): a sum between them as it is, past either the limit.
    #[test]
    fn get_total_0x0079c6d0_holds_the_sum_within_min_and_max() {
        let (mut w, c) = simple_total_world(2.0, 9.0, 0);
        let total = |w: &mut World, base| {
            restore_property(w, c, SIMPLE_TOTAL, base, 0.0, None);
            property_total(w, c, SIMPLE_TOTAL)
        };
        assert_eq!(total(&mut w, 5.0), 5.0);
        assert_eq!(total(&mut w, 9.0), 9.0);
        assert_eq!(total(&mut w, 50.0), 9.0);
        assert_eq!(total(&mut w, 2.0), 2.0);
        assert_eq!(total(&mut w, -50.0), 2.0);
    }

    /// `Math::Clamp` (0x0079C2D0) with the Min above the Max answers the Max whatever the value: the value raised to the
    /// Min (0x0079C2DF) is never below the Max (0x0079C300).
    #[test]
    fn get_total_0x0079c6d0_answers_the_max_for_limits_the_wrong_way_round() {
        let (mut w, c) = simple_total_world(10.0, 5.0, 0);
        for base in [0.0, 7.0, 20.0] {
            restore_property(&mut w, c, SIMPLE_TOTAL, base, 0.0, None);
            assert_eq!(property_total(&w, c, SIMPLE_TOTAL), 5.0, "base {base}");
        }
    }

    /// `Math::Clamp` (0x0079C2D0) on a NaN: the unordered compare with the Min takes the Min (JP at 0x0079C2DF), which is
    /// below the Max, and the value not above the Min answers it (0x0079C30B).
    #[test]
    fn get_total_0x0079c6d0_answers_the_min_for_a_nan_sum() {
        let (mut w, c) = simple_total_world(2.0, 9.0, 0);
        restore_property(&mut w, c, SIMPLE_TOTAL, f32::NAN, 0.0, None);
        assert_eq!(property_total(&w, c, SIMPLE_TOTAL), 2.0);
    }

    /// `CreaturePropertySimple::GetTotal` (0x0079C6D0) on a party-wide simple property (`s_partyProperties`, ids 2000 up):
    /// its base through the same clamp.
    #[test]
    fn get_total_0x0079c6d0_clamps_a_party_wide_base() {
        let mut rows = rows();
        let party = PARTY_FIRST + 1;
        rows.insert(
            party,
            Row {
                kind: Kind::Simple,
                min: 2.0,
                max: 9.0,
                link: 0,
                regen: 0,
                regen_combat: 0,
            },
        );
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows));
        w.party_rows_loaded = true;
        for (base, total) in [(5.0, 5.0), (50.0, 9.0), (-50.0, 2.0)] {
            restore_party_property(&mut w, 1, base);
            assert_eq!(property_total(&w, c, party), total, "base {base}");
        }
    }

    /// `CreatureProperties::SetCurrent` (0x0066C960): an own depletable id the set holds has its current set through its slot
    /// +0x2C (`CreaturePropertyDepletable::SetCurrent` 0x0079C8D0), the value as given when within its minimum and total.
    #[test]
    fn set_current_0x0066c960_sets_an_own_depletables_current() {
        let (mut w, _, _) = set_current_world();
        let c = health_fifty(&mut w);
        Functions::new(&mut w).set_property(c, crate::game::combat::HEALTH, CURRENT, 20.0);
        assert_eq!(property_current(&w, c, crate::game::combat::HEALTH), 20.0);
        Functions::new(&mut w).set_property(c, crate::game::combat::HEALTH, CURRENT, 50.0);
        assert_eq!(property_current(&w, c, crate::game::combat::HEALTH), 50.0);
    }

    /// `CreatureProperties::SetCurrent` (0x0066C960) into `CreaturePropertyDepletable::SetCurrent` (0x0079C8D0): `Math::Clamp`
    /// (0x0079C2D0) of the value within the minimum (+0x78) and the total, the minimum 1 for an immortal creature's Health.
    #[test]
    fn set_current_0x0066c960_clamps_within_the_minimum_and_the_total() {
        let (mut w, _, _) = set_current_world();
        let c = health_fifty(&mut w);
        Functions::new(&mut w).set_property(c, crate::game::combat::HEALTH, CURRENT, 80.0);
        assert_eq!(property_current(&w, c, crate::game::combat::HEALTH), 50.0);
        crate::world::creature::immortal::set_immortal(&mut w, c, 1);
        Functions::new(&mut w).set_property(c, crate::game::combat::HEALTH, CURRENT, -5.0);
        assert_eq!(property_current(&w, c, crate::game::combat::HEALTH), 1.0);
        crate::world::creature::immortal::set_immortal(&mut w, c, 0);
        Functions::new(&mut w).set_property(c, crate::game::combat::HEALTH, CURRENT, -5.0);
        assert_eq!(property_current(&w, c, crate::game::combat::HEALTH), 0.0);
    }

    /// `CreatureProperties::SetCurrent` (0x0066C960): an id from 1000 to 1999 sets the creature's own heroic property (+0x10,
    /// index id - 1000, 0x0066C9B6), another creature's left at its default; an id of 2000 or more goes to the party set
    /// (0x0066C9F5), whose properties are all simple, so no current is stored.
    #[test]
    fn set_current_0x0066c960_routes_heroic_ids_to_the_creature_and_party_ids_to_the_party_set() {
        let (mut w, heroic, party) = set_current_world();
        let (a, b) = (creature(&mut w), creature(&mut w));
        Functions::new(&mut w).set_property(a, heroic, BASE, 60.0);
        Functions::new(&mut w).set_property(a, heroic, CURRENT, 30.0);
        assert_eq!(property_current(&w, a, heroic), 30.0);
        assert_eq!(property_current(&w, b, heroic), 0.0);
        Functions::new(&mut w).set_property(a, party, CURRENT, 30.0);
        assert!(w.party_properties.is_empty());
        assert_eq!(property_current(&w, a, party), -1.0);
    }

    /// `CreatureProperties::SetCurrent` (0x0066C960): an id its routed set holds no property for, own (0x0066C983), heroic
    /// (0x0066C9BE) or party (0x0066C9FD), is written nowhere and still reads 0.0; so is Mana/Stamina (8) where the table has
    /// no row for it, though `row` makes up a depletable for it without a table.
    #[test]
    fn set_current_0x0066c960_writes_nothing_for_an_id_the_set_lacks() {
        let (mut w, _, _) = set_current_world();
        let c = creature(&mut w);
        for id in [NO_ROW, HEROIC_FIRST + 40, NO_PARTY_ROW, MANA_STAMINA] {
            Functions::new(&mut w).set_property(c, id, CURRENT, 7.0);
            assert!(!w.get(c).unwrap().properties.contains_key(&(id, CURRENT)));
            assert_eq!(property_current(&w, c, id), MISSING_PROPERTY);
        }
        assert!(w.party_properties.is_empty());
    }

    /// `CreatureProperties::SetModifier` (0x0071A620): an own attribute the set holds takes the value as its modifier (slot
    /// +0x20, `CreaturePropertyAttribute::SetModifier` 0x00795A40 stores +0x54); its total reads base + modifier within Max.
    #[test]
    fn set_modifier_0x0071a620_sets_an_attributes_modifier() {
        let (mut w, _, _) = set_current_world();
        let c = creature(&mut w);
        /// Fixture: rows()'s attribute with no engine link, Min 0 and Max 1000.
        const ATTRIBUTE: i32 = 3;
        Functions::new(&mut w).set_property(c, ATTRIBUTE, BASE, 10.0);
        Functions::new(&mut w).set_property(c, ATTRIBUTE, MODIFIER, 5.0);
        assert_eq!(property(&w, c, ATTRIBUTE, MODIFIER), 5.0);
        assert_eq!(property_total(&w, c, ATTRIBUTE), 15.0);
        // The value replaces the modifier and is stored as given; only the total is clamped on the read.
        Functions::new(&mut w).set_property(c, ATTRIBUTE, MODIFIER, 2000.0);
        assert_eq!(property(&w, c, ATTRIBUTE, MODIFIER), 2000.0);
        assert_eq!(property_total(&w, c, ATTRIBUTE), 1000.0);
    }

    /// Fixture: the property of `total_world`.
    const TOTAL_PROPERTY: i32 = 51;

    /// Fixture: rows() with `TOTAL_PROPERTY` of the given kind, limits and engine link, read into a world, and a creature
    /// of it.
    fn total_world(kind: Kind, min: f32, max: f32, link: i32) -> (World, u32) {
        let mut rows = rows();
        rows.insert(
            TOTAL_PROPERTY,
            Row {
                kind,
                min,
                max,
                link,
                regen: 0,
                regen_combat: 0,
            },
        );
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows));
        (w, c)
    }

    /// `CreaturePropertyAttribute::GetTotal` (0x0079C760): the base (slot 5, `GetBase` 0x00795A10, +0x4C) plus the modifier
    /// (FADD +0x54 at 0x0079C7A0).
    #[test]
    fn get_total_0x0079c760_adds_the_modifier_to_the_base() {
        let (mut w, c) = total_world(Kind::Attribute, 0.0, 1000.0, 0);
        restore_property(&mut w, c, TOTAL_PROPERTY, 10.0, 5.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 15.0);
    }

    /// `CreaturePropertyAttribute::GetTotal` (0x0079C760) adds `DerivedFunctionality::Evaluate`'s share (0x0079C5B0, FADD at
    /// 0x0079C79B): link 6 (`Formula_Health` 0x0079CEA0) gives CON 14's (14 - 10) * 5 = 20, so base 5 and modifier 3 total 28.
    #[test]
    fn get_total_0x0079c760_adds_the_engine_links_share() {
        let (mut w, c) = total_world(Kind::Attribute, 0.0, 1000.0, 6);
        restore_property(&mut w, c, 6, 14.0, 0.0, None);
        restore_property(&mut w, c, TOTAL_PROPERTY, 5.0, 3.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 28.0);
    }

    /// `DerivedFunctionality::Evaluate` (0x0079C5B0) answers 0 for a link of 12 or more (JGE at 0x0079C5C1) and a link
    /// whose formula shares nothing (link 3, 0x0083A430): the total is base plus modifier alone.
    #[test]
    fn get_total_0x0079c760_adds_nothing_for_a_link_with_no_formula() {
        for link in [3, 12, 40] {
            let (mut w, c) = total_world(Kind::Attribute, 0.0, 1000.0, link);
            for id in 1..=6 {
                restore_property(&mut w, c, id, 30.0, 0.0, None);
            }
            restore_property(&mut w, c, TOTAL_PROPERTY, 5.0, 3.0, None);
            assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 8.0, "link {link}");
        }
    }

    /// `Math::Clamp` (0x0079C2D0, CALL at 0x0079C7AE) with the Max (+0x34, 0x0079C770): a sum above it answers the Max.
    #[test]
    fn get_total_0x0079c760_holds_the_sum_at_the_max() {
        let (mut w, c) = total_world(Kind::Attribute, 2.0, 9.0, 0);
        restore_property(&mut w, c, TOTAL_PROPERTY, 8.0, 5.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 9.0);
        restore_property(&mut w, c, TOTAL_PROPERTY, 4.0, 5.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 9.0);
        restore_property(&mut w, c, TOTAL_PROPERTY, 4.0, 3.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 7.0);
    }

    /// `Math::Clamp` (0x0079C2D0) with the Min (+0x2C, 0x0079C766): a sum below it answers the Min, a negative modifier
    /// lowering the total down to it and no further.
    #[test]
    fn get_total_0x0079c760_holds_the_sum_at_the_min() {
        let (mut w, c) = total_world(Kind::Attribute, 2.0, 9.0, 0);
        restore_property(&mut w, c, TOTAL_PROPERTY, 1.0, -5.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 2.0);
        restore_property(&mut w, c, TOTAL_PROPERTY, 6.0, -4.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 2.0);
        restore_property(&mut w, c, TOTAL_PROPERTY, 6.0, -3.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 3.0);
    }

    /// `Math::Clamp` (0x0079C2D0) with the Min above the Max answers the Max whatever the attribute's sum: the value raised
    /// to the Min (0x0079C2DF) is never below the Max (0x0079C300).
    #[test]
    fn get_total_0x0079c760_answers_the_max_for_limits_the_wrong_way_round() {
        let (mut w, c) = total_world(Kind::Attribute, 10.0, 5.0, 0);
        for (base, modifier) in [(0.0, 0.0), (4.0, 3.0), (20.0, 5.0), (3.0, -10.0)] {
            restore_property(&mut w, c, TOTAL_PROPERTY, base, modifier, None);
            assert_eq!(
                property_total(&w, c, TOTAL_PROPERTY),
                5.0,
                "base {base} modifier {modifier}"
            );
        }
    }

    /// `CreaturePropertyDepletable` inherits `CreaturePropertyAttribute::GetTotal` (0x0079C760): its total is base plus
    /// modifier plus the share, through the same clamp, whatever its current holds.
    #[test]
    fn get_total_0x0079c760_is_a_depletables_total() {
        let (mut w, c) = total_world(Kind::Depletable, 1.0, 30.0, 6);
        restore_property(&mut w, c, 6, 14.0, 0.0, None);
        restore_property(&mut w, c, TOTAL_PROPERTY, 5.0, 3.0, Some(2.0));
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 28.0);
        restore_property(&mut w, c, TOTAL_PROPERTY, 5.0, 10.0, Some(2.0));
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 30.0);
    }

    /// `CreaturePropertyAttribute::GetTotal` (0x0079C760) sums on the x87: the share (kept as a double, 0x0079C77E) plus
    /// the base (0x0079C79B) plus the modifier (0x0079C7A0), rounded to a float once (FSTP at 0x0079C7A3). With base 2^24,
    /// modifier 1 and DEX 11's share of 1 (link 2, `Formula_Defense` 0x0079CC90), 2^24 + 2 is the total; a float sum of
    /// base and modifier first would round 2^24 + 1 back to 2^24 and lose both ones.
    #[test]
    fn get_total_0x0079c760_rounds_the_sum_to_a_float_once() {
        let (mut w, c) = total_world(Kind::Attribute, 0.0, f32::MAX, 2);
        restore_property(&mut w, c, 2, 11.0, 0.0, None);
        restore_property(&mut w, c, TOTAL_PROPERTY, 16_777_216.0, 1.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 16_777_218.0);
    }

    /// `DerivedFunctionality::Formula_Defense` (0x0079CC90): DEX's (property 2) total less 10 (FSUB at 0x0079CD23), read of
    /// its total, base plus modifier, and not floored: DEX 12 + 3 shares 5, DEX 10.5 shares 0.5.
    #[test]
    fn formula_defense_0x0079cc90_shares_dex_total_less_ten() {
        let (mut w, c) = total_world(Kind::Attribute, 0.0, 1000.0, 2);
        restore_property(&mut w, c, TOTAL_PROPERTY, 4.0, 0.0, None);
        restore_property(&mut w, c, 2, 12.0, 3.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 9.0);
        restore_property(&mut w, c, 2, 10.5, 0.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 4.5);
    }

    /// `DerivedFunctionality::Formula_Defense` (0x0079CC90) with DEX at 10: total - 10 is not above 0 (FCOM at 0x0079CCDA,
    /// JP at 0x0079CCE3), so the share is the 0 of FLDZ (0x0079CCD8).
    #[test]
    fn formula_defense_0x0079cc90_shares_nothing_at_dex_ten() {
        let (mut w, c) = total_world(Kind::Attribute, 0.0, 1000.0, 2);
        restore_property(&mut w, c, TOTAL_PROPERTY, 4.0, 0.0, None);
        restore_property(&mut w, c, 2, 10.0, 0.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 4.0);
    }

    /// `DerivedFunctionality::Formula_Defense` (0x0079CC90) with DEX below 10 shares 0, never a negative share that would
    /// lower the total (0x0079CCE0-0x0079CCE3).
    #[test]
    fn formula_defense_0x0079cc90_shares_nothing_below_dex_ten() {
        let (mut w, c) = total_world(Kind::Attribute, 0.0, 1000.0, 2);
        restore_property(&mut w, c, TOTAL_PROPERTY, 4.0, 0.0, None);
        for (base, modifier) in [(9.0, 0.0), (3.0, 0.0), (12.0, -5.0)] {
            restore_property(&mut w, c, 2, base, modifier, None);
            assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 4.0, "DEX {base} + {modifier}");
        }
    }

    /// `DerivedFunctionality::Formula_ApBonus` (0x0079CD40): CUN's (property 5) total less 10 (FSUB at 0x0079CDD3), over 7
    /// (FDIV at 0x0079CDE1), read of its total and not floored: CUN 20 + 4 shares 2, CUN 13.5 shares 0.5.
    #[test]
    fn formula_ap_bonus_0x0079cd40_shares_cun_less_ten_over_seven() {
        let (mut w, c) = total_world(Kind::Attribute, 0.0, 1000.0, 4);
        restore_property(&mut w, c, TOTAL_PROPERTY, 4.0, 0.0, None);
        restore_property(&mut w, c, 5, 20.0, 4.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 6.0);
        restore_property(&mut w, c, 5, 13.5, 0.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 4.5);
    }

    /// `DerivedFunctionality::Formula_ApBonus` (0x0079CD40) with CUN at 10 or below: total - 10 is not above 0 (FCOM at
    /// 0x0079CD8A, JP at 0x0079CD93), so the share is 0 over 7, never a negative share lowering the total.
    #[test]
    fn formula_ap_bonus_0x0079cd40_shares_nothing_at_or_below_cun_ten() {
        let (mut w, c) = total_world(Kind::Attribute, 0.0, 1000.0, 4);
        restore_property(&mut w, c, TOTAL_PROPERTY, 4.0, 0.0, None);
        for (base, modifier) in [(10.0, 0.0), (3.0, 0.0), (17.0, -10.0)] {
            restore_property(&mut w, c, 5, base, modifier, None);
            assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 4.0, "CUN {base} + {modifier}");
        }
    }

    /// `DerivedFunctionality::Formula_ApBonus` (0x0079CD40) on a creature holding no CUN (no slot 5 in its array,
    /// 0x0079CD49-0x0079CD62) reads CUN as 0 (FLDZ at 0x0079CD78), so it shares 0.
    #[test]
    fn formula_ap_bonus_0x0079cd40_shares_nothing_without_cun() {
        let mut table = rows();
        table.remove(&5);
        table.insert(
            TOTAL_PROPERTY,
            Row {
                kind: Kind::Attribute,
                min: 0.0,
                max: 1000.0,
                link: 4,
                regen: 0,
                regen_combat: 0,
            },
        );
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(table));
        restore_property(&mut w, c, 5, 31.0, 0.0, None);
        restore_property(&mut w, c, TOTAL_PROPERTY, 4.0, 0.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 4.0);
    }

    /// Fixture: `TOTAL_PROPERTY` linked to `Formula_ResistanceMind` (EngineLink 8), down to -1000 so a negative share shows,
    /// its base 0, and MAG (4), WIL (3) and CUN (5) at the totals given, each as a base with no modifier.
    fn resistance_mind_world(magic: f32, willpower: f32, cunning: f32) -> (World, u32) {
        let (mut w, c) = total_world(Kind::Attribute, -1000.0, 1000.0, 8);
        restore_property(&mut w, c, TOTAL_PROPERTY, 0.0, 0.0, None);
        restore_property(&mut w, c, 4, magic, 0.0, None);
        restore_property(&mut w, c, 3, willpower, 0.0, None);
        restore_property(&mut w, c, 5, cunning, 0.0, None);
        (w, c)
    }

    /// `DerivedFunctionality::Formula_ResistanceMind` (0x0079D000) reads each attribute's total through slot +0xc (GetTotal,
    /// 0x0079D036, 0x0079D06E, 0x0079D0A6): MAG 8 + 4 counts as 12, so the share is 1, and so do WIL's and CUN's modifiers.
    #[test]
    fn formula_resistance_mind_0x0079d000_reads_the_attributes_totals() {
        let (mut w, c) = resistance_mind_world(8.0, 10.0, 10.0);
        restore_property(&mut w, c, 4, 8.0, 4.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 1.0);
        restore_property(&mut w, c, 3, 6.0, 6.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 2.0);
        restore_property(&mut w, c, 5, 20.0, -8.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 3.0);
    }

    /// `DerivedFunctionality::Formula_ResistanceMind` (0x0079D000): ((WIL - 10) + (MAG - 10) + CUN - 10) * 0.5
    /// (0x0079D0B1-0x0079D0D4): all at 10 share 0, each point above 10 in any one adds 0.5, MAG 12, WIL 14, CUN 16 share 6.
    #[test]
    fn formula_resistance_mind_0x0079d000_halves_the_three_attributes_less_ten() {
        for (magic, willpower, cunning, share) in [
            (10.0, 10.0, 10.0, 0.0),
            (12.0, 10.0, 10.0, 1.0),
            (10.0, 12.0, 10.0, 1.0),
            (10.0, 10.0, 12.0, 1.0),
            (12.0, 14.0, 16.0, 6.0),
        ] {
            let (w, c) = resistance_mind_world(magic, willpower, cunning);
            assert_eq!(
                property_total(&w, c, TOTAL_PROPERTY),
                share,
                "MAG {magic} WIL {willpower} CUN {cunning}"
            );
        }
    }

    /// `DerivedFunctionality::Formula_ResistanceMind` (0x0079D000) is neither floored nor kept above 0: all three at 4 share
    /// -9, and an odd sum keeps its half (MAG 11 shares 0.5; MAG 11, WIL 9, CUN 9 shares -0.5).
    #[test]
    fn formula_resistance_mind_0x0079d000_is_not_floored_or_bounded_below() {
        for (magic, willpower, cunning, share) in
            [(4.0, 4.0, 4.0, -9.0), (11.0, 10.0, 10.0, 0.5), (11.0, 9.0, 9.0, -0.5)]
        {
            let (w, c) = resistance_mind_world(magic, willpower, cunning);
            assert_eq!(
                property_total(&w, c, TOTAL_PROPERTY),
                share,
                "MAG {magic} WIL {willpower} CUN {cunning}"
            );
        }
    }

    /// `DerivedFunctionality::Formula_ResistanceMind` (0x0079D000) keeps the sum on the x87 stack against the double 10.0
    /// (0x0079D0B4-0x0079D0CA) and rounds it to a float once, at the store (0x0079D0CC): WIL 2^-30 survives WIL - 10, which a
    /// float would round to -10, so MAG 10, CUN 20 leave 2^-30 and share 2^-31, not 0.
    #[test]
    fn formula_resistance_mind_0x0079d000_rounds_the_sum_once_before_halving() {
        let willpower = 2.0_f32.powi(-30);
        let (w, c) = resistance_mind_world(10.0, willpower, 20.0);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 2.0_f32.powi(-31));
    }

    /// `DerivedFunctionality::Formula_ResistanceMind` (0x0079D000) on a creature holding no CUN (no slot 5 in its array,
    /// 0x0079D07B-0x0079D094) reads CUN as 0 (FLDZ at 0x0079D0AA), not 10: with MAG and WIL at 10 it shares -5.
    #[test]
    fn formula_resistance_mind_0x0079d000_reads_a_missing_attribute_as_zero() {
        let mut table = rows();
        table.remove(&5);
        table.insert(
            TOTAL_PROPERTY,
            Row {
                kind: Kind::Attribute,
                min: -1000.0,
                max: 1000.0,
                link: 8,
                regen: 0,
                regen_combat: 0,
            },
        );
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(table));
        restore_property(&mut w, c, 4, 10.0, 0.0, None);
        restore_property(&mut w, c, 3, 10.0, 0.0, None);
        restore_property(&mut w, c, 5, 31.0, 0.0, None);
        restore_property(&mut w, c, TOTAL_PROPERTY, 20.0, 0.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 15.0);
    }

    /// `DerivedFunctionality::Formula_ResistanceMind` (0x0079D000) as EngineLink 8, through Evaluate (0x0079C5B0) into the
    /// attribute's GetTotal (0x0079C760): its share is added to the property's base and modifier (6 + 3 + 2 = 11), and the
    /// sum is then clamped to the row's Max (0x0079C2D0).
    #[test]
    fn formula_resistance_mind_0x0079d000_adds_to_the_linked_total_before_its_clamp() {
        let (mut w, c) = resistance_mind_world(12.0, 14.0, 16.0);
        restore_property(&mut w, c, TOTAL_PROPERTY, 3.0, 2.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 11.0);
        let (mut w, c) = total_world(Kind::Attribute, 0.0, 8.0, 8);
        restore_property(&mut w, c, TOTAL_PROPERTY, 3.0, 2.0, None);
        restore_property(&mut w, c, 4, 12.0, 0.0, None);
        restore_property(&mut w, c, 3, 14.0, 0.0, None);
        restore_property(&mut w, c, 5, 16.0, 0.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 8.0);
    }

    /// Fixture: `TOTAL_PROPERTY` linked to `Formula_ResistancePhysical` (EngineLink 9), down to -1000 so a negative share
    /// shows, its base 0, and STR (1), CON (6) and DEX (2) at the totals given, each as a base with no modifier.
    fn resistance_physical_world(strength: f32, constitution: f32, dexterity: f32) -> (World, u32) {
        let (mut w, c) = total_world(Kind::Attribute, -1000.0, 1000.0, 9);
        restore_property(&mut w, c, TOTAL_PROPERTY, 0.0, 0.0, None);
        restore_property(&mut w, c, 1, strength, 0.0, None);
        restore_property(&mut w, c, 6, constitution, 0.0, None);
        restore_property(&mut w, c, 2, dexterity, 0.0, None);
        (w, c)
    }

    /// `DerivedFunctionality::Formula_ResistancePhysical` (0x0079D0F0) reads each attribute's total through slot +0xc
    /// (GetTotal, 0x0079D126, 0x0079D15E, 0x0079D196): STR 8 + 4 counts as 12, so the share is 1, and so do CON's and DEX's
    /// modifiers.
    #[test]
    fn formula_resistance_physical_0x0079d0f0_reads_the_attributes_totals() {
        let (mut w, c) = resistance_physical_world(8.0, 10.0, 10.0);
        restore_property(&mut w, c, 1, 8.0, 4.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 1.0);
        restore_property(&mut w, c, 6, 6.0, 6.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 2.0);
        restore_property(&mut w, c, 2, 20.0, -8.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 3.0);
    }

    /// `DerivedFunctionality::Formula_ResistancePhysical` (0x0079D0F0): ((CON - 10) + (STR - 10) + (DEX - 10)) * 0.5
    /// (0x0079D1A1-0x0079D1C2): all at 10 share 0, each point above 10 in any one adds 0.5, STR 12, CON 14, DEX 16 share 6.
    #[test]
    fn formula_resistance_physical_0x0079d0f0_halves_the_three_attributes_less_ten() {
        for (strength, constitution, dexterity, share) in [
            (10.0, 10.0, 10.0, 0.0),
            (12.0, 10.0, 10.0, 1.0),
            (10.0, 12.0, 10.0, 1.0),
            (10.0, 10.0, 12.0, 1.0),
            (12.0, 14.0, 16.0, 6.0),
        ] {
            let (w, c) = resistance_physical_world(strength, constitution, dexterity);
            assert_eq!(
                property_total(&w, c, TOTAL_PROPERTY),
                share,
                "STR {strength} CON {constitution} DEX {dexterity}"
            );
        }
    }

    /// `DerivedFunctionality::Formula_ResistancePhysical` (0x0079D0F0) is neither floored nor kept above 0: all three at 4
    /// share -9, and an odd sum keeps its half (STR 11 shares 0.5; STR 11, CON 9, DEX 9 shares -0.5).
    #[test]
    fn formula_resistance_physical_0x0079d0f0_is_not_floored_or_bounded_below() {
        for (strength, constitution, dexterity, share) in
            [(4.0, 4.0, 4.0, -9.0), (11.0, 10.0, 10.0, 0.5), (11.0, 9.0, 9.0, -0.5)]
        {
            let (w, c) = resistance_physical_world(strength, constitution, dexterity);
            assert_eq!(
                property_total(&w, c, TOTAL_PROPERTY),
                share,
                "STR {strength} CON {constitution} DEX {dexterity}"
            );
        }
    }

    /// `DerivedFunctionality::Formula_ResistancePhysical` (0x0079D0F0) keeps the sum on the x87 stack against the double 10.0
    /// (0x0079D1A4-0x0079D1B8) and rounds it to a float once, at the store (0x0079D1BA): CON 2^-30 survives CON - 10, which a
    /// float would round to -10, so STR 10, DEX 20 leave 2^-30 and share 2^-31, not 0.
    #[test]
    fn formula_resistance_physical_0x0079d0f0_rounds_the_sum_once_before_halving() {
        let constitution = 2.0_f32.powi(-30);
        let (w, c) = resistance_physical_world(10.0, constitution, 20.0);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 2.0_f32.powi(-31));
    }

    /// `DerivedFunctionality::Formula_ResistancePhysical` (0x0079D0F0) on a creature holding no DEX (no slot 2 in its array,
    /// 0x0079D16B-0x0079D184) reads DEX as 0 (FLDZ at 0x0079D19A), not 10: with STR and CON at 10 it shares -5.
    #[test]
    fn formula_resistance_physical_0x0079d0f0_reads_a_missing_attribute_as_zero() {
        let mut table = rows();
        table.remove(&2);
        table.insert(
            TOTAL_PROPERTY,
            Row {
                kind: Kind::Attribute,
                min: -1000.0,
                max: 1000.0,
                link: 9,
                regen: 0,
                regen_combat: 0,
            },
        );
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(table));
        restore_property(&mut w, c, 1, 10.0, 0.0, None);
        restore_property(&mut w, c, 6, 10.0, 0.0, None);
        restore_property(&mut w, c, 2, 31.0, 0.0, None);
        restore_property(&mut w, c, TOTAL_PROPERTY, 20.0, 0.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 15.0);
    }

    /// `DerivedFunctionality::Formula_ResistancePhysical` (0x0079D0F0) as EngineLink 9, through Evaluate (0x0079C5B0) into the
    /// attribute's GetTotal (0x0079C760): its share is added to the property's base and modifier (6 + 3 + 2 = 11), and the
    /// sum is then clamped to the row's Max (0x0079C2D0).
    #[test]
    fn formula_resistance_physical_0x0079d0f0_adds_to_the_linked_total_before_its_clamp() {
        let (mut w, c) = resistance_physical_world(12.0, 14.0, 16.0);
        restore_property(&mut w, c, TOTAL_PROPERTY, 3.0, 2.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 11.0);
        let (mut w, c) = total_world(Kind::Attribute, 0.0, 8.0, 9);
        restore_property(&mut w, c, TOTAL_PROPERTY, 3.0, 2.0, None);
        restore_property(&mut w, c, 1, 12.0, 0.0, None);
        restore_property(&mut w, c, 6, 14.0, 0.0, None);
        restore_property(&mut w, c, 2, 16.0, 0.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 8.0);
    }

    /// `DerivedFunctionality::Formula_SpellPower` (0x0079CDF0): MAG's (property 4) total less 10 (FSUB at 0x0079CE83), read
    /// of its total, base plus modifier, and not floored: MAG 14 + 2 shares 6, MAG 10.25 shares 0.25.
    #[test]
    fn formula_spell_power_0x0079cdf0_shares_mag_total_less_ten() {
        let (mut w, c) = total_world(Kind::Attribute, 0.0, 1000.0, 5);
        restore_property(&mut w, c, TOTAL_PROPERTY, 4.0, 0.0, None);
        restore_property(&mut w, c, 4, 14.0, 2.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 10.0);
        restore_property(&mut w, c, 4, 10.25, 0.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 4.25);
    }

    /// `DerivedFunctionality::Formula_SpellPower` (0x0079CDF0) with MAG at 10 or below: total - 10 is not above 0 (FCOM at
    /// 0x0079CE3A, JP at 0x0079CE43), so the share is the 0 of FLDZ (0x0079CE38), never a negative share.
    #[test]
    fn formula_spell_power_0x0079cdf0_shares_nothing_at_or_below_mag_ten() {
        let (mut w, c) = total_world(Kind::Attribute, 0.0, 1000.0, 5);
        restore_property(&mut w, c, TOTAL_PROPERTY, 4.0, 0.0, None);
        for (base, modifier) in [(10.0, 0.0), (2.0, 0.0), (15.0, -8.0)] {
            restore_property(&mut w, c, 4, base, modifier, None);
            assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 4.0, "MAG {base} + {modifier}");
        }
    }

    /// `DerivedFunctionality::Formula_SpellPower` (0x0079CDF0) on a creature holding no MAG (no slot 4 in its array,
    /// 0x0079CDF9-0x0079CE12) reads MAG as 0 (FLDZ at 0x0079CE28), so it shares 0.
    #[test]
    fn formula_spell_power_0x0079cdf0_shares_nothing_without_mag() {
        let mut table = rows();
        table.remove(&4);
        table.insert(
            TOTAL_PROPERTY,
            Row {
                kind: Kind::Attribute,
                min: 0.0,
                max: 1000.0,
                link: 5,
                regen: 0,
                regen_combat: 0,
            },
        );
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(table));
        restore_property(&mut w, c, 4, 30.0, 0.0, None);
        restore_property(&mut w, c, TOTAL_PROPERTY, 4.0, 0.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 4.0);
    }

    /// `DerivedFunctionality::Formula_Health` (0x0079CEA0): CON's (property 6) total less 10 (FSUB at 0x0079CF33), times 5
    /// (FMUL at 0x0079CF41), read of its total and not floored: CON 12 + 3 shares 25, CON 10.5 shares 2.5.
    #[test]
    fn formula_health_0x0079cea0_shares_con_less_ten_times_five() {
        let (mut w, c) = total_world(Kind::Attribute, 0.0, 1000.0, 6);
        restore_property(&mut w, c, TOTAL_PROPERTY, 4.0, 0.0, None);
        restore_property(&mut w, c, 6, 12.0, 3.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 29.0);
        restore_property(&mut w, c, 6, 10.5, 0.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 6.5);
    }

    /// `DerivedFunctionality::Formula_Health` (0x0079CEA0) with CON at 10 or below: total - 10 is not above 0 (FCOM at
    /// 0x0079CEEA, JP at 0x0079CEF3), so the share is 0 times 5, never a negative share lowering the total.
    #[test]
    fn formula_health_0x0079cea0_shares_nothing_at_or_below_con_ten() {
        let (mut w, c) = total_world(Kind::Attribute, 0.0, 1000.0, 6);
        restore_property(&mut w, c, TOTAL_PROPERTY, 4.0, 0.0, None);
        for (base, modifier) in [(10.0, 0.0), (1.0, 0.0), (14.0, -6.0)] {
            restore_property(&mut w, c, 6, base, modifier, None);
            assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 4.0, "CON {base} + {modifier}");
        }
    }

    /// `DerivedFunctionality::Formula_Health` (0x0079CEA0) on a creature holding no CON (no slot 6 in its array,
    /// 0x0079CEA9-0x0079CEC2) reads CON as 0 (FLDZ at 0x0079CED8), so it shares 0.
    #[test]
    fn formula_health_0x0079cea0_shares_nothing_without_con() {
        let mut table = rows();
        table.remove(&6);
        table.insert(
            TOTAL_PROPERTY,
            Row {
                kind: Kind::Attribute,
                min: 0.0,
                max: 1000.0,
                link: 6,
                regen: 0,
                regen_combat: 0,
            },
        );
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(table));
        restore_property(&mut w, c, 6, 30.0, 0.0, None);
        restore_property(&mut w, c, TOTAL_PROPERTY, 4.0, 0.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 4.0);
    }

    /// `DerivedFunctionality::Formula_ManaStamina` (0x0079CF50): WIL's (property 3) total less 10 (FSUB at 0x0079CFE3),
    /// times 5 (FMUL at 0x0079CFF1), read of its total and not floored: WIL 13 + 1 shares 20, WIL 10.25 shares 1.25.
    #[test]
    fn formula_mana_stamina_0x0079cf50_shares_wil_less_ten_times_five() {
        let (mut w, c) = total_world(Kind::Attribute, 0.0, 1000.0, 7);
        restore_property(&mut w, c, TOTAL_PROPERTY, 4.0, 0.0, None);
        restore_property(&mut w, c, 3, 13.0, 1.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 24.0);
        restore_property(&mut w, c, 3, 10.25, 0.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 5.25);
    }

    /// `DerivedFunctionality::Formula_ManaStamina` (0x0079CF50) with WIL at 10 or below: total - 10 is not above 0 (FCOM at
    /// 0x0079CF9A, JP at 0x0079CFA3), so the share is 0 times 5, never a negative share lowering the total.
    #[test]
    fn formula_mana_stamina_0x0079cf50_shares_nothing_at_or_below_wil_ten() {
        let (mut w, c) = total_world(Kind::Attribute, 0.0, 1000.0, 7);
        restore_property(&mut w, c, TOTAL_PROPERTY, 4.0, 0.0, None);
        for (base, modifier) in [(10.0, 0.0), (5.0, 0.0), (13.0, -7.0)] {
            restore_property(&mut w, c, 3, base, modifier, None);
            assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 4.0, "WIL {base} + {modifier}");
        }
    }

    /// `DerivedFunctionality::Formula_ManaStamina` (0x0079CF50) on a creature holding no WIL (no slot 3 in its array,
    /// 0x0079CF59-0x0079CF72) reads WIL as 0 (FLDZ at 0x0079CF88), so it shares 0.
    #[test]
    fn formula_mana_stamina_0x0079cf50_shares_nothing_without_wil() {
        let mut table = rows();
        table.remove(&3);
        table.insert(
            TOTAL_PROPERTY,
            Row {
                kind: Kind::Attribute,
                min: 0.0,
                max: 1000.0,
                link: 7,
                regen: 0,
                regen_combat: 0,
            },
        );
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(table));
        restore_property(&mut w, c, 3, 30.0, 0.0, None);
        restore_property(&mut w, c, TOTAL_PROPERTY, 4.0, 0.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 4.0);
    }

    /// `DerivedFunctionality::Formula_Defense` (0x0079CC90) on a creature holding no DEX (no slot 2 in its array,
    /// 0x0079CC99-0x0079CCB2) reads DEX as 0 (FLDZ at 0x0079CCC8), so it shares 0.
    #[test]
    fn formula_defense_0x0079cc90_shares_nothing_without_dex() {
        let mut table = rows();
        table.remove(&2);
        table.insert(
            TOTAL_PROPERTY,
            Row {
                kind: Kind::Attribute,
                min: 0.0,
                max: 1000.0,
                link: 2,
                regen: 0,
                regen_combat: 0,
            },
        );
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(table));
        restore_property(&mut w, c, 2, 30.0, 0.0, None);
        restore_property(&mut w, c, TOTAL_PROPERTY, 4.0, 0.0, None);
        assert_eq!(property_total(&w, c, TOTAL_PROPERTY), 4.0);
    }

    /// Fixture: rows() with `property` a depletable of no engine link and the given limits, and a creature.
    fn depletable_world(property: i32, min: f32, max: f32) -> (Rows, World, u32) {
        let mut rows = rows();
        rows.insert(
            property,
            Row {
                kind: Kind::Depletable,
                min,
                max,
                link: 0,
                regen: 0,
                regen_combat: 0,
            },
        );
        let mut w = World::default();
        let c = creature(&mut w);
        (rows, w, c)
    }

    /// `CreaturePropertyDepletable::SetBase` (0x0079C860) through `CreaturePropertySimple::SetBase` (FSTP +0x4C at
    /// 0x0079C6B4): the base is stored as given, past the Max too; the total alone is clamped.
    #[test]
    fn set_base_0x0079c860_stores_the_base_unclamped() {
        let (rows, mut w, c) = depletable_world(TOTAL_PROPERTY, 0.0, 30.0);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, BASE, 50.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, BASE), 50.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, TOTAL), 30.0);
    }

    /// `CreaturePropertyDepletable::SetBase` (0x0079C860) writes the base alone: the modifier (+0x54) held stays, and the
    /// total is the new base plus it.
    #[test]
    fn set_base_0x0079c860_keeps_the_modifier() {
        let (rows, mut w, c) = depletable_world(TOTAL_PROPERTY, 0.0, 100.0);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, MODIFIER, 4.0);
        set(&rows, o, TOTAL_PROPERTY, BASE, 10.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, MODIFIER), 4.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, TOTAL), 14.0);
    }

    /// `CreaturePropertyDepletable::SetBase` (0x0079C860) then sets the current again (slot +0x2C with +0x5C, 0x0079C86F to
    /// 0x0079C87D): a current above the new, lower total is pulled down to it.
    #[test]
    fn set_base_0x0079c860_pulls_the_current_down_to_a_lowered_total() {
        let (rows, mut w, c) = depletable_world(TOTAL_PROPERTY, 0.0, 100.0);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, BASE, 20.0);
        set(&rows, o, TOTAL_PROPERTY, CURRENT, 18.0);
        set(&rows, o, TOTAL_PROPERTY, BASE, 12.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, CURRENT), 12.0);
    }

    /// `CreaturePropertyDepletable::SetCurrent` (0x0079C8D0), as SetBase (0x0079C860) calls it, only holds the current within
    /// the total: a raised total leaves it where it was.
    #[test]
    fn set_base_0x0079c860_leaves_the_current_under_a_raised_total() {
        let (rows, mut w, c) = depletable_world(TOTAL_PROPERTY, 0.0, 100.0);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, BASE, 20.0);
        set(&rows, o, TOTAL_PROPERTY, CURRENT, 15.0);
        set(&rows, o, TOTAL_PROPERTY, BASE, 25.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, CURRENT), 15.0);
    }

    /// `CreaturePropertyDepletable::SetBase` (0x0079C860) passes +0x5C, which holds the template load's default where nothing
    /// set the current (`ResetToDefaults` 0x00795C10), to SetCurrent: an immortal's health of default 0 (Min 0) is raised to
    /// the minimum +0x78 of 1, and a mortal's stays 0.
    #[test]
    fn set_base_0x0079c860_clamps_a_current_nothing_stored() {
        let health = crate::game::combat::HEALTH;
        let (rows, mut w, c) = depletable_world(health, 0.0, 100.0);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, health, BASE, 50.0);
        assert_eq!(get(&rows, o, health, CURRENT), 0.0);
        let c = creature(&mut w);
        let o = w.get_mut(c).unwrap();
        o.state.insert(crate::world::creature::immortal::HEALTH_MINIMUM, 1);
        set(&rows, o, health, BASE, 50.0);
        assert_eq!(get(&rows, o, health, CURRENT), 1.0);
    }

    /// `CreaturePropertyDepletable::SetCurrent` (0x0079C8D0) is `Math::Clamp` (0x0079C2D0) with the total as the Max and
    /// +0x78 as the Min: a total below the minimum answers the total. A base of -5 (row Min -10) takes a current of 3, and the
    /// default 0 nothing stored, to -5, not 0; an immortal's health at a total of 0 takes 0, not its minimum of 1.
    #[test]
    fn set_base_0x0079c860_takes_a_total_below_the_minimum_as_the_current() {
        let (rows, mut w, c) = depletable_world(TOTAL_PROPERTY, -10.0, 100.0);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, BASE, 5.0);
        set(&rows, o, TOTAL_PROPERTY, CURRENT, 3.0);
        set(&rows, o, TOTAL_PROPERTY, BASE, -5.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, CURRENT), -5.0);
        let c = creature(&mut w);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, BASE, -5.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, CURRENT), -5.0);
        let health = crate::game::combat::HEALTH;
        let (rows, mut w, c) = depletable_world(health, 0.0, 100.0);
        let o = w.get_mut(c).unwrap();
        o.state.insert(crate::world::creature::immortal::HEALTH_MINIMUM, 1);
        set(&rows, o, health, BASE, 10.0);
        set(&rows, o, health, CURRENT, 5.0);
        set(&rows, o, health, BASE, 0.0);
        assert_eq!(get(&rows, o, health, CURRENT), 0.0);
    }

    /// `CreaturePropertyDepletable::SetModifier` (0x0079C890, FSTP +0x54 at 0x0079C899): the value replaces the modifier,
    /// not added to it and not clamped, past the Max too; the total alone is clamped.
    #[test]
    fn set_modifier_0x0079c890_replaces_the_modifier_unclamped() {
        let (rows, mut w, c) = depletable_world(TOTAL_PROPERTY, 0.0, 30.0);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, BASE, 10.0);
        set(&rows, o, TOTAL_PROPERTY, MODIFIER, 5.0);
        set(&rows, o, TOTAL_PROPERTY, MODIFIER, 50.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, MODIFIER), 50.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, TOTAL), 30.0);
        set(&rows, o, TOTAL_PROPERTY, MODIFIER, 3.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, MODIFIER), 3.0);
    }

    /// `CreaturePropertyDepletable::SetModifier` (0x0079C890) writes +0x54 alone: the base stays, and the total is it plus
    /// the new modifier.
    #[test]
    fn set_modifier_0x0079c890_keeps_the_base() {
        let (rows, mut w, c) = depletable_world(TOTAL_PROPERTY, 0.0, 100.0);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, BASE, 10.0);
        set(&rows, o, TOTAL_PROPERTY, MODIFIER, 7.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, BASE), 10.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, TOTAL), 17.0);
    }

    /// `CreaturePropertyDepletable::SetModifier` (0x0079C890) then sets the current again (slot +0x2C with +0x5C,
    /// 0x0079C89C to 0x0079C8A3): a modifier lowering the total under the current pulls the current down to it.
    #[test]
    fn set_modifier_0x0079c890_pulls_the_current_down_to_a_lowered_total() {
        let (rows, mut w, c) = depletable_world(TOTAL_PROPERTY, 0.0, 100.0);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, BASE, 20.0);
        set(&rows, o, TOTAL_PROPERTY, MODIFIER, 10.0);
        set(&rows, o, TOTAL_PROPERTY, CURRENT, 28.0);
        set(&rows, o, TOTAL_PROPERTY, MODIFIER, -5.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, CURRENT), 15.0);
    }

    /// `CreaturePropertyDepletable::SetCurrent` (0x0079C8D0), as SetModifier (0x0079C890) calls it, does not raise the
    /// current: a raised total leaves it where it was.
    #[test]
    fn set_modifier_0x0079c890_leaves_the_current_under_a_raised_total() {
        let (rows, mut w, c) = depletable_world(TOTAL_PROPERTY, 0.0, 100.0);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, BASE, 20.0);
        set(&rows, o, TOTAL_PROPERTY, CURRENT, 12.0);
        set(&rows, o, TOTAL_PROPERTY, MODIFIER, 30.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, CURRENT), 12.0);
    }

    /// `CreaturePropertyDepletable::SetModifier` (0x0079C890) passes +0x5C, the template load's default where nothing set
    /// the current, to SetCurrent: an immortal's health of default 0 (Min 0) is raised to the minimum +0x78 of 1, and a
    /// mortal's stays 0.
    #[test]
    fn set_modifier_0x0079c890_clamps_a_current_nothing_stored() {
        let health = crate::game::combat::HEALTH;
        let (rows, mut w, c) = depletable_world(health, 0.0, 100.0);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, health, MODIFIER, 40.0);
        assert_eq!(get(&rows, o, health, CURRENT), 0.0);
        let c = creature(&mut w);
        let o = w.get_mut(c).unwrap();
        o.state.insert(crate::world::creature::immortal::HEALTH_MINIMUM, 1);
        set(&rows, o, health, MODIFIER, 40.0);
        assert_eq!(get(&rows, o, health, CURRENT), 1.0);
    }

    /// `CreaturePropertyDepletable::SetCurrent` (0x0079C8D0) is `Math::Clamp` (0x0079C2D0) with the total as the Max over
    /// +0x78 as the Min: a modifier taking the total to -4 (row Min -10) makes the current -4, not 0.
    #[test]
    fn set_modifier_0x0079c890_takes_a_total_below_the_minimum_as_the_current() {
        let (rows, mut w, c) = depletable_world(TOTAL_PROPERTY, -10.0, 100.0);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, BASE, 6.0);
        set(&rows, o, TOTAL_PROPERTY, CURRENT, 3.0);
        set(&rows, o, TOTAL_PROPERTY, MODIFIER, -10.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, TOTAL), -4.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, CURRENT), -4.0);
    }

    /// `CreaturePropertyDepletable::AddModifier` (0x0079C8B0, FADD +0x54 at 0x0079C8B6, FSTP at 0x0079C8BD): the value is
    /// added to the modifier held, not clamped, past the Max too; the total alone is clamped.
    #[test]
    fn add_modifier_0x0079c8b0_adds_to_the_modifier_unclamped() {
        let (rows, mut w, c) = depletable_world(TOTAL_PROPERTY, 0.0, 30.0);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, BASE, 10.0);
        update(&rows, o, TOTAL_PROPERTY, MODIFIER, 5.0);
        update(&rows, o, TOTAL_PROPERTY, MODIFIER, 5.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, MODIFIER), 10.0);
        update(&rows, o, TOTAL_PROPERTY, MODIFIER, 40.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, MODIFIER), 50.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, TOTAL), 30.0);
    }

    /// `CreaturePropertyDepletable::AddModifier` (0x0079C8B0) on a modifier nothing set: +0x54 holds 0, so the first add
    /// makes the modifier the value.
    #[test]
    fn add_modifier_0x0079c8b0_adds_to_zero_where_nothing_was_set() {
        let (rows, mut w, c) = depletable_world(TOTAL_PROPERTY, 0.0, 100.0);
        let o = w.get_mut(c).unwrap();
        update(&rows, o, TOTAL_PROPERTY, MODIFIER, 6.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, MODIFIER), 6.0);
    }

    /// `CreaturePropertyDepletable::AddModifier` (0x0079C8B0) writes +0x54 alone: the base stays, and the total is it plus
    /// the new modifier.
    #[test]
    fn add_modifier_0x0079c8b0_keeps_the_base() {
        let (rows, mut w, c) = depletable_world(TOTAL_PROPERTY, 0.0, 100.0);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, BASE, 10.0);
        set(&rows, o, TOTAL_PROPERTY, MODIFIER, 2.0);
        update(&rows, o, TOTAL_PROPERTY, MODIFIER, 5.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, BASE), 10.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, TOTAL), 17.0);
    }

    /// `CreaturePropertyDepletable::AddModifier` (0x0079C8B0) then sets the current again (slot +0x2C with +0x5C,
    /// 0x0079C8C0 to 0x0079C8C6): a negative add lowering the total under the current pulls the current down to it.
    #[test]
    fn add_modifier_0x0079c8b0_pulls_the_current_down_to_a_lowered_total() {
        let (rows, mut w, c) = depletable_world(TOTAL_PROPERTY, 0.0, 100.0);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, BASE, 20.0);
        set(&rows, o, TOTAL_PROPERTY, MODIFIER, 10.0);
        set(&rows, o, TOTAL_PROPERTY, CURRENT, 28.0);
        update(&rows, o, TOTAL_PROPERTY, MODIFIER, -15.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, CURRENT), 15.0);
    }

    /// `CreaturePropertyDepletable::SetCurrent` (0x0079C8D0), as AddModifier (0x0079C8B0) calls it, does not raise the
    /// current: a raised total leaves it where it was.
    #[test]
    fn add_modifier_0x0079c8b0_leaves_the_current_under_a_raised_total() {
        let (rows, mut w, c) = depletable_world(TOTAL_PROPERTY, 0.0, 100.0);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, BASE, 20.0);
        set(&rows, o, TOTAL_PROPERTY, CURRENT, 12.0);
        update(&rows, o, TOTAL_PROPERTY, MODIFIER, 30.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, CURRENT), 12.0);
    }

    /// `CreaturePropertyDepletable::AddModifier` (0x0079C8B0) passes +0x5C, the template load's default where nothing set
    /// the current, to SetCurrent: an immortal's health of default 0 (Min 0) is raised to the minimum +0x78 of 1, and a
    /// mortal's stays 0.
    #[test]
    fn add_modifier_0x0079c8b0_clamps_a_current_nothing_stored() {
        let health = crate::game::combat::HEALTH;
        let (rows, mut w, c) = depletable_world(health, 0.0, 100.0);
        let o = w.get_mut(c).unwrap();
        update(&rows, o, health, MODIFIER, 40.0);
        assert_eq!(get(&rows, o, health, CURRENT), 0.0);
        let c = creature(&mut w);
        let o = w.get_mut(c).unwrap();
        o.state.insert(crate::world::creature::immortal::HEALTH_MINIMUM, 1);
        update(&rows, o, health, MODIFIER, 40.0);
        assert_eq!(get(&rows, o, health, CURRENT), 1.0);
    }

    /// `CreaturePropertyDepletable::SetCurrent` (0x0079C8D0) is `Math::Clamp` (0x0079C2D0) with the total as the Max over
    /// +0x78 as the Min: an add taking the total to -4 (row Min -10) makes the current -4, not 0.
    #[test]
    fn add_modifier_0x0079c8b0_takes_a_total_below_the_minimum_as_the_current() {
        let (rows, mut w, c) = depletable_world(TOTAL_PROPERTY, -10.0, 100.0);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, BASE, 6.0);
        set(&rows, o, TOTAL_PROPERTY, CURRENT, 3.0);
        update(&rows, o, TOTAL_PROPERTY, MODIFIER, -10.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, TOTAL), -4.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, CURRENT), -4.0);
    }

    /// Fixture: a creature of `depletable_world` with `TOTAL_PROPERTY`'s base at 20 (total 20, Max 100), and its rows.
    fn current_of_twenty_world() -> (Rows, World, u32) {
        let (rows, mut w, c) = depletable_world(TOTAL_PROPERTY, 0.0, 100.0);
        set(&rows, w.get_mut(c).unwrap(), TOTAL_PROPERTY, BASE, 20.0);
        (rows, w, c)
    }

    /// `CreaturePropertyDepletable::SetCurrent` (0x0079C8D0): a value between the minimum and the total is stored as given
    /// (FSTP +0x5C at 0x0079C8F4).
    #[test]
    fn set_current_0x0079c8d0_stores_a_value_within_the_range() {
        let (rows, mut w, c) = current_of_twenty_world();
        let o = w.get_mut(c).unwrap();
        for value in [0.0, 7.5, 20.0] {
            set(&rows, o, TOTAL_PROPERTY, CURRENT, value);
            assert_eq!(get(&rows, o, TOTAL_PROPERTY, CURRENT), value);
        }
    }

    /// `CreaturePropertyDepletable::SetCurrent` (0x0079C8D0): `Math::Clamp` (0x0079C2D0) with the total (slot +0xC) as its
    /// Max: a value above it is stored as the total.
    #[test]
    fn set_current_0x0079c8d0_holds_the_value_at_the_total() {
        let (rows, mut w, c) = current_of_twenty_world();
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, CURRENT, 35.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, CURRENT), 20.0);
    }

    /// `CreaturePropertyDepletable::SetCurrent` (0x0079C8D0): +0x78 (0 for a mortal) is the clamp's Min, so a negative
    /// value is stored as 0.
    #[test]
    fn set_current_0x0079c8d0_holds_the_value_at_the_minimum() {
        let (rows, mut w, c) = current_of_twenty_world();
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, CURRENT, -8.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, CURRENT), 0.0);
    }

    /// `CreaturePropertyDepletable::SetCurrent` (0x0079C8D0) on an immortal's health: `Engine_SetImmortal` (0x006AD130) makes
    /// +0x78 1, so a value of 0 or less is stored as 1; a mortal's 0 stays 0.
    #[test]
    fn set_current_0x0079c8d0_holds_an_immortals_health_at_one() {
        let health = crate::game::combat::HEALTH;
        let (rows, mut w, c) = depletable_world(health, 0.0, 100.0);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, health, BASE, 50.0);
        set(&rows, o, health, CURRENT, 0.0);
        assert_eq!(get(&rows, o, health, CURRENT), 0.0);
        o.state.insert(crate::world::creature::immortal::HEALTH_MINIMUM, 1);
        for value in [0.0, -30.0] {
            set(&rows, o, health, CURRENT, value);
            assert_eq!(get(&rows, o, health, CURRENT), 1.0, "value {value}");
        }
    }

    /// `Math::Clamp` (0x0079C2D0) with the total under the minimum answers the total (the Max): an immortal's health of total
    /// 0 takes 0, not 1, and a total of -4 (row Min -10) takes -4, not 0.
    #[test]
    fn set_current_0x0079c8d0_takes_a_total_below_the_minimum() {
        let health = crate::game::combat::HEALTH;
        let (rows, mut w, c) = depletable_world(health, 0.0, 100.0);
        let o = w.get_mut(c).unwrap();
        o.state.insert(crate::world::creature::immortal::HEALTH_MINIMUM, 1);
        set(&rows, o, health, BASE, 0.0);
        set(&rows, o, health, CURRENT, 5.0);
        assert_eq!(get(&rows, o, health, CURRENT), 0.0);
        let (rows, mut w, c) = depletable_world(TOTAL_PROPERTY, -10.0, 100.0);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, BASE, -4.0);
        set(&rows, o, TOTAL_PROPERTY, CURRENT, 3.0);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, CURRENT), -4.0);
    }

    /// `Math::Clamp` (0x0079C2D0) on a NaN value: the unordered compare with the Min takes the Min (JP at 0x0079C2DF), which
    /// is below the total, so the current is the minimum +0x78.
    #[test]
    fn set_current_0x0079c8d0_stores_the_minimum_for_a_nan() {
        let (rows, mut w, c) = current_of_twenty_world();
        let o = w.get_mut(c).unwrap();
        set(&rows, o, TOTAL_PROPERTY, CURRENT, f32::NAN);
        assert_eq!(get(&rows, o, TOTAL_PROPERTY, CURRENT), 0.0);
    }

    /// `CreaturePropertyDepletable::SetCurrent` (0x0079C8D0) caps the value at the whole `GetTotal` (0x0079C760): base 20
    /// plus modifier 5 plus `Formula_Health`'s share of CON 14, (14 - 10) * 5 = 20, so 45; past the row's Max of 40, 40.
    #[test]
    fn set_current_0x0079c8d0_caps_at_the_total_with_modifier_and_share() {
        let health = crate::game::combat::HEALTH;
        for (max, current) in [(1000.0, 45.0), (40.0, 40.0)] {
            let mut rows = rows();
            rows.insert(
                health,
                Row {
                    kind: Kind::Depletable,
                    min: 0.0,
                    max,
                    link: 6,
                    regen: 0,
                    regen_combat: 0,
                },
            );
            let mut w = World::default();
            let c = creature(&mut w);
            let o = w.get_mut(c).unwrap();
            set(&rows, o, 6, BASE, 14.0);
            set(&rows, o, health, BASE, 20.0);
            set(&rows, o, health, MODIFIER, 5.0);
            set(&rows, o, health, CURRENT, 100.0);
            assert_eq!(get(&rows, o, health, CURRENT), current, "Max {max}");
        }
    }

    /// Fixture: rows()'s attribute with no engine link, Min 0 and Max 1000.
    const PLAIN_ATTRIBUTE: i32 = 3;

    /// A creature of [`set_current_world`] with [`PLAIN_ATTRIBUTE`]'s base at 10.
    fn attribute_at_10() -> (World, u32) {
        let (mut w, _, _) = set_current_world();
        let c = creature(&mut w);
        Functions::new(&mut w).set_property(c, PLAIN_ATTRIBUTE, BASE, 10.0);
        (w, c)
    }

    /// `CreaturePropertyAttribute::SetModifier` 0x00795A44 (`FSTP [ECX+0x54]`): the value replaces the modifier held, it is
    /// not added to it.
    #[test]
    fn set_modifier_0x00795a40_replaces_the_modifier() {
        let (mut w, c) = attribute_at_10();
        Functions::new(&mut w).set_property(c, PLAIN_ATTRIBUTE, MODIFIER, 5.0);
        Functions::new(&mut w).set_property(c, PLAIN_ATTRIBUTE, MODIFIER, 3.0);
        assert_eq!(property(&w, c, PLAIN_ATTRIBUTE, MODIFIER), 3.0);
        assert_eq!(property_total(&w, c, PLAIN_ATTRIBUTE), 13.0);
    }

    /// `CreaturePropertyAttribute::SetModifier` 0x00795A40-0x00795A44: no compare between the load and the store: a modifier
    /// past Max or below Min is kept as given and read back unchanged.
    #[test]
    fn set_modifier_0x00795a40_stores_the_value_unclamped() {
        let (mut w, c) = attribute_at_10();
        Functions::new(&mut w).set_property(c, PLAIN_ATTRIBUTE, MODIFIER, 5000.0);
        assert_eq!(property(&w, c, PLAIN_ATTRIBUTE, MODIFIER), 5000.0);
        Functions::new(&mut w).set_property(c, PLAIN_ATTRIBUTE, MODIFIER, -500.0);
        assert_eq!(property(&w, c, PLAIN_ATTRIBUTE, MODIFIER), -500.0);
    }

    /// `CreaturePropertyAttribute::SetModifier` writes +0x54 alone: the base stays, and the total (`GetTotal` 0x0079C760, base
    /// plus modifier) follows the new modifier.
    #[test]
    fn set_modifier_0x00795a40_leaves_the_base_and_moves_the_total() {
        let (mut w, c) = attribute_at_10();
        Functions::new(&mut w).set_property(c, PLAIN_ATTRIBUTE, MODIFIER, 5.0);
        assert_eq!(property(&w, c, PLAIN_ATTRIBUTE, BASE), 10.0);
        assert_eq!(property_total(&w, c, PLAIN_ATTRIBUTE), 15.0);
    }

    /// `CreaturePropertyAttribute::SetModifier`: a negative modifier is stored as given and lowers the total, which reads
    /// within the property's Min (0).
    #[test]
    fn set_modifier_0x00795a40_a_negative_modifier_lowers_the_total_to_no_less_than_min() {
        let (mut w, c) = attribute_at_10();
        Functions::new(&mut w).set_property(c, PLAIN_ATTRIBUTE, MODIFIER, -4.0);
        assert_eq!(property_total(&w, c, PLAIN_ATTRIBUTE), 6.0);
        Functions::new(&mut w).set_property(c, PLAIN_ATTRIBUTE, MODIFIER, -30.0);
        assert_eq!(property(&w, c, PLAIN_ATTRIBUTE, MODIFIER), -30.0);
        assert_eq!(property_total(&w, c, PLAIN_ATTRIBUTE), 0.0);
    }

    /// `CreatureProperties::SetModifier` (0x0071A620) into `CreaturePropertyDepletable::SetModifier` (0x0079C890): the modifier
    /// stored, then the current set again through slot +0x2C, so a modifier lowered under the current clamps it to the total.
    #[test]
    fn set_modifier_0x0071a620_of_a_depletable_keeps_the_current_within_the_new_total() {
        let (mut w, _, _) = set_current_world();
        let c = health_fifty(&mut w);
        let health = crate::game::combat::HEALTH;
        Functions::new(&mut w).set_property(c, health, MODIFIER, 30.0);
        Functions::new(&mut w).set_property(c, health, CURRENT, 80.0);
        assert_eq!(property_current(&w, c, health), 80.0);
        Functions::new(&mut w).set_property(c, health, MODIFIER, 10.0);
        assert_eq!(property(&w, c, health, MODIFIER), 10.0);
        assert_eq!(property_total(&w, c, health), 60.0);
        assert_eq!(property_current(&w, c, health), 60.0);
    }

    /// `CreatureProperties::SetModifier` (0x0071A620): an id its routed set holds no property for, own (0x0071A643,
    /// 0x0071A64E), heroic (0x0071A67E, 0x0071A68B) or party (0x0071A6BD, 0x0071A6D9), is written nowhere and still reads
    /// the miss.
    #[test]
    fn set_modifier_0x0071a620_writes_nothing_for_an_id_the_set_lacks() {
        let (mut w, _, _) = set_current_world();
        let c = creature(&mut w);
        for id in [NO_ROW, HEROIC_FIRST + 40, NO_PARTY_ROW] {
            Functions::new(&mut w).set_property(c, id, MODIFIER, 7.0);
            assert!(!w.get(c).unwrap().properties.contains_key(&(id, MODIFIER)));
            assert_eq!(property(&w, c, id, MODIFIER), MISSING_PROPERTY);
        }
        assert!(w.party_properties.is_empty());
    }

    /// `CreatureProperties::SetModifier` (0x0071A620): an id from 1000 to 1999 is the creature's own heroic property (index
    /// id - 1000, 0x0071A676), its modifier read back under the same id; another creature's is left at 0.
    #[test]
    fn set_modifier_0x0071a620_sets_a_heroic_modifier_on_the_creature_alone() {
        let (mut w, heroic, _) = set_current_world();
        let (a, b) = (creature(&mut w), creature(&mut w));
        Functions::new(&mut w).set_property(a, heroic, BASE, 60.0);
        Functions::new(&mut w).set_property(a, heroic, MODIFIER, 20.0);
        assert_eq!(property(&w, a, heroic, MODIFIER), 20.0);
        assert_eq!(property_total(&w, a, heroic), 80.0);
        assert_eq!(property(&w, b, heroic, MODIFIER), 0.0);
    }

    /// `CreatureProperties::SetModifier` (0x0071A620): an id of 2000 or more goes to `s_partyProperties` (0x00C3896C, index
    /// id - 2000, 0x0071A69A-0x0071A6DC), not to the creature. Its properties are simple, which keep no modifier: the
    /// party's base stays and its modifier still reads 0.
    #[test]
    fn set_modifier_0x0071a620_of_a_party_id_goes_to_the_party_set_and_keeps_none() {
        let (mut w, _, party) = set_current_world();
        let (a, b) = (creature(&mut w), creature(&mut w));
        Functions::new(&mut w).set_property(a, party, BASE, 42.0);
        Functions::new(&mut w).set_property(a, party, MODIFIER, 9.0);
        assert!(!w.get(a).unwrap().properties.contains_key(&(party, MODIFIER)));
        for c in [a, b] {
            assert_eq!(property(&w, c, party, MODIFIER), 0.0);
            assert_eq!(property(&w, c, party, BASE), 42.0);
            assert_eq!(property_total(&w, c, party), 42.0);
        }
        assert_eq!(party_properties_saved(&w), [(party - PARTY_FIRST, 42.0)]);
    }

    /// `CreatureProperties::SetModifier` (0x0071A620) on a simple property: the class is made 0x54 bytes
    /// (`CreatureProperty::Create` 0x00796339), with no modifier field (an attribute's is +0x54), so nothing is kept: the
    /// modifier reads 0, the total is the base, and a heroic one's saved modifier is 0.
    #[test]
    fn set_modifier_0x0071a620_of_a_simple_property_keeps_no_modifier() {
        let (mut w, heroic, _) = set_base_world();
        let c = creature(&mut w);
        /// Fixture: rows()'s simple property, Min 0 and Max 99.
        const SIMPLE: i32 = 15;
        for id in [SIMPLE, heroic] {
            Functions::new(&mut w).set_property(c, id, BASE, 3.0);
            Functions::new(&mut w).set_property(c, id, MODIFIER, 7.0);
            assert_eq!(property(&w, c, id, MODIFIER), 0.0);
            assert_eq!(property(&w, c, id, BASE), 3.0);
            assert_eq!(property_total(&w, c, id), 3.0);
        }
        assert_eq!(
            heroic_properties_saved(&w, w.get(c).unwrap()),
            [(heroic - HEROIC_FIRST, 3.0, 0.0)]
        );
    }

    /// `CreatureProperties::SetModifier` (0x0071A620): the id is compared unsigned (JNC at 0x0071A630 and 0x0071A65E), so a
    /// negative one falls in the party range far past its array (0x0071A6BD) and is written nowhere.
    #[test]
    fn set_modifier_0x0071a620_of_a_negative_id_writes_nothing() {
        let (mut w, _, _) = set_current_world();
        let c = creature(&mut w);
        Functions::new(&mut w).set_property(c, -1, MODIFIER, 7.0);
        assert!(!w.get(c).unwrap().properties.contains_key(&(-1, MODIFIER)));
        assert_eq!(property(&w, c, -1, MODIFIER), MISSING_PROPERTY);
        assert!(w.party_properties.is_empty());
    }

    /// `CreatureProperties::AddCurrent` (0x0071A710) into `CreaturePropertyDepletable::AddCurrent` (0x0079C4A0): an own
    /// depletable's current becomes its current plus the value (GetCurrent slot +0x24, FADD, SetCurrent slot +0x2C).
    #[test]
    fn add_current_0x0071a710_adds_to_an_own_depletables_current() {
        let (mut w, _, _) = set_current_world();
        let c = health_fifty(&mut w);
        let health = crate::game::combat::HEALTH;
        Functions::new(&mut w).set_property(c, health, CURRENT, 20.0);
        Functions::new(&mut w).update_property(c, health, CURRENT, 15.0);
        assert_eq!(property_current(&w, c, health), 35.0);
        Functions::new(&mut w).update_property(c, health, CURRENT, -10.0);
        assert_eq!(property_current(&w, c, health), 25.0);
    }

    /// `CreatureProperties::AddCurrent` (0x0071A710): the sum goes through SetCurrent (0x0079C8D0), so it is held within the
    /// minimum and the total: at most the total, at least 0, or 1 for an immortal creature's Health.
    #[test]
    fn add_current_0x0071a710_clamps_the_sum_within_the_minimum_and_the_total() {
        let (mut w, _, _) = set_current_world();
        let c = health_fifty(&mut w);
        let health = crate::game::combat::HEALTH;
        Functions::new(&mut w).set_property(c, health, CURRENT, 40.0);
        Functions::new(&mut w).update_property(c, health, CURRENT, 30.0);
        assert_eq!(property_current(&w, c, health), 50.0);
        crate::world::creature::immortal::set_immortal(&mut w, c, 1);
        Functions::new(&mut w).update_property(c, health, CURRENT, -100.0);
        assert_eq!(property_current(&w, c, health), 1.0);
        crate::world::creature::immortal::set_immortal(&mut w, c, 0);
        Functions::new(&mut w).update_property(c, health, CURRENT, -100.0);
        assert_eq!(property_current(&w, c, health), 0.0);
    }

    /// `CreatureProperties::AddCurrent` (0x0071A710): an id its routed set holds no property for, own (0x0071A733,
    /// 0x0071A73E), heroic (0x0071A76E, 0x0071A77B) or party (0x0071A7AD, 0x0071A7C9), is written nowhere and still reads
    /// the miss.
    #[test]
    fn add_current_0x0071a710_writes_nothing_for_an_id_the_set_lacks() {
        let (mut w, _, _) = set_current_world();
        let c = creature(&mut w);
        for id in [NO_ROW, HEROIC_FIRST + 40, NO_PARTY_ROW, MANA_STAMINA] {
            Functions::new(&mut w).update_property(c, id, CURRENT, 7.0);
            assert!(!w.get(c).unwrap().properties.contains_key(&(id, CURRENT)));
            assert_eq!(property_current(&w, c, id), MISSING_PROPERTY);
        }
        assert!(w.party_properties.is_empty());
    }

    /// `CreatureProperties::AddCurrent` (0x0071A710): an id from 1000 to 1999 adds to the creature's own heroic property (index
    /// id - 1000, 0x0071A766); another creature's current for it is left as it was.
    #[test]
    fn add_current_0x0071a710_adds_to_a_heroic_current_on_the_creature_alone() {
        let (mut w, heroic, _) = set_current_world();
        let (a, b) = (creature(&mut w), creature(&mut w));
        for c in [a, b] {
            Functions::new(&mut w).set_property(c, heroic, BASE, 60.0);
            Functions::new(&mut w).set_property(c, heroic, CURRENT, 30.0);
        }
        Functions::new(&mut w).update_property(a, heroic, CURRENT, 12.0);
        assert_eq!(property_current(&w, a, heroic), 42.0);
        assert_eq!(property_current(&w, b, heroic), 30.0);
    }

    /// `CreatureProperties::AddModifier` (0x0071A800) into `CreaturePropertyAttribute::AddModifier` (0x00795A30): an own
    /// attribute's modifier gains the value (FADD into +0x54), adds accumulating and a negative one taking off; its total
    /// follows.
    #[test]
    fn add_modifier_0x0071a800_adds_to_an_attributes_modifier() {
        let (mut w, _, _) = set_current_world();
        let c = creature(&mut w);
        /// Fixture: rows()'s attribute with no engine link, Min 0 and Max 1000.
        const ATTRIBUTE: i32 = 3;
        Functions::new(&mut w).set_property(c, ATTRIBUTE, BASE, 10.0);
        Functions::new(&mut w).update_property(c, ATTRIBUTE, MODIFIER, 5.0);
        Functions::new(&mut w).update_property(c, ATTRIBUTE, MODIFIER, 3.0);
        assert_eq!(property(&w, c, ATTRIBUTE, MODIFIER), 8.0);
        assert_eq!(property_total(&w, c, ATTRIBUTE), 18.0);
        Functions::new(&mut w).update_property(c, ATTRIBUTE, MODIFIER, -6.0);
        assert_eq!(property(&w, c, ATTRIBUTE, MODIFIER), 2.0);
        assert_eq!(property_total(&w, c, ATTRIBUTE), 12.0);
    }

    /// `CreaturePropertyAttribute::AddModifier` (0x00795A30): the sum is stored as it is (FSTP into +0x54), not kept within
    /// the row's Min and Max: past Max 1000 and below Min 0 it reads back as the plain sum.
    #[test]
    fn add_modifier_0x00795a30_stores_the_sum_unclamped() {
        let (mut w, _, _) = set_current_world();
        let c = creature(&mut w);
        /// Fixture: rows()'s attribute with no engine link, Min 0 and Max 1000.
        const ATTRIBUTE: i32 = 3;
        Functions::new(&mut w).update_property(c, ATTRIBUTE, MODIFIER, 800.0);
        Functions::new(&mut w).update_property(c, ATTRIBUTE, MODIFIER, 700.0);
        assert_eq!(property(&w, c, ATTRIBUTE, MODIFIER), 1500.0);
        Functions::new(&mut w).update_property(c, ATTRIBUTE, MODIFIER, -1600.0);
        assert_eq!(property(&w, c, ATTRIBUTE, MODIFIER), -100.0);
    }

    /// `CreaturePropertyAttribute::AddModifier` (0x00795A30): only the modifier (+0x54) is written; the base is untouched.
    #[test]
    fn add_modifier_0x00795a30_leaves_the_base() {
        let (mut w, _, _) = set_current_world();
        let c = creature(&mut w);
        /// Fixture: rows()'s attribute with no engine link, Min 0 and Max 1000.
        const ATTRIBUTE: i32 = 3;
        Functions::new(&mut w).set_property(c, ATTRIBUTE, BASE, 10.0);
        Functions::new(&mut w).update_property(c, ATTRIBUTE, MODIFIER, 5.0);
        Functions::new(&mut w).update_property(c, ATTRIBUTE, MODIFIER, -20.0);
        assert_eq!(property(&w, c, ATTRIBUTE, BASE), 10.0);
    }

    /// `CreatureProperties::AddModifier` (0x0071A800) into `CreaturePropertyDepletable::AddModifier` (0x0079C8B0): the modifier
    /// added to, then the current set again through slot +0x2C, so a modifier taken off under the current clamps it.
    #[test]
    fn add_modifier_0x0071a800_of_a_depletable_keeps_the_current_within_the_new_total() {
        let (mut w, _, _) = set_current_world();
        let c = health_fifty(&mut w);
        let health = crate::game::combat::HEALTH;
        Functions::new(&mut w).update_property(c, health, MODIFIER, 30.0);
        Functions::new(&mut w).set_property(c, health, CURRENT, 80.0);
        assert_eq!(property_current(&w, c, health), 80.0);
        Functions::new(&mut w).update_property(c, health, MODIFIER, -20.0);
        assert_eq!(property(&w, c, health, MODIFIER), 10.0);
        assert_eq!(property_total(&w, c, health), 60.0);
        assert_eq!(property_current(&w, c, health), 60.0);
    }

    /// `CreatureProperties::AddModifier` (0x0071A800): an id its routed set holds no property for, own (0x0071A823,
    /// 0x0071A82E), heroic (0x0071A85E, 0x0071A86B) or party (0x0071A89D, 0x0071A8B9), is written nowhere and still reads
    /// the miss.
    #[test]
    fn add_modifier_0x0071a800_writes_nothing_for_an_id_the_set_lacks() {
        let (mut w, _, _) = set_current_world();
        let c = creature(&mut w);
        for id in [NO_ROW, HEROIC_FIRST + 40, NO_PARTY_ROW] {
            Functions::new(&mut w).update_property(c, id, MODIFIER, 7.0);
            assert!(!w.get(c).unwrap().properties.contains_key(&(id, MODIFIER)));
            assert_eq!(property(&w, c, id, MODIFIER), MISSING_PROPERTY);
        }
        assert!(w.party_properties.is_empty());
    }

    /// `CreatureProperties::AddModifier` (0x0071A800): an id from 1000 to 1999 adds to the creature's own heroic property
    /// (index id - 1000, 0x0071A856); another creature's modifier for it is left as it was.
    #[test]
    fn add_modifier_0x0071a800_adds_to_a_heroic_modifier_on_the_creature_alone() {
        let (mut w, heroic, _) = set_current_world();
        let (a, b) = (creature(&mut w), creature(&mut w));
        for c in [a, b] {
            Functions::new(&mut w).set_property(c, heroic, BASE, 50.0);
            Functions::new(&mut w).set_property(c, heroic, MODIFIER, 10.0);
        }
        Functions::new(&mut w).update_property(a, heroic, MODIFIER, 15.0);
        assert_eq!(property(&w, a, heroic, MODIFIER), 25.0);
        assert_eq!(property_total(&w, a, heroic), 75.0);
        assert_eq!(property(&w, b, heroic, MODIFIER), 10.0);
    }

    /// `CreatureProperties::SetCurrent` (0x0066C960) on a simple or attribute property: no current is kept, so its current
    /// still reads `CreatureProperty::GetCurrent`'s -1 (0x00795940).
    #[test]
    fn set_current_0x0066c960_of_a_property_not_depletable_stores_nothing() {
        let (mut w, _, _) = set_current_world();
        let c = creature(&mut w);
        /// Fixture: rows()'s simple property.
        const SIMPLE: i32 = 15;
        /// Fixture: rows()'s attribute with no engine link.
        const ATTRIBUTE: i32 = 3;
        for id in [SIMPLE, ATTRIBUTE] {
            Functions::new(&mut w).set_property(c, id, CURRENT, 7.0);
            assert!(!w.get(c).unwrap().properties.contains_key(&(id, CURRENT)));
            assert_eq!(property_current(&w, c, id), NON_DEPLETABLE_CURRENT);
        }
    }

    /// `CreatureProperties::SetCurrent` (0x0066C960): only the current (+0x5C, 0x0079C8F4) is written; the base, the modifier
    /// and so the total are as they were.
    #[test]
    fn set_current_0x0066c960_leaves_the_base_modifier_and_total() {
        let (mut w, _, _) = set_current_world();
        let c = health_fifty(&mut w);
        Functions::new(&mut w).set_property(c, crate::game::combat::HEALTH, MODIFIER, 5.0);
        Functions::new(&mut w).set_property(c, crate::game::combat::HEALTH, CURRENT, 10.0);
        assert_eq!(property(&w, c, crate::game::combat::HEALTH, BASE), 50.0);
        assert_eq!(property(&w, c, crate::game::combat::HEALTH, MODIFIER), 5.0);
        assert_eq!(property_total(&w, c, crate::game::combat::HEALTH), 55.0);
    }

    /// `CreatureProperties::SetBase` (0x0066C870) on a depletable: `CreaturePropertyDepletable::SetBase` (0x0079C860) sets the
    /// current again (slot +0x2C with +0x5C), so a lowered total pulls the current down and a raised one leaves it.
    #[test]
    fn set_base_0x0066c870_of_a_depletable_keeps_the_current_within_the_new_total() {
        let (mut w, _, _) = set_base_world();
        let c = creature(&mut w);
        let mut f = Functions::new(&mut w);
        // CON 10: no engine share in health's total.
        f.set_property(c, 6, BASE, 10.0);
        f.set_property(c, crate::game::combat::HEALTH, BASE, 50.0);
        f.set_property(c, crate::game::combat::HEALTH, CURRENT, 40.0);
        f.set_property(c, crate::game::combat::HEALTH, BASE, 30.0);
        assert_eq!(property_current(&w, c, crate::game::combat::HEALTH), 30.0);
        Functions::new(&mut w).set_property(c, crate::game::combat::HEALTH, BASE, 60.0);
        assert_eq!(property_current(&w, c, crate::game::combat::HEALTH), 30.0);
        assert_eq!(property(&w, c, crate::game::combat::HEALTH, BASE), 60.0);
    }

    /// `CreatureProperties::GetProperty` (0x00642E20): an index inside the array yields its slot (LEA EAX,[EAX+EDI*4] at
    /// 0x00642E3D), so what is set on a property with a row is what its getters read back.
    #[test]
    fn get_property_0x00642e20_finds_a_property_inside_the_array() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        let r = rows();
        /// Fixture: an attribute rows() holds, with no engine link.
        const ATTRIBUTE: i32 = 3;
        set(&r, w.get_mut(c).unwrap(), ATTRIBUTE, BASE, 12.0);
        set(&r, w.get_mut(c).unwrap(), ATTRIBUTE, MODIFIER, 4.0);
        assert_eq!(property(&w, c, ATTRIBUTE, BASE), 12.0);
        assert_eq!(property(&w, c, ATTRIBUTE, MODIFIER), 4.0);
        assert_eq!(property(&w, c, ATTRIBUTE, TOTAL), 16.0);
    }

    /// `CreatureProperties::GetProperty` (0x00642E20): an index past the array yields the null default slot (0x00642E46), and
    /// every getter's miss answers 0.0, whatever the value kind.
    #[test]
    fn get_property_0x00642e20_past_the_array_answers_the_miss_for_every_kind() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        for kind in [TOTAL, BASE, CURRENT, MODIFIER] {
            assert_eq!(property(&w, c, NO_ROW, kind), MISSING_PROPERTY);
        }
    }

    /// `CreatureProperties::GetProperty` (0x00642E20) under SetBase (0x0066C870): an id past the array has no property to write,
    /// so a later read of it still answers 0.0.
    #[test]
    fn get_property_0x00642e20_past_the_array_gives_set_base_nothing_to_write() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        let r = rows();
        set(&r, w.get_mut(c).unwrap(), NO_ROW, BASE, 7.0);
        set(&r, w.get_mut(c).unwrap(), NO_ROW, TOTAL, 7.0);
        assert_eq!(property(&w, c, NO_ROW, BASE), MISSING_PROPERTY);
        assert_eq!(property(&w, c, NO_ROW, TOTAL), MISSING_PROPERTY);
    }

    /// `CreatureProperties::GetTotal` (0x006435C0): an own id (below 1000) answers its property's slot +0xc, an attribute's
    /// base + modifier + the engine's share by its link, within the row's Min and Max.
    #[test]
    fn get_total_0x006435c0_of_an_attribute_adds_the_modifier_and_the_engine_share_within_the_limits() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        let r = rows();
        /// Fixture: rows()'s attribute linked to the attack formula (link 1: half of STR and of DEX above 10).
        const ATTACK: i32 = 9;
        let o = w.get_mut(c).unwrap();
        set(&r, o, 1, BASE, 20.0);
        set(&r, o, 2, BASE, 14.0);
        set(&r, o, ATTACK, BASE, 3.0);
        set(&r, o, ATTACK, MODIFIER, 1.0);
        assert_eq!(property_total(&w, c, ATTACK), 3.0 + 1.0 + 5.0 + 2.0);
        set(&r, w.get_mut(c).unwrap(), ATTACK, BASE, 2000.0);
        assert_eq!(property_total(&w, c, ATTACK), 1000.0);
        set(&r, w.get_mut(c).unwrap(), ATTACK, BASE, -50.0);
        assert_eq!(property_total(&w, c, ATTACK), 0.0);
    }

    /// `CreatureProperties::GetTotal` (0x006435C0) on a simple property: `CreaturePropertySimple::GetTotal` (0x0079C6D0), the
    /// base within Min and Max, its modifier not added.
    #[test]
    fn get_total_0x006435c0_of_a_simple_property_is_its_base_within_the_limits() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        /// Fixture: rows()'s simple property, Min 0 and Max 99.
        const SIMPLE: i32 = 15;
        restore_property(&mut w, c, SIMPLE, 50.0, 10.0, None);
        assert_eq!(property_total(&w, c, SIMPLE), 50.0);
        restore_property(&mut w, c, SIMPLE, 150.0, 0.0, None);
        assert_eq!(property_total(&w, c, SIMPLE), 99.0);
    }

    /// `CreatureProperties::GetTotal` (0x006435C0): an id from 1000 to 1999 reads the creature's own heroic set (+0x14, index
    /// id - 1000, 0x00643624), so two creatures keep their own totals.
    #[test]
    fn get_total_0x006435c0_of_a_heroic_id_reads_the_creatures_own_set() {
        let mut w = World::default();
        let (a, b) = (creature(&mut w), creature(&mut w));
        let heroic = HEROIC_FIRST + 5;
        let mut r = rows();
        r.insert(
            heroic,
            Row {
                kind: Kind::Simple,
                min: 0.0,
                max: 1000.0,
                link: 0,
                regen: 0,
                regen_combat: 0,
            },
        );
        w.property_rows = Some(Arc::new(r));
        restore_heroic_property(&mut w, a, 5, 3.0, 0.0, None);
        restore_heroic_property(&mut w, b, 5, 8.0, 0.0, None);
        assert_eq!(property_total(&w, a, heroic), 3.0);
        assert_eq!(property_total(&w, b, heroic), 8.0);
        assert!(w.party_properties.is_empty());
    }

    /// `CreatureProperties::GetTotal` (0x006435C0): an id its set holds no property for answers 0.0 (FLDZ at 0x006436A1) in
    /// the own (0x006435E2), heroic (0x0064362C) and party (0x00643669) ranges, whatever was stored under it.
    #[test]
    fn get_total_0x006435c0_of_an_id_past_its_set_is_zero_in_every_range() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        let heroic_missing = HEROIC_FIRST + 40;
        for id in [NO_ROW, heroic_missing] {
            restore_property(&mut w, c, id, 5.0, 1.0, None);
            assert_eq!(property_total(&w, c, id), MISSING_PROPERTY);
        }
        w.party_properties.insert((NO_PARTY_ROW, BASE), 5.0);
        assert_eq!(property_total(&w, c, NO_PARTY_ROW), MISSING_PROPERTY);
    }

    /// `CreatureProperties::GetTotal` (0x006435C0): the id is compared unsigned (JNC at 0x006435CF and 0x0064360C), so a
    /// negative one falls in the party range far past its array and answers 0.0.
    #[test]
    fn get_total_0x006435c0_of_a_negative_id_is_zero() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        restore_property(&mut w, c, -1, 5.0, 1.0, None);
        assert_eq!(property_total(&w, c, -1), MISSING_PROPERTY);
    }

    /// `CreatureProperties::GetBase` (0x006436B0): an own id answers slot +0x14, `CreaturePropertySimple::GetBase`
    /// (0x00795A10, FLD [ECX+0x4C]): the stored base, not clamped, with no modifier and no engine share.
    #[test]
    fn get_base_0x006436b0_of_an_attribute_is_the_stored_base_unclamped() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        /// Fixture: rows()'s attribute linked to the attack formula, Min 0 and Max 1000.
        const ATTACK: i32 = 9;
        restore_property(&mut w, c, 1, 20.0, 0.0, None);
        restore_property(&mut w, c, 2, 20.0, 0.0, None);
        restore_property(&mut w, c, ATTACK, 2000.0, 5.0, None);
        assert_eq!(property(&w, c, ATTACK, BASE), 2000.0);
        restore_property(&mut w, c, ATTACK, -50.0, 5.0, None);
        assert_eq!(property(&w, c, ATTACK, BASE), -50.0);
    }

    /// `CreatureProperties::GetBase` (0x006436B0) on a simple property: the same stored base, its modifier ignored and not
    /// clamped.
    #[test]
    fn get_base_0x006436b0_of_a_simple_property_is_the_stored_base() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        /// Fixture: rows()'s simple property, Max 99.
        const SIMPLE: i32 = 15;
        restore_property(&mut w, c, SIMPLE, 150.0, 10.0, None);
        assert_eq!(property(&w, c, SIMPLE, BASE), 150.0);
    }

    /// `CreatureProperties::GetBase` (0x006436B0): an id from 1000 to 1999 reads the creature's own heroic set (index
    /// id - 1000, 0x00643714).
    #[test]
    fn get_base_0x006436b0_of_a_heroic_id_reads_the_creatures_own_set() {
        let mut w = World::default();
        let (a, b) = (creature(&mut w), creature(&mut w));
        let heroic = HEROIC_FIRST + 5;
        let mut r = rows();
        r.insert(
            heroic,
            Row {
                kind: Kind::Attribute,
                min: 0.0,
                max: 10.0,
                link: 0,
                regen: 0,
                regen_combat: 0,
            },
        );
        w.property_rows = Some(Arc::new(r));
        restore_heroic_property(&mut w, a, 5, 3.0, 1.0, None);
        restore_heroic_property(&mut w, b, 5, 30.0, 1.0, None);
        assert_eq!(property(&w, a, heroic, BASE), 3.0);
        assert_eq!(property(&w, b, heroic, BASE), 30.0);
    }

    /// `CreatureProperties::GetBase` (0x006436B0): an id its set holds no property for answers 0.0 (FLDZ at 0x00643791) in the
    /// own (0x006436D2), heroic (0x0064371C) and party (0x00643759) ranges, whatever was stored under it.
    #[test]
    fn get_base_0x006436b0_of_an_id_past_its_set_is_zero_in_every_range() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        for id in [NO_ROW, HEROIC_FIRST + 40] {
            restore_property(&mut w, c, id, 5.0, 0.0, None);
            assert_eq!(property(&w, c, id, BASE), MISSING_PROPERTY);
        }
        w.party_properties.insert((NO_PARTY_ROW, BASE), 5.0);
        assert_eq!(property(&w, c, NO_PARTY_ROW, BASE), MISSING_PROPERTY);
    }

    /// `CreatureProperties::GetBase` (0x006436B0): the id is compared unsigned (JNC at 0x006436BF and 0x006436FC), so a
    /// negative one falls in the party range far past its array and answers 0.0.
    #[test]
    fn get_base_0x006436b0_of_a_negative_id_is_zero() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        restore_property(&mut w, c, -1, 5.0, 0.0, None);
        assert_eq!(property(&w, c, -1, BASE), MISSING_PROPERTY);
    }

    /// `CreatureProperties::GetModifier` (0x00643890): an own id answers slot +0x18 (the CALL at 0x006438CE), an attribute's
    /// `CreaturePropertyAttribute::GetModifier` (0x00795A20, FLD [ECX+0x54]): the stored modifier, not clamped to the row's
    /// Min and Max, with no base and no engine share.
    #[test]
    fn get_modifier_0x00643890_of_an_attribute_is_the_stored_modifier_unclamped() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        /// Fixture: rows()'s attribute linked to the attack formula, Min 0 and Max 1000.
        const ATTACK: i32 = 9;
        restore_property(&mut w, c, 1, 20.0, 0.0, None);
        restore_property(&mut w, c, 2, 20.0, 0.0, None);
        restore_property(&mut w, c, ATTACK, 30.0, 2000.0, None);
        assert_eq!(property(&w, c, ATTACK, MODIFIER), 2000.0);
        restore_property(&mut w, c, ATTACK, 30.0, -50.0, None);
        assert_eq!(property(&w, c, ATTACK, MODIFIER), -50.0);
    }

    /// `CreatureProperties::GetModifier` (0x00643890): a depletable inherits `CreaturePropertyAttribute::GetModifier`
    /// (0x00795A20), its stored modifier, whatever its base and current are.
    #[test]
    fn get_modifier_0x00643890_of_a_depletable_is_its_stored_modifier() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        restore_property(&mut w, c, crate::game::combat::HEALTH, 100.0, 25.0, Some(60.0));
        assert_eq!(property(&w, c, crate::game::combat::HEALTH, MODIFIER), 25.0);
        restore_property(&mut w, c, crate::game::combat::HEALTH, 100.0, -300.0, Some(60.0));
        assert_eq!(property(&w, c, crate::game::combat::HEALTH, MODIFIER), -300.0);
    }

    /// `CreatureProperties::GetModifier` (0x00643890): an attribute's or a depletable's modifier (+0x54) that nothing has set
    /// reads 0.0, whatever the base is.
    #[test]
    fn get_modifier_0x00643890_of_a_modifier_never_set_is_zero() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        let r = rows();
        /// Fixture: rows()'s attribute with no engine link.
        const ATTRIBUTE: i32 = 3;
        for id in [ATTRIBUTE, crate::game::combat::HEALTH] {
            assert_eq!(property(&w, c, id, MODIFIER), 0.0);
            set(&r, w.get_mut(c).unwrap(), id, BASE, 40.0);
            assert_eq!(property(&w, c, id, MODIFIER), 0.0);
        }
    }

    /// `CreatureProperties::GetModifier` (0x00643890) on a simple property: its slot +0x18 (vtable 0x00B21064) is
    /// `Stub::ReturnZeroFloat` (0x0083A430, FLDZ), 0.0 whatever is stored under it.
    #[test]
    fn get_modifier_0x00643890_of_a_simple_property_is_zero() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        /// Fixture: rows()'s simple property.
        const SIMPLE: i32 = 15;
        restore_property(&mut w, c, SIMPLE, 50.0, 10.0, None);
        assert_eq!(property(&w, c, SIMPLE, MODIFIER), 0.0);
        // The base still reads: the property is there, it is its modifier that is none.
        assert_eq!(property(&w, c, SIMPLE, BASE), 50.0);
    }

    /// `CreatureProperties::GetModifier` (0x00643890): an id from 1000 to 1999 reads the creature's own heroic set (+0x14,
    /// index id - 1000, 0x006438DE-0x0064390C) and answers by the property's class: an attribute's stored modifier, each
    /// creature its own.
    #[test]
    fn get_modifier_0x00643890_of_a_heroic_id_reads_the_creatures_own_set() {
        let mut w = World::default();
        let (a, b) = (creature(&mut w), creature(&mut w));
        let heroic = HEROIC_FIRST + 5;
        let mut r = rows();
        r.insert(
            heroic,
            Row {
                kind: Kind::Attribute,
                min: 0.0,
                max: 10.0,
                link: 0,
                regen: 0,
                regen_combat: 0,
            },
        );
        w.property_rows = Some(Arc::new(r));
        restore_heroic_property(&mut w, a, 5, 3.0, 1.0, None);
        restore_heroic_property(&mut w, b, 5, 3.0, 30.0, None);
        assert_eq!(property(&w, a, heroic, MODIFIER), 1.0);
        assert_eq!(property(&w, b, heroic, MODIFIER), 30.0);
        assert!(w.party_properties.is_empty());
    }

    /// `CreatureProperties::GetModifier` (0x00643890): an id of 2000 or more reads the one party-wide set (`s_partyProperties`
    /// 0x00C3896C, index id - 2000, 0x00643916-0x00643969) whichever creature is asked. Its properties are simple, so a
    /// present one answers `Stub::ReturnZeroFloat` (0x0083A430), 0.0, whatever is kept under the id.
    #[test]
    fn get_modifier_0x00643890_of_a_party_id_reads_the_party_set_and_is_zero() {
        let mut w = World::default();
        let (a, b) = (creature(&mut w), creature(&mut w));
        let party = PARTY_FIRST + 3;
        let mut r = rows();
        r.insert(
            party,
            Row {
                kind: Kind::Simple,
                min: 0.0,
                max: 100.0,
                link: 0,
                regen: 0,
                regen_combat: 0,
            },
        );
        w.property_rows = Some(Arc::new(r));
        w.party_properties.insert((party, BASE), 42.0);
        w.party_properties.insert((party, MODIFIER), 9.0);
        // What a creature keeps under the id is not the party's property.
        restore_property(&mut w, a, party, 5.0, 7.0, None);
        for c in [a, b] {
            assert_eq!(property(&w, c, party, MODIFIER), 0.0);
            assert_eq!(property(&w, c, party, BASE), 42.0);
        }
    }

    /// `CreatureProperties::GetModifier` (0x00643890): an id its set holds no property for answers 0.0 (FLDZ at 0x00643971)
    /// in the own (0x006438A6-0x006438BD), heroic (0x006438FC, 0x00643909) and party (0x00643939, 0x00643955) ranges,
    /// whatever was stored under it.
    #[test]
    fn get_modifier_0x00643890_of_an_id_past_its_set_is_zero_in_every_range() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        for id in [NO_ROW, HEROIC_FIRST + 40] {
            restore_property(&mut w, c, id, 5.0, 3.0, None);
            assert_eq!(property(&w, c, id, MODIFIER), MISSING_PROPERTY);
        }
        w.party_properties.insert((NO_PARTY_ROW, MODIFIER), 3.0);
        assert_eq!(property(&w, c, NO_PARTY_ROW, MODIFIER), MISSING_PROPERTY);
    }

    /// `CreatureProperties::GetModifier` (0x00643890): the id is compared unsigned (JNC at 0x0064389F and 0x006438DC), so a
    /// negative one falls in the party range far past its array and answers 0.0.
    #[test]
    fn get_modifier_0x00643890_of_a_negative_id_is_zero() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        restore_property(&mut w, c, -1, 5.0, 3.0, None);
        assert_eq!(property(&w, c, -1, MODIFIER), MISSING_PROPERTY);
    }

    /// `CreatureProperties::GetModifier` (0x00643890) after the setter: what `set` stores as an attribute's modifier is what
    /// the getter reads, and the total (GetTotal 0x006435C0) adds it to the base while the modifier itself stays as set.
    #[test]
    fn get_modifier_0x00643890_reads_back_what_the_setter_stored_apart_from_the_total() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        let r = rows();
        /// Fixture: rows()'s attribute with no engine link, Max 1000.
        const ATTRIBUTE: i32 = 3;
        let o = w.get_mut(c).unwrap();
        set(&r, o, ATTRIBUTE, BASE, 900.0);
        set(&r, o, ATTRIBUTE, MODIFIER, 400.0);
        assert_eq!(property(&w, c, ATTRIBUTE, MODIFIER), 400.0);
        assert_eq!(property_total(&w, c, ATTRIBUTE), 1000.0);
        update(&r, w.get_mut(c).unwrap(), ATTRIBUTE, MODIFIER, -150.0);
        assert_eq!(property(&w, c, ATTRIBUTE, MODIFIER), 250.0);
    }

    /// `CreatureProperties::GetCurrent` (0x006437A0): a depletable answers slot +0x24, 0x0054F7B0 (FLD [ECX+0x5C]), its
    /// stored current as it is, not clamped to its total.
    #[test]
    fn get_current_0x006437a0_of_a_depletable_is_its_stored_current_unclamped() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        restore_property(&mut w, c, crate::game::combat::HEALTH, 100.0, 0.0, Some(500.0));
        assert!(property_total(&w, c, crate::game::combat::HEALTH) < 500.0);
        assert_eq!(property_current(&w, c, crate::game::combat::HEALTH), 500.0);
    }

    /// `CreatureProperties::GetCurrent` (0x006437A0): an attribute or a simple property answers `CreatureProperty::GetCurrent`
    /// (0x00795940, the float at 0x00AE2E00), -1.0, whatever is stored under it.
    #[test]
    fn get_current_0x006437a0_of_an_attribute_or_simple_property_is_minus_one() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        /// Fixture: rows()'s attribute and simple property.
        const ATTRIBUTE: i32 = 3;
        const SIMPLE: i32 = 15;
        for id in [ATTRIBUTE, SIMPLE] {
            restore_property(&mut w, c, id, 12.0, 2.0, Some(7.0));
            assert_eq!(property_current(&w, c, id), NON_DEPLETABLE_CURRENT);
        }
    }

    /// `CreaturePropertySimple::GetBase` (0x00795A10, FLD [ECX+0x4C]) is the one base getter of the simple, attribute and
    /// depletable kinds: each answers its stored base, a simple one past its Max, with no modifier and no current in it.
    #[test]
    fn get_base_0x00795a10_of_a_simple_attribute_or_depletable_is_its_stored_base() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        /// Fixture: rows()'s simple property (Max 99), an attribute with no engine link and the depletable.
        const SIMPLE: i32 = 15;
        const ATTRIBUTE: i32 = 3;
        const DEPLETABLE: i32 = 7;
        restore_property(&mut w, c, SIMPLE, 150.0, 0.0, None);
        restore_property(&mut w, c, ATTRIBUTE, 12.0, 5.0, None);
        restore_property(&mut w, c, DEPLETABLE, 40.0, 5.0, Some(10.0));
        assert_eq!(property(&w, c, SIMPLE, BASE), 150.0);
        assert_eq!(property(&w, c, ATTRIBUTE, BASE), 12.0);
        assert_eq!(property(&w, c, DEPLETABLE, BASE), 40.0);
    }

    /// `CreaturePropertySimple::GetBase` (0x00795A10) is FLD [ECX+0x4C] and RET, with no compare: a base above the row's
    /// Max or below its Min is answered as stored, where the total is held within them.
    #[test]
    fn get_base_0x00795a10_is_not_clamped_to_the_rows_min_and_max() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        /// Fixture: rows()'s simple property, Min 0 and Max 99.
        const SIMPLE: i32 = 15;
        restore_property(&mut w, c, SIMPLE, 150.0, 0.0, None);
        assert_eq!(property(&w, c, SIMPLE, BASE), 150.0);
        assert_eq!(property(&w, c, SIMPLE, TOTAL), 99.0);
        restore_property(&mut w, c, SIMPLE, -20.0, 0.0, None);
        assert_eq!(property(&w, c, SIMPLE, BASE), -20.0);
        assert_eq!(property(&w, c, SIMPLE, TOTAL), 0.0);
    }

    /// `CreaturePropertySimple::GetBase` (0x00795A10) reads the base field alone: a depletable's modifier (+0x54), its
    /// current (+0x5C) and its engine link's share (health's, from constitution) are in the total and not in the base.
    #[test]
    fn get_base_0x00795a10_leaves_out_the_modifier_the_current_and_the_engine_share() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        /// Fixture: rows()'s constitution and its depletable, linked to the health formula (5 a point above 10).
        const CONSTITUTION: i32 = 6;
        const HEALTH: i32 = 7;
        restore_property(&mut w, c, CONSTITUTION, 20.0, 0.0, None);
        restore_property(&mut w, c, HEALTH, 40.0, 5.0, Some(10.0));
        assert_eq!(property(&w, c, HEALTH, BASE), 40.0);
        assert_eq!(property(&w, c, HEALTH, MODIFIER), 5.0);
        assert_eq!(property(&w, c, HEALTH, CURRENT), 10.0);
        assert_eq!(property(&w, c, HEALTH, TOTAL), 95.0);
    }

    /// `CreaturePropertySimple::GetBase` (0x00795A10) of a base never set reads the default the property was reset to
    /// (0x00795C10): max(Min, 0) within Max.
    #[test]
    fn get_base_0x00795a10_of_a_base_never_set_is_the_default() {
        let mut w = World::default();
        let c = creature(&mut w);
        let row = |min| Row {
            kind: Kind::Simple,
            min,
            max: 10.0,
            link: 0,
            regen: 0,
            regen_combat: 0,
        };
        let mut r = rows();
        r.insert(50, row(4.0));
        r.insert(51, row(-3.0));
        r.insert(52, row(25.0));
        w.property_rows = Some(Arc::new(r));
        assert_eq!(property(&w, c, 50, BASE), 4.0);
        assert_eq!(property(&w, c, 51, BASE), 0.0);
        assert_eq!(property(&w, c, 52, BASE), 10.0);
    }

    /// `CreatureProperty::GetCurrent` (0x00795940, FLD [0x00AE2E00]): a property that does not override slot 0x24 (simple,
    /// attribute, derived, the party-wide simple ones) answers -1.0, a current stored under it notwithstanding.
    #[test]
    fn get_current_0x00795940_of_a_property_not_depletable_is_minus_one() {
        let (w, c) = mirrored();
        for id in [1, 15, DERIVED, PARTY_SIMPLE] {
            assert_eq!(property_current(&w, c, id), -1.0, "property {id}");
        }
        // Only the depletable overrides it with its stored current.
        assert_eq!(property_current(&w, c, 7), 5.0);
    }

    /// `CreatureProperties::GetCurrent` (0x006437A0): an id from 1000 to 1999 reads the creature's own heroic set (index
    /// id - 1000, 0x00643804), a heroic depletable answering that creature's current.
    #[test]
    fn get_current_0x006437a0_of_a_heroic_id_reads_the_creatures_own_set() {
        let mut w = World::default();
        let (a, b) = (creature(&mut w), creature(&mut w));
        let heroic = HEROIC_FIRST + 5;
        let mut r = rows();
        r.insert(
            heroic,
            Row {
                kind: Kind::Depletable,
                min: 0.0,
                max: 100.0,
                link: 0,
                regen: 0,
                regen_combat: 0,
            },
        );
        w.property_rows = Some(Arc::new(r));
        restore_heroic_property(&mut w, a, 5, 50.0, 0.0, Some(4.0));
        restore_heroic_property(&mut w, b, 5, 50.0, 0.0, Some(9.0));
        assert_eq!(property_current(&w, a, heroic), 4.0);
        assert_eq!(property_current(&w, b, heroic), 9.0);
    }

    /// `CreatureProperties::GetCurrent` (0x006437A0): an id its set holds no property for answers 0.0, not -1.0 (FLDZ at
    /// 0x00643881), in the own (0x006437C2), heroic (0x0064380C) and party (0x00643849) ranges, whatever was stored.
    #[test]
    fn get_current_0x006437a0_of_an_id_past_its_set_is_zero_in_every_range() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        for id in [NO_ROW, HEROIC_FIRST + 40] {
            restore_property(&mut w, c, id, 5.0, 0.0, Some(5.0));
            assert_eq!(property_current(&w, c, id), MISSING_PROPERTY);
        }
        w.party_properties.insert((NO_PARTY_ROW, BASE), 5.0);
        assert_eq!(property_current(&w, c, NO_PARTY_ROW), MISSING_PROPERTY);
    }

    /// `CreatureProperties::GetCurrent` (0x006437A0): the id is compared unsigned (JNC at 0x006437AF and 0x006437EC), so a
    /// negative one falls in the party range far past its array and answers 0.0.
    #[test]
    fn get_current_0x006437a0_of_a_negative_id_is_zero() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        restore_property(&mut w, c, -1, 5.0, 0.0, Some(5.0));
        assert_eq!(property_current(&w, c, -1), MISSING_PROPERTY);
    }

    #[test]
    fn totals_take_the_engines_share_and_the_limits() {
        let rows = rows();
        let mut w = World::default();
        let c = creature(&mut w);
        let o = w.get_mut(c).unwrap();
        // Defaults: attributes 0, health 1 (its Min).
        assert_eq!(get(&rows, o, 1, TOTAL), 0.0);
        assert_eq!(get(&rows, o, 7, TOTAL), 1.0);
        // STR 16, DEX 14: attack 3 + 2 on its base of 60; defense 4.
        set(&rows, o, 1, BASE, 16.0);
        set(&rows, o, 2, BASE, 14.0);
        set(&rows, o, 9, BASE, 60.0);
        assert_eq!(get(&rows, o, 9, TOTAL), 65.0);
        assert_eq!(get(&rows, o, 10, TOTAL), 4.0);
        // A modifier counts; the limits hold.
        update(&rows, o, 9, MODIFIER, 10.0);
        update(&rows, o, 9, MODIFIER, 5.0);
        assert_eq!(get(&rows, o, 9, MODIFIER), 15.0);
        assert_eq!(get(&rows, o, 9, TOTAL), 80.0);
        set(&rows, o, 9, BASE, 5000.0);
        assert_eq!(get(&rows, o, 9, TOTAL), 1000.0);
        // A simple property takes no modifier and has no current.
        set(&rows, o, 15, BASE, 3.0);
        set(&rows, o, 15, MODIFIER, 7.0);
        assert_eq!(get(&rows, o, 15, TOTAL), 3.0);
        assert_eq!(get(&rows, o, 15, CURRENT), -1.0);
        // TOTAL sets the base; UpdateCreatureProperty leaves a base be.
        set(&rows, o, 1, TOTAL, 12.0);
        update(&rows, o, 1, BASE, 4.0);
        assert_eq!(get(&rows, o, 1, BASE), 12.0);
    }

    #[test]
    fn a_depletables_current_stays_within_its_total() {
        let rows = rows();
        let mut w = World::default();
        let c = creature(&mut w);
        let o = w.get_mut(c).unwrap();
        // CON 14: health's total 40 on a base of 20; filled as the scripts' AS_SetDepletable does.
        set(&rows, o, 6, BASE, 14.0);
        set(&rows, o, 7, BASE, 20.0);
        let total = get(&rows, o, 7, TOTAL);
        assert_eq!(total, 40.0);
        set(&rows, o, 7, CURRENT, total);
        update(&rows, o, 7, CURRENT, -15.0);
        assert_eq!(get(&rows, o, 7, CURRENT), 25.0);
        // Not above the total, not below 0.
        update(&rows, o, 7, CURRENT, 100.0);
        assert_eq!(get(&rows, o, 7, CURRENT), 40.0);
        update(&rows, o, 7, CURRENT, -100.0);
        assert_eq!(get(&rows, o, 7, CURRENT), 0.0);
        // A lowered total pulls the current down; a raised one leaves it.
        set(&rows, o, 7, CURRENT, 40.0);
        set(&rows, o, 6, BASE, 10.0);
        set(&rows, o, 7, BASE, 20.0);
        assert_eq!(get(&rows, o, 7, CURRENT), 20.0);
        set(&rows, o, 7, BASE, 30.0);
        assert_eq!(get(&rows, o, 7, CURRENT), 20.0);
    }

    /// A total that falls through the engine link (CON's modifier removed) does not pull the current down: nothing sets the
    /// health, so its stored current stands above the total (GetCurrent 0x0054F7B0 reads +0x5C; CCCreatureStats::SetModifier
    /// 0x0071B280 only notifies). The next set of the health's own base or modifier (0x0079C860, 0x0079C890) clamps it.
    #[test]
    fn a_total_lowered_by_the_engine_link_leaves_the_current_until_the_property_is_set() {
        let rows = rows();
        let mut w = World::default();
        let c = creature(&mut w);
        let o = w.get_mut(c).unwrap();
        set(&rows, o, 6, BASE, 14.0);
        set(&rows, o, 7, BASE, 20.0);
        set(&rows, o, 7, CURRENT, 40.0);
        set(&rows, o, 6, MODIFIER, -2.0);
        assert_eq!(get(&rows, o, 7, TOTAL), 30.0);
        assert_eq!(get(&rows, o, 7, CURRENT), 40.0);
        set(&rows, o, 7, MODIFIER, 0.0);
        assert_eq!(get(&rows, o, 7, CURRENT), 30.0);
    }

    /// A creature whose stamina or mana falls from above 0 to 0 is told once, if it has the event enabled
    /// (CCCreature::OnManaStaminaChanged 0x006AFB90, by NotifyPropertyChanged 0x00719A00); a write that leaves it at 0, or a
    /// creature that switched the event off, raises nothing.
    #[test]
    fn mana_running_out_raises_the_depleted_event_once_when_enabled() {
        let mut rows = rows();
        rows.insert(
            8,
            Row {
                kind: Kind::Depletable,
                min: 0.0,
                max: 999.0,
                link: 0,
                regen: 0,
                regen_combat: 0,
            },
        );
        let mut w = World {
            property_rows: Some(Arc::new(rows)),
            ..Default::default()
        };
        let (a, b) = (creature(&mut w), creature(&mut w));
        w.get_mut(b).unwrap().disabled_events.insert(64);
        let raised = |w: &World, who| {
            w.queue
                .iter()
                .filter(|(to, q, ..)| *to == who && q.event.kind == 64)
                .count()
        };
        let mut f = Functions::new(&mut w);
        for who in [a, b] {
            f.set_property(who, 8, BASE, 30.0);
            f.set_property(who, 8, CURRENT, 30.0);
            f.update_property(who, 8, CURRENT, -10.0);
            f.set_property(who, 8, CURRENT, 0.0);
            f.set_property(who, 8, CURRENT, 0.0);
        }
        assert_eq!(raised(&w, a), 1);
        assert_eq!(raised(&w, b), 0);
    }

    /// SetPlot on a creature holds its health's regeneration; Engine_SetImmortal keeps its current
    /// health at 1 or more until made mortal again (DAOLib dev/script_commands/objects.md).
    #[test]
    fn plot_holds_regeneration_and_immortal_keeps_one_health() {
        use crate::game::combat::tests::call;
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
        let mut w = World {
            property_rows: Some(Arc::new(rows())),
            ..Default::default()
        };
        let rows = rows();
        let c = creature(&mut w);
        {
            let o = w.get_mut(c).unwrap();
            set(&rows, o, 7, BASE, 50.0);
            set(&rows, o, 7, CURRENT, 10.0);
            set(&rows, o, 14, BASE, 4.0);
        }
        call(&mut w, c, SET_PLOT, &[O(c), I(3)]);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(c)]), [I(1)]);
        super::regenerate(&mut Functions::new(&mut w), 3.0);
        assert_eq!(get(&rows, w.get(c).unwrap(), 7, CURRENT), 10.0);
        call(&mut w, c, SET_PLOT, &[O(c), I(0)]);
        super::regenerate(&mut Functions::new(&mut w), 3.0);
        assert_eq!(get(&rows, w.get(c).unwrap(), 7, CURRENT), 14.0);

        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(5)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
        call(
            &mut w,
            c,
            UPDATE_CREATURE_PROPERTY,
            &[O(c), I(7), F(-100.0), I(CURRENT)],
        );
        assert_eq!(get(&rows, w.get(c).unwrap(), 7, CURRENT), 1.0);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
        call(
            &mut w,
            c,
            UPDATE_CREATURE_PROPERTY,
            &[O(c), I(7), F(-100.0), I(CURRENT)],
        );
        assert_eq!(get(&rows, w.get(c).unwrap(), 7, CURRENT), 0.0);
    }

    #[test]
    fn health_regenerates_each_three_seconds_and_two_in_combat() {
        let mut w = World {
            property_rows: Some(Arc::new(rows())),
            ..Default::default()
        };
        let rows = rows();
        let regenerate = |w: &mut World, seconds| super::regenerate(&mut Functions::new(w), seconds);
        let c = creature(&mut w);
        {
            let o = w.get_mut(c).unwrap();
            set(&rows, o, 7, BASE, 50.0);
            set(&rows, o, 7, CURRENT, 10.0);
            set(&rows, o, 14, BASE, 4.0);
            set(&rows, o, 28, BASE, 1.0);
        }
        regenerate(&mut w, 2.9);
        assert_eq!(get(&rows, w.get(c).unwrap(), 7, CURRENT), 10.0);
        regenerate(&mut w, 0.2);
        assert_eq!(get(&rows, w.get(c).unwrap(), 7, CURRENT), 14.0);
        // In combat: each 2 s, by the combat rate.
        w.get_mut(c).unwrap().state.insert("combat_state", 1);
        regenerate(&mut w, 4.0);
        assert_eq!(get(&rows, w.get(c).unwrap(), 7, CURRENT), 16.0);
        // Only a combat state of exactly 1 is in combat (0x006BE810 CMP [[+0xC60]],1): another value
        // regenerates as out of combat, each 3 s by the explore rate.
        w.get_mut(c).unwrap().state.insert("combat_state", 2);
        regenerate(&mut w, 3.0);
        assert_eq!(get(&rows, w.get(c).unwrap(), 7, CURRENT), 20.0);
        // The dead do not.
        w.set_dead_for_test(c, true);
        regenerate(&mut w, 10.0);
        assert_eq!(get(&rows, w.get(c).unwrap(), 7, CURRENT), 0.0);
    }

    /// A conversation's participant: `CCCreature::Update` returns before its `ObjectTimer` is read (0x006BE500-0x006BE51C,
    /// then 0x006BE58D), so it neither regenerates nor ages its effects while it talks, and its first update after is given
    /// the whole conversation at once. Its cooldowns tick all along (slot 0x160 asks nothing of the dialogue). Branches:
    /// 0x006BE51C (the participant's return), 0x0071B17D and 0x0071B1EE (strictly past the period).
    #[test]
    fn a_participants_clocks_stand_through_a_conversation_and_catch_up_after() {
        let mut w = World {
            property_rows: Some(Arc::new(rows())),
            ..Default::default()
        };
        let rows = rows();
        let c = creature(&mut w);
        {
            let o = w.get_mut(c).unwrap();
            set(&rows, o, 7, BASE, 50.0);
            set(&rows, o, 7, CURRENT, 10.0);
            set(&rows, o, 14, BASE, 4.0);
            o.effects.push(crate::game::effects::EffectData {
                ends: Some(5.0),
                ..Default::default()
            });
            o.creature.cooldowns.insert(
                (1, String::new()),
                crate::game::combat::Cooldown {
                    end: 20.0,
                    duration: 20.0,
                },
            );
        }
        let frame = |w: &mut World| {
            crate::ai::ai_slice::run_pass(w, 1000.0, false, &mut |_, _| {});
            super::regenerate(&mut Functions::new(w), 1.0);
        };
        // The first update only sets the timer.
        frame(&mut w);
        w.frozen.insert(c);
        for _ in 0..5 {
            frame(&mut w);
        }
        let o = w.get(c).unwrap();
        assert_eq!(get(&rows, o, 7, CURRENT), 10.0, "no regeneration while it talks");
        assert_eq!(
            o.effects[0].ends,
            Some(5.0),
            "its effects' ends do not move: they age at its next update"
        );
        assert_eq!(
            o.creature.cooldowns[&(1, String::new())].end,
            20.0,
            "its cooldowns ran with the world"
        );
        w.frozen.clear();
        frame(&mut w);
        // Six seconds at once: one step of 3 s, the rest kept (the period is passed strictly, 0x0071B0E0).
        assert_eq!(get(&rows, w.get(c).unwrap(), 7, CURRENT), 14.0);
        frame(&mut w);
        assert_eq!(get(&rows, w.get(c).unwrap(), 7, CURRENT), 18.0);
    }

    /// In a cutscene (the world held, `World::update_held`) no creature regenerates and no effect's end moves: the
    /// creature update does not run and the clock the effect ends by stands. After it, regeneration goes on.
    #[test]
    fn no_creature_regenerates_in_a_cutscene() {
        let mut w = World {
            property_rows: Some(Arc::new(rows())),
            ..Default::default()
        };
        let rows = rows();
        let c = creature(&mut w);
        {
            let o = w.get_mut(c).unwrap();
            set(&rows, o, 7, BASE, 50.0);
            set(&rows, o, 7, CURRENT, 10.0);
            set(&rows, o, 14, BASE, 4.0);
            o.effects.push(crate::game::effects::EffectData {
                ends: Some(5.0),
                ..Default::default()
            });
        }
        w.switch_mode(GameMode::Cutscene, true);
        super::regenerate(&mut Functions::new(&mut w), 6.0);
        let o = w.get(c).unwrap();
        assert_eq!(get(&rows, o, 7, CURRENT), 10.0);
        assert_eq!(o.effects[0].ends, Some(5.0));
        w.switch_mode(GameMode::Explore, true);
        // Strictly past the period (0x0071B0E0: `period < accumulated`).
        super::regenerate(&mut Functions::new(&mut w), 3.1);
        assert_eq!(get(&rows, w.get(c).unwrap(), 7, CURRENT), 14.0);
    }

    /// abi_base's Passive_ID and passive_abilities' rows as the game has them: GOLEM_PROPERTIES
    /// (90103, passive 17: armour +10, defense −10, physical resistance +50), a conditional row
    /// (5200, Conditional 8) and an ability with no passive.
    struct Passives;

    impl crate::world::game::Data for Passives {
        /// Every placeable's state offers a primary action (a body bag's use, which `HasLootableBodyBag` 0x006AB100 asks).
        fn placeable_state(&self, _: i32, _: i32) -> Option<[i32; 7]> {
            Some([3, 0, 0, 0, 0, 0, 0])
        }
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (TABLE_ABILITIES, "Passive_ID", 90103) => Some(17),
                // Two abilities that want the same animation tree (guitypes row 5).
                (TABLE_ABILITIES, "GUIType", 90103 | 90200) => Some(5),
                (TABLE_ABILITIES, "Passive_ID", 7000) => Some(5200),
                (TABLE_ABILITIES, "Passive_ID", 200254) => Some(0),
                (TABLE_PASSIVES, "Prop1", 17) => Some(11),
                (TABLE_PASSIVES, "Prop2", 17) => Some(10),
                (TABLE_PASSIVES, "Prop3", 17) => Some(33),
                (TABLE_PASSIVES, "Conditional", 17) => Some(0),
                (TABLE_PASSIVES, "Prop1", 5200) => Some(9),
                (TABLE_PASSIVES, "Conditional", 5200) => Some(8),
                // A row conditional on two bits (5300, Conditional 12: attack +3).
                (TABLE_ABILITIES, "Passive_ID", 7100) => Some(5300),
                (TABLE_PASSIVES, "Conditional", 5300) => Some(12),
                (TABLE_PASSIVES, "Prop1", 5300) => Some(9),
                // A row whose first Modifier is missing (5400: Prop1 9, Prop2 10 with Modifier2 2).
                (TABLE_ABILITIES, "Passive_ID", 7200) => Some(5400),
                (TABLE_PASSIVES, "Prop1", 5400) => Some(9),
                (TABLE_PASSIVES, "Prop2", 5400) => Some(10),
                // GOLEM_PROPERTIES taken as an item's ability (AbilityType 4) by 90104.
                (TABLE_ABILITIES, "Passive_ID", 90104) => Some(17),
                (TABLE_ABILITIES, "AbilityType", 90104) => Some(4),
                // Finesse's passive (5200) as an item's ability (7300, AbilityType 4).
                (TABLE_ABILITIES, "Passive_ID", 7300) => Some(5200),
                (TABLE_ABILITIES, "AbilityType", 7300) => Some(4),
                // Every other ability a row of its own kind (RemoveAbility needs one).
                (TABLE_ABILITIES, "AbilityType", _) => Some(1),
                // A passive of health +20 (18).
                (TABLE_ABILITIES, "Passive_ID", 90200) => Some(18),
                (TABLE_PASSIVES, "Prop1", 18) => Some(7),
                // TRAIT_FRAGILE (150001), passive 1001: health -20, defense -10, physical resistance -5.
                (TABLE_ABILITIES, "Passive_ID", 150001) => Some(1001),
                (TABLE_PASSIVES, "Prop1", 1001) => Some(7),
                (TABLE_PASSIVES, "Prop2", 1001) => Some(10),
                (TABLE_PASSIVES, "Prop3", 1001) => Some(33),
                // bitm_base: a longsword (2: Type 2, EquippableSlots 3), a kite shield (6: 3, 2).
                (6, "Type", 2) => Some(2),
                (6, "EquippableSlots", 2) => Some(3),
                (6, "Type", 6) => Some(3),
                (6, "EquippableSlots", 6) => Some(2),
                _ => None,
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, column, row) {
                (TABLE_PASSIVES, "Modifier1", 17) => Some(10.0),
                (TABLE_PASSIVES, "Modifier2", 17) => Some(-10.0),
                (TABLE_PASSIVES, "Modifier3", 17) => Some(50.0),
                (TABLE_PASSIVES, "Modifier1", 5200) => Some(5.0),
                (TABLE_PASSIVES, "Modifier1", 5300) => Some(3.0),
                (TABLE_PASSIVES, "Modifier2", 5400) => Some(2.0),
                (TABLE_PASSIVES, "Modifier1", 18) => Some(20.0),
                (TABLE_PASSIVES, "Modifier1", 1001) => Some(-20.0),
                (TABLE_PASSIVES, "Modifier2", 1001) => Some(-10.0),
                (TABLE_PASSIVES, "Modifier3", 1001) => Some(-5.0),
                _ => None,
            }
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == 111 && column == "BlendTree" && row == 5).then(|| "tree_a".to_owned())
        }
        fn item_template(&self, resref: &str) -> Option<crate::game::items::ItemTemplate> {
            let base_item = match resref {
                "sword" => 2,
                "shield" => 6,
                _ => return None,
            };
            Some(crate::game::items::ItemTemplate {
                base_item,
                stack: 1,
                ability: -1,
                ..Default::default()
            })
        }
    }

    /// A creature with the rows read, holding `abilities` whose passives gave `given` (the conditional ones marked), each
    /// already on its modifiers, as `apply_passive` leaves them: the save's swap reads what was given.
    fn holding_passives(given: &[(i32, bool, Vec<(i32, f32)>)]) -> (World, u32) {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        let o = w.get_mut(c).unwrap();
        for (ability, conditional, gave) in given {
            o.abilities.add_ability(*ability);
            o.creature.passives.insert(*ability, gave.clone());
            if *conditional {
                o.creature.conditional_passives.insert(*ability);
            }
        }
        (w, c)
    }

    /// The save takes each passive off for the weapon condition and puts it on for 0xFF before WriteToSave (0x0071BB0D,
    /// 0x0071BB3D, 0x0071BB75): a conditional passive on for the hands is not in the modifiers written, an unconditional one is.
    #[test]
    fn a_save_writes_the_unconditional_passives_and_not_the_conditional_ones() {
        let (mut w, c) = holding_passives(&[(7000, true, vec![(9, 5.0)]), (90103, false, vec![(10, -10.0)])]);
        let o = w.get_mut(c).unwrap();
        set(&rows(), o, 9, MODIFIER, 11.0);
        set(&rows(), o, 10, MODIFIER, -10.0);
        let saved = save_to_struct(&w, w.get(c).unwrap());
        assert_eq!(get(&rows(), &saved, 9, MODIFIER), 6.0);
        assert_eq!(get(&rows(), &saved, 10, MODIFIER), -10.0);
    }

    /// A passive's take-off lowers its depletable's total and the modifier's set clamps the current to it (AddModifier
    /// 0x0071B2D0 through `ApplyPassive(a, condition, 0)` at 0x0071BB0D); a conditional one is not put back for 0xFF, so the
    /// current is written clamped.
    #[test]
    fn a_save_writes_a_depletables_current_clamped_by_a_passive_taken_off() {
        let (mut w, c) = holding_passives(&[(7000, true, vec![(HEALTH, 20.0)])]);
        let o = w.get_mut(c).unwrap();
        set(&rows(), o, HEALTH, BASE, 100.0);
        set(&rows(), o, HEALTH, MODIFIER, 20.0);
        set(&rows(), o, HEALTH, CURRENT, 115.0);
        let saved = save_to_struct(&w, w.get(c).unwrap());
        assert_eq!(get(&rows(), &saved, HEALTH, TOTAL), 100.0);
        assert_eq!(saved_current(&w, &saved, HEALTH), Some(100.0));
    }

    /// An unconditional Health passive taken off clamps the current to the lower maximum; put on again for 0xFF, the
    /// maximum moves and the current, now the old maximum, follows by the modifier (0x0071B87D-0x0071B8C3): a health one
    /// passive short of full is written full. One further down is written as it is.
    #[test]
    fn a_save_writes_a_health_within_one_passive_of_full_as_full() {
        let at = |current| {
            let (mut w, c) = holding_passives(&[(90200, false, vec![(HEALTH, 20.0)])]);
            let o = w.get_mut(c).unwrap();
            set(&rows(), o, HEALTH, BASE, 100.0);
            set(&rows(), o, HEALTH, MODIFIER, 20.0);
            set(&rows(), o, HEALTH, CURRENT, current);
            let saved = save_to_struct(&w, w.get(c).unwrap());
            (
                get(&rows(), &saved, HEALTH, MODIFIER),
                saved_current(&w, &saved, HEALTH),
            )
        };
        assert_eq!(at(110.0), (20.0, Some(120.0)));
        assert_eq!(at(50.0), (20.0, Some(50.0)));
    }

    /// The save puts every passive back after the write (0x0071BCD5-0x0071BD66) and sets Health's and property 8's
    /// current to what they were (0x0071BDE9, 0x0071BE70): the live creature is as it was before.
    #[test]
    fn a_save_leaves_the_live_creature_as_it_was() {
        let (mut w, c) = holding_passives(&[(7000, true, vec![(HEALTH, 20.0)]), (90200, false, vec![(HEALTH, 20.0)])]);
        let o = w.get_mut(c).unwrap();
        set(&rows(), o, HEALTH, BASE, 100.0);
        set(&rows(), o, HEALTH, MODIFIER, 40.0);
        set(&rows(), o, HEALTH, CURRENT, 130.0);
        let before = w.get(c).unwrap().properties.clone();
        let saved = save_to_struct(&w, w.get(c).unwrap());
        assert_eq!(saved_current(&w, &saved, HEALTH), Some(120.0));
        assert_eq!(w.get(c).unwrap().properties, before);
        assert_eq!(get(&rows(), w.get(c).unwrap(), HEALTH, CURRENT), 130.0);
    }

    /// Runs a script function with the passives' tables; what it left.
    fn run(
        w: &mut World,
        command: u16,
        args: Vec<crate::scripting::value::Value>,
    ) -> Vec<crate::scripting::value::Value> {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        f.data = Some(&Passives);
        let mut machine = Machine::default();
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    #[test]
    fn a_conditional_passive_follows_the_hands_on_equip_and_unequip() {
        use crate::scripting::value::Value::{Int as I, Object as O, String as S};
        let mut w = World::default();
        let c = creature(&mut w);
        let modifier = |w: &World, p| crate::game::combat::property(w.get(c).unwrap(), p, MODIFIER);
        // Dual-Weapon Finesse's passive (5200, Conditional 8: attack +5) with nothing in hand:
        // none.
        run(&mut w, ADD_ABILITY, vec![O(c), I(7000), I(0)]);
        assert_eq!(modifier(&w, 9), 0.0);
        let make = |w: &mut World, resref: &str| {
            let made = run(
                w,
                CREATE_ITEM_ON_OBJECT,
                vec![
                    crate::scripting::value::Value::Resource(Arc::from(resref)),
                    O(c),
                    I(1),
                    S(Arc::from("")),
                    I(0),
                    I(1),
                ],
            );
            let [O(item)] = made[..] else { panic!("{made:?}") };
            item
        };
        let (sword, second, shield) = (make(&mut w, "sword"), make(&mut w, "sword"), make(&mut w, "shield"));
        run(&mut w, EQUIP_ITEM, vec![O(c), O(sword), I(0), I(-1)]);
        assert_eq!(w.get(c).unwrap().creature.passive_condition, Some(1));
        assert_eq!(modifier(&w, 9), 0.0);
        // A second sword in the off hand: dual weapons (8), on.
        run(&mut w, EQUIP_ITEM, vec![O(c), O(second), I(1), I(-1)]);
        assert_eq!(w.get(c).unwrap().creature.passive_condition, Some(8));
        assert_eq!(modifier(&w, 9), 5.0);
        // A shield instead: weapon and shield (2), off.
        run(&mut w, EQUIP_ITEM, vec![O(c), O(shield), I(1), I(-1)]);
        assert_eq!(w.get(c).unwrap().creature.passive_condition, Some(2));
        assert_eq!(modifier(&w, 9), 0.0);
        // The swords again, then the talent removed while dual-wielding: off.
        run(&mut w, EQUIP_ITEM, vec![O(c), O(second), I(1), I(-1)]);
        assert_eq!(modifier(&w, 9), 5.0);
        run(&mut w, REMOVE_ABILITY, vec![O(c), I(7000)]);
        assert_eq!(modifier(&w, 9), 0.0);
        // Gained while dual-wielding: on at once.
        run(&mut w, ADD_ABILITY, vec![O(c), I(7000), I(0)]);
        assert_eq!(modifier(&w, 9), 5.0);
    }

    /// `CCCreature::OnItemUnequipped` (0x006C19F0) reapplies the passives for the weapon condition (`ReapplyPassivesForCondition`
    /// 0x0071B970, CALL at 0x006C1AD5) after the block a lootable corpse skips (0x006C1A76 jumps to 0x006C1ACC, before the
    /// call): the off hand's sword taken off ends the dual-weapon passive, for the living and for a dead creature with loot
    /// in its body bag, whose appearance slot keeps the sword's look.
    #[test]
    fn on_item_unequipped_0x006c19f0_reapplies_the_passives_lootable_corpse_or_not() {
        use crate::animation::character::{NO_BASE_ITEM, slot_of_inventory_slot};
        use crate::scripting::value::Value::{Int as I, Object as O, String as S};
        let mut w = World::default();
        let c = creature(&mut w);
        let modifier = |w: &World, p| crate::game::combat::property(w.get(c).unwrap(), p, MODIFIER);
        run(&mut w, ADD_ABILITY, vec![O(c), I(7000), I(0)]);
        let make = |w: &mut World| {
            let made = run(
                w,
                CREATE_ITEM_ON_OBJECT,
                vec![
                    crate::scripting::value::Value::Resource(Arc::from("sword")),
                    O(c),
                    I(1),
                    S(Arc::from("")),
                    I(0),
                    I(1),
                ],
            );
            let [O(item)] = made[..] else { panic!("{made:?}") };
            item
        };
        let (sword, second) = (make(&mut w), make(&mut w));
        let bag = w.add(ObjectType::Placeable, "bag", "bag", w.module(), Vec3::ZERO);
        let loot = w.add(
            ObjectType::Item,
            "i",
            "i",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        w.get_mut(loot).unwrap().item = Some(crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
            base_item: 2,
            stack: 1,
            ..Default::default()
        }));
        let look = |w: &World| {
            w.get(c)
                .unwrap()
                .creature
                .slot_looks
                .get_slot_base_item(slot_of_inventory_slot(1))
        };
        let mut f = Functions::new(&mut w);
        f.data = Some(&Passives);
        assert!(f.equip(c, sword, 0, -1));
        assert!(f.equip(c, second, 1, -1));
        assert_eq!(modifier(f.world, 9), 5.0);
        assert!(f.unequip(c, second));
        assert_eq!(f.world.get(c).unwrap().creature.passive_condition, Some(1));
        assert_eq!(modifier(f.world, 9), 0.0);
        assert_eq!(look(f.world), NO_BASE_ITEM);
        // Dead, with an item in its bag.
        assert!(f.equip(c, second, 1, -1));
        assert_eq!(modifier(f.world, 9), 5.0);
        let worn = look(f.world);
        assert_ne!(worn, NO_BASE_ITEM);
        f.world.set_dead_for_test(c, true);
        f.world.get_mut(c).unwrap().state.insert("body_bag", bag as i32);
        f.put_in(bag, loot);
        assert!(f.unequip(c, second));
        assert_eq!(look(f.world), worn, "the skipped block");
        assert_eq!(f.world.get(c).unwrap().creature.passive_condition, Some(1));
        assert_eq!(modifier(f.world, 9), 0.0);
    }

    /// A save's modifiers hold the unconditional passives and not the conditional ones (the save `0x0071BA40`); the
    /// restored equipment's on-equips put the conditional ones on for the hands (`0x006C16E0` → `0x0071B970`), and
    /// nothing is applied twice (#303: the hero dual-wielding with Dual-Weapon Finesse, attack and defense +5 short).
    #[test]
    fn a_restored_creature_takes_its_conditional_passives_from_its_restored_weapons() {
        use crate::game::items::saved::{Holding, SavedItem, restore_item};
        use crate::scripting::value::Value::{Int as I, Object as O};
        let mut w = World::default();
        let c = creature(&mut w);
        let modifier = |w: &World, p| crate::game::combat::property(w.get(c).unwrap(), p, MODIFIER);
        // Restored as the save has it: Finesse (7000, conditional) and GOLEM_PROPERTIES (90103: armour +10, defense
        // −10, physical resistance +50, unconditional, so already inside the saved modifiers); attack's modifier 6
        // from elsewhere.
        if let Some(o) = w.get_mut(c) {
            o.abilities.extend([7000, 90103]);
        }
        for (p, m) in [(9, 6.0), (10, -10.0), (11, 10.0), (33, 50.0)] {
            restore_property(&mut w, c, p, 0.0, m, None);
        }
        let mut f = Functions::new(&mut w);
        f.data = Some(&Passives);
        restore_passives(&mut f, c);
        for slot in [0, 1] {
            let sword = SavedItem {
                resref: "sword".into(),
                stack: 1,
                ..Default::default()
            };
            restore_item(&mut f, c, &sword, Holding::Slot { slot, set: 0 });
        }
        assert_eq!(w.get(c).unwrap().creature.passive_condition, Some(8));
        assert_eq!(modifier(&w, 9), 11.0);
        assert_eq!(modifier(&w, 11), 10.0);
        assert_eq!(modifier(&w, 10), -10.0);
        // An ability added afterwards gives its own passive only: the restored ones are not applied again.
        run(&mut w, ADD_ABILITY, vec![O(c), I(90200), I(0)]);
        assert_eq!(modifier(&w, 11), 10.0);
        assert_eq!(modifier(&w, 9), 11.0);
    }

    /// `AddAbility` 0x0071EC8C: a newly added ability's passive is put on (`ApplyPassive(ability, stats +0x1B8, 1)`
    /// 0x0071B600) for the creature's current weapon condition: an unconditional row gives its modifier at once, a row
    /// conditional on dual weapons gives nothing to empty hands; an ability already held puts nothing on again
    /// (0x0071EB21).
    #[test]
    fn add_ability_0x0071eac0_puts_a_new_abilitys_passive_on_for_the_current_condition() {
        use crate::scripting::value::Value::{Int as I, Object as O};
        let mut w = World::default();
        let c = creature(&mut w);
        let modifier = |w: &World, p| crate::game::combat::property(w.get(c).unwrap(), p, MODIFIER);
        run(&mut w, ADD_ABILITY, vec![O(c), I(90103), I(0)]);
        assert_eq!(modifier(&w, 11), 10.0);
        run(&mut w, ADD_ABILITY, vec![O(c), I(7000), I(0)]);
        assert_eq!(
            modifier(&w, 9),
            0.0,
            "conditional on dual weapons: none for empty hands"
        );
        run(&mut w, ADD_ABILITY, vec![O(c), I(90103), I(0)]);
        assert_eq!(modifier(&w, 11), 10.0, "held: not put on twice");
    }

    /// An animation tree is applied for the first ability that wants it and removed with the last (`AddAbility` 0x0071EAC0 and
    /// `RemoveAbility` 0x0071EF00 count them by name), so abilities sharing one never apply or drop it twice.
    #[test]
    fn a_shared_animation_tree_is_applied_once_and_removed_with_the_last_ability() {
        use crate::scripting::value::Value::{Int as I, Object as O};
        let mut w = World::default();
        let c = creature(&mut w);
        let orders = |w: &World| -> Vec<(i32, String)> {
            w.get(c)
                .unwrap()
                .creature
                .tree_orders
                .iter()
                .filter_map(|t| match t {
                    TreeOrder::Apply { kind, name } if name == "tree_a" => Some((*kind, name.clone())),
                    _ => None,
                })
                .collect()
        };
        run(&mut w, ADD_ABILITY, vec![O(c), I(90103), I(0)]);
        run(&mut w, ADD_ABILITY, vec![O(c), I(90200), I(0)]);
        assert_eq!(orders(&w), [(0, "tree_a".to_owned())], "applied once for two abilities");
        run(&mut w, REMOVE_ABILITY, vec![O(c), I(90103)]);
        assert_eq!(orders(&w).len(), 1, "still wanted by the other");
        run(&mut w, REMOVE_ABILITY, vec![O(c), I(90200)]);
        assert_eq!(orders(&w), [(0, "tree_a".to_owned()), (2, "tree_a".to_owned())]);
    }

    #[test]
    fn an_items_ability_keeps_its_passive_and_clearing_keeps_the_modifiers() {
        use crate::scripting::value::Value::{Int as I, Object as O};
        let mut w = World::default();
        let c = creature(&mut w);
        let modifier = |w: &World, p| crate::game::combat::property(w.get(c).unwrap(), p, MODIFIER);
        // An item's ability is given by the equipment, not by AddAbility (the command refuses AbilityType 4, 0x00669AB0).
        run(&mut w, ADD_ABILITY, vec![O(c), I(90104), I(0)]);
        assert!(!w.get(c).unwrap().abilities.contains(&90104));
        w.get_mut(c).unwrap().abilities.add_ability(90104);
        {
            let mut f = Functions::new(&mut w);
            f.data = Some(&Passives);
            f.sync_passives(c);
        }
        assert_eq!(modifier(&w, 11), 10.0);
        // RemoveAbility of an item's ability: refused, the passive kept.
        run(&mut w, REMOVE_ABILITY, vec![O(c), I(90104)]);
        assert!(w.get(c).unwrap().abilities.contains(&90104));
        assert_eq!(modifier(&w, 11), 10.0);
        // ClearCreatureProperties: the bases back to their defaults, the modifiers kept.
        run(
            &mut w,
            SET_CREATURE_PROPERTY,
            vec![O(c), I(11), crate::scripting::value::Value::Float(4.0), I(BASE)],
        );
        assert_eq!(get(&Rows::new(), w.get(c).unwrap(), 11, BASE), 4.0);
        run(&mut w, CLEAR_CREATURE_PROPERTIES, vec![O(c)]);
        assert_eq!(get(&Rows::new(), w.get(c).unwrap(), 11, BASE), 0.0);
        assert_eq!(modifier(&w, 11), 10.0);
        assert_eq!(modifier(&w, 33), 50.0);
        // A health passive put on at full health raises the current with the maximum; at less
        // than full, not.
        let health = |w: &World, kind| get(&Rows::new(), w.get(c).unwrap(), 7, kind);
        run(&mut w, ADD_ABILITY, vec![O(c), I(90200), I(0)]);
        assert_eq!((health(&w, CURRENT), health(&w, TOTAL)), (21.0, 21.0));
        run(&mut w, REMOVE_ABILITY, vec![O(c), I(90200)]);
        run(
            &mut w,
            SET_CREATURE_PROPERTY,
            vec![O(c), I(7), crate::scripting::value::Value::Float(10.0), I(BASE)],
        );
        run(
            &mut w,
            SET_CREATURE_PROPERTY,
            vec![O(c), I(7), crate::scripting::value::Value::Float(5.0), I(CURRENT)],
        );
        run(&mut w, ADD_ABILITY, vec![O(c), I(90200), I(0)]);
        assert_eq!((health(&w, CURRENT), health(&w, TOTAL)), (5.0, 30.0));
    }

    /// Fixture: an attribute whose Min (5) is above 0.
    const RESET_MIN_ABOVE_ZERO: i32 = 1;
    /// Fixture: an attribute whose Min (-10) is below 0.
    const RESET_MIN_BELOW_ZERO: i32 = 2;
    /// Fixture: an attribute whose Max (10) is below its Min (20).
    const RESET_MAX_BELOW_MIN: i32 = 3;
    /// Fixture: a depletable with Min 50 and no engine link.
    const RESET_DEPLETABLE: i32 = 8;
    /// Fixture: a heroic attribute of the creature's own heroic set.
    const RESET_HEROIC: i32 = HEROIC_FIRST + 1;

    /// Rows for `ResetToDefaults` (0x00795C10): attributes with Min above 0, below 0 and above Max, health (Min 1) and a
    /// depletable of Min 50, both with no engine link, and a heroic attribute.
    fn reset_rows() -> Rows {
        let row = |kind, min, max| Row {
            kind,
            min,
            max,
            link: 0,
            regen: 0,
            regen_combat: 0,
        };
        Rows::from([
            (RESET_MIN_ABOVE_ZERO, row(Kind::Attribute, 5.0, 100.0)),
            (RESET_MIN_BELOW_ZERO, row(Kind::Attribute, -10.0, 100.0)),
            (RESET_MAX_BELOW_MIN, row(Kind::Attribute, 20.0, 10.0)),
            (crate::game::combat::HEALTH, row(Kind::Depletable, 1.0, 9999.0)),
            (RESET_DEPLETABLE, row(Kind::Depletable, 50.0, 9999.0)),
            (RESET_HEROIC, row(Kind::Attribute, 0.0, 100.0)),
        ])
    }

    /// A creature over `reset_rows()`, with no modifiers, cleared by ClearCreatureProperties (0x0066BE50 into 0x00795C10)
    /// after `seed` set its properties.
    fn reset_creature(seed: impl FnOnce(&mut World, u32)) -> (World, u32) {
        use crate::scripting::value::Value::Object as O;
        let mut w = World {
            property_rows: Some(Arc::new(reset_rows())),
            ..Default::default()
        };
        let c = creature(&mut w);
        seed(&mut w, c);
        run(&mut w, CLEAR_CREATURE_PROPERTIES, vec![O(c)]);
        (w, c)
    }

    /// `CreatureProperties::ResetToDefaults` (0x00795C10, 0x00795C43-0x00795D27): each base becomes max(Min, 0) and then no
    /// more than Max, by the property's SetBase (slot +0x10, 0x00795D5A).
    #[test]
    fn reset_to_defaults_0x00795c10_sets_each_base_to_max_of_min_and_zero_within_max() {
        let (w, c) = reset_creature(|w, c| {
            for p in [RESET_MIN_ABOVE_ZERO, RESET_MIN_BELOW_ZERO, RESET_MAX_BELOW_MIN] {
                restore_property(w, c, p, 70.0, 0.0, None);
            }
        });
        assert_eq!(property(&w, c, RESET_MIN_ABOVE_ZERO, BASE), 5.0);
        assert_eq!(property(&w, c, RESET_MIN_BELOW_ZERO, BASE), 0.0);
        assert_eq!(property(&w, c, RESET_MAX_BELOW_MIN, BASE), 10.0);
    }

    /// `CreatureProperties::ResetToDefaults` (0x00795C10): a depletable's current is set to its default (SetCurrent, slot
    /// +0x2C at 0x00795D88), from above or below it.
    #[test]
    fn reset_to_defaults_0x00795c10_sets_a_depletables_current_to_its_default() {
        let (w, c) = reset_creature(|w, c| {
            restore_property(w, c, crate::game::combat::HEALTH, 200.0, 0.0, Some(150.0));
            restore_property(w, c, RESET_DEPLETABLE, 200.0, 0.0, Some(10.0));
        });
        assert_eq!(property(&w, c, crate::game::combat::HEALTH, CURRENT), 1.0);
        assert_eq!(property(&w, c, RESET_DEPLETABLE, BASE), 50.0);
        assert_eq!(property(&w, c, RESET_DEPLETABLE, CURRENT), 50.0);
    }

    /// `CreatureProperties::ResetToDefaults` (0x00795C10): the current is set through the depletable's SetCurrent
    /// (0x0079C8D0), within its minimum and its new total. A modifier below 0 does not take it under the default: the
    /// total holds at the row's Min, which the default is.
    #[test]
    fn reset_to_defaults_0x00795c10_puts_a_depletables_current_at_its_default_under_a_negative_modifier() {
        let (w, c) = reset_creature(|w, c| {
            restore_property(w, c, RESET_DEPLETABLE, 200.0, -30.0, Some(150.0));
        });
        assert_eq!(property(&w, c, RESET_DEPLETABLE, MODIFIER), -30.0);
        assert_eq!(property_total(&w, c, RESET_DEPLETABLE), 50.0, "50 less 30, held at Min");
        assert_eq!(property(&w, c, RESET_DEPLETABLE, CURRENT), 50.0);
    }

    /// `CreatureProperties::ResetToDefaults` (0x00795C10) calls only SetBase and SetCurrent: each modifier is kept, and the
    /// total is the default base plus it.
    #[test]
    fn reset_to_defaults_0x00795c10_keeps_the_modifiers() {
        let (w, c) = reset_creature(|w, c| {
            restore_property(w, c, RESET_MIN_ABOVE_ZERO, 70.0, 8.0, None);
            restore_property(w, c, crate::game::combat::HEALTH, 200.0, 40.0, Some(150.0));
        });
        assert_eq!(property(&w, c, RESET_MIN_ABOVE_ZERO, MODIFIER), 8.0);
        assert_eq!(property_total(&w, c, RESET_MIN_ABOVE_ZERO), 13.0);
        assert_eq!(property(&w, c, crate::game::combat::HEALTH, MODIFIER), 40.0);
        assert_eq!(property_total(&w, c, crate::game::combat::HEALTH), 41.0);
        assert_eq!(property(&w, c, crate::game::combat::HEALTH, CURRENT), 1.0);
    }

    /// ClearCreatureProperties resets the stats' own set (+0x190, 0x0066BE50 into 0x00795C10) alone: a heroic property
    /// (1000 and up) and a party-wide one (2000 and up) keep their values.
    #[test]
    fn reset_to_defaults_0x00795c10_leaves_the_heroic_and_party_properties() {
        let party = PARTY_FIRST + 3;
        let (w, c) = reset_creature(|w, c| {
            w.get_mut(c).unwrap().properties.insert((RESET_HEROIC, BASE), 42.0);
            w.party_properties.insert((party, BASE), 7.0);
            restore_property(w, c, RESET_MIN_ABOVE_ZERO, 70.0, 0.0, None);
        });
        assert_eq!(w.get(c).unwrap().properties[&(RESET_HEROIC, BASE)], 42.0);
        assert_eq!(w.party_properties[&(party, BASE)], 7.0);
        assert_eq!(property(&w, c, RESET_MIN_ABOVE_ZERO, BASE), 5.0);
    }

    /// `CreatureProperties::ResetToDefaultsFromTemplate` (0x00795E20, the template and context dropped, into 0x00795C10):
    /// a creature made from a template holds each own property at its default before anything sets it, max(Min, 0) within
    /// Max, a depletable's current the same.
    #[test]
    fn reset_to_defaults_from_template_0x00795e20_starts_each_property_at_its_default() {
        let mut w = World {
            property_rows: Some(Arc::new(reset_rows())),
            ..Default::default()
        };
        let c = creature(&mut w);
        assert_eq!(property(&w, c, RESET_MIN_ABOVE_ZERO, BASE), 5.0);
        assert_eq!(property(&w, c, RESET_MIN_BELOW_ZERO, BASE), 0.0);
        assert_eq!(property(&w, c, RESET_MAX_BELOW_MIN, BASE), 10.0);
        assert_eq!(property(&w, c, crate::game::combat::HEALTH, BASE), 1.0);
        assert_eq!(property(&w, c, crate::game::combat::HEALTH, CURRENT), 1.0);
        assert_eq!(property(&w, c, RESET_DEPLETABLE, BASE), 50.0);
        assert_eq!(property(&w, c, RESET_DEPLETABLE, CURRENT), 50.0);
    }

    /// `CreatureProperties::ResetToDefaultsFromTemplate` (0x00795E20): a creature made from a template has no modifier, so
    /// each total is its default base (with no engine link here).
    #[test]
    fn reset_to_defaults_from_template_0x00795e20_leaves_no_modifier() {
        let mut w = World {
            property_rows: Some(Arc::new(reset_rows())),
            ..Default::default()
        };
        let c = creature(&mut w);
        for (p, total) in [
            (RESET_MIN_ABOVE_ZERO, 5.0),
            (RESET_MIN_BELOW_ZERO, 0.0),
            (crate::game::combat::HEALTH, 1.0),
            (RESET_DEPLETABLE, 50.0),
        ] {
            assert_eq!(property(&w, c, p, MODIFIER), 0.0);
            assert_eq!(property_total(&w, c, p), total);
        }
    }

    /// `CreatureProperties::ResetToDefaults` (0x00795C10): an attribute's SetCurrent stores nothing, so its current still
    /// reads `CreatureProperty::GetCurrent`'s -1 (0x00795940).
    #[test]
    fn reset_to_defaults_0x00795c10_gives_a_non_depletable_no_current() {
        let (w, c) = reset_creature(|w, c| restore_property(w, c, RESET_MIN_ABOVE_ZERO, 70.0, 0.0, None));
        assert_eq!(property(&w, c, RESET_MIN_ABOVE_ZERO, CURRENT), NON_DEPLETABLE_CURRENT);
    }

    #[test]
    fn an_abilitys_passive_goes_on_the_modifiers_and_off_again() {
        use crate::scripting::machine::{Machine, Op, Script};
        use crate::scripting::value::Value;
        let mut w = World::default();
        let c = creature(&mut w);
        // A template's ability (as a placed creature has it before its spawn), synced once:
        // Valor's armour 13 from his items, defense +4 from his shield, as in play.
        w.get_mut(c).unwrap().abilities.add_ability(90103);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Passives);
        f.update_property(c, 11, MODIFIER, 13.0);
        f.update_property(c, 10, MODIFIER, 4.0);
        f.sync_passives(c);
        f.sync_passives(c);
        let modifier = |w: &World, p| crate::game::combat::property(w.get(c).unwrap(), p, MODIFIER);
        assert_eq!(modifier(&w, 11), 23.0);
        assert_eq!(modifier(&w, 10), -6.0);
        assert_eq!(modifier(&w, 33), 50.0);
        // AddAbility of one with no passive, and of a conditional one: nothing more;
        // RemoveAbility of the golem's: its passive off.
        let run = |w: &mut World, command, args: Vec<Value>| {
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command,
                args: args.len() as u8,
            });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut f = Functions::new(w);
            f.data = Some(&Passives);
            Machine::default().run(&script, &mut f).unwrap();
        };
        run(
            &mut w,
            ADD_ABILITY,
            vec![Value::Object(c), Value::Int(200254), Value::Int(0)],
        );
        run(
            &mut w,
            ADD_ABILITY,
            vec![Value::Object(c), Value::Int(7000), Value::Int(0)],
        );
        assert_eq!(modifier(&w, 11), 23.0);
        assert_eq!(modifier(&w, 9), 0.0);
        run(&mut w, REMOVE_ABILITY, vec![Value::Object(c), Value::Int(90103)]);
        assert_eq!(modifier(&w, 11), 13.0);
        assert_eq!(modifier(&w, 10), 4.0);
        assert_eq!(modifier(&w, 33), 0.0);
        // Added again: on again, once.
        run(
            &mut w,
            ADD_ABILITY,
            vec![Value::Object(c), Value::Int(90103), Value::Int(0)],
        );
        assert_eq!(modifier(&w, 11), 23.0);
    }

    /// A creature holding `ability`, its weapon condition `condition`, with its passive synced (`ApplyPassive(ability,
    /// condition, 1)`); `setup` runs on it first.
    fn passive_synced(w: &mut World, ability: i32, condition: i32, setup: impl FnOnce(&mut Object)) -> u32 {
        let c = creature(w);
        let o = w.get_mut(c).unwrap();
        o.creature.passive_condition = Some(condition);
        setup(o);
        o.abilities.add_ability(ability);
        let mut f = Functions::new(w);
        f.data = Some(&Passives);
        f.sync_passives(c);
        c
    }

    /// Takes `ability` off a creature (`ApplyPassive(ability, condition, 0)`, as `RemoveAbility` 0x0071EF00 does).
    fn passive_removed(w: &mut World, c: u32, ability: i32) {
        w.get_mut(c).unwrap().abilities.remove(&ability);
        let mut f = Functions::new(w);
        f.data = Some(&Passives);
        f.sync_passives(c);
    }

    /// Health with a Min of 0 and no engine link, so a passive can take its total to 0.
    fn health_from_zero() -> Arc<Rows> {
        let mut rows = Rows::new();
        rows.insert(
            HEALTH,
            Row {
                kind: Kind::Depletable,
                min: 0.0,
                max: 9999.0,
                link: 0,
                regen: 0,
                regen_combat: 0,
            },
        );
        Arc::new(rows)
    }

    /// abi_base's Passive_ID 0, or no cell (`CRules::GetInt` leaves its 0), ends `ApplyPassive` at 0x0071B664: no modifier.
    #[test]
    fn apply_passive_0x0071b600_gives_nothing_for_an_ability_with_no_passive() {
        let mut w = World::default();
        for ability in [200254, 999] {
            let c = passive_synced(&mut w, ability, NO_CONDITION, |_| {});
            for p in [9, 10, 11, 33] {
                assert_eq!(property(&w, c, p, MODIFIER), 0.0);
            }
        }
    }

    /// The loop also leaves at the first Modifier that cannot be read (0x0071B7F8), so the pairs after it give nothing.
    #[test]
    fn apply_passive_0x0071b600_gives_nothing_past_an_unreadable_modifier() {
        let mut w = World::default();
        let c = passive_synced(&mut w, 7200, NO_CONDITION, |_| {});
        assert_eq!(property(&w, c, 9, MODIFIER), 0.0);
        assert_eq!(property(&w, c, 10, MODIFIER), 0.0);
    }

    /// A row with Conditional 0 gives its modifiers for every condition (0x0071B6B5 to 0x0071B6E8). A conditional row gives
    /// them only for a condition of 1, 2, 4, 8 or 16 whose bit Conditional has: every other condition is the jump table's
    /// default (0x0071B6C4), which leaves the factor at 0.
    #[test]
    fn apply_passive_0x0071b600_gives_a_conditional_row_only_for_a_single_bit_it_has() {
        let mut w = World::default();
        for condition in [1, 2, 4, 8, 16, 12, NO_CONDITION] {
            let c = passive_synced(&mut w, 90103, condition, |_| {});
            assert_eq!(property(&w, c, 11, MODIFIER), 10.0, "condition {condition}");
            // Finesse (5200, Conditional 8: attack +5).
            let d = passive_synced(&mut w, 7000, condition, |_| {});
            let expected = if condition == 8 { 5.0 } else { 0.0 };
            assert_eq!(property(&w, d, 9, MODIFIER), expected, "condition {condition}");
            // Conditional 12 (attack +3): bits 4 and 8, each alone; 12 itself is no single bit.
            let e = passive_synced(&mut w, 7100, condition, |_| {});
            let expected = if matches!(condition, 4 | 8) { 3.0 } else { 0.0 };
            assert_eq!(property(&w, e, 9, MODIFIER), expected, "condition {condition}");
        }
    }

    /// `AddModifier(p, v, 1)` (flag pushed at 0x0071B82F): a passive that takes health from above 0 to 0 kills, with the
    /// death effect the flag asks for (`OnHealthChanged` 0x006BC4B0). Taking one off adds with the same flag.
    #[test]
    fn apply_passive_0x0071b600_kills_with_a_health_it_takes_to_zero() {
        let mut w = World {
            property_rows: Some(health_from_zero()),
            ..Default::default()
        };
        let rows = health_from_zero();
        // TRAIT_FRAGILE's health -20 on a health of 20.
        let c = passive_synced(&mut w, 150001, NO_CONDITION, |o| {
            set(&rows, o, HEALTH, BASE, 20.0);
            set(&rows, o, HEALTH, CURRENT, 20.0);
        });
        assert_eq!(property(&w, c, HEALTH, CURRENT), 0.0);
        assert!(w.is_dead(c));
        assert_eq!(death_effects(&w, c), 1);
        // A health +20 passive, the base then 0 and the current 20: taken off, the total and current fall to 0.
        let d = passive_synced(&mut w, 90200, NO_CONDITION, |o| {
            set(&rows, o, HEALTH, BASE, 20.0);
            set(&rows, o, HEALTH, CURRENT, 20.0);
        });
        set(&rows, w.get_mut(d).unwrap(), HEALTH, BASE, 0.0);
        assert_eq!(property(&w, d, HEALTH, CURRENT), 20.0);
        assert_eq!(death_effects(&w, d), 0);
        passive_removed(&mut w, d, 90200);
        assert_eq!(property(&w, d, HEALTH, CURRENT), 0.0);
        assert_eq!(death_effects(&w, d), 1);
    }

    /// A health passive put on a creature at full health raises its current with its maximum (`SetCurrent(7, current +
    /// Modifier, 0)` at 0x0071B8C3, where the truncated current is the old maximum, 0x0071B897). One short of full is not.
    #[test]
    fn apply_passive_0x0071b600_keeps_a_full_health_full() {
        let mut w = World::default();
        let rows = Rows::new();
        let full = passive_synced(&mut w, 90200, NO_CONDITION, |o| {
            set(&rows, o, HEALTH, BASE, 100.0);
            set(&rows, o, HEALTH, CURRENT, 100.0);
        });
        assert_eq!(property(&w, full, HEALTH, TOTAL), 120.0);
        assert_eq!(property(&w, full, HEALTH, CURRENT), 120.0);
        let short = passive_synced(&mut w, 90200, NO_CONDITION, |o| {
            set(&rows, o, HEALTH, BASE, 100.0);
            set(&rows, o, HEALTH, CURRENT, 50.0);
        });
        assert_eq!(property(&w, short, HEALTH, TOTAL), 120.0);
        assert_eq!(property(&w, short, HEALTH, CURRENT), 50.0);
    }

    /// Taking a passive off never moves the current with the maximum (`apply` tested at 0x0071B873): TRAIT_FRAGILE taken
    /// off a creature full at 80 raises its maximum to 100 and leaves its current at 80.
    #[test]
    fn apply_passive_0x0071b600_taken_off_leaves_the_current() {
        let mut w = World::default();
        let rows = Rows::new();
        let c = passive_synced(&mut w, 150001, NO_CONDITION, |o| set(&rows, o, HEALTH, BASE, 100.0));
        set(&rows, w.get_mut(c).unwrap(), HEALTH, CURRENT, 80.0);
        assert_eq!(property(&w, c, HEALTH, TOTAL), 80.0);
        passive_removed(&mut w, c, 150001);
        assert_eq!(property(&w, c, HEALTH, TOTAL), 100.0);
        assert_eq!(property(&w, c, HEALTH, CURRENT), 80.0);
    }

    /// Puts a longsword (bitm_base 2) in `c`'s main hand and, with `dual`, another in its off hand: condition 1 or 8.
    fn hold_swords(w: &mut World, c: u32, dual: bool) {
        let main = hand_item(w, 2);
        w.get_mut(c)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_MAIN, main);
        if dual {
            let off = hand_item(w, 2);
            w.get_mut(c)
                .unwrap()
                .equipped
                .insert(crate::game::items::SLOT_OFFHAND, off);
        } else {
            w.get_mut(c).unwrap().equipped.remove(&crate::game::items::SLOT_OFFHAND);
        }
    }

    /// `ReapplyPassivesForCondition` (0x0071B970), as the on-equip and on-unequip call it.
    fn reapply(w: &mut World, c: u32) {
        let mut f = Functions::new(w);
        f.data = Some(&Passives);
        f.weapons_changed(c);
    }

    /// The hands' condition the same as the stored one: nothing is walked (JZ at 0x0071B982). An ability held whose
    /// passive is not on stays off.
    #[test]
    fn reapply_passives_for_condition_0x0071b970_does_nothing_for_the_same_condition() {
        let mut w = World::default();
        let c = passive_synced(&mut w, 7000, 8, |_| {});
        hold_swords(&mut w, c, true);
        w.get_mut(c).unwrap().abilities.add_ability(90103);
        reapply(&mut w, c);
        assert_eq!(property(&w, c, 9, MODIFIER), 5.0);
        assert_eq!(property(&w, c, 11, MODIFIER), 0.0);
        assert_eq!(w.get(c).unwrap().creature.passive_condition, Some(8));
    }

    /// At a change of condition each passive comes off for the old one and on for the new (0x0071B9DD, 0x0071BA09): Finesse
    /// (Conditional 8, attack +5) goes on with dual swords and off with one.
    #[test]
    fn reapply_passives_for_condition_0x0071b970_moves_a_conditional_passive_with_the_hands() {
        let mut w = World::default();
        let c = passive_synced(&mut w, 7000, NO_CONDITION, |_| {});
        assert_eq!(property(&w, c, 9, MODIFIER), 0.0);
        hold_swords(&mut w, c, true);
        reapply(&mut w, c);
        assert_eq!(property(&w, c, 9, MODIFIER), 5.0);
        hold_swords(&mut w, c, false);
        reapply(&mut w, c);
        assert_eq!(property(&w, c, 9, MODIFIER), 0.0);
    }

    /// An unconditional passive taken off and put on again at a change of condition nets to what it was.
    #[test]
    fn reapply_passives_for_condition_0x0071b970_leaves_an_unconditional_passive_as_it_was() {
        let mut w = World::default();
        let c = passive_synced(&mut w, 90103, NO_CONDITION, |_| {});
        for dual in [true, false] {
            hold_swords(&mut w, c, dual);
            reapply(&mut w, c);
            assert_eq!(property(&w, c, 11, MODIFIER), 10.0);
            assert_eq!(property(&w, c, 10, MODIFIER), -10.0);
            assert_eq!(property(&w, c, 33, MODIFIER), 50.0);
        }
    }

    /// The new condition is stored after the walk (0x0071BA2B): a second call with the same hands changes nothing, and the
    /// next change takes off what this one put on.
    #[test]
    fn reapply_passives_for_condition_0x0071b970_stores_the_new_condition() {
        let mut w = World::default();
        let c = passive_synced(&mut w, 7000, NO_CONDITION, |_| {});
        hold_swords(&mut w, c, true);
        reapply(&mut w, c);
        assert_eq!(w.get(c).unwrap().creature.passive_condition, Some(8));
        reapply(&mut w, c);
        assert_eq!(property(&w, c, 9, MODIFIER), 5.0);
        hold_swords(&mut w, c, false);
        reapply(&mut w, c);
        assert_eq!(w.get(c).unwrap().creature.passive_condition, Some(1));
        assert_eq!(property(&w, c, 9, MODIFIER), 0.0);
    }

    /// The fourth vector, the item abilities (stats +0x180), is walked too: an item's ability with a conditional passive
    /// follows the hands.
    #[test]
    fn reapply_passives_for_condition_0x0071b970_walks_the_item_abilities() {
        let mut w = World::default();
        let c = passive_synced(&mut w, 7300, NO_CONDITION, |_| {});
        hold_swords(&mut w, c, true);
        reapply(&mut w, c);
        assert_eq!(property(&w, c, 9, MODIFIER), 5.0);
    }

    /// Each ability's passive comes off and goes on again before the next's (0x0071B9B0 to 0x0071BA1A): a full creature with
    /// an unconditional health +20 (a talent) and a conditional attack +5 (an item's) stays full at its maximum when
    /// the condition changes.
    #[test]
    fn reapply_passives_for_condition_0x0071b970_keeps_a_full_health_full() {
        let mut w = World::default();
        let rows = Rows::new();
        let c = passive_synced(&mut w, 90200, NO_CONDITION, |o| {
            set(&rows, o, HEALTH, BASE, 100.0);
            set(&rows, o, HEALTH, CURRENT, 100.0);
        });
        w.get_mut(c).unwrap().abilities.add_ability(7300);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Passives);
        f.sync_passives(c);
        assert_eq!(property(&w, c, HEALTH, CURRENT), 120.0);
        hold_swords(&mut w, c, true);
        reapply(&mut w, c);
        assert_eq!(property(&w, c, HEALTH, TOTAL), 120.0);
        assert_eq!(property(&w, c, HEALTH, CURRENT), 120.0);
        assert_eq!(property(&w, c, 9, MODIFIER), 5.0);
    }

    /// With the ability's add (`AddAbility` 0x0071EAC0, which puts the passive on and counts its animation tree): an
    /// ability of a template whose weapons are equipped before its passives are synced has its passive on once, for the
    /// hands' condition, and its tree applied once.
    #[test]
    fn reapply_passives_for_condition_0x0071b970_leaves_an_ability_not_yet_synced_to_its_add() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.get_mut(c).unwrap().abilities.add_ability(7000);
        hold_swords(&mut w, c, true);
        reapply(&mut w, c);
        assert_eq!(w.get(c).unwrap().creature.passive_condition, Some(8));
        let mut f = Functions::new(&mut w);
        f.data = Some(&Passives);
        f.sync_passives(c);
        assert_eq!(property(&w, c, 9, MODIFIER), 5.0);
        let applied = w.get(c).unwrap().creature.tree_orders.iter();
        assert_eq!(
            applied
                .filter(|o| matches!(o, TreeOrder::Apply { kind: 0, .. }))
                .count(),
            1
        );
    }

    /// TRAIT_FRAGILE's health -20 on a template creature (health at its Min, 1, before its spawn's
    /// scaling) leaves it alive: ApplyPassive (0x0071B600) moves the current only where the
    /// maximum (vtable +0x128, the TOTAL truncated) changed and the current after the modifier is
    /// the old maximum. The bec210 estate's guards (#223) carry it and died at their placing.
    #[test]
    fn a_fragile_template_creature_lives_to_be_scaled() {
        let mut w = World::default();
        let c = creature(&mut w);
        let health = |w: &World, kind| get(&Rows::new(), w.get(c).unwrap(), 7, kind);
        w.get_mut(c).unwrap().abilities.add_ability(150001);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Passives);
        f.sync_passives(c);
        assert_eq!(
            (health(&w, MODIFIER), health(&w, TOTAL), health(&w, CURRENT)),
            (-20.0, 1.0, 1.0)
        );
        assert!(!w.is_dead(c));
        // The spawn's AS_SetDepletable: the base, then the current filled to the total.
        let o = w.get_mut(c).unwrap();
        set(&Rows::new(), o, 7, BASE, 100.0);
        let total = get(&Rows::new(), o, 7, TOTAL);
        set(&Rows::new(), o, 7, CURRENT, total);
        assert_eq!((health(&w, TOTAL), health(&w, CURRENT)), (80.0, 80.0));
        // Put on a creature at full health: the maximum falls, the current is pulled down to it by
        // the modifier's clamp, which is no longer the old maximum, so it is not lowered again.
        let d = creature(&mut w);
        let o = w.get_mut(d).unwrap();
        set(&Rows::new(), o, 7, BASE, 100.0);
        set(&Rows::new(), o, 7, CURRENT, 100.0);
        o.abilities.add_ability(150001);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Passives);
        f.sync_passives(d);
        let o = w.get(d).unwrap();
        assert_eq!(
            (get(&Rows::new(), o, 7, TOTAL), get(&Rows::new(), o, 7, CURRENT)),
            (80.0, 80.0)
        );
    }

    /// The derived model: IsDead is health at or below 0 (0x00695300), so health set above 0 on a
    /// dead creature (the scripts' resurrection) brings it back with nothing to clear, health set
    /// to 0 reads dead at once, and a base change leaves a dead creature's current at 0.
    #[test]
    fn health_above_zero_brings_the_dead_back() {
        let rows = rows();
        let mut w = World {
            property_rows: Some(Arc::new(rows.clone())),
            ..Default::default()
        };
        let c = w.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
        let o = w.get_mut(c).unwrap();
        o.properties.insert((7, BASE), 100.0);
        o.properties.insert((7, CURRENT), 0.0);
        assert!(w.is_dead(c));
        set(&rows, w.get_mut(c).unwrap(), 7, CURRENT, 25.0);
        assert!(!w.is_dead(c));
        assert_eq!(w.health_of(c), 25);
        set(&rows, w.get_mut(c).unwrap(), 7, CURRENT, 0.0);
        assert!(w.is_dead(c));
        // A base change on the dead does not revive them.
        set(&rows, w.get_mut(c).unwrap(), 7, BASE, 120.0);
        assert!(w.is_dead(c));
        // Under 1 truncates to 0: dead.
        set(&rows, w.get_mut(c).unwrap(), 7, CURRENT, 0.4);
        assert!(w.is_dead(c));
    }

    /// A world with properties.gda's rows() read, and a creature in it whose Health's total is 50 (CON 10, base 50).
    fn is_dead_world() -> (World, u32) {
        let mut w = World {
            property_rows: Some(Arc::new(rows())),
            ..Default::default()
        };
        let c = creature(&mut w);
        let o = w.get_mut(c).unwrap();
        set(&rows(), o, 6, BASE, 10.0);
        set(&rows(), o, crate::game::combat::HEALTH, BASE, 50.0);
        (w, c)
    }

    /// `CCObject::ForScript_IsDead` (0x00695300): a creature's slot +0x120 is its health current as an int, truncated, and
    /// dead is that int at or below 0 (SETLE at 0x0069530E): any current under 1 is dead.
    #[test]
    fn for_script_is_dead_0x00695300_of_a_creature_truncates_its_health() {
        let (mut w, c) = is_dead_world();
        for current in [0.0, 0.4, 0.99] {
            set(
                &rows(),
                w.get_mut(c).unwrap(),
                crate::game::combat::HEALTH,
                CURRENT,
                current,
            );
            assert!(w.is_dead(c), "current {current}");
        }
    }

    /// `CCObject::ForScript_IsDead` (0x00695300): the test is the int at or below 0, so a health current of exactly 1 (or
    /// more) is alive.
    #[test]
    fn for_script_is_dead_0x00695300_of_a_creature_at_one_health_is_alive() {
        let (mut w, c) = is_dead_world();
        for current in [1.0, 1.5, 50.0] {
            set(
                &rows(),
                w.get_mut(c).unwrap(),
                crate::game::combat::HEALTH,
                CURRENT,
                current,
            );
            assert!(!w.is_dead(c), "current {current}");
        }
    }

    /// `CCObject::ForScript_IsDead` (0x00695300) on a placeable: its slot +0x120 is `CCPlaceable::GetHealth` (0x00750F50, the
    /// health at +0x66C), so one with no health set (0) or a negative one is dead and one with health above 0 is not.
    #[test]
    fn for_script_is_dead_0x00695300_of_a_placeable_reads_its_health() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        assert!(w.is_dead(p));
        for (health, dead) in [(1, false), (0, true), (-3, true), (20, false)] {
            w.get_mut(p).unwrap().state.insert("health", health);
            assert_eq!(w.is_dead(p), dead, "health {health}");
        }
    }

    /// `CCPlaceable::GetHealth` (0x00750F50): the int at +0x66C as it was set, with no clamping.
    #[test]
    fn get_health_0x00750f50_answers_the_placeable_health_as_set() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        for health in [30, 1, 0, -2, 40000] {
            w.get_mut(p).unwrap().state.insert("health", health);
            assert_eq!(w.health_of(p), health);
        }
    }

    /// `CCPlaceable::GetHealth` (0x00750F50) of a placeable with no health set: `InitFields` zeroes +0x66C (0x0074EEC4).
    #[test]
    fn get_health_0x00750f50_of_a_placeable_with_none_set_is_0() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        assert_eq!(w.health_of(p), 0);
    }

    /// `CCPlaceable::GetHealth` (0x00750F50) reads +0x66C only: the maximum (+0x670) neither replaces nor bounds it.
    #[test]
    fn get_health_0x00750f50_is_apart_from_the_maximum() {
        use crate::world::objects::MAX_HEALTH;
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert(MAX_HEALTH, 70);
        assert_eq!(w.health_of(p), 0);
        w.get_mut(p).unwrap().state.insert("health", 90);
        assert_eq!(w.health_of(p), 90);
    }

    /// A creature's maximum health as the scripts read it: Deprecated_GetMaxHealth (0x0065A2C0), the creature's slot +0x128,
    /// `CCCreature::GetMaxHealth` (0x006AB530).
    fn max_health(w: &mut World, c: u32) -> Vec<Value> {
        crate::test_support::call(
            w,
            c,
            crate::scripting::commands::names::DEPRECATED_GET_MAX_HEALTH,
            &[Value::Object(c)],
        )
    }

    /// `CCCreature::GetMaxHealth` (0x006AB530): Health's (7) total through its slot +0xC, the base, the modifier and the
    /// CON share (5 a point above 10), as an int.
    #[test]
    fn get_max_health_0x006ab530_is_healths_total() {
        let (mut w, c) = is_dead_world();
        let o = w.get_mut(c).unwrap();
        set(&rows(), o, 6, BASE, 14.0);
        set(&rows(), o, crate::game::combat::HEALTH, BASE, 20.0);
        set(&rows(), o, crate::game::combat::HEALTH, MODIFIER, 3.0);
        assert_eq!(max_health(&mut w, c), [Value::Int(20 + 3 + 4 * 5)]);
    }

    /// `CCCreature::GetMaxHealth` (0x006AB530): the total is truncated toward zero (`_ftol2_sse` 0x008E34F0), not rounded.
    #[test]
    fn get_max_health_0x006ab530_truncates_the_total() {
        let (mut w, c) = is_dead_world();
        set(&rows(), w.get_mut(c).unwrap(), crate::game::combat::HEALTH, BASE, 40.9);
        assert_eq!(max_health(&mut w, c), [Value::Int(40)]);
        set(&rows(), w.get_mut(c).unwrap(), crate::game::combat::HEALTH, BASE, 41.5);
        assert_eq!(max_health(&mut w, c), [Value::Int(41)]);
    }

    /// `CCCreature::GetMaxHealth` (0x006AB530): a set with no Health property (7 slots or fewer, 0x006AB567, or a null slot 7,
    /// 0x006AB571) answers 0 (FLDZ at 0x006AB596), whatever was stored for it.
    #[test]
    fn get_max_health_0x006ab530_of_a_set_without_health_is_zero() {
        let mut r = rows();
        r.remove(&crate::game::combat::HEALTH);
        let mut w = World {
            property_rows: Some(Arc::new(r)),
            ..Default::default()
        };
        let c = creature(&mut w);
        w.get_mut(c)
            .unwrap()
            .properties
            .insert((crate::game::combat::HEALTH, BASE), 50.0);
        assert_eq!(max_health(&mut w, c), [Value::Int(0)]);
    }

    /// `CCCreature::GetMaxHealth` (0x006AB530) under a passive's Health modifier (`ApplyPassive` 0x0071B600 reads it before and
    /// after): TRAIT_FRAGILE's -20 lowers the maximum by 20, but not below Health's Min of 1.
    #[test]
    fn get_max_health_0x006ab530_follows_a_passives_modifier_within_min() {
        let mut w = World::default();
        for (base, expected) in [(100.0, 80), (10.0, 1)] {
            let c = creature(&mut w);
            set(
                &Rows::new(),
                w.get_mut(c).unwrap(),
                crate::game::combat::HEALTH,
                BASE,
                base,
            );
            w.get_mut(c).unwrap().abilities.add_ability(150001);
            let mut f = Functions::new(&mut w);
            f.data = Some(&Passives);
            f.sync_passives(c);
            assert_eq!(max_health(&mut w, c), [Value::Int(expected)], "base {base}");
        }
    }

    /// `CCCreature::GetHealth` (0x006AB4B0): Health's (7) current through its slot +0x24 (0x006AB503), truncated toward zero
    /// by `_ftol2_sse` (0x006AB511), not rounded.
    #[test]
    fn get_health_0x006ab4b0_is_healths_current_truncated() {
        let (mut w, c) = is_dead_world();
        for (current, expected) in [(25.9, 25), (25.0, 25), (0.4, 0), (49.5, 49)] {
            set(
                &rows(),
                w.get_mut(c).unwrap(),
                crate::game::combat::HEALTH,
                CURRENT,
                current,
            );
            assert_eq!(w.health_of(c), expected, "current {current}");
        }
    }

    /// `CCCreature::GetHealth` (0x006AB4B0): a creature whose Health current was never stored answers the current its
    /// property holds from its row, max(Min, 0) within Max (0x00795C10): rows()'s Min 1, so alive.
    #[test]
    fn get_health_0x006ab4b0_of_a_current_never_set_is_the_rows_default() {
        let mut w = World {
            property_rows: Some(Arc::new(rows())),
            ..Default::default()
        };
        let c = creature(&mut w);
        assert_eq!(w.health_of(c), 1);
        assert!(!w.is_dead(c));
    }

    /// `CCCreature::GetHealth` (0x006AB4B0): a set with no Health property (7 slots or fewer, 0x006AB4E7, or a null slot 7,
    /// 0x006AB4F1) answers 0 (FLDZ at 0x006AB516), whatever was stored for it.
    #[test]
    fn get_health_0x006ab4b0_of_a_set_without_health_is_zero() {
        let mut r = rows();
        r.remove(&crate::game::combat::HEALTH);
        let mut w = World {
            property_rows: Some(Arc::new(r)),
            ..Default::default()
        };
        let c = creature(&mut w);
        let o = w.get_mut(c).unwrap();
        o.properties.insert((crate::game::combat::HEALTH, BASE), 50.0);
        o.properties.insert((crate::game::combat::HEALTH, CURRENT), 30.0);
        assert_eq!(w.health_of(c), 0);
    }

    /// `CCCreature::GetHealth` (0x006AB4B0): `_ftol2_sse` (0x006AB511) truncates a negative current toward zero, so -0.5
    /// answers 0 and -3.7 answers -3.
    #[test]
    fn get_health_0x006ab4b0_truncates_a_negative_current_toward_zero() {
        let (mut w, c) = is_dead_world();
        for (current, expected) in [(-0.5, 0), (-3.7, -3)] {
            w.get_mut(c)
                .unwrap()
                .properties
                .insert((crate::game::combat::HEALTH, CURRENT), current);
            assert_eq!(w.health_of(c), expected, "current {current}");
        }
    }

    /// `CCObject::ForScript_IsDead` (0x00695300) on a waypoint: its slot +0x120 answers 1, so it is never dead.
    #[test]
    fn for_script_is_dead_0x00695300_of_a_waypoint_is_never_dead() {
        let mut w = World::default();
        let wp = w.add(ObjectType::Waypoint, "w", "w", 0, Vec3::ZERO);
        assert!(!w.is_dead(wp));
    }

    /// `CCObject::ForScript_IsDead` (0x00695300) on any other object: the plain CCObject's slot +0x120 is
    /// `Stub::ReturnMinusOne` (0x004E13D0), -1, so an item or a trigger reads dead.
    #[test]
    fn for_script_is_dead_0x00695300_of_an_object_with_no_health_is_dead() {
        let mut w = World::default();
        for kind in [ObjectType::Item, ObjectType::Trigger] {
            let o = w.add(kind, "o", "o", 0, Vec3::ZERO);
            assert_eq!(w.health_of(o), -1);
            assert!(w.is_dead(o));
        }
    }

    /// `CreatureProperties::Load` (0x00795E30) restores a heroic element into the creature's second vector by its index
    /// (0x00795F85) and skips an index past it (0x00795F35); a save writes them back from there.
    #[test]
    fn heroic_properties_are_restored_by_index_and_skipped_past_the_vector() {
        let mut rows = rows();
        rows.insert(
            1001,
            Row {
                kind: Kind::Simple,
                min: 0.0,
                max: 99999.0,
                link: 0,
                regen: 0,
                regen_combat: 0,
            },
        );
        let mut w = World::default();
        let a = creature(&mut w);
        w.property_rows = Some(Arc::new(rows));
        restore_heroic_property(&mut w, a, 1, 7.0, 0.0, None);
        restore_heroic_property(&mut w, a, 5, 9.0, 0.0, None);
        let mut f = Functions::new(&mut w);
        assert_eq!(f.property(a, 1001, BASE), Some(7.0));
        assert_eq!(heroic_properties_saved(&w, w.get(a).unwrap()), [(1, 7.0, 0.0)]);
    }

    /// `CreatureProperties::CloneDefaultProperties` (0x00796170): a new creature holds a clone of every default property (one
    /// per row of properties.gda, CALL 0x007961C3), each of its row's kind.
    #[test]
    fn clone_default_properties_0x00796170_gives_a_new_creature_every_row() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        let mut ids = property_ids(&w);
        ids.sort_unstable();
        assert_eq!(ids, [1, 2, 3, 4, 5, 6, 7, 9, 10, 14, 15, 28]);
        assert_eq!(property_kind(&w, 1), PROPERTY_TYPE_ATTRIBUTE);
        assert_eq!(property_kind(&w, crate::game::combat::HEALTH), PROPERTY_TYPE_DEPLETABLE);
        assert_eq!(property_kind(&w, 15), PROPERTY_TYPE_SIMPLE);
        // The clone keeps its row's limits: a base set past Max totals Max.
        let mut f = Functions::new(&mut w);
        f.set_property(c, 15, BASE, 150.0);
        assert_eq!(f.property(c, 15, TOTAL), Some(99.0));
    }

    /// `CreatureProperties::CloneDefaultProperties` (0x00796170): a cloned property nothing has set holds its default,
    /// max(Min, 0) within Max, in its base, its total and a depletable's current.
    #[test]
    fn clone_default_properties_0x00796170_reads_each_unset_property_at_its_default() {
        let mut rows = rows();
        let attribute = |min, max| Row {
            kind: Kind::Attribute,
            min,
            max,
            link: 0,
            regen: 0,
            regen_combat: 0,
        };
        rows.insert(20, attribute(5.0, 3.0));
        rows.insert(21, attribute(-5.0, 10.0));
        rows.insert(22, attribute(4.0, 10.0));
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows));
        assert_eq!(property(&w, c, 20, BASE), 3.0);
        assert_eq!(property(&w, c, 21, BASE), 0.0);
        assert_eq!(property(&w, c, 22, BASE), 4.0);
        assert_eq!(property(&w, c, 22, TOTAL), 4.0);
        // Health: Min 1, so its base, total and current are 1.
        for kind in [BASE, TOTAL, CURRENT] {
            assert_eq!(property(&w, c, crate::game::combat::HEALTH, kind), 1.0, "{kind}");
        }
    }

    /// `CreatureProperties::CloneDefaultProperties` (0x00796170): an id with no default property is never cloned into the
    /// vector, so it reads as the missing-property 0.0 whatever its kind.
    #[test]
    fn clone_default_properties_0x00796170_clones_nothing_for_an_id_with_no_row() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows()));
        assert!(!property_ids(&w).contains(&NO_ROW));
        for kind in [BASE, TOTAL, CURRENT, MODIFIER] {
            assert_eq!(property(&w, c, NO_ROW, kind), MISSING_PROPERTY, "{kind}");
        }
    }

    /// `CreatureProperties::CloneDefaultProperties` (0x00796170): each creature's properties are its own clones, so a set
    /// on one leaves another's at its default.
    #[test]
    fn clone_default_properties_0x00796170_gives_each_creature_its_own_copy() {
        let mut w = World::default();
        let (a, b) = (creature(&mut w), creature(&mut w));
        w.property_rows = Some(Arc::new(rows()));
        let mut f = Functions::new(&mut w);
        f.set_property(a, 1, BASE, 12.0);
        assert_eq!(f.property(a, 1, BASE), Some(12.0));
        assert_eq!(f.property(b, 1, BASE), Some(0.0));
    }

    /// Fixture: a heroic and a party-wide index the load tests' rows hold a simple row for.
    const LOAD_INDEX: i32 = 1;

    /// Fixture: rows() with a simple heroic row and a simple party-wide row (Max 99) at `LOAD_INDEX`, read into a world
    /// whose party rows are read; the world's hero and another creature.
    fn load_world() -> (World, u32, u32) {
        let simple = Row {
            kind: Kind::Simple,
            min: 0.0,
            max: 99.0,
            link: 0,
            regen: 0,
            regen_combat: 0,
        };
        let mut rows = rows();
        rows.insert(HEROIC_FIRST + LOAD_INDEX, simple);
        rows.insert(PARTY_FIRST + LOAD_INDEX, simple);
        let mut w = World::default();
        let other = creature(&mut w);
        w.property_rows = Some(Arc::new(rows));
        w.party_rows_loaded = true;
        let hero = w.hero();
        assert!(w.is_hero(hero) && !w.is_hero(other), "fixture: the hero flag");
        (w, hero, other)
    }

    /// Fixture: a saved list element of an index and a base.
    fn element(index: i32, base: f32) -> SavedProperty {
        SavedProperty {
            index,
            base,
            ..Default::default()
        }
    }

    /// Fixture: the simple property rows() holds (Min 0, Max 99).
    const SIMPLE_PROPERTY: i32 = 15;

    /// `CreaturePropertySimple::ReadFromSave` (0x0079D1E0): the base +0x4C is field 16300 (0x3FAC) as read (FSTP at
    /// 0x0079D1F3), not clamped to the row's Min and Max: a saved 250 and a saved -5 are bases of 250 and -5 for a property
    /// whose limits are 0 and 99; only the total read of it is clamped.
    #[test]
    fn read_from_save_0x0079d1e0_stores_the_saved_base_unclamped() {
        let (mut w, _, c) = load_world();
        load(&mut w, c, &[element(SIMPLE_PROPERTY, 250.0)], &[], &[]);
        assert_eq!(property(&w, c, SIMPLE_PROPERTY, BASE), 250.0);
        assert_eq!(property(&w, c, SIMPLE_PROPERTY, TOTAL), 99.0);
        load(&mut w, c, &[element(SIMPLE_PROPERTY, -5.0)], &[], &[]);
        assert_eq!(property(&w, c, SIMPLE_PROPERTY, BASE), -5.0);
        assert_eq!(property(&w, c, SIMPLE_PROPERTY, TOTAL), 0.0);
    }

    /// `CreaturePropertySimple::ReadFromSave` (0x0079D1E0) stores the base alone, nothing derived: the attack property 9
    /// (EngineLink 1) loaded with base 3 keeps base 3, and its total is worked out from it when read, 3 plus half of STR 14's
    /// 4 above 10 = 5, following STR loaded after it.
    #[test]
    fn read_from_save_0x0079d1e0_stores_the_base_alone_and_the_total_follows_it() {
        let (mut w, _, c) = load_world();
        load(&mut w, c, &[element(9, 3.0), element(1, 14.0)], &[], &[]);
        assert_eq!(property(&w, c, 9, BASE), 3.0);
        assert_eq!(property(&w, c, 9, TOTAL), 5.0);
        load(&mut w, c, &[element(1, 18.0)], &[], &[]);
        assert_eq!(property(&w, c, 9, BASE), 3.0);
        assert_eq!(property(&w, c, 9, TOTAL), 7.0);
    }

    /// Fixture: an attribute rows() holds (Min 0, Max 1000, no engine link).
    const ATTRIBUTE_PROPERTY: i32 = 3;

    /// Fixture: a saved list element of an index, a base and a modifier.
    fn attribute_element(index: i32, base: f32, modifier: f32) -> SavedProperty {
        SavedProperty {
            index,
            base,
            modifier,
            ..Default::default()
        }
    }

    /// `CreaturePropertyAttribute::ReadFromSave` (0x0079D200) reads the base first, through the simple property's
    /// ReadFromSave (CALL 0x0079D209, field 16300): a saved base 14 with modifier 2 is a base of 14, the modifier apart.
    #[test]
    fn read_from_save_0x0079d200_reads_the_base_through_the_simple_read() {
        let (mut w, _, c) = load_world();
        load(&mut w, c, &[attribute_element(ATTRIBUTE_PROPERTY, 14.0, 2.0)], &[], &[]);
        assert_eq!(property(&w, c, ATTRIBUTE_PROPERTY, BASE), 14.0);
        assert_eq!(property(&w, c, ATTRIBUTE_PROPERTY, MODIFIER), 2.0);
    }

    /// `CreaturePropertyAttribute::ReadFromSave` (0x0079D200): the modifier +0x54 is field 16301 (0x3FAD) as read (FSTP at
    /// 0x0079D21E), replacing the one held (7 before, -3 after, not 4) and not clamped (2000 kept past the Max 1000, only
    /// the total clamped).
    #[test]
    fn read_from_save_0x0079d200_replaces_the_modifier_unclamped() {
        let (mut w, _, c) = load_world();
        restore_property(&mut w, c, ATTRIBUTE_PROPERTY, 10.0, 7.0, None);
        load(
            &mut w,
            c,
            &[attribute_element(ATTRIBUTE_PROPERTY, 10.0, -3.0)],
            &[],
            &[],
        );
        assert_eq!(property(&w, c, ATTRIBUTE_PROPERTY, MODIFIER), -3.0);
        assert_eq!(property(&w, c, ATTRIBUTE_PROPERTY, TOTAL), 7.0);
        load(
            &mut w,
            c,
            &[attribute_element(ATTRIBUTE_PROPERTY, 10.0, 2000.0)],
            &[],
            &[],
        );
        assert_eq!(property(&w, c, ATTRIBUTE_PROPERTY, MODIFIER), 2000.0);
        assert_eq!(property(&w, c, ATTRIBUTE_PROPERTY, TOTAL), 1000.0);
    }

    /// `CreaturePropertyAttribute::ReadFromSave` (0x0079D200) stores the base and modifier alone: the attack property 9
    /// (EngineLink 1) loaded with base 3 and modifier 2, with STR 14, totals 3 + 2 + half of 4 = 7 when read; a modifier
    /// of -50 keeps -50 and its total is clamped to the Min 0 only when read.
    #[test]
    fn read_from_save_0x0079d200_total_is_worked_from_the_loaded_base_and_modifier() {
        let (mut w, _, c) = load_world();
        load(
            &mut w,
            c,
            &[attribute_element(9, 3.0, 2.0), attribute_element(1, 14.0, 0.0)],
            &[],
            &[],
        );
        assert_eq!(property(&w, c, 9, BASE), 3.0);
        assert_eq!(property(&w, c, 9, MODIFIER), 2.0);
        assert_eq!(property(&w, c, 9, TOTAL), 7.0);
        load(&mut w, c, &[attribute_element(9, 3.0, -50.0)], &[], &[]);
        assert_eq!(property(&w, c, 9, MODIFIER), -50.0);
        assert_eq!(property(&w, c, 9, TOTAL), 0.0);
    }

    /// Fixture: Health as a save element of a base, a modifier and a current.
    fn health_element(base: f32, modifier: f32, current: f32) -> SavedProperty {
        SavedProperty {
            index: crate::game::combat::HEALTH,
            base,
            modifier,
            current: Some(current),
            ..Default::default()
        }
    }

    /// `CreaturePropertyDepletable::ReadFromSave` (0x0079D230) reads the base and modifier first, through the attribute's
    /// ReadFromSave (CALL 0x0079D23A): Health saved with base 40 and modifier 5 has them back, its total 45 (CON 0 shares 0).
    #[test]
    fn read_from_save_0x0079d230_reads_the_base_and_modifier_through_the_attribute_read() {
        let (mut w, _, c) = load_world();
        load(&mut w, c, &[health_element(40.0, 5.0, 20.0)], &[], &[]);
        assert_eq!(property(&w, c, crate::game::combat::HEALTH, BASE), 40.0);
        assert_eq!(property(&w, c, crate::game::combat::HEALTH, MODIFIER), 5.0);
        assert_eq!(property(&w, c, crate::game::combat::HEALTH, TOTAL), 45.0);
    }

    /// `CreaturePropertyDepletable::ReadFromSave` (0x0079D230): the current +0x5C is field 0x3FAE as read (FSTP at
    /// 0x0079D24F), clamped neither to its total (10000 above the 45) nor to the row's Min (-50 below Health's 1).
    #[test]
    fn read_from_save_0x0079d230_stores_the_current_unclamped() {
        let (mut w, _, c) = load_world();
        load(&mut w, c, &[health_element(40.0, 5.0, 10_000.0)], &[], &[]);
        assert_eq!(property(&w, c, crate::game::combat::HEALTH, CURRENT), 10_000.0);
        load(&mut w, c, &[health_element(40.0, 5.0, -50.0)], &[], &[]);
        assert_eq!(property(&w, c, crate::game::combat::HEALTH, CURRENT), -50.0);
    }

    /// `CreaturePropertyDepletable::ReadFromSave` (0x0079D230): the out-of-combat regeneration property (+0x64, kind 0) is
    /// field 0x3FB0's dword (0x0079D26C) and the in-combat one (+0x6C, kind 1) field 0x3FAF's (0x0079D274), each as read in
    /// place of the row's NonCombatEffect 14 and CombatEffect 28.
    #[test]
    fn read_from_save_0x0079d230_reads_both_regeneration_properties_in_place_of_the_rows() {
        let (mut w, _, c) = load_world();
        assert_eq!(
            regeneration_of(&w, w.get(c).unwrap(), crate::game::combat::HEALTH),
            Some((14, 28)),
            "fixture: the row's"
        );
        let health = SavedProperty {
            regen: Some(3),
            combat_regen: Some(5),
            ..health_element(40.0, 0.0, 20.0)
        };
        load(&mut w, c, &[health], &[], &[]);
        assert_eq!(
            regeneration_of(&w, w.get(c).unwrap(), crate::game::combat::HEALTH),
            Some((3, 5))
        );
    }

    /// `CreaturePropertyDepletable::ReadFromSave` (0x0079D230) reads no "don't regenerate" flag (+0x74, kind 2, SetPlot's):
    /// a creature whose Health held its regeneration before the load still holds it after.
    #[test]
    fn read_from_save_0x0079d230_leaves_the_dont_regenerate_flag() {
        let (mut w, _, c) = load_world();
        w.get_mut(c)
            .unwrap()
            .state
            .insert(crate::world::creature::immortal::HEALTH_NO_REGEN, 1);
        load(&mut w, c, &[health_element(40.0, 5.0, 20.0)], &[], &[]);
        assert_eq!(
            w.get(c)
                .unwrap()
                .state
                .get(crate::world::creature::immortal::HEALTH_NO_REGEN),
            Some(&1)
        );
    }

    /// `CreatureProperties::Load` (0x00795E30): an own-list (0x3FDE) element whose index is within the own vector is read by
    /// its property's ReadFromSave (CALL 0x00795F23): its base, modifier and current as saved, nothing derived or clamped.
    #[test]
    fn load_0x00795e30_restores_an_own_element_within_the_vector() {
        let (mut w, _, c) = load_world();
        let health = SavedProperty {
            index: crate::game::combat::HEALTH,
            base: 40.0,
            modifier: 5.0,
            current: Some(10_000.0),
            ..Default::default()
        };
        load(&mut w, c, &[health], &[], &[]);
        assert_eq!(property(&w, c, crate::game::combat::HEALTH, BASE), 40.0);
        assert_eq!(property(&w, c, crate::game::combat::HEALTH, MODIFIER), 5.0);
        // Above the total and the row's Max: stored as read.
        assert_eq!(property(&w, c, crate::game::combat::HEALTH, CURRENT), 10_000.0);
    }

    /// `CreatureProperties::Load` (0x00795E30): an own element's ReadFromSave (0x00795F23, the depletable's 0x0079D230)
    /// puts back its regeneration properties (0x3FB0, 0x3FAF) as read, not its row's, and without a clamp.
    #[test]
    fn load_0x00795e30_restores_an_own_depletables_regeneration_as_read() {
        let (mut w, _, c) = load_world();
        assert_eq!(
            regeneration_of(&w, w.get(c).unwrap(), crate::game::combat::HEALTH),
            Some((14, 28)),
            "fixture: the row's"
        );
        let health = SavedProperty {
            index: crate::game::combat::HEALTH,
            regen: Some(-3),
            combat_regen: Some(500),
            ..Default::default()
        };
        load(&mut w, c, &[health], &[], &[]);
        assert_eq!(
            regeneration_of(&w, w.get(c).unwrap(), crate::game::combat::HEALTH),
            Some((-3, 500))
        );
    }

    /// `CreatureProperties::Load` (0x00795E30): an own-list element whose index is past the own vector is skipped whole (the
    /// unsigned JNC at 0x00795EF4), its regeneration properties with it: an id properties.gda has no row for, a heroic or
    /// party-wide id, and a negative one. The list's later elements are still read.
    #[test]
    fn load_0x00795e30_skips_an_own_element_past_the_vector() {
        let (mut w, _, c) = load_world();
        let past = |index| SavedProperty {
            index,
            base: 5.0,
            modifier: 2.0,
            current: Some(3.0),
            regen: Some(4),
            combat_regen: Some(6),
        };
        let own = [
            past(NO_ROW),
            past(HEROIC_FIRST + LOAD_INDEX),
            past(PARTY_FIRST + LOAD_INDEX),
            past(-1),
            element(1, 12.0),
        ];
        load(&mut w, c, &own, &[], &[]);
        let o = w.get(c).unwrap();
        assert_eq!(saved_own_properties(&w, o), [1]);
        assert_eq!(property(&w, c, 1, BASE), 12.0);
        assert!(heroic_properties_saved(&w, o).is_empty());
        assert!(party_properties_saved(&w).is_empty());
    }

    /// `CreatureProperties::Load` (0x00795E30): a heroic-list (0x3FDF) element whose index is within the creature's second
    /// vector restores the heroic property at 1000 plus the index (CALL 0x00796032), on that creature alone.
    #[test]
    fn load_0x00795e30_restores_a_heroic_element_within_the_vector() {
        let (mut w, hero, c) = load_world();
        load(&mut w, c, &[], &[element(LOAD_INDEX, 7.0)], &[]);
        assert_eq!(property(&w, c, HEROIC_FIRST + LOAD_INDEX, BASE), 7.0);
        assert_eq!(heroic_properties_saved(&w, w.get(c).unwrap()), [(LOAD_INDEX, 7.0, 0.0)]);
        assert!(heroic_properties_saved(&w, w.get(hero).unwrap()).is_empty());
        // Not the own property of the same index.
        assert!(saved_own_properties(&w, w.get(c).unwrap()).is_empty());
    }

    /// `CreatureProperties::Load` (0x00795E30): a heroic-list element whose index is past the second vector, or negative,
    /// is skipped (the unsigned JNC at 0x00796005).
    #[test]
    fn load_0x00795e30_skips_a_heroic_element_past_the_vector() {
        let (mut w, _, c) = load_world();
        load(&mut w, c, &[], &[element(LOAD_INDEX + 40, 7.0), element(-1, 7.0)], &[]);
        let o = w.get(c).unwrap();
        assert!(heroic_properties_saved(&w, o).is_empty());
        assert!(saved_own_properties(&w, o).is_empty());
    }

    /// `CreatureProperties::Load` (0x00795E30): the party-wide list (0x3FE0) is read only for a creature whose hero flag is set
    /// (`CMP byte [EBP+0xC], 1` at 0x00796058); another creature's leaves the party's set as it is, its own and heroic
    /// lists still read.
    #[test]
    fn load_0x00795e30_reads_the_party_list_for_the_hero_only() {
        let (mut w, hero, other) = load_world();
        let (own, heroic, party) = (
            [element(1, 12.0)],
            [element(LOAD_INDEX, 7.0)],
            [element(LOAD_INDEX, 5.0)],
        );
        load(&mut w, other, &own, &heroic, &party);
        assert!(party_properties_saved(&w).is_empty());
        assert_eq!(property(&w, other, 1, BASE), 12.0);
        assert_eq!(property(&w, other, HEROIC_FIRST + LOAD_INDEX, BASE), 7.0);
        load(&mut w, hero, &own, &heroic, &party);
        assert_eq!(party_properties_saved(&w), [(LOAD_INDEX, 5.0)]);
    }

    /// `CreatureProperties::Load` (0x00795E30): for the hero, a party-wide element within `s_partyProperties` restores the
    /// base of the property at 2000 plus the index (CALL 0x0079614B), as read and not clamped to the row's Max.
    #[test]
    fn load_0x00795e30_restores_a_party_element_within_the_array() {
        let (mut w, hero, other) = load_world();
        load(&mut w, hero, &[], &[], &[element(LOAD_INDEX, 150.0)]);
        assert_eq!(party_properties_saved(&w), [(LOAD_INDEX, 150.0)]);
        // The one set, whichever creature asks.
        assert_eq!(property(&w, other, PARTY_FIRST + LOAD_INDEX, BASE), 150.0);
        assert!(saved_own_properties(&w, w.get(hero).unwrap()).is_empty());
    }

    /// `CreatureProperties::Load` (0x00795E30): for the hero, a party-wide element whose index is past `s_partyProperties`,
    /// or negative, is skipped (the unsigned JNC at 0x00796124).
    #[test]
    fn load_0x00795e30_skips_a_party_element_past_the_array() {
        let (mut w, hero, _) = load_world();
        let party = [element(NO_PARTY_ROW - PARTY_FIRST, 5.0), element(-1, 6.0)];
        load(&mut w, hero, &[], &[], &party);
        assert!(party_properties_saved(&w).is_empty());
    }

    /// Fixture: a heroic and a party-wide index whose row's Min and Max are both 0, the heroic one an attribute.
    const WRITE_NO_LIMITS: i32 = 2;

    /// Fixture: `load_world` with a derived own row (`DERIVED`) and, at `WRITE_NO_LIMITS`, a heroic attribute and a simple
    /// party-wide row with Min 0 and Max 0.
    fn write_world() -> (World, u32, u32) {
        let (mut w, hero, c) = load_world();
        let row = |kind, max| Row {
            kind,
            min: 0.0,
            max,
            link: 0,
            regen: 0,
            regen_combat: 0,
        };
        let mut rows = (**w.property_rows.as_ref().unwrap()).clone();
        rows.insert(DERIVED, row(Kind::Derived, 1000.0));
        rows.insert(HEROIC_FIRST + WRITE_NO_LIMITS, row(Kind::Attribute, 0.0));
        rows.insert(PARTY_FIRST + WRITE_NO_LIMITS, row(Kind::Simple, 0.0));
        w.property_rows = Some(Arc::new(rows));
        (w, hero, c)
    }

    /// Fixture: the own-list ids of a new creature of `write_world` after `set` has stored its values.
    fn own_written(set: impl FnOnce(&mut World, u32)) -> Vec<i32> {
        let (mut w, _, c) = write_world();
        set(&mut w, c);
        saved_own_properties(&w, w.get(c).unwrap())
    }

    /// `CreatureProperties::WriteToSaveList` (0x00796CD0): a property whose `IsModified` (slot 0x40, CALL 0x00796E6C)
    /// answers false is not pushed (JZ at 0x00796E70): one holding what the template load's reset and
    /// `ClearAllModified` (0x00795DA0) left, the base and a depletable's current at the default, no modifier and the
    /// row's regeneration properties.
    #[test]
    fn write_to_save_list_0x00796cd0_skips_an_own_property_at_its_defaults() {
        let written = own_written(|w, c| {
            restore_property(w, c, 1, 0.0, 0.0, None);
            restore_property(w, c, 7, 1.0, 0.0, Some(1.0));
            restore_regeneration(w, c, 7, Some(14), Some(28));
            restore_property(w, c, 15, 0.0, 0.0, None);
        });
        assert!(written.is_empty(), "{written:?}");
    }

    /// `CreaturePropertySimple::IsModified` (0x0079C430, slot 0x40 of 0x00796E6C): a simple property is written for a base
    /// off its default (+0x4C against +0x50) and for nothing else: it has no modifier field to compare.
    #[test]
    fn write_to_save_list_0x00796cd0_writes_a_simple_property_for_its_base_alone() {
        assert_eq!(own_written(|w, c| restore_property(w, c, 15, 4.0, 0.0, None)), [15]);
        assert!(own_written(|w, c| restore_property(w, c, 15, 0.0, 3.0, None)).is_empty());
    }

    /// `CreaturePropertySimple::SetBase` (0x0079C6B0) stores +0x4C, which `IsModified` (0x0079C430) compares with the
    /// template load's copy +0x50: a base set off the default makes the property written, a base set back to it does not.
    #[test]
    fn set_base_0x0079c6b0_makes_a_base_off_its_default_written() {
        /// Fixture: rows()'s simple property, Min 0 and Max 99, so its default is 0.
        const SIMPLE: i32 = 15;
        let set_base = |base: f32| move |w: &mut World, c: u32| Functions::new(w).set_property(c, SIMPLE, BASE, base);
        assert_eq!(own_written(set_base(4.0)), [SIMPLE]);
        assert!(own_written(set_base(0.0)).is_empty());
        let (mut w, _, c) = write_world();
        Functions::new(&mut w).set_property(c, SIMPLE, BASE, 4.0);
        Functions::new(&mut w).set_property(c, SIMPLE, BASE, 0.0);
        assert!(saved_own_properties(&w, w.get(c).unwrap()).is_empty());
    }

    /// `CreaturePropertyAttribute::IsModified` (0x0079C460): an attribute is written for a base off its default or a
    /// modifier that is not 0 (+0x54 against +0x58).
    #[test]
    fn write_to_save_list_0x00796cd0_writes_an_attribute_for_its_base_or_modifier() {
        assert_eq!(own_written(|w, c| restore_property(w, c, 1, 12.0, 0.0, None)), [1]);
        assert_eq!(own_written(|w, c| restore_property(w, c, 1, 0.0, 2.0, None)), [1]);
        assert_eq!(own_written(|w, c| restore_property(w, c, 1, 0.0, -2.0, None)), [1]);
    }

    /// `CreaturePropertyDepletable::IsModified` (0x0079C510): a depletable is written for its base, its modifier, its
    /// current (+0x5C against +0x60) or either regeneration property (+0x64 against +0x68, +0x6C against +0x70) off what
    /// the template load left.
    #[test]
    fn write_to_save_list_0x00796cd0_writes_a_depletable_for_any_of_its_fields() {
        assert_eq!(own_written(|w, c| restore_property(w, c, 7, 2.0, 0.0, Some(1.0))), [7]);
        assert_eq!(own_written(|w, c| restore_property(w, c, 7, 1.0, 5.0, Some(1.0))), [7]);
        assert_eq!(own_written(|w, c| restore_property(w, c, 7, 1.0, 0.0, Some(0.5))), [7]);
        assert_eq!(own_written(|w, c| restore_regeneration(w, c, 7, Some(15), None)), [7]);
        assert_eq!(own_written(|w, c| restore_regeneration(w, c, 7, None, Some(29))), [7]);
    }

    /// `CreatureProperty::IsModified` (0x0079C3F0), a derived property's slot 0x40: the Min and Max alone (+0x2C against
    /// +0x30, +0x34 against +0x38), which the template load's clear made equal, so a derived property is never written
    /// whatever base and modifier it holds.
    #[test]
    fn write_to_save_list_0x00796cd0_never_writes_an_own_derived_property() {
        assert!(own_written(|w, c| restore_property(w, c, DERIVED, 20.0, 3.0, Some(5.0))).is_empty());
    }

    /// `CreatureProperties::WriteToSaveList` (0x00796CD0): the kept indices are pushed as the vector is walked from 0
    /// (0x00796E7B, the index stepped at 0x00796E84) and added in that order (0x00796F07), each once, its index the
    /// element's 0x3FE1 (0x00796F93).
    #[test]
    fn write_to_save_list_0x00796cd0_adds_the_kept_properties_in_index_order() {
        let written = own_written(|w, c| {
            restore_property(w, c, 6, 12.0, 1.0, None);
            restore_property(w, c, 15, 4.0, 0.0, None);
            restore_property(w, c, 2, 11.0, 0.0, None);
            restore_property(w, c, 7, 30.0, 2.0, Some(9.0));
        });
        assert_eq!(written, [2, 6, 7, 15]);
    }

    /// `CreatureProperties::WriteToSaveList` (0x00796CD0): a null slot of the vector is passed over (`CMP dword [EAX], 0`
    /// at 0x00796D82), so a value under an id the vector has no property for gets no element.
    #[test]
    fn write_to_save_list_0x00796cd0_passes_over_an_id_the_vector_has_no_property_for() {
        let written = own_written(|w, c| {
            restore_property(w, c, NO_ROW, 5.0, 2.0, None);
            restore_property(w, c, 1, 12.0, 0.0, None);
        });
        assert_eq!(written, [1]);
    }

    /// `CreatureProperties::WriteToSaveList` (0x00796CD0) over the heroic vector (0x00797069), whose properties no
    /// `ClearAllModified` reaches: each is tested against its constructor's zeros (0x0079C660), so one whose row's limits
    /// are both 0 is written only for a base or a modifier that is not 0.
    #[test]
    fn write_to_save_list_0x00796cd0_tests_a_heroic_property_against_zeros() {
        let heroic = |base, modifier| {
            let (mut w, _, c) = write_world();
            restore_heroic_property(&mut w, c, WRITE_NO_LIMITS, base, modifier, None);
            heroic_properties_saved(&w, w.get(c).unwrap())
        };
        assert!(heroic(0.0, 0.0).is_empty());
        assert_eq!(heroic(3.0, 0.0), [(WRITE_NO_LIMITS, 3.0, 0.0)]);
        assert_eq!(heroic(0.0, 1.0), [(WRITE_NO_LIMITS, 0.0, 1.0)]);
    }

    /// `CreatureProperty::IsModified` (0x0079C3F0) on a property never cleared: `SetLimits` (0x0079C370) wrote its Min and
    /// Max but not their copies, so limits that are not both 0 make a heroic or party-wide property written even at base
    /// 0.
    #[test]
    fn write_to_save_list_0x00796cd0_writes_an_uncleared_property_for_its_limits() {
        let (mut w, hero, c) = write_world();
        restore_heroic_property(&mut w, c, LOAD_INDEX, 0.0, 0.0, None);
        load(&mut w, hero, &[], &[], &[element(LOAD_INDEX, 0.0)]);
        assert_eq!(heroic_properties_saved(&w, w.get(c).unwrap()), [(LOAD_INDEX, 0.0, 0.0)]);
        assert_eq!(party_properties_saved(&w), [(LOAD_INDEX, 0.0)]);
    }

    /// `CreatureProperty::SetLimits` (0x0079C370, from `SetLimitsFromRow` 0x0079C390 with the row's Max and Min): the
    /// maximum goes to +0x34 and the minimum to +0x2C, and the total is held between them: a base past either reads as it.
    #[test]
    fn set_limits_0x0079c370_holds_the_total_between_the_rows_min_and_max() {
        let mut rows = rows();
        rows.insert(
            HEROIC_FIRST + LOAD_INDEX,
            Row {
                kind: Kind::Attribute,
                min: 2.0,
                max: 9.0,
                link: 0,
                regen: 0,
                regen_combat: 0,
            },
        );
        let mut w = World::default();
        let c = creature(&mut w);
        w.property_rows = Some(Arc::new(rows));
        let total = |w: &mut World, base| {
            restore_heroic_property(w, c, LOAD_INDEX, base, 0.0, None);
            property(w, c, HEROIC_FIRST + LOAD_INDEX, TOTAL)
        };
        assert_eq!(total(&mut w, 5.0), 5.0);
        assert_eq!(total(&mut w, 50.0), 9.0);
        assert_eq!(total(&mut w, -50.0), 2.0);
    }

    /// `CreatureProperties::WriteToSaveList` (0x00796CD0) over `s_partyProperties` (0x007970B6): a party-wide simple
    /// property whose row's limits are both 0 is written only for a base that is not 0.
    #[test]
    fn write_to_save_list_0x00796cd0_tests_a_party_property_against_zeros() {
        let (mut w, _, _) = write_world();
        restore_party_property(&mut w, WRITE_NO_LIMITS, 0.0);
        assert!(party_properties_saved(&w).is_empty());
        restore_party_property(&mut w, WRITE_NO_LIMITS, 4.0);
        assert_eq!(party_properties_saved(&w), [(WRITE_NO_LIMITS, 4.0)]);
    }

    /// `CreatureProperties::WriteToSave` (0x00797000) hands `WriteToSaveList` one vector with each list (the own at
    /// 0x00797024, the heroic +0x10 at 0x00797069, `s_partyProperties` at 0x007970B6): each list holds its own vector's
    /// properties by their index in it and none of another's.
    #[test]
    fn write_to_save_list_0x00796cd0_writes_each_list_from_its_own_vector() {
        let (mut w, hero, _) = write_world();
        let (own, heroic, party) = (
            [element(1, 12.0)],
            [element(LOAD_INDEX, 7.0)],
            [element(LOAD_INDEX, 5.0)],
        );
        load(&mut w, hero, &own, &heroic, &party);
        let o = w.get(hero).unwrap();
        assert_eq!(saved_own_properties(&w, o), [1]);
        assert_eq!(heroic_properties_saved(&w, o), [(LOAD_INDEX, 7.0, 0.0)]);
        assert_eq!(party_properties_saved(&w), [(LOAD_INDEX, 5.0)]);
    }

    /// `CreatureProperties::WriteToSave` (0x00797000): the own list 0x3FDE is written from the own vector whatever
    /// `isHero` (0x00797017-0x00797024, before any test), and holds none of the heroic or party-wide ids.
    #[test]
    fn write_to_save_0x00797000_writes_the_own_list_from_the_own_vector() {
        let (mut w, hero, c) = write_world();
        load(&mut w, hero, &[], &[], &[element(LOAD_INDEX, 5.0)]);
        load(&mut w, c, &[element(1, 12.0)], &[element(LOAD_INDEX, 7.0)], &[]);
        let o = w.get(c).unwrap();
        assert_eq!(write_to_save(&w, o, false).own, [1]);
        assert_eq!(write_to_save(&w, o, true).own, [1]);
    }

    /// `CreatureProperties::WriteToSave` (0x00797000): the heroic list 0x3FDF is the vector at +0x10's (0x00797069), by the
    /// id less 1000, and holds none of the own or party-wide properties; it is written for a creature not the hero too.
    #[test]
    fn write_to_save_0x00797000_writes_the_heroic_list_from_the_heroic_vector() {
        let (mut w, hero, c) = write_world();
        load(&mut w, hero, &[], &[], &[element(LOAD_INDEX, 5.0)]);
        load(&mut w, c, &[element(1, 12.0)], &[element(LOAD_INDEX, 7.0)], &[]);
        let written = write_to_save(&w, w.get(c).unwrap(), false);
        assert_eq!(written.heroic, [(LOAD_INDEX, 7.0, 0.0)]);
    }

    /// `CreatureProperties::WriteToSave` (0x00797000): `s_partyProperties` goes to the list 0x3FE0 only where `isHero`
    /// (`CMP byte ptr [ESP + 0x28], 0x0` / JZ at 0x0079707E); any other record's party list is empty though the set holds
    /// a modified property.
    #[test]
    fn write_to_save_0x00797000_writes_the_party_list_for_the_hero_alone() {
        let (mut w, hero, c) = write_world();
        load(&mut w, hero, &[], &[], &[element(LOAD_INDEX, 5.0)]);
        assert_eq!(write_to_save(&w, w.get(hero).unwrap(), true).party, [(LOAD_INDEX, 5.0)]);
        assert!(write_to_save(&w, w.get(c).unwrap(), false).party.is_empty());
        // The flag decides, not the object: the hero's own record written as not the hero has no party list.
        assert!(write_to_save(&w, w.get(hero).unwrap(), false).party.is_empty());
    }

    /// `CreatureProperties::WriteToSave` (0x00797000) reads all three lists from the one `this` (ECX = ESI at each
    /// `WriteToSaveList` call), which `CCCreatureStats::SaveToStruct` (0x0071BA40) hands it with its passives swapped
    /// (0x0071BB0D, 0x0071BB3D): a conditional passive's heroic modifier is not in the heroic list.
    #[test]
    fn write_to_save_0x00797000_writes_the_heroic_list_as_save_to_struct_leaves_it() {
        let (mut w, _, c) = write_world();
        let heroic = HEROIC_FIRST + WRITE_NO_LIMITS;
        restore_heroic_property(&mut w, c, WRITE_NO_LIMITS, 3.0, 5.0, None);
        let o = w.get_mut(c).unwrap();
        o.abilities.add_ability(7000);
        o.creature.passives.insert(7000, vec![(heroic, 5.0)]);
        o.creature.conditional_passives.insert(7000);
        let saved = save_to_struct(&w, w.get(c).unwrap());
        assert_eq!(write_to_save(&w, &saved, false).heroic, [(WRITE_NO_LIMITS, 3.0, 0.0)]);
    }

    /// `CreatureProperties::WriteToSave` (0x00797000): a creature nothing set a heroic or party-wide property for gets both
    /// lists empty, its modified own properties still written.
    #[test]
    fn write_to_save_0x00797000_leaves_the_heroic_and_party_lists_empty_with_nothing_set() {
        let (mut w, hero, _) = write_world();
        load(&mut w, hero, &[element(1, 12.0)], &[], &[]);
        let written = write_to_save(&w, w.get(hero).unwrap(), true);
        assert_eq!(
            written,
            SavedProperties {
                own: vec![1],
                heroic: Vec::new(),
                party: Vec::new(),
            }
        );
    }

    /// `CreaturePropertySimple::WriteToSave` (0x0079C9E0, slot 0x44 at 0x00796FC1) writes the base field +0x4C: for a
    /// property written for another field alone (here a regeneration property) that is the default the template load
    /// left, not 0.
    #[test]
    fn write_to_save_list_0x00796cd0_writes_the_default_base_of_a_property_kept_for_another_field() {
        let (mut w, _, c) = write_world();
        restore_regeneration(&mut w, c, 7, Some(15), None);
        let o = w.get(c).unwrap();
        assert_eq!(saved_own_properties(&w, o), [7]);
        assert_eq!(saved_base(&w, o, 7), 1.0);
    }

    /// `CreaturePropertySimple::WriteToSave` (0x0079C9E0): the base field +0x4C as a set of the base left it, handed to
    /// `Gff4::BlockRef::SetFloat` (0x0079C9ED).
    #[test]
    fn write_to_save_0x0079c9e0_writes_the_base_a_set_left() {
        let (mut w, _, c) = write_world();
        Functions::new(&mut w).set_property(c, 1, BASE, 12.0);
        Functions::new(&mut w).set_property(c, 15, BASE, 4.0);
        let o = w.get(c).unwrap();
        assert_eq!(saved_base(&w, o, 1), 12.0);
        assert_eq!(saved_base(&w, o, 15), 4.0);
    }

    /// `CreaturePropertySimple::WriteToSave` (0x0079C9E0): a property nothing set writes the default the template load
    /// left in +0x4C (a depletable's Min of 1 here), not 0.
    #[test]
    fn write_to_save_0x0079c9e0_writes_the_default_base_of_a_property_nothing_set() {
        let (w, _, c) = write_world();
        let o = w.get(c).unwrap();
        assert_eq!(saved_base(&w, o, 7), 1.0);
    }

    /// `CreaturePropertySimple::WriteToSave` (0x0079C9E0): only +0x4C is read before the SetFloat, so the saved base adds
    /// no modifier and is not clamped to the row's Max (99 for the simple property 15).
    #[test]
    fn write_to_save_0x0079c9e0_writes_the_base_alone_unclamped() {
        let (mut w, _, c) = write_world();
        restore_property(&mut w, c, 1, 12.0, 3.0, None);
        restore_property(&mut w, c, 15, 150.0, 0.0, None);
        let o = w.get(c).unwrap();
        assert_eq!(saved_base(&w, o, 1), 12.0);
        assert_eq!(saved_base(&w, o, 15), 150.0);
    }

    /// `CreaturePropertyAttribute::WriteToSave` (0x0079CA00): the base first, by the simple property's write (CALL
    /// 0x0079C9E0 at 0x0079CA09), then the modifier +0x54, each as a set left it.
    #[test]
    fn write_to_save_0x0079ca00_writes_an_attributes_base_and_modifier() {
        let (mut w, _, c) = write_world();
        Functions::new(&mut w).set_property(c, 1, BASE, 12.0);
        Functions::new(&mut w).set_property(c, 1, MODIFIER, 3.0);
        let o = w.get(c).unwrap();
        assert_eq!(saved_base(&w, o, 1), 12.0);
        assert_eq!(saved_modifier(o, 1), 3.0);
    }

    /// `CreaturePropertyAttribute::WriteToSave` (0x0079CA00): the modifier +0x54 goes to SetFloat as stored, not added to
    /// the base nor clamped with it to the row's Max (1000 for attribute 1).
    #[test]
    fn write_to_save_0x0079ca00_writes_the_modifier_as_stored() {
        let (mut w, _, c) = write_world();
        restore_property(&mut w, c, 1, 900.0, 500.0, None);
        restore_property(&mut w, c, 2, 5.0, -8.0, None);
        let o = w.get(c).unwrap();
        assert_eq!((saved_base(&w, o, 1), saved_modifier(o, 1)), (900.0, 500.0));
        assert_eq!((saved_base(&w, o, 2), saved_modifier(o, 2)), (5.0, -8.0));
    }

    /// `CreaturePropertyAttribute::WriteToSave` (0x0079CA00): an attribute whose modifier nothing set writes 0, and its
    /// base the default.
    #[test]
    fn write_to_save_0x0079ca00_writes_a_modifier_nothing_set_as_0() {
        let (w, _, c) = write_world();
        let o = w.get(c).unwrap();
        assert_eq!(saved_modifier(o, 1), 0.0);
        assert_eq!(saved_base(&w, o, 1), 0.0);
    }

    /// Only an attribute writes a modifier (0x0079CA00): a simple property's write is 0x0079C9E0's base alone, and a set of
    /// its modifier stores nothing, so the save's modifier for it stays 0.
    #[test]
    fn write_to_save_0x0079ca00_a_simple_property_writes_no_modifier() {
        let (mut w, _, c) = write_world();
        Functions::new(&mut w).set_property(c, 15, MODIFIER, 3.0);
        let o = w.get(c).unwrap();
        assert_eq!(saved_modifier(o, 15), 0.0);
    }

    /// Fixture: rows()'s depletable (Min 1, NonCombatEffect 14, CombatEffect 28).
    const WRITE_DEPLETABLE: i32 = crate::game::combat::HEALTH;

    /// `CreaturePropertyDepletable::WriteToSave` (0x0079CA80): the base and modifier first, by the attribute's write (CALL
    /// 0x0079CA00 at 0x0079CA89).
    #[test]
    fn write_to_save_0x0079ca80_writes_a_depletables_base_and_modifier() {
        let (mut w, _, c) = write_world();
        restore_property(&mut w, c, WRITE_DEPLETABLE, 40.0, 5.0, Some(20.0));
        let o = w.get(c).unwrap();
        assert_eq!(saved_base(&w, o, WRITE_DEPLETABLE), 40.0);
        assert_eq!(saved_modifier(o, WRITE_DEPLETABLE), 5.0);
    }

    /// `CreaturePropertyDepletable::WriteToSave` (0x0079CA80): the current +0x5C is written with no test (SetFloat at
    /// 0x0079CA99): as stored, or the default (the row's Min) where nothing set it.
    #[test]
    fn write_to_save_0x0079ca80_always_writes_the_current() {
        let (mut w, _, c) = write_world();
        assert_eq!(saved_current(&w, w.get(c).unwrap(), WRITE_DEPLETABLE), Some(1.0));
        restore_property(&mut w, c, WRITE_DEPLETABLE, 40.0, 0.0, Some(20.0));
        assert_eq!(saved_current(&w, w.get(c).unwrap(), WRITE_DEPLETABLE), Some(20.0));
    }

    /// `CreaturePropertyDepletable::WriteToSave` (0x0079CA80): the out-of-combat regeneration property +0x64 (kind 0 of
    /// SetRegenerationParameter 0x0079C4D0; SetInt32 at 0x0079CAA9): a load's, else the row's NonCombatEffect.
    #[test]
    fn write_to_save_0x0079ca80_writes_the_out_of_combat_regeneration() {
        let (mut w, _, c) = write_world();
        assert_eq!(regeneration_of(&w, w.get(c).unwrap(), WRITE_DEPLETABLE), Some((14, 28)));
        restore_regeneration(&mut w, c, WRITE_DEPLETABLE, Some(3), None);
        assert_eq!(regeneration_of(&w, w.get(c).unwrap(), WRITE_DEPLETABLE), Some((3, 28)));
    }

    /// `CreaturePropertyDepletable::WriteToSave` (0x0079CA80): the in-combat regeneration property +0x6C (kind 1; SetInt32
    /// at 0x0079CAB9): a load's, else the row's CombatEffect.
    #[test]
    fn write_to_save_0x0079ca80_writes_the_in_combat_regeneration() {
        let (mut w, _, c) = write_world();
        restore_regeneration(&mut w, c, WRITE_DEPLETABLE, None, Some(9));
        assert_eq!(regeneration_of(&w, w.get(c).unwrap(), WRITE_DEPLETABLE), Some((14, 9)));
    }

    /// `SetRegenerationParameter` (0x0079C4D0): each kind writes its own field and no other (kind 0 +0x64, kind 1 +0x6C,
    /// kind 2 +0x74; any other kind falls through to the RET at 0x0079C501): setting one regeneration id leaves the other,
    /// and the "don't regenerate" flag leaves both.
    #[test]
    fn set_regeneration_parameter_0x0079c4d0_each_kind_writes_its_own_field() {
        let (mut w, _, c) = write_world();
        restore_regeneration(&mut w, c, WRITE_DEPLETABLE, Some(3), None);
        assert_eq!(regeneration_of(&w, w.get(c).unwrap(), WRITE_DEPLETABLE), Some((3, 28)));
        restore_regeneration(&mut w, c, WRITE_DEPLETABLE, None, Some(9));
        assert_eq!(regeneration_of(&w, w.get(c).unwrap(), WRITE_DEPLETABLE), Some((3, 9)));
        w.get_mut(c)
            .unwrap()
            .state
            .insert(crate::world::creature::immortal::HEALTH_NO_REGEN, 1);
        assert_eq!(regeneration_of(&w, w.get(c).unwrap(), WRITE_DEPLETABLE), Some((3, 9)));
        restore_regeneration(&mut w, c, WRITE_DEPLETABLE, None, None);
        assert_eq!(regeneration_of(&w, w.get(c).unwrap(), WRITE_DEPLETABLE), Some((3, 9)));
    }

    /// `CreaturePropertyDepletable::WriteToSave` (0x0079CA80): nothing reads the "don't regenerate" flag +0x74 (kind 2,
    /// SetPlot's): a creature's Health saves the same with it set as without.
    #[test]
    fn write_to_save_0x0079ca80_saves_no_dont_regenerate_flag() {
        let (mut w, _, c) = write_world();
        restore_property(&mut w, c, WRITE_DEPLETABLE, 40.0, 5.0, Some(20.0));
        let saved = |w: &World| {
            let o = w.get(c).unwrap();
            (
                saved_own_properties(w, o),
                saved_base(w, o, WRITE_DEPLETABLE),
                saved_modifier(o, WRITE_DEPLETABLE),
                saved_current(w, o, WRITE_DEPLETABLE),
                regeneration_of(w, o, WRITE_DEPLETABLE),
            )
        };
        let without = saved(&w);
        w.get_mut(c)
            .unwrap()
            .state
            .insert(crate::world::creature::immortal::HEALTH_NO_REGEN, 1);
        assert_eq!(saved(&w), without);
    }

    /// An id of 2000 or more is the party's one set (0x00643746-0x0064377D), the same whichever creature asks.
    #[test]
    fn party_wide_properties_are_one_shared_set() {
        let mut rows = rows();
        rows.insert(
            2001,
            Row {
                kind: Kind::Simple,
                min: 0.0,
                max: 99999.0,
                link: 0,
                regen: 0,
                regen_combat: 0,
            },
        );
        let mut w = World::default();
        let (a, b) = (creature(&mut w), creature(&mut w));
        w.property_rows = Some(Arc::new(rows));
        let mut f = Functions::new(&mut w);
        f.set_property(a, 2001, TOTAL, 7.0);
        assert_eq!(f.property(b, 2001, TOTAL), Some(7.0));
        f.set_property(b, 2001, BASE, 100000.0);
        assert_eq!(f.property(a, 2001, BASE), Some(100000.0));
        assert_eq!(f.property(a, 2001, TOTAL), Some(99999.0));
        // No object, no answer.
        assert_eq!(f.property(crate::scripting::value::OBJECT_INVALID, 2001, TOTAL), None);
    }

    /// `TickCooldowns` (0x0071CA70) is the client update's (slot 0x160): a creature off `ClientAIMaster`'s list or throttled
    /// this frame keeps its remaining time, the throttle's gathered time is taken off when it passes, and a creature whose
    /// Combatant byte is set is never ticked.
    #[test]
    fn cooldowns_run_with_the_client_update() {
        let mut w = World::default();
        let c = creature(&mut w);
        let key = (1, String::new());
        w.get_mut(c).unwrap().creature.cooldowns.insert(
            key.clone(),
            crate::game::combat::Cooldown {
                end: 20.0,
                duration: 20.0,
            },
        );
        let end = |w: &World| w.get(c).unwrap().creature.cooldowns[&key].end;
        // Throttled two frames, then given the three seconds at once: the remaining time is as if ticked each frame.
        for _ in 0..2 {
            w.slice.set_client_pass([(c, None)]);
            super::tick_cooldowns(&mut w, 1.0);
        }
        assert_eq!(end(&w), 22.0, "the end moved on: nothing was taken off");
        w.slice.set_client_pass([(c, Some(3.0))]);
        super::tick_cooldowns(&mut w, 1.0);
        assert_eq!(end(&w), 20.0);
        // A conversation does not stop it.
        w.frozen.insert(c);
        w.slice.set_client_pass([(c, Some(1.0))]);
        super::tick_cooldowns(&mut w, 1.0);
        assert_eq!(end(&w), 20.0);
        w.get_mut(c).unwrap().state.insert("combatant", 1);
        super::tick_cooldowns(&mut w, 1.0);
        assert_eq!(end(&w), 21.0, "a non-combatant's cooldowns stand");
    }

    /// A frame of `secs` on the world's clock with `c`'s client update run for those seconds (`CooldownManager::Tick`
    /// 0x0071C840 through `TickCooldowns` 0x0071CA70).
    fn tick_frame(w: &mut World, c: u32, secs: f32) {
        w.now += f64::from(secs);
        w.slice.set_client_pass([(c, Some(secs))]);
        super::tick_cooldowns(w, secs);
    }

    /// `c`'s cooldown under (ability, tag), if one is kept.
    fn cooling(w: &World, c: u32, ability: i32, tag: &str) -> Option<crate::game::combat::Cooldown> {
        w.get(c)
            .unwrap()
            .creature
            .cooldowns
            .get(&(ability, tag.to_string()))
            .copied()
    }

    /// The seconds left of `c`'s cooldown under (ability, tag): 0 for none, as `Find` (0x0071C250) finding no entry reads.
    fn left(w: &World, c: u32, ability: i32, tag: &str) -> f64 {
        cooling(w, c, ability, tag).map_or(0.0, |cd| cd.remaining(w.now))
    }

    /// The fraction left of `c`'s cooldown under (ability, tag): 0 for none.
    fn fraction_left(w: &World, c: u32, ability: i32, tag: &str) -> f32 {
        cooling(w, c, ability, tag).map_or(0.0, |cd| cd.fraction(w.now))
    }

    /// A creature with ability 10 set cooling for `secs` (`CooldownManager::SetCooldown` 0x0071D630).
    fn cooling_creature(w: &mut World, secs: f32) -> u32 {
        let c = creature(w);
        w.get_mut(c).unwrap().abilities.add_ability(10);
        crate::game::combat::set_cooldown(w, c, 10, "", secs);
        c
    }

    /// `CooldownManager::Tick` 0x0071C879-0x0071C8AE: the tick's seconds are taken off the entry's remaining time (+0x24).
    #[test]
    fn tick_0x0071c840_takes_the_seconds_off_the_remaining_time() {
        let mut w = World::default();
        let c = cooling_creature(&mut w, 4.0);
        tick_frame(&mut w, c, 1.0);
        assert_eq!(left(&w, c, 10, ""), 3.0);
        tick_frame(&mut w, c, 0.5);
        assert_eq!(left(&w, c, 10, ""), 2.5);
    }

    /// `CooldownManager::Tick` 0x0071C88A-0x0071C899: a remaining time that would fall below 0 is 0, never negative.
    #[test]
    fn tick_0x0071c840_floors_the_remaining_time_at_0() {
        let mut w = World::default();
        let c = cooling_creature(&mut w, 2.0);
        tick_frame(&mut w, c, 5.0);
        assert_eq!(left(&w, c, 10, ""), 0.0);
        assert_eq!(fraction_left(&w, c, 10, ""), 0.0);
    }

    /// `CooldownManager::Tick` 0x0071C893: the `JP` is taken for an unordered compare too, so a NaN remaining time is made 0
    /// and the cooldown ends at the tick.
    #[test]
    fn tick_0x0071c840_makes_a_nan_remaining_time_0() {
        let mut w = World::default();
        let c = cooling_creature(&mut w, f32::NAN);
        tick_frame(&mut w, c, 1.0);
        let l = left(&w, c, 10, "");
        assert_eq!(l, 0.0, "{l}");
        assert_eq!(fraction_left(&w, c, 10, ""), 0.0);
    }

    /// `CooldownManager::Tick` 0x0071C8C8-0x0071C8DA: the fraction left (+0x34) is the new remaining time over the duration
    /// set (+0x20) where 0 < duration.
    #[test]
    fn tick_0x0071c840_makes_the_fraction_the_remaining_time_over_the_duration() {
        let mut w = World::default();
        let c = cooling_creature(&mut w, 4.0);
        tick_frame(&mut w, c, 1.0);
        assert_eq!(fraction_left(&w, c, 10, ""), 0.75);
        tick_frame(&mut w, c, 0.5);
        assert_eq!(fraction_left(&w, c, 10, ""), 0.625);
    }

    /// `CooldownManager::Tick` 0x0071C8C4: a duration of 0, below 0 or NaN gives a fraction left of 0 (the `FLDZ` is passed
    /// on), whatever the remaining time.
    #[test]
    fn tick_0x0071c840_gives_a_fraction_of_0_for_a_duration_not_above_0() {
        for duration in [0.0, -1.0, f32::NAN] {
            let mut w = World::default();
            let c = creature(&mut w);
            w.get_mut(c).unwrap().creature.cooldowns.insert(
                (10, String::new()),
                crate::game::combat::Cooldown { end: 3.0, duration },
            );
            tick_frame(&mut w, c, 1.0);
            assert_eq!(left(&w, c, 10, ""), 2.0);
            assert_eq!(fraction_left(&w, c, 10, ""), 0.0, "duration {duration}");
        }
    }

    /// `CooldownManager::Tick` 0x0071C8DC-0x0071C909: an entry reaching 0 is taken off the cooling list and reads as no
    /// cooldown from then on; frames the creature is not ticked do not bring it back.
    #[test]
    fn tick_0x0071c840_ends_an_entry_reaching_0() {
        let mut w = World::default();
        let c = cooling_creature(&mut w, 2.0);
        tick_frame(&mut w, c, 2.0);
        assert_eq!(left(&w, c, 10, ""), 0.0);
        assert_eq!(fraction_left(&w, c, 10, ""), 0.0);
        for _ in 0..3 {
            w.now += 1.0;
            w.slice.set_client_pass([(c, None)]);
            super::tick_cooldowns(&mut w, 1.0);
        }
        assert_eq!(left(&w, c, 10, ""), 0.0, "an ended cooldown stays ended");
        tick_frame(&mut w, c, 1.0);
        assert_eq!(left(&w, c, 10, ""), 0.0);
    }

    /// `CooldownManager::Tick` 0x0071C8F1: an entry still above 0 stays cooling and the walk goes on, so every entry of the
    /// manager is ticked in the one call, an item's under its tag as the creature's own.
    #[test]
    fn tick_0x0071c840_ticks_every_entry_still_cooling() {
        let mut w = World::default();
        let c = cooling_creature(&mut w, 4.0);
        w.get_mut(c).unwrap().creature.cooldowns.insert(
            (20, "ring".into()),
            crate::game::combat::Cooldown {
                end: 6.0,
                duration: 6.0,
            },
        );
        tick_frame(&mut w, c, 1.0);
        assert_eq!(left(&w, c, 10, ""), 3.0);
        assert_eq!(left(&w, c, 20, "ring"), 5.0);
        tick_frame(&mut w, c, 1.0);
        assert_eq!(left(&w, c, 10, ""), 2.0);
        assert_eq!(left(&w, c, 20, "ring"), 4.0);
    }

    /// `CooldownManager::Tick` 0x0071C90E-0x0071C95B: the erase hands back the next entry, so one entry ending neither stops
    /// the walk nor touches the others, each taking the same seconds.
    #[test]
    fn tick_0x0071c840_ends_one_entry_without_stopping_the_others() {
        let mut w = World::default();
        let c = cooling_creature(&mut w, 2.0);
        w.get_mut(c).unwrap().abilities.add_ability(11);
        crate::game::combat::set_cooldown(&mut w, c, 11, "", 5.0);
        tick_frame(&mut w, c, 3.0);
        assert_eq!(left(&w, c, 10, ""), 0.0);
        assert_eq!(left(&w, c, 11, ""), 2.0);
        assert_eq!(fraction_left(&w, c, 11, ""), 0.4);
        tick_frame(&mut w, c, 1.0);
        assert_eq!(left(&w, c, 11, ""), 1.0);
    }

    /// `CCCreatureStats::TickCooldowns` 0x0071CA75-0x0071CA7F: the seconds given are passed on to the creature's manager as
    /// they are, each entry losing exactly those.
    #[test]
    fn tick_cooldowns_0x0071ca70_ticks_by_exactly_the_seconds_given() {
        let mut w = World::default();
        let c = cooling_creature(&mut w, 4.0);
        tick_frame(&mut w, c, 0.25);
        assert_eq!(left(&w, c, 10, ""), 3.75);
        tick_frame(&mut w, c, 1.5);
        assert_eq!(left(&w, c, 10, ""), 2.25);
    }

    /// `CCCreatureStats::TickCooldowns` 0x0071CA7A: the manager ticked is this creature's own; another creature's cooldowns,
    /// its update not run this frame, keep their remaining time.
    #[test]
    fn tick_cooldowns_0x0071ca70_ticks_only_the_creatures_own_manager() {
        let mut w = World::default();
        let c = cooling_creature(&mut w, 4.0);
        let d = creature(&mut w);
        w.get_mut(d).unwrap().abilities.add_ability(10);
        crate::game::combat::set_cooldown(&mut w, d, 10, "", 4.0);
        w.now += 1.0;
        w.slice.set_client_pass([(c, Some(1.0)), (d, None)]);
        super::tick_cooldowns(&mut w, 1.0);
        assert_eq!(left(&w, c, 10, ""), 3.0);
        assert_eq!(left(&w, d, 10, ""), 4.0);
    }

    /// `CCCreatureStats::Cooldowns` 0x0071CA24-0x0071CA53 through `TickCooldowns` 0x0071CA70: a creature with no manager yet
    /// gets an empty one, so the tick changes nothing and it still has no cooldowns.
    #[test]
    fn tick_cooldowns_0x0071ca70_leaves_a_creature_without_cooldowns_without_any() {
        let mut w = World::default();
        let c = creature(&mut w);
        tick_frame(&mut w, c, 1.0);
        assert!(w.get(c).unwrap().creature.cooldowns.is_empty());
        assert_eq!(left(&w, c, 10, ""), 0.0);
    }

    /// `LoadHeroicDefinitions` 0x007966D0: a heroic row takes its Type and EngineLink (0x007967C2), and table 0x10E's party rows are
    /// read only once a hero is set up (0x00796811).
    #[test]
    fn load_heroic_definitions_0x007966d0_reads_type_and_link_and_the_party_rows_only_for_a_hero() {
        struct Heroic;
        impl Data for Heroic {
            fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
                (table == TABLE_HEROIC && row == 0 && column == "EngineLink").then_some(1)
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
                match (table, column, row) {
                    (TABLE_HEROIC, "Type", 0) => Some("DEPLETABLE".into()),
                    (TABLE_HEROIC_PARTY, "Type", 0) => Some("SIMPLE".into()),
                    _ => None,
                }
            }
            /// One row in each heroic table, its ID its index.
            fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
                matches!(table, TABLE_HEROIC | TABLE_HEROIC_PARTY).then_some(1)
            }
            fn m2da_row_id(&self, _: i32, index: i32, _: &str) -> Option<i32> {
                Some(index)
            }
        }
        let mut w = World::default();
        let hero = w.hero();
        w.get_mut(hero)
            .unwrap()
            .state
            .remove(crate::world::creature::char_type::CHAR_TYPE);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Heroic);
        let rows = f.property_rows();
        assert_eq!(
            (rows[&HEROIC_FIRST].kind, rows[&HEROIC_FIRST].link),
            (Kind::Depletable, 1)
        );
        assert!(!rows.contains_key(&PARTY_FIRST), "no hero set up: no party rows");
        f.world
            .get_mut(hero)
            .unwrap()
            .state
            .insert(crate::world::creature::char_type::CHAR_TYPE, 1);
        assert!(f.property_rows().contains_key(&PARTY_FIRST));
    }
    /// Definitions tables whose row IDs are not their indices. properties.gda: four attributes, Min 0, Max 1000. HeroicStats
    /// (IDs 5, 6, 7): an attribute linked to defense (link 2) with Max 15, one with no Type and Min -5, a depletable whose
    /// row has regeneration columns. HeroicPartyStats (IDs 3, 4): a simple one with Max 50, one with no Type.
    struct HeroicDefinitions;

    /// [`HeroicDefinitions`]' heroic row IDs, by index.
    const HEROIC_IDS: [i32; 3] = [5, 6, 7];
    /// [`HeroicDefinitions`]' party row IDs, by index.
    const PARTY_IDS: [i32; 2] = [3, 4];

    impl Data for HeroicDefinitions {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (TABLE_HEROIC, "EngineLink", 5) => Some(2),
                (TABLE_HEROIC, "NonCombatEffect", 7) => Some(14),
                (TABLE_HEROIC, "CombatEffect", 7) => Some(28),
                _ => Some(0),
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, column, row) {
                (TABLE_HEROIC, "Max", 5) => Some(15.0),
                (TABLE_HEROIC, "Min", 6) => Some(-5.0),
                (TABLE_HEROIC_PARTY, "Max", 3) => Some(50.0),
                (_, "Min", _) => Some(0.0),
                (_, "Max", _) => Some(1000.0),
                _ => None,
            }
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            let kind = match (table, column, row) {
                (TABLE, "Type", _) => "ATTRIBUTE",
                (TABLE_HEROIC, "Type", 5) => "attribute",
                (TABLE_HEROIC, "Type", 7) => "Depletable",
                (TABLE_HEROIC_PARTY, "Type", 3) => "simple",
                _ => return None,
            };
            Some(kind.into())
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            match table {
                TABLE => Some(4),
                TABLE_HEROIC => Some(HEROIC_IDS.len() as i32),
                TABLE_HEROIC_PARTY => Some(PARTY_IDS.len() as i32),
                _ => None,
            }
        }
        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            let index = usize::try_from(index).ok()?;
            match table {
                TABLE => Some(index as i32),
                TABLE_HEROIC => HEROIC_IDS.get(index).copied(),
                TABLE_HEROIC_PARTY => PARTY_IDS.get(index).copied(),
                _ => None,
            }
        }
    }

    /// A world whose properties are [`HeroicDefinitions`]' rows, read by `load_property_rows` with its hero set up or not,
    /// and a creature in it.
    fn heroic_defined(hero: bool) -> (World, u32) {
        let mut w = World::default();
        let c = creature(&mut w);
        if !hero {
            let h = w.hero();
            w.get_mut(h)
                .unwrap()
                .state
                .remove(crate::world::creature::char_type::CHAR_TYPE);
        }
        let mut f = Functions::new(&mut w);
        f.data = Some(&HeroicDefinitions);
        load_property_rows(&mut f);
        (w, c)
    }

    /// `CreatureProperties::LoadHeroicDefinitions` (0x007966D0): a heroic property per row of table 0x10D up to its row count
    /// (0x0079672D), pushed in the table's order (0x007967C2): its id is 1000 plus the row's index, not the row's ID.
    #[test]
    fn load_heroic_definitions_0x007966d0_makes_a_heroic_property_per_row_at_its_index() {
        let (w, _) = heroic_defined(true);
        let kinds: Vec<i32> = (0..4).map(|i| property_kind(&w, HEROIC_FIRST + i)).collect();
        assert_eq!(
            kinds,
            [
                PROPERTY_TYPE_ATTRIBUTE,
                PROPERTY_TYPE_SIMPLE,
                PROPERTY_TYPE_DEPLETABLE,
                0
            ]
        );
        for id in HEROIC_IDS {
            assert_eq!(property_kind(&w, HEROIC_FIRST + id), 0, "{id}");
        }
    }

    /// `CreatureProperties::LoadHeroicDefinitions` (0x007966D0): a row with no Type is made a simple property (Create's last
    /// branch, 0x00796230) and the rows after it are still read (the loop runs to the count, 0x007967FF), in both tables.
    #[test]
    fn load_heroic_definitions_0x007966d0_makes_a_simple_property_of_a_row_with_no_type_and_reads_on() {
        let (w, _) = heroic_defined(true);
        assert_eq!(property_kind(&w, HEROIC_FIRST + 1), PROPERTY_TYPE_SIMPLE);
        assert_eq!(property_kind(&w, HEROIC_FIRST + 2), PROPERTY_TYPE_DEPLETABLE);
        assert_eq!(property_kind(&w, PARTY_FIRST + 1), PROPERTY_TYPE_SIMPLE);
    }

    /// `CreatureProperties::LoadHeroicDefinitions` (0x007966D0): each heroic and party property takes its row's EngineLink
    /// (0x007967AF) and its Min and Max (`SetLimitsFromRow`, 0x007967D2 and 0x007968DC).
    #[test]
    fn load_heroic_definitions_0x007966d0_takes_each_rows_link_and_limits() {
        let (mut w, c) = heroic_defined(true);
        let mut f = Functions::new(&mut w);
        f.data = Some(&HeroicDefinitions);
        assert_eq!(f.property(c, HEROIC_FIRST, TOTAL), Some(0.0));
        // Link 2: property 2's total above 10, within the row's Max of 15.
        f.set_property(c, 2, BASE, 15.0);
        assert_eq!(f.property(c, HEROIC_FIRST, TOTAL), Some(5.0));
        f.set_property(c, 2, BASE, 40.0);
        assert_eq!(f.property(c, HEROIC_FIRST, TOTAL), Some(15.0));
        f.set_property(c, HEROIC_FIRST + 1, BASE, -20.0);
        assert_eq!(f.property(c, HEROIC_FIRST + 1, TOTAL), Some(-5.0));
        f.set_property(c, PARTY_FIRST, BASE, 100.0);
        assert_eq!(f.property(c, PARTY_FIRST, TOTAL), Some(50.0));
    }

    /// `CreatureProperties::LoadHeroicDefinitions` (0x007966D0) reads no regeneration columns: a heroic depletable whose row has
    /// NonCombatEffect and CombatEffect keeps the constructor's 0 (0x0079CA4E).
    #[test]
    fn load_heroic_definitions_0x007966d0_gives_no_regeneration() {
        let (w, c) = heroic_defined(true);
        assert_eq!(regeneration_of(&w, w.get(c).unwrap(), HEROIC_FIRST + 2), Some((0, 0)));
    }

    /// `CreatureProperties::LoadHeroicDefinitions` (0x007966D0): only for the hero (`CMP byte [ESP+0xA4], 1` at 0x00796809) are
    /// table 0x10E's rows made the party-wide properties, 2000 plus each row's index (0x007968CC); the heroic ones are made
    /// either way.
    #[test]
    fn load_heroic_definitions_0x007966d0_makes_the_party_properties_for_the_hero_only() {
        let (w, _) = heroic_defined(false);
        assert_eq!(property_kind(&w, HEROIC_FIRST), PROPERTY_TYPE_ATTRIBUTE);
        assert_eq!(property_kind(&w, PARTY_FIRST), 0);
        let (w, _) = heroic_defined(true);
        let kinds: Vec<i32> = (0..3).map(|i| property_kind(&w, PARTY_FIRST + i)).collect();
        assert_eq!(kinds, [PROPERTY_TYPE_SIMPLE, PROPERTY_TYPE_SIMPLE, 0]);
        for id in PARTY_IDS {
            assert_eq!(property_kind(&w, PARTY_FIRST + id), 0, "{id}");
        }
    }

    /// A row of `kind` with no limits, link or regeneration.
    fn row_of(kind: Kind) -> Row {
        Row {
            kind,
            min: 0.0,
            max: 100.0,
            link: 0,
            regen: 0,
            regen_combat: 0,
        }
    }

    /// `ForScript_GetCreaturePropertyType` (0x0066C770): an id below 1000 the creature's own set holds answers its property's
    /// class, vtable slot 0 (0x0066C7AD): attribute 1, simple 2, depletable 3, derived 4.
    #[test]
    fn get_creature_property_type_0x0066c770_answers_an_own_propertys_class() {
        let mut w = World::default();
        let rows: Rows = [
            (0, row_of(Kind::Attribute)),
            (1, row_of(Kind::Simple)),
            (2, row_of(Kind::Depletable)),
            (3, row_of(Kind::Derived)),
        ]
        .into_iter()
        .collect();
        w.property_rows = Some(Arc::new(rows));
        let kinds: Vec<i32> = (0..4).map(|id| property_kind(&w, id)).collect();
        assert_eq!(
            kinds,
            [
                PROPERTY_TYPE_ATTRIBUTE,
                PROPERTY_TYPE_SIMPLE,
                PROPERTY_TYPE_DEPLETABLE,
                PROPERTY_TYPE_DERIVED
            ]
        );
    }

    /// 0x0066C792 then 0x0066C806: an id below 1000 past the creature's own set answers 0 (properties.gda's four rows here).
    #[test]
    fn get_creature_property_type_0x0066c770_answers_0_past_the_own_set() {
        let (w, _) = heroic_defined(true);
        assert_eq!(property_kind(&w, 3), PROPERTY_TYPE_ATTRIBUTE);
        assert_eq!(property_kind(&w, 4), 0);
        assert_eq!(property_kind(&w, HEROIC_FIRST - 1), 0);
    }

    /// 0x0066C7D3: an id from 1000 to 1999 reads the heroic set at index id - 1000 and answers its class (0x0066C7F8).
    #[test]
    fn get_creature_property_type_0x0066c770_answers_a_heroic_propertys_class_at_id_less_1000() {
        let (w, _) = heroic_defined(true);
        assert_eq!(property_kind(&w, HEROIC_FIRST), PROPERTY_TYPE_ATTRIBUTE);
        assert_eq!(property_kind(&w, HEROIC_FIRST + 1), PROPERTY_TYPE_SIMPLE);
        assert_eq!(property_kind(&w, HEROIC_FIRST + 2), PROPERTY_TYPE_DEPLETABLE);
    }

    /// 0x0066C7DB to 0x0066C800, `JC 0x0066C862` at 0x0066C806: a heroic id past the heroic set answers 0, the id below
    /// 2000 jumping to the return of 0 before the party branch at 0x0066C808, however many party properties there are.
    #[test]
    fn get_creature_property_type_0x0066c770_answers_0_past_the_heroic_set_without_reading_the_party_set() {
        let mut w = World::default();
        let mut rows: Rows = [(HEROIC_FIRST, row_of(Kind::Attribute))].into_iter().collect();
        rows.extend((0..10).map(|i| (PARTY_FIRST + i, row_of(Kind::Depletable))));
        w.property_rows = Some(Arc::new(rows));
        assert_eq!(property_kind(&w, HEROIC_FIRST), PROPERTY_TYPE_ATTRIBUTE);
        for id in [HEROIC_FIRST + 1, HEROIC_FIRST + 3, PARTY_FIRST - 1] {
            assert_eq!(property_kind(&w, id), 0, "{id}");
        }
        assert_eq!(property_kind(&w, PARTY_FIRST + 3), PROPERTY_TYPE_DEPLETABLE);
    }

    /// 0x0066C823: an id of 2000 or more reads `s_partyProperties` at index id - 2000 (0x0066C85A), 0 past it (0x0066C82B), and
    /// the set is empty, every party id 0, until the hero is set up (`LoadHeroicDefinitions` 0x007966D0, 0x00796809).
    #[test]
    fn get_creature_property_type_0x0066c770_answers_a_party_propertys_class_once_the_hero_is_set_up() {
        let (w, _) = heroic_defined(false);
        assert_eq!(property_kind(&w, PARTY_FIRST), 0);
        assert_eq!(property_kind(&w, PARTY_FIRST + 1), 0);
        let (w, _) = heroic_defined(true);
        assert_eq!(property_kind(&w, PARTY_FIRST), PROPERTY_TYPE_SIMPLE);
        assert_eq!(property_kind(&w, PARTY_FIRST + 1), PROPERTY_TYPE_SIMPLE);
        assert_eq!(property_kind(&w, PARTY_FIRST + 2), 0);
    }

    /// The unsigned compares (0x0066C77F, 0x0066C7BB): a negative id is past every set and answers 0.
    #[test]
    fn get_creature_property_type_0x0066c770_answers_0_for_a_negative_id() {
        let (w, _) = heroic_defined(true);
        for id in [-1, -HEROIC_FIRST, -PARTY_FIRST, i32::MIN] {
            assert_eq!(property_kind(&w, id), 0, "{id}");
        }
    }

    /// `CreatureProperty::Create` (0x00796230): the class by the upper-cased Type string; DERIVED has its own, and a string it does
    /// not know makes a simple property (its last branch, 0x00796230).
    #[test]
    fn create_0x00796230_makes_a_derived_class_and_a_simple_one_for_an_unknown_type() {
        struct Types;
        impl Data for Types {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, column: &str, row: i32, _: &str) -> Option<String> {
                let types = ["attribute", "SIMPLE", "Depletable", "derived", "nonsense"];
                (column == "Type").then(|| types.get(usize::try_from(row).ok()?).map(|t| (*t).to_string()))?
            }
        }
        let kinds: Vec<Kind> = (0..5).map(|i| made_row(&Types, TABLE, i, false).kind).collect();
        assert_eq!(
            kinds,
            [
                Kind::Attribute,
                Kind::Simple,
                Kind::Depletable,
                Kind::Derived,
                Kind::Simple
            ]
        );
        assert_eq!(
            kinds.into_iter().map(kind_id).collect::<Vec<_>>(),
            [
                PROPERTY_TYPE_ATTRIBUTE,
                PROPERTY_TYPE_SIMPLE,
                PROPERTY_TYPE_DEPLETABLE,
                PROPERTY_TYPE_DERIVED,
                PROPERTY_TYPE_SIMPLE
            ]
        );
    }

    /// A properties.gda (table 98) of five rows whose IDs are not their indices: 10 an attribute linked to defense (link 2,
    /// the DEX share), 20 a depletable regenerating by 14 and 28, 30 with no Type and its own limits, 40 a derived one, 50
    /// a depletable with no regeneration.
    struct Definitions;

    /// [`Definitions`]' row IDs, by index.
    const DEFINITION_IDS: [i32; 5] = [10, 20, 30, 40, 50];

    impl Data for Definitions {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (TABLE, "EngineLink", 10) => Some(2),
                (TABLE, "NonCombatEffect", 20) => Some(14),
                (TABLE, "CombatEffect", 20) => Some(28),
                (TABLE, _, _) => Some(0),
                _ => None,
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, column, row) {
                (TABLE, "Min", 30) => Some(-5.0),
                (TABLE, "Max", 30) => Some(50.0),
                (TABLE, "Min", _) => Some(0.0),
                (TABLE, "Max", _) => Some(1000.0),
                _ => None,
            }
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            let kind = match (table, column, row) {
                (TABLE, "Type", 10) => "attribute",
                (TABLE, "Type", 20) => "Depletable",
                (TABLE, "Type", 40) => "derived",
                (TABLE, "Type", 50) => "DEPLETABLE",
                _ => return None,
            };
            Some(kind.into())
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == TABLE).then_some(DEFINITION_IDS.len() as i32)
        }
        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            (table == TABLE)
                .then(|| DEFINITION_IDS.get(usize::try_from(index).ok()?).copied())
                .flatten()
        }
    }

    /// A world whose properties are [`Definitions`]' rows, read by `load_property_rows`, and a creature in it.
    fn defined() -> (World, u32) {
        let mut w = World::default();
        let c = creature(&mut w);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Definitions);
        load_property_rows(&mut f);
        (w, c)
    }

    /// `CreatureProperties::LoadDefinitions` (0x007964F0): a default property per row up to the row count (slot 0x14), pushed
    /// in the table's order (0x007965CC), so its id is the row's index, not the row's ID.
    #[test]
    fn load_definitions_0x007964f0_makes_a_property_per_row_at_its_index() {
        let (w, _) = defined();
        let mut ids = property_ids(&w);
        ids.sort_unstable();
        assert_eq!(ids, [0, 1, 2, 3, 4]);
        for id in DEFINITION_IDS {
            assert_eq!(property_kind(&w, id), 0, "{id}");
        }
    }

    /// `CreatureProperties::LoadDefinitions` (0x007964F0): each row's Type, upper-cased, makes its class (Create 0x00796230); a
    /// row with no Type is made a simple one, as an unknown string is.
    #[test]
    fn load_definitions_0x007964f0_makes_each_class_by_type_and_a_simple_one_for_no_type() {
        let (w, _) = defined();
        let kinds: Vec<i32> = (0..5).map(|id| property_kind(&w, id)).collect();
        assert_eq!(
            kinds,
            [
                PROPERTY_TYPE_ATTRIBUTE,
                PROPERTY_TYPE_DEPLETABLE,
                PROPERTY_TYPE_SIMPLE,
                PROPERTY_TYPE_DERIVED,
                PROPERTY_TYPE_DEPLETABLE
            ]
        );
    }

    /// `CreatureProperties::LoadDefinitions` (0x007964F0): a property's link is its row's EngineLink (0x007965B5, handed to
    /// Create): property 0's link 2 adds property 2's total above 10 to its own.
    #[test]
    fn load_definitions_0x007964f0_takes_each_rows_engine_link() {
        let (mut w, c) = defined();
        let mut f = Functions::new(&mut w);
        f.data = Some(&Definitions);
        assert_eq!(f.property(c, 0, TOTAL), Some(0.0));
        f.set_property(c, 2, BASE, 15.0);
        assert_eq!(f.property(c, 0, TOTAL), Some(5.0));
    }

    /// `CreatureProperties::LoadDefinitions` (0x007964F0): each property's limits are its row's Min and Max
    /// (`SetLimitsFromRow` 0x0079C390, CALL 0x007965DC), read from that row's cells.
    #[test]
    fn load_definitions_0x007964f0_limits_each_property_by_its_rows_min_and_max() {
        let (mut w, c) = defined();
        let mut f = Functions::new(&mut w);
        f.data = Some(&Definitions);
        f.set_property(c, 2, BASE, 100.0);
        assert_eq!(f.property(c, 2, TOTAL), Some(50.0));
        f.set_property(c, 2, BASE, -20.0);
        assert_eq!(f.property(c, 2, TOTAL), Some(-5.0));
        f.set_property(c, 0, BASE, 2000.0);
        assert_eq!(f.property(c, 0, TOTAL), Some(1000.0));
    }

    /// `CreatureProperties::LoadDefinitions` (0x007964F0): a depletable's regeneration ids are its row's NonCombatEffect and
    /// CombatEffect (SetRegenerationParameter kinds 0 and 1, 0x00796685 and 0x00796695); both 0 leaves the constructor's 0.
    #[test]
    fn load_definitions_0x007964f0_gives_a_depletable_its_rows_regeneration() {
        let (w, c) = defined();
        let o = w.get(c).unwrap();
        assert_eq!(regeneration_of(&w, o, 1), Some((14, 28)));
        assert_eq!(regeneration_of(&w, o, 4), Some((0, 0)));
    }

    /// `CreatureProperties::LoadDefinitions` (0x007964F0) reads table 98 alone (FindTable 0x62, 0x0079652C): none of its rows is a
    /// heroic or party-wide property.
    #[test]
    fn load_definitions_0x007964f0_makes_no_heroic_or_party_property() {
        let (w, _) = defined();
        for id in [HEROIC_FIRST, HEROIC_FIRST + 1, PARTY_FIRST, PARTY_FIRST + 1] {
            assert_eq!(property_kind(&w, id), 0, "{id}");
        }
        assert!(property_ids(&w).iter().all(|&id| id < HEROIC_FIRST));
    }

    /// properties.gda (table 98) as far as the step reads it: health (7) and mana or stamina (8) depletable, regenerating
    /// out of combat by the attributes 14 and 15.
    struct Properties;

    impl crate::world::game::Data for Properties {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (98, "NonCombatEffect", 7) => Some(14),
                (98, "NonCombatEffect", 8) => Some(15),
                (98, _, _) => Some(0),
                _ => None,
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, column, row) {
                (98, "Min", 7 | 8) => Some(0.0),
                (98, "Min", _) => Some(-100.0),
                (98, "Max", _) => Some(1000.0),
                _ => None,
            }
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            match (table, column, row) {
                (98, "Type", 7 | 8) => Some("DEPLETABLE".into()),
                (98, "Type", 14 | 15) => Some("ATTRIBUTE".into()),
                _ => None,
            }
        }
        /// Rows 0 to 15, each ID its index.
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == TABLE).then_some(16)
        }
        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            (table == TABLE).then_some(index)
        }
    }

    /// `MANA_STAM_DEPLETED`, script.ldf's `EVENT_TYPE_MANA_STAM_DEPLETED`.
    const MANA_STAM_DEPLETED: i32 = 64;

    /// A creature with health 10 of 50 and mana `mana` of 30, its mana regenerating by `rate` a step (property values: 2 the
    /// base, 3 the current).
    fn regenerating(rate: f32, mana: f32) -> (World, u32) {
        let (mut w, area) = world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let p = &mut w.get_mut(c).unwrap().properties;
        p.insert((7, 2), 50.0);
        p.insert((7, 3), 10.0);
        p.insert((MANA_STAMINA, 2), 30.0);
        p.insert((MANA_STAMINA, 3), mana);
        p.insert((15, 2), rate);
        (w, c)
    }

    fn step(w: &mut World, c: u32) {
        let mut f = Functions::new(w);
        f.data = Some(&Properties);
        regenerate_one(&mut f, c, 3.1);
    }

    /// `UpdateRegeneration` 0x0071B214: after its steps it always notifies the mana or stamina handler with the current from
    /// before them (`NotifyPropertyChanged(8, old, 1)`, 0x00719A00): a negative regeneration that takes it from above 0 to 0
    /// raises MANA_STAM_DEPLETED (`OnManaStaminaChanged` 0x006AFB90); one that leaves it above 0 raises nothing.
    #[test]
    fn update_regeneration_tells_a_creature_its_mana_ran_out() {
        let (mut w, c) = regenerating(-5.0, 3.0);
        step(&mut w, c);
        let depleted = |w: &mut World, c: u32| {
            events(w)
                .iter()
                .filter(|e| e.0 == c && e.1 == MANA_STAM_DEPLETED)
                .count()
        };
        assert_eq!(depleted(&mut w, c), 1);
        let (mut w, c) = regenerating(-5.0, 20.0);
        step(&mut w, c);
        assert_eq!(depleted(&mut w, c), 0);
    }

    /// Fixture: the attributes health (7) regenerates by, out of combat and in it.
    const HEALTH_REGEN: i32 = 14;
    const HEALTH_REGEN_COMBAT: i32 = 28;
    /// Fixture: the attributes mana or stamina (8) regenerates by, out of combat and in it.
    const MANA_REGEN: i32 = 15;
    const MANA_REGEN_COMBAT: i32 = 29;

    /// Fixture: properties.gda as `UpdateRegeneration` reads it: health and mana or stamina depletable from 0 to their
    /// base, each regenerating by its own attributes.
    fn update_regeneration_rows() -> Rows {
        let attribute = Row {
            kind: Kind::Attribute,
            min: -100.0,
            max: 1000.0,
            link: 0,
            regen: 0,
            regen_combat: 0,
        };
        let depletable = |regen, regen_combat| Row {
            kind: Kind::Depletable,
            min: 0.0,
            max: 1000.0,
            link: 0,
            regen,
            regen_combat,
        };
        let mut rows: Rows = [HEALTH_REGEN, HEALTH_REGEN_COMBAT, MANA_REGEN, MANA_REGEN_COMBAT]
            .into_iter()
            .map(|id| (id, attribute))
            .collect();
        rows.insert(
            crate::game::combat::HEALTH,
            depletable(HEALTH_REGEN, HEALTH_REGEN_COMBAT),
        );
        rows.insert(MANA_STAMINA, depletable(MANA_REGEN, MANA_REGEN_COMBAT));
        rows
    }

    /// A creature over `rows` with health and mana or stamina of 100 at `health` and `mana`, each attribute in `rates` its
    /// base.
    fn update_regeneration_creature(rows: &Rows, health: f32, mana: f32, rates: &[(i32, f32)]) -> (World, u32) {
        let mut w = World {
            property_rows: Some(Arc::new(rows.clone())),
            ..Default::default()
        };
        let c = creature(&mut w);
        let o = w.get_mut(c).unwrap();
        for (p, current) in [(crate::game::combat::HEALTH, health), (MANA_STAMINA, mana)] {
            set(rows, o, p, BASE, 100.0);
            set(rows, o, p, CURRENT, current);
        }
        for &(p, rate) in rates {
            set(rows, o, p, BASE, rate);
        }
        (w, c)
    }

    /// One update of the creature given `seconds`.
    fn update_regeneration(w: &mut World, c: u32, seconds: f32) {
        regenerate_one(&mut Functions::new(w), c, seconds);
    }

    fn health(w: &World, c: u32) -> f32 {
        property_current(w, c, crate::game::combat::HEALTH)
    }

    fn mana(w: &World, c: u32) -> f32 {
        property_current(w, c, MANA_STAMINA)
    }

    fn accumulated(w: &World, c: u32) -> f32 {
        w.get(c).unwrap().creature.regenerate_ms
    }

    fn death_effects(w: &World, c: u32) -> usize {
        w.get(c)
            .unwrap()
            .effects
            .iter()
            .filter(|e| e.duration_type == crate::game::effects::DURATION_DEATH)
            .count()
    }

    /// 0x0071B0EB `ADD [EDI+0x58], EAX`: each update's milliseconds are added to the accumulator, and what a step leaves is
    /// kept for the next update.
    #[test]
    fn update_regeneration_0x0071b0e0_accumulates_the_updates_milliseconds() {
        let rows = update_regeneration_rows();
        let (mut w, c) = update_regeneration_creature(&rows, 10.0, 50.0, &[(HEALTH_REGEN, 1.0)]);
        update_regeneration(&mut w, c, 2.0);
        assert_eq!(accumulated(&w, c), 2000.0);
        assert_eq!(health(&w, c), 10.0);
        update_regeneration(&mut w, c, 1.5);
        assert_eq!(health(&w, c), 11.0, "3500 ms over two updates make a step");
        assert_eq!(accumulated(&w, c), 500.0);
        update_regeneration(&mut w, c, 2.75);
        assert_eq!(health(&w, c), 12.0, "the 500 left over count towards the next step");
        assert_eq!(accumulated(&w, c), 250.0);
    }

    /// The period is 3000 ms out of combat and 2000 ms in it (EBP 0xBB8 at 0x0071B101, 0x7D0 at 0x0071B0F5), in combat
    /// being a combat state of 1.
    #[test]
    fn update_regeneration_0x0071b0e0_steps_each_3000_ms_out_of_combat_and_2000_in_it() {
        let rows = update_regeneration_rows();
        let rates = [(HEALTH_REGEN, 1.0), (HEALTH_REGEN_COMBAT, 1.0)];
        let (mut w, c) = update_regeneration_creature(&rows, 10.0, 50.0, &rates);
        update_regeneration(&mut w, c, 2.5);
        assert_eq!(health(&w, c), 10.0, "2500 ms is not a step out of combat");
        update_regeneration(&mut w, c, 1.0);
        assert_eq!(health(&w, c), 11.0);
        assert_eq!(accumulated(&w, c), 500.0);

        let (mut w, c) = update_regeneration_creature(&rows, 10.0, 50.0, &rates);
        w.get_mut(c).unwrap().state.insert("combat_state", 1);
        update_regeneration(&mut w, c, 2.5);
        assert_eq!(health(&w, c), 11.0, "2500 ms is a step in combat");
        assert_eq!(accumulated(&w, c), 500.0);
    }

    /// 0x0071B17D `JLE` and 0x0071B1EE `JG`: a step runs only while the accumulator is strictly past the period; exactly
    /// one period is not a step.
    #[test]
    fn update_regeneration_0x0071b0e0_steps_only_strictly_past_the_period() {
        let rows = update_regeneration_rows();
        let rates = [(HEALTH_REGEN, 1.0), (HEALTH_REGEN_COMBAT, 1.0)];
        let (mut w, c) = update_regeneration_creature(&rows, 10.0, 50.0, &rates);
        update_regeneration(&mut w, c, 3.0);
        assert_eq!(health(&w, c), 10.0);
        assert_eq!(accumulated(&w, c), 3000.0);
        update_regeneration(&mut w, c, 0.25);
        assert_eq!(health(&w, c), 11.0);
        assert_eq!(accumulated(&w, c), 250.0);

        let (mut w, c) = update_regeneration_creature(&rows, 10.0, 50.0, &rates);
        w.get_mut(c).unwrap().state.insert("combat_state", 1);
        update_regeneration(&mut w, c, 2.0);
        assert_eq!(health(&w, c), 10.0, "exactly 2000 ms in combat is not a step");
        assert_eq!(accumulated(&w, c), 2000.0);
    }

    /// 0x0071B186 `SUB [EDI+0x58], EBP`, back to 0x0071B186 by 0x0071B1F1: an update of several periods makes as many
    /// steps, the rest kept.
    #[test]
    fn update_regeneration_0x0071b0e0_makes_a_step_for_each_whole_period() {
        let rows = update_regeneration_rows();
        let (mut w, c) = update_regeneration_creature(&rows, 10.0, 50.0, &[(HEALTH_REGEN, 1.0)]);
        update_regeneration(&mut w, c, 9.5);
        assert_eq!(health(&w, c), 13.0);
        assert_eq!(accumulated(&w, c), 500.0);
    }

    /// 0x0071B1D2-0x0071B1DD (`FLDZ; FCOMP; TEST AH, 0x5; JP`): only a health current strictly above 0 lets a step
    /// regenerate; at 0 or NaN the step's period is still taken off and nothing regenerates.
    #[test]
    fn update_regeneration_0x0071b0e0_regenerates_nothing_while_health_is_not_above_zero() {
        let rows = update_regeneration_rows();
        let rates = [(HEALTH_REGEN, 1.0), (MANA_REGEN, 1.0)];
        let (mut w, c) = update_regeneration_creature(&rows, 0.0, 50.0, &rates);
        update_regeneration(&mut w, c, 6.5);
        assert_eq!(health(&w, c), 0.0);
        assert_eq!(mana(&w, c), 50.0);
        assert_eq!(accumulated(&w, c), 500.0, "the two steps' periods are taken off");

        let (mut w, c) = update_regeneration_creature(&rows, 10.0, 50.0, &rates);
        w.get_mut(c)
            .unwrap()
            .properties
            .insert((crate::game::combat::HEALTH, CURRENT), f32::NAN);
        update_regeneration(&mut w, c, 3.5);
        assert_eq!(mana(&w, c), 50.0, "a NaN health compares unordered and skips the step");
        assert_eq!(accumulated(&w, c), 500.0);
    }

    /// 0x0071B18C-0x0071B1A4: a creature with no health property (7) never regenerates, and its periods still pass.
    #[test]
    fn update_regeneration_0x0071b0e0_without_health_regenerates_nothing() {
        let mut rows = update_regeneration_rows();
        rows.remove(&crate::game::combat::HEALTH);
        let (mut w, c) = update_regeneration_creature(&rows, 10.0, 50.0, &[(MANA_REGEN, 1.0)]);
        update_regeneration(&mut w, c, 3.5);
        assert_eq!(mana(&w, c), 50.0);
        assert_eq!(accumulated(&w, c), 500.0);
    }

    /// The health is asked again at each step (0x0071B189, inside the loop): a negative regeneration that takes it to 0
    /// stops the steps after, the mana or stamina included.
    #[test]
    fn update_regeneration_0x0071b0e0_asks_the_health_at_each_step() {
        let rows = update_regeneration_rows();
        let rates = [(HEALTH_REGEN, -6.0), (MANA_REGEN, 1.0)];
        let (mut w, c) = update_regeneration_creature(&rows, 10.0, 50.0, &rates);
        update_regeneration(&mut w, c, 9.5);
        assert_eq!(health(&w, c), 0.0, "10, 4, then 0 at its floor");
        assert_eq!(
            mana(&w, c),
            52.0,
            "the third step finds health at 0 and regenerates nothing"
        );
        assert_eq!(accumulated(&w, c), 500.0);
    }

    /// RegenerateAll's argument (EBX, 0x0071B0FA / 0x0071B106, pushed at 0x0071B1DF): in combat each depletable steps by its
    /// CombatEffect, out of it by its NonCombatEffect.
    #[test]
    fn update_regeneration_0x0071b0e0_regenerates_by_the_combat_or_non_combat_effect() {
        let rows = update_regeneration_rows();
        let rates = [
            (HEALTH_REGEN, 1.0),
            (HEALTH_REGEN_COMBAT, 5.0),
            (MANA_REGEN, 2.0),
            (MANA_REGEN_COMBAT, 7.0),
        ];
        let (mut w, c) = update_regeneration_creature(&rows, 10.0, 50.0, &rates);
        update_regeneration(&mut w, c, 3.5);
        assert_eq!((health(&w, c), mana(&w, c)), (11.0, 52.0));
        w.get_mut(c).unwrap().state.insert("combat_state", 1);
        update_regeneration(&mut w, c, 2.0);
        assert_eq!((health(&w, c), mana(&w, c)), (16.0, 59.0));
    }

    /// `CCCreatureStats::RegenerateAll` (0x00795BA0) given 0 (out of combat): each depletable's step (slot +0x34,
    /// `CreaturePropertyDepletable::Regenerate` 0x0079CAD0) adds the total of its NonCombatEffect (+0x64, read at 0x0079CAE9
    /// for an argument of 0) alone.
    #[test]
    fn regenerate_all_0x00795ba0_out_of_combat_steps_by_the_non_combat_effect() {
        let rows = update_regeneration_rows();
        let rates = [(HEALTH_REGEN, 3.0), (HEALTH_REGEN_COMBAT, 40.0)];
        let (mut w, c) = update_regeneration_creature(&rows, 10.0, 50.0, &rates);
        update_regeneration(&mut w, c, 3.5);
        assert_eq!(health(&w, c), 13.0);
    }

    /// `CCCreatureStats::RegenerateAll` (0x00795BA0) given 1 (in combat): each depletable's step adds its CombatEffect's
    /// total alone (+0x6C, read at 0x0079CB0D for an argument of 1).
    #[test]
    fn regenerate_all_0x00795ba0_in_combat_steps_by_the_combat_effect() {
        let rows = update_regeneration_rows();
        let rates = [(HEALTH_REGEN, 40.0), (HEALTH_REGEN_COMBAT, 3.0)];
        let (mut w, c) = update_regeneration_creature(&rows, 10.0, 50.0, &rates);
        w.get_mut(c).unwrap().state.insert("combat_state", 1);
        update_regeneration(&mut w, c, 2.5);
        assert_eq!(health(&w, c), 13.0);
    }

    /// `CreaturePropertyDepletable::Regenerate` (0x0079CAD0) given 0: the current gains the total of the out-of-combat
    /// regeneration property (+0x64, GetTotal at 0x0079CAF3), not the in-combat one.
    #[test]
    fn regenerate_0x0079cad0_out_of_combat_adds_the_non_combat_total() {
        let rows = update_regeneration_rows();
        let rates = [(HEALTH_REGEN, 2.0), (HEALTH_REGEN_COMBAT, 9.0)];
        let (mut w, c) = update_regeneration_creature(&rows, 10.0, 50.0, &rates);
        update_regeneration(&mut w, c, 3.5);
        assert_eq!(health(&w, c), 12.0);
    }

    /// `CreaturePropertyDepletable::Regenerate` (0x0079CAD0) given 1: the current gains the total of the in-combat
    /// regeneration property (+0x6C, GetTotal at 0x0079CB17), not the out-of-combat one.
    #[test]
    fn regenerate_0x0079cad0_in_combat_adds_the_combat_total() {
        let rows = update_regeneration_rows();
        let rates = [(HEALTH_REGEN, 2.0), (HEALTH_REGEN_COMBAT, 9.0)];
        let (mut w, c) = update_regeneration_creature(&rows, 10.0, 50.0, &rates);
        w.get_mut(c).unwrap().state.insert("combat_state", 1);
        update_regeneration(&mut w, c, 2.5);
        assert_eq!(health(&w, c), 19.0);
    }

    /// `CreaturePropertyDepletable::Regenerate` (0x0079CAD0): the gain goes through AddCurrent (slot +0x28, 0x0079C4A0, then
    /// SetCurrent 0x0079C8D0), so the current stays within its total above and its minimum (0 here) below.
    #[test]
    fn regenerate_0x0079cad0_keeps_the_current_within_its_limits() {
        let rows = update_regeneration_rows();
        let (mut w, c) = update_regeneration_creature(&rows, 95.0, 20.0, &[(HEALTH_REGEN, 30.0), (MANA_REGEN, -30.0)]);
        update_regeneration(&mut w, c, 3.5);
        assert_eq!(health(&w, c), 100.0, "95 + 30 within the total of 100");
        assert_eq!(mana(&w, c), 0.0, "20 - 30 no lower than the minimum");
    }

    /// `CreaturePropertyDepletable::Regenerate` (0x0079CAD0): while the "don't regenerate" flag (+0x74, SetPlot's on
    /// Health) is set, the step returns at once (CMP at 0x0079CADA); another depletable still steps.
    #[test]
    fn regenerate_0x0079cad0_does_nothing_while_the_dont_regenerate_flag_is_set() {
        let rows = update_regeneration_rows();
        let rates = [(HEALTH_REGEN, 2.0), (MANA_REGEN, 3.0)];
        let (mut w, c) = update_regeneration_creature(&rows, 10.0, 50.0, &rates);
        w.get_mut(c)
            .unwrap()
            .state
            .insert(crate::world::creature::immortal::HEALTH_NO_REGEN, 1);
        update_regeneration(&mut w, c, 3.5);
        assert_eq!(health(&w, c), 10.0);
        assert_eq!(mana(&w, c), 53.0);
    }

    /// `CreaturePropertyDepletable::Regenerate` (0x0079CAD0): a regeneration id not above 0 runs no step (`TEST; JLE` at
    /// 0x0079CAEC and 0x0079CB10), so a current above its total keeps its value; a positive id whose total is 0 steps,
    /// and AddCurrent's SetCurrent brings the current back within the total.
    #[test]
    fn regenerate_0x0079cad0_skips_a_regeneration_id_not_above_zero() {
        let rows = update_regeneration_rows();
        let above_total = |regen| {
            let (mut w, c) = update_regeneration_creature(&rows, 10.0, 50.0, &[]);
            w.get_mut(c)
                .unwrap()
                .properties
                .insert((crate::game::combat::HEALTH, CURRENT), 150.0);
            restore_regeneration(&mut w, c, crate::game::combat::HEALTH, Some(regen), None);
            update_regeneration(&mut w, c, 3.5);
            health(&w, c)
        };
        assert_eq!(above_total(-1), 150.0);
        assert_eq!(above_total(0), 150.0);
        assert_eq!(above_total(HEALTH_REGEN), 100.0);
    }

    /// `CreaturePropertyDepletable::Regenerate` (0x0079CAD0) with a regeneration id above 0 that the creature holds no
    /// property for: `CreatureProperties::GetTotal` (0x006435C0) answers 0 (FLDZ at 0x006436A1) and the step still runs
    /// AddCurrent (0x0079CB01), whose SetCurrent (0x0079C8D0) brings a current above its total back within it.
    #[test]
    fn regenerate_0x0079cad0_steps_by_zero_for_an_id_with_no_property() {
        let rows = update_regeneration_rows();
        let no_property = 99;
        assert!(!rows.contains_key(&no_property), "fixture: no row for the id");
        let (mut w, c) = update_regeneration_creature(&rows, 10.0, 50.0, &[]);
        w.get_mut(c)
            .unwrap()
            .properties
            .insert((crate::game::combat::HEALTH, CURRENT), 150.0);
        restore_regeneration(&mut w, c, crate::game::combat::HEALTH, Some(no_property), None);
        update_regeneration(&mut w, c, 3.5);
        assert_eq!(health(&w, c), 100.0);
    }

    /// Fixture: the EngineLink whose function is `Formula_Attack` (0x0079CB30, entry 1 of the table at 0x00C0F604).
    const ATTACK_LINK: i32 = 1;
    /// Fixture: a derived property linked to the attack formula.
    const ATTACK: i32 = 50;

    /// The total of `ATTACK` (its base 0, no modifier, limits wide enough) for a creature whose attributes 1 (STR) and
    /// 2 (DEX) have the bases in `attributes`; an attribute left out of `attributes` has no row at all.
    fn attack_share(attributes: &[(i32, f32)]) -> f32 {
        let mut rows: Rows = rows()
            .into_iter()
            .filter(|(id, _)| ![1, 2].contains(id) || attributes.iter().any(|(a, _)| a == id))
            .collect();
        rows.insert(
            ATTACK,
            Row {
                kind: Kind::Derived,
                min: -1000.0,
                max: 1000.0,
                link: ATTACK_LINK,
                regen: 0,
                regen_combat: 0,
            },
        );
        let mut w = World {
            property_rows: Some(Arc::new(rows)),
            ..Default::default()
        };
        let c = creature(&mut w);
        for &(a, base) in attributes {
            restore_property(&mut w, c, a, base, 0.0, None);
        }
        property_total(&w, c, ATTACK)
    }

    /// `DerivedFunctionality::Formula_Attack` (0x0079CB30): half of STR's total above 10 plus half of DEX's (the doubles 10
    /// at 0x00AE7D48 and 0.5 at 0x00AE70F8, summed at 0x0079CC7A).
    #[test]
    fn formula_attack_0x0079cb30_halves_str_and_dex_above_ten() {
        assert_eq!(attack_share(&[(1, 14.0), (2, 20.0)]), 7.0);
        assert_eq!(attack_share(&[(1, 10.0), (2, 10.0)]), 0.0);
    }

    /// `DerivedFunctionality::Formula_Attack` (0x0079CB30): an attribute at or below 10 adds 0, not a negative half
    /// (`FLDZ; FCOM; TEST AH, 0x5; JP` at 0x0079CB80 and 0x0079CC23), so it takes nothing from the other's.
    #[test]
    fn formula_attack_0x0079cb30_floors_each_term_at_zero() {
        assert_eq!(attack_share(&[(1, 4.0), (2, 16.0)]), 3.0);
        assert_eq!(attack_share(&[(1, 18.0), (2, 0.0)]), 4.0);
    }

    /// `DerivedFunctionality::Formula_Attack` (0x0079CB30): an attribute the creature holds no property for reads as 0
    /// (FLDZ at 0x0079CB6A, 0x0079CC0D), so it adds nothing.
    #[test]
    fn formula_attack_0x0079cb30_reads_a_missing_attribute_as_zero() {
        assert_eq!(attack_share(&[(1, 14.0)]), 2.0);
        assert_eq!(attack_share(&[(2, 16.0)]), 3.0);
        assert_eq!(attack_share(&[]), 0.0);
    }

    /// `DerivedFunctionality::Formula_Attack` (0x0079CB30): the terms keep their fractions; only the sum is rounded to a
    /// float (FSTP at 0x0079CC7F), never to an integer.
    #[test]
    fn formula_attack_0x0079cb30_keeps_a_fraction() {
        assert_eq!(attack_share(&[(1, 11.0), (2, 12.5)]), 1.75);
    }

    /// `CCCreatureStats::RegenerateAll` (0x00795BA0) steps every property of the array in one call: health and mana or
    /// stamina both gain their own regeneration's total, each current kept within its total (AddCurrent 0x0079C4A0 through
    /// SetCurrent 0x0079C8D0).
    #[test]
    fn regenerate_all_0x00795ba0_steps_every_depletable_within_its_limits() {
        let rows = update_regeneration_rows();
        let rates = [(HEALTH_REGEN, 4.0), (MANA_REGEN, 30.0)];
        let (mut w, c) = update_regeneration_creature(&rows, 10.0, 90.0, &rates);
        update_regeneration(&mut w, c, 3.5);
        assert_eq!(health(&w, c), 14.0);
        assert_eq!(mana(&w, c), 100.0, "90 + 30 kept within the total of 100");
    }

    /// `CCCreatureStats::RegenerateAll` (0x00795BA0): an attribute's slot +0x34 is no depletable's step, so an attribute is
    /// not moved, even one whose row names regeneration properties.
    #[test]
    fn regenerate_all_0x00795ba0_leaves_a_non_depletable() {
        /// Fixture: an attribute whose row names the health's regeneration properties.
        const ATTRIBUTE: i32 = 40;
        let mut rows = update_regeneration_rows();
        rows.insert(
            ATTRIBUTE,
            Row {
                kind: Kind::Attribute,
                min: -100.0,
                max: 1000.0,
                link: 0,
                regen: HEALTH_REGEN,
                regen_combat: HEALTH_REGEN_COMBAT,
            },
        );
        let rates = [(HEALTH_REGEN, 4.0), (ATTRIBUTE, 20.0)];
        let (mut w, c) = update_regeneration_creature(&rows, 10.0, 50.0, &rates);
        update_regeneration(&mut w, c, 3.5);
        assert_eq!(health(&w, c), 14.0);
        assert_eq!(property(&w, c, ATTRIBUTE, BASE), 20.0);
        assert_eq!(property_total(&w, c, ATTRIBUTE), 20.0);
    }

    /// 0x0071B201 `NotifyPropertyChanged(7, old, 1)` with the health from before the steps: a negative regeneration that
    /// takes it from above 0 to 0 kills the creature (`OnHealthChanged` 0x006BC4B0, its death effect by the flag); an
    /// update with no step changes nothing.
    #[test]
    fn update_regeneration_0x0071b0e0_notifies_the_health_after_its_steps() {
        let rows = update_regeneration_rows();
        let (mut w, c) = update_regeneration_creature(&rows, 4.0, 50.0, &[(HEALTH_REGEN, -5.0)]);
        update_regeneration(&mut w, c, 3.0);
        assert_eq!(death_effects(&w, c), 0);
        update_regeneration(&mut w, c, 0.5);
        assert_eq!(health(&w, c), 0.0);
        assert_eq!(death_effects(&w, c), 1);
    }

    /// FLDZ at 0x0071B143: a creature with no health property tells the health handler an old value of 0, so with its
    /// health still reading 0 nothing changes and no death effect is applied.
    #[test]
    fn update_regeneration_0x0071b0e0_counts_a_missing_health_as_zero() {
        let mut rows = update_regeneration_rows();
        rows.remove(&crate::game::combat::HEALTH);
        let (mut w, c) = update_regeneration_creature(&rows, 10.0, 50.0, &[]);
        update_regeneration(&mut w, c, 3.5);
        assert_eq!(death_effects(&w, c), 0);
    }

    /// `CreaturePropertyDepletable::WriteToSave` (0x0079CA80): a depletable's current is written with no test (`PUSH 0x3fae` at
    /// 0x0079CA92), the default where nothing set it; an attribute's stored nothing to write.
    #[test]
    fn depletable_write_to_save_0x0079ca80_writes_the_current_always() {
        /// Fixture: the property value kinds the test sets and reads (script.ldf's PROPERTY_VALUE_BASE and _CURRENT).
        const BASE: i32 = 2;
        /// Fixture: PROPERTY_VALUE_CURRENT.
        const CURRENT: i32 = 3;
        /// Fixture: the mana's base.
        const MANA: f32 = 30.0;
        let (mut w, area) = world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().properties.insert((MANA_STAMINA, BASE), MANA);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Properties);
        crate::world::properties::load_property_rows(&mut f);
        let o = w.get(c).unwrap();
        assert!(
            !o.properties.contains_key(&(MANA_STAMINA, CURRENT)),
            "nothing set the current"
        );
        assert_eq!(
            crate::world::properties::saved_current(&w, o, MANA_STAMINA),
            Some(crate::world::properties::property_current(&w, c, MANA_STAMINA))
        );
        /// Fixture: an attribute of the table (Type ATTRIBUTE).
        const ATTRIBUTE: i32 = 15;
        assert_eq!(crate::world::properties::saved_current(&w, o, ATTRIBUTE), None);
    }

    /// bitm_base for the weapon condition: base item 1 a bow (Type 6), 2 a staff (5), 3 a one-handed sword (2,
    /// EquippableSlots 3), 4 a two-handed sword (2, EquippableSlots 1), 5 a shield (3), 6 an item of Type 0, 7 one of Type 4.
    struct Hands;

    impl crate::world::game::Data for Hands {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != crate::game::items::BITM_BASE {
                return None;
            }
            match (column, row) {
                ("Type", 1) => Some(6),
                ("Type", 2) => Some(5),
                ("Type", 3 | 4) => Some(2),
                ("Type", 5) => Some(3),
                ("Type", 6) => Some(0),
                ("Type", 7) => Some(4),
                ("EquippableSlots", 3) => Some(3),
                ("EquippableSlots", 4) => Some(1),
                ("EquippableSlots", 5) => Some(2),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// An item of base item `base`.
    fn hand_item(w: &mut World, base: i32) -> u32 {
        let i = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
        w.get_mut(i).unwrap().item = Some(crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
            base_item: base,
            stack: 1,
            ..Default::default()
        }));
        i
    }

    /// The weapon condition of a creature holding base items `main` and `off` (0 an empty hand) in its active set.
    fn condition_of(main: i32, off: i32) -> i32 {
        let mut w = World::default();
        let c = creature(&mut w);
        for (slot, base) in [
            (crate::game::items::SLOT_MAIN, main),
            (crate::game::items::SLOT_OFFHAND, off),
        ] {
            if base != 0 {
                let i = hand_item(&mut w, base);
                w.get_mut(c).unwrap().equipped.insert(slot, i);
            }
        }
        let mut f = Functions::new(&mut w);
        f.data = Some(&Hands);
        f.weapon_condition(c)
    }

    /// `GetWeaponStyleCondition` (0x0071A0C0): a main hand of Type 6 or 5 is 16 whatever the off hand holds
    /// (0x0071A133-0x0071A13B).
    #[test]
    fn get_weapon_style_condition_0x0071a0c0_of_a_ranged_weapon_or_staff_is_16() {
        for main in [1, 2] {
            for off in [0, 3, 5, 7] {
                assert_eq!(condition_of(main, off), 16, "main {main}, off {off}");
            }
        }
    }

    /// `GetWeaponStyleCondition` (0x0071A0C0): a melee main hand alone is 4 two-handed (`IsTwoHanded` 0x00A664C0), else 1
    /// (0x0071A142-0x0071A15C).
    #[test]
    fn get_weapon_style_condition_0x0071a0c0_of_a_melee_weapon_alone_is_4_two_handed_else_1() {
        assert_eq!(condition_of(4, 0), 4);
        assert_eq!(condition_of(3, 0), 1);
    }

    /// `GetWeaponStyleCondition` (0x0071A0C0): both types start at 0 (0x0071A0C8, 0x0071A0CA), so an off-hand item of Type 0
    /// is no off hand.
    #[test]
    fn get_weapon_style_condition_0x0071a0c0_counts_an_off_hand_of_type_0_as_empty() {
        assert_eq!(condition_of(4, 6), 4);
        assert_eq!(condition_of(3, 6), 1);
    }

    /// `GetWeaponStyleCondition` (0x0071A0C0): a melee main hand with a shield is 2 (0x0071A163), with a melee off hand 8
    /// (0x0071A173), two-handed or not.
    #[test]
    fn get_weapon_style_condition_0x0071a0c0_of_a_shield_is_2_and_of_dual_weapons_8() {
        assert_eq!(condition_of(3, 5), 2);
        assert_eq!(condition_of(4, 5), 2);
        assert_eq!(condition_of(3, 3), 8);
        assert_eq!(condition_of(4, 4), 8);
    }

    /// `GetWeaponStyleCondition` (0x0071A0C0): everything else is 0xFF (0x0071A186): an empty main hand, a main hand of
    /// another Type, a melee main hand with an off hand of another Type.
    #[test]
    fn get_weapon_style_condition_0x0071a0c0_of_anything_else_is_0xff() {
        for (main, off) in [(0, 0), (0, 3), (0, 5), (5, 0), (7, 3), (6, 3), (3, 1), (3, 2), (3, 7)] {
            assert_eq!(condition_of(main, off), NO_CONDITION, "main {main}, off {off}");
        }
    }

    /// `GetWeaponStyleCondition` (0x0071A0C0) reads the hands through `GetHandItems` (0x006A2B40): the active set's slots 0
    /// and 1. A bow in the inactive set does not count.
    #[test]
    fn get_weapon_style_condition_0x0071a0c0_reads_the_active_sets_hands() {
        let mut w = World::default();
        let c = creature(&mut w);
        let sword = hand_item(&mut w, 3);
        let bow = hand_item(&mut w, 1);
        let o = w.get_mut(c).unwrap();
        o.equipped.insert(crate::game::items::SLOT_MAIN, sword);
        o.weapon_sets.insert((1, crate::game::items::SLOT_MAIN), bow);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Hands);
        assert_eq!(f.weapon_condition(c), 1);
    }

    /// A creature for `update_can_level_up`'s tests, outside the party, with the three points' bases as given.
    fn with_points(w: &mut World, [attribute, skill, talent]: [f32; 3]) -> u32 {
        use crate::gui::levelup::{ATTRIBUTE_POINTS, SKILL_POINTS, TALENT_POINTS};
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        let props = &mut w.get_mut(c).unwrap().properties;
        props.insert((ATTRIBUTE_POINTS, BASE), attribute);
        props.insert((SKILL_POINTS, BASE), skill);
        props.insert((TALENT_POINTS, BASE), talent);
        c
    }

    /// `CCCreature::UpdateCanLevelUp` (0x006ACA10): the flag is whether the totals of the attribute, skill and talent points
    /// (34, 35, 36, through slot +0xC) add to more than 0: any one kind is enough, a sum of 0 (`TEST AH,0x41` at 0x006ACB2B)
    /// or below leaves it off, points that cancel out included.
    #[test]
    fn update_can_level_up_0x006aca10_is_whether_the_points_add_to_more_than_zero() {
        let mut w = World::default();
        for (points, on) in [
            ([1.0, 0.0, 0.0], true),
            ([0.0, 1.0, 0.0], true),
            ([0.0, 0.0, 1.0], true),
            ([0.0, 0.0, 0.0], false),
            ([2.0, -2.0, 0.0], false),
            ([-1.0, 0.0, 0.0], false),
            ([3.0, -1.0, -1.0], true),
        ] {
            let c = with_points(&mut w, points);
            update_can_level_up(&mut w, c);
            assert_eq!(w.interface.can_level_up.contains(&c), on, "{points:?}");
        }
    }

    /// 0x006ACA68, 0x006ACAB4, 0x006ACB0C: a points property the creature does not have counts 0 (FLDZ), so the others alone
    /// decide, and a creature with none of them cannot level up.
    #[test]
    fn update_can_level_up_0x006aca10_a_missing_property_counts_zero() {
        use crate::gui::levelup::SKILL_POINTS;
        let mut w = World::default();
        let none = w.add(ObjectType::Creature, "n", "", w.module(), Vec3::ZERO);
        update_can_level_up(&mut w, none);
        assert!(!w.interface.can_level_up.contains(&none));
        let skill = w.add(ObjectType::Creature, "s", "", w.module(), Vec3::ZERO);
        w.get_mut(skill).unwrap().properties.insert((SKILL_POINTS, BASE), 1.0);
        update_can_level_up(&mut w, skill);
        assert!(w.interface.can_level_up.contains(&skill));
    }

    /// 0x006ACB4C..0x006ACBB5: a change sends `Notifications::SetLevelUp` the new flag for a party member (IsInParty
    /// 0x00631830), 0 for anyone else, and the flag is stored for both, on and off.
    #[test]
    fn update_can_level_up_0x006aca10_a_change_tells_the_alerts_and_stores_the_flag() {
        use crate::gui::levelup::ATTRIBUTE_POINTS;
        let mut w = World::default();
        let member = with_points(&mut w, [1.0, 0.0, 0.0]);
        crate::game::party::membership::set_follower_state(&mut w, member, crate::game::party::membership::ACTIVE);
        assert!(
            crate::game::party::membership::in_party(&w, member),
            "fixture: a member"
        );
        let outsider = with_points(&mut w, [1.0, 0.0, 0.0]);
        w.interface.level_up_notices.clear();
        update_can_level_up(&mut w, member);
        update_can_level_up(&mut w, outsider);
        assert_eq!(w.interface.level_up_notices, [(member, true), (outsider, false)]);
        assert!(w.interface.can_level_up.contains(&member));
        assert!(
            w.interface.can_level_up.contains(&outsider),
            "stored though not in the party"
        );
        w.interface.level_up_notices.clear();
        w.get_mut(member)
            .unwrap()
            .properties
            .insert((ATTRIBUTE_POINTS, BASE), 0.0);
        update_can_level_up(&mut w, member);
        assert_eq!(w.interface.level_up_notices, [(member, false)]);
        assert!(!w.interface.can_level_up.contains(&member));
    }

    /// `JZ` at 0x006ACB4A: a flag already right sends nothing and stores nothing, so a second call is silent.
    #[test]
    fn update_can_level_up_0x006aca10_no_change_sends_nothing() {
        let mut w = World::default();
        let up = with_points(&mut w, [1.0, 0.0, 0.0]);
        let not = with_points(&mut w, [0.0, 0.0, 0.0]);
        update_can_level_up(&mut w, up);
        w.interface.level_up_notices.clear();
        update_can_level_up(&mut w, up);
        update_can_level_up(&mut w, not);
        assert!(w.interface.level_up_notices.is_empty());
        assert!(w.interface.can_level_up.contains(&up));
        assert!(!w.interface.can_level_up.contains(&not));
    }

    /// `GetWeaponStyleCondition` (0x0071A0C0): with no creature behind the stats (JZ at 0x0071A0D3) it is 0xFF, the
    /// creature's hands unread: a placeable or no object.
    #[test]
    fn get_weapon_style_condition_0x0071a0c0_without_a_creature_is_0xff() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        let bow = hand_item(&mut w, 1);
        w.get_mut(p)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_MAIN, bow);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Hands);
        assert_eq!(f.weapon_condition(p), NO_CONDITION);
        assert_eq!(
            f.weapon_condition(crate::scripting::value::OBJECT_INVALID),
            NO_CONDITION
        );
    }
}

#[cfg(test)]
// The passive abilities' properties: `CCCreatureStats::ApplyPassive` (0x0071B600).
mod passives_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::names::ADD_ABILITY;
    use crate::test_support::{creature, world};
    use crate::{
        scripting::{
            commands::Functions,
            machine::{Machine, Op, Script},
            value::Value,
        },
        world::game::Data,
    };
    use std::sync::Arc;

    /// Passive 30 of the shipped table (Prop1 11, Prop2 0, Prop3 45), given by an ability that has it as its Passive_ID.
    struct Passive;

    impl Data for Passive {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (1, "Passive_ID", 90_300) => Some(30),
                (1, "AbilityType", _) => Some(1),
                (117, "Prop1", 30) => Some(11),
                (117, "Prop2", 30) => Some(0),
                (117, "Prop3", 30) => Some(45),
                _ => None,
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, column, row) {
                (117, "Modifier1", 30) => Some(10.0),
                (117, "Modifier3", 30) => Some(7.0),
                _ => None,
            }
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// The Prop/Modifier loop leaves at the first Prop that is 0 (0x0071B7DA), so a passive with Prop1 set, Prop2 empty and Prop3 set
    /// gives its first property alone.
    #[test]
    fn apply_passive_0x0071b600_gives_nothing_past_an_empty_prop() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        // AddAbility (script command 253) on the creature.
        let ops = vec![
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(90_300)),
            Op::Const(Value::Object(c)),
            Op::Action {
                command: ADD_ABILITY,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        let mut f = Functions::new(&mut w);
        f.data = Some(&Passive);
        machine.run(&script, &mut f).unwrap();
        let modifier = |p| crate::world::properties::property(&w, c, p, 4);
        assert_eq!(modifier(11), 10.0);
        assert_eq!(modifier(45), 0.0);
    }
}
