//! Fixtures for the independent grid and search contracts.
pub(crate) use crate::Mover;
pub(crate) use crate::grid::{Grid, WalkGrid};
pub(crate) use crate::map_abstraction::{Entrance, GridLevel};
pub(crate) use crate::placement::{SafeProbe, Scene};
pub(crate) use crate::request_path::{Answer, PathSearch, Request};
pub(crate) use crate::stopwatch::Clock;
pub(crate) use paragon_math::math::{Vec2, Vec3};
pub(crate) use paragon_math::random::Randoms;
pub(crate) use std::collections::HashMap;
pub(crate) use std::sync::Arc;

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

pub(crate) const TEST_PADDING: f32 = 0.25;

pub(crate) const STEP_SIDE: i32 = 10;

pub(crate) const FROM_CELL: (i32, i32) = (5, 5);

pub(crate) const EAST_CELL: (i32, i32) = (5, 6);

pub(crate) const WIDE_PADDING: f32 = 0.5;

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

pub(crate) fn entrance((row, column): (i32, i32), edges: Vec<(u32, u8)>) -> Entrance {
    Entrance {
        column,
        row,
        edges,
        parent: crate::map_abstraction::NO_PARENT_ENTRANCE,
    }
}

pub(crate) fn coarse_level(block_cells: i32, columns: i32, rows: i32, blocks: Vec<Vec<Entrance>>) -> GridLevel {
    GridLevel {
        block_cells,
        columns,
        rows,
        blocks,
    }
}

pub(crate) fn counted(rows: i32, columns: i32) -> WalkGrid {
    grid_of(rows, columns, (0..(rows * columns) as u8).collect())
}

pub(crate) fn heighted(rows: i32, columns: i32, heights: Vec<i16>) -> WalkGrid {
    let mut g = grid_of(rows, columns, vec![0u8; (rows * columns) as usize]);
    g.heights = Arc::new(heights);
    g.height_unit = 0.0625;
    g
}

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

pub(crate) fn placed_counted() -> WalkGrid {
    placed((1..=6).map(|i| i * 16).collect())
}

pub(crate) fn grid() -> WalkGrid {
    let mut bytes = vec![0u8; 100];
    for row in 2..10 {
        bytes[row * 10 + 5] = 7;
    }
    bytes[2 * 10 + 2] = 7;
    make(bytes, 10)
}

pub(crate) const OPEN_SIDE: i32 = 40;

pub(crate) const MIDDLE: i32 = OPEN_SIDE / 2;

pub(crate) const BLOCKED_KIND: u8 = 9;

pub(crate) fn stepped_grid() -> WalkGrid {
    let mut g = open_of(STEP_SIDE);
    g.height_unit = 0.0625;
    g
}

pub(crate) fn set_height(g: &mut WalkGrid, (r, c): (i32, i32), sixteenths: i16) {
    let mut heights = g.heights.as_ref().clone();
    heights[(r * g.columns + c) as usize] = sixteenths;
    g.heights = Arc::new(heights);
}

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

pub(crate) fn three_blocks(middle: &[(i32, i32)], through: u8) -> WalkGrid {
    let mut g = open_of(15);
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
    g.levels = Arc::new(vec![coarse_level(5, 3, 3, blocks)]);
    g
}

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
                parent: r as u8,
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
                    entrance((4 * e as i32 + 1, 8 * k as i32 + 4), edges)
                })
                .collect()
        })
        .collect();
    g.levels = Arc::new(vec![coarse_level(4, wide, 2, first), coarse_level(8, n, 1, second)]);
    g
}

pub(crate) fn successors_grid(edges: Vec<(u32, u8)>, parents: [&[i32]; 8]) -> WalkGrid {
    let mut g = open_of(16);
    // A parent of -1 in the tables is the byte 0xFF, none.
    let entrance = |parent: i32, edges: Vec<(u32, u8)>| Entrance {
        column: 1,
        row: 1,
        edges,
        parent: parent as u8,
    };
    let mut first: Vec<Vec<Entrance>> = parents
        .iter()
        .map(|ps| ps.iter().map(|&p| entrance(p, Vec::new())).collect())
        .collect();
    first[0].insert(0, entrance(0, edges));
    g.levels = Arc::new(vec![
        coarse_level(4, 4, 2, first),
        coarse_level(8, 2, 1, vec![vec![entrance(-1, Vec::new()); 2]; 2]),
    ]);
    g
}

