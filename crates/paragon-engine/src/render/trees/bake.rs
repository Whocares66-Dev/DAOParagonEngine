//! SpeedTree process, cache keys, and baked geometry decoding.
use super::lod::LodValues;
use bevy::{platform::collections::HashMap, prelude::*};
use paragon_assets::Index;
use paragon_core::math::angle::degrees_to_radians;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};

static STAGING_SEQ: AtomicU64 = AtomicU64::new(0);

/// Returns a unique sibling staging path inside `dir` for atomic cache publication.
pub(super) fn staging_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let seq = STAGING_SEQ.fetch_add(1, Ordering::Relaxed);
    dir.join(format!(".{stem}.{}.{seq}.{ext}.tmp", std::process::id()))
}

/// Atomically publishes a validated staged file into `dest`, replacing any stale destination.
pub(super) fn publish_file(staged: &Path, dest: &Path) -> std::io::Result<()> {
    match std::fs::rename(staged, dest) {
        Ok(()) => Ok(()),
        Err(err) if dest.exists() => {
            let _ = std::fs::remove_file(dest);
            std::fs::rename(staged, dest).or(Err(err))
        }
        Err(err) => Err(err),
    }
}

/// The baker next to the running binary, unless `PARAGON_SPT_BAKE` names another.
pub fn baker() -> Option<PathBuf> {
    let runtime = std::env::var("PARAGON_SPT_BAKE").ok();
    crate::settings::resolve_tree_baker(runtime.as_deref(), crate::settings::sibling_tree_baker().as_deref())
}

/// Where the baked SpeedTree meshes (`.ptree`) and wind tables (`.pwnd`) are kept between runs:
/// `<game>/paragon/speedtree`.
pub fn cache_dir(game: &Path) -> PathBuf {
    game.join("paragon").join("speedtree")
}

/// Locates `speedtreert.dll` inside `<game>/bin_ship`, matching case-insensitively on case-sensitive filesystems.
pub(super) fn speedtree_dll(game: &Path) -> PathBuf {
    let bin_ship = game.join("bin_ship");
    let lower = bin_ship.join("speedtreert.dll");
    if lower.exists() {
        return lower;
    }
    if let Ok(entries) = std::fs::read_dir(&bin_ship) {
        for entry in entries.flatten() {
            if entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case("speedtreert.dll")
            {
                return entry.path();
            }
        }
    }
    lower
}

/// Whether `baker` is a Windows `.exe` being invoked on a non-Windows host and therefore needs Wine.
pub(super) fn uses_wine(baker: &Path) -> bool {
    #[cfg(windows)]
    {
        let _ = baker;
        false
    }
    #[cfg(not(windows))]
    {
        baker.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    }
}

/// Builds a `Command` that runs `baker` directly on Windows (or for native scripts on Unix), or through Wine when
/// running a 32-bit Windows `.exe` baker on macOS / Linux (`PARAGON_WINE` overrides the `wine` binary name).
pub(super) fn baker_command(baker: &Path) -> Command {
    if uses_wine(baker) {
        let wine = std::env::var_os("PARAGON_WINE")
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| OsString::from("wine"));
        let mut cmd = Command::new(wine);
        cmd.arg(baker).env("WINEDEBUG", "-all").env("MVK_CONFIG_LOG_LEVEL", "0");
        cmd
    } else {
        Command::new(baker)
    }
}

/// Formats a host path argument for `baker`: native path directly, or `Z:<abs_path>` when running under Wine.
pub(super) fn baker_path_arg(baker: &Path, path: &Path) -> OsString {
    if uses_wine(baker) {
        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir().map_or_else(|_| path.to_path_buf(), |cwd| cwd.join(path))
        };
        let mut out = OsString::from("Z:");
        out.push(abs.as_os_str());
        out
    } else {
        path.as_os_str().to_os_string()
    }
}

/// Current baked tree binary format version (`tools/spt_bake/spt_bake.cpp`).
const PTRE_VERSION: u32 = 8;
/// Previous baked tree binary format version accepted as a read-only offline fallback when no baker is available.
const PTRE_LEGACY_VERSION: u32 = 7;

