use super::builder::{Builder, Node};
use super::effects::write_variables;

use crate::save::campaign::{SavedBark, SavedCampaign};
use crate::save::journal::{SavedJournalGroup, SavedQuest};
use crate::save::labels as l;
use crate::save::world_map::SavedMap;

/// A journal's `LocString` field written whole, as `Gff4::Block::SetLocalisedString` (0x006303C0) writes one: its
/// string reference, the unset one where it has none, with the text of its own beside it. A string of neither is not
/// written, and the field stays as the struct was made.
fn put_loc_string(b: &mut Builder, n: Node, label: u32, strref: Option<u32>, own_text: &str) {
    if strref.is_some() || !own_text.is_empty() {
        b.put_tlk(n, label, strref.unwrap_or(crate::save::NO_STRREF), Some(own_text));
    }
}

fn write_quest(b: &mut Builder, n: Node, q: &SavedQuest) {
    put_loc_string(b, n, l::JOURNAL_TITLE, q.title, &q.title_string);
    put_loc_string(b, n, l::JOURNAL_TEXT, q.text, &q.text_string);
    b.put_str(n, l::JOURNAL_PARENT_PLOT, &q.parent);
    b.put_str(n, l::JOURNAL_RES_REF, &q.resref);
    if let Some(area) = &q.area {
        b.put_str(n, l::JOURNAL_AREA_TAG, area);
    }
    b.put_bool(n, l::JOURNAL_QUEST_COMPLETED, q.completed);
    b.put_str(n, l::JOURNAL_QUEST_GROUP, &q.group);
    b.put_bool(n, l::JOURNAL_QUEST_UPDATED, q.updated);
    b.put_opt_unset_str(n, l::JOURNAL_OFFER_ID, q.offer_id.as_deref());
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
        b.put_f32(node, l::WORLDMAP_TRAVEL_POINT_POS_X, x);
        b.put_f32(node, l::WORLDMAP_TRAVEL_POINT_POS_Y, y);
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
    b.put_opt_unset_i32(n, l::CREATURE_TIME_BEFORE_DECAY, c.creature_time_before_decay);
    if let Some(jrnl) = b.inline_child(n, l::JOURNAL) {
        write_quests(b, jrnl, l::JOURNAL_ACTIVE_LIST, &c.journal_active);
        write_quests(b, jrnl, l::JOURNAL_COMPLETE_LIST, &c.journal_completed);
        write_quests(b, jrnl, l::JOURNAL_ORPHAN_LIST, &c.journal_bare);
        b.put_str(jrnl, l::JOURNAL_RES_REF, &c.journal_marked);
        put_loc_string(
            b,
            jrnl,
            l::JOURNAL_STORY_TEXT,
            c.journal_story_text,
            &c.journal_story_text_string,
        );
        let pd_nodes = b.alloc_struct_list(jrnl, l::JOURNAL_PLOT_DESTINATION_LIST, c.plot_destinations.len());
        for (node, (tag, guids)) in pd_nodes.zip(&c.plot_destinations) {
            b.put_str(node, l::JOURNAL_PLOT_DESTINATION_TAG, tag);
            b.put_str_list(node, l::JOURNAL_PLOT_DESTINATION_GUID_LIST, guids);
        }
        let conv_nodes = b.alloc_struct_list(jrnl, l::JOURNAL_CONVERSATION_LIST, c.journal_conversations.len());
        for (node, lines) in conv_nodes.zip(&c.journal_conversations) {
            let line_nodes = b.alloc_struct_list(node, l::JOURNAL_CONVERSATION_LINE_LIST, lines.len());
            for (ln, &[speaker, text, reply]) in line_nodes.zip(lines) {
                b.put_u32(ln, l::JOURNAL_CONVERSATION_LINE_SPEAKER, speaker);
                b.put_u32(ln, l::JOURNAL_CONVERSATION_LINE_TEXT, text);
                b.put_u8(ln, l::JOURNAL_CONVERSATION_LINE_REPLY, reply as u8);
            }
        }
        let jg_nodes = b.alloc_struct_list(jrnl, l::JOURNAL_GROUP_LIST, c.journal_groups.len());
        for (node, g) in jg_nodes.zip(&c.journal_groups) {
            write_journal_group(b, node, g);
        }
    }
    let bark_nodes = b.alloc_struct_list(n, l::AMBIENT_DIALOG_LIST, c.ambient_dialogs.len());
    for (node, bark) in bark_nodes.zip(&c.ambient_dialogs) {
        write_bark(b, node, bark);
    }
    if let Some(wm) = b.inline_child(n, l::WORLDMAP) {
        b.put_str(wm, l::WORLDMAP_PRIMARY_MAP, &c.world_map.primary);
        b.put_str(wm, l::WORLDMAP_SECONDARY_MAP, &c.world_map.secondary);
        let map_nodes = b.alloc_struct_list(wm, l::WORLDMAP_MAP_LIST, c.world_map.maps.len());
        for (node, map) in map_nodes.zip(&c.world_map.maps) {
            write_world_map(b, node, map);
        }
        b.put_i32(wm, l::WORLDMAP_GUI_STATUS, c.world_map.gui_status);
        b.put_u32(wm, l::WORLDMAP_LAST_PIN_CLICKED, c.world_map.last_clicked_pin);
    }
    if let Some(pa) = b.inline_child(n, l::PLOT_ACTIONS) {
        b.put_u16(pa, l::PLOT_ACTIONS_ENABLED, u16::from(c.plot_actions_enabled));
        b.put_u16(pa, l::PLOT_ACTIONS_CURRENT_SET, c.plot_actions_set as u16);
        let pa_nodes = b.alloc_struct_list(pa, l::PLOT_ACTIONS_LIST, c.plot_actions.len());
        for (node, &[id, state, count, updated]) in pa_nodes.zip(&c.plot_actions) {
            b.put_u16(node, l::PLOT_ACTION_ID, id as u16);
            b.put_u16(node, l::PLOT_ACTION_STATE, state as u16);
            b.put_i32(node, l::PLOT_ACTION_COUNT, count);
            b.put_i8(node, l::PLOT_ACTION_UPDATED, updated as i8);
        }
    }
    write_variables(b, n, &c.vars);
    b.put_str(n, l::CAMPAIGN_CIF_ENTRY_AREA_LIST, &c.entry_area_list);
    b.put_str(n, l::CAMPAIGN_CIF_ENTRY_AREA, &c.entry_area);
    b.put_vec3(n, l::CAMPAIGN_CIF_ENTRY_POSITION, c.entry_position);
    b.put_vec3(n, l::CAMPAIGN_CIF_ENTRY_ORIENTATION, c.entry_orientation);
}

