//! The walk grid: a level's, in its layout (`<level>.arl`, under EnvAreaPathfindExport), and a placeable's patches, one
//! a state (`<model>_<appearance>.pwk`, in pathfindingpatches.erf): the cells the pathfinder walks, their heights,
//! sound data and light subsets, the hierarchical search's coarse levels over them, and the level's static collision
//! as written.
//!
//! Sources: the game's files (DAOLib read all 213 layouts the game takes, 212 with a grid, and all 522 readable patch
//! files: DAOLib #156, #176, #215); DAOLib's reading (`navigation::GridOf` and `PatchesOf`, `src/dao/core/Grid.cpp`,
//! `WalkPatch.cpp` at daa5266), whose fields, types and decoding this follows; and the exe's readers it cites: the grid
//! entry's load (`AreaGridEntry::Load` 0x00A48900, the padding's default and the cell size's floor at 0x00A48940, the
//! normal kept by `Grid::SetNormal` 0x00A48F70), the coarse levels' load (0x00A4A9F0, built at 0x00A4A690) and their
//! decoding (0x00A49DC0, 0x00A49E30, 0x00A49F00, 0x00A49F70, 0x00A4A190, 0x00A4A1D0, 0x00A4AB80).
//!
//! # The grid
//!
//! A GFF4 `"NAVI"` struct (AreaGridArea, 3110; a layout's under its top struct's EnvAreaPathfindExport, 3020):
//!
//! | Label | Name | Type | What |
//! |---|---|---|---|
//! | 3086, 3087 | AreaGridColumns, AreaGridRows | S32 | |
//! | 3088 | AreaGridCellSize | F32 | metres; the engine raises one under [`MIN_CELL_SIZE`] to it |
//! | 3089 | AreaGridClearance | F32 | the most a WalkLine segment may climb (DAOLib dev/PATHFINDING.md) |
//! | 3090 | AreaGridBase | floats | cell (0, 0)'s corner in the level's space; its z is not the floor's |
//! | 3091 | AreaGridNormal | floats | kept normalized |
//! | 3092 | AreaGridData | list of U8 | a byte a cell, row by row: its kind the low four bits (1 walkable, 9 and 10 not, in the files) |
//! | 3093 | AreaGridHeight | list of S16 | a height a cell, in [`HEIGHT_UNIT`]s above z = 0 |
//! | 3094 | AreaGridAbstractSectorSize | S32 | a first-level block's side in cells |
//! | 3095 | AreaGridAbstractSectors | list | each its memory offset (3116, U16) and its entrances' count (3115, U8) |
//! | 3096 | AreaGridAbstractMemory | list of U8 | the entrances and their edges |
//! | 3114 | AreaGridSoundData | list of S8 | a byte a cell: the footstep surface's row in its low nibble, a vegetation rustle in its high; -1 at the edges |
//! | 3117 | AreaGridLightSubsetData8 | list of U8 | a byte a cell, 255 for none: an index into the layout's light subsets |
//! | 3118 | AreaGridLightSubsetData16 | list of U16 | its 16-bit form, read only where 3117 is not there |
//! | 3120 | AreaGridCellPadding | F32 | a cell's point from its corner, across and up; half the cell size as written where absent or NaN |
//! | 3744 | EnvStatPhys | struct | the level's static physics: its data (3745, list of U8, a cooked PhysX stream) |
//!
//! # The coarse levels
//!
//! The grid is cut into blocks of AreaGridAbstractSectorSize cells a side, ceil(columns / size) by ceil(rows / size),
//! and those into blocks of 2 x 2; the sectors are the first level's blocks row by row and then the second's (204
//! grids), or the first's alone (the 8 with a size of 16). A sector's offset is 0x10000 more from the first sector
//! whose offset is less than the one before (none in the files). At the offset, two bytes an entrance: where it is, and
//! the end of its edges, counted from the block's first edge, each entrance's starting where the one before ended;
//! then one byte an edge, the direction of the neighbouring block in its high three bits ([`STEPS`]) and the entrance
//! there in its low five. A first-level entrance's place is a cell of its block, column `v % size` and row `v / size`;
//! a second-level one's is in sixteenths of its 2 x 2 block, the column the high four bits and the row the low. On a
//! first level under a second, the byte before the records, counting back from the first entrance's, is each
//! entrance's parent on the second level (0xFF none). An edge to a block off the level, or to an entrance its block
//! has not, is left out; a block whose records run out of the memory has no entrances.
//!
//! # A placeable's patches
//!
//! A GFF4 `"PWK "` whose top struct's EnvAreaRoomList (3016) holds one struct a state, each with an AreaGridArea laid
//! out as a level's grid; the file's order is the states' order as the engine indexes them (+0x690[state]). A state's
//! struct without a grid is a grid of nothing.