pub(crate) const SUPER_TEST_BLOCK_CELLS: i32 = 4;

pub(crate) fn super_cost_grid() -> WalkGrid {
    let mut g = open_of(10);
    g.levels = Arc::new(vec![coarse_level(SUPER_TEST_BLOCK_CELLS, 3, 3, Vec::new())]);
    g
}

pub(crate) const FIRST_TEST_BLOCK_CELLS: i32 = 5;

pub(crate) const ONE_ENTRANCE: u32 = 0;

pub(crate) const TWO_ENTRANCES: u32 = 1;

pub(crate) fn first_cost_grid() -> WalkGrid {
    let mut g = open_of(10);
    let mut blocks = vec![vec![entrance((0, 0), Vec::new()); 2]; 4];
    blocks[ONE_ENTRANCE as usize].truncate(1);
    g.levels = Arc::new(vec![coarse_level(FIRST_TEST_BLOCK_CELLS, 2, 2, blocks)]);
    g
}

pub(crate) fn narrow_mover(g: &WalkGrid) -> Mover {
    Mover {
        size: g.cell,
        class: 0,
        budget: None,
    }
}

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

pub(crate) fn request_once(
    g: &WalkGrid,
    search: &mut Option<PathSearch>,
    from: Vec2,
    to: Vec2,
    scene: Option<&dyn Scene>,
) -> Request {
    PathAsk {
        scene,
        ..PathAsk::plain(from, to)
    }
    .on(g, search, &mut Randoms::default())
}

pub(crate) struct PathAsk<'a> {
    pub(crate) from: Vec2,
    pub(crate) to: Vec2,
    pub(crate) mover: Mover,
    pub(crate) follower: Option<usize>,
    pub(crate) far: &'a dyn Fn(Vec2) -> bool,
    pub(crate) scene: Option<&'a dyn Scene>,
    pub(crate) probe: Option<&'a SafeProbe>,
}

pub(crate) fn upper(range: std::ops::RangeInclusive<u32>) -> Vec<(u32, u8)> {
    range.map(|b| (b, 0)).collect()
}

pub(crate) fn class(class: u8) -> Mover {
    Mover {
        class,
        ..Mover::default()
    }
}

// The mover's: a controller on a path, the frame it is updated with, one update.

pub(crate) fn grid_of(rows: i32, columns: i32, bytes: Vec<u8>) -> WalkGrid {
    let mut g = make(bytes, rows);
    g.rows = rows;
    g.columns = columns;
    g.levels = Arc::new(vec![whole(rows.max(columns))]);
    g
}

pub(crate) fn filled(rows: i32, columns: i32, byte: u8) -> WalkGrid {
    grid_of(rows, columns, vec![byte; (rows * columns) as usize])
}

pub(crate) fn offset_grid() -> WalkGrid {
    let mut g = open_of(2);
    g.base = Vec2::new(100.0, 10.0);
    g.padding = 0.1;
    g
}

pub(crate) fn open() -> WalkGrid {
    open_of(10)
}

pub(crate) fn open_of(side: i32) -> WalkGrid {
    make(vec![0u8; (side * side) as usize], side)
}

pub(crate) fn centre(g: &WalkGrid, row: i32, column: i32) -> Vec2 {
    g.centre(row, column).xy()
}

pub(crate) struct Ground {
    pub(crate) ground: f32,
    pub(crate) sphere_clear: bool,
    pub(crate) walks: bool,
}

impl Ground {
    pub(crate) fn flat(ground: f32) -> Self {
        Self {
            ground,
            sphere_clear: true,
            walks: true,
        }
    }
}

impl Scene for Ground {
    fn ground_height(&self, _: Vec3) -> f32 {
        self.ground
    }
    fn segment_clear_except_creatures(&self, _: Vec3, _: Vec3) -> bool {
        true
    }
    fn walk_line(&self, _: Vec3, _: Vec3, _: f32, _: f32, _: f32) -> bool {
        self.walks
    }
    fn location_ray_clear(&self, probe: &SafeProbe, at: Vec3) -> bool {
        probe.creatures_clear(at.xy())
    }
    fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
        self.sphere_clear
    }
}

