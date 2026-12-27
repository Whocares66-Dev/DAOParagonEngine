//! A creature's properties: every number it has (its attributes, health and mana or stamina, its resistances, its
//! level and class, its heroic statistics), and the party-wide numbers the party shares.
//!
//! What the area holds, as the exe holds it (`CCCreatureStats` +0x190, `CreatureProperties`):
//! - [`property`]: one property, a record of its kind (derived, simple, attribute, depletable) with its limits, its
//!   values and the copies a save's modified test compares them with.
//! - [`set`]: a creature's own and heroic properties, one vector each indexed by id, with the routing of an id to its
//!   list.
//! - [`formulas`]: the engine link's share of a total, worked out from the attributes on every read.
//! - [`definitions`]: the prototypes, one per row of the definitions tables, read once.
//! - [`save`]: the three lists of a creature's save record and their load.
//! - [`regeneration`]: health and mana or stamina coming back in each creature's world update.
//!
//! What happens on a read, in order: the id is routed (below 1000 the own list, 1000 to 1999 the heroic one, 2000 and
//! up the party-wide set the world holds); the property answers the value asked for ([`PropertyValue`]): its total as
//! base, modifier and the engine's share held between its limits, its base or modifier as stored, a depletable's
//! current (any other kind's is -1); an id with no property answers 0. A write goes the same way and does nothing for
//! an id with no property; a depletable's current is then put back between its minimum and its total. Who is told of a
//! write to health or mana is the creature's (`crate::world::creature::life`).
//!
//! The interface's attribute mirror (`CCreatureAttribute`, refreshed by `CCCreatureStats::RefreshCreatureAttributes`
//! 0x0071E300 when the set's dirty byte is set) is read fresh from the properties ([`refresh_creature_attribute`]), so
//! the set keeps no dirty byte.

use crate::world::game::Data;

pub mod definitions;
pub mod formulas;
pub mod property;
pub mod regeneration;
pub mod save;
pub mod set;

use std::sync::Arc;

use crate::game::abilities::held::Abilities;
use crate::game::combat::CreatureData;
use crate::game::party::membership;
use crate::tables::cla_data;
use crate::world::World;
use crate::world::objects::placeable::Placeable;
use crate::world::properties::definitions::Definitions;
use crate::world::properties::property::{Kind, Property};
use crate::world::properties::set::CreatureProperties;
use crate::world::properties::set::List;
use crate::world::resources::{PartyProperties, PropertyDefinitions};
use crate::world::state::object::model_state::ModelState;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::object_table::ObjectId;
use bevy_ecs::change_detection::Mut;
use bevy_ecs::entity::Entity;
use bevy_ecs::query::{QueryState, With};
use bevy_ecs::world::FromWorld;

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
            1 => Some(Self::Total),
            2 => Some(Self::Base),
            3 => Some(Self::Current),
            4 => Some(Self::Modifier),
            _ => None,
        }
    }

    /// The number a script names it by.
    pub fn number(self) -> i32 {
        match self {
            Self::Total => 1,
            Self::Base => 2,
            Self::Current => 3,
            Self::Modifier => 4,
        }
    }
}

pub(crate) const TOTAL: PropertyValue = PropertyValue::Total;
pub(crate) const BASE: PropertyValue = PropertyValue::Base;
pub(crate) const CURRENT: PropertyValue = PropertyValue::Current;
pub(crate) const MODIFIER: PropertyValue = PropertyValue::Modifier;

/// properties.gda's table number, for the crate's test fixtures that answer its columns.
#[cfg(test)]
pub(crate) use crate::tables::TABLE_PROPERTIES as PROPERTIES_TABLE;

impl World {
    /// A property of an object as `GetCreatureProperty` answers it (its total `GetTotal` 0x006435C0, worked out on
    /// every read; its base `GetBase` 0x006436B0; its current `GetCurrent` 0x006437A0); 0 for no object. A party-wide
    /// id reads the one party-wide set whichever object asks (`CMP EDI, 0x7D0` at 0x0064360C).
    pub fn property(&self, object: u32, id: i32, value: PropertyValue) -> f32 {
        let Some(o) = self.properties(object) else { return 0.0 };
        self.property_value(o, id, value)
    }

