//! Structured ability specs for DLCs and special / companion / Fade-form abilities:
//! - **The Stone Prisoner**: all 16 **Shale** talents (`300100`–`300403`)
//! - **Warden's Keep**: Blood Powers (`310010`–`310031`)
//! - **Base Special / Companion / Fade Forms**: Dwarven Resistance, Wynne's Vessel of the Spirit, Divide the Swarm,
//!   Fade forms (`100080`–`100084`), Mabari Dominance, and Drain Life
//! - **Golems of Amgarrak** (`DAO_PRC_GIB`): Runic Golem & Jerrik's Bronto
//! - **Witch Hunt** (`DAO_PRC_STR`): Dog Sniff & Blood of the Elvenkind
//! - **Darkspawn Chronicles** (`DAO_PRC_DRK`): Enthrall, Execute Thrall, Fire Bomb, Orb of Dominance, & Thrall skills

use paragon_types::constants::property::{
    ARMOR, ARMOR_PENETRATION, ATTACK, CONSTITUTION, CUNNING, DEFENSE, HEALTH, LEVEL, MANA_STAMINA, MELEE_CRIT_CHANCE,
    RANGED_CRIT_CHANCE, SPELLPOWER, STRENGTH, WILLPOWER,
};

use super::super::format::format_num;
use super::super::props::{
    PROP_ATTACK_SPEED, PROP_COMBAT_HEALTH_REGEN, PROP_COMBAT_MANA_REGEN, PROP_COMBAT_STAMINA_REGEN, PROP_DAMAGE_BONUS,
    PROP_DAMAGE_BONUS_ELECTRICITY, PROP_DAMAGE_BONUS_SPIRIT, PROP_DAMAGE_TAKEN, PROP_HEALTH_REGEN, PROP_MANA_REGEN,
    PROP_MISSILE_DEFLECTION, PROP_RANGED_AIM_SPEED, PROP_RES_COLD, PROP_RES_ELECTRICITY, PROP_RES_FIRE,
    PROP_RES_NATURE, PROP_RES_SPIRIT, PROP_SPELL_RESISTANCE,
};
use super::{EffectSection, SpecBuilder, elem_formula};

/// Returns `true` if `creature` (or the party backpack) possesses an item with `tag` (case-insensitive), matching
/// DAO's `GetItemPossessedBy`.
fn possesses_item_tag(b: &SpecBuilder<'_>, tag: &str) -> bool {
    let Some(id) = b.ctx.creature else {
        return false;
    };
    let has_tag = |item_id: u32| {
        b.ctx
            .world
            .get(item_id)
            .is_some_and(|obj| obj.tag.eq_ignore_ascii_case(tag))
    };
    if let Some(h) = b.ctx.world.holdings(id)
        && (h.equipped.values().copied().any(has_tag) || h.inventory.iter().copied().any(has_tag))
    {
        return true;
    }
    b.ctx.world.backpack(id).iter().copied().any(has_tag)
}

