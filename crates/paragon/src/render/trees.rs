//! A level's SpeedTree trees and grass (issue #31; DAOLib dev/TREES.md, read by lib-agent-2).
//!
//! The level's layout lists its trees' `.spt` files (EnvAreaTreecontrollerList) and each room
//! places them (EnvRoomTreenodeList, core's level::PlacedTree, DAOLib #182). An `.spt` holds a
//! tree's parameters, not its mesh: the geometry is made only by the game's own speedtreert.dll,
//! which is 32-bit, so tools/spt_bake (built by this crate's build.rs) makes each tree once, on the
//! player's machine, into a cache beside the index's (`<temp>/paragon-trees`), keyed by the file's
//! bytes; this reads the cache, running the baker for the trees it lacks. Nothing of the game's goes
//! into the repository.
//!
//! An instance is placed as the engine places it (0x005CBF21): at the room's place plus the room's
//! turn of its own, turned about Z alone by the heading of node ⊗ room, scaled evenly, tinted.
//! Every instance of a tree shares its mesh (the seed is fixed, 1), so Bevy batches them.
//!
//! Drawn: the branches, the fronds and the leaf cards, and the 360° billboard, by the game's
//! SpeedTree shaders (material.rs's DaoTree). Each
//! instance's level of detail is the engine's ([`tree_levels`]): its near and far (0x0052E260), its
//! level from the eye's distance (0x00536010), and what SpeedTree's GetLodValues gives at that level
//! (0x0052CD60), which the baker asked the DLL for: the geometry's level per part, the fronds' and
//! leaves' alpha reference and the billboard's fade. An instance's size is its box's scaled half-diagonal
//! (0x0052E360), scaled by the graphics detail's factor (0x0052E8F0). `_bsh_` and `_gra_` models have no billboards
//! (0x00533F18). The wind is the DLL's own CSpeedWind, baked into a table by tools/spt_bake (`--wind`) and read by
//! time in dao_tree.wesl ([`wind_table`]; issue #382). The trees' winds are the DLL's (`SpeedTree::UpdateWinds` 0x0052ED90 calls
//! its CSpeedWind::Advance), not the exe's own CSpeedTreeWind (0x00A56BC0; ported as core's speedtree_wind for the world's
//! wind): the two differ (the DLL's leaf angles are not the exe's, its start differs), so the table stays. Not yet: leaf meshes, the sun's shadows.

use crate::render::material::{
    tree::ATTRIBUTE_TREE_B, tree::ATTRIBUTE_TREE_CENTRE, tree::ATTRIBUTE_TREE_LEAF, tree::ATTRIBUTE_TREE_N,
    tree::ATTRIBUTE_TREE_WIND, tree::BILLBOARD_IMAGES, tree::DaoTree, tree::DaoTreeParams, tree::TreePart,
};
use crate::render::render_path::{AreaLook, PathCamera, PathMaterials, Vanilla};
use crate::vector::{ToCore, ToGlam};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::VisibilitySystems;
use bevy::mesh::{Indices, MeshTag, PrimitiveTopology};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
};
use daolib_sys::{Index, LevelLayout, Room};
use paragon_core::math::angle::degrees_to_radians;
use paragon_core::rendering::tree_lod::{
    ALPHA_REF_SCALE, billboard_weight, build_tree_forests, cut_alpha, draw_leaf_instance_alpha_ref, lod_distances,
    lod_factor, lod_size, lod_tag, wind_offset, wind_tag,
};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

/// The trees' squared level-of-detail factor, core's (`SpeedTree::s_lodFactorSquared`, 0x00BF73F8).
#[derive(Resource, Default, Deref, DerefMut)]
pub struct TreeLodFactor(pub paragon_core::rendering::tree_lod::TreeLodFactor);

/// Each tree's level of detail kept as the eye moves.
pub struct TreesPlugin;

impl Plugin for TreesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TreeLodFactor>().add_systems(
            PostUpdate,
            (apply_tree_camera, tree_levels, tree_cut_fade, tree_billboard_light)
                .chain()
                .after(TransformSystems::Propagate)
                .after(crate::camera::CameraFadeSystems)
                .before(VisibilitySystems::VisibilityPropagate),
        );
    }
}

/// The baker this crate's build made, unless PARAGON_SPT_BAKE names another; empty where the build
/// had no x86 compiler.
fn baker() -> Option<PathBuf> {
    let path = std::env::var("PARAGON_SPT_BAKE").unwrap_or_else(|_| env!("PARAGON_SPT_BAKE").to_owned());
    (!path.is_empty()).then(|| PathBuf::from(path))
}

/// Where the baked trees are kept between runs, beside the index's cache.
fn cache_dir() -> PathBuf {
    std::env::temp_dir().join("paragon-trees")
}

/// The alpha reference of a tree's fronds and leaves at full detail, 84 of 255 (the model's +0x4C, set in
/// the SpeedTree model's constructor), and the billboards' (SPT_Billboards.sta). The vanilla path takes each
/// instance's own as GetLodValues gives it ([`tree_levels`]); the leaf cards are cut by this one.
const OPAQUE_ALPHA: f32 = 84.0 / 255.0;

/// What the baker makes, by revision: a change to what it writes (the format, or the calls it makes
/// before the DLL computes) makes new cache entries.
const BAKE_REVISION: &[u8] = b"PTRE7";

/// A tree's cache key: its name and FNV-1a of its bytes and of the baker's revision, so a changed
/// file or baker makes a new entry.
fn key(name: &str, bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in BAKE_REVISION.iter().chain(bytes) {
        hash = (hash ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{}-{hash:016x}", name.trim_end_matches(".spt"))
}

/// The baked trees the level needs, by `.spt` name in lower case: read from the cache, the ones
/// it lacks baked first by tools/spt_bake from the game's DLL.
fn baked_trees(install: &Index, game: &Path, names: &[String]) -> HashMap<String, Baked> {
    let _phase = daolib_sys::profile::phase("trees: cache keys and reads");
    let dir = cache_dir();
    let mut keys = Vec::new();
    let mut missing = Vec::new();
    for name in names {
        let bytes = match install.read(name) {
            Ok(bytes) => bytes,
            Err(e) => {
                warn!("tree {name}: {e}");
                continue;
            }
        };
        let key = key(name, &bytes);
        if !dir.join(format!("{key}.ptree")).exists() {
            missing.push((key.clone(), bytes));
        }
        keys.push((name.clone(), key));
    }
    if !missing.is_empty() {
        bake(&dir, game, &missing);
    }
    keys.into_iter()
        .filter_map(|(name, key)| {
            let path = dir.join(format!("{key}.ptree"));
            match std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|b| Baked::read(&b))
            {
                Ok(baked) => Some((name, baked)),
                Err(e) => {
                    warn!("tree {name} ({}): {e}", path.display());
                    None
                }
            }
        })
        .collect()
}

/// Runs the baker over the trees not yet baked: their bytes written beside the cache as
/// `<key>.spt` for it to read, then taken away.
fn bake(dir: &Path, game: &Path, trees: &[(String, Vec<u8>)]) {
    let _phase = daolib_sys::profile::phase("trees: baker process");
    let Some(baker) = baker() else {
        warn!("no tree baker was built (no Visual Studio x86 compiler): trees are not drawn");
        return;
    };
    if let Err(e) = std::fs::create_dir_all(dir) {
        warn!("{}: {e}", dir.display());
        return;
    }
    let inputs: Vec<PathBuf> = trees
        .iter()
        .filter_map(|(key, bytes)| {
            let path = dir.join(format!("{key}.spt"));
            std::fs::write(&path, bytes).ok().map(|_| path)
        })
        .collect();
    let started = std::time::Instant::now();
    let dll = game.join("bin_ship").join("speedtreert.dll");
    match Command::new(&baker).arg(&dll).arg(dir).args(&inputs).output() {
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
    for input in inputs {
        let _ = std::fs::remove_file(input);
    }
}

/// A branch or frond set as the baker writes it (tools/spt_bake/spt_bake.cpp says the format).
#[derive(Default)]
struct Indexed {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    binormals: Vec<[f32; 3]>,
    tangents: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    /// The wind per vertex, as the exe's TEXCOORD0 gives it (0x005340D6): the two matrices' indices and weights.
    wind: Vec<[f32; 4]>,
    /// Triangle lists, a level of detail each.
    lods: Vec<Vec<u32>>,
}

/// A level of detail's leaves.
#[derive(Default)]
struct Leaves {
    centres: Vec<[f32; 3]>,
    /// Four corners a leaf.
    normals: Vec<[f32; 3]>,
    cards: Vec<u8>,
    wind: Vec<[f32; 4]>,
    /// Each leaf's frame at corner 0 (the mesh leaves' tangent, binormal and normal: 0x0052C8E0).
    tangents: Vec<[f32; 3]>,
    binormals: Vec<[f32; 3]>,
}

/// A leaf mesh of a card (SMesh, DAOLib dev/TREES.md 2), in its own space.
struct CardMesh {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

/// A leaf card: its texture coordinates and its corners about the leaf's centre (x toward the
/// eye, y right, z up), four of each.
struct Card {
    uv: [[f32; 2]; 4],
    corners: [[f32; 3]; 4],
    /// The offsets of the card's turn to the eye, in radians (TEXCOORD2.xy, 0x0052C79A..0x0052C819).
    angles: [f32; 2],
    /// Where the card is a mesh (more than 2 indices, 0x0052C98B), the leaf is drawn as that and not as a card.
    mesh: Option<CardMesh>,
}

/// A tree as tools/spt_bake made it.
struct Baked {
    /// Half the bounding box's size (GetBoundingBox after Compute), whose scaled length is the instance's radius, which
    /// its levels of detail go by (UpdateBoundingSphere 0x0052E360; DAOLib dev/TREES.md).
    half_extent: Vec3,
    /// The branches' diffuse and normal maps, the composite's (fronds' and leaves') diffuse, the
    /// billboards' diffuse and normal atlases.
    bark: String,
    bark_normal: String,
    composite: String,
    billboard_maps: (String, String),
    branches: Indexed,
    fronds: Indexed,
    leaves: Vec<Leaves>,
    /// SLeaf[0]'s rock and rustle scalars (g_vLeafAngleScalars, 0x00531316).
    leaf_scalars: [f32; 2],
    cards: Vec<Card>,
    billboard: Option<Billboard>,
    /// What GetLodValues gives at L = (i + 1)/n, i < n.
    lods: Vec<LodValues>,
    /// Its collision objects (GetNumCollisionObjects, GetCollisionObject).
    collision: Arc<Vec<daolib_sys::TreeObject>>,
}

/// SpeedTree's SLodValues (DAOLib dev/TREES.md 3: ctor 0x10024030), as GetLodValues fills it: each
/// part's level of detail (-1 none) and its alpha reference, from 84 (opaque) to 255 (gone), and the
/// billboard's fade, 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct LodValues {
    branch: i32,
    branch_alpha: f32,
    frond: i32,
    frond_alpha: f32,
    leaves: [i32; 2],
    leaf_alphas: [f32; 2],
    billboard_fade: f32,
}

impl LodValues {
    fn levels(&self) -> [i32; 4] {
        [self.branch, self.frond, self.leaves[0], self.leaves[1]]
    }

    /// GetLodValues at `lod`, above 0, from the baker's samples: between two samples of the same
    /// levels their alphas and fade go linearly; across a change of level, the nearer sample's.
    fn at(samples: &[LodValues], lod: f32) -> LodValues {
        let Some(last) = samples.len().checked_sub(1) else {
            return LodValues::default();
        };
        let s = (lod * samples.len() as f32 - 1.0).clamp(0.0, last as f32);
        let lo = s.floor() as usize;
        let hi = (lo + 1).min(last);
        let (a, b, t) = (samples[lo], samples[hi], s - lo as f32);
        if a.levels() != b.levels() {
            return if t < 0.5 { a } else { b };
        }
        let mix = |x: f32, y: f32| x + (y - x) * t;
        LodValues {
            branch_alpha: mix(a.branch_alpha, b.branch_alpha),
            frond_alpha: mix(a.frond_alpha, b.frond_alpha),
            leaf_alphas: [
                mix(a.leaf_alphas[0], b.leaf_alphas[0]),
                mix(a.leaf_alphas[1], b.leaf_alphas[1]),
            ],
            billboard_fade: mix(a.billboard_fade, b.billboard_fade),
            ..a
        }
    }
}

/// The tree's 360° billboard: its quad's size, each image's corners in the atlas (right top, left
/// top, left bottom, right bottom) and how far from its own angle an image stays whole (token
/// 75005, the images' cross-fade).
#[derive(Clone)]
struct Billboard {
    width: f32,
    height: f32,
    images: Vec<[f32; 8]>,
    transition: f32,
    /// The billboards' vertices' lighting scalars (spt_billboards0.vsh's v3.x and v3.y, spt_billboards0.psh's v6): the
    /// light is lerped between them by the camera's angle to the sun.
    light: [f32; 2],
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
        let values: Vec<f32> = self
            .take(n * N * 4)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        Ok(values.as_chunks::<N>().0.to_vec())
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
        self.floats::<2>(n)?; // the detail layer's coordinates
        let weights = self.floats::<2>(n)?;
        let matrices = self.take(n * 2)?.to_vec();
        self.pad();
        let wind = wind_vertices(&weights, &matrices);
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
}

/// The wind's float4 a vertex carries: (matrix index, weight, matrix index, weight).
fn wind_vertices(weights: &[[f32; 2]], matrices: &[u8]) -> Vec<[f32; 4]> {
    weights
        .iter()
        .zip(matrices.as_chunks::<2>().0)
        .map(|(w, m)| [f32::from(m[0]), w[0], f32::from(m[1]), w[1]])
        .collect()
}

impl Baked {
    fn read(bytes: &[u8]) -> Result<Self, String> {
        let mut r = Reader { bytes, at: 0 };
        if r.take(4)? != b"PTRE" || r.u32()? != 7 {
            return Err("not a baked tree of this version".into());
        }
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
            r.floats::<1>(n)?; // dimming: spt_leafcards.psh does not read it (v1.w)
            let weights = r.floats::<2>(n)?;
            r.take(n * 4)?; // colours
            r.take(n)?; // maps
            let cards = r.take(n)?.to_vec();
            let matrices = r.take(n * 2)?.to_vec();
            r.pad();
            leaves.push(Leaves {
                centres,
                normals,
                cards,
                wind: wind_vertices(&weights, &matrices),
                tangents,
                binormals,
            });
        }
        let leaf_scalars = [r.f32()?, r.f32()?];
        let mut cards = Vec::new();
        for _ in 0..r.count()? {
            let [.., a0, a1] = r.floats::<6>(1)?[0];
            let uv = r.floats::<2>(4)?;
            let corners = r.floats::<3>(4)?;
            let count = r.count()?;
            let mesh = if count > 0 {
                let positions = r.floats::<3>(count)?;
                let normals = r.floats::<3>(count)?;
                let uv = r.floats::<2>(count)?;
                let n = r.count()?;
                let indices: Vec<u32> = r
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
            cards.push(Card {
                uv: [uv[0], uv[1], uv[2], uv[3]],
                corners: [corners[0], corners[1], corners[2], corners[3]],
                // degrees to radians by the double at 0x00AF14C0, rounded to a float (0x0052C7D5..0x0052C7EF)
                angles: [degrees_to_radians(a0), degrees_to_radians(a1)],
                mesh,
            });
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
            collision.push(daolib_sys::TreeObject {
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
            cards,
            billboard,
            lods,
            collision,
        })
    }
}

/// A branch or frond set's level of detail as a Bevy mesh; none where it has no triangles. Bevy
/// keeps the binormal as the tangent's w, the side of cross(normal, tangent) it lies on.
fn indexed_mesh(set: &Indexed, level: usize) -> Option<Mesh> {
    let triangles = set.lods.get(level).filter(|t| !t.is_empty())?;
    let tangents: Vec<[f32; 4]> = (0..set.positions.len())
        .map(|i| {
            let (n, t, b) = (
                Vec3::from_array(set.normals[i]),
                Vec3::from_array(set.tangents[i]),
                Vec3::from_array(set.binormals[i]),
            );
            let w = if n.cross(t).dot(b) < 0.0 { -1.0 } else { 1.0 };
            t.extend(w).to_array()
        })
        .collect();
    Some(
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, set.positions.clone())
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, set.normals.clone())
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, set.uv.clone())
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, vec![[0.0f32, 0.0]; set.positions.len()])
            .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)
            .with_inserted_attribute(ATTRIBUTE_TREE_WIND, set.wind.clone())
            .with_inserted_attribute(ATTRIBUTE_TREE_LEAF, vec![[0.0f32; 4]; set.positions.len()])
            .with_inserted_indices(Indices::U32(triangles.clone())),
    )
}

