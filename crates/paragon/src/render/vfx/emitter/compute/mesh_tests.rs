use super::super::tests::empty_mesh;
use super::*;
use bevy::mesh::MeshVertexBufferLayouts;
use bevy::render::render_resource::COPY_BUFFER_ALIGNMENT;
use std::mem::offset_of;

#[test]
fn packed_bevy_layout_and_copy_region_match_the_shader() {
    let mut meshes = Assets::default();
    let mesh = meshes.add(empty_mesh());
    assert_eq!(mesh_room(&mut meshes, mesh.id(), 3), Some(4));
    assert_eq!(mesh_room(&mut meshes, mesh.id(), 2), Some(4));
    let mesh = meshes.get(&mesh).unwrap();
    let layout = mesh.get_mesh_vertex_buffer_layout(&mut MeshVertexBufferLayouts::default());
    assert_eq!(mesh.get_vertex_size(), STRIDE);
    assert_eq!(mesh.count_vertices(), 16);
    assert_eq!(
        ATTRIBUTES.map(|(_, offset)| offset as usize),
        [
            offset_of!(BillboardVertex, position),
            offset_of!(BillboardVertex, normal),
            offset_of!(BillboardVertex, uv),
            offset_of!(BillboardVertex, tangent),
            offset_of!(BillboardVertex, color),
            offset_of!(BillboardVertex, frame),
            offset_of!(BillboardVertex, binormal),
        ]
    );
    assert_eq!(copy_region(&layout.0, 16, 32..48), Some((32 * 84, 16 * 84)));
    assert_eq!(copy_region(&layout.0, 16, 3..19), Some((3 * 84, 16 * 84)));
    assert!(mesh.get_vertex_size().is_multiple_of(COPY_BUFFER_ALIGNMENT));
    assert_eq!(copy_region(&layout.0, 16, 32..47), None);
    assert_eq!(copy_region(&layout.0, 0, 32..48), None);
    assert_eq!(
        mesh.indices().unwrap().iter().skip(18).collect::<Vec<_>>(),
        [12, 13, 14, 14, 15, 12]
    );
    let wrong = empty_mesh()
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0; 3]; 16])
        .get_mesh_vertex_buffer_layout(&mut MeshVertexBufferLayouts::default());
    assert_eq!(copy_region(&wrong.0, 16, 32..48), None);
}