    fn property_value(&self, properties: &CreatureProperties, id: i32, value: PropertyValue) -> f32 {
        match List::of(id) {
            Some((List::Party, index)) => self.party_properties().value_at(index, value),
            _ => properties.value(id, value),
        }
    }

    /// A write as the routing setters make it, telling no one: a party-wide id writes the one set, any other the
    /// object's own. Nothing for no object.
    pub(crate) fn set_property_value(&mut self, object: u32, id: i32, value: PropertyValue, to: f32) {
        match List::of(id) {
            Some((List::Party, index)) => {
                if self.get(object).is_some() {
                    self.party_properties_mut().set_at(index, value, to);
                }
            }
            _ => {
                if let Some(o) = self.properties_mut(object) {
                    o.set(id, value, to);
                }
            }
        }
    }

    /// An addition as `AddCurrent` (0x0071A710) and `AddModifier` (0x0071A800) make it, telling no one: a party-wide id
    /// updates the one set, any other the object's own. Nothing for no object.
    pub(crate) fn add_property_value(&mut self, object: u32, id: i32, value: PropertyValue, delta: f32) {
        match List::of(id) {
            Some((List::Party, index)) => {
                if self.get(object).is_some() {
                    self.party_properties_mut().add_at(index, value, delta);
                }
            }
            _ => {
                if let Some(o) = self.properties_mut(object) {
                    o.add(id, value, delta);
                }
            }
        }
    }

    /// The kind of a property as `GetCreaturePropertyType` answers it; none for an id with no property, or before the
    /// tables are read.
    pub(crate) fn property_kind(&self, object: u32, id: i32) -> Option<Kind> {
        if !self.property_definitions().definitions.tables_read() {
            return None;
        }
        let o = self.properties(object)?;
        match List::of(id)? {
            (List::Party, index) => self
                .party_properties()
                .properties
                .get(index)?
                .as_ref()
                .map(Property::kind),
            _ => o.kind(id),
        }
    }

    /// Definitions put in place: every object made from now on, and every object not yet written, reads them; the
    /// party-wide set is empty until the hero is set up.
    pub(crate) fn install_property_definitions(&mut self, definitions: Arc<Definitions>) {
        let ecs = self.ecs_mut();
        let mut query = ecs.query::<&mut CreatureProperties>();
        // Definitions are installed independently on each set; no events or RNG depend on order.
        for mut properties in query.iter_mut(ecs) {
            properties.use_definitions(Arc::clone(&definitions));
        }
        self.property_definitions_mut().definitions = definitions;
        self.party_properties_mut().properties = Vec::new();
        self.party_properties_mut().rows_loaded = false;
    }

    /// For tests: the definitions of the rows given, the party-wide set made from the rows of ids 2000 and up.
    #[cfg(test)]
    pub(crate) fn set_property_rows(&mut self, rows: definitions::Rows) {
        self.install_property_definitions(Arc::new(Definitions::from_rows(&rows)));
        self.party_properties_mut().properties = definitions::party_list(&rows);
        self.party_properties_mut().rows_loaded = true;
        self.property_definitions_mut().tables_read = true;
    }

    /// A field of an object's property stored as given, nothing clamped, as a save's read stores it; a total is not
    /// stored. For a host's debugging and the tests.
    pub fn store_property(&mut self, object: u32, id: i32, value: PropertyValue, to: f32) {
        match List::of(id) {
            Some((List::Party, index)) => {
                if let Some(Some(p)) = self.party_properties_mut().properties.get_mut(index) {
                    p.store(value, to);
                }
            }
            _ => {
                if let Some(o) = self.properties_mut(object) {
                    o.store(id, value, to);
                }
            }
        }
    }

