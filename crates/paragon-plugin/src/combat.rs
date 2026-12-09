//! High-level combat, creature, ability, sheet, and pathfinding query helpers for Paragon mods.

use std::sync::Arc;

use bevy_ecs::resource::Resource;
use paragon_core::game::abilities::cooldowns::Standing as CooldownStanding;
use paragon_core::game::combat::{HEALTH, MANA_STAMINA, attack::reach, hostile_to};
use paragon_core::game::party::{membership, selection};
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::World as ParagonWorld;
use paragon_core::world::game::Data;
use paragon_core::world::properties::PropertyValue;
use paragon_core::world::state::object::ObjectType;
use paragon_math::math::Vec3;

/// Table IDs matching Dragon Age's `m2da_base.gda`.
pub const TABLE_ABILITIES: i32 = 1;
pub const TABLE_APPEARANCE: i32 = 2;
pub const TABLE_RULES_CLASSES: i32 = 3;
pub const TABLE_ITEMS: i32 = 6;
pub const TABLE_PROPERTIES: i32 = 98;
pub const TABLE_ITEMSTATS: i32 = 109;
pub const TABLE_SPELL_CONJURE_SPEEDS: i32 = 135;
pub const TABLE_EFFECTS: i32 = 136;

/// Effect types frequently inspected by combat mods (`effect_constants_h.nss` / `effects.gda`).
pub const EFFECT_TYPE_PARALYZE: i32 = 8;
pub const EFFECT_TYPE_MOVEMENT_RATE: i32 = 9;
pub const EFFECT_TYPE_MOVEMENT_RATE_DEBUFF: i32 = 11;
pub const EFFECT_TYPE_ROOT: i32 = 1003;
pub const EFFECT_TYPE_KNOCKDOWN: i32 = 1014;
pub const EFFECT_TYPE_UPKEEP: i32 = 1016;
pub const EFFECT_TYPE_DAZE: i32 = 1020;
pub const EFFECT_TYPE_STEALTH: i32 = 1021;
pub const EFFECT_TYPE_STUN: i32 = 1027;
pub const EFFECT_TYPE_SLEEP: i32 = 1033;

/// Property metadata from `properties.gda` (table 98).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropertyMeta {
    pub id: i32,
    pub label: String,
    pub precision: i32,
    pub ui_mapping: i32,
}

/// Class or specialization metadata from `cla_data.gda` (table 17).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassMeta {
    pub id: i32,
    pub name: String,
    pub base_class: i32,
    pub starting_ability: i32,
    pub icon: String,
}

/// Host-supplied read-only access to game 2DA tables and localized talk strings.
pub trait ModTableProvider: Send + Sync {
    fn as_data(&self) -> &dyn Data;
    fn talk_string(&self, strref: u32) -> Option<String>;
    fn property_table(&self) -> Vec<PropertyMeta>;
    fn class_table(&self) -> Vec<ClassMeta>;
}

/// Resource exposing the loaded game install's 2DA tables and talk table to mods.
#[derive(Resource, Default, Clone)]
pub struct ModTables {
    provider: Option<Arc<dyn ModTableProvider>>,
}

impl ModTables {
    pub fn new(provider: Arc<dyn ModTableProvider>) -> Self {
        Self {
            provider: Some(provider),
        }
    }

    pub fn data(&self) -> Option<&dyn Data> {
        self.provider.as_deref().map(ModTableProvider::as_data)
    }

    pub fn m2da_int(&self, table: i32, column: &str, row: i32) -> Option<i32> {
        self.data()?.m2da_int(table, column, row, "")
    }

    pub fn m2da_float(&self, table: i32, column: &str, row: i32) -> Option<f32> {
        self.data()?.m2da_float(table, column, row, "")
    }

    pub fn m2da_string(&self, table: i32, column: &str, row: i32) -> Option<String> {
        self.data()?.m2da_string(table, column, row, "")
    }

    pub fn talk_string(&self, strref: u32) -> Option<String> {
        self.provider.as_deref()?.talk_string(strref)
    }

    pub fn property_table(&self) -> Vec<PropertyMeta> {
        self.provider
            .as_deref()
            .map_or_else(Vec::new, ModTableProvider::property_table)
    }

