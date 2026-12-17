use super::builder::{Builder, Node};
use super::effects::write_variables;

use crate::save::campaign::{SavedBark, SavedCampaign};
use crate::save::journal::{SavedJournalGroup, SavedQuest};
use crate::save::labels as l;
use crate::save::world_map::SavedWorldMapMap;

fn write_quest(b: &mut Builder, n: Node, q: &SavedQuest) {
    if let Some(sr) = q.title {
        b.put_tlk(n, l::Q_TITLE, sr, None);
    }
    if let Some(sr) = q.text {
        b.put_tlk(n, l::Q_TEXT, sr, None);
    }
    b.put_str(n, l::Q_PARENT, &q.parent);
    b.put_str(n, l::J_RESREF, &q.resref);
    if let Some(area) = &q.area {
        b.put_str(n, l::Q_AREA_TAG, area);
    }
    b.put_bool(n, l::Q_COMPLETED, q.completed);
    b.put_str(n, l::Q_GROUP, &q.group);
    b.put_bool(n, l::Q_UPDATED, q.updated);
    b.put_opt_unset_str(n, l::Q_OFFER, q.offer_id.as_deref());
}

fn write_quests(b: &mut Builder, n: Node, label: u32, quests: &[SavedQuest]) {
    let nodes = b.alloc_struct_list(n, label, quests.len());
    for (node, q) in nodes.zip(quests) {
        write_quest(b, node, q);
    }
}

fn write_travel_path(b: &mut Builder, n: Node, label: u32, points: &[(f32, f32)]) {
    let nodes = b.alloc_struct_list(n, label, points.len());
    for (node, &(x, y)) in nodes.zip(points) {
        b.put_f32(node, l::WM_POS_X, x);
        b.put_f32(node, l::WM_POS_Y, y);
    }
}

pub(super) fn write_campaign(b: &mut Builder, n: Node, c: &SavedCampaign) {
    b.put_u32(n, l::OBJECT_ID, c.id);
    b.put_str(n, l::CAMPAIGN_RESOURCE, &c.resource);
    let groups = c.groups.as_deref().unwrap_or_default();
    let grp_nodes = b.alloc_struct_list(n, l::GROUP_LIST, groups.len());
    for (node, (id, hostiles)) in grp_nodes.zip(groups) {
        b.put_i32(node, l::GROUP_ID, *id);
        b.put_i32_list(node, l::GROUP_HOSTILES, hostiles);
    }
    b.put_opt_unset_i32(n, l::TIME_BEFORE_DECAY, c.creature_time_before_decay);
    if let Some(jrnl) = b.inline_child(n, l::JOURNAL) {
        write_quests(b, jrnl, l::J_ACTIVE, &c.journal_active);
        write_quests(b, jrnl, l::J_COMPLETE, &c.journal_completed);
        write_quests(b, jrnl, l::J_ORPHANS, &c.journal_bare);
        b.put_str(jrnl, l::J_RESREF, &c.journal_marked);
        if let Some(sr) = c.journal_story_text {
            b.put_tlk(jrnl, l::J_STORY_TEXT, sr, None);
        }
        let pd_nodes = b.alloc_struct_list(jrnl, l::J_PLOT_DESTINATIONS, c.plot_destinations.len());
        for (node, (tag, guids)) in pd_nodes.zip(&c.plot_destinations) {
            b.put_str(node, l::PD_TAG, tag);
            b.put_str_list(node, l::PD_GUIDS, guids);
        }
        let conv_nodes = b.alloc_struct_list(jrnl, l::J_CONVERSATIONS, c.journal_conversations.len());
        for (node, lines) in conv_nodes.zip(&c.journal_conversations) {
            let line_nodes = b.alloc_struct_list(node, l::CONV_LINES, lines.len());
            for (ln, &[speaker, text, reply]) in line_nodes.zip(lines) {
                b.put_u32(ln, l::CL_SPEAKER, speaker);
                b.put_u32(ln, l::CL_TEXT, text);
                b.put_u8(ln, l::CL_REPLY, reply as u8);
            }
        }
        let jg_nodes = b.alloc_struct_list(jrnl, l::J_GROUPS, c.journal_groups.len());
        for (node, g) in jg_nodes.zip(&c.journal_groups) {
            write_journal_group(b, node, g);
        }
    }
    let bark_nodes = b.alloc_struct_list(n, l::AMBIENT_DIALOGS, c.ambient_dialogs.len());
    for (node, bark) in bark_nodes.zip(&c.ambient_dialogs) {
        write_bark(b, node, bark);
    }
    if let Some(wm) = b.inline_child(n, l::WORLDMAP) {
        b.put_str(wm, l::WM_PRIMARY, &c.world_map);
        b.put_str(wm, l::WM_SECONDARY, &c.world_map_secondary);
        let map_nodes = b.alloc_struct_list(wm, l::WM_MAPS, c.world_map_maps.len());
        for (node, map) in map_nodes.zip(&c.world_map_maps) {
            write_world_map(b, node, map, c);
        }
        b.put_i32(wm, l::WM_GUI, c.world_map_gui);
        b.put_u32(wm, l::WM_LAST_PIN, c.world_map_last_pin);
    }
    if let Some(pa) = b.inline_child(n, l::PLOT_ACTIONS) {
        b.put_u16(pa, l::PA_ENABLED, u16::from(c.plot_actions_enabled));
        b.put_u16(pa, l::PA_CURRENT_SET, c.plot_actions_set as u16);
        let pa_nodes = b.alloc_struct_list(pa, l::PA_LIST, c.plot_actions.len());
        for (node, &[id, state, count, updated]) in pa_nodes.zip(&c.plot_actions) {
            b.put_u16(node, l::PA_ID, id as u16);
            b.put_u16(node, l::PA_STATE, state as u16);
            b.put_i32(node, l::PA_COUNT, count);
            b.put_i8(node, l::PA_UPDATED, updated as i8);
        }
    }
    write_variables(b, n, &c.vars);
    b.put_str(n, l::ENTRY_AREA_LIST, &c.entry_area_list);
    b.put_str(n, l::ENTRY_AREA, &c.entry_area);
    b.put_vec3(n, l::ENTRY_POSITION, c.entry_position);
    b.put_vec3(n, l::ENTRY_ORIENTATION, c.entry_orientation);
}

