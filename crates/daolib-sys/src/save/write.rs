//! A saved game written in the original's format (core's `savegame::Write`, DAOLib #221, through the shim's
//! `dl_save_write`): Paragon's model of a save (the `Saved*` structs, which capture.rs builds from the running game)
//! laid over the original file's bytes. The model is copied into the shim's plain C views (the ones the reader fills),
//! and the shim lays them over what core read of the original, object by object by id: what the model does not carry
//! stays as the file has it. The mapping to core's fields is the shim's (native/save_write.inc), in one place.

use super::{
    DataArrays, Meta, Save, SavedArea, SavedCommand, SavedCreature, SavedEffect, SavedItem, SavedPlaceable, SavedQuest,
    SavedSound, SavedStore, SavedSubaction, SavedTactics, SavedTrigger, SavedWaypoint, Stat, Var, VarValue, sys,
};
use crate::{Result, last_error};
use std::ffi::{CStr, CString, c_char};
use std::ptr::null;

/// What the views point into, kept until the call is done.
#[derive(Default)]
struct Arena {
    strings: Vec<CString>,
    lists: Vec<Box<dyn std::any::Any>>,
}

impl Arena {
    fn s(&mut self, text: &str) -> *const c_char {
        let c = CString::new(text.replace('\0', "")).unwrap_or_default();
        let p = c.as_ptr();
        self.strings.push(c);
        p
    }

    /// A list kept, as a pointer and a count; null and 0 for none.
    fn v<T: 'static>(&mut self, list: Vec<T>) -> (*const T, u32) {
        if list.is_empty() {
            return (null(), 0);
        }
        let held = list.into_boxed_slice();
        let at = (held.as_ptr(), held.len() as u32);
        self.lists.push(Box::new(held));
        at
    }

    fn strs(&mut self, list: &[String]) -> (*const *const c_char, u32) {
        let pointers: Vec<*const c_char> = list.iter().map(|s| self.s(s)).collect();
        self.v(pointers)
    }

    fn one<T: 'static>(&mut self, value: T) -> *const T {
        self.v(vec![value]).0
    }
}

fn zeroed<T>() -> T {
    // SAFETY: only the views, whose fields are integers, floats and pointers, all valid as zero.
    unsafe { std::mem::zeroed() }
}

fn data(a: &mut Arena, d: &DataArrays) -> sys::dl_sv_data {
    let mut o: sys::dl_sv_data = zeroed();
    (o.ints, o.int_count) = a.v(d.ints.clone());
    (o.floats, o.float_count) = a.v(d.floats.clone());
    (o.bools, o.bool_count) = a.v(d.bools.iter().map(|b| u8::from(*b != 0)).collect());
    (o.objects, o.object_count) = a.v(d.objects.clone());
    (o.strings, o.string_count) = a.strs(&d.strings);
    (o.vectors, o.vector_count) = {
        let (p, n) = a.v(d.vectors.iter().flatten().copied().collect::<Vec<f32>>());
        (p, if p.is_null() { 0 } else { n / 3 })
    };
    (o.quaternions, o.quaternion_count) = {
        let (p, n) = a.v(d.quaternions.iter().flatten().copied().collect::<Vec<f32>>());
        (p, if p.is_null() { 0 } else { n / 4 })
    };
    o
}

fn vars(a: &mut Arena, vars: &[Var]) -> (*const sys::dl_sv_var, u32) {
    let list = vars
        .iter()
        .map(|v| {
            let mut o: sys::dl_sv_var = zeroed();
            o.name = a.s(&v.name);
            o.text = a.s("");
            match &v.value {
                VarValue::Int(i) => o.int_value = *i,
                VarValue::Float(f) => {
                    o.kind = 1;
                    o.float_value = *f;
                }
                VarValue::Text(t) => {
                    o.kind = 2;
                    o.text = a.s(t);
                }
                VarValue::Object(id) => {
                    o.kind = 3;
                    o.object_value = *id;
                }
                VarValue::Resource(r) => {
                    o.kind = 4;
                    o.text = a.s(r);
                }
            }
            o
        })
        .collect();
    a.v(list)
}

fn effects(a: &mut Arena, effects: &[SavedEffect]) -> (*const sys::dl_sv_effect, u32) {
    let list = effects
        .iter()
        .map(|e| {
            let mut o: sys::dl_sv_effect = zeroed();
            o.id = e.id;
            o.kind = e.kind;
            o.duration_type = e.duration_type;
            // The model keeps seconds, the save milliseconds.
            o.duration = (e.duration * 1000.0).round() as i32;
            o.time_index = (e.time_index * 1000.0).round() as i32;
            o.animation = e.animation;
            o.priority = e.priority;
            o.creator = e.creator;
            o.ability = e.ability;
            o.flags = e.flags;
            o.engine = data(a, &e.engine);
            o.data = data(a, &e.data);
            o
        })
        .collect();
    a.v(list)
}

