//! The vignette's mesh: the two quads the engine's GUI pass draws da_vignette.dds on, over the frame's left and right
//! quarters (`Eclipse::IGraphicsInternal::BuildVignetteMesh` 0x005297B0; drawn by 0x005277E0 through PassThrough.vsh,
//! which hands each position on as it is, in clip space).

/// How many vertices the mesh has (the count handed to the mesh's creation, 0x00529AB7).
pub const VERTEX_COUNT: usize = 8;

/// How many indices the mesh has, two triangles a quad (the count handed to the mesh's creation, 0x00529ABE).
pub const INDEX_COUNT: usize = 12;

/// The inner edge of each quad, as far from the frame's middle (0x00AE7100 is its negative, the left quad's; 0x00AE7104
/// the right quad's): each quad covers the outer quarter of the frame's width.
const INNER_EDGE: f32 = 0.5;

/// One vertex, as its declaration lays it out (0x00529835): four floats of position at offset 0, then two of texture
/// coordinate at offset 0x10.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VignetteVertex {
    /// Clip space: x and y from -1 to 1 with y up, z 0 and w 1.
    pub position: [f32; 4],
    /// The texture's (u, v), v 0 at the frame's top.
    pub uv: [f32; 2],
}

/// The mesh: its vertex buffer and its 16-bit index buffer.
#[derive(Clone, Debug, PartialEq)]
pub struct VignetteMesh {
    pub vertices: [VignetteVertex; VERTEX_COUNT],
    pub indices: [u16; INDEX_COUNT],
}

impl VignetteMesh {
    /// The vertex buffer's bytes, a vertex after another (0xC0 of them, 0x005299C3).
    pub fn vertex_bytes(&self) -> Vec<u8> {
        self.vertices
            .iter()
            .flat_map(|v| v.position.into_iter().chain(v.uv))
            .flat_map(f32::to_le_bytes)
            .collect()
    }

    /// The index buffer's bytes (0x18 of them, 0x00529A58).
    pub fn index_bytes(&self) -> Vec<u8> {
        self.indices.iter().copied().flat_map(u16::to_le_bytes).collect()
    }
}

/// `Eclipse::IGraphicsInternal::BuildVignetteMesh` 0x005297B0: the vignette's two quads, each the frame's whole height.
/// The left runs from the frame's left edge (u 0) in to x -0.5 (u 1); the right from the frame's right edge (u 0) in to
/// x 0.5 (u 1), so the texture is mirrored there and its darkened corner lies at the frame's outer corner on both
/// sides. Each quad is two triangles sharing the diagonal from its top vertex of the second column to its bottom
/// vertex of the first.
///
/// Left, as Direct3D 9's and not wgpu's:
/// - 0x00529805, the release of the mesh made before (through the object at +0xC0), and the callers that make it
///   again, ResetDevice 0x0052A150 and HandleDeviceEvents 0x0052A210: wgpu loses no buffer, so the app makes the mesh
///   once and has none to release.
/// - 0x005299C1 and 0x00529A0C, the flag 2 both buffers are created with, and 0x00529A71 to 0x00529ACD, the stride
///   (`GraphicsStructures::GetVertexStride` 0x0053AFF0) and the vector of streams that package the buffers into the
///   driver's mesh object: the app hands wgpu the buffers and the layout themselves.
pub fn build_vignette_mesh() -> VignetteMesh {
    let vertex = |x: f32, y: f32, u: f32, v: f32| VignetteVertex {
        position: [x, y, 0.0, 1.0],
        uv: [u, v],
    };
    VignetteMesh {
        vertices: [
            vertex(-1.0, 1.0, 0.0, 0.0),
            vertex(-INNER_EDGE, 1.0, 1.0, 0.0),
            vertex(-1.0, -1.0, 0.0, 1.0),
            vertex(-INNER_EDGE, -1.0, 1.0, 1.0),
            vertex(INNER_EDGE, 1.0, 1.0, 0.0),
            vertex(1.0, 1.0, 0.0, 0.0),
            vertex(INNER_EDGE, -1.0, 1.0, 1.0),
            vertex(1.0, -1.0, 0.0, 1.0),
        ],
        indices: [0, 1, 2, 2, 1, 3, 4, 5, 6, 6, 5, 7],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vertex(position: [f32; 4], uv: [f32; 2]) -> VignetteVertex {
        VignetteVertex { position, uv }
    }

    #[test]
    fn the_mesh_has_8_vertices_and_12_indices() {
        let mesh = build_vignette_mesh();
        assert_eq!(mesh.vertices.len(), 8);
        assert_eq!(mesh.indices.len(), 12);
        assert_eq!(VERTEX_COUNT, 8);
        assert_eq!(INDEX_COUNT, 12);
    }

    #[test]
    fn every_vertex_is_in_clip_space_with_z_0_and_w_1() {
        for v in build_vignette_mesh().vertices {
            assert_eq!(v.position[2], 0.0);
            assert_eq!(v.position[3], 1.0);
        }
    }

    #[test]
    fn the_left_quad_covers_the_left_quarter_with_u_0_at_the_frames_edge() {
        let mesh = build_vignette_mesh();
        assert_eq!(
            mesh.vertices[..4],
            [
                vertex([-1.0, 1.0, 0.0, 1.0], [0.0, 0.0]),
                vertex([-0.5, 1.0, 0.0, 1.0], [1.0, 0.0]),
                vertex([-1.0, -1.0, 0.0, 1.0], [0.0, 1.0]),
                vertex([-0.5, -1.0, 0.0, 1.0], [1.0, 1.0]),
            ]
        );
    }

    #[test]
    fn the_right_quad_covers_the_right_quarter_with_the_texture_mirrored() {
        let mesh = build_vignette_mesh();
        assert_eq!(
            mesh.vertices[4..],
            [
                vertex([0.5, 1.0, 0.0, 1.0], [1.0, 0.0]),
                vertex([1.0, 1.0, 0.0, 1.0], [0.0, 0.0]),
                vertex([0.5, -1.0, 0.0, 1.0], [1.0, 1.0]),
                vertex([1.0, -1.0, 0.0, 1.0], [0.0, 1.0]),
            ]
        );
    }

    #[test]
    fn each_quad_is_two_triangles_split_between_its_second_and_third_vertex() {
        assert_eq!(build_vignette_mesh().indices, [0, 1, 2, 2, 1, 3, 4, 5, 6, 6, 5, 7]);
    }

    #[test]
    fn the_vertex_buffer_is_0xc0_bytes_of_position_then_texture_coordinate() {
        let bytes = build_vignette_mesh().vertex_bytes();
        assert_eq!(bytes.len(), 0xC0);
        let floats: Vec<f32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect();
        // The second vertex, 0x18 bytes in: its position at offset 0, its texture coordinate at 0x10.
        assert_eq!(floats[6..12], [-0.5, 1.0, 0.0, 1.0, 1.0, 0.0]);
        // The last vertex ends the buffer.
        assert_eq!(floats[42..], [1.0, -1.0, 0.0, 1.0, 0.0, 1.0]);
    }

    #[test]
    fn the_index_buffer_is_0x18_bytes_of_16_bit_indices_in_order() {
        let bytes = build_vignette_mesh().index_bytes();
        assert_eq!(bytes.len(), 0x18);
        let words: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        assert_eq!(words, [0, 1, 2, 2, 1, 3, 4, 5, 6, 6, 5, 7]);
    }
}
