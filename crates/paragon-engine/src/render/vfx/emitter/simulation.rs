//! Update and draw each effect's emitters once the frame's transforms are ready.

use super::fill::write_quads;
use super::mesh_particles::draw_mesh_particles;
use super::splats::draw_splats;
use super::{EmitterDraw, EmitterScratch, Lcg, node_frame, pose, scene::world_shape, show};
use crate::render::render_path::PathCamera;
use crate::render::vfx::materials::VfxMaterial;
use crate::render::vfx::playing::{VisualEffect, node_of};
use crate::render::vfx::start::BoundShape;
use crate::scripting::Draws;
use crate::vector::ToCore;
use crate::world::level::LevelRoot;
use bevy::camera::primitives::{Frustum, Sphere};
use bevy::camera::visibility::RenderLayers;
use bevy::ecs::entity::EntityHashSet;
use bevy::prelude::*;
use paragon_core::game::{combat::CreatureData, party::PartyData};
use paragon_core::rendering::emitter::{
    blueprint::NodeKind,
    emitter_cutoff_opacity,
    instancing::Target,
    orientation::Eye,
    sim::{Frame, ParticleScene, WorldShape},
};
use paragon_core::world::state::object::{Object, ObjectType, model_state::ModelState};
use paragon_core::world::state::object_table::Objects;
use std::cell::Cell;

thread_local! {
    // The piped systems pass the owned set on the same thread.
    static SILENT_EFFECTS: Cell<Option<EntityHashSet>> = const { Cell::new(None) };
}

/// The effects whose holder does not emit, read over the rules for [`simulate_emitters`]: the Object's emit bit, which
/// the game writes (`CCObject::ApplyShownInRoomFlag` 0x0069A7A0 and its kin; core's `holder_emits`), of the object the
/// effect is held by, or of the object drawn by its owner.
pub(crate) fn silent_effects(
    table: Res<Objects>,
    party: Res<PartyData>,
    effects: Query<(Entity, &VisualEffect)>,
    drawings: Query<&Draws>,
    holders: Query<(&Object, Option<&ModelState>, Option<&CreatureData>)>,
) -> EntityHashSet {
    let mut silent = SILENT_EFFECTS.take().unwrap_or_default();
    for (entity, effect) in &effects {
        let holder = match effect.key {
            Some((id, _)) => table.entity(id),
            None => drawings.get(effect.owner).ok().map(|draws| draws.0),
        };
        let Some((object, model, creature)) = holder.and_then(|holder| holders.get(holder).ok()) else {
            continue;
        };
        let shown = model.is_some_and(|model| model.shown_in_room);
        let emits = match object.kind {
            ObjectType::Creature => {
                shown
                    && (party.membership.active().contains(&object.id)
                        || creature.is_none_or(|creature| creature.concealment.stealth_mode == 0))
            }
            ObjectType::Placeable => shown,
            _ => true,
        };
        if !emits {
            silent.insert(entity);
        }
    }
    silent
}

/// The cameras of the scenes apart from the world's: each active 3D camera that draws layers of its own (the
/// paperdoll's figure camera, `ui::paperdoll::view`).
type ApartCameras<'w, 's> = Query<
    'w,
    's,
    (
        &'static GlobalTransform,
        Option<&'static Frustum>,
        &'static Camera,
        &'static RenderLayers,
    ),
    (With<Camera3d>, Without<PathCamera>),
>;

/// The camera of the scene an effect stands in, where that is not the world's: the game keeps the paperdoll's figure
/// in a scene of its own, whose emitters its own camera sees, fades and faces. Here such a figure's copies stand in
/// the level, far from the world camera, on layers only their scene's camera draws (`ui::paperdoll::vfx` puts each
/// emitter's mesh on them), so an effect whose first emitter's mesh is on layers the world camera does not draw is
/// its scene's camera's: the first active one drawing those layers. None for an effect the world camera draws, and
/// for one no camera does.
fn apart_camera<'a>(
    effect: &VisualEffect,
    world_layers: &RenderLayers,
    layers: &Query<&RenderLayers>,
    cameras: &'a ApartCameras,
) -> Option<(&'a GlobalTransform, Option<&'a Frustum>)> {
    let on = layers.get(effect.emitters.first()?.mesh_entity).ok()?;
    if world_layers.intersects(on) {
        return None;
    }
    cameras
        .iter()
        .find(|(_, _, camera, drawn)| camera.is_active && drawn.intersects(on))
        .map(|(at, frustum, _, _)| (at, frustum))
}