/// What the baker makes, by revision: a change to what it writes (the format, or the calls it makes
/// before the DLL computes) makes new cache entries.
const BAKE_REVISION: &[u8] = b"PTRE8";
/// Previous cache revision used only as a read-only offline fallback when no baker binary is available.
const LEGACY_BAKE_REVISION: &[u8] = b"PTRE7";

fn hash_with_revision(revision: &[u8], bytes: impl IntoIterator<Item = u8>) -> u64 {
    revision
        .iter()
        .copied()
        .chain(bytes)
        .fold(0xcbf2_9ce4_8422_2325, |hash, b| {
            (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        })
}

fn key_for(revision: &[u8], name: &str, bytes: &[u8]) -> String {
    format!(
        "{}-{:016x}",
        name.trim_end_matches(".spt"),
        hash_with_revision(revision, bytes.iter().copied())
    )
}

/// A tree's cache key: its name and FNV-1a of its bytes and of the baker's revision, so a changed
/// file or baker makes a new entry.
fn key(name: &str, bytes: &[u8]) -> String {
    key_for(BAKE_REVISION, name, bytes)
}

/// Both cache formats include the baker revision in their FNV-1a hash.
pub(super) fn cache_hash(bytes: impl IntoIterator<Item = u8>) -> u64 {
    hash_with_revision(BAKE_REVISION, bytes)
}

/// Previous revision's FNV-1a cache hash, used only as a read-only fallback when no baker binary is available.
pub(super) fn legacy_cache_hash(bytes: impl IntoIterator<Item = u8>) -> u64 {
    hash_with_revision(LEGACY_BAKE_REVISION, bytes)
}

/// Summary of an offline [`bake_all`] pass over a Dragon Age: Origins install.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BakeSummary {
    pub out_dir: PathBuf,
    pub trees_total: usize,
    pub trees_ok: usize,
    pub trees_failed: usize,
    pub winds_total: usize,
    pub winds_ok: usize,
    pub winds_failed: usize,
}