fn items(a: &mut Arena, items: &[SavedItem]) -> (*const sys::dl_sv_item, u32) {
    let list = items
        .iter()
        .map(|i| {
            let mut o: sys::dl_sv_item = zeroed();
            o.id = i.id;
            o.template_resref = a.s(&i.template);
            o.tag = a.s(&i.tag);
            o.position = i.position;
            o.cost = i.cost;
            o.base_cost = i.base_cost;
            o.stack = i.stack;
            o.ability = i.ability;
            (o.properties, o.property_count) = a.v(i.properties.clone());
            (o.powers, o.power_count) = a.v(i.powers.clone());
            (o.property_effects, o.property_effect_count) = a.v(i.property_effects.clone());
            (o.subitems, o.subitem_count) = a.strs(&i.subitems);
            o.crafting_recipe = i.crafting_recipe;
            o.droppable = u8::from(i.droppable);
            o.damaged = u8::from(i.damaged);
            o.irremovable = u8::from(i.irremovable);
            o.indestructible = u8::from(i.indestructible);
            o.stealable = u8::from(i.stealable);
            o.infinite = u8::from(i.infinite);
            o.plot = u8::from(i.plot);
            o.material = i.material;
            (o.vars, o.var_count) = vars(a, &i.vars);
            (o.effects, o.effect_count) = effects(a, &i.effects);
            (o.property_vfx, o.property_vfx_count) = a.v(i.property_vfx.clone());
            (o.has_current_vfx_property, o.current_vfx_property) = i.current_vfx.map_or((0, 0), |v| (1, v));
            (o.has_current_vfx_power, o.current_vfx_power) = i.current_vfx_power.map_or((0, 0), |v| (1, v));
            (o.has_heraldry, o.heraldry) = i.heraldry.map_or((0, 0), |v| (1, v));
            o
        })
        .collect();
    a.v(list)
}

fn stats(a: &mut Arena, stats: &[Stat]) -> (*const sys::dl_sv_stat, u32) {
    let list = stats
        .iter()
        .map(|s| sys::dl_sv_stat {
            property: s.property,
            base: s.base,
            modifier: s.modifier,
            has_current: i32::from(s.current.is_some()),
            current: s.current.unwrap_or(0.0),
            has_regen: i32::from(s.regen.is_some()),
            regen: s.regen.unwrap_or(0),
            has_combat_regen: i32::from(s.combat_regen.is_some()),
            combat_regen: s.combat_regen.unwrap_or(0),
        })
        .collect();
    a.v(list)
}

fn command(a: &mut Arena, c: &SavedCommand) -> sys::dl_sv_command {
    sys::dl_sv_command {
        kind: c.kind,
        is_static: u8::from(c.is_static),
        player_issued: u8::from(c.player_issued),
        data: data(a, &c.data),
    }
}

fn subactions(a: &mut Arena, list: &[SavedSubaction]) -> (*const sys::dl_sv_subaction, u32) {
    let list = list
        .iter()
        .map(|s| sys::dl_sv_subaction {
            id: s.kind,
            flag: u8::from(s.flag),
            interruptable: s.interruptable,
            time_index: s.elapsed_ms,
            last_time_index: s.last_ms,
            length: s.length_ms,
            start_time: s.delay_ms,
            data: data(a, &s.data),
        })
        .collect();
    a.v(list)
}

/// The queue's fields, the same in a creature, a placeable and a trigger.
struct Queue {
    commands: (*const sys::dl_sv_command, u32),
    current: *const sys::dl_sv_command,
    subactions: (*const sys::dl_sv_subaction, u32),
    has: i32,
}

fn queue(
    a: &mut Arena,
    commands: &[SavedCommand],
    current: &Option<SavedCommand>,
    subs: &Option<Vec<SavedSubaction>>,
) -> Queue {
    let list = commands.iter().map(|c| command(a, c)).collect();
    let current = current.as_ref().map_or(null(), |c| {
        let c = command(a, c);
        a.one(c)
    });
    Queue {
        commands: a.v(list),
        current,
        subactions: subs.as_ref().map_or((null(), 0), |s| subactions(a, s)),
        has: i32::from(subs.is_some()),
    }
}

fn tactic_entries(a: &mut Arena, rows: &[super::SavedTacticEntry]) -> (*const sys::dl_sv_tactic_entry, u32) {
    let list = rows
        .iter()
        .map(|e| sys::dl_sv_tactic_entry {
            target_object: e.target_object,
            condition_object: e.condition_object,
            enabled: u8::from(e.enabled),
            target: e.target,
            condition: e.condition,
            command: e.command,
            command_param: e.command_param,
            item_tag: a.s(&e.item_tag),
            item_resref: a.s(&e.item_resref),
        })
        .collect();
    a.v(list)
}

fn tactics(a: &mut Arena, t: &SavedTactics) -> *const sys::dl_sv_tactics {
    let mut o: sys::dl_sv_tactics = zeroed();
    o.enabled = u8::from(t.enabled);
    o.dirty = u8::from(t.dirty);
    o.preset_type = t.preset_type;
    o.preset_index = t.preset_index;
    (o.entries, o.entry_count) = tactic_entries(a, &t.entries);
    (o.preset_list, o.preset_count) = a.v(t.preset_list.clone());
    let custom = t
        .custom
        .iter()
        .map(|rows| {
            let (entries, entry_count) = tactic_entries(a, rows);
            sys::dl_sv_tactic_list { entries, entry_count }
        })
        .collect();
    (o.custom, o.custom_count) = a.v(custom);
    a.one(o)
}

