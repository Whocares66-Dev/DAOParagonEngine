use std::collections::{HashMap, VecDeque};

use crate::{mesh, model, morph};

use super::{MorphModel, MorphNode, Preset};

/// Name of the head root bone (`g_headBaseNodeName`, `ObjectBlueprint.cpp:32` / `Object::GetHeadBaseNodeName`
/// `0x00543DE0`): every strict descendant of this node receives bone-translation morphs.
const HEAD_BASE_NODE: &str = "headBase";

/// Upper bound on a material vector or component index: Direct3D 9 shader constant arrays are at most 256 four-float
/// registers (shipped presets use indices 0..=23), so an out-of-range index is ignored instead of resizing to gigabytes.
const MAX_PRESET_INDEX: usize = 256;

impl MorphModel {
    /// Extracts a model's nodes in breadth-first order (matching `ObjectBlueprint::FindNodeByName` `0x00567BE0`),
    /// resolving each mesh node's vertex positions from its `.msh` chunk (`ObjectNodeMeshBlueprint::ApplyMorph`
    /// `0x0057D940`).
    pub fn from_hierarchy(hierarchy: &model::Hierarchy, mut mesh_of: impl FnMut(&str) -> Option<mesh::Mesh>) -> Self {
        let mut loaded_meshes: Vec<Option<mesh::Mesh>> = Vec::new();
        let mesh_file_name = |index: usize| -> Option<&str> {
            hierarchy
                .mesh_files
                .get(index)
                .map(String::as_str)
                .or_else(|| (index == 0 && !hierarchy.mesh_file.is_empty()).then_some(hierarchy.mesh_file.as_str()))
        };

        let mut nodes = Vec::with_capacity(hierarchy.nodes.len());
        let mut queue: VecDeque<(usize, bool)> = VecDeque::new();
        for (i, node) in hierarchy.nodes.iter().enumerate() {
            if node.parent.is_none() {
                queue.push_back((i, false));
            }
        }

        while let Some((idx, under_head_base)) = queue.pop_front() {
            let node = &hierarchy.nodes[idx];
            let vertices = node
                .mesh
                .as_ref()
                .filter(|m| !m.material.is_empty())
                .and_then(|m| {
                    let mesh_idx = m.mesh_index;
                    if loaded_meshes.len() <= mesh_idx {
                        loaded_meshes.resize(mesh_idx + 1, None);
                    }
                    if loaded_meshes[mesh_idx].is_none() {
                        let name = mesh_file_name(mesh_idx)?;
                        loaded_meshes[mesh_idx] = mesh_of(name);
                    }
                    let msh = loaded_meshes[mesh_idx].as_ref()?;
                    let chunk = msh
                        .chunks
                        .iter()
                        .find(|c| c.name.eq_ignore_ascii_case(&m.chunk))
                        .or_else(|| msh.chunks.first())?;
                    let pos = chunk.find(mesh::Usage::Position, 0)?;
                    chunk.floats(pos)
                })
                .unwrap_or_default();

            nodes.push(MorphNode {
                name: node.name.clone(),
                translation: node.translation,
                is_bone: node.bone.is_some(),
                under_head_base,
                vertices,
            });

            let child_under_head_base = under_head_base || node.name == HEAD_BASE_NODE;
            for &child in &node.children {
                queue.push_back((child, child_under_head_base));
            }
        }

        Self { nodes }
    }

    fn find_node(&self, name: &str) -> Option<&MorphNode> {
        self.nodes.iter().find(|n| n.name == name)
    }
}

/// Marks adjacent vertices with identical XYZ positions and returns `(duplicates, unique_count)`
/// (`ObjectNodeMeshBlueprint::ApplyMorph` `0x0057D940`).
fn position_duplicates(vertices: &[[f32; 4]]) -> (Vec<bool>, usize) {
    let mut duplicates = vec![false; vertices.len()];
    let mut unique_count = vertices.len();
    let mut previous = [f32::NAN; 3];
    for (flag, v) in duplicates.iter_mut().zip(vertices) {
        let dup = previous[0] == v[0] && previous[1] == v[1] && previous[2] == v[2];
        previous = [v[0], v[1], v[2]];
        *flag = dup;
        if dup {
            unique_count -= 1;
        }
    }
    (duplicates, unique_count)
}

/// Blends a single mesh node's vertices against all weighted targets matching its node name and unique position count
/// (`ObjectNodeMeshBlueprint::ApplyMorph` `0x0057D940`).
fn blend_mesh_node(base: &MorphNode, targets: &[(f32, &MorphModel)]) -> Vec<[f32; 4]> {
    let count = base.vertices.len();
    if count == 0 {
        return Vec::new();
    }
    let (duplicates, unique_count) = position_duplicates(&base.vertices);
    let mut blended = base.vertices.clone();
    let mut has_position_delta = false;
    let mut has_weighted_delta = false;

    for &(weight, target) in targets {
        let Some(target_node) = target.find_node(&base.name) else {
            continue;
        };
        let morph_count = target_node.vertices.len();
        if morph_count == 0 {
            continue;
        }
        let (morph_duplicates, morph_unique) = position_duplicates(&target_node.vertices);
        if morph_unique != unique_count {
            continue;
        }
        let mut base_index = 0usize;
        let mut morph_index = 0usize;
        while base_index < count && morph_index < morph_count {
            if morph_duplicates[morph_index] && !duplicates[base_index] {
                morph_index += 1;
                continue;
            }
            if duplicates[base_index] && !morph_duplicates[morph_index] {
                morph_index -= 1;
            }
            let base_v = base.vertices[base_index];
            let morph_v = target_node.vertices[morph_index];
            let out_v = &mut blended[base_index];
            for axis in 0..3 {
                let delta = morph_v[axis] - base_v[axis];
                if delta != 0.0 {
                    has_position_delta = true;
                }
                out_v[axis] += delta * weight;
            }
            base_index += 1;
            morph_index += 1;
        }
        if weight != 0.0 && has_position_delta {
            has_weighted_delta = true;
        }
    }

    if has_position_delta && has_weighted_delta {
        blended
    } else {
        Vec::new()
    }
}

