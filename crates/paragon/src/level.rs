//! A level from the game's files: every room of `env/<level>`, each room's
//! placed models, each model's node tree, its meshes, materials and lightmaps.
//! Milestone 1 of dev/FEASIBILITY.md: the geometry as the game has it, lit by
//! its lightmaps through Bevy's own `Lightmap` (the game's level shader, at
//! face value with the sun in the lightmap's alpha, is milestone 2).
//!
//! The game's world is Z up; Bevy's is Y up. Everything read is spawned under
//! one root turned -90° about X, so every transform below is the file's own.

use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, ImageAddressMode, ImageSampler, ImageSamplerDescriptor, ImageType};
use bevy::math::Rect;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::Lightmap;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::{Index, Mao, Model, Room, Usage};
use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;
use std::time::Instant;

/// The game's install, read once: every resource in the game's order.
#[derive(Resource, Clone)]
pub struct Install(pub Arc<Index>);

/// The level to show, as `env/` names it: "den000d", "cir220d".
#[derive(Resource)]
pub struct LevelName(pub String);

/// The box of every placed model's origin, in Bevy's space, for the camera.
#[derive(Resource, Default)]
pub struct LevelBounds {
    pub min: Vec3,
    pub max: Vec3,
}

/// What a level's spawn reads more than once: each model, mesh chunk, material and texture once.
#[derive(Default)]
struct Cache {
    models: HashMap<String, Option<Arc<Model>>>,
    meshes: HashMap<String, Option<Arc<daolib_sys::Mesh>>>,
    chunks: HashMap<(String, String), Option<Handle<Mesh>>>,
    materials: HashMap<String, Handle<StandardMaterial>>,
    images: HashMap<String, Option<Handle<Image>>>,
    material_kinds: HashMap<String, usize>,
    missing: Vec<String>,
}

struct Loader<'a> {
    install: &'a Index,
    meshes: &'a mut Assets<Mesh>,
    materials: &'a mut Assets<StandardMaterial>,
    images: &'a mut Assets<Image>,
    cache: Cache,
}

impl Loader<'_> {
    fn model(&mut self, name: &str) -> Option<Arc<Model>> {
        let key = name.to_ascii_lowercase();
        if let Some(found) = self.cache.models.get(&key) {
            return found.clone();
        }
        let model = self
            .install
            .read(&format!("{key}.mmh"))
            .and_then(|bytes| Model::parse(&bytes))
            .map(Arc::new)
            .map_err(|e| self.cache.missing.push(format!("{key}.mmh: {e}")))
            .ok();
        self.cache.models.insert(key, model.clone());
        model
    }

    fn mesh_file(&mut self, name: &str) -> Option<Arc<daolib_sys::Mesh>> {
        let mut key = name.to_ascii_lowercase();
        if !key.ends_with(".msh") {
            key.push_str(".msh");
        }
        if let Some(found) = self.cache.meshes.get(&key) {
            return found.clone();
        }
        let mesh = self
            .install
            .read(&key)
            .and_then(|bytes| daolib_sys::Mesh::parse(&bytes))
            .map(Arc::new)
            .map_err(|e| self.cache.missing.push(format!("{key}: {e}")))
            .ok();
        self.cache.meshes.insert(key, mesh.clone());
        mesh
    }

    /// One chunk of a mesh file as a Bevy mesh: positions, normals, both texture coordinates.
    fn chunk(&mut self, mesh_file: &str, chunk: &str) -> Option<Handle<Mesh>> {
        let key = (mesh_file.to_ascii_lowercase(), chunk.to_ascii_lowercase());
        if let Some(found) = self.cache.chunks.get(&key) {
            return found.clone();
        }
        let built = self.mesh_file(mesh_file).and_then(|file| {
            let at = (0..file.chunk_count()).find(|&c| file.chunk_name(c).eq_ignore_ascii_case(chunk))?;
            build_chunk(&file, at).map(|mesh| self.meshes.add(mesh))
        });
        if built.is_none() {
            self.cache.missing.push(format!("{mesh_file}: chunk {chunk}"));
        }
        self.cache.chunks.insert(key, built.clone());
        built
    }

    fn image(&mut self, name: &str, srgb: bool) -> Option<Handle<Image>> {
        let mut key = name.to_ascii_lowercase();
        if !key.ends_with(".dds") {
            key.push_str(".dds");
        }
        if let Some(found) = self.cache.images.get(&key) {
            return found.clone();
        }
        let image = self
            .install
            .read(&key)
            .map_err(|e| e.to_string())
            .and_then(|bytes| {
                Image::from_buffer(
                    &bytes,
                    ImageType::Extension("dds"),
                    CompressedImageFormats::BC,
                    srgb,
                    // The game's textures tile (a wall's coordinates run from -4.9 to 3.75); Bevy's
                    // linear sampler clamps at the edge, which smears the last texel across.
                    ImageSampler::Descriptor(ImageSamplerDescriptor {
                        address_mode_u: ImageAddressMode::Repeat,
                        address_mode_v: ImageAddressMode::Repeat,
                        ..ImageSamplerDescriptor::linear()
                    }),
                    RenderAssetUsages::RENDER_WORLD,
                )
                .map_err(|e| e.to_string())
            })
            .map(|image| self.images.add(image))
            .map_err(|e| self.cache.missing.push(format!("{key}: {e}")))
            .ok();
        self.cache.images.insert(key, image.clone());
        image
    }

    /// A material object as a StandardMaterial: its diffuse texture, and alpha testing where its
    /// definition says so. The rest of what the game's shaders take waits for milestone 2.
    fn material(&mut self, name: &str) -> Handle<StandardMaterial> {
        let lower = name.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower).to_owned();
        if let Some(found) = self.cache.materials.get(&key) {
            return found.clone();
        }
        let mao = self
            .install
            .read(&format!("{key}.mao"))
            .and_then(|bytes| Mao::parse(&bytes));
        let mut material = StandardMaterial {
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            double_sided: true,
            cull_mode: None,
            ..default()
        };
        match mao {
            Ok(mao) => {
                let kind = mao.material().to_ascii_lowercase();
                if kind.contains("alpha") {
                    material.alpha_mode = AlphaMode::Mask(0.5);
                }
                *self.cache.material_kinds.entry(kind).or_default() += 1;
                if let Some(diffuse) = mao
                    .textures()
                    .iter()
                    .find(|t| t.slot.eq_ignore_ascii_case("mml_tDiffuse"))
                {
                    material.base_color_texture = self.image(&diffuse.resource, true);
                }
            }
            Err(e) => {
                self.cache.missing.push(format!("{key}.mao: {e}"));
                material.base_color = Color::srgb(1.0, 0.0, 1.0);
            }
        }
        let handle = self.materials.add(material);
        self.cache.materials.insert(key, handle.clone());
        handle
    }
}

