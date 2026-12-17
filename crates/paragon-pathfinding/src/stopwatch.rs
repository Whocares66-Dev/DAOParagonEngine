//! `Pathfinding::World`'s timer and the stopwatch each search slice is timed by.

use crate::grid::WalkGrid;
use std::sync::Arc;

/// The time the look-ahead's timer reads ([`WalkGrid::restarted_timer`]): seconds on a clock that only goes forward.
/// Absolute seconds stay in f64 to preserve short intervals late in a session.
/// Vanilla measures real time, so the host supplies it ([`WalkGrid::with_clock`]); the rules read no clock of their
/// own, and with none given (a grid alone, as in a test) time stands still. The A* calls are timed apart
/// ([`SECONDS_PER_LOOK`]).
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

/// The time one look at a neighbour costs the engine's A* (vanilla's, on the machine its limit was measured on), in
/// seconds: 3 ms over 2000 expansions of 8 looks each. The exe reads real time (the pathfinding world's timer +0xE0 in
/// `AbstractSearch::Search` 0x00A53440 and the fine search 0x00A555B0); Paragon's search runs faster than vanilla's
/// per millisecond, so on real time it finishes the long legs vanilla abandons (#300, #315) and the walk is then
/// barred at a different door, whose use can loop. The searches are timed in vanilla's time instead, as a count of
/// looks. INFERRED (dev/inferences.csv): the rate. Measured on Fort Drakon's second floor (#300, 650 of vanilla's
/// searches through Eluvian): every search vanilla finished took Paragon at most 537 expansions, the one it gave up on
/// 7258; vanilla's east-to-west walks bar at the near door (#315) only under about 7000. 2000 lies within both.
pub const SECONDS_PER_LOOK: f64 = 0.003 / 16_000.0;

/// An A* call's stopwatch ([`Mover::budget`](crate::path_search::Mover::budget)): started with the call, out once its
/// limit is below the time elapsed (the comparison after each neighbour, `limit < elapsed`, in `AbstractSearch::Search`
/// 0x00A53440), each look counted as [`SECONDS_PER_LOOK`].
pub(super) struct Stopwatch {
    looks: u32,
    limit: Option<f32>,
}

impl Stopwatch {
    pub(super) fn start(limit: Option<f32>) -> Self {
        Self { looks: 0, limit }
    }

    /// One look counted, and whether the call is out of time.
    pub(super) fn out(&mut self) -> bool {
        self.looks += 1;
        self.limit
            .is_some_and(|limit| f64::from(limit) < f64::from(self.looks) * SECONDS_PER_LOOK)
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
