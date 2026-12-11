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
    Pool(crate::world::pool::Waiting<T>),
    Done(T),
}

impl<T: Send + 'static> PendingWork<T> {
    fn start(sync: bool, work: impl FnOnce() -> T + Send + 'static) -> Self {
        if sync {
            Self::Done(work())
        } else {
            Self::Pool(crate::world::pool::spawn(move || {
                paragon_assets::profile::on_pool(work)
            }))
        }
    }

    fn wait(self) -> Option<T> {
        match self {
            Self::Pool(waiting) => waiting.wait(),
            Self::Done(made) => Some(made),
        }
    }
}

/// What the rooms, placeables, and creatures about to be drawn read and build from the install that is theirs alone
/// and needs no world (issue #93): templates assembled, models and mesh files parsed, Bevy mesh chunks built, and
/// `.mao` material objects warmed, on the pool, so that the main thread only spawns. Each is taken where the drawing
/// would have read or built it, under the same caches, so the drawing, its assets' order and what it logs are as they
/// were.
#[derive(Default)]
pub(super) struct Prepared {
    /// Each creature asked for: its template or model, its looks, and the pool's work on it.
    asked: HashMap<(String, Option<paragon_assets::Look>), PendingWork<PreparedCreature>>,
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
}

/// Models, meshes, and chunks built in a deduplicated batch on `ComputeTaskPool`.
#[derive(Default)]
pub(super) struct PreparedBatch {
    pub(super) models: Vec<(String, Made<Arc<DrawModel>>)>,
    pub(super) meshes: Vec<(String, Made<Arc<paragon_assets::Mesh>>)>,
    pub(super) chunks: Vec<((String, String, bool), Option<(Mesh, Vec3, Vec3)>)>,
}