    /// What the object's slot +0x120 answers, the int under both GetHealth (`ScriptCommand` 233, 0x0065A1E0) and IsDead
    /// (237, 0x0065A3A0 into `CCObject::ForScript_IsDead` 0x00695300). A creature's health current, truncated to an int
    /// (0.4 is 0); a placeable's health (+0x66C, `CCPlaceable::GetHealth` 0x00750F50, its maximum `GetMaxHealth`
    /// 0x00750F60; 0 where none was set: `InitFields` 0x0074EA90 stores 0, and `ReadFields` 0x00750370 reads "Health"
    /// as a short defaulting to the current value); a waypoint's slot answers 1; every other object, and no object, -1.
    pub fn health_of(&self, object: u32) -> i32 {
        self.entity_of(object)
            .and_then(|entity| self.object_health(entity))
            .unwrap_or(-1)
    }

    fn object_health(&self, entity: Entity) -> Option<i32> {
        let ecs = self.ecs();
        Some(match ecs.get::<Object>(entity)?.kind {
            ObjectType::Creature => health_from_properties(ecs.get::<CreatureProperties>(entity)),
            ObjectType::Placeable => ecs.get::<Placeable>(entity).map_or(0, |h| h.durability.health),
            ObjectType::Waypoint => 1,
            _ => -1,
        })
    }

    /// `IsDead` (0x0065A3A0 -> 0x00695300): the slot +0x120's health at or below 0, for an object that exists, else
    /// FALSE. There is no dead flag; so a placeable with no health, an item or a trigger answers dead too (-1), as the
    /// exe's does. Code that means a creature dead asks `creature_dead`.
    pub fn is_dead(&self, object: u32) -> bool {
        self.entity_of(object)
            .and_then(|entity| self.object_health(entity))
            .is_some_and(|health| health <= 0)
    }

    /// For tests: the creature's health 0 (dead), or, with `false`, 5 (alive).
    #[cfg(test)]
    pub(crate) fn set_dead_for_test(&mut self, object: u32, dead: bool) {
        let health = if dead { 0.0 } else { 5.0 };
        self.store_property(object, crate::game::combat::HEALTH, CURRENT, health);
    }

    /// A creature that is dead (`is_dead`); false for any other object.
    pub fn creature_dead(&self, object: u32) -> bool {
        let Some(entity) = self.entity_of(object) else {
            return false;
        };
        let ecs = self.ecs();
        ecs.get::<Object>(entity)
            .is_some_and(|o| is_dead_creature(o, ecs.get::<CreatureProperties>(entity)))
    }
}

/// Whether an object is a dead creature (`ObjectType::Creature` with health <= 0), matching `World::creature_dead`.
pub fn is_dead_creature(object: &Object, properties: Option<&CreatureProperties>) -> bool {
    object.kind == ObjectType::Creature && health_from_properties(properties) <= 0
}

/// The creature's health slot, truncated to the integer read by IsDead.
pub fn health_from_properties(properties: Option<&CreatureProperties>) -> i32 {
    properties.map_or(-1, |p| p.current(crate::game::combat::HEALTH) as i32)
}

/// The attribute, skill and talent points a level-up spends (properties 34, 35, 36).
const LEVEL_UP_POINTS: [i32; 3] = [34, 35, 36];

/// The sum of a creature's attribute, skill and talent points' totals (a property it lacks counts 0).
fn level_up_points_of(properties: &CreatureProperties) -> f32 {
    LEVEL_UP_POINTS.iter().map(|&id| properties.total(id)).sum()
}

/// `CCCreature::UpdateCanLevelUp` (0x006ACA10): the creature's level-up flag (+0xB84) is whether its attribute, skill
/// and talent points (a property it lacks counts 0) add to more than 0. Read by `GetCanLevelUp` (633) and the party
/// bar's `PortraitLevelUp` token. When the flag changes the engine calls `Notifications::SetLevelUp` (a
/// [`crate::gui::LevelUpNotice`] told, for the alerts' mark). Run by `SetCanLevelUp` (760, its flag argument unused)
/// and by the save's restore after the stats (0x006BE980).
pub fn update_can_level_up(world: &mut World, creature: u32) {
    let Some(entity) = world.entity_of(creature) else {
        return;
    };
    let ecs = world.ecs();
    if ecs.get::<Object>(entity).is_none_or(|o| o.kind != ObjectType::Creature) {
        return;
    }
    let flag = ecs
        .get::<CreatureProperties>(entity)
        .is_some_and(|properties| level_up_points_of(properties) > 0.0);
    if flag == world.interface().can_level_up.contains(&creature) {
        return;
    }
    // A change tells the party's alerts (SetLevelUp with the flag for a member of the active party, else with 0), then
    // stores the flag.
    let marked = flag && membership::in_party(world, creature);
    world.tell(crate::gui::LevelUpNotice { creature, set: marked });
    if flag {
        world.interface_mut().can_level_up.insert(creature);
    } else {
        world.interface_mut().can_level_up.remove(&creature);
    }
}

