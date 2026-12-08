//! Allocate and validate the packed billboard mesh consumed by Bevy.

use super::super::{ATTRIBUTE_VFX_BINORMAL, ATTRIBUTE_VFX_FRAME};
use bevy::mesh::{Indices, MeshVertexBufferLayout};
use bevy::prelude::*;
use std::ops::Range;

pub(super) const VERTICES_PER_QUAD: u32 = 4;

// Bevy orders these attributes by ID and packs them without padding between attributes.
pub(super) const ATTRIBUTES: [(bevy::mesh::MeshVertexAttribute, u64); 7] = [
    (Mesh::ATTRIBUTE_POSITION, 0),
    (Mesh::ATTRIBUTE_NORMAL, 12),
    (Mesh::ATTRIBUTE_UV_0, 24),
    (Mesh::ATTRIBUTE_TANGENT, 32),
    (Mesh::ATTRIBUTE_COLOR, 48),
    (ATTRIBUTE_VFX_FRAME, 64),
    (ATTRIBUTE_VFX_BINORMAL, 72),
];

#[repr(C)]
pub(super) struct BillboardVertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    tangent: [f32; 4],
    color: [f32; 4],
    frame: [f32; 2],
    binormal: [f32; 3],
}

pub(super) const STRIDE: u64 = size_of::<BillboardVertex>() as u64;

pub(super) fn mesh_room(meshes: &mut Assets<Mesh>, id: AssetId<Mesh>, requested: u32) -> Option<u32> {
    let capacity = meshes.get(id)?.count_vertices() as u32 / VERTICES_PER_QUAD;
    if requested <= capacity {
        return Some(capacity);
    }
    let capacity = requested.next_power_of_two();
    let count = (capacity * VERTICES_PER_QUAD) as usize;
    // Bevy needs a static mesh asset to allocate vertex and index slices. The compute copy
    // replaces its zero vertices before drawing, including on the frame the allocation grows.
    let mut mesh = meshes.get_mut(id)?;
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0; 3]; count]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0; 3]; count]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0; 2]; count]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, vec![[0.0; 4]; count]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0; 4]; count]);
    mesh.insert_attribute(ATTRIBUTE_VFX_FRAME, vec![[0.0; 2]; count]);
    mesh.insert_attribute(ATTRIBUTE_VFX_BINORMAL, vec![[0.0; 3]; count]);
    mesh.insert_indices(Indices::U32(
        (0..capacity)
            .flat_map(|q| [0, 1, 2, 2, 3, 0].map(|corner| q * VERTICES_PER_QUAD + corner))
            .collect(),
    ));
    Some(capacity)
}

pub(super) fn copy_region(layout: &MeshVertexBufferLayout, vertex_count: u32, slice: Range<u32>) -> Option<(u64, u64)> {
    let layout_matches = layout.layout().array_stride == STRIDE
        && layout.attribute_ids().len() == ATTRIBUTES.len()
        && layout.layout().attributes.len() == ATTRIBUTES.len()
        && ATTRIBUTES
            .iter()
            .zip(layout.attribute_ids().iter().zip(&layout.layout().attributes))
            .all(|(&(attribute, offset), (&id, actual))| {
                id == attribute.id && actual.format == attribute.format && actual.offset == offset
            });
    (layout_matches && vertex_count > 0 && slice.len() >= vertex_count as usize)
        .then(|| (u64::from(slice.start) * STRIDE, u64::from(vertex_count) * STRIDE))
}

#[cfg(test)]
#[path = "mesh_tests.rs"]
mod tests;
