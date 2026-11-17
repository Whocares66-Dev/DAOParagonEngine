//! The engine's path smoothing, over the points a search commits (lib-agent-2's reading of the GOG exe, DAOLib's
//! dev/PATHFINDING.md section 11, "Smoothing, the search's time budget, and the penalties' switch"). It is not
//! string-pulling: three passes over the output point vector.
//!
//! - [`Smoother::smooth`] (0x00A4C790) grows a run while the polyline's length equals the octile distance within
//!   [`TOLERANCE`]; at the break it collapses the run, the breaking point included, and goes on from there.
//! - [`Smoother::collapse`] (0x00A4C2A0) erases the interior points of a range when the straight walk
//!   ([`WalkGrid::direct`], 0x00A4BB80 with flags 0, 0) between its ends passes (re-spacing the points every
//!   [`SMOOTH_SIZE`] when the gap is over twice that), else halves the range.
//! - [`Smoother::corner_pass`] (0x00A4C930, run by 0x00A4D030 and 0x00A4D110) works near the follower: it drops
//!   duplicates, spikes and collinear points and cuts a corner to the midpoints of its edges.
//!
//! [`Smoother::step`] is the driver's choice (0x00A4E1B0) between a leg and a pass on each call. The smoother is kept with
//! its search between RequestPath's calls (`crate::ai::pathfinding::request_path::PathSearch`), and each call first takes the
//! walker's next waypoint (the path's +0x88, `MovementPath::NextWaypoint` 0x00A625E0) into W.44 ([`Smoother::follow`]):
//! the passes work just ahead of the walker and end once it has walked them to the end ([`Smoother::is_settled`]).
//!
//! P+0x8C, the far-goal byte (`MovementPath::IsGoalFarFromCameraFocus` 0x007C4B80, stored by `MovementPath::Step` 0x00A62640
//! before each driver call: `crate::game::approach::goal_far_from_camera_focus`), is each call's `far`: set, the driver skips
//! the window and corner passes, the leg its corner commit, and a done path is settled at once.

use crate::ai::pathfinding::Mover;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::math::Vec3;

/// The octile run's tolerance in metres (the double at 0x00AE7FE8).
pub const TOLERANCE: f32 = 0.25;
/// The corner pass's tolerance (0x00A4D110 passes 1.5); an edge over twice it is cut at its midpoint.
const CORNER: f32 = 1.5;
/// How far in from a corner a blocked cut goes (the double at 0x00AE70F8, 0x00A4CC9F) and the shortest edge it applies
/// to (the float at 0x00B2B578, 0x00A4CC7B).
const SETBACK: f64 = 0.5;
const SETBACK_MIN: f32 = 0.55;
/// How far apart in x and y the corner pass's outer points must be, or the middle one is a spike and goes (the float at
/// 0x00B59324, pushed at 0x00A4CA49).
const SPIKE_REACH: f32 = 0.5;
/// The least cross product of a corner's edges that is a turn, the double at 0x00B1B7D8 (0x00A4CAB3); under it the
/// corner is taken as straight.
const COLLINEAR_CROSS: f64 = 0.01;
/// The search object's +0xC8 (the search object at world+4), set once by its constructor (0x00A4E3E2) from the float at
/// 0x00B59318: collapse's re-spacing and the corner pass's collinear reach (DAOLib's dev/PATHFINDING.md, "Why a committed
/// path is sparse", b26d38b). Not the mover's size, which is the straight walk's wide test alone (+0xC4, 0x00A4BC2D).
const SMOOTH_SIZE: f32 = 2.0;

/// How near two legs of [`distance_2d`] must be to count as equal, or a leg as nothing: the double at 0x00AE09B0, a
/// float's 1e-6 widened, added to and taken off a leg (0x00A4BF6F).
const DISTANCE_2D_TOLERANCE: f64 = 1e-6_f32 as f64;

/// The most points the corner pass's W.3C may lead the follower's next waypoint W.44 before the pass is taken as
/// settled: the immediate of `CMP EDX, 5; JG` at 0x00A4BA7C in `Pathfinding::Pathfinder::ShouldCollapseTail`
/// (0x00A4BA70).
const CORNER_LEAD: i64 = 5;

/// The most points the window's start W.30 may lead the follower's next waypoint W.44 while the driver still slides the
/// window rather than pass the corner: the immediate of `CMP ECX, 0x2; JG` at 0x00A4C58D in
/// `Pathfinding::Pathfinder::CanCornerPass` (0x00A4C580).
const WINDOW_LEAD: i64 = 2;

/// `Pathfinding::Distance2D` (0x00A4BF00): the length from `a` to `b` in x and y. Legs equal within
/// [`DISTANCE_2D_TOLERANCE`] give the diagonal `dx * sqrt(2)` (sqrt of the double 2.0 at 0x00AE7108, kept as a float);
/// a leg within it of nothing gives the other leg; otherwise the square root of the sum of the squares.
pub fn distance_2d(a: Vec3, b: Vec3) -> f32 {
    let (dx, dy) = ((a.x - b.x).abs(), (a.y - b.y).abs());
    // `lo - tol <= hi <= lo + tol`, false for a NaN as the exe's unordered compares fall through (0x00A4BF82-0x00A4BFE9).
    let near = |lo: f32, hi: f32| {
        let (lo, hi) = (f64::from(lo), f64::from(hi));
        hi <= lo + DISTANCE_2D_TOLERANCE && lo - DISTANCE_2D_TOLERANCE <= hi
    };
    if near(dx, dy) {
        dx * std::f32::consts::SQRT_2
    } else if near(dx, 0.0) {
        dy
    } else if near(dy, 0.0) {
        dx
    } else {
        (dx * dx + dy * dy).sqrt()
    }
}

/// `Pathfinding::OctileDistance2D` (0x00A4C090): the longer leg and the shorter one at sqrt(2).
pub fn octile(a: Vec3, b: Vec3) -> f32 {
    let (dx, dy) = ((a.x - b.x).abs(), (a.y - b.y).abs());
    dx.max(dy) - dx.min(dy) + dx.min(dy) * std::f32::consts::SQRT_2
}

/// `Pathfinding::IsFartherThan2D` (0x00A4C020): the points more than `tolerance` apart in x and y.
pub fn far(a: Vec3, b: Vec3, tolerance: f32) -> bool {
    a.xy().distance_squared(b.xy()) > tolerance * tolerance
}

