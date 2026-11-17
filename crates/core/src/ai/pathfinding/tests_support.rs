//! Fixtures the pathfinding tests share.

use crate::ai::movement::path_search::Mover;
use crate::ai::movement::path_search::UseRing;
use crate::ai::pathfinding::grid::Grid;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::ai::pathfinding::map_abstraction::Entrance;
use crate::ai::pathfinding::map_abstraction::GridLevel;
use crate::ai::pathfinding::placeable_patch::WalkPatch;
use crate::ai::pathfinding::placement::Scene;
use crate::ai::pathfinding::request_path::PathSearch;
use crate::ai::pathfinding::request_path::Request;
use crate::ai::pathfinding::stopwatch::Clock;
use crate::math::Vec2;
use crate::random::Randoms;
use crate::world::placement::SafeProbe;
use std::collections::HashMap;
use std::sync::Arc;

/// FanSearch (0x0073DF70) on open ground: every ray passes, so only the grid and the jitter choose. The engine always
/// casts its rays ([`WalkGrid::fan_search_with`]); this is the tests' fixture for the search alone.
pub(crate) fn fan_search(
    g: &WalkGrid,
    start: Vec2,
    dir: Vec2,
    reach: f32,
    m: Mover,
    rng: &mut Randoms,
) -> Option<Vec2> {
    g.fan_search_with(start, dir, reach, m, rng, &|_| true, &|_| true)
}

impl WalkGrid {
    /// For the smoothing's and the stamps' tests.
    pub(crate) fn test_grid(bytes: Vec<u8>, side: i32) -> WalkGrid {
        make(bytes, side)
    }
}

/// Fixture: the test grids' padding, half their 0.5 m cell.
pub(crate) const TEST_PADDING: f32 = 0.25;
/// Fixture: the cells on a side of the step tests' grid.
pub(crate) const STEP_SIDE: i32 = 10;
/// Fixture: a cell inside it.
pub(crate) const FROM_CELL: (i32, i32) = (5, 5);
/// Fixture: the cell east of [`FROM_CELL`].
pub(crate) const EAST_CELL: (i32, i32) = (5, 6);

/// Fixture: a padding of a whole cell.
pub(crate) const WIDE_PADDING: f32 = 0.5;

pub(crate) fn make(bytes: Vec<u8>, side: i32) -> WalkGrid {
    let count = (side * side) as usize;
    WalkGrid {
        columns: side,
        rows: side,
        cell: 0.5,
        padding: TEST_PADDING,
        base: Vec2::ZERO,
        base_z: 0.0,
        bytes,
        sounds: Arc::new(Vec::new()),
        light_subsets: Arc::new(Vec::new()),
        heights: Arc::new(vec![0; count]),
        height_unit: 0.0,
        clearance: 0.0,
        levels: Arc::new(Vec::new()),
        stampers: HashMap::new(),
        placeables: HashMap::new(),
        trap_detected: Default::default(),
        areas_of_effect: HashMap::new(),
        creatures: crate::ai::pathfinding::stamps::Creatures::default(),
        clock: Clock::default(),
    }
}

/// A grid of `rows` by `columns` whose cell i holds byte i, for `CellKind`'s (0x00A49070) tests.
pub(crate) fn counted(rows: i32, columns: i32) -> WalkGrid {
    let mut g = make((0..(rows * columns) as u8).collect(), rows);
    g.rows = rows;
    g.columns = columns;
    g
}

