//! Item, variable, effect, command, and event records shared by saved objects.

use super::{model, read};

fn data(d: read::effect::DataArrays) -> model::DataArrays {
    model::DataArrays {
        ints: d.ints,
        floats: d.floats,
        bools: d.bools,
        objects: d.objects,
        strings: d.strings,
        vectors: d.vectors,
        quaternions: d.quaternions,
    }
}

pub(super) fn vars(v: Vec<read::variables::Var>) -> Vec<model::Var> {
    use read::variables::VarValue as R;
    v.into_iter()
        .map(|v| model::Var {
            name: v.name,
            value: match v.value {
                R::Int(i) => model::VarValue::Int(i),
                R::Float(f) => model::VarValue::Float(f),
                R::Text(t) => model::VarValue::Text(t),
                R::Object(o) => model::VarValue::Object(o),
                R::Resource(r) => model::VarValue::Resource(r),
            },
        })
        .collect()
}

pub(super) fn effects(e: Vec<read::effect::SavedEffect>) -> Vec<model::SavedEffect> {
    e.into_iter()
        .map(|e| model::SavedEffect {
            priority: e.priority(),
            id: e.id,
            kind: e.kind,
            duration_type: e.duration_type,
            duration_ms: e.duration_ms,
            elapsed_ms: e.elapsed_ms,
            animation: e.animation,
            creator: e.creator,
            ability: e.ability,
            aoe_object_id: e.aoe_object_id,
            flags: e.flags.unwrap_or(0),
            engine: data(e.engine),
            data: data(e.data),
        })
        .collect()
}

pub(super) fn command(c: read::effect::SavedCommand) -> model::SavedCommand {
    model::SavedCommand {
        kind: c.kind,
        is_static: c.is_static,
        player_issued: c.player_issued,
        data: data(c.data),
    }
}

pub(super) fn commands(c: Vec<read::effect::SavedCommand>) -> Vec<model::SavedCommand> {
    c.into_iter().map(command).collect()
}

pub(super) fn subactions(s: Option<Vec<read::effect::SavedSubaction>>) -> Option<Vec<model::SavedSubaction>> {
    s.map(|list| {
        list.into_iter()
            .map(|s| model::SavedSubaction {
                kind: s.kind,
                flag: s.flag,
                interruptable: s.interruptable,
                elapsed_ms: s.elapsed_ms,
                last_ms: s.last_ms,
                length_ms: s.length_ms,
                delay_ms: s.delay_ms,
                data: data(s.data),
            })
            .collect()
    })
}

pub(super) fn items(i: Vec<read::item::SavedItem>) -> Vec<model::SavedItem> {
    i.into_iter()
        .map(|i| model::SavedItem {
            id: i.id.unwrap_or(0),
            template: i.template.unwrap_or_default(),
            tag: i.tag.unwrap_or_default(),
            position: i.position.unwrap_or_default(),
            cost: i.cost.unwrap_or(0),
            base_cost: i.base_cost.unwrap_or(0),
            // The file's, as the exe sets it (0x00758340); one where the struct has none, as DAOLib's reader gave.
            stack: i.stack.unwrap_or(1),
            ability: i.ability.unwrap_or(0),
            properties: i.properties,
            powers: i.powers,
            property_effects: i.property_effects,
            subitems: i.subitems,
            crafting_recipe: i.crafting_recipe.unwrap_or(0),
            droppable: i.droppable.unwrap_or(false),
            damaged: i.damaged.unwrap_or(false),
            irremovable: i.irremovable.unwrap_or(false),
            indestructible: i.indestructible.unwrap_or(false),
            stealable: i.stealable.unwrap_or(false),
            infinite: i.infinite.unwrap_or(false),
            plot: i.plot.unwrap_or(false),
            material: i.material.unwrap_or(0),
            vars: vars(i.vars),
            effects: effects(i.effects),
            property_vfx: i.property_vfx,
            current_vfx: i.current_vfx,
            current_vfx_power: i.current_vfx_power,
            heraldry: i.heraldry,
        })
        .collect()
}

pub(super) fn event(e: read::events::SavedEvent) -> model::SavedEvent {
    model::SavedEvent {
        kind: e.kind,
        day: e.day,
        time: e.time,
        caller: e.caller,
        target: e.target,
        id: e.id,
        script: e.script.map(|s| model::SavedScriptEvent {
            kind: s.kind,
            creator: s.creator,
            target: s.target,
            script: s.script,
            data: data(s.data),
        }),
    }
}
