//! The map abstraction: the baked coarse levels read as the searches read them. A cell's block and region
//! (`BlockOfCell` 0x00A49C70, `RegionOfCell` 0x00A4BA20, `FloodFindRegion` 0x00A4B190), an entrance's count, cell, parent
//! and children (`EntranceCount` 0x00A49CC0, `EntranceCell` 0x00A49E30, `ParentEntrance` 0x00A49F00, `ParentBlock`
//! 0x00A49D10, `FindChildEntrance` 0x00A4A080), a super entrance's place (`SuperEntranceCell` 0x00A49F70), and the ends'
//! places a search overwrites and puts back (`OverrideEntrancePlace` 0x00A4A840, `OverrideSuperEntrancePlace`
//! 0x00A4A8E0, `RestoreEntrancePlaces` 0x00A4A260, `RestoreSuperEntrancePlaces` 0x00A4A3B0).

use super::*;
use crate::ai::pathfinding::pathfinder::Coarse;

/// An entrance with no parent: the byte 0xFF (DAOLib's -1), read unsigned (0x00A49F54).
const NO_PARENT: u8 = 0xFF;

/// The cells of a coarse route, or `None` for no route.
fn route_cells(g: &WalkGrid, start: (i32, i32), goal: (i32, i32)) -> Option<Vec<(i32, i32)>> {
    match g.coarse_route(start, goal) {
        Coarse::Route(cells) => Some(cells),
        _ => None,
    }
}

/// When a coarse route is planned, the map abstraction shall stand each node between the ends at its entrance's own
/// cell, the row from block / columns and the column from block % columns. [EntranceCell 0x00A49E30: 0x00A49E85,
/// 0x00A49E9F-0x00A49ED4]
#[test]
fn a_coarse_routes_nodes_stand_at_their_entrances_cells() {
    struct Through {
        name: &'static str,
        middle: &'static [(i32, i32)],
        through: u8,
        cells: Vec<(i32, i32)>,
    }
    #[rustfmt::skip]
    let rows = [
        Through { name: "block 1's one entrance at (3, 6)", middle: &[(3, 6)], through: 0, cells: vec![(2, 1), (3, 6), (2, 13)] },
        Through { name: "through entrance 1 of two: its cell", middle: &[(1, 5), (3, 8)], through: 1, cells: vec![(2, 1), (3, 8), (2, 13)] },
        Through { name: "through entrance 0 of two", middle: &[(1, 5), (3, 8)], through: 0, cells: vec![(2, 1), (1, 5), (2, 13)] },
    ];
    for row in rows {
        assert_eq!(
            route_cells(&three_blocks(row.middle, row.through), (2, 1), (2, 13)),
            Some(row.cells),
            "{}",
            row.name
        );
    }
}

/// When a cell is made an entrance's place, the map abstraction shall answer (row mod side, column mod side) on the
/// entrance's block's corner, its row × side + column stored in a byte. [OverrideEntrancePlace 0x00A4A840: 0x00A4A8A6-0x00A4A8C6]
#[test]
fn an_entrances_place_is_the_cells_remainders_in_its_block_in_a_byte() {
    struct Place {
        name: &'static str,
        block: u32,
        cell: (i32, i32),
        place: (i32, i32),
    }
    #[rustfmt::skip]
    let rows = [
        Place { name: "block 0, its first cell", block: 0, cell: (0, 0), place: (0, 0) },
        Place { name: "block 1, a cell in it", block: 1, cell: (3, 7), place: (3, 7) },
        Place { name: "block 4, a cell in it", block: 4, cell: (7, 8), place: (7, 8) },
        Place { name: "block 8, its last cell", block: 8, cell: (14, 14), place: (14, 14) },
        Place { name: "a cell off block 1 lands in it", block: 1, cell: (12, 2), place: (2, 7) },
        Place { name: "a cell off block 4", block: 4, cell: (1, 1), place: (6, 6) },
        Place { name: "a cell off block 0", block: 0, cell: (9, 13), place: (4, 3) },
    ];
    let g = three_blocks(&[(3, 6)], 0);
    for row in rows {
        assert_eq!(
            g.override_entrance_place(row.block, row.cell),
            Some(row.place),
            "{}",
            row.name
        );
    }
    // A block of 20 cells a side: (15, 3) is 303, the byte 47, read back as (2, 7); (12, 15) is 255, kept.
    let mut wide = make(vec![0u8; 400], 20);
    wide.levels = Arc::new(vec![GridLevel {
        block_cells: 20,
        columns: 1,
        rows: 1,
        blocks: vec![Vec::new()],
    }]);
    assert_eq!(
        wide.override_entrance_place(0, (15, 3)),
        Some((2, 7)),
        "the place is a byte"
    );
    assert_eq!(wide.override_entrance_place(0, (12, 15)), Some((12, 15)));
}

