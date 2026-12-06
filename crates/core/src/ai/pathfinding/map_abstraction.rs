//! `Pathfinding::MapAbstraction`: the baked two-level graph of blocks and entrances.

use crate::ai::pathfinding::grid::OFF_GRID;
use crate::ai::pathfinding::grid::WalkGrid;

/// The four bits a place byte keeps of each sixteenth (`OverrideSuperEntrancePlace` 0x00A4A9D8, `AND BL, 0xf`).
const NIBBLE_MASK: i32 = 0xF;

/// A second-level block is 2 by 2 first-level blocks (FindChildEntrance 0x00A4A080's base, 2 * (...)).
const CHILD_BLOCKS_PER_SIDE: i32 = 2;

/// The parent byte of a first-level entrance with no second-level entrance over it: DAOLib's -1 (#215) as the
/// unsigned byte `MapAbstraction::ParentEntrance` reads (MOVZX at 0x00A49F54).
pub const NO_PARENT_ENTRANCE: u8 = 0xFF;

/// An entrance of a block of the pathfinder's coarse grid: its cell, and its edges to entrances of neighbouring blocks,
/// each (block, entrance).
#[derive(Clone, Debug)]
pub struct Entrance {
    pub column: i32,
    pub row: i32,
    pub edges: Vec<(u32, u8)>,
    /// On the first level of a two-level grid, the index of the covering second-level entrance within its parent block
    /// (the block `MapAbstraction::ParentBlock` 0x00A49D10 gives): the byte as the layout holds it and
    /// `MapAbstraction::ParentEntrance` reads it (MOVZX at 0x00A49F54), [`NO_PARENT_ENTRANCE`] for none (DAOLib's -1,
    /// #215).
    pub parent: u8,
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
    /// The flood keeps to the block-sized square the cell is in, its corner the cell's row and column rounded down to a
    /// multiple of the side (0x00A4B1FA-0x00A4B21B), not `block`'s corner. It is a queue: each popped cell's place in
    /// its square (its row there times the side plus its column there, 0x00A4B216-0x00A4B219) is compared with the
    /// place of each of `block`'s entrances in its own block, in their order (the place byte at 0x00A4B329,
    /// 0x00A4B2ED-0x00A4B45A); `RegionOfCell` (0x00A4BA20), the one caller, asks with the cell's own block, where the
    /// two squares are one. An entrance there counts when it has two edges or more (0x00A4B352), or exactly one whose
    /// far end has two or more (`Neighbours` 0x00A4AB80, 0x00A4B41D); the first counted one is the answer. Then the
    /// cell's neighbours below, above, left and right, in that order (0x00A4B460, 0x00A4B5C2, 0x00A4B71A, 0x00A4B86B),
    /// each inside the square, not yet queued, and reached by [`Self::can_step_coarse`] (0x00A49BF0) from the popped
    /// cell, are queued and marked.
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
    /// block records only the first level's, 0x00A49D23-0x00A49D2C). Else (column / 2) + ((columns + 1) / 2) * (row
    /// / 2) (0x00A49D34-0x00A49D63), the column and row the block's in the first level and the width the first level's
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
        first.blocks.get(block as usize)?.get(k as usize).map(|e| e.parent)
    }

    /// A cell as the second level's place byte holds it (0x00A4A8E0, lib-agent-2's pf3 section 1b): in sixteenths of
    /// the super block `block`, the column the high nibble and the row the low, truncated; read back (0x00A49F70) as
    /// the block's corner plus the side times the nibble over 16. The corner and side are
    /// [`Self::super_block_corner`]'s, as both functions take them. (The engine truncates real coordinates; the cell's
    /// own are used here: a cell is a fraction of a nibble's width at most.)
    pub fn super_place(&self, block: u32, cell: (i32, i32)) -> (i32, i32) {
        let Some((top, left, side)) = self.super_block_corner(block) else {
            return cell;
        };
        // 0x00A4A9D8 `AND BL, 0xf` and 0x00A4A9DB `SHL AL, 0x4`: each nibble is the truncated sixteenth's low four
        // bits, so a cell off its block wraps round it (no clamp; the bounds test at 0x00A4A9CD is the byte's index
        // alone).
        let nibble = |v: i32| (16 * v / side) & NIBBLE_MASK;
        (
            top + side * nibble(cell.0 - top) / 16,
            left + side * nibble(cell.1 - left) / 16,
        )
    }

    /// `Pathfinding::MapAbstraction::SuperBlockCells` (0x00A49CB0): a second-level block's side in cells, twice the
    /// first level's (`MOV EAX, [ECX]` / `ADD EAX, EAX`); 0 on a grid with no coarse level.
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

    /// `Pathfinding::MapAbstraction::SuperEntranceCell` (0x00A49F70): the place of entrance `k` of super block `block`,
    /// as (row, column); the exe's first out is the column and its second the row. The exe decodes the entrance's place
    /// byte: the column's sixteenth in the high nibble and the row's in the low (0x00A49FEE-0x00A4A030), each as the
    /// super block's corner plus [`Self::super_block_cells`] times the nibble over 16, truncated
    /// (0x00A4A042-0x00A4A079). DAOLib's grid reader decodes the same way when it reads the file, so a second-level
    /// entrance's cell already is that place. A block past the second level's (its index in the block offsets at or
    /// past their count, 0x00A49F7A-0x00A49F96, so every block on a grid of one level) gives (0, 0). Left: an entrance
    /// its block does not have, where the exe reads whatever byte lies there; here it is (0, 0).
    pub fn super_entrance_cell(&self, block: u32, k: u8) -> (i32, i32) {
        self.levels
            .get(1)
            .and_then(|second| second.blocks.get(block as usize)?.get(k as usize))
            .map_or((0, 0), |e| (e.row, e.column))
    }

    /// MapAbstraction::FindChildEntrance (0x00A4A080): the first level's entrance under a super node, in the child
    /// blocks of its block, top left, bottom left, top right, bottom right in that order, the first entrance whose
    /// parent is the node's entrance. Where the first level's columns are odd and `goal_block` (the goal's first-level
    /// block, which the caller 0x00A4D8E0 passes in as `*outBlock`, read at 0x00A4A0D6-0x00A4A0E9) is in the last
    /// column, only the left two are tried: the right two, from a super node in the last column, would wrap to the next
    /// row, and that test is the goal's, not the node's. A candidate block is the raw index `base + dc + dr * columns`;
    /// off the grid it has no entrances (EntranceCount, 0x00A49CC0). The base is 2 * (columns * (block / wide) + block
    /// % wide), `wide` the first level's columns halved rounding up (0x00A4A089-0x00A4A0C4), not the second level's own
    /// columns. An entrance is matched by its parent byte ([`Self::parent_entrance`], 0x00A4A124), so on a grid of one
    /// level none is.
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
    /// side) plus the byte % side across and the byte / side down (0x00A49E9F-0x00A49ED4). So a cell in its block is
    /// its own place, and one off it lands where its remainders fall in the block. The exe also pushes the entrance and
    /// its old byte (+0x48) for `RestoreEntrancePlaces` (0x00A4A260) to put back; here no place is written, the
    /// override lasting only as long as the search that is handed the cell. None on a grid with no coarse level.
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
