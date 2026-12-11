//! Saved creature records and their statistics, portraits, and tactics.

use super::records::{command, commands, effects, items, subactions, vars};
use super::{IDENTITY, NO_STRREF, NO_TEAM, model, read};

/// The importance the creature loader takes where the field is absent or unset (paragon-formats'
/// `SavedCreature::importance`).
const LOADER_IMPORTANCE: i32 = -1;

/// An unset slot's raw value (`IsFieldUnset` 0x004DB240: every byte 0xFF), read as a dword.
const UNSET_I32: i32 = -1;

fn stats(s: Vec<read::creature::Stat>) -> Vec<model::Stat> {
    s.into_iter()
        .map(|s| model::Stat {
            property: s.property,
            base: s.base.unwrap_or(0.0),
            modifier: s.modifier.unwrap_or(0.0),
            current: s.current,
            regen: s.regen,
            combat_regen: s.combat_regen,
        })
        .collect()
}

fn tactic_entries(e: Vec<read::creature::SavedTacticEntry>) -> Vec<model::SavedTacticEntry> {
    e.into_iter()
        .map(|e| model::SavedTacticEntry {
            target_object: e.target_object,
            condition_object: e.condition_object,
            enabled: e.enabled,
            target: e.target,
            condition: e.condition,
            command: e.command,
            command_param: e.command_param,
            item_tag: e.item_tag,
            item_resref: e.item_resref,
        })
        .collect()
}

/// The hero's portrait camera where its distance is there, as DAOLib's reader gave one; each other field 0 where none.
fn portrait(p: Option<read::creature::SavedPortrait>) -> Option<model::SavedPortrait> {
    let p = p.filter(|p| p.distance.is_some())?;
    let f = |v: Option<f32>| v.unwrap_or(0.0);
    Some(model::SavedPortrait {
        pitch: f(p.pitch),
        yaw: f(p.yaw),
        tint: f(p.tint),
        expression: f(p.expression),
        distance: f(p.distance),
        position_h: f(p.position_h),
        position_v: f(p.position_v),
    })
}

pub(super) fn creature(c: read::creature::SavedCreature) -> model::SavedCreature {
    let a = c.appearance;
    model::SavedCreature {
        plot_giver: c.plot_giver.unwrap_or(false),
        id: c.id.unwrap_or(0),
        template: c.template.unwrap_or_default(),
        tag: c.tag.unwrap_or_default(),
        position: c.position.unwrap_or_default(),
        orientation: c.orientation.unwrap_or(IDENTITY),
        active: c.active.unwrap_or(false),
        follower_state: c.follower_state.unwrap_or(0),
        event_script: c.event_script.unwrap_or_default(),
        name_strref: c.name_strref.filter(|s| *s != NO_STRREF),
        name: c.name.filter(|n| !n.is_empty()),
        immortal: c.immortal.unwrap_or(false),
        plot: c.plot.unwrap_or(false),
        group: c.group.unwrap_or(0),
        team: c.team.unwrap_or(NO_TEAM),
        race: c.race.unwrap_or(0),
        rank: c.rank.unwrap_or(0),
        importance: c.importance.unwrap_or(LOADER_IMPORTANCE),
        no_perm_death: c.no_perm_death.unwrap_or(false),
        no_perm_death_absent: c.no_perm_death.is_none(),
        time_since_death: c.time_since_death.unwrap_or(UNSET_I32),
        time_since_death_absent: c.time_since_death.is_none(),
        body_bag_id: c.body_bag_id.filter(|&v| v != 0 && v != read::NO_OBJECT),
        stealth: c.stealth.unwrap_or(0),
        items_scaled: c.items_scaled.unwrap_or(false),
        can_level_up: c.can_level_up.unwrap_or(0),
        controllable: c.controllable.unwrap_or(false),
        interactive: c.interactive.unwrap_or(false),
        trackable: c.trackable.unwrap_or(false),
        non_party: c.non_party.unwrap_or(false),
        follower_substate: c.follower_substate.unwrap_or(0),
        follower_locked: c.follower_locked.unwrap_or(false),
        follower_follow: c.follower_follow.unwrap_or(false),
        roam_radius: c.roam_radius.unwrap_or(0.0),
        roam_center: c.roam_center.unwrap_or_default(),
        pool_name: c.pool_name.unwrap_or_default(),
        pool_available: c.pool_available,
        has_stats: c.has_stats,
        spells: c.spells,
        talents: c.talents,
        skills: c.skills,
        modal_abilities: c.modal_abilities,
        stats: stats(c.stats),
        heroic_stats: stats(c.heroic_stats),
        heroic_party_stats: stats(c.heroic_party_stats),
        quickslots: c
            .quickslots
            .into_iter()
            .map(|q| model::Quickslot {
                ability: q.ability,
                item_tag: q.item_tag,
                template: q.template,
                number: q.number,
                bar: q.bar,
            })
            .collect(),
        has_quickbar: c.has_quickbar,
        current_quickbar: c.current_quickbar.unwrap_or(0),
        quickbar_locked: c.quickbar_locked.unwrap_or(false),
        auto_level_up: c.auto_level_up.unwrap_or(0),
        module_names: c.module_names.unwrap_or_default(),
        module_overrides: c.module_overrides.unwrap_or_default(),
        appearance: model::SavedAppearance {
            kind: a.kind,
            gender: a.gender,
            original: a.original,
            gore: a.gore.unwrap_or(0.0),
            decapitated: a.decapitated.unwrap_or(false),
            heraldry: a.heraldry.unwrap_or_default(),
            morph_name: a.morph_name.unwrap_or_default(),
        },
        equipment_set: c.equipment_set.unwrap_or(0),
        equipment: items(c.equipment.unwrap_or_default()),
        backpack: items(c.backpack.unwrap_or_default()),
        plot_items: items(c.plot_items.unwrap_or_default()),
        money: c.money.unwrap_or(0),
        effects: effects(c.effects),
        vars: vars(c.vars),
        morph: c.morph,
        sound_set: c.sound_set.unwrap_or_default(),
        class_ranks: c.class_ranks.unwrap_or_default(),
        commands: commands(c.commands),
        current_command: c.current_command.map(command),
        current_subactions: subactions(c.current_subactions),
        tactics: c.tactics.map(|t| model::SavedTactics {
            enabled: t.enabled,
            dirty: t.dirty,
            preset_type: t.preset_type,
            preset_index: t.preset_index,
            entries: tactic_entries(t.entries),
            preset_list: t.preset_list,
            custom: t.custom.into_iter().map(tactic_entries).collect(),
        }),
        portrait: portrait(c.portrait),
        looping_animation: c.looping_animation,
    }
}
