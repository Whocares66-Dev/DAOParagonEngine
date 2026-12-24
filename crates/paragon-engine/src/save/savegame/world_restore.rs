//! The world made from a save: the hero, the plots, the inventory, the party's settings, the events.

#[cfg(feature = "gui")]
mod party;
#[cfg(test)]
mod tests;

use crate::scripting::install_data::InstallData;
use paragon_core::gui::ClientOptionsState;
use paragon_core::world::World;
use paragon_formats::save::Save;

#[cfg(feature = "gui")]
pub use party::import_hero;

/// Run `GameModeLoading::UpdateGameLoad` (`0x006C76F0`) steps `0x5`..`0x10` directly on `world`, which
/// must already have been unloaded (`CClientExoApp::UnloadModule`, `0x006C78CB`) and be in
/// `GameMode::Loading` (9) with live process-wide state (`g_ClientOptions`, `Randoms`, `Achievements`).
pub(super) fn restore_world_in_place(
    world: &mut World,
    install: &paragon_assets::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    save: &Save,
    clocks: (f64, Option<f64>),
    cache: &crate::scripting::ScriptCache,
) -> Option<paragon_core::gui::mode_effects::LoadFailure> {
    let _phase = paragon_assets::profile::phase("world_from_save");
    let data = InstallData::new(install, Some(talks));
    paragon_data::save::savegame::world_restore::restore_world(
        world,
        install,
        talks,
        save,
        clocks,
        &data,
        |world, call| crate::scripting::with_world_functions(world, install, cache, Some(talks), call),
    )
}

/// Build a fresh startup world for a direct save load (`PARAGON_LOAD` / standalone tests):
/// creates the campaign module world, seeds process-wide `g_ClientOptions` (`0x00C32938`), enters
/// `GameMode::Loading` (9) through the real controller (`ask_game_load` + `update_game_mode`),
/// and runs `UpdateGameLoad` steps `0x5`..`0x10` in place.
pub(super) fn world_from_save_running(
    game: &std::path::Path,
    install: &paragon_assets::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    save: &Save,
    clocks: (f64, Option<f64>),
    cache: &crate::scripting::ScriptCache,
    profile: &std::path::Path,
    client_options: ClientOptionsState,
) -> World {
    let module_name = crate::scripting::normalize_module_name(&save.campaign.resource);
    let mut world = crate::scripting::world_of_module_with_profile(game, install, profile, &module_name);
    world.interface_mut().apply_client_options_state(client_options);
    world
        .ecs_mut()
        .get_resource_or_init::<crate::creature::character::HeroMorphs>()
        .embed_morph(save.hero.as_ref().map_or_default(|h| h.morph.clone()));
    world.ask_game_load();
    world.update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
    restore_world_in_place(&mut world, install, talks, save, clocks, cache);
    world
}
