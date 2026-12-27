//! Reflected Bevy ECS world queries for Turn-Based Combat.
//!
//! Assembles [`CreatureSnapshot`] and [`CreatureSheetFacts`] directly from Paragon's reflected ECS
//! resources and components (`PartyData`, `ActiveModule`, `ActiveHero`, `PortraitNames`,
//! `EffectClockControl`, `Object`, `Place`, `Activity`, `ModelState`, `CreatureData`, `Orders`,
//! `Effects`, `Abilities`, `Holdings`, `ItemData`) plus `ecs::get_creature_property` and `ecs::m2da_*`,
//! eliminating hand-curated combat snapshot/sheet wrappers from the host ABI.

use paragon_mod_sdk::engine::{
    Abilities, ActiveHero, ActiveModule, Activity, CreatureData, EcsComponent, EffectClockControl, Effects, GameMode,
    Holdings, ItemData, ModelState, Object, Orders, PartyData, Place, PortraitNames,
};
use paragon_mod_sdk::{Vec3, ability, class, combat, command, ecs, effect, property, table};

use crate::core::rules::{HOLDING_EFFECT_TYPES, WeaponStyle, shot_seconds, swing_seconds};
use crate::core::types::{
    CreatureSheetFacts, CreatureSnapshot, MovementEffectValues, RunningCooldownInfo, SheetPropertyValue, WeaponKind,
};

/// Per-frame cached singleton resources read once from reflected ECS.
#[derive(Default)]
pub struct FrameWorld {
    pub has_module: bool,
    pub mode: GameMode,
    pub hero: u32,
    pub party: PartyData,
    pub portraits: PortraitNames,
    pub clocks: EffectClockControl,
}

impl FrameWorld {
    pub fn read() -> Self {
        let has_module = ecs::resource::<ActiveModule>().is_some();
        if !has_module {
            return Self::default();
        }
        Self {
            has_module: true,
            mode: ecs::resource::<GameMode>().unwrap_or(GameMode::Explore),
            hero: ecs::resource::<ActiveHero>().map_or(0, |h| h.0),
            party: ecs::resource::<PartyData>().unwrap_or_default(),
            portraits: ecs::resource::<PortraitNames>().unwrap_or_default(),
            clocks: ecs::resource::<EffectClockControl>().unwrap_or_default(),
        }
    }

    pub fn portrait_name(&self, creature_id: u32) -> Option<&str> {
        self.portraits.get(creature_id)
    }

    pub fn snapshot_creature(&self, id: u32) -> CreatureSnapshot {
        let Some(entity) = ecs::entity_from_object(id) else {
            return missing_snapshot(id);
        };
        let Some(obj) = ecs::component::<Object>(entity) else {
            return missing_snapshot(id);
        };
        self.snapshot_entity(id, entity, &obj, None, None)
    }