fn creature(a: &mut Arena, c: &SavedCreature) -> sys::dl_sv_creature {
    let mut o: sys::dl_sv_creature = zeroed();
    o.plot_giver = u8::from(c.plot_giver);
    o.id = c.id;
    o.template_resref = a.s(&c.template);
    o.tag = a.s(&c.tag);
    o.position = c.position;
    o.orientation = c.orientation;
    o.active = u8::from(c.active);
    o.follower_state = c.follower_state as u8;
    o.event_script = a.s(&c.event_script);
    o.has_name_strref = i32::from(c.name_strref.is_some());
    o.name_strref = c.name_strref.unwrap_or(0);
    o.name = a.s(c.name.as_deref().unwrap_or(""));
    o.immortal = u8::from(c.immortal);
    o.plot = u8::from(c.plot);
    o.group = c.group;
    o.team = c.team;
    o.race = c.race;
    o.rank = c.rank;
    o.importance = c.importance;
    o.no_perm_death = u8::from(c.no_perm_death);
    o.time_since_death = c.time_since_death;
    o.body_bag_id = c.body_bag_id.map_or(-1, |b| b as i32);
    o.stealth = c.stealth;
    o.items_scaled = u8::from(c.items_scaled);
    o.can_level_up = c.can_level_up;
    o.controllable = u8::from(c.controllable);
    o.interactive = u8::from(c.interactive);
    o.trackable = u8::from(c.trackable);
    o.non_party = u8::from(c.non_party);
    o.follower_substate = c.follower_substate;
    o.follower_locked = u8::from(c.follower_locked);
    o.follower_follow = u8::from(c.follower_follow);
    o.roam_radius = c.roam_radius;
    o.roam_center = c.roam_center;
    o.pool_name = a.s(&c.pool_name);
    o.pool_available = c.pool_available.map_or(-1, i32::from);
    o.has_stats = i32::from(c.has_stats);
    (o.spells, o.spell_count) = a.v(c.spells.clone());
    (o.talents, o.talent_count) = a.v(c.talents.clone());
    (o.skills, o.skill_count) = a.v(c.skills.clone());
    (o.modal_abilities, o.modal_ability_count) = a.v(c.modal_abilities.clone());
    (o.stats, o.stat_count) = stats(a, &c.stats);
    (o.heroic_stats, o.heroic_stat_count) = stats(a, &c.heroic_stats);
    (o.heroic_party_stats, o.heroic_party_stat_count) = stats(a, &c.heroic_party_stats);
    // The quick bars as the writer 0x0062B1E0 puts them (DAOLib dev/GUI.md, "The quickbar"): each slot with its bar and
    // its number (always written for Paragon's own; a slot read without one stays without, DAOLib #248);
    // native/save_write.inc lays them on the CPS1.
    let slots = c
        .quickslots
        .iter()
        .map(|q| sys::dl_sv_quickslot {
            ability: q.ability,
            item_tag: a.s(&q.item_tag),
            template_resref: a.s(&q.template),
            number: q.number.unwrap_or(0),
            has_number: u8::from(q.number.is_some()),
            bar: q.bar,
        })
        .collect();
    (o.quickslots, o.quickslot_count) = a.v(slots);
    o.has_quickbar = u8::from(c.has_quickbar);
    o.current_quickbar = c.current_quickbar;
    o.quickbar_locked = u8::from(c.quickbar_locked);
    o.auto_level_up = c.auto_level_up as i8 as u8;
    o.module_names = a.s(&c.module_names);
    o.module_overrides = a.s(&c.module_overrides);
    let app = &c.appearance;
    o.has_appearance_type = i32::from(app.kind.is_some());
    o.appearance_type = app.kind.unwrap_or(0);
    o.has_appearance_gender = i32::from(app.gender.is_some());
    o.appearance_gender = app.gender.unwrap_or(0);
    o.has_appearance_original = i32::from(app.original.is_some());
    o.appearance_original = app.original.unwrap_or(0);
    o.gore = app.gore;
    o.decapitated = u8::from(app.decapitated);
    (o.heraldry, o.heraldry_count) = a.v(app.heraldry.iter().map(|h| *h as u8).collect());
    o.morph_name = a.s(&app.morph_name);
    (o.class_ranks, o.class_rank_count) = a.v(c.class_ranks.iter().flat_map(|(c, r)| [*c, *r]).collect());
    o.class_rank_count = c.class_ranks.len() as u32;
    if let Some(p) = &c.portrait {
        o.has_portrait = 1;
        o.portrait = [
            p.pitch,
            p.yaw,
            p.tint,
            p.expression,
            p.distance,
            p.position_h,
            p.position_v,
        ];
    }
    o.equipment_set = c.equipment_set;
    (o.equipment, o.equipment_count) = items(a, &c.equipment);
    (o.backpack, o.backpack_count) = items(a, &c.backpack);
    (o.plot_items, o.plot_item_count) = items(a, &c.plot_items);
    o.money = c.money;
    (o.effects, o.effect_count) = effects(a, &c.effects);
    (o.vars, o.var_count) = vars(a, &c.vars);
    (o.morph, o.morph_size) = a.v(c.morph.clone());
    o.sound_set = a.s(&c.sound_set);
    let q = queue(a, &c.commands, &c.current_command, &c.current_subactions);
    o.commands = q.commands.0;
    o.command_count = q.commands.1;
    o.current_command = q.current;
    o.subactions = q.subactions.0;
    o.subaction_count = q.subactions.1;
    o.has_action_queue = q.has;
    o.tactics = c.tactics.as_ref().map_or(null(), |t| tactics(a, t));
    o
}

