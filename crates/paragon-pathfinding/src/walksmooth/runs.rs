use super::{SMOOTH_SIZE, Smoother, TOLERANCE, distance_2d, far, octile};
use crate::grid::WalkGrid;
use paragon_math::math::Vec3;

// Smooth (0x00A4C821) and TailCollapsible (0x00A4CFA7) keep the bounds on the x87 stack, each rounded to 24 bits (the
// game thread's precision since `CreateDevice` 0x00865D67, no FPU_PRESERVE). The upper comparison breaks only when
// ordered (TEST AH, 0x41; JZ). The lower comparison also breaks on NaN (TEST AH, 0x1; JNZ).
fn breaks_octile_run(length: f32, octile: f32) -> bool {
    let (over, under) = (length + TOLERANCE, length - TOLERANCE);
    octile > over || octile < under || octile.is_nan() || under.is_nan()
}

impl Smoother {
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
            let start = self.waypoint(lo);
            let mut prev = self.waypoint(lo + 1);
            let mut run = distance_2d(start, prev);
            let mut i = lo + 2;
            while i <= hi {
                let cur = self.waypoint(i);
                run += distance_2d(prev, cur);
                if breaks_octile_run(run, octile(start, cur)) {
                    let r = self.collapse(grid, lo, i);
                    total += r;
                    (lo, hi) = (i - r, hi - r);
                    continue 'again;
                }
                prev = cur;
                i += 1;
            }
            return total + self.collapse(grid, lo, hi);
        }
    }

    /// `Pathfinding::Pathfinder::Collapse` (0x00A4C2A0) over `lo..=hi`: the net points removed (negative if re-spacing
    /// added more). A range of fewer than two steps is left alone. Where the straight walk between the ends passes, the
    /// points between them go, and ends more than twice [`SMOOTH_SIZE`] apart in x and y get `k = trunc(Distance2D /
    /// SMOOTH_SIZE)` points put back between them, each inserted next to `p0`. The exe reads the far end through a
    /// pointer into the vector (`GetWaypoint(first + 1)` held in EDI at 0x00A4C3A6, `fld [edi]`, `[edi+4]`, `[edi+8]`
    /// reloaded each pass at 0x00A4C3DD, 0x00A4C40A, 0x00A4C41C, the back-jump at 0x00A4C442 to 0x00A4C3D6), and each
    /// insert at `first + 1` shifts the vector under it: from the second pass on that slot holds the point just
    /// inserted. So the points are `q_j = q_(j-1) - (q_(j-1) - p0) * j / (k + 1)` from `q_0 = p1`, bunched toward `p0`,
    /// not evenly spaced: a 10 m run gets points 0.15, 0.93, 2.78, 5.56 and 8.33 m from `p0`. Where the exe's insert
    /// reallocates (more put back than erased, past the vector's capacity) both pointers dangle, which is the exe's
    /// undefined behaviour; Paragon, which does not model the capacity, keeps the in-place rule throughout. Where the
    /// walk does not pass, the range is split at `hi - n / 2` and each half collapsed, the second shifted by what the
    /// first removed.
    ///
    /// The exe has no guard on a range outside the vector (Path::GetWaypoint 0x00A47620 hands it the zero vector
    /// there); its callers (Smooth 0x00A4C790, CollapseTail 0x00A4C5E0) pass indices of points, so that case is not
    /// ported and such a range is left alone here.
    pub fn collapse(&mut self, grid: &WalkGrid, lo: i64, hi: i64) -> i64 {
        let n = hi - lo;
        if n < 2 || hi >= self.len() || lo < 0 {
            return 0;
        }
        let (p0, p1) = (self.points[lo as usize], self.points[hi as usize]);
        if self.walks(grid, p0, p1) {
            let added = if far(p0, p1, 2.0 * SMOOTH_SIZE) {
                (distance_2d(p0, p1) / SMOOTH_SIZE) as i64
            } else {
                0
            };
            let removed = n - 1 - added;
            let old_len = self.points.len();
            let new_len = (self.len() - removed) as usize;
            let suffix = lo as usize + 1 + added as usize;
            // Resize once and shift the suffix in a single move instead of draining and inserting k times.
            if new_len > old_len {
                self.points.resize(new_len, Vec3::ZERO);
            }
            if suffix != hi as usize {
                self.points.copy_within(hi as usize..old_len, suffix);
            }
            self.points.truncate(new_len);

            // Write backwards in the order the exe inserts. The count and step are floats (0x00A4C3D2, 0x00A4C3EC), and
            // each point is worked from the one inserted before it (0x00A4C3D6..0x00A4C42C), each subtraction, product
            // and quotient rounded to 24 bits on the game thread (`CreateDevice` 0x00865D67, no FPU_PRESERVE).
            let count = (added + 1) as f32;
            let mut previous = p1;
            for step in 1..=added {
                let j = step as f32;
                let toward = |a: f32, b: f32| b - (b - a) * j / count;
                previous = Vec3::new(
                    toward(p0.x, previous.x),
                    toward(p0.y, previous.y),
                    toward(p0.z, previous.z),
                );
                self.points[suffix - step as usize] = previous;
            }
            return removed;
        }
        let mid = hi - n / 2;
        let r1 = self.collapse(grid, lo, mid);
        r1 + self.collapse(grid, mid - r1, hi - r1)
    }

    /// Pathfinder::TailCollapsible (0x00A4CEE0; its tail length is `ComputeTailLength`, 0x00A4C8A0: the x/y distances
    /// from the tail on): whether the tail is no longer one octile chain (or is done and must be collapsed). It has no
    /// guard for an empty vector or a tail past the end: a missing waypoint is the zero vector, and with none the
    /// length is 0 and the run's end -1 (0x00A4CF1F, 0x00A4CF68). The length the exe keeps at +0x38 (AppendCellPath
    /// 0x00A4C630 adds to it as it appends, SlideWindow 0x00A4CE40 sets it to -1.0) is read only here, just after
    /// ComputeTailLength has written it afresh, so it is not kept.
    pub(super) fn tail_collapsible(&mut self, done: bool) -> bool {
        let n = self.len();
        if done && self.tail < n - 1 {
            self.run_end = n - 1;
            return true;
        }
        let tail_pt = self.waypoint(self.tail);
        let mut length = 0.0f32;
        if self.tail + 1 < n {
            let mut prev = tail_pt;
            for i in self.tail + 1..n {
                let cur = self.waypoint(i);
                length += distance_2d(prev, cur);
                prev = cur;
            }
        }
        if breaks_octile_run(length, octile(tail_pt, self.waypoint(n - 1))) {
            true
        } else {
            self.run_end = n - 1;
            false
        }
    }
}
