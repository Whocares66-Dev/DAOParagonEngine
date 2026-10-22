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

use crate::dialogue::Talks;
use crate::gui_tree::{HeroEntry, SaveEntry, Screen};
use crate::scripting::ScriptWorld;
use bevy::prelude::*;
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
}

fn stem(slot: i32) -> String {
    format!("slot_{slot}")
}

fn meta_path(stem: &str) -> PathBuf {
    crate::capture::saves_dir().join(format!("{stem}.meta.json"))
}

/// The picture of an own save, beside it.
pub fn picture_path(stem: &str) -> PathBuf {
    crate::capture::saves_dir().join(format!("{stem}.dds"))
}

/// A duration as the screens show a time played.
fn hms(seconds: i64) -> String {
    format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
}

/// A moment as the screens show when a save was made (`6:36 PM, 5/10/2026`), in the local time.
fn when(unix: u64) -> String {
    use chrono::{Datelike, Local, TimeZone, Timelike};
    let Some(t) = Local.timestamp_opt(unix as i64, 0).single() else {
        return String::new();
    };
    let (pm, hour) = t.hour12();
    format!(
        "{}:{:02} {}, {}/{}/{}",
        hour,
        t.minute(),
        if pm { "PM" } else { "AM" },
        t.day(),
        t.month(),
        t.year()
    )
}

