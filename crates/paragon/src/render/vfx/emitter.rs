//! The emitters of the effects, the app's side: the rules are core's (`paragon_core::rendering::emitter`: an emitter as
//! it runs, [`paragon_core::rendering::emitter::sim::EmitterSim`]); here are what it is drawn with (an emitter's meshes
//! and entities), the shared generator and budget as resources, and the system that runs every emitter each frame
//! ([`simulate_emitters`]): it gathers each emitter's [`Frame`] from Bevy's transforms, the camera and the world, asks
//! core to update it and to fill it, and draws what core gives back.

pub(crate) mod fill;
pub(crate) mod mesh_particles;
pub(crate) mod splats;
use crate::render::dynamic_mesh::VertexWrites;
use crate::render::material::effects::{DaoVfxMesh, compute::GpuVfx};
use crate::render::render_path::PathCamera;
use crate::render::vfx::emitter::fill::{QuadBudget, write_quads};
use crate::render::vfx::emitter::mesh_particles::draw_mesh_particles;
use crate::render::vfx::emitter::splats::draw_splats;
use crate::render::vfx::materials::VfxMaterial;
use crate::render::vfx::playing::{VisualEffect, node_of};
use crate::render::vfx::start::BoundShape;
use crate::scripting::{Draws, rules};
use crate::vector::ToCore;
use crate::world::level::LevelRoot;
use bevy::camera::primitives::{Aabb, Frustum, Sphere};
use bevy::ecs::entity::EntityHashSet;
use bevy::math::Affine3A;
use bevy::prelude::*;
use paragon_core::rendering::emitter::blueprint::{Emitter, NodeKind, ShapeKind};
use paragon_core::rendering::emitter::emitter_cutoff_opacity;
use paragon_core::rendering::emitter::instancing::Target;
use paragon_core::rendering::emitter::orientation::Eye;
use paragon_core::rendering::emitter::sim::{Frame, NodeFrame, ParticleScene, Pose, WorldShape, attachment_shapes};
use std::cell::Cell;

/// MSVC's `rand` as every emitter shares it (core's `Lcg`), as a resource.
#[derive(Resource, Default)]
pub(crate) struct Lcg(pub(crate) paragon_core::rendering::emitter::sim::Lcg);

/// An emitter as it runs and is drawn: core's emitter, and the entities and meshes its particles, mesh particles and
/// splats are drawn with.
pub(crate) struct EmitterSim {
    pub(crate) sim: paragon_core::rendering::emitter::sim::EmitterSim,
    /// A mesh emitter's particles as drawn, one entity each with a material of its own for its colour.
    pub(crate) chunky: Vec<(Entity, Handle<DaoVfxMesh>)>,
    /// The entity drawing its splats.
    pub(crate) splat_mesh: Option<(Entity, Handle<Mesh>)>,
    /// The entity drawing its quads, under the level's root.
    pub(crate) mesh_entity: Entity,
    pub(crate) mesh: Handle<Mesh>,
    pub(crate) scratch: fill::QuadScratch,
}

impl std::ops::Deref for EmitterSim {
    type Target = paragon_core::rendering::emitter::sim::EmitterSim;
    fn deref(&self) -> &Self::Target {
        &self.sim
    }
}

impl std::ops::DerefMut for EmitterSim {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.sim
    }
}

#[cfg(test)]
impl EmitterSim {
    /// The emitter of model node `item` with nothing born from it yet and nothing to draw it with, as the tests begin.
    pub(crate) fn bare(item: usize, emitter: &Emitter) -> Self {
        Self {
            sim: paragon_core::rendering::emitter::sim::EmitterSim::new(item, 0, emitter, false, Target::Untargeted),
            chunky: Vec::new(),
            splat_mesh: None,
            mesh_entity: Entity::PLACEHOLDER,
            mesh: Handle::default(),
            scratch: Default::default(),
        }
    }
}

/// The emitter blueprints of an effect's model, by item, as core reads them: each of the shim's made core's plain
/// struct of the same fields, once, where the effect is loaded.
pub(crate) fn blueprints(effect: &paragon_assets::Effect) -> Vec<Option<Emitter>> {
    effect.items.iter().map(|i| i.emitter.as_ref().map(blueprint)).collect()
}

