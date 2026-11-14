//! The emitters of the effects (`ObjectNodeEmitterSprite`, 0x00552CF0), the app's side: the simulation is core's
//! (`paragon_core::emitter`: an emitter as it runs, its steps, births, quads and splats); here are what it is drawn with
//! (an emitter's meshes and entities), the shared generator and budget as resources, and the system that runs every
//! emitter each frame (`simulate_emitters`), which gives core the frame's places from Bevy's transforms.

pub(crate) mod fill;
pub(crate) mod mesh_particles;
pub(crate) mod splats;
use crate::render::dynamic_mesh::VertexWrites;
use crate::render::material::DaoVfxMesh;
use crate::render::render_path::PathCamera;
use crate::render::vfx::emitter::fill::{QuadBudget, fill};
use crate::render::vfx::emitter::mesh_particles::draw_mesh_particles;
use crate::render::vfx::emitter::splats::draw_splats;
use crate::render::vfx::materials::VfxMaterial;
use crate::render::vfx::playing::{MOST_STEP, VisualEffect, node_of};
use crate::render::vfx::start::BoundShape;
use crate::scripting::{ScriptObject, ScriptWorld};
use crate::vector::ToCore;
use crate::world::level::LevelRoot;
use bevy::camera::primitives::{Aabb, Frustum, Sphere};
use bevy::math::Affine3A;
use bevy::prelude::*;
use paragon_core::emitter::blueprint::Emitter;
use paragon_core::emitter::blueprint::ShapeKind;
use paragon_core::emitter::emitter_cutoff_opacity;
use paragon_core::emitter::fill::fill_bounds;
use paragon_core::emitter::sim::{NodeFrame, ParticleScene, Pose, UpdateInput, WorldShape, attachment_shapes, update};
use paragon_core::emitter::step;
use paragon_core::particle_orientation::Eye;

/// MSVC's `rand` as every emitter shares it (core's `Lcg`), as a resource.
#[derive(Resource, Default)]
pub(crate) struct Lcg(pub(crate) paragon_core::emitter::sim::Lcg);

/// An emitter as it runs and is drawn: core's simulation of it, and the entities and meshes its particles, mesh particles
/// and splats are drawn with.
pub(crate) struct EmitterSim {
    pub(crate) sim: paragon_core::emitter::sim::EmitterSim,
    /// A mesh emitter's particles as drawn, one entity each with a material of its own for its colour.
    pub(crate) chunky: Vec<(Entity, Handle<DaoVfxMesh>)>,
    /// The entity drawing its splats.
    pub(crate) splat_mesh: Option<(Entity, Handle<Mesh>)>,
    /// The entity drawing its quads, under the level's root.
    pub(crate) mesh_entity: Entity,
    pub(crate) mesh: Handle<Mesh>,
}

impl std::ops::Deref for EmitterSim {
    type Target = paragon_core::emitter::sim::EmitterSim;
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
    /// An emitter's sim with nothing born from it yet and nothing to draw it with, as the tests begin.
    pub(crate) fn bare(emitter: &Emitter) -> Self {
        Self {
            sim: paragon_core::emitter::sim::EmitterSim::new(0, 0, emitter),
            chunky: Vec::new(),
            splat_mesh: None,
            mesh_entity: Entity::PLACEHOLDER,
            mesh: Handle::default(),
        }
    }
}

/// The emitter blueprints of an effect's model, by item, as core reads them: each of the shim's made core's plain struct
/// of the same fields, once, where the effect is loaded.
pub(crate) fn blueprints(effect: &daolib_sys::Effect) -> Vec<Option<Emitter>> {
    effect.items.iter().map(|i| i.emitter.as_ref().map(blueprint)).collect()
}

