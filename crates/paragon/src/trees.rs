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
//! Drawn: the branches, the fronds and the leaf cards of the first level of detail, and past them
//! the 360° billboard, by the game's SpeedTree shaders on the vanilla path (material.rs's DaoTree)
//! and by StandardMaterial on the enhanced (the cards and billboards there stand still: a
//! stand-in). Each instance's near and far are the engine's (0x0052E260), its draw distance's step
//! included; Bevy's visibility range crossfades the geometry to the billboard. Not yet: the wind,
//! the geometry's coarser levels between near and far, leaf meshes, the sun's shadows.

use crate::material::{BILLBOARD_IMAGES, DaoTree, DaoTreeParams, TreePart};
use crate::render_path::{AreaLook, PathMaterials, Vanilla};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::VisibilityRange;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::{Index, LevelLayout, Room};
use std::path::{Path, PathBuf};
use std::process::Command;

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
/// the SpeedTree model's constructor); it rises toward 1 as the tree goes to its billboard.
const OPAQUE_ALPHA: f32 = 84.0 / 255.0;

/// What the baker makes, by revision: a change to what it writes (the format, or the calls it makes
/// before the DLL computes) makes new cache entries.
const BAKE_REVISION: &[u8] = b"PTRE2";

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
    /// Triangle lists, a level of detail each.
    lods: Vec<Vec<u32>>,
}

/// A level of detail's leaves.
#[derive(Default)]
struct Leaves {
    centres: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    cards: Vec<u8>,
}

/// A leaf card: its texture coordinates and its corners about the leaf's centre (x toward the
/// eye, y right, z up), four of each.
struct Card {
    uv: [[f32; 2]; 4],
    corners: [[f32; 3]; 4],
}

/// A tree as tools/spt_bake made it.
struct Baked {
    /// The tree's size (GetTreeSize), which its levels of detail go by.
    size: f32,
    /// The branches' diffuse and normal maps, the composite's (fronds' and leaves') diffuse, the
    /// billboards' diffuse and normal atlases.
    bark: String,
    bark_normal: String,
    composite: String,
    billboard_maps: (String, String),
    branches: Indexed,
    fronds: Indexed,
    leaves: Vec<Leaves>,
    cards: Vec<Card>,
    billboard: Option<Billboard>,
}

/// The tree's 360° billboard: its quad's size and each image's corners in the atlas (right top,
/// left top, left bottom, right bottom).
#[derive(Clone)]
struct Billboard {
    width: f32,
    height: f32,
    images: Vec<[f32; 8]>,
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
        self.floats::<2>(n)?; // the wind's weights
        self.take(n * 2)?; // the wind's matrices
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
            lods,
        })
    }
}

impl Baked {
    fn read(bytes: &[u8]) -> Result<Self, String> {
        let mut r = Reader { bytes, at: 0 };
        if r.take(4)? != b"PTRE" || r.u32()? != 2 {
            return Err("not a baked tree of this version".into());
        }
        r.floats::<3>(2)?; // the box
        let size = r.f32()?;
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
            let normals = r.floats::<3>(n)?;
            r.floats::<3>(n)?; // binormals
            r.floats::<3>(n)?; // tangents
            r.floats::<1>(n)?; // dimming
            r.floats::<2>(n)?; // the wind's weights
            r.take(n * 4)?; // colours
            r.take(n)?; // maps
            let cards = r.take(n)?.to_vec();
            r.take(n * 2)?; // the wind's matrices
            r.pad();
            leaves.push(Leaves {
                centres,
                normals,
                cards,
            });
        }
        let mut cards = Vec::new();
        for _ in 0..r.count()? {
            r.floats::<6>(1)?; // width, height, pivot, angles
            let uv = r.floats::<2>(4)?;
            let corners = r.floats::<3>(4)?;
            let mesh = r.count()?;
            if mesh > 0 {
                r.floats::<3>(mesh * 2)?;
                r.floats::<2>(mesh)?;
                let n = r.count()?;
                r.take(n * 4)?;
            }
            cards.push(Card {
                uv: [uv[0], uv[1], uv[2], uv[3]],
                corners: [corners[0], corners[1], corners[2], corners[3]],
            });
        }
        let (width, height) = (r.f32()?, r.f32()?);
        let images = r.count()?;
        let images = r.floats::<8>(images)?;
        let billboard = (!images.is_empty()).then_some(Billboard { width, height, images });
        Ok(Self {
            size,
            bark,
            bark_normal,
            composite,
            billboard_maps,
            branches,
            fronds,
            leaves,
            cards,
            billboard,
        })
    }
}

