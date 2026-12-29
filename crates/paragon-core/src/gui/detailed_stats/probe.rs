//! Sandboxed `.ncs` script prober for active and modal abilities, with `HasAbility` predicate flip-and-diff and a
//! lazily-built reverse synergy index (e.g. surfacing `+5 Defense (Active: Shield Defense)` on Shield Expertise's own
//! tooltip directly from the currently loaded scripts).

use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use paragon_types::constants::class::{ROGUE as CLASS_ROGUE, WARRIOR as CLASS_WARRIOR, WIZARD as CLASS_WIZARD};
use paragon_types::constants::effect::{
    DAZE as TYPE_DAZE, KNOCKDOWN as TYPE_KNOCKDOWN, MOVEMENT_RATE as TYPE_MOVEMENT_RATE,
    MOVEMENT_RATE_DEBUFF as TYPE_MOVEMENT_RATE_DEBUFF, PARALYZE as TYPE_PARALYZE, ROOT as TYPE_ROOT,
    SLEEP as TYPE_SLEEP, STUN as TYPE_STUN,
};
use paragon_types::constants::property::{
    CONSTITUTION, CUNNING, CURRENT_CLASS as PROP_CLASS, DEXTERITY, HEALTH, LEVEL, MAGIC, MANA_STAMINA, STRENGTH,
    WILLPOWER,
};

use crate::game::Game;
use crate::game::abilities::held::AbilityType;
use crate::game::combat::ability::{ABILITY_CORE, TARGET_FRIENDLY, TARGET_GROUND, TARGET_HOSTILE, TARGET_SELF};
use crate::game::combat::combat_data::CombatState;
use crate::game::effects::{
    DURATION_TEMPORARY, EffectData, TYPE_AOE, TYPE_DAMAGE, TYPE_DECREASE_PROPERTY, TYPE_IMPACT, TYPE_MODIFY_PROPERTY,
};
use crate::game::items::{ItemData, ItemTemplate, SLOT_MAIN, SLOT_OFFHAND};
use crate::game::party;
use crate::math::Vec3;
use crate::modding::{ScriptCallDecision, ScriptCommandInterceptor};
use crate::scripting::commands::names::{
    APPLY_EFFECT_MODIFY_PROPERTY, CLEAR_THREAT_TABLE, EFFECT_IMPACT, ENGINE_APPLY_EFFECT_AT_LOCATION,
    ENGINE_APPLY_EFFECT_ON_OBJECT, ENGINE_APPLY_EFFECT_ON_PARTY, GET_CREATURE_PROPERTY, GET_THREAT_VALUE_BY_OBJECT_ID,
    HAS_ABILITY, IS_MODAL_ABILITY_ACTIVE, RANDOM, RANDOM_FLOAT, REMOVE_EFFECT, SIGNAL_EVENT, UPDATE_CREATURE_PROPERTY,
    UPDATE_THREAT_TABLE,
};
use crate::scripting::commands::script_stem;
use crate::scripting::delivery::deliver_named;
use crate::scripting::event_types::ability_cast_impact::{self, Cast};
use crate::scripting::event_types::{item_onhit, region};
use crate::scripting::events::{self, Scripts};
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::tables::{abi_base, bitm_base, itemprps};
use crate::world::World;
use crate::world::game::Data;
use crate::world::properties::set::HEROIC_FIRST;
use crate::world::properties::{BASE, CURRENT, MODIFIER};
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;

use super::breakdown::ability_display_name;
use super::format::{
    TooltipTheme, colored_delta, escape_html, format_num, format_property_delta, format_row_label, format_section_html,
    property_name_for_creature,
};
use super::gda_details::{AOE_CONE, USE_TYPE_ACTIVATED, USE_TYPE_SPELL_ACTIVATED, USE_TYPE_SUSTAINED};
use super::props::{ALL_ATTRIBUTES, EPSILON};

/// Maximum number of `HasAbility` predicates flipped per ability probe so even complex modded scripts stay bounded.
const MAX_SYNERGY_FLIPS: usize = 8;
/// Matches `script.ldf`'s `COMBAT_RESULT_HIT` so weapon-attack talents execute their on-hit effects during probing.
const COMBAT_RESULT_HIT: i32 = 1;
/// Fallback main-hand base item (Longsword) when probing without a live character equipped weapon.
const DEFAULT_MAIN_HAND_BASE_ITEM: i32 = 2;
/// Fallback off-hand dagger base item (`bitm_base` row 3) for Dual-Weapon probes when not currently dual-wielding.
const DEFAULT_DAGGER_BASE_ITEM: i32 = 3;
/// Fallback two-handed greatsword base item (`bitm_base` row 5) for Two-Handed probes.
const DEFAULT_TWO_HANDED_BASE_ITEM: i32 = 5;
/// Fallback off-hand shield base item (`bitm_base` row 6, Kite Shield) for Weapon & Shield probes.
const DEFAULT_OFF_HAND_BASE_ITEM: i32 = 6;
/// Fallback ranged longbow base item (`bitm_base` row 20) for Archery probes.
const DEFAULT_RANGED_BASE_ITEM: i32 = 20;

/// Additional `effects.gda` types captured during sandbox probing beyond `paragon_types::constants::effect`.
const TYPE_ENCHANTMENT: i32 = 1006;
const TYPE_MODIFY_MANA_STAMINA: i32 = 1008;
const TYPE_HEAL: i32 = 1010;
const TYPE_DOT: i32 = 1017;
const TYPE_CHARM: i32 = 1034;
const TYPE_FEAR: i32 = 1036;
const TYPE_FLANK_IMMUNITY: i32 = 1050;
const TYPE_PETRIFY: i32 = 1052;
const TYPE_SPELL_WARD: i32 = 1053;
const TYPE_DAMAGE_WARD: i32 = 1054;

/// Lightweight snapshot of the inspected creature's stats, abilities, and equipped gear for deterministic caching and
/// sandbox cloning.
///
/// Stores `(property, base, modifier)` rather than `total` so derived properties (Spellpower, Attack, Defense, etc.)
/// do not double-count their engine-link attribute share inside the sandbox world.
#[derive(Clone, Debug)]
pub(crate) struct CasterSnapshot {
    pub(crate) properties: Vec<(i32, f32, f32)>,
    pub(crate) abilities: Vec<i32>,
    /// All active equipped items as `(slot, base_item, material)` in deterministic slot order.
    pub(crate) equipped: Vec<(i32, i32, i32)>,
    pub(crate) hash: u64,
}

impl CasterSnapshot {
    /// Captures all written gameplay properties (`1..HEROIC_FIRST`, excluding XP), learned abilities, and active
    /// equipped items across every slot from the inspected creature — automatically reflecting every bonus from rings,
    /// amulets, armor, staves, buffs, and mods — or a baseline level-1 snapshot when no creature is inspected.
    pub(crate) fn from_world(world: &World, creature: Option<u32>) -> Self {
        let mut properties = Vec::new();
        let mut abilities = Vec::new();
        let mut equipped = Vec::new();
        if let Some(id) = creature
            && let Some(props) = world.properties(id)
        {
            for prop in props.written_ids() {
                if prop <= 0 || prop >= HEROIC_FIRST || prop == crate::gui::hero_stats::EXPERIENCE {
                    continue;
                }
                let base = props.value(prop, BASE);
                let modifier = props.value(prop, MODIFIER);
                properties.push((prop, base, modifier));
            }
            if let Some(held) = world.abilities(id) {
                abilities.extend(held.iter());
                abilities.sort_unstable();
                abilities.dedup();
            }
            if let Some(holdings) = world.holdings(id) {
                for (&slot, &item_id) in &holdings.equipped {
                    if let Some(item) = world.item(item_id)
                        && !item.made
                    {
                        equipped.push((slot, item.base_item, item.material));
                    }
                }
            }
        } else {
            for (prop, default) in [
                (STRENGTH, 10.0),
                (DEXTERITY, 10.0),
                (WILLPOWER, 10.0),
                (MAGIC, 10.0),
                (CUNNING, 10.0),
                (CONSTITUTION, 10.0),
                (HEALTH, 100.0),
                (MANA_STAMINA, 100.0),
                (LEVEL, 1.0),
            ] {
                properties.push((prop, default, 0.0));
            }
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for &(p, b, m) in &properties {
            p.hash(&mut hasher);
            ((b * 100.0).round() as i64).hash(&mut hasher);
            ((m * 100.0).round() as i64).hash(&mut hasher);
        }
        abilities.hash(&mut hasher);
        equipped.hash(&mut hasher);
        Self {
            properties,
            abilities,
            equipped,
            hash: hasher.finish(),
        }
    }

    pub(crate) fn has_ability(&self, ability: i32) -> bool {
        self.abilities.binary_search(&ability).is_ok()
    }

    fn class_id(&self) -> i32 {
        self.properties
            .iter()
            .find(|(p, _, _)| *p == PROP_CLASS)
            .map_or(0, |(_, b, m)| (b + m).round() as i32)
    }

    fn with_class(&self, class_id: i32) -> Self {
        let mut cloned = self.clone();
        if let Some((_, b, m)) = cloned.properties.iter_mut().find(|(p, _, _)| *p == PROP_CLASS) {
            *b = class_id as f32;
            *m = 0.0;
        } else {
            cloned.properties.push((PROP_CLASS, class_id as f32, 0.0));
        }
        cloned
    }

    /// Adapts the sandbox caster's class and weapon slots to satisfy `abi_base::conditions` when the inspected
    /// character's current class or weapon set does not match (e.g. hovering a Dual-Weapon talent while wearing
    /// sword-and-shield, or hovering a Mage-only Lyrium Potion on a Warrior). Whenever the inspected character already
    /// satisfies the condition, their exact class and equipped weapons are preserved untouched.
    fn adapted_for_ability(&self, tables: &dyn Data, ability: i32) -> Self {
        let cond = abi_base::conditions(tables, ability);
        if cond == 0 {
            return self.clone();
        }
        let mut out = self.clone();

        // Class restrictions: 0x200 Mage, 0x400 Rogue, 0x800 Warrior (`abilities/gate.rs`).
        let class_mask = cond & 0xE00;
        if class_mask != 0 {
            let cur = out.class_id();
            let cur_bit = match cur {
                CLASS_WIZARD => 0x200,
                CLASS_ROGUE => 0x400,
                CLASS_WARRIOR => 0x800,
                _ => 0,
            };
            if cur_bit & class_mask == 0 {
                let target_class = if class_mask & 0x200 != 0 {
                    CLASS_WIZARD
                } else if class_mask & 0x800 != 0 {
                    CLASS_WARRIOR
                } else {
                    CLASS_ROGUE
                };
                out = out.with_class(target_class);
            }
        }

        // Weapon style restrictions: 0x04 Ranged, 0x80 Two-Handed, 0x40 Dual Weapon, 0x02 Shield.
        let main_base = out
            .equipped
            .iter()
            .find(|&&(s, _, _)| s == SLOT_MAIN)
            .map(|&(_, b, _)| b);
        let off_base = out
            .equipped
            .iter()
            .find(|&&(s, _, _)| s == SLOT_OFFHAND)
            .map(|&(_, b, _)| b);
        let item_type = |b: Option<i32>| b.map_or(0, |id| bitm_base::type_(tables, id));
        let main_t = item_type(main_base);
        let off_t = item_type(off_base);
        let main_2h = main_base.is_some_and(|id| bitm_base::equippable_slots(tables, id) == 1);

        let replace_hands = |equipped: &mut Vec<(i32, i32, i32)>, main: i32, off: Option<i32>| {
            equipped.retain(|&(s, _, _)| s != SLOT_MAIN && s != SLOT_OFFHAND);
            equipped.push((SLOT_MAIN, main, 1));
            if let Some(o) = off {
                equipped.push((SLOT_OFFHAND, o, 1));
            }
        };

        if cond & 0x04 != 0 && main_t != 6 {
            replace_hands(&mut out.equipped, DEFAULT_RANGED_BASE_ITEM, None);
        } else if cond & 0x80 != 0 && !(main_t == 2 && main_2h) {
            replace_hands(&mut out.equipped, DEFAULT_TWO_HANDED_BASE_ITEM, None);
        } else if cond & 0x40 != 0 && !(main_t == 2 && off_t == 2) {
            replace_hands(
                &mut out.equipped,
                DEFAULT_MAIN_HAND_BASE_ITEM,
                Some(DEFAULT_DAGGER_BASE_ITEM),
            );
        } else if cond & 0x02 != 0 && off_t != 3 {
            let keep_main = if main_t == 2 && !main_2h {
                main_base.unwrap_or(DEFAULT_MAIN_HAND_BASE_ITEM)
            } else {
                DEFAULT_MAIN_HAND_BASE_ITEM
            };
            replace_hands(&mut out.equipped, keep_main, Some(DEFAULT_OFF_HAND_BASE_ITEM));
        } else if cond & 0x01 != 0 && main_t != 2 {
            replace_hands(&mut out.equipped, DEFAULT_MAIN_HAND_BASE_ITEM, None);
        }

        out
    }

    /// Returns a copy with a fallback melee main-hand weapon equipped when the caster is currently holding a
    /// non-melee weapon (e.g. a Mage with a Staff or an Archer with a Bow hovering a weapon poison/coating).
    fn with_melee_weapon(&self, tables: &dyn Data) -> Option<Self> {
        let main_is_melee = self
            .equipped
            .iter()
            .find(|&&(s, _, _)| s == SLOT_MAIN)
            .is_some_and(|&(_, b, _)| bitm_base::type_(tables, b) == 2);
        if main_is_melee {
            return None;
        }
        let mut out = self.clone();
        out.equipped.retain(|&(s, _, _)| s != SLOT_MAIN && s != SLOT_OFFHAND);
        out.equipped.push((SLOT_MAIN, DEFAULT_MAIN_HAND_BASE_ITEM, 1));
        Some(out)
    }
}

/// Which equipped weapon hand produced a captured weapon-impact damage hit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DamageHand {
    #[default]
    Any,
    Main,
    Off,
}

/// One captured damage instance from a dry-run script execution.
#[derive(Clone, Debug, PartialEq)]
pub struct ProbedDamage {
    pub amount: f32,
    pub damage_type: i32,
    pub hand: DamageHand,
}

/// Which sandbox participant received a probed effect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProbeTarget {
    /// The caster (`Self`).
    #[default]
    Self_,
    /// A friendly party member (`Ally` / `Party`).
    Ally,
    /// A hostile enemy target (`Target` / `Enemies`).
    Enemy,
}

/// One captured property modification from a dry-run script execution.
#[derive(Clone, Debug, PartialEq)]
pub struct ProbedModifier {
    pub target: ProbeTarget,
    pub property: i32,
    pub amount: f32,
    pub duration_secs: Option<f32>,
}

impl ProbedModifier {
    pub(crate) fn on_self(&self) -> bool {
        self.target == ProbeTarget::Self_
    }
}

/// One captured movement-speed modification (`EFFECT_TYPE_MOVEMENT_RATE` / `EFFECT_TYPE_MOVEMENT_RATE_DEBUFF`).
#[derive(Clone, Debug, PartialEq)]
pub struct ProbedMovement {
    pub target: ProbeTarget,
    pub pct: f32,
    pub duration_secs: Option<f32>,
}

