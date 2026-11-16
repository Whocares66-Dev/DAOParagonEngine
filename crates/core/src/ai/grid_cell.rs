//! The walk grid's cell of a coordinate, as `Pathfinding::Grid::RowOfPoint` (0x00A49410) and `ColumnOfPoint` (0x00A49440)
//! give it, the index the grid's tests (`CircleClear` 0x00A46FC0, `TriangleClear` 0x00A471E0, `GetCellHeight` 0x00A473A0)
//! take both corners of a box by.

/// The row or column of `v` on a grid whose cells of side `cell` start at `base`, `padding` inside it (Grid +0x38):
/// trunc((v - padding - base) / cell + 0.5) (the double 0.5 at 0x00AE70F8, added at 0x00A49420; `_ftol2_sse` truncates), a
/// negative index taken as 0 (0x00A4942F `SETL`), so a coordinate below the grid's base reads its first row or column, the
/// high corner of a box too (0x00A470C2: a box that ends just below the base still tests the first cells).
pub fn cell_index(v: f32, base: f32, padding: f32, cell: f32) -> i32 {
    // The x87 stack keeps the steps' results unrounded (FLD float, FSUB padding at 0x00A49417, FSUB base at 0x00A4941A, FDIV
    // cell at 0x00A4941D, FADD the double 0.5 at 0x00A49420; DAOLib Grid.cpp's IndexOf does them in double): done in f64 here.
    let index = ((f64::from(v) - f64::from(padding) - f64::from(base)) / f64::from(cell) + CELL_ROUNDING).trunc();
    // `_ftol2_sse` answers 0x80000000 for a value past the 32-bit range or NaN (the calls at 0x00A49426 and 0x00A49454), which the negative
    // clamp (0x00A4945D-0x00A49463) turns into 0: a huge coordinate reads cell 0, not the last cell.
    // The range is 0 up to 2^31 (`-f64::from(i32::MIN)`), the first value `_ftol2_sse` (0x008E34F0) cannot truncate.
    if (0.0..-f64::from(i32::MIN)).contains(&index) {
        index as i32
    } else {
        0
    }
}

/// The 0.5 added before the truncation: the double at 0x00AE70F8 (`FADD` at 0x00A49420).
const CELL_ROUNDING: f64 = 0.5;

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: the side of a grid's cells, 0.5 m.
    const CELL: f32 = 0.5;
    /// Fixture: the grid's padding, half a cell.
    const PADDING: f32 = 0.25;
    /// Fixture: a coordinate far past the 32-bit range of cells.
    const HUGE: f32 = 1.0e12;
    /// Fixture: a coordinate 10 m from the base, which is cell 20 of 0.5 m.
    const TEN_METRES: f32 = 10.0;
    /// Fixture: the cell of [`TEN_METRES`].
    const TEN_METRES_CELL: i32 = 20;

    #[test]
    fn column_of_point_0x00a49440_a_value_past_the_integer_range_reads_cell_0() {
        assert_eq!(cell_index(HUGE, 0.0, PADDING, CELL), 0);
        assert_eq!(cell_index(f32::INFINITY, 0.0, PADDING, CELL), 0);
        assert_eq!(cell_index(f32::NAN, 0.0, PADDING, CELL), 0);
        assert_eq!(cell_index(TEN_METRES, 0.0, PADDING, CELL), TEN_METRES_CELL);
    }

    /// `CircleClear` takes both corners of its box through `RowOfPoint` and `ColumnOfPoint`, which answer 0 for a coordinate
    /// below the grid's base (0x00A4942F), so the high corner of a box that ends just below the base still names the first row
    /// and the low <= high test passes (0x00A470C2): the first cells are tested, and a wall there within a cell blocks. Above the
    /// base the index is the coordinate's cell, rounded at half the padding.
    #[test]
    fn circle_clear_0x00a46fc0_takes_a_high_corner_below_the_base_as_the_first_cell() {
        let base = 10.0;
        assert_eq!(cell_index(base - 0.05, base, PADDING, CELL), 0);
        assert_eq!(cell_index(base - 3.0, base, PADDING, CELL), 0);
        assert_eq!(cell_index(base + 0.3, base, PADDING, CELL), 0);
        assert_eq!(cell_index(base + 0.6, base, PADDING, CELL), 1);
    }
}
