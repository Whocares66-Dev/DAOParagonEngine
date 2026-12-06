//! Paragon's game written as a saved game of the original (issue #20): capture.rs's model laid over the file of a save
//! of the original (`daolib_sys::save::Save::write_original`, DAOLib's core `savegame::Write`, #221), into a new slot
//! folder of the same character in the profile, with its metadata and picture, so the game loads it. Never over a
//! slot that exists: the slot is made new or the write is refused.
//!
//! The mapping from the model to core's fields is the shim's (native/save_write.inc); the engine's own write quirks
//! (DAOLib dev/SAVE_WRITER.md, section C) that depend on Paragon's state are here, in [`quirks`], in one place: a tag
//! equal to the template is saved as "" and an object is saved active only if it is not deactivating. Made ammunition
//! (ItemData.made) is not in the model capture.rs builds, so it is not written.
//!
//! What the typed writer does not carry is written over its bytes in Rust (paragon-data): the placeables' structs by their
//! class, the creatures' looping animations, and the story so far (16008), Paragon's own writer of a part of the `.das`
//! (paragon-formats' `save::story`), the first step of moving the save's writing off the shim.

#![cfg_attr(not(feature = "remote"), allow(dead_code))]

use bevy::ecs::world::World;
use daolib_sys::save::{Meta, Save, SavedCreature, SavedItem, find_save};
use paragon_core::game::items::saved::tag_of;
use std::path::{Path, PathBuf};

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
///
/// ObjectLoopingAnimation (0x3F80, the base's +0x140, `CCObject::SaveToStruct` 0x00697FB2 to 0x00697FF2), which
/// DAOLib's native writer does not carry, is written over its file by paragon-data's `write_looping_animations` from
/// the model's (the capture's `LoopingNow`, #571).
///
/// Left of `CCObject::SaveToStruct` (0x00697EE0):
/// - The event script's set byte (+0x288, 0x006980ED): the script is written whether set over the template's or not, and
///   a load leaves one equal to the script the object has (`CCObject::LoadFromStruct` 0x0069919B).
/// - The branch that writes no commands and a blank action queue (0x006982F7 to 0x0069834D), taken where the loading
///   state's task (+0x70, which `GameModeLoadingState::Begin` 0x006C50B0 zeroes) is 0: a save's objects are written by
///   `GameModeLoading::Worker` (0x006C6520) under its tasks 2 to 5, never 0.
/// - A pending deactivation on a trigger or a waypoint: +0x421 is set by a move or an animation, which neither has.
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
pub(crate) fn with_areas(save: &mut Save) {
    let held: Vec<String> = save.areas.iter().map(|a| a.tag.clone()).collect();
    for tag in save.area_tags.clone() {
        if !held.iter().any(|h| h.eq_ignore_ascii_case(&tag))
            && let Some(a) = save.area(&tag)
        {
            save.areas.push(a);
        }
    }
}

/// The next free manual slot of a character's saves folder ([`paragon_core::gui::panels::saves::next_slot`] over its folders' names).
fn next_slot(saves: &Path) -> String {
    paragon_core::gui::panels::saves::next_slot(
        std::fs::read_dir(saves)
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned()),
    )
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

/// Where a write goes, when not into the profile of its base.
#[derive(Default)]
pub struct Target<'a> {
    /// The characters folder to write into, `<character>/Saves/<slot>` under it (Paragon's own,
    /// `daolib_sys::save::own_characters_dir`); none: the base's profile, else the first characters folder.
    pub characters: Option<&'a Path>,
    /// A slot that exists is written over (only with `characters`: a save over its own slot, an autosave over the oldest).
    pub replace: bool,
    /// The game's hero folder name, which a write into `characters` needs (the character folder of the save it was
    /// loaded from, or the unused one [`paragon_core::gui::panels::saves::create_slot_folder`] gave a new game:
    /// `SaveGame::CreateSlotFolder` 0x006460E0 makes one at 0x0064611C only while the name's length field (+0x2C) is
    /// zero); none with no `characters`.
    pub hero_folder: Option<&'a str>,
    /// The world the save is of, whose placeables write their own structs over what DAOLib's typed writer wrote
    /// (`CCPlaceable::SaveToStruct` 0x0074D600, paragon-data's `write_placeables`); none: the typed writer's alone.
    pub objects: Option<&'a paragon_core::world::World>,
}

/// The hero folder name of the running game: set from the save it was loaded from, or by its first own save, as the
/// `SaveGame`'s wstring at +0x18 is (0x006460E0). A new game has none.
#[derive(bevy::prelude::Resource, Default)]
pub struct HeroFolder(pub Option<String>);

/// `SaveGame::MakeNewHeroFolderName` 0x00645A60 ([`paragon_core::gui::panels::saves::make_new_hero_folder_name`]): a name is taken where
/// `<characters>\<name>` is there (the search at 0x00645BAD) with a `Saves` folder (0x00645C27) or a `*.gff` (0x00645C8D).
pub fn make_new_hero_folder_name(characters: &Path, hero_name: &str) -> String {
    let taken = |name: &str| {
        let folder = characters.join(name);
        folder.exists()
            && (folder.join("Saves").exists()
                || std::fs::read_dir(&folder)
                    .into_iter()
                    .flatten()
                    .filter_map(|e| e.ok())
                    .any(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("gff"))))
    };
    paragon_core::gui::panels::saves::make_new_hero_folder_name(hero_name, taken)
}

