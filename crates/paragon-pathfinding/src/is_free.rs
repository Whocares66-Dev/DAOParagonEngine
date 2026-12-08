//! `Pathfinding::World`'s end tests: `CircleClear` and the triangle test.

use crate::grid::WalkGrid;

use paragon_math::math::Vec2;

impl WalkGrid {
    /// The engine's IsFree (0x00A46FC0) and the end test RequestPath and IsLocationSafe use (0x00A62A90): half the
    /// controller's +4, `Mover::stamp_radius`, no stamps, no counters.
    pub fn is_free(&self, p: Vec2, stamp_radius: f32) -> bool {
        self.is_free_with(p, stamp_radius * 0.5, false, false)
    }

    /// IsFree (`Pathfinding::Grid::CircleClear` 0x00A46FC0) with its two flags: `stamps` counts kind 6 as blocking too
    /// (flagA, 0x00A470F1), `counted` a placeable count over 0 (flagB, `CellCounter` 0x00A49160, bits 4 and 5;
    /// 0x00A47108). A grid of no columns or rows is not clear (0x00A46FF4, 0x00A46FFE), and a box whose x is unbounded
    /// or not a number is (0x00A47053, 0x00A47068: x alone is tested). The cells are those the box of the point +- `r`
    /// touches, both corners by `RowOfPoint` and `ColumnOfPoint` ([`Self::point_cell`]: a negative index taken as 0,
    /// the high corner's too, so a box just below the grid's base still tests its first row or column; 0x00A470C2),
    /// cells off the grid reading 9; a blocking cell (kind 8 and up 0x00A470E3, 7 0x00A470E7) blocks only if its middle
    /// ([`Self::centre_of`]) is within `r` of the point (`Geometry::PointWithinRadius2D` 0x004EB010: the squared
    /// distance rounded to a float, at most r * r; 0x00A47146) or less than one cell (+0x30) from it (the squared
    /// distance rounded to a float, its root rounded to a float; 0x00A47192). The height is not used.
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
                let blocked = walled || (counted && self.placeable_count(row, column) > 0);
                if blocked {
                    let c = self.centre_of(row, column);
                    if point_within_radius_2d(c, p, r) {
                        return false; // 0x00A47146
                    }
                    // x*x + y*y + 0*0 on the x87 stack, stored as a float (0x00A47172), `_CIsqrt` stored as a float
                    // (0x00A4717F).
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

    /// 0x00A471E0 (read 2026-10-24, for the melee ring's near-only places, `CCCreature::RefreshMeleeRing` 0x006AC510):
    /// false when a cell of kind 7 (0x00A47323) or 8 and up (0x00A4731F), among those the triangle's box touches (both
    /// corners as [`WalkGrid::is_free_with`]'s, by `RowOfPoint` and `ColumnOfPoint`, a negative index taken as 0;
    /// 0x00A47306), has its middle (0x00A49B70) in the triangle `t` by `Geometry::PointInTriangle` (0x004EB070: three
    /// cross products, each at least 0, the winding of a ring's places, centre then two vertices clockwise from +Y;
    /// 0x00A4735D). The cell's one test is `CellKind` (0x00A47318), so a creature stamp (kind 6) is open whatever the
    /// counters' bits. A grid of no columns or rows is not clear (0x00A47222, 0x00A4722C), and a box whose x is
    /// unbounded or not a number is (0x00A47297, 0x00A472AC). The box is `MINPS` and `MAXPS` of a with b, then with c
    /// (0x00A47257-0x00A47286), which answer their second operand when either is not a number: a not-a-number x in a or
    /// b drops out of the box, one in c makes it unbounded.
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
        let inside = |p: Vec2| point_in_triangle(p, a, b, c);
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

/// `Geometry::PointWithinRadius2D` (0x004EB010): whether `a` is within `r` of `b` in x and y. The squared distance,
/// y*y + x*x + 0*0 on the x87 stack, is stored as a float (0x004EB04C) and compared with r * r unrounded (0x004EB058):
/// at most r * r is within (0x004EB05F, the JP taking greater and not a number to false).
pub(super) fn point_within_radius_2d(a: Vec2, b: Vec2, r: f32) -> bool {
    let d = a - b;
    let squared = (f64::from(d.y) * f64::from(d.y) + f64::from(d.x) * f64::from(d.x)) as f32;
    f64::from(squared) <= f64::from(r) * f64::from(r)
}

pub fn point_in_triangle(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    let d = |x: f32, y: f32| f64::from(x) - f64::from(y);
    let cross = |o: Vec2, u: Vec2, v: Vec2| d(p.x, o.x) * d(v.y, u.y) - d(v.x, u.x) * d(p.y, o.y);
    let holds = |x: f64| x >= 0.0 || x.is_nan();
    holds(cross(a, a, b)) && holds(cross(b, b, c)) && holds(cross(c, c, a))
}
