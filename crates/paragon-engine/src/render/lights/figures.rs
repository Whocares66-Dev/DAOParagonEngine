//! Per-Object light selection and character material bindings.

use super::{FigureLit, light_colour, uniform_rgb};
use crate::render::material::character::{CharacterLightData, CharacterLights, DaoCharacter};
use crate::render::material::static_mesh::PointLight;
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::lights::{LevelLights, SceneLights};
use crate::world::level::{LevelRoot, creature_spawn::DrawnAs, hero::Player};
use bevy::ecs::entity::EntityHashMap;
use bevy::prelude::*;
use paragon_core::game::combat::CreatureData;
use paragon_core::rendering::lights::choice::{FADE_RATE, FADE_SECONDS};
use paragon_core::rendering::lights::manager::SHADED_SUN;
use paragon_core::rendering::lights::node::Body;
use paragon_core::rendering::lights::subset::light_subset_of;
use paragon_core::rendering::scene_object::ObjectBounds;
use paragon_core::world::state::object::{Object, ObjectType, model_state::ModelState, place::Place};
use paragon_core::world::state::object_table::{ObjectId, Objects};
use std::ops::Range;
use std::sync::Arc;

impl FigureLit {
    fn update(&mut self, scene: &SceneLights, body: &Body, subset: Option<&[i32]>, dt: f32) {
        let stamp = scene.manager.layout_stamp();
        let shaded = scene.manager.sun().occludable && subset.is_some_and(|ids| ids.first() != Some(&-1));
        let target = if shaded { SHADED_SUN } else { 1.0 };
        let layout_changed = self.layout_stamp != stamp;
        if layout_changed {
            self.layout_stamp = stamp;
            self.sun_share = target;
        } else {
            let gap = target - self.sun_share;
            self.sun_share += (dt * FADE_RATE).min(gap.abs()).copysign(gap);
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

/// An Object of a figure as the frame finds it: the figure it is of, its meshes, and whether a camera draws any.
struct FigureMesh {
    object: Entity,
    figure: Entity,
    mesh: Entity,
    seen: bool,
}

/// Where an Object of a figure stands this frame, in the level's space: its entity's place and turn, and the world
/// translation of the node it tracks.
#[derive(Clone, Copy)]
struct Stands {
    place: paragon_core::math::Vec3,
    orientation: paragon_core::math::Quat,
    tracked: Option<paragon_core::math::Vec3>,
}

/// An Object of a figure a camera draws this frame, as [`light_figures`] found it: its meshes, where it stands, and its
/// figure's room and light subset.
struct FigureBody {
    object: Entity,
    meshes: Range<usize>,
    stands: Stands,
    room: Option<i32>,
    subset: Option<usize>,
}

#[derive(Default)]
pub(super) struct VisibleFigures {
    meshes: Vec<FigureMesh>,
    bodies: Vec<FigureBody>,
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct RoomLookup<'w, 's> {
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
        ),
    >,
}

/// Gather the visible figure Objects and the bounds, room and subset their light selection uses.
/// A mesh belongs to its nearest [`FigureObject`] ancestor, or the figure itself. An attached Object
/// uses its figure's room and subset. Hidden Objects retain their material lighting.
pub(super) fn light_figures(
    lookup: RoomLookup,
    lights: Option<Res<LevelLights>>,
    shown: Option<Res<crate::world::level::ShownArea>>,
    grids: Option<Res<paragon_core::ai::pathfinding::area_grids::AreaGrids>>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    parents: Query<&ChildOf>,
    figures: Query<
        (
            &Transform,
            crate::scripting::objects::Naming,
            Option<&HeldSubset>,
            Option<&HeldRoom>,
        ),
        Or<(With<DrawnAs>, With<Player>)>,
    >,
    objects: Query<&FigureObject>,
    nodes: Query<&GlobalTransform>,
    meshes: Query<(Entity, &PathMaterials, &ViewVisibility)>,
    mut scratch: Local<Arc<VisibleFigures>>,
    mut locations: Local<EntityHashMap<(Option<i32>, Option<usize>)>>,
) -> Arc<VisibleFigures> {
    // The piped consumer releases its reference before the next frame.
    let VisibleFigures { meshes: parts, bodies } = Arc::get_mut(&mut scratch).expect("figure scratch is unique");
    parts.clear();
    bodies.clear();
    locations.clear();
    let (Some(_), Ok(root)) = (lights, roots.single()) else {
        return Arc::clone(&scratch);
    };
    for (entity, path, seen) in &meshes {
        if !matches!(path.vanilla, Vanilla::Character(_)) {
            continue;
        }
        // The figure the mesh is a part of (the creature, or the hero, it is or is under) and the Object it is a node
        // of.
        let mut nearest_object = None;
        let mut figure = None;
        for ancestor in std::iter::once(entity).chain(parents.iter_ancestors(entity)) {
            if figures.contains(ancestor) {
                figure = Some(ancestor);
                break;
            }
            if nearest_object.is_none() && objects.contains(ancestor) {
                nearest_object = Some(ancestor);
            }
        }
        let Some(figure) = figure else { continue };
        let object = nearest_object.unwrap_or(figure);
        parts.push(FigureMesh {
            object,
            figure,
            mesh: entity,
            seen: seen.get(),
        });
    }
    if parts.is_empty() {
        return Arc::clone(&scratch);
    }
    parts.sort_unstable_by_key(|part| part.object);
    let ground = crate::movement::ground::walk_scene();
    let area = shown
        .and_then(|shown| shown.0)
        .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID);
    let grid = grids.as_deref().and_then(|grids| grids.get(area));
    let has_script = lookup.module.is_some();
    let table = lookup.table.as_deref();
    let to_level = root.affine().inverse();
    let mut end = 0;
    for group in parts.chunk_by(|a, b| a.object == b.object) {
        let start = end;
        end += group.len();
        if !group.iter().any(|part| part.seen) {
            continue;
        }
        let part = &group[0];
        let object_entity = part.object;
        let (Ok((transform, object, held_subset, held_room)), Ok(global)) =
            (figures.get(part.figure), nodes.get(object_entity))
        else {
            continue;
        };
        let &(room, subset) = &*locations.entry(part.figure).or_insert_with(|| {
            let at = transform.translation;
            let room = ground.as_ref().and_then(|g| {
                if let Some(held) = held_room {
                    return Some(held.0);
                }
                match (
                    crate::scripting::objects::named_in(&lookup.ids, object),
                    has_script.then_some(table).flatten(),
                ) {
                    (Some(id), Some(table)) => {
                        let entity = table.entity(id)?;
                        let (obj, place, model, creature) = lookup.objects.get(entity).ok()?;
                        let place = place?;
                        let area_valid = table
                            .entity(place.area)
                            .and_then(|area_e| lookup.objects.get(area_e).ok())
                            .is_some_and(|(a, ..)| a.kind == ObjectType::Area);
                        g.room_of_parts(id, obj, place, area_valid, model, creature)
                    }
                    _ => Some(g.room_at(at.to_array())),
                }
            });
            let subset = light_subset_of(held_subset.map(|h| h.0), || {
                grid.and_then(|g| g.light_subset(at.truncate().core()))
            });
            (room, subset)
        });
        let (_, orientation, place) = (to_level * global.affine()).to_scale_rotation_translation();
        let tracked = objects
            .get(object_entity)
            .ok()
            .and_then(|o| o.root)
            .and_then(|node| nodes.get(node).ok())
            .map(|node| to_level.transform_point3(node.translation()).core());
        bodies.push(FigureBody {
            object: object_entity,
            meshes: start..end,
            stands: Stands {
                place: place.core(),
                orientation: orientation.core(),
                tracked,
            },
            room,
            subset,
        });
    }
    Arc::clone(&scratch)
}

/// Select lights once per visible Object using its world bounding sphere, or its position when it
/// has no bounds. Reuse the collected point lights for each mesh material on the Object.
pub(super) fn fill_figures(
    In(visible): In<Arc<VisibleFigures>>,
    mut commands: Commands,
    lights: Option<Res<LevelLights>>,
    mut character_lights: Option<ResMut<CharacterLights>>,
    time: Res<Time>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    mut objects: Query<(Option<&mut FigureLit>, Option<&mut FigureObject>)>,
    meshes: Query<(&PathMaterials, Option<&MeshMaterial3d<DaoCharacter>>)>,
    mut materials: ResMut<Assets<DaoCharacter>>,
    mut points: Local<Vec<PointLight>>,
) {
    let (Some(lights), Ok(root)) = (lights, roots.single()) else {
        return;
    };
    let scene = &lights.scene;
    let dt = time.delta_secs();
    let sun = scene.manager.sun();
    let sun_direction = crate::coords::to_bevy(sun.direction.glam())
        .normalize_or_zero()
        .extend(1.0);
    let [r, g, b, a] = sun.figure_colour;
    let sun_rgb = uniform_rgb(Vec3::new(r, g, b));
    for figure in &visible.bodies {
        let Ok((lit, mut bounds)) = objects.get_mut(figure.object) else {
            continue;
        };
        let mut no_box = ObjectBounds::default();
        let bounds = bounds.as_deref_mut().map_or(&mut no_box, |o| &mut o.bounds);
        bounds.place = figure.stands.place;
        bounds.orientation = figure.stands.orientation;
        bounds.tracked = figure.stands.tracked;
        let body = Body::of_object(bounds, figure.room);
        let subset = scene.figure_subset(figure.subset);
        let mut new_state = FigureLit::default();
        let needs_state = lit.is_none();
        let state = lit.map_or(&mut new_state, Mut::into_inner);
        state.update(scene, &body, subset, dt);
        let (sun_colour, sun_direction) = match scene.low_detail_figure_sun(&body, subset) {
            Some(fallback) => (
                light_colour(Vec4::from_array(fallback.colour), 1.0),
                crate::coords::to_bevy(fallback.direction.glam())
                    .normalize_or_zero()
                    .extend(1.0),
            ),
            None => ((sun_rgb * state.sun_share).extend(a), sun_direction),
        };
        let probe = state.probe.and_then(|id| scene.probe_index(id));
        let irradiance = probe
            .and_then(|i| lights.probes.get(i))
            .map_or(&NO_IRRADIANCE, |p| &p.irradiance);
        let irradiance = std::array::from_fn(|i| Vec4::from_slice(&irradiance[i * 4..i * 4 + 4]));
        let cube = probe
            .and_then(|i| lights.probe_cubes.get(i))
            .unwrap_or(&lights.black_cube);
        if needs_state {
            commands.entity(figure.object).insert(new_state);
        }

        points.clear();
        points.extend(scene.figure_points(&body, subset).filter_map(|(_, light)| {
            let point = light.point()?;
            Some(PointLight {
                position: root.transform_point(light.place.glam()),
                reach: point.radius,
                colour: light_colour(Vec4::from_array(light.colour()), point.flicker * point.intensity).truncate(),
            })
        }));
        for part in &visible.meshes[figure.meshes.clone()] {
            let Ok((path, bound)) = meshes.get(part.mesh) else {
                continue;
            };
            let Vanilla::Character(vanilla) = &path.vanilla else {
                continue;
            };
            let mut fill = |handle| {
                fill_figure(
                    &mut materials,
                    character_lights.as_deref_mut(),
                    handle,
                    &points,
                    sun_colour,
                    sun_direction,
                    &irradiance,
                    cube,
                );
            };
            fill(vanilla);
            if let Some(bound) = bound
                && bound.0 != *vanilla
            {
                fill(&bound.0);
            }
        }
    }
}

/// The irradiance of a state with no probe: `Math::Matrix4x4f::GetZero`'s (0x004D33C0) zero matrix, thrice
/// (0x0046B859-0x0046B8F2).
const NO_IRRADIANCE: [f32; 48] = [0.0; 48];
/// The ambient register's w (`FLD1` at 0x0046B2B0).
pub(super) const AMBIENT_W: f32 = 1.0;

/// Bind the full point-light slice and the sun and probe uniforms to a figure's material.
fn fill_figure(
    materials: &mut ResMut<Assets<DaoCharacter>>,
    character_lights: Option<&mut CharacterLights>,
    handle: &Handle<DaoCharacter>,
    points: &[PointLight],
    sun_colour: Vec4,
    sun_direction: Vec4,
    irradiance: &[Vec4; 12],
    cube: &Handle<Image>,
) {
    let Some(material) = materials.get(handle) else { return };
    let params = &material.params;
    let mut ambient = params.ambient;
    ambient.w = AMBIENT_W;
    let inline_count = points.len().min(params.light_position_reach.len());
    let points_changed = params.misc.z != points.len() as f32
        || !points[..inline_count]
            .iter()
            .copied()
            .map(CharacterLightData::from)
            .zip(params.light_position_reach.into_iter().zip(params.light_color))
            .all(|(light, (position, colour))| light.pos_reach == position && light.color == colour)
        || !points[inline_count..]
            .iter()
            .copied()
            .map(CharacterLightData::from)
            .eq(params.extra_lights.iter().copied());
    let uniforms_changed = ambient != params.ambient
        || params.dynamic_light != [Vec4::ZERO; 2]
        || sun_colour != params.sun_color
        || sun_direction != params.sun_direction
        || *irradiance != params.irradiance
        || *cube != material.reflection;
    if uniforms_changed {
        if let Some(mut material) = materials.get_mut(handle) {
            let params = &mut material.params;
            params.ambient = ambient;
            if points_changed {
                params.set_lights(points);
            }
            params.dynamic_light = [Vec4::ZERO; 2];
            params.sun_color = sun_colour;
            params.sun_direction = sun_direction;
            params.irradiance = *irradiance;
            if *cube != material.reflection {
                material.reflection = cube.clone();
            }
        }
    } else if points_changed {
        // Point lights are read from the shared `CHARACTER_LIGHTS` storage buffer rather than the
        // material uniform block. Keep the material untracked on flicker updates so Bevy does not
        // rebuild its bind group unless `sync_character_lights` changes `light_slice`.
        if let Some(material) = materials.get_mut_untracked(handle) {
            material.params.set_lights(points);
            if let Some(character_lights) = character_lights {
                character_lights.mark_dirty();
            }
        }
    }
}
