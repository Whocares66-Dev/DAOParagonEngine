//! Level tree placement, shared meshes, materials, and collision actors.
use super::{
    TreeLod,
    bake::{Billboard, baked_trees, baker},
    lod::{LodSlot, TreeLevels},
    mesh::{billboard_mesh, indexed_meshes, leaf_mesh, leaf_solid_mesh},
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

/// A tree's parts, with what each is drawn from.
struct Parts {
    /// Each instance's LOD slots and their initial meshes.
    slots: Vec<(LodSlot, Handle<Mesh>)>,
    levels: Arc<TreeLevels>,
    half_extent: Vec3,
    bark: String,
    bark_normal: String,
    composite: String,
    billboard_maps: (String, String),
    billboard: Option<Billboard>,
    leaf_scalars: [f32; 2],
    collision: Arc<Vec<paragon_assets::TreeObject>>,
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
        let levels = TreeLevels {
            branches: indexed_meshes(tree.branches).into_iter().map(&mut add).collect(),
            fronds: indexed_meshes(tree.fronds).into_iter().map(&mut add).collect(),
            leaves: leaves.into_iter().map(&mut add).collect(),
            leaf_meshes: leaf_meshes.into_iter().map(&mut add).collect(),
            billboard: add(billboard),
            cut_away: !tree.collision.is_empty(),
            lods: tree.lods,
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
                half_extent: tree.half_extent,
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

    let mut drawn = 0usize;
    let mut actors = Vec::new();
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
        // The instance's turn (`SpeedTreeInstance::UpdateRenderTransform` 0x005317A0): its yaw alone.
        let transform = Transform {
            translation: at,
            rotation: paragon_core::math::Quat::from_yaw_pitch_roll_radians(0.0, 0.0, heading).glam(),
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
    let material_count = shared_materials.len();
    info!(
        "{} trees and grass placed of {} files ({} baked), {} meshes drawn ({} materials, {} instance rows), in {:.2} s",
        placed.len(),
        used.len(),
        baked_count,
        drawn,
        material_count,
        assets.instances.len().saturating_sub(1),
        started.elapsed().as_secs_f32()
    );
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