/// Pre-bakes every `.spt` SpeedTree mesh and `.wnd` wind table in `game` into `<game>/paragon/speedtree`
/// in parallel across worker threads, skipping entries that are already present and valid in the cache.
pub fn bake_all(game: &Path, baker: Option<&Path>) -> Result<BakeSummary, String> {
    // Small batches let parallel workers saturate CPU cores while keeping Windows / Wine command lines short.
    const BATCH_SIZE: usize = 16;
    const MAX_WORKERS: usize = 8;

    let dll = speedtree_dll(game);
    if !dll.exists() {
        return Err(format!(
            "missing {} (pass the Dragon Age: Origins install directory)",
            dll.display()
        ));
    }
    let install = Index::build(game, None, None).map_err(|e| format!("indexing {}: {e}", game.display()))?;
    let mut spts: Vec<String> = install.names().filter(|name| name.ends_with(".spt")).collect();
    spts.sort();
    spts.dedup();

    let mut wnds: Vec<String> = install.names().filter(|name| name.ends_with(".wnd")).collect();
    wnds.sort();
    wnds.dedup();

    // Deduplicate wind configs by content hash so parallel workers never race on the same `.pwnd` destination.
    let mut unique_winds: Vec<[f32; 9]> = Vec::new();
    let mut seen_winds = bevy::platform::collections::HashSet::new();
    for wnd in &wnds {
        let Ok(bytes) = install.read(wnd) else {
            continue;
        };
        let Some(values) = paragon_assets::wind_read(&bytes) else {
            continue;
        };
        let hash = cache_hash(values.iter().flat_map(|v| v.to_bits().to_le_bytes()));
        if seen_winds.insert(hash) {
            unique_winds.push(values);
        }
    }

    let dir = cache_dir(game);
    std::fs::create_dir_all(&dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;

    let tree_chunks: Vec<&[String]> = spts.chunks(BATCH_SIZE).collect();
    let trees_ok = AtomicUsize::new(0);
    let winds_ok = AtomicUsize::new(0);

    // When invoking a Windows baker through Wine, run the first batch synchronously so `wineserver` and the
    // prefix finish initializing before parallel workers spawn.
    let start_chunk = if baker.is_some_and(uses_wine) && !tree_chunks.is_empty() {
        let refs: Vec<&str> = tree_chunks[0].iter().map(String::as_str).collect();
        let baked = baked_trees_in(&dir, &install, game, &refs, baker);
        trees_ok.fetch_add(baked.len(), Ordering::Relaxed);
        1
    } else {
        0
    };

    let remaining_chunks = &tree_chunks[start_chunk..];
    let total_jobs = remaining_chunks.len() + unique_winds.len();
    let workers = std::thread::available_parallelism()
        .map_or(4, std::num::NonZero::get)
        .min(MAX_WORKERS)
        .min(total_jobs.max(1));
    let next_job = AtomicUsize::new(0);

    std::thread::scope(|scope| {
        for _ in 0..workers {
            let dir = &dir;
            let install = &install;
            let trees_ok = &trees_ok;
            let winds_ok = &winds_ok;
            let next_job = &next_job;
            let unique_winds = &unique_winds;
            scope.spawn(move || {
                loop {
                    let idx = next_job.fetch_add(1, Ordering::Relaxed);
                    if idx < remaining_chunks.len() {
                        let refs: Vec<&str> = remaining_chunks[idx].iter().map(String::as_str).collect();
                        let baked = baked_trees_in(dir, install, game, &refs, baker);
                        trees_ok.fetch_add(baked.len(), Ordering::Relaxed);
                    } else if let Some(values) = unique_winds.get(idx - remaining_chunks.len()) {
                        if super::wind::bake_wind_values(dir, game, values, baker).is_some() {
                            winds_ok.fetch_add(1, Ordering::Relaxed);
                        }
                    } else {
                        break;
                    }
                }
            });
        }
    });

    let trees_ok = trees_ok.into_inner();
    let winds_ok = winds_ok.into_inner();
    let winds_total = unique_winds.len();
    Ok(BakeSummary {
        out_dir: dir,
        trees_total: spts.len(),
        trees_ok,
        trees_failed: spts.len().saturating_sub(trees_ok),
        winds_total,
        winds_ok,
        winds_failed: winds_total.saturating_sub(winds_ok),
    })
}

/// The baked trees the level needs, by `.spt` name in lower case: read from the cache, the ones
/// it lacks baked first by tools/spt_bake from the game's DLL.
pub(super) fn baked_trees(
    install: &Index,
    game: &Path,
    names: &[&str],
    baker: Option<&Path>,
) -> HashMap<String, Baked> {
    baked_trees_in(&cache_dir(game), install, game, names, baker)
}

pub(super) fn baked_trees_in(
    dir: &Path,
    install: &Index,
    game: &Path,
    names: &[&str],
    baker: Option<&Path>,
) -> HashMap<String, Baked> {
    let _phase = paragon_assets::profile::phase("trees: cache keys and reads");
    let mut entries = Vec::with_capacity(names.len());
    for name in names {
        let bytes = match install.read(name) {
            Ok(bytes) => bytes,
            Err(e) => {
                warn!("tree {name}: {e}");
                continue;
            }
        };
        let key = key(name, &bytes);
        entries.push((*name, key, bytes));
    }

    // Validate existing cache files first (in parallel when the task pool is available).
    // Any missing or corrupt/truncated cache entry is removed and queued for baking.
    let mut cached: Vec<Option<Result<Baked, String>>> = (0..entries.len()).map(|_| None).collect();
    let decode_cached = |dir: &Path, key: &str| -> Option<Result<Baked, String>> {
        let path = dir.join(format!("{key}.ptree"));
        match std::fs::read(&path) {
            Ok(bytes) => Some(Baked::read(&bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => Some(Err(e.to_string())),
        }
    };
    if let Some(pool) = bevy::tasks::ComputeTaskPool::try_get() {
        pool.scope(|scope| {
            for ((_, key, _), slot) in entries.iter().zip(&mut cached) {
                scope.spawn(async move {
                    *slot = decode_cached(dir, key);
                });
            }
        });
    } else {
        for ((_, key, _), slot) in entries.iter().zip(&mut cached) {
            *slot = decode_cached(dir, key);
        }
    }

    let mut out = HashMap::new();
    let mut missing: Vec<(String, Vec<u8>)> = Vec::new();
    let mut pending_names: Vec<(&str, String)> = Vec::new();
    let mut queued_keys = bevy::platform::collections::HashSet::new();
    let mut legacy_loaded = 0usize;

    for ((name, key, spt_bytes), slot) in entries.into_iter().zip(cached) {
        match slot {
            Some(Ok(baked)) => {
                out.insert(name.to_owned(), baked);
            }
            Some(Err(e)) => {
                let path = dir.join(format!("{key}.ptree"));
                warn!(
                    "tree {name} ({}): invalid cache entry ({e}); rebuilding",
                    path.display()
                );
                let _ = std::fs::remove_file(&path);
                if queued_keys.insert(key.clone()) {
                    missing.push((key.clone(), spt_bytes));
                }
                pending_names.push((name, key));
            }
            None => {
                if baker.is_none() {
                    let legacy_key = key_for(LEGACY_BAKE_REVISION, name, &spt_bytes);
                    let legacy_path = dir.join(format!("{legacy_key}.ptree"));
                    if let Ok(legacy_bytes) = std::fs::read(&legacy_path)
                        && let Ok(baked) = Baked::read_legacy_v7(&legacy_bytes)
                    {
                        out.insert(name.to_owned(), baked);
                        legacy_loaded += 1;
                        continue;
                    }
                }
                if queued_keys.insert(key.clone()) {
                    missing.push((key.clone(), spt_bytes));
                }
                pending_names.push((name, key));
            }
        }
    }
    if legacy_loaded > 0 {
        warn!(
            "loaded {legacy_loaded} legacy PTRE v7 trees from {} because no tree baker is available; run `make speedtree` to refresh to PTRE v8",
            dir.display()
        );
    }

    if !missing.is_empty() {
        let mut newly_baked = bake_staged(dir, game, &missing, baker);
        drop(missing); // Release source .spt bytes after baking.
        for (name, key) in pending_names {
            if let Some(baked) = newly_baked.remove(&key) {
                out.insert(name.to_owned(), baked);
            } else {
                // Re-read if multiple input names shared the same content key.
                let path = dir.join(format!("{key}.ptree"));
                if let Ok(bytes) = std::fs::read(&path)
                    && let Ok(baked) = Baked::read(&bytes)
                {
                    out.insert(name.to_owned(), baked);
                }
            }
        }
    }
    out
}

/// Runs the baker in a private staging directory, validates every produced `.ptree` with [`Baked::read`],
/// and publishes only validated outputs into `dir` via rename.
fn bake_staged(dir: &Path, game: &Path, trees: &[(String, Vec<u8>)], baker: Option<&Path>) -> HashMap<String, Baked> {
    let _phase = paragon_assets::profile::phase("trees: baker process");
    let mut decoded = HashMap::new();
    let Some(baker) = baker else {
        warn!(
            "no tree baker was built (run `make speedtree` to pre-bake into {}): trees are not drawn",
            dir.display()
        );
        return decoded;
    };
    if let Err(e) = std::fs::create_dir_all(dir) {
        warn!("{}: {e}", dir.display());
        return decoded;
    }
    let seq = STAGING_SEQ.fetch_add(1, Ordering::Relaxed);
    let staging = dir.join(format!(".staging-{}-{seq}", std::process::id()));
    if let Err(e) = std::fs::create_dir_all(&staging) {
        warn!("{}: {e}", staging.display());
        return decoded;
    }
    let inputs: Vec<PathBuf> = trees
        .iter()
        .filter_map(|(key, bytes)| {
            let path = staging.join(format!("{key}.spt"));
            std::fs::write(&path, bytes).ok().map(|_| path)
        })
        .collect();
    let started = std::time::Instant::now();
    let dll = speedtree_dll(game);
    let mut cmd = baker_command(baker);
    cmd.arg(baker_path_arg(baker, &dll))
        .arg(baker_path_arg(baker, &staging));
    for input in &inputs {
        cmd.arg(baker_path_arg(baker, input));
    }
    match cmd.output() {
        Ok(output) => {
            let said = String::from_utf8_lossy(&output.stdout);
            for line in said.lines().filter(|l| !l.starts_with("ok ")) {
                warn!("tree baker: {line}");
            }
            if !output.stderr.is_empty() {
                warn!("tree baker: {}", String::from_utf8_lossy(&output.stderr).trim());
            }
            info!(
                "baked {} trees with {} in {:.2} s",
                said.lines().filter(|l| l.starts_with("ok ")).count(),
                dll.display(),
                started.elapsed().as_secs_f32()
            );
        }
        Err(e) => warn!("tree baker {}: {e}", baker.display()),
    }
    for (key, _) in trees {
        let staged = staging.join(format!("{key}.ptree"));
        let Ok(bytes) = std::fs::read(&staged) else {
            continue;
        };
        match Baked::read(&bytes) {
            Ok(baked) => {
                let dest = dir.join(format!("{key}.ptree"));
                if let Err(e) = publish_file(&staged, &dest) {
                    warn!("tree cache {}: {e}", dest.display());
                }
                decoded.insert(key.clone(), baked);
            }
            Err(e) => {
                warn!("tree baker produced invalid {key}.ptree ({e}); discarding");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&staging);
    decoded
}

/// A branch or frond set as the baker writes it (tools/spt_bake/spt_bake.cpp says the format).
#[derive(Default)]
pub(super) struct Indexed {
    pub(super) positions: Vec<[f32; 3]>,
    pub(super) normals: Vec<[f32; 3]>,
    pub(super) binormals: Vec<[f32; 3]>,
    pub(super) tangents: Vec<[f32; 3]>,
    pub(super) uv: Vec<[f32; 2]>,
    /// The wind per vertex, as the exe's TEXCOORD0 gives it (0x005340D6): the two matrices' indices and weights.
    pub(super) wind: Vec<[f32; 4]>,
    /// Triangle lists, a level of detail each.
    pub(super) lods: Vec<Vec<u32>>,
}

/// A level of detail's leaves and its own per-LOD card table (`SLeaf[lod].m_pCards`, `0x0052C5B0`).
#[derive(Default)]
pub(super) struct Leaves {
    pub(super) centres: Vec<[f32; 3]>,
    /// Four corners a leaf.
    pub(super) normals: Vec<[f32; 3]>,
    pub(super) cards: Vec<u8>,
    pub(super) wind: Vec<[f32; 4]>,
    /// Each leaf's frame at corner 0 (the mesh leaves' tangent, binormal and normal: 0x0052C8E0).
    pub(super) tangents: Vec<[f32; 3]>,
    pub(super) binormals: Vec<[f32; 3]>,
    /// Per-LOD `SCard` definitions (`SLeaf[lod].m_pCards`), preserving coarser-LOD leaf card scaling.
    pub(super) card_table: Vec<Card>,
}

/// A leaf mesh of a card (SMesh, DAOLib dev/TREES.md 2), in its own space.
#[derive(Clone)]
pub(super) struct CardMesh {
    pub(super) positions: Vec<[f32; 3]>,
    pub(super) normals: Vec<[f32; 3]>,
    pub(super) uv: Vec<[f32; 2]>,
    pub(super) indices: Vec<u32>,
}

/// A leaf card: its texture coordinates and planar corners `(right, up)` about the leaf's centre
/// built from `(width, height, pivot)` as `spt_leafcards.vsh` does (`0x0052C5B0`).
#[derive(Clone)]
pub(super) struct Card {
    pub(super) uv: [[f32; 2]; 4],
    pub(super) corners: [[f32; 2]; 4],
    /// The offsets of the card's turn to the eye, in radians (TEXCOORD2.xy, 0x0052C79A..0x0052C819).
    pub(super) angles: [f32; 2],
    /// Where the card is a mesh (more than 2 indices, 0x0052C98B), the leaf is drawn as that and not as a card.
    pub(super) mesh: Option<CardMesh>,
}

/// Planar leaf-card corner offsets `(right, up)` about the leaf's centre from `(width, height, pivot)`,
/// matching `SpeedTreeModel::FillLeafCardVertices` (`0x0052C5B0`) and `spt_leafcards.vsh` (`c60..c63`).
pub(super) fn leaf_card_corners(width: f32, height: f32, pivot_x: f32, pivot_y: f32) -> [[f32; 2]; 4] {
    const OFFSETS: [[f32; 2]; 4] = [[0.5, 0.5], [-0.5, 0.5], [-0.5, -0.5], [0.5, -0.5]];
    let px = pivot_x - 0.5;
    let py = pivot_y - 0.5;
    std::array::from_fn(|k| [(OFFSETS[k][0] + px) * width, (OFFSETS[k][1] + py) * height])
}

/// A tree as tools/spt_bake made it.
pub(super) struct Baked {
    /// Half the bounding box's size (GetBoundingBox after Compute), whose scaled length is the instance's radius,
    /// which its levels of detail go by (UpdateBoundingSphere 0x0052E360; DAOLib dev/TREES.md).
    pub(super) half_extent: Vec3,
    /// The branches' diffuse and normal maps, the composite's (fronds' and leaves') diffuse, the
    /// billboards' diffuse and normal atlases.
    pub(super) bark: String,
    pub(super) bark_normal: String,
    pub(super) composite: String,
    pub(super) billboard_maps: (String, String),
    pub(super) branches: Indexed,
    pub(super) fronds: Indexed,
    pub(super) leaves: Vec<Leaves>,
    /// SLeaf[0]'s rock and rustle scalars (g_vLeafAngleScalars, 0x00531316).
    pub(super) leaf_scalars: [f32; 2],
    pub(super) billboard: Option<Billboard>,
    /// What GetLodValues gives at L = (i + 1)/n, i < n.
    pub(super) lods: Vec<LodValues>,
    /// Its collision objects (GetNumCollisionObjects, GetCollisionObject).
    pub(super) collision: Arc<Vec<paragon_assets::TreeObject>>,
}

/// The tree's 360° billboard: its quad's size, each image's corners in the atlas (right top, left
/// top, left bottom, right bottom) and how far from its own angle an image stays whole (token
/// 75005, the images' cross-fade).
pub(super) struct Billboard {
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) images: Vec<[f32; 8]>,
    pub(super) transition: f32,
    /// The billboards' vertices' lighting scalars (spt_billboards0.vsh's v3.x and v3.y, spt_billboards0.psh's v6): the
    /// light is lerped between them by the camera's angle to the sun.
    pub(super) light: [f32; 2],
}

/// A little-endian reader over the baker's file.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.bytes.len());
        let end = end.ok_or_else(|| format!("ends early, at {}", self.at))?;
        let out = &self.bytes[self.at..end];
        self.at = end;
        Ok(out)
    }

    fn pad(&mut self) {
        self.at = self.at.next_multiple_of(4);
    }

    fn u32(&mut self) -> Result<u32, String> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn f32(&mut self) -> Result<f32, String> {
        self.u32().map(f32::from_bits)
    }

    fn floats<const N: usize>(&mut self, n: usize) -> Result<Vec<[f32; N]>, String> {
        let size = n
            .checked_mul(N)
            .and_then(|n| n.checked_mul(4))
            .ok_or("float count overflow")?;
        Ok(self
            .take(size)?
            .chunks_exact(N * 4)
            .map(|bytes| {
                let floats = bytes.as_chunks::<4>().0;
                std::array::from_fn(|i| f32::from_le_bytes(floats[i]))
            })
            .collect())
    }

    fn count(&mut self) -> Result<usize, String> {
        let n = self.u32()? as usize;
        // No count runs past the file: a bad file fails here, not in an allocation.
        if n > self.bytes.len() {
            return Err(format!("a count of {n} at {}", self.at - 4));
        }
        Ok(n)
    }

    fn string(&mut self) -> Result<String, String> {
        let n = self.count()?;
        let s = String::from_utf8_lossy(self.take(n)?).into_owned();
        self.pad();
        Ok(s)
    }

    fn indexed(&mut self) -> Result<Indexed, String> {
        self.f32()?; // the DLL's alpha test value: the engine's reference is OPAQUE_ALPHA
        let n = self.count()?;
        let positions = self.floats::<3>(n)?;
        let normals = self.floats::<3>(n)?;
        let binormals = self.floats::<3>(n)?;
        let tangents = self.floats::<3>(n)?;
        let uv = self.floats::<2>(n)?;
        self.take(n * 8)?; // the detail layer's coordinates
        let weights = self.floats::<2>(n)?;
        let wind = wind_vertices(&weights, self.take(n * 2)?);
        self.pad();
        let lods = (0..self.count()?)
            .map(|_| {
                let count = self.count()?;
                Ok(self
                    .take(count * 4)?
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| u32::from_le_bytes(*b))
                    .collect())
            })
            .collect::<Result<Vec<Vec<u32>>, String>>()?;
        if lods.iter().flatten().any(|&i| i as usize >= n) {
            return Err("an index past the vertices".into());
        }
        Ok(Indexed {
            positions,
            normals,
            binormals,
            tangents,
            uv,
            wind,
            lods,
        })
    }

    fn card(&mut self, legacy_v7: bool) -> Result<Card, String> {
        let [width, height, pivot_x, pivot_y, a0, a1] = self.floats::<6>(1)?[0];
        let uv = self.floats::<2>(4)?;
        if legacy_v7 {
            // Legacy v7 stored CPU pre-rotated SCard::m_pCoords (12 floats); skip and rebuild planar corners below.
            self.take(12 * 4)?;
        }
        let count = self.count()?;
        let mesh = if count > 0 {
            let positions = self.floats::<3>(count)?;
            let normals = self.floats::<3>(count)?;
            let uv = self.floats::<2>(count)?;
            let n = self.count()?;
            let indices: Vec<u32> = self
                .take(n * 4)?
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| u32::from_le_bytes(*b))
                .collect();
            if indices.iter().any(|&i| i as usize >= count) {
                return Err("a leaf mesh index past its vertices".into());
            }
            Some(CardMesh {
                positions,
                normals,
                uv,
                indices,
            })
        } else {
            None
        };
        Ok(Card {
            uv: [uv[0], uv[1], uv[2], uv[3]],
            corners: leaf_card_corners(width, height, pivot_x, pivot_y),
            // degrees to radians by the double at 0x00AF14C0, rounded to a float (0x0052C7D5..0x0052C7EF)
            angles: [degrees_to_radians(a0), degrees_to_radians(a1)],
            mesh,
        })
    }
}

