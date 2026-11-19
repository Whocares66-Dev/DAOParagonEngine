//! A grid's cells as the searches read them: a cell's kind and its two counters (`CellKind` 0x00A49070,
//! `CellCounter` 0x00A49160, `CellRingCounter` 0x00A49240, `AddPlaceableCounter` 0x00A490B0, `RemovePlaceableCounter`
//! 0x00A49110), the cell of a point (`RowOfPoint` 0x00A49410, `ColumnOfPoint` 0x00A49440), a cell's place and height
//! (`CellPosition` 0x00A49B70, `CellHeight` 0x00A492D0, `GetCellHeight` 0x00A473A0, `CellHeightDifference`
//! 0x00A49320), a point's sound and light subset (`GetCellData` 0x00A46870) and a step between two cells (`CanStep`
//! 0x00A455C0).

use super::*;

/// `s_infinityCellHeight` (0x00C4C0D0): the height difference with a cell off the grid or no heights.
const INFINITE_RISE: f32 = f32::INFINITY;
/// The light-subset list's entry for none (0x00A49049: 255 in the 8-bit and the 16-bit list alike).
const NO_SUBSET: u16 = 0xFF;
/// An x that is column 1 at the test padding and column 0 at [`WIDE_PADDING`].
const EDGE_X: f32 = 0.6;
/// Cells off a 3 by 4 grid: before its first row and column, at or past its row and column counts, and the cell a row
/// before's last or the next row's first would be read as if the grid were one list.
const OFF_A_3_BY_4: [(i32, i32); 7] = [(-1, 0), (0, -1), (1, -1), (3, 0), (0, 4), (1, 4), (4, 5)];

/// When a cell is read by row and column, the walk grid shall immediately answer the low four bits of byte row ×
/// columns + column, and 9 for a cell off the grid or a grid that holds no cells. [internal; CellKind 0x00A49070]
#[test]
fn a_cells_kind_is_the_low_four_bits_of_its_byte_and_9_off_the_grid() {
    struct Read {
        name: &'static str,
        grid: WalkGrid,
        cell: (i32, i32),
        kind: u8,
    }
    #[rustfmt::skip]
    let rows = [
        Read { name: "the counters and the ring never show", grid: make(vec![0xF3, 0x10, 0x27, 0xC8], 2), cell: (0, 0), kind: 3 },
        Read { name: "a counter alone reads kind 0", grid: make(vec![0xF3, 0x10, 0x27, 0xC8], 2), cell: (0, 1), kind: 0 },
        Read { name: "a ring and kind 8", grid: make(vec![0xF3, 0x10, 0x27, 0xC8], 2), cell: (1, 1), kind: 8 },
        Read { name: "2 by 3: the columns are the stride", grid: counted(2, 3), cell: (1, 0), kind: 3 },
        Read { name: "2 by 3: the last cell", grid: counted(2, 3), cell: (1, 2), kind: 5 },
        Read { name: "3 by 2: the columns are the stride", grid: counted(3, 2), cell: (1, 0), kind: 2 },
        Read { name: "3 by 2: the last cell", grid: counted(3, 2), cell: (2, 1), kind: 5 },
        Read { name: "a row below 0", grid: counted(3, 4), cell: (-1, 1), kind: OFF_THE_GRID },
        Read { name: "a column below 0, not the row before's last", grid: counted(3, 4), cell: (1, -1), kind: OFF_THE_GRID },
        Read { name: "the last row reads its byte", grid: counted(3, 4), cell: (2, 2), kind: 10 },
        Read { name: "a row at the count", grid: counted(3, 4), cell: (3, 0), kind: OFF_THE_GRID },
        Read { name: "a row past the count", grid: counted(3, 4), cell: (4, 0), kind: OFF_THE_GRID },
        Read { name: "the last column reads its byte", grid: counted(3, 4), cell: (0, 3), kind: 3 },
        Read { name: "a column at the count, not the next row's first", grid: counted(3, 4), cell: (0, 4), kind: OFF_THE_GRID },
        Read { name: "a grid holding no cells", grid: make(Vec::new(), 3), cell: (1, 2), kind: OFF_THE_GRID },
    ];
    for row in rows {
        assert_eq!(row.grid.kind(row.cell.0, row.cell.1), row.kind, "{}", row.name);
    }
}

