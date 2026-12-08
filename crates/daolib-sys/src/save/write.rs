//! A saved game written in the original's format (`.das`, GFF4 type `SAVE`) and its metadata (`.das.met`, GFF4 type
//! `SVMT`), in pure Rust through [`paragon_formats::save`].
//!
//! Paragon's model of a save (the `Saved*` structs, which capture.rs builds from the running game) is overlaid onto the
//! parsed `original` file: what the model does not carry (the story so far, add-ins, optional fields that the file left
//! absent and the model did not change) stays as the file has it. When the overlaid save equals the parsed original,
//! the original bytes are returned unchanged.

use super::{
    DataArrays, Meta, NO_STRREF, Save, SavedAddIn, SavedAoe, SavedArea, SavedBark, SavedCampaign, SavedCommand,
    SavedCreature, SavedEffect, SavedEvent, SavedItem, SavedJournalGroup, SavedMusic, SavedParty, SavedPlaceable,
    SavedPlot, SavedPortrait, SavedQuest, SavedScriptEvent, SavedSound, SavedStore, SavedStoredItem, SavedSubaction,
    SavedTacticEntry, SavedTactics, SavedTrigger, SavedWaypoint, SavedWorldMapMap, Stat, Var, VarValue,
};
use crate::{Error, Result};
use paragon_formats::save as fmt;
use std::collections::HashSet;

const NO_OBJECT: u32 = fmt::NO_OBJECT;
const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const NO_TEAM: i32 = -1;
const LOADER_IMPORTANCE: i32 = -1;
const LOADER_NEXT_EFFECT_ID: i32 = 1;
const OBJECT_GROUP: u32 = 0;
const OBJECT_IDS: std::ops::Range<u32> = 1..0x3FFF_FFFF;

/// Tracks the highest object id and allocates fresh ids for newly created objects (`id == 0`).
struct IdAlloc {
    last_id: u32,
    allocated: u32,
}

impl IdAlloc {
    fn bump(last_id: &mut u32, id: u32) {
        if id != 0 && id != NO_OBJECT && OBJECT_IDS.contains(&id) {
            *last_id = (*last_id).max(id);
        }
    }

    fn scan_items(last_id: &mut u32, items: &[SavedItem]) {
        for i in items {
            Self::bump(last_id, i.id);
        }
    }

    fn scan_creature(last_id: &mut u32, c: &SavedCreature) {
        Self::bump(last_id, c.id);
        Self::scan_items(last_id, &c.equipment);
        Self::scan_items(last_id, &c.backpack);
        Self::scan_items(last_id, &c.plot_items);
    }

    fn new(save: &Save, base: &fmt::Save) -> Self {
        let mut last_id = save.last_object_id.max(base.last_object_id());
        Self::scan_creature(&mut last_id, &save.hero);
        for c in &save.party.pool {
            Self::scan_creature(&mut last_id, c);
        }
        Self::scan_items(&mut last_id, &save.party.backpack);
        Self::scan_items(&mut last_id, &save.party.plot_items);
        for a in &save.areas {
            Self::bump(&mut last_id, a.id);
            for c in &a.creatures {
                Self::scan_creature(&mut last_id, c);
            }
            for p in &a.placeables {
                Self::bump(&mut last_id, p.id);
                Self::scan_items(&mut last_id, &p.items);
            }
            for t in &a.triggers {
                Self::bump(&mut last_id, t.id);
            }
            for w in &a.waypoints {
                Self::bump(&mut last_id, w.id);
            }
            for s in &a.stores {
                Self::bump(&mut last_id, s.id);
                Self::scan_items(&mut last_id, &s.items);
            }
            for s in &a.sound_objects {
                Self::bump(&mut last_id, s.id);
            }
            for e in &a.aoe_objects {
                Self::bump(&mut last_id, e.id);
            }
        }
        Self { last_id, allocated: 0 }
    }

    fn next(&mut self) -> u32 {
        self.last_id = self.last_id.saturating_add(1);
        self.allocated += 1;
        self.last_id
    }
}

fn overlay_opt<T: PartialEq>(has_base: bool, base: Option<&T>, val: T, default: &T) -> Option<T> {
    if has_base && base.is_none() && &val == default {
        None
    } else {
        Some(val)
    }
}

fn overlay_str(has_base: bool, base: Option<&String>, val: &str) -> Option<String> {
    if has_base && base.is_none() && val.is_empty() {
        None
    } else {
        Some(val.to_owned())
    }
}

fn overlay_no_strref(base: Option<u32>, val: Option<u32>) -> Option<u32> {
    if val.is_none() && base == Some(NO_STRREF) {
        Some(NO_STRREF)
    } else {
        val
    }
}

fn overlay_no_object(base: Option<u32>, val: Option<u32>) -> Option<u32> {
    if val.is_none() && base == Some(NO_OBJECT) {
        Some(NO_OBJECT)
    } else {
        val
    }
}

fn overlay_id(has_base: bool, base: Option<u32>, val: u32, alloc: &mut IdAlloc, allocate_zero: bool) -> Option<u32> {
    if has_base && base.is_none() && val == 0 {
        None
    } else if val == 0 && allocate_zero {
        Some(alloc.next())
    } else {
        Some(val)
    }
}

fn data(d: &DataArrays) -> fmt::effect::DataArrays {
    fmt::effect::DataArrays {
        ints: d.ints.clone(),
        floats: d.floats.clone(),
        bools: d.bools.clone(),
        objects: d.objects.clone(),
        strings: d.strings.clone(),
        vectors: d.vectors.clone(),
        quaternions: d.quaternions.clone(),
    }
}

