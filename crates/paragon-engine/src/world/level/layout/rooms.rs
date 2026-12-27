//! The models and their node trees placed by a level's rooms.

use super::tells_texture_variant;
use crate::render::render_path::Vanilla;
use crate::world::level::lights::{LevelBody, LevelChoice, ObjectLighting, SceneLights};
use crate::world::level::loader::Loader;
use crate::world::level::{LevelBounds, quat};
use bevy::prelude::*;
use paragon_assets::Room;
use paragon_formats::level::layout::LevelRoom;

/// The EnvModelCutAwayOverride for which a room's model creation calls `Object::SetEnvModelCutAwayOverride` with false
/// (0x0053A73D): none of the model's meshes cut away.
const ENV_MODEL_CUT_AWAY_NONE: u8 = 1;
/// The EnvModelCutAwayOverride for which it calls it with true (0x0053A745): all of the model's meshes cut away.
const ENV_MODEL_CUT_AWAY_ALL: u8 = 2;

/// A drawable or emitter model placed in a room, already paired with its chunk-tile LOD state.
pub(in crate::world::level) struct PlacedRoomModel {
    pub(in crate::world::level) placed: paragon_assets::Placed,
    /// True in chunked exterior levels when this slot is present in `{stem}_0.rml` and empty in `{stem}_1.rml`.
    pub(in crate::world::level) fine_only: bool,
}

/// A room's `EnvRoomModelList` partitioned once at decode time into drawable models and `*_ll`/`*_lc` light layouts,
/// with nameless slots omitted.
pub(in crate::world::level) struct RoomModels {
    pub(in crate::world::level) models: Vec<PlacedRoomModel>,
    pub(in crate::world::level) light_layouts: Vec<paragon_assets::Placed>,
}

/// Whether a placed room model name refers to a room light layout (`*_ll` level lights or `*_lc` character lights).
///
/// Every shipped `*_ll.mmh` / `*_lc.mmh` holds only light, ambient, and probe nodes (`nplt`/`nalt`/`nlpr`), never
/// meshes, emitters, or cloth. Some vanilla rooms also list a `<room>_ll` in their `.rml` without shipping a
/// `<room>.rim` when the room uses only baked lightmaps.
fn is_light_layout_model(name: &str) -> bool {
    name.as_bytes()
        .last_chunk::<3>()
        .is_some_and(|suffix| suffix.eq_ignore_ascii_case(b"_ll") || suffix.eq_ignore_ascii_case(b"_lc"))
}

impl RoomModels {
    /// Partitions a room's raw `.rml` placement list into drawable models and light layouts, pairing each drawable
    /// model with its parallel `{stem}_1.rml` empty-slot flag before omitting nameless entries (`LoadRml` 0x005CEA80).
    pub(in crate::world::level) fn from_room(room: &Room, coarse_empty: Option<&[bool]>) -> Self {
        Self::partition(room.models(), coarse_empty)
    }

    fn partition(raw: Vec<paragon_assets::Placed>, coarse_empty: Option<&[bool]>) -> Self {
        let mut models = Vec::with_capacity(raw.len());
        let mut light_layouts = Vec::new();
        for (index, placed) in raw.into_iter().enumerate() {
            if placed.file.is_empty() {
                continue;
            }
            if is_light_layout_model(&placed.file) {
                light_layouts.push(placed);
            } else {
                let fine_only = coarse_empty
                    .and_then(|coarse| coarse.get(index))
                    .copied()
                    .unwrap_or(false);
                models.push(PlacedRoomModel { placed, fine_only });
            }
        }
        Self { models, light_layouts }
    }
}

pub(in crate::world::level) struct RoomSpawnOptions {
    pub(in crate::world::level) parent_matrix: Mat4,
    pub(in crate::world::level) stage: Option<Entity>,
    pub(in crate::world::level) override_ambient: Option<Vec3>,
    pub(in crate::world::level) lightmaps: bool,
    pub(in crate::world::level) room_markers: bool,
    pub(in crate::world::level) cut_away: bool,
    pub(in crate::world::level) collect_sun_occluders: bool,
}