/// When a cell's placeable counter is counted up, the walk grid shall immediately add one to bits 4-5 of that cell's
/// byte alone, held at 3; a cell off the grid shall change nothing. [internal; AddPlaceableCounter 0x00A490B0]
#[test]
fn a_placeable_counter_counts_up_to_three_in_its_cell_alone() {
    struct Up {
        name: &'static str,
        grid: WalkGrid,
        cell: (i32, i32),
        bytes: Vec<u8>,
    }
    #[rustfmt::skip]
    let rows = [
        Up { name: "0 to 1", grid: filled(3, 3, 0), cell: (1, 1), bytes: vec![0, 0, 0, 0, 0x10, 0, 0, 0, 0] },
        Up { name: "2 to 3", grid: filled(3, 3, 0x20), cell: (1, 1), bytes: vec![0x20, 0x20, 0x20, 0x20, 0x30, 0x20, 0x20, 0x20, 0x20] },
        Up { name: "3 stays 3", grid: filled(3, 3, 0x30), cell: (1, 1), bytes: vec![0x30; 9] },
        Up { name: "3 does not carry into the ring", grid: filled(3, 3, 0xB5), cell: (1, 1), bytes: vec![0xB5; 9] },
        Up { name: "the kind and the ring kept", grid: filled(3, 3, 0xC7), cell: (1, 1), bytes: vec![0xC7, 0xC7, 0xC7, 0xC7, 0xD7, 0xC7, 0xC7, 0xC7, 0xC7] },
        Up { name: "kind 15 and ring 1 kept", grid: filled(3, 3, 0x4F), cell: (1, 1), bytes: vec![0x4F, 0x4F, 0x4F, 0x4F, 0x5F, 0x4F, 0x4F, 0x4F, 0x4F] },
        Up { name: "2 by 3: the columns are the stride", grid: filled(2, 3, 0), cell: (1, 0), bytes: vec![0, 0, 0, 0x10, 0, 0] },
        Up { name: "3 by 2: the columns are the stride", grid: filled(3, 2, 0), cell: (1, 0), bytes: vec![0, 0, 0x10, 0, 0, 0] },
        Up { name: "the last row's last column is on the grid", grid: filled(3, 4, 0), cell: (2, 3), bytes: [vec![0; 11], vec![0x10]].concat() },
        Up { name: "a grid holding no cells", grid: make(Vec::new(), 3), cell: (1, 1), bytes: Vec::new() },
    ];
    for mut row in rows {
        row.grid.add_counter(row.cell.0, row.cell.1);
        assert_eq!(row.grid.bytes, row.bytes, "{}", row.name);
    }
    for cell in OFF_A_3_BY_4 {
        let mut g = filled(3, 4, 0);
        g.add_counter(cell.0, cell.1);
        assert_eq!(g.bytes, vec![0; 12], "off the grid at {cell:?}");
    }
}

/// When a cell's placeable counter is counted down, the walk grid shall immediately take one from bits 4-5 of that
/// cell's byte alone, held at 0; a cell off the grid shall change nothing. [internal; RemovePlaceableCounter
/// 0x00A49110]
#[test]
fn a_placeable_counter_counts_down_to_zero_in_its_cell_alone() {
    struct Down {
        name: &'static str,
        grid: WalkGrid,
        cell: (i32, i32),
        bytes: Vec<u8>,
    }
    #[rustfmt::skip]
    let rows = [
        Down { name: "3 to 2", grid: filled(3, 3, 0x30), cell: (1, 1), bytes: vec![0x30, 0x30, 0x30, 0x30, 0x20, 0x30, 0x30, 0x30, 0x30] },
        Down { name: "1 to 0", grid: filled(3, 3, 0x10), cell: (1, 1), bytes: vec![0x10, 0x10, 0x10, 0x10, 0, 0x10, 0x10, 0x10, 0x10] },
        Down { name: "0 stays 0", grid: filled(3, 3, 0), cell: (1, 1), bytes: vec![0; 9] },
        Down { name: "0 does not borrow from the ring", grid: filled(3, 3, 0xC5), cell: (1, 1), bytes: vec![0xC5; 9] },
        Down { name: "the kind and the ring kept", grid: filled(3, 3, 0xF7), cell: (1, 1), bytes: vec![0xF7, 0xF7, 0xF7, 0xF7, 0xE7, 0xF7, 0xF7, 0xF7, 0xF7] },
        Down { name: "kind 15 and ring 1 kept", grid: filled(3, 3, 0x5F), cell: (1, 1), bytes: vec![0x5F, 0x5F, 0x5F, 0x5F, 0x4F, 0x5F, 0x5F, 0x5F, 0x5F] },
        Down { name: "2 by 3: the columns are the stride", grid: filled(2, 3, 0x10), cell: (1, 0), bytes: vec![0x10, 0x10, 0x10, 0, 0x10, 0x10] },
        Down { name: "3 by 2: the columns are the stride", grid: filled(3, 2, 0x10), cell: (1, 0), bytes: vec![0x10, 0x10, 0, 0x10, 0x10, 0x10] },
        Down { name: "the last row's last column is on the grid", grid: filled(3, 4, 0x10), cell: (2, 3), bytes: [vec![0x10; 11], vec![0]].concat() },
        Down { name: "a grid holding no cells", grid: make(Vec::new(), 3), cell: (1, 1), bytes: Vec::new() },
    ];
    for mut row in rows {
        row.grid.remove_counter(row.cell.0, row.cell.1);
        assert_eq!(row.grid.bytes, row.bytes, "{}", row.name);
    }
    for cell in OFF_A_3_BY_4 {
        let mut g = filled(3, 4, 0x10);
        g.remove_counter(cell.0, cell.1);
        assert_eq!(g.bytes, vec![0x10; 12], "off the grid at {cell:?}");
    }
}