    pub fn class_table(&self) -> Vec<ClassMeta> {
        self.provider
            .as_deref()
            .map_or_else(Vec::new, ModTableProvider::class_table)
    }
}

/// Result of a walkmesh path search.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PathResult {
    pub reachable: bool,
    pub waypoints: Vec<Vec3>,
    pub length: f32,
    pub blocked_by_door: Option<u32>,
}

/// Host-supplied walkmesh pathfinding, line-of-sight, and room visibility queries.
pub trait PathProvider: Send + Sync {
    fn find_path(&self, world: &ParagonWorld, from: Vec3, to: Vec3, toward_object: Option<u32>) -> PathResult;
    fn line_of_sight(&self, world: &ParagonWorld, a: u32, b: u32) -> bool;
    fn room_shown(&self, world: &ParagonWorld, object: u32) -> Option<bool>;
}

/// Resource exposing walkmesh pathfinding & line-of-sight queries to mods.
#[derive(Resource, Default, Clone)]
pub struct ModPathfinder {
    provider: Option<Arc<dyn PathProvider>>,
}

impl ModPathfinder {
    pub fn new(provider: Arc<dyn PathProvider>) -> Self {
        Self {
            provider: Some(provider),
        }
    }

    pub fn find_path(&self, world: &ParagonWorld, from: Vec3, to: Vec3, toward_object: Option<u32>) -> PathResult {
        if let Some(p) = &self.provider {
            return p.find_path(world, from, to, toward_object);
        }
        let length = (to.x - from.x).hypot(to.y - from.y);
        PathResult {
            reachable: true,
            waypoints: vec![from, to],
            length,
            blocked_by_door: None,
        }
    }

    pub fn line_of_sight(&self, world: &ParagonWorld, a: u32, b: u32) -> bool {
        self.provider.as_deref().is_none_or(|p| p.line_of_sight(world, a, b))
    }

    pub fn room_shown(&self, world: &ParagonWorld, object: u32) -> Option<bool> {
        self.provider.as_deref()?.room_shown(world, object)
    }
}

/// Running cooldown snapshot on a creature.
#[derive(Clone, Debug, PartialEq)]
pub struct RunningCooldownInfo {
    pub ability: i32,
    pub item_tag: String,
    pub remaining: f32,
    pub total: f32,
}

/// Movement rate modifier effects standing on a creature.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MovementEffectValues {
    pub rates: Vec<f32>,
    pub debuffs: Vec<f32>,
}

/// High-level read-only snapshot of a creature's combat, stats, perception, and command state.
#[derive(Clone, Debug, PartialEq)]
pub struct CreatureSnapshot {
    pub id: u32,
    pub name: String,
    pub tag: String,
    pub hero: bool,
    pub in_party: bool,
    pub exists: bool,
    pub active: bool,
    pub dead: bool,
    pub in_combat: bool,
    pub rank: i32,
    pub dexterity: f32,
    pub combat_speed: f32,
    pub health_current: f32,
    pub health_total: f32,
    pub energy_current: f32,
    pub energy_total: f32,
    pub energy_reserved: f32,
    pub is_mage: bool,
    pub tactics_rank: i32,
    pub survival_rank: i32,
    pub position: Vec3,
    pub moving: bool,
    pub current_command: i32,
    pub command_queue_len: usize,
    pub attack_target: Option<u32>,
    pub disabled: bool,
    pub disabled_remaining_secs: f32,
    pub movement_effects: MovementEffectValues,
    pub running_cooldowns: Vec<RunningCooldownInfo>,
    pub conjure_held: bool,
}

/// Returns the hero's object ID.
pub fn hero_id(world: &ParagonWorld) -> u32 {
    world.hero()
}

/// Returns the currently controlled party member's object ID.
pub fn controlled_id(world: &ParagonWorld) -> u32 {
    selection::controlled(world.party_state())
}

/// Returns all active party member object IDs in party order.
pub fn party_members(world: &ParagonWorld) -> Vec<u32> {
    membership::members(world)
}

