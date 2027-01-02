//! **Detailed stats** option (`Options → Paragon → Gameplay → Detailed stats`) and dynamic tooltip breakdown engine.
//!
//! When [`DetailedStats`] is enabled (default `false`), Paragon dynamically enriches talk-table and item tooltips
//! using the live `World`, loaded M2DA tables (vanilla, DLC, or modded), and sandboxed `.ncs` script probing:
//!
//! - **Live character stat breakdowns** (`breakdown.rs`): exact per-source attribution (`Base`, attribute engine link,
//!   equipped items, active passive abilities, active effects with durations, and `Other` reconciliation) guaranteed
//!   to sum to the live total.
//! - **GDA-driven details** (`gda_details.rs`): item set bonuses (`item_sets.gda`), injury penalties (`injuries.gda`),
//!   specialization passives (`cla_data.gda`), passive abilities (`passive_abilities.gda`), and ability metadata
//!   (`abi_base.gda` cost with live fatigue adjustment, upkeep, cooldown, range, AoE).
//! - **Sandboxed `.ncs` script probing** (`probe.rs`): dry-runs active and modal ability scripts on a throwaway
//!   3-creature sandbox world (caster, ally, enemy) to extract live damage, stat modifiers, durations, scaling stats,
//!   and `HasAbility` synergy deltas (such as Shield Expertise's `+5 Defense` while Shield Defense is active).

pub mod breakdown;
pub(crate) mod dains_fixes;
mod format;
mod gda_details;
pub mod probe;
mod specs;

#[cfg(test)]
mod tests;

use std::collections::HashMap;

use paragon_types::constants::property::{
    ARMOR_PENETRATION, DEFENSE, MAINHAND_DAMAGE, MELEE_CRIT_CHANCE, OFFHAND_DAMAGE, RANGED_CRIT_CHANCE,
};

use crate::game::items::{SLOT_MAIN, SLOT_OFFHAND, equipment};
use crate::game::party::{membership, selection};
use crate::scripting::events::Scripts;
use crate::tables::abi_base;
use crate::world::World;
use crate::world::game::Data;

use self::breakdown::{
    ContributionKind, StatContribution, has_offhand_melee_weapon, item_set_id, stat_breakdown,
    stat_breakdown_with_weapon_stat, weapon_damage_breakdown,
};
pub use self::format::{
    TooltipTheme, deduplicate_breakdown_summary_lines, finalize_console_examine, format_stat_breakdown_html,
    format_stat_breakdown_titled_html, normalize_console_examine_header,
};
use self::format::{
    breakdown_header_total, escape_marker_attr, format_num, format_stat_breakdown_inline_html,
    format_stat_breakdown_titled_always_html, property_name, property_name_for_creature,
};
use self::gda_details::{
    LookupIndex, USE_TYPE_PASSIVE, ability_aoe_info, ability_cast_time_secs, ability_script_stem,
    format_injury_details, format_item_set_details, format_specialization_details,
};
use self::probe::{
    CasterSnapshot, ProbedAbility, ReverseSynergy, build_reverse_synergy_index, probe_ability, probe_passive_upgrade,
    summarize_live_effects,
};
pub use self::specs::{FORMULA_URL_PREFIX, format_formula_tooltip_html};

/// Shared DAO `properties.gda` row IDs and numeric constants used across `detailed_stats` (complementing
/// `paragon_types::constants::property`).
pub(crate) mod props {
    pub(crate) const EPSILON: f32 = 0.005;
    /// Matches `effect_modify_property_h`'s `EFFECT_MODIFY_PROPERTY_ATTRIBUTE_ALL` (attributes `1..=6`).
    pub(crate) const ALL_ATTRIBUTES: i32 = crate::game::effects::modify_property::ALL_ATTRIBUTES;