/// The specialisation points (property 38, `ReadStatValue(stats, 0x26)` in `CCCreature::CanLevelUp` 0x006ACBC0).
const SPECIALISATION_POINTS: i32 = 38;
/// The class property (27), whose base cut to an int is `CCCreatureStats::GetClass` (0x0071B010).
const CLASS_PROPERTY: i32 = 27;

/// `CCCreature::CanLevelUp` (0x006ACBC0), which `GuiExternal::CanLevelUpFromCharacterSheet` (0x00713FE0) and the
/// level-up message answer with: the creature's attribute, skill and talent points (properties 34, 35, 36) add to more
/// than 0, or it has a specialisation point (property 38 above 0) and a row of the classes table is a specialisation
/// open to it ([`open_specialisations`]). Unlike [`update_can_level_up`]'s stored flag it is worked out when
/// asked.
pub fn can_level_up(world: &World, tables: &dyn Data, creature: u32) -> bool {
    let Some(entity) = world.entity_of(creature) else {
        return false;
    };
    let ecs = world.ecs();
    let Some(properties) = ecs.get::<CreatureProperties>(entity) else {
        return false;
    };
    if level_up_points_of(properties) > 0.0 {
        return true;
    }
    if properties.total(SPECIALISATION_POINTS) <= 0.0 {
        return false;
    }
    open_specialisations(world, tables, creature).next().is_some()
}

/// The starting abilities of the specialisations open to the creature, which the character sheet offers and
/// `CCCreature::CanLevelUp` (0x006ACBC0) asks for one of: each row of the classes table whose BaseClass (hash
/// 0x37760E31) reads, is not 0 and is the creature's class (`ok && rowVal != 0 && rowVal == cls`), whose
/// StartingAbility1 (0x4D8C23AB) reads and is not held (`HasAbility` 0x0071BEC0), and whose Achievement (0x1E6721D3)
/// reads and is unlocked (`OnlineFeatures::HasAchievementByName` 0x0047A610); the tests in that order, each only where
/// the one before held, a cell that gives no value failing its own.
pub fn open_specialisations<'a>(
    world: &'a World,
    tables: &'a dyn Data,
    creature: u32,
) -> impl Iterator<Item = i32> + 'a {
    let class = world.property(creature, CLASS_PROPERTY, BASE) as i32;
    let known = world.abilities(creature);
    cla_data::ids(tables).into_iter().flatten().filter_map(move |row| {
        let base = cla_data::base_class(tables, row)?;
        if base == 0 || base != class {
            return None;
        }
        let ability = cla_data::starting_ability1(tables, row)?;
        if known?.holds(ability) {
            return None;
        }
        let achievement = cla_data::achievement(tables, row)?;
        world
            .interface()
            .has_achievement_by_name(Some(tables), &achievement)
            .then_some(ability)
    })
}

/// One element of a creature's attribute mirror, the interface's `Attributes.<id>` (a `CCreatureAttribute`: Base +0x58,
/// Current +0x68, Total +0x78, Modifier +0x88). A field the refresh does not write keeps the constructor's 0.0
/// (0x006A96C0).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CreatureAttribute {
    pub base: f32,
    pub current: f32,
    pub total: f32,
    pub modifier: f32,
}