/// The wind's float4 a vertex carries: (matrix index, weight, matrix index, weight).
pub(super) fn wind_vertices(weights: &[[f32; 2]], matrices: &[u8]) -> Vec<[f32; 4]> {
    weights
        .iter()
        .zip(matrices.as_chunks::<2>().0)
        .map(|(w, m)| [f32::from(m[0]), w[0], f32::from(m[1]), w[1]])
        .collect()
}

impl Baked {
    pub(super) fn read(bytes: &[u8]) -> Result<Self, String> {
        Self::read_version(bytes, PTRE_VERSION)
    }

    pub(super) fn read_legacy_v7(bytes: &[u8]) -> Result<Self, String> {
        Self::read_version(bytes, PTRE_LEGACY_VERSION)
    }

    fn read_version(bytes: &[u8], expected_version: u32) -> Result<Self, String> {
        let mut r = Reader { bytes, at: 0 };
        if r.take(4)? != b"PTRE" {
            return Err("not a baked tree".into());
        }
        let version = r.u32()?;
        if version != expected_version {
            return Err(format!("baked tree version {version} (expected {expected_version})"));
        }
        let legacy_v7 = version == PTRE_LEGACY_VERSION;
        let [min, max] = r.floats::<3>(2)?.try_into().map_err(|_| "the box")?;
        let half_extent = (Vec3::from_array(max) - Vec3::from_array(min)) * 0.5;
        r.f32()?; // the size (GetTreeSize): not what the levels of detail go by
        r.f32()?; // the size's variance
        let bark = r.string()?;
        let bark_normal = r.string()?;
        let composite = r.string()?;
        r.string()?; // the composite's normal map
        let billboard_maps = (r.string()?, r.string()?);
        let branches = r.indexed()?;
        let fronds = r.indexed()?;
        let mut leaves = Vec::new();
        for _ in 0..r.count()? {
            let n = r.count()?;
            let centres = r.floats::<3>(n)?;
            let normals = r.floats::<3>(n * 4)?;
            let binormals = r.floats::<3>(n)?; // corner 0
            let tangents = r.floats::<3>(n)?; // corner 0
            r.take(n * 4)?; // dimming: spt_leafcards.psh ignores v1.w
            let weights = r.floats::<2>(n)?;
            r.take(n * 4)?; // colours
            r.take(n)?; // maps
            let cards = r.take(n)?.to_vec();
            let wind = wind_vertices(&weights, r.take(n * 2)?);
            r.pad();
            let card_table = if legacy_v7 {
                Vec::new()
            } else {
                let card_count = r.count()?;
                (0..card_count).map(|_| r.card(false)).collect::<Result<Vec<_>, _>>()?
            };
            leaves.push(Leaves {
                centres,
                normals,
                cards,
                wind,
                tangents,
                binormals,
                card_table,
            });
        }
        let leaf_scalars = [r.f32()?, r.f32()?];
        if legacy_v7 {
            let card_count = r.count()?;
            let shared_cards = (0..card_count).map(|_| r.card(true)).collect::<Result<Vec<_>, _>>()?;
            for lod in &mut leaves {
                lod.card_table.clone_from(&shared_cards);
            }
        }
        let (width, height) = (r.f32()?, r.f32()?);
        let images = r.count()?;
        let images = r.floats::<8>(images)?;
        let transition = r.f32()?;
        let light = [r.f32()?, r.f32()?];
        let billboard = (!images.is_empty()).then_some(Billboard {
            width,
            height,
            images,
            transition,
            light,
        });
        let samples = r.count()?;
        let lods = (0..samples)
            .map(|_| {
                let (branch, branch_alpha) = (r.u32()? as i32, r.f32()?);
                let (frond, frond_alpha) = (r.u32()? as i32, r.f32()?);
                let leaves = [r.u32()? as i32, r.u32()? as i32];
                let leaf_alphas = [r.f32()?, r.f32()?];
                Ok(LodValues {
                    branch,
                    branch_alpha,
                    frond,
                    frond_alpha,
                    leaves,
                    leaf_alphas,
                    billboard_fade: r.f32()?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let objects = r.u32()? as usize;
        let mut collision = Vec::with_capacity(objects.min(1024));
        for _ in 0..objects {
            let kind = r.u32()? as i32;
            let three = |r: &mut Reader| -> Result<[f32; 3], String> { Ok([r.f32()?, r.f32()?, r.f32()?]) };
            let position = three(&mut r)?;
            let dimensions = three(&mut r)?;
            let angles = three(&mut r)?;
            collision.push(paragon_assets::TreeObject {
                kind,
                position,
                dimensions,
                angles,
            });
        }
        let collision = Arc::new(collision);
        Ok(Self {
            half_extent,
            bark,
            bark_normal,
            composite,
            billboard_maps,
            branches,
            fronds,
            leaves,
            leaf_scalars,
            billboard,
            lods,
            collision,
        })
    }
}
