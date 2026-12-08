use super::geometry::is_obtuse_turn;
use super::{SMOOTH_SIZE, Smoother, distance_2d, far};
use crate::grid::WalkGrid;
use paragon_math::math::Vec3;

/// The corner pass's tolerance (0x00A4D110 passes 1.5); an edge over twice it is cut at its midpoint.
pub(super) const CORNER: f32 = 1.5;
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

impl Smoother {
    /// `Pathfinding::Pathfinder::CutCorner` (0x00A4C930) on `prev`, `cur`, `next` with tolerance `tol`: the points it
    /// added and whether it changed anything. A duplicate or a spike at `cur` goes; a straight corner goes unless its
    /// outer points are over [`SMOOTH_SIZE`] apart. Otherwise each edge over twice `tol` is cut at its midpoint, and
    /// where the straight walk between the cut's ends passes, they take `cur`'s place (or `cur` goes, with neither
    /// cut). A blocked cut of a corner that is not obtuse (`Pathfinding::IsObtuseTurn` 0x00A4BB00) whose edges are both
    /// at least [`SETBACK_MIN`] long sets `cur` [`SETBACK`] in from its ends on each edge: the exe writes the point on
    /// the next side over `cur` and inserts the one on the previous side before it (0x00A4CD5C, 0x00A4CD69).
    ///
    /// Left as they are: the exe writes its two results only once the indices are in range (0x00A4C9A4), where this
    /// returns `(0, false)`, and its one caller (`CutCornersInWindow` 0x00A4D030) passes indices of points; and a
    /// midpoint is `a - (a - b) * 0.5` there (0x00A4CB20, 0x00A4CB97) and `(a + b) * 0.5` here, the same float for any
    /// coordinates of a level.
    pub(super) fn corner_pass(&mut self, grid: &WalkGrid, prev: i64, cur: i64, next: i64, tol: f32) -> (i64, bool) {
        let n = self.len();
        if prev < 0 || cur < 0 || next < 0 || prev >= n || cur >= n || next >= n {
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
        // value compared with a double (0x00A4CA68 to 0x00A4CAC2). Only an ordered "under" is straight: `TEST AH, 0x5;
        // JP` takes the unordered compare to the turn's code with the greater and the equal.
        let w = |v: f32| f64::from(v);
        let cross = ((w(b.y) - w(a.y)) * (w(c.x) - w(b.x)) - (w(c.y) - w(b.y)) * (w(b.x) - w(a.x))) as f32;
        if f64::from(cross.abs()) < COLLINEAR_CROSS {
            if far(a, c, SMOOTH_SIZE) {
                return (0, false);
            }
            self.points.remove(cur as usize);
            return (0, true);
        }
        let cut_a = far(a, b, 2.0 * tol);
        let cut_c = far(c, b, 2.0 * tol);
        let a2 = if cut_a { (a + b) * 0.5 } else { a };
        let c2 = if cut_c { (b + c) * 0.5 } else { c };
        if self.walks(grid, a2, c2) {
            match (cut_a, cut_c) {
                (true, true) => {
                    self.points[cur as usize] = a2;
                    // At the supplied next index (0x00A4CDD1 to 0x00A4CDD6).
                    self.points.insert(next as usize, c2);
                }
                (true, false) => self.points[cur as usize] = a2,
                (false, true) => self.points[cur as usize] = c2,
                (false, false) => {
                    self.points.remove(cur as usize);
                }
            }
            return (i64::from(cut_a) + i64::from(cut_c), true);
        }
        if is_obtuse_turn(a2, b, c2) {
            return (0, false);
        }
        // The fraction `(d - 0.5) / d` of an edge at least SETBACK_MIN long (so never 0), on the x87 stack and stored
        // as a float (0x00A4CC9F to 0x00A4CCAD); only an edge under it ends the pass (`TEST AH, 0x5; JNP` at 0x00A4CC8E
        // and 0x00A4CD05 leaves on the ordered "under" alone).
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
    pub(super) fn corner_window(&mut self, grid: &WalkGrid) {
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
}
