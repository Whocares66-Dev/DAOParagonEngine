//! GDA-driven detail lookups and formatting for properties, abilities, passives, specializations, injuries, and item
//! sets. All data is read dynamically from the currently loaded M2DA tables so modded values are always reflected.

use std::collections::HashMap;

use crate::game::combat::ability::{AbilityRow, conjure_seconds};
use crate::tables::{abi_base, cla_data, injuries, item_sets, passive_abilities, persistent, properties, ranges};
use crate::world::World;
use crate::world::creature::appearance;
use crate::world::game::Data;

use super::format::{
    TooltipTheme, colored_delta, format_num, format_property_delta, format_row_label, format_section_html,
    property_name, property_name_for_creature,
};

/// Hash of `properties.gda`'s extended CharGen/LevelUp attribute description StrRef column (col 9, `396047..396052`).
const PROPERTIES_CHARGEN_DESC_HASH: i32 = 0xA73C_37ED_u32 as i32;

/// Hash of `abi_base.gda`'s active status-indicator tooltip description StrRef column (col 5, e.g. `379252` for Shield
/// Wall's effect-bar hover text, `379265` for Precise Striking, `379245` for Rock Armor).
const ABI_EFFECT_TOOLTIP_HASH: i32 = 0x2D67_8F38_u32 as i32;

/// `abi_base.gda` `UseType` values: 1 activated spell, 2 sustained/modal, 3 passive, 4 activated talent.
pub(crate) const USE_TYPE_SPELL_ACTIVATED: i32 = 1;
pub(crate) const USE_TYPE_SUSTAINED: i32 = 2;
pub(crate) const USE_TYPE_PASSIVE: i32 = 3;
pub(crate) const USE_TYPE_ACTIVATED: i32 = 4;

/// `abi_base.gda` `AOE_Type` value for cone AoEs (`AOE_Param1` = angle in degrees, `AOE_Param2` = length in meters).
pub(crate) const AOE_CONE: i32 = 2;

/// Reverse lookup index mapping talk-table StrRefs to their owning GDA rows.
#[derive(Clone, Debug, Default)]
pub(crate) struct LookupIndex {
    pub(crate) property_by_desc: HashMap<u32, i32>,
    pub(crate) injury_by_tooltip: HashMap<u32, i32>,
    pub(crate) class_by_desc: HashMap<u32, i32>,
    pub(crate) ability_by_strref: HashMap<u32, i32>,
    /// All `abi_base` ability IDs sharing a given `TooltipStrRef`, used to inspect live active effects on status-bar
    /// icons (Item Set Bonus, buffs, debuffs, potions, poisons, auras).
    pub(crate) abilities_by_tooltip: HashMap<u32, Vec<i32>>,
    /// `ranges.gda` `StrID` -> `PrimaryRange` in meters (`Personal` -> `0m`, `Touch` -> `2.25m`, `Short` -> `8m`,
    /// `Medium` -> `25m`, `Long` -> `35m`, `Very long` -> `60m`). Symbolic non-distance labels like `Allies` are
    /// excluded so they stay readable.
    pub(crate) range_by_strref: HashMap<u32, f32>,
}

