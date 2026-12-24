//! Wave 7 structured ability specs: all remaining player-facing special, companion, Fade-form, consumable, trap, and
//! DLC abilities across the full Dragon Age: Origins Ultimate Edition:
//! - Base special / racial / companion / Fade-form abilities: `Dwarven Resistance` (`3080`), Wynne's `Vessel of the
//!   Spirit` (`10510`, live `gen_im_acc_amu_am11` Aneirin's Token detection), `Divide the Swarm` (`17029`), Fade forms
//!   (`100080`–`100084`), `Mabari Dominance` (`200261`), and `Drain Life` (`310600`)
//! - Base consumables, bombs, tomes, and all 25 crafted traps (`200004`–`200260`, `420000`–`420002`, `311000`, `430101`,
//!   `460191`) plus Awakening crafted traps (`430060`–`430063`) & `Rashvine Nettle` (`430201`)
//! - **Golems of Amgarrak** (`DAO_PRC_GIB`): Runic Golem spells & attacks (`480007`–`480030`) and Jerrik's Bronto
//! - **Witch Hunt** (`DAO_PRC_STR`): `Dog Sniff` (`460150`) and `Blood of the Elvenkind` (`460190`)
//! - **Darkspawn Chronicles** (`DAO_PRC_DRK`): `Enthrall` (`460000`), `Execute Thrall` (`460011`), `Fire Bomb`
//!   (`460001`), Orb of Dominance (`460090`), and all playable Thrall abilities (`460002`–`460012`).
//!
//! Audited directly from `spell_wynne.ncs`, `monster_singletarget.ncs`, `spell_shapeshift.ncs`, `spell_drainlife.ncs`,
//! `item_singletarget.ncs`, `item_aoe_instant.ncs`, `item_aoe_duration.ncs`, `trap_crafted.ncs`, `gxa_trap_crafted.ncs`,
//! `gib_sentinel_*.ncs`, `gib_talent_bronto*.ncs`, `gib_singletarget.ncs`, `gib_aoe_instant.ncs`, `str_talent_dog.ncs`,
//! `str400_reveal_spell.ncs`, and `drk_*.ncs`.

use paragon_types::constants::property::{
    ARMOR_PENETRATION, ATTACK, CONSTITUTION, DEFENSE, HEALTH, LEVEL, MANA_STAMINA, SPELLPOWER, STRENGTH, WILLPOWER,
};

use super::super::format::format_num;
use super::super::props::{
    PROP_COMBAT_HEALTH_REGEN, PROP_COMBAT_MANA_REGEN, PROP_DAMAGE_BONUS_ELECTRICITY, PROP_MANA_REGEN, PROP_RES_COLD,
    PROP_RES_ELECTRICITY, PROP_RES_FIRE, PROP_RES_NATURE, PROP_RES_SPIRIT,
};
use super::SpecBuilder;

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

