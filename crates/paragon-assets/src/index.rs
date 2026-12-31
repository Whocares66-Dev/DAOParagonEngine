use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use paragon_formats::erf;

use crate::{Error, Result, campaign, install, language, pak, profile, texture_folder, voice};

/// One file entry inside a mounted runtime mod override folder or `.pak` mod archive.
#[derive(Clone, Debug)]
enum OverlayEntry {
    Loose(PathBuf),
    Erf {
        archive: Arc<PathBuf>,
        header: erf::Header,
        offset: u32,
        packed: u32,
        size: u32,
    },
    Pak {
        archive: Arc<PathBuf>,
        meta: pak::EntryMeta,
    },
}

/// One mounted runtime mod override directory or packaged `.pak` mod (`DAOLib` `AddFolder`/`RemoveFolder` parity).
#[derive(Clone, Debug)]
struct ModOverlayFolder {
    mod_id: String,
    root: PathBuf,
    files: HashMap<String, OverlayEntry>,
}

/// One in-memory virtual file overlaid by a mod.
#[derive(Clone, Debug)]
struct ModVirtualFile {
    mod_id: String,
    name: String,
    bytes: Arc<[u8]>,
}

/// Runtime mod asset overlays searched after user `override/` and ahead of add-ins/packages/archives.
#[derive(Clone, Default)]
struct ModOverlays {
    folders: Vec<ModOverlayFolder>,
    virtual_files: Vec<ModVirtualFile>,
    open: Arc<install::OpenArchiveCache<PathBuf>>,
}

enum OverlayHit {
    Virtual(Arc<[u8]>),
    Entry(OverlayEntry, Arc<install::OpenArchiveCache<PathBuf>>),
}

impl ModOverlays {
    fn is_empty(&self) -> bool {
        self.folders.is_empty() && self.virtual_files.is_empty()
    }

    fn lookup(&self, lower_name: &str) -> Option<OverlayHit> {
        for vf in self.virtual_files.iter().rev() {
            if vf.name == lower_name {
                return Some(OverlayHit::Virtual(Arc::clone(&vf.bytes)));
            }
        }
        for folder in self.folders.iter().rev() {
            if let Some(entry) = folder.files.get(lower_name) {
                return Some(OverlayHit::Entry(entry.clone(), Arc::clone(&self.open)));
            }
        }
        None
    }

    fn has(&self, lower_name: &str) -> bool {
        self.virtual_files.iter().any(|vf| vf.name == lower_name)
            || self.folders.iter().any(|f| f.files.contains_key(lower_name))
    }

    fn file(&self, lower_name: &str) -> Option<PathBuf> {
        for folder in self.folders.iter().rev() {
            if let Some(OverlayEntry::Loose(path)) = folder.files.get(lower_name) {
                return Some(path.clone());
            }
        }
        None
    }

    fn all_names(&self) -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        for folder in &self.folders {
            names.extend(folder.files.keys().cloned());
        }
        for vf in &self.virtual_files {
            names.insert(vf.name.clone());
        }
        names
    }
}

fn read_overlay_entry(
    entry: &OverlayEntry,
    open: &install::OpenArchiveCache<PathBuf>,
    keys: &erf::KeyRing,
) -> std::result::Result<Vec<u8>, install::ReadFailure> {
    match entry {
        OverlayEntry::Loose(path) => {
            std::fs::read(path).map_err(|e| install::ReadFailure::ReadError(format!("{}: {e}", path.display())))
        }
        OverlayEntry::Pak { archive, meta } => {
            let opened = open
                .get_or_open(archive.as_ref().clone(), || archive.as_ref().clone())
                .map_err(install::ReadFailure::ReadError)?
                .ok_or_else(|| install::ReadFailure::NotFound(format!("archive {} vanished", archive.display())))?;
            match pak::read_entry_meta_from_file(&opened.file, opened.len, meta) {
                Ok(bytes) => Ok(bytes),
                Err(e) => {
                    open.evict(archive.as_ref());
                    Err(install::ReadFailure::ReadError(format!("{}: {e}", archive.display())))
                }
            }
        }
        OverlayEntry::Erf {
            archive,
            header,
            offset,
            packed,
            size,
        } => {
            let opened = open
                .get_or_open(archive.as_ref().clone(), || archive.as_ref().clone())
                .map_err(install::ReadFailure::ReadError)?
                .ok_or_else(|| install::ReadFailure::NotFound(format!("archive {} vanished", archive.display())))?;
            let read_raw = |stored_len: u32| -> std::result::Result<Vec<u8>, install::ReadFailure> {
                let end = u64::from(*offset).checked_add(u64::from(stored_len));
                if end.is_none_or(|e| e > opened.len) {
                    open.evict(archive.as_ref());
                    return Err(install::ReadFailure::ReadError(format!(
                        "{}: archive entry ({offset}..+{stored_len}) exceeds file size {}",
                        archive.display(),
                        opened.len
                    )));
                }
                let mut buf = vec![0u8; stored_len as usize];
                if let Err(e) = install::read_exact_at(&opened.file, u64::from(*offset), &mut buf) {
                    open.evict(archive.as_ref());
                    return Err(install::ReadFailure::ReadError(format!("{}: {e}", archive.display())));
                }
                Ok(buf)
            };
            if header.readable() {
                return read_raw(*size);
            }
            let Some(cipher) = keys.cipher_for(header) else {
                return Err(install::ReadFailure::NotFound(format!(
                    "{}: encrypted ERF entry has no key",
                    archive.display()
                )));
            };
            if !packed.is_multiple_of(8) || *size > *packed {
                return Err(install::ReadFailure::ReadError(format!(
                    "{}: invalid encrypted entry sizes: size={size}, packed={packed}",
                    archive.display()
                )));
            }
            let mut buf = read_raw(*packed)?;
            cipher
                .decrypt_in_place(&mut buf)
                .map_err(|e| install::ReadFailure::ReadError(format!("{}: {e}", archive.display())))?;
            buf.truncate(*size as usize);
            Ok(buf)
        }
    }
}

