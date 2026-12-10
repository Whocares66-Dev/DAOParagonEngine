use super::{Assembly, materials::ModelMaterials};
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::world::level::lights::ObjectLighting;
use crate::world::level::loader::{DrawModel, Loader};
use crate::world::level::mesh::apply_morph_vertices;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::prelude::*;
use paragon_core::animation::character::is_stump;
use paragon_core::rendering::material_instance::{OBJECT_CHARACTER, OBJECT_PROP};

pub(super) fn spawn_meshes(
    loader: &mut Loader,
    commands: &mut Commands,
    bindposes: &mut Assets<SkinnedMeshInverseBindposes>,
    file: &str,
    lighting: &ObjectLighting,
    assembly: &Assembly,
    drawn_meshes: &mut Vec<Entity>,
    model: &DrawModel,
    spawned: &[(Entity, Mat4)],
    owner_flags: u32,
) -> usize {
    let nodes = model.nodes();
    let owner_prop = owner_flags & OBJECT_PROP != 0;
    let shared_lighting = assembly.owner_flags.is_some() && owner_flags & OBJECT_CHARACTER != 0;
    let flagged = (lighting.owner_prop != owner_prop).then(|| ObjectLighting {
        lamps: lighting.lamps.clone(),
        ambient: lighting.ambient,
        probe: lighting.probe,
        owner_prop,
    });
    let lighting = flagged.as_ref().unwrap_or(lighting);

    let model_materials = ModelMaterials::new(assembly, file, nodes);
    let mut drawn = 0;
    let mut key = String::new();
    for (i, (node, &(mesh_entity, mesh_rest))) in nodes.iter().zip(spawned).enumerate() {
        if node.kind == "nclt"
            && let Some(cloth) = model.source.cloth(i)
        {
            if loader.spawn_cloth(&mut commands.entity(mesh_entity), &cloth, lighting) {
                drawn += 1;
            }
            continue;
        }
        let Some(mesh) = &node.mesh else { continue };
        let Some((mut handle, _, _)) = loader.chunk(&model.mesh_file, &mesh.chunk, false) else {
            continue;
        };
        // The morph put on the mesh node (`apply_morph`, ObjectNodeMesh::ApplyMorph 0x0055B540, in its mode 0: a figure
        // is spawned anew, not unmorphed): its own parameters on the node's material instance (`apply_material_params`
        // 0x005696E0), and its places for the node where it has them, where they fit its chunk.
        let node_key = super::node_key(&node.name, &mut key);
        if !assembly.places.is_empty()
            && let Some(original) = loader.meshes.get(&handle)
            && let Some(morphed) = apply_morph_vertices(&assembly.places, node_key, original)
        {
            handle = loader.meshes.add(morphed);
        }
        // Char2.vsh (the Ch2 family, Character.mat's L2 and L3 semantics) skins by the first two of a vertex's four
        // bones only, their weights over their own sum (char2.vsh.asm lines 47-60: `mad r0.xyz, v3.x, r2, r1` over
        // v3.y's bone, then `rcp` of v3.x + v3.y); Char1.vsh takes all four.
        let skinned = !mesh.bones_used.is_empty();
        if skinned {
            if loader.skins_two_bones(&mesh.material) {
                handle = loader.two_bone(&handle);
            }
        } else {
            handle = loader.unskinned(&handle);
        }
        // A skinned mesh's bounds by its bones as they are posed (DynamicSkinnedMeshBounds, below), not its rest's:
        // with the rest's, a figure lying down (a corpse, the hero abed in a cut) lost its head to the frustum's
        // culling, the head's box standing 1.6 m over the creature's place while the clip had laid it on the floor
        // (#224).
        if skinned
            && loader
                .meshes
                .get(&handle)
                .is_some_and(|m| m.skinned_mesh_bounds().is_none())
            && let Some(mut skinned) = loader.meshes.get_mut(&handle)
            && let Err(e) = skinned.generate_skinned_mesh_bounds()
        {
            warn!("{file} {}: no skinned bounds: {e}", node.name);
        }
        drawn += 1;
        if !is_stump(&node.name) {
            drawn_meshes.push(mesh_entity);
        }

        let mut materials = model_materials.for_mesh(loader, &mesh.material, &node.name, node_key, lighting);
        if shared_lighting
            && let Vanilla::Static(handle) = &mut materials.vanilla
            && let Some(material) = loader.statics.get(handle.id()).cloned()
        {
            // The cached static material is shared across Objects. This draw's sun and cube follow its own owner.
            *handle = loader.statics.add(material);
        }
        let mut face_head = None;
        let mut edges = Vec::new();
        if let Vanilla::Character(material) = &materials.vanilla
            && let Some(character) = loader.characters.get(material)
        {
            let variant = character.params.variant.x;
            // Face0.psh shadows about the head bone. Face2.psh (family.x 1) has no self-shadow.
            if variant == 4.0 && character.params.family.x == 0.0 {
                face_head = assembly
                    .bones
                    .get("head")
                    .map(|&head| crate::render::material::character::FaceHead {
                        head,
                        material: material.clone(),
                    });
            }
            // HairAlpha.mat's later passes draw the same mesh as children of the first.
            if variant == f32::from(paragon_core::rendering::material_instance::HAIR_VARIANT) {
                let later = loader.later_passes(&mesh.material);
                edges = loader.hair_passes(material, &later);
            }
            // Only body shaders read gore by model-space coordinates. The face uses UVs.
            if !matches!(variant as u8, 3 | 4 | 6 | 7 | 8) {
                handle = loader.gore_coordinates(&handle);
            }
        }
        let skin = skinned.then(|| {
            let bones = model.bones();
            let mut joints = Vec::with_capacity(mesh.bones_used.len());
            let mut inverse = Vec::with_capacity(mesh.bones_used.len());
            for &bone in &mesh.bones_used {
                let joint = usize::try_from(bone)
                    .ok()
                    .and_then(|b| bones.get(b).copied().flatten())
                    .unwrap_or(i);
                let (entity, rest) = spawned[joint];
                joints.push(entity);
                inverse.push(rest.inverse() * mesh_rest);
            }
            SkinnedMesh {
                inverse_bindposes: bindposes.add(SkinnedMeshInverseBindposes::from(inverse)),
                joints,
            }
        });
        let edge_mesh = (!edges.is_empty()).then(|| handle.clone());
        let casts_shadow = !assembly.sky_dome
            && paragon_core::rendering::shadow_partition::casts_into_sun_maps(
                paragon_core::rendering::shadow_partition::CasterSource::Model,
                mesh.casts_shadow,
            )
            && loader.supports_shadow_group(&mesh.material);
        // An edge pass skins by the same bones as its mesh node.
        if let Some(edge_mesh) = edge_mesh {
            for (at, pass) in edges.into_iter().enumerate() {
                let mut over = commands.spawn_empty();
                let base = (
                    Name::new(format!("{} pass {}", node.name, at + 2)),
                    Transform::default(),
                    Visibility::default(),
                    ChildOf(mesh_entity),
                    Mesh3d(edge_mesh.clone()),
                );
                let pass_materials = PathMaterials {
                    vanilla: Vanilla::Character(pass),
                    instance: None,
                };
                if let Some(skin) = &skin {
                    crate::render::render_path::insert_rendered_mesh(
                        &mut over,
                        (base, skin.clone(), bevy::camera::visibility::DynamicSkinnedMeshBounds),
                        pass_materials,
                        None,
                        false,
                    );
                } else {
                    crate::render::render_path::insert_rendered_mesh(&mut over, base, pass_materials, None, false);
                }
                if mesh.cut_away {
                    over.insert(crate::camera::cutoff::CutAway);
                }
            }
        }
        let mut entity = commands.entity(mesh_entity);
        if let Some(skin) = skin {
            crate::render::render_path::insert_rendered_mesh(
                &mut entity,
                (Mesh3d(handle), skin, bevy::camera::visibility::DynamicSkinnedMeshBounds),
                materials,
                None,
                casts_shadow,
            );
        } else {
            crate::render::render_path::insert_rendered_mesh(
                &mut entity,
                Mesh3d(handle),
                materials,
                None,
                casts_shadow,
            );
        }
        if mesh.cut_away {
            entity.insert(crate::camera::cutoff::CutAway);
        }
        if let Some(face_head) = face_head {
            entity.insert(face_head);
        }
    }
    drawn
}
