use super::slot::next_slot;
use super::{Made, Target, make_new_hero_folder_name, quirks, write_slot};
use paragon_formats::save::{Meta, Save, SavedCreature};
use std::path::{Path, PathBuf};

use crate::save::test_support::{empty_save, hero_save, saved_hero};
use paragon_formats::save::{SavedArea, SavedMusic, SavedPlaceable, SavedSound, SavedTrigger};

#[test]
fn a_deactivating_object_is_saved_inactive_and_an_equal_tag_empty() {
    let mut save = empty_save();
    save.hero = Some(saved_hero(1));
    let mut area = SavedArea::default();
    area.placeables.push(SavedPlaceable {
        id: Some(2),
        template: Some("plc_a".into()),
        tag: Some("plc_a".into()),
        active: Some(true),
        ..Default::default()
    });
    area.placeables.push(SavedPlaceable {
        id: Some(3),
        template: Some("plc_b".into()),
        tag: Some("door".into()),
        active: Some(true),
        ..Default::default()
    });
    save.areas.push(area);
    quirks(&mut save, &|id| id == 3);
    assert_eq!(save.hero.as_ref().unwrap().tag.as_deref(), Some("player"));
    assert_eq!(save.hero.as_ref().unwrap().active, Some(true));
    let p = &save.areas[0].placeables;
    assert_eq!((p[0].tag.as_deref(), p[0].active), (Some(""), Some(true)));
    assert_eq!((p[1].tag.as_deref(), p[1].active), (Some("door"), Some(false)));
}

/// `CCObject::SaveToStruct` (0x00697EE0) compares the tag with the resref by `std::operator==` (0x004C0DE0 at
/// 0x00698197), which minds case: a tag differing from its template only in case is written whole, on every kind.
#[test]
fn save_to_struct_0x00697ee0_writes_a_tag_differing_from_the_template_in_case() {
    let mut save = empty_save();
    save.hero = Some(SavedCreature {
        id: Some(1),
        template: Some("gen00fl_alistair".into()),
        tag: Some("GEN00FL_Alistair".into()),
        ..Default::default()
    });
    let mut area = SavedArea::default();
    area.placeables.push(SavedPlaceable {
        id: Some(2),
        template: Some("plc_a".into()),
        tag: Some("PLC_A".into()),
        ..Default::default()
    });
    save.areas.push(area);
    quirks(&mut save, &|_| false);
    assert_eq!(save.hero.as_ref().unwrap().tag.as_deref(), Some("GEN00FL_Alistair"));
    assert_eq!(save.areas[0].placeables[0].tag.as_deref(), Some("PLC_A"));
}

/// A save written over core's blank holds the hero, the party's id and an area as given, and reads back.
#[test]
fn a_save_over_the_blank_reads_back() {
    let mut save = hero_save();
    save.hero.as_mut().unwrap().name = Some("Lyna".into());
    save.party.as_mut().unwrap().id = 3;
    let area = SavedArea {
        tag: "bhn100ar_castle_cousland".into(),
        id: 9,
        ..Default::default()
    };
    save.areas.push(area);
    let (_, back) = over_blank(&save);
    assert_eq!(back.hero.as_ref().unwrap().template.as_deref(), Some("default_player"));
    assert_eq!(back.hero.as_ref().unwrap().name.as_deref(), Some("Lyna"));
    assert_eq!(back.party.as_ref().unwrap().id, 3);
    assert_eq!(back.area_tags().collect::<Vec<_>>(), vec!["bhn100ar_castle_cousland"]);
}

/// The cheat byte of the version struct (16007, SetCheatUsedFlag 0x00643570) is written into the original's format
/// and read back; a save written without it reads without (a save of the original that never had a cheat used).
#[test]
fn the_cheat_flag_is_written_into_the_saved_game_and_read_back() {
    let mut save = hero_save();
    let blank = paragon_formats::save::blank();
    let plain = save.write_original(&blank).expect("written");
    assert!(!crate::savegame::parse(&plain.bytes).expect("reads").version.cheat_used);
    save.version.cheat_used = true;
    let cheated = save.write_original(&blank).expect("written");
    let back = crate::savegame::parse(&cheated.bytes).expect("reads");
    assert!(back.version.cheat_used);
    // Written again over the file that has it, the model read from it still has it: a load then a save keeps the
    // flag.
    let again = back.write_original(&cheated.bytes).expect("written");
    assert!(crate::savegame::parse(&again.bytes).expect("reads").version.cheat_used);
}

