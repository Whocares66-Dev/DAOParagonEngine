//! Paragon's game written as a saved game of the original (issue #20): capture.rs's model laid over the file of a save
//! of the original (`daolib_sys::save::Save::write_original`, DAOLib's core `savegame::Write`, #221), into a new slot
//! folder of the same character in the profile, with its metadata and picture, so the game loads it. Never over a
//! slot that exists: the slot is made new or the write is refused.
//!
//! The mapping from the model to core's fields is the shim's (native/save_write.inc); the engine's own write quirks
//! (DAOLib dev/SAVE_WRITER.md, section C) that depend on Paragon's state are here, in [`quirks`], in one place: a tag
//! equal to the template is saved as "" and an object is saved active only if it is not deactivating. Made ammunition
//! (ItemData.made) is not in the model capture.rs builds, so it is not written.

#![cfg_attr(not(feature = "remote"), allow(dead_code))]

use bevy::ecs::world::World;
use daolib_sys::save::{Meta, Save, SavedCreature, SavedItem, find_save};
use std::path::{Path, PathBuf};

/// A saved tag is "" where it equals the template's resref (the loader maps "" back to it).
fn tag_of(tag: &str, template: &str) -> String {
    if tag.eq_ignore_ascii_case(template) {
        String::new()
    } else {
        tag.to_owned()
    }
}

fn item_quirks(items: &mut [SavedItem]) {
    for i in items {
        i.tag = tag_of(&i.tag, &i.template);
    }
}

fn creature_quirks(c: &mut SavedCreature, deactivating: &dyn Fn(u32) -> bool) {
    c.tag = tag_of(&c.tag, &c.template);
    c.active = c.active && !deactivating(c.id);
    item_quirks(&mut c.equipment);
    item_quirks(&mut c.backpack);
    item_quirks(&mut c.plot_items);
}

/// The engine's write quirks over the model: Tag "" when it equals the template, Active && !deactivating (the
/// exe's 0x00697EE0: an object about to deactivate is saved inactive). `deactivating` says whether an object (by id)
/// has a deactivation pending.
pub fn quirks(save: &mut Save, deactivating: &dyn Fn(u32) -> bool) {
    creature_quirks(&mut save.hero, deactivating);
    for c in &mut save.party.pool {
        creature_quirks(c, deactivating);
    }
    item_quirks(&mut save.party.backpack);
    item_quirks(&mut save.party.plot_items);
    for a in &mut save.areas {
        for c in &mut a.creatures {
            creature_quirks(c, deactivating);
        }
        for p in &mut a.placeables {
            p.tag = tag_of(&p.tag, &p.template);
            p.active = p.active && !deactivating(p.id);
            item_quirks(&mut p.items);
        }
        for t in &mut a.triggers {
            t.tag = tag_of(&t.tag, &t.template);
        }
        for s in &mut a.stores {
            s.tag = tag_of(&s.tag, &s.template);
            item_quirks(&mut s.items);
        }
    }
}

/// The save's areas held whole, so that the quirks reach them: the areas the model reads from the base file are
/// taken in, each once.
fn with_areas(save: &mut Save) {
    let held: Vec<String> = save.areas.iter().map(|a| a.tag.clone()).collect();
    for tag in save.area_tags.clone() {
        if !held.iter().any(|h| h.eq_ignore_ascii_case(&tag))
            && let Some(a) = save.area(&tag)
        {
            save.areas.push(a);
        }
    }
}

/// The hero's level as the load screen shows it: properties.gda's row 15 (the level), base and modifier.
fn hero_level(save: &Save) -> Option<i32> {
    save.hero
        .stats
        .iter()
        .find(|s| s.property == 15)
        .map(|s| (s.base + s.modifier).round() as i32)
        .filter(|l| *l > 0)
}

