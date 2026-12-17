//! `Pathfinding::World::StampPatch`: a placeable's patch written on and taken off the grid.

use crate::grid::WalkGrid;

use crate::grid::OFF_GRID;
use paragon_math::math::{Quat, Vec2, Vec3};

/// One state's walk-grid patch of a placeable (DAOLib's `navigation::PatchesOf`, a `.pwk`; the host reads the file):
/// its cells (row by row, a byte each, the kind the low four bits) in the placeable's own space, a cell's point base +
/// index * cell + padding.
#[derive(Clone, Debug, Default)]
pub struct WalkPatch {
    pub columns: i32,
    pub rows: i32,
    pub cell: f32,
    pub base: Vec2,
    pub padding: f32,
    pub cells: Vec<u8>,
}

impl WalkPatch {
    /// The cell centre in the placeable's frame, with the same rounding as the area grid.
    fn centre_of(&self, row: i32, column: i32) -> Vec2 {
        crate::grid::cell_xy(row, column, self.cell, self.padding, self.base)
    }

    /// Opposite corners in the patch frame. Coverage grows the cells by half a cell,
    /// while an interaction extends the same centres by a fixed half metre.
    pub fn bounds(&self, margin: f32) -> (Vec2, Vec2) {
        let grow = Vec2::new(margin, margin);
        let last = self.centre_of(self.rows.saturating_sub(1), self.columns.saturating_sub(1));
        (self.centre_of(0, 0) - grow, last + grow)
    }
}

impl WalkGrid {
    /// A placeable's patch stamped in as it enters a state (`Pathfinding::World::StampPatch` 0x00A46CC0, mode 0): the
    /// patch cell's kind written (`SetCellKind` 0x00A49550, the low four bits) where the level's cell is of a kind
    /// under 8 (0x00A46E08), so a cell off the level's grid (9) or a wall is left. The grid keeps kinds alone: no cell
    /// notes the placeable that wrote it.
    pub fn stamp(&mut self, patch: &WalkPatch, at: Vec2, facing: Vec3) {
        for (row, column, kind) in self.footprint(patch, at, facing) {
            if self.kind(row, column) < 8 {
                self.set_kind(row, column, kind);
            }
        }
    }

    /// A placeable's patch taken out as it leaves a state (`Pathfinding::World::StampPatch` 0x00A46CC0, mode 1): a
    /// level cell of kind 8 (0x00A46DE8) or 7 (0x00A46DF5) under any of its cells is made 1 (`PUSH 0x1` at 0x00A46DF9),
    /// whatever the patch holds there.
    pub fn unstamp(&mut self, patch: &WalkPatch, at: Vec2, facing: Vec3) {
        for (row, column, _) in self.footprint(patch, at, facing) {
            if matches!(self.kind(row, column), 7 | 8) {
                self.set_kind(row, column, 1);
            }
        }
    }
}

impl WalkGrid {
    /// The level's cell under each of a placeable's patch's cells, with the patch cell's kind, as
    /// `Pathfinding::World::StampPatch` (0x00A46CC0) and `StampPlaceablePatch` (0x00A46E60) visit them: column by
    /// column (+0x20, the outer loop), row by row within (+0x24), each cell's point (`Grid::CellPosition` 0x00A49B70 on
    /// the patch: the index times the cell plus the padding plus the base; its height the
    /// patch's, which `WalkPatch` has none of, so 0) turned by `Quaternion::FromTo` (0x004EDF80) from `UnitY`
    /// (0x004EDE20) to the facing (`RotateVector` 0x004CB6D0) and moved to the place (`ADDPS` at 0x00A46DB3). A facing
    /// of no length is turned as +x is (`FromTo` makes it unit by [`Vec3::normalized_or_x_axis`]), one opposite +y a
    /// half turn about +z. The patch cell's kind is its `CellKind` (0x00A49070 at 0x00A46E18): 9 where the patch holds
    /// no byte for it.
    pub fn footprint(&self, patch: &WalkPatch, at: Vec2, facing: Vec3) -> Vec<(i32, i32, u8)> {
        // Rotate in 3D before projecting onto the grid. For an upright tree the
        // model's long local Y axis points almost straight up. Taking its yaw
        // first would lay the entire trunk across the path.
        let turn = Quat::from_to(Vec3::Y, facing);
        let mut out = Vec::new();
        for column in 0..patch.columns {
            for row in 0..patch.rows {
                let local = patch.centre_of(row, column).extend(0.0);
                let turned = turn.rotate(local);
                let point = Vec2::new(at.x + turned.x, at.y + turned.y);
                let kind = patch
                    .cells
                    .get((row * patch.columns + column) as usize)
                    .map_or(OFF_GRID, |b| b & 0x0F);
                // The level's cell by RowOfPoint and ColumnOfPoint (0x00A49410, 0x00A49440 at 0x00A46DBD): a point
                // below the base reads row or column 0.
                let (r, c) = self.point_cell(point);
                out.push((r, c, kind));
            }
        }
        out
    }

    /// A patch counted on the grid (`StampPlaceablePatch` 0x00A46E60, mode 0, as a detected trap's `StampTrapPatch`
    /// 0x0074E5E0 calls it): one added to the placeable counter of the grid cell under every cell of the patch's
    /// rectangle, whatever the patch holds there and whatever kind the level's cell is, the patch turned to the facing;
    /// patch cells falling into one grid cell count each (to 3). The kind is not touched.
    pub fn count_patch(&mut self, patch: &WalkPatch, at: Vec2, facing: Vec3) {
        for (row, column, _) in self.footprint(patch, at, facing) {
            self.add_counter(row, column);
        }
    }

    /// A patch's count taken off (`StampPlaceablePatch` 0x00A46E60, mode 1, as `UnstampTrapPatch` 0x0074E640 calls it,
    /// the PUSH 1 at 0x0074E664): one off the counter under every cell of the patch, to the floor of 0. No record says
    /// whether the count is on: a trap that sprang and is then undetected takes it off a second time.
    pub fn uncount_patch(&mut self, patch: &WalkPatch, at: Vec2, facing: Vec3) {
        for (row, column, _) in self.footprint(patch, at, facing) {
            self.remove_counter(row, column);
        }
    }
}
