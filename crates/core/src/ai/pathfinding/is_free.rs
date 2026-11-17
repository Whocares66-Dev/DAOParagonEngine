//! `Pathfinding::World`'s end tests: `CircleClear` and the triangle test.

use crate::ai::pathfinding::grid::WalkGrid;
use crate::ai::pathfinding::placeable_patch::point_within_radius_2d;
use crate::math::Vec2;

impl WalkGrid {
    /// The engine's IsFree (0x00A46FC0) and the end test RequestPath and IsLocationSafe use (0x00A62A90): half the
    /// controller's +4, `Mover::stamp_radius`, no stamps, no counters.
    pub fn is_free(&self, p: Vec2, stamp_radius: f32) -> bool {
        self.is_free_with(p, stamp_radius * 0.5, false, false)
    }

    /// IsFree (`Pathfinding::Grid::CircleClear` 0x00A46FC0) with its two flags: `stamps` counts kind 6 as blocking too
    /// (flagA, 0x00A470F1), `counted` a placeable count over 0 (flagB, `CellCounter` 0x00A49160, bits 4 and 5; 0x00A47108).
    /// A grid of no columns or rows is not clear (0x00A46FF4, 0x00A46FFE), and a box whose x is unbounded or not a number
    /// is (0x00A47053, 0x00A47068: x alone is tested). The cells are those the box of the point +- `r` touches, both
    /// corners by `RowOfPoint` and `ColumnOfPoint` ([`Self::point_cell`]: a negative index taken as 0, the high corner's
    /// too, so a box just below the grid's base still tests its first row or column; 0x00A470C2), cells off the grid
    /// reading 9; a blocking cell (kind 8 and up 0x00A470E3, 7 0x00A470E7) blocks only if its middle ([`Self::centre_of`])
    /// is within `r` of the point (`Geometry::PointWithinRadius2D` 0x004EB010: the squared distance rounded to a float, at
    /// most r * r; 0x00A47146) or less than one cell (+0x30) from it (the squared distance rounded to a float, its root
    /// rounded to a float; 0x00A47192). The height is not used.
    pub fn is_free_with(&self, p: Vec2, r: f32, stamps: bool, counted: bool) -> bool {
        if self.columns <= 0 || self.rows <= 0 {
            return false;
        }
        // `s_infinityClear` (0x00C4C0C0): the bound the box's x is held within.
        let bounded = p.x - r < f32::INFINITY && -f32::INFINITY < p.x + r;
        if !bounded {
            return true;
        }
        let (row_lo, column_lo) = self.point_cell(Vec2::new(p.x - r, p.y - r));
        let (row_hi, column_hi) = self.point_cell(Vec2::new(p.x + r, p.y + r));
        for row in row_lo..=row_hi {
            for column in column_lo..=column_hi {
                let kind = self.kind(row, column);
                // `CircleClear` 0x00A46FC0's walls: kind 8 and up, 7, and 6 with flagA.
                let walled = kind >= 8 || kind == 7 || (stamps && kind == 6);
                let blocked = walled || (counted && self.placeable_counter(row, column) > 0);
                if blocked {
                    let c = self.centre_of(row, column);
                    if point_within_radius_2d(c, p, r) {
                        return false; // 0x00A47146
                    }
                    // x*x + y*y + 0*0 on the x87 stack, stored as a float (0x00A47172), `_CIsqrt` stored as a float (0x00A4717F).
                    let d = c - p;
                    let squared = (f64::from(d.x) * f64::from(d.x) + f64::from(d.y) * f64::from(d.y)) as f32;
                    let distance = f64::from(squared).sqrt() as f32;
                    if distance < self.cell {
                        return false; // 0x00A47192
                    }
                }
            }
        }
        true
    }

