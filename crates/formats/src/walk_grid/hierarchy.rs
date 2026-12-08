use crate::gff4;

use super::{Edge, Entrance, Grid, GridLevel, SECTOR_ENTRANCES, SECTOR_OFFSET, SECTORS, STEPS};

/// What a sector's offset gains from the first that is less than the one before (0x00A49DC0).
const WRAP: u32 = 0x10000;
/// A second level's block is this many first-level blocks a side.
const SECOND_LEVEL_SPAN: i64 = 2;
/// A second-level entrance's place is in this many parts of its block's side.
const SECOND_LEVEL_PARTS: i64 = 16;
/// A memory's parent byte that names no parent.
pub(super) const NO_PARENT: u8 = 0xFF;
/// An edge byte's low bits: the entrance in the neighbouring block; the high three are the direction.
const EDGE_ENTRANCE_BITS: u8 = 0x1F;
pub(super) const EDGE_DIRECTION_SHIFT: u8 = 5;

/// A sector as written: its offset into the memory and its count of entrances.
#[derive(Clone, Copy)]
struct Sector {
    offset: u32,
    entrances: u8,
}

/// The sectors, each offset [`WRAP`] more from the first that is less than the one before.
fn sectors(area: &gff4::Struct<'_>) -> Vec<Sector> {
    let Some(list) = area.list(SECTORS) else {
        return Vec::new();
    };
    let mut previous = 0;
    let mut wrapped = false;
    list.structs()
        .map(|s| {
            let offset = u32::from(s.u16(SECTOR_OFFSET).unwrap_or(0));
            wrapped |= offset < previous;
            previous = offset;
            Sector {
                offset: if wrapped { offset + WRAP } else { offset },
                entrances: s.u8(SECTOR_ENTRANCES).unwrap_or(0),
            }
        })
        .collect()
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
pub(super) fn levels(grid: &Grid, area: &gff4::Struct<'_>, memory: &[u8]) -> Vec<GridLevel> {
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
    let sectors = sectors(area);
    let count = sectors.len() as i64;
    let both = count == first + second;
    if count != first && !both {
        return Vec::new();
    }
    let Some((firsts, seconds)) = usize::try_from(first).ok().and_then(|f| sectors.split_at_checked(f)) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(if both { 2 } else { 1 });
    out.push(level(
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
    ));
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
    let (Some(sector), Some(at)) = (cut.sectors.get(block), block_place(cut, block)) else {
        return Vec::new();
    };
    let first = sector.offset as usize;
    let count = usize::from(sector.entrances);
    let edges = first + 2 * count;
    let Some(records) = memory.get(first..edges) else {
        return Vec::new();
    };
    let mut from = 0;
    records
        .as_chunks::<2>()
        .0
        .iter()
        .enumerate()
        .map(|(k, &[place, to])| {
            let (column, row) = cell_of(cut, at, place, size);
            // The k-th entrance's parent byte is k + 1 bytes before the first record.
            let parent = if cut.parents && first > k {
                Some(memory[first - k - 1]).filter(|&p| p != NO_PARENT)
            } else {
                None
            };
            let to = usize::from(to);
            let entrance_edges = (from..to)
                .map_while(|j| memory.get(edges + j).copied())
                .filter_map(|edge| edge_of(cut, at, edge))
                .collect();
            from = to;
            Entrance {
                column,
                row,
                edges: entrance_edges,
                parent,
            }
        })
        .collect()
}

fn edge_of(cut: &Cut<'_>, (x, y): (i64, i64), edge: u8) -> Option<Edge> {
    let [dx, dy] = STEPS[usize::from(edge >> EDGE_DIRECTION_SHIFT)];
    let (x, y) = (x + dx, y + dy);
    if x < 0 || y < 0 || x >= cut.columns || y >= cut.rows {
        return None;
    }
    let index = (y * cut.columns) + x;
    let entrance = edge & EDGE_ENTRANCE_BITS;
    (entrance < cut.sectors.get(index as usize)?.entrances).then_some(Edge {
        block: index as u32,
        entrance,
    })
}
