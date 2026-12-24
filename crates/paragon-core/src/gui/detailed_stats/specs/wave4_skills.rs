//! Wave 4 structured ability specs: Rogue **Deft Hands** (lockpicking / trap disarming & detection, 4),
//! Rogue **Stealth** (4), and all 8 **Skill** trees (32 ranks: Coercion, Stealing, Trap-Making, Survival, Herbalism,
//! Poison-Making, Combat Training, Combat Tactics).
//!
//! Every constant and formula is audited directly from Dragon Age: Origins' `.ncs` bytecode (`player_core.ncs`,
//! `placeable_core.ncs`, `skill_stealth.ncs`, `rules_core.ncs`, `ability_core.ncs`, `skill_stealing.ncs`,
//! `gen00pt_skills.ncs`) and live GDA tables (`autoscale.gda`, `survival.gda`, `ranges.gda`, `exptable.gda`,
//! `passive_abilities.gda`).

use paragon_types::constants::property::{CUNNING, LEVEL, STRENGTH};

use crate::tables::{exptable, ranges, survival};
use crate::world::game::Data;

use super::super::format::format_num;
use super::SpecBuilder;

const TABLE_CREATURE_RANKS: i32 = 175;
const SURVIVAL_MAX_RANGE_ROW: i32 = 16;

/// Maps a Stealth rank (`1..=4`) to the highest enemy tier evaded and lowest tier that detects it during combat,
/// reading `creature_ranks.gda` (table 175) `nStealthRank` dynamically so modded rank perception tables stay accurate.
fn stealth_perception_summary(tables: &dyn Data, stealth_rank: i32) -> (&'static str, Option<&'static str>) {
    // Vanilla `creature_ranks.gda` rows: 2 = Normal (1), 3 = Lieutenant (2), 4 = Boss (3), 5 = Elite Boss (4).
    let tiers: [(&str, i32); 4] = [
        (
            "Normal",
            tables
                .m2da_int(TABLE_CREATURE_RANKS, "nStealthRank", 2, "")
                .unwrap_or(1),
        ),
        (
            "Lieutenant",
            tables
                .m2da_int(TABLE_CREATURE_RANKS, "nStealthRank", 3, "")
                .unwrap_or(2),
        ),
        (
            "Boss",
            tables
                .m2da_int(TABLE_CREATURE_RANKS, "nStealthRank", 4, "")
                .unwrap_or(3),
        ),
        (
            "Elite Boss",
            tables
                .m2da_int(TABLE_CREATURE_RANKS, "nStealthRank", 5, "")
                .unwrap_or(4),
        ),
    ];
    let mut highest_evaded: Option<&str> = None;
    let mut lowest_detector: Option<&str> = None;
    for (label, perc_rank) in tiers {
        if stealth_rank >= perc_rank {
            highest_evaded = Some(label);
        } else if lowest_detector.is_none() {
            lowest_detector = Some(label);
        }
    }
    let evades = match (highest_evaded, lowest_detector) {
        (Some(_), None) => "All",
        (Some("Normal"), Some(_)) => "Normal",
        (Some("Lieutenant"), Some(_)) => "Up to Lieutenant",
        (Some("Boss"), Some(_)) => "Up to Boss",
        (Some(other), Some(_)) => other,
        (None, _) => "None",
    };
    let detected = match lowest_detector {
        Some("Elite Boss") => Some("Elite Boss"),
        Some("Boss") => Some("Boss+"),
        Some("Lieutenant") => Some("Lieutenant+"),
        Some("Normal") => Some("Normal+"),
        other => other,
    };
    (evades, detected)
}