/// The player's map zoom and legend (PLYR's 16295 and 16296, which `LoadFromSavegame` 0x0069DBB0 reads at
/// 0x0069DC81 and 0x0069DCB1) are written into the original's format and read back as the player left them.
#[test]
fn the_players_map_settings_are_written_into_the_saved_game_and_read_back() {
    let mut save = hero_save();
    save.map_zoom = Some(0.25);
    save.map_legend = Some(true);
    let (_, back) = over_blank(&save);
    assert_eq!((back.map_zoom, back.map_legend), (Some(0.25), Some(true)));
}

/// A save written with no cheat used, read and written again over itself, is the same bytes: the cheat byte adds
/// nothing vanilla would not have. Core sets the field only where the file's VERS has it (`Writer::Set` finds the
/// label in the shape first, as `ForScript_SetCheatUsedFlag` 0x00643570 asks `HasField`), so a file without it is
/// left without.
#[test]
fn a_save_without_a_cheat_used_is_rewritten_byte_for_byte() {
    let (first, back) = over_blank(&hero_save());
    assert!(!back.version.cheat_used);
    let second = back.write_original(&first).expect("written");
    assert!(first == second.bytes, "the rewrite changed the file");
}

/// `save` written over core's blank: the file's bytes, and the save read back from them.
fn over_blank(save: &Save) -> (Vec<u8>, Save) {
    let blank = paragon_formats::save::blank();
    let bytes = save.write_original(&blank).expect("written").bytes;
    let back = crate::savegame::parse(&bytes).expect("reads");
    (bytes, back)
}

