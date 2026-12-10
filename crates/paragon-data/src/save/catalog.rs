//! Save and character listings from the original profile and Paragon's save slots.
use crate::tables::Tables;
use crate::talk_tables::Talks;
use paragon_core::game::abilities::gate::CURRENT_CLASS;
use paragon_core::gui::panels::saves::{hero_folders, kind_word, newest_first, original_folder, own_slot};
use paragon_core::gui::tree::{HeroEntry, SaveEntry};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const NEW_SAVE_NAME: u32 = 0x52172;

/// A save's name in the list (the record's `Name`): [`paragon_core::gui::panels::saves::list_name`] with the kind's
/// word from the talk table.
fn list_name(talks: &Talks, kind: i32, slot: i32, save_name: &str, area: &str, fallback: &str) -> String {
    let word = kind_word(kind).and_then(|id| talks.string(id)).unwrap_or_default();
    paragon_core::gui::panels::saves::list_name(&word, slot, save_name, area, fallback)
}

/// A character's saves of the original's format: those of the player's profile, which can be loaded and never written,
/// and Paragon's own, in its saves folder (savewrite.rs), which are written and deleted as the JSON ones are. The four
/// kinds' folders the proxy lists (0x006D1160 → 0x006D0A50 for kinds 0 to 3); a profile's have a kind of 10 more than
/// the engine's, an own save the engine's, and a load name with `own:` before it.
fn original_saves(install: &paragon_assets::Index, hero: &str, talks: &Talks) -> Vec<SaveEntry> {
    let dates = super::datetime::dates(install, talks);
    let mut out = Vec::new();
    let own_root = paragon_assets::save::own_characters_dir();
    let roots = paragon_assets::save::characters_dir()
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
            let Some(das) = paragon_assets::save::slot_file(&folder.path()) else {
                continue;
            };
            let met = PathBuf::from(format!("{}.met", das.display()));
            // A folder with a `.das` is listed whether or not its `.met` reads: with empty metadata then, and dated by
            // the `.das`'s own write time (`GatherSaves` 0x006D0A50, `AddSaveFileInfo` called at 0x006D0F2C
            // regardless).
            let meta = std::fs::read(&met)
                .ok()
                .and_then(|b| crate::savegame::meta(&b).ok())
                .unwrap_or_default();
            let modified = std::fs::metadata(&das).and_then(|m| m.modified()).map_or(0, unix_of);
            let kind = if own { kind - 10 } else { kind };
            let label = list_name(
                talks,
                if own { kind } else { kind - 10 },
                number,
                &meta.name,
                &meta.area,
                // The `.das` entry's own file name, with its extension (`GatherSaves` 0x006D0A50 hands
                // `AddSaveFileInfo` the entry the `*.das` search found, whose name is the list name's last resort,
                // 0x006CF6ED).
                das.file_name().and_then(|f| f.to_str()).unwrap_or(&name),
            );
            out.push(SaveEntry {
                name: label,
                slot: number,
                kind,
                area: meta.area,
                time_played: dates.format_elapsed_time(i64::from(meta.seconds_played)),
                last_played: super::datetime::date_and_time(&dates, modified),
                // The `.das.met`'s fields as the proxy's readers take them (0x006CF550): its SaveName (0x006CC1D0) and
                // AreaName (0x006CC130) in the name, the time played formatted (0x006CC040), the story (0x006CC270).
                story: meta.story,
                class_id: meta.class,
                level: meta.level,
                screenshot: paragon_core::gui::panels::saves::screenshot_path(&folder.path(), true, |p| {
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
/// (0x006CEFF0, `SaveLoadProxy::FindNewestSaveOfKind` 0x006CDE50 once a kind, keeping the newer `*.das`) and inserts
/// each record before the first one older (0x006CEA00, the key at the record's +0x58), the folders in their listing's
/// order. `for_import`: the module being played ("" before one is loaded), for the hero import's list
/// (`RefreshHeroes(1)`), which leaves out the heroes whose newest save's modules hold it
/// ([`paragon_core::gui::panels::saves::import_leaves_out`]).
pub fn heroes(
    install: &paragon_assets::Index,
    talks: &Talks,
    for_import: Option<&str>,
    profile: &std::path::Path,
) -> Vec<HeroEntry> {
    let overrides = for_import.and_then(|_| crate::install_data::module_overrides(install));
    let mut names: Vec<String> = Vec::new();
    let own_root = paragon_assets::save::own_characters_dir();
    for characters in paragon_assets::save::characters_dir().into_iter().chain([own_root]) {
        if let Ok(dir) = std::fs::read_dir(characters) {
            for d in dir.filter_map(Result::ok).filter(|d| d.path().is_dir()) {
                names.push(d.file_name().to_string_lossy().into_owned());
            }
        }
    }
    names.extend(
        own_saves_excluding_profile(install, talks, profile)
            .into_iter()
            .map(|e| paragon_core::gui::panels::saves::hero_folder(&e.hero))
            .filter(|h| !h.is_empty()),
    );
    hero_folders(&mut names);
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
    // The tables' getters by row ID and column hash, and the talk table, as the `ReadMeta*` readers take them.
    let strref_cell = |table: i32, row: i32, column: u32| {
        let cell = install.worksheet_cell_hashed(table, row, column).ok()?;
        cell.number().map(|n| n as u32)
    };
    let text_cell = |table: i32, row: i32, column: u32| {
        let cell = install.worksheet_cell_hashed(table, row, column).ok()?;
        cell.text().map(str::to_owned)
    };
    let string = |id: u32| talks.string(id);
    let mut heroes: Vec<(u64, HeroEntry)> = Vec::new();
    for (at, hero) in names.into_iter().filter_map(|name| {
        // The newest over the four kinds, in order (0x006CF1B8 to 0x006CF230); a character with no valid save is left
        // out (0x006CF23C).
        let saves = saves_of(install, &name, true, talks, profile);
        let mut found = None;
        for kind in 0..paragon_core::gui::panels::saves::FOLDER_KINDS.len() as i32 {
            paragon_core::gui::panels::saves::find_newest_save_of_kind(&mut found, kind, &saves, save_folder);
        }
        let newest = found?.clone();
        let meta = save_meta(&newest).unwrap_or_default();
        if let Some(current) = for_import {
            let current = (!current.is_empty()).then_some(current);
            if paragon_core::gui::panels::saves::import_leaves_out(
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
            gender: paragon_core::gui::views::read_meta_gender(meta.gender, strref_cell, string),
            // `ReadMetaBackground` (0x006CC6A0): background_names' cell at the `.das.met`'s background (16806), in the
            // column the races' `Label` of the `.das.met`'s race (16805) names, by the tables' getters by row ID and
            // column hash.
            background: paragon_core::gui::views::read_meta_background(
                meta.race,
                meta.background,
                text_cell,
                strref_cell,
                string,
            ),
            // `ReadMetaClass` (0x006CC300): the classes' `NameStrRef` at the `.das.met`'s class (16803), by the table's
            // getter by row ID and column hash.
            class: paragon_core::gui::views::read_meta_class(meta.class, strref_cell, string),
            class_id: newest.class_id,
            level: newest.level,
            time_played: newest.time_played,
            last_played: newest.last_played,
            location: newest.area,
            screenshot: newest.screenshot,
            // `ReadMetaName` (0x006CC090): the `.das.met`'s character name, else the folder (AddHero 0x006CEEFF).
            name: paragon_core::gui::views::read_meta_name(&meta.character, &name),
            folder: name,
        };
        Some((newest.at, hero))
    }) {
        // Each folder's hero before the first older one (`AddHero` 0x006CEA00).
        paragon_core::gui::panels::saves::add_hero(&mut heroes, at, hero);
    }
    heroes.into_iter().map(|(_, h)| h).collect()
}

/// The `.das.met` of a listed save, or what an own save's sidecar keeps of it (write_meta).
fn save_meta(e: &SaveEntry) -> Option<paragon_assets::save::Meta> {
    if let Some(stem) = e.load.strip_prefix("paragon:") {
        let own: OwnMeta = serde_json::from_slice(&std::fs::read(meta_path(stem)).ok()?).ok()?;
        // The modules the engine writes into a single-player save's metadata (core's `SaveMeta` defaults).
        return Some(paragon_assets::save::Meta {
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
    let dir = paragon_assets::save::find_save(&e.load)?;
    let met = PathBuf::from(format!("{}.met", dir.display()));
    crate::savegame::meta(&std::fs::read(met).ok()?).ok()
}

/// A listed save's engine kind and its slot folder's name, by its load name: a profile's (`<hero>/<folder>`, its kind
/// 10 more than the engine's), an own one of the original's format (`own:<hero>/<folder>`) or an own JSON one
/// (`paragon:<stem>`).
fn save_folder(e: &SaveEntry) -> Option<(i32, &str)> {
    if let Some(stem) = e.load.strip_prefix("paragon:") {
        return Some((e.kind, stem));
    }
    let (_, folder) = e.load.rsplit_once('/')?;
    Some((if e.own { e.kind } else { e.kind - 10 }, folder))
}

/// A character's saves, own and original, newest first (`all`: of every kind, as the load screens list them; the save
/// screen lists the manual saves alone, kind 0, 0x006D1160, and of those the own ones, the only ones it can write
/// over).
fn saves_of(
    install: &paragon_assets::Index,
    hero: &str,
    all: bool,
    talks: &Talks,
    profile: &std::path::Path,
) -> Vec<SaveEntry> {
    let hero = paragon_core::gui::panels::saves::hero_folder(hero);
    let mut out: Vec<SaveEntry> = own_saves_excluding_profile(install, talks, profile)
        .into_iter()
        .filter(|e| {
            e.hero.is_empty() || paragon_core::gui::panels::saves::hero_folder(&e.hero).eq_ignore_ascii_case(&hero)
        })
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

/// The current hero's saves listed again (`SaveLoadProxy::RefreshSaves` 0x006D1160): the rule is
/// [`paragon_core::gui::views::SaveView::refresh_saves`], given here the listing from the install (`GatherSaves`
/// 0x006D0A50, [`saves_of`]) and the "New Save" entry, its class and time played the hero's.
pub fn list_saves(
    saves: &mut paragon_core::gui::tree::SaveView,
    class_id: i32,
    play_time: f64,
    install: &paragon_assets::Index,
    talks: &Talks,
    profile: &std::path::Path,
) {
    let mode = saves.mode;
    saves.refresh_saves(
        |hero, all| {
            let mut files = saves_of(install, hero, all, talks, profile);
            // The story text is read in the load mode alone (0x006CF8FF).
            if !paragon_core::gui::panels::saves::story_listed(mode) {
                for e in &mut files {
                    e.story.clear();
                }
            }
            files
        },
        |hero| SaveEntry {
            name: talks.string(NEW_SAVE_NAME).unwrap_or_else(|| "New Save".into()),
            slot: -1,
            class_id,
            time_played: super::datetime::dates(install, talks).format_elapsed_time(play_time as i64),
            hero: hero.to_owned(),
            own: true,
            ..Default::default()
        },
    );
}

/// The last game played: Paragon's own, else the game's LastPlayedGame (a savegame.das path,
/// `...\Characters\<character>\Saves\<slot>\savegame.das`) as a load name.
pub fn last_played(original: impl FnOnce() -> Option<String>) -> Option<String> {
    if let Ok(own) = std::fs::read_to_string(super::capture::save_slots::last_played_file())
        && !own.trim().is_empty()
    {
        return Some(own.trim().to_owned());
    }
    let path = PathBuf::from(original()?);
    let slot = path.parent()?;
    let character = slot.parent()?.parent()?;
    Some(format!(
        "{}/{}",
        character.file_name()?.to_string_lossy(),
        slot.file_name()?.to_string_lossy()
    ))
}

/// Whether a load name's save can be opened (`FindResumePath` 0x006CC8C0 tests the remembered path, and the list's head
/// when that fails, with `CanOpenForRead` 0x006CB910: the file's existence is not enough).
pub fn loadable(load: &str) -> bool {
    match load.strip_prefix("paragon:") {
        Some(name) => can_open_for_read(&crate::save::capture::save_file(name)),
        None => paragon_assets::save::find_save(load).is_some_and(|p| can_open_for_read(&p)),
    }
}
pub fn own_saves_excluding_profile(
    install: &paragon_assets::Index,
    talks: &Talks,
    profile: &std::path::Path,
) -> Vec<SaveEntry> {
    let dates = super::datetime::dates(install, talks);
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
            last_played: super::datetime::date_and_time(&dates, meta.saved_at),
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

impl OwnMeta {
    /// Writes the JSON sidecar beside the named save.
    pub fn write(&self, save: &str) {
        if let Ok(json) = serde_json::to_vec(self) {
            let _ = std::fs::write(meta_path(&file_stem(save)), json);
        }
    }
}

pub fn meta_path(stem: &str) -> PathBuf {
    crate::save::capture::saves_dir().join(format!("{stem}.meta.json"))
}

/// The stem of an own save's file by its name, cleaned as `capture::save_file` cleans it: the sidecar and the picture
/// sit beside the file under the same stem.
fn file_stem(name: &str) -> String {
    crate::save::capture::save_file(name)
        .file_stem()
        .map_or_else(|| name.to_owned(), |s| s.to_string_lossy().into_owned())
}

/// The picture of an own save, beside it.
pub fn picture_path(stem: &str) -> PathBuf {
    crate::save::capture::saves_dir().join(format!("{stem}.dds"))
}

/// A time as seconds since the epoch (0 for one before it).
pub fn unix_of(time: std::time::SystemTime) -> u64 {
    time.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
/// The picture of an own save named `name`, written beside it after the save (the engine asks for the slot's
/// `screen.dds` right after `SaveGame::Write`, DAOLib dev/SAVES.md "A quicksave"): the old one removed, the new one
/// written where there is one.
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

/// The creature being played as `ChooseHero` (0x006CBF10) reads it: its own name (0x006CC001) and its folder.
///
/// Left: the folder is the engine's folder name made from the name ([`paragon_core::gui::panels::saves::hero_folder`]),
/// not the save game's own string (`g_clientExoApp` +0x14C, +0x18, read at 0x006CC032), which differs where the name
/// was taken and a number follows it (`MakeNewHeroFolderName` 0x00645A60). [`list_saves`] finds a hero's saves by that
/// cleaned name, so the saves listed are the hero's all the same.
fn party_hero(world: &paragon_core::world::World) -> paragon_core::gui::views::PartyHero {
    let name = world
        .get(world.hero())
        .map_or_default(|h| h.name.text.clone().unwrap_or_else(|| h.tag.clone()));
    paragon_core::gui::views::PartyHero {
        folder: paragon_core::gui::panels::saves::hero_folder(&name),
        name,
    }
}

/// The hero `ChooseHero` takes where a game is played: the party and its hero object exist (0x006CBFD9, 0x006CBFF2),
/// and then its folder name is chosen over the list's first.
pub fn playing_hero(
    t: &paragon_core::gui::tree::Tree,
    world: &paragon_core::world::World,
) -> Option<paragon_core::gui::views::PartyHero> {
    (t.front_end != 0 && world.get(world.hero()).is_some()).then(|| party_hero(world))
}

/// The party hero's class, which the New Save entry takes (0 where the hero is not a member).
pub fn hero_class_id(t: &paragon_core::gui::tree::Tree) -> i32 {
    t.members
        .iter()
        .find(|m| m.id == t.hero)
        .and_then(|m| m.attributes.get(&CURRENT_CLASS))
        .map_or(0, |a| a.1 as i32)
}

/// The tree after 0x006D08A0's `RefreshHeroes(1)`: the hero list replaced by `heroes`, ImportEnabled set to 0 where it
/// is empty; the hero chosen and the saves' list left as they were.
pub fn heroes_for_import(t: &mut paragon_core::gui::tree::Tree, heroes: Vec<HeroEntry>) {
    t.chargen_import = paragon_core::gui::panels::saves::import_enabled_after_refresh(t.chargen_import, heroes.len());
    t.saves.heroes = heroes;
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

    /// `HandleMessage_RefreshHeroesForImportMessage` 0x006D08A0 does no more than `RefreshHeroes(1)` (0x006D08A6) and
    /// the one ImportEnabled call: the hero list is replaced, the hero chosen and the saves' list stay as they were.
    #[test]
    fn refresh_for_import_changes_nothing_but_the_hero_list_and_import() {
        let mut tree = paragon_core::gui::tree::Tree {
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

    /// `RefreshSaves` 0x006D1160: New Save's class is the party hero's (`GetClass` 0x006D13AE into +0xA8) where the
    /// hero creature is found (0x006D139F), else the 0 the entry is made with.
    #[test]
    fn refresh_saves_new_save_class_is_the_party_heros() {
        let mut tree = paragon_core::gui::tree::Tree {
            hero: 5,
            ..Default::default()
        };
        assert_eq!(hero_class_id(&tree), 0);
        let mut member = paragon_core::gui::views::Member {
            id: 5,
            ..Default::default()
        };
        member.attributes.insert(CURRENT_CLASS, (2.0, 2.0));
        tree.members.push(member);
        assert_eq!(hero_class_id(&tree), 2);
        tree.hero = 6;
        assert_eq!(hero_class_id(&tree), 0);
    }

    fn scratch(name: &str, there: bool) -> (std::path::PathBuf, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("paragon-can-open-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("savegame.das");
        if there {
            std::fs::write(&file, b"x").unwrap();
        }
        (dir, file)
    }

    /// `CanOpenForRead` 0x006CB910: a file that is there opens for reading (the handle is not -1, 0x006CB931).
    /// The handle is closed before the return (~FileAccess at 0x006CB93D): the file can be written over and deleted
    /// after.
    #[test]
    fn a_file_that_is_there_can_be_opened_for_read_and_is_left_free() {
        let (dir, file) = scratch("there", true);
        assert!(can_open_for_read(&file));
        std::fs::write(&file, b"y").unwrap();
        std::fs::remove_file(&file).unwrap();
        assert!(!can_open_for_read(&file));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// OPEN_EXISTING (3): a path naming nothing fails, and nothing is made there. An empty path leaves the handle -1
    /// (0x004C91DA): it fails.
    #[test]
    fn a_missing_file_or_an_empty_path_fails_and_nothing_is_created() {
        let (dir, file) = scratch("missing", false);
        assert!(!can_open_for_read(&file));
        assert!(!file.exists());
        assert!(!can_open_for_read(std::path::Path::new("")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The read shares reading only (FILE_SHARE_READ, 0x004C926B): a file held open for writing elsewhere fails.
    #[cfg(windows)]
    #[test]
    fn a_file_held_for_writing_fails() {
        let (dir, file) = scratch("held", true);
        let writer = std::fs::OpenOptions::new().write(true).open(&file).unwrap();
        assert!(!can_open_for_read(&file));
        drop(writer);
        assert!(can_open_for_read(&file));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