    /// 0x00A471E0 (read 2026-10-24, for the melee ring's near-only places, `CCCreature::RefreshMeleeRing` 0x006AC510): false when
    /// a cell of kind 7 (0x00A47323) or 8 and up (0x00A4731F), among those the triangle's box touches (both corners as
    /// [`WalkGrid::is_free_with`]'s, by `RowOfPoint` and `ColumnOfPoint`, a negative index taken as 0; 0x00A47306), has its
    /// middle (0x00A49B70) in the triangle `t` by `Geometry::PointInTriangle` (0x004EB070: three cross products, each at least 0,
    /// the winding of a ring's places, centre then two vertices clockwise from +Y; 0x00A4735D). The cell's one test is
    /// `CellKind` (0x00A47318), so a creature stamp (kind 6) is open whatever the counters' bits. A grid of no columns or rows is not clear (0x00A47222, 0x00A4722C), and a box whose x is
    /// unbounded or not a number is (0x00A47297, 0x00A472AC). The box is `MINPS` and `MAXPS` of a with b, then with c
    /// (0x00A47257-0x00A47286), which answer their second operand when either is not a number: a not-a-number x in a or b
    /// drops out of the box, one in c makes it unbounded.
    pub fn triangle_clear(&self, t: [Vec2; 3]) -> bool {
        if self.columns <= 0 || self.rows <= 0 {
            return false;
        }
        let [a, b, c] = t;
        // `MINPS`/`MAXPS` per lane: the first operand where it compares less (greater), else the second.
        let minps = |u: Vec2, v: Vec2| Vec2::new(if u.x < v.x { u.x } else { v.x }, if u.y < v.y { u.y } else { v.y });
        let maxps = |u: Vec2, v: Vec2| Vec2::new(if u.x > v.x { u.x } else { v.x }, if u.y > v.y { u.y } else { v.y });
        let (min, max) = (minps(minps(a, b), c), maxps(maxps(a, b), c));
        // `s_infinityClear` (0x00C4C0C0), as in `is_free_with`.
        let bounded = min.x < f32::INFINITY && -f32::INFINITY < max.x;
        if !bounded {
            return true;
        }
        // `Geometry::PointInTriangle` (0x004EB070) of the cell's middle and a, b, c (0x00A47346-0x00A47353).
        let inside = |p: Vec2| crate::game::combat::melee_ring::point_in_triangle(p, a, b, c);
        let (row_lo, column_lo) = self.point_cell(min);
        let (row_hi, column_hi) = self.point_cell(max);
        for row in row_lo..=row_hi {
            for column in column_lo..=column_hi {
                if self.kind(row, column) >= 7 && inside(self.centre_of(row, column)) {
                    return false;
                }
            }
        }
        true
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ai::movement::path_search::Mover;
    use crate::ai::pathfinding::grid::OFF_GRID;
    use crate::ai::pathfinding::tests_support::WIDE_PADDING;
    use crate::ai::pathfinding::tests_support::grid;
    use crate::ai::pathfinding::tests_support::make;
    use std::sync::Arc;

    /// 0x00A471E0: a wall cell's middle inside the triangle (clockwise from +Y, as a ring's places run) blocks it; one outside,
    /// or a creature stamp (kind 6) inside, does not. The box's cells are scanned row by row (0x00A47312 a row's columns,
    /// 0x00A47366 the next column, 0x00A4736F the next row).
    #[test]
    fn triangle_clear_looks_for_wall_middles_inside() {
        // The wall of kind 7 across column 5 (x 2.5 to 3.0, middles at x 2.75) from row 2 (y 1.0) up.
        let g = grid();
        let centre = Vec2::new(2.0, 3.0);
        // A wedge east of the centre, reaching x 3.3: it holds the wall's middles at x 2.75.
        let east = [centre, centre + Vec2::new(1.2, 0.6), centre + Vec2::new(1.2, -0.6)];
        assert!(!g.triangle_clear(east));
        // A wedge west of it holds none.
        let west = [centre, centre + Vec2::new(-1.2, -0.6), centre + Vec2::new(-1.2, 0.6)];
        assert!(g.triangle_clear(west));
        // A creature's stamp is no wall.
        let mut g = grid();
        for row in 2..10 {
            g.set_kind(row, 5, 6);
        }
        assert!(g.triangle_clear(east));
    }

    /// IsFree's radius is half the controller's +4 (0x00A62A90): a human's 0.105 m, not half its PersonalSpace. A spot 0.385 m
    /// from a wall cell's middle, as den211's door's use spot is, is free for it: the box does not reach that cell.
    #[test]
    fn is_free_takes_half_the_stamp_radius() {
        let g = grid();
        let human = Mover {
            size: 0.35,
            class: 0,
            budget: None,
        };
        let spot = g.centre(2, 2).xy() + Vec2::new(0.385, 0.0);
        assert!(g.is_free(spot, human.stamp_radius()));
        assert!(!g.is_free(spot, human.size));
    }

    /// `CircleClear` (0x00A46FC0): a grid of no rows, or of no columns, is not clear (0x00A46FF4, 0x00A46FFE), and that is
    /// asked before the box's x is bounded (0x00A47053), so a not-a-number x on such a grid is not clear either.
    #[test]
    fn circle_clear_0x00a46fc0_a_grid_of_no_cells_is_not_clear() {
        let mut g = make(Vec::new(), 0);
        assert!(!g.is_free_with(Vec2::new(1.0, 1.0), 0.5, false, false));
        assert!(!g.is_free_with(Vec2::new(f32::NAN, 1.0), 0.5, false, false));
        g.columns = 4;
        assert!(!g.is_free_with(Vec2::new(1.0, 1.0), 0.5, false, false), "rows 0");
        g.columns = 0;
        g.rows = 4;
        assert!(!g.is_free_with(Vec2::new(1.0, 1.0), 0.5, false, false), "columns 0");
    }

    /// `CircleClear` (0x00A46FC0): a box whose x - r is not below `s_infinityClear` (+infinity), or whose x + r is not above
    /// its negation, is clear without a cell read (0x00A47053, 0x00A47068), not a number included; on a grid all wall.
    #[test]
    fn circle_clear_0x00a46fc0_an_unbounded_x_is_clear() {
        let g = make(vec![8u8; 100], 10);
        assert!(
            !g.is_free_with(Vec2::new(1.0, 1.0), 0.5, false, false),
            "the wall blocks a bounded box"
        );
        for x in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
            assert!(g.is_free_with(Vec2::new(x, 1.0), 0.5, false, false), "x {x}");
        }
    }

