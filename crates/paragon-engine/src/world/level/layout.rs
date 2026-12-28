//! The level's load: every room of its layout, each room's placed models and lamps, spawned under the root.

use crate::render::material::DefaultTextures;
use crate::render::render_path::{AreaLight, AreaLook};
use crate::world::level::drawing::DrawAssets;
use crate::world::level::drawing::StaticLevelLamps;
use crate::world::level::lights::{
    LevelLights, ObjectLighting, RoomsLights, SceneLights, area_look, draw_lamp, light_subsets, room_lights,
    scene_layout,
};
use crate::world::level::loader::{read_rooms_with, room_id, room_ids};
use crate::world::level::model_tree::{Assembly, spawn_model_tree};
use crate::world::level::prepared::{ModelChunkFlags, PreparedBatch, prepare_model_batch};
use crate::world::level::{Install, LevelBounds, LevelName, LevelRoot, MaterialDefinitions, quat};
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::LevelLayout;
use paragon_formats::ascii_lowercase;
use std::f32::consts::FRAC_PI_2;
use std::time::Instant;

pub(super) mod rooms;
mod trees;

/// With no atlas records and a nonempty EnvModelInstanceID, the object tells its mesh nodes that texture variant
/// (`ApplyLightmapsOrTextureVariant` 0x00573380, `Object::SetTextureVariant` 0x005459E0).
pub(super) fn tells_texture_variant(placed: &paragon_assets::Placed) -> bool {
    placed.parts.is_empty() && !placed.instance_id.is_empty()
}

/// The camera clear colour for a loaded level layout: behind an outdoor terrain sky dome with active
/// fog, the fog's colour (so the horizon matches what lies behind the dome); otherwise black (what
/// interiors, room-based courtyards with hidden/unentered rooms, caves, fogless domes, and unreadable
/// layouts clear to, never inheriting the previous area's clear colour).
pub(super) fn level_clear_color(layout: Option<&LevelLayout>, look: &AreaLook) -> Color {
    if layout.is_some_and(|l| l.chunked && !l.sky_dome.is_empty())
        && let Some((colour, _, _)) = look.fog
    {
        let linear = crate::render::frame_space::srgb_to_linear_rgb(colour);
        Color::linear_rgb(linear.x, linear.y, linear.z)
    } else {
        Color::BLACK
    }
}

type DecodedRooms = Vec<(
    String,
    Result<
        (
            paragon_assets::Room,
            (
                Option<paragon_core::rendering::lights::sun::DynShadow>,
                rooms::RoomModels,
            ),
        ),
        paragon_assets::Error,
    >,
)>;

/// System set for the startup [`spawn_level`] system so downstream startup systems can order after it.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct SpawnLevelSet;

/// Level layout, room files, and prepared level model batches built off-thread during `BackgroundPrep` so
/// `spawn_level` only ingests results and spawns ECS entities while `load_town` animates smoothly.
pub(crate) struct PreparsedLevel {
    level: String,
    layout: Option<Result<LevelLayout, String>>,
    decoded_rooms: DecodedRooms,
    models_batch: PreparedBatch,
}

/// Parse `{level}.arl`, decode all room `.rml` files, and batch-prepare the level's sky dome and room models
/// completely off the main thread.
pub(crate) fn prepare_level_off_thread(
    install: &paragon_assets::Index,
    definitions: &paragon_assets::Materials,
    level: &str,
) -> PreparsedLevel {
    let layout = Some(
        install
            .read(&format!("{level}.arl"))
            .and_then(|b| LevelLayout::parse(&b))
            .map_err(|e| e.to_string()),
    );
    let level_layout = layout.as_ref().and_then(|r| r.as_ref().ok());
    let chunked = level_layout.is_some_and(|l| l.chunked);
    let decoded_rooms = decode_level_rooms(install, level, chunked, false);
    let sky_dome = level_layout
        .map(|l| l.sky_dome.as_str())
        .filter(|d| !d.is_empty())
        .map(|d| (d.to_owned(), ModelChunkFlags::PLAIN));
    let placed_models = decoded_rooms
        .iter()
        .filter_map(|(_, result)| result.as_ref().ok())
        .flat_map(|(_, (_, placed))| placed.models.iter())
        .map(|entry| (entry.placed.file.clone(), ModelChunkFlags::ROOM));
    let models_batch = prepare_model_batch(
        install,
        Some(definitions),
        sky_dome.into_iter().chain(placed_models),
        false,
    );
    PreparsedLevel {
        level: level.to_owned(),
        layout,
        decoded_rooms,
        models_batch,
    }
}

