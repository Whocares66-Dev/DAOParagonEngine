use super::builder::{Builder, Node};
use super::creature::write_creature;
use super::effects::{write_action_queue, write_commands, write_effects, write_variables};
use super::item::write_items;
use super::templates::{TMPL_TRAM, TMPL_TRAR, TMPL_TRAT, TMPL_TRAV, TMPL_TRGR, TMPL_TRTP};

use crate::save::area::{SavedAoe, SavedArea, SavedSound, SavedStore, SavedWaypoint};
use crate::save::placeable::SavedPlaceable;
use crate::save::trigger::SavedTrigger;
use crate::save::{NO_OBJECT, labels as l};

fn write_placeable(b: &mut Builder, n: Node, p: &SavedPlaceable) {
    if let Some(v) = &p.template {
        b.put_str(n, l::TEMPLATE_RES_REF, v);
    }
    if let Some(v) = &p.tag {
        b.put_str(n, l::OBJECT_TAG, v);
    }
    if let Some(v) = p.position {
        b.put_vec3(n, l::POSITION, v);
    }
    if let Some(v) = p.orientation {
        b.put_quat(n, l::ORIENTATION, v);
    }
    if let Some(v) = p.id {
        b.put_u32(n, l::OBJECT_ID, v);
    }
    if let Some(v) = p.state {
        b.put_u16(n, l::AREA_PLACEABLE_STATE, v as u16);
    }
    if let Some(v) = p.useable {
        b.put_bool(n, l::AREA_PLACEABLE_USEABLE, v);
    }
    if let Some(v) = p.active {
        b.put_bool(n, l::OBJECT_ACTIVE, v);
    }
    if let Some(v) = p.immortal {
        b.put_bool(n, l::OBJECT_IMMORTAL, v);
    }
    if let Some(v) = &p.event_script {
        b.put_str(n, l::OBJECT_EVENT_SCRIPT, v);
    }
    write_items(b, n, l::ITEMS, &p.items);
    if let Some(v) = p.max_items {
        b.put_i32(n, l::MAX_ITEMS, v);
    }
    if let Some(v) = p.plot {
        b.put_bool(n, l::OBJECT_PLOT, v);
    }
    if let Some(v) = p.health {
        b.put_i32(n, l::OBJECT_HEALTH, v);
    }
    if let Some(v) = p.max_health {
        b.put_i32(n, l::OBJECT_MAX_HEALTH, v);
    }
    if let Some(v) = p.rank {
        b.put_i32(n, l::OBJECT_RANK, v);
    }
    if let Some(v) = p.treasure_group {
        b.put_i32(n, l::OBJECT_TREASURE_GROUP, v);
    }
    if p.name_strref.is_some() || p.name_text.is_some() {
        b.put_tlk(
            n,
            l::OBJECT_NAME,
            p.name_strref.unwrap_or(crate::gff4::NULL),
            p.name_text.as_deref(),
        );
    }
    if let Some(v) = p.lootable_appearance {
        b.put_u16(n, l::OBJECT_LOOTABLE_CREATURE_APPEARANCE_TYPE, v);
    }
    if let Some(v) = p.pick_lock {
        b.put_i32(n, l::OBJECT_PICK_LOCK, v);
    }
    if let Some(v) = p.trap_detected {
        b.put_bool(n, l::OBJECT_TRAP_DETECTED, v);
    }
    if let Some(v) = p.detect_check {
        b.put_i32(n, l::OBJECT_DC_DETECT_CHECK, v);
    }
    if let Some(v) = p.disarm_check {
        b.put_i32(n, l::OBJECT_DC_DISARM_CHECK, v);
    }
    if let Some(v) = p.interaction_radius {
        b.put_f32(n, l::OBJECT_INTERACTION_RADIUS, v);
    }
    if let Some(v) = p.team {
        b.put_i32(n, l::TEAM_ID, v);
    }
    if let Some(v) = p.plot_giver {
        b.put_bool(n, l::IS_PLOT_GIVER, v);
    }
    if let Some(v) = p.body_bag {
        b.put_bool(n, l::IS_BODYBAG, v);
    }
    b.put_u32(n, l::LOOTABLE_OBJECT_ID, p.lootable_object.unwrap_or(NO_OBJECT));
    write_effects(b, n, &p.effects);
    write_commands(b, n, &p.commands);
    write_action_queue(b, n, p.current_command.as_ref(), p.current_subactions.as_deref());
    write_variables(b, n, &p.vars);
}

