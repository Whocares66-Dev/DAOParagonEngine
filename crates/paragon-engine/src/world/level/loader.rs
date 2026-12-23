//! The loader of a level's spawn and its cache: each model, mesh file and chunk read once.

use crate::render::material::{
    DefaultTextures,
    static_mesh::{DaoStatic, PointLight, SceneLights, StaticInstances},
};
use crate::render::render_path::AreaLook;
use crate::render::state::Sampler;
use crate::world::level::lights::{LevelLamp, LevelProbe};
use crate::world::level::material_object::{MaterialObject, StaticKey};
use crate::world::level::mesh::build_chunk;
use crate::world::level::pictures::{Pending, put_pictures};
use crate::world::level::prepared::Prepared;
use bevy::platform::collections::{Equivalent, HashMap};
use bevy::prelude::*;
use paragon_assets::{Index, LevelLayout, Materials, Model, Node, Room};
use paragon_core::rendering::scene_object::ObjectBounds;
use paragon_formats::ascii_lowercase;
use std::borrow::Cow;
use std::sync::{Arc, OnceLock};

/// Area-lifetime render cache persisting parsed models, uploaded meshes, derived stream variants, materials,
/// and textures across area loads and runtime spawns.
#[derive(Resource, Default)]
pub(crate) struct AreaRenderCache {
    pub(super) cache: Cache,
}

impl AreaRenderCache {
    /// Drops every cached entry (called on level teardown or mod reload).
    pub(crate) fn clear(&mut self) {
        self.cache = Cache::default();
    }

    /// Drops cached material objects, materials, and per-pass counters while keeping parsed models, uploaded meshes,
    /// derived stream meshes, images, cubes, bakes, and prepared batches across graphics-detail rebinds.
    pub(super) fn clear_for_rebind(&mut self) {
        let c = &mut self.cache;
        c.material_context = None;
        c.objects.clear();
        c.standard.clear();
        c.statics.clear();
        c.terrains.clear();
        c.skies.clear();
        c.clouds.clear();
        c.vistas.clear();
        c.distortions.clear();
        c.waters.clear();
        c.flows.clear();
        c.lavas.clear();
        c.definitions.clear();
        c.pixel_shaders.clear();
        c.missing.clear();
    }
}

/// What a level's spawn reads more than once: each model, mesh chunk, material and texture once.
#[derive(Default)]
pub(super) struct Cache {
    pub(super) material_context: Option<Arc<super::live_material::MaterialContext>>,
    pub(super) models: HashMap<String, Option<Arc<DrawModel>>>,
    meshes: HashMap<String, Option<Arc<paragon_assets::Mesh>>>,
    /// The probes' reflection cubes by file, as cube images.
    pub(super) cubes: HashMap<String, Option<Handle<Image>>>,
    /// A chunk's mesh and its box in its node's space, keyed by `(mesh_file, chunk, colours)`.
    pub(super) chunks: HashMap<(String, String, bool), Option<(Handle<Mesh>, Vec3, Vec3)>>,
    pub(super) objects: HashMap<String, Option<Arc<MaterialObject>>>,
    pub(super) standard: HashMap<String, Handle<StandardMaterial>>,
    /// By material object, lightmap atlas, ambient and probe cube: the material of every part drawn so; its lightmap
    /// place, lamps and probe's irradiance are the part's own row (`StaticInstance`).
    pub(super) statics: HashMap<StaticKey, Handle<DaoStatic>>,
    pub(super) terrains: HashMap<String, Handle<crate::render::material::terrain::DaoTerrain>>,
    pub(super) skies: HashMap<String, Handle<crate::render::material::sky::DaoSky>>,
    pub(super) clouds: HashMap<String, Handle<crate::render::material::sky::DaoClouds>>,
    pub(super) vistas: HashMap<String, Handle<crate::render::material::terrain::DaoVista>>,
    pub(super) distortions: HashMap<String, Handle<crate::render::material::distortion::DaoDistortion>>,
    pub(super) waters: HashMap<String, Handle<crate::render::material::water::DaoWater>>,
    pub(super) flows: HashMap<String, Handle<crate::render::material::water::DaoFlowingWater>>,
    pub(super) lavas: HashMap<String, Handle<crate::render::material::water::DaoLava>>,
    /// A skinned chunk's mesh with its weights as Char2.vsh takes them (`Loader::two_bone`), by the mesh it is made
    /// from.
    pub(super) two_bone: HashMap<AssetId<Mesh>, Handle<Mesh>>,
    /// A mesh with its second UV set made the model-space x and y of its vertices (`Loader::gore_coordinates`), by the
    /// mesh it is made from.
    pub(super) gore_coordinates: HashMap<AssetId<Mesh>, Handle<Mesh>>,
    /// Chunks drawn without a skin, their joints taken off (`Loader::unskinned`).
    pub(super) unskinned: HashMap<AssetId<Mesh>, Handle<Mesh>>,
    pub(super) images: HashMap<(String, bool, Sampler, u32), Option<Handle<Image>>>,
    /// By an authored height map's file: the lowest and highest height of each of its cells (`Loader::pbr_height`).
    pub(super) height_ranges: HashMap<String, Arc<[Vec2]>>,
    pub(super) definitions: HashMap<String, usize>,
    /// How many material objects of the level each of the game's pixel shaders draws.
    pub(super) pixel_shaders: HashMap<String, usize>,
    pub(super) missing: Vec<String>,
    /// A face's, hair's or eye's bake (its picture as stored) by what it is baked from and its look: the figures of an
    /// area that share a head and its colours share their bakes (issue #93).
    pub(super) bakes: HashMap<String, Handle<Image>>,
    /// The creatures' files made ready on the pool ahead of their drawing ([`Loader::prepare_creatures`]).
    pub(super) prepared: Prepared,
}

