//! `Pathfinding::SearchEnvironment`'s three variants: successors, cost and the door test of each graph.

use crate::grid::WalkGrid;
use crate::grid::{KIND_DOOR, KIND_WALL};
use crate::path_search::Mover;
use crate::path_search::get_cell_size;
use std::collections::HashMap;

/// The coarse levels' diagonal step, in cells: the double at 0x00B55040 (`FMUL` at 0x00A45723 in
/// `MapSuperAbstractionSearchEnvironment::Cost` 0x00A45670, at 0x00A4588C in the first level's 0x00A457E0), whose bits
/// 0x3FF6A09E60000000 are the float square root of two widened (1.4142135381698608), not the double's.
const COARSE_DIAGONAL: f32 = std::f32::consts::SQRT_2;

impl WalkGrid {
    /// `Pathfinding::MapSearchEnvironment::IsDoorCell` (0x00A45570): whether a cell's kind ([`Self::kind`], `CellKind`
    /// 0x00A49070) is a door's, [`KIND_DOOR`]. The engine's node packs the row in its low 16 bits and the column in its
    /// high 16 (0x00A4557D, 0x00A45579); a cell off the grid is kind 9, no door.
    pub fn is_door_cell(&self, row: i32, column: i32) -> bool {
        self.kind(row, column) == KIND_DOOR
    }

    /// GetSuccessors (0x00A461A0) visits east, west, south, north, then the four diagonals.
    /// Paragon budgets eight looks per expansion including refused steps (Fort Drakon,
    /// [`crate::stopwatch::SECONDS_PER_LOOK`]). A diagonal
    /// needs both adjacent steps to pass [`Self::can_step`] (0x00A455C0) and the crowd filter,
    /// with neither a door.
    pub(super) fn fine_steps(
        &self,
        from: (i32, i32),
        m: Mover,
        penalties: bool,
    ) -> impl Iterator<Item = ((i32, i32), bool)> {
        let wide = penalties && m.is_wide(get_cell_size(Some(self)));
        let step = |dr, dc, clear: bool| {
            let to = (from.0 + dr, from.1 + dc);
            let allowed = clear && self.can_step(from, to) && !(wide && self.crowd_counter(to.0, to.1) != 0);
            (to, allowed)
        };
        let straight = [(0, 1), (0, -1), (1, 0), (-1, 0)].map(|(dr, dc)| step(dr, dc, true));
        let [east, west, south, north] = straight.map(|((r, c), allowed)| allowed && !self.is_door_cell(r, c));
        straight.into_iter().chain([
            step(-1, -1, north && west),
            step(-1, 1, north && east),
            step(1, -1, south && west),
            step(1, 1, south && east),
        ])
    }

    /// The fine search's cost of a step onto a cell (0x00A45AA0; DAOLib's dev/PATHFINDING.md section 11, "the
    /// penalties' switch"): an orthogonal step 1, a diagonal 1.5, and then, unless the environment's penalties-off byte
    /// (+8) is set or the cell is the goal itself, the penalty terms: for a mover whose creature stamps stop it (`class
    /// != 0`) +7 for kind 5 and no crowding term; for the other class +7 for kind 6 and +3 for a cell of the crowding
    /// ring; +8 for kind 7; +1 for each of the four diagonal neighbours of kind 8 and up and +1 once if any of those
    /// four is kind 7; +2 for a placeable counter. The byte is set by a leg after a failed one (`penalties` false),
    /// together with the wide filter off ([`WalkGrid::fine_steps`]), until a leg succeeds.
    pub fn step_cost(
        &self,
        to: (i32, i32),
        diagonal: bool,
        m: impl Into<Mover>,
        penalties: bool,
        goal: (i32, i32),
    ) -> f32 {
        let m = m.into();
        let (r, c) = to;
        let mut cost = if diagonal { 1.5 } else { 1.0 };
        if !penalties || to == goal {
            return cost;
        }
        let kind = self.kind(r, c);
        if kind == m.own_stamp() {
            cost += 7.0;
        }
        // The ring is a flat +3 where its counter is set (3.0 times the reader's 0 or 1, 0x00A45B14), for a non-ghost.
        if m.class == 0 && self.crowd_counter(r, c) != 0 {
            cost += 3.0;
        }
        if kind == 7 {
            cost += 8.0;
        }
        let mut beside_door = false;
        for (dr, dc) in [(-1, -1), (-1, 1), (1, -1), (1, 1)] {
            let neighbour = self.kind(r + dr, c + dc);
            beside_door |= neighbour == KIND_DOOR;
            if neighbour >= KIND_WALL {
                cost += 1.0;
            }
        }
        if beside_door {
            cost += 1.0;
        }
        if self.placeable_count(r, c) != 0 {
            cost += 2.0;
        }
        cost
    }