/// When a cell's counters are read, the walk grid shall immediately answer bits 4-5 of its byte as the placeable
/// counter and 1 for ring bits 6-7 not 0, else 0, and 0 for both off the grid. [internal; CellCounter 0x00A49160,
/// CellRingCounter 0x00A49240]
#[test]
fn a_cells_counters_are_bits_four_to_seven_and_the_ring_answers_one_for_any() {
    struct Counters {
        name: &'static str,
        grid: WalkGrid,
        cell: (i32, i32),
        placeable: u8,
        ring: u8,
    }
    #[rustfmt::skip]
    let rows = [
        Counters { name: "kind 15, no counter", grid: make(vec![0xCF, 0x1F, 0xE7, 0x30], 2), cell: (0, 0), placeable: 0, ring: 1 },
        Counters { name: "placeable 1", grid: make(vec![0xCF, 0x1F, 0xE7, 0x30], 2), cell: (0, 1), placeable: 1, ring: 0 },
        Counters { name: "placeable 2 under ring 3", grid: make(vec![0xCF, 0x1F, 0xE7, 0x30], 2), cell: (1, 0), placeable: 2, ring: 1 },
        Counters { name: "placeable 3", grid: make(vec![0xCF, 0x1F, 0xE7, 0x30], 2), cell: (1, 1), placeable: 3, ring: 0 },
        Counters { name: "ring 1", grid: make(vec![0x00, 0x40, 0x80, 0xC0], 2), cell: (0, 1), placeable: 0, ring: 1 },
        Counters { name: "ring 2 answers 1, not the count", grid: make(vec![0x00, 0x40, 0x80, 0xC0], 2), cell: (1, 0), placeable: 0, ring: 1 },
        Counters { name: "ring 3 answers 1", grid: make(vec![0x00, 0x40, 0x80, 0xC0], 2), cell: (1, 1), placeable: 0, ring: 1 },
        Counters { name: "the low six bits never ring", grid: make(vec![0x3F, 0x37, 0x7F, 0xBF], 2), cell: (0, 0), placeable: 3, ring: 0 },
        Counters { name: "2 by 3: the columns are the stride", grid: grid_of(2, 3, vec![0, 0x10, 0x20, 0x70, 0, 0x10]), cell: (1, 0), placeable: 3, ring: 1 },
        Counters { name: "3 by 2: the columns are the stride", grid: grid_of(3, 2, vec![0, 0x10, 0x60, 0x30, 0, 0x10]), cell: (1, 0), placeable: 2, ring: 1 },
        Counters { name: "the last row's last column", grid: filled(3, 4, 0xE0), cell: (2, 3), placeable: 2, ring: 1 },
        Counters { name: "a grid holding no cells", grid: make(Vec::new(), 3), cell: (1, 2), placeable: 0, ring: 0 },
    ];
    for row in rows {
        let (r, c) = row.cell;
        assert_eq!(
            (row.grid.placeable_counter(r, c), row.grid.crowd_counter(r, c)),
            (row.placeable, row.ring),
            "{}",
            row.name
        );
    }
    let g = filled(3, 4, 0xE0);
    for (r, c) in OFF_A_3_BY_4 {
        assert_eq!(
            (g.placeable_counter(r, c), g.crowd_counter(r, c)),
            (0, 0),
            "off the grid at ({r}, {c})"
        );
    }
    assert_eq!(
        make(vec![0x80, 0xC0, 0, 0], 2).ring_of(0, 1),
        3,
        "the debugging read shows the count"
    );
}

