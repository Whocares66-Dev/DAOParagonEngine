//! Walk grid fixtures, coarse graphs, and cell access.

use super::{Arc, Entrance, Grid, GridLevel, Vec2, WalkGrid};

impl WalkGrid {
    /// For the smoothing's and the stamps' tests.
    pub(crate) fn test_grid(bytes: Vec<u8>, side: i32) -> Self {
        make(bytes, side)
    }
}

/// Fixture: the test grids' padding, half their 0.5 m cell.
pub(crate) const TEST_PADDING: f32 = 0.25;

/// A `side` square grid of half-metre cells holding `bytes`, a cell a byte row by row, flat, padded by
/// [`TEST_PADDING`], as the host hands one over ([`WalkGrid::new`]).
pub(crate) fn make(bytes: Vec<u8>, side: i32) -> WalkGrid {
    WalkGrid::new(Grid {
        columns: side,
        rows: side,
        cell_size: 0.5,
        padding: TEST_PADDING,
        cells: bytes,
        heights: vec![0; (side * side) as usize],
        levels: vec![whole(side)],
        ..Grid::default()
    })
}

/// Fixture: one first-level block over a grid of `side` cells, of one entrance, so every cell is in its one region and
/// both ends of a walk are one node: the walk is one fine search (`Pathfinder::Setup` 0x00A4D8E0's 7).
pub(crate) fn whole(side: i32) -> GridLevel {
    coarse_level(side, 1, 1, vec![vec![entrance((0, 0), Vec::new())]])
}

/// An entrance at a cell (row, column) with its edges, under no second-level entrance.
pub(crate) fn entrance((row, column): (i32, i32), edges: Vec<(u32, u8)>) -> Entrance {
    Entrance {
        column,
        row,
        edges,
        parent: crate::ai::pathfinding::map_abstraction::NO_PARENT_ENTRANCE,
    }
}

/// A coarse level of `columns` by `rows` blocks of `block_cells` a side.
pub(crate) fn coarse_level(block_cells: i32, columns: i32, rows: i32, blocks: Vec<Vec<Entrance>>) -> GridLevel {
    GridLevel {
        block_cells,
        columns,
        rows,
        blocks,
    }
}

/// A grid of `rows` by `columns` whose cell i has stored height `heights[i]`, a stored unit being 0.0625 m (the
/// double `CellHeight` multiplies by, 0x00B4A148).
pub(crate) fn heighted(rows: i32, columns: i32, heights: Vec<i16>) -> WalkGrid {
    let mut g = grid_of(rows, columns, vec![0u8; (rows * columns) as usize]);
    g.heights = Arc::new(heights);
    g.height_unit = 0.0625;
    g
}

/// A grid as the host hands it over ([`WalkGrid::new`]): 2 rows by 3 columns of half-metre cells, its base point
/// (100, 10, 5), its padding an eighth of a metre, heights in sixteenths of a metre, for `CellPosition`'s tests.
pub(crate) fn placed(heights: Vec<i16>) -> WalkGrid {
    WalkGrid::new(Grid {
        columns: 3,
        rows: 2,
        cell_size: 0.5,
        base: Vec2::new(100.0, 10.0),
        base_z: 5.0,
        cells: vec![0; 6],
        heights,
        height_unit: 0.0625,
        padding: 0.125,
        ..Grid::default()
    })
}

/// [`placed`] with cell (row, column) at stored height (row * 3 + column + 1) * 16: r * 3 + c + 1 metres.
pub(crate) fn placed_counted() -> WalkGrid {
    placed((1..=6).map(|i| i * 16).collect())
}

/// A 10 by 10 grid of 0.5 m cells, all kind 0 but a wall of kind 7 across column 5 from row 2 up,
/// and one kind 7 cell a creature stands on at (2, 2).
pub(crate) fn grid() -> WalkGrid {
    let mut bytes = vec![0u8; 100];
    for row in 2..10 {
        bytes[row * 10 + 5] = 7;
    }
    bytes[2 * 10 + 2] = 7;
    make(bytes, 10)
}

