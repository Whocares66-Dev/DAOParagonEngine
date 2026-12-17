//! Grid height and NearestFree probe order.

use super::{ByRay, CENTRE_CELL, GRID_SIDE, NEAR, assert_near, mover_probe};
use crate::ai::pathfinding::contract_support::*;

/// A grid of 0.5 m cells, 40 a side, all walls but the cells given (row, column).
fn blocked_but(free: &[(i32, i32)]) -> WalkGrid {
    let mut g = make(vec![8u8; 40 * 40], 40);
    for &(row, column) in free {
        g.set_kind(row, column, 0);
    }
    g
}

/// NearestFree about `at` (on the ground at 0) over `scene` for the default mover, in x and y where it finds one.
fn nearest(g: &WalkGrid, scene: Option<&dyn Scene<SafeProbe>>, at: Vec2, dir: Vec2, reach: f32) -> Option<Vec2> {
    match g.nearest_free(scene, at.extend(0.0), dir, reach, &mover_probe()) {
        crate::world::placement::SafeSearch::Found(found) => Some(found.xy()),
        _ => None,
    }
}

/// When the grid's height is asked at a point, the area shall immediately answer the cell's height, the first row's and
/// column's below the base, 0 past the far edge and 0 on a grid of no rows or columns. [GetGridHeightAt 0x0073DE20;
/// GetCellHeight 0x00A473A0: 0x00A473BB, 0x00A473C1; CellHeight 0x00A492D0]
#[test]
fn the_grid_height_is_the_cells_clamped_only_below_the_base() {
    let mut g = open_of(2);
    g.heights = Arc::new(vec![4, 0, 0, 0]);
    g.height_unit = 0.5;
    assert_eq!(
        g.cell_height(Vec2::new(-3.0, -3.0)),
        2.0,
        "below the base: the first cell's"
    );
    let g = placed_counted();
    assert_eq!(g.cell_height(Vec2::new(101.3, 10.0)), 3.0, "the last column");
    assert_eq!(g.cell_height(Vec2::new(101.4, 10.0)), 0.0, "past the last column");
    assert_eq!(g.cell_height(Vec2::new(100.0, 10.9)), 0.0, "past the last row");
    for (rows, columns) in [(0, 2), (2, 0)] {
        assert_eq!(
            heighted(rows, columns, vec![16; 4]).cell_height(Vec2::new(0.25, 0.25)),
            0.0,
            "{rows} by {columns}"
        );
    }
}

