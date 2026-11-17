//! `Pathfinding::World::StampPatch`: a placeable's patch written on and taken off the grid.

use crate::ai::pathfinding::grid::WalkGrid;
use crate::ai::pathfinding::placeable_patch::WalkPatch;
use crate::math::Vec2;

impl WalkGrid {
    /// A placeable's patch stamped in as it enters a state (`Pathfinding::World::StampPatch` 0x00A46CC0, mode 0): the
    /// patch cell's kind written (`SetCellKind` 0x00A49550, the low four bits) where the level's cell is of a kind under 8
    /// (0x00A46E08), so a cell off the level's grid (9) or a wall is left. The cells a kind of 7 or more is written on
    /// are noted as the placeable's ([`Self::stamper`]).
    pub fn stamp(&mut self, owner: u32, patch: &WalkPatch, at: Vec2, facing: Vec2) {
        for (row, column, kind) in self.footprint(patch, at, facing) {
            if self.kind(row, column) < 8 {
                self.set_kind(row, column, kind);
                if kind >= 7 {
                    self.stampers.insert((row, column), owner);
                }
            }
        }
    }

    /// The placeable whose patch stamped a cell (its door's, a chest's), none for a cell of the level's own.
    pub fn stamper(&self, row: i32, column: i32) -> Option<u32> {
        self.stampers.get(&(row, column)).copied()
    }