/// Builds a DLC or special/companion ability spec. Returns `true` if `b.ctx.ability` matched.
#[allow(clippy::too_many_lines)]
pub(super) fn build(b: &mut SpecBuilder<'_>) -> bool {
    let ctx = b.ctx;
    let sp = ctx.spellpower();
    let str_mod = (ctx.prop_total(STRENGTH) - 10.0).max(0.0);
    let cun_mod = (ctx.prop_total(CUNNING) - 10.0).max(0.0);
    let level = ctx.prop_total(LEVEL).max(1.0);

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
            b.section(EffectSection::Self_);
            b.probed_prop(PROP_DAMAGE_BONUS, dmg);
            if ctx.has_ability(300_102) {
                b.probed_prop(ARMOR_PENETRATION, 3.0);
            }
            b.probed_prop(DEFENSE, -10.0);
        }
        // Slam (300101): Crit +5 bonus dmg + Knockback; Pulverizing Blows +3 Damage
        300_101 => {
            b.section(EffectSection::Self_);
            b.skill_group(300_100);
            b.sub_prop(PROP_DAMAGE_BONUS, 3.0);
            b.section(EffectSection::Target);
            b.weapon_hit(Some("Crit"), ctx.probed_damage(0));
            b.good("Bonus damage", "+5");
            b.note("Knockback");
        }
        // Quake (300102): (100 + Str mod) * 0.3 Physical Damage in 6m (friendly fire; Knockback bugged in vanilla); Pulverizing Blows +3 Armor Pen
        300_102 => {
            let dmg = (100.0 + str_mod) * 0.3;
            b.section(EffectSection::Self_);
            b.skill_group(300_100);
            b.sub_prop(ARMOR_PENETRATION, 3.0);
            b.section(EffectSection::Area);
            b.plain_formula(
                "Physical damage",
                format_num(dmg),
                "(100 + Max(0, Strength - 10)) x 0.3",
            );
            b.aoe_or("Radius", 6.0);
        }
        // Killing Blow (300103): Drains Stamina; Crit + (10 + Remaining Stamina * 0.6) + Knockback; Pulverizing +3 Damage
        300_103 => {
            b.section(EffectSection::Self_);
            b.bad("Stamina", "Drained to 0");
            b.skill_group(300_100);
            b.sub_prop(PROP_DAMAGE_BONUS, 3.0);
            b.section(EffectSection::Target);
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
            b.section(EffectSection::Self_);
            b.probed_prop(ARMOR, armor);
            b.probed_prop(PROP_RES_FIRE, res);
            b.probed_prop(PROP_RES_COLD, res);
            b.probed_prop(PROP_RES_ELECTRICITY, res);
            b.probed_prop(PROP_RES_NATURE, res);
            b.probed_prop(PROP_RES_SPIRIT, res);
            b.probed_prop(PROP_COMBAT_HEALTH_REGEN, h_regen);
            b.probed_prop(PROP_COMBAT_STAMINA_REGEN, s_regen);
            b.section(EffectSection::Enemies);
            b.bad("Threat", format!("+{} / 4s", format_num(threat)));
            b.sub_plain("Radius", "5m");
        }
        // Bellow (300201): Stun 3s (normal enemies only, phys resist) in 6m; Stoneheart +5 Threat/4s (+3 Armor, +5% Res once Stone Roar learned)
        300_201 => {
            b.section(EffectSection::Self_);
            b.skill_group(300_200);
            b.sub_bad("Threat", "+5 / 4s");
            if ctx.has_ability(300_202) {
                b.sub_prop(ARMOR, 3.0);
                b.sub_good("Elemental resistances", "+5%");
            }
            b.section(EffectSection::Enemies);
            b.plain(
                "Stun (Physical resistance check)",
                format!("{}s", format_num(ctx.probed_status_dur("Stun", 3.0))),
            );
            b.sub_note("(Normal rank)");
            b.aoe_or("Radius", 6.0);
        }
        // Stone Roar (300202): Forces single enemy target switch; Stoneheart +3 Armor, +5% Res, +3 Combat Health Regen
        300_202 => {
            b.section(EffectSection::Self_);
            b.skill_group(300_200);
            b.sub_prop(ARMOR, 3.0);
            b.sub_good("Elemental resistances", "+5%");
            b.sub_prop(PROP_COMBAT_HEALTH_REGEN, 3.0);
            b.section(EffectSection::Target);
            b.bad("Target switch", "Forced");
        }
        // Regenerating Burst (300203): Self Health Regen +(Max HP * 0.2) 10s + Stoneheart upgrades;
        // Enemies (100+Str)*0.4 + Stun 3s (auto vs normal, phys resist vs special; resisted knockback bugged in vanilla)
        300_203 => {
            let max_hp = ctx.prop_total(HEALTH).max(0.0);
            let regen = (max_hp / 10.0) * 2.0;
            let dmg = (100.0 + str_mod) * 0.4;
            b.section(EffectSection::Self_);
            if regen > 0.0 {
                b.prop_formula(PROP_HEALTH_REGEN, regen, "Max Health x 0.2");
                b.prop_formula(PROP_COMBAT_HEALTH_REGEN, regen, "Max Health x 0.2");
            } else {
                b.good_formula("Health regen", "+20% Max Health", "Max Health x 0.2");
            }
            b.duration(ctx.probed_mod_dur(PROP_HEALTH_REGEN, 10.0));
            b.blank_line();
            b.skill_group(300_200);
            b.sub_prop(ARMOR, 3.0);
            b.sub_good("Elemental resistances", "+5%");
            b.sub_prop(PROP_COMBAT_HEALTH_REGEN, 3.0);
            b.sub_prop(PROP_COMBAT_STAMINA_REGEN, 3.0);
            b.sub_bad("Threat", "+5 / 4s");
            b.section(EffectSection::Enemies);
            b.plain_formula(
                "Physical damage",
                format_num(dmg),
                "(100 + Max(0, Strength - 10)) x 0.4",
            );
            b.plain("Stun", format!("{}s", format_num(ctx.probed_status_dur("Stun", 3.0))));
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
            b.section(EffectSection::Self_);
            b.probed_prop(PROP_MISSILE_DEFLECTION, missile);
            b.probed_prop(DEFENSE, -10.0);
            b.probed_prop(ARMOR, -5.0);
            b.probed_prop(MELEE_CRIT_CHANCE, -10.0);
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
            b.section(EffectSection::Party);
            b.probed_prop(RANGED_CRIT_CHANCE, r_crit);
            b.probed_prop(PROP_RANGED_AIM_SPEED, aim);
            b.aoe_persistent(2003, 7.5);
        }
        // Hurl Rock (300301): Area (100+Str)*0.5 (0.7 w/ Rock Barrage) + Knockdown (Phys resist), 6m; Rock Mastery Party -1s Aim
        300_301 => {
            let mult = if ctx.has_ability(300_303) { 0.7 } else { 0.5 };
            let dmg = (100.0 + str_mod) * mult;
            b.section(EffectSection::Party);
            b.skill_group(300_300);
            b.sub_prop(PROP_RANGED_AIM_SPEED, -1.0);
            b.section(EffectSection::Area);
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
            b.section(EffectSection::Self_);
            b.skill_group(300_300);
            b.sub_prop(PROP_MISSILE_DEFLECTION, 10.0);
            b.section(EffectSection::Enemies);
            b.plain(
                "Immobilize",
                format!("{}s", format_num(ctx.probed_status_dur("Root", 10.0))),
            );
            b.sub_note("(Automatic vs. normal)");
            b.sub_note("(Physical resistance check vs. lieutenant+)");
            b.aoe_or("Radius", 6.0);
        }
        // Rock Barrage (300303): Area 10m slow zone (-40% Move Speed, 20s) + random 2.5m boulders every 2s ((100+Str)*0.4 + Knockdown);
        // Hurl Rock 0.5x -> 0.7x; Rock Mastery Party +5% Ranged Crit, -1s Aim
        300_303 => {
            let dmg = (100.0 + str_mod) * 0.4;
            let hurl_dmg = (100.0 + str_mod) * 0.7;
            b.section(EffectSection::Self_);
            b.skill_group(300_301);
            b.sub_plain_formula(
                "Physical damage",
                format_num(hurl_dmg),
                "(100 + Max(0, Strength - 10)) x 0.7 (up from 0.5x)",
            );
            b.section(EffectSection::Party);
            b.skill_group(300_300);
            b.sub_prop(RANGED_CRIT_CHANCE, 5.0);
            b.sub_prop(PROP_RANGED_AIM_SPEED, -1.0);
            b.section(EffectSection::Area);
            b.plain_formula(
                "Physical damage",
                format!("{} / 2s", format_num(dmg)),
                "(100 + Max(0, Strength - 10)) x 0.4\n\nRandom boulder impacts (2.5m splash) every 2s",
            );
            b.sub_plain("Splash radius", "2.5m");
            b.movement_speed(-40.0);
            b.note("Knockdown (Physical resistance check)");
            b.aoe_persistent(2002, 10.0);
            b.duration(ctx.probed_aoe_dur(20.0));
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

            b.section(EffectSection::Self_);
            b.note("Paralyzed");
            b.probed_prop(ARMOR, self_armor);
            b.probed_prop(PROP_SPELL_RESISTANCE, self_sres);
            b.probed_prop(DEFENSE, -50.0);
            b.probed_prop(PROP_COMBAT_STAMINA_REGEN, -10.0);

            b.section(EffectSection::Party);
            b.probed_prop(ATTACK, 5.0 + if has_ra { 5.0 } else { 0.0 });
            b.probed_prop(DEFENSE, 5.0 + if has_ir { 5.0 } else { 0.0 });
            b.probed_prop(
                PROP_COMBAT_HEALTH_REGEN,
                2.0 + if has_ir { 2.0 } else { 0.0 } + if has_sr { 2.0 } else { 0.0 },
            );
            b.probed_prop(
                PROP_COMBAT_STAMINA_REGEN,
                if has_ir { 2.0 } else { 0.0 } + if has_ra { 2.0 } else { 0.0 },
            );
            b.probed_prop(
                SPELLPOWER,
                if has_ir { 5.0 } else { 0.0 } + if has_sr { 5.0 } else { 0.0 },
            );
            if has_ra {
                b.probed_prop(MELEE_CRIT_CHANCE, 5.0);
                b.probed_prop(RANGED_CRIT_CHANCE, 5.0);
                b.probed_prop(ARMOR_PENETRATION, 3.0);
            }
            if has_sr {
                b.probed_prop(PROP_SPELL_RESISTANCE, 5.0);
                b.probed_prop(PROP_DAMAGE_BONUS, 3.0);
            }
            b.aoe_persistent(if has_sr { 2001 } else { 2000 }, 10.0);

            if has_ra {
                b.section(EffectSection::Enemies);
                // Vanilla sign bug in `shale_aoe_duration.ncs` 0x07b8: passes +5.0 to `EffectModifyPropertyHostile`.
                b.probed_prop(ATTACK, 5.0);
                b.probed_prop(DEFENSE, 5.0);
                b.movement_speed(-25.0);
            }
        }
        // Inner Reserves (300401)
        300_401 => {
            b.section(EffectSection::Self_);
            b.skill_group(300_400);
            b.sub_probed_prop(ARMOR, 5.0);
            b.section(EffectSection::Party);
            b.skill_group(300_400);
            b.sub_probed_prop(DEFENSE, 5.0);
            b.sub_probed_prop(SPELLPOWER, 5.0);
            b.sub_probed_prop(PROP_COMBAT_HEALTH_REGEN, 2.0);
            b.sub_probed_prop(PROP_COMBAT_STAMINA_REGEN, 2.0);
        }
        // Renewed Assault (300402)
        300_402 => {
            b.section(EffectSection::Self_);
            b.skill_group(300_400);
            b.sub_probed_prop(ARMOR, 5.0);
            b.sub_probed_prop(PROP_SPELL_RESISTANCE, 10.0);
            b.section(EffectSection::Party);
            b.skill_group(300_400);
            b.sub_probed_prop(ATTACK, 5.0);
            b.sub_probed_prop(PROP_COMBAT_STAMINA_REGEN, 2.0);
            b.sub_probed_prop(MELEE_CRIT_CHANCE, 5.0);
            b.sub_probed_prop(RANGED_CRIT_CHANCE, 5.0);
            b.sub_probed_prop(ARMOR_PENETRATION, 3.0);
            b.section(EffectSection::Enemies);
            b.skill_group(300_400);
            // Vanilla sign bug in `shale_aoe_duration.ncs` 0x07b8: passes +5.0 to `EffectModifyPropertyHostile`.
            b.sub_probed_prop(ATTACK, 5.0);
            b.sub_probed_prop(DEFENSE, 5.0);
            b.sub_movement_speed(-25.0);
        }
        // Supernatural Resilience (300403)
        300_403 => {
            let base_rad = ctx.persistent_radius(2000);
            let upg_rad = ctx.persistent_radius(2001);
            let (rad_delta, rad_total) = if base_rad > 0.0 && upg_rad > base_rad {
                (upg_rad - base_rad, upg_rad)
            } else {
                (5.0, 15.0)
            };
            b.section(EffectSection::Self_);
            b.skill_group(300_400);
            b.sub_probed_prop(ARMOR, 5.0);
            b.sub_probed_prop(PROP_SPELL_RESISTANCE, 10.0);
            b.section(EffectSection::Party);
            b.skill_group(300_400);
            b.sub_probed_prop(PROP_COMBAT_HEALTH_REGEN, 2.0);
            b.sub_probed_prop(SPELLPOWER, 5.0);
            b.sub_probed_prop(PROP_SPELL_RESISTANCE, 5.0);
            b.sub_probed_prop(PROP_DAMAGE_BONUS, 3.0);
            b.sub_good(
                "Radius",
                format!("+{}m ({}m)", format_num(rad_delta), format_num(rad_total)),
            );
        }

        // =========================================================================
        // WARDEN'S KEEP BLOOD POWERS (6) — `gwb_modal.ncs`, `gwb_singletarget.ncs`, `gwb_aoe_instant.ncs`
        // =========================================================================
        // Dark Sustenance (310010): -40 Health, +100 Mana
        310_010 => {
            b.section(EffectSection::Self_);
            b.bad("Health", "-40");
            b.good("Mana", "+100");
        }
        // Bloody Grasp (310011): Self -20 Health; Target (100 + Spellpower) * 0.3 Spirit Damage (+6s DoT vs Darkspawn)
        310_011 => {
            let dmg = (100.0 + sp) * 0.3 * ctx.elem_damage_mult(PROP_DAMAGE_BONUS_SPIRIT);
            let bonus = ctx.prop_total(PROP_DAMAGE_BONUS_SPIRIT);
            let formula = elem_formula("(100 + Spellpower) x 0.3", bonus, "Spirit");
            b.section(EffectSection::Self_);
            b.bad("Health", "-20");
            b.section(EffectSection::Target);
            b.plain_formula("Spirit damage", format_num(dmg), &formula);
            b.plain_formula("Spirit damage", format!("+{}", format_num(dmg)), &formula);
            b.sub_note("(vs. darkspawn)");
            b.sub_duration(6.0);
        }
        // Blood Thirst (310020): probe-driven so modded modal scripts (e.g. Dain's Fixes changing Attack Speed to -0.2
        // and removing Damage Bonus) surface their exact active modifiers.
        310_020 => {
            b.section(EffectSection::Self_);
            if let Some(dmg) = ctx.probed_mod_or_unprobed(PROP_DAMAGE_BONUS, 5.0) {
                b.prop(PROP_DAMAGE_BONUS, dmg);
            }
            if let Some(mc) = ctx.probed_mod_or_unprobed(MELEE_CRIT_CHANCE, 10.0) {
                b.prop(MELEE_CRIT_CHANCE, mc);
            }
            if let Some(rc) = ctx.probed_mod_or_unprobed(RANGED_CRIT_CHANCE, 10.0) {
                b.prop(RANGED_CRIT_CHANCE, rc);
            }
            b.movement_speed(20.0);
            if let Some(spd) = ctx.probed_mod_or_unprobed(PROP_ATTACK_SPEED, -0.15) {
                b.prop(PROP_ATTACK_SPEED, spd);
            }
            let dmg_taken = ctx.probed_mod(PROP_DAMAGE_TAKEN, 0.2);
            b.signed("Damage taken", dmg_taken * 100.0, true, false);
            b.bad("Health", "-10 / 2s");
        }
        // Blood Fury (310021): Self -40 Health; Enemies Knockback (Physical resistance check) in 5m
        310_021 => {
            b.section(EffectSection::Self_);
            b.bad("Health", "-40");
            b.section(EffectSection::Enemies);
            b.note("Knockback (Physical resistance check)");
            b.aoe_or("Radius", 5.0);
        }
        // Dark Passage (310030): passive +5% Displacement; +20% Movement Speed in Stealth (`skill_stealth` 0x0f1f)
        310_030 => {
            b.section(EffectSection::Self_);
            b.passive_gda();
            b.skill_group(100_075);
            b.sub_movement_speed(20.0);
        }
        // The Tainted Blade (310031): +(5 + Max(0, Cunning - 10) * 0.2) Damage Bonus, -10 Health every 2s
        310_031 => {
            let bonus = 5.0 + cun_mod * 0.2;
            b.section(EffectSection::Self_);
            b.prop_formula(PROP_DAMAGE_BONUS, bonus, "5 + Max(0, Cunning - 10) x 0.2");
            b.bad("Health", "-10 / 2s");
        }

        // =========================================================================
        // BASE SPECIAL / RACIAL / COMPANION / FADE FORMS / SHAPESHIFTER
        // =========================================================================
        // Dwarven Resistance (3080): GDA passive row 1 (+10% Spell Resistance)
        3080 => {
            b.section(EffectSection::Self_);
            b.passive_gda();
        }
        // Vessel of the Spirit (spell_wynne 10510): dynamically upgrades if Aneirin's Token (`gen_im_acc_amu_am11`) is possessed
        10_510 => {
            let upgraded = possesses_item_tag(b, "gen_im_acc_amu_am11");
            let max_hp = ctx.prop_total(HEALTH);
            let max_mp = ctx.prop_total(MANA_STAMINA);
            let (restore_mult, sp_base, sp_lvl, regen, radius) = if upgraded {
                (1.0, 20.0, 2.0, 4.0, 5.0)
            } else {
                (0.5, 10.0, 1.0, 2.0, 2.5)
            };
            let sp_bonus = sp_base + level * sp_lvl;
            let sp_formula = if upgraded { "20 + Level x 2" } else { "10 + Level" };
            let pct_label = if upgraded { "100%" } else { "50%" };

            b.section(EffectSection::Self_);
            if max_hp > 0.0 {
                b.good_formula(
                    "Health",
                    format!("+{}", format_num(max_hp * restore_mult)),
                    &format!("Max Health x {}", format_num(restore_mult)),
                );
            } else {
                b.good("Health", crate::i18n::trf("+{0} Max Health", &[pct_label]));
            }
            if max_mp > 0.0 {
                b.good_formula(
                    "Mana",
                    format!("+{}", format_num(max_mp * restore_mult)),
                    &format!("Max Mana x {}", format_num(restore_mult)),
                );
            } else {
                b.good("Mana", crate::i18n::trf("+{0} Max Mana", &[pct_label]));
            }
            b.prop_formula(SPELLPOWER, sp_bonus, sp_formula);
            b.prop(PROP_MANA_REGEN, regen);
            b.prop(PROP_COMBAT_MANA_REGEN, regen);
            b.duration(60.0);
            if upgraded {
                b.sub_note("Enhanced by Aneirin's Token");
            }
            b.blank_line();
            b.note("After expiration");
            b.sub_prop(ATTACK, -20.0);
            b.sub_prop(DEFENSE, -20.0);
            b.sub_movement_speed(-40.0);
            b.sub_duration(60.0);
            if !upgraded {
                b.sub_bad("Stun", "10s");
            }

            b.section(EffectSection::Area);
            if upgraded {
                b.note("Knockdown (Physical resistance check)");
                b.plain("Disorient", "6s");
                b.sub_note("(If knockdown resisted)");
            } else {
                b.plain("Disorient", "6s");
            }
            b.plain("Radius", format!("{}m", format_num(radius)));
        }
        // Divide the Swarm (monster_singletarget 17029): Flying Swarm active ability
        // Drains 30 Spirit damage (scaled by Fatigue) from Self (absorbed by Mana Shield); incapacitates non-boss target 8.5s
        17_029 => {
            b.section(EffectSection::Self_);
            b.bad("Spirit damage", "30");
            b.sub_note("(Scaled by Fatigue)");
            b.sub_note("(Absorbed by Mana Shield)");
            b.section(EffectSection::Target);
            b.plain("Incapacitate", "8.5s");
            b.sub_note("(Non-boss)");
        }
        // Fade Forms (spell_shapeshift 100080..=100084): live probed stat shifts + form identity
        100_080 => {
            b.section(EffectSection::Self_);
            b.note("Transforms into a Stone Golem");
            b.note("Grants Slam, Quake, and Hurl abilities");
            if let Some(p) = ctx.probed {
                for m in &p.modifiers {
                    b.prop(m.property, m.amount);
                }
            }
        }
        100_081 => {
            b.section(EffectSection::Self_);
            b.note("Transforms into a Mouse");
            b.note("Can slip through Mouse Holes");
            b.note("Grants Stealth through Master Stealth");
            b.note("Normal attacks miss");
            b.note("Critical hits become normal hits");
            if let Some(p) = ctx.probed {
                for m in &p.modifiers {
                    b.prop(m.property, m.amount);
                }
            }
        }
        100_083 => {
            b.section(EffectSection::Self_);
            b.note("Transforms into a Burning Man");
            b.note("Grants Fireball and Flame Blast abilities");
            if let Some(p) = ctx.probed {
                for m in &p.modifiers {
                    b.prop(m.property, m.amount);
                }
            }
        }
        100_084 => {
            b.section(EffectSection::Self_);
            b.note("Transforms into a Spirit");
            b.note("Grants Winter's Grasp, Crushing Prison, and Regeneration");
            if let Some(p) = ctx.probed {
                for m in &p.modifiers {
                    b.prop(m.property, m.amount);
                }
            }
        }
        // Mabari Dominance (200261, EFFECT_TYPE_MABARI_DOMINANCE 1068 in rules_core.ncs 0xfef0): +2 Str, +2 Wil, +2 Con
        200_261 => {
            b.section(EffectSection::Self_);
            b.prop(STRENGTH, 2.0);
            b.prop(WILLPOWER, 2.0);
            b.prop(CONSTITUTION, 2.0);
        }
        // Drain Life (spell_drainlife 310600): Base (100 + Spellpower) * 0.2 Spirit & Heal (0.3 vs. Vulnerability Hex)
        310_600 => {
            let base = (100.0 + sp) * 0.2;
            let combo = (100.0 + sp) * 0.3;
            b.section(EffectSection::Self_);
            b.good_formula("Health", format!("+{}", format_num(base)), "(100 + Spellpower) x 0.2");
            b.blank_line();
            b.note("Improved Drain (vs. Vulnerability Hex)");
            b.sub_good_formula("Health", format!("+{}", format_num(combo)), "(100 + Spellpower) x 0.3");
            b.section(EffectSection::Target);
            b.plain_formula("Spirit damage", format_num(base), "(100 + Spellpower) x 0.2");
            b.blank_line();
            b.note("Improved Drain (vs. Vulnerability Hex)");
            b.sub_plain_formula("Spirit damage", format_num(combo), "(100 + Spellpower) x 0.3");
        }

        // =========================================================================
        // GOLEMS OF AMGARRAK (`DAO_PRC_GIB`: Runic Golem + Jerrik's Bronto)
        // =========================================================================
        // Bronto Charge (gib_singletarget 480007): Crit +3 Armor Penetration + Knockdown (Phys resist)
        480_007 => {
            b.section(EffectSection::Target);
            b.weapon_hit(Some("Crit"), ctx.probed_damage(0));
            b.prop(ARMOR_PENETRATION, 3.0);
            b.note("Knockdown (Physical resistance check)");
        }
        // Runic Golem Slam (gib_singletarget 480008): Crit + automatic Knockback
        480_008 => {
            b.section(EffectSection::Target);
            b.weapon_hit(Some("Crit"), ctx.probed_damage(0));
            b.note("Knockback");
            b.sub_note("(Automatic)");
        }
        // Runic Golem Quake (gib_singletarget 480009): Area 50% weapon damage + Stun 6s (Physical resist), 5m
        480_009 => {
            b.section(EffectSection::Area);
            if let Some(dmg) = ctx.probed_damage(0) {
                b.plain("Physical damage", format_num(dmg * 0.5));
            } else {
                b.plain("Physical damage", "50% weapon damage");
            }
            b.plain("Stun (Physical resistance check)", "6s");
            b.plain("Radius", "5m");
        }
        // Runic Golem Hurl (gib_aoe_instant 480010): (100 + Str mod) * 0.5 Physical + Knockdown (6m)
        480_010 => {
            let dmg = (100.0 + str_mod) * 0.5;
            b.section(EffectSection::Area);
            b.plain_formula(
                "Physical damage",
                format_num(dmg),
                "(100 + Max(0, Strength - 10)) x 0.5",
            );
            b.note("Knockdown (Physical resistance check)");
            b.aoe_or("Radius", 6.0);
        }
        // Tank (480011): GDA passive 1014
        480_011 => {
            b.section(EffectSection::Self_);
            b.passive_gda();
        }
        // Critical Hit Immunity (480012)
        480_012 => {
            b.section(EffectSection::Self_);
            b.good("Critical hits", "Immune");
        }
        // Runic Golem Group Heal (gib_sentinel_singletarget 480014, 480025): (100 + SP) * 0.5
        480_014 | 480_025 => {
            let heal = (100.0 + sp) * 0.5;
            b.section(EffectSection::Party);
            b.good_formula("Health", format!("+{}", format_num(heal)), "(100 + Spellpower) x 0.5");
        }
        // Runic Golem Flaming Weapons (gib_sentinel_modal 480015, 480026): Min(15, Max(1, SP / 5)) Fire Damage on hit
        480_015 | 480_026 => {
            let fire = (sp / 5.0).clamp(1.0, 15.0);
            b.section(EffectSection::Party);
            b.good_formula(
                "Melee fire damage",
                format!("+{}", format_num(fire)),
                "Min(15, Max(1, Spellpower / 5))",
            );
        }
        // Runic Golem Chain Lightning (gib_sentinel_chainlightning 480016, 480027): 20 / (jump + 1) across 10m
        480_016 | 480_027 => {
            let bonus = ctx.prop_total(PROP_DAMAGE_BONUS_ELECTRICITY);
            let mult = 1.0 + bonus / 100.0;
            let base_formula = |jump: usize| -> String {
                let raw = format!("20 / ({jump} + 1)");
                if bonus.abs() >= 0.005 {
                    format!(
                        "{raw} x {} (Electricity Damage Bonus +{}%)",
                        format_num(mult),
                        format_num(bonus)
                    )
                } else {
                    raw
                }
            };
            b.section(EffectSection::Enemies);
            b.plain_formula(
                "Electricity damage (initial)",
                format_num(20.0 * mult),
                &base_formula(0),
            );
            b.plain_formula("Electricity damage (jump 1)", format_num(10.0 * mult), &base_formula(1));
            b.plain_formula(
                "Electricity damage (jump 2)",
                format_num((20.0 / 3.0) * mult),
                &base_formula(2),
            );
            b.plain_formula("Electricity damage (jump 3)", format_num(5.0 * mult), &base_formula(3));
            b.plain("Fork radius", "10m");
        }
        // Runic Golem Tempest (gib_sentinel_aoe_duration 480017, 480028, aoe 213): (100 + SP) * 0.1 every 2s for 30s, 10m
        480_017 | 480_028 => {
            let dmg = (100.0 + sp) * 0.1;
            b.section(EffectSection::Area);
            b.plain_formula(
                "Electricity damage",
                format!("{} / 2s", format_num(dmg)),
                "(100 + Spellpower) x 0.1\n\nTicks every 2s",
            );
            b.aoe_persistent(213, 10.0);
            b.plain("Duration", "30s");
        }
        // Runic Golem Cleansing Aura (gib_sentinel_modal 480018, 480029): Allies +(100 + SP) * 0.4 / 5s within 5m (falloff to 10m)
        480_018 | 480_029 => {
            let heal = (100.0 + sp) * 0.4;
            b.section(EffectSection::Self_);
            b.prop(PROP_MANA_REGEN, 5.0);
            b.prop(PROP_COMBAT_MANA_REGEN, 5.0);
            b.prop(PROP_COMBAT_HEALTH_REGEN, 3.0);
            b.section(EffectSection::Allies);
            b.good_formula(
                "Health",
                format!("+{} / 5s", format_num(heal)),
                "(100 + Spellpower) x 0.4\n\nTicks every 5s (falloff beyond 5m down to 25% at 10m)",
            );
            b.sub_aoe_or(10.0);
            b.good("Injuries", "-1");
            b.sub_plain("Radius", "5m");
        }
        // Runic Golem Revival (gib_sentinel_aoe_instant 480019, 480030): (100 + SP) * 0.3
        480_019 | 480_030 => {
            let heal = (100.0 + sp) * 0.3;
            b.section(EffectSection::FallenAllies);
            b.good("Revives", "Fallen party members");
            b.good_formula("Health", format!("+{}", format_num(heal)), "(100 + Spellpower) x 0.3");
            b.aoe_or("Radius", 2.5);
        }
        // Summon Bronto (gib_talent_bronto 480020)
        480_020 => {
            b.section(EffectSection::Self_);
            b.good("Summon", "Bronto companion");
        }
        // Bronto Taunt (gib_talent_bronto_taunt 480023): +300 Threat (10m)
        480_023 => {
            b.section(EffectSection::Enemies);
            b.signed("Threat", ctx.probed_threat(300.0), false, false);
            b.aoe_or("Radius", 10.0);
        }

        // =========================================================================
        // WITCH HUNT (`DAO_PRC_STR`)
        // =========================================================================
        // Dog Sniff (str_talent_dog 460150): reveals hidden quest objects and trails
        460_150 => {
            b.section(EffectSection::Target);
            b.note("Reveals hidden objects and scent trails");
        }
        // Blood of the Elvenkind / Reveal (str400_reveal_spell 460190, 460200)
        460_190 | 460_200 => {
            b.section(EffectSection::Area);
            b.note("Reveals Lights of Arlathan");
            b.aoe_or("Radius", 7.5);
        }

        // =========================================================================
        // DARKSPAWN CHRONICLES (`DAO_PRC_DRK`)
        // =========================================================================
        // Enthrall (drk_talent_recruit 460000)
        460_000 => {
            b.section(EffectSection::Target);
            b.good("Enthrall", "Recruits darkspawn as thrall (max 3)");
            b.sub_note("Using on an active thrall executes it");
        }
        // Fire Bomb (drk_item_aoe_instant 460001): 80 Fire Damage, 3m radius
        460_001 => {
            b.section(EffectSection::Area);
            b.plain("Fire damage", "80");
            b.aoe_or("Radius", 3.0);
        }
        // Ogre Stomp (drk_talent_singletarget 460002): 0.75x damage + Knockdown (4m)
        460_002 => {
            b.section(EffectSection::Area);
            if let Some(dmg) = ctx.probed_damage(0) {
                b.plain("Physical damage", format_num(dmg * 0.75));
            } else {
                b.plain("Physical damage", "75% weapon damage");
            }
            b.note("Knockdown (Physical resistance check)");
            b.plain("Radius", "4m");
        }
        // Ogre Ram (drk_talent_singletarget 460003): Crit +3 Armor Penetration + automatic Knockdown (no resist check)
        460_003 => {
            b.section(EffectSection::Target);
            b.weapon_hit(Some("Crit"), ctx.probed_damage(0));
            b.prop(ARMOR_PENETRATION, 3.0);
            b.note("Knockdown");
            b.sub_note("(Automatic)");
        }
        // Ogre Hurl (drk_talent_aoe_instant 460004): (100 + Str mod) * 0.5 Physical + Knockdown (6m)
        460_004 => {
            let dmg = (100.0 + str_mod) * 0.5;
            b.section(EffectSection::Area);
            b.plain_formula(
                "Physical damage",
                format_num(dmg),
                "(100 + Max(0, Strength - 10)) x 0.5",
            );
            b.note("Knockdown (Physical resistance check)");
            b.aoe_or("Radius", 6.0);
        }
        // Blight Wolf Overwhelm (monster_talent_overwhelm 460005): Pins humanoid target (no resist check), 4 attacks
        460_005 => {
            b.section(EffectSection::Target);
            b.plain("Attacks", "4");
            b.sub_note("(Humanoid targets)");
            b.sub_note("(Blocked by knockdown immunity)");
            if let Some(dmg) = ctx.probed_damage(0) {
                b.sub_plain("Physical damage (per hit)", format_num(dmg));
            }
        }
        // Blight Wolf Charge (drk_talent_singletarget 460006): Hit + Knockdown
        460_006 => {
            b.section(EffectSection::Target);
            b.weapon_hit(None, ctx.probed_damage(0));
            b.note("Knockdown (Physical resistance check)");
        }
        // Blight Wolf Shred (drk_talent_singletarget 460007): Crit + 100% hit damage Bleed over 10s (no resist check)
        460_007 => {
            b.section(EffectSection::Target);
            b.weapon_hit(Some("Crit"), ctx.probed_damage(0));
            b.plain_formula(
                "Bleed damage",
                "100% of hit",
                "100% of initial hit damage\n\nOver 10s (ticks every 1.5s)",
            );
            b.sub_plain("Duration", "10s");
        }
        // Blight Wolf Growl (drk_talent_singletarget 460008): Defense -15 for 30s (Mental resist)
        460_008 => {
            b.section(EffectSection::Target);
            b.bad("Defense (Mental resistance check)", "-15");
            b.sub_plain("Duration", "30s");
        }
        // Blight Wolf Howl (drk_talent_singletarget 460009): Self Attack +5 (10s); Enemies Defense -5 (10s, Mental resist) in 5m
        460_009 => {
            b.section(EffectSection::Self_);
            b.good("Attack", "+5");
            b.sub_duration(10.0);
            b.section(EffectSection::Enemies);
            b.bad("Defense (Mental resistance check)", "-5");
            b.sub_duration(10.0);
            b.plain("Radius", "5m");
        }
        // Ogre Smash (drk_talent_singletarget 460010): Crit + automatic Knockback (no resist check)
        460_010 => {
            b.section(EffectSection::Target);
            b.weapon_hit(Some("Crit"), ctx.probed_damage(0));
            b.note("Knockback");
            b.sub_note("(Automatic)");
        }
        // Execute Thrall (drk_talent_dismiss 460011)
        460_011 => {
            b.section(EffectSection::Ally);
            b.bad("Thrall", "Executed (frees a thrall slot)");
        }
        // Shriek Terrorize (drk_talent_singletarget 460012): Level * 2 Spirit Damage + Stun 3s (Mental resist), 8m
        460_012 => {
            let dmg = level * 2.0;
            b.section(EffectSection::Enemies);
            b.plain_formula("Spirit damage", format_num(dmg), "Level x 2");
            b.plain("Stun (Mental resistance check)", "3s");
            b.plain("Radius", "8m");
        }
        // Orb of Dominance (drk_o_abil_orb 460090)
        460_090 => {
            b.section(EffectSection::Enemies);
            b.note("Temporarily enthralls targeted darkspawn");
            b.aoe_or("Radius", 3.0);
        }

        _ => return false,
    }
    true
}
