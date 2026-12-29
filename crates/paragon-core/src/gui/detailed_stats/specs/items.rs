//! Script-audited structured specifications for consumables, potions, salves, balms, weapon coatings, poisons,
//! bombs, crystals, tomes, and crafted traps (base game and Awakening).

use paragon_types::constants::property::{ARMOR, DEFENSE, WILLPOWER};

use super::super::format::format_num;
use super::super::props::{
    PROP_ATTACK_SPEED, PROP_COMBAT_HEALTH_REGEN, PROP_COMBAT_MANA_REGEN, PROP_HEALTH_REGEN, PROP_MANA_REGEN,
    PROP_MENTAL_RESISTANCE, PROP_PHYSICAL_RESISTANCE, PROP_RANGED_AIM_SPEED, PROP_RES_COLD as PROP_COLD_RESISTANCE,
    PROP_RES_COLD, PROP_RES_ELECTRICITY as PROP_ELECTRICITY_RESISTANCE, PROP_RES_ELECTRICITY,
    PROP_RES_FIRE as PROP_FIRE_RESISTANCE, PROP_RES_FIRE, PROP_RES_NATURE as PROP_NATURE_RESISTANCE, PROP_RES_NATURE,
    PROP_RES_SPIRIT as PROP_SPIRIT_RESISTANCE, PROP_RES_SPIRIT,
};
use super::{EffectSection, SpecBuilder};

