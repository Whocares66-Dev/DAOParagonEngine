//! Script-audited structured specifications for Wave 3 abilities:
//! - 11 Remaining Specializations (44): Spirit Healer, Arcane Warrior, Blood Mage, Shapeshifter, Templar, Berserker,
//!   Reaver, Assassin, Bard, Ranger, Duelist (Champion is in Wave 1)
//! - Mabari War Hound / Dog (8)
//! - Consumables (47): Health Poultices, Lyrium Potions, Deep Mushroom, Injury Kits, Mabari Crunch, Salves/Balms,
//!   Weapon Coatings, and Weapon Poisons
//!
//! Every formula is audited directly from Dragon Age: Origins' compiled `.ncs` scripts (`spell_modal`,
//! `spell_singletarget`, `spell_aoe_instant`, `spell_aoe_duration`, `spell_shapeshift`, `spell_drainlife`,
//! `talent_modal`, `talent_singletarget`, `talent_aoe_instant`, `talent_devour`, `item_singletarget`, `rules_core`).

use paragon_types::constants::property::{
    ARMOR, ARMOR_PENETRATION, ATTACK, CONSTITUTION, CUNNING, DEFENSE, DEXTERITY, HEALTH, LEVEL, MANA_STAMINA,
    MELEE_CRIT_CHANCE, RANGED_CRIT_CHANCE, STRENGTH, WILLPOWER,
};

use super::{SpecBuilder, sp_elem_damage};
use crate::gui::detailed_stats::format::{format_num, property_name};
use crate::gui::detailed_stats::props::{
    PROP_ATTACK_SPEED, PROP_COMBAT_HEALTH_REGEN, PROP_COMBAT_MANA_REGEN, PROP_DAMAGE_BONUS, PROP_DAMAGE_BONUS_NATURE,
    PROP_DAMAGE_BONUS_SPIRIT, PROP_DISPLACEMENT as PROP_DODGE_CHANCE, PROP_HEALTH_REGEN, PROP_MANA_REGEN,
    PROP_MENTAL_RESISTANCE, PROP_PHYSICAL_RESISTANCE, PROP_RANGED_AIM_SPEED, PROP_RES_COLD as PROP_COLD_RESISTANCE,
    PROP_RES_ELECTRICITY as PROP_ELECTRICITY_RESISTANCE, PROP_RES_FIRE as PROP_FIRE_RESISTANCE,
    PROP_RES_NATURE as PROP_NATURE_RESISTANCE, PROP_RES_SPIRIT as PROP_SPIRIT_RESISTANCE,
};
use crate::tables::{abi_base, passive_abilities};
use crate::world::properties::{BASE, CURRENT};

const TABLE_SHAPECHANGE: i32 = 188;
const ABILITY_MASTER_SHAPESHIFTER: i32 = 17_009;

/// Emits live Spellpower-scaled stats from `shapechange.gda` (table 188) and the form's `PassiveTalent` passive
/// bonuses (`spell_shapeshift.ncs` 0x1e6c..0x2260: `L = Spellpower / 5 + (Master Shapeshifter ? 2 : 0)`, each stat
/// raised to `Base + L * PerLevel` if higher).
fn emit_shapechange_stats(b: &mut SpecBuilder<'_>, ability: i32) {
    let tables = b.ctx.tables;
    let sp = b.ctx.spellpower();
    let master = b.ctx.has_ability(ABILITY_MASTER_SHAPESHIFTER);
    let tier = (sp / 5.0) + if master { 2.0 } else { 0.0 };
    let tier_expr = if master {
        "(Spellpower / 5 + 2)"
    } else {
        "(Spellpower / 5)"
    };

    // Passive form properties (`Bear Properties`, `Spider Properties`, `Swarm Properties`).
    let passive_ab = tables
        .m2da_int(TABLE_SHAPECHANGE, "PassiveTalent", ability, "")
        .unwrap_or(0);
    if passive_ab > 0 {
        let p_id = abi_base::passive_id(tables, passive_ab);
        if p_id > 0 {
            for (prop, amt) in passive_abilities::pairs(tables, p_id) {
                if prop <= 0 {
                    // Matches `CCCreatureStats::ApplyPassive` (`0x0071B8FB`): stops at first 0 slot
                    // (so Bear Properties row 30 does not apply Prop3 after Prop2 == 0).
                    break;
                }
                if let Some(v) = amt
                    && v.abs() >= 0.005
                {
                    b.prop(prop, v);
                }
            }
        }
    }

    // Spellpower-scaled stats (`spell_shapeshift.ncs` 0x1e6c..0x225e):
    // Attributes compare against BASE (`PROPERTY_VALUE_BASE = 2`); Armor/Damage/AP compare against TOTAL (`1`).
    // Whenever `Base + tier * PerLevel > Current`, applies `EffectModifyProperty(prop, Round(target - current))`.
    // Note: `spell_shapeshift.ncs` 0x1fd8..0x2067 falls through from `case 39 (Damage bonus)` into `case 53 (AP)`,
    // so both Damage bonus and Armor penetration use `APBase` / `APLevel` (`3 + tier * 0.2`) in vanilla DAO.
    let specs: [(&str, &str, i32, &str, bool); 6] = [
        ("StrengthBase", "StrengthPerLevel", STRENGTH, "Strength", true),
        (
            "ConstitutionBase",
            "ConstitutionPerLevel",
            CONSTITUTION,
            "Constitution",
            true,
        ),
        ("DexterityBase", "DexterityPerLevel", DEXTERITY, "Dexterity", true),
        ("ArmorBase", "ArmorPerLevel", ARMOR, "Armor", false),
        ("APBase", "APLevel", PROP_DAMAGE_BONUS, "Damage bonus", false),
        ("APBase", "APLevel", ARMOR_PENETRATION, "Armor penetration", false),
    ];
    for (base_col, per_col, prop, label, use_base) in specs {
        let base = tables
            .m2da_float(TABLE_SHAPECHANGE, base_col, ability, "")
            .unwrap_or(0.0);
        let per = tables
            .m2da_float(TABLE_SHAPECHANGE, per_col, ability, "")
            .unwrap_or(0.0);
        if base <= 0.0 && per <= 0.0 {
            continue;
        }
        let target = base + tier * per;
        let current = if use_base {
            b.ctx.creature.map_or(0.0, |id| b.ctx.world.property(id, prop, BASE))
        } else {
            b.ctx.prop_total(prop)
        };
        let diff = target - current;
        let bonus = if diff > 0.0 { (diff + 0.5).floor() } else { 0.0 };
        let floor_expr = if per.abs() >= 0.005 {
            format!("{} + {tier_expr} x {}", format_num(base), format_num(per))
        } else {
            format_num(base)
        };
        let mut formula = format!("Round(Max(0, {floor_expr} - Current))");
        if master {
            formula.push_str("\nIncludes Master Shapeshifter (+2 tier)");
        }
        formula.push_str(&format!(
            "\n\nMin: {}\nCurrent: {}",
            format_num(target),
            format_num(current)
        ));
        if bonus > 0.0 {
            b.good_formula(label, format!("+{}", format_num(bonus)), &formula);
        } else {
            b.plain_formula(label, "+0", &formula);
        }
    }
}

