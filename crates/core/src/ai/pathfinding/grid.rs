//! `Pathfinding::Grid`: the walk grid's data ([`WalkGrid`]) and its cell reads and writes.

use crate::ai::pathfinding::map_abstraction::GridLevel;
use crate::ai::pathfinding::stopwatch::Clock;
use crate::math::Vec2;
use crate::math::Vec3;
use std::collections::HashMap;
use std::sync::Arc;

/// A cell with no light subset: `Pathfinding::Grid::GetLightSubset` (0x00A49010) answers -1 for an entry of 0xFF, in
/// the 16-bit list as in the 8-bit one (the word compared with 0xFF at 0x00A49056).
pub(super) const NO_LIGHT_SUBSET: u16 = 0xFF;

/// A cell's kind off the grid, as the engine answers it (0x00A49070).
pub(super) const OFF_GRID: u8 = 9;

/// A door's cell kind, the one the fine search bars a path on (`MapSearchEnvironment::IsDoorCell` 0x00A45570: `CMP AL,
/// 0x7` at 0x00A4558A).
pub(super) const KIND_DOOR: u8 = 7;

/// The first wall kind: no step is taken onto a cell of this kind or above (`Grid::CanStep` 0x00A455C0: `CMP AL, 0x8`
/// at 0x00A455EA).
pub(super) const KIND_WALL: u8 = 8;

/// The height step between cells above which no walk crosses, in metres (0x00B59324, 0x00B592B0,
/// 0x00B59314).
pub(super) const STEP_HEIGHT: f32 = 0.5;

/// `Pathfinding::Grid::s_infinityCellHeight` (0x00C4C0D0, loaded at 0x00A49325): +infinity, as its sibling
/// `s_infinityClear` (0x00C4C0C0) is taken; `CellHeightDifference`'s answer for a cell off the grid or a grid with no
/// heights, which no step height is at least.
pub(super) const INFINITY_CELL_HEIGHT: f32 = f32::INFINITY;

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
    /// A cell's light subset, one a cell (`Pathfinding::Grid::GetLightSubset` 0x00A49010); empty where the file has
    /// none.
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
    /// ([`Scene::walk_line`](crate::ai::pathfinding::placement::Scene::walk_line)).
    pub clearance: f32,
    /// The pathfinder's coarse levels, for matching the engine's searches.
    pub levels: Arc<Vec<GridLevel>>,
    /// The cells each area of effect at a location counted into the placeable counter, by its object, as (row, column):
    /// the area of effect's own vector of cells (+0x4E0, pushed at 0x007E6390 as row << 16 | column), kept with the
    /// cells it counted so a grid read again starts with none ([`Self::mark_area_of_effect`]).
    pub(super) areas_of_effect: HashMap<u32, Vec<(i32, i32)>>,
    /// The creatures' stamps in the bytes (kinds 5 and 6, the crowding ring) and the record each is lifted by: see
    /// the `stamps` module, the one place they are written.
    pub(super) creatures: crate::ai::pathfinding::stamps::Creatures,
    /// The clock the searches' stopwatches read ([`WalkGrid::with_clock`]).
    pub(super) clock: Clock,
}