/// When a point's cell is asked, the walk grid shall immediately answer (trunc((y − padding − base y) / cell + 0.5),
/// the same of x), each below 0 or out of range read as 0, with no upper clamp. [internal; RowOfPoint 0x00A49410,
/// ColumnOfPoint 0x00A49440: 0x00A4942B, 0x00A49459]
#[test]
fn a_points_cell_is_the_rounded_row_of_y_and_column_of_x_clamped_below() {
    struct Point {
        name: &'static str,
        at: Vec2,
        cell: (i32, i32),
    }
    // The offset grid: base (100, 10), padding 0.1, cells of 0.5; rows change at 10.35, 10.85, ...
    #[rustfmt::skip]
    let rows = [
        Point { name: "(10.3 - 10.1) / 0.5 + 0.5 = 0.9: row 0", at: Vec2::new(100.0, 10.3), cell: (0, 0) },
        Point { name: "1.1: row 1", at: Vec2::new(100.0, 10.4), cell: (1, 0) },
        Point { name: "1.9: row 1", at: Vec2::new(100.0, 10.8), cell: (1, 0) },
        Point { name: "2.1: row 2", at: Vec2::new(100.0, 10.9), cell: (2, 0) },
        Point { name: "0.9: column 0", at: Vec2::new(100.3, 10.0), cell: (0, 0) },
        Point { name: "1.1: column 1", at: Vec2::new(100.4, 10.0), cell: (0, 1) },
        Point { name: "1.9: column 1", at: Vec2::new(100.8, 10.0), cell: (0, 1) },
        Point { name: "2.1: column 2", at: Vec2::new(100.9, 10.0), cell: (0, 2) },
        Point { name: "rows from y, columns from x, not swapped", at: Vec2::new(100.9, 10.3), cell: (0, 2) },
        Point { name: "and the other way", at: Vec2::new(100.3, 10.9), cell: (2, 0) },
        Point { name: "below the base: -1.7 reads row 0", at: Vec2::new(100.0, 9.0), cell: (0, 0) },
        Point { name: "far below the base", at: Vec2::new(-1000.0, -1000.0), cell: (0, 0) },
        Point { name: "left of the base: column 0", at: Vec2::new(99.0, 10.0), cell: (0, 0) },
        Point { name: "past the far edge: row 10.5 read as 10", at: Vec2::new(100.0, 15.1), cell: (10, 0) },
        Point { name: "past the far edge: column 10", at: Vec2::new(105.1, 10.0), cell: (0, 10) },
        Point { name: "y past the integer range", at: Vec2::new(100.4, 1.0e12), cell: (0, 1) },
        Point { name: "y infinite", at: Vec2::new(100.4, f32::INFINITY), cell: (0, 1) },
        Point { name: "y minus infinite", at: Vec2::new(100.4, f32::NEG_INFINITY), cell: (0, 1) },
        Point { name: "y NaN", at: Vec2::new(100.4, f32::NAN), cell: (0, 1) },
        Point { name: "x past the integer range", at: Vec2::new(1.0e12, 10.4), cell: (1, 0) },
        Point { name: "x infinite", at: Vec2::new(f32::INFINITY, 10.4), cell: (1, 0) },
        Point { name: "x minus infinite", at: Vec2::new(f32::NEG_INFINITY, 10.4), cell: (1, 0) },
        Point { name: "x NaN", at: Vec2::new(f32::NAN, 10.4), cell: (1, 0) },
    ];
    let g = offset_grid();
    for row in rows {
        assert_eq!(g.point_cell(row.at), row.cell, "{}", row.name);
    }
    assert_eq!(
        g.kind(10, 0),
        OFF_THE_GRID,
        "the cell past the far edge is off the grid"
    );
    // Base 0, padding a quarter, cells of a half: the shifted value is 2v, truncated toward zero.
    let g = make(vec![0u8; 4], 2);
    #[rustfmt::skip]
    let truncated = [(0.0, 0), (0.49, 0), (0.5, 1), (0.99, 1), (1.0, 2)];
    for (v, cell) in truncated {
        assert_eq!(g.point_cell(Vec2::new(v, v)), (cell, cell), "{v} truncates to {cell}");
    }
    assert_eq!(
        g.point_cell(Vec2::new(10.0, 10.0)),
        (20, 20),
        "10 m from the base is cell 20 of 0.5 m"
    );
    let mut g = make(vec![0u8; (STEP_SIDE * STEP_SIDE) as usize], STEP_SIDE);
    assert_eq!(
        g.point_cell(Vec2::new(EDGE_X, 0.0)).1,
        1,
        "the grid's own padding: (0.6 - 0.25) / 0.5 + 0.5"
    );
    g.padding = WIDE_PADDING;
    assert_eq!(
        g.point_cell(Vec2::new(EDGE_X, 0.0)).1,
        0,
        "a padding of a whole cell: 0.7"
    );
}

