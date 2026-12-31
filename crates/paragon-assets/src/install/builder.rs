use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use paragon_formats::{erf, gff4};

use super::addins::{add_in_items, add_in_records, find_add_in_folder, offers};
use super::archive::read_directory;
use super::cache::{keep_directories, load_kept, system_time_to_i64};
use super::paths::{EntryInfo, enter_symlink_dir, extension, folders_sorted, path_to_slash, relative_slash};
use super::{
    ArchiveKind, ArchiveRecord, Base, CopyRecord, DirectoryData, DirectoryRead, InstallIndex, KeptDirectory, LOOSE,
    OpenArchiveCache, Options, PendingArchive, Source, SourceKind, Unused, campaign_file_name, find_ci,
};

/// Maximum worker threads used when scanning archive directories in parallel.
const MAX_READERS: usize = 16;

/// Upper cap on a single resource size (1 GiB); anything larger indicates a damaged directory.
const LARGEST_RESOURCE: u32 = 1 << 30;

/// GFF4 field label for `CampaignCIFPackagesList` in `.cif` files.
const CIF_PACKAGES_LIST: u32 = 17_124;

/// Direct-child names skipped in top-level `packages/core` scans (`ECResMan::SetUpSources` 0x0040DFF0,
/// `EclipseGame::SetTextureQuality` 0x00402E30).
const RESOURCE_SOURCE_SKIP_NAMES: [&str; 2] = ["toolset", "resmetrics"];

impl InstallIndex {
    /// Builds an install index using default options (`Single Player`, `en-us`, `high` textures) with optional
    /// directory cache and plain archive copies directory.
    #[cfg(test)]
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
            .take()
            .unwrap_or_else(|| game.join("bin_ship").join("daolib").join("plugins"));
        options.language.make_ascii_lowercase();
        if options.voice.is_empty() {
            options.voice.clone_from(&options.language);
        } else {
            options.voice.make_ascii_lowercase();
        }
        options.textures.make_ascii_lowercase();

        let exe_path = find_ci(&find_ci(game, "bin_ship"), "DAOrigins.exe");
        let keys = Arc::new(erf::KeyRing::from_exe(&exe_path).unwrap_or_default());

        // The add-ins' records come before any folder is collected: `LoadAddIns` (0x005FA760) runs before the mounts.
        // The install does not read entitlements or images: neither decides a mount here.
        let profile_add_ins = documents.map(|docs| find_ci(docs, "AddIns"));
        let install_add_ins = find_ci(game, "Addins");
        let addins_list = add_in_records(
            &add_in_items(game, documents, &options.language),
            |_| None,
            |uid| find_add_in_folder(profile_add_ins.as_deref(), &install_add_ins, uid),
            |_| false,
            |_| false,
        );
        let offers_list = offers(game, documents);

        let mut builder = IndexBuilder {
            game: game.to_path_buf(),
            documents: documents.map(Path::to_path_buf),
            plugins,
            options,
            keys,
            addins: addins_list,
            offers: offers_list,
            sources: Vec::new(),
            archives: Vec::new(),
            pending: Vec::new(),
            loose: Vec::new(),
            gathered: Vec::new(),
        };

        builder.walk();

        let kept = builder.options.cache.as_deref().map_or_default(load_kept);
        let reads = builder.read_directories(&kept);
        if let Some(cache_dir) = builder.options.cache.as_deref() {
            keep_directories(cache_dir, &reads, kept.len());
        }

        // Transfer each cached directory's files to the index. A directory reached by two sources
        // shares the cache entry until both sources have taken their files.
        drop(kept);

        let pending = std::mem::take(&mut builder.pending);
        for (pend, read) in pending.into_iter().zip(reads) {
            if let Some(directory) = read.directory {
                builder.add_archive(pend, Arc::unwrap_or_clone(directory));
            }
        }

