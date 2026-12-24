//! The original game's saved games, loaded (issue #20): a save from the player's profile opens at
//! its area, with the hero and the party as they were, the plots, the module's variables, and the
//! area's objects as left, each under the id the save gave it.
//!
//! The reading is paragon-formats' (`paragon_data::savegame`), into Paragon's model of a save (paragon-assets's
//! `save::Save`), which its own saves share (capture.rs). What a load does is the engine's (DAOLib dev/LOAD_EVENTS.md,
//! dev/SAVES.md): the area is built from its saved struct rather than its template, the objects restored from
//! save data send no SPAWN, and the area's load events are the save's (AREALOADSAVE_SPECIAL 41,
//! PRELOADEXIT 42, POSTLOADEXIT 43), the game in mode 9 (Loading) until the last has run.
//!
//! A save is the tree the engine keeps in memory all the time (client app +0x14C; DAOLib
//! dev/LOAD_EVENTS.md, "Area lists"): [`SaveTree`] is that tree here. Leaving an area writes its struct
//! into it ([`leave_areas`], the engine's 0x00683C80) and lets its objects go; entering builds the area
//! from the struct under the same object ids (0x0068B1B0 -> 0x006882C0), or from its templates when the
//! tree has none. A save written later holds every area of the tree (capture.rs).
//!
//! The creatures', placeables' and triggers' commands and the party's tactics are restored as a saved game's load does
//! (savecommand.rs; not when an area comes back from the tree), the event queue's script events and the clocks (the
//! world timer, the time played) too. Not restored: the queue's engine events (no consumer), a command's sub-actions, a
//! heroic list and an item's properties are kept as saved, not interpreted.

use bevy::prelude::*;
use paragon_formats::save::Save;
use std::sync::Arc;

pub use paragon_data::save::savegame::{SaveTree, SavedObject, area_overlay, saved_objects};
pub(crate) mod loading;
pub(crate) mod world_restore;

/// The game loaded: its save, kept for what it holds of the areas not entered yet.
#[derive(Resource, Clone)]
pub struct LoadedGame {
    pub name: String,
    pub save: Arc<Save>,
    /// Shared raw `.das` bytes and parsed GFF4 schema for subsequent saves and O(1) placeable struct reads.
    pub raw: Option<paragon_data::fields::SavedFile>,
}

impl LoadedGame {
    /// The world made again from the save, its story so far the save's: the tree
    /// the game holds after a load is the file's (`SaveGame::ParseData` 0x006488A0), so its records go on from those.
    pub fn world(
        &self,
        game: &std::path::Path,
        install: &paragon_assets::Index,
        talks: &crate::conversation::dialogue::talks::Talks,
        now: f64,
        frame_clock: Option<f64>,
    ) -> paragon_core::world::World {
        self.world_with_profile(
            game,
            install,
            talks,
            (now, frame_clock),
            &crate::scripting::ScriptCache::default(),
            &crate::save::profile::profile_file(),
            paragon_core::gui::ClientOptionsState::default(),
        )
    }

    pub(crate) fn world_with_profile(
        &self,
        game: &std::path::Path,
        install: &paragon_assets::Index,
        talks: &crate::conversation::dialogue::talks::Talks,
        clocks: (f64, Option<f64>),
        cache: &crate::scripting::ScriptCache,
        profile: &std::path::Path,
        client_options: paragon_core::gui::ClientOptionsState,
    ) -> paragon_core::world::World {
        world_restore::world_from_save_running(game, install, talks, &self.save, clocks, cache, profile, client_options)
    }
}

pub use paragon_data::save::savegame::save_path;

/// Resolves the on-disk `.das` path for `name`, honoring `Settings::saves_dir` in `world`.
pub(crate) fn save_path_in(world: &World, name: &str) -> Option<std::path::PathBuf> {
    paragon_data::save::savegame::save_path_in(name, crate::settings::Settings::in_world(world).saves_dir.as_deref())
}

