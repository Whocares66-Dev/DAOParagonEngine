//! Per-Object light selection and material bindings.

use super::{FigureLit, detail_ambient, figure_light_colour, light_colour};
use crate::creature::figure::FigureOf;
use crate::render::frame_space::sanitize_authored_rgb;
use crate::render::material::character::{CharacterLightData, CharacterLights, DaoCharacter};
use crate::render::material::effects::DaoVfxMesh;
use crate::render::material::static_mesh::{DaoStatic, SceneLight, StaticInstances};
use crate::render::render_path::{PathMaterials, Vanilla, material_handles};
use crate::render::vfx::start::ChunkyDistortionMesh;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::lights::{LevelLights, SceneLights};
use crate::world::level::{LevelRoot, creature_spawn::DrawnAs, hero::Player};
use bevy::camera::primitives::Aabb;
use bevy::ecs::entity::EntityHashMap;
use bevy::math::Affine3A;
use bevy::prelude::*;
use paragon_core::game::combat::CreatureData;
use paragon_core::rendering::lights::choice::{FADE_RATE, FADE_SECONDS};
use paragon_core::rendering::lights::manager::{SHADED_SUN, SubsetRef};
use paragon_core::rendering::lights::node::Body;
use paragon_core::rendering::material_instance::OBJECT_CHARACTER;
use paragon_core::rendering::scene_object::ObjectBounds;
use paragon_core::world::state::object::{Object, ObjectType, model_state::ModelState, place::Place};
use paragon_core::world::state::object_table::{ObjectId, Objects};
use std::ops::Range;
use std::sync::Arc;

/// Reach threshold (metres) identifying BioWare's far-field outdoor `_lc` sky/sun character fills
/// (e.g. 1000–1100 m room-wide fills) as opposed to local practical torches, campfires, or spells.
const FAR_FIELD_FILL_MIN_RADIUS: f32 = 100.0;
/// Maximum distance (metres) to trace from a figure toward the outdoor sun through SpeedTree crowns.
const CANOPY_SUN_RAY: f32 = 60.0;
/// Beer-Lambert extinction per metre inside a tree crown along the direct sun ray.
const CANOPY_SUN_EXTINCTION: f32 = 0.55;
/// Minimum transmittance along the direct sun ray through dense foliage.
const CANOPY_SUN_FLOOR: f32 = 0.08;
/// Linear-light floor for far-field `_lc` character fills when standing in full tree shadow.
const CANOPY_SHADOW_FILL_FLOOR: f32 = 0.25;
/// Linear-light floor for SH irradiance when standing in full directional tree shadow.
const CANOPY_SHADOW_SH_FLOOR: f32 = 0.45;

impl FigureLit {
    fn update(
        &mut self,
        scene: &SceneLights,
        body: &Body,
        subset: Option<SubsetRef<'_>>,
        target_canopy_sun: f32,
        dt: f32,
    ) {
        let stamp = scene.manager.layout_stamp();
        let shaded = scene.manager.sun().occludable && subset.is_some_and(|ids| !ids.lets_sun_in());
        let target = if shaded { SHADED_SUN } else { 1.0 };
        let layout_changed = self.layout_stamp != stamp;
        if layout_changed {
            self.layout_stamp = stamp;
            self.sun_share = target;
            self.canopy_sun = target_canopy_sun;
        } else {
            let gap = target - self.sun_share;
            self.sun_share += (dt * FADE_RATE).min(gap.abs()).copysign(gap);
            let canopy_gap = target_canopy_sun - self.canopy_sun;
            self.canopy_sun += (dt * FADE_RATE).min(canopy_gap.abs()).copysign(canopy_gap);
        }

        let probe = scene.figure_probe(body);
        let probe_removed = self.probe.is_some_and(|id| scene.manager.light(id).is_none());
        let probe_priority = probe
            .and_then(|id| scene.manager.light(id))
            .is_some_and(|light| light.priority);
        // The material binds one probe. Keep the previous one until its outgoing slot expires.
        if layout_changed || probe_removed || probe_priority || self.probe.is_none() {
            self.probe = probe;
            self.probe_fade = None;
        } else if self.probe == probe {
            self.probe_fade = None;
        } else {
            let elapsed = self.probe_fade.get_or_insert(-dt);
            *elapsed += dt;
            if *elapsed > FADE_SECONDS {
                self.probe = probe;
                self.probe_fade = None;
            }
        }
    }
}

