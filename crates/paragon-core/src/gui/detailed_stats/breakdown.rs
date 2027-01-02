//! Live per-source creature stat breakdown (`Base` + attribute engine link + equipped items + active passives + active
//! effects + exact `Other` reconciliation).

use std::collections::HashMap;

use paragon_types::constants::effect::{DAZE as TYPE_DAZE, SLEEP as TYPE_SLEEP, STUN as TYPE_STUN};
use paragon_types::constants::property::{
    ATTACK, CONSTITUTION, CUNNING, DEFENSE, DEXTERITY, LEVEL, MAGIC, MANA_STAMINA, SPELLPOWER, STRENGTH, WILLPOWER,
};

use crate::game::abilities::passives;
use crate::game::effects::{DURATION_EQUIPPED, EffectData, TYPE_DECREASE_PROPERTY, TYPE_MODIFY_PROPERTY, TYPE_UPKEEP};
use crate::game::items::{self, SLOT_MAIN, SLOT_OFFHAND, equipment};
use crate::scripting::value::OBJECT_INVALID;
use crate::tables::{abi_base, bitm_base, cla_data, injuries, item_sets, itemstats};
use crate::world::World;
use crate::world::game::Data;
use crate::world::properties::{BASE, MODIFIER};

use super::format::{format_num, is_percent_property, property_name};
use super::props::{ALL_ATTRIBUTES, EPSILON, PROP_DAMAGE_BONUS, PROP_FATIGUE};

/// Additional `effects.gda` types whose `rules_core.ncs` `EVENT_TYPE_APPLY_EFFECT` handlers directly call
/// `UpdateCreatureProperty(..., MODIFIER)` instead of going through `EFFECT_TYPE_MODIFY_PROPERTY` (`1012`).
pub(crate) const TYPE_MODIFY_ATTRIBUTE: i32 = 1015;
pub(crate) const TYPE_MODIFY_CRIT_CHANCE: i32 = 1022;
pub(crate) const TYPE_REGENERATION: i32 = 1026;
pub(crate) const TYPE_SLEEP_PLOT: i32 = 1037;
pub(crate) const TYPE_MABARI_DOMINANCE: i32 = 1068;
/// `m2da_base.gda` row 173 (`effect_regeneration`), queried by `rules_core.ncs` `0xe245`.
const M2DA_EFFECT_REGENERATION: i32 = 173;
/// Attribute baseline used by `DerivedFunctionality::Evaluate` (`world/properties/formulas.rs`).
const ATTRIBUTE_BASELINE: f32 = 10.0;

/// Ordering tier and presentation kind for a stat breakdown row:
/// - `Base`: parent stat base (e.g. `Defense 67` in Missile deflection), rendered unsigned right after `Base`.
/// - `Attribute`: engine-link attribute share (e.g. `Strength (54) +22.0`, `Dexterity (19) +4.5`).
/// - `EquipmentBase`: equipped item with an `itemstats.gda` base stat (rendered unsigned in default text color).
/// - `Equipment`: equipped item contributing only property/rune bonuses (rendered signed/colored, grouped with equipment).
/// - `Source`: talents, skills, spells, sustained modes, buffs/debuffs, injuries, and item set effects.
/// - `Other`: unreconciled residual.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContributionKind {
    Base,
    Attribute,
    EquipmentBase,
    Equipment,
    Source,
    Other,
}

impl ContributionKind {
    const fn sort_tier(self) -> u8 {
        match self {
            Self::Base => 0,
            Self::Attribute => 1,
            Self::EquipmentBase | Self::Equipment => 2,
            Self::Source => 3,
            Self::Other => 4,
        }
    }
}

/// One contributing line in a stat breakdown, with optional grouped item bonus (e.g. an equipped armor piece's
/// enchantment or rune bonus shown directly beneath the item's base stat).
#[derive(Clone, Debug, PartialEq)]
pub struct StatContribution {
    pub kind: ContributionKind,
    pub label: String,
    pub amount: f32,
    pub detail: Option<String>,
    pub bonus: Option<f32>,
}

impl StatContribution {
    /// Combined contribution of this source and any grouped bonus sub-line, used for sorting.
    pub fn combined_amount(&self) -> f32 {
        self.amount + self.bonus.unwrap_or(0.0)
    }
}

/// Complete live breakdown of one creature property.
#[derive(Clone, Debug, PartialEq)]
pub struct StatBreakdown {
    pub property: i32,
    pub is_percent: bool,
    pub base: f32,
    pub contributions: Vec<StatContribution>,
    pub raw_total: f32,
    pub total: f32,
    /// When `min`/`max` clamping changed the total, holds the unclamped `raw_total`.
    pub clamped_from: Option<f32>,
}

impl StatBreakdown {
    /// Whether the breakdown has any contributing modifier, weapon stat, or clamping beyond a bare `Base` value.
    pub fn has_modifiers(&self) -> bool {
        !self.contributions.is_empty() || self.clamped_from.is_some()
    }
}

