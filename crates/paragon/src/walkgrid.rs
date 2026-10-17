//! A level's walk grid, the ground the engine's pathfinder searches (DAOLib's
//! dev/PARAGON_GRID.md says what it holds and how that was read): a grid of
//! 0.5 m cells in the level's `.arl`, each a kind (its byte's low four bits:
//! under 5 walkable, 7 and up not) and a height (sixteenths of a metre above
//! z = 0).
//!
//! The decoding here is a stopgap the user chose (2026-10-17) until lib-agent's
//! reader is in DAOLib's core: the fields are read by label through the shim's
//! generic GFF4 access, and this file's `read` goes when core's reader comes.
//!
//! The search is Paragon's own for now: A* over the cells, eight ways, then the
//! path pulled taut where a straight walk is clear. The engine's is a hierarchical
//! A* over the grid's abstraction (its sectors, not read yet) with its own corner
//! cutting (DAOLib's dao/World.h); matching its paths is for when that is read.

use bevy::prelude::*;
use daolib_sys::{Element, Gff4};
use std::cmp::Ordering;
use std::collections::BinaryHeap;

// The fields' labels (DAOLib's dev/gff4_fields.csv).
const PATHFIND_EXPORT: u32 = 3020;
const GRID_AREA: u32 = 3110;
const COLUMNS: u32 = 3086;
const ROWS: u32 = 3087;
const CELL_SIZE: u32 = 3088;
const BASE: u32 = 3090;
const DATA: u32 = 3092;
const HEIGHTS: u32 = 3093;

/// A cell's kind off the grid, as the engine answers it (0x00A49070).
const OFF_GRID: u8 = 9;

#[derive(Clone, Debug)]
pub struct WalkGrid {
    pub columns: i32,
    pub rows: i32,
    pub cell: f32,
    /// The corner of cell (row 0, column 0), in the level's space (x, y).
    pub base: Vec2,
    bytes: Vec<u8>,
    heights: Vec<i16>,
}

impl WalkGrid {
    /// Reads the grid of a level's layout (`<level>.arl`). Stopgap: see the file's head.
    pub fn read(arl: &[u8]) -> daolib_sys::Result<Self> {
        let gff = Gff4::parse(arl)?;
        let path = [PATHFIND_EXPORT, GRID_AREA];
        let missing = |what: &str| daolib_sys::Error(format!("the walk grid has no {what}"));
        let columns = gff.int(&path, COLUMNS).ok_or_else(|| missing("column count"))? as i32;
        let rows = gff.int(&path, ROWS).ok_or_else(|| missing("row count"))? as i32;
        let cell = *gff
            .floats(&path, CELL_SIZE)
            .first()
            .ok_or_else(|| missing("cell size"))?;
        let base = gff.floats(&path, BASE);
        let bytes = gff
            .list_bytes(&path, DATA, Element::U8)
            .ok_or_else(|| missing("cells"))?;
        let heights: Vec<i16> = gff
            .list_bytes(&path, HEIGHTS, Element::S16)
            .ok_or_else(|| missing("heights"))?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b))
            .collect();
        let count = (columns * rows) as usize;
        if bytes.len() != count || heights.len() != count || base.len() < 2 {
            return Err(daolib_sys::Error(format!(
                "the walk grid's arrays don't fit its {columns} x {rows} cells ({} and {})",
                bytes.len(),
                heights.len()
            )));
        }
        Ok(Self {
            columns,
            rows,
            cell,
            base: Vec2::new(base[0], base[1]),
            bytes,
            heights,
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
            .map_or(0.0, |i| f32::from(self.heights[i]) / 16.0)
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
    /// ground; None if either end is not walkable or nothing joins them.
    pub fn find_path(&self, from: Vec2, to: Vec2) -> Option<Vec<Vec3>> {
        let (start, goal) = (self.cell_of(from), self.cell_of(to));
        if !self.walkable(start.0, start.1) || !self.walkable(goal.0, goal.1) {
            return None;
        }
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
        // The ends where they were asked for, not their cells' middles.
        let last = points.len() - 1;
        (points[0].x, points[0].y) = (from.x, from.y);
        (points[last].x, points[last].y) = (to.x, to.y);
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
