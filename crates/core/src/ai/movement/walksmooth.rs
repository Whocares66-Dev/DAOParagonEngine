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
//! [`Smoother::step`] is the driver's choice (0x00A4E1B0) between a leg and a pass on each call. The smoother is kept with
//! its search between RequestPath's calls (`crate::ai::pathfinding::request_path::PathSearch`), and each call first takes the
//! walker's next waypoint (the path's +0x88, `MovementPath::NextWaypoint` 0x00A625E0) into W.44 ([`Smoother::follow`]):
//! the passes work just ahead of the walker and end once it has walked them to the end (`Smoother::is_settled`).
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
        // `Collapse` (0x00A4C2A0) passes the points with their heights, flags 0, 0, inside a search slice, whose mover size
        // `Pathfinding::World::StepPath` (0x00A467A0) set to the path's radius, the stamp radius.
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
    /// `k = trunc(Distance2D / SMOOTH_SIZE)` points put back between them, each inserted next to `p0`. The exe reads the
    /// far end through a pointer into the vector (`GetWaypoint(first + 1)` held in EDI at 0x00A4C3A6, `fld [edi]`,
    /// `[edi+4]`, `[edi+8]` reloaded each pass at 0x00A4C3DD, 0x00A4C40A, 0x00A4C41C, the back-jump at 0x00A4C442 to
    /// 0x00A4C3D6), and each insert at `first + 1` shifts the vector under it: from the second pass on that slot holds
    /// the point just inserted. So the points are `q_j = q_(j-1) - (q_(j-1) - p0) * j / (k + 1)` from `q_0 = p1`,
    /// bunched toward `p0`, not evenly spaced: a 10 m run gets points 0.15, 0.93, 2.78, 5.56 and 8.33 m from `p0`. Where
    /// the exe's insert reallocates (more put back than erased, past the vector's capacity) both pointers dangle, which is
    /// the exe's undefined behaviour; Paragon, which does not model the capacity, keeps the in-place rule throughout.
    /// Where the walk does not pass, the range is split at `hi - n / 2` and each half collapsed, the second shifted by
    /// what the first removed.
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
                // Each component `w1 - (w1 - p0) * j / (k + 1)`, `w1` the point at `lo + 1` (`p1`, then the one last
                // inserted), the count and `j` stored as floats (0x00A4C3D2, 0x00A4C3EC), the difference, product and
                // quotient kept on the x87 stack and only the point stored as floats (0x00A4C3D6 to 0x00A4C42C).
                let count = f64::from((k + 1) as f32);
                let mut w1 = p1;
                for j in 1..=k {
                    let j = f64::from(j as f32);
                    let toward = |a: f32, b: f32| {
                        let (a, b) = (f64::from(a), f64::from(b));
                        (b - (b - a) * j / count) as f32
                    };
                    w1 = Vec3::new(toward(p0.x, w1.x), toward(p0.y, w1.y), toward(p0.z, w1.z));
                    self.points.insert(lo as usize + 1, w1);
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
    //! The smoothing's requirements: what a path's points become under each pass (the pathfinder's Smooth, Collapse and
    //! corner pass, a leg and the driver's calls), and, marked `internal;`, the measures and the window (W.30 to W.44)
    //! by which the exe's own arithmetic is matched call by call. The component is the pathfinder.
    use super::*;

    fn open(side: i32) -> WalkGrid {
        WalkGrid::test_grid(vec![0u8; (side * side) as usize], side)
    }

    /// An open grid of 30 cells a side.
    fn open_30() -> WalkGrid {
        open(30)
    }

    /// An open grid of 40 cells a side.
    fn open_40() -> WalkGrid {
        open(40)
    }

    /// A wall of kind 8 at x 3 to 3.5 from y 0 to 4 on an open grid of 30.
    fn wall_at_three() -> WalkGrid {
        let mut g = open(30);
        for r in 0..8 {
            g.set_kind(r, 6, 8);
        }
        g
    }

    /// A wall cell of kind 8 at x 4 to 4.5, y 2 to 2.5 on an open grid of 30, 1 m past a line's end at (3, 2).
    fn wall_past_the_end() -> WalkGrid {
        let mut g = open(30);
        g.set_kind(4, 8, 8);
        g
    }

    /// Kind 8 cells at x 6.5 to 7, y 2 to 3, on the cut from (6.5, 1) to the midpoint (7, 4).
    fn wall_on_a_short_previous_edge() -> WalkGrid {
        let mut g = open(40);
        g.set_kind(4, 13, 8);
        g.set_kind(5, 13, 8);
        g
    }

    /// A kind 8 cell at x 5.5 to 6, y 1 to 1.5, on the cut from the midpoint (4, 1) to (7, 1.5).
    fn wall_on_a_short_next_edge() -> WalkGrid {
        let mut g = open(40);
        g.set_kind(2, 11, 8);
        g
    }

    /// A kind 8 cell at x 7 to 7.5, y 1.5 to 2, on the cut from the midpoint (4, 1) to the midpoint (9.5, 2).
    fn wall_on_an_obtuse_cut() -> WalkGrid {
        let mut g = open(40);
        g.set_kind(3, 14, 8);
        g
    }

    fn pts(list: &[(f32, f32)]) -> Vec<Vec3> {
        list.iter().map(|&(x, y)| Vec3::new(x, y, 0.0)).collect()
    }

    fn flat(x: f32, y: f32) -> Vec3 {
        Vec3::new(x, y, 0.0)
    }

    fn length(p: &[Vec3]) -> f32 {
        p.windows(2).map(|w| distance_2d(w[0], w[1])).sum()
    }

    /// A mover of a quarter metre: every straight walk on an open grid passes.
    fn small() -> Mover {
        Mover {
            size: 0.25,
            class: 0,
            budget: None,
        }
    }

    /// A mover of four metres, whose collinear points the corner pass keeps farther apart than its smooth size.
    fn large() -> Mover {
        Mover {
            size: 4.0,
            class: 0,
            budget: None,
        }
    }

    fn small_mover() -> Smoother {
        Smoother::new(small(), true)
    }

    /// A smoother over five points, its window's start W.30 and corner pass's W.3C as given.
    fn window(tail: i64, settled: i64) -> Smoother {
        let mut s = Smoother::new(Mover::default(), true);
        s.points = pts(&[(1.0, 1.0), (2.0, 1.0), (3.0, 1.0), (4.0, 1.0), (5.0, 1.0)]);
        s.tail = tail;
        s.settled = settled;
        s
    }

    /// A smoother with W.30 `tail`, W.3C `settled` and the follower's waypoint W.44 `base`, taken through `follow`.
    fn corner(tail: i64, settled: i64, base: usize) -> Smoother {
        let mut s = window(tail, settled);
        s.follow(base);
        s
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

    /// `count` points on y = 1 1 m apart from x = 1: every corner of them is removable (neighbours 2 m apart).
    fn packed(count: usize) -> Vec<f32> {
        (0..count).map(|i| 1.0 + i as f32).collect()
    }

    /// A straight line of `count` points a quarter metre apart from (1, 1): any 11 of them span 2.5 m, under twice
    /// SMOOTH_SIZE, so a Collapse of them re-spaces nothing.
    fn quarter_line(count: usize) -> Vec<Vec3> {
        (0..count).map(|i| Vec3::new(1.0 + 0.25 * i as f32, 1.0, 0.0)).collect()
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

    /// 20 points 1.5 m apart on y = 1, but the one at `removable` halfway between its neighbours, 2 m apart.
    fn one_removable(removable: usize) -> Vec<f32> {
        let mut xs = spaced(20);
        for x in xs.iter_mut().skip(removable + 1) {
            *x -= 1.0;
        }
        xs[removable] = xs[removable - 1] + 1.0;
        xs
    }

    /// `xs` without the point at `at`.
    fn without(xs: &[f32], at: usize) -> Vec<f32> {
        let mut out = xs.to_vec();
        out.remove(at);
        out
    }

    /// The driver's calls on a done path until no walker following it would see it change (`is_settled_unfollowed`):
    /// the calls made, at most `most`.
    fn settle_unfollowed(s: &mut Smoother, g: &WalkGrid, most: usize) -> usize {
        let mut slice = 0;
        while !s.is_settled_unfollowed() {
            slice += 1;
            assert!(slice < most, "never settles: {:?}", s.points);
            assert!(!s.step(g, slice, true, false), "a done path runs no leg");
        }
        slice
    }

    /// The pathfinder shall measure two points' distance in x and y as the diagonal for legs equal within 1e-6, the
    /// other leg for one within 1e-6 of nothing, else the root of the squares. [internal; Distance2D 0x00A4BF00:
    /// 0x00A4BF3F, 0x00A4BF5B, 0x00A4BF97, 0x00A4BFA9-0x00A4BFEE; the tolerance 0x00AE09B0, sqrt 2 0x00AE7108]
    #[test]
    fn a_distance_is_the_diagonal_one_leg_or_the_root_of_the_squares() {
        struct Case {
            name: &'static str,
            a: Vec3,
            b: Vec3,
            distance: f32,
        }
        // Half the legs' tolerance 1e-6 (0x00AE09B0).
        let half = 1e-6_f32 / 2.0;
        let root2 = std::f32::consts::SQRT_2;
        let (dx, dy) = (1.0_f32, 1.000_01_f32);
        let unequal = (dx * dx + dy * dy).sqrt();
        #[rustfmt::skip]
        let cases = [
            Case { name: "equal legs: the diagonal", a: flat(0.0, 0.0), b: flat(3.0, 3.0), distance: 3.0 * root2 },
            Case { name: "equal legs of either sign", a: flat(1.0, 2.0), b: flat(-2.0, 5.0), distance: 3.0 * root2 },
            Case { name: "a y leg within the tolerance over", a: flat(0.0, 0.0), b: flat(1.0, 1.0 + half), distance: root2 },
            Case { name: "a y leg within the tolerance under", a: flat(0.0, 0.0), b: flat(1.0, 1.0 - half), distance: root2 },
            Case { name: "unequal legs: the root of the squares", a: flat(0.0, 0.0), b: flat(3.0, 4.0), distance: 5.0 },
            Case { name: "legs just past the tolerance apart", a: flat(0.0, 0.0), b: flat(dx, dy), distance: unequal },
            Case { name: "an x leg of nothing: the y leg", a: flat(0.0, 0.0), b: flat(half, 0.001), distance: 0.001 },
            Case { name: "no x leg", a: flat(2.0, 9.0), b: flat(2.0, 1.0), distance: 8.0 },
            Case { name: "a y leg of nothing: the x leg", a: flat(0.0, 0.0), b: flat(0.001, half), distance: 0.001 },
            Case { name: "no y leg", a: flat(9.0, 2.0), b: flat(1.0, 2.0), distance: 8.0 },
            Case { name: "a point to itself at other heights", a: Vec3::new(4.0, 5.0, 1.0), b: Vec3::new(4.0, 5.0, -3.0), distance: 0.0 },
            Case { name: "heights change nothing", a: Vec3::new(1.0, 2.0, 30.0), b: Vec3::new(4.0, 6.0, -12.0), distance: 5.0 },
            Case { name: "the points' order changes nothing", a: flat(4.0, 6.0), b: flat(1.0, 2.0), distance: 5.0 },
        ];
        for case in cases {
            assert_eq!(distance_2d(case.a, case.b), case.distance, "{}", case.name);
        }
        assert_ne!(unequal, dx * root2, "the root of the squares, not the diagonal");
    }

    /// The pathfinder shall measure two points' octile distance in x and y as the longer leg less the shorter plus the
    /// shorter times sqrt 2. [internal; OctileDistance2D 0x00A4C090: 0x00A4C0C3-0x00A4C0EB, 0x00A4C10A-0x00A4C12C]
    #[test]
    fn an_octile_distance_is_the_difference_of_the_legs_and_the_shorter_at_sqrt_2() {
        struct Case {
            name: &'static str,
            a: Vec3,
            b: Vec3,
            octile: f32,
        }
        let root2 = std::f32::consts::SQRT_2;
        #[rustfmt::skip]
        let cases = [
            Case { name: "the x leg longer", a: flat(0.0, 0.0), b: flat(5.0, 2.0), octile: 3.0 + 2.0 * root2 },
            Case { name: "the x leg longer, backward", a: flat(1.0, 1.0), b: flat(-6.0, 0.0), octile: 6.0 + root2 },
            Case { name: "the y leg longer", a: flat(0.0, 0.0), b: flat(2.0, 5.0), octile: 3.0 + 2.0 * root2 },
            Case { name: "the y leg longer, backward", a: flat(1.0, 1.0), b: flat(0.0, -6.0), octile: 6.0 + root2 },
            Case { name: "equal legs: the diagonal", a: flat(0.0, 0.0), b: flat(4.0, 4.0), octile: 4.0 * root2 },
            Case { name: "equal legs of either sign", a: flat(0.0, 0.0), b: flat(-4.0, 4.0), octile: 4.0 * root2 },
            Case { name: "along x: the leg", a: flat(2.0, 3.0), b: flat(9.0, 3.0), octile: 7.0 },
            Case { name: "along y: the leg", a: flat(2.0, 3.0), b: flat(2.0, -4.0), octile: 7.0 },
            Case { name: "no move", a: flat(2.0, 3.0), b: flat(2.0, 3.0), octile: 0.0 },
            Case { name: "heights change nothing", a: Vec3::new(1.0, 2.0, 20.0), b: Vec3::new(6.0, 4.0, -20.0), octile: 3.0 + 2.0 * root2 },
            Case { name: "forward", a: flat(1.0, 2.0), b: flat(6.0, 4.0), octile: 3.0 + 2.0 * root2 },
            Case { name: "the points swapped", a: flat(6.0, 4.0), b: flat(1.0, 2.0), octile: 3.0 + 2.0 * root2 },
            Case { name: "the y leg's sign turned", a: flat(1.0, 4.0), b: flat(6.0, 2.0), octile: 3.0 + 2.0 * root2 },
            Case { name: "both turned", a: flat(6.0, 2.0), b: flat(1.0, 4.0), octile: 3.0 + 2.0 * root2 },
        ];
        for case in cases {
            assert_eq!(octile(case.a, case.b), case.octile, "{}", case.name);
        }
    }

    /// The pathfinder shall take two points as farther apart than a radius only when their x-y distance squared is
    /// strictly over the radius squared. [internal; IsFartherThan2D 0x00A4C020: FMUL ST0 at 0x00A4C076, TEST AH, 0x5 / JP
    /// at 0x00A4C07C]
    #[test]
    fn points_are_farther_than_a_radius_only_strictly_past_it_in_x_and_y() {
        struct Case {
            name: &'static str,
            a: Vec3,
            b: Vec3,
            radius: f32,
            far: bool,
        }
        #[rustfmt::skip]
        let cases = [
            Case { name: "5 apart, past 4.9", a: flat(0.0, 0.0), b: flat(3.0, 4.0), radius: 4.9, far: true },
            Case { name: "2 apart, past 1", a: flat(1.0, 1.0), b: flat(1.0, 3.0), radius: 1.0, far: true },
            Case { name: "5 apart, within 5.1", a: flat(0.0, 0.0), b: flat(3.0, 4.0), radius: 5.1, far: false },
            Case { name: "half apart, within 1", a: flat(1.0, 1.0), b: flat(1.5, 1.0), radius: 1.0, far: false },
            Case { name: "exactly the radius is not past it", a: flat(0.0, 0.0), b: flat(3.0, 4.0), radius: 5.0, far: false },
            Case { name: "a point is not past 0 from itself", a: flat(2.0, 2.0), b: flat(2.0, 2.0), radius: 0.0, far: false },
            Case { name: "any other point is past 0", a: flat(2.0, 2.0), b: flat(2.5, 2.0), radius: 0.0, far: true },
            Case { name: "heights change nothing", a: Vec3::new(0.0, 0.0, 50.0), b: Vec3::new(3.0, 4.0, -50.0), radius: 5.0, far: false },
            Case { name: "the order changes nothing", a: flat(3.0, 4.0), b: flat(0.0, 0.0), radius: 5.0, far: false },
            Case { name: "heights and order, past 4.9", a: Vec3::new(3.0, 4.0, -50.0), b: Vec3::new(0.0, 0.0, 50.0), radius: 4.9, far: true },
            Case { name: "a negative radius as its size: within", a: flat(0.0, 0.0), b: flat(3.0, 4.0), radius: -5.1, far: false },
            Case { name: "a negative radius as its size: past", a: flat(0.0, 0.0), b: flat(3.0, 4.0), radius: -4.9, far: true },
        ];
        for case in cases {
            assert_eq!(far(case.a, case.b, case.radius), case.far, "{}", case.name);
        }
    }

    /// The pathfinder shall take a turn at b as obtuse only when the squares of a-b and b-c in x and y are together
    /// strictly under the square of a-c, either way round. [internal; IsObtuseTurn 0x00A4BB00: TEST AH, 0x41 at 0x00A4BB6E]
    #[test]
    fn a_turn_is_obtuse_only_when_its_sides_squares_are_under_its_bases() {
        struct Case {
            name: &'static str,
            a: Vec3,
            b: Vec3,
            c: Vec3,
            obtuse: bool,
        }
        #[rustfmt::skip]
        let cases = [
            Case { name: "5 + 5 under 16: obtuse", a: flat(0.0, 0.0), b: flat(2.0, 1.0), c: flat(4.0, 0.0), obtuse: true },
            Case { name: "13 + 13 over 16: acute", a: flat(0.0, 0.0), b: flat(2.0, 3.0), c: flat(4.0, 0.0), obtuse: false },
            Case { name: "2 + 2 against 4: a right angle is not", a: flat(0.0, 0.0), b: flat(1.0, 1.0), c: flat(2.0, 0.0), obtuse: false },
            Case { name: "heights that are obtuse in 3D: acute still", a: Vec3::new(0.0, 0.0, -10.0), b: Vec3::new(2.0, 3.0, 0.0), c: Vec3::new(4.0, 0.0, 10.0), obtuse: false },
            Case { name: "an obtuse turn at any heights", a: Vec3::new(0.0, 0.0, 5.0), b: Vec3::new(2.0, 1.0, -7.0), c: Vec3::new(4.0, 0.0, 3.0), obtuse: true },
            Case { name: "a lopsided obtuse turn", a: flat(0.0, 0.0), b: flat(1.0, 0.5), c: flat(5.0, 0.0), obtuse: true },
            Case { name: "a lopsided acute turn", a: flat(0.0, 0.0), b: flat(1.0, 3.0), c: flat(5.0, 0.0), obtuse: false },
        ];
        for case in cases {
            assert_eq!(is_obtuse_turn(case.a, case.b, case.c), case.obtuse, "{}", case.name);
            assert_eq!(
                is_obtuse_turn(case.c, case.b, case.a),
                case.obtuse,
                "{}: reversed",
                case.name
            );
        }
    }

    /// When the tail is tested, the pathfinder shall immediately take a done path short of its end, or a tail whose x-y
    /// length from W.30 is not within 0.25 of its octile distance, as collapsible, else set W.34 to the last point.
    /// [internal; TailCollapsible 0x00A4CEE0: 0x00A4CEE5-0x00A4CF68, 0x00A4CFA7-0x00A4D00F; ComputeTailLength 0x00A4C8A0]
    #[test]
    fn a_tail_is_collapsible_when_done_short_of_its_end_or_no_longer_one_octile_chain() {
        struct Case {
            name: &'static str,
            points: Vec<Vec3>,
            tail: i64,
            run_end: i64,
            done: bool,
            collapsible: bool,
            run_end_after: i64,
        }
        // The tolerance 0.25 (0x00AE7FE8) as input.
        let t = 0.25_f32;
        let big = 4_194_304.0_f32;
        let line = pts(&[(0.0, 0.0), (1.0, 0.0), (2.0, 0.0)]);
        let climbing = vec![
            flat(10.0, 10.0),
            flat(1.0, 1.0),
            Vec3::new(2.0, 2.0, 5.0),
            Vec3::new(3.0, 2.0, 10.0),
        ];
        let detour = vec![
            flat(10.0, 10.0),
            flat(1.0, 1.0),
            Vec3::new(2.0, 3.0, 5.0),
            Vec3::new(3.0, 2.0, 10.0),
        ];
        let over_tolerance = f32::from_bits(0.25_f32.to_bits() + 1);
        #[rustfmt::skip]
        let cases = [
            Case { name: "no points: the run's end -1", points: Vec::new(), tail: 0, run_end: 7, done: false, collapsible: false, run_end_after: -1 },
            Case { name: "a tail past one far point: the zero vector to it bends", points: pts(&[(10.0, 0.0)]), tail: 3, run_end: 5, done: false, collapsible: true, run_end_after: 5 },
            Case { name: "a straight tail: one chain", points: line.clone(), tail: 0, run_end: 5, done: false, collapsible: false, run_end_after: 2 },
            Case { name: "done short of the end: at once", points: line.clone(), tail: 0, run_end: 0, done: true, collapsible: true, run_end_after: 2 },
            Case { name: "done at the end: the length test", points: line.clone(), tail: 2, run_end: 7, done: true, collapsible: false, run_end_after: 2 },
            Case { name: "a diagonal then a straight: one chain", points: pts(&[(0.0, 0.0), (1.0, 1.0), (3.0, 1.0)]), tail: 0, run_end: 0, done: false, collapsible: false, run_end_after: 2 },
            Case { name: "the octile distance over the length: bends", points: pts(&[(0.0, 0.0), (4.0, 2.0)]), tail: 0, run_end: 5, done: false, collapsible: true, run_end_after: 5 },
            Case { name: "the octile distance under the length: bends", points: pts(&[(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)]), tail: 0, run_end: 5, done: false, collapsible: true, run_end_after: 5 },
            Case { name: "exactly the tolerance under: one chain", points: pts(&[(0.0, 0.0), (1.0, 0.0), (1.0 - t / 2.0, 0.0)]), tail: 0, run_end: 0, done: false, collapsible: false, run_end_after: 2 },
            Case { name: "exactly the tolerance over: one chain", points: pts(&[(t, 0.0)]), tail: 1, run_end: 5, done: false, collapsible: false, run_end_after: 0 },
            Case { name: "a float over the tolerance: bends", points: pts(&[(over_tolerance, 0.0)]), tail: 1, run_end: 5, done: false, collapsible: true, run_end_after: 5 },
            Case { name: "a NaN length bends", points: pts(&[(0.0, 0.0), (f32::NAN, 0.0), (1.0, 0.0)]), tail: 0, run_end: 5, done: false, collapsible: true, run_end_after: 5 },
            Case { name: "the bounds kept as doubles: under 2^22 + 0.25", points: pts(&[(0.0, 0.0), (big, 0.0), (big, 0.5)]), tail: 0, run_end: 5, done: false, collapsible: true, run_end_after: 5 },
            Case { name: "the legs from the tail on, heights not counted", points: climbing.clone(), tail: 1, run_end: 1, done: false, collapsible: false, run_end_after: 3 },
            Case { name: "a detour from the tail on bends", points: detour, tail: 1, run_end: 1, done: false, collapsible: true, run_end_after: 1 },
            Case { name: "a tail at the last point: 0 against 0", points: pts(&[(1.0, 1.0), (5.0, 5.0)]), tail: 1, run_end: 0, done: false, collapsible: false, run_end_after: 1 },
            Case { name: "a tail past the last point: from the zero vector", points: pts(&[(1.0, 1.0), (5.0, 5.0)]), tail: 3, run_end: 3, done: false, collapsible: true, run_end_after: 3 },
            Case { name: "a tail before the points: the leg from the zero vector counts", points: pts(&[(3.0, 0.0), (4.0, 0.0)]), tail: -1, run_end: 0, done: false, collapsible: false, run_end_after: 1 },
        ];
        for case in cases {
            let mut s = small_mover();
            s.points = case.points;
            s.tail = case.tail;
            s.run_end = case.run_end;
            assert_eq!(s.tail_collapsible(case.done), case.collapsible, "{}", case.name);
            assert_eq!(s.run_end, case.run_end_after, "{}: the run's end", case.name);
        }
        // The rows' measures, as their names say.
        assert!(octile(flat(0.0, 0.0), flat(4.0, 2.0)) - distance_2d(flat(0.0, 0.0), flat(4.0, 2.0)) > 0.25);
        assert_eq!(
            octile(flat(0.0, 0.0), flat(0.875, 0.0)),
            0.875,
            "the length 1.125 less 0.25"
        );
        assert_eq!(
            distance_2d(flat(0.0, 0.0), flat(big, 0.0)) + distance_2d(flat(big, 0.0), flat(big, 0.5)),
            big + 0.5
        );
        assert_eq!(octile(flat(0.0, 0.0), flat(big, 0.5)), big);
        assert_eq!(big + 0.5 - 0.25, big, "a float would round the lower bound to 2^22");
    }

    /// When the driver is called, the pathfinder shall go on to its passes only for a done path or one with two points
    /// or more past W.44, the difference signed, else run a leg. [internal; NeedsSmoothing 0x00A4C520: 0x00A4C525-0x00A4C56C;
    /// Step 0x00A4E1B0]
    #[test]
    fn the_driver_smooths_a_done_path_or_two_points_past_the_follower() {
        struct Case {
            name: &'static str,
            points: usize,
            follower: usize,
            done: bool,
            passes: bool,
        }
        #[rustfmt::skip]
        let cases = [
            Case { name: "one point at the follower, not done: a leg", points: 1, follower: 0, done: false, passes: false },
            Case { name: "one point at the follower, done: a pass", points: 1, follower: 0, done: true, passes: true },
            Case { name: "two past the follower", points: 2, follower: 0, done: false, passes: true },
            Case { name: "two past a follower at 3", points: 5, follower: 3, done: false, passes: true },
            Case { name: "six past a follower at 2", points: 8, follower: 2, done: false, passes: true },
            Case { name: "one past a follower at 3", points: 4, follower: 3, done: false, passes: false },
            Case { name: "none past a follower at 4", points: 4, follower: 4, done: false, passes: false },
            Case { name: "an empty path counts no points", points: 0, follower: 0, done: false, passes: false },
            Case { name: "a follower past the end: negative", points: 3, follower: 10, done: false, passes: false },
            Case { name: "a follower past an empty path", points: 0, follower: 5, done: false, passes: false },
        ];
        let g = open(30);
        for case in cases {
            // The window's start W.30 at 0, not past the follower by WINDOW_LEAD nor at the last point: the passes slide
            // the window and answer false.
            let mut s = small_mover();
            s.points = (0..case.points).map(|i| Vec3::new(2.0 + i as f32, 2.0, 0.0)).collect();
            s.follow(case.follower);
            assert_eq!(!s.step(&g, 1, case.done, false), case.passes, "{}", case.name);
        }
    }

    /// When a done path's smoothing is asked, the pathfinder shall answer it finished when the far-goal byte is set or
    /// W.30 and W.3C are both at or past the last point, -1 for an empty path. [internal; IsSmoothingDone 0x00A4C4A0:
    /// 0x00A4C4B9, 0x00A4C4C0, 0x00A4C4DA-0x00A4C501]
    #[test]
    fn a_done_paths_smoothing_is_finished_far_or_with_the_window_and_the_corner_pass_at_the_end() {
        struct Case {
            name: &'static str,
            tail: i64,
            settled: i64,
            far: bool,
            finished: bool,
        }
        #[rustfmt::skip]
        let cases = [
            Case { name: "far, the window at the start", tail: 0, settled: 0, far: true, finished: true },
            Case { name: "far, W.3C short", tail: 4, settled: 0, far: true, finished: true },
            Case { name: "far, W.30 short", tail: 0, settled: 4, far: true, finished: true },
            Case { name: "near, both at the start", tail: 0, settled: 0, far: false, finished: false },
            Case { name: "both at the last point", tail: 4, settled: 4, far: false, finished: true },
            Case { name: "both past it", tail: 5, settled: 6, far: false, finished: true },
            Case { name: "W.30 one short", tail: 3, settled: 4, far: false, finished: false },
            Case { name: "W.30 at the start", tail: 0, settled: 4, far: false, finished: false },
            Case { name: "W.3C one short", tail: 4, settled: 3, far: false, finished: false },
            Case { name: "W.3C at the start", tail: 4, settled: 0, far: false, finished: false },
        ];
        for case in cases {
            assert_eq!(
                window(case.tail, case.settled).is_smoothing_done(case.far),
                case.finished,
                "{}",
                case.name
            );
        }
        let empty = Smoother::new(Mover::default(), true);
        assert!(
            empty.points.is_empty() && empty.is_smoothing_done(false),
            "an empty path's last index is -1"
        );
    }

    /// When the driver chooses its pass, the pathfinder shall take the corner pass only where W.30 is more than 2 points
    /// past W.44 or at or past the last point (-1 for an empty path). [internal; CanCornerPass 0x00A4C580: 0x00A4C58D,
    /// 0x00A4C596-0x00A4C5C0]
    #[test]
    fn the_corner_pass_is_taken_with_the_window_two_past_the_follower_or_at_the_end() {
        struct Case {
            name: &'static str,
            tail: i64,
            base: usize,
            passes: bool,
        }
        #[rustfmt::skip]
        let cases = [
            Case { name: "three past the follower", tail: 3, base: 0, passes: true },
            Case { name: "exactly two past, short of the end", tail: 2, base: 0, passes: false },
            Case { name: "one past, at the last point", tail: 4, base: 3, passes: true },
            Case { name: "one past, beyond the last point", tail: 6, base: 5, passes: true },
            Case { name: "one past, one short of the end", tail: 3, base: 2, passes: false },
            Case { name: "two past, one short of the end", tail: 3, base: 1, passes: false },
            Case { name: "behind the follower, short of the end", tail: 1, base: 3, passes: false },
            Case { name: "on the follower, short of the end", tail: 2, base: 2, passes: false },
            Case { name: "behind the follower, at the end", tail: 4, base: 6, passes: true },
        ];
        for case in cases {
            assert_eq!(
                corner(case.tail, 0, case.base).can_corner_pass(),
                case.passes,
                "{}",
                case.name
            );
        }
        let mut long = small_mover();
        long.points = (0..20).map(|i| Vec3::new(i as f32, 1.0, 0.0)).collect();
        long.tail = 5;
        long.follow(2);
        assert!(long.can_corner_pass(), "three past the follower on a long path");
        let mut empty = small_mover();
        assert!(empty.can_corner_pass(), "an empty path from 0");
        empty.tail = -1;
        assert!(empty.can_corner_pass(), "an empty path's last index is -1");
        empty.tail = -2;
        assert!(!empty.can_corner_pass(), "under it");
    }

    /// The pathfinder shall take its corner pass as settled when W.3C is more than 5 points past W.44, the difference
    /// signed, or is at W.30. [internal; ShouldCollapseTail 0x00A4BA70: CMP EDX, 5; JG at 0x00A4BA7C, 0x00A4BA84,
    /// 0x00A4BA86]
    #[test]
    fn the_corner_pass_is_settled_six_past_the_follower_or_at_the_window_start() {
        struct Case {
            name: &'static str,
            tail: i64,
            settled: i64,
            base: usize,
            corner_settled: bool,
        }
        #[rustfmt::skip]
        let cases = [
            Case { name: "six past the follower", tail: 0, settled: 6, base: 0, corner_settled: true },
            Case { name: "six past a follower at 3", tail: 1, settled: 9, base: 3, corner_settled: true },
            Case { name: "exactly five past", tail: 0, settled: 5, base: 0, corner_settled: false },
            Case { name: "exactly five past a follower at 3", tail: 1, settled: 8, base: 3, corner_settled: false },
            Case { name: "near, at the window's start", tail: 2, settled: 2, base: 0, corner_settled: true },
            Case { name: "near a follower at 3, at the window's start", tail: 4, settled: 4, base: 3, corner_settled: true },
            Case { name: "near, off the window's start", tail: 4, settled: 2, base: 0, corner_settled: false },
            Case { name: "near a follower at 1, off it", tail: 0, settled: 3, base: 1, corner_settled: false },
            Case { name: "behind the follower", tail: 4, settled: 1, base: 3, corner_settled: false },
            Case { name: "far behind the follower", tail: 0, settled: 2, base: 10, corner_settled: false },
        ];
        for case in cases {
            let s = corner(case.tail, case.settled, case.base);
            assert_eq!(s.corner_settled(), case.corner_settled, "{}", case.name);
        }
    }

    /// When a range of a path is collapsed, the pathfinder shall immediately keep its ends and drop the points between
    /// them where the straight walk between the ends (with their heights) passes, and leave a range under two steps.
    /// [Collapse 0x00A4C2A0: 0x00A4C2B8, 0x00A4C318-0x00A4C333, 0x00A4C44E; CanWalkStraight 0x00A4BB80, flags 0, 0]
    #[test]
    fn a_collapsed_range_keeps_its_ends_and_drops_its_interior_where_they_walk_straight() {
        struct Case {
            name: &'static str,
            grid: fn() -> WalkGrid,
            points: Vec<Vec3>,
            lo: i64,
            hi: i64,
            removed: i64,
            after: Vec<Vec3>,
        }
        let bend = pts(&[(2.0, 2.0), (2.5, 2.3), (3.0, 2.0)]);
        // 4 m, twice the smooth size 2 (0x00B59318), from x 2.
        let twice = 6.0;
        let raised = vec![flat(2.0, 2.0), Vec3::new(2.5, 2.2, 2.5), Vec3::new(3.0, 2.0, 5.0)];
        let level = pts(&[(2.0, 2.0), (2.5, 2.2), (3.0, 2.0)]);
        let climbing = vec![flat(2.0, 2.0), Vec3::new(2.5, 2.2, 1.5), Vec3::new(3.0, 2.0, 3.0)];
        let blocked = pts(&[(1.0, 1.5), (2.0, 5.0), (4.5, 1.5)]);
        #[rustfmt::skip]
        let cases = [
            Case { name: "a range of one step", grid: open_30, points: bend.clone(), lo: 0, hi: 1, removed: 0, after: bend.clone() },
            Case { name: "a range of no step", grid: open_30, points: bend.clone(), lo: 1, hi: 1, removed: 0, after: bend.clone() },
            Case { name: "a range backward", grid: open_30, points: bend.clone(), lo: 2, hi: 1, removed: 0, after: bend.clone() },
            Case { name: "a clear short line: its ends", grid: open_30, points: pts(&[(2.0, 2.0), (2.5, 2.3), (3.0, 2.0), (3.5, 2.1), (4.0, 2.0)]), lo: 0, hi: 4, removed: 3, after: pts(&[(2.0, 2.0), (4.0, 2.0)]) },
            Case { name: "a clear line under 4 m: its ends", grid: open_30, points: pts(&[(2.0, 2.0), (3.5, 2.0), (5.0, 2.0), (5.5, 2.0)]), lo: 0, hi: 3, removed: 2, after: pts(&[(2.0, 2.0), (5.5, 2.0)]) },
            Case { name: "ends exactly twice the smooth size apart: not re-spaced", grid: open_30, points: pts(&[(2.0, 2.0), (3.0, 2.2), (twice, 2.0)]), lo: 0, hi: 2, removed: 1, after: pts(&[(2.0, 2.0), (twice, 2.0)]) },
            Case { name: "ends far apart only in height: not re-spaced", grid: open_30, points: raised.clone(), lo: 0, hi: 2, removed: 1, after: vec![raised[0], raised[2]] },
            Case { name: "the points outside the range alone", grid: open_30, points: pts(&[(1.0, 1.0), (2.0, 2.0), (2.5, 2.2), (3.0, 2.0), (5.0, 5.0)]), lo: 1, hi: 3, removed: 1, after: pts(&[(1.0, 1.0), (2.0, 2.0), (3.0, 2.0), (5.0, 5.0)]) },
            Case { name: "a level line 1 m short of a wall: its ends", grid: wall_past_the_end, points: level.clone(), lo: 0, hi: 2, removed: 1, after: vec![level[0], level[2]] },
            Case { name: "the line climbing 3 m reaches the wall: its bend kept", grid: wall_past_the_end, points: climbing.clone(), lo: 0, hi: 2, removed: 0, after: climbing.clone() },
            Case { name: "a blocked range of three: halves under two steps, its bend kept", grid: wall_at_three, points: blocked.clone(), lo: 0, hi: 2, removed: 0, after: blocked.clone() },
        ];
        for case in cases {
            let g = (case.grid)();
            let mut s = small_mover();
            s.points = case.points;
            assert_eq!(s.collapse(&g, case.lo, case.hi), case.removed, "{}", case.name);
            assert_eq!(s.points, case.after, "{}", case.name);
        }
        // The rows' scenes, as their names say.
        assert!((raised[2] - raised[0]).length() > 4.0);
        assert!(!wall_at_three().direct(blocked[0].xy(), blocked[2].xy(), small()));
        // A larger mover's short line collapses the same.
        let mut s = Smoother::new(Mover { size: 1.0, ..small() }, true);
        s.points = pts(&[(2.0, 2.0), (2.5, 2.0), (3.0, 2.0)]);
        assert_eq!(s.collapse(&open(30), 0, 2), 1);
        assert_eq!(s.points.len(), 2);
    }

    /// When a clear range's ends are more than twice 2 m apart in x and y, the pathfinder shall immediately put back
    /// k = trunc(Distance2D / 2) points between them, each next to p0 and each `w1 - (w1 - p0) * j / (k + 1)` as a float
    /// with `w1` the point next to p0 before it (p1 for the first), so they bunch toward p0: on a 10 m run 0.15, 0.93,
    /// 2.78, 5.56 and 8.33 m from it, in x, y and z alike. (This test stated even spacing, Paragon's old reading, before
    /// the pointer the exe reads the far end through was seen to follow the inserts.) [Collapse 0x00A4C2A0:
    /// 0x00A4C384-0x00A4C453, w1 = GetWaypoint(first + 1) in EDI at 0x00A4C3A6 and reloaded at 0x00A4C3DD, 0x00A4C40A,
    /// 0x00A4C41C each pass; the smooth size 0x00B59318]
    #[test]
    fn a_long_clear_range_is_respaced_toward_its_start_as_the_exes_pointer_follows_the_inserts() {
        let g = open(30);
        let mut s = small_mover();
        s.points = pts(&[(2.0, 2.0), (5.0, 2.0), (8.0, 2.0), (11.0, 2.0)]);
        assert_eq!(s.collapse(&g, 0, 3), -2, "9 m: four put back for two removed");
        assert_eq!(s.points.len(), 6);
        // 9 x 4/5, then x 3/5, x 2/5, x 1/5: 7.2, 4.32, 1.728 and 0.3456 m from p0, nearest first.
        let from_start: Vec<f32> = s.points.iter().map(|p| p.x - 2.0).collect();
        for (got, want) in from_start.iter().zip([0.0, 0.3456, 1.728, 4.32, 7.2, 9.0]) {
            assert!((got - want).abs() < 1e-4, "{from_start:?}");
        }
        // Each component as the exe rounds it, the last inserted (j = k) next to p0.
        let mut s = small_mover();
        let (p0, p1) = (Vec3::new(2.0, 2.0, 0.0), Vec3::new(12.0, 2.0, 3.0));
        s.points = vec![p0, Vec3::new(7.0, 2.5, 1.0), p1];
        // trunc(10 / 2) points put back.
        let k = 5;
        assert_eq!(s.collapse(&g, 0, 2), -4);
        assert_eq!(s.points.len() as i64, 2 + k);
        assert_eq!((s.points[0], s.points[(k + 1) as usize]), (p0, p1));
        // The report's points: 10 x 5/6, x 4/6, x 3/6, x 2/6, x 1/6 from p0, nearest first; z 3/10 of each.
        let along = [0.0, 0.1543, 0.9259, 2.7778, 5.5556, 8.3333, 10.0];
        for (i, d) in along.into_iter().enumerate() {
            let p = s.points[i];
            assert!(
                (p.x - 2.0 - d).abs() < 1e-3 && p.y == 2.0 && (p.z - 0.3 * d).abs() < 1e-3,
                "point {i}: {p:?}"
            );
        }
        let exe = |a: f32, w1: f32, j: i64| {
            let (a, b) = (f64::from(a), f64::from(w1));
            (b - (b - a) * j as f64 / (k + 1) as f64) as f32
        };
        let mut w1 = p1;
        for j in 1..=k {
            w1 = Vec3::new(exe(p0.x, w1.x, j), exe(p0.y, w1.y, j), exe(p0.z, w1.z, j));
            assert_eq!(s.points[(k + 1 - j) as usize], w1, "the point inserted {j}th");
        }
        // Inside a path: the ends stay at first and at last less the count, the points after move up.
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (2.0, 2.0), (7.0, 2.5), (12.0, 2.0), (14.0, 14.0)]);
        let p = s.points.clone();
        let r = s.collapse(&g, 1, 3);
        assert_eq!(r, -4);
        assert_eq!(s.points.len(), 9);
        assert_eq!(
            (s.points[0], s.points[1], s.points[(3 - r) as usize], s.points[8]),
            (p[0], p[1], p[3], p[4])
        );
        assert!(
            s.points[1..=7]
                .windows(2)
                .all(|w| w[1].x > w[0].x && w[0].y == 2.0 && w[1].y == 2.0)
        );
    }

    /// When a range's straight walk is blocked, the pathfinder shall immediately split it at hi - n / 2 and collapse
    /// each half, the second shifted by what the first removed, so the bend round the block is kept.
    /// [Collapse 0x00A4C2A0: 0x00A4C45F-0x00A4C48C]
    #[test]
    fn a_blocked_range_is_halved_and_each_half_collapsed() {
        let g = wall_at_three();
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.5), (1.0, 2.5), (1.0, 3.5), (2.0, 5.0), (4.5, 5.0), (4.5, 1.5)]);
        let p = s.points.clone();
        assert!(!s.walks(&g, p[0], p[5]));
        assert!(s.walks(&g, p[0], p[3]));
        assert!(!s.walks(&g, p[3], p[5]));
        // mid = 5 - 5 / 2 = 3: 0..=3 drops two points, then 1..=3 is blocked and keeps its bend.
        assert_eq!(s.collapse(&g, 0, 5), 2);
        assert_eq!(s.points, vec![p[0], p[3], p[4], p[5]]);
        // A wall from y 0 to 10, gone round at y 10.5: the ends kept, the bend kept, each leg walkable.
        let mut g = open(30);
        for r in 0..20 {
            g.set_kind(r, 6, 8);
        }
        let mut s = small_mover();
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

    /// When a range is smoothed, the pathfinder shall immediately grow a run from its start while the run's x-y length
    /// is within 0.25 of the octile distance from the start, a NaN breaking, collapse the run through the point that
    /// breaks it and go on from there. [Smooth 0x00A4C790: 0x00A4C79A-0x00A4C88D; the tolerance 0x00AE7FE8]
    #[test]
    fn a_smoothed_range_collapses_each_octile_run_through_the_point_that_breaks_it() {
        struct Case {
            name: &'static str,
            points: Vec<Vec3>,
            lo: i64,
            hi: i64,
            removed: i64,
            after: Vec<Vec3>,
        }
        // The tolerance 0.25 (0x00AE7FE8).
        let t = 0.25_f32;
        let zigzag = pts(&[(1.0, 1.0), (1.5, 1.5), (2.0, 1.0)]);
        let (a, b, c) = (flat(1.0, 1.0), flat(2.5, 1.75), flat(4.0, 2.5));
        // A 6 m detour's ends: k = trunc(6 / 2) = 3 points put back between them, 6 x 3/4, x 2/4, x 1/4 from the start
        // (Collapse 0x00A4C2A0's pointer following its inserts).
        let respaced = pts(&[
            (1.0, 1.0),
            (1.5625, 1.0),
            (3.25, 1.0),
            (5.5, 1.0),
            (7.0, 1.0),
            (7.0, 3.0),
        ]);
        #[rustfmt::skip]
        let cases = [
            Case { name: "a range of one step: nothing", points: zigzag.clone(), lo: 0, hi: 1, removed: 0, after: zigzag.clone() },
            Case { name: "a range of one step later on: nothing", points: zigzag.clone(), lo: 1, hi: 2, removed: 0, after: zigzag.clone() },
            Case { name: "a range of no step: nothing", points: zigzag.clone(), lo: 2, hi: 2, removed: 0, after: zigzag.clone() },
            Case { name: "a range backward: nothing", points: zigzag.clone(), lo: 2, hi: 0, removed: 0, after: zigzag.clone() },
            Case { name: "a whole octile chain in one", points: pts(&[(1.0, 1.0), (1.5, 1.5), (2.0, 2.0), (2.5, 2.0), (3.0, 2.0)]), lo: 0, hi: 4, removed: 3, after: pts(&[(1.0, 1.0), (3.0, 2.0)]) },
            Case { name: "a run off the octile directions breaks over the tolerance", points: vec![a, b, c, flat(4.0, 3.0), flat(4.0, 3.5)], lo: 0, hi: 4, removed: 2, after: vec![a, c, flat(4.0, 3.5)] },
            Case { name: "a detour breaks under the tolerance", points: pts(&[(1.0, 1.0), (2.0, 2.0), (3.0, 1.0), (3.0, 2.0), (3.0, 3.0)]), lo: 0, hi: 4, removed: 2, after: pts(&[(1.0, 1.0), (3.0, 1.0), (3.0, 3.0)]) },
            Case { name: "exactly the tolerance under: one run", points: pts(&[(1.0, 1.0), (1.0 + t, 1.0), (1.0 + t / 2.0, 1.0), (1.0 + 1.5 * t, 1.0)]), lo: 0, hi: 3, removed: 2, after: pts(&[(1.0, 1.0), (1.0 + 1.5 * t, 1.0)]) },
            Case { name: "a little under it: breaks at the third point", points: pts(&[(1.0, 1.0), (1.0 + 1.25 * t, 1.0), (1.0 + t / 2.0, 1.0), (1.0 + 1.5 * t, 1.0)]), lo: 0, hi: 3, removed: 1, after: pts(&[(1.0, 1.0), (1.0 + t / 2.0, 1.0), (1.0 + 1.5 * t, 1.0)]) },
            Case { name: "measured from the run's start: a zigzag breaks every second point", points: pts(&[(1.0, 1.0), (1.5, 1.5), (2.0, 1.0), (2.5, 1.5), (3.0, 1.0)]), lo: 0, hi: 4, removed: 2, after: pts(&[(1.0, 1.0), (2.0, 1.0), (3.0, 1.0)]) },
            Case { name: "a re-spaced run: the rest goes on past its points", points: pts(&[(1.0, 1.0), (4.0, 4.0), (7.0, 1.0), (7.0, 2.0), (7.0, 3.0)]), lo: 0, hi: 4, removed: -1, after: respaced },
            Case { name: "a NaN point breaks the run", points: pts(&[(1.0, 1.0), (f32::NAN, 1.0), (2.0, 1.0), (3.0, 1.0), (4.0, 1.0)]), lo: 0, hi: 4, removed: 2, after: pts(&[(1.0, 1.0), (2.0, 1.0), (4.0, 1.0)]) },
        ];
        let g = open(40);
        for case in cases {
            let mut s = small_mover();
            s.points = case.points;
            assert_eq!(s.smooth(&g, case.lo, case.hi), case.removed, "{}", case.name);
            assert_eq!(s.points, case.after, "{}", case.name);
        }
        // The rows' measures, as their names say: 3.621 against 3.354 and 0.25.
        let run = distance_2d(a, b) + distance_2d(b, c);
        assert!(f64::from(octile(a, c)) > f64::from(run) + 0.25);
    }

    /// When a corner is passed, the pathfinder shall immediately drop a duplicate, a spike or a straight corner within 2 m,
    /// and cut each edge over 3 m at its midpoint (in height too) where the cut walks straight, else drop the corner.
    /// [CutCorner 0x00A4C930: 0x00A4C965-0x00A4C998, 0x00A4CA1D-0x00A4CAE2, 0x00A4CB20-0x00A4CBCB, 0x00A4CD80-0x00A4CDF4]
    #[test]
    fn a_corner_is_dropped_when_straight_or_cut_to_the_midpoints_of_its_long_edges() {
        struct Case {
            name: &'static str,
            grid: fn() -> WalkGrid,
            points: Vec<Vec3>,
            at: [i64; 3],
            answer: (i64, bool),
            after: Vec<Vec3>,
        }
        const MIDDLE: [i64; 3] = [0, 1, 2];
        let right = pts(&[(1.0, 1.0), (7.0, 1.0), (7.0, 7.0)]);
        // The cross's least 0.01 (0x00B1B7D8) as input.
        let long = 0.01_f32 * 1024.0;
        let cross = vec![
            flat(1.0, 4.0),
            flat(1.0 + long, 4.0),
            flat(2.0 + long, 4.0 + 1.0 / 1024.0),
        ];
        let raised = vec![flat(1.0, 1.0), Vec3::new(7.0, 1.0, 2.0), Vec3::new(7.0, 7.0, 4.0)];
        let short_previous = pts(&[(6.5, 1.0), (7.0, 1.0), (7.0, 7.0)]);
        let short_next = pts(&[(1.0, 1.0), (7.0, 1.0), (7.0, 1.5)]);
        let obtuse = pts(&[(1.0, 1.0), (7.0, 1.0), (12.0, 3.0)]);
        // An edge of exactly twice the corner tolerance 1.5 (0x00B5931C).
        let e = 3.0;
        #[rustfmt::skip]
        let cases = [
            Case { name: "the next index past the points: untouched", grid: open_40, points: right.clone(), at: [0, 1, 3], answer: (0, false), after: right.clone() },
            Case { name: "a previous index under 0: untouched", grid: open_40, points: right.clone(), at: [-1, 0, 1], answer: (0, false), after: right.clone() },
            Case { name: "the corner past the points: untouched", grid: open_40, points: right.clone(), at: [1, 3, 2], answer: (0, false), after: right.clone() },
            Case { name: "a corner on its previous point: dropped", grid: open_40, points: pts(&[(1.0, 1.0), (1.0, 1.0), (5.0, 3.0)]), at: MIDDLE, answer: (0, true), after: pts(&[(1.0, 1.0), (5.0, 3.0)]) },
            Case { name: "a corner on its next point: dropped", grid: open_40, points: pts(&[(1.0, 1.0), (5.0, 3.0), (5.0, 3.0)]), at: MIDDLE, answer: (0, true), after: pts(&[(1.0, 1.0), (5.0, 3.0)]) },
            Case { name: "a duplicate before a long edge: dropped", grid: open_40, points: pts(&[(1.0, 1.0), (1.0, 1.0), (3.0, 1.0)]), at: MIDDLE, answer: (0, true), after: pts(&[(1.0, 1.0), (3.0, 1.0)]) },
            Case { name: "a spike, its outer points within the reach: dropped", grid: open_40, points: pts(&[(1.0, 1.0), (5.0, 3.0), (1.5, 1.0)]), at: MIDDLE, answer: (0, true), after: pts(&[(1.0, 1.0), (1.5, 1.0)]) },
            Case { name: "straight, its ends 2 m apart: dropped", grid: open_40, points: pts(&[(1.0, 1.0), (2.0, 1.0), (3.0, 1.0)]), at: MIDDLE, answer: (0, true), after: pts(&[(1.0, 1.0), (3.0, 1.0)]) },
            Case { name: "straight, its ends at the smooth size: dropped", grid: open_40, points: pts(&[(1.0, 1.0), (2.0, 1.0), (3.0, 1.0)]), at: MIDDLE, answer: (0, true), after: pts(&[(1.0, 1.0), (3.0, 1.0)]) },
            Case { name: "straight, its ends 3 m apart: kept", grid: open_40, points: pts(&[(1.0, 1.0), (2.5, 1.0), (4.0, 1.0)]), at: MIDDLE, answer: (0, false), after: pts(&[(1.0, 1.0), (2.5, 1.0), (4.0, 1.0)]) },
            Case { name: "straight, its ends past the smooth size: kept", grid: open_40, points: pts(&[(1.0, 1.0), (2.0, 1.0), (3.5, 1.0)]), at: MIDDLE, answer: (0, false), after: pts(&[(1.0, 1.0), (2.0, 1.0), (3.5, 1.0)]) },
            Case { name: "a cross of the float 0.01 is straight: its far ends keep it", grid: open_40, points: cross.clone(), at: MIDDLE, answer: (0, false), after: cross.clone() },
            Case { name: "two long edges: cut to both midpoints", grid: open_40, points: right.clone(), at: MIDDLE, answer: (2, true), after: pts(&[(1.0, 1.0), (4.0, 1.0), (7.0, 4.0), (7.0, 7.0)]) },
            Case { name: "the midpoints halfway in height", grid: open_40, points: raised, at: MIDDLE, answer: (2, true), after: vec![flat(1.0, 1.0), Vec3::new(4.0, 1.0, 1.0), Vec3::new(7.0, 4.0, 3.0), Vec3::new(7.0, 7.0, 4.0)] },
            Case { name: "only the previous edge long: its midpoint for the corner", grid: open_40, points: pts(&[(1.0, 1.0), (7.0, 1.0), (7.0, 1.0 + e)]), at: MIDDLE, answer: (1, true), after: pts(&[(1.0, 1.0), (4.0, 1.0), (7.0, 1.0 + e)]) },
            Case { name: "only the next edge long: its midpoint for the corner", grid: open_40, points: pts(&[(7.0 - e, 1.0), (7.0, 1.0), (7.0, 7.0)]), at: MIDDLE, answer: (1, true), after: pts(&[(7.0 - e, 1.0), (7.0, 4.0), (7.0, 7.0)]) },
            Case { name: "short edges whose ends see each other: dropped", grid: open_40, points: pts(&[(1.0, 1.0), (3.0, 1.0), (3.0, 3.0)]), at: MIDDLE, answer: (0, true), after: pts(&[(1.0, 1.0), (3.0, 3.0)]) },
            Case { name: "blocked, a previous edge under the setback's least: kept", grid: wall_on_a_short_previous_edge, points: short_previous.clone(), at: MIDDLE, answer: (0, false), after: short_previous.clone() },
            Case { name: "blocked, a next edge under the setback's least: kept", grid: wall_on_a_short_next_edge, points: short_next.clone(), at: MIDDLE, answer: (0, false), after: short_next.clone() },
            Case { name: "blocked and obtuse: kept", grid: wall_on_an_obtuse_cut, points: obtuse.clone(), at: MIDDLE, answer: (0, false), after: obtuse.clone() },
        ];
        for case in cases {
            let g = (case.grid)();
            let mut s = small_mover();
            s.points = case.points;
            let [prev, cur, next] = case.at;
            assert_eq!(s.corner_pass(&g, prev, cur, next, CORNER), case.answer, "{}", case.name);
            assert_eq!(s.points, case.after, "{}", case.name);
        }
        // The rows' scenes, as their names say.
        assert_eq!((cross[2].y - cross[1].y) * (cross[1].x - cross[0].x), 0.01_f32);
        let s = small_mover();
        let (a2, b, c2) = (short_previous[0], short_previous[1], flat(7.0, 4.0));
        let g = wall_on_a_short_previous_edge();
        assert!(!s.walks(&g, a2, c2) && !is_obtuse_turn(a2, b, c2) && distance_2d(a2, b) < 0.55);
        let (a2, b, c2) = (flat(4.0, 1.0), short_next[1], short_next[2]);
        let g = wall_on_a_short_next_edge();
        assert!(!s.walks(&g, a2, c2) && !is_obtuse_turn(a2, b, c2));
        assert!(distance_2d(a2, b) >= 0.55 && distance_2d(b, c2) < 0.55);
        let (a2, b, c2) = (flat(4.0, 1.0), obtuse[1], flat(9.5, 2.0));
        assert!(!wall_on_an_obtuse_cut().direct(a2.xy(), c2.xy(), small()) && is_obtuse_turn(a2, b, c2));
        // A larger mover drops and cuts the same.
        let mut s = Smoother::new(Mover { size: 1.0, ..small() }, true);
        s.points = right.clone();
        assert_eq!(s.corner_pass(&open(40), 0, 1, 2, CORNER), (2, true));
        assert!(distance_2d(s.points[1], flat(4.0, 1.0)) < 1e-4 && distance_2d(s.points[2], flat(7.0, 4.0)) < 1e-4);
    }

    /// If a corner's cut is blocked and the turn is not obtuse, then the pathfinder shall immediately set the corner
    /// 0.5 m in from it on each edge at least 0.55 m long, both points at the corner's height. [CutCorner 0x00A4C930:
    /// 0x00A4CC46-0x00A4CD6E; the setback 0x00AE70F8, its least 0x00B2B578]
    #[test]
    fn a_corner_whose_cut_is_blocked_is_rounded_by_setback_points_that_keep_the_corners_height() {
        // One kind 8 cell on the cut from (4, 1) to (7, 4), at x 5.5 to 6 and y 2.5 to 3.
        let mut g = open(40);
        g.set_kind(5, 11, 8);
        let mut s = small_mover();
        s.points = pts(&[(1.0, 1.0), (7.0, 1.0), (7.0, 7.0)]);
        /// Fixture: the corner's height, which both setback points keep (0x00A4CC4E, 0x00A4CCB1).
        const CORNER_HEIGHT: f32 = 0.75;
        s.points[1].z = CORNER_HEIGHT;
        assert!(!s.walks(&g, flat(4.0, 1.0), flat(7.0, 4.0)));
        // Only the added count is set (0x00A4CD6E): the changed flag stays 0.
        assert_eq!(s.corner_pass(&g, 0, 1, 2, CORNER), (1, false));
        assert_eq!(s.points.len(), 4);
        // The first 0.5 m short of the corner on the way from the previous midpoint (4, 1), the second on the way from the
        // corner toward the next midpoint (7, 4), 0.5 m short of it (0x00A4CCB1).
        /// Fixture: where the first setback point falls, by the rule above.
        const FIRST: Vec3 = Vec3::new(6.5, 1.0, 0.0);
        /// Fixture: where the second does.
        const SECOND: Vec3 = Vec3::new(7.0, 3.5, 0.0);
        /// Fixture: how close the points must be.
        const CLOSE: f32 = 1e-3;
        assert!(distance_2d(s.points[1], FIRST) < CLOSE, "{:?}", s.points);
        assert!(distance_2d(s.points[2], SECOND) < CLOSE, "{:?}", s.points);
        assert_eq!((s.points[1].z, s.points[2].z), (CORNER_HEIGHT, CORNER_HEIGHT));
    }

    /// When the corner pass runs over its window, the pathfinder shall immediately pass each corner from W.44 + 1 to
    /// short of min(W.30, W.44 + 11, the count), stepping past points it added and the point after one it dropped.
    /// [CutCornersInWindow 0x00A4D030: 0x00A4D062-0x00A4D0F7; CornerPass 0x00A4D110 with the tolerance 1.5, 0x00B5931C]
    #[test]
    fn the_corner_pass_works_its_window_from_one_past_the_follower() {
        struct Case {
            name: &'static str,
            points: Vec<Vec3>,
            tail: i64,
            follower: usize,
            after: Vec<Vec3>,
        }
        let eight = packed(8);
        let six = packed(6);
        // Edges of twice the corner tolerance 1.5 (0x00B5931C), and half a metre more.
        let e = 3.0;
        let over = 3.5;
        let half = over / 2.0;
        #[rustfmt::skip]
        let cases = [
            Case { name: "stops at the tail: only corner 1 of the removable ones", points: on_line(&eight), tail: 3, follower: 0, after: on_line(&without(&eight, 1)) },
            Case { name: "capped eleven past the follower: corner 10 kept", points: on_line(&one_removable(10)), tail: 19, follower: 0, after: on_line(&one_removable(10)) },
            Case { name: "capped eleven past the follower: corner 9 dropped", points: on_line(&one_removable(9)), tail: 19, follower: 0, after: on_line(&without(&one_removable(9), 9)) },
            Case { name: "from one past the follower, stepping past the point after a dropped one", points: on_line(&eight), tail: 7, follower: 3, after: on_line(&[eight[0], eight[1], eight[2], eight[3], eight[5], eight[7]]) },
            Case { name: "past a corner cut to both midpoints, the next corner untouched", points: pts(&[(1.0, 1.0), (7.0, 1.0), (7.0, 7.0), (13.0, 7.0)]), tail: 4, follower: 0, after: pts(&[(1.0, 1.0), (4.0, 1.0), (7.0, 4.0), (7.0, 7.0), (13.0, 7.0)]) },
            Case { name: "the end pulled back to the count as corners go", points: on_line(&six), tail: 6, follower: 0, after: on_line(&[six[0], six[2], six[4], six[5]]) },
            Case { name: "a window of under three points: nothing", points: on_line(&six), tail: 2, follower: 0, after: on_line(&six) },
            Case { name: "edges of exactly 3 m: the corner dropped whole", points: pts(&[(1.0, 1.0), (1.0 + e, 1.0), (1.0 + e, 1.0 + e)]), tail: 3, follower: 0, after: pts(&[(1.0, 1.0), (1.0 + e, 1.0 + e)]) },
            Case { name: "edges over 3 m: cut at the midpoints", points: pts(&[(1.0, 1.0), (1.0 + over, 1.0), (1.0 + over, 1.0 + over)]), tail: 3, follower: 0, after: pts(&[(1.0, 1.0), (1.0 + half, 1.0), (1.0 + over, 1.0 + half), (1.0 + over, 1.0 + over)]) },
        ];
        let g = open(40);
        for case in cases {
            let mut s = small_mover();
            s.points = case.points;
            s.tail = case.tail;
            s.follow(case.follower);
            s.corner_window(&g);
            assert_eq!(s.points, case.after, "{}", case.name);
        }
    }

    /// When the corner pass has run, the pathfinder shall immediately count it in W.40 and, where nothing changed or W.40
    /// is over 10, move W.3C on 5 (to W.30 at most, as shifted) and reset W.40. [internal; CornerPass 0x00A4D110:
    /// 0x00A4D154, 0x00A4D181-0x00A4D1D0; CutCornersInWindow 0x00A4D030: 0x00A4D0E3]
    #[test]
    fn the_corner_pass_settles_five_on_when_nothing_changed_or_on_its_eleventh_iteration() {
        struct Case {
            name: &'static str,
            xs: Vec<f32>,
            tail: i64,
            settled: i64,
            iterations: i64,
            settled_after: i64,
            iterations_after: i64,
        }
        #[rustfmt::skip]
        let cases = [
            Case { name: "nothing changed: on 5, the count reset", xs: spaced(10), tail: 9, settled: 0, iterations: 3, settled_after: 5, iterations_after: 0 },
            Case { name: "nothing changed from 1", xs: spaced(10), tail: 9, settled: 1, iterations: 7, settled_after: 6, iterations_after: 0 },
            Case { name: "nothing changed, no further than the tail", xs: spaced(10), tail: 9, settled: 6, iterations: 0, settled_after: 9, iterations_after: 0 },
            Case { name: "a window of under three points settles", xs: packed(6), tail: 2, settled: 0, iterations: 0, settled_after: 2, iterations_after: 0 },
            Case { name: "a change counts an iteration", xs: packed(10), tail: 9, settled: 0, iterations: 3, settled_after: 0, iterations_after: 4 },
            Case { name: "a change from 2: the third", xs: packed(8), tail: 7, settled: 0, iterations: 2, settled_after: 0, iterations_after: 3 },
            Case { name: "a change leaves W.3C", xs: packed(8), tail: 7, settled: 2, iterations: 0, settled_after: 2, iterations_after: 1 },
            Case { name: "a change on the tenth: not yet", xs: packed(20), tail: 19, settled: 0, iterations: 9, settled_after: 0, iterations_after: 10 },
            Case { name: "a change on the eleventh settles", xs: packed(20), tail: 19, settled: 0, iterations: 10, settled_after: 5, iterations_after: 0 },
            Case { name: "on the eleventh, no further than the shifted tail", xs: packed(20), tail: 19, settled: 8, iterations: 10, settled_after: 10, iterations_after: 0 },
        ];
        let g = open(40);
        for case in cases {
            let mut s = small_mover();
            s.points = on_line(&case.xs);
            s.tail = case.tail;
            s.settled = case.settled;
            s.iterations = case.iterations;
            s.corner_window(&g);
            assert_eq!(
                (s.settled, s.iterations),
                (case.settled_after, case.iterations_after),
                "{}",
                case.name
            );
        }
        // Corners 1, 3, ..., 17 of twenty go: nine removed, the tail 19 shifted to 10.
        let mut s = small_mover();
        s.points = on_line(&packed(20));
        s.tail = 19;
        s.corner_window(&g);
        assert_eq!(s.tail, 10);
    }

    /// When the corner pass changes the point count, the pathfinder shall immediately shift W.30 and W.34 by the change,
    /// so they stay on their points. [internal; CornerPass 0x00A4D110: 0x00A4D181-0x00A4D1B0]
    #[test]
    fn the_corner_pass_shifts_the_tail_and_the_run_end_by_the_points_removed() {
        let g = open(40);
        let xs = packed(8);
        let mut s = small_mover();
        s.points = on_line(&xs);
        s.tail = 7;
        s.run_end = 7;
        s.follow(3);
        s.corner_window(&g);
        // Corners 4 and 6 go (the window's row "from one past the follower").
        assert_eq!((s.tail, s.run_end), (5, 5));
        assert_eq!(s.points[5], on_line(&[xs[7]])[0]);
    }

    /// When the driver's call reaches an unsettled corner pass, the pathfinder shall make that call a pass, with or
    /// without a change, and run no leg. [internal; CornerPass 0x00A4D110: 0x00A4D1DA; Step 0x00A4E1B0]
    #[test]
    fn a_corner_pass_is_always_a_pass() {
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

    /// When the driver slides the window, the pathfinder shall immediately smooth from W.30 through min(W.30 + 10, the
    /// last point), the points after left as they were. [SmoothWindow 0x00A4CE40: 0x00A4CE6D-0x00A4CE93; Step 0x00A4E1B0]
    #[test]
    fn the_window_smooths_ten_points_past_the_tail_at_most() {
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
        // The last point exactly tail + 10, and one short of it: smoothed through it.
        for count in [11, 6] {
            let line = quarter_line(count);
            let mut s = small_mover();
            s.points = line.clone();
            assert!(!s.step(&g, 0, false, false));
            assert_eq!(s.points, vec![line[0], line[count - 1]], "{count} points");
            assert_eq!(s.tail, 1, "{count} points");
        }
    }

    /// When the window has slid, the pathfinder shall immediately set W.30 and W.34 to its end less what Smooth removed
    /// and pull W.3C back to that W.30 only where it is past it. [internal; SmoothWindow 0x00A4CE40: 0x00A4CEA9-0x00A4CEC8]
    #[test]
    fn a_slid_window_sets_its_marks_to_its_end_less_the_points_removed() {
        let g = open(40);
        let mut s = small_mover();
        s.points = quarter_line(20);
        // A tail at the follower's waypoint (lead 0) and short of the last point: the window slides.
        s.tail = 3;
        s.run_end = 7;
        s.follow(3);
        assert_eq!(s.clone().smooth(&g, 3, 13), 9, "3..=13 smoothed: nine go");
        assert!(!s.step(&g, 0, false, false));
        assert_eq!((s.tail, s.run_end), (4, 4), "13 less 9");
        struct Case {
            name: &'static str,
            settled: i64,
            settled_after: i64,
        }
        #[rustfmt::skip]
        let cases = [
            Case { name: "past the new tail: pulled back to it", settled: 15, settled_after: 1 },
            Case { name: "behind it: kept", settled: 0, settled_after: 0 },
            Case { name: "at it exactly: kept", settled: 1, settled_after: 1 },
        ];
        for case in cases {
            let mut s = small_mover();
            s.points = quarter_line(20);
            s.settled = case.settled;
            assert!(!s.step(&g, 0, false, false), "{}", case.name);
            assert_eq!((s.tail, s.settled), (1, case.settled_after), "{}", case.name);
        }
    }

    /// When the driver slides the window, the pathfinder shall make that call a pass whatever the slice, the path done or
    /// not, and with nothing to smooth. [internal; SmoothWindow 0x00A4CE40: 0x00A4CEBE, 0x00A4CECD; Step 0x00A4E1B0]
    #[test]
    fn a_window_slide_is_always_a_pass() {
        struct Case {
            name: &'static str,
            slice: usize,
            done: bool,
        }
        #[rustfmt::skip]
        let cases = [
            Case { name: "an even slice, not done", slice: 0, done: false },
            Case { name: "an odd slice, not done", slice: 1, done: false },
            Case { name: "an even slice, done", slice: 0, done: true },
            Case { name: "an odd slice, done", slice: 1, done: true },
        ];
        let g = open(40);
        for case in cases {
            let mut s = small_mover();
            s.points = quarter_line(20);
            assert!(!s.step(&g, case.slice, case.done, false), "{}", case.name);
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

    /// When the driver collapses the tail, the pathfinder shall immediately collapse W.30 through W.34 (the last point
    /// for a done path), set W.34 back by the net count and W.30 to it. [CollapseTail 0x00A4C5E0: 0x00A4C5E5-0x00A4C604;
    /// TailCollapsible 0x00A4CEE0]
    #[test]
    fn a_collapsed_tail_goes_down_to_its_ends_and_the_window_moves_to_its_end() {
        let g = open(40);
        let line = quarter_line(10);
        let mut s = at_tail(line.clone(), 3, 3, 3);
        assert!(!s.step(&g, 1, true, false));
        let mut want = line[..=3].to_vec();
        want.push(line[9]);
        assert_eq!(s.points, want);
        assert_eq!((s.tail, s.run_end), (9 - 5, 9 - 5));
        assert_eq!(s.points[s.run_end as usize], line[9]);
        // A tail from (1.75, 1) to (12, 1): the ends more than twice SMOOTH_SIZE apart are re-spaced, the count negative.
        let mut points = quarter_line(4);
        let end = Vec3::new(12.0, 1.0, 0.0);
        points.extend([Vec3::new(7.0, 1.2, 0.0), end]);
        let mut s = at_tail(points, 3, 3, 3);
        assert_eq!(
            s.clone().collapse(&g, 3, 5),
            -4,
            "10.25 m: five put back for one removed"
        );
        assert!(!s.step(&g, 1, true, false));
        assert_eq!(s.run_end, 9, "5 on by 4");
        assert_eq!(s.points[s.run_end as usize], end);
    }

    /// When the tail has been collapsed, the pathfinder shall immediately pull W.3C back to the new W.30 only where it is
    /// past it. [internal; CollapseTail 0x00A4C5E0: 0x00A4C602-0x00A4C615]
    #[test]
    fn a_collapsed_tail_pulls_the_corner_mark_back_only_when_past_it() {
        struct Case {
            name: &'static str,
            count: usize,
            tail: i64,
            settled: i64,
            tail_after: i64,
            settled_after: i64,
        }
        #[rustfmt::skip]
        let cases = [
            Case { name: "past the new tail, settled by the lead: pulled back", count: 10, tail: 3, settled: 8, tail_after: 4, settled_after: 4 },
            Case { name: "behind it: kept", count: 10, tail: 3, settled: 3, tail_after: 4, settled_after: 3 },
            Case { name: "at it exactly: kept", count: 12, tail: 6, settled: 7, tail_after: 7, settled_after: 7 },
        ];
        let g = open(40);
        for case in cases {
            let mut s = at_tail(quarter_line(case.count), case.tail, case.tail, case.settled);
            assert!(!s.step(&g, 1, true, false), "{}", case.name);
            assert_eq!(
                (s.tail, s.settled),
                (case.tail_after, case.settled_after),
                "{}",
                case.name
            );
        }
    }

    /// When the driver collapses the tail, the pathfinder shall make that call a pass whatever the slice and with a range
    /// under two steps that collapses nothing. [internal; CollapseTail 0x00A4C5E0: 0x00A4C60C, 0x00A4C618]
    #[test]
    fn a_tail_collapse_is_always_a_pass() {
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

    /// If an unfinished path's tail bends, then the pathfinder shall collapse it only through the run's end it was given,
    /// the bend after it kept. [CollapseTail 0x00A4C5E0; TailCollapsible 0x00A4CEE0: 0x00A4CFBF, 0x00A4CFCA]
    #[test]
    fn an_unfinished_bending_tail_is_collapsed_through_its_run_end_alone() {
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

    /// When a done path is driven with no walker following it, the pathfinder shall settle it to a line from its start to
    /// its goal, the zigzag between them gone. [Step 0x00A4E1B0; leg 0x00A4C630, RunLeg 0x00A4D1F0]
    #[test]
    fn the_driver_runs_a_leg_on_an_even_slice_and_settles_a_done_path_to_its_ends() {
        let g = open(40);
        let mut s = Smoother::new(large(), true);
        s.leg(
            &g,
            pts(&[(1.0, 1.0), (1.5, 1.5), (2.0, 1.0), (2.5, 1.5), (3.0, 1.0)]),
            Some(Vec3::new(3.5, 1.0, 0.0)),
        );
        settle_unfollowed(&mut s, &g, 100);
        // The zigzag is gone and what is left is on the line, goal last (a collinear point may stay, as no pass drops
        // one that is farther than the size from its neighbours).
        assert!(s.points.len() <= 3, "{:?}", s.points);
        assert!(s.points.iter().all(|p| p.y == 1.0));
        assert_eq!(s.points[0], Vec3::new(1.0, 1.0, 0.0));
        assert_eq!(*s.points.last().expect("goal"), Vec3::new(3.5, 1.0, 0.0));
    }

    /// When the last leg is made, the pathfinder shall append its exact goal after the leg's own smoothing, so the leg
    /// keeps its knee until the driver's later calls take the goal in and cut it. [RunLeg 0x00A4D1F0: 0x00A4D888; Step
    /// 0x00A4E1B0]
    #[test]
    fn the_exact_goal_is_appended_after_the_legs_smoothing_and_the_driver_takes_it_in_afterwards() {
        let g = open(40);
        let mut s = Smoother::new(large(), true);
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

    /// Whenever a done path's walker stands at its start, the pathfinder shall never answer the path's smoothing finished;
    /// it finishes once the walker is at the end, the goal last. [Step 0x00A4E1B0: W.44 at its head; IsSmoothingDone
    /// 0x00A4C4A0; ShouldCollapseTail 0x00A4BA70]
    #[test]
    fn a_done_path_settles_only_as_its_walker_walks_it() {
        let g = open(60);
        let mut s = Smoother::new(large(), true);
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

    /// When a long done path is driven with no walker following it, the pathfinder shall settle it only with the window
    /// at its end and the corner pass settled, its first run shortened, its far end as it was. [Step 0x00A4E1B0;
    /// ShouldCollapseTail 0x00A4BA70]
    #[test]
    fn a_long_done_path_is_settled_only_when_the_window_is_at_its_end_and_the_corner_pass_settled() {
        let g = open(60);
        let mut s = Smoother::new(large(), true);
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
        assert!(s.tail >= s.len() - 1 && s.corner_settled());
        assert_eq!(*s.points.last().expect("goal"), Vec3::new(40.0, 11.0, 0.0));
        // The window took the first run in and shortened it; the far end is left as it was.
        assert!(s.points.len() < list.len(), "{:?}", s.points);
        assert_eq!(s.points[s.points.len() - 2], Vec3::new(39.25, 12.0, 0.0));
    }

    /// When the corner pass may not be taken, the pathfinder shall slide the window on that call, unless the far-goal
    /// byte is set; a straight line slid is its two ends. [Step 0x00A4E1B0: 0x00A4E303; CanCornerPass 0x00A4C580;
    /// SlideWindow 0x00A4CE40]
    #[test]
    fn the_driver_slides_the_window_where_can_corner_pass_answers_false_unless_far() {
        let g = open(30);
        let line = pts(&[(1.0, 1.0), (2.0, 1.0), (3.0, 1.0), (4.0, 1.0), (5.0, 1.0)]);
        let mut s = small_mover();
        s.points = line.clone();
        assert!(!s.can_corner_pass());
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
        s.tail = 3;
        assert!(s.step(&g, 0, false, false));
        assert_eq!(s.points, line);
    }

    /// When a path no walker follows has its window at the end, the pathfinder shall take it as settled exactly when
    /// W.3C is more than 5 points past W.44. [internal; ShouldCollapseTail 0x00A4BA70; `is_settled_unfollowed`]
    #[test]
    fn an_unfollowed_path_with_its_window_at_the_end_settles_by_the_corner_settled_test() {
        let ten: Vec<(f32, f32)> = (0..10).map(|i| (1.0 + i as f32, 1.0)).collect();
        let mut s = corner(9, 6, 0);
        s.points = pts(&ten);
        assert!(s.is_settled_unfollowed());
        let mut s = corner(9, 5, 0);
        s.points = pts(&ten);
        assert!(!s.is_settled_unfollowed());
    }

    /// When the driver is called, the pathfinder shall immediately take W.44 as the larger of itself and the follower's
    /// next waypoint, and 0 before the setup. [internal; Step 0x00A4E1B0: 0x00A4E1D3-0x00A4E1E6, 0x00A4E287]
    #[test]
    fn the_follower_mark_only_moves_on_and_is_zeroed_before_the_setup() {
        let mut s = small_mover();
        s.follow(5);
        assert_eq!(s.base, 5);
        s.follow(2);
        assert_eq!(s.base, 5, "never back");
        s.follow(7);
        assert_eq!(s.base, 7);
        s.forget_follower();
        assert_eq!(s.base, 0);
        s.follow(3);
        assert_eq!(s.base, 3, "taken afresh after the setup");
    }

    /// When the driver may pass the corner, the pathfinder shall run a leg on an even call of a path not done and the
    /// unsettled corner pass on an odd one. [internal; Step 0x00A4E1B0: 0x00A4E31D-0x00A4E330, 0x00A4E37B]
    #[test]
    fn an_even_call_on_a_path_not_done_is_a_leg_and_an_odd_one_a_pass() {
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

    /// If the far-goal byte is set, then the pathfinder shall make no corner or tail pass: an odd call runs a leg for a
    /// path not done and answers 3 for a done one, the points untouched. [internal; Step 0x00A4E1B0: 0x00A4E332-0x00A4E390]
    #[test]
    fn the_far_goal_byte_skips_the_passes_and_a_done_path_answers_3() {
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

    /// If the corner pass is settled and the tail is not collapsible, then the pathfinder shall make no pass: a path not
    /// done runs a leg and a done one answers 3, its points and window as they were. [internal; Step 0x00A4E1B0:
    /// 0x00A4E360-0x00A4E390; ShouldCollapseTail 0x00A4BA70; TailCollapsible 0x00A4CEE0]
    #[test]
    fn with_no_pass_to_make_a_path_not_done_runs_a_leg_and_a_done_one_answers_3() {
        let g = open(40);
        let line = quarter_line(10);
        // The window's start at the last point, W.3C six past the follower: settled by the lead, short of the end.
        let mut s = at_tail(line.clone(), 9, 9, 6);
        assert!(!s.is_smoothing_done(false));
        assert!(s.step(&g, 1, false, false), "not done: a leg");
        assert_eq!((s.points.clone(), s.tail, s.settled), (line.clone(), 9, 6));
        let mut s = at_tail(line.clone(), 9, 9, 6);
        assert!(!s.step(&g, 1, true, false), "done: the 3");
        assert_eq!((s.points.clone(), s.tail, s.settled), (line.clone(), 9, 6));
        assert_eq!(s.iterations, 0, "no corner pass");
    }

    /// Whenever a path is done and not settled, the pathfinder shall never run a leg, on even calls and odd, the far-goal
    /// byte clear or set. [internal; Step 0x00A4E1B0: 0x00A4E1F0 onward with +1 set]
    #[test]
    fn a_done_path_never_runs_a_leg() {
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