/// The side a card's corners lie along where it stands still: level, across the leaf's normal
/// (dao_tree.wesl's card_right, which undoes it).
fn card_right(normal: Vec3) -> Vec3 {
    let across = Vec3::Z.cross(normal);
    if across.length() > 0.001 {
        across.normalize()
    } else {
        Vec3::X
    }
}

/// A level of detail's leaf cards as a mesh: four corners each, placed still about the leaf's
/// centre, with the corner's right and up in UV_1 for the shader to turn to the eye.
fn leaf_mesh(baked: &Baked, level: usize) -> Option<Mesh> {
    let leaves = baked.leaves.get(level).filter(|l| !l.centres.is_empty())?;
    let n = leaves.centres.len();
    let (mut positions, mut normals, mut uv, mut corners, mut tangents, mut winds, mut turns) = (
        Vec::with_capacity(n * 4),
        Vec::with_capacity(n * 4),
        Vec::with_capacity(n * 4),
        Vec::with_capacity(n * 4),
        Vec::with_capacity(n * 4),
        Vec::with_capacity(n * 4),
        Vec::with_capacity(n * 4),
    );
    let mut indices = Vec::with_capacity(n * 6);
    for i in 0..n {
        let Some(card) = baked.cards.get(leaves.cards[i] as usize).filter(|c| c.mesh.is_none()) else {
            continue;
        };
        let centre = Vec3::from_array(leaves.centres[i]);
        // The card's own corner-0 normal places the stand-in; each corner is lit by its own (0x0052C5B0).
        let placed = Vec3::from_array(leaves.normals[i * 4]).normalize_or(Vec3::Z);
        let right = card_right(placed);
        let first = positions.len() as u32;
        for k in 0..4 {
            let [_, r, u] = card.corners[k];
            positions.push((centre + right * r + Vec3::Z * u).to_array());
            normals.push(leaves.normals[i * 4 + k]);
            uv.push(card.uv[k]);
            corners.push([r, u]);
            tangents.push(right.extend(1.0).to_array());
            winds.push(leaves.wind[i]);
            // TEXCOORD2: the angle offsets, the leaf's angle index (leaf % GetNumLeafAngleMatrices(), 8 for the
            // exe's wind text), the dimming (unread by spt_leafcards.psh).
            turns.push([card.angles[0], card.angles[1], (i % WIND_LEAF_ANGLES) as f32, 1.0]);
        }
        indices.extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }
    Some(
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, corners)
            .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)
            .with_inserted_attribute(ATTRIBUTE_TREE_WIND, winds)
            .with_inserted_attribute(ATTRIBUTE_TREE_LEAF, turns)
            .with_inserted_indices(Indices::U32(indices)),
    )
}

/// A level of detail's leaf meshes (the leaves whose card is a mesh) as one Bevy mesh: the exe's mode-8 vertices
/// (0x0052C8E0) -- the mesh's vertex, its normal in the leaf's frame, the frame's three axes (corner 0), the leaf's
/// centre, its angle index and wind. The position is placed about the centre in the frame; the
/// shader takes the mesh's own back (dot with the axes) to rock it.
fn leaf_solid_mesh(baked: &Baked, level: usize) -> Option<Mesh> {
    let leaves = baked.leaves.get(level).filter(|l| !l.centres.is_empty())?;
    let (mut positions, mut normals, mut uv, mut tangents) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut binormals, mut frame_normals, mut centres, mut winds, mut turns) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut indices = Vec::new();
    for (i, card) in leaves.cards.iter().enumerate() {
        let Some(mesh) = baked.cards.get(*card as usize).and_then(|c| c.mesh.as_ref()) else {
            continue;
        };
        let centre = Vec3::from_array(leaves.centres[i]);
        let t = Vec3::from_array(leaves.tangents[i]);
        let b = Vec3::from_array(leaves.binormals[i]);
        let n = Vec3::from_array(leaves.normals[i * 4]);
        let first = positions.len() as u32;
        for v in 0..mesh.positions.len() {
            let p = Vec3::from_array(mesh.positions[v]);
            let m = Vec3::from_array(mesh.normals[v]);
            positions.push((centre + t * p.x + b * p.y + n * p.z).to_array());
            normals.push((t * m.x + b * m.y + n * m.z).to_array());
            uv.push(mesh.uv[v]);
            tangents.push(t.extend(1.0).to_array());
            binormals.push(b.to_array());
            frame_normals.push(n.to_array());
            centres.push(centre.to_array());
            winds.push(leaves.wind[i]);
            turns.push([0.0, 0.0, (i % WIND_LEAF_ANGLES) as f32, 1.0]);
        }
        indices.extend(mesh.indices.iter().map(|&k| first + k));
    }
    if indices.is_empty() {
        return None;
    }
    Some(
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
            .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)
            .with_inserted_attribute(ATTRIBUTE_TREE_WIND, winds)
            .with_inserted_attribute(ATTRIBUTE_TREE_LEAF, turns)
            .with_inserted_attribute(ATTRIBUTE_TREE_B, binormals)
            .with_inserted_attribute(ATTRIBUTE_TREE_N, frame_normals)
            .with_inserted_attribute(ATTRIBUTE_TREE_CENTRE, centres)
            .with_inserted_indices(Indices::U32(indices)),
    )
}

/// What the trees are drawn with.
pub struct TreeAssets<'a> {
    pub meshes: &'a mut Assets<Mesh>,
    pub trees: &'a mut Assets<DaoTree>,
    /// A texture as stored (`false`) or decoded as sRGB (`true`), by name.
    pub image: &'a mut dyn FnMut(&str, bool) -> Option<Handle<Image>>,
    pub flat_normal: Handle<Image>,
    /// The area's wind ([`wind_table`]).
    pub wind: Handle<Image>,
}

/// The billboard as a mesh: a quad from the tree's foot, its corners' right and up in UV_1 for the
/// shader to turn about Z to the eye.
fn billboard_mesh(billboard: &Billboard) -> Mesh {
    let (w, h) = (billboard.width * 0.5, billboard.height);
    let image = billboard.images[0];
    // Right top, left top, left bottom, right bottom: the table's order.
    let corners = [[w, h], [-w, h], [-w, 0.0], [w, 0.0]];
    let (mut positions, mut uv, mut corner, mut normals, mut tangents, mut indices) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (right, toward) in [(Vec3::X, Vec3::NEG_Y), (Vec3::Y, Vec3::X)] {
        let first = positions.len() as u32;
        for (k, [x, z]) in corners.iter().enumerate() {
            positions.push((right * *x + Vec3::Z * *z).to_array());
            uv.push([image[k * 2], image[k * 2 + 1]]);
            corner.push([*x, *z]);
            normals.push(toward.to_array());
            tangents.push(right.extend(1.0).to_array());
        }
        indices.extend([first, first + 2, first + 1, first, first + 3, first + 2]);
    }
    let count = positions.len();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, corner)
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)
        .with_inserted_attribute(ATTRIBUTE_TREE_WIND, vec![[0.0f32; 4]; count])
        .with_inserted_attribute(ATTRIBUTE_TREE_LEAF, vec![[0.0f32; 4]; count])
        .with_inserted_indices(Indices::U32(indices))
}

/// Which of an instance's parts an entity draws: the branches, the fronds, one of GetLodValues' two
/// leaf levels, or the billboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LodSlot {
    Branch,
    Frond,
    Leaf(usize),
    /// The leaves that are meshes, at the same two levels as the cards (0x0052DE10 draws kinds 4 and 8 alike).
    LeafMesh(usize),
    Billboard,
}

/// A tree's meshes by level of detail, and what GetLodValues gives over its levels, which each of
/// its instances' parts go by.
struct TreeLevels {
    lods: Vec<LodValues>,
    branches: Vec<Option<Handle<Mesh>>>,
    fronds: Vec<Option<Handle<Mesh>>>,
    leaves: Vec<Option<Handle<Mesh>>>,
    leaf_meshes: Vec<Option<Handle<Mesh>>>,
    billboard: Option<Handle<Mesh>>,
    /// Whether the cutoff hides it: a tree with collision objects goes into the level's first forest (0x005CBDE0 at
    /// 0x005CC00B, GetNumCollisionObjects > 0; the others into the second, built with +0x2C set), whose draw
    /// (0x005333D0) skips its branches, fronds and leaves while the scene's cutoff value (0x00BF73FC) is below 1.
    cut_away: bool,
}

impl TreeLevels {
    /// What a part draws at an instance's level of detail, and with what: the fronds' and leaves'
    /// alpha reference (0 to 1), or the billboard's fade; none where it is not drawn.
    fn part(&self, slot: LodSlot, level: f32) -> Option<(&Handle<Mesh>, f32)> {
        if slot == LodSlot::Billboard {
            // 0x0052CD60: at 0 or below, the billboard alone, wholly in; above, GetLodValues' fade.
            let fade = if level <= 0.0 {
                1.0
            } else {
                LodValues::at(&self.lods, level).billboard_fade
            };
            return (fade > 0.0).then_some((self.billboard.as_ref()?, fade));
        }
        // 0x00536010 draws the geometry only where the level is 0.001 or more.
        if level < 0.001 {
            return None;
        }
        let values = LodValues::at(&self.lods, level);
        let (meshes, level, alpha) = match slot {
            LodSlot::Branch => (&self.branches, values.branch, values.branch_alpha),
            // 0x0052CD60 keeps the fronds' level one less than GetLodValues gives, 0 at least.
            LodSlot::Frond => (&self.fronds, (values.frond - 1).max(0), values.frond_alpha),
            LodSlot::Leaf(k) => (&self.leaves, values.leaves[k], values.leaf_alphas[k]),
            LodSlot::LeafMesh(k) => (&self.leaf_meshes, values.leaves[k], values.leaf_alphas[k]),
            LodSlot::Billboard => return None,
        };
        // 0x00530C20 and 0x0052DE10: a level past the last is the last, one below 0 is not drawn.
        let level = usize::try_from(level).ok()?.min(meshes.len().checked_sub(1)?);
        Some((
            meshes[level].as_ref()?,
            draw_leaf_instance_alpha_ref(alpha) / ALPHA_REF_SCALE as f32,
        ))
    }
}

/// A tree's part of an instance, kept at the instance's level of detail by [`tree_levels`]: its
/// near and far squared (0x0052E260) and its tree's levels.
#[derive(Component)]
pub struct TreeLod {
    near2: f32,
    far2: f32,
    /// The instance's wind in the MeshTag's high bits ([`wind_tag`]).
    wind: u32,
    slot: LodSlot,
    levels: Arc<TreeLevels>,
}