    /// `CircleClear` (0x00A46FC0) tests the cells from `RowOfPoint`/`ColumnOfPoint` of p - r to those of p + r, both ends
    /// included (0x00A4719B, 0x00A471A8): a wall in the box's last column within a cell blocks, the same wall a column
    /// outside the box does not, though it is within a cell of the point.
    #[test]
    fn circle_clear_0x00a46fc0_tests_the_cells_of_the_box_both_ends_included() {
        let mut g = make(vec![0u8; 100], 10);
        // Column 1's middle at x 0.75, 0.45 from the point.
        g.set_kind(0, 1, 8);
        let p = Vec2::new(1.2, 0.25);
        // Box x 1.1..1.3: column 2 alone.
        assert!(g.is_free_with(p, 0.1, false, false));
        // Box x 0.9..1.5: columns 1 to 3, column 1 its low end.
        assert!(!g.is_free_with(p, 0.3, false, false));
    }

    /// `CircleClear` (0x00A46FC0): a cell that is no wall, kinds 0 to 5, kind 6 without the stamps flag, a placeable count
    /// without the counter flag (0x00A470E1-0x00A47108), never blocks, even under the point.
    #[test]
    fn circle_clear_0x00a46fc0_a_cell_that_is_no_wall_does_not_block() {
        let mut g = make(vec![0u8; 100], 10);
        let p = Vec2::new(2.75, 2.75); // cell (5, 5)'s middle
        for kind in 0..=6 {
            g.set_kind(5, 5, kind);
            assert!(g.is_free_with(p, 0.5, false, false), "kind {kind}");
        }
        g.set_kind(5, 5, 0);
        g.bytes[5 * 10 + 5] |= 0x30;
        assert!(g.is_free_with(p, 0.5, false, false), "a placeable count unasked");
        assert!(
            g.is_free_with(p, 0.5, true, false),
            "a placeable count with the stamps flag alone"
        );
    }

    /// `CircleClear` (0x00A46FC0): kind 7 (0x00A470E7) and 8 and up (0x00A470E3) are walls whatever the flags.
    #[test]
    fn circle_clear_0x00a46fc0_kinds_7_and_up_are_walls_whatever_the_flags() {
        let mut g = make(vec![0u8; 100], 10);
        let p = Vec2::new(2.75, 2.75);
        for kind in 7..=15 {
            g.set_kind(5, 5, kind);
            for (stamps, counted) in [(false, false), (true, false), (false, true), (true, true)] {
                assert!(
                    !g.is_free_with(p, 0.5, stamps, counted),
                    "kind {kind} {stamps} {counted}"
                );
            }
        }
    }

