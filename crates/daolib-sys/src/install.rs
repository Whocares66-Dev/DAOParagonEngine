//! Pure-Rust install index matching DAOLib's `dao::core::install::Index` (`Install.h`, `Install.cpp`,
//! `ArchiveCache.cpp`, `AddInOrder.h`, `AddIns.cpp`), built on `paragon_formats` (`erf`, `gff4`, `xml`, `addins`).
//!
//! Walks a Dragon Age: Origins install (`packages/core`, `packages/core/override`, `packages/<pkg>`,
//! `modules/single player`, `modules/<mod>`, `Addins/`, `Offers/`, DAOLib plugins, and the player's
//! Documents profile `Settings/AddIns.xml`, `Settings/offers.xml`, `AddIns/`, `packages/core/override`),
//! reads every `.erf` and `.rim` directory in parallel (with an optional on-disk `archives.bin` cache),
//! orders every resource copy in the game's exact priority order, and serves concurrent lock-free positioned
//! reads (`pread` on Unix, `seek_read` on Windows) from a small LRU cache of open archive files.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use paragon_formats::{addins, erf, gff4, xml};

/// Maximum worker threads used when scanning archive directories in parallel.
const MAX_READERS: usize = 16;
/// Number of archive file handles kept open in the LRU read cache.
const OPEN_KEPT: usize = 8;
/// Upper cap on a single resource size (1 GiB); anything larger indicates a damaged directory.
const LARGEST_RESOURCE: u32 = 1 << 30;
/// Sentinel archive index for a loose file on disk.
const LOOSE: u32 = u32::MAX;

/// Priority constants matching `Install.cpp` (read from `DAOrigins.exe`).
const PRIO_PLAYERS_OVERRIDE: i32 = 0;
const PRIO_GAME_OVERRIDE: i32 = 1;
const PRIO_PLUGIN_FOLDER: i32 = 2;
const PRIO_ADDIN_BASE: i32 = 9_000;
const PRIO_ADDIN_STEP: i32 = 7;
const PRIO_IN_GAME_FOLDER: i32 = 10_000;
const PRIO_OFFER_BASE: i32 = 200_000;
const PRIO_PACKAGE_BASE: i32 = 70_000;
const PRIO_PACKAGE_STEP: i32 = 100;

/// GFF4 field label for `CampaignCIFPackagesList` in `.cif` files.
const CIF_PACKAGES_LIST: u32 = 17_124;

/// Binary archive directory cache magic and format version.
/// Version 2 stores mtime as nanoseconds since `UNIX_EPOCH` (distinguishing it from DAOLib C++'s version 1
/// which used MSVC `file_time_type` ticks).
const CACHE_MAGIC: &[u8; 8] = b"DAOLIBAC";
const CACHE_VERSION: u32 = 2;
const CACHE_FILE: &str = "archives.bin";

/// What the game is doing when the index is built, choosing which campaign, language, voice, and texture folders
/// are active.
#[derive(Clone, Debug)]
pub(crate) struct Options {
    /// Loaded campaign as `AddIns.xml`'s `ExtendedModuleUID` names it (empty for none / main menu).
    pub campaign: String,
    /// Text language (`DragonAge.ini`'s `Locale`, e.g. `"en-us"`).
    pub language: String,
    /// Voice language (`DragonAge.ini`'s `VOLanguage`; empty falls back to `language`).
    pub voice: String,
    /// Texture quality folder under `packages/core/textures` (`"high"` or `"medium"`).
    pub textures: String,
    /// Optional plugins directory overriding `<game>/bin_ship/daolib/plugins`.
    pub plugins: Option<PathBuf>,
    /// Optional directory for caching parsed archive directories (`archives.bin`).
    pub cache: Option<PathBuf>,
    /// Optional directory containing plain extracted copies of encrypted/compressed archives.
    pub archive_copies: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            campaign: "Single Player".to_owned(),
            language: "en-us".to_owned(),
            voice: String::new(),
            textures: "high".to_owned(),
            plugins: None,
            cache: None,
            archive_copies: None,
        }
    }
}

/// Failure returned by [`InstallIndex::read`] and [`InstallIndex::read_shipped`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ReadFailure {
    /// Resource is not in the index, has no readable copy, or its file vanished since indexing.
    NotFound(String),
    /// File exists on disk but could not be opened or read whole (matches DAOLib's `ReadError`).
    ReadError(String),
}

impl ReadFailure {
    /// Returns `true` when the failure is an I/O read error on an existing file.
    pub(crate) fn is_read_error(&self) -> bool {
        matches!(self, Self::ReadError(_))
    }
}

impl fmt::Display for ReadFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(msg) => f.write_str(msg),
            Self::ReadError(msg) => write!(f, "read error: {msg}"),
        }
    }
}

impl std::error::Error for ReadFailure {}

/// An add-in or offer record parsed from `AddIns.xml` or `offers.xml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AddInEntry {
    /// Unique identifier (`UID` attribute, e.g. `"DAO_PRC_CP_1"`).
    pub uid: String,
    /// Record name (`Name` attribute, e.g. `"PRC_CP1_Cailan"`).
    pub name: String,
    /// `<Title DefaultText="...">`.
    pub title: String,
    /// `<Title>` localized slots in [`addins::TITLE_LANGUAGES`] order.
    pub titles: [String; 10],
    /// Module extended (`ExtendedModuleUID`, e.g. `"Single Player"`).
    pub extends: String,
    /// `Priority` attribute, if present.
    pub priority: Option<i32>,
    /// `Enabled` attribute, if present (`None` for offers).
    pub enabled: Option<bool>,
    /// `State` attribute, if present.
    pub state: Option<i32>,
    /// `BioWare` attribute.
    pub bioware: bool,
    /// Resolved install folder on disk (Documents takes precedence over Game), if installed.
    pub folder: Option<PathBuf>,
}

impl AddInEntry {
    /// Returns the add-in's title in `locale` matching `AddInRecord::GetLocalizedText` (0x005EDEE0) /
    /// DAOLib's `TitleIn`: ASCII-lowercases `locale`, takes the matching language slot or `"en-us"` for an
    /// unknown locale, never falls back to `DefaultText`, and returns `""` when that slot is empty.
    pub(crate) fn title_in(&self, locale: &str) -> &str {
        let lower = locale.to_ascii_lowercase();
        let slot = addins::TITLE_LANGUAGES
            .iter()
            .position(|&lang| lang == lower)
            .unwrap_or(0);
        &self.titles[slot]
    }
}

/// Base directory that a source's relative path is rooted at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Base {
    Game,
    Documents,
    Plugins,
}

impl Base {
    fn name(self) -> &'static str {
        match self {
            Self::Game => "game",
            Self::Documents => "documents",
            Self::Plugins => "plugins",
        }
    }
}

/// Kind of source in the install.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SourceKind {
    Core,
    Override,
    Campaign,
    Module,
    AddIn,
    Offer,
    Plugin,
    Package,
}

struct Source {
    id: String,
    kind: SourceKind,
    base: Base,
    folder: String,
    settings: Option<AddInEntry>,
    archives: usize,
    loose: usize,
    files: usize,
    unreadable: usize,
}

struct ArchiveRecord {
    source: u32,
    path: String,
    header: erf::Header,
    copies: Option<PathBuf>,
    copied: Vec<String>,
}

/// Why a copy is not active under the current [`Options`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unused {
    No,
    Campaign,
    Level,
    Language,
    Textures,
    Disabled,
    Folder,
}

#[derive(Clone, Copy, Debug)]
struct CopyRecord {
    source: u32,
    archive: u32,
    entry: u32,
    size: u32,
    priority: i32,
    unused: Unused,
}

struct PendingArchive {
    source: u32,
    path: PathBuf,
    relative: String,
    stamped: bool,
    size: u64,
    written: i64,
}

struct DirectoryRead {
    header: Option<erf::Header>,
    files: Vec<(String, u32)>,
    kept: bool,
    key: String,
    size: u64,
    written: i64,
}

struct KeptDirectory {
    path: String,
    size: u64,
    written: i64,
    header: erf::Header,
    files: Vec<(String, u32)>,
}

/// An open ERF/RIM archive kept in the LRU cache. Positioned reads (`read_at` / `seek_read`) on `file`
/// require no lock once the `Arc<OpenArchive>` is cloned out of the cache.
struct OpenArchive {
    file: File,
    entries: Vec<(u32, u32)>,
}

/// Pure-Rust install index (`Send + Sync`).
pub(crate) struct InstallIndex {
    game: PathBuf,
    documents: Option<PathBuf>,
    plugins: PathBuf,
    options: Options,
    addins: Vec<AddInEntry>,
    offers: Vec<AddInEntry>,
    sources: Vec<Source>,
    archives: Vec<ArchiveRecord>,
    loose: Vec<String>,
    resources: BTreeMap<String, Vec<CopyRecord>>,
    packages: Vec<String>,
    open: Mutex<Vec<(u32, Arc<OpenArchive>)>>,
}

const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<InstallIndex>();
};

impl InstallIndex {
    /// Builds an install index using default options (`Single Player`, `en-us`, `high` textures) with optional
    /// directory cache and plain archive copies directory.
    pub(crate) fn build(
        game: &Path,
        documents: Option<&Path>,
        cache: Option<&Path>,
        copies: Option<&Path>,
    ) -> Result<Self, String> {
        let options = Options {
            cache: cache.map(Path::to_path_buf),
            archive_copies: copies.map(Path::to_path_buf),
            ..Options::default()
        };
        Self::build_with_options(game, documents, options)
    }

