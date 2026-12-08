//! Saved campaign, journal, and party records.

use super::creature::creature;
use super::records::{items, vars};
use super::{NO_STRREF, model, read};

fn quests(q: Vec<read::journal::SavedQuest>) -> Vec<model::SavedQuest> {
    q.into_iter()
        .map(|q| model::SavedQuest {
            resref: q.resref,
            parent: q.parent,
            group: q.group,
            completed: q.completed,
            title: q.title.filter(|s| *s != NO_STRREF),
            text: q.text.filter(|s| *s != NO_STRREF),
            updated: Some(q.updated),
            area: q.area,
            offer_id: q.offer_id,
        })
        .collect()
}

pub(super) fn campaign(c: read::campaign::SavedCampaign) -> model::SavedCampaign {
    model::SavedCampaign {
        id: c.id,
        resource: c.resource,
        creature_time_before_decay: c.creature_time_before_decay,
        vars: vars(c.vars),
        entry_area: c.entry_area,
        entry_area_list: c.entry_area_list,
        entry_position: c.entry_position,
        entry_orientation: c.entry_orientation,
        groups: c.groups,
        journal_active: quests(c.journal_active),
        journal_completed: quests(c.journal_completed),
        journal_bare: quests(c.journal_bare),
        plot_actions: c.plot_actions,
        plot_actions_enabled: c.plot_actions_enabled,
        plot_actions_set: Some(c.plot_actions_set),
        world_map: c.world_map,
        world_map_secondary: c.world_map_secondary,
        world_map_gui: c.world_map_gui,
        world_map_pins: c.world_map_pins,
        world_map_activated: Some(c.world_map_activated),
        world_map_maps: c
            .world_map_maps
            .into_iter()
            .map(|m| model::SavedWorldMapMap {
                tag: m.tag,
                player: m.player,
                before: m.before,
                after: m.after,
            })
            .collect(),
        world_map_flashing: c.world_map_flashing,
        world_map_pin_names: c.world_map_pin_names.into_iter().filter(|p| p.2 != NO_STRREF).collect(),
        world_map_pin_last_states: c.world_map_pin_last_states,
        world_map_last_pin: c.world_map_last_pin,
        plot_destinations: c.plot_destinations,
        journal_groups: c
            .journal_groups
            .into_iter()
            .map(|g| model::SavedJournalGroup {
                resref: g.resref,
                priority: g.priority,
                open_in_current: g.open_in_current,
                open_in_completed: g.open_in_completed,
            })
            .collect(),
        journal_conversations: c.journal_conversations,
        journal_marked: c.journal_marked,
        journal_story_text: c.journal_story_text.filter(|s| *s != NO_STRREF),
        ambient_dialogs: c
            .ambient_dialogs
            .into_iter()
            .map(|b| model::SavedBark {
                owner: b.owner,
                speaker: b.speaker,
                conversation: b.conversation,
                line: b.line,
            })
            .collect(),
    }
}

pub(super) fn party(p: read::party::SavedParty) -> model::SavedParty {
    model::SavedParty {
        id: p.id,
        pool: p.pool.into_iter().map(creature).collect(),
        backpack: items(p.backpack.unwrap_or_default()),
        plot_items: items(p.plot_items.unwrap_or_default()),
        money: p.money.unwrap_or(0),
        max_items: p.max_items,
        recipes: p.recipes.unwrap_or_default(),
        // No selection is 0 in the model, as DAOLib's reader gave it (the load's step 0x15 selects none for 0).
        selected: if p.selected == read::NO_OBJECT { 0 } else { p.selected },
        leader: p.leader.unwrap_or(0),
        approval: p.approval,
        approval_desc: p.approval_desc.into_iter().filter(|a| a.1 != NO_STRREF).collect(),
        picker_gui_status: p.picker_gui_status,
        hold_positions: p.hold_positions,
        run_in_drive_mode: p.run_in_drive_mode,
        quickbar_locked: p.quickbar_locked,
        auto_level_default: p.auto_level_default,
        backpack_sort: p.backpack_sort.unwrap_or(0),
        quickbar_expand: p.quickbar_expand.unwrap_or(0.0),
        stored_items: p
            .stored_items
            .into_iter()
            .map(|s| model::SavedStoredItem {
                item: s.item,
                owner: s.owner,
                slot: s.slot,
                weapon_set: s.weapon_set,
            })
            .collect(),
        new_items: p.new_items,
        plots: p
            .plots
            .into_iter()
            .map(|p| model::SavedPlot {
                guid: p.guid,
                words: p.words,
            })
            .collect(),
        seen_lines: p.seen_lines,
        unread_codex: p.unread_codex,
    }
}