        let resources = gather_resources(builder.gathered);
        let mut index = Self {
            game: builder.game,
            documents: builder.documents,
            plugins: builder.plugins,
            options: builder.options,
            keys: builder.keys,
            addins: builder.addins,
            offers: builder.offers,
            sources: builder.sources,
            archives: builder.archives,
            loose: builder.loose,
            resources,
            packages: Vec::new(),
            open: OpenArchiveCache::default(),
        };

        index.read_packages()?;
        index.order();
        Ok(index)
    }

    fn read_packages(&mut self) -> Result<(), String> {
        let name = campaign_file_name(&self.options.campaign);
        if name.is_empty() {
            return Ok(());
        }
        let cif_name = format!("{name}.cif");
        self.order_one(&cif_name);
        let Some(copies) = self.find(&cif_name) else {
            return Ok(());
        };
        for copy in copies {
            if copy.unused != Unused::No {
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
            self.packages = root.strings(CIF_PACKAGES_LIST);
            for package in &mut self.packages {
                package.make_ascii_lowercase();
            }
            return Ok(());
        }
        Ok(())
    }
}

/// Builder state used only during [`InstallIndex::build_with_options`].
struct IndexBuilder {
    game: PathBuf,
    documents: Option<PathBuf>,
    plugins: PathBuf,
    options: Options,
    keys: Arc<erf::KeyRing>,
    addins: Vec<paragon_formats::addins::AddInRecord>,
    offers: Vec<super::OfferEntry>,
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

    fn add_source(&mut self, kind: SourceKind, base: Base, folder: &Path) -> u32 {
        let rel = relative_slash(folder, self.base_folder(base));
        let uid = rel.rsplit('/').next().unwrap_or_default().to_ascii_lowercase();
        let addin = (kind == SourceKind::AddIn)
            .then(|| {
                let folder_name = folder.file_name().map_or_default(|name| name.to_string_lossy());
                self.addins
                    .iter()
                    .rposition(|item| item.uid.eq_ignore_ascii_case(&folder_name))
            })
            .flatten();
        self.sources.push(Source {
            kind,
            base,
            folder: rel,
            uid,
            addin,
            unreadable: 0,
        });
        (self.sources.len() - 1) as u32
    }

    fn walk(&mut self) {
        let packages_dir = find_ci(&self.game, "packages");
        self.collect_core_and_modules(Base::Game);
        for (name, folder) in folders_sorted(&packages_dir) {
            if !name.eq_ignore_ascii_case("core") {
                let src = self.add_source(SourceKind::Package, Base::Game, &folder);
                self.collect(src, &folder, None);
            }
        }

        let game_addins = find_ci(&self.game, "Addins");
        for (_, folder) in folders_sorted(&game_addins) {
            let src = self.add_source(SourceKind::AddIn, Base::Game, &folder);
            self.collect(src, &folder, None);
        }

        let game_offers = find_ci(&self.game, "Offers");
        for (_, folder) in folders_sorted(&game_offers) {
            let src = self.add_source(SourceKind::Offer, Base::Game, &folder);
            self.collect(src, &folder, None);
        }

        for (name, folder) in folders_sorted(&self.plugins) {
            let dll = folder.join(format!("{name}.dll"));
            let ovr = find_ci(&folder, "override");
            if dll.is_file() && ovr.is_dir() {
                let src = self.add_source(SourceKind::Plugin, Base::Plugins, &ovr);
                self.collect(src, &ovr, None);
            }
        }

        let Some(docs) = self.documents.clone() else {
            return;
        };
        let docs_addins = find_ci(&docs, "AddIns");
        for (_, folder) in folders_sorted(&docs_addins) {
            let src = self.add_source(SourceKind::AddIn, Base::Documents, &folder);
            self.collect(src, &folder, None);
        }

        let docs_offers = find_ci(&docs, "Offers");
        for (_, folder) in folders_sorted(&docs_offers) {
            let src = self.add_source(SourceKind::Offer, Base::Documents, &folder);
            self.collect(src, &folder, None);
        }

        self.collect_core_and_modules(Base::Documents);
    }