/// One synergy delta discovered by flipping a `HasAbility(caster, passive)` check during probing.
#[derive(Clone, Debug, PartialEq)]
pub struct SynergyDelta {
    pub passive_ability: i32,
    pub modifier_deltas: Vec<(i32, f32)>,
    pub damage_delta: Option<(i32, f32)>,
    pub added_statuses: Vec<ProbedStatus>,
    pub added_immunities: Vec<ProbedImmunity>,
    pub threat_delta: Option<f32>,
}

/// Reverse synergy entry indexed under a passive ability (e.g. Shield Expertise -> `+5 Defense` on Shield Defense,
/// or Superiority -> `Knockdown` on War Cry).
#[derive(Clone, Debug, PartialEq)]
pub struct ReverseSynergy {
    pub active_ability: i32,
    pub modifier_deltas: Vec<(i32, f32)>,
    pub damage_delta: Option<(i32, f32)>,
    pub added_statuses: Vec<ProbedStatus>,
    pub added_immunities: Vec<ProbedImmunity>,
    pub threat_delta: Option<f32>,
}

/// One captured weapon enchantment bonus damage from `EFFECT_TYPE_ENCHANTMENT` (`itemprps.gda`).
#[derive(Clone, Debug, PartialEq)]
pub struct ProbedEnchantDamage {
    pub amount: f32,
    pub damage_type: i32,
    pub duration_secs: Option<f32>,
}

/// One captured damage-over-time effect (`EFFECT_TYPE_DOT`).
#[derive(Clone, Debug, PartialEq)]
pub struct ProbedDot {
    pub amount: f32,
    pub damage_type: i32,
    pub duration_secs: Option<f32>,
}

/// One captured crowd-control status (`Stun`, `Paralyze`, `Knockdown`, `Petrify`, `Sleep`, etc.).
#[derive(Clone, Debug, PartialEq)]
pub struct ProbedStatus {
    pub name: &'static str,
    pub duration_secs: Option<f32>,
}

/// One captured immunity effect from `effects.gda` (`Flanking`, `Spells`, `Damage`).
#[derive(Clone, Debug, PartialEq)]
pub struct ProbedImmunity {
    pub name: &'static str,
    pub duration_secs: Option<f32>,
}

/// One captured mana/stamina restoration or drain (`EFFECT_TYPE_MODIFYMANASTAMINA`, 1008).
#[derive(Clone, Debug, PartialEq)]
pub struct ProbedManaStamina {
    pub on_self: bool,
    pub amount: f32,
    pub label: &'static str,
}

/// Elevated threat seeded on a second probe pass when an ability queries `GetThreatValueByObjectID` and produces a
/// floored/clamped delta at `0` threat (e.g. Disengage flooring at `1.0` from `0`, revealing `-800` at `10_000`).
const ELEVATED_THREAT: f32 = 10_000.0;

/// Sentinel effect ID attached to `target` as a zero-delta dispellable spell buff so dispel scripts (`DispelMagic`,
/// `Dispel Grenade`, `Dispel Coating`, `Elemental Coating`, etc.) calling `RemoveEffect(target, e)` are detected live.
const DUMMY_DISPEL_EFFECT_ID: i32 = 0x7FFF_EE01;
/// `itemprps.gda` `IPType` for on-hit weapon/armor properties (`EVENT_TYPE_ITEM_ONHIT`).
const IP_ON_HIT: i32 = 2;

/// Observed damage delta above base (or instant kill) for one `(rank, level_diff)` sample point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LevelDiffOutcome {
    /// No extra damage above base.
    None,
    /// Deals `Current Health + 1` (instant kill).
    InstantKill,
    /// Adds `(min, max)` bonus damage above base (`min == max` when deterministic).
    Bonus(f32, f32),
}

impl LevelDiffOutcome {
    fn bonus(self) -> Option<(f32, f32)> {
        if let Self::Bonus(lo, hi) = self {
            Some((lo, hi))
        } else {
            None
        }
    }
}

/// Sampled target-level scaling for one creature rank across `diff = CasterLevel - TargetLevel` in `0..=4`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RankLevelProfile {
    pub diffs: [LevelDiffOutcome; 5],
}

impl RankLevelProfile {
    pub const NONE: Self = Self {
        diffs: [LevelDiffOutcome::None; 5],
    };

    fn has_instant_kill(&self) -> bool {
        self.diffs.contains(&LevelDiffOutcome::InstantKill)
    }

    fn first_bonus(&self) -> Option<(usize, f32, f32)> {
        self.diffs
            .iter()
            .enumerate()
            .find_map(|(d, o)| o.bonus().map(|(lo, hi)| (d, lo, hi)))
    }
}

/// Live-probed target level-difference and rank scaling, captured automatically whenever an ability's script reads
/// `target`'s `LEVEL` and varies its damage across target levels or creature ranks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProbedTargetScaling {
    /// Clean base damage against a higher-level target (`CasterLevel < TargetLevel`, zero level-advantage bonus).
    pub higher_level_damage: f32,
    /// Observed scaling against Normal (rank 2) targets at `diff = 0..=4`.
    pub normal: RankLevelProfile,
    /// Observed scaling against Boss (rank 4) targets at `diff = 0..=4`.
    pub boss: RankLevelProfile,
    /// Observed scaling against Elite Boss (rank 5) targets at `diff = 0..=4`.
    pub elite_boss: RankLevelProfile,
}

/// Structured presentation derived generically from any [`ProbedTargetScaling`] (supporting arbitrary modded curves,
/// rank multipliers, and instant-kill thresholds without per-ability or per-mod hardcoding).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TargetScalingDisplay {
    /// Optional instant-kill sub-notes (`(Non-boss)`, `(Lower level than caster)`, etc.) when lower-level targets
    /// take `Current Health + 1`.
    pub instant_kill_notes: Vec<String>,
    /// Optional `(headline_value, formula_tooltip, sub_notes)` for level-difference `Bonus damage`.
    pub bonus: Option<(String, String, Vec<String>)>,
}

/// Derives clean display rows and an inferred formula / exact sampled breakdown table from any
/// [`ProbedTargetScaling`].
pub(crate) fn describe_target_scaling(scaling: &ProbedTargetScaling) -> TargetScalingDisplay {
    const BASES: [(&str, [f32; 5], bool); 7] = [
        ("(Level - Target Level)", [0.0, 1.0, 2.0, 3.0, 4.0], false),
        ("(Level - Target Level + 1)", [1.0, 2.0, 3.0, 4.0, 5.0], true),
        ("(Level - Target Level)^2", [0.0, 1.0, 4.0, 9.0, 16.0], false),
        ("(Level - Target Level + 1)^2", [1.0, 4.0, 9.0, 16.0, 25.0], true),
        ("((Level - Target Level) XOR 2)", [2.0, 3.0, 0.0, 1.0, 6.0], true),
        ("((Level - Target Level + 1) XOR 2)", [3.0, 0.0, 1.0, 6.0, 7.0], true),
        ("(Level - Target Level)^3", [0.0, 1.0, 8.0, 27.0, 64.0], false),
    ];

    let mut instant_kill_notes = Vec::new();
    let n_ik = scaling.normal.has_instant_kill();
    let b_ik = scaling.boss.has_instant_kill();
    let e_ik = scaling.elite_boss.has_instant_kill();
    if n_ik || b_ik || e_ik {
        if n_ik && !b_ik && !e_ik {
            instant_kill_notes.push("(Non-boss)".to_owned());
        } else if n_ik && b_ik && !e_ik {
            instant_kill_notes.push("(Non-elite boss)".to_owned());
        }
        let same_level_ik = (n_ik && scaling.normal.diffs[0] == LevelDiffOutcome::InstantKill)
            || (!n_ik && b_ik && scaling.boss.diffs[0] == LevelDiffOutcome::InstantKill);
        instant_kill_notes.push(if same_level_ik {
            "(Same level or lower)".to_owned()
        } else {
            "(Lower level than caster)".to_owned()
        });
    }

    let (primary_rank, primary) = if scaling.normal.first_bonus().is_some() {
        ("Normal", scaling.normal)
    } else if scaling.boss.first_bonus().is_some() {
        ("Boss", scaling.boss)
    } else if scaling.elite_boss.first_bonus().is_some() {
        ("Elite Boss", scaling.elite_boss)
    } else {
        return TargetScalingDisplay {
            instant_kill_notes,
            bonus: None,
        };
    };

    // Headline sample point: prefer `Same level` (`diff = 0`) when active; for lower-level-only scaling (`diff > 0`),
    // prefer `3 levels lower` (`diff = 3`) so quadratic/linear scaling shows a representative value instead of a tiny
    // `diff = 1` floor, falling back to the first active level diff.
    let Some((headline_d, headline_lo, headline_hi)) = primary.diffs[0]
        .bonus()
        .map(|(lo, hi)| (0usize, lo, hi))
        .or_else(|| primary.diffs[3].bonus().map(|(lo, hi)| (3usize, lo, hi)))
        .or_else(|| primary.first_bonus())
    else {
        return TargetScalingDisplay {
            instant_kill_notes,
            bonus: None,
        };
    };

    let fmt_range = |lo: f32, hi: f32| -> String {
        if lo < 0.05 && hi < 0.05 {
            "0".to_owned()
        } else if (hi - lo).abs() < 0.05 {
            format_num(lo)
        } else {
            let a = format_num(lo);
            let b = format_num(hi);
            crate::i18n::trf("{0} to {1}", &[&a, &b])
        }
    };
    let headline = if (headline_hi - headline_lo).abs() < 0.05 {
        format!("+{}", format_num(headline_lo))
    } else {
        format!("+{}-{}", format_num(headline_lo), format_num(headline_hi))
    };

    let vals: [(f32, f32); 5] = primary.diffs.map(|o| o.bonus().unwrap_or((0.0, 0.0)));
    let near = |a: f32, b: f32| (a - b).abs() <= (a.abs().max(b.abs()) * 0.015).max(0.15);

    // Check constant bonus first (same bonus for all active diffs).
    let const_from_0 = vals[0].1 >= 0.05 && vals.iter().all(|&(lo, hi)| near(lo, vals[0].0) && near(hi, vals[0].1));
    let const_from_1 = vals[0].1 < 0.05
        && vals[1].1 >= 0.05
        && vals[1..]
            .iter()
            .all(|&(lo, hi)| near(lo, vals[1].0) && near(hi, vals[1].1));

    let mut formula_lines: Vec<String> = Vec::new();
    let diff_label = |d: usize| match d {
        0 => crate::i18n::tr("Same level").into_owned(),
        1 => crate::i18n::tr("1 level lower").into_owned(),
        n => {
            let ns = n.to_string();
            crate::i18n::trf("{0} levels lower", &[&ns])
        }
    };

    if const_from_0 {
        let r = fmt_range(vals[0].0, vals[0].1);
        formula_lines.push(crate::i18n::trf("{0} (same level or lower)", &[&r]));
    } else if const_from_1 {
        let r = fmt_range(vals[1].0, vals[1].1);
        formula_lines.push(crate::i18n::trf("{0} (lower level than caster)", &[&r]));
    } else {
        let mut matched_basis: Option<(&str, [f32; 5], bool, f32, f32)> = None;
        for &(expr, factors, show_d0) in &BASES {
            let Some(pivot) = factors.iter().position(|&f| f > 0.0) else {
                continue;
            };
            let k_lo = vals[pivot].0 / factors[pivot];
            let k_hi = vals[pivot].1 / factors[pivot];
            if k_hi < 0.05 {
                continue;
            }
            let fits = (0..5).all(|i| near(vals[i].0, k_lo * factors[i]) && near(vals[i].1, k_hi * factors[i]));
            if fits {
                matched_basis = Some((expr, factors, show_d0, k_lo, k_hi));
                break;
            }
        }
        if let Some((expr, factors, show_d0, k_lo, k_hi)) = matched_basis {
            let coeff = if (k_hi - k_lo).abs() < 0.05 {
                format_num(k_lo)
            } else {
                format!("({} to {})", format_num(k_lo), format_num(k_hi))
            };
            formula_lines.push(format!("{coeff} x {expr}"));
            let start = usize::from(!show_d0);
            for (d, &(lo, hi)) in vals.iter().enumerate().skip(start) {
                formula_lines.push(format!(
                    "{}: {} (x{})",
                    diff_label(d),
                    fmt_range(lo, hi),
                    format_num(factors[d]),
                ));
            }
        } else {
            let start = usize::from(vals[0].1 < 0.05);
            for (d, &(lo, hi)) in vals.iter().enumerate().skip(start) {
                formula_lines.push(format!("{}: {}", diff_label(d), fmt_range(lo, hi)));
            }
        }
    }

    // Compare secondary ranks against `primary` to report exact measured multipliers (`0`, `10%`, `25%`, etc.).
    let rank_ratio_text = |other: RankLevelProfile| -> Option<String> {
        let active: Vec<(f32, Option<f32>)> = primary
            .diffs
            .iter()
            .zip(other.diffs.iter())
            .filter_map(|(p, o)| {
                let (_, p_hi) = p.bonus()?;
                (p_hi >= 0.05).then_some((p_hi, o.bonus().map(|(_, hi)| hi)))
            })
            .collect();
        if active.is_empty() {
            return None;
        }
        if active.iter().all(|(_, o)| o.is_none()) {
            return Some("0".to_owned());
        }
        let ratios: Vec<f32> = active.iter().map(|&(p, o)| o.unwrap_or(0.0) / p).collect();
        let r0 = ratios[0];
        if ratios.iter().all(|&r| (r - r0).abs() <= 0.025) {
            let pct = (r0 * 100.0).round() as i32;
            return (pct != 100).then(|| if pct == 0 { "0".to_owned() } else { format!("{pct}%") });
        }
        None
    };

    let mut sub_notes = Vec::new();
    let mut rank_footer = Vec::new();
    let cond_label = if const_from_0 {
        crate::i18n::tr("Same level or lower").into_owned()
    } else if const_from_1 {
        crate::i18n::tr("Lower level than caster").into_owned()
    } else {
        diff_label(headline_d)
    };
    if primary_rank == "Normal" {
        sub_notes.push(format!("({cond_label})"));
        if let Some(r) = rank_ratio_text(scaling.boss) {
            sub_notes.push(crate::i18n::trf("(Boss: {0})", &[&r]));
            rank_footer.push(crate::i18n::trf("Boss: {0}", &[&r]));
        }
        if let Some(r) = rank_ratio_text(scaling.elite_boss) {
            sub_notes.push(crate::i18n::trf("(Elite Boss: {0})", &[&r]));
            rank_footer.push(crate::i18n::trf("Elite Boss: {0}", &[&r]));
        }
    } else if primary_rank == "Boss" {
        let boss_lbl = crate::i18n::tr("Boss");
        match rank_ratio_text(scaling.elite_boss).as_deref() {
            Some("0") => {
                sub_notes.push(format!("({boss_lbl}, {cond_label})"));
                rank_footer.push(crate::i18n::tr("Boss only").into_owned());
            }
            Some(r) => {
                sub_notes.push(format!("({boss_lbl}, {cond_label})"));
                sub_notes.push(crate::i18n::trf("(Elite Boss: {0})", &[r]));
                rank_footer.push(crate::i18n::trf("Boss: 100% | Elite Boss: {0}", &[r]));
            }
            None => {
                let bp = crate::i18n::tr("Boss+");
                sub_notes.push(format!("({bp}, {cond_label})"));
                rank_footer.push(bp.into_owned());
            }
        }
    } else {
        let rank_lbl = crate::i18n::tr(primary_rank);
        sub_notes.push(format!("({rank_lbl}, {cond_label})"));
        rank_footer.push(rank_lbl.into_owned());
    }
    if !rank_footer.is_empty() {
        formula_lines.push(rank_footer.join(" | "));
    }

    TargetScalingDisplay {
        instant_kill_notes,
        bonus: Some((headline, formula_lines.join("\n"), sub_notes)),
    }
}