pub(in crate::world::level) struct RoomDraw {
    pub(in crate::world::level) placed_count: usize,
    pub(in crate::world::level) drawn: usize,
    pub(in crate::world::level) ported: usize,
    pub(in crate::world::level) bounds: Option<LevelBounds>,
    pub(in crate::world::level) sun_occluders: crate::render::lights::RoomSunOccluders,
}

fn room_lighting(scene: &SceneLights, body: LevelBody, override_ambient: Option<Vec3>) -> ObjectLighting {
    let owner_prop = body.owner_prop;
    let LevelChoice { lamps, probe, ambient } = scene.level_choice(body);
    ObjectLighting {
        lamps,
        figure_roles: Vec::new(),
        // ChooseForLevel fills the ambient group only for the prop-class Object flag 0x10000.
        // The whole level's ambient list is scored without a room, distance or size test.
        ambient: if owner_prop {
            override_ambient.unwrap_or(ambient)
        } else {
            Vec3::ZERO
        },
        probe,
        owner_prop,
        sun_scale: 1.0,
    }
}

/// The centre of the bounds the level's layout gives room `room_id`, half the sum of its EnvRoomLowerLeftPoint and
/// EnvRoomUpperRightPoint: where an exterior chunk's tile is centred when its model's record has no
/// EnvModelBoundsCenter (3321). `EC::CExteriorChunk::LoadTileLevel` (0x005CF030) reads that field with the centre of
/// the chunk's bounds for its default, the bounds `ReadRmlHeader` (0x005CD970) took from the layout by the room's
/// number, as `CRoom::LoadRml` (0x005D3750) takes a room's; a room's own file holds no centre (its 3165 is
/// EnvFogColor). A number the layout does not list has the map's default bounds, all 0 (`RoomBoundsMap::MapFindValue`
/// 0x005D0B10), and so the origin.
fn layout_bounds_centre(layout_rooms: &[LevelRoom], room_id: Option<i32>) -> [f32; 3] {
    room_id
        .and_then(|id| layout_rooms.iter().find(|room| room.id == id))
        .map_or([0.0; 3], |room| {
            std::array::from_fn(|axis| (room.lower[axis] + room.upper[axis]) * 0.5)
        })
}

/// The names the level of a room file may have, the longest first: the file's name with no extension, then with each
/// `_` part cut from its end (`<level>.rml`, `<level>_<room>.rml` and a terrain tile's `<level>_<x>_<y>_0.rml`, as
/// core's `level_files::is_room_file` names a level's rooms).
fn level_names(room_stem: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(room_stem), |name| name.rfind('_').map(|cut| &name[..cut]))
}

/// The rooms the level's layout lists (`<level>.arl`, EnvAreaRoomList), each with its bounds, for the level
/// `room_file` is a room of: the layout of the longest of [`level_names`] that has one. The level's layout as the
/// renderer holds it (`paragon_assets::LevelLayout`) keeps each room's number and file alone, so the bounds are read
/// here, once a level and only for a level with a tile that needs them. No rooms where the install has no such
/// layout.
fn read_layout_rooms(install: &paragon_assets::Index, room_file: &str) -> Vec<LevelRoom> {
    let lower = room_file.to_ascii_lowercase();
    let stem = lower.strip_suffix(".rml").unwrap_or(&lower);
    let file = format!("{stem}.rml");
    level_names(stem)
        .filter(|level| paragon_core::world::level_files::is_room_file(level, &file))
        .find_map(|level| {
            let bytes = install.read(&format!("{level}.arl")).ok()?;
            paragon_formats::level::layout::read(&bytes).ok()
        })
        .map_or_default(|layout| layout.rooms)
}

