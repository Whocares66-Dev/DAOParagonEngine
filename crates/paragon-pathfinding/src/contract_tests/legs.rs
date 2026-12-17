//! A search's legs (`Pathfinder::RunLeg` 0x00A4D1F0): each from where the last one's commit stopped to the next route
//! node or the goal, a node on a wall passed over, a failed leg's retry with the penalties off, two failures in a row
//! giving up, the corner a leg commits short of (`IsGentleTurn` 0x00A4C140, `IsObtuseTurn` 0x00A4BAA0), the cells a leg
//! appends (`AppendCellPath` 0x00A4C630), and the fine search's first step out of the start (0x00A55680).

use super::*;
use crate::path_search::corner_is_obtuse;
use crate::pathfinder::{NO_STEP, append_cell_path, corner_is_sharp, turns};

/// A leg's fine path, start first: V[4] to V[0] of the exe's goal-first vector.
const LEG: [(i32, i32); 5] = [(0, 0), (0, 1), (1, 2), (2, 2), (2, 3)];

/// Cells one king's step apart.
fn adjacent(a: (i32, i32), b: (i32, i32)) -> bool {
    (a.0 - b.0).abs().max((a.1 - b.1).abs()) == 1
}

/// The crowd ring (bits 6 and 7) set on every cell of a column, which a wide mover's fine search will not step onto
/// with its filter on.
fn crowd_column(g: &mut WalkGrid, column: i32) {
    for r in 0..g.rows {
        g.bytes[(r * g.columns + column) as usize] |= RING_ONE;
    }
}

/// The row of blocks walled across a column, `gap` its one open row.
fn walled_across(column: i32, gap: Option<i32>) -> WalkGrid {
    let mut g = row_of_blocks();
    for r in 0..25 {
        g.set_kind(r, column, WALL);
    }
    if let Some(r) = gap {
        g.set_kind(r, column, OPENED);
    }
    g
}

/// When a leg ends at its route node, the pathfinder shall start the next leg where that leg's commit stopped, so the
/// cells walked are one chain of king's steps, no cell twice, the goal's last. [RunLeg 0x00A4D1F0: 0x00A4D248,
/// 0x00A4D324, 0x00A4D758]
#[test]
fn each_leg_starts_where_the_last_ones_commit_stopped() {
    let g = row_of_blocks();
    let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
    assert!(found.complete);
    assert_eq!(found.cells.first(), Some(&(2, 1)));
    assert!(
        found.cells.windows(2).all(|w| adjacent(w[0], w[1])),
        "{:?}",
        found.cells
    );
    let mut seen = found.cells.clone();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), found.cells.len(), "no cell twice");
    assert_eq!(
        found.cells.iter().filter(|&&c| c == (2, 23)).count(),
        1,
        "no leg after the last"
    );
    assert_eq!(found.cells.last(), Some(&(2, 23)));
    assert_eq!(
        g.planned_nodes((2, 1), (2, 23)),
        upper(0..=4),
        "a leg between each pair of blocks"
    );
}

/// If a route node's entrance cell is kind 8 or more, then the pathfinder shall aim the leg past it at the next node,
/// and the route's last leg at the goal's own cell. [RunLeg 0x00A4D1F0: 0x00A4D339-0x00A4D3A5]
#[test]
fn a_leg_passes_over_a_node_on_a_wall_and_the_last_aims_at_the_goal() {
    let mut g = row_of_blocks();
    g.set_kind(2, 7, WALL);
    g.set_kind(2, 12, WALL);
    let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
    assert!(found.complete && found.barred.is_none(), "{:?}", found.cells);
    assert_eq!(
        found.cells.last(),
        Some(&(2, 23)),
        "the goal's cell, not block 4's entrance (2, 22)"
    );
    assert!(!found.cells.contains(&(2, 7)) && !found.cells.contains(&(2, 12)));
}

/// If an end of a search is off the grid, then the pathfinder shall answer no route, with a coarse level or without.
/// [RunLeg 0x00A4D1F0: 0x00A4D3C3-0x00A4D3ED]
#[test]
fn an_end_off_the_grid_is_no_route() {
    let g = row_of_blocks();
    assert!(
        g.search_route((2, 1), (2, 30), Mover::default()).is_none(),
        "a goal off the grid"
    );
    assert!(
        g.search_route((-1, 1), (2, 23), Mover::default()).is_none(),
        "a start off the grid"
    );
    assert!(
        open_of(25).search_route((2, 1), (2, 30), Mover::default()).is_none(),
        "no coarse level"
    );
}

