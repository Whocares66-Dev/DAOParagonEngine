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
use paragon_assets::save::{Save, SavedArea, SavedCreature, SavedPlaceable, SavedStore, SavedTrigger, SavedWaypoint};
use std::collections::HashMap;
use std::sync::Arc;

pub(crate) mod area_overlay;
pub(crate) mod loading;
pub(crate) mod saved_objects;
pub(crate) mod world_restore;

/// The save tree the game keeps in memory: the areas of the save it was loaded from (read when asked
/// for) and those written since by leaving them. A tag is "visited" when the tree holds it.
#[derive(Resource, Default, Clone)]
pub struct SaveTree {
    base: Option<Arc<Save>>,
    written: HashMap<String, SavedArea>,
}

impl SaveTree {
    /// The tree of a game loaded from a save: its areas.
    pub fn of(save: Arc<Save>) -> Self {
        Self {
            base: Some(save),
            written: HashMap::new(),
        }
    }

    /// The struct the tree holds for an area, as last written, and the one to build it from when the party enters it.
    /// An area left in this game was written with both command lists empty, as the engine's kept, unsaved area has them
    /// (DAOLib dev/SAVES.md, SAVE_WRITER.md section A rows 14 and 15; `leave_areas`), so its creatures do not resume
    /// commands from the time the party left; the commands are restored only on a saved game's load (the common object
    /// read, 0x00698ED0).
    pub fn area(&self, tag: &str) -> Option<SavedArea> {
        let key = tag.to_ascii_lowercase();
        self.written
            .get(&key)
            .cloned()
            .or_else(|| self.base.as_ref().and_then(|b| b.area(tag)))
    }

    /// An area's struct written (an area left).
    pub fn write(&mut self, mut area: SavedArea) {
        for c in &mut area.creatures {
            (c.commands, c.current_command, c.current_subactions) = (Vec::new(), None, None);
        }
        for p in &mut area.placeables {
            (p.commands, p.current_command, p.current_subactions) = (Vec::new(), None, None);
        }
        for t in &mut area.triggers {
            (t.commands, t.current_command, t.current_subactions) = (Vec::new(), None, None);
        }
        self.written.insert(area.tag.to_ascii_lowercase(), area);
    }

    /// The tags of every area the tree holds: those written, then the save's.
    pub fn tags(&self) -> Vec<String> {
        let mut tags: Vec<String> = self.written.values().map(|a| a.tag.clone()).collect();
        tags.sort();
        if let Some(b) = &self.base {
            for t in b.area_tags.iter().chain(b.areas.iter().map(|a| &a.tag)) {
                if !tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                    tags.push(t.clone());
                }
            }
        }
        tags
    }
}

/// What a placed object carries of the save it was restored from.
#[derive(Clone, Debug)]
pub enum SavedObject {
    Creature(Box<SavedCreature>),
    Placeable(Box<SavedPlaceable>),
    Trigger(Box<SavedTrigger>),
    Waypoint(SavedWaypoint),
    Store(Box<SavedStore>),
}

impl SavedObject {
    /// The id the save gave the object.
    pub fn id(&self) -> u32 {
        match self {
            Self::Creature(c) => c.id,
            Self::Placeable(p) => p.id,
            Self::Trigger(t) => t.id,
            Self::Waypoint(w) => w.id,
            Self::Store(s) => s.id,
        }
    }
}

/// The game loaded: its save, kept for what it holds of the areas not entered yet.
#[derive(Resource, Clone)]
pub struct LoadedGame {
    pub name: String,
    pub save: Arc<Save>,
    /// The save's story so far (16008), which Paragon's model of a save has no room for; empty for one of Paragon's own
    /// JSON saves, which keep none.
    pub story: paragon_core::save::story_so_far::StorySoFar,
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
            &crate::save::profile::profile_file(),
        )
    }

    pub(crate) fn world_with_profile(
        &self,
        game: &std::path::Path,
        install: &paragon_assets::Index,
        talks: &crate::conversation::dialogue::talks::Talks,
        clocks: (f64, Option<f64>),
        profile: &std::path::Path,
    ) -> paragon_core::world::World {
        let mut world = world_restore::world_from_save_with_profile(game, install, talks, &self.save, clocks, profile);
        world.interface_mut().story_so_far = self.story.clone();
        world
    }
}

/// Resolves the on-disk file path for a save name (Paragon JSON or DAO `.das`).
pub fn save_path(name: &str) -> Option<std::path::PathBuf> {
    name.strip_prefix("paragon:")
        .map(crate::save::capture::save_file)
        .or_else(|| name.ends_with(".json").then(|| name.into()))
        .or_else(|| paragon_assets::save::find_save(name))
}

