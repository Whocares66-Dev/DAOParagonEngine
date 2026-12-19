//! Baked geometry converted to the game's tree vertex layouts.
use super::bake::{Baked, Billboard, Indexed};
use super::wind::WIND_LEAF_ANGLES;
use crate::render::material::tree::{
    ATTRIBUTE_TREE_B, ATTRIBUTE_TREE_CENTRE, ATTRIBUTE_TREE_LEAF, ATTRIBUTE_TREE_N, ATTRIBUTE_TREE_WIND,
};
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

/// The attributes shared by all four tree vertex layouts.
#[derive(Default)]
struct TreeVertices {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    tangents: Vec<[f32; 4]>,
    winds: Vec<[f32; 4]>,
    turns: Vec<[f32; 4]>,
}

impl TreeVertices {
    fn with_capacity(n: usize) -> Self {
        Self {
            positions: Vec::with_capacity(n),
            normals: Vec::with_capacity(n),
            uv: Vec::with_capacity(n),
            tangents: Vec::with_capacity(n),
            winds: Vec::with_capacity(n),
            turns: Vec::with_capacity(n),
        }
    }

    fn mesh(self, indices: Vec<u32>) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
            .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, self.tangents)
            .with_inserted_attribute(ATTRIBUTE_TREE_WIND, self.winds)
            .with_inserted_attribute(ATTRIBUTE_TREE_LEAF, self.turns)
            .with_inserted_indices(Indices::U32(indices))
    }
}

/// One static grass/wheat tuft baked into a spatial chunk mesh.
#[derive(Clone, Copy, Debug)]
pub(super) struct ChunkPlacement {
    /// Offset from the chunk origin in game space (tuft foot position).
    pub(super) offset: Vec3,
    /// Rotation about game Z (yaw).
    pub(super) rotation: Quat,
    /// Uniform instance scale.
    pub(super) scale: f32,
    /// Row index in `TreeInstances` (`instance_tag >> 16`) supplying per-tuft tint & wind.
    pub(super) instance_row: u32,
}

/// Merges multiple static grass/wheat tufts (`Indexed` branches or fronds) into one mesh per non-empty LOD level,
/// baking each tuft's transform into chunk-local space while preserving per-tuft wind pivots (`ATTRIBUTE_TREE_LEAF.xyz`),
/// heights (`ATTRIBUTE_TREE_LEAF.w`), and `TreeInstances` rows (`ATTRIBUTE_UV_1 = [row, 1.0]`).
pub(super) fn merged_indexed_meshes(set: &Indexed, placements: &[ChunkPlacement]) -> Vec<Option<Mesh>> {
    if placements.is_empty() || set.lods.iter().all(Vec::is_empty) {
        return vec![None; set.lods.len()];
    }
    let src_verts = set.positions.len();
    let total_verts = src_verts * placements.len();
    let mut vertices = TreeVertices::with_capacity(total_verts);
    let mut uv1 = Vec::with_capacity(total_verts);
    let base_handedness: Vec<f32> = (0..src_verts)
        .map(|i| {
            let n = Vec3::from_array(set.normals[i]);
            let t = Vec3::from_array(set.tangents[i]);
            let b = Vec3::from_array(set.binormals[i]);
            if n.cross(t).dot(b) < 0.0 { -1.0 } else { 1.0 }
        })
        .collect();
    for placement in placements {
        let row_tag = [placement.instance_row as f32, 1.0];
        let foot = placement.offset;
        for (i, &handedness) in base_handedness.iter().enumerate() {
            let p = Vec3::from_array(set.positions[i]);
            let pos = foot + placement.rotation * (p * placement.scale);
            let n = (placement.rotation * Vec3::from_array(set.normals[i])).normalize_or_zero();
            let t = (placement.rotation * Vec3::from_array(set.tangents[i])).normalize_or_zero();
            vertices.positions.push(pos.to_array());
            vertices.normals.push(n.to_array());
            vertices.uv.push(set.uv[i]);
            vertices.tangents.push(t.extend(handedness).to_array());
            vertices.winds.push(set.wind[i]);
            vertices.turns.push([foot.x, foot.y, foot.z, p.z * placement.scale]);
            uv1.push(row_tag);
        }
    }
    let mut base = vertices
        .mesh(Vec::new())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, uv1);
    let mut levels = vec![None; set.lods.len()];
    let mut first_slot: Option<(usize, Vec<u32>)> = None;
    for (lod_idx, lod_indices) in set.lods.iter().enumerate() {
        if lod_indices.is_empty() {
            continue;
        }
        let mut merged = Vec::with_capacity(lod_indices.len() * placements.len());
        for (p_idx, _) in placements.iter().enumerate() {
            let v_offset = (p_idx * src_verts) as u32;
            merged.extend(lod_indices.iter().map(|&idx| idx + v_offset));
        }
        if first_slot.is_none() {
            first_slot = Some((lod_idx, merged));
        } else {
            let mut mesh = base.clone();
            mesh.insert_indices(Indices::U32(merged));
            levels[lod_idx] = Some(mesh);
        }
    }
    if let Some((lod_idx, indices)) = first_slot {
        base.insert_indices(Indices::U32(indices));
        levels[lod_idx] = Some(base);
    }
    levels
}