/// The scene's emitter manager (`EmitterManager::BeginUpdate` 0x0046E040 and the scene's distance fades,
/// `EclipseUmbraScene::UpdateEmitters` 0x00467380), after the frame's transforms are propagated: for each emitter of
/// each effect, its frame gathered, core's update and fill asked, and what they give drawn; an effect
/// [`silent_effects`] found does not emit. The eye and the frustum are the world camera's, but for an effect of
/// another scene ([`apart_camera`]), whose camera's they are.
pub(crate) fn simulate_emitters(
    In(mut silent): In<bevy::ecs::entity::EntityHashSet>,
    mut commands: Commands,
    mut effects: Query<(Entity, &mut VisualEffect)>,
    globals: Query<&GlobalTransform>,
    parents: Query<&ChildOf>,
    roots: Query<(Entity, &GlobalTransform), With<LevelRoot>>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut draw: EmitterDraw,
    cameras: Query<(&GlobalTransform, Option<&RenderLayers>), With<PathCamera>>,
    frusta: Query<&Frustum, With<PathCamera>>,
    (apart_cameras, layers): (ApartCameras, Query<&RenderLayers>),
    (mut visibility, inherited, mut transforms): (
        Query<&mut Visibility>,
        Query<&InheritedVisibility>,
        Query<&mut Transform>,
    ),
    mut random: ResMut<Lcg>,
    real: Res<Time<Real>>,
    physics: Option<Res<crate::movement::ground::PhysicsStep>>,
    cutoff: Res<crate::camera::cutoff::RoofFade>,
) {
    let (Ok((root_entity, root)), Ok((camera, world_layers))) = (roots.single(), cameras.single()) else {
        silent.clear();
        SILENT_EFFECTS.set(Some(silent));
        return;
    };
    let world_layers = world_layers.unwrap_or_default();
    let EmitterDraw {
        budget,
        gpu,
        mesh_materials,
        meshes,
        writes,
        bounds,
        teleports,
        quality,
        scratch,
    } = &mut draw;
    let lod_distances = paragon_core::rendering::shadow_maps::emitter_lod_distances(
        quality
            .as_ref()
            .map_or(paragon_core::rendering::shadow_maps::DETAIL_MOST, |q| q.0.detail()),
    );
    let EmitterScratch { teleported } = &mut **scratch;
    teleported.clear();
    teleported.extend(teleports.read().map(|t| t.0));
    budget.next_frame();
    let gpu_ready = gpu.as_mut().is_some_and(|gpu| gpu.begin_frame(meshes));
    let walk = ground.as_deref();
    let to_level = root.affine().inverse();
    let eye_of = |camera: &GlobalTransform| {
        let eye_affine = to_level * camera.affine();
        Eye {
            at: Vec3::from(eye_affine.translation).core(),
            forward: eye_affine.transform_vector3(Vec3::NEG_Z).normalize_or_zero().core(),
            up: eye_affine.transform_vector3(Vec3::Y).normalize_or_zero().core(),
            right: eye_affine.transform_vector3(Vec3::X).normalize_or_zero().core(),
        }
    };
    let world_eye = eye_of(camera);
    let world_frustum = frusta.single().ok();
    let real_seconds = real.delta_secs();
    let physics_seconds = physics.as_ref().map_or(0.0, |p| p.seconds());
    let cutoff_shown = cutoff.shown;
    // Advance the frame RNG once and derive a deterministic per-effect seed so parallel simulation order never
    // alters particle randomness.
    let frame_seed = random.0.0.wrapping_mul(214_013).wrapping_add(2_531_011);
    random.0.0 = frame_seed;

    // Phase 1: parallel per-effect transform gathering, particle physics simulation, and distance fade across
    // ComputeTaskPool. Each worker owns reusable shape scratch buffers; all ECS reads are immutable.
    let silent_ref = &silent;
    let teleported_ref = &*teleported;
    effects.par_iter_mut().for_each_init(
        || (Vec::<WorldShape>::new(), Vec::<WorldShape>::new()),
        |(world_shapes, followed_shapes), (effect_entity, mut effect)| {
            let effect = &mut *effect;
            if effect.emitters.is_empty() {
                return;
            }
            let shown = inherited.get(effect.root).map_or(true, |v| v.get())
                && effect
                    .cutscene_actor
                    .is_none_or(|actor| inherited.get(actor).map_or(true, |v| v.get()));
            if !shown {
                for sim in &mut effect.emitters {
                    sim.pending_frame = None;
                }
                return;
            }
            let in_level = |entity: Entity| globals.get(entity).ok().map(|g| to_level * g.affine());
            let (eye, frustum) = apart_camera(effect, world_layers, &layers, &apart_cameras)
                .map_or((world_eye, world_frustum), |(at, frustum)| (eye_of(at), frustum));
            let seen = effect_seen(effect, frustum, &globals);
            let asset = &*effect.asset;
            // The Object's emit bit, which the game writes (`CCObject::ApplyShownInRoomFlag` 0x0069A7A0 and its kin).
            let emit = !silent_ref.contains(&effect_entity);
            let level_shape =
                |b: &BoundShape| -> Option<WorldShape> { Some(world_shape(in_level(b.node)? * b.local, b)) };
            followed_shapes.clear();
            if effect.emitters.iter().any(|sim| {
                asset
                    .emitter(sim.item())
                    .is_some_and(|e| e.attachment.is_some() && e.spawn_volume.is_none())
            }) {
                followed_shapes.extend(effect.followed.iter().filter_map(level_shape));
            }
            // The cutoff's walk (0x004670C0) sets the emitters' opacity to the scene's cutoff for an owner with
            // Object flag bit 8 (DAOLib dev/CAMERA.md, "The cutoff").
            let opacity = effect.opacity * emitter_cutoff_opacity(effect.cut_away, cutoff_shown);
            // The Object's orientation (`Object::GetOrientation` 0x0054F720): its model's root's turn in the level.
            let root_pose = in_level(effect.root);
            let orientation = root_pose.map_or(Quat::IDENTITY, |a| a.to_scale_rotation_translation().1);
            let is_teleported = teleported_ref.contains(&effect.owner);
            let mixed = u64::from(frame_seed) ^ effect_entity.to_bits().wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let mut local_rng = paragon_core::rendering::emitter::sim::Lcg(((mixed >> 32) ^ mixed) as u32);
            let scene = walk.map(|g| g as &dyn ParticleScene);

            for sim in &mut effect.emitters {
                sim.pending_frame = None;
                let Some(emitter) = asset.emitter(sim.item()) else {
                    continue;
                };
                // Type 1 binds the owner's own shapes; type 4 a crust effect's hook bone's (0x0054B760), else the
                // shapes of the actor the owner follows (0x00548A70).
                let crust_bone = effect
                    .bones
                    .get(sim.item())
                    .and_then(|bones| bones.get(sim.copy()))
                    .and_then(Option::as_deref)
                    .map(|bone| {
                        effect
                            .shapes
                            .iter()
                            .filter(move |b| b.shape.node.eq_ignore_ascii_case(bone))
                            .filter_map(level_shape)
                    });
                // The owner's shapes its own rules take (`BindEmittersToPhysics` 0x0054DD80), where they stand now.
                world_shapes.clear();
                if emitter.attachment.is_some()
                    && emitter.spawn_volume.is_none()
                    && let Some(item) = asset.effect.items.get(sim.item())
                {
                    world_shapes
                        .extend(BoundShape::bind_emitters_to_physics(item, &effect.shapes).filter_map(level_shape));
                }
                sim.bind_attachment_shapes(emitter, world_shapes, crust_bone, followed_shapes);
                // A node that is gone (a hook on a part taken off) leaves nothing to draw from: its last quads are
                // hidden in the draw phase.
                let node = node_of(&effect.nodes, &effect.extra_nodes, sim.item(), sim.copy());
                let Some(now) = node.and_then(in_level) else {
                    continue;
                };
                // The carrying frame by ParticleInheritance: 1 the emitter, 2 its parent, 3 the model's root.
                let carrier = match (emitter.particle_inheritance, node) {
                    (2, Some(n)) => parents.get(n).ok().map(ChildOf::parent).and_then(in_level),
                    (3, _) => root_pose,
                    _ => None,
                }
                .unwrap_or(now);
                // Where its target is (resolved when the effect was made): the world's origin where its node is
                // missing.
                let target = match sim.target() {
                    Target::Untargeted => None,
                    Target::Origin => Some(Vec3::ZERO),
                    Target::Node(i) => Some(
                        node_of(&effect.nodes, &effect.extra_nodes, i, sim.copy())
                            .and_then(in_level)
                            .map_or(Vec3::ZERO, |a| Vec3::from(a.translation)),
                    ),
                };
                let frame = Frame {
                    step: effect.step,
                    real_seconds,
                    physics_seconds,
                    node: node_frame(now),
                    carrier: pose(carrier),
                    orientation: orientation.core(),
                    target: target.map(ToCore::core),
                    emit,
                    seen,
                    opacity,
                    teleported: is_teleported,
                    presimulate: effect.presimulate,
                    eye,
                    scale: effect.scale,
                };
                sim.update(emitter, &frame, scene, &mut local_rng);
                // The distance fade, by the frame's real seconds toward its LOD's reach.
                let reach = lod_distances
                    .get(emitter.lod as usize)
                    .or(lod_distances.last())
                    .copied()
                    .unwrap_or_default();
                sim.fade_by_distance(real_seconds, eye.at, reach);
                sim.pending_frame = Some((frame, reach, Vec3::from(now.translation)));
            }
        },
    );

    // Phase 2: serial apply to Bevy meshes, GPU emitter slots, visibility, and Aabb bounds.
    for (effect_entity, mut effect) in &mut effects {
        let effect = &mut *effect;
        if effect.emitters.is_empty() {
            continue;
        }
        let asset = &*effect.asset;
        for sim in &mut effect.emitters {
            let Some(emitter) = asset.emitter(sim.item()) else {
                continue;
            };
            let Some((frame, reach, node_origin)) = sim.pending_frame.take() else {
                show(&mut visibility, sim.mesh_entity, false);
                if let Some((splat_entity, _)) = sim.splat_mesh.as_ref() {
                    show(&mut visibility, *splat_entity, false);
                }
                for &(chunk_entity, _) in &sim.chunky {
                    show(&mut visibility, chunk_entity, false);
                }
                continue;
            };
            if let Some(aabb) = draw_splats(
                sim.sim.splats(),
                sim.sim.live().splat_colour,
                sim.splat_mesh.as_ref(),
                emitter,
                meshes,
                writes,
                &mut sim.splat_scratch,
                &mut visibility,
            ) && let Some((splat_entity, _)) = sim.splat_mesh.as_ref()
                && let Ok((mut current, _)) = bounds.get_mut(*splat_entity)
            {
                current.set_if_neq(aabb);
            }
            let material = asset.materials.get(sim.item()).and_then(Option::as_ref);
            if let Some(VfxMaterial::Mesh(chunks, base)) = material {
                let drawn_on = layers.get(sim.mesh_entity).ok();
                draw_mesh_particles(
                    &mut commands,
                    sim,
                    emitter,
                    chunks,
                    base,
                    // The emitter's opacity alone (no distance fade, 0x00583807).
                    frame.opacity,
                    asset.tint.filter(|_| emitter.use_variation_tint),
                    root_entity,
                    effect_entity,
                    drawn_on,
                    mesh_materials,
                    &mut visibility,
                    &mut transforms,
                );
                continue;
            }
            let written = if gpu_ready
                && sim.kind() == NodeKind::Sprite
                && matches!(material, Some(VfxMaterial::Sprite { .. } | VfxMaterial::Distortion(_)))
                && let Some(gpu) = gpu.as_mut()
            {
                let tangents = material.is_some_and(VfxMaterial::needs_tangents);
                gpu.draw(sim, emitter, &frame, reach, tangents, (meshes, &mut budget.0))
            } else {
                sim.sim
                    .fill(emitter, &frame, &mut budget.0)
                    .and_then(|quads| write_quads(&sim.mesh, quads, meshes, writes, &mut sim.scratch))
                    .map(|(aabb, _)| aabb)
            };
            // Sort the emitter by its node's level-space origin (`SODistanceSort::DistanceSquaredToEye`
            // 0x0046F470) rather than the fluctuating particle cloud midpoint, so co-located emitters
            // attached to the same bone (e.g. smoke + fire) never flip draw order as particles spawn.
            if let Some(aabb) = written
                && let Ok((mut current, mut origin)) = bounds.get_mut(sim.mesh_entity)
            {
                current.set_if_neq(aabb);
                origin.set_if_neq(crate::render::draw_order::SortOrigin::Node(node_origin));
            }
            show(&mut visibility, sim.mesh_entity, written.is_some());
        }
    }
    silent.clear();
    SILENT_EFFECTS.set(Some(silent));
}