/// The next free manual slot of a character's saves folder: `Slot_<n>` for the n after the highest there.
fn next_slot(saves: &Path) -> String {
    let highest = std::fs::read_dir(saves)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            e.file_name()
                .to_string_lossy()
                .strip_prefix("Slot_")?
                .parse::<u32>()
                .ok()
        })
        .max()
        .unwrap_or(0);
    format!("Slot_{}", highest + 1)
}

/// What a write made.
#[derive(Debug)]
pub struct Made {
    pub character: String,
    pub slot: String,
    pub folder: PathBuf,
    pub das: PathBuf,
    pub bytes: usize,
    pub written: daolib_sys::save::Written,
}

/// Writes `save` as a saved game of the original into a new slot folder. With a `base` (`<character>/<slot>`) it is laid
/// over that save's file and metadata, into the same character's saves; with none, over core's blank save and blank
/// metadata (`savegame::Blank`, `SaveMeta::Blank`), into the saves of `meta.character` under the first characters folder
/// (PARAGON_DOCUMENTS, else the profile). `slot` names the folder (a new name, never one that exists), else the next
/// `Slot_<n>`; `name` is the save's own name that the load screen shows; `meta` is what the load list shows of it.
pub fn write_slot(
    mut save: Save,
    base: Option<&str>,
    slot: Option<&str>,
    name: &str,
    deactivating: &dyn Fn(u32) -> bool,
    mut meta: Meta,
) -> Result<Made, String> {
    let (saves, base_das, character) = match base {
        Some(base) => {
            let das = find_save(base).ok_or_else(|| format!("no save {base} in the profile"))?;
            let saves = das
                .parent()
                .and_then(|f| f.parent())
                .ok_or("the base save has no character")?
                .to_path_buf();
            let character = saves
                .parent()
                .and_then(|c| c.file_name())
                .map(|c| c.to_string_lossy().into_owned())
                .ok_or("the base save has no character")?;
            (saves, Some(das), character)
        }
        None => {
            let characters = daolib_sys::save::characters_dirs()
                .into_iter()
                .next()
                .ok_or("no characters folder to save into")?;
            let character = remove_invalid_characters(&meta.character, "Hero");
            (characters.join(&character).join("Saves"), None, character)
        }
    };
    let slot = match slot {
        Some(s) => s.to_owned(),
        None => next_slot(&saves),
    };
    if slot.is_empty() || !slot.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(format!("{slot:?} is not a slot name: letters, digits, - and _"));
    }
    let folder = saves.join(&slot);
    if folder.exists() {
        return Err(format!("the slot {slot} exists: a write goes only to a new one"));
    }
    let base_folder = base_das.as_ref().and_then(|d| d.parent());
    let original = match &base_das {
        Some(das) => std::fs::read(das).map_err(|e| format!("{}: {e}", das.display()))?,
        None => daolib_sys::save::blank().map_err(|e| e.to_string())?,
    };
    with_areas(&mut save);
    quirks(&mut save, deactivating);
    let written = save.write_original(&original).map_err(|e| e.to_string())?;
    // The metadata: the base's through core's SaveMeta::Write with the time played, the hero's level and the save's name
    // set (the area name is the base's; the class, race and story ride along), or the blank's with all of it set.
    let met_path = match base_folder {
        Some(base_folder) => std::fs::read_dir(base_folder)
            .map_err(|e| e.to_string())?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .find(|p| p.to_string_lossy().to_ascii_lowercase().ends_with(".das.met")),
        None => None,
    };
    meta.seconds_played = save.seconds_played;
    meta.name = name.to_owned();
    if let Some(level) = hero_level(&save) {
        meta.level = level;
    }
    let met = match &met_path {
        Some(path) => {
            let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            let mut base_meta = Meta::parse(&bytes).map_err(|e| e.to_string())?;
            base_meta.seconds_played = meta.seconds_played;
            base_meta.name = meta.name.clone();
            base_meta.level = meta.level;
            base_meta.write(Some(&bytes)).map_err(|e| e.to_string())?
        }
        None => meta.write(None).map_err(|e| e.to_string())?,
    };
    // The folder is made new (create_dir fails if it appeared meanwhile), then the files.
    std::fs::create_dir_all(&saves).map_err(|e| format!("{}: {e}", saves.display()))?;
    std::fs::create_dir(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    // The base's file name, else the save's name with what a file name cannot hold dropped.
    let file: std::ffi::OsString = match &base_das {
        Some(das) => das.file_name().ok_or("the base save has no file name")?.to_owned(),
        None => format!("{}.das", remove_invalid_characters(name, "savegame")).into(),
    };
    let das = folder.join(&file);
    std::fs::write(&das, &written.bytes).map_err(|e| format!("{}: {e}", das.display()))?;
    let to = folder.join(format!("{}.met", file.to_string_lossy()));
    std::fs::write(&to, met).map_err(|e| format!("{}: {e}", to.display()))?;
    // The picture of the slot and the character's: the base's, which the load screen shows.
    if let Some(base_folder) = base_folder {
        for e in std::fs::read_dir(base_folder)
            .map_err(|e| e.to_string())?
            .filter_map(|e| e.ok())
        {
            let file = e.file_name().to_string_lossy().to_ascii_lowercase();
            if file == "screen.dds" || file.ends_with(".jpg") {
                let _ = std::fs::copy(e.path(), folder.join(e.file_name()));
            }
        }
    }
    Ok(Made {
        character,
        slot,
        folder,
        das,
        bytes: written.bytes.len(),
        written,
    })
}

