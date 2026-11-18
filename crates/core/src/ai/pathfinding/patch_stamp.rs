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