    /// Builds an install index with full [`Options`] (matching `dl_index_build_options`).
    pub(crate) fn build_with_options(
        game: &Path,
        documents: Option<&Path>,
        mut options: Options,
    ) -> Result<Self, String> {
        let plugins = options
            .plugins
            .clone()
            .unwrap_or_else(|| game.join("bin_ship").join("daolib").join("plugins"));
        options.language = options.language.to_ascii_lowercase();
        options.voice = if options.voice.is_empty() {
            options.language.clone()
        } else {
            options.voice.to_ascii_lowercase()
        };
        options.textures = options.textures.to_ascii_lowercase();

        let (mut addins_list, offers_list) = if let Some(docs) = documents {
            let settings = find_ci(docs, "Settings");
            let addins_xml = fs::read(find_ci(&settings, "AddIns.xml")).unwrap_or_default();
            let offers_xml = fs::read(find_ci(&settings, "offers.xml")).unwrap_or_default();
            (
                parse_addins_xml(&addins_xml, "AddInItem"),
                parse_addins_xml(&offers_xml, "OfferItem"),
            )
        } else {
            (Vec::new(), Vec::new())
        };

        let mut builder = IndexBuilder {
            game: game.to_path_buf(),
            documents: documents.map(Path::to_path_buf),
            plugins,
            options,
            addins: Vec::new(),
            offers: offers_list,
            sources: Vec::new(),
            archives: Vec::new(),
            pending: Vec::new(),
            loose: Vec::new(),
            gathered: Vec::new(),
        };
        std::mem::swap(&mut builder.addins, &mut addins_list);

        builder.walk();

        // Populate resolved folder paths on AddInEntry (Documents over Game).
        let mut addin_folders: HashMap<String, PathBuf> = HashMap::new();
        for source in &builder.sources {
            if source.kind == SourceKind::AddIn {
                let uid = source_uid(source);
                if !addin_folders.contains_key(&uid) || source.base == Base::Documents {
                    let full = builder.base_folder(source.base).join(&source.folder);
                    addin_folders.insert(uid, full);
                }
            }
        }
        for entry in &mut builder.addins {
            entry.folder = addin_folders.get(&entry.uid.to_ascii_lowercase()).cloned();
        }

        let kept = builder.options.cache.as_deref().map_or_default(load_kept);
        let mut reads = builder.read_directories(&kept);
        if let Some(cache_dir) = builder.options.cache.as_deref() {
            keep_directories(cache_dir, &reads, kept.len());
        }

        let pending = std::mem::take(&mut builder.pending);
        for (pend, read) in pending.into_iter().zip(reads.iter_mut()) {
            if read.header.is_none() {
                continue;
            }
            builder.add_archive(&pend, read);
        }

        let resources = gather_resources(builder.gathered);
        let mut index = Self {
            game: builder.game,
            documents: builder.documents,
            plugins: builder.plugins,
            options: builder.options,
            addins: builder.addins,
            offers: builder.offers,
            sources: builder.sources,
            archives: builder.archives,
            loose: builder.loose,
            resources,
            packages: Vec::new(),
            open: Mutex::new(Vec::new()),
        };

        index.read_packages()?;
        index.order();
        Ok(index)
    }

    /// Returns whether an add-in is installed, enabled in `AddIns.xml`, and has every copy readable.
    pub(crate) fn whole(&self, uid: &str) -> bool {
        let id = format!("addin:{}", uid.to_ascii_lowercase());
        self.sources
            .iter()
            .find(|s| s.id.to_ascii_lowercase() == id)
            .is_some_and(|s| s.settings.as_ref().and_then(|item| item.enabled).unwrap_or(false) && s.unreadable == 0)
    }

    /// Returns all add-ins listed in `AddIns.xml`, in file order.
    pub(crate) fn addins(&self) -> &[AddInEntry] {
        &self.addins
    }

    /// Returns the number of add-ins listed in `AddIns.xml`.
    pub(crate) fn addin_count(&self) -> u32 {
        self.addins.len() as u32
    }