#[allow(clippy::too_many_arguments)]
pub(in crate::world::level) fn spawn(
    commands: &mut Commands,
    loader: &mut Loader,
    world: Entity,
    rooms: &[(String, Room)],
    room_models: Vec<RoomModels>,
    ids: &[Option<i32>],
    scene: &SceneLights,
    options: RoomSpawnOptions,
) -> RoomDraw {
    let (mut placed_count, mut drawn, mut ported) = (0usize, 0usize, 0usize);
    let (mut low, mut high) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    let mut sun_occluders = crate::render::lights::RoomSunOccluders::default();
    // The rooms' animation trees, each read once for the models' default animations (room_anim.rs).
    let mut room_trees = crate::world::room_anim::RoomTrees::default();
    // Each node's entity and place in the level, its parents' composed, for the lamps it is given.
    let mut spawned = Vec::new();
    // The level layout's rooms, read at the first tile whose model's record gives no bounds centre of its own.
    let mut layout_rooms: Option<Vec<LevelRoom>> = None;
    for (((room_name, room), placed_room), &room_id) in rooms.iter().zip(room_models).zip(ids) {
        let (at, turn) = room.transform();
        let turn = quat(turn);
        let room_matrix = options.parent_matrix * Mat4::from_rotation_translation(turn, Vec3::from_array(at));
        let room_entity = commands
            .spawn((
                Name::new(room_name.clone()),
                Transform {
                    translation: Vec3::from_array(at),
                    rotation: turn,
                    ..default()
                },
                Visibility::default(),
                ChildOf(world),
            ))
            .id();
        if options.room_markers
            && let Some(id) = room_id
        {
            commands.entity(room_entity).insert(crate::world::rooms::RoomNode(id));
        }

        for PlacedRoomModel { mut placed, fine_only } in placed_room.models {
            placed_count += 1;
            // As core's level::InLevel places it, then into Bevy's space: (x, y, z) is (x, z, -y).
            let p = turn * Vec3::from_array(placed.at) + Vec3::from_array(at);
            let p = crate::coords::to_bevy(p);
            (low, high) = (low.min(p), high.max(p));
            let model_file = std::mem::take(&mut placed.file);
            let Some(model) = loader.draw_model(&model_file) else {
                continue;
            };
            let transform = Transform {
                translation: Vec3::from_array(placed.at),
                rotation: quat(placed.turn),
                scale: Vec3::splat(placed.scale),
            };
            let placed_entity = commands
                .spawn((
                    Name::new(model_file.clone()),
                    transform,
                    Visibility::default(),
                    ChildOf(room_entity),
                ))
                .id();
            if fine_only {
                let centre = placed.bounds_center.unwrap_or_else(|| {
                    let listed = layout_rooms.get_or_insert_with(|| read_layout_rooms(loader.install, room_name));
                    layout_bounds_centre(listed, room_id)
                });
                commands
                    .entity(placed_entity)
                    .insert(crate::render::material_fade::ChunkTileModel(
                        paragon_core::rendering::material_instance::TileFadeState::fine_only(
                            centre,
                            placed.bounds_radius,
                        ),
                    ));
            }
            // For a scale other than 1 the game's world bounding sphere (core's `get_world_bounding_sphere`,
            // 0x00545540) takes the stored box, already scaled by SetUniformScale (0x00545330), through the scale
            // again, so its centre is scaled twice and its radius once (an exe fault, read only by culling); Bevy's
            // culling is its own.
            let placed_matrix = room_matrix * transform.to_matrix();
            let nodes = {
                let _phase = paragon_assets::profile::phase("model.nodes() (shim)");
                model.nodes()
            };
            // Room model creation calls Object::SetEnvModelCutAwayOverride (0x00546650) for 1 or 2, setting every
            // mesh's byte and the object's emitter flag. For other values each mesh keeps its own byte.
            let cut_away_override = if options.cut_away {
                match placed.cut_away_override {
                    ENV_MODEL_CUT_AWAY_NONE => Some(false),
                    ENV_MODEL_CUT_AWAY_ALL => Some(true),
                    _ => None,
                }
            } else {
                None
            };
            // The engine's .rml loop has no filter on the model's kind (0x005CEA80): any placed model whose
            // hierarchy has emitters plays them. Checking `has_emitters()` on the already-parsed model avoids
            // stamping `RoomEffect` onto static room geometry and re-parsing those `.mmh` files in `EffectLibrary`.
            // Not ported: the loop's second list, the .rml's EnvScatterInstanceList (3365, read by
            // World::ReadScatterObject 0x00A288E0 after the 3050 models), which is empty in all 3,526 shipped .rml
            // (dev/exe_ledger.csv, 0x00A288E0).
            if model.source.has_emitters() {
                commands.entity(placed_entity).insert(crate::render::vfx::RoomEffect {
                    model: model_file.clone(),
                    scale: placed.scale,
                    params: std::mem::take(&mut placed.user_params),
                    cut_away: cut_away_override.unwrap_or(false),
                });
            }
            // The placed model's Object is flagged 0x10000 by any prop-class mesh (`ObjectLighting::owner_prop`).
            let owner_prop = model.owner_prop(loader);
            // Its default animation: its nodes are driven by a player on the placed model's entity.
            let room_animation = crate::world::room_anim::animation_of(loader.install, &placed, &mut room_trees);
            let animated = room_animation.is_some();
            if let Some(found) = room_animation {
                let mut rest = bevy::platform::collections::HashMap::with_capacity(nodes.len());
                for n in nodes {
                    let t = Vec3::from_array(n.translation);
                    let key = n.name.to_ascii_lowercase();
                    rest.insert(key.clone(), t);
                    if let Some(target) = n.anim_target.as_deref()
                        && target != key
                    {
                        rest.entry_ref(target).or_insert(t);
                    }
                }
                commands
                    .entity(placed_entity)
                    .insert(crate::world::room_anim::RoomAnimation {
                        clip: found.clip,
                        speed: found.speed,
                        looping: !found.no_loop,
                        rest,
                    });
            }
            spawned.clear();
            spawned.reserve(nodes.len());
            // Static (non-animated) room models only need mesh and cloth entities; intermediate
            // empty GOB/GOD/helper nodes are folded into each child's local transform under
            // `placed_entity` instead of spawning dead transform entities.
            let flatten_static = !animated && nodes.iter().all(|n| n.scale > 0.0);
            let tell_meshes = tells_texture_variant(&placed);
            for (index, node) in nodes.iter().enumerate() {
                let local = Transform {
                    translation: Vec3::from_array(node.translation),
                    rotation: quat(node.rotation),
                    scale: Vec3::splat(node.scale),
                };
                let (parent, parent_matrix) = node.parent.and_then(|p| spawned.get(p).copied()).unwrap_or((
                    placed_entity,
                    if flatten_static { Mat4::IDENTITY } else { placed_matrix },
                ));
                let local_or_world = parent_matrix * local.to_matrix();
                let matrix = if flatten_static {
                    placed_matrix * local_or_world
                } else {
                    local_or_world
                };
                let spawn_node_entity = |commands: &mut Commands| {
                    let (spawn_parent, spawn_local) = if flatten_static {
                        (placed_entity, Transform::from_matrix(local_or_world))
                    } else {
                        (parent, local)
                    };
                    let mut entity = commands.spawn((
                        Name::new(node.name.clone()),
                        spawn_local,
                        Visibility::default(),
                        ChildOf(spawn_parent),
                    ));
                    if animated {
                        let anim_key = node.anim_target.as_deref().unwrap_or(&node.name);
                        entity.insert(crate::world::room_anim::driven_by(placed_entity, anim_key));
                    }
                    entity.id()
                };
                if let Some(mesh) = &node.mesh
                    && let Some(((handle, low, high), kind)) = {
                        let (colours, kind) = loader.room_mesh_inputs(&mesh.material);
                        loader
                            .chunk(model.mesh_file_for(index), &mesh.chunk, colours)
                            .map(|chunk| (chunk, kind))
                    }
                {
                    let node_entity = spawn_node_entity(commands);
                    // A room's model is drawn without a skin.
                    let handle = loader.unskinned(&handle);
                    let cut_away = options.cut_away && cut_away_override.unwrap_or(mesh.cut_away);
                    drawn += 1;
                    let lighting_phase = paragon_assets::profile::phase("mesh node lighting");
                    // ChooseForLevel's sphere: the chunk's bounds sphere, its centre put by the
                    // node's matrix and its radius not scaled (lib-agent-2's lvlpick note). The .msh's
                    // MeshBoundsSphere (8019) is the sphere through its box's corners about the box's
                    // centre (core's model::Bounds, DAOLib #208), the box of the chunk's places: the
                    // box of the positions here gives the same sphere.
                    let centre = matrix.transform_point3((low + high) * 0.5);
                    let radius = (high - low).length() * 0.5;
                    // The lamps and the probe in the chunk's room: a room's mesh is of the room whose .rml placed it
                    // (`CRoom::TakeInObjects` 0x005D2970 gives each model object of its placements the room,
                    // 0x005D2A24: `Object::SetRoom`, whose nodes keep the room's id), as its layout's lamps are.
                    let body = LevelBody {
                        centre,
                        radius,
                        room: room_id,
                        kind,
                        owner_prop,
                    };
                    let lighting = room_lighting(scene, body, options.override_ambient);
                    // The first record of the mesh's exact name (0x00548860 compares with 0x004C0DE0, case-sensitive,
                    // in order); a mesh with none keeps its own material. Over the install's 154499 lookups in 6027
                    // rooms the exact and the case-blind find never differ (examples/lightmap_case.rs).
                    let part = options
                        .lightmaps
                        .then(|| loader.room_lightmap(&placed, mesh, tell_meshes))
                        .flatten();
                    drop(lighting_phase);
                    let (materials, source) =
                        loader.bind_material(&mesh.material, part.as_ref(), &lighting, None, false);
                    let mut source = source.in_room(body, options.stage);
                    if let Vanilla::Static(ref static_handle) = materials.vanilla {
                        ported += 1;
                        if options.collect_sun_occluders
                            && !model.default_hidden(index)
                            && loader
                                .statics
                                .get(static_handle)
                                .is_some_and(crate::render::shadow::is_opaque_architecture)
                            && let Some(mesh_asset) = loader.meshes.get(&handle)
                        {
                            sun_occluders.push_mesh(mesh_asset, matrix);
                        }
                    }
                    // A distortion material's second pass is a second draw of the mesh. dadefaultsub.sub.xml
                    // (subqueuefiles.erf) orders them: "Distortion_Diffuse" draws class distortion_diffuse `render pass
                    // 1` (the mask) after staticgeomend and before the distortion composite, and TransparentGeometry
                    // draws its `render pass 0` (the blended surface) after it, so the surface lies over the distorted
                    // frame: the distortion child here (the transmissive phase) comes before the blended surface (the
                    // transparent phase), as the game's.
                    source.spawn_passes(
                        loader,
                        commands,
                        super::super::live_material::PassMesh {
                            parent: node_entity,
                            mesh: &handle,
                            skin: None,
                            name: &node.name,
                            cut_away,
                            layers: None,
                        },
                    );
                    let mut entity = commands.entity(node_entity);
                    let casts_shadow = paragon_core::rendering::shadow_partition::casts_into_sun_maps(
                        paragon_core::rendering::shadow_partition::CasterSource::Level,
                        mesh.casts_shadow,
                    );
                    crate::render::render_path::insert_rendered_mesh(
                        &mut entity,
                        Mesh3d(handle.clone()),
                        materials,
                        casts_shadow,
                    );
                    source.attach(&mut entity, handle);
                    if options.room_markers && room_id.is_some() {
                        entity.insert(crate::world::rooms::RoomMember(room_entity));
                    }
                    if cut_away {
                        entity.insert(crate::camera::cutoff::CutAway);
                    }
                    // A mesh its model makes hidden (its node's flag 0x400, set as the node is made at 0x0057D010) is
                    // held as the figures' hidden nodes are.
                    if model.default_hidden(index) {
                        entity.insert((Visibility::Hidden, crate::creature::model_lod::NodeHidden(true)));
                    }
                    spawned.push((node_entity, local_or_world));
                } else if node.kind == paragon_assets::NodeKind::Cloth
                    && let Some(cloth) = model.source.cloth(index)
                {
                    let node_entity = spawn_node_entity(commands);
                    // A banner or flag: the centre of its rest mesh in the level for the lamps it is given.
                    let (low, high) = cloth.positions.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), p| {
                        (l.min(Vec3::from_array(*p)), h.max(Vec3::from_array(*p)))
                    });
                    let centre = matrix.transform_point3((low + high) * 0.5);
                    let radius = (high - low).length() * 0.5;
                    let lighting = room_lighting(
                        scene,
                        LevelBody {
                            centre,
                            radius,
                            room: room_id,
                            kind: paragon_core::rendering::lights::manager::RENDERABLE_CLOTH,
                            owner_prop,
                        },
                        options.override_ambient,
                    );
                    let shapes = crate::render::cloth::cloth_shapes_for_node(
                        nodes,
                        index,
                        model.phy_shapes(loader.install, &model_file),
                    );
                    let shape_held = crate::render::cloth::shape_held_vertices(&cloth, &shapes);
                    let mut entity = commands.entity(node_entity);
                    if loader.spawn_cloth(&mut entity, &cloth, &lighting, shape_held, false) {
                        drawn += 1;
                        if options.room_markers && room_id.is_some() {
                            entity.insert(crate::world::rooms::RoomMember(room_entity));
                        }
                    }
                    spawned.push((node_entity, local_or_world));
                } else if !flatten_static {
                    let node_entity = spawn_node_entity(commands);
                    spawned.push((node_entity, local_or_world));
                } else {
                    spawned.push((Entity::PLACEHOLDER, local_or_world));
                }
            }
        }
    }

    RoomDraw {
        placed_count,
        drawn,
        ported,
        bounds: (placed_count > 0).then_some(LevelBounds { min: low, max: high }),
        sun_occluders,
    }
}

