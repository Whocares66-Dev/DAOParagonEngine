use crate::morph;

use super::{MeshVertices, Preset};

/// The face, eyes and lashes: the part's slot, the mesh node, the base and its targets' prefixes, in lower case.
struct MeshKind {
    part: usize,
    node: &'static str,
    base: &'static str,
    prefixes: [&'static str; 2],
}

/// The eyes' mesh node.
const EYES: &str = "EyesM1";

const MESHES: [MeshKind; 3] = [
    MeshKind {
        part: 0,
        node: "FaceM1",
        base: "uh_uhm_basa_0",
        prefixes: ["uh_", "uhm_"],
    },
    MeshKind {
        part: 1,
        node: EYES,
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

    /// Whether a vertex has this UV.
    fn has(&self, uv: [f32; 2]) -> bool {
        self.index.binary_search_by_key(&Self::key(uv), |&(k, _)| k).is_ok()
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

/// One eye's bounds: its centre and its size.
struct EyeBounds {
    centre: [f32; 3],
    size: [f32; 3],
}

/// Whether a vertex of an eyes mesh is the eye's on the +x side: the two eyes stand either side of x = 0.
fn is_positive_side(at: [f32; 3]) -> bool {
    at[0] > 0.0
}

/// The bounds of the -x and the +x eye of an eyes mesh; `None` for an eye with no vertices.
fn eye_bounds(positions: &[[f32; 3]]) -> [Option<EyeBounds>; 2] {
    [false, true].map(|positive| {
        let mut of_eye = positions.iter().copied().filter(|&at| is_positive_side(at) == positive);
        let first = of_eye.next()?;
        let (low, high) = of_eye.fold((first, first), |(low, high), at| {
            (
                std::array::from_fn(|i| low[i].min(at[i])),
                std::array::from_fn(|i| high[i].max(at[i])),
            )
        });
        Some(EyeBounds {
            centre: std::array::from_fn(|i| f32::midpoint(low[i], high[i])),
            size: std::array::from_fn(|i| high[i] - low[i]),
        })
    })
}

/// Moves and sizes each eye as the targets move and size the base's, for a part that shares no UV with the base.
///
/// The player's eyes (`??_uem_basa_0`) are such parts, all six of them: 373 vertices, none with a UV of
/// `uh_uem_basa_0`'s 294. Each eye target is its base eye moved and scaled, so its bounds say all it does. Inferred
/// from the shipped heads: the `.mor` the game has for a `.mop` has its eyes where this puts them, all but
/// `df_pcc_b04`'s.
fn place_eyes(part: &[[f32; 3]], base: &[[f32; 3]], targets: &[(f32, ByUv)]) -> Vec<[f32; 4]> {
    let part_eyes = eye_bounds(part);
    let base_eyes = eye_bounds(base);
    let mut moves = [[0.0_f32; 3]; 2];
    let mut scales = [[1.0_f32; 3]; 2];
    for (weight, target) in targets {
        for (eye, bounds) in eye_bounds(&target.mesh.positions).iter().enumerate() {
            let (Some(to), Some(from)) = (bounds, &base_eyes[eye]) else {
                continue;
            };
            for i in 0..3 {
                moves[eye][i] += weight * (to.centre[i] - from.centre[i]);
                if from.size[i] > 0.0 {
                    scales[eye][i] += weight * (to.size[i] / from.size[i] - 1.0);
                }
            }
        }
    }
    part.iter()
        .map(|&at| {
            let eye = usize::from(is_positive_side(at));
            let centre = part_eyes[eye].as_ref().map_or(at, |bounds| bounds.centre);
            let [x, y, z] = std::array::from_fn(|i| centre[i] + moves[eye][i] + (at[i] - centre[i]) * scales[eye][i]);
            [x, y, z, 1.0]
        })
        .collect()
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
    if kind.node == EYES
        && let Some(base) = &base
        && !part.uvs[..count].iter().any(|&uv| base.has(uv))
    {
        return place_eyes(&part.positions[..count], &base.mesh.positions, &targets);
    }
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

/// Upper bound on a material vector or component index: Direct3D 9 shader constant arrays are at most 256 four-float
/// registers (shipped presets use indices 0..=23), so an out-of-range index is ignored instead of resizing to gigabytes.
const MAX_PRESET_INDEX: usize = 256;

fn materials_of(preset: &Preset, head: &mut morph::Morph) {
    for vector in &preset.vectors {
        if let Ok(at) = usize::try_from(vector.index)
            && at < MAX_PRESET_INDEX
        {
            vectors_of(node_named(head, &vector.node), &vector.parameter, at + 1)[at] = vector.value;
        }
    }
    for value in &preset.values {
        if let Ok(at) = usize::try_from(value.index)
            && at < MAX_PRESET_INDEX
        {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::head_preset::{MaterialValue, MaterialVector};

    #[test]
    fn out_of_range_material_indices_are_ignored_without_allocating() {
        let preset = Preset {
            name: "crafted".to_owned(),
            vectors: vec![
                MaterialVector {
                    node: "FaceM1".to_owned(),
                    parameter: "mml_vTintMaskColours".to_owned(),
                    index: i32::MAX,
                    value: [1.0; 4],
                },
                MaterialVector {
                    node: "FaceM1".to_owned(),
                    parameter: "mml_vTintMaskColours".to_owned(),
                    index: MAX_PRESET_INDEX as i32,
                    value: [2.0; 4],
                },
                MaterialVector {
                    node: "FaceM1".to_owned(),
                    parameter: "mml_vTintMaskColours".to_owned(),
                    index: i32::MIN,
                    value: [3.0; 4],
                },
            ],
            values: vec![
                MaterialValue {
                    node: "FaceM1".to_owned(),
                    parameter: "g_vFacialHairWeights".to_owned(),
                    index: i32::MAX,
                    value: 1.0,
                },
                MaterialValue {
                    node: "FaceM1".to_owned(),
                    parameter: "g_vFacialHairWeights".to_owned(),
                    index: MAX_PRESET_INDEX as i32,
                    value: 2.0,
                },
                MaterialValue {
                    node: "FaceM1".to_owned(),
                    parameter: "g_vFacialHairWeights".to_owned(),
                    index: (MAX_PRESET_INDEX - 1) as i32,
                    value: 0.5,
                },
            ],
            ..Preset::default()
        };

        let head = compose_head(&preset, |_| None);
        let face = &head.nodes[0];
        assert_eq!(face.name, "FaceM1");
        assert_eq!(face.vectors.len(), 1);
        assert_eq!(face.vectors[0].name, "g_vFacialHairWeights");
        assert_eq!(face.vectors[0].values.len(), MAX_PRESET_INDEX / 4);
        assert_eq!(face.vectors[0].values[MAX_PRESET_INDEX / 4 - 1][3], 0.5);
    }
}