/// One creature's part of [`Prepared`].
struct PreparedCreature {
    /// What `spawn_creature` assembles it from: none for a model drawn alone.
    parts: Option<Result<crate::creature::character::CharacterParts, String>>,
    batch: PreparedBatch,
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
/// 2. Parse each unique referenced `.msh` AND warm each unique referenced `.mao` `MaterialObject` in parallel.
/// 3. Build each unique `(mesh_file, chunk, colours)` Bevy `Mesh` chunk in parallel.
pub(super) fn prepare_model_batch(
    install: &Index,
    definitions: &Materials,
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
        let mut has_mesh = false;
        for (index, node) in model.nodes().iter().enumerate() {
            if let Some(m) = &node.mesh {
                has_mesh = true;
                let mao = object_key(&m.material);
                if !mao.is_empty() && seen_maos.insert(mao.clone()) {
                    stage2_work.push(Stage2Work::Material(mao));
                }
            } else if node.kind == "nclt"
                && let Some(cloth) = model.source.cloth(index)
            {
                let mao = object_key(&cloth.material);
                if !mao.is_empty() && seen_maos.insert(mao.clone()) {
                    stage2_work.push(Stage2Work::Material(mao));
                }
            }
        }
        if has_mesh && !model.mesh_file.is_empty() {
            let mesh_key = msh_key(&model.mesh_file);
            if seen_meshes.insert(mesh_key.clone()) {
                stage2_work.push(Stage2Work::Mesh(mesh_key));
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
            let is_water = resolve_material_object(install, definitions, &key).is_some_and(|o| o.is_water());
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
        if model.mesh_file.is_empty() {
            continue;
        }
        let mesh_key = msh_key(&model.mesh_file);
        let Some(Ok(mesh)) = mesh_map.get(&mesh_key) else {
            continue;
        };
        let file_lower = model.mesh_file.to_ascii_lowercase();
        for node in model.nodes() {
            let Some(m) = &node.mesh else { continue };
            let chunk_lower = m.chunk.to_ascii_lowercase();
            if flags.plain {
                let chunk_key = (file_lower.clone(), chunk_lower.clone(), false);
                if seen_chunks.insert(chunk_key.clone()) {
                    chunk_jobs.push((chunk_key, Arc::clone(mesh), m.chunk.clone()));
                }
            }
            if flags.room_water {
                let colours = water_maos.contains(&object_key(&m.material));
                let chunk_key = (file_lower.clone(), chunk_lower, colours);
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

/// What `spawn_creature` reads and builds for a creature (`file` its template or model, `look` its looks): its parts as
/// it assembles them, and the models it spawns (each part, its levels of detail and its weapons) with their mesh files,
/// chunks, and warmed `.mao` material objects. The levels of detail are made whether or not the drawing takes them
/// (`lod_drawable` asks the materials).
fn prepare_creature(
    install: &Index,
    definitions: Option<&Materials>,
    file: &str,
    look: Option<&paragon_assets::Look>,
    morphs: Option<&crate::creature::character::HeroMorphs>,
) -> PreparedCreature {
    let _phase = paragon_assets::profile::phase("prepare creature");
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
    for at0 in names.clone() {
        for lod in [2, 3] {
            names.extend(crate::creature::character::lod_file(install, undrawn, &at0, lod));
        }
    }
    let mut batch = PreparedBatch::default();
    let mut seen_models = HashSet::new();
    let mut meshes: HashMap<String, Made<Arc<paragon_assets::Mesh>>> = HashMap::default();
    let mut chunks = HashSet::new();
    let mut warmed_materials = HashSet::new();
    for name in names {
        if name.is_empty() {
            continue;
        }
        let key = name.to_ascii_lowercase();
        if !seen_models.insert(key.clone()) {
            continue;
        }
        let model = read_model(install, &key);
        match model {
            Ok(source) => {
                let nodes = source.nodes();
                let mut has_mesh = false;
                for (index, node) in nodes.iter().enumerate() {
                    if let Some(m) = &node.mesh {
                        has_mesh = true;
                        if let Some(definitions) = definitions {
                            let mao = object_key(&m.material);
                            if !mao.is_empty() && warmed_materials.insert(mao.clone()) {
                                resolve_material_object(install, definitions, &mao);
                            }
                        }
                    } else if node.kind == "nclt"
                        && let Some(definitions) = definitions
                        && let Some(cloth) = source.cloth(index)
                    {
                        let mao = object_key(&cloth.material);
                        if !mao.is_empty() && warmed_materials.insert(mao.clone()) {
                            resolve_material_object(install, definitions, &mao);
                        }
                    }
                }
                let file_name = source.mesh_file();
                if has_mesh && !file_name.is_empty() {
                    let mesh_key = msh_key(&file_name);
                    let mesh = meshes
                        .entry(mesh_key.clone())
                        .or_insert_with(|| read_mesh(install, &mesh_key));
                    if let Ok(mesh) = mesh {
                        let file_lower = file_name.to_ascii_lowercase();
                        for node in &nodes {
                            let Some(m) = &node.mesh else { continue };
                            let chunk_key = (file_lower.clone(), m.chunk.to_ascii_lowercase(), false);
                            if chunks.insert(chunk_key.clone()) {
                                batch.chunks.push((chunk_key, build_named_chunk(mesh, &m.chunk, false)));
                            }
                        }
                    }
                }
                batch.models.push((key, Ok(DrawModel::from_prepared(source, nodes))));
            }
            Err(e) => batch.models.push((key, Err(e))),
        }
    }
    batch.meshes = meshes.into_iter().collect();
    PreparedCreature { parts, batch }
}

impl Loader<'_> {
    /// Batch-prepare models, their meshes, Bevy mesh chunks, and `.mao` material objects on `ComputeTaskPool`
    /// (or sequentially when `sync` is true) and store them in [`Cache::prepared`].
    pub(super) fn prepare_models(&mut self, sync: bool, models: impl IntoIterator<Item = (String, ModelChunkFlags)>) {
        let batch = prepare_model_batch(self.install, self.definitions, models, sync);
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
            prepare_model_batch(&install, &definitions, requests, sync)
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
    /// made ready on the pool, one piece of work a creature not asked for already.
    pub(super) fn prepare_creatures(
        &mut self,
        creatures: impl IntoIterator<Item = (String, Option<paragon_assets::Look>)>,
    ) {
        self.prepare_creatures_with(None, false, creatures);
    }

    /// [`Self::prepare_creatures`], also pre-warming `.mao` material objects when `definitions` is supplied and
    /// respecting `PARAGON_LOAD_SYNC` when `sync` is true.
    pub(super) fn prepare_creatures_with(
        &mut self,
        definitions: Option<&Arc<Materials>>,
        sync: bool,
        creatures: impl IntoIterator<Item = (String, Option<paragon_assets::Look>)>,
    ) {
        for (file, look) in creatures {
            let key = (file, look);
            if self.cache.prepared.asked.contains_key(&key) {
                continue;
            }
            let (install, definitions, f, l, morphs) = (
                self.shared.clone(),
                definitions.cloned(),
                key.0.clone(),
                key.1.clone(),
                self.hero_morphs.cloned(),
            );
            let waiting = PendingWork::start(sync, move || {
                prepare_creature(&install, definitions.as_deref(), &f, l.as_ref(), morphs.as_ref())
            });
            self.cache.prepared.asked.insert(key, waiting);
        }
    }

    /// A creature's parts as [`Self::prepare_creatures`] made them, waited for, its files put where the drawing takes
    /// them; none where it was not asked for (or its work failed): the drawing assembles it itself.
    pub(super) fn prepared_parts(
        &mut self,
        file: &str,
        look: Option<&paragon_assets::Look>,
    ) -> Option<Option<Result<crate::creature::character::CharacterParts, String>>> {
        let prepared = &mut self.cache.prepared;
        let waiting = prepared.asked.remove(&(file.to_owned(), look.cloned()))?;
        let made = {
            let _phase = paragon_assets::profile::phase("waiting for the prepared creature");
            waiting.wait()?
        };
        prepared.ingest_batch(made.batch);
        Some(made.parts)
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
                let has_mesh = !model.mesh_file().is_empty() && model.nodes().iter().any(|n| n.mesh.is_some());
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

        let parallel = prepare_model_batch(&install, &definitions, requests.clone(), false);
        let sequential = prepare_model_batch(&install, &definitions, requests, true);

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
            let mesh_key = msh_key(&model.mesh_file);
            assert!(prepared.meshes.contains_key(&mesh_key));
        }
        assert!(
            prepared
                .models
                .get("nonexistent_model_for_test")
                .is_some_and(Result::is_err)
        );
    }
}