    /// `MapAbstractionSearchEnvironment::SetRouteMask` (0x00A464D0): a word for each super block, the bit
    /// `entrance & 31` set for each super node of the route (the SHL's count is taken mod 32, 0x00A46560).
    pub fn set_route_mask(route: &[(u32, u8)]) -> HashMap<u32, u32> {
        let mut mask = HashMap::new();
        for &(block, entrance) in route {
            *mask.entry(block).or_insert(0u32) |= 1u32.wrapping_shl(u32::from(entrance));
        }
        mask
    }

    /// `MapAbstractionSearchEnvironment::GetSuccessors` (0x00A45F20): the first level's neighbours of `node`, its
    /// entrance's edges in their order (`MapAbstraction::Neighbours` 0x00A4AB80). With a route mask on a grid of two
    /// levels (the mask's words and the parent level both there, 0x00A45F9F-0x00A45FD7), a neighbour is kept only when
    /// its parent block's word has the bit of its parent entrance (`ParentEntrance` 0x00A49F00, the parent byte; the
    /// shift's count mod 32, 0x00A4606E); a block with no word has none. Else every neighbour is kept. A node that is
    /// not on the level (its block out of range, or its entrance at or past the block's count, 0x00A4AB9A-0x00A4ABD6)
    /// has no neighbours. Left: a neighbour naming an entrance its block does not have, which `Neighbours` never
    /// gives on a well-formed grid; the exe reads whatever byte lies there (0x00A49F54), here it is dropped.
    pub fn get_successors(&self, node: (u32, u8), mask: Option<&HashMap<u32, u32>>) -> Vec<(u32, u8)> {
        let Some(level) = self.levels.first() else {
            return Vec::new();
        };
        let Some(from) = level.blocks.get(node.0 as usize).and_then(|b| b.get(node.1 as usize)) else {
            return Vec::new();
        };
        let edges = from.edges.iter().copied();
        let Some(mask) = mask.filter(|_| self.levels.get(1).is_some()) else {
            return edges.collect();
        };
        edges
            .filter(|&(block, entrance)| {
                let Some(parent_block) = self.parent_block(block) else {
                    return true;
                };
                self.parent_entrance(block, entrance).is_some_and(|p| {
                    mask.get(&parent_block).copied().unwrap_or(0) & 1u32.wrapping_shl(u32::from(p)) != 0
                })
            })
            .collect()
    }

    /// The octile distance in cells the coarse levels share, a diagonal costing [`COARSE_DIAGONAL`]: the diagonal steps
    /// times the diagonal cost, plus the straight steps, each at 24-bit precision (0x00A45723-0x00A4572B,
    /// 0x00A4588C-0x00A4589C).
    pub(super) fn octile(a: (i32, i32), b: (i32, i32)) -> f32 {
        let (dr, dc) = ((a.0 - b.0).abs(), (a.1 - b.1).abs());
        dr.min(dc) as f32 * COARSE_DIAGONAL + (dr.max(dc) - dr.min(dc)) as f32
    }