    pub fn snapshot_entity(
        &self,
        id: u32,
        entity: u64,
        obj: &Object,
        preloaded_place: Option<&Place>,
        known_hostile: Option<bool>,
    ) -> CreatureSnapshot {
        let batch = ecs::ComponentBatch::read(
            entity,
            if preloaded_place.is_some() {
                &[
                    Activity::TYPE_PATH,
                    CreatureData::TYPE_PATH,
                    ModelState::TYPE_PATH,
                    Orders::TYPE_PATH,
                    Effects::TYPE_PATH,
                    Abilities::TYPE_PATH,
                    Holdings::TYPE_PATH,
                ]
            } else {
                &[
                    Activity::TYPE_PATH,
                    Place::TYPE_PATH,
                    CreatureData::TYPE_PATH,
                    ModelState::TYPE_PATH,
                    Orders::TYPE_PATH,
                    Effects::TYPE_PATH,
                    Abilities::TYPE_PATH,
                    Holdings::TYPE_PATH,
                ]
            },
        );
        let active = batch
            .get::<Activity>()
            .is_some_and(|a| a.is_active() && !a.destroy_pending);
        let place = preloaded_place
            .copied()
            .or_else(|| batch.get::<Place>())
            .unwrap_or_default();
        let creature = batch.get::<CreatureData>();
        let model = batch.get::<ModelState>();
        let orders = batch.get::<Orders>();
        let effects = batch.get::<Effects>();
        let abilities = batch.get::<Abilities>();
        let holdings = batch.get::<Holdings>();

        let health = ecs::get_creature_property(id, property::HEALTH).unwrap_or_default();
        let energy = ecs::get_creature_property(id, property::MANA_STAMINA).unwrap_or_default();
        let dexterity = ecs::get_creature_property(id, property::DEXTERITY).map_or(0.0, |p| p.total);
        let dead = (health.current as i32) <= 0;

        let appearance = model.map_or(0, |m| m.appearance);
        let combat_speed = ecs::m2da_float(table::APPEARANCE, "Game_CbtSpeed", appearance, "")
            .filter(|&v| v.is_finite() && v > 0.0)
            .unwrap_or(4.66);

        let mut upkeep = 0.0_f32;
        let mut disabled = false;
        let mut disabled_remaining_secs = 0.0_f32;
        let mut movement_effects = MovementEffectValues::default();
        if let Some(ref effs) = effects {
            for e in effs.valid() {
                if e.kind == effect::UPKEEP {
                    upkeep -= e.script.0.floats.first().copied().unwrap_or(0.0);
                } else if HOLDING_EFFECT_TYPES.contains(&e.kind) {
                    disabled = true;
                    if let Some(rem_ms) = e.remaining_ms() {
                        disabled_remaining_secs = disabled_remaining_secs.max(rem_ms as f32 / 1000.0);
                    }
                } else if e.kind == effect::MOVEMENT_RATE {
                    if let Some(&potency) = e.engine.0.floats.get(1) {
                        movement_effects.rates.push(potency);
                    }
                } else if e.kind == effect::MOVEMENT_RATE_DEBUFF
                    && let Some(&potency) = e.engine.0.floats.get(1)
                {
                    movement_effects.debuffs.push(potency);
                }
            }
        }

        let running_cooldowns = abilities.as_ref().map_or_default(|ab| {
            ab.cooldowns
                .entries
                .iter()
                .filter(|e| e.is_running())
                .map(|e| RunningCooldownInfo {
                    ability: e.ability,
                    item_tag: e.tag.clone(),
                    remaining: e.left,
                    total: e.duration.max(e.left),
                })
                .collect()
        });

        let tactics_rank = abilities
            .as_ref()
            .map_or(0, |ab| skill_ranks(ab, &ability::COMBAT_TACTICS_RANKS));
        let survival_rank = abilities
            .as_ref()
            .map_or(0, |ab| skill_ranks(ab, &ability::SURVIVAL_RANKS));

        let current_command = orders.as_ref().map_or(0, Orders::current_kind);
        let command_queue_len = orders.as_ref().map_or(0, |o| o.commands.len());

        let is_hero = id != 0 && id == self.hero;
        let in_party = self.party.in_party(id);
        let hostile = known_hostile.unwrap_or_else(|| !in_party && self.hero != 0 && combat::is_hostile(self.hero, id));
        let (attack_cost_ms, has_staff) =
            compute_attack_cost_ms(id, in_party && !is_hero, holdings.as_ref(), abilities.as_ref());
        let own_mode_ability = if current_command == command::EXECUTE_EFFECT {
            detect_own_mode(id, creature.as_ref(), effects.as_ref())
        } else {
            None
        };

        CreatureSnapshot {
            id,
            name: obj.display_name(ecs::talk_string),
            tag: obj.tag.clone(),
            hero: is_hero,
            in_party,
            exists: true,
            active,
            dead,
            hostile,
            in_combat: creature.as_ref().is_some_and(CreatureData::is_in_combat),
            rank: creature.as_ref().map_or(2, |c| c.profile.rank),
            dexterity,
            combat_speed,
            health_current: health.current,
            health_total: health.total.max(1.0),
            energy_current: energy.current,
            energy_total: energy.total,
            energy_reserved: upkeep.max(0.0),
            is_mage: is_mage(id),
            tactics_rank,
            survival_rank,
            position: place.position,
            moving: creature.as_ref().is_some_and(CreatureData::is_moving),
            current_command,
            command_queue_len,
            attack_target: creature.as_ref().and_then(|c| c.combat.attack_target),
            disabled,
            disabled_remaining_secs,
            movement_effects,
            running_cooldowns,
            conjure_held: self.clocks.is_conjure_held(id),
            attack_cost_ms,
            has_staff,
            own_mode_ability,
        }
    }
}