impl LookupIndex {
    /// Builds the StrRef lookup index once from the active M2DA tables.
    pub(crate) fn build(tables: &dyn Data) -> Self {
        let mut index = Self::default();

        // 1. Creature properties (`properties.gda` DescStrID and CharGen/LevelUp desc column).
        for row in properties::row_ids_or_index(tables) {
            if row <= 0 {
                continue;
            }
            let desc = properties::desc_str_id(tables, row);
            if desc > 0 {
                index.property_by_desc.entry(desc as u32).or_insert(row);
            }
            if let Some(ext) = tables.m2da_int_hashed(properties::ID, PROPERTIES_CHARGEN_DESC_HASH, row)
                && ext > 0
            {
                index.property_by_desc.entry(ext as u32).or_insert(row);
            }
        }

        // 2. Injuries (`injuries.gda` TooltipStrRef).
        if let Some(ids) = injuries::ids(tables) {
            for row in ids {
                if row <= 0 {
                    continue;
                }
                let tip = injuries::tooltip_str_ref(tables, row);
                if tip > 0 {
                    index.injury_by_tooltip.entry(tip as u32).or_insert(row);
                }
            }
        }

        // 3. Specializations / classes (`cla_data.gda` DescStrRef with a starting passive ability).
        if let Some(ids) = cla_data::ids(tables) {
            for row in ids {
                if row <= 0 {
                    continue;
                }
                let desc = cla_data::desc_str_ref(tables, row);
                let starting = cla_data::starting_ability1(tables, row).unwrap_or(0);
                if desc > 0 && starting > 0 {
                    index.class_by_desc.entry(desc as u32).or_insert(row);
                }
            }
        }

        // 4. Abilities (`abi_base.gda` DescStrRef first; unique TooltipStrRefs second).
        let mut tooltip_counts: HashMap<u32, (i32, usize)> = HashMap::new();
        for id in abi_base::ordered_ids(tables) {
            if id <= 0 {
                continue;
            }
            let desc = abi_base::desc_str_ref(tables, id);
            if desc > 0 {
                index
                    .ability_by_strref
                    .entry(desc as u32)
                    .and_modify(|existing| {
                        // Prefer player-facing abilities over monster abilities if two rows share a StrRef.
                        if is_monster_script(tables, *existing) && !is_monster_script(tables, id) {
                            *existing = id;
                        }
                    })
                    .or_insert(id);
            }
            let tip = abi_base::tooltip_str_ref(tables, id);
            if tip > 0 {
                let list = index.abilities_by_tooltip.entry(tip as u32).or_default();
                if !list.contains(&id) {
                    list.push(id);
                }
                tooltip_counts
                    .entry(tip as u32)
                    .and_modify(|(_, count)| *count += 1)
                    .or_insert((id, 1));
            }
            if let Some(effect_tip) = tables.m2da_int_hashed(abi_base::ID, ABI_EFFECT_TOOLTIP_HASH, id)
                && effect_tip > 0
            {
                let list = index.abilities_by_tooltip.entry(effect_tip as u32).or_default();
                if !list.contains(&id) {
                    list.push(id);
                }
            }
        }
        for (strref, (id, count)) in tooltip_counts {
            if count == 1 {
                index.ability_by_strref.entry(strref).or_insert(id);
            }
        }

        // 5. Ability ranges (`ranges.gda` StrID -> PrimaryRange meters, keeping symbolic labels like "Allies").
        for id in ranges::ordered_ids(tables) {
            let str_id = ranges::str_id(tables, id);
            if str_id <= 0 || ranges::label(tables, id).eq_ignore_ascii_case("SpellRngParty") {
                continue;
            }
            index
                .range_by_strref
                .entry(str_id as u32)
                .or_insert_with(|| ranges::primary_range(tables, id));
        }

        index
    }
}

