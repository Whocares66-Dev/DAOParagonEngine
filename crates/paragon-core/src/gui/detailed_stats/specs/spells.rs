//! Script-audited structured specifications for abilities (all 64 base Magic School spells):
//! - Creation (16), Primal (16), Entropy (16), Spirit (16)
//!
//! Every formula is audited directly from Dragon Age: Origins' compiled `.ncs` spell scripts (`spell_singletarget`,
//! `spell_modal`, `spell_aoe_instant`, `spell_aoe_duration`, `spell_cone`, `spell_blizzard`, `spell_chainlightning`,
//! `spell_drainlife`, `spell_drainmana`, `spell_deathmagic`, `spell_deathsyphon`, `spell_grease`,
//! `spell_stingingswarm`) and evaluated dynamically against the inspected creature's live Spellpower, elemental damage
//! bonuses, active modals (`Spell Might`, `Blood Magic`), and loaded M2DA tables (`abi_base`, `persistent`).

use paragon_types::constants::property::{ARMOR, ARMOR_PENETRATION, ATTACK, DEFENSE, LEVEL, SPELLPOWER};

use super::{EffectSection, SpecBuilder, combo_name, sp_elem_damage};
use crate::gui::detailed_stats::format::{format_num, property_name};
use crate::gui::detailed_stats::props::{
    PROP_ATTACK_SPEED, PROP_COMBAT_HEALTH_REGEN, PROP_COMBAT_MANA_REGEN, PROP_DAMAGE_BONUS_COLD,
    PROP_DAMAGE_BONUS_ELECTRICITY, PROP_DAMAGE_BONUS_FIRE, PROP_DAMAGE_BONUS_NATURE, PROP_DAMAGE_BONUS_SPIRIT,
    PROP_FATIGUE, PROP_MANA_REGEN, PROP_MENTAL_RESISTANCE, PROP_MISSILE_DEFLECTION, PROP_PHYSICAL_RESISTANCE,
    PROP_RANGED_AIM_SPEED, PROP_RES_FIRE as PROP_FIRE_RESISTANCE, PROP_SPELL_RESISTANCE,
};

const ABILITY_BLOOD_MAGIC: i32 = 10_700;
const ABILITY_SPELL_MIGHT: i32 = 17_001;

/// `summons.gda` M2DA table ID (`TABLE_SUMMONS` in `spell_modal.ncs`) and row ID for Animated Dead.
const TABLE_SUMMONS: i32 = 1000;
const SUMMON_ANIMATED_DEAD: i32 = 4;

/// Official Dragon Age: Origins Spell Combination talk-table StrRefs (Codex titles).
const COMBO_GREASE_FIRE: i32 = 373_436;
const COMBO_PARALYSIS_EXPLOSION: i32 = 373_438;
const COMBO_STORM_OF_THE_CENTURY: i32 = 373_444;
const COMBO_FLAME_QUENCHER: i32 = 373_446;
const COMBO_SHOCKWAVE: i32 = 373_559;
const COMBO_IMPROVED_DRAIN: i32 = 373_563;
const COMBO_NIGHTMARE: i32 = 373_591;
const COMBO_ENTROPIC_DEATH: i32 = 398_988;
const COMBO_ADVANCED_REANIMATION: i32 = 401_692;

/// Computes `floor(clamp(Spellpower / div, min_val, max_val))` for weapon-buff modals.
fn sp_weapon_buff(sp: f32, div: f32, min_val: f32, max_val: f32) -> (f32, String) {
    let val = (sp / div).clamp(min_val, max_val).floor();
    let formula = format!(
        "Floor(Spellpower / {})\nMin: {}\nMax: {}",
        format_num(div),
        format_num(min_val),
        format_num(max_val.floor()),
    );
    (val, formula)
}

