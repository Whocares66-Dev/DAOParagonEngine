//! Pure-Rust install index matching DAOLib's `dao::core::install::Index` (`Install.h`, `Install.cpp`,
//! `ArchiveCache.cpp`, `AddInOrder.h`, `AddIns.cpp`), built on `paragon_formats` (`erf`, `gff4`, `xml`, `addins`).
//!
//! Walks a Dragon Age: Origins install (`packages/core`, `packages/core/override`, `packages/<pkg>`,
//! `modules/single player`, `modules/<mod>`, `Addins/`, `Offers/`, DAOLib plugins, and the player's
//! Documents profile `Settings/AddIns.xml`, `Settings/offers.xml`, `AddIns/`, `packages/core/override`),
//! reads every `.erf` and `.rim` directory in parallel (with an optional on-disk `archives.bin` cache),
//! orders every resource copy in the game's exact priority order, and serves concurrent lock-free positioned
//! reads (`pread` on Unix, `seek_read` on Windows) from a small LRU cache of open archive files.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use paragon_formats::erf;

mod addins;
mod archive;
mod builder;
mod cache;
mod locales;
mod order;
mod paths;

#[cfg(test)]
mod tests;

pub(crate) use archive::{read_erf_directory_from_file, read_exact_at};
pub(crate) use locales::settled_languages;
#[cfg(any(test, windows))]
pub(crate) use locales::setup_language_code;

use addins::AddInEntry;
use archive::OpenArchive;
use order::compare_copies;
use paths::{campaign_file_name, find_ci, path_to_slash};

/// Sentinel archive index for a loose file on disk.
const LOOSE: u32 = u32::MAX;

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

#[cfg(test)]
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
    uid: String,
    addin: Option<usize>,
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
    offset: u32,
    packed: u32,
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
    directory: Option<Arc<DirectoryData>>,
    kept: bool,
    key: String,
    size: u64,
    written: i64,
}

struct KeptDirectory {
    size: u64,
    written: i64,
    directory: Arc<DirectoryData>,
}

#[derive(Clone)]
struct DirectoryData {
    header: erf::Header,
    files: Vec<(String, u32, u32, u32)>,
}

/// Pure-Rust install index (`Send + Sync`).
pub(crate) struct InstallIndex {
    game: PathBuf,
    documents: Option<PathBuf>,
    plugins: PathBuf,
    options: Options,
    keys: Arc<erf::KeyRing>,
    addins: Vec<AddInEntry>,
    offers: Vec<AddInEntry>,
    sources: Vec<Source>,
    archives: Vec<ArchiveRecord>,
    loose: Vec<String>,
    // Sorted by resource name for iteration and binary search. Copies retain their priority order.
    resources: Vec<(String, Vec<CopyRecord>)>,
    packages: Vec<String>,
    open: Mutex<Vec<(u32, Arc<OpenArchive>)>>,
}

const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<InstallIndex>();
};

impl InstallIndex {
    /// Returns whether an archive with `header` can be read (either plain or decryptable with the loaded [`KeyRing`]).
    pub(super) fn can_read_header(&self, header: &erf::Header) -> bool {
        header.readable() || self.keys.cipher_for(header).is_some()
    }

    /// Returns the package names mounted for the active campaign (e.g. `["core_ep1"]` for Awakening).
    pub(crate) fn packages(&self) -> &[String] {
        &self.packages
    }

    /// Returns whether an add-in is installed, enabled in `AddIns.xml`, and has every copy readable.
    pub(crate) fn whole(&self, uid: &str) -> bool {
        self.addins
            .iter()
            .rev()
            .find(|item| item.uid.eq_ignore_ascii_case(uid))
            .filter(|item| item.active())
            .and_then(|item| item.source)
            .is_some_and(|id| self.sources[id as usize].unreadable == 0)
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
        self.resources.iter().map(|(name, _)| name.as_str())
    }