    /// `CircleClear` (0x00A46FC0): kind 6 is a wall only with the stamps flag (param_4, 0x00A470E9-0x00A470F1); kind 5 is not
    /// with it.
    #[test]
    fn circle_clear_0x00a46fc0_kind_6_is_a_wall_with_the_stamps_flag() {
        let mut g = make(vec![0u8; 100], 10);
        let p = Vec2::new(2.75, 2.75);
        g.set_kind(5, 5, 6);
        assert!(g.is_free_with(p, 0.5, false, false));
        assert!(!g.is_free_with(p, 0.5, true, false));
        assert!(
            g.is_free_with(p, 0.5, false, true),
            "the counter flag is not the stamps flag"
        );
        g.set_kind(5, 5, 5);
        assert!(g.is_free_with(p, 0.5, true, false));
    }

    /// `CircleClear` (0x00A46FC0): with the counter flag (param_5) a placeable count over 0 (`CellCounter` 0x00A49160, bits 4
    /// and 5; 0x00A47108) is a wall whatever the kind; the counter flag asks `CellCounter` (0x00A47101) alone, so a cell
    /// whose bits 4 and 5 are 0 is open with only its crowding bits, 6 and 7, set.
    #[test]
    fn circle_clear_0x00a46fc0_a_placeable_count_is_a_wall_with_the_counter_flag() {
        let mut g = make(vec![0u8; 100], 10);
        let p = Vec2::new(2.75, 2.75);
        g.bytes[5 * 10 + 5] = 0xC0 | 1;
        assert!(g.is_free_with(p, 0.5, false, true), "the crowding counter");
        for count in 1..=3u8 {
            g.bytes[5 * 10 + 5] = (count << 4) | 1;
            assert!(!g.is_free_with(p, 0.5, false, true), "count {count}");
            assert!(g.is_free_with(p, 0.5, false, false), "count {count} unasked");
        }
    }

    /// `CircleClear` (0x00A46FC0): a wall whose middle is at most r from the point blocks (`Geometry::PointWithinRadius2D`
    /// 0x004EB010, the squared distance against r * r, equal within; 0x00A47146), however far beyond a cell.
    #[test]
    fn circle_clear_0x00a46fc0_a_wall_within_r_blocks_r_itself_included() {
        let mut g = make(vec![0u8; 100], 10);
        g.set_kind(0, 2, 8); // middle (1.25, 0.25)
        let p = Vec2::new(2.25, 0.25); // 1.0 from it
        assert!(!g.is_free_with(p, 1.0, false, false));
        assert!(g.is_free_with(p, 0.99, false, false));
    }

    /// `CircleClear` (0x00A46FC0): a wall beyond r blocks when its middle is less than a cell (+0x30) from the point
    /// (0x00A47192); exactly a cell does not.
    #[test]
    fn circle_clear_0x00a46fc0_a_wall_less_than_a_cell_away_blocks() {
        let mut g = make(vec![0u8; 100], 10);
        g.set_kind(0, 2, 8); // middle (1.25, 0.25)
        assert!(!g.is_free_with(Vec2::new(1.74, 0.25), 0.3, false, false));
        assert!(g.is_free_with(Vec2::new(1.75, 0.25), 0.3, false, false));
    }

    /// `CircleClear` (0x00A46FC0): when no wall in the box blocks, the answer is clear (0x00A471AE), walls a cell or more
    /// away and beyond r included.
    #[test]
    fn circle_clear_0x00a46fc0_is_clear_when_no_wall_blocks() {
        let mut g = make(vec![0u8; 100], 10);
        for (row, column) in [(4, 4), (4, 6), (6, 4), (6, 6)] {
            g.set_kind(row, column, 8);
        }
        // Cell (5, 5)'s middle: each wall's middle 0.71 away, r 0.6 boxes them all.
        assert!(g.is_free_with(Vec2::new(2.75, 2.75), 0.6, false, false));
        assert!(make(vec![0u8; 100], 10).is_free_with(Vec2::new(2.75, 2.75), 0.6, true, true));
    }

