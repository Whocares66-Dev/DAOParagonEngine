//! The searches' graphs: a cell's steps and their costs for the fine search (`MapSearchEnvironment::GetSuccessors`
//! 0x00A461A0, `Cost` 0x00A45AA0, `IsDoorCell` 0x00A45570), and a node's for the coarse searches
//! (`MapAbstractionSearchEnvironment::GetSuccessors` 0x00A45F20 with `SetRouteMask` 0x00A464D0, `Cost` 0x00A457E0;
//! `MapSuperAbstractionSearchEnvironment::Cost` 0x00A45670).

use super::*;

fn step_ok(grid: &WalkGrid, from: (i32, i32), to: (i32, i32), m: Mover, penalties: bool) -> bool {
    grid.fine_steps(from, m, penalties)
        .find_map(|(cell, allowed)| (cell == to).then_some(allowed))
        .expect("all eight neighbours take a look")
}

#[test]
fn a_refused_step_still_takes_its_place_in_the_fine_search_budget() {
    let mut grid = open();
    grid.set_kind(5, 6, WALL);
    grid.set_kind(6, 5, DOOR);
    assert_eq!(
        grid.fine_steps(FROM_CELL, Mover::default(), true).collect::<Vec<_>>(),
        [
            ((5, 6), false),
            ((5, 4), true),
            ((6, 5), true),
            ((4, 5), true),
            ((4, 4), true),
            ((4, 6), false),
            ((6, 4), false),
            ((6, 6), false),
        ]
    );
}

/// The cell the step-cost requirements price, in the middle of a 10 by 10 grid, and a goal away from it.
const COST_CELL: (i32, i32) = (5, 5);
const COST_GOAL: (i32, i32) = (0, 9);
/// A cell's placeable counter of 1 (bits 4-5) and ring counter of 1 (bits 6-7).
const COUNTER_ONE: u8 = 0x10;
/// The charge `MapSuperAbstractionSearchEnvironment::Cost` adds: twice `SuperBlockCells` (0x00A49CB0) on the super-cost
/// grid, whose first level's blocks are 4 cells.
const SUPER_SIDE: f32 = 16.0;
/// The charge `MapAbstractionSearchEnvironment::Cost` adds: twice the first level's block cells (0x00A458FE,
/// 0x00A45A43).
const FIRST_SIDE: f32 = 10.0;
/// A block past the first-cost grid's level.
const OFF_LEVEL: u32 = 99;
/// The octile distance of 3 diagonal and 2 straight steps, the diagonals times the double at 0x00B55040 (bits
/// 0x3FF6A09E60000000, the float sqrt(2) widened), rounded at each operation (0x00A4572B, 0x00A4589C).
const OCTILE_3_2: f32 = 6.242_640_5;

