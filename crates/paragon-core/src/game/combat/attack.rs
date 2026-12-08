//! The attack command, the scripts' side (milestone S5; DAOLib dev/COMBAT.md, "The attack command", read in the exe):
//! one `CommandAttack` is one swing. The engine does not resolve the blow: once the attacker is in reach and facing its
//! target it runs `EVENT_TYPE_COMMAND_PENDING` at once on the attacker's script, where `rules_core`
//! (`Combat_HandleCommandAttack`) rolls each hand and hands the results back with `SetAttackResult` (691), the swing's
//! time with `SetAttackDuration` (353). The swing played, its impact sends the attacker `EVENT_TYPE_ATTACK_IMPACT` per
//! hand, whose handler fetches the damage with `GetAttackImpactDamageEffect` (695) and applies it. The host walks,
//! turns and plays the swing ([`attack_pending`](crate::game::combat::attack::swing::attack_pending) and
//! [`attack_impact`](crate::game::combat::attack::swing::attack_impact) are its calls); the records are kept here.

pub mod attack_record;
pub mod combat_anim_table;
#[cfg(test)]
mod contract_tests;
pub mod deathblow_start;
pub mod deathblow_sync_position;
pub mod line_of_sight;
pub mod reach;
pub mod swing;
pub mod swing_row;
#[cfg(test)]
pub(crate) mod tests_support;
pub mod turn_toward;

/// script.ldf's `COMBAT_RESULT_*` constants used by the engine's swing, projectile and deathblow rules.
pub const RESULT_HIT: i32 = 1;
pub const RESULT_CRITICAL: i32 = 2;
pub const RESULT_MISS: i32 = 3;
pub const RESULT_DEATHBLOW: i32 = 4;
pub const RESULT_BACKSTAB: i32 = 9;

/// script.ldf's `COMMAND_FAILED` and `COMMAND_FAILED_TARGET_DESTROYED`.
pub const FAILED: i32 = -1;
pub const TARGET_DESTROYED: i32 = -7;
