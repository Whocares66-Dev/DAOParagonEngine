//! A level's walk grid, the ground the engine's pathfinder searches: a grid of
//! 0.5 m cells in the level's `.arl`, each a kind (under 5 walkable, 7 and up
//! not) and a height, read by lib-agent's `navigation::GridOf` (DAOLib #156;
//! DAOLib's dev/PARAGON_GRID.md says how its meaning was read).
//!
//! The search is Paragon's own for now: A* over the cells, eight ways, then the
//! path pulled taut where a straight walk is clear. The engine's is a hierarchical
//! A* over the grid's coarse levels (`levels`: blocks, their entrances and the
//! edges between them, read by lib-agent too) with its own costs and corner
//! cutting; matching its paths is the next step there.

use bevy::prelude::*;
use daolib_sys::{Grid, GridLevel};
use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// A cell's kind off the grid, as the engine answers it (0x00A49070).
const OFF_GRID: u8 = 9;

/// How far a path's end on a cell that is not walkable is taken to walkable ground, in metres
/// (`WalkGrid::find_path`).
pub const SNAP: f32 = 2.0;

#[derive(Clone, Debug)]
pub struct WalkGrid {
    pub columns: i32,
    pub rows: i32,
    pub cell: f32,
    /// The corner of cell (row 0, column 0), in the level's space (x, y).
    pub base: Vec2,
    bytes: Vec<u8>,
    heights: Vec<i16>,
    height_unit: f32,
    /// The pathfinder's coarse levels, for matching the engine's searches.
    pub levels: Vec<GridLevel>,
}

impl WalkGrid {
    /// Reads the grid of a level's layout (`<level>.arl`).
    pub fn read(arl: &[u8]) -> daolib_sys::Result<Self> {
        let grid = Grid::parse(arl)?;
        Ok(Self {
            columns: grid.columns,
            rows: grid.rows,
            cell: grid.cell_size,
            base: Vec2::new(grid.base[0], grid.base[1]),
            bytes: grid.cells,
            heights: grid.heights,
            height_unit: grid.height_unit,
            levels: grid.levels,
        })
    }

    fn index(&self, row: i32, column: i32) -> Option<usize> {
        (row >= 0 && column >= 0 && row < self.rows && column < self.columns)
            .then(|| (row * self.columns + column) as usize)
    }

    /// A cell's kind: its byte's low four bits, 9 off the grid.
    pub fn kind(&self, row: i32, column: i32) -> u8 {
        self.index(row, column).map_or(OFF_GRID, |i| self.bytes[i] & 0x0F)
    }

    /// Whether a mover may stand in a cell: kinds under 5 (5 and 6 are creatures' stamps, made in
    /// play; 7 and up are not walkable).
    pub fn walkable(&self, row: i32, column: i32) -> bool {
        self.kind(row, column) < 5
    }

    /// A cell's height in metres.
    pub fn height(&self, row: i32, column: i32) -> f32 {
        self.index(row, column)
            .map_or(0.0, |i| f32::from(self.heights[i]) * self.height_unit)
    }

    /// The cell a point of the level (x, y) is in, as (row, column).
    pub fn cell_of(&self, p: Vec2) -> (i32, i32) {
        let local = (p - self.base) / self.cell;
        (local.y.floor() as i32, local.x.floor() as i32)
    }

    /// A cell's middle on the ground, in the level's space.
    pub fn centre(&self, row: i32, column: i32) -> Vec3 {
        let p = self.base + (Vec2::new(column as f32, row as f32) + 0.5) * self.cell;
        p.extend(self.height(row, column))
    }

    /// The middle of the walkable cell nearest a point, within `within` metres of it; none where
    /// there is no such cell (a placeable on a block of its own: its user stands beside it).
    pub fn nearest_walkable(&self, p: Vec2, within: f32) -> Option<Vec2> {
        let (row, column) = self.cell_of(p);
        let reach = (within / self.cell).ceil() as i32;
        (-reach..=reach)
            .flat_map(|dr| (-reach..=reach).map(move |dc| (row + dr, column + dc)))
            .filter(|&(r, c)| self.walkable(r, c))
            .map(|(r, c)| self.centre(r, c).truncate())
            .filter(|c| c.distance(p) <= within)
            .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
    }

    /// Sets a cell's kind, the low four bits of its byte, keeping the high four; nothing off the grid.
    pub fn set_kind(&mut self, row: i32, column: i32, kind: u8) {
        if let Some(i) = self.index(row, column) {
            self.bytes[i] = (self.bytes[i] & 0xF0) | (kind & 0x0F);
        }
    }