/// Unsigned normalised D3DDECLTYPEs, which the core gives in [0, 1]: D3DCOLOR, UBYTE4N, USHORT2N, USHORT4N.
fn unsigned_normalised(format: Option<u8>) -> bool {
    matches!(format, Some(4 | 8 | 11 | 12))
}

fn build_chunk(file: &daolib_sys::Mesh, chunk: u32) -> Option<Mesh> {
    let positions: Vec<[f32; 3]> = file
        .floats(chunk, Usage::Position, 0)?
        .iter()
        .map(|p| [p[0], p[1], p[2]])
        .collect();
    let indices = file.indices(chunk).ok()?;
    if positions.is_empty() || indices.is_empty() {
        return None;
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions.clone())
        .with_inserted_indices(Indices::U32(indices));

    let remap = unsigned_normalised(file.format(chunk, Usage::Normal, 0));
    match file.floats(chunk, Usage::Normal, 0) {
        Some(normals) => {
            let normals: Vec<[f32; 3]> = normals
                .iter()
                .map(|n| {
                    let n = if remap {
                        Vec3::new(n[0], n[1], n[2]) * 2.0 - Vec3::ONE
                    } else {
                        Vec3::new(n[0], n[1], n[2])
                    };
                    n.normalize_or(Vec3::Z).to_array()
                })
                .collect();
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
        }
        None => mesh.compute_smooth_normals(),
    }

    let uv = |set: u8| -> Option<Vec<[f32; 2]>> {
        file.floats(chunk, Usage::TexCoord, set)
            .map(|uv| uv.iter().map(|t| [t[0], t[1]]).collect())
    };
    let paint = uv(0);
    // The lightmap's coordinates are the second set, or the only one (core's level::MeshChunk).
    let light = uv(1).or_else(|| paint.clone());
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_UV_0,
        paint.unwrap_or_else(|| vec![[0.0, 0.0]; positions.len()]),
    );
    if let Some(light) = light {
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, light);
    }
    Some(mesh)
}

/// The level's rooms, by name: `<level>.rml` and `<level>_<room>.rml`, without a terrain tile's far
/// detail (`<level>_<x>_<y>_1.rml`, drawn in its tile's stead from a distance).
fn room_names(install: &Index, level: &str) -> Vec<String> {
    let level = level.to_ascii_lowercase();
    install
        .names()
        .filter(|name| {
            let Some(stem) = name.strip_suffix(".rml") else {
                return false;
            };
            if stem == level {
                return true;
            }
            let Some(rest) = stem.strip_prefix(&level).and_then(|r| r.strip_prefix('_')) else {
                return false;
            };
            let parts: Vec<&str> = rest.split('_').collect();
            let tile = parts.len() == 3 && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit()));
            !tile || parts[2] == "0"
        })
        .collect()
}

