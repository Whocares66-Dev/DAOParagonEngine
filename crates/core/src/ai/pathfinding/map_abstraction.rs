//! `Pathfinding::MapAbstraction`: the baked two-level graph of blocks and entrances.

use crate::ai::pathfinding::grid::OFF_GRID;
use crate::ai::pathfinding::grid::WalkGrid;

/// The four bits a place byte keeps of each sixteenth (`OverrideSuperEntrancePlace` 0x00A4A9D8, `AND BL, 0xf`).
const NIBBLE_MASK: i32 = 0xF;

/// A second-level block is 2 by 2 first-level blocks (FindChildEntrance 0x00A4A080's base, 2 * (...)).
const CHILD_BLOCKS_PER_SIDE: i32 = 2;

/// The parent byte of a first-level entrance with no second-level entrance over it: DAOLib's -1 (#215) as the
/// unsigned byte `MapAbstraction::ParentEntrance` reads (MOVZX at 0x00A49F54).
const NO_PARENT_ENTRANCE: u8 = 0xFF;

/// An entrance of a block of the pathfinder's coarse grid: its cell, and its edges to entrances of neighbouring blocks,
/// each (block, entrance).
#[derive(Clone, Debug)]
pub struct Entrance {
    pub column: i32,
    pub row: i32,
    pub edges: Vec<(u32, u8)>,
    /// On the first level of a two-level grid, the index of the covering second-level entrance within its parent block
    /// (the block `MapAbstraction::ParentBlock` 0x00A49D10 gives); -1 otherwise (DAOLib #215).
    pub parent: i32,
}

/// A coarse level of the pathfinder's: blocks of `block_cells` cells a side, `columns` by `rows` of them, each with its
/// entrances (blocks row by row).
#[derive(Clone, Debug)]
pub struct GridLevel {
    pub block_cells: i32,
    pub columns: i32,
    pub rows: i32,
    pub blocks: Vec<Vec<Entrance>>,
}

impl WalkGrid {
    /// A cell's block in the first coarse level (0x00A49C70), none off the grid or without levels.
    pub(super) fn block_of(&self, row: i32, column: i32) -> Option<(u32, &GridLevel)> {
        let level = self.levels.first()?;
        if row < 0 || column < 0 || row >= self.rows || column >= self.columns || level.block_cells <= 0 {
            return None;
        }
        let block = column / level.block_cells + (row / level.block_cells) * level.columns;
        Some((block as u32, level))
    }

    /// Which of its block's regions a cell is in (0x00A4BA20): a block of no entrances has none, a block of one has
    /// that one with no look at the cell, and in a block of several the region is [`Self::flood_find_region`]'s.
    pub(crate) fn region_of(&self, row: i32, column: i32) -> Option<usize> {
        let (block, level) = self.block_of(row, column)?;
        match level.blocks.get(block as usize)?.len() {
            0 => None,
            1 => Some(0),
            _ => self.flood_find_region(row, column, block),
        }
    }

    /// `Pathfinding::MapAbstraction::FloodFindRegion` (0x00A4B190): the first entrance of first-level block `block` a
    /// flood from cell (`row`, `column`) reaches. None for a cell of kind 9 or more (`IsWalkableCell` 0x00A49C50 at
    /// 0x00A4B1D2) and for one cut off from every counted entrance (0x00A4B9D4).
    ///
    /// The flood keeps to the block-sized square the cell is in, its corner the cell's row and column rounded down to
    /// a multiple of the side (0x00A4B1FA-0x00A4B21B), not `block`'s corner. It is a queue: each popped cell's place in
    /// its square (its row there times the side plus its column there, 0x00A4B216-0x00A4B219) is compared with the place
    /// of each of `block`'s entrances in its own block, in their order (the place byte at 0x00A4B329,
    /// 0x00A4B2ED-0x00A4B45A); `RegionOfCell` (0x00A4BA20), the one caller, asks with the cell's own block, where the two
    /// squares are one. An entrance there counts when it has two edges or more (0x00A4B352), or exactly one whose far
    /// end has two or more (`Neighbours` 0x00A4AB80, 0x00A4B41D); the first counted one is the answer. Then the cell's
    /// neighbours below, above, left and right, in that order (0x00A4B460, 0x00A4B5C2, 0x00A4B71A, 0x00A4B86B), each
    /// inside the square, not yet queued, and reached by [`Self::can_step_coarse`] (0x00A49BF0) from the popped cell,
    /// are queued and marked.
    ///
    /// Left: the exe's bounds checks on its queue, its marks and the place bytes (every CALL 0x008E11F2), which change
    /// no answer; the edge counts, the exe's over its packed edge bytes and here over the edges DAOLib kept
    /// (0x00A4B34D, see `Neighbours` 0x00A4AB80); the marks, the exe's own vector cleared on each call (0x00A4B1E4)
    /// and here a fresh one.
    pub fn flood_find_region(&self, row: i32, column: i32, block: u32) -> Option<usize> {
        let level = self.levels.first()?;
        let entrances = level.blocks.get(block as usize)?;
        if self.kind(row, column) >= OFF_GRID {
            return None;
        }
        let size = level.block_cells;
        if size <= 0 {
            return None;
        }
        let (top, left) = (size * (row / size), size * (column / size));
        let counted = |k: usize| {
            let edges = entrances[k].edges.len();
            edges > 1
                || (edges == 1 && {
                    let (to_block, to_entrance) = entrances[k].edges[0];
                    level
                        .blocks
                        .get(to_block as usize)
                        .and_then(|b| b.get(to_entrance as usize))
                        .is_some_and(|e| e.edges.len() > 1)
                })
        };
        let mut seen = vec![false; (size * size) as usize];
        let mut queue = std::collections::VecDeque::new();
        let local = |r: i32, c: i32| ((r - top) * size + (c - left)) as usize;
        let place = |e: &Entrance| ((e.row % size) * size + e.column % size) as usize;
        seen[local(row, column)] = true;
        queue.push_back((row, column));
        while let Some((r, c)) = queue.pop_front() {
            if let Some(k) = (0..entrances.len()).find(|&k| place(&entrances[k]) == local(r, c) && counted(k)) {
                return Some(k);
            }
            for (nr, nc) in [(r + 1, c), (r - 1, c), (r, c - 1), (r, c + 1)] {
                let inside = nr >= top && nr < top + size && nc >= left && nc < left + size;
                if inside && !seen[local(nr, nc)] && self.can_step_coarse((r, c), (nr, nc)) {
                    seen[local(nr, nc)] = true;
                    queue.push_back((nr, nc));
                }
            }
        }
        None
    }

    /// An entrance's parent super node (DAOLib #215, FUN_00A49D10 and FUN_00A49F00): the second level's block over the
    /// block, and the parent byte ([`Self::parent_entrance`]). None on a grid of one level, and for an entrance with no
    /// parent (its byte 0xFF, DAOLib's -1).
    pub(super) fn super_node(&self, node: (u32, u8)) -> Option<(u32, u8)> {
        let parent = self.parent_entrance(node.0, node.1)?;
        let block = self.parent_block(node.0)?;
        (parent != NO_PARENT_ENTRANCE).then_some((block, parent))
    }

    /// A first-level block's parent block (`MapAbstraction::ParentBlock` 0x00A49D10): none on a grid of one level (the
    /// block records only the first level's, 0x00A49D23-0x00A49D2C). Else (column / 2) + ((columns + 1) / 2) * (row / 2)
    /// (0x00A49D34-0x00A49D63), the column and row the block's in the first level and the width the first level's
    /// columns (+4) halved rounding up (LEA EAX, [ECX + 1] at 0x00A49D44, then SAR); each halving truncates.
    pub(super) fn parent_block(&self, block: u32) -> Option<u32> {
        let [first, _, ..] = self.levels.as_slice() else {
            return None;
        };
        let (column, row) = (block as i32 % first.columns, block as i32 / first.columns);
        Some((column / 2 + (first.columns + 1) / 2 * (row / 2)) as u32)
    }

    /// `MapAbstraction::ParentEntrance` (0x00A49F00): the parent byte of entrance `k` of first-level block `block`, the
    /// index of the second-level entrance over it within its parent block. Read as an unsigned byte (MOVZX at
    /// 0x00A49F54), so an entrance with no parent (DAOLib's -1) answers 0xFF. None for block -1 (0x00A49F04) and on a
    /// grid of one level (its block offsets only the first level's columns by rows, 0x00A49F0C-0x00A49F28), where the
    /// exe answers -1. The exe keeps the bytes back to front below the block's offset
    /// (`BlockOffset` 0x00A49DC0, the byte at offset - k - 1, 0x00A49F2B-0x00A49F3C); here each entrance holds its own.
    /// Left: an entrance its block does not have, where the exe reads whatever byte lies there; here it is none.
    pub fn parent_entrance(&self, block: u32, k: u8) -> Option<u8> {
        let [first, _, ..] = self.levels.as_slice() else {
            return None;
        };
        if block == u32::MAX {
            return None;
        }
        first
            .blocks
            .get(block as usize)?
            .get(k as usize)
            .map(|e| e.parent as u8)
    }