    /// The level's cell under each of a placeable's patch's cells, with the patch cell's kind, as
    /// the engine visits them (0x00A46CC0, DAOLib's navigation::Footprint): column by column, each
    /// cell's point turned from +y to the facing (x and y alone) and moved to the place.
    fn footprint(&self, patch: &daolib_sys::WalkPatch, at: Vec2, facing: Vec2) -> Vec<(i32, i32, u8)> {
        let length = facing.length();
        let (cos, sin) = if length > 0.0 {
            (facing.y / length, -facing.x / length)
        } else {
            (1.0, 0.0)
        };
        let mut out = Vec::new();
        for column in 0..patch.columns {
            for row in 0..patch.rows {
                let px = patch.base[0] + column as f32 * patch.cell + patch.padding;
                let py = patch.base[1] + row as f32 * patch.cell + patch.padding;
                let x = cos * px - sin * py + at.x;
                let y = sin * px + cos * py + at.y;
                let kind = patch
                    .cells
                    .get((row * patch.columns + column) as usize)
                    .map_or(1, |b| b & 0x0F);
                let (r, c) = self.cell_of(Vec2::new(x, y));
                out.push((r, c, kind));
            }
        }
        out
    }

    /// A placeable's patch stamped in as it enters a state: the patch's kind where the level's is
    /// under 8 (a closed door 7, blocked 8).
    pub fn stamp(&mut self, patch: &daolib_sys::WalkPatch, at: Vec2, facing: Vec2) {
        for (row, column, kind) in self.footprint(patch, at, facing) {
            if self.kind(row, column) < 8 {
                self.set_kind(row, column, kind);
            }
        }
    }

    /// A placeable's patch taken out as it leaves a state: a 7 or an 8 under any of its cells is 1.
    pub fn unstamp(&mut self, patch: &daolib_sys::WalkPatch, at: Vec2, facing: Vec2) {
        for (row, column, _) in self.footprint(patch, at, facing) {
            if matches!(self.kind(row, column), 7 | 8) {
                self.set_kind(row, column, 1);
            }
        }
    }

    pub fn walkable_count(&self) -> usize {
        self.bytes.iter().filter(|b| (*b & 0x0F) < 5).count()
    }

    /// Whether a straight walk between two cells crosses only walkable cells (every cell the
    /// segment touches).
    fn clear(&self, a: (i32, i32), b: (i32, i32)) -> bool {
        let (from, to) = (self.centre(a.0, a.1).truncate(), self.centre(b.0, b.1).truncate());
        let steps = ((to - from).length() / (self.cell * 0.25)).ceil().max(1.0) as i32;
        (0..=steps).all(|i| {
            let p = from.lerp(to, i as f32 / steps as f32);
            let (r, c) = self.cell_of(p);
            self.walkable(r, c)
        })
    }