/// Lists all creatures in the same area as `reference`, returning `(object_id, entity_bits, Object, Place)`.
pub fn creatures_in_area(reference: u32) -> Vec<(u32, u64, Object, Place)> {
    let Some(ref_place) = ecs::object_component::<Place>(reference) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entity in ecs::query(&[Object::TYPE_PATH, Place::TYPE_PATH], &[]) {
        let batch = ecs::ComponentBatch::read(entity, &[Place::TYPE_PATH, Object::TYPE_PATH]);
        let Some(place) = batch.get::<Place>() else {
            continue;
        };
        if place.area != ref_place.area {
            continue;
        }
        let Some(obj) = batch.get::<Object>() else {
            continue;
        };
        if obj.is_creature() {
            out.push((obj.id, entity, obj, place));
        }
    }
    out
}

pub fn distance_2d(a: Vec3, b: Vec3) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

pub fn object_tag(id: u32) -> Option<String> {
    ecs::object_component::<Object>(id).map(|o| o.tag)
}

pub fn creature_name(id: u32) -> String {
    ecs::object_component::<Object>(id).map_or_default(|o| o.display_name(ecs::talk_string))
}

fn is_mage(id: u32) -> bool {
    let current = ecs::get_creature_property(id, property::CURRENT_CLASS).map_or(0, |p| p.total.round() as i32);
    let base = ecs::m2da_int(table::RULES_CLASSES, "BaseClass", current, "").unwrap_or(0);
    (if base != 0 { base } else { current }) == class::WIZARD
}

fn skill_ranks(abilities: &Abilities, chain: &[i32; 4]) -> i32 {
    for rank in (1..=4).rev() {
        if abilities.holds(chain[rank - 1]) {
            return rank as i32;
        }
    }
    0
}

fn missing_snapshot(id: u32) -> CreatureSnapshot {
    CreatureSnapshot {
        id,
        dead: true,
        dexterity: 10.0,
        combat_speed: 4.66,
        health_total: 1.0,
        energy_total: 1.0,
        ..CreatureSnapshot::default()
    }
}

/// Cached 2DA metadata from `properties.gda` and `cla_data.gda` so character sheet hover never re-scans tables.
#[derive(Default)]
pub struct SheetTableCache {
    loaded: bool,
    properties: Vec<PropertyRowMeta>,
    classes: Vec<ClassRowMeta>,
}

struct PropertyRowMeta {
    id: i32,
    label: String,
    precision: i32,
    ui_mapping: i32,
}

struct ClassRowMeta {
    id: i32,
    name: String,
    starting_ability: i32,
    icon: String,
}

