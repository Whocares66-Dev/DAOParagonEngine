use super::creature::{creature, opt_items};
use super::overlay::{overlay_no_strref, overlay_opt};
use super::state::vars;
use super::{IdAlloc, NO_OBJECT, fmt};
use crate::save::{
    NO_STRREF, SavedBark, SavedCampaign, SavedJournalGroup, SavedParty, SavedPlot, SavedQuest, SavedStoredItem,
    SavedWorldMapMap,
};

fn quests(list: &[SavedQuest], base: &[fmt::journal::SavedQuest]) -> Vec<fmt::journal::SavedQuest> {
    list.iter()
        .enumerate()
        .map(|(idx, q)| {
            let b = base.get(idx).filter(|x| x.resref == q.resref);
            fmt::journal::SavedQuest {
                resref: q.resref.clone(),
                parent: q.parent.clone(),
                group: q.group.clone(),
                completed: q.completed,
                title: overlay_no_strref(b.and_then(|x| x.title), q.title),
                text: overlay_no_strref(b.and_then(|x| x.text), q.text),
                updated: q.updated.unwrap_or(false),
                area: q.area.clone(),
                offer_id: q.offer_id.clone(),
            }
        })
        .collect()
}

pub(super) fn campaign(c: &SavedCampaign, base: &fmt::campaign::SavedCampaign) -> fmt::campaign::SavedCampaign {
    let world_map_activated = match &c.world_map_activated {
        Some(list) => list.clone(),
        None => c
            .world_map_pins
            .iter()
            .filter(|(_, _, state)| *state != 1)
            .map(|(m, t, _)| (m.clone(), t.clone()))
            .collect(),
    };
    let mut world_map_pin_names = c.world_map_pin_names.clone();
    for (m, t, sr) in &base.world_map_pin_names {
        if *sr == NO_STRREF
            && c.world_map_pins.iter().any(|(pm, pt, _)| pm == m && pt == t)
            && !world_map_pin_names.iter().any(|(nm, nt, _)| nm == m && nt == t)
        {
            world_map_pin_names.push((m.clone(), t.clone(), *sr));
        }
    }
    fmt::campaign::SavedCampaign {
        id: c.id,
        resource: c.resource.clone(),
        creature_time_before_decay: c.creature_time_before_decay,
        vars: vars(&c.vars),
        entry_area: c.entry_area.clone(),
        entry_area_list: c.entry_area_list.clone(),
        entry_position: c.entry_position,
        entry_orientation: c.entry_orientation,
        groups: c.groups.clone(),
        journal_active: quests(&c.journal_active, &base.journal_active),
        journal_completed: quests(&c.journal_completed, &base.journal_completed),
        journal_bare: quests(&c.journal_bare, &base.journal_bare),
        plot_actions: c.plot_actions.clone(),
        plot_actions_enabled: c.plot_actions_enabled,
        plot_actions_set: c.plot_actions_set.unwrap_or(0),
        world_map: c.world_map.clone(),
        world_map_secondary: c.world_map_secondary.clone(),
        world_map_gui: c.world_map_gui,
        world_map_pins: c.world_map_pins.clone(),
        world_map_activated,
        world_map_maps: c
            .world_map_maps
            .iter()
            .map(|m: &SavedWorldMapMap| fmt::world_map::SavedWorldMapMap {
                tag: m.tag.clone(),
                player: m.player.clone(),
                before: m.before.clone(),
                after: m.after.clone(),
            })
            .collect(),
        world_map_flashing: c.world_map_flashing.clone(),
        world_map_pin_names,
        world_map_pin_last_states: c.world_map_pin_last_states.clone(),
        world_map_last_pin: c.world_map_last_pin,
        plot_destinations: c.plot_destinations.clone(),
        journal_groups: c
            .journal_groups
            .iter()
            .map(|g: &SavedJournalGroup| fmt::journal::SavedJournalGroup {
                resref: g.resref.clone(),
                priority: g.priority,
                open_in_current: g.open_in_current,
                open_in_completed: g.open_in_completed,
            })
            .collect(),
        journal_conversations: c.journal_conversations.clone(),
        journal_marked: c.journal_marked.clone(),
        journal_story_text: overlay_no_strref(base.journal_story_text, c.journal_story_text),
        ambient_dialogs: c
            .ambient_dialogs
            .iter()
            .map(|b: &SavedBark| fmt::campaign::SavedBark {
                owner: b.owner,
                speaker: b.speaker,
                conversation: b.conversation.clone(),
                line: b.line,
            })
            .collect(),
    }
}

pub(super) fn party(
    p: &SavedParty,
    base: Option<&fmt::party::SavedParty>,
    alloc: &mut IdAlloc,
) -> fmt::party::SavedParty {
    let hb = base.is_some();
    let base_pool = base.map_or(&[][..], |b| b.pool.as_slice());
    let selected = if hb && base.is_some_and(|b| b.selected == NO_OBJECT) && p.selected == 0 {
        NO_OBJECT
    } else {
        p.selected
    };
    let mut approval_desc = p.approval_desc.clone();
    if let Some(b) = base {
        for &(id, sr) in &b.approval_desc {
            if sr == NO_STRREF
                && p.approval.iter().any(|&(aid, _)| aid == id)
                && !approval_desc.iter().any(|&(did, _)| did == id)
            {
                approval_desc.push((id, sr));
            }
        }
    }
    fmt::party::SavedParty {
        id: p.id,
        pool: p
            .pool
            .iter()
            .map(|c| {
                let b = (c.id != 0)
                    .then(|| base_pool.iter().find(|x| x.id == Some(c.id)))
                    .flatten();
                creature(c, b, alloc, false)
            })
            .collect(),
        backpack: opt_items(hb, base.and_then(|b| b.backpack.as_ref()), &p.backpack, alloc),
        plot_items: opt_items(hb, base.and_then(|b| b.plot_items.as_ref()), &p.plot_items, alloc),
        money: overlay_opt(hb, base.and_then(|b| b.money.as_ref()), p.money, &0),
        max_items: p.max_items,
        recipes: if hb && base.is_some_and(|b| b.recipes.is_none()) && p.recipes.is_empty() {
            None
        } else {
            Some(p.recipes.clone())
        },
        selected,
        leader: overlay_opt(hb, base.and_then(|b| b.leader.as_ref()), p.leader, &0),
        approval: p.approval.clone(),
        approval_desc,
        picker_gui_status: p.picker_gui_status,
        hold_positions: p.hold_positions,
        run_in_drive_mode: p.run_in_drive_mode,
        quickbar_locked: p.quickbar_locked,
        auto_level_default: p.auto_level_default,
        backpack_sort: overlay_opt(hb, base.and_then(|b| b.backpack_sort.as_ref()), p.backpack_sort, &0),
        quickbar_expand: overlay_opt(
            hb,
            base.and_then(|b| b.quickbar_expand.as_ref()),
            p.quickbar_expand,
            &0.0,
        ),
        stored_items: p
            .stored_items
            .iter()
            .map(|s: &SavedStoredItem| fmt::party::SavedStoredItem {
                item: s.item,
                owner: s.owner,
                slot: s.slot,
                weapon_set: s.weapon_set,
            })
            .collect(),
        new_items: p.new_items.clone(),
        plots: p
            .plots
            .iter()
            .map(|pl: &SavedPlot| fmt::journal::SavedPlot {
                guid: pl.guid.clone(),
                words: pl.words,
            })
            .collect(),
        seen_lines: p.seen_lines.clone(),
        unread_codex: p.unread_codex.clone(),
    }
}
