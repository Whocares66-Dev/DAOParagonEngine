//! Instantiate an effect's hierarchy, meshes, lights, and emitter simulations.
use super::hooks::{copy_counts, hooks_of, hooks_pair};
use crate::render::material::effects::{ATTRIBUTE_VFX_BINORMAL, ATTRIBUTE_VFX_FRAME};
use crate::render::material::static_mesh::StaticInstance;
use crate::render::render_path::Vanilla;
use crate::render::vfx::asset::{EffectAsset, EffectMeshMaterial};
use crate::render::vfx::emitter::EmitterSim;
use crate::render::vfx::materials::{SpawnResources, VfxMaterial};
use crate::render::vfx::playing::{VfxMeshNode, VisualEffect, life_of, node_of};
use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use paragon_core::game::effects::paperdoll::{PaperEmitter, paper_emitter};
use paragon_core::rendering::lights::effect::LightSim;
use std::sync::Arc;

/// Marks a visual-effect mesh node (`mshh`, drawn with [`crate::render::material::effects::DaoVfxMesh`])
/// attached beneath a figure so figure-mesh readiness checks and paperdoll/portrait cloning skip it.
#[derive(Component)]
pub(crate) struct EffectVisualMesh;

/// Marks a `VFXChunkyDD` (`DistortionMaskDiffuse.mat::VFXChunkyDistortionDiffuse`) mesh entity so figure lighting
/// (`render/lights/figures.rs`) supplies its room reflection cubemap, sun, and point lights.
#[derive(Component)]
pub(crate) struct ChunkyDistortionMesh;

fn spawn_hidden_mesh(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    name: String,
    raw_mesh: Option<Mesh>,
    level_root: Entity,
    draw: impl Bundle,
) -> (Entity, Handle<Mesh>) {
    let base = (
        Name::new(name),
        Transform::IDENTITY,
        Visibility::Hidden,
        NoFrustumCulling,
        Aabb::default(),
        crate::render::draw_order::SortOrigin::BoundsCenter,
        ChildOf(level_root),
    );
    if let Some(mesh) = raw_mesh {
        let mesh = meshes.add(mesh);
        let entity = commands.spawn((base, Mesh3d(mesh.clone()), draw)).id();
        (entity, mesh)
    } else {
        (commands.spawn((base, draw)).id(), Handle::default())
    }
}

/// Suppress the emitter before allocating either its particle mesh or its optional splat mesh.
#[derive(Clone, Copy)]
pub(crate) enum EmitterFilter {
    Paperdoll,
    HooklessWeapon,
}