/// A grid of `rows` by `columns` whose cell i has stored height `heights[i]`, a stored unit being 0.0625 m (the
/// double `CellHeight` multiplies by, 0x00B4A148).
pub(crate) fn heighted(rows: i32, columns: i32, heights: Vec<i16>) -> WalkGrid {
    let mut g = make(vec![0u8; (rows * columns) as usize], rows);
    g.rows = rows;
    g.columns = columns;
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

/// A grid of [`STEP_SIDE`] square, all kind 0, with heights in sixteenths of a metre (the 0.0625 of
/// `CellHeightDifference` 0x00A49320, 0x00A49391).
pub(crate) fn stepped_grid() -> WalkGrid {
    let mut g = make(vec![0u8; (STEP_SIDE * STEP_SIDE) as usize], STEP_SIDE);
    g.height_unit = 0.0625;
    g
}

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
    let mut g = make(vec![0u8; 625], 25);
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
            vec![Entrance {
                column,
                row,
                edges,
                parent: -1,
            }]
        })
        .collect();
    g.levels = Arc::new(vec![GridLevel {
        block_cells: 5,
        columns: 5,
        rows: 5,
        blocks,
    }]);
    g
}

/// A 15 by 15 open grid, its first level 3 by 3 blocks of 5 cells: block 0's one entrance has an edge to block 1's
/// entrance `through`, which has an edge to block 2's one entrance; block 1's entrances sit at `middle`, in order.
/// The other blocks have none.
pub(crate) fn three_blocks(middle: &[(i32, i32)], through: u8) -> WalkGrid {
    let mut g = make(vec![0u8; 225], 15);
    let entrance = |(row, column): (i32, i32), edges: Vec<(u32, u8)>| Entrance {
        column,
        row,
        edges,
        parent: -1,
    };
    let mut blocks: Vec<Vec<Entrance>> = vec![Vec::new(); 9];
    blocks[0] = vec![entrance((2, 4), vec![(1, through)])];
    blocks[1] = middle
        .iter()
        .enumerate()
        .map(|(k, &cell)| {
            let edges = if k == usize::from(through) {
                vec![(0, 0), (2, 0)]
            } else {
                Vec::new()
            };
            entrance(cell, edges)
        })
        .collect();
    blocks[2] = vec![entrance((2, 10), vec![(1, through)])];
    g.levels = Arc::new(vec![GridLevel {
        block_cells: 5,
        columns: 3,
        rows: 3,
        blocks,
    }]);
    g
}

/// A one-cell patch whose cell lands under the point `at` + (0.25, 0.25) of a 0.5 m grid.
pub(crate) fn one_cell_patch() -> WalkPatch {
    WalkPatch {
        columns: 1,
        rows: 1,
        cell: 0.5,
        base: Vec2::ZERO,
        padding: 0.25,
        cells: vec![1],
    }
}

/// Fixture: the placeable's place in the use-spot tests.
pub(crate) const PLACE: Vec2 = Vec2::new(5.0, 5.0);

/// Fixture: a user of PersonalSpace 0.5 and a placeable of no InteractRadius that is no door.
pub(crate) fn plain_ring() -> UseRing {
    UseRing {
        personal_space: 0.5,
        interact: 0.0,
        door: false,
        area_transition: false,
        retry: false,
        circle: crate::world::doors::no_patch_radius(0.5),
    }
}

/// The use spot of a placeable at [`PLACE`] for a user `dz` above it, no scene and an empty probe.
pub(crate) fn spot_of(
    g: &WalkGrid,
    patch: &WalkPatch,
    facing: Vec2,
    user: Vec2,
    dz: f32,
    ring: UseRing,
    sees: &dyn Fn(Vec2) -> bool,
) -> Option<Vec2> {
    g.melee_ring_spot(
        Some(patch),
        PLACE.extend(0.0),
        facing,
        user.extend(dz),
        ring,
        sees,
        None,
        &SafeProbe::default(),
    )
}

pub(crate) fn near(a: Option<Vec2>, b: Vec2) -> bool {
    a.is_some_and(|a| (a - b).length() < 1e-4)
}

/// Fixture: a trap placeable's id.
pub(crate) const TRAP: u32 = 7;
/// Fixture: a second trap's id.
pub(crate) const OTHER_TRAP: u32 = 8;