impl WalkGrid {
    /// The grid of a level's layout (`<level>.arl`) as the host read it, with nothing stamped and a clock that stands
    /// still.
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
            areas_of_effect: HashMap::new(),
            creatures: crate::ai::pathfinding::stamps::Creatures::default(),
            clock: Clock::default(),
        }
    }

    /// The grid with the host's clock for its searches' stopwatches
    /// ([`Mover::budget`](crate::ai::movement::path_search::Mover::budget)).
    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.clock = clock;
        self
    }

    pub(super) fn index(&self, row: i32, column: i32) -> Option<usize> {
        (row >= 0 && column >= 0 && row < self.rows && column < self.columns)
            .then(|| (row * self.columns + column) as usize)
    }

    /// The sound byte of the cell a point is in (`CellSoundData` 0x00A49290: the low nibble the footstep surface, the
    /// high the vegetation), as the grid holds it: a -1 cell reads 0xFF, surface 15 (carpet) and vegetation 15, not 0.
    /// 0 off the grid and where the area has none. The cell is the one `Pathfinding::World::GetCellData` (0x00A46870)
    /// reads its sound out parameter from: `RowOfPoint` and `ColumnOfPoint` ([`Self::point_cell`], CALLs at 0x00A4689C
    /// and 0x00A468A6), so a point below the grid's base reads its first row or column. A grid of no columns or rows
    /// has no cell (0x00A4688B, 0x00A46891) and its out parameter is left as the caller set it, 0
    /// (`CCCreature::UpdateSoundEmitters` 0x006AA5D9).
    pub fn sound_byte(&self, p: Vec2) -> u8 {
        let (row, column) = self.point_cell(p);
        self.index(row, column)
            .and_then(|i| self.sounds.get(i).copied())
            .map_or(0, |b| b as u8)
    }

    /// The light subset of the cell a point is in (0x00A49010, which turns 255 into -1, in the 8-bit list and the
    /// 16-bit one alike): none off the grid, for 255, or where the file has no subsets. The engine also takes a list
    /// coarser than the grid by a power of two (0x00A48FB0); every file's has one a cell, the only form read here. The
    /// cell is the one `Pathfinding::World::GetCellData` (0x00A46870) reads its light subset out parameter from:
    /// `RowOfPoint` and `ColumnOfPoint` ([`Self::point_cell`], CALLs at 0x00A4689C and 0x00A468A6), so a point below
    /// the grid's base reads its first row or column; a grid of no columns or rows has no cell (0x00A4688B,
    /// 0x00A46891), none.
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

    /// Whether two grids hold the same cells (kinds, counters, the crowding ring): for tests that a stamp lifted is
    /// back.
    #[cfg(test)]
    pub fn same_bytes(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }

    /// `Pathfinding::Grid::CellKind` (0x00A49070): a cell's kind, its byte's low four bits (`AND AL, 0xf` at
    /// 0x00A4909F), row-major with the columns the stride (`IMUL` at 0x00A49097). [`OFF_GRID`], 9, for a cell off the
    /// grid (a row or column below 0 or at the count or past it, 0x00A4907F-0x00A49095) and on a grid that holds no
    /// cells (its array null, 0x00A49074).
    pub fn kind(&self, row: i32, column: i32) -> u8 {
        self.index(row, column)
            .and_then(|i| self.bytes.get(i))
            .map_or(OFF_GRID, |b| b & 0x0F)
    }

    /// A cell's placeable counter, bits 4 and 5 (`Pathfinding::Grid::CellCounter` 0x00A49160: `SHR EAX, 0x4; AND EAX,
    /// 0x3` at 0x00A49190): 0 off the grid (0x00A4916F-0x00A49185) and on a grid holding no cells (its array null,
    /// 0x00A49166).
    pub fn placeable_count(&self, row: i32, column: i32) -> u8 {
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
    /// or 1. A counter over 1 answers 1 (`AND CL, 0xc0; CMP CL, 0x40; JBE` at 0x00A49271, `MOV EAX, 0x1` at
    /// 0x00A4927A), a counter of 0 or 1 itself (`SHR EAX, 0x6` at 0x00A49286), so the costs that weigh it (`Cost`
    /// 0x00A45AA0) add one weight for any count. 0 off the grid (0x00A4924F-0x00A49265) and on a grid holding no cells
    /// (its array null, 0x00A49246).
    pub(super) fn crowd_counter(&self, row: i32, column: i32) -> u8 {
        u8::from(self.ring_of(row, column) != 0)
    }

    /// Open ground in the plain sense (kind under 7: a creature's stamp, 5 and 6, is not a wall): for what is not the
    /// engine's own test, the overlay, the camera's stop and a first look for ground; a path, an end or a ring place
    /// asks `WalkGrid::search`, [`WalkGrid::is_free`] and the rest instead.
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
    /// ([`cell_index`], the grid's padding): a point below the grid's base reads its first
    /// row or column.
    pub fn point_cell(&self, p: Vec2) -> (i32, i32) {
        // The grid's own padding, subtracted at 0x00A49446 (the 0.5 the index adds is the double at 0x00AE70F8).
        let padding = self.padding;
        let to_cell = |v: f32, base: f32| cell_index(v, base, padding, self.cell);
        (to_cell(p.y, self.base.y), to_cell(p.x, self.base.x))
    }

    /// `Pathfinding::World::GetCellHeight` (0x00A473A0): the height of the cell a point is in, by `RowOfPoint` and
    /// `ColumnOfPoint` ([`Self::point_cell`]) and `CellHeight` ([`Self::height`]); 0 for a grid with no rows or columns
    /// (0x00A473BB, 0x00A473C1). `CCArea::GetGridHeightAt` (0x0073DE20) is its one tail call (CALL 0x0073DE3C), and the
    /// exe has no other height by point: with the grid's default padding of half a cell that is the cell the point lies
    /// over, a point below the grid's base reads the first row or column, and a grid whose file gives another padding
    /// is read shifted, as its search is.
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
    /// cell (+0x30) plus the grid's padding (+0x38) plus the base (0x00A49BA9-0x00A49BC2, on the x87 stack, rounded
    /// once to a float); off the grid the base corner, the function returning early with it (0x00A49B90-0x00A49BA3).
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

    /// Takes 1 off a cell's placeable counter, to 0 at least (`Grid::RemovePlaceableCounter` 0x00A49110): bits 4-5
    /// alone (`AND AL, 0x30` and the `XOR` back at 0x00A49155), the kind and the ring untouched; nothing off the grid
    /// (0x00A4911D-0x00A49133) or on a grid holding no cells (its array null, 0x00A49114).
    pub(super) fn remove_counter(&mut self, row: i32, column: i32) {
        if let Some(b) = self.index(row, column).and_then(|i| self.bytes.get_mut(i)) {
            let n = ((*b >> 4) & 3).saturating_sub(1);
            *b = (*b & !0x30) | (n << 4);
        }
    }

    pub fn walkable_count(&self) -> usize {
        self.bytes.iter().filter(|b| (*b & 0x0F) < 5).count()
    }

    /// `Pathfinding::Grid::CanStep` (0x00A455C0): a step from one cell onto another, both (row, column). The from
    /// cell's kind is under 9 (on the grid, 0x00A455D5), the to cell's under 8 (no wall, 0x00A455EA), and their height
    /// difference (`CellHeightDifference` 0x00A49320) at most [`STEP_HEIGHT`] (0x00A455FD-0x00A45608: the x87 test
    /// passes on less or equal, fails on greater or unordered, so a grid without heights, whose difference is infinite,
    /// allows no step).
    pub fn can_step(&self, from: (i32, i32), to: (i32, i32)) -> bool {
        self.kind(from.0, from.1) < OFF_GRID
            && self.kind(to.0, to.1) < KIND_WALL
            && self.height_difference(from, to) <= STEP_HEIGHT
    }

    /// `Pathfinding::Grid::CanStepCoarse` (0x00A49BF0): a step the coarse level's flood takes, both cells (row,
    /// column). Both kinds under 9 (0x00A49C05, 0x00A49C1A; off the grid is 9) and their height difference
    /// (`CellHeightDifference` 0x00A49320) at most [`STEP_HEIGHT`] (the float at 0x00B59314; `TEST AH, 0x41` / `JP` at
    /// 0x00A49C35 passes on less or equal and fails on greater or unordered, so a grid without heights allows none).
    pub fn can_step_coarse(&self, from: (i32, i32), to: (i32, i32)) -> bool {
        self.kind(from.0, from.1) < OFF_GRID
            && self.kind(to.0, to.1) < OFF_GRID
            && self.height_difference(from, to) <= STEP_HEIGHT
    }
}