/// A branch or frond set's first level of detail as a Bevy mesh; none where it has no triangles.
/// Bevy keeps the binormal as the tangent's w, the side of cross(normal, tangent) it lies on.
fn indexed_mesh(set: &Indexed) -> Option<Mesh> {
    let triangles = set.lods.first().filter(|t| !t.is_empty())?;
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

/// The first level of detail's leaf cards as a mesh: four corners each, placed still about the
/// leaf's centre (for the enhanced path), with the corner's right and up in UV_1 for the vanilla
/// path's shader to turn to the eye.
fn leaf_mesh(baked: &Baked) -> Option<Mesh> {
    let leaves = baked.leaves.first().filter(|l| !l.centres.is_empty())?;
    let n = leaves.centres.len();
    let (mut positions, mut normals, mut uv, mut corners, mut tangents) = (
        Vec::with_capacity(n * 4),
        Vec::with_capacity(n * 4),
        Vec::with_capacity(n * 4),
        Vec::with_capacity(n * 4),
        Vec::with_capacity(n * 4),
    );
    let mut indices = Vec::with_capacity(n * 6);
    for i in 0..n {
        let Some(card) = baked.cards.get(leaves.cards[i] as usize) else {
            continue;
        };
        let centre = Vec3::from_array(leaves.centres[i]);
        let normal = Vec3::from_array(leaves.normals[i]).normalize_or(Vec3::Z);
        let right = card_right(normal);
        let first = positions.len() as u32;
        for k in 0..4 {
            let [_, r, u] = card.corners[k];
            positions.push((centre + right * r + Vec3::Z * u).to_array());
            normals.push(normal.to_array());
            uv.push(card.uv[k]);
            corners.push([r, u]);
            tangents.push(right.extend(1.0).to_array());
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
            .with_inserted_indices(Indices::U32(indices)),
    )
}

/// What the trees are drawn with.
pub struct TreeAssets<'a> {
    pub meshes: &'a mut Assets<Mesh>,
    pub standard: &'a mut Assets<StandardMaterial>,
    pub trees: &'a mut Assets<DaoTree>,
    /// A texture as stored (`false`) or decoded as sRGB (`true`), by name.
    pub image: &'a mut dyn FnMut(&str, bool) -> Option<Handle<Image>>,
    pub flat_normal: Handle<Image>,
}

/// The billboard as a mesh: a quad from the tree's foot, its corners' right and up in UV_1 for the
/// vanilla path's shader to turn about Z to the eye; and, standing still for the enhanced path, two
/// quads crossed, showing the first image (a stand-in).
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
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, corner)
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)
        .with_inserted_indices(Indices::U32(indices))
}

/// A tree's parts as meshes, with what each is drawn from.
struct Parts {
    meshes: Vec<(TreePart, Handle<Mesh>, f32)>,
    size: f32,
    bark: String,
    bark_normal: String,
    composite: String,
    billboard_maps: (String, String),
    billboard: Option<Billboard>,
}