/// Builds a Wave 4 Rogue utility or Skill spec. Returns `true` if `b.ctx.ability` matched a Wave 4 ability.
#[allow(clippy::too_many_lines)]
pub(super) fn build(b: &mut SpecBuilder<'_>) -> bool {
    let ctx = b.ctx;
    let level = ctx.prop_total(LEVEL).floor().max(1.0);
    let cunning = ctx.prop_total(CUNNING);
    let strength = ctx.prop_total(STRENGTH);
    let cun_mod = (cunning - 10.0).max(0.0);
    let str_mod = (strength - 10.0).max(0.0);

    match ctx.ability {
        // =========================================================================
        // ROGUE: DEFT HANDS / LOCKPICKING LINE (4)
        // `player_core.ncs` 0x0000e839..0x0000e943 (Trap Detection Range: 10 + rank)
        // `player_core.ncs` 0x0000f118..0x0000f326 & `placeable_core.ncs` 0x0000b199
        // (Lockpicking / Trap Disarm Score: max(0, Cunning - 10) + 10 * rank)
        // `gen00pt_skills.ncs` 0x000051f8..0x00005312 (Difficulty tiers: 1 / 20 / 40 / 60)
        // =========================================================================
        100_001..=100_004 => {
            let rank = ctx.ability - 100_000;
            let bonus = 10 * rank;
            let score = cun_mod + bonus as f32;
            let total_range = 10 + rank;
            b.good("Lockpicking / disarm", "+10");
            b.sub_plain_formula(
                &crate::i18n::trf("Score at Rank {0}", &[&rank.to_string()]),
                format_num(score),
                &format!("Max(0, Cunning - 10) + {bonus}\n\nLock tiers: 1 / 20 / 40 / 60"),
            );
            b.good("Trap detection range", "+1m");
            b.sub_plain("Total range", format!("{total_range}m"));
            true
        }

        // =========================================================================
        // ROGUE: STEALTH LINE (4)
        // `skill_stealth.ncs` 0x0249..0x0fa0 (Stealth Rank 1..4, Movement Speed -40%, 30m check)
        // `rules_core.ncs` 0x0a1c..0x0b25 (Combat Stealth 1%/lvl, Master Stealth 2%/lvl, max 80%)
        // `rules_core.ncs` 0x17b05 (first attack from stealth = auto Crit / Backstab)
        // `rules_core.ncs` 0x3ae72..0x3b280 (Perception check vs `creature_ranks.nStealthRank`)
        // `ability_core.ncs` 0x0dfd..0x0eb3 (Stealthy Item Use: 90% keep stealth on item use)
        // `skill_stealing.ncs` 0x0aac..0x0d93 (+5 Stealing per Stealth Rank while stealthed)
        // =========================================================================
        // Stealth (100075)
        100_075 => {
            let eff_rank = if ctx.has_ability(100_078) {
                4
            } else if ctx.has_ability(100_077) {
                3
            } else if ctx.has_ability(100_076) {
                2
            } else {
                1
            };
            let (evades, detected) = stealth_perception_summary(ctx.tables, eff_rank);
            b.plain("Stealth rank", eff_rank.to_string());
            b.sub_plain("Evades", evades);
            b.sub_sub_note("(In combat)");
            if let Some(det) = detected {
                b.sub_bad("Detected by", det);
            }
            let move_pct = ctx.probed_movement_pct(-40.0);
            b.signed("Movement speed", move_pct, true, true);
            b.plain("First attack", "Auto-crit / backstab");
            let steal_bonus = 5 * eff_rank;
            b.good_formula("Stealing bonus", format!("+{steal_bonus}"), "Stealth Rank x 5");
            if ctx.has_ability(100_076) {
                b.plain("Item use", "90%");
                b.sub_note("(Keep stealth)");
            }
            if ctx.has_ability(100_078) {
                let keep = (level * 2.0).min(80.0);
                b.plain("Combat activation", "No Elite Boss within 30m");
                b.good_formula(
                    "Stay stealthed",
                    format!("{}%", format_num(keep)),
                    "Level x 2%\nMax: 80%",
                );
                b.sub_note("(Non-physical damage)");
            } else if ctx.has_ability(100_077) {
                let keep = (level * 1.0).min(80.0);
                b.plain("Combat activation", "No Boss+ within 30m");
                b.good_formula(
                    "Stay stealthed",
                    format!("{}%", format_num(keep)),
                    "Level x 1%\nMax: 80%",
                );
                b.sub_note("(Non-physical damage)");
            } else {
                b.plain("Combat activation", "No enemies within 30m");
            }
            true
        }
        // Stealthy Item Use (100076)
        100_076 => {
            let (evades, detected) = stealth_perception_summary(ctx.tables, 2);
            b.plain("Stealth rank", "2");
            b.sub_plain("Evades", evades);
            b.sub_sub_note("(In combat)");
            if let Some(det) = detected {
                b.sub_bad("Detected by", det);
            }
            b.plain("Item use", "90%");
            b.sub_note("(Keep stealth)");
            b.good_formula("Stealing bonus", "+10", "Stealth Rank x 5");
            true
        }
        // Combat Stealth (100077)
        100_077 => {
            let (evades, detected) = stealth_perception_summary(ctx.tables, 3);
            let keep = (level * 1.0).min(80.0);
            b.plain("Stealth rank", "3");
            b.sub_plain("Evades", evades);
            b.sub_sub_note("(In combat)");
            if let Some(det) = detected {
                b.sub_bad("Detected by", det);
            }
            b.plain("Combat activation", "No Boss+ within 30m");
            b.good_formula(
                "Stay stealthed",
                format!("{}%", format_num(keep)),
                "Level x 1%\nMax: 80%",
            );
            b.sub_note("(Non-physical damage)");
            b.good_formula("Stealing bonus", "+15", "Stealth Rank x 5");
            true
        }
        // Master Stealth (100078)
        100_078 => {
            let (evades, detected) = stealth_perception_summary(ctx.tables, 4);
            let keep = (level * 2.0).min(80.0);
            b.plain("Stealth rank", "4");
            b.sub_plain("Evades", evades);
            b.sub_sub_note("(In combat)");
            if let Some(det) = detected {
                b.sub_bad("Detected by", det);
            }
            b.plain("Combat activation", "No Elite Boss within 30m");
            b.good_formula(
                "Stay stealthed",
                format!("{}%", format_num(keep)),
                "Level x 2%\nMax: 80%",
            );
            b.sub_note("(Non-physical damage)");
            b.good_formula("Stealing bonus", "+20", "Stealth Rank x 5");
            true
        }

        // =========================================================================
        // SKILLS: COERCION (100011..=100014)
        // `gen00pt_skills.ncs` 0x00004ea9..0x000051ea:
        //   Persuade  = max(0, Cunning - 10)  + 25 * rank
        //   Intimidate = max(0, Strength - 10) + 25 * rank
        //   Dialogue tiers: 25 / 50 / 75 / 100
        // =========================================================================
        100_011..=100_014 => {
            let rank = ctx.ability - 100_010;
            let bonus = 25 * rank;
            let persuade = cun_mod + bonus as f32;
            let intimidate = str_mod + bonus as f32;
            b.good("Persuade / intimidate", "+25");
            b.sub_plain_formula(
                &crate::i18n::trf("Persuade (Rank {0})", &[&rank.to_string()]),
                format_num(persuade),
                &format!("Max(0, Cunning - 10) + {bonus}\n\nCheck tiers: 25 / 50 / 75 / 100"),
            );
            b.sub_plain_formula(
                &crate::i18n::trf("Intimidate (Rank {0})", &[&rank.to_string()]),
                format_num(intimidate),
                &format!("Max(0, Strength - 10) + {bonus}\n\nCheck tiers: 25 / 50 / 75 / 100"),
            );
            true
        }

        // =========================================================================
        // SKILLS: STEALING (100021..=100024)
        // `skill_stealing.ncs` 0x0000076a..0x000011fc:
        //   Score = max(0, Cunning - 10) + 5 * Stealing Rank + 5 * Active Stealth Rank
        //   Roll  = Score * (0.8..1.2) vs target Mental Resistance + rank + level diff
        //   Rank 4 unlocks Combat Stealing (+10 target difficulty in combat)
        // =========================================================================
        100_021..=100_024 => {
            let rank = ctx.ability - 100_020;
            let bonus = 5 * rank;
            let score = cun_mod + bonus as f32;
            b.section("Effects (Self)");
            b.good("Stealing bonus", "+5");
            b.sub_plain_formula(
                &crate::i18n::trf("Score at Rank {0}", &[&rank.to_string()]),
                format_num(score),
                &format!(
                    "Max(0, Cunning - 10) + {bonus}\n\nStealthed: +5 per Stealth Rank\nRoll: x0.8 to x1.2 vs. Mental Resistance"
                ),
            );
            if rank == 4 {
                b.plain("Combat stealing", "Unlocked");
                b.sub_bad("Combat difficulty", "+10");
            }
            true
        }

        // =========================================================================
        // SKILLS: TRAP-MAKING (100041..=100044)
        // =========================================================================
        100_041..=100_044 => {
            let rank = ctx.ability - 100_040;
            b.plain("Trap tier", rank.to_string());
            true
        }

        // =========================================================================
        // SKILLS: SURVIVAL (100051..=100054)
        // `survival.gda` (table 112) + `ranges.gda` row 16 (`PrimaryRange = 71`)
        // + `passive_abilities.gda` (5203, 5204, 5205, 5103)
        // =========================================================================
        100_051..=100_054 => {
            let rank = ctx.ability - 100_050;
            b.passive_gda();
            let primary = ranges::primary_range(ctx.tables, SURVIVAL_MAX_RANGE_ROW);
            if let Some(pct) = survival::range(ctx.tables, rank)
                && primary > 0.0
            {
                let meters = pct as f32 * primary / 100.0;
                b.plain_formula(
                    "Tracking range",
                    format!("{}m", format_num(meters)),
                    &format!("{}m x {pct}%", format_num(primary)),
                );
            }
            if let Some(det_offset) = survival::detect_level(ctx.tables, rank) {
                if det_offset >= 1000 {
                    b.plain("Max tracked level", "Any");
                } else {
                    let max_lvl = (level + det_offset as f32).max(0.0);
                    let formula = match det_offset.cmp(&0) {
                        std::cmp::Ordering::Less => format!("Level - {}", det_offset.abs()),
                        std::cmp::Ordering::Equal => "Level".to_owned(),
                        std::cmp::Ordering::Greater => format!("Level + {det_offset}"),
                    };
                    b.plain_formula("Max tracked level", format_num(max_lvl), &formula);
                }
            }
            let reveals = match rank {
                1 => "Presence",
                2 => "Type, Hostility",
                3 => "Subtype, Level",
                _ => "All Info",
            };
            b.plain("Reveals", reveals);
            if survival::stealth(ctx.tables, rank) {
                b.plain("Detects stealthed", "Yes");
            }
            true
        }

        // =========================================================================
        // SKILLS: HERBALISM (100061..=100064)
        // =========================================================================
        100_061..=100_064 => {
            let rank = ctx.ability - 100_060;
            b.plain("Herbalism tier", rank.to_string());
            true
        }

        // =========================================================================
        // SKILLS: POISON-MAKING (100071..=100074)
        // =========================================================================
        100_071..=100_074 => {
            let rank = ctx.ability - 100_070;
            b.plain("Poison tier", rank.to_string());
            true
        }

        // =========================================================================
        // SKILLS: COMBAT TRAINING (100100..=100103)
        // `passive_abilities.gda`: 0, 5102 (+0.5 Combat Stamina Regen), 5100 (+2 Attack),
        //                          5101 (+1 Armor, +4 Attack)
        // `combat.rs`: unlocks Weapon Talent tiers 1..4
        // `rules_core.ncs` 0x0ec1..0x0f8b: Spell Interruption Threshold = 5 + floor(Level/2) + 10 * rank
        //   (vanilla checks 100100, 100101, 100102, and typo 100104 — so ranks 1-3 grant +10 each)
        // =========================================================================
        100_100..=100_103 => {
            let rank = ctx.ability - 100_099;
            b.passive_gda();
            b.plain("Weapon talents", crate::i18n::trf("Tier {0}", &[&rank.to_string()]));
            if rank <= 3 {
                let threshold = 5.0 + (level / 2.0).floor() + 10.0 * rank as f32;
                b.good("Spell interrupt threshold", "+10");
                b.sub_plain_formula(
                    &crate::i18n::trf("Threshold at Rank {0}", &[&rank.to_string()]),
                    format_num(threshold),
                    &format!("5 + Floor(Level / 2) + {}", 10 * rank),
                );
            }
            true
        }

        // =========================================================================
        // SKILLS: COMBAT TACTICS (100110..=100113)
        // `player_core.ncs` 0x0000452e..0x00004654 (`exptable.Tactics` + 1 / 2 / 4 / 6)
        // =========================================================================
        100_110..=100_113 => {
            let (delta, total_bonus) = match ctx.ability {
                100_110 => (1, 1),
                100_111 => (1, 2),
                100_112 => (2, 4),
                _ => (2, 6),
            };
            b.good("Tactics slots", format!("+{delta}"));
            let lvl_row = level as i32;
            if let Some(base_slots) = ctx.tables.m2da_int(exptable::ID, "Tactics", lvl_row, "") {
                b.sub_plain_formula(
                    "Total slots",
                    (base_slots + total_bonus).to_string(),
                    &format!("Level base ({base_slots}) + {total_bonus}"),
                );
            } else {
                b.sub_plain("Cumulative bonus", format!("+{total_bonus}"));
            }
            true
        }

        _ => false,
    }
}