fn collect_folder_entries(
    root: &Path,
    dir: &Path,
    loose: &mut Vec<(String, String, String, PathBuf)>,
    archives: &mut Vec<(String, String, PathBuf)>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_folder_entries(root, &path, loose, archives);
        } else if path.is_file()
            && let Some(file_name) = path.file_name().and_then(|n| n.to_str())
        {
            let lower_name = file_name.to_ascii_lowercase();
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            let ext = lower_name.rsplit_once('.').map_or("", |(_, e)| e);
            if ext == "erf" || ext == "pak" {
                archives.push((rel.to_ascii_lowercase(), rel, path));
            } else if lower_name != "manifest.xml" && paragon_formats::resources::is_valid_resource_name(file_name) {
                loose.push((rel.to_ascii_lowercase(), rel, lower_name, path));
            }
        }
    }
}

fn index_pak_archive(archive_path: &Path, override_prefix_only: bool, out: &mut HashMap<String, OverlayEntry>) {
    let Ok(mut dir) = pak::read_directory(archive_path) else {
        return;
    };
    dir.entries.sort_by(|a, b| {
        a.path
            .to_ascii_lowercase()
            .cmp(&b.path.to_ascii_lowercase())
            .then_with(|| a.path.cmp(&b.path))
    });
    let archive = Arc::new(archive_path.to_path_buf());
    for entry in dir.entries {
        if override_prefix_only {
            let under_override = entry
                .path
                .get(..9)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("override/"));
            if !under_override {
                continue;
            }
        }
        if entry.name == "manifest.xml" || !paragon_formats::resources::is_valid_resource_name(&entry.name) {
            continue;
        }
        out.insert(
            entry.name,
            OverlayEntry::Pak {
                archive: Arc::clone(&archive),
                meta: entry.meta,
            },
        );
    }
}

fn index_erf_archive(archive_path: &Path, keys: &erf::KeyRing, out: &mut HashMap<String, OverlayEntry>) {
    let Ok(file) = File::open(archive_path) else {
        return;
    };
    let Ok(dir) = install::read_erf_directory_from_file(&file) else {
        return;
    };
    if !dir.header.readable() && keys.cipher_for(&dir.header).is_none() {
        return;
    }
    let archive = Arc::new(archive_path.to_path_buf());
    for entry in dir.entries {
        if entry.name.is_empty() || entry.size == 0 {
            continue;
        }
        let lower = entry.name.to_ascii_lowercase();
        out.insert(
            lower,
            OverlayEntry::Erf {
                archive: Arc::clone(&archive),
                header: dir.header,
                offset: entry.offset,
                packed: entry.packed,
                size: entry.size,
            },
        );
    }
}

fn scan_override_source(root: &Path, keys: &erf::KeyRing, out: &mut HashMap<String, OverlayEntry>) {
    if root.is_file() {
        let is_pak = root
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("pak"));
        if is_pak {
            index_pak_archive(root, true, out);
        }
        return;
    }
    let mut loose = Vec::new();
    let mut archives = Vec::new();
    collect_folder_entries(root, root, &mut loose, &mut archives);
    // Archives mount first in ascending relative path order (later alphabetical archive overrides earlier),
    // then loose files mount on top so loose files always take precedence over archives in the same folder.
    archives.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    for (_, _, path) in archives {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext == "pak" {
            index_pak_archive(&path, false, out);
        } else if ext == "erf" {
            index_erf_archive(&path, keys, out);
        }
    }
    loose.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    for (_, _, name, path) in loose {
        out.insert(name, OverlayEntry::Loose(path));
    }
}

struct MergedNames<I: Iterator> {
    base: std::iter::Peekable<I>,
    extra: std::iter::Peekable<std::collections::btree_set::IntoIter<String>>,
}

impl<'a, I> Iterator for MergedNames<I>
where
    I: Iterator<Item = &'a str>,
{
    type Item = String;

    fn next(&mut self) -> Option<String> {
        match (self.base.peek().copied(), self.extra.peek().map(String::as_str)) {
            (Some(b), Some(e)) => match b.cmp(e) {
                std::cmp::Ordering::Less => self.base.next().map(str::to_owned),
                std::cmp::Ordering::Greater => self.extra.next(),
                std::cmp::Ordering::Equal => {
                    self.base.next();
                    self.extra.next()
                }
            },
            (Some(_), None) => self.base.next().map(str::to_owned),
            (None, Some(_)) => self.extra.next(),
            (None, None) => None,
        }
    }
}

/// An install's index, runtime mod asset overlays, and what Paragon's own readers keep of it ([`Index::kept`]).
pub struct Index(install::InstallIndex, Kept, RwLock<ModOverlays>, AtomicU64);

/// Values made of an install by Paragon's own readers (paragon-data's tables), one of a type, dropped with the index.
#[derive(Default)]
struct Kept(std::sync::Mutex<Vec<std::sync::Arc<dyn std::any::Any + Send + Sync>>>);

impl Index {
    /// Monotonic counter bumped whenever runtime mod overlays are added, removed, or reloaded.
    pub fn overlay_generation(&self) -> u64 {
        self.3.load(Ordering::Acquire)
    }

    /// The value of type `T` kept on this install, made by `make` the first time it is asked for, the same one
    /// after. `make` runs under the lock that guards the kept values, so it asks for no other kept value.
    pub fn kept<T: std::any::Any + Send + Sync>(&self, make: impl FnOnce() -> T) -> std::sync::Arc<T> {
        let mut kept = self.1.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(found) = kept.iter().find(|value| value.as_ref().is::<T>()) {
            return std::sync::Arc::clone(found).downcast::<T>().expect("matched kept type");
        }
        let made = std::sync::Arc::new(make());
        kept.push(made.clone());
        made
    }