/// An effect's nodes spawned on its owner: the whole at the owner (a crust-attached one's is then moved to
/// the owner's GOB, [`super::hooks::bind_effect_root`] 0x00543BD0), a crust row's hooks under the owner's hooks of their ids,
/// taking their place (`NodeAttachDependency`, 0x0079D690); and each sprite emitter's drawing
/// under the level's root. `scale` is the model's (its size's ratio, 0x007E9C40). Where the pairing is refused
/// ([`hooks_pair`]) no copy is given a dependency (0x0056302C skips them all), and each stays in the effect where
/// `Instantiate` (0x005B3080) made it: under its item's parent, below the crust node that holds the copies, which
/// carries the item's transform as each copy does (`InitNode` 0x00572230 at 0x005B30E0 and 0x005B31BF), so twice.
#[expect(clippy::too_many_arguments, reason = "effect instantiation inputs")]
pub(crate) fn spawn_effect(
    commands: &mut Commands,
    mut res: SpawnResources<'_>,
    asset: Arc<EffectAsset>,
    owner: Entity,
    owner_hooks: &[(u8, Entity)],
    level_root: Entity,
    filter: Option<EmitterFilter>,
    scale: f32,
) -> VisualEffect {
    let skip_emitters = res.settings.map_or(&[][..], |s| s.graphics.vfx_skip.as_slice());
    let root = commands
        .spawn((
            Name::new(format!("vfx {}", asset.row.label)),
            Transform::from_scale(Vec3::splat(scale)),
            Visibility::default(),
            ChildOf(owner),
        ))
        .id();
    let crust = asset.row.crust;
    let counts = crust.then(|| copy_counts(&asset.effect.items, true, |id| hooks_of(owner_hooks, id).count()));
    let copies = |item: usize| counts.as_ref().map_or(1, |counts| counts[item]);
    let paired = !crust || hooks_pair(&asset.effect.items, owner_hooks);
    let mut nodes: Vec<Entity> = Vec::with_capacity(asset.effect.items.len());
    let mut extra_nodes: Vec<(usize, usize, Entity)> = Vec::new();
    let mut rest = Vec::with_capacity(asset.effect.items.len());
    for (at, item) in asset.effect.items.iter().enumerate() {
        let own = Transform {
            translation: Vec3::from_array(item.translation),
            rotation: Quat::from_array(item.rotation).normalize(),
            scale: Vec3::splat(item.scale),
        };
        let hook_id = item.crust_hook.filter(|_| crust);
        // A node with no copy (no hook of its id on the owner) is kept as a bare node at the root, to keep the items'
        // indices; nothing is drawn from it.
        for copy in 0..copies(at).max(1) {
            let (parent, transform) = match hook_id {
                Some(_) if !paired => (
                    item.parent.and_then(|p| nodes.get(p).copied()).unwrap_or(root),
                    own * own,
                ),
                Some(id) => match hooks_of(owner_hooks, id).nth(copy) {
                    Some(hook) => (hook, Transform::from_scale(Vec3::splat(scale))),
                    None => (root, own),
                },
                None => (
                    item.parent
                        .and_then(|p| node_of(&nodes, &extra_nodes, p, copy))
                        .unwrap_or(root),
                    own,
                ),
            };
            let node = commands
                .spawn((
                    Name::new(item.name.clone()),
                    transform,
                    Visibility::default(),
                    ChildOf(parent),
                ))
                .id();
            if copy == 0 {
                rest.push(transform);
                nodes.push(node);
            } else {
                extra_nodes.push((at, copy, node));
            }
        }
    }
    // Its meshes, each under its node, so the clips' transforms carry it: VFX meshes keep their rest colour for
    // animated MaterialColor, while lit surface meshes (`EffectMeshMode::All`, e.g. Entropy Root `fxa_ent_rt_c`) go
    // through `insert_rendered_mesh` so they render lit under the scene's lighting and follow crust-hook copies.
    let mut vfx_meshes = Vec::new();
    for m in &asset.meshes {
        for copy in 0..copies(m.item) {
            let Some(node) = node_of(&nodes, &extra_nodes, m.item, copy) else {
                continue;
            };
            let base = (
                Name::new(format!("mesh {}", asset.effect.items[m.item].name)),
                EffectVisualMesh,
                Transform::IDENTITY,
                ChildOf(node),
            );
            match &m.material {
                EffectMeshMaterial::Vfx {
                    material,
                    material_colour,
                    distortion,
                    chunky_dd,
                } => {
                    let mut spawned = commands.spawn((base, Mesh3d(m.mesh.clone()), MeshMaterial3d(material.clone())));
                    if let Some(distortion) = distortion {
                        spawned.insert(crate::render::distortion_mask::DistortionDraw(distortion.clone()));
                    }
                    if *chunky_dd {
                        spawned.insert(ChunkyDistortionMesh);
                    }
                    let entity = spawned.id();
                    if material_colour.is_some() {
                        vfx_meshes.push(VfxMeshNode {
                            item: m.item,
                            entity,
                            own: None,
                        });
                    }
                }
                EffectMeshMaterial::Surface { material, casts_shadow } => {
                    // Allocate a `StaticInstances` tag for `Vanilla::Static` effect meshes so `fill_figures` lights
                    // crust-attached `Static.mat`/`Prop.mat` meshes (e.g. Entropy Root, Leliana's lute) with room
                    // probe irradiance and point lights, and clone mutable lit material handles per spawned copy so
                    // multiple figures never clobber one another's sun, cubemap, or character lights.
                    let (material, tag) = match material {
                        Vanilla::Static(handle) => {
                            let handle = res
                                .statics
                                .as_deref_mut()
                                .and_then(|store| store.get(handle).cloned().map(|cloned| store.add(cloned)))
                                .unwrap_or_else(|| handle.clone());
                            let tag = res
                                .static_instances
                                .as_deref_mut()
                                .map(|instances| instances.add_indexed(StaticInstance::default(), std::iter::empty()));
                            (Vanilla::Static(handle), tag)
                        }
                        Vanilla::Character(handle) => {
                            let handle = res
                                .characters
                                .as_deref_mut()
                                .and_then(|store| store.get(handle).cloned().map(|cloned| store.add(cloned)))
                                .unwrap_or_else(|| handle.clone());
                            (Vanilla::Character(handle), None)
                        }
                        other => (other.clone(), None),
                    };
                    let mut entity = commands.spawn(base);
                    crate::render::render_path::insert_rendered_mesh(
                        &mut entity,
                        Mesh3d(m.mesh.clone()),
                        crate::render::render_path::PathMaterials::new(material, tag),
                        *casts_shadow,
                    );
                }
            }
        }
    }
    let mut lights = Vec::new();
    for (i, item) in asset.effect.items.iter().enumerate() {
        let Some(light) = item.light.as_ref() else { continue };
        for copy in 0..copies(i) {
            lights.push(LightSim {
                item: i,
                copy,
                colour: light.colour,
                radius: light.radius,
                domain: light.affect_domain,
                tint: asset
                    .tint
                    .filter(|_| light.use_variation_tint)
                    .map_or([1.0; 4], |tint| tint.to_array()),
                wave: (
                    light.intensity_variation,
                    light.intensity_period,
                    light.intensity_period_delta,
                ),
                intensity: 1.0,
            });
        }
    }
    let mut emitters = Vec::new();
    for (i, item) in asset.effect.items.iter().enumerate() {
        let Some(emitter) = asset.emitter(i) else { continue };
        let Some(Some(material)) = asset.materials.get(i) else {
            continue;
        };
        match filter {
            Some(EmitterFilter::HooklessWeapon) => break,
            Some(EmitterFilter::Paperdoll) if paper_emitter(emitter.kind) == PaperEmitter::Hidden => continue,
            _ => {}
        }
        if skip_emitters.iter().any(|name| name.eq_ignore_ascii_case(&item.name)) {
            continue;
        }
        // Any pass requesting vertex stream 6 (Pass 0 distortion or Pass 1 of DistortionMaskDiffuse) needs tangents
        // (`ObjectNodeEmitterSprite::InitializeDrawBatch` 0x00553C90).
        let tangents = material.needs_tangents();
        let target = crate::render::vfx::emitter::resolve_target(&asset.effect, &emitter.target_name);
        for copy in 0..copies(i) {
            let name = format!("particles {}", item.name);
            let (mesh_entity, mesh) = match material {
                VfxMaterial::Sprite { sprite, distortion } => {
                    let (entity, mesh) = spawn_hidden_mesh(
                        commands,
                        res.meshes,
                        name,
                        Some(emitter_mesh()),
                        level_root,
                        (
                            crate::render::draw_order::SortSubOrder(i as u32),
                            MeshMaterial3d(sprite.clone()),
                        ),
                    );
                    if let Some(distortion) = distortion {
                        commands
                            .entity(entity)
                            .insert(crate::render::distortion_mask::DistortionDraw(distortion.clone()));
                    }
                    (entity, mesh)
                }
                VfxMaterial::Distortion(m) => spawn_hidden_mesh(
                    commands,
                    res.meshes,
                    name,
                    Some(emitter_mesh()),
                    level_root,
                    crate::render::distortion_mask::DistortionDraw(m.clone()),
                ),
                // Its own entities draw it ([`crate::render::vfx::emitter::mesh_particles::draw_mesh_particles`]).
                VfxMaterial::Mesh(..) => spawn_hidden_mesh(commands, res.meshes, name, None, level_root, ()),
            };
            let splat_mesh = asset.splat_materials.get(i).and_then(Option::as_ref).map(|material| {
                spawn_hidden_mesh(
                    commands,
                    res.meshes,
                    format!("splats {}", item.name),
                    Some(empty_mesh()),
                    level_root,
                    MeshMaterial3d(material.clone()),
                )
            });
            emitters.push(EmitterSim {
                scratch: Default::default(),
                splat_scratch: Default::default(),
                sim: paragon_core::rendering::emitter::sim::EmitterSim::new(i, copy, emitter, tangents, target),
                chunky: Vec::new(),
                splat_mesh,
                mesh_entity,
                mesh,
                pending_frame: None,
            });
        }
    }
    let life = life_of(&asset, false);
    VisualEffect {
        nodes,
        extra_nodes,
        rest,
        scale,
        lights,
        vfx_meshes,
        emitters,
        ..VisualEffect::new(asset, life, root, owner)
    }
}

fn empty_mesh() -> Mesh {
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32; 2]; 4])
        .with_inserted_attribute(ATTRIBUTE_VFX_FRAME, vec![[0.0f32; 2]; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0f32; 4]; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 0.0, 1.0]; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, vec![[1.0f32, 0.0, 0.0, 1.0]; 4])
        .with_inserted_indices(Indices::U32(vec![0, 1, 2, 2, 3, 0]))
}

/// An emitter's quads' mesh: [`empty_mesh`] with the binormal its fill writes (the 68-byte vertex's,
/// `SetParticleVertexTangent` 0x005506B0).
fn emitter_mesh() -> Mesh {
    empty_mesh().with_inserted_attribute(ATTRIBUTE_VFX_BINORMAL, vec![[0.0f32, 1.0, 0.0]; 4])
}
