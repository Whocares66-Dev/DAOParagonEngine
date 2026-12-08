//! The level's load: every room of its layout, each room's placed models and lamps, spawned under the root.

use crate::render::material::{
    DefaultTextures,
    static_mesh::{DaoStatic, SceneLights as GpuSceneLights, StaticInstances},
};
use crate::render::render_path::{AreaLight, AreaLook, PathMaterials, Vanilla};
use crate::render::state::Sampler;
use crate::vector::ToCore;
use crate::world::level::drawing::StaticLevelLamps;
use crate::world::level::lights::{
    LevelBody, LevelChoice, LevelLights, ObjectLighting, RoomsLights, SceneLights, area_look, draw_lamp, light_subsets,
    room_lights, scene_layout,
};
use crate::world::level::loader::{Cache, Loader, static_lamps};
use crate::world::level::model_tree::{Assembly, spawn_model_tree};
use crate::world::level::pictures::read_image;
use crate::world::level::{GameDir, Install, LevelBounds, LevelName, LevelRoot, MaterialDefinitions, quat, room_names};
use bevy::math::Rect;
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::pbr::Lightmap;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::{Index, LevelLayout, Room};
use paragon_core::rendering::lights::node::{Body, RoomLights};
use std::f32::consts::FRAC_PI_2;
use std::time::Instant;

/// Which nodes of a placed room model, one bool a node in list order, are told its `EnvModelInstanceID` as their
/// texture variant. `ApplyLightmapsOrTextureVariant` (0x00573380) gives the id to the model's new object only when the
/// model has no atlas records and the id is not empty (0x005733A6); the object, whose variant is empty until then,
/// tells its mesh nodes (`Object::SetTextureVariant` 0x005459E0, `set_texture_variant`).
pub(super) fn variant_told(placed: &paragon_assets::Placed, nodes: &[paragon_assets::Node]) -> Vec<bool> {
    let mut told = vec![false; nodes.len()];
    if placed.parts.is_empty() && !placed.instance_id.is_empty() {
        let mesh_nodes: Vec<bool> = nodes.iter().map(|n| n.mesh.is_some()).collect();
        // The new object's variant, empty (`Object::Object` 0x0054F990, 0x0054FB9B).
        let mut variant = String::new();
        for at in
            paragon_core::rendering::scene_object::set_texture_variant(&mut variant, &placed.instance_id, &mesh_nodes)
        {
            told[at] = true;
        }
    }
    told
}

/// The EnvModelCutAwayOverride for which a room's model creation calls `Object::SetEnvModelCutAwayOverride` with false
/// (0x0053A73D): none of the model's meshes cut away.
const ENV_MODEL_CUT_AWAY_NONE: u8 = 1;
/// The EnvModelCutAwayOverride for which it calls it with true (0x0053A745): all of the model's meshes cut away.
const ENV_MODEL_CUT_AWAY_ALL: u8 = 2;