    /// Drops cached reader values (e.g., M2DA tables) so subsequent reads pick up newly mounted overlays.
    pub fn clear_kept(&self) {
        self.1
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        self.3.fetch_add(1, Ordering::Release);
    }

    /// Mounts a mod's override directory (loose files, `.erf`, and `.pak` archives) or a single-file `.pak` mod
    /// archive (`override/` entries) dynamically (`DAOLib` `AddFolder` parity), searched behind the user's
    /// `override/` folder and ahead of add-ins, packages, and base archives. Returns the number of files indexed.
    pub fn add_override_folder(&self, mod_id: &str, folder: impl AsRef<Path>) -> usize {
        let root = folder.as_ref().to_path_buf();
        let mut files = HashMap::new();
        scan_override_source(&root, self.0.keys(), &mut files);
        let count = files.len();
        {
            let mut overlays = self.2.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            overlays.folders.retain(|f| !(f.mod_id == mod_id && f.root == root));
            overlays.folders.push(ModOverlayFolder {
                mod_id: mod_id.to_owned(),
                root,
                files,
            });
            overlays.open.clear();
        }
        self.clear_kept();
        count
    }

    /// Unmounts a previously added mod override directory or `.pak` archive (`DAOLib` `RemoveFolder` parity).
    pub fn remove_override_folder(&self, mod_id: &str, folder: impl AsRef<Path>) -> bool {
        let root = folder.as_ref();
        let removed = {
            let mut overlays = self.2.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            let before = overlays.folders.len();
            overlays.folders.retain(|f| !(f.mod_id == mod_id && f.root == root));
            let changed = overlays.folders.len() != before;
            if changed {
                overlays.open.clear();
            }
            changed
        };
        if removed {
            self.clear_kept();
        }
        removed
    }

    /// Rescans all currently mounted mod override directories and `.pak` archives on disk (for live-reload workflows).
    pub fn reload_override_folders(&self) {
        {
            let mut overlays = self.2.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            for folder in &mut overlays.folders {
                folder.files.clear();
                scan_override_source(&folder.root, self.0.keys(), &mut folder.files);
            }
            overlays.open.clear();
        }
        self.clear_kept();
    }

    /// Registers or replaces an in-memory virtual file overlay for `mod_id`.
    pub fn add_virtual_file(&self, mod_id: &str, name: &str, bytes: impl Into<Vec<u8>>) {
        let lower = name.to_ascii_lowercase();
        let bytes: Arc<[u8]> = bytes.into().into();
        {
            let mut overlays = self.2.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            overlays
                .virtual_files
                .retain(|v| !(v.mod_id == mod_id && v.name == lower));
            overlays.virtual_files.push(ModVirtualFile {
                mod_id: mod_id.to_owned(),
                name: lower,
                bytes,
            });
        }
        self.clear_kept();
    }

    /// Removes one virtual file registered by `mod_id`.
    pub fn remove_virtual_file(&self, mod_id: &str, name: &str) -> bool {
        let lower = name.to_ascii_lowercase();
        let removed = {
            let mut overlays = self.2.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            let before = overlays.virtual_files.len();
            overlays
                .virtual_files
                .retain(|v| !(v.mod_id == mod_id && v.name == lower));
            overlays.virtual_files.len() != before
        };
        if removed {
            self.clear_kept();
        }
        removed
    }

    /// Removes all override folders and virtual files registered by `mod_id`.
    pub fn remove_mod_overlays(&self, mod_id: &str) {
        let changed = {
            let mut overlays = self.2.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            let before = overlays.folders.len() + overlays.virtual_files.len();
            overlays.folders.retain(|f| f.mod_id != mod_id);
            overlays.virtual_files.retain(|v| v.mod_id != mod_id);
            let removed = overlays.folders.len() + overlays.virtual_files.len() != before;
            if removed {
                overlays.open.clear();
            }
            removed
        };
        if changed {
            self.clear_kept();
        }
    }

    /// Lists all mounted runtime mod override folders as `(mod_id, path, file_count)`.
    pub fn overlay_folders(&self) -> Vec<(String, PathBuf, usize)> {
        let overlays = self.2.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        overlays
            .folders
            .iter()
            .map(|f| (f.mod_id.clone(), f.root.clone(), f.files.len()))
            .collect()
    }
}

/// An add-in AddIns.xml lists (what the add-in manager's `AddInRecord` holds): its name and its title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddInRecord {
    /// The record's UID (+0x1C), which names its credits file: "DAO_PRC_CP_1".
    pub name: String,
    /// Its title in the game's language (`AddInRecord::GetLocalizedText` 0x005EDEE0): the Title's
    /// text in the Locale, en-us's for a Locale it has no slot for, never the DefaultText; empty where it has none.
    pub title: String,
}

impl Index {
    /// Reads an install: every source, every archive's directory, in the game's order.
    /// `cache` keeps the directories between runs (seconds saved each start).
    pub fn build(game: &Path, documents: Option<&Path>, cache: Option<&Path>) -> Result<Self> {
        Self::build_with_copies(game, documents, cache, None)
    }

    /// Copies any mounted runtime mod overlays (folders and virtual files) from `other` into `self`
    /// so rebuilding an [`Index`] for a new campaign preserves active mod overlays.
    pub fn copy_mod_overlays_from(&self, other: &Self) {
        let copied = other
            .2
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if !copied.is_empty() {
            *self.2.write().unwrap_or_else(std::sync::PoisonError::into_inner) = copied;
            self.clear_kept();
        }
    }

    /// Reads an install for an explicit campaign name (e.g. `"Single Player"`, `"DAO_PRC_EP_1"`, `"DAO_PRC_LEL"`),
    /// without mutating the process-global campaign setting.
    pub fn build_for_campaign(
        game: &Path,
        documents: Option<&Path>,
        cache: Option<&Path>,
        campaign_name: &str,
    ) -> Result<Self> {
        Self::build_for_campaign_with_copies(game, documents, cache, None, campaign_name)
    }