/// When a cell step's cost is asked, the search environment shall immediately answer 1 orthogonal or 1.5 diagonal, plus
/// with penalties on each charge of the cell landed on unless it is the goal. [Cost 0x00A45AA0: 0x00A45B28, 0x00A45B32,
/// 0x00A45B5C-0x00A45CBF]
#[test]
fn a_cell_step_costs_its_length_and_the_charges_of_the_cell_it_lands_on() {
    struct Cost {
        name: &'static str,
        cells: &'static [((i32, i32), u8)],
        class: u8,
        diagonal: bool,
        penalties: bool,
        onto_goal: bool,
        cost: f32,
    }
    #[rustfmt::skip]
    let rows = [
        Cost { name: "a step", cells: &[], class: 0, diagonal: false, penalties: true, onto_goal: false, cost: 1.0 },
        Cost { name: "a diagonal", cells: &[], class: 0, diagonal: true, penalties: true, onto_goal: false, cost: 1.5 },
        Cost { name: "a ghost's step", cells: &[], class: 1, diagonal: false, penalties: true, onto_goal: false, cost: 1.0 },
        Cost { name: "class 0 onto kind 6: + 7", cells: &[((5, 5), STANDING)], class: 0, diagonal: false, penalties: true, onto_goal: false, cost: 8.0 },
        Cost { name: "class 0 onto kind 6 diagonally", cells: &[((5, 5), STANDING)], class: 0, diagonal: true, penalties: true, onto_goal: false, cost: 8.5 },
        Cost { name: "class 0 onto kind 5: nothing", cells: &[((5, 5), GHOST)], class: 0, diagonal: false, penalties: true, onto_goal: false, cost: 1.0 },
        Cost { name: "class 1 onto kind 5: + 7", cells: &[((5, 5), GHOST)], class: 1, diagonal: false, penalties: true, onto_goal: false, cost: 8.0 },
        Cost { name: "class 1 onto kind 5 diagonally", cells: &[((5, 5), GHOST)], class: 1, diagonal: true, penalties: true, onto_goal: false, cost: 8.5 },
        Cost { name: "class 1 onto kind 6: nothing", cells: &[((5, 5), STANDING)], class: 1, diagonal: false, penalties: true, onto_goal: false, cost: 1.0 },
        Cost { name: "class 0, ring 1: + 3", cells: &[((5, 5), 0x40)], class: 0, diagonal: false, penalties: true, onto_goal: false, cost: 4.0 },
        Cost { name: "class 0, ring 2: a flat 3", cells: &[((5, 5), 0x80)], class: 0, diagonal: false, penalties: true, onto_goal: false, cost: 4.0 },
        Cost { name: "class 0, ring 3, diagonally", cells: &[((5, 5), 0xC0)], class: 0, diagonal: true, penalties: true, onto_goal: false, cost: 4.5 },
        Cost { name: "class 1 pays no ring", cells: &[((5, 5), 0xC0)], class: 1, diagonal: false, penalties: true, onto_goal: false, cost: 1.0 },
        Cost { name: "kind 7: + 8", cells: &[((5, 5), DOOR)], class: 0, diagonal: false, penalties: true, onto_goal: false, cost: 9.0 },
        Cost { name: "kind 7 for class 1, diagonally", cells: &[((5, 5), DOOR)], class: 1, diagonal: true, penalties: true, onto_goal: false, cost: 9.5 },
        Cost { name: "one diagonal wall: + 1", cells: &[((6, 6), WALL)], class: 0, diagonal: false, penalties: true, onto_goal: false, cost: 2.0 },
        Cost { name: "two diagonal walls, kinds 8 and 9", cells: &[((6, 6), WALL), ((4, 4), OUTSIDE)], class: 0, diagonal: false, penalties: true, onto_goal: false, cost: 3.0 },
        Cost { name: "three, kind 15 among them", cells: &[((6, 6), WALL), ((4, 4), OUTSIDE), ((6, 4), 15)], class: 0, diagonal: false, penalties: true, onto_goal: false, cost: 4.0 },
        Cost { name: "four diagonal walls", cells: &[((6, 6), WALL), ((4, 4), OUTSIDE), ((6, 4), 15), ((4, 6), WALL)], class: 0, diagonal: false, penalties: true, onto_goal: false, cost: 5.0 },
        Cost { name: "orthogonal walls are never read", cells: &[((6, 5), WALL), ((4, 5), WALL), ((5, 6), OUTSIDE), ((5, 4), 15)], class: 0, diagonal: false, penalties: true, onto_goal: false, cost: 1.0 },
        Cost { name: "a diagonal door: + 1", cells: &[((4, 6), DOOR)], class: 0, diagonal: false, penalties: true, onto_goal: false, cost: 2.0 },
        Cost { name: "four diagonal doors: + 1 once", cells: &[((6, 6), DOOR), ((4, 4), DOOR), ((6, 4), DOOR), ((4, 6), DOOR)], class: 1, diagonal: false, penalties: true, onto_goal: false, cost: 2.0 },
        Cost { name: "orthogonal doors add nothing", cells: &[((6, 5), DOOR), ((5, 4), DOOR)], class: 0, diagonal: false, penalties: true, onto_goal: false, cost: 1.0 },
        Cost { name: "two walls and a door diagonal to it", cells: &[((4, 4), WALL), ((6, 6), OUTSIDE), ((4, 6), DOOR)], class: 0, diagonal: false, penalties: true, onto_goal: false, cost: 4.0 },
        Cost { name: "a placeable counter of 1: + 2", cells: &[((5, 5), COUNTER_ONE)], class: 0, diagonal: false, penalties: true, onto_goal: false, cost: 3.0 },
        Cost { name: "a placeable counter of 3 for class 1", cells: &[((5, 5), 0x30)], class: 1, diagonal: false, penalties: true, onto_goal: false, cost: 3.0 },
        Cost { name: "ring and placeable counter: + 3 + 2", cells: &[((5, 5), 0x50)], class: 0, diagonal: false, penalties: true, onto_goal: false, cost: 6.0 },
        Cost { name: "a ghost pays the counter alone", cells: &[((5, 5), 0x50)], class: 1, diagonal: false, penalties: true, onto_goal: false, cost: 3.0 },
        Cost { name: "everything on a stamp: 1 + 7 + 3 + 1 + 1 + 2", cells: &[((5, 5), 0x56), ((6, 6), WALL), ((4, 4), DOOR)], class: 0, diagonal: false, penalties: true, onto_goal: false, cost: 15.0 },
        Cost { name: "everything on a stamp diagonally", cells: &[((5, 5), 0x56), ((6, 6), WALL), ((4, 4), DOOR)], class: 0, diagonal: true, penalties: true, onto_goal: false, cost: 15.5 },
        Cost { name: "everything on a stamp for class 1: no stamp, no ring", cells: &[((5, 5), 0x56), ((6, 6), WALL), ((4, 4), DOOR)], class: 1, diagonal: false, penalties: true, onto_goal: false, cost: 5.0 },
        Cost { name: "everything on a door: 1 + 8 + 3 + 1 + 1 + 2", cells: &[((5, 5), 0x57), ((6, 6), WALL), ((4, 4), DOOR)], class: 0, diagonal: false, penalties: true, onto_goal: false, cost: 16.0 },
        Cost { name: "penalties off: the bare step", cells: &[((5, 5), 0x57), ((4, 4), WALL), ((6, 6), DOOR)], class: 0, diagonal: false, penalties: false, onto_goal: false, cost: 1.0 },
        Cost { name: "penalties off: the bare diagonal", cells: &[((5, 5), 0x57), ((4, 4), WALL), ((6, 6), DOOR)], class: 1, diagonal: true, penalties: false, onto_goal: false, cost: 1.5 },
        Cost { name: "penalties off on a stamp", cells: &[((5, 5), STANDING)], class: 0, diagonal: false, penalties: false, onto_goal: false, cost: 1.0 },
        Cost { name: "onto the goal: the bare step", cells: &[((5, 5), 0x57), ((4, 4), WALL), ((6, 6), DOOR)], class: 0, diagonal: false, penalties: true, onto_goal: true, cost: 1.0 },
        Cost { name: "onto the goal: the bare diagonal", cells: &[((5, 5), 0x57), ((4, 4), WALL), ((6, 6), DOOR)], class: 1, diagonal: true, penalties: true, onto_goal: true, cost: 1.5 },
        Cost { name: "onto the goal's stamp", cells: &[((5, 5), STANDING)], class: 0, diagonal: false, penalties: true, onto_goal: true, cost: 1.0 },
    ];
    for row in rows {
        let mut g = open();
        for &((r, c), byte) in row.cells {
            g.bytes[(r * 10 + c) as usize] = byte;
        }
        let goal = if row.onto_goal { COST_CELL } else { COST_GOAL };
        assert_eq!(
            g.step_cost(COST_CELL, row.diagonal, class(row.class), row.penalties, goal),
            row.cost,
            "{}",
            row.name
        );
    }
    let corner = open();
    assert_eq!(
        corner.step_cost((0, 0), false, class(0), true, COST_GOAL),
        4.0,
        "the corner: three diagonals off the grid"
    );
}