fn decode_level_rooms(install: &paragon_assets::Index, level: &str, chunked: bool, load_sync: bool) -> DecodedRooms {
    read_rooms_with(install, level, load_sync, |name, bytes, room| {
        let shadow = crate::render::shadow::dyn_shadow_of(bytes);
        // In chunked exterior terrain levels (`EC::CExteriorChunk::ReadRmlHeader` 0x005CD970), `<chunk>_0.rml` and
        // `<chunk>_1.rml` hold parallel 1-to-1 `EnvRoomModelList` arrays; a model present in detail 0 whose detail 1
        // slot is empty (`ChunkTile::SetDetail` 0x005CCBC0) cross-fades across the 80 m +- 0.5 m tile LOD boundary.
        let coarse_empty = chunked
            .then(|| {
                let lower = ascii_lowercase(name);
                let stem = lower.strip_suffix("_0.rml")?;
                let coarse_bytes = install.read(&format!("{stem}_1.rml")).ok()?;
                let coarse = paragon_assets::Room::parse(&coarse_bytes).ok()?.models();
                Some(coarse.into_iter().map(|m| m.file.is_empty()).collect::<Vec<bool>>())
            })
            .flatten();
        (shadow, rooms::RoomModels::from_room(room, coarse_empty.as_deref()))
    })
}

