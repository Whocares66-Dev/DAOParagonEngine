//! The end tests: whether a mover may stand at a point (`MovementPath::IsFree` 0x00A62A90 over `World::CircleClear`
//! 0x00A46FC0) and whether a wedge of a melee ring is open (`World::TriangleClear` 0x00A471E0).

use super::*;

/// Which cells a clear test counts as walls: the stamps flag (kind 6) and the counter flag (a placeable counter).
#[derive(Clone, Copy)]
struct Flags {
    stamps: bool,
    counted: bool,
}

const NO_FLAGS: Flags = Flags {
    stamps: false,
    counted: false,
};
const STAMPS: Flags = Flags {
    stamps: true,
    counted: false,
};
const COUNTED: Flags = Flags {
    stamps: false,
    counted: true,
};
const BOTH: Flags = Flags {
    stamps: true,
    counted: true,
};
/// Cell (5, 5)'s middle on the open grids.
const MIDDLE_5_5: Vec2 = Vec2::new(2.75, 2.75);

/// When a point is tested clear for a radius r, the walk grid shall immediately refuse it exactly when a wall cell in
/// the box p ± r has its middle within r, inclusive, or one cell of p, in x and y. [CircleClear 0x00A46FC0:
/// 0x00A470E1-0x00A47108, 0x00A47146, 0x00A47192, 0x00A4719B, 0x00A471A8]
#[test]
fn a_point_is_clear_unless_a_wall_in_its_box_is_within_r_or_a_cell() {
    struct Clear {
        name: &'static str,
        cells: &'static [((i32, i32), u8)],
        counter: Option<((i32, i32), u8)>,
        at: Vec2,
        r: f32,
        flags: Flags,
        clear: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Clear { name: "kind 0 under the point", cells: &[((5, 5), 0)], counter: None, at: MIDDLE_5_5, r: 0.5, flags: BOTH, clear: true },
        Clear { name: "kind 5 under the point, stamps asked", cells: &[((5, 5), GHOST)], counter: None, at: MIDDLE_5_5, r: 0.5, flags: STAMPS, clear: true },
        Clear { name: "kind 6 without the stamps flag", cells: &[((5, 5), STANDING)], counter: None, at: MIDDLE_5_5, r: 0.5, flags: COUNTED, clear: true },
        Clear { name: "kind 6 with the stamps flag", cells: &[((5, 5), STANDING)], counter: None, at: MIDDLE_5_5, r: 0.5, flags: STAMPS, clear: false },
        Clear { name: "kind 7, no flags", cells: &[((5, 5), DOOR)], counter: None, at: MIDDLE_5_5, r: 0.5, flags: NO_FLAGS, clear: false },
        Clear { name: "kind 8, both flags", cells: &[((5, 5), WALL)], counter: None, at: MIDDLE_5_5, r: 0.5, flags: BOTH, clear: false },
        Clear { name: "kind 15, no flags", cells: &[((5, 5), 15)], counter: None, at: MIDDLE_5_5, r: 0.5, flags: NO_FLAGS, clear: false },
        Clear { name: "a placeable count unasked", cells: &[], counter: Some(((5, 5), 0x31)), at: MIDDLE_5_5, r: 0.5, flags: STAMPS, clear: true },
        Clear { name: "a placeable count of 1 with the counter flag", cells: &[], counter: Some(((5, 5), 0x11)), at: MIDDLE_5_5, r: 0.5, flags: COUNTED, clear: false },
        Clear { name: "a placeable count of 3 with the counter flag", cells: &[], counter: Some(((5, 5), 0x31)), at: MIDDLE_5_5, r: 0.5, flags: COUNTED, clear: false },
        Clear { name: "ring bits alone with the counter flag", cells: &[], counter: Some(((5, 5), 0xC1)), at: MIDDLE_5_5, r: 0.5, flags: COUNTED, clear: true },
        Clear { name: "a wall exactly r away blocks", cells: &[((0, 2), WALL)], counter: None, at: Vec2::new(2.25, 0.25), r: 1.0, flags: NO_FLAGS, clear: false },
        Clear { name: "a wall past r and a cell", cells: &[((0, 2), WALL)], counter: None, at: Vec2::new(2.25, 0.25), r: 0.99, flags: NO_FLAGS, clear: true },
        Clear { name: "a wall under a cell away, past r", cells: &[((0, 2), WALL)], counter: None, at: Vec2::new(1.74, 0.25), r: 0.3, flags: NO_FLAGS, clear: false },
        Clear { name: "a wall exactly a cell away", cells: &[((0, 2), WALL)], counter: None, at: Vec2::new(1.75, 0.25), r: 0.3, flags: NO_FLAGS, clear: true },
        Clear { name: "a box of column 2 alone misses column 1", cells: &[((0, 1), WALL)], counter: None, at: Vec2::new(1.2, 0.25), r: 0.1, flags: NO_FLAGS, clear: true },
        Clear { name: "the box's low end column included", cells: &[((0, 1), WALL)], counter: None, at: Vec2::new(1.2, 0.25), r: 0.3, flags: NO_FLAGS, clear: false },
        Clear { name: "four walls 0.71 off, r 0.6", cells: &[((4, 4), WALL), ((4, 6), WALL), ((6, 4), WALL), ((6, 6), WALL)], counter: None, at: MIDDLE_5_5, r: 0.6, flags: NO_FLAGS, clear: true },
        Clear { name: "a box just below the base tests the first row", cells: &[((0, 0), WALL)], counter: None, at: Vec2::new(0.25, -0.15), r: 0.1, flags: NO_FLAGS, clear: false },
        Clear { name: "far below the base the first row's wall is past a cell", cells: &[((0, 0), WALL)], counter: None, at: Vec2::new(0.25, -3.0), r: 0.1, flags: NO_FLAGS, clear: true },
    ];
    for row in rows {
        let mut g = open();
        for &((r, c), kind) in row.cells {
            g.set_kind(r, c, kind);
        }
        if let Some(((r, c), byte)) = row.counter {
            g.bytes[(r * 10 + c) as usize] = byte;
        }
        assert_eq!(
            g.is_free_with(row.at, row.r, row.flags.stamps, row.flags.counted),
            row.clear,
            "{}",
            row.name
        );
    }
    // In x and y alone: a wall's height does not move its middle.
    let mut g = open();
    g.set_kind(5, 5, WALL);
    g.heights = Arc::new(vec![1000; 100]);
    g.height_unit = 1.0;
    assert!(
        !g.is_free_with(MIDDLE_5_5, 0.1, false, false),
        "a high wall under the point"
    );
    assert!(
        !g.is_free_with(Vec2::new(3.2, 2.75), 0.3, false, false),
        "0.45 away in the plane"
    );
    // A cell off the grid is a wall at the grid's base corner.
    let g = make(vec![0u8; 1], 1);
    assert!(
        !g.is_free_with(Vec2::new(0.45, 0.1), 0.3, false, false),
        "the base corner 0.46 away"
    );
    assert!(
        g.is_free_with(Vec2::new(0.6, 0.1), 0.3, false, false),
        "the base corner 0.61 away"
    );
    // A wall's middle is its index times the cell plus the grid's padding and base, not half a cell.
    let mut g = open();
    g.padding = WIDE_PADDING;
    g.base = Vec2::new(1.0, 1.0);
    g.set_kind(0, 0, WALL);
    assert!(
        !g.is_free_with(Vec2::new(2.5, 1.5), 1.0, false, false),
        "1.0 from (1.5, 1.5)"
    );
    assert!(
        g.is_free_with(Vec2::new(0.25, 1.25), 1.0, false, false),
        "1.27 from (1.5, 1.5)"
    );
}

