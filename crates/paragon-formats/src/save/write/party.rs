use super::builder::{Builder, Node};
use super::creature::write_creature;
use super::item::write_items;

use crate::save::journal::SavedPlot;
use crate::save::party::{SavedParty, SavedStoredItem};
use crate::save::{NO_OBJECT, NO_STRREF, labels as l};

pub(super) fn write_party(b: &mut Builder, n: Node, p: &SavedParty) {
    b.put_u32(n, l::OBJECT_ID, p.id);
    let pool_nodes = b.alloc_struct_list(n, l::PARTY_POOL_MEMBERS, p.pool.len());
    for (node, member) in pool_nodes.zip(&p.pool) {
        write_creature(b, node, member);
    }
    if let Some(items) = &p.backpack {
        write_items(b, n, l::BACKPACK, items);
    }
    if let Some(items) = &p.plot_items {
        write_items(b, n, l::PLOT_ITEMS, items);
    }
    if let Some(v) = p.money {
        b.put_i32(n, l::MONEY, v);
    }
    if let Some(v) = p.max_items {
        b.put_i32(n, l::MAX_ITEMS, v);
    }
    if let Some(recipes) = &p.recipes {
        b.put_i32_list(n, l::CRAFTING_RECIPE_LIST, recipes);
    }
    b.put_u32(n, l::SELECTED_CHARACTER, p.selected);
    b.put_i32(n, l::PARTY_PICKER_GUI_STATUS, p.picker_gui_status);
    let app_nodes = b.alloc_struct_list(n, l::PARTY_APPROVAL_LIST, p.approval.len());
    for (node, &(follower, level)) in app_nodes.zip(&p.approval) {
        b.put_i32(node, l::PARTY_APPROVAL_ID, follower);
        b.put_i32(node, l::PARTY_APPROVAL_LEVEL, level);
        // The description goes out whole, its string reference with the text of its own beside it (`SetTlkString` of
        // the record's `LocString`, CCParty.cpp:1988). A text with no string reference given is a literal's, which
        // has the unset reference.
        let strref = p.approval_desc.iter().find(|&&(f, _)| f == follower).map(|&(_, sr)| sr);
        let own_text = p
            .approval_desc_text
            .iter()
            .find(|(f, _)| *f == follower)
            .map(|(_, text)| text.as_str())
            .filter(|text| !text.is_empty());
        if strref.is_some() || own_text.is_some() {
            b.put_tlk(node, l::PARTY_APPROVAL_DESC, strref.unwrap_or(NO_STRREF), own_text);
        } else {
            b.unset(node, l::PARTY_APPROVAL_DESC);
        }
    }
    b.put_u32(n, l::PARTY_LEADER, p.leader.unwrap_or(NO_OBJECT));
    let stored_nodes = b.alloc_struct_list(n, l::PARTY_ITEM_STORAGE_LIST, p.stored_items.len());
    for (node, item) in stored_nodes.zip(&p.stored_items) {
        write_stored_item(b, node, *item);
    }
    let new_nodes = b.alloc_struct_list(n, l::PARTY_NEW_ITEM_LIST, p.new_items.len());
    for (node, &id) in new_nodes.zip(&p.new_items) {
        b.put_u32(node, l::PARTY_NEW_ITEM_ID, id);
    }
    if let Some(v) = p.auto_level_default {
        b.put_bool(n, l::PARTY_AUTO_LEVEL_DEFAULT, v);
    }
    if let Some(v) = p.quickbar_locked {
        b.put_bool(n, l::PARTY_QUICKBAR_LOCKED, v);
    }
    if let Some(v) = p.hold_positions {
        b.put_bool(n, l::PARTY_HOLD_POSITIONS, v);
    }
    b.put_opt_unset_bool(n, l::PARTY_RUN_IN_DRIVE_MODE, p.run_in_drive_mode);
    b.put_opt_unset_u8(n, l::PARTY_BACKPACK_SORT, p.backpack_sort.map(|v| v as u8));
    b.put_opt_unset_f32(n, l::QBAR_EXPANSION_VALUE, p.quickbar_expand);
    if let Some(pm) = b.inline_child(n, l::PLOT_MANAGER) {
        let plot_nodes = b.alloc_struct_list(pm, l::PLOT_LIST, p.plots.len());
        for (node, plot) in plot_nodes.zip(&p.plots) {
            write_plot(b, node, plot);
        }
        b.put_str_list(pm, l::JOURNAL_UNREAD_CODEX_LIST, &p.unread_codex);
    }
    b.put_u32_list(n, l::PARTY_SEEN_LINES, p.seen_lines.as_deref().unwrap_or_default());
}

fn write_stored_item(b: &mut Builder, n: Node, s: SavedStoredItem) {
    b.put_u32(n, l::PARTY_ITEM_STORAGE_ITEM, s.item);
    b.put_u32(n, l::PARTY_ITEM_STORAGE_OWNER, s.owner);
    b.put_u32(n, l::PARTY_ITEM_STORAGE_SLOT, s.slot);
    b.put_u32(n, l::PARTY_ITEM_STORAGE_WEAPONSET, s.weapon_set);
}

fn write_plot(b: &mut Builder, n: Node, plot: &SavedPlot) {
    b.put_str(n, l::PLOT_GUID, &plot.guid);
    for (i, &word) in plot.words.iter().enumerate() {
        b.put_u32(n, l::PLOT_FLAGS1 + i as u32, word);
    }
}