    /// Like [`Index::build_for_campaign`], also accepting an optional folder of plain archive copies.
    pub fn build_for_campaign_with_copies(
        game: &Path,
        documents: Option<&Path>,
        cache: Option<&Path>,
        copies: Option<&Path>,
        campaign_name: &str,
    ) -> Result<Self> {
        let _phase = profile::phase("core Index::build_for_campaign");
        Self::build_index(game, documents, cache, copies, campaign_name.to_owned())
    }

    /// [`Index::build`] with a local folder of plain copies of encrypted/compressed archives.
    pub fn build_with_copies(
        game: &Path,
        documents: Option<&Path>,
        cache: Option<&Path>,
        copies: Option<&Path>,
    ) -> Result<Self> {
        let _phase = profile::phase("core Index::build");
        Self::build_index(game, documents, cache, copies, campaign())
    }

    fn build_index(
        game: &Path,
        documents: Option<&Path>,
        cache: Option<&Path>,
        copies: Option<&Path>,
        campaign: String,
    ) -> Result<Self> {
        let options = install::Options {
            campaign,
            language: language(),
            voice: voice(),
            textures: texture_folder().to_owned(),
            plugins: None,
            cache: cache.map(Path::to_path_buf),
            archive_copies: copies.map(Path::to_path_buf),
        };
        let inner = install::InstallIndex::build_with_options(game, documents, options).map_err(Error)?;
        Ok(Self(
            inner,
            Kept::default(),
            RwLock::new(ModOverlays::default()),
            AtomicU64::new(0),
        ))
    }

    /// The package names mounted for the active campaign (e.g. `["core_ep1"]` for Awakening).
    pub fn packages(&self) -> &[String] {
        self.0.packages()
    }

    /// The game directory, profile and campaign this index was built for.
    pub fn add_in_context(&self) -> (&Path, Option<&Path>, &str) {
        self.0.add_in_context()
    }

    /// The `.cif` stems preloaded for `module`: enabled content add-ins extending `module` followed by content offers
    /// extending `module` (delegates to [`install::InstallIndex::module_cif_names`]).
    pub fn module_cif_names(&self, records: &[paragon_formats::addins::AddInRecord], module: &str) -> Vec<String> {
        self.0.module_cif_names(records, module)
    }

    /// Whether an add-in is installed, enabled in AddIns.xml and wholly readable, ignoring UID case.
    pub fn whole(&self, uid: &str) -> bool {
        self.0.whole(uid)
    }

    /// The add-ins AddIns.xml lists, in its order (the add-in manager's records, which the credits' entries walk,
    /// 0x0064D7A0): each one's name (the record's +0x1C) and title in the game's language ([`language`]).
    pub fn addins(&self) -> Vec<AddInRecord> {
        self.addins_in(&language())
    }

    /// [`Index::addins`] with the options' Locale given.
    pub fn addins_in(&self, locale: &str) -> Vec<AddInRecord> {
        self.0
            .addins()
            .iter()
            .map(|record| AddInRecord {
                name: record.uid.clone(),
                title: install::title_in(record, locale).to_owned(),
            })
            .collect()
    }