    /// `CircleClear` (0x00A46FC0) measures in x and y alone (0x00A4716C, 0x004EB044 the z term 0 * 0): a wall's cell height
    /// does not move its middle away.
    #[test]
    fn circle_clear_0x00a46fc0_ignores_the_cells_height() {
        let mut g = make(vec![0u8; 100], 10);
        g.set_kind(5, 5, 8);
        g.heights = Arc::new(vec![1000; 100]);
        g.height_unit = 1.0;
        assert!(!g.is_free_with(Vec2::new(2.75, 2.75), 0.1, false, false));
        assert!(
            !g.is_free_with(Vec2::new(3.2, 2.75), 0.3, false, false),
            "0.45 away in the plane"
        );
    }

    /// `CircleClear` (0x00A46FC0): a box cell off the grid is kind 9 (`CellKind` 0x00A49070), a wall, and its middle is the
    /// grid's base corner (`CellPosition` 0x00A49B70 returns early, 0x00A49B90-0x00A49BA3): it blocks only when that corner
    /// is within r or a cell of the point.
    #[test]
    fn circle_clear_0x00a46fc0_an_off_grid_cell_is_a_wall_at_the_base_corner() {
        let g = make(vec![0u8; 1], 1);
        assert_eq!(g.kind(0, 1), OFF_GRID);
        // Box x 0.15..0.75: columns 0 and 1, column 1 off the grid; (0, 0) 0.46 away.
        assert!(!g.is_free_with(Vec2::new(0.45, 0.1), 0.3, false, false));
        // Box x 0.3..0.9: the same columns; (0, 0) 0.61 away.
        assert!(g.is_free_with(Vec2::new(0.6, 0.1), 0.3, false, false));
    }

    /// CircleClear (0x00A46FC0) and TriangleClear (0x00A471E0) answer for a grid of no cells as for an area with none: not
    /// clear (0x00A46FF4, 0x00A46FFE, 0x00A47222, 0x00A4722C), so a melee ring there has every open place near-only; a box
    /// whose x is not a number is clear (0x00A47053, 0x00A47068, 0x00A47297, 0x00A472AC): for TriangleClear a not-a-number
    /// x in the third point, the last `MINPS`/`MAXPS` operand (0x00A4725E, 0x00A47286).
    #[test]
    fn an_empty_grid_is_not_clear_and_an_unbounded_box_is() {
        let empty = make(Vec::new(), 0);
        assert!(!empty.is_free_with(Vec2::new(1.0, 1.0), 0.5, false, false));
        assert!(!empty.triangle_clear([Vec2::ZERO, Vec2::new(1.0, 1.0), Vec2::new(1.0, 0.0)]));
        let g = make(vec![8u8; 100], 10);
        assert!(g.is_free_with(Vec2::new(f32::NAN, 1.0), 0.5, false, false));
        assert!(g.triangle_clear([Vec2::ZERO, Vec2::new(0.0, 1.0), Vec2::new(f32::NAN, 0.0)]));
    }

    /// Fixture: a triangle wound as a ring's places are (centre, vertex, next vertex clockwise from +Y) holding cell (0, 0)'s
    /// middle (0.25, 0.25) on the test grids.
    const CLOCKWISE: [Vec2; 3] = [Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(1.0, 0.0)];

    /// `TriangleClear` (0x00A471E0): a grid of no rows, or of no columns, is not clear (0x00A47222, 0x00A4722C), asked before
    /// the box is bounded, so a not-a-number triangle there is not clear either.
    #[test]
    fn triangle_clear_0x00a471e0_a_grid_of_no_cells_is_not_clear() {
        let mut g = make(Vec::new(), 0);
        assert!(!g.triangle_clear(CLOCKWISE));
        assert!(!g.triangle_clear([Vec2::new(f32::NAN, f32::NAN); 3]));
        g.columns = 4;
        assert!(!g.triangle_clear(CLOCKWISE), "rows 0");
        g.columns = 0;
        g.rows = 4;
        assert!(!g.triangle_clear(CLOCKWISE), "columns 0");
    }

    /// `TriangleClear` (0x00A471E0): a box whose low x is not below `s_infinityClear` (+infinity), or whose high x is not
    /// above its negation, is clear without a cell read (0x00A47297, 0x00A472AC); on a grid all wall.
    #[test]
    fn triangle_clear_0x00a471e0_an_unbounded_x_is_clear() {
        let g = make(vec![8u8; 100], 10);
        assert!(!g.triangle_clear(CLOCKWISE));
        for x in [f32::INFINITY, f32::NEG_INFINITY] {
            let t = [Vec2::new(x, 0.0), Vec2::new(x, 1.0), Vec2::new(x, 2.0)];
            assert!(g.triangle_clear(t), "x {x}");
        }
    }