/// When a cell's steps are listed, the search environment shall immediately allow a step onto a neighbour exactly
/// where CanStep allows it and, with the ring filter on, the neighbour has no ring counter. [GetSuccessors 0x00A461A0:
/// 0x00A461EE-0x00A46202; CanStep 0x00A455C0]
#[test]
fn a_straight_step_is_one_can_step_allows_and_the_ring_filter_passes() {
    struct Straight {
        name: &'static str,
        byte: u8,
        height: i16,
        wide: bool,
        filter: bool,
        allowed: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Straight { name: "open level ground", byte: 0, height: 0, wide: false, filter: false, allowed: true },
        Straight { name: "a wall", byte: WALL, height: 0, wide: false, filter: false, allowed: false },
        Straight { name: "a rise of 9/16 m", byte: 0, height: 9, wide: false, filter: false, allowed: false },
        Straight { name: "a shut door is taken", byte: DOOR, height: 0, wide: false, filter: false, allowed: true },
        Straight { name: "ring 1, a wide mover, the filter on", byte: 0x40, height: 0, wide: true, filter: true, allowed: false },
        Straight { name: "ring 2, filter on", byte: 0x80, height: 0, wide: true, filter: true, allowed: false },
        Straight { name: "ring 3, filter on", byte: 0xC0, height: 0, wide: true, filter: true, allowed: false },
        Straight { name: "ring 3, filter off", byte: 0xC0, height: 0, wide: true, filter: false, allowed: true },
        Straight { name: "a narrow mover is never filtered", byte: 0x40, height: 0, wide: false, filter: true, allowed: true },
    ];
    let (r, c) = FROM_CELL;
    for row in rows {
        for to in [(r, c + 1), (r, c - 1), (r + 1, c), (r - 1, c)] {
            let mut g = stepped_grid();
            g.bytes[(to.0 * g.columns + to.1) as usize] = row.byte;
            set_height(&mut g, to, row.height);
            let m = if row.wide { wide_mover(&g) } else { Mover::default() };
            assert_eq!(
                step_ok(&g, FROM_CELL, to, m, row.filter),
                row.allowed,
                "{} at {to:?}",
                row.name
            );
        }
    }
}

/// When a cell's steps are listed, the search environment shall immediately allow a diagonal only when it passes
/// CanStep and the ring filter and both cells beside it are allowed and not kind 7. [GetSuccessors 0x00A461A0:
/// 0x00A4622F, 0x00A46288, 0x00A462E0, 0x00A4633E, 0x00A46343-0x00A46462]
#[test]
fn a_diagonal_needs_both_cells_beside_it_steppable_and_neither_a_door() {
    struct Diagonal {
        name: &'static str,
        beside: Option<(i32, i32)>,
        byte: u8,
        height: i16,
        diagonal: (i32, i32),
        wide: bool,
        filter: bool,
        allowed: bool,
    }
    // From (5, 5): the cell set is one beside the diagonal or the diagonal itself.
    #[rustfmt::skip]
    let rows = [
        Diagonal { name: "open ground", beside: None, byte: 0, height: 0, diagonal: (6, 6), wide: false, filter: false, allowed: true },
        Diagonal { name: "a wall east refuses south-east", beside: Some((5, 6)), byte: WALL, height: 0, diagonal: (6, 6), wide: false, filter: false, allowed: false },
        Diagonal { name: "a wall east refuses north-east", beside: Some((5, 6)), byte: WALL, height: 0, diagonal: (4, 6), wide: false, filter: false, allowed: false },
        Diagonal { name: "a wall east leaves south-west", beside: Some((5, 6)), byte: WALL, height: 0, diagonal: (6, 4), wide: false, filter: false, allowed: true },
        Diagonal { name: "a wall east leaves north-west", beside: Some((5, 6)), byte: WALL, height: 0, diagonal: (4, 4), wide: false, filter: false, allowed: true },
        Diagonal { name: "a wall north refuses north-west", beside: Some((4, 5)), byte: WALL, height: 0, diagonal: (4, 4), wide: false, filter: false, allowed: false },
        Diagonal { name: "a wall north leaves south-east", beside: Some((4, 5)), byte: WALL, height: 0, diagonal: (6, 6), wide: false, filter: false, allowed: true },
        Diagonal { name: "a door south refuses south-east", beside: Some((6, 5)), byte: DOOR, height: 0, diagonal: (6, 6), wide: false, filter: false, allowed: false },
        Diagonal { name: "a door west refuses south-west", beside: Some((5, 4)), byte: DOOR, height: 0, diagonal: (6, 4), wide: false, filter: false, allowed: false },
        Diagonal { name: "a door west leaves north-east", beside: Some((5, 4)), byte: DOOR, height: 0, diagonal: (4, 6), wide: false, filter: false, allowed: true },
        Diagonal { name: "a door north refuses north-east", beside: Some((4, 5)), byte: DOOR, height: 0, diagonal: (4, 6), wide: false, filter: false, allowed: false },
        Diagonal { name: "an orthogonal step refused by its height", beside: Some((5, 6)), byte: 0, height: 9, diagonal: (6, 6), wide: false, filter: false, allowed: false },
        Diagonal { name: "a crowded cell beside, filter on", beside: Some((6, 5)), byte: 0x40, height: 0, diagonal: (6, 4), wide: true, filter: true, allowed: false },
        Diagonal { name: "a crowded cell beside, filter off", beside: Some((6, 5)), byte: 0x40, height: 0, diagonal: (6, 6), wide: true, filter: false, allowed: true },
        Diagonal { name: "a crowded cell south leaves north-west", beside: Some((6, 5)), byte: 0x40, height: 0, diagonal: (4, 4), wide: true, filter: true, allowed: true },
        Diagonal { name: "a wall on the diagonal itself", beside: Some((6, 6)), byte: WALL, height: 0, diagonal: (6, 6), wide: true, filter: false, allowed: false },
        Diagonal { name: "a rise on the diagonal itself", beside: Some((6, 6)), byte: 0, height: 9, diagonal: (6, 6), wide: true, filter: false, allowed: false },
        Diagonal { name: "a ring on the diagonal, filter on", beside: Some((6, 6)), byte: 0x80, height: 0, diagonal: (6, 6), wide: true, filter: true, allowed: false },
        Diagonal { name: "a ring on the diagonal, filter off", beside: Some((6, 6)), byte: 0x80, height: 0, diagonal: (6, 6), wide: true, filter: false, allowed: true },
    ];
    for row in rows {
        let mut g = stepped_grid();
        if let Some(at) = row.beside {
            g.bytes[(at.0 * g.columns + at.1) as usize] = row.byte;
            set_height(&mut g, at, row.height);
        }
        let m = if row.wide { wide_mover(&g) } else { Mover::default() };
        assert_eq!(
            step_ok(&g, FROM_CELL, row.diagonal, m, row.filter),
            row.allowed,
            "{}",
            row.name
        );
    }
    let mut g = open();
    g.set_kind(6, 5, WALL);
    assert!(
        !step_ok(&g, (5, 5), (6, 6), Mover::default(), true),
        "a wall beside, on the open grid"
    );
    g.set_kind(6, 5, 0);
    g.set_kind(5, 6, DOOR);
    assert!(
        !step_ok(&g, (5, 5), (6, 6), Mover::default(), true),
        "a door beside, on the open grid"
    );
}

