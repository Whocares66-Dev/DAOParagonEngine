//! The walk grid's cell of a coordinate, as `Pathfinding::Grid::RowOfPoint` (0x00A49410) and `ColumnOfPoint` (0x00A49440)
//! give it, the index the grid's tests (`CircleClear` 0x00A46FC0, `TriangleClear` 0x00A471E0, `GetCellHeight` 0x00A473A0)
//! take both corners of a box by.

/// The row or column of `v` on a grid whose cells of side `cell` start at `base`, `padding` inside it (Grid +0x38):
/// trunc((v - padding - base) / cell + 0.5) (the double 0.5 at 0x00AE70F8, added at 0x00A49420; `_ftol2_sse` truncates), a
/// negative index taken as 0 (0x00A4942F `SETL`), so a coordinate below the grid's base reads its first row or column, the
/// high corner of a box too (0x00A470C2: a box that ends just below the base still tests the first cells).
pub fn cell_index(v: f32, base: f32, padding: f32, cell: f32) -> i32 {
    // The 0.5 is the double at 0x00AE70F8.
    (((v - padding - base) / cell + 0.5).trunc() as i32).max(0)
}
