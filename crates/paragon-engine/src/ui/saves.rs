//! The save and load screens over Paragon's saves (issue #19, #20): the game's own `saveload` movie, filled as the
//! engine's `SaveLoadProxy` fills it (DAOLib dev/SAVES.md: the proxy's `SaveFileList` and `HeroList`, `SaveLoad.Mode`,
//! `OpenSlot`, `CurrentHero`, `ScreenshotPath` per entry; the messages `SetSaveLoadMode`, `SaveGame`, `LoadGame`,
//! `DeleteSaveGame`, `SelectHero`, `RefreshHeroes`; the movie's own scripts, read from its AS, say which path is read
//! where).
//!
//! A save is either one of Paragon's own (`.das` + `.das.met` + `screen.dds` in Paragon's own characters folder,
//! with an optional `.cosave.json` co-save) or one of the original game's in the player's profile, which can be loaded
//! and never written, changed or deleted. A character's list holds both, newest first. Paragon's own saves carry the
//! engine's kinds (0 manual, 1 auto, 2 quick, 3 post-campaign); the original profile's carry their folder's number
//! and a kind of 10 more (10 manual, 11 auto, 12 quick, 13 post-campaign), which is what the movie hands back with
//! the slot.

mod catalog;
mod jobs;
mod metadata;
mod screens;
#[cfg(test)]
mod tests;

pub(crate) use catalog::list_saves;
pub use catalog::{Choose, choose_hero_and_refresh_saves, refresh};
pub(crate) use jobs::pregame_unload;
pub use jobs::{SaveJob, message, run_jobs};
pub(crate) use metadata::dds_of;
pub use metadata::{shot_into, write_picture_to};
pub use screens::into_game;
pub(crate) use screens::{inventory_close, inventory_show, save_load_close};

pub use paragon_data::save::catalog::can_open_for_read;

/// The end of the inventory's close (`GUIInventory::Close` 0x007318A4-0x007318ED): the screen's tab goes back to 0
/// (+0x1F4, the tab `SetItemListFilterMessage` 0x00731B10 keeps, zeroed at 0x007318C1) and the `Container` token is
/// cleared (`TokenManager::ClearObject` at 0x007318ED): no container is shown any more.
pub(crate) fn inventory_let_go(t: &mut paragon_core::gui::tree::Tree, world: &mut paragon_core::world::World) {
    t.category = 0;
    world.interface_mut().open_container = None;
}
