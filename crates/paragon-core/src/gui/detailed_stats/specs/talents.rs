//! Script-audited structured specifications for abilities:
//! - Two-Handed (12), Dual Weapon (12), Weapon & Shield (12), Archery (12)
//! - Warrior (8), Rogue core (8), Mage base (4), Champion (4)

use paragon_types::constants::property::{
    ARMOR, ARMOR_PENETRATION, ATTACK, DEFENSE, DEXTERITY, LEVEL, MELEE_CRIT_CHANCE, RANGED_CRIT_CHANCE, STRENGTH,
};

use super::{EffectSection, SpecBuilder, sp_elem_damage};
use crate::gui::detailed_stats::format::format_num;
use crate::gui::detailed_stats::probe::DamageHand;
use crate::gui::detailed_stats::props::{
    EPSILON, PROP_ATTACK_SPEED, PROP_COMBAT_STAMINA_REGEN, PROP_CRIT_DAMAGE, PROP_DAMAGE_BONUS,
    PROP_DAMAGE_BONUS_SPIRIT, PROP_DISPLACEMENT, PROP_MISSILE_DEFLECTION, PROP_RANGED_AIM_SPEED, PROP_SPELL_RESISTANCE,
    PROP_STAMINA_REGEN,
};

/// Populates `b` if `b.ctx.ability` has a audited spec; returns `true` when handled.
pub(super) fn build(b: &mut SpecBuilder<'_>) -> bool {
    match b.ctx.ability {
        // =====================================================================
        // TWO-HANDED (12)
        // =====================================================================
        // Mighty Blow (talent_singletarget 3028): +10 Attack, guaranteed crit, Heavy impact (Automatic, Normal rank)
        3028 => {
            if b.weapon_hit(Some("Crit"), b.ctx.probed_damage(0)) {
                b.hit_prop(ATTACK, 10.0);
            }
            b.note("Heavy impact");
            b.sub_note("(Automatic)");
            b.sub_note("(Normal rank)");
            if let Some((pct, dur)) = b.ctx.probed_movement() {
                b.signed("Movement speed", pct, true, true);
                if let Some(secs) = dur {
                    b.sub_duration(secs);
                }
            }
        }
        // Powerful Swings (talent_modal 718): -10/-5 Attack, -10/-5 Defense, +5 Damage Bonus
        718 => {
            let penalty = if b.ctx.has_ability(27) { -5.0 } else { -10.0 };
            b.probed_prop(ATTACK, penalty);
            b.probed_prop(DEFENSE, penalty);
            b.probed_prop(PROP_DAMAGE_BONUS, 5.0);
        }
        // Indomitable (talent_modal 28 + rules_core): +1 Damage Bonus, Knockdown, Stun & Slip Immune
        28 => {
            b.probed_prop(PROP_DAMAGE_BONUS, 1.0);
            b.good("Knockdown", "Immune");
            b.good("Stun", "Immune");
            b.good("Slip", "Immune");
        }
        // Two-Handed Strength (rules_core 27 + talent_modal 718): +25% Armor Penetration w/ 2H; Powerful Swings +5 Atk/Def
        27 => {
            b.good("Armor penetration", "+25%");
            b.sub_note("(Two-handed)");
            b.skill_group(718);
            b.sub_prop(ATTACK, 5.0);
            b.sub_prop(DEFENSE, 5.0);
        }
        // Pommel Strike (talent_singletarget 3024): Knockdown (phys resist)
        3024 => {
            b.note("Knockdown (Physical resistance check)");
        }
        // Sunder Arms (talent_singletarget 3025): 2 hits, Hit 2 applies -10 Attack for 10s (phys resist)
        3025 => {
            b.weapon_hit(None, b.ctx.probed_damage(0));
            b.weapon_hit(None, b.ctx.probed_damage(1).or_else(|| b.ctx.probed_damage(0)));
            b.probed_prop_tag(ATTACK, "Physical resistance check", -10.0);
            b.sub_duration(b.ctx.probed_mod_dur(ATTACK, 10.0));
        }
        // Shattering Blows (rules_core 3001): +0.5 * Strength bonus damage vs Constructs with Two-Handed weapon
        3001 => {
            b.section(EffectSection::Target);
            let str_bonus = (b.ctx.prop_total(STRENGTH) - 10.0).max(0.0) * 0.5;
            if str_bonus >= 0.5 {
                b.good_formula(
                    "Bonus damage",
                    format!("+{}", format_num(str_bonus)),
                    "(Strength - 10) x 0.5",
                );
            } else {
                b.good_formula("Bonus damage", "+50% Strength", "(Strength - 10) x 0.5");
            }
            b.sub_note("(Two-handed)");
            b.sub_note("(vs. constructs)");
        }
        // Stunning Blows (rules_core 3000): 50% chance on Two-Handed crit to Stun for 1.5–4s
        3000 => {
            b.section(EffectSection::Target);
            b.plain("Stun chance", "50%");
            b.sub_note("(On critical hit)");
            b.sub_note("(Two-handed)");
            b.plain("Duration", "1.5-4s");
        }
        // Critical Strike (talent_singletarget 3): +5 Attack, guaranteed crit, instant kill Non-boss <=20% Health
        3 => {
            if b.weapon_hit(Some("Crit"), b.ctx.probed_damage(0)) {
                b.hit_prop(ATTACK, 5.0);
            }
            b.note("Instant kill");
            b.sub_note("(Non-boss)");
            b.sub_note("(20% Health or less)");
        }
        // Sunder Armor (talent_singletarget 4): 2 hits, Hit 2 applies -20 Armor for 10s (phys resist)
        4 => {
            b.weapon_hit(None, b.ctx.probed_damage(0));
            b.weapon_hit(None, b.ctx.probed_damage(1).or_else(|| b.ctx.probed_damage(0)));
            b.probed_prop_tag(ARMOR, "Physical resistance check", -20.0);
            b.sub_duration(b.ctx.probed_mod_dur(ARMOR, 10.0));
        }
        // Destroyer (rules_core 3032): -5 Armor for 3s on Two-Handed critical hit (non-stacking)
        3032 => {
            b.section(EffectSection::Target);
            b.prop(ARMOR, -5.0);
            b.sub_note("(On critical hit)");
            b.sub_note("(Two-handed)");
            b.duration(3.0);
        }
        // Two-Handed Sweep (talent_aoe_instant 3031): AoE maximized weapon hit + Knockdown (phys resist)
        3031 => {
            if b.weapon_hit(None, b.ctx.probed_damage(0)) {
                b.sub_note("(Maximized damage)");
            }
            b.note("Knockdown (Physical resistance check)");
            b.aoe();
        }

        // =====================================================================
        // DUAL WEAPON (12)
        // =====================================================================
        // Dual-Weapon Training (rules_core 6)
        6 => {
            b.good("Offhand attribute damage", "+25%");
        }
        // Dual-Weapon Finesse (passive_abilities 5200)
        8 => {
            b.passive_gda();
            if b.rows.is_empty() {
                return false;
            }
        }
        // Dual-Weapon Expert (passive_abilities 5201 + rules_core 0x1e766 / df_event_damaged 0x4230):
        // Vanilla dispatches EVENT_TYPE_ITEM_ONHIT(10002) with int2=1 (always procs) and no item object, so
        // HandleItemOnHit uses nPower=1 and fBaseDuration=0 -> 7 total Physical damage over 5s.
        // Dain's Fixes `dfopts` 29 applies 7 + Level over Max(5, 2 + Level / 5) (or fixed 5s when mode == 2).
        5 => {
            b.section(EffectSection::Self_);
            b.passive_gda();
            b.section(EffectSection::Target);
            let dwe_mode = super::super::dains_fixes::dual_weapon_expert_fix_mode(b.ctx.tables);
            if dwe_mode != 0 {
                let level = b.ctx.prop_total(LEVEL).max(1.0);
                let bleed_dmg = 7.0 + level;
                b.plain_formula(
                    "Bleed damage",
                    format_num(bleed_dmg),
                    "7 + Level\n\nTotal physical damage over duration, non-stacking (ticks every 1.5s)",
                );
                b.sub_note("(Dual weapons)");
                b.sub_note("(On hit)");
                b.sub_note("(Non-stacking)");
                if dwe_mode == 2 {
                    b.duration(5.0);
                } else {
                    let bleed_dur = (2.0 + level / 5.0).max(5.0);
                    b.plain_formula(
                        "Duration",
                        format!("{}s", format_num(bleed_dur)),
                        "Max(5, 2 + Level / 5)",
                    );
                }
            } else {
                b.plain_formula("Bleed damage", "7", "Total physical damage over 5s (ticks every 1.5s)");
                b.sub_note("(Dual weapons)");
                b.sub_note("(On hit)");
                b.sub_note("(Non-stacking)");
                b.duration(5.0);
            }
        }
        // Dual-Weapon Mastery (passive_abilities 5202 + equipment/slots.rs 3036)
        3036 => {
            b.passive_gda();
            b.note("Full-size offhand weapons");
        }
        // Dual Striking (talent_modal 11 + rules_core / df_event_cmdpending opt 66)
        11 => {
            b.note("Strikes with both weapons");
            b.sub_bad("Critical hit", "Blocked");
            b.sub_bad("Backstab", "Blocked");
            if super::super::dains_fixes::dual_striking_reduces_anim_speed(b.ctx.tables) {
                // `df_event_cmdpending.ncs`: multiplies swing duration by 1.25x (-20% speed) w/ Dual-Weapon Mastery
                // (3036), else 1.5x (-33.3% speed).
                let duration_delta = if b.ctx.has_ability(3036) { 0.25 } else { 0.5 };
                b.prop(PROP_ATTACK_SPEED, duration_delta);
                b.emit_extra_probed_mods(&[PROP_ATTACK_SPEED]);
            } else {
                b.emit_extra_probed_mods(&[]);
            }
        }
        // Riposte (talent_singletarget 9): Hit 1 offhand + Stun 4s (phys resist), Hit 2 main hand (Crit if stunned)
        9 => {
            b.weapon_hit(Some("offhand"), b.ctx.probed_damage(0));
            let stun_dur = b.ctx.probed_status_dur("Stun", 4.0);
            b.plain("Stun (Physical resistance check)", format!("{}s", format_num(stun_dur)));
            if let Some(hit2_crit) = b.ctx.probed_damage(1) {
                // In the sandbox Hit 1 stunned the target, so Hit 2 fired as a guaranteed critical hit.
                let crit_mult = 1.5 + b.ctx.prop_total(PROP_CRIT_DAMAGE) / 100.0;
                let hit2_normal = hit2_crit / crit_mult;
                b.weapon_hit(Some("main hand"), Some(hit2_normal));
                b.sub_plain("If stunned (critical hit)", format_num(hit2_crit));
            }
        }
        // Cripple (talent_singletarget 10): +5 Attack, guaranteed crit, -10 Atk/-10 Def/-40% Move Speed 10s (phys resist)
        10 => {
            let dur = b.ctx.probed_mod_dur(ATTACK, 10.0);
            if b.weapon_hit(Some("Crit"), b.ctx.probed_damage(0)) {
                b.hit_prop(ATTACK, 5.0);
            }
            b.probed_prop_tag(ATTACK, "Physical resistance check", -10.0);
            b.sub_duration(dur);
            b.probed_prop_tag(DEFENSE, "Physical resistance check", -10.0);
            b.sub_duration(b.ctx.probed_mod_dur(DEFENSE, dur));
            b.movement_speed_tag("Physical resistance check", -40.0);
            b.sub_duration(dur);
        }
        // Punisher (talent_singletarget 7): 4 strikes (Main, Off, Main Crit, Off Crit), -10 Atk/-10 Def 20s, Knockdown
        7 => {
            let dur = b.ctx.probed_mod_dur(ATTACK, 20.0);
            b.weapon_hit(Some("main hand"), b.ctx.probed_damage(0));
            b.weapon_hit(Some("offhand"), b.ctx.probed_damage(1));
            b.weapon_hit(Some("main hand, Crit"), b.ctx.probed_damage(2));
            b.weapon_hit(Some("offhand, Crit"), b.ctx.probed_damage(3));
            b.probed_prop_tag(ATTACK, "Physical resistance check", -10.0);
            b.sub_duration(dur);
            b.probed_prop_tag(DEFENSE, "Physical resistance check", -10.0);
            b.sub_duration(b.ctx.probed_mod_dur(DEFENSE, dur));
            b.note("Knockdown (Physical resistance check)");
        }
        // Dual-Weapon Sweep (talent_aoe_instant 3044): 1.5x automatic main hand (180° front arc) + 1.5x automatic offhand (100° front arc)
        3044 => {
            if b.weapon_hit(Some("main hand"), b.ctx.probed_damage(0)) {
                b.sub_note("(Automatic)");
                b.sub_note("(180° front arc)");
            }
            if b.weapon_hit(Some("offhand"), b.ctx.probed_damage(1)) {
                b.sub_note("(Automatic)");
                b.sub_note("(100° front arc)");
            }
            b.aoe();
        }
        // Flurry (talent_singletarget 3035): rapid alternating main/offhand strikes
        3035 => {
            if let Some(p) = b.ctx.probed
                && !p.damages.is_empty()
            {
                for dmg in &p.damages {
                    let tag = match dmg.hand {
                        DamageHand::Main => Some("main hand"),
                        DamageHand::Off => Some("offhand"),
                        DamageHand::Any => None,
                    };
                    b.weapon_hit(tag, Some(dmg.amount));
                }
            } else {
                return false;
            }
        }
        // Momentum (talent_modal 717): Attack Speed -0.3 (+42.9%), Combat Stamina Regen -2
        717 => {
            b.probed_prop(PROP_ATTACK_SPEED, -0.3);
            b.probed_prop(PROP_COMBAT_STAMINA_REGEN, -2.0);
        }
        // Whirlwind (talent_aoe_instant 3043): AoE main hand + offhand strike
        3043 => {
            b.weapon_hit(Some("main hand"), b.ctx.probed_damage(0));
            b.weapon_hit(Some("offhand"), b.ctx.probed_damage(1));
            b.aoe();
        }

        // =====================================================================
        // WEAPON AND SHIELD (12)
        // =====================================================================
        // Shield Bash (talent_singletarget 617): +10 Attack, shield strike (+Str w/ Shield Mastery), Knockdown
        617 => {
            if b.weapon_hit(Some("shield"), b.ctx.probed_damage(0)) {
                b.hit_prop(ATTACK, 10.0);
            }
            b.note("Knockdown (Physical resistance check)");
        }
        // Shield Pummel (talent_singletarget 1): +10 Attack on all 3 strikes (Hit 1 main hand; Hits 2-3 automatic shield
        // strikes with +2 Armor Pen and +10 Attack for crit rolls), Stun 4s on Hit 3 (phys resist)
        1 => {
            if b.weapon_hit(Some("main hand"), b.ctx.probed_damage(0)) {
                b.hit_prop(ATTACK, 10.0);
            }
            for i in 1..=2 {
                if b.weapon_hit(Some("shield"), b.ctx.probed_damage(i)) {
                    b.sub_note("(Automatic)");
                    b.hit_prop(ATTACK, 10.0);
                    b.hit_prop(ARMOR_PENETRATION, 2.0);
                }
            }
            let stun_dur = b.ctx.probed_status_dur("Stun", 4.0);
            b.plain("Stun (Physical resistance check)", format!("{}s", format_num(stun_dur)));
        }
        // Overpower (talent_singletarget 3073): 3 shield critical hits (maximized w/ Shield Mastery) + Knockdown & Daze 10s (phys resist)
        3073 => {
            let maximized = b.ctx.has_ability(2);
            for i in 0..3 {
                if b.weapon_hit(Some("shield, Crit"), b.ctx.probed_damage(i)) && maximized {
                    b.sub_note("(Maximized damage)");
                }
            }
            b.note("Knockdown (Physical resistance check)");
            b.plain(
                "Disorient (Physical resistance check)",
                format!("{}s", format_num(b.ctx.probed_status_dur("Disorient", 10.0))),
            );
        }
        // Assault (talent_singletarget 38): 4 main-hand strikes at 60% damage (+8 Attack, +3 Armor Pen each; maximized w/ Shield Mastery)
        38 => {
            let maximized = b.ctx.has_ability(2);
            for i in 0..4 {
                if b.weapon_hit(Some("main hand"), b.ctx.probed_damage(i)) {
                    b.hit_prop(ATTACK, 8.0);
                    b.hit_prop(ARMOR_PENETRATION, 3.0);
                    if maximized {
                        b.sub_note("(Maximized damage)");
                    }
                }
            }
        }
        // Shield Defense (talent_modal 704): -5/0 Attack, +5/+10/+15 Defense, +5 Missile Deflection
        704 => {
            let atk = if b.ctx.has_ability(37) { 0.0 } else { -5.0 };
            let def =
                5.0 + if b.ctx.has_ability(36) { 5.0 } else { 0.0 } + if b.ctx.has_ability(2) { 5.0 } else { 0.0 };
            b.probed_prop(ATTACK, atk);
            b.probed_prop(DEFENSE, def);
            b.probed_prop(PROP_MISSILE_DEFLECTION, 5.0);
        }
        // Shield Balance (passive synergy on Shield Defense)
        37 => {
            b.skill_group(704);
            b.sub_prop(ATTACK, 5.0);
        }
        // Shield Wall (talent_modal 12): +5 Armor, +5 Missile Deflection (+10 Defense w/ Shield Mastery; Knockdown Immune w/ Shield Expertise)
        12 => {
            b.probed_prop(ARMOR, 5.0);
            b.probed_prop(PROP_MISSILE_DEFLECTION, 5.0);
            if b.ctx.has_ability(2) {
                b.probed_prop(DEFENSE, 10.0);
            }
            if b.ctx.has_ability(36) {
                b.good("Knockdown", "Immune");
            }
            b.emit_extra_probed_mods(&[ARMOR, PROP_MISSILE_DEFLECTION, DEFENSE]);
        }
        // Shield Expertise (passive synergy on Shield Defense + Shield Wall Knockdown Immunity)
        36 => {
            b.skill_group(704);
            b.sub_prop(DEFENSE, 5.0);
            b.skill_group(12);
            b.sub_good("Knockdown", "Immune");
        }
        // Shield Cover (talent_modal 13): +10/+20 Missile Deflection
        13 => {
            let defl = if b.ctx.has_ability(2) { 20.0 } else { 10.0 };
            b.probed_prop(PROP_MISSILE_DEFLECTION, defl);
        }
        // Shield Block (rules_core 3074): blocks flanking across shield-side 180° arc (with shield)
        3074 => {
            b.note("Blocks flanking on shield side");
            b.sub_note("(180° arc)");
            b.sub_note("(With shield)");
        }
        // Shield Tactics (rules_core 3030): full flanking immunity while wielding a shield
        3030 => {
            b.good("Flanking", "Immune");
            b.sub_note("(With shield)");
        }
        // Shield Mastery (passive 2: enhances Assault/Overpower, Shield Bash/Pummel, Shield Cover, Shield Defense, Shield Wall)
        2 => {
            let assault_overpower = format!("{} / {}", b.ctx.ability_name(38), b.ctx.ability_name(3073));
            b.note(&assault_overpower);
            b.sub_note("(Maximized damage)");
            let bash_pummel = format!("{} / {}", b.ctx.ability_name(617), b.ctx.ability_name(1));
            b.note(&bash_pummel);
            let str_bonus = (b.ctx.prop_total(STRENGTH) - 10.0).max(0.0) * 0.375;
            if str_bonus >= 0.05 {
                b.sub_good_formula(
                    "Shield damage",
                    format!("+{}", format_num(str_bonus)),
                    "(Strength - 10) x 0.25 to 0.50 (avg 0.375)",
                );
            } else {
                b.sub_good_formula(
                    "Shield damage",
                    "+37.5% Strength",
                    "(Strength - 10) x 0.25 to 0.50 (avg 0.375)",
                );
            }
            b.skill_group(13);
            b.sub_prop(PROP_MISSILE_DEFLECTION, 10.0);
            b.skill_group(704);
            b.sub_prop(DEFENSE, 5.0);
            b.skill_group(12);
            b.sub_prop(DEFENSE, 10.0);
        }

        // =====================================================================
        // ARCHERY (12)
        // =====================================================================
        // Melee Archer (rules_core 34): prevents ranged attack interruption on hits > 1/3 Max Health
        34 => {
            b.good_formula(
                "Ranged attack interrupt",
                "Immune",
                "Normally interrupted on hit over 33.3% Max Health",
            );
        }
        // Aim (talent_modal 500)
        500 => {
            let ma = b.ctx.has_ability(35);
            let crit = b
                .ctx
                .probed_mod(RANGED_CRIT_CHANCE, b.ctx.prop_total(RANGED_CRIT_CHANCE));
            if crit.abs() >= EPSILON {
                b.prop_formula(
                    RANGED_CRIT_CHANCE,
                    crit,
                    "Doubles current Ranged Critical Chance (+100%)",
                );
            } else {
                b.good_formula(
                    "Ranged critical chance",
                    "x2",
                    "Adds +100% of current Ranged Critical Chance (+0% currently)",
                );
            }
            b.probed_prop(ATTACK, if ma { 15.0 } else { 10.0 });
            b.probed_prop(ARMOR_PENETRATION, if ma { 5.0 } else { 3.0 });
            b.probed_prop(PROP_DAMAGE_BONUS, if ma { 3.0 } else { 2.0 });
            b.probed_prop(PROP_RANGED_AIM_SPEED, 1.5);
        }
        // Defensive Fire (talent_modal 33)
        33 => {
            let def = if b.ctx.has_ability(35) { 30.0 } else { 15.0 };
            b.probed_prop(DEFENSE, def);
            b.probed_prop(PROP_RANGED_AIM_SPEED, 1.2);
        }
        // Master Archer (rules_core 35 + talent_modal + talent_singletarget + talent_arrow_slaying):
        // Removes heavy armor's bow aim duration penalty (2.0s -> 0.8s for player, -1.2s; massive armor stays 2.0s).
        35 => {
            b.good_formula(
                "Heavy armor aim time",
                "-1.2s",
                "2s to 0.8s (removes heavy armor penalty)",
            );
            // Alphabetical by affected talent name.
            b.skill_group(500); // Aim
            b.sub_prop(ATTACK, 5.0);
            b.sub_prop(ARMOR_PENETRATION, 2.0);
            b.sub_prop(PROP_DAMAGE_BONUS, 1.0);
            b.skill_group(802); // Arrow of Slaying
            b.sub_prop(ATTACK, 15.0);
            b.skill_group(805); // Crippling Shot
            b.sub_prop(ATTACK, 15.0);
            b.skill_group(804); // Critical Shot
            b.sub_prop(ARMOR_PENETRATION, 10.0);
            b.skill_group(33); // Defensive Fire
            b.sub_prop(DEFENSE, 15.0);
            b.skill_group(3071); // Rapid Shot
            b.sub_prop(PROP_RANGED_AIM_SPEED, -1.0);
            b.skill_group(3072); // Shattering Shot
            b.sub_prop(ARMOR, -10.0);
        }
        // Pinning Shot (talent_singletarget 803): bow hit + Immobilize 8.5s (auto vs normal; phys resist vs special; else -50% Move Speed 8.5s)
        803 => {
            b.weapon_hit(None, b.ctx.probed_damage(0));
            let dur = b.ctx.probed_status_dur("Root", 8.5);
            b.plain("Immobilize", format!("{}s", format_num(dur)));
            b.sub_note("(Automatic vs. normal)");
            b.sub_note("(Physical resistance check vs. lieutenant+)");
            b.movement_speed(-50.0);
            b.sub_note("(If resisted)");
            b.sub_duration(dur);
        }
        // Crippling Shot (talent_singletarget 805): +5/+20 Attack, bow hit, -10 Atk/-10 Def 20s
        805 => {
            let dur = b.ctx.probed_mod_dur(ATTACK, 20.0);
            if b.weapon_hit(None, b.ctx.probed_damage(0)) {
                b.hit_prop(ATTACK, if b.ctx.has_ability(35) { 20.0 } else { 5.0 });
            }
            b.probed_prop(ATTACK, -10.0);
            b.sub_duration(dur);
            b.probed_prop(DEFENSE, -10.0);
            b.sub_duration(b.ctx.probed_mod_dur(DEFENSE, dur));
        }
        // Critical Shot (talent_singletarget 804): +10 Attack, +10/+20 Armor Penetration, guaranteed crit
        804 => {
            if b.weapon_hit(Some("Crit"), b.ctx.probed_damage(0)) {
                b.hit_prop(ATTACK, 10.0);
                b.hit_prop(ARMOR_PENETRATION, if b.ctx.has_ability(35) { 20.0 } else { 10.0 });
            }
        }
        // Arrow of Slaying (talent_arrow_slaying 802):
        // - Self: -1 Stamina Regen and -1 Combat Stamina Regen for 10s.
        // - Target: +5/+20 Attack, 2x maximized critical hit, plus level-difference bonus (vanilla XOR 2 vs. modded
        //   squared scaling / lower-level non-boss instant kill, detected live by probing `talent_arrow_slaying.ncs`).
        802 => {
            b.section(EffectSection::Self_);
            let stam_regen = b.ctx.probed_mod(PROP_STAMINA_REGEN, -1.0);
            if stam_regen.abs() >= EPSILON {
                b.prop(PROP_STAMINA_REGEN, stam_regen);
                b.sub_duration(b.ctx.probed_mod_dur(PROP_STAMINA_REGEN, 10.0));
            }
            let combat_regen = b.ctx.probed_mod(PROP_COMBAT_STAMINA_REGEN, -1.0);
            if combat_regen.abs() >= EPSILON {
                b.prop(PROP_COMBAT_STAMINA_REGEN, combat_regen);
                b.sub_duration(b.ctx.probed_mod_dur(PROP_COMBAT_STAMINA_REGEN, 10.0));
            }
            b.section(EffectSection::Target);
            if let Some(dmg) = b.ctx.probed_damage(0) {
                b.plain_formula("Physical damage", format_num(dmg), "2x maximized critical hit");
                b.sub_note("(2x maximized critical hit)");
            } else {
                b.plain("Physical damage", "2x maximized critical hit");
            }
            b.hit_prop(ATTACK, if b.ctx.has_ability(35) { 20.0 } else { 5.0 });
            if !b.emit_target_scaling() {
                b.good_formula(
                    "Bonus damage",
                    "+50-100",
                    "(25 to 50) x ((Level - Target Level) XOR 2)\nSame level: 50 to 100 (x2)\n1 level lower: 75 to 150 (x3)\n2 levels lower: 0 (x0)\n3 levels lower: 25 to 50 (x1)\n4 levels lower: 150 to 300 (x6)\nBoss: 10% | Elite Boss: 0",
                );
                b.sub_note("(Same level)");
                b.sub_note("(Boss: 10%)");
                b.sub_note("(Elite Boss: 0)");
            }
        }
        // Rapid Shot (talent_modal 3071 + rules_core): faster aim speed, cannot crit
        3071 => {
            let ma = b.ctx.has_ability(35);
            let default_aim = {
                let dex = b.ctx.prop_total(DEXTERITY);
                let cap = if ma { -3.0 } else { -2.0 };
                (-((dex - 10.0).max(0.0) * 0.05) - if ma { 1.0 } else { 0.0 }).max(cap)
            };
            let aim = b.ctx.probed_mod(PROP_RANGED_AIM_SPEED, default_aim);
            if aim.abs() >= EPSILON {
                let formula = if ma {
                    "-(Dexterity - 10) x 0.05s - 1s\nMax: -3s"
                } else {
                    "-(Dexterity - 10) x 0.05s\nMax: -2s"
                };
                b.prop_formula(PROP_RANGED_AIM_SPEED, aim, formula);
            }
            b.bad("Critical hit", "Blocked");
        }
        // Shattering Shot (talent_singletarget 3072): +10 Attack, bow hit, -10/-20 Armor 20s, Knockdown (normal rank, auto)
        3072 => {
            if b.weapon_hit(None, b.ctx.probed_damage(0)) {
                b.hit_prop(ATTACK, 10.0);
            }
            let armor_pen = if b.ctx.has_ability(35) { -20.0 } else { -10.0 };
            b.probed_prop(ARMOR, armor_pen);
            b.sub_duration(b.ctx.probed_mod_dur(ARMOR, 20.0));
            b.note("Knockdown");
            b.sub_note("(Automatic)");
            b.sub_note("(Normal rank)");
        }
        // Suppressing Fire (rules_core 801): -7.5 Attack per hit for 10s (max 15s scaled), stacks per hit
        801 => {
            b.section(EffectSection::Target);
            b.note("On ranged hit");
            b.sub_prop(ATTACK, -7.5);
            b.sub_duration(10.0);
            b.sub_note("(Stacks per hit)");
        }
        // Scattershot (talent_scattershot 800): guaranteed hit + automatic Stun 2s, primary + up to 10 nearby in 15m
        800 => {
            b.section(EffectSection::Enemies);
            if b.weapon_hit(None, b.ctx.probed_damage(0)) {
                b.sub_note("(Automatic)");
            }
            b.plain("Stun", format!("{}s", format_num(b.ctx.probed_status_dur("Stun", 2.0))));
            b.sub_note("(Automatic)");
            b.plain("Max targets", "11");
            b.sub_note("(Primary + up to 10 in line of sight)");
            b.aoe_or("Radius", 15.0);
        }

        // =====================================================================
        // WARRIOR (8)
        // =====================================================================
        // Powerful (passive_abilities 100)
        14 => {
            b.passive_gda();
            if b.rows.is_empty() {
                return false;
            }
        }
        // Threaten (rules_core 808): Threat x2 on damage dealt (higher threat colored red)
        808 => {
            b.self_threat_text("x2", false);
        }
        // Bravery (passive_abilities 101 + rules_core 17): +3.5% Critical chance per melee enemy beyond 2
        17 => {
            b.passive_gda();
            b.note("Per melee enemy beyond 2");
            b.sub_good("Critical chance", "+3.5%");
        }
        // Death Blow (rules_core 3021): restores 20% of slain enemy's max Health as Stamina
        3021 => {
            b.note("On kill");
            b.sub_good("Stamina", "+20% target Health");
        }
        // Precise Striking (talent_modal 19): +10 Attack, -9.1% Attack Speed, +(2.5 + 0.5*Level)% Melee Crit
        19 => {
            b.probed_prop(ATTACK, 10.0);
            b.probed_prop(PROP_ATTACK_SPEED, 0.1);
            let default_crit = 2.5 + 0.5 * b.ctx.prop_total(LEVEL).max(1.0);
            b.prop_formula(
                MELEE_CRIT_CHANCE,
                b.ctx.probed_mod(MELEE_CRIT_CHANCE, default_crit),
                "2.5 + 0.5 x Level",
            );
        }
        // Taunt (talent_aoe_instant 3041): Threat +300 (+400 w/ Frightening Appearance) in 10m radius
        3041 => {
            b.section(EffectSection::Self_);
            let threat = b.ctx.probed_threat(if b.ctx.has_ability(3066) { 400.0 } else { 300.0 });
            b.self_threat(threat);
            b.aoe();
        }
        // Disengage (talent_aoe_instant 3016): Threat -100 in 10m radius
        3016 => {
            b.section(EffectSection::Self_);
            let threat = b.ctx.probed_threat(-100.0);
            b.self_threat(threat);
            b.aoe();
        }
        // Perfect Striking (talent_singletarget 20): +100 Attack for 15s
        20 => {
            b.probed_prop(ATTACK, 100.0);
            b.sub_duration(b.ctx.probed_mod_dur(ATTACK, 15.0));
        }

        // =====================================================================
        // ROGUE CORE (8)
        // =====================================================================
        // Dirty Fighting (talent_singletarget 603): Stun 4s (unresistible)
        603 => {
            b.plain("Stun", format!("{}s", format_num(b.ctx.probed_status_dur("Stun", 4.0))));
            b.sub_note("(Automatic)");
        }
        // Combat Movement (passive_abilities 29 + rules_core 21): raises max flanking attack bonus from +15 to +20
        21 => {
            b.passive_gda();
            b.good_formula("Max flanking attack", "+5", "+15 to +20 (+2.5 for non-Rogues)");
        }
        // Coup de Grace (passive_abilities 103 + rules_core 3002)
        3002 => {
            b.passive_gda();
            b.note("Auto-backstab stunned or paralyzed targets");
        }
        // Feign Death (talent_modal 3023)
        3023 => {
            b.self_threat_cleared();
            b.note("Untargetable");
        }
        // Below the Belt (talent_singletarget 3026): +5 Attack, hit, -50% Move Speed & -5 Defense 10s (phys resist)
        3026 => {
            let dur = b.ctx.probed_mod_dur(DEFENSE, 10.0);
            if b.weapon_hit(None, b.ctx.probed_damage(0)) {
                b.hit_prop(ATTACK, 5.0);
            }
            b.movement_speed_tag("Physical resistance check", -50.0);
            b.sub_duration(dur);
            b.probed_prop_tag(DEFENSE, "Physical resistance check", -5.0);
            b.sub_duration(dur);
        }
        // Deadly Strike (talent_singletarget 708): +10 Attack, +10 Armor Penetration, maximized weapon hit
        708 => {
            if b.weapon_hit(None, b.ctx.probed_damage(0)) {
                b.sub_note("(Maximized damage)");
                b.hit_prop(ATTACK, 10.0);
                b.hit_prop(ARMOR_PENETRATION, 10.0);
            }
        }
        // Lethality (passive_abilities 104 + rules_core 777): uses Cunning for Strength-scaling weapons (melee & bows)
        777 => {
            b.passive_gda();
            b.note("Uses Cunning instead of Strength for weapon damage");
            b.sub_note("(If higher)");
        }
        // Evasion (passive_abilities 107 + rules_core 3069): +20% Displacement (GDA) + 20% Stun/Knockdown/Slip dodge
        3069 => {
            b.passive_gda();
            if !super::super::dains_fixes::evasion_no_interrupt(b.ctx.tables) {
                b.good("Stun / knockdown / slip dodge", "20%");
            }
        }

        // =====================================================================
        // MAGE BASE (4)
        // =====================================================================
        // Arcane Bolt (spell_singletarget 200254): Spirit Damage = (100 + Spellpower) * 0.3
        200_254 => {
            let (dmg, formula) = sp_elem_damage(b, 0.3, Some((PROP_DAMAGE_BONUS_SPIRIT, "Spirit")));
            b.plain_formula("Spirit damage", format_num(dmg), &formula);
        }
        // Arcane Shield (spell_modal 200255): Defense +(100 + Spellpower) * 0.1; +15% Displacement & Spell Resistance w/ Fade Shield (400100)
        200_255 => {
            let default_def = (100.0 + b.ctx.spellpower()) * 0.1;
            let def = b.ctx.probed_mod(DEFENSE, default_def);
            b.prop_formula(DEFENSE, def, "(100 + Spellpower) x 0.1");
            if b.ctx.has_ability(400_100) {
                b.prop(PROP_DISPLACEMENT, 15.0);
                b.prop(PROP_SPELL_RESISTANCE, 15.0);
            }
        }
        // Staff Focus (passive_abilities 5104 + rules_core 200256): +33.3% staff damage bonus
        200_256 => {
            b.passive_gda();
            b.good("Staff basic attack bonus", "+33.3%");
        }
        // Arcane Mastery (passive_abilities 5105)
        200_257 => {
            b.passive_gda();
            if b.rows.is_empty() {
                return false;
            }
        }

        // =====================================================================
        // CHAMPION (4)
        // =====================================================================
        // War Cry (talent_aoe_instant 3037): -10 Attack 20s in 10m radius; Knockdown (phys resist) w/ Superiority
        3037 => {
            b.probed_prop(ATTACK, -10.0);
            b.duration(b.ctx.probed_mod_dur(ATTACK, 20.0));
            if b.ctx.has_ability(3039) {
                b.note("Knockdown (Physical resistance check)");
            }
            b.aoe();
        }
        // Rally (talent_modal 3038): Self -2 Combat Stamina Regen; Party +10 Defense (+10 Attack w/ Motivate)
        3038 => {
            b.section(EffectSection::Self_);
            b.probed_prop(PROP_COMBAT_STAMINA_REGEN, -2.0);
            b.section(EffectSection::Party);
            b.probed_prop(DEFENSE, 10.0);
            if b.ctx.has_ability(42) {
                b.probed_prop(ATTACK, 10.0);
            }
            b.aoe();
        }
        // Motivate (passive 42: enhances Rally)
        42 => {
            b.skill_group(3038);
            b.sub_prop(ATTACK, 10.0);
        }
        // Superiority (passive 3039: adds Knockdown to War Cry)
        3039 => {
            b.skill_group(3037);
            b.sub_note("Knockdown (Physical resistance check)");
        }

        _ => return false,
    }
    true
}