/// Accumulates a node's translation delta under `headBase` (`ObjectNodeBlueprint::ApplyMorph` `0x00572290`).
fn blend_node_translation(base: &MorphNode, targets: &[(f32, &MorphModel)], has_node: bool) -> Option<[f32; 3]> {
    if !base.under_head_base {
        return None;
    }
    let mut sum = [0.0_f32; 3];
    for &(weight, target) in targets {
        if !has_node && weight == 0.0 {
            continue;
        }
        let Some(target_node) = target.find_node(&base.name) else {
            continue;
        };
        for axis in 0..3 {
            sum[axis] += weight * (target_node.translation[axis] - base.translation[axis]);
        }
    }
    if has_node || sum != [0.0; 3] { Some(sum) } else { None }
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
        if let Ok(at) = usize::try_from(vector.index)
            && at < MAX_PRESET_INDEX
        {
            vectors_of(node_named(head, &vector.node), &vector.parameter, at + 1)[at] = vector.value;
        }
    }
    for value in &preset.values {
        if value.index < 0 {
            let node = node_named(head, &value.node);
            if let Some(existing) = node.floats.iter_mut().find(|f| f.name == value.parameter) {
                existing.value = value.value;
            } else {
                node.floats.push(morph::FloatParameter {
                    name: value.parameter.clone(),
                    value: value.value,
                });
            }
        } else if let Ok(at) = usize::try_from(value.index)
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

/// Composes a head preset (`.mop`) into a [`morph::Morph`] following `DAOrigins.exe`:
/// `Object::AddMorphTargets` (`0x0054EE40`), `ObjectNodeBlueprint::ApplyMorph` (`0x00572290`),
/// `ObjectNodeMeshBlueprint::ApplyMorph` (`0x0057D940`), and `Morph::ApplyMaterialParameters` (`0x00570B30`).
///
/// `model_of` loads a part or morph-target model by its hierarchy name as written in the preset (e.g.
/// `"HM_UHM_BASa_0"`, `"UH_NOS_30a_0"`, `"UH_UEM_BASa_0"`), or `None` if unavailable.
pub fn compose_head(preset: &Preset, mut model_of: impl FnMut(&str) -> Option<MorphModel>) -> morph::Morph {
    let mut head = morph::Morph {
        name: preset.name.clone(),
        parts: preset.parts.clone(),
        tints: preset.tints.clone(),
        nodes: Vec::new(),
    };

    // Material parameters come first, matching `Object::AddMorphTargets` (0x0054EE40): nodes that already exist in
    // `morph.nodes` are seen as `hasNode == true` by `ObjectNodeBlueprint::ApplyMorph`.
    materials_of(preset, &mut head);

    // Load each distinct target model once (matching `Morph::AddTargets` 0x005701A0).
    let mut target_cache: HashMap<String, Option<MorphModel>> = HashMap::new();
    for entry in &preset.models {
        if !entry.model.is_empty() && !target_cache.contains_key(&entry.model) {
            target_cache.insert(entry.model.clone(), model_of(&entry.model));
        }
    }
    let targets: Vec<(f32, &MorphModel)> = preset
        .models
        .iter()
        .filter_map(|entry| {
            target_cache
                .get(&entry.model)
                .and_then(Option::as_ref)
                .map(|m| (entry.weight, m))
        })
        .collect();

    // Merge the non-empty parts (`CreateMergeObject` 0x0057B5A0 -> `ObjectBlueprint::Instantiate` 0x00568590 ->
    // `UpdateNodeTree` 0x00571750): the first loaded part supplies the skeleton and its own non-bone nodes; each
    // subsequent part contributes its non-bone nodes (e.g. `EyesM1`, `HairM1`, `BeardM1`, `NeckM1`, `LashesM1`).
    let mut merged_nodes: Vec<MorphNode> = Vec::new();
    let mut first_part_loaded = false;
    for part_name in &preset.parts {
        if part_name.is_empty() {
            continue;
        }
        let Some(part) = model_of(part_name) else {
            continue;
        };
        if first_part_loaded {
            merged_nodes.extend(part.nodes.into_iter().filter(|n| !n.is_bone));
        } else {
            merged_nodes.extend(part.nodes);
            first_part_loaded = true;
        }
    }

    // Walk every node of the merged part model (`Object::AddMorphTargets` 0x0054EE40).
    for base in &merged_nodes {
        let has_node = head.nodes.iter().any(|n| n.name == base.name);
        if let Some(translation) = blend_node_translation(base, &targets, has_node) {
            node_named(&mut head, &base.name).position = translation;
        }
        let places = blend_mesh_node(base, &targets);
        if !places.is_empty() {
            node_named(&mut head, &base.name).places = places;
        }
    }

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