pub(crate) fn answers(g: &WalkGrid, from: Vec2, to: Vec2, scene: Option<&dyn Scene>) -> String {
    let mut search: Option<PathSearch> = None;
    let mut out = String::new();
    for _ in 0..200 {
        let letter = match request_once(g, &mut search, from, to, scene).answer {
            Answer::Searching => 'S',
            Answer::Path { done: false, .. } => 'P',
            Answer::Path { done: true, .. } => 'D',
            Answer::NoPath => 'N',
            Answer::Barred(_) => 'B',
            Answer::Found => break,
        };
        out.push(letter);
        if letter != 'S' && letter != 'P' {
            break;
        }
    }
    out
}

pub(crate) fn sized_grid(columns: i32, rows: i32, cell: f32) -> WalkGrid {
    WalkGrid::new(Grid {
        columns,
        rows,
        cell_size: cell,
        ..Default::default()
    })
}

pub(crate) fn two_ways(upper: (i32, i32), lower: (i32, i32)) -> WalkGrid {
    let mut g = open_of(15);
    let mut blocks: Vec<Vec<Entrance>> = vec![Vec::new(); 9];
    blocks[0] = vec![entrance((2, 4), vec![(1, 0), (1, 1)])];
    blocks[1] = vec![
        entrance(upper, vec![(0, 0), (2, 0)]),
        entrance(lower, vec![(0, 0), (2, 0)]),
    ];
    blocks[2] = vec![entrance((2, 10), vec![(1, 0), (1, 1)])];
    g.levels = Arc::new(vec![coarse_level(5, 3, 3, blocks)]);
    g
}

pub(crate) fn blocks_under_parent(columns: i32, rows: i32, second_columns: Option<i32>, parent: u32) -> Vec<u32> {
    let mut g = open_of(16);
    let count = (columns * rows) as u32;
    let entrance = |edges: Vec<(u32, u8)>| Entrance {
        column: 1,
        row: 1,
        edges,
        parent: 0,
    };
    let mut first: Vec<Vec<Entrance>> = (0..count).map(|_| vec![entrance(Vec::new())]).collect();
    first[0][0].edges = (0..count).map(|b| (b, 0)).collect();
    let mut levels = vec![coarse_level(4, columns, rows, first)];
    if let Some(second_columns) = second_columns {
        levels.push(coarse_level(8, second_columns, (rows + 1) / 2, Vec::new()));
    }
    g.levels = Arc::new(levels);
    let mask = HashMap::from([(parent, 1)]);
    g.get_successors((0, 0), Some(&mask))
        .into_iter()
        .map(|(b, _)| b)
        .collect()
}

pub(crate) fn route_points(g: &WalkGrid, from: (i32, i32), to: (i32, i32)) -> Option<Vec<Vec3>> {
    g.find_route(
        g.centre(from.0, from.1).xy(),
        g.centre(to.0, to.1).xy(),
        Mover::default(),
    )
    .map(|t| t.points)
}

pub(crate) fn super_places(g: &WalkGrid) -> Vec<(i32, i32)> {
    (0..g.levels[1].blocks.len() as u32)
        .flat_map(|b| (0..g.levels[1].blocks[b as usize].len() as u8).map(move |k| (b, k)))
        .map(|(b, k)| g.super_entrance_cell(b, k))
        .collect()
}

pub(crate) fn child_grid(columns: i32, rows: i32, second_columns: i32, parents: &[&[i32]]) -> WalkGrid {
    let mut g = open_of(10);
    // A parent of -1 in the tables is the byte 0xFF, none.
    let entrance = |parent: i32| Entrance {
        column: 1,
        row: 1,
        edges: Vec::new(),
        parent: parent as u8,
    };
    let first = (0..(columns * rows) as usize)
        .map(|b| {
            parents
                .get(b)
                .map_or(Vec::new(), |ps| ps.iter().copied().map(entrance).collect())
        })
        .collect();
    g.levels = Arc::new(vec![
        coarse_level(4, columns, rows, first),
        coarse_level(8, second_columns, (rows + 1) / 2, Vec::new()),
    ]);
    g
}