/// Branch/frond levels share vertices. Compute their tangent handedness and attributes once,
/// then copy only for levels that have triangles. Bevy owns each level's vertex buffers.
pub(super) fn indexed_meshes(set: &Indexed) -> Vec<Option<Mesh>> {
    if set.lods.iter().all(Vec::is_empty) {
        return vec![None; set.lods.len()];
    }
    let tangents = (0..set.positions.len())
        .map(|i| {
            let (n, t, b) = (
                Vec3::from_array(set.normals[i]),
                Vec3::from_array(set.tangents[i]),
                Vec3::from_array(set.binormals[i]),
            );
            let w = if n.cross(t).dot(b) < 0.0 { -1.0 } else { 1.0 };
            t.extend(w).to_array()
        })
        .collect();
    let count = set.positions.len();
    let mut base = TreeVertices {
        positions: set.positions.clone(),
        normals: set.normals.clone(),
        uv: set.uv.clone(),
        tangents,
        winds: set.wind.clone(),
        turns: vec![[0.0; 4]; count],
    }
    .mesh(Vec::new())
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, vec![[0.0f32; 2]; count]);
    let mut levels = vec![None; set.lods.len()];
    let mut nonempty = set
        .lods
        .iter()
        .zip(&mut levels)
        .filter(|(indices, _)| !indices.is_empty());
    let (first_indices, first_level) = nonempty.next().expect("a nonempty level");
    for (indices, level) in nonempty {
        let mut mesh = base.clone();
        mesh.insert_indices(Indices::U32(indices.clone()));
        *level = Some(mesh);
    }
    base.insert_indices(Indices::U32(first_indices.clone()));
    *first_level = Some(base);
    levels
}

/// The side a card's corners lie along where it stands still: level, across the leaf's normal
/// (dao_tree.wesl's card_right, which undoes it).
fn card_right(normal: Vec3) -> Vec3 {
    let across = Vec3::Z.cross(normal);
    if across.length() > 0.001 {
        across.normalize()
    } else {
        Vec3::X
    }
}

/// A level of detail's leaf cards as a mesh: four corners each, placed still about the leaf's
/// centre, with the corner's right and up in UV_1 for the shader to turn to the eye.
pub(super) fn leaf_mesh(baked: &Baked, level: usize) -> Option<Mesh> {
    let leaves = baked.leaves.get(level).filter(|l| !l.centres.is_empty())?;
    let n = leaves.centres.len();
    let mut vertices = TreeVertices::with_capacity(n * 4);
    let mut corners = Vec::with_capacity(n * 4);
    let mut indices = Vec::with_capacity(n * 6);
    for i in 0..n {
        let Some(card) = leaves
            .card_table
            .get(leaves.cards[i] as usize)
            .filter(|c| c.mesh.is_none())
        else {
            continue;
        };
        let centre = Vec3::from_array(leaves.centres[i]);
        // The card's own corner-0 normal orients the local quad; each corner is lit by its own (0x0052C5B0).
        let placed = Vec3::from_array(leaves.normals[i * 4]).normalize_or(Vec3::Z);
        let right = card_right(placed);
        let first = vertices.positions.len() as u32;
        for k in 0..4 {
            let [r, u] = card.corners[k];
            vertices.positions.push((centre + right * r + Vec3::Z * u).to_array());
            vertices.normals.push(leaves.normals[i * 4 + k]);
            vertices.uv.push(card.uv[k]);
            corners.push([r, u]);
            vertices.tangents.push(right.extend(1.0).to_array());
            vertices.winds.push(leaves.wind[i]);
            // TEXCOORD2: the angle offsets, the leaf's angle index (leaf % GetNumLeafAngleMatrices(), 8 for the
            // exe's wind text), the dimming (unread by spt_leafcards.psh).
            vertices
                .turns
                .push([card.angles[0], card.angles[1], (i % WIND_LEAF_ANGLES) as f32, 1.0]);
        }
        indices.extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }
    Some(
        vertices
            .mesh(indices)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, corners),
    )
}