fn write_journal_group(b: &mut Builder, n: Node, g: &SavedJournalGroup) {
    b.put_str(n, l::JG_RESREF, &g.resref);
    b.put_bool(n, l::JG_CURRENT, g.open_in_current);
    b.put_bool(n, l::JG_COMPLETED, g.open_in_completed);
    b.put_u16(n, l::JG_PRIORITY, g.priority);
}

fn write_bark(b: &mut Builder, n: Node, bark: &SavedBark) {
    b.put_u32(n, l::AMB_OWNER, bark.owner);
    b.put_u32(n, l::AMB_SPEAKER, bark.speaker);
    b.put_str(n, l::AMB_RESREF, &bark.conversation);
    b.put_u32(n, l::AMB_LINE, bark.line);
}

fn write_world_map(b: &mut Builder, n: Node, map: &SavedWorldMapMap, c: &SavedCampaign) {
    b.put_u32(n, l::OBJECT_ID, map.id.unwrap_or(crate::save::NO_OBJECT));
    b.put_str(n, l::WM_TAG, &map.tag);
    b.put_str(n, l::WM_PLAYER_LOC, &map.player);
    let pins = c.world_map_pins.iter().filter(|(m, _, _)| m == &map.tag);
    let pin_nodes = b.alloc_struct_list(n, l::WM_PINS, pins.clone().count());
    for (i, (pnode, (map_tag, pin_tag, state))) in pin_nodes.zip(pins).enumerate() {
        let id = map.pin_ids.get(i).copied().flatten();
        b.put_u32(pnode, l::OBJECT_ID, id.unwrap_or(crate::save::NO_OBJECT));
        b.put_str(pnode, l::WM_PIN_TAG, pin_tag);
        b.put_i8(pnode, l::WM_PIN_STATE, *state as i8);
        let activated = c.world_map_activated.iter().any(|(m, p)| m == map_tag && p == pin_tag);
        if activated {
            b.put_i8(pnode, l::WM_PIN_PREVIOUS, 1);
        }
        let flashing = c.world_map_flashing.iter().any(|(m, p)| m == map_tag && p == pin_tag);
        if flashing {
            b.put_i8(pnode, l::WM_PIN_RECENT, 1);
        }
        if let Some(&(_, _, last)) = c
            .world_map_pin_last_states
            .iter()
            .find(|(m, p, _)| m == map_tag && p == pin_tag)
        {
            b.put_i8(pnode, l::WM_PIN_LAST, last as i8);
        }
        if let Some((_, _, name)) = c
            .world_map_pin_names
            .iter()
            .find(|(m, p, _)| m == map_tag && p == pin_tag)
        {
            // SetLocalisedString (0x006303C0) writes text only for a literal.
            b.put_tlk(pnode, l::WM_PIN_NAME, name.strref, Some(&name.text));
        }
    }
    write_travel_path(b, n, l::WM_PATH_BEFORE, &map.before);
    write_travel_path(b, n, l::WM_PATH_AFTER, &map.after);
}