    pub(crate) const PROP_DAMAGE_TAKEN: i32 = 12;
    pub(crate) const PROP_HEALTH_REGEN: i32 = 14;
    pub(crate) const PROP_DISPLACEMENT: i32 = 16;
    pub(crate) const PROP_MISSILE_DEFLECTION: i32 = 22;
    pub(crate) const PROP_RANGED_AIM_SPEED: i32 = paragon_types::constants::property::RANGED_AIM_SPEED;
    pub(crate) const PROP_COMBAT_HEALTH_REGEN: i32 = 28;
    pub(crate) const PROP_MANA_REGEN: i32 = 29;
    pub(crate) const PROP_STAMINA_REGEN: i32 = 29;
    pub(crate) const PROP_COMBAT_MANA_REGEN: i32 = 30;
    pub(crate) const PROP_COMBAT_STAMINA_REGEN: i32 = 30;
    pub(crate) const PROP_ATTACK_SPEED: i32 = paragon_types::constants::property::ATTACK_SPEED_MODIFIER;
    pub(crate) const PROP_MENTAL_RESISTANCE: i32 = 32;
    pub(crate) const PROP_PHYSICAL_RESISTANCE: i32 = 33;
    pub(crate) const PROP_DAMAGE_BONUS: i32 = 39;
    pub(crate) const PROP_THREAT_DECREASE_RATE: i32 = 40;
    pub(crate) const PROP_FATIGUE: i32 = 41;
    pub(crate) const PROP_RES_FIRE: i32 = 42;
    pub(crate) const PROP_RES_COLD: i32 = 43;
    pub(crate) const PROP_RES_ELECTRICITY: i32 = 44;
    pub(crate) const PROP_RES_NATURE: i32 = 45;
    pub(crate) const PROP_RES_SPIRIT: i32 = 46;
    pub(crate) const PROP_SPELL_RESISTANCE: i32 = 52;
    pub(crate) const PROP_CRIT_DAMAGE: i32 = 54;
    pub(crate) const PROP_DAMAGE_BONUS_FIRE: i32 = 55;
    pub(crate) const PROP_DAMAGE_BONUS_SPIRIT: i32 = 56;
    pub(crate) const PROP_DAMAGE_BONUS_COLD: i32 = 57;
    pub(crate) const PROP_DAMAGE_BONUS_NATURE: i32 = 58;
    pub(crate) const PROP_DAMAGE_BONUS_ELECTRICITY: i32 = 59;
}

use self::props::{EPSILON, PROP_MISSILE_DEFLECTION};

/// `itemstatdefines.gda` row 5 (`CritChanceModifier`), added to crit chance by `characterrecord.gfx`.
const ITEMSTAT_CRIT_CHANCE: i32 = 5;
/// `itemstatdefines.gda` row 6 (`ArmorPenetration`), added to armor penetration by `characterrecord.gfx`.
const ITEMSTAT_ARMOR_PENETRATION: i32 = 6;

/// Cached StrRef lookups, probed ability summaries, and reverse passive synergies.
///
/// Cleared automatically on module unload (`UnloadModule`) or campaign switch so modded tables/scripts are always
/// re-read fresh.
#[derive(Clone, Debug, Default)]
pub struct DetailedStatsCache {
    index: Option<LookupIndex>,
    probed: HashMap<(i32, u64), Option<ProbedAbility>>,
    reverse_synergies: Option<HashMap<i32, Vec<ReverseSynergy>>>,
    /// Most recent `abi_base` row inspected by ActionScript (`Get2DAValue(1, id, ...)` or `DescStrRef` lookup),
    /// used to inject live `Cast Time:` into the immediately following `TooltipStrRef` template lookup.
    last_inspected_ability: Option<i32>,
}

impl DetailedStatsCache {
    pub fn clear(&mut self) {
        self.index = None;
        self.probed.clear();
        self.reverse_synergies = None;
        self.last_inspected_ability = None;
    }

    fn index(&mut self, tables: &dyn Data) -> &LookupIndex {
        self.index.get_or_insert_with(|| LookupIndex::build(tables))
    }
}

/// Engine gameplay option enabling dynamic **Detailed stats** tooltip breakdowns.
#[derive(Clone, Debug, Default, bevy_ecs::resource::Resource)]
pub struct DetailedStats {
    enabled: bool,
    cache: DetailedStatsCache,
}