/// One emitter's blueprint as core's.
pub(crate) fn blueprint(e: &paragon_assets::Emitter) -> Emitter {
    use paragon_core::rendering::emitter::blueprint as core;
    let age_key = |k: &paragon_assets::AgeKey| core::AgeKey {
        life_elapsed: k.life_elapsed,
        scale_x: k.scale_x,
        scale_y: k.scale_y,
        colour: k.colour,
    };
    Emitter {
        kind: e.kind,
        birth_rate: e.birth_rate,
        birth_rate_range: e.birth_rate_range,
        life: e.life,
        life_range: e.life_range,
        scale_range: e.scale_range,
        initial_speed: e.initial_speed,
        initial_speed_range: e.initial_speed_range,
        acceleration: e.acceleration,
        initial_rotation: e.initial_rotation,
        initial_rotation_range: e.initial_rotation_range,
        initial_rotation_speed: e.initial_rotation_speed,
        initial_rotation_speed_range: e.initial_rotation_speed_range,
        rotational_acceleration: e.rotational_acceleration,
        inv_movement_spread_update_delay: e.inv_movement_spread_update_delay,
        spawn_spread_x: e.spawn_spread_x,
        spawn_spread_y: e.spawn_spread_y,
        movement_spread_x: e.movement_spread_x,
        movement_spread_y: e.movement_spread_y,
        gravity_multiplier: e.gravity_multiplier,
        world_axis_acceleration: e.world_axis_acceleration,
        object_space_acceleration: e.object_space_acceleration,
        birth_rate_per_meter: e.birth_rate_per_meter,
        link_particles_together: e.link_particles_together,
        update_only_when_visible: e.update_only_when_visible,
        inherit_velocity_instead_of_pos: e.inherit_velocity_instead_of_pos,
        orientation_behavior: e.orientation_behavior,
        particle_inheritance: e.particle_inheritance,
        flipbook_type: e.flipbook_type,
        flipbook_frames_per_second: e.flipbook_frames_per_second,
        flipbook_rows: e.flipbook_rows,
        flipbook_columns: e.flipbook_columns,
        flipbook_random_start_frame: e.flipbook_random_start_frame,
        target_attraction: e.target_attraction,
        target_radius: e.target_radius,
        kill_particle_when_target_hit: e.kill_particle_when_target_hit,
        age_map_colour_multiplier: e.age_map_colour_multiplier,
        age_map_scale_x_multiplier: e.age_map_scale_x_multiplier,
        age_map_scale_y_multiplier: e.age_map_scale_y_multiplier,
        age_map: e.age_map.iter().map(age_key).collect(),
        spawn_volume: e.spawn_volume.as_ref().map(|v| core::SpawnVolume {
            kind: v.kind,
            within: v.within,
            invert_normals: v.invert_normals,
            normals_as_direction: v.normals_as_direction,
            radius: v.radius,
            cylinder_length: v.cylinder_length,
            cylinder_axis: v.cylinder_axis,
            box_min: v.box_min,
            box_max: v.box_max,
            points: v.points.clone(),
            indices: v.indices.clone(),
        }),
        uv_distribution_size: e.uv_distribution_size,
        lod: e.lod,
        use_variation_tint: e.use_variation_tint,
        attachment: e.attachment.map(|a| core::Attachment {
            kind: a.kind,
            surface: a.surface,
            use_normal: a.use_normal,
        }),
        is_physics_emitter: e.is_physics_emitter,
        bounciness: e.bounciness,
        friction: e.friction,
        mesh_up_axis: e.mesh_up_axis,
        mesh_roll_axis: e.mesh_roll_axis,
        spawn_direction_tracks_target: e.spawn_direction_tracks_target,
        can_particles_splat: e.can_particles_splat,
        splat_width: e.splat_width,
        splat: e.splat.as_ref().map(|s| core::Splat {
            material: s.material.clone(),
            width: s.width,
            height: s.height,
            samples_width: s.samples_width,
            samples_height: s.samples_height,
            orientation_range: s.orientation_range,
            life: s.life,
            flipbook_type: s.flipbook_type,
            flipbook_frames_per_second: s.flipbook_frames_per_second,
            flipbook_rows: s.flipbook_rows,
            flipbook_columns: s.flipbook_columns,
            flipbook_random_start_frame: s.flipbook_random_start_frame,
            hold_last_frame: s.hold_last_frame,
            colour_multiplier: s.colour_multiplier,
            age_map: s.age_map.iter().map(age_key).collect(),
        }),
        material: e.material.clone(),
        material_library: e.material_library.clone(),
        mesh_particle_model: e.mesh_particle_model.clone(),
        user_param_name: e.user_param_name.clone(),
        target_name: e.target_name.clone(),
    }
}