use crate::bytes::ReadError;
use crate::gff4::{self, Type};
use crate::level::{Point, point};

mod hierarchy;

const ROOM_LIST: u32 = 3016;
const PATHFIND_EXPORT: u32 = 3020;
const COLUMNS: u32 = 3086;
const ROWS: u32 = 3087;
const CELL_SIZE: u32 = 3088;
const CLEARANCE: u32 = 3089;
const BASE: u32 = 3090;
const NORMAL: u32 = 3091;
const CELLS: u32 = 3092;
const HEIGHTS: u32 = 3093;
const SECTOR_SIZE: u32 = 3094;
/// The sector size where the struct has no field 3094 (AbstractSectorSize): `MapAbstraction::Load` (0x00A4A9F0) reads
/// it by `ReadDword` with the default 0x10 it stores before the call (`mov dword ptr [esp+0x1c], 0x10` at 0x00A4AAA6).
const DEFAULT_SECTOR_SIZE: i32 = 16;
const SECTORS: u32 = 3095;
const MEMORY: u32 = 3096;
const GRID_AREA: u32 = 3110;
const SOUND_DATA: u32 = 3114;
const SECTOR_ENTRANCES: u32 = 3115;
const SECTOR_OFFSET: u32 = 3116;
const LIGHT_SUBSETS: u32 = 3117;
const LIGHT_SUBSETS16: u32 = 3118;
const PADDING: u32 = 3120;
const COLLISION: u32 = 3744;
const COLLISION_DATA: u32 = 3745;

/// The smallest cell the engine keeps: the grid entry's load raises a smaller one to it (0x00A48940).
pub const MIN_CELL_SIZE: f32 = 0.01;
/// Metres a height step: a sixteenth, as 0x00A492D0 converts a cell's height.
pub const HEIGHT_UNIT: f32 = 1.0 / 16.0;
/// The squared length at or under which `Vector3::Normalized` (0x00451A30) gives [`UNIT_X`] (0x00AE7094).
const SHORT_SQUARED: f32 = 1e-6;
/// What a normal written too short to turn into one is kept as.
const UNIT_X: Point = [1.0, 0.0, 0.0];
/// The block a direction leads to, as 0x00A4AB80 steps: a column and a row.
pub const STEPS: [[i64; 2]; 8] = [[0, -1], [1, 0], [0, 1], [-1, 0], [1, -1], [1, 1], [-1, 1], [-1, -1]];

/// An edge of the coarse graph: an entrance of a neighbouring block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edge {
    /// The block, in the same level, row by row.
    pub block: u32,
    /// The entrance, an index into the block's.
    pub entrance: u8,
}

/// Where the coarse graph enters a block, and the entrances it reaches. The game's own node is
/// `(block << 16) | entrance`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entrance {
    /// The grid's cell.
    pub column: i32,
    pub row: i32,
    pub edges: Vec<Edge>,
    /// On the first level of a grid with a second: the entrance of its parent block on the second level that covers
    /// it, an index into that block's entrances (the parent block is (column / 2) + the second level's columns *
    /// (row / 2), by the first level's block); none otherwise.
    pub parent: Option<u8>,
}

/// One level of the coarse graph.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GridLevel {
    /// A block's side in cells.
    pub block_cells: i32,
    /// Blocks across and down.
    pub columns: i32,
    pub rows: i32,
    /// The blocks row by row, each with its entrances.
    pub blocks: Vec<Vec<Entrance>>,
}

/// A walk grid as written, with what the engine's load makes of the cell size, the padding and the normal.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grid {
    pub columns: i32,
    pub rows: i32,
    /// Metres; at least [`MIN_CELL_SIZE`], as the engine floors it.
    pub cell_size: f32,
    /// AreaGridClearance as written, 0 where the struct has none.
    pub clearance: f32,
    /// A cell's point from its corner, across and up: as written, or half the cell size as written where absent or
    /// NaN.
    pub padding: f32,
    pub base: Point,
    /// Of unit length; (1, 0, 0) for one written too short to turn into one.
    pub normal: Point,
    /// A byte a cell, row by row.
    pub cells: Vec<u8>,
    /// A height a cell, in [`HEIGHT_UNIT`]s.
    pub heights: Vec<i16>,
    /// AreaGridSoundData, a byte a cell.
    pub sounds: Vec<i8>,
    /// AreaGridLightSubsetData8, a byte a cell, 255 for none; empty where the struct has no such list.
    pub light_subsets: Vec<u8>,
    /// AreaGridLightSubsetData16, read only where the struct has no 8-bit list (the engine tests the 8-bit list
    /// first, `Pathfinding::Grid::GetLightSubset` 0x00A49010); null in every file.
    pub light_subsets16: Vec<u16>,
    pub sector_size: i32,
    /// The coarse levels: the first, and the second where the sectors hold both; none where the sectors fit neither.
    pub levels: Vec<GridLevel>,
    /// EnvStatPhysData as written: the level's static physics, a cooked PhysX stream; empty where it has none.
    pub collision: Vec<u8>,
}

