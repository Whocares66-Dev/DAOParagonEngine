//! Minimal spatial, faction, table, ability, and animation query helpers for Paragon mods.
//!
//! Plain ECS fields (`Object`, `Place`, `CreatureData`, `Orders`, `Effects`, `Abilities`, `Holdings`,
//! `ScriptState`, etc.) are read directly via Bevy ECS / `host-ecs` reflection instead of custom snapshot structs.

use std::sync::Arc;

use bevy_ecs::resource::Resource;
use paragon_core::game::combat::{attack::reach, hostile_to};
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::World as ParagonWorld;
use paragon_core::world::game::Data;

/// Table IDs matching Dragon Age's `m2da_base.gda`.
pub use paragon_core::tables::{
    TABLE_EFFECTS, TABLE_ITEMS, TABLE_PROPERTIES, abi_base::ID as TABLE_ABILITIES, apr_base::ID as TABLE_APPEARANCE,
    cla_data::ID as TABLE_RULES_CLASSES, itemstatdefines::ID as TABLE_ITEMSTATDEFINES,
    itemstats::ID as TABLE_ITEMSTATS, spellconjuringspeeds::ID as TABLE_SPELL_CONJURE_SPEEDS,
};

/// Effect types frequently inspected by combat mods (`effect_constants_h.nss` / `effects.gda`).
pub use paragon_types::constants::effect::{
    DAZE as EFFECT_TYPE_DAZE, KNOCKDOWN as EFFECT_TYPE_KNOCKDOWN, MOVEMENT_RATE as EFFECT_TYPE_MOVEMENT_RATE,
    MOVEMENT_RATE_DEBUFF as EFFECT_TYPE_MOVEMENT_RATE_DEBUFF, PARALYZE as EFFECT_TYPE_PARALYZE,
    ROOT as EFFECT_TYPE_ROOT, SLEEP as EFFECT_TYPE_SLEEP, STEALTH as EFFECT_TYPE_STEALTH, STUN as EFFECT_TYPE_STUN,
    UPKEEP as EFFECT_TYPE_UPKEEP,
};

/// Host-supplied read-only access to game 2DA tables, animation lengths, and localized talk strings.
pub trait ModTableProvider: Send + Sync {
    fn as_data(&self) -> &dyn Data;
    fn talk_string(&self, strref: u32) -> Option<String>;
    fn worksheet_rows(&self, table: i32) -> Vec<i32> {
        let _ = table;
        Vec::new()
    }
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

    pub fn worksheet_rows(&self, table: i32) -> Vec<i32> {
        self.provider
            .as_deref()
            .map_or_else(Vec::new, |p| p.worksheet_rows(table))
    }
}

/// True if `a` and `b` are hostile to each other by the engine's faction/allegiance rules.
pub fn is_hostile(world: &ParagonWorld, a: u32, b: u32) -> bool {
    hostile_to(world, a, b)
}

/// 2D horizontal distance between two objects in meters (or `f32::INFINITY` if missing).
pub fn distance_between(world: &ParagonWorld, a: u32, b: u32) -> f32 {
    let (Some(pa), Some(pb)) = (world.place(a), world.place(b)) else {
        return f32::INFINITY;
    };
    (pa.position.x - pb.position.x).hypot(pa.position.y - pb.position.y)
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

/// Evaluates melee or ranged approach reach for `attacker` against `target` using raw [`Data`] tables.
pub fn attack_approach_with_data(
    world: &ParagonWorld,
    data: &dyn Data,
    line_of_sight: bool,
    attacker: u32,
    target: u32,
) -> AttackApproach {
    let ranged = paragon_core::game::items::equipment::has_ranged_weapon(world, data, attacker);
    let straight_distance = distance_between(world, attacker, target);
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
        straight_distance <= strike_distance && line_of_sight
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
        line_of_sight,
        strike_distance,
        straight_distance,
        walk_needed,
    }
}

/// Evaluates melee or ranged approach reach for `attacker` against `target`.
pub fn attack_approach(
    world: &ParagonWorld,
    tables: &ModTables,
    line_of_sight: bool,
    attacker: u32,
    target: u32,
) -> AttackApproach {
    let data = tables.data().unwrap_or(&paragon_core::game::NoTables);
    attack_approach_with_data(world, data, line_of_sight, attacker, target)
}

/// Returns the main-hand equipped weapon's base item type (`bitm_base` row), if any.
pub fn main_hand_base_item_type(world: &ParagonWorld, creature: u32) -> Option<i32> {
    let holdings = world.holdings(creature)?;
    let item_id = holdings.equipped.get(&0).copied()?;
    if item_id == OBJECT_INVALID {
        return None;
    }
    world.item(item_id).map(|i| i.base_item)
}

/// Duration in seconds of animation row `anim_id` (`anim_base.gda`) in `creature`'s own animation tree.
pub fn creature_anim_seconds(world: &ParagonWorld, tables: &ModTables, creature: u32, anim_id: i32) -> Option<f32> {
    let appearance = world.model_state(creature)?.appearance;
    let gender = world.creature(creature).map_or(0, |c| c.identity.gender);
    tables
        .data()?
        .animation_length(appearance, gender, anim_id)
        .filter(|&s| s.is_finite() && s > 0.0)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reexported_table_and_effect_constants_match_core_ids() {
        assert_eq!(TABLE_ABILITIES, 1);
        assert_eq!(TABLE_APPEARANCE, 2);
        assert_eq!(TABLE_RULES_CLASSES, 3);
        assert_eq!(TABLE_ITEMSTATDEFINES, 109);
        assert_eq!(TABLE_ITEMSTATS, 110);
        assert_eq!(TABLE_SPELL_CONJURE_SPEEDS, 135);
        assert_eq!(EFFECT_TYPE_PARALYZE, 8);
        assert_eq!(EFFECT_TYPE_KNOCKDOWN, 1014);
    }

    #[test]
    fn ability_info_falls_back_to_no_tables_when_provider_absent() {
        let mut ecs = bevy_ecs::world::World::new();
        let hero = ParagonWorld::install(&mut ecs).hero();
        let world = ParagonWorld::from_ecs(&ecs);
        let info = ability_info_with_data(world, &paragon_core::game::NoTables, hero, 42);
        assert_eq!(
            info,
            AbilityInfo {
                id: 42,
                name: "Ability 42".to_owned(),
                ability_type: 0,
                use_type: 0,
                is_sustained: false,
                is_modal_active: false,
                conjure_anim: 0,
                conjure_loops: 0,
                flags: 0,
            }
        );
    }
}