/// `ECString::RemoveInvalidCharacters` (0x004C3CF0) with the engine's two
/// case-keeping calls (false, false, false): each character kept only if it is in `A-Za-z0-9` (set 0x00AF0300), so a
/// space, a mark and anything not ASCII is dropped and the case stays. The engine names a save's file with it, `savegame`
/// where nothing is left (`SaveGame::Write` 0x00646377), and a hero's folder, `Hero` (`SaveGame::MakeNewHeroFolderName`
/// 0x00645B15).
fn remove_invalid_characters(text: &str, fallback: &str) -> String {
    let kept: String = text.chars().filter(char::is_ascii_alphanumeric).collect();
    if kept.is_empty() { fallback.to_owned() } else { kept }
}

/// What the load list shows of the running game (the engine's `.das.met`, 0x00648110: the character, the area's name, the
/// class by property 27, the level by 15, the race and gender of the hero, the background by 37; `ui/saves.rs`
/// `write_meta` keeps the same for Paragon's own).
fn meta_of(world: &World) -> Meta {
    let script = world.resource::<crate::scripting::ScriptWorld>();
    let w = &script.0;
    let h = w.hero();
    let character = w
        .get(h)
        .map(|o| o.strings.get("name").cloned().unwrap_or_else(|| o.tag.clone()))
        .unwrap_or_default();
    #[cfg(feature = "gui")]
    let area = world
        .get_resource::<crate::ui::gui::SharedTree>()
        .map(|t| t.0.lock().unwrap().area.clone())
        .unwrap_or_default();
    #[cfg(not(feature = "gui"))]
    let area = String::new();
    Meta {
        area,
        character,
        name: String::new(),
        seconds_played: w.play_time() as i32,
        level: paragon_script::property(w, h, 15, 1) as i32,
        class: paragon_script::property(w, h, 27, 1) as i32,
        gender: w.get(h).and_then(|o| o.state.get("gender").copied()).unwrap_or(0),
        race: w.get(h).and_then(|o| o.state.get("race").copied()).unwrap_or(0),
        background: paragon_script::property(w, h, 37, 1) as i32,
    }
}