    // SetUpSources (0x0040DFF0) and BuildModulePath (0x005D4550) have both installed and writable roots.
    fn collect_core_and_modules(&mut self, base: Base) {
        let root = self.base_folder(base);
        let core = find_ci(&find_ci(root, "packages"), "core");
        let modules = find_ci(root, "modules");
        let overrides = find_ci(&core, "override");
        let src = self.add_source(SourceKind::Core, base, &core);
        self.collect(src, &core, Some(&overrides));
        let src = self.add_source(SourceKind::Override, base, &overrides);
        self.collect(src, &overrides, None);
        for (name, folder) in folders_sorted(&modules) {
            let kind = if name.eq_ignore_ascii_case("single player") {
                SourceKind::Campaign
            } else {
                SourceKind::Module
            };
            let src = self.add_source(kind, base, &folder);
            self.collect(src, &folder, None);
        }
    }

    /// `AddInsManager::AddFolderSource` (0x005ECB30) and `OfferManager::AddOfferSource` (0x00497670): whether an
    /// installed add-in or offer folder's files are mounted. Each mounted subfolder is tried under the profile's
    /// `AddIns\` or `Offers\` first and, only where no source opens there ([`directory_source_opens`]), under the
    /// install's (add-in install copies are placed 10000 lower by `addin_copy`, while offer install copies share the
    /// same priority). The root, `core\` and `module\` are mounted alone, every other folder with its subfolders.
    fn add_folder_source(&self, source: u32, root: &Path, dir: &Path) -> bool {
        let source = &self.sources[source as usize];
        let Some(docs) = &self.documents else {
            return true;
        };
        let container = match source.kind {
            SourceKind::AddIn => "AddIns",
            SourceKind::Offer => "Offers",
            _ => return true,
        };
        if source.base != Base::Game {
            return true;
        }
        let parts: Vec<_> = dir
            .strip_prefix(root)
            .unwrap_or(dir)
            .iter()
            .map(|p| p.to_string_lossy())
            .collect();
        let (depth, subfolders) = if parts
            .first()
            .is_some_and(|first| first.eq_ignore_ascii_case("core") || first.eq_ignore_ascii_case("module"))
        {
            match parts.get(1).map(|folder| folder.to_ascii_lowercase()).as_deref() {
                None => (1, false),
                Some("locale" | "textures") => (3, true),
                Some("audio") if parts.get(2).is_some_and(|kind| kind.eq_ignore_ascii_case("vo")) => (4, true),
                Some("audio") => (3, true),
                Some(_) => (2, true),
            }
        } else {
            (parts.len().min(1), !parts.is_empty())
        };
        let profile = find_ci(&find_ci(docs, container), &source.uid);
        let mount = parts
            .iter()
            .take(depth)
            .fold(profile, |path, part| find_ci(&path, part));
        !directory_source_opens(&mount, subfolders)
    }

    fn is_core_skip_root(&self, source: u32, root: &Path, dir: &Path) -> bool {
        let source = &self.sources[source as usize];
        if source.kind != SourceKind::Core {
            return false;
        }
        let Ok(rel) = dir.strip_prefix(root) else {
            return false;
        };
        if rel.iter().nth(3).is_some() {
            return false;
        }
        let parts: Vec<String> = rel
            .iter()
            .map(|comp| comp.to_string_lossy().to_ascii_lowercase())
            .collect();
        let refs: [&str; 3] = [
            parts.first().map_or("", String::as_str),
            parts.get(1).map_or("", String::as_str),
            parts.get(2).map_or("", String::as_str),
        ];
        match source.base {
            Base::Documents => matches!(&refs[..parts.len()], ["data" | "patch"]),
            Base::Game => match &refs[..parts.len()] {
                ["data" | "patch"] | ["audio", "sound"] => true,
                ["audio", "vo", voice] => *voice == self.options.voice,
                ["textures", folder] => {
                    *folder == self.options.textures
                        || folder.strip_prefix("patch_") == Some(self.options.textures.as_str())
                }
                _ => false,
            },
            Base::Plugins => false,
        }
    }