/// `CCCreatureStats::RefreshCreatureAttributes` (0x0071E300) for one property: what it writes into the creature's
/// mirror element, by the property's kind (`ForScript_GetCreaturePropertyType`, 0x0071E404). A depletable gives Current
/// (0x0071E449), Total (0x0071E49A) and Modifier (0x0071E4EE); an attribute Base (0x0071E534), Total and Modifier; any
/// other, and a property with no row, its Total alone (0x0071E581). The party's mirrors of the heroic (1000 on,
/// 0x0071E6B9) and the party-wide properties (2000 on, 0x0071E891) take Base and Total alone. The exe copies only while
/// the dirty byte is set, which every write sets; read here at once, the mirror is never behind.
pub fn refresh_creature_attribute(world: &World, creature: u32, id: i32) -> CreatureAttribute {
    let Some(properties) = world.properties(creature) else {
        return CreatureAttribute::default();
    };
    mirror_attribute(
        properties,
        world.party_properties(),
        world.property_definitions().definitions.tables_read(),
        id,
    )
}

fn mirror_attribute(
    properties: &CreatureProperties,
    party: &PartyProperties,
    loaded: bool,
    id: i32,
) -> CreatureAttribute {
    let Some((list, index)) = List::of(id) else {
        return CreatureAttribute::default();
    };
    if list == List::Party {
        let Some(Some(p)) = party.properties.get(index) else {
            return CreatureAttribute::default();
        };
        return CreatureAttribute {
            base: p.base(),
            total: p.total(0.0),
            ..Default::default()
        };
    }
    let Some(p) = properties.property(id) else {
        return CreatureAttribute::default();
    };
    let total = p.total(properties.share(p.link));
    if list == List::Heroic {
        return CreatureAttribute {
            base: p.base(),
            total,
            ..Default::default()
        };
    }
    if !loaded {
        return CreatureAttribute {
            total,
            ..Default::default()
        };
    }
    match p.kind() {
        Kind::Depletable => CreatureAttribute {
            current: p.current(),
            total,
            modifier: p.modifier(),
            ..Default::default()
        },
        Kind::Attribute => CreatureAttribute {
            base: p.base(),
            total,
            modifier: p.modifier(),
            ..Default::default()
        },
        Kind::Simple | Kind::Derived => CreatureAttribute {
            total,
            ..Default::default()
        },
    }
}

impl PartyProperties {
    /// Read a party-wide property by its script id.
    pub fn value(&self, id: i32, value: PropertyValue) -> f32 {
        match List::of(id) {
            Some((List::Party, index)) => self.value_at(index, value),
            _ => 0.0,
        }
    }

    /// Set a party-wide property's base by its script id.
    pub fn set_base(&mut self, id: i32, to: f32) {
        if let Some((List::Party, index)) = List::of(id) {
            self.set_at(index, PropertyValue::Base, to);
        }
    }

    /// A party-wide property's value: a simple property's, with no engine share (the set has no owner, so `Evaluate`
    /// answers 0, 0x0079C5B9); 0 for an id past the set.
    fn value_at(&self, index: usize, value: PropertyValue) -> f32 {
        let Some(Some(p)) = self.properties.get(index) else {
            return 0.0;
        };
        match value {
            PropertyValue::Total => p.total(0.0),
            PropertyValue::Base => p.base(),
            PropertyValue::Current => p.current(),
            PropertyValue::Modifier => p.modifier(),
        }
    }

    /// A write to the party-wide set (`SetBase` 0x0066C870, `SetCurrent` 0x0066C960, `SetModifier` 0x0071A620):
    /// dispatched to the property's own class, so modded attribute or depletable rows accept modifiers and current.
    fn set_at(&mut self, index: usize, value: PropertyValue, to: f32) {
        let Some(Some(p)) = self.properties.get_mut(index) else {
            return;
        };
        match value {
            PropertyValue::Total | PropertyValue::Base => p.set_base(to, 0.0),
            PropertyValue::Current => p.set_current(to, 0.0),
            PropertyValue::Modifier => p.set_modifier(to, 0.0),
        }
    }