    /// Iterates every resource name in the index, in ASCII lower case, sorted.
    pub(crate) fn names(&self) -> impl Iterator<Item = &str> + '_ {
        self.resources.keys().map(String::as_str)
    }

    /// Returns whether [`Self::read`] finds a readable copy of `name` (case-insensitive).
    pub(crate) fn has(&self, name: &str) -> bool {
        let Some(copies) = self.find(name) else {
            return false;
        };
        copies
            .iter()
            .any(|copy| matches!(copy.unused, Unused::No | Unused::Level) && self.readable(copy))
    }

    /// Returns the on-disk path of the first copy of `name` that is a loose file (not in an archive).
    pub(crate) fn file(&self, name: &str) -> Option<PathBuf> {
        let copies = self.find(name)?;
        for copy in copies {
            if let Some(path) = self.file_of(copy) {
                return Some(path);
            }
        }
        None
    }

    /// Reads the bytes of the first usable copy of `name` (level-specific copies count).
    pub(crate) fn read(&self, name: &str) -> Result<Vec<u8>, ReadFailure> {
        self.read_inner(name, false)
    }

    /// Reads the bytes of the first usable copy of `name`, skipping DAOLib plugin overrides.
    pub(crate) fn read_shipped(&self, name: &str) -> Result<Vec<u8>, ReadFailure> {
        self.read_inner(name, true)
    }

    /// Returns the game install root directory.
    pub(crate) fn game_dir(&self) -> &Path {
        &self.game
    }

    /// Returns the player's Documents profile directory, if provided.
    pub(crate) fn documents_dir(&self) -> Option<&Path> {
        self.documents.as_deref()
    }

    /// Returns the packages listed by the loaded campaign's `.cif`, in lower case.
    pub(crate) fn packages(&self) -> &[String] {
        &self.packages
    }

    /// Returns the active voice language (lower case, e.g. `"en-us"`).
    pub(crate) fn voice_language(&self) -> &str {
        &self.options.voice
    }

    /// Returns the active text/locale language (lower case, e.g. `"en-us"`).
    pub(crate) fn text_language(&self) -> &str {
        &self.options.language
    }

    /// Every file of a type (`extension` with its dot, any case) the game has a copy of, in the order the game lists
    /// them (core's `Index::Listed`): by source, then by name in lower case.
    pub(crate) fn listed(&self, extension: &str) -> Vec<String> {
        let extension = extension.to_ascii_lowercase();
        self.files_where(|name| name.ends_with(&extension))
    }

    /// Every `.gda` the game has a copy of whose name starts with `prefix` (any case), in the order the game lists
    /// them (the shim's `dl_prefix_files` over core's `SortFiles`).
    pub(crate) fn prefixed(&self, prefix: &str) -> Vec<String> {
        let prefix = prefix.to_ascii_lowercase();
        self.files_where(|name| name.ends_with(".gda") && name.starts_with(&prefix))
    }

    /// The names whose first copy is the game's own, sorted as core's `SortFiles` sorts them (`GameOrder` with names).
    fn files_where(&self, wanted: impl Fn(&str) -> bool) -> Vec<String> {
        let files: Vec<(&str, CopyRecord)> = self
            .resources
            .iter()
            .filter(|(name, copies)| wanted(name) && copies.first().is_some_and(|c| c.unused == Unused::No))
            .map(|(name, copies)| (name.as_str(), copies[0]))
            .collect();
        let keys: Vec<SortKey> = files.iter().map(|(_, copy)| key_of(self, copy)).collect();
        let mut order: Vec<usize> = (0..files.len()).collect();
        order.sort_by(|&a, &b| {
            let (ca, cb) = (&files[a].1, &files[b].1);
            (cb.unused == Unused::No)
                .cmp(&(ca.unused == Unused::No))
                .then_with(|| ca.priority.cmp(&cb.priority))
                .then_with(|| keys[a].kind.cmp(&keys[b].kind))
                .then_with(|| keys[b].name.cmp(&keys[a].name))
                .then_with(|| files[a].0.cmp(files[b].0))
        });
        order.into_iter().map(|i| files[i].0.to_owned()).collect()
    }

    /// The talk tables in the order the game loads them (core's `install::LoadOrder`, before any gender reorder): each
    /// table's file name, lower case, and whether it is a female one. Core's, the enabled add-ins' `<uid>_c` and the
    /// offers' in their add-in order, the campaign's packages, the add-ins and offers extending the campaign, and the
    /// campaign's own; each name its language's table or else en-us's, then the female one the same way.
    pub(crate) fn talk_table_order(&self) -> Vec<(String, bool)> {
        let language = self.options.language.to_ascii_lowercase();
        let mut tables = Vec::new();
        let mut load = |name: &str| {
            for female in [false, true] {
                let suffix = if female { "_f.tlk" } else { ".tlk" };
                for lang in [language.as_str(), "en-us"] {
                    let file = format!("{name}_{lang}{suffix}");
                    if self.text_copy(&file).is_some() {
                        tables.push((file, female));
                        break;
                    }
                }
            }
        };
        let addins = addin_order(&self.addins, true);
        let offers = addin_order(&self.offers, false);
        load("core");
        for &i in &addins {
            load(&format!("{}_c", self.addins[i].uid.to_ascii_lowercase()));
        }
        for &i in &offers {
            load(&format!("{}_c", self.offers[i].uid.to_ascii_lowercase()));
        }
        for package in &self.packages {
            load(package);
        }
        let campaign = self.options.campaign.to_ascii_lowercase();
        let extends = |item: &AddInEntry| !campaign.is_empty() && item.extends.to_ascii_lowercase() == campaign;
        for &i in &addins {
            if extends(&self.addins[i]) {
                load(&self.addins[i].uid.to_ascii_lowercase());
            }
        }
        for &i in &offers {
            if extends(&self.offers[i]) {
                load(&self.offers[i].uid.to_ascii_lowercase());
            }
        }
        if !campaign.is_empty() {
            load(&campaign_file_name(&campaign));
        }
        tables
    }

    /// The bytes of a text's first copy where that copy is the game's or another language's (core's talk-table
    /// `Readable`: a table falls back to en-us's), and readable.
    pub(crate) fn read_text_copy(&self, name: &str) -> Result<Vec<u8>, ReadFailure> {
        let Some(copy) = self.text_copy(name) else {
            return Err(ReadFailure::NotFound(format!("no readable copy of {name}")));
        };
        match self.read_copy(&copy) {
            Ok(Some(bytes)) => Ok(bytes),
            Ok(None) => Err(ReadFailure::NotFound(format!("no readable copy of {name}"))),
            Err(msg) => Err(ReadFailure::ReadError(msg)),
        }
    }

    fn text_copy(&self, name: &str) -> Option<CopyRecord> {
        let first = *self.find(name)?.first()?;
        matches!(first.unused, Unused::No | Unused::Language).then_some(first)
    }

    fn base_folder(&self, base: Base) -> &Path {
        match base {
            Base::Game => &self.game,
            Base::Documents => self.documents.as_deref().unwrap_or_else(|| Path::new("")),
            Base::Plugins => &self.plugins,
        }
    }

    fn find(&self, name: &str) -> Option<&[CopyRecord]> {
        self.resources.get(&name.to_ascii_lowercase()).map(Vec::as_slice)
    }

    fn where_is(&self, copy: &CopyRecord) -> &str {
        if copy.archive == LOOSE {
            &self.loose[copy.entry as usize]
        } else {
            &self.archives[copy.archive as usize].path
        }
    }

    fn file_of(&self, copy: &CopyRecord) -> Option<PathBuf> {
        if copy.archive != LOOSE {
            return None;
        }
        let rel = &self.loose[copy.entry as usize];
        Some(self.base_folder(self.sources[copy.source as usize].base).join(rel))
    }

    fn readable(&self, copy: &CopyRecord) -> bool {
        if copy.archive == LOOSE {
            return true;
        }
        let archive = &self.archives[copy.archive as usize];
        archive.header.readable()
            || archive
                .copied
                .get(copy.entry as usize)
                .is_some_and(|name| !name.is_empty())
    }

    fn read_inner(&self, name: &str, shipped: bool) -> Result<Vec<u8>, ReadFailure> {
        let Some(copies) = self.find(name) else {
            return Err(ReadFailure::NotFound(format!("no resource {name}")));
        };
        for copy in copies {
            if !matches!(copy.unused, Unused::No | Unused::Level) {
                continue;
            }
            if shipped && self.sources[copy.source as usize].kind == SourceKind::Plugin {
                continue;
            }
            if !self.readable(copy) {
                continue;
            }
            match self.read_copy(copy) {
                Ok(Some(bytes)) => return Ok(bytes),
                Ok(None) => continue,
                Err(msg) => return Err(ReadFailure::ReadError(msg)),
            }
        }
        Err(ReadFailure::NotFound(format!("no readable copy of {name}")))
    }

    /// Reads one copy's bytes. Returns `Ok(None)` if not readable or the file has vanished since indexing;
    /// returns `Err(msg)` if the file exists on disk but could not be opened or read whole.
    fn read_copy(&self, copy: &CopyRecord) -> Result<Option<Vec<u8>>, String> {
        if !self.readable(copy) {
            return Ok(None);
        }
        let base = self.base_folder(self.sources[copy.source as usize].base);
        if copy.archive == LOOSE {
            let rel = &self.loose[copy.entry as usize];
            let file_path = base.join(rel);
            let mut buf = vec![0u8; copy.size as usize];
            let res = File::open(&file_path).and_then(|mut f| f.read_exact(&mut buf));
            return match res {
                Ok(()) => Ok(Some(buf)),
                Err(_) => there_but_unread(&file_path),
            };
        }

        let record = &self.archives[copy.archive as usize];
        if let Some(plain_name) = record.copied.get(copy.entry as usize).filter(|s| !s.is_empty())
            && let Some(copies_dir) = &record.copies
        {
            let path = copies_dir.join(plain_name);
            return match fs::read(&path) {
                Ok(bytes) => Ok(Some(bytes)),
                Err(_) => there_but_unread(&path),
            };
        }

        let archive_path = base.join(&record.path);
        let opened = self.get_or_open_archive(copy.archive, &archive_path)?;
        let Some(opened) = opened else {
            return Ok(None);
        };
        let Some(&(offset, size)) = opened.entries.get(copy.entry as usize) else {
            return Ok(None);
        };
        let mut buf = vec![0u8; size as usize];
        if read_exact_at(&opened.file, u64::from(offset), &mut buf).is_err() {
            return there_but_unread(&archive_path);
        }
        Ok(Some(buf))
    }

    fn get_or_open_archive(&self, archive_idx: u32, path: &Path) -> Result<Option<Arc<OpenArchive>>, String> {
        {
            let mut open = self.open.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(pos) = open.iter().position(|(idx, _)| *idx == archive_idx) {
                let entry = open.remove(pos);
                let arc = Arc::clone(&entry.1);
                open.insert(0, entry);
                return Ok(Some(arc));
            }
        }

        // Open and parse directory outside the lock so concurrent reads of different archives overlap.
        let Some(opened) = open_archive_file(path) else {
            return there_but_unread(path);
        };
        let arc = Arc::new(opened);

        {
            let mut open = self.open.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(pos) = open.iter().position(|(idx, _)| *idx == archive_idx) {
                let entry = open.remove(pos);
                let existing = Arc::clone(&entry.1);
                open.insert(0, entry);
                return Ok(Some(existing));
            }
            open.insert(0, (archive_idx, Arc::clone(&arc)));
            if open.len() > OPEN_KEPT {
                open.pop();
            }
        }
        Ok(Some(arc))
    }

    fn read_packages(&mut self) -> Result<(), String> {
        let name = campaign_file_name(&self.options.campaign);
        if name.is_empty() {
            return Ok(());
        }
        let cif_name = format!("{name}.cif");
        let Some(copies) = self.resources.get(&cif_name) else {
            return Ok(());
        };
        let copies = copies.clone();
        for copy in &copies {
            if !self.readable(copy) {
                continue;
            }
            let Some(bytes) = self.read_copy(copy)? else {
                continue;
            };
            let Ok(file) = gff4::File::parse(&bytes) else {
                continue;
            };
            let Some(root) = file.root() else {
                continue;
            };
            for pkg in root.strings(CIF_PACKAGES_LIST) {
                self.packages.push(pkg.to_ascii_lowercase());
            }
            return Ok(());
        }
        Ok(())
    }

    fn order(&mut self) {
        let placer = Placer::new(self);

        let mut of_archive: Vec<(Place, SortKey)> = Vec::with_capacity(self.archives.len());
        for (a, archive) in self.archives.iter().enumerate() {
            let any = CopyRecord {
                source: archive.source,
                archive: a as u32,
                entry: 0,
                size: 0,
                priority: 0,
                unused: Unused::No,
            };
            of_archive.push((placer.of(self, &any), key_of(self, &any)));
        }

        let language = self.options.language.clone();
        let mut loose_keys: Vec<SortKey> = Vec::new();
        let mut keys: Vec<(u8, String)> = Vec::new();

        // Take resources out briefly so we can borrow `self` immutably while computing keys/places.
        let mut resources = std::mem::take(&mut self.resources);
        for (name, copies) in &mut resources {
            let other_lang = is_other_language(name, &language);
            loose_keys.clear();
            keys.clear();

            for copy in copies.iter() {
                if copy.archive == LOOSE {
                    loose_keys.push(key_of(self, copy));
                }
            }

            let mut loose_i = 0usize;
            for copy in copies.iter_mut() {
                let place = if copy.archive == LOOSE {
                    placer.of(self, copy)
                } else {
                    of_archive[copy.archive as usize].0
                };
                copy.priority = place.priority;
                copy.unused = if place.unused == Unused::No && other_lang {
                    Unused::Language
                } else {
                    place.unused
                };
                let key = if copy.archive == LOOSE {
                    let k = &loose_keys[loose_i];
                    loose_i += 1;
                    k
                } else {
                    &of_archive[copy.archive as usize].1
                };
                keys.push((key.kind, key.name.clone()));
            }

            if copies.len() > 1 {
                let mut order: Vec<usize> = (0..copies.len()).collect();
                order.sort_by(|&a, &b| {
                    let has_a = copies[a].unused == Unused::No;
                    let has_b = copies[b].unused == Unused::No;
                    has_b
                        .cmp(&has_a)
                        .then_with(|| copies[a].priority.cmp(&copies[b].priority))
                        .then_with(|| keys[a].0.cmp(&keys[b].0))
                        .then_with(|| keys[b].1.cmp(&keys[a].1))
                });
                let sorted: Vec<CopyRecord> = order.into_iter().map(|i| copies[i]).collect();
                *copies = sorted;
            }
        }
        self.resources = resources;
    }
}

/// Builder state used only during [`InstallIndex::build_with_options`].
struct IndexBuilder {
    game: PathBuf,
    documents: Option<PathBuf>,
    plugins: PathBuf,
    options: Options,
    addins: Vec<AddInEntry>,
    offers: Vec<AddInEntry>,
    sources: Vec<Source>,
    archives: Vec<ArchiveRecord>,
    pending: Vec<PendingArchive>,
    loose: Vec<String>,
    gathered: Vec<(String, CopyRecord)>,
}

impl IndexBuilder {
    fn base_folder(&self, base: Base) -> &Path {
        match base {
            Base::Game => &self.game,
            Base::Documents => self.documents.as_deref().unwrap_or_else(|| Path::new("")),
            Base::Plugins => &self.plugins,
        }
    }