fn vars(list: &[Var]) -> Vec<fmt::variables::Var> {
    list.iter()
        .map(|v| fmt::variables::Var {
            name: v.name.clone(),
            value: match &v.value {
                VarValue::Int(i) => fmt::variables::VarValue::Int(*i),
                VarValue::Float(f) => fmt::variables::VarValue::Float(*f),
                VarValue::Text(t) => fmt::variables::VarValue::Text(t.clone()),
                VarValue::Object(o) => fmt::variables::VarValue::Object(*o),
                VarValue::Resource(r) => fmt::variables::VarValue::Resource(r.clone()),
            },
        })
        .collect()
}

fn effects(list: &[SavedEffect], base: &[fmt::effect::SavedEffect]) -> Vec<fmt::effect::SavedEffect> {
    list.iter()
        .map(|e| {
            let b = base.iter().find(|x| x.id == e.id);
            let saved_priority = match b {
                Some(b) if b.saved_priority.is_none() && e.priority == b.priority() => None,
                _ => Some(e.priority),
            };
            let flags = overlay_opt(b.is_some(), b.and_then(|x| x.flags.as_ref()), e.flags, &0);
            fmt::effect::SavedEffect {
                id: e.id,
                kind: e.kind,
                duration_type: e.duration_type,
                duration_ms: e.duration_ms,
                elapsed_ms: e.elapsed_ms,
                animation: e.animation,
                saved_priority,
                creator: e.creator,
                ability: e.ability,
                flags,
                engine: data(&e.engine),
                data: data(&e.data),
            }
        })
        .collect()
}

fn command(c: &SavedCommand) -> fmt::effect::SavedCommand {
    fmt::effect::SavedCommand {
        kind: c.kind,
        is_static: c.is_static,
        player_issued: c.player_issued,
        data: data(&c.data),
    }
}

fn commands(list: &[SavedCommand]) -> Vec<fmt::effect::SavedCommand> {
    list.iter().map(command).collect()
}

fn subactions(list: Option<&[SavedSubaction]>) -> Option<Vec<fmt::effect::SavedSubaction>> {
    list.map(|subs| {
        subs.iter()
            .map(|s| fmt::effect::SavedSubaction {
                kind: s.kind,
                flag: s.flag,
                interruptable: s.interruptable,
                elapsed_ms: s.elapsed_ms,
                last_ms: s.last_ms,
                length_ms: s.length_ms,
                delay_ms: s.delay_ms,
                data: data(&s.data),
            })
            .collect()
    })
}

fn item(i: &SavedItem, base: Option<&fmt::item::SavedItem>, alloc: &mut IdAlloc) -> fmt::item::SavedItem {
    let hb = base.is_some();
    fmt::item::SavedItem {
        id: overlay_id(hb, base.and_then(|b| b.id), i.id, alloc, true),
        template: overlay_str(hb, base.and_then(|b| b.template.as_ref()), &i.template),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), &i.tag),
        position: overlay_opt(hb, base.and_then(|b| b.position.as_ref()), i.position, &[0.0; 3]),
        cost: overlay_opt(hb, base.and_then(|b| b.cost.as_ref()), i.cost, &0),
        base_cost: overlay_opt(hb, base.and_then(|b| b.base_cost.as_ref()), i.base_cost, &0),
        stack: overlay_opt(hb, base.and_then(|b| b.stack.as_ref()), i.stack, &1),
        ability: overlay_opt(hb, base.and_then(|b| b.ability.as_ref()), i.ability, &0),
        properties: i.properties.clone(),
        powers: i.powers.clone(),
        property_effects: i.property_effects.clone(),
        property_vfx: i.property_vfx.clone(),
        subitems: i.subitems.clone(),
        crafting_recipe: overlay_opt(hb, base.and_then(|b| b.crafting_recipe.as_ref()), i.crafting_recipe, &0),
        droppable: overlay_opt(hb, base.and_then(|b| b.droppable.as_ref()), i.droppable, &false),
        damaged: overlay_opt(hb, base.and_then(|b| b.damaged.as_ref()), i.damaged, &false),
        irremovable: overlay_opt(hb, base.and_then(|b| b.irremovable.as_ref()), i.irremovable, &false),
        indestructible: overlay_opt(
            hb,
            base.and_then(|b| b.indestructible.as_ref()),
            i.indestructible,
            &false,
        ),
        stealable: overlay_opt(hb, base.and_then(|b| b.stealable.as_ref()), i.stealable, &false),
        infinite: overlay_opt(hb, base.and_then(|b| b.infinite.as_ref()), i.infinite, &false),
        plot: overlay_opt(hb, base.and_then(|b| b.plot.as_ref()), i.plot, &false),
        material: overlay_opt(hb, base.and_then(|b| b.material.as_ref()), i.material, &0),
        vars: vars(&i.vars),
        effects: effects(&i.effects, base.map_or(&[], |b| b.effects.as_slice())),
        current_vfx: i.current_vfx,
        current_vfx_power: i.current_vfx_power,
        heraldry: i.heraldry,
    }
}

fn items(list: &[SavedItem], base: &[fmt::item::SavedItem], alloc: &mut IdAlloc) -> Vec<fmt::item::SavedItem> {
    list.iter()
        .map(|i| {
            let b = (i.id != 0).then(|| base.iter().find(|x| x.id == Some(i.id))).flatten();
            item(i, b, alloc)
        })
        .collect()
}

fn opt_items(
    has_base: bool,
    base: Option<&Vec<fmt::item::SavedItem>>,
    list: &[SavedItem],
    alloc: &mut IdAlloc,
) -> Option<Vec<fmt::item::SavedItem>> {
    if has_base && base.is_none() && list.is_empty() {
        None
    } else {
        Some(items(list, base.map_or(&[], Vec::as_slice), alloc))
    }
}

