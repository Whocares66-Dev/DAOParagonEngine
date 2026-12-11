//! A mesh chunk made a Bevy mesh: its vertex elements, its skin, a morph's vertices.

use crate::world::level::loader::Loader;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::Usage;

impl Loader<'_> {
    /// A figure's mesh with its second UV set made its vertices' model-space x and y, once per mesh: what the Ch1, Ch2
    /// and Cloth shaders read the gore map's mirroring by (`v0.xy`, the position stream's own, passed on in
    /// TEXCOORD7.yz by Char1.vsh, Char2.vsh and Cloth1.vsh: `mov o10.yz, v0.xxyw`), where Bevy's fragment stage has the
    /// places in the world only. The second set of a figure's mesh is the lightmap's coordinates, which no figure's
    /// material reads (`creature/gore.rs`).
    pub(super) fn gore_coordinates(&mut self, mesh: &Handle<Mesh>) -> Handle<Mesh> {
        if let Some(made) = self.cache.gore_coordinates.get(&mesh.id()) {
            return made.clone();
        }
        let Some(mut copy) = self.meshes.get(mesh).cloned() else {
            return mesh.clone();
        };
        let Ok(Some(bevy::mesh::VertexAttributeValues::Float32x3(places))) =
            copy.try_attribute_option(Mesh::ATTRIBUTE_POSITION)
        else {
            return mesh.clone();
        };
        let xy: Vec<[f32; 2]> = places.iter().map(|p| [p[0], p[1]]).collect();
        copy.insert_attribute(Mesh::ATTRIBUTE_UV_1, xy);
        copy.asset_usage = RenderAssetUsages::RENDER_WORLD;
        let made = self.meshes.add(copy);
        self.cache.gore_coordinates.insert(mesh.id(), made.clone());
        made
    }

    /// A skinned mesh as Char2.vsh skins it: each vertex by its first two bones, their weights over their sum (the
    /// last two dropped), once per mesh.
    pub(super) fn two_bone(&mut self, mesh: &Handle<Mesh>) -> Handle<Mesh> {
        if let Some(made) = self.cache.two_bone.get(&mesh.id()) {
            return made.clone();
        }
        let Some(mut copy) = self.meshes.get(mesh).cloned() else {
            return mesh.clone();
        };
        if let Ok(Some(bevy::mesh::VertexAttributeValues::Float32x4(weights))) =
            copy.try_attribute_mut_option(Mesh::ATTRIBUTE_JOINT_WEIGHT)
        {
            for w in weights.iter_mut() {
                let sum = w[0] + w[1];
                *w = if sum > 0.0 {
                    [w[0] / sum, w[1] / sum, 0.0, 0.0]
                } else {
                    [1.0, 0.0, 0.0, 0.0]
                };
            }
        }
        copy.asset_usage = RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD;
        let made = self.meshes.add(copy);
        self.cache.two_bone.insert(mesh.id(), made.clone());
        made
    }

    /// A chunk drawn without a skin (a room's model, a model node with no bones used) without its joints. Bevy chooses
    /// the skinned pipeline by the mesh's vertex layout (`is_skinned`: JOINT_INDEX and JOINT_WEIGHT) but the skinned
    /// bind group by the entity's skin (`SkinUniforms`), so a skinned chunk drawn with no SkinnedMesh failed wgpu's
    /// validation once it came into view (#229; four such chunks in bdc110ar_berahts_shop). Drawn so, its vertices are
    /// at their rest, as the node's.
    /// INFERRED (#169): the game draws such a chunk at its rest too; its draw of a level model's skin is not read.
    pub(super) fn unskinned(&mut self, mesh: &Handle<Mesh>) -> Handle<Mesh> {
        if let Some(made) = self.cache.unskinned.get(&mesh.id()) {
            return made.clone();
        }
        let Some(original) = self.meshes.get(mesh) else {
            return mesh.clone();
        };
        let has_index = original.try_contains_attribute(Mesh::ATTRIBUTE_JOINT_INDEX);
        let has_weight = original.try_contains_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT);
        let (Ok(has_index), Ok(has_weight)) = (has_index, has_weight) else {
            return mesh.clone();
        };
        if !has_index && !has_weight {
            self.cache.unskinned.insert(mesh.id(), mesh.clone());
            return mesh.clone();
        }
        let mut copy = original.clone();
        copy.remove_attribute(Mesh::ATTRIBUTE_JOINT_INDEX);
        copy.remove_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT);
        let made = self.meshes.add(copy);
        self.cache.unskinned.insert(mesh.id(), made.clone());
        made
    }
}

fn unsigned_normalised(format: Option<u8>) -> bool {
    matches!(format, Some(4 | 8 | 11 | 12))
}

