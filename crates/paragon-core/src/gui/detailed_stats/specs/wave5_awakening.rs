//! Wave 5 structured ability specs: **Dragon Age: Origins — Awakening** (all 84 player abilities: Warrior, Mage,
//! Rogue, Spirit Warrior, Guardian, Keeper, Battlemage, Legionnaire Scout, Shadow, Archery, Dual-Weapon, Two-Handed,
//! Weapon & Shield, Runecrafting, Vitality, Clarity, and Awakening consumables) plus **Warden's Keep** Blood Powers
//! (6 abilities, `310010`–`310031`).
//!
//! Every constant and formula is audited directly from Awakening's `.ncs` bytecode (`gxa_modal.ncs`,
//! `gxa_singletarget.ncs`, `gxa_aoe_instant.ncs`, `gxa_aoe_duration.ncs`, `gxa_item.ncs`, `gwb_modal.ncs`,
//! `gwb_singletarget.ncs`, `gwb_aoe_instant.ncs`, `spell_modal.ncs`, and Awakening's `rules_core.ncs`).

use paragon_types::constants::property::{
    ARMOR, ATTACK, CONSTITUTION, CUNNING, DEXTERITY, MANA_STAMINA, MELEE_CRIT_CHANCE, RANGED_CRIT_CHANCE, WILLPOWER,
};

use super::super::format::format_num;
use super::super::props::{
    PROP_ATTACK_SPEED, PROP_COMBAT_HEALTH_REGEN, PROP_COMBAT_STAMINA_REGEN, PROP_CRIT_DAMAGE, PROP_DAMAGE_BONUS,
    PROP_DAMAGE_BONUS_COLD, PROP_DAMAGE_BONUS_ELECTRICITY, PROP_DAMAGE_BONUS_FIRE, PROP_DAMAGE_BONUS_NATURE,
    PROP_DAMAGE_BONUS_SPIRIT, PROP_DAMAGE_TAKEN, PROP_DISPLACEMENT, PROP_FATIGUE, PROP_HEALTH_REGEN,
    PROP_SPELL_RESISTANCE, PROP_STAMINA_REGEN,
};
use super::{SpecBuilder, elem_formula};