fn stats(list: &[Stat], base: &[fmt::creature::Stat]) -> Vec<fmt::creature::Stat> {
    list.iter()
        .map(|s| {
            let b = base.iter().find(|x| x.property == s.property);
            let hb = b.is_some();
            fmt::creature::Stat {
                property: s.property,
                base: overlay_opt(hb, b.and_then(|x| x.base.as_ref()), s.base, &0.0),
                modifier: overlay_opt(hb, b.and_then(|x| x.modifier.as_ref()), s.modifier, &0.0),
                current: s.current,
                regen: s.regen,
                combat_regen: s.combat_regen,
            }
        })
        .collect()
}

fn tactic_entries(rows: &[SavedTacticEntry]) -> Vec<fmt::creature::SavedTacticEntry> {
    rows.iter()
        .map(|e| fmt::creature::SavedTacticEntry {
            target_object: e.target_object,
            condition_object: e.condition_object,
            enabled: e.enabled,
            target: e.target,
            condition: e.condition,
            command: e.command,
            command_param: e.command_param,
            item_tag: e.item_tag.clone(),
            item_resref: e.item_resref.clone(),
        })
        .collect()
}

fn tactics(t: &SavedTactics) -> fmt::creature::SavedTactics {
    fmt::creature::SavedTactics {
        enabled: t.enabled,
        dirty: t.dirty,
        preset_type: t.preset_type,
        preset_index: t.preset_index,
        entries: tactic_entries(&t.entries),
        preset_list: t.preset_list.clone(),
        custom: t.custom.iter().map(|rows| tactic_entries(rows)).collect(),
    }
}

fn portrait(
    p: Option<&SavedPortrait>,
    base: Option<&fmt::creature::SavedPortrait>,
) -> Option<fmt::creature::SavedPortrait> {
    match p {
        Some(p) => {
            let hb = base.is_some();
            Some(fmt::creature::SavedPortrait {
                pitch: overlay_opt(hb, base.and_then(|b| b.pitch.as_ref()), p.pitch, &0.0),
                yaw: overlay_opt(hb, base.and_then(|b| b.yaw.as_ref()), p.yaw, &0.0),
                tint: overlay_opt(hb, base.and_then(|b| b.tint.as_ref()), p.tint, &0.0),
                expression: overlay_opt(hb, base.and_then(|b| b.expression.as_ref()), p.expression, &0.0),
                distance: Some(p.distance),
                position_h: overlay_opt(hb, base.and_then(|b| b.position_h.as_ref()), p.position_h, &0.0),
                position_v: overlay_opt(hb, base.and_then(|b| b.position_v.as_ref()), p.position_v, &0.0),
            })
        }
        None => base.filter(|b| b.distance.is_none()).copied(),
    }
}

