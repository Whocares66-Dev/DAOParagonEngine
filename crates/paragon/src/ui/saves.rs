//! The save and load screens over Paragon's saves (issue #19, #20): the game's own `saveload` movie, filled as the engine's
//! `SaveLoadProxy` fills it (DAOLib dev/SAVES.md: the proxy's `SaveFileList` and `HeroList`, `SaveLoad.Mode`, `OpenSlot`,
//! `CurrentHero`, `ScreenshotPath` per entry; the messages `SetSaveLoadMode`, `SaveGame`, `LoadGame`, `DeleteSaveGame`,
//! `SelectHero`, `RefreshHeroes`; the movie's own scripts, read from its AS, say which path is read where).
//!
//! A save is one of Paragon's own (a JSON file of capture.rs in Paragon's saves folder, with a small sidecar of what the list
//! shows and the picture the player saw when the menu opened) or one of the original game's in the player's profile, which
//! can be loaded and never written, changed or deleted. A character's list holds both, newest first. The own saves are
//! slots 1 and up with kind 0 (the engine's manual); the original's carry their folder's number and a kind of 10 (manual),
//! 11 (auto) or 12 (quick), which is what the movie hands back with the slot.

use crate::conversation::dialogue::Talks;
use crate::scripting::ScriptWorld;
use bevy::prelude::*;
use paragon_core::gui_tree::{HeroEntry, SaveEntry};
use paragon_core::panels::saves::{hero_folders, kind_word, newest_first, original_folder, own_slot, stem};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What an own save's list entry shows, beside its file.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OwnMeta {
    pub name: String,
    pub hero: String,
    pub area: String,
    pub seconds: i32,
    /// When it was written, seconds since the epoch.
    pub saved_at: u64,
    pub class_id: i32,
    pub level: i32,
    /// The hero's race, gender and background, as the `.das.met` keeps them for the hero list (16805, 16804, 16806).
    #[serde(default)]
    pub race: i32,
    #[serde(default)]
    pub gender: i32,
    #[serde(default)]
    pub background: i32,
}

/// The New Save row's name, TLK 0x52172, as RefreshSaves asks it (0x006D1325).
const NEW_SAVE_NAME: u32 = 0x52172;

fn meta_path(stem: &str) -> PathBuf {
    crate::save::capture::saves_dir().join(format!("{stem}.meta.json"))
}

/// The stem of an own save's file by its name, cleaned as `capture::save_file` cleans it: the sidecar and the picture sit
/// beside the file under the same stem.
fn file_stem(name: &str) -> String {
    crate::save::capture::save_file(name)
        .file_stem()
        .map_or_else(|| name.to_owned(), |s| s.to_string_lossy().into_owned())
}

/// A save's name in the list (the record's `Name`): [`paragon_core::panels::saves::list_name`] with the kind's word from the talk
/// table.
fn list_name(talks: &Talks, kind: i32, slot: i32, save_name: &str, area: &str, fallback: &str) -> String {
    let word = kind_word(kind).and_then(|id| talks.string(id)).unwrap_or_default();
    paragon_core::panels::saves::list_name(&word, slot, save_name, area, fallback)
}

/// The picture of an own save, beside it.
pub fn picture_path(stem: &str) -> PathBuf {
    crate::save::capture::saves_dir().join(format!("{stem}.dds"))
}

