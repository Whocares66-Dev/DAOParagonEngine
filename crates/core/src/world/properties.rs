//! A creature's properties: every number it has (its attributes, health and mana or stamina, its resistances, its
//! level and class, its heroic statistics), and the party-wide numbers the party shares.
//!
//! What the area holds, as the exe holds it (`CCCreatureStats` +0x190, `CreatureProperties`):
//! - [`property`]: one property, a record of its kind (derived, simple, attribute, depletable) with its limits, its
//!   values and the copies a save's modified test compares them with.
//! - [`set`]: a creature's own and heroic properties, one vector each indexed by id, with the routing of an id to its list.
//! - [`formulas`]: the engine link's share of a total, worked out from the attributes on every read.
//! - [`definitions`]: the prototypes, one per row of the definitions tables, read once.
//! - [`save`]: the three lists of a creature's save record and their load.
//! - [`regeneration`]: health and mana or stamina coming back in each creature's world update.
//!
//! What happens on a read, in order: the id is routed (below 1000 the own list, 1000 to 1999 the heroic one, 2000 and
//! up the party-wide set the world holds); the property answers the value asked for ([`PropertyValue`]): its total as
//! base, modifier and the engine's share held between its limits, its base or modifier as stored, a depletable's current
//! (any other kind's is -1); an id with no property answers 0. A write goes the same way and does nothing for an id with
//! no property; a depletable's current is then put back between its minimum and its total. Who is told of a write to
//! health or mana is the creature's (`crate::world::creature::life`).
//!
//! The interface's attribute mirror (`CCreatureAttribute`, refreshed by `CCCreatureStats::RefreshCreatureAttributes`
//! 0x0071E300 when the set's dirty byte is set) is read fresh from the properties ([`refresh_creature_attribute`]), so
//! the set keeps no dirty byte.

pub mod definitions;
pub mod formulas;
pub mod property;
pub mod regeneration;
pub mod save;
pub mod set;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::properties::definitions::Definitions;
use crate::world::properties::property::{Kind, Property};
use crate::world::properties::set::List;
use crate::world::state::object::ObjectType;

/// Which value of a property is asked or written: script.ldf's `PROPERTY_VALUE_*`, 1 to 4, which the scripts pass and
/// [`PropertyValue::from_script`] reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropertyValue {
    /// Base, modifier and the engine's share, held between the limits (1).
    Total,
    /// As stored (2).
    Base,
    /// A depletable's current; -1 for any other kind (3).
    Current,
    /// As stored; 0 for a simple or derived property (4).
    Modifier,
}

impl PropertyValue {
    /// The value a script's number names; none outside 1 to 4.
    pub fn from_script(number: i32) -> Option<Self> {
        match number {
            1 => Some(PropertyValue::Total),
            2 => Some(PropertyValue::Base),
            3 => Some(PropertyValue::Current),
            4 => Some(PropertyValue::Modifier),
            _ => None,
        }
    }

    /// The number a script names it by.
    pub fn number(self) -> i32 {
        match self {
            PropertyValue::Total => 1,
            PropertyValue::Base => 2,
            PropertyValue::Current => 3,
            PropertyValue::Modifier => 4,
        }
    }
}

pub(crate) const TOTAL: PropertyValue = PropertyValue::Total;
pub(crate) const BASE: PropertyValue = PropertyValue::Base;
pub(crate) const CURRENT: PropertyValue = PropertyValue::Current;
pub(crate) const MODIFIER: PropertyValue = PropertyValue::Modifier;

/// properties.gda's table number, for the crate's test fixtures that answer its columns.
#[cfg(test)]
pub(crate) const PROPERTIES_TABLE: i32 = definitions::TABLE;

impl World {
    /// A property of an object as `GetCreatureProperty` answers it; 0 for no object. A party-wide id reads the one
    /// party-wide set whichever object asks (`CMP EDI, 0x7D0` at 0x0064360C).
    pub fn property(&self, object: u32, id: i32, value: PropertyValue) -> f32 {
        let Some(o) = self.get(object) else { return 0.0 };
        match List::of(id) {
            Some((List::Party, index)) => self.party_value(index, value),
            _ => o.properties.value(id, value),
        }
    }