    /// A path from one point of the level to another over walkable cells, each a point on the
    /// ground; None if nothing joins them. An end on a cell that is not walkable (a creature the
    /// area placed off the grid's walkable ground, as the Wilds' wolves at (927, 978); one pushed
    /// onto a blocked cell) is taken to the nearest walkable cell within [`SNAP`], as the engine
    /// moves a creature to safe ground (GetSafeLocation's search, inferred: the pathfinder's own
    /// handling of a blocked end is not read); farther than that, None.
    pub fn find_path(&self, from: Vec2, to: Vec2) -> Option<Vec<Vec3>> {
        let end = |p: Vec2| {
            let cell = self.cell_of(p);
            if self.walkable(cell.0, cell.1) {
                Some(cell)
            } else {
                self.nearest_walkable(p, SNAP).map(|q| self.cell_of(q))
            }
        };
        let (start, goal) = (end(from)?, end(to)?);
        let count = (self.columns * self.rows) as usize;
        let mut cost = vec![f32::INFINITY; count];
        let mut came: Vec<u32> = vec![u32::MAX; count];
        let mut open = BinaryHeap::new();
        let at = |r: i32, c: i32| (r * self.columns + c) as usize;
        let guess = |r: i32, c: i32| {
            let (dr, dc) = ((r - goal.0).abs() as f32, (c - goal.1).abs() as f32);
            dr.max(dc) + (std::f32::consts::SQRT_2 - 1.0) * dr.min(dc)
        };
        cost[at(start.0, start.1)] = 0.0;
        open.push(Open {
            f: guess(start.0, start.1),
            cell: start,
        });
        while let Some(Open { cell: (r, c), .. }) = open.pop() {
            if (r, c) == goal {
                break;
            }
            let here = cost[at(r, c)];
            for (dr, dc) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (-1, 1), (1, -1), (1, 1)] {
                let (nr, nc) = (r + dr, c + dc);
                if !self.walkable(nr, nc) {
                    continue;
                }
                // No cutting a corner between two unwalkable cells.
                if dr != 0 && dc != 0 && (!self.walkable(r + dr, c) || !self.walkable(r, c + dc)) {
                    continue;
                }
                let step = if dr != 0 && dc != 0 {
                    std::f32::consts::SQRT_2
                } else {
                    1.0
                };
                let next = here + step;
                if next < cost[at(nr, nc)] {
                    cost[at(nr, nc)] = next;
                    came[at(nr, nc)] = at(r, c) as u32;
                    open.push(Open {
                        f: next + guess(nr, nc),
                        cell: (nr, nc),
                    });
                }
            }
        }
        if came[at(goal.0, goal.1)] == u32::MAX && start != goal {
            return None;
        }
        // The cells back from the goal, then pulled taut: from each kept cell, the farthest along
        // that a straight walk reaches.
        let mut cells = vec![goal];
        let mut i = at(goal.0, goal.1);
        while came[i] != u32::MAX {
            i = came[i] as usize;
            cells.push(((i as i32) / self.columns, (i as i32) % self.columns));
        }
        cells.reverse();
        let mut kept = vec![cells[0]];
        let mut k = 0;
        while k + 1 < cells.len() {
            let mut far = k + 1;
            for j in (k + 1..cells.len()).rev() {
                if self.clear(cells[k], cells[j]) {
                    far = j;
                    break;
                }
            }
            kept.push(cells[far]);
            k = far;
        }
        let mut points: Vec<Vec3> = kept.iter().map(|&(r, c)| self.centre(r, c)).collect();
        // The ends where they were asked for, not their cells' middles: the start always (the mover
        // sets off from where it stands), the goal where it is walkable (else the walkable cell's
        // middle it was taken to).
        let last = points.len() - 1;
        (points[0].x, points[0].y) = (from.x, from.y);
        if self.cell_of(to) == goal {
            (points[last].x, points[last].y) = (to.x, to.y);
        }
        Some(points)
    }
}

#[derive(PartialEq)]
struct Open {
    f: f32,
    cell: (i32, i32),
}

impl Eq for Open {}

impl Ord for Open {
    fn cmp(&self, other: &Self) -> Ordering {
        other.f.total_cmp(&self.f) // the lowest first
    }
}

impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 10 by 10 grid of 0.5 m cells, all walkable but a wall of blocked cells across column 5
    /// from row 2 up, and the one blocked cell a creature stands on at (2, 2).
    fn grid() -> WalkGrid {
        let mut bytes = vec![0u8; 100];
        for row in 2..10 {
            bytes[row * 10 + 5] = 7;
        }
        bytes[2 * 10 + 2] = 7;
        WalkGrid {
            columns: 10,
            rows: 10,
            cell: 0.5,
            base: Vec2::ZERO,
            bytes,
            heights: vec![0; 100],
            height_unit: 0.0,
            levels: Vec::new(),
        }
    }

    #[test]
    fn a_blocked_end_is_taken_to_walkable_ground_nearby() {
        let g = grid();
        let blocked = g.centre(2, 2).truncate();
        let open = g.centre(8, 1).truncate();
        // From the blocked cell and to it: a path, off and onto the ground next to it.
        // The path sets off from the blocked spot itself, then keeps to walkable cells.
        let off = g.find_path(blocked, open).expect("a path from the blocked cell");
        assert_eq!(off[0].truncate(), blocked);
        let on_ground = |p: &Vec3| {
            let (r, c) = g.cell_of(p.truncate());
            g.walkable(r, c)
        };
        assert!(off[1..].iter().all(on_ground));
        // To it: ending on the walkable ground next to it, not on it.
        let onto = g.find_path(open, blocked).expect("a path to the blocked cell");
        let last = onto.last().unwrap();
        assert!(on_ground(last) && last.truncate().distance(blocked) <= SNAP);
        // Around the wall, through row 0 or 1.
        assert!(
            g.find_path(g.centre(8, 1).truncate(), g.centre(8, 8).truncate())
                .is_some()
        );
        // Farther than SNAP from any walkable cell (off the grid by 5 m): none.
        assert!(g.find_path(Vec2::new(-5.0, -5.0), open).is_none());
    }
}
