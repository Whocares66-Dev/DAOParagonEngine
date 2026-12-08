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
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::{Index, Materials, Model};
use paragon_core::rendering::lights::node::{Body, PointLight as ScoredLight, RoomLights, point_score};
use paragon_core::rendering::scene_object::{self, ObjectBounds};
use std::sync::Arc;

/// What a level's spawn reads more than once: each model, mesh chunk, material and texture once.
#[derive(Default)]
pub(super) struct Cache {
    pub(super) models: HashMap<String, Option<Arc<Model>>>,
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

/// A model, mesh file or chunk's mesh as read on the main thread or made ready on the pool, its error as text.
pub(super) type Made<T> = Result<T, String>;

/// A model file (`<key>.mmh`) read and parsed.
pub(super) fn read_model(install: &Index, key: &str) -> Made<Arc<Model>> {
    install
        .read(&format!("{key}.mmh"))
        .and_then(|bytes| Model::parse(&bytes))
        .map(Arc::new)
        .map_err(|e| e.to_string())
}

/// A mesh file (its key ends in `.msh`) read and parsed.
pub(super) fn read_mesh(install: &Index, key: &str) -> Made<Arc<paragon_assets::Mesh>> {
    install
        .read(key)
        .and_then(|bytes| paragon_assets::Mesh::parse(&bytes))
        .map(Arc::new)
        .map_err(|e| e.to_string())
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
        for Pending { handles, task } in std::mem::take(&mut self.pending) {
            let ids: Vec<AssetId<Image>> = handles.iter().map(Handle::id).collect();
            put_pictures(self.images, self.picture_stats, &ids, task.made());
        }
    }

    pub(super) fn model(&mut self, name: &str) -> Option<Arc<Model>> {
        let key = name.to_ascii_lowercase();
        if let Some(found) = self.cache.models.get(&key) {
            return found.clone();
        }
        let made = match self.cache.prepared.models.remove(&key) {
            Some(made) => made,
            None => read_model(self.install, &key),
        };
        let model = made
            .map_err(|e| self.cache.missing.push(format!("{key}.mmh: {e}")))
            .ok();
        self.cache.models.insert(key, model.clone());
        model
    }

    /// A model's box as its blueprint holds it: its file's last `bbox` as the readers meet it
    /// (`ModelHierarchyReader::ReadNodeBoundingBox` 0x0058D2F0, `paragon_formats::model`), the blueprint's zeros where
    /// the file has none or fails to read.
    pub(super) fn model_box(&mut self, name: &str) -> [[f32; 4]; 2] {
        let key = name.to_ascii_lowercase();
        if let Some(found) = self.cache.boxes.get(&key) {
            return *found;
        }
        let read = self
            .install
            .read(&format!("{key}.mmh"))
            .ok()
            .and_then(|bytes| paragon_formats::model::read(&bytes).ok())
            .map_or([[0.0; 4]; 2], |hierarchy| hierarchy.bounding_box);
        self.cache.boxes.insert(key, read);
        read
    }

    /// The Object a model and the parts merged into it make (`ObjectBlueprint::Instantiate` 0x00568590): its box, the
    /// first model's widened by each other's in order (core's `ObjectBounds::instantiate`), and the flags its meshes'
    /// materials give it: 0x100 (`ObjectNodeMesh::CreateMaterialInstance` 0x0055A050, at 0x0055A281), which only a
    /// mesh of a character's material sets and so every Object whose meshes are lit as a figure's has, and 0x10000
    /// where any of its meshes' material is a prop's ([`Loader::owner_prop`]). None for no model.
    pub(super) fn object_bounds(&mut self, models: &[String]) -> Option<ObjectBounds> {
        let (first, parts) = models.split_first()?;
        let blueprint = self.model_box(first);
        let parts: Vec<[[f32; 4]; 2]> = parts.iter().map(|part| self.model_box(part)).collect();
        let mut bounds = ObjectBounds::instantiate(blueprint, parts);
        bounds.flags |= scene_object::FLAG_0X100;
        let prop = models
            .iter()
            .any(|model| self.model(model).is_some_and(|read| self.owner_prop(&read.nodes())));
        if prop {
            bounds.flags |= scene_object::KEEPS_SPHERE;
        }
        Some(bounds)
    }

    fn mesh_file(&mut self, name: &str) -> Option<Arc<paragon_assets::Mesh>> {
        let mut key = name.to_ascii_lowercase();
        if !key.ends_with(".msh") {
            key.push_str(".msh");
        }
        if let Some(found) = self.cache.meshes.get(&key) {
            return found.clone();
        }
        let made = match self.cache.prepared.meshes.remove(&key) {
            Some(made) => made,
            None => read_mesh(self.install, &key),
        };
        let mesh = made.map_err(|e| self.cache.missing.push(format!("{key}: {e}"))).ok();
        self.cache.meshes.insert(key, mesh.clone());
        mesh
    }

    /// One chunk of a mesh file as a Bevy mesh (positions, normals, tangents, both texture
    /// coordinates), with its box.
    pub(super) fn chunk(&mut self, mesh_file: &str, chunk: &str, colours: bool) -> Option<(Handle<Mesh>, Vec3, Vec3)> {
        let key = (mesh_file.to_ascii_lowercase(), chunk.to_ascii_lowercase());
        if let Some(found) = self.cache.chunks.get(&key) {
            return found.clone();
        }
        let built = self.mesh_file(mesh_file).and_then(|file| {
            let made = match self
                .cache
                .prepared
                .chunks
                .remove(&(key.0.clone(), key.1.clone(), colours))
            {
                Some(made) => made,
                None => build_named_chunk(&file, chunk, colours),
            };
            made.map(|(mesh, low, high)| {
                let _phase = paragon_assets::profile::phase("meshes.add");
                (self.meshes.add(mesh), low, high)
            })
        });
        if built.is_none() {
            self.cache.missing.push(format!("{mesh_file}: chunk {chunk}"));
        }
        self.cache.chunks.insert(key, built.clone());
        built
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