    /// A party-wide property's value: a simple property's, with no engine share (the set has no owner, so `Evaluate`
    /// answers 0, 0x0079C5B9); 0 for an id past the set.
    fn party_value(&self, index: usize, value: PropertyValue) -> f32 {
        let Some(Some(p)) = self.party_properties.get(index) else {
            return 0.0;
        };
        match value {
            PropertyValue::Total => p.total(0.0),
            PropertyValue::Base => p.base(),
            PropertyValue::Current => p.current(),
            PropertyValue::Modifier => p.modifier(),
        }
    }

    /// A write as the routing setters make it, telling no one: a party-wide id writes the one set, any other the
    /// object's own. Nothing for no object.
    pub(crate) fn set_property_value(&mut self, object: u32, id: i32, value: PropertyValue, to: f32) {
        match List::of(id) {
            Some((List::Party, index)) => {
                if self.get(object).is_some() {
                    self.set_party_value(index, value, to);
                }
            }
            _ => {
                if let Some(o) = self.get_mut(object) {
                    o.properties.set(id, value, to);
                }
            }
        }
    }

    /// A write to the party-wide set: a total or a base sets the base (`CreatureProperties::SetBase` 0x0066C870); its
    /// simple properties keep no modifier or current.
    fn set_party_value(&mut self, index: usize, value: PropertyValue, to: f32) {
        if let Some(Some(p)) = self.party_properties.get_mut(index)
            && matches!(value, PropertyValue::Total | PropertyValue::Base)
        {
            p.set_base(to, 0.0);
        }
    }

    /// The kind of a property as `GetCreaturePropertyType` answers it; none for an id with no property, or before the
    /// tables are read.
    pub(crate) fn property_kind(&self, object: u32, id: i32) -> Option<Kind> {
        if !self.property_definitions.tables_read() {
            return None;
        }
        let o = self.get(object)?;
        match List::of(id)? {
            (List::Party, index) => self.party_properties.get(index)?.as_ref().map(Property::kind),
            _ => o.properties.kind(id),
        }
    }

    /// Definitions put in place: every object made from now on, and every object not yet written, reads them; the
    /// party-wide set is empty until the hero is set up.
    pub(crate) fn install_property_definitions(&mut self, definitions: Arc<Definitions>) {
        for o in self.objects.values_mut() {
            o.properties.use_definitions(definitions.clone());
        }
        self.property_definitions = definitions;
        self.party_properties = Vec::new();
        self.party_rows_loaded = false;
    }

    /// For tests: the definitions of the rows given, the party-wide set made from the rows of ids 2000 and up.
    #[cfg(test)]
    pub(crate) fn set_property_rows(&mut self, rows: definitions::Rows) {
        self.install_property_definitions(Arc::new(Definitions::from_rows(&rows)));
        self.party_properties = definitions::party_list(&rows);
        self.party_rows_loaded = true;
        self.property_tables_read = true;
    }

    /// A field of an object's property stored as given, nothing clamped, as a save's read stores it; a total is not
    /// stored. For a host's debugging and the tests.
    pub fn store_property(&mut self, object: u32, id: i32, value: PropertyValue, to: f32) {
        match List::of(id) {
            Some((List::Party, index)) => {
                if let Some(Some(p)) = self.party_properties.get_mut(index) {
                    p.store(value, to);
                }
            }
            _ => {
                if let Some(o) = self.get_mut(object) {
                    o.properties.store(id, value, to);
                }
            }
        }
    }

    /// `GetHealth`'s answer for an object ([`health_of`]).
    pub fn health_of(&self, object: u32) -> i32 {
        health_of(self, object)
    }

