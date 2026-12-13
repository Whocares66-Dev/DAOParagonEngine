//! Level tree placement, shared meshes, materials, and collision actors.
use super::{
    TreeLod,
    bake::{Billboard, Indexed, baked_trees, baker},
    lod::{LodSlot, TreeLevels},
    mesh::{ChunkPlacement, billboard_mesh, indexed_meshes, leaf_mesh, leaf_solid_mesh, merged_indexed_meshes},
    wind::WindCounter,
};
use crate::render::{
    material::tree::{BILLBOARD_IMAGES, DaoTree, DaoTreeParams, TreeInstances, TreePart},
    render_path::{AreaLook, PathMaterials, Vanilla},
};
use crate::vector::{ToCore, ToGlam};
use bevy::{mesh::MeshTag, platform::collections::HashMap, prelude::*};
use paragon_assets::{Index, LevelLayout, Room};
use paragon_core::rendering::tree_lod::{build_tree_forests, lod_distances, lod_size, wind_offset, wind_tag};
use std::{path::Path, sync::Arc};

/// The alpha reference of a tree's fronds and leaves at full detail, 84 of 255 (the model's +0x4C, set in
/// the SpeedTree model's constructor), and the billboards' (SPT_Billboards.sta). The vanilla path takes each
/// instance's own as GetLodValues gives it ([`super::lod::tree_levels`]); the leaf cards are cut by this one.
pub(super) const OPAQUE_ALPHA: f32 = 84.0 / 255.0;

/// What the trees are drawn with.
pub struct TreeAssets<'a> {
    pub meshes: &'a mut Assets<Mesh>,
    pub trees: &'a mut Assets<DaoTree>,
    /// Shared per-instance tint and wind table backing all `DaoTree` meshes in the level.
    pub instances: &'a mut TreeInstances,
    /// A texture as stored (`false`) or decoded as sRGB (`true`), by name.
    pub image: &'a mut dyn FnMut(&str, bool) -> Option<Handle<Image>>,
    pub shadow_techniques: [bool; 5],
    pub flat_normal: Handle<Image>,
    /// The area's wind ([`super::wind_table`]).
    pub wind: Handle<Image>,
    /// Counter retained by the app across loads.
    pub counter: &'a mut WindCounter,
}

/// Spatial grid cell side (metres) used to merge static `_gra_` grass/wheat tufts into chunk meshes.
const GRASS_CHUNK_SIZE: f32 = 16.0;

/// A tree's parts, with what each is drawn from.
struct Parts {
    /// Each instance's LOD slots and their initial meshes.
    slots: Vec<(LodSlot, Handle<Mesh>)>,
    levels: Arc<TreeLevels>,
    /// Retained raw geometry for non-colliding `_gra_` grass models so co-located tufts can be merged into chunks.
    grass_branches: Option<Indexed>,
    grass_fronds: Option<Indexed>,
    half_extent: Vec3,
    /// Local-space leaf/frond crown cluster ellipsoids `(center, radii)` in game axes (Z-up), for dynamic irradiance probes.
    canopies: Vec<(Vec3, Vec3)>,
    bark: String,
    bark_normal: String,
    composite: String,
    billboard_maps: (String, String),
    billboard: Option<Billboard>,
    leaf_scalars: [f32; 2],
    collision: Arc<Vec<paragon_assets::TreeObject>>,
}

struct PendingGrassTuft {
    at: Vec3,
    rotation: Quat,
    scale: f32,
    near: f32,
    far: f32,
    instance_tag: u32,
}

/// The trees' collision, which the walk grid's step gives the area's scene (`ground::attach_to_physics_scene`): vanilla
/// makes it when a tree is placed (`EC::CExteriorChunk::BuildTreeForests` 0x005CBDE0, the call at 0x005CC005 to
/// `SpeedTreeInstance::AttachToPhysicsScene` 0x00531E90, which calls `CreatePhysicsActor` 0x005313E0 unless the scene's
/// static physics is loaded, 0x00531EAD), for every tree with a collision object. The exe skips the 0x005CC005 call for
/// a chunk whose room id (+0x14) is -3 (the compare at 0x005CBFE6), the id `EC::ChunkManager::LoadLayoutChunk`
/// (0x005C82C0) makes the layout chunk with (the PUSH -0x3 at 0x005C833E); the rooms [`spawn`] is given carry no such
/// id, so no tree here is held back by it (#169).
#[derive(Resource, Default)]
pub struct TreeActors(pub Vec<paragon_assets::TreeActor>);

