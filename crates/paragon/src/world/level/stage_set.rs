//! A level drawn as a set beside the area: the party picker's stage.

use crate::render::lights::uniform_rgb;
use crate::render::material::{
    DefaultTextures,
    static_mesh::{DaoStatic, SceneLights as GpuSceneLights, StaticInstances},
};
use crate::render::state::Sampler;
use crate::vector::ToCore;
use crate::world::level::layout::variant_told;
use crate::world::level::lights::{
    LevelBody, LevelChoice, ObjectLighting, RoomsLights, SceneLights, area_look, draw_lamp, room_lights,
};
use crate::world::level::loader::{Cache, Loader, static_lamps};
use crate::world::level::{Install, MaterialDefinitions, bevy_space, quat, room_names};
use bevy::math::Rect;
use bevy::pbr::Lightmap;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::{LevelLayout, Room};
use paragon_core::rendering::lights::node::{Body, RoomLights};

/// A level drawn as a set beside the area (the party picker's stage, gui_picker_stage.rs): the figures' lights in
/// Bevy's space (position, reach, colour) and the layout's ambient, for the figures the set is lit by; and what the
/// stage's scene is drawn with while it is current (`CCArea::SetSceneActive` 0x0067C3B0): its layout's frame effects
/// (EnvAreaFrameBufEffectList, which `SetCurrentFrameEffects` 0x0067B1B0 makes the frame's) and its atmosphere's fog
/// (colour, intensity, cap), the scene's own.
#[cfg(feature = "gui")]
#[derive(Component, Clone, Default)]
pub(crate) struct StageSet {
    pub(crate) fills: Vec<(Vec3, f32, Vec3)>,
    pub(crate) ambient: Vec3,
    pub(crate) effects: Vec<paragon_assets::FrameEffect>,
    pub(crate) fog: Option<(Vec3, f32, f32)>,
}