    /// `IsDead` (0x0065A3A0 -> 0x00695300): the slot +0x120's health at or below 0, for an object that exists, else FALSE.
    /// There is no dead flag; so a placeable with no health, an item or a trigger answers dead too (-1), as the exe's does.
    /// Code that means a creature dead asks `creature_dead`.
    pub fn is_dead(&self, object: u32) -> bool {
        self.get(object).is_some() && health_of(self, object) <= 0
    }

    /// For tests: the creature's health 0 (dead), or, with `false`, 5 (alive).
    #[cfg(test)]
    pub(crate) fn set_dead_for_test(&mut self, object: u32, dead: bool) {
        let health = if dead { 0.0 } else { 5.0 };
        self.store_property(object, crate::game::combat::HEALTH, CURRENT, health);
    }

    /// A creature that is dead (`is_dead`); false for any other object.
    pub fn creature_dead(&self, object: u32) -> bool {
        self.get(object).is_some_and(|o| o.kind == ObjectType::Creature) && health_of(self, object) <= 0
    }
}

/// What the object's slot +0x120 answers, the int under both GetHealth (`ScriptCommand` 233, 0x0065A1E0) and IsDead (237,
/// 0x0065A3A0 into `CCObject::ForScript_IsDead` 0x00695300). A creature's health current, truncated to an int (0.4 is
/// 0); a placeable's health (+0x66C, `CCPlaceable::GetHealth` 0x00750F50, its maximum `GetMaxHealth` 0x00750F60; 0 where none was set: `InitFields` 0x0074EA90
/// stores 0, and `ReadFields` 0x00750370 reads "Health" as a short defaulting to the current value); a waypoint's slot
/// answers 1; every other object, and no object, -1.
pub fn health_of(world: &World, object: u32) -> i32 {
    let Some(o) = world.get(object) else { return -1 };
    match o.kind {
        ObjectType::Creature => o.properties.current(crate::game::combat::HEALTH) as i32,
        ObjectType::Placeable => o.state.get("health").copied().unwrap_or(0),
        ObjectType::Waypoint => 1,
        _ => -1,
    }
}

/// A creature's current value of a property (GetCurrent 0x006437A0), for the host's bars.
pub fn property_current(world: &World, object: u32, id: i32) -> f32 {
    world.property(object, id, CURRENT)
}

/// A creature's total of a property (GetTotal 0x006435C0), worked out on every read.
pub fn property_total(world: &World, object: u32, id: i32) -> f32 {
    world.property(object, id, TOTAL)
}

/// A creature's base of a property (GetBase 0x006436B0).
pub fn property_base(world: &World, object: u32, id: i32) -> f32 {
    world.property(object, id, BASE)
}

/// The attribute, skill and talent points a level-up spends (properties 34, 35, 36).
const LEVEL_UP_POINTS: [i32; 3] = [34, 35, 36];