/// When two open neighbours tie nearest a walled-off goal, the pathfinder shall end the leg on the one listed first,
/// the neighbours listed in this order: east, west, south, north. [GetSuccessors 0x00A461A0: the pushes 0x00A4621C to
/// 0x00A464B9; PushOpenNode 0x00A552E0]
#[test]
fn a_walled_off_leg_ends_on_the_neighbour_listed_first_east_west_south_north() {
    struct Tie {
        name: &'static str,
        goal: (i32, i32),
        open: [(i32, i32); 2],
        ends_on: (i32, i32),
    }
    let (r, c) = FROM_CELL;
    let (east, west, south, north) = ((r, c + 1), (r, c - 1), (r + 1, c), (r - 1, c));
    #[rustfmt::skip]
    let rows = [
        Tie { name: "east before north", goal: (r - 1, c + 1), open: [east, north], ends_on: east },
        Tie { name: "west before north", goal: (r - 1, c - 1), open: [west, north], ends_on: west },
        Tie { name: "east before south", goal: (r + 1, c + 1), open: [east, south], ends_on: east },
        Tie { name: "west before south", goal: (r + 1, c - 1), open: [west, south], ends_on: west },
    ];
    for row in rows {
        let mut g = grid_of(STEP_SIDE, STEP_SIDE, vec![WALL; (STEP_SIDE * STEP_SIDE) as usize]);
        for cell in [FROM_CELL, row.open[0], row.open[1]] {
            g.set_kind(cell.0, cell.1, 0);
        }
        let found = g.fine_search(FROM_CELL, row.goal, Mover::default(), true);
        assert_eq!(found, Some((vec![FROM_CELL, row.ends_on], false)), "{}", row.name);
    }
}

/// When a leg's cells are searched on open ground, the pathfinder shall immediately answer a least-cost path in which
/// each change of direction costs 1 more, so a path of equal steps turns once. [PushOpenNode 0x00A552E0: 0x00A5534D]
#[test]
fn a_change_of_direction_costs_a_step_so_the_path_turns_once() {
    // From (0, 0) to (6, 12) every mix of six diagonal steps and six straight ones costs 15; a zigzag turns eleven
    // times.
    let g = open_of(20);
    let path = g.search((0, 0), (6, 12), Mover::default()).expect("a path");
    assert_eq!(path.len(), 13);
    let steps: Vec<(i32, i32)> = path.windows(2).map(|w| (w[1].0 - w[0].0, w[1].1 - w[0].1)).collect();
    assert_eq!(steps.windows(2).filter(|w| w[0] != w[1]).count(), 1, "{path:?}");
}

/// When a cell is asked whether it is a door's, the search environment shall immediately answer yes for kind 7 alone,
/// the kind's four bits alone deciding, and no off the grid. [internal; IsDoorCell 0x00A45570: 0x00A45579, 0x00A4557D,
/// 0x00A4558A]
#[test]
fn a_door_cell_is_kind_7_alone() {
    for kind in 0..16u8 {
        let mut g = open_of(2);
        g.set_kind(1, 1, kind);
        assert_eq!(g.is_door_cell(1, 1), kind == DOOR, "kind {kind}");
    }
    let g = make(vec![0xF0 | DOOR, 0xF0, 0, 0], 2);
    assert!(g.is_door_cell(0, 0), "a door with both counters full");
    assert!(!g.is_door_cell(0, 1), "counters alone over kind 0");
    let g = make(vec![DOOR; 4], 2);
    for (r, c) in [(-1, 0), (0, -1), (2, 0), (0, 2)] {
        assert!(!g.is_door_cell(r, c), "off the grid at ({r}, {c})");
    }
    let mut g = grid_of(2, 3, vec![0u8; 6]);
    g.set_kind(0, 2, DOOR);
    assert!(g.is_door_cell(0, 2), "row 0, column 2");
    assert!(!g.is_door_cell(2, 0), "not row 2, column 0");
}