impl Grid {
    /// The walk grid of an AreaGridArea struct (`"NAVI"`): a layout's, or a placeable's patch's.
    pub fn of(area: &gff4::Struct<'_>) -> Self {
        let written_cell = area.f32(CELL_SIZE).unwrap_or(0.0);
        let mut grid = Self {
            columns: area.i32(COLUMNS).unwrap_or(0),
            rows: area.i32(ROWS).unwrap_or(0),
            cell_size: if written_cell < MIN_CELL_SIZE {
                MIN_CELL_SIZE
            } else {
                written_cell
            },
            clearance: area.f32(CLEARANCE).unwrap_or(0.0),
            padding: area.f32(PADDING).filter(|p| !p.is_nan()).unwrap_or(written_cell * 0.5),
            base: point(area, BASE),
            normal: normalized(point(area, NORMAL)),
            cells: area.list_bytes(CELLS, Type::U8).unwrap_or_default().to_vec(),
            heights: area
                .list_bytes(HEIGHTS, Type::S16)
                .unwrap_or_default()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b))
                .collect(),
            sounds: area
                .list_bytes(SOUND_DATA, Type::S8)
                .unwrap_or_default()
                .iter()
                .map(|b| *b as i8)
                .collect(),
            light_subsets: area.list_bytes(LIGHT_SUBSETS, Type::U8).unwrap_or_default().to_vec(),
            light_subsets16: Vec::new(),
            sector_size: area.i32(SECTOR_SIZE).unwrap_or(DEFAULT_SECTOR_SIZE),
            levels: Vec::new(),
            collision: area
                .child(COLLISION)
                .and_then(|c| c.list_bytes(COLLISION_DATA, Type::U8))
                .unwrap_or_default()
                .to_vec(),
        };
        if !area.has_list(LIGHT_SUBSETS) {
            grid.light_subsets16 = area
                .list_bytes(LIGHT_SUBSETS16, Type::U16)
                .unwrap_or_default()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| u16::from_le_bytes(*b))
                .collect();
        }
        let memory = area.list_bytes(MEMORY, Type::U8).unwrap_or_default();
        grid.levels = hierarchy::levels(&grid, area, memory);
        grid
    }
}

/// A level layout's walk grid. Returns `Ok(None)` for a valid GFF4 layout that legitimately has no walk grid
/// (such as cinematic-only layouts like `den510c`), and `Err` for corrupt or non-GFF4 bytes.
pub fn read_optional(arl: &[u8]) -> Result<Option<Grid>, ReadError> {
    let file = gff4::File::parse(arl)?;
    let Some(area) = file
        .root()
        .and_then(|r| r.child(PATHFIND_EXPORT))
        .and_then(|p| p.child(GRID_AREA))
    else {
        return Ok(None);
    };
    Ok(Some(Grid::of(&area)))
}

/// A level layout's walk grid. An error for bytes that are no GFF4 and for a layout with no grid (den510c has none).
pub fn read(arl: &[u8]) -> Result<Grid, ReadError> {
    let file = gff4::File::parse(arl)?;
    let area = file
        .root()
        .and_then(|r| r.child(PATHFIND_EXPORT))
        .and_then(|p| p.child(GRID_AREA))
        .ok_or_else(|| ReadError {
            at: file.data_offset(),
            what: "a level layout with no walk grid",
        })?;
    Ok(Grid::of(&area))
}

/// A placeable's patches, by state as the engine indexes them. An error for bytes that are no GFF4; a file with no top
/// struct has none.
pub fn patches(pwk: &[u8]) -> Result<Vec<Grid>, ReadError> {
    let file = gff4::File::parse(pwk)?;
    Ok(file
        .root()
        .and_then(|root| root.list(ROOM_LIST))
        .map_or_else(Vec::new, |list| {
            list.structs()
                .map(|state| state.child(GRID_AREA).map_or_else(Grid::default, |a| Grid::of(&a)))
                .collect()
        }))
}

/// `Vector3::Normalized` (0x00451A30): [`UNIT_X`] where the squared length is at most [`SHORT_SQUARED`], else the
/// vector over its length.
fn normalized(v: Point) -> Point {
    let squared = (v[0] * v[0]) + (v[1] * v[1]) + (v[2] * v[2]);
    if squared <= SHORT_SQUARED {
        return UNIT_X;
    }
    let inverse = 1.0 / squared.sqrt();
    [v[0] * inverse, v[1] * inverse, v[2] * inverse]
}

#[cfg(test)]
mod tests;