/// One emitter's blueprint as core's.
pub(crate) fn blueprint(e: &daolib_sys::Emitter) -> Emitter {
    use paragon_core::emitter::blueprint as core;
    let age_key = |k: &daolib_sys::AgeKey| core::AgeKey {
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

/// A shape's kind as core names it.
fn shape_kind(kind: daolib_sys::ShapeKind) -> ShapeKind {
    match kind {
        daolib_sys::ShapeKind::Sphere => ShapeKind::Sphere,
        daolib_sys::ShapeKind::Box => ShapeKind::Box,
        daolib_sys::ShapeKind::Capsule => ShapeKind::Capsule,
        daolib_sys::ShapeKind::Other => ShapeKind::Other,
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

/// An inheritance frame for core from where Bevy has its node in the level: its place and its turn.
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
        crate::movement::ground::Ground::particle_sweep(self, from.to_array(), to.to_array(), radius).map(
            |(centre, normal)| {
                (
                    paragon_core::math::Vec3::from_array(centre),
                    paragon_core::math::Vec3::from_array(normal),
                )
            },
        )
    }

    fn particle_touches(&self, at: paragon_core::math::Vec3, radius: f32) -> bool {
        crate::movement::ground::Ground::particle_touches(self, at.to_array(), radius)
    }

    fn splat_ground(&self, at: paragon_core::math::Vec3) -> Option<f32> {
        crate::movement::ground::Ground::splat_ground(self, at.to_array())
    }
}

/// An object placed with its emitters' motion frames reset (`SetPlaceTeleport`, Object slot 6, 0x00547940: the place, then
/// `UpdateMotionFrames(1)` on every emitter, so an emitter's previous frame is the new one and no particle is born along the
/// move; plain `SetPlace` leaves them). Sent for the object a script placed, which the level loader's placed models do at
/// their first step; that a script's SetPosition places by this and not by `SetPlace` is inferred.
#[derive(Message, Clone, Copy, Debug)]
pub struct PlaceTeleport(pub Entity);

/// What an emitter's drawing writes, and what moves it.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct EmitterDraw<'w, 's> {
    budget: ResMut<'w, QuadBudget>,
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

/// Each emitter's step and its quads, after the frame's transforms are propagated: particles in
/// the level's space, the emitter's place read from its node.
pub(crate) fn simulate_emitters(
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
    cutoff: Res<crate::camera::cutoff::RoofFade>,
    world: Res<ScriptWorld>,
    objects: Query<&ScriptObject>,
) {
    let (Ok((root_entity, root)), Ok(camera)) = (roots.single(), cameras.single()) else {
        return;
    };
    let EmitterDraw {
        budget,
        mesh_materials,
        meshes,
        writes,
        bounds,
        teleports,
        quality,
    } = &mut draw;
    let lod_distances = paragon_core::shadow_maps::emitter_lod_distances(
        quality
            .as_ref()
            .map_or(paragon_core::shadow_maps::DETAIL_MOST, |q| q.0.detail()),
    );
    let teleported: Vec<Entity> = teleports.read().map(|t| t.0).collect();
    budget.next_frame();
    let ground = ground.as_deref();
    let real_step = real.delta_secs();
    let to_level = root.affine().inverse();
    let eye_affine = to_level * camera.affine();
    let eye = Eye {
        at: Vec3::from(eye_affine.translation).core(),
        forward: eye_affine.transform_vector3(Vec3::NEG_Z).normalize_or_zero().core(),
        up: eye_affine.transform_vector3(Vec3::Y).normalize_or_zero().core(),
        right: eye_affine.transform_vector3(Vec3::X).normalize_or_zero().core(),
    };
    for (effect_entity, mut effect) in &mut effects {
        let effect = &mut *effect;
        let step = effect.step;
        let teleported = teleported.contains(&effect.owner);
        let asset = effect.asset.clone();
        let holder = effect
            .key
            .map(|(holder, _)| holder)
            .or_else(|| objects.get(effect.owner).ok().map(|o| o.0));
        let emit = holder_emits(&world.0, holder);
        // The bound shapes where the owner's nodes are now (the sampler reads PhysX's world getters).
        // A shape's turn's columns, its local x, y and z in the level.
        let axes =
            |at: Affine3A| [at.matrix3.x_axis, at.matrix3.y_axis, at.matrix3.z_axis].map(|a| Vec3::from(a).core());
        let world_shape = |b: &BoundShape| -> Option<WorldShape> {
            let at = to_level * globals.get(b.node).ok()?.affine() * b.local;
            let s = &b.shape;
            Some(match s.kind {
                daolib_sys::ShapeKind::Capsule => WorldShape {
                    kind: shape_kind(s.kind),
                    a: at.transform_point3(Vec3::new(0.0, -s.height * 0.5, 0.0)).core(),
                    b: at.transform_point3(Vec3::new(0.0, s.height * 0.5, 0.0)).core(),
                    radius: s.radius * at.matrix3.y_axis.length(),
                    half: paragon_core::math::Vec3::ZERO,
                    axes: axes(at),
                    volume: s.volume,
                },
                _ => WorldShape {
                    kind: shape_kind(s.kind),
                    a: Vec3::from(at.translation).core(),
                    b: Vec3::from(at.translation).core(),
                    radius: s.radius * at.matrix3.y_axis.length(),
                    half: paragon_core::math::Vec3::from_array(s.dimensions),
                    axes: axes(at),
                    volume: s.volume,
                },
            })
        };
        let world_shapes: Vec<WorldShape> = effect.shapes.iter().filter_map(world_shape).collect();
        let followed_shapes: Vec<WorldShape> = effect.followed.iter().filter_map(world_shape).collect();
        let seen = effect_seen(effect, frusta.single().ok(), &globals);
        for sim in &mut effect.emitters {
            let Some(emitter) = asset.emitter(sim.item) else {
                continue;
            };
            // Type 1 is the owner's own shapes. Type 4 binds by two routes: a non-crust effect's takes the shapes of the
            // skeleton parent of the node its owner is attached to (0x00548A70: the first ObjectAttachDependency's node's
            // parent's physics actor; lib-agent-2's emat4 note), so an item in hand's are born over its hand's bone
            // (`followed`, start.rs); a crust effect's takes those of the parent bone of its owner's
            // hook node (0x0054B760, called from BindEmittersToPhysics 0x0054DD80 before its emitter loop; render-39), so the
            // fire, ice and stealth crusts are born over the body part's shapes. That the owner's bones carry live actors is
            // inferred (`bones`, start.rs); a bone with no spawn shape binds nothing and the emitter emits at its node (hooks
            // 2, 3, 4 and 9's parents; 5, 19, 20, 22 and 23's are unread).
            let crust_bone = || {
                let bone = effect.bones.get(sim.item)?.get(sim.copy)?.as_ref()?;
                Some(
                    effect
                        .shapes
                        .iter()
                        .filter(|b| b.shape.node.eq_ignore_ascii_case(bone))
                        .filter_map(world_shape)
                        .collect(),
                )
            };
            if let Some(shapes) = attachment_shapes(emitter, &world_shapes, crust_bone, &followed_shapes) {
                sim.shapes = shapes;
                let shapes = sim.shapes.len();
                sim.shares.resize(shapes, 0.0);
            }
            let Some(node) = node_of(&effect.nodes, &effect.extra_nodes, sim.item, sim.copy) else {
                continue;
            };
            // A node that is gone (a hook on a part taken off) leaves nothing to draw from: its last quads are hidden.
            let Ok(global) = globals.get(node) else {
                if let Ok(mut v) = visibility.get_mut(sim.mesh_entity) {
                    v.set_if_neq(Visibility::Hidden);
                }
                continue;
            };
            let chunky = matches!(asset.materials.get(sim.item), Some(Some(VfxMaterial::Mesh(..))));
            // The cutoff's walk (0x004670C0) sets the emitter nodes' opacity (+0x4E0) to the scene's cutoff for an owner with
            // Object flag bit 8; at 0 they are drawn at 0 (DAOLib dev/CAMERA.md, "The cutoff").
            let cut = emitter_cutoff_opacity(effect.cut_away, cutoff.shown);
            let now = to_level * global.affine();
            // The inheritance frame: 1 the emitter, 2 its parent, 3 the model's root.
            let frame_entity = match emitter.particle_inheritance {
                2 => parents.get(node).map_or(node, ChildOf::parent),
                3 => effect.root,
                _ => node,
            };
            let frame = globals.get(frame_entity).map_or(now, |g| to_level * g.affine());
            // The emitter's target (`resolve_target_node` 0x00560370; written each update, 0x00542440): the world place of
            // the node of its own effect it resolves to, else the world's origin; none without a name.
            let target = (!emitter.target_name.is_empty()).then(|| {
                let items = &asset.effect.items;
                let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
                let parents: Vec<Option<usize>> = items.iter().map(|i| i.parent).collect();
                paragon_core::emitter_update::resolve_target_node(
                    &names,
                    &parents,
                    |i| items[i].kind == "emtg",
                    &emitter.target_name,
                )
                .and_then(|i| node_of(&effect.nodes, &effect.extra_nodes, i, sim.copy))
                .and_then(|n| globals.get(n).ok())
                .map_or(Vec3::ZERO, |g| Vec3::from((to_level * g.affine()).translation))
            });
            let material = asset.materials.get(sim.item).and_then(Option::as_ref);
            // A material whose vertices take tangents (a vertex stream of kind 6, D3DDECLUSAGE_TANGENT: 0x00553D4D): the
            // distortion's, DistortionVFX.vsh, the only such family of the emitters drawn. The physics emitters' two fills
            // (FillQuadsStandardVertex 0x00551450, FillQuadsTangentVertex 0x00551990) are the sprite emitters' (0x00550860,
            // 0x00550D80) over a bigger particle: the one `fill` below.
            let tangents = matches!(material, Some(VfxMaterial::Distortion(_)));
            // The physics sphere's radius is the fill's (SetActorRadius 0x00553FB0), by the fill the material takes.
            let radius_scale = step::actor_radius_scale(tangents, effect.scale);
            // The object's orientation (`Object::GetOrientation` 0x0054F720, read at 0x0055309A): its model's root's turn in
            // the level.
            let orientation = globals.get(effect.root).map_or(Quat::IDENTITY, |g| {
                (to_level * g.affine()).to_scale_rotation_translation().1
            });
            // Update 0x00552CF0: gated whole while its object is unseen (one updated only when seen) or its opacity (+0x4E0)
            // is 0 or less (0x00552D00-0x00552D57; `effect_seen`, `update_runs`).
            update(
                sim,
                emitter,
                UpdateInput {
                    presimulate: effect.presimulate,
                    chunky,
                    seen,
                    opacity: effect.opacity * cut,
                    step,
                    now: node_frame(now),
                    frame: pose(frame),
                    orientation: orientation.core(),
                    target: target.core(),
                    emit: emit || chunky,
                    teleported,
                },
                ground.map(|g| g as &dyn ParticleScene),
                radius_scale,
                &mut random.0,
                &eye,
            );
            // An emitter updated only when seen (all but the mesh emitters', 0x00583F80) does not draw either while its
            // object was not seen.
            if emitter.update_only_when_visible && !seen && !chunky {
                if let Ok(mut v) = visibility.get_mut(sim.mesh_entity) {
                    v.set_if_neq(Visibility::Hidden);
                }
                continue;
            }
            let at = Vec3::from(now.translation);
            // The distance fade (UpdateEmitters 0x00467380): the fade first moves by the frame's seconds, at most 0.1, the
            // way the frame before turned it (UpdateDistanceFade 0x0053F070, called at 0x00467420); then, once a fill or a
            // splat has given the emitter a box, it is turned toward 1 within its LOD's distance of the eye, measured to
            // that box, and toward 0 past it (`EmitterBounds::turn_fade`).
            // The level's distances are set by SetGraphicsDetailLevel, which the start-up and a changed option both call.
            let reach = lod_distances
                .get(emitter.lod as usize)
                .or(lod_distances.last())
                .copied()
                .unwrap_or_default();
            let state = &mut sim.sim;
            state.fade.update_distance_fade(real_step.min(MOST_STEP));
            state.bounds.turn_fade(&mut state.fade, eye.at, reach);
            let opacity = effect.opacity * sim.fade.amount * cut;
            draw_splats(sim, emitter, meshes, writes, &mut visibility);
            if let Some(VfxMaterial::Mesh(chunks, base)) = material {
                draw_mesh_particles(
                    &mut commands,
                    sim,
                    emitter,
                    chunks,
                    base,
                    // The emitter's opacity alone (+0x4E0; no LOD fade, 0x00583807).
                    effect.opacity * cut,
                    asset.tint.filter(|_| emitter.use_variation_tint),
                    root_entity,
                    effect_entity,
                    mesh_materials,
                );
                continue;
            }
            // A cleared emit bit skips the fill, so nothing of the emitter draws (0x00553C69, render's filled byte 0x0055012A).
            // An emitter faded out is hidden until it is turned back in (node flag 0x400, UpdateDistanceFade 0x0053F070).
            let filled = if emit && !sim.fade.hidden && cut > 0.0 {
                let filled = fill(
                    sim,
                    emitter,
                    at,
                    effect.scale,
                    opacity,
                    tangents,
                    budget,
                    meshes,
                    writes,
                );
                // The fill's box, over the quads the pool granted (none when it refused), which the next frame's fade
                // measures to.
                let granted = filled.as_ref().map_or(0, |(_, quads)| *quads);
                fill_bounds(&mut sim.sim, emitter, effect.scale, tangents, granted);
                filled
            } else {
                None
            };
            let shown = filled.is_some();
            // The emitter sorts as one, by the centre of its quads (#380); an Aabb set only when it moves, or Bevy extracts
            // the mesh anew each frame.
            if let Some((aabb, _)) = filled
                && let Ok(mut current) = bounds.get_mut(sim.mesh_entity)
            {
                current.set_if_neq(aabb);
            }
            if let Ok(mut v) = visibility.get_mut(sim.mesh_entity) {
                let want = if shown {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
                if *v != want {
                    *v = want;
                }
            }
        }
    }
}

/// Whether an effect's object was seen this frame: the flag 0x20 of the owner's flags (+0x260) that the emitters' update tests.
/// Each frame the scene clears it on every object (`ClearObjectsVisibleFlag` 0x00467000, in `ResolveVisibilityAndDraw` 0x00467050)
/// and Umbra's visibility query, through the commander (`EclipseUmbraCommander::command` 0x0045C8E0, command 0x30), sets it on the
/// owner of each node it reports visible (one without the flag already and whose kind, slot 0x1C, is not 0x15; an emitter
/// node's is 6, `GetKind` 0x00550030). The query is the camera's frustum and Umbra's occlusion; Paragon has the frustum
/// alone (inferred, #169), over a sphere about each emitter's node reaching its particles and a metre more (the node's bounds,
/// set from the record at the object's setup, are not read). Without a camera it is seen.
fn effect_seen(effect: &VisualEffect, frustum: Option<&Frustum>, globals: &Query<&GlobalTransform>) -> bool {
    let Some(frustum) = frustum else { return true };
    effect.emitters.iter().any(|sim| {
        let Some(node) =
            node_of(&effect.nodes, &effect.extra_nodes, sim.item, sim.copy).and_then(|n| globals.get(n).ok())
        else {
            return false;
        };
        let reach = sim.reach();
        let sphere = Sphere {
            center: node.translation_vec3a(),
            radius: reach + 1.0,
        };
        frustum.intersects_sphere(&sphere, false)
    })
}

/// The emit bit of the effects on `holder`, tested before the spawn count (0x005530DC; DAOLib EFFECTS.md, "The emit bit"): what
/// `CCObject::ApplyShownInRoomFlag` (0x0069A7A0) puts on each effect of the object (`VfxManager::CollectEffectsOfObject`
/// 0x0079E4C0, CALL at 0x0069A81C), set (slot +0x9C) or cleared (slot +0xA0) by its `GetShownInRoom` (vtable +0x138, CALL at
/// 0x0069A7CF). For a creature that is `paragon_core::shown_in_room`: the client update makes it from the room's darkness
/// (`RefreshIsInParty` 0x006BD4D0, below 0.7), so a creature's effects stop their births in a room seen before or never seen,
/// and a stealthed creature's outside the party; a cut sets it on its own (`SuspendForCutscene` 0x0067C980: off for the party,
/// on for the rest, then on for each object the cut binds; `ResumeAfterCutscene` 0x0067CAD0 on for all). What is alive goes
/// on ageing. Not ported: any other object's flag, which the world does not keep (a placeable's is its rooms' state,
/// `CCPlaceable::UpdateRoomVisibility` 0x0074D8C0 through slot +0x134, 0x0074BDC0), so the effects of one emit always.
fn holder_emits(world: &paragon_core::World, holder: Option<u32>) -> bool {
    match holder.and_then(|h| world.get(h).map(|o| (h, o.kind))) {
        Some((h, paragon_core::ObjectType::Creature)) => paragon_core::shown_in_room(world, h),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The opacity the visitor hands on is the scene's own (+0x48, FLD at 0x00466FC1), which `SetCutoff` (0x004670C0)
    /// holds at 1 while the cutoff system is off: the value the roof fade keeps as `shown`, 1 until it is given another.
    #[test]
    fn the_scenes_cutoff_starts_at_one_so_cut_away_emitters_start_whole() {
        let fade = crate::camera::cutoff::RoofFade::default();
        assert_eq!(emitter_cutoff_opacity(true, fade.shown), 1.0);
    }

    /// The effect of the object `object` with two sprite emitters, items 0 and 1, on the nodes `nodes`.
    fn two_sprites(object: Entity, nodes: Vec<Entity>) -> VisualEffect {
        let emitter = Emitter::default();
        let asset = crate::render::vfx::asset::EffectAsset {
            row: daolib_sys::EffectRow::default(),
            priority: 0,
            tint: None,
            emitters: vec![Some(emitter.clone()), Some(emitter.clone())],
            effect: daolib_sys::Effect {
                items: vec![
                    daolib_sys::EffectItem {
                        emitter: Some(daolib_sys::Emitter::default()),
                        ..Default::default()
                    },
                    daolib_sys::EffectItem {
                        emitter: Some(daolib_sys::Emitter::default()),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            phases: [None, None, None, None],
            materials: Vec::new(),
            splat_materials: Vec::new(),
            meshes: Vec::new(),
        };
        let mut first = EmitterSim::bare(&emitter);
        first.item = 0;
        let mut second = EmitterSim::bare(&emitter);
        second.item = 1;
        VisualEffect {
            asset: std::sync::Arc::new(asset),
            phase: 0,
            presimulate: 0.0,
            time: 0.0,
            weight: 0.0,
            leaving: None,
            bound: Vec::new(),
            stop_after: None,
            removed: false,
            remote_attached: false,
            remote_removed: false,
            key: None,
            held: false,
            hold: false,
            stopping: false,
            nodes,
            extra_nodes: Vec::new(),
            rest: Vec::new(),
            root: object,
            emitters: vec![first, second],
            step: 0.0,
            owner: object,
            scale: 1.0,
            opacity: 1.0,
            cut_away: false,
            lights: Vec::new(),
            vfx_meshes: Vec::new(),
            shapes: Vec::new(),
            bones: Vec::new(),
            followed: Vec::new(),
            anchor: None,
            remote: None,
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

    /// `ApplyShownInRoomFlag` (0x0069A7A0) gives a creature's effects its `GetShownInRoom`: made from its room's darkness by the
    /// client update (`RefreshIsInParty` 0x006BD4D0, below 0.7), so they stop their births in a room seen before (0.7) or never
    /// seen (1.0) and go on in one in view or fading in. An effect with no creature for its holder emits.
    #[test]
    fn a_creatures_effects_stop_their_births_at_its_rooms_darkness_of_point_seven() {
        use paragon_core::room_rules::{DARK_HIDDEN, DARK_SEEN_BEFORE};
        let mut world = paragon_core::World::default();
        let area = world.module();
        let creature = world.add(
            paragon_core::ObjectType::Creature,
            "c",
            "c",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        let placeable = world.add(
            paragon_core::ObjectType::Placeable,
            "p",
            "p",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        for (darkness, emits) in [
            (Some(0.0), true),
            (Some(0.5), true),
            (Some(DARK_SEEN_BEFORE), false),
            (Some(DARK_HIDDEN), false),
            (None, false),
        ] {
            paragon_core::refresh_shown_in_room(&mut world, creature, darkness);
            assert_eq!(holder_emits(&world, Some(creature)), emits, "darkness {darkness:?}");
        }
        assert!(holder_emits(&world, Some(placeable)));
        assert!(holder_emits(&world, None));
    }

    /// `SuspendForCutscene` (0x0067C980, with 1 from the cut player) turns the party's flag off and every other object's on,
    /// then the cut turns on each object it binds (slot 0x134 with 1, 0x007E4089-0x007E409F): the party's effects stop their
    /// births but for the cut's own actors.
    #[test]
    fn a_cut_silences_the_party_but_its_own_actors_and_a_silent_emitter_keeps_its_burst() {
        let mut world = paragon_core::World::default();
        let hero = world.hero();
        let area = world.get(hero).unwrap().area;
        let other = world.add(
            paragon_core::ObjectType::Creature,
            "o",
            "o",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::suspend_for_cutscene(&mut world, area, true);
        assert!(
            !holder_emits(&world, Some(hero)),
            "a party member the cut has not bound is silent"
        );
        assert!(holder_emits(&world, Some(other)), "every other object emits");
        paragon_core::set_shown_in_room(&mut world, hero, true);
        assert!(holder_emits(&world, Some(hero)), "the cut's own actor emits");
        let emitter = Emitter {
            kind: 1,
            life: 1.0,
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.armed = true;
        use paragon_core::emitter::step::step_emitter;
        let a = NodeFrame::default();
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a.pose(),
            a.pose(),
            paragon_core::math::Quat::IDENTITY,
            None,
            false,
            None,
            1.0,
            &mut Lcg::default().0,
            &Eye::default(),
        );
        assert!(sim.armed);
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a.pose(),
            a.pose(),
            paragon_core::math::Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut Lcg::default().0,
            &Eye::default(),
        );
        assert!(!sim.armed);
    }
}
