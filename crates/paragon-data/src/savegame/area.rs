//! Saved areas and the objects they contain.

use super::creature::creature;
use super::records::{command, commands, effects, items, subactions, vars};
use super::{IDENTITY, NO_STRREF, NO_TEAM, model, read};
use paragon_assets::MapNote;
use std::sync::Arc;

fn placeable(
    p: read::placeable::SavedPlaceable,
    file: &Arc<[u8]>,
    schema: &paragon_formats::gff4::File<'static>,
) -> model::SavedPlaceable {
    model::SavedPlaceable {
        plot_giver: p.plot_giver.unwrap_or(false),
        id: p.id.unwrap_or(0),
        template: p.template.unwrap_or_default(),
        tag: p.tag.unwrap_or_default(),
        position: p.position.unwrap_or_default(),
        orientation: p.orientation.unwrap_or(IDENTITY),
        state: p.state.unwrap_or(0),
        useable: p.useable.unwrap_or(false),
        active: p.active.unwrap_or(false),
        immortal: p.immortal.unwrap_or(false),
        plot: p.plot.unwrap_or(false),
        health: p.health.unwrap_or(0) as f32,
        max_health: p.max_health.unwrap_or(0) as f32,
        event_script: p.event_script.unwrap_or_default(),
        items: items(p.items),
        max_items: p.max_items,
        treasure_group: p.treasure_group.unwrap_or(0),
        rank: p.rank.unwrap_or(0),
        team: p.team.unwrap_or(NO_TEAM),
        pick_lock: p.pick_lock.unwrap_or(0),
        trap_detected: p.trap_detected.unwrap_or(false),
        detect_check: p.detect_check,
        disarm_check: p.disarm_check,
        name_strref: p.name_strref.filter(|s| *s != NO_STRREF),
        name_text: p.name_text.filter(|t| !t.is_empty()),
        body_bag: p.body_bag.unwrap_or(false),
        lootable_object: p.lootable_object.filter(|&v| v != 0 && v != read::NO_OBJECT),
        lootable_appearance: p.lootable_appearance,
        interaction_radius: p.interaction_radius,
        effects: effects(p.effects),
        vars: vars(p.vars),
        commands: commands(p.commands),
        current_command: p.current_command.map(command),
        current_subactions: subactions(p.current_subactions),
        fields: Some(model::SavedStruct {
            file: file.clone(),
            schema: schema.clone(),
            template: p.source.template,
            offset: p.source.offset,
        }),
    }
}

