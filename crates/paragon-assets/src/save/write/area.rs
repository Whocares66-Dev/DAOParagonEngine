use super::creature::{creature, items};
use super::overlay::{overlay_id, overlay_no_object, overlay_no_strref, overlay_opt, overlay_str};
use super::state::{command, commands, effects, subactions, vars};
use super::{IDENTITY, IdAlloc, NO_OBJECT, NO_TEAM, fmt};
use crate::save::{
    NO_STRREF, SavedAoe, SavedArea, SavedMusic, SavedPlaceable, SavedSound, SavedStore, SavedTrigger, SavedWaypoint,
};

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
        name_text: p.name_text.as_ref().filter(|t| !t.is_empty()).cloned(),
        body_bag: overlay_opt(hb, base.and_then(|b| b.body_bag.as_ref()), p.body_bag, &false),
        lootable_object: overlay_no_object(hb, base.and_then(|b| b.lootable_object), p.lootable_object),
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
        detect_check: t.detect_check,
        disarm_check: t.disarm_check,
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
    let creator = if e.creator == 0 { NO_OBJECT } else { e.creator };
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
        creator: overlay_opt(hb, base.and_then(|b| b.creator.as_ref()), creator, &NO_OBJECT),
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

pub(super) fn area(s: &SavedArea, base: Option<&fmt::area::SavedArea>, alloc: &mut IdAlloc) -> fmt::area::SavedArea {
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
