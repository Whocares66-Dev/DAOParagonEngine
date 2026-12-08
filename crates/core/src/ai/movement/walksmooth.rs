//! The engine's path smoothing, over the points a search commits (lib-agent-2's reading of the GOG exe, DAOLib's
//! dev/PATHFINDING.md section 11, "Smoothing, the search's time budget, and the penalties' switch"). It is not
//! string-pulling: three passes over the output point vector.
//!
//! - [`Smoother::smooth`] (0x00A4C790) grows a run while the polyline's length equals the octile distance within
//!   [`TOLERANCE`]; at the break it collapses the run, the breaking point included, and goes on from there.
//! - [`Smoother::collapse`] (0x00A4C2A0) erases the interior points of a range when the straight walk
//!   ([`WalkGrid::direct`], 0x00A4BB80 with flags 0, 0) between its ends passes (putting back a point per
//!   [`SMOOTH_SIZE`] when the gap is over twice that, bunched toward the start), else halves the range.
//! - [`Smoother::corner_pass`] (0x00A4C930, run by 0x00A4D030 and 0x00A4D110) works near the follower: it drops
//!   duplicates, spikes and collinear points and cuts a corner to the midpoints of its edges.
//!
//! [`Smoother::step`] is the driver's choice (0x00A4E1B0) between a leg and a pass on each call. The smoother is kept
//! with its search between RequestPath's calls (`crate::ai::pathfinding::request_path::PathSearch`), and each call
//! first takes the walker's next waypoint (the path's +0x88, `MovementPath::NextWaypoint` 0x00A625E0) into W.44
//! ([`Smoother::follow`]): the passes work just ahead of the walker and end once it has walked them to the end
//! ([`Smoother::is_smoothing_done`]).
//!
//! P+0x8C, the far-goal byte (`MovementPath::IsGoalFarFromCameraFocus` 0x007C4B80, stored by `MovementPath::Step`
//! 0x00A62640 before each driver call: `crate::game::approach::goal_far_from_camera_focus`), is each call's `far`: set,
//! the driver skips the window and corner passes, the leg its corner commit, and a done path is settled at once.

mod corners;
mod geometry;
mod runs;
#[cfg(test)]
mod tests;

pub use geometry::{TOLERANCE, distance_2d, far, octile};

use crate::ai::pathfinding::Mover;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::math::Vec3;

/// The search object's +0xC8 (the search object at world+4), set once by its constructor (0x00A4E3E2) from the float at
/// 0x00B59318: collapse's re-spacing and the corner pass's collinear reach (DAOLib's dev/PATHFINDING.md, "Why a
/// committed path is sparse", b26d38b). Not the mover's size, which is the straight walk's wide test alone (+0xC4,
/// 0x00A4BC2D).
const SMOOTH_SIZE: f32 = 2.0;

/// The most points the corner pass's W.3C may lead the follower's next waypoint W.44 before the pass is taken as
/// settled: the immediate of `CMP EDX, 5; JG` at 0x00A4BA7C in `Pathfinding::Pathfinder::ShouldCollapseTail`
/// (0x00A4BA70).
const CORNER_LEAD: i64 = 5;

/// The most points the window's start W.30 may lead the follower's next waypoint W.44 while the driver still slides the
/// window rather than pass the corner: the immediate of `CMP ECX, 0x2; JG` at 0x00A4C58D in
/// `Pathfinding::Pathfinder::CanCornerPass` (0x00A4C580).
const WINDOW_LEAD: i64 = 2;

/// The output point vector and the smoothing's window over it (the path record's fields +0x30 to +0x44).
#[derive(Clone, Debug)]
pub struct Smoother {
    mover: Mover,
    pub points: Vec<Vec3>,
    /// Off, the points are only appended (the survey's raw cells).
    enabled: bool,
    /// W.30: the start of the unsmoothed tail.
    tail: i64,
    /// W.34: the end of the current straight run.
    run_end: i64,
    /// W.3C: the index through which the corner pass has settled.
    settled: i64,
    /// W.40: the corner pass's iteration counter.
    iterations: i64,
    /// W.44: the follower's next waypoint as the driver last took it ([`Smoother::follow`]).
    base: i64,
}

impl Smoother {
    pub fn new(mover: Mover, enabled: bool) -> Self {
        Self {
            mover,
            points: Vec::new(),
            enabled,
            tail: 0,
            run_end: 0,
            settled: 0,
            iterations: 0,
            base: 0,
        }
    }

    fn len(&self) -> i64 {
        self.points.len() as i64
    }

    fn walks(&self, grid: &WalkGrid, a: Vec3, b: Vec3) -> bool {
        // `Collapse` (0x00A4C2A0) passes the points with their heights, flags 0, 0, inside a search slice, whose mover
        // size `Pathfinding::World::StepPath` (0x00A467A0) set to the path's radius, the stamp radius.
        grid.straight_walk(a, b, self.mover.stamp_radius(), self.mover.class, false, false)
    }

