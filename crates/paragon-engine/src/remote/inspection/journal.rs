//! Stored quest state. Reading a journal must never run a defined flag's script.

use super::area::{name, tables};
use crate::remote::{Talks, bad};
use crate::scripting::install_data::as_data;
use bevy::prelude::*;
use bevy::remote::BrpResult;
use paragon_core::game::party::PartyData;
use paragon_core::world::{
    World as Rules,
    game::NoTables,
    plots::{journal::JournalEntry, plot::FIRST_DEFINED},
    properties::{PropertyValue, can_level_up},
};
use serde_json::{Value, json};

pub(in crate::remote) fn journal(In(_): In<Option<Value>>, world: &World) -> BrpResult {
    let w = Rules::from_ecs(world);
    let talks = world.get_resource::<Talks>().cloned().unwrap_or_default();
    let plots = w.plots();
    let j = &plots.journal;
    let flags = |resref: &str| {
        let Some(plot) = plots.manager.find(resref) else {
            return Vec::new();
        };
        let stored = plot.flags();
        (0..FIRST_DEFINED)
            .filter(|&id| stored.get(id))
            .map(|id| {
                let flag = plot.plot().and_then(|p| p.flag(id));
                json!({ "id": id, "name": flag.map(|f| &f.name) })
            })
            .collect()
    };
    let entry = |e: &JournalEntry| {
        let quest = talks.quest(e);
        json!({
            "plot": quest.resref, "parent": quest.parent, "group": quest.group,
            "title": quest.name, "description": quest.description, "completed": quest.completed,
            "area": quest.area, "flags": flags(&quest.resref), "updated": quest.updated,
        })
    };
    let groups: Vec<_> = j
        .groups
        .iter()
        .map(|g| json!({ "plot": g.resref, "title": talks.string(g.name), "priority": g.priority }))
        .collect();
    let tables = tables(world);
    let data = as_data(tables.as_ref()).unwrap_or(&NoTables);
    let party = world.get_resource::<PartyData>().ok_or_else(|| bad("no party"))?;
    let member = |&id: &u32| {
        let o = w.get(id)?;
        let total = |p| w.property(id, p, PropertyValue::Total);
        Some(json!({
            "id": id, "tag": o.tag, "name": name(w, o), "class": total(27), "level": total(15),
            "can_level_up": can_level_up(w, data, id),
            "points": { "attribute": total(34), "skill": total(35), "talent": total(36), "specialization": total(38) }
        }))
    };
    Ok(json!({
        "groups": groups, "selected": j.active_quest,
        "active": j.in_progress.iter().map(entry).collect::<Vec<_>>(),
        "completed": j.completed.iter().map(entry).collect::<Vec<_>>(),
        "party": party.membership.active().iter().filter_map(member).collect::<Vec<_>>(),
    }))
}
