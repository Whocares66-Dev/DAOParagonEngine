use super::quirks;
use paragon_assets::save::find_save;
use paragon_core::gui::Interface;
use paragon_core::gui::panels::saves::{hero_folder, save_file_stem};
use paragon_formats::save::{Meta, Save, Written};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

/// Hidden subdirectory inside a character's `Saves` directory holding private staging and overwrite
/// backups outside the catalog namespace (`.`-prefixed names never match any save slot prefix).
const STAGING_DIR: &str = ".staging";
const BACKUP_PREFIX: &str = "backup.";
const STAGE_PREFIX: &str = "stage-";

static SAVES_LOCKS: LazyLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static STAGE_SEQ: AtomicU64 = AtomicU64::new(0);

fn saves_lock(saves: &Path) -> Arc<Mutex<()>> {
    let key = std::fs::canonicalize(saves).unwrap_or_else(|_| saves.to_path_buf());
    let key = if cfg!(any(windows, target_os = "macos")) {
        PathBuf::from(key.to_string_lossy().to_lowercase())
    } else {
        key
    };
    let mut map = SAVES_LOCKS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    map.entry(key).or_insert_with(|| Arc::new(Mutex::new(()))).clone()
}

fn is_valid_slot_name(slot: &str) -> bool {
    !slot.is_empty() && slot.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Finds an existing slot directory in `saves` matching `slot` (exact or ASCII case-insensitive),
/// returning its actual on-disk path.
fn find_existing_slot(saves: &Path, slot: &str) -> Option<PathBuf> {
    let exact = saves.join(slot);
    if exact.exists() {
        return Some(exact);
    }
    std::fs::read_dir(saves)
        .ok()?
        .filter_map(Result::ok)
        .find(|entry| entry.file_name().to_string_lossy().eq_ignore_ascii_case(slot))
        .map(|entry| entry.path())
}

/// Recovers any interrupted save-overwrite transactions inside `saves` (both current `.staging/backup.<slot>`
/// backups and legacy `<slot>.old` / `<slot>.new` directories):
/// - If the live slot directory is missing or has no valid `.das` file, restores the backup to the live slot.
/// - If the live slot directory already holds a valid `.das` file, removes the obsolete backup.
/// - Removes abandoned legacy `<slot>.new` staging directories.
pub fn recover_saves_dir(saves: &Path) {
    if !saves.is_dir() {
        return;
    }
    let lock = saves_lock(saves);
    let _guard = lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    recover_saves_dir_locked(saves);
}

fn recover_saves_dir_locked(saves: &Path) {
    let staging_root = saves.join(STAGING_DIR);
    if let Ok(entries) = std::fs::read_dir(&staging_root) {
        let my_pid = std::process::id();
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(slot_name) = name.strip_prefix(BACKUP_PREFIX) {
                if is_valid_slot_name(slot_name) {
                    reconcile_backup(saves, slot_name, &entry.path());
                }
            } else if let Some(rest) = name.strip_prefix(STAGE_PREFIX)
                && let Some((pid_str, _)) = rest.split_once('-')
                && let Ok(pid) = pid_str.parse::<u32>()
                && pid != my_pid
            {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
        let _ = std::fs::remove_dir(&staging_root);
    }

    if let Ok(entries) = std::fs::read_dir(saves) {
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".old") {
                let slot_name = &name[..name.len() - 4];
                if is_valid_slot_name(slot_name) {
                    reconcile_backup(saves, slot_name, &entry.path());
                }
            } else if lower.ends_with(".new") {
                let slot_name = &name[..name.len() - 4];
                if is_valid_slot_name(slot_name) {
                    let _ = std::fs::remove_dir_all(entry.path());
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlotState {
    Valid,
    InvalidOrEmpty,
    Missing,
    IoError,
}

/// Validates a save slot directory, distinguishing missing slots from transient I/O errors and verifying that its
/// primary `.das` file parses as a GFF4 `SAVE` before recovery ever deletes a live or backup generation.
fn check_slot_dir(dir: &Path) -> SlotState {
    match std::fs::metadata(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return SlotState::Missing,
        Err(_) => return SlotState::IoError,
        Ok(m) if !m.is_dir() => return SlotState::InvalidOrEmpty,
        Ok(_) => {}
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return SlotState::Missing,
        Err(_) => return SlotState::IoError,
    };
    let mut das_files = Vec::new();
    for entry in entries {
        let Ok(entry) = entry else {
            return SlotState::IoError;
        };
        if entry.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("das")) {
            let Ok(meta) = entry.metadata() else {
                return SlotState::IoError;
            };
            let key = (
                entry.file_name().to_string_lossy().to_lowercase(),
                meta.len(),
                meta.modified().ok(),
            );
            das_files.push((key, meta, entry.path()));
        }
    }
    das_files.sort_by(|a, b| a.0.cmp(&b.0));
    let Some((_, meta, path)) = das_files.into_iter().next() else {
        return SlotState::InvalidOrEmpty;
    };
    if !meta.is_file() || meta.len() == 0 {
        return SlotState::InvalidOrEmpty;
    }
    match std::fs::read(&path) {
        Ok(bytes) => match paragon_formats::gff4::File::parse(&bytes) {
            Ok(file) if file.file_type() == "SAVE" && file.root().is_some() => SlotState::Valid,
            _ => SlotState::InvalidOrEmpty,
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => SlotState::InvalidOrEmpty,
        Err(_) => SlotState::IoError,
    }
}

fn reconcile_backup(saves: &Path, slot_name: &str, backup: &Path) {
    let live = find_existing_slot(saves, slot_name).unwrap_or_else(|| saves.join(slot_name));
    match check_slot_dir(&live) {
        SlotState::Valid => {
            let _ = std::fs::remove_dir_all(backup);
        }
        SlotState::IoError => {
            // Transient I/O error inspecting the live slot: abort recovery and preserve both generations.
        }
        SlotState::Missing => {
            let _ = std::fs::rename(backup, saves.join(slot_name));
        }
        SlotState::InvalidOrEmpty => {
            // Never delete an existing live slot until the backup is verified parseable.
            if check_slot_dir(backup) != SlotState::Valid {
                return;
            }
            let _ = std::fs::remove_dir_all(&live);
            let _ = std::fs::rename(backup, saves.join(slot_name));
        }
    }
}

/// The next free manual slot of a character's saves folder ([`paragon_core::gui::panels::saves::next_slot`] over its
/// folders' names): a folder counts only where it holds a save, the first of its `*.das` a file not empty
/// (`SaveLoadProxy::GatherSaves` 0x006D0A50, 0x006D0D1B and 0x006D0D25; [`paragon_assets::save::slot_file`]), so an
/// empty or interrupted slot's number is taken again. With `every_folder` each folder counts, a save or not: a
/// collection Paragon only adds to (A34) has a new save's folder made, never one it finds there replaced.
pub(super) fn next_slot(saves: &Path, every_folder: bool) -> String {
    paragon_core::gui::panels::saves::next_slot(
        std::fs::read_dir(saves)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|e| every_folder || paragon_assets::save::slot_file(&e.path()).is_some())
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
    pub written: Written,
}

/// Where a write goes, when not into the profile of its base.
#[derive(Default)]
pub struct Target<'a> {
    /// The characters folder to write into, `<character>/Saves/<slot>` under it (Paragon's own,
    /// `paragon_assets::save::own_characters_dir`); none: the base's profile, else the first characters folder.
    pub characters: Option<&'a Path>,
    /// A slot that exists is written over (only with `characters` and an explicit slot name: a save over its own
    /// slot, an autosave over the oldest). Automatically allocated slots (`slot: None`) always use create-only
    /// publication.
    pub replace: bool,
    /// The game's hero folder name, which a write into `characters` needs (the character folder of the save it was
    /// loaded from, or the unused one [`paragon_core::gui::panels::saves::create_slot_folder`] gave a new game:
    /// `SaveGame::CreateSlotFolder` 0x006460E0 makes one at 0x0064611C only while the name's length field (+0x2C) is
    /// zero); none with no `characters`.
    pub hero_folder: Option<&'a str>,
    /// The world the save is of, whose placeables write their own structs over what DAOLib's typed writer wrote
    /// (`CCPlaceable::SaveToStruct` 0x0074D600, paragon-data's `write_placeables`); none: the typed writer's alone.
    pub objects: Option<&'a paragon_core::world::World>,
    /// Optional encoded mod co-save JSON staged atomically as `<das>.cosave.json` inside the save transaction
    /// before publication. When `None`, no sidecar is written so replacing a slot atomically removes any stale
    /// sidecar from the previous generation.
    pub cosave: Option<&'a [u8]>,
    /// Optional `screen.dds` thumbnail staged with the save before publication (best-effort).
    pub screenshot: Option<&'a [u8]>,
    /// Cached raw `.das` bytes of `base` (e.g. from `LoadedGame::base_das`), avoiding a repeat disk read when
    /// saving over the loaded game. Falls back to reading `base` from disk (or core's blank save) when `None`.
    pub base_bytes: Option<&'a [u8]>,
    /// Shared owned version of `base_bytes` for zero-copy handoff to background I/O tasks.
    pub base_bytes_arc: Option<Arc<[u8]>>,
}

/// Owned, `Send + 'static` save payload prepared on the main thread from ECS state and ready to serialize
/// and publish atomically on an I/O worker thread via [`execute_slot_write`].
pub struct PreparedSlotWrite {
    save: Save,
    meta: Meta,
    name: String,
    base_das: Option<PathBuf>,
    base_bytes: Option<Arc<[u8]>>,
    characters: Option<PathBuf>,
    saves: PathBuf,
    character: String,
    explicit_slot: Option<String>,
    allow_replace: bool,
    cosave: Option<Vec<u8>>,
    screenshot: Option<Vec<u8>>,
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
    save: Save,
    base: Option<&str>,
    slot: Option<&str>,
    name: &str,
    deactivating: &dyn Fn(u32) -> bool,
    meta: Meta,
    target: &Target,
) -> Result<Made, String> {
    let mut borrowed_target = Target {
        characters: target.characters,
        replace: target.replace,
        hero_folder: target.hero_folder,
        objects: target.objects,
        cosave: target.cosave,
        screenshot: target.screenshot,
        base_bytes: None,
        base_bytes_arc: target.base_bytes_arc.clone(),
    };
    let prepared = prepare_slot_write(save, base, slot, name, deactivating, meta, &borrowed_target)?;
    // Keep synchronous `write_slot` callers zero-copy when borrowing `target.base_bytes`.
    let borrowed_base = if borrowed_target.base_bytes_arc.is_none() {
        target.base_bytes
    } else {
        None
    };
    borrowed_target.base_bytes = target.base_bytes;
    let _ = borrowed_target;
    execute_slot_write_with_base(prepared, borrowed_base)
}

/// Performs the fast ECS-dependent capture/validation portion of [`write_slot`], returning an owned
/// [`PreparedSlotWrite`] whose GFF4 serialization and atomic disk I/O can run off-thread.
pub fn prepare_slot_write(
    mut save: Save,
    base: Option<&str>,
    slot: Option<&str>,
    name: &str,
    deactivating: &dyn Fn(u32) -> bool,
    meta: Meta,
    target: &Target,
) -> Result<PreparedSlotWrite, String> {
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
    let explicit_slot = match slot {
        Some(s) => {
            if !is_valid_slot_name(s) {
                return Err(format!("{s:?} is not a slot name: letters, digits, - and _"));
            }
            Some(s.to_owned())
        }
        None => None,
    };
    // Auto-allocated slots (`slot: None`) always enforce create-only publication; replacement requires an explicit
    // slot name inside Paragon's own characters folder.
    let allow_replace = target.replace && target.characters.is_some() && explicit_slot.is_some();
    if let Some(ref s) = explicit_slot
        && !allow_replace
        && find_existing_slot(&saves, s).is_some()
    {
        return Err(format!("the slot {s} exists: a write goes only to a new one"));
    }
    quirks(&mut save, deactivating);
    if save.story.is_none()
        && let Some(world) = target.objects
    {
        save.story = Some(crate::savegame::story_for_file(
            &world.ecs().resource::<Interface>().story_so_far,
        ));
    }
    let base_bytes = target
        .base_bytes_arc
        .clone()
        .or_else(|| target.base_bytes.map(Arc::from));
    Ok(PreparedSlotWrite {
        save,
        meta,
        name: name.to_owned(),
        base_das,
        base_bytes,
        characters: target.characters.map(Path::to_path_buf),
        saves,
        character,
        explicit_slot,
        allow_replace,
        cosave: target.cosave.map(<[u8]>::to_vec),
        screenshot: target.screenshot.map(<[u8]>::to_vec),
    })
}

/// Serializes and atomically publishes a [`PreparedSlotWrite`] to disk (safe to run on a background I/O thread).
pub fn execute_slot_write(prepared: PreparedSlotWrite) -> Result<Made, String> {
    execute_slot_write_with_base(prepared, None)
}

fn execute_slot_write_with_base(prepared: PreparedSlotWrite, borrowed_base: Option<&[u8]>) -> Result<Made, String> {
    let PreparedSlotWrite {
        save,
        mut meta,
        name,
        base_das,
        base_bytes,
        characters,
        saves,
        character,
        explicit_slot,
        allow_replace,
        cosave,
        screenshot,
    } = prepared;
    let base_folder = base_das.as_ref().and_then(|d| d.parent());
    let owned_original;
    let original: &[u8] = if let Some(bytes) = borrowed_base {
        bytes
    } else if let Some(ref bytes) = base_bytes {
        bytes
    } else {
        owned_original = match &base_das {
            Some(das) => std::fs::read(das).map_err(|e| format!("{}: {e}", das.display()))?,
            None => paragon_formats::save::blank(),
        };
        &owned_original
    };
    let written = save.write_original(original)?;
    // The metadata, made fresh for every save as `WriteMetadata` (0x00648110) makes it, its `CreateMetaFile`
    // (0x00648050) first: core's blank metadata with this one's fields set, nothing of the base's `.das.met` taken.
    meta.seconds_played = save.seconds_played;
    meta.name.clone_from(&name);
    let met = meta.write(None)?;
    // In debug builds, read back before anything is touched to verify round-trip integrity.
    #[cfg(debug_assertions)]
    verify(&save, &written.bytes, &met)?;
    // Build the full slot contents (including any mod co-save sidecar) inside a private per-writer directory under
    // `<saves>/.staging/` — completely outside the catalog namespace and never colliding with concurrent writers.
    let staging_root = saves.join(STAGING_DIR);
    std::fs::create_dir_all(&staging_root).map_err(|e| format!("{}: {e}", staging_root.display()))?;
    let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
    let staging = staging_root.join(format!("stage-{}-{seq}", std::process::id()));
    std::fs::create_dir(&staging).map_err(|e| format!("{}: {e}", staging.display()))?;
    // The save's name with what a file name cannot hold dropped (`SaveGame::Write` 0x00646377), `savegame` for an
    // autosave or a quicksave, which have none; a save laid over a base of the profile's keeps the base's file name. In
    // a characters folder of Paragon's own, the files and the hero's picture are `SaveGame::Write`'s, the folder the
    // `PLAYERS` alias.
    let wrote = characters.as_deref().map(|root| {
        paragon_core::gui::panels::saves::save_game_write(
            &format!("{}\\", root.display()),
            &character,
            &staging.to_string_lossy(),
            &name,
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
        (None, None) => format!("{}.das", save_file_stem(&name)).into(),
    };
    let staged = (|| -> Result<(), String> {
        write_synced(&staging.join(&file), &written.bytes)?;
        write_synced(&staging.join(format!("{}.met", file.to_string_lossy())), &met)?;
        if let Some(ref cosave) = cosave {
            write_synced(&staging.join(format!("{}.cosave.json", file.to_string_lossy())), cosave)?;
        }
        if let Some(ref dds) = screenshot {
            let _ = std::fs::write(staging.join("screen.dds"), dds);
        }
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
        if let (Some(base_folder), None) = (base_folder, characters.as_deref()) {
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
        let _ = std::fs::remove_dir(&staging_root);
        return Err(e);
    }

    // Serialize recovery, slot allocation, existence checks, and publication per character `Saves` directory.
    let lock = saves_lock(&saves);
    let _guard = lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    recover_saves_dir_locked(&saves);

    // A slot chosen in Paragon's own characters folder may be one whose folder holds no save, which the write then
    // replaces through its backup like any replacement (A35); anywhere else only a folder not there is taken (A34).
    let own = characters.is_some();
    let allow_replace = allow_replace || (explicit_slot.is_none() && own);
    let slot = match explicit_slot {
        Some(s) => s,
        None => next_slot(&saves, !own),
    };
    let folder = saves.join(&slot);
    let existing = find_existing_slot(&saves, &slot);

    if !allow_replace {
        if existing.is_some() {
            let _ = std::fs::remove_dir_all(&staging);
            let _ = std::fs::remove_dir(&staging_root);
            return Err(format!("the slot {slot} exists: a write goes only to a new one"));
        }
        if let Err(e) = std::fs::rename(&staging, &folder) {
            let _ = std::fs::remove_dir_all(&staging);
            let _ = std::fs::remove_dir(&staging_root);
            return Err(format!("{}: {e}", folder.display()));
        }
    } else if let Some(existing_live) = existing {
        // Ensure `.staging` still exists after recovery cleanup.
        std::fs::create_dir_all(&staging_root).map_err(|e| {
            let _ = std::fs::remove_dir_all(&staging);
            format!("{}: {e}", staging_root.display())
        })?;
        let backup = staging_root.join(format!("{BACKUP_PREFIX}{slot}"));
        if let Err(e) = std::fs::rename(&existing_live, &backup) {
            let _ = std::fs::remove_dir_all(&staging);
            let _ = std::fs::remove_dir(&staging_root);
            return Err(format!("{}: {e}", existing_live.display()));
        }
        if let Err(e) = std::fs::rename(&staging, &folder) {
            let _ = std::fs::rename(&backup, &existing_live);
            let _ = std::fs::remove_dir_all(&staging);
            let _ = std::fs::remove_dir(&staging_root);
            return Err(format!("{}: {e}", folder.display()));
        }
        let _ = std::fs::remove_dir_all(&backup);
    } else if let Err(e) = std::fs::rename(&staging, &folder) {
        let _ = std::fs::remove_dir_all(&staging);
        let _ = std::fs::remove_dir(&staging_root);
        return Err(format!("{}: {e}", folder.display()));
    }

    let _ = std::fs::remove_dir(&staging_root);
    tracing::info!(slot, area=%save.campaign.entry_area, bytes=written.bytes.len(), unwritten=written.unwritten, "save written");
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
#[cfg(debug_assertions)]
fn verify(expected: &Save, bytes: &[u8], met: &[u8]) -> Result<(), String> {
    let back = crate::savegame::parse(bytes).map_err(|e| format!("the written save fails to read back: {e}"))?;
    let back_template = back.hero.as_ref().and_then(|h| h.template.as_deref()).unwrap_or("");
    let exp_template = expected.hero.as_ref().and_then(|h| h.template.as_deref()).unwrap_or("");
    if !back_template.eq_ignore_ascii_case(exp_template) {
        return Err("the written save's hero is not the one given".into());
    }
    let back_pool = back.party.as_ref().map_or(0, |p| p.pool.len());
    let exp_pool = expected.party.as_ref().map_or(0, |p| p.pool.len());
    if back_pool != exp_pool {
        return Err("the written save's pool is not the one given".into());
    }
    for a in &expected.areas {
        if !back.area_tags().any(|t| t.eq_ignore_ascii_case(&a.tag)) {
            return Err(format!("the written save lacks the area {}", a.tag));
        }
    }
    crate::savegame::meta(met).map_err(|e| format!("the written metadata fails to read back: {e}"))?;
    Ok(())
}