    fn add_source(&mut self, mut id: String, kind: SourceKind, base: Base, folder: &Path) -> u32 {
        if self.sources.iter().any(|s| s.id == id) {
            id = format!("{id}({})", base.name());
        }
        let rel = relative_slash(folder, self.base_folder(base));
        let settings = if matches!(kind, SourceKind::AddIn | SourceKind::Offer) {
            let uid = folder
                .file_name()
                .map_or_default(|n| n.to_string_lossy().to_ascii_lowercase());
            let list = if kind == SourceKind::AddIn {
                &self.addins
            } else {
                &self.offers
            };
            list.iter()
                .rev()
                .find(|item| item.uid.to_ascii_lowercase() == uid)
                .cloned()
        } else {
            None
        };
        self.sources.push(Source {
            id,
            kind,
            base,
            folder: rel,
            settings,
            archives: 0,
            loose: 0,
            files: 0,
            unreadable: 0,
        });
        (self.sources.len() - 1) as u32
    }

    fn walk(&mut self) {
        let packages_dir = find_ci(&self.game, "packages");
        let core = find_ci(&packages_dir, "core");
        let core_override = find_ci(&core, "override");

        let core_src = self.add_source("core".to_owned(), SourceKind::Core, Base::Game, &core);
        self.collect(core_src, &core, Some(&core_override));

        let ovr_src = self.add_source(
            "override:game".to_owned(),
            SourceKind::Override,
            Base::Game,
            &core_override,
        );
        self.collect(ovr_src, &core_override, None);

        for (name, folder) in folders_sorted(&packages_dir) {
            let lower = name.to_ascii_lowercase();
            if lower != "core" {
                let src = self.add_source(format!("package:{lower}"), SourceKind::Package, Base::Game, &folder);
                self.collect(src, &folder, None);
            }
        }

        let modules_dir = find_ci(&self.game, "modules");
        for (name, folder) in folders_sorted(&modules_dir) {
            let lower = name.to_ascii_lowercase();
            let is_campaign = lower == "single player";
            let (id, kind) = if is_campaign {
                ("campaign".to_owned(), SourceKind::Campaign)
            } else {
                (format!("module:{lower}"), SourceKind::Module)
            };
            let src = self.add_source(id, kind, Base::Game, &folder);
            self.collect(src, &folder, None);
        }

        let game_addins = find_ci(&self.game, "Addins");
        for (name, folder) in folders_sorted(&game_addins) {
            let lower = name.to_ascii_lowercase();
            let src = self.add_source(format!("addin:{lower}"), SourceKind::AddIn, Base::Game, &folder);
            self.collect(src, &folder, None);
        }

        let game_offers = find_ci(&self.game, "Offers");
        for (name, folder) in folders_sorted(&game_offers) {
            let lower = name.to_ascii_lowercase();
            let src = self.add_source(format!("offer:{lower}"), SourceKind::Offer, Base::Game, &folder);
            self.collect(src, &folder, None);
        }

        let plugins_dir = self.plugins.clone();
        for (name, folder) in folders_sorted(&plugins_dir) {
            let dll = folder.join(format!("{name}.dll"));
            let ovr = find_ci(&folder, "override");
            if dll.is_file() && ovr.is_dir() {
                let lower = name.to_ascii_lowercase();
                let src = self.add_source(format!("plugin:{lower}"), SourceKind::Plugin, Base::Plugins, &ovr);
                self.collect(src, &ovr, None);
            }
        }

        let Some(docs) = self.documents.clone() else {
            return;
        };
        let docs_addins = find_ci(&docs, "AddIns");
        for (name, folder) in folders_sorted(&docs_addins) {
            let lower = name.to_ascii_lowercase();
            let src = self.add_source(format!("addin:{lower}"), SourceKind::AddIn, Base::Documents, &folder);
            self.collect(src, &folder, None);
        }

        let docs_packages = find_ci(&docs, "packages");
        let docs_core = find_ci(&docs_packages, "core");
        let docs_override = find_ci(&docs_core, "override");
        let src = self.add_source(
            "override:documents".to_owned(),
            SourceKind::Override,
            Base::Documents,
            &docs_override,
        );
        self.collect(src, &docs_override, None);
    }

    fn collect(&mut self, source: u32, root: &Path, skip: Option<&Path>) {
        if !root.is_dir() {
            return;
        }
        let base = self.base_folder(self.sources[source as usize].base).to_path_buf();
        let skipped = skip.map(|p| path_to_slash(p).to_ascii_lowercase());

        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(ft) = entry.file_type() else {
                    continue;
                };
                if ft.is_dir() {
                    if let Some(ref sk) = skipped
                        && path_to_slash(&path).to_ascii_lowercase() == *sk
                    {
                        continue;
                    }
                    stack.push(path);
                    continue;
                }
                if !ft.is_file() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                let ext = extension(&name);
                if ext == "erf" || ext == "rim" {
                    let meta = entry.metadata().ok();
                    let (stamped, size, written) = meta
                        .and_then(|m| {
                            let len = m.len();
                            let mtime = m.modified().ok()?;
                            let nanos = system_time_to_i64(mtime);
                            Some((true, len, nanos))
                        })
                        .unwrap_or((false, 0, 0));
                    self.pending.push(PendingArchive {
                        source,
                        relative: relative_slash(&path, &base),
                        path,
                        stamped,
                        size,
                        written,
                    });
                    continue;
                }
                if name == "manifest.xml" {
                    continue;
                }
                let size = entry.metadata().map_or(0, |m| m.len());
                let loose_idx = self.loose.len() as u32;
                self.loose.push(relative_slash(&path, &base));
                self.gathered.push((
                    name,
                    CopyRecord {
                        source,
                        archive: LOOSE,
                        entry: loose_idx,
                        size: size.min(u64::from(LARGEST_RESOURCE)) as u32,
                        priority: 0,
                        unused: Unused::No,
                    },
                ));
                let src = &mut self.sources[source as usize];
                src.loose += 1;
                src.files += 1;
            }
        }
    }

    fn read_directories(&self, kept: &HashMap<String, KeptDirectory>) -> Vec<DirectoryRead> {
        let count = self.pending.len();
        if count == 0 {
            return Vec::new();
        }
        let threads = std::thread::available_parallelism()
            .map_or(1, std::num::NonZero::get)
            .clamp(1, MAX_READERS)
            .min(count);

        let slots: Vec<Mutex<Option<DirectoryRead>>> = (0..count).map(|_| Mutex::new(None)).collect();
        let next = AtomicUsize::new(0);
        let pending = &self.pending;

        std::thread::scope(|scope| {
            for _ in 0..threads {
                scope.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= count {
                            break;
                        }
                        let res = read_directory(&pending[i], kept);
                        *slots[i].lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(res);
                    }
                });
            }
        });

        slots
            .into_iter()
            .map(|m| {
                m.into_inner()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .unwrap()
            })
            .collect()
    }

    fn add_archive(&mut self, pending: &PendingArchive, read: &mut DirectoryRead) {
        let header = read.header.expect("header checked before add_archive");
        let source = &mut self.sources[pending.source as usize];
        let readable = header.readable();
        let archive_idx = self.archives.len() as u32;

        let mut plain: HashMap<String, String> = HashMap::new();
        let mut copies_dir: Option<PathBuf> = None;
        let mut copied: Vec<String> = Vec::new();

        if !readable && let Some(ref root_copies) = self.options.archive_copies {
            let source_folder = source.folder.to_ascii_lowercase();
            let src_name = source_folder.rsplit('/').next().unwrap_or(&source_folder);
            let prefix = format!("{}/", source.folder);
            let inside = pending.relative.strip_prefix(&prefix).unwrap_or(&pending.relative);
            let dir = root_copies.join(src_name).join(inside);
            if let Ok(entries) = fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let own = entry.file_name().to_string_lossy().into_owned();
                    plain.insert(own.to_ascii_lowercase(), own);
                }
            }
            if !plain.is_empty() {
                copies_dir = Some(dir);
                copied.resize(read.files.len(), String::new());
            }
        }

        let files = std::mem::take(&mut read.files);
        for (e, (name, size)) in files.into_iter().enumerate() {
            if name.is_empty() {
                continue;
            }
            let mut covered = false;
            if !plain.is_empty()
                && let Some(found) = plain.get(&name.to_ascii_lowercase())
            {
                copied[e] = found.clone();
                covered = true;
            }
            self.gathered.push((
                name,
                CopyRecord {
                    source: pending.source,
                    archive: archive_idx,
                    entry: e as u32,
                    size: size.min(LARGEST_RESOURCE),
                    priority: 0,
                    unused: Unused::No,
                },
            ));
            source.files += 1;
            if !readable && !covered {
                source.unreadable += 1;
            }
        }
        source.archives += 1;

        self.archives.push(ArchiveRecord {
            source: pending.source,
            path: pending.relative.clone(),
            header,
            copies: copies_dir,
            copied,
        });
    }
}

/// Groups gathered `(name, copy)` pairs into a sorted `BTreeMap` preserving walk order within each name.
fn gather_resources(mut gathered: Vec<(String, CopyRecord)>) -> BTreeMap<String, Vec<CopyRecord>> {
    // Stable sort by name keeps walk order for copies of the same name.
    gathered.sort_by(|a, b| a.0.cmp(&b.0));
    let mut map: BTreeMap<String, Vec<CopyRecord>> = BTreeMap::new();
    let mut iter = gathered.into_iter().peekable();
    while let Some((name, first)) = iter.next() {
        let mut copies = vec![first];
        while let Some((next_name, _)) = iter.peek() {
            if next_name == &name {
                copies.push(iter.next().unwrap().1);
            } else {
                break;
            }
        }
        map.insert(name, copies);
    }
    map
}