/// Whether an effect's object was seen this frame: the flag 0x20 of the owner's flags that the emitters' update tests.
/// Each frame the scene clears it on every object (`ClearObjectsVisibleFlag` 0x00467000) and Umbra's visibility query
/// sets it on the owner of each node it reports visible (`EclipseUmbraCommander::command` 0x0045C8E0, command 0x30; an
/// emitter node's kind is 6, `GetKind` 0x00550030, not the 0x15 it skips). Paragon has the frustum alone (inferred,
/// #169), over a sphere about each emitter's node reaching its particles and a metre more. Without a camera it is seen.
fn effect_seen(effect: &VisualEffect, frustum: Option<&Frustum>, globals: &Query<&GlobalTransform>) -> bool {
    let Some(frustum) = frustum else { return true };
    effect.emitters.iter().any(|sim| {
        let Some(node) =
            node_of(&effect.nodes, &effect.extra_nodes, sim.item(), sim.copy()).and_then(|n| globals.get(n).ok())
        else {
            return false;
        };
        let sphere = Sphere {
            center: node.translation_vec3a(),
            radius: sim.reach() + 1.0,
        };
        frustum.intersects_sphere(&sphere, false)
    })
}

#[cfg(test)]
#[path = "simulation_tests.rs"]
mod tests;
