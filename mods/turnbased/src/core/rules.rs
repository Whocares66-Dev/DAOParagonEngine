//! Exact `DAOTurnBased` gameplay rules, initiative RNG, tactics budgets, and action costs.

use paragon_mod_sdk::{AbilityInfo, ability};

use crate::core::types::MovementEffectValues;

/// Base turn duration in milliseconds (`4.0 s`).
pub const BASE_TURN_MS: i32 = 4000;
/// Free repositioning allowance each turn before movement spends bar time (`1.0 m`).
pub const FREE_STEP_METERS: f32 = 1.0;
/// Default humanoid combat run pace in meters per second (`4.66 m/s`).
pub const DEFAULT_PACE_MPS: f32 = 4.66;
/// Time cost to interact with a placeable/object (`0.5 s`).
pub const OBJECT_ACTION_MS: i32 = 500;
/// Radius around party for starting combat (`50.0 m`).
pub const COMBAT_RADIUS_M: f32 = 50.0;
/// Radius around active combat for additional hostiles to join (`30.0 m`).
pub const JOIN_RADIUS_M: f32 = 30.0;
/// Safety timeout in real seconds for an AI fighter whose scripts stall.
pub const AI_SAFETY_TIMEOUT_SECS: f32 = 10.0;
/// Safety timeout in real seconds for a player executing command that never finishes.
pub const PLAYER_EXEC_SAFETY_SECS: f32 = 12.0;

/// Fight speed choices matching `DAOTurnBased`.
pub const SPEED_LABELS: [&str; 5] = ["0.5x", "1x", "1.5x", "2x", "3x"];
pub const SPEED_VALUES: [f32; 5] = [0.5, 1.0, 1.5, 2.0, 3.0];

/// Damage scale choices matching `DAOTurnBased`.
pub const DAMAGE_LABELS: [&str; 5] = ["1x", "1.25x", "1.5x", "2x", "3x"];
pub const DAMAGE_VALUES: [f32; 5] = [1.0, 1.25, 1.5, 2.0, 3.0];

/// Enemy Combat Tactics ranks by DAO creature rank (`Critter..=EliteBoss`).
const ENEMY_TACTICS_BY_RANK: [i32; 5] = [0, 0, 2, 4, 6];

/// Deterministic `SplitMix64` PRNG for reproducible initiative rolls.
#[derive(Clone, Copy, Debug)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn roll_d20(&mut self) -> i32 {
        (self.next_u64() % 20) as i32 + 1
    }
}

/// Initiative roll: `d20 + floor((dex - 10) * 0.25) + floor(clamp(survival, 0, 4) * 2.0)`.
pub fn roll_initiative(rng: &mut SplitMix64, dexterity: f32, survival_rank: i32) -> i32 {
    let d20 = rng.roll_d20();
    let dex_mod = ((dexterity - 10.0) * 0.25).floor() as i32;
    let surv_mod = survival_rank.clamp(0, 4) * 2;
    d20 + dex_mod + surv_mod
}

/// Effective Tactics rank for turn-budget calculation (party uses real Combat Tactics skill
/// `0..=4`; enemies scale by rank `Critter..EliteBoss`).
pub fn effective_tactics_rank(in_party: bool, skill_rank: i32, creature_rank: i32) -> i32 {
    if in_party {
        skill_rank.clamp(0, 4)
    } else {
        let idx = (creature_rank - 1).clamp(0, 4) as usize;
        ENEMY_TACTICS_BY_RANK[idx]
    }
}

/// Extra time added to the 4.0 s base turn by Combat Tactics (`500 ms * (rank / 2)`).
pub const fn tactics_bonus_ms(rank: i32) -> i32 {
    let r = if rank < 0 { 0 } else { rank };
    500 * (r / 2)
}

/// Maximum unused time carried into the next turn (`1000 ms + 500 ms * ((rank + 1) / 2)`).
pub const fn rollover_cap_ms(rank: i32) -> i32 {
    let r = if rank < 0 { 0 } else { rank };
    1000 + 500 * ((r + 1) / 2)
}

/// Base budget for a turn before adding rollover (`4000 ms + tactics_bonus_ms(rank)`).
pub const fn base_turn_budget_ms(rank: i32) -> i32 {
    BASE_TURN_MS + tactics_bonus_ms(rank)
}

/// Combined movement speed multiplier from active `EFFECT_TYPE_MOVEMENT_RATE` (9) and
/// `EFFECT_TYPE_MOVEMENT_RATE_DEBUFF` (11) effects (exact DAO engine product, ignoring 0/NaN).
pub fn movement_rate_multiplier(effects: &MovementEffectValues) -> f32 {
    let mut prod = 1.0_f32;
    for &v in effects.rates.iter().chain(effects.debuffs.iter()) {
        if v.is_finite() && v > 0.01 {
            prod *= v;
        }
    }
    prod.clamp(0.15, 4.0)
}

/// Effective walking pace in meters/second for a fighter.
pub fn effective_pace_mps(appearance_speed: f32, effects: &MovementEffectValues) -> f32 {
    let base = if appearance_speed.is_finite() && appearance_speed > 0.5 {
        appearance_speed
    } else {
        DEFAULT_PACE_MPS
    };
    (base * movement_rate_multiplier(effects)).max(0.5)
}

/// Time cost in milliseconds to walk `distance_m` given remaining `free_step_m` and `pace_mps`.
pub fn walk_cost_ms(distance_m: f32, free_step_m: f32, pace_mps: f32) -> i32 {
    let paid_m = (distance_m - free_step_m.max(0.0)).max(0.0);
    if paid_m <= 0.001 {
        return 0;
    }
    let pace = pace_mps.max(0.5);
    ((paid_m / pace) * 1000.0).round() as i32
}

/// Time cost in milliseconds for a plain weapon attack (melee vs ranged).
pub const fn attack_cost_ms(ranged: bool) -> i32 {
    if ranged { 2200 } else { 1800 }
}

/// Time cost in milliseconds for using an ability based on `abi_base` metadata.
pub fn ability_cost_ms(info: &AbilityInfo) -> i32 {
    // Toggling an already-active sustained modal OFF is free.
    if info.is_sustained && info.is_modal_active {
        return 0;
    }
    // Item ability (poultice, salve, grenade): 1.5 s.
    if info.ability_type == ability::ITEM {
        return 1500;
    }
    // Sustained activation: 1.0 s.
    if info.is_sustained {
        return 1000;
    }
    // Spells with conjure loops take ~1.0s per conjure loop + 1.0s cast.
    if info.conjure_anim != 0 && info.conjure_loops > 0 {
        let loops = info.conjure_loops.clamp(1, 6);
        return loops * 1000 + 1000;
    }
    // Instant talent/spell.
    1600
}

/// Resolves a fight speed multiplier from a choice index.
pub fn speed_multiplier(index: usize) -> f32 {
    SPEED_VALUES.get(index).copied().unwrap_or(1.0)
}

/// Resolves a damage scale multiplier from a choice index.
pub fn damage_multiplier(index: usize) -> f32 {
    DAMAGE_VALUES.get(index).copied().unwrap_or(1.0)
}