    /// A placeable's patch taken out as it leaves a state (`Pathfinding::World::StampPatch` 0x00A46CC0, mode 1): a level
    /// cell of kind 8 (0x00A46DE8) or 7 (0x00A46DF5) under any of its cells is made 1 (`PUSH 0x1` at 0x00A46DF9), whatever
    /// the patch holds there.
    pub fn unstamp(&mut self, owner: u32, patch: &WalkPatch, at: Vec2, facing: Vec2) {
        for (row, column, _) in self.footprint(patch, at, facing) {
            if matches!(self.kind(row, column), 7 | 8) {
                self.set_kind(row, column, 1);
            }
            if self.stampers.get(&(row, column)) == Some(&owner) {
                self.stampers.remove(&(row, column));
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ai::movement::path_search::Mover;
    use crate::ai::pathfinding::grid::KIND_DOOR;
    use crate::ai::pathfinding::grid::KIND_WALL;
    use crate::ai::pathfinding::grid::OFF_GRID;
    use crate::ai::pathfinding::tests_support::make;
    use crate::ai::pathfinding::tests_support::one_cell_patch;

    /// WalkLine's radius is the controller's +4, the stamp radius max(0.6 x PersonalSpace, 0.1) (0x00A62730).
    #[test]
    fn the_walk_lines_radius_is_the_stamp_radius() {
        let m = |size: f32| Mover {
            size,
            class: 0,
            budget: None,
        };
        assert!((m(0.5).stamp_radius() - 0.3).abs() < 1e-6);
        assert!((m(0.0).stamp_radius() - 0.1).abs() < 1e-6);
    }

    /// Fixture: the StampPatch tests' grid side, 10 cells of 0.5 m.
    const PATCH_SIDE: i32 = 10;
    /// Fixture: a place whose patch cell (row r, column c) lies over level cell (4 + r, 4 + c) unturned.
    const PATCH_AT: Vec2 = Vec2::new(2.0, 2.0);
    /// Fixture: a place far below the grid's base, every patch cell over level cell (0, 0).
    const PATCH_BELOW: Vec2 = Vec2::new(-5.0, -5.0);
    /// Fixture: a stamping placeable.
    const PATCH_OWNER: u32 = 1;

    /// A patch of 0.5 m cells, padded a quarter, from the origin, its bytes row by row.
    fn stamp_patch(columns: i32, rows: i32, cells: Vec<u8>) -> WalkPatch {
        WalkPatch {
            columns,
            rows,
            cells,
            ..one_cell_patch()
        }
    }

    /// An open level grid with the bytes given at row 4, from column 4.
    fn patch_level(row_four: &[u8]) -> WalkGrid {
        let mut bytes = vec![0u8; (PATCH_SIDE * PATCH_SIDE) as usize];
        for (i, b) in row_four.iter().enumerate() {
            bytes[(4 * PATCH_SIDE + 4) as usize + i] = *b;
        }
        make(bytes, PATCH_SIDE)
    }

    /// 0x00A46CFA-0x00A46D08: a level grid of no columns or rows takes nothing, in either mode.
    #[test]
    fn stamp_patch_0x00a46cc0_an_empty_grid_takes_nothing() {
        let patch = stamp_patch(1, 1, vec![KIND_WALL]);
        let mut g = make(Vec::new(), 0);
        g.stamp(PATCH_OWNER, &patch, Vec2::ZERO, Vec2::Y);
        g.unstamp(PATCH_OWNER, &patch, Vec2::ZERO, Vec2::Y);
        assert!(g.same_bytes(&make(Vec::new(), 0)));
    }

    /// Each patch cell's point (CellPosition 0x00A49B70: index x cell + padding + base) moved to the place, its level
    /// cell by RowOfPoint/ColumnOfPoint: patch column c over level column 4 + c, patch row r over level row 4 + r.
    #[test]
    fn stamp_patch_0x00a46cc0_puts_each_patch_cell_over_its_level_cell() {
        let mut g = patch_level(&[]);
        g.stamp(PATCH_OWNER, &stamp_patch(2, 2, vec![1, 2, 3, 4]), PATCH_AT, Vec2::Y);
        assert_eq!([g.kind(4, 4), g.kind(4, 5), g.kind(5, 4), g.kind(5, 5)], [1, 2, 3, 4]);
        assert_eq!(g.kind(3, 4), 0);
        assert_eq!(g.kind(4, 6), 0);
    }

    /// Column by column, row by row within (+0x20 outer, +0x24 inner), and a point below the base read as row and
    /// column 0 (0x00A49410, 0x00A49440): every patch cell lands on (0, 0) and the last visited writes last.
    #[test]
    fn stamp_patch_0x00a46cc0_visits_columns_outer_rows_inner_and_clamps_below_the_base() {
        let mut g = patch_level(&[]);
        g.stamp(PATCH_OWNER, &stamp_patch(2, 1, vec![2, 3]), PATCH_BELOW, Vec2::Y);
        assert_eq!(g.kind(0, 0), 3, "column 1 is written after column 0");
        let mut g = patch_level(&[]);
        g.stamp(PATCH_OWNER, &stamp_patch(1, 2, vec![3, 2]), PATCH_BELOW, Vec2::Y);
        assert_eq!(g.kind(0, 0), 2, "row 1 is written after row 0");
        // The first wall written stops the rest: (row 1, column 0), a 9, is visited before (row 0, column 1), an 8,
        // column by column; row by row the 8 would come first.
        let mut g = patch_level(&[]);
        g.stamp(
            PATCH_OWNER,
            &stamp_patch(2, 2, vec![1, KIND_WALL, OFF_GRID, 2]),
            PATCH_BELOW,
            Vec2::Y,
        );
        assert_eq!(g.kind(0, 0), OFF_GRID);
    }

    /// FromTo (0x004EDF80) from +y to the facing, then RotateVector (0x004CB6D0): +x takes the patch's local (x, y) to
    /// (y, -x); -y is the half turn about +z.
    #[test]
    fn stamp_patch_0x00a46cc0_turns_the_patch_from_plus_y_to_the_facing() {
        let patch = stamp_patch(2, 1, vec![2, 3]);
        // (0.25, 0.25) and (0.75, 0.25) turned to +x are (0.25, -0.25) and (0.25, -0.75): from (2, 2), cells (3, 4), (2, 4).
        let mut g = patch_level(&[]);
        g.stamp(PATCH_OWNER, &patch, PATCH_AT, Vec2::X);
        assert_eq!([g.kind(3, 4), g.kind(2, 4)], [2, 3]);
        assert_eq!([g.kind(4, 4), g.kind(4, 5)], [0, 0]);
        // A half turn: (-0.25, -0.25) and (-0.75, -0.25), cells (3, 3) and (3, 2).
        let mut g = patch_level(&[]);
        g.stamp(PATCH_OWNER, &patch, PATCH_AT, -Vec2::Y);
        assert_eq!([g.kind(3, 3), g.kind(3, 2)], [2, 3]);
        // The facing's length does not matter.
        let mut g = patch_level(&[]);
        g.stamp(PATCH_OWNER, &patch, PATCH_AT, Vec2::X * 3.0);
        assert_eq!([g.kind(3, 4), g.kind(2, 4)], [2, 3]);
    }

    /// FromTo makes a facing of no length unit as +x (`Vector3::normalized_or_x_axis`): the patch turned as for +x, not
    /// left as it is.
    #[test]
    fn stamp_patch_0x00a46cc0_a_zero_facing_turns_as_plus_x() {
        let patch = stamp_patch(2, 1, vec![2, 3]);
        let mut zero = patch_level(&[]);
        zero.stamp(PATCH_OWNER, &patch, PATCH_AT, Vec2::ZERO);
        let mut x = patch_level(&[]);
        x.stamp(PATCH_OWNER, &patch, PATCH_AT, Vec2::X);
        assert!(zero.same_bytes(&x));
        assert_eq!([zero.kind(3, 4), zero.kind(2, 4)], [2, 3]);
        assert_eq!(zero.kind(4, 4), 0);
    }

    /// Mode 0 (0x00A46DFD-0x00A46E22): a level cell of kind under 8 takes the patch cell's low four bits (SetCellKind
    /// 0x00A49550 keeps the level byte's high four); one of 8 or more is left.
    #[test]
    fn stamp_patch_0x00a46cc0_mode_0_writes_the_patch_kind_under_8_only() {
        let high = 0xC0;
        let mut g = patch_level(&[high | KIND_DOOR, high | KIND_WALL, high | 0x0F, high]);
        g.stamp(
            PATCH_OWNER,
            &stamp_patch(4, 1, vec![2, 3, 4, 0x10 | 5]),
            PATCH_AT,
            Vec2::Y,
        );
        let want = patch_level(&[high | 2, high | KIND_WALL, high | 0x0F, high | 5]);
        assert!(g.same_bytes(&want));
    }

    /// Mode 0 takes the patch cells one after another: a kind of 8 written by one is not written over by a later one
    /// on the same level cell.
    #[test]
    fn stamp_patch_0x00a46cc0_mode_0_a_wall_written_stops_later_cells() {
        let mut g = patch_level(&[]);
        g.stamp(
            PATCH_OWNER,
            &stamp_patch(2, 1, vec![KIND_WALL, 3]),
            PATCH_BELOW,
            Vec2::Y,
        );
        assert_eq!(g.kind(0, 0), KIND_WALL);
    }

    /// Mode 1 (0x00A46DDF-0x00A46DF9): a level cell of kind 8 or 7 is made 1, its high four bits kept, whatever the
    /// patch holds; any other kind is left.
    #[test]
    fn stamp_patch_0x00a46cc0_mode_1_opens_7_and_8_to_1() {
        let high = 0x40;
        let mut g = patch_level(&[high | KIND_DOOR, high | KIND_WALL, high | 6, OFF_GRID, high | 0x0F]);
        g.unstamp(PATCH_OWNER, &stamp_patch(5, 1, vec![KIND_WALL; 5]), PATCH_AT, Vec2::Y);
        let want = patch_level(&[high | 1, high | 1, high | 6, OFF_GRID, high | 0x0F]);
        assert!(g.same_bytes(&want));
    }

    /// The patch's CellKind (0x00A49070 at 0x00A46E18): a patch with no cell bytes (`TEST ESI, ESI` at 0x00A49074) reads
    /// 9 for every cell, which mode 0 writes.
    #[test]
    fn stamp_patch_0x00a46cc0_a_patch_cell_with_no_byte_reads_9() {
        let mut g = patch_level(&[]);
        g.stamp(PATCH_OWNER, &stamp_patch(2, 1, Vec::new()), PATCH_AT, Vec2::Y);
        assert_eq!([g.kind(4, 4), g.kind(4, 5)], [OFF_GRID, OFF_GRID]);
        assert_eq!(g.kind(4, 6), 0);
    }
}