fn creature(
    c: &SavedCreature,
    base: Option<&fmt::creature::SavedCreature>,
    alloc: &mut IdAlloc,
    is_hero: bool,
) -> fmt::creature::SavedCreature {
    let hb = base.is_some();
    let ba = base.map(|b| &b.appearance);
    let app = &c.appearance;
    let appearance = fmt::creature::SavedAppearance {
        kind: app.kind,
        gender: app.gender,
        original: app.original,
        gore: overlay_opt(hb, ba.and_then(|x| x.gore.as_ref()), app.gore, &0.0),
        decapitated: overlay_opt(hb, ba.and_then(|x| x.decapitated.as_ref()), app.decapitated, &false),
        heraldry: if hb && ba.is_some_and(|x| x.heraldry.is_none()) && app.heraldry.is_empty() {
            None
        } else {
            Some(app.heraldry.clone())
        },
        morph_name: overlay_str(hb, ba.and_then(|x| x.morph_name.as_ref()), &app.morph_name),
    };
    fmt::creature::SavedCreature {
        plot_giver: overlay_opt(hb, base.and_then(|b| b.plot_giver.as_ref()), c.plot_giver, &false),
        id: overlay_id(hb, base.and_then(|b| b.id), c.id, alloc, !is_hero),
        template: overlay_str(hb, base.and_then(|b| b.template.as_ref()), &c.template),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), &c.tag),
        position: overlay_opt(hb, base.and_then(|b| b.position.as_ref()), c.position, &[0.0; 3]),
        orientation: overlay_opt(hb, base.and_then(|b| b.orientation.as_ref()), c.orientation, &IDENTITY),
        looping_animation: c.looping_animation,
        active: overlay_opt(hb, base.and_then(|b| b.active.as_ref()), c.active, &false),
        follower_state: overlay_opt(hb, base.and_then(|b| b.follower_state.as_ref()), c.follower_state, &0),
        event_script: overlay_str(hb, base.and_then(|b| b.event_script.as_ref()), &c.event_script),
        name_strref: overlay_no_strref(base.and_then(|b| b.name_strref), c.name_strref),
        name: c.name.as_ref().filter(|n| !n.is_empty()).cloned(),
        immortal: overlay_opt(hb, base.and_then(|b| b.immortal.as_ref()), c.immortal, &false),
        plot: overlay_opt(hb, base.and_then(|b| b.plot.as_ref()), c.plot, &false),
        group: overlay_opt(hb, base.and_then(|b| b.group.as_ref()), c.group, &0),
        team: overlay_opt(hb, base.and_then(|b| b.team.as_ref()), c.team, &NO_TEAM),
        race: overlay_opt(hb, base.and_then(|b| b.race.as_ref()), c.race, &0),
        rank: overlay_opt(hb, base.and_then(|b| b.rank.as_ref()), c.rank, &0),
        importance: overlay_opt(
            hb,
            base.and_then(|b| b.importance.as_ref()),
            c.importance,
            &LOADER_IMPORTANCE,
        ),
        no_perm_death: (!c.no_perm_death_absent).then_some(c.no_perm_death),
        time_since_death: (!c.time_since_death_absent).then_some(c.time_since_death),
        body_bag_id: overlay_no_object(base.and_then(|b| b.body_bag_id), c.body_bag_id),
        stealth: overlay_opt(hb, base.and_then(|b| b.stealth.as_ref()), c.stealth, &0),
        items_scaled: overlay_opt(hb, base.and_then(|b| b.items_scaled.as_ref()), c.items_scaled, &false),
        can_level_up: overlay_opt(hb, base.and_then(|b| b.can_level_up.as_ref()), c.can_level_up, &0),
        controllable: overlay_opt(hb, base.and_then(|b| b.controllable.as_ref()), c.controllable, &false),
        interactive: overlay_opt(hb, base.and_then(|b| b.interactive.as_ref()), c.interactive, &false),
        trackable: overlay_opt(hb, base.and_then(|b| b.trackable.as_ref()), c.trackable, &false),
        non_party: overlay_opt(hb, base.and_then(|b| b.non_party.as_ref()), c.non_party, &false),
        follower_substate: overlay_opt(
            hb,
            base.and_then(|b| b.follower_substate.as_ref()),
            c.follower_substate,
            &0,
        ),
        follower_locked: overlay_opt(
            hb,
            base.and_then(|b| b.follower_locked.as_ref()),
            c.follower_locked,
            &false,
        ),
        follower_follow: overlay_opt(
            hb,
            base.and_then(|b| b.follower_follow.as_ref()),
            c.follower_follow,
            &false,
        ),
        roam_radius: overlay_opt(hb, base.and_then(|b| b.roam_radius.as_ref()), c.roam_radius, &0.0),
        roam_center: overlay_opt(hb, base.and_then(|b| b.roam_center.as_ref()), c.roam_center, &[0.0; 3]),
        pool_name: overlay_str(hb, base.and_then(|b| b.pool_name.as_ref()), &c.pool_name),
        pool_available: c.pool_available,
        has_stats: c.has_stats,
        spells: c.spells.clone(),
        talents: c.talents.clone(),
        skills: c.skills.clone(),
        modal_abilities: c.modal_abilities.clone(),
        stats: stats(&c.stats, base.map_or(&[], |b| b.stats.as_slice())),
        heroic_stats: stats(&c.heroic_stats, base.map_or(&[], |b| b.heroic_stats.as_slice())),
        heroic_party_stats: stats(
            &c.heroic_party_stats,
            base.map_or(&[], |b| b.heroic_party_stats.as_slice()),
        ),
        quickslots: c
            .quickslots
            .iter()
            .map(|q| fmt::creature::Quickslot {
                ability: q.ability,
                item_tag: q.item_tag.clone(),
                template: q.template.clone(),
                number: q.number,
                bar: q.bar,
            })
            .collect(),
        has_quickbar: c.has_quickbar,
        current_quickbar: overlay_opt(
            hb,
            base.and_then(|b| b.current_quickbar.as_ref()),
            c.current_quickbar,
            &0,
        ),
        quickbar_locked: overlay_opt(
            hb,
            base.and_then(|b| b.quickbar_locked.as_ref()),
            c.quickbar_locked,
            &false,
        ),
        auto_level_up: overlay_opt(hb, base.and_then(|b| b.auto_level_up.as_ref()), c.auto_level_up, &0),
        module_names: overlay_str(hb, base.and_then(|b| b.module_names.as_ref()), &c.module_names),
        module_overrides: overlay_str(hb, base.and_then(|b| b.module_overrides.as_ref()), &c.module_overrides),
        appearance,
        equipment_set: overlay_opt(hb, base.and_then(|b| b.equipment_set.as_ref()), c.equipment_set, &0),
        equipment: opt_items(hb, base.and_then(|b| b.equipment.as_ref()), &c.equipment, alloc),
        backpack: opt_items(hb, base.and_then(|b| b.backpack.as_ref()), &c.backpack, alloc),
        plot_items: opt_items(hb, base.and_then(|b| b.plot_items.as_ref()), &c.plot_items, alloc),
        money: overlay_opt(hb, base.and_then(|b| b.money.as_ref()), c.money, &0),
        effects: effects(&c.effects, base.map_or(&[], |b| b.effects.as_slice())),
        vars: vars(&c.vars),
        morph: c.morph.clone(),
        sound_set: overlay_str(hb, base.and_then(|b| b.sound_set.as_ref()), &c.sound_set),
        class_ranks: if hb && base.is_some_and(|b| b.class_ranks.is_none()) && c.class_ranks.is_empty() {
            None
        } else {
            Some(c.class_ranks.clone())
        },
        commands: commands(&c.commands),
        current_command: c.current_command.as_ref().map(command),
        current_subactions: subactions(c.current_subactions.as_deref()),
        tactics: c.tactics.as_ref().map(tactics),
        portrait: portrait(c.portrait.as_ref(), base.and_then(|b| b.portrait.as_ref())),
    }
}

