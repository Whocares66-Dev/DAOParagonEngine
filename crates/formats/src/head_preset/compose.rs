use crate::morph;

use super::{MeshVertices, Preset};

/// The face, eyes and lashes: the part's slot, the mesh node, the base and its targets' prefixes, in lower case.
struct MeshKind {
    part: usize,
    node: &'static str,
    base: &'static str,
    prefixes: [&'static str; 2],
}

const MESHES: [MeshKind; 3] = [
    MeshKind {
        part: 0,
        node: "FaceM1",
        base: "uh_uhm_basa_0",
        prefixes: ["uh_", "uhm_"],
    },
    MeshKind {
        part: 1,
        node: "EyesM1",
        base: "uh_uem_basa_0",
        prefixes: ["ue_", "uem_"],
    },
    MeshKind {
        part: 5,
        node: "LashesM1",
        base: "uh_ulm_basa_0",
        prefixes: ["ul_", "ulm_"],
    },
];

fn is_base(lower: &str) -> bool {
    MESHES.iter().any(|kind| lower == kind.base)
}

/// A mesh's vertices indexed by their exact UV bit patterns.
struct ByUv {
    mesh: MeshVertices,
    index: Vec<(u64, usize)>,
}

impl ByUv {
    fn new(mesh: MeshVertices) -> Self {
        let count = mesh.positions.len().min(mesh.uvs.len());
        let mut index: Vec<(u64, usize)> = mesh
            .uvs
            .iter()
            .take(count)
            .enumerate()
            .map(|(i, &uv)| (Self::key(uv), i))
            .collect();
        index.sort_unstable();
        Self { mesh, index }
    }

    fn key(uv: [f32; 2]) -> u64 {
        (u64::from(uv[0].to_bits()) << 32) | u64::from(uv[1].to_bits())
    }

    /// Returns the position of the vertex with this UV nearest to `near`; `None` if no vertex shares this UV.
    fn nearest(&self, uv: [f32; 2], near: [f32; 3]) -> Option<[f32; 3]> {
        let key = Self::key(uv);
        let start = self.index.partition_point(|&(k, _)| k < key);
        if self.index.get(start).is_none_or(|&(k, _)| k != key) {
            return None;
        }
        let mut best = self.index[start].1;
        let mut best_distance = f32::MAX;
        for &(k, i) in &self.index[start..] {
            if k != key {
                break;
            }
            let p = self.mesh.positions[i];
            let dx = p[0] - near[0];
            let dy = p[1] - near[1];
            let dz = p[2] - near[2];
            let distance = (dx * dx) + (dy * dy) + (dz * dz);
            if distance < best_distance {
                best_distance = distance;
                best = i;
            }
        }
        Some(self.mesh.positions[best])
    }
}

fn targets_of(
    preset: &Preset,
    kind: &MeshKind,
    mesh_of: &mut impl FnMut(&str) -> Option<MeshVertices>,
) -> Vec<(f32, ByUv)> {
    let mut targets = Vec::new();
    for model in &preset.models {
        let lower = model.model.to_lowercase();
        let ours = kind.prefixes.iter().any(|prefix| lower.starts_with(prefix));
        if !ours || is_base(&lower) {
            continue;
        }
        if let Some(target) = mesh_of(&model.model) {
            targets.push((model.weight, ByUv::new(target)));
        }
    }
    targets
}

fn places(preset: &Preset, kind: &MeshKind, mesh_of: &mut impl FnMut(&str) -> Option<MeshVertices>) -> Vec<[f32; 4]> {
    let part_name = preset.parts.get(kind.part).map_or("", String::as_str);
    if part_name.is_empty() {
        return Vec::new();
    }
    let Some(part) = mesh_of(part_name) else {
        return Vec::new();
    };
    let base = mesh_of(kind.base).map(ByUv::new);
    let targets = if base.is_some() {
        targets_of(preset, kind, mesh_of)
    } else {
        Vec::new()
    };
    let count = part.positions.len().min(part.uvs.len());
    let mut out = Vec::with_capacity(count);
    for (&at, &uv) in part.positions.iter().zip(&part.uvs) {
        let mut place = [at[0], at[1], at[2], 1.0];
        if let Some(from) = base.as_ref().and_then(|b| b.nearest(uv, at)) {
            for (weight, target) in &targets {
                if let Some(to) = target.nearest(uv, from) {
                    place[0] += weight * (to[0] - from[0]);
                    place[1] += weight * (to[1] - from[1]);
                    place[2] += weight * (to[2] - from[2]);
                }
            }
        }
        out.push(place);
    }
    out
}

fn node_named<'a>(head: &'a mut morph::Morph, name: &str) -> &'a mut morph::Node {
    if let Some(i) = head.nodes.iter().position(|n| n.name == name) {
        return &mut head.nodes[i];
    }
    head.nodes.push(morph::Node {
        name: name.to_owned(),
        ..morph::Node::default()
    });
    head.nodes.last_mut().expect("just pushed")
}

fn vectors_of<'a>(node: &'a mut morph::Node, name: &str, count: usize) -> &'a mut Vec<[f32; 4]> {
    let i = if let Some(i) = node.vectors.iter().position(|v| v.name == name) {
        i
    } else {
        node.vectors.push(morph::VectorParameter {
            name: name.to_owned(),
            values: Vec::new(),
        });
        node.vectors.len() - 1
    };
    let values = &mut node.vectors[i].values;
    if values.len() < count {
        values.resize(count, [0.0; 4]);
    }
    values
}

fn materials_of(preset: &Preset, head: &mut morph::Morph) {
    for vector in &preset.vectors {
        if let Ok(at) = usize::try_from(vector.index) {
            vectors_of(node_named(head, &vector.node), &vector.parameter, at + 1)[at] = vector.value;
        }
    }
    for value in &preset.values {
        if let Ok(at) = usize::try_from(value.index) {
            vectors_of(node_named(head, &value.node), &value.parameter, (at / 4) + 1)[at / 4][at % 4] = value.value;
        }
    }
    for texture in &preset.textures {
        node_named(head, &texture.node).textures.push(morph::TextureParameter {
            name: texture.parameter.clone(),
            texture: texture.texture.clone(),
        });
    }
}

/// Returns the morph a preset makes: its name, parts and tints, the face's, eyes' and lashes' mesh nodes (`FaceM1`,
/// `EyesM1`, `LashesM1`) with their vertices placed, and a node per mesh node its material values name, carrying them.
/// No bones.
///
/// `mesh_of` returns the vertices of a model's mesh chunk by the model's name as written in the preset (e.g.
/// `"HM_UHM_BASa_0"`, `"UH_NOS_30a_0"`, `"uh_uhm_basa_0"`), or `None` if unavailable. A mesh whose part is empty or
/// not found has no places; a target not found is left out.
pub fn compose_head(preset: &Preset, mut mesh_of: impl FnMut(&str) -> Option<MeshVertices>) -> morph::Morph {
    let mut head = morph::Morph {
        name: preset.name.clone(),
        parts: preset.parts.clone(),
        tints: preset.tints.clone(),
        nodes: Vec::new(),
    };
    for kind in &MESHES {
        node_named(&mut head, kind.node).places = places(preset, kind, &mut mesh_of);
    }
    materials_of(preset, &mut head);
    head
}