    /// The append of a leg (0x00A4C630 and the calls round it in 0x00A4D1F0): the first leg starts with the exact
    /// start, which is `new_points[0]`, and is smoothed from 0, a later one from the last index before the append.
    /// The last leg's exact goal, `goal`, is appended after its Smooth (0x00A4D888), so it is outside the leg's
    /// smoothed range: the window slide and the tail's collapse of the driver's later calls take it in
    /// ([`Smoother::step`]). The leg's goal cell is not among `new_points` (cut 0: V\[0\] is never appended).
    pub fn leg(&mut self, grid: &WalkGrid, new_points: impl IntoIterator<Item = Vec3>, goal: Option<Vec3>) {
        let first = self.points.is_empty();
        let old_last = (self.len() - 1).max(0);
        if self.points.capacity() == 0 {
            // Collecting an owned Vec's iterator can take over its buffer for the first leg.
            self.points = new_points.into_iter().collect();
        } else {
            self.points.extend(new_points);
        }
        if self.enabled && !self.points.is_empty() {
            let last = self.len() - 1;
            self.smooth(grid, old_last, last);
            if first {
                // 0x00A4D7AA to 0x00A4D7CE.
                self.tail = self.len() - 1;
                self.run_end = self.tail;
            }
        }
        self.points.extend(goal);
    }

    /// The head of each driver call (0x00A4E1B0): W.44 takes the follower's next waypoint where that is further on
    /// (`max(P+0x88, W.44)`).
    pub fn follow(&mut self, next: usize) {
        self.base = self.base.max(next as i64);
    }

    /// The driver's setup calls (0x00A4E1B0 at 0x00A4E287): W.44 is set to 0 before `Setup` (0x00A4D8E0) runs, so the
    /// follower's index is taken afresh from the next call's [`Smoother::follow`].
    pub fn forget_follower(&mut self) {
        self.base = 0;
    }

    /// `IsSmoothingDone` (0x00A4C4A0) of a done path: the far-goal byte `far` set, or the window's start W.30 and the
    /// corner pass's W.3C both at the last point. The corner pass moves W.3C on only within 5 points of the follower
    /// (0x00A4BA70), so a walker's path is settled once it has walked near its end.
    pub fn is_smoothing_done(&self, far: bool) -> bool {
        !self.enabled || far || (self.tail >= self.len() - 1 && self.settled >= self.len() - 1)
    }

    /// The end of a search with no walker following it (a path made whole, `WalkGrid::search_route_from`): W.44 stays
    /// 0, so the corner pass cannot get past 0x00A4BA70's `W.3C - W.44 > 5`, and the path is taken as finished when the
    /// window is at the end and the corner pass is settled by that test. The engine has no such search (every
    /// RequestPath has its walker): this end is Paragon's, for a path no creature walks, measured against the running
    /// game's walks (West Brecilian at 2%: 205 of 480 against 364 when the base was moved on as the corner pass
    /// settled).
    pub fn is_settled_unfollowed(&self) -> bool {
        !self.enabled || (self.tail >= self.len() - 1 && (self.settled >= self.len() - 1 || self.corner_settled()))
    }

    /// The driver's choice (0x00A4E1B0) on a slice: true where it runs a leg, false where it ran a pass instead.
    /// `slice` is the call counter (P+0x24), `done` that the last leg has been made, `far` the far-goal byte (P+0x8C),
    /// which skips the window (0x00A4E303) and the corner and tail passes (0x00A4E332). A done path never runs a leg:
    /// with no pass to make it answers false, the driver's 3 (0x00A4E375 to 0x00A4E390). A smoother not enabled is
    /// Paragon's own (a search asked for unsmoothed): a leg each call until the path is done.
    pub fn step(&mut self, grid: &WalkGrid, slice: usize, done: bool, far: bool) -> bool {
        if !self.enabled {
            return !done;
        }
        let n = self.len();
        if !(done || n - self.base >= 2) {
            return true;
        }
        if !far && !self.can_corner_pass() {
            // `CanCornerPass` (0x00A4C580) answers false (the tail is under 3 past the follower's waypoint and not at
            // the last point): SlideWindow (0x00A4CE40).
            let hi = (self.tail + 10).min(n - 1);
            let r = self.smooth(grid, self.tail, hi);
            self.tail = hi - r;
            self.run_end = self.tail;
            self.settled = self.settled.min(self.tail);
            return false;
        }
        if slice.is_multiple_of(2) && !done {
            return true;
        }
        // An odd slice, or the path is done.
        if far {
            return !done;
        }
        if !self.corner_settled() {
            self.corner_window(grid);
            return false;
        }
        if self.tail_collapsible(done) {
            // FinalCollapse (0x00A4C5E0).
            let r = self.collapse(grid, self.tail, self.run_end);
            self.run_end -= r;
            self.tail = self.run_end;
            self.settled = self.settled.min(self.tail);
            return false;
        }
        !done
    }

    /// `Pathfinding::Pathfinder::CanCornerPass` (0x00A4C580): the window's start W.30 is more than [`WINDOW_LEAD`]
    /// points past the follower's next waypoint W.44, or at or past the path's last point (the waypoint count, the
    /// vector at the path's +0x70 over 12-byte points, less 1: -1 for an empty path, 0x00A4C596 to 0x00A4C5C0).
    fn can_corner_pass(&self) -> bool {
        self.tail - self.base > WINDOW_LEAD || self.tail >= self.len() - 1
    }

    /// 0x00A4BA70 (checked): the corner pass is settled when W.3C is more than 5 points past the follower's next
    /// waypoint W.44, or has reached the window's start W.30.
    fn corner_settled(&self) -> bool {
        self.settled - self.base > CORNER_LEAD || self.settled == self.tail
    }

    /// The waypoint at `i` as Path::GetWaypoint answers (Smooth 0x00A4C790, 0x00A4CEE0 and ComputeTailLength read it
    /// so): the zero vector for an index outside the vector, a negative one too.
    fn waypoint(&self, i: i64) -> Vec3 {
        usize::try_from(i)
            .ok()
            .and_then(|i| self.points.get(i))
            .copied()
            .unwrap_or(Vec3::ZERO)
    }
}