fn placeable(
    p: &SavedPlaceable,
    base: Option<&fmt::placeable::SavedPlaceable>,
    alloc: &mut IdAlloc,
) -> fmt::placeable::SavedPlaceable {
    let hb = base.is_some();
    fmt::placeable::SavedPlaceable {
        plot_giver: overlay_opt(hb, base.and_then(|b| b.plot_giver.as_ref()), p.plot_giver, &false),
        id: overlay_id(hb, base.and_then(|b| b.id), p.id, alloc, true),
        template: overlay_str(hb, base.and_then(|b| b.template.as_ref()), &p.template),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), &p.tag),
        position: overlay_opt(hb, base.and_then(|b| b.position.as_ref()), p.position, &[0.0; 3]),
        orientation: overlay_opt(hb, base.and_then(|b| b.orientation.as_ref()), p.orientation, &IDENTITY),
        state: overlay_opt(hb, base.and_then(|b| b.state.as_ref()), p.state, &0),
        useable: overlay_opt(hb, base.and_then(|b| b.useable.as_ref()), p.useable, &false),
        active: overlay_opt(hb, base.and_then(|b| b.active.as_ref()), p.active, &false),
        immortal: overlay_opt(hb, base.and_then(|b| b.immortal.as_ref()), p.immortal, &false),
        plot: overlay_opt(hb, base.and_then(|b| b.plot.as_ref()), p.plot, &false),
        health: overlay_opt(hb, base.and_then(|b| b.health.as_ref()), p.health as i32, &0),
        max_health: overlay_opt(hb, base.and_then(|b| b.max_health.as_ref()), p.max_health as i32, &0),
        event_script: overlay_str(hb, base.and_then(|b| b.event_script.as_ref()), &p.event_script),
        items: items(&p.items, base.map_or(&[], |b| b.items.as_slice()), alloc),
        max_items: p.max_items,
        treasure_group: overlay_opt(hb, base.and_then(|b| b.treasure_group.as_ref()), p.treasure_group, &0),
        rank: overlay_opt(hb, base.and_then(|b| b.rank.as_ref()), p.rank, &0),
        team: overlay_opt(hb, base.and_then(|b| b.team.as_ref()), p.team, &NO_TEAM),
        pick_lock: overlay_opt(hb, base.and_then(|b| b.pick_lock.as_ref()), p.pick_lock, &0),
        trap_detected: overlay_opt(hb, base.and_then(|b| b.trap_detected.as_ref()), p.trap_detected, &false),
        detect_check: p.detect_check,
        disarm_check: p.disarm_check,
        name_strref: overlay_no_strref(base.and_then(|b| b.name_strref), p.name_strref),
        body_bag: overlay_opt(hb, base.and_then(|b| b.body_bag.as_ref()), p.body_bag, &false),
        lootable_object: overlay_no_object(base.and_then(|b| b.lootable_object), p.lootable_object),
        lootable_appearance: p.lootable_appearance,
        interaction_radius: p.interaction_radius,
        effects: effects(&p.effects, base.map_or(&[], |b| b.effects.as_slice())),
        vars: vars(&p.vars),
        commands: commands(&p.commands),
        current_command: p.current_command.as_ref().map(command),
        current_subactions: subactions(p.current_subactions.as_deref()),
        source: base.map_or_default(|b| b.source),
    }
}

fn sounds(list: &[SavedSound]) -> Vec<fmt::area::SavedSound> {
    list.iter()
        .map(|s| fmt::area::SavedSound {
            id: s.id,
            tag: s.tag.clone(),
            event: s.event.clone(),
            position: s.position,
            orientation: s.orientation,
            active: s.active,
            volume: s.volume,
            pitch: s.pitch,
            fade_in_ms: s.fade_in_ms,
            fade_out_ms: s.fade_out_ms,
            max_distance_mult: s.max_distance_mult,
            cone_inside: s.cone_inside,
            cone_outside: s.cone_outside,
            cone_volume: s.cone_volume,
            priority: s.priority,
            occludable: s.occludable,
        })
        .collect()
}

fn music(m: Option<&SavedMusic>, base: Option<&fmt::trigger::SavedMusic>) -> Option<fmt::trigger::SavedMusic> {
    m.map(|m| {
        let hb = base.is_some();
        fmt::trigger::SavedMusic {
            enter_state: overlay_opt(hb, base.and_then(|b| b.enter_state.as_ref()), m.enter_state, &0),
            exit_state: overlay_opt(hb, base.and_then(|b| b.exit_state.as_ref()), m.exit_state, &0),
            enter_delay_s: overlay_opt(hb, base.and_then(|b| b.enter_delay_s.as_ref()), m.enter_delay_s, &0.0),
            exit_delay_s: overlay_opt(hb, base.and_then(|b| b.exit_delay_s.as_ref()), m.exit_delay_s, &0.0),
        }
    })
}

fn trigger(
    t: &SavedTrigger,
    base: Option<&fmt::trigger::SavedTrigger>,
    whole: bool,
    alloc: &mut IdAlloc,
) -> fmt::trigger::SavedTrigger {
    let hb = base.is_some();
    let trigger_type = match (base.and_then(|b| b.trigger_type), t.trigger_type) {
        (None, Some(0)) if hb => None,
        (Some(bt), Some(0)) if !(0..=5).contains(&bt) => Some(bt),
        (_, tt) => tt,
    };
    fmt::trigger::SavedTrigger {
        id: overlay_id(hb, base.and_then(|b| b.id), t.id, alloc, true),
        kind: t.kind.clone(),
        template: overlay_str(hb, base.and_then(|b| b.template.as_ref()), &t.template),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), &t.tag),
        position: overlay_opt(hb, base.and_then(|b| b.position.as_ref()), t.position, &[0.0; 3]),
        orientation: overlay_opt(hb, base.and_then(|b| b.orientation.as_ref()), t.orientation, &IDENTITY),
        active: overlay_opt(hb, base.and_then(|b| b.active.as_ref()), t.active, &false),
        event_script: overlay_str(hb, base.and_then(|b| b.event_script.as_ref()), &t.event_script),
        geometry: if whole {
            t.geometry.clone()
        } else {
            base.map_or_default(|b| b.geometry.clone())
        },
        vars: vars(&t.vars),
        commands: commands(&t.commands),
        current_command: t.current_command.as_ref().map(command),
        current_subactions: subactions(t.current_subactions.as_deref()),
        reverb: t.reverb.clone(),
        sounds: sounds(&t.sounds),
        music: music(t.music.as_ref(), base.and_then(|b| b.music.as_ref())),
        trigger_type,
    }
}