/// Fixture: where a trap stands, over [`TRAP_CELL`] of the ten by ten grid of half-metre cells.
pub(crate) const TRAP_AT: Vec2 = Vec2::new(2.0, 2.0);
/// Fixture: the grid cell (row, column) a one-cell patch at [`TRAP_AT`] covers.
pub(crate) const TRAP_CELL: (i32, i32) = (4, 4);

/// Fixture: the test grid's bytes.
pub(crate) const TRAP_GRID_CELLS: usize = 100;
/// Fixture: the test grid's row length.
pub(crate) const TRAP_GRID_COLUMNS: i32 = 10;

/// A strip of `n` second-level blocks, each 2 by 2 first-level blocks of 4 cells (8 by 8 cells), a grid of 8n by 8
/// cells. Each second-level block has two entrances, 0 for the upper chain of the strip and 1 for the lower, and
/// edges to the same entrance of the blocks either side. The first level is two rows of 2n blocks, an entrance
/// each, chained along its row (the upper's entrances' parent 0, the lower's 1), with a link between the rows at
/// either end only. The upper chain's first-level entrances are on cells of kind 6, which cost a step onto them
/// (twice the block side more), so where the first level is free to choose it takes the lower chain.
pub(crate) fn strip(n: i32) -> WalkGrid {
    let columns = 8 * n;
    let mut g = make(Vec::new(), 0);
    (g.columns, g.rows) = (columns, 8);
    g.bytes = vec![0u8; (columns * 8) as usize];
    g.heights = Arc::new(vec![0; (columns * 8) as usize]);
    let wide = 2 * n;
    let block = |c: i32, r: i32| (c + wide * r) as u32;
    let first: Vec<Vec<Entrance>> = (0..2 * wide)
        .map(|b| {
            let (c, r) = (b % wide, b / wide);
            let mut edges = Vec::new();
            if c > 0 {
                edges.push((block(c - 1, r), 0u8));
            }
            if c + 1 < wide {
                edges.push((block(c + 1, r), 0u8));
            }
            if c == 0 || c == wide - 1 {
                edges.push((block(c, 1 - r), 0u8));
            }
            let (row, column) = (4 * r + 1, 4 * c + 2);
            if r == 0 && c > 0 && c < wide - 1 {
                g.bytes[(row * columns + column) as usize] = 6;
            }
            vec![Entrance {
                column,
                row,
                edges,
                parent: r,
            }]
        })
        .collect();
    let second: Vec<Vec<Entrance>> = (0..n as u32)
        .map(|k| {
            (0..2u8)
                .map(|e| {
                    let edges = [k.checked_sub(1), (k + 1 < n as u32).then_some(k + 1)]
                        .into_iter()
                        .flatten()
                        .map(|b| (b, e))
                        .collect();
                    Entrance {
                        column: 8 * k as i32 + 4,
                        row: 4 * e as i32 + 1,
                        edges,
                        parent: -1,
                    }
                })
                .collect()
        })
        .collect();
    g.levels = Arc::new(vec![
        GridLevel {
            block_cells: 4,
            columns: wide,
            rows: 2,
            blocks: first,
        },
        GridLevel {
            block_cells: 8,
            columns: n,
            rows: 1,
            blocks: second,
        },
    ]);
    g
}

/// Fixture: a grid of two levels, the first 4 blocks by 2 (super blocks 2 by 1: blocks 0, 1, 4 and 5 under super
/// block 0, 2, 3, 6 and 7 under 1). Block 0's entrance 0 has edges to `edges`; each block's entrances have the
/// parent bytes `parents[block]`.
pub(crate) fn successors_grid(edges: Vec<(u32, u8)>, parents: [&[i32]; 8]) -> WalkGrid {
    let mut g = make(vec![0u8; 256], 16);
    let entrance = |parent: i32, edges: Vec<(u32, u8)>| Entrance {
        column: 1,
        row: 1,
        edges,
        parent,
    };
    let mut first: Vec<Vec<Entrance>> = parents
        .iter()
        .map(|ps| ps.iter().map(|&p| entrance(p, Vec::new())).collect())
        .collect();
    first[0].insert(0, entrance(0, edges));
    g.levels = Arc::new(vec![
        GridLevel {
            block_cells: 4,
            columns: 4,
            rows: 2,
            blocks: first,
        },
        GridLevel {
            block_cells: 8,
            columns: 2,
            rows: 1,
            blocks: vec![vec![entrance(-1, Vec::new()); 2]; 2],
        },
    ]);
    g
}

