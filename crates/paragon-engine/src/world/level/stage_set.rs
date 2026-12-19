//! A level drawn as a set beside the area: the party picker's stage.

#[cfg(feature = "gui")]
use crate::render::frame_space::sanitize_authored_rgb;
#[cfg(feature = "gui")]
use crate::render::material::DefaultTextures;
#[cfg(feature = "gui")]
use crate::world::level::drawing::DrawAssets;
#[cfg(feature = "gui")]
use crate::world::level::layout::rooms::{self, RoomModels, RoomSpawnOptions};
#[cfg(feature = "gui")]
use crate::world::level::lights::{RoomsLights, SceneLights, area_look, draw_lamp, room_lights};
#[cfg(feature = "gui")]
use crate::world::level::loader::{read_rooms_with, room_id, room_ids};
#[cfg(feature = "gui")]
use crate::world::level::prepared::ModelChunkFlags;
#[cfg(feature = "gui")]
use crate::world::level::{Install, MaterialDefinitions};
#[cfg(feature = "gui")]
use bevy::platform::collections::HashMap;
#[cfg(feature = "gui")]
use bevy::prelude::*;
#[cfg(feature = "gui")]
use paragon_assets::LevelLayout;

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
    mut assets: DrawAssets,
    settings: Option<Res<crate::settings::Settings>>,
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
    let mut loader = assets.scene_loader(&install.0, &definitions.0, &defaults, look);
    let load_sync = settings.as_ref().is_some_and(|s| s.load_sync);
    let lightmaps = settings.is_none_or(|s| !s.graphics.no_lightmaps);
    let room_ids = room_ids(layout.as_ref());
    let mut light_vis = HashMap::with_capacity(room_ids.len());
    let mut ids = Vec::new();
    let mut room_models = Vec::new();
    let rooms: Vec<_> = read_rooms_with(&install.0, &level, load_sync, |_, _, room| {
        RoomModels::from_room(room, None)
    })
    .into_iter()
    .filter_map(|(name, result)| match result {
        Ok((room, placed)) => {
            let id = room_id(&room_ids, &name);
            if let Some(id) = id {
                light_vis.insert(id, room.light_vis());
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

    {
        let placed_models = room_models
            .iter()
            .flat_map(|room| room.models.iter())
            .map(|entry| (entry.placed.file.clone(), ModelChunkFlags::ROOM));
        loader.prepare_models(load_sync, placed_models);
    }

    let effects = layout.map_or_default(|l| l.effects);
    let mut fills = Vec::new();
    let mut room_ambients = Vec::with_capacity(rooms.len());
    for (((_, room), placed), &id) in rooms.iter().zip(&room_models).zip(&ids) {
        if let Some(room_ambient) = room_lights(
            &install.0,
            room.transform(),
            &placed.light_layouts,
            id,
            &mut loader.lamps,
            &mut fills,
            &mut loader.probes,
        ) {
            room_ambients.push((room_ambient, id));
        }
    }
    let ambient = room_ambients.first().map_or(Vec3::ZERO, |(a, _)| *a);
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
                    .map(|f| {
                        (
                            crate::coords::to_bevy(f.at + offset),
                            f.radius,
                            sanitize_authored_rgb(f.colour),
                        )
                    })
                    .collect(),
                ambient: sanitize_authored_rgb(ambient),
                effects,
                fog: look.fog,
            },
            ChildOf(root),
        ))
        .id();
    // The stage's light manager (its constructor 0x00464BE0), its rooms' lights joined, its lists' capacities by the
    // graphics detail (`ApplyQuality` 0x00462210). Its own sun is none: the area's shows.
    let first_scene_light = loader.scene_lights.append(loader.lamps.iter().map(draw_lamp));
    loader.scene_lights.append(fills.iter().map(|lamp| {
        let mut light = draw_lamp(lamp);
        light.position = crate::coords::to_bevy(lamp.at + offset);
        light
    }));
    loader.first_scene_light = Some(first_scene_light);
    loader.cache.material_context = None;
    let scene = SceneLights::new(
        definitions.0.detail(),
        paragon_core::rendering::lights::sun::SceneLayout::None,
        Vec::new(),
        RoomsLights {
            lamps: &loader.lamps,
            fills: &[],
            probes: &loader.probes,
            ambients: &room_ambients,
            light_vis,
        },
    );
    rooms::spawn(
        &mut commands,
        &mut loader,
        set,
        &rooms,
        room_models,
        &ids,
        &scene,
        RoomSpawnOptions {
            parent_matrix: Mat4::from_translation(offset),
            stage: Some(set),
            override_ambient: None,
            lightmaps,
            room_markers: false,
            cut_away: false,
            collect_sun_occluders: false,
        },
    );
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