fn quat(q: [f32; 4]) -> Quat {
    Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize()
}

pub fn spawn_level(
    mut commands: Commands,
    install: Res<Install>,
    level: Res<LevelName>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut bounds: ResMut<LevelBounds>,
) {
    let started = Instant::now();
    let mut loader = Loader {
        install: &install.0,
        meshes: &mut meshes,
        materials: &mut materials,
        images: &mut images,
        cache: Cache::default(),
    };
    let world = commands
        .spawn((
            Name::new(format!("level {}", level.0)),
            Transform::from_rotation(Quat::from_rotation_x(-FRAC_PI_2)),
            Visibility::default(),
        ))
        .id();

    let lightmaps = std::env::var_os("PARAGON_NO_LIGHTMAPS").is_none();
    let rooms = room_names(&install.0, &level.0);
    let (mut placed_count, mut drawn) = (0usize, 0usize);
    let (mut low, mut high) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for room_name in &rooms {
        let room = match install.0.read(room_name).and_then(|bytes| Room::parse(&bytes)) {
            Ok(room) => room,
            Err(e) => {
                warn!("{room_name}: {e}");
                continue;
            }
        };
        let (at, turn) = room.transform();
        let room_entity = commands
            .spawn((
                Name::new(room_name.clone()),
                Transform {
                    translation: Vec3::from_array(at),
                    rotation: quat(turn),
                    ..default()
                },
                Visibility::default(),
                ChildOf(world),
            ))
            .id();

        for placed in room.models() {
            placed_count += 1;
            // As core's level::InLevel places it, then into Bevy's space: (x, y, z) is (x, z, -y).
            let p = quat(turn) * Vec3::from_array(placed.at) + Vec3::from_array(at);
            let p = Vec3::new(p.x, p.z, -p.y);
            (low, high) = (low.min(p), high.max(p));
            let Some(model) = loader.model(&placed.file) else {
                continue;
            };
            let placed_entity = commands
                .spawn((
                    Name::new(placed.file.clone()),
                    Transform {
                        translation: Vec3::from_array(placed.at),
                        rotation: quat(placed.turn),
                        scale: Vec3::splat(placed.scale),
                    },
                    Visibility::default(),
                    ChildOf(room_entity),
                ))
                .id();

            let mesh_file = model.mesh_file();
            let nodes = model.nodes();
            let mut entities: Vec<Entity> = Vec::with_capacity(nodes.len());
            for node in &nodes {
                let parent = node
                    .parent
                    .and_then(|p| entities.get(p).copied())
                    .unwrap_or(placed_entity);
                let mut entity = commands.spawn((
                    Name::new(node.name.clone()),
                    Transform {
                        translation: Vec3::from_array(node.translation),
                        rotation: quat(node.rotation),
                        scale: Vec3::splat(node.scale),
                    },
                    Visibility::default(),
                    ChildOf(parent),
                ));
                if let Some(mesh) = &node.mesh
                    && let Some(handle) = loader.chunk(&mesh_file, &mesh.chunk)
                {
                    drawn += 1;
                    entity.insert((Mesh3d(handle), MeshMaterial3d(loader.material(&mesh.material))));
                    if lightmaps
                        && let Some(part) = placed.parts.iter().find(|p| p.part.eq_ignore_ascii_case(&mesh.part))
                        && let Some(atlas) = loader.image(&part.atlas, true)
                    {
                        let [u, v, su, sv] = part.offset_scale;
                        entity.insert(Lightmap {
                            image: atlas,
                            uv_rect: Rect::new(u, v, u + su, v + sv),
                            bicubic_sampling: false,
                        });
                    }
                }
                entities.push(entity.id());
            }
        }
    }

    if placed_count > 0 {
        *bounds = LevelBounds { min: low, max: high };
    }
    let cache = &loader.cache;
    info!(
        "{}: {} rooms, {} models placed, {} meshes drawn; {} distinct models, {} chunks, {} materials, {} images, in {:.1} s",
        level.0,
        rooms.len(),
        placed_count,
        drawn,
        cache.models.len(),
        cache.chunks.len(),
        cache.materials.len(),
        cache.images.len(),
        started.elapsed().as_secs_f32()
    );
    let mut kinds: Vec<_> = cache.material_kinds.iter().collect();
    kinds.sort_by(|a, b| b.1.cmp(a.1));
    info!("material definitions: {kinds:?}");
    if !cache.missing.is_empty() {
        warn!(
            "{} not read; the first: {:?}",
            cache.missing.len(),
            &cache.missing[..cache.missing.len().min(10)]
        );
    }
}
