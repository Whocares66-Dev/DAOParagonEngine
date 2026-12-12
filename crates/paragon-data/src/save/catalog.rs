//! Save and character listings from the original profile and Paragon's `.das` save slots.
use crate::tables::Tables;
use crate::talk_tables::Talks;
use paragon_core::game::abilities::gate::CURRENT_CLASS;
use paragon_core::gui::panels::saves::{hero_folders, kind_word, newest_first, original_folder, slot_prefix};
use paragon_core::gui::tree::{HeroEntry, SaveEntry};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use tracing::warn;

const NEW_SAVE_NAME: u32 = 0x52172;

/// A save's name in the list (the record's `Name`): [`paragon_core::gui::panels::saves::list_name`] with the kind's
/// word from the talk table.
fn list_name(talks: &Talks, kind: i32, slot: i32, save_name: &str, area: &str, fallback: &str) -> String {
    let word = kind_word(kind).and_then(|id| talks.string(id)).unwrap_or_default();
    paragon_core::gui::panels::saves::list_name(&word, slot, save_name, area, fallback)
}

fn is_single_folder_name(name: &str) -> bool {
    let mut components = Path::new(name).components();
    matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(_)), None)
    )
}

/// Ranking key used to break ties when two save folders inside the same hero directory parse to the same
/// `(kind, slot)` pair (the Scaleform save/load screen addresses saves solely by `(slot, kind)`).
///
/// Higher rank wins: canonical folder name (`Slot_3` over `Slot_3 - Copy`) > exact canonical case (`Slot_3`
/// over `slot_3`) > newer timestamp > deterministic folder name order.
fn disambiguation_rank(folder_name: &str, engine_kind: i32, slot: i32, modified: u64) -> (bool, bool, u64, String) {
    let canonical = format!("{}{slot}", slot_prefix(engine_kind));
    let exact_canonical = folder_name == canonical;
    let ci_canonical = folder_name.eq_ignore_ascii_case(&canonical);
    (ci_canonical, exact_canonical, modified, folder_name.to_owned())
}

/// Deduplicates entries that map to the same `(kind, slot)` pair so every row in the save/load UI resolves
/// unambiguously to a single folder on disk.
#[cfg(test)]
fn deduplicate_entries(entries: Vec<(SaveEntry, String)>) -> Vec<SaveEntry> {
    let mut best: HashMap<(i32, i32), (SaveEntry, String, (bool, bool, u64, String))> = HashMap::new();
    for (entry, folder_name) in entries {
        let engine_kind = if entry.own { entry.kind } else { entry.kind - 10 };
        let rank = disambiguation_rank(&folder_name, engine_kind, entry.slot, entry.at);
        let key = (entry.kind, entry.slot);
        match best.get(&key) {
            Some((_, prev_folder, prev_rank)) if *prev_rank >= rank => {
                warn!(
                    "save catalog: suppressing ambiguous folder {folder_name:?} (kind {}, slot {}); keeping {prev_folder:?}",
                    entry.kind, entry.slot
                );
            }
            Some((_, prev_folder, _)) => {
                warn!(
                    "save catalog: suppressing ambiguous folder {prev_folder:?} (kind {}, slot {}); preferring {folder_name:?}",
                    entry.kind, entry.slot
                );
                best.insert(key, (entry, folder_name, rank));
            }
            None => {
                best.insert(key, (entry, folder_name, rank));
            }
        }
    }
    let mut out: Vec<SaveEntry> = best.into_values().map(|(e, _, _)| e).collect();
    newest_first(&mut out);
    out
}

/// Lightweight slot record collected by directory + `stat` scanning before any `.das.met` file is read.
struct ScannedSlot {
    kind: i32,
    engine_kind: i32,
    slot: i32,
    folder_name: String,
    folder_path: PathBuf,
    das: PathBuf,
    own: bool,
    at: u64,
}

