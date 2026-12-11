use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use paragon_formats::{erf, gff4};

use super::addins::{parse_addins_xml, scan_manifests};
use super::archive::read_directory;
use super::cache::{keep_directories, load_kept, system_time_to_i64};
use super::paths::{extension, folders_sorted, path_to_slash, relative_slash};
use super::{
    AddInEntry, ArchiveRecord, Base, CopyRecord, DirectoryData, DirectoryRead, InstallIndex, KeptDirectory, LOOSE,
    Options, PendingArchive, Source, SourceKind, Unused, campaign_file_name, find_ci,
};

/// Maximum worker threads used when scanning archive directories in parallel.
const MAX_READERS: usize = 16;

/// Upper cap on a single resource size (1 GiB); anything larger indicates a damaged directory.
const LARGEST_RESOURCE: u32 = 1 << 30;

/// GFF4 field label for `CampaignCIFPackagesList` in `.cif` files.
const CIF_PACKAGES_LIST: u32 = 17_124;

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
        let keys = Arc::new(erf::KeyRing::from_gog_exe(&exe_path).unwrap_or_default());

        let (addins_list, offers_list) = load_addins_and_offers(game, documents);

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

        // Populate resolved folder paths on AddInEntry (Documents over Game).
        let mut addin_folders: HashMap<&str, PathBuf> = HashMap::new();
        for source in &builder.sources {
            if source.kind == SourceKind::AddIn {
                let uid = source.uid.as_str();
                if !addin_folders.contains_key(uid) || source.base == Base::Documents {
                    let full = builder.base_folder(source.base).join(&source.folder);
                    addin_folders.insert(uid, full);
                }
            }
        }
        for entry in &mut builder.addins {
            entry.folder = addin_folders.get(entry.uid.to_ascii_lowercase().as_str()).cloned();
        }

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
            open: Mutex::new(Vec::new()),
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

/// Loads `AddIns.xml` and `offers.xml` using the fallback chain:
/// 1. `<documents>/Settings/<file>`
/// 2. `<game>/__support/userdocs/<file>` (GOG Ultimate Edition default userdocs)
/// 3. Synthesize from `AddIns/*/manifest.xml` (Documents then Game) or `Offers/*/manifest.xml` (Game).
fn load_addins_and_offers(game: &Path, documents: Option<&Path>) -> (Vec<AddInEntry>, Vec<AddInEntry>) {
    let docs_settings = documents.map(|docs| find_ci(docs, "Settings"));
    let userdocs = find_ci(&find_ci(game, "__support"), "userdocs");

    let read_from_settings_or_userdocs = |file_name: &str| -> Option<Vec<u8>> {
        if let Some(ref settings) = docs_settings {
            let path = find_ci(settings, file_name);
            if path.is_file() {
                return fs::read(&path).ok();
            }
        }
        let fallback = find_ci(&userdocs, file_name);
        if fallback.is_file() {
            return fs::read(&fallback).ok();
        }
        None
    };

    let addins_list = if let Some(bytes) = read_from_settings_or_userdocs("AddIns.xml") {
        parse_addins_xml(&bytes, "AddInItem")
    } else {
        let mut roots = Vec::new();
        if let Some(docs) = documents {
            let dir = find_ci(docs, "AddIns");
            if dir.is_dir() {
                roots.push(dir);
            }
        }
        let game_addins = find_ci(game, "Addins");
        if game_addins.is_dir() {
            roots.push(game_addins);
        }
        scan_manifests(&roots, "AddInsList", "AddInItem")
    };

    let offers_list = if let Some(bytes) = read_from_settings_or_userdocs("offers.xml") {
        parse_addins_xml(&bytes, "OfferItem")
    } else {
        let game_offers = find_ci(game, "Offers");
        if game_offers.is_dir() {
            scan_manifests(&[game_offers], "OfferList", "OfferItem")
        } else {
            Vec::new()
        }
    };

    (addins_list, offers_list)
}

/// Builder state used only during [`InstallIndex::build_with_options`].
struct IndexBuilder {
    game: PathBuf,
    documents: Option<PathBuf>,
    plugins: PathBuf,
    options: Options,
    keys: Arc<erf::KeyRing>,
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
            id,
            kind,
            base,
            folder: rel,
            uid,
            addin,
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

        for (name, folder) in folders_sorted(&self.plugins) {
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
        let skipped = skip.map(path_to_slash);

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
                        && path_to_slash(&path).eq_ignore_ascii_case(sk)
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
                        offset: 0,
                        packed: 0,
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

    fn add_archive(&mut self, pending: PendingArchive, directory: DirectoryData) {
        let DirectoryData { header, files } = directory;
        let source = &mut self.sources[pending.source as usize];
        let readable = header.readable() || self.keys.cipher_for(&header).is_some();
        let archive_idx = self.archives.len() as u32;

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
            source.files += 1;
            if !readable && !covered {
                source.unreadable += 1;
            }
        }
        source.archives += 1;

        self.archives.push(ArchiveRecord {
            source: pending.source,
            path: pending.relative,
            header,
            copies: copies_dir,
            copied,
        });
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
