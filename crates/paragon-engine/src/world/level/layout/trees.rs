//! The level's SpeedTree actors, wind table and shared textures.

use crate::render::material::tree::DaoTree;
use crate::render::state::Sampler;
use crate::render::trees::{TreeActors, TreeAssets, WindCounter, wind_table_with_baker};
use crate::world::level::GameDir;
use crate::world::level::loader::Loader;
use crate::world::level::pictures::{TextureKey, image_bytes, read_image};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::{LevelLayout, Room};

pub(super) fn spawn(
    commands: &mut Commands,
    loader: &mut Loader,
    game: &GameDir,
    layout: Option<&LevelLayout>,
    rooms: &[(String, Room)],
    world: Entity,
    tree_materials: &mut Assets<DaoTree>,
    wind_counter: &mut WindCounter,
    baker: Option<&std::path::Path>,
) {
    // The rooms' SpeedTree trees and grass (trees.rs), baked by the game's DLL where not yet.
    if let Some(layout) = layout {
        let _phase = paragon_assets::profile::phase("trees::spawn");
        let install = loader.install;
        let Loader {
            meshes,
            images,
            picture_stats,
            defaults,
            look,
            ..
        } = loader;
        let wind = images.add(wind_table_with_baker(install, &game.0, layout, baker));
        let mut read: [HashMap<String, Option<Handle<Image>>>; 2] = Default::default();
        let mut file = String::new();
        let mut image = |name: &str, srgb: bool| -> Option<Handle<Image>> {
            name.clone_into(&mut file);
            file.make_ascii_lowercase();
            file.push_str(".dds");
            let read = &mut read[usize::from(srgb)];
            if let Some(found) = read.get(file.as_str()) {
                return found.clone();
            }
            let cache_key = TextureKey::File(file.clone(), srgb, Sampler::LINEAR_WRAP);
            let found = if let Some(hit) = picture_stats.get_cached(&cache_key) {
                Some(hit)
            } else {
                read_image(install, &file, srgb)
                    .map_err(|e| warn!("tree texture {file}: {e}"))
                    .ok()
                    .map(|img| {
                        let bytes = image_bytes(&img);
                        let handle = images.add(img);
                        picture_stats.insert_cached(cache_key, handle.clone(), bytes);
                        handle
                    })
            };
            read.insert(file.clone(), found.clone());
            found
        };
        let actors = crate::render::trees::spawn_with_baker(
            commands,
            install,
            &game.0,
            layout,
            rooms,
            world,
            look,
            TreeAssets {
                meshes,
                trees: tree_materials,
                image: &mut image,
                shadow_techniques: crate::render::material::tree::shadow_techniques(loader.definitions, install),
                flat_normal: defaults.flat_normal.clone(),
                wind,
                counter: wind_counter,
            },
            baker,
        );
        commands.insert_resource(TreeActors(actors));
    } else {
        commands.insert_resource(TreeActors::default());
    }
}
