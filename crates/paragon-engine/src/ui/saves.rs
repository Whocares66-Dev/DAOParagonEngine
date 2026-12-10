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
use paragon_core::gui::panels::saves::{newest_first, own_slot};
use paragon_core::gui::tree::SaveEntry;

use catalog::list_name;
use metadata::{meta_path, unix_of};

/// The own saves, newest first.
pub fn own_saves(install: &paragon_assets::Index, talks: &Talks) -> Vec<SaveEntry> {
    own_saves_excluding_profile(install, talks, &crate::save::profile::profile_file())
}

fn own_saves_excluding_profile(
    install: &paragon_assets::Index,
    talks: &Talks,
    profile: &std::path::Path,
) -> Vec<SaveEntry> {
    let dates = crate::ui::datetime::dates(install, talks);
    let Ok(dir) = std::fs::read_dir(crate::save::capture::saves_dir()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    // The profile's own file lives in the saves' folder when PARAGON_SAVES names it (save/profile.rs `profile_file`):
    // it is no save, and listed as one it was every character's newest, their details then blank (#506).
    for entry in dir.filter_map(Result::ok) {
        let path = entry.path();
        if path == profile {
            continue;
        }
        let Some(file) = path.file_name().and_then(|f| f.to_str()) else {
            continue;
        };
        let Some(stem) = file.strip_suffix(".json").filter(|s| !s.ends_with(".meta")) else {
            continue;
        };
        let (slot, kind) = own_slot(stem);
        let modified = entry.metadata().and_then(|m| m.modified()).map_or(0, unix_of);
        let meta: OwnMeta = std::fs::read(meta_path(stem))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| OwnMeta {
                saved_at: modified,
                ..Default::default()
            });
        let picture = picture_path(stem);
        out.push(SaveEntry {
            name: list_name(talks, kind, slot, &meta.name, &meta.area, stem),
            slot,
            kind,
            area: meta.area,
            time_played: dates.format_elapsed_time(i64::from(meta.seconds)),
            last_played: crate::ui::datetime::date_and_time(&dates, meta.saved_at),
            story: String::new(),
            class_id: meta.class_id,
            level: meta.level,
            screenshot: if picture.exists() {
                picture.display().to_string()
            } else {
                String::new()
            },
            load: format!("paragon:{stem}"),
            hero: meta.hero,
            own: true,
            at: meta.saved_at,
        });
    }
    newest_first(&mut out);
    out
}

/// `SaveLoadProxy::CanOpenForRead` (0x006CB910): whether the file opens for reading, as `ECFileAccess::FileAccess`
/// opens it (GENERIC_READ 0x80000000, OPEN_EXISTING 3: the handle is not -1), then closes it. A file that is there but
/// cannot be opened fails it, as does one another handle holds for writing: read access shares reading only
/// (0x004C926B). An empty path fails (0x004C91DA), as the open of one does.
pub fn can_open_for_read(path: &std::path::Path) -> bool {
    let mut open = std::fs::OpenOptions::new();
    open.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        open.share_mode(FILE_SHARE_READ);
    }
    open.open(path).is_ok()
}

/// FILE_SHARE_READ: the share mode `ECFileAccess::FileAccess::FileAccess` (0x004C9170) opens a file for reading with
/// (PUSH 0x1 at 0x004C926B).
#[cfg(windows)]
const FILE_SHARE_READ: u32 = 1;

/// The end of the inventory's close (`GUIInventory::Close` 0x007318A4-0x007318ED): the screen's tab goes back to 0
/// (+0x1F4, the tab `SetItemListFilterMessage` 0x00731B10 keeps, zeroed at 0x007318C1) and the `Container` token is
/// cleared (`TokenManager::ClearObject` at 0x007318ED): no container is shown any more.
pub(crate) fn inventory_let_go(t: &mut paragon_core::gui::tree::Tree, world: &mut paragon_core::world::World) {
    t.category = 0;
    world.interface_mut().open_container = None;
}