    /// Every resource's name, lower case, sorted (including visible mod overlays).
    pub fn names(&self) -> impl Iterator<Item = String> + '_ {
        let extra = {
            let overlays = self.2.read().unwrap_or_else(std::sync::PoisonError::into_inner);
            if overlays.is_empty() {
                BTreeSet::new()
            } else {
                overlays.all_names()
            }
        };
        MergedNames {
            base: self.0.names().peekable(),
            extra: extra.into_iter().peekable(),
        }
    }

    /// Whether [`Index::read`] finds a copy of the resource to read (the read itself can still fail).
    pub fn has(&self, name: &str) -> bool {
        if self.0.has(name) {
            return true;
        }
        let overlays = self.2.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        !overlays.is_empty() && overlays.has(&name.to_ascii_lowercase())
    }

    /// The path of the first copy the game takes that is a file of its own (a Bink movie: the engine finds those among
    /// its folder sources, never in an archive).
    pub fn file(&self, name: &str) -> Option<std::path::PathBuf> {
        if self.0.has_user_loose_override(name) {
            return self.0.file(name);
        }
        {
            let overlays = self.2.read().unwrap_or_else(std::sync::PoisonError::into_inner);
            if !overlays.is_empty()
                && let Some(path) = overlays.file(&name.to_ascii_lowercase())
            {
                return Some(path);
            }
        }
        self.0.file(name)
    }

    /// The bytes of the copy the game takes (a level's own copies count).
    pub fn read(&self, name: &str) -> Result<Vec<u8>> {
        self.read_resource(name).map_err(|e| Error(e.to_string()))
    }

    /// Reads `name` from active campaign/mod overlays first, falling back to enabled inactive-campaign
    /// copies (`Unused::Campaign`, e.g. imported Origins/DLC `.uti` item templates in standalone DLCs).
    ///
    /// Improvement over the exe (cb02f63b0), kept deliberately: `CCItem::LoadTemplate` (0x00755820) fails where the
    /// mounted campaign lacks the template, so items imported into a DLC campaign do not resolve in vanilla.
    pub fn read_with_campaign_fallback(&self, name: &str) -> Result<Vec<u8>> {
        self.read_resource_with_campaign_fallback(name)
            .map_err(|e| Error(e.to_string()))
    }

    /// Returns no bytes for an absent resource and a named error for a failed read.
    pub(crate) fn read_optional(&self, name: &str) -> Result<Option<Vec<u8>>> {
        Self::optional_result(name, self.read_resource(name))
    }

    /// Like [`Self::read_optional`], falling back to enabled inactive-campaign copies on `NotFound`.
    pub(crate) fn read_optional_with_campaign_fallback(&self, name: &str) -> Result<Option<Vec<u8>>> {
        Self::optional_result(name, self.read_resource_with_campaign_fallback(name))
    }

    fn optional_result(
        name: &str,
        result: std::result::Result<Vec<u8>, install::ReadFailure>,
    ) -> Result<Option<Vec<u8>>> {
        match result {
            Ok(bytes) => Ok(Some(bytes)),
            Err(install::ReadFailure::NotFound(_)) => Ok(None),
            Err(install::ReadFailure::ReadError(detail)) => Err(Error(
                install::ReadFailure::ReadError(format!("{name}: {detail}")).to_string(),
            )),
        }
    }

    fn read_resource_with_campaign_fallback(&self, name: &str) -> std::result::Result<Vec<u8>, install::ReadFailure> {
        match self.read_resource(name) {
            Err(install::ReadFailure::NotFound(_)) => self.0.read_with_campaign_fallback(name),
            other => other,
        }
    }

    fn read_overlay(&self, name: &str) -> Option<std::result::Result<Vec<u8>, install::ReadFailure>> {
        let hit = {
            let overlays = self.2.read().unwrap_or_else(std::sync::PoisonError::into_inner);
            if overlays.is_empty() {
                None
            } else {
                overlays.lookup(&name.to_ascii_lowercase())
            }
        };
        match hit {
            Some(OverlayHit::Virtual(bytes)) => Some(Ok(bytes.to_vec())),
            Some(OverlayHit::Entry(entry, open)) => Some(read_overlay_entry(&entry, &open, self.0.keys())),
            None => None,
        }
    }

    fn read_resource(&self, name: &str) -> std::result::Result<Vec<u8>, install::ReadFailure> {
        let _phase = profile::phase("core Index::read");
        if !self.0.has_user_override(name)
            && let Some(res) = self.read_overlay(name)
        {
            return res;
        }
        self.0.read(name)
    }

    /// The bytes of the copy the game takes with no plugin override installed.
    pub fn read_shipped(&self, name: &str) -> Result<Vec<u8>> {
        self.0.read_shipped(name).map_err(|e| Error(e.to_string()))
    }

    /// Orders base install files with active mod overlays placed strictly behind user `override/` and ahead of
    /// plugins/add-ins/packages/core so overlay-only `.gda` parts override base rows.
    fn merge_listed(&self, exclude_env: bool, predicate: impl Fn(&str) -> bool) -> Vec<String> {
        let base_files = self.0.files_where(exclude_env, &predicate);
        let overlays = self.2.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        if overlays.is_empty() {
            drop(overlays);
            return base_files.into_iter().map(str::to_owned).collect();
        }
        let split = base_files
            .iter()
            .take_while(|name| self.0.has_user_override(name))
            .count();
        let (user, remaining) = base_files.split_at(split);
        let mut out = user.to_vec();
        let mut seen: HashSet<&str> = user.iter().copied().collect();
        for file in overlays.virtual_files.iter().rev() {
            if predicate(&file.name) && seen.insert(&file.name) {
                out.push(&file.name);
            }
        }
        for folder in overlays.folders.iter().rev() {
            let start = out.len();
            for name in folder.files.keys() {
                if predicate(name) && seen.insert(name) {
                    out.push(name);
                }
            }
            out[start..].sort_unstable();
        }
        // Install names are unique, so only names already supplied above can collide.
        out.extend(remaining.iter().copied().filter(|name| !seen.contains(name)));
        out.into_iter().map(str::to_owned).collect()
    }

    /// The standalone listing for GdaStore::LoadEnvironmentTables (0x004E0EA0).
    pub(crate) fn standalone_gdas(&self) -> Vec<String> {
        self.merge_listed(true, |name| name.ends_with(".gda"))
    }

    /// The table files whose names start with `prefix` (any case), in the order the game lists them.
    pub fn prefix_files(&self, prefix: &str) -> Result<Vec<String>> {
        Ok(self.merge_listed(false, |name| {
            name.ends_with(".gda")
                && name
                    .get(..prefix.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
        }))
    }

    /// The files of a type (`extension` with its dot, any case: ".map"), in the order the game lists them.
    pub fn listed_files(&self, extension: &str) -> Result<Vec<String>> {
        Ok(self.merge_listed(false, |name| {
            name.len()
                .checked_sub(extension.len())
                .and_then(|start| name.get(start..))
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case(extension))
        }))
    }

    #[cfg(test)]
    pub(crate) fn from_install(inner: install::InstallIndex) -> Self {
        Self(
            inner,
            Kept::default(),
            RwLock::new(ModOverlays::default()),
            AtomicU64::new(0),
        )
    }

    pub(crate) fn talk_table_stems(&self) -> Vec<String> {
        self.0.talk_table_stems()
    }

    pub(crate) fn fallback_talk_table_stems(&self) -> Vec<String> {
        self.0.fallback_talk_table_stems()
    }

    /// The text locale this index was built for (e.g. `"en-us"`, `"ru-ru"`), ASCII lower-case.
    pub fn language(&self) -> &str {
        self.0.language()
    }

    pub(crate) fn has_text_copy(&self, name: &str) -> bool {
        if self.0.has_text_copy(name) {
            return true;
        }
        let overlays = self.2.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        !overlays.is_empty() && overlays.has(&name.to_ascii_lowercase())
    }

    pub(crate) fn has_any_campaign_text_copy(&self, name: &str) -> bool {
        self.0.has_any_campaign_text_copy(name)
    }

    pub(crate) fn read_text_copy(&self, name: &str) -> Result<Vec<u8>> {
        if !self.0.has_user_text_override(name)
            && let Some(res) = self.read_overlay(name)
        {
            return res.map_err(|e| Error(e.to_string()));
        }
        self.0.read_text_copy(name).map_err(|e| Error(e.to_string()))
    }

    pub(crate) fn read_any_campaign_text_copy(&self, name: &str) -> Result<Vec<u8>> {
        self.0
            .read_any_campaign_text_copy(name)
            .map_err(|e| Error(e.to_string()))
    }
}