fn read_slot_meta(das: &Path) -> paragon_formats::save::Meta {
    let met = PathBuf::from(format!("{}.met", das.display()));
    // A folder with a `.das` is listed whether or not its `.met` reads: with empty metadata then, and dated by
    // the `.das`'s own write time (`GatherSaves` 0x006D0A50, `AddSaveFileInfo` called at 0x006D0F2C regardless).
    std::fs::read(&met)
        .ok()
        .and_then(|b| crate::savegame::meta(&b).ok())
        .unwrap_or_default()
}

fn slot_screenshot(folder: &Path) -> String {
    paragon_core::gui::panels::saves::screenshot_path(folder, true, |p| std::fs::File::open(p).is_ok())
        .display()
        .to_string()
}

/// Scans a single hero's profile and own `Saves` directories by `stat`ing `.das` files and deduplicating ambiguous
/// `(kind, slot)` folders without reading any `.das.met` or probing `screen.dds`.
fn scan_hero_slots(hero: &str) -> Vec<ScannedSlot> {
    if !is_single_folder_name(hero) {
        return Vec::new();
    }
    let own_root = paragon_assets::save::own_characters_dir();
    let roots = paragon_assets::save::characters_dir()
        .filter(|c| *c != own_root)
        .into_iter()
        .map(|c| (c, false))
        .chain([(own_root, true)]);
    let mut best: HashMap<(i32, i32), (ScannedSlot, (bool, bool, u64, String))> = HashMap::new();
    for (characters, own) in roots {
        let saves_dir = characters.join(hero).join("Saves");
        if own {
            super::savewrite::recover_saves_dir(&saves_dir);
        }
        let Ok(dir) = std::fs::read_dir(&saves_dir) else {
            continue;
        };
        for folder in dir.filter_map(Result::ok) {
            let folder_name = folder.file_name().to_string_lossy().into_owned();
            let Some((raw_kind, number)) = original_folder(&folder_name) else {
                continue;
            };
            let folder_path = folder.path();
            let Some(das) = paragon_assets::save::slot_file(&folder_path) else {
                continue;
            };
            let modified = std::fs::metadata(&das).and_then(|m| m.modified()).map_or(0, unix_of);
            let kind = if own { raw_kind - 10 } else { raw_kind };
            let engine_kind = if own { kind } else { kind - 10 };
            let rank = disambiguation_rank(&folder_name, engine_kind, number, modified);
            let key = (kind, number);
            let candidate = ScannedSlot {
                kind,
                engine_kind,
                slot: number,
                folder_name,
                folder_path,
                das,
                own,
                at: modified,
            };
            match best.get(&key) {
                Some((prev, prev_rank)) if *prev_rank >= rank => {
                    warn!(
                        "save catalog: suppressing ambiguous folder {:?} (kind {}, slot {}); keeping {:?}",
                        candidate.folder_name, candidate.kind, candidate.slot, prev.folder_name
                    );
                }
                Some((prev, _)) => {
                    warn!(
                        "save catalog: suppressing ambiguous folder {:?} (kind {}, slot {}); preferring {:?}",
                        prev.folder_name, candidate.kind, candidate.slot, candidate.folder_name
                    );
                    best.insert(key, (candidate, rank));
                }
                None => {
                    best.insert(key, (candidate, rank));
                }
            }
        }
    }
    best.into_values().map(|(slot, _)| slot).collect()
}