/// A direction element of a chunk (normal, tangent, binormal) for each vertex, of length 1.
fn directions(file: &paragon_assets::Mesh, chunk: u32, usage: Usage) -> Option<Vec<Vec3>> {
    let remap = unsigned_normalised(file.format(chunk, usage, 0));
    let values = file.floats(chunk, usage, 0)?;
    Some(
        values
            .iter()
            .map(|n| {
                let v = Vec3::new(n[0], n[1], n[2]);
                let v = if remap { v * 2.0 - Vec3::ONE } else { v };
                v.normalize_or(Vec3::Z)
            })
            .collect(),
    )
}

pub(crate) fn build_chunk(file: &paragon_assets::Mesh, chunk: u32, colours: bool) -> Option<(Mesh, Vec3, Vec3)> {
    let _phase = paragon_assets::profile::phase("build_chunk");
    let positions: Vec<[f32; 3]> = file
        .floats(chunk, Usage::Position, 0)?
        .iter()
        .map(|p| [p[0], p[1], p[2]])
        .collect();
    let indices = file.indices(chunk).ok()?;
    if positions.is_empty() || indices.is_empty() {
        return None;
    }
    let vertex_count = positions.len();
    let (low, high) = positions.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), p| {
        let p = Vec3::from_array(*p);
        (l.min(p), h.max(p))
    });
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_indices(Indices::U32(indices));

    let normals = directions(file, chunk, Usage::Normal);
    match &normals {
        Some(normals) => mesh.insert_attribute(
            Mesh::ATTRIBUTE_NORMAL,
            normals.iter().map(bevy::math::Vec3::to_array).collect::<Vec<_>>(),
        ),
        None => mesh.compute_smooth_normals(),
    }

    // The game's tangent and binormal (the shader's v3 and v2); Bevy keeps the binormal as the
    // tangent's w, the side of cross(normal, tangent) it lies on.
    let tangents = match (&normals, directions(file, chunk, Usage::Tangent)) {
        (Some(normals), Some(tangents)) => {
            let binormals = directions(file, chunk, Usage::Binormal);
            normals
                .iter()
                .zip(&tangents)
                .enumerate()
                .map(|(i, (n, t))| {
                    let w = binormals
                        .as_ref()
                        .map_or(1.0, |b| if n.cross(*t).dot(b[i]) < 0.0 { -1.0 } else { 1.0 });
                    t.extend(w).to_array()
                })
                .collect::<Vec<_>>()
        }
        // No tangent frame: any tangent at right angles to the normal, the flat normal map
        // making the choice not matter.
        (normals, _) => (0..vertex_count)
            .map(|i| {
                let n = normals.as_ref().map_or(Vec3::Z, |n| n[i]);
                n.any_orthonormal_vector().extend(1.0).to_array()
            })
            .collect(),
    };
    mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, tangents);

    // COLOR0, for a water plane only (its shader reads it: rgb the tint, w the shore and depth
    // value, beyond 0..1); Bevy's own materials would multiply the diffuse by it.
    if colours && let Some(colour) = file.floats(chunk, Usage::Color, 0) {
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colour);
    }

    // A skinned chunk's bones: its blend indices count in its mesh node's list of bones used
    // (core's MeshRef::bones_used), which is the order of the joints its SkinnedMesh is given.
    if let (Some(indices), Some(weights)) = (file.blend_indices(chunk), file.floats(chunk, Usage::BlendWeight, 0)) {
        let joints: Vec<[u16; 4]> = indices.iter().map(|j| j.map(|i| i.max(0) as u16)).collect();
        let weights: Vec<[f32; 4]> = weights
            .iter()
            .map(|w| {
                let sum = w[0] + w[1] + w[2] + w[3];
                if sum > 0.0 {
                    w.map(|v| v / sum)
                } else {
                    [1.0, 0.0, 0.0, 0.0]
                }
            })
            .collect();
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_JOINT_INDEX,
            bevy::mesh::VertexAttributeValues::Uint16x4(joints),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, weights);
    }

    let uv = |set: u8| -> Option<Vec<[f32; 2]>> {
        file.floats(chunk, Usage::TexCoord, set)
            .map(|uv| uv.iter().map(|t| [t[0], t[1]]).collect())
    };
    let paint = uv(0);
    // The lightmap's coordinates are the second set, or the only one (core's level::MeshChunk).
    let light = uv(1).or_else(|| paint.clone());
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_UV_0,
        paint.unwrap_or_else(|| vec![[0.0, 0.0]; vertex_count]),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_UV_1,
        light.unwrap_or_else(|| vec![[0.0, 0.0]; vertex_count]),
    );
    Some((mesh, low, high))
}