/// If the grid has no rows or no columns, then the walk grid shall immediately answer every point and every triangle
/// not clear, a box whose x is not a number included. [CircleClear 0x00A46FC0: 0x00A46FF4, 0x00A46FFE; TriangleClear
/// 0x00A471E0: 0x00A47222, 0x00A4722C]
#[test]
fn a_grid_of_no_cells_is_clear_nowhere() {
    struct Bare {
        name: &'static str,
        rows: i32,
        columns: i32,
    }
    #[rustfmt::skip]
    let rows = [
        Bare { name: "no rows and no columns", rows: 0, columns: 0 },
        Bare { name: "no rows", rows: 0, columns: 4 },
        Bare { name: "no columns", rows: 4, columns: 0 },
    ];
    for row in rows {
        let g = grid_of(row.rows, row.columns, Vec::new());
        assert!(
            !g.is_free_with(Vec2::new(1.0, 1.0), 0.5, false, false),
            "{}: a point",
            row.name
        );
        assert!(
            !g.is_free_with(Vec2::new(f32::NAN, 1.0), 0.5, false, false),
            "{}: a NaN x",
            row.name
        );
        assert!(!g.triangle_clear(CLOCKWISE), "{}: a triangle", row.name);
        assert!(
            !g.triangle_clear([Vec2::new(f32::NAN, f32::NAN); 3]),
            "{}: a NaN triangle",
            row.name
        );
    }
}