fn aoe(e: &SavedAoe, base: Option<&fmt::area::SavedAoe>, alloc: &mut IdAlloc) -> fmt::area::SavedAoe {
    let hb = base.is_some();
    let flags = match base {
        Some(b) if b.flags.is_none() && e.flags == b.flags_loaded().unwrap_or(0) => None,
        _ => Some(e.flags),
    };
    let id = if hb && base.is_some_and(|b| b.id.is_none()) && e.id == NO_OBJECT {
        None
    } else if e.id == 0 {
        Some(alloc.next())
    } else {
        Some(e.id)
    };
    fmt::area::SavedAoe {
        id,
        position: overlay_opt(hb, base.and_then(|b| b.position.as_ref()), e.position, &[0.0; 3]),
        orientation: overlay_opt(hb, base.and_then(|b| b.orientation.as_ref()), e.orientation, &IDENTITY),
        event_script: overlay_str(hb, base.and_then(|b| b.event_script.as_ref()), &e.event_script),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), &e.tag),
        row: overlay_opt(hb, base.and_then(|b| b.row.as_ref()), e.row, &0),
        shape: overlay_opt(hb, base.and_then(|b| b.shape.as_ref()), e.shape, &0),
        radius: overlay_opt(hb, base.and_then(|b| b.radius.as_ref()), e.radius, &0.0),
        width: overlay_opt(hb, base.and_then(|b| b.width.as_ref()), e.width, &0.0),
        length: overlay_opt(hb, base.and_then(|b| b.length.as_ref()), e.length, &0.0),
        creator: overlay_opt(hb, base.and_then(|b| b.creator.as_ref()), e.creator, &NO_OBJECT),
        duration_ms: overlay_opt(hb, base.and_then(|b| b.duration_ms.as_ref()), e.duration_ms, &0),
        duration_type: overlay_opt(hb, base.and_then(|b| b.duration_type.as_ref()), e.duration_type, &0),
        linked: overlay_opt(hb, base.and_then(|b| b.linked.as_ref()), e.linked, &false),
        ability: overlay_opt(hb, base.and_then(|b| b.ability.as_ref()), e.ability, &0),
        flags,
        stationary: overlay_opt(hb, base.and_then(|b| b.stationary.as_ref()), e.stationary, &false),
    }
}

fn waypoint(w: &SavedWaypoint, base: Option<&fmt::area::SavedWaypoint>) -> fmt::area::SavedWaypoint {
    let hb = base.is_some();
    let map_note = w.map_note.as_ref().map(|n| {
        let bn = base.and_then(|b| b.map_note.as_ref());
        fmt::area::SavedMapNote {
            enabled: n.enabled,
            kind: n.kind as u32,
            text: (n.text != NO_STRREF).then_some(n.text),
            text_string: bn.map_or_default(|x| x.text_string.clone()),
        }
    });
    fmt::area::SavedWaypoint {
        id: overlay_opt(hb, base.and_then(|b| b.id.as_ref()), w.id, &0),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), &w.tag),
        position: overlay_opt(hb, base.and_then(|b| b.position.as_ref()), w.position, &[0.0; 3]),
        orientation: overlay_opt(hb, base.and_then(|b| b.orientation.as_ref()), w.orientation, &IDENTITY),
        active: overlay_opt(hb, base.and_then(|b| b.active.as_ref()), w.active, &false),
        map_note,
    }
}

fn store(s: &SavedStore, base: Option<&fmt::area::SavedStore>, alloc: &mut IdAlloc) -> fmt::area::SavedStore {
    let hb = base.is_some();
    fmt::area::SavedStore {
        id: overlay_opt(hb, base.and_then(|b| b.id.as_ref()), s.id, &0),
        template: overlay_str(hb, base.and_then(|b| b.template.as_ref()), &s.template),
        tag: overlay_str(hb, base.and_then(|b| b.tag.as_ref()), &s.tag),
        position: overlay_opt(hb, base.and_then(|b| b.position.as_ref()), s.position, &[0.0; 3]),
        event_script: overlay_str(hb, base.and_then(|b| b.event_script.as_ref()), &s.event_script),
        markup: s.markup,
        markdown: s.markdown,
        gold: s.gold,
        max_buy_price: s.max_buy_price,
        will_not_buy: s.will_not_buy.clone(),
        will_only_buy: s.will_only_buy.clone(),
        items: items(&s.items, base.map_or(&[], |b| b.items.as_slice()), alloc),
        max_items: s.max_items,
    }
}