/// When a cell's height is read by row and column, the walk grid shall immediately answer its signed stored value ×
/// 0.0625 m, entry row × columns + column, and 0 off the grid or with no heights. [CellHeight 0x00A492D0: 0x00A492DD,
/// 0x00A492E6-0x00A492F9, 0x00A49300]
#[test]
fn a_cells_height_is_its_signed_value_in_sixteenths_and_0_off_the_grid() {
    struct Height {
        name: &'static str,
        grid: WalkGrid,
        cell: (i32, i32),
        metres: f32,
    }
    #[rustfmt::skip]
    let rows = [
        Height { name: "16 sixteenths", grid: heighted(1, 4, vec![16, -8, i16::MAX, i16::MIN]), cell: (0, 0), metres: 1.0 },
        Height { name: "signed", grid: heighted(1, 4, vec![16, -8, i16::MAX, i16::MIN]), cell: (0, 1), metres: -0.5 },
        Height { name: "the most", grid: heighted(1, 4, vec![16, -8, i16::MAX, i16::MIN]), cell: (0, 2), metres: 2047.9375 },
        Height { name: "the least", grid: heighted(1, 4, vec![16, -8, i16::MAX, i16::MIN]), cell: (0, 3), metres: -2048.0 },
        Height { name: "row by row: (0, 2)", grid: heighted(2, 3, vec![1, 2, 3, 4, 5, 6]), cell: (0, 2), metres: 0.1875 },
        Height { name: "row by row: (1, 0)", grid: heighted(2, 3, vec![1, 2, 3, 4, 5, 6]), cell: (1, 0), metres: 0.25 },
        Height { name: "the last cell is on the grid", grid: heighted(2, 3, vec![16; 12]), cell: (1, 2), metres: 1.0 },
        Height { name: "a row at the rows", grid: heighted(2, 3, vec![16; 12]), cell: (2, 0), metres: 0.0 },
        Height { name: "a column at the columns, not (1, 0)", grid: heighted(2, 3, vec![16; 12]), cell: (0, 3), metres: 0.0 },
        Height { name: "a column past the columns", grid: heighted(2, 3, vec![16; 12]), cell: (0, 4), metres: 0.0 },
        Height { name: "a negative row", grid: heighted(2, 3, vec![16; 6]), cell: (-1, 0), metres: 0.0 },
        Height { name: "column -1 of row 1, not (0, 2)", grid: heighted(2, 3, vec![16; 6]), cell: (1, -1), metres: 0.0 },
        Height { name: "no heights", grid: heighted(2, 2, Vec::new()), cell: (1, 1), metres: 0.0 },
    ];
    for row in rows {
        assert_eq!(row.grid.height(row.cell.0, row.cell.1), row.metres, "{}", row.name);
    }
}

/// When the height at a point is asked, the walk grid shall immediately answer its cell's height (a row or column below
/// the base its first), and 0 past the far edge or with no heights or cells. [GetCellHeight 0x00A473A0: 0x00A473BB,
/// 0x00A473C1; GetGridHeightAt 0x0073DE20]
#[test]
fn the_height_at_a_point_is_its_cells_and_0_past_the_far_edge() {
    struct Ask {
        name: &'static str,
        at: Vec2,
        metres: f32,
    }
    // The placed grid: base (100, 10), padding 0.125, 2 rows by 3 columns, cell (r, c) at r * 3 + c + 1 metres.
    #[rustfmt::skip]
    let rows = [
        Ask { name: "cell (0, 0)", at: Vec2::new(100.0, 10.0), metres: 1.0 },
        Ask { name: "cell (0, 2)", at: Vec2::new(100.9, 10.0), metres: 3.0 },
        Ask { name: "cell (1, 0): the row from y", at: Vec2::new(100.0, 10.4), metres: 4.0 },
        Ask { name: "cell (1, 2)", at: Vec2::new(100.9, 10.4), metres: 6.0 },
        Ask { name: "column 1 begins at 100.375, not 100.5", at: Vec2::new(100.375, 10.0), metres: 2.0 },
        Ask { name: "100.4 is column 1", at: Vec2::new(100.4, 10.0), metres: 2.0 },
        Ask { name: "100.37 is column 0", at: Vec2::new(100.37, 10.0), metres: 1.0 },
        Ask { name: "below the base: the first row and column", at: Vec2::new(90.0, 0.0), metres: 1.0 },
        Ask { name: "left of the base, row 1", at: Vec2::new(90.0, 10.4), metres: 4.0 },
        Ask { name: "the last column", at: Vec2::new(101.3, 10.0), metres: 3.0 },
        Ask { name: "column 3 from 101.375: past the far edge", at: Vec2::new(101.4, 10.0), metres: 0.0 },
        Ask { name: "row 2 from 10.875: past the far edge", at: Vec2::new(100.0, 10.9), metres: 0.0 },
        Ask { name: "far past", at: Vec2::new(500.0, 500.0), metres: 0.0 },
    ];
    let g = placed_counted();
    for row in rows {
        assert_eq!(
            (g.cell_height(row.at), g.grid_height_at(row.at)),
            (row.metres, row.metres),
            "{}",
            row.name
        );
    }
    assert_eq!(
        placed(Vec::new()).cell_height(Vec2::new(100.0, 10.0)),
        0.0,
        "no heights"
    );
    for (rows, columns) in [(0, 2), (2, 0), (0, 0)] {
        let g = heighted(rows, columns, vec![16; 4]);
        for p in [Vec2::new(0.25, 0.25), Vec2::new(-1.0, -1.0), Vec2::new(0.75, 0.25)] {
            assert_eq!(g.cell_height(p), 0.0, "{rows} by {columns} at {p:?}");
        }
    }
}

