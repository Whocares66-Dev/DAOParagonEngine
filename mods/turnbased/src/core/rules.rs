//! Exact `DAOTurnBased` gameplay rules, initiative RNG, tactics budgets, weapon/ability costs,
//! and command/condition classifications.

use paragon_mod_sdk::{AbilityInfo, ability, command, effect};

use crate::core::types::MovementEffectValues;

/// Base turn duration in milliseconds (`4.0 s`).
pub const BASE_TURN_MS: i32 = 4000;
/// Free repositioning allowance each turn before movement spends bar time (`1.0 m`).
pub const FREE_STEP_METERS: f32 = 1.0;
/// Default humanoid combat run pace in meters per second (`4.66 m/s`).
pub const DEFAULT_PACE_MPS: f32 = 4.66;
/// Time cost to interact with a placeable/object (`0.5 s`).
pub const OBJECT_ACTION_MS: i32 = 500;
/// Time cost for an item ability (poultice, salve, grenade: `DAOTurnBased` `1.2 s`).
pub const ITEM_ACTION_MS: i32 = 1200;
/// Time cost for an archery talent (`flags & 1 != 0`: `DAOTurnBased` `3.83 s`).
pub const ARCHERY_ABILITY_MS: i32 = 3830;
/// Default time cost for an instant talent/spell without conjure loops (`1.5 s`).
pub const INSTANT_ABILITY_MS: i32 = 1500;
/// Step granularity for advancing an action's own `ExecuteEffect` (e.g. Flame Blast cone, Ogre Grab).
pub const OWN_EFFECT_STEP_MS: u32 = 250;
/// Settle window after a command ends (`DAOTurnBased` `settleMs = 400 ms`).
pub const SETTLE_SECS: f32 = 0.40;
/// Radius around party for starting combat (`50.0 m`).
pub const COMBAT_RADIUS_M: f32 = 50.0;
/// Radius around active combat for additional hostiles to join (`30.0 m`).
pub const JOIN_RADIUS_M: f32 = 30.0;
/// AI think timeout before passing with rollover (`DAOTurnBased` `aiThinkMs = 1500 ms`).
pub const AI_THINK_SECS: f32 = 1.5;
/// AI follow-up think window after completing an action (`DAOTurnBased` `aiFollowUpMs = 500 ms`).
pub const AI_FOLLOW_UP_SECS: f32 = 0.5;
/// Safety timeout in wall seconds for an AI executing a single stuck action (`DAOTurnBased` `maxActionMs = 12000`).
pub const AI_MAX_ACTION_SECS: f32 = 12.0;
/// Safety timeout in wall seconds for an AI turn overall (`DAOTurnBased` `maxTurnMs = 30000`).
pub const AI_MAX_TURN_SECS: f32 = 30.0;

/// Effect types that incapacitate a fighter and are managed in turn-based clock time.
pub const HOLDING_EFFECT_TYPES: [i32; 5] = [
    effect::STUN,
    effect::PARALYZE,
    effect::SLEEP,
    effect::ROOT,
    effect::KNOCKDOWN,
];

/// DAO `CommandResult` status codes (`paragon-core/src/game/commands.rs`).
pub const CMD_RESULT_SUCCESS: i32 = 1;
pub const CMD_RESULT_CLEARED: i32 = -2;
pub const CMD_RESULT_INVALID_DATA: i32 = -3;
pub const CMD_RESULT_INVALID_PATH: i32 = -4;
pub const CMD_RESULT_NO_SPACE_IN_MELEE_RING: i32 = -5;
pub const CMD_RESULT_NO_LINE_OF_SIGHT: i32 = -6;
pub const CMD_RESULT_PATH_ACTION_REQUIRED: i32 = -9;

/// Fight speed choices matching `DAOTurnBased`.
pub const SPEED_LABELS: [&str; 5] = ["0.5x", "1x", "1.5x", "2x", "3x"];
pub const SPEED_VALUES: [f32; 5] = [0.5, 1.0, 1.5, 2.0, 3.0];

/// Damage scale choices matching `DAOTurnBased`.
pub const DAMAGE_LABELS: [&str; 5] = ["1x", "1.25x", "1.5x", "2x", "3x"];
pub const DAMAGE_VALUES: [f32; 5] = [1.0, 1.25, 1.5, 2.0, 3.0];

/// Enemy Combat Tactics ranks by DAO creature rank (`Critter..=EliteBoss`).
const ENEMY_TACTICS_BY_RANK: [i32; 5] = [0, 0, 2, 4, 6];

/// Humanoid weapon fighting style for exact DAO swing duration calculation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WeaponStyle {
    #[default]
    None,
    Single,
    Dual,
    TwoHanded,
}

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
    ((paid_m / pace) * 1000.0).ceil() as i32
}

/// Exact `DAOTurnBased::SwingSeconds` formula for melee weapons (`Rules.cpp:535`).
pub fn swing_seconds(style: WeaponStyle, weapon_speed: f32, attack_speed_modifier: f32) -> f32 {
    let base = match style {
        WeaponStyle::None | WeaponStyle::Single => 2.0_f32,
        WeaponStyle::Dual => 1.5_f32,
        WeaponStyle::TwoHanded => 2.5_f32,
    };
    let modifier = if attack_speed_modifier.is_finite() && attack_speed_modifier >= 0.5 {
        attack_speed_modifier.min(1.5)
    } else {
        1.0
    };
    let ws = if weapon_speed.is_finite() { weapon_speed } else { 0.0 };
    ((base + ws) * modifier).max(0.0)
}

