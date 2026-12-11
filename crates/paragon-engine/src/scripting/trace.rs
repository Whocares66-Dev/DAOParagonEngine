//! Recent script activity and game diagnostics.

use bevy::prelude::*;
use paragon_core::world::resources::WorldNotes;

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
    #[cfg_attr(not(feature = "remote"), allow(dead_code))]
    pub fn since(&self, after: u64) -> impl Iterator<Item = (u64, &str)> {
        self.lines
            .iter()
            .filter(move |(n, _)| *n > after)
            .map(|(n, l)| (*n, l.as_str()))
    }

    #[cfg_attr(not(feature = "remote"), allow(dead_code))]
    pub fn last(&self) -> u64 {
        self.next
    }
}

/// The game's diagnostics noted since the last frame, written as warnings ([`paragon_core::world::World::take_notes`]).
pub(super) fn log_notes(notes: Option<ResMut<WorldNotes>>) {
    let Some(mut notes) = notes else { return };
    if notes.0.is_empty() {
        return;
    }
    for line in notes.0.drain(..) {
        warn!("game: {line}");
    }
}

/// The scripts a dispatch ran: traced when `ScriptTrace` is enabled, and their failures always logged.
pub(crate) fn trace_ran(
    mut trace: Option<&mut ScriptTrace>,
    now: f64,
    ran: impl IntoIterator<Item = (String, u32, i32, Result<(), paragon_core::scripting::machine::Error>)>,
) {
    let tracing = trace.as_deref().is_some_and(ScriptTrace::is_enabled);
    for (name, target, kind, result) in ran {
        match result {
            Ok(()) => {
                if tracing && let Some(lines) = trace.as_deref_mut() {
                    lines.push(format!("{now:.2} s: event {kind} to {target}: {name}"));
                }
            }
            Err(e) => {
                if tracing && let Some(lines) = trace.as_deref_mut() {
                    lines.push(format!("{now:.2} s: event {kind} to {target}: {name} failed: {e}"));
                }
                warn!("script {name} on event {kind} of {target}: {e}");
            }
        }
    }
}

/// One pass of the time slice as PARAGON_SLICE_PROFILE logs it (target `slice`): a line per level that lists anybody
/// (how many it reached of how many, the microseconds its creatures took against the budget left it), then a line per
/// listed creature (what its update took, and the named parts of that update: the route search and its grid copy).
pub(crate) fn log_slice(report: &paragon_core::ai::ai_slice::FrameReport, at: f32) {
    for (level, l) in report.levels.iter().enumerate().rev().filter(|(_, l)| l.listed > 0) {
        info!(
            target: "slice",
            "{at:.3} s level {level}: reached {}/{}, took {} us of {} (table {})",
            l.reached,
            l.listed,
            l.charged_us,
            l.budget_us,
            paragon_core::ai::ai_slice::LEVEL_BUDGET_US[level]
        );
    }
    for c in &report.creatures {
        let parts: Vec<String> = c.parts.iter().map(|(p, us)| format!("{p} {us} us")).collect();
        info!(
            target: "slice",
            "{at:.3} s level {} object {}: {} took {} us{}{}",
            c.level,
            c.id,
            if c.reached { "ran," } else { "skipped," },
            c.charge_us,
            if parts.is_empty() { "" } else { "; " },
            parts.join(", ")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_script_trace_skips_recording_and_lazy_formatting() {
        let mut trace = ScriptTrace::new(false);
        assert!(!trace.is_enabled());
        trace.push("ignored".to_owned());
        let mut formatted = false;
        trace.push_with(|| {
            formatted = true;
            "lazy".to_owned()
        });
        assert!(!formatted, "disabled trace must not format lazy lines");
        assert_eq!(trace.last(), 0);
        assert_eq!(trace.since(0).count(), 0);

        let mut enabled = ScriptTrace::new(true);
        assert!(enabled.is_enabled());
        enabled.push_with(|| "recorded".to_owned());
        assert_eq!(enabled.last(), 1);
        assert_eq!(enabled.since(0).collect::<Vec<_>>(), vec![(1, "recorded")]);
    }
}