/// A character's `.das` saves: those of the player's profile (read-only: can be loaded, never written or deleted)
/// and Paragon's own in its saves folder (`own_characters_dir`), which can be written, overwritten, and deleted.
/// The four kinds' folders the proxy lists (0x006D1160 → 0x006D0A50 for kinds 0 to 3); a profile's have a kind of 10
/// more than the engine's, an own save the engine's, and a load name with `own:` before it.
fn original_saves(install: &paragon_assets::Index, hero: &str, talks: &Talks) -> Vec<SaveEntry> {
    let slots = scan_hero_slots(hero);
    if slots.is_empty() {
        return Vec::new();
    }
    let dates = super::datetime::dates(install, talks);
    let mut out: Vec<SaveEntry> = slots
        .into_iter()
        .map(|slot| {
            let meta = read_slot_meta(&slot.das);
            let label = list_name(
                talks,
                slot.engine_kind,
                slot.slot,
                &meta.name,
                &meta.area,
                // The `.das` entry's own file name, with its extension (`GatherSaves` 0x006D0A50 hands
                // `AddSaveFileInfo` the entry the `*.das` search found, whose name is the list name's last resort,
                // 0x006CF6ED).
                slot.das
                    .file_name()
                    .and_then(|f| f.to_str())
                    .unwrap_or(&slot.folder_name),
            );
            SaveEntry {
                name: label,
                slot: slot.slot,
                kind: slot.kind,
                area: meta.area,
                time_played: dates.format_elapsed_time(i64::from(meta.seconds_played)),
                last_played: super::datetime::date_and_time(&dates, slot.at),
                // The `.das.met`'s fields as the proxy's readers take them (0x006CF550): its SaveName (0x006CC1D0) and
                // AreaName (0x006CC130) in the name, the time played formatted (0x006CC040), the story (0x006CC270).
                story: meta.story,
                class_id: meta.class,
                level: meta.level,
                screenshot: slot_screenshot(&slot.folder_path),
                load: if slot.own {
                    format!("own:{hero}/{}", slot.folder_name)
                } else {
                    format!("{hero}/{}", slot.folder_name)
                },
                hero: hero.to_owned(),
                own: slot.own,
                at: slot.at,
            }
        })
        .collect();
    newest_first(&mut out);
    out
}