/// Builds a live, exact per-source breakdown of `property` on `creature`.
///
/// Equipped item bonuses (`DURATION_EQUIPPED`) are grouped with their parent item, and sources are sorted cleanly
/// (attribute links first, then sources descending by combined contribution, then `Other` residual). The sum
/// `base + contributions` always matches `raw_total` (before clamping).
pub fn stat_breakdown(world: &World, tables: &dyn Data, creature: u32, property: i32) -> Option<StatBreakdown> {
    stat_breakdown_with_weapon_stat(world, tables, creature, property, None)
}

/// Builds a live per-source breakdown of `property` on `creature`, optionally incorporating a per-hand weapon stat
/// (`GetItemStat(weapon, item_stat)`) that `characterrecord.gfx` adds directly to the creature property (such as
/// `CritChanceModifier` = 5 for Melee/Ranged Critical Chance, or `ArmorPenetration` = 6 for Armor Penetration).
pub fn stat_breakdown_with_weapon_stat(
    world: &World,
    tables: &dyn Data,
    creature: u32,
    property: i32,
    weapon_stat: Option<(i32, i32)>,
) -> Option<StatBreakdown> {
    stat_breakdown_inner(world, tables, creature, property, weapon_stat, None).map(|(bd, _)| bd)
}

/// Like [`stat_breakdown_with_weapon_stat`], optionally extracting any `DURATION_EQUIPPED` contribution belonging to
/// `extract_item_id` (matched by exact item entity ID rather than display name) into the returned `f32`.
fn stat_breakdown_inner(
    world: &World,
    tables: &dyn Data,
    creature: u32,
    property: i32,
    weapon_stat: Option<(i32, i32)>,
    extract_item_id: Option<u32>,
) -> Option<(StatBreakdown, f32)> {
    let props = world.properties(creature)?;
    let base = props.value(property, BASE);
    let actual_mod = props.value(property, MODIFIER);
    let mut total = props.total(property);

    let mut contributions = Vec::new();

    // 1. Engine-link attribute contributions (exact match to world/properties/formulas.rs).
    let link = props.engine_link(property);
    let engine_share = collect_engine_link(tables, link, |attr| props.total(attr), &mut contributions);

    let mut known_mod = 0.0_f32;
    // Map equipped item entity ID -> index in `contributions` so item bonuses group directly with their item.
    let mut item_entry_index: HashMap<u32, usize> = HashMap::new();
    // Track whether the item entry started from an `itemstats.gda` base stat (so equipped bonuses show as a grouped
    // `Bonus` sub-line rather than merging silently into the base stat).
    let mut item_has_base_stat: HashMap<u32, bool> = HashMap::new();

    // 1b. Optional per-hand weapon stat (`GetItemStat`) added on top of the creature property by the character sheet.
    let mut weapon_base_added = 0.0_f32;
    if let Some((slot, stat_id)) = weapon_stat
        && let Some((item_id, item)) = equipment::slot_item(world, creature, slot, -1)
    {
        let wstat = items::stat_of(tables, item.base_item, item.material, stat_id);
        if wstat.abs() >= EPSILON {
            weapon_base_added = wstat;
            total += wstat;
            let idx = contributions.len();
            item_entry_index.insert(item_id, idx);
            item_has_base_stat.insert(item_id, true);
            contributions.push(StatContribution {
                kind: ContributionKind::EquipmentBase,
                label: object_display_name(world, tables, item_id, "Equipped Weapon"),
                amount: wstat,
                detail: None,
                bonus: None,
            });
        }
    }

    // 2. Equipped item base stats (active weapon set + armor/accessory slots).
    for slot in 0..equipment::EQUIPMENT_SLOTS {
        let Some((item_id, item)) = equipment::slot_item(world, creature, slot, -1) else {
            continue;
        };
        let mut item_sum = 0.0_f32;
        items::for_each_stat(tables, item.base_item, item.material, |p, v| {
            if p == property {
                item_sum += v;
            }
        });
        if item_sum.abs() >= EPSILON {
            known_mod += item_sum;
            if let Some(&idx) = item_entry_index.get(&item_id) {
                contributions[idx].amount += item_sum;
            } else {
                let idx = contributions.len();
                item_entry_index.insert(item_id, idx);
                item_has_base_stat.insert(item_id, true);
                contributions.push(StatContribution {
                    kind: ContributionKind::EquipmentBase,
                    label: object_display_name(world, tables, item_id, "Equipped Item"),
                    amount: item_sum,
                    detail: None,
                    bonus: None,
                });
            }
        }
    }

    // 3. Active passive abilities (`passive_abilities.gda`, filtered by the creature's current weapon style).
    if let Some(abilities) = world.abilities(creature) {
        let style = abilities.weapon_style();
        for &ability in abilities.iter() {
            for (p, amount) in passives::active_passive_amounts(tables, ability, style) {
                if p == property && amount.abs() >= EPSILON {
                    known_mod += amount;
                    contributions.push(StatContribution {
                        kind: ContributionKind::Source,
                        label: ability_display_name(tables, ability),
                        amount,
                        detail: None,
                        bonus: None,
                    });
                }
            }
        }
    }

    // 4. Active property-modifying effects (item properties/runes, sustained modes, buffs, debuffs, sets, injuries,
    //    and every `rules_core.ncs` status effect that mutates `MODIFIER` directly via `UpdateCreatureProperty`).
    let mut attributed_abilities: Vec<i32> = Vec::new();
    let mut extracted_item_bonus = 0.0_f32;
    if let Some(effects) = world.effects(creature) {
        for effect in effects.valid() {
            let eff_ability = effect_ability_id(effect);
            if effect.kind == TYPE_UPKEEP
                && property == PROP_FATIGUE
                && effect.script.floats().len() >= 2
                && eff_ability > 0
                && !attributed_abilities.contains(&eff_ability)
            {
                attributed_abilities.push(eff_ability);
            }
            let amount = effect_property_delta(tables, effect, property);
            if amount.abs() < EPSILON {
                continue;
            }
            known_mod += amount;
            if eff_ability > 0 && !attributed_abilities.contains(&eff_ability) {
                attributed_abilities.push(eff_ability);
            }

            // Group equipped item properties/runes directly onto their parent item entry.
            if effect.duration_type == DURATION_EQUIPPED && world.item(effect.creator).is_some() {
                if extract_item_id == Some(effect.creator) {
                    extracted_item_bonus += amount;
                    continue;
                }
                if let Some(&idx) = item_entry_index.get(&effect.creator) {
                    if item_has_base_stat.get(&effect.creator).copied().unwrap_or(false) {
                        let slot = contributions[idx].bonus.get_or_insert(0.0);
                        *slot += amount;
                    } else {
                        contributions[idx].amount += amount;
                    }
                } else {
                    let idx = contributions.len();
                    item_entry_index.insert(effect.creator, idx);
                    item_has_base_stat.insert(effect.creator, false);
                    contributions.push(StatContribution {
                        kind: ContributionKind::Equipment,
                        label: object_display_name(world, tables, effect.creator, "Equipped Item"),
                        amount,
                        detail: None,
                        bonus: None,
                    });
                }
                continue;
            }

            let (label, detail) = describe_effect_source(world, tables, creature, effect, property, amount);
            contributions.push(StatContribution {
                kind: ContributionKind::Source,
                label,
                amount,
                detail,
                bonus: None,
            });
        }
    }

    // 4b. Sustained/modal ability Fatigue fallback (`abi_base.Fatigue`) when a modal is recorded on `creature.modal`
    //     or on a `TYPE_UPKEEP` effect without populated script floats.
    if property == PROP_FATIGUE {
        let mut active_modals: Vec<i32> = Vec::new();
        if let Some(c) = world.creature(creature) {
            for &ab in &c.modal {
                if ab > 0 && !active_modals.contains(&ab) {
                    active_modals.push(ab);
                }
            }
        }
        if let Some(effects) = world.effects(creature) {
            for eff in effects.valid() {
                if eff.kind == TYPE_UPKEEP {
                    let ab = effect_ability_id(eff);
                    if ab > 0 && !active_modals.contains(&ab) {
                        active_modals.push(ab);
                    }
                }
            }
        }
        for ab in active_modals {
            if attributed_abilities.contains(&ab) {
                continue;
            }
            let fat = abi_base::fatigue(tables, ab);
            if fat.abs() >= EPSILON {
                known_mod += fat;
                contributions.push(StatContribution {
                    kind: ContributionKind::Source,
                    label: ability_display_name(tables, ab),
                    amount: fat,
                    detail: None,
                    bonus: None,
                });
            }
        }
    }

    // Prune any item whose grouped bonuses cancelled out to zero.
    for entry in &mut contributions {
        if let Some(b) = entry.bonus
            && b.abs() < EPSILON
        {
            entry.bonus = None;
        }
    }
    contributions.retain(|c| c.amount.abs() >= EPSILON || c.bonus.is_some());

    // 5. Reconcile any residual direct `UpdateCreatureProperty` modifications (Fade pedestals, tomes, mods).
    let residual = actual_mod - known_mod;
    if residual.abs() >= EPSILON {
        contributions.push(StatContribution {
            kind: ContributionKind::Other,
            label: crate::i18n::tr("Other").into_owned(),
            amount: residual,
            detail: None,
            bonus: None,
        });
    }

    // 6. Order by tier: Base -> Stats -> Equipment -> Talents / Skills / Effects -> Other.
    sort_contributions(&mut contributions);

    let raw_total = base + engine_share + actual_mod + weapon_base_added;
    let clamped_from = ((total - raw_total).abs() >= EPSILON).then_some(raw_total);

    Some((
        StatBreakdown {
            property,
            is_percent: is_percent_property(property),
            base,
            contributions,
            raw_total,
            total,
            clamped_from,
        },
        extracted_item_bonus,
    ))
}