    fn collect(&mut self, source: u32, root: &Path, skip: Option<&Path>) {
        if !root.is_dir() {
            return;
        }
        let base = self.base_folder(self.sources[source as usize].base).to_path_buf();
        let skipped = skip.map(path_to_slash);

        let mut stack = vec![root.to_path_buf()];
        let mut visited_links: HashSet<PathBuf> = HashSet::new();
        while let Some(dir) = stack.pop() {
            let selected = self.add_folder_source(source, root, &dir);
            let skip_entries = self.is_core_skip_root(source, root, &dir);
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                if skip_entries && is_skipped_resource_source_entry(&entry.file_name().to_string_lossy()) {
                    continue;
                }
                let path = entry.path();
                let Some(info) = EntryInfo::of(&entry, &path) else {
                    continue;
                };
                if info.is_dir {
                    if let Some(ref sk) = skipped
                        && path_to_slash(&path).eq_ignore_ascii_case(sk)
                    {
                        continue;
                    }
                    if info.is_symlink && !enter_symlink_dir(&dir, &path, &mut visited_links) {
                        continue;
                    }
                    stack.push(path);
                    continue;
                }
                if !selected || !info.is_file {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                let ext = extension(&name);
                if ext == "erf" || ext == "rim" || ext == "pak" {
                    let meta = info.metadata(&entry);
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
                if name == "manifest.xml" || !paragon_formats::resources::is_valid_resource_name(&name) {
                    continue;
                }
                let size = info.metadata(&entry).map_or(0, |m| m.len());
                let loose_idx = self.loose.len() as u32;
                self.loose.push(relative_slash(&path, &base));
                self.gathered.push((
                    name,
                    CopyRecord {
                        source,
                        archive: LOOSE,
                        entry: loose_idx,
                        offset: 0,
                        packed: 0,
                        size: size.min(u64::from(LARGEST_RESOURCE)) as u32,
                        priority: 0,
                        unused: Unused::No,
                    },
                ));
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

    fn add_archive(&mut self, pending: PendingArchive, directory: DirectoryData) {
        let archive_idx = self.archives.len() as u32;
        match directory {
            DirectoryData::Erf { header, files } => {
                let source = &mut self.sources[pending.source as usize];
                let readable = header.readable() || self.keys.cipher_for(&header).is_some();

                let mut plain: HashMap<String, String> = HashMap::new();
                let mut copies_dir: Option<PathBuf> = None;
                let mut copied: Vec<String> = Vec::new();

                if !readable && let Some(ref root_copies) = self.options.archive_copies {
                    let prefix = format!("{}/", source.folder);
                    let inside = pending.relative.strip_prefix(&prefix).unwrap_or(&pending.relative);
                    let dir = root_copies.join(&source.uid).join(inside);
                    if let Ok(entries) = fs::read_dir(&dir) {
                        for entry in entries.flatten() {
                            let own = entry.file_name().to_string_lossy().into_owned();
                            plain.insert(own.to_ascii_lowercase(), own);
                        }
                    }
                    if !plain.is_empty() {
                        copies_dir = Some(dir);
                        copied.resize(files.len(), String::new());
                    }
                }

                let mut lower = String::new();
                for (e, (name, offset, packed, size)) in files.into_iter().enumerate() {
                    if name.is_empty() {
                        continue;
                    }
                    let mut covered = false;
                    if !plain.is_empty() {
                        let key = if name.bytes().any(|byte| byte.is_ascii_uppercase()) {
                            lower.clear();
                            lower.push_str(&name);
                            lower.make_ascii_lowercase();
                            lower.as_str()
                        } else {
                            name.as_str()
                        };
                        if let Some(found) = plain.get(key) {
                            copied[e].clone_from(found);
                            covered = true;
                        }
                    }
                    self.gathered.push((
                        name,
                        CopyRecord {
                            source: pending.source,
                            archive: archive_idx,
                            entry: e as u32,
                            offset,
                            packed,
                            size: size.min(LARGEST_RESOURCE),
                            priority: 0,
                            unused: Unused::No,
                        },
                    ));
                    if !readable && !covered {
                        source.unreadable += 1;
                    }
                }

                self.archives.push(ArchiveRecord {
                    source: pending.source,
                    path: pending.relative,
                    kind: ArchiveKind::Erf {
                        header,
                        copies: copies_dir,
                        copied,
                    },
                });
            }
            DirectoryData::Pak { files } => {
                let mut entries = Vec::with_capacity(files.len());
                for (name, meta) in files {
                    if name.is_empty() {
                        continue;
                    }
                    let entry_idx = entries.len() as u32;
                    entries.push(meta);
                    self.gathered.push((
                        name,
                        CopyRecord {
                            source: pending.source,
                            archive: archive_idx,
                            entry: entry_idx,
                            offset: 0,
                            packed: meta.compressed_size.min(u64::from(LARGEST_RESOURCE)) as u32,
                            size: meta.uncompressed_size.min(u64::from(LARGEST_RESOURCE)) as u32,
                            priority: 0,
                            unused: Unused::No,
                        },
                    ));
                }
                self.archives.push(ArchiveRecord {
                    source: pending.source,
                    path: pending.relative,
                    kind: ArchiveKind::Pak { entries },
                });
            }
        }
    }
}

/// Whether a folder gives `ResMan::AddSource` (0x004C7EA0) a source it keeps: the `DirectorySource` constructor
/// (0x004CFC40) leaves `open` as the answer of `DirectorySource::Scan` (0x004CF690), which is true only where the scan
/// added something, and a source that is not open is deleted. Alone, a folder adds its files of a valid resource name
/// (`DirectorySource::Add` 0x004D01E0); with its subfolders it also adds each `.rim`, each `.erf` and each subfolder
/// that opens the same way. So a folder that is missing, empty, or holds only folders it is not taken with opens
/// nothing. Not ported: an `.erf` counts here without being opened, where the exe counts it only if its archive opens.
fn directory_source_opens(folder: &Path, subfolders: bool) -> bool {
    directory_source_opens_inner(folder, subfolders, &mut HashSet::new())
}

fn directory_source_opens_inner(folder: &Path, subfolders: bool, visited_links: &mut HashSet<PathBuf>) -> bool {
    let Ok(entries) = fs::read_dir(folder) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let path = entry.path();
        let Some(info) = EntryInfo::of(&entry, &path) else {
            return false;
        };
        if info.is_dir {
            if !subfolders || (info.is_symlink && !enter_symlink_dir(folder, &path, visited_links)) {
                return false;
            }
            return directory_source_opens_inner(&path, true, visited_links);
        }
        if !info.is_file {
            return false;
        }
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        match extension(&name) {
            "erf" | "rim" | "pak" => subfolders,
            _ => paragon_formats::resources::is_valid_resource_name(&name),
        }
    })
}

/// Matches a direct child name against [`RESOURCE_SOURCE_SKIP_NAMES`] the way `DirectorySource::Scan`
/// (0x004CF690) calls `ECString::PrefixEqualsNoCase` (0x004C0B00) with `rfind('.')`.
fn is_skipped_resource_source_entry(name: &str) -> bool {
    match name.rfind('.') {
        None => RESOURCE_SOURCE_SKIP_NAMES
            .iter()
            .any(|skip| name.eq_ignore_ascii_case(skip)),
        Some(dot) => {
            let prefix = &name[..dot];
            prefix.is_ascii()
                && RESOURCE_SOURCE_SKIP_NAMES
                    .iter()
                    .any(|skip| skip.len() >= prefix.len() && prefix.eq_ignore_ascii_case(&skip[..prefix.len()]))
        }
    }
}

/// Groups copies by sorted resource name, preserving walk order within each name.
fn gather_resources(mut gathered: Vec<(String, CopyRecord)>) -> Vec<(String, Vec<CopyRecord>)> {
    // Stable sort by name keeps walk order for copies of the same name.
    gathered.sort_by(|a, b| a.0.cmp(&b.0));
    let mut resources = Vec::new();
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
        resources.push((name, copies));
    }
    resources
}