/// The target an emitter of item `item` of this effect's model is given when its model is made (core's
/// [`Target::resolve`], 0x00560370): looked for once, by name, among the model's nodes.
pub(crate) fn resolve_target(effect: &paragon_assets::Effect, emitter: &Emitter) -> Target {
    let items = &effect.items;
    let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
    let parents: Vec<Option<usize>> = items.iter().map(|i| i.parent).collect();
    Target::resolve(&names, &parents, |i| items[i].kind == "emtg", &emitter.target_name)
}

/// A shape's kind as core names it.
fn shape_kind(kind: paragon_assets::ShapeKind) -> ShapeKind {
    match kind {
        paragon_assets::ShapeKind::Sphere => ShapeKind::Sphere,
        paragon_assets::ShapeKind::Box => ShapeKind::Box,
        paragon_assets::ShapeKind::Capsule => ShapeKind::Capsule,
        paragon_assets::ShapeKind::Other => ShapeKind::Other,
    }
}

/// An emitter node's frame for core from where Bevy has it in the level: its matrix, and its turn as the node's
/// orientation.
pub(crate) fn node_frame(at: Affine3A) -> NodeFrame {
    NodeFrame {
        matrix: at.core(),
        orientation: at.to_scale_rotation_translation().1.core(),
    }
}

/// A carrying frame for core from where Bevy has its node in the level: its place and its turn.
pub(crate) fn pose(at: Affine3A) -> Pose {
    Pose {
        position: Vec3::from(at.translation).core(),
        orientation: at.to_scale_rotation_translation().1.core(),
    }
}

/// The level's collision as the particles and splats ask it.
impl ParticleScene for crate::movement::ground::Ground {
    fn particle_sweep(
        &self,
        from: paragon_core::math::Vec3,
        to: paragon_core::math::Vec3,
        radius: f32,
    ) -> Option<(paragon_core::math::Vec3, paragon_core::math::Vec3)> {
        Self::particle_sweep(self, from.to_array(), to.to_array(), radius).map(|(centre, normal)| {
            (
                paragon_core::math::Vec3::from_array(centre),
                paragon_core::math::Vec3::from_array(normal),
            )
        })
    }

    fn particle_touches(&self, at: paragon_core::math::Vec3, radius: f32) -> bool {
        Self::particle_touches(self, at.to_array(), radius)
    }

    fn splat_ground(&self, at: paragon_core::math::Vec3) -> Option<f32> {
        Self::splat_ground(self, at.to_array())
    }
}

/// An object placed with its emitters' motion frames reset (`SetPlaceTeleport`, Object slot 6, 0x00547940: the place,
/// then `UpdateMotionFrames(1)` on every emitter, so an emitter's previous frame is the new one and no particle is born
/// along the move; plain `SetPlace` leaves them). Sent for the object a script placed, which the level loader's placed
/// models do at their first step; that a script's SetPosition places by this and not by `SetPlace` is inferred.
#[derive(Message, Clone, Copy, Debug)]
pub struct PlaceTeleport(pub Entity);

#[derive(Default)]
struct EmitterScratch {
    teleported: EntityHashSet,
    shapes: Vec<WorldShape>,
    followed: Vec<WorldShape>,
}

thread_local! {
    // The piped systems pass the owned set on the same thread.
    static SILENT_EFFECTS: Cell<Option<EntityHashSet>> = const { Cell::new(None) };
}

