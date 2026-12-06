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
/// The sector size where the struct has no field 3094 (AbstractSectorSize): `MapAbstraction::Load` (0x00A4A9F0) reads it
/// by `ReadDword` with the default 0x10 it stores before the call (`mov dword ptr [esp+0x1c], 0x10` at 0x00A4AAA6).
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
/// What a sector's offset gains from the first that is less than the one before (0x00A49DC0).
const WRAP: u32 = 0x10000;
/// A second level's block is this many first-level blocks a side.
const SECOND_LEVEL_SPAN: i64 = 2;
/// A second-level entrance's place is in this many parts of its block's side.
const SECOND_LEVEL_PARTS: i64 = 16;
/// A memory's parent byte that names no parent.
const NO_PARENT: u8 = 0xFF;
/// An edge byte's low bits: the entrance in the neighbouring block; the high three are the direction.
const EDGE_ENTRANCE_BITS: u8 = 0x1F;
const EDGE_DIRECTION_SHIFT: u8 = 5;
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
        grid.levels = levels(&grid, &sectors(area), memory);
        grid
    }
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
    Ok(file.root().map_or_else(Vec::new, |root| {
        root.structs(ROOM_LIST)
            .iter()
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

/// A sector as written: its offset into the memory and its count of entrances.
#[derive(Clone, Copy)]
struct Sector {
    offset: u32,
    entrances: u8,
}

/// The sectors, each offset [`WRAP`] more from the first that is less than the one before.
fn sectors(area: &gff4::Struct<'_>) -> Vec<Sector> {
    let mut out: Vec<Sector> = area
        .structs(SECTORS)
        .iter()
        .map(|s| Sector {
            offset: u32::from(s.u16(SECTOR_OFFSET).unwrap_or(0)),
            entrances: s.u8(SECTOR_ENTRANCES).unwrap_or(0),
        })
        .collect();
    if let Some(first_less) = (1..out.len()).find(|&i| out[i].offset < out[i - 1].offset) {
        for sector in &mut out[first_less..] {
            sector.offset += WRAP;
        }
    }
    out
}

/// One level's cut of the grid: a block's side in cells, the blocks across and down, and its sectors.
struct Cut<'s> {
    block_cells: i64,
    columns: i64,
    rows: i64,
    sectors: &'s [Sector],
    /// Places in sixteenths of the block, not cells.
    second: bool,
    /// A first level under a second: each entrance's parent byte before the records.
    parents: bool,
}

/// `ceil(cells / side)` as the exe works it for a side above 0: `(cells + side - 1) / side`, truncated.
fn across(cells: i64, side: i64) -> i64 {
    (cells + side - 1) / side
}

/// The coarse levels: the first's blocks, then the second's where the sectors hold both. The counts are worked in 64
/// bits, so that a grid of any written size compares with the sectors' count as the exe's do, and none overflows.
fn levels(grid: &Grid, sectors: &[Sector], memory: &[u8]) -> Vec<GridLevel> {
    if grid.sector_size <= 0 {
        return Vec::new();
    }
    let size = i64::from(grid.sector_size);
    let (columns, rows) = (
        across(i64::from(grid.columns), size),
        across(i64::from(grid.rows), size),
    );
    let first = columns * rows;
    let (super_columns, super_rows) = (across(columns, SECOND_LEVEL_SPAN), across(rows, SECOND_LEVEL_SPAN));
    let second = super_columns * super_rows;
    let count = sectors.len() as i64;
    let both = count == first + second;
    if count != first && !both {
        return Vec::new();
    }
    let Some((firsts, seconds)) = usize::try_from(first).ok().and_then(|f| sectors.split_at_checked(f)) else {
        return Vec::new();
    };
    let mut out = vec![level(
        &Cut {
            block_cells: size,
            columns,
            rows,
            sectors: firsts,
            second: false,
            parents: both,
        },
        memory,
        size,
    )];
    if both {
        out.push(level(
            &Cut {
                block_cells: SECOND_LEVEL_SPAN * size,
                columns: super_columns,
                rows: super_rows,
                sectors: seconds,
                second: true,
                parents: false,
            },
            memory,
            size,
        ));
    }
    out
}

fn level(cut: &Cut<'_>, memory: &[u8], size: i64) -> GridLevel {
    GridLevel {
        block_cells: cut.block_cells as i32,
        columns: cut.columns as i32,
        rows: cut.rows as i32,
        blocks: (0..cut.sectors.len())
            .map(|block| entrances(cut, block, memory, size))
            .collect(),
    }
}

/// A block's column and row on its level; none for a level with no columns.
fn block_place(cut: &Cut<'_>, block: usize) -> Option<(i64, i64)> {
    let block = block as i64;
    Some((block.checked_rem(cut.columns)?, block.checked_div(cut.columns)?))
}

/// An entrance's cell from its place byte in a block at `(x, y)` of its level.
fn cell_of(cut: &Cut<'_>, (x, y): (i64, i64), place: u8, size: i64) -> (i32, i32) {
    let (left, top) = (x * cut.block_cells, y * cut.block_cells);
    let place = i64::from(place);
    let (column, row) = if cut.second {
        let parts = |v: i64| (cut.block_cells * v) / SECOND_LEVEL_PARTS;
        (left + parts(place >> 4), top + parts(place & 0x0F))
    } else {
        (left + place % size, top + place / size)
    };
    (column as i32, row as i32)
}

/// A block's entrances and their edges; none where its records run out of the memory.
fn entrances(cut: &Cut<'_>, block: usize, memory: &[u8], size: i64) -> Vec<Entrance> {
    let mut out = Vec::new();
    let (Some(sector), Some(at)) = (cut.sectors.get(block), block_place(cut, block)) else {
        return out;
    };
    let first = sector.offset as usize;
    let count = usize::from(sector.entrances);
    let edges = first + 2 * count;
    if edges > memory.len() {
        return out;
    }
    let mut from = 0;
    for k in 0..count {
        let (Some(&place), Some(&to)) = (memory.get(first + 2 * k), memory.get(first + 2 * k + 1)) else {
            break;
        };
        let (column, row) = cell_of(cut, at, place, size);
        // The parent bytes count back from the first record: the k-th entrance's is k + 1 bytes before it.
        let parent = if cut.parents && first > k {
            memory.get(first - k - 1).copied().filter(|&p| p != NO_PARENT)
        } else {
            None
        };
        let to = usize::from(to);
        let mut entrance = Entrance {
            column,
            row,
            edges: Vec::new(),
            parent,
        };
        for j in from..to {
            let Some(&edge) = memory.get(edges + j) else { break };
            let [dx, dy] = STEPS[usize::from(edge >> EDGE_DIRECTION_SHIFT)];
            let (x, y) = (at.0 + dx, at.1 + dy);
            let to_entrance = edge & EDGE_ENTRANCE_BITS;
            if x < 0 || y < 0 || x >= cut.columns || y >= cut.rows {
                continue;
            }
            let index = (y * cut.columns) + x;
            if cut
                .sectors
                .get(index as usize)
                .is_some_and(|s| to_entrance < s.entrances)
            {
                entrance.edges.push(Edge {
                    block: index as u32,
                    entrance: to_entrance,
                });
            }
        }
        from = to;
        out.push(entrance);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::LIST;
    use crate::level::test_file::{At, F32, Gff4, S8, S16, S32, STRUCT_REF, STRUCT_REFS, U8, U16, VECTOR3};

    /// The templates of a grid: the AreaGridArea, a sector and the static physics.
    struct Shapes {
        navi: u16,
        sector: u16,
        physics: u16,
    }

    /// The grid's templates, the AreaGridArea's at index `at` and the other two after it.
    fn shapes(b: &mut Gff4, at: u16) -> Shapes {
        let (sector, physics) = (at + 1, at + 2);
        let navi = b.template(
            *b"NAVI",
            &[
                (COLUMNS, S32, 0),
                (ROWS, S32, 0),
                (CELL_SIZE, F32, 0),
                (CLEARANCE, F32, 0),
                (BASE, VECTOR3, 0),
                (NORMAL, VECTOR3, 0),
                (CELLS, U8, LIST),
                (HEIGHTS, S16, LIST),
                (SECTOR_SIZE, S32, 0),
                (SECTORS, sector, STRUCT_REFS),
                (MEMORY, U8, LIST),
                (SOUND_DATA, S8, LIST),
                (LIGHT_SUBSETS16, U16, LIST),
                (COLLISION, physics, STRUCT_REF),
            ],
        );
        b.template(*b"SECT", &[(SECTOR_OFFSET, U16, 0), (SECTOR_ENTRANCES, U8, 0)]);
        b.template(*b"PHYS", &[(COLLISION_DATA, U8, LIST)]);
        Shapes { navi, sector, physics }
    }

    /// Sectors of (offset, entrances), added and listed in the grid.
    fn add_sectors(b: &mut Gff4, k: &Shapes, g: At, sectors: &[(u16, u8)]) {
        let added: Vec<At> = sectors
            .iter()
            .map(|&(offset, count)| {
                let s = b.add(k.sector);
                b.u16(s, SECTOR_OFFSET, offset);
                b.u8(s, SECTOR_ENTRANCES, count);
                s
            })
            .collect();
        b.structs(g, SECTORS, &added);
    }

    /// A grid of 4 by 2 cells of 0.5 m with a sector size of 2: two first-level blocks and one second-level block,
    /// three sectors. Block 0 has an entrance at its cell 3 whose one edge leads east to block 1's entrance 0 and
    /// whose parent is the second level's entrance 0; block 1 an entrance at its cell 0 with an edge back west and an
    /// edge north, off the level, left out; the second level's block an entrance at (8, 4) sixteenths.
    fn grid(b: &mut Gff4, k: &Shapes) -> At {
        let g = b.add(k.navi);
        b.i32(g, COLUMNS, 4);
        b.i32(g, ROWS, 2);
        b.f32(g, CELL_SIZE, 0.5);
        b.f32(g, CLEARANCE, 0.75);
        b.floats(g, BASE, &[-1.0, -2.0, 0.0]);
        b.floats(g, NORMAL, &[0.0, 0.0, 2.0]);
        b.list(g, CELLS, 8, &[1, 1, 9, 10, 1, 1, 1, 1]);
        let heights: Vec<u8> = [16i16, -16, 0, 0, 0, 0, 0, 32]
            .iter()
            .flat_map(|h| h.to_le_bytes())
            .collect();
        b.list(g, HEIGHTS, 8, &heights);
        b.list(g, SOUND_DATA, 8, &[0xFF, 5, 5, 5, 5, 5, 5, 0xFF]);
        b.list(g, LIGHT_SUBSETS16, 2, &[1, 0, 2, 0]);
        b.i32(g, SECTOR_SIZE, 2);
        // The memory: block 0's parent byte at 0, its record at 1 and 2 and its edge at 3; block 1's parent byte at 4,
        // its record at 5 and 6 and its edges at 7 and 8; the second level's record at 9 and 10.
        let (north, east, west) = (0u8, 1u8 << EDGE_DIRECTION_SHIFT, 3u8 << EDGE_DIRECTION_SHIFT);
        let memory = [0, 3, 1, east, NO_PARENT, 0, 2, west, north, 0x84, 0];
        b.list(g, MEMORY, memory.len() as u32, &memory);
        add_sectors(b, k, g, &[(1, 1), (5, 1), (9, 1)]);
        let p = b.add(k.physics);
        b.list(p, COLLISION_DATA, 3, b"NXS");
        b.child(g, COLLISION, p);
        g
    }

    /// A layout whose top struct holds the grid under EnvAreaPathfindExport.
    fn layout() -> Vec<u8> {
        let mut b = Gff4::new(*b"ARL ");
        // Templates by index: the top 0, the export 1, the grid's from 2.
        let top = b.template(*b"ARL ", &[(PATHFIND_EXPORT, 1, STRUCT_REF)]);
        let export = b.template(*b"PFEX", &[(GRID_AREA, 2, STRUCT_REF)]);
        let k = shapes(&mut b, 2);
        let t = b.add(top);
        let e = b.add(export);
        b.child(t, PATHFIND_EXPORT, e);
        let g = grid(&mut b, &k);
        b.child(e, GRID_AREA, g);
        b.bytes()
    }

    /// A grid made alone, its AreaGridArea the top struct, by `fill`.
    fn alone(fill: impl FnOnce(&mut Gff4, &Shapes, At)) -> Vec<u8> {
        let mut b = Gff4::new(*b"NAVI");
        let k = shapes(&mut b, 0);
        let g = b.add(k.navi);
        fill(&mut b, &k, g);
        b.bytes()
    }

    /// The grid's fields and its lists of cells shall read as written, the normal normalized, the padding half the
    /// cell where the struct has none, and the 16-bit light subsets read where it has no 8-bit list.
    #[test]
    fn a_grid_reads_its_cells() {
        let g = read(&layout()).expect("a grid");
        assert_eq!((g.columns, g.rows, g.cell_size, g.clearance), (4, 2, 0.5, 0.75));
        assert_eq!(g.padding, 0.25);
        assert_eq!(g.base, [-1.0, -2.0, 0.0]);
        assert_eq!(g.normal, [0.0, 0.0, 1.0]);
        assert_eq!(g.cells, [1, 1, 9, 10, 1, 1, 1, 1]);
        assert_eq!(g.heights, [16, -16, 0, 0, 0, 0, 0, 32]);
        assert_eq!(g.sounds, [-1, 5, 5, 5, 5, 5, 5, -1]);
        assert!(g.light_subsets.is_empty());
        assert_eq!(g.light_subsets16, [1, 2]);
        assert_eq!(g.collision, b"NXS");
    }

    /// The coarse levels shall decode as the exe decodes them: a first-level entrance at its block's cell, its parent
    /// byte, its edges to a neighbour's entrance, an edge off the level left out; a second-level entrance at its
    /// sixteenths of its block.
    #[test]
    fn the_coarse_levels_decode() {
        let g = read(&layout()).expect("a grid");
        assert_eq!(g.levels.len(), 2);
        let first = &g.levels[0];
        assert_eq!((first.block_cells, first.columns, first.rows), (2, 2, 1));
        assert_eq!(
            first.blocks[0],
            [Entrance {
                column: 1,
                row: 1,
                edges: vec![Edge { block: 1, entrance: 0 }],
                parent: Some(0),
            }]
        );
        assert_eq!(
            first.blocks[1],
            [Entrance {
                column: 2,
                row: 0,
                edges: vec![Edge { block: 0, entrance: 0 }],
                parent: None,
            }]
        );
        let second = &g.levels[1];
        assert_eq!((second.block_cells, second.columns, second.rows), (4, 1, 1));
        assert_eq!(
            second.blocks[0],
            [Entrance {
                column: 2,
                row: 1,
                edges: Vec::new(),
                parent: None,
            }]
        );
    }

    /// A cell size under the floor shall be raised to it, the padding still half the size as written; a normal of no
    /// length shall be (1, 0, 0); sectors that fit neither cut give no coarse levels.
    #[test]
    fn the_load_floors_the_cell_and_keeps_a_normal() {
        let bytes = alone(|b, _, g| {
            b.f32(g, CELL_SIZE, 0.004);
            b.i32(g, SECTOR_SIZE, 16);
            b.i32(g, COLUMNS, 32);
            b.i32(g, ROWS, 32);
        });
        let file = gff4::File::parse(&bytes).expect("a GFF4");
        let grid = Grid::of(&file.root().expect("a root"));
        assert_eq!(grid.cell_size, MIN_CELL_SIZE);
        assert_eq!(grid.padding, 0.002);
        assert_eq!(grid.normal, UNIT_X);
        assert!(grid.levels.is_empty());
    }

    /// A grid struct without the sector size shall read it as 16, the default the exe's load reads it with.
    /// [MapAbstraction::Load 0x00A4A9F0: 0x00A4AAA6]
    #[test]
    fn a_grid_without_its_sector_size_has_16() {
        let mut b = Gff4::new(*b"NAVI");
        let navi = b.template(*b"NAVI", &[(COLUMNS, S32, 0), (ROWS, S32, 0)]);
        let g = b.add(navi);
        b.i32(g, COLUMNS, 4);
        b.i32(g, ROWS, 2);
        let bytes = b.bytes();
        let file = gff4::File::parse(&bytes).expect("a GFF4");
        assert_eq!(Grid::of(&file.root().expect("a root")).sector_size, DEFAULT_SECTOR_SIZE);
    }

    /// A sector's offset less than the one before shall be taken 0x10000 further, and a sector whose records then run
    /// past the memory shall have no entrances.
    #[test]
    fn a_sector_past_the_memory_has_no_entrances() {
        let bytes = alone(|b, k, g| {
            b.i32(g, COLUMNS, 4);
            b.i32(g, ROWS, 2);
            b.i32(g, SECTOR_SIZE, 2);
            b.list(g, MEMORY, 3, &[0, 0, 0]);
            add_sectors(b, k, g, &[(1, 1), (0, 1)]);
        });
        let file = gff4::File::parse(&bytes).expect("a GFF4");
        let root = file.root().expect("a root");
        assert_eq!(sectors(&root)[1].offset, WRAP);
        let grid = Grid::of(&root);
        assert_eq!(grid.levels.len(), 1);
        assert_eq!(grid.levels[0].blocks[0].len(), 1);
        assert!(grid.levels[0].blocks[1].is_empty());
    }

    /// A placeable's patches shall be one a state in the file's order, a state without a grid a grid of nothing.
    #[test]
    fn patches_are_one_a_state() {
        let mut b = Gff4::new(*b"PWK ");
        // Templates by index: the top 0, a state 1, the grid's from 2.
        let top = b.template(*b"PWK ", &[(ROOM_LIST, 1, STRUCT_REFS)]);
        let state = b.template(*b"STAT", &[(GRID_AREA, 2, STRUCT_REF)]);
        let k = shapes(&mut b, 2);
        let t = b.add(top);
        let empty = b.add(state);
        let full = b.add(state);
        let g = grid(&mut b, &k);
        b.child(full, GRID_AREA, g);
        b.structs(t, ROOM_LIST, &[empty, full]);
        let states = patches(&b.bytes()).expect("patches");
        assert_eq!(states.len(), 2);
        assert_eq!(states[0], Grid::default());
        assert_eq!(states[1].cells.len(), 8);
    }

    /// A layout without a grid, and bytes cut short, shall be refused.
    #[test]
    fn what_has_no_grid_is_refused() {
        let mut b = Gff4::new(*b"ARL ");
        let top = b.template(*b"ARL ", &[(PATHFIND_EXPORT, 0, STRUCT_REF)]);
        b.add(top);
        assert!(read(&b.bytes()).is_err());
        assert!(read(&layout()[..24]).is_err());
        assert!(patches(&layout()[..24]).is_err());
    }
}