#[cfg(test)]
mod tests {
    use super::{LevelRoom, layout_bounds_centre, level_names, room_lighting};
    use crate::world::level::lights::{LevelBody, LevelLamp, RoomsLights, SceneLights};
    use bevy::platform::collections::HashMap;
    use bevy::prelude::*;
    use paragon_core::rendering::lights::{manager::RENDERABLE_MESH, sun::SceneLayout};

    fn test_lamps() -> Vec<LevelLamp> {
        let static_in_room = |at: Vec3, colour: f32, room: i32| LevelLamp {
            at,
            colour: Vec3::splat(colour),
            radius: 10.0,
            version: 0,
            is_static: true,
            room: Some(room),
            flicker: Default::default(),
        };
        vec![
            static_in_room(Vec3::new(5.0, 0.0, 0.0), 0.2, 1), // 0: dim & far
            static_in_room(Vec3::new(2.0, 0.0, 0.0), 0.7, 1), // 1: top 3 (#3)
            static_in_room(Vec3::new(4.0, 0.0, 0.0), 0.3, 1), // 2: dimmer
            static_in_room(Vec3::new(0.5, 0.0, 0.0), 1.0, 1), // 3: brightest & closest (#1)
            static_in_room(Vec3::new(1.0, 0.0, 0.0), 0.9, 1), // 4: second (#2)
            // Brighter lamps that must still be excluded:
            static_in_room(Vec3::ZERO, 2.0, 3), // 5: unreachable room
            LevelLamp {
                at: Vec3::new(20.0, 0.0, 0.0),
                colour: Vec3::splat(2.0),
                radius: 3.0,
                version: 0,
                is_static: true,
                room: Some(1),
                flicker: Default::default(),
            }, // 6: out of range
            LevelLamp {
                at: Vec3::ZERO,
                colour: Vec3::splat(2.0),
                radius: 10.0,
                version: 0,
                is_static: false,
                room: Some(1),
                flicker: Default::default(),
            }, // 7: dynamic lamp
        ]
    }