/// Populates `b` if `b.ctx.ability` has a audited spell spec; returns `true` when handled.
pub(super) fn build(b: &mut SpecBuilder<'_>) -> bool {
    let sp = b.ctx.spellpower();
    match b.ctx.ability {
        // =====================================================================
        // CREATION (16)
        // =====================================================================
        // Heal (spell_singletarget 10104): heals (100 + Spellpower) * 0.4
        10_104 => {
            let heal = (100.0 + sp) * 0.4;
            b.good_formula("Health", format!("+{}", format_num(heal)), "(100 + Spellpower) x 0.4");
        }
        // Rejuvenate (spell_singletarget 10200): +8 Mana/Stamina Regen (in & out of combat) for 10s
        10_200 => {
            b.prop(PROP_MANA_REGEN, b.ctx.probed_mod(PROP_MANA_REGEN, 8.0));
            b.prop(PROP_COMBAT_MANA_REGEN, b.ctx.probed_mod(PROP_COMBAT_MANA_REGEN, 8.0));
            b.duration(b.ctx.probed_mod_dur(PROP_MANA_REGEN, 10.0));
        }
        // Regeneration (spell_singletarget 10210): (100 + Spellpower) total over 10s (1/10 under Blood Magic)
        // `properties.gda` row 28 caps Combat Health Regen at +20 per 2s tick (+10/s in combat).
        10_210 => {
            let blood = b.ctx.is_modal_active(ABILITY_BLOOD_MAGIC);
            let total = if blood { (100.0 + sp) * 0.1 } else { 100.0 + sp };
            let per_sec = total / 10.0;
            let rate_formula = if blood {
                "(100 + Spellpower) / 100 (Blood Magic)\n\nCombat cap: +10/s (+20 per 2s tick)"
            } else {
                "(100 + Spellpower) / 10\n\nCombat cap: +10/s (+20 per 2s tick)"
            };
            b.good_formula("Health regen", format!("+{}/s", format_num(per_sec)), rate_formula);
            b.duration(10.0);
        }
        // Mass Rejuvenation (spell_singletarget 10207): Party +5 Mana/Stamina Regen (in & out of combat) for 15s
        10_207 => {
            b.section(EffectSection::Party);
            b.prop(PROP_MANA_REGEN, b.ctx.probed_mod(PROP_MANA_REGEN, 5.0));
            b.prop(PROP_COMBAT_MANA_REGEN, b.ctx.probed_mod(PROP_COMBAT_MANA_REGEN, 5.0));
            b.duration(b.ctx.probed_mod_dur(PROP_MANA_REGEN, 15.0));
        }
        // Heroic Offense (spell_singletarget 10206): +(100 + Spellpower) * 0.1 Attack for 20s
        10_206 => {
            let atk = (100.0 + sp) * 0.1;
            b.prop_formula(ATTACK, atk, "(100 + Spellpower) x 0.1");
            b.duration(b.ctx.probed_mod_dur(ATTACK, 20.0));
        }
        // Heroic Aura (spell_singletarget 10202): +30 Missile Deflection for 20s
        10_202 => {
            b.probed_prop(PROP_MISSILE_DEFLECTION, 30.0);
            b.duration(b.ctx.probed_mod_dur(PROP_MISSILE_DEFLECTION, 20.0));
        }
        // Heroic Defense (spell_singletarget 10203): +(100 + Spellpower) * 0.2 Defense, +(100 + Spellpower) * 0.1 Resistances, +5% Fatigue, 20s
        10_203 => {
            let def = (100.0 + sp) * 0.2;
            let res = (100.0 + sp) * 0.1;
            b.prop_formula(DEFENSE, def, "(100 + Spellpower) x 0.2");
            b.good_formula(
                "Elemental resistances",
                format!("+{}%", format_num(res)),
                "(100 + Spellpower) x 0.1",
            );
            b.prop_formula(PROP_PHYSICAL_RESISTANCE, res, "(100 + Spellpower) x 0.1");
            b.probed_prop(PROP_FATIGUE, 5.0);
            b.duration(b.ctx.probed_mod_dur(DEFENSE, 20.0));
        }
        // Haste (spell_modal 10208): Self Combat Mana Regen; Party Movement Speed, Attack Speed, Attack (and Ranged Aim Speed in vanilla)
        10_208 => {
            b.section(EffectSection::Self_);
            b.probed_prop(PROP_COMBAT_MANA_REGEN, -3.0);
            b.section(EffectSection::Party);
            b.signed("Movement speed", b.ctx.probed_movement_pct(30.0), true, true);
            b.prop(PROP_ATTACK_SPEED, b.ctx.probed_mod(PROP_ATTACK_SPEED, -0.25));
            b.prop(ATTACK, b.ctx.probed_mod(ATTACK, -5.0));
            if let Some(aim) = b.ctx.probed_mod_or_unprobed(PROP_RANGED_AIM_SPEED, 0.8) {
                b.prop(PROP_RANGED_AIM_SPEED, aim);
            }
            b.emit_extra_probed_mods(
                None,
                &[PROP_COMBAT_MANA_REGEN, PROP_ATTACK_SPEED, ATTACK, PROP_RANGED_AIM_SPEED],
            );
        }
        // Glyph of Paralysis (spell_singletarget 11001, trap 301): Paralyze 10s (Physical resist), 2.5m, 60s;
        // Paralysis Explosion (w/ Glyph of Repulsion): Automatic Paralyze 20s (area, hits allies), 7.5m
        11_001 => {
            b.section(EffectSection::Enemies);
            b.plain("Paralyze (Physical resistance check)", "10s");
            b.aoe_or("Radius", 2.5);
            b.duration(b.ctx.probed_aoe_dur(60.0));
            b.blank_line();
            let cname = combo_name(b, COMBO_PARALYSIS_EXPLOSION, "Paralysis Explosion");
            b.note(&crate::i18n::trf("{0} (w/ Glyph of Repulsion)", &[&cname]));
            b.sub_plain("Paralyze", "20s");
            b.sub_sub_note("(Automatic, hits allies)");
            b.sub_plain("Radius", "7.5m");
        }
        // Glyph of Warding (spell_aoe_duration 10601, aoe 230): Allies +30 Defense, +50 Mental Res, +30 Missile Deflection, 20s
        10_601 => {
            b.section(EffectSection::Allies);
            b.probed_prop(DEFENSE, 30.0);
            b.probed_prop(PROP_MENTAL_RESISTANCE, 50.0);
            b.probed_prop(PROP_MISSILE_DEFLECTION, 30.0);
            b.aoe_persistent(230, 2.5);
            b.duration(b.ctx.probed_aoe_dur(20.0));
        }
        // Glyph of Repulsion (spell_aoe_duration 17000): Knockback enemies (Physical resist), 2.5m, 20s;
        // Paralysis Explosion (w/ Glyph of Paralysis): Automatic Paralyze 20s (area, hits allies), 7.5m
        17_000 => {
            b.section(EffectSection::Enemies);
            b.note("Knockback (Physical resistance check)");
            b.aoe_or("Radius", 2.5);
            b.duration(b.ctx.probed_aoe_dur(20.0));
            b.blank_line();
            let cname = combo_name(b, COMBO_PARALYSIS_EXPLOSION, "Paralysis Explosion");
            b.note(&crate::i18n::trf("{0} (w/ Glyph of Paralysis)", &[&cname]));
            b.sub_plain("Paralyze", "20s");
            b.sub_sub_note("(Automatic, hits allies)");
            b.sub_plain("Radius", "7.5m");
        }
        // Glyph of Neutralization (spell_aoe_duration 17028): Dispels magic, drains all Mana, blocks Mana Regen & Spells, 20s
        17_028 => {
            b.section(EffectSection::Area);
            b.note("Dispels magical effects");
            b.note("Drains all Mana and blocks Mana regen");
            b.good("Spells", "Immune");
            b.aoe_or("Radius", 2.5);
            b.duration(b.ctx.probed_aoe_dur(20.0));
        }
        // Spell Wisp (spell_modal 11006): +(100 + Spellpower) * 0.05 Spellpower
        11_006 => {
            let bonus = (100.0 + sp) * 0.05;
            b.prop_formula(SPELLPOWER, bonus, "(100 + Spellpower) x 0.05");
        }
        // Grease (spell_grease 11113, aoe 203): -50% Move Speed + Knockdown (Physical resist), 20s;
        // Grease Fire (aoe 204, sys_comboeffects.ncs): flat 30 Fire DoT over 20s (ticks every 1.5s, no SP scaling)
        11_113 => {
            let fire_bonus = b.ctx.prop_total(PROP_DAMAGE_BONUS_FIRE);
            let fire_mult = b.ctx.elem_damage_mult(PROP_DAMAGE_BONUS_FIRE);
            let fire_dmg = 30.0 * fire_mult;
            let fire_formula = if fire_bonus.abs() >= 0.005 {
                format!(
                    "30 x {} (Fire Damage Bonus +{}%)\n\nOver 20s (ticks every 1.5s)",
                    format_num(fire_mult),
                    format_num(fire_bonus)
                )
            } else {
                "30\n\nOver 20s (ticks every 1.5s)".to_owned()
            };
            b.movement_speed(-50.0);
            b.note("Knockdown (Physical resistance check)");
            b.aoe_persistent(203, 7.5);
            b.duration(b.ctx.probed_aoe_dur(20.0));
            b.blank_line();
            let cname = combo_name(b, COMBO_GREASE_FIRE, "Grease Fire");
            b.note(&crate::i18n::trf("{0} (w/ Fire spells)", &[&cname]));
            b.sub_plain_formula("Fire damage", format_num(fire_dmg), &fire_formula);
            b.sub_duration(20.0);
        }
        // Spellbloom (spell_aoe_duration 11005, aoe 215): +3 Mana Regen (in & out of combat) to Mana users in 10m for 20s
        11_005 => {
            b.section(EffectSection::Area);
            b.probed_prop(PROP_MANA_REGEN, 3.0);
            b.probed_prop(PROP_COMBAT_MANA_REGEN, 3.0);
            b.sub_note("(Mana users only)");
            b.aoe_persistent(215, 10.0);
            b.duration(b.ctx.probed_aoe_dur(20.0));
        }
        // Stinging Swarm (spell_stingingswarm 12008): (100 + Spellpower) Nature Damage over 10s (ticks every 1.5s);
        // jumps on death up to Max(1, Floor(Spellpower / 10)) times within 10m
        12_008 => {
            let (total, formula) = sp_elem_damage(b, 1.0, Some((PROP_DAMAGE_BONUS_NATURE, "Nature")));
            let max_jumps = (sp / 10.0).floor().max(1.0);
            b.plain_formula(
                "Nature damage",
                format_num(total),
                &format!("{formula}\n\nOver 10s (ticks every 1.5s)"),
            );
            b.duration(10.0);
            b.blank_line();
            b.note("On death");
            b.sub_note("Jumps to nearby enemy");
            b.sub_plain_formula("Max jumps", format_num(max_jumps), "Max(1, Floor(Spellpower / 10))");
            b.sub_plain("Radius", "10m");
        }

        // =====================================================================
        // PRIMAL (16)
        // =====================================================================
        // Flame Blast (spell_cone 10001): (100 + Spellpower) * 0.45 Fire Damage over 5.5s (ticks every 1.5s), Cone 10m / 35°
        10_001 => {
            let (dmg, formula) = sp_elem_damage(b, 0.45, Some((PROP_DAMAGE_BONUS_FIRE, "Fire")));
            b.plain_formula(
                "Fire damage",
                format_num(dmg),
                &format!("{formula}\n\nOver 5.5s (ticks every 1.5s)"),
            );
            b.duration(5.5);
            b.aoe_or("Cone length", 10.0);
        }
        // Flaming Weapons (spell_modal 10204, itemprps 3000 Float0=2.0): Party Melee +2 * Floor(Clamp(SP / 7.5, 1, 10)) Fire Damage
        10_204 => {
            let (power, _) = sp_weapon_buff(sp, 7.5, 1.0, 10.0);
            let scale = b.ctx.tables.m2da_float(107, "Float0", 3000, "").unwrap_or(2.0);
            let dmg = power * scale;
            let formula = if (scale - 1.0).abs() >= 0.005 {
                format!(
                    "{} x Floor(Spellpower / 7.5)\nMin: {}\nMax: {}",
                    format_num(scale),
                    format_num(scale),
                    format_num(10.0 * scale)
                )
            } else {
                "Floor(Spellpower / 7.5)\nMin: 1\nMax: 10".to_owned()
            };
            b.section(EffectSection::Party);
            b.good_formula("Melee fire damage", format!("+{}", format_num(dmg)), &formula);
        }
        // Fireball (spell_aoe_instant 10003): (100 + Spellpower) * 0.3 Fire + Burn over 5s (ticks every 1.5s) + Knockdown, 7.5m
        10_003 => {
            let (dmg, formula) = sp_elem_damage(b, 0.3, Some((PROP_DAMAGE_BONUS_FIRE, "Fire")));
            b.plain_formula("Fire damage", format_num(dmg), &formula);
            b.plain_formula(
                "Fire damage (burn)",
                format_num(dmg),
                &format!("{formula}\n\nOver 5s (ticks every 1.5s)"),
            );
            b.sub_duration(5.0);
            b.note("Knockdown (Physical resistance check)");
            b.aoe_or("Radius", 7.5);
        }
        // Inferno (spell_aoe_duration 10002, aoe 224): applies 4s Fire DoT dealing (100 + Spellpower) * 0.4 total
        // over 4s (= 40 + 0.4 * Spellpower, refreshed every 4.05s while in area), 10m, 30s
        10_002 => {
            let (dmg, formula) = sp_elem_damage(b, 0.4, Some((PROP_DAMAGE_BONUS_FIRE, "Fire")));
            b.plain_formula(
                "Fire damage",
                format!("{} / 4.05s", format_num(dmg)),
                &format!("{formula}\n\n4s burn, refreshes every 4.05s"),
            );
            b.aoe_persistent(224, 10.0);
            b.duration(30.0);
        }
        // Rock Armor (spell_modal 11002): +clamp(Spellpower * 0.25, 2, 12.25) Armor
        11_002 => {
            let armor = (sp * 0.25).clamp(2.0, 12.25);
            b.prop_formula(ARMOR, armor, "Spellpower x 0.25\nMin: 2\nMax: 12.25");
        }
        // Stonefist (spell_singletarget 12004): (100 + Spellpower) * 0.3 Physical Damage + Automatic Knockdown
        12_004 => {
            let (dmg, formula) = sp_elem_damage(b, 0.3, None);
            b.plain_formula("Physical damage", format_num(dmg), &formula);
            b.note("Knockdown");
            b.sub_note("(Automatic)");
            b.blank_line();
            b.shatter_combo();
        }
        // Earthquake (spell_aoe_duration 11116): -40% Movement Speed, Knockdown every 4.05s while moving
        // (Automatic vs. normal; Physical resistance check vs. lieutenant+), 10m, 20s
        11_116 => {
            b.movement_speed(-40.0);
            b.plain("Knockdown", "Every 4.05s");
            b.sub_note("(While moving)");
            b.sub_note("(Automatic vs. normal)");
            b.sub_note("(Physical resistance check vs. lieutenant+)");
            b.aoe_or("Radius", 10.0);
            b.duration(b.ctx.probed_aoe_dur(20.0));
        }
        // Petrify (spell_singletarget 11124): Petrify 20s (Physical resistance check)
        11_124 => {
            b.plain(
                "Petrify (Physical resistance check)",
                format!("{}s", format_num(b.ctx.probed_status_dur("Petrify", 20.0))),
            );
            b.note("Target can be shattered");
        }
        // Winter's Grasp (spell_singletarget 13001): (100 + Spellpower) * 0.36 Cold + Freeze 2.5s (level-based chance)
        // in vanilla, or solid shatterable Freeze (Paralyze + Petrify, Physical resistance check, e.g. 8s under Dain's
        // Fixes) when probed.
        13_001 => {
            let (dmg, formula) = sp_elem_damage(b, 0.36, Some((PROP_DAMAGE_BONUS_COLD, "Cold")));
            b.plain_formula("Cold damage", format_num(dmg), &formula);
            let petrify_dur = b
                .ctx
                .probed
                .and_then(|p| p.statuses.iter().find(|s| s.name == "Petrify"))
                .and_then(|s| s.duration_secs);
            if let Some(dur) = petrify_dur {
                b.plain("Freeze (Physical resistance check)", format!("{}s", format_num(dur)));
                b.movement_speed(-20.0);
                b.sub_note("(If resisted)");
                b.sub_duration(b.ctx.probed_movement_dur(5.0));
                b.note("Target can be shattered");
            } else {
                b.plain_formula("Freeze", "2.5s", "Chance: Max(5%, 100% - Target Level x 5%)");
                b.movement_speed(-20.0);
                b.sub_note("(If resisted)");
                b.sub_duration(b.ctx.probed_movement_dur(5.0));
            }
        }
        // Frost Weapons (spell_modal 11007): Party Melee +floor(clamp(Spellpower / 7.5, 1, 10)) Cold Damage
        11_007 => {
            let (dmg, formula) = sp_weapon_buff(sp, 7.5, 1.0, 10.0);
            b.section(EffectSection::Party);
            b.good_formula("Melee cold damage", format!("+{}", format_num(dmg)), &formula);
        }
        // Cone of Cold (spell_cone 13002): (100 + Spellpower) * 0.34 Cold + Freeze 8s (else -40% Move Speed), Cone 10m / 35°
        13_002 => {
            let (dmg, formula) = sp_elem_damage(b, 0.34, Some((PROP_DAMAGE_BONUS_COLD, "Cold")));
            b.plain_formula("Cold damage", format_num(dmg), &formula);
            b.plain(
                "Freeze (Physical resistance check)",
                format!("{}s", format_num(b.ctx.probed_status_dur("Petrify", 8.0))),
            );
            b.movement_speed(-40.0);
            b.sub_note("(If resisted)");
            b.note("Target can be shattered");
            b.aoe_or("Cone length", 10.0);
        }
        // Blizzard (spell_blizzard 13000, aoe 206): (100 + Spellpower) * 0.1 Cold every 2.05s, -20% Move Speed,
        // +50% Fire Res, +10 Def, Knockdown, Freeze 4s on 3rd tick (or -50% Move Speed on elites/bosses), 10m, 30s
        13_000 => {
            let (tick, formula) = sp_elem_damage(b, 0.1, Some((PROP_DAMAGE_BONUS_COLD, "Cold")));
            let (storm_tick, storm_formula) =
                sp_elem_damage(b, 0.4, Some((PROP_DAMAGE_BONUS_ELECTRICITY, "Electricity")));
            let storm_rad = b.ctx.persistent_radius(233);
            let storm_rad = if storm_rad > 0.0 { storm_rad } else { 20.0 };
            b.plain_formula(
                "Cold damage",
                format!("{} / 2s", format_num(tick)),
                &format!("{formula}\n\nTicks every 2.05s"),
            );
            b.movement_speed(-20.0);
            b.probed_prop(PROP_FIRE_RESISTANCE, 50.0);
            b.probed_prop(DEFENSE, 10.0);
            b.note("Knockdown (Physical resistance check)");
            b.plain("Freeze (Physical resistance check)", "4s");
            b.sub_note("(On 3rd tick)");
            b.sub_note("(-50% movement speed vs. lieutenant+)");
            b.aoe_or("Radius", 10.0);
            b.duration(b.ctx.probed_aoe_dur(30.0));
            b.blank_line();
            let storm_name = combo_name(b, COMBO_STORM_OF_THE_CENTURY, "Storm of the Century");
            b.note(&crate::i18n::trf("{0} (w/ Tempest + Spell Might)", &[&storm_name]));
            b.sub_plain_formula(
                "Electricity damage",
                format!("{} / 2s", format_num(storm_tick)),
                &format!("{storm_formula}\n\nTicks every 2.05s (-100 caster Mana)"),
            );
            b.sub_plain("Radius", format!("{}m", format_num(storm_rad)));
            b.sub_duration(30.0);
            b.blank_line();
            let quench_name = combo_name(b, COMBO_FLAME_QUENCHER, "Flame-Quencher");
            let gf_name = combo_name(b, COMBO_GREASE_FIRE, "Grease Fire");
            b.note(&crate::i18n::trf("{0} (vs. {1})", &[&quench_name, &gf_name]));
            b.sub_note(&crate::i18n::trf("Extinguishes {0}", &[&gf_name]));
        }
        // Lightning (spell_singletarget 14001): (100 + Spellpower) * 0.3 Electricity Damage
        14_001 => {
            let (dmg, formula) = sp_elem_damage(b, 0.3, Some((PROP_DAMAGE_BONUS_ELECTRICITY, "Electricity")));
            b.plain_formula("Electricity damage", format_num(dmg), &formula);
        }
        // Shock (spell_cone 14000): (100 + Spellpower) * 0.4 Electricity Damage, Cone 10m / 35°
        14_000 => {
            let (dmg, formula) = sp_elem_damage(b, 0.4, Some((PROP_DAMAGE_BONUS_ELECTRICITY, "Electricity")));
            b.plain_formula("Electricity damage", format_num(dmg), &formula);
            b.aoe_or("Cone length", 10.0);
        }
        // Tempest (spell_aoe_duration 14002, aoe 213): (100 + Spellpower) * 0.1 Electricity every 2s, 10m, 30s
        14_002 => {
            let (tick, formula) = sp_elem_damage(b, 0.1, Some((PROP_DAMAGE_BONUS_ELECTRICITY, "Electricity")));
            let (storm_tick, storm_formula) =
                sp_elem_damage(b, 0.4, Some((PROP_DAMAGE_BONUS_ELECTRICITY, "Electricity")));
            let storm_rad = b.ctx.persistent_radius(233);
            let storm_rad = if storm_rad > 0.0 { storm_rad } else { 20.0 };
            b.plain_formula(
                "Electricity damage",
                format!("{} / 2s", format_num(tick)),
                &format!("{formula}\n\nTicks every 2s"),
            );
            b.aoe_or("Radius", 10.0);
            b.duration(30.0);
            b.blank_line();
            let storm_name = combo_name(b, COMBO_STORM_OF_THE_CENTURY, "Storm of the Century");
            b.note(&crate::i18n::trf("{0} (w/ Blizzard + Spell Might)", &[&storm_name]));
            b.sub_plain_formula(
                "Electricity damage",
                format!("{} / 2s", format_num(storm_tick)),
                &format!("{storm_formula}\n\nTicks every 2.05s (-100 caster Mana)"),
            );
            b.sub_plain("Radius", format!("{}m", format_num(storm_rad)));
            b.sub_duration(30.0);
        }
        // Chain Lightning (spell_chainlightning 10211): vanilla deals unscaled `20 / (nJump + 1)` with jump 1 repeating
        // `nJump = 0` (20, 20, 10, 6.67, 5); modded/fixed scripts (e.g. Dain's Fixes) scale with Spellpower
        // `((100 + Spellpower) x 0.2) / (nJump + 1)` and increment jump 1 cleanly (initial, /2, /3, /4).
        10_211 => {
            let bonus = b.ctx.prop_total(PROP_DAMAGE_BONUS_ELECTRICITY);
            let mult = 1.0 + bonus / 100.0;
            let sp_scaled_base = (100.0 + sp) * 0.2;
            let (base_dmg, base_expr, fixed_jumps) = match b.ctx.probed_damage(0) {
                Some(p) if (p - 20.0).abs() > 0.5 && (p - sp_scaled_base).abs() <= 0.5 => {
                    (sp_scaled_base, "((100 + Spellpower) x 0.2)".to_owned(), true)
                }
                Some(p) if (p - 20.0).abs() > 0.5 => (p, format_num(p), true),
                _ => (20.0, "20".to_owned(), false),
            };
            let jump_formula = |n_jump: usize, note: Option<&str>| -> String {
                let raw = format!("{base_expr} / ({n_jump} + 1)");
                let scaled = if bonus.abs() >= 0.005 {
                    format!(
                        "{raw} x {} (Electricity Damage Bonus +{}%)",
                        format_num(mult),
                        format_num(bonus)
                    )
                } else {
                    raw
                };
                match note {
                    Some(n) => format!("{scaled}\n\n{n}"),
                    None => scaled,
                }
            };
            let jumps: &[(&str, usize, Option<&str>)] = if fixed_jumps {
                &[
                    ("Electricity damage (initial)", 0, None),
                    ("Electricity damage (jump 1)", 1, None),
                    ("Electricity damage (jump 2)", 2, None),
                    ("Electricity damage (jump 3)", 3, None),
                ]
            } else {
                &[
                    ("Electricity damage (initial)", 0, None),
                    (
                        "Electricity damage (jump 1)",
                        0,
                        Some("Jump counter starts at 0 on first fork"),
                    ),
                    ("Electricity damage (jump 2)", 1, None),
                    ("Electricity damage (jump 3)", 2, None),
                    ("Electricity damage (jump 4)", 3, None),
                ]
            };
            for &(label, n_jump, note) in jumps {
                let val = (base_dmg / (n_jump + 1) as f32) * mult;
                b.plain_formula(label, format_num(val), &jump_formula(n_jump, note));
            }
            b.plain("Fork radius", "10m");
        }

        // =====================================================================
        // ENTROPY (16)
        // =====================================================================
        // Weakness (spell_singletarget 11106): -10 Attack, -10 Defense, -20% Move Speed (phys resist), 20s
        11_106 => {
            b.probed_prop(ATTACK, -10.0);
            b.probed_prop(DEFENSE, -10.0);
            b.movement_speed_tag("Physical resistance check", -20.0);
            b.duration(b.ctx.probed_mod_dur(ATTACK, 20.0));
        }
        // Paralyze (spell_singletarget 11107): Paralyze 15s (phys resist; else -20% Move Speed)
        11_107 => {
            b.plain(
                "Paralyze (Physical resistance check)",
                format!("{}s", format_num(b.ctx.probed_status_dur("Paralyze", 15.0))),
            );
            b.movement_speed(-20.0);
            b.sub_note("(If resisted)");
        }
        // Miasma (spell_modal + spell_aoe_duration 11122, aoe 216): Enemies -10 Attack, -10 Defense, -40% Move Speed (phys resist), 10m
        11_122 => {
            b.section(EffectSection::Enemies);
            b.probed_prop(ATTACK, -10.0);
            b.probed_prop(DEFENSE, -10.0);
            b.movement_speed_tag("Physical resistance check", -40.0);
            b.aoe_persistent(216, 10.0);
        }
        // Mass Paralysis (spell_aoe_instant 11110): Enemies Paralyze 10s (auto vs normal, phys resist vs lieutenant+; else -20% Move Speed), 8m
        11_110 => {
            b.section(EffectSection::Enemies);
            b.plain(
                "Paralyze",
                format!("{}s", format_num(b.ctx.probed_status_dur("Paralyze", 10.0))),
            );
            b.sub_note("(Automatic vs. normal)");
            b.sub_note("(Physical resistance check vs. lieutenant+)");
            b.movement_speed(-20.0);
            b.sub_note("(If resisted)");
            b.aoe_or("Radius", 8.0);
        }
        // Vulnerability Hex (spell_singletarget 11112): -(100 + Spellpower) * 0.3 Elemental Resistances, -20 Mental Res, 20s
        // + triggers Improved Drain with Drain Life (15002) or Mana Drain (10704)
        11_112 => {
            let res = (100.0 + sp) * 0.3;
            b.bad_formula(
                "Elemental resistances",
                format!("-{}%", format_num(res)),
                "-(100 + Spellpower) x 0.3",
            );
            b.probed_prop(PROP_MENTAL_RESISTANCE, -20.0);
            b.duration(b.ctx.probed_mod_dur(PROP_MENTAL_RESISTANCE, 20.0));
            b.blank_line();
            let drain = combo_name(b, COMBO_IMPROVED_DRAIN, "Improved Drain");
            b.note(&crate::i18n::trf("{0} (w/ Drain Life or Mana Drain)", &[&drain]));
            b.sub_good("Drain multiplier", "0.3x (up from 0.2x)");
        }
        // Affliction Hex (spell_singletarget + spell_aoe_duration 11111, aoe 223): Enemies -(100 + Spellpower) * 0.2 Elemental Res, 10m, 20s
        11_111 => {
            let res = (100.0 + sp) * 0.2;
            b.section(EffectSection::Enemies);
            b.bad_formula(
                "Elemental resistances",
                format!("-{}%", format_num(res)),
                "-(100 + Spellpower) x 0.2",
            );
            b.aoe_persistent(223, 10.0);
            b.duration(20.0);
        }
        // Misdirection Hex (spell_singletarget 11114): All normal attacks miss, critical hits become normal hits, 20s
        11_114 => {
            b.note("Normal attacks miss");
            b.note("Critical hits become normal hits");
            b.duration(20.0);
        }
        // Death Hex (spell_singletarget 11100): Normal hits on target are automatic Critical Hits, 10s
        11_100 => {
            let (combo, combo_formula) = sp_elem_damage(b, 2.0, Some((PROP_DAMAGE_BONUS_SPIRIT, "Spirit")));
            b.note("All normal hits become critical hits");
            b.duration(10.0);
            b.blank_line();
            let cname = combo_name(b, COMBO_ENTROPIC_DEATH, "Entropic Death");
            b.note(&crate::i18n::trf("{0} (w/ Death Cloud)", &[&cname]));
            b.sub_plain_formula("Spirit damage", format_num(combo), &combo_formula);
        }
        // Disorient (spell_singletarget 11115): Automatic Disorient 10s (-5 Attack, -5 Defense)
        11_115 => {
            b.plain("Disorient", "10s");
            b.sub_note("(Automatic)");
            b.prop(ATTACK, -5.0);
            b.prop(DEFENSE, -5.0);
        }
        // Horror (spell_singletarget 11108): Fear 10s (Mental resist); Nightmare combo vs Sleeping deals (100 + Spellpower) Spirit Damage + Automatic Fear 10s
        11_108 => {
            b.plain("Fear (Mental resistance check)", "10s");
            b.blank_line();
            let (dmg, formula) = sp_elem_damage(b, 1.0, Some((PROP_DAMAGE_BONUS_SPIRIT, "Spirit")));
            let cname = combo_name(b, COMBO_NIGHTMARE, "Nightmare");
            b.note(&crate::i18n::trf("{0} (vs. Sleeping)", &[&cname]));
            b.sub_plain_formula("Spirit damage", format_num(dmg), &formula);
            b.sub_plain("Fear", "10s");
            b.sub_sub_note("(Automatic)");
        }
        // Sleep (spell_aoe_instant 11121): Enemies Sleep 12s (Mental resistance check), 10m
        11_121 => {
            let (dmg, formula) = sp_elem_damage(b, 1.0, Some((PROP_DAMAGE_BONUS_SPIRIT, "Spirit")));
            b.section(EffectSection::Enemies);
            b.plain("Sleep (Mental resistance check)", "12s");
            b.aoe_or("Radius", 10.0);
            b.blank_line();
            let cname = combo_name(b, COMBO_NIGHTMARE, "Nightmare");
            b.note(&crate::i18n::trf("{0} (w/ Horror)", &[&cname]));
            b.sub_plain_formula("Spirit damage", format_num(dmg), &formula);
            b.blank_line();
            b.note("Waking Nightmare (w/ Waking Nightmare)");
            b.sub_plain("Confusion", "20s");
            b.sub_sub_note("(Automatic)");
        }
        // Waking Nightmare (spell_aoe_instant 11109): Enemies attack each other 20s (Mental resist; auto on Sleeping), 5m
        11_109 => {
            b.section(EffectSection::Enemies);
            b.plain("Confusion (Mental resistance check)", "20s");
            b.sub_note("(Automatic vs. Sleeping)");
            b.aoe_or("Radius", 5.0);
        }
        // Drain Life (spell_drainlife 15002): Target (100 + Spellpower) * 0.2 (0.3 vs. Vulnerability Hex: Improved Drain) Spirit;
        // Self heals raw (100 + Spellpower) * 0.2 (0.3 vs. Vulnerability Hex)
        15_002 => {
            let cname = combo_name(b, COMBO_IMPROVED_DRAIN, "Improved Drain");
            let (dmg, formula) = sp_elem_damage(b, 0.2, Some((PROP_DAMAGE_BONUS_SPIRIT, "Spirit")));
            let (combo_dmg, combo_formula) = sp_elem_damage(b, 0.3, Some((PROP_DAMAGE_BONUS_SPIRIT, "Spirit")));
            let base_heal = (100.0 + sp) * 0.2;
            let combo_heal = (100.0 + sp) * 0.3;
            b.section(EffectSection::Self_);
            b.good_formula(
                "Health",
                format!("+{}", format_num(base_heal)),
                "(100 + Spellpower) x 0.2",
            );
            b.blank_line();
            b.note(&crate::i18n::trf("{0} (vs. Vulnerability Hex)", &[&cname]));
            b.sub_good_formula(
                "Health",
                format!("+{}", format_num(combo_heal)),
                "(100 + Spellpower) x 0.3",
            );
            b.section(EffectSection::Target);
            b.plain_formula("Spirit damage", format_num(dmg), &formula);
            b.blank_line();
            b.note(&crate::i18n::trf("{0} (vs. Vulnerability Hex)", &[&cname]));
            b.sub_plain_formula("Spirit damage", format_num(combo_dmg), &combo_formula);
        }
        // Death Magic (spell_deathmagic 17002, aoe 221): Consumes nearby corpses (5m) every 2s to heal (100 + Spellpower) * 0.1 each
        17_002 => {
            b.section(EffectSection::Self_);
            let heal = (100.0 + sp) * 0.1;
            b.good_formula(
                "Health per corpse",
                format!("+{} / 2s", format_num(heal)),
                "(100 + Spellpower) x 0.1\n\nTicks every 2s",
            );
            b.aoe_persistent(221, 5.0);
        }
        // Curse of Mortality (spell_singletarget 11101): Blocks Healing Received + out-of-combat Health Regen (vanilla
        // bug sets prop 14 twice instead of 14 & 28; dynamically checks live probe for bugfix mods) + Spirit Damage over 20s
        11_101 => {
            let (dmg, formula) = sp_elem_damage(b, 0.5, Some((PROP_DAMAGE_BONUS_SPIRIT, "Spirit")));
            b.plain_formula(
                "Spirit damage",
                format_num(dmg),
                &format!("{formula}\n\nOver 20s (ticks every 1.5s)"),
            );
            b.bad("Healing received", "Blocked");
            b.bad("Health regen", "Blocked");
            b.sub_note("(Out of combat)");
            if b.ctx.probed_mod(PROP_COMBAT_HEALTH_REGEN, 0.0) < -0.5 {
                b.bad("Combat health regen", "Blocked");
            }
            b.duration(20.0);
        }
        // Death Cloud (spell_aoe_duration 15003, aoe 214): (100 + Spellpower) * 0.1 Spirit every 2s, 10m, 30s
        15_003 => {
            let (tick, formula) = sp_elem_damage(b, 0.1, Some((PROP_DAMAGE_BONUS_SPIRIT, "Spirit")));
            b.plain_formula(
                "Spirit damage",
                format!("{} / 2s", format_num(tick)),
                &format!("{formula}\n\nTicks every 2s"),
            );
            b.aoe_persistent(214, 10.0);
            b.duration(30.0);
            b.blank_line();
            let (combo, combo_formula) = sp_elem_damage(b, 2.0, Some((PROP_DAMAGE_BONUS_SPIRIT, "Spirit")));
            let cname = combo_name(b, COMBO_ENTROPIC_DEATH, "Entropic Death");
            b.note(&crate::i18n::trf("{0} (vs. Death Hex)", &[&cname]));
            b.sub_plain_formula("Spirit damage", format_num(combo), &combo_formula);
        }

        // =====================================================================
        // SPIRIT (16)
        // =====================================================================
        // Spell Shield (spell_modal 10400): +75% Spell Resistance; drains (Spell Cost + 10) Mana on resisted spell
        10_400 => {
            b.prop(PROP_SPELL_RESISTANCE, b.ctx.probed_mod(PROP_SPELL_RESISTANCE, 75.0));
            b.bad("Mana drain", "Spell cost + 10");
            b.sub_note("(On resisted spell)");
        }
        // Dispel Magic (spell_singletarget 10401): Dispels magical effects on target
        10_401 => {
            b.note("Dispels magical effects");
        }
        // Anti-Magic Ward (spell_singletarget 10900): Immune to spells for 10s
        10_900 => {
            b.good("Spells", "Immune");
            b.duration(10.0);
        }
        // Anti-Magic Burst (spell_aoe_instant 11003): Dispels magical effects in 7.5m area
        11_003 => {
            b.note("Dispels magical effects");
            b.aoe_or("Radius", 7.5);
        }
        // Mana Drain (spell_drainmana 10704): Target loses (100 + Spellpower) * 0.2 (0.3 vs. Vulnerability Hex: Improved Drain) Mana; Self restores it
        10_704 => {
            let cname = combo_name(b, COMBO_IMPROVED_DRAIN, "Improved Drain");
            let base_mana = (100.0 + sp) * 0.2;
            let combo_mana = (100.0 + sp) * 0.3;
            b.section(EffectSection::Self_);
            b.good_formula(
                "Mana",
                format!("+{}", format_num(base_mana)),
                "(100 + Spellpower) x 0.2",
            );
            b.blank_line();
            b.note(&crate::i18n::trf("{0} (vs. Vulnerability Hex)", &[&cname]));
            b.sub_good_formula(
                "Mana",
                format!("+{}", format_num(combo_mana)),
                "(100 + Spellpower) x 0.3",
            );
            b.section(EffectSection::Target);
            b.plain_formula("Mana drain", format_num(base_mana), "(100 + Spellpower) x 0.2");
            b.blank_line();
            b.note(&crate::i18n::trf("{0} (vs. Vulnerability Hex)", &[&cname]));
            b.sub_plain_formula("Mana drain", format_num(combo_mana), "(100 + Spellpower) x 0.3");
        }
        // Mana Cleanse (spell_aoe_instant 11004): vanilla restores +(100 + SP) * 0.4; modded/fixed scripts drain -(100 + SP) * 0.4.
        11_004 => {
            let default_mana = (100.0 + sp) * 0.4;
            let mana = b.ctx.probed_mana_stamina(false).unwrap_or(default_mana);
            b.section(EffectSection::Enemies);
            if mana < 0.0 {
                b.bad_formula(
                    "Mana",
                    format!("-{}", format_num(mana.abs())),
                    "-(100 + Spellpower) x 0.4",
                );
            } else {
                b.good_formula("Mana", format!("+{}", format_num(mana)), "(100 + Spellpower) x 0.4");
            }
            b.aoe_or("Radius", 10.0);
        }
        // Spell Might (spell_modal 17001): +(100 + Spellpower) * 0.1 Spellpower, -4 Mana Regen, -4 Combat Mana Regen
        17_001 => {
            let bonus = (100.0 + sp) * 0.1;
            b.prop_formula(SPELLPOWER, bonus, "(100 + Spellpower) x 0.1");
            b.probed_prop(PROP_MANA_REGEN, -4.0);
            b.probed_prop(PROP_COMBAT_MANA_REGEN, -4.0);
            b.blank_line();
            let reanim = combo_name(b, COMBO_ADVANCED_REANIMATION, "Advanced Reanimation");
            let storm = combo_name(b, COMBO_STORM_OF_THE_CENTURY, "Storm of the Century");
            b.note(&crate::i18n::trf("{0} (w/ Animate Dead)", &[&reanim]));
            b.note(&crate::i18n::trf("{0} (w/ Blizzard + Tempest)", &[&storm]));
        }
        // Mana Clash (spell_aoe_instant 11000): Drains all enemy Mana in 10m; deals Mana x (0.5 + Spellpower x 0.01) Spirit Damage
        11_000 => {
            let per_mana = (0.5 + sp * 0.01) * b.ctx.elem_damage_mult(PROP_DAMAGE_BONUS_SPIRIT);
            let bonus = b.ctx.prop_total(PROP_DAMAGE_BONUS_SPIRIT);
            let formula = if bonus.abs() >= 0.005 {
                format!(
                    "Mana x (0.5 + Spellpower x 0.01) x {} (Spirit Damage Bonus +{}%)",
                    format_num(1.0 + bonus / 100.0),
                    format_num(bonus)
                )
            } else {
                "Mana x (0.5 + Spellpower x 0.01)".to_owned()
            };
            b.section(EffectSection::Enemies);
            b.note("Drains all Mana");
            b.plain_formula("Spirit damage per mana", format_num(per_mana), &formula);
            b.aoe_or("Radius", 10.0);
        }
        // Walking Bomb (spell_singletarget 12005 + rules_core): (100 + Spellpower) Spirit over 20s (ticks every 1.5s); explodes on death
        // for (100 + Spellpower) Physical Damage in 5m (distance falloff beyond 1.5m; 50% on allies)
        12_005 => {
            let (dmg, formula) = sp_elem_damage(b, 1.0, Some((PROP_DAMAGE_BONUS_SPIRIT, "Spirit")));
            let boom = 100.0 + sp;
            b.plain_formula(
                "Spirit damage",
                format_num(dmg),
                &format!("{formula}\n\nOver 20s (ticks every 1.5s)"),
            );
            b.duration(20.0);
            b.blank_line();
            b.note("Explodes on death");
            b.sub_plain_formula(
                "Physical damage",
                format_num(boom),
                "100 + Spellpower\n\nFalloff beyond 1.5m (50% on allies)",
            );
            b.sub_plain("Radius", "5m");
        }
        // Death Syphon (spell_deathsyphon 10500, aoe 221): Consumes nearby corpses (5m) every 2s to restore (100 + Spellpower) * 0.08 Mana each
        10_500 => {
            b.section(EffectSection::Self_);
            let mana = (100.0 + sp) * 0.08;
            b.good_formula(
                "Mana per corpse",
                format!("+{} / 2s", format_num(mana)),
                "(100 + Spellpower) x 0.08\n\nTicks every 2s",
            );
            b.aoe_persistent(221, 5.0);
        }
        // Virulent Walking Bomb (spell_singletarget 12011 + rules_core): (100 + Spellpower) * 1.5 Spirit over 20s (ticks every 1.5s);
        // explodes on death for (100 + Spellpower) * 1.5 Physical Damage in 5m and infects up to 3 enemies in 3m (50%)
        12_011 => {
            let (dmg, formula) = sp_elem_damage(b, 1.5, Some((PROP_DAMAGE_BONUS_SPIRIT, "Spirit")));
            let boom = (100.0 + sp) * 1.5;
            b.plain_formula(
                "Spirit damage",
                format_num(dmg),
                &format!("{formula}\n\nOver 20s (ticks every 1.5s)"),
            );
            b.duration(20.0);
            b.blank_line();
            b.note("Explodes on death");
            b.sub_plain_formula(
                "Physical damage",
                format_num(boom),
                "(100 + Spellpower) x 1.5\n\nFalloff beyond 1.5m (50% on allies)",
            );
            b.sub_plain("Radius", "5m");
            b.sub_plain("Infects nearby enemies", "50%");
            b.sub_plain("Infection radius", "3m");
            b.sub_plain("Max targets", "3");
        }
        // Animate Dead (spell_modal 10508 + summons.gda row 4): Summons a Skeleton at Floor(Level * 0.75) with
        // Armor = ArmorBase + Skeleton Level * ArmorBonus (`5 + lvl * 0.5`). Under Spell Might (17001, "Advanced
        // Reanimation"): Skeleton Level = Floor(Level * 0.9), extra archetype talent (Shield Pummel / Mighty Blow /
        // Pinning Shot), and upgraded weapon tier. (Note: +2.5 Combat Health Regen in `spell_modal.ncs` 0x3360
        // explicitly excludes `nSummonType == 4` Animated Dead.)
        10_508 => {
            let level = b.ctx.prop_total(LEVEL).max(1.0);
            let base_lvl = (level * 0.75).floor().max(1.0);
            let might_lvl = (level * 0.9).floor().max(1.0);
            let armor_base = b
                .ctx
                .tables
                .m2da_float(TABLE_SUMMONS, "ArmorBase", SUMMON_ANIMATED_DEAD, "")
                .unwrap_or(5.0);
            let armor_per_lvl = b
                .ctx
                .tables
                .m2da_float(TABLE_SUMMONS, "ArmorBonus", SUMMON_ANIMATED_DEAD, "")
                .unwrap_or(0.5);
            let base_armor = armor_base + base_lvl * armor_per_lvl;
            let might_armor = armor_base + might_lvl * armor_per_lvl;
            let armor_formula = format!(
                "{} + Skeleton Level x {}",
                format_num(armor_base),
                format_num(armor_per_lvl)
            );
            let cname = combo_name(b, COMBO_ADVANCED_REANIMATION, "Advanced Reanimation");
            b.section(EffectSection::Self_);
            if b.ctx.is_modal_active(ABILITY_SPELL_MIGHT) {
                b.note(&crate::i18n::trf("{0} (w/ Spell Might)", &[&cname]));
                b.sub_good_formula("Skeleton level", format_num(might_lvl), "Max(1, Floor(Level x 0.9))");
                b.sub_good_formula("Armor", format_num(might_armor), &armor_formula);
                b.sub_note("Extra talent (Shield Pummel / Mighty Blow / Pinning Shot)");
                b.sub_note("Upgraded weapon tier");
            } else {
                b.plain_formula("Skeleton level", format_num(base_lvl), "Max(1, Floor(Level x 0.75))");
                b.plain_formula("Armor", format_num(base_armor), &armor_formula);
                b.blank_line();
                b.note(&crate::i18n::trf("{0} (w/ Spell Might)", &[&cname]));
                b.sub_good_formula("Skeleton level", format_num(might_lvl), "Max(1, Floor(Level x 0.9))");
                b.sub_good_formula("Armor", format_num(might_armor), &armor_formula);
                b.sub_note("Extra talent & upgraded weapon tier");
            }
        }
        // Mind Blast (spell_aoe_instant 12006): Self Threat Cleared; Enemies Stun 3s (automatic) in 5m
        12_006 => {
            b.section(EffectSection::Self_);
            b.good("Threat", "Cleared");
            b.section(EffectSection::Enemies);
            b.plain("Stun", "3s");
            b.sub_note("(Automatic)");
            b.aoe_or("Radius", 5.0);
        }
        // Force Field (spell_singletarget 17019): Damage Immune + Paralyze 18s + Clears Threat (Shockwave vs. Crushing Prison)
        17_019 => {
            let shock_dmg = (100.0 + sp) * 0.5;
            b.good("Damage", "Immune");
            b.plain("Paralyze", "18s");
            b.good("Threat", "Cleared");
            b.blank_line();
            let cname = combo_name(b, COMBO_SHOCKWAVE, "Shockwave");
            b.note(&crate::i18n::trf("{0} (w/ Crushing Prison)", &[&cname]));
            b.sub_plain_formula("Physical damage", format_num(shock_dmg), "(100 + Spellpower) x 0.5");
            b.sub_note("Knockdown");
            b.sub_sub_note("(Automatic, hits allies)");
            b.sub_plain("Radius", "5m");
        }
        // Telekinetic Weapons (spell_modal 10209): Party Melee +floor(clamp(Spellpower / 7, 1, 12.5)) Armor Penetration
        10_209 => {
            let (ap, formula) = sp_weapon_buff(sp, 7.0, 1.0, 12.5);
            b.section(EffectSection::Party);
            b.good_formula(
                &property_name(b.ctx.tables, ARMOR_PENETRATION),
                format!("+{}", format_num(ap)),
                &formula,
            );
        }
        // Crushing Prison (spell_singletarget 11123): Traps non-boss target 9s (automatic) + (100 + Spellpower) * 1.25 Spirit Damage over 9s (ticks every 1.5s)
        11_123 => {
            let (dmg, formula) = sp_elem_damage(b, 1.25, Some((PROP_DAMAGE_BONUS_SPIRIT, "Spirit")));
            let shock_dmg = (100.0 + sp) * 0.5;
            b.plain_formula(
                "Spirit damage",
                format_num(dmg),
                &format!("{formula}\n\nOver 9s (ticks every 1.5s)"),
            );
            b.plain("Paralyze", "9s");
            b.sub_note("(Automatic)");
            if !super::super::dains_fixes::crushing_prison_disables_bosses(b.ctx.tables) {
                b.sub_note("(Non-boss)");
            }
            b.blank_line();
            let shock_name = combo_name(b, COMBO_SHOCKWAVE, "Shockwave");
            b.note(&crate::i18n::trf("{0} (vs. Force Field)", &[&shock_name]));
            b.sub_plain_formula("Physical damage", format_num(shock_dmg), "(100 + Spellpower) x 0.5");
            b.sub_note("Knockdown");
            b.sub_sub_note("(Automatic, hits allies)");
            b.sub_plain("Radius", "5m");
            b.blank_line();
            b.shatter_combo();
        }
        _ => return false,
    }
    true
}