/// Setup 0x00A4D8E0 returns 5 before searching any cells when the map abstraction is missing (the test grids carry a
/// one-block abstraction, so this one's levels are cleared).
#[test]
fn setup_rejects_a_missing_map_abstraction() {
    let mut g = open();
    g.levels = Arc::new(Vec::new());
    g.set_kind(5, 5, WALL);
    let scene = Ground {
        walks: false,
        ..Ground::flat(0.0)
    };
    assert_eq!(
        request_once(&g, &mut None, centre(&g, 5, 1), centre(&g, 5, 8), Some(&scene)).answer,
        Answer::NoPath
    );
}

/// If a leg falls short, then the pathfinder shall search the next legs with the penalties and the ring filter off
/// until a leg reaches its end, from the walk's start when there are no route nodes. [RunLeg 0x00A4D1F0: 0x00A4D2E0,
/// 0x00A4D3F9, 0x00A4D40C, 0x00A4D81F, 0x00A4D857]
#[test]
fn a_leg_after_a_failed_one_is_searched_with_the_penalties_off() {
    let mut flat = single_region(open_of(25));
    crowd_column(&mut flat, 12);
    let found = flat.search_route((2, 1), (2, 23), wide_mover(&flat)).expect("a search");
    assert!(found.complete && found.barred.is_none(), "{:?}", found.cells);
    assert_eq!(found.cells.last(), Some(&(2, 23)));
    assert_eq!(
        found.cells.iter().filter(|&&c| c == (2, 1)).count(),
        2,
        "the start walked twice: the retry from it"
    );
    let narrow = flat.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
    assert!(narrow.complete);
    assert_eq!(
        narrow.cells.iter().filter(|&&c| c == (2, 1)).count(),
        1,
        "a narrow mover's first leg reaches"
    );
    let mut g = row_of_blocks();
    crowd_column(&mut g, 6);
    crowd_column(&mut g, 16);
    let found = g.search_route((2, 1), (2, 23), wide_mover(&g)).expect("a search");
    assert!(
        found.complete && found.barred.is_none(),
        "two failures not in a row: {:?}",
        found.cells
    );
    assert_eq!(found.cells.last(), Some(&(2, 23)));
}

/// If two legs in a row fall short, or the route's last does, then the pathfinder shall end the search with no point
/// for the leg's end: the path ends one king's step before the node the cell search kept. [RunLeg 0x00A4D1F0:
/// 0x00A4D81F, 0x00A4D868, 0x00A4D891]
#[test]
fn a_search_that_falls_short_ends_one_step_before_its_kept_node() {
    struct Short {
        name: &'static str,
        grid: fn() -> WalkGrid,
        kept_column: Option<i32>,
    }
    fn walled_in_goal() -> WalkGrid {
        let mut g = row_of_blocks();
        for r in 1..=3 {
            for c in 22..=24 {
                if (r, c) != (2, 23) {
                    g.set_kind(r, c, WALL);
                }
            }
        }
        g
    }
    fn wall_at_6() -> WalkGrid {
        walled_across(6, None)
    }
    #[rustfmt::skip]
    let rows = [
        Short { name: "the last leg short of a walled-in goal", grid: walled_in_goal, kept_column: None },
        Short { name: "two short legs at a wall across column 6", grid: wall_at_6, kept_column: Some(5) },
    ];
    for row in rows {
        let g = (row.grid)();
        let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert!(!found.complete && found.barred.is_none(), "{}", row.name);
        let kept = *found.cells.last().expect("cells");
        if let Some(column) = row.kept_column {
            assert_eq!(kept.1, column, "{}: the kept node by the wall", row.name);
        }
        let (a, b) = (centre(&g, 2, 1), centre(&g, 2, 23));
        let last = g
            .find_route(a, b, Mover::default())
            .expect("a path")
            .points
            .last()
            .expect("points")
            .xy();
        assert_ne!(last, b, "{}: no goal point", row.name);
        assert_ne!(
            last,
            g.cell_position(kept.0, kept.1).xy(),
            "{}: no point for the kept node",
            row.name
        );
        assert!(adjacent(g.cell_of(last), kept), "{}: {last:?} {kept:?}", row.name);
    }
    let round = walled_across(6, Some(20));
    assert!(
        round
            .search_route((2, 1), (2, 23), Mover::default())
            .expect("a search")
            .complete,
        "a gap far below: none short"
    );
}