/// When the first level is planned, the map abstraction shall put the ends' entrances at the ends' own cells for that
/// search alone, the nodes between at their own places. [Setup 0x00A4D8E0; OverrideEntrancePlace 0x00A4A840:
/// 0x00A4A85D-0x00A4A867, 0x00A4A8CC; RestoreEntrancePlaces 0x00A4A260: 0x00A4DCD7]
#[test]
fn the_first_level_is_planned_from_the_ends_own_cells_for_its_search_alone() {
    struct Ends {
        name: &'static str,
        lower: (i32, i32),
        start: (i32, i32),
        goal: (i32, i32),
        middle: (i32, i32),
    }
    // Block 1's two entrances, upper (0, 5) and the lower given, each joined to both ends' blocks.
    #[rustfmt::skip]
    let rows = [
        Ends { name: "a start near the upper way", lower: (4, 5), start: (0, 1), goal: (2, 13), middle: (0, 5) },
        Ends { name: "a start near the lower way", lower: (4, 5), start: (4, 1), goal: (2, 13), middle: (4, 5) },
        Ends { name: "a goal near the upper way", lower: (4, 5), start: (2, 1), goal: (0, 13), middle: (0, 5) },
        Ends { name: "a goal near the lower way", lower: (4, 5), start: (2, 1), goal: (4, 13), middle: (4, 5) },
        Ends { name: "the nodes between at their own cells", lower: (4, 5), start: (1, 1), goal: (2, 13), middle: (0, 5) },
        Ends { name: "the lower way moved onto the line", lower: (2, 5), start: (1, 1), goal: (2, 13), middle: (2, 5) },
    ];
    for row in rows {
        let cells = route_cells(&two_ways((0, 5), row.lower), row.start, row.goal).expect("a route");
        assert_eq!(cells[1], row.middle, "{}", row.name);
    }
    let g = two_ways((0, 5), (4, 5));
    let before = format!("{:?}", g.levels);
    let first = route_cells(&g, (0, 1), (2, 13));
    assert_eq!(
        format!("{:?}", g.levels),
        before,
        "the places are back after the search"
    );
    assert_eq!(g.override_entrance_place(0, (0, 1)), Some((0, 1)));
    assert_eq!(
        route_cells(&g, (4, 1), (2, 13)).expect("a route")[1],
        (4, 5),
        "not held to the first search's cells"
    );
    assert_eq!(route_cells(&g, (0, 1), (2, 13)), first, "the same route again");
}

/// After a search, the map abstraction shall hold every entrance's and super entrance's place, edges and parent as
/// before it, so a later search answers as on a grid no search has run on. [RestoreEntrancePlaces 0x00A4A260:
/// 0x00A4A2B2, 0x00A4A339-0x00A4A399; RestoreSuperEntrancePlaces 0x00A4A3B0: 0x00A4A402, 0x00A4A489-0x00A4A4E9]
#[test]
fn after_a_search_the_levels_are_as_they_were() {
    struct Then {
        name: &'static str,
        first: ((i32, i32), (i32, i32)),
        later: ((i32, i32), (i32, i32)),
    }
    #[rustfmt::skip]
    let rows = [
        Then { name: "the first level's places", first: ((1, 1), (1, 61)), later: ((2, 6), (2, 40)) },
        Then { name: "overwritten twice, then another", first: ((1, 1), (1, 61)), later: ((1, 2), (2, 30)) },
        Then { name: "the super places", first: ((1, 3), (1, 59)), later: ((2, 10), (2, 50)) },
        Then { name: "moved twice, then another", first: ((1, 3), (1, 59)), later: ((1, 60), (1, 2)) },
    ];
    for row in rows {
        let (g, fresh) = (strip(8), strip(8));
        let (levels, supers) = (format!("{:?}", g.levels), super_places(&g));
        let first = route_points(&g, row.first.0, row.first.1);
        assert!(first.is_some(), "{}", row.name);
        assert_eq!(
            route_points(&g, row.first.0, row.first.1),
            first,
            "{}: the same search again",
            row.name
        );
        assert_eq!(
            route_points(&g, row.later.0, row.later.1),
            route_points(&fresh, row.later.0, row.later.1),
            "{}",
            row.name
        );
        assert_eq!(
            (format!("{:?}", g.levels), super_places(&g)),
            (levels, supers),
            "{}: as they were",
            row.name
        );
    }
    let g = strip(8);
    let before = (format!("{:?}", g.levels), super_places(&g));
    assert!(route_points(&g, (1, 1), (2, 2)).is_some(), "both ends in one block");
    assert!(
        route_points(&g, (1, 1), (1, 6)).is_some(),
        "both ends under one super block"
    );
    route_points(&g, (5, 2), (1, 50));
    assert_eq!((format!("{:?}", g.levels), super_places(&g)), before);
    assert_eq!((g.parent_entrance(0, 0), g.parent_entrance(1, 0)), (Some(0), Some(0)));
    assert_eq!(
        (g.super_entrance_cell(0, 0), g.super_entrance_cell(1, 1)),
        ((1, 4), (5, 12))
    );
}

