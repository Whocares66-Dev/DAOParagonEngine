//! What levels, placeables, and creatures about to be drawn read and build from the install ahead, on the pool.

use crate::world::level::loader::{DrawModel, Loader, Made, build_named_chunk, read_mesh, read_model};
use crate::world::level::material_object::{object_key, resolve_material_object};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use paragon_assets::{Index, Materials};
use std::sync::Arc;

/// Which `colours` variants a batch-prepared model's chunks need.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(super) struct ModelChunkFlags {
    /// Built with `colours = false` (placeables, sky dome, `spawn_model_tree`).
    pub(super) plain: bool,
    /// Built with `colours = material.is_water()` (room placements in `layout/rooms.rs`).
    pub(super) room_water: bool,
}

impl ModelChunkFlags {
    pub(super) const PLAIN: Self = Self {
        plain: true,
        room_water: false,
    };

    pub(super) const ROOM: Self = Self {
        plain: false,
        room_water: true,
    };

    fn merge(&mut self, other: Self) {
        self.plain |= other.plain;
        self.room_water |= other.room_water;
    }
}

/// A unit of pool work, or its result already evaluated when `PARAGON_LOAD_SYNC` is set.
enum PendingWork<T> {
    Pool(std::sync::Mutex<crate::world::pool::Waiting<T>>),
    Done(T),
}

impl<T: Send + 'static> PendingWork<T> {
    fn start(sync: bool, work: impl FnOnce() -> T + Send + 'static) -> Self {
        if sync {
            Self::Done(work())
        } else {
            Self::Pool(std::sync::Mutex::new(crate::world::pool::spawn(move || {
                paragon_assets::profile::on_pool(work)
            })))
        }
    }

    fn wait(self) -> Option<T> {
        match self {
            Self::Pool(waiting) => waiting.into_inner().ok().and_then(crate::world::pool::Waiting::wait),
            Self::Done(made) => Some(made),
        }
    }
}

type CreatureKey = (String, Option<paragon_assets::Look>);
type CreatureParts = Option<Result<crate::creature::character::CharacterParts, String>>;

/// What the rooms, placeables, and creatures about to be drawn read and build from the install that is theirs alone
/// and needs no world (issue #93): templates assembled, models and mesh files parsed, Bevy mesh chunks built, and
/// `.mao` material objects warmed, on the pool, so that the main thread only spawns. Each is taken where the drawing
/// would have read or built it, under the same caches, so the drawing, its assets' order and what it logs are as they
/// were.
#[derive(Default)]
pub(super) struct Prepared {
    /// Pending deduplicated creature batches (assembled parts + shared model/mesh/chunk batch) on the pool.
    creature_batches: Vec<PendingWork<PreparedCreaturesBatch>>,
    /// Assembled creature parts from completed batches, keyed by `(file, look)`.
    parts: HashMap<CreatureKey, CreatureParts>,
    /// Creature keys already queued or materialized in `parts`, preventing duplicate assembly work.
    asked_creatures: HashSet<CreatureKey>,
    /// Asynchronous model batches (e.g. area placeables prepared in parallel with creatures).
    batches: Vec<PendingWork<PreparedBatch>>,
    /// By the keys of [`Cache::models`] and [`Cache::meshes`], and of [`Cache::chunks`] with whether it takes colours.
    pub(super) models: HashMap<String, Made<Arc<DrawModel>>>,
    pub(super) meshes: HashMap<String, Made<Arc<paragon_assets::Mesh>>>,
    pub(super) chunks: HashMap<(String, String, bool), Option<(Mesh, Vec3, Vec3)>>,
}

impl Prepared {
    pub(super) fn ingest_batch(&mut self, batch: PreparedBatch) {
        for (key, model) in batch.models {
            self.models.entry(key).or_insert(model);
        }
        for (key, mesh) in batch.meshes {
            self.meshes.entry(key).or_insert(mesh);
        }
        for (key, chunk) in batch.chunks {
            self.chunks.entry(key).or_insert(chunk);
        }
    }

    pub(super) fn ingest_creatures_batch(&mut self, done: PreparedCreaturesBatch) {
        self.ingest_batch(done.batch);
        for (key, parts) in done.parts {
            self.asked_creatures.insert(key.clone());
            self.parts.insert(key, parts);
        }
    }
}