/// An Object of a figure (`GraphicsStructures::Object`), on the entity its meshes hang from: the body (the skeleton's
/// model with the parts merged into it) or a model attached apart (a held weapon). Its bounds, whose world bounding
/// sphere its light state's body is (`BoundsOf` 0x00462520), and the node it tracks ([`Self::root`]).
#[derive(Component)]
pub struct FigureObject {
    pub bounds: ObjectBounds,
    /// Its first bone node named `Root` (`Object::RegisterBoneNode` 0x00546D10), none where its model has none.
    pub root: Option<Entity>,
}

/// The light subset index a cut set on an actor's model (`Actor::SetModelPlace` 0x007CF450, core's
/// `lights::subset::CutActorSubset`): the figure is shaded by it in place of the one under where it stands, until the
/// cut lets the actor go. -1 is none.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldSubset(pub i32);

/// The room a cut gave the model of a figure of its own (`EC::Cutscene::Actor::UpdateRoom` 0x007D06C0 through
/// `Object::SetRoom` 0x00548D50): the figure's lights are chosen by it in place of the room under where it stands.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldRoom(pub i32);

/// A mesh and the entity that owns its light state.
struct FigureMesh {
    owner: Entity,
    figure: Entity,
    mesh: Entity,
    seen: bool,
}

/// An Object of a figure a camera draws this frame, as [`light_figures`] found it: its meshes, where it stands, and its
/// figure's room and light subset.
struct FigureBody {
    object: Entity,
    meshes: Range<usize>,
    body: Body,
    subset: Option<usize>,
}