/// Optional caster/target level, rank, health, and RNG overrides for a targeted secondary probe pass.
#[derive(Clone, Copy)]
struct TargetProbeOverride {
    caster_level: f32,
    target_level: f32,
    target_rank: i32,
    target_health: f32,
    random_float: Option<f32>,
}

/// Structured summary captured from dry-running an ability's `.ncs` script in a throwaway sandbox world.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProbedAbility {
    pub damages: Vec<ProbedDamage>,
    pub enchant_damages: Vec<ProbedEnchantDamage>,
    pub dots: Vec<ProbedDot>,
    pub heals: Vec<f32>,
    pub mana_stamina: Vec<ProbedManaStamina>,
    pub movement_pct: Option<(f32, Option<f32>)>,
    pub movement_pcts: Vec<ProbedMovement>,
    pub statuses: Vec<ProbedStatus>,
    pub immunities: Vec<ProbedImmunity>,
    pub modifiers: Vec<ProbedModifier>,
    pub dispelled: bool,
    pub aoe_duration_secs: Option<f32>,
    pub spawned_aoe: bool,
    pub threat_flat: Option<f32>,
    pub threat_cleared: bool,
    pub target_scaling: Option<ProbedTargetScaling>,
    pub synergies: Vec<SynergyDelta>,
}

impl ProbedAbility {
    /// Whether the probe captured at least one concrete gameplay effect (beyond bare AoE duration).
    fn has_gameplay_effects(&self) -> bool {
        !self.damages.is_empty()
            || !self.enchant_damages.is_empty()
            || !self.dots.is_empty()
            || !self.heals.is_empty()
            || !self.mana_stamina.is_empty()
            || self.movement_pct.is_some()
            || !self.statuses.is_empty()
            || !self.immunities.is_empty()
            || !self.modifiers.is_empty()
            || self.dispelled
            || self.threat_flat.is_some()
            || self.threat_cleared
    }

    fn has_direct_effects(&self) -> bool {
        self.has_gameplay_effects() || self.aoe_duration_secs.is_some()
    }
}

#[derive(Default)]
struct ProbeLog {
    applied: Vec<CapturedEffect>,
    current_hit: i32,
    queried_abilities: Vec<i32>,
    queried_threat: bool,
    queried_class: bool,
    queried_target_class: bool,
    queried_target_level: bool,
    caster_class: i32,
    spawned_aoe: bool,
    dispelled: bool,
    direct_mana_stamina: Vec<(bool, f32)>,
    threat_changes: Vec<f32>,
    threat_cleared: bool,
    threat_delta: f32,
    ally: u32,
    main_weapon: u32,
    off_weapon: Option<u32>,
}

#[derive(Clone)]
struct CapturedEffect {
    hit_index: i32,
    target: u32,
    duration_type: i32,
    duration_secs: f32,
    effect: EffectData,
}

/// Interceptor attached to the throwaway sandbox `World` that records effect applications and `HasAbility` checks
/// while keeping RNG deterministic.
struct ProbeInterceptor {
    caster: u32,
    target: u32,
    override_ability: Option<(i32, bool)>,
    force_modal_inactive: bool,
    random_float_override: Option<f32>,
    in_on_hit: Arc<AtomicBool>,
    log: Arc<Mutex<ProbeLog>>,
}

impl ScriptCommandInterceptor for ProbeInterceptor {
    fn on_call(&self, _world: &World, machine: &mut Machine, command: u16, args: u8) -> ScriptCallDecision {
        let stack = machine.stack();
        match command {
            HAS_ABILITY => {
                if stack.len() >= 2
                    && let (Some(Value::Object(obj)), Some(Value::Int(ability))) =
                        (stack.last(), stack.get(stack.len() - 2))
                {
                    let obj = *obj;
                    let ability = *ability;
                    if obj == self.caster && ability > 0 {
                        if let Ok(mut log) = self.log.lock()
                            && !log.queried_abilities.contains(&ability)
                        {
                            log.queried_abilities.push(ability);
                        }
                        if let Some((override_id, value)) = self.override_ability
                            && override_id == ability
                        {
                            return ScriptCallDecision::Block {
                                pop_args: usize::from(args).max(2),
                                return_value: Some(Value::Int(i32::from(value))),
                            };
                        }
                    }
                }
                ScriptCallDecision::Allow
            }
            IS_MODAL_ABILITY_ACTIVE if self.force_modal_inactive => ScriptCallDecision::Block {
                pop_args: usize::from(args).max(2),
                return_value: Some(Value::Int(0)),
            },
            RANDOM_FLOAT => ScriptCallDecision::Block {
                pop_args: usize::from(args),
                return_value: Some(Value::Float(if let Some(v) = self.random_float_override {
                    v
                } else if self.in_on_hit.load(Ordering::Relaxed) {
                    0.01
                } else {
                    0.5
                })),
            },
            RANDOM => {
                let roll = if self.in_on_hit.load(Ordering::Relaxed) {
                    0
                } else {
                    stack
                        .last()
                        .and_then(|v| match v {
                            Value::Int(n) if *n > 1 => Some(*n / 2),
                            _ => None,
                        })
                        .unwrap_or(0)
                };
                ScriptCallDecision::Block {
                    pop_args: usize::from(args).max(1),
                    return_value: Some(Value::Int(roll)),
                }
            }
            ENGINE_APPLY_EFFECT_ON_OBJECT => {
                if stack.len() >= 4
                    && let (
                        Some(Value::Int(dur_type)),
                        Some(Value::Engine(engine)),
                        Some(Value::Object(target)),
                        Some(Value::Float(dur_secs)),
                    ) = (
                        stack.last(),
                        stack.get(stack.len() - 2),
                        stack.get(stack.len() - 3),
                        stack.get(stack.len() - 4),
                    )
                    && let Some(EngineData::Effect(effect)) = engine.data()
                    && let Ok(mut log) = self.log.lock()
                {
                    let hit_index = log.current_hit;
                    let seen = (effect.id != 0 && log.applied.iter().any(|c| c.effect.id == effect.id))
                        || (effect.kind == TYPE_IMPACT
                            && log.applied.iter().any(|c| {
                                c.hit_index == hit_index
                                    && c.effect.kind == TYPE_IMPACT
                                    && c.effect.script.floats() == effect.script.floats()
                            }));
                    if !seen {
                        log.applied.push(CapturedEffect {
                            hit_index,
                            target: *target,
                            duration_type: *dur_type,
                            duration_secs: *dur_secs,
                            effect: effect.clone(),
                        });
                    }
                }
                ScriptCallDecision::Allow
            }
            ENGINE_APPLY_EFFECT_ON_PARTY => {
                if stack.len() >= 3
                    && let (Some(Value::Int(dur_type)), Some(Value::Engine(engine)), Some(Value::Float(dur_secs))) =
                        (stack.last(), stack.get(stack.len() - 2), stack.get(stack.len() - 3))
                    && let Some(EngineData::Effect(effect)) = engine.data()
                    && let Ok(mut log) = self.log.lock()
                {
                    let hit_index = log.current_hit;
                    let seen = (effect.id != 0 && log.applied.iter().any(|c| c.effect.id == effect.id))
                        || (effect.kind == TYPE_IMPACT
                            && log.applied.iter().any(|c| {
                                c.hit_index == hit_index
                                    && c.effect.kind == TYPE_IMPACT
                                    && c.effect.script.floats() == effect.script.floats()
                            }));
                    if !seen {
                        log.applied.push(CapturedEffect {
                            hit_index,
                            target: self.caster,
                            duration_type: *dur_type,
                            duration_secs: *dur_secs,
                            effect: effect.clone(),
                        });
                    }
                }
                ScriptCallDecision::Allow
            }
            ENGINE_APPLY_EFFECT_AT_LOCATION => {
                if stack.len() >= 4
                    && let (Some(Value::Int(dur_type)), Some(Value::Engine(engine)), Some(Value::Float(dur_secs))) =
                        (stack.last(), stack.get(stack.len() - 2), stack.get(stack.len() - 4))
                    && let Some(EngineData::Effect(effect)) = engine.data()
                    && let Ok(mut log) = self.log.lock()
                {
                    let hit_index = log.current_hit;
                    let seen = (effect.id != 0 && log.applied.iter().any(|c| c.effect.id == effect.id))
                        || (effect.kind == TYPE_IMPACT
                            && log.applied.iter().any(|c| {
                                c.hit_index == hit_index
                                    && c.effect.kind == TYPE_IMPACT
                                    && c.effect.script.floats() == effect.script.floats()
                            }));
                    if !seen {
                        log.applied.push(CapturedEffect {
                            hit_index,
                            target: OBJECT_INVALID,
                            duration_type: *dur_type,
                            duration_secs: *dur_secs,
                            effect: effect.clone(),
                        });
                    }
                }
                ScriptCallDecision::Allow
            }
            EFFECT_IMPACT => {
                // Weapon-attack talents (Arrow of Slaying, Critical Shot, Mighty Blow, Whirlwind, etc.) construct an
                // `EffectImpact(fDamage, oWeapon, nImpactVfx, nAbility, nDamageType)` and dispatch it via script
                // helpers rather than `Engine_ApplyEffectOnObject`.
                if let Some(Value::Float(damage)) = stack.last()
                    && damage.abs() >= EPSILON
                    && let Ok(mut log) = self.log.lock()
                {
                    let hit_index = log.current_hit;
                    let weapon = if args >= 2
                        && let Some(Value::Object(w)) = stack.get(stack.len().saturating_sub(2))
                    {
                        *w
                    } else {
                        OBJECT_INVALID
                    };
                    let damage_type = if args >= 5
                        && let Some(Value::Int(dt)) = stack.get(stack.len().saturating_sub(5))
                    {
                        *dt
                    } else {
                        1
                    };
                    let mut eff = EffectData {
                        kind: TYPE_IMPACT,
                        ..EffectData::default()
                    };
                    eff.script = crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                        ints: vec![0, 0, damage_type],
                        floats: vec![*damage],
                        objects: vec![weapon],
                        ..crate::game::data_arrays::Lists::default()
                    });
                    log.applied.push(CapturedEffect {
                        hit_index,
                        target: OBJECT_INVALID,
                        duration_type: 1,
                        duration_secs: 0.0,
                        effect: eff,
                    });
                }
                ScriptCallDecision::Allow
            }
            GET_CREATURE_PROPERTY => {
                // GetCreatureProperty(oCreature, nProperty, nValueType) pops top->bottom: oCreature, nProperty, ...
                if stack.len() >= 2
                    && let (Some(Value::Object(obj)), Some(Value::Int(prop))) =
                        (stack.last(), stack.get(stack.len() - 2))
                    && let Ok(mut log) = self.log.lock()
                {
                    if *prop == PROP_CLASS {
                        if *obj == self.caster {
                            log.queried_class = true;
                        } else if *obj == self.target {
                            log.queried_target_class = true;
                        }
                    } else if *prop == LEVEL && *obj == self.target {
                        log.queried_target_level = true;
                    }
                }
                ScriptCallDecision::Allow
            }
            GET_THREAT_VALUE_BY_OBJECT_ID => {
                if let Ok(mut log) = self.log.lock() {
                    log.queried_threat = true;
                }
                ScriptCallDecision::Allow
            }
            UPDATE_THREAT_TABLE => {
                // UpdateThreatTable(oCreature, oEnemy, fChange) pops top->bottom: oCreature, oEnemy, fChange.
                if stack.len() >= 3
                    && let (Some(Value::Object(creature)), Some(Value::Object(enemy)), Some(Value::Float(change))) =
                        (stack.last(), stack.get(stack.len() - 2), stack.get(stack.len() - 3))
                    && *creature == self.target
                    && *enemy == self.caster
                    && change.is_finite()
                    && let Ok(mut log) = self.log.lock()
                {
                    log.threat_changes.push(*change);
                }
                ScriptCallDecision::Allow
            }
            CLEAR_THREAT_TABLE => {
                if let Some(Value::Object(creature)) = stack.last()
                    && *creature == self.target
                    && let Ok(mut log) = self.log.lock()
                {
                    log.threat_cleared = true;
                }
                ScriptCallDecision::Allow
            }
            SIGNAL_EVENT => {
                // `Effects_ApplyInstantEffectDamage` (used directly by Chain Lightning, Blizzard ticks, etc.,
                // bypassing `Engine_ApplyEffectOnObject`) signals `EVENT_TYPE_DAMAGED` (kind 2) to the victim with
                // `ints[0] = damage_type` and `floats[0] = damage_amount`. Capture it when no matching damage effect
                // was already recorded for that hit.
                if stack.len() >= 2
                    && let (Some(Value::Object(obj)), Some(Value::Engine(engine))) =
                        (stack.last(), stack.get(stack.len() - 2))
                    && *obj == self.target
                    && let Some(EngineData::Event(ev)) = engine.data()
                    && ev.kind == 2
                    && let Some(&amount) = ev.data.floats().first()
                    && amount.abs() >= EPSILON
                    && let Ok(mut log) = self.log.lock()
                {
                    let hit_index = log.current_hit;
                    let damage_type = ev.data.ints().first().copied().unwrap_or(0);
                    let already_logged = log.applied.iter().any(|c| {
                        c.hit_index == hit_index
                            && matches!(c.effect.kind, TYPE_DAMAGE | TYPE_IMPACT)
                            && c.effect.script.ints().first().copied().unwrap_or(0) == damage_type
                            && c.effect
                                .script
                                .floats()
                                .first()
                                .is_some_and(|&a| (a - amount).abs() < 0.05)
                    });
                    if !already_logged {
                        let mut eff = EffectData {
                            kind: TYPE_DAMAGE,
                            ..EffectData::default()
                        };
                        eff.script = crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                            ints: vec![damage_type],
                            floats: vec![amount],
                            ..crate::game::data_arrays::Lists::default()
                        });
                        log.applied.push(CapturedEffect {
                            hit_index,
                            target: *obj,
                            duration_type: 1,
                            duration_secs: 0.0,
                            effect: eff,
                        });
                    }
                }
                ScriptCallDecision::Allow
            }
            APPLY_EFFECT_MODIFY_PROPERTY => {
                if let Some(Value::Engine(engine)) = stack.last()
                    && let Some(EngineData::Effect(effect)) = engine.data()
                    && let Ok(mut log) = self.log.lock()
                {
                    let hit_index = log.current_hit;
                    // Avoid double-recording an effect already captured at `Engine_ApplyEffectOnObject`.
                    let seen = (effect.id != 0 && log.applied.iter().any(|c| c.effect.id == effect.id))
                        || (effect.kind == TYPE_IMPACT
                            && log.applied.iter().any(|c| {
                                c.hit_index == hit_index
                                    && c.effect.kind == TYPE_IMPACT
                                    && c.effect.script.floats() == effect.script.floats()
                            }));
                    if !seen {
                        log.applied.push(CapturedEffect {
                            hit_index,
                            target: machine.caller,
                            duration_type: effect.duration_type,
                            duration_secs: effect.duration_ms as f32 / 1000.0,
                            effect: effect.clone(),
                        });
                    }
                }
                ScriptCallDecision::Allow
            }
            REMOVE_EFFECT => {
                if stack.len() >= 2
                    && let (Some(Value::Object(target)), Some(Value::Engine(engine))) =
                        (stack.last(), stack.get(stack.len() - 2))
                    && let Some(EngineData::Effect(effect)) = engine.data()
                    && let Ok(mut log) = self.log.lock()
                {
                    if *target == self.target && effect.id == DUMMY_DISPEL_EFFECT_ID {
                        log.dispelled = true;
                    } else if effect.id != 0 {
                        log.applied.retain(|c| c.effect.id != effect.id);
                    }
                }
                ScriptCallDecision::Allow
            }
            UPDATE_CREATURE_PROPERTY => {
                // UpdateCreatureProperty(oCreature, nProperty, fValue, nValueType):
                // pops top->bottom: oCreature, nProperty, fValue, nValueType (3 = PROPERTY_VALUE_CURRENT).
                if stack.len() >= 4
                    && let (
                        Some(Value::Object(creature)),
                        Some(Value::Int(prop)),
                        Some(Value::Float(delta)),
                        Some(Value::Int(val_type)),
                    ) = (
                        stack.last(),
                        stack.get(stack.len() - 2),
                        stack.get(stack.len() - 3),
                        stack.get(stack.len() - 4),
                    )
                    && *prop == MANA_STAMINA
                    && *val_type == 3
                    && delta.is_finite()
                    && delta.abs() >= EPSILON
                    && (*creature == self.caster || *creature == self.target)
                    && let Ok(mut log) = self.log.lock()
                {
                    log.direct_mana_stamina.push((*creature == self.caster, *delta));
                }
                ScriptCallDecision::Allow
            }
            _ => ScriptCallDecision::Allow,
        }
    }
}