/// Each instance's level of detail as the engine takes it each frame (0x00536010): 1 within near,
/// 0 past far, between them 1 - (d² - near²)/(far² - near²), d the eye's distance from the tree's
/// foot. near² and far² are multiplied by the squared factor [`apply_tree_camera`] keeps (0x00BF73F8, 0x0052E8F0). Each part then shows the mesh of its level,
/// or none, and gives the shader its alpha reference or fade by its MeshTag (dao_tree.wesl). A cut-away tree is not
/// hidden here: [`tree_cut_fade`] dims it.
fn tree_levels(
    cameras: Query<&GlobalTransform, With<PathCamera>>,
    factor: Res<TreeLodFactor>,
    mut parts: Query<(&TreeLod, &GlobalTransform, &mut Mesh3d, &mut Visibility, &mut MeshTag)>,
) {
    let Some(eye) = cameras.iter().next() else {
        return;
    };
    let eye = eye.translation();
    let scale = factor.squared;
    for (lod, at, mut mesh, mut visibility, mut tag) in &mut parts {
        let d2 = at.translation().distance_squared(eye);
        let (near2, far2) = (lod.near2 * scale, lod.far2 * scale);
        let level = 1.0 - ((d2 - near2) / (far2 - near2)).clamp(0.0, 1.0);
        match lod.levels.part(lod.slot, level) {
            Some((handle, value)) => {
                if mesh.0 != *handle {
                    mesh.0 = handle.clone();
                }
                visibility.set_if_neq(Visibility::Inherited);
                let packed = lod_tag(value) | lod.wind;
                if tag.value != packed {
                    tag.value = packed;
                }
            }
            None => {
                visibility.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

/// The wind matrices' counter, never reset (0x00C31868).
static WIND_COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The leaf angles of the exe's wind text (`NumWindMatricesAndLeafAngles 6 8`, 0x005369C0).
const WIND_LEAF_ANGLES: usize = 8;

/// A wind table's texels a sample: six matrices of four rows, then the eight leaf angles two to a texel.
const WIND_TEXELS: u32 = 28;

/// The wind table the baker made for the area's wind (tools/spt_bake's `--wind`), as an array of five winds, each a
/// texture of one sample a row at 30 Hz: dao_tree.wesl reads it by Bevy's time. With no wind file, or no baker, the
/// matrices are the identity and the leaves still.
pub fn wind_table(install: &Index, game: &Path, layout: &LevelLayout) -> Image {
    let values = (!layout.wind.is_empty())
        .then(|| {
            let name = layout.wind.to_ascii_lowercase();
            let name = if name.ends_with(".wnd") {
                name
            } else {
                format!("{name}.wnd")
            };
            install.read(&name).ok()
        })
        .flatten()
        .and_then(|bytes| daolib_sys::wind_read(&bytes));
    let table = values.and_then(|values| {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for b in BAKE_REVISION
            .iter()
            .copied()
            .chain(values.iter().flat_map(|v| v.to_bits().to_le_bytes()))
        {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        let dir = cache_dir();
        let path = dir.join(format!("wind-{hash:016x}.pwnd"));
        if !path.exists() {
            let _phase = daolib_sys::profile::phase("trees: wind baker process");
            let baker = baker()?;
            std::fs::create_dir_all(&dir).ok()?;
            let dll = game.join("bin_ship").join("speedtreert.dll");
            let output = Command::new(baker)
                .arg("--wind")
                .arg(&dll)
                .arg(&path)
                .args(values.iter().map(|v| v.to_string()))
                .output()
                .map_err(|e| warn!("wind baker: {e}"))
                .ok()?;
            if !output.status.success() {
                warn!("wind baker: {}", String::from_utf8_lossy(&output.stdout).trim());
            }
        }
        wind_image(&std::fs::read(&path).ok()?)
    });
    table.unwrap_or_else(still_wind)
}

/// A baked wind file ("PWND", version 1, winds, samples, texels, then float4 texels) as the array texture.
fn wind_image(bytes: &[u8]) -> Option<Image> {
    let word = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let (winds, samples, texels) = (word(8)?, word(12)?, word(16)?);
    let data = bytes.get(20..)?;
    if bytes.get(..4)? != b"PWND" || word(4)? != 1 || winds != 5 || texels != WIND_TEXELS || samples == 0 {
        return None;
    }
    if data.len() != (winds * samples * texels) as usize * 16 {
        return None;
    }
    Some(wind_array(samples, data.to_vec()))
}

fn wind_array(samples: u32, data: Vec<u8>) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: WIND_TEXELS,
            height: samples,
            depth_or_array_layers: 5,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba32Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::D2Array),
        ..default()
    });
    image
}

/// No wind: the identity for every matrix, the leaves at rest.
fn still_wind() -> Image {
    let mut texels = Vec::new();
    for _ in 0..5 {
        for texel in 0..WIND_TEXELS {
            let mut v = [0f32; 4];
            if texel < 24 {
                v[(texel % 4) as usize] = 1.0;
            }
            texels.extend(v.iter().flat_map(|f| f.to_le_bytes()));
        }
    }
    wind_array(1, texels)
}

/// Writes [`billboard_weight`] into each billboard material's `sun_color.w`, once a frame as the game does.
fn tree_billboard_light(cameras: Query<&GlobalTransform, With<PathCamera>>, mut materials: ResMut<Assets<DaoTree>>) {
    let Some(camera) = cameras.iter().next() else {
        return;
    };
    // Bevy's (x, y, z) is the game's (x, -z, y), the game being Z up; the material's sun_direction is the way the
    // light travels, the game's L toward the sun.
    let to_game = |v: Vec3| Vec3::new(v.x, -v.z, v.y);
    let forward = to_game(*camera.forward());
    let stale: Vec<_> = materials
        .iter()
        .filter(|(_, m)| m.params.variant.x == TreePart::Billboard as u8 as f32)
        .filter_map(|(id, m)| {
            let weight = billboard_weight((-to_game(m.params.sun_direction.xyz())).core(), forward.core());
            ((m.params.sun_color.w - weight).abs() > 1e-4).then_some((id, weight))
        })
        .collect();
    for (id, weight) in stale {
        if let Some(mut m) = materials.get_mut(id) {
            m.params.sun_color.w = weight;
        }
    }
}

/// Dims the trees the cutoff keeps out of the first forest's draw (0x005333D0): the game collects them (`Cull`
/// 0x00536200, the list 0x00C316F8) and draws them in the main view's FadingSpeedTrees group
/// (`SOSMRenderFadedSpeedTrees::Execute` 0x0046F590 -> `DrawFadedInstances` 0x00534CF0, far to near, kinds 1, 2, 4, 8)
/// with `g_fAlphaMultiplier` [`cut_alpha`] and the material in the transparent class, so the branches, fronds, leaf
/// cards and leaf meshes, whose pixel shaders write their alpha by it, show as ghosts: each kind's draw turns on its
/// material's fade override (`SetMaterialOpacity` mode 2, 0x00534D86 and on), which `SpeedTreeModel::CreateMaterials`
/// (0x0052D870) gave all four, the branch's too, blending SRCALPHA over INVSRCALPHA with no depth write (render/state.rs's
/// `FadeMode::Tree`, whatever SPT_Branch.sta says). The billboards are not faded: `DrawFadedInstances` selects only kinds
/// 1, 2, 4 and 8 (`SelectKind` 0x0052DD60 at 0x00534D63, 0x00534D9F, 0x00534DDB, 0x00534E17), and CreateMaterials
/// overrides only those four materials. The multiplier dims the draw through that override: SRCBLEND SRCALPHA over
/// DESTBLEND INVSRCALPHA (0x0052DC1A, 0x0052DC25) weights each pixel by the alpha its shader writes.
fn tree_cut_fade(
    cutoff: Res<crate::camera::cutoff::SceneCutoff>,
    added: Query<(), Added<TreeLod>>,
    trees: Query<(&TreeLod, &PathMaterials)>,
    mut vanilla: ResMut<Assets<DaoTree>>,
) {
    if !cutoff.is_changed() && added.is_empty() {
        return;
    }
    let alpha = cut_alpha(cutoff.0);
    for (lod, materials) in &trees {
        if !lod.levels.cut_away
            || !matches!(
                lod.slot,
                LodSlot::Branch | LodSlot::Frond | LodSlot::Leaf(_) | LodSlot::LeafMesh(_)
            )
        {
            continue;
        }
        if let Vanilla::Tree(handle) = &materials.vanilla
            && vanilla.get(handle).is_some_and(|m| m.params.variant.w != alpha)
            && let Some(mut m) = vanilla.get_mut(handle)
        {
            m.params.variant.w = alpha;
        }
    }
}

/// `SpeedTree::SetCameraAndLodFactor` (0x0052E8F0), which the exe calls when the frame's camera is applied
/// (`ApplyCamera` 0x004597D0, `ResolveVisibilityAndDraw` 0x00467050): the squared factor [`tree_levels`] multiplies near²
/// and far² by is [`TreeLodFactor`], core's, refreshed here from the path camera's fov and the game mode (no mode
/// controller is mode -1 as `GetGameMode` 0x005D5E70 answers). A camera that is not a perspective one is not chosen:
/// the factor keeps its value. The graphics detail's factor (`g_treeLodFactor`) is the one `SetGraphicsDetailLevel`
/// (0x00458EB0) wrote for the level last applied (core's `lod_factor` of the maps' level).
fn apply_tree_camera(
    cameras: Query<&Projection, With<PathCamera>>,
    world: Option<Res<crate::scripting::ScriptWorld>>,
    quality: Option<Res<crate::render::shadow::Quality>>,
    mut factor: ResMut<TreeLodFactor>,
) {
    if let Some(quality) = quality {
        let detail = lod_factor(quality.0.detail());
        if factor.detail != detail {
            factor.detail = detail;
        }
    }
    let Some(projection) = cameras.iter().next() else {
        return;
    };
    let fov = match projection {
        Projection::Perspective(p) => Some(p.fov),
        _ => None,
    };
    let mode = world.as_ref().map_or(paragon_core::gui::GameMode::Invalid, |w| {
        w.0.game_mode_controller.mode()
    });
    factor.set_camera_and_lod_factor(fov, mode);
}

/// A tree's parts, with what each is drawn from.
struct Parts {
    /// The parts each instance has: the material's part, the slot.
    slots: Vec<(TreePart, LodSlot)>,
    levels: Arc<TreeLevels>,
    half_extent: Vec3,
    bark: String,
    bark_normal: String,
    composite: String,
    billboard_maps: (String, String),
    billboard: Option<Billboard>,
    leaf_scalars: [f32; 2],
    collision: Arc<Vec<daolib_sys::TreeObject>>,
}

/// The trees' collision, which the walk grid's step gives the area's scene (`ground::attach_to_physics_scene`): vanilla makes
/// it when a tree is placed (`EC::CExteriorChunk::BuildTreeForests` 0x005CBDE0, the call at 0x005CC005 to
/// `SpeedTreeInstance::AttachToPhysicsScene` 0x00531E90, which calls `CreatePhysicsActor` 0x005313E0 unless the scene's
/// static physics is loaded, 0x00531EAD), for every tree with a collision object. The exe skips the 0x005CC005 call
/// for a chunk whose room id (+0x14) is -3 (the compare at 0x005CBFE6), the id `EC::ChunkManager::LoadLayoutChunk`
/// (0x005C82C0) makes the layout chunk with (the PUSH -0x3 at 0x005C833E); the rooms [`spawn`] is given carry no such id,
/// so no tree here is held back by it (#169).
#[derive(Resource, Default)]
pub struct TreeActors(pub Vec<daolib_sys::TreeActor>);

/// Places the level's trees and grass under `root` (the level's root, in the game's space); the collision of those with any
/// collision object is returned.
pub fn spawn(
    commands: &mut Commands,
    install: &Index,
    game: &Path,
    layout: &LevelLayout,
    rooms: &[(String, Room)],
    root: Entity,
    look: &AreaLook,
    mut assets: TreeAssets,
) -> Vec<daolib_sys::TreeActor> {
    let placed: Vec<([f32; 3], [f32; 4], daolib_sys::PlacedTree)> = rooms
        .iter()
        .flat_map(|(_, room)| {
            let (at, turn) = room.transform();
            room.trees().into_iter().map(move |tree| (at, turn, tree))
        })
        .collect();
    if placed.is_empty() {
        return Vec::new();
    }
    let started = std::time::Instant::now();
    let file = |id: i32| -> Option<String> {
        let name = layout.trees.get(usize::try_from(id).ok()?)?.to_ascii_lowercase();
        Some(if name.ends_with(".spt") {
            name
        } else {
            format!("{name}.spt")
        })
    };
    let mut used: Vec<String> = placed.iter().filter_map(|(_, _, t)| file(t.tree)).collect();
    used.sort();
    used.dedup();
    let baked = baked_trees(install, game, &used);

    let mut parts: HashMap<String, Parts> = HashMap::default();
    for (name, tree) in &baked {
        let meshes = &mut *assets.meshes;
        let mut add = |mesh: Option<Mesh>| mesh.map(|m| meshes.add(m));
        let levels = TreeLevels {
            lods: tree.lods.clone(),
            branches: (0..tree.branches.lods.len())
                .map(|l| add(indexed_mesh(&tree.branches, l)))
                .collect(),
            fronds: (0..tree.fronds.lods.len())
                .map(|l| add(indexed_mesh(&tree.fronds, l)))
                .collect(),
            leaves: (0..tree.leaves.len()).map(|l| add(leaf_mesh(tree, l))).collect(),
            leaf_meshes: (0..tree.leaves.len()).map(|l| add(leaf_solid_mesh(tree, l))).collect(),
            // Compute (0x00533F18) sets the model's +0xD58 from its name, and BuildBillboards and DrawBillboards skip such a
            // model. INFERRED (#169): that the name (+0x1C8) is the .spt's file name.
            billboard: add(tree
                .billboard
                .as_ref()
                .filter(|_| !(name.contains("_bsh_") || name.contains("_gra_")))
                .map(billboard_mesh)),
            cut_away: !tree.collision.is_empty(),
        };
        let any = |meshes: &[Option<Handle<Mesh>>]| meshes.iter().any(Option::is_some);
        let mut slots = Vec::new();
        if any(&levels.branches) {
            slots.push((TreePart::Branch, LodSlot::Branch));
        }
        if any(&levels.fronds) {
            // Cut by the alpha reference GetLodValues gives each instance, 84 of 255 at full detail (the
            // model's opaque alpha), not the DLL's own alpha test value (0.2 for the Fade's grass):
            // SPT_Fronds.sta's "alpha ref ... changing this dynamically in code".
            slots.push((TreePart::Frond, LodSlot::Frond));
        }
        if any(&levels.leaves) {
            // The two leaf levels GetLodValues gives, each drawn with its own alpha reference (0x0052DE10).
            slots.push((TreePart::Leaf, LodSlot::Leaf(0)));
            slots.push((TreePart::Leaf, LodSlot::Leaf(1)));
        }
        if any(&levels.leaf_meshes) {
            slots.push((TreePart::LeafMesh, LodSlot::LeafMesh(0)));
            slots.push((TreePart::LeafMesh, LodSlot::LeafMesh(1)));
        }
        if levels.billboard.is_some() {
            // SPT_Billboards.sta: the alpha test passes above 84 of 255.
            slots.push((TreePart::Billboard, LodSlot::Billboard));
        }
        parts.insert(
            name.clone(),
            Parts {
                slots,
                levels: Arc::new(levels),
                half_extent: tree.half_extent,
                bark: tree.bark.clone(),
                bark_normal: tree.bark_normal.clone(),
                composite: tree.composite.clone(),
                billboard_maps: tree.billboard_maps.clone(),
                billboard: tree.billboard.clone(),
                leaf_scalars: tree.leaf_scalars,
                collision: tree.collision.clone(),
            },
        );
    }

    // The map names the .spt gives (BK_x_hydra.tga) are the game's .dds by their stem.
    let stem = |name: &str| -> String {
        let name = name.rsplit(['\\', '/']).next().unwrap_or(name);
        name.rsplit_once('.').map_or(name, |(s, _)| s).to_ascii_lowercase()
    };
    let mut materials: HashMap<(String, TreePart, [u32; 4]), PathMaterials> = HashMap::default();
    let mut drawn = 0usize;
    let mut actors = Vec::new();
    let offset = wind_offset(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as u32),
    );
    for (room_at, room_turn, tree) in &placed {
        let Some(name) = file(tree.tree) else { continue };
        let Some(tree_parts) = parts.get(&name) else { continue };
        // Core's build_tree_forests (0x005CBF21): the room's place plus its turn of the tree's, and node ⊗ room; the
        // heading of that, atan2(-2(xy - wz), 1 - 2(x² + z²)): where the tree's y axis points, about Z.
        let (at, q) = build_tree_forests(
            paragon_core::math::Vec3::from_array(*room_at),
            paragon_core::math::Quat::from_array(*room_turn),
            paragon_core::math::Vec3::from_array(tree.at),
            paragon_core::math::Quat::from_array(tree.turn),
        );
        let (at, q) = (at.glam(), q.glam());
        let heading = (-2.0 * (q.x * q.y - q.w * q.z)).atan2(1.0 - 2.0 * (q.x * q.x + q.z * q.z));
        let transform = Transform {
            translation: at,
            rotation: Quat::from_rotation_z(heading),
            scale: Vec3::splat(tree.scale),
        };
        // g_vColorMultiplier is the instance's EnvTreeColorTint alone (DAOLib dev/TREES.md, 4: 0x5CBFD5 copies the .rml
        // node's tint into the instance, `SpeedTreeModel::SetInstanceConstants`, 0x0052DFA0, writes it to +0xC5C per part drawn); the level's EnvTreeColorLevelTint is
        // read into the controller list and never reaches the draw.
        if !tree_parts.collision.is_empty() {
            actors.push(daolib_sys::TreeActor {
                objects: tree_parts.collision.clone(),
                at: at.to_array(),
                yaw: heading,
                scale: tree.scale,
            });
        }
        let tint = Vec4::from_array(tree.tint);
        let (near, far) = lod_distances(lod_size(tree_parts.half_extent.core(), tree.scale), tree.draw_distance);
        let levels = &tree_parts.levels;
        let wind = wind_tag(WIND_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed), offset);
        for (part, slot) in &tree_parts.slots {
            let first = match slot {
                LodSlot::Branch => levels.branches.iter().flatten().next(),
                LodSlot::Frond => levels.fronds.iter().flatten().next(),
                LodSlot::Leaf(_) => levels.leaves.iter().flatten().next(),
                LodSlot::LeafMesh(_) => levels.leaf_meshes.iter().flatten().next(),
                LodSlot::Billboard => levels.billboard.as_ref(),
            };
            let Some(first) = first else { continue };
            let key = (name.clone(), *part, tint.to_array().map(f32::to_bits));
            let materials = materials
                .entry(key)
                .or_insert_with(|| {
                    let (diffuse, normal) = match part {
                        TreePart::Branch => (stem(&tree_parts.bark), stem(&tree_parts.bark_normal)),
                        TreePart::Billboard => (stem(&tree_parts.billboard_maps.0), stem(&tree_parts.billboard_maps.1)),
                        _ => (stem(&tree_parts.composite), String::new()),
                    };
                    let billboard = tree_parts.billboard.as_ref().filter(|_| *part == TreePart::Billboard);
                    tree_materials(
                        *part,
                        &diffuse,
                        &normal,
                        tint,
                        billboard,
                        tree_parts.leaf_scalars,
                        look,
                        &mut assets,
                    )
                })
                .clone();
            // Hidden until tree_levels gives it its level, in this frame's PostUpdate.
            commands.spawn((
                Name::new(format!("tree {name}")),
                transform,
                Mesh3d(first.clone()),
                materials,
                Visibility::Hidden,
                MeshTag::with_type::<TreeLod>(0),
                TreeLod {
                    near2: near * near,
                    far2: far * far,
                    wind,
                    slot: *slot,
                    levels: levels.clone(),
                },
                ChildOf(root),
            ));
            drawn += 1;
        }
    }
    info!(
        "{} trees and grass placed of {} files ({} baked), {} meshes drawn, in {:.2} s",
        placed.len(),
        used.len(),
        baked.len(),
        drawn,
        started.elapsed().as_secs_f32()
    );
    actors
}