/// Writes `save` as a saved game of the original into a slot folder (made here as `SaveGame::CreateSlotFolder` 0x006460E0
/// makes it, with its parents, and never over one that exists). With a `base` (`<character>/<slot>`, as
/// `daolib_sys::save::find_save` names one) it is laid over that save's file and metadata, so that what the model does not
/// hold rides along; with none, over core's blank save and blank metadata (`savegame::Blank`, `SaveMeta::Blank`). The
/// folder is `<character>/Saves/<slot>` under the target's characters folder, else under the base's, else under the first
/// of the profile's. `slot` names it (a new name unless the target replaces), else the next `Slot_<n>`; `name` is the
/// save's own name that the load screen shows; `meta` is what the load list shows of it.
pub fn write_slot(
    mut save: Save,
    base: Option<&str>,
    slot: Option<&str>,
    name: &str,
    deactivating: &dyn Fn(u32) -> bool,
    mut meta: Meta,
    target: &Target,
) -> Result<Made, String> {
    let base_das = match base {
        Some(base) => Some(find_save(base).ok_or_else(|| format!("no save {base} to lay over"))?),
        None => None,
    };
    let (saves, character) = match (target.characters, &base_das) {
        (Some(root), _) => {
            // The hero folder is named before the slot's folder is made (`SaveGame::CreateSlotFolder` 0x006460E0, the
            // caller's `create_slot_folder`): the write names none itself.
            let character = target
                .hero_folder
                .ok_or("a write into a characters folder needs the hero folder's name")?
                .to_owned();
            (root.join(&character).join("Saves"), character)
        }
        (None, Some(das)) => {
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
            (saves, character)
        }
        (None, None) => {
            let characters = daolib_sys::save::characters_dir().ok_or("no characters folder to save into")?;
            let character = hero_folder(&meta.character);
            (characters.join(&character).join("Saves"), character)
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
    let replace = target.replace && target.characters.is_some();
    if folder.exists() && !replace {
        return Err(format!("the slot {slot} exists: a write goes only to a new one"));
    }
    let base_folder = base_das.as_ref().and_then(|d| d.parent());
    let original = match &base_das {
        Some(das) => std::fs::read(das).map_err(|e| format!("{}: {e}", das.display()))?,
        None => daolib_sys::save::blank().map_err(|e| e.to_string())?,
    };
    with_areas(&mut save);
    quirks(&mut save, deactivating);
    let mut written = save.write_original(&original).map_err(|e| e.to_string())?;
    if let Some(world) = target.objects {
        written.bytes = paragon_data::fields::write_placeables(&written.bytes, world)?;
    }
    written.bytes = paragon_data::fields::write_looping_animations(&written.bytes, &save)?;
    // The story so far (16008), the world's, which DAOLib's typed writer does not carry: the base's lists where they read
    // as the world's (a load keeps the file's tree, `SaveGame::ParseData` 0x006488A0, and the game only appends to them),
    // else written anew (paragon-data's `write_story_so_far`).
    if let Some(world) = target.objects {
        written.bytes = paragon_data::savegame::write_story_so_far(&written.bytes, &world.interface().story_so_far)?;
    }
    // The metadata, made fresh for every save as `WriteMetadata` (0x00648110) makes it, its `CreateMetaFile` (0x00648050)
    // first: core's blank metadata with this one's fields set, nothing of the base's `.das.met` taken.
    meta.seconds_played = save.seconds_played;
    meta.name = name.to_owned();
    let met = meta.write(None).map_err(|e| e.to_string())?;
    // Read back before anything is touched: the bytes core wrote must be a save core reads, with the hero, the pool and
    // the areas that were given, and the metadata one it reads.
    verify(&save, &written.bytes, &met)?;
    // This stands for the exe's delete of the slot folder before the write (`GameModeLoading::Worker` 0x006C6520, state 9: 0x006C6A61;
    // a failure ends the save, 0x006C6A86): the old folder, stale files and all, goes whole at the swap.
    // The slot is built beside the old one, in `<slot>.new`, and swapped in by renames, so that a failed or interrupted
    // write leaves the slot as it was (a replaced one is set aside as `<slot>.old` until the new one is in place). Only a
    // slot asked for is ever touched, and a replaced one only inside the target's own characters folder.
    std::fs::create_dir_all(&saves).map_err(|e| format!("{}: {e}", saves.display()))?;
    let staging = saves.join(format!("{slot}.new"));
    let old = saves.join(format!("{slot}.old"));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir(&staging).map_err(|e| format!("{}: {e}", staging.display()))?;
    // The save's name with what a file name cannot hold dropped (`SaveGame::Write` 0x00646377), `savegame` for an
    // autosave or a quicksave, which have none; a save laid over a base of the profile's keeps the base's file name. In
    // a characters folder of Paragon's own, the files and the hero's picture are `SaveGame::Write`'s, the folder the
    // `PLAYERS` alias.
    let wrote = target.characters.map(|root| {
        paragon_core::gui::panels::saves::save_game_write(
            &format!("{}\\", root.display()),
            &character,
            &staging.to_string_lossy(),
            name,
        )
    });
    let file: std::ffi::OsString = match (&base_das, &wrote) {
        (_, Some(wrote)) => Path::new(&wrote.das)
            .file_name()
            .ok_or("the save has no file name")?
            .to_owned(),
        (Some(das), None) => das.file_name().ok_or("the base save has no file name")?.to_owned(),
        (None, None) => format!("{}.das", save_file_stem(name)).into(),
    };
    let staged = (|| -> Result<(), String> {
        write_synced(&staging.join(&file), &written.bytes)?;
        write_synced(&staging.join(format!("{}.met", file.to_string_lossy())), &met)?;
        // The hero's picture, over any there, its failure not looked at (`SaveGame::Write` 0x00646607).
        if let Some(wrote) = &wrote {
            let _ = std::fs::copy(&wrote.picture.0, &wrote.picture.1);
        }
        // The picture of the slot and the character's, from a base of the profile's, which the load screen shows (a save
        // of Paragon's own writes its own).
        if let (Some(base_folder), None) = (base_folder, target.characters) {
            for e in std::fs::read_dir(base_folder)
                .map_err(|e| e.to_string())?
                .filter_map(|e| e.ok())
            {
                let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                if name == "screen.dds" || name.ends_with(".jpg") {
                    let _ = std::fs::copy(e.path(), staging.join(e.file_name()));
                }
            }
        }
        Ok(())
    })();
    if let Err(e) = staged {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e);
    }
    let _ = std::fs::remove_dir_all(&old);
    if folder.exists()
        && let Err(e) = std::fs::rename(&folder, &old)
    {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!("{}: {e}", folder.display()));
    }
    if let Err(e) = std::fs::rename(&staging, &folder) {
        if old.exists() {
            let _ = std::fs::rename(&old, &folder);
        }
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!("{}: {e}", folder.display()));
    }
    let _ = std::fs::remove_dir_all(&old);
    let das = folder.join(&file);
    Ok(Made {
        character,
        slot,
        folder,
        das,
        bytes: written.bytes.len(),
        written,
    })
}