    /// An addition to the party-wide set (`AddCurrent` 0x0071A710, `AddModifier` 0x0071A800).
    fn add_at(&mut self, index: usize, value: PropertyValue, delta: f32) {
        let Some(Some(p)) = self.properties.get_mut(index) else {
            return;
        };
        match value {
            PropertyValue::Current => p.add_current(delta, 0.0),
            PropertyValue::Modifier => p.add_modifier(delta, 0.0),
            PropertyValue::Total | PropertyValue::Base => {}
        }
    }
}

impl PropertyDefinitions {
    /// The ids of creature properties read from the rules tables.
    pub fn property_ids(&self) -> Vec<i32> {
        if !self.definitions.tables_read() {
            return Vec::new();
        }
        self.definitions.own_ids_slice().to_vec()
    }
}

/// The ids of the own properties every creature has, as read from the tables (none before): a creature's mirror in the
/// interface holds each.
pub fn property_ids(world: &World) -> Vec<i32> {
    world.property_definitions().property_ids()
}

/// Property IDs in list order, skipping gaps in sparse definitions.
fn listed_ids(list: List, entries: &[Option<Property>]) -> impl Iterator<Item = i32> {
    entries
        .iter()
        .enumerate()
        .filter_map(move |(i, p)| p.is_some().then_some(list.first_id() + i as i32))
}

/// The party HUD's mirror in the order the interface fills it. A write copies a whole list of definitions,
/// so the copied IDs add nothing once the tables are loaded. Before then, the HUD shows the party-wide
/// set, both bars and any copied creature lists. A bar with no row in a loaded table gets a zero entry.
pub fn creature_attributes(world: &World, creature: u32) -> Option<impl Iterator<Item = (i32, CreatureAttribute)>> {
    use crate::game::combat::{HEALTH, MANA_STAMINA};

    let properties = world.properties(creature)?;
    let definitions = &world.property_definitions().definitions;
    let party = world.party_properties();
    let loaded = definitions.tables_read();
    let defined = loaded.then_some(definitions).into_iter().flat_map(move |defs| {
        defs.own_ids_slice()
            .iter()
            .copied()
            .chain(listed_ids(List::Heroic, properties.heroic_slice()))
    });
    let bars = [HEALTH, MANA_STAMINA]
        .into_iter()
        .filter(move |&id| !loaded || properties.property(id).is_none());
    let written = (!loaded)
        .then_some(properties)
        .into_iter()
        .flat_map(CreatureProperties::written_ids_iter)
        .filter(|&id| !matches!(id, HEALTH | MANA_STAMINA));
    Some(
        defined
            .chain(listed_ids(List::Party, &party.properties))
            .chain(bars)
            .chain(written)
            .map(move |id| (id, mirror_attribute(properties, party, loaded, id))),
    )
}

/// What a creature's animation set is asked, for the host that has its figure to do in order: an
/// `ApplyAnimationTree(kind, name, 0)` (0x006B5B30; kind 0 apply, 2 remove) its abilities asked for, or the trees' move
/// of an `UpdateWeaponTrees` (0x006A56B0: at a draw `equip`, at a sheathe not).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeOrder {
    Apply { kind: i32, name: String },
    WeaponTrees { equip: bool },
}

/// The definitions tables read once, where the functions have them: properties.gda's and HeroicStats' rows into the
/// prototypes; and, once the hero is set up, HeroicPartyStats' rows into the party-wide set (the second half of
/// `LoadHeroicDefinitions` 0x007966D0 runs for the hero alone: `isHero != 1` returns before it, the `JNZ` at
/// 0x00796811). Tables that give no rows leave the definitions of a world with no tables. The engine reads them when it
/// starts (`CreatureProperties::LoadDefinitions` 0x007964F0), so a host's reading of a creature's properties sees the
/// kinds, the limits and the engine links from the first frame.
pub fn read_property_tables(world: &mut World, tables: &dyn Data) {
    let defs = world.property_definitions();
    let mut definitions_read = defs.definitions.tables_read();
    if defs.tables_read && (!definitions_read || world.party_properties().rows_loaded) {
        return;
    }
    if !defs.tables_read {
        world.property_definitions_mut().tables_read = true;
        let rows = definitions::read_creature_rows(tables);
        if !rows.is_empty() {
            world.install_property_definitions(Arc::new(Definitions::from_rows(&rows)));
            definitions_read = true;
        }
    }
    if definitions_read && !world.party_properties().rows_loaded && world.is_hero(world.hero()) {
        world.party_properties_mut().properties = definitions::party_list(&definitions::read_party_rows(tables));
        world.party_properties_mut().rows_loaded = true;
    }
}