const CORE_FALLBACK_PROPS: [(i32, &str, i32, i32); 20] = [
    (property::STRENGTH, "Strength", 0, 0),
    (property::DEXTERITY, "Dexterity", 0, 0),
    (property::WILLPOWER, "Willpower", 0, 0),
    (property::MAGIC, "Magic", 0, 0),
    (property::CUNNING, "Cunning", 0, 0),
    (property::CONSTITUTION, "Constitution", 0, 0),
    (property::HEALTH, "Health", 0, 0),
    (property::MANA_STAMINA, "Mana Stamina", 0, 0),
    (property::ATTACK, "Attack", 0, 0),
    (property::DEFENSE, "Defense", 0, 0),
    (property::ARMOR, "Armor", 0, 0),
    (property::SPELLPOWER, "Spellpower", 0, 0),
    (property::LEVEL, "Level", 0, 0),
    (property::MELEE_CRIT_CHANCE, "Critical Chance", 2, 0),
    (property::RANGED_CRIT_CHANCE, "Ranged Critical Chance", 2, 0),
    (
        property::MENTAL_RESISTANCE,
        "Mental Resistance",
        0,
        property::ui_mapping::RAW_RESISTANCE,
    ),
    (
        property::PHYSICAL_RESISTANCE,
        "Physical Resistance",
        0,
        property::ui_mapping::RAW_RESISTANCE,
    ),
    (property::OFFHAND_DAMAGE, "Damage (offhand)", 1, 0),
    (property::MAINHAND_DAMAGE, "Damage (main hand)", 1, 0),
    (property::ARMOR_PENETRATION, "Armor Penetration", 0, 0),
];

impl SheetTableCache {
    fn ensure_loaded(&mut self) {
        if self.loaded {
            return;
        }
        let prop_rows = ecs::m2da_row_ids(table::PROPERTIES);
        for row in prop_rows {
            let name_ref = ecs::m2da_int(table::PROPERTIES, "NameStrID", row, "");
            let stat_name = ecs::m2da_string(table::PROPERTIES, "Stat", row, "");
            if name_ref.is_none() && stat_name.is_none() {
                continue;
            }
            let label = name_ref
                .and_then(|r| u32::try_from(r).ok())
                .filter(|&r| r > 0)
                .and_then(ecs::talk_string)
                .filter(|s| !s.is_empty())
                .or(stat_name)
                .unwrap_or_default();
            if label.is_empty() {
                continue;
            }
            self.properties.push(PropertyRowMeta {
                id: row,
                label,
                precision: ecs::m2da_int(table::PROPERTIES, "Precision", row, "").unwrap_or(0),
                ui_mapping: ecs::m2da_int(table::PROPERTIES, "UIMapping", row, "").unwrap_or(0),
            });
        }

        let class_rows = ecs::m2da_row_ids(table::RULES_CLASSES);
        for row in class_rows {
            let name_ref = ecs::m2da_int(table::RULES_CLASSES, "NameStrRef", row, "");
            let fallback_label = ecs::m2da_string(table::RULES_CLASSES, "Label", row, "");
            if name_ref.is_none() && fallback_label.is_none() {
                continue;
            }
            let name = name_ref
                .and_then(|r| u32::try_from(r).ok())
                .filter(|&r| r > 0)
                .and_then(ecs::talk_string)
                .filter(|s| !s.is_empty())
                .or(fallback_label)
                .unwrap_or_default();
            let starting_ability = ecs::m2da_int(table::RULES_CLASSES, "StartingAbility1", row, "").unwrap_or(0);
            let icon = ecs::m2da_string(table::RULES_CLASSES, "Icon", row, "").unwrap_or_default();
            if !name.is_empty() || starting_ability > 0 {
                self.classes.push(ClassRowMeta {
                    id: row,
                    name,
                    starting_ability,
                    icon,
                });
            }
        }
        // Only lock in the cache once 2DA tables are actually populated.
        if !self.properties.is_empty() || !self.classes.is_empty() {
            self.loaded = true;
        }
    }