/// When a first-level block's parent is asked, the map abstraction shall answer column / 2 + ((columns + 1) / 2) ×
/// (row / 2), the first level's columns halved up, and none on a grid of one level. [ParentBlock 0x00A49D10:
/// 0x00A49D10-0x00A49D63; GetSuccessors 0x00A45F20]
#[test]
fn a_blocks_parent_is_its_two_by_two_square_on_the_first_levels_columns_halved_up() {
    struct Under {
        name: &'static str,
        columns: i32,
        rows: i32,
        second_columns: Option<i32>,
        parent: u32,
        children: Vec<u32>,
    }
    #[rustfmt::skip]
    let rows = [
        Under { name: "one level: no parent, every neighbour kept", columns: 4, rows: 2, second_columns: None, parent: 99, children: (0..8).collect() },
        Under { name: "two levels: a word for no block keeps none", columns: 4, rows: 2, second_columns: Some(2), parent: 99, children: vec![] },
        Under { name: "4 by 4: parent 0", columns: 4, rows: 4, second_columns: Some(2), parent: 0, children: vec![0, 1, 4, 5] },
        Under { name: "4 by 4: parent 1", columns: 4, rows: 4, second_columns: Some(2), parent: 1, children: vec![2, 3, 6, 7] },
        Under { name: "4 by 4: parent 2", columns: 4, rows: 4, second_columns: Some(2), parent: 2, children: vec![8, 9, 12, 13] },
        Under { name: "4 by 4: parent 3", columns: 4, rows: 4, second_columns: Some(2), parent: 3, children: vec![10, 11, 14, 15] },
        Under { name: "3 columns: 2 wide, not the second level's 1", columns: 3, rows: 4, second_columns: Some(1), parent: 0, children: vec![0, 1, 3, 4] },
        Under { name: "3 columns: the odd column alone", columns: 3, rows: 4, second_columns: Some(1), parent: 1, children: vec![2, 5] },
        Under { name: "3 columns: the next rows follow on", columns: 3, rows: 4, second_columns: Some(1), parent: 2, children: vec![6, 7, 9, 10] },
        Under { name: "3 columns: the next rows' odd column", columns: 3, rows: 4, second_columns: Some(1), parent: 3, children: vec![8, 11] },
    ];
    for row in rows {
        assert_eq!(
            blocks_under_parent(row.columns, row.rows, row.second_columns, row.parent),
            row.children,
            "{}",
            row.name
        );
    }
    let g = strip(4);
    assert_eq!(
        g.super_node((block_at(&g, 5, 0), 0)),
        Some((2, 0)),
        "an upper entrance's parent node"
    );
    assert_eq!(g.super_node((block_at(&g, 5, 1), 0)), Some((2, 1)), "a lower one's");
    assert_eq!(
        make(vec![0u8; 100], 10).super_node((0, 0)),
        None,
        "one level: no parent"
    );
}

/// When a super entrance's child is asked, the map abstraction shall answer the first entrance whose parent byte is it,
/// in this order: top left, bottom left, top right, bottom right, each from index 0. [FindChildEntrance 0x00A4A080:
/// 0x00A4A089-0x00A4A160]
#[test]
fn a_super_entrances_child_is_the_first_match_top_left_bottom_left_top_right_bottom_right() {
    struct Child {
        name: &'static str,
        level: (i32, i32, i32),
        parents: &'static [&'static [i32]],
        node: (u32, u8),
        goal_block: u32,
        child: Option<(u32, u8)>,
    }
    // (first columns, first rows, second columns).
    #[rustfmt::skip]
    let rows = [
        Child { name: "entrance 0: the bottom left's second", level: (4, 2, 2), parents: &[&[2], &[0, 1], &[], &[], &[3, 0, 0], &[1]], node: (0, 0), goal_block: 0, child: Some((4, 1)) },
        Child { name: "entrance 1: the top right's second", level: (4, 2, 2), parents: &[&[2], &[0, 1], &[], &[], &[3, 0, 0], &[1]], node: (0, 1), goal_block: 0, child: Some((1, 1)) },
        Child { name: "entrance 2: the top left first", level: (4, 2, 2), parents: &[&[2], &[0, 1], &[], &[], &[3, 0, 0], &[1]], node: (0, 2), goal_block: 0, child: Some((0, 0)) },
        Child { name: "entrance 3: the bottom left", level: (4, 2, 2), parents: &[&[2], &[0, 1], &[], &[], &[3, 0, 0], &[1]], node: (0, 3), goal_block: 0, child: Some((4, 0)) },
        Child { name: "entrance 4: none", level: (4, 2, 2), parents: &[&[2], &[0, 1], &[], &[], &[3, 0, 0], &[1]], node: (0, 4), goal_block: 0, child: None },
        Child { name: "a block's first matching entrance", level: (4, 2, 2), parents: &[&[5, 7, 6, 7, 7]], node: (0, 7), goal_block: 0, child: Some((0, 1)) },
        Child { name: "another's first", level: (4, 2, 2), parents: &[&[5, 7, 6, 7, 7]], node: (0, 6), goal_block: 0, child: Some((0, 2)) },
        Child { name: "no parent is super entrance 255's", level: (4, 2, 2), parents: &[&[-1, 0]], node: (0, NO_PARENT), goal_block: 0, child: Some((0, 0)) },
        Child { name: "parent 0", level: (4, 2, 2), parents: &[&[-1, 0]], node: (0, 0), goal_block: 0, child: Some((0, 1)) },
        Child { name: "other parents and a match under another super block", level: (4, 2, 2), parents: &[&[1], &[], &[0], &[], &[2, 3], &[]], node: (0, 0), goal_block: 0, child: None },
        Child { name: "super block 1's match", level: (4, 2, 2), parents: &[&[1], &[], &[0], &[], &[2, 3], &[]], node: (1, 0), goal_block: 0, child: Some((2, 0)) },
        Child { name: "children with no entrances", level: (4, 2, 2), parents: &[], node: (0, 0), goal_block: 0, child: None },
        Child { name: "3 columns: super block 2's children 6, 9, 7, 10", level: (3, 4, 1), parents: &[&[], &[], &[], &[], &[], &[], &[], &[], &[], &[0]], node: (2, 0), goal_block: 0, child: Some((9, 0)) },
        Child { name: "3 columns: super block 1 has none of it", level: (3, 4, 1), parents: &[&[], &[], &[], &[], &[], &[], &[], &[], &[], &[0]], node: (1, 0), goal_block: 0, child: None },
        Child { name: "raw indices: block 3 is the next row's first", level: (3, 2, 2), parents: &[&[], &[], &[], &[4]], node: (1, 4), goal_block: 0, child: Some((3, 0)) },
        Child { name: "one row: block 2", level: (3, 1, 2), parents: &[&[], &[], &[4]], node: (1, 4), goal_block: 0, child: Some((2, 0)) },
        Child { name: "one row: off the level has none", level: (3, 1, 2), parents: &[&[], &[], &[4]], node: (1, 0), goal_block: 0, child: None },
    ];
    for row in rows {
        let (columns, rows_, second) = row.level;
        let g = child_grid(columns, rows_, second, row.parents);
        assert_eq!(
            g.find_child_entrance(row.node, row.goal_block),
            row.child,
            "{}",
            row.name
        );
    }
    let mut one = child_grid(4, 2, 2, &[&[-1, 0]]);
    one.levels = Arc::new(vec![one.levels[0].clone()]);
    assert_eq!(
        one.find_child_entrance((0, 0), 0),
        None,
        "one level: no parent byte matches"
    );
}