/// An instance's near and far, where its geometry fades to its billboard (0x0052E260,
/// 0x0052CD60, lib-agent-2's reading): its size by its scale, between 2 and 30, takes near from
/// 15 to 20 m and far from 35 to 120 m, each times its draw distance's factor (0x00BF73E0).
fn lod_distances(size: f32, scale: f32, draw_distance: i32) -> (f32, f32) {
    let factor = match draw_distance {
        1 => 1.5,
        2 => 2.0,
        3 => 0.001,
        _ => 1.0,
    };
    let t = ((size * scale).clamp(2.0, 30.0) - 2.0) / 28.0;
    ((15.0 + 5.0 * t) * factor, (35.0 + 85.0 * t) * factor)
}

/// Places the level's trees and grass under `root` (the level's root, in the game's space).
pub fn spawn(
    commands: &mut Commands,
    install: &Index,
    game: &Path,
    layout: &LevelLayout,
    rooms: &[(String, Room)],
    root: Entity,
    look: &AreaLook,
    mut assets: TreeAssets,
) {
    let placed: Vec<(Vec3, Quat, daolib_sys::PlacedTree)> = rooms
        .iter()
        .flat_map(|(_, room)| {
            let (at, turn) = room.transform();
            let (at, turn) = (Vec3::from_array(at), Quat::from_array(turn).normalize());
            room.trees().into_iter().map(move |tree| (at, turn, tree))
        })
        .collect();
    if placed.is_empty() {
        return;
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
        let mut meshes = Vec::new();
        if let Some(mesh) = indexed_mesh(&tree.branches) {
            meshes.push((TreePart::Branch, assets.meshes.add(mesh), 0.0));
        }
        if let Some(mesh) = indexed_mesh(&tree.fronds) {
            // The alpha reference the engine sets at full detail: the model's opaque alpha, 84 of 255
            // (GetLodValues, DAOLib dev/TREES.md), not the DLL's own alpha test value (0.2 for the
            // Fade's grass): SPT_Fronds.sta's "alpha ref ... changing this dynamically in code".
            meshes.push((TreePart::Frond, assets.meshes.add(mesh), OPAQUE_ALPHA));
        }
        if let Some(mesh) = leaf_mesh(tree) {
            meshes.push((TreePart::Leaf, assets.meshes.add(mesh), OPAQUE_ALPHA));
        }
        if let Some(billboard) = &tree.billboard {
            // The alpha test's floor as the billboards fade in (84 of 255, the vsh's c149.x).
            meshes.push((TreePart::Billboard, assets.meshes.add(billboard_mesh(billboard)), 0.33));
        }
        parts.insert(
            name.clone(),
            Parts {
                meshes,
                size: tree.size,
                bark: tree.bark.clone(),
                bark_normal: tree.bark_normal.clone(),
                composite: tree.composite.clone(),
                billboard_maps: tree.billboard_maps.clone(),
                billboard: tree.billboard.clone(),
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
    for (room_at, room_turn, tree) in &placed {
        let Some(name) = file(tree.tree) else { continue };
        let Some(tree_parts) = parts.get(&name) else { continue };
        // 0x005CBF21: the room's place plus its turn of the tree's; the heading of node ⊗ room,
        // atan2(-2(xy - wz), 1 - 2(x² + z²)): where the tree's y axis points, about Z.
        let at = *room_at + *room_turn * Vec3::from_array(tree.at);
        let q = *room_turn * Quat::from_array(tree.turn).normalize();
        let heading = (-2.0 * (q.x * q.y - q.w * q.z)).atan2(1.0 - 2.0 * (q.x * q.x + q.z * q.z));
        let transform = Transform {
            translation: at,
            rotation: Quat::from_rotation_z(heading),
            scale: Vec3::splat(tree.scale),
        };
        // g_vColorMultiplier is the instance's EnvTreeColorTint alone (DAOLib dev/TREES.md, 4: 0x5CBFD5 copies the .rml
        // node's tint into the instance, 0x52DFA0 writes it to +0xC5C per part drawn); the level's EnvTreeColorLevelTint is
        // read into the controller list and never reaches the draw.
        let tint = Vec4::from_array(tree.tint);
        let (near, far) = lod_distances(tree_parts.size, tree.scale, tree.draw_distance);
        for (part, mesh, cut) in &tree_parts.meshes {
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
                    tree_materials(*part, *cut, &diffuse, &normal, tint, billboard, look, &mut assets)
                })
                .clone();
            // The engine's level of detail runs from 1 at near to 0 at far, by the distance
            // squared, its geometry coarser as it falls and the billboard alone at 0. The coarser
            // levels are not drawn yet: the geometry is whole until it crossfades to the billboard
            // over the last 0.15 of the range. The engine's billboard fade is SpeedTree's
            // GetLodValues m_fBillboardFadeOut, kept by 0x52CD60, and the 0.15 (token 75005) is the
            // images' own cross-fade (DAOLib dev/TREES.md, 3); GetLodValues is not ported, so where
            // the billboard comes in is still inferred (#169).
            // A tree without a billboard (the grass) is gone past far, as in the game.
            let fade = (far * far - 0.15 * (far * far - near * near)).sqrt();
            let range = match part {
                TreePart::Billboard => VisibilityRange {
                    start_margin: fade..far,
                    end_margin: f32::MAX / 2.0..f32::MAX / 2.0,
                    use_aabb: false,
                },
                // Seen from the eye on: a start of -1..0, not 0..0, whose zero width Bevy's dither
                // (mesh_functions' get_visibility_range_dither_level) would divide by.
                _ => VisibilityRange {
                    start_margin: -1.0..0.0,
                    end_margin: fade..far,
                    use_aabb: false,
                },
            };
            commands.spawn((
                Name::new(format!("tree {name}")),
                transform,
                Mesh3d(mesh.clone()),
                materials,
                range,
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
}

/// Both paths' materials of a tree's part with a tint.
fn tree_materials(
    part: TreePart,
    cut: f32,
    diffuse: &str,
    normal: &str,
    tint: Vec4,
    billboard: Option<&Billboard>,
    look: &AreaLook,
    assets: &mut TreeAssets,
) -> PathMaterials {
    let mut image = |name: &str, srgb: bool| (!name.is_empty()).then(|| (assets.image)(name, srgb)).flatten();
    let stored = image(diffuse, false).unwrap_or_default();
    let normal_stored = image(normal, false).unwrap_or_else(|| assets.flat_normal.clone());
    let srgb = image(diffuse, true);
    let mut params = DaoTreeParams {
        color_multiplier: tint,
        variant: Vec4::new(part as u8 as f32, cut, 0.0, 0.0),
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
        params.billboard_size = Vec4::new(billboard.width, billboard.height, images as f32, 0.0);
        for (i, image) in billboard.images.iter().take(images).enumerate() {
            params.billboard[i * 2] = Vec4::new(image[0], image[1], image[2], image[3]);
            params.billboard[i * 2 + 1] = Vec4::new(image[4], image[5], image[6], image[7]);
        }
    }
    let vanilla = assets.trees.add(DaoTree {
        params,
        diffuse: stored,
        normal_map: normal_stored.clone(),
    });
    // The enhanced path: the same textures in Bevy's conventions, the tint as the base colour.
    let two_sided = part != TreePart::Branch;
    let normal_used = matches!(part, TreePart::Branch | TreePart::Billboard) && !normal.is_empty();
    let enhanced = assets.standard.add(StandardMaterial {
        base_color: Color::srgba(tint.x, tint.y, tint.z, 1.0),
        base_color_texture: srgb,
        normal_map_texture: normal_used.then_some(normal_stored),
        perceptual_roughness: 0.9,
        alpha_mode: if cut > 0.0 {
            AlphaMode::Mask(cut)
        } else {
            AlphaMode::Opaque
        },
        double_sided: two_sided,
        cull_mode: if two_sided {
            None
        } else {
            Some(bevy::render::render_resource::Face::Back)
        },
        ..default()
    });
    PathMaterials {
        vanilla: Vanilla::Tree(vanilla),
        enhanced,
    }
}