/// If a clear test's box has an x infinite or not a number, then the walk grid shall immediately answer clear without
/// reading a cell (a triangle only for a third point's x not a number). [CircleClear 0x00A46FC0: 0x00A47053,
/// 0x00A47068; TriangleClear 0x00A471E0: MINPS/MAXPS 0x00A47257-0x00A47286, 0x00A47297, 0x00A472AC]
#[test]
fn an_unbounded_box_is_clear_without_a_cell_read() {
    let g = make(vec![WALL; 100], 10);
    assert!(
        !g.is_free_with(Vec2::new(1.0, 1.0), 0.5, false, false),
        "the walls block a bounded box"
    );
    for x in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
        assert!(g.is_free_with(Vec2::new(x, 1.0), 0.5, false, false), "a point at x {x}");
    }
    for x in [f32::INFINITY, f32::NEG_INFINITY] {
        assert!(
            g.triangle_clear([Vec2::new(x, 0.0), Vec2::new(x, 1.0), Vec2::new(x, 2.0)]),
            "a triangle at x {x}"
        );
    }
    struct Nan {
        name: &'static str,
        triangle: [Vec2; 3],
        clear: bool,
    }
    let [a, b, c] = CLOCKWISE;
    #[rustfmt::skip]
    let rows = [
        Nan { name: "NaN in the third point's x: the box's x is NaN", triangle: [a, b, Vec2::new(f32::NAN, c.y)], clear: true },
        Nan { name: "NaN in the first point's x drops out of the box", triangle: [Vec2::new(f32::NAN, a.y), b, c], clear: false },
        Nan { name: "NaN in the second point's x drops out of the box", triangle: [a, Vec2::new(f32::NAN, b.y), c], clear: false },
        Nan { name: "a NaN x in the third point of a triangle with a corner at 0", triangle: [Vec2::ZERO, Vec2::new(0.0, 1.0), Vec2::new(f32::NAN, 0.0)], clear: true },
    ];
    for row in rows {
        assert_eq!(g.triangle_clear(row.triangle), row.clear, "{}", row.name);
    }
}