struct SandboxSetup {
    sandbox: World,
    caster: u32,
    target: u32,
    ally: u32,
    target_pos: Vec3,
    main_weapon: u32,
    off_weapon: Option<u32>,
    dummy_cast_item: u32,
}

/// Builds a clean isolated sandbox `World` with `caster` (cloned from `snapshot`) and a dummy hostile `target`
/// placed `target_dist` meters away.
fn setup_sandbox(
    live_world: &World,
    tables: &dyn Data,
    snapshot: &CasterSnapshot,
    target_dist: f32,
    initial_threat: f32,
    target_class: i32,
) -> SandboxSetup {
    let mut sandbox = World::default();
    sandbox.install_property_definitions(Arc::clone(&live_world.property_definitions().definitions));
    let area = sandbox.add(ObjectType::Area, "probe_area", "", OBJECT_INVALID, Vec3::ZERO);
    let caster = sandbox.add(ObjectType::Creature, "probe_caster", "", area, Vec3::ZERO);
    // Facing 0° in DAO points along +Y (`Vector3::FromAngle(0) = (0, 1, 0)`), so place target along +Y for cones.
    let target_pos = Vec3::new(0.0, target_dist, 0.0);
    let target = sandbox.add(ObjectType::Creature, "probe_target", "creature_core", area, target_pos);
    // Place an injured friendly ally 1.5m behind the caster (-Y) so self-centered healing/buff auras that skip the
    // caster (e.g. Cleansing Aura) affect an ally without sitting inside forward cones (+Y) or 15m ground AoEs.
    let ally = sandbox.add(ObjectType::Creature, "probe_ally", "", area, Vec3::new(0.0, -1.5, 0.0));

    // Populate caster stats (base + modifier separately so derived engine links are never double-counted) and abilities.
    for &(prop, base_val, mod_val) in &snapshot.properties {
        sandbox.store_property(caster, prop, BASE, base_val);
        sandbox.store_property(caster, prop, MODIFIER, mod_val);
    }
    // Keep caster at half health (with at least 100 max HP) and full mana/stamina so healing auras (e.g. Cleansing
    // Aura), poultices, and mana-scaled abilities fire cleanly even if HP/MP were not explicitly written.
    let mut hp_total = sandbox.property(caster, HEALTH, crate::world::properties::TOTAL);
    if hp_total < 100.0 {
        sandbox.store_property(caster, HEALTH, BASE, 200.0);
        hp_total = 200.0;
    }
    sandbox.store_property(caster, HEALTH, CURRENT, hp_total * 0.5);
    let mp_total = sandbox.property(caster, MANA_STAMINA, crate::world::properties::TOTAL);
    sandbox.store_property(caster, MANA_STAMINA, CURRENT, mp_total.max(100.0));
    if let Some(held) = sandbox.abilities_mut(caster) {
        for &ab in &snapshot.abilities {
            let kind = AbilityType::of_ability(tables, ab).unwrap_or(AbilityType::Talent);
            held.give(kind, ab);
        }
    }

    // Register caster as active party hero (for party-wide spells like Frost/Telekinetic Weapons) and mark
    // target hostile (GROUP_HOSTILE = 1 vs GROUP_PC = 0) so offensive/AoE spells target it properly.
    party::names::set_hero(&mut sandbox, tables, caster);
    party::membership::join_new_game(&mut sandbox);
    sandbox.set_group_id(caster, 0);
    sandbox.set_group_id(ally, 0);
    sandbox.set_group_id(target, 1);
    sandbox.set_group_hostility(0, 1, 1);
    sandbox.set_loaded_active(caster, true);
    sandbox.set_loaded_active(ally, true);
    sandbox.set_loaded_active(target, true);
    sandbox.store_property(ally, HEALTH, BASE, 200.0);
    sandbox.store_property(ally, HEALTH, CURRENT, 100.0);
    sandbox.store_property(ally, LEVEL, BASE, 1.0);

    // Clone all active equipped items across every slot so weapon/shield/armor/accessory checks inside scripts see
    // the exact gear the character is wearing. When no main-hand weapon is equipped (e.g. baseline or unarmed),
    // synthesize a fallback longsword + shield so weapon/shield talents still probe cleanly without slapping a shield
    // onto a bow, staff, or two-handed user.
    let mut cloned_slots = Vec::with_capacity(snapshot.equipped.len() + 2);
    let mut weapon = OBJECT_INVALID;
    let mut offhand = None;
    for &(slot, base_item, material) in &snapshot.equipped {
        let item = sandbox.add(ObjectType::Item, "probe_item", "", area, Vec3::ZERO);
        sandbox.insert_part(
            item,
            ItemData::of(&ItemTemplate {
                base_item,
                material,
                ..ItemTemplate::default()
            }),
        );
        if slot == SLOT_MAIN {
            weapon = item;
        } else if slot == SLOT_OFFHAND {
            offhand = Some(item);
        }
        cloned_slots.push((slot, item));
    }
    if weapon == OBJECT_INVALID {
        weapon = sandbox.add(ObjectType::Item, "probe_weapon", "", area, Vec3::ZERO);
        sandbox.insert_part(
            weapon,
            ItemData::of(&ItemTemplate {
                base_item: DEFAULT_MAIN_HAND_BASE_ITEM,
                material: 1,
                ..ItemTemplate::default()
            }),
        );
        cloned_slots.push((SLOT_MAIN, weapon));
        if offhand.is_none() {
            let shield = sandbox.add(ObjectType::Item, "probe_offhand", "", area, Vec3::ZERO);
            sandbox.insert_part(
                shield,
                ItemData::of(&ItemTemplate {
                    base_item: DEFAULT_OFF_HAND_BASE_ITEM,
                    material: 1,
                    ..ItemTemplate::default()
                }),
            );
            offhand = Some(shield);
            cloned_slots.push((SLOT_OFFHAND, shield));
        }
    }
    if let Some(holdings) = sandbox.holdings_mut(caster) {
        for &(slot, item) in &cloned_slots {
            holdings.equipped.insert(slot, item);
        }
    }
    for &(_, item) in &cloned_slots {
        sandbox.set_loaded_active(item, true);
    }
    let dummy_cast_item = sandbox.add(ObjectType::Item, "probe_cast_item", "", area, Vec3::ZERO);
    sandbox.set_loaded_active(dummy_cast_item, true);

    // Put the sandbox world and creatures in combat mode (`GM_COMBAT = 1`) so combat-gated modals (e.g. exploration
    // QoL wrappers for Berserk / Pain / Blood Thirst / Tainted Blade) and on-hit handlers (`iohmanager.ncs`) execute.
    sandbox
        .game_mode_controller_mut()
        .set_mode_for_test(paragon_types::game_mode::GameMode::Combat);
    if let Some(c) = sandbox.creature_mut(caster) {
        c.combat.set_state(CombatState::from_script(1));
    }

    // Neutral hostile target with Normal rank (`CREATURE_RANK_NORMAL = 2`, 0% base spell resistance in
    // `creature_ranks.gda`, whereas rank 0 has 100% spell resistance), configurable class (`CLASS_WARRIOR` by default,
    // retried as `CLASS_WIZARD` for mage-targeted spells like Mana Cleanse), plenty of HP & Mana/Stamina, and a
    // zero-delta dispellable spell buff so dispel abilities/coatings are detected live.
    sandbox.store_property(target, HEALTH, BASE, 1000.0);
    sandbox.store_property(target, HEALTH, CURRENT, 1000.0);
    sandbox.store_property(target, MANA_STAMINA, BASE, 1000.0);
    sandbox.store_property(target, MANA_STAMINA, CURRENT, 1000.0);
    sandbox.store_property(target, LEVEL, BASE, 1.0);
    if target_class > 0 {
        sandbox.store_property(target, PROP_CLASS, BASE, target_class as f32);
    }
    if let Some(c) = sandbox.creature_mut(target) {
        c.profile.rank = 2;
        if initial_threat > 0.0 {
            c.combat.threat_mut().change(caster, initial_threat);
        }
    }
    if let Some(effs) = sandbox.effects_mut(target) {
        effs.with_invalid_mut().push(EffectData {
            id: DUMMY_DISPEL_EFFECT_ID,
            kind: TYPE_MODIFY_PROPERTY,
            creator: target,
            ability: 10_001, // Rock Armor (AbilityType = 2 Spell, dispellable)
            duration_type: DURATION_TEMPORARY,
            duration_ms: 60_000,
            ..EffectData::default()
        });
    }

    SandboxSetup {
        sandbox,
        caster,
        target,
        ally,
        target_pos,
        main_weapon: weapon,
        off_weapon: offhand,
        dummy_cast_item,
    }
}

/// Runs one isolated sandbox execution of `ability`'s `SpellScript`.
fn run_single_probe(
    live_world: &World,
    tables: &dyn Data,
    scripts: &mut dyn Scripts,
    snapshot: &CasterSnapshot,
    ability: i32,
    override_ability: Option<(i32, bool)>,
) -> Option<(u32, ProbeLog)> {
    let (caster, mut log) = run_single_probe_with_threat(
        live_world,
        tables,
        scripts,
        snapshot,
        ability,
        override_ability,
        0.0,
        0,
        None,
    )?;
    // If a spell/ability checks the target's class (e.g. Mana Cleanse / Mana Clash targeting spellcasters) and
    // produced no direct combat/mana/status effects against the default Warrior target, retry once against a Wizard.
    let has_non_threat_effects = |c: u32, l: &ProbeLog| {
        let s = summarize_log(c, tables, l);
        !s.damages.is_empty()
            || !s.enchant_damages.is_empty()
            || !s.dots.is_empty()
            || !s.heals.is_empty()
            || !s.mana_stamina.is_empty()
            || s.movement_pct.is_some()
            || !s.statuses.is_empty()
            || !s.immunities.is_empty()
            || !s.modifiers.is_empty()
            || s.dispelled
    };
    if log.queried_target_class
        && !has_non_threat_effects(caster, &log)
        && let Some((wiz_caster, wiz_log)) = run_single_probe_with_threat(
            live_world,
            tables,
            scripts,
            snapshot,
            ability,
            override_ability,
            0.0,
            CLASS_WIZARD,
            None,
        )
        && has_non_threat_effects(wiz_caster, &wiz_log)
    {
        return Some((wiz_caster, wiz_log));
    }
    // If the ability queried `GetThreatValueByObjectID` and produced no significant threat delta at 0 baseline (for
    // example Disengage flooring at `1.0` when the caster has `0` threat), re-probe with elevated threat to measure
    // the true threat reduction dynamically without disturbing threat-gain abilities like Taunt (`+1000` at 0).
    let sig_zero: f32 = log.threat_changes.iter().copied().filter(|c| c.abs() >= 2.0).sum();
    if log.queried_threat
        && !log.threat_cleared
        && sig_zero.abs() < 2.0
        && log.threat_delta.abs() < 2.0
        && let Some((_, high_log)) = run_single_probe_with_threat(
            live_world,
            tables,
            scripts,
            snapshot,
            ability,
            override_ability,
            ELEVATED_THREAT,
            0,
            None,
        )
    {
        let sig_high: f32 = high_log.threat_changes.iter().copied().filter(|c| c.abs() >= 2.0).sum();
        if sig_high.abs() >= 2.0 || high_log.threat_delta.abs() >= 2.0 {
            log.threat_changes = high_log.threat_changes;
            log.threat_delta = high_log.threat_delta;
            log.threat_cleared = high_log.threat_cleared;
        }
    }
    // If a class-gated ability/item (e.g. Lyrium Potion checking `CLASS_WIZARD` or Deep Mushroom checking
    // Warrior/Rogue) produced no direct effects for the inspected character's class, retry once as Wizard and
    // Warrior so players still see what the consumable restores when inspecting it in inventory.
    if log.queried_class && !summarize_log(caster, tables, &log).has_gameplay_effects() {
        for alt_class in [CLASS_WIZARD, CLASS_WARRIOR] {
            if alt_class == snapshot.class_id() {
                continue;
            }
            let alt_snapshot = snapshot.with_class(alt_class);
            if let Some((alt_caster, alt_log)) = run_single_probe_with_threat(
                live_world,
                tables,
                scripts,
                &alt_snapshot,
                ability,
                override_ability,
                0.0,
                CLASS_WARRIOR,
                None,
            ) && summarize_log(alt_caster, tables, &alt_log).has_gameplay_effects()
            {
                return Some((alt_caster, alt_log));
            }
        }
    }
    // If an ability/coating (e.g. Soldier's Bane, Elemental Coating, Weak Points) produced no direct effects while
    // inspecting a character holding a non-melee weapon (e.g. a Mage with a Staff or Archer with a Bow), retry once
    // with a fallback melee weapon so melee-gated weapon enchantments and on-hit procs are probed dynamically.
    if !summarize_log(caster, tables, &log).has_gameplay_effects()
        && let Some(melee_snapshot) = snapshot.with_melee_weapon(tables)
        && let Some((melee_caster, melee_log)) = run_single_probe_with_threat(
            live_world,
            tables,
            scripts,
            &melee_snapshot,
            ability,
            override_ability,
            0.0,
            0,
            None,
        )
        && summarize_log(melee_caster, tables, &melee_log).has_gameplay_effects()
    {
        return Some((melee_caster, melee_log));
    }
    Some((caster, log))
}