    /// Reads a creature's dynamic character sheet directly from reflected ECS + 2DA tables.
    pub fn read_creature_sheet(&mut self, id: u32) -> Option<CreatureSheetFacts> {
        let entity = ecs::entity_from_object(id)?;
        let obj = ecs::component::<Object>(entity)?;
        self.ensure_loaded();

        let name = obj.display_name(ecs::talk_string);
        let mage = is_mage(id);
        let level = ecs::get_creature_property(id, property::LEVEL).map_or(1, |p| p.total.round().max(1.0) as i32);
        let rank = ecs::component::<CreatureData>(entity).map_or(2, |c| c.profile.rank);

        let abilities = ecs::component::<Abilities>(entity);
        let mut classes = Vec::new();
        if let Some(ref ab) = abilities {
            for cls in &self.classes {
                if cls.starting_ability > 0 && ab.holds(cls.starting_ability) && !cls.name.is_empty() {
                    classes.push((cls.name.clone(), cls.icon.clone()));
                }
            }
        }
        if classes.is_empty() {
            let cur = ecs::get_creature_property(id, property::CURRENT_CLASS).map_or(0, |p| p.total.round() as i32);
            if let Some(cls) = self.classes.iter().find(|c| c.id == cur && !c.name.is_empty()) {
                classes.push((cls.name.clone(), cls.icon.clone()));
            }
        }

        let mut properties: Vec<SheetPropertyValue> = self
            .properties
            .iter()
            .map(|meta| {
                let vals = ecs::get_creature_property(id, meta.id).unwrap_or_default();
                SheetPropertyValue {
                    id: meta.id,
                    label: meta.label.clone(),
                    precision: meta.precision,
                    ui_mapping: meta.ui_mapping,
                    total: vals.total,
                    modifier: vals.modifier,
                    current: vals.current,
                }
            })
            .collect();

        for &(prop_id, fallback_label, precision, ui_mapping) in &CORE_FALLBACK_PROPS {
            if !properties.iter().any(|p| p.id == prop_id) {
                let vals = ecs::get_creature_property(id, prop_id).unwrap_or_default();
                properties.push(SheetPropertyValue {
                    id: prop_id,
                    label: fallback_label.to_owned(),
                    precision,
                    ui_mapping,
                    total: vals.total,
                    modifier: vals.modifier,
                    current: vals.current,
                });
            }
        }

        let energy_word = ecs::talk_string(if mage { 325_563 } else { 325_562 })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| if mage { "Mana" } else { "Stamina" }.to_owned());
        let crit_word = ecs::m2da_int(table::ITEMSTATDEFINES, "NameStrRef", 5, "")
            .and_then(|r| u32::try_from(r).ok())
            .filter(|&r| r > 0)
            .and_then(ecs::talk_string)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Critical chance".to_owned());
        let penetration_word = ecs::m2da_int(table::ITEMSTATDEFINES, "NameStrRef", 6, "")
            .and_then(|r| u32::try_from(r).ok())
            .filter(|&r| r > 0)
            .and_then(ecs::talk_string)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Armor penetration".to_owned());

        let holdings = ecs::component::<Holdings>(entity);
        let main_hand_kind = classify_weapon_kind(equipped_base_item(holdings.as_ref(), 0));
        let off_hand_kind = classify_weapon_kind(equipped_base_item(holdings.as_ref(), 1));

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
            main_hand_kind,
            off_hand_kind,
        })
    }
}

fn equipped_base_item(holdings: Option<&Holdings>, slot: i32) -> Option<i32> {
    let item_id = holdings?.equipped.get(&slot).copied()?;
    if item_id == 0 || item_id == u32::MAX {
        return None;
    }
    ecs::object_component::<ItemData>(item_id).map(|item| item.base_item)
}

fn classify_weapon_kind(base_type: Option<i32>) -> WeaponKind {
    let Some(base) = base_type else {
        return WeaponKind::None;
    };
    match ecs::m2da_int(table::ITEMS, "Type", base, "").unwrap_or(0) {
        2 => WeaponKind::Melee,
        5 => WeaponKind::Magic,
        6 => WeaponKind::Ranged,
        _ => WeaponKind::None,
    }
}

