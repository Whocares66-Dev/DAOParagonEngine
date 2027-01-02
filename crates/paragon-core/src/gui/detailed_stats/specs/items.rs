//! Script-audited structured specifications for consumables, potions, salves, balms, weapon coatings, poisons,
//! bombs, crystals, tomes, and crafted traps (base game and Awakening).

use paragon_types::constants::property::{ARMOR, DEFENSE, WILLPOWER};

use super::super::format::format_num;
use super::super::probe::ProbeTarget;
use super::super::props::{
    PROP_ATTACK_SPEED, PROP_COMBAT_HEALTH_REGEN, PROP_COMBAT_MANA_REGEN, PROP_HEALTH_REGEN, PROP_MANA_REGEN,
    PROP_MENTAL_RESISTANCE, PROP_PHYSICAL_RESISTANCE, PROP_RANGED_AIM_SPEED, PROP_RES_COLD, PROP_RES_ELECTRICITY,
    PROP_RES_FIRE, PROP_RES_NATURE, PROP_RES_SPIRIT,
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
        // Health Poultices (200010..=200013, 200014 Shimmering Orb, 430010..=430012 Awakening): +(50 + Spellpower) * mult
        200_010..=200_014 | 430_010..=430_012 => {
            let mult = match ctx.ability {
                200_010 | 200_014 => 1.0,
                200_011 => 2.0,
                200_012 => 3.0,
                200_013 => 4.0,
                430_010 | 430_012 => 6.0,
                _ => 8.0,
            };
            let heal = (50.0 + sp) * mult;
            let formula = if (mult - 1.0).abs() < 0.01 {
                "50 + Spellpower".to_owned()
            } else {
                format!("(50 + Spellpower) x {}", format_num(mult))
            };
            b.section(EffectSection::Self_);
            b.good_formula("Health", format!("+{}", format_num(heal)), &formula);
        }
        // Lyrium Potions (200030..=200033, 430020..=430022) & Stamina Draughts (430030..=430036): base + Spellpower * 0.5
        200_030..=200_033 | 430_020..=430_022 | 430_030..=430_036 => {
            let (label, base) = match ctx.ability {
                200_030..=200_033 => ("Mana", ((ctx.ability - 200_029) * 50) as f32),
                430_020 | 430_022 => ("Mana", 300.0),
                430_021 => ("Mana", 400.0),
                430_030 => ("Stamina", 50.0),
                430_031 => ("Stamina", 100.0),
                430_032 => ("Stamina", 150.0),
                430_033 => ("Stamina", 200.0),
                430_034 | 430_036 => ("Stamina", 300.0),
                _ => ("Stamina", 400.0),
            };
            let amount = base + sp * 0.5;
            b.section(EffectSection::Self_);
            b.good_formula(
                label,
                format!("+{}", format_num(amount)),
                &format!("{} + Spellpower x 0.5", format_num(base)),
            );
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
            b.emit_extra_probed_mods(&[PROP_ATTACK_SPEED, PROP_RANGED_AIM_SPEED]);
            b.duration(b.ctx.probed_mod_dur(PROP_ATTACK_SPEED, 60.0));
        }
        // Mabari Crunch (200044) & Double-Baked Mabari Crunch (200045)
        200_044 | 200_045 => {
            let (injuries, regen) = if ctx.ability == 200_044 {
                ("-1", 8.0)
            } else {
                ("-3", 16.0)
            };
            b.good("Injuries", injuries);
            b.probed_prop(PROP_HEALTH_REGEN, regen);
            b.probed_prop(PROP_COMBAT_HEALTH_REGEN, regen);
            b.probed_prop(PROP_MANA_REGEN, regen);
            b.probed_prop(PROP_COMBAT_MANA_REGEN, regen);
            b.duration(b.ctx.probed_mod_dur(PROP_HEALTH_REGEN, 10.0));
        }
        // Injury Kits (200050, 200051, 200052): Injuries -1 / -3 / -All (green) + Health
        200_050..=200_052 => {
            let (injuries, default_heal) = match ctx.ability {
                200_050 => ("-1", 10.0),
                200_051 => ("-3", 20.0),
                _ => ("-All", 40.0),
            };
            b.good("Injuries", injuries);
            b.signed("Health", b.ctx.probed_heal(default_heal), false, true);
        }
        // Elemental Resistance Salves/Balms/Elixirs (180s) & Elemental Resistance Crystals (60s)
        200_004..=200_008
        | 200_060
        | 200_062
        | 200_070
        | 200_072
        | 200_080
        | 200_082
        | 200_090
        | 200_092
        | 200_100
        | 200_102 => {
            let (prop, amount, default_dur) = match ctx.ability {
                200_004 => (PROP_RES_FIRE, 10.0, 60.0),
                200_005 => (PROP_RES_COLD, 10.0, 60.0),
                200_006 => (PROP_RES_NATURE, 10.0, 60.0),
                200_007 => (PROP_RES_ELECTRICITY, 10.0, 60.0),
                200_008 => (PROP_RES_SPIRIT, 10.0, 60.0),
                200_060 => (PROP_RES_COLD, 30.0, 180.0),
                200_062 => (PROP_RES_COLD, 60.0, 180.0),
                200_070 => (PROP_RES_FIRE, 30.0, 180.0),
                200_072 => (PROP_RES_FIRE, 60.0, 180.0),
                200_080 => (PROP_RES_ELECTRICITY, 30.0, 180.0),
                200_082 => (PROP_RES_ELECTRICITY, 60.0, 180.0),
                200_090 => (PROP_RES_NATURE, 30.0, 180.0),
                200_092 => (PROP_RES_NATURE, 60.0, 180.0),
                200_100 => (PROP_RES_SPIRIT, 30.0, 180.0),
                _ => (PROP_RES_SPIRIT, 60.0, 180.0),
            };
            b.section(EffectSection::Self_);
            b.probed_prop(prop, amount);
            b.sub_duration(b.ctx.probed_mod_dur(prop, default_dur));
        }
        // Weapon Coatings (200110..=200114): itemprps.gda Float0 (+2 for Acidic/Flaming/Freezing/Soulrot, +3 for Shock), 60s
        200_110..=200_114 => {
            let (label, val) = match ctx.ability {
                200_110 => ("Melee nature damage", "+2"),
                200_111 => ("Melee fire damage", "+2"),
                200_112 => ("Melee cold damage", "+2"),
                200_113 => ("Melee electricity damage", "+3"),
                _ => ("Melee spirit damage", "+2"),
            };
            b.section(EffectSection::Self_);
            b.good(label, val);
            b.duration(60.0);
        }
        // Weapon Poisons (200235..=200249): 60s coating duration on Self; on-hit procs on Target.
        // Note: `abi_base.gda` sets `AOE_Idx = 300` on all weapon poisons, so `EffectSection::Self_` and
        // `EffectSection::Target` must be set explicitly rather than relying on `default_section`.
        // Venom / Concentrated Venom / Adder's Kiss (3008 power 1/2/3): +tier Nature, -40% Move Speed (12/13/14s, 10/15/20% chance, no resist check)
        200_235 | 200_237 | 200_242 => {
            let tier = match b.ctx.ability {
                200_235 => 1,
                200_237 => 2,
                _ => 3,
            };
            b.section(EffectSection::Self_);
            b.good("Melee nature damage", format!("+{tier}"));
            b.duration(60.0);
            b.section(EffectSection::Target);
            b.movement_speed(-40.0);
            b.sub_duration((11 + tier) as f32);
            b.sub_plain("Proc chance", format!("{}%", (tier + 1) * 5));
        }
        // Deathroot Extract / Concentrated Deathroot / Fleshrot (3009 power 1/2/3): +tier Nature, Stun 4/5/6s (10/15/20% chance, no resist check)
        200_236 | 200_239 | 200_245 => {
            let tier = match b.ctx.ability {
                200_236 => 1,
                200_239 => 2,
                _ => 3,
            };
            b.section(EffectSection::Self_);
            b.good("Melee nature damage", format!("+{tier}"));
            b.duration(60.0);
            b.section(EffectSection::Target);
            b.plain("Stun", format!("{}s", 3 + tier));
            b.sub_plain("Proc chance", format!("{}%", (tier + 1) * 5));
        }
        // Crow Poison / Concentrated Crow Poison (3010 power 1/2, Float0=3): +3/+6 Nature;
        // Stun 7/8s (10/15% chance) is gated on `itemprps` row 3010 `AbilityId != 0` (0 in unpatched vanilla)
        200_238 | 200_244 => {
            let tier = if b.ctx.ability == 200_238 { 1 } else { 2 };
            b.section(EffectSection::Self_);
            b.good("Melee nature damage", format!("+{}", tier * 3));
            b.duration(60.0);
            let crow_abi = b
                .ctx
                .tables
                .m2da_int(107 /* itemprps.gda */, "AbilityId", 3010, "")
                .unwrap_or(0);
            if crow_abi != 0 {
                b.section(EffectSection::Target);
                b.plain("Stun", format!("{}s", 6 + tier));
                b.sub_plain("Proc chance", format!("{}%", (tier + 1) * 5));
            }
        }
        // Soldier's Bane (200240/200246) & Magebane (200241/200247): vanilla restores +5/+10 Stamina/Mana on hit;
        // modded/fixed `EVENT_TYPE_ITEM_ONHIT` scripts drain -5/-10 Stamina/Mana.
        200_240 | 200_246 | 200_241 | 200_247 => {
            let (label, target_note, default_delta) = match ctx.ability {
                200_240 => ("Stamina", "(vs. non-mages)", 5.0),
                200_246 => ("Stamina", "(vs. non-mages)", 10.0),
                200_241 => ("Mana", "(vs. mages)", 5.0),
                _ => ("Mana", "(vs. mages)", 10.0),
            };
            let delta = b.ctx.probed_mana_stamina(ProbeTarget::Enemy).unwrap_or(default_delta);
            b.section(EffectSection::Target);
            b.signed(label, delta, false, true);
            b.sub_note("(On hit)");
            b.sub_note(target_note);
            b.duration(60.0);
        }
        // Demonic Poison / Concentrated Demonic Poison (3013 power 1/2): Bonus Spirit Damage on hit
        200_243 | 200_248 => {
            let dmg = if b.ctx.ability == 200_243 { 5 } else { 10 };
            b.section(EffectSection::Self_);
            b.good("Melee spirit damage", format!("+{dmg}"));
            b.duration(60.0);
        }
        // Quiet Death (3014 power 10): +10 Nature, Instant kill below 20% HP (55% chance, Normal rank or weaker)
        200_249 => {
            b.section(EffectSection::Self_);
            b.good("Melee nature damage", "+10");
            b.duration(60.0);
            b.section(EffectSection::Target);
            b.plain("Instant kill", "20% Health or less");
            b.sub_plain("Proc chance", "55%");
            b.sub_note("(Normal rank)");
        }

        // =========================================================================
        // BASE CONSUMABLES, BOMBS, & TOMES
        // =========================================================================
        // Elemental Bombs & Flasks (200120..=200124: 80 dmg) & Elemental Traps (200230..=200234: 100 dmg), 2.5m radius
        200_120..=200_124 | 200_230..=200_234 => {
            let (base, dmg) = if ctx.ability < 200_200 {
                (200_120, "80")
            } else {
                (200_230, "100")
            };
            let label = match ctx.ability - base {
                0 => "Nature damage",
                1 => "Fire damage",
                2 => "Cold damage",
                3 => "Electricity damage",
                _ => "Spirit damage",
            };
            b.section(EffectSection::Area);
            b.plain(label, dmg);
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
        200_219..=200_221 => {
            let (dur, rank, rad) = match ctx.ability {
                200_219 => ("10s", "Normal", 5.0),
                200_220 => ("20s", "Lieutenant", 10.0),
                _ => ("20s", "Boss", 15.0),
            };
            b.section(EffectSection::Enemies);
            b.plain("Distract (Mental resistance check)", dur);
            b.sub_plain("Max rank", rank);
            b.aoe_or("Radius", rad);
        }
        // Small / Large Shrapnel Trap (200222, 200223)
        200_222 | 200_223 => {
            let (dmg, rad) = if ctx.ability == 200_222 {
                ("60", 2.5)
            } else {
                ("80", 5.0)
            };
            b.section(EffectSection::Area);
            b.plain("Physical damage", dmg);
            b.aoe_or("Radius", rad);
        }
        // Small / Large Claw Trap (200224, 200225)
        200_224 | 200_225 => {
            b.section(EffectSection::Target);
            b.plain("Physical damage", if ctx.ability == 200_224 { "100" } else { "150" });
            b.plain("Immobilize (Physical resistance check)", "15s");
        }
        // Spring Trap (200226)
        200_226 => {
            b.section(EffectSection::Target);
            b.plain("Knockdown (Physical resistance check)", "5s");
        }
        // Mild / Regular / Cloud Sleeping Gas Traps (200227..=200229)
        200_227..=200_229 => {
            let (sleep_dur, rad, cloud_dur) = match ctx.ability {
                200_227 => ("10s", 2.5, None),
                200_228 => ("20s", 5.0, None),
                _ => ("20s", 5.0, Some(20.0)),
            };
            b.section(EffectSection::Area);
            b.plain("Sleep (Physical resistance check)", sleep_dur);
            b.aoe_or("Radius", rad);
            if let Some(secs) = cloud_dur {
                b.duration(secs);
            }
        }

        // =========================================================================
        // AWAKENING CRAFTED TRAPS & CONSUMABLE (gxa_trap_crafted 430060..=430063, 430201)
        // =========================================================================
        // Dispel Trap (430060): hostile enemies in 5m (`gxa_trap_crafted.ncs` hardcodes 5.0m; `abi_gxa` 2.5m is trigger footprint)
        430_060 => {
            b.section(EffectSection::Enemies);
            b.note("Dispels magical effects");
            b.plain("Radius", "5m");
        }
        // Elemental Trap (430061): 40 of each of the 5 elements = 200 total (hostile enemies in 5m; hardcoded in script)
        430_061 => {
            b.section(EffectSection::Enemies);
            for label in [
                "Fire damage",
                "Cold damage",
                "Electricity damage",
                "Nature damage",
                "Spirit damage",
            ] {
                b.plain(label, "40");
            }
            b.plain("Radius", "5m");
        }
        // Pull Trap (gxa_aoe_duration 430062, persistent_gxa 20300): pulls enemies (knockdown, automatic) every 4s for 20s, 7.5m
        430_062 => {
            b.section(EffectSection::Enemies);
            b.plain("Pulls enemies (knockdown)", "Every 4s");
            b.sub_note("(Automatic)");
            b.aoe_persistent(20_300, 7.5);
            b.duration(ctx.probed_aoe_dur(20.0));
        }
        // Misdirection Cloud Trap (430063, persistent_gxa 20301): enemies in 7.5m for 20s
        430_063 => {
            b.section(EffectSection::Enemies);
            b.note("Normal attacks miss");
            b.note("Critical hits become normal hits");
            b.aoe_persistent(20_301, 7.5);
            b.duration(ctx.probed_aoe_dur(20.0));
        }
        // Rashvine Nettle (430201, gxaip_herb_11.ncs): -1 Willpower for 20s when harvested
        430_201 => {
            b.section(EffectSection::Self_);
            b.prop(WILLPOWER, -1.0);
            b.sub_duration(20.0);
        }

        // =========================================================================
        // AWAKENING GRENADES, COATINGS, & EXPLOSIVES (`gxa_item.ncs`)
        // =========================================================================
        // Dispel Grenade (430040)
        430_040 => {
            b.section(EffectSection::Area);
            b.note("Dispels magical effects");
            b.aoe_or("Radius", 2.5);
        }
        // Elemental Grenade (430041): 30 each Fire, Cold, Electricity, Nature, Spirit (150 total)
        430_041 => {
            b.section(EffectSection::Area);
            for label in [
                "Fire damage",
                "Cold damage",
                "Electricity damage",
                "Nature damage",
                "Spirit damage",
            ] {
                b.plain(label, "30");
            }
            b.aoe_or("Radius", 2.5);
        }
        // Dispel Coating (430050, itemprps 401012): no effect in vanilla `rules_core.ncs`; modded/fixed
        // `EVENT_TYPE_ITEM_ONHIT` scripts (e.g. `iohmanager.ncs`) dispel magical effects on hit.
        430_050 => {
            if ctx.probed_dispelled() {
                b.section(EffectSection::Target);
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
                b.section(EffectSection::Target);
                b.note("Dispels magical effects");
                b.sub_note("(On hit)");
                b.duration(60.0);
            }
        }
        // Dworkin the Mad's Explosives (430120) & Dworkin's High Explosives (430121)
        430_120 | 430_121 => {
            let (dmg, rank_note, rad) = if ctx.ability == 430_120 {
                ("120", "(Normal rank)", 5.0)
            } else {
                ("240", "(Non-boss)", 10.0)
            };
            b.section(EffectSection::Area);
            b.plain("Fire damage", dmg);
            b.plain("Fire damage (burn)", dmg);
            b.sub_duration(5.0);
            b.note("Knockback");
            b.sub_note(rank_note);
            b.aoe_or("Radius", rad);
        }

        _ => return false,
    }
    true
}
