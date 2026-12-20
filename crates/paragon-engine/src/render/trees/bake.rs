//! In-memory SpeedTree geometry generation from `.spt` assets (`paragon_formats::speedtree`).
use super::lod::LodCurve;
use bevy::{platform::collections::HashMap, prelude::*};
use paragon_assets::Index;
use paragon_core::math::angle::degrees_to_radians;
use paragon_formats::speedtree::{
    ComputedTree, compute_tree_from_bytes,
    leaf::{LeafCard, LeafLodGeometry},
    math::IndexedGeometry,
};
use std::sync::Arc;

/// Generates every requested `.spt` model from `install` in memory, fanning out across Bevy's
/// `ComputeTaskPool` when available (falling back sequentially for 0–1 models or headless worlds).
pub(super) fn generate_trees(install: &Index, names: &[&str]) -> HashMap<String, Baked> {
    let _phase = paragon_assets::profile::phase("trees: generate");
    let mut inputs: Vec<(String, Vec<u8>)> = Vec::with_capacity(names.len());
    for &name in names {
        match install.read(name) {
            Ok(bytes) => inputs.push((name.to_owned(), bytes)),
            Err(e) => warn!("tree {name}: {e}"),
        }
    }
    if inputs.is_empty() {
        return HashMap::default();
    }

    let results: Vec<(String, Result<Baked, String>)> = if inputs.len() > 1
        && let Some(pool) = bevy::tasks::ComputeTaskPool::try_get()
    {
        pool.scope(|scope| {
            for (name, bytes) in inputs {
                scope.spawn(async move {
                    let result = compute_tree_from_bytes(&bytes).map(Baked::from_computed);
                    (name, result)
                });
            }
        })
    } else {
        inputs
            .into_iter()
            .map(|(name, bytes)| {
                let result = compute_tree_from_bytes(&bytes).map(Baked::from_computed);
                (name, result)
            })
            .collect()
    };

    let mut generated = HashMap::with_capacity(results.len());
    for (name, result) in results {
        match result {
            Ok(tree) => {
                generated.insert(name, tree);
            }
            Err(e) => warn!("tree {name}: {e}"),
        }
    }
    generated
}

/// A branch or frond geometry set generated from an `.spt` asset.
#[derive(Default)]
pub(super) struct Indexed {
    pub(super) positions: Vec<[f32; 3]>,
    pub(super) normals: Vec<[f32; 3]>,
    pub(super) binormals: Vec<[f32; 3]>,
    pub(super) tangents: Vec<[f32; 3]>,
    pub(super) uv: Vec<[f32; 2]>,
    /// The wind per vertex, as the exe's TEXCOORD0 gives it (0x005340D6): the two matrices' indices and weights.
    pub(super) wind: Vec<[f32; 4]>,
    /// Triangle lists, a level of detail each.
    pub(super) lods: Vec<Vec<u32>>,
}

impl Indexed {
    fn from_geometry(g: IndexedGeometry) -> Self {
        let wind = wind_vertices(&g.wind_weights, g.wind_matrices.as_flattened());
        Self {
            positions: g.positions,
            normals: g.normals,
            binormals: g.binormals,
            tangents: g.tangents,
            uv: g.uv,
            wind,
            lods: g.lods,
        }
    }
}

/// A level of detail's leaves and its own per-LOD card table (`SLeaf[lod].m_pCards`, `0x0052C5B0`).
#[derive(Default)]
pub(super) struct Leaves {
    pub(super) centres: Vec<[f32; 3]>,
    /// Four corners a leaf.
    pub(super) normals: Vec<[f32; 3]>,
    pub(super) cards: Vec<u8>,
    pub(super) wind: Vec<[f32; 4]>,
    /// Each leaf's frame at corner 0 (the mesh leaves' tangent, binormal and normal: 0x0052C8E0).
    pub(super) tangents: Vec<[f32; 3]>,
    pub(super) binormals: Vec<[f32; 3]>,
    /// Per-LOD `SCard` definitions (`SLeaf[lod].m_pCards`), preserving coarser-LOD leaf card scaling.
    pub(super) card_table: Vec<Card>,
}

impl Leaves {
    fn from_lod(lod: LeafLodGeometry) -> Self {
        let wind = wind_vertices(&lod.wind_weights, lod.wind_matrices.as_flattened());
        let card_table = lod.card_table.into_iter().map(Card::from_leaf_card).collect();
        Self {
            centres: lod.centres,
            normals: lod.normals,
            cards: lod.cards,
            wind,
            tangents: lod.tangents,
            binormals: lod.binormals,
            card_table,
        }
    }
}

/// A leaf mesh of a card (SMesh, DAOLib dev/TREES.md 2), in its own space.
#[derive(Clone)]
pub(super) struct CardMesh {
    pub(super) positions: Vec<[f32; 3]>,
    pub(super) normals: Vec<[f32; 3]>,
    pub(super) uv: Vec<[f32; 2]>,
    pub(super) indices: Vec<u32>,
}

/// A leaf card: its texture coordinates and planar corners `(right, up)` about the leaf's centre
/// built from `(width, height, pivot)` as `spt_leafcards.vsh` does (`0x0052C5B0`).
#[derive(Clone)]
pub(super) struct Card {
    pub(super) uv: [[f32; 2]; 4],
    pub(super) corners: [[f32; 2]; 4],
    /// The offsets of the card's turn to the eye, in radians (TEXCOORD2.xy, 0x0052C79A..0x0052C819).
    pub(super) angles: [f32; 2],
    /// Where the card is a mesh (more than 2 indices, 0x0052C98B), the leaf is drawn as that and not as a card.
    pub(super) mesh: Option<CardMesh>,
}