fn placeable(a: &mut Arena, p: &SavedPlaceable) -> sys::dl_sv_placeable {
    let mut o: sys::dl_sv_placeable = zeroed();
    o.plot_giver = u8::from(p.plot_giver);
    o.id = p.id;
    o.template_resref = a.s(&p.template);
    o.tag = a.s(&p.tag);
    o.position = p.position;
    o.orientation = p.orientation;
    o.state = p.state;
    o.useable = u8::from(p.useable);
    o.active = u8::from(p.active);
    o.immortal = u8::from(p.immortal);
    o.plot = u8::from(p.plot);
    o.health = p.health;
    o.max_health = p.max_health;
    o.event_script = a.s(&p.event_script);
    (o.items, o.item_count) = items(a, &p.items);
    (o.has_max_items, o.max_items) = (i32::from(p.max_items.is_some()), p.max_items.unwrap_or(0));
    o.treasure_group = p.treasure_group;
    o.rank = p.rank;
    o.team = p.team;
    o.pick_lock = p.pick_lock;
    o.trap_detected = u8::from(p.trap_detected);
    o.has_detect_check = i32::from(p.detect_check.is_some());
    o.detect_check = p.detect_check.unwrap_or(0);
    o.has_disarm_check = i32::from(p.disarm_check.is_some());
    o.disarm_check = p.disarm_check.unwrap_or(0);
    o.body_bag = u8::from(p.body_bag);
    o.lootable_object = p.lootable_object.map_or(-1, |c| c as i32);
    o.lootable_appearance = p.lootable_appearance.map_or(-1, i32::from);
    o.has_interaction_radius = i32::from(p.interaction_radius.is_some());
    o.interaction_radius = p.interaction_radius.unwrap_or(0.0);
    (o.effects, o.effect_count) = effects(a, &p.effects);
    (o.vars, o.var_count) = vars(a, &p.vars);
    let q = queue(a, &p.commands, &p.current_command, &p.current_subactions);
    o.commands = q.commands.0;
    o.command_count = q.commands.1;
    o.current_command = q.current;
    o.subactions = q.subactions.0;
    o.subaction_count = q.subactions.1;
    o.has_action_queue = q.has;
    o
}

fn trigger(a: &mut Arena, t: &SavedTrigger, whole: bool) -> sys::dl_sv_trigger {
    let mut o: sys::dl_sv_trigger = zeroed();
    o.id = t.id;
    o.kind = a.s(&t.kind);
    o.template_resref = a.s(&t.template);
    o.tag = a.s(&t.tag);
    o.position = t.position;
    o.orientation = t.orientation;
    o.active = u8::from(t.active);
    o.event_script = a.s(&t.event_script);
    // The points as the save keeps them (16101: x, y and z of each, less the position). An older save of Paragon's kept x
    // and y of each, absolute, which is not the engine's: none is given then, and a trigger the file has keeps its own.
    (o.geometry, o.point_count) = if whole {
        a.v(t.geometry.clone())
    } else {
        (std::ptr::null(), 0)
    };
    (o.vars, o.var_count) = vars(a, &t.vars);
    let q = queue(a, &t.commands, &t.current_command, &t.current_subactions);
    o.commands = q.commands.0;
    o.command_count = q.commands.1;
    o.current_command = q.current;
    o.subactions = q.subactions.0;
    o.subaction_count = q.subactions.1;
    o.has_action_queue = q.has;
    if let Some(r) = &t.reverb {
        o.has_reverb = 1;
        o.reverb = a.s(r);
    }
    (o.sounds, o.sound_count) = sounds(a, &t.sounds);
    if let Some(m) = &t.music {
        o.has_music = 1;
        (o.music_enter_state, o.music_exit_state) = (m.enter_state, m.exit_state);
        (o.music_enter_delay, o.music_exit_delay) = (m.enter_delay_s, m.exit_delay_s);
    }
    // Its class (16112), for a trigger the file does not have; -1 where the model does not know it.
    o.r#type = t.trigger_type.unwrap_or(-1);
    o
}

