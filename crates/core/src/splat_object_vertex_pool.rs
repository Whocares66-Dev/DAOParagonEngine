//! A splat emitter's vertex pool (`GraphicsStructures::SplatObjectVertexPool`): the slots of grids its splats are drawn
//! from, each slot a grid of `columns` by `rows` vertices and the triangles over it.

/// Indices to a square of a slot's grid, two triangles: the count of squares times 3 then doubled (`lea eax, [eax + eax*2]`
/// at 0x00562807, `add eax, eax` at 0x0056280A).
pub const INDICES_PER_SQUARE: u32 = 6;

/// The pool's slots as `SplatObjectVertexPool`'s constructor (0x00562760) lays them out: the vertices' texture coordinates
/// and the 16-bit index list over every slot.
#[derive(Clone, Debug, PartialEq)]
pub struct SplatObjectVertexPool {
    /// Vertices to a slot: columns * rows (stored at 0x005627F9).
    pub vertices_per_slot: u32,
    /// Indices to a slot: (rows - 1) * (columns - 1) * 6 (stored at 0x0056280C).
    pub indices_per_slot: u32,
    /// Each slot's vertices by row, then column: u the column over columns - 1, v the row over rows - 1.
    pub uvs: Vec<[f32; 2]>,
    /// Each slot's triangles, two to a square of the grid.
    pub indices: Vec<u16>,
}