/// Computes an ability's total cast time in seconds (conjure wind-up from `ConjureAnim` + `Speed` + cast animation
/// impact/launch time from `CastAnim` `.evt` / `.ani`), returning `None` when the ability row cannot be read.
pub(crate) fn ability_cast_time_secs(
    world: &World,
    tables: &dyn Data,
    creature: Option<u32>,
    ability: i32,
) -> Option<f32> {
    const FALLBACK_TREES: &[&str] = &[
        "bow",
        "cbow",
        "OW",
        "WS",
        "DW",
        "TW",
        "Staff",
        "combat_humanoid",
        "humanoid",
    ];
    let row = AbilityRow::read(tables, ability)?;
    let (app, gender) = creature
        .and_then(|c| {
            let app = world.model_state(c).map_or(0, |m| m.appearance);
            let gender = appearance::gender(world.creature(c));
            (app > 0).then_some((app, gender.max(1)))
        })
        .unwrap_or((1, 1));

    let cond = abi_base::conditions(tables, ability);
    let weapon_trees: &[&str] = if cond & 0x40 != 0 {
        &["DW"]
    } else if cond & 0x80 != 0 {
        &["TW"]
    } else if cond & 0x02 != 0 {
        &["WS"]
    } else if cond & 0x04 != 0 {
        // Prefer crossbow (`cbow.anb`) if the inspected creature currently wields one; otherwise bow (`bow.anb`).
        let is_cbow = creature
            .and_then(|c| crate::game::items::equipment::slot_item(world, c, 0, -1))
            .is_some_and(|(_, item)| {
                crate::tables::bitm_base::wield_model(tables, item.base_item)
                    .to_ascii_lowercase()
                    .starts_with("cbow")
            });
        if is_cbow { &["cbow", "bow"] } else { &["bow", "cbow"] }
    } else {
        &[]
    };
    let tree_len = |trees: &[&str], anim: i32| {
        trees.iter().find_map(|tree| {
            let clip = tables.tree_clip(tree, anim)?;
            tables.clip_length(&clip)
        })
    };
    let anim_len = |anim: i32| {
        tree_len(weapon_trees, anim)
            .or_else(|| tables.animation_length(app, gender, anim))
            .or_else(|| tables.animation_length(1, 1, anim))
            .or_else(|| tree_len(FALLBACK_TREES, anim))
    };

    let conj_secs = if row.conjure_anim > 0 {
        let start_len = anim_len(row.conjure_anim).unwrap_or(0.0);
        let loop_len = row.conjure_loop_anim(tables).and_then(anim_len);
        let loops = row.conjure_loops(tables);
        conjure_seconds(start_len, loop_len, loops, 0.0)
    } else {
        0.0
    };

    let cast_secs = if row.cast_anim > 0 {
        let tree_time = |trees: &[&str]| {
            trees.iter().find_map(|tree| {
                let clip = tables.tree_clip(tree, row.cast_anim)?;
                tables.clip_cast_seconds(&clip)
            })
        };
        tree_time(weapon_trees)
            .or_else(|| tables.anim_cast_seconds(app, gender, row.cast_anim))
            .or_else(|| tables.anim_cast_seconds(1, 1, row.cast_anim))
            .or_else(|| tree_time(FALLBACK_TREES))
            .unwrap_or(0.0)
    } else {
        0.0
    };

    // Archery shot talents (`abi_base.Flags & 1 != 0`, e.g. Arrow of Slaying, Pinning Shot, Critical Shot,
    // Crippling Shot, Scattershot, Shattering Shot) have `ConjureAnim == 0` and `CastAnim == 0`; instead the engine
    // runs `QueueAimFireIfSeen` (`0x007A4DD0`): Aim (`249`) + `ability_core.ncs` `SetAimLoopDuration(1.5s)` + Fire (`243`).
    let aim_fire_secs = if row.flags & 1 != 0 && row.conjure_anim == 0 && row.cast_anim == 0 {
        let aim_len = anim_len(crate::game::swing::AIM).unwrap_or(1.5);
        let fire_secs = weapon_trees
            .iter()
            .chain(FALLBACK_TREES.iter())
            .find_map(|tree| {
                let clip = tables.tree_clip(tree, crate::game::swing::FIRE)?;
                tables.clip_cast_seconds(&clip)
            })
            .unwrap_or(0.0);
        aim_len + 1.5 + fire_secs
    } else {
        0.0
    };

    Some((conj_secs + cast_secs + aim_fire_secs).max(0.0))
}

fn is_monster_script(tables: &dyn Data, ability: i32) -> bool {
    abi_base::spell_script(tables, ability)
        .to_ascii_lowercase()
        .starts_with("monster_")
}

