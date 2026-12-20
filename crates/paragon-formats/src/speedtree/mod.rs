//! Pure-Rust SpeedTree RT 4.1 reader, procedural tree generator, and wind simulator.
//!
//! Replaces the 32-bit Windows `spt_bake.exe` + `speedtreert.dll` (and Wine on macOS/Linux)
//! pipeline with direct in-memory generation from `.spt` and `.wnd` assets.

pub mod branch;
pub mod frond;
pub mod leaf;
pub mod math;
pub mod parse;
pub mod random;
pub mod spline;
pub mod wind;

use leaf::LeafGeometry;
use math::{IndexedGeometry, fast_distance};
use parse::{CollisionObject, LodValues, SptFile};

/// Complete procedurally generated SpeedTree asset, matching the geometry, textures, LODs,
/// billboards, and collision data previously produced by `tools/spt_bake` + `speedtreert.dll`.
#[derive(Clone, Debug)]
pub struct ComputedTree {
    pub bbox_min: [f32; 3],
    pub bbox_max: [f32; 3],
    pub tree_size: f32,
    pub tree_size_variance: f32,
    pub bark_diffuse: String,
    pub bark_normal: String,
    pub composite_diffuse: String,
    pub composite_normal: String,
    pub billboard_diffuse: String,
    pub billboard_normal: String,
    pub branches: IndexedGeometry,
    pub fronds: IndexedGeometry,
    pub leaves: LeafGeometry,
    pub billboard_width: f32,
    pub billboard_height: f32,
    pub billboard_uvs: Vec<[f32; 8]>,
    pub billboard_transition: f32,
    pub billboard_light_scalars: [f32; 2],
    pub collision: Vec<CollisionObject>,
    pub lod_info: parse::LodInfo,
    pub num_branch_lods: i32,
    pub num_frond_lods: i32,
    pub num_leaf_lods: i32,
}

impl ComputedTree {
    /// Evaluates continuous SpeedTree LOD transitions for `lod in (0.0, 1.0]`
    /// (`CSpeedTreeRT::GetLodValues`), using this tree's declared branch/frond/leaf LOD counts.
    pub fn evaluate_lod(&self, lod: f32) -> LodValues {
        self.lod_info
            .evaluate(lod, self.num_branch_lods, self.num_frond_lods, self.num_leaf_lods)
    }
}

/// Parses raw `.spt` bytes and generates the full SpeedTree geometry in memory
/// (`CSpeedTreeRT::LoadTree` + `Compute(NULL, 1, true)` + `GetGeometry`).
pub fn compute_tree_from_bytes(spt_bytes: &[u8]) -> Result<ComputedTree, String> {
    let spt = SptFile::parse(spt_bytes)?;
    Ok(compute_tree(&spt))
}

/// Generates full SpeedTree geometry from a parsed `.spt` file (`CSpeedTreeRT::Compute`).
pub fn compute_tree(spt: &SptFile) -> ComputedTree {
    // 1. Branches + frond guides + discrete leaf LODs (`CTreeEngine::Compute`, `FUN_10038cf0`).
    let mut engine = branch::compute_tree_engine(spt);
    engine.branches.finalize_triangles();

    // 2. Fronds + atlas UV remap (`CFrondEngine::Compute`, `FUN_10016480` + `FUN_1000e410`).
    let mut fronds = frond::compute_fronds(spt, &engine.frond_guides, &mut engine.rng);
    fronds.finalize_triangles();

    // 3. Leaves + card tables + 3D leaf meshes + rocking (`FUN_1001e750` + `FUN_1001e370` + `FUN_1001b250` + `FUN_1001b5c0`).
    let leaves = leaf::compute_leaves(spt, &engine.leaf_lods, &engine.leaf_sizes_used, &mut engine.rng);

    // 4. Tree bounding box (`CSpeedTreeRT::Compute` L37128-L37140: branches + leaves + fronds).
    let mut bbox_min = [f32::MAX; 3];
    let mut bbox_max = [-f32::MAX; 3];
    expand_indexed_lod0_bbox(&engine.branches, &mut bbox_min, &mut bbox_max);
    leaf::expand_leaf_bbox(spt, &leaves, &engine.leaf_sizes_used, &mut bbox_min, &mut bbox_max);
    expand_indexed_lod0_bbox(&fronds, &mut bbox_min, &mut bbox_max);

    // 5. 360-degree billboard dimensions (`CSpeedTreeRT::Compute` L37141-L37162 + `GetBillboardGeometry` L30112-L30118).
    let billboard_uvs = spt.billboard_360_uvs().to_vec();
    let (billboard_width, billboard_height, billboard_transition) = if billboard_uvs.is_empty() {
        (0.0, 0.0, 0.0)
    } else {
        let corners = [
            [bbox_min[0], bbox_min[1], 0.0],
            [bbox_min[0], bbox_max[1], 0.0],
            [bbox_max[0], bbox_min[1], 0.0],
            [bbox_max[0], bbox_max[1], 0.0],
        ];
        let mut half_w = fast_distance(corners[0], [0.0, 0.0, 0.0]);
        for &c in &corners[1..] {
            let d = fast_distance(c, [0.0, 0.0, 0.0]);
            if half_w <= d {
                half_w = d;
            }
        }
        (half_w + half_w, bbox_max[2], spt.lod.billboard_transition)
    };

    let [
        bark_diffuse,
        bark_normal,
        composite_diffuse,
        composite_normal,
        billboard_diffuse,
        billboard_normal,
    ] = spt.baked_map_names().map(str::to_owned);

    ComputedTree {
        bbox_min,
        bbox_max,
        tree_size: spt.tree_size,
        tree_size_variance: spt.tree_size_variance,
        bark_diffuse,
        bark_normal,
        composite_diffuse,
        composite_normal,
        billboard_diffuse,
        billboard_normal,
        branches: engine.branches,
        fronds,
        leaves,
        billboard_width,
        billboard_height,
        billboard_uvs,
        billboard_transition,
        billboard_light_scalars: spt.light_params.billboard_light_scalars(),
        collision: spt.collision.clone(),
        lod_info: spt.lod.clone(),
        num_branch_lods: spt.lod.num_branch_lods,
        num_frond_lods: spt.fronds.num_lod_levels,
        num_leaf_lods: spt.leaves.num_leaf_lods,
    }
}

/// Expands `[bbox_min, bbox_max]` by all vertices referenced in LOD 0 (`FUN_10017c80`).
fn expand_indexed_lod0_bbox(geom: &IndexedGeometry, bbox_min: &mut [f32; 3], bbox_max: &mut [f32; 3]) {
    let Some(lod0) = geom.lods.first() else {
        return;
    };
    for &idx in lod0 {
        let p = geom.positions[idx as usize];
        for axis in 0..3 {
            bbox_min[axis] = bbox_min[axis].min(p[axis]);
            bbox_max[axis] = bbox_max[axis].max(p[axis]);
        }
    }
}