/// The material of a tree's part with a tint.
fn tree_materials(
    part: TreePart,
    diffuse: &str,
    normal: &str,
    tint: Vec4,
    billboard: Option<&Billboard>,
    leaf_scalars: [f32; 2],
    look: &AreaLook,
    assets: &mut TreeAssets,
) -> PathMaterials {
    // Branches are not alpha tested; the rest are cut by the alpha reference (OPAQUE_ALPHA at full detail).
    let cut = if part == TreePart::Branch { 0.0 } else { OPAQUE_ALPHA };
    let mut image = |name: &str, srgb: bool| (!name.is_empty()).then(|| (assets.image)(name, srgb)).flatten();
    let stored = image(diffuse, false).unwrap_or_default();
    let normal_stored = image(normal, false).unwrap_or_else(|| assets.flat_normal.clone());
    let mut params = DaoTreeParams {
        color_multiplier: tint,
        variant: Vec4::new(part as u8 as f32, cut, OPAQUE_ALPHA, 1.0),
        leaf_scalars: Vec4::new(leaf_scalars[0], leaf_scalars[1], 0.0, 0.0),
        ..default()
    };
    if let Some((direction, colour)) = look.sun {
        // The game's axes in Bevy's: (x, y, z) is (x, z, -y).
        params.sun_direction = Vec3::new(direction.x, direction.z, -direction.y)
            .normalize_or_zero()
            .extend(1.0);
        params.sun_color = colour.extend(1.0);
    }
    if let Some((colour, intensity, cap)) = look.fog {
        params.fog_colour = colour.extend(intensity * intensity);
        params.fog = Vec4::new(1.0 - cap, 1.0, 0.0, 0.0);
    }
    if let Some(billboard) = billboard {
        let images = billboard.images.len().min(BILLBOARD_IMAGES);
        params.billboard_size = Vec4::new(billboard.width, billboard.height, images as f32, billboard.transition);
        params.billboard_light = Vec4::new(billboard.light[0], billboard.light[1], 0.0, 0.0);
        for (i, image) in billboard.images.iter().take(images).enumerate() {
            params.billboard[i * 2] = Vec4::new(image[0], image[1], image[2], image[3]);
            params.billboard[i * 2 + 1] = Vec4::new(image[4], image[5], image[6], image[7]);
        }
    }
    let vanilla = assets.trees.add(DaoTree {
        params,
        diffuse: stored,
        normal_map: normal_stored,
        wind: assets.wind.clone(),
    });
    PathMaterials {
        vanilla: Vanilla::Tree(vanilla),
        instance: None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Baked, LodSlot, LodValues, TreeLevels, WIND_LEAF_ANGLES, leaf_mesh, leaf_solid_mesh};
    use crate::render::material::{
        tree::ATTRIBUTE_TREE_B, tree::ATTRIBUTE_TREE_CENTRE, tree::ATTRIBUTE_TREE_LEAF, tree::ATTRIBUTE_TREE_N,
        tree::ATTRIBUTE_TREE_WIND,
    };
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{Indices, MeshVertexAttribute, PrimitiveTopology, VertexAttributeValues};
    use bevy::prelude::*;
    use paragon_core::math::angle::RADIANS_PER_DEGREE;

    /// A leaf as a test gives it: its centre, its four corners' normals, its card, its wind (two weights, two
    /// matrices).
    struct TestLeaf {
        centre: [f32; 3],
        normals: [[f32; 3]; 4],
        card: u8,
        weights: [f32; 2],
        matrices: [u8; 2],
        /// Its tangent and binormal at corner 0.
        tangent: [f32; 3],
        binormal: [f32; 3],
    }

    fn leaf(centre: [f32; 3], card: u8) -> TestLeaf {
        TestLeaf {
            centre,
            normals: [[0.0, 0.0, 1.0]; 4],
            card,
            weights: [0.0, 0.0],
            matrices: [0, 0],
            tangent: [0.0; 3],
            binormal: [0.0; 3],
        }
    }

    /// A card's leaf mesh as a test gives it, in its own space.
    struct TestMesh {
        positions: Vec<[f32; 3]>,
        normals: Vec<[f32; 3]>,
        uv: Vec<[f32; 2]>,
        indices: Vec<u32>,
    }

    /// A triangle of three vertices at the origin.
    fn triangle() -> TestMesh {
        TestMesh {
            positions: vec![[0.0; 3]; 3],
            normals: vec![[0.0; 3]; 3],
            uv: vec![[0.0; 2]; 3],
            indices: vec![0, 1, 2],
        }
    }

    /// A leaf card as a test gives it: its two angles in degrees, its four uvs, and its leaf mesh if it is one.
    struct TestCard {
        degrees: [f32; 2],
        uv: [[f32; 2]; 4],
        mesh: Option<TestMesh>,
    }

    fn card(mesh: bool) -> TestCard {
        TestCard {
            degrees: [0.0, 0.0],
            uv: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            mesh: mesh.then(triangle),
        }
    }

    fn mesh_card(mesh: TestMesh) -> TestCard {
        TestCard {
            mesh: Some(mesh),
            ..card(false)
        }
    }

    #[derive(Default)]
    struct Bytes(Vec<u8>);

    impl Bytes {
        fn u32(&mut self, v: u32) {
            self.0.extend(v.to_le_bytes());
        }
        fn f32s(&mut self, vs: &[f32]) {
            for v in vs {
                self.0.extend(v.to_le_bytes());
            }
        }
        fn pad(&mut self) {
            while !self.0.len().is_multiple_of(4) {
                self.0.push(0);
            }
        }
    }

    /// A baked tree of the given leaf levels, leaf scalars and cards (corners all at the leaf's centre), and nothing
    /// else, in the baker's file form, read back.
    fn baked(levels: &[Vec<TestLeaf>], scalars: [f32; 2], cards: &[TestCard]) -> Baked {
        baked_in([0.0; 3], [0.0; 3], levels, scalars, cards)
    }

    /// [`baked`] with its bounding box from `min` to `max`.
    fn baked_in(
        min: [f32; 3],
        max: [f32; 3],
        levels: &[Vec<TestLeaf>],
        scalars: [f32; 2],
        cards: &[TestCard],
    ) -> Baked {
        let mut b = Bytes::default();
        b.0.extend(b"PTRE");
        b.u32(7);
        b.f32s(&min);
        b.f32s(&max);
        b.f32s(&[0.0; 2]); // the size and its variance
        for _ in 0..6 {
            b.u32(0); // the maps' names
        }
        for _ in 0..2 {
            b.f32s(&[0.0]); // the branches and fronds: no vertices, no levels
            b.u32(0);
            b.u32(0);
        }
        b.u32(levels.len() as u32);
        for leaves in levels {
            b.u32(leaves.len() as u32);
            for l in leaves {
                b.f32s(&l.centre);
            }
            for l in leaves {
                b.f32s(l.normals.as_flattened());
            }
            for l in leaves {
                b.f32s(&l.binormal);
            }
            for l in leaves {
                b.f32s(&l.tangent);
            }
            b.f32s(&vec![0.0; leaves.len()]); // dimming
            for l in leaves {
                b.f32s(&l.weights);
            }
            b.0.extend(vec![0; leaves.len() * 5]); // colours, maps
            b.0.extend(leaves.iter().map(|l| l.card));
            b.0.extend(leaves.iter().flat_map(|l| l.matrices));
            b.pad();
        }
        b.f32s(&scalars);
        b.u32(cards.len() as u32);
        for c in cards {
            b.f32s(&[1.0, 1.0, 0.5, 0.5, c.degrees[0], c.degrees[1]]);
            b.f32s(c.uv.as_flattened());
            b.f32s(&[0.0; 12]);
            if let Some(m) = &c.mesh {
                b.u32(m.positions.len() as u32);
                b.f32s(m.positions.as_flattened());
                b.f32s(m.normals.as_flattened());
                b.f32s(m.uv.as_flattened());
                b.u32(m.indices.len() as u32);
                for &i in &m.indices {
                    b.u32(i);
                }
            } else {
                b.u32(0);
            }
        }
        b.f32s(&[0.0, 0.0]); // the billboard: none
        b.u32(0);
        b.f32s(&[0.0; 3]);
        b.u32(0); // no level samples
        b.u32(0); // no collision objects
        Baked::read(&b.0).expect("the test tree reads")
    }

    fn f32x4(mesh: &Mesh, attribute: MeshVertexAttribute) -> Vec<[f32; 4]> {
        match mesh.attribute(attribute) {
            Some(VertexAttributeValues::Float32x4(v)) => v.clone(),
            other => panic!("not float4: {other:?}"),
        }
    }

    fn f32x3(mesh: &Mesh, attribute: MeshVertexAttribute) -> Vec<[f32; 3]> {
        match mesh.attribute(attribute) {
            Some(VertexAttributeValues::Float32x3(v)) => v.clone(),
            other => panic!("not float3: {other:?}"),
        }
    }

    fn indices(mesh: &Mesh) -> Vec<u32> {
        match mesh.indices() {
            Some(Indices::U32(v)) => v.clone(),
            other => panic!("not u32 indices: {other:?}"),
        }
    }

    /// 0x0052C614: each leaf level is filled on its own; a level of no leaves (0x0052C65C) gives nothing.
    #[test]
    fn each_leaf_level_is_its_own_mesh_and_an_empty_one_none() {
        let tree = baked(&[vec![leaf([1.0, 2.0, 3.0], 0)], vec![]], [0.0, 0.0], &[card(false)]);
        let first = leaf_mesh(&tree, 0).expect("level 0 has a card leaf");
        assert_eq!(f32x3(&first, Mesh::ATTRIBUTE_POSITION), vec![[1.0, 2.0, 3.0]; 4]);
        assert!(leaf_mesh(&tree, 1).is_none());
        assert!(leaf_mesh(&tree, 2).is_none());
    }

    /// 0x0052C672: a leaf whose card is a mesh gets no card vertices, and the next card leaf's follow on directly.
    #[test]
    fn a_mesh_cards_leaf_gets_no_vertices_and_the_next_packs_on() {
        let level = vec![
            leaf([1.0, 0.0, 0.0], 1),
            leaf([2.0, 0.0, 0.0], 0),
            leaf([3.0, 0.0, 0.0], 1),
        ];
        let tree = baked(&[level], [0.0, 0.0], &[card(true), card(false)]);
        let mesh = leaf_mesh(&tree, 0).unwrap();
        let positions = f32x3(&mesh, Mesh::ATTRIBUTE_POSITION);
        assert_eq!(positions.len(), 8);
        assert_eq!(positions[..4], [[1.0, 0.0, 0.0]; 4]);
        assert_eq!(positions[4..], [[3.0, 0.0, 0.0]; 4]);
        assert_eq!(indices(&mesh), vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]);
        // A level whose every leaf is a mesh card has no card mesh.
        let all_mesh = baked(&[vec![leaf([0.0; 3], 0)]], [0.0, 0.0], &[card(true)]);
        assert!(leaf_mesh(&all_mesh, 0).is_none_or(|m| f32x3(&m, Mesh::ATTRIBUTE_POSITION).is_empty()));
    }

    /// 0x0052C626..0x0052C64D: a card is two triangles over its corners 0, 1, 2 and 0, 2, 3.
    #[test]
    fn a_card_is_two_triangles_0_1_2_and_0_2_3() {
        let tree = baked(&[vec![leaf([0.0; 3], 0)]], [0.0, 0.0], &[card(false)]);
        assert_eq!(indices(&leaf_mesh(&tree, 0).unwrap()), vec![0, 1, 2, 0, 2, 3]);
    }

    /// 0x0052C6D6..0x0052C6FB: every corner's position is its leaf's centre (the corners' offsets are added to it;
    /// the test cards' are zero).
    #[test]
    fn every_corner_is_placed_at_its_leafs_centre() {
        let tree = baked(
            &[vec![leaf([4.0, -5.0, 6.5], 0), leaf([-1.0, 7.0, 0.25], 0)]],
            [0.0, 0.0],
            &[card(false)],
        );
        let positions = f32x3(&leaf_mesh(&tree, 0).unwrap(), Mesh::ATTRIBUTE_POSITION);
        assert_eq!(positions[..4], [[4.0, -5.0, 6.5]; 4]);
        assert_eq!(positions[4..], [[-1.0, 7.0, 0.25]; 4]);
    }

    /// 0x0052C70B..0x0052C73F: corner k of leaf i takes normal i*4 + k, not the leaf's corner-0 normal.
    #[test]
    fn each_corner_takes_its_own_normal() {
        let mut second = leaf([0.0; 3], 0);
        second.normals = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]];
        let tree = baked(&[vec![leaf([0.0; 3], 0), second]], [0.0, 0.0], &[card(false)]);
        let normals = f32x3(&leaf_mesh(&tree, 0).unwrap(), Mesh::ATTRIBUTE_NORMAL);
        assert_eq!(
            normals[4..],
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]]
        );
    }

    /// 0x0052C755..0x0052C775: corner k's texture coordinate is the card's uv k.
    #[test]
    fn each_corner_takes_its_cards_uv() {
        let mut c = card(false);
        c.uv = [[0.1, 0.2], [0.3, 0.4], [0.5, 0.6], [0.7, 0.8]];
        let tree = baked(&[vec![leaf([0.0; 3], 0)]], [0.0, 0.0], &[c]);
        match leaf_mesh(&tree, 0).unwrap().attribute(Mesh::ATTRIBUTE_UV_0) {
            Some(VertexAttributeValues::Float32x2(uv)) => {
                assert_eq!(*uv, vec![[0.1, 0.2], [0.3, 0.4], [0.5, 0.6], [0.7, 0.8]]);
            }
            other => panic!("not float2: {other:?}"),
        }
    }

    /// 0x0052C7D5..0x0052C7EF: the card's angles are its degrees times the double at 0x00AF14C0, rounded to a float.
    #[test]
    fn card_angles_are_degrees_times_the_exes_factor() {
        let mut c = card(false);
        c.degrees = [30.0, -75.0];
        let tree = baked(&[vec![leaf([0.0; 3], 0)]], [0.0, 0.0], &[c]);
        let turns = f32x4(&leaf_mesh(&tree, 0).unwrap(), ATTRIBUTE_TREE_LEAF);
        let a0 = (30.0f64 * RADIANS_PER_DEGREE) as f32;
        let a1 = (-75.0f64 * RADIANS_PER_DEGREE) as f32;
        for t in turns {
            assert_eq!(t[0].to_bits(), a0.to_bits());
            assert_eq!(t[1].to_bits(), a1.to_bits());
        }
    }

    /// 0x0052C68E: the angle index is the leaf's number modulo the leaf angle matrices.
    #[test]
    fn the_angle_index_is_the_leaf_number_modulo_the_angles() {
        let level: Vec<_> = (0..WIND_LEAF_ANGLES + 2).map(|_| leaf([0.0; 3], 0)).collect();
        let tree = baked(&[level], [0.0, 0.0], &[card(false)]);
        let turns = f32x4(&leaf_mesh(&tree, 0).unwrap(), ATTRIBUTE_TREE_LEAF);
        for (v, t) in turns.iter().enumerate() {
            assert_eq!(t[2], ((v / 4) % WIND_LEAF_ANGLES) as f32);
        }
        assert_eq!(turns[(WIND_LEAF_ANGLES + 1) * 4][2], 1.0);
    }

    /// 0x0052C672 with 0x0052C68E: the angle index counts every leaf, the skipped mesh-card leaves too.
    #[test]
    fn the_angle_index_counts_the_skipped_mesh_leaves() {
        let level = vec![leaf([0.0; 3], 1), leaf([0.0; 3], 1), leaf([0.0; 3], 0)];
        let tree = baked(&[level], [0.0, 0.0], &[card(false), card(true)]);
        let turns = f32x4(&leaf_mesh(&tree, 0).unwrap(), ATTRIBUTE_TREE_LEAF);
        assert_eq!(turns.len(), 4);
        assert!(turns.iter().all(|t| t[2] == 2.0));
    }

    /// 0x0052C81E..0x0052C86B: the wind is (matrix 0, weight 0, matrix 1, weight 1) of the leaf.
    #[test]
    fn the_wind_is_matrix_weight_matrix_weight() {
        let mut l = leaf([0.0; 3], 0);
        l.weights = [0.25, 0.75];
        l.matrices = [3, 5];
        let tree = baked(&[vec![l]], [0.0, 0.0], &[card(false)]);
        assert_eq!(
            f32x4(&leaf_mesh(&tree, 0).unwrap(), ATTRIBUTE_TREE_WIND),
            vec![[3.0, 0.25, 5.0, 0.75]; 4]
        );
    }

    /// 0x0052C5E9..0x0052C5FD: the rock and rustle scalars are SLeaf[0]'s two floats.
    #[test]
    fn the_leaf_scalars_are_the_rock_and_rustle() {
        let tree = baked(&[vec![leaf([0.0; 3], 0)]], [0.4, 1.5], &[card(false)]);
        assert_eq!(tree.leaf_scalars, [0.4, 1.5]);
    }

    /// UpdateBoundingSphere 0x0052E3B4: the box's max - min is taken before halving, so the size goes by the box's
    /// extent and not where it sits.
    #[test]
    fn the_size_takes_the_boxs_extent_not_its_place() {
        let centred = baked_in([-1.0, -2.0, -3.0], [1.0, 2.0, 3.0], &[], [0.0, 0.0], &[]);
        let moved = baked_in([9.0, 8.0, 10.0], [11.0, 12.0, 16.0], &[], [0.0, 0.0], &[]);
        assert_eq!(centred.half_extent, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(moved.half_extent, Vec3::new(1.0, 2.0, 3.0));
    }

    /// A leaf whose frame at corner 0 is tangent y, binormal z, normal x (its corners 1..3 have other normals).
    fn framed(centre: [f32; 3], card: u8) -> TestLeaf {
        TestLeaf {
            normals: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
            tangent: [0.0, 1.0, 0.0],
            binormal: [0.0, 0.0, 1.0],
            ..leaf(centre, card)
        }
    }

    /// A mesh of `n` vertices, vertex v at (v, 0, 0), as one triangle fan's list.
    fn numbered(n: u32) -> TestMesh {
        TestMesh {
            positions: (0..n).map(|v| [v as f32, 0.0, 0.0]).collect(),
            normals: vec![[0.0, 0.0, 1.0]; n as usize],
            uv: (0..n).map(|v| [v as f32 * 0.25, 1.0 - v as f32 * 0.25]).collect(),
            indices: (1..n - 1).flat_map(|v| [0, v, v + 1]).collect(),
        }
    }

    /// 0x0052C983, 0x0052C98B: only a leaf whose card has a mesh (more than 2 indices) is a leaf mesh; card leaves
    /// add nothing to it.
    #[test]
    fn only_mesh_card_leaves_are_drawn_as_meshes() {
        let level = vec![
            leaf([1.0, 0.0, 0.0], 0),
            leaf([2.0, 0.0, 0.0], 1),
            leaf([3.0, 0.0, 0.0], 0),
        ];
        let tree = baked(&[level], [0.0, 0.0], &[card(false), card(true)]);
        let mesh = leaf_solid_mesh(&tree, 0).unwrap();
        assert_eq!(f32x3(&mesh, ATTRIBUTE_TREE_CENTRE), vec![[2.0, 0.0, 0.0]; 3]);
        assert_eq!(indices(&mesh), vec![0, 1, 2]);
    }

    /// 0x0052C9D0..0x0052CB99: a mesh leaf adds one vertex per mesh vertex, in the mesh's order, after the leaves before.
    #[test]
    fn mesh_leaves_vertices_follow_in_leaf_order() {
        let mut first = leaf([0.0; 3], 0);
        first.tangent = [1.0, 0.0, 0.0];
        let mut second = leaf([10.0, 0.0, 0.0], 1);
        second.tangent = [1.0, 0.0, 0.0];
        let tree = baked(
            &[vec![first, second]],
            [0.0, 0.0],
            &[mesh_card(numbered(4)), mesh_card(numbered(3))],
        );
        let positions = f32x3(&leaf_solid_mesh(&tree, 0).unwrap(), Mesh::ATTRIBUTE_POSITION);
        let x: Vec<f32> = positions.iter().map(|p| p[0]).collect();
        assert_eq!(x, vec![0.0, 1.0, 2.0, 3.0, 10.0, 11.0, 12.0]);
    }

    /// 0x0052C9FE..0x0052CABE: the mesh's vertex and normal are set in the leaf's corner-0 frame (rows of tangent,
    /// binormal, normal), the vertex about the leaf's centre.
    #[test]
    fn positions_and_normals_are_set_in_the_leafs_frame_about_its_centre() {
        let m = TestMesh {
            positions: vec![[1.0, 2.0, 3.0], [0.0; 3], [0.0; 3]],
            normals: vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            uv: vec![[0.0; 2]; 3],
            indices: vec![0, 1, 2],
        };
        let tree = baked(&[vec![framed([10.0, 20.0, 30.0], 0)]], [0.0, 0.0], &[mesh_card(m)]);
        let mesh = leaf_solid_mesh(&tree, 0).unwrap();
        // x along the tangent (y), y along the binormal (z), z along the normal (x).
        assert_eq!(
            f32x3(&mesh, Mesh::ATTRIBUTE_POSITION),
            vec![[13.0, 21.0, 32.0], [10.0, 20.0, 30.0], [10.0, 20.0, 30.0]]
        );
        assert_eq!(
            f32x3(&mesh, Mesh::ATTRIBUTE_NORMAL),
            vec![[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]]
        );
    }

    /// 0x0052CA01, 0x0052CA35, 0x0052CA7B (leaf * 0x30: corner 0), 0x0052CABE: every vertex carries its leaf's corner-0
    /// tangent, binormal and normal, and its centre.
    #[test]
    fn every_vertex_carries_its_leafs_corner_0_frame_and_centre() {
        let tree = baked(&[vec![framed([4.0, 5.0, 6.0], 0)]], [0.0, 0.0], &[card(true)]);
        let mesh = leaf_solid_mesh(&tree, 0).unwrap();
        assert_eq!(f32x4(&mesh, Mesh::ATTRIBUTE_TANGENT), vec![[0.0, 1.0, 0.0, 1.0]; 3]);
        assert_eq!(f32x3(&mesh, ATTRIBUTE_TREE_B), vec![[0.0, 0.0, 1.0]; 3]);
        assert_eq!(f32x3(&mesh, ATTRIBUTE_TREE_N), vec![[1.0, 0.0, 0.0]; 3]);
        assert_eq!(f32x3(&mesh, ATTRIBUTE_TREE_CENTRE), vec![[4.0, 5.0, 6.0]; 3]);
    }

    /// 0x0052CAD1..0x0052CAE8: a vertex's texture coordinates are its mesh vertex's.
    #[test]
    fn each_mesh_vertex_takes_its_meshs_uv() {
        let tree = baked(&[vec![leaf([0.0; 3], 0)]], [0.0, 0.0], &[mesh_card(numbered(3))]);
        match leaf_solid_mesh(&tree, 0).unwrap().attribute(Mesh::ATTRIBUTE_UV_0) {
            Some(VertexAttributeValues::Float32x2(uv)) => {
                assert_eq!(*uv, vec![[0.0, 1.0], [0.25, 0.75], [0.5, 0.5]]);
            }
            other => panic!("not float2: {other:?}"),
        }
    }

    /// 0x0052C9B5: the angle index is the leaf's number in its level, card leaves counted, modulo the leaf angles.
    #[test]
    fn the_mesh_angle_index_is_the_leaf_number_modulo_the_angles() {
        let mut level: Vec<_> = (0..WIND_LEAF_ANGLES + 1).map(|_| leaf([0.0; 3], 0)).collect();
        level.push(leaf([0.0; 3], 1));
        level.push(leaf([0.0; 3], 1));
        let tree = baked(&[level], [0.0, 0.0], &[card(false), card(true)]);
        let turns = f32x4(&leaf_solid_mesh(&tree, 0).unwrap(), ATTRIBUTE_TREE_LEAF);
        let angles: Vec<f32> = turns.iter().map(|t| t[2]).collect();
        let (a, b) = (
            ((WIND_LEAF_ANGLES + 1) % WIND_LEAF_ANGLES) as f32,
            ((WIND_LEAF_ANGLES + 2) % WIND_LEAF_ANGLES) as f32,
        );
        assert_eq!(angles, vec![a, a, a, b, b, b]);
    }

    /// 0x0052CB18..0x0052CB70: a mesh vertex's wind is the leaf's (matrix 0, weight 0, matrix 1, weight 1).
    #[test]
    fn the_mesh_wind_is_matrix_weight_matrix_weight() {
        let mut l = leaf([0.0; 3], 0);
        l.weights = [0.25, 0.75];
        l.matrices = [3, 5];
        let tree = baked(&[vec![l]], [0.0, 0.0], &[card(true)]);
        assert_eq!(
            f32x4(&leaf_solid_mesh(&tree, 0).unwrap(), ATTRIBUTE_TREE_WIND),
            vec![[3.0, 0.25, 5.0, 0.75]; 3]
        );
    }

    /// 0x0052CBA3..0x0052CBF0: a leaf's mesh indices are offset by its first vertex, in leaf order, as one list.
    #[test]
    fn mesh_indices_are_offset_by_the_leafs_first_vertex() {
        let level = vec![leaf([0.0; 3], 0), leaf([0.0; 3], 2), leaf([0.0; 3], 1)];
        let tree = baked(
            &[level],
            [0.0, 0.0],
            &[mesh_card(numbered(4)), mesh_card(numbered(3)), card(false)],
        );
        assert_eq!(
            indices(&leaf_solid_mesh(&tree, 0).unwrap()),
            vec![0, 1, 2, 0, 2, 3, 4, 5, 6]
        );
    }

    /// 0x0052C940, 0x0052CC33: each leaf level of detail is filled from its own leaves.
    #[test]
    fn each_leaf_level_is_its_own_leaf_mesh() {
        let tree = baked(
            &[
                vec![leaf([1.0, 0.0, 0.0], 0)],
                vec![leaf([2.0, 0.0, 0.0], 0), leaf([3.0, 0.0, 0.0], 0)],
            ],
            [0.0, 0.0],
            &[card(true)],
        );
        let centres = |l| f32x3(&leaf_solid_mesh(&tree, l).unwrap(), ATTRIBUTE_TREE_CENTRE);
        assert_eq!(centres(0), vec![[1.0, 0.0, 0.0]; 3]);
        assert_eq!(centres(1)[..3], [[2.0, 0.0, 0.0]; 3]);
        assert_eq!(centres(1)[3..], [[3.0, 0.0, 0.0]; 3]);
    }

    /// 0x0052C8E9, 0x0052C95B: a level with no mesh leaves, or no leaves, or past the levels, has no leaf mesh.
    #[test]
    fn a_level_without_mesh_leaves_has_no_leaf_mesh() {
        let tree = baked(&[vec![leaf([0.0; 3], 0)], vec![]], [0.0, 0.0], &[card(false)]);
        assert!(leaf_solid_mesh(&tree, 0).is_none());
        assert!(leaf_solid_mesh(&tree, 1).is_none());
        assert!(leaf_solid_mesh(&tree, 2).is_none());
    }

    /// A tree's parts in the given slots, each with a material of its own at `variant.w` 1, under the cutoff `cutoff`.
    fn cut_tree(cutoff: f32, cut_away: bool, slots: &[super::LodSlot]) -> (World, Vec<Entity>) {
        use super::{DaoTree, LodSlot, PathMaterials, TreeLevels, TreeLod, TreePart, Vanilla};
        let mut world = World::new();
        world.insert_resource(crate::camera::cutoff::SceneCutoff(cutoff));
        world.init_resource::<Assets<DaoTree>>();
        let levels = std::sync::Arc::new(TreeLevels {
            lods: Vec::new(),
            branches: Vec::new(),
            fronds: Vec::new(),
            leaves: Vec::new(),
            leaf_meshes: Vec::new(),
            billboard: None,
            cut_away,
        });
        let mut parts = Vec::new();
        for &slot in slots {
            let part = match slot {
                LodSlot::Branch => TreePart::Branch,
                LodSlot::Frond => TreePart::Frond,
                LodSlot::Leaf(_) => TreePart::Leaf,
                LodSlot::LeafMesh(_) => TreePart::LeafMesh,
                LodSlot::Billboard => TreePart::Billboard,
            };
            let mut material = DaoTree {
                params: default(),
                diffuse: default(),
                normal_map: default(),
                wind: default(),
            };
            material.params.variant.x = part as u8 as f32;
            let handle = world.resource_mut::<Assets<DaoTree>>().add(material);
            parts.push(
                world
                    .spawn((
                        TreeLod {
                            near2: 0.0,
                            far2: 0.0,
                            wind: 0,
                            slot,
                            levels: levels.clone(),
                        },
                        PathMaterials {
                            vanilla: Vanilla::Tree(handle),
                            instance: None,
                        },
                    ))
                    .id(),
            );
        }
        (world, parts)
    }

    /// g_fAlphaMultiplier each part's material is drawn at after the cut fade.
    fn faded_alpha(world: &mut World, parts: &[Entity]) -> Vec<f32> {
        use bevy::ecs::system::RunSystemOnce;
        world.run_system_once(super::tree_cut_fade).unwrap();
        parts
            .iter()
            .map(|&p| match &world.get::<super::PathMaterials>(p).unwrap().vanilla {
                super::Vanilla::Tree(h) => {
                    world
                        .resource::<Assets<super::DaoTree>>()
                        .get(h)
                        .unwrap()
                        .params
                        .variant
                        .w
                }
                _ => panic!("a tree material"),
            })
            .collect()
    }

    /// CreateMaterials (0x0052D870) makes one material for each of the four parts (SPT_Branch, SPT_Fronds,
    /// SPT_LeafCards, SPT_LeafMeshes) and gives each the mode-2 override, which `DrawFadedInstances` (0x00534CF0) turns
    /// on for kinds 1, 2, 4 and 8: every part of a cut-away tree is drawn at the cut alpha, its branches too.
    #[test]
    fn create_materials_0x0052d870_every_part_of_a_cut_away_tree_fades_the_branch_too() {
        use super::LodSlot;
        let slots = [
            LodSlot::Branch,
            LodSlot::Frond,
            LodSlot::Leaf(0),
            LodSlot::Leaf(1),
            LodSlot::LeafMesh(0),
            LodSlot::LeafMesh(1),
        ];
        let (mut world, parts) = cut_tree(0.5, true, &slots);
        assert_eq!(faded_alpha(&mut world, &parts), vec![0.5; slots.len()]);
    }

    /// The faded branch takes the same floor as the rest (`UpdateAlphaMultiplier` 0x0052CC60, 0.12 at 0x00AF6E98):
    /// the override is the same on all four materials.
    #[test]
    fn create_materials_0x0052d870_the_branch_fades_to_the_same_floor_as_the_leaves() {
        use super::{LodSlot, cut_alpha};
        let (mut world, parts) = cut_tree(0.0, true, &[LodSlot::Branch, LodSlot::Frond]);
        assert_eq!(faded_alpha(&mut world, &parts), vec![cut_alpha(0.0); 2]);
    }

    /// Only the faded draw turns the override on: a tree that is not cut away, and a cut-away tree while the cutoff is
    /// 1, keep g_fAlphaMultiplier 1 on every part, so each is drawn under its own state.
    #[test]
    fn create_materials_0x0052d870_outside_the_faded_draw_every_part_keeps_alpha_one() {
        use super::LodSlot;
        let slots = [LodSlot::Branch, LodSlot::Frond, LodSlot::Leaf(0), LodSlot::LeafMesh(0)];
        let (mut world, parts) = cut_tree(0.5, false, &slots);
        assert_eq!(faded_alpha(&mut world, &parts), vec![1.0; 4]);
        let (mut world, parts) = cut_tree(1.0, true, &slots);
        assert_eq!(faded_alpha(&mut world, &parts), vec![1.0; 4]);
    }

    /// `SOSMRenderFadedSpeedTrees::Execute` (0x0046F590) draws the faded trees in the main view (`DrawFadedInstances`
    /// 0x00534CF0): below a cutoff of 1, a cut-away tree's four kinds are drawn at max(cutoff, 0.12) (0x00AF6E98), not
    /// hidden, and its billboard is not among them.
    #[test]
    fn sosm_render_faded_speed_trees_execute_0x0046f590_draws_the_cut_away_tree_faded() {
        use super::LodSlot;
        let slots = [
            LodSlot::Branch,
            LodSlot::Frond,
            LodSlot::Leaf(0),
            LodSlot::LeafMesh(0),
            LodSlot::Billboard,
        ];
        let (mut world, parts) = cut_tree(0.5, true, &slots);
        assert_eq!(faded_alpha(&mut world, &parts), vec![0.5, 0.5, 0.5, 0.5, 1.0]);
        let (mut world, parts) = cut_tree(0.05, true, &slots);
        assert_eq!(faded_alpha(&mut world, &parts), vec![0.12, 0.12, 0.12, 0.12, 1.0]);
    }

    /// The group runs every frame with the cutoff of that frame (0x00BF73FC): when the cutoff moves, the faded draw
    /// takes the new alpha, and back at 1 the tree is drawn whole again.
    #[test]
    fn sosm_render_faded_speed_trees_execute_0x0046f590_follows_the_cutoff_each_frame() {
        use super::LodSlot;
        let (mut world, parts) = cut_tree(0.5, true, &[LodSlot::Leaf(0)]);
        assert_eq!(faded_alpha(&mut world, &parts), vec![0.5]);
        world.resource_mut::<crate::camera::cutoff::SceneCutoff>().0 = 0.25;
        assert_eq!(faded_alpha(&mut world, &parts), vec![0.25]);
        world.resource_mut::<crate::camera::cutoff::SceneCutoff>().0 = 1.0;
        assert_eq!(faded_alpha(&mut world, &parts), vec![1.0]);
    }

    /// The billboards are none of the four materials CreateMaterials overrides, and not a kind `DrawFadedInstances`
    /// draws: a cut-away tree's billboard is not faded.
    #[test]
    fn create_materials_0x0052d870_the_billboard_has_no_fade_override() {
        use super::LodSlot;
        let (mut world, parts) = cut_tree(0.5, true, &[LodSlot::Billboard, LodSlot::Branch]);
        assert_eq!(faded_alpha(&mut world, &parts), vec![1.0, 0.5]);
    }

    /// A part whose material was not made (0x0052D8F0, 0x0052D9C8, 0x0052DA89, 0x0052DBBB: no material, no override)
    /// is given no fade, and the others of the tree are faded as before.
    #[test]
    fn create_materials_0x0052d870_a_part_without_a_material_gets_no_override() {
        use super::{LodSlot, PathMaterials, Vanilla};
        use bevy::ecs::system::RunSystemOnce;
        let (mut world, parts) = cut_tree(0.5, true, &[LodSlot::Branch, LodSlot::Frond]);
        let missing = match &world.get::<PathMaterials>(parts[0]).unwrap().vanilla {
            Vanilla::Tree(h) => h.clone(),
            _ => unreachable!(),
        };
        world.resource_mut::<Assets<super::DaoTree>>().remove(&missing);
        world.run_system_once(super::tree_cut_fade).unwrap();
        assert!(world.resource::<Assets<super::DaoTree>>().get(&missing).is_none());
        assert_eq!(faded_alpha(&mut world, &parts[1..]), vec![0.5]);
    }

    /// 0x0053136A..0x00531387: g_vLeafAngleScalars is (rock, rustle, 0, 0).
    #[test]
    fn the_leaf_angle_scalars_are_rock_rustle_0_0() {
        use super::{TreeAssets, tree_materials};
        use crate::render::material::{tree::DaoTree, tree::TreePart};
        use crate::render::render_path::{AreaLook, Vanilla};
        let mut meshes = Assets::<Mesh>::default();
        let mut trees = Assets::<DaoTree>::default();
        let mut image = |_: &str, _: bool| None;
        let assets = TreeAssets {
            meshes: &mut meshes,
            trees: &mut trees,
            image: &mut image,
            flat_normal: Handle::default(),
            wind: Handle::default(),
        };
        let materials = tree_materials(
            TreePart::Leaf,
            "",
            "",
            Vec4::ONE,
            None,
            [0.4, 1.5],
            &AreaLook::default(),
            &mut { assets },
        );
        let Vanilla::Tree(handle) = materials.vanilla else {
            panic!("not a tree material");
        };
        assert_eq!(
            trees.get(&handle).unwrap().params.leaf_scalars,
            Vec4::new(0.4, 1.5, 0.0, 0.0)
        );
    }

    #[test]
    fn wind_table() {
        use super::{still_wind, wind_image, wind_vertices};
        let wind = wind_vertices(&[[0.25, 0.5]], &[3, 5]);
        assert_eq!(wind, vec![[3.0, 0.25, 5.0, 0.5]]);
        // A file of the wrong size or version is no table.
        assert!(wind_image(b"PWND").is_none());
        let still = still_wind();
        assert_eq!(still.texture_descriptor.size.depth_or_array_layers, 5);
    }

    /// A PWND file of five winds and `samples` samples whose texel `t` of sample `s` in wind `k` holds the floats
    /// (1000 k + 100 s + t, .1, .2, .3) offset per component, so that every row tells where it came from.
    fn pwnd(samples: u32) -> Vec<u8> {
        let mut bytes = b"PWND".to_vec();
        for word in [1u32, 5, samples, super::WIND_TEXELS] {
            bytes.extend(word.to_le_bytes());
        }
        for k in 0..5 {
            for s in 0..samples {
                for t in 0..super::WIND_TEXELS {
                    let base = (1000 * k + 100 * s + t) as f32;
                    for c in 0..4 {
                        bytes.extend((base + c as f32 / 10.0).to_le_bytes());
                    }
                }
            }
        }
        bytes
    }

    /// The float4 at (texel, sample, wind) of a wind table.
    fn texel(image: &Image, texel: u32, sample: u32, wind: u32) -> [f32; 4] {
        let size = image.texture_descriptor.size;
        let data = image.data.as_deref().expect("the table's bytes");
        let at = (((wind * size.height + sample) * size.width + texel) * 16) as usize;
        let mut v = [0f32; 4];
        for (c, value) in v.iter_mut().enumerate() {
            let b = &data[at + c * 4..at + c * 4 + 4];
            *value = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        }
        v
    }

    #[test]
    fn wind_matrices_are_28_float4() {
        // GetInstanceWindMatrices 0x00534E80 reports 0x1c0 bytes on every path: 28 float4, four rows a matrix.
        use super::{WIND_TEXELS, still_wind, wind_image};
        assert_eq!(WIND_TEXELS * 16, 0x1c0);
        let table = wind_image(&pwnd(3)).expect("a well-formed table");
        assert_eq!(table.texture_descriptor.size.width, 28);
        assert_eq!(still_wind().texture_descriptor.size.width, 28);
    }

    #[test]
    fn instance_takes_its_wind_slot() {
        // With no wind of its own the instance reads the library's array for its slot k (+0x128, the counter mod 5,
        // 0x00531D00): the tag carries k, and the table's layer k is that wind's matrices.
        use super::{wind_image, wind_tag};
        let table = wind_image(&pwnd(1)).expect("a well-formed table");
        for counter in 0..12u32 {
            let k = (wind_tag(counter, 0) >> 16) & 7;
            assert_eq!(k, counter % 5);
            for t in 0..24 {
                assert_eq!(texel(&table, t, 0, k)[0], (1000 * k + t) as f32);
            }
        }
    }

    #[test]
    fn no_slot_array_still_gives_a_whole_table() {
        // An empty or missing array still answers with 0x1c0 bytes (s_default 0x00C30438 at 0x0053524C): a file that
        // is not a table is no table, and the still wind stands in, whole, for all five slots.
        use super::{still_wind, wind_image};
        assert!(wind_image(b"").is_none());
        assert!(wind_image(&pwnd(0)).is_none());
        let mut short = pwnd(2);
        short.truncate(short.len() - 16);
        assert!(wind_image(&short).is_none());
        let still = still_wind();
        let size = still.texture_descriptor.size;
        assert_eq!((size.width, size.height, size.depth_or_array_layers), (28, 1, 5));
    }

    #[test]
    fn matrix_m_is_rows_4m_to_4m_plus_3() {
        // Matrix m's 16 floats, row by row as stored, are rows 4m..4m+3 (0x00534F2F..0x00535048), every component
        // kept.
        use super::wind_image;
        let table = wind_image(&pwnd(1)).expect("a well-formed table");
        for k in 0..5 {
            for m in 0..6 {
                for r in 0..4 {
                    let row = 4 * m + r;
                    let base = (1000 * k + row) as f32;
                    assert_eq!(texel(&table, row, 0, k), [base, base + 0.1, base + 0.2, base + 0.3]);
                }
            }
        }
    }

    #[test]
    fn matrices_past_the_winds_are_the_identity() {
        // Every matrix the wind does not give is the identity, rows (1,0,0,0) (0,1,0,0) (0,0,1,0) (0,0,0,1)
        // (0x00535052..0x005351A4): with no wind, none is given.
        use super::still_wind;
        let still = still_wind();
        for k in 0..5 {
            for m in 0..6 {
                for r in 0..4 {
                    let mut row = [0.0; 4];
                    row[r as usize] = 1.0;
                    assert_eq!(texel(&still, 4 * m + r, 0, k), row);
                }
            }
        }
    }

    #[test]
    fn each_sample_is_a_whole_set_of_rows() {
        // Each call rewrites all 28 rows in place (0x00534F03): a sample's rows are its own, none carried from
        // the one before.
        use super::wind_image;
        let table = wind_image(&pwnd(3)).expect("a well-formed table");
        assert_eq!(table.texture_descriptor.size.height, 3);
        for s in 0..3 {
            for t in 0..24 {
                assert_eq!(texel(&table, t, s, 2)[0], (2000 + 100 * s + t) as f32);
            }
        }
    }

    fn sample(branch: i32, alpha: f32, fade: f32) -> LodValues {
        LodValues {
            branch,
            branch_alpha: alpha,
            billboard_fade: fade,
            ..LodValues::default()
        }
    }

    #[test]
    fn levels_between_samples() {
        // Samples at L = 0.25, 0.5, 0.75 and 1.
        let samples = [
            sample(1, 200.0, 0.5),
            sample(1, 100.0, 0.0),
            sample(0, 84.0, 0.0),
            sample(0, 84.0, 0.0),
        ];
        // Below the first sample, the first.
        assert_eq!(LodValues::at(&samples, 0.1), samples[0]);
        // Between two of one level, the alphas and fade linearly.
        let between = LodValues::at(&samples, 0.375);
        assert_eq!(between.branch, 1);
        assert!((between.branch_alpha - 150.0).abs() < 1e-3);
        assert!((between.billboard_fade - 0.25).abs() < 1e-3);
        // Across a change of level, the nearer sample.
        assert_eq!(LodValues::at(&samples, 0.55), samples[1]);
        assert_eq!(LodValues::at(&samples, 0.7), samples[2]);
        assert_eq!(LodValues::at(&samples, 1.0), samples[3]);
        assert_eq!(LodValues::at(&[], 0.5), LodValues::default());
    }

    /// A tree of three meshes for each part and one GetLodValues sample, which every level above 0 gives.
    fn levels(values: LodValues) -> (TreeLevels, Assets<Mesh>) {
        let mut assets = Assets::<Mesh>::default();
        let three = |assets: &mut Assets<Mesh>| -> Vec<Option<Handle<Mesh>>> {
            (0..3)
                .map(|_| {
                    Some(assets.add(Mesh::new(
                        PrimitiveTopology::TriangleList,
                        RenderAssetUsages::RENDER_WORLD,
                    )))
                })
                .collect()
        };
        let tree = TreeLevels {
            lods: vec![values],
            branches: three(&mut assets),
            fronds: three(&mut assets),
            leaves: three(&mut assets),
            leaf_meshes: three(&mut assets),
            billboard: Some(assets.add(Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::RENDER_WORLD,
            ))),
            cut_away: false,
        };
        (tree, assets)
    }

    /// 0x0052CD6D..0x0052CD7E: at a level of 0 or below the billboard is drawn wholly in, whatever GetLodValues'
    /// fade.
    #[test]
    fn at_zero_or_below_the_billboard_is_drawn_at_fade_1() {
        let (tree, _assets) = levels(LodValues::default());
        let billboard = tree.billboard.as_ref().unwrap();
        assert_eq!(tree.part(LodSlot::Billboard, 0.0), Some((billboard, 1.0)));
        assert_eq!(tree.part(LodSlot::Billboard, -0.5), Some((billboard, 1.0)));
        // Above 0 GetLodValues' fade of 0 holds: not drawn.
        assert_eq!(tree.part(LodSlot::Billboard, 0.5), None);
    }

    /// 0x0052CE1A..0x0052CE3A: above 0 the fade is GetLodValues', and the billboard is drawn only where it is above 0.
    #[test]
    fn above_zero_the_billboard_takes_the_fade_and_is_drawn_only_above_0() {
        let fade = |f: f32| {
            let (tree, _assets) = levels(LodValues {
                billboard_fade: f,
                ..LodValues::default()
            });
            tree.part(LodSlot::Billboard, 0.5).map(|(_, f)| f)
        };
        assert_eq!(fade(0.4), Some(0.4));
        assert_eq!(fade(1.0), Some(1.0));
        assert_eq!(fade(0.0), None);
        assert_eq!(fade(-0.25), None);
    }

    /// 0x0052CDBC..0x0052CDD7: the fronds' level is one less than GetLodValues', 0 at least.
    #[test]
    fn the_frond_level_is_one_less_and_0_at_least() {
        for (given, drawn) in [(2, 1), (1, 0), (0, 0), (-3, 0)] {
            let (tree, _assets) = levels(LodValues {
                frond: given,
                ..LodValues::default()
            });
            let (mesh, _) = tree
                .part(LodSlot::Frond, 0.5)
                .expect("a frond level of 0 or more is drawn");
            assert_eq!(Some(mesh), tree.fronds[drawn].as_ref(), "GetLodValues' {given}");
        }
    }

    /// 0x0052CDAE, 0x0052CDCC: the branches' level and alpha are GetLodValues' own.
    #[test]
    fn the_branch_level_and_alpha_are_get_lod_values_own() {
        let (tree, _assets) = levels(LodValues {
            branch: 1,
            branch_alpha: 120.0,
            ..LodValues::default()
        });
        assert_eq!(
            tree.part(LodSlot::Branch, 0.5),
            Some((tree.branches[1].as_ref().unwrap(), 120.0 / 255.0))
        );
    }

    /// 0x0052CDBF: the fronds' alpha is GetLodValues' own, stored whatever the leaf levels.
    #[test]
    fn the_frond_alpha_is_get_lod_values_own_whatever_the_leaves() {
        let (tree, _assets) = levels(LodValues {
            frond: 1,
            frond_alpha: 200.0,
            leaves: [-1, -1],
            leaf_alphas: [90.0, 90.0],
            ..LodValues::default()
        });
        assert_eq!(
            tree.part(LodSlot::Frond, 0.5),
            Some((tree.fronds[0].as_ref().unwrap(), 200.0 / 255.0))
        );
    }

    /// 0x0052CDDA..0x0052CE14: a negative leaf level is -1, not drawn; one of 0 or more is kept with its own alpha,
    /// each of the two on its own.
    #[test]
    fn a_negative_leaf_level_is_not_drawn_and_another_keeps_its_alpha() {
        let (tree, _assets) = levels(LodValues {
            leaves: [-2, 0],
            leaf_alphas: [90.0, 150.0],
            ..LodValues::default()
        });
        assert_eq!(tree.part(LodSlot::Leaf(0), 0.5), None);
        assert_eq!(tree.part(LodSlot::LeafMesh(0), 0.5), None);
        assert_eq!(
            tree.part(LodSlot::Leaf(1), 0.5),
            Some((tree.leaves[0].as_ref().unwrap(), 150.0 / 255.0))
        );
        assert_eq!(
            tree.part(LodSlot::LeafMesh(1), 0.5),
            Some((tree.leaf_meshes[0].as_ref().unwrap(), 150.0 / 255.0))
        );
        let (swapped, _assets) = levels(LodValues {
            leaves: [2, -1],
            leaf_alphas: [90.0, 150.0],
            ..LodValues::default()
        });
        assert_eq!(
            swapped.part(LodSlot::Leaf(0), 0.5),
            Some((swapped.leaves[2].as_ref().unwrap(), 90.0 / 255.0))
        );
        assert_eq!(swapped.part(LodSlot::Leaf(1), 0.5), None);
    }

    /// 0x0052CD78 with its caller 0x00536010: at a level of 0 the billboard alone is drawn; the geometry, whose levels
    /// SetLod leaves as they were, is not, nor anywhere below 0.001.
    #[test]
    fn at_zero_the_geometry_is_not_drawn_beside_the_billboard() {
        let (tree, _assets) = levels(LodValues {
            branch: 0,
            frond: 1,
            leaves: [0, 0],
            ..LodValues::default()
        });
        for level in [0.0, 0.0005] {
            for slot in [
                LodSlot::Branch,
                LodSlot::Frond,
                LodSlot::Leaf(0),
                LodSlot::Leaf(1),
                LodSlot::LeafMesh(0),
            ] {
                assert_eq!(tree.part(slot, level), None, "{slot:?} at {level}");
            }
        }
        assert!(tree.part(LodSlot::Branch, 0.001).is_some());
    }

    /// 0x0052DE4C and 0x0052DEFE: both leaf levels are drawn, each at its own level with its own alpha.
    #[test]
    fn both_leaf_levels_are_drawn_each_with_its_own_level_and_alpha() {
        let (tree, _assets) = levels(LodValues {
            leaves: [1, 2],
            leaf_alphas: [100.0, 200.0],
            ..LodValues::default()
        });
        assert_eq!(
            tree.part(LodSlot::Leaf(0), 0.5),
            Some((tree.leaves[1].as_ref().unwrap(), 100.0 / 255.0))
        );
        assert_eq!(
            tree.part(LodSlot::Leaf(1), 0.5),
            Some((tree.leaves[2].as_ref().unwrap(), 200.0 / 255.0))
        );
    }

    /// 0x0052CE80 (kinds 4 and 8 alike): the leaf meshes take the same two slots' levels and alphas as the cards.
    #[test]
    fn leaf_meshes_take_the_leaf_cards_slots() {
        let (tree, _assets) = levels(LodValues {
            leaves: [1, 0],
            leaf_alphas: [100.0, 200.0],
            ..LodValues::default()
        });
        assert_eq!(
            tree.part(LodSlot::LeafMesh(0), 0.5),
            Some((tree.leaf_meshes[1].as_ref().unwrap(), 100.0 / 255.0))
        );
        assert_eq!(
            tree.part(LodSlot::LeafMesh(1), 0.5),
            Some((tree.leaf_meshes[0].as_ref().unwrap(), 200.0 / 255.0))
        );
    }

    /// 0x0052DE5E..0x0052DE65, 0x0052DF10..0x0052DF14: a level at or past the meshes' count is the last.
    #[test]
    fn a_leaf_level_past_the_last_is_the_last() {
        let (tree, _assets) = levels(LodValues {
            leaves: [3, 9],
            leaf_alphas: [84.0, 84.0],
            ..LodValues::default()
        });
        let last = tree.leaves[2].as_ref().unwrap();
        assert_eq!(tree.part(LodSlot::Leaf(0), 0.5).map(|(m, _)| m), Some(last));
        assert_eq!(tree.part(LodSlot::Leaf(1), 0.5).map(|(m, _)| m), Some(last));
        assert_eq!(
            tree.part(LodSlot::LeafMesh(1), 0.5).map(|(m, _)| m),
            tree.leaf_meshes[2].as_ref()
        );
    }

    /// 0x0052DE69, 0x0052DF17: a level of -1 or below is not drawn.
    #[test]
    fn a_leaf_level_below_0_is_not_drawn() {
        let (tree, _assets) = levels(LodValues {
            leaves: [-1, -7],
            leaf_alphas: [84.0, 84.0],
            ..LodValues::default()
        });
        for slot in [
            LodSlot::Leaf(0),
            LodSlot::Leaf(1),
            LodSlot::LeafMesh(0),
            LodSlot::LeafMesh(1),
        ] {
            assert_eq!(tree.part(slot, 0.5), None, "{slot:?}");
        }
    }

    /// 0x0052DE82, 0x0052DF2F: a level whose mesh is none is not drawn; the other slot still is.
    #[test]
    fn a_level_without_a_mesh_is_not_drawn() {
        let (mut tree, _assets) = levels(LodValues {
            leaves: [1, 0],
            leaf_alphas: [84.0, 84.0],
            ..LodValues::default()
        });
        tree.leaves[1] = None;
        assert_eq!(tree.part(LodSlot::Leaf(0), 0.5), None);
        assert!(tree.part(LodSlot::Leaf(1), 0.5).is_some());
    }

    /// 0x0052CEA2, 0x0052DE94, 0x0052DEB0: the reference is alpha / 255 stored as a float, times 255, truncated; every
    /// whole alpha comes back whole (a whole number over 255 always rounds up to a float), a part one is cut.
    #[test]
    fn the_alpha_reference_is_alpha_over_255_as_a_float_times_255_truncated() {
        use paragon_core::rendering::tree_lod::{ALPHA_REF_SCALE, draw_leaf_instance_alpha_ref};
        for a in 0..=255u8 {
            assert_eq!(draw_leaf_instance_alpha_ref(f32::from(a)), f32::from(a), "{a}");
        }
        assert_eq!(draw_leaf_instance_alpha_ref(126.5), 126.0);
        assert_eq!(draw_leaf_instance_alpha_ref(84.99), 84.0);
        let (tree, _assets) = levels(LodValues {
            leaves: [0, 0],
            leaf_alphas: [126.5, 254.9],
            ..LodValues::default()
        });
        assert_eq!(
            tree.part(LodSlot::Leaf(0), 0.5).map(|(_, r)| r),
            Some(126.0 / ALPHA_REF_SCALE as f32)
        );
        assert_eq!(
            tree.part(LodSlot::Leaf(1), 0.5).map(|(_, r)| r),
            Some(254.0 / ALPHA_REF_SCALE as f32)
        );
    }

    /// Distinct meshes for a part's levels: `Some` where `drawn`, a missing mesh where not.
    fn meshes(assets: &mut Assets<Mesh>, drawn: &[bool]) -> Vec<Option<Handle<Mesh>>> {
        use bevy::asset::RenderAssetUsages;
        use bevy::mesh::PrimitiveTopology;
        drawn
            .iter()
            .map(|d| {
                d.then(|| {
                    assets.add(Mesh::new(
                        PrimitiveTopology::TriangleList,
                        RenderAssetUsages::RENDER_WORLD,
                    ))
                })
            })
            .collect()
    }

    /// A tree whose one GetLodValues sample is `values`, with the given parts' meshes.
    fn tree(
        values: LodValues,
        branches: Vec<Option<Handle<Mesh>>>,
        fronds: Vec<Option<Handle<Mesh>>>,
    ) -> super::TreeLevels {
        super::TreeLevels {
            lods: vec![values],
            branches,
            fronds,
            leaves: Vec::new(),
            leaf_meshes: Vec::new(),
            billboard: None,
            cut_away: false,
        }
    }

    #[test]
    fn leaves_draw_each_leaf_level_with_its_own_alpha() {
        // Kinds 4 and 8 go to DrawLeafInstance (0x0052DE10): each of the two leaf levels draws its own mesh with its
        // own alpha reference, cards and leaf meshes alike.
        use super::{LodSlot, TreeLevels};
        let mut assets = Assets::<Mesh>::default();
        let leaves = meshes(&mut assets, &[true, true, true]);
        let solid = meshes(&mut assets, &[true, true, true]);
        let values = LodValues {
            leaves: [2, 0],
            leaf_alphas: [100.0, 200.0],
            ..LodValues::default()
        };
        let levels = TreeLevels {
            leaves: leaves.clone(),
            leaf_meshes: solid.clone(),
            ..tree(values, Vec::new(), Vec::new())
        };
        for (k, at, alpha) in [(0, 2, 100.0), (1, 0, 200.0)] {
            let (mesh, value) = levels.part(LodSlot::Leaf(k), 1.0).expect("a leaf level is drawn");
            assert_eq!(Some(mesh), leaves[at].as_ref());
            assert_eq!(
                value,
                paragon_core::rendering::tree_lod::draw_leaf_instance_alpha_ref(alpha)
                    / paragon_core::rendering::tree_lod::ALPHA_REF_SCALE as f32
            );
            let (mesh, value) = levels
                .part(LodSlot::LeafMesh(k), 1.0)
                .expect("a leaf mesh level is drawn");
            assert_eq!(Some(mesh), solid[at].as_ref());
            assert_eq!(
                value,
                paragon_core::rendering::tree_lod::draw_leaf_instance_alpha_ref(alpha)
                    / paragon_core::rendering::tree_lod::ALPHA_REF_SCALE as f32
            );
        }
    }

    #[test]
    fn no_geometry_draws_nothing() {
        // With no current geometry (+0xBA0 0) the instance's part is not drawn.
        use super::LodSlot;
        let levels = tree(sample(0, 84.0, 0.0), Vec::new(), Vec::new());
        assert!(levels.part(LodSlot::Branch, 1.0).is_none());
        assert!(levels.part(LodSlot::Frond, 1.0).is_none());
    }

    #[test]
    fn level_past_the_last_draws_the_last() {
        // GetKindLod's level, clamped to count - 1 (0x00530CAC); the fronds' is SetLod's, GetLodValues' less one,
        // 0 at least (0x0052CDBC).
        use super::LodSlot;
        let mut assets = Assets::<Mesh>::default();
        let branches = meshes(&mut assets, &[true, true, true]);
        let fronds = meshes(&mut assets, &[true, true, true]);
        for (branch, frond, want_branch, want_frond) in [(1, 2, 1, 1), (5, 9, 2, 2), (0, 0, 0, 0), (2, 1, 2, 0)] {
            let values = LodValues {
                branch,
                frond,
                ..LodValues::default()
            };
            let levels = tree(values, branches.clone(), fronds.clone());
            let (mesh, _) = levels.part(LodSlot::Branch, 1.0).expect("the branch is drawn");
            assert_eq!(Some(mesh), branches[want_branch].as_ref());
            let (mesh, _) = levels.part(LodSlot::Frond, 1.0).expect("the frond is drawn");
            assert_eq!(Some(mesh), fronds[want_frond].as_ref());
        }
    }

    #[test]
    fn negative_level_or_missing_mesh_draws_nothing() {
        // A level below 0 (0x00530CC6) is not drawn, nor a null mesh at the level (0x00530CDA).
        use super::LodSlot;
        let mut assets = Assets::<Mesh>::default();
        let branches = meshes(&mut assets, &[true, false]);
        let levels = tree(sample(-1, 84.0, 0.0), branches.clone(), Vec::new());
        assert!(levels.part(LodSlot::Branch, 1.0).is_none());
        let levels = tree(sample(1, 84.0, 0.0), branches.clone(), Vec::new());
        assert!(levels.part(LodSlot::Branch, 1.0).is_none());
        let levels = tree(sample(0, 84.0, 0.0), branches, Vec::new());
        assert!(levels.part(LodSlot::Branch, 1.0).is_some());
    }

    #[test]
    fn frond_alpha_reference_is_the_stored_float_times_255_truncated() {
        // State 9 is GetKindLod's alpha / 255 stored as a float (0x0052CEC0), × 255 (0x00AF6EA8), chopped (0x00530D53).
        use super::{ALPHA_REF_SCALE, LodSlot};
        let mut assets = Assets::<Mesh>::default();
        let fronds = meshes(&mut assets, &[true]);
        let reference = |alpha: f32| {
            let values = LodValues {
                frond: 1,
                frond_alpha: alpha,
                ..LodValues::default()
            };
            let levels = tree(values, Vec::new(), fronds.clone());
            let (_, value) = levels.part(LodSlot::Frond, 1.0).expect("the frond is drawn");
            value
        };
        assert_eq!(reference(126.5), 126.0 / ALPHA_REF_SCALE as f32);
        assert_eq!(reference(126.99), 126.0 / ALPHA_REF_SCALE as f32);
        // A byte whose stored float falls short of it gives the byte below; the truncation is the rule either way.
        for byte in 0..=255u32 {
            let stored = (f64::from(byte) / ALPHA_REF_SCALE) as f32;
            let want = if f64::from(stored) * ALPHA_REF_SCALE < f64::from(byte) {
                byte - 1
            } else {
                byte
            };
            assert_eq!(
                reference(byte as f32),
                want as f32 / ALPHA_REF_SCALE as f32,
                "alpha {byte}"
            );
        }
    }

    #[test]
    fn branches_are_not_cut_by_an_alpha_reference() {
        // Kind 1 sets no state 9 (only kind 2 does, 0x00530D2D): the branch material is not alpha tested, the fronds'
        // is, by the instance's reference.
        use super::{OPAQUE_ALPHA, TreeAssets, tree_materials};
        use crate::render::material::{tree::DaoTree, tree::TreePart};
        use crate::render::render_path::{AreaLook, Vanilla};
        let mut meshes = Assets::<Mesh>::default();
        let mut trees = Assets::<DaoTree>::default();
        let mut image = |_: &str, _: bool| None;
        let mut assets = TreeAssets {
            meshes: &mut meshes,
            trees: &mut trees,
            image: &mut image,
            flat_normal: Handle::default(),
            wind: Handle::default(),
        };
        let look = AreaLook::default();
        let mut cut = |part| {
            let made = tree_materials(part, "", "", Vec4::ONE, None, [0.0, 0.0], &look, &mut assets);
            let Vanilla::Tree(handle) = made.vanilla else {
                panic!("a tree material")
            };
            assets.trees.get(&handle).expect("the material").params.variant.y
        };
        assert_eq!(cut(TreePart::Branch), 0.0);
        assert_eq!(cut(TreePart::Frond), OPAQUE_ALPHA);
    }

    #[test]
    fn billboard_vertices_take_the_instance_fade() {
        // 0x0052CE50 writes the instance's fade (+0x70) unchanged into v1.w of all four of the quad's vertices: the
        // billboard part gives that fade, and the instance's tag, which every vertex reads, carries it.
        use super::{LodSlot, TreeLevels, lod_tag};
        let levels = TreeLevels {
            lods: vec![sample(0, 84.0, 0.5), sample(0, 84.0, 0.25)],
            branches: Vec::new(),
            fronds: Vec::new(),
            leaves: Vec::new(),
            leaf_meshes: Vec::new(),
            billboard: Some(Handle::default()),
            cut_away: false,
        };
        for level in [0.25, 0.375, 0.5] {
            let fade = LodValues::at(&levels.lods, level).billboard_fade;
            let (_, value) = levels
                .part(LodSlot::Billboard, level)
                .expect("a fading billboard is drawn");
            assert_eq!(value, fade);
            let carried = (lod_tag(value) & 0xffff) as f32 / 65535.0;
            assert!((carried - fade).abs() <= 0.5 / 65535.0);
        }
    }
}