/// Builds a Wave 7 spec (remaining base/special/consumable/trap + GIB/STR/DRK DLC abilities). Returns `true` if
/// `b.ctx.ability` matched.
#[allow(clippy::too_many_lines)]
pub(super) fn build(b: &mut SpecBuilder<'_>) -> bool {
    let ctx = b.ctx;
    let sp = ctx.spellpower();
    let str_mod = (ctx.prop_total(STRENGTH) - 10.0).max(0.0);
    let level = ctx.prop_total(LEVEL).max(1.0);

    match ctx.ability {
        // =========================================================================
        // BASE SPECIAL / RACIAL / COMPANION / FADE FORMS / SHAPESHIFTER
        // =========================================================================
        // Dwarven Resistance (3080): GDA passive row 1 (+10% Spell Resistance)
        3080 => {
            b.section("Effects (Self)");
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

            b.section("Effects (Self)");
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
            b.sub_bad("Movement speed", "-40%");
            b.sub_duration(60.0);
            if !upgraded {
                b.sub_bad("Stun", "10s");
            }

            b.section("Effects (Area)");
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
            b.section("Effects (Self)");
            b.bad("Spirit damage", "30");
            b.sub_note("(Scaled by Fatigue)");
            b.sub_note("(Absorbed by Mana Shield)");
            b.section("Effects (Target)");
            b.plain("Incapacitate", "8.5s");
            b.sub_note("(Non-boss)");
        }
        // Fade Forms (spell_shapeshift 100080..=100084): live probed stat shifts + form identity
        100_080 => {
            b.section("Effects (Self)");
            b.note("Transforms into a Stone Golem");
            b.note("Grants Slam, Quake, and Hurl abilities");
            if let Some(p) = ctx.probed {
                for m in &p.modifiers {
                    b.prop(m.property, m.amount);
                }
            }
        }
        100_081 => {
            b.section("Effects (Self)");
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
            b.section("Effects (Self)");
            b.note("Transforms into a Burning Man");
            b.note("Grants Fireball and Flame Blast abilities");
            if let Some(p) = ctx.probed {
                for m in &p.modifiers {
                    b.prop(m.property, m.amount);
                }
            }
        }
        100_084 => {
            b.section("Effects (Self)");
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
            b.section("Effects (Self)");
            b.prop(STRENGTH, 2.0);
            b.prop(WILLPOWER, 2.0);
            b.prop(CONSTITUTION, 2.0);
        }
        // Drain Life (spell_drainlife 310600): Base (100 + Spellpower) * 0.2 Spirit & Heal (0.3 vs. Vulnerability Hex)
        310_600 => {
            let base = (100.0 + sp) * 0.2;
            let combo = (100.0 + sp) * 0.3;
            b.section("Effects (Self)");
            b.good_formula("Health", format!("+{}", format_num(base)), "(100 + Spellpower) x 0.2");
            b.blank_line();
            b.note("Improved Drain (vs. Vulnerability Hex)");
            b.sub_good_formula("Health", format!("+{}", format_num(combo)), "(100 + Spellpower) x 0.3");
            b.section("Effects (Target)");
            b.plain_formula("Spirit damage", format_num(base), "(100 + Spellpower) x 0.2");
            b.blank_line();
            b.note("Improved Drain (vs. Vulnerability Hex)");
            b.sub_plain_formula("Spirit damage", format_num(combo), "(100 + Spellpower) x 0.3");
        }

        // =========================================================================
        // BASE CONSUMABLES, BOMBS, & TOMES
        // =========================================================================
        // Elemental Resistance Crystals (item_singletarget 200004..=200008): +10% Res for 60s
        200_004 => {
            b.section("Effects (Self)");
            b.prop(PROP_RES_FIRE, 10.0);
            b.sub_plain("Duration", "60s");
        }
        200_005 => {
            b.section("Effects (Self)");
            b.prop(PROP_RES_COLD, 10.0);
            b.sub_plain("Duration", "60s");
        }
        200_006 => {
            b.section("Effects (Self)");
            b.prop(PROP_RES_NATURE, 10.0);
            b.sub_plain("Duration", "60s");
        }
        200_007 => {
            b.section("Effects (Self)");
            b.prop(PROP_RES_ELECTRICITY, 10.0);
            b.sub_plain("Duration", "60s");
        }
        200_008 => {
            b.section("Effects (Self)");
            b.prop(PROP_RES_SPIRIT, 10.0);
            b.sub_plain("Duration", "60s");
        }
        // Shimmering Orb of Light (item_singletarget 200014): +(50 + Spellpower) Health
        200_014 => {
            let heal = 50.0 + sp;
            b.section("Effects (Self)");
            b.good_formula("Health", format!("+{}", format_num(heal)), "50 + Spellpower");
        }
        // Elemental Bombs & Flasks (item_aoe_instant 200120..=200124): 80 elemental damage, 2.5m radius
        200_120 => {
            b.section("Effects (Area)");
            b.plain("Nature damage", "80");
            b.aoe_or("Radius", 2.5);
        }
        200_121 => {
            b.section("Effects (Area)");
            b.plain("Fire damage", "80");
            b.aoe_or("Radius", 2.5);
        }
        200_122 => {
            b.section("Effects (Area)");
            b.plain("Cold damage", "80");
            b.aoe_or("Radius", 2.5);
        }
        200_123 => {
            b.section("Effects (Area)");
            b.plain("Electricity damage", "80");
            b.aoe_or("Radius", 2.5);
        }
        200_124 => {
            b.section("Effects (Area)");
            b.plain("Spirit damage", "80");
            b.aoe_or("Radius", 2.5);
        }
        // Cure Potion (item_singletarget 200251)
        200_251 => {
            b.section("Effects (Self)");
            b.note("Dispels magical effects");
        }
        // Tomes (item_book / item_book_lel / gxa_item / gib_item / str000ip_tome_focus)
        200_258 | 420_000 => {
            b.section("Effects (Self)");
            b.good("Talent / spell points", "+1");
        }
        200_259 | 420_001 => {
            b.section("Effects (Self)");
            b.good("Skill points", "+1");
        }
        200_260 | 420_002 => {
            b.section("Effects (Self)");
            b.good("Attribute points", "+1");
        }
        311_000 | 430_101 | 460_191 => {
            b.section("Effects (Self)");
            b.good("Respec", "Resets Attributes, Skills, Talents/Spells, Specializations");
        }

        // =========================================================================
        // BASE CRAFTED TRAPS (trap_crafted / item_aoe_duration 200210..=200234)
        // =========================================================================
        // Small / Large Grease Trap (200210, 200211)
        200_210 | 200_211 => {
            b.section("Effects (Area)");
            b.bad("Movement speed", "-50%");
            b.note("Knockdown (Physical resistance check)");
            b.plain("Duration", "20s");
            b.aoe_or("Radius", if ctx.ability == 200_210 { 2.5 } else { 5.0 });
        }
        // Acidic Grease Trap (200212)
        200_212 => {
            b.section("Effects (Area)");
            b.bad("Movement speed", "-50%");
            b.note("Knockdown (Physical resistance check)");
            b.plain_formula("Nature damage", "80", "4/s over 20s");
            b.plain("Duration", "20s");
            b.aoe_or("Radius", 5.0);
        }
        // Small / Large Caltrop Trap (item_aoe_duration 200213, 200214): 8 Physical every 2s, -40% Move Speed, 60s
        200_213 | 200_214 => {
            b.section("Effects (Area)");
            b.plain_formula("Physical damage", "8 / 2s", "4 x 2\n\nTicks every 2s");
            b.bad("Movement speed", "-40%");
            b.aoe_or("Radius", if ctx.ability == 200_213 { 2.5 } else { 5.0 });
            b.plain("Duration", "60s");
        }
        // Poisoned Caltrop Trap (item_aoe_duration 200215): 8 x 2 = 16 Physical every 2s, -40% Move Speed, 60s
        200_215 => {
            b.section("Effects (Area)");
            b.plain_formula(
                "Physical damage",
                "16 / 2s",
                "8 x 2 (second hit deals Physical)\n\nTicks every 2s",
            );
            b.bad("Movement speed", "-40%");
            b.aoe_or("Radius", 5.0);
            b.plain("Duration", "60s");
        }
        // Mild / Regular Choking Powder Trap (200216, 200217)
        200_216 | 200_217 => {
            let (dur, rad) = if ctx.ability == 200_216 {
                ("10s", 2.5)
            } else {
                ("20s", 5.0)
            };
            b.section("Effects (Area)");
            b.plain("Disorient (Physical resistance check)", dur);
            b.bad("Movement speed", "-40%");
            b.sub_plain("Duration", dur);
            b.aoe_or("Radius", rad);
        }
        // Choking Powder Cloud Trap (200218)
        200_218 => {
            b.section("Effects (Area)");
            b.plain("Disorient (Physical resistance check)", "20s");
            b.bad("Movement speed", "-40%");
            b.aoe_or("Radius", 5.0);
            b.plain("Duration", "20s");
        }
        // Mild / Interesting / Overpowering Lures (200219..=200221)
        200_219 => {
            b.section("Effects (Enemies)");
            b.plain("Distract (Mental resistance check)", "10s");
            b.sub_plain("Max rank", "Normal");
            b.aoe_or("Radius", 5.0);
        }
        200_220 => {
            b.section("Effects (Enemies)");
            b.plain("Distract (Mental resistance check)", "20s");
            b.sub_plain("Max rank", "Lieutenant");
            b.aoe_or("Radius", 10.0);
        }
        200_221 => {
            b.section("Effects (Enemies)");
            b.plain("Distract (Mental resistance check)", "20s");
            b.sub_plain("Max rank", "Boss");
            b.aoe_or("Radius", 15.0);
        }
        // Small / Large Shrapnel Trap (200222, 200223)
        200_222 => {
            b.section("Effects (Area)");
            b.plain("Physical damage", "60");
            b.aoe_or("Radius", 2.5);
        }
        200_223 => {
            b.section("Effects (Area)");
            b.plain("Physical damage", "80");
            b.aoe_or("Radius", 5.0);
        }
        // Small / Large Claw Trap (200224, 200225)
        200_224 => {
            b.section("Effects (Target)");
            b.plain("Physical damage", "100");
            b.plain("Immobilize (Physical resistance check)", "15s");
        }
        200_225 => {
            b.section("Effects (Target)");
            b.plain("Physical damage", "150");
            b.plain("Immobilize (Physical resistance check)", "15s");
        }
        // Spring Trap (200226)
        200_226 => {
            b.section("Effects (Target)");
            b.plain("Knockdown (Physical resistance check)", "5s");
        }
        // Mild / Regular Sleeping Gas Trap (200227, 200228)
        200_227 => {
            b.section("Effects (Area)");
            b.plain("Sleep (Physical resistance check)", "10s");
            b.aoe_or("Radius", 2.5);
        }
        200_228 => {
            b.section("Effects (Area)");
            b.plain("Sleep (Physical resistance check)", "20s");
            b.aoe_or("Radius", 5.0);
        }
        // Sleeping Gas Cloud Trap (200229)
        200_229 => {
            b.section("Effects (Area)");
            b.plain("Sleep (Physical resistance check)", "20s");
            b.aoe_or("Radius", 5.0);
            b.plain("Duration", "20s");
        }
        // Elemental Traps (200230..=200234): 100 elemental damage, 2.5m radius
        200_230 => {
            b.section("Effects (Area)");
            b.plain("Nature damage", "100");
            b.aoe_or("Radius", 2.5);
        }
        200_231 => {
            b.section("Effects (Area)");
            b.plain("Fire damage", "100");
            b.aoe_or("Radius", 2.5);
        }
        200_232 => {
            b.section("Effects (Area)");
            b.plain("Cold damage", "100");
            b.aoe_or("Radius", 2.5);
        }
        200_233 => {
            b.section("Effects (Area)");
            b.plain("Electricity damage", "100");
            b.aoe_or("Radius", 2.5);
        }
        200_234 => {
            b.section("Effects (Area)");
            b.plain("Spirit damage", "100");
            b.aoe_or("Radius", 2.5);
        }

        // =========================================================================
        // AWAKENING CRAFTED TRAPS & CONSUMABLE (gxa_trap_crafted 430060..=430063, 430201)
        // =========================================================================
        // Dispel Trap (430060): hostile enemies in 5m
        430_060 => {
            b.section("Effects (Enemies)");
            b.note("Dispels magical effects");
            b.plain("Radius", "5m");
        }
        // Elemental Trap (430061): 40 of each of the 5 elements = 200 total (hostile enemies in 5m)
        430_061 => {
            b.section("Effects (Enemies)");
            b.plain("Fire damage", "40");
            b.plain("Cold damage", "40");
            b.plain("Electricity damage", "40");
            b.plain("Nature damage", "40");
            b.plain("Spirit damage", "40");
            b.plain("Radius", "5m");
        }
        // Pull Trap (gxa_aoe_duration 430062, persistent_gxa 20300): pulls enemies (knockdown, automatic) every 4s for 20s, 7.5m
        430_062 => {
            b.section("Effects (Enemies)");
            b.plain("Pulls enemies (knockdown)", "Every 4s");
            b.sub_note("(Automatic)");
            b.aoe_persistent(20_300, 7.5);
            b.plain("Duration", "20s");
        }
        // Misdirection Cloud Trap (430063, persistent_gxa 20301): enemies in 7.5m for 20s
        430_063 => {
            b.section("Effects (Enemies)");
            b.note("Normal attacks miss");
            b.note("Critical hits become normal hits");
            b.aoe_persistent(20_301, 7.5);
            b.plain("Duration", "20s");
        }
        // Rashvine Nettle (430201, gxaip_herb_11.ncs): -1 Willpower for 20s when harvested
        430_201 => {
            b.section("Effects (Self)");
            b.prop(WILLPOWER, -1.0);
            b.sub_duration(20.0);
        }

        // =========================================================================
        // GOLEMS OF AMGARRAK (`DAO_PRC_GIB`: Runic Golem + Jerrik's Bronto)
        // =========================================================================
        // Bronto Charge (gib_singletarget 480007): Crit +3 Armor Penetration + Knockdown (Phys resist)
        480_007 => {
            b.section("Effects (Target)");
            b.weapon_hit(Some("Crit"), ctx.probed_damage(0));
            b.prop(ARMOR_PENETRATION, 3.0);
            b.note("Knockdown (Physical resistance check)");
        }
        // Runic Golem Slam (gib_singletarget 480008): Crit + automatic Knockback
        480_008 => {
            b.section("Effects (Target)");
            b.weapon_hit(Some("Crit"), ctx.probed_damage(0));
            b.note("Knockback");
            b.sub_note("(Automatic)");
        }
        // Runic Golem Quake (gib_singletarget 480009): Area 50% weapon damage + Stun 6s (Physical resist), 5m
        480_009 => {
            b.section("Effects (Area)");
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
            b.section("Effects (Area)");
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
            b.section("Effects (Self)");
            b.passive_gda();
        }
        // Critical Hit Immunity (480012)
        480_012 => {
            b.section("Effects (Self)");
            b.good("Critical hits", "Immune");
        }
        // Runic Golem Group Heal (gib_sentinel_singletarget 480014, 480025): (100 + SP) * 0.5
        480_014 | 480_025 => {
            let heal = (100.0 + sp) * 0.5;
            b.section("Effects (Party)");
            b.good_formula("Health", format!("+{}", format_num(heal)), "(100 + Spellpower) x 0.5");
        }
        // Runic Golem Flaming Weapons (gib_sentinel_modal 480015, 480026): Min(15, Max(1, SP / 5)) Fire Damage on hit
        480_015 | 480_026 => {
            let fire = (sp / 5.0).clamp(1.0, 15.0);
            b.section("Effects (Party)");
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
            b.section("Effects (Enemies)");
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
            b.section("Effects (Area)");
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
            b.section("Effects (Self)");
            b.prop(PROP_MANA_REGEN, 5.0);
            b.prop(PROP_COMBAT_MANA_REGEN, 5.0);
            b.prop(PROP_COMBAT_HEALTH_REGEN, 3.0);
            b.section("Effects (Allies)");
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
            b.section("Effects (Fallen Allies)");
            b.good("Revives", "Fallen party members");
            b.good_formula("Health", format!("+{}", format_num(heal)), "(100 + Spellpower) x 0.3");
            b.aoe_or("Radius", 2.5);
        }
        // Summon Bronto (gib_talent_bronto 480020)
        480_020 => {
            b.section("Effects (Self)");
            b.good("Summon", "Bronto companion");
        }
        // Bronto Taunt (gib_talent_bronto_taunt 480023): +300 Threat (10m)
        480_023 => {
            b.section("Effects (Enemies)");
            b.bad("Threat", "+300");
            b.aoe_or("Radius", 10.0);
        }

        // =========================================================================
        // WITCH HUNT (`DAO_PRC_STR`)
        // =========================================================================
        // Dog Sniff (str_talent_dog 460150): reveals hidden quest objects and trails
        460_150 => {
            b.section("Effects (Target)");
            b.note("Reveals hidden objects and scent trails");
        }
        // Blood of the Elvenkind / Reveal (str400_reveal_spell 460190, 460200)
        460_190 | 460_200 => {
            b.section("Effects (Area)");
            b.note("Reveals Lights of Arlathan");
            b.aoe_or("Radius", 7.5);
        }

        // =========================================================================
        // DARKSPAWN CHRONICLES (`DAO_PRC_DRK`)
        // =========================================================================
        // Enthrall (drk_talent_recruit 460000)
        460_000 => {
            b.section("Effects (Target)");
            b.good("Enthrall", "Recruits darkspawn as thrall (max 3)");
            b.sub_note("Using on an active thrall executes it");
        }
        // Fire Bomb (drk_item_aoe_instant 460001): 80 Fire Damage, 3m radius
        460_001 => {
            b.section("Effects (Area)");
            b.plain("Fire damage", "80");
            b.aoe_or("Radius", 3.0);
        }
        // Ogre Stomp (drk_talent_singletarget 460002): 0.75x damage + Knockdown (4m)
        460_002 => {
            b.section("Effects (Area)");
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
            b.section("Effects (Target)");
            b.weapon_hit(Some("Crit"), ctx.probed_damage(0));
            b.prop(ARMOR_PENETRATION, 3.0);
            b.note("Knockdown");
            b.sub_note("(Automatic)");
        }
        // Ogre Hurl (drk_talent_aoe_instant 460004): (100 + Str mod) * 0.5 Physical + Knockdown (6m)
        460_004 => {
            let dmg = (100.0 + str_mod) * 0.5;
            b.section("Effects (Area)");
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
            b.section("Effects (Target)");
            b.plain("Attacks", "4");
            b.sub_note("(Humanoid targets)");
            b.sub_note("(Blocked by knockdown immunity)");
            if let Some(dmg) = ctx.probed_damage(0) {
                b.sub_plain("Physical damage (per hit)", format_num(dmg));
            }
        }
        // Blight Wolf Charge (drk_talent_singletarget 460006): Hit + Knockdown
        460_006 => {
            b.section("Effects (Target)");
            b.weapon_hit(None, ctx.probed_damage(0));
            b.note("Knockdown (Physical resistance check)");
        }
        // Blight Wolf Shred (drk_talent_singletarget 460007): Crit + 100% hit damage Bleed over 10s (no resist check)
        460_007 => {
            b.section("Effects (Target)");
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
            b.section("Effects (Target)");
            b.bad("Defense (Mental resistance check)", "-15");
            b.sub_plain("Duration", "30s");
        }
        // Blight Wolf Howl (drk_talent_singletarget 460009): Self Attack +5 (10s); Enemies Defense -5 (10s, Mental resist) in 5m
        460_009 => {
            b.section("Effects (Self)");
            b.good("Attack", "+5");
            b.sub_duration(10.0);
            b.section("Effects (Enemies)");
            b.bad("Defense (Mental resistance check)", "-5");
            b.sub_duration(10.0);
            b.plain("Radius", "5m");
        }
        // Ogre Smash (drk_talent_singletarget 460010): Crit + automatic Knockback (no resist check)
        460_010 => {
            b.section("Effects (Target)");
            b.weapon_hit(Some("Crit"), ctx.probed_damage(0));
            b.note("Knockback");
            b.sub_note("(Automatic)");
        }
        // Execute Thrall (drk_talent_dismiss 460011)
        460_011 => {
            b.section("Effects (Ally)");
            b.bad("Thrall", "Executed (frees a thrall slot)");
        }
        // Shriek Terrorize (drk_talent_singletarget 460012): Level * 2 Spirit Damage + Stun 3s (Mental resist), 8m
        460_012 => {
            let dmg = level * 2.0;
            b.section("Effects (Enemies)");
            b.plain_formula("Spirit damage", format_num(dmg), "Level x 2");
            b.plain("Stun (Mental resistance check)", "3s");
            b.plain("Radius", "8m");
        }
        // Orb of Dominance (drk_o_abil_orb 460090)
        460_090 => {
            b.section("Effects (Enemies)");
            b.note("Temporarily enthralls targeted darkspawn");
            b.aoe_or("Radius", 3.0);
        }

        _ => return false,
    }
    true
}