/// The parsed model and the drawing data the asset shim builds from it on demand.
pub(super) struct DrawModel {
    pub(super) source: Arc<Model>,
    nodes: OnceLock<Vec<Node>>,
    bones: OnceLock<Vec<Option<usize>>>,
    owner_flags: OnceLock<u32>,
    phy_shapes: OnceLock<Vec<paragon_assets::PhysicsShape>>,
}

impl DrawModel {
    pub(super) fn new(source: Arc<Model>) -> Arc<Self> {
        Arc::new(Self {
            source,
            nodes: OnceLock::new(),
            bones: OnceLock::new(),
            owner_flags: OnceLock::new(),
            phy_shapes: OnceLock::new(),
        })
    }

    pub(super) fn from_prepared(source: Arc<Model>, nodes: Vec<Node>) -> Arc<Self> {
        Arc::new(Self {
            source,
            nodes: OnceLock::from(nodes),
            bones: OnceLock::new(),
            owner_flags: OnceLock::new(),
            phy_shapes: OnceLock::new(),
        })
    }

    pub(super) fn nodes(&self) -> &[Node] {
        self.nodes.get_or_init(|| self.source.nodes())
    }

    /// The .msh the chunk of the mesh node at `node` (its place in [`Self::nodes`]) is in: the one of the model's
    /// meshes the node names, the model's first for a node that names none (`Model::mesh_file_for`, where
    /// `VisitMeshNode` 0x0058C850 looks the chunk up). A model may name its meshes in its list alone
    /// (MMHModelMeshNameList), so the chunk is asked of the node's file and never of the model's own name. Empty for
    /// a node with no mesh or a model that names no mesh at all.
    pub(super) fn mesh_file_for(&self, node: usize) -> &str {
        self.source.mesh_file_for(node).unwrap_or_default()
    }

    /// Whether the mesh node at `node` is made hidden (MMHMeshDefaultHidden: bit 0x400 of its node's flags,
    /// `ObjectNodeMeshBlueprint::Instantiate` 0x0057D010).
    pub(super) fn default_hidden(&self, node: usize) -> bool {
        self.source.mesh_default_hidden(node)
    }

    pub(super) fn bones(&self) -> &[Option<usize>] {
        self.bones.get_or_init(|| self.source.bones())
    }

    pub(super) fn owner_prop(&self, loader: &mut Loader) -> bool {
        self.owner_flags(loader) & paragon_core::rendering::material_instance::OBJECT_PROP != 0
    }

    pub(super) fn owner_flags(&self, loader: &mut Loader) -> u32 {
        *self.owner_flags.get_or_init(|| loader.owner_flags(self.nodes()))
    }