/// When a cell's place is asked, the walk grid shall immediately answer (column × cell + padding + base x, row × cell +
/// padding + base y, its height), the base point for a cell off the grid. [CellPosition 0x00A49B70:
/// 0x00A49B76-0x00A49BC9]
#[test]
fn a_cells_place_is_its_index_times_the_cell_plus_padding_and_base_at_its_height() {
    struct Place {
        name: &'static str,
        cell: (i32, i32),
        at: Vec3,
    }
    // The placed grid: base (100, 10, 5), padding 0.125, 2 rows by 3 columns, heights 0, 0, 0, 0, 0.5, -2.
    #[rustfmt::skip]
    let rows = [
        Place { name: "the first cell", cell: (0, 0), at: Vec3::new(100.125, 10.125, 0.0) },
        Place { name: "x from the column alone", cell: (0, 2), at: Vec3::new(101.125, 10.125, 0.0) },
        Place { name: "y from the row alone", cell: (1, 0), at: Vec3::new(100.125, 10.625, 0.0) },
        Place { name: "z the cell's height, not the base's", cell: (1, 1), at: Vec3::new(100.625, 10.625, 0.5) },
        Place { name: "a negative height", cell: (1, 2), at: Vec3::new(101.125, 10.625, -2.0) },
        Place { name: "a row at the rows: the base point", cell: (2, 0), at: Vec3::new(100.0, 10.0, 5.0) },
        Place { name: "a column at the columns", cell: (0, 3), at: Vec3::new(100.0, 10.0, 5.0) },
        Place { name: "a negative row", cell: (-1, 0), at: Vec3::new(100.0, 10.0, 5.0) },
        Place { name: "a negative column", cell: (0, -1), at: Vec3::new(100.0, 10.0, 5.0) },
        Place { name: "both off", cell: (5, 5), at: Vec3::new(100.0, 10.0, 5.0) },
    ];
    let g = placed(vec![0, 0, 0, 0, 8, -32]);
    for row in rows {
        assert_eq!(g.cell_position(row.cell.0, row.cell.1), row.at, "{}", row.name);
    }
    assert_eq!(
        placed(Vec::new()).cell_position(1, 2),
        Vec3::new(101.125, 10.625, 0.0),
        "no heights: z 0"
    );
}

