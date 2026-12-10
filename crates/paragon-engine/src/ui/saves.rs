//! The save and load screens over Paragon's saves (issue #19, #20): the game's own `saveload` movie, filled as the
//! engine's `SaveLoadProxy` fills it (DAOLib dev/SAVES.md: the proxy's `SaveFileList` and `HeroList`, `SaveLoad.Mode`,
//! `OpenSlot`, `CurrentHero`, `ScreenshotPath` per entry; the messages `SetSaveLoadMode`, `SaveGame`, `LoadGame`,
//! `DeleteSaveGame`, `SelectHero`, `RefreshHeroes`; the movie's own scripts, read from its AS, say which path is read
//! where).
//!
//! A save is one of Paragon's own (a JSON file of capture.rs in Paragon's saves folder, with a small sidecar of what
//! the list shows and the picture the player saw when the menu opened) or one of the original game's in the player's
//! profile, which can be loaded and never written, changed or deleted. A character's list holds both, newest first. The
//! own saves are slots 1 and up with kind 0 (the engine's manual); the original's carry their folder's number and a
//! kind of 10 (manual), 11 (auto) or 12 (quick), which is what the movie hands back with the slot.

mod catalog;
mod jobs;
mod metadata;
mod screens;
#[cfg(test)]
mod tests;

pub(crate) use catalog::list_saves;
pub use catalog::{Choose, choose_hero_and_refresh_saves, refresh};
pub use jobs::{SaveJob, message, run_jobs};
pub(crate) use metadata::dds_of;
pub use metadata::{OwnMeta, picture_path, shot_into, write_meta, write_picture, write_picture_to};
pub use screens::into_game;
pub(crate) use screens::{inventory_close, inventory_show, save_load_close};

use crate::conversation::dialogue::talks::Talks;
use paragon_core::gui::tree::SaveEntry;

/// The own saves, newest first.
pub fn own_saves(install: &paragon_assets::Index, talks: &Talks) -> Vec<SaveEntry> {
    paragon_data::save::catalog::own_saves_excluding_profile(install, talks, &crate::save::profile::profile_file())
}

pub use paragon_data::save::catalog::can_open_for_read;

/// The end of the inventory's close (`GUIInventory::Close` 0x007318A4-0x007318ED): the screen's tab goes back to 0
/// (+0x1F4, the tab `SetItemListFilterMessage` 0x00731B10 keeps, zeroed at 0x007318C1) and the `Container` token is
/// cleared (`TokenManager::ClearObject` at 0x007318ED): no container is shown any more.
pub(crate) fn inventory_let_go(t: &mut paragon_core::gui::tree::Tree, world: &mut paragon_core::world::World) {
    t.category = 0;
    world.interface_mut().open_container = None;
}