fn area(s: &SavedArea, base: Option<&fmt::area::SavedArea>, alloc: &mut IdAlloc) -> fmt::area::SavedArea {
    let base_placeables = base.map_or(&[][..], |b| b.placeables.as_slice());
    let base_creatures = base.map_or(&[][..], |b| b.creatures.as_slice());
    let base_triggers = base.map_or(&[][..], |b| b.triggers.as_slice());
    let base_waypoints = base.map_or(&[][..], |b| b.waypoints.as_slice());
    let base_stores = base.map_or(&[][..], |b| b.stores.as_slice());
    let base_aoes = base.map_or(&[][..], |b| b.aoe_objects.as_slice());

    let sound_objects = if !s.whole && s.sound_objects.is_empty() {
        base.map_or_default(|b| b.sound_objects.clone())
    } else {
        sounds(&s.sound_objects)
    };
    let aoe_objects = if !s.whole && s.aoe_objects.is_empty() {
        base.map_or_default(|b| b.aoe_objects.clone())
    } else {
        s.aoe_objects
            .iter()
            .map(|e| {
                let b = (e.id != 0 && e.id != NO_OBJECT)
                    .then(|| base_aoes.iter().find(|x| x.id == Some(e.id)))
                    .flatten();
                aoe(e, b, alloc)
            })
            .collect()
    };

    fmt::area::SavedArea {
        tag: s.tag.clone(),
        id: s.id,
        placeables: s
            .placeables
            .iter()
            .map(|p| {
                let b = (p.id != 0)
                    .then(|| base_placeables.iter().find(|x| x.id == Some(p.id)))
                    .flatten();
                placeable(p, b, alloc)
            })
            .collect(),
        creatures: s
            .creatures
            .iter()
            .map(|c| {
                let b = (c.id != 0)
                    .then(|| base_creatures.iter().find(|x| x.id == Some(c.id)))
                    .flatten();
                creature(c, b, alloc, false)
            })
            .collect(),
        triggers: s
            .triggers
            .iter()
            .enumerate()
            .map(|(idx, t)| {
                let b = (t.id != 0)
                    .then(|| base_triggers.iter().find(|x| x.id == Some(t.id)))
                    .flatten()
                    .or_else(|| base_triggers.get(idx).filter(|x| x.tag.as_deref() == Some(&t.tag)));
                trigger(t, b, s.whole, alloc)
            })
            .collect(),
        waypoints: s
            .waypoints
            .iter()
            .map(|w| {
                let b = (w.id != 0)
                    .then(|| base_waypoints.iter().find(|x| x.id == Some(w.id)))
                    .flatten();
                waypoint(w, b)
            })
            .collect(),
        rooms_viewed: s.rooms_viewed.clone(),
        effects: effects(&s.effects, base.map_or(&[], |b| b.effects.as_slice())),
        vars: vars(&s.vars),
        aoe_objects,
        sound_objects,
        stores: s
            .stores
            .iter()
            .enumerate()
            .map(|(idx, st)| {
                let b = (st.id != 0)
                    .then(|| base_stores.iter().find(|x| x.id == Some(st.id)))
                    .flatten()
                    .or_else(|| {
                        base_stores.get(idx).filter(|x| {
                            x.tag.as_deref() == Some(&st.tag) && x.template.as_deref() == Some(&st.template)
                        })
                    });
                store(st, b, alloc)
            })
            .collect(),
        explored: s.explored.clone(),
        min_creature_importance: s.min_creature_importance,
    }
}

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