/// When a leg's cells are added, the pathfinder shall append them start first at each cell's position, the first leg
/// without its start cell, and stop cut cells short of the leg's end. [AppendCellPath 0x00A4C630: 0x00A4C693,
/// 0x00A4C695; RunLeg 0x00A4D1F0: 0x00A4D789, 0x00A4D7DB; CellPosition 0x00A49B70]
#[test]
fn a_legs_cells_are_appended_start_first_short_of_its_end() {
    struct Append {
        name: &'static str,
        path: &'static [(i32, i32)],
        cut: usize,
        first_leg: bool,
        appended: &'static [(i32, i32)],
    }
    #[rustfmt::skip]
    let rows = [
        Append { name: "a later leg: its start cell, not its end's", path: &LEG, cut: 0, first_leg: false, appended: &LEG[..4] },
        Append { name: "the first leg: without its start cell", path: &LEG, cut: 0, first_leg: true, appended: &LEG[1..4] },
        Append { name: "cut 2 short", path: &LEG, cut: 2, first_leg: false, appended: &LEG[..2] },
        Append { name: "cut 2 short, the first leg", path: &LEG, cut: 2, first_leg: true, appended: &LEG[1..2] },
        Append { name: "cut 1 short", path: &LEG, cut: 1, first_leg: false, appended: &LEG[..3] },
        Append { name: "cut 3 short: the start cell alone", path: &LEG, cut: 3, first_leg: false, appended: &LEG[..1] },
        Append { name: "cut 3 short of the first leg: nothing", path: &LEG, cut: 3, first_leg: true, appended: &[] },
        Append { name: "cut 4: nothing", path: &LEG, cut: 4, first_leg: false, appended: &[] },
        Append { name: "a leg of one cell: nothing", path: &LEG[..1], cut: 0, first_leg: false, appended: &[] },
        Append { name: "no cells: nothing", path: &[], cut: 0, first_leg: true, appended: &[] },
    ];
    for row in rows {
        assert_eq!(
            append_cell_path(row.path, row.cut, row.first_leg),
            row.appended,
            "{}",
            row.name
        );
    }
    let mut g = open();
    g.padding = WIDE_PADDING;
    g.base = Vec2::new(1.0, 1.0);
    let mut heights = vec![0i16; 100];
    heights[2 * 10 + 3] = 7;
    g.heights = Arc::new(heights);
    g.height_unit = 0.25;
    assert_eq!(
        g.cell_position(2, 3),
        Vec3::new(3.0, 2.5, 1.75),
        "a cell at its position and height"
    );
    assert_ne!(
        g.cell_position(2, 3).xy(),
        g.centre(2, 3).xy(),
        "not the half-cell middle"
    );
    assert_eq!(
        g.cell_position(-1, 3),
        Vec3::new(1.0, 1.0, 0.0),
        "off the grid: the base corner"
    );
    let route = walled_across(8, Some(20));
    let (a, b) = (
        centre(&route, 2, 1) + Vec2::new(0.1, 0.05),
        centre(&route, 2, 23) - Vec2::new(0.05, 0.1),
    );
    let traced = route
        .find_route_with::<f32>(a, b, Mover::default(), false, None, &mut Randoms::default())
        .expect("a route");
    let points: Vec<Vec2> = traced.points.iter().map(|p| p.xy()).collect();
    assert!(traced.barred.is_none() && points.len() > 2, "{points:?}");
    assert_eq!((points.first(), points.last()), (Some(&a), Some(&b)), "the exact ends");
    let cells: Vec<(i32, i32)> = points[1..points.len() - 1].iter().map(|&p| route.cell_of(p)).collect();
    for (&p, &(r, c)) in points[1..].iter().zip(&cells) {
        assert_eq!(p, route.cell_position(r, c).xy());
    }
    assert!(
        !cells.contains(&(2, 1)) && !cells.contains(&(2, 23)),
        "neither end's cell: {cells:?}"
    );
    let mut chain = vec![(2, 1)];
    chain.extend(&cells);
    chain.push((2, 23));
    assert!(chain.windows(2).all(|w| adjacent(w[0], w[1])), "{chain:?}");
    let smoothed = route.find_route(a, b, Mover::default()).expect("a route");
    assert_eq!(
        (
            smoothed.points.first().map(|p| p.xy()),
            smoothed.points.last().map(|p| p.xy())
        ),
        (Some(a), Some(b))
    );
}

