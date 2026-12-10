//! The loader of a level's spawn and its cache: each model, mesh file and chunk read once.

use crate::render::material::{
    DefaultTextures,
    static_mesh::{DaoStatic, PointLight, SceneLights, StaticInstances},
};
use crate::render::render_path::AreaLook;
use crate::render::state::Sampler;
use crate::vector::ToCore;
use crate::world::level::drawing::StaticLevelLamps;
use crate::world::level::lights::{LevelLamp, LevelProbe};
use crate::world::level::material_object::{MaterialObject, StaticKey};
use crate::world::level::mesh::build_chunk;
use crate::world::level::pictures::{Pending, put_pictures};
use crate::world::level::prepared::Prepared;
use bevy::platform::collections::{Equivalent, HashMap};
use bevy::prelude::*;
use paragon_assets::{Index, LevelLayout, Materials, Model, Node, Room};
use paragon_core::rendering::lights::node::{Body, PointLight as ScoredLight, RoomLights, point_score};
use paragon_core::rendering::scene_object::{self, ObjectBounds};
use std::borrow::Cow;
use std::sync::{Arc, OnceLock};

/// What a level's spawn reads more than once: each model, mesh chunk, material and texture once.
#[derive(Default)]
pub(super) struct Cache {
    pub(super) models: HashMap<String, Option<Arc<DrawModel>>>,
    /// Each model's box as its blueprint holds it ([`Loader::model_box`]).
    boxes: HashMap<String, [[f32; 4]; 2]>,
    meshes: HashMap<String, Option<Arc<paragon_assets::Mesh>>>,
    /// The probes' reflection cubes by file, as cube images.
    pub(super) cubes: HashMap<String, Option<Handle<Image>>>,
    /// A chunk's mesh and its box in its node's space.
    pub(super) chunks: HashMap<(String, String), Option<(Handle<Mesh>, Vec3, Vec3)>>,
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
    pub(super) images: HashMap<(String, bool, Sampler), Option<Handle<Image>>>,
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
    pub(super) mesh_file: String,
    nodes: OnceLock<Vec<Node>>,
    bones: OnceLock<Vec<Option<usize>>>,
    owner_prop: OnceLock<bool>,
}

impl DrawModel {
    pub(super) fn nodes(&self) -> &[Node] {
        self.nodes.get_or_init(|| self.source.nodes())
    }

    pub(super) fn bones(&self) -> &[Option<usize>] {
        self.bones.get_or_init(|| self.source.bones())
    }

    pub(super) fn owner_prop(&self, loader: &mut Loader) -> bool {
        *self.owner_prop.get_or_init(|| loader.owner_prop(self.nodes()))
    }
}

pub(super) fn ascii_lowercase(name: &str) -> Cow<'_, str> {
    if name.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(name.to_ascii_lowercase())
    } else {
        Cow::Borrowed(name)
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

/// Decodes the rooms and any extra data the caller needs from their bytes on the compute pool.
pub(super) fn read_rooms<T: Send + 'static>(
    install: &Index,
    level: &str,
    extra: impl Fn(&[u8]) -> T + Sync,
) -> Vec<(String, Result<(Room, T), paragon_assets::Error>)> {
    let extra = &extra;
    // Scoped tasks spawned directly by this closure return in submission order.
    bevy::tasks::ComputeTaskPool::get().scope(|scope| {
        for name in super::room_names(install, level) {
            scope.spawn(async move {
                let result = install.read(&name).and_then(|bytes| {
                    let extra = extra(&bytes);
                    Room::parse(&bytes).map(|room| (room, extra))
                });
                (name, result)
            });
        }
    })
}

#[derive(Hash)]
struct ChunkKey<'a>(&'a str, &'a str);

impl Equivalent<(String, String)> for ChunkKey<'_> {
    fn equivalent(&self, key: &(String, String)) -> bool {
        self.0 == key.0 && self.1 == key.1
    }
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
        position: super::bevy_space(lamp.at),
        reach: lamp.radius,
        colour: lamp.colour,
    }
}

/// All static lamps that score for the draw, in source order.
pub(super) fn static_lamps(lamps: &[LevelLamp], rooms: &RoomLights, body: &Body) -> Vec<usize> {
    lamps
        .iter()
        .enumerate()
        .filter(|(_, lamp)| {
            if !lamp.is_static || !rooms.passes(lamp.room, body.room) {
                return false;
            }
            let color = lamp.colour.extend(1.0).to_array();
            let light = ScoredLight::new(color, lamp.radius, lamp.is_static, lamp.version);
            point_score(&light, color, lamp.at.core(), body) > 0.0
        })
        .map(|(index, _)| index)
        .collect()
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
    pub(super) level_static_lamps: Option<&'a StaticLevelLamps>,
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
    /// The level's lamps, every room's, for the objects the engine gives them to.
    pub(super) lamps: Vec<LevelLamp>,
    /// The level's light probes, every room's; those never baked (all zero) left out.
    pub(super) probes: Vec<LevelProbe>,
    /// The level's sun and fog, from its layout.
    pub(super) look: AreaLook,
    pub(super) cache: Cache,
    pub(super) pending: Vec<Pending>,
}