fn aoe(a: &mut Arena, e: &crate::save::SavedAoe) -> sys::dl_sv_aoe {
    let mut o: sys::dl_sv_aoe = zeroed();
    o.id = e.id;
    o.position = e.position;
    o.orientation = e.orientation;
    o.event_script = a.s(&e.event_script);
    o.tag = a.s(&e.tag);
    o.row = e.row;
    o.shape = e.shape;
    (o.radius, o.width, o.length) = (e.radius, e.width, e.length);
    o.creator = e.creator as i32;
    o.duration_ms = e.duration_ms;
    o.duration_type = e.duration_type;
    o.linked = u8::from(e.linked);
    o.ability = e.ability;
    o.flags = e.flags;
    o.stationary = u8::from(e.stationary);
    o
}

fn sounds(a: &mut Arena, l: &[SavedSound]) -> (*const sys::dl_sv_sound, u32) {
    let list = l
        .iter()
        .map(|s| {
            let mut o: sys::dl_sv_sound = zeroed();
            o.id = s.id;
            o.tag = a.s(&s.tag);
            o.name = a.s(&s.event);
            o.position = s.position;
            o.orientation = s.orientation;
            o.active = i32::from(s.active);
            o.volume = s.volume;
            o.pitch = s.pitch;
            o.fade_in = s.fade_in_ms;
            o.fade_out = s.fade_out_ms;
            o.max_distance_mult = s.max_distance_mult;
            o.cone_inside = s.cone_inside;
            o.cone_outside = s.cone_outside;
            o.cone_volume = s.cone_volume;
            o.priority = s.priority;
            o.occludable = i32::from(s.occludable);
            o
        })
        .collect();
    a.v(list)
}

fn waypoint(a: &mut Arena, w: &SavedWaypoint) -> sys::dl_sv_waypoint {
    let mut o: sys::dl_sv_waypoint = zeroed();
    o.id = w.id;
    o.tag = a.s(&w.tag);
    o.position = w.position;
    o.orientation = w.orientation;
    o.active = u8::from(w.active);
    if let Some(n) = &w.map_note {
        o.has_map_note = 1;
        o.map_note_enabled = u8::from(n.enabled);
        o.map_note_type = n.kind;
        o.map_note_text = n.text;
    } else {
        o.map_note_text = u32::MAX;
    }
    o
}

fn area(a: &mut Arena, s: &SavedArea) -> sys::dl_sv_area {
    let mut o: sys::dl_sv_area = zeroed();
    o.tag = a.s(&s.tag);
    o.id = s.id;
    let list = s.placeables.iter().map(|p| placeable(a, p)).collect();
    (o.placeables, o.placeable_count) = a.v(list);
    let list = s.creatures.iter().map(|c| creature(a, c)).collect();
    (o.creatures, o.creature_count) = a.v(list);
    let list = s.triggers.iter().map(|t| trigger(a, t, s.whole)).collect();
    (o.triggers, o.trigger_count) = a.v(list);
    let list = s.waypoints.iter().map(|w| waypoint(a, w)).collect();
    (o.waypoints, o.waypoint_count) = a.v(list);
    (o.rooms_viewed, o.room_viewed_count) = a.v(s.rooms_viewed.clone());
    (o.effects, o.effect_count) = effects(a, &s.effects);
    (o.vars, o.var_count) = vars(a, &s.vars);
    (o.explored, o.explored_size) = a.v(s.explored.clone());
    let list = s.stores.iter().map(|st| store(a, st)).collect();
    (o.stores, o.store_count) = a.v(list);
    // Their count is the list's: a save of Paragon's from before they were kept has none, and the file's stay.
    (o.sounds, o.sound_count) = sounds(a, &s.sound_objects);
    let list = s.aoe_objects.iter().map(|e| aoe(a, e)).collect();
    (o.aoes, o.aoe_count) = a.v(list);
    o.whole = i32::from(s.whole);
    if let Some(min) = s.min_creature_importance {
        o.has_min_creature_importance = 1;
        o.min_creature_importance = min;
    }
    o
}

fn store(a: &mut Arena, s: &SavedStore) -> sys::dl_sv_store {
    let mut o: sys::dl_sv_store = zeroed();
    o.id = s.id;
    o.template_resref = a.s(&s.template);
    o.tag = a.s(&s.tag);
    o.position = s.position;
    o.event_script = a.s(&s.event_script);
    let opt = |v: Option<i32>| (i32::from(v.is_some()), v.unwrap_or(0));
    (o.has_markup, o.markup) = opt(s.markup);
    (o.has_markdown, o.markdown) = opt(s.markdown);
    (o.has_gold, o.gold) = opt(s.gold);
    (o.has_max_buy_price, o.max_buy_price) = opt(s.max_buy_price);
    (o.has_max_items, o.max_items) = opt(s.max_items);
    (o.will_not_buy, o.will_not_buy_count) = a.v(s.will_not_buy.clone());
    (o.will_only_buy, o.will_only_buy_count) = a.v(s.will_only_buy.clone());
    (o.items, o.item_count) = items(a, &s.items);
    o
}