fn campaign(c: &SavedCampaign, base: &fmt::campaign::SavedCampaign) -> fmt::campaign::SavedCampaign {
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

fn party(p: &SavedParty, base: Option<&fmt::party::SavedParty>, alloc: &mut IdAlloc) -> fmt::party::SavedParty {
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

fn event(e: &SavedEvent) -> fmt::events::SavedEvent {
    fmt::events::SavedEvent {
        kind: e.kind.clone(),
        day: e.day,
        time: e.time,
        caller: e.caller,
        target: e.target,
        id: e.id,
        script: e
            .script
            .as_ref()
            .map(|s: &SavedScriptEvent| fmt::events::SavedScriptEvent {
                kind: s.kind,
                creator: s.creator,
                target: s.target,
                script: s.script.clone(),
                data: data(&s.data),
            }),
    }
}

fn visit_id(seen: &mut HashSet<u32>, dups: &mut Vec<u32>, id: Option<u32>) {
    if let Some(id) = id
        && id != 0
        && id != NO_OBJECT
        && !seen.insert(id)
        && !dups.contains(&id)
    {
        dups.push(id);
    }
}

fn visit_item_ids(seen: &mut HashSet<u32>, dups: &mut Vec<u32>, items: &[fmt::item::SavedItem]) {
    for i in items {
        visit_id(seen, dups, i.id);
    }
}

fn visit_creature_ids(seen: &mut HashSet<u32>, dups: &mut Vec<u32>, c: &fmt::creature::SavedCreature) {
    visit_id(seen, dups, c.id);
    if let Some(eq) = &c.equipment {
        visit_item_ids(seen, dups, eq);
    }
    if let Some(bp) = &c.backpack {
        visit_item_ids(seen, dups, bp);
    }
    if let Some(pi) = &c.plot_items {
        visit_item_ids(seen, dups, pi);
    }
}

fn collect_duplicate_ids(save: &fmt::Save) -> Vec<u32> {
    let mut seen = HashSet::new();
    let mut dups = Vec::new();
    if let Some(h) = &save.hero {
        visit_creature_ids(&mut seen, &mut dups, h);
    }
    if let Some(p) = &save.party {
        for c in &p.pool {
            visit_creature_ids(&mut seen, &mut dups, c);
        }
        if let Some(bp) = &p.backpack {
            visit_item_ids(&mut seen, &mut dups, bp);
        }
        if let Some(pi) = &p.plot_items {
            visit_item_ids(&mut seen, &mut dups, pi);
        }
    }
    for a in &save.areas {
        for c in &a.creatures {
            visit_creature_ids(&mut seen, &mut dups, c);
        }
        for p in &a.placeables {
            visit_id(&mut seen, &mut dups, p.id);
            visit_item_ids(&mut seen, &mut dups, &p.items);
        }
        for s in &a.stores {
            visit_item_ids(&mut seen, &mut dups, &s.items);
        }
    }
    dups
}

/// A save written: its bytes and what the writing could not do.
#[derive(Clone, Debug, Default)]
pub struct Written {
    pub bytes: Vec<u8>,
    /// Notes from writing, empty on a clean pure-Rust write.
    pub report: String,
    /// The object ids the written save holds more than once.
    pub duplicate_ids: Vec<u32>,
    /// Objects made that the file had not, objects left out that the model no longer has, objects given a fresh id
    /// because their own was taken, and members that could not be written.
    pub created: u32,
    pub removed: u32,
    pub renumbered: u32,
    pub unwritten: u32,
}

impl Save {
    /// The save as the original's file: `original` (the `.das` this save was read from, or the one it is to be laid
    /// over) with this model's state written into it. The areas laid over are those the model holds whole and, for the
    /// kept areas it reads from a file, those the file gives.
    pub fn write_original(&self, original: &[u8]) -> Result<Written> {
        let _phase = crate::profile::phase("savegame::write");
        let base = fmt::Save::parse(original).map_err(|e| Error(e.to_string()))?;
        let mut alloc = IdAlloc::new(self, &base);

        let hero = creature(&self.hero, base.hero.as_ref(), &mut alloc, true);
        let party = self
            .has_party
            .then(|| party(&self.party, base.party.as_ref(), &mut alloc));

        // Preserve base areas in order, overlaying any area held by the model, then append new areas.
        let mut areas = Vec::with_capacity(base.areas.len().max(self.areas.len()));
        for ba in &base.areas {
            if let Some(sa) = self
                .areas
                .iter()
                .find(|a| a.tag.eq_ignore_ascii_case(&ba.tag))
                .filter(|a| a.used())
            {
                areas.push(area(sa, Some(ba), &mut alloc));
            } else {
                areas.push(ba.clone());
            }
        }
        for sa in &self.areas {
            if sa.used() && !areas.iter().any(|a| a.tag.eq_ignore_ascii_case(&sa.tag)) {
                areas.push(area(sa, None, &mut alloc));
            }
        }

        let build = if self.build != 0 {
            self.build
        } else if base.version.build != -1 {
            base.version.build
        } else {
            fmt::write::DEFAULT_BUILD_NUMBER
        };
        let save_version = if self.save_version != 0 {
            self.save_version
        } else if base.version.save_version != -1 {
            base.version.save_version
        } else {
            fmt::write::DEFAULT_SAVE_VERSION
        };

        let (map_zoom, map_legend) = if base.map_zoom.is_none() && self.map_zoom == 1.0 && !self.map_legend {
            (None, None)
        } else {
            let legend = if base.map_zoom.is_some() && base.map_legend.is_none() && !self.map_legend {
                None
            } else {
                Some(self.map_legend)
            };
            (Some(self.map_zoom), legend)
        };

        let next_effect_id = if base.next_effect_id.is_none()
            && (self.next_effect_id == LOADER_NEXT_EFFECT_ID || self.next_effect_id == 0)
        {
            None
        } else {
            Some(self.next_effect_id)
        };

        let add_ins = if base.add_ins.is_empty() {
            self.add_ins
                .iter()
                .map(|a: &SavedAddIn| fmt::meta::SavedAddIn {
                    uid: a.uid.clone(),
                    names: a.names.clone(),
                })
                .collect()
        } else {
            base.add_ins.clone()
        };

        let mut id_pools = if base.id_pools.is_empty() {
            self.id_pools.clone()
        } else {
            base.id_pools.clone()
        };
        if alloc.allocated > 0 || self.last_object_id != base.last_object_id() {
            let target = alloc.last_id;
            if target > 0 {
                if let Some(entry) = id_pools
                    .iter_mut()
                    .rev()
                    .find(|(g, last)| *g == OBJECT_GROUP && OBJECT_IDS.contains(last))
                {
                    entry.1 = target;
                } else if let Some(entry) = id_pools.iter_mut().rev().find(|(g, _)| *g == OBJECT_GROUP) {
                    entry.1 = target;
                } else {
                    id_pools.push((OBJECT_GROUP, target));
                }
            }
        }

        let out = fmt::Save {
            campaign: campaign(&self.campaign, &base.campaign),
            hero: Some(hero),
            party,
            areas,
            seconds_played: self.seconds_played,
            version: fmt::meta::Version {
                build,
                save_version,
                cheat_used: self.cheat_used,
            },
            map_zoom,
            map_legend,
            add_ins,
            world_timer: self.world_timer,
            next_effect_id,
            id_pools,
            events: self.events.iter().map(event).collect(),
            story: base.story.clone(),
        };

        if out == base {
            return Ok(Written {
                bytes: original.to_vec(),
                ..Written::default()
            });
        }

        let duplicate_ids = collect_duplicate_ids(&out);
        let bytes = fmt::write::write_save(&out);
        Ok(Written {
            bytes,
            report: String::new(),
            duplicate_ids,
            created: alloc.allocated,
            removed: 0,
            renumbered: 0,
            unwritten: 0,
        })
    }
}

/// A save with nothing in it (`paragon_formats::save::write::blank`): the `original` of [`Save::write_original`] for a
/// game that was not loaded from a save, with every scalar the engine writes for the caller to set.
pub fn blank() -> Result<Vec<u8>> {
    Ok(fmt::write::blank())
}

impl Meta {
    /// The metadata of a save written: `original`'s (the base slot's `.das.met`) with this one's fields set, or with no
    /// original blank metadata with them set.
    pub fn write(&self, original: Option<&[u8]>) -> Result<Vec<u8>> {
        let base = match original {
            Some(bytes) if !bytes.is_empty() => {
                Some((bytes, fmt::meta::Meta::parse(bytes).map_err(|e| Error(e.to_string()))?))
            }
            _ => None,
        };
        let (story, default_modules, default_overrides) = match &base {
            Some((_, b)) => (b.story.clone(), b.modules.clone(), b.module_overrides.clone()),
            None => (String::new(), "single player;".to_owned(), "SP;".to_owned()),
        };
        let (modules, module_overrides) = if self.modules.is_empty() {
            (default_modules, default_overrides)
        } else {
            (self.modules.clone(), self.module_overrides.clone())
        };
        let out = fmt::meta::Meta {
            area: self.area.clone(),
            character: self.character.clone(),
            name: self.name.clone(),
            seconds_played: self.seconds_played,
            level: self.level,
            class: self.class,
            gender: self.gender,
            race: self.race,
            background: self.background,
            story,
            modules,
            module_overrides,
        };
        if let Some((orig, b)) = base
            && out == b
        {
            return Ok(orig.to_vec());
        }
        Ok(fmt::write::write_metadata(&out))
    }
}
