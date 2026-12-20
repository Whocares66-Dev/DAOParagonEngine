//! The save and load screens over Paragon's saves (issue #19, #20): the game's own `saveload` movie, filled as the
//! engine's `SaveLoadProxy` fills it (DAOLib dev/SAVES.md: the proxy's `SaveFileList` and `HeroList`, `SaveLoad.Mode`,
//! `OpenSlot`, `CurrentHero`, `ScreenshotPath` per entry; the messages `SetSaveLoadMode`, `SaveGame`, `LoadGame`,
//! `DeleteSaveGame`, `SelectHero`, `RefreshHeroes`; the movie's own scripts, read from its AS, say which path is read
//! where).
//!
//! By default, Paragon reads and writes saves in the same `<Documents>/BioWare/Dragon Age/Characters/` folder as the
//! original game (`.das` + `.das.met` + `screen.dds`, with an optional `.cosave.json` co-save). When `PARAGON_SAVES`
//! redirects Paragon's own saves elsewhere, both directories are listed newest first: Paragon's own saves carry the
//! engine's kinds (0 manual, 1 auto, 2 quick, 3 post-campaign) and can be overwritten/deleted, while saves from the
//! separate original profile carry kind + 10 (10–13) and are read-only.

mod catalog;
mod jobs;
mod metadata;
mod screens;
#[cfg(test)]
mod tests;

pub(crate) use catalog::party_listing;
pub use catalog::{Choose, refresh};
pub use jobs::{SaveJob, message, run_jobs};
pub use metadata::shot_into;
pub(crate) use metadata::{SAVE_THUMBNAIL_HEIGHT, SAVE_THUMBNAIL_WIDTH, dds_from_rgba_rows};
pub use screens::into_game;
pub(crate) use screens::{close_screens, inventory_close, inventory_show, save_load_close};

pub use paragon_data::save::catalog::can_open_for_read;

/// The end of the inventory's close (`GUIInventory::Close` 0x007318A4-0x007318ED): the screen's tab goes back to 0
/// (+0x1F4, the tab `SetItemListFilterMessage` 0x00731B10 keeps, zeroed at 0x007318C1) and the `Container` token is
/// cleared (`TokenManager::ClearObject` at 0x007318ED): no container is shown any more.
pub(crate) fn inventory_let_go(t: &mut paragon_core::gui::tree::Tree, world: &mut paragon_core::world::World) {
    t.category = 0;
    world.interface_mut().open_container = None;
}