/// `GraphicsStructures::SplatObjectVertexPool::SplatObjectVertexPool` (0x00562760): the pool of `slots` grids of `columns`
/// by `rows` vertices. Each vertex's u is its column / (columns - 1) and v its row / (rows - 1), the counts converted as
/// unsigned (0x0056296E-0x005629DD). The indices are 16-bit, slot after slot; a slot's square at column i of row j has
/// corners a (the slot's first vertex + the row's start + i), b = a + 1, c = a + columns, d = c + 1, and is cut
/// a-c-b, b-c-d where (i xor j) is even and a-d-b, a-c-d where it is odd (0x00562873-0x005628CE). The row's start
/// steps by `rows` from one row to the next (0x005628EB), not by `columns` as the vertices are laid out, so the indices
/// follow the vertices' rows only where rows equals columns. Every count wraps as the exe's 32-bit unsigned does, and each index is cut to
/// 16 bits as it is stored.
pub fn splat_object_vertex_pool(columns: u32, rows: u32, slots: u32) -> SplatObjectVertexPool {
    let vertices_per_slot = columns.wrapping_mul(rows);
    let (squares_across, squares_down) = (columns.wrapping_sub(1), rows.wrapping_sub(1));
    let indices_per_slot = squares_down
        .wrapping_mul(squares_across)
        .wrapping_mul(INDICES_PER_SQUARE);
    let mut indices = Vec::with_capacity(indices_per_slot as usize * slots as usize);
    for slot in 0..slots {
        let mut row_start = vertices_per_slot.wrapping_mul(slot);
        for j in 0..squares_down {
            let top = row_start as u16;
            let bottom = top.wrapping_add(columns as u16);
            for i in 0..squares_across {
                let at = i as u16;
                let (a, b) = (top.wrapping_add(at), top.wrapping_add(at).wrapping_add(1));
                let (c, d) = (bottom.wrapping_add(at), bottom.wrapping_add(at).wrapping_add(1));
                if (i ^ j) & 1 == 0 {
                    indices.extend([a, c, b, b, c, d]);
                } else {
                    indices.extend([a, d, b, a, c, d]);
                }
            }
            row_start = row_start.wrapping_add(rows);
        }
    }
    let (across, down) = (squares_across as f32, squares_down as f32);
    let slot_uvs = (0..rows).flat_map(|j| (0..columns).map(move |i| [i as f32 / across, j as f32 / down]));
    let uvs = (0..slots).flat_map(|_| slot_uvs.clone()).collect();
    SplatObjectVertexPool {
        vertices_per_slot,
        indices_per_slot,
        uvs,
        indices,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The six indices of the square at `square`, counted across the whole list.
    fn square(pool: &SplatObjectVertexPool, square: usize) -> [u16; 6] {
        pool.indices[square * 6..square * 6 + 6].try_into().unwrap()
    }

    #[test]
    fn a_slot_holds_columns_by_rows_vertices_and_six_indices_to_each_square() {
        let pool = splat_object_vertex_pool(4, 3, 2);
        assert_eq!(pool.vertices_per_slot, 12);
        assert_eq!(pool.indices_per_slot, 2 * 3 * INDICES_PER_SQUARE);
    }

    #[test]
    fn the_indices_run_slot_after_slot_each_from_its_first_vertex() {
        let pool = splat_object_vertex_pool(3, 3, 2);
        assert_eq!(pool.indices.len(), 2 * 24);
        // Slot 1's first square starts from vertex 9 = 1 * 3 * 3; even, so a, c, b, b, c, d.
        assert_eq!(square(&pool, 4), [9, 12, 10, 10, 12, 13]);
    }

    #[test]
    fn the_squares_go_by_row_then_column() {
        let pool = splat_object_vertex_pool(3, 3, 1);
        let firsts: Vec<u16> = (0..4).map(|s| square(&pool, s)[0]).collect();
        assert_eq!(firsts, [0, 1, 3, 4]);
    }

    #[test]
    fn a_square_spans_its_corner_the_next_column_and_the_next_row() {
        let pool = splat_object_vertex_pool(4, 4, 1);
        // Row 1, column 2: a = 4 + 2, b = 7, c = a + 4 = 10, d = 11.
        let mut corners = square(&pool, 3 + 2).to_vec();
        corners.sort();
        corners.dedup();
        assert_eq!(corners, [6, 7, 10, 11]);
    }

    #[test]
    fn an_even_square_is_cut_a_c_b_and_b_c_d() {
        let pool = splat_object_vertex_pool(3, 3, 1);
        assert_eq!(square(&pool, 0), [0, 3, 1, 1, 3, 4]);
        assert_eq!(square(&pool, 3), [4, 7, 5, 5, 7, 8]);
    }

    #[test]
    fn an_odd_square_is_cut_a_d_b_and_a_c_d() {
        let pool = splat_object_vertex_pool(3, 3, 1);
        assert_eq!(square(&pool, 1), [1, 5, 2, 1, 4, 5]);
        assert_eq!(square(&pool, 2), [3, 7, 4, 3, 6, 7]);
    }

    #[test]
    fn the_row_start_steps_by_rows_not_columns() {
        // Two columns, three rows: row 1 starts at 3 (rows), not 2 (columns), and is odd.
        let pool = splat_object_vertex_pool(2, 3, 1);
        assert_eq!(square(&pool, 0), [0, 2, 1, 1, 2, 3]);
        assert_eq!(square(&pool, 1), [3, 6, 4, 3, 5, 6]);
    }

    #[test]
    fn each_index_wraps_to_16_bits() {
        // Slot 16384 of 2 by 2 grids starts at 65536, stored as 0.
        let pool = splat_object_vertex_pool(2, 2, 16385);
        assert_eq!(square(&pool, 16383), [65532, 65534, 65533, 65533, 65534, 65535]);
        assert_eq!(square(&pool, 16384), [0, 2, 1, 1, 2, 3]);
    }

    #[test]
    fn a_vertex_uv_is_its_column_and_row_over_the_last_of_each_in_every_slot() {
        let pool = splat_object_vertex_pool(3, 2, 2);
        let slot = [[0.0, 0.0], [0.5, 0.0], [1.0, 0.0], [0.0, 1.0], [0.5, 1.0], [1.0, 1.0]];
        assert_eq!(pool.uvs.len(), 12);
        assert_eq!(pool.uvs[..6], slot);
        assert_eq!(pool.uvs[6..], slot);
    }
}