/// Returns all recruited party pool member IDs (active + camp).
pub fn party_pool_members(world: &ParagonWorld) -> Vec<u32> {
    let mut ids = membership::members(world);
    for &id in world.party_state().membership.pool() {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// True if `a` and `b` are hostile to each other by the engine's faction/allegiance rules.
pub fn is_hostile(world: &ParagonWorld, a: u32, b: u32) -> bool {
    hostile_to(world, a, b)
}

/// True if creature `observer` currently has `target` in its perception list.
pub fn perceives(world: &ParagonWorld, observer: u32, target: u32) -> bool {
    world.creature(observer).is_some_and(|c| c.perception.perceives(target))
}

/// True if creature `observer` perceives any living creature hostile to it.
pub fn perceives_hostiles(world: &ParagonWorld, observer: u32) -> bool {
    let Some(c) = world.creature(observer) else {
        return false;
    };
    c.perception
        .perceived()
        .any(|other| !world.is_dead(other) && hostile_to(world, observer, other))
}

/// 2D horizontal distance between two objects in meters (or `f32::INFINITY` if missing).
pub fn distance_between(world: &ParagonWorld, a: u32, b: u32) -> f32 {
    let (Some(pa), Some(pb)) = (world.place(a), world.place(b)) else {
        return f32::INFINITY;
    };
    (pa.position.x - pb.position.x).hypot(pa.position.y - pb.position.y)
}

/// Lists all creatures in the same area as `reference` (usually a living party member).
pub fn creatures_in_area(world: &ParagonWorld, reference: u32) -> Vec<u32> {
    let Some(area) = world.place(reference).map(|p| p.area) else {
        return Vec::new();
    };
    world
        .objects()
        .filter(|o| o.kind == ObjectType::Creature)
        .map(|o| o.id)
        .filter(|&id| world.place(id).is_some_and(|p| p.area == area))
        .collect()
}

/// Reads a creature property value (`Total`, `Base`, `Current`, `Modifier`), or `0.0` if missing.
pub fn creature_property(world: &ParagonWorld, id: u32, prop: i32, kind: PropertyValue) -> f32 {
    world.property(id, prop, kind)
}

/// Reads a creature's display name from its `Object` + `Talks`.
pub fn creature_name(world: &ParagonWorld, tables: &ModTables, id: u32) -> String {
    let Some(obj) = world.get(id) else {
        return String::new();
    };
    let text = obj.name.get_text(|strref| tables.talk_string(strref));
    if !text.is_empty() {
        return text;
    }
    obj.tag.clone()
}

/// True if the creature's core class is Wizard (`CLASS_WIZARD = 2`).
pub fn is_mage(world: &ParagonWorld, tables: &ModTables, id: u32) -> bool {
    const PROPERTY_CURRENT_CLASS: i32 = 27;
    const CLASS_WIZARD: i32 = 2;
    let current = creature_property(world, id, PROPERTY_CURRENT_CLASS, PropertyValue::Total).round() as i32;
    let base = tables.m2da_int(TABLE_RULES_CLASSES, "BaseClass", current).unwrap_or(0);
    (if base != 0 { base } else { current }) == CLASS_WIZARD
}

/// Reads the highest rank (0..=4) of a skill chain (`Combat Tactics` or `Survival`) a creature holds.
fn skill_ranks(world: &ParagonWorld, id: u32, abilities: &[i32; 4]) -> i32 {
    let Some(held) = world.abilities(id) else {
        return 0;
    };
    for rank in (1..=4).rev() {
        if held.holds(abilities[rank - 1]) {
            return rank as i32;
        }
    }
    0
}

/// Builds a complete [`CreatureSnapshot`] for `id`.
pub fn snapshot_creature(world: &ParagonWorld, tables: &ModTables, id: u32) -> CreatureSnapshot {
    // Combat Tactics (100110..100113) and Survival (100051..100054) from abi_base / 2da_constants_h.nss.
    const COMBAT_TACTICS: [i32; 4] = [100_110, 100_111, 100_112, 100_113];
    const SURVIVAL: [i32; 4] = [100_051, 100_052, 100_053, 100_054];
    const HOLDING: [i32; 5] = [
        EFFECT_TYPE_STUN,
        EFFECT_TYPE_PARALYZE,
        EFFECT_TYPE_SLEEP,
        EFFECT_TYPE_ROOT,
        EFFECT_TYPE_KNOCKDOWN,
    ];

    let Some(obj) = world.get(id) else {
        return CreatureSnapshot {
            id,
            name: String::new(),
            tag: String::new(),
            hero: false,
            in_party: false,
            exists: false,
            active: false,
            dead: true,
            in_combat: false,
            rank: 0,
            dexterity: 10.0,
            combat_speed: 4.66,
            health_current: 0.0,
            health_total: 1.0,
            energy_current: 0.0,
            energy_total: 1.0,
            energy_reserved: 0.0,
            is_mage: false,
            tactics_rank: 0,
            survival_rank: 0,
            position: Vec3::ZERO,
            moving: false,
            current_command: 0,
            command_queue_len: 0,
            attack_target: None,
            disabled: false,
            disabled_remaining_secs: 0.0,
            movement_effects: MovementEffectValues::default(),
            running_cooldowns: Vec::new(),
            conjure_held: false,
        };
    };

    let active = world
        .activity(id)
        .is_some_and(paragon_core::world::state::activity::Activity::is_active);
    let dead = world.is_dead(id);
    let creature = world.creature(id);
    let in_combat = creature.is_some_and(|c| c.combat.is_in_combat());
    let rank = creature.map_or(2, |c| c.profile.rank);
    let dexterity = creature_property(world, id, 2, PropertyValue::Total);
    let appearance = world.model_state(id).map_or(0, |m| m.appearance);
    let combat_speed = tables
        .m2da_float(TABLE_APPEARANCE, "Game_CbtSpeed", appearance)
        .filter(|&v| v.is_finite() && v > 0.0)
        .unwrap_or(4.66);

    let health_current = creature_property(world, id, HEALTH, PropertyValue::Current);
    let health_total = creature_property(world, id, HEALTH, PropertyValue::Total).max(1.0);
    let energy_current = creature_property(world, id, MANA_STAMINA, PropertyValue::Current);
    let energy_total = creature_property(world, id, MANA_STAMINA, PropertyValue::Total);

    let mut upkeep = 0.0_f32;
    let mut disabled = false;
    let mut disabled_remaining_secs = 0.0_f32;
    let mut movement_effects = MovementEffectValues::default();
    if let Some(effects) = world.effects(id) {
        for e in effects.valid() {
            if e.kind == EFFECT_TYPE_UPKEEP {
                upkeep -= e.script.floats().first().copied().unwrap_or(0.0);
            } else if HOLDING.contains(&e.kind) {
                disabled = true;
                if let Some(rem_ms) = e.remaining_ms() {
                    disabled_remaining_secs = disabled_remaining_secs.max(rem_ms as f32 / 1000.0);
                }
            } else if e.kind == EFFECT_TYPE_MOVEMENT_RATE {
                if let Some(&potency) = e.engine.floats().get(1) {
                    movement_effects.rates.push(potency);
                }
            } else if e.kind == EFFECT_TYPE_MOVEMENT_RATE_DEBUFF
                && let Some(&potency) = e.engine.floats().get(1)
            {
                movement_effects.debuffs.push(potency);
            }
        }
    }
    let energy_reserved = upkeep.max(0.0);

    let running_cooldowns = world.abilities(id).map_or_default(|ab| {
        ab.cooldowns()
            .entries()
            .iter()
            .filter(|e| e.standing() == CooldownStanding::Running && e.left() > 0.0)
            .map(|e| RunningCooldownInfo {
                ability: e.ability(),
                item_tag: e.tag().to_owned(),
                remaining: e.left(),
                total: e.duration().max(e.left()),
            })
            .collect()
    });

    let orders = world.orders(id);
    let current_command = orders.and_then(|o| o.current.as_ref()).map_or(0, |c| c.kind);
    let command_queue_len = orders.map_or(0, |o| o.commands.len());

    CreatureSnapshot {
        id,
        name: creature_name(world, tables, id),
        tag: obj.tag.clone(),
        hero: world.is_hero(id),
        in_party: membership::in_party(world, id),
        exists: true,
        active,
        dead,
        in_combat,
        rank,
        dexterity,
        combat_speed,
        health_current,
        health_total,
        energy_current,
        energy_total,
        energy_reserved,
        is_mage: is_mage(world, tables, id),
        tactics_rank: skill_ranks(world, id, &COMBAT_TACTICS),
        survival_rank: skill_ranks(world, id, &SURVIVAL),
        position: world.place(id).map_or(Vec3::ZERO, |p| p.position),
        moving: creature.is_some_and(|c| c.movement_state == 1 || c.movement_state == 2),
        current_command,
        command_queue_len,
        attack_target: creature.and_then(|c| c.combat.attack_target()),
        disabled,
        disabled_remaining_secs,
        movement_effects,
        running_cooldowns,
        conjure_held: world.effect_clock().is_conjure_held(id),
    }
}

/// Describes how an attacker would approach and strike a target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttackApproach {
    pub ranged: bool,
    pub in_reach: bool,
    pub line_of_sight: bool,
    pub strike_distance: f32,
    pub straight_distance: f32,
    pub walk_needed: f32,
}

/// Evaluates melee or ranged approach reach for `attacker` against `target`.
pub fn attack_approach(
    world: &ParagonWorld,
    tables: &ModTables,
    pathfinder: &ModPathfinder,
    attacker: u32,
    target: u32,
) -> AttackApproach {
    let data = tables.data().unwrap_or(&paragon_core::game::NoTables);
    let ranged = paragon_core::game::items::equipment::has_ranged_weapon(world, data, attacker);
    let straight_distance = distance_between(world, attacker, target);
    let los = pathfinder.line_of_sight(world, attacker, target);
    let strike_distance = if ranged {
        let weapon_range = main_hand_base_item_type(world, attacker)
            .and_then(|base| data.m2da_float(TABLE_ITEMS, "Range", base, ""))
            .filter(|&r| r.is_finite() && r > 0.0)
            .unwrap_or(20.0);
        weapon_range.min(reach::RANGED_CAP)
    } else {
        reach::reach(world, data, attacker, target)
    };
    let in_reach = if ranged {
        straight_distance <= strike_distance && los
    } else {
        reach::in_striking_reach(world, data, attacker, target)
    };
    let walk_needed = if in_reach {
        0.0
    } else {
        (straight_distance - strike_distance).max(0.0)
    };
    AttackApproach {
        ranged,
        in_reach,
        line_of_sight: los,
        strike_distance,
        straight_distance,
        walk_needed,
    }
}

/// Returns the main-hand equipped weapon's base item type (`bitm_base` row), if any.
pub fn main_hand_base_item_type(world: &ParagonWorld, creature: u32) -> Option<i32> {
    let holdings = world.holdings(creature)?;
    let weapon_id = holdings.equipped.get(&0).copied()?;
    if weapon_id == OBJECT_INVALID {
        return None;
    }
    world.item(weapon_id).map(|i| i.base_item)
}

/// Returns the off-hand equipped item's base item type (`bitm_base` row), if any.
pub fn off_hand_base_item_type(world: &ParagonWorld, creature: u32) -> Option<i32> {
    let holdings = world.holdings(creature)?;
    let weapon_id = holdings.equipped.get(&1).copied()?;
    if weapon_id == OBJECT_INVALID {
        return None;
    }
    world.item(weapon_id).map(|i| i.base_item)
}

/// Ability metadata resolved from `abi_base.gda` + creature state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbilityInfo {
    pub id: i32,
    pub name: String,
    pub ability_type: i32,
    pub use_type: i32,
    pub is_sustained: bool,
    pub is_modal_active: bool,
    pub conjure_anim: i32,
    pub conjure_loops: i32,
    pub flags: i32,
}