/// `Pathfinding::IsObtuseTurn` (0x00A4BB00): the turn at `b` is obtuse, the squares of the sides a-b and b-c together
/// strictly under the square of a-c, in x and y.
pub fn is_obtuse_turn(a: Vec3, b: Vec3, c: Vec3) -> bool {
    let sq = |p: Vec3, q: Vec3| p.xy().distance_squared(q.xy());
    sq(a, b) + sq(b, c) < sq(a, c)
}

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
        // `Collapse` (0x00A4C2A0) passes the points with their heights, flags 0, 0, inside a search slice.
        grid.direct_in_search(a, b, self.mover)
    }

    /// The append of a leg (0x00A4C630 and the calls round it in 0x00A4D1F0): the first leg starts with the exact
    /// start, which is `new_points[0]`, and is smoothed from 0, a later one from the last index before the append.
    /// The last leg's exact goal, `goal`, is appended after its Smooth (0x00A4D888), so it is outside the leg's
    /// smoothed range: the window slide and the tail's collapse of the driver's later calls take it in
    /// ([`Smoother::step`]). The leg's goal cell is not among `new_points` (cut 0: V[0] is never appended).
    pub fn leg(&mut self, grid: &WalkGrid, new_points: impl IntoIterator<Item = Vec3>, goal: Option<Vec3>) {
        let first = self.points.is_empty();
        let old_last = (self.len() - 1).max(0);
        self.points.extend(new_points);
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

    /// `Pathfinding::Pathfinder::Smooth` (0x00A4C790) over `lo..=hi`: the points removed (negative if re-spacing added
    /// more). A run grows from `lo` while its length and the octile distance from `lo` are within [`TOLERANCE`] of each
    /// other; at the point that breaks it the run is collapsed, that point included, and the rest is smoothed from
    /// there, both ends shifted by what the collapse removed. A range that never breaks is collapsed whole. Its call of
    /// itself on the rest (0x00A4C886) is the loop's next turn.
    ///
    /// The exe does not clamp the range to the vector (Path::GetWaypoint 0x00A47620 hands it the zero vector outside
    /// it), and nor does this. Its callers (SmoothWindow 0x00A4CE40, RunLeg 0x00A4D1F0 at 0x00A4D7AA and 0x00A4D806)
    /// pass the last point's index as `hi`, and its own call passes that index shifted, so a range past the vector is
    /// not ported: [`Smoother::collapse`] leaves one alone.
    pub fn smooth(&mut self, grid: &WalkGrid, lo: i64, hi: i64) -> i64 {
        let (mut lo, mut hi, mut total) = (lo, hi, 0);
        'again: loop {
            if hi - lo < 2 {
                return total;
            }
            // The run's length is stored as a float after each leg (0x00A4C7CC, 0x00A4C803).
            let mut run = distance_2d(self.waypoint(lo), self.waypoint(lo + 1));
            let mut i = lo + 2;
            while i <= hi {
                run += distance_2d(self.waypoint(i - 1), self.waypoint(i));
                let o = f64::from(octile(self.waypoint(lo), self.waypoint(i)));
                // The run's bounds kept on the x87 stack (0x00A4C821 to 0x00A4C840). Over the upper bound breaks only
                // when ordered (`TEST AH, 0x41; JZ`); under the lower one breaks when unordered too (`TEST AH, 0x1; JNZ`),
                // so a NaN breaks.
                let length = f64::from(run);
                let (over, under) = (length + f64::from(TOLERANCE), length - f64::from(TOLERANCE));
                if o > over || o < under || o.is_nan() || under.is_nan() {
                    let r = self.collapse(grid, lo, i);
                    total += r;
                    (lo, hi) = (i - r, hi - r);
                    continue 'again;
                }
                i += 1;
            }
            return total + self.collapse(grid, lo, hi);
        }
    }

    /// `Pathfinding::Pathfinder::Collapse` (0x00A4C2A0) over `lo..=hi`: the net points removed (negative if re-spacing
    /// added more). A range of fewer than two steps is left alone. Where the straight walk between the ends passes, the
    /// points between them go, and ends more than twice [`SMOOTH_SIZE`] apart in x and y get
    /// `trunc(Distance2D / SMOOTH_SIZE)` points put back, evenly spaced. Where it does not, the range is split at
    /// `hi - n / 2` and each half collapsed, the second shifted by what the first removed.
    ///
    /// The exe has no guard on a range outside the vector (Path::GetWaypoint 0x00A47620 hands it the zero vector there);
    /// its callers (Smooth 0x00A4C790, CollapseTail 0x00A4C5E0) pass indices of points, so that case is not ported and
    /// such a range is left alone here.
    pub fn collapse(&mut self, grid: &WalkGrid, lo: i64, hi: i64) -> i64 {
        let n = hi - lo;
        if n < 2 || hi >= self.len() || lo < 0 {
            return 0;
        }
        let (p0, p1) = (self.points[lo as usize], self.points[hi as usize]);
        if self.walks(grid, p0, p1) {
            self.points.drain(lo as usize + 1..hi as usize);
            let mut added = 0;
            if far(p0, p1, 2.0 * SMOOTH_SIZE) {
                let k = (distance_2d(p0, p1) / SMOOTH_SIZE) as i64;
                // Each component `p1 - (p1 - p0) * j / (k + 1)`, the count and `j` stored as floats (0x00A4C3D2,
                // 0x00A4C3EC), the difference, product and quotient kept on the x87 stack and only the point stored
                // as floats (0x00A4C3D6 to 0x00A4C42C). Inserted at `lo + 1` each time, so `j = k` ends nearest `p0`.
                let count = f64::from((k + 1) as f32);
                for j in 1..=k {
                    let j = f64::from(j as f32);
                    let lerp = |a: f32, b: f32| {
                        let (a, b) = (f64::from(a), f64::from(b));
                        (b - (b - a) * j / count) as f32
                    };
                    let point = Vec3::new(lerp(p0.x, p1.x), lerp(p0.y, p1.y), lerp(p0.z, p1.z));
                    self.points.insert(lo as usize + 1, point);
                }
                added = k;
            }
            return n - 1 - added;
        }
        let mid = hi - n / 2;
        let r1 = self.collapse(grid, lo, mid);
        r1 + self.collapse(grid, mid - r1, hi - r1)
    }

    /// `Pathfinding::Pathfinder::CutCorner` (0x00A4C930) on `prev`, `cur`, `next` with tolerance `tol`: the points it
    /// added and whether it changed anything. A duplicate or a spike at `cur` goes; a straight corner goes unless its
    /// outer points are over [`SMOOTH_SIZE`] apart. Otherwise each edge over twice `tol` is cut at its midpoint, and where
    /// the straight walk between the cut's ends passes, they take `cur`'s place (or `cur` goes, with neither cut). A
    /// blocked cut of a corner that is not obtuse (`Pathfinding::IsObtuseTurn` 0x00A4BB00) whose edges are both at least
    /// [`SETBACK_MIN`] long sets `cur` [`SETBACK`] in from its ends on each edge: the exe writes the point on the next
    /// side over `cur` and inserts the one on the previous side before it (0x00A4CD5C, 0x00A4CD69).
    ///
    /// Left as they are: the exe writes its two results only once the indices are in range (0x00A4C9A4), where this
    /// returns `(0, false)`, and its one caller (`CutCornersInWindow` 0x00A4D030) passes indices of points; and a
    /// midpoint is `a - (a - b) * 0.5` there (0x00A4CB20, 0x00A4CB97) and `(a + b) * 0.5` here, the same float for any
    /// coordinates of a level.
    pub fn corner_pass(&mut self, grid: &WalkGrid, prev: i64, cur: i64, next: i64, tol: f32) -> (i64, bool) {
        let n = self.len();
        if [prev, cur, next].iter().any(|&i| i < 0 || i >= n) {
            return (0, false);
        }
        let (a, b, c) = (
            self.points[prev as usize],
            self.points[cur as usize],
            self.points[next as usize],
        );
        if !far(a, b, 0.0) || !far(c, b, 0.0) || !far(a, c, SPIKE_REACH) {
            self.points.remove(cur as usize);
            return (0, true);
        }
        // `(b.y - a.y) * (c.x - b.x) - (c.y - b.y) * (b.x - a.x)` on the x87 stack, stored as a float and its absolute
        // value compared with a double (0x00A4CA68 to 0x00A4CAC2). Only an ordered "under" is straight: `TEST AH, 0x5; JP`
        // takes the unordered compare to the turn's code with the greater and the equal.
        let w = |v: f32| f64::from(v);
        let cross = ((w(b.y) - w(a.y)) * (w(c.x) - w(b.x)) - (w(c.y) - w(b.y)) * (w(b.x) - w(a.x))) as f32;
        if f64::from(cross.abs()) < COLLINEAR_CROSS {
            if far(a, c, SMOOTH_SIZE) {
                return (0, false);
            }
            self.points.remove(cur as usize);
            return (0, true);
        }
        let (short_a, a2) = if far(a, b, 2.0 * tol) {
            (false, (a + b) * 0.5)
        } else {
            (true, a)
        };
        let (short_c, c2) = if far(c, b, 2.0 * tol) {
            (false, (b + c) * 0.5)
        } else {
            (true, c)
        };
        let mut inserted = 0;
        if self.walks(grid, a2, c2) {
            let mut written = false;
            if !short_a {
                self.points[cur as usize] = a2;
                inserted += 1;
                written = true;
            }
            if !short_c {
                if written {
                    // At `added - 1 + next` (0x00A4CDD1 to 0x00A4CDD6), not after `cur`.
                    self.points.insert((inserted - 1 + next) as usize, c2);
                } else {
                    self.points[cur as usize] = c2;
                    written = true;
                }
                inserted += 1;
            }
            if !written {
                self.points.remove(cur as usize);
            }
            return (inserted, true);
        }
        if is_obtuse_turn(a2, b, c2) {
            return (0, false);
        }
        // The fraction `(d - 0.5) / d` of an edge at least SETBACK_MIN long (so never 0), on the x87 stack and stored as a
        // float (0x00A4CC9F to 0x00A4CCAD); only an edge under it ends the pass (`TEST AH, 0x5; JNP` at 0x00A4CC8E and
        // 0x00A4CD05 leaves on the ordered "under" alone).
        let fraction = |d: f32| {
            let d = w(d);
            ((d - SETBACK) / d) as f32
        };
        // `from + (to - from) * f` in x and y on the x87 stack, at b's height: the exe copies b into each setback point
        // and writes only x and y (0x00A4CC4E, 0x00A4CCB1, 0x00A4CD28).
        let toward = |from: Vec3, to: Vec3, f: f32| {
            let lerp = |p: f32, q: f32| (w(p) + (w(q) - w(p)) * w(f)) as f32;
            Vec3::new(lerp(from.x, to.x), lerp(from.y, to.y), b.z)
        };
        let d1 = distance_2d(a2, b);
        if d1 < SETBACK_MIN {
            return (0, false);
        }
        let p1 = toward(a2, b, fraction(d1));
        let d2 = distance_2d(b, c2);
        if d2 < SETBACK_MIN {
            return (0, false);
        }
        // From b toward c2, so 0.5 short of c2.
        let p2 = toward(b, c2, fraction(d2));
        self.points[cur as usize] = p1;
        self.points.insert(cur as usize + 1, p2);
        // Only the added count is set (0x00A4CD6E); the changed flag stays 0 as 0x00A4C9A4 zeroed it.
        (1, false)
    }

    /// 0x00A4D030 and 0x00A4D110: the corner pass over the window near the follower, and the window's bookkeeping.
    fn corner_window(&mut self, grid: &WalkGrid) {
        let before = self.len();
        let mut end = self.len().min(self.tail);
        if end - self.base - 1 > 10 {
            end = self.base + 11;
        }
        let (mut total, mut i) = (0, self.base + 1);
        while i < end - 1 {
            let (inserted, changed) = self.corner_pass(grid, i - 1, i, i + 1, CORNER);
            i += inserted;
            total += inserted + i64::from(changed);
            end = end.min(self.len());
            i += 1;
        }
        let delta = self.len() - before;
        self.tail += delta;
        self.run_end += delta;
        self.iterations += 1;
        if total == 0 || self.iterations > 10 {
            self.settled = (self.settled + 5).min(self.tail);
            self.iterations = 0;
        }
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

    /// `IsSmoothingDone` (0x00A4C4A0) of a done path: the far-goal byte `far` set, or the window's start W.30 and the corner
    /// pass's W.3C both at the last point. The corner pass moves W.3C on only within 5 points of the follower (0x00A4BA70),
    /// so a walker's path is settled once it has walked near its end.
    pub fn is_smoothing_done(&self, far: bool) -> bool {
        !self.enabled || far || (self.tail >= self.len() - 1 && self.settled >= self.len() - 1)
    }

    /// The end of a search with no walker following it (a path made whole, `WalkGrid::search_route_from`): W.44 stays 0,
    /// so the corner pass cannot get past 0x00A4BA70's `W.3C - W.44 > 5`, and the path is taken as finished when the window
    /// is at the end and the corner pass is settled by that test. The engine has no such search (every RequestPath has its
    /// walker): this end is Paragon's, for a path no creature walks, measured against the running game's walks (West
    /// Brecilian at 2%: 205 of 480 against 364 when the base was moved on as the corner pass settled).
    pub fn is_settled_unfollowed(&self) -> bool {
        !self.enabled || (self.tail >= self.len() - 1 && (self.settled >= self.len() - 1 || self.corner_settled()))
    }

    /// The driver's choice (0x00A4E1B0) on a slice: true where it runs a leg, false where it ran a pass instead.
    /// `slice` is the call counter (P+0x24), `done` that the last leg has been made, `far` the far-goal byte (P+0x8C), which
    /// skips the window (0x00A4E303) and the corner and tail passes (0x00A4E332). A done path never runs a leg: with no
    /// pass to make it answers false, the driver's 3 (0x00A4E375 to 0x00A4E390). A smoother not enabled is Paragon's own
    /// (a search asked for unsmoothed): a leg each call until the path is done.
    pub fn step(&mut self, grid: &WalkGrid, slice: usize, done: bool, far: bool) -> bool {
        if !self.enabled {
            return !done;
        }
        let n = self.len();
        if !(done || n - self.base >= 2) {
            return true;
        }
        if !far && !self.can_corner_pass() {
            // `CanCornerPass` (0x00A4C580) answers false (the tail is under 3 past the follower's waypoint and not at the last
            // point): SlideWindow (0x00A4CE40).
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

    /// `Pathfinding::Pathfinder::CanCornerPass` (0x00A4C580): the window's start W.30 is more than [`WINDOW_LEAD`] points
    /// past the follower's next waypoint W.44, or at or past the path's last point (the waypoint count, the vector at
    /// the path's +0x70 over 12-byte points, less 1: -1 for an empty path, 0x00A4C596 to 0x00A4C5C0).
    pub fn can_corner_pass(&self) -> bool {
        self.tail - self.base > WINDOW_LEAD || self.tail >= self.len() - 1
    }

    /// 0x00A4BA70 (checked): the corner pass is settled when W.3C is more than 5 points past the follower's next
    /// waypoint W.44, or has reached the window's start W.30.
    pub fn corner_settled(&self) -> bool {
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

    /// Pathfinder::TailCollapsible (0x00A4CEE0; its tail length is `ComputeTailLength`, 0x00A4C8A0: the x/y distances from the
    /// tail on): whether the tail is no longer one octile chain (or is done and must be collapsed). It has no guard for an
    /// empty vector or a tail past the end: a missing waypoint is the zero vector, and with none the length is 0 and
    /// the run's end -1 (0x00A4CF1F, 0x00A4CF68). The length the exe keeps at +0x38 (AppendCellPath 0x00A4C630 adds to it
    /// as it appends, SlideWindow 0x00A4CE40 sets it to -1.0) is read only here, just after ComputeTailLength has
    /// written it afresh, so it is not kept.
    fn tail_collapsible(&mut self, done: bool) -> bool {
        let n = self.len();
        if done && self.tail < n - 1 {
            self.run_end = n - 1;
            return true;
        }
        let length: f32 = (self.tail + 1..n)
            .map(|i| distance_2d(self.waypoint(i - 1), self.waypoint(i)))
            .sum();
        let o = f64::from(octile(self.waypoint(self.tail), self.waypoint(n - 1)));
        // The bounds kept on the x87 stack (0x00A4CFA7 to 0x00A4CFC4). Over the upper one bends only when ordered
        // (`TEST AH, 0x41; JZ` at 0x00A4CFBF); under the lower one bends when unordered too (`TEST AH, 0x1; JNZ` at
        // 0x00A4CFCA), so a NaN bends.
        let length = f64::from(length);
        let (over, under) = (length + f64::from(TOLERANCE), length - f64::from(TOLERANCE));
        if o > over || o < under || o.is_nan() || under.is_nan() {
            true
        } else {
            self.run_end = n - 1;
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(side: i32) -> WalkGrid {
        WalkGrid::test_grid(vec![0u8; (side * side) as usize], side)
    }

    fn pts(list: &[(f32, f32)]) -> Vec<Vec3> {
        list.iter().map(|&(x, y)| Vec3::new(x, y, 0.0)).collect()
    }

    fn length(p: &[Vec3]) -> f32 {
        p.windows(2).map(|w| distance_2d(w[0], w[1])).sum()
    }

    /// TailCollapsible 0x00A4CEE0 has no guard for an empty vector or a tail past the end (0x00A4CF56): a missing waypoint
    /// is the zero vector.
    #[test]
    fn tail_collapsible_reads_the_zero_vector_for_a_missing_waypoint() {
        // No points, not done: the run's end is -1 and the tail is not collapsible (0 against 0).
        let mut s = Smoother::new(Mover::default(), true);
        s.run_end = 7;
        assert!(!s.tail_collapsible(false));
        assert_eq!(s.run_end, -1);
        // One point far from the origin and a tail past it: the length is 0, the octile distance from the origin to the
        // last point is not within 0.25 of it, so the tail bends and the run's end is left.
        let mut s = Smoother::new(Mover::default(), true);
        s.points = pts(&[(10.0, 0.0)]);
        s.tail = 3;
        s.run_end = 5;
        assert!(s.tail_collapsible(false));
        assert_eq!(s.run_end, 5);
        // A straight tail is within the tolerance: the run's end is the last point.
        s.points = pts(&[(0.0, 0.0), (1.0, 0.0), (2.0, 0.0)]);
        s.tail = 0;
        assert!(!s.tail_collapsible(false));
        assert_eq!(s.run_end, 2);
    }

    /// 0x00A4CEE5 to 0x00A4CF53: a done path with its tail short of the last point is collapsible at once, its run's end
    /// the last index, whatever the tail's shape.
    #[test]
    fn tail_collapsible_of_a_done_path_short_of_the_end_sets_the_run_end_to_the_last_point() {
        let mut s = small_mover();
        s.points = pts(&[(0.0, 0.0), (1.0, 0.0), (2.0, 0.0)]);
        s.run_end = 0;
        assert!(s.tail_collapsible(true));
        assert_eq!(s.run_end, 2);
    }

    /// 0x00A4CF18 `JGE`: a done path with its tail at the last point takes the length test, which a lone point passes.
    #[test]
    fn tail_collapsible_of_a_done_path_at_the_end_takes_the_length_test() {
        let mut s = small_mover();
        s.points = pts(&[(0.0, 0.0), (1.0, 0.0), (2.0, 0.0)]);
        s.tail = 2;
        s.run_end = 7;
        assert!(!s.tail_collapsible(true));
        assert_eq!(s.run_end, 2);
    }

    /// 0x00A4CFCF to 0x00A4D00F: a diagonal then a straight leg is one octile chain: not collapsible, the run's end the
    /// last index.
    #[test]
    fn tail_collapsible_answers_false_for_an_octile_chain_and_sets_the_run_end() {
        let mut s = small_mover();
        s.points = pts(&[(0.0, 0.0), (1.0, 1.0), (3.0, 1.0)]);
        s.run_end = 0;
        assert!(!s.tail_collapsible(false));
        assert_eq!(s.run_end, 2);
    }

    /// 0x00A4CFBF: an octile distance over the length by more than TOLERANCE bends; the run's end is left.
    #[test]
    fn tail_collapsible_answers_true_for_an_octile_distance_over_the_length() {
        let mut s = small_mover();
        // One leg (0, 0) to (4, 2): the length sqrt(20), about 4.47; the octile distance 2 + 2 sqrt(2), about 4.83.
        s.points = pts(&[(0.0, 0.0), (4.0, 2.0)]);
        s.run_end = 5;
        assert!(octile(s.points[0], s.points[1]) > distance_2d(s.points[0], s.points[1]) + TOLERANCE);
        assert!(s.tail_collapsible(false));
        assert_eq!(s.run_end, 5);
    }

    /// 0x00A4CFCA: an octile distance under the length by more than TOLERANCE bends; the run's end is left.
    #[test]
    fn tail_collapsible_answers_true_for_an_octile_distance_under_the_length() {
        let mut s = small_mover();
        // Three 2 m legs round a square: the length 6, the octile distance 2.
        s.points = pts(&[(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)]);
        s.run_end = 5;
        assert!(s.tail_collapsible(false));
        assert_eq!(s.run_end, 5);
    }

    /// 0x00A4CFCA: the lower bound is inclusive: an octile distance exactly TOLERANCE under the length is one chain.
    #[test]
    fn tail_collapsible_takes_an_octile_distance_exactly_the_tolerance_off_as_a_chain() {
        let mut s = small_mover();
        // Out 1 and back TOLERANCE / 2: the length 1 + TOLERANCE / 2, the octile distance 1 - TOLERANCE / 2, exactly
        // TOLERANCE under it.
        s.points = pts(&[(0.0, 0.0), (1.0, 0.0), (1.0 - TOLERANCE / 2.0, 0.0)]);
        let length = 1.0 + TOLERANCE / 2.0;
        assert_eq!(octile(s.points[0], s.points[2]), length - TOLERANCE);
        assert!(!s.tail_collapsible(false));
        assert_eq!(s.run_end, 2);
    }

    /// 0x00A4CFBF: the upper bound is inclusive: an octile distance exactly TOLERANCE over the length is one chain, and
    /// a step more bends.
    #[test]
    fn tail_collapsible_takes_an_octile_distance_exactly_the_tolerance_over_as_a_chain() {
        let mut s = small_mover();
        // A tail past the one point: the length 0, the octile distance from the zero vector to the point TOLERANCE.
        s.points = pts(&[(TOLERANCE, 0.0)]);
        s.tail = 1;
        s.run_end = 5;
        assert!(!s.tail_collapsible(false));
        assert_eq!(s.run_end, 0);
        s.points = pts(&[(f32::from_bits(TOLERANCE.to_bits() + 1), 0.0)]);
        s.run_end = 5;
        assert!(s.tail_collapsible(false));
        assert_eq!(s.run_end, 5);
    }

    /// 0x00A4CFCA: an unordered compare sets C0, so a NaN length bends the tail.
    #[test]
    fn tail_collapsible_answers_true_for_a_nan_length() {
        let mut s = small_mover();
        s.points = pts(&[(0.0, 0.0), (f32::NAN, 0.0), (1.0, 0.0)]);
        s.run_end = 5;
        assert!(s.tail_collapsible(false));
        assert_eq!(s.run_end, 5);
    }

    /// 0x00A4CFAD to 0x00A4CFC4: the bounds are the length less and plus the double 0.25 on the x87 stack, not rounded
    /// to a float: a length of 2^22 + 0.5 and an octile distance of 2^22 is under the lower bound 2^22 + 0.25, which a
    /// float would round to 2^22.
    #[test]
    fn tail_collapsible_keeps_its_bounds_wide() {
        let mut s = small_mover();
        let big = 4_194_304.0_f32;
        s.points = pts(&[(0.0, 0.0), (big, 0.0), (big, 0.5)]);
        assert_eq!(
            distance_2d(s.points[0], s.points[1]) + distance_2d(s.points[1], s.points[2]),
            big + 0.5
        );
        assert_eq!(octile(s.points[0], s.points[2]), big);
        assert_eq!(big + 0.5 - TOLERANCE, big);
        s.run_end = 5;
        assert!(s.tail_collapsible(false));
        assert_eq!(s.run_end, 5);
    }

    /// ComputeTailLength 0x00A4C8D2 to 0x00A4C909: the length is the Distance2D legs from W.30 + 1 to the last point,
    /// in x and y alone: the points before the tail and the heights do not count.
    #[test]
    fn tail_length_sums_the_x_y_legs_from_the_tail_to_the_last_point() {
        let mut s = Smoother::new(Mover::default(), true);
        // Before the tail, a point far off; on it, an octile chain (a diagonal then a straight) climbing steeply.
        s.points = vec![
            Vec3::new(10.0, 10.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(2.0, 2.0, 5.0),
            Vec3::new(3.0, 2.0, 10.0),
        ];
        s.tail = 1;
        s.run_end = 1;
        assert!(!s.tail_collapsible(false));
        assert_eq!(s.run_end, 3);
        // The same chain with a detour in it is longer than its octile distance.
        s.points[2] = Vec3::new(2.0, 3.0, 5.0);
        s.run_end = 1;
        assert!(s.tail_collapsible(false));
        assert_eq!(s.run_end, 1);
    }

    /// ComputeTailLength 0x00A4C8D9 and 0x00A4C91D: a tail at or past the last point has length 0.
    #[test]
    fn tail_length_is_zero_for_a_tail_at_or_past_the_last_point() {
        let mut s = Smoother::new(Mover::default(), true);
        s.points = pts(&[(1.0, 1.0), (5.0, 5.0)]);
        // At the last point: 0 against an octile distance of 0.
        s.tail = 1;
        assert!(!s.tail_collapsible(false));
        assert_eq!(s.run_end, 1);
        // Past it: 0 against the octile distance from the zero vector to (5, 5).
        s.tail = 3;
        s.run_end = 3;
        assert!(s.tail_collapsible(false));
        assert_eq!(s.run_end, 3);
    }

    /// ComputeTailLength through Path::GetWaypoint (0x00A47620): a tail before the vector reads the zero vector, and its
    /// leg to the first point counts.
    #[test]
    fn tail_length_counts_the_leg_from_the_zero_vector_for_a_tail_before_the_points() {
        let mut s = Smoother::new(Mover::default(), true);
        s.points = pts(&[(3.0, 0.0), (4.0, 0.0)]);
        s.tail = -1;
        // 3 + 1 against the octile distance 4 from the origin.
        assert!(!s.tail_collapsible(false));
        assert_eq!(s.run_end, 1);
    }

    #[test]
    fn collapse_erases_the_interior_of_a_clear_line_and_respaces_a_long_one() {
        let g = open(30);
        // Four points on a clear line 9 m long: the interior goes, and the gap (over 2 * SMOOTH_SIZE, whatever the
        // mover's size) is respaced by k = trunc(9 / 2) = 4 points, so the net removal is 2 - 4.
        let mut s = Smoother::new(
            Mover {
                size: 0.25,
                class: 0,
                budget: None,
            },
            true,
        );
        s.points = pts(&[(2.0, 2.0), (5.0, 2.0), (8.0, 2.0), (11.0, 2.0)]);
        assert_eq!(s.collapse(&g, 0, 3), -2);
        assert_eq!(s.points.len(), 6);
        assert!(
            s.points
                .windows(2)
                .all(|w| (distance_2d(w[0], w[1]) - 9.0 / 5.0).abs() < 1e-4)
        );
        // A line under 4 m: just the two ends, a small mover's size notwithstanding.
        s.points = pts(&[(2.0, 2.0), (3.5, 2.0), (5.0, 2.0), (5.5, 2.0)]);
        assert_eq!(s.collapse(&g, 0, 3), 2);
        assert_eq!(s.points.len(), 2);
        // A short line: just the two ends.
        let mut s = Smoother::new(
            Mover {
                size: 1.0,
                class: 0,
                budget: None,
            },
            true,
        );
        s.points = pts(&[(2.0, 2.0), (2.5, 2.0), (3.0, 2.0)]);
        assert_eq!(s.collapse(&g, 0, 2), 1);
        assert_eq!(s.points.len(), 2);
    }

    /// `NeedsSmoothing` (0x00A4C520) as the driver reads it (`Smoother::step`, 0x00A4E1B0): false is a leg (`step` answers
    /// true at once); true goes on to the passes, which on these paths (the window's start W.30 at 0, not past the follower
    /// by [`WINDOW_LEAD`] nor at the last point) slide the window and answer false.
    fn needs_smoothing(points: usize, follower: usize, done: bool) -> bool {
        let g = open(30);
        let mut s = small_mover();
        s.points = (0..points).map(|i| Vec3::new(2.0 + i as f32, 2.0, 0.0)).collect();
        s.follow(follower);
        !s.step(&g, 1, done, false)
    }

    /// 0x00A4C525-0x00A4C52E: a done path (the byte at +1) needs smoothing whatever its points and W.44: one point at
    /// the follower, which a path not done would take as a leg, is taken for a pass.
    #[test]
    fn needs_smoothing_0x00a4c520_a_done_path_always_does() {
        assert!(!needs_smoothing(1, 0, false));
        assert!(needs_smoothing(1, 0, true));
    }

    /// 0x00A4C565-0x00A4C56C (`SETGE` against 2): a path not done needs smoothing with two points or more past W.44.
    #[test]
    fn needs_smoothing_0x00a4c520_two_points_past_the_follower_do() {
        assert!(needs_smoothing(2, 0, false));
        assert!(needs_smoothing(5, 3, false));
        assert!(needs_smoothing(8, 2, false));
    }

    /// 0x00A4C565-0x00A4C56C: one point past W.44, or none, is not enough: the driver runs a leg.
    #[test]
    fn needs_smoothing_0x00a4c520_one_point_past_the_follower_does_not() {
        assert!(!needs_smoothing(1, 0, false));
        assert!(!needs_smoothing(4, 3, false));
        assert!(!needs_smoothing(4, 4, false));
    }

    /// 0x00A4C53D-0x00A4C543: an empty point vector counts 0, so a path not done with no points needs no smoothing.
    #[test]
    fn needs_smoothing_0x00a4c520_an_empty_path_counts_no_points() {
        assert!(!needs_smoothing(0, 0, false));
    }

    /// 0x00A4C547 and 0x00A4C569: the compare is signed: W.44 past the last point leaves a negative difference, no smoothing.
    #[test]
    fn needs_smoothing_0x00a4c520_a_follower_past_the_end_makes_it_negative() {
        assert!(!needs_smoothing(3, 10, false));
        assert!(!needs_smoothing(0, 5, false));
    }

    fn small_mover() -> Smoother {
        Smoother::new(
            Mover {
                size: 0.25,
                class: 0,
                budget: None,
            },
            true,
        )
    }

    /// 0x00A4C2B8: a range of fewer than two steps is left as it is and nothing is counted.
    #[test]
    fn collapse_of_a_range_under_two_steps_returns_zero_and_changes_nothing() {
        let g = open(30);
        let mut s = small_mover();
        s.points = pts(&[(2.0, 2.0), (2.5, 2.3), (3.0, 2.0)]);
        let before = s.points.clone();
        assert_eq!(s.collapse(&g, 0, 1), 0);
        assert_eq!(s.collapse(&g, 1, 1), 0);
        assert_eq!(s.collapse(&g, 2, 1), 0);
        assert_eq!(s.points, before);
    }

    /// 0x00A4C318 to 0x00A4C333, 0x00A4C44E: a clear line erases the interior, keeps both ends and returns n - 1.
    #[test]
    fn collapse_erases_the_interior_of_a_clear_short_line_and_returns_the_count_removed() {
        let g = open(30);
        let mut s = small_mover();
        s.points = pts(&[(2.0, 2.0), (2.5, 2.3), (3.0, 2.0), (3.5, 2.1), (4.0, 2.0)]);
        assert_eq!(s.collapse(&g, 0, 4), 3);
        assert_eq!(s.points, pts(&[(2.0, 2.0), (4.0, 2.0)]));
    }

    /// IsFartherThan2D (0x00A4C020) with 2 * SMOOTH_SIZE is strict: ends exactly that far apart are not re-spaced.
    #[test]
    fn collapse_does_not_respace_ends_exactly_twice_the_smooth_size_apart() {
        let g = open(30);
        let mut s = small_mover();
        let end = 2.0 + 2.0 * SMOOTH_SIZE;
        s.points = pts(&[(2.0, 2.0), (3.0, 2.2), (end, 2.0)]);
        assert_eq!(s.collapse(&g, 0, 2), 1);
        assert_eq!(s.points, pts(&[(2.0, 2.0), (end, 2.0)]));
    }

    /// The re-spacing test is in x and y alone: ends far apart only in height are not re-spaced. (The straight walk
    /// samples a climbing line past its end on the ground by its 3D length, 0x00A4BB80, so the climb is kept within the
    /// open grid.)
    #[test]
    fn collapse_does_not_respace_ends_far_apart_only_in_height() {
        let g = open(30);
        let mut s = small_mover();
        let (a, b) = (Vec3::new(2.0, 2.0, 0.0), Vec3::new(3.0, 2.0, 5.0));
        assert!((b - a).length() > 2.0 * SMOOTH_SIZE);
        s.points = vec![a, Vec3::new(2.5, 2.2, 2.5), b];
        assert_eq!(s.collapse(&g, 0, 2), 1);
        assert_eq!(s.points, vec![a, b]);
    }

    /// `Collapse` (0x00A4C2A0) asks `CanWalkStraight` (0x00A4BB80, flags 0, 0) of its ends with their heights: a 1 m line
    /// climbing 3 m is sampled about 3.2 m along the ground, so a wall 1 m past its end blocks it and the bend is kept,
    /// where the same line level is collapsed to its ends.
    #[test]
    fn collapse_asks_the_straight_walk_of_its_ends_with_their_heights() {
        // A wall of kind 8 at x 4 to 4.5 on the line's row (y 2 to 2.5).
        let mut g = open(30);
        g.set_kind(4, 8, 8);
        let mut s = small_mover();
        let level = pts(&[(2.0, 2.0), (2.5, 2.2), (3.0, 2.0)]);
        s.points = level.clone();
        assert_eq!(s.collapse(&g, 0, 2), 1);
        assert_eq!(s.points, vec![level[0], level[2]]);
        let climbing = vec![
            Vec3::new(2.0, 2.0, 0.0),
            Vec3::new(2.5, 2.2, 1.5),
            Vec3::new(3.0, 2.0, 3.0),
        ];
        s.points = climbing.clone();
        assert_eq!(s.collapse(&g, 0, 2), 0);
        assert_eq!(s.points, climbing);
    }

    /// 0x00A4C384 to 0x00A4C453: k = trunc(Distance2D / SMOOTH_SIZE) points from p0 to p1, each component
    /// `p1 - ((p1 - p0) * j) / (k + 1)` rounded to a float once, the last inserted (j = k) next to p0; n - 1 - k returned.
    #[test]
    fn collapse_respaces_a_long_clear_line_from_p0_to_p1_in_x_y_and_z_and_returns_the_net_count() {
        let g = open(30);
        let mut s = small_mover();
        let (p0, p1) = (Vec3::new(2.0, 2.0, 0.0), Vec3::new(12.0, 2.0, 3.0));
        s.points = vec![p0, Vec3::new(7.0, 2.5, 1.0), p1];
        let k = (10.0 / SMOOTH_SIZE) as i64;
        assert_eq!(k, 5);
        assert_eq!(s.collapse(&g, 0, 2), 1 - k);
        assert_eq!(s.points.len() as i64, 2 + k);
        assert_eq!((s.points[0], s.points[(k + 1) as usize]), (p0, p1));
        let exe = |a: f32, b: f32, j: i64| {
            let (a, b) = (f64::from(a), f64::from(b));
            (b - (b - a) * j as f64 / (k + 1) as f64) as f32
        };
        for i in 1..=k {
            let j = k + 1 - i;
            let want = Vec3::new(exe(p0.x, p1.x, j), exe(p0.y, p1.y, j), exe(p0.z, p1.z, j));
            assert_eq!(s.points[i as usize], want, "point {i}");
        }
        // Evenly spaced and in order from p0 to p1.
        assert!(
            s.points
                .windows(2)
                .all(|w| w[1].x > w[0].x && (w[1].x - w[0].x - 10.0 / 6.0).abs() < 1e-4)
        );
        assert!(s.points.windows(2).all(|w| (w[1].z - w[0].z - 0.5).abs() < 1e-6));
    }

    /// 0x00A4C45F to 0x00A4C48C: a blocked line splits at mid = hi - n / 2, collapses lo..=mid, then the rest shifted by
    /// what the first half removed, and returns the sum.
    #[test]
    fn collapse_of_a_blocked_line_splits_at_hi_less_half_and_shifts_the_second_half() {
        // A wall of kind 8 at x 3 to 3.5 from y 0 to 4.
        let mut g = open(30);
        for r in 0..8 {
            g.set_kind(r, 6, 8);
        }
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.5), (1.0, 2.5), (1.0, 3.5), (2.0, 5.0), (4.5, 5.0), (4.5, 1.5)]);
        let p = s.points.clone();
        assert!(!s.walks(&g, p[0], p[5]));
        assert!(s.walks(&g, p[0], p[3]));
        assert!(!s.walks(&g, p[3], p[5]));
        // mid = 5 - 5 / 2 = 3: 0..=3 drops two points, then 1..=3 (D, E, F) is blocked and keeps its bend.
        assert_eq!(s.collapse(&g, 0, 5), 2);
        assert_eq!(s.points, vec![p[0], p[3], p[4], p[5]]);
    }

    /// The points outside the range keep their values and order.
    #[test]
    fn collapse_leaves_the_points_outside_its_range_alone() {
        let g = open(30);
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (2.0, 2.0), (2.5, 2.2), (3.0, 2.0), (5.0, 5.0)]);
        assert_eq!(s.collapse(&g, 1, 3), 1);
        assert_eq!(s.points, pts(&[(1.0, 1.0), (2.0, 2.0), (3.0, 2.0), (5.0, 5.0)]));
    }

    /// 0x00A4C45F to 0x00A4C48C over three points: mid = 2 - 2 / 2 = 1, both halves are under two steps (0x00A4C2B8), so
    /// the bend stays and 0 is returned.
    #[test]
    fn collapse_of_a_blocked_range_of_three_points_keeps_its_bend_and_returns_zero() {
        // A wall of kind 8 at x 3 to 3.5 from y 0 to 4.
        let mut g = open(30);
        for r in 0..8 {
            g.set_kind(r, 6, 8);
        }
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.5), (2.0, 5.0), (4.5, 1.5)]);
        let before = s.points.clone();
        let mover = Mover {
            size: 0.25,
            class: 0,
            budget: None,
        };
        assert!(!g.direct(before[0].xy(), before[2].xy(), mover));
        assert_eq!(s.collapse(&g, 0, 2), 0);
        assert_eq!(s.points, before);
    }

    /// 0x00A4C430 inserts at first + 1 and 0x00A4C448 takes k off last: the ends stay at first and at last less the
    /// return, and the points after the range move up by the points added.
    #[test]
    fn collapse_keeps_the_ends_at_first_and_last_less_the_return_when_it_respaces_inside_a_path() {
        let g = open(30);
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (2.0, 2.0), (7.0, 2.5), (12.0, 2.0), (14.0, 14.0)]);
        let p = s.points.clone();
        // k = trunc(10 / SMOOTH_SIZE) = 5 points for the one removed.
        let r = s.collapse(&g, 1, 3);
        assert_eq!(r, -4);
        assert_eq!(s.points.len(), 9);
        assert_eq!(s.points[0], p[0]);
        assert_eq!(s.points[1], p[1]);
        assert_eq!(s.points[(3 - r) as usize], p[3]);
        assert_eq!(s.points[8], p[4]);
        assert!(
            s.points[1..=7]
                .windows(2)
                .all(|w| w[1].x > w[0].x && w[0].y == 2.0 && w[1].y == 2.0)
        );
    }

    #[test]
    fn collapse_halves_a_range_whose_line_is_blocked_and_keeps_the_bend() {
        // A wall of kind 8 at x 3 to 3.5 from y 0 to 10; the walk goes round it at y 10.5.
        let mut g = open(30);
        for r in 0..20 {
            g.set_kind(r, 6, 8);
        }
        let mover = Mover {
            size: 0.25,
            class: 0,
            budget: None,
        };
        let mut s = Smoother::new(mover, true);
        s.points = pts(&[
            (1.0, 1.0),
            (1.0, 6.0),
            (1.0, 10.5),
            (4.0, 10.5),
            (6.0, 10.5),
            (6.0, 1.0),
        ]);
        let ends = (s.points[0], s.points[5]);
        assert!(!s.walks(&g, ends.0, ends.1));
        s.collapse(&g, 0, 5);
        assert_eq!((s.points[0], *s.points.last().expect("end")), ends);
        assert!(s.points.iter().any(|p| p.y > 10.0), "the bend is kept: {:?}", s.points);
        assert!(s.points.windows(2).all(|w| s.walks(&g, w[0], w[1])), "{:?}", s.points);
    }

    /// 0x00A4C79A to 0x00A4C7A7: `last - first < 2` returns 0 before any Collapse, even over a zigzag that one would cut.
    #[test]
    fn smooth_of_a_range_under_three_points_returns_zero_and_changes_nothing() {
        let g = open(40);
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (1.5, 1.5), (2.0, 1.0)]);
        let before = s.points.clone();
        assert_eq!(s.smooth(&g, 0, 1), 0);
        assert_eq!(s.smooth(&g, 1, 2), 0);
        assert_eq!(s.smooth(&g, 2, 2), 0);
        assert_eq!(s.smooth(&g, 2, 0), 0);
        assert_eq!(s.points, before);
    }

    /// 0x00A4C852 to 0x00A4C864: a range whose every prefix is an octile chain (a bend between a diagonal and a straight
    /// included) is one Collapse(first, last), whose count Smooth returns.
    #[test]
    fn smooth_collapses_a_whole_octile_chain_in_one() {
        let g = open(40);
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (1.5, 1.5), (2.0, 2.0), (2.5, 2.0), (3.0, 2.0)]);
        assert_eq!(s.smooth(&g, 0, 4), 3);
        assert_eq!(s.points, pts(&[(1.0, 1.0), (3.0, 2.0)]));
    }

    /// 0x00A4C833 to 0x00A4C83C, 0x00A4C86D to 0x00A4C886: a straight run off the octile directions is shorter than its
    /// octile distance; where that is over the run plus [`TOLERANCE`] (at C, two legs summed: 3.354 against 3.621) the
    /// run first..=C collapses and the rest goes on from C, shifted by the point removed.
    #[test]
    fn smooth_breaks_where_the_octile_distance_is_over_the_run_plus_the_tolerance() {
        let g = open(40);
        let mut s = small_mover();
        let (a, b, c) = (flat(1.0, 1.0), flat(2.5, 1.75), flat(4.0, 2.5));
        let run = distance_2d(a, b) + distance_2d(b, c);
        assert!(f64::from(octile(a, c)) > f64::from(run) + f64::from(TOLERANCE));
        s.points = vec![a, b, c, flat(4.0, 3.0), flat(4.0, 3.5)];
        assert_eq!(s.smooth(&g, 0, 4), 2);
        assert_eq!(s.points, vec![a, c, flat(4.0, 3.5)]);
    }

    /// 0x00A4C83E to 0x00A4C847: a detour is longer than its octile distance; under the run less [`TOLERANCE`] it breaks
    /// at the detour's end, collapses first..=it and goes on from there.
    #[test]
    fn smooth_breaks_where_the_octile_distance_is_under_the_run_less_the_tolerance() {
        let g = open(40);
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (2.0, 2.0), (3.0, 1.0), (3.0, 2.0), (3.0, 3.0)]);
        assert_eq!(s.smooth(&g, 0, 4), 2);
        assert_eq!(s.points, pts(&[(1.0, 1.0), (3.0, 1.0), (3.0, 3.0)]));
    }

    /// 0x00A4C839 and 0x00A4C844: both compares are strict, so an octile distance exactly the run less [`TOLERANCE`]
    /// keeps the run; a little under it breaks. (The upper bound has no such case in plain values: an octile distance
    /// over the run always carries the float sqrt(2), so it is never exactly the run plus the tolerance.)
    #[test]
    fn smooth_does_not_break_at_exactly_the_run_less_the_tolerance() {
        let g = open(40);
        let t = TOLERANCE;
        // Out t, back t / 2, out t: the run is 1.5t then 2.5t, the octile distance t / 2 then 1.5t, each exactly t under.
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (1.0 + t, 1.0), (1.0 + t / 2.0, 1.0), (1.0 + 1.5 * t, 1.0)]);
        assert_eq!(s.smooth(&g, 0, 3), 2);
        assert_eq!(s.points, pts(&[(1.0, 1.0), (1.0 + 1.5 * t, 1.0)]));
        // Out 1.25t, back 0.75t: the run 2t, the octile distance t / 2, under: the run breaks at the third point.
        let mut s = small_mover();
        s.points = pts(&[
            (1.0, 1.0),
            (1.0 + 1.25 * t, 1.0),
            (1.0 + t / 2.0, 1.0),
            (1.0 + 1.5 * t, 1.0),
        ]);
        assert_eq!(s.smooth(&g, 0, 3), 1);
        assert_eq!(s.points, pts(&[(1.0, 1.0), (1.0 + t / 2.0, 1.0), (1.0 + 1.5 * t, 1.0)]));
    }

    /// 0x00A4C800 to 0x00A4C818: the octile distance is from the run's first point, not the last leg's: each leg of a
    /// zigzag is a diagonal (its own octile distance), yet the run breaks at every second point.
    #[test]
    fn smooth_measures_the_octile_distance_from_the_run_start() {
        let g = open(40);
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (1.5, 1.5), (2.0, 1.0), (2.5, 1.5), (3.0, 1.0)]);
        assert_eq!(s.smooth(&g, 0, 4), 2);
        assert_eq!(s.points, pts(&[(1.0, 1.0), (2.0, 1.0), (3.0, 1.0)]));
    }

    /// 0x00A4C877 to 0x00A4C88D: a Collapse that re-spaces adds points and returns a negative count; the rest goes on
    /// past them (from i - r) with its end moved as far, and Smooth returns the sum.
    #[test]
    fn smooth_returns_the_net_count_with_respaced_points_and_shifts_past_them() {
        let g = open(40);
        let mut s = small_mover();
        // A 6 m detour's ends: k = trunc(6 / SMOOTH_SIZE) points re-spaced between them, r = 1 - k.
        s.points = pts(&[(1.0, 1.0), (4.0, 4.0), (7.0, 1.0), (7.0, 2.0), (7.0, 3.0)]);
        let k = (6.0 / SMOOTH_SIZE) as i64;
        assert_eq!(k, 3);
        assert_eq!(s.smooth(&g, 0, 4), (1 - k) + 1);
        let mut want = vec![flat(1.0, 1.0)];
        for j in (1..=k).rev() {
            want.push(flat(7.0 - 6.0 * j as f32 / (k + 1) as f32, 1.0));
        }
        want.extend([flat(7.0, 1.0), flat(7.0, 3.0)]);
        assert_eq!(s.points, want);
    }

    /// 0x00A4C844: an unordered compare sets C0, so a NaN point breaks the run where it is reached.
    #[test]
    fn smooth_breaks_on_a_nan_point() {
        let g = open(40);
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (f32::NAN, 1.0), (2.0, 1.0), (3.0, 1.0), (4.0, 1.0)]);
        assert_eq!(s.smooth(&g, 0, 4), 2);
        assert_eq!(s.points, pts(&[(1.0, 1.0), (2.0, 1.0), (4.0, 1.0)]));
    }

    #[test]
    fn the_corner_pass_drops_a_duplicate_and_a_collinear_point_and_cuts_a_corner_to_the_midpoints() {
        let g = open(40);
        let mut s = Smoother::new(
            Mover {
                size: 1.0,
                class: 0,
                budget: None,
            },
            true,
        );
        // A duplicate: the middle point is on the first.
        s.points = pts(&[(1.0, 1.0), (1.0, 1.0), (3.0, 1.0)]);
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (0, true));
        assert_eq!(s.points.len(), 2);
        // Collinear with the ends within SMOOTH_SIZE (2 m): dropped; farther: kept.
        s.points = pts(&[(1.0, 1.0), (2.0, 1.0), (3.0, 1.0)]);
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (0, true));
        assert_eq!(s.points.len(), 2);
        s.points = pts(&[(1.0, 1.0), (2.5, 1.0), (4.0, 1.0)]);
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (0, false));
        assert_eq!(s.points.len(), 3);
        // A right-angle corner with 6 m edges, cut to the midpoints of its edges.
        s.points = pts(&[(1.0, 1.0), (7.0, 1.0), (7.0, 7.0)]);
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (2, true));
        assert_eq!(s.points.len(), 4);
        assert!(distance_2d(s.points[1], Vec3::new(4.0, 1.0, 0.0)) < 1e-4);
        assert!(distance_2d(s.points[2], Vec3::new(7.0, 4.0, 0.0)) < 1e-4);
        // A corner with short edges (2 m, under 3): the ends themselves are tried, and the corner goes if clear.
        s.points = pts(&[(1.0, 1.0), (3.0, 1.0), (3.0, 3.0)]);
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (0, true));
        assert_eq!(s.points.len(), 2);
    }

    #[test]
    fn a_corner_whose_cut_is_blocked_is_rounded_by_setback_points_that_keep_the_corners_height() {
        // One kind 8 cell on the cut from (4, 1) to (7, 4), at x 5.5 to 6 and y 2.5 to 3.
        let mut g = open(40);
        g.set_kind(5, 11, 8);
        let mut s = Smoother::new(
            Mover {
                size: 0.25,
                class: 0,
                budget: None,
            },
            true,
        );
        s.points = pts(&[(1.0, 1.0), (7.0, 1.0), (7.0, 7.0)]);
        /// Fixture: the corner's height, which both setback points keep (0x00A4CC4E, 0x00A4CCB1).
        const CORNER_HEIGHT: f32 = 0.75;
        s.points[1].z = CORNER_HEIGHT;
        assert!(!s.walks(&g, Vec3::new(4.0, 1.0, 0.0), Vec3::new(7.0, 4.0, 0.0)));
        // Only the added count is set (0x00A4CD6E): the changed flag stays 0.
        /// Fixture: the window's previous point.
        const PREVIOUS: i64 = 0;
        /// Fixture: the window's corner.
        const CORNER_AT: i64 = 1;
        /// Fixture: the window's next point.
        const NEXT: i64 = 2;
        assert_eq!(s.corner_pass(&g, PREVIOUS, CORNER_AT, NEXT, CORNER), (1, false));
        assert_eq!(s.points.len(), 4);
        // The first 0.5 m short of the corner on the way from the previous midpoint (4, 1), the second on the way from the
        // corner toward the next midpoint (7, 4), 0.5 m short of it (0x00A4CCB1).
        /// Fixture: where the first setback point falls, by the rule above.
        const FIRST: Vec3 = Vec3::new(6.5, 1.0, 0.0);
        /// Fixture: where the second does.
        const SECOND: Vec3 = Vec3::new(7.0, 3.5, 0.0);
        /// Fixture: how close the points must be.
        const CLOSE: f32 = 1e-3;
        /// Fixture: the setback points' places in the path.
        const FIRST_AT: usize = 1;
        const SECOND_AT: usize = FIRST_AT + 1;
        assert!(distance_2d(s.points[FIRST_AT], FIRST) < CLOSE, "{:?}", s.points);
        assert!(distance_2d(s.points[SECOND_AT], SECOND) < CLOSE, "{:?}", s.points);
        assert_eq!(
            (s.points[FIRST_AT].z, s.points[SECOND_AT].z),
            (CORNER_HEIGHT, CORNER_HEIGHT)
        );
    }

    /// 0x00A4C965 to 0x00A4C998: an index under 0 or not under the point count ends the pass with the path untouched.
    #[test]
    fn corner_pass_leaves_the_path_alone_for_an_index_out_of_range() {
        let g = open(40);
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (7.0, 1.0), (7.0, 7.0)]);
        let before = s.points.clone();
        assert_eq!(s.corner_pass(&g, 0, 1, 3, CORNER), (0, false));
        assert_eq!(s.corner_pass(&g, -1, 0, 1, CORNER), (0, false));
        assert_eq!(s.corner_pass(&g, 1, 3, 2, CORNER), (0, false));
        assert_eq!(s.points, before);
    }

    /// 0x00A4CA1D and 0x00A4CA3C: the corner on the previous point or on the next one in x and y is removed, changed.
    #[test]
    fn corner_pass_removes_a_corner_on_either_neighbour() {
        let g = open(40);
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (1.0, 1.0), (5.0, 3.0)]);
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (0, true));
        assert_eq!(s.points, pts(&[(1.0, 1.0), (5.0, 3.0)]));
        s.points = pts(&[(1.0, 1.0), (5.0, 3.0), (5.0, 3.0)]);
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (0, true));
        assert_eq!(s.points, pts(&[(1.0, 1.0), (5.0, 3.0)]));
    }

    /// 0x00A4CA5F: outer points no more than SPIKE_REACH apart make the corner a spike, removed, changed.
    #[test]
    fn corner_pass_removes_a_spike_whose_outer_points_are_within_the_reach() {
        let g = open(40);
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (5.0, 3.0), (1.0 + SPIKE_REACH, 1.0)]);
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (0, true));
        assert_eq!(s.points, pts(&[(1.0, 1.0), (1.0 + SPIKE_REACH, 1.0)]));
    }

    /// 0x00A4CAD5: a straight corner whose outer points are more than SMOOTH_SIZE apart is left, unchanged.
    #[test]
    fn corner_pass_keeps_a_straight_corner_whose_ends_are_over_the_smooth_size_apart() {
        let g = open(40);
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (2.0, 1.0), (1.5 + SMOOTH_SIZE, 1.0)]);
        let before = s.points.clone();
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (0, false));
        assert_eq!(s.points, before);
    }

    /// 0x00A4CADC into 0x00A4CAE2: a straight corner whose outer points are within SMOOTH_SIZE is removed, changed.
    #[test]
    fn corner_pass_removes_a_straight_corner_whose_ends_are_within_the_smooth_size() {
        let g = open(40);
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (1.0 + SMOOTH_SIZE / 2.0, 1.0), (1.0 + SMOOTH_SIZE, 1.0)]);
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (0, true));
        assert_eq!(s.points, pts(&[(1.0, 1.0), (1.0 + SMOOTH_SIZE, 1.0)]));
    }

    /// 0x00A4CAA1 to 0x00A4CAB3: the cross product stored as a float is compared with the double 0.01, so a cross of
    /// exactly 0.01f32 (just under it) is straight: the far ends keep the corner, where a turn would have been cut.
    #[test]
    fn corner_pass_takes_a_cross_of_the_float_0_01_as_straight() {
        let g = open(40);
        let mut s = small_mover();
        // Edges along x of length 0.01f32 * 1024 and a rise of 1 / 1024 at the next point: the cross is exactly 0.01f32.
        let long = COLLINEAR_CROSS as f32 * 1024.0;
        let rise = 1.0 / 1024.0;
        s.points = vec![
            Vec3::new(1.0, 4.0, 0.0),
            Vec3::new(1.0 + long, 4.0, 0.0),
            Vec3::new(2.0 + long, 4.0 + rise, 0.0),
        ];
        assert_eq!(
            (s.points[2].y - s.points[1].y) * (s.points[1].x - s.points[0].x),
            COLLINEAR_CROSS as f32
        );
        let before = s.points.clone();
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (0, false));
        assert_eq!(s.points, before);
    }

    /// 0x00A4CD80 to 0x00A4CDE7: a walkable cut of two long edges writes the previous midpoint over the corner and
    /// inserts the next one after it: 2 added, changed.
    #[test]
    fn corner_pass_cuts_a_walkable_corner_to_both_midpoints() {
        let g = open(40);
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (7.0, 1.0), (7.0, 7.0)]);
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (2, true));
        assert_eq!(s.points, pts(&[(1.0, 1.0), (4.0, 1.0), (7.0, 4.0), (7.0, 7.0)]));
    }

    /// 0x00A4CB44 to 0x00A4CB52 and 0x00A4CBBD to 0x00A4CBCB: a midpoint is halfway in height too.
    #[test]
    fn corner_pass_cuts_each_long_edge_at_its_midpoint_in_height_too() {
        let g = open(40);
        let mut s = small_mover();
        s.points = vec![
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(7.0, 1.0, 2.0),
            Vec3::new(7.0, 7.0, 4.0),
        ];
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (2, true));
        assert_eq!(
            s.points,
            vec![
                Vec3::new(1.0, 1.0, 0.0),
                Vec3::new(4.0, 1.0, 1.0),
                Vec3::new(7.0, 4.0, 3.0),
                Vec3::new(7.0, 7.0, 4.0),
            ]
        );
    }

    /// 0x00A4CD92 to 0x00A4CDA5: with only the previous edge over twice the tolerance, its midpoint takes the corner's place.
    #[test]
    fn corner_pass_cuts_only_a_long_previous_edge() {
        let g = open(40);
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (7.0, 1.0), (7.0, 1.0 + 2.0 * CORNER)]);
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (1, true));
        assert_eq!(s.points, pts(&[(1.0, 1.0), (4.0, 1.0), (7.0, 1.0 + 2.0 * CORNER)]));
    }

    /// 0x00A4CDBD to 0x00A4CDE7: with only the next edge over twice the tolerance, its midpoint takes the corner's place.
    #[test]
    fn corner_pass_cuts_only_a_long_next_edge() {
        let g = open(40);
        let mut s = small_mover();
        s.points = pts(&[(7.0 - 2.0 * CORNER, 1.0), (7.0, 1.0), (7.0, 7.0)]);
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (1, true));
        assert_eq!(s.points, pts(&[(7.0 - 2.0 * CORNER, 1.0), (7.0, 4.0), (7.0, 7.0)]));
    }

    /// 0x00A4CDF4: with neither edge over twice the tolerance and the outer points in straight sight, the corner goes.
    #[test]
    fn corner_pass_removes_a_corner_of_short_edges_when_its_ends_see_each_other() {
        let g = open(40);
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (3.0, 1.0), (3.0, 3.0)]);
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (0, true));
        assert_eq!(s.points, pts(&[(1.0, 1.0), (3.0, 3.0)]));
    }

    /// 0x00A4CC8E: a blocked, right-angled (not obtuse) corner with an edge under SETBACK_MIN is left, unchanged.
    #[test]
    fn corner_pass_leaves_a_blocked_corner_with_an_edge_under_the_setback_least() {
        // Kind 8 cells at x 6.5 to 7, y 2 to 3, on the cut from (6.5, 1) to the midpoint (7, 4).
        let mut g = open(40);
        g.set_kind(4, 13, 8);
        g.set_kind(5, 13, 8);
        let mut s = small_mover();
        s.points = pts(&[(7.0 - SETBACK as f32, 1.0), (7.0, 1.0), (7.0, 7.0)]);
        let (a2, b, c2) = (s.points[0], s.points[1], Vec3::new(7.0, 4.0, 0.0));
        assert!(!s.walks(&g, a2, c2));
        assert!(!is_obtuse_turn(a2, b, c2));
        assert!(distance_2d(a2, b) < SETBACK_MIN);
        let before = s.points.clone();
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (0, false));
        assert_eq!(s.points, before);
    }

    /// 0x00A4CD05: the same for the edge from the corner to the next point, the previous edge long enough.
    #[test]
    fn corner_pass_leaves_a_blocked_corner_whose_next_edge_is_under_the_setback_least() {
        // A kind 8 cell at x 5.5 to 6, y 1 to 1.5, on the cut from the midpoint (4, 1) to (7, 1.5).
        let mut g = open(40);
        g.set_kind(2, 11, 8);
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (7.0, 1.0), (7.0, 1.0 + SETBACK as f32)]);
        let (a2, b, c2) = (Vec3::new(4.0, 1.0, 0.0), s.points[1], s.points[2]);
        assert!(!s.walks(&g, a2, c2));
        assert!(!is_obtuse_turn(a2, b, c2));
        assert!(distance_2d(a2, b) >= SETBACK_MIN);
        assert!(distance_2d(b, c2) < SETBACK_MIN);
        let before = s.points.clone();
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (0, false));
        assert_eq!(s.points, before);
    }

    #[test]
    fn the_driver_runs_a_leg_on_an_even_slice_and_settles_a_done_path_to_its_ends() {
        let g = open(40);
        let mut s = Smoother::new(
            Mover {
                size: 4.0,
                class: 0,
                budget: None,
            },
            true,
        );
        s.leg(
            &g,
            pts(&[(1.0, 1.0), (1.5, 1.5), (2.0, 1.0), (2.5, 1.5), (3.0, 1.0)]),
            Some(Vec3::new(3.5, 1.0, 0.0)),
        );
        let mut slice = 0;
        while !s.is_settled_unfollowed() {
            slice += 1;
            assert!(slice < 100, "never settles: {:?}", s.points);
            assert!(!s.step(&g, slice, true, false));
        }
        // The zigzag is gone and what is left is on the line, goal last (a collinear point may stay, as no pass drops
        // one that is farther than the size from its neighbours).
        assert!(s.points.len() <= 3, "{:?}", s.points);
        assert!(s.points.iter().all(|p| p.y == 1.0));
        assert_eq!(s.points[0], Vec3::new(1.0, 1.0, 0.0));
        assert_eq!(*s.points.last().expect("goal"), Vec3::new(3.5, 1.0, 0.0));
    }

    #[test]
    fn the_exact_goal_is_appended_after_the_legs_smoothing_and_the_driver_takes_it_in_afterwards() {
        let g = open(40);
        let mut s = Smoother::new(
            Mover {
                size: 4.0,
                class: 0,
                budget: None,
            },
            true,
        );
        // A leg ending off the line of its goal by a knee: the goal is not in the leg's own Smooth.
        s.leg(
            &g,
            pts(&[(1.0, 1.0), (1.5, 1.0), (2.0, 1.0)]),
            Some(Vec3::new(2.0, 5.0, 0.0)),
        );
        assert_eq!(
            s.points.len(),
            3,
            "the leg's own Smooth left its ends and the goal: {:?}",
            s.points
        );
        assert_eq!(
            s.points[1],
            Vec3::new(2.0, 1.0, 0.0),
            "the goal is not yet in the range"
        );
        // done does not end the path: the window has not reached the goal.
        assert!(!s.is_settled_unfollowed());
        let mut slice = 0;
        while !s.is_settled_unfollowed() {
            slice += 1;
            assert!(slice < 100);
            s.step(&g, slice, true, false);
        }
        // The window's Smooth took the goal in: the knee (2, 1) is cut where the straight walk is clear.
        assert_eq!(*s.points.last().expect("goal"), Vec3::new(2.0, 5.0, 0.0));
        assert!(s.points.len() <= 3, "{:?}", s.points);
        assert!(length(&s.points) <= 4.0 + 1.0 + 1e-3);
    }

    /// The passes of a done path work just ahead of its walker (W.44, the path's next waypoint, 0x00A4E1B0's head): the
    /// path is not settled (`IsSmoothingDone` 0x00A4C4A0) while the walker stands at its start, and settles once the walker
    /// is at its end.
    #[test]
    fn a_done_path_settles_only_as_its_walker_walks_it() {
        let g = open(60);
        let mut s = Smoother::new(
            Mover {
                size: 4.0,
                class: 0,
                budget: None,
            },
            true,
        );
        let mut list = Vec::new();
        for i in 0..20 {
            let x = 10.0 + 1.5 * i as f32;
            list.push((x, 10.0));
            list.push((x + 0.75, 12.0));
        }
        s.leg(&g, pts(&list), Some(Vec3::new(40.0, 11.0, 0.0)));
        for slice in 1..200 {
            s.follow(0);
            s.step(&g, slice, true, false);
        }
        assert!(
            !s.is_smoothing_done(false),
            "a walker at the start holds the passes near it"
        );
        let mut slice = 200;
        while !s.is_smoothing_done(false) {
            slice += 1;
            assert!(slice < 1000, "never settles: {:?}", s.points);
            s.follow(s.points.len() - 1);
            s.step(&g, slice, true, false);
        }
        assert_eq!(*s.points.last().expect("goal"), Vec3::new(40.0, 11.0, 0.0));
    }

    #[test]
    fn a_long_done_path_is_settled_only_when_the_window_is_at_its_end_and_the_corner_pass_settled() {
        let g = open(60);
        let mut s = Smoother::new(
            Mover {
                size: 4.0,
                class: 0,
                budget: None,
            },
            true,
        );
        // A square wave of 3 m edges, 40 points: the corner pass works near the follower and goes on in steps of five.
        let mut list = Vec::new();
        for i in 0..20 {
            let x = 10.0 + 1.5 * i as f32;
            list.push((x, 10.0));
            list.push((x + 0.75, 12.0));
        }
        s.leg(&g, pts(&list), Some(Vec3::new(40.0, 11.0, 0.0)));
        let mut slice = 0;
        while !s.is_settled_unfollowed() {
            assert!(s.tail < s.len() - 1 || !s.corner_settled());
            slice += 1;
            assert!(slice < 1000, "never settles: {:?}", s.points);
            s.step(&g, slice, true, false);
        }
        // The window is at the end, the goal in it, and the corner pass settled as 0x00A4BA70 says.
        assert!(s.tail >= s.len() - 1 && s.corner_settled());
        assert_eq!(*s.points.last().expect("goal"), Vec3::new(40.0, 11.0, 0.0));
        // The window took the first run in and shortened it; the far end is left as it was.
        assert!(s.points.len() < list.len(), "{:?}", s.points);
        assert_eq!(s.points[s.points.len() - 2], Vec3::new(39.25, 12.0, 0.0));
    }

    /// A smoother over five points, its window's start W.30 and corner pass's W.3C as given.
    fn window(tail: i64, settled: i64) -> Smoother {
        let mut s = Smoother::new(Mover::default(), true);
        s.points = pts(&[(1.0, 1.0), (2.0, 1.0), (3.0, 1.0), (4.0, 1.0), (5.0, 1.0)]);
        s.tail = tail;
        s.settled = settled;
        s
    }

    /// `IsSmoothingDone` (0x00A4C4A0): the far-goal byte (+0x8C) set answers true at once (0x00A4C4B9 JNZ 0x00A4C503),
    /// whatever W.30 and W.3C are.
    #[test]
    fn is_smoothing_done_answers_true_for_the_far_goal_byte_whatever_the_window() {
        assert!(window(0, 0).is_smoothing_done(true));
        assert!(window(4, 0).is_smoothing_done(true));
        assert!(window(0, 4).is_smoothing_done(true));
        assert!(!window(0, 0).is_smoothing_done(false));
    }

    /// `IsSmoothingDone` (0x00A4C4A0): with the byte clear, W.30 and W.3C both at or past the last point (n - 1) settle
    /// the path (0x00A4C4DA, 0x00A4C4FE: `CMP [W], n - 1; JL` false).
    #[test]
    fn is_smoothing_done_answers_true_when_both_the_window_and_the_corner_pass_are_at_the_last_point() {
        assert!(window(4, 4).is_smoothing_done(false));
        assert!(window(5, 6).is_smoothing_done(false));
    }

    /// `IsSmoothingDone` (0x00A4C4A0): W.30 short of the last point is not settled, W.3C at it notwithstanding
    /// (0x00A4C4DD JL 0x00A4C50A).
    #[test]
    fn is_smoothing_done_answers_false_while_the_window_start_is_short_of_the_last_point() {
        assert!(!window(3, 4).is_smoothing_done(false));
        assert!(!window(0, 4).is_smoothing_done(false));
    }

    /// `IsSmoothingDone` (0x00A4C4A0): W.3C short of the last point is not settled, W.30 at it notwithstanding
    /// (0x00A4C501 JL 0x00A4C50A).
    #[test]
    fn is_smoothing_done_answers_false_while_the_corner_pass_is_short_of_the_last_point() {
        assert!(!window(4, 3).is_smoothing_done(false));
        assert!(!window(4, 0).is_smoothing_done(false));
    }

    /// `IsSmoothingDone` (0x00A4C4A0): an empty point vector (begin null, 0x00A4C4C0 JZ with EAX 0) has the last index -1
    /// under a signed compare, so W.30 and W.3C at 0 settle it.
    #[test]
    fn is_smoothing_done_takes_an_empty_paths_last_index_as_minus_one() {
        let s = Smoother::new(Mover::default(), true);
        assert!(s.points.is_empty());
        assert!(s.is_smoothing_done(false));
    }

    fn flat(x: f32, y: f32) -> Vec3 {
        Vec3::new(x, y, 0.0)
    }

    /// 0x00A4BF00: equal legs give the diagonal dx * sqrt(2) (0x00A4BF97), the float sqrt of 2.0 at 0x00AE7108.
    #[test]
    fn distance_2d_takes_the_diagonal_for_equal_legs() {
        assert_eq!(
            distance_2d(flat(0.0, 0.0), flat(3.0, 3.0)),
            3.0 * std::f32::consts::SQRT_2
        );
        assert_eq!(
            distance_2d(flat(1.0, 2.0), flat(-2.0, 5.0)),
            3.0 * std::f32::consts::SQRT_2
        );
    }

    /// 0x00A4BF00: a y leg within the tolerance (0x00AE09B0) over or under the x leg still takes the diagonal of the x leg.
    #[test]
    fn distance_2d_takes_the_diagonal_for_legs_within_the_tolerance() {
        let half = (DISTANCE_2D_TOLERANCE / 2.0) as f32;
        assert_eq!(
            distance_2d(flat(0.0, 0.0), flat(1.0, 1.0 + half)),
            std::f32::consts::SQRT_2
        );
        assert_eq!(
            distance_2d(flat(0.0, 0.0), flat(1.0, 1.0 - half)),
            std::f32::consts::SQRT_2
        );
    }

    /// 0x00A4BF00: legs farther apart than the tolerance, both nonzero, take the square root of the squares' sum.
    #[test]
    fn distance_2d_takes_the_root_of_the_squares_for_unequal_legs() {
        assert_eq!(distance_2d(flat(0.0, 0.0), flat(3.0, 4.0)), 5.0);
        let (dx, dy) = (1.0_f32, 1.000_01_f32);
        let d = distance_2d(flat(0.0, 0.0), flat(dx, dy));
        assert_eq!(d, (dx * dx + dy * dy).sqrt());
        assert_ne!(d, dx * std::f32::consts::SQRT_2);
    }

    /// 0x00A4BF00: an x leg within the tolerance of nothing gives the y leg exactly (0x00A4BFA9-0x00A4BFCA).
    #[test]
    fn distance_2d_gives_the_y_leg_when_the_x_leg_is_nothing() {
        let tiny = (DISTANCE_2D_TOLERANCE / 2.0) as f32;
        assert_eq!(distance_2d(flat(0.0, 0.0), flat(tiny, 0.001)), 0.001);
        assert_eq!(distance_2d(flat(2.0, 9.0), flat(2.0, 1.0)), 8.0);
    }

    /// 0x00A4BF00: a y leg within the tolerance of nothing gives the x leg exactly (0x00A4BFCD-0x00A4BFEE).
    #[test]
    fn distance_2d_gives_the_x_leg_when_the_y_leg_is_nothing() {
        let tiny = (DISTANCE_2D_TOLERANCE / 2.0) as f32;
        assert_eq!(distance_2d(flat(0.0, 0.0), flat(0.001, tiny)), 0.001);
        assert_eq!(distance_2d(flat(9.0, 2.0), flat(1.0, 2.0)), 8.0);
    }

    /// 0x00A4BF00: one point in x and y is no distance, whatever the heights.
    #[test]
    fn distance_2d_of_a_point_to_itself_is_zero() {
        assert_eq!(distance_2d(Vec3::new(4.0, 5.0, 1.0), Vec3::new(4.0, 5.0, -3.0)), 0.0);
    }

    /// 0x00A4BF00 reads x and y only and takes the legs' sizes (FABS at 0x00A4BF3F, 0x00A4BF5B): heights change nothing
    /// and the points' order does not matter.
    #[test]
    fn distance_2d_ignores_heights_and_the_points_order() {
        let (a, b) = (Vec3::new(1.0, 2.0, 0.0), Vec3::new(4.0, 6.0, 0.0));
        let (a_high, b_low) = (Vec3::new(1.0, 2.0, 30.0), Vec3::new(4.0, 6.0, -12.0));
        assert_eq!(distance_2d(a_high, b_low), distance_2d(a, b));
        assert_eq!(distance_2d(b, a), distance_2d(a, b));
        assert_eq!(distance_2d(a, b), 5.0);
    }

    /// 0x00A4C090 with the x leg the longer: (dx - dy) + dy * sqrt(2) (0x00A4C10A-0x00A4C114).
    #[test]
    fn octile_with_the_x_leg_longer_is_the_difference_and_the_y_leg_at_sqrt_2() {
        assert_eq!(
            octile(flat(0.0, 0.0), flat(5.0, 2.0)),
            3.0 + 2.0 * std::f32::consts::SQRT_2
        );
        assert_eq!(octile(flat(1.0, 1.0), flat(-6.0, 0.0)), 6.0 + std::f32::consts::SQRT_2);
    }

    /// 0x00A4C090 with the y leg the longer: (dy - dx) + dx * sqrt(2) (0x00A4C122-0x00A4C12C).
    #[test]
    fn octile_with_the_y_leg_longer_is_the_difference_and_the_x_leg_at_sqrt_2() {
        assert_eq!(
            octile(flat(0.0, 0.0), flat(2.0, 5.0)),
            3.0 + 2.0 * std::f32::consts::SQRT_2
        );
        assert_eq!(octile(flat(1.0, 1.0), flat(0.0, -6.0)), 6.0 + std::f32::consts::SQRT_2);
    }

    /// 0x00A4C090: equal legs are the pure diagonal dx * sqrt(2).
    #[test]
    fn octile_of_equal_legs_is_the_diagonal() {
        assert_eq!(octile(flat(0.0, 0.0), flat(4.0, 4.0)), 4.0 * std::f32::consts::SQRT_2);
        assert_eq!(octile(flat(0.0, 0.0), flat(-4.0, 4.0)), 4.0 * std::f32::consts::SQRT_2);
    }

    /// 0x00A4C090: a straight move along one axis is that leg exactly.
    #[test]
    fn octile_of_a_straight_move_is_its_leg() {
        assert_eq!(octile(flat(2.0, 3.0), flat(9.0, 3.0)), 7.0);
        assert_eq!(octile(flat(2.0, 3.0), flat(2.0, -4.0)), 7.0);
        assert_eq!(octile(flat(2.0, 3.0), flat(2.0, 3.0)), 0.0);
    }

    /// 0x00A4C090 reads x and y only (0x00A4C0C3-0x00A4C0E0): heights change nothing.
    #[test]
    fn octile_ignores_heights() {
        let (a_high, b_low) = (Vec3::new(1.0, 2.0, 20.0), Vec3::new(6.0, 4.0, -20.0));
        assert_eq!(octile(a_high, b_low), 3.0 + 2.0 * std::f32::consts::SQRT_2);
    }

    /// 0x00A4C090 takes each leg's size (FABS at 0x00A4C0CF and 0x00A4C0EB): the points' order and the legs' signs
    /// change nothing.
    #[test]
    fn octile_ignores_the_points_order_and_the_legs_signs() {
        let expected = 3.0 + 2.0 * std::f32::consts::SQRT_2;
        assert_eq!(octile(flat(1.0, 2.0), flat(6.0, 4.0)), expected);
        assert_eq!(octile(flat(6.0, 4.0), flat(1.0, 2.0)), expected);
        assert_eq!(octile(flat(1.0, 4.0), flat(6.0, 2.0)), expected);
        assert_eq!(octile(flat(6.0, 2.0), flat(1.0, 4.0)), expected);
    }

    /// 0x00A4C020: points 5 apart (3, 4) are farther than 4.9.
    #[test]
    fn far_answers_true_for_points_more_than_the_radius_apart() {
        assert!(far(flat(0.0, 0.0), flat(3.0, 4.0), 4.9));
        assert!(far(flat(1.0, 1.0), flat(1.0, 3.0), 1.0));
    }

    /// 0x00A4C020: points 5 apart are not farther than 5.1.
    #[test]
    fn far_answers_false_for_points_less_than_the_radius_apart() {
        assert!(!far(flat(0.0, 0.0), flat(3.0, 4.0), 5.1));
        assert!(!far(flat(1.0, 1.0), flat(1.5, 1.0), 1.0));
    }

    /// 0x00A4C020: exactly the radius apart is not farther (TEST AH, 0x5 / JP at 0x00A4C07C); with a radius of 0 a point is
    /// not farther than itself, but any other point is.
    #[test]
    fn far_answers_false_at_exactly_the_radius() {
        assert!(!far(flat(0.0, 0.0), flat(3.0, 4.0), 5.0));
        assert!(!far(flat(2.0, 2.0), flat(2.0, 2.0), 0.0));
        assert!(far(flat(2.0, 2.0), flat(2.5, 2.0), 0.0));
    }

    /// 0x00A4C020 reads x and y only: heights change nothing, and the points' order does not matter.
    #[test]
    fn far_ignores_heights_and_the_points_order() {
        let (a, b) = (Vec3::new(0.0, 0.0, 0.0), Vec3::new(3.0, 4.0, 0.0));
        let (a_high, b_low) = (Vec3::new(0.0, 0.0, 50.0), Vec3::new(3.0, 4.0, -50.0));
        assert!(!far(a_high, b_low, 5.0));
        assert!(!far(b, a, 5.0));
        assert!(far(b_low, a_high, 4.9));
    }

    /// 0x00A4C020 squares the radius (FMUL ST0 at 0x00A4C076): a negative radius answers as its size.
    #[test]
    fn far_takes_a_negative_radius_as_its_size() {
        assert!(!far(flat(0.0, 0.0), flat(3.0, 4.0), -5.1));
        assert!(far(flat(0.0, 0.0), flat(3.0, 4.0), -4.9));
    }

    /// 0x00A4BB00: the squares of the sides a-b and b-c (5 + 5) under the square of a-c (16): obtuse.
    #[test]
    fn is_obtuse_turn_answers_true_for_an_obtuse_turn() {
        let p = pts(&[(0.0, 0.0), (2.0, 1.0), (4.0, 0.0)]);
        assert!(is_obtuse_turn(p[0], p[1], p[2]));
    }

    /// 0x00A4BB00: the sides' squares (13 + 13) over the square of a-c (16): acute, false.
    #[test]
    fn is_obtuse_turn_answers_false_for_an_acute_turn() {
        let p = pts(&[(0.0, 0.0), (2.0, 3.0), (4.0, 0.0)]);
        assert!(!is_obtuse_turn(p[0], p[1], p[2]));
    }

    /// 0x00A4BB00: a right angle (2 + 2 against 4) is not obtuse: equality goes to 0 (TEST AH, 0x41 at 0x00A4BB6E).
    #[test]
    fn is_obtuse_turn_answers_false_for_a_right_angle() {
        let p = pts(&[(0.0, 0.0), (1.0, 1.0), (2.0, 0.0)]);
        assert!(!is_obtuse_turn(p[0], p[1], p[2]));
    }

    /// 0x00A4BB00 reads x and y only: heights that would make the turn obtuse in 3D leave an acute turn acute, and an
    /// obtuse one stays obtuse whatever the heights.
    #[test]
    fn is_obtuse_turn_ignores_the_points_heights() {
        let (a, b, c) = (
            Vec3::new(0.0, 0.0, -10.0),
            Vec3::new(2.0, 3.0, 0.0),
            Vec3::new(4.0, 0.0, 10.0),
        );
        assert!(!is_obtuse_turn(a, b, c));
        let (a, b, c) = (
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::new(2.0, 1.0, -7.0),
            Vec3::new(4.0, 0.0, 3.0),
        );
        assert!(is_obtuse_turn(a, b, c));
    }

    /// 0x00A4BB00 is symmetric in its outer points: swapping a and c gives the same answer, on a lopsided turn too.
    #[test]
    fn is_obtuse_turn_is_symmetric_in_its_outer_points() {
        for list in [
            [(0.0, 0.0), (1.0, 0.5), (5.0, 0.0)],
            [(0.0, 0.0), (1.0, 3.0), (5.0, 0.0)],
            [(0.0, 0.0), (1.0, 1.0), (2.0, 0.0)],
        ] {
            let p = pts(&list);
            assert_eq!(
                is_obtuse_turn(p[0], p[1], p[2]),
                is_obtuse_turn(p[2], p[1], p[0]),
                "{list:?}"
            );
        }
        let p = pts(&[(0.0, 0.0), (1.0, 0.5), (5.0, 0.0)]);
        assert!(is_obtuse_turn(p[2], p[1], p[0]));
    }

    /// The corner pass (0x00A4C930) leaves an obtuse corner whose cut is blocked as it is (TEST AL,AL / JNZ at 0x00A4CC46
    /// past the setback points): its edges, 3 and about 2.7 long, are over the setback's least and would else be set back.
    #[test]
    fn a_corner_pass_leaves_an_obtuse_corner_with_a_blocked_cut_untouched() {
        // The cut runs from the midpoint (4, 1) to the midpoint (9.5, 2); one kind 8 cell on it at x 7 to 7.5, y 1.5 to 2.
        let mut g = open(40);
        g.set_kind(3, 14, 8);
        let mover = Mover {
            size: 0.25,
            class: 0,
            budget: None,
        };
        let mut s = Smoother::new(mover, true);
        s.points = pts(&[(1.0, 1.0), (7.0, 1.0), (12.0, 3.0)]);
        let (a2, b, c2) = (Vec3::new(4.0, 1.0, 0.0), s.points[1], Vec3::new(9.5, 2.0, 0.0));
        assert!(!g.direct(a2.xy(), c2.xy(), mover));
        assert!(is_obtuse_turn(a2, b, c2));
        let before = s.points.clone();
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (0, false));
        assert_eq!(s.points, before);
    }

    /// A smoother with W.30 `tail`, W.3C `settled` and the follower's waypoint W.44 `base`, taken through `follow`.
    fn corner(tail: i64, settled: i64, base: usize) -> Smoother {
        let mut s = window(tail, settled);
        s.follow(base);
        s
    }

    /// 0x00A4C58D `CMP ECX, 0x2; JG`: W.30 more than WINDOW_LEAD past W.44 can pass, however long the path.
    #[test]
    fn can_corner_pass_answers_true_when_the_window_leads_the_follower_by_more_than_two() {
        assert!(corner(WINDOW_LEAD + 1, 0, 0).can_corner_pass());
        let mut s = small_mover();
        s.points = (0..20).map(|i| Vec3::new(i as f32, 1.0, 0.0)).collect();
        s.tail = 5;
        s.follow(2);
        assert!(s.can_corner_pass());
    }

    /// A lead of exactly WINDOW_LEAD falls through to the last-point test (0x00A4C590), which fails short of the end.
    #[test]
    fn can_corner_pass_answers_false_for_a_lead_of_exactly_two_short_of_the_last_point() {
        assert!(!corner(WINDOW_LEAD, 0, 0).can_corner_pass());
    }

    /// 0x00A4C5BE `CMP ESI, EAX; JGE`: W.30 at or past count - 1 can pass; one short of it cannot.
    #[test]
    fn can_corner_pass_with_a_short_lead_answers_true_only_at_or_past_the_last_point() {
        // Five points: the last is 4.
        assert!(corner(4, 0, 3).can_corner_pass());
        assert!(corner(6, 0, 5).can_corner_pass());
        assert!(!corner(3, 0, 2).can_corner_pass());
        assert!(!corner(3, 0, 1).can_corner_pass());
    }

    /// 0x00A4C5A2: an empty path counts 0 points, its last index -1.
    #[test]
    fn can_corner_pass_of_an_empty_path_answers_true_from_minus_one() {
        let mut s = small_mover();
        assert!(s.can_corner_pass());
        s.tail = -1;
        assert!(s.can_corner_pass());
        s.tail = -2;
        assert!(!s.can_corner_pass());
    }

    /// A window at or behind the follower is decided by the last-point test alone.
    #[test]
    fn can_corner_pass_with_the_window_behind_the_follower_takes_the_last_point_test() {
        assert!(!corner(1, 0, 3).can_corner_pass());
        assert!(!corner(2, 0, 2).can_corner_pass());
        assert!(corner(4, 0, 6).can_corner_pass());
    }

    /// The driver (0x00A4E1B0) slides the window where CanCornerPass answers false, unless the far-goal byte skips it.
    #[test]
    fn the_driver_slides_the_window_where_can_corner_pass_answers_false_unless_far() {
        let g = open(30);
        let line = pts(&[(1.0, 1.0), (2.0, 1.0), (3.0, 1.0), (4.0, 1.0), (5.0, 1.0)]);
        let mut s = small_mover();
        s.points = line.clone();
        assert!(!s.can_corner_pass());
        // SlideWindow collapses the straight line 0..=4 to its ends: the window's start is then the last point.
        assert!(!s.step(&g, 0, false, false));
        assert_eq!(s.points, pts(&[(1.0, 1.0), (5.0, 1.0)]));
        assert_eq!(s.tail, 1);
        // Far: no slide; an even slice of an unfinished path runs a leg.
        let mut s = small_mover();
        s.points = line.clone();
        assert!(s.step(&g, 0, false, true));
        assert_eq!((s.points.clone(), s.tail), (line.clone(), 0));
        // CanCornerPass true: no slide either.
        let mut s = small_mover();
        s.points = line.clone();
        s.tail = WINDOW_LEAD + 1;
        assert!(s.step(&g, 0, false, false));
        assert_eq!(s.points, line);
    }

    /// Points on the line y = 1 at the given x: a corner whose neighbours are no more than SMOOTH_SIZE apart is
    /// straight and removed, one whose neighbours are farther apart is left (CutCorner 0x00A4CAD5).
    fn on_line(xs: &[f32]) -> Vec<Vec3> {
        xs.iter().map(|&x| Vec3::new(x, 1.0, 0.0)).collect()
    }

    /// `count` points on y = 1 1.5 m apart from x = 1: no corner of them is cut (neighbours 3 m apart).
    fn spaced(count: usize) -> Vec<f32> {
        (0..count).map(|i| 1.0 + 1.5 * i as f32).collect()
    }

    /// 0x00A4D062 to 0x00A4D084: the window ends at the tail, so a removable corner at or past it is not cut.
    #[test]
    fn cut_corners_in_window_stops_at_the_tail() {
        let g = open(40);
        let xs: Vec<f32> = (0..8).map(|i| 1.0 + i as f32).collect();
        let mut s = small_mover();
        s.points = on_line(&xs);
        s.tail = 3;
        s.corner_window(&g);
        // Only corner 1 (end 3, so i < 2) goes; 2 onward are kept though each is removable.
        let mut want = xs.clone();
        want.remove(1);
        assert_eq!(s.points, on_line(&want));
    }

    /// 0x00A4D090 to 0x00A4D099: more than 10 points from W.44 to the end caps the end at W.44 + 11, so corner 10 is
    /// not cut and corner 9 is.
    #[test]
    fn cut_corners_in_window_caps_the_window_eleven_past_the_follower() {
        let g = open(40);
        for (removable, cut) in [(10, false), (9, true)] {
            // 20 points 1.5 m apart, but the one at `removable` halfway between its neighbours, 2 m apart.
            let mut xs = spaced(20);
            for x in xs.iter_mut().skip(removable + 1) {
                *x -= 1.0;
            }
            xs[removable] = xs[removable - 1] + 1.0;
            let mut s = small_mover();
            s.points = on_line(&xs);
            s.tail = 19;
            s.corner_window(&g);
            let mut want = xs.clone();
            if cut {
                want.remove(removable);
            }
            assert_eq!(s.points, on_line(&want), "corner {removable}");
        }
    }

    /// 0x00A4D0A1 to 0x00A4D0D0: the first corner cut is W.44 + 1, on its own neighbours: corners at or before W.44 stay.
    #[test]
    fn cut_corners_in_window_starts_one_past_the_follower() {
        let g = open(40);
        let xs: Vec<f32> = (0..8).map(|i| 1.0 + i as f32).collect();
        let mut s = small_mover();
        s.points = on_line(&xs);
        s.tail = 7;
        s.follow(3);
        s.corner_window(&g);
        assert_eq!(s.points[..4], on_line(&xs[..4])[..]);
        assert!(!s.points.contains(&on_line(&[xs[4]])[0]));
    }

    /// 0x00A4D0DD and 0x00A4D0F7: past a corner cut to both midpoints the index moves on by the 2 added and 1, so the
    /// inserted midpoint and the corner after it are not cut in this pass.
    #[test]
    fn cut_corners_in_window_steps_past_inserted_points() {
        let g = open(40);
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (7.0, 1.0), (7.0, 7.0), (13.0, 7.0)]);
        s.tail = 4;
        s.corner_window(&g);
        assert_eq!(
            s.points,
            pts(&[(1.0, 1.0), (4.0, 1.0), (7.0, 4.0), (7.0, 7.0), (13.0, 7.0)])
        );
    }

    /// 0x00A4D0F7: a removed corner's index still moves on by one, so the point that slid into its place is not cut in
    /// this pass, and the one after it is.
    #[test]
    fn cut_corners_in_window_steps_past_the_point_after_a_removed_corner() {
        let g = open(40);
        // Points 1 m apart: every corner is removable.
        let xs: Vec<f32> = (0..8).map(|i| 1.0 + i as f32).collect();
        let mut s = small_mover();
        s.points = on_line(&xs);
        s.tail = 7;
        s.follow(3);
        s.corner_window(&g);
        // Corner 4 goes; 5 slides into index 4 and is kept; 6, then at index 5, goes; the end is then 6.
        assert_eq!(s.points, on_line(&[xs[0], xs[1], xs[2], xs[3], xs[5], xs[7]]));
    }

    /// 0x00A4D0EA to 0x00A4D0F5: removals pull the window's end back to the point count, so the pass ends on the
    /// shortened path, never past it.
    #[test]
    fn cut_corners_in_window_pulls_the_end_back_to_the_point_count() {
        let g = open(40);
        let xs: Vec<f32> = (0..6).map(|i| 1.0 + i as f32).collect();
        let mut s = small_mover();
        s.points = on_line(&xs);
        // The tail at the point count: the end is 6, then 5 and 4 as corners 1 and 2 go.
        s.tail = 6;
        s.corner_window(&g);
        assert_eq!(s.points, on_line(&[xs[0], xs[2], xs[4], xs[5]]));
    }

    /// 0x00A4D0E3 and CornerPass 0x00A4D1B3: a window with nothing cut or removed sums to 0, which settles: W.3C moves on 5
    /// (to the tail at most) and the iteration count resets; a window with a change counts an iteration instead.
    #[test]
    fn cut_corners_in_window_answers_zero_with_nothing_changed() {
        let g = open(40);
        let mut s = small_mover();
        s.points = on_line(&spaced(10));
        s.tail = 9;
        s.iterations = 3;
        s.corner_window(&g);
        assert_eq!((s.settled, s.iterations), (5, 0));
        let xs: Vec<f32> = (0..10).map(|i| 1.0 + i as f32).collect();
        let mut s = small_mover();
        s.points = on_line(&xs);
        s.tail = 9;
        s.iterations = 3;
        s.corner_window(&g);
        assert_eq!((s.settled, s.iterations), (0, 4));
    }

    /// 0x00A4D0AC `JGE`: a window of fewer than three points from W.44 to its end cuts nothing and answers 0.
    #[test]
    fn cut_corners_in_window_of_under_three_points_cuts_nothing() {
        let g = open(40);
        let xs: Vec<f32> = (0..6).map(|i| 1.0 + i as f32).collect();
        let mut s = small_mover();
        s.points = on_line(&xs);
        s.tail = 2;
        s.corner_window(&g);
        assert_eq!(s.points, on_line(&xs));
        assert_eq!((s.settled, s.iterations), (2, 0));
    }

    /// `count` points on y = 1 1 m apart from x = 1: every corner of them is removable (neighbours 2 m apart).
    fn packed(count: usize) -> Vec<f32> {
        (0..count).map(|i| 1.0 + i as f32).collect()
    }

    /// CornerPass 0x00A4D13A: the tolerance is CORNER (the float 1.5 at 0x00B5931C): edges of exactly twice it are not
    /// cut at their midpoints (the corner goes whole); edges longer are.
    #[test]
    fn corner_pass_cuts_with_the_corner_tolerance() {
        let g = open(40);
        let edge = 2.0 * CORNER;
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (1.0 + edge, 1.0), (1.0 + edge, 1.0 + edge)]);
        s.tail = 3;
        s.corner_window(&g);
        assert_eq!(s.points, pts(&[(1.0, 1.0), (1.0 + edge, 1.0 + edge)]));
        let edge = 2.0 * CORNER + 0.5;
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (1.0 + edge, 1.0), (1.0 + edge, 1.0 + edge)]);
        s.tail = 3;
        s.corner_window(&g);
        let half = edge / 2.0;
        assert_eq!(
            s.points,
            pts(&[
                (1.0, 1.0),
                (1.0 + half, 1.0),
                (1.0 + edge, 1.0 + half),
                (1.0 + edge, 1.0 + edge)
            ])
        );
    }

    /// CornerPass 0x00A4D154: each pass counts an iteration in W.40.
    #[test]
    fn corner_pass_counts_an_iteration() {
        let g = open(40);
        let mut s = small_mover();
        s.points = on_line(&packed(8));
        s.tail = 7;
        s.iterations = 2;
        s.corner_window(&g);
        assert_eq!(s.iterations, 3);
    }

    /// CornerPass 0x00A4D181 to 0x00A4D1B0: the tail and the run's end shift by the change in the point count and so
    /// stay on their points.
    #[test]
    fn corner_pass_shifts_the_tail_and_the_run_end_by_the_points_removed() {
        let g = open(40);
        let xs = packed(8);
        let mut s = small_mover();
        s.points = on_line(&xs);
        s.tail = 7;
        s.run_end = 7;
        s.follow(3);
        s.corner_window(&g);
        // Corners 4 and 6 go (cut_corners_in_window_steps_past_the_point_after_a_removed_corner).
        assert_eq!((s.tail, s.run_end), (5, 5));
        assert_eq!(s.points[5], on_line(&[xs[7]])[0]);
    }

    /// CornerPass 0x00A4D1B8 and 0x00A4D1C0 to 0x00A4D1D0: a window that answered 0 settles: W.3C on by 5, W.40 back
    /// to 0.
    #[test]
    fn corner_pass_settles_a_window_with_nothing_changed() {
        let g = open(40);
        let mut s = small_mover();
        s.points = on_line(&spaced(10));
        s.tail = 9;
        s.settled = 1;
        s.iterations = 7;
        s.corner_window(&g);
        assert_eq!((s.settled, s.iterations), (6, 0));
    }

    /// CornerPass 0x00A4D1BA `CMP [ESI+0x40], 0xa; JLE`: a pass that changed something settles once W.40 is over 10
    /// (the 11th), not at 10.
    #[test]
    fn corner_pass_settles_a_changing_window_on_its_eleventh_iteration() {
        let g = open(40);
        for (before, settles) in [(9, false), (10, true)] {
            let mut s = small_mover();
            s.points = on_line(&packed(20));
            s.tail = 19;
            s.iterations = before;
            s.corner_window(&g);
            // Corners 1, 3, ..., 17 go: 9 removed, the tail 10.
            assert_eq!(s.tail, 10);
            if settles {
                assert_eq!((s.settled, s.iterations), (5, 0));
            } else {
                assert_eq!((s.settled, s.iterations), (0, 10));
            }
        }
    }

    /// CornerPass 0x00A4D1C7 to 0x00A4D1CD: settling moves W.3C on by 5 but no further than the tail as shifted by the
    /// pass.
    #[test]
    fn corner_pass_settles_no_further_than_the_shifted_tail() {
        let g = open(40);
        // Nothing changed: the tail 9 holds W.3C at 9, not 11.
        let mut s = small_mover();
        s.points = on_line(&spaced(10));
        s.tail = 9;
        s.settled = 6;
        s.corner_window(&g);
        assert_eq!(s.settled, 9);
        // Changed on the 11th iteration: the tail 19 shifts to 10, which holds W.3C at 10, not 13.
        let mut s = small_mover();
        s.points = on_line(&packed(20));
        s.tail = 19;
        s.settled = 8;
        s.iterations = 10;
        s.corner_window(&g);
        assert_eq!((s.tail, s.settled), (10, 10));
    }

    /// CornerPass 0x00A4D1BE: a pass that changed something with W.40 at 10 or under leaves W.3C.
    #[test]
    fn corner_pass_leaves_the_corner_mark_while_the_window_changes() {
        let g = open(40);
        let mut s = small_mover();
        s.points = on_line(&packed(8));
        s.tail = 7;
        s.settled = 2;
        s.corner_window(&g);
        assert_eq!((s.settled, s.iterations), (2, 1));
    }

    /// CornerPass 0x00A4D1DA answers 3: the driver's step on an odd slice with the corner pass unsettled is a pass, with
    /// or without a change.
    #[test]
    fn corner_pass_is_always_a_pass() {
        let g = open(40);
        for xs in [packed(8), spaced(8)] {
            let mut s = small_mover();
            s.points = on_line(&xs);
            s.tail = 7;
            assert!(s.can_corner_pass());
            assert!(!s.corner_settled());
            assert!(!s.step(&g, 1, false, false));
            assert!(s.iterations == 1 || s.settled == 5);
        }
    }

    /// A straight line of `count` points a quarter metre apart from (1, 1): any 11 of them span 2.5 m, under twice
    /// SMOOTH_SIZE, so a Collapse of them re-spaces nothing.
    fn quarter_line(count: usize) -> Vec<Vec3> {
        (0..count).map(|i| Vec3::new(1.0 + 0.25 * i as f32, 1.0, 0.0)).collect()
    }

    /// 0x00A4CE6D to 0x00A4CE75: with the last point past tail + 10, SmoothWindow smooths the tail through tail + 10
    /// only; the points after that are left as they were.
    #[test]
    fn smooth_window_stops_ten_points_past_the_tail_on_a_longer_path() {
        let g = open(40);
        let line = quarter_line(20);
        let mut s = small_mover();
        s.points = line.clone();
        assert!(!s.can_corner_pass());
        assert!(!s.step(&g, 0, false, false));
        // 0..=10 collapses to its ends: 9 points go, and 11..=19 follow point 10 untouched.
        let mut want = vec![line[0]];
        want.extend_from_slice(&line[10..]);
        assert_eq!(s.points, want);
    }

    /// 0x00A4CE77 to 0x00A4CE93: with the last point at or before tail + 10, SmoothWindow smooths through the last point.
    #[test]
    fn smooth_window_runs_to_the_last_point_within_ten_of_the_tail() {
        let g = open(40);
        // The last point is exactly tail + 10, and one short of it.
        for count in [11, 6] {
            let line = quarter_line(count);
            let mut s = small_mover();
            s.points = line.clone();
            assert!(!s.step(&g, 0, false, false));
            assert_eq!(s.points, vec![line[0], line[count - 1]]);
            assert_eq!(s.tail, 1);
        }
    }

    /// 0x00A4CEA9 to 0x00A4CEB3: the tail and the run's end both become the window's end less what Smooth removed.
    #[test]
    fn smooth_window_sets_the_tail_and_the_run_end_to_the_end_less_the_removed_points() {
        let g = open(40);
        let mut s = small_mover();
        s.points = quarter_line(20);
        // A tail at the follower's waypoint (lead 0) and short of the last point: the window slides.
        s.tail = 3;
        s.run_end = 7;
        s.follow(3);
        let mut probe = s.clone();
        let removed = probe.smooth(&g, 3, 3 + 10);
        assert_eq!(removed, 9);
        assert!(!s.step(&g, 0, false, false));
        assert_eq!((s.tail, s.run_end), (3 + 10 - removed, 3 + 10 - removed));
    }

    /// 0x00A4CEAE to 0x00A4CEC8: the corner pass's W.3C is pulled back to the new tail when past it, else kept.
    #[test]
    fn smooth_window_pulls_the_corner_mark_back_to_the_new_tail_only_when_past_it() {
        let g = open(40);
        let mut s = small_mover();
        s.points = quarter_line(20);
        s.settled = 15;
        assert!(!s.step(&g, 0, false, false));
        assert_eq!((s.tail, s.settled), (1, 1));
        let mut s = small_mover();
        s.points = quarter_line(20);
        s.settled = 0;
        assert!(!s.step(&g, 0, false, false));
        assert_eq!((s.tail, s.settled), (1, 0));
        // At the new tail exactly it is kept (JGE).
        let mut s = small_mover();
        s.points = quarter_line(20);
        s.settled = 1;
        assert!(!s.step(&g, 0, false, false));
        assert_eq!(s.settled, 1);
    }

    /// 0x00A4CEBE and 0x00A4CECD: SmoothWindow answers 3 whatever it did, so the driver's step is a pass, not a leg,
    /// on an even slice of an unfinished path, on an odd slice and for a done path, and with nothing to collapse.
    #[test]
    fn smooth_window_is_always_a_pass() {
        let g = open(40);
        for (slice, done) in [(0, false), (1, false), (0, true), (1, true)] {
            let mut s = small_mover();
            s.points = quarter_line(20);
            assert!(!s.step(&g, slice, done, false));
        }
        // Two points: Smooth has nothing to do, and it is a pass still.
        let mut s = small_mover();
        s.points = quarter_line(3);
        s.points.remove(1);
        assert!(!s.can_corner_pass());
        let before = s.points.clone();
        assert!(!s.step(&g, 0, false, false));
        assert_eq!((s.points.clone(), s.tail), (before, 1));
    }

    /// 0x00A4BA70: W.3C six points past W.44 (`CMP EDX, 5; JG` at 0x00A4BA7C) settles the corner pass, W.30 elsewhere.
    #[test]
    fn corner_settled_answers_true_when_the_corner_pass_is_six_points_past_the_follower() {
        assert!(corner(0, CORNER_LEAD + 1, 0).corner_settled());
        assert!(corner(1, 3 + CORNER_LEAD + 1, 3).corner_settled());
    }

    /// 0x00A4BA70: exactly five points past W.44 is not enough (strictly greater than 5), W.3C off W.30.
    #[test]
    fn corner_settled_answers_false_when_the_corner_pass_is_exactly_five_points_past_the_follower() {
        assert!(!corner(0, CORNER_LEAD, 0).corner_settled());
        assert!(!corner(1, 3 + CORNER_LEAD, 3).corner_settled());
    }

    /// 0x00A4BA70: within five points of W.44, W.3C at the window's start W.30 settles it (0x00A4BA84 JZ).
    #[test]
    fn corner_settled_answers_true_when_the_corner_pass_is_at_the_window_start() {
        assert!(corner(2, 2, 0).corner_settled());
        assert!(corner(4, 4, 3).corner_settled());
    }

    /// 0x00A4BA70: within five points of W.44 and off W.30, the corner pass is not settled (0x00A4BA86 XOR EAX).
    #[test]
    fn corner_settled_answers_false_near_the_follower_and_off_the_window_start() {
        assert!(!corner(4, 2, 0).corner_settled());
        assert!(!corner(0, 3, 1).corner_settled());
    }

    /// 0x00A4BA70: W.3C - W.44 is a signed difference: W.3C behind the follower is not past it.
    #[test]
    fn corner_settled_answers_false_when_the_corner_pass_is_behind_the_follower() {
        assert!(!corner(4, 1, 3).corner_settled());
        assert!(!corner(0, 2, 10).corner_settled());
    }

    /// A smoother whose driver step reaches CollapseTail (0x00A4C5E0): the follower at 0, the window's start `tail` more
    /// than WINDOW_LEAD past it (CanCornerPass 0x00A4C580 answers true) and W.3C `settled` with the corner pass settled
    /// (0x00A4BA70).
    fn at_tail(points: Vec<Vec3>, tail: i64, run_end: i64, settled: i64) -> Smoother {
        let mut s = small_mover();
        s.points = points;
        s.tail = tail;
        s.run_end = run_end;
        s.settled = settled;
        assert!(s.can_corner_pass());
        assert!(s.corner_settled());
        s
    }

    /// 0x00A4C5E5 to 0x00A4C5F4: CollapseTail collapses the points from W.30 through W.34, both kept; a done path's W.34
    /// is its last point (TailCollapsible 0x00A4CEE0), so the clear tail from point 3 to point 9 goes down to its ends.
    #[test]
    fn collapse_tail_collapses_the_points_from_the_tail_through_the_run_end() {
        let g = open(40);
        let line = quarter_line(10);
        let mut s = at_tail(line.clone(), 3, 3, 3);
        assert!(!s.step(&g, 1, true, false));
        let mut want = line[..=3].to_vec();
        want.push(line[9]);
        assert_eq!(s.points, want);
    }

    /// 0x00A4C5F9: W.34 moves back by Collapse's net count, so it still holds the run's end point; where re-spacing
    /// adds more than it removes the count is negative and W.34 moves on.
    #[test]
    fn collapse_tail_moves_the_run_end_back_by_the_net_count_removed() {
        let g = open(40);
        let line = quarter_line(10);
        let mut s = at_tail(line.clone(), 3, 3, 3);
        assert!(!s.step(&g, 1, true, false));
        assert_eq!(s.run_end, 9 - 5);
        assert_eq!(s.points[s.run_end as usize], line[9]);
        // A tail from (1.75, 1) to (12, 1): the ends more than twice SMOOTH_SIZE apart are re-spaced.
        let mut points = quarter_line(4);
        let end = Vec3::new(12.0, 1.0, 0.0);
        points.extend([Vec3::new(7.0, 1.2, 0.0), end]);
        let mut s = at_tail(points, 3, 3, 3);
        let r = s.clone().collapse(&g, 3, 5);
        assert!(r < 0);
        assert!(!s.step(&g, 1, true, false));
        assert_eq!(s.run_end, 5 - r);
        assert_eq!(s.points[s.run_end as usize], end);
    }

    /// 0x00A4C604: W.30 takes the new W.34, the collapsed range counted as smoothed.
    #[test]
    fn collapse_tail_sets_the_tail_to_the_new_run_end() {
        let g = open(40);
        let mut s = at_tail(quarter_line(10), 3, 3, 3);
        assert!(!s.step(&g, 1, true, false));
        assert_eq!((s.tail, s.run_end), (4, 4));
    }

    /// 0x00A4C602 to 0x00A4C615: W.3C past the new tail is pulled back to it; behind or at it, it is kept (JGE).
    #[test]
    fn collapse_tail_pulls_the_corner_mark_back_to_the_new_tail_only_when_past_it() {
        let g = open(40);
        // W.3C 8 is more than CORNER_LEAD past the follower, so the corner pass is settled; the new tail is 4.
        let mut s = at_tail(quarter_line(10), 3, 3, 8);
        assert!(!s.step(&g, 1, true, false));
        assert_eq!((s.tail, s.settled), (4, 4));
        let mut s = at_tail(quarter_line(10), 3, 3, 3);
        assert!(!s.step(&g, 1, true, false));
        assert_eq!((s.tail, s.settled), (4, 3));
        // W.3C exactly at the new tail: a 12-point line from tail 6 collapses to tail 7, and W.3C 7 stays.
        let mut s = at_tail(quarter_line(12), 6, 6, 7);
        assert!(!s.step(&g, 1, true, false));
        assert_eq!((s.tail, s.settled), (7, 7));
    }

    /// 0x00A4C60C and 0x00A4C618: CollapseTail answers 3 whatever Collapse did, so the driver's step is a pass: for a
    /// done path, on an odd slice of an unfinished one, and with a range under two steps that collapses nothing.
    #[test]
    fn collapse_tail_is_always_a_pass() {
        let g = open(40);
        let mut s = at_tail(quarter_line(10), 3, 3, 3);
        assert!(!s.step(&g, 1, true, false));
        let mut s = at_tail(quarter_line(10), 3, 3, 3);
        assert!(!s.step(&g, 0, true, false));
        // A done path whose tail is one short of the last point: Collapse of 4..=5 is under two steps.
        let line = quarter_line(6);
        let mut s = at_tail(line.clone(), 4, 4, 4);
        assert!(!s.step(&g, 1, true, false));
        assert_eq!(s.points, line);
        assert_eq!((s.tail, s.run_end), (5, 5));
    }

    /// TailCollapsible (0x00A4CEE0) of an unfinished path that bends leaves W.34 where it was, and CollapseTail collapses
    /// through it, not through the last point: the bend after it is kept.
    #[test]
    fn collapse_tail_of_an_unfinished_bending_tail_stops_at_the_run_end_it_was_given() {
        let g = open(40);
        let mut points = quarter_line(7);
        let after = pts(&[(2.5, 3.0), (1.0, 3.0), (1.0, 5.0)]);
        points.extend(after.iter().copied());
        let line = points.clone();
        let mut s = at_tail(points, 3, 6, 3);
        assert!(!s.step(&g, 1, false, false));
        let mut want = line[..=3].to_vec();
        want.push(line[6]);
        want.extend(after);
        assert_eq!(s.points, want);
        assert_eq!((s.tail, s.run_end, s.settled), (4, 4, 3));
    }

    /// A path no walker follows (`is_settled_unfollowed`) with its window at the end and W.3C short of the last point is
    /// settled exactly where 0x00A4BA70 is: W.3C six past W.44, not five.
    #[test]
    fn an_unfollowed_path_with_its_window_at_the_end_settles_by_the_corner_settled_test() {
        let ten: Vec<(f32, f32)> = (0..10).map(|i| (1.0 + i as f32, 1.0)).collect();
        let mut s = corner(9, CORNER_LEAD + 1, 0);
        s.points = pts(&ten);
        assert!(s.is_settled_unfollowed());
        let mut s = corner(9, CORNER_LEAD, 0);
        s.points = pts(&ten);
        assert!(!s.is_settled_unfollowed());
    }

    /// Step (0x00A4E1D3 to 0x00A4E1E6): W.44 takes the follower's next waypoint only where that is further on, so it
    /// never moves back.
    #[test]
    fn step_0x00a4e1b0_w44_takes_the_larger_of_itself_and_the_follower() {
        let mut s = small_mover();
        s.follow(5);
        assert_eq!(s.base, 5);
        s.follow(2);
        assert_eq!(s.base, 5);
        s.follow(7);
        assert_eq!(s.base, 7);
    }

    /// Step (0x00A4E287) sets W.44 to 0 before Setup, so the next call's follower is taken afresh, a smaller one too.
    #[test]
    fn step_0x00a4e1b0_w44_is_zeroed_before_the_setup() {
        let mut s = small_mover();
        s.follow(9);
        s.forget_follower();
        assert_eq!(s.base, 0);
        s.follow(3);
        assert_eq!(s.base, 3);
    }

    /// Past NeedsSmoothing and CanCornerPass, an even call on a path not done is a leg (0x00A4E31D to 0x00A4E330,
    /// 0x00A4E37B). An odd call goes on to the passes, here the corner pass, which is not settled.
    #[test]
    fn step_0x00a4e1b0_an_even_call_on_a_path_not_done_is_a_leg() {
        let g = open(40);
        let mut s = small_mover();
        s.points = on_line(&spaced(8));
        s.tail = 7;
        assert!(s.can_corner_pass() && !s.corner_settled());
        let before = s.clone();
        assert!(s.step(&g, 2, false, false), "a leg");
        assert_eq!(
            (s.points.clone(), s.iterations, s.settled),
            (before.points.clone(), 0, 0)
        );
        let mut s = before;
        assert!(!s.step(&g, 3, false, false), "a pass");
        assert!(s.iterations == 1 || s.settled > 0);
    }

    /// With the far-goal byte set the corner and tail passes are skipped (0x00A4E332 to 0x00A4E337). On an odd call with
    /// no pass made, a path not done runs a leg and a done path answers 3 (0x00A4E375 to 0x00A4E390).
    #[test]
    fn step_0x00a4e1b0_the_far_goal_byte_skips_the_passes_a_done_path_answers_3() {
        let g = open(40);
        let mut s = small_mover();
        s.points = on_line(&spaced(8));
        s.tail = 7;
        assert!(s.can_corner_pass() && !s.corner_settled());
        let before = s.clone();
        assert!(s.step(&g, 1, false, true), "not done: a leg");
        assert_eq!((s.iterations, s.settled), (0, 0), "no corner pass");
        let mut s = before;
        assert!(!s.step(&g, 1, true, true), "done: the 3");
        assert_eq!((s.iterations, s.settled), (0, 0), "no corner pass");
        assert_eq!(s.points, on_line(&spaced(8)));
    }

    /// With the far-goal byte clear, the corner pass settled (ShouldCollapseTail 0x00A4BA70 true) and a tail that is not
    /// collapsible (TailCollapsible 0x00A4CEE0 false, 0x00A4E360), no pass is made: a path not done runs a leg and a
    /// done one answers 3 (0x00A4E375 to 0x00A4E390), its points and window as they were.
    #[test]
    fn step_0x00a4e1b0_with_no_pass_to_make_a_path_not_done_runs_a_leg_and_a_done_one_answers_3() {
        let g = open(40);
        let line = quarter_line(10);
        // The window's start at the last point, W.3C six past the follower: settled by the lead, short of the end.
        let mut s = at_tail(line.clone(), 9, 9, CORNER_LEAD + 1);
        assert!(!s.is_smoothing_done(false));
        assert!(s.step(&g, 1, false, false), "not done: a leg");
        assert_eq!(
            (s.points.clone(), s.tail, s.settled),
            (line.clone(), 9, CORNER_LEAD + 1)
        );
        let mut s = at_tail(line.clone(), 9, 9, CORNER_LEAD + 1);
        assert!(!s.step(&g, 1, true, false), "done: the 3");
        assert_eq!(
            (s.points.clone(), s.tail, s.settled),
            (line.clone(), 9, CORNER_LEAD + 1)
        );
        assert_eq!(s.iterations, 0, "no corner pass");
    }

    /// A done path that has not settled never runs a leg: each call makes a pass or answers 3, on even calls and odd,
    /// with the far-goal byte clear or set (0x00A4E1F0 onward with +1 set).
    #[test]
    fn step_0x00a4e1b0_a_done_path_never_runs_a_leg() {
        let g = open(40);
        for far in [false, true] {
            let mut s = small_mover();
            s.points = on_line(&spaced(8));
            s.tail = 2;
            for slice in 1..30 {
                assert!(!s.step(&g, slice, true, far), "slice {slice}, far {far}");
            }
        }
    }
}