    /// Lazily parsed `.phy` shapes for this model (used by cloth `AttachToShapes`, 0x008304F0).
    pub(super) fn phy_shapes(&self, install: &Index, model_name: &str) -> &[paragon_assets::PhysicsShape] {
        self.phy_shapes.get_or_init(|| {
            let lower = ascii_lowercase(model_name);
            let stem = lower.strip_suffix(".mmh").unwrap_or(lower.as_ref());
            install
                .read(&format!("{stem}.phy"))
                .map_or_default(|bytes| paragon_assets::physics_shapes(&bytes))
        })
    }
}

pub(super) fn room_ids(layout: Option<&LevelLayout>) -> HashMap<Cow<'_, str>, i32> {
    layout.map_or_default(|layout| {
        layout
            .rooms
            .iter()
            .map(|(id, file)| (ascii_lowercase(file), *id))
            .collect()
    })
}

pub(super) fn room_id(ids: &HashMap<Cow<'_, str>, i32>, file: &str) -> Option<i32> {
    // The install index lists room files in ASCII lower case.
    ids.get(file.strip_suffix(".rml").unwrap_or(file)).copied()
}

/// Decodes the rooms and any extra per-room data on the compute pool (or sequentially when `sync` is true).
pub(super) fn read_rooms_with<T: Send + 'static>(
    install: &Index,
    level: &str,
    sync: bool,
    extra: impl Fn(&str, &[u8], &Room) -> T + Sync,
) -> Vec<(String, Result<(Room, T), paragon_assets::Error>)> {
    let names = super::room_names(install, level);
    let read_one = |name: String| {
        let result = install.read(&name).and_then(|bytes| {
            let room = Room::parse(&bytes)?;
            let extra = extra(&name, &bytes, &room);
            Ok((room, extra))
        });
        (name, result)
    };
    if sync || names.len() <= 1 {
        return names.into_iter().map(read_one).collect();
    }
    let Some(pool) = bevy::tasks::ComputeTaskPool::try_get() else {
        return names.into_iter().map(read_one).collect();
    };
    let read_one = &read_one;
    // Scoped tasks spawned directly by this closure return in submission order.
    pool.scope(|scope| {
        for name in names {
            scope.spawn(async move { read_one(name) });
        }
    })
}

#[derive(Hash)]
struct PreparedChunkKey<'a>(&'a str, &'a str, bool);

impl Equivalent<(String, String, bool)> for PreparedChunkKey<'_> {
    fn equivalent(&self, key: &(String, String, bool)) -> bool {
        self.0 == key.0 && self.1 == key.1 && self.2 == key.2
    }
}

/// A model, mesh file or chunk's mesh as read on the main thread or made ready on the pool, its error as text.
pub(super) type Made<T> = Result<T, String>;

/// Bounded cross-load cache of parsed `.mmh` models attached to an [`Index`].
struct ModelCache(std::sync::Mutex<paragon_assets::cache::LruCache<String, Made<Arc<Model>>>>);

/// Bounded cross-load cache of parsed `.msh` meshes attached to an [`Index`].
struct MeshCache(std::sync::Mutex<paragon_assets::cache::LruCache<String, Made<Arc<paragon_assets::Mesh>>>>);

const MIN_MODEL_CACHE_BYTES: usize = 16 * 1024 * 1024;
const DEFAULT_MODEL_CACHE_BYTES: usize = 32 * 1024 * 1024;
const MAX_MODEL_CACHE_BYTES: usize = 256 * 1024 * 1024;
const MIN_MESH_CACHE_BYTES: usize = 24 * 1024 * 1024;
const DEFAULT_MESH_CACHE_BYTES: usize = 48 * 1024 * 1024;
const MAX_MESH_CACHE_BYTES: usize = 512 * 1024 * 1024;

/// A model file (`<key>.mmh`) read and parsed, backed by a RAM-scaled per-install LRU cache.
pub(super) fn read_model(install: &Index, key: &str) -> Made<Arc<Model>> {
    let cache = install.kept(|| {
        let budget = paragon_assets::cache::ram_budget(
            384,
            MIN_MODEL_CACHE_BYTES,
            DEFAULT_MODEL_CACHE_BYTES,
            MAX_MODEL_CACHE_BYTES,
        );
        ModelCache(std::sync::Mutex::new(paragon_assets::cache::LruCache::with_budget(
            usize::MAX,
            budget,
        )))
    });
    if let Some(hit) = cache.0.lock().ok().and_then(|mut c| c.get(key).cloned()) {
        return hit;
    }
    let (made, bytes) = match install.read(&format!("{key}.mmh")) {
        Ok(raw) => {
            let len = raw.len();
            (Model::parse(&raw).map(Arc::new).map_err(|e| e.to_string()), len)
        }
        Err(e) => (Err(e.to_string()), 64),
    };
    if let Ok(mut c) = cache.0.lock() {
        c.insert(key.to_owned(), made.clone(), bytes);
    }
    made
}