/// Reads metadata for `ability` on `caster` from raw [`Data`] tables (ideal inside synchronous
/// [`crate::hooks::CommandGate::on_command`] callbacks).
pub fn ability_info_with_data(world: &ParagonWorld, data: &dyn Data, caster: u32, ability: i32) -> AbilityInfo {
    const USE_TYPE_SUSTAINED: i32 = 2;
    let use_type = data.m2da_int(TABLE_ABILITIES, "UseType", ability, "").unwrap_or(0);
    let ability_type = data.m2da_int(TABLE_ABILITIES, "AbilityType", ability, "").unwrap_or(0);
    let conjure_anim = data.m2da_int(TABLE_ABILITIES, "ConjureAnim", ability, "").unwrap_or(0);
    let speed_row = data.m2da_int(TABLE_ABILITIES, "Speed", ability, "").unwrap_or(0);
    let conjure_loops = data
        .m2da_int(TABLE_SPELL_CONJURE_SPEEDS, "Speed", speed_row, "")
        .unwrap_or(0)
        .max(0);
    let flags = data.m2da_int(TABLE_ABILITIES, "flags", ability, "").unwrap_or(0);
    let is_modal_active = world.creature(caster).is_some_and(|c| c.modal.contains(&ability));
    AbilityInfo {
        id: ability,
        name: format!("Ability {ability}"),
        ability_type,
        use_type,
        is_sustained: use_type == USE_TYPE_SUSTAINED,
        is_modal_active,
        conjure_anim,
        conjure_loops,
        flags,
    }
}

