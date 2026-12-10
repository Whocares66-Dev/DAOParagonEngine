use super::fmt;
use super::overlay::overlay_opt;
use crate::save::{DataArrays, SavedCommand, SavedEffect, SavedEvent, SavedScriptEvent, SavedSubaction, Var, VarValue};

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

pub(super) fn vars(list: &[Var]) -> Vec<fmt::variables::Var> {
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

pub(super) fn effects(list: &[SavedEffect], base: &[fmt::effect::SavedEffect]) -> Vec<fmt::effect::SavedEffect> {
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
                aoe_object_id: e.aoe_object_id,
                flags,
                engine: data(&e.engine),
                data: data(&e.data),
            }
        })
        .collect()
}

pub(super) fn command(c: &SavedCommand) -> fmt::effect::SavedCommand {
    fmt::effect::SavedCommand {
        kind: c.kind,
        is_static: c.is_static,
        player_issued: c.player_issued,
        data: data(&c.data),
    }
}

pub(super) fn commands(list: &[SavedCommand]) -> Vec<fmt::effect::SavedCommand> {
    list.iter().map(command).collect()
}

pub(super) fn subactions(list: Option<&[SavedSubaction]>) -> Option<Vec<fmt::effect::SavedSubaction>> {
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

pub(super) fn event(e: &SavedEvent) -> fmt::events::SavedEvent {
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