/// Fixture: the first level's block side in cells for the super cost's tests.
pub(crate) const SUPER_TEST_BLOCK_CELLS: i32 = 4;

/// A 10 by 10 open grid with a first level of [`SUPER_TEST_BLOCK_CELLS`]-cell blocks (no entrances: the cost reads only
/// the side and the cells).
pub(crate) fn super_cost_grid() -> WalkGrid {
    let mut g = make(vec![0u8; 100], 10);
    g.levels = Arc::new(vec![GridLevel {
        block_cells: SUPER_TEST_BLOCK_CELLS,
        columns: 3,
        rows: 3,
        blocks: Vec::new(),
    }]);
    g
}

/// Fixture: the first level's block side in cells for the first-level cost's tests.
pub(crate) const FIRST_TEST_BLOCK_CELLS: i32 = 5;
/// Fixture: a block with one entrance.
pub(crate) const ONE_ENTRANCE: u32 = 0;
/// Fixture: a block with two entrances.
pub(crate) const TWO_ENTRANCES: u32 = 1;

/// A 10 by 10 open grid, its first level 2 by 2 blocks of [`FIRST_TEST_BLOCK_CELLS`]: [`ONE_ENTRANCE`] with one
/// entrance, the others with two.
pub(crate) fn first_cost_grid() -> WalkGrid {
    let mut g = make(vec![0u8; 100], 10);
    let entrance = Entrance {
        column: 0,
        row: 0,
        edges: Vec::new(),
        parent: -1,
    };
    let mut blocks = vec![vec![entrance.clone(); 2]; 4];
    blocks[ONE_ENTRANCE as usize] = vec![entrance];
    g.levels = Arc::new(vec![GridLevel {
        block_cells: FIRST_TEST_BLOCK_CELLS,
        columns: 2,
        rows: 2,
        blocks,
    }]);
    g
}

/// A mover whose PersonalSpace is the cell's: its stamp radius (0.6 of it) is under the cell, not wide.
pub(crate) fn narrow_mover(g: &WalkGrid) -> Mover {
    Mover {
        size: g.cell,
        class: 0,
        budget: None,
    }
}

/// A mover whose PersonalSpace is two cells: its stamp radius (0.6 of it) is over the cell, wide.
pub(crate) fn wide_mover(g: &WalkGrid) -> Mover {
    Mover {
        size: 2.0 * g.cell,
        class: 0,
        budget: None,
    }
}

pub(crate) fn block_at(g: &WalkGrid, column: i32, row: i32) -> u32 {
    (column + g.levels[0].columns * row) as u32
}

/// One RequestPath call of a walk no creature makes, the far-goal byte clear.
pub(crate) fn request_once(
    g: &WalkGrid,
    search: &mut Option<PathSearch>,
    from: Vec2,
    to: Vec2,
    scene: Option<&dyn Scene>,
) -> Request {
    g.request(
        search,
        from,
        to,
        Mover::default(),
        Some(0),
        &|_| false,
        scene,
        None,
        &mut Randoms::default(),
    )
}

/// The strip's upper first-level blocks `from..=to` (block c of the upper row is block c), each at entrance 0.
pub(crate) fn upper(range: std::ops::RangeInclusive<u32>) -> Vec<(u32, u8)> {
    range.map(|b| (b, 0)).collect()
}

pub(crate) fn class(class: u8) -> Mover {
    Mover {
        class,
        ..Mover::default()
    }
}