#[derive(Default)]
pub(super) struct VisibleFigures {
    meshes: Vec<FigureMesh>,
    bodies: Vec<FigureBody>,
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct RoomLookup<'w, 's> {
    parents: Query<'w, 's, &'static ChildOf>,
    module: Option<Res<'w, paragon_core::world::ActiveModule>>,
    table: Option<Res<'w, Objects>>,
    ids: Query<'w, 's, &'static ObjectId>,
    objects: Query<
        'w,
        's,
        (
            &'static Object,
            Option<&'static Place>,
            Option<&'static ModelState>,
            Option<&'static CreatureData>,
            Option<&'static paragon_core::world::objects::placeable::Placeable>,
        ),
    >,
}

/// Cached `(owner, figure, mesh)` topology for [`light_figures`] so steady-state frames do not traverse
/// tens of thousands of skeleton bone entities every frame.
#[derive(Default)]
pub(super) struct FigureMeshCache {
    valid: bool,
    entries: Vec<(Entity, Entity, Entity)>,
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct FigureTopologyChanges<'w, 's> {
    added_figures: Query<'w, 's, (), Or<(Added<DrawnAs>, Added<Player>)>>,
    added_meshes: Query<'w, 's, (), Or<(Added<PathMaterials>, Added<ChunkyDistortionMesh>)>>,
    changed_parents: Query<
        'w,
        's,
        (),
        (
            Changed<ChildOf>,
            Or<(
                With<PathMaterials>,
                With<ChunkyDistortionMesh>,
                With<DrawnAs>,
                With<Player>,
            )>,
        ),
    >,
    removed_meshes: RemovedComponents<'w, 's, PathMaterials>,
    removed_chunky: RemovedComponents<'w, 's, ChunkyDistortionMesh>,
    removed_objects: RemovedComponents<'w, 's, FigureObject>,
    removed_figures: RemovedComponents<'w, 's, DrawnAs>,
    removed_players: RemovedComponents<'w, 's, Player>,
}

impl FigureTopologyChanges<'_, '_> {
    fn is_dirty(&mut self) -> bool {
        let dirty = !self.added_figures.is_empty()
            || !self.added_meshes.is_empty()
            || !self.changed_parents.is_empty()
            || !self.removed_meshes.is_empty()
            || !self.removed_chunky.is_empty()
            || !self.removed_objects.is_empty()
            || !self.removed_figures.is_empty()
            || !self.removed_players.is_empty();
        if dirty {
            self.removed_meshes.clear();
            self.removed_chunky.clear();
            self.removed_objects.clear();
            self.removed_figures.clear();
            self.removed_players.clear();
        }
        dirty
    }
}

/// Gather the visible figure Objects and the bounds, room and subset their light selection uses.
/// A mesh shares the state of its nearest [`FigureObject`] when that Object has the character flag.
/// An attached Object uses its figure's room and subset. Hidden Objects retain their material lighting.
pub(super) fn light_figures(
    lookup: RoomLookup,
    (lights, ground): (Option<Res<LevelLights>>, Option<Res<crate::movement::ground::Ground>>),
    shown: Option<Res<crate::world::level::ShownArea>>,
    grids: Option<Res<paragon_core::ai::pathfinding::area_grids::AreaGrids>>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    children: Query<&Children>,
    figures: Query<
        (
            Entity,
            &Transform,
            crate::scripting::objects::Naming,
            Option<&HeldSubset>,
            Option<&HeldRoom>,
        ),
        Or<(With<DrawnAs>, With<Player>)>,
    >,
    mut objects: Query<(&mut FigureObject, Option<&FigureOf>)>,
    nodes: Query<&GlobalTransform>,
    meshes: Query<
        (
            Option<&PathMaterials>,
            Has<ChunkyDistortionMesh>,
            &ViewVisibility,
            Option<&Aabb>,
        ),
        Or<(With<PathMaterials>, With<ChunkyDistortionMesh>)>,
    >,
    mut topology: FigureTopologyChanges,
    mut mesh_cache: Local<FigureMeshCache>,
    mut scratch: Local<Arc<VisibleFigures>>,
    mut descendants: Local<Vec<(Entity, Option<Entity>)>>,
    mut locations: Local<EntityHashMap<(Option<i32>, Option<usize>)>>,
) -> Arc<VisibleFigures> {
    // The piped consumer releases its reference before the next frame.
    let VisibleFigures { meshes: parts, bodies } = Arc::get_mut(&mut scratch).expect("figure scratch is unique");
    parts.clear();
    bodies.clear();
    locations.clear();
    let mut topology_dirty = topology.is_dirty();
    let (Some(lights), Ok(root)) = (lights, roots.single()) else {
        mesh_cache.valid = false;
        mesh_cache.entries.clear();
        return Arc::clone(&scratch);
    };
    // Actor::Bind sets the main model's scale (0x007E3B5F). Attached weapons keep their own scale.
    for (mut object, model_of) in &mut objects {
        if object.is_added() {
            topology_dirty = true;
        }
        if let Some(model) = model_of
            && let Ok((_, transform, ..)) = figures.get(model.0)
            && object.bounds.scale != transform.scale.x
        {
            object.bounds.set_uniform_scale(transform.scale.x);
        }
    }
    let mut needs_rebuild = !mesh_cache.valid || topology_dirty;
    if !needs_rebuild {
        parts.reserve(mesh_cache.entries.len());
        for &(owner, figure, mesh) in &mesh_cache.entries {
            if let Ok((_, _, seen, _)) = meshes.get(mesh) {
                parts.push(FigureMesh {
                    owner,
                    figure,
                    mesh,
                    seen: seen.get(),
                });
            } else {
                needs_rebuild = true;
                break;
            }
        }
    }
    if needs_rebuild {
        parts.clear();
        mesh_cache.entries.clear();
        for (figure, ..) in &figures {
            descendants.push((figure, None));
            while let Some((mesh, inherited_owner)) = descendants.pop() {
                if mesh != figure && figures.contains(mesh) {
                    continue;
                }
                let owner = objects.get(mesh).map_or(inherited_owner, |(object, _)| {
                    (object.bounds.flags & OBJECT_CHARACTER != 0).then_some(mesh)
                });
                if let Ok(children) = children.get(mesh) {
                    descendants.extend(children.iter().map(|entity| (entity, owner)));
                }
                let Ok((path, is_chunky_dd, seen, _)) = meshes.get(mesh) else {
                    continue;
                };
                let owner = match owner {
                    Some(owner) => owner,
                    None if path.is_some_and(|p| matches!(p.vanilla, Vanilla::Character(_))) || is_chunky_dd => mesh,
                    None => continue,
                };
                parts.push(FigureMesh {
                    owner,
                    figure,
                    mesh,
                    seen: seen.get(),
                });
            }
        }
        parts.sort_unstable_by_key(|part| part.owner);
        mesh_cache
            .entries
            .extend(parts.iter().map(|p| (p.owner, p.figure, p.mesh)));
        mesh_cache.valid = true;
    }
    if parts.is_empty() {
        return Arc::clone(&scratch);
    }
    let ground = ground.as_deref();
    let area = shown
        .and_then(|shown| shown.0)
        .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID);
    let grid = grids.as_deref().and_then(|grids| grids.get(area));
    let has_script = lookup.module.is_some();
    let table = lookup.table.as_deref();
    let to_level = root.affine().inverse();
    let mut end = 0;
    for group in parts.chunk_by(|a, b| a.owner == b.owner) {
        let start = end;
        end += group.len();
        if !group.iter().any(|part| part.seen) {
            continue;
        }
        let part = &group[0];
        let object_entity = part.owner;
        let (Ok(figure), Ok(global)) = (figures.get(part.figure), nodes.get(object_entity)) else {
            continue;
        };
        let transform = figure.1;
        let &(room, subset) = &*locations.entry(part.figure).or_insert_with(|| {
            // ActionLinkToActor attaches a separate figure to a bone. Its local transform is now a
            // socket offset and its cutscene room still describes the independent actor. As with
            // equipped weapons, use the carrier's room and subset, keeping the model's own bounds.
            let (_, carrier, object, held_subset, held_room) = lookup
                .parents
                .iter_ancestors(part.figure)
                .filter_map(|parent| figures.get(parent).ok())
                .last()
                .unwrap_or(figure);
            let at = carrier.translation;
            let room = held_room.map(|held| held.0).or_else(|| {
                let g = ground?;
                match (
                    crate::scripting::objects::named_in(&lookup.ids, object),
                    has_script.then_some(table).flatten(),
                ) {
                    (Some(id), Some(table)) => {
                        let entity = table.entity(id)?;
                        let (obj, place, model, creature, placeable) = lookup.objects.get(entity).ok()?;
                        let place = place?;
                        let area_valid = table
                            .entity(place.area)
                            .and_then(|area_e| lookup.objects.get(area_e).ok())
                            .is_some_and(|(a, ..)| a.kind == ObjectType::Area);
                        g.room_of_parts(id, obj, place, area_valid, model, creature, placeable)
                    }
                    _ => g.room_at(at.to_array()),
                }
            });
            let subset = lights.scene.manager.light_subset_of(held_subset.map(|h| h.0), || {
                grid.and_then(|g| g.light_subset(at.truncate().core()))
            });
            (room, subset)
        });
        let matrix = to_level * global.affine();
        // Keep the actor's uniform sign out of the orientation. A collapsed model has no affine rotation to extract.
        let (scale, orientation, place) = if transform.scale.x == 0.0 {
            (Vec3::ZERO, transform.rotation, matrix.translation.into())
        } else {
            let sign = Vec3::splat(transform.scale.x.signum());
            (matrix * Affine3A::from_scale(sign)).to_scale_rotation_translation()
        };
        let body = if let Ok((mut object, _)) = objects.get_mut(object_entity)
            && object.bounds.flags & OBJECT_CHARACTER != 0
        {
            object.bounds.place = place.core();
            object.bounds.orientation = orientation.core();
            object.bounds.tracked = object
                .root
                .and_then(|node| nodes.get(node).ok())
                .map(|node| to_level.transform_point3(node.translation()).core());
            Body::of_object(&mut object.bounds, room)
        } else {
            let (centre, radius) = match meshes.get(object_entity) {
                Ok((_, _, _, Some(aabb))) => (
                    matrix.transform_point3(aabb.center.into()),
                    (Vec3::from(aabb.half_extents) * scale).length(),
                ),
                _ => (place, 0.0),
            };
            Body {
                centre: centre.core(),
                radius,
                room,
                second_room: None,
            }
        };
        bodies.push(FigureBody {
            object: object_entity,
            meshes: start..end,
            body,
            subset,
        });
    }
    Arc::clone(&scratch)
}

#[derive(Default)]
pub(super) struct ComputedFigureLight {
    state: FigureLit,
    needs_state: bool,
    sun_colour: Vec4,
    sun_direction: Vec4,
    probe: Option<usize>,
    irradiance: [Vec4; 12],
    points: Vec<CharacterLightData>,
    static_count: u32,
}

#[expect(clippy::too_many_arguments, reason = "Per-figure lighting worker inputs")]
fn compute_figure_light(
    lights: &LevelLights,
    probe_grid: Option<&super::DynamicProbeGrid>,
    canopies: Option<&crate::render::trees::TreeCanopies>,
    room_occluders: Option<&super::RoomSunOccluders>,
    to_sun_game: Option<Vec3>,
    figure: &FigureBody,
    slot: &mut ComputedFigureLight,
    dt: f32,
    sun_authored: Vec4,
    sun_direction: Vec4,
    root: &GlobalTransform,
) {
    let scene = &lights.scene;
    let body = &figure.body;
    let subset = figure.subset.map(|i| scene.manager.subset(i));
    let target_canopy_sun = if let (Some(canopies), Some(to_sun)) = (canopies, to_sun_game)
        && to_sun.z > 0.0
    {
        let origin = body.centre.glam() + to_sun * 0.2;
        canopies.transmittance(origin, to_sun, CANOPY_SUN_RAY, CANOPY_SUN_EXTINCTION, CANOPY_SUN_FLOOR)
    } else if let Some(occluders) = room_occluders
        && let Some(to_sun) = body
            .room
            .and_then(|room| lights.shadow_rooms.get(&room))
            .filter(|s| s.enabled)
            .and_then(|s| super::angled_room_sun(s.vector))
            .or_else(|| {
                let d = lights.scene.manager.shadow_direction().glam();
                super::angled_room_sun([d.x, d.y, d.z, 0.0])
            })
    {
        occluders.sun_visibility(body.centre.glam(), to_sun)
    } else {
        1.0
    };
    slot.state.update(scene, body, subset, target_canopy_sun, dt);
    // The lowest detail's promoted lamp, reckoned once for the figure: its register is the sun here, and its id is
    // left out of the points below.
    let low_detail_sun = scene.low_detail_figure_sun(body, subset);
    let promoted_sun = low_detail_sun.map(|(id, _)| id);
    (slot.sun_colour, slot.sun_direction) = match low_detail_sun {
        Some((_, fallback)) => (
            light_colour(Vec4::from_array(fallback.colour), 1.0),
            crate::coords::to_bevy(fallback.direction.glam())
                .normalize_or_zero()
                .extend(1.0),
        ),
        None => (light_colour(sun_authored, slot.state.sun_share), sun_direction),
    };
    slot.probe = slot.state.probe.and_then(|id| scene.probe_index(id));
    let raw_irr = slot
        .probe
        .and_then(|i| lights.probes.get(i))
        .map_or(&NO_IRRADIANCE, |p| &p.irradiance);
    let (rows, _) = raw_irr.as_chunks::<4>();
    let base_irradiance = std::array::from_fn(|i| Vec4::from_array(rows[i]));
    slot.irradiance = probe_grid.map_or(base_irradiance, |grid| {
        grid.sample_irradiance(body.centre.glam(), &base_irradiance)
    });
    let canopy_sun = slot.state.canopy_sun.clamp(0.0, 1.0);
    let inv_gamma = crate::render::frame_space::WORKING_GAMMA.recip();
    if canopy_sun < 0.999 {
        let sh_scale = (CANOPY_SHADOW_SH_FLOOR + (1.0 - CANOPY_SHADOW_SH_FLOOR) * canopy_sun).powf(inv_gamma);
        for row in &mut slot.irradiance {
            *row *= sh_scale;
        }
    }
    let far_fill_scale = if canopy_sun < 0.999 {
        (CANOPY_SHADOW_FILL_FLOOR + (1.0 - CANOPY_SHADOW_FILL_FLOOR) * canopy_sun).powf(inv_gamma)
    } else {
        1.0
    };
    let points = &mut slot.points;
    points.clear();
    let mut static_count = 0;
    let ranked = scene.figure_points_ranked(body, subset, promoted_sun);
    points.extend(ranked.filter_map(|(_, light, role)| {
        let point = light.point()?;
        static_count += u32::from(point.is_static);
        let shade = if point.is_static && point.radius >= FAR_FIELD_FILL_MIN_RADIUS {
            far_fill_scale
        } else {
            1.0
        };
        let factor = point.flicker * point.intensity * shade;
        Some(CharacterLightData {
            pos_reach: root.transform_point(light.place.glam()).extend(point.radius),
            color: figure_light_colour(Vec4::from_array(light.colour()).truncate(), factor, role),
        })
    }));
    slot.static_count = static_count;
}

/// Choose once for each visible light state, from the owner's sphere or the mesh's own bounds.
/// Bind the selected lamps, sun and probe to the draws that use that state.
#[expect(clippy::too_many_arguments, reason = "Bevy system parameters")]
pub(super) fn fill_figures(
    In(visible): In<Arc<VisibleFigures>>,
    mut commands: Commands,
    lights: Option<Res<LevelLights>>,
    look: Option<Res<crate::render::render_path::AreaLook>>,
    (canopies, room_occluders, enhancements): (
        Option<Res<crate::render::trees::TreeCanopies>>,
        Option<Res<super::RoomSunOccluders>>,
        Option<Res<crate::render::enhancements::GraphicsEnhancements>>,
    ),
    probe_grid: Option<Res<super::DynamicProbeGrid>>,
    mut character_lights: Option<ResMut<CharacterLights>>,
    real: Res<Time<Real>>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    mut states: Query<&mut FigureLit>,
    meshes: Query<(
        Option<&PathMaterials>,
        Option<&MeshMaterial3d<DaoCharacter>>,
        Option<&MeshMaterial3d<DaoStatic>>,
        Option<&MeshMaterial3d<DaoVfxMesh>>,
        Has<ChunkyDistortionMesh>,
    )>,
    mut materials: ResMut<Assets<DaoCharacter>>,
    mut statics: ResMut<Assets<DaoStatic>>,
    mut vfx_meshes: Option<ResMut<Assets<DaoVfxMesh>>>,
    mut instances: ResMut<StaticInstances>,
    mut computed: Local<Vec<ComputedFigureLight>>,
) -> Vec<SceneLight> {
    const PARALLEL_MIN_BODIES: usize = 8;
    let mut moving_lights = Vec::new();
    let (Some(lights), Ok(root)) = (lights, roots.single()) else {
        return moving_lights;
    };
    if visible.bodies.is_empty() {
        return moving_lights;
    }
    let lights_ref = &*lights;
    let probe_grid_ref = probe_grid.as_deref().filter(|grid| grid.is_active());
    let canopies_ref = canopies.as_deref().filter(|c| !c.is_empty());
    let realtime_shadows = enhancements.as_deref().is_none_or(|e| e.realtime_shadows);
    let room_occluders_ref = realtime_shadows
        .then(|| room_occluders.as_deref().filter(|o| !o.is_empty()))
        .flatten();
    // `AreaLook::sun` stores the directional light travel vector in game space (Z-up).
    let to_sun_game = look
        .as_deref()
        .and_then(crate::render::render_path::AreaLook::outdoor_sun)
        .map(|(dir, _)| (-dir).normalize_or_zero());
    let scene = &lights_ref.scene;
    let dt = real.delta_secs();
    let sun = scene.manager.sun();
    let sun_direction = crate::coords::to_bevy(sun.direction.glam())
        .normalize_or_zero()
        .extend(1.0);
    let sun_authored = Vec4::from_array(sun.figure_colour);

    // Prepare reusable per-body output slots carrying each body's starting `FigureLit` state.
    if computed.len() < visible.bodies.len() {
        computed.resize_with(visible.bodies.len(), ComputedFigureLight::default);
    }
    let slots = &mut computed[..visible.bodies.len()];
    for (figure, slot) in visible.bodies.iter().zip(slots.iter_mut()) {
        if let Ok(&existing) = states.get(figure.object) {
            slot.state = existing;
            slot.needs_state = false;
        } else {
            slot.state = FigureLit::default();
            slot.needs_state = true;
        }
    }

    let compute_chunk = |bodies: &[FigureBody], slots: &mut [ComputedFigureLight]| {
        for (figure, slot) in bodies.iter().zip(slots) {
            compute_figure_light(
                lights_ref,
                probe_grid_ref,
                canopies_ref,
                room_occluders_ref,
                to_sun_game,
                figure,
                slot,
                dt,
                sun_authored,
                sun_direction,
                root,
            );
        }
    };
    // Parallelise per-figure spatial light selection across ComputeTaskPool when enough figures are visible.
    if let Some(pool) = bevy::tasks::ComputeTaskPool::try_get()
        && visible.bodies.len() >= PARALLEL_MIN_BODIES
    {
        let threads = pool.thread_num().max(1);
        let chunk_size = visible.bodies.len().div_ceil(threads).max(4);
        pool.scope(|scope| {
            for (body_chunk, slot_chunk) in visible.bodies.chunks(chunk_size).zip(slots.chunks_mut(chunk_size)) {
                scope.spawn(async move { compute_chunk(body_chunk, slot_chunk) });
            }
        });
    } else {
        compute_chunk(&visible.bodies, slots);
    }

    let figure_ambient = sanitize_authored_rgb(detail_ambient(scene.manager.graphics_detail())).extend(AMBIENT_W);
    for (figure, slot) in visible.bodies.iter().zip(slots.iter()) {
        if slot.needs_state {
            commands.entity(figure.object).insert(slot.state);
        } else if let Ok(mut existing) = states.get_mut(figure.object) {
            *existing = slot.state;
        }
        let irradiance = &slot.irradiance;
        let cube = slot
            .probe
            .and_then(|i| lights.probe_cubes.get(i))
            .unwrap_or(&lights.black_cube);
        let points = &slot.points;
        let static_count = slot.static_count;
        let mut static_slice = None;
        for part in &visible.meshes[figure.meshes.clone()] {
            let Ok((path, character_draw, static_draw, vfx_draw, is_chunky_dd)) = meshes.get(part.mesh) else {
                continue;
            };
            if is_chunky_dd && let (Some(vfx_draw), Some(vfx_meshes)) = (vfx_draw, vfx_meshes.as_deref_mut()) {
                fill_chunky_dd(vfx_meshes, &vfx_draw.0, slot, cube);
            }
            let Some(path) = path else {
                continue;
            };
            match &path.vanilla {
                Vanilla::Character(vanilla) => {
                    for handle in material_handles(vanilla, character_draw) {
                        fill_figure(
                            &mut materials,
                            character_lights.as_deref_mut(),
                            handle,
                            slot,
                            figure_ambient,
                            cube,
                        );
                    }
                }
                Vanilla::Static(handle) => {
                    let Some(tag) = path.instance else { continue };
                    let slice = *static_slice.get_or_insert_with(|| {
                        let offset = u32::try_from(moving_lights.len()).expect("figure light offset fits u32");
                        let count = u32::try_from(points.len()).expect("figure light count fits u32");
                        moving_lights.extend(points.iter().map(|light| SceneLight {
                            pos_reach: light.pos_reach,
                            color: light.color,
                        }));
                        (offset, count)
                    });
                    instances.set_object_lighting(tag, slice, static_count, irradiance);
                    for handle in material_handles(handle, static_draw) {
                        if statics.get(handle).is_some_and(|material| {
                            material.reflection != *cube
                                || material.params.sun_direction != slot.sun_direction
                                || material.params.sun_color != slot.sun_colour
                        }) && let Some(mut material) = statics.get_mut(handle)
                        {
                            material.reflection = cube.clone();
                            material.params.sun_direction = slot.sun_direction;
                            material.params.sun_color = slot.sun_colour;
                        }
                    }
                }
                _ => {}
            }
        }
    }
    moving_lights
}

/// The irradiance of a state with no probe: `Math::Matrix4x4f::GetZero`'s (0x004D33C0) zero matrix, thrice
/// (0x0046B859-0x0046B8F2).
const NO_IRRADIANCE: [f32; 48] = [0.0; 48];
/// The ambient register's w (`FLD1` at 0x0046B2B0).
pub(super) const AMBIENT_W: f32 = 1.0;

/// Binds the figure's sun, room probe cubemap, and top-3 authored static point lights to a `VFXChunkyDD`
/// effect mesh (e.g. Shale's crystals) without clobbering its area ambient or animated `external_colour`.
fn fill_chunky_dd(
    materials: &mut Assets<DaoVfxMesh>,
    handle: &Handle<DaoVfxMesh>,
    slot: &ComputedFigureLight,
    cube: &Handle<Image>,
) {
    let mut light_pos_reach = [Vec4::ZERO; 3];
    let mut light_color = [Vec4::ZERO; 3];
    for (i, light) in slot.points.iter().filter(|l| l.color.w == 0.0).take(3).enumerate() {
        light_pos_reach[i] = light.pos_reach;
        light_color[i] = light.color;
    }
    if materials.get(handle).is_some_and(|material| {
        material.reflection != *cube
            || material.params.sun_direction != slot.sun_direction
            || material.params.sun_color != slot.sun_colour
            || material.params.light_pos_reach != light_pos_reach
            || material.params.light_color != light_color
    }) && let Some(mut material) = materials.get_mut(handle)
    {
        material.reflection = cube.clone();
        material.params.sun_direction = slot.sun_direction;
        material.params.sun_color = slot.sun_colour;
        material.params.light_pos_reach = light_pos_reach;
        material.params.light_color = light_color;
    }
}

/// Bind the full point-light slice and the sun and probe uniforms to a figure's material.
fn fill_figure(
    materials: &mut ResMut<Assets<DaoCharacter>>,
    mut character_lights: Option<&mut CharacterLights>,
    handle: &Handle<DaoCharacter>,
    slot: &ComputedFigureLight,
    ambient: Vec4,
    cube: &Handle<Image>,
) {
    let Some(material) = materials.get(handle) else { return };
    let params = &material.params;
    let points = &slot.points;
    let sun_colour = slot.sun_colour;
    let sun_direction = slot.sun_direction;
    let irradiance = &slot.irradiance;
    let inline_count = points.len().min(params.light_position_reach.len());
    let points_changed = params.misc.z != points.len() as f32
        || !points[..inline_count]
            .iter()
            .copied()
            .zip(params.light_position_reach.into_iter().zip(params.light_color))
            .all(|(light, (position, colour))| light.pos_reach == position && light.color == colour)
        || &points[inline_count..] != params.extra_lights.as_slice();
    let uniforms_changed = ambient != params.ambient
        || sun_colour != params.sun_color
        || sun_direction != params.sun_direction
        || *cube != material.reflection;
    let probe_changed = *irradiance != params.irradiance;

    // Only uniform and texture changes require Bevy to re-prepare the material. The shared light
    // buffers carry both torch flicker and the probe sampled at the figure's animated position.
    if uniforms_changed && let Some(mut material) = materials.get_mut(handle) {
        let params = &mut material.params;
        params.ambient = ambient;
        params.sun_color = sun_colour;
        params.sun_direction = sun_direction;
        if *cube != material.reflection {
            material.reflection = cube.clone();
        }
    }
    if (points_changed || probe_changed)
        && let Some(material) = materials.bypass_change_detection().get_mut_untracked(handle)
    {
        if points_changed {
            material.params.set_character_lights(points);
            if let Some(lights) = character_lights.as_deref_mut() {
                lights.mark_material_dirty(handle.id());
            }
        }
        if probe_changed {
            material.params.irradiance = *irradiance;
            if let Some(lights) = character_lights {
                lights.update_irradiance(handle.id(), irradiance);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn linked_figure_follows_the_carriers_lighting_but_keeps_its_own_bounds() {
        let mut app = App::new();
        app.add_plugins(TransformPlugin)
            .insert_resource(LevelLights::of_fills(vec![], 3));
        let world = app.world_mut();
        let level = world.spawn((LevelRoot, Transform::default())).id();
        let actor = world
            .spawn((
                Player,
                Transform::from_xyz(-188., 11., -16.),
                HeldRoom(0),
                HeldSubset(7),
                ChildOf(level),
            ))
            .id();
        let hand = world.spawn((Transform::from_xyz(0., 0., 1.), ChildOf(actor))).id();
        let staff = world
            .spawn((
                DrawnAs(1),
                Transform::default(),
                HeldRoom(-3),
                HeldSubset(-1),
                ChildOf(hand),
            ))
            .id();
        let mesh = world
            .spawn((
                PathMaterials::new(Vanilla::Character(default()), None),
                ViewVisibility::VISIBLE,
                Transform::default(),
                ChildOf(staff),
            ))
            .id();

        app.update();
        let lit = app.world_mut().run_system_once(light_figures).unwrap();
        assert_eq!(lit.bodies.len(), 1);
        let body = &lit.bodies[0];
        assert_eq!(body.object, mesh);
        assert_eq!(body.body.centre.glam(), Vec3::new(-188., 11., -15.));
        assert_eq!((body.body.room, body.subset), (Some(0), Some(7)));

        app.world_mut().entity_mut(staff).insert(ChildOf(level));
        app.update();
        let lit = app.world_mut().run_system_once(light_figures).unwrap();
        assert_eq!(lit.bodies.len(), 1);
        let body = &lit.bodies[0];
        assert_eq!((body.body.room, body.subset), (Some(-3), None));
    }
}