/// Computes `(attack_cost_ms, has_staff)` from equipped weapons, armor, and properties using
/// `DAOTurnBased`'s exact `SwingSeconds` / `ShotSeconds` formulas (`Gate.cpp:705-777`).
fn compute_attack_cost_ms(
    id: u32,
    is_follower: bool,
    holdings: Option<&Holdings>,
    abilities: Option<&Abilities>,
) -> (i32, bool) {
    const BASE_ITEM_STAFF: i32 = 16;
    const BASE_ITEM_ARMOR_HEAVY: i32 = 11;
    const BASE_ITEM_ARMOR_MASSIVE: i32 = 12;
    const BASE_ITEM_ARMOR_SUPERMASSIVE: i32 = 22;
    const ABILITY_MASTER_ARCHER: i32 = 35;

    let main_base = equipped_base_item(holdings, 0);
    let has_staff = main_base == Some(BASE_ITEM_STAFF);
    let Some(base) = main_base else {
        return (0, false);
    };

    let item_type = ecs::m2da_int(table::ITEMS, "Type", base, "").unwrap_or(0);
    let is_ranged = matches!(item_type, 5 | 6)
        || ecs::m2da_float(table::ITEMS, "Range", base, "").is_some_and(|r| r > 0.0 && r < 1000.0);

    if is_ranged {
        let chest_base = equipped_base_item(holdings, 4);
        let heavy = chest_base == Some(BASE_ITEM_ARMOR_HEAVY);
        let massive = matches!(chest_base, Some(BASE_ITEM_ARMOR_MASSIVE | BASE_ITEM_ARMOR_SUPERMASSIVE));
        let master_archer = abilities.is_some_and(|ab| ab.holds(ABILITY_MASTER_ARCHER));
        let aim_speed = ecs::get_creature_property(id, property::RANGED_AIM_SPEED).map_or(0.0, |p| p.total);
        let aim_delay = ecs::m2da_float(table::ITEMSTATS, "BaseAimDelay", base, "").unwrap_or(0.0);
        let secs = shot_seconds(
            has_staff,
            heavy,
            massive,
            master_archer,
            is_follower,
            aim_speed,
            aim_delay,
        );
        return ((secs * 1000.0).round() as i32, has_staff);
    }

    let off_base = equipped_base_item(holdings, 1);
    let style = if ecs::m2da_int(table::ITEMS, "EquippableSlots", base, "").unwrap_or(0) == 1 {
        WeaponStyle::TwoHanded
    } else if off_base.is_some_and(|b| ecs::m2da_int(table::ITEMS, "Type", b, "").unwrap_or(0) == 2) {
        WeaponStyle::Dual
    } else {
        WeaponStyle::Single
    };
    let weapon_speed = ecs::m2da_float(table::ITEMSTATS, "dspeed", base, "").unwrap_or(0.0);
    let speed_mod = ecs::get_creature_property(id, property::ATTACK_SPEED_MODIFIER).map_or(1.0, |p| p.total);
    let secs = swing_seconds(style, weapon_speed, speed_mod);
    let ms = if secs > 0.0 { (secs * 1000.0).round() as i32 } else { 0 };
    (ms, has_staff)
}

/// Exact 4-part `DAOTurnBased::OwnModeAtItsCommand` check (`Rules.cpp:510`):
/// an active sustained modal ability on `id` whose effect has `creator == id`, `modeOn`,
/// `effects.gda` `Animation != 0`, and `abi_base.gda` `CostUpkeep > 0.0` (e.g. Captivating Song,
/// Feign Death, Tentacle Ward).
fn detect_own_mode(id: u32, creature: Option<&CreatureData>, effects: Option<&Effects>) -> Option<i32> {
    let creature = creature?;
    if creature.modal.is_empty() {
        return None;
    }
    let effects = effects?;
    for e in effects.valid() {
        if e.creator == id
            && e.ability > 0
            && creature.modal.contains(&e.ability)
            && ecs::m2da_int(table::EFFECTS, "Animation", e.kind, "").unwrap_or(0) != 0
            && ecs::m2da_float(table::ABILITIES, "CostUpkeep", e.ability, "").unwrap_or(0.0) > 0.0
        {
            return Some(e.ability);
        }
    }
    None
}
