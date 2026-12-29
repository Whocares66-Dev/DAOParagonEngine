//! Wave 6 structured ability specs: **The Stone Prisoner** DLC — all 16 **Shale** talents (`300100`–`300403`):
//! Pulverizing Blows (4), Stoneheart (4), Rock Mastery (4), and Stone Aura (4).
//!
//! Audited directly from `shale_modal.ncs`, `shale_singletarget.ncs`, `shale_aoe_instant.ncs`, and
//! `shale_aoe_duration.ncs`.

use paragon_types::constants::property::{
    ARMOR, ARMOR_PENETRATION, ATTACK, DEFENSE, HEALTH, MELEE_CRIT_CHANCE, RANGED_CRIT_CHANCE, SPELLPOWER, STRENGTH,
};

use super::super::format::format_num;
use super::super::props::{
    PROP_COMBAT_HEALTH_REGEN, PROP_COMBAT_STAMINA_REGEN, PROP_DAMAGE_BONUS, PROP_HEALTH_REGEN, PROP_MISSILE_DEFLECTION,
    PROP_RANGED_AIM_SPEED, PROP_RES_COLD, PROP_RES_ELECTRICITY, PROP_RES_FIRE, PROP_RES_NATURE, PROP_RES_SPIRIT,
    PROP_SPELL_RESISTANCE,
};
use super::SpecBuilder;