    /// `TriangleClear` (0x00A471E0) builds its box by `MINPS` and `MAXPS` of the first point with the second, then with the
    /// third (0x00A47257-0x00A47286), each answering its second operand where either is not a number: a not-a-number x in
    /// the third point makes the box's x one, and the triangle clear; in the first or second it drops out of the box and the
    /// cells are read (the wall's middle passes the tests that read that x, `PointInTriangle` 0x004EB070).
    #[test]
    fn triangle_clear_0x00a471e0_a_not_a_number_x_counts_only_in_the_third_point() {
        let g = make(vec![8u8; 100], 10);
        let [a, b, c] = CLOCKWISE;
        assert!(g.triangle_clear([a, b, Vec2::new(f32::NAN, c.y)]));
        assert!(!g.triangle_clear([Vec2::new(f32::NAN, a.y), b, c]));
        assert!(!g.triangle_clear([a, Vec2::new(f32::NAN, b.y), c]));
    }

    /// `TriangleClear` (0x00A471E0) reads the cells from `RowOfPoint`/`ColumnOfPoint` of the box's low corner to those of its
    /// high corner, both ends included (0x00A47366, 0x00A4736F): a wall whose middle is a vertex at either end blocks.
    #[test]
    fn triangle_clear_0x00a471e0_reads_the_cells_of_the_box_both_ends_included() {
        // Vertices on the middles of cells (0, 0), (2, 0) and (0, 2).
        let t = [Vec2::new(0.25, 0.25), Vec2::new(0.25, 1.25), Vec2::new(1.25, 0.25)];
        for (row, column) in [(0, 0), (2, 0), (0, 2)] {
            let mut g = make(vec![0u8; 100], 10);
            g.set_kind(row, column, 8);
            assert!(!g.triangle_clear(t), "({row}, {column})");
        }
    }

    /// `TriangleClear` (0x00A471E0): kinds 7 (0x00A47323) and 8 and up (0x00A4731F) alone are walls; the cell's one test is
    /// `CellKind` (0x00A47318), so kinds 0 to 6 are open whatever the counters' bits.
    #[test]
    fn triangle_clear_0x00a471e0_kinds_7_and_up_alone_are_walls() {
        let mut g = make(vec![0u8; 100], 10);
        for kind in 0..=6 {
            g.set_kind(0, 0, kind);
            assert!(g.triangle_clear(CLOCKWISE), "kind {kind}");
        }
        g.bytes[0] = 0xF0 | 1;
        assert!(g.triangle_clear(CLOCKWISE), "both counters full");
        for kind in 7..=15 {
            g.set_kind(0, 0, kind);
            assert!(!g.triangle_clear(CLOCKWISE), "kind {kind}");
        }
    }

    /// `TriangleClear` (0x00A471E0): a wall blocks when its middle is in the triangle by `Geometry::PointInTriangle`
    /// (0x004EB070, 0x00A4735D), a middle on an edge inside; just past the edge it does not.
    #[test]
    fn triangle_clear_0x00a471e0_a_wall_middle_on_an_edge_is_inside() {
        let mut g = make(vec![0u8; 100], 10);
        g.set_kind(0, 0, 8); // middle (0.25, 0.25)
        assert!(!g.triangle_clear([Vec2::new(0.25, 0.0), Vec2::new(0.25, 1.0), Vec2::new(1.0, 0.0)]));
        assert!(g.triangle_clear([Vec2::new(0.3, 0.0), Vec2::new(0.3, 1.0), Vec2::new(1.0, 0.0)]));
    }

    /// `TriangleClear` (0x00A471E0) takes a wall's middle as `CellPosition` (0x00A49B70) gives it: the index times the cell
    /// plus the grid's padding (+0x38) plus the base, not half a cell.
    #[test]
    fn triangle_clear_0x00a471e0_reads_the_middle_at_the_grids_padding() {
        let mut g = make(vec![0u8; 100], 10);
        g.padding = WIDE_PADDING;
        g.set_kind(0, 0, 8); // middle (0.5, 0.5); half a cell would put it at (0.25, 0.25)
        let t = [Vec2::new(0.4, 0.4), Vec2::new(0.4, 0.7), Vec2::new(0.7, 0.4)];
        assert!(!g.triangle_clear(t));
        let t = [Vec2::new(0.1, 0.1), Vec2::new(0.1, 0.4), Vec2::new(0.4, 0.1)];
        assert!(g.triangle_clear(t));
    }