/// If the first level's columns are odd and the goal's block is in the last column, then the map abstraction shall try
/// only the left two children of a super entrance. [FindChildEntrance 0x00A4A080: 0x00A4A0D6, 0x00A4A0E9]
#[test]
fn a_goal_in_the_last_odd_column_drops_the_right_children() {
    let mut g = make(vec![0u8; 100], 10);
    let entrance = |parent: u8| Entrance {
        column: 5,
        row: 1,
        edges: Vec::new(),
        parent,
    };
    let mut first: Vec<Vec<Entrance>> = vec![Vec::new(); 6];
    first[1] = vec![entrance(0)];
    g.levels = Arc::new(vec![
        GridLevel {
            block_cells: 4,
            columns: 3,
            rows: 2,
            blocks: first,
        },
        GridLevel {
            block_cells: 8,
            columns: 2,
            rows: 1,
            blocks: vec![vec![entrance(crate::ai::pathfinding::map_abstraction::NO_PARENT_ENTRANCE)]; 2],
        },
    ]);
    struct Goal {
        name: &'static str,
        node: (u32, u8),
        goal_block: u32,
        child: Option<(u32, u8)>,
    }
    #[rustfmt::skip]
    let rows = [
        Goal { name: "a goal off the last column: all four, block 1 found", node: (0, 0), goal_block: 0, child: Some((1, 0)) },
        Goal { name: "a goal in the last column: the left two alone", node: (0, 0), goal_block: 2, child: None },
        Goal { name: "the last column's other row", node: (0, 0), goal_block: 5, child: None },
        Goal { name: "the super node in the last column: 2, 5, 3, 6", node: (1, 0), goal_block: 0, child: None },
    ];
    for row in rows {
        assert_eq!(
            g.find_child_entrance(row.node, row.goal_block),
            row.child,
            "{}",
            row.name
        );
    }
}

/// When a cell is made a super entrance's place, the map abstraction shall store 16 × (cell − corner) / side truncated,
/// four bits each, column high, read back as corner + side × sixteenth / 16. [OverrideSuperEntrancePlace 0x00A4A8E0:
/// 0x00A4A940-0x00A4A9E3; SuperEntranceCell 0x00A49F70: 0x00A49FB1-0x00A4A079]
#[test]
fn a_super_place_is_kept_in_sixteenths_of_its_block() {
    struct Sixteenths {
        name: &'static str,
        level: (i32, i32, i32, i32),
        block: u32,
        cell: (i32, i32),
        place: (i32, i32),
    }
    // (first columns, first block cells, second columns, second cells); the side is twice the first's block cells.
    #[rustfmt::skip]
    let rows = [
        Sixteenths { name: "on a side of 8 a sixteenth is half a cell: kept", level: (4, 4, 2, 8), block: 3, cell: (13, 10), place: (13, 10) },
        Sixteenths { name: "and the other way round", level: (4, 4, 2, 8), block: 3, cell: (10, 13), place: (10, 13) },
        Sixteenths { name: "on 10: 3 in is 4, read back 2", level: (4, 5, 2, 10), block: 0, cell: (3, 3), place: (2, 2) },
        Sixteenths { name: "on 10: 9 in is 14, read back 8", level: (4, 5, 2, 10), block: 0, cell: (9, 9), place: (8, 8) },
        Sixteenths { name: "column high, row low, not transposed", level: (4, 5, 2, 10), block: 0, cell: (3, 9), place: (2, 8) },
        Sixteenths { name: "transposed in, transposed out", level: (4, 5, 2, 10), block: 0, cell: (9, 3), place: (8, 2) },
        Sixteenths { name: "truncated toward zero: -3.2 is -3, nibble 13", level: (4, 5, 2, 10), block: 1, cell: (3, 8), place: (2, 18) },
        Sixteenths { name: "the corner on the first level's columns halved up", level: (3, 4, 1, 8), block: 2, cell: (11, 3), place: (11, 3) },
        Sixteenths { name: "the side twice the first level's cells, not the second's", level: (4, 5, 2, 7), block: 1, cell: (3, 13), place: (2, 12) },
    ];
    for row in rows {
        let (columns, cells, second_columns, second_cells) = row.level;
        let g = super_grid(columns, cells, second_columns, second_cells, &[&[]]);
        assert_eq!(g.super_place(row.block, row.cell), row.place, "{}", row.name);
    }
    let g = strip(4);
    assert_eq!(g.super_place(1, (3, 12)), (3, 12), "inside its super block");
    assert_eq!(
        g.super_place(1, (3, 16)),
        (3, 8),
        "16 sixteenths in wraps to 0, its left edge"
    );
    assert_eq!(g.super_place(1, (3, 7)), (3, 15), "-2 & 0xF is 14");
    let bare = super_grid(4, 4, 2, 8, &[&[], &[]]);
    let g = super_grid(4, 4, 2, 8, &[&[(3, 4)], &[(11, 2), (13, 5)]]);
    assert_eq!(
        g.super_place(1, (6, 9)),
        bare.super_place(1, (6, 9)),
        "whatever the block's entrances"
    );
    assert_eq!(
        (
            g.super_entrance_cell(0, 0),
            g.super_entrance_cell(1, 0),
            g.super_entrance_cell(1, 1)
        ),
        ((4, 3), (2, 11), (5, 13))
    );
}