/// A mesh file (its key ends in `.msh`) read and parsed, backed by a RAM-scaled per-install LRU cache.
pub(super) fn read_mesh(install: &Index, key: &str) -> Made<Arc<paragon_assets::Mesh>> {
    let cache = install.kept(|| {
        let budget = paragon_assets::cache::ram_budget(
            256,
            MIN_MESH_CACHE_BYTES,
            DEFAULT_MESH_CACHE_BYTES,
            MAX_MESH_CACHE_BYTES,
        );
        MeshCache(std::sync::Mutex::new(paragon_assets::cache::LruCache::with_budget(
            usize::MAX,
            budget,
        )))
    });
    if let Some(hit) = cache.0.lock().ok().and_then(|mut c| c.get(key).cloned()) {
        return hit;
    }
    let (made, bytes) = match install.read(key) {
        Ok(raw) => {
            let len = raw.len();
            (
                paragon_assets::Mesh::parse(&raw)
                    .map(Arc::new)
                    .map_err(|e| e.to_string()),
                len,
            )
        }
        Err(e) => (Err(e.to_string()), 64),
    };
    if let Ok(mut c) = cache.0.lock() {
        c.insert(key.to_owned(), made.clone(), bytes);
    }
    made
}

/// A mesh file's chunk by its name, as a Bevy mesh with its box.
pub(super) fn build_named_chunk(file: &paragon_assets::Mesh, chunk: &str, colours: bool) -> Option<(Mesh, Vec3, Vec3)> {
    let at = (0..file.chunk_count()).find(|&c| file.chunk_name(c).eq_ignore_ascii_case(chunk))?;
    build_chunk(file, at, colours)
}

pub(super) fn gpu_lamp(lamp: &LevelLamp) -> PointLight {
    PointLight {
        position: crate::coords::to_bevy(lamp.at),
        reach: lamp.radius,
        colour: lamp.colour,
    }
}

pub(super) struct Loader<'a> {
    pub(super) install: &'a Index,
    /// The same install, for the pool's work.
    pub(super) shared: Arc<Index>,
    pub(super) definitions: &'a Materials,
    pub(super) meshes: &'a mut Assets<Mesh>,
    pub(super) standard: &'a mut Assets<StandardMaterial>,
    pub(super) statics: &'a mut Assets<DaoStatic>,
    /// The static meshes' rows ([`crate::render::material::static_mesh::StaticInstance`]), a row given to each mesh
    /// drawn so.
    pub(super) instances: &'a mut StaticInstances,
    pub(super) scene_lights: &'a mut SceneLights,
    /// GPU index of the first lamp when the loader's lamps have been registered as one scene.
    pub(super) first_scene_light: Option<u32>,
    pub(super) terrains: &'a mut Assets<crate::render::material::terrain::DaoTerrain>,
    pub(super) skies: &'a mut Assets<crate::render::material::sky::DaoSky>,
    pub(super) clouds: &'a mut Assets<crate::render::material::sky::DaoClouds>,
    pub(super) vistas: &'a mut Assets<crate::render::material::terrain::DaoVista>,
    pub(super) distortions: &'a mut Assets<crate::render::material::distortion::DaoDistortion>,
    pub(super) waters: &'a mut Assets<crate::render::material::water::DaoWater>,
    pub(super) flows: &'a mut Assets<crate::render::material::water::DaoFlowingWater>,
    pub(super) lavas: &'a mut Assets<crate::render::material::water::DaoLava>,
    pub(super) characters: &'a mut Assets<crate::render::material::character::DaoCharacter>,
    pub(super) images: &'a mut Assets<Image>,
    pub(super) picture_stats: &'a mut super::pictures::PictureStats,
    pub(super) defaults: &'a DefaultTextures,
    pub(super) hero_morphs: Option<&'a crate::creature::character::HeroMorphs>,
    /// The level's lamps, every room's, for the objects the engine gives them to.
    pub(super) lamps: Vec<LevelLamp>,
    /// The level's light probes, every room's; those never baked (all zero) left out.
    pub(super) probes: Vec<LevelProbe>,
    /// The level's sun and fog, from its layout.
    pub(super) look: AreaLook,
    pub(super) cache: &'a mut Cache,
    pub(super) pending: Vec<Pending>,
    pub(super) pending_assets: Option<&'a mut super::pending::PendingAssets>,
    /// When `true` (bulk level/area/hero spawns under a loading cover), pending pool work is handed to
    /// [`super::pending::PendingAssets`] for budgeted non-blocking streaming; when `false` (live
    /// gameplay redresses, portrait sitters, CharGen paperdoll swaps), `Drop` drains synchronously to
    /// preserve same-frame swap invariants and avoid cross-`despawn_level` handle orphans.
    pub(super) stream_async: bool,
}