fn quests(a: &mut Arena, quests: &[SavedQuest]) -> (*const sys::dl_sv_quest, u32) {
    let list = quests
        .iter()
        .map(|q| sys::dl_sv_quest {
            resref: a.s(&q.resref),
            parent: a.s(&q.parent),
            group: a.s(&q.group),
            completed: u8::from(q.completed),
            has_title: i32::from(q.title.is_some()),
            title: q.title.unwrap_or(u32::MAX),
            has_text: i32::from(q.text.is_some()),
            text: q.text.unwrap_or(u32::MAX),
            updated: u8::from(q.updated.unwrap_or(false)),
            area_tag: a.s(q.area.as_deref().unwrap_or("")),
            offer_id: a.s(q.offer_id.as_deref().unwrap_or("")),
        })
        .collect();
    a.v(list)
}

fn campaign(a: &mut Arena, c: &super::SavedCampaign) -> sys::dl_sv_campaign {
    let mut o: sys::dl_sv_campaign = zeroed();
    o.id = c.id;
    o.resource = a.s(&c.resource);
    // The model keeps none where the save it came from had none; the original's own default is the engine's 60000.
    o.creature_time_before_decay = c.creature_time_before_decay.unwrap_or(60_000);
    (o.vars, o.var_count) = vars(a, &c.vars);
    o.entry_area = a.s(&c.entry_area);
    o.entry_area_list = a.s(&c.entry_area_list);
    o.entry_position = c.entry_position;
    o.entry_orientation = c.entry_orientation;
    let list = c
        .groups
        .iter()
        .map(|(id, hostile)| {
            let (hostiles, hostile_count) = a.v(hostile.clone());
            sys::dl_sv_group {
                id: *id,
                hostiles,
                hostile_count,
            }
        })
        .collect();
    (o.groups, o.group_count) = a.v(list);
    (o.active, o.active_count) = quests(a, &c.journal_active);
    (o.completed, o.completed_count) = quests(a, &c.journal_completed);
    (o.bare, o.bare_count) = quests(a, &c.journal_bare);
    o.journal_marked = a.s(&c.journal_marked);
    o.journal_story_text = c.journal_story_text.unwrap_or(super::NO_STRREF);
    let list = c
        .journal_groups
        .iter()
        .map(|g| sys::dl_sv_journal_group {
            resref: a.s(&g.resref),
            priority: g.priority,
            open_in_current: u8::from(g.open_in_current),
            open_in_completed: u8::from(g.open_in_completed),
        })
        .collect();
    (o.journal_groups, o.journal_group_count) = a.v(list);
    let list = c
        .plot_destinations
        .iter()
        .map(|(tag, guids)| {
            let (guids, guid_count) = a.strs(guids);
            sys::dl_sv_destination {
                tag: a.s(tag),
                guids,
                guid_count,
            }
        })
        .collect();
    (o.destinations, o.destination_count) = a.v(list);
    let list = c
        .journal_conversations
        .iter()
        .map(|conv| {
            let lines = conv
                .iter()
                .map(|l| sys::dl_sv_conv_line {
                    speaker: l[0],
                    text: l[1],
                    reply: u8::from(l[2] != 0),
                })
                .collect();
            let (lines, line_count) = a.v(lines);
            sys::dl_sv_conversation { lines, line_count }
        })
        .collect();
    (o.conversations, o.conversation_count) = a.v(list);
    let list = c
        .plot_actions
        .iter()
        .map(|p| sys::dl_sv_plot_action {
            id: p[0],
            state: p[1],
            count: p[2],
            updated: p[3],
        })
        .collect();
    (o.plot_actions, o.plot_action_count) = a.v(list);
    o.plot_actions_enabled = u8::from(c.plot_actions_enabled);
    o.plot_actions_set = c.plot_actions_set.unwrap_or(0);
    o.world_map = a.s(&c.world_map);
    o.world_map_secondary = a.s(&c.world_map_secondary);
    let list = c
        .ambient_dialogs
        .iter()
        .map(|d| sys::dl_sv_ambient {
            owner: d.owner,
            speaker: d.speaker,
            conversation: a.s(&d.conversation),
            line: d.line,
        })
        .collect();
    (o.ambient, o.ambient_count) = a.v(list);
    o.world_map_gui = c.world_map_gui;
    o.world_map_last_pin = c.world_map_last_pin;
    let list = c
        .world_map_pins
        .iter()
        .map(|(map, tag, state)| sys::dl_sv_pin {
            map: a.s(map),
            tag: a.s(tag),
            state: *state,
            // Without a list (an older JSON save), the flag follows the state, as the reader of such a save took it.
            activated: i32::from(match &c.world_map_activated {
                Some(list) => list.iter().any(|(m, t)| m == map && t == tag),
                None => *state != 1,
            }),
            flash: i32::from(c.world_map_flashing.iter().any(|(m, t)| m == map && t == tag)),
            name_strref: c
                .world_map_pin_names
                .iter()
                .find(|(m, t, _)| m == map && t == tag)
                .map_or(u32::MAX, |(.., strref)| *strref),
            last_state: c
                .world_map_pin_last_states
                .iter()
                .find(|(m, t, _)| m == map && t == tag)
                .map_or(0, |(.., state)| *state),
        })
        .collect();
    (o.pins, o.pin_count) = a.v(list);
    let list: Vec<sys::dl_sv_wm_map> = c
        .world_map_maps
        .iter()
        .map(|m| {
            let mut v: sys::dl_sv_wm_map = zeroed();
            v.tag = a.s(&m.tag);
            v.player = a.s(&m.player);
            let points = |p: &[(f32, f32)]| p.iter().map(|&(x, y)| sys::dl_sv_point { x, y }).collect::<Vec<_>>();
            (v.before, v.before_count) = a.v(points(&m.before));
            (v.after, v.after_count) = a.v(points(&m.after));
            v
        })
        .collect();
    (o.maps, o.map_count) = a.v(list);
    o
}