/// What the pool's work has made is put into the assets when the loader that asked for it is dropped, so that a load
/// that returns has all its pictures, as when they were read where they were asked for.
impl Drop for Loader<'_> {
    fn drop(&mut self) {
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
        } = &mut self.cache;
        models
            .entry_ref(key.as_ref())
            .or_insert_with(|| {
                prepared
                    .models
                    .remove(key.as_ref())
                    .unwrap_or_else(|| read_model(self.install, &key))
                    .map(|source| {
                        Arc::new(DrawModel {
                            mesh_file: source.mesh_file(),
                            source,
                            nodes: OnceLock::new(),
                            bones: OnceLock::new(),
                            owner_prop: OnceLock::new(),
                        })
                    })
                    .map_err(|e| missing.push(format!("{key}.mmh: {e}")))
                    .ok()
            })
            .clone()
    }

    /// A model's box as its blueprint holds it: its file's last `bbox` as the readers meet it
    /// (`ModelHierarchyReader::ReadNodeBoundingBox` 0x0058D2F0, `paragon_formats::model`), the blueprint's zeros where
    /// the file has none or fails to read.
    pub(super) fn model_box(&mut self, name: &str) -> [[f32; 4]; 2] {
        let key = ascii_lowercase(name);
        *self.cache.boxes.entry_ref(key.as_ref()).or_insert_with(|| {
            self.install
                .read(&format!("{key}.mmh"))
                .ok()
                .and_then(|bytes| paragon_formats::model::read(&bytes).ok())
                .map_or([[0.0; 4]; 2], |hierarchy| hierarchy.bounding_box)
        })
    }

    /// The Object a model and the parts merged into it make (`ObjectBlueprint::Instantiate` 0x00568590): its box, the
    /// first model's widened by each other's in order (core's `ObjectBounds::instantiate`), and the flags its meshes'
    /// materials give it: 0x100 (`ObjectNodeMesh::CreateMaterialInstance` 0x0055A050, at 0x0055A281), which only a
    /// mesh of a character's material sets and so every Object whose meshes are lit as a figure's has, and 0x10000
    /// where any of its meshes' material is a prop's ([`Loader::owner_prop`]). None for no model.
    pub(super) fn object_bounds(&mut self, models: &[String]) -> Option<ObjectBounds> {
        let (first, parts) = models.split_first()?;
        let blueprint = self.model_box(first);
        let parts = parts.iter().map(|part| self.model_box(part));
        let mut bounds = ObjectBounds::instantiate(blueprint, parts);
        bounds.flags |= scene_object::FLAG_0X100;
        let prop = models
            .iter()
            .any(|model| self.draw_model(model).is_some_and(|read| read.owner_prop(self)));
        if prop {
            bounds.flags |= scene_object::KEEPS_SPHERE;
        }
        Some(bounds)
    }

    /// One chunk of a mesh file as a Bevy mesh (positions, normals, tangents, both texture
    /// coordinates), with its box.
    pub(super) fn chunk(&mut self, mesh_file: &str, chunk: &str, colours: bool) -> Option<(Handle<Mesh>, Vec3, Vec3)> {
        use bevy::platform::collections::hash_map::EntryRef;

        let file = ascii_lowercase(mesh_file);
        let name = ascii_lowercase(chunk);
        let key = ChunkKey(&file, &name);
        let Cache {
            chunks,
            meshes,
            prepared,
            missing,
            ..
        } = &mut self.cache;
        let entry = match chunks.entry_ref(&key) {
            EntryRef::Occupied(entry) => return entry.get().clone(),
            EntryRef::Vacant(entry) => entry,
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
            let made = match prepared.chunks.remove(&PreparedChunkKey(&file, &name, colours)) {
                Some(made) => made,
                None => build_named_chunk(mesh, chunk, colours),
            };
            made.map(|(mesh, low, high)| {
                let _phase = paragon_assets::profile::phase("meshes.add");
                (self.meshes.add(mesh), low, high)
            })
        });
        if built.is_none() {
            missing.push(format!("{mesh_file}: chunk {chunk}"));
        }
        entry.insert_with_key((key.0.to_owned(), key.1.to_owned()), built.clone());
        built
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borrowed_chunk_keys_match_owned_keys_and_keep_prepared_colours_distinct() {
        let file = ascii_lowercase("Test.MSH");
        let chunk = ascii_lowercase("Chunk01");
        let built: HashMap<_, _> = [(("test.msh".to_owned(), "chunk01".to_owned()), 1)]
            .into_iter()
            .collect();
        assert_eq!(built.get(&ChunkKey(&file, &chunk)), Some(&1));

        let mut prepared: HashMap<_, _> = [
            (("test.msh".to_owned(), "chunk01".to_owned(), false), 2),
            (("test.msh".to_owned(), "chunk01".to_owned(), true), 3),
        ]
        .into_iter()
        .collect();
        assert_eq!(prepared.remove(&PreparedChunkKey(&file, &chunk, true)), Some(3));
        assert_eq!(prepared.remove(&PreparedChunkKey(&file, &chunk, false)), Some(2));
    }

    #[test]
    fn level_draws_keep_every_scoring_static_lamp_in_reachable_rooms() {
        let lamp = LevelLamp {
            at: Vec3::ZERO,
            colour: Vec3::ONE,
            radius: 3.0,
            version: 0,
            is_static: true,
            room: Some(1),
            flicker: Default::default(),
        };
        let mut lamps = vec![lamp.clone(); 64];
        lamps.extend([
            LevelLamp {
                room: Some(3),
                ..lamp.clone()
            },
            LevelLamp {
                at: Vec3::splat(12.0),
                ..lamp.clone()
            },
            LevelLamp {
                is_static: false,
                ..lamp
            },
        ]);
        let rooms = RoomLights::new([(1, vec![2])].into_iter().collect());
        let body = Body {
            centre: Vec3::ZERO.core(),
            radius: 1.0,
            room: Some(2),
        };
        assert_eq!(static_lamps(&lamps, &rooms, &body), (0..64).collect::<Vec<_>>());
    }
}