/// Reads metadata for `ability` on `caster`.
pub fn ability_info(world: &ParagonWorld, tables: &ModTables, caster: u32, ability: i32) -> AbilityInfo {
    let mut info = if let Some(data) = tables.data() {
        ability_info_with_data(world, data, caster, ability)
    } else {
        let is_modal_active = world.creature(caster).is_some_and(|c| c.modal.contains(&ability));
        AbilityInfo {
            id: ability,
            name: format!("Ability {ability}"),
            ability_type: 0,
            use_type: 0,
            is_sustained: false,
            is_modal_active,
            conjure_anim: 0,
            conjure_loops: 0,
            flags: 0,
        }
    };
    if let Some(name) = tables
        .m2da_int(TABLE_ABILITIES, "NameStrRef", ability)
        .and_then(|r| u32::try_from(r).ok())
        .and_then(|r| tables.talk_string(r))
    {
        info.name = name;
    }
    info
}

/// Weapon category for character sheet formatting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WeaponKind {
    #[default]
    None,
    Melee,
    Ranged,
    Magic,
}

/// Property row with live creature values for a dynamic stat sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetPropertyValue {
    pub id: i32,
    pub label: String,
    pub precision: i32,
    pub ui_mapping: i32,
    pub total: f32,
    pub modifier: f32,
    pub current: f32,
}

