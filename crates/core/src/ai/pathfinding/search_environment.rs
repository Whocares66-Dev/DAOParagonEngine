//! `Pathfinding::SearchEnvironment`'s three variants: successors, cost and the door test of each graph.

use crate::ai::movement::path_search::Mover;
use crate::ai::movement::path_search::get_cell_size;
use crate::ai::pathfinding::grid::KIND_DOOR;
use crate::ai::pathfinding::grid::WalkGrid;
use std::collections::HashMap;

/// The coarse levels' diagonal step, in cells: the double at 0x00B55040, the square root of two (`FMUL` at 0x00A45723 in
/// `MapSuperAbstractionSearchEnvironment::Cost` 0x00A45670, at 0x00A4588C in the first level's 0x00A457E0).
const COARSE_DIAGONAL: f64 = std::f64::consts::SQRT_2;

impl WalkGrid {
    /// `Pathfinding::MapSearchEnvironment::IsDoorCell` (0x00A45570): whether a cell's kind ([`Self::kind`], `CellKind`
    /// 0x00A49070) is a door's, [`KIND_DOOR`]. The engine's node packs the row in its low 16 bits and the column in its high
    /// 16 (0x00A4557D, 0x00A45579); a cell off the grid is kind 9, no door.
    pub fn is_door_cell(&self, row: i32, column: i32) -> bool {
        self.kind(row, column) == KIND_DOOR
    }

    /// The fine search's step rule: [`Self::can_step`] (0x00A455C0); a wide mover will not step onto a crowded cell
    /// (0x00A461A0); a diagonal is taken only if both its orthogonal neighbours were accepted (by this same test) and
    /// neither is of kind 7 (GetSuccessors 0x00A461A0, DAOLib dev/PATHFINDING.md).
    pub(super) fn step_ok(&self, from: (i32, i32), to: (i32, i32), m: Mover, wide: bool) -> bool {
        let (dr, dc) = (to.0 - from.0, to.1 - from.1);
        self.can_step(from, to)
            && !(wide && m.is_wide(get_cell_size(Some(self))) && self.crowd_counter(to.0, to.1) != 0)
            && !(dr != 0
                && dc != 0
                && (self.kind(from.0 + dr, from.1) == 7
                    || self.kind(from.0, from.1 + dc) == 7
                    || !self.step_ok(from, (from.0 + dr, from.1), m, wide)
                    || !self.step_ok(from, (from.0, from.1 + dc), m, wide)))
    }