/// Models, meshes, and chunks built in a deduplicated batch on `ComputeTaskPool`.
#[derive(Default)]
pub(crate) struct PreparedBatch {
    pub(super) models: Vec<(String, Made<Arc<DrawModel>>)>,
    pub(super) meshes: Vec<(String, Made<Arc<paragon_assets::Mesh>>)>,
    pub(super) chunks: Vec<((String, String, bool), Option<(Mesh, Vec3, Vec3)>)>,
}

/// Deduplicated result of preparing a batch of creatures: each creature's assembled parts plus one shared model batch.
#[derive(Default)]
pub(crate) struct PreparedCreaturesBatch {
    parts: Vec<(CreatureKey, CreatureParts)>,
    batch: PreparedBatch,
}

/// Pure off-thread creature batch preparation for `BackgroundPrep` (no ECS/World access).
pub(super) fn prepare_creatures_batch(
    install: &Index,
    definitions: Option<&Materials>,
    creatures: impl IntoIterator<Item = CreatureKey>,
    sync: bool,
) -> PreparedCreaturesBatch {
    let mut seen: HashSet<CreatureKey> = HashSet::default();
    let mut unique = Vec::new();
    for key in creatures {
        if seen.insert(key.clone()) {
            unique.push(key);
        }
    }
    if unique.is_empty() {
        return PreparedCreaturesBatch::default();
    }
    // The area list contains placed creatures only. The hero is drawn separately after the swap.
    assemble_unique_creatures(
        install,
        definitions,
        &crate::creature::character::HeroMorphs::default(),
        unique,
        sync,
    )
}

fn assemble_unique_creatures(
    install: &Index,
    definitions: Option<&Materials>,
    morphs: &crate::creature::character::HeroMorphs,
    unique: Vec<CreatureKey>,
    sync: bool,
) -> PreparedCreaturesBatch {
    let assembled = map_batch(unique, sync, |(file, look)| {
        let (parts, names) = assemble_creature_models(install, &file, look.as_ref(), morphs);
        ((file, look), parts, names)
    });
    let mut parts = Vec::with_capacity(assembled.len());
    let mut model_requests = Vec::new();
    for (key, creature_parts, names) in assembled {
        parts.push((key, creature_parts));
        for name in names {
            model_requests.push((name, ModelChunkFlags::PLAIN));
        }
    }
    let batch = prepare_model_batch(install, definitions, model_requests, sync);
    PreparedCreaturesBatch { parts, batch }
}

fn msh_key(mesh_file: &str) -> String {
    let mut key = mesh_file.to_ascii_lowercase();
    if !key.ends_with(".msh") {
        key.push_str(".msh");
    }
    key
}

fn map_batch<I, T>(items: Vec<I>, sync: bool, work: impl Fn(I) -> T + Sync) -> Vec<T>
where
    I: Send,
    T: Send + 'static,
{
    if sync || items.len() <= 1 {
        return items.into_iter().map(work).collect();
    }
    let Some(pool) = bevy::tasks::ComputeTaskPool::try_get() else {
        return items.into_iter().map(work).collect();
    };
    let work = &work;
    pool.scope(|scope| {
        for item in items {
            scope.spawn(async move { work(item) });
        }
    })
}

/// Deduplicate model preparation requests by lower-case key, merging chunk colour flags and dropping empty names.
fn deduplicate_model_requests(
    requests: impl IntoIterator<Item = (String, ModelChunkFlags)>,
) -> Vec<(String, ModelChunkFlags)> {
    let mut unique: Vec<(String, ModelChunkFlags)> = Vec::new();
    let mut index_by_key: HashMap<String, usize> = HashMap::default();
    for (name, flags) in requests {
        if name.is_empty() {
            continue;
        }
        let key = name.to_ascii_lowercase();
        if let Some(&idx) = index_by_key.get(&key) {
            unique[idx].1.merge(flags);
        } else {
            index_by_key.insert(key.clone(), unique.len());
            unique.push((key, flags));
        }
    }
    unique
}