    /// `TriangleClear` (0x00A471E0): `PointInTriangle` (0x004EB070) holds points for one winding alone, every cross product at
    /// least 0 (0x004EB0A3, 0x004EB0D1, 0x004EB0F4): the triangle wound the other way holds no wall's middle, on a grid all wall.
    #[test]
    fn triangle_clear_0x00a471e0_holds_walls_in_one_winding_alone() {
        let g = make(vec![8u8; 100], 10);
        let [a, b, c] = CLOCKWISE;
        assert!(!g.triangle_clear([a, b, c]));
        assert!(g.triangle_clear([a, c, b]));
    }

    /// `TriangleClear` (0x00A471E0) through `PointInTriangle` (0x004EB070): a cross product that is not a number passes its
    /// test (0x004EB0A3 `TEST AH, 0x41`, 0x004EB0D1 and 0x004EB0F4 `JNP`), only one below 0 fails. A third point whose y is
    /// not a number (the box's rows then read as row 0, 0x00A472CB) leaves the first edge's test alone to decide.
    #[test]
    fn triangle_clear_0x00a471e0_a_not_a_number_cross_product_is_inside() {
        let mut g = make(vec![0u8; 100], 10);
        g.set_kind(0, 0, 8); // middle (0.25, 0.25)
        // First edge up x 0: the middle is right of it.
        assert!(!g.triangle_clear([Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(1.0, f32::NAN)]));
        // First edge up x 1: the middle is left of it, the box still reaching x 0.
        assert!(g.triangle_clear([Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0), Vec2::new(0.0, f32::NAN)]));
    }

    /// `TriangleClear` (0x00A471E0): a box cell off the grid is kind 9 (`CellKind` 0x00A49070), a wall, its middle the grid's
    /// base corner (`CellPosition` 0x00A49B70 returns early): it blocks only when that corner is in the triangle.
    #[test]
    fn triangle_clear_0x00a471e0_an_off_grid_cell_is_a_wall_at_the_base_corner() {
        let g = make(vec![0u8; 1], 1);
        assert_eq!(g.kind(0, 1), OFF_GRID);
        // Box x to 1.0: columns 0 to 2, 1 and 2 off the grid; (0, 0) inside.
        assert!(!g.triangle_clear([Vec2::new(-0.1, -0.1), Vec2::new(-0.1, 1.0), Vec2::new(1.0, -0.1)]));
        // The same columns, (0, 0) outside.
        assert!(g.triangle_clear([Vec2::new(0.1, 0.1), Vec2::new(0.1, 1.0), Vec2::new(1.0, 0.1)]));
    }

    /// `TriangleClear` (0x00A471E0): when no wall's middle in the box is in the triangle, it is clear (0x00A47371), a wall
    /// within the box but outside the triangle included.
    #[test]
    fn triangle_clear_0x00a471e0_is_clear_when_no_wall_middle_is_inside() {
        let mut g = make(vec![0u8; 100], 10);
        g.set_kind(2, 2, 8); // middle (1.25, 1.25), past the hypotenuse
        let t = [Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.5), Vec2::new(1.5, 0.0)];
        assert!(g.triangle_clear(t));
        g.set_kind(1, 1, 8); // middle (0.75, 0.75), inside
        assert!(!g.triangle_clear(t));
    }

    /// CircleClear's high corner is taken as `RowOfPoint` and `ColumnOfPoint` give it, a negative index as 0 (0x00A470C2): a
    /// box ending just below the grid's base still tests the first row and column, and a wall there within a cell of the
    /// point blocks it (0x00A47192).
    #[test]
    fn a_box_just_below_the_base_tests_the_first_cell() {
        let mut g = make(vec![0u8; 100], 10);
        g.set_kind(0, 0, 8);
        // The box's top at y -0.05, below the base; the wall's middle (0.25, 0.25) 0.4 m away, within a cell.
        assert!(!g.is_free_with(Vec2::new(0.25, -0.15), 0.1, false, false));
        assert!(
            g.is_free_with(Vec2::new(0.25, -3.0), 0.1, false, false),
            "far off, the wall's middle is beyond a cell"
        );
    }
}