/// The row or column of `v` on a grid whose cells of side `cell` start at `base`, `padding` inside it (Grid +0x38), as
/// `Pathfinding::Grid::RowOfPoint` (0x00A49410) and `ColumnOfPoint` (0x00A49440) give it, the index the grid's tests
/// (`CircleClear` 0x00A46FC0, `TriangleClear` 0x00A471E0, `GetCellHeight` 0x00A473A0) take both corners of a box by:
/// trunc((v - padding - base) / cell + 0.5) (the double 0.5 at 0x00AE70F8, added at 0x00A49420; `_ftol2_sse`
/// truncates), a negative index taken as 0 (0x00A4942F `SETL`), so a coordinate below the grid's base reads its first
/// row or column, the high corner of a box too (0x00A470C2: a box that ends just below the base still tests the first
/// cells).
fn cell_index(v: f32, base: f32, padding: f32, cell: f32) -> i32 {
    // The x87 stack keeps the steps' results unrounded (FLD float, FSUB padding at 0x00A49417, FSUB base at 0x00A4941A,
    // FDIV cell at 0x00A4941D, FADD the double 0.5 at 0x00A49420; DAOLib Grid.cpp's IndexOf does them in double): done
    // in f64 here.
    let index = ((f64::from(v) - f64::from(padding) - f64::from(base)) / f64::from(cell) + CELL_ROUNDING).trunc();
    // `_ftol2_sse` answers 0x80000000 for a value past the 32-bit range or NaN (the calls at 0x00A49426 and
    // 0x00A49454), which the negative clamp (0x00A4945D-0x00A49463) turns into 0: a huge coordinate reads cell 0, not
    // the last cell. The range is 0 up to 2^31 (`-f64::from(i32::MIN)`), the first value `_ftol2_sse` (0x008E34F0)
    // cannot truncate.
    if (0.0..-f64::from(i32::MIN)).contains(&index) {
        index as i32
    } else {
        0
    }
}

/// The 0.5 added before the truncation: the double at 0x00AE70F8 (`FADD` at 0x00A49420).
const CELL_ROUNDING: f64 = 0.5;