/// When two cells' height difference is asked, the walk grid shall immediately answer their stored heights' absolute
/// difference × 0.0625 m, infinity off the grid or with no heights. [CellHeightDifference 0x00A49320:
/// 0x00A49325-0x00A49386]
#[test]
fn a_height_difference_is_absolute_in_sixteenths_and_infinite_off_the_grid() {
    struct Rise {
        name: &'static str,
        grid: WalkGrid,
        from: (i32, i32),
        to: (i32, i32),
        metres: f32,
    }
    #[rustfmt::skip]
    let rows = [
        Rise { name: "24 against -8", grid: heighted(1, 4, vec![24, -8, i16::MAX, i16::MIN]), from: (0, 0), to: (0, 1), metres: 2.0 },
        Rise { name: "the same either way round", grid: heighted(1, 4, vec![24, -8, i16::MAX, i16::MIN]), from: (0, 1), to: (0, 0), metres: 2.0 },
        Rise { name: "a cell against itself", grid: heighted(1, 4, vec![24, -8, i16::MAX, i16::MIN]), from: (0, 1), to: (0, 1), metres: 0.0 },
        Rise { name: "the whole i16 span, exact", grid: heighted(1, 4, vec![24, -8, i16::MAX, i16::MIN]), from: (0, 2), to: (0, 3), metres: 4095.9375 },
        Rise { name: "row by row: down a row", grid: heighted(2, 3, vec![0, 1, 2, 3, 4, 5]), from: (0, 0), to: (1, 0), metres: 0.1875 },
        Rise { name: "row by row: along a row", grid: heighted(2, 3, vec![0, 1, 2, 3, 4, 5]), from: (0, 0), to: (0, 2), metres: 0.125 },
        Rise { name: "row by row: across", grid: heighted(2, 3, vec![0, 1, 2, 3, 4, 5]), from: (0, 1), to: (1, 2), metres: 0.25 },
        Rise { name: "both on the grid", grid: heighted(2, 3, vec![16; 12]), from: (1, 2), to: (0, 0), metres: 0.0 },
        Rise { name: "no heights, two cells", grid: heighted(2, 3, Vec::new()), from: (0, 0), to: (1, 2), metres: INFINITE_RISE },
        Rise { name: "no heights, a cell against itself", grid: heighted(2, 3, Vec::new()), from: (1, 1), to: (1, 1), metres: INFINITE_RISE },
    ];
    for row in rows {
        assert_eq!(row.grid.height_difference(row.from, row.to), row.metres, "{}", row.name);
    }
    let g = heighted(2, 3, vec![16; 12]);
    for off in [(2, 0), (0, 3), (-1, 0), (0, -1), (1, -1)] {
        assert_eq!(
            g.height_difference(off, (0, 0)),
            INFINITE_RISE,
            "first {off:?} off the grid"
        );
        assert_eq!(
            g.height_difference((0, 0), off),
            INFINITE_RISE,
            "second {off:?} off the grid"
        );
    }
}

/// When a point's sound and light subset are read, the walk grid shall immediately answer its cell's raw sound byte and
/// light-subset entry (255: none), 0 and none with no cells or no list. [GetCellData 0x00A46870: 0x00A4688B,
/// 0x00A46891; GetLightSubset 0x00A49010: 0x00A49029, 0x00A4905B]
#[test]
fn a_points_sound_and_light_subset_are_its_cells_raw_entries() {
    struct Data {
        name: &'static str,
        at: Vec2,
        sound: u8,
        subset: Option<usize>,
    }
    // 2 by 2 cells of 0.5 from the origin; sounds 0x35, -1, 0x02, 0; subsets none, 300, 0xFFFF, 0.
    #[rustfmt::skip]
    let rows = [
        Data { name: "cell (0, 0): 255 is none", at: Vec2::new(0.25, 0.25), sound: 0x35, subset: None },
        Data { name: "cell (0, 1): -1 is 0xFF, surface 15, not silence", at: Vec2::new(0.75, 0.25), sound: 0xFF, subset: Some(300) },
        Data { name: "cell (1, 0): 0xFFFF is an index", at: Vec2::new(0.25, 0.75), sound: 0x02, subset: Some(0xFFFF) },
        Data { name: "cell (1, 1)", at: Vec2::new(0.75, 0.75), sound: 0, subset: Some(0) },
        Data { name: "below the base: the first cell", at: Vec2::new(-3.0, -3.0), sound: 0x35, subset: None },
        Data { name: "below the base in y: column 1", at: Vec2::new(0.75, -3.0), sound: 0xFF, subset: Some(300) },
        Data { name: "left of the base: row 1", at: Vec2::new(-3.0, 0.75), sound: 0x02, subset: Some(0xFFFF) },
        Data { name: "past the far edge in x", at: Vec2::new(5.0, 0.25), sound: 0, subset: None },
        Data { name: "past the far edge in y", at: Vec2::new(0.25, 5.0), sound: 0, subset: None },
    ];
    let mut g = make(vec![0u8; 4], 2);
    g.sounds = Arc::new(vec![0x35, -1, 0x02, 0]);
    g.light_subsets = Arc::new(vec![NO_SUBSET, 300, 0xFFFF, 0]);
    for row in rows {
        assert_eq!(
            (g.sound_byte(row.at), g.light_subset(row.at)),
            (row.sound, row.subset),
            "{}",
            row.name
        );
    }
    let p = Vec2::new(EDGE_X, 0.1);
    let mut g = make(vec![0u8; 4], 2);
    g.sounds = Arc::new(vec![0x11, 0x22, 0x33, 0x44]);
    g.light_subsets = Arc::new(vec![1, 2, 3, 4]);
    assert_eq!(
        (g.sound_byte(p), g.light_subset(p)),
        (0x22, Some(2)),
        "the cell of the point, at the test padding"
    );
    g.padding = WIDE_PADDING;
    assert_eq!(
        (g.sound_byte(p), g.light_subset(p)),
        (0x11, Some(1)),
        "at a padding of a whole cell"
    );
    g.sounds = Arc::new(Vec::new());
    g.light_subsets = Arc::new(Vec::new());
    assert_eq!((g.sound_byte(p), g.light_subset(p)), (0, None), "no lists");
    let bare = make(Vec::new(), 0);
    for p in [Vec2::new(-1.0, -1.0), Vec2::ZERO] {
        assert_eq!(
            (bare.sound_byte(p), bare.light_subset(p)),
            (0, None),
            "a grid of no cells at {p:?}"
        );
    }
}