// ---------------------------------------------------------------------------
// Archive opening and positioned I/O
// ---------------------------------------------------------------------------

fn read_directory(pending: &PendingArchive, kept: &HashMap<String, KeptDirectory>) -> DirectoryRead {
    let mut out = DirectoryRead {
        header: None,
        files: Vec::new(),
        kept: false,
        key: String::new(),
        size: 0,
        written: 0,
    };

    if pending.stamped
        && let Ok(abs) = std::path::absolute(&pending.path)
    {
        out.key = path_to_slash(&abs);
        out.size = pending.size;
        out.written = pending.written;
        if let Some(found) = kept.get(&out.key)
            && found.size == out.size
            && found.written == out.written
        {
            out.header = Some(found.header);
            out.files = found.files.clone();
            out.kept = true;
            return out;
        }
    }

    let Some(dir) = read_erf_directory(&pending.path) else {
        return out;
    };
    out.header = Some(dir.header);
    out.files = dir
        .entries
        .into_iter()
        .map(|e| (e.name.to_ascii_lowercase(), e.size))
        .collect();
    out
}

fn read_erf_directory(path: &Path) -> Option<erf::Directory> {
    let file = File::open(path).ok()?;
    read_erf_directory_from_file(&file)
}

fn read_erf_directory_from_file(file: &File) -> Option<erf::Directory> {
    let mut head_buf = [0u8; erf::HEADER_SIZE_V22];
    let n = read_some_at(file, 0, &mut head_buf).ok()?;
    let header = erf::read_header(&head_buf[..n]).ok()?;
    let dir_size = header.directory_size()?;
    let mut dir_buf = vec![0u8; dir_size];
    read_exact_at(file, 0, &mut dir_buf).ok()?;
    erf::Directory::read(&dir_buf).ok()
}

fn open_archive_file(path: &Path) -> Option<OpenArchive> {
    let file = File::open(path).ok()?;
    let dir = read_erf_directory_from_file(&file)?;
    let entries = dir.entries.into_iter().map(|e| (e.offset, e.size)).collect();
    Some(OpenArchive { file, entries })
}

fn there_but_unread<T>(path: &Path) -> Result<Option<T>, String> {
    if !path.exists() {
        return Ok(None);
    }
    Err(format!("cannot read {}", path.display()))
}

#[cfg(unix)]
fn read_some_at(file: &File, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
    use std::os::unix::fs::FileExt;
    loop {
        match file.read_at(buf, offset) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            other => return other,
        }
    }
}

#[cfg(windows)]
fn read_some_at(file: &File, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
    use std::os::windows::fs::FileExt;
    file.seek_read(buf, offset)
}

fn read_exact_at(file: &File, mut offset: u64, mut buf: &mut [u8]) -> io::Result<()> {
    while !buf.is_empty() {
        let n = read_some_at(file, offset, buf)?;
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "short read"));
        }
        offset += n as u64;
        buf = &mut buf[n..];
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Priority placement and ordering (Install.cpp lines 965-1528)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Place {
    priority: i32,
    unused: Unused,
}

impl Place {
    const fn active(priority: i32) -> Self {
        Self {
            priority,
            unused: Unused::No,
        }
    }

    const fn unused(priority: i32, unused: Unused) -> Self {
        Self { priority, unused }
    }
}

struct SortKey {
    kind: u8,
    name: String,
}

fn key_of(index: &InstallIndex, copy: &CopyRecord) -> SortKey {
    let where_str = index.where_is(copy).to_ascii_lowercase();
    if copy.archive == LOOSE {
        let dir = match where_str.rfind('/') {
            Some(slash) => where_str[..slash].to_owned(),
            None => String::new(),
        };
        return SortKey { kind: 0, name: dir };
    }
    let kind = if extension(&where_str) == "rim" { 2 } else { 3 };
    SortKey { kind, name: where_str }
}

fn source_uid(source: &Source) -> String {
    source
        .folder
        .rsplit('/')
        .next()
        .unwrap_or(&source.folder)
        .to_ascii_lowercase()
}

struct Placer {
    addin_slots: HashMap<String, i32>,
    offer_slots: HashMap<String, i32>,
    addin_folders: HashMap<String, Base>,
    campaign: String,
}

impl Placer {
    fn new(index: &InstallIndex) -> Self {
        let addin_slots = slots(&index.addins, true);
        let offer_slots = slots(&index.offers, false);
        let mut addin_folders: HashMap<String, Base> = HashMap::new();
        for source in &index.sources {
            if source.kind == SourceKind::AddIn {
                let uid = source_uid(source);
                if !addin_folders.contains_key(&uid) || source.base == Base::Documents {
                    addin_folders.insert(uid, source.base);
                }
            }
        }
        Self {
            addin_slots,
            offer_slots,
            addin_folders,
            campaign: index.options.campaign.to_ascii_lowercase(),
        }
    }

    fn of(&self, index: &InstallIndex, copy: &CopyRecord) -> Place {
        let source = &index.sources[copy.source as usize];
        let mut path = index.where_is(copy).to_ascii_lowercase();
        let folder_prefix = format!("{}/", source.folder.to_ascii_lowercase());
        if let Some(rest) = path.strip_prefix(&folder_prefix) {
            path = rest.to_owned();
        }
        let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        let options = &index.options;

        match source.kind {
            SourceKind::Override => Place::active(if source.base == Base::Documents {
                PRIO_PLAYERS_OVERRIDE
            } else {
                PRIO_GAME_OVERRIDE
            }),
            SourceKind::Plugin => Place::active(PRIO_PLUGIN_FOLDER),
            SourceKind::Core => core_place(&parts, options),
            SourceKind::Package => {
                let uid = source_uid(source);
                if let Some(slot) = index.packages.iter().position(|p| p == &uid) {
                    package_place(&parts, PRIO_PACKAGE_BASE + PRIO_PACKAGE_STEP * (slot as i32), options)
                } else {
                    let mut found = package_place(&parts, PRIO_PACKAGE_BASE, options);
                    found.unused = Unused::Campaign;
                    found
                }
            }
            SourceKind::Campaign | SourceKind::Module => {
                let mut found = campaign_place(&parts, options);
                if found.unused == Unused::No && source_uid(source) != self.campaign {
                    found.unused = Unused::Campaign;
                }
                found
            }
            SourceKind::Offer => match self.offer_slots.get(&source_uid(source)) {
                Some(&slot) => Place::active(PRIO_OFFER_BASE - PRIO_ADDIN_STEP * slot),
                None => Place::unused(PRIO_OFFER_BASE, Unused::Disabled),
            },
            SourceKind::AddIn => self.addin_copy(source, &parts, options),
        }
    }

    fn addin_copy(&self, source: &Source, parts: &[&str], options: &Options) -> Place {
        let uid = source_uid(source);
        let Some(&slot) = self.addin_slots.get(&uid) else {
            return Place::unused(PRIO_ADDIN_BASE, Unused::Disabled);
        };
        let in_game = source.base == Base::Game;
        let base = PRIO_ADDIN_BASE - PRIO_ADDIN_STEP * slot + if in_game { PRIO_IN_GAME_FOLDER } else { 0 };
        if in_game && self.addin_folders.get(&uid).copied() == Some(Base::Documents) {
            return Place::unused(base, Unused::Folder);
        }
        if parts.len() < 2 {
            return Place::active(base);
        }
        let rest = &parts[1..];
        if parts[0] == "core" {
            return addin_place(rest, base, options);
        }
        if parts[0] != "module" {
            return Place::unused(base, Unused::Folder);
        }
        let extends = source
            .settings
            .as_ref()
            .map_or_default(|s| s.extends.to_ascii_lowercase());
        if !self.campaign.is_empty() && uid == self.campaign && extends.is_empty() {
            return campaign_place(rest, options);
        }
        let mut found = addin_place(rest, base, options);
        if found.unused == Unused::No && (self.campaign.is_empty() || extends != self.campaign) {
            found.unused = Unused::Campaign;
        }
        found
    }
}

fn core_place(path: &[&str], options: &Options) -> Place {
    if path.len() < 2 {
        return Place::unused(0, Unused::Folder);
    }
    match path[0] {
        "patch" => Place::active(100_000),
        "locale" => Place::unused(
            100_001,
            if path.len() > 2 && path[1] == options.language {
                Unused::No
            } else {
                Unused::Language
            },
        ),
        "env" => {
            if path.len() == 2 {
                Place::active(100_002)
            } else {
                Place::unused(100_007, Unused::Level)
            }
        }
        "textures" => Place::unused(
            100_003,
            if path.len() > 2 && path[1] == options.textures {
                Unused::No
            } else {
                Unused::Textures
            },
        ),
        "data" => {
            if path.len() == 2 && extension(path[1]) == "rim" {
                Place::active(100_004)
            } else {
                Place::active(100_005)
            }
        }
        "audio" if path[1] == "vo" => Place::unused(
            100_006,
            if path.len() > 3 && path[2] == options.voice {
                Unused::No
            } else {
                Unused::Language
            },
        ),
        "audio" if path[1] == "sound" => Place::active(100_008),
        _ => Place::unused(0, Unused::Folder),
    }
}

fn campaign_place(path: &[&str], options: &Options) -> Place {
    if path.len() < 2 {
        return Place::active(50_008);
    }
    match path[0] {
        "override" => Place::active(50_000),
        "patch" => Place::active(50_002),
        "locale" => Place::unused(
            50_003,
            if path.len() > 2 && path[1] == options.language {
                Unused::No
            } else {
                Unused::Language
            },
        ),
        "data" => Place::active(50_004),
        "toolset" => Place::active(50_005),
        "audio" if path[1] == "vo" => Place::unused(
            50_006,
            if path.len() > 3 && path[2] == options.voice {
                Unused::No
            } else {
                Unused::Language
            },
        ),
        "audio" if path[1] == "sound" => Place::active(50_007),
        "env" => Place::active(50_008),
        _ => Place::unused(50_008, Unused::Folder),
    }
}