/// A level of detail's leaf meshes (the leaves whose card is a mesh) as one Bevy mesh: the exe's mode-8 vertices
/// (0x0052C8E0) -- the mesh's vertex, its normal in the leaf's frame, the frame's three axes (corner 0), the leaf's
/// centre, its angle index and wind. The position is placed about the centre in the frame; the
/// shader takes the mesh's own back (dot with the axes) to rock it.
pub(super) fn leaf_solid_mesh(baked: &Baked, level: usize) -> Option<Mesh> {
    let leaves = baked.leaves.get(level).filter(|l| !l.centres.is_empty())?;
    let mut vertices = TreeVertices::default();
    let (mut binormals, mut frame_normals, mut centres) = (Vec::new(), Vec::new(), Vec::new());
    let mut indices = Vec::new();
    for (i, card) in leaves.cards.iter().enumerate() {
        let Some(mesh) = leaves.card_table.get(*card as usize).and_then(|c| c.mesh.as_ref()) else {
            continue;
        };
        let centre = Vec3::from_array(leaves.centres[i]);
        let t = Vec3::from_array(leaves.tangents[i]);
        let b = Vec3::from_array(leaves.binormals[i]);
        let n = Vec3::from_array(leaves.normals[i * 4]);
        let first = vertices.positions.len() as u32;
        for v in 0..mesh.positions.len() {
            let p = Vec3::from_array(mesh.positions[v]);
            let m = Vec3::from_array(mesh.normals[v]);
            vertices
                .positions
                .push((centre + t * p.x + b * p.y + n * p.z).to_array());
            vertices.normals.push((t * m.x + b * m.y + n * m.z).to_array());
            vertices.uv.push(mesh.uv[v]);
            vertices.tangents.push(t.extend(1.0).to_array());
            binormals.push(b.to_array());
            frame_normals.push(n.to_array());
            centres.push(centre.to_array());
            vertices.winds.push(leaves.wind[i]);
            vertices.turns.push([0.0, 0.0, (i % WIND_LEAF_ANGLES) as f32, 1.0]);
        }
        indices.extend(mesh.indices.iter().map(|&k| first + k));
    }
    if indices.is_empty() {
        return None;
    }
    Some(
        vertices
            .mesh(indices)
            .with_inserted_attribute(ATTRIBUTE_TREE_B, binormals)
            .with_inserted_attribute(ATTRIBUTE_TREE_N, frame_normals)
            .with_inserted_attribute(ATTRIBUTE_TREE_CENTRE, centres),
    )
}

/// The billboard as a single camera-facing quad (4 vertices, 6 indices): its corners' `(right, up)`
/// offsets in `UV_1` drive `dao_tree.wesl`'s view-aligned projection, while `POSITION` spans the
/// 360-degree rotation-invariant bounding volume `[-w, w] x [-w, w] x [0, h]` for Bevy frustum culling.
pub(super) fn billboard_mesh(billboard: &Billboard) -> Mesh {
    let (w, h) = (billboard.width * 0.5, billboard.height);
    let image = billboard.images[0];
    // Right top, left top, left bottom, right bottom: the table's order (`spt_billboards0.vsh` c143..c146).
    let corners = [[w, h], [-w, h], [-w, 0.0], [w, 0.0]];
    let bounds = [[w, w, h], [-w, w, h], [-w, -w, 0.0], [w, -w, 0.0]];
    let mut vertices = TreeVertices::with_capacity(4);
    let mut corner = Vec::with_capacity(4);
    for (k, ([x, z], pos)) in corners.into_iter().zip(bounds).enumerate() {
        vertices.positions.push(pos);
        vertices.uv.push([image[k * 2], image[k * 2 + 1]]);
        corner.push([x, z]);
        vertices.normals.push(Vec3::NEG_Y.to_array());
        vertices.tangents.push(Vec3::X.extend(1.0).to_array());
    }
    vertices.winds.resize(4, [0.0; 4]);
    vertices.turns.resize(4, [0.0; 4]);
    vertices
        .mesh(vec![0, 1, 2, 0, 2, 3])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, corner)
}