fn write_journal_group(b: &mut Builder, n: Node, g: &SavedJournalGroup) {
    b.put_str(n, l::JOURNAL_GROUP_RES_REF, &g.resref);
    b.put_bool(n, l::JOURNAL_GROUP_OPEN_IN_CURRENT, g.open_in_current);
    b.put_bool(n, l::JOURNAL_GROUP_OPEN_IN_COMPLETED, g.open_in_completed);
    b.put_u16(n, l::JOURNAL_GROUP_PRIORITY, g.priority);
}

fn write_bark(b: &mut Builder, n: Node, bark: &SavedBark) {
    b.put_u32(n, l::AMBIENT_DIALOG_OWNER, bark.owner);
    b.put_u32(n, l::AMBIENT_DIALOG_SPEAKER, bark.speaker);
    b.put_str(n, l::AMBIENT_DIALOG_RES_REF, &bark.conversation);
    b.put_u32(n, l::AMBIENT_DIALOG_LINE, bark.line);
}

fn write_world_map(b: &mut Builder, n: Node, map: &SavedMap) {
    b.put_u32(n, l::OBJECT_ID, map.id.unwrap_or(crate::save::NO_OBJECT));
    b.put_str(n, l::WORLDMAP_MAP_TAG, &map.tag);
    b.put_str(n, l::WORLDMAP_MAP_PLAYER_LOC, &map.player_area);
    let nodes = b.alloc_struct_list(n, l::WORLDMAP_MAP_PIN_LIST, map.pins.len());
    for (node, pin) in nodes.zip(&map.pins) {
        b.put_u32(node, l::OBJECT_ID, pin.id.unwrap_or(crate::save::NO_OBJECT));
        b.put_str(node, l::WORLDMAP_MAP_PIN_TAG, &pin.tag);
        b.put_i8(node, l::WORLDMAP_MAP_PIN_STATE, pin.status as i8);
        b.put_bool(node, l::WORLDMAP_MAP_PIN_RECENTLY_ACTIVATED, pin.recently_activated);
        if let Some(once) = pin.activated_once {
            b.put_bool(node, l::WORLDMAP_MAP_PIN_ACTIVATED_PREVIOUSLY, once);
        }
        if let Some(last) = pin.last_state {
            b.put_i8(node, l::WORLDMAP_MAP_PIN_LAST_STATE, last as i8);
        }
        if let Some(name) = &pin.name {
            b.put_tlk(node, l::WORLDMAP_MAP_PIN_NAME, name.strref, Some(&name.text));
        }
    }
    write_travel_path(b, n, l::WORLDMAP_MAP_TRAVEL_PATH_BEFORE, &map.before);
    write_travel_path(b, n, l::WORLDMAP_MAP_TRAVEL_PATH_AFTER, &map.after);
}
