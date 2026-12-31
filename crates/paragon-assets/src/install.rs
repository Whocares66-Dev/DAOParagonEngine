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
use std::sync::Arc;

use paragon_formats::erf;

use crate::pak;

mod addins;
mod archive;
mod builder;
mod cache;
mod locales;
pub(crate) mod locate;
mod order;
mod paths;

#[cfg(test)]
mod tests;

pub(crate) use archive::{OpenArchiveCache, read_erf_directory_from_file, read_exact_at};
pub(crate) use locales::settled_languages;

use addins::OfferEntry;
pub(crate) use addins::title_in;
pub use addins::{
    AddInFolder, CONTENT_ADD_IN, EXECUTABLE_VERSION, add_in_items, add_in_records, check_game_version,
    collect_enabled_add_in_names, find_add_in_folder, load_add_ins, resolve_content_image,
};
use order::compare_copies;
use paragon_formats::addins::AddInRecord;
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
    kind: SourceKind,
    base: Base,
    folder: String,
    uid: String,
    addin: Option<usize>,
    unreadable: usize,
}

enum ArchiveKind {
    Erf {
        header: erf::Header,
        copies: Option<PathBuf>,
        copied: Vec<String>,
    },
    Pak {
        entries: Vec<pak::EntryMeta>,
    },
}

struct ArchiveRecord {
    source: u32,
    path: String,
    kind: ArchiveKind,
}

/// Why a copy is not active under the current [`Options`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unused {
    No,
    Campaign,
    Level,
    Unmounted,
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
enum DirectoryData {
    Erf {
        header: erf::Header,
        files: Vec<(String, u32, u32, u32)>,
    },
    Pak {
        files: Vec<(String, pak::EntryMeta)>,
    },
}

/// Pure-Rust install index (`Send + Sync`).
pub(crate) struct InstallIndex {
    game: PathBuf,
    documents: Option<PathBuf>,
    plugins: PathBuf,
    options: Options,
    keys: Arc<erf::KeyRing>,
    addins: Vec<AddInRecord>,
    offers: Vec<OfferEntry>,
    sources: Vec<Source>,
    archives: Vec<ArchiveRecord>,
    loose: Vec<String>,
    // Sorted by resource name for iteration and binary search. Copies retain their priority order.
    resources: Vec<(String, Vec<CopyRecord>)>,
    packages: Vec<String>,
    open: OpenArchiveCache<u32>,
}

const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<InstallIndex>();
};

impl InstallIndex {
    pub(crate) fn keys(&self) -> &erf::KeyRing {
        &self.keys
    }

    /// Returns whether an archive with `header` can be read (either plain or decryptable with the loaded [`KeyRing`]).
    pub(super) fn can_read_header(&self, header: &erf::Header) -> bool {
        header.readable() || self.keys.cipher_for(header).is_some()
    }

    pub(crate) fn add_in_context(&self) -> (&Path, Option<&Path>, &str) {
        (&self.game, self.documents.as_deref(), &self.options.campaign)
    }

    /// Returns the package names mounted for the active campaign (e.g. `["core_ep1"]` for Awakening).
    pub(crate) fn packages(&self) -> &[String] {
        &self.packages
    }

    /// Returns whether an add-in of the manager's records is installed with every copy readable, whether `AddIns.xml`
    /// has it enabled or not. Paragon's authorization of a record rests on this, and the exe's is the same for an
    /// add-in enabled or disabled (`AddInsManager::AddParsedEntry` 0x005FA590 sets a record's `authorized` from the
    /// offer manager's list alone, after and apart from its `enabled`), so an add-in the player turns back on is
    /// authorized as it was at the start. Whether it is enabled is the record's own answer ([`Self::addins`]).
    pub(crate) fn whole(&self, uid: &str) -> bool {
        let Some(item) = self.addins.iter().rposition(|item| item.uid.eq_ignore_ascii_case(uid)) else {
            return false;
        };
        let mut folders = self.sources.iter().filter(|s| s.addin == Some(item)).peekable();
        folders.peek().is_some() && folders.all(|s| s.unreadable == 0)
    }

    /// The add-in manager's records, in its order (by priority).
    pub(crate) fn addins(&self) -> &[AddInRecord] {
        &self.addins
    }

    /// `CCModule::PreloadCifResources` (0x00602780): the `.cif` stems (without `.cif`) preloaded for `module` —
    /// enabled content add-ins extending `module` ([`collect_enabled_add_in_names`]) followed by content offers
    /// extending `module` ([`addins::offer_add_in_uids_for_module`]).
    pub(crate) fn module_cif_names(&self, records: &[AddInRecord], module: &str) -> Vec<String> {
        let mut names = collect_enabled_add_in_names(records, module);
        names.extend(addins::offer_add_in_uids_for_module(&self.offers, module));
        names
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

    /// The names whose first copy is the game's own, sorted as core's `SortFiles` sorts them (`GameOrder` with names).
    pub(super) fn files_where(&self, exclude_env: bool, wanted: impl Fn(&str) -> bool) -> Vec<&str> {
        let mut files: Vec<_> = self
            .resources
            .iter()
            .filter(|(name, _)| wanted(name))
            .filter_map(|(name, copies)| {
                let copy = copies.iter().find(|copy| {
                    // `ResMan::ListNames` (0x004C56B0) passes over an excluded source (`ENV:`, the core's env
                    // folder) before it takes a name.
                    let source = &self.sources[copy.source as usize];
                    let env = exclude_env
                        && source.kind == SourceKind::Core
                        && self
                            .where_is(copy)
                            .get(source.folder.len()..)
                            .and_then(|tail| tail.get(..5))
                            .is_some_and(|folder| folder.eq_ignore_ascii_case("/env/"));
                    copy.unused == Unused::No && !env
                })?;
                Some((name, copy))
            })
            .collect();
        files.sort_unstable_by(|(a_name, a), (b_name, b)| compare_copies(self, a, b).then_with(|| a_name.cmp(b_name)));
        files.into_iter().map(|(name, _)| name.as_str()).collect()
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