/// The save named by PARAGON_LOAD (`<character>/<slot>`, as `Hero/Slot_4`), opened.
pub fn open(name: &str) -> Result<LoadedGame, String> {
    let _phase = paragon_assets::profile::phase("savegame::open");
    // One of Paragon's own (capture.rs): `paragon:<name>` in its saves folder, or the path of a `.json`.
    let own = name
        .strip_prefix("paragon:")
        .map(crate::save::capture::save_file)
        .or_else(|| name.ends_with(".json").then(|| name.into()));
    if let Some(path) = own {
        let save = crate::save::capture::read(&path)?;
        crate::save::capture::save_slots::remember_played(name);
        return Ok(LoadedGame {
            name: name.to_owned(),
            save: Arc::new(save),
            story: Default::default(),
        });
    }
    let path = paragon_assets::save::find_save(name).ok_or_else(|| format!("no save {name} in the profile"))?;
    let started = std::time::Instant::now();
    // `SaveGame::Read` (0x00645650, `paragon_core::gui::panels::saves::save_game_read`): the file read whole, then
    // taken only where it is a PC GFF V4.0 (0x00645728) of a supported version and build (0x0064573B); either refusal
    // is a file that cannot be opened (`LoadGameFromSlot` 0x005DA500 shows strref 374423, "Unable to open file. Your
    // file may have been corrupted."). The `PLAYERS` folder is Paragon's own characters folder, the only one it writes:
    // a save of the player's original profile is out of it, and its profile is left as it is.
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let players = format!("{}\\", paragon_assets::save::own_characters_dir().display());
    let mut parsed = None;
    let read = paragon_core::gui::panels::saves::save_game_read(
        &bytes,
        || matches!(parsed.insert(paragon_data::savegame::parse_with_story(&bytes)), Ok((save, _)) if save.supported()),
        &path.to_string_lossy(),
        &players,
    );
    let (save, story) = match parsed {
        None => return Err(format!("save {name}: not a PC GFF V4.0 file")),
        Some(Err(e)) => return Err(e),
        Some(Ok(opened)) => opened,
    };
    let Some(read) = read else {
        return Err(format!(
            "save {name}: build {} version {} is not one the game loads",
            save.build, save.save_version
        ));
    };
    // A save taken is the last played (`SetLastPlayedGame` at 0x00645799), and the hero's picture in its folder is
    // copied to the character's, the copy's failure not looked at (0x006459A4).
    crate::save::capture::save_slots::remember_played(name);
    if let Some((from, to)) = read.picture {
        let _ = std::fs::copy(from, to);
    }
    // `LoadGameFromSlot` (0x005DA500 at 0x005DA5D6) takes a save for unreadable where its campaign resource's name is
    // empty (`SaveGame::GetCampaignResource`): what a read that failed leaves, and what a save naming none has.
    if save.campaign.resource.is_empty() {
        return Err(format!("save {name}: it names no campaign"));
    }
    info!(
        "save {name}: {} kept areas, in {} at {:?}, read in {:?}",
        save.area_tags.len(),
        save.campaign.entry_area,
        save.campaign.entry_position,
        started.elapsed()
    );
    Ok(LoadedGame {
        name: name.to_owned(),
        save: Arc::new(save),
        story,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An area left in this game is written without its commands, as the engine's kept area has none (SAVES.md); a
    /// store of it is let go with the rest, or it would be made again beside the saved one on each return.
    #[test]
    fn an_area_left_returns_without_its_commands() {
        let command = paragon_assets::save::SavedCommand {
            kind: 13,
            ..Default::default()
        };
        let mut tree = SaveTree::default();
        tree.write(SavedArea {
            tag: "TST100AR".into(),
            creatures: vec![SavedCreature {
                commands: vec![command.clone()],
                current_command: Some(command),
                ..Default::default()
            }],
            ..Default::default()
        });
        let entered = tree.area("tst100ar").expect("written");
        assert!(entered.creatures[0].commands.is_empty() && entered.creatures[0].current_command.is_none());
        assert!(tree.area("other").is_none());
    }

    /// An area struct whose ObjectID is -1 is ignored whole (`CCArea::Load` 0x0068B1B0, 0x0068B350 `CMP EAX,-0x1` /
    /// 0x0068B353 `JZ 0x0068b377`): the area is built from its .are.
    #[test]
    fn an_area_struct_of_no_id_is_not_taken() {
        let area = |tag: &str, id| paragon_assets::save::SavedArea {
            tag: tag.into(),
            id,
            ..Default::default()
        };
        let save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            vec![area("unused", u32::MAX), area("used", 5)],
            Vec::new(),
            0,
            0,
        );
        assert!(save.area("unused").is_none() && save.area("used").is_some());
    }

    /// The add-ins' quests still file with the text gate (#317): with the player's install, its AddIns.xml and the
    /// plain copies of the add-ins (PARAGON_ADDINS), Warden's Keep's main plot (dao_prc_nrx_1) and the Stone Prisoner's
    /// (Shale's offer) are read, have a flag whose journal text is a string of the add-in's table, and setting it files
    /// the quest. Skipped without the install or the copies.
    #[test]
    fn an_addins_quest_files_with_its_tables() {
        let game = std::env::var_os("PARAGON_GAME").map_or_else(
            || std::path::PathBuf::from(crate::GOG_INSTALL),
            std::path::PathBuf::from,
        );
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