/// Fixture: the side of an open grid, in cells.
pub(crate) const OPEN_SIDE: i32 = 40;
/// Fixture: the row the walkers stand in and the column the fan search starts from, the grid's middle.
pub(crate) const MIDDLE: i32 = OPEN_SIDE / 2;

/// Fixture: a cell kind that blocks (a wall's, 9).
pub(crate) const BLOCKED_KIND: u8 = 9;

/// Sets a cell's height in sixteenths of a metre.
pub(crate) fn set_height(g: &mut WalkGrid, (r, c): (i32, i32), sixteenths: i16) {
    let mut heights = g.heights.as_ref().clone();
    heights[(r * g.columns + c) as usize] = sixteenths;
    g.heights = Arc::new(heights);
}

/// A row of five 5-cell blocks over a 25 by 25 grid, each with one region whose entrance is the middle of its edge
/// toward the next (the coarse level of the engine's file in the small): a coarse route runs through the blocks'
/// entrances in order. Entrance cells are (row 2, column 7), (2, 12) and (2, 17) for the middle three; the end blocks'
/// are the start's and the goal's own cells.
pub(crate) fn row_of_blocks() -> WalkGrid {
    let mut g = open_of(25);
    let cells = [(2, 2), (2, 7), (2, 12), (2, 17), (2, 22)];
    let blocks: Vec<Vec<Entrance>> = (0..25u32)
        .map(|b| {
            let (row, column): (i32, i32) = if b < 5 {
                cells[b as usize]
            } else {
                (2 + 5 * (b as i32 / 5), 2 + 5 * (b as i32 % 5))
            };
            let edges = if b < 5 {
                [b.checked_sub(1), (b < 4).then_some(b + 1)]
                    .into_iter()
                    .flatten()
                    .map(|n| (n, 0u8))
                    .collect()
            } else {
                Vec::new()
            };
            vec![entrance((row, column), edges)]
        })
        .collect();
    g.levels = Arc::new(vec![coarse_level(5, 5, 5, blocks)]);
    g
}

/// [`row_of_blocks`] walled off along column 8 by walls (kind 8), with, where `door` is `(kind, gap)`, rows 2 and 3 of
/// the wall made that kind (7 a shut door, 1 open) and row `gap` (when not 0) a hole of kind 1.
pub(crate) fn walled(door: Option<(i32, i32)>) -> WalkGrid {
    let mut g = row_of_blocks();
    for r in 0..25 {
        g.set_kind(r, 8, 8);
    }
    if let Some((open, gap)) = door {
        g.set_kind(2, 8, open as u8);
        g.set_kind(3, 8, open as u8);
        if gap > 0 {
            g.set_kind(gap, 8, 1);
        }
    }
    g
}

/// Every cell's byte, row by row.
pub(crate) fn cell_bytes(g: &WalkGrid) -> Vec<u8> {
    g.bytes.clone()
}

/// Cell `i`'s byte.
pub(crate) fn byte(g: &WalkGrid, i: usize) -> u8 {
    g.bytes[i]
}

/// Cell `i`'s byte set to `b`.
pub(crate) fn set_byte(g: &mut WalkGrid, i: usize, b: u8) {
    g.bytes[i] = b;
}

/// A grid of `rows` by `columns` holding `bytes`, a cell a byte row by row.
pub(crate) fn grid_of(rows: i32, columns: i32, bytes: Vec<u8>) -> WalkGrid {
    let mut g = make(bytes, rows);
    g.rows = rows;
    g.columns = columns;
    g.levels = Arc::new(vec![whole(rows.max(columns))]);
    g
}

/// A 10 by 10 open grid of half-metre cells, flat.
pub(crate) fn open() -> WalkGrid {
    open_of(10)
}

/// An open grid of `side` square.
pub(crate) fn open_of(side: i32) -> WalkGrid {
    make(vec![0u8; (side * side) as usize], side)
}

/// A cell's middle in x and y.
pub(crate) fn centre(g: &WalkGrid, row: i32, column: i32) -> Vec2 {
    g.centre(row, column).xy()
}