/// Resolves the chronological `ANIMATION_EVENT_ABILITY_IMPACT` (event id 7) text payloads for `ability`'s
/// `CastAnim` in the animation blend tree matching its `abi_base::conditions` weapon style. Falls back to a single
/// default impact mark when no animation clip or `.evt` track is present.
fn ability_impact_marks(tables: &dyn Data, ability: i32) -> Vec<String> {
    let cast_anim = abi_base::cast_anim(tables, ability).unwrap_or(0);
    if cast_anim <= 0 {
        return vec![String::new()];
    }
    let cond = abi_base::conditions(tables, ability);
    let primary_trees: &[&str] = if cond & 0x40 != 0 {
        &["DW", "combat_humanoid", "humanoid"]
    } else if cond & 0x80 != 0 {
        &["TW", "combat_humanoid", "humanoid"]
    } else if cond & 0x02 != 0 {
        &["WS", "combat_humanoid", "humanoid"]
    } else if cond & 0x04 != 0 {
        &["bow", "cbow", "combat_humanoid", "humanoid"]
    } else {
        &[
            "OW",
            "WS",
            "DW",
            "TW",
            "Staff",
            "bow",
            "cbow",
            "combat_humanoid",
            "humanoid",
        ]
    };
    for tree in primary_trees {
        if let Some(clip) = tables.tree_clip(tree, cast_anim)
            && let Some(marks) = tables.clip_ability_impact_events(&clip)
            && !marks.is_empty()
        {
            return marks;
        }
    }
    vec![String::new()]
}

#[allow(clippy::too_many_arguments)]
fn run_single_probe_with_threat(
    live_world: &World,
    tables: &dyn Data,
    scripts: &mut dyn Scripts,
    snapshot: &CasterSnapshot,
    ability: i32,
    override_ability: Option<(i32, bool)>,
    initial_threat: f32,
    target_class: i32,
    target_override: Option<TargetProbeOverride>,
) -> Option<(u32, ProbeLog)> {
    let raw_script = abi_base::spell_script(tables, ability);
    let stem = script_stem(raw_script.trim());
    if stem.is_empty() || stem.eq_ignore_ascii_case("null_spell") || stem.eq_ignore_ascii_case("talent_null") {
        return None;
    }

    let adapted = snapshot.adapted_for_ability(tables, ability);

    // Place target 15m away for ground/hostile-targeted spherical AoE abilities so friendly-fire AoEs do not hit
    // caster and duplicate damage; place target midway inside the cone for cone spells (`AOE_Type == 2`, where
    // `AOE_Param2` is cone length in meters); keep target at melee range (2m) for self-centered and single-target skills.
    let target_type = abi_base::target_type(tables, ability).unwrap_or(0);
    let is_self_cast = target_type & (TARGET_SELF | TARGET_FRIENDLY) != 0 && target_type & !TARGET_SELF == 0;
    let is_cone = abi_base::aoe_idx(tables, ability) <= 0 && abi_base::aoe_type(tables, ability) == Some(AOE_CONE);
    let is_aoe = abi_base::aoe_type(tables, ability).is_some_and(|t| t > 0) || abi_base::aoe_idx(tables, ability) > 0;
    let target_dist = if is_cone {
        let len = abi_base::aoe_param2(tables, ability);
        if len > 0.0 { (len * 0.5).clamp(2.0, 5.0) } else { 4.0 }
    } else if is_aoe && !is_self_cast {
        15.0
    } else {
        2.0
    };
    let SandboxSetup {
        mut sandbox,
        caster,
        target,
        ally,
        target_pos,
        main_weapon,
        off_weapon,
        dummy_cast_item,
    } = setup_sandbox(live_world, tables, &adapted, target_dist, initial_threat, target_class);

    // Apply explicit caster/target level, rank, and health overrides during secondary target-scaling probe passes.
    if let Some(ov) = target_override {
        sandbox.store_property(caster, LEVEL, BASE, ov.caster_level);
        sandbox.store_property(caster, LEVEL, MODIFIER, 0.0);
        sandbox.store_property(target, LEVEL, BASE, ov.target_level);
        sandbox.store_property(target, LEVEL, MODIFIER, 0.0);
        sandbox.store_property(target, HEALTH, BASE, ov.target_health);
        sandbox.store_property(target, HEALTH, MODIFIER, 0.0);
        sandbox.store_property(target, HEALTH, CURRENT, ov.target_health);
        if let Some(c) = sandbox.creature_mut(target) {
            c.profile.rank = ov.target_rank;
        }
    }

    let log = Arc::new(Mutex::new(ProbeLog::default()));
    let in_on_hit = Arc::new(AtomicBool::new(false));
    let interceptor = Arc::new(ProbeInterceptor {
        caster,
        target,
        override_ability,
        force_modal_inactive: abi_base::use_type(tables, ability) == Some(USE_TYPE_SUSTAINED),
        random_float_override: target_override.and_then(|ov| ov.random_float),
        in_on_hit: Arc::clone(&in_on_hit),
        log: Arc::clone(&log),
    });
    sandbox
        .mod_hooks_mut()
        .add_script_interceptor_keyed("detailed_stats_probe", 0, interceptor);

    let cast_target = if is_self_cast {
        caster
    } else if target_type & TARGET_GROUND != 0 && target_type & TARGET_HOSTILE == 0 {
        OBJECT_INVALID
    } else {
        target
    };
    let at = if cast_target == caster { Vec3::ZERO } else { target_pos };

    // Route through `engineevents.gda` row 31 (`EVENT_TYPE_ABILITY_CAST_IMPACT`, e.g. `eventmanager` under Dain's
    // Fixes) -> `ability_core` when present so both vanilla and modded event-manager hooks execute; fall back to
    // calling `stem` directly for standalone synthetic test scripts.
    let engine_entry = events::event_script(&sandbox, tables, caster, ability_cast_impact::KIND, Some(ABILITY_CORE));
    let entry_script = if !engine_entry.is_empty() && scripts.load(&engine_entry).is_some() {
        engine_entry
    } else if scripts.load(ABILITY_CORE).is_some() {
        ABILITY_CORE.to_owned()
    } else {
        stem.to_owned()
    };

    // Deliver each animation impact event sequentially with 1-based hit index (`CastRecord::RESET.hits = 1`),
    // matching DAO's real multi-hit playback (Sunder Armor 2 hits, Riposte 2 hits, Shield Pummel / Overpower 3 hits,
    // Assault / Punisher / Flurry 4 hits) so sequential state (like Riposte's Hit 1 Stun -> Hit 2 Crit) executes.
    let marks = ability_impact_marks(tables, ability);
    for (idx, text) in marks.iter().enumerate() {
        let hit = (idx as i32) + 1;
        if let Ok(mut l) = log.lock() {
            l.current_hit = hit;
        }
        let not_left = ability_cast_impact::not_left(text).or(Some(1));
        let cast_item = if abi_base::ability_type(tables, ability) == Some(4) {
            dummy_cast_item
        } else {
            OBJECT_INVALID
        };
        let event = ability_cast_impact::animation(
            Cast {
                caster,
                item: cast_item,
                target: cast_target,
                ability,
                result: COMBAT_RESULT_HIT,
                at,
            },
            hit,
            not_left,
        );
        {
            let mut game = Game::new(&mut sandbox, tables, Some(scripts));
            let _ = deliver_named(&mut game, caster, event, &entry_script);
        }
        // Drain immediate follow-up events (e.g., SignalEvent from ability_core -> SpellScript or APPLY_EFFECT).
        for _ in 0..8 {
            let drained = events::dispatch(&mut sandbox, scripts, tables);
            if drained.ran.is_empty() {
                break;
            }
        }
    }

    // If the ability applied any on-hit weapon enchantment (`TYPE_ENCHANTMENT` with `itemprps.IPType == 2`, e.g.
    // Soldier's Bane, Magebane, Dispel/Elemental Coating, Crow Poison), fire a synthetic `EVENT_TYPE_ITEM_ONHIT`
    // through `engineevents.gda` row 65 (`rules_core` in vanilla, `iohmanager` under Dain's Fixes) so the true
    // on-hit behavior (damage, mana/stamina gain vs. drain, dispel, stun) is observed live. Retry once against a
    // Wizard target if the default Warrior target produced nothing (for mage-only procs like Magebane).
    let mut on_hit_props: Vec<(i32, i32)> = log.lock().map_or_default(|l| {
        l.applied
            .iter()
            .filter(|c| c.effect.kind == TYPE_ENCHANTMENT)
            .filter_map(|c| {
                let ip = c.effect.script.ints().first().copied().unwrap_or(0);
                let power = c.effect.script.ints().get(1).copied().unwrap_or(0);
                (ip > 0 && power > 0 && itemprps::ip_type(tables, ip) == IP_ON_HIT).then_some((ip, power))
            })
            .collect()
    });
    if let Some(item_data) = sandbox.item(main_weapon) {
        for (&ip, &power) in item_data.props.properties.iter().zip(item_data.props.powers.iter()) {
            if ip > 0 && power > 0 && itemprps::ip_type(tables, ip) == IP_ON_HIT && !on_hit_props.contains(&(ip, power))
            {
                on_hit_props.push((ip, power));
            }
        }
    }
    in_on_hit.store(true, Ordering::Relaxed);
    for (ip, power) in on_hit_props {
        let count_before = log.lock().map_or((0, 0, false), |l| {
            (l.applied.len(), l.direct_mana_stamina.len(), l.dispelled)
        });
        for target_class in [CLASS_WARRIOR, CLASS_WIZARD] {
            sandbox.store_property(target, PROP_CLASS, BASE, target_class as f32);
            let ev = item_onhit::build_on_hit(caster, main_weapon, ip, power, target);
            sandbox.add_event_now_by(main_weapon, main_weapon, ev);
            for _ in 0..8 {
                let drained = events::dispatch(&mut sandbox, scripts, tables);
                if drained.ran.is_empty() {
                    break;
                }
            }
            let count_after = log.lock().map_or((0, 0, false), |l| {
                (l.applied.len(), l.direct_mana_stamina.len(), l.dispelled)
            });
            if count_after != count_before {
                break;
            }
        }
        sandbox.store_property(target, PROP_CLASS, BASE, CLASS_WARRIOR as f32);
    }
    in_on_hit.store(false, Ordering::Relaxed);

    // Advance the sandbox clock briefly so short-delay AoE individual-impact events (`SetIndividualImpactAOEEvent`,
    // e.g. Fireball / Cone of Cold / Mind Blast) become due and execute.
    sandbox.advance_clock(2.0);
    for _ in 0..8 {
        let drained = events::dispatch(&mut sandbox, scripts, tables);
        if drained.ran.is_empty() {
            break;
        }
    }

    // If the ability spawned a persistent AreaOfEffect (e.g. Tempest, Blizzard, Inferno, Cleansing Aura), pulse its
    // first heartbeat (and advance the clock briefly so delayed heartbeat damage/ticks execute). Only fall back to
    // synthetic ENTER when neither spawn nor heartbeat applied effects to `target`, preventing double-application of
    // enter-time buffs/debuffs (like Blizzard's +50% Fire resistance / +10 Defense).
    let aoe_ids: Vec<u32> = sandbox
        .objects()
        .filter(|o| o.kind == ObjectType::AreaOfEffect)
        .map(|o| o.id)
        .collect();
    let spawned_aoe = !aoe_ids.is_empty();
    for aoe_id in aoe_ids {
        let had_target_effects = log.lock().is_ok_and(|l| {
            l.applied
                .iter()
                .any(|c| c.target == target && c.effect.kind != TYPE_AOE && c.effect.kind != 4)
        });
        // Ensure the temporary AoE survives its first update even when `duration_ms` has not been populated yet,
        // so Tick 0 can schedule and deliver Tick 1 (e.g. Blizzard's Cold DoT pulse at +2.05s).
        if let Some(a) = sandbox.aoe_mut(aoe_id)
            && a.duration_ms == 0
        {
            a.duration_ms = 30_000;
        }
        let before = log.lock().map_or(0, |l| l.applied.len());
        {
            let mut game = Game::new(&mut sandbox, tables, Some(scripts));
            // `update_area_of_effect` places attached AoEs (e.g. Cleansing Aura) at their owner and runs
            // `EVENT_TYPE_AOE_HEARTBEAT` (`heartbeat::first_update`).
            let _ = crate::game::combat::aoe::update_area_of_effect(&mut game, aoe_id, 0.0);
        }
        for _ in 0..4 {
            let drained = events::dispatch(&mut sandbox, scripts, tables);
            if drained.ran.is_empty() {
                break;
            }
        }
        // `advance_clock` sets absolute elapsed seconds (currently 2.0s), so advance to 5.0s (+3.0s) so delayed
        // AoE Tick 1 heartbeats (like Blizzard's +2.05s Cold DoT pulse) execute and get captured.
        let after_tick0 = log.lock().map_or(0, |l| l.applied.len());
        if after_tick0 == before {
            sandbox.advance_clock(5.0);
            for _ in 0..4 {
                let drained = events::dispatch(&mut sandbox, scripts, tables);
                if drained.ran.is_empty() {
                    break;
                }
            }
        }
        // Probe `ENTER` for hostile `target` and friendly `ally` (for self-centered/dual-sided auras like Stone Aura,
        // or friendly-only ground AoEs like Glyph of Warding / Spellbloom) when spawn/heartbeat did not already apply
        // effects to them; fall back to `caster` if neither `target` nor `ally` received anything.
        let has_non_aoe_on = |who: u32| {
            log.lock().is_ok_and(|l| {
                l.applied
                    .iter()
                    .any(|c| c.target == who && c.effect.kind != TYPE_AOE && c.effect.kind != 4)
            })
        };
        let deliver_enter = |sandbox: &mut World, scripts: &mut dyn Scripts, entrant: u32| {
            let enter_ev = region::region(region::ENTER, caster, entrant, ability, aoe_id);
            {
                let mut game = Game::new(sandbox, tables, Some(scripts));
                let _ = crate::scripting::delivery::run_on_object(&mut game, aoe_id, enter_ev);
            }
            for _ in 0..4 {
                let drained = events::dispatch(sandbox, scripts, tables);
                if drained.ran.is_empty() {
                    break;
                }
            }
        };
        let after = log.lock().map_or(0, |l| l.applied.len());
        if after == before && !had_target_effects {
            deliver_enter(&mut sandbox, scripts, target);
        }
        let target_got_effects = has_non_aoe_on(target);
        let ally_got_effects = has_non_aoe_on(ally);
        if !ally_got_effects && (is_self_cast || !target_got_effects) {
            deliver_enter(&mut sandbox, scripts, ally);
        }
        if !target_got_effects && !has_non_aoe_on(ally) {
            deliver_enter(&mut sandbox, scripts, caster);
        }
    }

    let threat_delta = sandbox
        .creature(target)
        .map_or(0.0, |c| c.combat.threat().hatred_of(caster) - initial_threat);
    let mut captured = log.lock().ok().map(|mut l| std::mem::take(&mut *l))?;
    captured.threat_delta = threat_delta;
    captured.caster_class = adapted.class_id();
    captured.spawned_aoe = spawned_aoe;
    captured.ally = ally;
    captured.main_weapon = main_weapon;
    captured.off_weapon = off_weapon;
    Some((caster, captured))
}