/// A duration as the screens show a time played.
fn unix_of(time: std::time::SystemTime) -> u64 {
    time.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The own saves, newest first.
pub fn own_saves(install: &daolib_sys::Index, talks: &Talks) -> Vec<SaveEntry> {
    let dates = crate::ui::datetime::dates(install, talks);
    let Ok(dir) = std::fs::read_dir(crate::save::capture::saves_dir()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    // The profile's own file lives in the saves' folder when PARAGON_SAVES names it (save/profile.rs `profile_file`): it is
    // no save, and listed as one it was every character's newest, their details then blank (#506).
    let profile = crate::save::profile::profile_file();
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

/// A character's saves of the original's format: those of the player's profile, which can be loaded and never written, and
/// Paragon's own, in its saves folder (savewrite.rs), which are written and deleted as the JSON ones are. The four kinds'
/// folders the proxy lists (0x006D1160 → 0x006D0A50 for kinds 0 to 3); a profile's have a kind of 10 more than the engine's,
/// an own save the engine's, and a load name with `own:` before it.
fn original_saves(install: &daolib_sys::Index, hero: &str, talks: &Talks) -> Vec<SaveEntry> {
    let dates = crate::ui::datetime::dates(install, talks);
    let mut out = Vec::new();
    let own_root = daolib_sys::save::own_characters_dir();
    let roots = daolib_sys::save::characters_dir()
        .into_iter()
        .map(|c| (c, false))
        .chain([(own_root, true)]);
    for (characters, own) in roots {
        let Ok(dir) = std::fs::read_dir(characters.join(hero).join("Saves")) else {
            continue;
        };
        for folder in dir.filter_map(Result::ok) {
            let name = folder.file_name().to_string_lossy().into_owned();
            let Some((kind, number)) = original_folder(&name) else {
                continue;
            };
            let Some(das) = daolib_sys::save::slot_file(&folder.path()) else {
                continue;
            };
            let met = PathBuf::from(format!("{}.met", das.display()));
            // A folder with a `.das` is listed whether or not its `.met` reads: with empty metadata then, and dated by the
            // `.das`'s own write time (`GatherSaves` 0x006D0A50, `AddSaveFileInfo` called at 0x006D0F2C regardless).
            let meta = std::fs::read(&met)
                .ok()
                .and_then(|b| daolib_sys::save::Meta::parse(&b).ok())
                .unwrap_or_default();
            let modified = std::fs::metadata(&das).and_then(|m| m.modified()).map_or(0, unix_of);
            let kind = if own { kind - 10 } else { kind };
            let label = list_name(
                talks,
                if own { kind } else { kind - 10 },
                number,
                &meta.name,
                &meta.area,
                // The `.das` entry's own file name, with its extension (`GatherSaves` 0x006D0A50 hands `AddSaveFileInfo` the entry
                // the `*.das` search found, whose name is the list name's last resort, 0x006CF6ED).
                das.file_name().and_then(|f| f.to_str()).unwrap_or(&name),
            );
            out.push(SaveEntry {
                name: label,
                slot: number,
                kind,
                area: meta.area,
                time_played: dates.format_elapsed_time(i64::from(meta.seconds_played)),
                last_played: crate::ui::datetime::date_and_time(&dates, modified),
                // The `.das.met`'s fields as the proxy's readers take them (0x006CF550): its SaveName (0x006CC1D0) and
                // AreaName (0x006CC130) in the name, the time played formatted (0x006CC040), the story (0x006CC270).
                story: meta.story,
                class_id: meta.class,
                level: meta.level,
                screenshot: paragon_core::panels::saves::screenshot_path(&folder.path(), true, |p| {
                    std::fs::File::open(p).is_ok()
                })
                .display()
                .to_string(),
                load: if own {
                    format!("own:{hero}/{name}")
                } else {
                    format!("{hero}/{name}")
                },
                hero: hero.to_owned(),
                own,
                at: modified,
            });
        }
    }
    newest_first(&mut out);
    out
}

/// The player's characters: those of the profile and those the own saves are of, each with its newest save's details,
/// newest first: the engine's refresh (0x006CFB60) gathers each character folder's newest save over the four kinds
/// (0x006CEFF0, `SaveLoadProxy::FindNewestSaveOfKind` 0x006CDE50 once a kind, keeping the newer `*.das`) and inserts each record before the first one older (0x006CEA00, the key at the record's +0x58), the
/// folders in their listing's order. `for_import`: the module being played ("" before one is loaded), for the hero import's
/// list (`RefreshHeroes(1)`), which leaves out the heroes whose newest save's modules hold it
/// ([`paragon_core::panels::saves::import_leaves_out`]).
fn heroes(install: &daolib_sys::Index, talks: &Talks, for_import: Option<&str>) -> Vec<HeroEntry> {
    let overrides = for_import.and_then(|_| crate::scripting::install_data::module_overrides(install));
    let mut names: Vec<String> = Vec::new();
    let own_root = daolib_sys::save::own_characters_dir();
    for characters in daolib_sys::save::characters_dir().into_iter().chain([own_root]) {
        if let Ok(dir) = std::fs::read_dir(characters) {
            for d in dir.filter_map(Result::ok).filter(|d| d.path().is_dir()) {
                names.push(d.file_name().to_string_lossy().into_owned());
            }
        }
    }
    names.extend(
        own_saves(install, talks)
            .into_iter()
            .map(|e| paragon_core::panels::saves::hero_folder(&e.hero))
            .filter(|h| !h.is_empty()),
    );
    hero_folders(&mut names);
    let mut heroes: Vec<(u64, HeroEntry)> = Vec::new();
    for (at, hero) in names.into_iter().filter_map(|name| {
        // The newest over the four kinds, in order (0x006CF1B8 to 0x006CF230); a character with no valid save is left
        // out (0x006CF23C).
        let saves = saves_of(install, &name, true, talks);
        let mut found = None;
        for kind in 0..paragon_core::panels::saves::FOLDER_KINDS.len() as i32 {
            paragon_core::panels::saves::find_newest_save_of_kind(&mut found, kind, &saves, save_folder);
        }
        let newest = Some(found?.clone());
        let at = newest.as_ref().map_or(0, |e| e.at);
        // A table's string at the row the `.das.met` names (HeroInfo's readers: `ReadMetaRace` 0x006CC440, races' `Name`
        // 0xB22D0123 at 16805): empty where the table has no such row or cell.
        let row_name = |table: i32, row: i32, column: &str| -> String {
            install
                .worksheet_cell(table, row, column)
                .ok()
                .and_then(|c| c.number())
                .and_then(|n| talks.string(n as u32))
                .unwrap_or_default()
        };
        let meta = newest
            .as_ref()
            .and_then(|e| {
                // An own save's sidecar keeps what the original's `.das.met` does (write_meta).
                if let Some(stem) = e.load.strip_prefix("paragon:") {
                    let own: OwnMeta = serde_json::from_slice(&std::fs::read(meta_path(stem)).ok()?).ok()?;
                    // The modules the engine writes into a single-player save's metadata (core's `SaveMeta` defaults).
                    return Some(daolib_sys::save::Meta {
                        character: own.hero,
                        class: own.class_id,
                        race: own.race,
                        gender: own.gender,
                        background: own.background,
                        modules: "single player;".into(),
                        module_overrides: "SP;".into(),
                        ..Default::default()
                    });
                }
                let dir = daolib_sys::save::find_save(&e.load)?;
                let met = PathBuf::from(format!("{}.met", dir.display()));
                daolib_sys::save::Meta::parse(&std::fs::read(met).ok()?).ok()
            })
            .unwrap_or_default();
        if let Some(current) = for_import {
            let current = (!current.is_empty()).then_some(current);
            if paragon_core::panels::saves::import_leaves_out(
                &meta.modules,
                &meta.module_overrides,
                current,
                overrides.as_deref(),
            ) {
                return None;
            }
        }
        let hero = HeroEntry {
            race: row_name(5, meta.race, "Name"),
            // `ReadMetaGender` (0x006CC570): the genders' `Name` at the `.das.met`'s gender (16804), by the table's
            // getter by row ID and column hash.
            gender: paragon_core::views::read_meta_gender(
                meta.gender,
                |table, row, column| {
                    let cell = install.worksheet_cell_hashed(table, row, column).ok()?;
                    cell.number().map(|n| n as u32)
                },
                |id| talks.string(id),
            ),
            // `ReadMetaBackground` (0x006CC6A0): background_names' cell at the `.das.met`'s background (16806), in the
            // column the races' `Label` of the `.das.met`'s race (16805) names, by the tables' getters by row ID and
            // column hash.
            background: paragon_core::views::read_meta_background(
                meta.race,
                meta.background,
                |table, row, column| {
                    let cell = install.worksheet_cell_hashed(table, row, column).ok()?;
                    cell.text().map(str::to_owned)
                },
                |table, row, column| {
                    let cell = install.worksheet_cell_hashed(table, row, column).ok()?;
                    cell.number().map(|n| n as u32)
                },
                |id| talks.string(id),
            ),
            // `ReadMetaClass` (0x006CC300): the classes' `NameStrRef` at the `.das.met`'s class (16803), by the table's
            // getter by row ID and column hash.
            class: paragon_core::views::read_meta_class(
                meta.class,
                |table, row, column| {
                    let cell = install.worksheet_cell_hashed(table, row, column).ok()?;
                    cell.number().map(|n| n as u32)
                },
                |id| talks.string(id),
            ),
            class_id: newest.as_ref().map_or(0, |e| e.class_id),
            level: newest.as_ref().map_or(0, |e| e.level),
            time_played: newest.as_ref().map(|e| e.time_played.clone()).unwrap_or_default(),
            last_played: newest.as_ref().map(|e| e.last_played.clone()).unwrap_or_default(),
            location: newest.as_ref().map(|e| e.area.clone()).unwrap_or_default(),
            screenshot: newest.map(|e| e.screenshot).unwrap_or_default(),
            // `ReadMetaName` (0x006CC090): the `.das.met`'s character name, else the folder (AddHero 0x006CEEFF).
            name: paragon_core::views::read_meta_name(&meta.character, &name),
            folder: name,
        };
        Some((at, hero))
    }) {
        // Each folder's hero before the first older one (`AddHero` 0x006CEA00).
        paragon_core::panels::saves::add_hero(&mut heroes, at, hero);
    }
    heroes.into_iter().map(|(_, h)| h).collect()
}

/// A listed save's engine kind and its slot folder's name, by its load name: a profile's (`<hero>/<folder>`, its kind 10
/// more than the engine's), an own one of the original's format (`own:<hero>/<folder>`) or an own JSON one (`paragon:<stem>`).
fn save_folder(e: &SaveEntry) -> Option<(i32, &str)> {
    if let Some(stem) = e.load.strip_prefix("paragon:") {
        return Some((e.kind, stem));
    }
    let (_, folder) = e.load.rsplit_once('/')?;
    Some((if e.own { e.kind } else { e.kind - 10 }, folder))
}

/// A character's saves, own and original, newest first (`all`: of every kind, as the load screens list them; the save
/// screen lists the manual saves alone, kind 0, 0x006D1160, and of those the own ones, the only ones it can write over).
fn saves_of(install: &daolib_sys::Index, hero: &str, all: bool, talks: &Talks) -> Vec<SaveEntry> {
    let hero = paragon_core::panels::saves::hero_folder(hero);
    let mut out: Vec<SaveEntry> = own_saves(install, talks)
        .into_iter()
        .filter(|e| e.hero.is_empty() || paragon_core::panels::saves::hero_folder(&e.hero).eq_ignore_ascii_case(&hero))
        .filter(|e| all || e.kind == 0)
        .collect();
    // Paragon's own saves of the original's format are written over like the JSON ones; the profile's only listed.
    out.extend(
        original_saves(install, &hero, talks)
            .into_iter()
            .filter(|e| if e.own { all || e.kind == 0 } else { all }),
    );
    newest_first(&mut out);
    out
}

/// The creature being played as `ChooseHero` (0x006CBF10) reads it: its own name (0x006CC001) and its folder.
///
/// Left: the folder is the engine's folder name made from the name ([`paragon_core::panels::saves::hero_folder`]), not
/// the save game's own string (`g_clientExoApp` +0x14C, +0x18, read at 0x006CC032), which differs where the name was
/// taken and a number follows it (`MakeNewHeroFolderName` 0x00645A60). [`list_saves`] finds a hero's saves by that
/// cleaned name, so the saves listed are the hero's all the same.
fn party_hero(world: &ScriptWorld) -> paragon_core::views::PartyHero {
    let name = hero_raw_name(world);
    paragon_core::views::PartyHero {
        folder: paragon_core::panels::saves::hero_folder(&name),
        name,
    }
}

/// The creature's name as typed, which a save's sidecar keeps and the engine's folder name is made from.
fn hero_raw_name(world: &ScriptWorld) -> String {
    let w = &world.0;
    w.get(w.hero())
        .map(|h| h.strings.get("name").cloned().unwrap_or_else(|| h.tag.clone()))
        .unwrap_or_default()
}

/// Which character [`refresh`] chooses once the hero list is made again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choose {
    /// The one chosen before stays (the list made again after a save is deleted).
    Keep,
    /// `SaveLoadProxy::ResetForPregame` (0x006D0720), as the start menu coming up does (`GameModePregame::Enter` 0x0064CB50):
    /// the choice emptied, then the list's first hero where there is one ([`paragon_core::views::SaveView::reset_for_pregame`]).
    ResetForPregame,
}

/// The lists made again (the heroes, `RefreshHeroes(0)` 0x006CFB60, and the saves of the character chosen, 0x006D1160),
/// the character chosen as `choose` says.
pub fn refresh(
    tree: &crate::ui::gui::SharedTree,
    world: &ScriptWorld,
    install: &daolib_sys::Index,
    talks: &Talks,
    choose: Choose,
) {
    let mut t = tree.0.lock().unwrap();
    t.saves.heroes = heroes(install, talks, None); // RefreshHeroes(0), CALL 0x006D074B in ResetForPregame
    match choose {
        Choose::Keep => {}
        Choose::ResetForPregame => t.saves.reset_for_pregame(), // 0x006D077C
    }
    refresh_saves(&mut t, world, install, talks);
}

/// `SaveLoadProxy::ChooseHeroAndRefreshSaves` (0x006D15D0) on the tree: the rule is
/// [`paragon_core::views::SaveView::choose_hero_and_refresh_saves`], given here the party's hero and the saves' listing
/// from the install ([`list_saves`], `RefreshSaves` 0x006D1160). The hero list is the one last made (no `RefreshHeroes`).
/// `LoadGameMessage` (0x006D1E60) and `GameModeDead::Enter` (the call at 0x0076E239) come here; SetMode (0x006D1A50)
/// makes the same two calls itself (0x006D1A8A, 0x006D1A91), not this function.
pub fn choose_hero_and_refresh_saves(
    tree: &crate::ui::gui::SharedTree,
    world: &ScriptWorld,
    install: &daolib_sys::Index,
    talks: &Talks,
) {
    let mut t = tree.0.lock().unwrap();
    let t = &mut *t;
    // The party and its hero object exist (0x006CBFD9, 0x006CBFF2): its folder name is chosen over the list's first.
    let playing = t.front_end != 0 && world.0.get(world.0.hero()).is_some();
    let class_id = hero_class_id(t);
    t.saves
        .choose_hero_and_refresh_saves(playing.then(|| party_hero(world)), |saves| {
            list_saves(saves, class_id, world.0.play_time(), install, talks); // RefreshSaves 0x006D1160
        });
}

/// `SaveLoadProxy::RefreshSaves` (0x006D1160) on the tree: the chosen hero's saves listed again, the New Save entry's class
/// the party hero's.
fn refresh_saves(
    t: &mut paragon_core::gui_tree::Tree,
    world: &ScriptWorld,
    install: &daolib_sys::Index,
    talks: &Talks,
) {
    let class_id = hero_class_id(t);
    list_saves(&mut t.saves, class_id, world.0.play_time(), install, talks);
}

/// The party hero's class, which the New Save entry takes (0 where the hero is not a member).
fn hero_class_id(t: &paragon_core::gui_tree::Tree) -> i32 {
    t.members
        .iter()
        .find(|m| m.id == t.hero)
        .and_then(|m| m.attributes.get(&paragon_core::CURRENT_CLASS))
        .map_or(0, |a| a.1 as i32)
}

/// `SaveLoadProxy::HandleMessage_RefreshHeroesMessage` (0x006D0890): the hero list made again, every character's
/// (`RefreshHeroes(0)` 0x006CFB60, [`heroes`] with no module), and no more: `ClearHeroList` (0x006CE9D0) empties the list
/// alone, so the hero chosen and the saves' list stay as they were (no `RefreshSaves` 0x006D1160). The message is handled
/// (`MOV AL, 1` at 0x006D0897).
fn handle_message_refresh_heroes_message(
    tree: &crate::ui::gui::SharedTree,
    install: &daolib_sys::Index,
    talks: &Talks,
) -> bool {
    let heroes = heroes(install, talks, None);
    heroes_refreshed(&mut tree.0.lock().unwrap(), heroes)
}

/// The tree after 0x006D0890's `RefreshHeroes(0)`: the hero list emptied (`ClearHeroList` 0x006CE9D0) and made of
/// `heroes` alone; nothing else touched. True: the message is handled (`MOV AL, 1` at 0x006D0897).
fn heroes_refreshed(t: &mut paragon_core::gui_tree::Tree, heroes: Vec<HeroEntry>) -> bool {
    t.saves.heroes = heroes;
    true
}

/// `SaveLoadProxy::HandleMessage_RefreshHeroesForImportMessage` (0x006D08A0): the hero list made again for the import
/// (`RefreshHeroes(1)` 0x006CFB60, [`heroes`] with the module being played), and, the list left with no hero, the creation
/// screen's ImportEnabled set to 0 ([`paragon_core::panels::saves::import_enabled_after_refresh`]; the screen's attribute is
/// the tree's `chargen_import` once the screen is open). The saves' list is not made again.
fn handle_message_refresh_heroes_for_import_message(
    tree: &crate::ui::gui::SharedTree,
    world: &ScriptWorld,
    install: &daolib_sys::Index,
    talks: &Talks,
) {
    let heroes = heroes(install, talks, Some(&world.0.module_name));
    heroes_for_import(&mut tree.0.lock().unwrap(), heroes);
}

/// The tree after 0x006D08A0's `RefreshHeroes(1)`: the hero list replaced by `heroes`, ImportEnabled set to 0 where it is
/// empty; the hero chosen and the saves' list left as they were.
fn heroes_for_import(t: &mut paragon_core::gui_tree::Tree, heroes: Vec<HeroEntry>) {
    t.chargen_import = paragon_core::panels::saves::import_enabled_after_refresh(t.chargen_import, heroes.len());
    t.saves.heroes = heroes;
}

/// The current hero's saves listed again (`SaveLoadProxy::RefreshSaves` 0x006D1160): the rule is
/// [`paragon_core::views::SaveView::refresh_saves`], given here the listing from the install (`GatherSaves` 0x006D0A50,
/// [`saves_of`]) and the "New Save" entry, its class and time played the hero's.
pub(crate) fn list_saves(
    saves: &mut paragon_core::gui_tree::SaveView,
    class_id: i32,
    play_time: f64,
    install: &daolib_sys::Index,
    talks: &Talks,
) {
    let mode = saves.mode;
    saves.refresh_saves(
        |hero, all| {
            let mut files = saves_of(install, hero, all, talks);
            // The story text is read in the load mode alone (0x006CF8FF).
            if !paragon_core::panels::saves::story_listed(mode) {
                for e in &mut files {
                    e.story.clear();
                }
            }
            // The next free manual slot (kind 0's gather, 0x006D1217) of those a new save can take, Paragon's own.
            let used: Vec<i32> = files.iter().filter(|e| e.own && e.kind == 0).map(|e| e.slot).collect();
            let end = paragon_core::panels::saves::MANUAL_SLOT_END as i32;
            let open_slot = (1..end).find(|n| !used.contains(n)).unwrap_or(0);
            (files, open_slot)
        },
        |hero| SaveEntry {
            name: talks.string(NEW_SAVE_NAME).unwrap_or_else(|| "New Save".into()),
            slot: -1,
            class_id,
            time_played: crate::ui::datetime::dates(install, talks).format_elapsed_time(play_time as i64),
            hero: hero.to_owned(),
            own: true,
            ..Default::default()
        },
    );
}

/// What a save or a load is asked to do; the exclusive system takes it, for both need the whole world.
#[derive(Resource, Default)]
pub struct SaveJob {
    load: Option<String>,
    /// The character, slot and kind the load is of, where the message gave them (`LoadGameFromSlot`'s arguments).
    load_as: Option<(String, i32, i32)>,
    save: Option<(i32, String)>,
    /// An own save's stem.
    delete: Option<String>,
    /// An own save of the original's format, by its load name (`own:<hero>/<slot>`).
    delete_das: Option<String>,
    /// The "Click" a `LoadGameMessage` plays (0x006D1E60), once the gate let it through.
    click: bool,
}

/// The save screens' messages. True where it was one.
/// `SaveLoad.SetSaveLoadMode` is the handler 0x006D1C40, which calls SetMode.
pub fn message(
    message: &str,
    tree: &crate::ui::gui::SharedTree,
    world: &ScriptWorld,
    install: &daolib_sys::Index,
    talks: &Talks,
    job: &mut SaveJob,
) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let n: Vec<i32> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
    match name {
        // 1 saves, 2 loads (the load screen keeps a character chosen; a save is of the one played).
        // `SaveLoadProxy::HandleMessage_SetSaveLoadModeMessage` 0x006D1C40 sets the mode (SetMode).
        "SaveLoad.SetSaveLoadMode" => {
            let mode = n.first().copied().unwrap_or(0);
            // SetMode (0x006D1A50, `SaveView::set_mode`): modes 1 and 2 choose the hero and list again, mode 0 empties
            // the list, another does nothing.
            let mut t = tree.0.lock().unwrap();
            let t = &mut *t;
            // The party and its hero object exist (0x006CBFD9, 0x006CBFF2): ChooseHero takes its folder name.
            let playing = t.front_end != 0 && world.0.get(world.0.hero()).is_some();
            let class_id = hero_class_id(t);
            t.saves.set_mode(mode, playing.then(|| party_hero(world)), |saves| {
                list_saves(saves, class_id, world.0.play_time(), install, talks); // RefreshSaves 0x006D1160
            });
        }
        "SaveLoad.RefreshHeroes" => {
            handle_message_refresh_heroes_message(tree, install, talks);
        }
        "SaveLoad.RefreshHeroesForImport" => {
            handle_message_refresh_heroes_for_import_message(tree, world, install, talks)
        }
        // The Saving scene's frame 12 (savescreen.gfx): the proxy's wait starts again (0x006CB370; saving.rs).
        "SaveLoad.SaveKeyFrame" => tree.0.lock().unwrap().saving_key_frame = true,
        // 0x006D1790: the hero chosen, then its saves listed again (the hero list is not made again).
        "SaveLoad.SelectHero" => {
            tree.0
                .lock()
                .unwrap()
                .handle_message_select_hero_message(message, |t| refresh_saves(t, world, install, talks));
        }
        // `<slot> <kind>`: the save the entry stands for, as `HandleMessage_LoadGameMessage` (0x006D1E60) takes it: nothing
        // while the controller's gate is shut or outside the kind's slots, the click otherwise, the hero chosen again unless
        // the mode is the load screen's, and kind 2 with slot -1 the proxy's Resume.
        // The quickload key (keymap.rs's QuickLoad, F9) sends `LoadGameMessage -1 2` to the same handler (0x006D1E60): behind the
        // gate and with the click like any load, and kind 2 with slot -1 is the proxy's Resume (0x006D1EF6 not taken, the call
        // to `HandleMessage_ResumeGameMessage` 0x006D15E0), the latest save, not the quicksave slot.
        "SaveLoad.LoadGame" | "LoadGameMessage" => {
            let (slot, kind) = (n.first().copied().unwrap_or(-1), n.get(1).copied().unwrap_or(0));
            let mode = tree.0.lock().unwrap().saves.mode;
            let ask = paragon_core::screens::load_game_message(&world.0, mode, slot, kind);
            job.click |= ask.click;
            if ask.choose_hero {
                choose_hero_and_refresh_saves(tree, world, install, talks);
            }
            match ask.ask {
                paragon_core::screens::LoadGameAsk::Nothing => return true,
                paragon_core::screens::LoadGameAsk::Resume => {
                    return self::message("SaveLoad.ResumeGame", tree, world, install, talks, job);
                }
                paragon_core::screens::LoadGameAsk::Slot(..) => {}
            }
            let load = tree
                .0
                .lock()
                .unwrap()
                .saves
                .files
                .iter()
                .find(|e| e.slot == slot && e.kind == kind)
                .map(|e| (e.load.clone(), e.hero.clone()));
            match load {
                Some((l, hero)) => {
                    job.load = Some(l);
                    job.load_as = Some((hero, slot, kind));
                }
                None => warn!("save screen: no save at slot {slot} kind {kind}"),
            }
        }
        // `<slot>`: -1 a new one; the name is what the movie wrote to `SaveLoad.SaveName`.
        "SaveLoad.SaveGame" => {
            let slot = n.first().copied().unwrap_or(-1);
            let (open, text) = {
                let t = tree.0.lock().unwrap();
                (
                    t.saves.open_slot,
                    t.written.get("SaveLoad.SaveName").cloned().unwrap_or_default(),
                )
            };
            let slot = if slot < 0 { open } else { slot };
            if slot <= 0 {
                warn!("save screen: no free slot");
            } else {
                job.save = Some((slot, text));
            }
        }
        "SaveLoad.DeleteSaveGame" => {
            let (slot, kind) = (n.first().copied().unwrap_or(-1), n.get(1).copied().unwrap_or(0));
            let own = tree
                .0
                .lock()
                .unwrap()
                .saves
                .files
                .iter()
                .find(|e| e.own && e.slot == slot && e.kind == kind && slot > 0)
                .map(|e| e.load.clone());
            if let Some(load) = own {
                match load.strip_prefix("paragon:") {
                    Some(stem) => job.delete = Some(stem.to_owned()),
                    None => job.delete_das = Some(load),
                }
            } else {
                warn!("save screen: the original game's saves are not deleted (slot {slot} kind {kind})");
            }
        }
        "SaveLoad.DeleteHero" => warn!("save screen: the profile's characters are not deleted"),
        // The start menu's Resume and the death screen's Load last save (ResumeGame, 0x006D15E0; DAOLib SAVES.md:247): the
        // rule is `paragon_core::screens::handle_message_resume_game_message`, given here the party's hero, the install's
        // listing of the chosen hero's saves (`RefreshSaves` 0x006D1160), the last game played and the file test.
        "SaveLoad.ResumeGame" => {
            let mut t = tree.0.lock().unwrap();
            let t = &mut *t;
            // The party and its hero object exist (0x006CBFD9, 0x006CBFF2): ChooseHero takes its folder name.
            let playing = t.front_end != 0 && world.0.get(world.0.hero()).is_some();
            let class_id = hero_class_id(t);
            let load = paragon_core::screens::handle_message_resume_game_message(
                &world.0,
                &mut t.saves,
                playing.then(|| party_hero(world)),
                |saves| list_saves(saves, class_id, world.0.play_time(), install, talks), // RefreshSaves 0x006D1160
                last_played,
                loadable, // CanOpenForRead 0x006CB910
            );
            match load {
                Some(load) => {
                    info!("resume: {load}");
                    job.load = Some(load); // LoadGameFromFile, CALL 0x005DA7B0 at 0x006D1679
                }
                None => warn!("resume: nothing to load"),
            }
        }
        _ => return false,
    }
    true
}

/// The last game played: Paragon's own, else the game's LastPlayedGame (a savegame.das path,
/// `...\Characters\<character>\Saves\<slot>\savegame.das`) as a load name.
fn last_played() -> Option<String> {
    if let Ok(own) = std::fs::read_to_string(crate::save::capture::last_played_file())
        && !own.trim().is_empty()
    {
        return Some(own.trim().to_owned());
    }
    let path = PathBuf::from(crate::ui::options::game_value("GameOptions.LastPlayedGame")?);
    let slot = path.parent()?;
    let character = slot.parent()?.parent()?;
    Some(format!(
        "{}/{}",
        character.file_name()?.to_string_lossy(),
        slot.file_name()?.to_string_lossy()
    ))
}

/// `SaveLoadProxy::CanOpenForRead` (0x006CB910): whether the file opens for reading, as `ECFileAccess::FileAccess` opens it
/// (GENERIC_READ 0x80000000, OPEN_EXISTING 3: the handle is not -1), then closes it. A file that is there but cannot be
/// opened fails it, as does one another handle holds for writing: read access shares reading only (0x004C926B). An empty
/// path fails (0x004C91DA), as the open of one does.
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

/// Whether a load name's save can be opened (`FindResumePath` 0x006CC8C0 tests the remembered path, and the list's head
/// when that fails, with `CanOpenForRead` 0x006CB910: the file's existence is not enough).
fn loadable(load: &str) -> bool {
    match load.strip_prefix("paragon:") {
        Some(name) => can_open_for_read(&crate::save::capture::save_file(name)),
        None => daolib_sys::save::find_save(load).is_some_and(|p| can_open_for_read(&p)),
    }
}

/// A save or load asked for, done. A load lets the screens go and loads (`savegame::load_game`); a save lets the screens go
/// and is asked of the loading mode (saving.rs), which writes Paragon's own (capture.rs) with its sidecar and the picture
/// taken when the menu opened. The load is `LoadGameFromSlot` (0x005DA500), which the LoadGameMessage's handler
/// (`SaveLoadProxy::HandleMessage_LoadGameMessage` 0x006D1E60) calls at 0x006D1FCE with the hero's save folder, the slot and
/// the kind the message gave (what `load_as` holds); the load's own unload of the module (`GameModeLoading::UpdateGameLoad`
/// 0x006C76F0 calls `UnloadModule` at 0x006C78CB) is the world made again in `load_opened`.
pub fn run_jobs(world: &mut World) {
    let back = std::mem::take(
        &mut world
            .resource::<crate::ui::gui::SharedTree>()
            .0
            .lock()
            .unwrap()
            .to_start_menu,
    );
    if back {
        close_screens(world);
        match crate::save::savegame::start_over(world) {
            Ok(()) => {
                let mut t = world.resource::<crate::ui::gui::SharedTree>().0.lock().unwrap();
                t.front_end = 0;
                t.saves.hero.clear();
                t.saves.hero_name = None;
                info!("front end: back to the start menu");
            }
            Err(e) => error!("{e}"),
        }
        if world.contains_resource::<crate::ui::stage::Stage>() {
            let stage = crate::ui::stage::Stage::from_world(world);
            world.insert_resource(stage);
        }
    }
    let job = std::mem::take(&mut *world.resource_mut::<SaveJob>());
    if job.click
        && let Some(sounds) = world.get_resource::<crate::audio::gamesound::InterfaceSounds>()
    {
        // PlayGUISound(0x45, "Click"), 0x006D1E60.
        sounds.push(0x45, "Click");
    }
    if let Some(s) = job.delete {
        for path in [crate::save::capture::save_file(&s), meta_path(&s), picture_path(&s)] {
            let _ = std::fs::remove_file(path);
        }
        refresh_world(world);
    }
    if let Some(load) = job.delete_das {
        delete_own_slot(&load);
        refresh_world(world);
    }
    if let Some((slot, text)) = job.save {
        // A save with no name of its own lists as its area (`list_name`). The handler's own refusals (saving off in GM_DEAD)
        // are made as it is written.
        close_screens(world);
        crate::save::saving::ask(
            world,
            crate::save::saving::SaveAsk {
                kind: 0,
                file: stem(slot),
                name: text,
            },
        );
    }
    if let Some(name) = job.load {
        close_screens(world);
        // `LoadGameFromSlot` (0x005DA500): a save that cannot be read shows the box (strref 0x5B697) and nothing is loaded; a
        // module that fails to load resets the record as well, and a success records the character, slot and kind.
        let outcome = match crate::save::savegame::open(&name) {
            Ok(save) => crate::save::savegame::load_opened(world, &name, save)
                .map_err(|e| (paragon_core::SlotLoad::ModuleFailed, e)),
            Err(e) => Err((paragon_core::SlotLoad::Unreadable, e)),
        };
        let loaded = outcome.map_err(|(failure, e)| {
            let interface = &mut world.resource_mut::<ScriptWorld>().0.interface;
            interface.load_game_from_slot(failure);
            e
        });
        if let (Ok(_), Some((character, slot, kind))) = (&loaded, job.load_as) {
            world
                .resource_mut::<ScriptWorld>()
                .0
                .interface
                .load_game_from_slot(paragon_core::SlotLoad::Loaded { character, slot, kind });
        }
        match loaded {
            Ok(area) => {
                into_game(world);
                // The proxy's mode goes to 0 once the slot was loaded (SetMode(0), 0x006D1E60).
                world
                    .resource::<crate::ui::gui::SharedTree>()
                    .0
                    .lock()
                    .unwrap()
                    .saves
                    .mode = 0;
                info!("loaded {name} at {area}");
            }
            Err(e) => error!("save screen: loading {name}: {e}"),
        }
    }
}

/// An own save of the original's format deleted: its slot's folder, with its `.das.met` and picture, and only ever one inside
/// Paragon's own characters folder.
fn delete_own_slot(load: &str) {
    let Some(folder) = daolib_sys::save::find_save(load).and_then(|das| das.parent().map(std::path::Path::to_path_buf))
    else {
        return;
    };
    if folder.starts_with(daolib_sys::save::own_characters_dir())
        && let Err(e) = std::fs::remove_dir_all(&folder)
    {
        warn!("save screen: {}: {e}", folder.display());
    }
}

/// An own save's sidecar written, for the save named `name` (the file's stem as `capture::save_file` makes it): what the
/// load list shows of it, as the engine's `.das.met` holds it (0x00648110: the character 16807, the save's name 16808, the
/// area 16800, the time played, the level and the class; the race 16805 by `GetRacialType`, the gender 16804 by the
/// appearance's, the background 16806 by property 37, 0x0071AFB0), the area's name being the one the screens show.
pub fn write_meta(world: &World, name: &str, save_name: String) {
    let Some(script) = world.get_resource::<ScriptWorld>() else {
        return;
    };
    let w = &script.0;
    let h = w.hero();
    let area = world
        .get_resource::<crate::ui::gui::SharedTree>()
        .map(|t| t.0.lock().unwrap().area.clone())
        .unwrap_or_default();
    let meta = OwnMeta {
        name: save_name,
        hero: hero_raw_name(script),
        area,
        seconds: w.play_time() as i32,
        saved_at: unix_of(std::time::SystemTime::now()),
        class_id: paragon_core::property(w, h, 27, 1) as i32,
        level: paragon_core::property(w, h, 15, 1) as i32,
        race: w.get(h).and_then(|o| o.state.get("race").copied()).unwrap_or(0),
        gender: w.get(h).and_then(|o| o.state.get("gender").copied()).unwrap_or(0),
        background: paragon_core::property(w, h, 37, 1) as i32,
    };
    if let Ok(json) = serde_json::to_vec(&meta) {
        let _ = std::fs::write(meta_path(&file_stem(name)), json);
    }
}

/// The world's picture without the interface, put into `into` when it comes (a save's, saving.rs: [`crate::ui::picture`]).
pub fn shot_into(world: &mut World, into: std::sync::Arc<std::sync::Mutex<Option<Vec<u8>>>>) {
    if let Some(picture) = world.get_resource::<crate::ui::picture::Picture>() {
        picture.ask(into);
    }
}

/// The picture of an own save named `name`, written beside it after the save (the engine asks for the slot's `screen.dds`
/// right after `SaveGame::Write`, DAOLib dev/SAVES.md "A quicksave"): the old one removed, the new one written where there
/// is one.
pub fn write_picture(name: &str, picture: Option<Vec<u8>>) {
    write_picture_to(&picture_path(&file_stem(name)), picture);
}

/// A save's picture put at `path`: the old one removed, the new one written where there is one.
pub fn write_picture_to(path: &std::path::Path, picture: Option<Vec<u8>>) {
    let _ = std::fs::remove_file(path);
    if let Some(dds) = picture {
        let _ = std::fs::write(path, dds);
    }
}

fn refresh_world(world: &mut World) {
    let tree = world.resource::<crate::ui::gui::SharedTree>().clone();
    let install = world.resource::<crate::world::level::Install>().0.clone();
    let talks = world.resource::<Talks>().clone();
    refresh(&tree, world.resource::<ScriptWorld>(), &install, &talks, Choose::Keep); // DeleteSaveGame's CALL 0x006D174B
}

/// A game loaded, by the load screen, the death screen's Load last save or the remote control (#159): every screen let go
/// and the front end the game's, from the start menu too.
pub fn into_game(world: &mut World) {
    close_screens(world);
    // Without the interface (PARAGON_GUI=off) there are no screens.
    if let Some(tree) = world.get_resource::<crate::ui::gui::SharedTree>() {
        tree.0.lock().unwrap().front_end = 2;
    }
}

/// Every screen let go (a save or a load has begun: the game goes on without them), with what the screens held of the world
/// they were over: the loot panel's container, the store, the party picker, the Chanter's board.
/// The save and load screen's close (GUISaveLoad::Close 0x0072DFB0): SaveLoadProxy::SetMode(0), which sets the mode to 0
/// and the open slot to -1 and empties the save list ([`paragon_core::views::SaveView::gui_save_load_close`]). The proxy
/// the exe reaches through its global (0x0072DFB5) is the tree's `saves`.
pub(crate) fn save_load_close(cx: &mut crate::ui::gui::Cx) {
    cx.tree.0.lock().unwrap().saves.gui_save_load_close();
}

/// The inventory's close (GUIInventory::Close 0x007317B9-0x0073189E; #351's gui-28, reconciled): each active member whose
/// main hand is empty and whose off hand holds anything but a shield gets it moved to the main hand. The loot panel is
/// the same scene, so its close does it too. Then [`inventory_let_go`].
pub(crate) fn inventory_close(cx: &mut crate::ui::gui::Cx) {
    crate::scripting::with_functions(cx.world, cx.install, cx.cache, Some(cx.talks), |f| {
        paragon_core::move_lone_off_hands(f)
    });
    inventory_let_go(&mut cx.tree.0.lock().unwrap(), &mut cx.world.0);
}

/// The end of the inventory's close (`GUIInventory::Close` 0x007318A4-0x007318ED): the screen's tab goes back to 0 (+0x1F4,
/// the tab `SetItemListFilterMessage` 0x00731B10 keeps, zeroed at 0x007318C1) and the `Container` token is cleared
/// (`TokenManager::ClearObject` at 0x007318ED): no container is shown any more.
pub(crate) fn inventory_let_go(t: &mut paragon_core::gui_tree::Tree, world: &mut paragon_core::World) {
    t.category = 0;
    world.interface.open_container = None;
}

fn close_screens(world: &mut World) {
    let Some(tree) = world.get_resource::<crate::ui::gui::SharedTree>() else {
        return;
    };
    tree.0.lock().unwrap().close_screens();
}

/// An uncompressed 32-bit DDS of a picture, 320 wide (the size the screens show it at is about that).
pub(crate) fn dds_of(image: &Image) -> Option<Vec<u8>> {
    let rgba = image.clone().try_into_dynamic().ok()?.to_rgba8();
    let (sw, sh) = (rgba.width() as usize, rgba.height() as usize);
    if sw == 0 || sh == 0 {
        return None;
    }
    let (w, h) = (320usize, (320 * sh / sw).max(1));
    let src = rgba.as_raw();
    let mut out = Vec::with_capacity(128 + w * h * 4);
    out.extend_from_slice(b"DDS ");
    let mut header = [0u32; 31];
    header[0] = 124;
    header[1] = 0x1007 | 0x8;
    header[2] = h as u32;
    header[3] = w as u32;
    header[4] = (w * 4) as u32;
    // The pixel format (offset 76): 32 bits, red 0x00FF0000, green 0xFF00, blue 0xFF, alpha 0xFF000000.
    header[18] = 32;
    header[19] = 0x41;
    header[21] = 32;
    header[22] = 0x00FF_0000;
    header[23] = 0x0000_FF00;
    header[24] = 0x0000_00FF;
    header[25] = 0xFF00_0000;
    header[26] = 0x1000;
    for v in header {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for y in 0..h {
        for x in 0..w {
            let o = ((y * sh / h) * sw + x * sw / w) * 4;
            out.extend_from_slice(&[src[o + 2], src[o + 1], src[o], 255]);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The list's name as 0x006CF550 makes it: no word for a manual save, which shows its own name, else its area, else
    /// the fallback; a kind's word would come before ` (<slot>) - ` (here the talk tables are empty, so none).
    #[test]
    fn list_names_as_the_proxy_makes_them() {
        let talks = Talks::default();
        assert_eq!(
            list_name(&talks, 0, 3, "Before the tower", "The Fade", "slot_3"),
            "Before the tower"
        );
        assert_eq!(list_name(&talks, 0, 3, "", "The Fade", "slot_3"), "The Fade");
        assert_eq!(list_name(&talks, 0, 3, "", "", "slot_3"), "slot_3");
        assert_eq!(list_name(&talks, 1, 2, "", "The Fade", "x"), "The Fade");
    }

    /// `HandleMessage_RefreshHeroesForImportMessage` 0x006D08A0 does no more than `RefreshHeroes(1)` (0x006D08A6) and the
    /// one ImportEnabled call: the hero list is replaced, the hero chosen and the saves' list stay as they were.
    #[test]
    fn refresh_for_import_changes_nothing_but_the_hero_list_and_import() {
        let mut tree = paragon_core::gui_tree::Tree {
            chargen_import: true,
            ..Default::default()
        };
        tree.saves.mode = 2;
        tree.saves.hero = "Lyna".into();
        tree.saves.files.push(SaveEntry::default());
        tree.saves.heroes.push(HeroEntry {
            name: "Lyna".into(),
            ..Default::default()
        });
        let leliana = HeroEntry {
            name: "Leliana".into(),
            ..Default::default()
        };
        heroes_for_import(&mut tree, vec![leliana]);
        assert_eq!(
            tree.saves.heroes.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(),
            ["Leliana"]
        );
        assert!(tree.chargen_import);
        assert_eq!(tree.saves.hero, "Lyna");
        assert_eq!(tree.saves.files.len(), 1);
        assert_eq!(tree.saves.mode, 2);
        heroes_for_import(&mut tree, Vec::new());
        assert!(tree.saves.heroes.is_empty());
        assert!(!tree.chargen_import);
        assert_eq!(tree.saves.hero, "Lyna");
        assert_eq!(tree.saves.files.len(), 1);
    }

    /// A tree with a hero chosen, its saves listed and two heroes in the list.
    fn listed_tree() -> paragon_core::gui_tree::Tree {
        let mut tree = paragon_core::gui_tree::Tree::default();
        tree.saves.mode = 2;
        tree.saves.hero = "Lyna".into();
        tree.saves.files.push(SaveEntry {
            name: "Before the tower".into(),
            ..Default::default()
        });
        for name in ["Lyna", "Aedan"] {
            tree.saves.heroes.push(HeroEntry {
                name: name.into(),
                folder: name.into(),
                ..Default::default()
            });
        }
        tree
    }

    fn hero(name: &str) -> HeroEntry {
        HeroEntry {
            name: name.into(),
            folder: name.into(),
            ..Default::default()
        }
    }

    /// 0x006D0890 → `RefreshHeroes(0)`: `ClearHeroList` (0x006CE9D0) empties the list before it is made again, so it holds
    /// the characters found now alone, in the order made; a character no longer found is gone.
    #[test]
    fn refresh_heroes_replaces_the_whole_hero_list() {
        let mut tree = listed_tree();
        heroes_refreshed(&mut tree, vec![hero("Leliana"), hero("Lyna")]);
        assert_eq!(
            tree.saves.heroes.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(),
            ["Leliana", "Lyna"]
        );
        heroes_refreshed(&mut tree, Vec::new());
        assert!(tree.saves.heroes.is_empty());
    }

    /// 0x006D0890 writes nothing but the hero list: the hero chosen stays, even where it is no longer in the list.
    #[test]
    fn refresh_heroes_keeps_the_hero_chosen() {
        let mut tree = listed_tree();
        heroes_refreshed(&mut tree, vec![hero("Aedan")]);
        assert_eq!(tree.saves.hero, "Lyna");
        assert_eq!(tree.saves.mode, 2);
    }

    /// 0x006D0890 calls no `RefreshSaves` (0x006D1160): the saves' list stays as it was listed.
    #[test]
    fn refresh_heroes_leaves_the_saves_list_alone() {
        let mut tree = listed_tree();
        heroes_refreshed(&mut tree, vec![hero("Lyna")]);
        assert_eq!(
            tree.saves.files.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["Before the tower"]
        );
    }

    /// 0x006D0890 answers the message handled (`MOV AL, 1` at 0x006D0897), whether or not a hero is found.
    #[test]
    fn refresh_heroes_is_handled() {
        let mut tree = listed_tree();
        assert!(heroes_refreshed(&mut tree, Vec::new()));
        assert!(heroes_refreshed(&mut tree, vec![hero("Lyna")]));
    }

    /// `RefreshSaves` 0x006D1160: New Save's class is the party hero's (`GetClass` 0x006D13AE into +0xA8) where the hero
    /// creature is found (0x006D139F), else the 0 the entry is made with.
    #[test]
    fn refresh_saves_new_save_class_is_the_party_heros() {
        let mut tree = paragon_core::gui_tree::Tree {
            hero: 5,
            ..Default::default()
        };
        assert_eq!(hero_class_id(&tree), 0);
        let mut member = paragon_core::views::Member {
            id: 5,
            ..Default::default()
        };
        member.attributes.insert(paragon_core::CURRENT_CLASS, (2.0, 2.0));
        tree.members.push(member);
        assert_eq!(hero_class_id(&tree), 2);
        tree.hero = 6;
        assert_eq!(hero_class_id(&tree), 0);
    }

    /// `GUIInventory::Close` zeroes the screen's tab (+0x1F4, 0x007318C1).
    #[test]
    fn closing_the_inventory_puts_its_tab_back_to_the_first() {
        let mut tree = paragon_core::gui_tree::Tree::default();
        let mut world = paragon_core::World::default();
        tree.category = 3;
        inventory_let_go(&mut tree, &mut world);
        assert_eq!(tree.category, 0);
    }

    /// `GUIInventory::Close` clears the `Container` token (`ClearObject` at 0x007318ED): the container shown is let go.
    #[test]
    fn closing_the_inventory_lets_its_container_go() {
        let mut tree = paragon_core::gui_tree::Tree::default();
        let mut world = paragon_core::World::default();
        let chest = world.add(
            paragon_core::ObjectType::Placeable,
            "chest",
            "chest",
            world.module(),
            paragon_core::math::Vec3::ZERO,
        );
        world.interface.open_container = Some(chest);
        inventory_let_go(&mut tree, &mut world);
        assert_eq!(world.interface.open_container, None);
        assert!(world.get(chest).is_some(), "the container itself stays");
    }

    /// A folder of the test's own under the temp dir, made empty.
    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("paragon-can-open-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// `CanOpenForRead` 0x006CB910: a file that is there opens for reading (the handle is not -1, 0x006CB931).
    #[test]
    fn a_file_that_is_there_can_be_opened_for_read() {
        let dir = scratch("there");
        let file = dir.join("savegame.das");
        std::fs::write(&file, b"x").unwrap();
        assert!(can_open_for_read(&file));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// OPEN_EXISTING (3): a path naming nothing fails, and nothing is made there.
    #[test]
    fn a_missing_file_fails_and_is_not_created() {
        let dir = scratch("missing");
        let file = dir.join("savegame.das");
        assert!(!can_open_for_read(&file));
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An empty path leaves the handle -1 (0x004C91DA): it fails.
    #[test]
    fn an_empty_path_fails() {
        assert!(!can_open_for_read(std::path::Path::new("")));
    }

    /// The read shares reading only (FILE_SHARE_READ, 0x004C926B): a file held open for writing elsewhere fails.
    #[cfg(windows)]
    #[test]
    fn a_file_held_for_writing_fails() {
        let dir = scratch("held");
        let file = dir.join("savegame.das");
        std::fs::write(&file, b"x").unwrap();
        let writer = std::fs::OpenOptions::new().write(true).open(&file).unwrap();
        assert!(!can_open_for_read(&file));
        drop(writer);
        assert!(can_open_for_read(&file));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The handle is closed before the return (~FileAccess at 0x006CB93D): the file can be written over and deleted after.
    #[test]
    fn the_test_leaves_the_file_free() {
        let dir = scratch("free");
        let file = dir.join("savegame.das");
        std::fs::write(&file, b"x").unwrap();
        assert!(can_open_for_read(&file));
        std::fs::write(&file, b"y").unwrap();
        std::fs::remove_file(&file).unwrap();
        assert!(!can_open_for_read(&file));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
