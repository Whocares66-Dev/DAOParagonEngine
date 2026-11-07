//! The walk grid's cell index (`Pathfinding::Grid::RowOfPoint` 0x00A49410, `ColumnOfPoint` 0x00A49440), by which the grid's
//! tests take the corners of a box.

use paragon_core::grid_cell::cell_index;

/// `CircleClear` takes both corners of its box through `RowOfPoint` and `ColumnOfPoint`, which answer 0 for a coordinate
/// below the grid's base (0x00A4942F), so the high corner of a box that ends just below the base still names the first row
/// and the low <= high test passes (0x00A470C2): the first cells are tested, and a wall there within a cell blocks. Above the
/// base the index is the coordinate's cell, rounded at half the padding.
#[test]
fn circle_clear_0x00a46fc0_takes_a_high_corner_below_the_base_as_the_first_cell() {
    let (base, cell) = (10.0, 0.5);
    let padding = cell / 2.0;
    assert_eq!(cell_index(base - 0.05, base, padding, cell), 0);
    assert_eq!(cell_index(base - 3.0, base, padding, cell), 0);
    assert_eq!(cell_index(base + 0.3, base, padding, cell), 0);
    assert_eq!(cell_index(base + 0.6, base, padding, cell), 1);
}