#[cfg(test)]
mod overlay_tests {
    use super::*;

    #[test]
    fn mod_overlay_folders_and_virtual_files_respect_user_override_priority() {
        let dir = std::env::temp_dir().join(format!("paragon_overlay_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        let docs = dir.join("docs");
        let mod_override = dir.join("mod_override");
        std::fs::create_dir_all(game.join("packages/core/data")).unwrap();
        std::fs::create_dir_all(docs.join("packages/core/override")).unwrap();
        std::fs::create_dir_all(mod_override.join("sub")).unwrap();

        std::fs::write(docs.join("packages/core/override/user_wins.txt"), b"from_user").unwrap();
        std::fs::write(mod_override.join("user_wins.txt"), b"from_mod").unwrap();
        std::fs::write(mod_override.join("sub/mod_only.txt"), b"mod_disk").unwrap();
        std::fs::write(mod_override.join("abi_mod_extra.gda"), b"gda_bytes").unwrap();

        let index = Index::build(&game, Some(&docs), None).unwrap();
        assert_eq!(index.add_override_folder("test_mod", &mod_override), 3);
        assert!(index.has("mod_only.txt"));
        assert_eq!(index.read("mod_only.txt").unwrap(), b"mod_disk");
        // User's override/ always beats mod override folders.
        assert_eq!(index.read("user_wins.txt").unwrap(), b"from_user");
        // Additive .gda files appear in prefix_files().
        let prefixed = index.prefix_files("abi_").unwrap();
        assert!(prefixed.contains(&"abi_mod_extra.gda".to_owned()));

        // Virtual file overlays a mod disk file, still below user override/.
        index.add_virtual_file("test_mod", "mod_only.txt", b"mod_mem".to_vec());
        assert_eq!(index.read("mod_only.txt").unwrap(), b"mod_mem");
        index.add_virtual_file("test_mod", "user_wins.txt", b"mod_mem".to_vec());
        assert_eq!(index.read("user_wins.txt").unwrap(), b"from_user");

        assert!(index.remove_override_folder("test_mod", &mod_override));
        assert!(index.remove_virtual_file("test_mod", "mod_only.txt"));
        assert!(!index.has("mod_only.txt"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_includes_mod_overlays_sorted_and_deduplicated() {
        let dir = std::env::temp_dir().join(format!("paragon_overlay_names_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        let mod_override = dir.join("mod_override");
        std::fs::create_dir_all(game.join("packages/core/override")).unwrap();
        std::fs::create_dir_all(&mod_override).unwrap();

        std::fs::write(game.join("packages/core/override/base_m.xml"), b"base").unwrap();
        std::fs::write(mod_override.join("atl_mod_a_dat.xml"), b"disk_xml").unwrap();
        std::fs::write(mod_override.join("base_m.xml"), b"mod_dup").unwrap();

        let index = Index::build(&game, None, None).unwrap();
        index.add_override_folder("test_mod", &mod_override);
        index.add_virtual_file("test_mod", "ats_mod_z_dat.xml", b"virt_xml".to_vec());

        let names: Vec<String> = index.names().collect();
        assert_eq!(names, vec!["atl_mod_a_dat.xml", "ats_mod_z_dat.xml", "base_m.xml"]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_names_in_override_folder_resolve_deterministically_by_relative_path() {
        let dir = std::env::temp_dir().join(format!("paragon_overlay_dup_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        std::fs::create_dir_all(game.join("packages/core/data")).unwrap();

        // Build two folders with the same files created in opposite directory orders.
        let folder1 = dir.join("folder1");
        std::fs::create_dir_all(folder1.join("a_sub")).unwrap();
        std::fs::create_dir_all(folder1.join("z_sub")).unwrap();
        std::fs::write(folder1.join("a_sub/shared.txt"), b"from_a").unwrap();
        std::fs::write(folder1.join("z_sub/shared.txt"), b"from_z").unwrap();

        let folder2 = dir.join("folder2");
        std::fs::create_dir_all(folder2.join("z_sub")).unwrap();
        std::fs::create_dir_all(folder2.join("a_sub")).unwrap();
        std::fs::write(folder2.join("z_sub/shared.txt"), b"from_z").unwrap();
        std::fs::write(folder2.join("a_sub/shared.txt"), b"from_a").unwrap();

        let index1 = Index::build(&game, None, None).unwrap();
        index1.add_override_folder("m", &folder1);
        let index2 = Index::build(&game, None, None).unwrap();
        index2.add_override_folder("m", &folder2);

        assert_eq!(index1.read("shared.txt").unwrap(), b"from_z");
        assert_eq!(index2.read("shared.txt").unwrap(), b"from_z");
        index1.reload_override_folders();
        assert_eq!(index1.read("shared.txt").unwrap(), b"from_z");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn overlay_gda_parts_precede_base_and_stay_behind_user_override_and_tlk_overlays_work() {
        let dir = std::env::temp_dir().join(format!("paragon_overlay_gda_tlk_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        let docs = dir.join("docs");
        let mod_a = dir.join("mod_a");
        let mod_b = dir.join("mod_b");
        std::fs::create_dir_all(game.join("packages/core/data/talktables")).unwrap();
        std::fs::create_dir_all(game.join("packages/core/override")).unwrap();
        std::fs::create_dir_all(docs.join("packages/core/override")).unwrap();
        std::fs::create_dir_all(&mod_a).unwrap();
        std::fs::create_dir_all(&mod_b).unwrap();

        std::fs::write(game.join("packages/core/data/abi_base.gda"), b"base").unwrap();
        std::fs::write(docs.join("packages/core/override/abi_user.gda"), b"user").unwrap();
        std::fs::write(mod_a.join("abi_mod_a.gda"), b"mod_a").unwrap();
        std::fs::write(mod_b.join("abi_mod_b.gda"), b"mod_b").unwrap();
        std::fs::write(game.join("packages/core/override/abi_game.gda"), b"game").unwrap();
        std::fs::write(game.join("packages/core/override/abi_user.gda"), b"shadowed").unwrap();
        std::fs::write(game.join("packages/core/data/abi_shared.gda"), b"shadowed").unwrap();
        for folder in [&mod_a, &mod_b] {
            for name in ["abi_user.gda", "abi_game.gda", "abi_shared.gda", "abi_virt.gda"] {
                std::fs::write(folder.join(name), b"disk").unwrap();
            }
        }

        std::fs::write(game.join("packages/core/data/talktables/core_en-us.tlk"), b"base_tlk").unwrap();
        std::fs::write(mod_a.join("core_en-us.tlk"), b"mod_tlk").unwrap();
        std::fs::write(mod_a.join("mod_extra_en-us.tlk"), b"mod_extra_tlk").unwrap();
        std::fs::write(docs.join("packages/core/override/user_en-us.tlk"), b"user_tlk").unwrap();
        std::fs::write(mod_a.join("user_en-us.tlk"), b"mod_loses_tlk").unwrap();

        let index = Index::build(&game, Some(&docs), None).unwrap();
        let gen0 = index.overlay_generation();
        index.add_override_folder("mod_a", &mod_a);
        let gen1 = index.overlay_generation();
        assert!(gen1 > gen0);
        index.add_override_folder("mod_b", &mod_b);
        index.add_virtual_file("older", "abi_virt.gda", b"old");
        index.add_virtual_file("older", "abi_extra.gda", b"extra");
        index.add_virtual_file("mod_v", "ABI_VIRT.GDA", b"virt");
        index.add_virtual_file("mod_v", "abi_game.gda", b"shadowed");
        index.add_virtual_file("mod_v", "abi_user.gda", b"shadowed");
        assert_eq!(index.read("abi_user.gda").unwrap(), b"user");
        assert_eq!(index.read("abi_game.gda").unwrap(), b"game");
        assert_eq!(index.read("abi_virt.gda").unwrap(), b"virt");
        let gen2 = index.overlay_generation();
        assert!(gen2 > gen1);

        // Listed order: user override -> virtual overlay -> newest mod folder -> older mod folder -> base install.
        let listed = index.listed_files(".GdA").unwrap();
        assert_eq!(
            listed,
            vec![
                "abi_user.gda",
                "abi_game.gda",
                "abi_virt.gda",
                "abi_extra.gda",
                "abi_mod_b.gda",
                "abi_shared.gda",
                "abi_mod_a.gda",
                "abi_base.gda",
            ]
        );
        let prefixed = index.prefix_files("ABI_").unwrap();
        assert_eq!(prefixed, listed);

        // Talk table reads consult ModOverlays below user overrides.
        assert!(index.has_text_copy("mod_extra_en-us.tlk"));
        assert_eq!(index.read_text_copy("mod_extra_en-us.tlk").unwrap(), b"mod_extra_tlk");
        assert_eq!(index.read_text_copy("core_en-us.tlk").unwrap(), b"mod_tlk");
        assert_eq!(index.read_text_copy("user_en-us.tlk").unwrap(), b"user_tlk");

        index.reload_override_folders();
        assert!(index.overlay_generation() > gen2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn campaign_fallback_reads_inactive_campaign_items_and_strings_below_active_campaign() {
        let dir = std::env::temp_dir().join(format!("paragon_campaign_fallback_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        std::fs::create_dir_all(game.join("packages/core/data/talktables")).unwrap();
        std::fs::create_dir_all(game.join("packages/custom_pkg/data/talktables")).unwrap();
        std::fs::create_dir_all(game.join("modules/single player/data/talktables")).unwrap();
        std::fs::create_dir_all(game.join("modules/custom_camp/data/talktables")).unwrap();
        std::fs::create_dir_all(game.join("modules/dlc_mod/data/talktables")).unwrap();

        std::fs::write(game.join("modules/single player/data/sp_only_item.uti"), b"sp_item").unwrap();
        std::fs::write(
            game.join("modules/custom_camp/data/custom_mod_item.uti"),
            b"custom_item",
        )
        .unwrap();
        std::fs::write(game.join("modules/single player/data/shared_item.uti"), b"from_sp").unwrap();
        std::fs::write(game.join("modules/dlc_mod/data/shared_item.uti"), b"from_dlc").unwrap();

        let index = Index::build_for_campaign(&game, None, None, "dlc_mod").unwrap();

        // Normal read excludes inactive campaign; campaign fallback finds both Single Player and
        // unregistered custom campaign modules while active campaign still wins.
        assert!(index.read("sp_only_item.uti").is_err());
        assert!(index.read("custom_mod_item.uti").is_err());
        assert_eq!(
            index.read_with_campaign_fallback("sp_only_item.uti").unwrap(),
            b"sp_item"
        );
        assert_eq!(
            index.read_with_campaign_fallback("custom_mod_item.uti").unwrap(),
            b"custom_item"
        );
        assert_eq!(
            index.read_with_campaign_fallback("shared_item.uti").unwrap(),
            b"from_dlc"
        );
        let fallback_stems = index.fallback_talk_table_stems();
        assert_eq!(fallback_stems, vec!["singleplayer", "custom_camp", "custom_pkg"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn build_erf_v20(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let count = entries.len() as u32;
        let mut out = Vec::new();
        // UTF-16LE "ERF V2.0" (16 bytes)
        for ch in "ERF V2.0".encode_utf16() {
            out.extend_from_slice(&ch.to_le_bytes());
        }
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // year
        out.extend_from_slice(&0u32.to_le_bytes()); // day
        out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes()); // unknown
        assert_eq!(out.len(), 32);

        let mut data_offset = 32 + (entries.len() * 72) as u32;
        for &(name, data) in entries {
            let mut utf16 = [0u16; 32];
            for (slot, ch) in utf16.iter_mut().zip(name.encode_utf16()) {
                *slot = ch;
            }
            for unit in utf16 {
                out.extend_from_slice(&unit.to_le_bytes());
            }
            out.extend_from_slice(&data_offset.to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            data_offset += data.len() as u32;
        }
        for &(_, data) in entries {
            out.extend_from_slice(data);
        }
        out
    }

    #[test]
    fn pak_and_erf_mount_uniformly_in_user_override_and_mod_override_and_cache() {
        let dir = std::env::temp_dir().join(format!("paragon_pak_unified_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        let docs = dir.join("docs");
        let cache = dir.join("cache");
        let mod_ovr = dir.join("mod_override");
        std::fs::create_dir_all(game.join("packages/core/data")).unwrap();
        std::fs::create_dir_all(docs.join("packages/core/override")).unwrap();
        std::fs::create_dir_all(&mod_ovr).unwrap();

        // Base file
        std::fs::write(game.join("packages/core/data/base_only.dds"), b"base").unwrap();

        // User override/: two .pak archives (ZIP64 + ZSTD/DEFLATE/STORE) and a loose file.
        let user_pak_a = pak::build_test_pak(
            &[
                ("override/from_user_pak.dds", b"user_pak_a_old", pak::METHOD_DEFLATE),
                ("override/loose_wins.dds", b"from_user_pak", pak::METHOD_ZSTD),
                ("sub/pak_only.dds", b"user_pak_zstd", pak::METHOD_ZSTD),
                ("modinfo.json", b"ignored_non_resource", pak::METHOD_STORE),
            ],
            true,
        );
        let user_pak_z = pak::build_test_pak(&[("from_user_pak.dds", b"user_pak_z_wins", pak::METHOD_STORE)], false);
        std::fs::write(docs.join("packages/core/override/a_pack.pak"), &user_pak_a).unwrap();
        std::fs::write(docs.join("packages/core/override/z_pack.pak"), &user_pak_z).unwrap();
        std::fs::write(docs.join("packages/core/override/loose_wins.dds"), b"user_loose_wins").unwrap();

        // Mod override/: .erf + .pak + loose file, matching the same precedence rules.
        let mod_erf = build_erf_v20(&[
            ("from_mod_erf.dds", b"mod_erf"),
            ("mod_archive_tie.dds", b"mod_erf_loses"),
            ("mod_loose_wins.dds", b"mod_erf_loses"),
        ]);
        let mod_pak = pak::build_test_pak(
            &[
                ("textures/from_mod_pak.dds", b"mod_pak_zstd", pak::METHOD_ZSTD),
                ("textures/mod_archive_tie.dds", b"mod_pak_wins", pak::METHOD_DEFLATE),
                ("textures/mod_loose_wins.dds", b"mod_pak_loses", pak::METHOD_STORE),
                (
                    "textures/from_user_pak.dds",
                    b"mod_loses_to_user_pak",
                    pak::METHOD_STORE,
                ),
            ],
            true,
        );
        std::fs::write(mod_ovr.join("a_old.erf"), &mod_erf).unwrap();
        std::fs::write(mod_ovr.join("z_new.pak"), &mod_pak).unwrap();
        std::fs::write(mod_ovr.join("mod_loose_wins.dds"), b"mod_loose_wins").unwrap();

        // Single-file packaged mod (.pak containing modinfo.json + override/...).
        let single_pak_path = dir.join("single_mod.pak");
        let single_pak = pak::build_test_pak(
            &[
                ("modinfo.json", br#"{"name":"Single"}"#, pak::METHOD_STORE),
                ("icon.png", b"not_an_override_resource", pak::METHOD_STORE),
                ("override/from_single_pak.dds", b"single_pak_payload", pak::METHOD_ZSTD),
                (
                    "override/sub/from_mod_pak.dds",
                    b"single_pak_overrides_earlier",
                    pak::METHOD_DEFLATE,
                ),
            ],
            true,
        );
        std::fs::write(&single_pak_path, &single_pak).unwrap();

        // Build twice with cache to verify v5 archives.bin round-trip for .pak directories.
        for _ in 0..2 {
            let index = Index::build(&game, Some(&docs), Some(&cache)).unwrap();
            assert_eq!(index.add_override_folder("mod_dir", &mod_ovr), 5);
            assert_eq!(index.add_override_folder("mod_single", &single_pak_path), 2);

            // User override/: loose > z_pack.pak > a_pack.pak > mods
            assert_eq!(index.read("loose_wins.dds").unwrap(), b"user_loose_wins");
            assert_eq!(index.read("from_user_pak.dds").unwrap(), b"user_pak_z_wins");
            assert_eq!(index.read("pak_only.dds").unwrap(), b"user_pak_zstd");
            assert!(index.read("modinfo.json").is_err());

            // Mod override/: loose > z_new.pak > a_old.erf
            assert_eq!(index.read("from_mod_erf.dds").unwrap(), b"mod_erf");
            assert_eq!(index.read("mod_archive_tie.dds").unwrap(), b"mod_pak_wins");
            assert_eq!(index.read("mod_loose_wins.dds").unwrap(), b"mod_loose_wins");

            // Single-file .pak mod: only override/ entries mount; root icon.png does not leak.
            assert_eq!(index.read("from_single_pak.dds").unwrap(), b"single_pak_payload");
            assert_eq!(index.read("from_mod_pak.dds").unwrap(), b"single_pak_overrides_earlier");
            assert!(index.read("icon.png").is_err());
            assert!(index.file("from_mod_pak.dds").is_none());
            assert!(index.file("mod_loose_wins.dds").is_some());
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