/// Summarizes captured effects from one sandbox probe into damage, enchantment, heal, DoT, status, modifier, threat,
/// and AoE records.
fn summarize_log(caster: u32, tables: &dyn Data, log: &ProbeLog) -> ProbedAbility {
    // Prefer explicit `UpdateThreatTable` calls of magnitude >= 2 (filtering out DAO's generic +1 hostile-ability
    // ping so Disengage shows exact `-100` instead of `-99` and non-threat spells don't print `+1`).
    let significant_threat: f32 = log.threat_changes.iter().copied().filter(|c| c.abs() >= 2.0).sum();
    let threat_flat = if log.threat_cleared {
        None
    } else if significant_threat.abs() >= 2.0 {
        Some(significant_threat)
    } else if log.threat_delta.abs() >= 2.0 {
        Some(log.threat_delta)
    } else {
        None
    };
    let mut out = ProbedAbility {
        threat_flat,
        threat_cleared: log.threat_cleared,
        dispelled: log.dispelled,
        spawned_aoe: log.spawned_aoe,
        ..ProbedAbility::default()
    };

    let mut raw_modifiers: Vec<(i32, ProbedModifier)> = Vec::new();
    for cap in &log.applied {
        let role = if cap.target == caster {
            ProbeTarget::Self_
        } else if log.ally != OBJECT_INVALID && cap.target == log.ally {
            ProbeTarget::Ally
        } else {
            ProbeTarget::Enemy
        };
        let on_self = role == ProbeTarget::Self_;
        let dur = (cap.duration_type == DURATION_TEMPORARY && cap.duration_secs > 0.0).then_some(cap.duration_secs);
        match cap.effect.kind {
            TYPE_DAMAGE if role != ProbeTarget::Ally => {
                let amount = cap.effect.script.floats().first().copied().unwrap_or(0.0);
                let damage_type = cap.effect.script.ints().first().copied().unwrap_or(0);
                if amount.abs() >= EPSILON {
                    out.damages.push(ProbedDamage {
                        amount,
                        damage_type,
                        hand: DamageHand::Any,
                    });
                }
            }
            TYPE_IMPACT => {
                let amount = cap.effect.script.floats().first().copied().unwrap_or(0.0);
                let damage_type = cap.effect.script.ints().get(2).copied().unwrap_or(1);
                let weapon = cap.effect.script.objects().first().copied().unwrap_or(OBJECT_INVALID);
                let hand = if weapon != OBJECT_INVALID && weapon == log.main_weapon {
                    DamageHand::Main
                } else if weapon != OBJECT_INVALID && log.off_weapon == Some(weapon) {
                    DamageHand::Off
                } else {
                    DamageHand::Any
                };
                if amount.abs() >= EPSILON {
                    out.damages.push(ProbedDamage {
                        amount,
                        damage_type,
                        hand,
                    });
                }
            }
            TYPE_DOT => {
                let amount = cap.effect.script.floats().first().copied().unwrap_or(0.0);
                // DAO's `EffectDamageOverTime` stores `damage_type` in script int 1 (`ints[0]` is unused/0).
                let damage_type = cap
                    .effect
                    .script
                    .ints()
                    .get(1)
                    .copied()
                    .filter(|&dt| dt > 0)
                    .or_else(|| cap.effect.script.ints().first().copied())
                    .unwrap_or(0);
                if amount.abs() >= EPSILON {
                    out.dots.push(ProbedDot {
                        amount,
                        damage_type,
                        duration_secs: dur,
                    });
                }
            }
            TYPE_HEAL => {
                let amount = cap.effect.script.floats().first().copied().unwrap_or(0.0);
                if amount.abs() >= EPSILON {
                    out.heals.push(amount);
                }
            }
            TYPE_MODIFY_MANA_STAMINA => {
                let amount = cap.effect.script.floats().first().copied().unwrap_or(0.0);
                if amount.abs() >= EPSILON {
                    let label = match log.caster_class {
                        CLASS_WIZARD => "Mana",
                        1 | 3 => "Stamina",
                        _ => "Mana / Stamina",
                    };
                    if let Some(existing) = out
                        .mana_stamina
                        .iter_mut()
                        .find(|m| m.on_self == on_self && m.label == label)
                    {
                        existing.amount += amount;
                    } else {
                        out.mana_stamina.push(ProbedManaStamina { on_self, amount, label });
                    }
                }
            }
            TYPE_ENCHANTMENT => {
                let item_prop = cap.effect.script.ints().first().copied().unwrap_or(0);
                let power = cap.effect.script.ints().get(1).copied().unwrap_or(0);
                if item_prop > 0 && power > 0 {
                    let eff_kind = itemprps::effect(tables, item_prop);
                    let scaling = itemprps::scaling_vector(tables, item_prop);
                    let mut float0 = itemprps::float0(tables, item_prop);
                    if scaling.eq_ignore_ascii_case("float0") {
                        float0 *= power as f32;
                    }
                    let int0 = itemprps::int0(tables, item_prop);
                    if eff_kind == TYPE_DAMAGE && float0.abs() >= EPSILON {
                        out.enchant_damages.push(ProbedEnchantDamage {
                            amount: float0,
                            damage_type: int0,
                            duration_secs: dur,
                        });
                    } else if eff_kind == TYPE_MODIFY_PROPERTY && int0 > 0 && float0.abs() >= EPSILON {
                        raw_modifiers.push((
                            cap.hit_index,
                            ProbedModifier {
                                target: ProbeTarget::Self_,
                                property: int0,
                                amount: float0,
                                duration_secs: dur,
                            },
                        ));
                    }
                }
            }
            TYPE_MOVEMENT_RATE | TYPE_MOVEMENT_RATE_DEBUFF => {
                // Native movement-rate effects carry their multiplier in engine float 1 (`totals.rs:multiplier`),
                // falling back to script float 0 for synthetic test fixtures.
                let mult = cap
                    .effect
                    .engine
                    .floats()
                    .get(1)
                    .copied()
                    .or_else(|| cap.effect.script.floats().first().copied())
                    .unwrap_or(1.0);
                let pct = (mult - 1.0) * 100.0;
                if pct.abs() >= 0.5 {
                    out.movement_pct = Some((pct, dur));
                    if !out
                        .movement_pcts
                        .iter()
                        .any(|m| m.target == role && (m.pct - pct).abs() < 0.05 && m.duration_secs == dur)
                    {
                        out.movement_pcts.push(ProbedMovement {
                            target: role,
                            pct,
                            duration_secs: dur,
                        });
                    }
                }
            }
            TYPE_MODIFY_PROPERTY | TYPE_DECREASE_PROPERTY => {
                for slot in 0..3 {
                    let prop = cap.effect.script.ints().get(slot).copied().unwrap_or(0);
                    if slot > 0 && prop == 0 {
                        break;
                    }
                    let amount = cap.effect.script.floats().get(slot).copied().unwrap_or(0.0);
                    if amount.abs() < EPSILON {
                        continue;
                    }
                    if prop == ALL_ATTRIBUTES {
                        for attr in 1..=6 {
                            raw_modifiers.push((
                                cap.hit_index,
                                ProbedModifier {
                                    target: role,
                                    property: attr,
                                    amount,
                                    duration_secs: dur,
                                },
                            ));
                        }
                    } else if prop > 0 {
                        raw_modifiers.push((
                            cap.hit_index,
                            ProbedModifier {
                                target: role,
                                property: prop,
                                amount,
                                duration_secs: dur,
                            },
                        ));
                    }
                }
            }
            TYPE_AOE if cap.duration_secs > 0.0 => {
                out.aoe_duration_secs = Some(cap.duration_secs);
            }
            kind if role != ProbeTarget::Ally => {
                if let Some(name) = crowd_control_label(kind)
                    && !out.statuses.iter().any(|s| s.name == name)
                {
                    out.statuses.push(ProbedStatus {
                        name,
                        duration_secs: dur,
                    });
                } else if let Some(name) = immunity_label(kind)
                    && !out.immunities.iter().any(|i| i.name == name)
                {
                    out.immunities.push(ProbedImmunity {
                        name,
                        duration_secs: dur,
                    });
                }
            }
            _ => {}
        }
    }

    // Fallback for scripts (e.g. `rules_core` / modded `iohmanager` / `spell_mana_cleanse`) that mutate
    // `MANA_STAMINA` directly via `UpdateCreatureProperty` without a `TYPE_MODIFY_MANA_STAMINA` effect.
    for &(on_self, amount) in &log.direct_mana_stamina {
        if !out.mana_stamina.iter().any(|m| m.on_self == on_self) {
            let label = match log.caster_class {
                CLASS_WIZARD => "Mana",
                1 | 3 => "Stamina",
                _ => "Mana / Stamina",
            };
            out.mana_stamina.push(ProbedManaStamina { on_self, amount, label });
        }
    }

    // Coalesce modifiers affecting the same `(on_self, property, duration)` within the same hit (e.g. Shield Defense +
    // Shield Expertise adding Defense, or Shield Balance cancelling -5 Attack), while deduplicating identical
    // non-stacking debuffs re-applied across later hits of a multi-hit talent (e.g. Punisher re-applying Attack -10 /
    // Defense -10 on every strike).
    let same_dur = |a: Option<f32>, b: Option<f32>| match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => (x - y).abs() < 0.05,
        _ => false,
    };
    let mut per_hit: BTreeMap<i32, Vec<ProbedModifier>> = BTreeMap::new();
    for (hit, m) in raw_modifiers {
        let bucket = per_hit.entry(hit).or_default();
        if let Some(existing) = bucket
            .iter_mut()
            .find(|e| e.target == m.target && e.property == m.property && same_dur(e.duration_secs, m.duration_secs))
        {
            existing.amount += m.amount;
        } else {
            bucket.push(m);
        }
    }
    let mut merged: Vec<ProbedModifier> = Vec::new();
    for (_, bucket) in per_hit {
        for m in bucket {
            if !merged.iter().any(|e| {
                e.target == m.target
                    && e.property == m.property
                    && same_dur(e.duration_secs, m.duration_secs)
                    && (e.amount - m.amount).abs() < EPSILON
            }) {
                merged.push(m);
            }
        }
    }
    merged.retain(|m| m.amount.abs() >= EPSILON);
    out.modifiers = merged;

    out
}

fn crowd_control_label(kind: i32) -> Option<&'static str> {
    match kind {
        TYPE_PARALYZE => Some("Paralyze"),
        TYPE_ROOT => Some("Root"),
        TYPE_KNOCKDOWN => Some("Knockdown"),
        TYPE_DAZE => Some("Disorient"),
        TYPE_STUN => Some("Stun"),
        TYPE_SLEEP => Some("Sleep"),
        TYPE_CHARM => Some("Charm"),
        TYPE_FEAR => Some("Fear"),
        TYPE_PETRIFY => Some("Petrify"),
        _ => None,
    }
}

pub(super) fn immunity_label(kind: i32) -> Option<&'static str> {
    match kind {
        TYPE_FLANK_IMMUNITY => Some("Flanking"),
        TYPE_SPELL_WARD => Some("Spells"),
        TYPE_DAMAGE_WARD => Some("Damage"),
        _ => None,
    }
}

/// Aggregates modifier totals by property ID for clean flip-and-diff comparisons.
fn modifier_totals(mods: &[ProbedModifier]) -> BTreeMap<i32, f32> {
    let mut map = BTreeMap::new();
    for m in mods {
        *map.entry(m.property).or_insert(0.0) += m.amount;
    }
    map
}

fn total_damage(damages: &[ProbedDamage]) -> Option<(i32, f32)> {
    let first_type = damages.first()?.damage_type;
    let sum: f32 = damages.iter().map(|d| d.amount).sum();
    (sum.abs() >= EPSILON).then_some((first_type, sum))
}

/// Automatically probes target level-difference and rank scaling for any ability whose script reads `target`'s
/// `LEVEL` and deals damage. Returns `None` if damage does not vary with target level (e.g. scripts that only read
/// level for resistance checks).
fn probe_target_scaling(
    live_world: &World,
    tables: &dyn Data,
    scripts: &mut dyn Scripts,
    snapshot: &CasterSnapshot,
    ability: i32,
    raw_dmg: f32,
) -> Option<ProbedTargetScaling> {
    let caster_lvl = snapshot
        .properties
        .iter()
        .find(|(p, _, _)| *p == LEVEL)
        .map_or(1.0, |(_, b, m)| (b + m).max(1.0));
    let ref_caster_lvl = caster_lvl.max(10.0);
    let probe_hp = (raw_dmg + 2000.0).max(5000.0);
    let sample_at = |scripts: &mut dyn Scripts, caster_l: f32, target_l: f32, rank: i32, rng: f32| -> Option<f32> {
        let ov = TargetProbeOverride {
            caster_level: caster_l,
            target_level: target_l,
            target_rank: rank,
            target_health: probe_hp,
            random_float: Some(rng),
        };
        let (c, l) =
            run_single_probe_with_threat(live_world, tables, scripts, snapshot, ability, None, 0.0, 0, Some(ov))?;
        summarize_log(c, tables, &l).damages.first().map(|d| d.amount)
    };

    let higher_level_damage = sample_at(scripts, caster_lvl, caster_lvl + 1.0, 2, 0.5)?;
    let ref_base_mid = if (ref_caster_lvl - caster_lvl).abs() < EPSILON {
        higher_level_damage
    } else {
        sample_at(scripts, ref_caster_lvl, ref_caster_lvl + 1.0, 2, 0.5).unwrap_or(higher_level_damage)
    };

    // Fast exit: if neither diff = 0, diff = +1, nor diff = +3 changes Normal-target damage, the script only read
    // target level for a non-damage check (e.g. resistance) and does not have target-level damage scaling.
    let probe_n0 = sample_at(scripts, ref_caster_lvl, ref_caster_lvl, 2, 0.5)?;
    let probe_n1 = sample_at(scripts, ref_caster_lvl, ref_caster_lvl - 1.0, 2, 0.5)?;
    let probe_n3 = sample_at(scripts, ref_caster_lvl, ref_caster_lvl - 3.0, 2, 0.5)?;
    if (probe_n0 - ref_base_mid).abs() < 1.0
        && (probe_n1 - ref_base_mid).abs() < 1.0
        && (probe_n3 - ref_base_mid).abs() < 1.0
    {
        return None;
    }

    let ref_base_min = sample_at(scripts, ref_caster_lvl, ref_caster_lvl + 1.0, 2, 0.0).unwrap_or(ref_base_mid);
    let is_ik = |dmg: f32, base: f32| (dmg - (probe_hp + 1.0)).abs() <= 2.0 && dmg > base + 500.0;

    // Sample `r = 0.0` (minimum roll) and `r = 0.5` (midpoint roll, safely avoiding 1.0 to-hit misses) and
    // extrapolate the linear range upper bound `hi = lo + 2 * (mid - lo)`.
    let sample_rank = |scripts: &mut dyn Scripts, rank: i32| -> RankLevelProfile {
        let mut diffs = [LevelDiffOutcome::None; 5];
        for (d, slot) in diffs.iter_mut().enumerate() {
            let target_l = ref_caster_lvl - d as f32;
            let Some(dmg_lo) = sample_at(scripts, ref_caster_lvl, target_l, rank, 0.0) else {
                continue;
            };
            if is_ik(dmg_lo, ref_base_min) {
                *slot = LevelDiffOutcome::InstantKill;
                continue;
            }
            let dmg_mid = sample_at(scripts, ref_caster_lvl, target_l, rank, 0.5).unwrap_or(dmg_lo);
            let lo = (dmg_lo - ref_base_min).max(0.0);
            let mid = (dmg_mid - ref_base_mid).max(lo);
            let hi = (lo + 2.0 * (mid - lo)).max(lo);
            if hi >= 0.05 {
                *slot = LevelDiffOutcome::Bonus(lo, hi);
            }
        }
        RankLevelProfile { diffs }
    };

    let normal = sample_rank(scripts, 2);
    let boss = sample_rank(scripts, 4);
    let elite_boss = sample_rank(scripts, 5);

    Some(ProbedTargetScaling {
        higher_level_damage,
        normal,
        boss,
        elite_boss,
    })
}