/// The running game written as a save of the original: over `base`, else (`base` none, and the game not loaded from a save
/// of the original, or `blank`) over core's blank save.
pub fn save_original(
    world: &mut World,
    base: Option<&str>,
    slot: Option<&str>,
    name: &str,
    blank: bool,
) -> Result<Made, String> {
    let (save, _) = crate::save::capture::capture_game(world)?;
    let base = match base {
        Some(b) => Some(b.to_owned()),
        None if blank => None,
        None => world
            .get_resource::<crate::save::savegame::LoadedGame>()
            .map(|l| l.name.clone())
            .filter(|n| !n.starts_with("paragon:") && !n.ends_with(".json")),
    };
    let meta = meta_of(world);
    let script = &world.resource::<crate::scripting::ScriptWorld>().0;
    let deactivating = |id: u32| script.get(id).is_some_and(|o| o.deactivating);
    write_slot(save, base.as_deref(), slot, name, &deactivating, meta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use daolib_sys::save::{SavedArea, SavedPlaceable};

    #[test]
    fn a_tag_equal_to_the_template_is_saved_empty() {
        assert_eq!(tag_of("GEN00FL_Alistair", "gen00fl_alistair"), "");
        assert_eq!(tag_of("alistair", "gen00fl_alistair"), "alistair");
    }

    #[test]
    fn a_deactivating_object_is_saved_inactive_and_an_equal_tag_empty() {
        let mut save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            0,
            0,
        );
        save.hero = SavedCreature {
            id: 1,
            template: "default_player".into(),
            tag: "player".into(),
            active: true,
            ..Default::default()
        };
        let mut area = SavedArea::default();
        area.placeables.push(SavedPlaceable {
            id: 2,
            template: "plc_a".into(),
            tag: "plc_a".into(),
            active: true,
            ..Default::default()
        });
        area.placeables.push(SavedPlaceable {
            id: 3,
            template: "plc_b".into(),
            tag: "door".into(),
            active: true,
            ..Default::default()
        });
        save.areas.push(area);
        quirks(&mut save, &|id| id == 3);
        assert_eq!(save.hero.tag, "player");
        assert!(save.hero.active);
        let p = &save.areas[0].placeables;
        assert_eq!((p[0].tag.as_str(), p[0].active), ("", true));
        assert_eq!((p[1].tag.as_str(), p[1].active), ("door", false));
    }

    #[test]
    fn names_keep_only_ascii_letters_and_digits() {
        assert_eq!(remove_invalid_characters("Blank two", "savegame"), "Blanktwo");
        assert_eq!(remove_invalid_characters("Lyna's save #3!", "savegame"), "Lynassave3");
        assert_eq!(remove_invalid_characters("..", "savegame"), "savegame");
        assert_eq!(remove_invalid_characters("", "Hero"), "Hero");
    }

    /// A save written over core's blank holds the hero, the party's id and an area as given, and reads back.
    #[test]
    fn a_save_over_the_blank_reads_back() {
        let mut save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            0,
            0,
        );
        save.hero = SavedCreature {
            id: 4,
            template: "default_player".into(),
            tag: "player".into(),
            name: Some("Lyna".into()),
            active: true,
            ..Default::default()
        };
        save.party.id = 3;
        let area = SavedArea {
            tag: "bhn100ar_castle_cousland".into(),
            id: 9,
            ..Default::default()
        };
        save.areas.push(area);
        let blank = daolib_sys::save::blank().expect("core makes a blank");
        let written = save.write_original(&blank).expect("written");
        let back = Save::parse(&written.bytes).expect("reads");
        assert_eq!(back.hero.template, "default_player");
        assert_eq!(back.hero.name.as_deref(), Some("Lyna"));
        assert_eq!(back.party.id, 3);
        assert_eq!(back.area_tags, vec!["bhn100ar_castle_cousland".to_owned()]);
    }

    #[test]
    fn the_next_slot_follows_the_highest() {
        let dir = std::env::temp_dir().join(format!("paragon-slots-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Slot_2")).unwrap();
        std::fs::create_dir_all(dir.join("Slot_10")).unwrap();
        std::fs::create_dir_all(dir.join("AutoSave_1")).unwrap();
        assert_eq!(next_slot(&dir), "Slot_11");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