pub fn spawn_level(
    In(prepared): In<Option<PreparsedLevel>>,
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    level: Res<LevelName>,
    defaults: Res<DefaultTextures>,
    mut area: ResMut<AreaLight>,
    mut look: ResMut<AreaLook>,
    mut assets: DrawAssets,
    settings: Option<Res<crate::settings::Settings>>,
    mut bindposes: ResMut<Assets<SkinnedMeshInverseBindposes>>,
    (mut tree_materials, mut tree_instances, mut wind_counter): (
        ResMut<Assets<crate::render::material::tree::DaoTree>>,
        ResMut<crate::render::material::tree::TreeInstances>,
        ResMut<crate::render::trees::WindCounter>,
    ),
    (mut bounds, mut clear): (ResMut<LevelBounds>, ResMut<ClearColor>),
) {
    let started = Instant::now();
    let _phase = paragon_assets::profile::phase("spawn_level (self)");
    // The light manager's lists' capacities by the graphics detail (its constructor 0x00464BE0 through `ApplyQuality`
    // 0x00462210).
    let detail = definitions.0.detail();
    assets.instances.reset();
    assets.scene_lights.reset();
    tree_instances.reset();
    let mut loader = assets.scene_loader(&install.0, &definitions.0, &defaults, AreaLook::default());
    loader.stream_async = true;
    let mut pre = prepared.filter(|p| p.level.eq_ignore_ascii_case(&level.0));
    // The level's layout: its sun, fog and glow; and its trees.
    let mut level_layout = None;
    let parsed_layout = pre.as_mut().and_then(|p| p.layout.take()).unwrap_or_else(|| {
        install
            .0
            .read(&format!("{}.arl", level.0))
            .and_then(|b| LevelLayout::parse(&b))
            .map_err(|e| e.to_string())
    });
    match parsed_layout {
        Ok(layout) => {
            loader.look = area_look(&layout);
            level_layout = Some(layout);
        }
        Err(e) => warn!("{}.arl: {e}", level.0),
    }
    clear.0 = level_clear_color(level_layout.as_ref(), &loader.look);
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
    commands.insert_resource(crate::render::material_fade::ActiveTileFades(0));
    let world = commands
        .spawn((
            Name::new(format!("level {}", level.0)),
            Transform::from_rotation(Quat::from_rotation_x(-FRAC_PI_2)),
            Visibility::default(),
            LevelRoot,
        ))
        .id();

    let graphics = settings.as_ref().map(|s| &s.graphics);
    let load_sync = settings.as_ref().is_some_and(|s| s.load_sync);
    let lightmaps = graphics.is_none_or(|g| !g.no_lightmaps);
    let chunked = level_layout.as_ref().is_some_and(|l| l.chunked);
    // Each room's number in the layout's room list, by its definition's name (rooms.rs).
    let rooms_phase = paragon_assets::profile::phase("rooms read");
    let room_ids = room_ids(level_layout.as_ref());
    let mut light_vis = HashMap::with_capacity(room_ids.len());
    let mut shadow_rooms = HashMap::with_capacity(room_ids.len());
    let decoded = match pre.as_mut() {
        Some(p) => std::mem::take(&mut p.decoded_rooms),
        None => decode_level_rooms(&install.0, &level.0, chunked, load_sync),
    };
    let mut ids = Vec::with_capacity(decoded.len());
    let mut room_models = Vec::with_capacity(decoded.len());
    let rooms: Vec<_> = decoded
        .into_iter()
        .filter_map(|(name, result)| match result {
            Ok((room, (shadow, placed))) => {
                let id = room_id(&room_ids, &name);
                if let Some(id) = id {
                    light_vis.insert(id, room.light_vis());
                    shadow_rooms.extend(shadow.map(|s| (id, s)));
                }
                ids.push(id);
                room_models.push(placed);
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
    {
        let _phase = paragon_assets::profile::phase("room models prepare");
        if let Some(p) = pre.as_mut() {
            loader.cache.prepared.ingest_batch(std::mem::take(&mut p.models_batch));
        } else {
            let sky_dome = level_layout
                .as_ref()
                .map(|l| l.sky_dome.as_str())
                .filter(|d| !d.is_empty())
                .map(|d| (d.to_owned(), ModelChunkFlags::PLAIN));
            let placed_models = room_models
                .iter()
                .flat_map(|room| room.models.iter())
                .map(|entry| (entry.placed.file.clone(), ModelChunkFlags::ROOM));
            loader.prepare_models(load_sync, sky_dome.into_iter().chain(placed_models));
        }
    }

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
        let lighting = ObjectLighting::default();
        let mut own = Assembly {
            sky_dome: true,
            ..Assembly::default()
        };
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
        look.sky_has_sun = loader.look.sky_has_sun;
    }
    // Every room's lamps and ambient light first: an object near a room's edge is lit by the next
    // room's lamps as well. A room whose layout has no ambient light takes the level's commonest.
    let mut windows = crate::render::practical_lights::WindowSources::default();
    let mut masks = crate::render::mask_lights::MaskLights::default();
    let mut emissive_models = HashMap::new();
    let mut fills = Vec::new();
    let mut room_ambients = Vec::with_capacity(rooms.len());
    for (((_, room), placed), &id) in rooms.iter().zip(&room_models).zip(&ids) {
        let (at, turn) = room.transform();
        let room_to_level = Mat4::from_rotation_translation(quat(turn), Vec3::from_array(at));
        for entry in &placed.models {
            let beam = &entry.placed;
            // Some fixtures are embedded in architecture with generic names.
            // Cache even empty results and require positive emissive evidence.
            let name = beam.file.to_ascii_lowercase();
            let sources = emissive_models.entry(name.clone()).or_insert_with(|| {
                if name.starts_with("fxe_") {
                    Vec::new()
                } else {
                    crate::render::mask_lights::model_lights(&install.0, &name).unwrap_or_default()
                }
            });
            for mut light in sources.iter().copied() {
                let local = Vec3::from_array(beam.at) + quat(beam.turn) * (light.position * beam.scale);
                light.position = room_to_level.transform_point3(local);
                let scale = beam.scale.abs().clamp(0.25, 2.);
                light.reach *= scale;
                light.source_radius *= scale;
                if light.position.is_finite() && scale.is_finite() {
                    masks.0.push(light);
                }
            }
            if !beam
                .file
                .as_bytes()
                .get(..b"fxe_sunbeam_".len())
                .is_some_and(|s| s.eq_ignore_ascii_case(b"fxe_sunbeam_"))
            {
                continue;
            }
            // Sunbeam particle pivots are near (sometimes below) the floor. Recover
            // the aperture from the model's tilted local Z and authored scale.
            let up = room_to_level.transform_vector3(quat(beam.turn) * Vec3::Z);
            let pivot = room_to_level.transform_point3(Vec3::from_array(beam.at));
            // A vertical effect has no reliable wall orientation.
            if up.truncate().length_squared() < 1e-8 {
                continue;
            }
            let Some(outward) = up.with_z(0.).try_normalize() else {
                continue;
            };
            let scale = beam.scale.clamp(0.25, 3.);
            let mut source = pivot + up * (8.6 * scale);
            let mut inward = -outward;
            // Prefer the actual stained glass plane where it is placed separately.
            if let Some((window, normal)) = placed
                .models
                .iter()
                .filter_map(|entry| {
                    let m = &entry.placed;
                    if !m.file.eq_ignore_ascii_case("chi_chawindow") {
                        return None;
                    }
                    let pos = room_to_level.transform_point3(Vec3::from_array(m.at));
                    let normal = room_to_level.transform_vector3(quat(m.turn) * Vec3::Y);
                    (pos.distance_squared(source) < 16.).then_some((pos, normal))
                })
                .min_by(|a, b| a.0.distance_squared(source).total_cmp(&b.0.distance_squared(source)))
            {
                source = window - normal * 0.65 + Vec3::Z * 1.1;
                inward = -normal;
            }
            let axis = (inward * 0.8 - outward * 0.35 - Vec3::Z).normalize();
            if source.is_finite() && axis.is_finite() && scale.is_finite() {
                windows.0.push((source, axis, scale));
            }
        }
        if let Some(ambient) = room_lights(
            &install.0,
            room.transform(),
            &placed.light_layouts,
            id,
            &mut loader.lamps,
            &mut fills,
            &mut loader.probes,
        ) {
            room_ambients.push((ambient, id));
        }
    }
    info!("RT window emitters in {}: {}", level.0, windows.0.len());
    info!("RT mask emitters in {}: {}", level.0, masks.0.len());
    commands.entity(world).insert((windows, masks));
    let mut counted: HashMap<[u32; 3], (usize, Vec3)> = HashMap::default();
    for &(ambient, _) in &room_ambients {
        counted
            .entry(ambient.to_array().map(f32::to_bits))
            .or_insert((0, ambient))
            .0 += 1;
    }
    let commonest = counted.values().max_by_key(|(n, _)| *n).map_or(Vec3::ZERO, |(_, a)| *a);
    // PARAGON_AMBIENT: its colour in place of the room layouts' own, the props' ambient light's too.
    let override_ambient = graphics.is_some_and(|g| g.ambient.is_some()).then_some(area.ambient);
    // The scene's light manager, the rooms' layout models' lights joined to it.
    let first_scene_light = loader.scene_lights.append(loader.lamps.iter().map(draw_lamp));
    loader.scene_lights.append(fills.iter().map(draw_lamp));
    loader.first_scene_light = Some(first_scene_light);
    loader.cache.material_context = None;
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
    if graphics.is_none_or(|g| !g.no_sun_shadows) {
        spawn_shadow_sun(
            &mut commands,
            world,
            &loader.look,
            level_layout.as_ref(),
            shadow_rooms.values().any(|s| s.enabled),
        );
    }
    let collect_sun_occluders = level_layout
        .as_ref()
        .is_some_and(|l| !l.chunked && !l.sky_dome.is_empty())
        && shadow_rooms
            .values()
            .any(|s| s.enabled && crate::render::lights::angled_room_sun(s.vector).is_some());
    let rooms::RoomDraw {
        placed_count,
        drawn,
        ported,
        bounds: placed_bounds,
        sun_occluders,
    } = rooms::spawn(
        &mut commands,
        &mut loader,
        world,
        &rooms,
        room_models,
        &ids,
        &scene,
        rooms::RoomSpawnOptions {
            parent_matrix: Mat4::IDENTITY,
            stage: None,
            override_ambient,
            lightmaps,
            room_markers: true,
            cut_away: true,
            collect_sun_occluders,
        },
    );
    if !sun_occluders.is_empty() {
        info!(
            "{}: {} room sun-occluder triangles indexed",
            level.0,
            sun_occluders.triangle_count()
        );
    }
    commands.insert_resource(sun_occluders);

    trees::spawn(
        &mut commands,
        &mut loader,
        level_layout.as_ref(),
        &rooms,
        world,
        &mut tree_materials,
        &mut tree_instances,
        &mut wind_counter,
    );

    if let Some(placed_bounds) = placed_bounds {
        *bounds = placed_bounds;
    }
    let probe_cubes = (0..loader.probes.len())
        .map(|i| {
            loader.probe_cube(&ObjectLighting {
                probe: Some(i),
                ..default()
            })
        })
        .collect();
    // The layout kept: a script's atmosphere sets are written over its values while the area stands
    // (`render_path::script_atmosphere`).
    commands.insert_resource(crate::render::render_path::AreaLayout(level_layout));
    let lamp_count = loader.lamps.len();
    commands.insert_resource(StaticLevelLamps {
        first: first_scene_light,
    });
    commands.insert_resource(LevelLights {
        id: super::lights::LightSceneId::new(),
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
    info!("material definitions at graphics detail {detail}: {definitions:?}");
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

fn spawn_shadow_sun(
    commands: &mut Commands,
    world: Entity,
    look: &AreaLook,
    layout: Option<&LevelLayout>,
    room_shadows: bool,
) {
    // PrepareFrame (0x00462360) uses a terrain layout's direction even when only the
    // figures get sunlight. The map projects their shadows onto the baked level lighting.
    // Keep outdoor_sun's sky and colour checks for outdoor effects and world casters.
    let direction = if let Some(direction) = look.terrain_shadow_direction() {
        direction
    } else if !layout.is_some_and(|l| l.chunked) && room_shadows {
        // A room level has no sun, and its shadows follow a room's dynamic shadow (`steer_sun`): the sun that casts
        // them starts straight down (LightManagerDefault's +0xC0..+0xC8, written -UnitZ by its constructor at
        // 0x00464CF8..0x00464D00 and handed out by `GetShadowDirection` 0x00462290; `ShadowMaps::Update` 0x00453900
        // falls back to (0, 0, -1) too, 0x004539A7). The maps' own gates are that Update's: a camera (0x0045392D) and
        // bits 1 and 2 of the flags at 0x00C1E7E4 (0x00453935, 0x0045393D; the options' `Quality`, shadow.rs).
        Vec3::NEG_Z
    } else {
        return;
    };
    commands.spawn((crate::render::shadow::vanilla_sun(direction), ChildOf(world)));
}

#[cfg(test)]
mod tests {
    use super::{area_look, level_clear_color};
    use crate::render::render_path::AreaLook;
    use bevy::prelude::*;
    use paragon_assets::LevelLayout;

    #[test]
    fn terrain_without_a_direction_and_rooms_without_dynamic_shadows_skip_the_shadow_sun() {
        for (chunked, room_shadows, expected) in [(true, true, 0), (false, true, 1), (false, false, 0)] {
            let layout = LevelLayout {
                chunked,
                sun_colour_char: Some([1.; 4]),
                ..default()
            };
            let mut world = World::new();
            let root = world.spawn_empty().id();
            super::spawn_shadow_sun(
                &mut world.commands(),
                root,
                &area_look(&layout),
                Some(&layout),
                room_shadows,
            );
            world.flush();
            assert_eq!(
                world.query::<&crate::render::shadow::VanillaSun>().iter(&world).count(),
                expected
            );
        }
    }

    #[test]
    fn enclosed_terrain_keeps_the_authored_shadow_direction_without_an_environmental_sun() {
        // orz100d.arl fields 3150, 3152 and 3149. The Commons has cast shadows on the floor
        // during orz200cs_guardsmen_fight, despite the black level sunlight.
        let layout = LevelLayout {
            chunked: true,
            sun_direction: [-0.07427, 0.8595462, -0.5056325],
            sun_colour: [0., 0., 0., 1.],
            sun_colour_char: Some([0.71, 0.50, 0.29, 1.]),
            ..default()
        };
        let look = area_look(&layout);
        assert!(look.outdoor_sun().is_none());
        let mut world = World::new();
        let root = world.spawn_empty().id();
        super::spawn_shadow_sun(&mut world.commands(), root, &look, Some(&layout), false);
        world.flush();
        let (light, transform) = world.query::<(&DirectionalLight, &Transform)>().single(&world).unwrap();
        assert!(light.shadow_maps_enabled);
        assert_eq!(light.color, Color::BLACK);
        assert!(
            transform
                .forward()
                .dot(Vec3::from_array(layout.sun_direction).normalize())
                > 0.9999
        );
    }

    #[test]
    fn clear_color_is_deterministic_for_fogless_domes_and_missing_layouts() {
        let fogged_dome = LevelLayout {
            chunked: true,
            sky_dome: "sb_day".to_owned(),
            atmosphere: vec![
                ("AtmoFogColor".to_owned(), vec![0.4, 0.5, 0.6]),
                ("AtmoFogIntensity".to_owned(), vec![0.25]),
            ],
            ..Default::default()
        };
        let fogged_look = area_look(&fogged_dome);
        let fog_rgb = crate::render::frame_space::srgb_to_linear_rgb(fogged_look.fog.expect("active fog").0);
        assert_eq!(
            level_clear_color(Some(&fogged_dome), &fogged_look),
            Color::linear_rgb(fog_rgb.x, fog_rgb.y, fog_rgb.z)
        );

        // Room-based courtyard with a sky dome and active fog (e.g. Castle Cousland `hrt201d`) clears to
        // black so hidden/unentered rooms stay black instead of showing the fog tint.
        let courtyard_rooms = LevelLayout {
            chunked: false,
            ..fogged_dome
        };
        assert_eq!(
            level_clear_color(Some(&courtyard_rooms), &area_look(&courtyard_rooms)),
            Color::BLACK
        );

        // Sky dome with zero-intensity fog clears to black instead of inheriting a prior area's fog.
        let zero_fog_dome = LevelLayout {
            chunked: true,
            sky_dome: "sb_day".to_owned(),
            atmosphere: vec![
                ("AtmoFogColor".to_owned(), vec![0.4, 0.5, 0.6]),
                ("AtmoFogIntensity".to_owned(), vec![0.0]),
            ],
            ..Default::default()
        };
        assert_eq!(
            level_clear_color(Some(&zero_fog_dome), &area_look(&zero_fog_dome)),
            Color::BLACK
        );

        // Sky dome with missing fog clears to black.
        let no_fog_dome = LevelLayout {
            sky_dome: "sb_day".to_owned(),
            ..Default::default()
        };
        assert_eq!(
            level_clear_color(Some(&no_fog_dome), &area_look(&no_fog_dome)),
            Color::BLACK
        );

        // Interior without a dome clears to black even when indoor fog is active.
        let interior = LevelLayout {
            atmosphere: vec![
                ("AtmoFogColor".to_owned(), vec![0.3, 0.2, 0.2]),
                ("AtmoFogIntensity".to_owned(), vec![0.5]),
            ],
            ..Default::default()
        };
        assert_eq!(level_clear_color(Some(&interior), &area_look(&interior)), Color::BLACK);

        // Missing or unreadable layout clears to black.
        assert_eq!(level_clear_color(None, &AreaLook::default()), Color::BLACK);
    }
}
