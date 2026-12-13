//! The level's SpeedTree actors, wind table and shared textures.

use crate::render::material::tree::{DaoTree, TreeInstances};
use crate::render::state::Sampler;
use crate::render::trees::{TreeActors, TreeAssets, TreeCanopies, WindCounter, wind_table_with_baker};
use crate::world::level::GameDir;
use crate::world::level::loader::Loader;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::{LevelLayout, Room};

#[expect(
    clippy::too_many_arguments,
    reason = "level spawn forwards loader resources and tree storage handles directly without an extra wrapper"
)]
pub(super) fn spawn(
    commands: &mut Commands,
    loader: &mut Loader,
    game: &GameDir,
    layout: Option<&LevelLayout>,
    rooms: &[(String, Room)],
    world: Entity,
    tree_materials: &mut Assets<DaoTree>,
    tree_instances: &mut TreeInstances,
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
            let found = picture_stats
                .load_image(install, images, &file, srgb, Sampler::LINEAR_WRAP)
                .map_err(|e| warn!("tree texture {file}: {e}"))
                .ok();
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
                instances: tree_instances,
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
        commands.insert_resource(TreeCanopies::default());
    }
}
