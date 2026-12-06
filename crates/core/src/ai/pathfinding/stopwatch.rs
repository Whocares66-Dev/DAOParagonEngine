//! `Pathfinding::World`'s timer and the stopwatch each search slice is timed by.

use crate::ai::pathfinding::grid::WalkGrid;
use std::sync::Arc;

/// The time the searches' stopwatches read: seconds on a clock that only goes forward. Vanilla measures real time, so
/// the host supplies it ([`WalkGrid::with_clock`]); the rules read no clock of their own, and with none given (a grid
/// alone, as in a test) time stands still.
#[derive(Clone)]
pub struct Clock(Arc<dyn Fn() -> f64 + Send + Sync>);

impl Clock {
    pub fn new(now: impl Fn() -> f64 + Send + Sync + 'static) -> Self {
        Self(Arc::new(now))
    }

    fn now(&self) -> f64 {
        (self.0)()
    }
}

impl Default for Clock {
    /// A clock that stands still.
    fn default() -> Self {
        Self::new(|| 0.0)
    }
}

impl std::fmt::Debug for Clock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Clock")
    }
}

/// An A* call's stopwatch ([`Mover::budget`](crate::ai::movement::path_search::Mover::budget)): started with the call,
/// out once its limit is below the time elapsed (the comparison after each neighbour, `limit < elapsed`, in
/// `AbstractSearch::Search` 0x00A53440).
pub(super) struct Stopwatch {
    started: f64,
    limit: Option<f32>,
}

impl Stopwatch {
    pub(super) fn start(clock: &Clock, limit: Option<f32>) -> Self {
        Self {
            started: clock.now(),
            limit,
        }
    }

    pub(super) fn out(&self, clock: &Clock) -> bool {
        self.limit
            .is_some_and(|limit| f64::from(limit) < clock.now() - self.started)
    }
}

impl WalkGrid {
    /// The pathfinding world's timer (`Pathfinding::World` +0xE0) as `MovementPath::LookAheadApproach` (0x00A62C90)
    /// uses it: restarted at the call (its slot +4 with 0, 0x00A62CB5..0x00A62CC0), then read for the seconds since
    /// (its slot +0x10, 0x00A62D40..0x00A62D47) after each waypoint tried. The same timer interface the A* calls'
    /// limiter has (`AbstractSearch::Search` 0x00A53440), on the grid's clock ([`WalkGrid::with_clock`]).
    pub fn restarted_timer(&self) -> impl Fn() -> f32 + '_ {
        let started = self.clock.now();
        move || (self.clock.now() - started) as f32
    }
}