/// When a super entrance's cell is asked, the map abstraction shall answer its place as (row, column) on its super
/// block's corner, and (0, 0) for a block past the second level or on a grid of one level. [SuperEntranceCell 0x00A49F70:
/// 0x00A49F7A-0x00A49FAD, 0x00A49FEE-0x00A4A079; SuperBlockCells 0x00A49CB0]
#[test]
fn a_super_entrances_cell_is_its_place_on_its_blocks_corner() {
    let g = super_grid(4, 4, 2, 8, &[&[], &[(11, 2), (13, 5)]]);
    assert_eq!(
        (g.super_entrance_cell(1, 0), g.super_entrance_cell(1, 1)),
        ((2, 11), (5, 13)),
        "column first out, row second"
    );
    assert_eq!(g.super_block_corner(3), Some((8, 8, 8)), "block 3 of a 2-wide level");
    let g = super_grid(3, 4, 1, 8, &[&[]]);
    assert_eq!(
        (g.super_block_corner(1), g.super_block_corner(2)),
        (Some((0, 8, 8)), Some((8, 0, 8))),
        "2 wide for 3 columns"
    );
    let g = super_grid(4, 5, 2, 7, &[&[]]);
    assert_eq!(
        (g.super_block_cells(), g.super_block_corner(1)),
        (10, Some((0, 10, 10))),
        "the side twice 5, not 7"
    );
    let mut g = super_grid(4, 4, 2, 8, &[&[(3, 4)], &[(11, 2)]]);
    assert_eq!(
        (g.super_entrance_cell(0, 0), g.super_entrance_cell(2, 0)),
        ((4, 3), (0, 0)),
        "past the level: (0, 0)"
    );
    g.levels = Arc::new(vec![g.levels[0].clone()]);
    assert_eq!(g.super_entrance_cell(0, 0), (0, 0), "one level: (0, 0)");
    let mut g = super_grid(4, 4, 2, 8, &[&[], &[(11, 2)]]);
    g.bytes[2 * 32 + 11] = WALL;
    let side = (g.super_block_cells() * 2) as f32;
    assert_eq!(
        g.map_super_abstraction_cost((2, 3), g.super_entrance_cell(1, 0), false),
        8.0 + side,
        "the cost reads (2, 11)"
    );
    let mut g = super_cost_grid();
    let first = g.levels[0].clone();
    assert_eq!(g.super_block_cells(), 2 * SUPER_TEST_BLOCK_CELLS);
    g.levels = Arc::new(vec![
        first,
        GridLevel {
            block_cells: 5,
            columns: 2,
            rows: 2,
            blocks: Vec::new(),
        },
    ]);
    assert_eq!(
        g.super_block_cells(),
        2 * SUPER_TEST_BLOCK_CELLS,
        "the first level's alone"
    );
}

