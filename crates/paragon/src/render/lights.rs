//! The scene's lights in the frame: the draw's side of core's light manager (`paragon_core::rendering::lights`), which
//! holds the rules; here are the Bevy systems that hand it what it asks of the host and bind what it gives.
//!
//! Each frame, in order (as `TickScene` 0x0052A090 and `Renderer::DrawVisible` 0x0045BDB0 run it):
//! 1. [`prepare_lights`]: the manager is told the controlled creature's place and the focus room's dynamic shadow, and
//!    prepares the frame (the frame stamp, the shadows' way, the sun); the lights' waves step;
//! 2. [`light_figures`]: each Object of a figure a camera sees (the body, a held weapon: [`FigureObject`]) is chosen
//!    for once, as one body (an Object with a mesh of class `character` has one light state, 0x00568590), from its
//!    world bounding sphere, its figure's room and light subset; its point lights, sun and probe go into its meshes' materials;
//! 3. [`light_level_meshes`]: while the level has dynamic lights (an effect's), each level mesh a camera sees has its
//!    dynamic group chosen, and its dynamic register bound on a copy of its material while a light is held;
//! 4. [`flicker_statics`]: each flickering lamp updates its shared entry in the scene light buffer.

use crate::render::frame_space::{srgb_to_linear_rgb, vanilla_gamma_enabled};
use crate::render::material::TakesDynamicLight;
#[cfg(test)]
use crate::render::material::character::DaoCharacterParams;
use crate::render::material::character::{CharacterLightData, DaoCharacter};
use crate::render::material::static_mesh::{DaoStatic, PointLight, SceneLights as GpuSceneLights};
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::scripting::rules;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::drawing::StaticLevelLamps;
use crate::world::level::lights::{LevelLights, SceneLights};
use crate::world::level::{LevelRoot, creature_spawn::DrawnAs, hero::Player};
use bevy::camera::primitives::Aabb;
use bevy::prelude::*;
use paragon_core::rendering::lights::LightId;
use paragon_core::rendering::lights::choice::{FADE_RATE, FADE_SECONDS};
use paragon_core::rendering::lights::manager::{LightManager, SHADED_SUN};
use paragon_core::rendering::lights::node::Body;
use paragon_core::rendering::lights::state::{LightState, LitBy, Registers, SunRegister};
use paragon_core::rendering::lights::subset::light_subset_of;
use paragon_core::rendering::scene_object::ObjectBounds;
use std::ops::Range;
use std::sync::Arc;

pub(crate) fn uniform_rgb_in_mode(rgb: Vec3, vanilla_gamma: bool) -> Vec3 {
    if vanilla_gamma {
        rgb
    } else {
        // Light and VFX uniforms can use signed values.
        let linear = srgb_to_linear_rgb(rgb.abs());
        Vec3::new(
            linear.x.copysign(rgb.x),
            linear.y.copysign(rgb.y),
            linear.z.copysign(rgb.z),
        )
    }
}

/// Authored RGB in the frame's working space.
pub(crate) fn uniform_rgb(rgb: Vec3) -> Vec3 {
    uniform_rgb_in_mode(rgb, vanilla_gamma_enabled())
}

/// Convert RGB while preserving alpha or any unrelated scalar packed into w.
pub(crate) fn uniform_rgba(rgba: Vec4) -> Vec4 {
    uniform_rgb(rgba.truncate()).extend(rgba.w)
}

fn light_colour(rgba: Vec4, factor: f32, vanilla_gamma: bool) -> Vec4 {
    (uniform_rgb_in_mode(rgba.truncate(), vanilla_gamma) * factor).extend(rgba.w)
}