fn unix_of(time: std::time::SystemTime) -> u64 {
    time.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The own saves, newest first.
pub fn own_saves() -> Vec<SaveEntry> {
    let Ok(dir) = std::fs::read_dir(crate::capture::saves_dir()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in dir.filter_map(Result::ok) {
        let path = entry.path();
        let Some(file) = path.file_name().and_then(|f| f.to_str()) else {
            continue;
        };
        let Some(stem) = file.strip_suffix(".json").filter(|s| !s.ends_with(".meta")) else {
            continue;
        };
        let slot = stem.strip_prefix("slot_").and_then(|n| n.parse::<i32>().ok());
        let modified = entry.metadata().and_then(|m| m.modified()).map_or(0, unix_of);
        let meta: OwnMeta = std::fs::read(meta_path(stem))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| OwnMeta {
                name: stem.to_owned(),
                saved_at: modified,
                ..Default::default()
            });
        let picture = picture_path(stem);
        out.push(SaveEntry {
            name: meta.name,
            slot: slot.unwrap_or(9000),
            kind: 0,
            area: meta.area,
            time_played: hms(i64::from(meta.seconds)),
            last_played: when(meta.saved_at),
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
    out.sort_by_key(|e| std::cmp::Reverse(e.at));
    out
}

/// A character's saves of the original game, in the player's profile.
fn original_saves(hero: &str) -> Vec<SaveEntry> {
    let mut out = Vec::new();
    for characters in daolib_sys::save::characters_dirs() {
        let Ok(dir) = std::fs::read_dir(characters.join(hero).join("Saves")) else {
            continue;
        };
        for folder in dir.filter_map(Result::ok) {
            let name = folder.file_name().to_string_lossy().into_owned();
            let Some((kind, number)) = [("Slot_", 10), ("AutoSave_", 11), ("QuickSave_", 12)]
                .into_iter()
                .find_map(|(prefix, kind)| Some((kind, name.strip_prefix(prefix)?.parse::<i32>().ok()?)))
            else {
                continue;
            };
            let Some(das) = daolib_sys::save::slot_file(&folder.path()) else {
                continue;
            };
            let met = PathBuf::from(format!("{}.met", das.display()));
            let Some(meta) = std::fs::read(&met)
                .ok()
                .and_then(|b| daolib_sys::save::Meta::parse(&b).ok())
            else {
                continue;
            };
            let modified = std::fs::metadata(&met).and_then(|m| m.modified()).map_or(0, unix_of);
            let picture = folder.path().join("screen.dds");
            // The engine's autosaves and quicksaves carry no name of their own.
            let label = match (kind, meta.name.trim().is_empty()) {
                (11, true) => format!("Autosave {number}"),
                (12, true) => "Quicksave".to_owned(),
                (_, true) => meta.area.clone(),
                _ => meta.name,
            };
            out.push(SaveEntry {
                name: label,
                slot: number,
                kind,
                area: meta.area,
                time_played: hms(i64::from(meta.seconds_played)),
                last_played: when(modified),
                story: String::new(),
                class_id: meta.class,
                level: meta.level,
                screenshot: if std::fs::metadata(&picture).is_ok_and(|m| m.len() > 0) {
                    picture.display().to_string()
                } else {
                    String::new()
                },
                load: format!("{hero}/{name}"),
                hero: hero.to_owned(),
                own: false,
                at: modified,
            });
        }
    }
    out.sort_by_key(|e| std::cmp::Reverse(e.at));
    out
}

/// The player's characters: those of the profile and those the own saves are of, each with its newest save's details.
fn heroes(install: &daolib_sys::Index, talks: &Talks) -> Vec<HeroEntry> {
    let mut names: Vec<String> = Vec::new();
    for characters in daolib_sys::save::characters_dirs() {
        if let Ok(dir) = std::fs::read_dir(characters) {
            for d in dir.filter_map(Result::ok).filter(|d| d.path().is_dir()) {
                names.push(d.file_name().to_string_lossy().into_owned());
            }
        }
    }
    names.extend(own_saves().into_iter().map(|e| e.hero).filter(|h| !h.is_empty()));
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    names
        .into_iter()
        .map(|name| {
            let newest = saves_of(&name, true).into_iter().next();
            let row_name = |table: i32, row: i32| -> String {
                ["Name", "NameStrRef", "NameStrID"]
                    .into_iter()
                    .find_map(|c| install.worksheet_cell(table, row, c).ok()?.number())
                    .and_then(|n| talks.string(n as u32))
                    .unwrap_or_default()
            };
            let meta = newest
                .as_ref()
                .filter(|e| !e.own)
                .and_then(|e| {
                    let (folder, slot) = e.load.split_once('/')?;
                    let dir = daolib_sys::save::characters_dirs()
                        .into_iter()
                        .find_map(|c| daolib_sys::save::slot_file(&daolib_sys::save::slot_folder(&c, folder, slot)))?;
                    let met = PathBuf::from(format!("{}.met", dir.display()));
                    daolib_sys::save::Meta::parse(&std::fs::read(met).ok()?).ok()
                })
                .unwrap_or_default();
            HeroEntry {
                race: row_name(5, meta.race),
                gender: if meta.gender == 2 { "Female" } else { "Male" }.into(),
                background: row_name(210, meta.background),
                class: row_name(3, meta.class),
                class_id: newest.as_ref().map_or(0, |e| e.class_id),
                level: newest.as_ref().map_or(0, |e| e.level),
                time_played: newest.as_ref().map(|e| e.time_played.clone()).unwrap_or_default(),
                last_played: newest.as_ref().map(|e| e.last_played.clone()).unwrap_or_default(),
                location: newest.as_ref().map(|e| e.area.clone()).unwrap_or_default(),
                screenshot: newest.map(|e| e.screenshot).unwrap_or_default(),
                name,
            }
        })
        .collect()
}

/// A character's saves, own and original, newest first (`all`: of every kind; the save screen lists the own ones alone, which
/// are the only ones it can write over).
fn saves_of(hero: &str, all: bool) -> Vec<SaveEntry> {
    let mut out: Vec<SaveEntry> = own_saves()
        .into_iter()
        .filter(|e| e.hero.is_empty() || e.hero.eq_ignore_ascii_case(hero))
        .collect();
    if all {
        out.extend(original_saves(hero));
        out.sort_by_key(|e| std::cmp::Reverse(e.at));
    }
    out
}

/// The name of the creature being played, as the world holds it.
fn hero_name(world: &ScriptWorld) -> String {
    let w = &world.0;
    w.get(w.hero())
        .map(|h| h.strings.get("name").cloned().unwrap_or_else(|| h.tag.clone()))
        .unwrap_or_default()
}

/// The lists made again for the mode and character the screen is in (`RefreshHeroesMessage`, and what the load handler does to
/// the list as the mode is set).
pub fn refresh(tree: &crate::gui::SharedTree, world: &ScriptWorld, install: &daolib_sys::Index, talks: &Talks) {
    let mut t = tree.0.lock().unwrap();
    if t.saves.hero.is_empty() {
        t.saves.hero = hero_name(world);
    }
    t.saves.heroes = heroes(install, talks);
    // None played (the start menu's Load Game): the character of the newest save.
    if t.saves.hero.is_empty() {
        t.saves.hero = t
            .saves
            .heroes
            .iter()
            .max_by_key(|h| saves_of(&h.name, true).first().map_or(0, |e| e.at))
            .map(|h| h.name.clone())
            .unwrap_or_default();
    }
    let hero = t.saves.hero.clone();
    let mode = t.saves.mode;
    let mut files = saves_of(&hero, mode != 1);
    if mode == 1 {
        let used: Vec<i32> = files.iter().map(|e| e.slot).collect();
        let next = (1..=500).find(|n| !used.contains(n)).unwrap_or(0);
        t.saves.open_slot = next;
        let class_id = t
            .members
            .iter()
            .find(|m| m.id == t.hero)
            .and_then(|m| m.attributes.get(&27))
            .map_or(0, |a| a.1 as i32);
        files.insert(
            0,
            SaveEntry {
                name: "New Save".into(),
                slot: -1,
                class_id,
                time_played: hms(world.0.play_time() as i64),
                hero: hero.clone(),
                own: true,
                ..Default::default()
            },
        );
    }
    t.saves.files = files;
}

/// What a save or a load is asked to do; the exclusive system takes it, for both need the whole world.
#[derive(Resource, Default)]
pub struct SaveJob {
    load: Option<String>,
    save: Option<(i32, String)>,
    delete: Option<i32>,
}

/// The save screens' messages. True where it was one.
pub fn message(
    message: &str,
    tree: &crate::gui::SharedTree,
    world: &ScriptWorld,
    install: &daolib_sys::Index,
    talks: &Talks,
    job: &mut SaveJob,
) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let n: Vec<i32> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
    match name {
        // 1 saves, 2 loads (the load screen keeps a character chosen; a save is of the one played).
        "SaveLoad.SetSaveLoadMode" => {
            {
                let mut t = tree.0.lock().unwrap();
                t.saves.mode = n.first().copied().unwrap_or(0);
                // In the start menu no game is played: the list's own choice (refresh).
                t.saves.hero = if t.front_end == 0 {
                    String::new()
                } else {
                    hero_name(world)
                };
            }
            refresh(tree, world, install, talks);
        }
        "SaveLoad.RefreshHeroes" => refresh(tree, world, install, talks),
        "SaveLoad.SelectHero" => {
            {
                let mut t = tree.0.lock().unwrap();
                if let Some(h) = n
                    .first()
                    .and_then(|i| usize::try_from(*i).ok())
                    .and_then(|i| t.saves.heroes.get(i))
                {
                    t.saves.hero = h.name.clone();
                }
            }
            refresh(tree, world, install, talks);
        }
        // `<slot> <kind>`: the save the entry stands for.
        "SaveLoad.LoadGame" => {
            let (slot, kind) = (n.first().copied().unwrap_or(-1), n.get(1).copied().unwrap_or(0));
            let load = tree
                .0
                .lock()
                .unwrap()
                .saves
                .files
                .iter()
                .find(|e| e.slot == slot && e.kind == kind)
                .map(|e| e.load.clone());
            match load {
                Some(l) => job.load = Some(l),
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
            if kind == 0 && slot > 0 {
                job.delete = Some(slot);
            } else {
                warn!("save screen: the original game's saves are not deleted (slot {slot} kind {kind})");
            }
        }
        "SaveLoad.DeleteHero" => warn!("save screen: the profile's characters are not deleted"),
        // The start menu's Resume and the death screen's Load last save (ResumeGame, 0x006D15E0; DAOLib SAVES.md:247): the
        // character is the running game's, else the one whose save is newest (the engine's hero list is newest first); with
        // no save of it nothing is done, even where the last played is there; else the last played (saved or loaded) where
        // its file still is, of whatever character, else that character's newest.
        "SaveLoad.ResumeGame" => {
            let t = tree.0.lock().unwrap();
            let in_game = t.front_end == 2;
            let heroes: Vec<String> = t.saves.heroes.iter().map(|h| h.name.clone()).collect();
            drop(t);
            let hero = if in_game {
                Some(hero_name(world))
            } else {
                heroes
                    .iter()
                    .filter_map(|h| saves_of(h, true).into_iter().next().map(|e| (e.at, h.clone())))
                    .max_by_key(|(at, _)| *at)
                    .map(|(_, h)| h)
            };
            let saves = hero.as_deref().map(|h| saves_of(h, true)).unwrap_or_default();
            match saves.first() {
                Some(newest) => {
                    let load = last_played()
                        .filter(|l| loadable(l))
                        .unwrap_or_else(|| newest.load.clone());
                    info!("resume: {load}");
                    job.load = Some(load);
                }
                None => warn!("resume: {} has no save", hero.unwrap_or_default()),
            }
        }
        _ => return false,
    }
    true
}

/// Where the last game saved or loaded is kept: the engine's client option LastPlayedGame (DragonAge.ini's GameOptions, set on
/// every save and every load, 0x00646622, 0x00645799; DAOLib SAVES.md:247). The game's ini is never written, so Paragon's is a
/// file of its own beside its saves (a test's PARAGON_SAVES keeps its own), holding a load name (`<character>/<slot>`, or
/// `paragon:<name>`).
fn last_played_file() -> PathBuf {
    crate::capture::saves_dir().join("last_played")
}

/// A game saved or loaded becomes the last played.
pub fn remember_played(load: &str) {
    let path = last_played_file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(&path, load) {
        warn!("last played: {e}");
    }
}

/// The last game played: Paragon's own, else the game's LastPlayedGame (a savegame.das path,
/// `...\Characters\<character>\Saves\<slot>\savegame.das`) as a load name.
fn last_played() -> Option<String> {
    if let Ok(own) = std::fs::read_to_string(last_played_file())
        && !own.trim().is_empty()
    {
        return Some(own.trim().to_owned());
    }
    let path = PathBuf::from(crate::options::game_value("GameOptions.LastPlayedGame")?);
    let slot = path.parent()?;
    let character = slot.parent()?.parent()?;
    Some(format!(
        "{}/{}",
        character.file_name()?.to_string_lossy(),
        slot.file_name()?.to_string_lossy()
    ))
}

/// Whether a load name's save is still there (the engine only tests that the file opens).
fn loadable(load: &str) -> bool {
    match load.strip_prefix("paragon:") {
        Some(name) => crate::capture::save_file(name).is_file(),
        None => daolib_sys::save::find_save(load).is_some(),
    }
}

/// A save or load asked for, done. A load lets the screens go and loads (`savegame::load_game`); a save writes Paragon's own
/// (capture.rs) with its sidecar and the picture taken when the menu opened.
pub fn run_jobs(world: &mut World) {
    let back = std::mem::take(
        &mut world
            .resource::<crate::gui::SharedTree>()
            .0
            .lock()
            .unwrap()
            .to_start_menu,
    );
    if back {
        close_screens(world);
        match crate::savegame::start_over(world) {
            Ok(()) => {
                let mut t = world.resource::<crate::gui::SharedTree>().0.lock().unwrap();
                t.front_end = 0;
                t.saves.hero.clear();
                info!("front end: back to the start menu");
            }
            Err(e) => error!("{e}"),
        }
        if let Some(mut stage) = world.get_resource_mut::<crate::gui_stage::Stage>() {
            *stage = crate::gui_stage::Stage::default();
        }
    }
    let job = std::mem::take(&mut *world.resource_mut::<SaveJob>());
    if let Some(slot) = job.delete {
        let s = stem(slot);
        for path in [crate::capture::save_file(&s), meta_path(&s), picture_path(&s)] {
            let _ = std::fs::remove_file(path);
        }
        refresh_world(world);
    }
    if let Some((slot, text)) = job.save {
        let s = stem(slot);
        match crate::capture::save_game(world, &s) {
            Ok(path) => {
                let (hero, area, class_id, level, seconds) = {
                    let script = world.resource::<ScriptWorld>();
                    let w = &script.0;
                    let h = w.hero();
                    (
                        hero_name(script),
                        world
                            .resource::<crate::gui::SharedTree>()
                            .0
                            .lock()
                            .unwrap()
                            .area
                            .clone(),
                        paragon_script::property(w, h, 27, 1) as i32,
                        paragon_script::property(w, h, 15, 1) as i32,
                        w.play_time() as i32,
                    )
                };
                let meta = OwnMeta {
                    name: if text.trim().is_empty() { s.clone() } else { text },
                    hero,
                    area,
                    seconds,
                    saved_at: unix_of(std::time::SystemTime::now()),
                    class_id,
                    level,
                };
                if let Ok(json) = serde_json::to_vec(&meta) {
                    let _ = std::fs::write(meta_path(&s), json);
                }
                if let Some(shot) = world.resource::<PendingShot>().0.clone() {
                    let _ = std::fs::write(picture_path(&s), shot);
                }
                remember_played(&format!("paragon:{s}"));
                info!("saved slot {slot} ({}) to {}", meta.name, path.display());
                close_screens(world);
            }
            Err(e) => error!("save screen: {e}"),
        }
    }
    if let Some(name) = job.load {
        close_screens(world);
        match crate::savegame::load_game(world, &name) {
            Ok(area) => {
                remember_played(&name);
                into_game(world);
                info!("loaded {name} at {area}");
            }
            Err(e) => error!("save screen: loading {name}: {e}"),
        }
    }
}

fn refresh_world(world: &mut World) {
    let tree = world.resource::<crate::gui::SharedTree>().clone();
    let install = world.resource::<crate::level::Install>().0.clone();
    let talks = world.resource::<Talks>().clone();
    refresh(&tree, world.resource::<ScriptWorld>(), &install, &talks);
}

/// A game loaded, by the load screen, the death screen's Load last save or the remote control (#159): every screen let go
/// and the front end the game's, from the start menu too.
pub fn into_game(world: &mut World) {
    close_screens(world);
    world.resource::<crate::gui::SharedTree>().0.lock().unwrap().front_end = 2;
}

/// Every screen let go (a save or a load has begun: the game goes on without them), with what the screens held of the world
/// they were over: the loot panel's container, the store, the party picker, the Chanter's board.
fn close_screens(world: &mut World) {
    let mut t = world.resource::<crate::gui::SharedTree>().0.lock().unwrap();
    t.pushed.clear();
    t.screen = Screen::None;
    t.closing = false;
    t.finished = false;
    t.popup = false;
    t.saves.mode = 0;
    t.container = None;
    t.store = None;
    t.picker = None;
    t.chanters = None;
}

/// The picture of the game as it was when the menu was opened, for the save made from it (the engine's `screen.dds` is taken
/// as it saves; a frame of the menu's own would show the menu).
#[derive(Resource, Default)]
pub struct PendingShot(pub Option<Vec<u8>>);

/// The window's picture, asked for in the frame the Escape menu is opened (the menu's movie has drawn nothing yet).
pub fn menu_shot(
    tree: Res<crate::gui::SharedTree>,
    mut commands: Commands,
    mut was_up: Local<bool>,
    mut asked: Local<bool>,
) {
    let up = tree.0.lock().unwrap().up(Screen::MainMenu);
    if up && !*was_up {
        *asked = true;
    }
    *was_up = up;
    if std::mem::take(&mut *asked) {
        commands
            .spawn(bevy::render::view::screenshot::Screenshot::primary_window())
            .observe(
                |captured: On<bevy::render::view::screenshot::ScreenshotCaptured>, mut pending: ResMut<PendingShot>| {
                    pending.0 = dds_of(&captured.image);
                },
            );
    }
}

/// An uncompressed 32-bit DDS of a picture, 320 wide (the size the screens show it at is about that).
fn dds_of(image: &Image) -> Option<Vec<u8>> {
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