/// When an entrance's parent is asked, the map abstraction shall answer its own parent byte read unsigned, and none on
/// a grid of one level or for block -1. [ParentEntrance 0x00A49F00: 0x00A49F04-0x00A49F54; GetSuccessors 0x00A45F20:
/// 0x00A4606E]
#[test]
fn an_entrances_parent_is_its_own_byte_unsigned() {
    struct Parent {
        name: &'static str,
        parents: [&'static [i32]; 8],
        entrance: (u32, u8),
        parent: Option<u8>,
    }
    #[rustfmt::skip]
    let rows = [
        Parent { name: "block 0's", parents: [&[], &[3], &[7], &[], &[], &[], &[], &[]], entrance: (0, 0), parent: Some(0) },
        Parent { name: "block 1's", parents: [&[], &[3], &[7], &[], &[], &[], &[], &[]], entrance: (1, 0), parent: Some(3) },
        Parent { name: "block 2's", parents: [&[], &[3], &[7], &[], &[], &[], &[], &[]], entrance: (2, 0), parent: Some(7) },
        Parent { name: "no parent is 0xFF", parents: [&[], &[-1], &[200], &[], &[], &[], &[], &[]], entrance: (1, 0), parent: Some(NO_PARENT) },
        Parent { name: "200 stays 200", parents: [&[], &[-1], &[200], &[], &[], &[], &[], &[]], entrance: (2, 0), parent: Some(200) },
        Parent { name: "block -1", parents: [&[], &[3], &[], &[], &[], &[], &[], &[]], entrance: (u32::MAX, 0), parent: None },
        Parent { name: "entrance 0 of two", parents: [&[], &[], &[], &[], &[9], &[0, 4], &[], &[]], entrance: (5, 0), parent: Some(0) },
        Parent { name: "entrance 1 of two", parents: [&[], &[], &[], &[], &[9], &[0, 4], &[], &[]], entrance: (5, 1), parent: Some(4) },
        Parent { name: "another block's entrance 0", parents: [&[], &[], &[], &[], &[9], &[0, 4], &[], &[]], entrance: (4, 0), parent: Some(9) },
    ];
    for row in rows {
        let g = successors_grid(Vec::new(), row.parents);
        assert_eq!(
            g.parent_entrance(row.entrance.0, row.entrance.1),
            row.parent,
            "{}",
            row.name
        );
    }
    let mut g = successors_grid(Vec::new(), [&[], &[3], &[], &[], &[], &[], &[], &[]]);
    g.levels = Arc::new(vec![g.levels[0].clone()]);
    assert_eq!(
        (g.parent_entrance(1, 0), g.parent_entrance(0, 0)),
        (None, None),
        "one level"
    );
    let g = successors_grid(vec![(1, 0)], [&[], &[-1], &[], &[], &[], &[], &[], &[]]);
    assert_eq!(
        g.get_successors((0, 0), Some(&HashMap::from([(0, 1u32 << 31)]))),
        vec![(1, 0)],
        "no parent: bit 31"
    );
    assert_eq!(
        g.get_successors((0, 0), Some(&HashMap::from([(0, !(1u32 << 31))]))),
        Vec::new(),
        "and no other"
    );
}

/// When a cell's region in a block of several entrances is asked, the map abstraction shall answer the first counted
/// entrance its flood reaches, in this order: the cell, below, above, left, right. [internal; FloodFindRegion
/// 0x00A4B190: 0x00A4B247-0x00A4B26C, 0x00A4B460, 0x00A4B5C2, 0x00A4B71A, 0x00A4B86B]
#[test]
fn a_cells_region_is_the_first_counted_entrance_its_flood_reaches() {
    struct Flood {
        name: &'static str,
        entrances: Vec<((i32, i32), Vec<(u32, u8)>)>,
        walls: &'static [(i32, i32)],
        from: (i32, i32),
        region: Option<usize>,
    }
    let one_edge_to_one = || vec![(2, 0)];
    let one_edge_to_many = || vec![(1, 0)];
    #[rustfmt::skip]
    let rows = [
        Flood { name: "a start of kind 9 has none", entrances: vec![((1, 1), many_edges()), ((1, 2), many_edges())], walls: &[(1, 1)], from: (1, 1), region: None },
        Flood { name: "a start off the grid has none", entrances: vec![((1, 1), many_edges()), ((1, 2), many_edges())], walls: &[(1, 1)], from: (-1, 1), region: None },
        Flood { name: "the next cell's entrance", entrances: vec![((1, 1), many_edges()), ((1, 2), many_edges())], walls: &[(1, 1)], from: (1, 2), region: Some(1) },
        Flood { name: "the start cell first", entrances: vec![((1, 2), many_edges()), ((1, 1), many_edges())], walls: &[], from: (1, 1), region: Some(1) },
        Flood { name: "two edges count", entrances: vec![((0, 3), many_edges())], walls: &[], from: (0, 0), region: Some(0) },
        Flood { name: "one edge to an entrance of one does not", entrances: vec![((0, 1), one_edge_to_one()), ((0, 2), one_edge_to_many())], walls: &[], from: (0, 0), region: Some(1) },
        Flood { name: "no edges never counts", entrances: vec![((0, 1), Vec::new()), ((0, 3), many_edges())], walls: &[], from: (0, 0), region: Some(1) },
        Flood { name: "on one cell the first that counts", entrances: vec![((2, 2), one_edge_to_one()), ((2, 2), many_edges()), ((2, 2), many_edges())], walls: &[], from: (2, 2), region: Some(1) },
        Flood { name: "below before above", entrances: vec![((0, 1), many_edges()), ((2, 1), many_edges())], walls: &[], from: (1, 1), region: Some(1) },
        Flood { name: "above before left", entrances: vec![((1, 0), many_edges()), ((0, 1), many_edges())], walls: &[], from: (1, 1), region: Some(1) },
        Flood { name: "left before right", entrances: vec![((1, 2), many_edges()), ((1, 0), many_edges())], walls: &[], from: (1, 1), region: Some(1) },
        Flood { name: "one step before two", entrances: vec![((1, 3), many_edges()), ((1, 2), many_edges())], walls: &[], from: (1, 1), region: Some(1) },
        Flood { name: "each cell queued once: an open square of none", entrances: vec![((3, 3), Vec::new()), ((0, 3), one_edge_to_one())], walls: &[], from: (0, 0), region: None },
        Flood { name: "the counted one walled off", entrances: vec![((3, 3), many_edges())], walls: &[(2, 3), (3, 2)], from: (0, 0), region: None },
        Flood { name: "from its own cell", entrances: vec![((3, 3), many_edges())], walls: &[(2, 3), (3, 2)], from: (3, 3), region: Some(0) },
        Flood { name: "matched by place from another square", entrances: vec![((1, 2), many_edges())], walls: &[], from: (5, 5), region: Some(0) },
        Flood { name: "by place on its own cell", entrances: vec![((1, 2), many_edges())], walls: &[], from: (1, 1), region: Some(0) },
        Flood { name: "by place: (1, 1)'s on the start", entrances: vec![((1, 2), many_edges()), ((1, 1), many_edges())], walls: &[], from: (5, 5), region: Some(1) },
        Flood { name: "walled in, the entrance's own cell no way", entrances: vec![((1, 2), many_edges())], walls: &[(4, 5), (6, 5), (5, 4), (5, 6)], from: (5, 5), region: None },
    ];
    for row in rows {
        let g = flood_grid(&row.entrances, row.walls);
        assert_eq!(
            g.flood_find_region(row.from.0, row.from.1, 0),
            row.region,
            "{}",
            row.name
        );
    }
}

/// When a cell's region is flooded, the map abstraction shall keep to its block's square and step only as the coarse
/// step allows: kind 9 or a rise over 0.5 m bars, kind 8 does not. [internal; FloodFindRegion 0x00A4B190:
/// 0x00A4B1FA-0x00A4B21B, 0x00A4B46E; CanStepCoarse 0x00A49BF0: 0x00A49C05-0x00A49C38]
#[test]
fn a_flood_keeps_to_its_cells_square_and_steps_as_the_coarse_step() {
    struct Square {
        name: &'static str,
        entrance: (i32, i32),
        walls: &'static [(i32, i32)],
        from: (i32, i32),
        region: Option<usize>,
    }
    #[rustfmt::skip]
    let rows = [
        Square { name: "round the wall inside the square", entrance: (0, 3), walls: &[(0, 2), (1, 2), (2, 2)], from: (0, 0), region: Some(0) },
        Square { name: "not past the square's bottom row", entrance: (0, 3), walls: &[(0, 2), (1, 2), (2, 2), (3, 2)], from: (0, 0), region: None },
        Square { name: "not past its right column", entrance: (3, 0), walls: &[(2, 0), (2, 1), (2, 2), (2, 3)], from: (0, 0), region: None },
        Square { name: "not past its top row, from (5, 5)", entrance: (0, 3), walls: &[(4, 6), (5, 6), (6, 6), (7, 6)], from: (5, 5), region: None },
        Square { name: "not past its left column, from (5, 5)", entrance: (3, 0), walls: &[(6, 4), (6, 5), (6, 6), (6, 7)], from: (5, 5), region: None },
        Square { name: "a column of kind 9 bars", entrance: (0, 2), walls: &[(0, 1), (1, 1), (2, 1), (3, 1)], from: (0, 0), region: None },
    ];
    for row in rows {
        let g = flood_grid(&[(row.entrance, many_edges())], row.walls);
        assert_eq!(
            g.flood_find_region(row.from.0, row.from.1, 0),
            row.region,
            "{}",
            row.name
        );
    }
    let mut g = flood_grid(&[((0, 2), many_edges())], &[]);
    for r in 0..4 {
        g.set_kind(r, 1, WALL);
    }
    assert_eq!(g.flood_find_region(0, 0, 0), Some(0), "a column of kind 8 does not bar");
    for (sixteenths, region) in [(8, Some(0)), (9, None)] {
        let mut g = flood_grid(&[((0, 2), many_edges())], &[]);
        g.height_unit = 0.0625;
        g.heights = Arc::new((0..64).map(|i| if i % 8 >= 1 { sixteenths } else { 0 }).collect());
        assert_eq!(
            g.flood_find_region(0, 0, 0),
            region,
            "a rise of {sixteenths} sixteenths"
        );
    }
    let mut g = flood_grid(&[((0, 1), many_edges()), ((0, 0), Vec::new())], &[]);
    g.heights = Arc::new(Vec::new());
    assert_eq!(g.flood_find_region(0, 0, 0), None, "no heights");
    assert!(!g.can_step_coarse((0, 0), (0, 1)));
}

/// When a cell's region is asked, the map abstraction shall answer none off the grid or in a block past the level or of
/// no entrances, 0 in a block of one entrance, else its flood's. [RegionOfCell 0x00A4BA20: 0x00A4BA44-0x00A4BA63;
/// EntranceCount 0x00A49CC0: 0x00A49CD5]
#[test]
fn a_cells_region_is_none_0_or_its_floods_by_its_blocks_entrances() {
    let g = flood_grid(&[((0, 3), many_edges()), ((3, 3), many_edges())], &[]);
    for (r, c) in [(-1, 0), (0, -1), (8, 0), (0, 8)] {
        assert_eq!(g.region_of(r, c), None, "off the grid at ({r}, {c})");
    }
    assert_eq!(g.region_of(0, 0), Some(0));
    assert_eq!(
        (g.region_of(5, 5), g.region_of(7, 7)),
        (None, None),
        "block 3, no entrances"
    );
    let mut wide = flood_grid(&[((0, 3), many_edges()), ((3, 3), many_edges())], &[]);
    wide.columns = 12;
    wide.bytes = vec![0; 96];
    wide.heights = Arc::new(vec![0; 96]);
    assert_eq!(wide.region_of(4, 9), None, "block 4, past the 2 by 2 level");
    assert_eq!(
        wide.region_of(0, 9),
        Some(0),
        "block 2 by the raw index, of one entrance"
    );
    let g = flood_grid(&[((0, 3), many_edges()), ((3, 3), many_edges())], &[(2, 6)]);
    assert_eq!(
        (g.region_of(2, 6), g.region_of(0, 7)),
        (Some(0), Some(0)),
        "one entrance: 0, even on kind 9"
    );
    assert_eq!(
        g.flood_find_region(2, 6, 1),
        None,
        "which the flood would not start from"
    );
    let g = flood_grid(&[((0, 3), vec![(2, 0)]), ((3, 3), many_edges())], &[(2, 2)]);
    assert_eq!(
        g.region_of(0, 0),
        Some(1),
        "several: the flood, past the uncounted entrance 0"
    );
    assert_eq!(g.region_of(0, 0), g.flood_find_region(0, 0, 0));
    assert_eq!(g.region_of(2, 2), None, "a cell of kind 9 there");
}

/// When a cell's block is asked, the map abstraction shall answer column / side + (row / side) × the level's columns,
/// and none for a row or column below 0 or at or past the grid's own count. [BlockOfCell 0x00A49C70:
/// 0x00A49C75-0x00A49CA1]
#[test]
fn a_cells_block_is_its_column_and_row_over_the_side() {
    struct Block {
        name: &'static str,
        grid: (i32, i32),
        level: (i32, i32, i32),
        cell: (i32, i32),
        block: Option<u32>,
    }
    #[rustfmt::skip]
    let rows = [
        Block { name: "a negative column", grid: BLOCK_GRID, level: BLOCK_LEVEL, cell: (0, -1), block: None },
        Block { name: "a negative column in row 5", grid: BLOCK_GRID, level: BLOCK_LEVEL, cell: (5, -1), block: None },
        Block { name: "row 5, column 0", grid: BLOCK_GRID, level: BLOCK_LEVEL, cell: (5, 0), block: Some(3) },
        Block { name: "a negative row", grid: BLOCK_GRID, level: BLOCK_LEVEL, cell: (-1, 0), block: None },
        Block { name: "a negative row at column 5", grid: BLOCK_GRID, level: BLOCK_LEVEL, cell: (-1, 5), block: None },
        Block { name: "row 0, column 5", grid: BLOCK_GRID, level: BLOCK_LEVEL, cell: (0, 5), block: Some(1) },
        Block { name: "the last column", grid: BLOCK_GRID, level: BLOCK_LEVEL, cell: (5, 11), block: Some(5) },
        Block { name: "the column count", grid: BLOCK_GRID, level: BLOCK_LEVEL, cell: (5, 12), block: None },
        Block { name: "the last row", grid: BLOCK_GRID, level: BLOCK_LEVEL, cell: (7, 5), block: Some(4) },
        Block { name: "the row count", grid: BLOCK_GRID, level: BLOCK_LEVEL, cell: (8, 5), block: None },
        Block { name: "(0, 0)", grid: BLOCK_GRID, level: BLOCK_LEVEL, cell: (0, 0), block: Some(0) },
        Block { name: "(3, 3)", grid: BLOCK_GRID, level: BLOCK_LEVEL, cell: (3, 3), block: Some(0) },
        Block { name: "(3, 4)", grid: BLOCK_GRID, level: BLOCK_LEVEL, cell: (3, 4), block: Some(1) },
        Block { name: "(4, 3)", grid: BLOCK_GRID, level: BLOCK_LEVEL, cell: (4, 3), block: Some(3) },
        Block { name: "(6, 9)", grid: BLOCK_GRID, level: BLOCK_LEVEL, cell: (6, 9), block: Some(5) },
        Block { name: "the level's 7 columns: 1 × 7 + 0", grid: BLOCK_GRID, level: (4, 7, 2), cell: (5, 1), block: Some(7) },
        Block { name: "the level's 7 columns: 1 × 7 + 2", grid: BLOCK_GRID, level: (4, 7, 2), cell: (5, 9), block: Some(9) },
        Block { name: "column 9 past the rows, on the grid", grid: BLOCK_GRID, level: BLOCK_LEVEL, cell: (1, 9), block: Some(2) },
        Block { name: "12 by 8: row 9 past the columns, on the grid", grid: (12, 8), level: (4, 2, 3), cell: (9, 1), block: Some(4) },
        Block { name: "12 by 8: column 8 off it", grid: (12, 8), level: (4, 2, 3), cell: (1, 8), block: None },
    ];
    for row in rows {
        assert_eq!(cell_block(row.grid, row.level, row.cell), row.block, "{}", row.name);
    }
}

/// When a block's entrances are counted, the map abstraction shall answer its own count, and -1 for a negative block or
/// one at or past columns × rows. [EntranceCount 0x00A49CC0: 0x00A49CC6-0x00A49CF2;
/// MapAbstractionSearchEnvironment::Cost 0x00A457E0: 0x00A458D0]
#[test]
fn a_blocks_entrance_count_is_its_own_and_none_off_the_level() {
    struct Count {
        name: &'static str,
        one_in: u32,
        onto: u32,
        cost: f32,
    }
    #[rustfmt::skip]
    let rows = [
        Count { name: "block 0 of one", one_in: 0, onto: 0, cost: 4.0 },
        Count { name: "a negative block", one_in: 0, onto: u32::MAX, cost: 5.0 },
        Count { name: "the last block of one", one_in: 3, onto: 3, cost: 4.0 },
        Count { name: "columns × rows: off the level", one_in: 3, onto: 4, cost: 5.0 },
        Count { name: "block 2, the second row's first", one_in: 2, onto: 2, cost: 4.0 },
        Count { name: "block 0 of none", one_in: 2, onto: 0, cost: 5.0 },
        Count { name: "block 1 of none", one_in: 2, onto: 1, cost: 5.0 },
        Count { name: "block 3 of none", one_in: 2, onto: 3, cost: 5.0 },
    ];
    for row in rows {
        assert_eq!(
            cost_onto(&one_entrance_in(row.one_in), row.onto),
            row.cost,
            "{}",
            row.name
        );
    }
    assert_eq!(cost_onto(&first_cost_grid(), TWO_ENTRANCES), 5.0, "two entrances");
}