pub fn spawn_level(
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    level: Res<LevelName>,
    defaults: Res<DefaultTextures>,
    mut area: ResMut<AreaLight>,
    mut look: ResMut<AreaLook>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut standard: ResMut<Assets<StandardMaterial>>,
    mut statics: ResMut<Assets<DaoStatic>>,
    (mut terrains, mut skies, mut waters, mut bindposes, mut tree_materials, game, mut instances, mut scene_lights): (
        ResMut<Assets<crate::render::material::terrain::DaoTerrain>>,
        ResMut<Assets<crate::render::material::sky::DaoSky>>,
        ResMut<Assets<crate::render::material::water::DaoWater>>,
        ResMut<Assets<SkinnedMeshInverseBindposes>>,
        ResMut<Assets<crate::render::material::tree::DaoTree>>,
        Res<GameDir>,
        ResMut<StaticInstances>,
        ResMut<GpuSceneLights>,
    ),
    mut characters: ResMut<Assets<crate::render::material::character::DaoCharacter>>,
    (mut flows, mut lavas, mut clouds, mut vistas, mut distortions, mut picture_stats, mut wind_counter): (
        ResMut<Assets<crate::render::material::water::DaoFlowingWater>>,
        ResMut<Assets<crate::render::material::water::DaoLava>>,
        ResMut<Assets<crate::render::material::sky::DaoClouds>>,
        ResMut<Assets<crate::render::material::terrain::DaoVista>>,
        ResMut<Assets<crate::render::material::distortion::DaoDistortion>>,
        ResMut<super::pictures::PictureStats>,
        ResMut<crate::render::trees::WindCounter>,
    ),
    mut images: ResMut<Assets<Image>>,
    mut bounds: ResMut<LevelBounds>,
    mut clear: ResMut<ClearColor>,
) {
    let started = Instant::now();
    let _phase = paragon_assets::profile::phase("spawn_level (self)");
    // The light manager's lists' capacities by the graphics detail (its constructor 0x00464BE0 through `ApplyQuality`
    // 0x00462210).
    let detail = crate::render::shadow::graphics_detail();
    instances.reset();
    scene_lights.reset();
    let mut loader = Loader {
        install: &install.0,
        shared: install.0.clone(),
        definitions: &definitions.0,
        meshes: &mut meshes,
        standard: &mut standard,
        statics: &mut statics,
        instances: &mut instances,
        scene_lights: &mut scene_lights,
        first_scene_light: None,
        level_static_lamps: None,
        terrains: &mut terrains,
        skies: &mut skies,
        clouds: &mut clouds,
        vistas: &mut vistas,
        distortions: &mut distortions,
        waters: &mut waters,
        flows: &mut flows,
        lavas: &mut lavas,
        characters: &mut characters,
        images: &mut images,
        picture_stats: &mut picture_stats,
        defaults: &defaults,
        lamps: Vec::new(),
        probes: Vec::new(),
        look: AreaLook::default(),
        cache: Cache::default(),
        pending: Vec::new(),
    };
    // The level's layout: its sun, fog and glow; and its trees.
    let mut level_layout = None;
    let mut area_effects = Vec::new();
    match install
        .0
        .read(&format!("{}.arl", level.0))
        .and_then(|b| LevelLayout::parse(&b))
    {
        Ok(layout) => {
            loader.look = area_look(&layout);
            area_effects = layout.effects.clone();
            // Behind a sky dome, its fog's colour (a stand-in until Sky.mat is ported): the
            // game's sky shader draws the dome at the area's atmosphere alpha (a hundredth out of
            // doors in most levels, the Fade's too) and fogs it to the fog's colour at the horizon,
            // so what shows is mostly what is behind it, the fog's colour.
            if !layout.sky_dome.is_empty()
                && let Some((colour, _, _)) = loader.look.fog
            {
                clear.0 = if crate::render::frame_space::vanilla_gamma_enabled() {
                    Color::srgb(colour.x, colour.y, colour.z)
                } else {
                    Color::linear_rgb(colour.x, colour.y, colour.z)
                };
            } else if layout.sky_dome.is_empty() {
                // The game clears to black: what a never-seen room shows (rooms.rs) and what lies past a cave's walls.
                clear.0 = Color::BLACK;
            }
            level_layout = Some(layout);
        }
        Err(e) => warn!("{}.arl: {e}", level.0),
    }
    *look = loader.look;
    // The layout kept: a script's atmosphere sets are written over its values while the area stands
    // (`render_path::script_atmosphere`).
    commands.insert_resource(crate::render::render_path::AreaLayout(level_layout.clone()));
    // The area's world wind (core's `Wind::load_wind`, `ChunkManager::LoadWind` 0x005C8830): its file's cloth block,
    // which each cloth takes at its first update (render/cloth.rs), replacing the earlier area's.
    let wind_name = level_layout.as_ref().map_or_default(|l| l.wind.to_ascii_lowercase());
    commands.insert_resource(crate::render::cloth::LevelClothWind(
        paragon_core::physics::cloth_wind::world_wind(&wind_name, |w| {
            install
                .0
                .read(&if w.ends_with(".wnd") {
                    w.to_owned()
                } else {
                    format!("{w}.wnd")
                })
                .ok()
                .and_then(|bytes| paragon_assets::wind_cloth_read(&bytes))
        })
        .map(crate::render::cloth::wind_block),
    ));
    commands.insert_resource(crate::render::frame::AreaFrameEffects(area_effects));
    commands.insert_resource(crate::camera::cutoff::Cutoff::of(level_layout.as_ref()));
    let world = commands
        .spawn((
            Name::new(format!("level {}", level.0)),
            Transform::from_rotation(Quat::from_rotation_x(-FRAC_PI_2)),
            Visibility::default(),
            LevelRoot,
        ))
        .id();

    // The sky dome, drawn by Sky.mat about the eye (sky.rs's follow_eye keeps it there).
    if let Some(dome) = level_layout
        .as_ref()
        .map(|l| l.sky_dome.as_str())
        .filter(|d| !d.is_empty())
    {
        let entity = commands
            .spawn((
                Name::new(format!("sky {dome}")),
                crate::render::sky::SkyDome,
                Transform::from_scale(Vec3::splat(crate::render::material::sky::SKY_SCALE)),
                Visibility::default(),
                ChildOf(world),
            ))
            .id();
        let lighting = ObjectLighting {
            lamps: Vec::new(),
            ambient: Vec3::ZERO,
            probe: None,
            owner_prop: false,
        };
        let mut own = Assembly::default();
        spawn_model_tree(
            &mut loader,
            &mut commands,
            &mut bindposes,
            entity,
            dome,
            &lighting,
            None,
            &mut own,
            true,
        );
    }
    let lightmap_srgb = !crate::render::frame_space::vanilla_gamma_enabled();
    let lightmaps = std::env::var_os("PARAGON_NO_LIGHTMAPS").is_none();
    // Each room's number in the layout's room list, by its definition's name (rooms.rs).
    let room_ids: HashMap<String, i32> = level_layout.as_ref().map_or_default(|l| {
        l.rooms
            .iter()
            .map(|(id, file)| (file.to_ascii_lowercase(), *id))
            .collect()
    });
    let rooms_phase = paragon_assets::profile::phase("rooms read");
    let mut light_vis: HashMap<i32, Vec<i32>> = HashMap::default();
    let mut shadow_rooms = HashMap::default();
    let names = room_names(&install.0, &level.0);
    let mut decoded = bevy::tasks::ComputeTaskPool::get().scope(|s| {
        for (idx, name) in names.into_iter().enumerate() {
            let index = &install.0;
            s.spawn(async move {
                let res = index.read(&name).and_then(|bytes| {
                    let shadow = crate::render::shadow::dyn_shadow_of(&bytes);
                    Room::parse(&bytes).map(|room| (room, shadow))
                });
                (idx, name, res)
            });
        }
    });
    decoded.sort_unstable_by_key(|(idx, _, _)| *idx);
    let rooms: Vec<(String, Room)> = decoded
        .into_iter()
        .filter_map(|(_, name, res)| match res {
            Ok((room, shadow)) => {
                if let Some(&id) = room_ids.get(&name.strip_suffix(".rml").unwrap_or(&name).to_ascii_lowercase()) {
                    light_vis.insert(id, room.light_vis());
                    shadow_rooms.extend(shadow.map(|s| (id, s)));
                }
                Some((name, room))
            }
            Err(e) => {
                warn!("{name}: {e}");
                None
            }
        })
        .collect();

    drop(rooms_phase);
    // Every room's lamps and ambient light first: an object near a room's edge is lit by the next
    // room's lamps as well. A room whose layout has no ambient light takes the level's commonest.
    let mut fills = Vec::new();
    let ambients: Vec<(Option<Vec3>, Option<i32>)> = rooms
        .iter()
        .map(|(name, room)| {
            let id = room_ids
                .get(&name.strip_suffix(".rml").unwrap_or(name).to_ascii_lowercase())
                .copied();
            (
                room_lights(&install.0, room, id, &mut loader.lamps, &mut fills, &mut loader.probes),
                id,
            )
        })
        .collect();
    let mut counted: HashMap<[u32; 3], (usize, Vec3)> = HashMap::default();
    for ambient in ambients.iter().filter_map(|(a, _)| a.as_ref()) {
        counted
            .entry(ambient.to_array().map(f32::to_bits))
            .or_insert((0, *ambient))
            .0 += 1;
    }
    let commonest = counted.values().max_by_key(|(n, _)| *n).map_or(Vec3::ZERO, |(_, a)| *a);
    // PARAGON_AMBIENT: its colour in place of the room layouts' own, the props' ambient light's too.
    let override_ambient = std::env::var_os("PARAGON_AMBIENT").is_some().then_some(area.ambient);
    // The scene's light manager, the rooms' layout models' lights joined to it.
    let room_ambients: Vec<(Vec3, Option<i32>)> = ambients.iter().filter_map(|(a, id)| a.map(|a| (a, *id))).collect();
    let static_rooms = RoomLights::new(
        light_vis
            .iter()
            .map(|(&room, visible)| (room, visible.clone()))
            .collect(),
    );
    let first_scene_light = loader.scene_lights.append(loader.lamps.iter().map(draw_lamp));
    loader.scene_lights.append(fills.iter().map(draw_lamp));
    loader.first_scene_light = Some(first_scene_light);
    let scene = SceneLights::new(
        detail,
        level_layout
            .as_ref()
            .map_or(paragon_core::rendering::lights::sun::SceneLayout::None, scene_layout),
        level_layout.as_ref().map_or_else(Vec::new, light_subsets),
        RoomsLights {
            lamps: &loader.lamps,
            fills: &fills,
            probes: &loader.probes,
            ambients: &room_ambients,
            light_vis,
        },
    );
    info!("level ambient (the commonest of the room layouts'): {commonest:?}");
    if override_ambient.is_none() {
        area.ambient = commonest;
    }
    if let Some((direction, _)) = loader.look.sun {
        // PARAGON_NO_SUN_SHADOWS: none, for comparing.
        if std::env::var_os("PARAGON_NO_SUN_SHADOWS").is_none() {
            commands.spawn((crate::render::shadow::vanilla_sun(direction), ChildOf(world)));
        }
    } else if !level_layout.as_ref().is_some_and(|l| l.chunked)
        && shadow_rooms.values().any(|s| s.enabled)
        && std::env::var_os("PARAGON_NO_SUN_SHADOWS").is_none()
    {
        // A room level has no sun, and its shadows follow a room's dynamic shadow (`steer_sun`): the sun that casts
        // them starts straight down (LightManagerDefault's +0xC0..+0xC8, written -UnitZ by its constructor at
        // 0x00464CF8..0x00464D00 and handed out by `GetShadowDirection` 0x00462290; `ShadowMaps::Update` 0x00453900
        // falls back to (0, 0, -1) too, 0x004539A7). The maps' own gates are that Update's: a camera (0x0045392D) and
        // bits 1 and 2 of the flags at 0x00C1E7E4 (0x00453935, 0x0045393D; the options' `Quality`, shadow.rs).
        commands.spawn((crate::render::shadow::vanilla_sun(Vec3::NEG_Z), ChildOf(world)));
    }
    let (mut placed_count, mut drawn, mut ported) = (0usize, 0usize, 0usize);
    let (mut low, mut high) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    // The rooms' animation trees, each read once for the models' default animations (room_anim.rs).
    let mut room_trees = crate::world::room_anim::RoomTrees::default();
    for (room_name, room) in &rooms {
        let (at, turn) = room.transform();
        let room_matrix = Mat4::from_rotation_translation(quat(turn), Vec3::from_array(at));
        let room_id = room_ids
            .get(
                room_name
                    .strip_suffix(".rml")
                    .unwrap_or(room_name)
                    .to_ascii_lowercase()
                    .as_str(),
            )
            .copied();
        let room_entity = commands
            .spawn((
                Name::new(room_name.clone()),
                Transform {
                    translation: Vec3::from_array(at),
                    rotation: quat(turn),
                    ..default()
                },
                Visibility::default(),
                ChildOf(world),
            ))
            .id();
        if let Some(id) = room_id {
            commands.entity(room_entity).insert(crate::world::rooms::RoomNode(id));
        }

        let models = {
            let _phase = paragon_assets::profile::phase("room.models() (shim)");
            room.models()
        };
        for placed in &models {
            placed_count += 1;
            // As core's level::InLevel places it, then into Bevy's space: (x, y, z) is (x, z, -y).
            let p = quat(turn) * Vec3::from_array(placed.at) + Vec3::from_array(at);
            let p = Vec3::new(p.x, p.z, -p.y);
            (low, high) = (low.min(p), high.max(p));
        }
        // The records that get a model object, in the list's order (0x005CEA80).
        let made = paragon_core::world::level_files::load_rml(models, |p| p.file.as_str(), |p| loader.model(&p.file));
        for (placed, model) in made {
            let placed_entity = commands
                .spawn((
                    Name::new(placed.file.clone()),
                    Transform {
                        translation: Vec3::from_array(placed.at),
                        rotation: quat(placed.turn),
                        scale: Vec3::splat(placed.scale),
                    },
                    Visibility::default(),
                    ChildOf(room_entity),
                ))
                .id();
            // For a scale other than 1 the game's world bounding sphere (core's `get_world_bounding_sphere`,
            // 0x00545540) takes the stored box, already scaled by SetUniformScale (0x00545330), through the scale
            // again, so its centre is scaled twice and its radius once (an exe fault, read only by culling); Bevy's
            // culling is its own.
            let placed_matrix = room_matrix
                * Mat4::from_scale_rotation_translation(
                    Vec3::splat(placed.scale),
                    quat(placed.turn),
                    Vec3::from_array(placed.at),
                );
            let (mesh_file, nodes) = {
                let _phase = paragon_assets::profile::phase("model.nodes() (shim)");
                (model.mesh_file(), model.nodes())
            };
            // The room model's EnvModelCutAwayOverride overrides its meshes' MMHMeshCutAway: room model creation
            // (0x0053A510, 0x0053A737..0x0053A755) calls slot 0x148 (0x00546650) with false for 1 and true for
            // 2, which sets every mesh's cut-away byte (+0x1C9) and the Object's flag bit 8; 0 leaves each mesh its own
            // and the flag clear (DAOLib dev/CAMERA.md).
            let mut cut_aways: Vec<Option<bool>> = nodes.iter().map(|n| n.mesh.as_ref().map(|m| m.cut_away)).collect();
            let mut emitters_cut_away = false;
            if let Some(over) = match placed.cut_away_override {
                ENV_MODEL_CUT_AWAY_NONE => Some(false),
                ENV_MODEL_CUT_AWAY_ALL => Some(true),
                _ => None,
            } {
                paragon_core::rendering::scene_camera::set_env_model_cut_away_override(
                    over,
                    &mut cut_aways,
                    &mut emitters_cut_away,
                );
            }
            // The engine's .rml loop has no filter on the model's kind (0x005CEA80): any placed model whose
            // hierarchy has emitters plays them (vfx.rs skips the rest). Not ported: the loop's second list, the
            // .rml's EnvScatterInstanceList (3365, read by World::ReadScatterObject 0x00A288E0 after the 3050 models),
            // which is empty in all 3,526 shipped .rml (dev/exe_ledger.csv, 0x00A288E0).
            commands.entity(placed_entity).insert(crate::render::vfx::RoomEffect {
                model: placed.file.clone(),
                scale: placed.scale,
                params: placed.user_params.clone(),
                cut_away: emitters_cut_away,
            });
            // The placed model's Object is flagged 0x10000 by any prop-class mesh (`ObjectLighting::owner_prop`).
            let owner_prop = loader.owner_prop(&nodes);
            // Its default animation: its nodes are driven by a player on the placed model's entity.
            let room_animation = crate::world::room_anim::animation_of(&install.0, &placed, &mut room_trees);
            if let Some(found) = &room_animation {
                commands
                    .entity(placed_entity)
                    .insert(crate::world::room_anim::RoomAnimation {
                        clip: found.clip.clone(),
                        speed: found.speed,
                        looping: !found.no_loop,
                        rest: nodes
                            .iter()
                            .map(|n| (n.name.to_ascii_lowercase(), Vec3::from_array(n.translation)))
                            .collect(),
                    });
            }
            let mut entities: Vec<Entity> = Vec::with_capacity(nodes.len());
            // Each node's place in the level, its parents' composed, for the lamps it is given.
            let mut matrices: Vec<Mat4> = Vec::with_capacity(nodes.len());
            let told = variant_told(&placed, &nodes);
            for ((node, cut_away), &variant_told) in nodes.iter().zip(&cut_aways).zip(&told) {
                // The mesh node's cut-away byte, after the override.
                let cut_away = *cut_away == Some(true);
                let local = Mat4::from_scale_rotation_translation(
                    Vec3::splat(node.scale),
                    quat(node.rotation),
                    Vec3::from_array(node.translation),
                );
                let matrix = node
                    .parent
                    .and_then(|p| matrices.get(p).copied())
                    .unwrap_or(placed_matrix)
                    * local;
                matrices.push(matrix);
                let parent = node
                    .parent
                    .and_then(|p| entities.get(p).copied())
                    .unwrap_or(placed_entity);
                let mut entity = commands.spawn((
                    Name::new(node.name.clone()),
                    Transform {
                        translation: Vec3::from_array(node.translation),
                        rotation: quat(node.rotation),
                        scale: Vec3::splat(node.scale),
                    },
                    Visibility::default(),
                    ChildOf(parent),
                ));
                if room_animation.is_some() {
                    entity.insert(crate::world::room_anim::driven_by(placed_entity, &node.name));
                }
                if let Some(mesh) = &node.mesh
                    && let Some((handle, low, high)) = {
                        let colours = loader.is_water(&mesh.material);
                        loader.chunk(&mesh_file, &mesh.chunk, colours)
                    }
                {
                    // A room's model is drawn without a skin.
                    let handle = loader.unskinned(&handle);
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
                    let LevelChoice { probe, ambient, .. } = scene.level_choice(LevelBody {
                        centre,
                        radius,
                        room: room_id,
                        kind: paragon_core::rendering::lights::manager::RENDERABLE_MESH,
                        owner_prop,
                    });
                    let lighting = ObjectLighting {
                        lamps: static_lamps(
                            &loader.lamps,
                            &static_rooms,
                            &Body {
                                centre: centre.core(),
                                radius,
                                room: room_id,
                            },
                        ),
                        // A room model's mesh is a level draw: ChooseForLevel (0x00464310, DAOLib dev/EFFECTS.md "What
                        // a draw takes") fills the ambient group only for an owner flagged 0x10000, which a mesh node
                        // of the prop class gives its Object (0x0055A050: `Loader::owner_prop`), so g_vLightParams[4]
                        // is 0 for a model with no prop.mat mesh whatever its shaders (Prop1 and PropAlpha1 of a room's
                        // own lamp under DistortionMaskDiffuse.mat included: its class is Distortion_Diffuse). Seen in
                        // play: the hut's hanging lamp's bowl (PropAlpha1, prp_icicle) matches the game's to 3 of 255
                        // with no ambient, and was neutral grey and twice as bright with the room's (#260). The group
                        // is the level's whole ambient list scored by `ObjectNodeAmbientLight::Score` (0x0053D040: no
                        // room, distance or size test), capacity 1 (`ApplyQuality`, 0x00462210): the scene's choice.
                        ambient: if owner_prop {
                            override_ambient.unwrap_or(ambient)
                        } else {
                            Vec3::ZERO
                        },
                        probe,
                        owner_prop,
                    };
                    // The first record of the mesh's exact name (0x00548860 compares with 0x004C0DE0, case-sensitive,
                    // in order); a mesh with none keeps its own material. Over the install's 154499 lookups in 6027
                    // rooms the exact and the case-blind find never differ (examples/lightmap_case.rs).
                    let part = lightmaps
                        .then(|| loader.room_lightmap(&placed, mesh, variant_told))
                        .flatten();
                    drop(lighting_phase);
                    let materials = loader.materials(&mesh.material, part.as_ref(), &lighting);
                    let spawned = loader.is_drawn(&mesh.material);
                    if matches!(materials.vanilla, Vanilla::Static(_)) {
                        ported += 1;
                    }
                    // A distortion material's second pass is a second draw of the mesh. dadefaultsub.sub.xml
                    // (subqueuefiles.erf) orders them: "Distortion_Diffuse" draws class distortion_diffuse `render pass
                    // 1` (the mask) after staticgeomend and before the distortion composite, and TransparentGeometry
                    // draws its `render pass 0` (the blended surface) after it, so the surface lies over the distorted
                    // frame: the distortion child here (the transmissive phase) comes before the blended surface (the
                    // transparent phase), as the game's.
                    let distortion = loader.distortion_over(&mesh.material);
                    if spawned {
                        entity.insert((Mesh3d(handle.clone()), materials));
                        if paragon_core::rendering::shadow_partition::casts_into_sun_maps(
                            paragon_core::rendering::shadow_partition::CasterSource::Level,
                            mesh.casts_shadow,
                        ) {
                            entity.insert(crate::render::shadow::CastsShadow);
                        }
                    }
                    if let Some(distortion) = distortion.filter(|_| spawned) {
                        info!("{}: {} drawn with its distortion pass too", node.name, mesh.material);
                        let parent = entity.id();
                        let mut over = commands.spawn((
                            Name::new(format!("{} distortion", node.name)),
                            Transform::default(),
                            Visibility::default(),
                            ChildOf(parent),
                            Mesh3d(handle),
                            PathMaterials {
                                vanilla: Vanilla::Distortion(distortion),
                                instance: None,
                            },
                        ));
                        // The mask is a second draw of the one mesh node, whose cut-away byte is the overridden one.
                        if cut_away {
                            over.insert(crate::camera::cutoff::CutAway);
                        }
                        entity = commands.entity(parent);
                    }
                    if let Some(id) = room_id {
                        entity.insert(crate::world::rooms::RoomMember(id));
                    }
                    if cut_away {
                        entity.insert(crate::camera::cutoff::CutAway);
                    }
                    // Bevy's lightmap, for the stand-ins; the ported shader reads its own.
                    let _phase = paragon_assets::profile::phase("mesh node lightmap");
                    if let Some(part) = &part
                        && let Some(atlas) = loader.image_or_none(&part.atlas, lightmap_srgb, Sampler::LINEAR_CLAMP)
                    {
                        let [u, v, su, sv] = part.offset_scale;
                        entity.insert(crate::render::render_path::PathLightmap(Lightmap {
                            image: atlas,
                            uv_rect: Rect::new(u, v, u + su, v + sv),
                            bicubic_sampling: false,
                        }));
                    }
                } else if node.kind == "nclt"
                    && let Some(cloth) = model.cloth(entities.len())
                {
                    // A banner or flag: the centre of its rest mesh in the level for the lamps it is given.
                    let (low, high) = cloth.positions.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), p| {
                        (l.min(Vec3::from_array(*p)), h.max(Vec3::from_array(*p)))
                    });
                    let centre = matrix.transform_point3((low + high) * 0.5);
                    let radius = (high - low).length() * 0.5;
                    let LevelChoice { probe, ambient, .. } = scene.level_choice(LevelBody {
                        centre,
                        radius,
                        room: room_id,
                        kind: paragon_core::rendering::lights::manager::RENDERABLE_CLOTH,
                        owner_prop,
                    });
                    let lighting = ObjectLighting {
                        lamps: static_lamps(
                            &loader.lamps,
                            &static_rooms,
                            &Body {
                                centre: centre.core(),
                                radius,
                                room: room_id,
                            },
                        ),
                        ambient: if owner_prop {
                            override_ambient.unwrap_or(ambient)
                        } else {
                            Vec3::ZERO
                        },
                        probe,
                        owner_prop,
                    };
                    if loader.spawn_cloth(&mut entity, &cloth, &lighting) {
                        drawn += 1;
                        if let Some(id) = room_id {
                            entity.insert(crate::world::rooms::RoomMember(id));
                        }
                    }
                }
                entities.push(entity.id());
            }
        }
    }

    // The rooms' SpeedTree trees and grass (trees.rs), baked by the game's DLL where not yet.
    if let Some(layout) = &level_layout {
        let _phase = paragon_assets::profile::phase("trees::spawn");
        let install: &Index = loader.install;
        let Loader {
            meshes,
            images,
            defaults,
            look,
            ..
        } = &mut loader;
        let wind = images.add(crate::render::trees::wind_table(install, &game.0, layout));
        let mut read: HashMap<(String, bool), Option<Handle<Image>>> = HashMap::default();
        let mut image = |name: &str, srgb: bool| -> Option<Handle<Image>> {
            let file = format!("{}.dds", name.to_ascii_lowercase());
            read.entry((file.clone(), srgb))
                .or_insert_with(|| {
                    read_image(install, &file, srgb)
                        .map_err(|e| warn!("tree texture {file}: {e}"))
                        .ok()
                        .map(|i| images.add(i))
                })
                .clone()
        };
        let actors = crate::render::trees::spawn(
            &mut commands,
            install,
            &game.0,
            layout,
            &rooms,
            world,
            look,
            crate::render::trees::TreeAssets {
                meshes,
                trees: &mut tree_materials,
                image: &mut image,
                flat_normal: defaults.flat_normal.clone(),
                wind,
                counter: &mut wind_counter,
            },
        );
        commands.insert_resource(crate::render::trees::TreeActors(actors));
    } else {
        commands.insert_resource(crate::render::trees::TreeActors::default());
    }

    if placed_count > 0 {
        *bounds = LevelBounds { min: low, max: high };
    }
    let probe_cubes = (0..loader.probes.len())
        .map(|i| {
            loader.probe_cube(&ObjectLighting {
                lamps: Vec::new(),
                ambient: Vec3::ZERO,
                probe: Some(i),
                owner_prop: false,
            })
        })
        .collect();
    commands.insert_resource(StaticLevelLamps {
        first: first_scene_light,
        count: loader.lamps.len(),
        rooms: static_rooms,
    });
    commands.insert_resource(LevelLights {
        scene,
        lamps: loader.lamps.clone(),
        probes: loader.probes.clone(),
        fills,
        shadow_rooms,
        probe_cubes,
        black_cube: loader.defaults.black_cube.clone(),
    });
    let cache = &loader.cache;
    info!(
        "{}: {} rooms, {} lamps, {} models placed, {} meshes drawn ({} with the game's own shader); {} distinct models, {} chunks, {} materials, {} images, in {:.1} s",
        level.0,
        rooms.len(),
        loader.lamps.len(),
        placed_count,
        drawn,
        ported,
        cache.models.len(),
        cache.chunks.len(),
        cache.standard.len() + cache.statics.len(),
        cache.images.len(),
        started.elapsed().as_secs_f32()
    );
    let mut definitions: Vec<_> = cache.definitions.iter().collect();
    definitions.sort_by(|a, b| b.1.cmp(a.1));
    info!("material definitions: {definitions:?}");
    let mut shaders: Vec<_> = cache.pixel_shaders.iter().collect();
    shaders.sort_by(|a, b| b.1.cmp(a.1));
    info!("the game's pixel shaders the level needs (material objects): {shaders:?}");
    if !cache.missing.is_empty() {
        warn!(
            "{} not read; the first: {:?}",
            cache.missing.len(),
            &cache.missing[..cache.missing.len().min(10)]
        );
    }
}