/// Shared tier-then-value-descending-then-alphabetical sort order for all stat breakdowns.
fn sort_contributions(contributions: &mut [StatContribution]) {
    contributions.sort_by(|a, b| {
        a.kind
            .sort_tier()
            .cmp(&b.kind.sort_tier())
            .then_with(|| b.combined_amount().total_cmp(&a.combined_amount()))
            .then_with(|| a.label.cmp(&b.label))
    });
}

/// Returns `true` when `creature` is dual-wielding a melee weapon (`bitm_base.Type == 2`) in the offhand slot.
pub(crate) fn has_offhand_melee_weapon(world: &World, tables: &dyn Data, creature: u32) -> bool {
    equipment::slot_item(world, creature, SLOT_OFFHAND, -1)
        .is_some_and(|(_, off)| bitm_base::type_(tables, off.base_item) == 2)
}

/// Reads an item's `ITEM_SET` local integer when positive.
pub(crate) fn item_set_id(world: &World, item_id: u32) -> Option<i32> {
    world
        .script_state(item_id)
        .and_then(|s| s.locals.ints.get("ITEM_SET").copied())
        .filter(|&id| id > 0)
}

/// Builds a live per-source character-sheet weapon damage breakdown for `slot` (`SLOT_MAIN` or `SLOT_OFFHAND`) matching
/// `rules_core.ncs` (`0x20547`, `0x1905d` Staff, `0x19592` Attribute scaling, `0x1a910` weapon speed) and reconciling
/// exactly to `world.properties(creature).total(property)`.
///
/// Returns `None` when `property`'s live total is non-positive (e.g. `-99` offhand sentinel when not dual-wielding).
pub(crate) fn weapon_damage_breakdown(
    world: &World,
    tables: &dyn Data,
    creature: u32,
    slot: i32,
    property: i32,
) -> Option<StatBreakdown> {
    const ITEMSTAT_DAMAGE: i32 = 2;
    const ITEMSTAT_ATTR_MOD: i32 = 12;
    const BASE_ITEM_STAFF: i32 = 16;
    const ABILITY_DUAL_WEAPON_TRAINING: i32 = 6;
    const ABILITY_LETHALITY: i32 = 777;
    const ABILITY_COMBAT_MAGIC: i32 = 17_023;
    const ABILITY_STAFF_FOCUS: i32 = 200_256;

    let props = world.properties(creature)?;
    let total = props.total(property);
    if total <= EPSILON {
        return None;
    }

    let Some((item_id, item)) = equipment::slot_item(world, creature, slot, -1) else {
        return stat_breakdown(world, tables, creature, property);
    };

    let base_item = item.base_item;
    let weapon_name = object_display_name(world, tables, item_id, "Equipped Weapon");
    let min_dmg = items::stat_of(tables, base_item, item.material, ITEMSTAT_DAMAGE);
    let dmg_range = tables
        .m2da_float(itemstats::ID, "DamageRange", base_item, "")
        .filter(|&r| r > 0.0)
        .unwrap_or(1.5)
        .max(1.0);
    let weapon_avg = min_dmg * (1.0 + dmg_range) * 0.5;

    let mut contributions = Vec::new();
    if weapon_avg.abs() >= EPSILON {
        contributions.push(StatContribution {
            kind: ContributionKind::EquipmentBase,
            label: weapon_name,
            amount: weapon_avg,
            detail: None,
            bonus: None,
        });
    }

    let c_data = world.creature(creature);
    let abilities = world.abilities(creature);
    let has_ability = |id: i32| abilities.is_some_and(|a| a.iter().any(|&ab| ab == id));
    let has_modal = |id: i32| c_data.is_some_and(|c| c.modal.contains(&id));

    let has_offhand_weapon = has_offhand_melee_weapon(world, tables, creature);

    if base_item == BASE_ITEM_STAFF {
        let sp = props.total(SPELLPOWER).max(0.0);
        let sp_dmg = (sp / 4.0) * 0.875;
        if sp_dmg >= EPSILON {
            contributions.push(StatContribution {
                kind: ContributionKind::Attribute,
                label: property_name(tables, SPELLPOWER),
                amount: sp_dmg,
                detail: Some(format_num(sp)),
                bonus: None,
            });
            if has_ability(ABILITY_STAFF_FOCUS) {
                contributions.push(StatContribution {
                    kind: ContributionKind::Source,
                    label: ability_display_name(tables, ABILITY_STAFF_FOCUS),
                    amount: sp_dmg / 3.0,
                    detail: None,
                    bonus: None,
                });
            }
        }
    } else {
        let mut attr0 = tables
            .m2da_int(itemstats::ID, "Attribute0", base_item, "")
            .unwrap_or(STRENGTH);
        let attr1 = tables.m2da_int(itemstats::ID, "Attribute1", base_item, "").unwrap_or(0);
        if has_modal(ABILITY_COMBAT_MAGIC) {
            attr0 = MAGIC;
        } else if attr0 == STRENGTH && has_ability(ABILITY_LETHALITY) && props.total(CUNNING) > props.total(STRENGTH) {
            attr0 = CUNNING;
        }
        let attr_mod = {
            let v = items::stat_of(tables, base_item, item.material, ITEMSTAT_ATTR_MOD);
            if v > 0.0 { v } else { 1.0 }
        };
        let style_factor = if slot == SLOT_OFFHAND {
            // `rules_core.ncs` 0x198d3..0x19990 (`0x185bf` checks offhand shield `Type == 3`):
            // offhand weapons only get 0.375 attribute scaling with Dual-Weapon Training (6); otherwise 0.125.
            if has_ability(ABILITY_DUAL_WEAPON_TRAINING) || bitm_base::type_(tables, base_item) == 3 {
                0.375
            } else {
                0.125
            }
        } else if has_offhand_weapon {
            0.375
        } else {
            0.625
        };
        let mut push_attr = |attr: i32, weight: f32| {
            if attr <= 0 {
                return;
            }
            let stat_val = props.total(attr);
            let contrib = (stat_val - ATTRIBUTE_BASELINE).max(0.0) * weight * style_factor * attr_mod;
            if contrib >= EPSILON {
                contributions.push(StatContribution {
                    kind: ContributionKind::Attribute,
                    label: property_name(tables, attr),
                    amount: contrib,
                    detail: Some(format_num(stat_val)),
                    bonus: None,
                });
            }
        };
        if attr1 > 0 && attr1 != attr0 {
            push_attr(attr0, 0.5);
            push_attr(attr1, 0.5);
        } else {
            push_attr(attr0, 1.0);
        }

        // Per-source flat Damage Bonus (`properties.gda` row 39): base comes from `cla_data.DamagePerLevel * Level`.
        // Extract this weapon's own equipped damage bonus by exact `item_id` so two identically named dual-wielded
        // weapons never merge their enchantments into the wrong hand.
        let extract_item_id = contributions
            .first()
            .is_some_and(|c| c.kind == ContributionKind::EquipmentBase)
            .then_some(item_id);
        if let Some((bonus_bd, weapon_dmg_bonus)) =
            stat_breakdown_inner(world, tables, creature, PROP_DAMAGE_BONUS, None, extract_item_id)
        {
            if weapon_dmg_bonus.abs() >= EPSILON
                && let Some(weapon_row) = contributions.first_mut()
                && weapon_row.kind == ContributionKind::EquipmentBase
            {
                *weapon_row.bonus.get_or_insert(0.0) += weapon_dmg_bonus;
            }
            if bonus_bd.base.abs() >= EPSILON {
                let lvl = props.total(LEVEL).floor();
                let detail = (lvl >= 1.0).then(|| format_num(lvl));
                contributions.push(StatContribution {
                    kind: ContributionKind::Attribute,
                    label: crate::i18n::tr("Level").into_owned(),
                    amount: bonus_bd.base,
                    detail,
                    bonus: None,
                });
            }
            contributions.extend(bonus_bd.contributions);
        }
    }

    let known_sum: f32 = contributions.iter().map(StatContribution::combined_amount).sum();
    let residual = total - known_sum;
    if residual.abs() >= EPSILON {
        let label = if base_item != BASE_ITEM_STAFF
            && !has_offhand_weapon
            && slot == SLOT_MAIN
            && !super::dains_fixes::true_display_damage_enabled(tables)
        {
            "Weapon speed"
        } else {
            "Other"
        };
        contributions.push(StatContribution {
            kind: ContributionKind::Other,
            label: crate::i18n::tr(label).into_owned(),
            amount: residual,
            detail: None,
            bonus: None,
        });
    }

    sort_contributions(&mut contributions);

    Some(StatBreakdown {
        property,
        is_percent: false,
        base: 0.0,
        contributions,
        raw_total: total,
        total,
        clamped_from: None,
    })
}