/// `GraphicsStructures::ObjectNodeMesh::ApplyMorphVertices` (0x0057D430): a mesh node's chunk with the morph's
/// vertices, where the morph (`places`, its nodes' vertices by node name in lower case; empty for no morph) has a
/// node of the mesh node's name with vertices, as many as the chunk has (the node's +0x18 against the chunk's +0x4C,
/// 0x0057D506). Only the position is the morph's: the morph node's declaration is one float4 position
/// (`Morph::ReadNode` 0x00588A60), and the exe redirects the chunk's elements of the same usage and usage index to the
/// morph's stream, the others staying the chunk's. `None` where the chunk is drawn with its own vertices.
///
/// Left, as Direct3D's and Bevy's here: the stream list and the rebuilt declaration (0x0057D4A7, 0x0057D58B), the
/// matched element's type (0x0057D5EF), the count at +0x150 (0x0057D6E5) and the driver's draw handle at the object's
/// +0x16C (0x0057D6EB, 0x0057D702).
pub fn apply_morph_vertices(places: &HashMap<String, Vec<[f32; 4]>>, node: &str, original: &Mesh) -> Option<Mesh> {
    let places = places.get(&node.to_ascii_lowercase()).filter(|p| !p.is_empty())?;
    let vertex_count = match original.try_attribute_option(Mesh::ATTRIBUTE_POSITION) {
        Ok(Some(values)) => values.len(),
        _ => return None,
    };
    if vertex_count != places.len() {
        return None;
    }
    let _phase = paragon_assets::profile::phase("morph mesh copy");
    let mut morphed = original.clone();
    morphed.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        places.iter().map(|&[x, y, z, _]| [x, y, z]).collect::<Vec<_>>(),
    );
    Some(morphed)
}

#[cfg(test)]
mod apply_morph_vertices_tests {
    use super::apply_morph_vertices;
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{PrimitiveTopology, VertexAttributeValues};
    use bevy::platform::collections::HashMap;
    use bevy::prelude::*;

    /// A chunk of three vertices with positions, normals and texture coordinates.
    fn chunk() -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(
                Mesh::ATTRIBUTE_POSITION,
                vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 3])
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]])
    }

    fn morph(node: &str, places: Vec<[f32; 4]>) -> HashMap<String, Vec<[f32; 4]>> {
        HashMap::from_iter([(node.to_owned(), places)])
    }

    fn positions(mesh: &Mesh) -> Vec<[f32; 3]> {
        match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(p)) => p.clone(),
            other => panic!("positions are {other:?}"),
        }
    }

    const MOVED: [[f32; 4]; 3] = [[5.0, 6.0, 7.0, 1.0], [8.0, 9.0, 10.0, 1.0], [11.0, 12.0, 13.0, 1.0]];

    #[test]
    fn a_morph_node_of_the_chunks_vertex_count_gives_its_positions() {
        let morphed = apply_morph_vertices(&morph("facem1", MOVED.to_vec()), "FaceM1", &chunk()).expect("morphed");
        assert_eq!(
            positions(&morphed),
            [[5.0, 6.0, 7.0], [8.0, 9.0, 10.0], [11.0, 12.0, 13.0]]
        );
    }

    #[test]
    fn only_the_position_is_the_morphs() {
        let original = chunk();
        let morphed = apply_morph_vertices(&morph("facem1", MOVED.to_vec()), "FaceM1", &original).expect("morphed");
        assert_eq!(morphed.count_vertices(), 3);
        for attribute in [Mesh::ATTRIBUTE_NORMAL, Mesh::ATTRIBUTE_UV_0] {
            assert_eq!(
                morphed.attribute(attribute).map(|v| v.get_bytes().to_vec()),
                original.attribute(attribute).map(|v| v.get_bytes().to_vec())
            );
        }
    }

    #[test]
    fn a_morph_node_of_another_vertex_count_leaves_the_chunks_vertices() {
        let chunk = chunk();
        assert!(apply_morph_vertices(&morph("facem1", MOVED[..2].to_vec()), "FaceM1", &chunk).is_none());
        let mut more = MOVED.to_vec();
        more.push([0.0, 0.0, 0.0, 1.0]);
        assert!(apply_morph_vertices(&morph("facem1", more), "FaceM1", &chunk).is_none());
    }

    #[test]
    fn a_morph_node_without_vertices_or_another_nodes_leaves_the_chunks_vertices() {
        let chunk = chunk();
        assert!(apply_morph_vertices(&morph("facem1", Vec::new()), "FaceM1", &chunk).is_none());
        assert!(apply_morph_vertices(&morph("hairm1", MOVED.to_vec()), "FaceM1", &chunk).is_none());
        // A chunk of no vertices and a node of none: the node has no vertex buffer (+0x10), so nothing is applied.
        let empty = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        assert!(apply_morph_vertices(&morph("facem1", Vec::new()), "FaceM1", &empty).is_none());
    }

    #[test]
    fn no_morph_leaves_the_chunks_vertices() {
        assert!(apply_morph_vertices(&HashMap::default(), "FaceM1", &chunk()).is_none());
    }
}