/// When a leg ends at a route node, the pathfinder shall commit short of it by half the leg's run in the end block at a
/// sharp turn, a quarter at an obtuse one, nothing at a gentle one. [RunLeg 0x00A4D1F0: 0x00A4D57D; IsGentleTurn
/// 0x00A4C140; IsObtuseTurn 0x00A4BAA0]
#[test]
fn a_leg_commits_short_of_a_sharp_corner_by_half_its_run_in_the_end_block() {
    struct Cut {
        name: &'static str,
        to: usize,
        next: (i32, i32),
        sharp: bool,
        obtuse: bool,
        cut: usize,
    }
    // Along row 2 from column 0 to the entrance (2, `to`), the leg's end in block 1 (columns 5 to 9).
    #[rustfmt::skip]
    let rows = [
        Cut { name: "straight on: sharp, obtuse, halved again to 0", to: 7, next: (2, 12), sharp: true, obtuse: true, cut: 0 },
        Cut { name: "back on itself: gentle, nothing", to: 7, next: (2, 3), sharp: false, obtuse: false, cut: 0 },
        Cut { name: "down at the entrance: half the run of 2", to: 7, next: (12, 7), sharp: true, obtuse: false, cut: 1 },
        Cut { name: "down and on to the right: halved again, 0 of 1", to: 7, next: (12, 9), sharp: true, obtuse: true, cut: 0 },
        Cut { name: "a run of 4, down and right: 2", to: 9, next: (12, 9), sharp: true, obtuse: false, cut: 2 },
        Cut { name: "a run of 4, sharp and obtuse: 1", to: 9, next: (12, 12), sharp: true, obtuse: true, cut: 1 },
    ];
    let g = row_of_blocks();
    for row in rows {
        let path: Vec<(i32, i32)> = (0..=row.to as i32).map(|c| (2, c)).collect();
        let end = (2, row.to as i32);
        assert_eq!(
            (
                corner_is_sharp((2, 0), end, row.next),
                corner_is_obtuse((2, 0), end, row.next)
            ),
            (row.sharp, row.obtuse),
            "{}",
            row.name
        );
        assert_eq!(g.corner_cut(&path, row.next), row.cut, "{}", row.name);
    }
}

/// When a corner's turn is asked, the pathfinder shall call it sharp when its unit rays differ by a squared length of
/// 1.0 or more or NaN (60° the strict edge), a ray of no length being +x. [IsGentleTurn 0x00A4C140: 0x00A4C1B9,
/// 0x00A4C20D, 0x00A4C27B-0x00A4C293; Vector3::Normalized 0x00451A30]
#[test]
fn a_turn_is_sharp_at_60_degrees_or_more() {
    struct Turn {
        name: &'static str,
        points: [(i32, i32); 3],
        sharp: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Turn { name: "a hairpin, the same ray", points: [(0, -5), (0, 0), (0, -9)], sharp: false },
        Turn { name: "45 degrees", points: [(0, -4), (0, 0), (3, -3)], sharp: false },
        Turn { name: "45 degrees away from the origin", points: [(4, 4), (1, 1), (1, 6)], sharp: false },
        Turn { name: "straight on", points: [(0, -4), (0, 0), (0, 6)], sharp: true },
        Turn { name: "a right angle", points: [(0, -4), (0, 0), (5, 0)], sharp: true },
        Turn { name: "a right angle elsewhere", points: [(-3, 2), (0, 2), (0, 9)], sharp: true },
        Turn { name: "59 degrees", points: [(0, -1000), (0, 0), (857, -515)], sharp: false },
        Turn { name: "61 degrees", points: [(0, -1000), (0, 0), (875, -485)], sharp: true },
        Turn { name: "59.9 degrees", points: [(0, -10000), (0, 0), (8652, -5015)], sharp: false },
        Turn { name: "60.1 degrees", points: [(0, -10000), (0, 0), (8669, -4985)], sharp: true },
        Turn { name: "no first ray: +x against +x", points: [(3, 3), (3, 3), (3, 8)], sharp: false },
        Turn { name: "no first ray: +x against -x", points: [(3, 3), (3, 3), (3, 0)], sharp: true },
        Turn { name: "no first ray: +x against the rows", points: [(3, 3), (3, 3), (8, 3)], sharp: true },
        Turn { name: "no last ray", points: [(3, 8), (3, 3), (3, 3)], sharp: false },
        Turn { name: "no rays", points: [(3, 3), (3, 3), (3, 3)], sharp: false },
    ];
    for row in rows {
        let [p1, p2, p3] = row.points;
        assert_eq!(corner_is_sharp(p1, p2, p3), row.sharp, "{}", row.name);
        assert_eq!(corner_is_sharp(p3, p2, p1), row.sharp, "{}: symmetric", row.name);
    }
    for (a, c, want) in [
        ((0, -4), (3, -3), false),
        ((0, -4), (0, 6), true),
        ((0, -4), (5, 0), true),
        ((2, -1), (1, -3), false),
    ] {
        for k in [2, 3, 17] {
            assert_eq!(
                corner_is_sharp((a.0 * k, a.1 * k), (0, 0), c),
                want,
                "{a:?} x{k}: directions, not lengths"
            );
            assert_eq!(corner_is_sharp(a, (0, 0), (c.0 * k, c.1 * k)), want, "{c:?} x{k}");
        }
    }
}

