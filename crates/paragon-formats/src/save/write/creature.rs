use super::builder::{Builder, Node};
use super::effects::{write_action_queue, write_commands, write_effects, write_variables};
use super::item::write_items;
use super::templates::{TMPL_ATTR, TMPL_DPLT, TMPL_SMPL};

use crate::gff4::NULL;
use crate::save::creature::{SavedAppearance, SavedCreature, SavedPortrait, SavedTacticEntry, SavedTactics, Stat};
use crate::save::{NO_OBJECT, labels as l};

/// The quick bars' list labels, indexed by bar (`0..5`).
const QUICKBARS: [u32; 5] = [
    l::QUICKSLOTS,
    l::QUICKSLOTS1,
    l::QUICKSLOTS2,
    l::QUICKSLOTS3,
    l::QUICKSLOTS4,
];

fn stat_template(s: &Stat) -> usize {
    if s.current.is_some() || s.regen.is_some() || s.combat_regen.is_some() {
        TMPL_DPLT
    } else if s.modifier.is_some() {
        TMPL_ATTR
    } else {
        TMPL_SMPL
    }
}

fn write_stat_list(b: &mut Builder, n: Node, label: u32, stats: &[Stat]) {
    b.write_generic_list(n, label, stats, stat_template, |b, node, stat| {
        b.put_u16(node, l::STAT_PROPERTY_INDEX, stat.property as u16);
        if let Some(v) = stat.base {
            b.put_f32(node, l::STAT_PROPERTY_BASE, v);
        }
        if let Some(v) = stat.modifier {
            b.put_f32(node, l::STAT_PROPERTY_MODIFIER, v);
        }
        if let Some(v) = stat.current {
            b.put_f32(node, l::STAT_PROPERTY_CURRENT, v);
        }
        if let Some(v) = stat.combat_regen {
            b.put_i32(node, l::STAT_PROPERTY_COM_REGEN, v);
        }
        if let Some(v) = stat.regen {
            b.put_i32(node, l::STAT_PROPERTY_REGEN, v);
        }
    });
}

fn write_appearance(b: &mut Builder, n: Node, app: &SavedAppearance) {
    if let Some(v) = app.kind {
        b.put_u16(n, l::APPEARANCE_TYPE, v as u16);
    }
    if let Some(v) = app.gender {
        b.put_u8(n, l::APPEARANCE_GENDER, v as u8);
    }
    if let Some(v) = app.gore {
        b.put_f32(n, l::APPEARANCE_GORE, v);
    }
    if let Some(v) = app.decapitated {
        b.put_bool(n, l::APPEARANCE_DECAPITATED, v);
    }
    if let Some(heraldry) = &app.heraldry {
        b.put_truncated_u8_list(n, l::APPEARANCE_ITEM_HERALDRY_VARIATION, heraldry);
    }
    if let Some(v) = app.original {
        b.put_u16(n, l::APPEARANCE_ORIGINAL_TYPE, v as u16);
    }
    if let Some(v) = &app.morph_name {
        b.put_str(n, l::APPEARANCE_MORPH_NAME, v);
    }
}

fn write_portrait(b: &mut Builder, n: Node, portrait: Option<&SavedPortrait>) {
    let p = portrait.copied().unwrap_or_default();
    b.put_opt_unset_f32(n, l::PLAYER_PORTRAIT_PITCH, p.pitch);
    b.put_opt_unset_f32(n, l::PLAYER_PORTRAIT_YAW, p.yaw);
    b.put_opt_unset_f32(n, l::PLAYER_PORTRAIT_TINT, p.tint);
    b.put_opt_unset_f32(n, l::PLAYER_PORTRAIT_EXPRESSION, p.expression);
    b.put_opt_unset_f32(n, l::PLAYER_PORTRAIT_DISTANCE, p.distance);
    b.put_opt_unset_f32(n, l::PLAYER_PORTRAIT_POSITION_H, p.position_h);
    b.put_opt_unset_f32(n, l::PLAYER_PORTRAIT_POSITION_V, p.position_v);
}