/// Batch-prepare unique models on `ComputeTaskPool` (or sequentially when `sync` is true):
/// 1. Parse each unique `.mmh` and extract its node list into `DrawModel`.
/// 2. Parse each unique referenced `.msh` AND (when `definitions` is provided) warm each unique referenced `.mao`
///    `MaterialObject` in parallel.
/// 3. Build each unique `(mesh_file, chunk, colours)` Bevy `Mesh` chunk in parallel.
pub(super) fn prepare_model_batch(
    install: &Index,
    definitions: Option<&Materials>,
    requests: impl IntoIterator<Item = (String, ModelChunkFlags)>,
    sync: bool,
) -> PreparedBatch {
    enum Stage2Work {
        Mesh(String),
        Material(String),
    }
    enum Stage2Done {
        Mesh(String, Made<Arc<paragon_assets::Mesh>>),
        Material(String, bool),
    }

    let unique_models = deduplicate_model_requests(requests);
    if unique_models.is_empty() {
        return PreparedBatch::default();
    }

    // Stage 1: parse unique `.mmh` files and their node lists in parallel.
    let stage1 = map_batch(unique_models, sync, |(key, flags)| {
        let made = read_model(install, &key).map(|source| {
            let nodes = source.nodes();
            DrawModel::from_prepared(source, nodes)
        });
        (key, flags, made)
    });

    // Collect unique `.msh` files and `.mao` material keys across all parsed models.
    let mut seen_meshes = HashSet::new();
    let mut seen_maos = HashSet::new();
    let mut stage2_work = Vec::new();
    for (_, _, made) in &stage1 {
        let Ok(model) = made else { continue };
        for (index, node) in model.nodes().iter().enumerate() {
            if let Some(m) = &node.mesh {
                // Each mesh node's own file: a model of several meshes may name them in its list alone.
                let mesh_file = model.mesh_file_for(index);
                if !mesh_file.is_empty() {
                    let mesh_key = msh_key(mesh_file);
                    if seen_meshes.insert(mesh_key.clone()) {
                        stage2_work.push(Stage2Work::Mesh(mesh_key));
                    }
                }
                if definitions.is_some() {
                    let mao = object_key(&m.material);
                    if !mao.is_empty() && seen_maos.insert(mao.clone()) {
                        stage2_work.push(Stage2Work::Material(mao));
                    }
                }
            } else if node.kind == paragon_assets::NodeKind::Cloth
                && definitions.is_some()
                && let Some(cloth) = model.source.cloth(index)
            {
                let mao = object_key(&cloth.material);
                if !mao.is_empty() && seen_maos.insert(mao.clone()) {
                    stage2_work.push(Stage2Work::Material(mao));
                }
            }
        }
    }

    // Stage 2: read unique `.msh` files and resolve/warm unique `.mao` material objects in parallel.
    let stage2 = map_batch(stage2_work, sync, |work| match work {
        Stage2Work::Mesh(key) => {
            let made = read_mesh(install, &key);
            Stage2Done::Mesh(key, made)
        }
        Stage2Work::Material(key) => {
            let is_water = definitions
                .and_then(|defs| resolve_material_object(install, defs, &key))
                .is_some_and(|o| o.is_water());
            Stage2Done::Material(key, is_water)
        }
    });

    let mut mesh_map: HashMap<String, Made<Arc<paragon_assets::Mesh>>> = HashMap::default();
    let mut water_maos: HashSet<String> = HashSet::new();
    for done in stage2 {
        match done {
            Stage2Done::Mesh(key, made) => {
                mesh_map.insert(key, made);
            }
            Stage2Done::Material(key, is_water) => {
                if is_water {
                    water_maos.insert(key);
                }
            }
        }
    }

    // Stage 3: deduplicate and build Bevy `Mesh` chunks in parallel.
    let mut seen_chunks = HashSet::new();
    let mut chunk_jobs = Vec::new();
    for (_, flags, made) in &stage1 {
        let Ok(model) = made else { continue };
        for (index, node) in model.nodes().iter().enumerate() {
            let Some(m) = &node.mesh else { continue };
            let mesh_file = model.mesh_file_for(index);
            let Some(Ok(mesh)) = mesh_map.get(&msh_key(mesh_file)) else {
                continue;
            };
            let file_lower = mesh_file.to_ascii_lowercase();
            let chunk_lower = m.chunk.to_ascii_lowercase();
            if flags.plain {
                let chunk_key = (file_lower.clone(), chunk_lower.clone(), false);
                if seen_chunks.insert(chunk_key.clone()) {
                    chunk_jobs.push((chunk_key, Arc::clone(mesh), m.chunk.clone()));
                }
            }
            if flags.room_water {
                let colours = water_maos.contains(&object_key(&m.material));
                let chunk_key = (file_lower, chunk_lower, colours);
                if seen_chunks.insert(chunk_key.clone()) {
                    chunk_jobs.push((chunk_key, Arc::clone(mesh), m.chunk.clone()));
                }
            }
        }
    }

    let chunks = map_batch(chunk_jobs, sync, |(chunk_key, mesh, chunk_name)| {
        let built = build_named_chunk(&mesh, &chunk_name, chunk_key.2);
        (chunk_key, built)
    });

    PreparedBatch {
        models: stage1.into_iter().map(|(key, _, made)| (key, made)).collect(),
        meshes: mesh_map.into_iter().collect(),
        chunks,
    }
}