/// Full dynamically-read creature stat sheet facts (matching `DAOTurnBased/src/game/Sheet.cpp`).
#[derive(Clone, Debug, PartialEq)]
pub struct CreatureSheetFacts {
    pub id: u32,
    pub name: String,
    pub level: i32,
    pub rank: i32,
    pub is_mage: bool,
    pub energy_word: String,
    pub crit_word: String,
    pub penetration_word: String,
    /// `(class_name, icon_resref)` pairs from `cla_data.gda`.
    pub classes: Vec<(String, String)>,
    pub properties: Vec<SheetPropertyValue>,
    pub main_hand_kind: WeaponKind,
    pub off_hand_kind: WeaponKind,
}

fn classify_weapon_kind(tables: &ModTables, base_type: Option<i32>) -> WeaponKind {
    let Some(base) = base_type else {
        return WeaponKind::None;
    };
    match tables.m2da_int(TABLE_ITEMS, "Type", base).unwrap_or(0) {
        2 => WeaponKind::Melee,
        5 => WeaponKind::Magic,
        6 => WeaponKind::Ranged,
        _ => WeaponKind::None,
    }
}

/// Core fallback properties read even if `properties.gda` is unavailable in unit tests.
const CORE_FALLBACK_PROPS: [(i32, &str, i32, i32); 20] = [
    (1, "Strength", 0, 0),
    (2, "Dexterity", 0, 0),
    (3, "Willpower", 0, 0),
    (4, "Magic", 0, 0),
    (5, "Cunning", 0, 0),
    (6, "Constitution", 0, 0),
    (7, "Health", 0, 0),
    (8, "Mana Stamina", 0, 0),
    (9, "Attack", 0, 0),
    (10, "Defense", 0, 0),
    (11, "Armor", 0, 0),
    (13, "Spellpower", 0, 0),
    (15, "Level", 0, 0),
    (21, "Critical Chance", 2, 0),
    (23, "Ranged Critical Chance", 2, 0),
    (24, "Mental Resistance", 0, 1),
    (25, "Physical Resistance", 0, 1),
    (49, "Damage (offhand)", 1, 0),
    (50, "Damage (main hand)", 1, 0),
    (53, "Armor Penetration", 0, 0),
];

