//! A level from the game's files: every room of `env/<level>`, each room's
//! placed models, each model's node tree, its meshes, materials and lightmaps.
//!
//! Every mesh gets its material (`render_path.rs`): the game's own shader where its
//! family is ported (`material.rs`) and Bevy's StandardMaterial as a stand-in
//! otherwise, lit by the game's lightmaps.
//!
//! The game's world is Z up; Bevy's is Y up. Everything read is spawned under
//! one root turned -90° about X, so every transform below is the file's own.

use bevy::prelude::*;
use paragon_assets::{Index, Materials};
use std::sync::Arc;

pub(crate) mod area_contents;
pub(crate) mod creature_spawn;
pub(crate) mod drawing;
mod figure_materials;
pub(crate) mod figures;
pub(crate) mod hero;
pub(crate) mod layout;
pub(crate) mod lights;
pub(crate) mod live_material;
pub(crate) mod loader;
mod material_object;
pub(crate) mod mesh;
mod model_tree;
pub(crate) mod module_events;
pub(crate) mod pending;
pub(crate) mod pictures;
mod prepared;
pub(crate) mod redraw;
#[cfg(feature = "gui")]
pub(crate) mod stage_set;
pub(crate) mod surface_materials;

pub(crate) use area_contents::spawn_area;
#[cfg(test)]
pub(crate) use creature_spawn::MAIN_HAND_SLOT;
pub(crate) use creature_spawn::{ClipRest, ClipTree, EyeBind, Weapons, Wielded, appearance_height, appearance_size};
#[cfg(feature = "gui")]
pub(crate) use figures::Paperdoll;
pub(crate) use hero::{Player, Walker, spawn_character};
pub(crate) use layout::spawn_level;
pub(crate) use module_events::ModuleLoaded;

/// Where the game is installed (`PARAGON_GAME`, else `[Launcher] GameDir` in `paragon.ini`, else default install):
/// its `bin_ship` holds the DLLs the tools load, the tree baker's `speedtreert.dll`.
#[derive(Resource, Clone)]
pub struct GameDir(pub std::path::PathBuf);

/// The game's install, read once: every resource in the game's order.
pub use paragon_plugin::gui::Install;

/// File names, effect rows and appearance IDs are only unique within an install index.
/// Drop both hits and misses when a campaign or its overrides change.
pub(crate) fn clear_install_caches(world: &mut World) {
    if let Some(cache) = world.get_resource::<crate::scripting::ScriptCache>() {
        cache.clear();
    }
    if let Some(mut pictures) = world.get_resource_mut::<pictures::PictureStats>() {
        pictures.clear();
    }
    if let Some(mut effects) = world.get_resource_mut::<crate::render::vfx::asset::EffectLibrary>() {
        effects.clear_all();
    }
    if let Some(mut cache) = world.get_resource_mut::<loader::AreaRenderCache>() {
        cache.clear();
    }
}

/// The game's material definitions (materials.erf), which a material object names.
#[derive(Resource, Clone)]
pub struct MaterialDefinitions(pub Arc<Materials>);

/// The level to show, as `env/` names it: "den000d", "cir220d".
#[derive(Resource)]
pub struct LevelName(pub String);

/// The area being shown, when the name given was an area's: what it places is spawned on its level.
#[derive(Resource)]
pub struct AreaToShow(pub Option<crate::world::area::Area>);

/// The warm-up thread of the start (main.rs), which the first area waits for.
#[derive(Resource)]
pub struct WarmUp(pub std::sync::Mutex<Option<std::thread::JoinHandle<()>>>);

/// The level's root: everything read is under it, turned from the game's Z up to Bevy's Y up.
#[derive(Component)]
pub struct LevelRoot;

/// The script-world object of the area shown (the save tree builds an area afresh on each entry, so there is no
/// other registry): what draw_made draws the objects the scripts made in it by.
#[derive(Resource, Default)]
pub struct ShownArea(pub Option<u32>);

/// Where the creature walked starts, in the game's x and y: an area transition's waypoint, else
/// PARAGON_START, else the grid's middle.
#[derive(Resource, Default)]
pub struct StartAt(pub Option<Vec2>, pub Option<Quat>);

/// The box of every placed model's origin, in Bevy's space, for the camera.
#[derive(Resource, Default)]
pub struct LevelBounds {
    pub min: Vec3,
    pub max: Vec3,
}

/// The level's rooms, by name (core's `is_room_file`).
fn room_names(install: &Index, level: &str) -> Vec<String> {
    let level = level.to_ascii_lowercase();
    install
        .names()
        .filter(|name| paragon_core::world::level_files::is_room_file(&level, name))
        .collect()
}

fn quat(q: [f32; 4]) -> Quat {
    Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize()
}

/// The game's level space (Z up) in Bevy's (Y up): (x, y, z) is (x, z, -y).
fn bevy_space(p: Vec3) -> Vec3 {
    crate::coords::to_bevy(p)
}