/// Evaluates `world/properties/formulas.rs`'s engine link per attribute, appending non-zero lines to `out` and
/// returning the total engine-link share.
fn collect_engine_link(
    tables: &dyn Data,
    link: i32,
    attr_total: impl Fn(i32) -> f32,
    out: &mut Vec<StatContribution>,
) -> f32 {
    let mut share = 0.0_f32;
    let mut push_attr = |attr: i32, delta: f32| {
        share += delta;
        if delta.abs() >= EPSILON {
            out.push(StatContribution {
                kind: ContributionKind::Attribute,
                label: property_name(tables, attr),
                amount: delta,
                detail: Some(format_num(attr_total(attr))),
                bonus: None,
            });
        }
    };
    let offset = |attr: i32| attr_total(attr) - ATTRIBUTE_BASELINE;
    let above = |attr: i32| offset(attr).max(0.0);

    match link {
        1 => {
            push_attr(STRENGTH, above(STRENGTH) * 0.5);
            push_attr(DEXTERITY, above(DEXTERITY) * 0.5);
        }
        2 => push_attr(DEXTERITY, above(DEXTERITY)),
        4 => push_attr(CUNNING, above(CUNNING) / 7.0),
        5 => push_attr(MAGIC, above(MAGIC)),
        6 => push_attr(CONSTITUTION, above(CONSTITUTION) * 5.0),
        7 => push_attr(WILLPOWER, above(WILLPOWER) * 5.0),
        8 => {
            push_attr(MAGIC, offset(MAGIC) * 0.5);
            push_attr(WILLPOWER, offset(WILLPOWER) * 0.5);
            push_attr(CUNNING, offset(CUNNING) * 0.5);
        }
        9 => {
            push_attr(STRENGTH, offset(STRENGTH) * 0.5);
            push_attr(CONSTITUTION, offset(CONSTITUTION) * 0.5);
            push_attr(DEXTERITY, offset(DEXTERITY) * 0.5);
        }
        _ => {}
    }
    share
}