impl DetailedStats {
    /// Whether detailed stat breakdowns are enabled (default `false`, preserving vanilla tooltips).
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Enables or disables detailed stat breakdowns.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Clears cached GDA indexes and probed ability summaries (e.g. on module unload or override reload).
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }
}

impl World {
    /// Whether **Detailed stats** tooltip breakdowns are enabled.
    pub fn detailed_stats(&self) -> bool {
        self.ecs().resource::<DetailedStats>().enabled()
    }

    /// Enables or disables **Detailed stats** tooltip breakdowns.
    pub fn set_detailed_stats(&mut self, enabled: bool) {
        self.ecs_mut().resource_mut::<DetailedStats>().set_enabled(enabled);
    }

    /// Clears cached detailed-stats lookup/probe entries while preserving the user's enabled toggle.
    pub fn clear_detailed_stats_cache(&mut self) {
        self.ecs_mut().resource_mut::<DetailedStats>().clear_cache();
    }

    /// Records the `abi_base` ability row currently being inspected by UI ActionScript so the immediately following
    /// ability tooltip header template (`TooltipStrRef`) can display its live cast time.
    pub fn note_inspected_ability(&mut self, ability: i32) {
        if ability > 0 {
            self.ecs_mut()
                .resource_mut::<DetailedStats>()
                .cache
                .last_inspected_ability = Some(ability);
        }
    }
}

/// Picks the creature currently being inspected on UI screens (`selected_char`, falling back to the controlled party
/// member or hero).
fn inspected_creature(world: &World, selected_char: Option<u32>) -> Option<u32> {
    let candidates = [
        selected_char,
        world.interface().selected_char,
        Some(selection::controlled(world.party_state())),
        Some(world.hero()),
    ];
    candidates
        .into_iter()
        .flatten()
        .find(|&id| id != 0 && world.properties(id).is_some())
}

/// Dynamically appends detailed stat/ability/injury/specialization breakdowns to a talk-table string when
/// [`DetailedStats`] is enabled, using [`TooltipTheme::Dark`] colors. Returns `text` unchanged when disabled or when
/// `strref` has no applicable breakdown.
pub fn annotate_tlk_string(
    world: &mut World,
    tables: &dyn Data,
    scripts: Option<&mut dyn Scripts>,
    selected_char: Option<u32>,
    strref: u32,
    text: String,
) -> String {
    annotate_tlk_string_themed(world, tables, scripts, selected_char, strref, text, TooltipTheme::Dark)
}

/// Like [`annotate_tlk_string`], with explicit [`TooltipTheme`] selection (`Parchment` for light-background screens
/// such as `abilities`, `chargen`, and `levelup`; `Dark` for dark floating tooltips).
pub fn annotate_tlk_string_themed(
    world: &mut World,
    tables: &dyn Data,
    scripts: Option<&mut dyn Scripts>,
    selected_char: Option<u32>,
    strref: u32,
    mut text: String,
    theme: TooltipTheme,
) -> String {
    if !world.detailed_stats() || strref == 0 || text.is_empty() {
        return text;
    }

    // Take cache out briefly so we can borrow `world` immutably while computing breakdowns/probes.
    let mut cache = std::mem::take(&mut world.ecs_mut().resource_mut::<DetailedStats>().cache);

    // Replace descriptive ability range labels (`Personal`, `Touch`, `Short`, `Medium`, `Long`, `Very long`)
    // with exact meter distances from `ranges.gda` (`0m`, `2.25m`, `8m`, `25m`, `35m`, `60m`).
    if let Some(&meters) = cache.index(tables).range_by_strref.get(&strref) {
        world.ecs_mut().resource_mut::<DetailedStats>().cache = cache;
        return format!("{}m", format_num(meters));
    }

    // Ability header templates (`abi_base.TooltipStrRef`, containing `<description/>`) sit above the description
    // text. Inject `Cast Time:` right before `Cooldown:` using the ability just inspected by ActionScript.
    if text.contains("<description/>") {
        if let Some(cd_idx) = text.find("<cooldown/>")
            && let Some(ability) = cache.last_inspected_ability.take()
            && abi_base::use_type(tables, ability) != Some(USE_TYPE_PASSIVE)
            && let Some(secs) = ability_cast_time_secs(world, tables, inspected_creature(world, selected_char), ability)
        {
            let ct = if secs <= 0.01 {
                "Instant".to_owned()
            } else {
                format!("{}s", format_num((secs * 10.0).round() / 10.0))
            };
            let line_start = text[..cd_idx].rfind('\n').map_or(0, |i| i + 1);
            let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
            text.insert_str(line_start, &format!("Cast Time: {ct}{nl}"));
        }
        world.ecs_mut().resource_mut::<DetailedStats>().cache = cache;
        return text;
    }

    let (prefix, suffix) = compute_tlk_annotation(world, tables, scripts, selected_char, strref, theme, &mut cache);
    world.ecs_mut().resource_mut::<DetailedStats>().cache = cache;

    if prefix.is_empty() && suffix.is_empty() {
        text
    } else if !suffix.is_empty() {
        let body = trim_trailing_breaks(&text);
        format!("{prefix}{body}{suffix}")
    } else {
        format!("{prefix}{text}")
    }
}