/// Opens `name` using `saves_dir` (from `Settings::saves_dir`) when set, falling back to Paragon's default saves dir.
pub(crate) fn open_with_saves_dir(name: &str, saves_dir: Option<&std::path::Path>) -> Result<LoadedGame, String> {
    let started = std::time::Instant::now();
    let file = paragon_data::save::savegame::open_in(name, saves_dir, |load| {
        super::capture::save_slots::remember_played_in(saves_dir, load);
    })?;
    info!(
        "save {name}: {} kept areas, in {} at {:?}, read in {:?}",
        file.save.area_tags().count(),
        file.save.campaign.entry_area,
        file.save.campaign.entry_position,
        started.elapsed()
    );
    Ok(LoadedGame {
        name: file.name,
        save: file.save,
        raw: Some(file.raw),
    })
}

/// Opens `name`, honoring `Settings::saves_dir` in `world`.
#[cfg(any(feature = "gui", feature = "remote"))]
pub(crate) fn open_in(world: &World, name: &str) -> Result<LoadedGame, String> {
    open_with_saves_dir(name, crate::settings::Settings::in_world(world).saves_dir.as_deref())
}

/// Reads only the hero (and optionally party) from `name` for character import / appearance preview, honoring
/// `Settings::saves_dir` in `world`.
#[cfg(feature = "gui")]
pub(crate) fn open_import_in(
    world: &World,
    name: &str,
    include_party: bool,
) -> Result<paragon_formats::save::SaveImport, String> {
    paragon_data::save::savegame::open_import_in(
        name,
        crate::settings::Settings::in_world(world).saves_dir.as_deref(),
        include_party,
    )
}

pub fn open(name: &str) -> Result<LoadedGame, String> {
    open_with_saves_dir(name, None)
}

#[cfg(test)]
mod tests {
    /// The add-ins' quests still file with the text gate (#317): with the player's install, its AddIns.xml and the
    /// plain copies of the add-ins (PARAGON_ADDINS), Warden's Keep's main plot (dao_prc_nrx_1) and the Stone Prisoner's
    /// (Shale's offer) are read, have a flag whose journal text is a string of the add-in's table, and setting it files
    /// the quest. Skipped without the install or the copies.
    #[test]
    fn an_addins_quest_files_with_its_tables() {
        let game = paragon_assets::game_install();
        let Some(copies) = std::env::var_os("PARAGON_ADDINS")
            .map(std::path::PathBuf::from)
            .filter(|d| d.is_dir() && game.join("bin_ship").exists())
        else {
            return;
        };
        let documents = paragon_assets::documents_folder()
            .map(|d| d.join("BioWare").join("Dragon Age"))
            .filter(|d| d.is_dir());
        let cache = std::env::temp_dir().join("paragon-index");
        let install = std::sync::Arc::new(
            paragon_assets::Index::build_with_copies(&game, documents.as_deref(), Some(&cache), Some(&copies))
                .expect("index"),
        );
        let talks = crate::conversation::dialogue::talks::Talks::new(install.clone());
        for plot in ["gwb000pt_main", "shl000pt_main"] {
            let mut world = crate::scripting::world_of_campaign(&game, &install);
            let data = world
                .plots()
                .manager
                .plot(plot)
                .cloned()
                .unwrap_or_else(|| panic!("{plot} read"));
            let flag = data
                .flags
                .iter()
                .find(|f| f.journal != u32::MAX && talks.string(f.journal).is_some_and(|t| !t.is_empty()))
                .unwrap_or_else(|| panic!("{plot}: a flag with journal text"));
            eprintln!(
                "{plot} flag {} ({}): {:?}",
                flag.id,
                flag.name,
                talks.string(flag.journal)
            );
            let cache = crate::scripting::ScriptCache::default();
            let hero = world.hero();
            crate::scripting::plots::set_plot_flag(
                &mut world,
                &install,
                &cache,
                Some(&talks),
                plot,
                flag.id,
                true,
                hero,
            );
            assert!(
                world
                    .plots()
                    .journal
                    .in_progress
                    .iter()
                    .chain(&world.plots().journal.completed)
                    .any(|e| e.resref == plot),
                "{plot} filed"
            );
        }
    }
}