/// Resolves a creature's assembled parts and all model + LOD names it will spawn (`skeleton`, `pieces`, `head`,
/// `weapons`, and LOD 2/3 files).
fn assemble_creature_models(
    install: &Index,
    file: &str,
    look: Option<&paragon_assets::Look>,
    morphs: &crate::creature::character::HeroMorphs,
) -> (CreatureParts, Vec<String>) {
    let parts = match look {
        Some(look) => Some(crate::creature::character::assemble_look(install, look, morphs)),
        None => crate::creature::character::has_template(install, file)
            .then(|| crate::creature::character::assemble(install, file)),
    };
    let mut names: Vec<String> = match &parts {
        Some(Ok(p)) => p
            .skeleton
            .iter()
            .chain(&p.pieces)
            .chain(p.head.iter().flat_map(|h| h.parts.iter().filter(|n| !n.is_empty())))
            .chain(p.weapons.iter().map(|w| &w.model))
            .cloned()
            .collect(),
        _ => vec![file.to_owned()],
    };
    let no_undrawn = paragon_core::rendering::model_node::LodUndrawn::default();
    let undrawn = match &parts {
        Some(Ok(p)) => &p.lod_undrawn,
        _ => &no_undrawn,
    };
    for index in 0..names.len() {
        for lod in [2, 3] {
            let extra = crate::creature::character::lod_file(install, undrawn, &names[index], lod);
            names.extend(extra);
        }
    }
    (parts, names)
}