/// When an end is tested free for a mover of stamp radius r, the walk grid shall immediately refuse it if a cell of
/// kind 7 or more has its middle within r / 2, inclusive, or one cell of it. [IsFree 0x00A62A90; CircleClear
/// 0x00A46FC0]
#[test]
fn an_end_is_free_unless_a_door_or_wall_is_near_it() {
    struct End {
        name: &'static str,
        cells: &'static [((i32, i32), u8)],
        offset: Vec2,
        stamp_radius: f32,
        free: bool,
    }
    #[rustfmt::skip]
    let rows = [
        End { name: "a door exactly half the stamp radius away", cells: &[((5, 7), DOOR)], offset: Vec2::ZERO, stamp_radius: 2.0, free: false },
        End { name: "a wall past half the radius and a cell", cells: &[((5, 8), WALL)], offset: Vec2::ZERO, stamp_radius: 2.0, free: true },
        End { name: "a wall under one cell away", cells: &[((5, 6), WALL)], offset: Vec2::new(0.2, 0.0), stamp_radius: 0.2, free: false },
        End { name: "creatures' stamps never block an end", cells: &[((5, 5), STANDING), ((5, 6), GHOST)], offset: Vec2::new(0.2, 0.0), stamp_radius: 0.2, free: true },
    ];
    for row in rows {
        let mut g = open();
        for &((r, c), kind) in row.cells {
            g.set_kind(r, c, kind);
        }
        assert_eq!(
            g.is_free(centre(&g, 5, 5) + row.offset, row.stamp_radius),
            row.free,
            "{}",
            row.name
        );
    }
    let mut counted = open();
    counted.add_counter(5, 6);
    counted.bytes[56] |= RING_ONE;
    counted.bytes[55] |= RING_ONE;
    assert!(
        counted.is_free(centre(&counted, 5, 5) + Vec2::new(0.2, 0.0), 0.2),
        "the counters never block an end"
    );
    assert!(!make(Vec::new(), 0).is_free(Vec2::ZERO, 0.5), "no grid, nothing free");
    // Half the stamp radius, not half the personal space: a human's 0.105 m, as den211's door's use spot is.
    let g = grid();
    let human = Mover {
        size: 0.35,
        class: 0,
        budget: None,
    };
    let spot = g.centre(2, 2).xy() + Vec2::new(0.385, 0.0);
    assert!(
        g.is_free(spot, human.stamp_radius()),
        "0.385 m from the wall's middle, free for a human"
    );
    assert!(!g.is_free(spot, human.size), "the personal space would block it");
}