/// A slot is built beside the old one and swapped in: a second write to it is refused and leaves the first as it
/// was, a replacing one swaps it, and no staging folder is left either way.
#[test]
fn a_slot_is_swapped_in_and_one_that_exists_is_not_touched() {
    let dir = std::env::temp_dir().join(format!("paragon-write-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let write = |name: &str, replace: bool| write_with(&dir, name, Meta::default(), replace, Some("TestHero"));
    let first = write("First", false).expect("written");
    assert_eq!(first.character, "TestHero");
    let before = std::fs::read(&first.das).unwrap();
    assert!(write("Second", false).is_err());
    assert_eq!(
        std::fs::read(&first.das).unwrap(),
        before,
        "a refused write leaves the slot"
    );
    let second = write("Second", true).expect("replaced");
    assert!(second.das.ends_with("Second.das") && second.das.is_file());
    assert!(!first.das.exists(), "the old file went with the old slot");
    let saves = dir.join("TestHero").join("Saves");
    let left: Vec<String> = std::fs::read_dir(&saves)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, vec!["Slot_1".to_owned()]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A characters folder of its own for one test, empty.
fn scratch(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("paragon-sgw-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `write_slot` into `characters` as `save_own` writes, the hero folder `TestHero`, slot `Slot_1`.
fn write_own(characters: &Path, name: &str) -> Result<Made, String> {
    write_with(characters, name, Meta::default(), true, Some("TestHero"))
}

/// `write_slot` of [`hero_save`] into `characters`, slot `Slot_1`, with `meta` for the character "Test Hero",
/// replacing a slot there where `replace` is set, into the hero folder `hero_folder`.
fn write_with(
    characters: &Path,
    name: &str,
    meta: Meta,
    replace: bool,
    hero_folder: Option<&str>,
) -> Result<Made, String> {
    let meta = Meta {
        character: "Test Hero".into(),
        ..meta
    };
    let target = Target {
        characters: Some(characters),
        replace,
        hero_folder,
        ..Target::default()
    };
    write_slot(hero_save(), None, Some("Slot_1"), name, &|_| false, meta, &target)
}

/// `SaveGame::CreateSlotFolder` 0x006460E0 names the hero folder (0x0064612D) before the slot's folder is made
/// (0x0064616A): a write into a characters folder names none itself, and one given no name is refused with nothing
/// made.
#[test]
fn create_slot_folder_0x006460e0_a_write_into_a_characters_folder_names_no_hero_folder() {
    let dir = scratch("unnamed");
    assert!(write_with(&dir, "Name", Meta::default(), true, None).is_err());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `SaveGame::Write` (0x00646280): where the slot folder cannot be made (`CreateSlotFolder` false, 0x0064634F)
/// nothing is written: no `.das`, no `.met`, no picture.
#[test]
fn save_game_write_0x00646280_writes_nothing_where_the_slot_folder_cannot_be_made() {
    let dir = scratch("nofolder");
    // The characters folder is a file: no folder can be made under it.
    let blocked = dir.join("Characters");
    std::fs::write(&blocked, b"x").unwrap();
    assert!(write_own(&blocked, "Camp").is_err());
    assert_eq!(std::fs::read(&blocked).unwrap(), b"x");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "nothing else made");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 0x0064637C to 0x0064647A, 0x006464C0 to 0x0064650E: the save's bytes whole in `<slot>\<name cleaned>.das`, the
/// metadata's whole in `<that>.met` beside it.
#[test]
fn save_game_write_0x00646280_writes_the_das_and_its_met_whole_in_the_slot() {
    let dir = scratch("files");
    let made = write_own(&dir, "Before: the tower!").expect("written");
    let folder = dir.join("TestHero").join("Saves").join("Slot_1");
    assert_eq!(made.folder, folder);
    assert_eq!(made.das, folder.join("Beforethetower.das"));
    assert_eq!(std::fs::read(&made.das).unwrap(), made.written.bytes);
    let met = std::fs::read(folder.join("Beforethetower.das.met")).expect("the .met beside it");
    let meta = crate::savegame::meta(&met).expect("the metadata reads");
    assert_eq!(meta.name, "Before: the tower!");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `WriteMetadata` (0x00648110) makes the metadata fresh (`CreateMetaFile` 0x00648050) and sets the level and the
/// area from the game alone: the `.met` holds the level and area name the game gave, the save's own stats not
/// asked.
#[test]
fn write_metadata_0x00648110_writes_the_games_level_and_area_into_a_fresh_file() {
    let dir = scratch("meta");
    let meta = Meta {
        area: "Lothering".into(),
        level: 7,
        ..Default::default()
    };
    let made = write_with(&dir, "Camp", meta, true, Some("TestHero")).expect("written");
    let met = std::fs::read(made.folder.join("Camp.das.met")).expect("the .met beside it");
    let meta = crate::savegame::meta(&met).expect("the metadata reads");
    assert_eq!((meta.level, meta.area.as_str()), (7, "Lothering"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 0x00646386: a save with no name (an autosave's, a quicksave's) is `savegame.das`.
#[test]
fn save_game_write_0x00646280_names_a_save_without_a_name_savegame() {
    let dir = scratch("nameless");
    let made = write_own(&dir, "").expect("written");
    assert!(
        made.das
            .ends_with(format!("{}.das", paragon_core::gui::panels::saves::SAVE_FILE_FALLBACK))
    );
    assert!(made.das.is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 0x00646549 to 0x00646607: the hero's picture `<characters>\<hero>\<hero>.jpg` is copied into the slot as
/// `<hero>.jpg`, over the one a save before left there (`failIfExists` 0, 0x006465F5).
#[test]
fn save_game_write_0x00646280_copies_the_heros_picture_into_the_slot_over_an_old_one() {
    let dir = scratch("picture");
    let hero = dir.join("TestHero");
    std::fs::create_dir_all(&hero).unwrap();
    std::fs::write(hero.join("TestHero.jpg"), b"first").unwrap();
    let made = write_own(&dir, "Camp").expect("written");
    assert_eq!(std::fs::read(made.folder.join("TestHero.jpg")).unwrap(), b"first");
    std::fs::write(hero.join("TestHero.jpg"), b"second").unwrap();
    let made = write_own(&dir, "Camp").expect("written again");
    assert_eq!(std::fs::read(made.folder.join("TestHero.jpg")).unwrap(), b"second");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 0x0064660C: the picture's copy is not looked at: a hero with no picture leaves the save written, the slot
/// holding the `.das` and `.met` alone.
#[test]
fn save_game_write_0x00646280_keeps_the_save_where_the_hero_has_no_picture() {
    let dir = scratch("nopicture");
    let made = write_own(&dir, "Camp").expect("written");
    assert!(made.das.is_file());
    let mut files: Vec<String> = std::fs::read_dir(&made.folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    assert_eq!(files, ["Camp.das", "Camp.das.met"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 0x00646460 and 0x00646622: the save is marked last played only once it is written. `save_own` marks it after
/// `write_slot` answers a slot (`remember_played` after the `?`), so a write that answers an error, with nothing on
/// the disk, marks nothing; one that answers a slot answers the character and slot of the `.das` it wrote, which
/// the mark names.
#[test]
fn save_game_write_0x00646280_answers_the_slot_it_marks_played_only_once_written() {
    let dir = scratch("played");
    let blocked = dir.join("Blocked");
    std::fs::write(&blocked, b"x").unwrap();
    assert!(write_own(&blocked, "Camp").is_err());
    let made = write_own(&dir, "Camp").expect("written");
    assert!(made.das.is_file());
    assert_eq!(
        made.das,
        dir.join(&made.character)
            .join("Saves")
            .join(&made.slot)
            .join("Camp.das")
    );
    assert_eq!((made.character.as_str(), made.slot.as_str()), ("TestHero", "Slot_1"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// `SaveGame::MakeNewHeroFolderName` 0x00645A60: a name is free where its folder is not there, or has no `Saves`
/// and no `.gff`; else 1, 2, ... follow the cleaned name.
#[test]
fn make_new_hero_folder_name_counts_up_past_a_character_that_has_saves() {
    let dir = std::env::temp_dir().join(format!("paragon-hero-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(make_new_hero_folder_name(&dir, "Ana Maria"), "AnaMaria");
    std::fs::create_dir_all(dir.join("AnaMaria").join("Saves")).unwrap();
    assert_eq!(make_new_hero_folder_name(&dir, "Ana Maria"), "AnaMaria1");
    std::fs::create_dir_all(dir.join("AnaMaria1")).unwrap();
    assert_eq!(
        make_new_hero_folder_name(&dir, "Ana Maria"),
        "AnaMaria1",
        "no Saves, no .gff: free"
    );
    std::fs::write(dir.join("AnaMaria1").join("x.gff"), b"").unwrap();
    assert_eq!(make_new_hero_folder_name(&dir, "Ana Maria"), "AnaMaria2");
    assert_eq!(make_new_hero_folder_name(&dir, "!!"), "Hero");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `GatherSaves` 0x006D0A50: the lowest manual slot from 1 no `Slot_` folder holding a save has; an autosave's folder
/// takes none.
#[test]
fn the_next_slot_is_the_lowest_free() {
    let dir = std::env::temp_dir().join(format!("paragon-slots-{}", std::process::id()));
    for slot in ["Slot_1", "Slot_10", "AutoSave_2"] {
        std::fs::create_dir_all(dir.join(slot)).unwrap();
        std::fs::write(dir.join(slot).join("a.das"), b"save").unwrap();
    }
    assert_eq!(next_slot(&dir, false), "Slot_2");
    let _ = std::fs::remove_dir_all(&dir);
}

fn sound(tag: &str, active: bool) -> SavedSound {
    SavedSound {
        tag: tag.into(),
        event: format!("global_amb_wal/3d_placeables/{tag}"),
        position: [1.0, 2.0, 3.0],
        orientation: [0.0, 0.0, 0.0, 1.0],
        active,
        volume: -4.0,
        fade_out_ms: 100,
        max_distance_mult: 0.8,
        cone_inside: 360.0,
        cone_outside: 360.0,
        cone_volume: 1.0,
        priority: 221,
        ..Default::default()
    }
}

fn audio_save() -> Save {
    let mut save = hero_save();
    save.areas.push(SavedArea {
        tag: "tst100ar_audio".into(),
        id: 9,
        sound_objects: vec![sound("amb_a", true), sound("amb_b", false)],
        triggers: vec![
            SavedTrigger {
                id: Some(0x7F00_0001),
                kind: "TRAV".into(),
                tag: Some("sounds_region".into()),
                reverb: Some("cave".into()),
                sounds: vec![sound("in_region", true)],
                ..Default::default()
            },
            SavedTrigger {
                id: Some(0x7F00_0002),
                kind: "TRAM".into(),
                tag: Some("music_region".into()),
                music: Some(SavedMusic {
                    enter_state: Some(3),
                    exit_state: Some(1),
                    enter_delay_s: Some(0.5),
                    exit_delay_s: Some(2.0),
                }),
                ..Default::default()
            },
        ],
        ..Default::default()
    });
    save
}

/// A sound object's Active flag a script changed, a region's reverb preset and sound list and a music region's
/// states and delays survive a `.das` written and read again (SND1 writer 0x007C2970, TRAR 0x0079A450, TRAV
/// 0x0079A600, TRAM 0x00799FA0): a rewrite with nothing changed is the same bytes, and a changed Active and reverb
/// reach the file.
#[test]
fn a_sound_objects_active_flag_and_the_audio_regions_survive_a_das() {
    let (first, back) = over_blank(&audio_save());
    let area = back.area("tst100ar_audio").expect("the area");
    let flags: Vec<(&str, bool)> = area.sound_objects.iter().map(|s| (s.tag.as_str(), s.active)).collect();
    assert_eq!(flags, [("amb_a", true), ("amb_b", false)]);
    assert_eq!(area.sound_objects[0].priority, 221);
    let region = area
        .triggers
        .iter()
        .find(|t| t.tag.as_deref() == Some("sounds_region"))
        .expect("sounds region");
    assert_eq!((region.kind.as_str(), region.reverb.as_deref()), ("TRAV", Some("cave")));
    assert_eq!(region.sounds.len(), 1);
    let music = area
        .triggers
        .iter()
        .find(|t| t.tag.as_deref() == Some("music_region"))
        .expect("music region");
    assert_eq!(
        music.music.map(|m| (m.enter_state, m.exit_state)),
        Some((Some(3), Some(1)))
    );
    assert_eq!(music.music.and_then(|m| m.enter_delay_s), Some(0.5));
    // Nothing changed: the same bytes.
    let same = back.write_original(&first).expect("written");
    assert!(same.bytes == first, "an unchanged rewrite changed the file");
    // A script's ActivateSoundByTag and a changed preset.
    let mut area = back.area("tst100ar_audio").expect("area").clone();
    area.sound_objects[1].active = true;
    area.triggers[0].reverb = Some("hall".into());
    let mut changed = back;
    let held = changed
        .areas
        .iter_mut()
        .find(|a| a.tag == "tst100ar_audio")
        .expect("the area is held");
    *held = area;
    let second = changed.write_original(&first).expect("written");
    let parsed = crate::savegame::parse(&second.bytes).expect("reads");
    let area = parsed.area("tst100ar_audio").expect("area");
    assert!(area.sound_objects.iter().all(|s| s.active));
    let region = area
        .triggers
        .iter()
        .find(|t| t.tag.as_deref() == Some("sounds_region"))
        .expect("sounds region");
    assert_eq!(region.reverb.as_deref(), Some("hall"));
    assert_eq!(area.sound_objects.len(), 2, "no sound was made or lost by the change");
}

/// The one sound object `s` of an area, as a `.das` written over a blank and read again holds it (the SND1 struct
/// the writer 0x007C2970 fills).
fn sound_back(s: SavedSound) -> SavedSound {
    let mut save = hero_save();
    save.areas.push(SavedArea {
        tag: "tst200ar_sound".into(),
        id: 9,
        sound_objects: vec![s],
        ..Default::default()
    });
    let (_, back) = over_blank(&save);
    let area = back.area("tst200ar_sound").expect("the area");
    assert_eq!(area.sound_objects.len(), 1);
    area.sound_objects[0].clone()
}

/// The SND1 writer (0x007C2970) writes each of a sound object's fields so that it reads back, one row a field and a
/// value of it.
#[test]
fn save_to_struct_0x007c2970_writes_each_field() {
    type Row = (&'static str, fn(&mut SavedSound), fn(&SavedSound) -> bool);
    let rows: [Row; 14] = [
        (
            "the object's own fields first (CCObject::SaveToStruct 0x00697EE0): its id is kept",
            |s| s.id = 0x1234,
            |s| s.id == 0x1234,
        ),
        (
            "0x4204 (SoundTag) is the object's tag as it stands",
            |s| s.tag = "amb_cave_drip".into(),
            |s| s.tag == "amb_cave_drip",
        ),
        (
            "0x4205 is the Active byte as an int, 1 or 0: 1",
            |s| s.active = true,
            |s| s.active,
        ),
        ("0x4205: 0", |s| s.active = false, |s| !s.active),
        (
            "0x4206 (SoundName) is the event's path",
            |s| s.event = "global_amb/wind/gust".into(),
            |s| s.event == "global_amb/wind/gust",
        ),
        (
            "0x4207-0x4209 are the position's x, y and z, each its own",
            |s| s.position = [10.5, -20.25, 3.75],
            |s| s.position == [10.5, -20.25, 3.75],
        ),
        (
            "0x420A-0x420C are the orientation's x, y and z, each its own",
            |s| s.orientation = [0.25, 0.5, 0.75, 1.0],
            |s| s.orientation[..3] == [0.25, 0.5, 0.75],
        ),
        (
            "0x420D, the orientation's w, is written as 1.0 whatever the object holds (FLD1 at 0x007C2A32)",
            |s| s.orientation = [0.0, 0.0, 0.6, 0.8],
            |s| s.orientation == [0.0, 0.0, 0.6, 1.0],
        ),
        (
            "0x420E and 0x420F are the volume and the pitch",
            |s| (s.volume, s.pitch) = (-6.5, 1.25),
            |s| (s.volume, s.pitch) == (-6.5, 1.25),
        ),
        (
            "0x4210 and 0x4211 are the fade-in and fade-out in ms, as ints",
            |s| (s.fade_in_ms, s.fade_out_ms) = (250, 1500),
            |s| (s.fade_in_ms, s.fade_out_ms) == (250, 1500),
        ),
        (
            "0x4212-0x4215 are the max distance multiplier and the cone's inside, outside and volume, each its own",
            |s| (s.max_distance_mult, s.cone_inside, s.cone_outside, s.cone_volume) = (1.5, 90.0, 180.0, 0.25),
            |s| (s.max_distance_mult, s.cone_inside, s.cone_outside, s.cone_volume) == (1.5, 90.0, 180.0, 0.25),
        ),
        ("0x4216 is the priority", |s| s.priority = 77, |s| s.priority == 77),
        (
            "0x4217 is the Occludable byte as an int, 1 or 0: 1",
            |s| s.occludable = true,
            |s| s.occludable,
        ),
        ("0x4217: 0", |s| s.occludable = false, |s| !s.occludable),
    ];
    for (case, set, check) in rows {
        let mut s = sound("amb", true);
        set(&mut s);
        assert!(check(&sound_back(s)), "{case}");
    }
}

#[test]
fn auto_slot_allocation_respects_mixed_case_slot_and_enforces_create_only() {
    let dir = scratch("mixed-case-slot");
    let saves = dir.join("TestHero").join("Saves");
    let lower = saves.join("slot_1");
    std::fs::create_dir_all(&lower).unwrap();
    std::fs::write(lower.join("original.das"), b"keep-me").unwrap();

    // Even when `replace` is true, an auto-allocated (`slot: None`) save must pick Slot_2 and never overwrite `slot_1`.
    let target = Target {
        characters: Some(&dir),
        replace: true,
        hero_folder: Some("TestHero"),
        ..Target::default()
    };
    let made = write_slot(
        hero_save(),
        None,
        None,
        "AutoAlloc",
        &|_| false,
        Meta::default(),
        &target,
    )
    .unwrap();
    assert_eq!(made.slot, "Slot_2");
    assert_eq!(std::fs::read(lower.join("original.das")).unwrap(), b"keep-me");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn concurrent_create_only_and_auto_allocated_writes_do_not_collide_or_overwrite() {
    use std::sync::{Arc, Barrier};

    // 1. Concurrent auto-allocated saves must land in distinct slots without clobbering staging dirs.
    let dir = scratch("concurrent-auto");
    let barrier = Arc::new(Barrier::new(4));
    let mut handles = Vec::new();
    for i in 0..4 {
        let dir = dir.clone();
        let barrier = barrier.clone();
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            let target = Target {
                characters: Some(&dir),
                replace: false,
                hero_folder: Some("TestHero"),
                ..Target::default()
            };
            write_slot(
                hero_save(),
                None,
                None,
                &format!("Save{i}"),
                &|_| false,
                Meta::default(),
                &target,
            )
            .map(|m| m.slot)
        }));
    }
    let mut slots: Vec<String> = handles.into_iter().map(|h| h.join().unwrap().unwrap()).collect();
    slots.sort();
    assert_eq!(slots, ["Slot_1", "Slot_2", "Slot_3", "Slot_4"]);
    let _ = std::fs::remove_dir_all(&dir);

    // 2. Concurrent explicit create-only writes to the same slot must let exactly one succeed.
    let dir = scratch("concurrent-create-only");
    let barrier = Arc::new(Barrier::new(4));
    let mut handles = Vec::new();
    for i in 0..4 {
        let dir = dir.clone();
        let barrier = barrier.clone();
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            let target = Target {
                characters: Some(&dir),
                replace: false,
                hero_folder: Some("TestHero"),
                ..Target::default()
            };
            write_slot(
                hero_save(),
                None,
                Some("Slot_1"),
                &format!("Winner{i}"),
                &|_| false,
                Meta::default(),
                &target,
            )
        }));
    }
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    let successes: Vec<_> = results.into_iter().filter_map(Result::ok).collect();
    assert_eq!(successes.len(), 1, "exactly one create-only writer may publish Slot_1");
    assert!(successes[0].das.is_file(), "winner's .das remains intact");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn interrupted_overwrite_recovers_backup_before_allocation_or_retry() {
    let dir = scratch("interrupted-recovery");
    let saves = dir.join("TestHero").join("Saves");

    // Simulate a crash right after moving Slot_1 into `.staging/backup.Slot_1` and before publishing the new copy.
    let backup = saves.join(".staging").join("backup.Slot_1");
    std::fs::create_dir_all(&backup).unwrap();
    std::fs::write(backup.join("Good.das"), b"precious-save").unwrap();

    // An auto-allocated write must first restore Slot_1 from backup and allocate Slot_2 — never deleting the backup!
    let target = Target {
        characters: Some(&dir),
        replace: false,
        hero_folder: Some("TestHero"),
        ..Target::default()
    };
    let made = write_slot(hero_save(), None, None, "Retry", &|_| false, Meta::default(), &target).unwrap();
    assert_eq!(made.slot, "Slot_2");
    assert_eq!(
        std::fs::read(saves.join("Slot_1").join("Good.das")).unwrap(),
        b"precious-save",
        "interrupted backup was restored before slot allocation"
    );

    // Also verify legacy `<slot>.old` recovery and `<slot>.new` cleanup.
    let legacy_old = saves.join("Slot_3.old");
    let legacy_new = saves.join("Slot_3.new");
    std::fs::create_dir_all(&legacy_old).unwrap();
    std::fs::write(legacy_old.join("Legacy.das"), b"legacy-good").unwrap();
    std::fs::create_dir_all(&legacy_new).unwrap();
    std::fs::write(legacy_new.join("Partial.das"), b"partial").unwrap();

    super::recover_saves_dir(&saves);
    assert_eq!(
        std::fs::read(saves.join("Slot_3").join("Legacy.das")).unwrap(),
        b"legacy-good"
    );
    assert!(!legacy_old.exists());
    assert!(!legacy_new.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cosave_sidecar_is_staged_and_replaced_atomically_with_slot() {
    let dir = scratch("atomic-cosave");
    let payload = br#"{"turn_based":{"mode":"tactical"}}"#;
    let target = Target {
        characters: Some(&dir),
        replace: true,
        hero_folder: Some("TestHero"),
        cosave: Some(payload),
        ..Target::default()
    };
    let made = write_slot(
        hero_save(),
        None,
        Some("Slot_1"),
        "Camp",
        &|_| false,
        Meta::default(),
        &target,
    )
    .unwrap();
    let sidecar = made.folder.join("Camp.das.cosave.json");
    assert_eq!(std::fs::read(&sidecar).unwrap(), payload);

    // Overwriting the slot with no mod cosave atomically removes any stale sidecar.
    let target_empty = Target {
        characters: Some(&dir),
        replace: true,
        hero_folder: Some("TestHero"),
        cosave: None,
        ..Target::default()
    };
    let made2 = write_slot(
        hero_save(),
        None,
        Some("Slot_1"),
        "Camp",
        &|_| false,
        Meta::default(),
        &target_empty,
    )
    .unwrap();
    assert!(!made2.folder.join("Camp.das.cosave.json").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn recover_saves_dir_restores_valid_backup_over_truncated_live_and_cleans_dead_pid_staging() {
    let dir = scratch("safe-recovery");
    let saves = dir.join("TestHero").join("Saves");
    let staging = saves.join(".staging");
    let valid_das = paragon_formats::save::blank();

    // 1. Live slot has a truncated/corrupt `.das`, backup has a valid GFF4 `SAVE` -> backup must replace live!
    let live_corrupt = saves.join("Slot_1");
    let backup_valid = staging.join("backup.Slot_1");
    std::fs::create_dir_all(&live_corrupt).unwrap();
    std::fs::create_dir_all(&backup_valid).unwrap();
    std::fs::write(live_corrupt.join("Bad.das"), b"GFF truncated").unwrap();
    std::fs::write(backup_valid.join("Good.das"), &valid_das).unwrap();

    // 2. Live slot is corrupt AND backup is also corrupt -> preserve BOTH (never delete live blindly).
    let live_bad2 = saves.join("Slot_2");
    let backup_bad2 = staging.join("backup.Slot_2");
    std::fs::create_dir_all(&live_bad2).unwrap();
    std::fs::create_dir_all(&backup_bad2).unwrap();
    std::fs::write(live_bad2.join("Bad.das"), b"corrupt1").unwrap();
    std::fs::write(backup_bad2.join("Bad.das"), b"corrupt2").unwrap();

    // 3. Dead-PID staging directory is cleaned up while current-PID staging directory is preserved.
    let dead_pid = std::process::id().wrapping_add(1);
    let dead_stage = staging.join(format!("stage-{dead_pid}-99"));
    let live_stage = staging.join(format!("stage-{}-100", std::process::id()));
    std::fs::create_dir_all(&dead_stage).unwrap();
    std::fs::write(dead_stage.join("Partial.das"), b"abandoned").unwrap();
    std::fs::create_dir_all(&live_stage).unwrap();
    std::fs::write(live_stage.join("Active.das"), b"in-flight").unwrap();

    super::recover_saves_dir(&saves);

    assert_eq!(std::fs::read(saves.join("Slot_1").join("Good.das")).unwrap(), valid_das);
    assert!(!backup_valid.exists());
    assert!(
        live_bad2.join("Bad.das").is_file(),
        "corrupt live preserved when backup invalid"
    );
    assert!(
        backup_bad2.join("Bad.das").is_file(),
        "corrupt backup preserved when both invalid"
    );
    assert!(!dead_stage.exists(), "dead-PID staging dir reclaimed");
    assert!(
        live_stage.join("Active.das").is_file(),
        "current-PID staging dir preserved"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn write_slot_preserves_meta_story_inactive_placeable_inline_name_and_id_pools() {
    let dir = scratch("story-pools-name");
    let blank = paragon_formats::save::blank();

    // First save: an inactive area with a placeable carrying an inline display name, plus all 3 ID pools.
    let mut base_save = hero_save();
    base_save.id_pools = vec![(0, 100), (1, 200), (2, 300)];
    base_save.areas.push(SavedArea {
        tag: "inactive_area".into(),
        id: 10,
        whole: true,
        placeables: vec![SavedPlaceable {
            id: Some(50),
            template: Some("plc_chest".into()),
            tag: Some("chest_custom".into()),
            name_strref: None,
            name_text: Some("Ornate Relic Chest".into()),
            ..Default::default()
        }],
        ..Default::default()
    });
    let first_bytes = base_save.write_original(&blank).expect("first").bytes;

    // Resave over `first_bytes` with updated seconds_played and advanced ID pools 1 & 2.
    let mut resaved = crate::savegame::parse(&first_bytes).expect("parse first");
    resaved.seconds_played = 42;
    resaved.id_pools = vec![(0, 105), (1, 250), (2, 390)];
    let second_bytes = resaved.write_original(&first_bytes).expect("resave").bytes;
    let back = crate::savegame::parse(&second_bytes).expect("parse second");

    let area = back.area("inactive_area").expect("inactive area");
    assert_eq!(area.placeables[0].name_text.as_deref(), Some("Ornate Relic Chest"));
    assert_eq!(back.id_pools, vec![(0, 105), (1, 250), (2, 390)]);

    // Meta::write(None) preserves non-empty story text on newly written slots.
    let meta = Meta {
        area: "Ostagar".into(),
        character: "Warden".into(),
        story: "The Joining awaits at Ostagar.".into(),
        level: 3,
        ..Default::default()
    };
    let made = write_with(&dir, "StorySlot", meta, true, Some("TestHero")).expect("write_slot");
    let met_bytes = std::fs::read(made.folder.join("StorySlot.das.met")).expect("met");
    let met_back = crate::savegame::meta(&met_bytes).expect("parse met");
    assert_eq!(met_back.story, "The Joining awaits at Ostagar.");

    let _ = std::fs::remove_dir_all(&dir);
}

/// When a character's slot folder holds no save (none, or an empty `.das` first), its number shall be free for the next
/// manual save in Paragon's own characters folder; where every folder counts (a collection Paragon only adds to, A34)
/// it stays taken. [`SaveLoadProxy::GatherSaves` 0x006D0A50 counts a folder only with a nonempty first `*.das`,
/// 0x006D0D1B, 0x006D0D25]
#[test]
fn audit_save_empty_slot_does_not_reserve_a_number() {
    let dir = scratch("empty_manual_slot");
    std::fs::create_dir_all(dir.join("Slot_1")).unwrap();
    std::fs::create_dir_all(dir.join("Slot_2")).unwrap();
    std::fs::write(dir.join("Slot_2").join("a.das"), b"").unwrap();
    assert_eq!(next_slot(&dir, false), "Slot_1");
    assert_eq!(next_slot(&dir, true), "Slot_3");
}