/// Hands pending pool work to the world's non-blocking [`super::pending::PendingAssets`] queue when
/// bulk async streaming is enabled for this loader, or drains synchronously otherwise.
impl Drop for Loader<'_> {
    fn drop(&mut self) {
        if self.stream_async
            && !self.picture_stats.load_sync()
            && let Some(queue) = self.pending_assets.as_deref_mut()
        {
            queue.push_pictures(self.pending.drain(..));
            return;
        }
        self.finish();
    }
}

impl Loader<'_> {
    /// Waits for the pool's work and puts its pictures in the assets; a failed one leaves a black pixel and a warning.
    fn finish(&mut self) {
        let _phase = paragon_assets::profile::phase("waiting for the pool's pictures");
        for Pending {
            handles,
            cache_key,
            task,
        } in self.pending.drain(..)
        {
            put_pictures(self.images, self.picture_stats, &handles, cache_key, task.made());
        }
    }

    /// Assembles a creature's parts from `look`, automatically supplying the loaded [`HeroMorphs`].
    pub(super) fn assemble_look(
        &self,
        look: &paragon_assets::Look,
    ) -> Result<crate::creature::character::CharacterParts, String> {
        let empty = crate::creature::character::HeroMorphs::default();
        crate::creature::character::assemble_look(self.install, look, self.hero_morphs.unwrap_or(&empty))
    }

    pub(super) fn model(&mut self, name: &str) -> Option<Arc<Model>> {
        self.draw_model(name).map(|model| model.source.clone())
    }

    pub(super) fn draw_model(&mut self, name: &str) -> Option<Arc<DrawModel>> {
        let key = ascii_lowercase(name);
        let Cache {
            models,
            prepared,
            missing,
            ..
        } = &mut *self.cache;
        models
            .entry_ref(key.as_ref())
            .or_insert_with(|| {
                prepared
                    .models
                    .remove(key.as_ref())
                    .unwrap_or_else(|| read_model(self.install, &key).map(DrawModel::new))
                    .map_err(|e| missing.push(format!("{key}.mmh: {e}")))
                    .ok()
            })
            .clone()
    }

    /// A model's box as its blueprint holds it: its file's last `bbox` as the readers meet it
    /// (`ModelHierarchyReader::ReadNodeBoundingBox` 0x0058D2F0, `paragon_formats::model`), the blueprint's zeros where
    /// the file has none or fails to read.
    pub(super) fn model_box(&mut self, name: &str) -> [[f32; 4]; 2] {
        self.draw_model(name)
            .map_or([[0.0; 4]; 2], |model| model.source.bounding_box())
    }

    /// Instantiate the owner bounds and combine the material flags of the primary model and its merged parts.
    pub(super) fn object_bounds(&mut self, models: &[String]) -> Option<ObjectBounds> {
        let (first, parts) = models.split_first()?;
        let blueprint = self.model_box(first);
        let parts = parts.iter().map(|part| self.model_box(part));
        let mut bounds = ObjectBounds::instantiate(blueprint, parts);
        for model in models {
            if let Some(model) = self.draw_model(model) {
                bounds.flags |= model.owner_flags(self);
            }
        }
        Some(bounds)
    }

    /// One chunk of a mesh file as a Bevy mesh (positions, normals, tangents, both texture
    /// coordinates), with its box. Static level geometry leaves `MAIN_WORLD` off so Bevy can release
    /// CPU buffers after GPU upload.
    pub(super) fn chunk(&mut self, mesh_file: &str, chunk: &str, colours: bool) -> Option<(Handle<Mesh>, Vec3, Vec3)> {
        self.chunk_with_usage(mesh_file, chunk, colours, false)
    }

    /// Like [`Self::chunk`], but retains `MAIN_WORLD` CPU vertex data on the cached mesh so later
    /// frames (morphs, portrait sitters, redresses, `unskinned`/`two_bone`/`gore_coordinates`) can
    /// read or clone its attributes without hitting `ExtractedToRenderWorld`.
    pub(super) fn chunk_retained(
        &mut self,
        mesh_file: &str,
        chunk: &str,
        colours: bool,
    ) -> Option<(Handle<Mesh>, Vec3, Vec3)> {
        self.chunk_with_usage(mesh_file, chunk, colours, true)
    }

    fn chunk_with_usage(
        &mut self,
        mesh_file: &str,
        chunk: &str,
        colours: bool,
        keep_main_world: bool,
    ) -> Option<(Handle<Mesh>, Vec3, Vec3)> {
        use bevy::asset::RenderAssetUsages;
        use bevy::platform::collections::hash_map::EntryRef;

        let file = ascii_lowercase(mesh_file);
        let name = ascii_lowercase(chunk);
        let key = PreparedChunkKey(&file, &name, colours);
        let Cache {
            chunks,
            meshes,
            prepared,
            missing,
            ..
        } = &mut *self.cache;
        let needs_rebuild = match chunks.entry_ref(&key) {
            EntryRef::Occupied(entry) => {
                if !keep_main_world {
                    return entry.get().clone();
                }
                match entry.get() {
                    Some((handle, low, high)) => {
                        if let Some(existing) = self.meshes.get(handle)
                            && existing.try_attribute(Mesh::ATTRIBUTE_POSITION).is_ok()
                        {
                            if !existing.asset_usage.contains(RenderAssetUsages::MAIN_WORLD)
                                && let Some(mut mesh) = self.meshes.get_mut(handle)
                            {
                                mesh.asset_usage = RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD;
                            }
                            return Some((handle.clone(), *low, *high));
                        }
                        true
                    }
                    None => return None,
                }
            }
            EntryRef::Vacant(_) => false,
        };
        let resource = if file.ends_with(".msh") {
            Cow::Borrowed(file.as_ref())
        } else {
            Cow::Owned(format!("{file}.msh"))
        };
        let mesh = meshes.entry_ref(resource.as_ref()).or_insert_with(|| {
            prepared
                .meshes
                .remove(resource.as_ref())
                .unwrap_or_else(|| read_mesh(self.install, &resource))
                .map_err(|e| missing.push(format!("{resource}: {e}")))
                .ok()
        });
        let built = mesh.as_deref().and_then(|mesh| {
            let made = if needs_rebuild {
                build_named_chunk(mesh, chunk, colours)
            } else {
                match prepared.chunks.remove(&key) {
                    Some(made) => made,
                    None => build_named_chunk(mesh, chunk, colours),
                }
            };
            made.map(|(mut mesh, low, high)| {
                if keep_main_world {
                    mesh.asset_usage = RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD;
                }
                let _phase = paragon_assets::profile::phase("meshes.add");
                (self.meshes.add(mesh), low, high)
            })
        });
        if built.is_none() {
            missing.push(format!("{mesh_file}: chunk {chunk}"));
        }
        chunks.insert((key.0.to_owned(), key.1.to_owned(), colours), built.clone());
        built
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borrowed_chunk_keys_match_owned_keys_and_keep_colours_distinct() {
        let file = ascii_lowercase("Test.MSH");
        let chunk = ascii_lowercase("Chunk01");
        let mut chunks: HashMap<_, _> = [
            (("test.msh".to_owned(), "chunk01".to_owned(), false), 2),
            (("test.msh".to_owned(), "chunk01".to_owned(), true), 3),
        ]
        .into_iter()
        .collect();
        assert_eq!(chunks.get(&PreparedChunkKey(&file, &chunk, false)), Some(&2));
        assert_eq!(chunks.remove(&PreparedChunkKey(&file, &chunk, true)), Some(3));
        assert_eq!(chunks.remove(&PreparedChunkKey(&file, &chunk, false)), Some(2));
    }
}