    /// A cell as the second level's place byte holds it (0x00A4A8E0, lib-agent-2's pf3 section 1b): in sixteenths of
    /// the super block `block`, the column the high nibble and the row the low, truncated; read back (0x00A49F70) as
    /// the block's corner plus the side times the nibble over 16. The corner and side are [`Self::super_block_corner`]'s,
    /// as both functions take them. (The engine truncates real coordinates; the cell's own are used here: a cell is a
    /// fraction of a nibble's width at most.)
    pub fn super_place(&self, block: u32, cell: (i32, i32)) -> (i32, i32) {
        let Some((top, left, side)) = self.super_block_corner(block) else {
            return cell;
        };
        // 0x00A4A9D8 `AND BL, 0xf` and 0x00A4A9DB `SHL AL, 0x4`: each nibble is the truncated sixteenth's low four bits, so a
        // cell off its block wraps round it (no clamp; the bounds test at 0x00A4A9CD is the byte's index alone).
        let nibble = |v: i32| (16 * v / side) & NIBBLE_MASK;
        (
            top + side * nibble(cell.0 - top) / 16,
            left + side * nibble(cell.1 - left) / 16,
        )
    }

    /// `Pathfinding::MapAbstraction::SuperBlockCells` (0x00A49CB0): a second-level block's side in cells, twice the first
    /// level's (`MOV EAX, [ECX]` / `ADD EAX, EAX`); 0 on a grid with no coarse level.
    pub fn super_block_cells(&self) -> i32 {
        self.levels.first().map_or(0, |first| first.block_cells * 2)
    }

    /// A super block's top row, left column and side in cells, as `SuperEntranceCell` (0x00A49F70) and
    /// `OverrideSuperEntrancePlace` (0x00A4A8E0) take them. The super blocks are as wide as the first level's columns
    /// halved, rounding up (0x00A49FB1-0x00A49FC5, `ADD 1` then a signed halving), not the second level's own columns.
    /// The corner is the block's column and row there, times [`Self::super_block_cells`] (0x00A4A03D-0x00A4A070).
    /// None on a grid of one level.
    pub fn super_block_corner(&self, block: u32) -> Option<(i32, i32, i32)> {
        let [first, _, ..] = self.levels.as_slice() else {
            return None;
        };
        let (wide, side) = ((first.columns + 1) / 2, self.super_block_cells());
        let block = block as i32;
        Some((block / wide * side, block % wide * side, side))
    }

    /// `Pathfinding::MapAbstraction::SuperEntranceCell` (0x00A49F70): the place of entrance `k` of super block
    /// `block`, as (row, column); the exe's first out is the column and its second the row. The exe decodes the
    /// entrance's place byte: the column's sixteenth in the high nibble and the row's in the low (0x00A49FEE-0x00A4A030),
    /// each as the super block's corner plus [`Self::super_block_cells`] times the nibble over 16, truncated
    /// (0x00A4A042-0x00A4A079). DAOLib's grid reader decodes the same way when it reads the file, so a second-level
    /// entrance's cell already is that place. A block past the second level's (its index in the block offsets at or
    /// past their count, 0x00A49F7A-0x00A49F96, so every block on a grid of one level) gives (0, 0).
    /// Left: an entrance its block does not have, where the exe reads whatever byte lies there; here it is (0, 0).
    pub fn super_entrance_cell(&self, block: u32, k: u8) -> (i32, i32) {
        self.levels
            .get(1)
            .and_then(|second| second.blocks.get(block as usize)?.get(k as usize))
            .map_or((0, 0), |e| (e.row, e.column))
    }

    /// MapAbstraction::FindChildEntrance (0x00A4A080): the first level's entrance under a super node, in the child blocks
    /// of its block, top left, bottom left, top right, bottom right in that order, the first entrance whose parent is the
    /// node's entrance. Where the first level's columns are odd and `goal_block` (the goal's first-level block, which
    /// the caller 0x00A4D8E0 passes in as `*outBlock`, read at 0x00A4A0D6-0x00A4A0E9) is in the last column, only the
    /// left two are tried: the right two, from a super node in the last column, would wrap to the next row, and that
    /// test is the goal's, not the node's. A candidate block is the raw index `base + dc + dr * columns`; off the grid
    /// it has no entrances (EntranceCount, 0x00A49CC0). The base is 2 * (columns * (block / wide) + block % wide), `wide`
    /// the first level's columns halved rounding up (0x00A4A089-0x00A4A0C4), not the second level's own columns. An
    /// entrance is matched by its parent byte ([`Self::parent_entrance`], 0x00A4A124), so on a grid of one level none is.
    pub fn find_child_entrance(&self, node: (u32, u8), goal_block: u32) -> Option<(u32, u8)> {
        let first = self.levels.first()?;
        let (wide, super_block) = ((first.columns + 1) / 2, node.0 as i32);
        let base = CHILD_BLOCKS_PER_SIDE * (first.columns * (super_block / wide) + super_block % wide);
        let left_only =
            first.columns % CHILD_BLOCKS_PER_SIDE == 1 && goal_block as i32 % first.columns == first.columns - 1;
        [(0, 0), (0, 1), (1, 0), (1, 1)]
            .into_iter()
            .filter(|&(dc, _)| dc == 0 || !left_only)
            .find_map(|(dc, dr)| {
                let block = u32::try_from(base + dc + dr * first.columns).ok()?;
                let count = first.blocks.get(block as usize)?.len();
                let k = (0..count).find(|&k| self.parent_entrance(block, k as u8) == Some(node.1))?;
                Some((block, k as u8))
            })
    }

    /// `Pathfinding::MapAbstraction::OverrideEntrancePlace` (0x00A4A840): the cell an entrance of first-level block
    /// `block` stands at for a search once its place byte is overwritten with `cell` (row, column), as `EntranceCell`
    /// (0x00A49E30) reads it back. The byte is (row % side) * side + column % side, each remainder signed (IDIV at
    /// 0x00A4A8AD and 0x00A4A8BA) and the sum kept to its low byte (`IMUL byte` at 0x00A4A8B1, `ADD CL, DL` at
    /// 0x00A4A8C1); read back as the block's corner (its column block % columns, its row block / columns, times the
    /// side) plus the byte % side across and the byte / side down (0x00A49E9F-0x00A49ED4). So a cell in its block is its
    /// own place, and one off it lands where its remainders fall in the block. The exe also pushes the entrance and its
    /// old byte (+0x48) for `RestoreEntrancePlaces` (0x00A4A260) to put back; here no place is written, the override
    /// lasting only as long as the search that is handed the cell. None on a grid with no coarse level.
    pub fn override_entrance_place(&self, block: u32, cell: (i32, i32)) -> Option<(i32, i32)> {
        let first = self.levels.first()?;
        let side = first.block_cells;
        if side <= 0 || first.columns <= 0 {
            return None;
        }
        let byte = ((cell.0 % side) * side + cell.1 % side) as u8;
        let block = block as i32;
        Some((
            block / first.columns * side + i32::from(byte) / side,
            block % first.columns * side + i32::from(byte) % side,
        ))
    }

