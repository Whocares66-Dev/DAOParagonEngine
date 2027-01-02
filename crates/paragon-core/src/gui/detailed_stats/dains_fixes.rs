//! Isolated compatibility helpers for **Dain's Fixes** (`m2da_dfopts.gda`, M2DA table `453_215_378`).
//!
//! Most Dain's Fixes changes (GDA overrides in `abi_base`, `properties`, `passive_abilities`, `item_sets`, `itemprps`,
//! plus modded `.ncs` ability scripts and `EVENT_TYPE_ITEM_ONHIT` coating/poison fixes via `iohmanager.ncs`) are
//! discovered **automatically** by our generic GDA readers and sandbox prober (`probe.rs`).
//!
//! This module exists strictly for the small set of Dain's Fixes options implemented in non-cast engine event hooks
//! (`EVENT_TYPE_COMMAND_PENDING`, `EVENT_TYPE_EQUIP`, `EVENT_TYPE_ATTACK_IMPACT`, `EVENT_TYPE_DAMAGED`) that a
//! single-cast sandbox probe cannot observe directly. Every check is a no-op (`false`) when `m2da_dfopts` is absent.

use crate::world::game::Data;

/// M2DA table ID registered by `0. Core/DF Options/m2da_dfopts.gda` (`dfopts_*.gda`).
pub(crate) const TABLE_DFOPTS: i32 = 453_215_378;

/// `dfopts_evasion.gda`: "Remove Evasion dodge" (`2. Tweaks/Evasion can't interrupt attacks`).
pub(crate) const OPT_EVASION_NO_INTERRUPT: i32 = 5;
/// `dfopts_displaydmg.gda`: `1 = True damage in inventory, 2 = DPS` (`3. Quality of Life/True display damage`).
pub(crate) const OPT_TRUE_DISPLAY_DAMAGE: i32 = 7;
/// `dfopts_dwe.gda`: "Dual Weapon Expert" (`1. Fixes/Dual Weapon Expert`, `1 = scaling duration`, `2 = fixed 5s`).
pub(crate) const OPT_DUAL_WEAPON_EXPERT_FIX: i32 = 29;
/// `dfopts_crushingprison.gda`: "Crushing Prison disables bosses" (`2. Tweaks/Crushing Prison disables bosses`).
pub(crate) const OPT_CRUSHING_PRISON_BOSSES: i32 = 64;
/// `dfopts_dualstrikingnerf.gda`: "Dual Striking reduces animation speed" (`2. Tweaks/Dual Striking reduces anim speed`).
pub(crate) const OPT_DUAL_STRIKING_ANIM_SPEED: i32 = 66;

/// Returns the integer `Enabled` value of a Dain's Fixes option row in `dfopts_*.gda`, or `0` when Dain's Fixes (or
/// that module) is not installed.
fn option_value(tables: &dyn Data, option_id: i32) -> i32 {
    tables.m2da_int(TABLE_DFOPTS, "Enabled", option_id, "").unwrap_or(0)
}

/// Returns `true` when Dain's Fixes boolean option `option_id` is enabled (`Enabled != 0`, matching Dain's Fixes'
/// `JZ` truthiness checks in `crushing_prison.ncs` / `df_event_cmdpending.ncs`).
fn option_enabled(tables: &dyn Data, option_id: i32) -> bool {
    option_value(tables, option_id) != 0
}

/// `2. Tweaks/Crushing Prison disables bosses` (`dfopts` 64): Crushing Prison's paralysis also affects bosses.
pub(crate) fn crushing_prison_disables_bosses(tables: &dyn Data) -> bool {
    option_enabled(tables, OPT_CRUSHING_PRISON_BOSSES)
}

/// `2. Tweaks/Evasion can't interrupt attacks` (`dfopts` 5): removes Evasion's animation-interrupting dodge roll.
pub(crate) fn evasion_no_interrupt(tables: &dyn Data) -> bool {
    option_enabled(tables, OPT_EVASION_NO_INTERRUPT)
}

/// `2. Tweaks/Dual Striking reduces anim speed` (`dfopts` 66): Dual Striking multiplies swing duration by `1.5x`
/// (`-33.3%` attack speed), or `1.25x` (`-20%`) with Dual-Weapon Mastery (`df_event_cmdpending.ncs`).
pub(crate) fn dual_striking_reduces_anim_speed(tables: &dyn Data) -> bool {
    option_enabled(tables, OPT_DUAL_STRIKING_ANIM_SPEED)
}

/// `1. Fixes/Dual Weapon Expert` (`dfopts` 29): returns `0` when absent/disabled (vanilla `7` dmg / `5s`), `2` for
/// `7 + Level` over fixed `5s`, or any other non-zero value for `7 + Level` over `Max(5, 2 + Level / 5)`
/// (`df_event_damaged.ncs`).
pub(crate) fn dual_weapon_expert_fix_mode(tables: &dyn Data) -> i32 {
    option_value(tables, OPT_DUAL_WEAPON_EXPERT_FIX)
}

/// `3. Quality of Life/True display damage` (`dfopts` 7): replaces DAO's speed-adjusted character-sheet weapon damage
/// with true damage (`1`) or DPS (`2`) (matching `equipmanager.ncs`'s explicit `== 1` / `== 2` checks), so a
/// discrepancy against vanilla's speed-adjusted formula is not `"Weapon speed"`.
pub(crate) fn true_display_damage_enabled(tables: &dyn Data) -> bool {
    matches!(option_value(tables, OPT_TRUE_DISPLAY_DAMAGE), 1 | 2)
}