/// When NearestFree looks along a way, the area shall answer the first free point its ray passes, in this order: a
/// half-cell probe, the rows ahead, the rings about the start. [NearestFree 0x0073E7F0: 0x0073E842, 0x0073E8B1; a row
/// at d a step further while within the reach (0x0073EA10), its points a metre apart from -n up, n = trunc((d + 0.01) /
/// half a cell); GetSafeLocation at 0x0073EA3E]
#[test]
fn nearest_free_tries_its_probe_then_its_rows_then_the_rings_about_the_start() {
    struct Case {
        name: &'static str,
        free: &'static [(i32, i32)],
        at: (i32, i32),
        dir: Vec2,
        reach: f32,
        found: Option<(i32, i32, Vec2)>,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a row reaches 4 m across at d = 1: the cell 1 along, 3 across", free: &[(14, 12)], at: (20, 10), dir: Vec2::X, reach: 3.0, found: Some((20, 10, Vec2::new(1.0, -3.0))) },
        Case { name: "beyond the reach", free: &[(14, 12)], at: (20, 10), dir: Vec2::X, reach: 0.5, found: None },
        Case { name: "a zero way is +x: the probe on the free cell", free: &[(20, 20)], at: (20, 20), dir: Vec2::ZERO, reach: 3.0, found: Some((20, 20, Vec2::ZERO)) },
        Case { name: "k = -1 before k = +1", free: &[(22, 11), (18, 11)], at: (20, 10), dir: Vec2::X, reach: 3.0, found: Some((22, 11, Vec2::ZERO)) },
        Case { name: "a nearer row's far point before a farther row's middle", free: &[(24, 11), (20, 12)], at: (20, 10), dir: Vec2::X, reach: 3.0, found: Some((24, 11, Vec2::ZERO)) },
        Case { name: "a row at exactly the reach is tried", free: &[(20, 12)], at: (20, 10), dir: Vec2::X, reach: 1.0, found: Some((20, 12, Vec2::ZERO)) },
        Case { name: "a reach just under it stops a row short", free: &[(20, 12)], at: (20, 10), dir: Vec2::X, reach: 0.9, found: None },
        Case { name: "ground behind: the rings at 1 m", free: &[(20, 8)], at: (20, 10), dir: Vec2::X, reach: 1.0, found: Some((20, 8, Vec2::ZERO)) },
        Case { name: "ground behind past a reach of 0.9", free: &[(20, 8)], at: (20, 10), dir: Vec2::X, reach: 0.9, found: None },
    ];
    for case in cases {
        let g = blocked_but(case.free);
        // The zero-way row starts half a cell west of the free cell's middle, so its probe lands on it.
        let at = if case.dir == Vec2::ZERO {
            g.centre(case.at.0, case.at.1).xy() - Vec2::X * (g.cell * 0.5)
        } else {
            g.centre(case.at.0, case.at.1).xy()
        };
        let found = nearest(&g, None, at, case.dir, case.reach);
        match case.found {
            Some((r, c, off)) => {
                let want = if off == Vec2::ZERO {
                    g.centre(r, c).xy()
                } else {
                    at + off
                };
                assert_near(found.unwrap_or_else(|| panic!("{}: none", case.name)), want);
            }
            None => assert_eq!(found, None, "{}", case.name),
        }
    }
    // On open ground the answer is the first probe, a half cell along the way made a unit, though the start is free.
    let g = open_of(40);
    let at = g.centre(20, 20).xy();
    assert_near(
        nearest(&g, None, at, Vec2::new(0.0, -4.0), 3.0).unwrap(),
        at + Vec2::new(0.0, -0.25),
    );
    // The probe refused by the ray: the row at d = 0.25 (n = 1) at k = -1, a metre across.
    let probe = at + Vec2::new(0.25, 0.0);
    let found = nearest(&g, Some(&ByRay::ray(&|p| p.distance(probe) > NEAR)), at, Vec2::X, 3.0);
    assert_near(found.expect("the next candidate"), at + Vec2::new(0.25, 1.0));
    // The ray passing the start alone: GetSafeLocation about it answers it where its cell is free, nothing where not.
    let g = blocked_but(&[(20, 10)]);
    let at = g.centre(20, 10).xy();
    let only_at = |p: Vec2| p.distance(at) < NEAR;
    assert_near(
        nearest(&g, Some(&ByRay::ray(&only_at)), at, Vec2::X, 3.0).expect("at itself"),
        at,
    );
    assert_eq!(
        nearest(&blocked_but(&[]), Some(&ByRay::ray(&only_at)), at, Vec2::X, 3.0),
        None
    );
}

/// Two floors over one grid cell height of 0: the ground asked from above [`Floors::BETWEEN`] is the upper floor's,
/// else the lower's; IsLocationSafe's ray is clear everywhere and each point it is asked at is kept.
struct Floors(std::cell::RefCell<Vec<Vec3>>);

impl Floors {
    /// Fixture: the upper floor's height, and the height between the floors.
    const UPPER: f32 = 6.0;
    const BETWEEN: f32 = 3.0;
}

impl Scene<SafeProbe> for Floors {
    fn ground_height(&self, at: Vec3) -> f32 {
        if at.z > Self::BETWEEN { Self::UPPER } else { 0.0 }
    }
    fn segment_clear_except_creatures(&self, _: Vec3, _: Vec3) -> bool {
        true
    }
    fn walk_line(&self, _: Vec3, _: Vec3, _: f32, _: f32, _: f32) -> bool {
        true
    }
    fn location_ray_clear(&self, _: &SafeProbe, at: Vec3) -> bool {
        self.0.borrow_mut().push(at);
        true
    }
    fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
        true
    }
}

/// When NearestFree tries its first probe, the area shall put the probe on the ground asked from the point's own height
/// (not the grid's) and answer it as it stands, so a creature on an upper floor is given a spot on that floor.
/// [NearestFree 0x0073E7F0: `candidate.z = GetGroundHeight(&candidate)` with the candidate the point plus a step of no
/// height, then IsLocationSafe and `*out = candidate`, 0x0073E842-0x0073E8B1; GetGroundHeight 0x0073D520]
#[test]
fn nearest_frees_first_probe_stands_on_the_ground_under_the_points_own_height() {
    let g = open_of(GRID_SIDE);
    let at = g.centre(CENTRE_CELL, CENTRE_CELL).xy();
    let floors = Floors(Default::default());
    let found = g.nearest_free(
        Some(&floors),
        at.extend(Floors::UPPER + 0.2),
        Vec2::X,
        3.0,
        &mover_probe(),
    );
    let probe = (at + Vec2::X * (g.cell * 0.5)).extend(Floors::UPPER);
    assert_eq!(
        found,
        crate::world::placement::SafeSearch::Found(probe),
        "on the upper floor, as found"
    );
    assert_eq!(*floors.0.borrow(), [probe], "the ray asked there alone");
}
