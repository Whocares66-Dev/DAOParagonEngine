use super::{Assembly, materials::ModelMaterials};
use crate::render::render_path::Vanilla;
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
        owner_prop,
        ..lighting.clone()
    });
    let lighting = flagged.as_ref().unwrap_or(lighting);

    let model_materials = ModelMaterials::new(assembly, file, nodes);
    let multi_mesh = nodes
        .iter()
        .filter(|n| n.mesh.is_some() || n.kind == paragon_assets::NodeKind::Cloth)
        .count()
        > 1;
    let mut drawn = 0;
    let mut key = String::new();
    for (i, (node, &(mesh_entity, mesh_rest))) in nodes.iter().zip(spawned).enumerate() {
        if node.kind == paragon_assets::NodeKind::Cloth
            && let Some(cloth) = model.source.cloth(i)
        {
            let shapes = crate::render::cloth::cloth_shapes_for_node(nodes, i, model.phy_shapes(loader.install, file));
            let shape_held = crate::render::cloth::shape_held_vertices(&cloth, &shapes);
            let mut entity = commands.entity(mesh_entity);
            if loader.spawn_cloth(&mut entity, &cloth, lighting, shape_held, assembly.sky_dome) {
                if multi_mesh {
                    entity.insert(crate::render::draw_order::SortSubOrder(i as u32));
                }
                drawn += 1;
            }
            continue;
        }
        let Some(mesh) = &node.mesh else { continue };
        // `ObjectNodeMeshBlueprint::Instantiate` (0x0057D010) instantiates `ObjectNodeVFXMesh` only to copy
        // `vfxColor` into `context->externalColor` (`ObjectNodeVFXMesh::RenderPasses` 0x0055AAD0); the shader
        // itself is always chosen from the `.mao` (`ObjectNodeMesh::CreateMaterialInstance` 0x0055A050). When
        // `skip_vfx_meshes` is set (projectiles and bare cutscene models that also run `ModelEffect`), skip only
        // meshes whose pixel shader the VFX mesh pass (`DaoVfxMesh`) draws so `is_vfx_mesh` nodes with lit surface
        // materials (`Static.mat`, `Prop.mat`, `Weapon.mat`) still render here.
        if assembly.skip_vfx_meshes && {
            let lower = mesh.material.to_ascii_lowercase();
            let key = lower.strip_suffix(".mao").unwrap_or(&lower);
            loader
                .object(key)
                .is_some_and(|o| crate::render::vfx::materials::is_vfx_mesh_shader(&o.pixel_shader))
        } {
            continue;
        }
        let Some((mut handle, _, _)) = loader.chunk_retained(model.mesh_file_for(i), &mesh.chunk, false) else {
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
        let skinned = !mesh.bones_used.is_empty();
        if !skinned {
            handle = loader.unskinned(&handle);
        }
        drawn += 1;
        if !is_stump(&node.name) {
            drawn_meshes.push(mesh_entity);
        }

        let overrides = model_materials.for_mesh(loader, &mesh.material, &node.name, node_key);
        let (materials, mut source) = loader.bind_material(&mesh.material, None, lighting, overrides, shared_lighting);
        handle = source.model_mesh(loader, handle, skinned);
        let mut face_head = None;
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
        let casts_shadow = !assembly.sky_dome
            && paragon_core::rendering::shadow_partition::casts_into_sun_maps(
                paragon_core::rendering::shadow_partition::CasterSource::Model,
                mesh.casts_shadow,
            )
            && loader.supports_shadow_group(&mesh.material);
        source.spawn_passes(
            loader,
            commands,
            super::super::live_material::PassMesh {
                parent: mesh_entity,
                mesh: &handle,
                skin: skin.as_ref(),
                name: &node.name,
                cut_away: mesh.cut_away,
                layers: None,
            },
        );
        let mut entity = commands.entity(mesh_entity);
        let mesh_handle = handle.clone();
        if let Some(skin) = skin {
            crate::render::render_path::insert_rendered_mesh(
                &mut entity,
                (Mesh3d(handle), skin, bevy::camera::visibility::DynamicSkinnedMeshBounds),
                materials,
                casts_shadow,
            );
        } else {
            crate::render::render_path::insert_rendered_mesh(&mut entity, Mesh3d(handle), materials, casts_shadow);
        }
        source.attach(&mut entity, mesh_handle);
        if multi_mesh {
            entity.insert(crate::render::draw_order::SortSubOrder(i as u32));
        }
        if mesh.cut_away {
            entity.insert(crate::camera::cutoff::CutAway);
        }
        // A mesh its model makes hidden has its node's flag 0x400 set as it is made (0x0057D010): the flag the
        // HideNode and ShowNode clip events set and clear, so it is held the same way and a level-of-detail switch
        // leaves it hidden. Bevy's visibility is inherited, so the nodes under it are hidden with it, where the exe's
        // flag is the one node's.
        if model.default_hidden(i) {
            entity.insert((Visibility::Hidden, crate::creature::model_lod::NodeHidden(true)));
        }
        if let Some(face_head) = face_head {
            entity.insert(face_head);
        }
    }
    drawn
}