/// Keep light choice and fades in DAO's space. Only the colours sent to the GPU need decoding.
fn draw_registers(state: &LightState, manager: &LightManager, base_sun: [f32; 4]) -> Registers {
    let mut registers = state.registers(|id| manager.light(id));
    if vanilla_gamma_enabled() {
        return registers;
    }

    let [dynamic, statics, ..] = state.held();
    for (held, draw) in [(dynamic, &mut registers.dynamic), (statics, &mut registers.statics)] {
        // Match the core register builder's filtering and multiplication order.
        let points = held.slots().iter().filter_map(|slot| {
            let node = manager.light(slot.light)?;
            let point = node.point()?;
            Some((node.colour(), point.flicker * point.intensity * slot.weight()))
        });
        for (lit, (base, factor)) in draw.iter_mut().zip(points) {
            lit.colour = light_colour(Vec4::from_array(base), factor, false).to_array();
        }
    }

    let base = Vec4::from_array(base_sun);
    // With a black layout sun, the low-detail fallback register may hold a lamp's unweighted colour.
    let colour = if base.truncate() == Vec3::ZERO {
        light_colour(Vec4::from_array(registers.sun.colour), 1.0, false)
    } else {
        light_colour(base, state.sun_share(), false)
    };
    registers.sun.colour = colour.to_array();
    registers
}

pub struct SceneLightsPlugin;

impl Plugin for SceneLightsPlugin {
    fn build(&self, app: &mut App) {
        // After the cameras' culling and before the lights' (which marks visible what only a shadow sees): the meshes a
        // camera draws this frame, as the engine's visible list.
        app.add_systems(
            PostUpdate,
            prepare_lights
                .after(TransformSystems::Propagate)
                .before(bevy::light::SimulationLightSystems::UpdateDirectionalLightCascades),
        )
        .add_systems(
            PostUpdate,
            (light_figures.pipe(fill_figures), light_level_meshes, flicker_statics)
                .chain()
                .after(prepare_lights)
                .after(bevy::camera::visibility::VisibilitySystems::CheckVisibility)
                .before(bevy::light::SimulationLightSystems::CheckLightVisibility),
        );
    }
}

/// The sun and probe state on the Object, shared by all its character materials.
#[derive(Component, Default)]
pub struct FigureLit {
    layout_stamp: u32,
    sun_share: f32,
    probe: Option<LightId>,
    probe_fade: Option<f32>,
}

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

/// A level mesh's light state, kept while effects' lights may reach it.
#[derive(Component, Default)]
pub struct LevelLit(LightState);

/// The light subset index a cut set on an actor's model (`Actor::SetModelPlace` 0x007CF450, core's
/// `lights::subset::CutActorSubset`): the figure is shaded by it in place of the one under where it stands, until the
/// cut lets the actor go. -1 is none.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldSubset(pub i32);

/// The room a cut gave the model of a figure of its own (`EC::Cutscene::Actor::UpdateRoom` 0x007D06C0 through
/// `Object::SetRoom` 0x00548D50): the figure's lights are chosen by it in place of the room under where it stands.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldRoom(pub i32);

/// A mesh drawn with an effect's light: its own copy of its material while lit, and the shared one it had, put back
/// when no effect's light reaches it.
#[derive(Component)]
pub struct EffectLit<M: Material> {
    shared: Handle<M>,
    own: Handle<M>,
}

/// `PrepareFrame` (0x00462360) and the controllers' update: the controlled creature's place is the scene's player
/// position (`CCCreature::OnPositionChanged` 0x006B5EF0 -> `SetPlayerPosition` 0x005387B0); the focus room is the room
/// of the controlled creature (`CCObject::UpdateControlledRoom` 0x00697930), or of the cutscene's camera while one
/// plays (`GameModeCutscene::Update` 0x00692C60); then the frame is prepared and every light's wave steps.
pub(crate) fn prepare_lights(
    lights: Option<ResMut<LevelLights>>,
    party: Option<Res<paragon_core::game::party::PartyData>>,
    cutscenes: Option<Res<crate::conversation::cutscene::Cutscenes>>,
    creatures: Query<&Transform>,
    objects: crate::scripting::ObjectDrawings,
    time: Res<Time>,
) {
    let Some(mut lights) = lights else { return };
    let lights = &mut *lights;
    let controlled = party
        .as_deref()
        .map(paragon_core::game::party::selection::controlled)
        .and_then(|id| creatures.get(objects.entity(id)?).ok())
        .map(|t| t.translation);
    let ground = crate::movement::ground::walk_scene();
    let camera = cutscenes
        .as_ref()
        .and_then(|c| c.playing.as_ref())
        .and_then(|p| p.camera)
        .map(|(eye, _, _)| eye.core());
    let focus = controlled.and_then(|at| {
        let place = paragon_core::rendering::shadow_partition::focus_place(at.core(), camera);
        let room = ground.as_ref()?.room_at(place.to_array());
        lights.shadow_rooms.get(&room).copied()
    });
    let manager = &mut lights.scene.manager;
    if let Some(at) = controlled {
        manager.set_player_position(at.core());
    }
    manager.prepare_frame(focus);
    manager.advance_flicker(time.delta_secs());
}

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
struct VisibleFigures {
    meshes: Vec<FigureMesh>,
    bodies: Vec<FigureBody>,
}

