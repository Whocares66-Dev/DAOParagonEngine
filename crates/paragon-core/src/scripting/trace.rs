//! Shared trace of queued and immediate script dispatch and command steps.

use bevy_ecs::prelude::Resource;

/// What the scripts did lately, numbered from 1: events delivered and commands begun and ended,
/// the last thousand kept (for the remote control's `paragon/trace`).
#[derive(Resource, Default)]
pub struct ScriptTrace {
    lines: std::collections::VecDeque<(u64, String)>,
    next: u64,
    enabled: bool,
}

impl ScriptTrace {
    pub fn new(enabled: bool) -> Self {
        Self {
            lines: std::collections::VecDeque::new(),
            next: 0,
            enabled,
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn push(&mut self, line: String) {
        if !self.enabled {
            return;
        }
        self.next += 1;
        self.lines.push_back((self.next, line));
        if self.lines.len() > 1000 {
            self.lines.pop_front();
        }
    }

    /// Formats and records a trace line only when tracing is enabled, avoiding allocations otherwise.
    pub fn push_with(&mut self, line: impl FnOnce() -> String) {
        if self.enabled {
            self.push(line());
        }
    }

    /// The lines after the `after`th.
    pub fn since(&self, after: u64) -> impl Iterator<Item = (u64, &str)> {
        self.lines
            .iter()
            .filter(move |(n, _)| *n > after)
            .map(|(n, l)| (*n, l.as_str()))
    }

    pub fn last(&self) -> u64 {
        self.next
    }
}

/// Snapshot the recipient before the script runs. Its handler can change the team,
/// replace the event script or destroy the creature.
pub(crate) fn death_call(
    world: &crate::world::World,
    object: u32,
    event: &super::events::EventData,
    script: Option<&str>,
) -> Option<String> {
    if event.kind != super::event_types::death::KIND
        || !world
            .ecs()
            .get_resource::<ScriptTrace>()
            .is_some_and(ScriptTrace::is_enabled)
    {
        return None;
    }
    let name = script
        .or_else(|| world.script_state(object).map(|state| state.script.as_str()))
        .filter(|s| !s.is_empty())
        .unwrap_or("<none>");
    let area = world.area_of(object);
    let team = world.object_standing(object).map_or(-1, |s| s.allegiance.team);
    Some(format!(
        "{:.2} s: event 4 to {object}: {name} creator={} area={area} team={team}",
        world.clock().now,
        event.creator
    ))
}

pub(crate) fn outcome(world: &mut crate::world::World, call: Option<String>, result: impl std::fmt::Display) {
    if let Some(mut line) = call
        && let Some(mut trace) = world.ecs_mut().get_resource_mut::<ScriptTrace>()
    {
        use std::fmt::Write;
        let _ = write!(line, " {result}");
        trace.push(line);
    }
}
