//! `Pathfinding::Grid`: the walk grid's data ([`WalkGrid`]) and its cell reads and writes.

use crate::ai::pathfinding::map_abstraction::GridLevel;
use crate::ai::pathfinding::placeable_patch::PlaceableStamp;
use crate::ai::pathfinding::stopwatch::Clock;
use crate::math::Vec2;
use crate::math::Vec3;
use std::collections::HashMap;
use std::sync::Arc;

/// A cell with no light subset: `Pathfinding::Grid::GetLightSubset` (0x00A49010) answers -1 for an entry of 0xFF, in the
/// 16-bit list as in the 8-bit one (the word compared with 0xFF at 0x00A49056).
const NO_LIGHT_SUBSET: u16 = 0xFF;

/// A cell's kind off the grid, as the engine answers it (0x00A49070).
pub(super) const OFF_GRID: u8 = 9;

/// A door's cell kind, the one the fine search bars a path on (`MapSearchEnvironment::IsDoorCell` 0x00A45570: `CMP AL, 0x7`
/// at 0x00A4558A).
pub(super) const KIND_DOOR: u8 = 7;

/// The first wall kind: no step is taken onto a cell of this kind or above (`Grid::CanStep` 0x00A455C0: `CMP AL, 0x8` at
/// 0x00A455EA).
pub(super) const KIND_WALL: u8 = 8;

/// The height step between cells above which no walk crosses, in metres (0x00B59324, 0x00B592B0,
/// 0x00B59314).
pub(super) const STEP_HEIGHT: f32 = 0.5;

/// `Pathfinding::Grid::s_infinityCellHeight` (0x00C4C0D0, loaded at 0x00A49325): +infinity, as its sibling
/// `s_infinityClear` (0x00C4C0C0) is taken; `CellHeightDifference`'s answer for a cell off the grid or a grid with no
/// heights, which no step height is at least.
const INFINITY_CELL_HEIGHT: f32 = f32::INFINITY;

/// A level's walk grid as its `.arl` holds it (DAOLib's `navigation::GridOf`; the host reads the file and hands this
/// over once, [`WalkGrid::new`]): cells row by row.
#[derive(Clone, Debug, Default)]
pub struct Grid {
    pub columns: i32,
    pub rows: i32,
    pub cell_size: f32,
    /// Cell (0, 0)'s corner in the level's space.
    pub base: Vec2,
    /// The z of the grid's base point (field 0xC12's third float, the engine's grid +0x8, the load 0x00A48900 at
    /// 0x00A48B22): not the floor's, but what `CellPosition` (0x00A49B70) answers off the grid.
    pub base_z: f32,
    /// A byte a cell: its kind the low four bits.
    pub cells: Vec<u8>,
    /// A height a cell, in `height_unit` metres above z = 0.
    pub heights: Vec<i16>,
    pub height_unit: f32,
    /// AreaGridClearance as written, 0 where the file has none: the engine's grid +0x34 (the load 0x00A48900 at
    /// 0x00A48AC9), the climb WalkLine (0x00685920) allows a segment.
    pub clearance: f32,
    /// AreaGridCellPadding: a cell's point from its corner, across and up; half a cell where the file has none.
    pub padding: f32,
    /// AreaGridSoundData, a byte a cell (-1 at the edges): the low nibble the footstep surface's row, the high the
    /// vegetation's.
    pub sounds: Vec<i8>,
    /// A cell's light subset, one a cell (`Pathfinding::Grid::GetLightSubset` 0x00A49010); empty where the file has none.
    pub light_subsets: Vec<u16>,
    /// The pathfinder's coarse levels: the first, and the second where the file has one.
    pub levels: Vec<GridLevel>,
}

#[derive(Clone, Debug)]
pub struct WalkGrid {
    pub columns: i32,
    pub rows: i32,
    pub cell: f32,
    /// The grid's padding (Grid +0x38, subtracted by `RowOfPoint` and `ColumnOfPoint`, 0x00A49446).
    pub(super) padding: f32,
    /// The corner of cell (row 0, column 0), in the level's space (x, y).
    pub base: Vec2,
    /// The base point's z (Grid +0x8, [`Grid::base_z`]).
    pub(super) base_z: f32,
    pub(super) bytes: Vec<u8>,
    /// AreaGridSoundData, a byte a cell: the footstep surface (low nibble) and the vegetation (high).
    pub(super) sounds: Arc<Vec<i8>>,
    /// The layout's light subset of each cell ([`NO_LIGHT_SUBSET`] for none; the 8-bit list, else the 16-bit one,
    /// daolib-sys `Grid::light_subsets`), which the renderer dims a figure's sun by (lights::manager). Empty where
    /// the file has neither.
    pub(super) light_subsets: Arc<Vec<u16>>,
    pub(super) heights: Arc<Vec<i16>>,
    pub(super) height_unit: f32,
    /// AreaGridClearance as written (the engine's grid +0x34): the most RequestPath's physics line climbs
    /// ([`Scene::walk_line`]).
    pub clearance: f32,
    /// The pathfinder's coarse levels, for matching the engine's searches.
    pub levels: Arc<Vec<GridLevel>>,
    /// The placeable whose patch last wrote each cell it stamped (a state's kind 7 or 8).
    pub(super) stampers: HashMap<(i32, i32), u32>,
    /// Each placeable's patch on this grid, by its object: what it was stamped with. Kept with the cells it wrote, so a grid
    /// read again (an area entered or returned to, a save loaded into the area shown) starts with none, as the engine's
    /// new area does: each active placeable stamps its state's patch as it is put into the area (0x00750B10, CCPlaceable's
    /// slot 63, calls 0x0074DBA0(+0x658, 0) after SetLocation when active; DAOLib dev/PLACEABLES.md:110, :201), and a record
    /// kept beside the grid instead
    /// (issues #213, #248) took the new grid for stamped already and left the doors out of it.
    pub(super) placeables: HashMap<u32, PlaceableStamp>,
    /// The traps whose detected flag this grid has applied (`CCPlaceable::ForScript_SetTrapDetected` 0x0074FBD0 acts on a
    /// change of +0x5EC alone, 0x0074FBDC): the flag's last value as the grid saw it, by its object, none for 0, so a set
    /// and a clear each count once. What was counted is not kept: the removal reads the placeable as it is then (0x0074E640).
    pub(super) trap_detected: HashMap<u32, i32>,
    /// The cells each area of effect at a location counted into the placeable counter, by its object, as (row, column):
    /// the area of effect's own vector of cells (+0x4E0, pushed at 0x007E6390 as row << 16 | column), kept with the cells
    /// it counted so a grid read again starts with none ([`Self::mark_area_of_effect`]).
    pub(super) areas_of_effect: HashMap<u32, Vec<(i32, i32)>>,
    /// The creatures' stamps in the bytes (kinds 5 and 6, the crowding ring) and the record each is lifted by: see
    /// the `stamps` module, the one place they are written.
    pub(super) creatures: crate::ai::pathfinding::stamps::Creatures,
    /// The clock the searches' stopwatches read ([`WalkGrid::with_clock`]).
    pub(super) clock: Clock,
}

impl WalkGrid {
    /// The grid of a level's layout (`<level>.arl`) as the host read it, with nothing stamped and a clock that stands still.
    pub fn new(grid: Grid) -> Self {
        Self {
            columns: grid.columns,
            rows: grid.rows,
            cell: grid.cell_size,
            padding: grid.padding,
            base: grid.base,
            base_z: grid.base_z,
            bytes: grid.cells,
            sounds: Arc::new(grid.sounds),
            light_subsets: Arc::new(grid.light_subsets),
            heights: Arc::new(grid.heights),
            height_unit: grid.height_unit,
            clearance: grid.clearance,
            levels: Arc::new(grid.levels),
            stampers: HashMap::new(),
            placeables: HashMap::new(),
            trap_detected: Default::default(),
            areas_of_effect: HashMap::new(),
            creatures: crate::ai::pathfinding::stamps::Creatures::default(),
            clock: Clock::default(),
        }
    }