/// Ability ID associated with `effect`, falling back to `script.ints[0]` for `TYPE_UPKEEP` (`rules_core.ncs` `0xce51`).
fn effect_ability_id(effect: &EffectData) -> i32 {
    if effect.ability > 0 {
        effect.ability
    } else if effect.kind == TYPE_UPKEEP {
        effect.script.ints().first().copied().unwrap_or(0)
    } else {
        0
    }
}

/// Optional remaining-time badge (`"6s"`) for temporary effects.
fn effect_remaining_detail(effect: &EffectData) -> Option<String> {
    let rem_ms = effect.remaining_ms()?;
    let secs = (rem_ms as f32 / 1000.0).ceil() as i32;
    (secs > 0).then(|| format!("{secs}s"))
}

/// Decodes all `(property, delta)` modifier pairs applied by `effect`, covering both native
/// `EFFECT_TYPE_MODIFY_PROPERTY` (`1012`) / `EFFECT_TYPE_DECREASE_PROPERTY` (`1058`) and every `rules_core.ncs`
/// `EVENT_TYPE_APPLY_EFFECT` handler that mutates `MODIFIER` directly via `UpdateCreatureProperty`:
/// - `1015` (`EFFECT_TYPE_MODIFYATTRIBUTE`, `0xccd7`): `ints[0]` (or `-1000` for attributes `1..=6`) += `ints[1] as f32`
/// - `1016` (`EFFECT_TYPE_UPKEEP`, `0xce51`): `MANA_STAMINA (8)` += `floats[0]`; `FATIGUE (41)` += `floats[1]` if `> 0`
///   (only when `include_breakdown_only`, since ability tooltips already display Upkeep/Fatigue in the header)
/// - `1020` (`EFFECT_TYPE_DAZE` / Disorient, `0xd729`): `ATTACK (9)` `-5`, `DEFENSE (10)` `-5` (when `include_breakdown_only`)
/// - `1022` (`EFFECT_TYPE_MODIFY_CRIT_CHANCE`, `0xde99`): `ints[0]` += `floats[0]`
/// - `1026` (`EFFECT_REGENERATION`, `0xe151`/`0xe245`): `effect_regeneration.gda` (M2DA `173`) row `ints[0]` pairs
/// - `1027` (`EFFECT_TYPE_STUN`, `0xe49a`) & `1033`/`1037` (`EFFECT_TYPE_SLEEP*`, `0xe8ad`): `DEXTERITY (2)` `-1000`
///   (when `include_breakdown_only`)
/// - `1068` (`EFFECT_TYPE_MABARI_DOMINANCE`, `0xfef0`): `STRENGTH (1)` `+2`, `WILLPOWER (3)` `+2`, `CONSTITUTION (6)` `+2`
///
/// Shared by both [`stat_breakdown`] (`include_breakdown_only = true`) and `probe::summarize_log`
/// (`include_breakdown_only = false`).
pub(crate) fn collect_effect_property_deltas(
    tables: &dyn Data,
    effect: &EffectData,
    include_breakdown_only: bool,
    out: &mut Vec<(i32, f32)>,
) {
    let push_prop = |out: &mut Vec<(i32, f32)>, p: i32, amount: f32| {
        if amount.abs() < EPSILON {
            return;
        }
        if p == ALL_ATTRIBUTES {
            for attr in 1..=6 {
                out.push((attr, amount));
            }
        } else if p > 0 {
            out.push((p, amount));
        }
    };
    match effect.kind {
        TYPE_MODIFY_PROPERTY | TYPE_DECREASE_PROPERTY => {
            for slot in 0..3 {
                let p = effect.script.ints().get(slot).copied().unwrap_or(0);
                if slot > 0 && p == 0 {
                    break;
                }
                let amount = effect.script.floats().get(slot).copied().unwrap_or(0.0);
                push_prop(out, p, amount);
            }
        }
        TYPE_MODIFY_ATTRIBUTE => {
            let p = effect.script.ints().first().copied().unwrap_or(0);
            let amount = effect.script.ints().get(1).copied().unwrap_or(0) as f32;
            push_prop(out, p, amount);
        }
        TYPE_UPKEEP if include_breakdown_only => {
            let mp = effect.script.floats().first().copied().unwrap_or(0.0);
            push_prop(out, MANA_STAMINA, mp);
            let fat = effect.script.floats().get(1).copied().unwrap_or(0.0);
            if fat > 0.0 {
                push_prop(out, PROP_FATIGUE, fat);
            }
        }
        TYPE_DAZE if include_breakdown_only => {
            out.push((ATTACK, -5.0));
            out.push((DEFENSE, -5.0));
        }
        TYPE_MODIFY_CRIT_CHANCE => {
            let p = effect.script.ints().first().copied().unwrap_or(0);
            let amount = effect.script.floats().first().copied().unwrap_or(0.0);
            push_prop(out, p, amount);
        }
        TYPE_REGENERATION => {
            let row = effect.script.ints().first().copied().unwrap_or(0);
            if row > 0 {
                for (p_col, m_col) in [("property1", "modifier1"), ("property2", "modifier2")] {
                    let p = tables.m2da_int(M2DA_EFFECT_REGENERATION, p_col, row, "").unwrap_or(0);
                    let m = tables
                        .m2da_float(M2DA_EFFECT_REGENERATION, m_col, row, "")
                        .unwrap_or(0.0);
                    push_prop(out, p, m);
                }
            }
        }
        TYPE_STUN | TYPE_SLEEP | TYPE_SLEEP_PLOT if include_breakdown_only => {
            out.push((DEXTERITY, -1000.0));
        }
        TYPE_MABARI_DOMINANCE => {
            out.push((STRENGTH, 2.0));
            out.push((WILLPOWER, 2.0));
            out.push((CONSTITUTION, 2.0));
        }
        _ => {}
    }
}