/// Formats GDA-derived details for an injury (`injuries.gda`).
pub(crate) fn format_injury_details(
    world: &World,
    tables: &dyn Data,
    creature: Option<u32>,
    row: i32,
    theme: TooltipTheme,
) -> String {
    let mut rows = Vec::new();
    for (prop, val) in [
        (injuries::effect_int1(tables, row), injuries::effect_float1(tables, row)),
        (injuries::effect_int2(tables, row), injuries::effect_float2(tables, row)),
    ] {
        if prop > 0 && val.abs() >= 0.005 {
            let (delta, good) = format_property_delta(prop, val);
            rows.push((
                format_row_label(&property_name_for_creature(world, tables, creature, prop), None, theme),
                colored_delta(&delta, good, theme),
                delta,
            ));
        }
    }
    format_section_html("Effects", &rows, theme)
}

/// Formats specialization passive stat bonuses from `cla_data.StartingAbility1` -> `passive_abilities.gda`.
pub(crate) fn format_specialization_details(
    world: &World,
    tables: &dyn Data,
    creature: Option<u32>,
    class_row: i32,
    theme: TooltipTheme,
) -> String {
    let starting = cla_data::starting_ability1(tables, class_row).unwrap_or(0);
    if starting <= 0 {
        return String::new();
    }
    let rows = passive_rows(world, tables, creature, starting, theme);
    format_section_html("Specialization Bonus", &rows, theme)
}

/// Formats item set bonuses dynamically from `item_sets.gda` (`Prop1`/`Prop1Value`, `Prop2`/`Prop2Value`),
/// matching `player_core.ncs`: non-zero values apply `EffectModifyProperty(prop, val)`, while zero values apply
/// `Effect(prop)` (e.g. `1050` `EFFECT_TYPE_FLANK_IMMUNITY`).
pub(crate) fn format_item_set_details(tables: &dyn Data, set_id: i32, theme: TooltipTheme) -> String {
    if set_id <= 0 {
        return String::new();
    }
    let mut rows = Vec::new();
    for (prop, val) in [
        (item_sets::prop1(tables, set_id), item_sets::prop1_value(tables, set_id)),
        (item_sets::prop2(tables, set_id), item_sets::prop2_value(tables, set_id)),
    ] {
        if prop <= 0 {
            continue;
        }
        if val.abs() >= 0.005 {
            let (delta, good) = format_property_delta(prop, val);
            rows.push((
                format_row_label(&property_name(tables, prop), None, theme),
                colored_delta(&delta, good, theme),
                delta,
            ));
        } else if let Some(immunity) = super::probe::immunity_label(prop) {
            let localized = crate::i18n::tr(immunity);
            rows.push((
                format_row_label(&crate::i18n::tr("Immunity"), None, theme),
                colored_delta(&localized, true, theme),
                localized.into_owned(),
            ));
        }
    }
    format_section_html("Set Bonus", &rows, theme)
}

/// Extracts the ability's AoE label (`"Radius"` or `"Cone Length"`) and meters from `persistent.gda` / `AOE_Param1`
/// (`AOE_Param2` for cones, since `AOE_Param1` stores cone angle in degrees), or `None` when not an area effect.
pub(crate) fn ability_aoe_info(tables: &dyn Data, ability: i32) -> Option<(&'static str, f32)> {
    let aoe_idx = abi_base::aoe_idx(tables, ability);
    let is_cone = aoe_idx <= 0 && abi_base::aoe_type(tables, ability) == Some(AOE_CONE);
    let aoe_radius = if aoe_idx > 0 {
        persistent::radius(tables, aoe_idx)
    } else if is_cone {
        let len = abi_base::aoe_param2(tables, ability);
        if len > 0.0 {
            len
        } else {
            abi_base::aoe_param1(tables, ability)
        }
    } else {
        abi_base::aoe_param1(tables, ability)
    };
    if aoe_radius <= 0.0 {
        return None;
    }
    let label = if is_cone { "Cone length" } else { "Radius" };
    Some((label, aoe_radius))
}