/// Builds an item / consumable / trap spec. Returns `true` if `b.ctx.ability` matched.
#[allow(clippy::too_many_lines)]
pub(super) fn build(b: &mut SpecBuilder<'_>) -> bool {
    let ctx = b.ctx;
    let sp = ctx.spellpower();

    match ctx.ability {
        // =====================================================================
        // CONSUMABLES (47) — item_singletarget.ncs
        // =====================================================================
        // Elfroot (200001): +10 Health
        200_001 => {
            b.good("Health", "+10");
        }
        // Lyrium Dust (200002): +10 Mana (Mages only)
        200_002 => {
            b.good("Mana", "+10");
        }
        // Deep Mushroom (200003): +10 Stamina (Warriors/Rogues only)
        200_003 => {
            b.good("Stamina", "+10");
        }
        // Health Poultices (200010..=200013): +(50 + Spellpower) * 1..4
        200_010..=200_013 => {
            let mult = (b.ctx.ability - 200_009) as f32;
            let heal = (50.0 + sp) * mult;
            let formula = if (mult - 1.0).abs() < 0.01 {
                "50 + Spellpower".to_owned()
            } else {
                format!("(50 + Spellpower) x {}", format_num(mult))
            };
            b.good_formula("Health", format!("+{}", format_num(heal)), &formula);
        }
        // Lyrium Potions (200030..=200033): +(50/100/150/200 + Spellpower * 0.5) Mana
        200_030..=200_033 => {
            let base = ((b.ctx.ability - 200_029) * 50) as f32;
            let mana = base + sp * 0.5;
            let formula = format!("{} + Spellpower x 0.5", format_num(base));
            b.good_formula("Mana", format!("+{}", format_num(mana)), &formula);
        }
        // Rock Salve (200040): +5 Armor, +10 Physical Resistance, -40% Movement Speed, 120s
        200_040 => {
            b.probed_prop(ARMOR, 5.0);
            b.probed_prop(PROP_PHYSICAL_RESISTANCE, 10.0);
            b.movement_speed(-40.0);
            b.duration(b.ctx.probed_mod_dur(ARMOR, 120.0));
        }
        // Incense of Awareness (200041): +10 Defense, -10 Mental Resistance, 120s
        200_041 => {
            b.probed_prop(DEFENSE, 10.0);
            b.probed_prop(PROP_MENTAL_RESISTANCE, -10.0);
            b.duration(b.ctx.probed_mod_dur(DEFENSE, 120.0));
        }
        // Swift Salve (200042): +20% Movement Speed, -0.2 Attack Speed (+25%), +0.9s Ranged Aim Speed (vanilla), 60s
        200_042 => {
            b.movement_speed(20.0);
            b.probed_prop(PROP_ATTACK_SPEED, -0.2);
            if let Some(aim) = b.ctx.probed_mod_or_unprobed(PROP_RANGED_AIM_SPEED, 0.9) {
                b.prop(PROP_RANGED_AIM_SPEED, aim);
            }
            b.emit_extra_probed_mods(Some(true), &[PROP_ATTACK_SPEED, PROP_RANGED_AIM_SPEED]);
            b.duration(b.ctx.probed_mod_dur(PROP_ATTACK_SPEED, 60.0));
        }
        // Mabari Crunch (200044) & Double-Baked Mabari Crunch (200045)
        200_044 => {
            b.good("Injuries", "-1");
            b.probed_prop(PROP_HEALTH_REGEN, 8.0);
            b.probed_prop(PROP_COMBAT_HEALTH_REGEN, 8.0);
            b.probed_prop(PROP_MANA_REGEN, 8.0);
            b.probed_prop(PROP_COMBAT_MANA_REGEN, 8.0);
            b.duration(b.ctx.probed_mod_dur(PROP_HEALTH_REGEN, 10.0));
        }
        200_045 => {
            b.good("Injuries", "-3");
            b.probed_prop(PROP_HEALTH_REGEN, 16.0);
            b.probed_prop(PROP_COMBAT_HEALTH_REGEN, 16.0);
            b.probed_prop(PROP_MANA_REGEN, 16.0);
            b.probed_prop(PROP_COMBAT_MANA_REGEN, 16.0);
            b.duration(b.ctx.probed_mod_dur(PROP_HEALTH_REGEN, 10.0));
        }
        // Injury Kits (200050, 200051, 200052): Injuries -1 / -3 / -All (green) + Health
        200_050 => {
            b.good("Injuries", "-1");
            b.signed("Health", b.ctx.probed_heal(10.0), false, true);
        }
        200_051 => {
            b.good("Injuries", "-3");
            b.signed("Health", b.ctx.probed_heal(20.0), false, true);
        }
        200_052 => {
            b.good("Injuries", "-All");
            b.signed("Health", b.ctx.probed_heal(40.0), false, true);
        }
        // Elemental Resistance Salves/Balms/Elixirs (180s)
        200_060 => {
            b.probed_prop(PROP_COLD_RESISTANCE, 30.0);
            b.sub_duration(b.ctx.probed_mod_dur(PROP_COLD_RESISTANCE, 180.0));
        }
        200_062 => {
            b.probed_prop(PROP_COLD_RESISTANCE, 60.0);
            b.sub_duration(b.ctx.probed_mod_dur(PROP_COLD_RESISTANCE, 180.0));
        }
        200_070 => {
            b.probed_prop(PROP_FIRE_RESISTANCE, 30.0);
            b.sub_duration(b.ctx.probed_mod_dur(PROP_FIRE_RESISTANCE, 180.0));
        }
        200_072 => {
            b.probed_prop(PROP_FIRE_RESISTANCE, 60.0);
            b.sub_duration(b.ctx.probed_mod_dur(PROP_FIRE_RESISTANCE, 180.0));
        }
        200_080 => {
            b.probed_prop(PROP_ELECTRICITY_RESISTANCE, 30.0);
            b.sub_duration(b.ctx.probed_mod_dur(PROP_ELECTRICITY_RESISTANCE, 180.0));
        }
        200_082 => {
            b.probed_prop(PROP_ELECTRICITY_RESISTANCE, 60.0);
            b.sub_duration(b.ctx.probed_mod_dur(PROP_ELECTRICITY_RESISTANCE, 180.0));
        }
        200_090 => {
            b.probed_prop(PROP_NATURE_RESISTANCE, 30.0);
            b.sub_duration(b.ctx.probed_mod_dur(PROP_NATURE_RESISTANCE, 180.0));
        }
        200_092 => {
            b.probed_prop(PROP_NATURE_RESISTANCE, 60.0);
            b.sub_duration(b.ctx.probed_mod_dur(PROP_NATURE_RESISTANCE, 180.0));
        }
        200_100 => {
            b.probed_prop(PROP_SPIRIT_RESISTANCE, 30.0);
            b.sub_duration(b.ctx.probed_mod_dur(PROP_SPIRIT_RESISTANCE, 180.0));
        }
        200_102 => {
            b.probed_prop(PROP_SPIRIT_RESISTANCE, 60.0);
            b.sub_duration(b.ctx.probed_mod_dur(PROP_SPIRIT_RESISTANCE, 180.0));
        }
        // Weapon Coatings (200110..=200114): itemprps.gda Float0 (+2 for Acidic/Flaming/Freezing/Soulrot, +3 for Shock), 60s
        200_110 => {
            b.good("Melee nature damage", "+2");
            b.duration(60.0);
        }
        200_111 => {
            b.good("Melee fire damage", "+2");
            b.duration(60.0);
        }
        200_112 => {
            b.good("Melee cold damage", "+2");
            b.duration(60.0);
        }
        200_113 => {
            b.good("Melee electricity damage", "+3");
            b.duration(60.0);
        }
        200_114 => {
            b.good("Melee spirit damage", "+2");
            b.duration(60.0);
        }
        // Weapon Poisons (200235..=200249): 60s coating duration, exact itemprps damage + rules_core on-hit proc/duration
        // Venom / Concentrated Venom / Adder's Kiss (3008 power 1/2/3): +tier Nature, -40% Move Speed (12/13/14s, 10/15/20% chance, no resist check)
        200_235 | 200_237 | 200_242 => {
            let tier = match b.ctx.ability {
                200_235 => 1,
                200_237 => 2,
                _ => 3,
            };
            b.good("Melee nature damage", format!("+{tier}"));
            b.movement_speed(-40.0);
            b.sub_plain("Duration", format!("{}s", 11 + tier));
            b.sub_plain("Proc chance", format!("{}%", (tier + 1) * 5));
            b.plain("Duration", "60s");
        }
        // Deathroot Extract / Concentrated Deathroot / Fleshrot (3009 power 1/2/3): +tier Nature, Stun 4/5/6s (10/15/20% chance, no resist check)
        200_236 | 200_239 | 200_245 => {
            let tier = match b.ctx.ability {
                200_236 => 1,
                200_239 => 2,
                _ => 3,
            };
            b.good("Melee nature damage", format!("+{tier}"));
            b.plain("Stun", format!("{}s", 3 + tier));
            b.sub_plain("Proc chance", format!("{}%", (tier + 1) * 5));
            b.plain("Duration", "60s");
        }
        // Crow Poison / Concentrated Crow Poison (3010 power 1/2, Float0=3): +3/+6 Nature;
        // Stun 7/8s (10/15% chance) is gated on `itemprps` row 3010 `AbilityId != 0` (0 in unpatched vanilla)
        200_238 | 200_244 => {
            let tier = if b.ctx.ability == 200_238 { 1 } else { 2 };
            b.good("Melee nature damage", format!("+{}", tier * 3));
            let crow_abi = b
                .ctx
                .tables
                .m2da_int(107 /* itemprps.gda */, "AbilityId", 3010, "")
                .unwrap_or(0);
            if crow_abi != 0 {
                b.plain("Stun", format!("{}s", 6 + tier));
                b.sub_plain("Proc chance", format!("{}%", (tier + 1) * 5));
            }
            b.plain("Duration", "60s");
        }
        // Soldier's Bane / Concentrated Soldier's Bane (3011 power 1/2): vanilla restores +5/+10 Stamina on hit;
        // modded/fixed `EVENT_TYPE_ITEM_ONHIT` scripts drain -5/-10 Stamina.
        200_240 | 200_246 => {
            let default_delta = if b.ctx.ability == 200_240 { 5.0 } else { 10.0 };
            let delta = b.ctx.probed_mana_stamina(false).unwrap_or(default_delta);
            b.signed("Stamina", delta, false, true);
            b.sub_note("(vs. non-mages)");
            b.plain("Duration", "60s");
        }
        // Magebane / Concentrated Magebane (3012 power 1/2): vanilla restores +5/+10 Mana on hit;
        // modded/fixed `EVENT_TYPE_ITEM_ONHIT` scripts drain -5/-10 Mana.
        200_241 | 200_247 => {
            let default_delta = if b.ctx.ability == 200_241 { 5.0 } else { 10.0 };
            let delta = b.ctx.probed_mana_stamina(false).unwrap_or(default_delta);
            b.signed("Mana", delta, false, true);
            b.sub_note("(vs. mages)");
            b.plain("Duration", "60s");
        }
        // Demonic Poison / Concentrated Demonic Poison (3013 power 1/2): Bonus Spirit Damage on hit
        200_243 | 200_248 => {
            let dmg = if b.ctx.ability == 200_243 { 5 } else { 10 };
            b.good("Melee spirit damage", format!("+{dmg}"));
            b.plain("Duration", "60s");
        }
        // Quiet Death (3014 power 10): +10 Nature, Instant kill below 20% HP (55% chance, Normal rank or weaker)
        200_249 => {
            b.good("Melee nature damage", "+10");
            b.plain("Instant kill", "20% Health or less");
            b.sub_plain("Proc chance", "55%");
            b.sub_note("(Normal rank)");
            b.plain("Duration", "60s");
        }

        // =========================================================================
        // BASE CONSUMABLES, BOMBS, & TOMES
        // =========================================================================
        // Elemental Resistance Crystals (item_singletarget 200004..=200008): +10% Res for 60s
        200_004 => {
            b.section(EffectSection::Self_);
            b.probed_prop(PROP_RES_FIRE, 10.0);
            b.sub_duration(ctx.probed_mod_dur(PROP_RES_FIRE, 60.0));
        }
        200_005 => {
            b.section(EffectSection::Self_);
            b.probed_prop(PROP_RES_COLD, 10.0);
            b.sub_duration(ctx.probed_mod_dur(PROP_RES_COLD, 60.0));
        }
        200_006 => {
            b.section(EffectSection::Self_);
            b.probed_prop(PROP_RES_NATURE, 10.0);
            b.sub_duration(ctx.probed_mod_dur(PROP_RES_NATURE, 60.0));
        }
        200_007 => {
            b.section(EffectSection::Self_);
            b.probed_prop(PROP_RES_ELECTRICITY, 10.0);
            b.sub_duration(ctx.probed_mod_dur(PROP_RES_ELECTRICITY, 60.0));
        }
        200_008 => {
            b.section(EffectSection::Self_);
            b.probed_prop(PROP_RES_SPIRIT, 10.0);
            b.sub_duration(ctx.probed_mod_dur(PROP_RES_SPIRIT, 60.0));
        }
        // Shimmering Orb of Light (item_singletarget 200014): +(50 + Spellpower) Health
        200_014 => {
            let heal = 50.0 + sp;
            b.section(EffectSection::Self_);
            b.good_formula("Health", format!("+{}", format_num(heal)), "50 + Spellpower");
        }
        // Elemental Bombs & Flasks (item_aoe_instant 200120..=200124): 80 elemental damage, 2.5m radius
        200_120 => {
            b.section(EffectSection::Area);
            b.plain("Nature damage", "80");
            b.aoe_or("Radius", 2.5);
        }
        200_121 => {
            b.section(EffectSection::Area);
            b.plain("Fire damage", "80");
            b.aoe_or("Radius", 2.5);
        }
        200_122 => {
            b.section(EffectSection::Area);
            b.plain("Cold damage", "80");
            b.aoe_or("Radius", 2.5);
        }
        200_123 => {
            b.section(EffectSection::Area);
            b.plain("Electricity damage", "80");
            b.aoe_or("Radius", 2.5);
        }
        200_124 => {
            b.section(EffectSection::Area);
            b.plain("Spirit damage", "80");
            b.aoe_or("Radius", 2.5);
        }
        // Cure Potion (item_singletarget 200251)
        200_251 => {
            b.section(EffectSection::Self_);
            b.note("Dispels magical effects");
        }
        // Tomes (item_book / item_book_lel / gxa_item / gib_item / str000ip_tome_focus)
        200_258 | 420_000 => {
            b.section(EffectSection::Self_);
            b.good("Talent / spell points", "+1");
        }
        200_259 | 420_001 => {
            b.section(EffectSection::Self_);
            b.good("Skill points", "+1");
        }
        200_260 | 420_002 => {
            b.section(EffectSection::Self_);
            b.good("Attribute points", "+1");
        }
        311_000 | 430_101 | 460_191 => {
            b.section(EffectSection::Self_);
            b.good("Respec", "Resets Attributes, Skills, Talents/Spells, Specializations");
        }

        // =========================================================================
        // BASE CRAFTED TRAPS (trap_crafted / item_aoe_duration 200210..=200234)
        // =========================================================================
        // Small / Large Grease Trap (200210, 200211)
        200_210 | 200_211 => {
            b.section(EffectSection::Area);
            b.movement_speed(-50.0);
            b.note("Knockdown (Physical resistance check)");
            b.duration(ctx.probed_aoe_dur(20.0));
            b.aoe_or("Radius", if ctx.ability == 200_210 { 2.5 } else { 5.0 });
        }
        // Acidic Grease Trap (200212)
        200_212 => {
            b.section(EffectSection::Area);
            b.movement_speed(-50.0);
            b.note("Knockdown (Physical resistance check)");
            b.plain_formula("Nature damage", "80", "4/s over 20s");
            b.duration(ctx.probed_aoe_dur(20.0));
            b.aoe_or("Radius", 5.0);
        }
        // Small / Large Caltrop Trap (item_aoe_duration 200213, 200214): 8 Physical every 2s, -40% Move Speed, 60s
        200_213 | 200_214 => {
            b.section(EffectSection::Area);
            b.plain_formula("Physical damage", "8 / 2s", "4 x 2\n\nTicks every 2s");
            b.movement_speed(-40.0);
            b.aoe_or("Radius", if ctx.ability == 200_213 { 2.5 } else { 5.0 });
            b.duration(ctx.probed_aoe_dur(60.0));
        }
        // Poisoned Caltrop Trap (item_aoe_duration 200215): 8 x 2 = 16 Physical every 2s, -40% Move Speed, 60s
        200_215 => {
            b.section(EffectSection::Area);
            b.plain_formula(
                "Physical damage",
                "16 / 2s",
                "8 x 2 (second hit deals Physical)\n\nTicks every 2s",
            );
            b.movement_speed(-40.0);
            b.aoe_or("Radius", 5.0);
            b.duration(ctx.probed_aoe_dur(60.0));
        }
        // Mild / Regular Choking Powder Trap (200216, 200217)
        200_216 | 200_217 => {
            let (default_dur, rad) = if ctx.ability == 200_216 {
                (10.0, 2.5)
            } else {
                (20.0, 5.0)
            };
            let dur = ctx.probed_movement_dur(default_dur);
            b.section(EffectSection::Area);
            b.plain(
                "Disorient (Physical resistance check)",
                format!("{}s", format_num(ctx.probed_status_dur("Disorient", dur))),
            );
            b.movement_speed(-40.0);
            b.sub_duration(dur);
            b.aoe_or("Radius", rad);
        }
        // Choking Powder Cloud Trap (200218)
        200_218 => {
            let dur = ctx.probed_aoe_dur(20.0);
            b.section(EffectSection::Area);
            b.plain(
                "Disorient (Physical resistance check)",
                format!("{}s", format_num(ctx.probed_status_dur("Disorient", dur))),
            );
            b.movement_speed(-40.0);
            b.aoe_or("Radius", 5.0);
            b.duration(dur);
        }
        // Mild / Interesting / Overpowering Lures (200219..=200221)
        200_219 => {
            b.section(EffectSection::Enemies);
            b.plain("Distract (Mental resistance check)", "10s");
            b.sub_plain("Max rank", "Normal");
            b.aoe_or("Radius", 5.0);
        }
        200_220 => {
            b.section(EffectSection::Enemies);
            b.plain("Distract (Mental resistance check)", "20s");
            b.sub_plain("Max rank", "Lieutenant");
            b.aoe_or("Radius", 10.0);
        }
        200_221 => {
            b.section(EffectSection::Enemies);
            b.plain("Distract (Mental resistance check)", "20s");
            b.sub_plain("Max rank", "Boss");
            b.aoe_or("Radius", 15.0);
        }
        // Small / Large Shrapnel Trap (200222, 200223)
        200_222 => {
            b.section(EffectSection::Area);
            b.plain("Physical damage", "60");
            b.aoe_or("Radius", 2.5);
        }
        200_223 => {
            b.section(EffectSection::Area);
            b.plain("Physical damage", "80");
            b.aoe_or("Radius", 5.0);
        }
        // Small / Large Claw Trap (200224, 200225)
        200_224 => {
            b.section(EffectSection::Target);
            b.plain("Physical damage", "100");
            b.plain("Immobilize (Physical resistance check)", "15s");
        }
        200_225 => {
            b.section(EffectSection::Target);
            b.plain("Physical damage", "150");
            b.plain("Immobilize (Physical resistance check)", "15s");
        }
        // Spring Trap (200226)
        200_226 => {
            b.section(EffectSection::Target);
            b.plain("Knockdown (Physical resistance check)", "5s");
        }
        // Mild / Regular Sleeping Gas Trap (200227, 200228)
        200_227 => {
            b.section(EffectSection::Area);
            b.plain("Sleep (Physical resistance check)", "10s");
            b.aoe_or("Radius", 2.5);
        }
        200_228 => {
            b.section(EffectSection::Area);
            b.plain("Sleep (Physical resistance check)", "20s");
            b.aoe_or("Radius", 5.0);
        }
        // Sleeping Gas Cloud Trap (200229)
        200_229 => {
            b.section(EffectSection::Area);
            b.plain("Sleep (Physical resistance check)", "20s");
            b.aoe_or("Radius", 5.0);
            b.plain("Duration", "20s");
        }
        // Elemental Traps (200230..=200234): 100 elemental damage, 2.5m radius
        200_230 => {
            b.section(EffectSection::Area);
            b.plain("Nature damage", "100");
            b.aoe_or("Radius", 2.5);
        }
        200_231 => {
            b.section(EffectSection::Area);
            b.plain("Fire damage", "100");
            b.aoe_or("Radius", 2.5);
        }
        200_232 => {
            b.section(EffectSection::Area);
            b.plain("Cold damage", "100");
            b.aoe_or("Radius", 2.5);
        }
        200_233 => {
            b.section(EffectSection::Area);
            b.plain("Electricity damage", "100");
            b.aoe_or("Radius", 2.5);
        }
        200_234 => {
            b.section(EffectSection::Area);
            b.plain("Spirit damage", "100");
            b.aoe_or("Radius", 2.5);
        }

        // =========================================================================
        // AWAKENING CRAFTED TRAPS & CONSUMABLE (gxa_trap_crafted 430060..=430063, 430201)
        // =========================================================================
        // Dispel Trap (430060): hostile enemies in 5m
        430_060 => {
            b.section(EffectSection::Enemies);
            b.note("Dispels magical effects");
            b.plain("Radius", "5m");
        }
        // Elemental Trap (430061): 40 of each of the 5 elements = 200 total (hostile enemies in 5m)
        430_061 => {
            b.section(EffectSection::Enemies);
            b.plain("Fire damage", "40");
            b.plain("Cold damage", "40");
            b.plain("Electricity damage", "40");
            b.plain("Nature damage", "40");
            b.plain("Spirit damage", "40");
            b.plain("Radius", "5m");
        }
        // Pull Trap (gxa_aoe_duration 430062, persistent_gxa 20300): pulls enemies (knockdown, automatic) every 4s for 20s, 7.5m
        430_062 => {
            b.section(EffectSection::Enemies);
            b.plain("Pulls enemies (knockdown)", "Every 4s");
            b.sub_note("(Automatic)");
            b.aoe_persistent(20_300, 7.5);
            b.plain("Duration", "20s");
        }
        // Misdirection Cloud Trap (430063, persistent_gxa 20301): enemies in 7.5m for 20s
        430_063 => {
            b.section(EffectSection::Enemies);
            b.note("Normal attacks miss");
            b.note("Critical hits become normal hits");
            b.aoe_persistent(20_301, 7.5);
            b.plain("Duration", "20s");
        }
        // Rashvine Nettle (430201, gxaip_herb_11.ncs): -1 Willpower for 20s when harvested
        430_201 => {
            b.section(EffectSection::Self_);
            b.prop(WILLPOWER, -1.0);
            b.sub_duration(20.0);
        }

        // =========================================================================
        // AWAKENING CONSUMABLES (`gxa_item.ncs`)
        // =========================================================================
        // Superb / Ethereal Health Poultice (430010, 430012): (50 + Spellpower) * 6
        430_010 | 430_012 => {
            let heal = (50.0 + sp) * 6.0;
            b.section(EffectSection::Self_);
            b.good_formula("Health", format!("+{}", format_num(heal)), "(50 + Spellpower) x 6");
        }
        // Master Health Poultice (430011): (50 + Spellpower) * 8
        430_011 => {
            let heal = (50.0 + sp) * 8.0;
            b.section(EffectSection::Self_);
            b.good_formula("Health", format!("+{}", format_num(heal)), "(50 + Spellpower) x 8");
        }
        // Superb / Ethereal Lyrium Potion (430020, 430022): 300 + Spellpower * 0.5
        430_020 | 430_022 => {
            let mana = 300.0 + sp * 0.5;
            b.section(EffectSection::Self_);
            b.good_formula("Mana", format!("+{}", format_num(mana)), "300 + Spellpower x 0.5");
        }
        // Master Lyrium Potion (430021): 400 + Spellpower * 0.5
        430_021 => {
            let mana = 400.0 + sp * 0.5;
            b.section(EffectSection::Self_);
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
            b.section(EffectSection::Self_);
            b.good_formula(
                "Stamina",
                format!("+{}", format_num(stam)),
                &format!("{} + Spellpower x 0.5", format_num(base)),
            );
        }
        // Dispel Grenade (430040)
        430_040 => {
            b.section(EffectSection::Area);
            b.note("Dispels magical effects");
            b.aoe_or("Radius", 2.5);
        }
        // Elemental Grenade (430041): 30 each Fire, Cold, Electricity, Nature, Spirit (150 total)
        430_041 => {
            b.section(EffectSection::Area);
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
                b.section(EffectSection::Enemies);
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
                b.section(EffectSection::Self_);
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
                b.section(EffectSection::Enemies);
                b.note("Dispels magical effects");
                b.sub_note("(On hit)");
                b.duration(60.0);
            }
        }
        // Dworkin the Mad's Explosives (430120): 120 Fire Damage + 120 Fire DoT (5s) + Knockback (normal rank), 5m
        430_120 => {
            b.section(EffectSection::Area);
            b.plain("Fire damage", "120");
            b.plain("Fire damage (burn)", "120");
            b.sub_duration(5.0);
            b.note("Knockback");
            b.sub_note("(Normal rank)");
            b.aoe_or("Radius", 5.0);
        }
        // Dworkin's High Explosives (430121): 240 Fire Damage + 240 Fire DoT (5s) + Knockback (non-boss), 10m
        430_121 => {
            b.section(EffectSection::Area);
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