/// When the cell search steps out of its start, the pathfinder shall charge the first step the 1.0 of a turn unless it
/// is the (−1, −1) step. [PushOpenNode 0x00A552E0: 0x00A5534D-0x00A55369; FineSearch's start word 0x00A55680]
#[test]
fn the_first_step_out_of_the_start_pays_a_turn_but_the_minus_one_minus_one_step() {
    for (dr, dc) in [(0, 1), (0, -1), (1, 0), (-1, 0), (-1, -1), (-1, 1), (1, -1), (1, 1)] {
        let code = ((3 * dc + dr + 4) & 15) as u8;
        assert_eq!(turns(code, NO_STEP), (dr, dc) != (-1, -1), "step ({dr}, {dc})");
    }
    let (path, reached) = open()
        .fine_search((5, 5), (3, 4), Mover::default(), true)
        .expect("open ground");
    assert!(reached);
    assert_eq!(
        path,
        vec![(5, 5), (4, 4), (3, 4)],
        "the way that starts with (-1, -1) costs 2.5, north first 3.5"
    );
}

/// When a cell path is searched, the pathfinder shall step onto a shut door's kind 7 at its cost and never onto kind 8
/// or out of kind 9. [MapSearchEnvironment 0x00A461A0, 0x00A45AA0; RunLeg 0x00A4D1F0; RequestPath 0x0073EA80]
#[test]
fn a_cell_path_goes_round_walls_and_through_a_door_at_a_cost() {
    let mut g = grid();
    for r in 2..10 {
        g.set_kind(r, 5, WALL);
    }
    let path = g
        .find_path::<f32>(centre(&g, 8, 1), centre(&g, 8, 8), None, &mut Randoms::default())
        .expect("round the wall");
    assert!(path.len() > 2);
    let mut door = single_region(open());
    for r in 0..10 {
        door.set_kind(r, 5, WALL);
    }
    let (a, b) = (centre(&door, 5, 1), centre(&door, 5, 8));
    assert!(
        door.search((5, 1), (5, 8), Mover::default()).is_none(),
        "a wall of 8 is not crossed"
    );
    let foot = door
        .find_path::<f32>(a, b, None, &mut Randoms::default())
        .expect("as near as it goes");
    assert_eq!(
        door.cell_of(foot.last().unwrap().xy()).1,
        3,
        "one cell before the wall's foot"
    );
    door.set_kind(5, 5, DOOR);
    assert!(
        door.search((5, 1), (5, 8), Mover::default())
            .expect("through the door")
            .contains(&(5, 5))
    );
    let route = door.find_route(a, b, Mover::default()).expect("an answer");
    assert!(route.points.is_empty());
    assert_eq!(route.barred.map(|p| door.cell_of(p)), Some((5, 5)));
    assert_eq!(route.call, 1, "one region: the 6 on the first call");
    assert!(door.find_path::<f32>(a, b, None, &mut Randoms::default()).is_none());
    let mut round = door.clone();
    round.set_kind(5, 5, WALL);
    round.set_kind(0, 5, OPENED);
    let around = round.find_route(a, b, Mover::default()).expect("an answer");
    assert!(
        around.barred.is_none() && around.points.len() > 2,
        "{:?}",
        around.points
    );
    assert_eq!(around.call, 1, "a path round walked on the first call");
    let mut clear = open();
    clear.set_kind(9, 9, WALL);
    assert_eq!(
        clear.find_route(a, b, Mover::default()).expect("a straight walk").call,
        1
    );
    assert!(door.search((5, 1), (5, 5), Mover::default()).is_some());
    let mut pit = open();
    pit.set_kind(5, 5, OUTSIDE);
    assert!(pit.search((5, 5), (5, 8), Mover::default()).is_none(), "out of kind 9");
    assert!(pit.search((5, 8), (5, 5), Mover::default()).is_none(), "onto kind 9");
}