/// Extracts the ability's cone angle in degrees when `AOE_Type == 2` (`AOE_Param1` stores full cone width in degrees,
/// halved by `Geometry::InCone2D`), or `None` when not a cone.
pub(crate) fn ability_cone_angle(tables: &dyn Data, ability: i32) -> Option<f32> {
    if abi_base::aoe_idx(tables, ability) <= 0 && abi_base::aoe_type(tables, ability) == Some(AOE_CONE) {
        let angle = abi_base::aoe_param1(tables, ability);
        if angle > 0.0 && abi_base::aoe_param2(tables, ability) > 0.0 {
            return Some(angle);
        }
    }
    None
}

/// Formats passive property bonuses (`passive_abilities.gda`) for an ability. Cost, upkeep, fatigue, cooldown, and
/// range are intentionally omitted because DAO already renders them at the top of both the Talents menu and ability
/// tooltips. AoE radius is folded directly into the probed `Effects` block (or emitted as a fallback when no script
/// effects exist).
pub(crate) fn format_ability_gda_details(
    world: &World,
    tables: &dyn Data,
    creature: Option<u32>,
    ability: i32,
    include_aoe_fallback: bool,
    theme: TooltipTheme,
) -> String {
    let mut rows = passive_rows(world, tables, creature, ability, theme);
    if include_aoe_fallback && let Some((label, radius)) = ability_aoe_info(tables, ability) {
        let val = format!("{}m", format_num(radius));
        rows.push((crate::i18n::tr(label).into_owned(), val.clone(), val));
        if let Some(angle) = ability_cone_angle(tables, ability) {
            let aval = format!("{}°", format_num(angle));
            rows.push((crate::i18n::tr("Cone angle").into_owned(), aval.clone(), aval));
        }
    }
    let title = if include_aoe_fallback && abi_base::passive_id(tables, ability) <= 0 {
        super::specs::default_section_title(tables, ability)
    } else {
        "Effects (Self)"
    };
    format_section_html(title, &rows, theme)
}

/// Extracts formatted `(property_html, value_html, plain_value)` rows from `ability`'s `Passive_ID` row in
/// `passive_abilities.gda`.
pub(crate) fn passive_rows(
    world: &World,
    tables: &dyn Data,
    creature: Option<u32>,
    ability: i32,
    theme: TooltipTheme,
) -> Vec<(String, String, String)> {
    let row = abi_base::passive_id(tables, ability);
    if row <= 0 {
        return Vec::new();
    }
    let cond = passive_abilities::conditional(tables, row);
    let cond_tag = weapon_style_condition_label(cond);
    let mut rows = Vec::new();
    for (prop, amount) in passive_abilities::pairs(tables, row) {
        let Some(val) = amount.filter(|_| prop > 0) else {
            break;
        };
        if val.abs() < 0.005 {
            continue;
        }
        let label = format_row_label(&property_name_for_creature(world, tables, creature, prop), None, theme);
        let (delta, good) = format_property_delta(prop, val);
        rows.push((label, colored_delta(&delta, good, theme), delta));
        if let Some(tag) = &cond_tag {
            rows.push((format!("  ({tag})"), String::new(), String::new()));
        }
    }
    rows
}

fn weapon_style_condition_label(mask: i32) -> Option<String> {
    if mask == 0 {
        return None;
    }
    let mut styles = Vec::new();
    if mask & 1 != 0 {
        styles.push(crate::i18n::tr("Single weapon").into_owned());
    }
    if mask & 2 != 0 {
        styles.push(crate::i18n::tr("Weapon & shield").into_owned());
    }
    if mask & 4 != 0 {
        styles.push(crate::i18n::tr("Two-handed").into_owned());
    }
    if mask & 8 != 0 {
        styles.push(crate::i18n::tr("Dual weapons").into_owned());
    }
    if mask & 16 != 0 {
        styles.push(crate::i18n::tr("Ranged / staff").into_owned());
    }
    (!styles.is_empty()).then(|| styles.join(", "))
}