fn package_place(path: &[&str], base: i32, options: &Options) -> Place {
    if path.len() < 2 {
        return Place::unused(base, Unused::Folder);
    }
    match path[0] {
        "override" => Place::active(base),
        "patch" => Place::active(base + 2),
        "locale" => Place::unused(
            base + 3,
            if path.len() > 2 && path[1] == options.language {
                Unused::No
            } else {
                Unused::Language
            },
        ),
        "env" => {
            if path.len() == 2 {
                Place::active(base + 4)
            } else {
                Place::unused(base + 4, Unused::Level)
            }
        }
        "textures" if path.len() > 2 => {
            if path[1].strip_prefix("patch_") == Some(options.textures.as_str()) {
                Place::active(base + 1)
            } else {
                Place::unused(
                    base + 5,
                    if path[1] == options.textures {
                        Unused::No
                    } else {
                        Unused::Textures
                    },
                )
            }
        }
        "data" => Place::active(base + 6),
        "audio" if path[1] == "vo" => Place::unused(
            base + 7,
            if path.len() > 3 && path[2] == options.voice {
                Unused::No
            } else {
                Unused::Language
            },
        ),
        "audio" if path[1] == "sound" => Place::active(base + 8),
        _ => Place::unused(base, Unused::Folder),
    }
}

fn addin_place(path: &[&str], base: i32, options: &Options) -> Place {
    if path.len() < 2 {
        return Place::active(base);
    }
    match path[0] {
        "data" | "env" => Place::active(base),
        "audio" if path[1] == "sound" => Place::active(base - 1),
        "audio" if path[1] == "vo" => Place::unused(
            base - 2,
            if path.len() > 3 && path[2] == options.voice {
                Unused::No
            } else {
                Unused::Language
            },
        ),
        "textures" => Place::unused(
            base - 3,
            if path.len() > 2 && path[1] == options.textures {
                Unused::No
            } else {
                Unused::Textures
            },
        ),
        "locale" => Place::unused(
            base - 4,
            if path.len() > 2 && path[1] == options.language {
                Unused::No
            } else {
                Unused::Language
            },
        ),
        "patch" => Place::active(base - 5),
        "override" => Place::active(base - 6),
        _ => Place::unused(base, Unused::Folder),
    }
}

fn is_other_language(name: &str, language: &str) -> bool {
    let Some(stem) = name.strip_suffix(".tlk") else {
        return false;
    };
    let stem = stem.strip_suffix("_f").unwrap_or(stem);
    let Some(underscore) = stem.rfind('_') else {
        return false;
    };
    let code = &stem[underscore + 1..];
    let bytes = code.as_bytes();
    let is_code = code == "pseudo"
        || (bytes.len() == 5
            && bytes[2] == b'-'
            && bytes[0].is_ascii_lowercase()
            && bytes[1].is_ascii_lowercase()
            && bytes[3].is_ascii_lowercase()
            && bytes[4].is_ascii_lowercase());
    is_code && code != language
}

// ---------------------------------------------------------------------------
// MSVC 2005 std::sort (AddInOrder.h) for exact add-in / offer priority slots
// ---------------------------------------------------------------------------

fn slots(items: &[AddInEntry], enabled_only: bool) -> HashMap<String, i32> {
    let order = addin_order(items, enabled_only);
    let mut map = HashMap::with_capacity(order.len());
    for (slot, idx) in order.into_iter().enumerate() {
        map.entry(items[idx].uid.to_ascii_lowercase()).or_insert(slot as i32);
    }
    map
}

fn addin_order(items: &[AddInEntry], enabled_only: bool) -> Vec<usize> {
    let mut order: Vec<usize> = (0..items.len())
        .rev()
        .filter(|&i| !enabled_only || items[i].enabled.unwrap_or(false))
        .collect();
    let mut sorter = Vc8Sorter {
        a: &mut order,
        less: |a: usize, b: usize| items[a].priority.unwrap_or(0) > items[b].priority.unwrap_or(0),
    };
    sorter.sort();
    order
}

struct Vc8Sorter<'a, F> {
    a: &'a mut [usize],
    less: F,
}

impl<F: Fn(usize, usize) -> bool> Vc8Sorter<'_, F> {
    const INSERTION_MOST: usize = 32;
    const NINTHER_PAST: usize = 40;

    fn sort(&mut self) {
        let len = self.a.len();
        self.range(0, len, len);
    }

    fn less_at(&self, i: usize, j: usize) -> bool {
        (self.less)(self.a[i], self.a[j])
    }

    fn equal(&self, i: usize, j: usize) -> bool {
        !self.less_at(i, j) && !self.less_at(j, i)
    }

    fn median3(&mut self, first: usize, mid: usize, last: usize) {
        if self.less_at(mid, first) {
            self.a.swap(mid, first);
        }
        if self.less_at(last, mid) {
            self.a.swap(last, mid);
        }
        if self.less_at(mid, first) {
            self.a.swap(mid, first);
        }
    }

    fn median(&mut self, first: usize, mid: usize, last: usize) {
        if Self::NINTHER_PAST < last - first {
            let step = (last - first + 1) / 8;
            self.median3(first, first + step, first + 2 * step);
            self.median3(mid - step, mid, mid + step);
            self.median3(last - 2 * step, last - step, last);
            self.median3(first + step, mid, last - step);
        } else {
            self.median3(first, mid, last);
        }
    }

    fn partition(&mut self, first: usize, last: usize) -> (usize, usize) {
        let mid = first + (last - first) / 2;
        self.median(first, mid, last - 1);
        let mut p_first = mid;
        let mut p_last = mid + 1;
        while first < p_first && self.equal(p_first - 1, p_first) {
            p_first -= 1;
        }
        while p_last < last && self.equal(p_last, p_first) {
            p_last += 1;
        }
        let mut g_first = p_last;
        let mut g_last = p_first;
        loop {
            while g_first < last {
                if self.less_at(p_first, g_first) {
                    g_first += 1;
                } else if self.less_at(g_first, p_first) {
                    break;
                } else {
                    self.a.swap(p_last, g_first);
                    p_last += 1;
                    g_first += 1;
                }
            }
            while first < g_last {
                if self.less_at(g_last - 1, p_first) {
                    g_last -= 1;
                } else if self.less_at(p_first, g_last - 1) {
                    break;
                } else {
                    p_first -= 1;
                    g_last -= 1;
                    self.a.swap(p_first, g_last);
                }
            }
            if g_last == first && g_first == last {
                return (p_first, p_last);
            }
            if g_last == first {
                if p_last != g_first {
                    self.a.swap(p_first, p_last);
                }
                p_last += 1;
                self.a.swap(p_first, g_first);
                p_first += 1;
                g_first += 1;
            } else if g_first == last {
                g_last -= 1;
                p_first -= 1;
                if g_last != p_first {
                    self.a.swap(g_last, p_first);
                }
                p_last -= 1;
                self.a.swap(p_first, p_last);
            } else {
                g_last -= 1;
                self.a.swap(g_first, g_last);
                g_first += 1;
            }
        }
    }

    fn insertion(&mut self, first: usize, last: usize) {
        for next in (first + 1)..last {
            let value = self.a[next];
            let mut at = next;
            if (self.less)(value, self.a[first]) {
                while at > first {
                    self.a[at] = self.a[at - 1];
                    at -= 1;
                }
            } else {
                while (self.less)(value, self.a[at - 1]) {
                    self.a[at] = self.a[at - 1];
                    at -= 1;
                }
            }
            self.a[at] = value;
        }
    }

    fn range(&mut self, mut first: usize, mut last: usize, mut ideal: usize) {
        while Self::INSERTION_MOST < last - first && 0 < ideal {
            let (pivots, after) = self.partition(first, last);
            ideal /= 2;
            ideal += ideal / 2;
            if pivots - first < last - after {
                self.range(first, pivots, ideal);
                first = after;
            } else {
                self.range(after, last, ideal);
                last = pivots;
            }
        }
        if 1 < last - first {
            self.insertion(first, last);
        }
    }
}

// ---------------------------------------------------------------------------
// AddIns.xml and offers.xml parsing (using paragon_formats::xml)
// ---------------------------------------------------------------------------