    fn scene_at_detail(detail: i32, lamps: &[LevelLamp]) -> SceneLights {
        let light_vis = HashMap::from([(1, vec![2])]);
        SceneLights::new(
            detail,
            SceneLayout::None,
            Vec::new(),
            RoomsLights {
                lamps,
                fills: &[],
                probes: &[],
                ambients: &[],
                light_vis,
            },
        )
    }

    #[test]
    fn room_lighting_keeps_only_ranked_static_lamps_for_graphics_detail() {
        let lamps = test_lamps();
        let body = || LevelBody {
            centre: Vec3::ZERO,
            radius: 1.0,
            room: Some(2),
            kind: RENDERABLE_MESH,
            owner_prop: false,
        };

        for detail in [1, 2, 3] {
            let scene = scene_at_detail(detail, &lamps);
            let lighting = room_lighting(&scene, body(), None);
            assert_eq!(lighting.lamps, vec![1, 3, 4], "detail {detail}");
            assert_eq!(lighting.ambient, Vec3::ZERO);
        }

        let low = scene_at_detail(0, &lamps);
        let lighting = room_lighting(&low, body(), None);
        assert_eq!(lighting.lamps, vec![3], "detail 0 caps static lamps to 1");
    }

    fn listed(id: i32, lower: [f32; 3], upper: [f32; 3]) -> LevelRoom {
        LevelRoom {
            id,
            file: format!("tst100d_{id}"),
            lower,
            upper,
        }
    }