/// A file written and flushed to the disk.
fn write_synced(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let mut f = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    f.write_all(bytes)
        .and_then(|()| f.sync_all())
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// What a written save must be before it is let near the disk: bytes the save's reader (paragon-data's `savegame`) reads
/// back as a save with the same hero template, the same pool and every area given, and metadata it reads.
fn verify(expected: &Save, bytes: &[u8], met: &[u8]) -> Result<(), String> {
    let back = paragon_data::savegame::parse(bytes).map_err(|e| format!("the written save fails to read back: {e}"))?;
    if !back.hero.template.eq_ignore_ascii_case(&expected.hero.template) {
        return Err("the written save's hero is not the one given".into());
    }
    if back.party.pool.len() != expected.party.pool.len() {
        return Err("the written save's pool is not the one given".into());
    }
    for a in &expected.areas {
        if !back.area_tags.iter().any(|t| t.eq_ignore_ascii_case(&a.tag)) {
            return Err(format!("the written save lacks the area {}", a.tag));
        }
    }
    paragon_data::savegame::meta(met).map_err(|e| format!("the written metadata fails to read back: {e}"))?;
    Ok(())
}

use paragon_core::gui::panels::saves::{hero_folder, save_file_stem, slot_folder_of};

/// What the load list shows of the running game (the engine's `.das.met`, 0x00648110: the character, the area's name, the
/// class by property 27, the level by 15 (`GetLevel` 0x00630460, its total truncated), the race and gender of the hero,
/// the background by 37; `ui/saves.rs`
/// `write_meta` keeps the same for Paragon's own).
///
/// The hero's name is the text of its name LocString (+0xD4; `GetText`, called at 0x006481A4): the name a script or the player gave it,
/// else its string id's text, empty where it has neither. The module list and the override list are the hero's own with the
/// module being played added (`GetModuleListWithCurrent` called at 0x00648225, `GetModuleOverrideListWithCurrent` at 0x00648267; [`paragon_core::gui::panels::saves`]).
/// The story (0x407F) is the text of the journal's LocString at +0x1A4 (`GetText`, called at 0x00648330), which
/// `Journal::SetStoryText` (0x006EAF40, from `PlotManager::SetFlag`) sets to a plot flag's story string: core's
/// `journal.story_text`, empty where no story was set.
fn meta_of(world: &World, save: &Save) -> Meta {
    let w = crate::scripting::rules::rules(world);
    let h = w.hero();
    let character = w
        .get(h)
        .map(|o| {
            o.name.text.clone().unwrap_or_else(|| {
                let id = o.name.strref.filter(|id| *id > 0);
                id.zip(world.get_resource::<crate::conversation::dialogue::talks::Talks>())
                    .and_then(|(id, talks)| talks.string(id as u32))
                    .unwrap_or_default()
            })
        })
        .unwrap_or_default();
    let (modules, module_overrides) = module_lists(world, save);
    // The area the player's controlled creature is in (`GetControlledCreatureAreaId` 0x0069D320, then `GetAreaById`): the
    // text of its name LocString, empty with no area (the local `LocString` left as made).
    let area = w
        .get(paragon_core::game::party::player::controlled_area(w))
        .filter(|a| a.kind == paragon_core::world::state::object::ObjectType::Area)
        .map(|a| {
            a.name.text.clone().unwrap_or_else(|| {
                let id = a.name.strref.filter(|id| *id > 0);
                id.zip(world.get_resource::<crate::conversation::dialogue::talks::Talks>())
                    .and_then(|(id, talks)| talks.string(id as u32))
                    .unwrap_or_default()
            })
        })
        .unwrap_or_default();
    Meta {
        area,
        character,
        name: String::new(),
        seconds_played: w.play_time() as i32,
        level: w.property(h, 15, paragon_core::world::properties::PropertyValue::Total) as i32,
        class: w.property(h, 27, paragon_core::world::properties::PropertyValue::Total) as i32,
        gender: paragon_core::world::creature::appearance::gender(w.creature(h)),
        race: w.creature(h).map_or(0, |o| o.identity.race),
        background: w.property(h, 37, paragon_core::world::properties::PropertyValue::Total) as i32,
        story: Some(w.plots().journal.story_text)
            .filter(|&id| id != u32::MAX)
            .zip(world.get_resource::<crate::conversation::dialogue::talks::Talks>())
            .and_then(|(id, talks)| talks.string(id))
            .unwrap_or_default(),
        modules,
        module_overrides,
    }
}

/// The metadata's ModuleList (0x41A9) and ModuleOverrides (0x41AA) of the game being saved: the hero's lists in `save` with the
/// module being played added ([`paragon_core::gui::panels::saves::get_module_list_with_current`], the override list with the module's tag,
/// `module_override_tag`). Neither is written where no module is being played (0x006481F9, 0x00648206): both empty, which
/// leaves the file's. The separator the engine stores back into the hero's list changes neither answer, so the lists are
/// read from the hero's stored ones as captured, before [`with_current_module`] writes the creatures' own.
fn module_lists(world: &World, save: &Save) -> (String, String) {
    let Some((module, tag)) = current_module(world) else {
        return Default::default();
    };
    paragon_core::gui::panels::saves::save_quickbars_module_lists(
        &save.hero.module_names,
        &save.hero.module_overrides,
        &module,
        &tag,
    )
}

/// The module being played and its override tag ([`paragon_core::gui::panels::saves::module_override_tag`]); none where no
/// module is.
fn current_module(world: &World) -> Option<(String, String)> {
    let module = crate::scripting::rules::rules(world).module_lists().module_name.clone();
    if module.is_empty() {
        return None;
    }
    #[cfg(feature = "gui")]
    let table = world
        .get_resource::<crate::world::level::Install>()
        .and_then(|i| paragon_data::install_data::module_override_tags(&i.0));
    #[cfg(not(feature = "gui"))]
    let table: Option<Vec<(String, String)>> = None;
    let tag = paragon_core::gui::panels::saves::module_override_tag(&module, table.as_deref());
    Some((module, tag))
}

/// The lists `CreatureAbilities::SaveQuickbars` (0x0062B1E0) writes for a creature with party data (its quick bars written,
/// `SaveToStruct` 0x0071BCC7): [`paragon_core::gui::panels::saves::save_quickbars_module_lists`]. The metadata's lists
/// ([`module_lists`]) are read from the stored ones before this. Nothing where no module is being played.
fn with_current_module(world: &World, save: &mut Save) {
    let Some((module, tag)) = current_module(world) else {
        return;
    };
    for c in std::iter::once(&mut save.hero).chain(save.party.pool.iter_mut()) {
        if c.has_quickbar {
            (c.module_names, c.module_overrides) = paragon_core::gui::panels::saves::save_quickbars_module_lists(
                &c.module_names,
                &c.module_overrides,
                &module,
                &tag,
            );
        }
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
    let (mut save, _) = crate::save::capture::save_slots::capture_game(world)?;
    let base = match base {
        Some(b) => Some(b.to_owned()),
        None if blank => None,
        None => world
            .get_resource::<crate::save::savegame::LoadedGame>()
            .map(|l| l.name.clone())
            .filter(|n| !n.starts_with("paragon:") && !n.ends_with(".json")),
    };
    let meta = meta_of(world, &save); // WriteMetadata's call, 0x006C699E
    with_current_module(world, &mut save);
    let script = crate::scripting::rules::rules(world);
    let deactivating = |id: u32| script.activity(id).is_some_and(|o| o.deactivating);
    write_slot(
        save,
        base.as_deref(),
        slot,
        name,
        &deactivating,
        meta,
        &Target {
            objects: Some(script),
            ..Target::default()
        },
    )
}

/// The game a save is laid over: the one it was loaded from where that is a save of the original's format (the profile's, or
/// one of Paragon's own written so), so that what the model does not hold rides along from it; else none, and the blank.
fn loaded_base(world: &World) -> Option<String> {
    world
        .get_resource::<crate::save::savegame::LoadedGame>()
        .map(|l| l.name.clone())
        .filter(|n| !n.starts_with("paragon:") && !n.ends_with(".json"))
        .filter(|n| find_save(n).is_some())
}

/// The running game saved as Paragon's own save of the original's format, into [`daolib_sys::save::own_characters_dir`]:
/// the engine's slot folder for the stem `file` ([`slot_folder_of`]: `Slot_<n>`, `AutoSave_<n>`, `QuickSave_<n>`), written
/// over if it is there, with its `.das.met`. Laid over the `.das` the game was loaded from if it was one of that format;
/// else over core's blank. `save_kind`: the proxy's kind of the save, whatever the mode (`capture_saving`).
pub fn save_own(world: &mut World, file: &str, name: &str, save_kind: i32) -> Result<Made, String> {
    let slot = slot_folder_of(file).ok_or_else(|| format!("{file}: not a slot's name"))?;
    world.init_resource::<HeroFolder>();
    let (mut save, _) = crate::save::capture::save_slots::capture_saving(world, save_kind)?;
    let base = loaded_base(world);
    let meta = meta_of(world, &save); // WriteMetadata's call, 0x006C699E
    with_current_module(world, &mut save);
    let script = crate::scripting::rules::rules(world);
    let deactivating = |id: u32| script.activity(id).is_some_and(|o| o.deactivating);
    let root = daolib_sys::save::own_characters_dir();
    let mut known = world.resource::<HeroFolder>().0.clone().or_else(|| {
        // A game loaded from a save has that save's character folder (`<character>/<slot>`, `own:` for Paragon's own).
        let loaded = world.get_resource::<crate::save::savegame::LoadedGame>()?;
        let name = loaded.name.strip_prefix("own:").unwrap_or(&loaded.name);
        (!loaded.name.starts_with("paragon:") && !loaded.name.ends_with(".json"))
            .then(|| name.split_once(['/', '\\']).map(|(c, _)| c.to_owned()))
            .flatten()
    });
    // `SaveGame::CreateSlotFolder` 0x006460E0: a game with no hero folder is given an unused one, which it keeps whatever
    // the write answers (the name is the `SaveGame`'s before the folder is made).
    let hero_name = meta.character.clone();
    let made = paragon_core::gui::panels::saves::create_slot_folder(
        &mut known,
        || make_new_hero_folder_name(&root, &hero_name),
        |hero| {
            let target = Target {
                characters: Some(&root),
                replace: true,
                hero_folder: Some(hero),
                objects: Some(script),
            };
            write_slot(save, base.as_deref(), Some(&slot), name, &deactivating, meta, &target)
        },
    );
    world.resource_mut::<HeroFolder>().0 = known;
    let made = made?;
    crate::save::capture::save_slots::remember_played(&format!("own:{}/{}", made.character, made.slot));
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;
    use daolib_sys::save::{SavedArea, SavedPlaceable};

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

    /// `CCObject::SaveToStruct` (0x00697EE0) compares the tag with the resref by `std::operator==` (0x004C0DE0 at
    /// 0x00698197), which minds case: a tag differing from its template only in case is written whole, on every kind.
    #[test]
    fn save_to_struct_0x00697ee0_writes_a_tag_differing_from_the_template_in_case() {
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
            template: "gen00fl_alistair".into(),
            tag: "GEN00FL_Alistair".into(),
            ..Default::default()
        };
        let mut area = SavedArea::default();
        area.placeables.push(SavedPlaceable {
            id: 2,
            template: "plc_a".into(),
            tag: "PLC_A".into(),
            ..Default::default()
        });
        save.areas.push(area);
        quirks(&mut save, &|_| false);
        assert_eq!(save.hero.tag, "GEN00FL_Alistair");
        assert_eq!(save.areas[0].placeables[0].tag, "PLC_A");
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
        let back = paragon_data::savegame::parse(&written.bytes).expect("reads");
        assert_eq!(back.hero.template, "default_player");
        assert_eq!(back.hero.name.as_deref(), Some("Lyna"));
        assert_eq!(back.party.id, 3);
        assert_eq!(back.area_tags, vec!["bhn100ar_castle_cousland".to_owned()]);
    }

    /// The cheat byte of the version struct (16007, SetCheatUsedFlag 0x00643570) is written into the original's format and
    /// read back; a save written without it reads without (a save of the original that never had a cheat used).
    #[test]
    fn the_cheat_flag_is_written_into_the_saved_game_and_read_back() {
        let mut save = hero_save();
        let blank = daolib_sys::save::blank().expect("core makes a blank");
        let plain = save.write_original(&blank).expect("written");
        assert!(!paragon_data::savegame::parse(&plain.bytes).expect("reads").cheat_used);
        save.cheat_used = true;
        let cheated = save.write_original(&blank).expect("written");
        let back = paragon_data::savegame::parse(&cheated.bytes).expect("reads");
        assert!(back.cheat_used);
        // Written again over the file that has it, the model read from it still has it: a load then a save keeps the flag.
        let again = back.write_original(&cheated.bytes).expect("written");
        assert!(paragon_data::savegame::parse(&again.bytes).expect("reads").cheat_used);
    }

    /// The player's map zoom and legend (PLYR's 16295 and 16296, which `LoadFromSavegame` 0x0069DBB0 reads at 0x0069DC81
    /// and 0x0069DCB1) are written into the original's format and read back as the player left them.
    #[test]
    fn the_players_map_settings_are_written_into_the_saved_game_and_read_back() {
        let mut save = hero_save();
        save.map_zoom = 0.25;
        save.map_legend = true;
        let blank = daolib_sys::save::blank().expect("core makes a blank");
        let written = save.write_original(&blank).expect("written");
        let back = paragon_data::savegame::parse(&written.bytes).expect("reads");
        assert_eq!((back.map_zoom, back.map_legend), (0.25, true));
    }

    /// A save written with no cheat used, read and written again over itself, is the same bytes: the cheat byte adds nothing
    /// vanilla would not have. Core sets the field only where the file's VERS has it (`Writer::Set` finds the label in the
    /// shape first, as `ForScript_SetCheatUsedFlag` 0x00643570 asks `HasField`), so a file without it is left without.
    #[test]
    fn a_save_without_a_cheat_used_is_rewritten_byte_for_byte() {
        let blank = daolib_sys::save::blank().expect("core makes a blank");
        let first = hero_save().write_original(&blank).expect("written");
        let back = paragon_data::savegame::parse(&first.bytes).expect("reads");
        assert!(!back.cheat_used);
        let second = back.write_original(&first.bytes).expect("written");
        assert!(first.bytes == second.bytes, "the rewrite changed the file");
    }

    fn hero_save() -> Save {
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
            active: true,
            ..Default::default()
        };
        save
    }

    /// A slot is built beside the old one and swapped in: a second write to it is refused and leaves the first as it was,
    /// a replacing one swaps it, and no staging folder is left either way.
    #[test]
    fn a_slot_is_swapped_in_and_one_that_exists_is_not_touched() {
        let dir = std::env::temp_dir().join(format!("paragon-write-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let meta = || Meta {
            character: "Test Hero".into(),
            ..Default::default()
        };
        let write = |name: &str, replace: bool| {
            write_slot(
                hero_save(),
                None,
                Some("Slot_1"),
                name,
                &|_| false,
                meta(),
                &Target {
                    characters: Some(&dir),
                    replace,
                    hero_folder: Some("TestHero"),
                    objects: None,
                },
            )
        };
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
        write_slot(
            hero_save(),
            None,
            Some("Slot_1"),
            name,
            &|_| false,
            Meta {
                character: "Test Hero".into(),
                ..Default::default()
            },
            &Target {
                characters: Some(characters),
                replace: true,
                hero_folder: Some("TestHero"),
                objects: None,
            },
        )
    }

    /// `SaveGame::CreateSlotFolder` 0x006460E0 names the hero folder (0x0064612D) before the slot's folder is made
    /// (0x0064616A): a write into a characters folder names none itself, and one given no name is refused with nothing made.
    #[test]
    fn create_slot_folder_0x006460e0_a_write_into_a_characters_folder_names_no_hero_folder() {
        let dir = scratch("unnamed");
        let written = write_slot(
            hero_save(),
            None,
            Some("Slot_1"),
            "Name",
            &|_| false,
            Meta {
                character: "Test Hero".into(),
                ..Default::default()
            },
            &Target {
                characters: Some(&dir),
                replace: true,
                hero_folder: None,
                objects: None,
            },
        );
        assert!(written.is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `SaveGame::Write` (0x00646280): where the slot folder cannot be made (`CreateSlotFolder` false, 0x0064634F) nothing
    /// is written: no `.das`, no `.met`, no picture.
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
        let meta = paragon_data::savegame::meta(&met).expect("the metadata reads");
        assert_eq!(meta.name, "Before: the tower!");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `WriteMetadata` (0x00648110) makes the metadata fresh (`CreateMetaFile` 0x00648050) and sets the level and the area
    /// from the game alone: the `.met` holds the level and area name the game gave, the save's own stats not asked.
    #[test]
    fn write_metadata_0x00648110_writes_the_games_level_and_area_into_a_fresh_file() {
        let dir = scratch("meta");
        let made = write_slot(
            hero_save(),
            None,
            Some("Slot_1"),
            "Camp",
            &|_| false,
            Meta {
                character: "Test Hero".into(),
                area: "Lothering".into(),
                level: 7,
                ..Default::default()
            },
            &Target {
                characters: Some(&dir),
                replace: true,
                hero_folder: Some("TestHero"),
                objects: None,
            },
        )
        .expect("written");
        let met = std::fs::read(made.folder.join("Camp.das.met")).expect("the .met beside it");
        let meta = paragon_data::savegame::meta(&met).expect("the metadata reads");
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

    /// 0x0064660C: the picture's copy is not looked at: a hero with no picture leaves the save written, the slot holding
    /// the `.das` and `.met` alone.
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
    /// `write_slot` answers a slot (`remember_played` after the `?`), so a write that answers an error, with nothing on the
    /// disk, marks nothing; one that answers a slot answers the character and slot of the `.das` it wrote, which the mark
    /// names.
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

    /// `SaveGame::MakeNewHeroFolderName` 0x00645A60: a name is free where its folder is not there, or has no `Saves` and no
    /// `.gff`; else 1, 2, ... follow the cleaned name.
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

    /// `GatherSaves` 0x006D0A50: the lowest manual slot from 1 no `Slot_` folder has; an autosave's folder takes none.
    #[test]
    fn the_next_slot_is_the_lowest_free() {
        let dir = std::env::temp_dir().join(format!("paragon-slots-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Slot_1")).unwrap();
        std::fs::create_dir_all(dir.join("Slot_10")).unwrap();
        std::fs::create_dir_all(dir.join("AutoSave_2")).unwrap();
        assert_eq!(next_slot(&dir), "Slot_2");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn sound(tag: &str, active: bool) -> daolib_sys::save::SavedSound {
        daolib_sys::save::SavedSound {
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
        use daolib_sys::save::{SavedMusic, SavedTrigger};
        let mut save = hero_save();
        save.areas.push(SavedArea {
            tag: "tst100ar_audio".into(),
            id: 9,
            sounds: 2,
            sound_objects: vec![sound("amb_a", true), sound("amb_b", false)],
            triggers: vec![
                SavedTrigger {
                    id: 0x7F00_0001,
                    kind: "TRAV".into(),
                    tag: "sounds_region".into(),
                    reverb: Some("cave".into()),
                    sounds: vec![sound("in_region", true)],
                    ..Default::default()
                },
                SavedTrigger {
                    id: 0x7F00_0002,
                    kind: "TRAM".into(),
                    tag: "music_region".into(),
                    music: Some(SavedMusic {
                        enter_state: 3,
                        exit_state: 1,
                        enter_delay_s: 0.5,
                        exit_delay_s: 2.0,
                    }),
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        save
    }

    /// A sound object's Active flag a script changed, a region's reverb preset and sound list and a music region's states
    /// and delays survive a `.das` written and read again (SND1 writer 0x007C2970, TRAR 0x0079A450, TRAV 0x0079A600, TRAM
    /// 0x00799FA0): a rewrite with nothing changed is the same bytes, and a changed Active and reverb reach the file.
    #[test]
    fn a_sound_objects_active_flag_and_the_audio_regions_survive_a_das() {
        let blank = daolib_sys::save::blank().expect("core makes a blank");
        let first = audio_save().write_original(&blank).expect("written");
        let back = paragon_data::savegame::parse(&first.bytes).expect("reads");
        let area = back.area("tst100ar_audio").expect("the area");
        let flags: Vec<(&str, bool)> = area.sound_objects.iter().map(|s| (s.tag.as_str(), s.active)).collect();
        assert_eq!(flags, [("amb_a", true), ("amb_b", false)]);
        assert_eq!(area.sound_objects[0].priority, 221);
        let region = area
            .triggers
            .iter()
            .find(|t| t.tag == "sounds_region")
            .expect("sounds region");
        assert_eq!((region.kind.as_str(), region.reverb.as_deref()), ("TRAV", Some("cave")));
        assert_eq!(region.sounds.len(), 1);
        let music = area
            .triggers
            .iter()
            .find(|t| t.tag == "music_region")
            .expect("music region");
        assert_eq!(music.music.map(|m| (m.enter_state, m.exit_state)), Some((3, 1)));
        assert_eq!(music.music.map(|m| m.enter_delay_s), Some(0.5));
        // Nothing changed: the same bytes.
        let same = back.write_original(&first.bytes).expect("written");
        assert!(same.bytes == first.bytes, "an unchanged rewrite changed the file");
        // A script's ActivateSoundByTag and a changed preset.
        let mut area = back.area("tst100ar_audio").expect("area");
        area.sound_objects[1].active = true;
        area.triggers[0].reverb = Some("hall".into());
        let mut changed = back;
        let held = changed
            .areas
            .iter_mut()
            .find(|a| a.tag == "tst100ar_audio")
            .expect("the area is held");
        *held = area;
        let second = changed.write_original(&first.bytes).expect("written");
        let area = paragon_data::savegame::parse(&second.bytes)
            .expect("reads")
            .area("tst100ar_audio")
            .expect("area");
        assert!(area.sound_objects.iter().all(|s| s.active));
        let region = area
            .triggers
            .iter()
            .find(|t| t.tag == "sounds_region")
            .expect("sounds region");
        assert_eq!(region.reverb.as_deref(), Some("hall"));
        assert_eq!(area.sound_objects.len(), 2, "no sound was made or lost by the change");
    }

    /// The one sound object `s` of an area, as a `.das` written over a blank and read again holds it (the SND1 struct the
    /// writer 0x007C2970 fills).
    fn sound_back(s: daolib_sys::save::SavedSound) -> daolib_sys::save::SavedSound {
        let mut save = hero_save();
        save.areas.push(SavedArea {
            tag: "tst200ar_sound".into(),
            id: 9,
            sounds: 1,
            sound_objects: vec![s],
            ..Default::default()
        });
        let blank = daolib_sys::save::blank().expect("core makes a blank");
        let written = save.write_original(&blank).expect("written");
        let back = paragon_data::savegame::parse(&written.bytes).expect("reads");
        let mut area = back.area("tst200ar_sound").expect("the area");
        assert_eq!(area.sound_objects.len(), 1);
        area.sound_objects.remove(0)
    }

    /// 0x007C2970 writes the object's own fields first (CCObject::SaveToStruct 0x00697EE0): its id is kept.
    #[test]
    fn save_to_struct_writes_the_objects_id() {
        let s = daolib_sys::save::SavedSound {
            id: 0x1234,
            ..sound("amb", true)
        };
        assert_eq!(sound_back(s).id, 0x1234);
    }

    /// 0x4204 (SoundTag) is the object's tag as it stands.
    #[test]
    fn save_to_struct_writes_the_tag() {
        assert_eq!(sound_back(sound("amb_cave_drip", true)).tag, "amb_cave_drip");
    }

    /// 0x4205 is the Active byte as an int, 1 or 0: both survive.
    #[test]
    fn save_to_struct_writes_the_active_flag_either_way() {
        assert!(sound_back(sound("amb", true)).active);
        assert!(!sound_back(sound("amb", false)).active);
    }

    /// 0x4206 (SoundName) is the event's path.
    #[test]
    fn save_to_struct_writes_the_event_path() {
        let s = daolib_sys::save::SavedSound {
            event: "global_amb/wind/gust".into(),
            ..sound("amb", true)
        };
        assert_eq!(sound_back(s).event, "global_amb/wind/gust");
    }

    /// 0x4207-0x4209 are the position's x, y and z, each its own.
    #[test]
    fn save_to_struct_writes_the_position() {
        let s = daolib_sys::save::SavedSound {
            position: [10.5, -20.25, 3.75],
            ..sound("amb", true)
        };
        assert_eq!(sound_back(s).position, [10.5, -20.25, 3.75]);
    }

    /// 0x420A-0x420C are the orientation's x, y and z, each its own.
    #[test]
    fn save_to_struct_writes_the_orientation_xyz() {
        let s = daolib_sys::save::SavedSound {
            orientation: [0.25, 0.5, 0.75, 1.0],
            ..sound("amb", true)
        };
        let o = sound_back(s).orientation;
        assert_eq!([o[0], o[1], o[2]], [0.25, 0.5, 0.75]);
    }

    /// 0x420D, the orientation's w, is written as 1.0 whatever the object holds (FLD1 at 0x007C2A32).
    #[test]
    fn save_to_struct_writes_the_orientations_w_as_one() {
        let s = daolib_sys::save::SavedSound {
            orientation: [0.0, 0.0, 0.6, 0.8],
            ..sound("amb", true)
        };
        assert_eq!(sound_back(s).orientation, [0.0, 0.0, 0.6, 1.0]);
    }

    /// 0x420E and 0x420F are the volume and the pitch.
    #[test]
    fn save_to_struct_writes_volume_and_pitch() {
        let s = daolib_sys::save::SavedSound {
            volume: -6.5,
            pitch: 1.25,
            ..sound("amb", true)
        };
        let back = sound_back(s);
        assert_eq!((back.volume, back.pitch), (-6.5, 1.25));
    }

    /// 0x4210 and 0x4211 are the fade-in and fade-out in ms, as ints.
    #[test]
    fn save_to_struct_writes_the_fades() {
        let s = daolib_sys::save::SavedSound {
            fade_in_ms: 250,
            fade_out_ms: 1500,
            ..sound("amb", true)
        };
        let back = sound_back(s);
        assert_eq!((back.fade_in_ms, back.fade_out_ms), (250, 1500));
    }

    /// 0x4212-0x4215 are the max distance multiplier and the cone's inside, outside and volume, each its own.
    #[test]
    fn save_to_struct_writes_the_distance_and_cone() {
        let s = daolib_sys::save::SavedSound {
            max_distance_mult: 1.5,
            cone_inside: 90.0,
            cone_outside: 180.0,
            cone_volume: 0.25,
            ..sound("amb", true)
        };
        let back = sound_back(s);
        assert_eq!(
            (
                back.max_distance_mult,
                back.cone_inside,
                back.cone_outside,
                back.cone_volume
            ),
            (1.5, 90.0, 180.0, 0.25)
        );
    }

    /// 0x4216 is the priority.
    #[test]
    fn save_to_struct_writes_the_priority() {
        let s = daolib_sys::save::SavedSound {
            priority: 77,
            ..sound("amb", true)
        };
        assert_eq!(sound_back(s).priority, 77);
    }

    /// 0x4217 is the Occludable byte as an int, 1 or 0: both survive.
    #[test]
    fn save_to_struct_writes_occludable_either_way() {
        let on = daolib_sys::save::SavedSound {
            occludable: true,
            ..sound("amb", true)
        };
        assert!(sound_back(on).occludable);
        assert!(!sound_back(sound("amb", true)).occludable);
    }
}