/// Strips trailing whitespace, `<br>` / `<br/>` tags, and dead `<itemrequirements/>` placeholders so appending a
/// `<br><br>`-prefixed `Effects` section never produces an extra blank gap on item or ability descriptions.
fn trim_trailing_breaks(mut s: &str) -> &str {
    loop {
        let trimmed = s.trim_end();
        if let Some(rest) = trimmed
            .strip_suffix("<br>")
            .or_else(|| trimmed.strip_suffix("<br/>"))
            .or_else(|| trimmed.strip_suffix("<BR>"))
            .or_else(|| trimmed.strip_suffix("<BR/>"))
            .or_else(|| trimmed.strip_suffix("<itemrequirements/>"))
        {
            s = rest;
        } else {
            return trimmed;
        }
    }
}

fn compute_tlk_annotation(
    world: &World,
    tables: &dyn Data,
    mut scripts: Option<&mut dyn Scripts>,
    selected_char: Option<u32>,
    strref: u32,
    theme: TooltipTheme,
    cache: &mut DetailedStatsCache,
) -> (String, String) {
    let creature = inspected_creature(world, selected_char);

    // Resolve StrRef category via the lazily-built GDA index.
    let (prop_row, injury_row, class_row, ability_row, tooltip_abilities) = {
        let idx = cache.index(tables);
        (
            idx.property_by_desc.get(&strref).copied(),
            idx.injury_by_tooltip.get(&strref).copied(),
            idx.class_by_desc.get(&strref).copied(),
            idx.ability_by_strref.get(&strref).copied(),
            idx.abilities_by_tooltip.get(&strref).cloned().unwrap_or_default(),
        )
    };

    // 1. Live creature stat breakdown (Armor, Defense, Attack, Resistances, Attributes, Damage + companions, etc.).
    //    Place the primary stat's breakdown directly beneath the tooltip's existing `<header>Stat</header>` (hoisting
    //    its total into the header via `<paragon-total .../>`) above the prose description so the stat name is never
    //    repeated, while compound secondary breakdowns stay beneath the description under their own headers.
    if let Some(prop) = prop_row
        && let Some(c) = creature
    {
        let mut prefix = String::new();
        let mut suffix = String::new();
        let is_dual_wield_damage = prop == MAINHAND_DAMAGE
            && has_offhand_melee_weapon(world, tables, c)
            && world.property(c, OFFHAND_DAMAGE, crate::world::properties::TOTAL) > 0.0;
        let primary_bd = match prop {
            MAINHAND_DAMAGE => weapon_damage_breakdown(world, tables, c, SLOT_MAIN, MAINHAND_DAMAGE)
                .or_else(|| stat_breakdown(world, tables, c, prop)),
            OFFHAND_DAMAGE => weapon_damage_breakdown(world, tables, c, SLOT_OFFHAND, OFFHAND_DAMAGE)
                .or_else(|| stat_breakdown(world, tables, c, prop)),
            _ => stat_breakdown(world, tables, c, prop),
        };
        if let Some(breakdown) = primary_bd {
            let primary_title = property_name_for_creature(world, tables, Some(c), prop);
            let (header_total, tone) = breakdown_header_total(&breakdown);
            let tone_attr = match tone {
                Some(true) => " tone='good'",
                Some(false) => " tone='bad'",
                None => "",
            };
            let replace_attr = if is_dual_wield_damage {
                " replace-header='1'"
            } else {
                ""
            };
            let marker = format!(
                "<paragon-total title='{}' value='{}'{tone_attr}{replace_attr}/>",
                escape_marker_attr(&primary_title),
                escape_marker_attr(&header_total)
            );
            let mut top_rows = format_stat_breakdown_inline_html(&breakdown, theme).unwrap_or_default();
            if is_dual_wield_damage
                && let Some(off_bd) = weapon_damage_breakdown(world, tables, c, SLOT_OFFHAND, OFFHAND_DAMAGE)
            {
                let off_title = property_name_for_creature(world, tables, Some(c), OFFHAND_DAMAGE);
                top_rows.push_str(&format_stat_breakdown_titled_always_html(&off_title, &off_bd, theme));
            }
            if top_rows.is_empty() {
                prefix = marker;
            } else {
                prefix = format!("{marker}{top_rows}<br><br>");
            }
        }
        // Compound tooltips on `characterrecord.gfx` display secondary stats underneath Damage (Crit Chance +
        // Armor Penetration) and Defense (Missile Deflection). Always render them as clean titled breakdown sections
        // (even when only a Base / Defense / weapon row exists) so DAO's tiny trailing summary lines are replaced.
        match prop {
            MAINHAND_DAMAGE | OFFHAND_DAMAGE => {
                let slot = if prop == OFFHAND_DAMAGE {
                    SLOT_OFFHAND
                } else {
                    SLOT_MAIN
                };
                let crit_prop = if prop == MAINHAND_DAMAGE && equipment::has_ranged_weapon(world, tables, c) {
                    RANGED_CRIT_CHANCE
                } else {
                    MELEE_CRIT_CHANCE
                };
                for (sub_prop, item_stat) in [
                    (crit_prop, ITEMSTAT_CRIT_CHANCE),
                    (ARMOR_PENETRATION, ITEMSTAT_ARMOR_PENETRATION),
                ] {
                    if let Some(sub_bd) =
                        stat_breakdown_with_weapon_stat(world, tables, c, sub_prop, Some((slot, item_stat)))
                    {
                        let title = property_name_for_creature(world, tables, Some(c), sub_prop);
                        suffix.push_str(&format_stat_breakdown_titled_always_html(&title, &sub_bd, theme));
                    }
                }
            }
            DEFENSE => {
                // `characterrecord.gfx` computes `Missile deflection = Defense + Missile_Shield`. Always show the
                // `Missile deflection (total)` section with `Defense` as its Base row so it replaces DAO's tiny
                // `Missile deflection: N` line underneath.
                if let Some(mut sub_bd) = stat_breakdown(world, tables, c, PROP_MISSILE_DEFLECTION) {
                    let def_total = world.properties(c).map_or(0.0, |p| p.total(DEFENSE));
                    if def_total.abs() >= EPSILON {
                        sub_bd.contributions.insert(
                            0,
                            StatContribution {
                                kind: ContributionKind::Base,
                                label: property_name(tables, DEFENSE),
                                amount: def_total,
                                detail: None,
                                bonus: None,
                            },
                        );
                        sub_bd.raw_total += def_total;
                        sub_bd.total += def_total;
                        if let Some(raw) = &mut sub_bd.clamped_from {
                            *raw += def_total;
                        }
                    }
                    let title = property_name_for_creature(world, tables, Some(c), PROP_MISSILE_DEFLECTION);
                    suffix.push_str(&format_stat_breakdown_titled_always_html(&title, &sub_bd, theme));
                }
            }
            _ => {}
        }
        return (prefix, suffix);
    }

    // 2. Injury modifiers (`injuries.gda`).
    if let Some(injury) = injury_row {
        return (
            String::new(),
            format_injury_details(world, tables, creature, injury, theme),
        );
    }

    // 3. Specialization passive bonuses (`cla_data.gda`).
    if let Some(class) = class_row {
        return (
            String::new(),
            format_specialization_details(world, tables, creature, class, theme),
        );
    }

    // 3b. Active status-bar icon tooltips (`portraits.gfx` / `characterrecord.gfx` EffectList `TooltipStrRef`):
    //     reuse the exact same structured ability spec pipeline as talents/quickbar tooltips (evaluated on the
    //     effect's `creator` when available so ally-cast buffs like Song of Courage or Heroic Offense reflect the
    //     caster's stats) so status icons and talent descriptions never drift out of sync. For effects without an
    //     ability spec (e.g. `Item Set Bonus` `200253` or monster debuffs), fall back to live `EffectData` summary.
    if matches!(theme, TooltipTheme::Dark | TooltipTheme::ConsolePanel) && !tooltip_abilities.is_empty() {
        let party_members = membership::members(world);
        let mut candidates = Vec::new();
        if let Some(c) = creature {
            candidates.push(c);
        }
        for &member in &party_members {
            if !candidates.contains(&member) {
                candidates.push(member);
            }
        }
        for cand in &candidates {
            if let Some((active_ability, creator)) = world.effects(*cand).and_then(|effs| {
                effs.valid()
                    .find(|e| e.ability != 0 && tooltip_abilities.contains(&e.ability))
                    .map(|e| (e.ability, e.creator))
            }) {
                let (spec_caster, filter) = if creator == 0 || creator == *cand {
                    (Some(*cand), specs::EffectScopeFilter::StatusCaster)
                } else if party_members.contains(&creator) {
                    (Some(creator), specs::EffectScopeFilter::StatusAlly)
                } else if world.creature(creator).is_some() {
                    (Some(creator), specs::EffectScopeFilter::StatusHostile)
                } else {
                    (Some(*cand), specs::EffectScopeFilter::StatusHostile)
                };
                if let Some(spec_html) = render_ability_spec_shared(
                    world,
                    tables,
                    &mut scripts,
                    spec_caster,
                    Some(*cand),
                    active_ability,
                    theme,
                    filter,
                    cache,
                ) {
                    return (String::new(), spec_html);
                }
            }
        }
        for cand in candidates {
            if let Some(live) = summarize_live_effects(world, tables, cand, &tooltip_abilities) {
                let html =
                    specs::format_probed_single_section_html(world, tables, Some(cand), &live, None, "Effects", theme);
                if !html.is_empty() {
                    return (String::new(), html);
                }
            }
        }
    }

    // 4. Ability details: prefer audited structured specs (powered by live stats, GDA tables, and targeted sandbox
    //    probes) with seamless fallback to the unified `SpecBuilder` pipeline (combining passive GDA rows, generic
    //    sandbox probes, reverse synergies, and AoE fallback into one column-aligned output).
    if let Some(ability) = ability_row {
        cache.last_inspected_ability = Some(ability);
        if let Some(spec_html) = render_ability_spec_shared(
            world,
            tables,
            &mut scripts,
            creature,
            creature,
            ability,
            theme,
            specs::EffectScopeFilter::All,
            cache,
        ) {
            return (String::new(), spec_html);
        }

        let aoe = ability_aoe_info(tables, ability);
        let snapshot = CasterSnapshot::from_world(world, creature);
        let has_script = ability_script_stem(tables, ability).is_some();

        // For passives without their own script, prefer the full reverse-synergy index (which surfaces every active
        // skill affected by the passive, grouped by active skill name and including damage deltas). Fall back to
        // `cached_probe` (`probe_passive_upgrade`) only when the reverse-synergy index found nothing.
        let reverse_synergies: Vec<ReverseSynergy> = if !has_script
            && abi_base::use_type(tables, ability) == Some(USE_TYPE_PASSIVE)
            && let Some(scripts) = scripts.as_deref_mut()
        {
            let reverse = cache
                .reverse_synergies
                .get_or_insert_with(|| build_reverse_synergy_index(world, tables, scripts));
            reverse.get(&ability).cloned().unwrap_or_default()
        } else {
            Vec::new()
        };
        let probed_opt = if reverse_synergies.is_empty() {
            cached_probe(world, tables, &mut scripts, &snapshot, ability, cache)
        } else {
            None
        };

        let effective_aoe = aoe
            .filter(|_| abi_base::aoe_idx(tables, ability) <= 0 || probed_opt.as_ref().is_none_or(|p| p.spawned_aoe));
        let out = specs::format_fallback_ability_html(
            world,
            tables,
            creature,
            &snapshot,
            ability,
            probed_opt.as_ref(),
            &reverse_synergies,
            effective_aoe,
            theme,
        );
        return (String::new(), out);
    }

    (String::new(), String::new())
}