/// Populates `b` if `b.ctx.ability` has a Wave 3 audited spec; returns `true` when handled.
pub(super) fn build(b: &mut SpecBuilder<'_>) -> bool {
    let sp = b.ctx.spellpower();
    match b.ctx.ability {
        // =====================================================================
        // SPIRIT HEALER (4)
        // =====================================================================
        // Group Heal (spell_singletarget 10509 SUPPORT_THE_WEAK): Party Heal +(100 + Spellpower) * 0.5
        10_509 => {
            let heal = (100.0 + sp) * 0.5;
            b.section("Effects (Party)");
            b.good_formula("Health", format!("+{}", format_num(heal)), "(100 + Spellpower) x 0.5");
        }
        // Revival (spell_aoe_instant 10504): Revives fallen allies in 2.5m with +(100 + Spellpower) * 0.3 HP
        10_504 => {
            let heal = (100.0 + sp) * 0.3;
            b.section("Effects (Fallen Allies)");
            b.good_formula("Health", format!("+{}", format_num(heal)), "(100 + Spellpower) x 0.3");
            b.aoe_or("Radius", 2.5);
        }
        // Lifeward (spell_singletarget 10506): Triggers +(100 + Spellpower) * 0.3 Health below 33% HP, 60s
        10_506 => {
            let heal = (100.0 + sp) * 0.3;
            b.good_formula("Health", format!("+{}", format_num(heal)), "(100 + Spellpower) x 0.3");
            b.sub_note("(Below 33% Health)");
            b.sub_duration(60.0);
        }
        // Cleansing Aura (spell_modal + spell_aoe_duration 10507, aoe 220):
        // Self: -10 Mana/Stamina Regen, -10 Combat Mana/Stamina Regen
        // Allies: pulse every 5s heals +(100 + Spellpower) * 0.3 (within 5m, reduced up to 10m) + Injuries -1 (within 5m)
        10_507 => {
            let heal = (100.0 + sp) * 0.3;
            b.section("Effects (Self)");
            b.prop(PROP_MANA_REGEN, -10.0);
            b.prop(PROP_COMBAT_MANA_REGEN, -10.0);
            b.section("Effects (Allies)");
            b.good_formula(
                "Health",
                format!("+{} / 5s", format_num(heal)),
                "(100 + Spellpower) x 0.3\n\nTicks every 5s\nFull within 5m; reduced 5m to 10m",
            );
            b.sub_aoe_persistent(220, 10.0);
            b.good("Injuries", "-1");
            b.sub_plain("Radius", "5m");
        }

        // =====================================================================
        // ARCANE WARRIOR (4)
        // =====================================================================
        // Combat Magic (spell_modal 17023): Uses Magic for melee damage/gear; Attack +(5 + Spellpower / 5)
        // + Aura of Might (17020): +5 Attack, +10 Defense, +5 Damage Bonus
        // + Fade Shroud (17021): +1 Mana Regen, +1 Combat Mana Regen, +25% Dodge
        17_023 => {
            let has_might = b.ctx.has_ability(17_020);
            let has_shroud = b.ctx.has_ability(17_021);
            let base_atk = 5.0 + (sp / 5.0).max(0.0);
            let total_atk = base_atk + if has_might { 5.0 } else { 0.0 };
            let atk_formula = if has_might {
                "5 + Spellpower / 5 + 5 (Aura of Might)"
            } else {
                "5 + Spellpower / 5"
            };
            b.prop_formula(ATTACK, total_atk, atk_formula);
            if has_might {
                b.prop(DEFENSE, 10.0);
                b.prop(PROP_DAMAGE_BONUS, 5.0);
            }
            if has_shroud {
                b.prop(PROP_MANA_REGEN, 1.0);
                b.prop(PROP_COMBAT_MANA_REGEN, 1.0);
                b.prop(PROP_DODGE_CHANCE, 25.0);
            }
            b.note("Uses Magic instead of Strength for melee and gear");
        }
        // Aura of Might (17020): Passive synergy on Combat Magic
        17_020 => {
            b.skill_group(17_023);
            b.sub_prop(ATTACK, 5.0);
            b.sub_prop(DEFENSE, 10.0);
            b.sub_prop(PROP_DAMAGE_BONUS, 5.0);
        }
        // Shimmering Shield (spell_modal 17022): +15 Armor, +75 Mental/Physical Res, +75% Elemental Res, -10 Mana Regen
        17_022 => {
            b.prop(ARMOR, 15.0);
            b.prop(PROP_MENTAL_RESISTANCE, 75.0);
            b.prop(PROP_PHYSICAL_RESISTANCE, 75.0);
            b.good("Elemental resistances", "+75%");
            b.prop(PROP_MANA_REGEN, -10.0);
            b.prop(PROP_COMBAT_MANA_REGEN, -10.0);
        }
        // Fade Shroud (17021): Passive synergy on Combat Magic
        17_021 => {
            b.skill_group(17_023);
            b.sub_prop(PROP_MANA_REGEN, 1.0);
            b.sub_prop(PROP_COMBAT_MANA_REGEN, 1.0);
            b.sub_prop(PROP_DODGE_CHANCE, 25.0);
        }

        // =====================================================================
        // BLOOD MAGE (4)
        // =====================================================================
        // Blood Magic (spell_modal 10700): Casts spells using Health instead of Mana; reduces healing received to 10%
        10_700 => {
            b.note("Uses Health instead of Mana to cast spells");
            b.bad("Healing received", "-90%");
        }
        // Blood Sacrifice (spell_drainlife 10701): Ally (with blood) takes up to 50 unresistable damage;
        // Self heals 200% of damage dealt (up to +100 HP, ignoring Blood Magic's -90% heal penalty)
        10_701 => {
            b.section("Effects (Self)");
            b.good("Health", "200% of damage");
            b.sub_note("(Up to +100)");
            b.sub_note("(Ignores Blood Magic penalty)");
            b.section("Effects (Ally)");
            b.plain("Damage", "Up to 50");
            b.sub_note("(Affects allies with blood)");
        }
        // Blood Wound (spell_aoe_instant 10702): Enemies (with blood) take (100 + Spellpower) * 0.6 Spirit over 10s (ticks every 1.5s) + Paralyze 10s, 10m
        10_702 => {
            let (dmg, formula) = sp_elem_damage(b, 0.6, Some((PROP_DAMAGE_BONUS_SPIRIT, "Spirit")));
            b.section("Effects (Enemies)");
            b.plain_formula(
                "Spirit damage",
                format_num(dmg),
                &format!("{formula}\n\nOver 10s (ticks every 1.5s)"),
            );
            b.sub_duration(10.0);
            b.plain("Paralyze (Physical resistance check)", "10s");
            b.aoe_or("Radius", 10.0);
            b.note("Affects creatures with blood");
        }
        // Blood Control (spell_singletarget 10703): Target (with blood) always takes (100 + Spellpower) Spirit over 20s
        // (ticks every 1.5s; oTarget passed as attacker so caster's Spirit Damage Bonus does not apply) + Mind control 20s (Mental resist)
        10_703 => {
            let dmg = 100.0 + sp;
            b.plain("Mind control (Mental resistance check)", "20s");
            b.plain_formula(
                "Spirit damage",
                format_num(dmg),
                "100 + Spellpower\n\nOver 20s (ticks every 1.5s)",
            );
            b.sub_duration(20.0);
            b.note("Affects creatures with blood");
        }

        // =====================================================================
        // SHAPESHIFTER (4)
        // =====================================================================
        // Spider Shape (spell_shapeshift 17008 + shapechange.gda row 17008 + Spider Properties 90082)
        17_008 => {
            let master = b.ctx.has_ability(ABILITY_MASTER_SHAPESHIFTER);
            b.section("Effects (Self)");
            emit_shapechange_stats(b, 17_008);
            if master {
                b.note("Corrupted Spider: Web, Poison Spit, Overwhelm");
            } else {
                b.note("Giant Spider: Web, Poison Spit");
            }
        }
        // Bear Shape (spell_shapeshift 17010 + shapechange.gda row 17010 + Bear Properties 90096)
        17_010 => {
            let master = b.ctx.has_ability(ABILITY_MASTER_SHAPESHIFTER);
            b.section("Effects (Self)");
            emit_shapechange_stats(b, 17_010);
            if master {
                b.note("Bereskarn: Rage, Slam, Overwhelm");
            } else {
                b.note("Black Bear: Rage, Slam");
            }
        }
        // Flying Swarm (spell_shapeshift 17007 + Swarm Properties 90097 + aoe 228):
        // Self: +40% Displacement, +100 Missile Deflection, -75% Fire Res, -17.5 Mana Regen, -1 Combat Mana Regen,
        //       damage drains Mana instead of Health, grants Divide the Swarm;
        //       w/ Master Shapeshifter (17009): aura sets DAMAGE_EFFECT_FLAG_LEECH_QUARTER (512 -> heals 25% of damage dealt)
        // Enemies (5m, every 1.5s): 5 + Spellpower / 6 Nature Damage (50% beyond 3.5m, 25% beyond 4.5m)
        17_007 => {
            let master = b.ctx.has_ability(ABILITY_MASTER_SHAPESHIFTER);
            let bonus = b.ctx.prop_total(PROP_DAMAGE_BONUS_NATURE);
            let mult = 1.0 + bonus / 100.0;
            let aura_tick = (5.0 + sp / 6.0) * mult;
            let aura_formula = if bonus.abs() >= 0.005 {
                format!(
                    "(5 + Spellpower / 6) x {} (Nature Damage Bonus +{}%)\n\nTicks every 1.5s\n50% beyond 3.5m, 25% beyond 4.5m",
                    format_num(mult),
                    format_num(bonus)
                )
            } else {
                "5 + Spellpower / 6\n\nTicks every 1.5s\n50% beyond 3.5m, 25% beyond 4.5m".to_owned()
            };
            b.section("Effects (Self)");
            emit_shapechange_stats(b, 17_007);
            b.good("Movement speed", "+100%");
            b.prop(PROP_MANA_REGEN, -16.5);
            b.prop(PROP_COMBAT_MANA_REGEN, -1.0);
            if master {
                b.good("Health", "25% of aura damage");
            }
            b.note("Damage drains Mana instead of Health");
            b.note("Grants Divide the Swarm");
            b.section("Effects (Enemies)");
            b.plain_formula(
                "Nature damage",
                format!("{} / 1.5s", format_num(aura_tick)),
                &aura_formula,
            );
            b.aoe_persistent(228, 4.0);
        }
        // Master Shapeshifter (17009): +2 Spellpower tiers (+10 effective Spellpower) to Spider & Bear stats,
        // upgrades forms (Bereskarn / Corrupted Spider + Overwhelm), Flying Swarm heals 25% of aura damage
        17_009 => {
            b.section("Effects (Self)");
            b.good("Form scaling tier", "+2 (+10 Spellpower)");
            b.skill_group(17_010); // Bear Shape
            b.sub_plain("Form", "Bereskarn");
            b.sub_plain("Grants", "Overwhelm");
            b.skill_group(17_007); // Flying Swarm
            b.sub_good("Health", "25% of aura damage");
            b.skill_group(17_008); // Spider Shape
            b.sub_plain("Form", "Corrupted Spider");
            b.sub_plain("Grants", "Overwhelm");
        }

        // =====================================================================
        // TEMPLAR (4)
        // =====================================================================
        // Righteous Strike (rules_core 23): Melee hits vs. mages drain 25% of damage as Mana and restore 25% as Stamina
        23 => {
            b.section("Effects (Self)");
            b.good("Stamina", "25% of damage");
            b.sub_note("(Melee hit vs. mages)");
            b.section("Effects (Target)");
            b.plain("Mana drain", "25% of damage");
            b.sub_note("(Melee hit vs. mages)");
        }
        // Cleanse Area (talent_aoe_instant 3017): Dispels magical effects in 10m
        3017 => {
            b.note("Dispels magical effects");
            b.aoe_or("Radius", 10.0);
        }
        // Mental Fortress (52): Passive GDA (+Mental Resistance)
        52 => {
            b.passive_gda();
        }
        // Holy Smite (talent_aoe_instant 25):
        // - Target: (100 + Max(0, Willpower - 10)) * 0.2 Spirit; vs. mages drains (100 + Max(0, Willpower - 10)) * 0.4 Mana + 50% as bonus Spirit; Stun 10s (Phys resist)
        // - Other Enemies (5m): (100 + Max(0, Willpower - 10)) * 0.2 Spirit + Knockdown (Phys resist)
        25 => {
            let wil_mod = (b.ctx.prop_total(WILLPOWER) - 10.0).max(0.0);
            let spirit_bonus = b.ctx.prop_total(PROP_DAMAGE_BONUS_SPIRIT);
            let spirit_mult = b.ctx.elem_damage_mult(PROP_DAMAGE_BONUS_SPIRIT);
            let dmg = (100.0 + wil_mod) * 0.2 * spirit_mult;
            let dmg_formula = if spirit_bonus.abs() >= 0.005 {
                format!(
                    "(100 + Max(0, Willpower - 10)) x 0.2 x {} (Spirit Damage Bonus +{}%)",
                    format_num(spirit_mult),
                    format_num(spirit_bonus)
                )
            } else {
                "(100 + Max(0, Willpower - 10)) x 0.2".to_owned()
            };
            let drain = (100.0 + wil_mod) * 0.4;
            let bonus_formula = if spirit_bonus.abs() >= 0.005 {
                format!(
                    "50% of drained Mana x {} (Spirit Damage Bonus +{}%)\nMax: (100 + Max(0, Willpower - 10)) x 0.2 x {}",
                    format_num(spirit_mult),
                    format_num(spirit_bonus),
                    format_num(spirit_mult)
                )
            } else {
                "50% of drained Mana\nMax: (100 + Max(0, Willpower - 10)) x 0.2".to_owned()
            };
            b.section("Effects (Target)");
            b.plain_formula("Spirit damage", format_num(dmg), &dmg_formula);
            b.plain_formula("Mana drain", format_num(drain), "(100 + Max(0, Willpower - 10)) x 0.4");
            b.sub_note("(vs. mages)");
            b.sub_plain_formula("Spirit damage", format_num(dmg), &bonus_formula);
            b.plain("Stun (Physical resistance check)", "10s");
            b.section("Effects (Other Enemies)");
            b.plain_formula("Spirit damage", format_num(dmg), &dmg_formula);
            b.note("Knockdown (Physical resistance check)");
            b.aoe_or("Radius", 5.0);
        }

        // =====================================================================
        // BERSERKER (4)
        // =====================================================================
        // Berserk (talent_modal 700): +8 Damage Bonus, +10 Mental Resistance, -17.5 Stamina Regen, -2 Combat Stamina Regen
        // + Resilience (48): +1.5 Health Regen, +1.5 Combat Health Regen
        // + Constraint (3006): +2 Combat Stamina Regen (removes combat penalty)
        700 => {
            let has_res = b.ctx.has_ability(48);
            let has_con = b.ctx.has_ability(3006);
            b.prop(PROP_DAMAGE_BONUS, b.ctx.probed_mod(PROP_DAMAGE_BONUS, 8.0));
            b.prop(PROP_MENTAL_RESISTANCE, b.ctx.probed_mod(PROP_MENTAL_RESISTANCE, 10.0));
            if let Some(regen) = b.ctx.probed_mod_or_unprobed(PROP_MANA_REGEN, -17.5) {
                b.prop(PROP_MANA_REGEN, regen);
            }
            if !has_con && let Some(combat_regen) = b.ctx.probed_mod_or_unprobed(PROP_COMBAT_MANA_REGEN, -2.0) {
                b.prop(PROP_COMBAT_MANA_REGEN, combat_regen);
            }
            if has_res {
                b.prop(PROP_HEALTH_REGEN, b.ctx.probed_mod(PROP_HEALTH_REGEN, 1.5));
                b.prop(
                    PROP_COMBAT_HEALTH_REGEN,
                    b.ctx.probed_mod(PROP_COMBAT_HEALTH_REGEN, 1.5),
                );
            }
        }
        // Resilience (48): Passive GDA (+5% Nature Resistance) + synergy on Berserk
        48 => {
            b.passive_gda();
            b.skill_group(700);
            b.sub_prop(PROP_HEALTH_REGEN, 1.5);
            b.sub_prop(PROP_COMBAT_HEALTH_REGEN, 1.5);
        }
        // Constraint (3006): Passive synergy on Berserk
        3006 => {
            b.skill_group(700);
            b.sub_prop(PROP_COMBAT_MANA_REGEN, 2.0);
        }
        // Final Blow (talent_singletarget 3009): Melee hit + Current Stamina * 0.5; drains all remaining Stamina
        3009 => {
            let cur_stam = b
                .ctx
                .creature
                .map_or(0.0, |id| b.ctx.world.property(id, MANA_STAMINA, CURRENT))
                .max(0.0);
            let bonus = cur_stam * 0.5;
            b.section("Effects (Self)");
            b.bad("Stamina", "Drained to 0");
            b.section("Effects (Target)");
            if let Some(dmg) = b.ctx.probed_damage(0) {
                b.plain_formula("Physical damage", format_num(dmg), "Weapon Hit + Current Stamina x 0.5");
            } else {
                b.plain_formula(
                    "Bonus damage",
                    format!("+{}", format_num(bonus)),
                    "Current Stamina x 0.5",
                );
            }
        }

        // =====================================================================
        // REAVER (4)
        // =====================================================================
        // Devour (talent_devour 3065): Consumes nearby corpses (5m) to heal +(100 + Spellpower) * 0.4 each
        3065 => {
            let heal = (100.0 + sp) * 0.4;
            b.good_formula(
                "Health per corpse",
                format!("+{}", format_num(heal)),
                "(100 + Spellpower) x 0.4",
            );
            b.aoe_or("Radius", 5.0);
        }
        // Frightening Appearance (talent_singletarget 3066): Fear 10s (Mental resist) + enhances Taunt (+100 Threat)
        3066 => {
            b.plain("Fear (Mental resistance check)", "10s");
            b.skill_group(3041); // Taunt
            b.sub_bad("Threat", "+100");
        }
        // Aura of Pain (talent_modal 3067, aoe 219, talent_aoe_duration): Self -5 Health Regen & 20 damage / 4.05s;
        // Enemies 20 Spirit Damage over 4s (refreshes every 4.05s) in 4m
        3067 => {
            let mult = b.ctx.elem_damage_mult(PROP_DAMAGE_BONUS_SPIRIT);
            let bonus = b.ctx.prop_total(PROP_DAMAGE_BONUS_SPIRIT);
            let dmg = 20.0 * mult;
            let formula = if bonus.abs() >= 0.005 {
                format!(
                    "20 x {} (Spirit Damage Bonus +{}%)\n\n4s DoT, refreshes every 4.05s",
                    format_num(mult),
                    format_num(bonus)
                )
            } else {
                "20\n\n4s DoT, refreshes every 4.05s".to_owned()
            };
            b.section("Effects (Self)");
            b.bad_formula(
                "Damage",
                "20 / 4.05s",
                "20 unresistable damage over 4s\n\nRefreshes every 4.05s",
            );
            b.prop(PROP_HEALTH_REGEN, -5.0);
            b.prop(PROP_COMBAT_HEALTH_REGEN, -5.0);
            b.section("Effects (Enemies)");
            b.plain_formula("Spirit damage", format!("{} / 4.05s", format_num(dmg)), &formula);
            b.aoe_persistent(219, 4.0);
        }
        // Blood Frenzy (talent_modal + rules_core 713): Self -5 Health Regen; Melee Damage Bonus +10 * (1 - HP / MaxHP)
        713 => {
            let max_hp = b.ctx.prop_total(HEALTH).max(1.0);
            let cur_hp = b
                .ctx
                .creature
                .map_or(max_hp, |id| b.ctx.world.property(id, HEALTH, CURRENT))
                .clamp(0.0, max_hp);
            let cur_bonus = 10.0 * (1.0 - cur_hp / max_hp);
            b.good_formula(
                "Melee damage bonus (current)",
                format!("+{}", format_num(cur_bonus)),
                "10 x (1 - Current Health / Max Health)\nMin: 0\nMax: 10",
            );
            b.prop(PROP_HEALTH_REGEN, -5.0);
            b.prop(PROP_COMBAT_HEALTH_REGEN, -5.0);
        }

        // =====================================================================
        // ASSASSIN (4)
        // =====================================================================
        // Mark of Death (talent_singletarget 3060): Target takes +20% damage from all attacks for 20s
        3060 => {
            b.section("Effects (Target)");
            b.good("Damage taken", "+20%");
            b.sub_duration(20.0);
        }
        // Exploit Weakness (rules_core 56): Backstab Bonus Damage +(Max(0, Cunning - 10) / 3) * Random(0.2..1.0)
        56 => {
            let cun_mod = (b.ctx.prop_total(CUNNING) - 10.0).max(0.0);
            let max_bonus = cun_mod / 3.0;
            let min_bonus = max_bonus * 0.2;
            b.good_formula(
                "Backstab damage",
                format!("+{}-{}", format_num(min_bonus), format_num(max_bonus)),
                "(Cunning - 10) / 3 x Random(0.2 to 1.0)",
            );
        }
        // Lacerate (rules_core 3059): Backstabs (10+ damage) inflict non-stacking Bleed (25% of hit over 4s)
        3059 => {
            b.section("Effects (Target)");
            b.plain("Bleed damage", "25% of hit");
            b.sub_note("(On backstab, 10+ damage)");
            b.sub_note("(Non-stacking)");
            b.duration(4.0);
        }
        // Feast of the Fallen (rules_core 3058): Restores +5 x Enemy Level x Rank Scale Stamina on kill
        3058 => {
            b.good("Stamina on kill", "+5 x Level x Rank");
        }

        // =====================================================================
        // BARD (4)
        // =====================================================================
        // Song of Valor (spell_modal 3045): Party Regen +(2 + (Cunning - 10) * 0.04), Combat Regen +(0.5 + (Cunning - 10) * 0.01)
        3045 => {
            let cun_mod = (b.ctx.prop_total(CUNNING) - 10.0).max(0.0);
            let combat_regen = 0.5 + cun_mod * 0.01;
            let regen = combat_regen * 4.0;
            b.section("Effects (Party)");
            b.prop_formula(PROP_MANA_REGEN, regen, "2 + (Cunning - 10) x 0.04");
            b.prop_formula(PROP_COMBAT_MANA_REGEN, combat_regen, "0.5 + (Cunning - 10) x 0.01");
            b.aoe_or("Radius", 10.0);
        }
        // Distraction (talent_singletarget 701): Stun 5s (Mental resist) + resets target Threat
        701 => {
            b.plain("Stun (Mental resistance check)", "5s");
            b.good("Threat", "Cleared");
        }
        // Song of Courage (spell_modal 705): Party Attack & Crit +(3 + (Cunning - 10) * 0.1), Damage Bonus +(2 + (Cunning - 10) * 0.05)
        705 => {
            let cun_mod = (b.ctx.prop_total(CUNNING) - 10.0).max(0.0);
            let atk_crit = 3.0 + cun_mod * 0.1;
            let dmg = 2.0 + cun_mod * 0.05;
            b.section("Effects (Party)");
            b.good_formula(
                &property_name(b.ctx.tables, ATTACK),
                format!("+{}", format_num(atk_crit)),
                "3 + (Cunning - 10) x 0.1",
            );
            b.good_formula(
                &property_name(b.ctx.tables, PROP_DAMAGE_BONUS),
                format!("+{}", format_num(dmg)),
                "2 + (Cunning - 10) x 0.05",
            );
            b.good_formula(
                &property_name(b.ctx.tables, MELEE_CRIT_CHANCE),
                format!("+{}%", format_num(atk_crit)),
                "3 + (Cunning - 10) x 0.1",
            );
            b.good_formula(
                &property_name(b.ctx.tables, RANGED_CRIT_CHANCE),
                format!("+{}%", format_num(atk_crit)),
                "3 + (Cunning - 10) x 0.1",
            );
            b.aoe_or("Radius", 10.0);
        }
        // Captivating Song (talent_modal 1000, aoe 217): Self Immobilized; Enemies Stun 3s (Mental resist, pulses every 4.05s) in 4m
        1000 => {
            b.section("Effects (Self)");
            b.note("Immobilized");
            b.section("Effects (Enemies)");
            b.plain("Stun (Mental resistance check)", "3s");
            b.aoe_persistent(217, 4.0);
        }

        // =====================================================================
        // RANGER (4)
        // =====================================================================
        // Summon Wolf (talent_pet 1004, summons.gda row 1)
        1004 => {
            let caster_lvl = b.ctx.prop_total(LEVEL).floor().max(1.0);
            if b.ctx.has_ability(92) {
                let pet_lvl = (caster_lvl * 0.9).floor().max(1.0);
                b.note("Summons a Blight Wolf companion");
                b.plain_formula("Companion level", format_num(pet_lvl), "Floor(Level x 0.9)");
                b.note("Grants Dread Howl and Shred");
                b.prop(PROP_COMBAT_HEALTH_REGEN, 2.5);
            } else {
                let pet_lvl = (caster_lvl * 0.75).floor().max(1.0);
                b.note("Summons a Wolf companion");
                b.plain_formula("Companion level", format_num(pet_lvl), "Floor(Level x 0.75)");
                b.note("Grants Dread Howl");
            }
        }
        // Summon Bear (talent_pet 91, summons.gda row 2)
        91 => {
            let caster_lvl = b.ctx.prop_total(LEVEL).floor().max(1.0);
            if b.ctx.has_ability(92) {
                let pet_lvl = (caster_lvl * 0.9).floor().max(1.0);
                b.note("Summons a Great Bear companion");
                b.plain_formula("Companion level", format_num(pet_lvl), "Floor(Level x 0.9)");
                b.note("Grants Slam and Rage");
                b.prop(PROP_COMBAT_HEALTH_REGEN, 2.5);
            } else {
                let pet_lvl = (caster_lvl * 0.75).floor().max(1.0);
                b.note("Summons a Black Bear companion");
                b.plain_formula("Companion level", format_num(pet_lvl), "Floor(Level x 0.75)");
                b.note("Grants Slam");
            }
        }
        // Summon Spider (talent_pet 93, summons.gda row 3)
        93 => {
            let caster_lvl = b.ctx.prop_total(LEVEL).floor().max(1.0);
            if b.ctx.has_ability(92) {
                let pet_lvl = (caster_lvl * 0.9).floor().max(1.0);
                b.note("Summons a Poisonous Spider companion");
                b.plain_formula("Companion level", format_num(pet_lvl), "Floor(Level x 0.9)");
                b.note("Grants Web and Poison Spit");
                b.prop(PROP_COMBAT_HEALTH_REGEN, 2.5);
            } else {
                let pet_lvl = (caster_lvl * 0.75).floor().max(1.0);
                b.note("Summons a Giant Spider companion");
                b.plain_formula("Companion level", format_num(pet_lvl), "Floor(Level x 0.75)");
                b.note("Grants Web");
            }
        }
        // Master Ranger (92): upgrades companions, 75% -> 90% level scaling, second ability, +2.5 Combat Health Regen
        92 => {
            b.good("Companion level", "90% of caster");
            b.sub_note("(Up from 75%)");
            b.prop(PROP_COMBAT_HEALTH_REGEN, 2.5);
            b.sub_note("(Applied to summoned companions)");
            b.skill_group(91); // Summon Bear
            b.sub_plain("Companion", "Great Bear");
            b.sub_plain("Grants", "Rage");
            b.skill_group(93); // Summon Spider
            b.sub_plain("Companion", "Poisonous Spider");
            b.sub_plain("Grants", "Poison Spit");
            b.skill_group(1004); // Summon Wolf
            b.sub_plain("Companion", "Blight Wolf");
            b.sub_plain("Grants", "Shred");
        }

        // =====================================================================
        // DUELIST (4)
        // =====================================================================
        // Dueling (talent_modal 709): +10 Attack (+10 Defense with Keen Defense 3049)
        709 => {
            b.prop(ATTACK, b.ctx.probed_mod(ATTACK, 10.0));
            if b.ctx.has_ability(3049) {
                b.prop(DEFENSE, b.ctx.probed_mod(DEFENSE, 10.0));
            }
        }
        // Upset Balance (talent_singletarget 3050): -20 Defense, -20% Move Speed, 10s (Physical resist)
        3050 => {
            b.prop_tag(DEFENSE, "Physical resistance check", -20.0);
            b.sub_duration(10.0);
            b.bad("Movement speed (Physical resistance check)", "-20%");
            b.sub_duration(10.0);
        }
        // Keen Defense (3049): Passive synergy on Dueling
        3049 => {
            b.skill_group(709);
            b.sub_prop(DEFENSE, 10.0);
        }
        // Pinpoint Strike (talent_singletarget 3051): All normal melee hits are automatic Critical Hits for 15s
        3051 => {
            b.good("Melee critical chance", "100%");
            b.sub_duration(15.0);
        }

        // =====================================================================
        // MABARI WAR HOUND / DOG (8)
        // =====================================================================
        // Overwhelm (90015): Pins humanoid target (no resistance check) and deals 4 rapid melee attacks
        90_015 => {
            b.section("Effects (Target)");
            b.plain("Attacks", "4");
            b.sub_note("(Humanoid targets)");
            b.sub_note("(Blocked by knockdown immunity)");
            if let Some(dmg) = b.ctx.probed_damage(0) {
                b.sub_plain("Physical damage (per hit)", format_num(dmg));
            }
        }
        // Charge (talent_singletarget 90016): Melee attack + Knockdown (Physical resist)
        90_016 => {
            b.weapon_hit(None, b.ctx.probed_damage(0));
            b.note("Knockdown (Physical resistance check)");
        }
        // Growl (talent_singletarget 90017): -15 Defense for 30s (Mental resist)
        90_017 => {
            b.prop_tag(DEFENSE, "Mental resistance check", -15.0);
            b.sub_duration(30.0);
        }
        // Shred (talent_singletarget 90047): Automatic Crit melee hit + Bleed (100% hit damage over 10s, no resist check)
        90_047 => {
            b.weapon_hit(Some("Crit"), b.ctx.probed_damage(0));
            b.plain_formula(
                "Bleed damage",
                "100% of hit",
                "100% of initial hit damage\n\nOver 10s (ticks every 1.5s)",
            );
            b.sub_duration(10.0);
        }
        // Dread Howl (talent_aoe_instant 90048): Automatic Stun 5s vs. normal enemies in 10m
        90_048 => {
            b.plain("Stun", "5s");
            b.sub_note("(Automatic)");
            b.sub_note("(Normal rank)");
            b.aoe_or("Radius", 10.0);
        }
        // Dog Combat Training (90049), Fortitude (90050), Nemesis (90051): GDA passives
        90_049..=90_051 => {
            b.passive_gda();
        }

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
            b.prop(ARMOR, 5.0);
            b.prop(PROP_PHYSICAL_RESISTANCE, 10.0);
            b.bad("Movement speed", "-40%");
            b.duration(120.0);
        }
        // Incense of Awareness (200041): +10 Defense, -10 Mental Resistance, 120s
        200_041 => {
            b.prop(DEFENSE, 10.0);
            b.prop(PROP_MENTAL_RESISTANCE, -10.0);
            b.duration(120.0);
        }
        // Swift Salve (200042): +20% Movement Speed, -0.2 Attack Speed (+25%), +0.9s Ranged Aim Speed (vanilla), 60s
        200_042 => {
            b.signed("Movement speed", b.ctx.probed_movement_pct(20.0), true, true);
            b.prop(PROP_ATTACK_SPEED, b.ctx.probed_mod(PROP_ATTACK_SPEED, -0.2));
            if let Some(aim) = b.ctx.probed_mod_or_unprobed(PROP_RANGED_AIM_SPEED, 0.9) {
                b.prop(PROP_RANGED_AIM_SPEED, aim);
            }
            b.emit_extra_probed_mods(Some(true), &[PROP_ATTACK_SPEED, PROP_RANGED_AIM_SPEED]);
            b.duration(b.ctx.probed_mod_dur(PROP_ATTACK_SPEED, 60.0));
        }
        // Mabari Crunch (200044) & Double-Baked Mabari Crunch (200045)
        200_044 => {
            b.good("Injuries", "-1");
            b.prop(PROP_HEALTH_REGEN, 8.0);
            b.prop(PROP_COMBAT_HEALTH_REGEN, 8.0);
            b.prop(PROP_MANA_REGEN, 8.0);
            b.prop(PROP_COMBAT_MANA_REGEN, 8.0);
            b.duration(10.0);
        }
        200_045 => {
            b.good("Injuries", "-3");
            b.prop(PROP_HEALTH_REGEN, 16.0);
            b.prop(PROP_COMBAT_HEALTH_REGEN, 16.0);
            b.prop(PROP_MANA_REGEN, 16.0);
            b.prop(PROP_COMBAT_MANA_REGEN, 16.0);
            b.duration(10.0);
        }
        // Injury Kits (200050, 200051, 200052): Injuries -1 / -3 / -All (green) + Health
        200_050 => {
            b.good("Injuries", "-1");
            b.good("Health", "+10");
        }
        200_051 => {
            b.good("Injuries", "-3");
            b.good("Health", "+20");
        }
        200_052 => {
            b.good("Injuries", "-All");
            b.good("Health", "+40");
        }
        // Elemental Resistance Salves/Balms/Elixirs (180s)
        200_060 => {
            b.prop(PROP_COLD_RESISTANCE, 30.0);
            b.sub_duration(180.0);
        }
        200_062 => {
            b.prop(PROP_COLD_RESISTANCE, 60.0);
            b.sub_duration(180.0);
        }
        200_070 => {
            b.prop(PROP_FIRE_RESISTANCE, 30.0);
            b.sub_duration(180.0);
        }
        200_072 => {
            b.prop(PROP_FIRE_RESISTANCE, 60.0);
            b.sub_duration(180.0);
        }
        200_080 => {
            b.prop(PROP_ELECTRICITY_RESISTANCE, 30.0);
            b.sub_duration(180.0);
        }
        200_082 => {
            b.prop(PROP_ELECTRICITY_RESISTANCE, 60.0);
            b.sub_duration(180.0);
        }
        200_090 => {
            b.prop(PROP_NATURE_RESISTANCE, 30.0);
            b.sub_duration(180.0);
        }
        200_092 => {
            b.prop(PROP_NATURE_RESISTANCE, 60.0);
            b.sub_duration(180.0);
        }
        200_100 => {
            b.prop(PROP_SPIRIT_RESISTANCE, 30.0);
            b.sub_duration(180.0);
        }
        200_102 => {
            b.prop(PROP_SPIRIT_RESISTANCE, 60.0);
            b.sub_duration(180.0);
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
            b.bad("Movement speed", "-40%");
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
        _ => return false,
    }
    true
}