/// Convenience wrapper for probing `ability` on a live `creature` from `world`.
pub fn probe_for_creature(
    world: &World,
    tables: &dyn Data,
    scripts: &mut dyn Scripts,
    creature: Option<u32>,
    ability: i32,
) -> Option<ProbedAbility> {
    let snapshot = CasterSnapshot::from_world(world, creature);
    probe_ability(world, tables, scripts, &snapshot, ability)
}

pub(crate) fn probe_ability(
    live_world: &World,
    tables: &dyn Data,
    scripts: &mut dyn Scripts,
    snapshot: &CasterSnapshot,
    ability: i32,
) -> Option<ProbedAbility> {
    let (caster, base_log) = run_single_probe(live_world, tables, scripts, snapshot, ability, None)?;
    let mut probed = summarize_log(caster, tables, &base_log);

    // Whenever a script reads `target`'s `LEVEL` and deals damage, automatically probe target level-difference and
    // rank scaling (so level-advantage bonuses and instant-kill thresholds are discovered dynamically without any
    // ability-specific probing rules, and `probed.damages[0]` reports the clean level-neutral base hit).
    if base_log.queried_target_level
        && let Some(raw_dmg) = probed.damages.first().map(|d| d.amount)
        && let Some(scaling) = probe_target_scaling(live_world, tables, scripts, snapshot, ability, raw_dmg)
    {
        if (scaling.higher_level_damage - raw_dmg).abs() >= EPSILON
            && scaling.higher_level_damage > EPSILON
            && let Some(first) = probed.damages.first_mut()
        {
            first.amount = scaling.higher_level_damage;
        }
        probed.target_scaling = Some(scaling);
    }

    // Flip-and-diff each `HasAbility(caster, passive)` predicate queried by the script.
    for &passive in base_log.queried_abilities.iter().take(MAX_SYNERGY_FLIPS) {
        if passive == ability {
            continue;
        }
        let has_now = snapshot.has_ability(passive);
        let Some((flip_caster, flip_log)) = run_single_probe(
            live_world,
            tables,
            scripts,
            snapshot,
            ability,
            Some((passive, !has_now)),
        ) else {
            continue;
        };
        let flip = summarize_log(flip_caster, tables, &flip_log);

        // Compute `enabled - disabled` regardless of whether the caster currently holds `passive`.
        let (with_mods, without_mods) = if has_now {
            (modifier_totals(&probed.modifiers), modifier_totals(&flip.modifiers))
        } else {
            (modifier_totals(&flip.modifiers), modifier_totals(&probed.modifiers))
        };
        let mut modifier_deltas = Vec::new();
        let mut all_props: Vec<i32> = with_mods.keys().chain(without_mods.keys()).copied().collect();
        all_props.sort_unstable();
        all_props.dedup();
        for prop in all_props {
            let delta = with_mods.get(&prop).copied().unwrap_or(0.0) - without_mods.get(&prop).copied().unwrap_or(0.0);
            if delta.abs() >= EPSILON {
                modifier_deltas.push((prop, delta));
            }
        }

        let (with_dmg, without_dmg) = if has_now {
            (total_damage(&probed.damages), total_damage(&flip.damages))
        } else {
            (total_damage(&flip.damages), total_damage(&probed.damages))
        };
        let damage_delta = match (with_dmg, without_dmg) {
            (Some((dt, a)), Some((_, b))) if (a - b).abs() >= EPSILON => Some((dt, a - b)),
            (Some((dt, a)), None) if a.abs() >= EPSILON => Some((dt, a)),
            _ => None,
        };

        let (with_statuses, without_statuses) = if has_now {
            (&probed.statuses, &flip.statuses)
        } else {
            (&flip.statuses, &probed.statuses)
        };
        let added_statuses: Vec<ProbedStatus> = with_statuses
            .iter()
            .filter(|s| !without_statuses.iter().any(|o| o.name == s.name))
            .cloned()
            .collect();

        let (with_immunities, without_immunities) = if has_now {
            (&probed.immunities, &flip.immunities)
        } else {
            (&flip.immunities, &probed.immunities)
        };
        let added_immunities: Vec<ProbedImmunity> = with_immunities
            .iter()
            .filter(|i| !without_immunities.iter().any(|o| o.name == i.name))
            .cloned()
            .collect();

        let (with_threat, without_threat) = if has_now {
            (probed.threat_flat.unwrap_or(0.0), flip.threat_flat.unwrap_or(0.0))
        } else {
            (flip.threat_flat.unwrap_or(0.0), probed.threat_flat.unwrap_or(0.0))
        };
        let threat_diff = with_threat - without_threat;
        let threat_delta = (threat_diff.abs() >= 2.0).then_some(threat_diff);

        if !modifier_deltas.is_empty()
            || damage_delta.is_some()
            || !added_statuses.is_empty()
            || !added_immunities.is_empty()
            || threat_delta.is_some()
        {
            probed.synergies.push(SynergyDelta {
                passive_ability: passive,
                modifier_deltas,
                damage_delta,
                added_statuses,
                added_immunities,
                threat_delta,
            });
        }
    }

    if !probed.has_direct_effects() && probed.synergies.is_empty() {
        return None;
    }

    Some(probed)
}

/// Probes a passive upgrade talent (which has no `SpellScript` of its own) by walking its `PrereqAbility` chain to a
/// castable parent ability and diffing `with` vs `without` `ability` when the parent script queries `HasAbility`.
pub(crate) fn probe_passive_upgrade(
    live_world: &World,
    tables: &dyn Data,
    scripts: &mut dyn Scripts,
    snapshot: &CasterSnapshot,
    ability: i32,
) -> Option<ProbedAbility> {
    let mut cur = abi_base::prereq_ability(tables, ability);
    let mut parent = 0;
    for _ in 0..4 {
        if cur <= 0 || cur == ability {
            break;
        }
        let raw = abi_base::spell_script(tables, cur);
        let s = script_stem(raw.trim());
        if !s.is_empty() && !s.eq_ignore_ascii_case("null_spell") && !s.eq_ignore_ascii_case("talent_null") {
            parent = cur;
            break;
        }
        cur = abi_base::prereq_ability(tables, cur);
    }
    if parent <= 0 {
        return None;
    }

    let (with_caster, with_log) =
        run_single_probe(live_world, tables, scripts, snapshot, parent, Some((ability, true)))?;
    if !with_log.queried_abilities.contains(&ability) {
        return None;
    }
    let (without_caster, without_log) =
        run_single_probe(live_world, tables, scripts, snapshot, parent, Some((ability, false)))?;
    let with_s = summarize_log(with_caster, tables, &with_log);
    let without_s = summarize_log(without_caster, tables, &without_log);

    let mut with_map: BTreeMap<(ProbeTarget, i32), (f32, Option<f32>)> = BTreeMap::new();
    for m in &with_s.modifiers {
        let entry = with_map.entry((m.target, m.property)).or_insert((0.0, m.duration_secs));
        entry.0 += m.amount;
    }
    let mut without_map: BTreeMap<(ProbeTarget, i32), f32> = BTreeMap::new();
    for m in &without_s.modifiers {
        *without_map.entry((m.target, m.property)).or_insert(0.0) += m.amount;
    }

    let mut out = ProbedAbility::default();
    let mut keys: Vec<(ProbeTarget, i32)> = with_map.keys().chain(without_map.keys()).copied().collect();
    keys.sort_unstable();
    keys.dedup();
    for (target, property) in keys {
        let (w_amt, dur) = with_map.get(&(target, property)).copied().unwrap_or((0.0, None));
        let wo_amt = without_map.get(&(target, property)).copied().unwrap_or(0.0);
        let delta = w_amt - wo_amt;
        if delta.abs() >= EPSILON {
            out.modifiers.push(ProbedModifier {
                target,
                property,
                amount: delta,
                duration_secs: dur,
            });
        }
    }
    for mv in &with_s.movement_pcts {
        let already = without_s
            .movement_pcts
            .iter()
            .any(|o| o.target == mv.target && (o.pct - mv.pct).abs() < 0.05);
        if !already {
            if out.movement_pct.is_none() {
                out.movement_pct = Some((mv.pct, mv.duration_secs));
            }
            out.movement_pcts.push(mv.clone());
        }
    }
    for st in &with_s.statuses {
        if !without_s.statuses.iter().any(|o| o.name == st.name) {
            out.statuses.push(st.clone());
        }
    }
    for imm in &with_s.immunities {
        if !without_s.immunities.iter().any(|o| o.name == imm.name) {
            out.immunities.push(imm.clone());
        }
    }
    if let (Some(a), b) = (with_s.threat_flat, without_s.threat_flat.unwrap_or(0.0))
        && (a - b).abs() >= 2.0
    {
        out.threat_flat = Some(a - b);
    }

    out.has_direct_effects().then_some(out)
}

/// Summarizes live active `EffectData` instances currently on `creature` whose `effect.ability` matches one of
/// `abilities`. Used for portrait and character-sheet status icon tooltips (such as `Item Set Bonus`, active buffs,
/// debuffs, potions, poisons, and ally-cast auras) so the tooltip reports the exact active stats on that character.
pub(crate) fn summarize_live_effects(
    world: &World,
    tables: &dyn Data,
    creature: u32,
    abilities: &[i32],
) -> Option<ProbedAbility> {
    let effects = world.effects(creature)?;
    let caster_class = world
        .properties(creature)
        .map_or(0, |p| p.total(PROP_CLASS).round() as i32);
    let mut log = ProbeLog {
        caster_class,
        ..ProbeLog::default()
    };
    let mut timed_sentinel_secs: Option<f32> = None;
    for eff in effects.valid() {
        if eff.ability == 0 || !abilities.contains(&eff.ability) {
            continue;
        }
        let duration_secs = eff
            .remaining_ms()
            .filter(|&ms| ms > 0)
            .map_or(0.0, |ms| (ms as f32 / 1000.0).ceil());
        // Skip instant one-shot effects (`Heal`, `ModifyManaStamina`, `Damage`, `Impact`) that modal abilities like
        // Vessel of the Spirit bundle into their effect array — they already resolved on cast and are not ongoing buffs.
        if matches!(
            eff.kind,
            TYPE_HEAL | TYPE_MODIFY_MANA_STAMINA | TYPE_DAMAGE | TYPE_IMPACT
        ) {
            continue;
        }
        if duration_secs > 0.0 {
            timed_sentinel_secs = Some(timed_sentinel_secs.map_or(duration_secs, |cur| cur.max(duration_secs)));
        }
        log.applied.push(CapturedEffect {
            hit_index: 1,
            target: creature,
            duration_type: eff.duration_type,
            duration_secs,
            effect: eff.clone(),
        });
    }
    if log.applied.is_empty() {
        return None;
    }
    let mut probed = summarize_log(creature, tables, &log);
    if !probed.has_direct_effects() {
        return None;
    }
    // Propagate remaining time from timed sentinel effects (e.g. Vessel of the Spirit's 60s `EFFECT_TYPE_WYNNE_REMOVAL`)
    // when the ability's ongoing modifiers themselves are modal/indefinite.
    let has_any_dur = probed.aoe_duration_secs.is_some()
        || probed.modifiers.iter().any(|m| m.duration_secs.is_some())
        || probed.immunities.iter().any(|i| i.duration_secs.is_some())
        || probed.dots.iter().any(|d| d.duration_secs.is_some())
        || probed.enchant_damages.iter().any(|e| e.duration_secs.is_some())
        || probed.statuses.iter().any(|s| s.duration_secs.is_some())
        || probed.movement_pct.is_some_and(|(_, d)| d.is_some());
    if !has_any_dur && let Some(secs) = timed_sentinel_secs {
        probed.aoe_duration_secs = Some(secs);
    }
    Some(probed)
}

/// Builds the one-time reverse synergy index across all named non-monster activated and sustained abilities
/// (`UseType == 1 | 2`), mapping passive ability IDs (like Shield Expertise, Master Archer, Superiority) to their
/// effect deltas on active skills (like Shield Defense, Aim, War Cry).
pub(crate) fn build_reverse_synergy_index(
    live_world: &World,
    tables: &dyn Data,
    scripts: &mut dyn Scripts,
) -> HashMap<i32, Vec<ReverseSynergy>> {
    let baseline = CasterSnapshot::from_world(live_world, None);
    let mut reverse: HashMap<i32, Vec<ReverseSynergy>> = HashMap::new();

    for ability in abi_base::ordered_ids(tables) {
        if ability <= 0
            || !matches!(
                abi_base::use_type(tables, ability),
                Some(USE_TYPE_SPELL_ACTIVATED | USE_TYPE_SUSTAINED | USE_TYPE_ACTIVATED)
            )
            || abi_base::ability_type(tables, ability) == Some(paragon_types::constants::ability::ITEM)
            || abi_base::name_str_ref(tables, ability) <= 0
        {
            continue;
        }
        let script = abi_base::spell_script(tables, ability);
        let lower = script.trim().to_ascii_lowercase();
        if lower.is_empty()
            || lower.starts_with("monster_")
            || lower.starts_with("item_")
            || lower == "null_spell"
            || lower == "talent_null"
        {
            continue;
        }
        let Some(probed) = probe_ability(live_world, tables, scripts, &baseline, ability) else {
            continue;
        };
        for syn in probed.synergies {
            reverse.entry(syn.passive_ability).or_default().push(ReverseSynergy {
                active_ability: ability,
                modifier_deltas: syn.modifier_deltas,
                damage_delta: syn.damage_delta,
                added_statuses: syn.added_statuses,
                added_immunities: syn.added_immunities,
                threat_delta: syn.threat_delta,
            });
        }
    }
    reverse
}

