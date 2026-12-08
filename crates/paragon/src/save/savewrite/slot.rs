use super::{quirks, with_areas};
use paragon_assets::save::{Meta, Save, find_save};
use paragon_core::gui::Interface;
use paragon_core::gui::panels::saves::{hero_folder, save_file_stem};
use std::path::{Path, PathBuf};

/// The next free manual slot of a character's saves folder ([`paragon_core::gui::panels::saves::next_slot`] over its
/// folders' names).
pub(super) fn next_slot(saves: &Path) -> String {
    paragon_core::gui::panels::saves::next_slot(
        std::fs::read_dir(saves)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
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
    #[cfg_attr(not(feature = "remote"), expect(dead_code, reason = "reported by remote saves"))]
    pub bytes: usize,
    #[cfg_attr(
        not(any(feature = "remote", test)),
        expect(dead_code, reason = "used by remote saves and round-trip tests")
    )]
    pub written: paragon_assets::save::Written,
}

/// Where a write goes, when not into the profile of its base.
#[derive(Default)]
pub struct Target<'a> {
    /// The characters folder to write into, `<character>/Saves/<slot>` under it (Paragon's own,
    /// `paragon_assets::save::own_characters_dir`); none: the base's profile, else the first characters folder.
    pub characters: Option<&'a Path>,
    /// A slot that exists is written over (only with `characters`: a save over its own slot, an autosave over the
    /// oldest).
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

/// `SaveGame::MakeNewHeroFolderName` 0x00645A60 ([`paragon_core::gui::panels::saves::make_new_hero_folder_name`]): a
/// name is taken where `<characters>\<name>` is there (the search at 0x00645BAD) with a `Saves` folder (0x00645C27) or
/// a `*.gff` (0x00645C8D).
pub fn make_new_hero_folder_name(characters: &Path, hero_name: &str) -> String {
    let taken = |name: &str| {
        let folder = characters.join(name);
        folder.exists()
            && (folder.join("Saves").exists()
                || std::fs::read_dir(&folder)
                    .into_iter()
                    .flatten()
                    .filter_map(Result::ok)
                    .any(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("gff"))))
    };
    paragon_core::gui::panels::saves::make_new_hero_folder_name(hero_name, taken)
}

/// Writes `save` as a saved game of the original into a slot folder (made here as `SaveGame::CreateSlotFolder`
/// 0x006460E0 makes it, with its parents, and never over one that exists). With a `base` (`<character>/<slot>`, as
/// `paragon_assets::save::find_save` names one) it is laid over that save's file and metadata, so that what the model does
/// not hold rides along; with none, over core's blank save and blank metadata (`savegame::Blank`, `SaveMeta::Blank`).
/// The folder is `<character>/Saves/<slot>` under the target's characters folder, else under the base's, else under the
/// first of the profile's. `slot` names it (a new name unless the target replaces), else the next `Slot_<n>`; `name` is
/// the save's own name that the load screen shows; `meta` is what the load list shows of it.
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
            let characters = paragon_assets::save::characters_dir().ok_or("no characters folder to save into")?;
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
        None => paragon_assets::save::blank().map_err(|e| e.to_string())?,
    };
    with_areas(&mut save);
    quirks(&mut save, deactivating);
    let mut written = save.write_original(&original).map_err(|e| e.to_string())?;
    if let Some(world) = target.objects {
        written.bytes = paragon_data::fields::write_placeables(&written.bytes, world)?;
    }
    written.bytes = paragon_data::fields::write_looping_animations(&written.bytes, &save)?;
    // The story so far (16008), the world's, which DAOLib's typed writer does not carry: the base's lists where they
    // read as the world's (a load keeps the file's tree, `SaveGame::ParseData` 0x006488A0, and the game only appends to
    // them), else written anew (paragon-data's `write_story_so_far`).
    if let Some(world) = target.objects {
        written.bytes = paragon_data::savegame::write_story_so_far(
            &written.bytes,
            &world.ecs().resource::<Interface>().story_so_far,
        )?;
    }
    // The metadata, made fresh for every save as `WriteMetadata` (0x00648110) makes it, its `CreateMetaFile`
    // (0x00648050) first: core's blank metadata with this one's fields set, nothing of the base's `.das.met` taken.
    meta.seconds_played = save.seconds_played;
    meta.name = name.to_owned();
    let met = meta.write(None).map_err(|e| e.to_string())?;
    // Read back before anything is touched: the bytes core wrote must be a save core reads, with the hero, the pool and
    // the areas that were given, and the metadata one it reads.
    verify(&save, &written.bytes, &met)?;
    // This stands for the exe's delete of the slot folder before the write (`GameModeLoading::Worker` 0x006C6520, state
    // 9: 0x006C6A61; a failure ends the save, 0x006C6A86): the old folder, stale files and all, goes whole at the swap.
    // The slot is built beside the old one, in `<slot>.new`, and swapped in by renames, so that a failed or interrupted
    // write leaves the slot as it was (a replaced one is set aside as `<slot>.old` until the new one is in place). Only
    // a slot asked for is ever touched, and a replaced one only inside the target's own characters folder.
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
        (_, Some(wrote)) => wrote
            .das
            .rsplit(['/', '\\'])
            .next()
            .filter(|s| !s.is_empty())
            .ok_or("the save has no file name")?
            .into(),
        (Some(das), None) => das.file_name().ok_or("the base save has no file name")?.to_owned(),
        (None, None) => format!("{}.das", save_file_stem(name)).into(),
    };
    let staged = (|| -> Result<(), String> {
        write_synced(&staging.join(&file), &written.bytes)?;
        write_synced(&staging.join(format!("{}.met", file.to_string_lossy())), &met)?;
        // The hero's picture, over any there, its failure not looked at (`SaveGame::Write` 0x00646607).
        if let Some(wrote) = &wrote {
            let from = if cfg!(windows) {
                PathBuf::from(&wrote.picture.0)
            } else {
                PathBuf::from(wrote.picture.0.replace('\\', "/"))
            };
            let to = if cfg!(windows) {
                PathBuf::from(&wrote.picture.1)
            } else {
                PathBuf::from(wrote.picture.1.replace('\\', "/"))
            };
            let _ = std::fs::copy(from, to);
        }
        // The picture of the slot and the character's, from a base of the profile's, which the load screen shows (a
        // save of Paragon's own writes its own).
        if let (Some(base_folder), None) = (base_folder, target.characters) {
            for e in std::fs::read_dir(base_folder)
                .map_err(|e| e.to_string())?
                .filter_map(Result::ok)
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

/// What a written save must be before it is let near the disk: bytes the save's reader (paragon-data's `savegame`)
/// reads back as a save with the same hero template, the same pool and every area given, and metadata it reads.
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