/// Reads a creature's dynamic character sheet directly from `properties.gda`, `cla_data.gda`, and
/// equipped items.
pub fn read_creature_sheet(world: &ParagonWorld, tables: &ModTables, id: u32) -> Option<CreatureSheetFacts> {
    world.get(id)?;
    let name = creature_name(world, tables, id);
    let mage = is_mage(world, tables, id);
    let level = creature_property(world, id, 15, PropertyValue::Total).round().max(1.0) as i32;
    let rank = world.creature(id).map_or(2, |c| c.profile.rank);

    let mut classes = Vec::new();
    let held_abilities = world.abilities(id);
    let class_table = tables.class_table();
    if let Some(ab) = held_abilities {
        for cls in &class_table {
            if cls.starting_ability > 0 && ab.holds(cls.starting_ability) && !cls.name.is_empty() {
                classes.push((cls.name.clone(), cls.icon.clone()));
            }
        }
    }
    if classes.is_empty() {
        let cur = creature_property(world, id, 27, PropertyValue::Total).round() as i32;
        if let Some(cls) = class_table.iter().find(|c| c.id == cur && !c.name.is_empty()) {
            classes.push((cls.name.clone(), cls.icon.clone()));
        }
    }

    let mut properties: Vec<SheetPropertyValue> = tables
        .property_table()
        .into_iter()
        .map(|meta| SheetPropertyValue {
            id: meta.id,
            label: meta.label,
            precision: meta.precision,
            ui_mapping: meta.ui_mapping,
            total: creature_property(world, id, meta.id, PropertyValue::Total),
            modifier: creature_property(world, id, meta.id, PropertyValue::Modifier),
            current: creature_property(world, id, meta.id, PropertyValue::Current),
        })
        .collect();

    // Ensure essential properties are always present even if a mod/test runs without full 2DAs.
    for &(prop_id, fallback_label, precision, ui_mapping) in &CORE_FALLBACK_PROPS {
        if !properties.iter().any(|p| p.id == prop_id) {
            properties.push(SheetPropertyValue {
                id: prop_id,
                label: fallback_label.to_owned(),
                precision,
                ui_mapping,
                total: creature_property(world, id, prop_id, PropertyValue::Total),
                modifier: creature_property(world, id, prop_id, PropertyValue::Modifier),
                current: creature_property(world, id, prop_id, PropertyValue::Current),
            });
        }
    }

    let energy_word = tables
        .talk_string(if mage { 325_563 } else { 325_562 })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| if mage { "Mana" } else { "Stamina" }.to_owned());
    let crit_word = tables
        .m2da_int(TABLE_ITEMSTATS, "NameStrRef", 5)
        .and_then(|r| u32::try_from(r).ok())
        .filter(|&r| r > 0)
        .and_then(|r| tables.talk_string(r))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Critical chance".to_owned());
    let penetration_word = tables
        .m2da_int(TABLE_ITEMSTATS, "NameStrRef", 6)
        .and_then(|r| u32::try_from(r).ok())
        .filter(|&r| r > 0)
        .and_then(|r| tables.talk_string(r))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Armor penetration".to_owned());

    Some(CreatureSheetFacts {
        id,
        name,
        level,
        rank,
        is_mage: mage,
        energy_word,
        crit_word,
        penetration_word,
        classes,
        properties,
        main_hand_kind: classify_weapon_kind(tables, main_hand_base_item_type(world, id)),
        off_hand_kind: classify_weapon_kind(tables, off_hand_base_item_type(world, id)),
    })
}