fn write_tactic_entries(b: &mut Builder, n: Node, entries: &[SavedTacticEntry]) {
    let nodes = b.alloc_struct_list(n, l::TACTICS_LIST, entries.len());
    for (node, entry) in nodes.zip(entries) {
        b.put_u32(node, l::TACTIC_ENTRY_TARGET_OBJECT_ID, entry.target_object);
        b.put_u32(node, l::TACTIC_ENTRY_CONDITION_OBJECT_ID, entry.condition_object);
        b.put_bool(node, l::TACTIC_ENTRY_ENABLED, entry.enabled);
        b.put_u8(node, l::TACTIC_ENTRY_TARGET, entry.target);
        b.put_u16(node, l::TACTIC_ENTRY_CONDITION, entry.condition);
        b.put_i32(node, l::TACTIC_ENTRY_COMMAND, entry.command);
        b.put_i32(node, l::TACTIC_ENTRY_COMMAND_PARAM, entry.command_param);
        b.put_str(node, l::TACTIC_ENTRY_COMMAND_ITEM_TAG, &entry.item_tag);
        b.put_str(node, l::TACTIC_ENTRY_COMMAND_ITEM_RES_REF, &entry.item_resref);
    }
}

fn write_tactics(b: &mut Builder, n: Node, tactics: &SavedTactics) {
    b.put_bool(n, l::TACTICS_ENABLED, tactics.enabled);
    write_tactic_entries(b, n, &tactics.entries);
    b.put_bool(n, l::TACTICS_DIRTY, tactics.dirty);
    b.put_u8(n, l::TACTICS_PRESET_TYPE, tactics.preset_type);
    b.put_u8(n, l::TACTICS_PRESET_INDEX, tactics.preset_index);
    b.put_u8_list(n, l::TACTICS_PRESET_LIST, &tactics.preset_list);
    let custom_nodes = b.alloc_struct_list(n, l::TACTICS_CUSTOM_LIST, tactics.custom.len());
    for (node, entries) in custom_nodes.zip(&tactics.custom) {
        write_tactic_entries(b, node, entries);
    }
}