/// When a melee ring's triangle is tested clear, the walk grid shall immediately refuse it exactly when a cell of kind
/// 7 or more in its box has its middle inside it, edges included, wound clockwise. [TriangleClear 0x00A471E0:
/// 0x00A4731F, 0x00A47323, 0x00A4735D; PointInTriangle 0x004EB070]
#[test]
fn a_triangle_is_clear_unless_a_walls_middle_is_inside_it() {
    struct Wedge {
        name: &'static str,
        on: fn() -> WalkGrid,
        cells: &'static [((i32, i32), u8)],
        triangle: [Vec2; 3],
        clear: bool,
    }
    let centre = Vec2::new(2.0, 3.0);
    let east = [centre, centre + Vec2::new(1.2, 0.6), centre + Vec2::new(1.2, -0.6)];
    let west = [centre, centre + Vec2::new(-1.2, -0.6), centre + Vec2::new(-1.2, 0.6)];
    let ends = [Vec2::new(0.25, 0.25), Vec2::new(0.25, 1.25), Vec2::new(1.25, 0.25)];
    let wide = [Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.5), Vec2::new(1.5, 0.0)];
    let [a, b, c] = CLOCKWISE;
    #[rustfmt::skip]
    let rows = [
        Wedge { name: "a door's middles inside the wedge", on: grid, cells: &[((2, 5), DOOR), ((3, 5), DOOR), ((4, 5), DOOR), ((5, 5), DOOR), ((6, 5), DOOR), ((7, 5), DOOR)], triangle: east, clear: false },
        Wedge { name: "the door outside the wedge", on: grid, cells: &[((2, 5), DOOR), ((3, 5), DOOR), ((4, 5), DOOR), ((5, 5), DOOR), ((6, 5), DOOR), ((7, 5), DOOR)], triangle: west, clear: true },
        Wedge { name: "creatures' stamps inside are no wall", on: grid, cells: &[((4, 5), STANDING), ((5, 5), STANDING), ((6, 5), STANDING), ((7, 5), STANDING)], triangle: east, clear: true },
        Wedge { name: "kind 6 on a vertex", on: open, cells: &[((0, 0), STANDING)], triangle: CLOCKWISE, clear: true },
        Wedge { name: "kind 7 on a vertex", on: open, cells: &[((0, 0), DOOR)], triangle: CLOCKWISE, clear: false },
        Wedge { name: "kind 15", on: open, cells: &[((0, 0), 15)], triangle: CLOCKWISE, clear: false },
        Wedge { name: "the box's low corner's cell included", on: open, cells: &[((0, 0), WALL)], triangle: ends, clear: false },
        Wedge { name: "the box's high row included", on: open, cells: &[((2, 0), WALL)], triangle: ends, clear: false },
        Wedge { name: "the box's high column included", on: open, cells: &[((0, 2), WALL)], triangle: ends, clear: false },
        Wedge { name: "a middle on an edge is inside", on: open, cells: &[((0, 0), WALL)], triangle: [Vec2::new(0.25, 0.0), Vec2::new(0.25, 1.0), Vec2::new(1.0, 0.0)], clear: false },
        Wedge { name: "just past the edge", on: open, cells: &[((0, 0), WALL)], triangle: [Vec2::new(0.3, 0.0), Vec2::new(0.3, 1.0), Vec2::new(1.0, 0.0)], clear: true },
        Wedge { name: "a wall in the box past the hypotenuse", on: open, cells: &[((2, 2), WALL)], triangle: wide, clear: true },
        Wedge { name: "a wall inside", on: open, cells: &[((2, 2), WALL), ((1, 1), WALL)], triangle: wide, clear: false },
        Wedge { name: "the other winding holds no middle", on: open, cells: &[((0, 0), WALL), ((0, 1), WALL), ((1, 0), WALL)], triangle: [a, c, b], clear: true },
        Wedge { name: "a NaN cross product passes its test", on: open, cells: &[((0, 0), WALL)], triangle: [Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(1.0, f32::NAN)], clear: false },
        Wedge { name: "the first edge's test alone decides", on: open, cells: &[((0, 0), WALL)], triangle: [Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0), Vec2::new(0.0, f32::NAN)], clear: true },
    ];
    for row in rows {
        let mut g = (row.on)();
        for &((r, c), kind) in row.cells {
            g.set_kind(r, c, kind);
        }
        assert_eq!(g.triangle_clear(row.triangle), row.clear, "{}", row.name);
    }
    let mut g = open();
    g.bytes[0] = 0xF0 | 1;
    assert!(g.triangle_clear(CLOCKWISE), "both counters full: the kind alone counts");
    // A wall's middle at the grid's padding, not half a cell.
    let mut g = open();
    g.padding = WIDE_PADDING;
    g.set_kind(0, 0, WALL);
    assert!(
        !g.triangle_clear([Vec2::new(0.4, 0.4), Vec2::new(0.4, 0.7), Vec2::new(0.7, 0.4)]),
        "the middle at (0.5, 0.5)"
    );
    assert!(
        g.triangle_clear([Vec2::new(0.1, 0.1), Vec2::new(0.1, 0.4), Vec2::new(0.4, 0.1)]),
        "not at (0.25, 0.25)"
    );
    // A cell off the grid is a wall at the base corner.
    let g = make(vec![0u8; 1], 1);
    assert!(
        !g.triangle_clear([Vec2::new(-0.1, -0.1), Vec2::new(-0.1, 1.0), Vec2::new(1.0, -0.1)]),
        "the corner inside"
    );
    assert!(
        g.triangle_clear([Vec2::new(0.1, 0.1), Vec2::new(0.1, 1.0), Vec2::new(1.0, 0.1)]),
        "the corner outside"
    );
}