/// `CCCreature::UpdateCanLevelUp` (0x006ACA10): the creature's level-up flag (+0xB84) is whether its attribute, skill and
/// talent points (a property it lacks counts 0) add to more than 0. Read by `GetCanLevelUp` (633) and the party bar's
/// `PortraitLevelUp` token. When the flag changes the engine calls `Notifications::SetLevelUp` (queued as
/// `level_up_notices`, for the alerts' mark). Run by `SetCanLevelUp` (760, its flag argument unused) and by the save's
/// restore after the stats (0x006BE980).
pub fn update_can_level_up(world: &mut World, creature: u32) {
    if world.get(creature).is_none_or(|o| o.kind != ObjectType::Creature) {
        return;
    }
    let points: f32 = LEVEL_UP_POINTS
        .iter()
        .map(|p| property_total(world, creature, *p))
        .sum();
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

/// The definitions read when the engine starts (`CreatureProperties::LoadDefinitions` 0x007964F0), so a host's reading of
/// a creature's properties sees the kinds, the limits and the engine links from the first frame.
pub fn load_property_rows(f: &mut Functions<'_>) {
    f.read_property_tables();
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
/// element, by the property's kind (`ForScript_GetCreaturePropertyType`, 0x0071E404). A depletable gives Current
/// (0x0071E449), Total (0x0071E49A) and Modifier (0x0071E4EE); an attribute Base (0x0071E534), Total and Modifier; any
/// other, and a property with no row, its Total alone (0x0071E581). The party's mirrors of the heroic (1000 on,
/// 0x0071E6B9) and the party-wide properties (2000 on, 0x0071E891) take Base and Total alone. The exe copies only while
/// the dirty byte is set, which every write sets; read here at once, the mirror is never behind.
pub fn refresh_creature_attribute(world: &World, creature: u32, id: i32) -> CreatureAttribute {
    let value = |value| world.property(creature, id, value);
    let total = value(TOTAL);
    if id >= set::HEROIC_FIRST {
        return CreatureAttribute {
            base: value(BASE),
            total,
            ..Default::default()
        };
    }
    match world.property_kind(creature, id) {
        Some(Kind::Depletable) => CreatureAttribute {
            current: value(CURRENT),
            total,
            modifier: value(MODIFIER),
            ..Default::default()
        },
        Some(Kind::Attribute) => CreatureAttribute {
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

/// The ids of the own properties every creature has, as read from the tables (none before): a creature's mirror in the
/// interface holds each.
pub fn property_ids(world: &World) -> Vec<i32> {
    if !world.property_definitions.tables_read() {
        return Vec::new();
    }
    world.property_definitions.own_ids().collect()
}

/// What a creature's animation set is asked, for the host that has its figure to do in order: an
/// `ApplyAnimationTree(kind, name, 0)` (0x006B5B30; kind 0 apply, 2 remove) its abilities asked for, or the trees' move of an
/// `UpdateWeaponTrees` (0x006A56B0: at a draw `equip`, at a sheathe not).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeOrder {
    Apply { kind: i32, name: String },
    WeaponTrees { equip: bool },
}

impl Functions<'_> {
    /// The definitions tables read once, where the functions have them: properties.gda's and HeroicStats' rows into the
    /// prototypes; and, once the hero is set up, HeroicPartyStats' rows into the party-wide set (the second half of
    /// `LoadHeroicDefinitions` 0x007966D0 runs for the hero alone: `isHero != 1` returns before it, the `JNZ` at
    /// 0x00796811). Tables that give no rows leave the definitions of a world with no tables.
    pub(crate) fn read_property_tables(&mut self) {
        let Some(data) = self.game.tables else { return };
        if !self.game.world.property_tables_read {
            self.game.world.property_tables_read = true;
            let rows = definitions::read_creature_rows(data);
            if !rows.is_empty() {
                self.game
                    .world
                    .install_property_definitions(Arc::new(Definitions::from_rows(&rows)));
            }
        }
        let hero_set_up = self.game.world.is_hero(self.game.world.hero());
        if self.game.world.property_definitions.tables_read() && !self.game.world.party_rows_loaded && hero_set_up {
            self.game.world.party_properties = definitions::party_list(&definitions::read_party_rows(data));
            self.game.world.party_rows_loaded = true;
        }
    }
}

/// The cooldowns' tick in each creature's client update (`CCCreature::AIUpdate` 0x006BD4D0 calling `TickCooldowns`
/// 0x0071CA70 at 0x006BD6A2): every creature's timers run down by the seconds its update is given this frame
/// ([`crate::game::abilities::cooldowns::Cooldowns::tick`]). A creature whose update does not run (off the client list,
/// throttled, the world held or paused: [`World::client_secs`]) is not ticked, nor one whose combatant type is not 0
/// (0x006BD600); a throttled creature's gathered seconds come with its next update.
pub fn tick_cooldowns(world: &mut World, seconds: f32) {
    for id in world.ids() {
        let Some(o) = world.get(id) else { continue };
        if o.abilities.cooldowns().entries().is_empty() || o.state.get("combatant").copied().unwrap_or(0) != 0 {
            continue;
        }
        let Some(dt) = world.client_secs(id, seconds) else {
            continue;
        };
        if let Some(o) = world.get_mut(id) {
            o.abilities.cooldowns_mut().tick(dt);
        }
    }
}