fn parse_addins_xml(bytes: &[u8], tag: &str) -> Vec<AddInEntry> {
    if bytes.is_empty() {
        return Vec::new();
    }
    let Some(root) = xml::read(bytes) else {
        return Vec::new();
    };
    root.child_elements(tag)
        .filter_map(|e| {
            let uid = e.attribute("UID").unwrap_or_default().to_owned();
            if uid.is_empty() {
                return None;
            }
            let name = e.attribute("Name").unwrap_or_default().to_owned();
            let extends = e.attribute("ExtendedModuleUID").unwrap_or_default().to_owned();
            let priority = e.attribute("Priority").and_then(|s| s.parse::<i32>().ok());
            let state = e.attribute("State").and_then(|s| s.parse::<i32>().ok());
            let enabled = e
                .attribute("Enabled")
                .and_then(|s| s.parse::<i32>().ok())
                .map(|v| v != 0);
            let bioware = e
                .attribute("BioWare")
                .and_then(|s| s.parse::<i32>().ok())
                .is_some_and(|v| v != 0);

            let mut title = String::new();
            let mut titles: [String; 10] = Default::default();
            if let Some(title_el) = e.first_child_element("Title") {
                title = title_el.attribute("DefaultText").unwrap_or_default().to_owned();
                for (slot, lang) in titles.iter_mut().zip(addins::TITLE_LANGUAGES) {
                    if let Some(child) = title_el.first_child_element(lang)
                        && let Some(text) = child.text()
                    {
                        *slot = text.to_owned();
                    }
                }
            }

            Some(AddInEntry {
                uid,
                name,
                title,
                titles,
                extends,
                priority,
                enabled,
                state,
                bioware,
                folder: None,
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Disk archive directory cache (ArchiveCache.cpp format, version 2)
// ---------------------------------------------------------------------------

fn load_kept(folder: &Path) -> HashMap<String, KeptDirectory> {
    let mut kept = HashMap::new();
    let Ok(bytes) = fs::read(folder.join(CACHE_FILE)) else {
        return kept;
    };
    let Some(dirs) = read_kept(&bytes) else {
        return kept;
    };
    kept.reserve(dirs.len());
    for dir in dirs {
        kept.insert(dir.path.clone(), dir);
    }
    kept
}

fn keep_directories(folder: &Path, reads: &[DirectoryRead], kept_before: usize) {
    let mut holding = 0usize;
    let mut changed = false;
    for read in reads {
        if read.header.is_some() && !read.key.is_empty() {
            holding += 1;
            changed = changed || !read.kept;
        }
    }
    if !changed && holding == kept_before {
        return;
    }
    let mut bytes = Vec::new();
    bytes.extend_from_slice(CACHE_MAGIC);
    bytes.extend_from_slice(&CACHE_VERSION.to_le_bytes());
    bytes.extend_from_slice(&(holding as u32).to_le_bytes());
    for read in reads {
        let Some(header) = read.header else {
            continue;
        };
        if read.key.is_empty() {
            continue;
        }
        write_str(&mut bytes, &read.key);
        bytes.extend_from_slice(&read.size.to_le_bytes());
        bytes.extend_from_slice(&read.written.to_le_bytes());
        let ver: u32 = match header.version {
            erf::Version::V20 => 0,
            erf::Version::V22 => 1,
        };
        bytes.extend_from_slice(&ver.to_le_bytes());
        bytes.extend_from_slice(&header.count.to_le_bytes());
        bytes.extend_from_slice(&header.flags.to_le_bytes());
        bytes.extend_from_slice(&(read.files.len() as u32).to_le_bytes());
        for (name, size) in &read.files {
            write_str(&mut bytes, name);
            bytes.extend_from_slice(&size.to_le_bytes());
        }
    }

    let _ = fs::create_dir_all(folder);
    let stamp = system_time_to_i64(SystemTime::now()) as u64;
    let pid = std::process::id();
    let tmp = folder.join(format!("{CACHE_FILE}.{pid}.{stamp}.tmp"));
    if fs::write(&tmp, &bytes).is_err() {
        let _ = fs::remove_file(&tmp);
        return;
    }
    if fs::rename(&tmp, folder.join(CACHE_FILE)).is_err() {
        let _ = fs::remove_file(&tmp);
    }
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn read_kept(bytes: &[u8]) -> Option<Vec<KeptDirectory>> {
    if bytes.len() < 16 || &bytes[..8] != CACHE_MAGIC {
        return None;
    }
    let mut at = 8usize;
    let version = read_u32(bytes, &mut at)?;
    let count = read_u32(bytes, &mut at)? as usize;
    if version != CACHE_VERSION || count > (bytes.len() - at) / 36 {
        return None;
    }
    let mut dirs = Vec::with_capacity(count);
    for _ in 0..count {
        let path = read_str(bytes, &mut at)?;
        let size = read_u64(bytes, &mut at)?;
        let written = read_i64(bytes, &mut at)?;
        let ver = read_u32(bytes, &mut at)?;
        let entry_count = read_u32(bytes, &mut at)?;
        let flags = read_u32(bytes, &mut at)?;
        let file_count = read_u32(bytes, &mut at)? as usize;
        let version = match ver {
            0 => erf::Version::V20,
            1 => erf::Version::V22,
            _ => return None,
        };
        if file_count > (bytes.len() - at) / 8 {
            return None;
        }
        let mut files = Vec::with_capacity(file_count);
        for _ in 0..file_count {
            let name = read_str(bytes, &mut at)?;
            let fsize = read_u32(bytes, &mut at)?;
            files.push((name, fsize));
        }
        dirs.push(KeptDirectory {
            path,
            size,
            written,
            header: erf::Header {
                version,
                count: entry_count,
                flags,
            },
            files,
        });
    }
    (at == bytes.len()).then_some(dirs)
}

fn read_u32(bytes: &[u8], at: &mut usize) -> Option<u32> {
    let slice = bytes.get(*at..*at + 4)?;
    *at += 4;
    Some(u32::from_le_bytes(slice.try_into().ok()?))
}

fn read_u64(bytes: &[u8], at: &mut usize) -> Option<u64> {
    let slice = bytes.get(*at..*at + 8)?;
    *at += 8;
    Some(u64::from_le_bytes(slice.try_into().ok()?))
}

fn read_i64(bytes: &[u8], at: &mut usize) -> Option<i64> {
    let slice = bytes.get(*at..*at + 8)?;
    *at += 8;
    Some(i64::from_le_bytes(slice.try_into().ok()?))
}

fn read_str(bytes: &[u8], at: &mut usize) -> Option<String> {
    let len = read_u32(bytes, at)? as usize;
    let slice = bytes.get(*at..*at + len)?;
    *at += len;
    String::from_utf8(slice.to_vec()).ok()
}

// ---------------------------------------------------------------------------
// Language settlement helpers (Install.cpp lines 570-685)
// ---------------------------------------------------------------------------

/// Maps a 2-letter setup language code to the game's locale code (`CodeToLocaleName`, 0x00402390).
pub(crate) fn setup_language_code(setup: &str) -> &'static str {
    match setup.to_ascii_lowercase().as_str() {
        "en" => "en-us",
        "fr" => "fr-fr",
        "de" => "de-de",
        "it" => "it-it",
        "es" => "es-es",
        "cz" => "cs-cz",
        "hu" => "hu-hu",
        "pl" => "pl-pl",
        "ru" => "ru-ru",
        _ => "",
    }
}

/// Settles `(locale, voice)` against the install's `packages/core/audio/vo` and
/// `packages/core/data/talktables` folders (`EclipseGame::SetUpFileAliases`, 0x0040F000).
pub(crate) fn settled_languages(game: &Path, locale: &str, voice: &str, setup: &str) -> (String, String) {
    let mut out_locale = locale.to_owned();
    let mut out_voice = voice.to_owned();

    let mut voice_fallbacks: Vec<String> = Vec::new();
    if !setup.is_empty() {
        voice_fallbacks.push(setup.to_owned());
    }
    voice_fallbacks.push("en-us".to_owned());

    let core = find_ci(&find_ci(game, "packages"), "core");
    let vo_dir = find_ci(&find_ci(&core, "audio"), "vo");
    if let Some(taken) = checked_entry(&vo_dir, voice, &voice_fallbacks) {
        out_voice = taken;
    }

    let table_fallbacks: Vec<String> = voice_fallbacks.iter().map(|lang| format!("core_{lang}.tlk")).collect();
    let tlk_dir = find_ci(&find_ci(&core, "data"), "talktables");
    if let Some(taken) = checked_entry(&tlk_dir, &format!("core_{locale}.tlk"), &table_fallbacks) {
        let rest = if taken.len() > 5 { &taken[5..] } else { "" };
        let end = rest.find(['_', '.']).unwrap_or(rest.len());
        out_locale = rest[..end].to_owned();
    }

    (out_locale, out_voice)
}

fn checked_entry(folder: &Path, wanted: &str, fallbacks: &[String]) -> Option<String> {
    let entries: Vec<String> = fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    if entries.is_empty() {
        return None;
    }
    let find_ci_entry = |name: &str| {
        let lower = name.to_ascii_lowercase();
        entries.iter().find(|e| e.to_ascii_lowercase() == lower)
    };
    if find_ci_entry(wanted).is_some() {
        return None;
    }
    for fb in fallbacks {
        if let Some(found) = find_ci_entry(fb) {
            return Some(found.clone());
        }
    }
    entries.into_iter().next()
}

// ---------------------------------------------------------------------------
// Path & string helpers
// ---------------------------------------------------------------------------

fn campaign_file_name(campaign: &str) -> String {
    campaign.to_ascii_lowercase().chars().filter(|&c| c != ' ').collect()
}

fn extension(name: &str) -> &str {
    match name.rfind('.') {
        Some(dot) => &name[dot + 1..],
        None => "",
    }
}

fn path_to_slash(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if std::path::MAIN_SEPARATOR == '/' {
        raw.into_owned()
    } else {
        raw.replace('\\', "/")
    }
}

fn relative_slash(path: &Path, base: &Path) -> String {
    let rel = path.strip_prefix(base).unwrap_or(path);
    path_to_slash(rel)
}

/// Returns `parent.join(name)` if it exists; otherwise performs a case-insensitive scan of `parent`
/// so case-sensitive filesystems find `Addins`/`AddIns`, `Single Player`/`single player`, etc.
fn find_ci(parent: &Path, name: &str) -> PathBuf {
    let direct = parent.join(name);
    if direct.exists() {
        return direct;
    }
    let wanted = name.to_ascii_lowercase();
    if let Ok(entries) = fs::read_dir(parent) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().to_ascii_lowercase() == wanted {
                return entry.path();
            }
        }
    }
    direct
}

fn folders_sorted(folder: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let ft = e.file_type().ok()?;
            if !ft.is_dir() {
                return None;
            }
            Some((e.file_name().to_string_lossy().into_owned(), e.path()))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn system_time_to_i64(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_nanos().min(i64::MAX as u128) as i64,
        Err(e) => -(e.duration().as_nanos().min(i64::MAX as u128) as i64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    fn temp_dir(tag: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("paragon_install_test_{}_{}_{}", std::process::id(), tag, id));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Builds a minimal ERF V2.0 or V2.2 archive in memory.
    fn make_erf(version: erf::Version, flags: u32, files: &[(&str, &[u8])]) -> Vec<u8> {
        let (header_size, entry_size) = match version {
            erf::Version::V20 => (erf::HEADER_SIZE_V20, erf::ENTRY_SIZE_V20),
            erf::Version::V22 => (erf::HEADER_SIZE_V22, erf::ENTRY_SIZE_V22),
        };
        let magic = match version {
            erf::Version::V20 => b"ERF V2.0",
            erf::Version::V22 => b"ERF V2.2",
        };
        let mut out = vec![0u8; header_size + entry_size * files.len()];
        for (i, &b) in magic.iter().enumerate() {
            out[i * 2] = b;
        }
        out[16..20].copy_from_slice(&(files.len() as u32).to_le_bytes());
        if version == erf::Version::V22 {
            out[32..36].copy_from_slice(&flags.to_le_bytes());
        }
        for (i, (name, bytes)) in files.iter().enumerate() {
            let at = header_size + i * entry_size;
            for (u, ch) in name.encode_utf16().enumerate() {
                out[at + u * 2..at + u * 2 + 2].copy_from_slice(&ch.to_le_bytes());
            }
            let numbers = at + 64;
            let offset = out.len() as u32;
            let size = bytes.len() as u32;
            out[numbers..numbers + 4].copy_from_slice(&offset.to_le_bytes());
            if version == erf::Version::V22 {
                out[numbers + 4..numbers + 8].copy_from_slice(&size.to_le_bytes());
                out[numbers + 8..numbers + 12].copy_from_slice(&size.to_le_bytes());
            } else {
                out[numbers + 4..numbers + 8].copy_from_slice(&size.to_le_bytes());
            }
            out.extend_from_slice(bytes);
        }
        out
    }

    fn write(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn priority_order_override_plugin_campaign_core_and_shipped() {
        let root = temp_dir("prio");
        let game = root.join("game");
        let docs = root.join("docs");
        let cache = root.join("cache");

        // Core ERF (priority 100005)
        let core_erf = make_erf(
            erf::Version::V20,
            0,
            &[
                ("shared.gda", b"from_core_erf"),
                ("shader.fx", b"from_core"),
                ("only_core.txt", b"core_only"),
            ],
        );
        write(&game.join("packages/core/data/2da.erf"), &core_erf);

        // Core RIM (priority 100004 — beats ERF)
        let core_rim = make_erf(erf::Version::V20, 0, &[("shared.gda", b"from_core_rim")]);
        write(&game.join("packages/core/data/base.rim"), &core_rim);

        // Campaign data (priority 50004 — beats core)
        write(&game.join("modules/single player/data/camp.gda"), b"from_campaign");

        // Plugin override (priority 2 — beats campaign, skipped by read_shipped)
        write(&game.join("bin_ship/daolib/plugins/myplug/myplug.dll"), b"dll");
        write(
            &game.join("bin_ship/daolib/plugins/myplug/override/shader.fx"),
            b"from_plugin",
        );

        // Game override (priority 1 — beats plugin)
        write(&game.join("packages/core/override/game_ovr.gda"), b"from_game_ovr");

        // Documents override (priority 0 — beats game override)
        write(&docs.join("packages/core/override/shared.gda"), b"from_docs_ovr");
        write(&docs.join("packages/core/override/game_ovr.gda"), b"from_docs_ovr2");

        let index = InstallIndex::build(&game, Some(&docs), Some(&cache), None).unwrap();
        assert_eq!(index.read("SHARED.GDA").unwrap(), b"from_docs_ovr");
        assert_eq!(index.read("game_ovr.gda").unwrap(), b"from_docs_ovr2");
        assert_eq!(index.read("camp.gda").unwrap(), b"from_campaign");
        assert_eq!(index.read("only_core.txt").unwrap(), b"core_only");

        // Plugin override is taken by read(), skipped by read_shipped()
        assert_eq!(index.read("shader.fx").unwrap(), b"from_plugin");
        assert_eq!(index.read_shipped("shader.fx").unwrap(), b"from_core");

        // Loose file lookup
        assert_eq!(
            index.file("shared.gda"),
            Some(docs.join("packages/core/override/shared.gda"))
        );
        assert_eq!(index.file("only_core.txt"), None);

        // Cache was written and can be reused on a second build
        assert!(cache.join(CACHE_FILE).is_file());
        let cached = InstallIndex::build(&game, Some(&docs), Some(&cache), None).unwrap();
        assert_eq!(cached.read("only_core.txt").unwrap(), b"core_only");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn encrypted_erf_and_plain_copies_and_addins() {
        let root = temp_dir("addins");
        let game = root.join("game");
        let docs = root.join("docs");
        let copies = root.join("copies");

        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<AddInsList>
  <AddInItem UID="DAO_PRC_CP_1" Name="PRC_CP1_Cailan" ExtendedModuleUID="Single Player" Priority="200" Enabled="1" State="2" BioWare="1">
    <Title DefaultText="The King's Armor">
      <en-us><![CDATA[The King's Armor]]></en-us>
      <fr-fr><![CDATA[L'armure du roi]]></fr-fr>
    </Title>
  </AddInItem>
</AddInsList>"#;
        write(&docs.join("Settings/AddIns.xml"), xml.as_bytes());

        // Encrypted ERF V2.2 (encryption = 2 -> flags = 2 << 4)
        let enc_erf = make_erf(erf::Version::V22, 2 << 4, &[("kcc100.ncs", b"cipher")]);
        write(&game.join("Addins/dao_prc_cp_1/module/data/kcc.erf"), &enc_erf);

        // Without plain copies: unreadable, whole() is false
        let idx1 = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
        assert!(!idx1.whole("DAO_PRC_CP_1"));
        assert!(!idx1.has("kcc100.ncs"));
        assert_eq!(idx1.addins().len(), 1);
        assert_eq!(idx1.addins()[0].name, "PRC_CP1_Cailan");
        assert_eq!(idx1.addins()[0].title_in("fr-FR"), "L'armure du roi");
        assert_eq!(idx1.addins()[0].title_in("ja-jp"), "The King's Armor");
        assert_eq!(idx1.addins()[0].title_in("de-de"), "");

        // With plain copies: readable, whole() is true
        write(
            &copies.join("dao_prc_cp_1/module/data/kcc.erf/kcc100.ncs"),
            b"plain_ncs",
        );
        let idx2 = InstallIndex::build(&game, Some(&docs), None, Some(&copies)).unwrap();
        assert!(idx2.whole("dao_prc_cp_1"));
        assert!(idx2.has("kcc100.ncs"));
        assert_eq!(idx2.read("kcc100.ncs").unwrap(), b"plain_ncs");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn concurrent_reads_from_same_archive() {
        let root = temp_dir("concurrent");
        let game = root.join("game");

        let erf_bytes = make_erf(
            erf::Version::V20,
            0,
            &[
                ("a.bin", b"alpha_payload_001"),
                ("b.bin", b"beta_payload_002"),
                ("c.bin", b"gamma_payload_003"),
            ],
        );
        write(&game.join("packages/core/data/multi.erf"), &erf_bytes);

        let index = Arc::new(InstallIndex::build(&game, None, None, None).unwrap());
        std::thread::scope(|s| {
            for t in 0..8 {
                let idx = Arc::clone(&index);
                s.spawn(move || {
                    for _ in 0..20 {
                        let (name, expected): (&str, &[u8]) = match t % 3 {
                            0 => ("a.bin", b"alpha_payload_001"),
                            1 => ("b.bin", b"beta_payload_002"),
                            _ => ("c.bin", b"gamma_payload_003"),
                        };
                        assert_eq!(idx.read(name).unwrap(), expected);
                    }
                });
            }
        });

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn read_error_vs_not_found() {
        let root = temp_dir("errors");
        let game = root.join("game");

        let loose = game.join("packages/core/override/shrink.dat");
        write(&loose, b"1234567890");
        let index = InstallIndex::build(&game, None, None, None).unwrap();

        // Missing resource -> NotFound
        let missing = index.read("does_not_exist.gda").unwrap_err();
        assert!(!missing.is_read_error());

        // Truncated file that still exists -> ReadError
        fs::write(&loose, b"short").unwrap();
        let err = index.read("shrink.dat").unwrap_err();
        assert!(err.is_read_error());
        assert!(err.to_string().starts_with("read error: "));

        // Deleted file -> NotFound (vanished since index)
        fs::remove_file(&loose).unwrap();
        let gone = index.read("shrink.dat").unwrap_err();
        assert!(!gone.is_read_error());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn settled_languages_matches_game_rules() {
        let root = temp_dir("langs");
        let game = root.join("game");
        fs::create_dir_all(game.join("packages/core/audio/vo/en-us")).unwrap();
        fs::create_dir_all(game.join("packages/core/audio/vo/de-de")).unwrap();
        write(&game.join("packages/core/data/talktables/core_en-us.tlk"), b"x");
        write(&game.join("packages/core/data/talktables/core_fr-fr.tlk"), b"x");

        assert_eq!(
            settled_languages(&game, "fr-fr", "de-de", ""),
            ("fr-fr".to_owned(), "de-de".to_owned())
        );
        assert_eq!(
            settled_languages(&game, "pl-pl", "pl-pl", "de-de"),
            ("en-us".to_owned(), "de-de".to_owned())
        );
        assert_eq!(setup_language_code("CZ"), "cs-cz");
        assert_eq!(setup_language_code("xx"), "");

        let _ = fs::remove_dir_all(&root);
    }
}