fn effect_property_delta(tables: &dyn Data, effect: &EffectData, property: i32) -> f32 {
    let mut pairs = Vec::new();
    collect_effect_property_deltas(tables, effect, true, &mut pairs);
    pairs.into_iter().filter(|&(p, _)| p == property).map(|(_, v)| v).sum()
}

/// Synthetic `effect.ability` range used by DAO's `sys_injury.AddInjury` (`500000 + injuries.gda row ID`, matched by
/// `EffectMatcher::AbilityIsInjury` at `0x00651850`).
const INJURY_ABILITY_BASE: i32 = 500_000;
const INJURY_ABILITY_RANGE: std::ops::RangeInclusive<i32> = 500_001..=500_099;
/// `abi_base.gda` row 200253 (`ITEM_SET`), stamped onto worn item-set bonus effects by `player_core.ncs`.
const ABILITY_ITEM_SET: i32 = 200_253;

/// Resolves a human-readable source name and optional timing/category tag for a non-item active effect.
fn describe_effect_source(
    world: &World,
    tables: &dyn Data,
    creature: u32,
    effect: &EffectData,
    property: i32,
    amount: f32,
) -> (String, Option<String>) {
    let eff_ability = effect_ability_id(effect);

    // 1. Injuries (`sys_injury.AddInjury` tags effects with synthetic ability ID `500000 + injury_row`).
    if INJURY_ABILITY_RANGE.contains(&eff_ability) {
        let row = eff_ability - INJURY_ABILITY_BASE;
        if let Some(name) = injury_display_name(tables, row) {
            return (name, Some(crate::i18n::tr("Injury").into_owned()));
        }
    }

    // 2. Item set bonuses (`player_core.ncs` tags effects with ability `200253` `ITEM_SET`); prefer the specific
    //    worn set name from `item_sets.gda` over the generic "Item Set Bonus" label.
    if eff_ability == ABILITY_ITEM_SET {
        if let Some(name) = match_item_set_name(world, tables, creature, property, amount) {
            return (name, Some(crate::i18n::tr("Set Bonus").into_owned()));
        }
        return (ability_display_name(tables, ABILITY_ITEM_SET), None);
    }

    // 3. Named ability (sustained mode, spell buff, talent debuff, consumable, approval bonus).
    if eff_ability > 0 {
        let name = ability_display_name(tables, eff_ability);
        return (name, effect_remaining_detail(effect));
    }

    // 4. Unlabeled injury fallback (`effect.ability == 0`) matched via `injuries.gda`.
    if let Some(name) = match_injury_name(tables, effect, property, amount) {
        return (name, Some(crate::i18n::tr("Injury").into_owned()));
    }

    // 5. Unlabeled item set bonus fallback matched via `item_sets.gda`.
    if let Some(name) = match_item_set_name(world, tables, creature, property, amount) {
        return (name, Some(crate::i18n::tr("Set Bonus").into_owned()));
    }

    // 6. Named status effect fallback when `effect.ability == 0` (e.g. scripted Disorient, Stun, Sleep, Dominance).
    let status_name = match effect.kind {
        TYPE_DAZE => Some("Disoriented"),
        TYPE_STUN => Some("Stunned"),
        TYPE_SLEEP | TYPE_SLEEP_PLOT => Some("Asleep"),
        TYPE_MABARI_DOMINANCE => Some("Dominance"),
        TYPE_REGENERATION => Some("Regeneration"),
        _ => None,
    };
    if let Some(name) = status_name {
        return (crate::i18n::tr(name).into_owned(), effect_remaining_detail(effect));
    }

    // 7. Fallback to external creator name if distinct from holder.
    if effect.creator != OBJECT_INVALID && effect.creator != creature && world.get(effect.creator).is_some() {
        return (
            object_display_name(world, tables, effect.creator, "Active Effect"),
            effect_remaining_detail(effect),
        );
    }

    (
        crate::i18n::tr("Active Effect").into_owned(),
        effect_remaining_detail(effect),
    )
}