/// Cap cached `(ability, snapshot_hash)` probe entries so long playthroughs never grow unboundedly.
const MAX_PROBED_CACHE_ENTRIES: usize = 512;

fn cached_probe(
    world: &World,
    tables: &dyn Data,
    scripts: &mut Option<&mut dyn Scripts>,
    snapshot: &CasterSnapshot,
    ability: i32,
    cache: &mut DetailedStatsCache,
) -> Option<ProbedAbility> {
    let has_script = ability_script_stem(tables, ability).is_some();
    if let Some(scripts) = scripts.as_deref_mut() {
        let key = (ability, snapshot.hash);
        if cache.probed.len() >= MAX_PROBED_CACHE_ENTRIES && !cache.probed.contains_key(&key) {
            cache.probed.clear();
        }
        if has_script {
            cache
                .probed
                .entry(key)
                .or_insert_with(|| probe_ability(world, tables, scripts, snapshot, ability))
                .clone()
        } else if abi_base::prereq_ability(tables, ability) > 0 {
            cache
                .probed
                .entry(key)
                .or_insert_with(|| probe_passive_upgrade(world, tables, scripts, snapshot, ability))
                .clone()
        } else {
            None
        }
    } else {
        None
    }
}

/// Shared structured-spec renderer used by both talent/quickbar tooltips and active status-bar icons so they never
/// diverge.
#[allow(clippy::too_many_arguments)]
fn render_ability_spec_shared(
    world: &World,
    tables: &dyn Data,
    scripts: &mut Option<&mut dyn Scripts>,
    creature: Option<u32>,
    label_creature: Option<u32>,
    ability: i32,
    theme: TooltipTheme,
    filter: specs::EffectScopeFilter,
    cache: &mut DetailedStatsCache,
) -> Option<String> {
    let snapshot = CasterSnapshot::from_world(world, creature);
    let probed_opt = cached_probe(world, tables, scripts, &snapshot, ability, cache);
    specs::format_ability_spec_html_scoped(
        world,
        tables,
        creature,
        label_creature,
        &snapshot,
        ability,
        probed_opt.as_ref(),
        theme,
        filter,
    )
}

/// Returns the formatted `Set Bonus` section HTML (`item_sets.gda`) for an item when [`DetailedStats`] is enabled, or
/// an empty string when disabled or when the item does not belong to a set.
///
/// Items declare membership in an equipment set via their `ITEM_SET` local integer variable (checked by
/// `player_core.ncs`). Kept separate from the item's flavor `Description` so UI movies place `Set Bonus` in its own
/// section after requirements, stats, properties, and runes.
pub fn item_set_bonus_html(world: &World, tables: &dyn Data, item_id: u32, theme: TooltipTheme) -> String {
    if !world.detailed_stats() {
        return String::new();
    }
    let Some(set_id) = item_set_id(world, item_id) else {
        return String::new();
    };
    format_item_set_details(world, tables, inspected_creature(world, None), set_id, theme)
}