impl Loader<'_> {
    /// Batch-prepare models, their meshes, Bevy mesh chunks, and `.mao` material objects on `ComputeTaskPool`
    /// (or sequentially when `sync` is true) and store them in [`Cache::prepared`].
    pub(super) fn prepare_models(&mut self, sync: bool, models: impl IntoIterator<Item = (String, ModelChunkFlags)>) {
        let batch = prepare_model_batch(self.install, Some(self.definitions), models, sync);
        self.cache.prepared.ingest_batch(batch);
    }

    /// Start preparing a deduplicated batch of models (e.g. area placeables) asynchronously on the load pool so it
    /// overlaps with creature preparation and rules setup; call [`Self::wait_prepared_models`] before drawing them.
    pub(super) fn prepare_models_async(
        &mut self,
        definitions: &Arc<Materials>,
        sync: bool,
        models: impl IntoIterator<Item = (String, ModelChunkFlags)>,
    ) {
        let requests = deduplicate_model_requests(models);
        if requests.is_empty() {
            return;
        }
        let install = self.shared.clone();
        let definitions = Arc::clone(definitions);
        let work = PendingWork::start(sync, move || {
            let _phase = paragon_assets::profile::phase("prepare models (pool)");
            prepare_model_batch(&install, Some(&definitions), requests, sync)
        });
        self.cache.prepared.batches.push(work);
    }

    /// Wait for any pending [`Self::prepare_models_async`] batches and move their results into [`Cache::prepared`].
    pub(super) fn wait_prepared_models(&mut self) {
        if self.cache.prepared.batches.is_empty() {
            return;
        }
        let _phase = paragon_assets::profile::phase("waiting for prepared models");
        let batches = std::mem::take(&mut self.cache.prepared.batches);
        for waiting in batches {
            if let Some(batch) = waiting.wait() {
                self.cache.prepared.ingest_batch(batch);
            }
        }
    }

    /// The creatures about to be drawn (each its template or model and its looks, as `spawn_creature` is given them)
    /// made ready on the pool in one deduplicated batch across all creatures not asked for already.
    pub(super) fn prepare_creatures(&mut self, creatures: impl IntoIterator<Item = CreatureKey>) {
        self.prepare_creatures_with(None, false, creatures);
    }

    /// [`Self::prepare_creatures`], also pre-warming `.mao` material objects when `definitions` is supplied and
    /// respecting `PARAGON_LOAD_SYNC` when `sync` is true. Resolves parts/model names in parallel per unique
    /// `(file, look)`, unions all model+LOD names, and builds shared geometry once via [`prepare_model_batch`].
    pub(super) fn prepare_creatures_with(
        &mut self,
        definitions: Option<&Arc<Materials>>,
        sync: bool,
        creatures: impl IntoIterator<Item = CreatureKey>,
    ) {
        let mut unique = Vec::new();
        for key in creatures {
            if self.cache.prepared.asked_creatures.insert(key.clone()) {
                unique.push(key);
            }
        }
        if unique.is_empty() {
            return;
        }
        let install = self.shared.clone();
        let definitions = definitions.cloned();
        let morphs = self.hero_morphs.cloned().unwrap_or_default();
        let work = PendingWork::start(sync, move || {
            let _phase = paragon_assets::profile::phase("prepare creatures (pool)");
            assemble_unique_creatures(&install, definitions.as_deref(), &morphs, unique, sync)
        });
        self.cache.prepared.creature_batches.push(work);
    }

    /// A creature's parts as [`Self::prepare_creatures`] made them, waited for, its files put where the drawing takes
    /// them; none where it was not asked for (or its work failed): the drawing assembles it itself.
    pub(super) fn prepared_parts(&mut self, file: &str, look: Option<&paragon_assets::Look>) -> Option<CreatureParts> {
        let prepared = &mut self.cache.prepared;
        if !prepared.creature_batches.is_empty() {
            let _phase = paragon_assets::profile::phase("waiting for prepared creatures");
            for waiting in std::mem::take(&mut prepared.creature_batches) {
                if let Some(done) = waiting.wait() {
                    prepared.ingest_batch(done.batch);
                    for (key, parts) in done.parts {
                        prepared.parts.insert(key, parts);
                    }
                }
            }
        }
        let key = (file.to_owned(), look.cloned());
        prepared.asked_creatures.remove(&key);
        prepared.parts.remove(&key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::tasks::{ComputeTaskPool, TaskPool};

    #[test]
    fn deduplicate_model_requests_merges_flags_case_insensitively_and_skips_empty() {
        let unique = deduplicate_model_requests([
            (String::new(), ModelChunkFlags::ROOM),
            ("Sky_Dome".into(), ModelChunkFlags::PLAIN),
            ("PR_Wall_01".into(), ModelChunkFlags::ROOM),
            ("sky_dome".into(), ModelChunkFlags::ROOM),
            ("pr_wall_01".into(), ModelChunkFlags::ROOM),
        ]);
        assert_eq!(
            unique,
            vec![
                (
                    "sky_dome".into(),
                    ModelChunkFlags {
                        plain: true,
                        room_water: true,
                    },
                ),
                ("pr_wall_01".into(), ModelChunkFlags::ROOM),
            ]
        );
    }

    #[test]
    fn creature_batches_preserve_first_keys_and_lod_order_across_loaders() {
        use crate::render::material::DefaultTextures;
        use crate::world::level::drawing::DrawAssets;
        use crate::world::level::material_object::resolve_material_object_tests::loader_world;
        use bevy::ecs::system::SystemState;

        let Some(install) = crate::test_support::install() else {
            return;
        };
        let definitions = Arc::new(Materials::open(&crate::test_support::game().unwrap()).unwrap());
        let mut world = loader_world(install.clone(), definitions.clone());
        let mut state = SystemState::<(DrawAssets, Res<DefaultTextures>)>::new(&mut world);
        let (mut assets, defaults) = state.get_mut(&mut world).unwrap();
        let mut loader = assets.scene_loader(&install, &definitions, &defaults, default());
        let base = install
            .names()
            .filter_map(|file| file.strip_suffix("_0.mmh").map(str::to_owned))
            .find(|stem| install.has(&format!("{stem}_2.mmh")) && install.has(&format!("{stem}_3.mmh")))
            .unwrap();
        let first = (format!("{base}_0"), None);
        let second = ("other_model_0".to_owned(), None);
        let keys = [first.clone(), second.clone(), first.clone()];
        let background = prepare_creatures_batch(&install, None, keys.clone(), false);
        loader.prepare_creatures_with(None, true, keys.clone());
        loader.prepare_creatures_with(None, true, keys);
        assert_eq!(loader.cache.prepared.creature_batches.len(), 1);
        let PendingWork::Done(runtime) = &loader.cache.prepared.creature_batches[0] else {
            panic!("synchronous batch")
        };
        for batch in [&background, runtime] {
            assert_eq!(
                batch.parts.iter().map(|(key, _)| key).collect::<Vec<_>>(),
                [&first, &second]
            );
            assert_eq!(
                batch.batch.models.iter().map(|(name, _)| name).collect::<Vec<_>>(),
                [&first.0, &format!("{base}_2"), &format!("{base}_3"), &second.0]
            );
        }
        assert!(loader.prepared_parts(&first.0, None).is_some());
        assert!(!loader.cache.prepared.asked_creatures.contains(&first));
        assert!(loader.cache.prepared.asked_creatures.contains(&second));
    }

    /// A model whose meshes are named in its list alone (MMHModelMeshNameList, as the area reticle `fxg_aoe_p`'s are)
    /// shall have the file of each of its mesh nodes read, and chunks built from them.
    #[test]
    fn a_model_of_several_meshes_prepares_each_mesh_nodes_own_file() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let Ok(model) = read_model(&install, "fxg_aoe_p") else {
            return;
        };
        let requests = [("fxg_aoe_p".to_owned(), ModelChunkFlags::PLAIN)];
        let mut prepared = Prepared::default();
        prepared.ingest_batch(prepare_model_batch(&install, None, requests, true));
        let nodes = model.nodes();
        let files: Vec<&str> = (0..nodes.len())
            .filter_map(|index| model.mesh_file_for(index))
            .collect();
        assert!(!files.is_empty(), "the reticle has mesh nodes");
        for file in files {
            assert!(prepared.meshes.contains_key(&msh_key(file)), "{file}");
        }
        assert!(prepared.chunks.values().any(Option::is_some));
    }

    #[test]
    fn batch_preparation_populates_models_meshes_chunks_and_deduplicates_work() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let Some(game) = crate::test_support::game() else {
            return;
        };
        let definitions = Materials::open(&game).expect("materials.erf");
        ComputeTaskPool::get_or_init(TaskPool::new);

        let sample_models: Vec<String> = install
            .names()
            .filter(|name| name.ends_with(".mmh"))
            .filter_map(|name| {
                let stem = name.strip_suffix(".mmh")?;
                let model = read_model(&install, stem).ok()?;
                let has_mesh = !model.mesh_files().is_empty() && model.nodes().iter().any(|n| n.mesh.is_some());
                has_mesh.then(|| stem.to_owned())
            })
            .take(4)
            .collect();
        assert!(!sample_models.is_empty(), "expected at least one mesh-bearing .mmh");

        // Pass duplicates with mixed case to confirm deduplication and sync/parallel parity.
        let mut requests = Vec::new();
        for name in &sample_models {
            requests.push((name.clone(), ModelChunkFlags::ROOM));
            requests.push((name.to_ascii_uppercase(), ModelChunkFlags::ROOM));
        }
        requests.push(("nonexistent_model_for_test".into(), ModelChunkFlags::PLAIN));

        let parallel = prepare_model_batch(&install, Some(&definitions), requests.clone(), false);
        let sequential = prepare_model_batch(&install, Some(&definitions), requests, true);

        assert_eq!(parallel.models.len(), sample_models.len() + 1);
        assert_eq!(sequential.models.len(), parallel.models.len());
        assert_eq!(parallel.meshes.len(), sequential.meshes.len());
        assert_eq!(parallel.chunks.len(), sequential.chunks.len());
        assert!(!parallel.meshes.is_empty());
        assert!(!parallel.chunks.is_empty());

        let mut prepared = Prepared::default();
        prepared.ingest_batch(parallel);
        for name in &sample_models {
            let model = prepared
                .models
                .get(name)
                .and_then(|made| made.as_ref().ok())
                .expect("prepared model present");
            assert!(!model.nodes().is_empty());
            for (index, node) in model.nodes().iter().enumerate() {
                if node.mesh.is_some() {
                    assert!(prepared.meshes.contains_key(&msh_key(model.mesh_file_for(index))));
                }
            }
        }
        assert!(
            prepared
                .models
                .get("nonexistent_model_for_test")
                .is_some_and(Result::is_err)
        );
    }
}