    /// A coarse step's cost onto a node (not the goal, at a distance), `cost` its octile cost so far: `side` added for
    /// a placeable counter on its cell, and again for a cell of kind over 7, of kind 6, or crowded, each added and
    /// rounded to a float in turn (the first level's slot 2, 0x00A457E0, with `side` twice the block's cells; the
    /// second level's `MapSuperAbstractionSearchEnvironment::Cost` 0x00A45670, `side` twice `SuperBlockCells`,
    /// 0x00A457C0 and 0x00A4575B, each `FSTP float` at 0x00A4576E and 0x00A457CE). Only the first level also minds a
    /// wide mover's neighbours (`neighbours`, 0x00A45A3E); the second level's has no neighbour scan (0x00A45670 to
    /// 0x00A457DD).
    fn coarse_penalty(&self, cost: f32, at: (i32, i32), side: f32, m: Mover, neighbours: bool) -> f32 {
        let mut cost = cost;
        if self.placeable_count(at.0, at.1) != 0 {
            cost += side;
        }
        let kind = self.kind(at.0, at.1);
        // A wide mover (path +0x8D, [`Mover::is_wide`]) also minds any of the 8 neighbours being kind 8 or more
        // (0x00A45A3E, DAOLib's dev/PATHFINDING.md section 10), so a door leaf's cells beside an entrance turn it away.
        let beside = neighbours
            && m.is_wide(get_cell_size(Some(self)))
            && (-1..=1).any(|dr| (-1..=1).any(|dc| (dr, dc) != (0, 0) && self.kind(at.0 + dr, at.1 + dc) >= 8));
        if kind > 7 || kind == 6 || self.crowd_counter(at.0, at.1) != 0 || beside {
            cost += side;
        }
        cost
    }

    /// `Pathfinding::MapSuperAbstractionSearchEnvironment::Cost` (0x00A45670): the second level's cost of a step
    /// between two super nodes at their places `from` and `to` (row, column; `SuperEntranceCell` 0x00A49F70, its first
    /// out the column, its second the row). The octile distance ([`Self::octile`]); and, onto a node that is not the
    /// goal (`onto_goal`, 0x00A4571F) and at a distance (0x00A4573B-0x00A45742), twice [`Self::super_block_cells`] more
    /// for a placeable counter on the `to` cell (0x00A4574F) and again for a kind over 7, a kind 6 or a crowd ring on
    /// it (0x00A45783-0x00A457AF), with no neighbour scan ([`Self::coarse_penalty`]).
    pub fn map_super_abstraction_cost(&self, from: (i32, i32), to: (i32, i32), onto_goal: bool) -> f32 {
        let cost = Self::octile(from, to);
        if onto_goal || cost == 0.0 {
            return cost;
        }
        let side = (self.super_block_cells() * 2) as f32; // ADD EAX, EAX at 0x00A45760 and 0x00A457C0
        // 0x00A45670 has no neighbour scan, so any mover gives the same cost.
        self.coarse_penalty(cost, to, side, Mover::default(), false)
    }

    /// `Pathfinding::MapAbstractionSearchEnvironment::Cost` (0x00A457E0): the first level's cost of a step between two
    /// nodes at their cells `from` and `to` (row, column; `EntranceCell` 0x00A49E30's second out the row, its first the
    /// column), `to_block` the block of the node stepped onto. The octile distance ([`Self::octile`]); and, onto a node
    /// that is not the goal (`onto_goal`, 0x00A45896) and at a distance (0x00A458AA-0x00A458B3): 1 more where its
    /// block's entrance count is other than 1 (`EntranceCount` 0x00A49CC0, -1 for a block off the level; the double 1.0
    /// at 0x00ADE218), then [`Self::coarse_penalty`] with the side twice the first level's block cells (0x00A458FE,
    /// 0x00A45A43) and the wide mover's neighbour scan (the environment's byte +4, 0x00A45955; `CanStepOnto` 0x00A455A0
    /// on the eight neighbours).
    pub fn map_abstraction_cost(
        &self,
        from: (i32, i32),
        to: (i32, i32),
        to_block: u32,
        onto_goal: bool,
        m: impl Into<Mover>,
    ) -> f32 {
        let m = m.into();
        let mut cost = Self::octile(from, to);
        if onto_goal || cost == 0.0 {
            return cost;
        }
        let Some(level) = self.levels.first() else {
            return cost;
        };
        if level
            .blocks
            .get(to_block as usize)
            .is_none_or(|entrances| entrances.len() != 1)
        {
            cost += 1.0;
        }
        let side = (level.block_cells * 2) as f32; // ADD ECX, ECX at 0x00A458FE
        self.coarse_penalty(cost, to, side, m, true)
    }
}