/// When a step between two cells is asked, the walk grid shall immediately allow it only when the from cell is below
/// kind 9, the to cell below kind 8, and their height difference at most 0.5 m. [CanStep 0x00A455C0: 0x00A455D5,
/// 0x00A455EA, 0x00A45608; the 0.5 at 0x00B592B0]
#[test]
fn a_step_needs_a_from_cell_under_9_a_to_cell_under_8_and_half_a_metre() {
    struct Step {
        name: &'static str,
        from_kind: u8,
        to_kind: u8,
        from_height: i16,
        to_height: i16,
        steps: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Step { name: "open and level", from_kind: 0, to_kind: 0, from_height: 0, to_height: 0, steps: true },
        Step { name: "onto a ghost's stamp", from_kind: 0, to_kind: 5, from_height: 0, to_height: 0, steps: true },
        Step { name: "onto a creature's stamp", from_kind: 0, to_kind: 6, from_height: 0, to_height: 0, steps: true },
        Step { name: "onto a shut door", from_kind: 0, to_kind: 7, from_height: 0, to_height: 0, steps: true },
        Step { name: "onto a wall", from_kind: 0, to_kind: 8, from_height: 0, to_height: 0, steps: false },
        Step { name: "onto kind 9", from_kind: 0, to_kind: 9, from_height: 0, to_height: 0, steps: false },
        Step { name: "onto kind 15", from_kind: 0, to_kind: 15, from_height: 0, to_height: 0, steps: false },
        Step { name: "out of a wall", from_kind: 8, to_kind: 0, from_height: 0, to_height: 0, steps: true },
        Step { name: "out of kind 9", from_kind: 9, to_kind: 0, from_height: 0, to_height: 0, steps: false },
        Step { name: "up exactly half a metre", from_kind: 0, to_kind: 0, from_height: 0, to_height: 8, steps: true },
        Step { name: "up a sixteenth more", from_kind: 0, to_kind: 0, from_height: 0, to_height: 9, steps: false },
        Step { name: "down half a metre", from_kind: 0, to_kind: 0, from_height: 8, to_height: 0, steps: true },
        Step { name: "down a sixteenth more", from_kind: 0, to_kind: 0, from_height: 9, to_height: 0, steps: false },
    ];
    for row in rows {
        let mut g = stepped_grid();
        g.set_kind(FROM_CELL.0, FROM_CELL.1, row.from_kind);
        g.set_kind(EAST_CELL.0, EAST_CELL.1, row.to_kind);
        set_height(&mut g, FROM_CELL, row.from_height);
        set_height(&mut g, EAST_CELL, row.to_height);
        assert_eq!(g.can_step(FROM_CELL, EAST_CELL), row.steps, "{}", row.name);
    }
    let g = stepped_grid();
    assert!(!g.can_step((-1, 0), (0, 0)), "from off the grid");
    assert!(
        !g.can_step((0, STEP_SIDE), (0, STEP_SIDE - 1)),
        "from past the last column"
    );
    assert!(!g.can_step((0, 0), (-1, 0)), "onto off the grid");
    let mut g = make(vec![0u8; (STEP_SIDE * STEP_SIDE) as usize], STEP_SIDE);
    g.heights = Arc::new(Vec::new());
    assert!(!g.can_step(FROM_CELL, EAST_CELL), "no heights: an infinite rise");
    assert!(!g.can_step(FROM_CELL, FROM_CELL), "not even onto itself");
}