/// The player's characters: those of the profile and those in Paragon's own characters folder, each with its newest
/// save's details, newest first: the engine's refresh (0x006CFB60) gathers each character folder's newest save over
/// the four kinds (0x006CEFF0, `SaveLoadProxy::FindNewestSaveOfKind` 0x006CDE50 once a kind, keeping the newer `*.das`)
/// and inserts each record before the first one older (0x006CEA00, the key at the record's +0x58), the folders in their
/// listing's order. `for_import`: the module being played ("" before one is loaded), for the hero import's list
/// (`RefreshHeroes(1)`), which leaves out the heroes whose newest save's modules hold it
/// ([`paragon_core::gui::panels::saves::import_leaves_out`]).
pub fn heroes(install: &paragon_assets::Index, talks: &Talks, for_import: Option<&str>) -> Vec<HeroEntry> {
    let overrides = for_import.and_then(|_| crate::install_data::module_overrides(install));
    let dates = super::datetime::dates(install, talks);
    let mut names: Vec<String> = Vec::new();
    let own_root = paragon_assets::save::own_characters_dir();
    for characters in paragon_assets::save::characters_dir()
        .filter(|c| *c != own_root)
        .into_iter()
        .chain([own_root])
    {
        if let Ok(dir) = std::fs::read_dir(characters) {
            for d in dir.filter_map(Result::ok).filter(|d| d.path().is_dir()) {
                names.push(d.file_name().to_string_lossy().into_owned());
            }
        }
    }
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
        // Stat all slots first and pick the newest over the four kinds in order (0x006CF1B8..0x006CF230),
        // reading and parsing only that single winning slot's `.das.met`.
        let slots = scan_hero_slots(&name);
        let mut newest: Option<&ScannedSlot> = None;
        for kind in 0..paragon_core::gui::panels::saves::FOLDER_KINDS.len() as i32 {
            let mut listed: Vec<(String, &ScannedSlot)> = slots
                .iter()
                .filter(|s| s.engine_kind == kind)
                .map(|s| (s.folder_name.to_lowercase(), s))
                .collect();
            listed.sort_by(|a, b| a.0.cmp(&b.0));
            for (_, slot) in listed {
                if slot.at > newest.map_or(0, |n| n.at) {
                    newest = Some(slot);
                }
            }
        }
        let newest = newest?;
        let meta = read_slot_meta(&newest.das);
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
            class_id: meta.class,
            level: meta.level,
            time_played: dates.format_elapsed_time(i64::from(meta.seconds_played)),
            last_played: super::datetime::date_and_time(&dates, newest.at),
            location: meta.area,
            screenshot: slot_screenshot(&newest.folder_path),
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

/// A character's saves, own and original, newest first (`all`: of every kind, as the load screens list them; the save
/// screen lists the manual saves alone, kind 0, 0x006D1160, and of those the own ones, the only ones it can write
/// over). `hero_folder` is the actual directory name under `Characters/` (never reconstructed from a display name).
fn saves_of(install: &paragon_assets::Index, hero_folder: &str, all: bool, talks: &Talks) -> Vec<SaveEntry> {
    original_saves(install, hero_folder, talks)
        .into_iter()
        .filter(|e| if e.own { all || e.kind == 0 } else { all })
        .collect()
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
) {
    let mode = saves.mode;
    saves.refresh_saves(
        |hero, all| {
            let mut files = saves_of(install, hero, all, talks);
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

/// Parses a Dragon Age `LastPlayedGame` file path (using either `/` or `\` separators, independent of the host OS),
/// extracting `<character>/<slot>` from `...\<character>\Saves\<slot>\<file.das>`.
pub fn parse_last_played_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"');
    let parts: Vec<&str> = trimmed.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    if parts.len() < 4 {
        return None;
    }
    let slot = parts[parts.len() - 2];
    let saves_segment = parts[parts.len() - 3];
    let character = parts[parts.len() - 4];
    if !saves_segment.eq_ignore_ascii_case("Saves")
        || matches!(character, "." | "..")
        || matches!(slot, "." | "..")
        || character.ends_with(':')
    {
        return None;
    }
    Some(format!("{character}/{slot}"))
}

/// The last game played: Paragon's own, else the game's LastPlayedGame (a savegame.das path,
/// `...\Characters\<character>\Saves\<slot>\savegame.das`) as a load name.
pub fn last_played(original: impl FnOnce() -> Option<String>) -> Option<String> {
    last_played_from(&super::capture::save_slots::last_played_file(), original)
}

fn last_played_from(own_file: &Path, original: impl FnOnce() -> Option<String>) -> Option<String> {
    if let Ok(own) = std::fs::read_to_string(own_file)
        && !own.trim().is_empty()
    {
        return Some(own.trim().to_owned());
    }
    parse_last_played_path(&original()?)
}

/// Whether a load name's save can be opened (`FindResumePath` 0x006CC8C0 tests the remembered path, and the list's head
/// when that fails, with `CanOpenForRead` 0x006CB910: the file's existence is not enough).
pub fn loadable(load: &str) -> bool {
    paragon_assets::save::find_save(load).is_some_and(|p| can_open_for_read(&p))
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

/// A time as seconds since the epoch (0 for one before it).
pub fn unix_of(time: std::time::SystemTime) -> u64 {
    time.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A save's picture put at `path`: the old one removed, the new one written where there is one.
pub fn write_picture_to(path: &std::path::Path, picture: Option<Vec<u8>>) {
    let _ = std::fs::remove_file(path);
    if let Some(dds) = picture {
        let _ = std::fs::write(path, dds);
    }
}

/// The creature being played as `ChooseHero` (0x006CBF10) reads it: its own display name (0x006CC001) and the
/// running game's actual assigned hero folder (`g_clientExoApp` +0x14C, +0x18, read at 0x006CC032; empty for a new
/// game that has not yet been saved so it never enumerates another hero with the same display name).
fn party_hero(world: &paragon_core::world::World, hero_folder: Option<&str>) -> paragon_core::gui::views::PartyHero {
    let name = world
        .get(world.hero())
        .map_or_default(|h| h.name.text.clone().unwrap_or_else(|| h.tag.clone()));
    paragon_core::gui::views::PartyHero {
        folder: hero_folder.unwrap_or_default().to_owned(),
        name,
    }
}

/// The hero `ChooseHero` takes where a game is played: the party and its hero object exist (0x006CBFD9, 0x006CBFF2),
/// and then its assigned folder identity (`hero_folder`) is chosen over the list's first.
pub fn playing_hero(
    t: &paragon_core::gui::tree::Tree,
    world: &paragon_core::world::World,
    hero_folder: Option<&str>,
) -> Option<paragon_core::gui::views::PartyHero> {
    (t.front_end != 0 && world.get(world.hero()).is_some()).then(|| party_hero(world, hero_folder))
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

    #[test]
    fn parse_last_played_path_handles_windows_and_unix_separators() {
        assert_eq!(
            parse_last_played_path(
                r"C:\Users\Alice\Documents\BioWare\Dragon Age\Characters\Lyna 1\Saves\Slot_4\savegame.das"
            ),
            Some("Lyna 1/Slot_4".into())
        );
        assert_eq!(
            parse_last_played_path(r#"  "\\server\share\Characters\Hero\Saves\AutoSave_2\savegame.das"  "#),
            Some("Hero/AutoSave_2".into())
        );
        assert_eq!(
            parse_last_played_path(
                "/Users/alice/Documents/BioWare/Dragon Age/Characters/Lyna/Saves/QuickSave_1/savegame.das"
            ),
            Some("Lyna/QuickSave_1".into())
        );
        assert_eq!(
            parse_last_played_path(r"Characters\Lyna/Saves\Slot_1/savegame.das"),
            Some("Lyna/Slot_1".into())
        );
        assert_eq!(parse_last_played_path(r"C:\Saves\Slot_1\savegame.das"), None);
        assert_eq!(parse_last_played_path("savegame.das"), None);
        assert_eq!(parse_last_played_path(""), None);
    }

    #[test]
    fn playing_hero_uses_assigned_folder_identity_not_display_name() {
        let mut world = paragon_core::world::World::default();
        let hero_id = world.hero();
        if let Some(hero) = world.get_mut(hero_id) {
            hero.name.text = Some("Lyna".into());
        }
        let tree = paragon_core::gui::tree::Tree {
            front_end: 2,
            ..Default::default()
        };
        let second = playing_hero(&tree, &world, Some("Lyna1")).expect("playing");
        assert_eq!(second.name, "Lyna");
        assert_eq!(second.folder, "Lyna1");

        // Brand-new unsaved hero must have an empty folder so it does not enumerate another "Lyna"'s saves.
        let fresh = playing_hero(&tree, &world, None).expect("playing");
        assert_eq!(fresh.name, "Lyna");
        assert_eq!(fresh.folder, "");
    }

    #[test]
    fn deduplicate_entries_prefers_canonical_folder_and_keeps_own_and_original_distinct() {
        let mk = |folder: &str, kind: i32, slot: i32, own: bool, at: u64| {
            let load = if own {
                format!("own:Hero/{folder}")
            } else {
                format!("Hero/{folder}")
            };
            (
                SaveEntry {
                    name: folder.to_owned(),
                    slot,
                    kind,
                    load,
                    hero: "Hero".into(),
                    own,
                    at,
                    ..Default::default()
                },
                folder.to_owned(),
            )
        };
        let deduped = deduplicate_entries(vec![
            mk("Slot_3 - Copy", 0, 3, true, 999),
            mk("Slot_3", 0, 3, true, 100),
            mk("Slot_3", 10, 3, false, 50),
            mk("Slot_4 - Copy", 0, 4, true, 200),
        ]);
        let loads: Vec<&str> = deduped.iter().map(|e| e.load.as_str()).collect();
        assert_eq!(loads, ["own:Hero/Slot_4 - Copy", "own:Hero/Slot_3", "Hero/Slot_3"]);
    }
}