    /// Returns whether `name` has an active copy in the user's or game's `override/` folder (`SourceKind::Override`),
    /// which always takes precedence over plugin/mod folders.
    pub(crate) fn has_user_override(&self, name: &str) -> bool {
        let Some(copies) = self.find(name) else {
            return false;
        };
        copies.iter().any(|copy| {
            matches!(copy.unused, Unused::No | Unused::Level)
                && self.sources[copy.source as usize].kind == SourceKind::Override
                && self.readable(copy)
        })
    }

    /// Returns whether `name` has a readable text copy (`Unused::No | Unused::Language`) in `override/`.
    pub(crate) fn has_user_text_override(&self, name: &str) -> bool {
        let Some(copies) = self.find(name) else {
            return false;
        };
        copies.iter().any(|copy| {
            matches!(copy.unused, Unused::No | Unused::Language)
                && self.sources[copy.source as usize].kind == SourceKind::Override
                && self.readable(copy)
        })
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

    fn first_loose(&self, name: &str) -> Option<&CopyRecord> {
        self.find(name)?
            .iter()
            .find(|copy| copy.archive == LOOSE && matches!(copy.unused, Unused::No | Unused::Level))
    }

    pub(crate) fn has_user_loose_override(&self, name: &str) -> bool {
        self.first_loose(name)
            .is_some_and(|copy| self.sources[copy.source as usize].kind == SourceKind::Override)
    }

    /// The first eligible loose copy, skipping archives and inactive sources.
    pub(crate) fn file(&self, name: &str) -> Option<PathBuf> {
        self.file_of(self.first_loose(name)?)
    }

    /// Every file of a type (`extension` with its dot, any case) the game has a copy of, in the order the game lists
    /// them (core's `Index::Listed`): by source, then by name in lower case.
    pub(crate) fn listed(&self, extension: &str) -> Vec<String> {
        self.files_where(|name| {
            name.len()
                .checked_sub(extension.len())
                .and_then(|start| name.get(start..))
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case(extension))
        })
    }

    /// Every `.gda` the game has a copy of whose name starts with `prefix` (any case), in the order the game lists
    /// them (the shim's `dl_prefix_files` over core's `SortFiles`).
    pub(crate) fn prefixed(&self, prefix: &str) -> Vec<String> {
        self.files_where(|name| {
            name.ends_with(".gda")
                && name
                    .get(..prefix.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
        })
    }

    /// The names whose first copy is the game's own, sorted as core's `SortFiles` sorts them (`GameOrder` with names).
    fn files_where(&self, wanted: impl Fn(&str) -> bool) -> Vec<String> {
        let mut files: Vec<_> = self
            .resources
            .iter()
            .filter(|(name, _)| wanted(name))
            .filter_map(|(name, copies)| {
                let copy = copies.first().filter(|copy| copy.unused == Unused::No)?;
                Some((name, copy))
            })
            .collect();
        files.sort_unstable_by(|(a_name, a), (b_name, b)| compare_copies(self, a, b).then_with(|| a_name.cmp(b_name)));
        files.into_iter().map(|(name, _)| name.clone()).collect()
    }

    fn base_folder(&self, base: Base) -> &Path {
        match base {
            Base::Game => &self.game,
            Base::Documents => self.documents.as_deref().unwrap_or_else(|| Path::new("")),
            Base::Plugins => &self.plugins,
        }
    }

    fn find_index(&self, name: &str) -> Option<usize> {
        let found = if name.bytes().any(|byte| byte.is_ascii_uppercase()) {
            self.resources
                .binary_search_by(|(stored, _)| stored.bytes().cmp(name.bytes().map(|byte| byte.to_ascii_lowercase())))
        } else {
            self.resources.binary_search_by(|(stored, _)| stored.as_str().cmp(name))
        };
        found.ok()
    }

    fn find(&self, name: &str) -> Option<&[CopyRecord]> {
        self.find_index(name).map(|i| self.resources[i].1.as_slice())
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
}