/// A level's rooms, models and lamps spawned as a child of `root`, `offset` (the game's frame) from where the level's
/// own origin would be, for a stage that is a place of its own in the world: what `spawn_level` does for the rooms,
/// made with this level's own look (its layout's sun, none in a room level, and its fog, as the stage's scene has
/// them), without the area's globals (ambient, sky, trees, bounds and the probes' volume), lit by this level's lamps
/// alone. A one-shot system: `commands.run_system_cached_with(spawn_stage_set, (root, level, offset))`.
#[cfg(feature = "gui")]
pub(crate) fn spawn_stage_set(
    In((root, level, offset)): In<(Entity, String, Vec3)>,
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    defaults: Res<DefaultTextures>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut standard: ResMut<Assets<StandardMaterial>>,
    mut statics: ResMut<Assets<DaoStatic>>,
    (mut terrains, mut skies, mut waters, mut characters): (
        ResMut<Assets<crate::render::material::terrain::DaoTerrain>>,
        ResMut<Assets<crate::render::material::sky::DaoSky>>,
        ResMut<Assets<crate::render::material::water::DaoWater>>,
        ResMut<Assets<crate::render::material::character::DaoCharacter>>,
    ),
    (mut flows, mut lavas, mut clouds, mut vistas, mut distortions, mut picture_stats): (
        ResMut<Assets<crate::render::material::water::DaoFlowingWater>>,
        ResMut<Assets<crate::render::material::water::DaoLava>>,
        ResMut<Assets<crate::render::material::sky::DaoClouds>>,
        ResMut<Assets<crate::render::material::terrain::DaoVista>>,
        ResMut<Assets<crate::render::material::distortion::DaoDistortion>>,
        ResMut<super::pictures::PictureStats>,
    ),
    mut images: ResMut<Assets<Image>>,
    mut instances: ResMut<StaticInstances>,
    mut scene_lights: ResMut<GpuSceneLights>,
) {
    let layout = install
        .0
        .read(&format!("{level}.arl"))
        .and_then(|b| LevelLayout::parse(&b))
        .map_err(|e| warn!("{level}.arl: {e}"))
        .ok();
    // The stage's scene draws with its own atmosphere, not the area played's: the set's materials are made with its
    // look.
    let look = layout.as_ref().map_or_default(area_look);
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
        look,
        cache: Cache::default(),
        pending: Vec::new(),
    };
    let effects = layout.as_ref().map_or_default(|l| l.effects.clone());
    let room_ids: HashMap<String, i32> = layout.map_or_default(|l| {
        l.rooms
            .into_iter()
            .map(|(id, file)| (file.to_ascii_lowercase(), id))
            .collect()
    });
    let id_of = |name: &str| {
        room_ids
            .get(&name.strip_suffix(".rml").unwrap_or(name).to_ascii_lowercase())
            .copied()
    };
    let mut light_vis: HashMap<i32, Vec<i32>> = HashMap::default();
    let rooms: Vec<(String, Room)> = room_names(&install.0, &level)
        .into_iter()
        .filter_map(
            |name| match install.0.read(&name).and_then(|bytes| Room::parse(&bytes)) {
                Ok(room) => {
                    if let Some(id) = id_of(&name) {
                        light_vis.insert(id, room.light_vis());
                    }
                    Some((name, room))
                }
                Err(e) => {
                    warn!("{name}: {e}");
                    None
                }
            },
        )
        .collect();
    let mut fills = Vec::new();
    let ambients: Vec<Option<Vec3>> = rooms
        .iter()
        .map(|(name, room)| {
            room_lights(
                &install.0,
                room,
                id_of(name),
                &mut loader.lamps,
                &mut fills,
                &mut loader.probes,
            )
        })
        .collect();
    let ambient = ambients.iter().flatten().next().copied().unwrap_or(Vec3::ZERO);
    // The lamps' places are the materials' (the shader works in the world's space), so they move with the set.
    for lamp in &mut loader.lamps {
        lamp.at += offset;
    }
    for probe in &mut loader.probes {
        probe.at += offset;
    }
    let set = commands
        .spawn((
            Name::new(format!("stage set {level}")),
            Transform::from_translation(offset),
            Visibility::default(),
            StageSet {
                fills: fills
                    .iter()
                    .map(|f| (bevy_space(f.at + offset), f.radius, uniform_rgb(f.colour)))
                    .collect(),
                ambient: uniform_rgb(ambient),
                effects,
                fog: look.fog,
            },
            ChildOf(root),
        ))
        .id();
    let lightmap_srgb = !crate::render::frame_space::vanilla_gamma_enabled();
    let lightmaps = std::env::var_os("PARAGON_NO_LIGHTMAPS").is_none();
    // The stage's light manager (its constructor 0x00464BE0), its rooms' lights joined, its lists' capacities by the
    // graphics detail (`ApplyQuality` 0x00462210). Its own sun is none: the area's shows.
    let static_rooms = RoomLights::new(
        light_vis
            .iter()
            .map(|(&room, visible)| (room, visible.clone()))
            .collect(),
    );
    let first_scene_light = loader.scene_lights.append(loader.lamps.iter().map(draw_lamp));
    loader.scene_lights.append(fills.iter().map(|lamp| {
        let mut light = draw_lamp(lamp);
        light.position = bevy_space(lamp.at + offset);
        light
    }));
    loader.first_scene_light = Some(first_scene_light);
    let scene = SceneLights::new(
        crate::render::shadow::graphics_detail(),
        paragon_core::rendering::lights::sun::SceneLayout::None,
        Vec::new(),
        RoomsLights {
            lamps: &loader.lamps,
            fills: &[],
            probes: &loader.probes,
            ambients: &[],
            light_vis,
        },
    );
    for (room_name, room) in &rooms {
        let room_id = id_of(room_name);
        let (at, turn) = room.transform();
        let room_matrix =
            Mat4::from_translation(offset) * Mat4::from_rotation_translation(quat(turn), Vec3::from_array(at));
        let room_entity = commands
            .spawn((
                Name::new(room_name.clone()),
                Transform {
                    translation: Vec3::from_array(at),
                    rotation: quat(turn),
                    ..default()
                },
                Visibility::default(),
                ChildOf(set),
            ))
            .id();
        for placed in room.models() {
            let Some(model) = loader.model(&placed.file) else {
                continue;
            };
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
            commands.entity(placed_entity).insert(crate::render::vfx::RoomEffect {
                model: placed.file.clone(),
                scale: placed.scale,
                params: placed.user_params.clone(),
                cut_away: false,
            });
            let placed_matrix = room_matrix
                * Mat4::from_scale_rotation_translation(
                    Vec3::splat(placed.scale),
                    quat(placed.turn),
                    Vec3::from_array(placed.at),
                );
            let (mesh_file, nodes) = (model.mesh_file(), model.nodes());
            let mut entities: Vec<Entity> = Vec::with_capacity(nodes.len());
            let mut matrices: Vec<Mat4> = Vec::with_capacity(nodes.len());
            let told = variant_told(&placed, &nodes);
            for (node, &variant_told) in nodes.iter().zip(&told) {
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
                if let Some(mesh) = &node.mesh
                    && let Some((handle, low, high)) = {
                        let colours = loader.is_water(&mesh.material);
                        loader.chunk(&mesh_file, &mesh.chunk, colours)
                    }
                {
                    let handle = loader.unskinned(&handle);
                    let centre = matrix.transform_point3((low + high) * 0.5);
                    let radius = (high - low).length() * 0.5;
                    let LevelChoice { probe, .. } = scene.level_choice(LevelBody {
                        centre,
                        radius,
                        room: room_id,
                        kind: paragon_core::rendering::lights::manager::RENDERABLE_MESH,
                        owner_prop: false,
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
                        // As the area's room meshes: no ambient (see there).
                        ambient: Vec3::ZERO,
                        probe,
                        owner_prop: false,
                    };
                    let part = lightmaps
                        .then(|| loader.room_lightmap(&placed, mesh, variant_told))
                        .flatten();
                    let materials = loader.materials(&mesh.material, part.as_ref(), &lighting);
                    if loader.is_drawn(&mesh.material) {
                        entity.insert((Mesh3d(handle), materials));
                        if paragon_core::rendering::shadow_partition::casts_into_sun_maps(
                            paragon_core::rendering::shadow_partition::CasterSource::Level,
                            mesh.casts_shadow,
                        ) {
                            entity.insert(crate::render::shadow::CastsShadow);
                        }
                    }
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
                }
                entities.push(entity.id());
            }
        }
    }
    info!(
        "stage set {level}: {} rooms, {} lamps, {} figure lights",
        rooms.len(),
        loader.lamps.len(),
        fills.len()
    );
    commands
        .entity(set)
        .insert(crate::render::lights::StageLampFlicker::new(
            scene,
            first_scene_light,
            &loader.lamps,
        ));
}