/// Gather the visible figure Objects and the bounds, room and subset their light selection uses.
/// A mesh belongs to its nearest [`FigureObject`] ancestor, or the figure itself. An attached Object
/// uses its figure's room and subset. Hidden Objects retain their material lighting.
fn light_figures(
    world: &World,
    lights: Option<Res<LevelLights>>,
    shown: Option<Res<crate::world::level::ShownArea>>,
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
) -> Arc<VisibleFigures> {
    // The piped consumer releases its reference before the next frame.
    let VisibleFigures { meshes: parts, bodies } = Arc::get_mut(&mut scratch).expect("figure scratch is unique");
    parts.clear();
    bodies.clear();
    let (Some(_), Ok(root)) = (lights, roots.single()) else {
        return Arc::clone(&scratch);
    };
    let script = rules::has_rules(world).then(|| rules::rules(world));
    let to_level = root.affine().inverse();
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
    parts.sort_unstable_by_key(|part| part.object);
    let ground = crate::movement::ground::walk_scene();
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
        let at = transform.translation;
        let object = crate::scripting::objects::named(world, object);
        let room = ground.as_ref().and_then(|g| match (held_room, object, script) {
            (Some(held), ..) => Some(held.0),
            (None, Some(object), Some(script)) => g.room_of(script, object),
            _ => Some(g.room_at(at.to_array())),
        });
        let subset = light_subset_of(held_subset.map(|h| h.0), || {
            script
                .and_then(|w| crate::movement::walk::shown_grid(w, shown.as_deref()))
                .and_then(|g| g.light_subset(at.truncate().core()))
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
fn fill_figures(
    In(visible): In<Arc<VisibleFigures>>,
    mut commands: Commands,
    lights: Option<Res<LevelLights>>,
    time: Res<Time>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    mut objects: Query<(Option<&mut FigureLit>, Option<&mut FigureObject>)>,
    meshes: Query<(&PathMaterials, Option<&MeshMaterial3d<DaoCharacter>>)>,
    mut materials: ResMut<Assets<DaoCharacter>>,
    mut points: Local<Vec<PointLight>>,
    mut vanilla_gamma: Local<Option<bool>>,
) {
    let (Some(lights), Ok(root)) = (lights, roots.single()) else {
        return;
    };
    let scene = &lights.scene;
    let vanilla_gamma = *vanilla_gamma.get_or_insert_with(vanilla_gamma_enabled);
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
        state.update(scene, &body, subset, time.delta_secs());
        let sun = scene.manager.sun();
        let fallback_sun = scene.low_detail_figure_sun(&body, subset);
        let SunRegister { direction, colour } = fallback_sun.unwrap_or(SunRegister {
            direction: sun.direction,
            colour: sun.figure_colour,
        });
        let sun_direction = crate::coords::to_bevy(direction.glam()).normalize_or_zero().extend(1.0);
        let sun_share = if fallback_sun.is_some() { 1.0 } else { state.sun_share };
        let sun_colour = light_colour(Vec4::from_array(colour), sun_share, vanilla_gamma);
        let probe = state.probe;
        if needs_state {
            commands.entity(figure.object).insert(new_state);
        }

        points.clear();
        points.extend(scene.figure_points(&body, subset).filter_map(|(_, light)| {
            let point = light.point()?;
            Some(PointLight {
                position: root.transform_point(light.place.glam()),
                reach: point.radius,
                colour: light_colour(
                    Vec4::from_array(light.colour()),
                    point.flicker * point.intensity,
                    vanilla_gamma,
                )
                .truncate(),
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
                    handle,
                    &points,
                    sun_colour,
                    sun_direction,
                    probe,
                    &lights,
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
const AMBIENT_W: f32 = 1.0;

/// A held light's registers in Bevy's world space: its place and reach, and its colour.
fn registers_of(lit: &LitBy, root: &GlobalTransform) -> [Vec4; 2] {
    let place = root.transform_point(lit.place.glam());
    [place.extend(lit.reach), Vec4::from_array(lit.colour)]
}

/// Bind the full point-light slice and the sun and probe uniforms to a figure's material.
fn fill_figure(
    materials: &mut Assets<DaoCharacter>,
    handle: &Handle<DaoCharacter>,
    points: &[PointLight],
    sun_colour: Vec4,
    sun_direction: Vec4,
    probe: Option<LightId>,
    lights: &LevelLights,
) {
    let Some(material) = materials.get(handle) else { return };
    let params = &material.params;
    let mut ambient = params.ambient;
    ambient.w = AMBIENT_W;
    let probe = probe.and_then(|id| lights.scene.probe_index(id));
    let irradiance = probe
        .and_then(|i| lights.probes.get(i))
        .map_or(&NO_IRRADIANCE, |p| &p.irradiance);
    let irradiance: [Vec4; 12] = std::array::from_fn(|i| Vec4::from_slice(&irradiance[i * 4..i * 4 + 4]));
    let cube = probe
        .and_then(|i| lights.probe_cubes.get(i))
        .unwrap_or(&lights.black_cube)
        .clone();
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
    let changed = points_changed
        || ambient != params.ambient
        || params.dynamic_light != [Vec4::ZERO; 2]
        || sun_colour != params.sun_color
        || sun_direction != params.sun_direction
        || irradiance != params.irradiance
        || cube != material.reflection;
    if changed && let Some(mut material) = materials.get_mut(handle) {
        let params = &mut material.params;
        params.ambient = ambient;
        if points_changed {
            params.set_lights(points);
        }
        params.dynamic_light = [Vec4::ZERO; 2];
        params.sun_color = sun_colour;
        params.sun_direction = sun_direction;
        params.irradiance = irradiance;
        material.reflection = cube;
    }
}

/// `ChooseForLevel` (0x00464310) for each level mesh a camera draws, while the level has dynamic lights: its dynamic
/// group chosen each frame, the first held light bound on its own copy of its material (registers 9 and 11), and the
/// shared material put back when it holds none. Its static lamps, probe and ambient are its instance row's, chosen as
/// the level loaded (world/level/lights.rs `level_choice`).
fn light_level_meshes(
    mut commands: Commands,
    lights: Option<Res<LevelLights>>,
    time: Res<Time>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    mut meshes: Query<(
        Entity,
        &MeshMaterial3d<DaoStatic>,
        &GlobalTransform,
        &Aabb,
        &ViewVisibility,
        Option<&crate::world::rooms::RoomMember>,
        Option<&mut LevelLit>,
        Option<&EffectLit<DaoStatic>>,
    )>,
    mut materials: ResMut<Assets<DaoStatic>>,
) {
    let (Some(lights), Ok(root)) = (lights, roots.single()) else {
        return;
    };
    let manager = &lights.scene.manager;
    let any_dynamic = !manager
        .list(paragon_core::rendering::lights::manager::ListKind::LevelDynamic)
        .is_empty();
    let to_level = root.affine().inverse();
    let dt = time.delta_secs();
    for (entity, material, global, aabb, seen, room, lit, effect_lit) in &mut meshes {
        if !seen.get() || (!any_dynamic && lit.is_none()) {
            continue;
        }
        // A copy put aside by another change of the mesh's material is let go.
        let effect_lit = match effect_lit {
            Some(own) if own.own == material.0 => Some(own),
            Some(own) => {
                materials.remove(&own.own);
                commands.entity(entity).remove::<EffectLit<DaoStatic>>();
                None
            }
            None => None,
        };
        let centre = to_level.transform_point3(global.transform_point(Vec3::from(aabb.center)));
        let body = Body {
            centre: centre.core(),
            radius: Vec3::from(aabb.half_extents).length() * global.scale().max_element(),
            room: room.map(|r| r.0),
        };
        let registers = if let Some(mut lit) = lit {
            manager.choose_for_level(&mut lit.0, &body, None, true, false, dt);
            draw_registers(&lit.0, manager, manager.sun().level_colour)
        } else {
            let mut state = LevelLit::default();
            manager.choose_for_level(&mut state.0, &body, None, true, false, dt);
            let registers = draw_registers(&state.0, manager, manager.sun().level_colour);
            commands.entity(entity).insert(state);
            registers
        };
        let light = registers.dynamic.first().map(|lit| registers_of(lit, root));
        bind_dynamic_light(&mut commands, &mut materials, entity, material, effect_lit, light);
    }
}

/// A level mesh's dynamic register on its own copy of its material: made when a light is first held, changed as the
/// light changes, and let go (the shared material put back) when it holds none.
fn bind_dynamic_light<M: TakesDynamicLight>(
    commands: &mut Commands,
    materials: &mut Assets<M>,
    entity: Entity,
    material: &MeshMaterial3d<M>,
    lit: Option<&EffectLit<M>>,
    light: Option<[Vec4; 2]>,
) {
    match (light, lit) {
        (Some(light), Some(lit)) => {
            if materials.get(&lit.own).is_some_and(|m| m.dynamic_light() != light)
                && let Some(mut m) = materials.get_mut(&lit.own)
            {
                m.set_dynamic_light(light);
            }
        }
        (Some(light), None) => {
            let Some(mut own) = materials.get(&material.0).cloned() else {
                return;
            };
            own.set_dynamic_light(light);
            let own = materials.add(own);
            commands.entity(entity).insert((
                MeshMaterial3d(own.clone()),
                EffectLit {
                    shared: material.0.clone(),
                    own,
                },
            ));
        }
        (None, Some(lit)) => {
            commands
                .entity(entity)
                .insert(MeshMaterial3d(lit.shared.clone()))
                .remove::<EffectLit<M>>();
            materials.remove(&lit.own);
        }
        (None, None) => {}
    }
}

fn flickered_color(scene: &SceneLights, index: usize, color: Vec3) -> Vec4 {
    let flicker = scene
        .lamp_id(index)
        .and_then(|id| scene.manager.light(id))
        .and_then(|light| light.point())
        .map_or(1.0, |point| point.flicker);
    light_colour(color.extend(1.0), flicker, vanilla_gamma_enabled())
}

/// The stage has its own lamps and wave state, at a different offset in the same GPU buffer.
#[derive(Component)]
pub(crate) struct StageLampFlicker {
    scene: SceneLights,
    first: u32,
    lamps: Vec<(usize, Vec3)>,
}

impl StageLampFlicker {
    #[cfg(feature = "gui")]
    pub(crate) fn new(scene: SceneLights, first: u32, lamps: &[crate::world::level::lights::LevelLamp]) -> Self {
        Self {
            scene,
            first,
            lamps: lamps
                .iter()
                .enumerate()
                .filter(|(_, lamp)| lamp.flicker.variation > 0.0)
                .map(|(index, lamp)| (index, lamp.colour))
                .collect(),
        }
    }
}

/// Update each lamp once. Meshes continue to reference the same indices throughout the flicker.
pub(super) fn flicker_statics(
    lights: Option<Res<LevelLights>>,
    level: Option<Res<StaticLevelLamps>>,
    mut scene_lights: ResMut<GpuSceneLights>,
    mut stages: Query<&mut StageLampFlicker>,
    time: Res<Time>,
) {
    if let (Some(lights), Some(level)) = (lights, level) {
        for index in 0..lights.lamp_count() {
            if let Some(lamp) = lights.lamp(index)
                && lamp.flicker.variation > 0.0
            {
                let at = level.first + u32::try_from(index).expect("scene light index fits u32");
                scene_lights.set_color(at, flickered_color(&lights.scene, index, lamp.colour));
            }
        }
    }
    for mut stage in &mut stages {
        let StageLampFlicker { scene, first, lamps } = &mut *stage;
        scene.manager.advance_flicker(time.delta_secs());
        for &(index, color) in &*lamps {
            let at = *first + u32::try_from(index).expect("scene light index fits u32");
            scene_lights.set_color(at, flickered_color(scene, index, color));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::level::lights::LevelLamp;
    use paragon_core::rendering::lights::manager::Flicker;

    fn lamp(x: f32) -> LevelLamp {
        LevelLamp {
            at: Vec3::new(x, 0.0, 0.0),
            colour: Vec3::splat(3.0),
            radius: 10.0,
            version: 0,
            is_static: true,
            room: None,
            flicker: Flicker::default(),
        }
    }

    /// A level of one figure lamp beside the origin, its root, and the frame's choice as `Renderer::DrawVisible`
    /// (0x0045BDB0) runs it: no device, no window.
    fn level() -> App {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<DaoCharacter>>()
            .insert_resource(LevelLights::of_fills(vec![lamp(1.0)], 3))
            .add_systems(Update, (prepare_lights, light_figures.pipe(fill_figures)).chain());
        app.world_mut().spawn((LevelRoot, GlobalTransform::default()));
        app
    }

    /// Fixture: a figure's material, its registers empty.
    fn character() -> DaoCharacter {
        use crate::render::state::Draw;
        DaoCharacter {
            params: DaoCharacterParams::default(),
            decal: default(),
            tint_mask: default(),
            normal_map: default(),
            specular_mask: default(),
            noise: default(),
            reflection: default(),
            emissive: default(),
            emotions_mask0: default(),
            emotions_mask1: default(),
            emotions_normal: default(),
            age_normal: default(),
            brow_stubble: default(),
            brow_stubble_normal: default(),
            gore: default(),
            remote_decal: default(),
            state: Draw::opaque(),
            order: 0.0,
            after_opaque: false,
        }
    }

    /// A figure with one mesh at the origin, in the camera's visible list or out of it.
    fn figure(app: &mut App, seen: ViewVisibility) -> Entity {
        let material = app.world_mut().resource_mut::<Assets<DaoCharacter>>().add(character());
        app.world_mut()
            .spawn((
                Player,
                Transform::default(),
                GlobalTransform::default(),
                PathMaterials {
                    vanilla: Vanilla::Character(material),
                    instance: None,
                },
                seen,
            ))
            .id()
    }

    /// A mesh a camera draws, of a figure's material, under `parent`.
    fn mesh_under(app: &mut App, parent: Entity) -> Entity {
        let material = app.world_mut().resource_mut::<Assets<DaoCharacter>>().add(character());
        app.world_mut()
            .spawn((
                GlobalTransform::default(),
                PathMaterials {
                    vanilla: Vanilla::Character(material),
                    instance: None,
                },
                ViewVisibility::VISIBLE,
                ChildOf(parent),
            ))
            .id()
    }

    /// An Object of a figure under `parent`: a box two high about its feet, tracking no node.
    fn object_under(app: &mut App, parent: Entity) -> Entity {
        let bounds = ObjectBounds::instantiate([[-0.5, -0.5, 0.0, 1.0], [0.5, 0.5, 2.0, 1.0]], []);
        app.world_mut()
            .spawn((
                FigureObject { bounds, root: None },
                GlobalTransform::default(),
                ChildOf(parent),
            ))
            .id()
    }

    fn frame(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(seconds));
        app.update();
    }

    #[test]
    fn light_uniforms_preserve_signed_headroom() {
        let authored = Vec3::new(-2.0, -0.0, 2.0);
        let linear = uniform_rgb_in_mode(authored, false);
        assert!(linear.abs_diff_eq(Vec3::new(-4.953846, 0.0, 4.953846), 1e-5));
        assert_eq!(linear.y.to_bits(), (-0.0_f32).to_bits());
        assert_eq!(
            uniform_rgb_in_mode(authored, true).to_array().map(f32::to_bits),
            authored.to_array().map(f32::to_bits)
        );
    }

    #[test]
    fn point_light_scales_the_decoded_colour_and_preserves_alpha() {
        let base = Vec4::new(0.5, 0.25, 2.0, 0.75);
        let legacy = light_colour(base, 0.5, true);
        let hdr = light_colour(base, 0.5, false);
        assert_eq!(
            legacy.to_array().map(f32::to_bits),
            [0.25_f32, 0.125, 1.0, 0.75].map(f32::to_bits)
        );
        assert!(hdr.abs_diff_eq(Vec4::new(0.10702057, 0.025438045, 2.476923, 0.75), 1e-6));
    }

    #[test]
    fn figure_sun_share_multiplies_the_draw_space_colour() {
        use paragon_core::rendering::lights::node::RoomLights;
        use paragon_core::rendering::lights::sun::{LayoutSun, SceneLayout};

        let colour = [0.5, 0.25, 2.0, 0.75];
        let mut manager = LightManager::new(1);
        manager.set_layout(
            SceneLayout::Terrain(LayoutSun {
                direction: Vec3::NEG_Z.core(),
                level_colour: colour,
                figure_colour: colour,
                occludable: true,
            }),
            RoomLights::default(),
            vec![Vec::new()],
        );
        manager.prepare_frame(None);
        let mut state = LightState::default();
        let body = Body {
            centre: Vec3::ZERO.core(),
            radius: 0.0,
            room: None,
        };
        manager.choose_for_figure(&mut state, &body, Some(0), 0.0);
        assert_eq!(state.sun_share(), 0.1);
        let draw = draw_registers(&state, &manager, colour);
        let expected = light_colour(Vec4::from_array(colour), 0.1, vanilla_gamma_enabled());
        assert_eq!(draw.sun.colour, expected.to_array());
    }

    /// `DrawVisible` (0x0045BDB0, 0x0045BE65): only a figure a camera draws is chosen for, in the very frame it comes
    /// into view (its first choice at once, in full); one out of view keeps what it held, its fades not run.
    #[test]
    fn a_figure_is_chosen_only_while_a_camera_draws_it() {
        let mut app = level();
        let seen = figure(&mut app, ViewVisibility::VISIBLE);
        let never = figure(&mut app, ViewVisibility::HIDDEN);
        frame(&mut app, 0.0);
        assert!(app.world().get::<FigureLit>(seen).is_some());
        assert!(app.world().get::<FigureLit>(never).is_none());
        *app.world_mut().get_mut::<ViewVisibility>(seen).unwrap() = ViewVisibility::HIDDEN;
        frame(&mut app, 0.1);
        assert_eq!(character_params(&app, seen).misc.z, 1.0, "out of view: as it was");
        *app.world_mut().get_mut::<ViewVisibility>(never).unwrap() = ViewVisibility::VISIBLE;
        frame(&mut app, 0.1);
        assert_eq!(character_params(&app, never).misc.z, 1.0, "lit the frame it is seen");
    }

    /// `ObjectBlueprint::Instantiate` (0x00568590), `BoundsOf` (0x00462520): each Object of a figure (its body, a
    /// weapon it holds) shall have one light state, chosen once for all its meshes, and the figure none of its own.
    #[test]
    fn each_object_of_a_figure_has_one_light_state() {
        let mut app = level();
        let figure = app
            .world_mut()
            .spawn((Player, Transform::default(), GlobalTransform::default()))
            .id();
        let body = object_under(&mut app, figure);
        let head = mesh_under(&mut app, body);
        mesh_under(&mut app, head);
        let weapon = object_under(&mut app, head);
        mesh_under(&mut app, weapon);
        frame(&mut app, 0.0);
        for object in [body, weapon] {
            assert!(app.world().get::<FigureLit>(object).is_some(), "{object:?}");
        }
        assert!(app.world().get::<FigureLit>(figure).is_none());
        assert!(
            app.world().get::<FigureLit>(head).is_none(),
            "a mesh is lit by its Object's state"
        );
    }

    fn character_params(app: &App, entity: Entity) -> &DaoCharacterParams {
        let path = app.world().get::<PathMaterials>(entity).unwrap();
        let Vanilla::Character(handle) = &path.vanilla else {
            panic!("expected a character material");
        };
        &app.world()
            .resource::<Assets<DaoCharacter>>()
            .get(handle)
            .unwrap()
            .params
    }

    #[test]
    fn visible_character_receives_all_reaching_lights_and_clears_departed_lights() {
        use paragon_core::rendering::lights::manager::ListKind;

        let mut app = level();
        let mut level_lamps: Vec<_> = (4..10)
            .map(|x| LevelLamp {
                is_static: x < 7,
                ..lamp(x as f32)
            })
            .collect();
        level_lamps.push(lamp(20.0));
        let fills = vec![
            lamp(1.0),
            lamp(2.0),
            LevelLamp {
                is_static: false,
                ..lamp(3.0)
            },
        ];
        app.insert_resource(LevelLights::of_lamps(level_lamps, fills, 3));
        let entity = figure(&mut app, ViewVisibility::VISIBLE);

        frame(&mut app, 0.0);
        let params = character_params(&app, entity);
        assert_eq!(params.misc.z, 9.0);
        assert_eq!(params.dynamic_light, [Vec4::ZERO; 2]);
        assert_eq!(params.extra_lights.len(), 5);
        let capacity = params.extra_lights.capacity();
        let level_dynamic = {
            let lights = app.world().resource::<LevelLights>();
            lights.scene.manager.list(ListKind::LevelDynamic).to_vec()
        };
        {
            let mut lights = app.world_mut().resource_mut::<LevelLights>();
            let manager = &mut lights.scene.manager;
            manager.light_mut(level_dynamic[0]).unwrap().shown = false;
            manager
                .light_mut(level_dynamic[1])
                .unwrap()
                .point_mut()
                .unwrap()
                .intensity = 0.5;
            manager.remove_model(&level_dynamic[2..]);
        }
        frame(&mut app, 0.0);
        let params = character_params(&app, entity);
        assert_eq!(params.misc.z, 7.0);
        assert_eq!(params.extra_lights.capacity(), capacity);
        let positions: Vec<_> = params
            .light_position_reach
            .iter()
            .map(|p| p.x)
            .chain(params.extra_lights.iter().map(|light| light.pos_reach.x))
            .collect();
        assert_eq!(positions, [1.0, 2.0, 4.0, 5.0, 6.0, 3.0, 8.0]);
        assert_eq!(
            params.extra_lights.last().unwrap().color,
            (uniform_rgb(Vec3::splat(3.0)) * 0.5).extend(1.0),
        );
    }

    /// `LightState::Fill` (0x0046B260): the held static light's place and reach (the radius) and its colour times its
    /// weight go into the figure's material; the registers past it are zero; with no probe, zero irradiance and the
    /// black cube; the ambient's w is 1.
    #[test]
    fn a_figures_registers_go_into_its_material() {
        let mut app = level();
        let seen = figure(&mut app, ViewVisibility::VISIBLE);
        frame(&mut app, 0.0);
        let Some(PathMaterials {
            vanilla: Vanilla::Character(handle),
            ..
        }) = app.world().get::<PathMaterials>(seen)
        else {
            panic!("a figure's material")
        };
        let material = app.world().resource::<Assets<DaoCharacter>>().get(handle).unwrap();
        let params = &material.params;
        assert_eq!(params.light_position_reach[0], Vec4::new(1.0, 0.0, 0.0, 10.0));
        assert_eq!(params.light_color[0].truncate(), uniform_rgb(Vec3::splat(3.0)));
        assert_eq!(params.light_position_reach[1], Vec4::ZERO);
        assert!(params.irradiance.iter().all(|row| *row == Vec4::ZERO));
        assert_eq!(params.ambient.w, AMBIENT_W);
        assert_eq!(material.reflection, app.world().resource::<LevelLights>().black_cube);
    }
}