fn injury_display_name(tables: &dyn Data, row: i32) -> Option<String> {
    if row <= 0 {
        return None;
    }
    let str_ref = injuries::name_str_ref(tables, row);
    if str_ref > 0
        && let Some(text) = tables.string(str_ref)
        && !text.is_empty()
    {
        return Some(text);
    }
    if let Some(label) = tables.m2da_string(injuries::ID, "Label", row, "")
        && !label.trim().is_empty()
        && !label.eq_ignore_ascii_case("INVALID_GUI")
        && !label.eq_ignore_ascii_case("CUT")
    {
        return Some(label.trim().to_owned());
    }
    None
}

fn prop_matches(row_prop: i32, property: i32) -> bool {
    row_prop == property || (row_prop == ALL_ATTRIBUTES && (1..=6).contains(&property))
}

fn match_injury_name(tables: &dyn Data, effect: &EffectData, property: i32, amount: f32) -> Option<String> {
    let ids = injuries::ids(tables)?;
    for row in ids {
        if row <= 0 || injuries::effect(tables, row) != effect.kind {
            continue;
        }
        let m1 = prop_matches(injuries::effect_int1(tables, row), property)
            && (injuries::effect_float1(tables, row) - amount).abs() < EPSILON;
        let m2 = prop_matches(injuries::effect_int2(tables, row), property)
            && (injuries::effect_float2(tables, row) - amount).abs() < EPSILON;
        if (m1 || m2)
            && let Some(name) = injury_display_name(tables, row)
        {
            return Some(name);
        }
    }
    None
}