/// Formats probed live script effects into Flash HTML, folding optional AoE `Radius`/`Cone Length` and shared
/// `Duration` cleanly beneath the effects (e.g. `Attack -10` / `  Radius 10m` / `  Duration 20s`).
///
/// The probe already runs with the inspected character's actual stats and learned abilities, so every line reflects
/// what the ability does for this character right now (passive synergies are shown on the passive ability's own
/// tooltip via [`format_reverse_synergies_html`]).
pub(crate) fn format_probed_ability_html(
    world: &World,
    tables: &dyn Data,
    creature: Option<u32>,
    probed: &ProbedAbility,
    aoe: Option<(&'static str, f32)>,
    title: &str,
    theme: TooltipTheme,
) -> String {
    let mut rows: Vec<(String, String, String)> = Vec::new();

    // Damage lines: when an ability strikes with both equipped hands (e.g. Whirlwind, Dual-Weapon Sweep), tag each
    // strike with `(main hand)` / `(offhand)` matching DAO's character-sheet naming.
    let dual_hands = probed.damages.iter().any(|d| d.hand == DamageHand::Main)
        && probed.damages.iter().any(|d| d.hand == DamageHand::Off);
    for dmg in &probed.damages {
        let dtype = damage_type_label(dmg.damage_type);
        let base_label = if dtype.is_empty() {
            crate::i18n::tr("Damage").into_owned()
        } else {
            let dt = crate::i18n::tr(dtype);
            crate::i18n::trf("{0} damage", &[&dt])
        };
        let hand_tag = match (dual_hands, dmg.hand) {
            (true, DamageHand::Main) => Some(crate::i18n::tr("main hand")),
            (true, DamageHand::Off) => Some(crate::i18n::tr("offhand")),
            _ => None,
        };
        let val = format_num(dmg.amount);
        rows.push((
            format_row_label(&base_label, hand_tag.as_deref(), theme),
            val.clone(),
            val,
        ));
    }
    if let Some(scaling) = probed.target_scaling {
        let display = describe_target_scaling(&scaling);
        if !display.instant_kill_notes.is_empty() {
            rows.push((
                crate::i18n::tr("Instant kill").into_owned(),
                String::new(),
                String::new(),
            ));
            for note in display.instant_kill_notes {
                rows.push((format!("  {}", crate::i18n::tr(&note)), String::new(), String::new()));
            }
        }
        if let Some((headline, formula, notes)) = display.bonus {
            let styled = colored_delta(&headline, true, theme);
            let value_html = super::specs::wrap_formula_link(&styled, &formula, theme);
            rows.push((crate::i18n::tr("Bonus damage").into_owned(), value_html, headline));
            for note in notes {
                rows.push((format!("  {}", crate::i18n::tr(&note)), String::new(), String::new()));
            }
        }
    }

    // Weapon enchantment on-hit bonus damage (e.g. Frost Weapons, Flaming Weapons, weapon poisons).
    let enc_durs: Vec<f32> = probed.enchant_damages.iter().filter_map(|e| e.duration_secs).collect();
    let shared_enchant_dur = if probed.aoe_duration_secs.is_none()
        && probed.modifiers.is_empty()
        && probed.statuses.is_empty()
        && !enc_durs.is_empty()
        && enc_durs.len() == probed.enchant_damages.len()
        && enc_durs.iter().all(|&d| (d - enc_durs[0]).abs() < 0.05)
    {
        Some(enc_durs[0])
    } else {
        None
    };
    for enc in &probed.enchant_damages {
        let dtype = damage_type_label(enc.damage_type);
        let label = if dtype.is_empty() {
            crate::i18n::tr("Melee damage").into_owned()
        } else {
            let dt = crate::i18n::tr(dtype);
            crate::i18n::trf("Melee {0} damage", &[&dt])
        };
        let dur_tag = if shared_enchant_dur.is_none() {
            enc.duration_secs.map(|s| format!("{}s", format_num(s)))
        } else {
            None
        };
        let plain = format!("+{}", format_num(enc.amount));
        rows.push((
            format_row_label(&label, dur_tag.as_deref(), theme),
            colored_delta(&plain, true, theme),
            plain,
        ));
    }

    // Damage over time (`EFFECT_TYPE_DOT`): fold duration cleanly underneath (`Nature Damage  18.57` /
    // `  Duration  10.75s`) for pure-DoT spells like Stinging Swarm and Flame Blast; use `{Element} Damage/s` when
    // combined with instant damage or a persistent AoE (e.g. Fireball, Blizzard).
    let dot_durs: Vec<f32> = probed.dots.iter().filter_map(|d| d.duration_secs).collect();
    let shared_dot_dur = if probed.aoe_duration_secs.is_none()
        && probed.damages.is_empty()
        && probed.modifiers.is_empty()
        && probed.statuses.is_empty()
        && !dot_durs.is_empty()
        && dot_durs.len() == probed.dots.len()
        && dot_durs.iter().all(|&d| (d - dot_durs[0]).abs() < 0.05)
    {
        Some(dot_durs[0])
    } else {
        None
    };
    let dot_per_sec_label = !probed.damages.is_empty() || probed.aoe_duration_secs.is_some();
    for dot in &probed.dots {
        let dtype = damage_type_label(dot.damage_type);
        let base_label = if dtype.is_empty() {
            crate::i18n::tr("Damage").into_owned()
        } else {
            let dt = crate::i18n::tr(dtype);
            crate::i18n::trf("{0} damage", &[&dt])
        };
        let dur_tag = if shared_dot_dur.is_none() && probed.aoe_duration_secs.is_none() {
            dot.duration_secs.map(|s| format!("{}s", format_num(s)))
        } else {
            None
        };
        let val = if dot_per_sec_label {
            format!("{}/s", format_num(dot.amount))
        } else {
            format_num(dot.amount)
        };
        rows.push((
            format_row_label(&base_label, dur_tag.as_deref(), theme),
            val.clone(),
            val,
        ));
    }

    // Healing.
    for &heal in &probed.heals {
        let plain = format!("+{}", format_num(heal));
        rows.push((
            crate::i18n::tr("Health").into_owned(),
            colored_delta(&plain, true, theme),
            plain,
        ));
    }

    // Mana / Stamina restoration or drain (`EFFECT_TYPE_MODIFYMANASTAMINA`, e.g. Lyrium Potions, Mana Drain).
    let mixed_ms = probed.mana_stamina.iter().any(|m| m.on_self) && probed.mana_stamina.iter().any(|m| !m.on_self);
    for ms in &probed.mana_stamina {
        let sign = if ms.amount >= 0.0 { "+" } else { "-" };
        let plain = format!("{sign}{}", format_num(ms.amount.abs()));
        let tag = (mixed_ms && !ms.on_self).then(|| crate::i18n::tr("Target"));
        let ms_lbl = crate::i18n::tr(ms.label);
        rows.push((
            format_row_label(&ms_lbl, tag.as_deref(), theme),
            colored_delta(&plain, ms.amount >= 0.0, theme),
            plain,
        ));
    }

    // Direct threat generation or reduction (e.g. Taunt -> `+1000`, Disengage -> `-100`).
    if probed.threat_cleared {
        let cleared = crate::i18n::tr("Cleared").into_owned();
        rows.push((crate::i18n::tr("Threat").into_owned(), cleared.clone(), cleared));
    } else if let Some(flat) = probed.threat_flat {
        let sign = if flat >= 0.0 { "+" } else { "-" };
        let val = format!("{sign}{}", format_num(flat.abs()));
        // Higher threat is colored red (detrimental); threat reduction is colored green.
        rows.push((
            crate::i18n::tr("Threat").into_owned(),
            colored_delta(&val, flat <= 0.0, theme),
            val,
        ));
    }

    // Movement speed multiplier.
    if let Some((pct, dur)) = probed.movement_pct {
        let dur_tag = dur.map(|s| format!("{}s", format_num(s)));
        let sign = if pct >= 0.0 { "+" } else { "-" };
        let plain = format!("{sign}{}%", format_num(pct.abs()));
        let move_lbl = crate::i18n::tr("Movement speed");
        rows.push((
            format_row_label(&move_lbl, dur_tag.as_deref(), theme),
            colored_delta(&plain, pct >= 0.0, theme),
            plain,
        ));
    }

    // Crowd-control statuses and dispels.
    if probed.dispelled {
        rows.push((
            crate::i18n::tr("Dispels magical effects").into_owned(),
            String::new(),
            String::new(),
        ));
    }
    for status in &probed.statuses {
        let val = status.duration_secs.map_or_else(
            || crate::i18n::tr("Applied").into_owned(),
            |s| format!("{}s", format_num(s)),
        );
        rows.push((crate::i18n::tr(status.name).into_owned(), val.clone(), val));
    }

    // Immunity effects (`Flanking`, `Spells`, `Damage`): fold a shared duration into the footer when no modifiers or
    // statuses carry their own duration, otherwise tag `(Xs)` on the row label.
    let imm_durs: Vec<f32> = probed.immunities.iter().filter_map(|i| i.duration_secs).collect();
    let shared_imm_dur = if probed.modifiers.is_empty()
        && probed.statuses.is_empty()
        && !imm_durs.is_empty()
        && imm_durs.len() == probed.immunities.len()
        && imm_durs.iter().all(|&d| (d - imm_durs[0]).abs() < 0.05)
    {
        Some(imm_durs[0])
    } else {
        None
    };
    let immune_lbl = crate::i18n::tr("Immune");
    for imm in &probed.immunities {
        let dur_tag = if shared_imm_dur.is_none() {
            imm.duration_secs.map(|s| format!("{}s", format_num(s)))
        } else {
            None
        };
        let imm_name = crate::i18n::tr(imm.name);
        rows.push((
            format_row_label(&imm_name, dur_tag.as_deref(), theme),
            colored_delta(&immune_lbl, true, theme),
            immune_lbl.clone().into_owned(),
        ));
    }

    // Property modifiers: if all temporary modifiers share one duration, display it once as an indented
    // `  Duration  Xs` line rather than repeating `(Xs)` on every row. Only tag `(Target)` when an ability mixes
    // both self and target modifiers.
    let has_self_mod = probed.modifiers.iter().any(ProbedModifier::on_self);
    let has_target_mod = probed.modifiers.iter().any(|m| !m.on_self());
    let mixed_targets = has_self_mod && has_target_mod;
    let mod_durs: Vec<f32> = probed.modifiers.iter().filter_map(|m| m.duration_secs).collect();
    let shared_mod_dur = if !mod_durs.is_empty()
        && mod_durs.len() == probed.modifiers.len()
        && mod_durs.iter().all(|&d| (d - mod_durs[0]).abs() < 0.05)
    {
        Some(mod_durs[0])
    } else {
        None
    };

    for m in &probed.modifiers {
        let mut tags = Vec::new();
        if mixed_targets && !m.on_self() {
            tags.push(crate::i18n::tr("Target").into_owned());
        }
        if shared_mod_dur.is_none()
            && let Some(secs) = m.duration_secs
        {
            tags.push(format!("{}s", format_num(secs)));
        }
        let detail = (!tags.is_empty()).then(|| tags.join(", "));
        let label = format_row_label(
            &property_name_for_creature(world, tables, creature, m.property),
            detail.as_deref(),
            theme,
        );
        let (val, good) = format_property_delta(m.property, m.amount);
        rows.push((label, colored_delta(&val, good, theme), val));
    }

    // Fold AoE Radius / Cone Length and shared Duration cleanly underneath the effects.
    // Indent as sub-conditions when there is a single effect row (e.g. `Attack -10` -> `  Radius 10m`, `  Duration 20s`);
    // leave flush when multiple effects share the AoE/duration (e.g. Whirlwind's Main Hand + Offhand strikes).
    let effect_count = rows.len();
    let cond_prefix = if effect_count == 1 { "  " } else { "" };
    if let Some((aoe_label, radius)) = aoe
        && effect_count > 0
    {
        let val = format!("{}m", format_num(radius));
        let aoe_tr = crate::i18n::tr(aoe_label);
        rows.push((format!("{cond_prefix}{aoe_tr}"), val.clone(), val));
    }
    let footer_dur = probed
        .aoe_duration_secs
        .or(shared_mod_dur)
        .or(shared_imm_dur)
        .or(shared_dot_dur)
        .or(shared_enchant_dur);
    if let Some(secs) = footer_dur
        && effect_count > 0
    {
        let val = format!("{}s", format_num(secs));
        let dur_tr = crate::i18n::tr("Duration");
        rows.push((format!("{cond_prefix}{dur_tr}"), val.clone(), val));
    }

    format_section_html(title, &rows, theme)
}

/// Formats reverse-synergy bonuses on a passive ability's tooltip under `"Effects (Self)"`, grouped by each impacted
/// active skill (e.g. `Aim` -> `  Attack +5`, `  Armor penetration +2`, `  Damage bonus +1`).
pub(crate) fn format_reverse_synergies_html(
    world: &World,
    tables: &dyn Data,
    creature: Option<u32>,
    synergies: &[ReverseSynergy],
    theme: TooltipTheme,
) -> String {
    if synergies.is_empty() {
        return String::new();
    }
    let mut grouped: BTreeMap<(String, i32), Vec<(String, String, String)>> = BTreeMap::new();
    for syn in synergies {
        let active_name = ability_display_name(tables, syn.active_ability);
        let group = grouped.entry((active_name, syn.active_ability)).or_default();
        for &(prop, delta) in &syn.modifier_deltas {
            let (val, good) = format_property_delta(prop, delta);
            group.push((
                format_row_label(
                    &format!("  {}", property_name_for_creature(world, tables, creature, prop)),
                    None,
                    theme,
                ),
                colored_delta(&val, good, theme),
                val,
            ));
        }
        if let Some((dt, delta)) = syn.damage_delta {
            let dtype = damage_type_label(dt);
            let dmg_label = if dtype.is_empty() {
                format!("  {}", crate::i18n::tr("Damage"))
            } else {
                let dtr = crate::i18n::tr(dtype);
                format!("  {}", crate::i18n::trf("{0} damage", &[&dtr]))
            };
            let plain = format!("+{}", format_num(delta));
            group.push((
                format_row_label(&dmg_label, None, theme),
                colored_delta(&plain, delta >= 0.0, theme),
                plain,
            ));
        }
        for status in &syn.added_statuses {
            let val = status.duration_secs.map_or_else(
                || crate::i18n::tr("Applied").into_owned(),
                |s| format!("{}s", format_num(s)),
            );
            group.push((format!("  {}", crate::i18n::tr(status.name)), val.clone(), val));
        }
        let imm_tr = crate::i18n::tr("Immune");
        for imm in &syn.added_immunities {
            group.push((
                format!("  {}", crate::i18n::tr(imm.name)),
                colored_delta(&imm_tr, true, theme),
                imm_tr.clone().into_owned(),
            ));
        }
        if let Some(threat) = syn.threat_delta {
            let sign = if threat >= 0.0 { "+" } else { "-" };
            let val = format!("{sign}{}", format_num(threat.abs()));
            group.push((format!("  {}", crate::i18n::tr("Threat")), val.clone(), val));
        }
    }
    let mut rows = Vec::new();
    for ((active_name, _), entries) in grouped {
        if entries.is_empty() {
            continue;
        }
        rows.push((escape_html(&active_name), String::new(), String::new()));
        rows.extend(entries);
    }
    format_section_html("Effects (Self)", &rows, theme)
}

/// Human-readable label for DAO's `damagetypes.gda` row IDs (`1` Physical, `2` Fire, `3` Cold, `4` Electricity,
/// `5` Nature, `8` Spirit; `6` also maps to Spirit in `iprp_damagetype`).
pub(crate) fn damage_type_label(damage_type: i32) -> &'static str {
    match damage_type {
        1 => "Physical",
        2 => "Fire",
        3 => "Cold",
        4 => "Electricity",
        5 => "Nature",
        6 | 8 => "Spirit",
        _ => "",
    }
}
