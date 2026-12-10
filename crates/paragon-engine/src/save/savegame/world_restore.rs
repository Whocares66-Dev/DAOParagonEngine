//! The world made from a save: the hero, the plots, the inventory, the party's settings, the events.

mod campaign;
mod events;
mod party;

#[cfg(test)]
mod tests;

use campaign::{module_made, read_counters, read_module_state};
use paragon_assets::save::Save;
use paragon_core::world::World;
use party::{make_party, read_hero, read_party};

#[cfg(test)]
pub use events::restore_events;
pub use events::saved_events;
#[cfg(feature = "gui")]
pub use party::import_hero;
pub(crate) use party::restore_party_settings;

/// The races table (`CRules::GetInt(5, race, 0x052BEA01)`, 0x0074A910), whose Appearance column `LoadFromStruct`
/// derives a loaded creature's original type from.
pub(super) const RACES_TABLE: i32 = 5;

/// The script world of a loaded game, made in the order of the game load's steps (`GameModeLoading::UpdateGameLoad`
/// 0x006C76F0): the module made (step 7) over the new game's world (the module's script and variables, the area lists);
/// the save's counters (step 5); the module's saved state (step 8: its variables, the journal, the world map, the plot
/// actions, the groups' hostility); the party made under its saved id (step 0xA); the hero (step 0xB); the party's read
/// (step 0x10: the lines seen, the pool, the leader, the plots, the inventory, the settings); and what later steps
/// apply held for them (the saved events, step 0x12; the selection, step 0x15). Scripts run where the exe runs them (a
/// restored creature's EQUIP), so the hero's see the plots as step 0xB has them: not yet read.
///
/// `now` is the host's clock (the scripts' `WorldClock::now`, the app's elapsed seconds), set before anything
/// is restored: what the save keeps as time left (effects, the queue's events) comes due from it, not
/// from 0, which a load into a running game would put in the past. `frame_clock` is the frame clock's total where the
/// app runs one (`EclipseGame` +0xB4), which the load's sample of the time played is taken on
/// (`CCPlayer::LoadFromSave`); none before the app's first frame. `talks` reads the journal's texts.
#[cfg(test)]
pub fn world_from_save(
    game: &std::path::Path,
    install: &paragon_assets::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    save: &Save,
    now: f64,
    frame_clock: Option<f64>,
) -> World {
    world_from_save_with_profile(
        game,
        install,
        talks,
        save,
        (now, frame_clock),
        &crate::save::profile::profile_file(),
    )
}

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
    let mut world = module_made(game, install, save, clocks, profile);
    read_counters(&mut world, save);
    // Step 8 (`GameModeLoading::UpdateGameLoad` 0x006C7B7C): `CTlkTable::SetGender` before `CCModule::Load`.
    talks.set_gender(save.hero.appearance.gender == Some(paragon_core::gui::portrait::GENDER_FEMALE));
    read_module_state(&mut world, install, talks, save);
    make_party(&mut world, save);
    read_hero(&mut world, install, talks, cache, save);
    read_party(&mut world, install, talks, cache, save);
    // What the load's later steps apply, held until them: the saved events (step 0x12) and the selection (step 0x15).
    let selected = match save.party.selected {
        0 => paragon_core::scripting::value::OBJECT_INVALID,
        id => id,
    };
    world.hold_for_game_load(saved_events(save), selected);
    world
}