fn write_sound(b: &mut Builder, n: Node, s: &SavedSound) {
    b.put_vec3(n, l::POSITION, s.position);
    b.put_u32(n, l::OBJECT_ID, s.id);
    b.put_str(n, l::OBJECT_TAG, &s.tag);
    b.put_str(n, l::SOUND_TAG, &s.tag);
    b.put_i32(n, l::SOUND_ACTIVE, i32::from(s.active));
    b.put_str(n, l::SOUND_NAME, &s.event);
    b.put_f32(n, l::SOUND_X_POSITION, s.position[0]);
    b.put_f32(n, l::SOUND_Y_POSITION, s.position[1]);
    b.put_f32(n, l::SOUND_Z_POSITION, s.position[2]);
    b.put_f32(n, l::SOUND_X_ORIENTATION, s.orientation[0]);
    b.put_f32(n, l::SOUND_Y_ORIENTATION, s.orientation[1]);
    b.put_f32(n, l::SOUND_Z_ORIENTATION, s.orientation[2]);
    // 0x420D (`SOUND_OW`): `SaveToStruct` (0x007C2A32) always writes `1.0` (`fld1`) whatever the sound holds.
    b.put_f32(n, l::SOUND_W_ORIENTATION, 1.0);
    b.put_f32(n, l::SOUND_VOLUME, s.volume);
    b.put_f32(n, l::SOUND_PITCH, s.pitch);
    b.put_i32(n, l::SOUND_FADE_IN, s.fade_in_ms);
    b.put_i32(n, l::SOUND_FADE_OUT, s.fade_out_ms);
    b.put_f32(n, l::SOUND_MAX_DISTANCE_MULT, s.max_distance_mult);
    b.put_f32(n, l::SOUND_CONE_INSIDE, s.cone_inside);
    b.put_f32(n, l::SOUND_CONE_OUTSIDE, s.cone_outside);
    b.put_f32(n, l::SOUND_CONE_VOLUME, s.cone_volume);
    b.put_i32(n, l::SOUND_PRIORITY, s.priority);
    b.put_i32(n, l::SOUND_OCCLUDABLE, i32::from(s.occludable));
}

fn trigger_template(t: &SavedTrigger) -> usize {
    match t.kind.as_str() {
        "TRGR" => TMPL_TRGR,
        "TRAT" => TMPL_TRAT,
        "TRTP" => TMPL_TRTP,
        "TRAR" => TMPL_TRAR,
        "TRAV" => TMPL_TRAV,
        "TRAM" => TMPL_TRAM,
        _ => match t.trigger_type.unwrap_or(0) {
            1 => TMPL_TRAT,
            2 => TMPL_TRTP,
            3 => TMPL_TRAR,
            4 => TMPL_TRAV,
            5 => TMPL_TRAM,
            _ => TMPL_TRGR,
        },
    }
}

fn write_trigger(b: &mut Builder, n: Node, t: &SavedTrigger) {
    if let Some(v) = &t.template {
        b.put_str(n, l::TEMPLATE_RES_REF, v);
    }
    if let Some(v) = &t.tag {
        b.put_str(n, l::OBJECT_TAG, v);
    }
    if let Some(v) = t.position {
        b.put_vec3(n, l::POSITION, v);
    }
    if let Some(v) = t.orientation {
        b.put_quat(n, l::ORIENTATION, v);
    }
    if let Some(v) = t.id {
        b.put_u32(n, l::OBJECT_ID, v);
    }
    b.put_vec3_list(n, l::AREA_TRIGGER_GEOMETRY, &t.geometry);
    if let Some(v) = t.trigger_type {
        b.put_i32(n, l::AREA_TRIGGER_TYPE, v);
    }
    if let Some(v) = t.detect_check {
        b.put_i32(n, l::AREA_TRIGGER_DC_DETECT_CHECK, v);
    }
    if let Some(v) = t.disarm_check {
        b.put_i32(n, l::AREA_TRIGGER_DC_DISARM_CHECK, v);
    }
    if let Some(v) = t.active {
        b.put_bool(n, l::OBJECT_ACTIVE, v);
    }
    if let Some(v) = &t.event_script {
        b.put_str(n, l::OBJECT_EVENT_SCRIPT, v);
    }
    write_commands(b, n, &t.commands);
    write_action_queue(b, n, t.current_command.as_ref(), t.current_subactions.as_deref());
    write_variables(b, n, &t.vars);
    if let Some(v) = &t.reverb {
        b.put_str(n, l::AREA_TRIGGER_REVERB_PRESET, v);
    }
    let sound_nodes = b.alloc_struct_list(n, l::AREA_TRIGGER_SOUNDS, t.sounds.len());
    for (node, sound) in sound_nodes.zip(&t.sounds) {
        write_sound(b, node, sound);
    }
    if let Some(m) = &t.music {
        if let Some(v) = m.enter_state {
            b.put_i32(n, l::AREA_TRIGGER_MUSIC_VOLUME_ENTER_STATE, v);
        }
        if let Some(v) = m.exit_state {
            b.put_i32(n, l::AREA_TRIGGER_MUSIC_VOLUME_EXIT_STATE, v);
        }
        if let Some(v) = m.enter_delay_s {
            b.put_f32(n, l::AREA_TRIGGER_MUSIC_VOLUME_ENTER_STATE_DELAY, v);
        }
        if let Some(v) = m.exit_delay_s {
            b.put_f32(n, l::AREA_TRIGGER_MUSIC_VOLUME_EXIT_STATE_DELAY, v);
        }
    }
}

