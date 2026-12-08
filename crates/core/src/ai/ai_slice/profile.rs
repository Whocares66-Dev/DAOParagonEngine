//! Optional per-frame profiling and named update timers.

use super::timing::real_clock;
use super::{LEVELS, SliceState};

/// Times named parts of a creature's update for the profile (a route search), with the slice's clock.
#[derive(Clone)]
pub(super) struct Meter(std::sync::Arc<MeterInner>);

struct MeterInner {
    clock: Box<dyn Fn() -> i64 + Send + Sync>,
    /// The profile's named parts of the updates ([`SliceState::time_part`]), kept only while profiling.
    profiling: std::sync::atomic::AtomicBool,
    parts: std::sync::Mutex<std::collections::HashMap<(u32, &'static str), i64>>,
}

impl Meter {
    fn new(clock: impl Fn() -> i64 + Send + Sync + 'static) -> Self {
        Self(std::sync::Arc::new(MeterInner {
            clock: Box::new(clock),
            profiling: Default::default(),
            parts: Default::default(),
        }))
    }
    fn parts(&self) -> std::sync::MutexGuard<'_, std::collections::HashMap<(u32, &'static str), i64>> {
        self.0.parts.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    fn profiling(&self) -> bool {
        self.0.profiling.load(std::sync::atomic::Ordering::Relaxed)
    }
}

impl Default for Meter {
    fn default() -> Self {
        Self::new(real_clock)
    }
}

impl std::fmt::Debug for Meter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Meter")
    }
}

/// A named part of a creature's update timed for the profile alone ([`SliceState::time_part`]).
#[must_use = "the time is taken when the guard is dropped"]
pub struct TimedPart {
    meter: Meter,
    key: (u32, &'static str),
    start: i64,
}

impl Drop for TimedPart {
    fn drop(&mut self) {
        let spent = ((self.meter.0.clock)() - self.start).max(0);
        *self.meter.parts().entry(self.key).or_insert(0) += spent;
    }
}

/// One level of a frame's pass, for the profile ([`SliceState::report`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LevelReport {
    /// The creatures in the level's list.
    pub listed: usize,
    /// How many of them the pass reached (updated) this frame.
    pub reached: usize,
    /// The level's budget this frame: its table entry less the overruns carried from the levels before it, 0 at least.
    pub budget_us: i64,
    /// The microseconds the creatures it ran took, as measured between them.
    pub charged_us: i64,
}

/// One creature of a frame's pass, for the profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatureReport {
    pub id: u32,
    pub level: usize,
    /// Whether the pass reached it this frame.
    pub reached: bool,
    /// What its update took this frame, measured (0 when not reached).
    pub charge_us: i64,
    /// The named parts of that update ([`SliceState::time_part`]), microseconds each.
    pub parts: Vec<(&'static str, i64)>,
}

/// A frame's pass, for the profile (`PARAGON_SLICE_PROFILE`): per level, then per listed creature.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrameReport {
    /// Level 0 first.
    pub levels: [LevelReport; LEVELS],
    pub creatures: Vec<CreatureReport>,
}

impl SliceState {
    /// Times a named part of a creature's update for the profile alone (a route search inside the command step):
    /// nothing unless profiling.
    pub fn time_part(&self, id: u32, part: &'static str) -> Option<TimedPart> {
        self.meter.profiling().then(|| TimedPart {
            meter: self.meter.clone(),
            key: (id, part),
            start: (self.meter.0.clock)(),
        })
    }

    /// Makes the pass keep a [`FrameReport`], and the named parts be timed.
    pub fn set_profiling(&mut self, on: bool) {
        self.meter.0.profiling.store(on, std::sync::atomic::Ordering::Relaxed);
        if !on {
            self.report = None;
        }
    }

    /// The pass's profile, while profiling (none for a frame the world did not update). Whole once the pass has ended.
    pub fn report(&self) -> Option<&FrameReport> {
        self.report.as_ref()
    }

    /// Gives the slice another clock (microseconds, monotonic): for tests.
    pub fn set_clock(&mut self, clock: impl Fn() -> i64 + Send + Sync + 'static) {
        let profiling = self.meter.profiling();
        self.meter = Meter::new(clock);
        self.set_profiling(profiling);
    }

    /// The microseconds of the slice's clock (`Clock::Microseconds` 0x004BFFF0): the real clock, or a test's.
    pub fn now_us(&self) -> i64 {
        (self.meter.0.clock)()
    }

    pub(super) fn start_report(&mut self) {
        if !self.meter.profiling() {
            self.report = None;
            return;
        }
        self.meter.parts().clear();
        let report = self.report.get_or_insert_default();
        report.creatures.clear();
        for (level, list) in report.levels.iter_mut().zip(&self.lists) {
            *level = LevelReport {
                listed: list.len(),
                ..LevelReport::default()
            };
        }
    }

    pub(super) fn charge_running(&mut self) {
        if let Some((id, level, start)) = self.running.take()
            && let Some(report) = self.report.as_mut()
        {
            let spent = ((self.meter.0.clock)() - start).max(0);
            report.levels[level].reached += 1;
            report.levels[level].charged_us += spent;
            report.creatures.push(CreatureReport {
                id,
                level,
                reached: true,
                charge_us: spent,
                parts: Vec::new(),
            });
        }
    }

    /// The profile's last lines once the pass is over: the listed creatures it did not reach, and the named parts.
    pub(super) fn finish_report(&mut self) {
        let Some(report) = self.report.as_mut() else { return };
        {
            let mut parts = self.meter.parts();
            for creature in &mut report.creatures {
                creature.parts.clear();
                creature.parts.extend(
                    parts
                        .iter()
                        .filter(|((id, _), _)| *id == creature.id)
                        .map(|((_, part), us)| (*part, *us)),
                );
                creature.parts.sort_unstable();
            }
            parts.clear();
        }
        for (level, list) in self.lists.iter().enumerate() {
            for id in list {
                if !report.creatures.iter().any(|c| c.id == *id) {
                    report.creatures.push(CreatureReport {
                        id: *id,
                        level,
                        reached: false,
                        charge_us: 0,
                        parts: Vec::new(),
                    });
                }
            }
        }
    }
}
