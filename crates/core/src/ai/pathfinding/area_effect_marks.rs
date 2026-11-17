//! `CCAreaOfEffectObject`'s marks on the grid.

use crate::ai::pathfinding::grid::WalkGrid;
use crate::math::Vec3;

/// What an area of effect's radius is padded by before it is truncated to the cells it marks: the double 1.0 at 0x00ADE218
/// (`FADD` at 0x007E62F5, [`WalkGrid::mark_area_of_effect`]).
pub const AOE_MARK_PAD: f32 = 1.0;

impl WalkGrid {
    /// An area of effect at a location put on this grid (`CCAreaOfEffectObject::SetLocation` 0x007E60D0,
    /// 0x007E62D7-0x007E63B5): from the cell its centre `at` is in (`ColumnOfPoint` 0x00A49440 and `RowOfPoint` 0x00A49410,
    /// [`Self::point_cell`]) out `reach` cells each way, the radius plus [`AOE_MARK_PAD`] truncated (`_ftol2_sse` at
    /// 0x007E62FF) and one more (0x007E6304). Column by column (the outer loop, 0x007E63AA) and row by row within
    /// (0x007E6395), each cell whose position (`CellPosition` 0x00A49B70, no trace) `holds` (its slot 0x180,
    /// `ContainsPoint`) gets one on its placeable counter (`AddPlaceableCounter` 0x00A490B0) and is kept, a cell off the
    /// grid too (its count changes nothing). One already on the grid is not put on again.
    pub fn mark_area_of_effect(&mut self, owner: u32, at: Vec3, radius: f32, holds: impl Fn(Vec3) -> bool) {
        if self.areas_of_effect.contains_key(&owner) {
            return;
        }
        let (row, column) = self.point_cell(at.xy());
        let reach = (f64::from(radius) + f64::from(AOE_MARK_PAD)) as i32 + 1;
        let mut cells = Vec::new();
        for c in column - reach..=column + reach {
            for r in row - reach..=row + reach {
                if holds(self.cell_position(r, c)) {
                    self.add_counter(r, c);
                    cells.push((r, c));
                }
            }
        }
        self.areas_of_effect.insert(owner, cells);
    }

    /// An area of effect taken out of its area (`CCAreaOfEffectObject::RemoveFromArea` 0x007E5670, 0x007E56BB-0x007E573D):
    /// each cell it kept popped from the back and one taken off its counter (`RemovePlaceableCounter` 0x00A49110).
    /// Nothing for one not on this grid.
    pub fn unmark_area_of_effect(&mut self, owner: u32) {
        for (r, c) in self
            .areas_of_effect
            .remove(&owner)
            .unwrap_or_default()
            .into_iter()
            .rev()
        {
            self.remove_counter(r, c);
        }
    }

    /// Whether an area of effect is on this grid (counted, though it may have held no cell).
    pub fn area_of_effect_marked(&self, owner: u32) -> bool {
        self.areas_of_effect.contains_key(&owner)
    }

    /// The areas of effect on this grid, in no order.
    pub fn areas_of_effect_marked(&self) -> Vec<u32> {
        self.areas_of_effect.keys().copied().collect()
    }

    /// The cells an area of effect counted on this grid, as (row, column), in the order it counted them; none for one not
    /// on it.
    pub fn area_of_effect_cells(&self, owner: u32) -> &[(i32, i32)] {
        self.areas_of_effect.get(&owner).map_or(&[], Vec::as_slice)
    }
}