    /// The grid with the host's clock for its searches' stopwatches ([`Mover::budget`]).
    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.clock = clock;
        self
    }

    pub(super) fn index(&self, row: i32, column: i32) -> Option<usize> {
        (row >= 0 && column >= 0 && row < self.rows && column < self.columns)
            .then(|| (row * self.columns + column) as usize)
    }

    /// The sound byte of the cell a point is in (`CellSoundData` 0x00A49290: the low nibble the footstep surface, the high
    /// the vegetation), as the grid holds it: a -1 cell reads 0xFF, surface 15 (carpet) and vegetation 15, not 0. 0 off the
    /// grid and where the area has none. The cell is the one `Pathfinding::World::GetCellData` (0x00A46870) reads its sound
    /// out parameter from: `RowOfPoint` and `ColumnOfPoint` ([`Self::point_cell`], CALLs at 0x00A4689C and 0x00A468A6), so
    /// a point below the grid's base reads its first row or column. A grid of no columns or rows has no cell (0x00A4688B,
    /// 0x00A46891) and its out parameter is left as the caller set it, 0 (`CCCreature::UpdateSoundEmitters` 0x006AA5D9).
    pub fn sound_byte(&self, p: Vec2) -> u8 {
        let (row, column) = self.point_cell(p);
        self.index(row, column)
            .and_then(|i| self.sounds.get(i).copied())
            .map_or(0, |b| b as u8)
    }

    /// The light subset of the cell a point is in (0x00A49010, which turns 255 into -1, in the 8-bit list and the
    /// 16-bit one alike): none off the grid, for 255, or where the file has no subsets. The engine also takes a list coarser than the grid by a power of
    /// two (0x00A48FB0); every file's has one a cell, the only form read here. The cell is the one
    /// `Pathfinding::World::GetCellData` (0x00A46870) reads its light subset out parameter from: `RowOfPoint` and
    /// `ColumnOfPoint` ([`Self::point_cell`], CALLs at 0x00A4689C and 0x00A468A6), so a point below the grid's base reads
    /// its first row or column; a grid of no columns or rows has no cell (0x00A4688B, 0x00A46891), none.
    pub fn light_subset(&self, p: Vec2) -> Option<usize> {
        let (row, column) = self.point_cell(p);
        if self.light_subsets.len() != (self.rows.max(0) * self.columns.max(0)) as usize {
            return None;
        }
        self.index(row, column)
            .and_then(|i| self.light_subsets.get(i).copied())
            .filter(|s| *s != NO_LIGHT_SUBSET)
            .map(usize::from)
    }

    /// Whether two grids hold the same cells (kinds, counters, the crowding ring): for tests that a stamp lifted is back.
    pub fn same_bytes(&self, other: &WalkGrid) -> bool {
        self.bytes == other.bytes
    }

    /// `Pathfinding::Grid::CellKind` (0x00A49070): a cell's kind, its byte's low four bits (`AND AL, 0xf` at 0x00A4909F),
    /// row-major with the columns the stride (`IMUL` at 0x00A49097). [`OFF_GRID`], 9, for a cell off the grid (a row or
    /// column below 0 or at the count or past it, 0x00A4907F-0x00A49095) and on a grid that holds no cells (its array null,
    /// 0x00A49074).
    pub fn kind(&self, row: i32, column: i32) -> u8 {
        self.index(row, column)
            .and_then(|i| self.bytes.get(i))
            .map_or(OFF_GRID, |b| b & 0x0F)
    }

    /// A cell's placeable counter, bits 4 and 5 (`Pathfinding::Grid::CellCounter` 0x00A49160: `SHR EAX, 0x4; AND EAX, 0x3`
    /// at 0x00A49190): 0 off the grid (0x00A4916F-0x00A49185) and on a grid holding no cells (its array null, 0x00A49166).
    pub(super) fn placeable_counter(&self, row: i32, column: i32) -> u8 {
        self.index(row, column)
            .and_then(|i| self.bytes.get(i))
            .map_or(0, |b| (b >> 4) & 3)
    }

    /// A cell's crowding counter, bits 6 and 7, 0 to 3, as the host's debugging shows it: 0 off the grid.
    pub fn ring_of(&self, row: i32, column: i32) -> u8 {
        self.index(row, column)
            .and_then(|i| self.bytes.get(i))
            .map_or(0, |b| b >> 6)
    }

    /// `Pathfinding::Grid::CellRingCounter` (0x00A49240): whether a cell's crowding counter, bits 6 and 7, is set, as 0
    /// or 1. A counter over 1 answers 1 (`AND CL, 0xc0; CMP CL, 0x40; JBE` at 0x00A49271, `MOV EAX, 0x1` at 0x00A4927A),
    /// a counter of 0 or 1 itself (`SHR EAX, 0x6` at 0x00A49286), so the costs that weigh it (`Cost` 0x00A45AA0) add one
    /// weight for any count. 0 off the grid (0x00A4924F-0x00A49265) and on a grid holding no cells (its array null,
    /// 0x00A49246).
    pub(super) fn crowd_counter(&self, row: i32, column: i32) -> u8 {
        u8::from(self.ring_of(row, column) != 0)
    }

    /// Open ground in the plain sense (kind under 7: a creature's stamp, 5 and 6, is not a wall): for what is not the engine's own test, the
    /// overlay, the camera's stop and a first look for ground; a path, an end or a ring place asks
    /// [`WalkGrid::search`], [`WalkGrid::is_free`] and the rest instead.
    pub fn walkable(&self, row: i32, column: i32) -> bool {
        // A creature's stamp (5 and 6) is not ground the level lacks.
        self.kind(row, column) < 7
    }

    /// A cell's height in metres (`Grid::CellHeight` 0x00A492D0): 0 off the grid (0x00A492E6-0x00A492F9) or where the
    /// grid has no heights (0x00A492DD).
    pub fn height(&self, row: i32, column: i32) -> f32 {
        self.index(row, column)
            .and_then(|i| self.heights.get(i))
            .map_or(0.0, |&h| f32::from(h) * self.height_unit)
    }

    /// The height difference of two cells, both (row, column), in metres (`Grid::CellHeightDifference` 0x00A49320): the
    /// absolute difference of their stored heights, taken in whole units (0x00A49381-0x00A49386) and then scaled
    /// (0x00A49391). [`INFINITY_CELL_HEIGHT`] where the grid has no heights (0x00A4932E) or either cell is off the grid
    /// (0x00A4933B-0x00A49367), so that a caller's compare with 0.5 fails (`CanStep` 0x00A45608, the NaN-or-greater
    /// branch of the x87 test; `CanWalkStraight` 0x00A4BB80).
    pub fn height_difference(&self, from: (i32, i32), to: (i32, i32)) -> f32 {
        let stored = |(row, column): (i32, i32)| self.index(row, column).and_then(|i| self.heights.get(i)).copied();
        match (stored(from), stored(to)) {
            (Some(a), Some(b)) => (i32::from(a) - i32::from(b)).abs() as f32 * self.height_unit,
            _ => INFINITY_CELL_HEIGHT,
        }
    }

    /// The cell a point of the level (x, y) is in, as (row, column).
    pub fn cell_of(&self, p: Vec2) -> (i32, i32) {
        let local = p - self.base;
        (
            (local.y / self.cell).floor() as i32,
            (local.x / self.cell).floor() as i32,
        )
    }

    /// The cell a point is in as `Grid::RowOfPoint` (0x00A49410) and `ColumnOfPoint` (0x00A49440) give it
    /// ([`crate::ai::grid_cell::cell_index`], the grid's padding): a point below the grid's base reads its first
    /// row or column.
    pub fn point_cell(&self, p: Vec2) -> (i32, i32) {
        // The grid's own padding, subtracted at 0x00A49446 (the 0.5 the index adds is the double at 0x00AE70F8).
        let padding = self.padding;
        let to_cell = |v: f32, base: f32| crate::ai::grid_cell::cell_index(v, base, padding, self.cell);
        (to_cell(p.y, self.base.y), to_cell(p.x, self.base.x))
    }

    /// `Pathfinding::World::GetCellHeight` (0x00A473A0): the height of the cell a point is in, by `RowOfPoint` and
    /// `ColumnOfPoint` ([`Self::point_cell`]) and `CellHeight` ([`Self::height`]); 0 for a grid with no rows or columns
    /// (0x00A473BB, 0x00A473C1).
    pub fn cell_height(&self, p: Vec2) -> f32 {
        let (row, column) = self.point_cell(p);
        self.height(row, column)
    }

    /// A cell's middle on the ground, in the level's space.
    pub fn centre(&self, row: i32, column: i32) -> Vec3 {
        let p = self.base + Vec2::new(column as f32 + 0.5, row as f32 + 0.5) * self.cell;
        p.extend(self.height(row, column))
    }

    /// A cell's middle as IsFree takes it (`Pathfinding::Grid::CellPosition` 0x00A49B70, no trace): the index times the
    /// cell (+0x30) plus the grid's padding (+0x38) plus the base (0x00A49BA9-0x00A49BC2, on the x87 stack, rounded once
    /// to a float); off the grid the base corner, the function returning early with it (0x00A49B90-0x00A49BA3).
    pub(super) fn centre_of(&self, row: i32, column: i32) -> Vec2 {
        if self.index(row, column).is_none() {
            return self.base;
        }
        let at = |i: i32, base: f32| {
            (f64::from(i) * f64::from(self.cell) + f64::from(self.padding) + f64::from(base)) as f32
        };
        Vec2::new(at(column, self.base.x), at(row, self.base.y))
    }

    /// `Pathfinding::Grid::CellPosition` (0x00A49B70) with no trace (`useTrace` 0): the cell's middle as
    /// [`WalkGrid::centre_of`] takes it, at the cell's height (`CellHeight` 0x00A492D0, 0x00A49BC9). Off the grid the
    /// answer is the grid's base point as copied in first (0x00A49B76-0x00A49B8D), its z the base's own (+0x8), not a
    /// height. Every caller passes `useTrace` 0, so `TraceGround` (0x00A49890, 0x00A49BE1) is never reached.
    pub fn cell_position(&self, row: i32, column: i32) -> Vec3 {
        if self.index(row, column).is_none() {
            return self.base.extend(self.base_z);
        }
        self.centre_of(row, column).extend(self.height(row, column))
    }

    /// The ground's height at a point: its cell's.
    pub fn ground(&self, p: Vec2) -> f32 {
        let (row, column) = self.cell_of(p);
        self.height(row, column)
    }

    /// Sets a cell's kind, the low four bits of its byte, keeping the high four; nothing off the grid.
    pub fn set_kind(&mut self, row: i32, column: i32, kind: u8) {
        if let Some(i) = self.index(row, column) {
            self.bytes[i] = (self.bytes[i] & 0xF0) | (kind & 0x0F);
        }
    }

    /// Adds 1 to a cell's placeable counter, to 3 at most (`Grid::AddPlaceableCounter` 0x00A490B0): bits 4-5 alone
    /// (`AND AL, 0x30` and the `XOR` back at 0x00A490F8), the kind and the ring untouched; nothing off the grid
    /// (0x00A490BD-0x00A490D3) or on a grid holding no cells (its array null, 0x00A490B4).
    pub(super) fn add_counter(&mut self, row: i32, column: i32) {
        if let Some(b) = self.index(row, column).and_then(|i| self.bytes.get_mut(i)) {
            let n = ((*b >> 4) & 3).saturating_add(1).min(3);
            *b = (*b & !0x30) | (n << 4);
        }
    }

    /// Takes 1 off a cell's placeable counter, to 0 at least (`Grid::RemovePlaceableCounter` 0x00A49110): bits 4-5 alone
    /// (`AND AL, 0x30` and the `XOR` back at 0x00A49155), the kind and the ring untouched; nothing off the grid
    /// (0x00A4911D-0x00A49133) or on a grid holding no cells (its array null, 0x00A49114).
    pub(super) fn remove_counter(&mut self, row: i32, column: i32) {
        if let Some(b) = self.index(row, column).and_then(|i| self.bytes.get_mut(i)) {
            let n = ((*b >> 4) & 3).saturating_sub(1);
            *b = (*b & !0x30) | (n << 4);
        }
    }

    /// A cell's placeable counter (bits 4-5), 0 off the grid.
    pub fn placeable_count(&self, row: i32, column: i32) -> u8 {
        self.placeable_counter(row, column)
    }

    pub fn walkable_count(&self) -> usize {
        self.bytes.iter().filter(|b| (*b & 0x0F) < 5).count()
    }

    /// `Pathfinding::Grid::CanStep` (0x00A455C0): a step from one cell onto another, both (row, column). The from cell's kind
    /// is under 9 (on the grid, 0x00A455D5), the to cell's under 8 (no wall, 0x00A455EA), and their height difference
    /// (`CellHeightDifference` 0x00A49320) at most [`STEP_HEIGHT`] (0x00A455FD-0x00A45608: the x87 test passes on less or
    /// equal, fails on greater or unordered, so a grid without heights, whose difference is infinite, allows no step).
    pub fn can_step(&self, from: (i32, i32), to: (i32, i32)) -> bool {
        self.kind(from.0, from.1) < OFF_GRID
            && self.kind(to.0, to.1) < KIND_WALL
            && self.height_difference(from, to) <= STEP_HEIGHT
    }

    /// `Pathfinding::Grid::CanStepCoarse` (0x00A49BF0): a step the coarse level's flood takes, both cells (row, column).
    /// Both kinds under 9 (0x00A49C05, 0x00A49C1A; off the grid is 9) and their height difference
    /// (`CellHeightDifference` 0x00A49320) at most [`STEP_HEIGHT`] (the float at 0x00B59314; `TEST AH, 0x41` / `JP` at
    /// 0x00A49C35 passes on less or equal and fails on greater or unordered, so a grid without heights allows none).
    pub fn can_step_coarse(&self, from: (i32, i32), to: (i32, i32)) -> bool {
        self.kind(from.0, from.1) < OFF_GRID
            && self.kind(to.0, to.1) < OFF_GRID
            && self.height_difference(from, to) <= STEP_HEIGHT
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ai::movement::path_search::Mover;
    use crate::ai::pathfinding::tests_support::EAST_CELL;
    use crate::ai::pathfinding::tests_support::FROM_CELL;
    use crate::ai::pathfinding::tests_support::OTHER_TRAP;
    use crate::ai::pathfinding::tests_support::STEP_SIDE;
    use crate::ai::pathfinding::tests_support::TRAP;
    use crate::ai::pathfinding::tests_support::TRAP_AT;
    use crate::ai::pathfinding::tests_support::TRAP_CELL;
    use crate::ai::pathfinding::tests_support::TRAP_GRID_CELLS;
    use crate::ai::pathfinding::tests_support::TRAP_GRID_COLUMNS;
    use crate::ai::pathfinding::tests_support::WIDE_PADDING;
    use crate::ai::pathfinding::tests_support::counted;
    use crate::ai::pathfinding::tests_support::heighted;
    use crate::ai::pathfinding::tests_support::make;
    use crate::ai::pathfinding::tests_support::one_cell_patch;
    use crate::ai::pathfinding::tests_support::placed;
    use crate::ai::pathfinding::tests_support::placed_counted;
    use crate::ai::pathfinding::tests_support::plain_ring;
    use crate::ai::pathfinding::tests_support::set_height;
    use crate::ai::pathfinding::tests_support::spot_of;
    use crate::ai::pathfinding::tests_support::stepped_grid;

    /// Fixture: an x that is cell 1 at the test padding and cell 0 at [`WIDE_PADDING`].
    const EDGE_X: f32 = 0.6;

    /// `CellKind` (0x00A49070): the kind is the byte's low four bits; the counters and the ring above never show.
    #[test]
    fn cell_kind_0x00a49070_answers_the_low_four_bits() {
        let g = make(vec![0xF3, 0x10, 0x27, 0xC8], 2);
        assert_eq!([g.kind(0, 0), g.kind(0, 1), g.kind(1, 0), g.kind(1, 1)], [3, 0, 7, 8]);
    }

    /// `CellKind` (0x00A49070): cell (row, column) is byte row * columns + column, the columns the stride.
    #[test]
    fn cell_kind_0x00a49070_reads_row_major_by_the_columns() {
        let g = counted(2, 3);
        assert_eq!([g.kind(0, 2), g.kind(1, 0), g.kind(1, 2)], [2, 3, 5]);
        let g = counted(3, 2);
        assert_eq!([g.kind(0, 1), g.kind(1, 0), g.kind(2, 1)], [1, 2, 5]);
    }

    /// `CellKind` (0x00A49070): a row below 0 is off the grid.
    #[test]
    fn cell_kind_0x00a49070_row_below_zero_is_off_grid() {
        let g = counted(3, 4);
        assert_eq!(g.kind(-1, 1), OFF_GRID);
        assert_eq!(g.kind(0, 1), 1);
    }

    /// `CellKind` (0x00A49070): a column below 0 is off the grid, not the last cell of the row before.
    #[test]
    fn cell_kind_0x00a49070_column_below_zero_is_off_grid() {
        let g = counted(3, 4);
        assert_eq!(g.kind(1, -1), OFF_GRID);
        assert_eq!(g.kind(1, 0), 4);
    }

    /// `CellKind` (0x00A49070): a row at the row count or past it is off the grid; the last row reads its byte.
    #[test]
    fn cell_kind_0x00a49070_row_at_count_is_off_grid() {
        let g = counted(3, 4);
        assert_eq!(g.kind(2, 2), 10);
        assert_eq!([g.kind(3, 0), g.kind(4, 0)], [OFF_GRID, OFF_GRID]);
    }

    /// `CellKind` (0x00A49070): a column at the column count or past it is off the grid, not the next row's first cell;
    /// the last column reads its byte.
    #[test]
    fn cell_kind_0x00a49070_column_at_count_is_off_grid() {
        let g = counted(3, 4);
        assert_eq!(g.kind(0, 3), 3);
        assert_eq!([g.kind(0, 4), g.kind(0, 5)], [OFF_GRID, OFF_GRID]);
    }

    /// `CellKind` (0x00A49070): a grid holding no cells answers off the grid for a cell inside its rows and columns.
    #[test]
    fn cell_kind_0x00a49070_no_cells_is_off_grid() {
        let g = make(Vec::new(), 3);
        assert_eq!([g.kind(0, 0), g.kind(1, 2)], [OFF_GRID, OFF_GRID]);
    }

    /// A grid of `rows` by `columns` with every byte the one given, for `AddPlaceableCounter`'s (0x00A490B0) tests.
    fn filled(rows: i32, columns: i32, byte: u8) -> WalkGrid {
        let mut g = make(vec![byte; (rows * columns) as usize], rows);
        g.rows = rows;
        g.columns = columns;
        g
    }

    /// `AddPlaceableCounter` (0x00A490B0): a cell's counter, bits 4-5, goes up by one a call.
    #[test]
    fn add_placeable_counter_0x00a490b0_adds_one() {
        let mut g = filled(3, 3, 0);
        g.add_counter(1, 1);
        assert_eq!(g.bytes[4], 0x10);
        g.add_counter(1, 1);
        assert_eq!(g.bytes[4], 0x20);
        g.add_counter(1, 1);
        assert_eq!(g.bytes[4], 0x30);
    }

    /// `AddPlaceableCounter` (0x00A490B0): a counter at 3 stays at 3, neither wrapping to 0 nor carrying into the ring.
    #[test]
    fn add_placeable_counter_0x00a490b0_stops_at_three() {
        let mut g = filled(3, 3, 0x30);
        g.add_counter(1, 1);
        assert_eq!(g.bytes[4], 0x30);
        let mut g = filled(3, 3, 0xB5);
        g.add_counter(1, 1);
        assert_eq!(g.bytes[4], 0xB5);
    }

    /// `AddPlaceableCounter` (0x00A490B0): only bits 4-5 are written; the kind (bits 0-3) and the ring (6-7) are kept.
    #[test]
    fn add_placeable_counter_0x00a490b0_keeps_the_kind_and_ring() {
        let mut g = filled(3, 3, 0xC7);
        g.add_counter(1, 1);
        assert_eq!(g.bytes[4], 0xD7);
        assert_eq!(g.kind(1, 1), 7);
        let mut g = filled(3, 3, 0x4F);
        g.add_counter(1, 1);
        assert_eq!(g.bytes[4], 0x5F);
    }

    /// `AddPlaceableCounter` (0x00A490B0): cell (row, column) is byte row * columns + column; on a grid that is not
    /// square, that cell alone is counted.
    #[test]
    fn add_placeable_counter_0x00a490b0_counts_row_major_by_the_columns() {
        let mut g = filled(2, 3, 0);
        g.add_counter(1, 0);
        assert_eq!(g.bytes, vec![0, 0, 0, 0x10, 0, 0]);
        let mut g = filled(3, 2, 0);
        g.add_counter(1, 0);
        assert_eq!(g.bytes, vec![0, 0, 0x10, 0, 0, 0]);
    }

    /// `AddPlaceableCounter` (0x00A490B0): a cell off the grid changes nothing, not the row before's last cell nor the
    /// next row's first.
    #[test]
    fn add_placeable_counter_0x00a490b0_off_grid_changes_nothing() {
        let mut g = filled(3, 4, 0);
        let before = g.clone();
        for (r, c) in [(-1, 0), (0, -1), (1, -1), (3, 0), (0, 4), (1, 4), (4, 5)] {
            g.add_counter(r, c);
        }
        assert!(g.same_bytes(&before));
        g.add_counter(2, 3);
        assert_eq!(g.bytes[11], 0x10, "the last row's last column is on the grid");
    }

    /// `AddPlaceableCounter` (0x00A490B0): a grid holding no cells changes nothing, even inside its rows and columns.
    #[test]
    fn add_placeable_counter_0x00a490b0_no_cells_changes_nothing() {
        let mut g = make(Vec::new(), 3);
        g.add_counter(1, 1);
        assert!(g.bytes.is_empty());
        assert_eq!(g.kind(1, 1), OFF_GRID);
    }

    /// `RemovePlaceableCounter` (0x00A49110): a cell's counter, bits 4-5, goes down by one a call.
    #[test]
    fn remove_placeable_counter_0x00a49110_takes_one_off() {
        let mut g = filled(3, 3, 0x30);
        g.remove_counter(1, 1);
        assert_eq!(g.bytes[4], 0x20);
        g.remove_counter(1, 1);
        assert_eq!(g.bytes[4], 0x10);
        g.remove_counter(1, 1);
        assert_eq!(g.bytes[4], 0);
    }

    /// `RemovePlaceableCounter` (0x00A49110): a counter at 0 stays at 0, neither wrapping to 3 nor borrowing from the ring.
    #[test]
    fn remove_placeable_counter_0x00a49110_stops_at_zero() {
        let mut g = filled(3, 3, 0);
        g.remove_counter(1, 1);
        assert_eq!(g.bytes[4], 0);
        let mut g = filled(3, 3, 0xC5);
        g.remove_counter(1, 1);
        assert_eq!(g.bytes[4], 0xC5);
    }

    /// `RemovePlaceableCounter` (0x00A49110): only bits 4-5 are written; the kind (bits 0-3) and the ring (6-7) are kept.
    #[test]
    fn remove_placeable_counter_0x00a49110_keeps_the_kind_and_ring() {
        let mut g = filled(3, 3, 0xF7);
        g.remove_counter(1, 1);
        assert_eq!(g.bytes[4], 0xE7);
        assert_eq!(g.kind(1, 1), 7);
        let mut g = filled(3, 3, 0x5F);
        g.remove_counter(1, 1);
        assert_eq!(g.bytes[4], 0x4F);
    }

    /// `RemovePlaceableCounter` (0x00A49110): cell (row, column) is byte row * columns + column; on a grid that is not
    /// square, that cell alone is taken off.
    #[test]
    fn remove_placeable_counter_0x00a49110_takes_off_row_major_by_the_columns() {
        let mut g = filled(2, 3, 0x10);
        g.remove_counter(1, 0);
        assert_eq!(g.bytes, vec![0x10, 0x10, 0x10, 0, 0x10, 0x10]);
        let mut g = filled(3, 2, 0x10);
        g.remove_counter(1, 0);
        assert_eq!(g.bytes, vec![0x10, 0x10, 0, 0x10, 0x10, 0x10]);
    }

    /// `RemovePlaceableCounter` (0x00A49110): a cell off the grid changes nothing, not the row before's last cell nor
    /// the next row's first.
    #[test]
    fn remove_placeable_counter_0x00a49110_off_grid_changes_nothing() {
        let mut g = filled(3, 4, 0x10);
        let before = g.clone();
        for (r, c) in [(-1, 0), (0, -1), (1, -1), (3, 0), (0, 4), (1, 4), (4, 5)] {
            g.remove_counter(r, c);
        }
        assert!(g.same_bytes(&before));
        g.remove_counter(2, 3);
        assert_eq!(g.bytes[11], 0, "the last row's last column is on the grid");
    }

    /// `RemovePlaceableCounter` (0x00A49110): a grid holding no cells changes nothing, even inside its rows and columns.
    #[test]
    fn remove_placeable_counter_0x00a49110_no_cells_changes_nothing() {
        let mut g = make(Vec::new(), 3);
        g.remove_counter(1, 1);
        assert!(g.bytes.is_empty());
        assert_eq!(g.kind(1, 1), OFF_GRID);
    }

    /// `CellCounter` (0x00A49160): a cell's counter is its byte's bits 4-5; the kind and the ring never show.
    #[test]
    fn cell_counter_0x00a49160_answers_bits_four_and_five() {
        let g = make(vec![0xCF, 0x1F, 0xE7, 0x30], 2);
        assert_eq!(
            [
                g.placeable_counter(0, 0),
                g.placeable_counter(0, 1),
                g.placeable_counter(1, 0),
                g.placeable_counter(1, 1)
            ],
            [0, 1, 2, 3]
        );
    }

    /// `CellCounter` (0x00A49160): cell (row, column) is byte row * columns + column, the columns the stride.
    #[test]
    fn cell_counter_0x00a49160_reads_row_major_by_the_columns() {
        let bytes = vec![0x00, 0x10, 0x20, 0x30, 0x00, 0x10];
        let mut g = filled(2, 3, 0);
        g.bytes = bytes.clone();
        assert_eq!(
            [
                g.placeable_counter(0, 2),
                g.placeable_counter(1, 0),
                g.placeable_counter(1, 2)
            ],
            [2, 3, 1]
        );
        let mut g = filled(3, 2, 0);
        g.bytes = bytes;
        assert_eq!(
            [
                g.placeable_counter(0, 1),
                g.placeable_counter(1, 0),
                g.placeable_counter(2, 1)
            ],
            [1, 2, 1]
        );
    }

    /// `CellCounter` (0x00A49160): a cell off the grid answers 0, not the row before's last cell nor the next row's
    /// first; the last row and column read their byte.
    #[test]
    fn cell_counter_0x00a49160_off_grid_is_zero() {
        let g = filled(3, 4, 0x20);
        for (r, c) in [(-1, 0), (0, -1), (1, -1), (3, 0), (0, 4), (1, 4), (4, 5)] {
            assert_eq!(g.placeable_counter(r, c), 0, "({r}, {c})");
        }
        assert_eq!([g.placeable_counter(2, 3), g.placeable_counter(0, 0)], [2, 2]);
    }

    /// `CellCounter` (0x00A49160): a grid holding no cells answers 0, even inside its rows and columns.
    #[test]
    fn cell_counter_0x00a49160_no_cells_is_zero() {
        let g = make(Vec::new(), 3);
        assert_eq!([g.placeable_counter(0, 0), g.placeable_counter(1, 2)], [0, 0]);
    }

    /// `CellRingCounter` (0x00A49240): a ring counter of 0 answers 0, one of 1 answers 1.
    #[test]
    fn cell_ring_counter_0x00a49240_zero_and_one_answer_themselves() {
        let g = make(vec![0x00, 0x40, 0x00, 0x40], 2);
        assert_eq!([g.crowd_counter(0, 0), g.crowd_counter(0, 1)], [0, 1]);
    }

    /// `CellRingCounter` (0x00A49240): a ring counter of 2 or 3 answers 1, not the count; the debugging read still shows it.
    #[test]
    fn cell_ring_counter_0x00a49240_two_and_three_answer_one() {
        let g = make(vec![0x80, 0xC0, 0x00, 0x00], 2);
        assert_eq!([g.crowd_counter(0, 0), g.crowd_counter(0, 1)], [1, 1]);
        assert_eq!([g.ring_of(0, 0), g.ring_of(0, 1)], [2, 3]);
    }

    /// `CellRingCounter` (0x00A49240): the kind and the placeable counter (the low six bits) never change the answer.
    #[test]
    fn cell_ring_counter_0x00a49240_ignores_the_low_six_bits() {
        let g = make(vec![0x3F, 0x37, 0x7F, 0xBF], 2);
        assert_eq!(
            [
                g.crowd_counter(0, 0),
                g.crowd_counter(0, 1),
                g.crowd_counter(1, 0),
                g.crowd_counter(1, 1)
            ],
            [0, 0, 1, 1]
        );
    }

    /// `CellRingCounter` (0x00A49240): cell (row, column) is byte row * columns + column, the columns the stride.
    #[test]
    fn cell_ring_counter_0x00a49240_reads_row_major_by_the_columns() {
        let bytes = vec![0, 0, 0x40, 0, 0, 0];
        let mut g = filled(2, 3, 0);
        g.bytes = bytes.clone();
        assert_eq!([g.crowd_counter(0, 2), g.crowd_counter(1, 0)], [1, 0]);
        let mut g = filled(3, 2, 0);
        g.bytes = bytes;
        assert_eq!([g.crowd_counter(0, 2), g.crowd_counter(1, 0)], [0, 1]);
    }

    /// `CellRingCounter` (0x00A49240): a cell off the grid answers 0, not the row before's last cell nor the next row's
    /// first; the last row and column read their byte.
    #[test]
    fn cell_ring_counter_0x00a49240_off_grid_is_zero() {
        let g = filled(3, 4, 0xC0);
        for (r, c) in [(-1, 0), (0, -1), (1, -1), (3, 0), (0, 4), (1, 4), (4, 5)] {
            assert_eq!(g.crowd_counter(r, c), 0, "({r}, {c})");
        }
        assert_eq!([g.crowd_counter(2, 3), g.crowd_counter(0, 0)], [1, 1]);
    }

    /// `CellRingCounter` (0x00A49240): a grid holding no cells answers 0, even inside its rows and columns.
    #[test]
    fn cell_ring_counter_0x00a49240_no_cells_is_zero() {
        let g = make(Vec::new(), 3);
        assert_eq!([g.crowd_counter(0, 0), g.crowd_counter(1, 2)], [0, 0]);
    }

    /// `GetLightSubset` (0x00A49010): 255 is none in the 16-bit list as in the 8-bit one; any other entry, 0xFFFF
    /// included, is the subset's index.
    #[test]
    fn get_light_subset_0x00a49010_255_is_none_in_either_list() {
        let mut g = make(vec![0u8; 4], 2);
        g.light_subsets = Arc::new(vec![NO_LIGHT_SUBSET, 300, 0xFFFF, 0]);
        // Cell size 0.5 from the origin: (row 0, column 0), (0, 1), (1, 0), (1, 1).
        assert_eq!(g.light_subset(Vec2::new(0.25, 0.25)), None);
        assert_eq!(g.light_subset(Vec2::new(0.75, 0.25)), Some(300));
        assert_eq!(g.light_subset(Vec2::new(0.25, 0.75)), Some(0xFFFF));
        assert_eq!(g.light_subset(Vec2::new(0.75, 0.75)), Some(0));
    }

    /// `CellSoundData` returns the cell's raw byte: a -1 cell is 0xFF, surface 15, not silence.
    #[test]
    fn a_cells_sound_byte_is_raw() {
        let mut g = make(vec![0u8; 4], 2);
        g.sounds = Arc::new(vec![0x35, -1, 0x02, 0]);
        // Cell size 0.5 from the origin: cell (row 0, column 0) and (0, 1), then (1, 0).
        assert_eq!(g.sound_byte(Vec2::new(0.25, 0.25)), 0x35);
        let edge = g.sound_byte(Vec2::new(0.75, 0.25));
        assert_eq!((edge, edge & 0xF), (0xFF, 15));
        assert_eq!(g.sound_byte(Vec2::new(0.25, 0.75)), 0x02);
        // Off the grid, and with no sounds: 0.
        assert_eq!(g.sound_byte(Vec2::new(5.0, 5.0)), 0);
        g.sounds = Arc::new(Vec::new());
        assert_eq!(g.sound_byte(Vec2::new(0.25, 0.25)), 0);
    }

    /// `GetCellData` (0x00A46870) reads the cell `RowOfPoint` and `ColumnOfPoint` give, the grid's padding taken off and
    /// 0.5 added: at a padding of a whole cell, x = 0.6 is column 0 (trunc((0.6 - 0.5) / 0.5 + 0.5) = 0), not the
    /// column 1 a floor of x over the cell gives; at the test padding it is column 1.
    #[test]
    fn get_cell_data_0x00a46870_reads_the_cell_by_row_and_column_of_point() {
        let mut g = make(vec![0u8; 4], 2);
        g.sounds = Arc::new(vec![0x11, 0x22, 0x33, 0x44]);
        g.light_subsets = Arc::new(vec![1, 2, 3, 4]);
        let p = Vec2::new(EDGE_X, 0.1);
        assert_eq!(g.sound_byte(p), 0x22);
        assert_eq!(g.light_subset(p), Some(2));
        g.padding = WIDE_PADDING;
        assert_eq!(g.sound_byte(p), 0x11);
        assert_eq!(g.light_subset(p), Some(1));
    }

    /// `GetCellData` (0x00A46870): a point below the grid's base reads the first row and column (`RowOfPoint` 0x00A4942F
    /// takes a negative index as 0), for the sound byte and the light subset alike.
    #[test]
    fn get_cell_data_0x00a46870_below_the_base_reads_the_first_cells() {
        let mut g = make(vec![0u8; 4], 2);
        g.sounds = Arc::new(vec![0x11, 0x22, 0x33, 0x44]);
        g.light_subsets = Arc::new(vec![1, 2, 3, 4]);
        assert_eq!(g.sound_byte(Vec2::new(-3.0, -3.0)), 0x11);
        assert_eq!(g.light_subset(Vec2::new(-3.0, -3.0)), Some(1));
        assert_eq!(g.sound_byte(Vec2::new(0.75, -3.0)), 0x22);
        assert_eq!(g.light_subset(Vec2::new(-3.0, 0.75)), Some(3));
    }

    /// `GetCellData` (0x00A46870): a grid of no columns or rows has no cell (0x00A4688B, 0x00A46891), so the sound reads the
    /// caller's 0 and the light subset none.
    #[test]
    fn get_cell_data_0x00a46870_a_grid_without_cells_has_none() {
        let g = make(Vec::new(), 0);
        assert_eq!(g.sound_byte(Vec2::new(-1.0, -1.0)), 0);
        assert_eq!(g.light_subset(Vec2::new(-1.0, -1.0)), None);
        assert_eq!(g.sound_byte(Vec2::ZERO), 0);
        assert_eq!(g.light_subset(Vec2::ZERO), None);
    }

    /// `GetCellData` (0x00A46870) hands on what `GetLightSubset` (0x00A49010) answers: no subset for a cell past the grid's
    /// far edge (0x00A49029, 0x00A49030) and for a grid with no subset list (0x00A4905B), the cell's index otherwise.
    #[test]
    fn get_cell_data_0x00a46870_light_subset_is_none_past_the_far_edge_or_without_a_list() {
        let mut g = make(vec![0u8; 4], 2);
        g.light_subsets = Arc::new(vec![1, 2, 3, 4]);
        assert_eq!(g.light_subset(Vec2::new(0.75, 0.75)), Some(4));
        assert_eq!(g.light_subset(Vec2::new(5.0, 0.25)), None);
        assert_eq!(g.light_subset(Vec2::new(0.25, 5.0)), None);
        g.light_subsets = Arc::new(Vec::new());
        assert_eq!(g.light_subset(Vec2::new(0.75, 0.75)), None);
    }

    /// `GetCellHeight` (0x00A473A0): a point below the grid's base reads its first row and column (`RowOfPoint` 0x00A4942F
    /// takes a negative cell as 0); one past its far edge, or a grid with no heights, reads 0 (`CellHeight` 0x00A492E6,
    /// 0x00A492DD).
    #[test]
    fn a_cell_height_below_the_base_is_the_first_cells() {
        let mut g = make(vec![0u8; 4], 2);
        g.heights = Arc::new(vec![4, 0, 0, 0]);
        g.height_unit = 0.5;
        assert_eq!(g.cell_height(Vec2::new(0.25, 0.25)), 2.0);
        assert_eq!(g.cell_height(Vec2::new(-3.0, -3.0)), 2.0);
        assert_eq!(g.cell_height(Vec2::new(5.0, 0.25)), 0.0);
        g.heights = Arc::new(Vec::new());
        assert_eq!(g.cell_height(Vec2::new(0.25, 0.25)), 0.0);
    }

    /// `CellHeight` (0x00A492D0): a grid with no heights (+0x40 null) answers 0 even for a cell inside it (0x00A492DD).
    #[test]
    fn cell_height_0x00a492d0_a_grid_without_heights_answers_0() {
        let g = heighted(2, 2, Vec::new());
        assert_eq!(g.height(0, 0), 0.0);
        assert_eq!(g.height(1, 1), 0.0);
    }

    /// `CellHeight` (0x00A492D0): a row at or past the rows, or a column at or past the columns, answers 0 (0x00A492E6,
    /// 0x00A492F1), though the heights list is long enough to hold an entry at row * columns + column.
    #[test]
    fn cell_height_0x00a492d0_past_the_far_edge_answers_0() {
        let g = heighted(2, 3, vec![16; 12]);
        assert_eq!(g.height(1, 2), 1.0, "the last cell is on the grid");
        assert_eq!(g.height(2, 0), 0.0);
        assert_eq!(g.height(3, 0), 0.0);
        assert_eq!(g.height(0, 3), 0.0, "column 3 would be cell (1, 0) row by row");
        assert_eq!(g.height(0, 4), 0.0);
    }

    /// `CellHeight` (0x00A492D0): a negative row or column answers 0 (0x00A492F5, 0x00A492F9), not a cell before it.
    #[test]
    fn cell_height_0x00a492d0_a_negative_row_or_column_answers_0() {
        let g = heighted(2, 3, vec![16; 6]);
        assert_eq!(g.height(-1, 0), 0.0);
        assert_eq!(g.height(0, -1), 0.0);
        assert_eq!(
            g.height(1, -1),
            0.0,
            "column -1 of row 1 would be cell (0, 2) row by row"
        );
        assert_eq!(g.height(-1, -1), 0.0);
    }

    /// `CellHeight` (0x00A492D0): a cell's height is its stored value, signed (MOVSX 0x00A49300), times 0.0625 m (0x00B4A148).
    #[test]
    fn cell_height_0x00a492d0_is_the_signed_stored_height_in_sixteenths() {
        let g = heighted(1, 4, vec![16, -8, i16::MAX, i16::MIN]);
        assert_eq!(g.height(0, 0), 1.0);
        assert_eq!(g.height(0, 1), -0.5);
        assert_eq!(g.height(0, 2), 2047.9375);
        assert_eq!(g.height(0, 3), -2048.0);
    }

    /// `CellHeight` (0x00A492D0): cell (row, column) is entry row * columns + column, the columns the stride
    /// (0x00A492FB-0x00A49300).
    #[test]
    fn cell_height_0x00a492d0_reads_row_by_row() {
        let g = heighted(2, 3, vec![1, 2, 3, 4, 5, 6]);
        let read: Vec<f32> = (0..2)
            .flat_map(|r| (0..3).map(move |c| (r, c)))
            .map(|(r, c)| g.height(r, c))
            .collect();
        assert_eq!(read, [0.0625, 0.125, 0.1875, 0.25, 0.3125, 0.375]);
    }

    /// `GetCellHeight` (0x00A473A0): a grid of no rows (+0x20 <= 0) or no columns (+0x24 <= 0) answers 0 (0x00A473BB,
    /// 0x00A473C1), wherever the point.
    #[test]
    fn get_cell_height_0x00a473a0_a_grid_of_no_rows_or_columns_answers_0() {
        for (rows, columns) in [(0, 2), (2, 0), (0, 0)] {
            let g = heighted(rows, columns, vec![16; 4]);
            for p in [Vec2::new(0.25, 0.25), Vec2::new(-1.0, -1.0), Vec2::new(0.75, 0.25)] {
                assert_eq!(g.cell_height(p), 0.0, "{rows} by {columns} at {p:?}");
            }
        }
    }

    /// `GetCellHeight` (0x00A473A0): the row from y (`RowOfPoint` 0x00A49410, CALL 0x00A473CC), the column from x
    /// (`ColumnOfPoint` 0x00A49440, CALL 0x00A473D6), the cell's stored height times the unit (`CellHeight` 0x00A492D0); and
    /// `GetGridHeightAt` (0x0073DE20) answers the same.
    #[test]
    fn get_cell_height_0x00a473a0_reads_the_cell_by_row_from_y_and_column_from_x() {
        let g = placed_counted();
        for (p, want) in [
            (Vec2::new(100.0, 10.0), 1.0),
            (Vec2::new(100.9, 10.0), 3.0),
            (Vec2::new(100.0, 10.4), 4.0),
            (Vec2::new(100.9, 10.4), 6.0),
        ] {
            assert_eq!(g.cell_height(p), want, "{p:?}");
            assert_eq!(g.grid_height_at(p), want, "{p:?}");
        }
    }

    /// `RowOfPoint` and `ColumnOfPoint` (0x00A49410, 0x00A49440) round: trunc((v - padding - base) / cell + 0.5). With a
    /// base of 100 and a padding of 0.125, column 1 starts at 100.375, not 100.5: 100.4 and 100.375 read column 1, 100.37
    /// column 0; a point below the base reads the first row and column, not 0.
    #[test]
    fn get_cell_height_0x00a473a0_finds_the_cell_by_the_rounded_index() {
        let g = placed_counted();
        assert_eq!(g.cell_height(Vec2::new(100.4, 10.0)), 2.0);
        assert_eq!(g.cell_height(Vec2::new(100.375, 10.0)), 2.0);
        assert_eq!(g.cell_height(Vec2::new(100.37, 10.0)), 1.0);
        assert_eq!(g.cell_height(Vec2::new(100.0, 10.4)), 4.0, "row 1 from 10.375");
        assert_eq!(g.cell_height(Vec2::new(90.0, 0.0)), 1.0);
        assert_eq!(g.cell_height(Vec2::new(90.0, 10.4)), 4.0);
    }

    /// `CellHeight` (0x00A492D0) from `GetCellHeight` (0x00A473DF): a point past the far edge, column 3 from 101.375 or row 2
    /// from 10.875, reads 0 (0x00A492E6..0x00A492F9), not the last cell; so does a grid with no heights (0x00A492DD).
    #[test]
    fn get_cell_height_0x00a473a0_past_the_far_edge_or_without_heights_answers_0() {
        let g = placed_counted();
        assert_eq!(g.cell_height(Vec2::new(101.3, 10.0)), 3.0, "the last column");
        assert_eq!(g.cell_height(Vec2::new(101.4, 10.0)), 0.0);
        assert_eq!(g.cell_height(Vec2::new(100.0, 10.9)), 0.0);
        assert_eq!(g.cell_height(Vec2::new(500.0, 500.0)), 0.0);
        let bare = placed(Vec::new());
        assert_eq!(bare.cell_height(Vec2::new(100.0, 10.0)), 0.0);
    }

    /// `CellPosition` (0x00A49B70): a cell off the grid (row at or past the rows, column at or past the columns, either
    /// negative) answers the grid's base point as copied in first (0x00A49B76-0x00A49B8D), its z the base's own (+0x8).
    #[test]
    fn cell_position_0x00a49b70_off_the_grid_answers_the_base_point() {
        let g = placed(vec![16; 6]);
        for (row, column) in [(2, 0), (0, 3), (-1, 0), (0, -1), (-1, -1), (5, 5)] {
            assert_eq!(
                g.cell_position(row, column),
                Vec3::new(100.0, 10.0, 5.0),
                "({row}, {column})"
            );
        }
    }

    /// `CellPosition` (0x00A49B70): x is column * cell + padding + base x (0x00A49BA9-0x00A49BB4); the row plays no part.
    #[test]
    fn cell_position_0x00a49b70_x_is_the_column_times_the_cell_plus_padding_and_base() {
        let g = placed(vec![0; 6]);
        assert_eq!(g.cell_position(0, 0).x, 100.125);
        assert_eq!(g.cell_position(0, 2).x, 101.125);
        assert_eq!(g.cell_position(1, 2).x, 101.125);
    }

    /// `CellPosition` (0x00A49B70): y is row * cell + padding + base y (0x00A49BB6-0x00A49BC2); the column plays no part.
    #[test]
    fn cell_position_0x00a49b70_y_is_the_row_times_the_cell_plus_padding_and_base() {
        let g = placed(vec![0; 6]);
        assert_eq!(g.cell_position(0, 0).y, 10.125);
        assert_eq!(g.cell_position(1, 0).y, 10.625);
        assert_eq!(g.cell_position(1, 2).y, 10.625);
    }

    /// `CellPosition` (0x00A49B70) with no trace takes its z from `CellHeight` (0x00A49BC9): the cell's stored height in
    /// sixteenths, negative included, not the base's z; on a grid with no heights 0 (`CellHeight` 0x00A492DD).
    #[test]
    fn cell_position_0x00a49b70_z_is_the_cell_height_not_the_base() {
        let g = placed(vec![0, 0, 0, 0, 8, -32]);
        assert_eq!(g.cell_position(1, 2).z, -2.0);
        assert_eq!(g.cell_position(1, 1).z, 0.5);
        assert_eq!(g.cell_position(0, 0).z, 0.0);
        let bare = placed(Vec::new());
        assert_eq!(bare.cell_position(1, 2), Vec3::new(101.125, 10.625, 0.0));
    }

    /// `CellHeightDifference` (0x00A49320): a grid with no heights (+0x40 null) answers `s_infinityCellHeight`
    /// (0x00C4C0D0) for any two cells, even two on the grid and a cell against itself (0x00A49325-0x00A4932E).
    #[test]
    fn cell_height_difference_0x00a49320_a_grid_without_heights_answers_infinity() {
        let g = heighted(2, 3, Vec::new());
        assert_eq!(g.height_difference((0, 0), (1, 2)), INFINITY_CELL_HEIGHT);
        assert_eq!(g.height_difference((1, 1), (1, 1)), INFINITY_CELL_HEIGHT);
    }

    /// `CellHeightDifference` (0x00A49320): a first cell off the grid (row at or past the rows, column at or past the
    /// columns, either negative) answers `s_infinityCellHeight` (0x00A4933B-0x00A4934E), not the second cell's height.
    #[test]
    fn cell_height_difference_0x00a49320_a_first_cell_off_the_grid_answers_infinity() {
        let g = heighted(2, 3, vec![16; 12]);
        assert_eq!(g.height_difference((1, 2), (0, 0)), 0.0, "both on the grid");
        for off in [(2, 0), (0, 3), (-1, 0), (0, -1), (1, -1)] {
            assert_eq!(g.height_difference(off, (0, 0)), INFINITY_CELL_HEIGHT, "{off:?}");
        }
    }

    /// `CellHeightDifference` (0x00A49320): a second cell off the grid in any of the same ways answers
    /// `s_infinityCellHeight` (0x00A49357-0x00A49367), not the first cell's height.
    #[test]
    fn cell_height_difference_0x00a49320_a_second_cell_off_the_grid_answers_infinity() {
        let g = heighted(2, 3, vec![16; 12]);
        for off in [(2, 0), (0, 3), (-1, 0), (0, -1), (1, -1)] {
            assert_eq!(g.height_difference((0, 0), off), INFINITY_CELL_HEIGHT, "{off:?}");
        }
    }

    /// `CellHeightDifference` (0x00A49320): two cells on the grid answer the absolute difference of their signed stored
    /// heights (MOVSX 0x00A49377/0x00A4937D, SUB 0x00A49381, abs 0x00A49383-0x00A49386) times 0.0625 m (0x00B4A148):
    /// never negative, the same either way round, 0 for a cell against itself.
    #[test]
    fn cell_height_difference_0x00a49320_is_the_absolute_difference_in_sixteenths() {
        let g = heighted(1, 4, vec![24, -8, i16::MAX, i16::MIN]);
        assert_eq!(g.height_difference((0, 0), (0, 1)), 2.0);
        assert_eq!(g.height_difference((0, 1), (0, 0)), 2.0);
        assert_eq!(g.height_difference((0, 1), (0, 1)), 0.0);
        assert_eq!(
            g.height_difference((0, 2), (0, 3)),
            4095.9375,
            "the whole i16 span, exact"
        );
        assert_eq!(g.height_difference((0, 3), (0, 2)), 4095.9375);
    }

    /// `CellHeightDifference` (0x00A49320): cell (row, column) is entry row * columns + column, the columns the stride
    /// (0x00A4936F-0x00A4937D).
    #[test]
    fn cell_height_difference_0x00a49320_reads_row_by_row() {
        let g = heighted(2, 3, vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(g.height_difference((0, 0), (1, 0)), 0.1875);
        assert_eq!(g.height_difference((0, 0), (0, 2)), 0.125);
        assert_eq!(g.height_difference((0, 1), (1, 2)), 0.25);
    }

    /// A 2 by 2 grid of half-metre cells whose base is (100, 10) and whose padding is 0.1 m, for `RowOfPoint`'s tests.
    fn offset_grid() -> WalkGrid {
        let mut g = make(vec![0u8; 4], 2);
        g.base = Vec2::new(100.0, 10.0);
        g.padding = 0.1;
        g
    }

    /// `RowOfPoint` (0x00A49410): the row is the point's y (point+0x4, 0x00A49414) against the base's y (+0x4,
    /// 0x00A4941A); the point's x plays no part.
    #[test]
    fn row_of_point_0x00a49410_reads_the_points_y_alone() {
        let g = offset_grid();
        for x in [-1000.0, 0.0, 100.0, 10.4, 1.0e12, f32::NAN] {
            assert_eq!(g.point_cell(Vec2::new(x, 10.4)).0, 1, "x {x}");
        }
    }

    /// `RowOfPoint` (0x00A49410): trunc((y - padding - base y) / cell + 0.5) (0x00A49417-0x00A49426, the 0.5 the double
    /// at 0x00AE70F8): with a padding of 0.1 and cells of 0.5 the rows change at base + 0.1 + (k - 0.5) * 0.5.
    #[test]
    fn row_of_point_0x00a49410_subtracts_padding_and_base_and_rounds_at_half_a_cell() {
        let g = offset_grid();
        // (10.3 - 0.1 - 10) / 0.5 + 0.5 = 0.9; 10.4 gives 1.1; 10.8 gives 1.9; 10.9 gives 2.1.
        assert_eq!(g.point_cell(Vec2::new(100.0, 10.3)).0, 0);
        assert_eq!(g.point_cell(Vec2::new(100.0, 10.4)).0, 1);
        assert_eq!(g.point_cell(Vec2::new(100.0, 10.8)).0, 1);
        assert_eq!(g.point_cell(Vec2::new(100.0, 10.9)).0, 2);
    }

    /// `RowOfPoint` (0x00A49410): a point below the first row, whose index is negative, reads row 0 (0x00A4942B-0x00A49435).
    #[test]
    fn row_of_point_0x00a49410_below_the_base_reads_row_0() {
        let g = offset_grid();
        // (9 - 0.1 - 10) / 0.5 + 0.5 = -1.7.
        assert_eq!(g.point_cell(Vec2::new(100.0, 9.0)).0, 0);
        assert_eq!(g.point_cell(Vec2::new(100.0, -1000.0)).0, 0);
    }

    /// `RowOfPoint` (0x00A49410): a y past the 32-bit range of rows, infinite or NaN reads row 0, not the last row:
    /// `_ftol2_sse` (0x008E34F0, at 0x00A49426) answers 0x80000000 and the negative clamp zeroes it.
    #[test]
    fn row_of_point_0x00a49410_a_y_past_the_integer_range_reads_row_0() {
        let g = offset_grid();
        for y in [1.0e12, f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
            assert_eq!(g.point_cell(Vec2::new(100.0, y)).0, 0, "y {y}");
        }
    }

    /// `RowOfPoint` (0x00A49410) clamps only below: the index from `_ftol2_sse` (0x00A49426) is ANDed with 0 when negative
    /// and with -1 otherwise (0x00A4942B-0x00A49435), then returned. A point past the far edge reads its row as computed,
    /// so the cell it names is off the grid (`CellKind` 0x00A49070 answers 9 there).
    #[test]
    fn row_of_point_0x00a49410_has_no_upper_clamp() {
        let g = offset_grid();
        // (15.1 - 0.1 - 10) / 0.5 + 0.5 = 10.5.
        let (row, column) = g.point_cell(Vec2::new(100.0, 15.1));
        assert_eq!(row, 10);
        assert!(row >= g.rows);
        assert_eq!(g.kind(row, column), OFF_GRID);
    }

    /// `RowOfPoint` (0x00A49410) truncates the shifted value toward zero (`_ftol2_sse` at 0x00A49426): a value in
    /// [k, k + 1) reads row k, a value of exactly k included.
    #[test]
    fn row_of_point_0x00a49410_truncates_to_the_row_below() {
        let g = make(vec![0u8; 4], 2);
        // Base 0, padding a quarter, cells of a half: the shifted value is 2y exactly.
        assert_eq!(g.point_cell(Vec2::new(0.0, 0.0)).0, 0);
        assert_eq!(g.point_cell(Vec2::new(0.0, 0.49)).0, 0);
        assert_eq!(g.point_cell(Vec2::new(0.0, 0.5)).0, 1);
        assert_eq!(g.point_cell(Vec2::new(0.0, 0.99)).0, 1);
        assert_eq!(g.point_cell(Vec2::new(0.0, 1.0)).0, 2);
    }

    /// `ColumnOfPoint` (0x00A49440): the column is the point's x (point+0x0, 0x00A49444) against the base's x (+0x0,
    /// 0x00A49449); the point's y plays no part.
    #[test]
    fn column_of_point_0x00a49440_reads_the_points_x_alone() {
        let g = offset_grid();
        for y in [-1000.0, 0.0, 10.0, 100.4, 1.0e12, f32::NAN] {
            assert_eq!(g.point_cell(Vec2::new(100.4, y)).1, 1, "y {y}");
        }
    }

    /// `ColumnOfPoint` (0x00A49440): trunc((x - padding - base x) / cell + 0.5) (0x00A49446-0x00A49454, the 0.5 the double
    /// at 0x00AE70F8): with a padding of 0.1 and cells of 0.5 the columns change at base + 0.1 + (k - 0.5) * 0.5.
    #[test]
    fn column_of_point_0x00a49440_subtracts_padding_and_base_and_rounds_at_half_a_cell() {
        let g = offset_grid();
        // (100.3 - 0.1 - 100) / 0.5 + 0.5 = 0.9; 100.4 gives 1.1; 100.8 gives 1.9; 100.9 gives 2.1.
        assert_eq!(g.point_cell(Vec2::new(100.3, 10.0)).1, 0);
        assert_eq!(g.point_cell(Vec2::new(100.4, 10.0)).1, 1);
        assert_eq!(g.point_cell(Vec2::new(100.8, 10.0)).1, 1);
        assert_eq!(g.point_cell(Vec2::new(100.9, 10.0)).1, 2);
    }

    /// `ColumnOfPoint` (0x00A49440): a point left of the first column, whose index is negative, reads column 0
    /// (0x00A49459-0x00A49463).
    #[test]
    fn column_of_point_0x00a49440_left_of_the_base_reads_column_0() {
        let g = offset_grid();
        // (99 - 0.1 - 100) / 0.5 + 0.5 = -1.7.
        assert_eq!(g.point_cell(Vec2::new(99.0, 10.0)).1, 0);
        assert_eq!(g.point_cell(Vec2::new(-1000.0, 10.0)).1, 0);
    }

    /// `ColumnOfPoint` (0x00A49440): an x past the 32-bit range of columns, infinite or NaN reads column 0, not the last:
    /// `_ftol2_sse` (0x008E34F0, at 0x00A49454) answers 0x80000000 and the negative clamp zeroes it.
    #[test]
    fn column_of_point_0x00a49440_an_x_past_the_integer_range_reads_column_0() {
        let g = offset_grid();
        for x in [1.0e12, f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
            assert_eq!(g.point_cell(Vec2::new(x, 10.0)).1, 0, "x {x}");
        }
    }

    /// `ColumnOfPoint` (0x00A49440) clamps only below: the index from `_ftol2_sse` (0x00A49454) is ANDed with 0 when
    /// negative and with -1 otherwise (0x00A49459-0x00A49463), then returned. A point past the far edge reads its column
    /// as computed, so the cell it names is off the grid (`CellKind` 0x00A49070 answers 9 there).
    #[test]
    fn column_of_point_0x00a49440_has_no_upper_clamp() {
        let g = offset_grid();
        // (105.1 - 0.1 - 100) / 0.5 + 0.5 = 10.5.
        let (row, column) = g.point_cell(Vec2::new(105.1, 10.0));
        assert_eq!(column, 10);
        assert!(column >= g.columns);
        assert_eq!(g.kind(row, column), OFF_GRID);
    }

    /// `ColumnOfPoint` (0x00A49440) truncates the shifted value toward zero (`_ftol2_sse` at 0x00A49454): a value in
    /// [k, k + 1) reads column k, a value of exactly k included.
    #[test]
    fn column_of_point_0x00a49440_truncates_to_the_column_below() {
        let g = make(vec![0u8; 4], 2);
        // Base 0, padding a quarter, cells of a half: the shifted value is 2x exactly.
        assert_eq!(g.point_cell(Vec2::new(0.0, 0.0)).1, 0);
        assert_eq!(g.point_cell(Vec2::new(0.49, 0.0)).1, 0);
        assert_eq!(g.point_cell(Vec2::new(0.5, 0.0)).1, 1);
        assert_eq!(g.point_cell(Vec2::new(0.99, 0.0)).1, 1);
        assert_eq!(g.point_cell(Vec2::new(1.0, 0.0)).1, 2);
    }

    /// The callers take a point's cell as (`RowOfPoint` 0x00A49410 of y, `ColumnOfPoint` 0x00A49440 of x), each against
    /// its own base: rows and columns are not swapped.
    #[test]
    fn row_and_column_of_point_take_y_and_x_against_their_own_bases() {
        let g = offset_grid();
        assert_eq!(g.point_cell(Vec2::new(100.9, 10.3)), (0, 2));
        assert_eq!(g.point_cell(Vec2::new(100.3, 10.9)), (2, 0));
    }

    /// `CanStep` (0x00A455C0): a grid with no heights has an infinite height difference (0x00A45608), so no step is taken.
    #[test]
    fn can_step_0x00a455c0_a_grid_without_heights_allows_no_step() {
        let mut g = make(vec![0u8; (STEP_SIDE * STEP_SIDE) as usize], STEP_SIDE);
        assert!(g.can_step(FROM_CELL, EAST_CELL));
        g.heights = Arc::new(Vec::new());
        assert!(!g.can_step(FROM_CELL, EAST_CELL));
        assert!(!g.can_step(FROM_CELL, FROM_CELL), "not even onto itself");
    }

    /// `CanStep` (0x00A455C0): open cells on level ground are stepped between (0x00A4560D returns 1).
    #[test]
    fn can_step_0x00a455c0_open_level_cells_are_stepped_between() {
        let g = stepped_grid();
        assert!(g.can_step(FROM_CELL, EAST_CELL));
        assert!(g.can_step(EAST_CELL, FROM_CELL));
    }

    /// `CanStep` (0x00A455C0): the from cell needs only a kind under 9 (0x00A455D5), so a step out of a wall (8) is taken.
    #[test]
    fn can_step_0x00a455c0_steps_out_of_a_wall() {
        let mut g = stepped_grid();
        g.set_kind(FROM_CELL.0, FROM_CELL.1, KIND_WALL);
        assert!(g.can_step(FROM_CELL, EAST_CELL));
        assert!(!g.can_step(EAST_CELL, FROM_CELL));
    }

    /// `CanStep` (0x00A455C0): a from cell off the grid is kind 9 (`CellKind` 0x00A49070), no step (0x00A455D7).
    #[test]
    fn can_step_0x00a455c0_no_step_from_off_the_grid() {
        let g = stepped_grid();
        assert_eq!(g.kind(-1, 0), OFF_GRID);
        assert!(!g.can_step((-1, 0), (0, 0)));
        assert!(!g.can_step((0, STEP_SIDE), (0, STEP_SIDE - 1)));
    }

    /// `CanStep` (0x00A455C0): the to cell's kind must be under 8 (0x00A455EA): 5, 6 and 7 are stepped onto, 8 and up and a
    /// cell off the grid (kind 9) are not.
    #[test]
    fn can_step_0x00a455c0_steps_onto_kinds_under_8_alone() {
        let mut g = stepped_grid();
        for kind in 0..16u8 {
            g.set_kind(EAST_CELL.0, EAST_CELL.1, kind);
            assert_eq!(g.can_step(FROM_CELL, EAST_CELL), kind < KIND_WALL, "kind {kind}");
        }
        assert!(g.can_step(FROM_CELL, FROM_CELL));
        assert!(!g.can_step((0, 0), (-1, 0)), "off the grid");
    }

    /// `CanStep` (0x00A455C0): a height difference of exactly 0.5 m (the float at 0x00B592B0) is stepped; a sixteenth more
    /// is not (0x00A45608 passes on less or equal).
    #[test]
    fn can_step_0x00a455c0_a_half_metre_rise_is_stepped_and_no_more() {
        let mut g = stepped_grid();
        set_height(&mut g, EAST_CELL, 8);
        assert!(g.can_step(FROM_CELL, EAST_CELL));
        set_height(&mut g, EAST_CELL, 9);
        assert!(!g.can_step(FROM_CELL, EAST_CELL));
    }

    /// `CanStep` (0x00A455C0) over `CellHeightDifference`'s absolute value (0x00A49383-0x00A49386): a drop is refused as
    /// a rise is.
    #[test]
    fn can_step_0x00a455c0_refuses_a_drop_as_a_rise() {
        let mut g = stepped_grid();
        set_height(&mut g, FROM_CELL, 9);
        assert!(!g.can_step(FROM_CELL, EAST_CELL), "down 9/16 m");
        assert!(!g.can_step(EAST_CELL, FROM_CELL), "up 9/16 m");
        set_height(&mut g, FROM_CELL, 8);
        assert!(g.can_step(FROM_CELL, EAST_CELL), "down 0.5 m");
    }

    /// The fine search's diagonal (GetSuccessors 0x00A461A0) is refused where either orthogonal step fails `CanStep`
    /// (0x00A455C0), a height step included.
    #[test]
    fn a_diagonal_is_refused_where_an_orthogonal_step_fails_can_step() {
        let mut g = stepped_grid();
        let m = Mover::default();
        let diagonal = (FROM_CELL.0 + 1, FROM_CELL.1 + 1);
        assert!(g.step_ok(FROM_CELL, diagonal, m, true));
        set_height(&mut g, EAST_CELL, 9);
        assert!(!g.can_step(FROM_CELL, EAST_CELL));
        assert!(g.can_step(FROM_CELL, diagonal), "the diagonal itself is level");
        assert!(!g.step_ok(FROM_CELL, diagonal, m, true));
    }

    /// `ColumnOfPoint` (0x00A49440) subtracts the grid's own padding (0x00A49446), not half a cell.
    #[test]
    fn column_of_point_0x00a49440_uses_the_grids_padding() {
        let mut g = make(vec![0u8; (STEP_SIDE * STEP_SIDE) as usize], STEP_SIDE);
        // (0.6 - 0.25) / 0.5 + 0.5 = 1.2: cell 1; with padding 0.5 it is 0.7: cell 0.
        let p = Vec2::new(EDGE_X, 0.0);
        assert_eq!(g.point_cell(p).1, 1);
        g.padding = WIDE_PADDING;
        assert_eq!(g.point_cell(p).1, 0);
    }

    /// `Pathfinding::Grid::CellPosition` (0x00A49B70), as `CircleClear` (0x00A46FC0) takes a wall's middle: the index times
    /// the cell plus the grid's padding (+0x38) plus the base, not half a cell.
    #[test]
    fn cell_position_0x00a49b70_puts_a_cells_middle_at_the_grids_padding() {
        let mut g = make(vec![0u8; 100], 10);
        g.padding = WIDE_PADDING;
        g.base = Vec2::new(1.0, 1.0);
        g.set_kind(0, 0, 8); // middle (1.5, 1.5)
        // 1.0 from (1.5, 1.5); 1.25 from (1.25, 1.25), which half a cell would give.
        let p = Vec2::new(2.5, 1.5);
        assert!(!g.is_free_with(p, 1.0, false, false));
        // 1.0 from (1.25, 1.25), 1.27 from (1.5, 1.5).
        let q = Vec2::new(0.25, 1.25);
        assert!(g.is_free_with(q, 1.0, false, false));
    }

    /// 0x0074DFB0 over 0x0074BBC0: a user inside the patch's rectangle meets no edge, is nearer the centre than its
    /// first corner and stays where it is (the answer -1). The test is in space (0x0074E598, 0x0074E5AB) with the centre
    /// at the user's z (0x0074E301): a user above or below the placeable is no farther from the centre for it, and stays.
    #[test]
    fn use_spot_leaves_a_user_inside_the_rectangle_where_it_is() {
        let g = make(vec![0u8; 400], 20);
        let user = Vec2::new(5.4, 5.3);
        for dz in [0.0, 3.0, -3.0] {
            let spot = spot_of(&g, &one_cell_patch(), Vec2::Y, user, dz, plain_ring(), &|_| true);
            assert_eq!(spot, Some(user), "dz {dz}");
        }
    }

    /// A detected trap counts its patch's cells into bits 4-5 and undetecting clears them (0x00A490B0, 0x00A49110); the
    /// cap is 3, the floor 0, the kind is left alone, and the straight walk and the step cost then mind it.
    #[test]
    fn a_detected_trap_counts_its_cells_and_undetecting_clears_them() {
        let mut g = make(vec![0u8; 100], 10);
        let patch = one_cell_patch();
        let (a, b) = (g.centre(4, 1).xy(), g.centre(4, 8).xy());
        let class0 = Mover {
            size: 0.5,
            class: 0,
            budget: None,
        };
        assert!(g.direct(a, b, class0));
        let before = g.step_cost((4, 4), false, class0, true, (9, 9));
        g.set_kind(4, 4, 6);
        let (at, facing) = (TRAP_AT, Vec2::Y);
        g.count_trap(TRAP, Some(&patch), at, facing);
        assert_eq!(g.placeable_counter(TRAP_CELL.0, TRAP_CELL.1), 1);
        assert_eq!(g.kind(4, 4), 6);
        // Detected twice is counted once (0x0074FBDC: the flag unchanged).
        g.count_trap(TRAP, Some(&patch), at, facing);
        assert_eq!(g.placeable_counter(TRAP_CELL.0, TRAP_CELL.1), 1);
        g.set_kind(4, 4, 0);
        assert!(!g.direct(a, b, class0));
        assert_eq!(g.step_cost((4, 4), false, class0, true, (9, 9)), before + 2.0);
        g.uncount_trap(TRAP, Some(&patch), at, facing);
        assert_eq!(g.placeable_counter(TRAP_CELL.0, TRAP_CELL.1), 0);
        assert!(g.direct(a, b, class0));
        // Undetected twice is taken off once.
        g.add_counter(TRAP_CELL.0, TRAP_CELL.1);
        g.uncount_trap(TRAP, Some(&patch), at, facing);
        assert_eq!(g.placeable_counter(TRAP_CELL.0, TRAP_CELL.1), 1);
        g.remove_counter(TRAP_CELL.0, TRAP_CELL.1);
        // The cap of 3, and the floor.
        for _ in 0..5 {
            g.add_counter(4, 4);
        }
        assert_eq!(g.placeable_counter(4, 4), 3);
        for _ in 0..5 {
            g.remove_counter(4, 4);
        }
        assert_eq!(g.placeable_counter(4, 4), 0);
    }

    /// The restore stamps and lifts where the placeable is now (+0x120 at 0x0074E614 and 0x0074E674), not where a count
    /// was made: a detected trap that moved is counted at its new cell, and an undetected one lifts the cell under it alone.
    #[test]
    fn restore_state_acts_at_the_current_place() {
        let mut g = make(vec![0u8; TRAP_GRID_CELLS], TRAP_GRID_COLUMNS);
        let patch = one_cell_patch();
        let (r, c) = TRAP_CELL;
        let moved = Vec2::new(1.0, 1.0);
        let (mr, mc) = (2, 2);
        g.count_trap(TRAP, Some(&patch), TRAP_AT, Vec2::Y);
        g.restore_state(TRAP, 1, Some(&patch), moved, Vec2::Y);
        assert_eq!(g.placeable_counter(r, c), 1);
        assert_eq!(g.placeable_counter(mr, mc), 1);
        g.restore_state(OTHER_TRAP, 0, Some(&patch), moved, Vec2::Y);
        assert_eq!(g.placeable_counter(mr, mc), 0);
        assert_eq!(g.placeable_counter(r, c), 1);
    }
}