fn party(a: &mut Arena, p: &super::SavedParty) -> sys::dl_sv_party {
    let mut o: sys::dl_sv_party = zeroed();
    o.id = p.id;
    let list = p.pool.iter().map(|c| creature(a, c)).collect();
    (o.pool, o.pool_count) = a.v(list);
    (o.backpack, o.backpack_count) = items(a, &p.backpack);
    (o.plot_items, o.plot_item_count) = items(a, &p.plot_items);
    o.money = p.money;
    (o.has_max_items, o.max_items) = (i32::from(p.max_items.is_some()), p.max_items.unwrap_or(0));
    (o.recipes, o.recipe_count) = a.v(p.recipes.clone());
    o.selected = p.selected;
    o.leader = p.leader;
    let list = p
        .approval
        .iter()
        .map(|(id, level)| sys::dl_sv_approval {
            id: *id,
            level: *level,
            desc_strref: p.approval_desc.iter().find(|d| d.0 == *id).map_or(u32::MAX, |d| d.1),
        })
        .collect();
    (o.approvals, o.approval_count) = a.v(list);
    o.picker_gui_status = p.picker_gui_status;
    o.hold_positions = u8::from(p.hold_positions.unwrap_or(false));
    o.run_in_drive_mode = u8::from(p.run_in_drive_mode.unwrap_or(false));
    o.quickbar_locked = u8::from(p.quickbar_locked.unwrap_or(false));
    o.auto_level_default = u8::from(p.auto_level_default.unwrap_or(false));
    let list = p
        .plots
        .iter()
        .map(|e| sys::dl_sv_plot {
            guid: a.s(&e.guid),
            words: e.words,
        })
        .collect();
    (o.plots, o.plot_count) = a.v(list);
    (o.seen_lines, o.seen_line_count) = a.v(p.seen_lines.clone());
    (o.unread_codex, o.unread_codex_count) = a.strs(&p.unread_codex);
    o.backpack_sort = p.backpack_sort;
    o.quickbar_expand = p.quickbar_expand;
    let list = p
        .stored_items
        .iter()
        .map(|s| sys::dl_sv_stored_item {
            item: s.item,
            owner: s.owner,
            slot: s.slot,
            weapon_set: s.weapon_set,
        })
        .collect();
    (o.stored_items, o.stored_item_count) = a.v(list);
    (o.new_items, o.new_item_count) = a.v(p.new_items.clone());
    o
}

/// A save written: its bytes and what the writing could not do.
#[derive(Clone, Debug, Default)]
pub struct Written {
    pub bytes: Vec<u8>,
    /// What core could not put in the file (one line each: the struct's template, the field's label, why, how many),
    /// and the shim's notes.
    pub report: String,
    /// The object ids the written save holds more than once (core's `duplicateIds`).
    pub duplicate_ids: Vec<u32>,
    /// Objects made that the file had not, objects left out that the model no longer has, objects given a fresh id
    /// because their own was taken, and members core could not write.
    pub created: u32,
    pub removed: u32,
    pub renumbered: u32,
    pub unwritten: u32,
}

struct Handle(*mut sys::dl_save_written);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { sys::dl_save_written_free(self.0) };
    }
}