pub(super) fn write_creature(b: &mut Builder, n: Node, c: &SavedCreature) {
    if let Some(v) = &c.template {
        b.put_str(n, l::TEMPLATE_RES_REF, v);
    }
    if let Some(v) = &c.tag {
        b.put_str(n, l::OBJECT_TAG, v);
    }
    if let Some(v) = c.position {
        b.put_vec3(n, l::POSITION, v);
    }
    if let Some(v) = c.orientation {
        b.put_quat(n, l::ORIENTATION, v);
    }
    if let Some(v) = c.interaction_radius {
        b.put_f32(n, l::OBJECT_INTERACTION_RADIUS, v);
    }
    if let Some(v) = c.id {
        b.put_u32(n, l::OBJECT_ID, v);
    }
    if let Some(v) = c.active {
        b.put_bool(n, l::OBJECT_ACTIVE, v);
    }
    if let Some(v) = c.follower_state {
        b.put_i8(n, l::PARTY_MEMBERS, v as i8);
    }
    if let Some(v) = c.non_party {
        b.put_i8(n, l::NON_PARTY_MEMBERS, i8::from(v));
    }
    if let Some(v) = c.follower_substate {
        b.put_i32(n, l::PARTY_MEMBER_SUBSTATE, v);
    }
    if let Some(v) = c.follower_locked {
        b.put_bool(n, l::PARTY_MEMBER_LOCKED, v);
    }
    if let Some(v) = c.follower_follow {
        b.put_bool(n, l::PARTY_MEMBER_FOLLOW, v);
    }
    if c.has_stats
        && let Some(st) = b.alloc_ref_child(n, l::CREATURE_STATS)
    {
        b.put_i32_list(st, l::SPELL_LIST, &c.spells);
        b.put_i32_list(st, l::TALENT_LIST, &c.talents);
        b.put_i32_list(st, l::SKILL_LIST, &c.skills);
        write_stat_list(b, st, l::STAT_LIST, &c.stats);
        write_stat_list(b, st, l::HEROIC_STAT_LIST, &c.heroic_stats);
        write_stat_list(b, st, l::HEROIC_PARTY_STAT_LIST, &c.heroic_party_stats);
        b.put_i32_list(st, l::CREATURE_MODAL_ABILITY_LIST, &c.modal_abilities);
        for (bar, &label) in QUICKBARS.iter().enumerate() {
            let slots = c.quickslots.iter().filter(|q| q.bar == bar as i32);
            let nodes = b.alloc_struct_list(st, label, slots.clone().count());
            for (node, q) in nodes.zip(slots) {
                b.put_i32(node, l::QUICKSLOT_ABILITY, q.ability);
                b.put_str(node, l::QUICKSLOT_ITEM_TAG, &q.item_tag);
                b.put_str(node, l::QUICKSLOT_TEMPLATE, &q.template);
                if let Some(num) = q.number {
                    b.put_i8(node, l::QUICKSLOT_NUMBER, num as i8);
                }
            }
        }
        if let Some(v) = c.current_quickbar {
            b.put_i32(st, l::CURENT_QBAR, v);
        }
        if let Some(v) = c.quickbar_locked {
            b.put_i8(st, l::LOCK_QBAR, i8::from(v));
        }
        if let Some(v) = c.auto_level_up {
            b.put_i8(st, l::AUTO_LEVEL_UP, v as i8);
        }
        if let Some(v) = &c.module_names {
            b.put_str(st, l::LABEL_16339, v);
        }
        if let Some(v) = &c.module_overrides {
            b.put_str(st, l::LABEL_16340, v);
        }
    }
    if let Some(items) = &c.backpack {
        write_items(b, n, l::BACKPACK, items);
    }
    if let Some(items) = &c.plot_items {
        write_items(b, n, l::PLOT_ITEMS, items);
    }
    if let Some(v) = c.money {
        b.put_i32(n, l::MONEY, v);
    }
    if let Some(v) = c.max_items {
        b.put_i32(n, l::MAX_ITEMS, v);
    }
    if let Some(recipes) = &c.recipes {
        b.put_i32_list(n, l::CRAFTING_RECIPE_LIST, recipes);
    }
    if let Some(v) = c.equipment_set {
        b.put_i32(n, l::EQUIPMENT_ACTIVE_SET, v);
    }
    if let Some(items) = &c.equipment {
        write_items(b, n, l::EQUIPMENT_ITEMS, items);
    }
    if let Some(v) = c.immortal {
        b.put_bool(n, l::OBJECT_IMMORTAL, v);
    }
    if let Some(v) = &c.event_script {
        b.put_str(n, l::OBJECT_EVENT_SCRIPT, v);
    }
    if let Some(v) = c.plot {
        b.put_bool(n, l::OBJECT_PLOT, v);
    }
    if c.name_strref.is_some() || c.name.is_some() {
        b.put_tlk(n, l::OBJECT_NAME, c.name_strref.unwrap_or(NULL), c.name.as_deref());
    }
    if let Some(v) = c.looping_animation {
        b.put_u32(n, l::OBJECT_LOOPING_ANIMATION, v);
    }
    b.put_opt_unset_i32(n, l::OBJECT_IMPORTANCE, c.importance);
    if let Some(app) = b.inline_child(n, l::APPEARANCE) {
        write_appearance(b, app, &c.appearance);
    }
    write_portrait(b, n, c.portrait.as_ref());
    if let Some(v) = c.group {
        b.put_i32(n, l::GROUP_ID, v);
    }
    if let Some(v) = c.team {
        b.put_i32(n, l::TEAM_ID, v);
    }
    if let Some(v) = c.stealth {
        b.put_u8(n, l::CREATURE_STEALTH, v as u8);
    }
    if let Some(v) = c.ghost {
        b.put_u8(n, l::CREATURE_IS_GHOST, v);
    }
    if let Some(v) = c.is_statue {
        b.put_bool(n, l::CREATURE_IS_STATUE, v);
    }
    if let Some(v) = c.treasure_category {
        b.put_i32(n, l::OBJECT_TREASURE_GROUP, v);
    }
    // CanChangeEquipment starts true on a new creature. An explicit false locks its equipment.
    b.put_bool(
        n,
        l::CREATURE_CAN_CHANGE_EQUIPMENT,
        c.can_change_equipment.unwrap_or(true),
    );
    if let Some(v) = c.show_as_ally_on_map {
        b.put_bool(n, l::CREATURE_SHOW_AS_ALLY_ON_MAP, v);
    }
    for (label, headers) in [
        (l::CREATURE_MINIMIZED_SKILL_HEADER_LIST, &c.minimized_skill_headers),
        (l::CREATURE_MINIMIZED_TALENT_HEADER_LIST, &c.minimized_talent_headers),
    ] {
        if let Some(ids) = headers {
            for (entry, &id) in b.alloc_struct_list(n, label, ids.len()).zip(ids) {
                b.put_u16(entry, l::CREATURE_ABILITY_HEADER_ID, id as u16);
            }
        }
    }
    if let Some(v) = c.plot_giver {
        b.put_bool(n, l::IS_PLOT_GIVER, v);
    }
    if let Some(v) = c.can_level_up {
        b.put_i8(n, l::CAN_LEVEL_UP, v as i8);
    }
    if let Some(v) = c.trackable {
        b.put_bool(n, l::CREATURE_TRACKABLE, v);
    }
    if let Some(v) = c.controllable {
        b.put_bool(n, l::CREATURE_CONTROLLABLE, v);
    }
    if let Some(v) = c.interactive {
        b.put_bool(n, l::CREATURE_INTERACTIVE, v);
    }
    if let Some(v) = c.race {
        b.put_u8(n, l::CREATURE_RACE, v as u8);
    }
    if let Some(ranks) = &c.class_ranks {
        let nodes = b.alloc_struct_list(n, l::CREATURE_CLASS_RANK_LIST, ranks.len());
        for (node, &(class_id, rank)) in nodes.zip(ranks) {
            b.put_i32(node, l::CREATURE_CLASS_ID, class_id);
            b.put_i32(node, l::CREATURE_CLASS_RANK, rank);
        }
    }
    if let Some(v) = c.items_scaled {
        b.put_bool(n, l::CREATURE_ITEMS_SCALED, v);
    }
    if let Some(v) = c.heartbeat_interval {
        b.put_f32(n, l::CREATURE_HEARTBEAT_INTERVAL, v);
    }
    b.put_opt_unset_f32(n, l::CREATURE_ROAM_RADIUS, c.roam_radius);
    b.put_opt_unset_vec3(n, l::CREATURE_ROAM_CENTER, c.roam_center);
    b.put_opt_unset_str(n, l::CREATURE_POOL_NAME, c.pool_name.as_deref());
    if let Some(v) = c.pool_available {
        b.put_bool(n, l::CREATURE_POOL_AVAILABLE, v);
    }
    b.put_opt_unset_bool(n, l::CREATURE_NO_PERM_DEATH, c.no_perm_death);
    b.put_opt_unset_i32(n, l::CREATURE_TIME_SINCE_DEATH, c.time_since_death);
    b.put_u32(n, l::BODYBAG_ID, c.body_bag_id.unwrap_or(NO_OBJECT));
    if let Some(v) = c.rank {
        b.put_i32(n, l::CREATURE_RANK, v);
    }
    write_effects(b, n, &c.effects);
    write_commands(b, n, &c.commands);
    write_action_queue(b, n, c.current_command.as_ref(), c.current_subactions.as_deref());
    if let Some(tactics) = &c.tactics {
        b.put_bool(n, l::TACTICS_HAS_TABLE, true);
        if let Some(t) = b.inline_child(n, l::TACTICS_TABLE) {
            write_tactics(b, t, tactics);
        }
    } else {
        b.put_bool(n, l::TACTICS_HAS_TABLE, false);
    }
    b.put_u8_list(n, l::PLAYER_MORPH, &c.morph);
    // The default before the current (`CCCreature::SaveToStruct` 0x006B2470).
    if let Some(v) = &c.default_sound_set {
        b.put_str(n, l::DEFAULT_SOUND_SET, v);
    }
    if let Some(v) = &c.sound_set {
        b.put_str(n, l::PLAYER_SOUND_SET, v);
    }
    write_variables(b, n, &c.vars);
}