    /// The fine search's cost of a step onto a cell (0x00A45AA0; DAOLib's dev/PATHFINDING.md section 11, "the penalties'
    /// switch"): an orthogonal step 1, a diagonal 1.5, and then, unless the environment's penalties-off byte (+8) is set
    /// or the cell is the goal itself, the penalty terms: for a mover whose creature stamps stop it (`class != 0`) +7 for
    /// kind 5 and no crowding term; for the other class +7 for kind 6 and +3 for a cell of the crowding ring; +8 for
    /// kind 7; +1 for each of the four diagonal neighbours of kind 8 and up and +1 once if any of those four is kind 7;
    /// +2 for a placeable counter. The byte is set by a leg after a failed one (`penalties` false), together with the
    /// wide filter off ([`WalkGrid::step_ok`]), until a leg succeeds.
    pub(super) fn step_cost(&self, to: (i32, i32), diagonal: bool, m: Mover, penalties: bool, goal: (i32, i32)) -> f32 {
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
        let diagonals = [(-1, -1), (-1, 1), (1, -1), (1, 1)];
        for (dr, dc) in diagonals {
            if self.kind(r + dr, c + dc) >= 8 {
                cost += 1.0;
            }
        }
        if diagonals.iter().any(|&(dr, dc)| self.kind(r + dr, c + dc) == 7) {
            cost += 1.0;
        }
        if self.placeable_counter(r, c) != 0 {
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

    /// The octile distance in cells the coarse levels share, a diagonal costing [`COARSE_DIAGONAL`]: the diagonal steps times
    /// the double, plus the straight steps, rounded to a float once (0x00A45723-0x00A4572B, 0x00A4588C-0x00A4589C).
    pub(super) fn octile(a: (i32, i32), b: (i32, i32)) -> f32 {
        let (dr, dc) = ((a.0 - b.0).abs(), (a.1 - b.1).abs());
        (f64::from(dr.min(dc)) * COARSE_DIAGONAL + f64::from(dr.max(dc) - dr.min(dc))) as f32
    }

    /// A coarse step's cost onto a node (not the goal, at a distance), `cost` its octile cost so far: `side` added for a
    /// placeable counter on its cell, and again for a cell of kind over 7, of kind 6, or crowded, each added and rounded to a
    /// float in turn (the first level's slot 2, 0x00A457E0, with `side` twice the block's cells; the second level's
    /// `MapSuperAbstractionSearchEnvironment::Cost` 0x00A45670, `side` twice `SuperBlockCells`, 0x00A457C0 and 0x00A4575B,
    /// each `FSTP float` at 0x00A4576E and 0x00A457CE). Only the first level also minds a wide mover's neighbours
    /// (`neighbours`, 0x00A45A3E); the second level's has no neighbour scan (0x00A45670 to 0x00A457DD).
    fn coarse_penalty(&self, cost: f32, at: (i32, i32), side: f32, m: Mover, neighbours: bool) -> f32 {
        let mut cost = cost;
        if self.placeable_counter(at.0, at.1) != 0 {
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

    /// `Pathfinding::MapSuperAbstractionSearchEnvironment::Cost` (0x00A45670): the second level's cost of a step between two
    /// super nodes at their places `from` and `to` (row, column; `SuperEntranceCell` 0x00A49F70, its first out the column,
    /// its second the row). The octile distance ([`Self::octile`]); and, onto a node that is not the goal
    /// (`onto_goal`, 0x00A4571F) and at a distance (0x00A4573B-0x00A45742), twice [`Self::super_block_cells`] more for a
    /// placeable counter on the `to` cell (0x00A4574F) and again for a kind over 7, a kind 6 or a crowd ring on it
    /// (0x00A45783-0x00A457AF), with no neighbour scan ([`Self::coarse_penalty`]).
    pub fn map_super_abstraction_cost(&self, from: (i32, i32), to: (i32, i32), onto_goal: bool) -> f32 {
        let cost = Self::octile(from, to);
        if onto_goal || cost == 0.0 {
            return cost;
        }
        let side = (self.super_block_cells() * 2) as f32; // ADD EAX, EAX at 0x00A45760 and 0x00A457C0
        // 0x00A45670 has no neighbour scan, so any mover gives the same cost.
        self.coarse_penalty(cost, to, side, Mover::default(), false)
    }

    /// `Pathfinding::MapAbstractionSearchEnvironment::Cost` (0x00A457E0): the first level's cost of a step between two nodes
    /// at their cells `from` and `to` (row, column; `EntranceCell` 0x00A49E30's second out the row, its first the column),
    /// `to_block` the block of the node stepped onto. The octile distance ([`Self::octile`]); and, onto a node that is not
    /// the goal (`onto_goal`, 0x00A45896) and at a distance (0x00A458AA-0x00A458B3): 1 more where its block's entrance
    /// count is other than 1 (`EntranceCount` 0x00A49CC0, -1 for a block off the level; the double 1.0 at 0x00ADE218), then
    /// [`Self::coarse_penalty`] with the side twice the first level's block cells (0x00A458FE, 0x00A45A43) and the wide
    /// mover's neighbour scan (the environment's byte +4, 0x00A45955; `CanStepOnto` 0x00A455A0 on the eight neighbours).
    pub fn map_abstraction_cost(
        &self,
        from: (i32, i32),
        to: (i32, i32),
        to_block: u32,
        onto_goal: bool,
        m: Mover,
    ) -> f32 {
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ai::pathfinding::grid::KIND_WALL;
    use crate::ai::pathfinding::grid::OFF_GRID;
    use crate::ai::pathfinding::tests_support::EAST_CELL;
    use crate::ai::pathfinding::tests_support::FIRST_TEST_BLOCK_CELLS;
    use crate::ai::pathfinding::tests_support::FROM_CELL;
    use crate::ai::pathfinding::tests_support::ONE_ENTRANCE;
    use crate::ai::pathfinding::tests_support::STEP_SIDE;
    use crate::ai::pathfinding::tests_support::TWO_ENTRANCES;
    use crate::ai::pathfinding::tests_support::class;
    use crate::ai::pathfinding::tests_support::first_cost_grid;
    use crate::ai::pathfinding::tests_support::make;
    use crate::ai::pathfinding::tests_support::narrow_mover;
    use crate::ai::pathfinding::tests_support::set_height;
    use crate::ai::pathfinding::tests_support::stepped_grid;
    use crate::ai::pathfinding::tests_support::successors_grid;
    use crate::ai::pathfinding::tests_support::super_cost_grid;
    use crate::ai::pathfinding::tests_support::wide_mover;
    use std::sync::Arc;

    #[test]
    fn a_diagonal_needs_both_orthogonal_neighbours_accepted() {
        let mut g = make(vec![0u8; 100], 10);
        let m = Mover::default();
        assert!(g.step_ok((5, 5), (6, 6), m, true));
        // A kind 8 orthogonal neighbour (not 7) is not accepted, so the diagonal is dropped as well; so is kind 7.
        g.set_kind(6, 5, 8);
        assert!(!g.step_ok((5, 5), (6, 6), m, true));
        g.set_kind(6, 5, 0);
        g.set_kind(5, 6, 7);
        assert!(!g.step_ok((5, 5), (6, 6), m, true));
    }

    /// `IsDoorCell` (0x00A45570): a cell of kind 7 is a door's (`CMP AL, 0x7` at 0x00A4558A).
    #[test]
    fn is_door_cell_0x00a45570_kind_7_is_a_door() {
        let mut g = make(vec![0u8; 4], 2);
        g.set_kind(1, 1, KIND_DOOR);
        assert!(g.is_door_cell(1, 1));
    }

    /// `IsDoorCell` (0x00A45570): any other kind, 6 and 8 either side of 7 included, is no door.
    #[test]
    fn is_door_cell_0x00a45570_any_other_kind_is_no_door() {
        let mut g = make(vec![0u8; 4], 2);
        for kind in (0..16).filter(|&k| k != KIND_DOOR) {
            g.set_kind(0, 0, kind);
            assert!(!g.is_door_cell(0, 0), "kind {kind}");
        }
    }

    /// `IsDoorCell` (0x00A45570) reads the kind bits alone (`CellKind` 0x00A49070's `AND AL, 0xf`): a door's cell with its
    /// placeable counter (bits 4-5) and ring counter (bits 6-7) set is still a door.
    #[test]
    fn is_door_cell_0x00a45570_reads_the_kind_bits_alone() {
        let g = make(vec![0xF0 | KIND_DOOR, 0xF0, 0, 0], 2);
        assert!(g.is_door_cell(0, 0));
        assert!(!g.is_door_cell(0, 1), "counters alone over kind 0");
    }

    /// `IsDoorCell` (0x00A45570): a cell off the grid is kind 9 (0x00A49076), no door.
    #[test]
    fn is_door_cell_0x00a45570_off_the_grid_is_no_door() {
        let g = make(vec![KIND_DOOR; 4], 2);
        assert_eq!(g.kind(2, 0), OFF_GRID);
        for (r, c) in [(-1, 0), (0, -1), (2, 0), (0, 2)] {
            assert!(!g.is_door_cell(r, c), "({r}, {c})");
        }
    }

    /// `IsDoorCell` (0x00A45570) reads its node as the row (low 16 bits, 0x00A4557D) and the column (high 16, 0x00A45579),
    /// `CellKind`'s row and column: on a grid of 2 rows by 3 columns a door at row 0, column 2 is found there, not at
    /// row 2, column 0 (off the grid).
    #[test]
    fn is_door_cell_0x00a45570_takes_the_row_then_the_column() {
        let mut g = make(vec![0u8; 6], 0);
        g.rows = 2;
        g.columns = 3;
        g.set_kind(0, 2, KIND_DOOR);
        assert!(g.is_door_cell(0, 2));
        assert!(!g.is_door_cell(2, 0));
    }

    /// `GetSuccessors` (0x00A45F20): with no route mask every neighbour is a successor, in the order of the entrance's
    /// edges (0x00A45FA4, 0x00A460DF on).
    #[test]
    fn get_successors_0x00a45f20_without_a_mask_keeps_every_neighbour_in_order() {
        let edges = vec![(5, 1), (1, 0), (2, 0), (4, 0)];
        let g = successors_grid(edges.clone(), [&[], &[3], &[7], &[], &[9], &[0, 4], &[], &[]]);
        assert_eq!(g.get_successors((0, 0), None), edges);
    }

    /// 0x00A45F20: on a grid of one level (no parents, 0x00A45FD7) a mask filters nothing.
    #[test]
    fn get_successors_0x00a45f20_on_one_level_ignores_the_mask() {
        let edges = vec![(1, 0), (2, 0)];
        let mut g = successors_grid(edges.clone(), [&[], &[0], &[0], &[], &[], &[], &[], &[]]);
        g.levels = Arc::new(vec![g.levels[0].clone()]);
        assert_eq!(g.get_successors((0, 0), Some(&HashMap::new())), edges);
    }

    /// 0x00A45F20: with a mask on two levels a neighbour is kept only when its parent block's word has its parent
    /// entrance's bit (0x00A46070); a super block with no bits keeps none.
    #[test]
    fn get_successors_0x00a45f20_keeps_a_neighbour_whose_parent_bit_is_set() {
        let g = successors_grid(
            vec![(1, 0), (1, 1), (2, 0)],
            [&[], &[0, 1], &[1], &[], &[], &[], &[], &[]],
        );
        // Super block 0, entrance 1: (1, 1) is kept, (1, 0) under entrance 0 is not; (2, 0) is under super block 1,
        // which has no word.
        let mask = HashMap::from([(0, 1 << 1)]);
        assert_eq!(g.get_successors((0, 0), Some(&mask)), vec![(1, 1)]);
        // Super block 1 with entrance 1's bit as well: (2, 0) too.
        let mask = HashMap::from([(0, 1 << 1), (1, 1 << 1)]);
        assert_eq!(g.get_successors((0, 0), Some(&mask)), vec![(1, 1), (2, 0)]);
        // An empty mask on two levels keeps nothing.
        assert_eq!(g.get_successors((0, 0), Some(&HashMap::new())), Vec::<(u32, u8)>::new());
    }

    /// 0x00A45F20 shifts 1 by the parent byte with SHL (0x00A4606E), the count taken mod 32: parents 1 and 33 share a
    /// bit, and the byte 0xFF (DAOLib's -1) tests bit 31.
    #[test]
    fn get_successors_0x00a45f20_takes_the_parent_entrance_mod_32() {
        let g = successors_grid(
            vec![(1, 0), (1, 1), (1, 2)],
            [&[], &[33, -1, 2], &[], &[], &[], &[], &[], &[]],
        );
        let mask = HashMap::from([(0, (1 << 1) | (1 << 31))]);
        assert_eq!(g.get_successors((0, 0), Some(&mask)), vec![(1, 0), (1, 1)]);
    }

    /// 0x00A45F20 over `ParentBlock` (0x00A49D10): the four first-level blocks under a super block, (column / 2) +
    /// ((columns + 1) / 2) (row / 2), share its word; the blocks beside them are another's.
    #[test]
    fn get_successors_0x00a45f20_reads_the_word_of_the_block_under_its_parent() {
        let g = successors_grid(
            vec![(1, 0), (4, 0), (5, 0), (2, 0), (3, 0), (6, 0)],
            [&[], &[0], &[0], &[0], &[0], &[0], &[0], &[]],
        );
        let mask = HashMap::from([(0, 1)]);
        assert_eq!(g.get_successors((0, 0), Some(&mask)), vec![(1, 0), (4, 0), (5, 0)]);
        let mask = HashMap::from([(1, 1)]);
        assert_eq!(g.get_successors((0, 0), Some(&mask)), vec![(2, 0), (3, 0), (6, 0)]);
    }

    /// 0x00A45F20 appends the kept neighbours in the order of the edges, the dropped ones leaving no gap.
    #[test]
    fn get_successors_0x00a45f20_keeps_the_edges_order_among_the_kept() {
        let g = successors_grid(
            vec![(5, 0), (2, 0), (1, 0), (3, 0), (4, 0)],
            [&[], &[0], &[0], &[0], &[0], &[0], &[], &[]],
        );
        let mask = HashMap::from([(0, 1)]);
        assert_eq!(g.get_successors((0, 0), Some(&mask)), vec![(5, 0), (1, 0), (4, 0)]);
    }

    /// 0x00A45F20 over `Neighbours` (0x00A4AB80): a block at or past columns x rows (0x00A4ABA9), or an entrance at or
    /// past its block's count (0x00A4ABD6), has no neighbours, so no successors, with a mask or without.
    #[test]
    fn get_successors_0x00a45f20_of_a_node_off_the_level_has_none() {
        let g = successors_grid(vec![(1, 0)], [&[], &[0], &[], &[], &[], &[], &[], &[]]);
        assert_eq!(g.get_successors((0, 0), None), vec![(1, 0)]);
        assert_eq!(g.get_successors((8, 0), None), Vec::<(u32, u8)>::new());
        assert_eq!(g.get_successors((0, 1), None), Vec::<(u32, u8)>::new());
        assert_eq!(g.get_successors((2, 0), None), Vec::<(u32, u8)>::new());
        let mask = HashMap::from([(0, 1)]);
        assert_eq!(g.get_successors((8, 0), Some(&mask)), Vec::<(u32, u8)>::new());
    }

    /// `Neighbours` (0x00A4AB8F) empties its output before it fills it: the neighbours of a node with none, asked after
    /// those of a node with some, are none.
    #[test]
    fn neighbours_0x00a4ab80_answers_only_the_nodes_own() {
        let g = successors_grid(vec![(1, 0), (4, 0)], [&[], &[0], &[], &[], &[0], &[], &[], &[]]);
        assert_eq!(g.get_successors((0, 0), None), vec![(1, 0), (4, 0)]);
        assert_eq!(g.get_successors((1, 0), None), Vec::<(u32, u8)>::new());
        assert_eq!(g.get_successors((0, 0), None), vec![(1, 0), (4, 0)]);
    }

    /// 0x00A4AB9A (`JL`) and 0x00A4ABA9 (`JGE` columns * rows): a block below 0 (-1, as an unsigned index u32::MAX) or
    /// at or past the level's 4 * 2 blocks has no neighbours; block 0 has its own.
    #[test]
    fn neighbours_0x00a4ab80_a_block_off_the_level_has_none() {
        let g = successors_grid(vec![(1, 0)], [&[], &[0], &[], &[], &[], &[], &[], &[]]);
        assert_eq!(g.get_successors((0, 0), None), vec![(1, 0)]);
        assert_eq!(g.get_successors((8, 0), None), Vec::<(u32, u8)>::new());
        assert_eq!(g.get_successors((9, 0), None), Vec::<(u32, u8)>::new());
        assert_eq!(g.get_successors((u32::MAX, 0), None), Vec::<(u32, u8)>::new());
    }

    /// 0x00A4ABCA-0x00A4ABD6: an entrance at or past its block's count (the byte at +2 of the block's record) has no
    /// neighbours: block 0 has two, so entrance 1 is on the level and 2 and 255 are not.
    #[test]
    fn neighbours_0x00a4ab80_an_entrance_past_its_blocks_count_has_none() {
        let mut g = successors_grid(vec![(1, 0)], [&[0], &[0], &[], &[], &[], &[], &[], &[]]);
        let mut levels = (*g.levels).clone();
        levels[0].blocks[0][1].edges = vec![(4, 0)];
        g.levels = Arc::new(levels);
        assert_eq!(g.get_successors((0, 1), None), vec![(4, 0)]);
        assert_eq!(g.get_successors((0, 2), None), Vec::<(u32, u8)>::new());
        assert_eq!(g.get_successors((0, 255), None), Vec::<(u32, u8)>::new());
    }

    /// 0x00A4AD03-0x00A4AD12: one neighbour an edge, from EdgesBegin to EdgesEnd in their stored order, the same block
    /// twice where two edges lead to it.
    #[test]
    fn neighbours_0x00a4ab80_one_neighbour_an_edge_in_order() {
        let edges = vec![(5, 0), (1, 1), (4, 0), (1, 0)];
        let g = successors_grid(edges.clone(), [&[], &[0, 0], &[], &[], &[0], &[0], &[], &[]]);
        assert_eq!(g.get_successors((0, 0), None), edges);
    }

    /// The jump table at 0x00A4AC6F: the neighbour's block is the node's offset by the edge's direction, here from
    /// block 0 of a 4-wide level the right (+1), the down (+columns) and the down-right (+columns + 1) ones, each kept
    /// as the block it names.
    #[test]
    fn neighbours_0x00a4ab80_the_direction_names_the_neighbouring_block() {
        let columns = 4;
        let (right, down, down_right) = (1u32, columns, columns + 1);
        let g = successors_grid(
            vec![(right, 0), (down, 0), (down_right, 0)],
            [&[], &[0], &[], &[], &[0], &[0], &[], &[]],
        );
        assert_eq!(g.get_successors((0, 0), None), vec![(1, 0), (4, 0), (5, 0)]);
    }

    /// 0x00A4AC54 (`AND CL, 0x1F`): the neighbour's entrance is the edge byte's low five bits, up to 31: an edge to
    /// entrance 31 of a block of 32 is that entrance.
    #[test]
    fn neighbours_0x00a4ab80_the_entrance_is_five_bits_up_to_31() {
        let parents = [0; 32];
        let g = successors_grid(vec![(1, 31), (1, 0)], [&[], &parents, &[], &[], &[], &[], &[], &[]]);
        assert_eq!(g.get_successors((0, 0), None), vec![(1, 31), (1, 0)]);
    }

    /// `SetRouteMask` (0x00A464D0) with 0x00A45F20: the route's super nodes set the bit `entrance & 31` of their
    /// block's word, so a route through super entrance 33 lets in a neighbour whose parent entrance is 1.
    #[test]
    fn set_route_mask_0x00a464d0_sets_the_bits_get_successors_tests() {
        assert_eq!(
            WalkGrid::set_route_mask(&[(0, 33), (0, 2), (1, 0)]),
            HashMap::from([(0, 0b110), (1, 1)])
        );
        let g = successors_grid(vec![(1, 0), (1, 1)], [&[], &[1, 3], &[], &[], &[], &[], &[], &[]]);
        let mask = WalkGrid::set_route_mask(&[(0, 33)]);
        assert_eq!(g.get_successors((0, 0), Some(&mask)), vec![(1, 0)]);
    }

    /// `SetRouteMask` (0x00A464D0): each node sets `1 << entrance` in its block's word (0x00A46560-0x00A4656F).
    #[test]
    fn set_route_mask_0x00a464d0_sets_the_entrance_bit_in_the_blocks_word() {
        assert_eq!(WalkGrid::set_route_mask(&[(3, 0)]), HashMap::from([(3, 1)]));
        assert_eq!(WalkGrid::set_route_mask(&[(1, 5)]), HashMap::from([(1, 1 << 5)]));
        assert_eq!(WalkGrid::set_route_mask(&[(0, 31)]), HashMap::from([(0, 1 << 31)]));
    }

    /// 0x00A46568: `SHL EAX, CL` takes the count mod 32, so entrance 32 is bit 0, 33 bit 1 and 255 bit 31.
    #[test]
    fn set_route_mask_0x00a464d0_takes_the_entrance_mod_32() {
        assert_eq!(WalkGrid::set_route_mask(&[(0, 32)]), HashMap::from([(0, 1)]));
        assert_eq!(WalkGrid::set_route_mask(&[(0, 33)]), HashMap::from([(0, 1 << 1)]));
        assert_eq!(WalkGrid::set_route_mask(&[(0, 255)]), HashMap::from([(0, 1 << 31)]));
    }

    /// 0x00A4656F ORs: the nodes of one block gather in its word, a repeated bit stays one bit, other blocks keep their own.
    #[test]
    fn set_route_mask_0x00a464d0_gathers_a_blocks_nodes_in_one_word() {
        assert_eq!(
            WalkGrid::set_route_mask(&[(0, 0), (2, 3), (0, 4), (0, 4), (2, 1)]),
            HashMap::from([(0, 0b1_0001), (2, 0b1010)])
        );
    }

    /// 0x00A464DE and 0x00A464F0: the mask is cleared and zero-filled, so a block off the route has no bit, and the first
    /// level's successors (0x00A45F20) let in no neighbour under it.
    #[test]
    fn set_route_mask_0x00a464d0_leaves_a_block_off_the_route_empty() {
        let mask = WalkGrid::set_route_mask(&[(0, 0)]);
        assert_eq!(mask.get(&1).copied().unwrap_or(0), 0);
        // Block 1 is under super block 0, block 2 under super block 1; both neighbours have parent entrance 0.
        let g = successors_grid(vec![(1, 0), (2, 0)], [&[], &[0], &[0], &[], &[], &[], &[], &[]]);
        assert_eq!(g.get_successors((0, 0), Some(&mask)), vec![(1, 0)]);
    }

    /// 0x00A464DE: each call starts from a cleared mask; a bit of an earlier route is not in a later one's.
    #[test]
    fn set_route_mask_0x00a464d0_replaces_the_earlier_mask() {
        let g = successors_grid(vec![(1, 0), (2, 0)], [&[], &[0], &[0], &[], &[], &[], &[], &[]]);
        let first = WalkGrid::set_route_mask(&[(0, 0), (1, 0)]);
        assert_eq!(g.get_successors((0, 0), Some(&first)), vec![(1, 0), (2, 0)]);
        let second = WalkGrid::set_route_mask(&[(1, 0)]);
        assert_eq!(second, HashMap::from([(1, 1)]));
        assert_eq!(g.get_successors((0, 0), Some(&second)), vec![(2, 0)]);
    }

    /// 0x00A46504: an empty route skips the loop, a mask with no bits, which on two levels lets in no neighbour.
    #[test]
    fn set_route_mask_0x00a464d0_of_an_empty_route_has_no_bits() {
        let mask = WalkGrid::set_route_mask(&[]);
        assert!(mask.values().all(|w| *w == 0));
        let g = successors_grid(vec![(1, 0), (2, 0)], [&[], &[0], &[0], &[], &[], &[], &[], &[]]);
        assert_eq!(g.get_successors((0, 0), Some(&mask)), Vec::<(u32, u8)>::new());
    }

    /// The penalty a charge adds in `MapSuperAbstractionSearchEnvironment::Cost` (0x00A45670): twice `SuperBlockCells`
    /// (0x00A49CB0, itself twice the first level's block cells).
    fn super_side(g: &WalkGrid) -> f32 {
        (2 * g.super_block_cells()) as f32
    }

    /// Sets a cell's placeable counter (bits 4-5) to 1.
    fn set_placeable_counter(g: &mut WalkGrid, (r, c): (i32, i32)) {
        g.bytes[(r * g.columns + c) as usize] |= 1 << 4;
    }

    /// Sets a cell's crowd ring counter (bits 6-7) to 1.
    fn set_ring(g: &mut WalkGrid, (r, c): (i32, i32)) {
        g.bytes[(r * g.columns + c) as usize] |= 1 << 6;
    }

    /// 0x00A45670: the octile distance, the diagonal steps times the double sqrt(2) at 0x00B55040 plus the straight ones,
    /// rounded to a float once (0x00A4572B).
    #[test]
    fn map_super_abstraction_cost_0x00a45670_is_the_octile_distance_rounded_once() {
        let g = super_cost_grid();
        // 3 diagonal steps and 2 straight: rows 1 to 4, columns 1 to 6; either way round.
        let expected = (3.0 * std::f64::consts::SQRT_2 + 2.0) as f32;
        assert_eq!(g.map_super_abstraction_cost((1, 1), (4, 6), false), expected);
        assert_eq!(g.map_super_abstraction_cost((4, 6), (1, 1), false), expected);
        assert_eq!(g.map_super_abstraction_cost((1, 1), (1, 6), false), 5.0);
    }

    /// 0x00A45670: a step onto the goal (0x00A4571F) is the bare distance, whatever its cell holds.
    #[test]
    fn map_super_abstraction_cost_0x00a45670_onto_the_goal_is_the_bare_distance() {
        let mut g = super_cost_grid();
        let to = (5, 5);
        g.set_kind(to.0, to.1, KIND_WALL);
        set_placeable_counter(&mut g, to);
        assert_eq!(g.map_super_abstraction_cost((5, 1), to, true), 4.0);
    }

    /// 0x00A45670: a step of no distance (0x00A45739-0x00A45742) costs 0, whatever its cell holds.
    #[test]
    fn map_super_abstraction_cost_0x00a45670_no_distance_costs_nothing() {
        let mut g = super_cost_grid();
        let at = (5, 5);
        g.set_kind(at.0, at.1, KIND_WALL);
        set_placeable_counter(&mut g, at);
        assert_eq!(g.map_super_abstraction_cost(at, at, false), 0.0);
    }

    /// 0x00A45670: a placeable counter on the cell stepped onto adds twice `SuperBlockCells` (0x00A4574F, 0x00A4575B).
    #[test]
    fn map_super_abstraction_cost_0x00a45670_a_placeable_counter_adds_twice_super_block_cells() {
        let mut g = super_cost_grid();
        let to = (5, 5);
        set_placeable_counter(&mut g, to);
        assert_eq!(g.map_super_abstraction_cost((5, 1), to, false), 4.0 + super_side(&g));
    }

    /// 0x00A45670: kind 8 and up, kind 6, or a crowd ring on the cell (0x00A45783-0x00A457B6) adds twice `SuperBlockCells`
    /// once, all three together included; kinds 5 and 7 and the rest add nothing.
    #[test]
    fn map_super_abstraction_cost_0x00a45670_a_wall_a_stamp_or_a_ring_adds_once() {
        let from = (5, 1);
        let to = (5, 5);
        let side = super_side(&super_cost_grid());
        for kind in 0..16u8 {
            let mut g = super_cost_grid();
            g.set_kind(to.0, to.1, kind);
            let charged = kind >= KIND_WALL || kind == 6;
            let expected = if charged { 4.0 + side } else { 4.0 };
            assert_eq!(g.map_super_abstraction_cost(from, to, false), expected, "kind {kind}");
        }
        let mut g = super_cost_grid();
        set_ring(&mut g, to);
        assert_eq!(g.map_super_abstraction_cost(from, to, false), 4.0 + side, "a ring");
        g.set_kind(to.0, to.1, 6);
        assert_eq!(
            g.map_super_abstraction_cost(from, to, false),
            4.0 + side,
            "a ring on a stamp: once"
        );
        g.set_kind(to.0, to.1, KIND_WALL);
        assert_eq!(
            g.map_super_abstraction_cost(from, to, false),
            4.0 + side,
            "a ring on a wall: once"
        );
    }

    /// 0x00A45670: the placeable counter's charge and the cell's are both made, each added and rounded to a float in turn
    /// (0x00A4576E, 0x00A457CE).
    #[test]
    fn map_super_abstraction_cost_0x00a45670_both_charges_add_in_turn() {
        let mut g = super_cost_grid();
        let (from, to) = ((1, 1), (4, 6));
        set_placeable_counter(&mut g, to);
        g.set_kind(to.0, to.1, KIND_WALL);
        let side = super_side(&g);
        let distance = (3.0 * std::f64::consts::SQRT_2 + 2.0) as f32;
        let once = distance + side;
        assert_eq!(g.map_super_abstraction_cost(from, to, false), once + side);
    }

    /// 0x00A45670 has no neighbour scan (no `CanStepOnto` between 0x00A45670 and 0x00A457DD): a cell beside walls costs
    /// the bare distance.
    #[test]
    fn map_super_abstraction_cost_0x00a45670_minds_no_neighbours() {
        let mut g = super_cost_grid();
        let to = (5, 5);
        for (dr, dc) in [(-1, -1), (-1, 0), (-1, 1), (0, -1), (0, 1), (1, -1), (1, 0), (1, 1)] {
            g.set_kind(to.0 + dr, to.1 + dc, KIND_WALL);
        }
        assert_eq!(g.map_super_abstraction_cost((5, 1), to, false), 4.0);
    }

    /// 0x00A45670 reads the cell of the node stepped onto (0x00A4574D, 0x00A45779), not the one stepped from; and as (row,
    /// column): a charge at (2, 7) adds nothing for a node at (7, 2).
    #[test]
    fn map_super_abstraction_cost_0x00a45670_reads_the_to_cell_alone() {
        let mut g = super_cost_grid();
        let charged = (2, 7);
        g.set_kind(charged.0, charged.1, KIND_WALL);
        let side = super_side(&g);
        assert_eq!(g.map_super_abstraction_cost(charged, (2, 3), false), 4.0, "leaving it");
        assert_eq!(
            g.map_super_abstraction_cost((2, 3), charged, false),
            4.0 + side,
            "onto it"
        );
        assert_eq!(
            g.map_super_abstraction_cost((7, 6), (7, 2), false),
            4.0,
            "the transposed cell"
        );
    }

    /// The super route's A* (over 0x00A45670) weighs a charged node against a detour: a step onto a stamped cell costs more
    /// than a longer step onto open ground, as long as the detour is under twice `SuperBlockCells` longer.
    #[test]
    fn map_super_abstraction_cost_0x00a45670_makes_a_short_detour_cheaper_than_a_charged_node() {
        let mut g = super_cost_grid();
        let from = (5, 1);
        let (stamped, open) = ((5, 4), (8, 4));
        g.set_kind(stamped.0, stamped.1, 6);
        let charged = g.map_super_abstraction_cost(from, stamped, false);
        let detour = g.map_super_abstraction_cost(from, open, false);
        assert!(
            detour > g.map_super_abstraction_cost(from, stamped, true),
            "the detour is longer"
        );
        assert!(detour < charged);
    }

    /// Fixture: a block past the level's.
    const OFF_LEVEL: u32 = 99;

    /// The charge 0x00A457E0 adds: twice the first level's block cells (0x00A458FE, 0x00A45A43).
    const FIRST_SIDE: f32 = (2 * FIRST_TEST_BLOCK_CELLS) as f32;

    /// 0x00A457E0: the octile distance, the diagonals times the double sqrt(2) at 0x00B55040 plus the straight steps,
    /// rounded to a float once (0x00A4589C); either way round.
    #[test]
    fn map_abstraction_cost_0x00a457e0_is_the_octile_distance_rounded_once() {
        let g = first_cost_grid();
        let m = narrow_mover(&g);
        let expected = (3.0 * std::f64::consts::SQRT_2 + 2.0) as f32;
        assert_eq!(g.map_abstraction_cost((1, 1), (4, 6), ONE_ENTRANCE, false, m), expected);
        assert_eq!(g.map_abstraction_cost((4, 6), (1, 1), ONE_ENTRANCE, false, m), expected);
        assert_eq!(g.map_abstraction_cost((2, 0), (2, 4), ONE_ENTRANCE, false, m), 4.0);
    }

    /// 0x00A457E0: a step onto the goal (0x00A45896) is the bare distance, whatever its cell and block hold.
    #[test]
    fn map_abstraction_cost_0x00a457e0_onto_the_goal_is_the_bare_distance() {
        let mut g = first_cost_grid();
        let to = (2, 4);
        g.set_kind(to.0, to.1, KIND_WALL);
        set_placeable_counter(&mut g, to);
        let m = wide_mover(&g);
        assert_eq!(g.map_abstraction_cost((2, 0), to, TWO_ENTRANCES, true, m), 4.0);
    }

    /// 0x00A457E0: a step of no distance (0x00A458AA-0x00A458B3) costs 0, whatever its cell and block hold.
    #[test]
    fn map_abstraction_cost_0x00a457e0_no_distance_costs_nothing() {
        let mut g = first_cost_grid();
        let at = (2, 4);
        g.set_kind(at.0, at.1, KIND_WALL);
        set_placeable_counter(&mut g, at);
        let m = wide_mover(&g);
        assert_eq!(g.map_abstraction_cost(at, at, TWO_ENTRANCES, false, m), 0.0);
    }

    /// 0x00A457E0: 1 more onto a block whose `EntranceCount` (0x00A49CC0) is other than 1 (0x00A458D0): two entrances, or a
    /// block off the level (-1); none for one entrance.
    #[test]
    fn map_abstraction_cost_0x00a457e0_adds_1_unless_the_block_has_one_entrance() {
        let g = first_cost_grid();
        let m = narrow_mover(&g);
        let (from, to) = ((2, 0), (2, 4));
        assert_eq!(g.map_abstraction_cost(from, to, ONE_ENTRANCE, false, m), 4.0);
        assert_eq!(g.map_abstraction_cost(from, to, TWO_ENTRANCES, false, m), 5.0);
        assert_eq!(g.map_abstraction_cost(from, to, OFF_LEVEL, false, m), 5.0);
    }

    /// 0x00A457E0: a placeable counter on the cell stepped onto adds twice the block cells (0x00A458F0-0x00A4590C).
    #[test]
    fn map_abstraction_cost_0x00a457e0_a_placeable_counter_adds_twice_the_block_cells() {
        let mut g = first_cost_grid();
        let to = (2, 4);
        set_placeable_counter(&mut g, to);
        let m = narrow_mover(&g);
        assert_eq!(
            g.map_abstraction_cost((2, 0), to, ONE_ENTRANCE, false, m),
            4.0 + FIRST_SIDE
        );
    }

    /// 0x00A457E0: kind 8 and up, kind 6, or a crowd ring on the cell (0x00A4592A, 0x00A45932, 0x00A4594D) adds twice the
    /// block cells once, together too; kinds 5 and 7 and the rest nothing.
    #[test]
    fn map_abstraction_cost_0x00a457e0_a_wall_a_stamp_or_a_ring_adds_once() {
        let (from, to) = ((2, 0), (2, 4));
        for kind in 0..16u8 {
            let mut g = first_cost_grid();
            let m = narrow_mover(&g);
            g.set_kind(to.0, to.1, kind);
            let charged = kind >= KIND_WALL || kind == 6;
            let expected = if charged { 4.0 + FIRST_SIDE } else { 4.0 };
            assert_eq!(
                g.map_abstraction_cost(from, to, ONE_ENTRANCE, false, m),
                expected,
                "kind {kind}"
            );
        }
        let mut g = first_cost_grid();
        let m = narrow_mover(&g);
        set_ring(&mut g, to);
        assert_eq!(
            g.map_abstraction_cost(from, to, ONE_ENTRANCE, false, m),
            4.0 + FIRST_SIDE,
            "a ring"
        );
        g.set_kind(to.0, to.1, 6);
        assert_eq!(
            g.map_abstraction_cost(from, to, ONE_ENTRANCE, false, m),
            4.0 + FIRST_SIDE,
            "a ring on a stamp"
        );
        g.set_kind(to.0, to.1, KIND_WALL);
        assert_eq!(
            g.map_abstraction_cost(from, to, ONE_ENTRANCE, false, m),
            4.0 + FIRST_SIDE,
            "a ring on a wall"
        );
    }

    /// 0x00A457E0: for a wide mover (the environment's byte +4, 0x00A45955) any of the eight neighbours that `CanStepOnto`
    /// (0x00A455A0) refuses, kind 8 and up or off the grid, adds the charge; for a narrow mover 0x00A45958 jumps past the eight calls, and a
    /// neighbour of kind 7 or under is no charge.
    #[test]
    fn map_abstraction_cost_0x00a457e0_a_wide_mover_minds_each_blocked_neighbour() {
        let (from, to) = ((5, 1), (5, 5));
        for (dr, dc) in [(-1, -1), (-1, 0), (-1, 1), (0, -1), (0, 1), (1, -1), (1, 0), (1, 1)] {
            let mut g = first_cost_grid();
            let (wide, narrow) = (wide_mover(&g), narrow_mover(&g));
            g.set_kind(to.0 + dr, to.1 + dc, KIND_DOOR);
            assert_eq!(
                g.map_abstraction_cost(from, to, ONE_ENTRANCE, false, wide),
                4.0,
                "({dr}, {dc}) a door"
            );
            g.set_kind(to.0 + dr, to.1 + dc, KIND_WALL);
            assert_eq!(
                g.map_abstraction_cost(from, to, ONE_ENTRANCE, false, wide),
                4.0 + FIRST_SIDE,
                "({dr}, {dc})"
            );
            assert_eq!(
                g.map_abstraction_cost(from, to, ONE_ENTRANCE, false, narrow),
                4.0,
                "({dr}, {dc}) narrow"
            );
        }
        // A cell on the grid's edge: its neighbours off the grid are kind 9.
        let g = first_cost_grid();
        let edge = (0, 5);
        assert_eq!(
            g.map_abstraction_cost((0, 1), edge, ONE_ENTRANCE, false, wide_mover(&g)),
            4.0 + FIRST_SIDE
        );
        assert_eq!(
            g.map_abstraction_cost((0, 1), edge, ONE_ENTRANCE, false, narrow_mover(&g)),
            4.0
        );
    }

    /// 0x00A457E0: a wide mover's blocked neighbour and the cell's own wall are one charge (both to 0x00A45A3E).
    #[test]
    fn map_abstraction_cost_0x00a457e0_the_neighbour_and_the_cell_are_one_charge() {
        let mut g = first_cost_grid();
        let to = (5, 5);
        g.set_kind(to.0, to.1, KIND_WALL);
        g.set_kind(to.0, to.1 + 1, KIND_WALL);
        set_ring(&mut g, to);
        let m = wide_mover(&g);
        assert_eq!(
            g.map_abstraction_cost((5, 1), to, ONE_ENTRANCE, false, m),
            4.0 + FIRST_SIDE
        );
    }

    /// 0x00A457E0 adds and rounds to a float in turn: the entrance's 1 (0x00A458DF), the counter's side (0x00A4590C), the
    /// cell's (0x00A45A51).
    #[test]
    fn map_abstraction_cost_0x00a457e0_adds_its_charges_in_turn() {
        let mut g = first_cost_grid();
        let (from, to) = ((1, 1), (4, 6));
        set_placeable_counter(&mut g, to);
        g.set_kind(to.0, to.1, KIND_WALL);
        let m = narrow_mover(&g);
        let distance = (3.0 * std::f64::consts::SQRT_2 + 2.0) as f32;
        let entrance = distance + 1.0;
        let counter = entrance + FIRST_SIDE;
        assert_eq!(
            g.map_abstraction_cost(from, to, TWO_ENTRANCES, false, m),
            counter + FIRST_SIDE
        );
    }

    /// 0x00A457E0 reads the cell stepped onto (0x00A458BE pushes its column then its row), not the one stepped from, and
    /// as (row, column): a wall at (2, 7) adds nothing for a node at (7, 2).
    #[test]
    fn map_abstraction_cost_0x00a457e0_reads_the_to_cell_alone() {
        let mut g = first_cost_grid();
        let charged = (2, 7);
        g.set_kind(charged.0, charged.1, KIND_WALL);
        let m = narrow_mover(&g);
        assert_eq!(
            g.map_abstraction_cost(charged, (2, 3), ONE_ENTRANCE, false, m),
            4.0,
            "leaving it"
        );
        assert_eq!(
            g.map_abstraction_cost((2, 3), charged, ONE_ENTRANCE, false, m),
            4.0 + FIRST_SIDE,
            "onto it"
        );
        assert_eq!(
            g.map_abstraction_cost((7, 6), (7, 2), ONE_ENTRANCE, false, m),
            4.0,
            "the transposed cell"
        );
    }

    /// The direction code of a step as the engine stores it (0x00A552E0), and the cells of a path where it changes.
    fn turns(path: &[(i32, i32)]) -> usize {
        let steps: Vec<(i32, i32)> = path.windows(2).map(|w| (w[1].0 - w[0].0, w[1].1 - w[0].1)).collect();
        steps.windows(2).filter(|w| w[0] != w[1]).count()
    }

    #[test]
    fn a_wide_mover_pays_the_coarse_penalty_for_a_blocked_neighbour_of_an_entrance_a_narrow_one_does_not() {
        // A door leaf's cell (kind 8) beside the entrance cell (12, 12), as on Ishal's first floor.
        let mut g = make(vec![0u8; 625], 25);
        g.set_kind(12, 13, 8);
        let (narrow, wide) = (
            // A stamp radius of 0.6 x PersonalSpace at the cell's size: PersonalSpace 0.5 / 0.6.
            Mover {
                size: g.cell / 0.6,
                class: 0,
                budget: None,
            },
            Mover {
                size: g.cell / 0.6 + 0.1,
                class: 0,
                budget: None,
            },
        );
        // Wide is 0.6 x PersonalSpace over the cell (MovementController::Step 0x00A62640): the cell's own size is not.
        assert!(!narrow.is_wide(g.cell) && wide.is_wide(g.cell));
        /// Fixture: the penalty's side.
        const SIDE: f32 = 20.0;
        /// Fixture: no penalty.
        const NONE: f32 = 0.0;
        /// Fixture: the entrance cell.
        const ENTRANCE: (i32, i32) = (12, 12);
        /// Fixture: a cell beside the entrance.
        const NEXT_TO: (i32, i32) = (12, 13);
        /// Fixture: a cell far from any blocked one.
        const FAR: (i32, i32) = (5, 5);

        assert_eq!(g.coarse_penalty(NONE, ENTRANCE, SIDE, narrow, true), NONE);
        assert_eq!(g.coarse_penalty(NONE, ENTRANCE, SIDE, wide, true), SIDE);
        // The entrance cell itself kind 8 costs both; a cell with no blocked neighbour costs neither.
        assert_eq!(g.coarse_penalty(NONE, NEXT_TO, SIDE, narrow, true), SIDE);
        assert_eq!(g.coarse_penalty(NONE, FAR, SIDE, wide, true), NONE);
        // The neighbour term and the cell's own are one charge, not two.
        g.set_kind(12, 12, 8);
        assert_eq!(g.coarse_penalty(NONE, ENTRANCE, SIDE, wide, true), SIDE);
        // The second level's cost (0x00A45670) has no neighbour scan: a wide mover beside a kind 8 cell pays nothing for it.
        g.set_kind(12, 12, 0);
        assert_eq!(g.coarse_penalty(NONE, ENTRANCE, SIDE, wide, false), NONE);
    }

    #[test]
    fn a_change_of_direction_costs_a_step_so_the_fine_path_runs_straight_then_diagonal() {
        // Open ground: from (0, 0) to (6, 12) every mix of six diagonal steps and six straight ones costs the same
        // 15; with a charge of 1.0 for each turn (0x00A5534D) the cheapest has one turn, as a zigzag has eleven.
        let g = make(vec![0u8; 20 * 20], 20);
        let path = g.search((0, 0), (6, 12), Mover::default()).expect("a path");
        assert_eq!(path.len(), 13);
        assert_eq!(turns(&path), 1, "{path:?}");
        // Without the charge a cell's step cost is the step alone: the retry after a failed leg (penalties off).
        let mut stamped = make(vec![0u8; 100], 10);
        stamped.set_kind(5, 4, 6);
        assert!(stamped.step_cost((5, 4), false, Mover::default(), true, (0, 0)) > 1.0);
        assert_eq!(stamped.step_cost((5, 4), false, Mover::default(), false, (0, 0)), 1.0);
        assert_eq!(stamped.step_cost((5, 4), true, Mover::default(), false, (0, 0)), 1.5);
    }

    /// Fixture: the cell the step-cost tests price, in the middle of a 10 by 10 grid.
    const COST_CELL: (i32, i32) = (5, 5);
    /// Fixture: a goal away from [`COST_CELL`] and its neighbours.
    const COST_GOAL: (i32, i32) = (0, 9);

    /// A 10 by 10 grid of kind 0 with the given cells' whole bytes: the kind in bits 0-3, the placeable counter in 4-5,
    /// the crowding ring in 6-7.
    fn cost_grid(cells: &[((i32, i32), u8)]) -> WalkGrid {
        let mut bytes = vec![0u8; 100];
        for &((r, c), b) in cells {
            bytes[(r * 10 + c) as usize] = b;
        }
        make(bytes, 10)
    }

    /// `MapSearchEnvironment::Cost` (0x00A45AA0): the octile distance, 1 an orthogonal step, 1.5 a diagonal (the 1.5 at
    /// 0x00B03BE8), on a cell with nothing to charge.
    #[test]
    fn cost_0x00a45aa0_is_one_orthogonal_and_one_and_a_half_diagonal() {
        let g = cost_grid(&[]);
        for m in [class(0), class(1)] {
            assert_eq!(g.step_cost(COST_CELL, false, m, true, COST_GOAL), 1.0);
            assert_eq!(g.step_cost(COST_CELL, true, m, true, COST_GOAL), 1.5);
        }
    }

    /// 0x00A45B28: the penalties-off byte (+8) returns the bare distance, whatever the cell holds.
    #[test]
    fn cost_0x00a45aa0_with_penalties_off_is_the_bare_distance() {
        let g = cost_grid(&[(COST_CELL, 7 | 0x10 | 0x40), ((4, 4), 8), ((6, 6), 7)]);
        for m in [class(0), class(1)] {
            assert_eq!(g.step_cost(COST_CELL, false, m, false, COST_GOAL), 1.0);
            assert_eq!(g.step_cost(COST_CELL, true, m, false, COST_GOAL), 1.5);
        }
        let stamp = cost_grid(&[(COST_CELL, 6)]);
        assert_eq!(stamp.step_cost(COST_CELL, false, class(0), false, COST_GOAL), 1.0);
    }

    /// 0x00A45B32: a step onto the goal is the bare distance, charges and all left off.
    #[test]
    fn cost_0x00a45aa0_onto_the_goal_is_the_bare_distance() {
        let g = cost_grid(&[(COST_CELL, 7 | 0x10 | 0x40), ((4, 4), 8), ((6, 6), 7)]);
        for m in [class(0), class(1)] {
            assert_eq!(g.step_cost(COST_CELL, false, m, true, COST_CELL), 1.0);
            assert_eq!(g.step_cost(COST_CELL, true, m, true, COST_CELL), 1.5);
        }
        let stamp = cost_grid(&[(COST_CELL, 6)]);
        assert_eq!(stamp.step_cost(COST_CELL, false, class(0), true, COST_CELL), 1.0);
    }

    /// 0x00A45B76-0x00A45B85: a mover without the +0xC0 byte (class 0) pays 7 (0x00B21118) on kind 6, nothing on kind 5.
    #[test]
    fn cost_0x00a45aa0_class_zero_pays_seven_on_kind_six_only() {
        let six = cost_grid(&[(COST_CELL, 6)]);
        assert_eq!(six.step_cost(COST_CELL, false, class(0), true, COST_GOAL), 8.0);
        assert_eq!(six.step_cost(COST_CELL, true, class(0), true, COST_GOAL), 8.5);
        let five = cost_grid(&[(COST_CELL, 5)]);
        assert_eq!(five.step_cost(COST_CELL, false, class(0), true, COST_GOAL), 1.0);
    }

    /// 0x00A45B5C-0x00A45B6E: a mover with the +0xC0 byte (class != 0) pays 7 on kind 5, nothing on kind 6.
    #[test]
    fn cost_0x00a45aa0_other_class_pays_seven_on_kind_five_only() {
        let five = cost_grid(&[(COST_CELL, 5)]);
        assert_eq!(five.step_cost(COST_CELL, false, class(1), true, COST_GOAL), 8.0);
        assert_eq!(five.step_cost(COST_CELL, true, class(1), true, COST_GOAL), 8.5);
        let six = cost_grid(&[(COST_CELL, 6)]);
        assert_eq!(six.step_cost(COST_CELL, false, class(1), true, COST_GOAL), 1.0);
    }

    /// 0x00A45B89-0x00A45BB3: for class 0 a ring counter of 1, 2 or 3 adds a flat 3 (`CellRingCounter` 0x00A49240 answers 0
    /// or 1, times the weight 3.0 at 0x00C1CDE8).
    #[test]
    fn cost_0x00a45aa0_class_zero_pays_a_flat_three_on_any_ring_count() {
        for ring in 1..=3u8 {
            let g = cost_grid(&[(COST_CELL, ring << 6)]);
            assert_eq!(
                g.step_cost(COST_CELL, false, class(0), true, COST_GOAL),
                4.0,
                "ring {ring}"
            );
            assert_eq!(
                g.step_cost(COST_CELL, true, class(0), true, COST_GOAL),
                4.5,
                "ring {ring}"
            );
        }
    }

    /// The +0xC0 branch (0x00A45B65) never reads the ring: a class != 0 mover pays nothing for it.
    #[test]
    fn cost_0x00a45aa0_other_class_pays_nothing_for_the_ring() {
        for ring in 1..=3u8 {
            let g = cost_grid(&[(COST_CELL, ring << 6)]);
            assert_eq!(
                g.step_cost(COST_CELL, false, class(1), true, COST_GOAL),
                1.0,
                "ring {ring}"
            );
        }
    }

    /// 0x00A45BB7-0x00A45BC0: kind 7 adds 8 (0x00B1B7C8) for either class.
    #[test]
    fn cost_0x00a45aa0_kind_seven_pays_eight_for_either_class() {
        let g = cost_grid(&[(COST_CELL, KIND_DOOR)]);
        for m in [class(0), class(1)] {
            assert_eq!(g.step_cost(COST_CELL, false, m, true, COST_GOAL), 9.0);
            assert_eq!(g.step_cost(COST_CELL, true, m, true, COST_GOAL), 9.5);
        }
    }

    /// 0x00A45BCA-0x00A45C4B: each diagonal neighbour of kind 8 and up adds 1 (an unsigned `JC` against 8); off the grid
    /// is kind 9 and counts; an orthogonal neighbour is never read.
    #[test]
    fn cost_0x00a45aa0_each_diagonal_wall_adds_one() {
        let (r, c) = COST_CELL;
        let diagonals = [(r + 1, c + 1), (r - 1, c - 1), (r + 1, c - 1), (r - 1, c + 1)];
        for n in 1..=4 {
            let cells: Vec<_> = diagonals[..n]
                .iter()
                .zip([8u8, 9, 15, 8])
                .map(|(&cell, kind)| (cell, kind))
                .collect();
            let g = cost_grid(&cells);
            assert_eq!(g.step_cost(COST_CELL, false, class(0), true, COST_GOAL), 1.0 + n as f32);
        }
        let orthogonal = cost_grid(&[((r + 1, c), 8), ((r - 1, c), 8), ((r, c + 1), 9), ((r, c - 1), 15)]);
        assert_eq!(orthogonal.step_cost(COST_CELL, false, class(0), true, COST_GOAL), 1.0);
        // The corner (0, 0) has three diagonals off the grid.
        let open = cost_grid(&[]);
        assert_eq!(open.step_cost((0, 0), false, class(0), true, COST_GOAL), 4.0);
    }

    /// 0x00A45C4F-0x00A45CA3: a diagonal neighbour of kind 7 adds 1, once however many there are; an orthogonal one adds
    /// nothing.
    #[test]
    fn cost_0x00a45aa0_any_diagonal_kind_seven_adds_one_once() {
        let (r, c) = COST_CELL;
        let one = cost_grid(&[((r - 1, c + 1), KIND_DOOR)]);
        assert_eq!(one.step_cost(COST_CELL, false, class(0), true, COST_GOAL), 2.0);
        let all = cost_grid(&[
            ((r + 1, c + 1), KIND_DOOR),
            ((r - 1, c - 1), KIND_DOOR),
            ((r + 1, c - 1), KIND_DOOR),
            ((r - 1, c + 1), KIND_DOOR),
        ]);
        assert_eq!(all.step_cost(COST_CELL, false, class(1), true, COST_GOAL), 2.0);
        let orthogonal = cost_grid(&[((r + 1, c), KIND_DOOR), ((r, c - 1), KIND_DOOR)]);
        assert_eq!(orthogonal.step_cost(COST_CELL, false, class(0), true, COST_GOAL), 1.0);
    }

    /// 0x00A45CA7-0x00A45CBF: a placeable counter (bits 4-5, 0x00A49160) of 1 to 3 adds 2 (0x00AE7108), for either class.
    #[test]
    fn cost_0x00a45aa0_a_placeable_counter_adds_two() {
        for count in 1..=3u8 {
            let g = cost_grid(&[(COST_CELL, count << 4)]);
            for m in [class(0), class(1)] {
                assert_eq!(
                    g.step_cost(COST_CELL, false, m, true, COST_GOAL),
                    3.0,
                    "counter {count}"
                );
            }
        }
    }

    /// The charges add up: a kind 6 cell with the ring and a placeable counter, a diagonal wall and a diagonal kind 7 is
    /// 1 + 7 + 3 + 1 + 1 + 2 for class 0; a kind 7 cell with all the same is 1 + 8 + 3 + 1 + 1 + 2.
    #[test]
    fn cost_0x00a45aa0_charges_add_together() {
        let (r, c) = COST_CELL;
        let around = [((r + 1, c + 1), 8u8), ((r - 1, c - 1), KIND_DOOR)];
        let mut cells = vec![(COST_CELL, 6 | 0x10 | 0x40)];
        cells.extend(around);
        let g = cost_grid(&cells);
        assert_eq!(g.step_cost(COST_CELL, false, class(0), true, COST_GOAL), 15.0);
        assert_eq!(g.step_cost(COST_CELL, true, class(0), true, COST_GOAL), 15.5);
        // Class != 0 on the same cell: no stamp, no ring.
        assert_eq!(g.step_cost(COST_CELL, false, class(1), true, COST_GOAL), 5.0);
        let mut cells = vec![(COST_CELL, KIND_DOOR | 0x10 | 0x40)];
        cells.extend(around);
        let g = cost_grid(&cells);
        assert_eq!(g.step_cost(COST_CELL, false, class(0), true, COST_GOAL), 16.0);
    }

    /// Writes a cell's whole byte: the kind in bits 0-3, the ring in 6-7.
    fn set_byte(g: &mut WalkGrid, (r, c): (i32, i32), byte: u8) {
        let i = (r * g.columns + c) as usize;
        g.bytes[i] = byte;
    }

    /// The four straight neighbours of [`FROM_CELL`], in GetSuccessors' order: east, west, south, north.
    fn straight_of_from() -> [(i32, i32); 4] {
        let (r, c) = FROM_CELL;
        [(r, c + 1), (r, c - 1), (r + 1, c), (r - 1, c)]
    }

    /// GetSuccessors (0x00A461A0): with the crowding filter off a straight neighbour is a successor exactly where `CanStep`
    /// (0x00A455C0) passes: open level ground, not a wall, not a step over half a metre.
    #[test]
    fn get_successors_0x00a461a0_a_straight_neighbour_is_one_exactly_where_can_step_passes() {
        let m = Mover::default();
        for to in straight_of_from() {
            let mut g = stepped_grid();
            assert!(g.can_step(FROM_CELL, to));
            assert!(g.step_ok(FROM_CELL, to, m, false));
            set_byte(&mut g, to, KIND_WALL);
            assert!(!g.can_step(FROM_CELL, to));
            assert!(!g.step_ok(FROM_CELL, to, m, false), "a wall at {to:?}");
            let mut g = stepped_grid();
            set_height(&mut g, to, 9);
            assert!(!g.can_step(FROM_CELL, to));
            assert!(!g.step_ok(FROM_CELL, to, m, false), "a step up at {to:?}");
        }
    }

    /// 0x00A461EE-0x00A46200 and its like for every neighbour: with the filter on, a neighbour whose ring counter is 1, 2 or
    /// 3 is refused.
    #[test]
    fn get_successors_0x00a461a0_with_the_filter_on_a_crowded_neighbour_is_refused() {
        let m = wide_mover(&stepped_grid());
        for to in straight_of_from() {
            for ring in 1..=3u8 {
                let mut g = stepped_grid();
                set_byte(&mut g, to, ring << 6);
                assert!(g.can_step(FROM_CELL, to));
                assert!(!g.step_ok(FROM_CELL, to, m, true), "ring {ring} at {to:?}");
            }
        }
    }

    /// 0x00A461F2: with the filter byte (+4) 0 the `JZ` jumps past `CellRingCounter` (0x00A461F9) to the push (0x00A46202), so
    /// a crowded neighbour that passes `CanStep` is a successor.
    #[test]
    fn get_successors_0x00a461a0_with_the_filter_off_a_crowded_neighbour_is_accepted() {
        let m = wide_mover(&stepped_grid());
        for to in straight_of_from() {
            for ring in 1..=3u8 {
                let mut g = stepped_grid();
                set_byte(&mut g, to, ring << 6);
                assert!(g.step_ok(FROM_CELL, to, m, false), "ring {ring} at {to:?}");
            }
        }
        // A narrow mover is never filtered (the byte +4 is the wide mover's).
        let mut g = stepped_grid();
        set_byte(&mut g, EAST_CELL, 1 << 6);
        assert!(g.step_ok(FROM_CELL, EAST_CELL, Mover::default(), true));
    }

    /// 0x00A46343-0x00A46462: a diagonal needs both its straight neighbours accepted; a wall on one refuses the two
    /// diagonals beside it and leaves the other two.
    #[test]
    fn get_successors_0x00a461a0_a_wall_beside_a_diagonal_refuses_it() {
        let (r, c) = FROM_CELL;
        let m = Mover::default();
        let mut g = stepped_grid();
        set_byte(&mut g, (r, c + 1), KIND_WALL);
        assert!(g.can_step(FROM_CELL, (r + 1, c + 1)));
        assert!(!g.step_ok(FROM_CELL, (r + 1, c + 1), m, false));
        assert!(!g.step_ok(FROM_CELL, (r - 1, c + 1), m, false));
        assert!(g.step_ok(FROM_CELL, (r + 1, c - 1), m, false));
        assert!(g.step_ok(FROM_CELL, (r - 1, c - 1), m, false));
        let mut g = stepped_grid();
        set_byte(&mut g, (r - 1, c), KIND_WALL);
        assert!(!g.step_ok(FROM_CELL, (r - 1, c - 1), m, false));
        assert!(!g.step_ok(FROM_CELL, (r - 1, c + 1), m, false));
        assert!(g.step_ok(FROM_CELL, (r + 1, c - 1), m, false));
        assert!(g.step_ok(FROM_CELL, (r + 1, c + 1), m, false));
    }

    /// The flags +0x11, +0x13, +0x15 and +0x16 (0x00A4622F, 0x00A46288, 0x00A462E0, 0x00A4633E): a straight neighbour of
    /// kind 7 is itself a successor but refuses the two diagonals beside it.
    #[test]
    fn get_successors_0x00a461a0_a_kind_seven_neighbour_is_taken_but_refuses_its_diagonals() {
        let (r, c) = FROM_CELL;
        let m = Mover::default();
        for (side, beside, away) in [
            (
                (r, c + 1),
                [(r - 1, c + 1), (r + 1, c + 1)],
                [(r - 1, c - 1), (r + 1, c - 1)],
            ),
            (
                (r, c - 1),
                [(r - 1, c - 1), (r + 1, c - 1)],
                [(r - 1, c + 1), (r + 1, c + 1)],
            ),
            (
                (r + 1, c),
                [(r + 1, c - 1), (r + 1, c + 1)],
                [(r - 1, c - 1), (r - 1, c + 1)],
            ),
            (
                (r - 1, c),
                [(r - 1, c - 1), (r - 1, c + 1)],
                [(r + 1, c - 1), (r + 1, c + 1)],
            ),
        ] {
            let mut g = stepped_grid();
            set_byte(&mut g, side, KIND_DOOR);
            assert!(g.step_ok(FROM_CELL, side, m, false), "{side:?} is taken");
            for d in beside {
                assert!(g.can_step(FROM_CELL, d));
                assert!(!g.step_ok(FROM_CELL, d, m, false), "{d:?} beside {side:?}");
            }
            for d in away {
                assert!(g.step_ok(FROM_CELL, d, m, false), "{d:?} away from {side:?}");
            }
        }
    }

    /// With the filter on, a crowded straight neighbour is not accepted, so the diagonals beside it are refused though they
    /// are not crowded; with the filter off they are taken.
    #[test]
    fn get_successors_0x00a461a0_a_crowded_neighbour_refuses_its_diagonals_under_the_filter() {
        let (r, c) = FROM_CELL;
        let m = wide_mover(&stepped_grid());
        let mut g = stepped_grid();
        set_byte(&mut g, (r + 1, c), 1 << 6);
        assert!(!g.step_ok(FROM_CELL, (r + 1, c - 1), m, true));
        assert!(!g.step_ok(FROM_CELL, (r + 1, c + 1), m, true));
        assert!(g.step_ok(FROM_CELL, (r - 1, c - 1), m, true));
        assert!(g.step_ok(FROM_CELL, (r + 1, c - 1), m, false));
        assert!(g.step_ok(FROM_CELL, (r + 1, c + 1), m, false));
    }

    /// 0x00A46362-0x00A46380 and its like: a diagonal whose straight neighbours are both taken still needs `CanStep` onto
    /// itself and, with the filter on, no ring of its own.
    #[test]
    fn get_successors_0x00a461a0_a_diagonal_passes_its_own_tests() {
        let (r, c) = FROM_CELL;
        let diagonal = (r + 1, c + 1);
        let m = wide_mover(&stepped_grid());
        let mut g = stepped_grid();
        set_byte(&mut g, diagonal, KIND_WALL);
        assert!(g.step_ok(FROM_CELL, (r + 1, c), m, true) && g.step_ok(FROM_CELL, (r, c + 1), m, true));
        assert!(!g.step_ok(FROM_CELL, diagonal, m, false));
        let mut g = stepped_grid();
        set_height(&mut g, diagonal, 9);
        assert!(!g.step_ok(FROM_CELL, diagonal, m, false));
        for ring in 1..=3u8 {
            let mut g = stepped_grid();
            set_byte(&mut g, diagonal, ring << 6);
            assert!(!g.step_ok(FROM_CELL, diagonal, m, true), "ring {ring}");
            assert!(g.step_ok(FROM_CELL, diagonal, m, false), "ring {ring}, filter off");
        }
    }

    /// The push_back order (0x00A4621C to 0x00A464B9): east, west, south, north. The fine search keeps the first pushed
    /// node of the smallest heuristic, so where two dead-end neighbours tie for nearest a walled-off goal, the leg ends
    /// on the one listed first.
    #[test]
    fn get_successors_0x00a461a0_lists_east_west_south_north() {
        let (r, c) = FROM_CELL;
        let (east, west, south, north) = ((r, c + 1), (r, c - 1), (r + 1, c), (r - 1, c));
        // (the goal, the two open neighbours, the one listed first)
        for (goal, open, first) in [
            ((r - 1, c + 1), [east, north], east),
            ((r - 1, c - 1), [west, north], west),
            ((r + 1, c + 1), [east, south], east),
            ((r + 1, c - 1), [west, south], west),
        ] {
            let mut g = stepped_grid();
            for row in 0..STEP_SIDE {
                for column in 0..STEP_SIDE {
                    set_byte(&mut g, (row, column), KIND_WALL);
                }
            }
            for cell in [FROM_CELL, open[0], open[1]] {
                set_byte(&mut g, cell, 0);
            }
            let found = g.fine_search(FROM_CELL, goal, Mover::default(), true);
            assert_eq!(found, Some((vec![FROM_CELL, first], false)), "goal {goal:?}");
        }
    }
}