fn write_aoe(b: &mut Builder, n: Node, a: &SavedAoe) {
    if let Some(v) = a.position {
        b.put_vec3(n, l::POSITION, v);
    }
    if let Some(v) = a.orientation {
        b.put_quat(n, l::ORIENTATION, v);
    }
    if let Some(v) = a.id {
        b.put_u32(n, l::OBJECT_ID, v);
    }
    if let Some(v) = &a.event_script {
        b.put_str(n, l::OBJECT_EVENT_SCRIPT, v);
    }
    if let Some(v) = &a.tag {
        b.put_str(n, l::OBJECT_TAG, v);
    }
    if let Some(v) = a.row {
        b.put_i32(n, l::AOEID, v);
    }
    if let Some(v) = a.shape {
        b.put_u8(n, l::AOE_SHAPE, v);
    }
    if let Some(v) = a.radius {
        b.put_f32(n, l::AOE_RADIUS, v);
    }
    if let Some(v) = a.width {
        b.put_f32(n, l::AOE_WIDTH, v);
    }
    if let Some(v) = a.length {
        b.put_f32(n, l::AOE_LENGTH, v);
    }
    b.put_u32(n, l::AOE_CREATOR, a.creator.unwrap_or(NO_OBJECT));
    if let Some(v) = a.duration_ms {
        b.put_u32(n, l::AOE_DURATION, v);
    }
    if let Some(v) = a.duration_type {
        b.put_u8(n, l::AOE_DURATION_TYPE, v as u8);
    }
    if let Some(v) = a.linked {
        b.put_bool(n, l::AOE_LINKED, v);
    }
    if let Some(v) = a.ability {
        b.put_i32(n, l::AOE_ABILITY_ID, v);
    }
    if let Some(v) = a.flags {
        b.put_i32(n, l::AOE_FLAGS, v);
    }
    if let Some(v) = a.stationary {
        b.put_bool(n, l::AOE_STATIONARY, v);
    }
}

fn write_waypoint(b: &mut Builder, n: Node, w: &SavedWaypoint) {
    if let Some(v) = w.position {
        b.put_vec3(n, l::POSITION, v);
    }
    if let Some(v) = w.orientation {
        b.put_quat(n, l::ORIENTATION, v);
    }
    if let Some(v) = w.id {
        b.put_u32(n, l::OBJECT_ID, v);
    }
    if let Some(v) = w.active {
        b.put_bool(n, l::OBJECT_ACTIVE, v);
    }
    if let Some(v) = &w.tag {
        b.put_str(n, l::OBJECT_TAG, v);
    }
    if let Some(note) = &w.map_note {
        b.put_bool(n, l::WAYPOINT_MAP_NOTE, true);
        b.put_bool(n, l::WAYPOINT_MAP_NOTE_ENABLED, note.enabled);
        // `CCWayPoint::SaveToStruct` (0x007C3C30), the struct having 16714 as every waypoint written here has: 16712
        // empty, and the note's `LocString` whole in 16714, its own text beside its string reference. The fields go in
        // their labels' order, as the rest of the struct's do. The other branch, the note's text into 16712 of a struct
        // without 16714, is not reached. A note of neither a string reference nor a text of its own leaves 16714 unset.
        b.put_str(n, l::WAYPOINT_MAP_NOTE_TEXT, "");
        b.put_u32(n, l::WAYPOINT_MAP_NOTE_TYPE, note.kind);
        if note.text.is_none() && note.text_string.is_empty() {
            b.unset(n, l::WAYPOINT_MAP_NOTE_LOC_TEXT);
        } else {
            b.put_tlk(
                n,
                l::WAYPOINT_MAP_NOTE_LOC_TEXT,
                note.text.unwrap_or(crate::save::NO_STRREF),
                Some(&note.text_string),
            );
        }
    } else {
        b.put_bool(n, l::WAYPOINT_MAP_NOTE, false);
    }
}