    /// A tile whose model's record has no EnvModelBoundsCenter shall be centred at half the sum of the corners the
    /// level's layout gives its room's number (`EC::CExteriorChunk::LoadTileLevel` 0x005CF030 over `ReadRmlHeader`
    /// 0x005CD970's bounds), whichever place the room has in the layout's list.
    #[test]
    fn load_tile_level_0x005cf030_centres_a_tile_on_its_layout_rooms_bounds() {
        // A terrain chunk's number: its column << 16 | its row.
        const CHUNK: i32 = (2 << 16) | 3;
        let rooms = [
            listed(7, [0.0, 0.0, 0.0], [10.0, 10.0, 10.0]),
            listed(CHUNK, [128.0, -64.0, -5.0], [192.0, 0.0, 35.0]),
        ];
        assert_eq!(layout_bounds_centre(&rooms, Some(CHUNK)), [160.0, -32.0, 15.0]);
        assert_eq!(layout_bounds_centre(&rooms, Some(7)), [5.0, 5.0, 5.0]);
    }

    /// A room whose number the layout does not list, or that has none, shall have the map's default bounds, all 0, and
    /// so the origin for its centre (`RoomBoundsMap::MapFindValue` 0x005D0B10).
    #[test]
    fn map_find_value_0x005d0b10_centres_an_unlisted_room_on_the_origin() {
        let rooms = [listed(7, [2.0, 4.0, 6.0], [10.0, 10.0, 10.0])];
        assert_eq!(layout_bounds_centre(&rooms, Some(8)), [0.0; 3]);
        assert_eq!(layout_bounds_centre(&rooms, None), [0.0; 3]);
        assert_eq!(layout_bounds_centre(&[], Some(7)), [0.0; 3]);
    }