#[derive(bevy_ecs::resource::Resource)]
struct CooldownQuery(
    QueryState<
        (
            &'static ObjectId,
            &'static mut Abilities,
            &'static CreatureData,
            Option<&'static ModelState>,
        ),
        With<Object>,
    >,
);

impl FromWorld for CooldownQuery {
    fn from_world(ecs: &mut bevy_ecs::world::World) -> Self {
        Self(ecs.query_filtered())
    }
}

/// The cooldowns' tick in each creature's client update (`CCCreature::AIUpdate` 0x006BD4D0 calling `TickCooldowns`
/// 0x0071CA70 at 0x006BD6A2): every creature's timers run down by the seconds its update is given this frame
/// ([`crate::game::abilities::cooldowns::Cooldowns::tick`]). A creature whose update does not run (off the client list,
/// throttled, the world held or paused: [`World::client_secs`]) is not ticked, nor one whose combatant type is not 0
/// (0x006BD600); a throttled creature's gathered seconds come with its next update.
pub fn tick_cooldowns(world: &mut World, seconds: f32) {
    if world.client_update_held() {
        return;
    }
    let ecs = world.ecs_mut();
    ecs.init_resource::<CooldownQuery>();
    ecs.resource_scope(|ecs, mut query: Mut<CooldownQuery>| {
        ecs.resource_scope(|ecs, slice: Mut<crate::ai::ai_slice::SliceState>| {
            ecs.resource_scope(|ecs, mut clocks: Mut<crate::modding::EffectClockControl>| {
                // Each tick only changes the owning creature's timers.
                for (id, mut abilities, creature, model) in query.0.iter_mut(ecs) {
                    if creature.profile.combatant != 0 {
                        continue;
                    }
                    if abilities.cooldowns().entries().is_empty() {
                        clocks.sync_shared_cooldown(id.0);
                        continue;
                    }
                    let listed = model.is_some_and(|m| m.scene.listed());
                    if let Some(dt) = slice.client_secs(id.0, listed, seconds) {
                        let step = clocks.take_cooldown_step_secs(id.0, dt);
                        if step > 0.0 {
                            abilities.cooldowns_mut().tick(step);
                        }
                    }
                }
            });
        });
    });
}

#[cfg(test)]
mod level_up_tests {
    use crate::game::abilities::held::AbilityType;
    use crate::tables::{achievements, cla_data};
    use crate::test_support::TableRows;
    use crate::world::World;

    /// CCCreature::CanLevelUp (0x006ACBC0) checks property 38, then the class, starting ability and
    /// achievement cells of each row in table 3. Exercise the same path the character sheet calls.
    #[test]
    fn a_specialisation_requires_a_point_and_an_unlocked_unknown_ability_for_this_class() {
        const START: i32 = 4018;
        // (case, class, BaseClass, StartingAbility1, Achievement, already known, eligible)
        for (case, class, base, ability, achievement, known, eligible) in [
            ("open", 1, Some(1), Some(START), Some("ACH"), false, true),
            ("other class", 2, Some(1), Some(START), Some("ACH"), false, false),
            ("base class", 0, Some(0), Some(START), Some("ACH"), false, false),
            ("known", 1, Some(1), Some(START), Some("ACH"), true, false),
            ("locked", 1, Some(1), Some(START), Some("OTHER"), false, false),
            ("no base", 1, None, Some(START), Some("ACH"), false, false),
            ("no ability", 1, Some(1), None, Some("ACH"), false, false),
            ("no achievement", 1, Some(1), Some(START), None, false, false),
        ] {
            let mut tables = TableRows::default()
                .ids(cla_data::ID, &[7])
                .ids(achievements::ID, &[1, 2])
                .text(achievements::ID, "AchievementID", 1, "ACH")
                .text(achievements::ID, "AchievementID", 2, "OTHER");
            if let Some(base) = base {
                tables = tables.int(cla_data::ID, "BaseClass", 7, base);
            }
            if let Some(ability) = ability {
                tables = tables.int(cla_data::ID, "StartingAbility1", 7, ability);
            }
            if let Some(name) = achievement {
                tables = tables.text(cla_data::ID, "Achievement", 7, name);
            }
            let mut w = World::default();
            let hero = w.hero();
            w.interface_mut().unlock_achievement(1, "ACH".into());
            w.set_property_value(hero, 27, super::BASE, class as f32);
            if known {
                w.abilities_mut(hero).unwrap().give(AbilityType::Talent, START);
            }
            assert!(!super::can_level_up(&w, &tables, hero), "{case} without a point");
            w.set_property_value(hero, 38, super::BASE, 1.0);
            assert_eq!(super::can_level_up(&w, &tables, hero), eligible, "{case}");
        }
    }