fn match_item_set_name(world: &World, tables: &dyn Data, creature: u32, property: i32, amount: f32) -> Option<String> {
    // Check item sets worn by `creature` (via each equipped item's `ITEM_SET` local integer).
    let mut worn_sets = Vec::new();
    for slot in 0..equipment::EQUIPMENT_SLOTS {
        let Some((item_id, _)) = equipment::slot_item(world, creature, slot, -1) else {
            continue;
        };
        if let Some(set_id) = item_set_id(world, item_id)
            && !worn_sets.contains(&set_id)
        {
            worn_sets.push(set_id);
        }
    }
    for set_id in worn_sets {
        let m1 = prop_matches(item_sets::prop1(tables, set_id), property)
            && (item_sets::prop1_value(tables, set_id) - amount).abs() < EPSILON;
        let m2 = prop_matches(item_sets::prop2(tables, set_id), property)
            && (item_sets::prop2_value(tables, set_id) - amount).abs() < EPSILON;
        if m1 || m2 {
            let label = item_sets::label(tables, set_id);
            if !label.is_empty() {
                return Some(label);
            }
        }
    }
    None
}

/// Resolves an ability's localized name from `abi_base.NameStrRef`, handling synthetic injury ability IDs
/// (`500001..=500099`), hidden follower approval passives (`90224..=90229`), Warden's Keep Blood Power markers
/// (`310000..=310002`), class/specialization starting passives (`cla_data`), and cleaned `abi_base.Label` names
/// before falling back to `Ability #{id}`.
pub(crate) fn ability_display_name(tables: &dyn Data, ability: i32) -> String {
    if INJURY_ABILITY_RANGE.contains(&ability)
        && let Some(name) = injury_display_name(tables, ability - INJURY_ABILITY_BASE)
    {
        return name;
    }
    if (90_224..=90_229).contains(&ability) {
        return crate::i18n::tr("Approval").into_owned();
    }
    if (310_000..=310_002).contains(&ability) {
        return crate::i18n::tr("Power of Blood").into_owned();
    }
    let str_ref = abi_base::name_str_ref(tables, ability);
    if str_ref > 0
        && let Some(name) = tables.string(str_ref)
        && !name.is_empty()
    {
        return name;
    }
    if let Some(class_ids) = cla_data::ids(tables) {
        for cid in class_ids {
            if cla_data::starting_ability1(tables, cid) == Some(ability) {
                let cname = cla_data::display_name(tables, cid);
                if !cname.is_empty() {
                    return cname;
                }
            }
        }
    }
    if let Some(raw_label) = tables.m2da_string(abi_base::ID, "Label", ability, "") {
        let pretty = prettify_ability_label(&raw_label);
        if !pretty.is_empty() {
            return pretty;
        }
    }
    let id_str = ability.to_string();
    crate::i18n::trf("Ability #{0}", &[&id_str])
}

fn prettify_ability_label(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with("FOLLOWER_APP_HIDDEN_") {
        return crate::i18n::tr("Approval").into_owned();
    }
    let stripped = trimmed
        .strip_prefix("GWB_HIDDEN_")
        .or_else(|| trimmed.strip_prefix("GXA_HIDDEN_"))
        .or_else(|| trimmed.strip_prefix("ITEM_ABILITY_"))
        .or_else(|| trimmed.strip_prefix("HIDDEN_"))
        .or_else(|| trimmed.strip_prefix("ABILITY_"))
        .or_else(|| trimmed.strip_prefix("TRAIT_"))
        .or_else(|| trimmed.strip_prefix("MONSTER_"))
        .unwrap_or(trimmed);
    let stripped = stripped.strip_suffix("_PROPERTIES").unwrap_or(stripped);
    let mut out = String::new();
    for word in stripped.split('_').filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            for c in first.to_uppercase() {
                out.push(c);
            }
            for c in chars {
                for lc in c.to_lowercase() {
                    out.push(lc);
                }
            }
        }
    }
    out
}

/// Resolves an object's display name from its `LocString`, falling back to its tag or `fallback`.
fn object_display_name(world: &World, tables: &dyn Data, id: u32, fallback: &str) -> String {
    let Some(obj) = world.get(id) else {
        return crate::i18n::tr(fallback).into_owned();
    };
    let text = obj.name.get_text(|strref| tables.string(strref as i32));
    if !text.is_empty() {
        return text;
    }
    if !obj.tag.is_empty() {
        return obj.tag.clone();
    }
    crate::i18n::tr(fallback).into_owned()
}
