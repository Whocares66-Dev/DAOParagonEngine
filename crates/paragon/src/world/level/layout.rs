//! The level's load: every room of its layout, each room's placed models and lamps, spawned under the root.

use crate::render::material::{
    DefaultTextures,
    static_mesh::{DaoStatic, SceneLights as GpuSceneLights, StaticInstances},
};
use crate::render::render_path::{AreaLight, AreaLook};
use crate::world::level::drawing::StaticLevelLamps;
use crate::world::level::lights::{
    LevelLights, ObjectLighting, RoomsLights, SceneLights, area_look, draw_lamp, light_subsets, room_lights,
    scene_layout,
};
use crate::world::level::loader::{Cache, Loader, ascii_lowercase, read_rooms, room_id, room_ids};
use crate::world::level::model_tree::{Assembly, spawn_model_tree};
use crate::world::level::{GameDir, Install, LevelBounds, LevelName, LevelRoot, MaterialDefinitions};
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::LevelLayout;
use paragon_core::rendering::lights::node::RoomLights;
use std::f32::consts::FRAC_PI_2;
use std::time::Instant;

mod rooms;
mod trees;

/// With no atlas records and a nonempty EnvModelInstanceID, the object tells its mesh nodes that texture variant
/// (`ApplyLightmapsOrTextureVariant` 0x00573380, `Object::SetTextureVariant` 0x005459E0).
pub(super) fn tells_texture_variant(placed: &paragon_assets::Placed) -> bool {
    placed.parts.is_empty() && !placed.instance_id.is_empty()
}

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
    match install
        .0
        .read(&format!("{}.arl", level.0))
        .and_then(|b| LevelLayout::parse(&b))
    {
        Ok(layout) => {
            loader.look = area_look(&layout);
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
    // The area's world wind (core's `Wind::load_wind`, `ChunkManager::LoadWind` 0x005C8830): its file's cloth block,
    // which each cloth takes at its first update (render/cloth.rs), replacing the earlier area's.
    let wind_name = level_layout.as_ref().map_or_default(|l| ascii_lowercase(&l.wind));
    commands.insert_resource(crate::render::cloth::LevelClothWind(
        paragon_core::physics::cloth_wind::world_wind(&wind_name, |w| {
            let file;
            let name = if w.ends_with(".wnd") {
                w
            } else {
                file = format!("{w}.wnd");
                &file
            };
            install
                .0
                .read(name)
                .ok()
                .and_then(|bytes| paragon_assets::wind_cloth_read(&bytes))
        })
        .map(crate::render::cloth::wind_block),
    ));
    commands.insert_resource(crate::render::frame::AreaFrameEffects(
        level_layout.as_ref().map_or_default(|layout| layout.effects.clone()),
    ));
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
    let rooms_phase = paragon_assets::profile::phase("rooms read");
    let room_ids = room_ids(level_layout.as_ref());
    let mut light_vis = HashMap::with_capacity(room_ids.len());
    let mut shadow_rooms = HashMap::with_capacity(room_ids.len());
    let decoded = read_rooms(&install.0, &level.0, crate::render::shadow::dyn_shadow_of);
    let mut ids = Vec::with_capacity(decoded.len());
    let rooms: Vec<_> = decoded
        .into_iter()
        .filter_map(|(name, result)| match result {
            Ok((room, shadow)) => {
                let id = room_id(&room_ids, &name);
                if let Some(id) = id {
                    light_vis.insert(id, room.light_vis());
                    shadow_rooms.extend(shadow.map(|s| (id, s)));
                }
                ids.push(id);
                Some((name, room))
            }
            Err(e) => {
                warn!("{name}: {e}");
                None
            }
        })
        .collect();
    drop(room_ids);

    drop(rooms_phase);
    // Every room's lamps and ambient light first: an object near a room's edge is lit by the next
    // room's lamps as well. A room whose layout has no ambient light takes the level's commonest.
    let mut fills = Vec::new();
    let mut room_ambients = Vec::with_capacity(rooms.len());
    for ((_, room), &id) in rooms.iter().zip(&ids) {
        if let Some(ambient) = room_lights(&install.0, room, id, &mut loader.lamps, &mut fills, &mut loader.probes) {
            room_ambients.push((ambient, id));
        }
    }
    let mut counted: HashMap<[u32; 3], (usize, Vec3)> = HashMap::default();
    for &(ambient, _) in &room_ambients {
        counted
            .entry(ambient.to_array().map(f32::to_bits))
            .or_insert((0, ambient))
            .0 += 1;
    }
    let commonest = counted.values().max_by_key(|(n, _)| *n).map_or(Vec3::ZERO, |(_, a)| *a);
    // PARAGON_AMBIENT: its colour in place of the room layouts' own, the props' ambient light's too.
    let override_ambient = std::env::var_os("PARAGON_AMBIENT").is_some().then_some(area.ambient);
    // The scene's light manager, the rooms' layout models' lights joined to it.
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
    let rooms::RoomDraw {
        placed_count,
        drawn,
        ported,
        bounds: placed_bounds,
    } = rooms::spawn(
        &mut commands,
        &mut loader,
        world,
        &rooms,
        &ids,
        &scene,
        &static_rooms,
        override_ambient,
        lightmaps,
        lightmap_srgb,
    );

    trees::spawn(
        &mut commands,
        &mut loader,
        &game,
        level_layout.as_ref(),
        &rooms,
        world,
        &mut tree_materials,
        &mut wind_counter,
    );

    if let Some(placed_bounds) = placed_bounds {
        *bounds = placed_bounds;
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
    // The layout kept: a script's atmosphere sets are written over its values while the area stands
    // (`render_path::script_atmosphere`).
    commands.insert_resource(crate::render::render_path::AreaLayout(level_layout));
    let lamp_count = loader.lamps.len();
    commands.insert_resource(StaticLevelLamps {
        first: first_scene_light,
        count: lamp_count,
        rooms: static_rooms,
    });
    commands.insert_resource(LevelLights {
        scene,
        lamps: std::mem::take(&mut loader.lamps),
        probes: std::mem::take(&mut loader.probes),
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
        lamp_count,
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