/// Spatial grid cell size (metres) for fast tree-canopy ray queries from the dynamic probe grid.
const CANOPY_CELL: f32 = 8.0;

/// One full-size tree's leaf/frond crown ellipsoid in game space (Z-up), used by the dynamic
/// irradiance probe grid to evaluate real canopy sky/sun transmittance without relying on sparse
/// baked probes.
#[derive(Clone, Copy, Debug)]
pub struct TreeCanopy {
    pub center: Vec3,
    pub inv_radii: Vec3,
    pub radius_xy: f32,
}

/// Level-wide spatial index of SpeedTree leaf canopies in game space (Z-up).
#[derive(Resource, Default)]
pub struct TreeCanopies {
    canopies: Vec<TreeCanopy>,
    cells: HashMap<(i32, i32), Vec<u32>>,
    generation: u64,
}

impl TreeCanopies {
    pub fn new(canopies: Vec<TreeCanopy>) -> Self {
        static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let mut cells: HashMap<(i32, i32), Vec<u32>> = HashMap::default();
        for (idx, c) in canopies.iter().enumerate() {
            let min_x = ((c.center.x - c.radius_xy) / CANOPY_CELL).floor() as i32;
            let max_x = ((c.center.x + c.radius_xy) / CANOPY_CELL).floor() as i32;
            let min_y = ((c.center.y - c.radius_xy) / CANOPY_CELL).floor() as i32;
            let max_y = ((c.center.y + c.radius_xy) / CANOPY_CELL).floor() as i32;
            let id = idx as u32;
            for gx in min_x..=max_x {
                for gy in min_y..=max_y {
                    cells.entry((gx, gy)).or_default().push(id);
                }
            }
        }
        Self {
            canopies,
            cells,
            generation: GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }

    pub fn len(&self) -> usize {
        self.canopies.len()
    }

    pub fn is_empty(&self) -> bool {
        self.canopies.is_empty()
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Evaluates Beer-Lambert foliage transmittance along ray `(origin, dir)` up to `max_dist` metres
    /// in game space (Z-up). Returns `1.0` for unobstructed sky and smoothly attenuates down to
    /// `floor` via `exp(-extinction * path_len)` through overlapping forest canopies.
    pub fn transmittance(&self, origin: Vec3, dir: Vec3, max_dist: f32, extinction: f32, floor: f32) -> f32 {
        if self.canopies.is_empty() || max_dist <= 0.0 {
            return 1.0;
        }
        let end = origin + dir * max_dist;
        let min_x = (origin.x.min(end.x) / CANOPY_CELL).floor() as i32;
        let max_x = (origin.x.max(end.x) / CANOPY_CELL).floor() as i32;
        let min_y = (origin.y.min(end.y) / CANOPY_CELL).floor() as i32;
        let max_y = (origin.y.max(end.y) / CANOPY_CELL).floor() as i32;

        // Avoid double-counting a tree spanning multiple spatial cells with a tiny inline visited list.
        let mut seen = [u32::MAX; 32];
        let mut seen_len = 0usize;
        let mut path_len = 0.0f32;
        let max_path = if extinction > 1e-4 && floor > 0.0 {
            -(floor.ln()) / extinction
        } else {
            f32::INFINITY
        };
        for gx in min_x..=max_x {
            for gy in min_y..=max_y {
                let Some(bucket) = self.cells.get(&(gx, gy)) else {
                    continue;
                };
                for &id in bucket {
                    if seen[..seen_len].contains(&id) {
                        continue;
                    }
                    if seen_len < seen.len() {
                        seen[seen_len] = id;
                        seen_len += 1;
                    }
                    let c = self.canopies[id as usize];
                    // Transform ray into unit-sphere space of the canopy ellipsoid.
                    let o = (origin - c.center) * c.inv_radii;
                    let d = dir * c.inv_radii;
                    let a = d.length_squared();
                    if a <= 1e-8 {
                        continue;
                    }
                    let half_b = o.dot(d);
                    let cc = o.length_squared() - 1.0;
                    let disc = half_b * half_b - a * cc;
                    if disc <= 0.0 {
                        continue;
                    }
                    let sqrt_d = disc.sqrt();
                    let t0 = ((-half_b - sqrt_d) / a).max(0.0);
                    let t1 = ((-half_b + sqrt_d) / a).min(max_dist);
                    if t1 > t0 {
                        path_len += t1 - t0;
                        if path_len >= max_path {
                            return floor;
                        }
                    }
                }
            }
        }
        if path_len <= 0.0 {
            1.0
        } else {
            (-extinction * path_len).exp().max(floor)
        }
    }
}

/// Computes tight local-space leaf/frond crown cluster ellipsoids `(center, radii)` of a full-size
/// tree. Splitting wide spreading crowns (e.g. gnarled oaks) into 2×2 XY quadrant clusters avoids
/// wrapping empty gaps between spreading branches into a single giant opaque egg.
fn crown_ellipsoids(name: &str, tree: &super::bake::Baked) -> Vec<(Vec3, Vec3)> {
    if name.contains("_gra_") || name.contains("_bsh_") {
        return Vec::new();
    }
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    let mut count = 0usize;
    let leaf_centres: &[[f32; 3]] = tree.leaves.first().map_or(&[], |l| l.centres.as_slice());
    for &p in leaf_centres.iter().chain(tree.fronds.positions.iter()) {
        let v = Vec3::from_array(p);
        lo = lo.min(v);
        hi = hi.max(v);
        count += 1;
    }
    if count < 4 {
        return Vec::new();
    }
    let size = hi - lo;
    if size.z < 1.0 || size.x.max(size.y) < 1.0 {
        return Vec::new();
    }
    // Compact trees (<= 6 m wide) fit cleanly in one tight ellipsoid.
    if size.x.max(size.y) <= 6.0 {
        let center = 0.5 * (lo + hi);
        let radii = (0.5 * size * 0.85).max(Vec3::splat(0.5));
        return vec![(center, radii)];
    }
    // Wide spreading crowns: partition into 2×2 XY quadrants about the crown midpoint so sunlit gaps
    // between spreading limbs stay open.
    let mid = 0.5 * (lo + hi);
    let mut q_lo = [Vec3::splat(f32::INFINITY); 4];
    let mut q_hi = [Vec3::splat(f32::NEG_INFINITY); 4];
    let mut q_n = [0usize; 4];
    for &p in leaf_centres.iter().chain(tree.fronds.positions.iter()) {
        let v = Vec3::from_array(p);
        let qi = usize::from(v.x >= mid.x) | (usize::from(v.y >= mid.y) << 1);
        q_lo[qi] = q_lo[qi].min(v);
        q_hi[qi] = q_hi[qi].max(v);
        q_n[qi] += 1;
    }
    let mut out = Vec::with_capacity(4);
    for qi in 0..4 {
        if q_n[qi] < 4 {
            continue;
        }
        let qs = q_hi[qi] - q_lo[qi];
        if qs.z < 0.6 || qs.x.max(qs.y) < 0.6 {
            continue;
        }
        let center = 0.5 * (q_lo[qi] + q_hi[qi]);
        let radii = (0.5 * qs * 0.85).max(Vec3::splat(0.5));
        out.push((center, radii));
    }
    out
}

/// Places the level's trees and grass under `root` (the level's root, in the game's space); the collision of those with
/// any collision object is returned.
pub fn spawn(
    commands: &mut Commands,
    install: &Index,
    game: &Path,
    layout: &LevelLayout,
    rooms: &[(String, Room)],
    root: Entity,
    look: &AreaLook,
    assets: TreeAssets,
) -> Vec<paragon_assets::TreeActor> {
    spawn_with_baker(
        commands,
        install,
        game,
        layout,
        rooms,
        root,
        look,
        assets,
        baker().as_deref(),
    )
}

pub(crate) fn spawn_with_baker(
    commands: &mut Commands,
    install: &Index,
    game: &Path,
    layout: &LevelLayout,
    rooms: &[(String, Room)],
    root: Entity,
    look: &AreaLook,
    mut assets: TreeAssets,
    baker: Option<&Path>,
) -> Vec<paragon_assets::TreeActor> {
    let placed: Vec<([f32; 3], [f32; 4], paragon_assets::PlacedTree)> = rooms
        .iter()
        .flat_map(|(_, room)| {
            let (at, turn) = room.transform();
            room.trees().into_iter().map(move |tree| (at, turn, tree))
        })
        .collect();
    if placed.is_empty() {
        commands.insert_resource(TreeCanopies::default());
        return Vec::new();
    }
    let started = std::time::Instant::now();
    let files: Vec<_> = layout
        .trees
        .iter()
        .map(|name| {
            let mut name = name.to_ascii_lowercase();
            if !name.ends_with(".spt") {
                name.push_str(".spt");
            }
            name
        })
        .collect();
    let file = |id: i32| files.get(usize::try_from(id).ok()?).map(String::as_str);
    let mut used: Vec<_> = placed.iter().filter_map(|(_, _, t)| file(t.tree)).collect();
    used.sort_unstable();
    used.dedup();
    let baked = baked_trees(install, game, &used, baker);

    let baked_count = baked.len();
    let mut parts = HashMap::<String, Parts>::with_capacity(baked_count);
    for (name, tree) in baked {
        let meshes = &mut *assets.meshes;
        let mut add = |mesh: Option<Mesh>| mesh.map(|m| meshes.add(m));
        let leaves = (0..tree.leaves.len()).map(|l| leaf_mesh(&tree, l)).collect::<Vec<_>>();
        let leaf_meshes = (0..tree.leaves.len())
            .map(|l| leaf_solid_mesh(&tree, l))
            .collect::<Vec<_>>();
        // Compute (0x00533F18) skips billboards on these models. INFERRED (#169): the model name is its .spt name.
        let billboard = tree
            .billboard
            .as_ref()
            .filter(|_| !(name.contains("_bsh_") || name.contains("_gra_")))
            .map(billboard_mesh);
        let canopies = crown_ellipsoids(&name, &tree);
        let is_chunkable_grass = name.contains("_gra_") && tree.collision.is_empty();
        let levels = TreeLevels {
            branches: indexed_meshes(&tree.branches).into_iter().map(&mut add).collect(),
            fronds: indexed_meshes(&tree.fronds).into_iter().map(&mut add).collect(),
            leaves: leaves.into_iter().map(&mut add).collect(),
            leaf_meshes: leaf_meshes.into_iter().map(&mut add).collect(),
            billboard: add(billboard),
            cut_away: !tree.collision.is_empty(),
            lods: tree.lods,
        };
        let (grass_branches, grass_fronds) = if is_chunkable_grass {
            (Some(tree.branches), Some(tree.fronds))
        } else {
            (None, None)
        };
        // Two independently faded slots for both leaf cards and solid leaves; branches and fronds
        // keep the DLL's alpha references, while the billboard uses its fade.
        let slots = [
            LodSlot::Branch,
            LodSlot::Frond,
            LodSlot::Leaf(0),
            LodSlot::Leaf(1),
            LodSlot::LeafMesh(0),
            LodSlot::LeafMesh(1),
            LodSlot::Billboard,
        ]
        .into_iter()
        .filter_map(|slot| {
            let first = levels.meshes(slot).iter().flatten().next()?;
            Some((slot, first.clone()))
        })
        .collect();
        parts.insert(
            name,
            Parts {
                slots,
                levels: Arc::new(levels),
                grass_branches,
                grass_fronds,
                half_extent: tree.half_extent,
                canopies,
                bark: texture_stem(&tree.bark),
                bark_normal: texture_stem(&tree.bark_normal),
                composite: texture_stem(&tree.composite),
                billboard_maps: (
                    texture_stem(&tree.billboard_maps.0),
                    texture_stem(&tree.billboard_maps.1),
                ),
                billboard: tree.billboard,
                leaf_scalars: tree.leaf_scalars,
                collision: tree.collision,
            },
        );
    }

    // Level-wide `DaoTree` material deduplication: non-billboard parts sharing `(part, cut_away, diffuse, normal)`
    // share one GPU bind group across all `.spt` models in the level (collapsing all grass/fronds/leaves onto the
    // level's composite texture into 1–2 instanced shadow/prepass/main bins).
    let mut shared_materials: HashMap<(TreePart, bool, String, String, Option<String>), PathMaterials> =
        HashMap::default();
    let mut grass_chunks: HashMap<(i32, i32, &str, LodSlot), (PathMaterials, Vec<PendingGrassTuft>)> =
        HashMap::default();

    let mut drawn = 0usize;
    let mut chunked_tufts = 0usize;
    let mut actors = Vec::new();
    let mut canopies = Vec::new();
    let offset = wind_offset(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as u32),
    );
    for (room_at, room_turn, tree) in &placed {
        let Some(name) = file(tree.tree) else { continue };
        let Some(tree_parts) = parts.get(name) else {
            continue;
        };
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
        let rotation = paragon_core::math::Quat::from_yaw_pitch_roll_radians(0.0, 0.0, heading).glam();
        // The instance's turn (`SpeedTreeInstance::UpdateRenderTransform` 0x005317A0): its yaw alone.
        let transform = Transform {
            translation: at,
            rotation,
            scale: Vec3::splat(tree.scale),
        };
        // g_vColorMultiplier is the instance's EnvTreeColorTint alone (DAOLib dev/TREES.md, 4: 0x5CBFD5 copies the .rml
        // node's tint into the instance, `SpeedTreeModel::SetInstanceConstants`, 0x0052DFA0, writes it to +0xC5C per
        // part drawn); the level's EnvTreeColorLevelTint is read into the controller list and never reaches the draw.
        if !tree_parts.collision.is_empty() {
            actors.push(paragon_assets::TreeActor {
                objects: tree_parts.collision.clone(),
                at: at.to_array(),
                yaw: heading,
                scale: tree.scale,
            });
        }
        if !tree_parts.canopies.is_empty() {
            let scale = tree.scale.max(0.01);
            for &(local_center, local_radii) in &tree_parts.canopies {
                let center = at + rotation * (local_center * scale);
                let r_xy = (0.5 * (local_radii.x + local_radii.y) * scale).max(0.5);
                let r_z = (local_radii.z * scale).max(0.5);
                canopies.push(TreeCanopy {
                    center,
                    inv_radii: Vec3::new(1.0 / r_xy, 1.0 / r_xy, 1.0 / r_z),
                    radius_xy: r_xy,
                });
            }
        }
        let tint = Vec4::from_array(tree.tint);
        let (near, far) = lod_distances(lod_size(tree_parts.half_extent.core(), tree.scale), tree.draw_distance);
        let levels = &tree_parts.levels;
        let wind = wind_tag(assets.counter.next(), offset);
        let instance_tag = assets.instances.add(tint, wind, tree_parts.leaf_scalars);
        let cut_away = levels.cut_away;
        for &(slot, ref first) in &tree_parts.slots {
            let part = slot.part();
            let (diffuse, normal) = match part {
                TreePart::Branch => (tree_parts.bark.as_str(), tree_parts.bark_normal.as_str()),
                TreePart::Billboard => (
                    tree_parts.billboard_maps.0.as_str(),
                    tree_parts.billboard_maps.1.as_str(),
                ),
                _ => (tree_parts.composite.as_str(), ""),
            };
            let billboard_model = (part == TreePart::Billboard).then(|| name.to_owned());
            let key = (part, cut_away, diffuse.to_owned(), normal.to_owned(), billboard_model);
            let materials = shared_materials
                .entry(key)
                .or_insert_with(|| {
                    let billboard = tree_parts.billboard.as_ref().filter(|_| part == TreePart::Billboard);
                    tree_materials(
                        part,
                        diffuse,
                        normal,
                        Vec4::ONE,
                        billboard,
                        tree_parts.leaf_scalars,
                        look,
                        &mut assets,
                    )
                })
                .clone();
            let chunk_source = match slot {
                LodSlot::Branch => tree_parts.grass_branches.as_ref(),
                LodSlot::Frond => tree_parts.grass_fronds.as_ref(),
                _ => None,
            };
            if chunk_source.is_some() {
                let cell = (
                    (at.x / GRASS_CHUNK_SIZE).floor() as i32,
                    (at.y / GRASS_CHUNK_SIZE).floor() as i32,
                );
                let entry = grass_chunks
                    .entry((cell.0, cell.1, name, slot))
                    .or_insert_with(|| (materials, Vec::new()));
                entry.1.push(PendingGrassTuft {
                    at,
                    rotation,
                    scale: tree.scale,
                    near,
                    far,
                    instance_tag,
                });
                continue;
            }
            // Hidden until tree_levels assigns its distance-based LOD mesh and alpha in PostUpdate.
            let mut entity = commands.spawn_empty();
            crate::render::render_path::insert_rendered_mesh(
                &mut entity,
                (
                    Name::new(format!("tree {name}")),
                    transform,
                    Mesh3d(first.clone()),
                    Visibility::Hidden,
                    MeshTag::with_type::<TreeLod>(instance_tag),
                    TreeLod {
                        near2: near * near,
                        far2: far * far,
                        wind: instance_tag,
                        slot,
                        levels: levels.clone(),
                    },
                    ChildOf(root),
                ),
                materials,
                false,
            );
            match tree_shadow_kind(name, slot) {
                TreeShadowKind::Tree => {
                    entity.insert(crate::render::shadow::EnhancedShadowCaster::FULL);
                }
                TreeShadowKind::Bush => {
                    entity.insert(crate::render::shadow::EnhancedShadowCaster::BUSH);
                }
                TreeShadowKind::NearGrass => {
                    entity.insert(crate::render::shadow::NearGrassShadowCaster);
                }
                TreeShadowKind::None => {}
            }
            drawn += 1;
        }
    }
    // Emit merged spatial chunks for static `_gra_` grass/wheat tufts (falling back to the shared single mesh
    // for isolated singletons so no extra vertex buffer is allocated for 1-tuft cells).
    for ((_, _, name, slot), (materials, tufts)) in grass_chunks {
        let Some(tree_parts) = parts.get(name) else { continue };
        if tufts.len() == 1 {
            let tuft = &tufts[0];
            let Some((_, first)) = tree_parts.slots.iter().find(|(s, _)| *s == slot) else {
                continue;
            };
            let mut entity = commands.spawn_empty();
            crate::render::render_path::insert_rendered_mesh(
                &mut entity,
                (
                    Name::new(format!("tree {name}")),
                    Transform {
                        translation: tuft.at,
                        rotation: tuft.rotation,
                        scale: Vec3::splat(tuft.scale),
                    },
                    Mesh3d(first.clone()),
                    Visibility::Hidden,
                    MeshTag::with_type::<TreeLod>(tuft.instance_tag),
                    TreeLod {
                        near2: tuft.near * tuft.near,
                        far2: tuft.far * tuft.far,
                        wind: tuft.instance_tag,
                        slot,
                        levels: tree_parts.levels.clone(),
                    },
                    ChildOf(root),
                ),
                materials,
                false,
            );
            entity.insert(crate::render::shadow::NearGrassShadowCaster);
            drawn += 1;
            continue;
        }
        let Some(indexed) = (match slot {
            LodSlot::Branch => tree_parts.grass_branches.as_ref(),
            LodSlot::Frond => tree_parts.grass_fronds.as_ref(),
            _ => None,
        }) else {
            continue;
        };
        let inv_n = 1.0 / tufts.len() as f32;
        let origin = tufts.iter().fold(Vec3::ZERO, |acc, t| acc + t.at) * inv_n;
        let mut radius = 0.0f32;
        let mut max_near = 0.0f32;
        let mut max_far = 0.0f32;
        let placements: Vec<ChunkPlacement> = tufts
            .iter()
            .map(|t| {
                let offset = t.at - origin;
                radius = radius.max(offset.length());
                max_near = max_near.max(t.near);
                max_far = max_far.max(t.far);
                ChunkPlacement {
                    offset,
                    rotation: t.rotation,
                    scale: t.scale,
                    instance_row: t.instance_tag >> 16,
                }
            })
            .collect();
        let merged_handles: Vec<Option<Handle<Mesh>>> = merged_indexed_meshes(indexed, &placements)
            .into_iter()
            .map(|m| m.map(|mesh| assets.meshes.add(mesh)))
            .collect();
        let Some(first) = merged_handles.iter().flatten().next().cloned() else {
            continue;
        };
        let chunk_levels = Arc::new(TreeLevels {
            branches: if slot == LodSlot::Branch {
                merged_handles.clone()
            } else {
                Vec::new()
            },
            fronds: if slot == LodSlot::Frond {
                merged_handles
            } else {
                Vec::new()
            },
            leaves: Vec::new(),
            leaf_meshes: Vec::new(),
            billboard: None,
            cut_away: false,
            lods: tree_parts.levels.lods.clone(),
        });
        let near = max_near + radius;
        let far = max_far + radius;
        let mut entity = commands.spawn_empty();
        crate::render::render_path::insert_rendered_mesh(
            &mut entity,
            (
                Name::new(format!("grass chunk {name} ({})", tufts.len())),
                Transform::from_translation(origin),
                Mesh3d(first),
                Visibility::Hidden,
                MeshTag::with_type::<TreeLod>(0),
                TreeLod {
                    near2: near * near,
                    far2: far * far,
                    wind: 0,
                    slot,
                    levels: chunk_levels,
                },
                ChildOf(root),
            ),
            materials,
            false,
        );
        entity.insert(crate::render::shadow::NearGrassShadowCaster);
        chunked_tufts += tufts.len();
        drawn += 1;
    }
    let material_count = shared_materials.len();
    info!(
        "{} trees and grass placed of {} files ({} baked), {} meshes drawn ({} grass tufts chunked, {} materials, {} instance rows), in {:.2} s",
        placed.len(),
        used.len(),
        baked_count,
        drawn,
        chunked_tufts,
        material_count,
        assets.instances.len().saturating_sub(1),
        started.elapsed().as_secs_f32()
    );
    commands.insert_resource(TreeCanopies::new(canopies));
    actors
}

/// The material of a tree's part with a tint.
pub(super) fn tree_materials(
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
    // Diffuse maps are authored sRGB (matching `iec_to_working_linear(decal.rgb)` in `dao_tree.wesl`);
    // normal maps stay linear.
    let stored = (!diffuse.is_empty())
        .then(|| (assets.image)(diffuse, true))
        .flatten()
        .unwrap_or_default();
    let normal_stored = (!normal.is_empty())
        .then(|| (assets.image)(normal, false))
        .flatten()
        .unwrap_or_else(|| assets.flat_normal.clone());
    let mut params = DaoTreeParams {
        receives_sun_shadow: u32::from(assets.shadow_techniques[part as usize]),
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
    // The level's fog, whatever it is now: a script or a cutscene changes the scene's row, not the material.
    params.fog_scene = crate::render::material::scene_fog::FogScene::Level.uniform();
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
    PathMaterials::new(Vanilla::Tree(vanilla), None)
}

/// Classifies which shadow caster marker a SpeedTree part receives: trees cast across the full
/// outdoor shadow reach; bushes cast across near/mid cascades; grass casts in cascade 0 near the
/// camera; and 360° billboards never cast boxy flat shadows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TreeShadowKind {
    None,
    Tree,
    Bush,
    NearGrass,
}

pub(super) fn tree_shadow_kind(name: &str, slot: LodSlot) -> TreeShadowKind {
    if slot == LodSlot::Billboard {
        TreeShadowKind::None
    } else if name.contains("_gra_") {
        TreeShadowKind::NearGrass
    } else if name.contains("_bsh_") {
        TreeShadowKind::Bush
    } else {
        TreeShadowKind::Tree
    }
}

/// Map names in .spt files (BK_x_hydra.tga) identify the game's .dds by stem.
fn texture_stem(name: &str) -> String {
    let name = name.rsplit(['\\', '/']).next().unwrap_or(name);
    name.rsplit_once('.').map_or(name, |(s, _)| s).to_ascii_lowercase()
}