impl Save {
    /// The save as the original's file: `original` (the `.das` this save was read from, or the one it is to be laid
    /// over) with this model's state written into it. The areas laid over are those the model holds whole and, for the
    /// kept areas it reads from a file, those the file gives.
    pub fn write_original(&self, original: &[u8]) -> Result<Written> {
        let _phase = crate::profile::phase("core savegame::Write");
        let mut a = Arena::default();
        let mut top: sys::dl_sv_top = zeroed();
        top.campaign = campaign(&mut a, &self.campaign);
        top.hero = creature(&mut a, &self.hero);
        top.has_party = self.has_party.into();
        top.party = party(&mut a, &self.party);
        top.seconds_played = self.seconds_played;
        top.build = self.build;
        top.cheat_used = self.cheat_used.into();
        top.map_zoom = self.map_zoom;
        top.map_legend = self.map_legend.into();
        top.world_day = self.world_timer.0;
        top.world_time = self.world_timer.1;
        top.next_effect_id = self.next_effect_id;
        top.last_object_id = self.last_object_id;
        let events = self
            .events
            .iter()
            .map(|e| {
                let mut o: sys::dl_sv_event = zeroed();
                o.kind = a.s(&e.kind);
                o.day = e.day;
                o.time = e.time;
                o.caller = e.caller;
                o.target = e.target;
                o.id = e.id;
                o.script_name = a.s("");
                if let Some(s) = &e.script {
                    o.has_script = 1;
                    o.script_type = s.kind;
                    o.script_creator = s.creator;
                    o.script_target = s.target;
                    o.script_name = a.s(&s.script);
                    o.script_data = data(&mut a, &s.data);
                }
                o
            })
            .collect();
        (top.events, top.event_count) = a.v(events);
        // The areas: those held whole, then the file's others as the save reads them.
        let mut tags: Vec<String> = self.areas.iter().map(|x| x.tag.clone()).collect();
        for t in &self.area_tags {
            if !tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                tags.push(t.clone());
            }
        }
        let areas: Vec<sys::dl_sv_area> = tags
            .iter()
            .filter_map(|t| self.area(t))
            .map(|saved| area(&mut a, &saved))
            .collect();
        let (areas, count) = a.v(areas);
        let raw = unsafe { sys::dl_save_write(original.as_ptr(), original.len(), &top, areas, count) };
        if raw.is_null() {
            return Err(last_error());
        }
        let handle = Handle(raw);
        let (mut len, mut dups) = (0usize, 0u32);
        let (mut created, mut removed, mut renumbered, mut unwritten) = (0, 0, 0, 0);
        let bytes = unsafe {
            let p = sys::dl_save_written_bytes(handle.0, &mut len);
            std::slice::from_raw_parts(p, len).to_vec()
        };
        let duplicate_ids = unsafe {
            let p = sys::dl_save_written_duplicates(handle.0, &mut dups);
            if dups == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(p, dups as usize).to_vec()
            }
        };
        unsafe { sys::dl_save_written_counts(handle.0, &mut created, &mut removed, &mut renumbered, &mut unwritten) };
        let report = unsafe { CStr::from_ptr(sys::dl_save_written_report(handle.0)) }
            .to_string_lossy()
            .into_owned();
        Ok(Written {
            bytes,
            report,
            duplicate_ids,
            created,
            removed,
            renumbered,
            unwritten,
        })
    }
}

/// A save with nothing in it (core's `savegame::Blank`): the `original` of [`Save::write_original`] for a game that
/// was not loaded from a save, with every scalar the engine writes for the caller to set.
pub fn blank() -> Result<Vec<u8>> {
    let raw = unsafe { sys::dl_save_blank() };
    if raw.is_null() {
        return Err(last_error());
    }
    let handle = Handle(raw);
    let mut len = 0usize;
    let p = unsafe { sys::dl_save_written_bytes(handle.0, &mut len) };
    Ok(unsafe { std::slice::from_raw_parts(p, len) }.to_vec())
}

impl Meta {
    /// The metadata of a save written: `original`'s (the base slot's `.das.met`) with this one's fields set, or with no
    /// original core's blank metadata (`SaveMeta::Blank`) with them set.
    pub fn write(&self, original: Option<&[u8]>) -> Result<Vec<u8>> {
        let mut m: sys::dl_save_meta = zeroed();
        m.seconds_played = self.seconds_played;
        m.level = self.level;
        m.character_class = self.class;
        m.gender = self.gender;
        m.race = self.race;
        m.background = self.background;
        let put = |to: &mut [c_char], text: &str| {
            let n = text.len().min(to.len() - 1);
            for (d, s) in to.iter_mut().zip(text.as_bytes()[..n].iter()) {
                *d = *s as c_char;
            }
        };
        put(&mut m.area, &self.area);
        put(&mut m.name, &self.name);
        put(&mut m.character, &self.character);
        // The module lists, both or neither (`WriteMetadata` 0x00648110 writes 0x41A9 and 0x41AA together): written when the
        // module list is given, which a played game's never is empty; the file's own ride along otherwise. A list the
        // buffers cannot hold is an error, not a cut one.
        if !self.modules.is_empty() {
            for (text, to) in [
                (&self.modules, &mut m.modules),
                (&self.module_overrides, &mut m.module_overrides),
            ] {
                if text.len() >= to.len() {
                    return Err(crate::Error(format!(
                        "a module list of {} bytes does not fit the metadata",
                        text.len()
                    )));
                }
                put(to, text);
            }
        }
        let original = original.unwrap_or_default();
        let raw = unsafe { sys::dl_save_meta_write(original.as_ptr(), original.len(), &m) };
        if raw.is_null() {
            return Err(last_error());
        }
        let handle = Handle(raw);
        let mut len = 0usize;
        let p = unsafe { sys::dl_save_written_bytes(handle.0, &mut len) };
        Ok(unsafe { std::slice::from_raw_parts(p, len) }.to_vec())
    }
}