/// Builds a Wave 5 Awakening or Warden's Keep ability spec. Returns `true` if `b.ctx.ability` matched.
#[allow(clippy::too_many_lines)]
pub(super) fn build(b: &mut SpecBuilder<'_>) -> bool {
    let ctx = b.ctx;
    let sp = ctx.spellpower();
    let dex_mod = (ctx.prop_total(DEXTERITY) - 10.0).max(0.0);
    let wil_mod = (ctx.prop_total(WILLPOWER) - 10.0).max(0.0);
    let cun_mod = (ctx.prop_total(CUNNING) - 10.0).max(0.0);
    let con_mod = (ctx.prop_total(CONSTITUTION) - 10.0).max(0.0);

    match ctx.ability {
        // =========================================================================
        // WARDEN'S KEEP BLOOD POWERS (6) — `gwb_modal.ncs`, `gwb_singletarget.ncs`, `gwb_aoe_instant.ncs`
        // =========================================================================
        // Dark Sustenance (310010): -40 Health, +100 Mana
        310_010 => {
            b.section("Effects (Self)");
            b.bad("Health", "-40");
            b.good("Mana", "+100");
        }
        // Bloody Grasp (310011): Self -20 Health; Target (100 + Spellpower) * 0.3 Spirit Damage (+6s DoT vs Darkspawn)
        310_011 => {
            let dmg = (100.0 + sp) * 0.3 * ctx.elem_damage_mult(PROP_DAMAGE_BONUS_SPIRIT);
            let bonus = ctx.prop_total(PROP_DAMAGE_BONUS_SPIRIT);
            let formula = elem_formula("(100 + Spellpower) x 0.3", bonus, "Spirit");
            b.section("Effects (Self)");
            b.bad("Health", "-20");
            b.section("Effects (Target)");
            b.plain_formula("Spirit damage", format_num(dmg), &formula);
            b.plain_formula("Spirit damage", format!("+{}", format_num(dmg)), &formula);
            b.sub_note("(vs. darkspawn)");
            b.sub_duration(6.0);
        }
        // Blood Thirst (310020): probe-driven so modded modal scripts (e.g. Dain's Fixes changing Attack Speed to -0.2
        // and removing Damage Bonus) surface their exact active modifiers.
        310_020 => {
            b.section("Effects (Self)");
            if let Some(dmg) = ctx.probed_mod_or_unprobed(PROP_DAMAGE_BONUS, 5.0) {
                b.prop(PROP_DAMAGE_BONUS, dmg);
            }
            if let Some(mc) = ctx.probed_mod_or_unprobed(MELEE_CRIT_CHANCE, 10.0) {
                b.prop(MELEE_CRIT_CHANCE, mc);
            }
            if let Some(rc) = ctx.probed_mod_or_unprobed(RANGED_CRIT_CHANCE, 10.0) {
                b.prop(RANGED_CRIT_CHANCE, rc);
            }
            let move_pct = ctx.probed_movement().map_or(20.0, |(p, _)| p);
            b.signed("Movement speed", move_pct, true, true);
            if let Some(spd) = ctx.probed_mod_or_unprobed(PROP_ATTACK_SPEED, -0.15) {
                b.prop(PROP_ATTACK_SPEED, spd);
            }
            let dmg_taken = ctx.probed_mod(PROP_DAMAGE_TAKEN, 0.2);
            b.bad("Damage taken", format!("+{}%", format_num(dmg_taken * 100.0)));
            b.bad("Health", "-10 / 2s");
        }
        // Blood Fury (310021): Self -40 Health; Enemies Knockback (Physical resistance check) in 5m
        310_021 => {
            b.section("Effects (Self)");
            b.bad("Health", "-40");
            b.section("Effects (Enemies)");
            b.note("Knockback (Physical resistance check)");
            b.aoe_or("Radius", 5.0);
        }
        // Dark Passage (310030): passive +5% Displacement; +20% Movement Speed in Stealth (`skill_stealth` 0x0f1f)
        310_030 => {
            b.section("Effects (Self)");
            b.passive_gda();
            b.skill_group(100_075);
            b.sub_good("Movement speed", "+20%");
        }
        // The Tainted Blade (310031): +(5 + Max(0, Cunning - 10) * 0.2) Damage Bonus, -10 Health every 2s
        310_031 => {
            let bonus = 5.0 + cun_mod * 0.2;
            b.section("Effects (Self)");
            b.prop_formula(PROP_DAMAGE_BONUS, bonus, "5 + Max(0, Cunning - 10) x 0.2");
            b.bad("Health", "-10 / 2s");
        }

        // =========================================================================
        // AWAKENING WARRIOR (4)
        // =========================================================================
        // Second Wind (400000): Restores 80% of Max Stamina
        400_000 => {
            let max_stam = ctx.prop_total(MANA_STAMINA).max(0.0);
            let restored = max_stam * 0.8;
            b.section("Effects (Self)");
            if restored > 0.0 {
                b.good_formula("Stamina", format!("+{}", format_num(restored)), "Max Stamina x 0.8");
            } else {
                b.good_formula("Stamina", "+80%", "Max Stamina x 0.8");
            }
        }
        // Peon's Plight (400001): Normal rank Instant Kill, Elite 2x critical hit, Boss Guaranteed critical hit
        400_001 => {
            b.section("Effects (Target)");
            b.weapon_hit(Some("Crit"), ctx.probed_damage(0));
            b.plain("Normal rank", "Instant kill");
            b.plain("Elite", "2x critical hit");
            b.plain("Boss", "Guaranteed critical hit");
        }
        // Grievous Insult (400002): Pulls enemies toward caster (knockdown, automatic), forces target switch + top threat + 10 in 10m
        400_002 => {
            b.section("Effects (Enemies)");
            b.note("Pulls enemies toward caster (knockdown)");
            b.bad("Threat", "Top threat + 10");
            b.sub_plain("Target switch", "Forced");
            b.aoe_or("Radius", 10.0);
        }
        // Massacre (400003): AoE weapon strike (7.5m); Normal rank 2x critical hit, Elite Guaranteed critical hit, Boss Normal
        400_003 => {
            b.section("Effects (Enemies)");
            b.weapon_hit(None, ctx.probed_damage(0));
            b.plain("Normal rank", "2x critical hit");
            b.plain("Elite", "Guaranteed critical hit");
            b.aoe_or("Radius", 7.5);
        }

        // =========================================================================
        // AWAKENING MAGE (8)
        // =========================================================================
        // Fade Shield (400100): passive +5% Displacement & Spell Resistance; +15% each with Arcane Shield (200255)
        400_100 => {
            b.section("Effects (Self)");
            b.passive_gda();
            b.skill_group(200_255);
            b.sub_prop(PROP_DISPLACEMENT, 15.0);
            b.sub_prop(PROP_SPELL_RESISTANCE, 15.0);
        }
        // Elemental Mastery (400101): +Min(5 + Spellpower * 0.1, 15)% to all 5 elemental damage types
        400_101 => {
            let bonus = (5.0 + sp * 0.1).min(15.0);
            let formula = "5 + Spellpower x 0.1\nMax: 15%";
            b.section("Effects (Self)");
            b.prop_formula(PROP_DAMAGE_BONUS_FIRE, bonus, formula);
            b.prop_formula(PROP_DAMAGE_BONUS_COLD, bonus, formula);
            b.prop_formula(PROP_DAMAGE_BONUS_ELECTRICITY, bonus, formula);
            b.prop_formula(PROP_DAMAGE_BONUS_NATURE, bonus, formula);
            b.prop_formula(PROP_DAMAGE_BONUS_SPIRIT, bonus, formula);
        }
        // Attunement (400102): passive_abilities 20013 (+10 Willpower, +10 Magic, +2 Combat Regen)
        400_102 => {
            b.section("Effects (Self)");
            b.passive_gda();
        }
        // Time Spiral (400103): Resets cooldowns on all abilities (spells, talents, skills)
        400_103 => {
            b.section("Effects (Self)");
            b.good("Ability cooldowns", "Reset all");
        }
        // Repulsion Field (400110): Self -20 Mana per knockback; Enemies Knockback every 4s (Physical resist), 5m
        400_110 => {
            b.section("Effects (Self)");
            b.bad("Mana per knockback", "-20");
            b.section("Effects (Enemies)");
            b.plain("Knockback (Physical resistance check)", "Every 4s");
            b.aoe_persistent(20_001, 5.0);
        }
        // Invigorate (400111): Self -10 Mana Regen / -10 Combat Mana Regen; Party -20% Fatigue
        400_111 => {
            b.section("Effects (Self)");
            b.prop(PROP_STAMINA_REGEN, -10.0);
            b.prop(PROP_COMBAT_STAMINA_REGEN, -10.0);
            b.section("Effects (Party)");
            b.prop(PROP_FATIGUE, -20.0);
        }
        // Arcane Field (400112): Self -15 Mana per bolt; Enemies (100 + Spellpower) * 0.25 Spirit Damage every 4s, 5m
        400_112 => {
            let dmg = (100.0 + sp) * 0.25 * ctx.elem_damage_mult(PROP_DAMAGE_BONUS_SPIRIT);
            let bonus = ctx.prop_total(PROP_DAMAGE_BONUS_SPIRIT);
            let formula = elem_formula("(100 + Spellpower) x 0.25", bonus, "Spirit");
            b.section("Effects (Self)");
            b.bad("Mana per bolt", "-15");
            b.section("Effects (Enemies)");
            b.plain_formula(
                "Spirit damage",
                format!("{} / 4s", format_num(dmg)),
                &format!("{formula}\n\nTicks every 4s"),
            );
            b.aoe_persistent(20_002, 5.0);
        }
        // Mystical Negation (400113): Self -30 Mana per dispelled effect; Area dispels hostile magic every 4s, 7.5m
        400_113 => {
            b.section("Effects (Self)");
            b.bad("Mana per dispel", "-30");
            b.section("Effects (Area)");
            b.plain("Dispels hostile magical effects", "Every 4s");
            b.aoe_persistent(20_003, 7.5);
        }

        // =========================================================================
        // AWAKENING ROGUE (4)
        // =========================================================================
        // Heartseeker (400200): Guaranteed Spirit critical hit (+1000 Armor Pen); Instant Kill on Normal rank <=75% Health or Elite <=25% Health
        400_200 => {
            b.section("Effects (Target)");
            if let Some(dmg) = ctx.probed_damage(0) {
                b.plain("Spirit damage", format_num(dmg));
                b.sub_note("(Critical hit)");
            } else {
                b.plain("Spirit damage", "Guaranteed critical hit");
            }
            b.sub_note("(Ignores armor)");
            b.plain("Instant kill", "75% Health or less");
            b.sub_note("(Normal rank)");
            b.plain("Instant kill", "25% Health or less");
            b.sub_note("(Elite)");
        }
        // Ghost (400201): +100% Displacement (Melee Dodge) for 15s
        400_201 => {
            b.section("Effects (Self)");
            b.prop(PROP_DISPLACEMENT, 100.0);
            b.sub_duration(15.0);
        }
        // Weak Points (400202, itemprps 401010 power 5): vanilla applies +5% damage taken for 9s on hit;
        // modded/fixed `EVENT_TYPE_ITEM_ONHIT` scripts (e.g. `iohmanager.ncs`) scale by power (+25% for 12s).
        400_202 => {
            b.section("Effects (Target)");
            let probed_debuff = ctx.probed.and_then(|p| {
                p.modifiers
                    .iter()
                    .find(|m| !m.on_self && m.property == PROP_DAMAGE_TAKEN)
            });
            let dmg_taken = probed_debuff.map_or(0.05, |m| m.amount);
            let dur = probed_debuff.and_then(|m| m.duration_secs).unwrap_or(9.0);
            b.bad("Damage taken", format!("+{}%", format_num(dmg_taken * 100.0)));
            b.sub_note("(On hit)");
            b.sub_duration(dur);
        }
        // Flicker (400203): Teleports and backstabs every enemy in 7.5m radius
        400_203 => {
            b.section("Effects (Enemies)");
            b.weapon_hit(Some("Backstab"), ctx.probed_damage(0));
            b.plain("Targets", "All enemies in range");
            b.aoe_or("Radius", 7.5);
        }

        // =========================================================================
        // SPIRIT WARRIOR (4)
        // =========================================================================
        // Beyond the Veil (401100): +50% Displacement, Knockdown/Stun/Slip Immune, -10 Regen, -10 Combat Regen; synergies w/ Soulbrand & Blessing
        401_100 => {
            b.section("Effects (Self)");
            b.prop(PROP_DISPLACEMENT, ctx.probed_mod(PROP_DISPLACEMENT, 50.0));
            b.good("Knockdown", "Immune");
            b.good("Stun", "Immune");
            b.good("Slip", "Immune");
            let mut default_sr = 0.0;
            if ctx.has_ability(401_101) {
                default_sr += 20.0;
            }
            if ctx.has_ability(401_103) {
                default_sr += 25.0;
            }
            let spell_res = ctx.probed_mod(PROP_SPELL_RESISTANCE, default_sr);
            if spell_res > 0.0 {
                b.prop(PROP_SPELL_RESISTANCE, spell_res);
            }
            if let Some((pct, _)) = ctx.probed_movement() {
                b.signed("Movement speed", pct, true, true);
            }
            if ctx.has_ability(401_103)
                && let Some(spd) = ctx.probed_mod_or_unprobed(PROP_ATTACK_SPEED, -0.2)
            {
                b.prop(PROP_ATTACK_SPEED, spd);
            } else if let Some(spd) = ctx.probed_mod_opt(PROP_ATTACK_SPEED) {
                b.prop(PROP_ATTACK_SPEED, spd);
            }
            if let Some(regen) = ctx.probed_mod_or_unprobed(PROP_STAMINA_REGEN, -10.0) {
                b.prop(PROP_STAMINA_REGEN, regen);
            }
            if let Some(combat_regen) = ctx.probed_mod_or_unprobed(PROP_COMBAT_STAMINA_REGEN, -10.0) {
                b.prop(PROP_COMBAT_STAMINA_REGEN, combat_regen);
            }
            b.emit_extra_probed_mods(
                Some(true),
                &[
                    PROP_DISPLACEMENT,
                    PROP_SPELL_RESISTANCE,
                    PROP_ATTACK_SPEED,
                    PROP_STAMINA_REGEN,
                    PROP_COMBAT_STAMINA_REGEN,
                ],
            );
            if ctx.has_ability(401_101) {
                b.good("Weapon attacks", "Spirit damage");
                b.sub_note("(Ignores armor)");
            }
        }
        // Soulbrand (401101): passive +5% Spell Resistance, +5% Spirit Damage; Beyond the Veil +20% Spell Res & Spirit attacks
        401_101 => {
            b.section("Effects (Self)");
            b.passive_gda();
            b.skill_group(401_100);
            b.sub_prop(PROP_SPELL_RESISTANCE, 20.0);
            b.sub_good("Weapon attacks", "Spirit damage");
            b.sub_sub_note("(Ignores armor)");
        }
        // Fade Burst (401102): passive +5% Spirit Damage; Area (100 + Max(0, Willpower - 10)) * 0.5 Spirit Damage (2x vs demons/spirits/undead)
        401_102 => {
            let mult = ctx.elem_damage_mult(PROP_DAMAGE_BONUS_SPIRIT);
            let bonus = ctx.prop_total(PROP_DAMAGE_BONUS_SPIRIT);
            let dmg = (100.0 + wil_mod) * 0.5 * mult;
            let formula = elem_formula("(100 + Max(0, Willpower - 10)) x 0.5", bonus, "Spirit");
            b.section("Effects (Self)");
            b.passive_gda();
            b.section("Effects (Area)");
            b.plain_formula("Spirit damage", format_num(dmg), &formula);
            b.sub_plain_formula(
                "vs. demons / spirits / undead",
                format_num(dmg * 2.0),
                &format!("{formula} x 2"),
            );
            b.aoe_or("Radius", 7.5);
        }
        // Blessing of the Fade (401103): passive +5% Spirit Damage; Beyond the Veil +25% Spell Res, +25% Attack Speed
        401_103 => {
            b.section("Effects (Self)");
            b.passive_gda();
            b.skill_group(401_100);
            b.sub_prop(PROP_SPELL_RESISTANCE, 25.0);
            b.sub_prop(PROP_ATTACK_SPEED, -0.2);
        }

        // =========================================================================
        // GUARDIAN (4)
        // =========================================================================
        // Guardian's Shield (401110): Ally flat Damage Absorption per hit = Max(0, Con - 10) * 0.3 (0.5 w/ Master Guardian) for 30s
        401_110 => {
            let coeff = if ctx.has_ability(401_112) { 0.5 } else { 0.3 };
            let absorb = con_mod * coeff;
            b.section("Effects (Ally)");
            b.good_formula(
                "Damage absorbed per hit",
                format_num(absorb),
                &format!("Max(0, Constitution - 10) x {}", format_num(coeff)),
            );
            b.sub_duration(30.0);
        }
        // Fortifying Presence (401111): Party +2.5 * stacks Armor for 5 * stacks s; stacks = Min(6, 2 + Floor(con_mod * 0.05/0.15))
        401_111 => {
            let coeff = if ctx.has_ability(401_112) { 0.15 } else { 0.05 };
            let stacks = (2.0 + (con_mod * coeff).floor()).min(6.0);
            let armor = 2.5 * stacks;
            let dur = 5.0 * stacks;
            b.section("Effects (Party)");
            b.prop_formula(
                ARMOR,
                armor,
                &format!(
                    "2.5 x Min(6, 2 + Floor(Max(0, Constitution - 10) x {}))\nMin: 5\nMax: 15",
                    format_num(coeff)
                ),
            );
            b.sub_note("(Decays -2.5 every 5s)");
            b.sub_plain_formula(
                "Duration",
                format!("{}s", format_num(dur)),
                &format!(
                    "5 x Min(6, 2 + Floor(Max(0, Constitution - 10) x {}))\nMin: 10s\nMax: 30s",
                    format_num(coeff)
                ),
            );
        }
        // Master Guardian (401112): Boosts Fortifying Presence (0.05 -> 0.15) & Guardian's Shield (0.3 -> 0.5 flat/hit)
        401_112 => {
            b.section("Effects (Self)");
            b.skill_group(401_111); // Fortifying Presence
            let stacks = (2.0 + (con_mod * 0.15).floor()).min(6.0);
            b.sub_good_formula(
                "Armor",
                format!("+{}", format_num(2.5 * stacks)),
                "2.5 x Min(6, 2 + Floor(Max(0, Constitution - 10) x 0.15))\nMin: 5\nMax: 15",
            );
            b.skill_group(401_110); // Guardian's Shield
            b.sub_good_formula(
                "Damage absorbed per hit",
                format_num(con_mod * 0.5),
                "Max(0, Constitution - 10) x 0.5",
            );
        }
        // Aura of the Stalwart Defender (401113): Self -80% Move Speed, -20 Regen/Combat Regen; Enemies pull + +100 Threat
        401_113 => {
            b.section("Effects (Self)");
            b.bad("Movement speed", "-80%");
            b.prop(PROP_STAMINA_REGEN, -20.0);
            b.prop(PROP_COMBAT_STAMINA_REGEN, -20.0);
            b.section("Effects (Enemies)");
            b.note("Pulls fleeing enemies (Physical resistance check)");
            b.sub_bad("Threat on pull", "+100");
            b.aoe_persistent(20_004, 5.0);
        }

        // =========================================================================
        // KEEPER (4)
        // =========================================================================
        // One with Nature (401200): Self Immobilized + Knockdown/Slip Immune; Enemies (100 + Spellpower) * 0.1 Nature Damage every 2s, -40% Move Speed
        401_200 => {
            let mult = ctx.elem_damage_mult(PROP_DAMAGE_BONUS_NATURE);
            let bonus = ctx.prop_total(PROP_DAMAGE_BONUS_NATURE);
            let dmg = (100.0 + sp) * 0.1 * mult;
            let formula = elem_formula("(100 + Spellpower) x 0.1", bonus, "Nature");
            b.section("Effects (Self)");
            b.note("Immobilized");
            b.good("Knockdown", "Immune");
            b.good("Slip", "Immune");
            if ctx.has_ability(401_202) {
                b.good("Health", "25% of damage");
                b.prop(PROP_HEALTH_REGEN, 20.0);
                b.prop(PROP_COMBAT_HEALTH_REGEN, 20.0);
                b.sub_note("(Corpse within 5m)");
                b.sub_duration(6.0);
            }
            b.section("Effects (Enemies)");
            b.plain_formula(
                "Nature damage",
                format!("{} / 2s", format_num(dmg)),
                &format!("{formula}\n\nTicks every 2s"),
            );
            b.bad("Movement speed", "-40%");
            b.aoe_persistent(20_005, 5.0);
        }
        // Thornblades (401201): Enemies (100 + Spellpower) * 0.8 Physical Damage (armor reduces), Knockback (Phys resist), 10m
        401_201 => {
            let dmg = (100.0 + sp) * 0.8;
            b.section("Effects (Enemies)");
            b.plain_formula("Physical damage", format_num(dmg), "(100 + Spellpower) x 0.8");
            b.note("Knockback (Physical resistance check)");
            b.aoe_or("Radius", 10.0);
        }
        // Replenishment (401202): One with Nature leeches 25% of damage dealt + +20 Health/Combat Health Regen for 6s per corpse in 5m
        401_202 => {
            b.section("Effects (Self)");
            b.skill_group(401_200);
            b.sub_good("Health", "25% of damage");
            b.sub_prop(PROP_HEALTH_REGEN, 20.0);
            b.sub_prop(PROP_COMBAT_HEALTH_REGEN, 20.0);
            b.sub_sub_note("(Corpse within 5m)");
            b.sub_plain("Duration", "6s");
        }
        // Nature's Vengeance (401203): Enemies (100 + Spellpower) * 1.5 Physical Damage, Impale 1.5s (Phys resist), 10m
        401_203 => {
            let dmg = (100.0 + sp) * 1.5;
            b.section("Effects (Enemies)");
            b.plain_formula("Physical damage", format_num(dmg), "(100 + Spellpower) x 1.5");
            b.plain("Immobilize (Physical resistance check)", "1.5s");
            b.aoe_or("Radius", 10.0);
        }

        // =========================================================================
        // BATTLEMAGE (4)
        // =========================================================================
        // Draining Aura (401210): Self -30 Mana/drain & Heal 100%; Enemies (100 + Wil mod) * 0.5 Spirit Damage every 4s (0.5x Elite, 0.25x Boss)
        401_210 => {
            let mult = ctx.elem_damage_mult(PROP_DAMAGE_BONUS_SPIRIT);
            let bonus = ctx.prop_total(PROP_DAMAGE_BONUS_SPIRIT);
            let dmg = (100.0 + wil_mod) * 0.5 * mult;
            let formula = elem_formula("(100 + Max(0, Willpower - 10)) x 0.5", bonus, "Spirit");
            b.section("Effects (Self)");
            b.good("Health", "100% of damage");
            b.bad("Mana per drain", "-30");
            b.section("Effects (Enemies)");
            b.plain_formula(
                "Spirit damage",
                format!("{} / 4s", format_num(dmg)),
                &format!("{formula}\n\nTicks every 4s"),
            );
            b.sub_plain("vs. elite / boss", "50% / 25%");
            b.aoe_persistent(20_009, 7.5);
        }
        // Hand of Winter (401211): Enemies (100 + Spellpower) * 0.8 Cold Damage, Freeze 10s (Phys resist) or -40% Move Speed 10s, 7.5m
        401_211 => {
            let mult = ctx.elem_damage_mult(PROP_DAMAGE_BONUS_COLD);
            let bonus = ctx.prop_total(PROP_DAMAGE_BONUS_COLD);
            let dmg = (100.0 + sp) * 0.8 * mult;
            let formula = elem_formula("(100 + Spellpower) x 0.8", bonus, "Cold");
            b.section("Effects (Enemies)");
            b.plain_formula("Cold damage", format_num(dmg), &formula);
            b.plain("Freeze (Physical resistance check)", "10s");
            b.bad("Movement speed", "-40%");
            b.sub_note("(If resisted)");
            b.sub_duration(10.0);
            b.aoe_or("Radius", 7.5);
        }
        // Stoic (401212): Restores 50% of damage taken as Mana (`rules_core` 0x6989)
        401_212 => {
            b.section("Effects (Self)");
            b.good("Mana on damage taken", "50% of damage");
        }
        // Elemental Chaos (401213): Self -30 Mana/Combat Regen; Enemies (100 + Wil mod) * 0.25 rotating elemental damage every 2s
        401_213 => {
            let dmg = (100.0 + wil_mod) * 0.25;
            b.section("Effects (Self)");
            b.prop(PROP_STAMINA_REGEN, -30.0);
            b.prop(PROP_COMBAT_STAMINA_REGEN, -30.0);
            b.section("Effects (Enemies)");
            b.plain_formula(
                "Elemental damage",
                format!("{} / 2s", format_num(dmg)),
                "(100 + Max(0, Willpower - 10)) x 0.25\n\nTicks every 2s\nCycles Fire / Cold / Electricity / Nature / Spirit",
            );
            b.aoe_persistent(20_006, 10.0);
        }

        // =========================================================================
        // LEGIONNAIRE SCOUT (4)
        // =========================================================================
        // Mark of the Legion (401300): passive_abilities 20005 (+10 Strength, +10 Constitution)
        401_300 => {
            b.section("Effects (Self)");
            b.passive_gda();
        }
        // Strength of Stone (401301): Immune to Damage for 15s (+Spells w/ Blessing of the Ancestors 401303)
        // (Note: `rules_core.ncs` 0x4ec8 checks `IsModalAbilityActive(401301)` for Knockdown immunity, which is always false on an activated talent)
        401_301 => {
            b.section("Effects (Self)");
            b.good("Damage", "Immune");
            if ctx.has_ability(401_303) {
                b.good("Spells", "Immune");
            }
            b.duration(15.0);
        }
        // Endure Hardship (401302): Damage depletes Stamina instead of Health (0.5 Stamina per 1 damage)
        401_302 => {
            b.section("Effects (Self)");
            b.good("Damage redirected", "To Stamina");
            b.sub_plain("Stamina cost", "0.5 per 1 damage");
        }
        // Blessing of the Ancestors (401303): Strength of Stone grants Spell Immunity (15s)
        401_303 => {
            b.section("Effects (Self)");
            b.skill_group(401_301);
            b.sub_good("Spells", "Immune (15s)");
        }

        // =========================================================================
        // SHADOW (4)
        // =========================================================================
        // Shadow Form (401310): -20 Threat, -10 Stamina/Combat Regen; +50% Backstab Damage w/ Shadow Striking (401312)
        401_310 => {
            b.section("Effects (Self)");
            b.signed("Threat", -20.0, false, false);
            if ctx.has_ability(401_312) {
                b.good("Backstab damage", "+50%");
            }
            if let Some(regen) = ctx.probed_mod_or_unprobed(PROP_STAMINA_REGEN, -10.0) {
                b.prop(PROP_STAMINA_REGEN, regen);
            }
            if let Some(combat_regen) = ctx.probed_mod_or_unprobed(PROP_COMBAT_STAMINA_REGEN, -10.0) {
                b.prop(PROP_COMBAT_STAMINA_REGEN, combat_regen);
            }
            b.emit_extra_probed_mods(Some(true), &[PROP_STAMINA_REGEN, PROP_COMBAT_STAMINA_REGEN]);
        }
        // Decoy (401311): Enters Stealth, summons Decoy for 10s, transfers threat from up to 20 nearest enemies
        401_311 => {
            b.section("Effects (Self)");
            b.good("Stealth", "Activated");
            b.good("Decoy", "10s");
            b.sub_plain("Threat transfer", "Up to 20 enemies");
        }
        // Shadow Striking (401312): passive +5% Melee Crit; Shadow Form +50% Backstab Damage
        401_312 => {
            b.section("Effects (Self)");
            b.passive_gda();
            b.skill_group(401_310);
            b.sub_good("Backstab damage", "+50%");
        }
        // Pandemonium (401313): Confusion 10s (Mental resistance check), 5m
        401_313 => {
            b.section("Effects (Enemies)");
            b.plain("Confusion (Mental resistance check)", "10s");
            b.aoe_or("Radius", 5.0);
        }

        // =========================================================================
        // AWAKENING ARCHERY (4)
        // =========================================================================
        // Accuracy (402000): Attack, Damage Bonus, Ranged Crit Damage +(Dex-10); Ranged Crit Chance +(Dex-10)*0.5%
        402_000 => {
            b.section("Effects (Self)");
            b.prop_formula(ATTACK, dex_mod, "Max(0, Dexterity - 10)");
            b.prop_formula(PROP_DAMAGE_BONUS, dex_mod, "Max(0, Dexterity - 10)");
            b.prop_formula(RANGED_CRIT_CHANCE, dex_mod * 0.5, "Max(0, Dexterity - 10) x 0.5");
            b.prop_formula(PROP_CRIT_DAMAGE, dex_mod, "Max(0, Dexterity - 10)");
        }
        // Arrow Time (402001): Self -10 Regen/Combat Regen; Enemies -50% Move Speed (non-boss)
        402_001 => {
            b.section("Effects (Self)");
            b.prop(PROP_STAMINA_REGEN, -10.0);
            b.prop(PROP_COMBAT_STAMINA_REGEN, -10.0);
            b.section("Effects (Enemies)");
            b.bad("Movement speed", "-50%");
            b.sub_note("(Non-boss)");
            b.aoe_persistent(20_007, 5.0);
        }
        // Burst Shot (402002): Target 3x Crit bow hit; Area 1.5x Crit bow damage in 3m
        402_002 => {
            b.section("Effects (Target)");
            b.weapon_hit(Some("3x Crit"), ctx.probed_damage(0));
            b.section("Effects (Area)");
            b.plain("Splash damage", "1.5x crit damage");
            b.aoe_or("Radius", 3.0);
        }
        // Rain of Arrows (402003): Area (100 + Max(0, Dex - 10)) * 0.3 Physical Damage every 1s for 10s
        402_003 => {
            let dmg = (100.0 + dex_mod) * 0.3;
            b.section("Effects (Area)");
            b.plain_formula(
                "Physical damage",
                format!("{}/s", format_num(dmg)),
                "(100 + Max(0, Dexterity - 10)) x 0.3\n\nTicks every 1s",
            );
            b.sub_duration(10.0);
            b.aoe_persistent(20_008, 7.5);
        }

        // =========================================================================
        // AWAKENING DUAL-WEAPON (4)
        // =========================================================================
        // Twin Strikes (402100): 2 Guaranteed Crit main-hand hits; +50% Bleed (4s) w/ Find Vitals; Immobilize 6s if slowed by Low Blow
        402_100 => {
            b.section("Effects (Target)");
            b.weapon_hit(Some("main hand, Crit"), ctx.probed_damage(0));
            b.weapon_hit(
                Some("main hand, Crit"),
                ctx.probed_damage(1).or_else(|| ctx.probed_damage(0)),
            );
            if ctx.has_ability(402_101) {
                b.plain("Bleed damage", "50% of hit");
                b.sub_duration(4.0);
            }
            b.plain("Immobilize", "6s");
            b.sub_note("(If slowed by Low Blow)");
        }
        // Find Vitals (402101): passive_gda (vanilla `passive_abilities_gxa` has duplicate row 20017 -> resolves to
        // +5% Spirit Damage unless patched) + Twin Strikes 50% Bleed (4s)
        402_101 => {
            b.section("Effects (Self)");
            b.passive_gda();
            b.skill_group(402_100);
            b.sub_plain("Bleed damage", "50% of hit (4s)");
        }
        // Low Blow (402102): AoE melee hit (2.5m), -40% Move Speed & -23.1% Attack Speed (10s), Knockdown if bleeding
        402_102 => {
            b.section("Effects (Enemies)");
            b.weapon_hit(None, ctx.probed_damage(0));
            b.bad("Movement speed", "-40%");
            b.sub_duration(10.0);
            b.prop(PROP_ATTACK_SPEED, 0.3);
            b.sub_duration(10.0);
            b.note("Knockdown");
            b.sub_note("(If bleeding from Twin Strikes)");
            b.aoe_or("Radius", 2.5);
        }
        // Unending Flurry (402103): Self -20 Stamina/hit; Target rapid hits every 0.37s (Auto-Hit w/ Low Blow, Auto-Crit w/ Twin Strikes)
        402_103 => {
            b.section("Effects (Self)");
            b.bad("Stamina per strike", "-20");
            b.section("Effects (Target)");
            b.plain("Strike interval", "0.37s");
            b.good("Hit", "Automatic");
            b.sub_note("(vs. Low Blow)");
            b.good("Critical hit", "Automatic");
            b.sub_note("(vs. Twin Strikes bleed)");
        }

        // =========================================================================
        // AWAKENING TWO-HANDED (4)
        // =========================================================================
        // Sweeping Strike (402200): Target Guaranteed Crit; Cone (60° / 10m) normal hit + Knockdown (Phys resist)
        402_200 => {
            b.section("Effects (Target)");
            b.weapon_hit(Some("Crit"), ctx.probed_damage(0));
            b.section("Effects (Enemies)");
            b.plain("Cone damage", "Normal weapon hit");
            b.note("Knockdown (Physical resistance check)");
            b.aoe_or("Cone length", 10.0);
        }
        // Two-Handed Impact (402201): Self -20 Regen/Combat Regen; Enemies 2m weapon damage shockwave on hit
        402_201 => {
            b.section("Effects (Self)");
            b.prop(PROP_STAMINA_REGEN, -20.0);
            b.prop(PROP_COMBAT_STAMINA_REGEN, -20.0);
            b.section("Effects (Enemies)");
            b.plain("Shockwave on hit", "Weapon damage");
            b.sub_plain("Radius", "2m");
        }
        // Onslaught (402202): 5 advancing 2.5m sweeping attacks
        402_202 => {
            b.section("Effects (Enemies)");
            b.weapon_hit(Some("per sweep"), ctx.probed_damage(0));
            b.plain("Sweeps", "5");
            b.aoe_or("Radius", 2.5);
        }
        // Reaving Storm (402203): Self -20 Stamina/swing; Enemies continuous 3m arcs
        402_203 => {
            b.section("Effects (Self)");
            b.bad("Stamina per swing", "-20");
            b.section("Effects (Enemies)");
            b.plain("Continuous arcs", "Weapon damage");
            b.sub_plain("Radius", "3m");
        }

        // =========================================================================
        // AWAKENING WEAPON & SHIELD (4)
        // =========================================================================
        // Juggernaut (402300): Self -10 Stamina/knockback; Enemies Knockback while moving (Phys resist, non-Boss)
        402_300 => {
            b.section("Effects (Self)");
            b.bad("Stamina per knockback", "-10");
            b.section("Effects (Enemies)");
            b.note("Knockback (Physical resistance check)");
            b.sub_note("(While moving)");
            b.aoe_persistent(20_010, 1.0);
        }
        // Carapace (402301): Self flat Damage Absorption per hit = Max(0, Con - 10) * 0.75 for 20s; +10s Damage Immunity w/ Bulwark (402303)
        402_301 => {
            let absorb = con_mod * 0.75;
            b.section("Effects (Self)");
            b.good_formula(
                "Damage absorbed per hit",
                format_num(absorb),
                "Max(0, Constitution - 10) x 0.75",
            );
            b.sub_duration(20.0);
            if ctx.has_ability(402_303) {
                b.good("Damage", "Immune");
                b.sub_duration(10.0);
            }
        }
        // Air of Insolence (402302): Enemies +20 Threat every 3s
        402_302 => {
            b.section("Effects (Enemies)");
            b.bad("Threat", "+20 / 3s");
            b.aoe_persistent(20_000, 7.5);
        }
        // Bulwark of the Ages (402303): Carapace grants Damage Immunity for first 10s
        402_303 => {
            b.section("Effects (Self)");
            b.skill_group(402_301);
            b.sub_good("Damage", "Immune (10s)");
        }

        // =========================================================================
        // AWAKENING SKILLS (12)
        // =========================================================================
        // Runecrafting (410000..=410003)
        410_000..=410_003 => {
            let rank = ctx.ability - 409_999;
            b.section("Effects (Self)");
            b.plain("Rune tier", rank.to_string());
        }
        // Vitality (410100..=410103) & Clarity (410200..=410203)
        410_100..=410_103 | 410_200..=410_203 => {
            b.section("Effects (Self)");
            b.passive_gda();
        }

        // =========================================================================
        // AWAKENING CONSUMABLES (`gxa_item.ncs`)
        // =========================================================================
        // Superb / Ethereal Health Poultice (430010, 430012): (50 + Spellpower) * 6
        430_010 | 430_012 => {
            let heal = (50.0 + sp) * 6.0;
            b.section("Effects (Self)");
            b.good_formula("Health", format!("+{}", format_num(heal)), "(50 + Spellpower) x 6");
        }
        // Master Health Poultice (430011): (50 + Spellpower) * 8
        430_011 => {
            let heal = (50.0 + sp) * 8.0;
            b.section("Effects (Self)");
            b.good_formula("Health", format!("+{}", format_num(heal)), "(50 + Spellpower) x 8");
        }
        // Superb / Ethereal Lyrium Potion (430020, 430022): 300 + Spellpower * 0.5
        430_020 | 430_022 => {
            let mana = 300.0 + sp * 0.5;
            b.section("Effects (Self)");
            b.good_formula("Mana", format!("+{}", format_num(mana)), "300 + Spellpower x 0.5");
        }
        // Master Lyrium Potion (430021): 400 + Spellpower * 0.5
        430_021 => {
            let mana = 400.0 + sp * 0.5;
            b.section("Effects (Self)");
            b.good_formula("Mana", format!("+{}", format_num(mana)), "400 + Spellpower x 0.5");
        }
        // Stamina Draughts (430030..=430036): 50 / 100 / 150 / 200 / 300 / 400 / 300 + Spellpower * 0.5
        430_030..=430_036 => {
            let base = match ctx.ability {
                430_030 => 50.0,
                430_031 => 100.0,
                430_032 => 150.0,
                430_033 => 200.0,
                430_034 | 430_036 => 300.0,
                _ => 400.0,
            };
            let stam = base + sp * 0.5;
            b.section("Effects (Self)");
            b.good_formula(
                "Stamina",
                format!("+{}", format_num(stam)),
                &format!("{} + Spellpower x 0.5", format_num(base)),
            );
        }
        // Dispel Grenade (430040)
        430_040 => {
            b.section("Effects (Area)");
            b.note("Dispels magical effects");
            b.aoe_or("Radius", 2.5);
        }
        // Elemental Grenade (430041): 30 each Fire, Cold, Electricity, Nature, Spirit (150 total)
        430_041 => {
            b.section("Effects (Area)");
            b.plain("Fire damage", "30");
            b.plain("Cold damage", "30");
            b.plain("Electricity damage", "30");
            b.plain("Nature damage", "30");
            b.plain("Spirit damage", "30");
            b.aoe_or("Radius", 2.5);
        }
        // Dispel Coating (430050, itemprps 401012): no effect in vanilla `rules_core.ncs`; modded/fixed
        // `EVENT_TYPE_ITEM_ONHIT` scripts (e.g. `iohmanager.ncs`) dispel magical effects on hit.
        430_050 => {
            if ctx.probed_dispelled() {
                b.section("Effects (Enemies)");
                b.note("Dispels magical effects");
                b.sub_note("(On hit)");
                b.duration(60.0);
            }
        }
        // Elemental Coating (430051, itemprps 401013): vanilla `rules_core.ncs` 0x1d1d3 matches 401013 in the dispel
        // branch; modded/fixed `EVENT_TYPE_ITEM_ONHIT` scripts deal elemental damage on hit instead.
        430_051 => {
            let probed_dmgs: Vec<(i32, f32)> = ctx
                .probed
                .map_or_default(|p| p.damages.iter().map(|d| (d.damage_type, d.amount)).collect());
            if ctx.probed.is_some() && !ctx.probed_dispelled() && !probed_dmgs.is_empty() {
                b.section("Effects (Self)");
                for (dtype, amount) in probed_dmgs {
                    let elem = super::super::probe::damage_type_label(dtype);
                    let label = if elem.is_empty() {
                        crate::i18n::tr("Melee damage").into_owned()
                    } else {
                        let elem_tr = crate::i18n::tr(elem).to_lowercase();
                        crate::i18n::trf("Melee {0} damage", &[&elem_tr])
                    };
                    b.good(&label, format!("+{}", format_num(amount)));
                }
                b.duration(60.0);
            } else if ctx.probed.is_none() || ctx.probed_dispelled() {
                b.section("Effects (Enemies)");
                b.note("Dispels magical effects");
                b.sub_note("(On hit)");
                b.duration(60.0);
            }
        }
        // Dworkin the Mad's Explosives (430120): 120 Fire Damage + 120 Fire DoT (5s) + Knockback (normal rank), 5m
        430_120 => {
            b.section("Effects (Area)");
            b.plain("Fire damage", "120");
            b.plain("Fire damage (burn)", "120");
            b.sub_duration(5.0);
            b.note("Knockback");
            b.sub_note("(Normal rank)");
            b.aoe_or("Radius", 5.0);
        }
        // Dworkin's High Explosives (430121): 240 Fire Damage + 240 Fire DoT (5s) + Knockback (non-boss), 10m
        430_121 => {
            b.section("Effects (Area)");
            b.plain("Fire damage", "240");
            b.plain("Fire damage (burn)", "240");
            b.sub_duration(5.0);
            b.note("Knockback");
            b.sub_note("(Non-boss)");
            b.aoe_or("Radius", 10.0);
        }

        _ => return false,
    }
    true
}