/// Exact `DAOTurnBased::DrawSeconds` formula for ranged weapons (`Rules.cpp:617`).
pub const fn draw_seconds(
    staff: bool,
    heavy_armor: bool,
    massive_armor: bool,
    master_archer: bool,
    follower: bool,
) -> f32 {
    if staff {
        return 0.3;
    }
    let slowed = massive_armor || (heavy_armor && !master_archer);
    if slowed {
        if follower { 2.0 } else { 2.5 }
    } else if follower {
        0.8
    } else {
        1.5
    }
}

/// Exact `DAOTurnBased::HoldSeconds` formula for ranged weapons (`Rules.cpp:631`).
pub fn hold_seconds(aim_speed: f32, weapon_aim_delay: f32) -> f32 {
    let weapon = if weapon_aim_delay.is_finite() {
        weapon_aim_delay.max(0.0)
    } else {
        0.0
    };
    let aim = if aim_speed.is_finite() { aim_speed } else { 0.0 };
    (aim + weapon).max(0.0)
}

/// Estimated total ranged shot duration in seconds (`draw + hold + loose`).
pub fn shot_seconds(
    staff: bool,
    heavy_armor: bool,
    massive_armor: bool,
    master_archer: bool,
    follower: bool,
    aim_speed: f32,
    weapon_aim_delay: f32,
) -> f32 {
    const LOOSE_SECS: f32 = 0.6;
    draw_seconds(staff, heavy_armor, massive_armor, master_archer, follower)
        + hold_seconds(aim_speed, weapon_aim_delay)
        + LOOSE_SECS
}

/// Exact `DAOTurnBased::ConjureSeconds` formula (`Rules.cpp:594`).
pub fn conjure_seconds(conjure_anim: i32, loops: i32, staff: bool) -> f32 {
    if conjure_anim <= 0 || loops <= 0 {
        return 0.0;
    }
    const BUILDS_UP: i32 = 245;
    const DRAWS_IN: i32 = 244;
    let (start, per_loop) = if conjure_anim == BUILDS_UP {
        if staff { (0.77, 2.70) } else { (0.67, 2.27) }
    } else if conjure_anim == DRAWS_IN {
        (0.47, 3.40)
    } else {
        (0.60, 3.00)
    };
    start + per_loop * loops as f32
}

/// Fallback plain weapon attack cost in milliseconds when per-creature weapon data is absent.
pub const fn attack_cost_ms(ranged: bool) -> i32 {
    if ranged { 2200 } else { 2000 }
}

/// Time cost in milliseconds for using an ability based on `abi_base` metadata (`DAOTurnBased` rules).
///
/// - Sustained abilities (toggling ON or OFF): **free (`0 ms`)**.
/// - Item abilities (poultice, salve, grenade): **`1200 ms`**.
/// - Archery talents (`flags & 1 != 0`): **`3830 ms`**.
/// - Spells with conjure loops: exact `conjure_seconds(anim, loops, has_staff)` + cast animation (`0.8 s`).
/// - Instant talents/spells: **`1500 ms`**.
pub fn ability_cost_ms(info: &AbilityInfo, has_staff: bool) -> i32 {
    if info.is_sustained {
        return 0;
    }
    if info.ability_type == ability::ITEM {
        return ITEM_ACTION_MS;
    }
    if (info.flags & 1) != 0 {
        return ARCHERY_ABILITY_MS;
    }
    if info.conjure_anim > 0 && info.conjure_loops > 0 {
        let loops = info.conjure_loops.clamp(1, 6);
        let conjure = conjure_seconds(info.conjure_anim, loops, has_staff);
        const CAST_ANIM_SECS: f32 = 0.8;
        return ((conjure + CAST_ANIM_SECS) * 1000.0).round() as i32;
    }
    INSTANT_ABILITY_MS
}

/// Whether `status` from `CommandEndedEvent` means the command failed without acting and should
/// refund its bar cost (`DAOTurnBased/src/game/Gate.cpp:1271` `DidNothing`).
pub const fn did_nothing_status(status: i32) -> bool {
    matches!(
        status,
        CMD_RESULT_INVALID_DATA
            | CMD_RESULT_INVALID_PATH
            | CMD_RESULT_NO_SPACE_IN_MELEE_RING
            | CMD_RESULT_NO_LINE_OF_SIGHT
            | CMD_RESULT_PATH_ACTION_REQUIRED
    )
}

/// Whether `cmd_kind` is a non-combat placeable/item interaction costing `OBJECT_ACTION_MS`.
pub const fn uses_object_command(cmd_kind: i32) -> bool {
    matches!(cmd_kind, command::USE_OBJECT | command::INTERACT)
}

/// Whether `cmd_kind` is an engine/story involuntary command (`DAOTurnBased` `CommandKind::Involuntary`).
pub const fn is_involuntary_command(cmd_kind: i32) -> bool {
    matches!(
        cmd_kind,
        0 | command::EXECUTE_EFFECT
            | command::DEATHBLOW
            | command::PLAY_ANIMATION
            | command::JUMP_TO_OBJECT
            | command::JUMP_TO_LOCATION
            | command::START_CONVERSATION
    )
}

/// Resolves a fight speed multiplier from a choice index.
pub fn speed_multiplier(index: usize) -> f32 {
    SPEED_VALUES.get(index).copied().unwrap_or(1.0)
}

/// Resolves a damage scale multiplier from a choice index.
pub fn damage_multiplier(index: usize) -> f32 {
    DAMAGE_VALUES.get(index).copied().unwrap_or(1.0)
}