fn write_store(b: &mut Builder, n: Node, s: &SavedStore) {
    if let Some(v) = &s.template {
        b.put_str(n, l::TEMPLATE_RES_REF, v);
    }
    if let Some(v) = s.position {
        b.put_vec3(n, l::POSITION, v);
    }
    if let Some(v) = s.id {
        b.put_u32(n, l::OBJECT_ID, v);
    }
    if let Some(v) = s.markdown {
        b.put_i32(n, l::STORE_MARK_DOWN, v);
    }
    if let Some(v) = s.markup {
        b.put_i32(n, l::STORE_MARK_UP, v);
    }
    if let Some(v) = s.gold {
        b.put_i32(n, l::STORE_GOLD, v);
    }
    if let Some(v) = s.max_buy_price {
        b.put_i32(n, l::STORE_MAX_BUY_PRICE, v);
    }
    b.put_u32_list(n, l::STORE_WILL_NOT_BUY, &s.will_not_buy);
    b.put_u32_list(n, l::STORE_WILL_ONLY_BUY, &s.will_only_buy);
    write_items(b, n, l::STORE_ITEM_LIST, &s.items);
    if let Some(v) = &s.event_script {
        b.put_str(n, l::OBJECT_EVENT_SCRIPT, v);
    }
    if let Some(v) = &s.tag {
        b.put_str(n, l::OBJECT_TAG, v);
    }
    if let Some(v) = s.max_items {
        b.put_i32(n, l::MAX_ITEMS, v);
    }
}

pub(super) fn write_area(b: &mut Builder, n: Node, a: &SavedArea) {
    b.put_str(n, l::TAG, &a.tag);
    b.put_u32(n, l::OBJECT_ID, a.id);
    let plc_nodes = b.alloc_struct_list(n, l::AREA_PLACEABLES, a.placeables.len());
    for (node, plc) in plc_nodes.zip(&a.placeables) {
        write_placeable(b, node, plc);
    }
    let cre_nodes = b.alloc_struct_list(n, l::AREA_CREATURES, a.creatures.len());
    for (node, cre) in cre_nodes.zip(&a.creatures) {
        write_creature(b, node, cre);
    }
    b.write_generic_list(n, l::AREA_TRIGGERS, &a.triggers, trigger_template, write_trigger);
    let aoe_nodes = b.alloc_struct_list(n, l::AREA_AO_ES, a.aoe_objects.len());
    for (node, aoe) in aoe_nodes.zip(&a.aoe_objects) {
        write_aoe(b, node, aoe);
    }
    let wp_nodes = b.alloc_struct_list(n, l::AREA_WAYPOINTS, a.waypoints.len());
    for (node, wp) in wp_nodes.zip(&a.waypoints) {
        write_waypoint(b, node, wp);
    }
    b.put_u8_list(n, l::AREA_MAP, &a.explored);
    let store_nodes = b.alloc_struct_list(n, l::AREA_STORES, a.stores.len());
    for (node, store) in store_nodes.zip(&a.stores) {
        write_store(b, node, store);
    }
    b.put_u32_list(n, l::AREA_ROOMS_VIEWED, &a.rooms_viewed);
    let sound_nodes = b.alloc_struct_list(n, l::AREA_SOUNDS, a.sound_objects.len());
    for (node, sound) in sound_nodes.zip(&a.sound_objects) {
        write_sound(b, node, sound);
    }
    b.put_opt_unset_i32(n, l::AREA_MIN_CREATURE_IMPORTANCE, a.min_creature_importance);
    write_effects(b, n, &a.effects);
    write_variables(b, n, &a.vars);
}