/// What an emitter's drawing writes, and what moves it.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct EmitterDraw<'w, 's> {
    budget: ResMut<'w, QuadBudget>,
    gpu: Option<ResMut<'w, GpuVfx>>,
    scratch: Local<'s, EmitterScratch>,
    mesh_materials: ResMut<'w, Assets<DaoVfxMesh>>,
    meshes: ResMut<'w, Assets<Mesh>>,
    /// The quads and splats written over their meshes' buffers (#400).
    writes: ResMut<'w, VertexWrites>,
    /// The emitters' sort centres (#380).
    bounds: Query<'w, 's, &'static mut Aabb>,
    teleports: MessageReader<'w, 's, PlaceTeleport>,
    /// The graphics detail the emitters' distances follow (`SetGraphicsDetailLevel` 0x00458EB0).
    quality: Option<Res<'w, crate::render::shadow::Quality>>,
}

/// An entity's visibility set where it changes, so Bevy does not see a change each frame.
pub(super) fn show(visibility: &mut Query<&mut Visibility>, entity: Entity, shown: bool) {
    if let Ok(mut v) = visibility.get_mut(entity) {
        v.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// The effects whose holder does not emit, read over the rules for [`simulate_emitters`]: the Object's emit bit, which
/// the game writes (`CCObject::ApplyShownInRoomFlag` 0x0069A7A0 and its kin; core's `holder_emits`), of the object the
/// effect is held by, or of the object drawn by its owner.
pub(crate) fn silent_effects(
    world: &World,
    effects: Query<(Entity, &VisualEffect)>,
    objects: Query<&Draws>,
) -> bevy::ecs::entity::EntityHashSet {
    let w = rules::rules(world);
    let mut silent = SILENT_EFFECTS.take().unwrap_or_default();
    for (entity, effect) in &effects {
        let holder = effect
            .key
            .map(|(holder, _)| holder)
            .or_else(|| objects.get(effect.owner).ok()?.id(world));
        if !paragon_core::world::creature::room_visibility::holder_emits(w, holder) {
            silent.insert(entity);
        }
    }
    silent
}

/// The scene's emitter manager (`EmitterManager::BeginUpdate` 0x0046E040 and the scene's distance fades,
/// `EclipseUmbraScene::UpdateEmitters` 0x00467380), after the frame's transforms are propagated: for each emitter of
/// each effect, its frame gathered, core's update and fill asked, and what they give drawn; an effect
/// [`silent_effects`] found does not emit.
pub(crate) fn simulate_emitters(
    In(mut silent): In<bevy::ecs::entity::EntityHashSet>,
    mut commands: Commands,
    mut effects: Query<(Entity, &mut VisualEffect)>,
    globals: Query<&GlobalTransform>,
    parents: Query<&ChildOf>,
    roots: Query<(Entity, &GlobalTransform), With<LevelRoot>>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut draw: EmitterDraw,
    cameras: Query<&GlobalTransform, With<PathCamera>>,
    frusta: Query<&Frustum, With<PathCamera>>,
    mut visibility: Query<&mut Visibility>,
    mut random: ResMut<Lcg>,
    real: Res<Time<Real>>,
    physics: Option<Res<crate::movement::ground::PhysicsStep>>,
    cutoff: Res<crate::camera::cutoff::RoofFade>,
) {
    let (Ok((root_entity, root)), Ok(camera)) = (roots.single(), cameras.single()) else {
        silent.clear();
        SILENT_EFFECTS.set(Some(silent));
        return;
    };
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
    let EmitterScratch {
        teleported,
        shapes: world_shapes,
        followed: followed_shapes,
    } = &mut **scratch;
    teleported.clear();
    teleported.extend(teleports.read().map(|t| t.0));
    budget.next_frame();
    let gpu_ready = gpu.as_mut().is_some_and(|gpu| gpu.begin_frame(meshes));
    let scene = ground
        .as_deref()
        .and_then(crate::movement::ground::Ground::walk)
        .map(|g| g as &dyn ParticleScene);
    let to_level = root.affine().inverse();
    let eye_affine = to_level * camera.affine();
    let eye = Eye {
        at: Vec3::from(eye_affine.translation).core(),
        forward: eye_affine.transform_vector3(Vec3::NEG_Z).normalize_or_zero().core(),
        up: eye_affine.transform_vector3(Vec3::Y).normalize_or_zero().core(),
        right: eye_affine.transform_vector3(Vec3::X).normalize_or_zero().core(),
    };
    let in_level = |entity: Entity| globals.get(entity).ok().map(|g| to_level * g.affine());
    let frustum = frusta.single().ok();
    let real_seconds = real.delta_secs();
    let physics_seconds = physics.as_ref().map_or(0.0, |p| p.seconds());
    for (effect_entity, mut effect) in &mut effects {
        let effect = &mut *effect;
        if effect.emitters.is_empty() {
            continue;
        }
        let seen = effect_seen(effect, frustum, &globals);
        let asset = &*effect.asset;
        // The Object's emit bit, which the game writes (`CCObject::ApplyShownInRoomFlag` 0x0069A7A0 and its kin).
        let emit = !silent.contains(&effect_entity);
        let level_shape = |b: &BoundShape| -> Option<WorldShape> { Some(world_shape(in_level(b.node)? * b.local, b)) };
        world_shapes.clear();
        followed_shapes.clear();
        if effect.emitters.iter().any(|sim| {
            asset
                .emitter(sim.item())
                .is_some_and(|e| e.attachment.is_some() && e.spawn_volume.is_none())
        }) {
            world_shapes.extend(effect.shapes.iter().filter_map(level_shape));
            followed_shapes.extend(effect.followed.iter().filter_map(level_shape));
        }
        // The cutoff's walk (0x004670C0) sets the emitters' opacity to the scene's cutoff for an owner with Object flag
        // bit 8 (DAOLib dev/CAMERA.md, "The cutoff").
        let opacity = effect.opacity * emitter_cutoff_opacity(effect.cut_away, cutoff.shown);
        // The Object's orientation (`Object::GetOrientation` 0x0054F720): its model's root's turn in the level.
        let root_pose = in_level(effect.root);
        let orientation = root_pose.map_or(Quat::IDENTITY, |a| a.to_scale_rotation_translation().1);
        let teleported = teleported.contains(&effect.owner);
        for sim in &mut effect.emitters {
            let Some(emitter) = asset.emitter(sim.item()) else {
                continue;
            };
            // Type 1 binds the owner's own shapes; type 4 a crust effect's hook bone's (0x0054B760), else the shapes of
            // the actor the owner follows (0x00548A70). That the owner's bones carry live actors is inferred (`bones`,
            // start.rs).
            let crust_bone = || {
                let bone = effect.bones.get(sim.item())?.get(sim.copy())?.as_ref()?;
                Some(
                    effect
                        .shapes
                        .iter()
                        .filter(|b| b.shape.node.eq_ignore_ascii_case(bone))
                        .filter_map(level_shape)
                        .collect(),
                )
            };
            if let Some(shapes) = attachment_shapes(emitter, world_shapes, crust_bone, followed_shapes) {
                sim.bind_shapes(shapes);
            }
            // A node that is gone (a hook on a part taken off) leaves nothing to draw from: its last quads are hidden.
            let node = node_of(&effect.nodes, &effect.extra_nodes, sim.item(), sim.copy());
            let Some(now) = node.and_then(in_level) else {
                show(&mut visibility, sim.mesh_entity, false);
                continue;
            };
            // The carrying frame by ParticleInheritance: 1 the emitter, 2 its parent, 3 the model's root. The shipped
            // models use 0 to 3 (DAOLib dev/EFFECTS.md, the emitter's fields); 4 and 5, the toolset's, are taken as 1.
            let carrier = match (emitter.particle_inheritance, node) {
                (2, Some(n)) => parents.get(n).ok().map(ChildOf::parent).and_then(in_level),
                (3, _) => root_pose,
                _ => None,
            }
            .unwrap_or(now);
            // Where its target is (resolved when the effect was made): the world's origin where its node is missing.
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
                teleported,
                presimulate: effect.presimulate,
                eye,
                scale: effect.scale,
            };
            sim.update(emitter, &frame, scene, &mut random.0);
            // The distance fade, by the frame's real seconds toward its LOD's reach (`SetGraphicsDetailLevel` sets the
            // reaches).
            let reach = lod_distances
                .get(emitter.lod as usize)
                .or(lod_distances.last())
                .copied()
                .unwrap_or_default();
            sim.fade_by_distance(real_seconds, eye.at, reach);
            draw_splats(
                sim.splats(),
                sim.live().splat_colour,
                sim.splat_mesh.as_ref(),
                emitter,
                meshes,
                writes,
                &mut visibility,
            );
            let material = asset.materials.get(sim.item()).and_then(Option::as_ref);
            if let Some(VfxMaterial::Mesh(chunks, base)) = material {
                draw_mesh_particles(
                    &mut commands,
                    sim,
                    emitter,
                    chunks,
                    base,
                    // The emitter's opacity alone (no distance fade, 0x00583807).
                    opacity,
                    asset.tint.filter(|_| emitter.use_variation_tint),
                    root_entity,
                    effect_entity,
                    mesh_materials,
                );
                continue;
            }
            let written = if gpu_ready
                && sim.kind() == NodeKind::Sprite
                && matches!(material, Some(VfxMaterial::Sprite(_) | VfxMaterial::Distortion(_)))
                && let Some(gpu) = gpu.as_mut()
            {
                let tangents = matches!(material, Some(VfxMaterial::Distortion(_)));
                gpu.draw(sim, emitter, &frame, reach, tangents, (meshes, &mut budget.0))
            } else {
                sim.sim
                    .fill(emitter, &frame, &mut budget.0)
                    .and_then(|quads| write_quads(&sim.mesh, quads, meshes, writes, &mut sim.scratch))
                    .map(|(aabb, _)| aabb)
            };
            // The emitter sorts as one, by the centre of its quads (#380); an Aabb set only when it moves, or Bevy
            // extracts the mesh anew each frame.
            if let Some(aabb) = written
                && let Ok(mut current) = bounds.get_mut(sim.mesh_entity)
            {
                current.set_if_neq(aabb);
            }
            show(&mut visibility, sim.mesh_entity, written.is_some());
        }
    }
    silent.clear();
    SILENT_EFFECTS.set(Some(silent));
}

/// A bound shape in the level's space (what the physics scene's world getters give the sampler), `at` its node's place
/// in the level times its local place.
fn world_shape(at: Affine3A, b: &BoundShape) -> WorldShape {
    let s = &b.shape;
    // A shape's local x, y and z in the level.
    let axes = [at.matrix3.x_axis, at.matrix3.y_axis, at.matrix3.z_axis].map(|a| Vec3::from(a).core());
    let radius = s.radius * at.matrix3.y_axis.length();
    match s.kind {
        paragon_assets::ShapeKind::Capsule => WorldShape {
            kind: shape_kind(s.kind),
            a: at.transform_point3(Vec3::new(0.0, -s.height * 0.5, 0.0)).core(),
            b: at.transform_point3(Vec3::new(0.0, s.height * 0.5, 0.0)).core(),
            radius,
            half: paragon_core::math::Vec3::ZERO,
            axes,
            volume: s.volume,
        },
        _ => WorldShape {
            kind: shape_kind(s.kind),
            a: Vec3::from(at.translation).core(),
            b: Vec3::from(at.translation).core(),
            radius,
            half: paragon_core::math::Vec3::from_array(s.dimensions),
            axes,
            volume: s.volume,
        },
    }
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
mod tests {
    use super::*;

    /// The opacity the visitor hands on is the scene's own (+0x48, FLD at 0x00466FC1), which `SetCutoff` (0x004670C0)
    /// holds at 1 while the cutoff system is off: the value the roof fade keeps as `shown`, 1 until it is given
    /// another.
    #[test]
    fn the_scenes_cutoff_starts_at_one_so_cut_away_emitters_start_whole() {
        let fade = crate::camera::cutoff::RoofFade::default();
        assert_eq!(emitter_cutoff_opacity(true, fade.shown), 1.0);
    }

    /// The effect of the object `object` with two sprite emitters, items 0 and 1, on the nodes `nodes`.
    fn two_sprites(object: Entity, nodes: Vec<Entity>) -> VisualEffect {
        let emitter = Emitter::default();
        let asset = crate::render::vfx::asset::EffectAsset {
            emitters: vec![Some(emitter.clone()), Some(emitter.clone())],
            effect: paragon_assets::Effect {
                items: vec![
                    paragon_assets::EffectItem {
                        emitter: Some(paragon_assets::Emitter::default()),
                        ..Default::default()
                    },
                    paragon_assets::EffectItem {
                        emitter: Some(paragon_assets::Emitter::default()),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            ..Default::default()
        };
        let first = EmitterSim::bare(0, &emitter);
        let second = EmitterSim::bare(1, &emitter);
        let life = crate::render::vfx::playing::life_of(&asset, false);
        VisualEffect {
            nodes,
            emitters: vec![first, second],
            ..VisualEffect::new(std::sync::Arc::new(asset), life, object, object)
        }
    }

    /// A sprite emitter's node is of kind 6 (`GetKind` 0x00550030), not the 0x15 Umbra's visibility pass skips
    /// (0x0045C8E0, command 0x30), so any one of the effect's emitter nodes in view marks its object seen; with none in
    /// view it is not, and without a camera it is.
    #[test]
    fn get_kind_0x00550030_a_sprite_emitter_in_view_marks_its_object_seen() {
        let mut world = World::new();
        let near = world
            .spawn(GlobalTransform::from_translation(Vec3::new(0.0, 0.0, 0.5)))
            .id();
        let far = world
            .spawn(GlobalTransform::from_translation(Vec3::new(100.0, 0.0, 0.5)))
            .id();
        let away = world
            .spawn(GlobalTransform::from_translation(Vec3::new(-100.0, 0.0, 0.5)))
            .id();
        let object = world.spawn(GlobalTransform::IDENTITY).id();
        // The view whose clip space is the world's: x and y within 1 of the origin.
        let frustum = Frustum(bevy::shape::ViewFrustum::from_clip_from_world(&Mat4::IDENTITY));
        let mut state: bevy::ecs::system::SystemState<Query<&GlobalTransform>> =
            bevy::ecs::system::SystemState::new(&mut world);
        let globals = state.get(&world).expect("the query reads the world");
        assert!(effect_seen(
            &two_sprites(object, vec![far, near]),
            Some(&frustum),
            &globals
        ));
        assert!(effect_seen(
            &two_sprites(object, vec![near, far]),
            Some(&frustum),
            &globals
        ));
        assert!(!effect_seen(
            &two_sprites(object, vec![far, away]),
            Some(&frustum),
            &globals
        ));
        assert!(effect_seen(&two_sprites(object, vec![far, away]), None, &globals));
    }

    /// `SuspendForCutscene` (0x0067C980, with 1 from the cut player) turns the party's flag off and every other
    /// object's on, then the cut turns on each object it binds (slot 0x134 with 1, 0x007E4089-0x007E409F): the party's
    /// effects stop their births but for the cut's own actors.
    #[test]
    fn a_cut_silences_the_party_but_its_own_actors() {
        let mut world = paragon_core::world::World::default();
        let hero = world.hero();
        let area = world.place(hero).unwrap().area;
        let other = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "o",
            "o",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::world::creature::room_visibility::suspend_for_cutscene(&mut world, area, true);
        assert!(
            !paragon_core::world::creature::room_visibility::holder_emits(&world, Some(hero)),
            "a party member the cut has not bound is silent"
        );
        assert!(
            paragon_core::world::creature::room_visibility::holder_emits(&world, Some(other)),
            "every other object emits"
        );
        paragon_core::world::creature::room_visibility::set_shown_in_room(&mut world, hero, true);
        assert!(
            paragon_core::world::creature::room_visibility::holder_emits(&world, Some(hero)),
            "the cut's own actor emits"
        );
    }
}