pub(crate) fn super_grid(
    columns: i32,
    block_cells: i32,
    second_columns: i32,
    second_cells: i32,
    places: &[&[(i32, i32)]],
) -> WalkGrid {
    let mut g = open_of(32);
    let blocks = places
        .iter()
        .map(|ps| {
            ps.iter()
                .map(|&(column, row)| entrance((row, column), Vec::new()))
                .collect()
        })
        .collect();
    g.levels = Arc::new(vec![
        coarse_level(block_cells, columns, 2, vec![Vec::new(); (columns * 2) as usize]),
        coarse_level(second_cells, second_columns, 1, blocks),
    ]);
    g
}

pub(crate) fn flood_grid(entrances: &[((i32, i32), Vec<(u32, u8)>)], walls: &[(i32, i32)]) -> WalkGrid {
    let mut bytes = vec![0u8; 64];
    for &(r, c) in walls {
        bytes[(r * 8 + c) as usize] = 9;
    }
    let mut g = make(bytes, 8);
    let blocks = vec![
        entrances
            .iter()
            .map(|(cell, edges)| entrance(*cell, edges.clone()))
            .collect(),
        vec![entrance((1, 5), vec![(0, 0), (3, 0)])],
        vec![entrance((5, 1), vec![(0, 0)])],
        Vec::new(),
    ];
    g.levels = Arc::new(vec![coarse_level(4, 2, 2, blocks)]);
    g
}

pub(crate) fn many_edges() -> Vec<(u32, u8)> {
    vec![(1, 0), (1, 0)]
}

pub(crate) fn cell_block(
    (rows, columns): (i32, i32),
    (block_cells, level_columns, level_rows): (i32, i32, i32),
    (row, column): (i32, i32),
) -> Option<u32> {
    let count = (level_columns * level_rows) as u32;
    let found: Vec<u32> = (0..count)
        .filter(|&marked| {
            let mut g = filled(rows, columns, 0);
            let blocks = (0..count)
                .map(|b| {
                    if b == marked {
                        vec![entrance((0, 0), Vec::new())]
                    } else {
                        Vec::new()
                    }
                })
                .collect();
            g.levels = Arc::new(vec![coarse_level(block_cells, level_columns, level_rows, blocks)]);
            g.region_of(row, column) == Some(0)
        })
        .collect();
    assert!(found.len() <= 1, "a cell is in one block at most: {found:?}");
    found.first().copied()
}

pub(crate) fn one_entrance_in(one: u32) -> WalkGrid {
    let mut g = first_cost_grid();
    let mut level = g.levels[0].clone();
    for (b, entrances) in level.blocks.iter_mut().enumerate() {
        entrances.truncate(usize::from(b as u32 == one));
    }
    g.levels = Arc::new(vec![level]);
    g
}

pub(crate) fn cost_onto(g: &WalkGrid, block: u32) -> f32 {
    g.map_abstraction_cost((2, 0), (2, 4), block, false, narrow_mover(g))
}

pub(crate) const BLOCK_GRID: (i32, i32) = (8, 12);

pub(crate) const BLOCK_LEVEL: (i32, i32, i32) = (4, 3, 2);

// The area's probe and line test: the creatures' discs, one segment tested, a probe's discs read.

impl<'a> PathAsk<'a> {
    pub(crate) fn plain(from: Vec2, to: Vec2) -> Self {
        Self {
            from,
            to,
            mover: Mover::default(),
            follower: Some(0),
            far: &never_far,
            scene: None,
            probe: None,
        }
    }

    /// The call, over `g` with `search` and `rng`.
    pub(crate) fn on(self, g: &WalkGrid, search: &mut Option<PathSearch>, rng: &mut Randoms) -> Request {
        // The ends on the grid's floor, as a walk no creature makes asks them.
        g.request(
            search,
            self.from.extend(g.cell_height(self.from)),
            self.to.extend(g.cell_height(self.to)),
            self.mover,
            self.follower,
            self.far,
            self.scene,
            self.probe,
            rng,
        )
    }
}

fn never_far(_: Vec2) -> bool {
    false
}