    /// When a creature has attribute, skill or talent points, the creature shall be able to level up whatever the
    /// classes table holds; with none and no specialisation point, it shall not. [CCCreature::CanLevelUp 0x006ACBC0:
    /// the sum of stats 0x22, 0x23, 0x24 above 0; stat 0x26 above 0 before the table is read]
    #[test]
    fn points_alone_let_a_creature_level_up_and_no_points_do_not() {
        use crate::world::state::object::ObjectType;
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", 0, crate::math::Vec3::ZERO);
        for (points, eligible) in [
            ([0.0, 0.0, 0.0], false),
            ([1.0, 0.0, 0.0], true),
            ([0.0, 1.0, 0.0], true),
            ([0.0, 0.0, 1.0], true),
            ([1.0, -1.0, 0.0], false),
            ([1.0, -1.0, 0.5], true),
        ] {
            for (id, value) in [34, 35, 36].into_iter().zip(points) {
                w.set_property_value(c, id, super::BASE, value);
            }
            assert_eq!(
                super::can_level_up(&w, &crate::game::NoTables, c),
                eligible,
                "{points:?}"
            );
        }
    }

    /// `CCCreatureStats::GetClass` (0x0071B010) reads `BASE` (not `TOTAL`) of property 27, so modded class IDs above
    /// `Max` and modifiers on property 27 do not alter open specialisations.
    #[test]
    fn open_specialisations_reads_class_base_unclamped_by_total() {
        use crate::world::properties::definitions::Row;
        use crate::world::properties::property::Kind;

        const START: i32 = 4018;
        const MODDED_CLASS: i32 = 40;
        let tables = TableRows::default()
            .ids(cla_data::ID, &[7])
            .int(cla_data::ID, "BaseClass", 7, MODDED_CLASS)
            .int(cla_data::ID, "StartingAbility1", 7, START)
            .text(cla_data::ID, "Achievement", 7, "ACH")
            .ids(achievements::ID, &[1])
            .text(achievements::ID, "AchievementID", 1, "ACH");

        let mut w = World::default();
        w.set_property_rows(
            [(
                super::CLASS_PROPERTY,
                Row {
                    kind: Kind::Attribute,
                    min: 0.0,
                    max: 31.0,
                    link: 0,
                    regen: 0,
                    regen_combat: 0,
                },
            )]
            .into_iter()
            .collect(),
        );
        let hero = w.hero();
        w.interface_mut().unlock_achievement(1, "ACH".into());
        w.set_property_value(hero, super::CLASS_PROPERTY, super::BASE, MODDED_CLASS as f32);
        w.set_property_value(hero, super::CLASS_PROPERTY, super::MODIFIER, -39.0);
        assert_eq!(w.property(hero, super::CLASS_PROPERTY, super::TOTAL), 1.0);
        assert_eq!(
            super::open_specialisations(&w, &tables, hero).collect::<Vec<_>>(),
            [START]
        );
    }
}
