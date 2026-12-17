use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use paragon_formats::{erf, gff4};

use super::addins::{add_in_items, add_in_records, find_add_in_folder, offers};
use super::archive::read_directory;
use super::cache::{keep_directories, load_kept, system_time_to_i64};
use super::paths::{extension, folders_sorted, path_to_slash, relative_slash};
use super::{
    ArchiveRecord, Base, CopyRecord, DirectoryData, DirectoryRead, InstallIndex, KeptDirectory, LOOSE, Options,
    PendingArchive, Source, SourceKind, Unused, campaign_file_name, find_ci,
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

    /// `AddInsManager::AddFolderSource` (0x005ECB30): whether an installed add-in folder's files are mounted. Each
    /// folder `MountResources` (0x005EF460) and `ApplyChanges` (0x005F4610) mount is tried under the profile's
    /// `AddIns\` first and, only where that is no folder, under the install's (whose copies `addin_copy` places 10000
    /// lower). The mounts: the add-in's root and `module\` (alone), and of `module\` and `core\` the `data`, `env`,
    /// `patch`, `override`, `audio\sound`, `audio\vo\<language>`, `locale\<locale>` and `textures\<quality>` folders
    /// with what they hold.
    fn add_folder_source(&self, source: u32, root: &Path, dir: &Path) -> bool {
        let source = &self.sources[source as usize];
        let Some(docs) = &self.documents else {
            return true;
        };
        if source.kind != SourceKind::AddIn || source.base != Base::Game {
            return true;
        }
        let parts: Vec<_> = dir
            .strip_prefix(root)
            .unwrap_or(dir)
            .iter()
            .map(|p| p.to_string_lossy())
            .collect();
        let depth = match parts.get(1).map(|folder| folder.to_ascii_lowercase()).as_deref() {
            None => parts.len(),
            Some("locale" | "textures") => 3,
            Some("audio") if parts.get(2).is_some_and(|kind| kind.eq_ignore_ascii_case("vo")) => 4,
            Some("audio") => 3,
            Some(_) => 2,
        };
        let profile = find_ci(&find_ci(docs, "AddIns"), &source.uid);
        !parts
            .iter()
            .take(depth)
            .fold(profile, |path, part| find_ci(&path, part))
            .is_dir()
    }

    fn collect(&mut self, source: u32, root: &Path, skip: Option<&Path>) {
        if !root.is_dir() {
            return;
        }
        let base = self.base_folder(self.sources[source as usize].base).to_path_buf();
        let skipped = skip.map(path_to_slash);

        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let selected = self.add_folder_source(source, root, &dir);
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
                if !selected || !ft.is_file() {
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
                if name == "manifest.xml" || !paragon_formats::resources::is_valid_resource_name(&name) {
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
            if !readable && !covered {
                source.unreadable += 1;
            }
        }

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