    /// A first-level node's own cell (0x00A49E30): its entrance's.
    pub(super) fn node_cell(&self, node: (u32, u8)) -> (i32, i32) {
        let e = &self.levels[0].blocks[node.0 as usize][node.1 as usize];
        (e.row, e.column)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ai::movement::path_search::Mover;
    use crate::ai::pathfinding::pathfinder::Coarse;
    use crate::ai::pathfinding::tests_support::SUPER_TEST_BLOCK_CELLS;
    use crate::ai::pathfinding::tests_support::TWO_ENTRANCES;
    use crate::ai::pathfinding::tests_support::block_at;
    use crate::ai::pathfinding::tests_support::first_cost_grid;
    use crate::ai::pathfinding::tests_support::make;
    use crate::ai::pathfinding::tests_support::narrow_mover;
    use crate::ai::pathfinding::tests_support::strip;
    use crate::ai::pathfinding::tests_support::successors_grid;
    use crate::ai::pathfinding::tests_support::super_cost_grid;
    use crate::ai::pathfinding::tests_support::three_blocks;
    use crate::math::Vec3;
    use std::collections::HashMap;
    use std::sync::Arc;

    /// `EntranceCell` (0x00A49E30, 0x00A49E9F-0x00A49ED4): a node between the ends stands at its entrance's own cell in
    /// the grid, the row from block / columns and the column from block % columns. Swapped, (6, 3) would be in another
    /// block.
    #[test]
    fn entrance_cell_0x00a49e30_is_the_entrances_cell_row_and_column() {
        let g = three_blocks(&[(3, 6)], 0);
        let Coarse::Route(cells) = g.coarse_route((2, 1), (2, 13)) else {
            panic!("a route through the three blocks");
        };
        assert_eq!(cells, vec![(2, 1), (3, 6), (2, 13)]);
    }

    /// 0x00A49E85: the entrance index picks the block's entrance whose cell is answered: through entrance 1 of a block
    /// of two the node stands at entrance 1's cell, not entrance 0's.
    #[test]
    fn entrance_cell_0x00a49e30_the_entrance_index_picks_the_cell() {
        let g = three_blocks(&[(1, 5), (3, 8)], 1);
        let Coarse::Route(cells) = g.coarse_route((2, 1), (2, 13)) else {
            panic!("a route through the three blocks");
        };
        assert_eq!(cells, vec![(2, 1), (3, 8), (2, 13)]);
        let g = three_blocks(&[(1, 5), (3, 8)], 0);
        let Coarse::Route(cells) = g.coarse_route((2, 1), (2, 13)) else {
            panic!("a route through the three blocks");
        };
        assert_eq!(cells, vec![(2, 1), (1, 5), (2, 13)]);
    }

    /// `OverrideEntrancePlace` (0x00A4A8A6-0x00A4A8C6), read back by `EntranceCell` (0x00A49E9F-0x00A49ED4): a cell in
    /// the entrance's block is its place exactly, whatever block of the level it is.
    #[test]
    fn override_entrance_place_0x00a4a840_a_cell_in_its_block_is_its_place() {
        let g = three_blocks(&[(3, 6)], 0);
        assert_eq!(g.override_entrance_place(0, (0, 0)), Some((0, 0)));
        assert_eq!(g.override_entrance_place(1, (3, 7)), Some((3, 7)));
        assert_eq!(g.override_entrance_place(4, (7, 8)), Some((7, 8)));
        assert_eq!(g.override_entrance_place(8, (14, 14)), Some((14, 14)));
    }

    /// 0x00A4A8AD and 0x00A4A8BA take the row and the column mod the side; the place is rebuilt on the given block's
    /// corner, so a cell off the block lands where its remainders fall in it.
    #[test]
    fn override_entrance_place_0x00a4a840_a_cell_off_its_block_lands_in_it() {
        let g = three_blocks(&[(3, 6)], 0);
        assert_eq!(g.override_entrance_place(1, (12, 2)), Some((2, 7)));
        assert_eq!(g.override_entrance_place(4, (1, 1)), Some((6, 6)));
        assert_eq!(g.override_entrance_place(0, (9, 13)), Some((4, 3)));
    }

    /// 0x00A4A8B1 (`IMUL byte`), 0x00A4A8C1 (`ADD CL, DL`) and the byte store at 0x00A4A8C6: the place is a byte, so
    /// on blocks over 16 cells a side the sum wraps: (15, 3) in a block of 20 is 303, the byte 47, read back as row 2,
    /// column 7.
    #[test]
    fn override_entrance_place_0x00a4a840_the_place_is_a_byte() {
        let mut g = make(vec![0u8; 400], 20);
        g.levels = Arc::new(vec![GridLevel {
            block_cells: 20,
            columns: 1,
            rows: 1,
            blocks: vec![Vec::new()],
        }]);
        assert_eq!(g.override_entrance_place(0, (15, 3)), Some((2, 7)));
        assert_eq!(g.override_entrance_place(0, (12, 15)), Some((12, 15)));
    }

    /// A 15 by 15 open grid, its first level 3 by 3 blocks of 5 cells: block 0's one entrance at (2, 4) and block 2's
    /// at (2, 10) each have an edge to both of block 1's entrances, `upper` and `lower`, which have edges to both.
    fn two_ways(upper: (i32, i32), lower: (i32, i32)) -> WalkGrid {
        let mut g = make(vec![0u8; 225], 15);
        let entrance = |(row, column): (i32, i32), edges: Vec<(u32, u8)>| Entrance {
            column,
            row,
            edges,
            parent: -1,
        };
        let mut blocks: Vec<Vec<Entrance>> = vec![Vec::new(); 9];
        blocks[0] = vec![entrance((2, 4), vec![(1, 0), (1, 1)])];
        blocks[1] = vec![
            entrance(upper, vec![(0, 0), (2, 0)]),
            entrance(lower, vec![(0, 0), (2, 0)]),
        ];
        blocks[2] = vec![entrance((2, 10), vec![(1, 0), (1, 1)])];
        g.levels = Arc::new(vec![GridLevel {
            block_cells: 5,
            columns: 3,
            rows: 3,
            blocks,
        }]);
        g
    }

    /// Setup (0x00A4D8E0) overwrites both ends' places with their cells (0x00A4A840) before the first level's search:
    /// from their entrances' own cells, (2, 4) and (2, 10), both ways through block 1 cost the same; from the cells,
    /// the start's or the goal's nearness to one way picks it.
    #[test]
    fn override_entrance_place_0x00a4a840_setup_searches_from_the_ends_cells() {
        let g = two_ways((0, 5), (4, 5));
        let middle = |start, goal| match g.coarse_route(start, goal) {
            Coarse::Route(cells) => cells[1],
            _ => panic!("a route through the three blocks"),
        };
        assert_eq!(middle((0, 1), (2, 13)), (0, 5));
        assert_eq!(middle((4, 1), (2, 13)), (4, 5));
        assert_eq!(middle((2, 1), (0, 13)), (0, 5));
        assert_eq!(middle((2, 1), (4, 13)), (4, 5));
    }

    /// 0x00A4A85D-0x00A4A867: only the ends' entrances are overwritten; the nodes between stand at their own cells, so
    /// moving block 1's lower entrance onto the straight line between the ends turns the route to it.
    #[test]
    fn override_entrance_place_0x00a4a840_the_nodes_between_keep_their_own_cells() {
        assert_eq!(
            match two_ways((0, 5), (4, 5)).coarse_route((1, 1), (2, 13)) {
                Coarse::Route(cells) => cells[1],
                _ => panic!("a route"),
            },
            (0, 5)
        );
        assert_eq!(
            match two_ways((0, 5), (2, 5)).coarse_route((1, 1), (2, 13)) {
                Coarse::Route(cells) => cells[1],
                _ => panic!("a route"),
            },
            (2, 5)
        );
    }

    /// 0x00A4A8CC records the old byte and `RestoreEntrancePlaces` (0x00A4A260) puts it back after the search
    /// (0x00A4DCD7): the override lasts for the search alone. The levels are what they were once a route is planned,
    /// and the same route comes out again.
    #[test]
    fn override_entrance_place_0x00a4a840_the_places_are_back_after_the_search() {
        let g = two_ways((0, 5), (4, 5));
        let before = format!("{:?}", g.levels);
        let route = |start, goal| match g.coarse_route(start, goal) {
            Coarse::Route(cells) => cells,
            _ => panic!("a route through the three blocks"),
        };
        let first = route((0, 1), (2, 13));
        assert_eq!(format!("{:?}", g.levels), before);
        assert_eq!(g.override_entrance_place(0, (0, 1)), Some((0, 1)));
        // A search from the other side is not held to the first one's cells.
        assert_eq!(route((4, 1), (2, 13))[1], (4, 5));
        assert_eq!(route((0, 1), (2, 13)), first);
    }

    /// A grid whose first level is `columns` by `rows` blocks, each with one entrance of parent byte 0, block 0's having
    /// an edge to every block's in order; with a second level `second_columns` wide when `second_columns` is some. The
    /// first-level blocks `ParentBlock` (0x00A49D10) puts under `parent`, read through `GetSuccessors` (0x00A45F20): with
    /// the route mask holding bit 0 for `parent` alone, a neighbour is kept exactly when its parent block is `parent`.
    fn children_of(columns: i32, rows: i32, second_columns: Option<i32>, parent: u32) -> Vec<u32> {
        let mut g = make(vec![0u8; 256], 16);
        let count = (columns * rows) as u32;
        let entrance = |edges: Vec<(u32, u8)>| Entrance {
            column: 1,
            row: 1,
            edges,
            parent: 0,
        };
        let mut first: Vec<Vec<Entrance>> = (0..count).map(|_| vec![entrance(Vec::new())]).collect();
        first[0][0].edges = (0..count).map(|b| (b, 0)).collect();
        let mut levels = vec![GridLevel {
            block_cells: 4,
            columns,
            rows,
            blocks: first,
        }];
        if let Some(second_columns) = second_columns {
            levels.push(GridLevel {
                block_cells: 8,
                columns: second_columns,
                rows: (rows + 1) / 2,
                blocks: Vec::new(),
            });
        }
        g.levels = Arc::new(levels);
        let mask = HashMap::from([(parent, 1)]);
        g.get_successors((0, 0), Some(&mask))
            .into_iter()
            .map(|(b, _)| b)
            .collect()
    }

    /// 0x00A49D10-0x00A49D31: on a grid of one level there is no parent block, and `GetSuccessors` keeps every
    /// neighbour whatever the mask; with a second level the same mask, a word for no other block, drops those it
    /// does not name.
    #[test]
    fn parent_block_0x00a49d10_one_level_has_no_parent() {
        assert_eq!(children_of(4, 2, None, 99), (0..8).collect::<Vec<u32>>());
        assert_eq!(children_of(4, 2, Some(2), 99), Vec::<u32>::new());
    }

    /// 0x00A49D34-0x00A49D63: column / 2 + ((columns + 1) / 2) * (row / 2), the 2 by 2 blocks at an even column and
    /// row under one parent.
    #[test]
    fn parent_block_0x00a49d10_two_by_two_blocks_share_a_parent() {
        assert_eq!(children_of(4, 4, Some(2), 0), vec![0, 1, 4, 5]);
        assert_eq!(children_of(4, 4, Some(2), 1), vec![2, 3, 6, 7]);
        assert_eq!(children_of(4, 4, Some(2), 2), vec![8, 9, 12, 13]);
        assert_eq!(children_of(4, 4, Some(2), 3), vec![10, 11, 14, 15]);
    }

    /// 0x00A49D44-0x00A49D53: the parents' width is the first level's columns halved rounding up, (3 + 1) / 2 = 2, not
    /// the second level's own count (here 1): the odd last column is a parent column alone, and the next pair of rows'
    /// parents follow on from it.
    #[test]
    fn parent_block_0x00a49d10_width_is_the_first_levels_columns_halved_up() {
        assert_eq!(children_of(3, 4, Some(1), 0), vec![0, 1, 3, 4]);
        assert_eq!(children_of(3, 4, Some(1), 1), vec![2, 5]);
        assert_eq!(children_of(3, 4, Some(1), 2), vec![6, 7, 9, 10]);
        assert_eq!(children_of(3, 4, Some(1), 3), vec![8, 11]);
    }

    /// The points of RequestPath's calls run to the end between two cells' middles ([`WalkGrid::find_route`]).
    fn route_points(g: &WalkGrid, from: (i32, i32), to: (i32, i32)) -> Option<Vec<Vec3>> {
        g.find_route(
            g.centre(from.0, from.1).xy(),
            g.centre(to.0, to.1).xy(),
            Mover::default(),
        )
        .map(|t| t.points)
    }

    /// `RestoreEntrancePlaces` (0x00A4A339-0x00A4A36E): after a search the entrances whose places its ends overwrote
    /// (0x00A4A840) are at their own again, so a later search between other cells finds what it finds on a grid no
    /// search has run on.
    #[test]
    fn restore_entrance_places_0x00a4a260_a_later_search_sees_the_own_places() {
        let (g, fresh) = (strip(8), strip(8));
        assert!(route_points(&g, (1, 1), (1, 8 * 8 - 3)).is_some());
        assert_eq!(route_points(&g, (2, 6), (2, 40)), route_points(&fresh, (2, 6), (2, 40)));
    }

    /// 0x00A4A2B2 and 0x00A4A399: newest first, so an entrance overwritten by search after search ends with its own
    /// place: the same search again answers the same, and a different one after them answers as on a fresh grid.
    #[test]
    fn restore_entrance_places_0x00a4a260_overwritten_again_ends_with_its_own() {
        let (g, fresh) = (strip(8), strip(8));
        let first = route_points(&g, (1, 1), (1, 8 * 8 - 3));
        assert_eq!(route_points(&g, (1, 1), (1, 8 * 8 - 3)), first);
        assert_eq!(route_points(&g, (1, 2), (2, 30)), route_points(&fresh, (1, 2), (2, 30)));
    }

    /// 0x00A4A270-0x00A4A290: nothing overwritten is left; a search with no coarse plan (both ends in one block) leaves
    /// every level as it was.
    #[test]
    fn restore_entrance_places_0x00a4a260_leaves_nothing_overwritten() {
        let g = strip(8);
        let before = format!("{:?}", g.levels);
        assert!(route_points(&g, (1, 1), (2, 2)).is_some());
        assert_eq!(format!("{:?}", g.levels), before);
    }

    /// 0x00A4A36E, its one store: only the overwritten places are put back; every entrance's cell, edges and parent
    /// byte on both levels are what they were before the searches.
    #[test]
    fn restore_entrance_places_0x00a4a260_touches_only_the_places() {
        let g = strip(8);
        let before = format!("{:?}", g.levels);
        route_points(&g, (1, 1), (1, 8 * 8 - 3));
        route_points(&g, (5, 2), (1, 50));
        assert_eq!(format!("{:?}", g.levels), before);
        assert_eq!(g.parent_entrance(0, 0), Some(0));
        assert_eq!(g.super_entrance_cell(0, 0), (1, 4));
    }

    /// Every second-level entrance's place as `SuperEntranceCell` (0x00A49F70) gives it.
    fn super_places(g: &WalkGrid) -> Vec<(i32, i32)> {
        (0..g.levels[1].blocks.len() as u32)
            .flat_map(|b| (0..g.levels[1].blocks[b as usize].len() as u8).map(move |k| (b, k)))
            .map(|(b, k)| g.super_entrance_cell(b, k))
            .collect()
    }

    /// `RestoreSuperEntrancePlaces` (0x00A4A489-0x00A4A4BE): after a search whose second level ran (the ends' parents
    /// differ), the super entrances its start and goal moved (0x00A4A8E0) are at their own places again, and a later
    /// search finds what it finds on a grid no search has run on.
    #[test]
    fn restore_super_entrance_places_0x00a4a3b0_a_later_search_sees_the_own_places() {
        let (g, fresh) = (strip(8), strip(8));
        let before = super_places(&g);
        assert!(route_points(&g, (1, 3), (1, 8 * 8 - 5)).is_some());
        assert_eq!(super_places(&g), before);
        assert_eq!(
            route_points(&g, (2, 10), (2, 50)),
            route_points(&fresh, (2, 10), (2, 50))
        );
    }

    /// 0x00A4A402 and 0x00A4A4E9: newest first, so a super entrance moved by search after search ends with its own
    /// place: the same long search again answers the same, and another after them as on a fresh grid.
    #[test]
    fn restore_super_entrance_places_0x00a4a3b0_moved_again_ends_with_its_own() {
        let (g, fresh) = (strip(8), strip(8));
        let first = route_points(&g, (1, 3), (1, 8 * 8 - 5));
        assert_eq!(route_points(&g, (1, 3), (1, 8 * 8 - 5)), first);
        assert_eq!(route_points(&g, (1, 60), (1, 2)), route_points(&fresh, (1, 60), (1, 2)));
        assert_eq!(super_places(&g), super_places(&fresh));
    }

    /// 0x00A4A3C0-0x00A4A3E0: no moved super place is left, and a search whose second level does not run (both ends
    /// under one super block) moves none.
    #[test]
    fn restore_super_entrance_places_0x00a4a3b0_leaves_nothing_moved() {
        let g = strip(8);
        let before = super_places(&g);
        assert!(route_points(&g, (1, 1), (1, 6)).is_some());
        assert_eq!(super_places(&g), before);
        assert!(route_points(&g, (1, 1), (1, 8 * 8 - 3)).is_some());
        assert_eq!(super_places(&g), before);
    }

    /// 0x00A4A4BE, its one store: only the moved super places are put back; the first level's places (+0x4C's stack,
    /// 0x00A4A260), and every entrance's edges and parent byte, are what they were.
    #[test]
    fn restore_super_entrance_places_0x00a4a3b0_touches_only_the_super_places() {
        let g = strip(8);
        let before = format!("{:?}", g.levels);
        route_points(&g, (1, 3), (1, 8 * 8 - 5));
        assert_eq!(format!("{:?}", g.levels), before);
        assert_eq!(g.parent_entrance(1, 0), Some(0));
        assert_eq!(g.super_entrance_cell(1, 1), (5, 12));
    }

    /// A grid of two levels: the first `columns` by `rows` blocks, block b's entrances with the parent bytes
    /// `parents[b]` (none past its end); the second `second_columns` wide, its blocks with no entrances.
    fn child_grid(columns: i32, rows: i32, second_columns: i32, parents: &[&[i32]]) -> WalkGrid {
        let mut g = make(vec![0u8; 100], 10);
        let entrance = |parent: i32| Entrance {
            column: 1,
            row: 1,
            edges: Vec::new(),
            parent,
        };
        let first = (0..(columns * rows) as usize)
            .map(|b| {
                parents
                    .get(b)
                    .map_or(Vec::new(), |ps| ps.iter().copied().map(entrance).collect())
            })
            .collect();
        g.levels = Arc::new(vec![
            GridLevel {
                block_cells: 4,
                columns,
                rows,
                blocks: first,
            },
            GridLevel {
                block_cells: 8,
                columns: second_columns,
                rows: (rows + 1) / 2,
                blocks: Vec::new(),
            },
        ]);
        g
    }

    /// `FindChildEntrance` (0x00A4A0A7-0x00A4A13C): the children top left, bottom left, top right, bottom right (blocks
    /// 0, 4, 1, 5 under super block 0 of a 4-wide level), each's entrances in order, the first whose parent byte is the
    /// super entrance; none matching any child is -1, -1 (0x00A4A14F).
    #[test]
    fn find_child_entrance_0x00a4a080_takes_the_first_match_in_child_order() {
        let g = child_grid(4, 2, 2, &[&[2], &[0, 1], &[], &[], &[3, 0, 0], &[1]]);
        assert_eq!(g.find_child_entrance((0, 0), 0), Some((4, 1)));
        assert_eq!(g.find_child_entrance((0, 1), 0), Some((1, 1)));
        assert_eq!(g.find_child_entrance((0, 2), 0), Some((0, 0)));
        assert_eq!(g.find_child_entrance((0, 3), 0), Some((4, 0)));
        assert_eq!(g.find_child_entrance((0, 4), 0), None);
    }

    /// 0x00A4A089-0x00A4A0C4: the base is 2 * (columns * (block / wide) + block % wide), `wide` the first level's 3
    /// columns halved up, 2, not the second level's own count (1 here): super block 2's children are 6, 9, 7 and 10.
    #[test]
    fn find_child_entrance_0x00a4a080_base_is_the_first_levels_columns_halved_up() {
        let mut parents: Vec<&[i32]> = vec![&[]; 12];
        parents[9] = &[0];
        let g = child_grid(3, 4, 1, &parents);
        assert_eq!(g.find_child_entrance((2, 0), 0), Some((9, 0)));
        assert_eq!(g.find_child_entrance((1, 0), 0), None);
    }

    /// 0x00A4A124-0x00A4A12D: the match is `ParentEntrance`'s unsigned byte against the super entrance, so an entrance
    /// with no parent (0xFF) is super entrance 255's; on a grid of one level `ParentEntrance` is -1 and none matches.
    #[test]
    fn find_child_entrance_0x00a4a080_matches_the_parent_byte() {
        let mut g = child_grid(4, 2, 2, &[&[-1, 0]]);
        assert_eq!(g.find_child_entrance((0, NO_PARENT_ENTRANCE), 0), Some((0, 0)));
        assert_eq!(g.find_child_entrance((0, 0), 0), Some((0, 1)));
        g.levels = Arc::new(vec![g.levels[0].clone()]);
        assert_eq!(g.find_child_entrance((0, 0), 0), None);
    }

    /// 0x00A4A120-0x00A4A13C: a block's entrances are tried from index 0 up, and the first with the super entrance for
    /// its parent is the answer, whichever later ones have it too.
    #[test]
    fn find_child_entrance_0x00a4a080_takes_the_blocks_first_matching_entrance() {
        let g = child_grid(4, 2, 2, &[&[5, 7, 6, 7, 7]]);
        assert_eq!(g.find_child_entrance((0, 7), 0), Some((0, 1)));
        assert_eq!(g.find_child_entrance((0, 6), 0), Some((0, 2)));
    }

    /// 0x00A4A14F-0x00A4A160: no entrance of the four children with the super entrance for its parent is -1, -1, here
    /// none: the children empty, or with other parents, or the match under another super block (block 2, super block 1's).
    #[test]
    fn find_child_entrance_0x00a4a080_no_match_is_none() {
        let g = child_grid(4, 2, 2, &[&[1], &[], &[0], &[], &[2, 3], &[]]);
        assert_eq!(g.find_child_entrance((0, 0), 0), None);
        assert_eq!(g.find_child_entrance((1, 0), 0), Some((2, 0)));
        let empty = child_grid(4, 2, 2, &[]);
        assert_eq!(empty.find_child_entrance((0, 0), 0), None);
    }

    /// 0x00A4A100-0x00A4A117: a candidate is the raw index base + offset. Under super block 1 of a 3-wide level (base 2)
    /// they are 2, 5, 3 and 6: block 3 is the next row's first, and is tried; a block at or past columns * rows has no
    /// entrances (`EntranceCount` 0x00A49CC0 answers -1) and is passed over.
    #[test]
    fn find_child_entrance_0x00a4a080_candidates_are_raw_indices_and_off_the_level_has_none() {
        let two_rows = child_grid(3, 2, 2, &[&[], &[], &[], &[4]]);
        assert_eq!(two_rows.find_child_entrance((1, 4), 0), Some((3, 0)));
        let one_row = child_grid(3, 1, 2, &[&[], &[], &[4]]);
        assert_eq!(one_row.find_child_entrance((1, 4), 0), Some((2, 0)));
        assert_eq!(one_row.find_child_entrance((1, 0), 0), None);
    }

    /// A 32 by 32 grid of two levels: the first `columns` by 2 blocks of `block_cells` cells, the second
    /// `second_columns` by 1 blocks of `second_cells`, each second-level block with the entrances at `places`
    /// ((column, row) each) and none in the others.
    fn super_grid(
        columns: i32,
        block_cells: i32,
        second_columns: i32,
        second_cells: i32,
        places: &[&[(i32, i32)]],
    ) -> WalkGrid {
        let mut g = make(vec![0u8; 32 * 32], 32);
        let entrance = |(column, row): (i32, i32)| Entrance {
            column,
            row,
            edges: Vec::new(),
            parent: -1,
        };
        g.levels = Arc::new(vec![
            GridLevel {
                block_cells,
                columns,
                rows: 2,
                blocks: vec![Vec::new(); (columns * 2) as usize],
            },
            GridLevel {
                block_cells: second_cells,
                columns: second_columns,
                rows: 1,
                blocks: places
                    .iter()
                    .map(|ps| ps.iter().copied().map(entrance).collect())
                    .collect(),
            },
        ]);
        g
    }

    /// `SuperEntranceCell` (0x00A49FEE-0x00A4A079): the entrance's place, the column its first out and the row its
    /// second, here (row, column); and the place is the super block's corner plus the sixteenths along each axis, the
    /// column from the high nibble and the row from the low (block 3 of a 2-wide level: its corner row 8, column 8).
    #[test]
    fn super_entrance_cell_0x00a49f70_answers_the_entrances_place() {
        let g = super_grid(4, 4, 2, 8, &[&[], &[(11, 2), (13, 5)]]);
        assert_eq!(g.super_entrance_cell(1, 0), (2, 11));
        assert_eq!(g.super_entrance_cell(1, 1), (5, 13));
        assert_eq!(g.super_block_corner(3), Some((8, 8, 8)));
        assert_eq!(g.super_place(3, (13, 10)), (13, 10));
        assert_eq!(g.super_place(3, (10, 13)), (10, 13));
    }

    /// 0x00A49FB1-0x00A49FC5 and the IDIV at 0x00A4A02A: the super blocks are (first columns + 1) / 2 wide, 2 for 3
    /// columns, not the second level's own count (here 1): block 1 is the top row's second, block 2 the next row's
    /// first.
    #[test]
    fn super_entrance_cell_0x00a49f70_width_is_the_first_levels_columns_halved_up() {
        let g = super_grid(3, 4, 1, 8, &[&[]]);
        assert_eq!(g.super_block_corner(1), Some((0, 8, 8)));
        assert_eq!(g.super_block_corner(2), Some((8, 0, 8)));
    }

    /// 0x00A4A03D-0x00A4A070: the side is `SuperBlockCells` (0x00A49CB0), twice the first level's block cells (5 here,
    /// so 10), not the second level's own (7).
    #[test]
    fn super_entrance_cell_0x00a49f70_side_is_super_block_cells() {
        let g = super_grid(4, 5, 2, 7, &[&[]]);
        assert_eq!(g.super_block_cells(), 10);
        assert_eq!(g.super_block_corner(1), Some((0, 10, 10)));
    }

    /// 0x00A4A045-0x00A4A04B and 0x00A4A062-0x00A4A068: side times nibble over 16, truncated. On a side of 10, a cell 3
    /// in is the sixteenth 4, read back as 40 / 16 = 2; one 9 in is 14, 140 / 16 = 8, short of where it was.
    #[test]
    fn super_entrance_cell_0x00a49f70_truncates_the_sixteenths() {
        let g = super_grid(4, 5, 2, 10, &[&[]]);
        assert_eq!(g.super_place(0, (3, 3)), (2, 2));
        assert_eq!(g.super_place(0, (9, 9)), (8, 8));
    }

    /// 0x00A49F7A-0x00A49FAD: a block whose index past the first level's is at or past the offsets' count gives (0, 0):
    /// one past the second level, and every block on a grid of one level.
    #[test]
    fn super_entrance_cell_0x00a49f70_block_past_the_level_is_zero() {
        let mut g = super_grid(4, 4, 2, 8, &[&[(3, 4)], &[(11, 2)]]);
        assert_eq!(g.super_entrance_cell(2, 0), (0, 0));
        assert_eq!(g.super_entrance_cell(0, 0), (4, 3));
        g.levels = Arc::new(vec![g.levels[0].clone()]);
        assert_eq!(g.super_entrance_cell(0, 0), (0, 0));
    }

    /// `MapSuperAbstractionSearchEnvironment::Cost` (0x00A45670) takes the `to` node's place from `SuperEntranceCell`:
    /// the column its first out and the row its second, so the cell its penalty reads is (row 2, column 11), not the
    /// transposed (11, 2). A kind 8 there adds twice `SuperBlockCells` to the 8 cells' straight step.
    #[test]
    fn super_entrance_cell_0x00a49f70_is_the_place_cost_reads() {
        let mut g = super_grid(4, 4, 2, 8, &[&[], &[(11, 2)]]);
        g.bytes[2 * 32 + 11] = 8;
        let to = g.super_entrance_cell(1, 0);
        let side = (g.super_block_cells() * 2) as f32;
        assert_eq!(g.map_super_abstraction_cost((2, 3), to, false), 8.0 + side);
    }

    /// `ParentEntrance` (0x00A49F2A-0x00A49F54): on a grid of two levels, an entrance's parent byte, the index of the
    /// second-level entrance over it within its parent block.
    #[test]
    fn parent_entrance_0x00a49f00_answers_the_entrances_parent_byte() {
        let g = successors_grid(Vec::new(), [&[], &[3], &[7], &[], &[], &[], &[], &[]]);
        assert_eq!(g.parent_entrance(0, 0), Some(0));
        assert_eq!(g.parent_entrance(1, 0), Some(3));
        assert_eq!(g.parent_entrance(2, 0), Some(7));
    }

    /// 0x00A49F54: the byte is read unsigned (MOVZX), so an entrance with no parent (-1) answers 0xFF, not -1, and a
    /// byte of 128 or more stays as it is.
    #[test]
    fn parent_entrance_0x00a49f00_reads_the_byte_unsigned() {
        let g = successors_grid(Vec::new(), [&[], &[-1], &[200], &[], &[], &[], &[], &[]]);
        assert_eq!(g.parent_entrance(1, 0), Some(NO_PARENT_ENTRANCE));
        assert_eq!(g.parent_entrance(2, 0), Some(200));
    }

    /// 0x00A49F04-0x00A49F0A: block -1 answers -1 with nothing read.
    #[test]
    fn parent_entrance_0x00a49f00_block_minus_one_has_none() {
        let g = successors_grid(Vec::new(), [&[], &[3], &[], &[], &[], &[], &[], &[]]);
        assert_eq!(g.parent_entrance(u32::MAX, 0), None);
    }

    /// 0x00A49F0C-0x00A49F28: on a grid whose blocks are only the first level's there is no parent byte, -1.
    #[test]
    fn parent_entrance_0x00a49f00_one_level_has_none() {
        let mut g = successors_grid(Vec::new(), [&[], &[3], &[], &[], &[], &[], &[], &[]]);
        assert_eq!(g.parent_entrance(1, 0), Some(3));
        g.levels = Arc::new(vec![g.levels[0].clone()]);
        assert_eq!(g.parent_entrance(1, 0), None);
        assert_eq!(g.parent_entrance(0, 0), None);
    }

    /// 0x00A49F2B-0x00A49F3C: the byte at the block's offset - k - 1 is entrance k's own: two entrances of a block
    /// answer their own bytes, and the same k in another block answers that block's.
    #[test]
    fn parent_entrance_0x00a49f00_each_entrance_has_its_own_byte() {
        let g = successors_grid(Vec::new(), [&[], &[], &[], &[], &[9], &[0, 4], &[], &[]]);
        assert_eq!(g.parent_entrance(5, 0), Some(0));
        assert_eq!(g.parent_entrance(5, 1), Some(4));
        assert_eq!(g.parent_entrance(4, 0), Some(9));
    }

    /// `GetSuccessors` (0x00A45F20) tests the mask with `ParentEntrance`'s byte: a neighbour with no parent answers
    /// 0xFF, whose shift is taken mod 32 (0x00A4606E), so it is kept by bit 31 of its parent block's word and by no
    /// other.
    #[test]
    fn parent_entrance_0x00a49f00_no_parent_is_bit_31_of_the_route_mask() {
        let g = successors_grid(vec![(1, 0)], [&[], &[-1], &[], &[], &[], &[], &[], &[]]);
        assert_eq!(
            g.get_successors((0, 0), Some(&HashMap::from([(0, 1u32 << 31)]))),
            vec![(1, 0)]
        );
        assert_eq!(
            g.get_successors((0, 0), Some(&HashMap::from([(0, !(1u32 << 31))]))),
            Vec::new()
        );
    }

    #[test]
    fn an_entrances_parent_is_the_second_level_block_over_it_and_its_entrance_there() {
        let g = strip(4);
        assert_eq!(g.super_node((block_at(&g, 5, 0), 0)), Some((2, 0)));
        assert_eq!(g.super_node((block_at(&g, 5, 1), 0)), Some((2, 1)));
        // A grid of one level has no parents.
        assert_eq!(make(vec![0u8; 100], 10).super_node((0, 0)), None);
    }

    /// `OverrideSuperEntrancePlace` (0x00A4A8E0) keeps each sixteenth's low four bits (0x00A4A9D8): a cell off its super block
    /// wraps round it, no clamp to the edge.
    #[test]
    fn override_super_entrance_place_masks_the_sixteenths() {
        /// Fixture: the strip's second-level blocks.
        const BLOCKS: i32 = 4;
        /// Fixture: the second level's block 1, spanning columns 8..16 and rows 0..8: a sixteenth is half a cell.
        const BLOCK: u32 = 1;
        /// Fixture: a cell inside it, kept where it is.
        const INSIDE: (i32, i32) = (3, 12);
        /// Fixture: column 16, 16 sixteenths in: the nibble wraps to 0, the block's left edge (column 8).
        const PAST: (i32, i32) = (3, 16);
        /// Fixture: where [`PAST`] is placed.
        const PAST_PLACE: (i32, i32) = (3, 8);
        /// Fixture: column 7, two sixteenths left of it: -2 & 0xF = 14, column 15.
        const BEFORE: (i32, i32) = (3, 7);
        /// Fixture: where [`BEFORE`] is placed.
        const BEFORE_PLACE: (i32, i32) = (3, 15);
        let g = strip(BLOCKS);
        assert_eq!(g.super_place(BLOCK, INSIDE), INSIDE);
        assert_eq!(g.super_place(BLOCK, PAST), PAST_PLACE);
        assert_eq!(g.super_place(BLOCK, BEFORE), BEFORE_PLACE);
    }

    /// `OverrideSuperEntrancePlace` (0x00A4A9D4-0x00A4A9DE): the column's sixteenth is the high nibble and the row's the
    /// low, each read back on its own axis. On a side of 10, (row 3, column 9) is the sixteenths 4 and 14, read back
    /// as row 2 and column 8, not transposed.
    #[test]
    fn override_super_entrance_place_0x00a4a8e0_column_high_row_low() {
        let g = super_grid(4, 5, 2, 10, &[&[]]);
        assert_eq!(g.super_place(0, (3, 9)), (2, 8));
        assert_eq!(g.super_place(0, (9, 3)), (8, 2));
    }

    /// `_ftol2_sse` (0x00A4A98C, 0x00A4A9AA) truncates 16 * (cell - corner) / side toward zero: on a side of 10 a column
    /// two left of block 1's edge (column 10) is -3.2, so -3, whose low four bits 13 read back as column 18; flooring
    /// to -4 would give 17.
    #[test]
    fn override_super_entrance_place_0x00a4a8e0_truncates_toward_zero() {
        let g = super_grid(4, 5, 2, 10, &[&[]]);
        assert_eq!(g.super_place(1, (3, 8)), (2, 18));
    }

    /// 0x00A4A940-0x00A4A998: the corner takes the super blocks' width as the first level's columns halved up (2 for
    /// 3, not the second level's 1, which would put block 2 at row 16) and the side twice the first level's block
    /// cells (10 for 5, not the second level's own 7).
    #[test]
    fn override_super_entrance_place_0x00a4a8e0_corner_from_the_first_level() {
        let g = super_grid(3, 4, 1, 8, &[&[]]);
        assert_eq!(g.super_place(2, (11, 3)), (11, 3));
        let g = super_grid(4, 5, 2, 7, &[&[]]);
        assert_eq!(g.super_place(1, (3, 13)), (2, 12));
    }

    /// 0x00A4A8F0-0x00A4A8F8 and the one store at 0x00A4A9E3: the moved place is the given entrance's alone; it is
    /// the same whatever the block's entrances are, and every super entrance keeps its own place.
    #[test]
    fn override_super_entrance_place_0x00a4a8e0_moves_only_the_given_place() {
        let bare = super_grid(4, 4, 2, 8, &[&[], &[]]);
        let g = super_grid(4, 4, 2, 8, &[&[(3, 4)], &[(11, 2), (13, 5)]]);
        assert_eq!(g.super_place(1, (6, 9)), bare.super_place(1, (6, 9)));
        assert_eq!(g.super_place(1, (6, 9)), (6, 9));
        assert_eq!(g.super_entrance_cell(0, 0), (4, 3));
        assert_eq!(g.super_entrance_cell(1, 0), (2, 11));
        assert_eq!(g.super_entrance_cell(1, 1), (5, 13));
    }

    /// FindChildEntrance 0x00A4A080: the right two candidates are dropped when the first level's columns are odd and the
    /// GOAL's block is in the last column (0x00A4A0D6, 0x00A4A0E9), whichever column the super node is in.
    #[test]
    fn find_child_entrance_tests_the_goals_column_for_the_right_candidates() {
        let mut g = make(vec![0u8; 100], 10);
        let entrance = |parent: i32| Entrance {
            column: 5,
            row: 1,
            edges: Vec::new(),
            parent,
        };
        // Three columns by two rows of first-level blocks; only block 1, the top right child of super node 0, has an
        // entrance under it. Super columns: (3 + 1) / 2 = 2.
        let mut first: Vec<Vec<Entrance>> = vec![Vec::new(); 6];
        first[1] = vec![entrance(0)];
        g.levels = Arc::new(vec![
            GridLevel {
                block_cells: 4,
                columns: 3,
                rows: 2,
                blocks: first,
            },
            GridLevel {
                block_cells: 8,
                columns: 2,
                rows: 1,
                blocks: vec![vec![entrance(-1)]; 2],
            },
        ]);
        // A goal block off the last column: all four are tried, block 1 is found.
        assert_eq!(g.find_child_entrance((0, 0), 0), Some((1, 0)));
        // A goal block in the last column (2 % 3 == 3 - 1): only the left two, which have none.
        assert_eq!(g.find_child_entrance((0, 0), 2), None);
        assert_eq!(g.find_child_entrance((0, 0), 5), None);
        // The super node in the last column (1): its children, base 2, are blocks 2, 5, then 3 and 6 (the raw index
        // wraps onto the next row, and block 6 is off the grid, with none).
        assert_eq!(g.find_child_entrance((1, 0), 0), None);
    }

    /// An open 8 by 8 grid, its first level 2 by 2 blocks of 4 cells, block 0's entrances at `entrances` ((row, column)
    /// and its edges each). Block 1's entrance 0 has two edges and block 2's one, so an edge to (1, 0) leads to an
    /// entrance of several and one to (2, 0) to an entrance of one. `walls` are cells of kind 9.
    fn flood_grid(entrances: &[((i32, i32), Vec<(u32, u8)>)], walls: &[(i32, i32)]) -> WalkGrid {
        let mut bytes = vec![0u8; 64];
        for &(r, c) in walls {
            bytes[(r * 8 + c) as usize] = 9;
        }
        let mut g = make(bytes, 8);
        let entrance = |(row, column): (i32, i32), edges: Vec<(u32, u8)>| Entrance {
            column,
            row,
            edges,
            parent: -1,
        };
        g.levels = Arc::new(vec![GridLevel {
            block_cells: 4,
            columns: 2,
            rows: 2,
            blocks: vec![
                entrances
                    .iter()
                    .map(|(cell, edges)| entrance(*cell, edges.clone()))
                    .collect(),
                vec![entrance((1, 5), vec![(0, 0), (3, 0)])],
                vec![entrance((5, 1), vec![(0, 0)])],
                Vec::new(),
            ],
        }]);
        g
    }

    /// Two edges: an entrance that counts.
    fn many() -> Vec<(u32, u8)> {
        vec![(1, 0), (1, 0)]
    }

    /// `FloodFindRegion` (0x00A4B1D2-0x00A4B1D9, `IsWalkableCell` 0x00A49C50): a start cell of kind 9 or more, or off
    /// the grid (kind 9), has no region, even on a counted entrance's cell.
    #[test]
    fn flood_find_region_0x00a4b190_a_cell_of_kind_9_has_none() {
        let g = flood_grid(&[((1, 1), many()), ((1, 2), many())], &[(1, 1)]);
        assert_eq!(g.flood_find_region(1, 1, 0), None);
        assert_eq!(g.flood_find_region(-1, 1, 0), None);
        assert_eq!(g.flood_find_region(1, 2, 0), Some(1));
    }

    /// 0x00A4B247-0x00A4B26C: the start cell is queued first, so a counted entrance on it is the answer before any
    /// nearer-listed one beside it.
    #[test]
    fn flood_find_region_0x00a4b190_the_start_cell_is_tried_first() {
        let g = flood_grid(&[((1, 2), many()), ((1, 1), many())], &[]);
        assert_eq!(g.flood_find_region(1, 1, 0), Some(1));
    }

    /// 0x00A4B34D-0x00A4B352: an entrance of more than one edge counts; one passed over leaves the flood going.
    #[test]
    fn flood_find_region_0x00a4b190_two_edges_count() {
        let g = flood_grid(&[((0, 3), many())], &[]);
        assert_eq!(g.flood_find_region(0, 0, 0), Some(0));
    }

    /// 0x00A4B358-0x00A4B41D: an entrance of one edge counts only where the entrance at its far end (`Neighbours`
    /// 0x00A4AB80) has more than one; one of no edges never does.
    #[test]
    fn flood_find_region_0x00a4b190_one_edge_counts_by_its_far_end() {
        let g = flood_grid(&[((0, 1), vec![(2, 0)]), ((0, 2), vec![(1, 0)])], &[]);
        assert_eq!(g.flood_find_region(0, 0, 0), Some(1));
        let g = flood_grid(&[((0, 1), Vec::new()), ((0, 3), many())], &[]);
        assert_eq!(g.flood_find_region(0, 0, 0), Some(1));
    }

    /// 0x00A4B2ED-0x00A4B45A: on one cell the entrances are tried in order and the first that counts answers; one there
    /// that does not count is passed over.
    #[test]
    fn flood_find_region_0x00a4b190_the_first_counted_entrance_on_a_cell() {
        let g = flood_grid(&[((2, 2), vec![(2, 0)]), ((2, 2), many()), ((2, 2), many())], &[]);
        assert_eq!(g.flood_find_region(2, 2, 0), Some(1));
    }

    /// 0x00A4B460, 0x00A4B5C2, 0x00A4B71A, 0x00A4B86B: breadth first, the neighbours below, above, left and right in that
    /// order: below before above, above before left, left before right, and one step before two.
    #[test]
    fn flood_find_region_0x00a4b190_below_above_left_right_breadth_first() {
        let from =
            |a: (i32, i32), b: (i32, i32)| flood_grid(&[(a, many()), (b, many())], &[]).flood_find_region(1, 1, 0);
        assert_eq!(from((0, 1), (2, 1)), Some(1));
        assert_eq!(from((1, 0), (0, 1)), Some(1));
        assert_eq!(from((1, 2), (1, 0)), Some(1));
        assert_eq!(from((1, 3), (1, 2)), Some(1));
    }

    /// 0x00A4B1FA-0x00A4B21B and the bounds at 0x00A4B46E, 0x00A4B5C6, 0x00A4B721, 0x00A4B877: the flood keeps to the
    /// square of the block's side the cell is in, its corner the cell's row and column rounded down to the side. An
    /// entrance walled off inside the square is not reached by the open way round past the square's bottom row, its
    /// right column, its top row or its left column (the last two from (5, 5), whose square starts at (4, 4)).
    #[test]
    fn flood_find_region_0x00a4b190_keeps_to_the_cells_square() {
        let g = flood_grid(&[((0, 3), many())], &[(0, 2), (1, 2), (2, 2)]);
        assert_eq!(g.flood_find_region(0, 0, 0), Some(0));
        let g = flood_grid(&[((0, 3), many())], &[(0, 2), (1, 2), (2, 2), (3, 2)]);
        assert_eq!(g.flood_find_region(0, 0, 0), None);
        let g = flood_grid(&[((3, 0), many())], &[(2, 0), (2, 1), (2, 2), (2, 3)]);
        assert_eq!(g.flood_find_region(0, 0, 0), None);
        let g = flood_grid(&[((0, 3), many())], &[(4, 6), (5, 6), (6, 6), (7, 6)]);
        assert_eq!(g.flood_find_region(5, 5, 0), None);
        let g = flood_grid(&[((3, 0), many())], &[(6, 4), (6, 5), (6, 6), (6, 7)]);
        assert_eq!(g.flood_find_region(5, 5, 0), None);
    }

    /// 0x00A4B216-0x00A4B219 and 0x00A4B329-0x00A4B331: a popped cell is matched to an entrance by place, its row in
    /// its square times the side plus its column there against the entrance's place in its block. So from (5, 5), in
    /// another block's square, block 0's entrance on (1, 2) is met on (5, 6) and one on (1, 1) on the start cell itself;
    /// with (5, 5) walled in, the entrance's own cell (1, 2) standing open is no way to it.
    #[test]
    fn flood_find_region_0x00a4b190_matches_an_entrance_by_its_place() {
        let g = flood_grid(&[((1, 2), many())], &[]);
        assert_eq!(g.flood_find_region(5, 5, 0), Some(0));
        assert_eq!(g.flood_find_region(1, 1, 0), Some(0));
        let g = flood_grid(&[((1, 2), many()), ((1, 1), many())], &[]);
        assert_eq!(g.flood_find_region(5, 5, 0), Some(1));
        let g = flood_grid(&[((1, 2), many())], &[(4, 5), (6, 5), (5, 4), (5, 6)]);
        assert_eq!(g.flood_find_region(5, 5, 0), None);
    }

    /// `CanStepCoarse` (0x00A49BF0): kind 9 bars a step and kind 8 does not (0x00A49C05, 0x00A49C1A); a height step of
    /// 0.5 m passes and more does not (0x00A49C2D-0x00A49C38); a grid without heights steps nowhere, its difference
    /// infinite (`CellHeightDifference` 0x00A49320).
    #[test]
    fn flood_find_region_0x00a4b190_steps_as_can_step_coarse() {
        let column = [(0, 1), (1, 1), (2, 1), (3, 1)];
        let g = flood_grid(&[((0, 2), many())], &column);
        assert_eq!(g.flood_find_region(0, 0, 0), None);
        let mut g = flood_grid(&[((0, 2), many())], &[]);
        let mut bytes = g.bytes.clone();
        for (r, c) in column {
            bytes[(r * 8 + c) as usize] = 8;
        }
        g.bytes = bytes;
        assert_eq!(g.flood_find_region(0, 0, 0), Some(0));
        let raised = |h: i16| {
            let mut g = flood_grid(&[((0, 2), many())], &[]);
            g.height_unit = 0.0625;
            g.heights = Arc::new((0..64).map(|i| if i % 8 >= 1 { h } else { 0 }).collect());
            g.flood_find_region(0, 0, 0)
        };
        assert_eq!(raised(8), Some(0));
        assert_eq!(raised(9), None);
        let mut g = flood_grid(&[((0, 1), many()), ((0, 0), Vec::new())], &[]);
        g.heights = Arc::new(Vec::new());
        assert_eq!(g.flood_find_region(0, 0, 0), None);
        assert!(!g.can_step_coarse((0, 0), (0, 1)));
    }

    /// 0x00A4B5BA and the like: a cell is marked when queued and never queued again, so a flood over an open square
    /// with no counted entrance ends, with none.
    #[test]
    fn flood_find_region_0x00a4b190_queues_each_cell_once() {
        let g = flood_grid(&[((3, 3), Vec::new()), ((0, 3), vec![(2, 0)])], &[]);
        assert_eq!(g.flood_find_region(0, 0, 0), None);
    }

    /// 0x00A4B9C0-0x00A4B9D4: the queue spent with no counted entrance reached is none (-1): the one counted entrance
    /// walled off by kind 9.
    #[test]
    fn flood_find_region_0x00a4b190_none_reached_is_none() {
        let g = flood_grid(&[((3, 3), many())], &[(2, 3), (3, 2)]);
        assert_eq!(g.flood_find_region(0, 0, 0), None);
        assert_eq!(g.flood_find_region(3, 3, 0), Some(0));
    }

    /// `RegionOfCell` (0x00A4BA20): a cell off the grid is block -1 (`BlockOfCell` 0x00A49C70), whose count is -1
    /// (`EntranceCount` 0x00A49CC0), so it has no region (0x00A4BA44-0x00A4BA57).
    #[test]
    fn region_of_cell_0x00a4ba20_off_the_grid_has_none() {
        let g = flood_grid(&[((0, 3), many()), ((3, 3), many())], &[]);
        for (r, c) in [(-1, 0), (0, -1), (8, 0), (0, 8)] {
            assert_eq!(g.region_of(r, c), None, "{r}, {c}");
        }
        assert_eq!(g.region_of(0, 0), Some(0));
    }

    /// 0x00A49CD5: a block at or past the level's 2 x 2 is counted -1, so no region. On a grid 12 columns wide, cell
    /// (4, 9) is block 2 + 1 * 2 = 4, past the level; (0, 9) is block 2, a raw index wrapped onto the next row, of one
    /// entrance.
    #[test]
    fn region_of_cell_0x00a4ba20_a_block_past_the_level_has_none() {
        let mut g = flood_grid(&[((0, 3), many()), ((3, 3), many())], &[]);
        g.columns = 12;
        g.bytes = vec![0; 96];
        g.heights = Arc::new(vec![0; 96]);
        assert_eq!(g.region_of(4, 9), None);
        assert_eq!(g.region_of(0, 9), Some(0));
    }

    /// 0x00A4BA44: a block of no entrances (block 3 here) has no region.
    #[test]
    fn region_of_cell_0x00a4ba20_a_block_of_no_entrances_has_none() {
        let g = flood_grid(&[((0, 3), many()), ((3, 3), many())], &[]);
        assert_eq!(g.region_of(5, 5), None);
        assert_eq!(g.region_of(7, 7), None);
    }

    /// 0x00A4BA46-0x00A4BA4E: a block of exactly one entrance (block 1 here) is region 0 with no look at the cell, even
    /// a cell of kind 9 the flood would not start from.
    #[test]
    fn region_of_cell_0x00a4ba20_a_block_of_one_entrance_is_region_0() {
        let g = flood_grid(&[((0, 3), many()), ((3, 3), many())], &[(2, 6)]);
        assert_eq!(g.region_of(2, 6), Some(0));
        assert_eq!(g.region_of(0, 7), Some(0));
        assert_eq!(g.flood_find_region(2, 6, 1), None);
    }

    /// 0x00A4BA5E-0x00A4BA63: a block of several entrances answers `FloodFindRegion` (0x00A4B190) for the cell and its
    /// block: from (0, 0) past the uncounted entrance 0 to entrance 1; a cell of kind 9 there has none.
    #[test]
    fn region_of_cell_0x00a4ba20_several_entrances_flood() {
        let g = flood_grid(&[((0, 3), vec![(2, 0)]), ((3, 3), many())], &[(2, 2)]);
        assert_eq!(g.region_of(0, 0), Some(1));
        assert_eq!(g.region_of(0, 0), g.flood_find_region(0, 0, 0));
        assert_eq!(g.region_of(2, 2), None);
    }

    /// The block `BlockOfCell` (0x00A49C70) puts a cell in on an open grid of `rows` by `columns` whose first level has
    /// blocks of `block_cells` a side, `level_columns` by `level_rows` of them; none off the grid. Read through
    /// `RegionOfCell` (0x00A4BA20), which answers region 0 for any cell of a block of exactly one entrance: each block in
    /// turn is given the one entrance, the others none.
    fn cell_block(
        (rows, columns): (i32, i32),
        (block_cells, level_columns, level_rows): (i32, i32, i32),
        (row, column): (i32, i32),
    ) -> Option<u32> {
        let count = (level_columns * level_rows) as u32;
        let found: Vec<u32> = (0..count)
            .filter(|&marked| {
                let mut g = make(vec![0u8; (rows * columns) as usize], rows);
                (g.rows, g.columns) = (rows, columns);
                g.levels = Arc::new(vec![GridLevel {
                    block_cells,
                    columns: level_columns,
                    rows: level_rows,
                    blocks: (0..count)
                        .map(|b| {
                            if b == marked {
                                vec![Entrance {
                                    column: 0,
                                    row: 0,
                                    edges: Vec::new(),
                                    parent: -1,
                                }]
                            } else {
                                Vec::new()
                            }
                        })
                        .collect(),
                }]);
                g.region_of(row, column) == Some(0)
            })
            .collect();
        assert!(found.len() <= 1, "a cell is in one block at most: {found:?}");
        found.first().copied()
    }

    /// An 8-row by 12-column grid of 4-cell blocks, 3 by 2 of them.
    const BLOCK_GRID: (i32, i32) = (8, 12);
    const BLOCK_LEVEL: (i32, i32, i32) = (4, 3, 2);

    /// 0x00A49C75-0x00A49C77: a column below zero is no block.
    #[test]
    fn block_of_cell_0x00a49c70_negative_column_has_no_block() {
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (0, -1)), None);
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (5, -1)), None);
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (5, 0)), Some(3));
    }

    /// 0x00A49C7D-0x00A49C7F: a row below zero is no block.
    #[test]
    fn block_of_cell_0x00a49c70_negative_row_has_no_block() {
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (-1, 0)), None);
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (-1, 5)), None);
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (0, 5)), Some(1));
    }

    /// 0x00A49C84-0x00A49C87 (JGE against the grid's columns, +0x20): the last column has a block, the count has none.
    #[test]
    fn block_of_cell_0x00a49c70_column_at_the_count_has_no_block() {
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (5, 11)), Some(5));
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (5, 12)), None);
    }

    /// 0x00A49C89-0x00A49C8C (JGE against the grid's rows, +0x24): the last row has a block, the count has none.
    #[test]
    fn block_of_cell_0x00a49c70_row_at_the_count_has_no_block() {
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (7, 5)), Some(4));
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (8, 5)), None);
    }

    /// 0x00A49C8F-0x00A49CA1: column / block cells + (row / block cells) * the level's columns (this+4), each division
    /// truncated; the multiplier is the level's own count, whatever the grid's width.
    #[test]
    fn block_of_cell_0x00a49c70_is_column_over_side_plus_row_over_side_times_level_columns() {
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (0, 0)), Some(0));
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (3, 3)), Some(0));
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (3, 4)), Some(1));
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (4, 3)), Some(3));
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (6, 9)), Some(5));
        // A level of 7 columns over the same grid: row 5 is block row 1, so 1 * 7 + 1 / 4.
        assert_eq!(cell_block(BLOCK_GRID, (4, 7, 2), (5, 1)), Some(7));
        assert_eq!(cell_block(BLOCK_GRID, (4, 7, 2), (5, 9)), Some(9));
    }

    /// 0x00A49C84 / 0x00A49C89: the column is held to the columns and the row to the rows, on a grid that is not square.
    #[test]
    fn block_of_cell_0x00a49c70_row_and_column_each_meet_their_own_count() {
        // 8 rows by 12 columns: column 9 is past the rows but on the grid.
        assert_eq!(cell_block(BLOCK_GRID, BLOCK_LEVEL, (1, 9)), Some(2));
        // 12 rows by 8 columns: row 9 is past the columns but on the grid, column 8 is off it.
        assert_eq!(cell_block((12, 8), (4, 2, 3), (9, 1)), Some(4));
        assert_eq!(cell_block((12, 8), (4, 2, 3), (1, 8)), None);
    }

    /// `SuperBlockCells` (0x00A49CB0): twice the first level's block cells (`MOV EAX, [ECX]` / `ADD EAX, EAX`).
    #[test]
    fn super_block_cells_0x00a49cb0_is_twice_the_first_levels_block() {
        assert_eq!(super_cost_grid().super_block_cells(), 2 * SUPER_TEST_BLOCK_CELLS);
        // A second level of another side changes nothing: the answer is read from the first level's (this+0) alone.
        let mut g = super_cost_grid();
        let first = g.levels[0].clone();
        g.levels = Arc::new(vec![
            first,
            GridLevel {
                block_cells: 5,
                columns: 2,
                rows: 2,
                blocks: Vec::new(),
            },
        ]);
        assert_eq!(g.super_block_cells(), 2 * SUPER_TEST_BLOCK_CELLS);
    }

    /// [`first_cost_grid`]'s level (2 by 2 blocks) with every block's entrances taken away but `one`'s, which keeps one.
    fn one_entrance_in(one: u32) -> WalkGrid {
        let mut g = first_cost_grid();
        let mut level = g.levels[0].clone();
        for (b, entrances) in level.blocks.iter_mut().enumerate() {
            entrances.truncate(usize::from(b as u32 == one));
        }
        g.levels = Arc::new(vec![level]);
        g
    }

    /// The cost of a 4-cell straight step onto `block`: 4 where its `EntranceCount` (0x00A49CC0) is 1, 5 otherwise
    /// (`MapAbstractionSearchEnvironment::Cost` 0x00A457E0, the caller that reads it, at 0x00A458D0).
    fn cost_onto(g: &WalkGrid, block: u32) -> f32 {
        g.map_abstraction_cost((2, 0), (2, 4), block, false, narrow_mover(g))
    }

    /// 0x00A49CC6-0x00A49CCA: a negative block (the block word -1) is -1, no count, and costs the 1 more.
    #[test]
    fn entrance_count_0x00a49cc0_negative_block_has_none() {
        let g = one_entrance_in(0);
        assert_eq!(cost_onto(&g, 0), 4.0);
        assert_eq!(cost_onto(&g, -1i32 as u32), 5.0);
    }

    /// 0x00A49CCC-0x00A49CD5: the last block, columns * rows - 1, answers its count; columns * rows is off the level.
    #[test]
    fn entrance_count_0x00a49cc0_block_at_columns_times_rows_has_none() {
        let g = one_entrance_in(3);
        assert_eq!(cost_onto(&g, 3), 4.0);
        assert_eq!(cost_onto(&g, 4), 5.0);
    }

    /// 0x00A49CF2: a block on the level answers its own count, the blocks row by row; a count of none is other than 1.
    #[test]
    fn entrance_count_0x00a49cc0_answers_the_blocks_own_count() {
        // Block 2: the second row's first column of a level 2 blocks wide.
        let g = one_entrance_in(2);
        assert_eq!(cost_onto(&g, 2), 4.0);
        for empty in [0, 1, 3] {
            assert_eq!(cost_onto(&g, empty), 5.0, "block {empty} has no entrances");
        }
        // Two entrances are other than 1 as well.
        assert_eq!(cost_onto(&first_cost_grid(), TWO_ENTRANCES), 5.0);
    }
}