impl Card {
    fn from_leaf_card(c: LeafCard) -> Self {
        Self {
            uv: c.uv,
            corners: leaf_card_corners(c.width, c.height, c.pivot[0], c.pivot[1]),
            // degrees to radians by the double at 0x00AF14C0, rounded to a float (0x0052C7D5..0x0052C7EF)
            angles: [degrees_to_radians(c.angles[0]), degrees_to_radians(c.angles[1])],
            mesh: c.mesh.map(|m| CardMesh {
                positions: m.positions,
                normals: m.normals,
                uv: m.uv,
                indices: m.indices,
            }),
        }
    }
}

/// Planar leaf-card corner offsets `(right, up)` about the leaf's centre from `(width, height, pivot)`,
/// matching `SpeedTreeModel::FillLeafCardVertices` (`0x0052C5B0`) and `spt_leafcards.vsh` (`c60..c63`).
pub(super) fn leaf_card_corners(width: f32, height: f32, pivot_x: f32, pivot_y: f32) -> [[f32; 2]; 4] {
    const OFFSETS: [[f32; 2]; 4] = [[0.5, 0.5], [-0.5, 0.5], [-0.5, -0.5], [0.5, -0.5]];
    let px = pivot_x - 0.5;
    let py = pivot_y - 0.5;
    std::array::from_fn(|k| [(OFFSETS[k][0] + px) * width, (OFFSETS[k][1] + py) * height])
}

/// A generated SpeedTree asset ready to be uploaded to Bevy meshes and materials.
pub(super) struct Baked {
    /// Half the bounding box's size (GetBoundingBox after Compute), whose scaled length is the instance's radius,
    /// which its levels of detail go by (UpdateBoundingSphere 0x0052E360; DAOLib dev/TREES.md).
    pub(super) half_extent: Vec3,
    /// The branches' diffuse and normal maps, the composite's (fronds' and leaves') diffuse, the
    /// billboards' diffuse and normal atlases.
    pub(super) bark: String,
    pub(super) bark_normal: String,
    pub(super) composite: String,
    pub(super) billboard_maps: (String, String),
    pub(super) branches: Indexed,
    pub(super) fronds: Indexed,
    pub(super) leaves: Vec<Leaves>,
    /// SLeaf[0]'s rock and rustle scalars (g_vLeafAngleScalars, 0x00531316).
    pub(super) leaf_scalars: [f32; 2],
    pub(super) billboard: Option<Billboard>,
    /// Continuous `GetLodValues` evaluation curve.
    pub(super) lods: LodCurve,
    /// Its collision objects (GetNumCollisionObjects, GetCollisionObject).
    pub(super) collision: Arc<Vec<paragon_assets::TreeObject>>,
}

/// The tree's 360° billboard: its quad's size, each image's corners in the atlas (right top, left
/// top, left bottom, right bottom) and how far from its own angle an image stays whole (token
/// 75005, the images' cross-fade).
pub(super) struct Billboard {
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) images: Vec<[f32; 8]>,
    pub(super) transition: f32,
    /// The billboards' vertices' lighting scalars (spt_billboards0.vsh's v3.x and v3.y, spt_billboards0.psh's v6): the
    /// light is lerped between them by the camera's angle to the sun.
    pub(super) light: [f32; 2],
}

/// The wind's float4 a vertex carries: (matrix index, weight, matrix index, weight).
pub(super) fn wind_vertices(weights: &[[f32; 2]], matrices: &[u8]) -> Vec<[f32; 4]> {
    weights
        .iter()
        .zip(matrices.as_chunks::<2>().0)
        .map(|(w, m)| [f32::from(m[0]), w[0], f32::from(m[1]), w[1]])
        .collect()
}

impl Baked {
    /// Converts a pure-Rust [`ComputedTree`] directly into renderable tree data.
    pub(super) fn from_computed(tree: ComputedTree) -> Self {
        let half_extent = (Vec3::from_array(tree.bbox_max) - Vec3::from_array(tree.bbox_min)) * 0.5;
        let billboard = (!tree.billboard_uvs.is_empty()).then_some(Billboard {
            width: tree.billboard_width,
            height: tree.billboard_height,
            images: tree.billboard_uvs,
            transition: tree.billboard_transition,
            light: tree.billboard_light_scalars,
        });
        let collision = Arc::new(
            tree.collision
                .into_iter()
                .map(|c| paragon_assets::TreeObject {
                    kind: c.kind as i32,
                    position: c.position,
                    dimensions: c.dimensions,
                    angles: c.angles,
                })
                .collect(),
        );
        Self {
            half_extent,
            bark: tree.bark_diffuse,
            bark_normal: tree.bark_normal,
            composite: tree.composite_diffuse,
            billboard_maps: (tree.billboard_diffuse, tree.billboard_normal),
            branches: Indexed::from_geometry(tree.branches),
            fronds: Indexed::from_geometry(tree.fronds),
            leaves: tree.leaves.lods.into_iter().map(Leaves::from_lod).collect(),
            leaf_scalars: [tree.leaves.rock_scalar, tree.leaves.rustle_scalar],
            billboard,
            lods: LodCurve::Analytical {
                info: tree.lod_info,
                num_branch_lods: tree.num_branch_lods,
                num_frond_lods: tree.num_frond_lods,
                num_leaf_lods: tree.num_leaf_lods,
            },
            collision,
        }
    }
}