    /// A room file's level shall be looked for under its whole name first and then with each `_` part cut from the
    /// end, so a terrain tile's three numbers and a room's one both reach the level's own name, and a name with no
    /// `_` is its own level alone.
    #[test]
    fn a_room_files_level_names_run_from_the_longest_to_the_level() {
        assert_eq!(
            level_names("kcc100d_12_7_0").collect::<Vec<_>>(),
            ["kcc100d_12_7_0", "kcc100d_12_7", "kcc100d_12", "kcc100d"]
        );
        assert_eq!(
            level_names("lak302d_1325").collect::<Vec<_>>(),
            ["lak302d_1325", "lak302d"]
        );
        assert_eq!(level_names("single").collect::<Vec<_>>(), ["single"]);
    }

    #[test]
    fn room_models_partition_separates_light_layouts_and_preserves_coarse_indices() {
        let placed = |file: &str| paragon_assets::Placed {
            file: file.to_owned(),
            at: [0.0; 3],
            turn: [0.0, 0.0, 0.0, 1.0],
            scale: 1.0,
            parts: Vec::new(),
            instance_id: String::new(),
            user_params: Vec::new(),
            cut_away_override: 0,
            default_animation: String::new(),
            blend_tree: String::new(),
            bounds_center: None,
            bounds_radius: 0.0,
        };
        let raw = vec![
            placed(""),
            placed("lak304d_8203_ll"),
            placed("tti_wallfull1_0"),
            placed("LAK304D_138_LC"),
            placed("tti_floorfar_0"),
        ];
        let coarse_empty = [false, false, true, false, false];
        let partitioned = super::RoomModels::partition(raw, Some(&coarse_empty));
        let drawables: Vec<_> = partitioned
            .models
            .iter()
            .map(|m| (m.placed.file.as_str(), m.fine_only))
            .collect();
        let lights: Vec<_> = partitioned.light_layouts.iter().map(|m| m.file.as_str()).collect();
        assert_eq!(drawables, vec![("tti_wallfull1_0", true), ("tti_floorfar_0", false)]);
        assert_eq!(lights, vec!["lak304d_8203_ll", "LAK304D_138_LC"]);
    }
}