/// The first-level planner follows the entrance edges in their
/// stored order. A mask on two levels admits only edges with the parent bit set. [GetSuccessors 0x00A45F20:
/// 0x00A45FD7, 0x00A4606E, 0x00A46070; Neighbours 0x00A4AB80: 0x00A4AB9A, 0x00A4ABA9, 0x00A4ABD6, 0x00A4AC54,
/// 0x00A4AC6F]
#[test]
fn first_level_routes_follow_edge_order_and_the_parent_mask() {
    struct Successors {
        name: &'static str,
        edges: Vec<(u32, u8)>,
        parents: [&'static [i32]; 8],
        node: (u32, u8),
        mask: Option<Vec<(u32, u32)>>,
        listed: Vec<(u32, u8)>,
    }
    #[rustfmt::skip]
    let rows = [
        Successors { name: "no mask: every edge in order", edges: vec![(5, 1), (1, 0), (2, 0), (4, 0)], parents: [&[], &[3], &[7], &[], &[9], &[0, 4], &[], &[]], node: (0, 0), mask: None, listed: vec![(5, 1), (1, 0), (2, 0), (4, 0)] },
        Successors { name: "one edge a neighbour, a block twice", edges: vec![(5, 0), (1, 1), (4, 0), (1, 0)], parents: [&[], &[0, 0], &[], &[], &[0], &[0], &[], &[]], node: (0, 0), mask: None, listed: vec![(5, 0), (1, 1), (4, 0), (1, 0)] },
        Successors { name: "the direction names the block: right, down, down-right", edges: vec![(1, 0), (4, 0), (5, 0)], parents: [&[], &[0], &[], &[], &[0], &[0], &[], &[]], node: (0, 0), mask: None, listed: vec![(1, 0), (4, 0), (5, 0)] },
        Successors { name: "the entrance is five bits, up to 31", edges: vec![(1, 31), (1, 0)], parents: [&[], &[0; 32], &[], &[], &[], &[], &[], &[]], node: (0, 0), mask: None, listed: vec![(1, 31), (1, 0)] },
        Successors { name: "the parent bit kept, the other dropped, no word none", edges: vec![(1, 0), (1, 1), (2, 0)], parents: [&[], &[0, 1], &[1], &[], &[], &[], &[], &[]], node: (0, 0), mask: Some(vec![(0, 1 << 1)]), listed: vec![(1, 1)] },
        Successors { name: "both super blocks' words", edges: vec![(1, 0), (1, 1), (2, 0)], parents: [&[], &[0, 1], &[1], &[], &[], &[], &[], &[]], node: (0, 0), mask: Some(vec![(0, 1 << 1), (1, 1 << 1)]), listed: vec![(1, 1), (2, 0)] },
        Successors { name: "an empty mask on two levels keeps none", edges: vec![(1, 0), (1, 1), (2, 0)], parents: [&[], &[0, 1], &[1], &[], &[], &[], &[], &[]], node: (0, 0), mask: Some(vec![]), listed: vec![] },
        Successors { name: "the parent mod 32: 33 is bit 1, 0xFF bit 31", edges: vec![(1, 0), (1, 1), (1, 2)], parents: [&[], &[33, -1, 2], &[], &[], &[], &[], &[], &[]], node: (0, 0), mask: Some(vec![(0, (1 << 1) | (1 << 31))]), listed: vec![(1, 0), (1, 1)] },
        Successors { name: "blocks 0, 1, 4, 5 share super block 0's word", edges: vec![(1, 0), (4, 0), (5, 0), (2, 0), (3, 0), (6, 0)], parents: [&[], &[0], &[0], &[0], &[0], &[0], &[0], &[]], node: (0, 0), mask: Some(vec![(0, 1)]), listed: vec![(1, 0), (4, 0), (5, 0)] },
        Successors { name: "blocks 2, 3, 6 are super block 1's", edges: vec![(1, 0), (4, 0), (5, 0), (2, 0), (3, 0), (6, 0)], parents: [&[], &[0], &[0], &[0], &[0], &[0], &[0], &[]], node: (0, 0), mask: Some(vec![(1, 1)]), listed: vec![(2, 0), (3, 0), (6, 0)] },
        Successors { name: "the kept in the edges' order, no gaps", edges: vec![(5, 0), (2, 0), (1, 0), (3, 0), (4, 0)], parents: [&[], &[0], &[0], &[0], &[0], &[0], &[], &[]], node: (0, 0), mask: Some(vec![(0, 1)]), listed: vec![(5, 0), (1, 0), (4, 0)] },
        Successors { name: "a block at the level's count", edges: vec![(1, 0)], parents: [&[], &[0], &[], &[], &[], &[], &[], &[]], node: (8, 0), mask: None, listed: vec![] },
        Successors { name: "a block past it", edges: vec![(1, 0)], parents: [&[], &[0], &[], &[], &[], &[], &[], &[]], node: (9, 0), mask: None, listed: vec![] },
        Successors { name: "a block below 0", edges: vec![(1, 0)], parents: [&[], &[0], &[], &[], &[], &[], &[], &[]], node: (u32::MAX, 0), mask: None, listed: vec![] },
        Successors { name: "an entrance past its block's count", edges: vec![(1, 0)], parents: [&[], &[0], &[], &[], &[], &[], &[], &[]], node: (0, 1), mask: None, listed: vec![] },
        Successors { name: "a block with no entrances", edges: vec![(1, 0)], parents: [&[], &[0], &[], &[], &[], &[], &[], &[]], node: (2, 0), mask: None, listed: vec![] },
        Successors { name: "off the level with a mask", edges: vec![(1, 0)], parents: [&[], &[0], &[], &[], &[], &[], &[], &[]], node: (8, 0), mask: Some(vec![(0, 1)]), listed: vec![] },
        Successors { name: "a node with no edges", edges: vec![(1, 0), (4, 0)], parents: [&[], &[0], &[], &[], &[0], &[], &[], &[]], node: (1, 0), mask: None, listed: vec![] },
    ];
    for row in rows {
        let g = successors_grid(row.edges.clone(), row.parents);
        let mask = row.mask.map(|m| m.into_iter().collect::<HashMap<u32, u32>>());
        // A route to the start succeeds without following an edge.
        for to in row.edges.into_iter().filter(|&to| to != row.node) {
            assert_eq!(
                direct_route(&g, row.node, to, mask.as_ref()),
                row.listed.contains(&to),
                "{} to {to:?}",
                row.name
            );
        }
    }

    // Two equal-cost branches into a common goal. The first retained edge
    // wins even when an earlier, equally cheap one is masked out (0x00A53200).
    for (first, second) in [((1, 0), (4, 0)), ((4, 0), (1, 0))] {
        let mut g = successors_grid(
            vec![(2, 0), first, second],
            [&[], &[0], &[0], &[], &[0], &[0], &[], &[]],
        );
        let level = &mut Arc::make_mut(&mut g.levels)[0];
        for block in [1, 2, 4] {
            level.blocks[block][0].edges.push((5, 0));
        }
        let mask = HashMap::from([(0, 1)]);
        for (filter, via) in [(None, (2, 0)), (Some(&mask), first)] {
            let route = g.first_level_route((0, 0), (5, 0), (1, 0), (1, 2), filter, Mover::default(), true);
            assert_eq!(route, Some(vec![(0, 0), via, (5, 0)]));
        }
    }

    let mut g = successors_grid(vec![(1, 0)], [&[0], &[0], &[], &[], &[0], &[], &[], &[]]);
    Arc::make_mut(&mut g.levels)[0].blocks[0][1].edges = vec![(4, 0)];
    for (entrance, right, down) in [
        (0, true, false),
        (1, false, true),
        (2, false, false),
        (255, false, false),
    ] {
        assert_eq!(direct_route(&g, (0, entrance), (1, 0), None), right);
        assert_eq!(direct_route(&g, (0, entrance), (4, 0), None), down);
    }
    assert!(!direct_route(&g, (1, 0), (4, 0), None));

    // A single level has no parent entrances to filter.
    let mut g = successors_grid(vec![(1, 0), (2, 0)], [&[], &[0], &[0], &[], &[], &[], &[], &[]]);
    g.levels = Arc::new(vec![g.levels[0].clone()]);
    for block in [1, 2] {
        assert!(direct_route(&g, (0, 0), (block, 0), Some(&HashMap::new())));
    }
}

/// When a second-level route's mask is made, the search environment shall immediately answer for each block on the
/// route the OR of bit (entrance mod 32) of its route nodes, and 0 for any other. [internal; SetRouteMask 0x00A464D0:
/// 0x00A464DE, 0x00A464F0, 0x00A46504, 0x00A46560-0x00A4656F]
#[test]
fn a_route_mask_sets_each_route_entrances_bit_mod_32_in_its_blocks_word() {
    struct Mask {
        name: &'static str,
        route: &'static [(u32, u8)],
        words: &'static [(u32, u32)],
    }
    #[rustfmt::skip]
    let rows = [
        Mask { name: "entrance 0", route: &[(3, 0)], words: &[(3, 1)] },
        Mask { name: "entrance 5", route: &[(1, 5)], words: &[(1, 1 << 5)] },
        Mask { name: "entrance 31", route: &[(0, 31)], words: &[(0, 1 << 31)] },
        Mask { name: "entrance 32 is bit 0", route: &[(0, 32)], words: &[(0, 1)] },
        Mask { name: "entrance 33 is bit 1", route: &[(0, 33)], words: &[(0, 1 << 1)] },
        Mask { name: "entrance 255 is bit 31", route: &[(0, 255)], words: &[(0, 1 << 31)] },
        Mask { name: "a block's nodes gather, repeats one bit", route: &[(0, 0), (2, 3), (0, 4), (0, 4), (2, 1)], words: &[(0, 0b1_0001), (2, 0b1010)] },
        Mask { name: "33 and 2 in one word", route: &[(0, 33), (0, 2), (1, 0)], words: &[(0, 0b110), (1, 1)] },
        Mask { name: "an empty route: no bits", route: &[], words: &[] },
    ];
    for row in rows {
        let mask = WalkGrid::set_route_mask(row.route);
        let set: HashMap<u32, u32> = mask.into_iter().filter(|&(_, w)| w != 0).collect();
        assert_eq!(
            set,
            row.words.iter().copied().collect::<HashMap<u32, u32>>(),
            "{}",
            row.name
        );
    }
    // Successive plans must use only the current corridor.
    let g = successors_grid(vec![(1, 0), (2, 0)], [&[], &[0], &[0], &[], &[], &[], &[], &[]]);
    for (route, a, b) in [
        (&[(0, 0), (1, 0)][..], true, true),
        (&[(1, 0)], false, true),
        (&[(0, 0)], true, false),
        (&[], false, false),
    ] {
        let mask = WalkGrid::set_route_mask(route);
        assert_eq!(direct_route(&g, (0, 0), (1, 0), Some(&mask)), a);
        assert_eq!(direct_route(&g, (0, 0), (2, 0), Some(&mask)), b);
    }
    let g = successors_grid(vec![(1, 0), (1, 1)], [&[], &[1, 3], &[], &[], &[], &[], &[], &[]]);
    let mask = WalkGrid::set_route_mask(&[(0, 33)]);
    assert!(direct_route(&g, (0, 0), (1, 0), Some(&mask)));
    assert!(!direct_route(&g, (0, 0), (1, 1), Some(&mask)));
}

/// When a second-level step's cost is asked, the search environment shall immediately answer the octile distance plus
/// the cell's charges of 2 × SuperBlockCells each, and nothing more onto the goal.
/// [MapSuperAbstractionSearchEnvironment::Cost 0x00A45670: 0x00A4571F, 0x00A4572B, 0x00A45739, 0x00A4574F, 0x00A4576E,
/// 0x00A45783-0x00A457CE]
#[test]
fn a_second_level_step_costs_its_octile_distance_and_its_cells_charges() {
    struct Super {
        name: &'static str,
        cells: &'static [((i32, i32), u8)],
        from: (i32, i32),
        to: (i32, i32),
        onto_goal: bool,
        cost: f32,
    }
    #[rustfmt::skip]
    let rows = [
        Super { name: "3 diagonals and 2 straight", cells: &[], from: (1, 1), to: (4, 6), onto_goal: false, cost: OCTILE_3_2 },
        Super { name: "either way round", cells: &[], from: (4, 6), to: (1, 1), onto_goal: false, cost: OCTILE_3_2 },
        Super { name: "straight", cells: &[], from: (1, 1), to: (1, 6), onto_goal: false, cost: 5.0 },
        Super { name: "onto the goal: the bare distance", cells: &[((5, 5), WALL | COUNTER_ONE)], from: (5, 1), to: (5, 5), onto_goal: true, cost: 4.0 },
        Super { name: "no distance: nothing", cells: &[((5, 5), WALL | COUNTER_ONE)], from: (5, 5), to: (5, 5), onto_goal: false, cost: 0.0 },
        Super { name: "a placeable counter", cells: &[((5, 5), COUNTER_ONE)], from: (5, 1), to: (5, 5), onto_goal: false, cost: 4.0 + SUPER_SIDE },
        Super { name: "kind 5: nothing", cells: &[((5, 5), GHOST)], from: (5, 1), to: (5, 5), onto_goal: false, cost: 4.0 },
        Super { name: "kind 6", cells: &[((5, 5), STANDING)], from: (5, 1), to: (5, 5), onto_goal: false, cost: 4.0 + SUPER_SIDE },
        Super { name: "kind 7: nothing", cells: &[((5, 5), DOOR)], from: (5, 1), to: (5, 5), onto_goal: false, cost: 4.0 },
        Super { name: "kind 8", cells: &[((5, 5), WALL)], from: (5, 1), to: (5, 5), onto_goal: false, cost: 4.0 + SUPER_SIDE },
        Super { name: "kind 15", cells: &[((5, 5), 15)], from: (5, 1), to: (5, 5), onto_goal: false, cost: 4.0 + SUPER_SIDE },
        Super { name: "a ring", cells: &[((5, 5), 0x40)], from: (5, 1), to: (5, 5), onto_goal: false, cost: 4.0 + SUPER_SIDE },
        Super { name: "a ring on a stamp: once", cells: &[((5, 5), 0x46)], from: (5, 1), to: (5, 5), onto_goal: false, cost: 4.0 + SUPER_SIDE },
        Super { name: "a ring on a wall: once", cells: &[((5, 5), 0x48)], from: (5, 1), to: (5, 5), onto_goal: false, cost: 4.0 + SUPER_SIDE },
        Super { name: "both charges, added in turn", cells: &[((4, 6), WALL | COUNTER_ONE)], from: (1, 1), to: (4, 6), onto_goal: false, cost: OCTILE_3_2 + SUPER_SIDE + SUPER_SIDE },
        Super { name: "walls all round: no neighbour scan", cells: &[((4, 4), WALL), ((4, 5), WALL), ((4, 6), WALL), ((5, 4), WALL), ((5, 6), WALL), ((6, 4), WALL), ((6, 5), WALL), ((6, 6), WALL)], from: (5, 1), to: (5, 5), onto_goal: false, cost: 4.0 },
        Super { name: "leaving a charged cell", cells: &[((2, 7), WALL)], from: (2, 7), to: (2, 3), onto_goal: false, cost: 4.0 },
        Super { name: "onto it", cells: &[((2, 7), WALL)], from: (2, 3), to: (2, 7), onto_goal: false, cost: 4.0 + SUPER_SIDE },
        Super { name: "the transposed cell is not it", cells: &[((2, 7), WALL)], from: (7, 6), to: (7, 2), onto_goal: false, cost: 4.0 },
    ];
    for row in rows {
        let mut g = super_cost_grid();
        for &((r, c), byte) in row.cells {
            g.bytes[(r * g.columns + c) as usize] = byte;
        }
        assert_eq!(
            g.map_super_abstraction_cost(row.from, row.to, row.onto_goal),
            row.cost,
            "{}",
            row.name
        );
    }
    // A detour under twice SuperBlockCells longer is cheaper than a stamped node.
    let mut g = super_cost_grid();
    g.set_kind(5, 4, STANDING);
    let detour = g.map_super_abstraction_cost((5, 1), (8, 4), false);
    assert!(
        detour > g.map_super_abstraction_cost((5, 1), (5, 4), true),
        "the detour is longer"
    );
    assert!(
        detour < g.map_super_abstraction_cost((5, 1), (5, 4), false),
        "and cheaper"
    );
}

/// When a first-level step's cost is asked, the search environment shall immediately answer the octile distance plus
/// the block's and the cell's charges, and nothing more onto the goal. [MapAbstractionSearchEnvironment::Cost
/// 0x00A457E0: 0x00A45896, 0x00A458AA, 0x00A458D0, 0x00A458F0-0x00A4590C, 0x00A4592A-0x00A45A51]
#[test]
fn a_first_level_step_costs_its_octile_distance_its_blocks_and_its_cells_charges() {
    struct First {
        name: &'static str,
        cells: &'static [((i32, i32), u8)],
        from: (i32, i32),
        to: (i32, i32),
        block: u32,
        onto_goal: bool,
        wide: bool,
        cost: f32,
    }
    #[rustfmt::skip]
    let rows = [
        First { name: "the octile distance", cells: &[], from: (1, 1), to: (4, 6), block: ONE_ENTRANCE, onto_goal: false, wide: false, cost: OCTILE_3_2 },
        First { name: "either way round", cells: &[], from: (4, 6), to: (1, 1), block: ONE_ENTRANCE, onto_goal: false, wide: false, cost: OCTILE_3_2 },
        First { name: "straight", cells: &[], from: (2, 0), to: (2, 4), block: ONE_ENTRANCE, onto_goal: false, wide: false, cost: 4.0 },
        First { name: "onto the goal: the bare distance", cells: &[((2, 4), WALL | COUNTER_ONE)], from: (2, 0), to: (2, 4), block: TWO_ENTRANCES, onto_goal: true, wide: true, cost: 4.0 },
        First { name: "no distance: nothing", cells: &[((2, 4), WALL | COUNTER_ONE)], from: (2, 4), to: (2, 4), block: TWO_ENTRANCES, onto_goal: false, wide: true, cost: 0.0 },
        First { name: "a block of two entrances: + 1", cells: &[], from: (2, 0), to: (2, 4), block: TWO_ENTRANCES, onto_goal: false, wide: false, cost: 5.0 },
        First { name: "a block off the level: + 1", cells: &[], from: (2, 0), to: (2, 4), block: OFF_LEVEL, onto_goal: false, wide: false, cost: 5.0 },
        First { name: "a placeable counter", cells: &[((2, 4), COUNTER_ONE)], from: (2, 0), to: (2, 4), block: ONE_ENTRANCE, onto_goal: false, wide: false, cost: 4.0 + FIRST_SIDE },
        First { name: "kind 5: nothing", cells: &[((2, 4), GHOST)], from: (2, 0), to: (2, 4), block: ONE_ENTRANCE, onto_goal: false, wide: false, cost: 4.0 },
        First { name: "kind 6", cells: &[((2, 4), STANDING)], from: (2, 0), to: (2, 4), block: ONE_ENTRANCE, onto_goal: false, wide: false, cost: 4.0 + FIRST_SIDE },
        First { name: "kind 7: nothing", cells: &[((2, 4), DOOR)], from: (2, 0), to: (2, 4), block: ONE_ENTRANCE, onto_goal: false, wide: false, cost: 4.0 },
        First { name: "kind 8", cells: &[((2, 4), WALL)], from: (2, 0), to: (2, 4), block: ONE_ENTRANCE, onto_goal: false, wide: false, cost: 4.0 + FIRST_SIDE },
        First { name: "kind 15", cells: &[((2, 4), 15)], from: (2, 0), to: (2, 4), block: ONE_ENTRANCE, onto_goal: false, wide: false, cost: 4.0 + FIRST_SIDE },
        First { name: "a ring", cells: &[((2, 4), 0x40)], from: (2, 0), to: (2, 4), block: ONE_ENTRANCE, onto_goal: false, wide: false, cost: 4.0 + FIRST_SIDE },
        First { name: "a ring on a stamp: once", cells: &[((2, 4), 0x46)], from: (2, 0), to: (2, 4), block: ONE_ENTRANCE, onto_goal: false, wide: false, cost: 4.0 + FIRST_SIDE },
        First { name: "a ring on a wall: once", cells: &[((2, 4), 0x48)], from: (2, 0), to: (2, 4), block: ONE_ENTRANCE, onto_goal: false, wide: false, cost: 4.0 + FIRST_SIDE },
        First { name: "a wide mover's wall beside", cells: &[((5, 6), WALL)], from: (5, 1), to: (5, 5), block: ONE_ENTRANCE, onto_goal: false, wide: true, cost: 4.0 + FIRST_SIDE },
        First { name: "a wide mover's diagonal wall", cells: &[((4, 4), WALL)], from: (5, 1), to: (5, 5), block: ONE_ENTRANCE, onto_goal: false, wide: true, cost: 4.0 + FIRST_SIDE },
        First { name: "a wide mover's door beside: no charge", cells: &[((6, 5), DOOR)], from: (5, 1), to: (5, 5), block: ONE_ENTRANCE, onto_goal: false, wide: true, cost: 4.0 },
        First { name: "a narrow mover minds no neighbour", cells: &[((5, 6), WALL)], from: (5, 1), to: (5, 5), block: ONE_ENTRANCE, onto_goal: false, wide: false, cost: 4.0 },
        First { name: "a wide mover at the grid's edge: off the grid is a wall", cells: &[], from: (0, 1), to: (0, 5), block: ONE_ENTRANCE, onto_goal: false, wide: true, cost: 4.0 + FIRST_SIDE },
        First { name: "a narrow mover at the grid's edge", cells: &[], from: (0, 1), to: (0, 5), block: ONE_ENTRANCE, onto_goal: false, wide: false, cost: 4.0 },
        First { name: "the neighbour and the cell are one charge", cells: &[((5, 5), 0x48), ((5, 6), WALL)], from: (5, 1), to: (5, 5), block: ONE_ENTRANCE, onto_goal: false, wide: true, cost: 4.0 + FIRST_SIDE },
        First { name: "the charges added in turn", cells: &[((4, 6), WALL | COUNTER_ONE)], from: (1, 1), to: (4, 6), block: TWO_ENTRANCES, onto_goal: false, wide: false, cost: OCTILE_3_2 + 1.0 + FIRST_SIDE + FIRST_SIDE },
        First { name: "leaving a charged cell", cells: &[((2, 7), WALL)], from: (2, 7), to: (2, 3), block: ONE_ENTRANCE, onto_goal: false, wide: false, cost: 4.0 },
        First { name: "onto it", cells: &[((2, 7), WALL)], from: (2, 3), to: (2, 7), block: ONE_ENTRANCE, onto_goal: false, wide: false, cost: 4.0 + FIRST_SIDE },
        First { name: "the transposed cell is not it", cells: &[((2, 7), WALL)], from: (7, 6), to: (7, 2), block: ONE_ENTRANCE, onto_goal: false, wide: false, cost: 4.0 },
    ];
    for row in rows {
        let mut g = first_cost_grid();
        for &((r, c), byte) in row.cells {
            g.bytes[(r * g.columns + c) as usize] = byte;
        }
        let m = if row.wide { wide_mover(&g) } else { narrow_mover(&g) };
        assert_eq!(
            g.map_abstraction_cost(row.from, row.to, row.block, row.onto_goal, m),
            row.cost,
            "{}",
            row.name
        );
    }
    // Every one of the eight neighbours counts for a wide mover.
    for (dr, dc) in [(-1, -1), (-1, 0), (-1, 1), (0, -1), (0, 1), (1, -1), (1, 0), (1, 1)] {
        let mut g = first_cost_grid();
        g.set_kind(5 + dr, 5 + dc, WALL);
        let wide = wide_mover(&g);
        assert_eq!(
            g.map_abstraction_cost((5, 1), (5, 5), ONE_ENTRANCE, false, wide),
            4.0 + FIRST_SIDE,
            "({dr}, {dc})"
        );
    }
}