/// Builds a Wave 6 Shale DLC spec. Returns `true` if `b.ctx.ability` matched.
#[allow(clippy::too_many_lines)]
pub(super) fn build(b: &mut SpecBuilder<'_>) -> bool {
    let ctx = b.ctx;
    let str_mod = (ctx.prop_total(STRENGTH) - 10.0).max(0.0);

    match ctx.ability {
        // =========================================================================
        // PULVERIZING BLOWS (4)
        // =========================================================================
        // Pulverizing Blows (300100): +5 Damage (+3 Slam, +3 Killing Blow), -10 Defense, +3 Armor Pen (Quake)
        300_100 => {
            let mut dmg = 5.0;
            if ctx.has_ability(300_101) {
                dmg += 3.0;
            }
            if ctx.has_ability(300_103) {
                dmg += 3.0;
            }
            b.section("Effects (Self)");
            b.prop(PROP_DAMAGE_BONUS, dmg);
            if ctx.has_ability(300_102) {
                b.prop(ARMOR_PENETRATION, 3.0);
            }
            b.prop(DEFENSE, -10.0);
        }
        // Slam (300101): Crit +5 bonus dmg + Knockback; Pulverizing Blows +3 Damage
        300_101 => {
            b.section("Effects (Self)");
            b.skill_group(300_100);
            b.sub_prop(PROP_DAMAGE_BONUS, 3.0);
            b.section("Effects (Target)");
            b.weapon_hit(Some("Crit"), ctx.probed_damage(0));
            b.good("Bonus damage", "+5");
            b.note("Knockback");
        }
        // Quake (300102): (100 + Str mod) * 0.3 Physical Damage in 6m (friendly fire; Knockback bugged in vanilla); Pulverizing Blows +3 Armor Pen
        300_102 => {
            let dmg = (100.0 + str_mod) * 0.3;
            b.section("Effects (Self)");
            b.skill_group(300_100);
            b.sub_prop(ARMOR_PENETRATION, 3.0);
            b.section("Effects (Area)");
            b.plain_formula(
                "Physical damage",
                format_num(dmg),
                "(100 + Max(0, Strength - 10)) x 0.3",
            );
            b.aoe_or("Radius", 6.0);
        }
        // Killing Blow (300103): Drains Stamina; Crit + (10 + Remaining Stamina * 0.6) + Knockback; Pulverizing +3 Damage
        300_103 => {
            b.section("Effects (Self)");
            b.bad("Stamina", "Drained to 0");
            b.skill_group(300_100);
            b.sub_prop(PROP_DAMAGE_BONUS, 3.0);
            b.section("Effects (Target)");
            b.weapon_hit(Some("Crit"), ctx.probed_damage(0));
            b.plain("Bonus damage", "10 + Remaining Stamina x 0.6");
            b.note("Knockback");
        }

        // =========================================================================
        // STONEHEART (4)
        // =========================================================================
        // Stoneheart (300200): +3 Armor & +5% Elemental Res base; due to shale_modal.ncs nested-if order
        // (300202 outer -> 300201 middle -> 300203 inner), 300201/300203 armor/res/regen tiers require 300202.
        300_200 => {
            let has_bellow = ctx.has_ability(300_201);
            let has_roar = ctx.has_ability(300_202);
            let has_burst = ctx.has_ability(300_203);
            let extra_ranks = if has_roar {
                1.0 + f32::from(has_bellow) + f32::from(has_bellow && has_burst)
            } else {
                0.0
            };
            let armor = 3.0 + 3.0 * extra_ranks;
            let res = 5.0 + 5.0 * extra_ranks;
            let mut h_regen = 0.0;
            if has_roar {
                h_regen += 3.0;
                if has_bellow && has_burst {
                    h_regen += 3.0;
                }
            }
            let s_regen = if has_roar && has_bellow && has_burst { 3.0 } else { 0.0 };
            let mut threat = 5.0;
            if has_bellow {
                threat += 5.0;
            }
            if has_burst {
                threat += 5.0;
            }
            b.section("Effects (Self)");
            b.prop(ARMOR, armor);
            b.prop(PROP_RES_FIRE, res);
            b.prop(PROP_RES_COLD, res);
            b.prop(PROP_RES_ELECTRICITY, res);
            b.prop(PROP_RES_NATURE, res);
            b.prop(PROP_RES_SPIRIT, res);
            b.prop(PROP_COMBAT_HEALTH_REGEN, h_regen);
            b.prop(PROP_COMBAT_STAMINA_REGEN, s_regen);
            b.section("Effects (Enemies)");
            b.bad("Threat", format!("+{} / 4s", format_num(threat)));
            b.sub_plain("Radius", "5m");
        }
        // Bellow (300201): Stun 3s (normal enemies only, phys resist) in 6m; Stoneheart +5 Threat/4s (+3 Armor, +5% Res once Stone Roar learned)
        300_201 => {
            b.section("Effects (Self)");
            b.skill_group(300_200);
            b.sub_bad("Threat", "+5 / 4s");
            b.sub_prop(ARMOR, 3.0);
            b.sub_good("Elemental resistances", "+5%");
            b.sub_note("(Armor & resistances require Stone Roar)");
            b.section("Effects (Enemies)");
            b.plain("Stun (Physical resistance check)", "3s");
            b.sub_note("(Normal rank)");
            b.aoe_or("Radius", 6.0);
        }
        // Stone Roar (300202): Forces single enemy target switch; Stoneheart +3 Armor, +5% Res, +3 Combat Health Regen
        300_202 => {
            b.section("Effects (Self)");
            b.skill_group(300_200);
            b.sub_prop(ARMOR, 3.0);
            b.sub_good("Elemental resistances", "+5%");
            b.sub_prop(PROP_COMBAT_HEALTH_REGEN, 3.0);
            b.section("Effects (Target)");
            b.bad("Target switch", "Forced");
        }
        // Regenerating Burst (300203): Self Health Regen +(Max HP * 0.2) 10s + Stoneheart upgrades;
        // Enemies (100+Str)*0.4 + Stun 3s (auto vs normal, phys resist vs special; resisted knockback bugged in vanilla)
        300_203 => {
            let max_hp = ctx.prop_total(HEALTH).max(0.0);
            let regen = (max_hp / 10.0) * 2.0;
            let dmg = (100.0 + str_mod) * 0.4;
            b.section("Effects (Self)");
            if regen > 0.0 {
                b.prop_formula(PROP_HEALTH_REGEN, regen, "Max Health x 0.2");
                b.prop_formula(PROP_COMBAT_HEALTH_REGEN, regen, "Max Health x 0.2");
            } else {
                b.good_formula("Health regen", "+20% Max Health", "Max Health x 0.2");
            }
            b.duration(10.0);
            b.blank_line();
            b.skill_group(300_200);
            b.sub_prop(ARMOR, 3.0);
            b.sub_good("Elemental resistances", "+5%");
            b.sub_prop(PROP_COMBAT_HEALTH_REGEN, 3.0);
            b.sub_prop(PROP_COMBAT_STAMINA_REGEN, 3.0);
            b.sub_bad("Threat", "+5 / 4s");
            b.section("Effects (Enemies)");
            b.plain_formula(
                "Physical damage",
                format_num(dmg),
                "(100 + Max(0, Strength - 10)) x 0.4",
            );
            b.plain("Stun", "3s");
            b.sub_note("(Automatic vs. normal)");
            b.sub_note("(Physical resistance check vs. lieutenant+)");
            b.aoe_or("Radius", 6.0);
        }

        // =========================================================================
        // ROCK MASTERY (4)
        // =========================================================================
        // Rock Mastery (300300): Self -10 Defense, -5 Armor, -10% Melee Crit, +50 (+10 Earthen) Missile Deflection;
        // Party (other allies, 7.5m): +5% (+5% w/ Hurl+Barrage due to overwrite bug) Ranged Crit, -1/-2s Ranged Aim Speed
        300_300 => {
            let has_hr = ctx.has_ability(300_301);
            let has_rb = ctx.has_ability(300_303);
            let missile = if ctx.has_ability(300_302) { 60.0 } else { 50.0 };
            // `shale_aoe_duration.ncs` 0x05f8 assigns `fRangedCrit = 5.0` (not `+=`) for Hurl Rock (300301),
            // so only Rock Barrage (300303, nested inside 300301) raises it to +10%.
            let r_crit = 5.0 + if has_hr && has_rb { 5.0 } else { 0.0 };
            let aim = if has_hr {
                -1.0 + if has_rb { -1.0 } else { 0.0 }
            } else {
                0.0
            };
            b.section("Effects (Self)");
            b.prop(
                PROP_MISSILE_DEFLECTION,
                ctx.probed_mod(PROP_MISSILE_DEFLECTION, missile),
            );
            b.prop(DEFENSE, ctx.probed_mod(DEFENSE, -10.0));
            b.prop(ARMOR, ctx.probed_mod(ARMOR, -5.0));
            b.prop(MELEE_CRIT_CHANCE, ctx.probed_mod(MELEE_CRIT_CHANCE, -10.0));
            b.emit_extra_probed_mods(
                Some(true),
                &[
                    PROP_MISSILE_DEFLECTION,
                    DEFENSE,
                    ARMOR,
                    MELEE_CRIT_CHANCE,
                    RANGED_CRIT_CHANCE,
                    PROP_RANGED_AIM_SPEED,
                ],
            );
            b.section("Effects (Party)");
            b.prop(RANGED_CRIT_CHANCE, r_crit);
            b.prop(PROP_RANGED_AIM_SPEED, aim);
            b.aoe_persistent(2003, 7.5);
        }
        // Hurl Rock (300301): Area (100+Str)*0.5 (0.7 w/ Rock Barrage) + Knockdown (Phys resist), 6m; Rock Mastery Party -1s Aim
        300_301 => {
            let mult = if ctx.has_ability(300_303) { 0.7 } else { 0.5 };
            let dmg = (100.0 + str_mod) * mult;
            b.section("Effects (Party)");
            b.skill_group(300_300);
            b.sub_prop(PROP_RANGED_AIM_SPEED, -1.0);
            b.section("Effects (Area)");
            b.plain_formula(
                "Physical damage",
                format_num(dmg),
                &format!("(100 + Max(0, Strength - 10)) x {}", format_num(mult)),
            );
            b.note("Knockdown (Physical resistance check)");
            b.aoe_or("Radius", 6.0);
        }
        // Earthen Grasp (300302): Enemies Immobilize 10s (hardcoded 10s in shale_aoe_instant.ncs; auto vs normal, phys resist vs special), 6m; Rock Mastery +10 Missile Deflection
        300_302 => {
            b.section("Effects (Self)");
            b.skill_group(300_300);
            b.sub_prop(PROP_MISSILE_DEFLECTION, 10.0);
            b.section("Effects (Enemies)");
            b.plain("Immobilize", "10s");
            b.sub_note("(Automatic vs. normal)");
            b.sub_note("(Physical resistance check vs. lieutenant+)");
            b.aoe_or("Radius", 6.0);
        }
        // Rock Barrage (300303): Area 10m slow zone (-40% Move Speed, 20s) + random 2.5m boulders every 2s ((100+Str)*0.4 + Knockdown);
        // Hurl Rock 0.5x -> 0.7x; Rock Mastery Party +5% Ranged Crit, -1s Aim
        300_303 => {
            let dmg = (100.0 + str_mod) * 0.4;
            let hurl_dmg = (100.0 + str_mod) * 0.7;
            b.section("Effects (Self)");
            b.skill_group(300_301);
            b.sub_plain_formula(
                "Physical damage",
                format_num(hurl_dmg),
                "(100 + Max(0, Strength - 10)) x 0.7 (up from 0.5x)",
            );
            b.section("Effects (Party)");
            b.skill_group(300_300);
            b.sub_prop(RANGED_CRIT_CHANCE, 5.0);
            b.sub_prop(PROP_RANGED_AIM_SPEED, -1.0);
            b.section("Effects (Area)");
            b.plain_formula(
                "Physical damage",
                format!("{} / 2s", format_num(dmg)),
                "(100 + Max(0, Strength - 10)) x 0.4\n\nRandom boulder impacts (2.5m splash) every 2s",
            );
            b.sub_plain("Splash radius", "2.5m");
            b.bad("Movement speed", "-40%");
            b.note("Knockdown (Physical resistance check)");
            b.aoe_persistent(2002, 10.0);
            b.duration(20.0);
        }

        // =========================================================================
        // STONE AURA (4)
        // =========================================================================
        // Stone Aura (300400): Self Paralyzed, -50 Defense, -10 Combat Stamina Regen (+Armor/Spell Res w/ upgrades);
        // Party buffs + Enemies debuffs (w/ Renewed Assault)
        300_400 => {
            let has_ir = ctx.has_ability(300_401);
            let has_ra = ctx.has_ability(300_402);
            let has_sr = ctx.has_ability(300_403);
            let self_armor = 5.0 * (f32::from(has_ir) + f32::from(has_ra) + f32::from(has_sr));
            let self_sres = 10.0 * (f32::from(has_ra) + f32::from(has_sr));

            b.section("Effects (Self)");
            b.note("Paralyzed");
            b.prop(ARMOR, self_armor);
            b.prop(PROP_SPELL_RESISTANCE, self_sres);
            b.prop(DEFENSE, -50.0);
            b.prop(PROP_COMBAT_STAMINA_REGEN, -10.0);

            b.section("Effects (Party)");
            b.prop(ATTACK, 5.0 + if has_ra { 5.0 } else { 0.0 });
            b.prop(DEFENSE, 5.0 + if has_ir { 5.0 } else { 0.0 });
            b.prop(
                PROP_COMBAT_HEALTH_REGEN,
                2.0 + if has_ir { 2.0 } else { 0.0 } + if has_sr { 2.0 } else { 0.0 },
            );
            b.prop(
                PROP_COMBAT_STAMINA_REGEN,
                if has_ir { 2.0 } else { 0.0 } + if has_ra { 2.0 } else { 0.0 },
            );
            b.prop(
                SPELLPOWER,
                if has_ir { 5.0 } else { 0.0 } + if has_sr { 5.0 } else { 0.0 },
            );
            if has_ra {
                b.prop(MELEE_CRIT_CHANCE, 5.0);
                b.prop(RANGED_CRIT_CHANCE, 5.0);
                b.prop(ARMOR_PENETRATION, 3.0);
            }
            if has_sr {
                b.prop(PROP_SPELL_RESISTANCE, 5.0);
                b.prop(PROP_DAMAGE_BONUS, 3.0);
            }
            b.aoe_persistent(if has_sr { 2001 } else { 2000 }, 10.0);

            if has_ra {
                b.section("Effects (Enemies)");
                // Vanilla sign bug in `shale_aoe_duration.ncs` 0x07b8: passes +5.0 to `EffectModifyPropertyHostile`.
                b.prop(ATTACK, 5.0);
                b.prop(DEFENSE, 5.0);
                b.bad("Movement speed", "-25%");
            }
        }
        // Inner Reserves (300401)
        300_401 => {
            b.section("Effects (Self)");
            b.skill_group(300_400);
            b.sub_prop(ARMOR, 5.0);
            b.section("Effects (Party)");
            b.skill_group(300_400);
            b.sub_prop(DEFENSE, 5.0);
            b.sub_prop(SPELLPOWER, 5.0);
            b.sub_prop(PROP_COMBAT_HEALTH_REGEN, 2.0);
            b.sub_prop(PROP_COMBAT_STAMINA_REGEN, 2.0);
        }
        // Renewed Assault (300402)
        300_402 => {
            b.section("Effects (Self)");
            b.skill_group(300_400);
            b.sub_prop(ARMOR, 5.0);
            b.sub_prop(PROP_SPELL_RESISTANCE, 10.0);
            b.section("Effects (Party)");
            b.skill_group(300_400);
            b.sub_prop(ATTACK, 5.0);
            b.sub_prop(PROP_COMBAT_STAMINA_REGEN, 2.0);
            b.sub_prop(MELEE_CRIT_CHANCE, 5.0);
            b.sub_prop(RANGED_CRIT_CHANCE, 5.0);
            b.sub_prop(ARMOR_PENETRATION, 3.0);
            b.section("Effects (Enemies)");
            b.skill_group(300_400);
            // Vanilla sign bug in `shale_aoe_duration.ncs` 0x07b8: passes +5.0 to `EffectModifyPropertyHostile`.
            b.sub_prop(ATTACK, 5.0);
            b.sub_prop(DEFENSE, 5.0);
            b.sub_bad("Movement speed", "-25%");
        }
        // Supernatural Resilience (300403)
        300_403 => {
            b.section("Effects (Self)");
            b.skill_group(300_400);
            b.sub_prop(ARMOR, 5.0);
            b.sub_prop(PROP_SPELL_RESISTANCE, 10.0);
            b.section("Effects (Party)");
            b.skill_group(300_400);
            b.sub_prop(PROP_COMBAT_HEALTH_REGEN, 2.0);
            b.sub_prop(SPELLPOWER, 5.0);
            b.sub_prop(PROP_SPELL_RESISTANCE, 5.0);
            b.sub_prop(PROP_DAMAGE_BONUS, 3.0);
            b.sub_good("Radius", "+5m (15m)");
        }

        _ => return false,
    }
    true
}