fn sounds(s: Vec<read::area::SavedSound>) -> Vec<model::SavedSound> {
    s.into_iter()
        .map(|s| model::SavedSound {
            id: s.id,
            tag: s.tag,
            event: s.event,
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

/// The class `CCTrigger::Create` (0x0067A690) makes for a trigger's type: 0 a plain trigger to 5 a music region as they
/// are, any other (and an absent one, 0x00687B9D) a plain trigger, as DAOLib's reader gave it (core's `KindOf`).
fn trigger_class(t: Option<i32>) -> i32 {
    /// The last class `CCTrigger::Create` has a case for: a music region.
    const MUSIC_REGION: i32 = 5;
    t.filter(|t| (0..=MUSIC_REGION).contains(t)).unwrap_or(0)
}

fn trigger(t: read::trigger::SavedTrigger) -> model::SavedTrigger {
    model::SavedTrigger {
        id: t.id.unwrap_or(0),
        kind: t.kind,
        template: t.template.unwrap_or_default(),
        tag: t.tag.unwrap_or_default(),
        position: t.position.unwrap_or_default(),
        orientation: t.orientation.unwrap_or(IDENTITY),
        active: t.active.unwrap_or(false),
        event_script: t.event_script.unwrap_or_default(),
        geometry: t.geometry,
        vars: vars(t.vars),
        commands: commands(t.commands),
        current_command: t.current_command.map(command),
        current_subactions: subactions(t.current_subactions),
        reverb: t.reverb,
        sounds: sounds(t.sounds),
        music: t.music.map(|m| model::SavedMusic {
            enter_state: m.enter_state.unwrap_or(0),
            exit_state: m.exit_state.unwrap_or(0),
            enter_delay_s: m.enter_delay_s.unwrap_or(0.0),
            exit_delay_s: m.exit_delay_s.unwrap_or(0.0),
        }),
        trigger_type: Some(trigger_class(t.trigger_type)),
        detect_check: t.detect_check,
        disarm_check: t.disarm_check,
    }
}

fn aoe(e: read::area::SavedAoe) -> model::SavedAoe {
    let flags = e.flags_loaded().unwrap_or(0);
    model::SavedAoe {
        id: e.id.unwrap_or(read::NO_OBJECT),
        position: e.position.unwrap_or_default(),
        orientation: e.orientation.unwrap_or(IDENTITY),
        event_script: e.event_script.unwrap_or_default(),
        tag: e.tag.unwrap_or_default(),
        row: e.row.unwrap_or(0),
        shape: e.shape.unwrap_or(0),
        radius: e.radius.unwrap_or(0.0),
        width: e.width.unwrap_or(0.0),
        length: e.length.unwrap_or(0.0),
        creator: e.creator.filter(|&v| v != 0).unwrap_or(read::NO_OBJECT),
        duration_ms: e.duration_ms.unwrap_or(0),
        duration_type: e.duration_type.unwrap_or(0),
        linked: e.linked.unwrap_or(false),
        ability: e.ability.unwrap_or(0),
        flags,
        stationary: e.stationary.unwrap_or(false),
    }
}

fn waypoint(w: read::area::SavedWaypoint) -> model::SavedWaypoint {
    model::SavedWaypoint {
        id: w.id.unwrap_or(0),
        tag: w.tag.unwrap_or_default(),
        position: w.position.unwrap_or_default(),
        orientation: w.orientation.unwrap_or(IDENTITY),
        active: w.active.unwrap_or(false),
        map_note: w.map_note.map(|m| MapNote {
            enabled: m.enabled,
            kind: m.kind as i32,
            text: m.text.unwrap_or(NO_STRREF),
        }),
    }
}

fn store(s: read::area::SavedStore) -> model::SavedStore {
    model::SavedStore {
        id: s.id.unwrap_or(0),
        template: s.template.unwrap_or_default(),
        tag: s.tag.unwrap_or_default(),
        position: s.position.unwrap_or_default(),
        event_script: s.event_script.unwrap_or_default(),
        markup: s.markup,
        markdown: s.markdown,
        gold: s.gold,
        max_buy_price: s.max_buy_price,
        will_not_buy: s.will_not_buy,
        will_only_buy: s.will_only_buy,
        items: items(s.items),
        max_items: s.max_items,
    }
}

pub(super) fn area(
    a: read::area::SavedArea,
    file: &Arc<[u8]>,
    schema: &paragon_formats::gff4::File<'static>,
) -> model::SavedArea {
    model::SavedArea {
        tag: a.tag,
        id: a.id,
        placeables: a.placeables.into_iter().map(|p| placeable(p, file, schema)).collect(),
        creatures: a.creatures.into_iter().map(creature).collect(),
        triggers: a.triggers.into_iter().map(trigger).collect(),
        waypoints: a.waypoints.into_iter().map(waypoint).collect(),
        rooms_viewed: a.rooms_viewed,
        effects: effects(a.effects),
        vars: vars(a.vars),
        aoes: a.aoe_objects.len(),
        aoe_objects: a.aoe_objects.into_iter().map(aoe).collect(),
        sounds: a.sound_objects.len(),
        sound_objects: sounds(a.sound_objects),
        stores: a.stores.into_iter().map(store).collect(),
        explored: a.explored,
        min_creature_importance: a.min_creature_importance,
        // An original's area struct holds every list, which the area's load takes whole (`CCArea::ReadFromSave`
        // 0x006882C0).
        whole: true,
    }
}
