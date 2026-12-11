//! The world made from a save: the hero, the plots, the inventory, the party's settings, the events.

#[cfg(feature = "gui")]
mod party;
#[cfg(test)]
mod tests;

use crate::scripting::install_data::InstallData;
use paragon_core::world::World;
use paragon_formats::save::Save;

#[cfg(feature = "gui")]
pub use party::import_hero;

pub(super) fn world_from_save_with_profile(
    game: &std::path::Path,
    install: &paragon_assets::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    save: &Save,
    clocks: (f64, Option<f64>),
    profile: &std::path::Path,
) -> World {
    world_from_save_running(
        game,
        install,
        talks,
        save,
        clocks,
        &crate::scripting::ScriptCache::default(),
        profile,
    )
}

/// Restore the saved world with scripts from `cache`.
fn world_from_save_running(
    game: &std::path::Path,
    install: &paragon_assets::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    save: &Save,
    clocks: (f64, Option<f64>),
    cache: &crate::scripting::ScriptCache,
    profile: &std::path::Path,
) -> World {
    let _phase = paragon_assets::profile::phase("world_from_save");
    let module_name = crate::scripting::normalize_module_name(&save.campaign.resource);
    let mut world = crate::scripting::world_of_module_with_profile(game, install, profile, &module_name);
    world
        .ecs_mut()
        .get_resource_or_init::<crate::creature::character::HeroMorphs>()
        .embed_morph(save.hero.as_ref().map_or_default(|h| h.morph.clone()));
    let data = InstallData::new(install, Some(talks));
    paragon_data::save::savegame::world_restore::restore_world(
        &mut world,
        install,
        talks,
        save,
        clocks,
        &data,
        |world, call| crate::scripting::with_world_functions(world, install, cache, Some(talks), call),
    );
    world
}
