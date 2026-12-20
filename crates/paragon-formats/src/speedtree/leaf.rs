//! Pure-Rust port of SpeedTree RT 4.1 leaf LOD reduction (`FUN_100386b0`, `FUN_10020d60`,
//! `FUN_10020980`), leaf card/mesh generation (`FUN_1001e750`, `FUN_1001e370`, `FUN_1001d6e0`,
//! `FUN_1001d280`, `FUN_1001b250`), and leaf bounding box computation (`FUN_1001c9c0`).

use super::branch::SpawnedLeaf;
use super::math::{RotMat3, fast_distance, fast_magnitude, vec3_add, vec3_scale};
use super::parse::{PrecomputedLeaf, SptFile};
use super::random::SpeedTreeRng;

/// 30-entry rocking/rustling angle offset table (`DAT_100502c8` in `speedtreert.dll`).
const LEAF_ANGLE_OFFSETS: [f32; 30] = [
    6.0, -10.0, 16.0, -8.0, 2.0, -18.0, -14.0, 0.0, -4.0, 10.0, -6.0, 8.0, 4.0, -2.0, 14.0, -12.0, 14.0, -16.0, 4.0,
    -18.0, 13.0, 9.0, 17.0, -9.0, 3.0, -7.0, -15.0, 7.0, -5.0, 15.0,
];

/// 3D leaf mesh attached to a leaf card (`SCard::m_pMesh`, `FUN_1001d280`).
#[derive(Clone, Debug)]
pub struct LeafCardMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

/// One leaf card descriptor in a LOD's card table (`CSpeedTreeRT::SGeometry::SLeaf::SCard`).
#[derive(Clone, Debug)]
pub struct LeafCard {
    pub width: f32,
    pub height: f32,
    pub pivot: [f32; 2],
    pub angles: [f32; 2],
    pub uv: [[f32; 2]; 4],
    pub mesh: Option<LeafCardMesh>,
}

/// One discrete leaf LOD level (`CSpeedTreeRT::SGeometry::SLeaf`, `FUN_1001d6e0`).
#[derive(Clone, Debug, Default)]
pub struct LeafLodGeometry {
    pub centres: Vec<[f32; 3]>,
    /// Four corner normals per leaf (`centres.len() * 4`).
    pub normals: Vec<[f32; 3]>,
    /// Corner-0 binormal per leaf.
    pub binormals: Vec<[f32; 3]>,
    /// Corner-0 tangent per leaf.
    pub tangents: Vec<[f32; 3]>,
    pub dimming: Vec<f32>,
    pub wind_weights: Vec<[f32; 2]>,
    pub wind_matrices: Vec<[u8; 2]>,
    pub colors: Vec<u32>,
    pub maps: Vec<u8>,
    pub cards: Vec<u8>,
    pub card_table: Vec<LeafCard>,
}

/// Complete leaf geometry across all discrete LOD levels, plus rock/rustle scalars.
#[derive(Clone, Debug, Default)]
pub struct LeafGeometry {
    pub lods: Vec<LeafLodGeometry>,
    pub rock_scalar: f32,
    pub rustle_scalar: f32,
}

/// Packs an `[r, g, b]` float color with optional `dimming_u8 / 255.0` scaling into SpeedTree's
/// little-endian RGBA `u32` (`0xFF_BB_GG_RR`, matching `FUN_10001c30`).
pub(crate) fn pack_leaf_color(rgb: [f32; 3], dimming_u8: u8, apply_dimming: bool) -> u32 {
    let mut r = rgb[0];
    let mut g = rgb[1];
    let mut b = rgb[2];
    if apply_dimming {
        let d = f32::from(dimming_u8) / 255.0;
        r *= d;
        g *= d;
        b *= d;
    }
    r = r.clamp(0.0, 1.0);
    g = g.clamp(0.0, 1.0);
    b = b.clamp(0.0, 1.0);
    let rb = (r * 255.0).round_ties_even() as u32;
    let gb = (g * 255.0).round_ties_even() as u32;
    let bb = (b * 255.0).round_ties_even() as u32;
    0xFF00_0000 | (bb << 16) | (gb << 8) | rb
}

/// Unpacks a little-endian RGBA `u32` back into `[r, g, b]` floats (`FUN_10001be0`).
pub(crate) fn unpack_leaf_color(packed: u32) -> [f32; 3] {
    [
        (packed & 0xFF) as f32 / 255.0,
        ((packed >> 8) & 0xFF) as f32 / 255.0,
        ((packed >> 16) & 0xFF) as f32 / 255.0,
    ]
}

/// Converts a precomputed `.spt` leaf (token 7000) into a `SpawnedLeaf`.
fn from_precomputed(p: &PrecomputedLeaf) -> SpawnedLeaf {
    SpawnedLeaf {
        position: p.position,
        normals: [p.normal, [0.0; 3], [0.0; 3], [0.0; 3]],
        binormals: [[0.0; 3]; 4],
        tangents: [[0.0; 3]; 4],
        colors: [p.color, 0xFFFF_FFFF, 0xFFFF_FFFF, 0xFFFF_FFFF],
        dimming_u8: p.dimming_u8,
        wind_weight1: p.wind_weight,
        wind_weight2: 0.0,
        wind_matrix1: p.wind_matrix as u8,
        wind_matrix2: 0,
        card_index: p.card_index,
        angle_index: p.angle_index,
    }
}

/// Builds discrete procedural leaf LOD levels (`CTreeEngine::BuildLeafLods`, `FUN_100386b0`).
///
/// Must be called inside `CTreeEngine::Compute` right after `build_branch_lods` and before
/// `compute_fronds`, because `FUN_10020980` draws from the shared `SpeedTreeRng`.
pub fn build_leaf_lods(
    spt: &SptFile,
    raw_leaves: &[SpawnedLeaf],
    leaf_sizes_used: &[[f32; 3]],
    rng: &mut SpeedTreeRng,
) -> Vec<Vec<SpawnedLeaf>> {
    // When precomputed leaves were loaded from token 7000, `CTreeEngine::Compute` skips
    // `BuildLeafLods` completely (`L49086`: `if (m_bLeavesLoaded == 0) BuildLeafLods(...)`).
    if let Some(precomp) = &spt.precomputed_leaves {
        return precomp
            .iter()
            .map(|lod| lod.iter().map(from_precomputed).collect())
            .collect();
    }

    let num_lods = spt.leaves.num_leaf_lods.max(0) as usize;
    if num_lods == 0 {
        return Vec::new();
    }

    // Compute maximum leaf search radius (`L48702-L48731`).
    let mut max_radius = -1.0f32;
    for sz in leaf_sizes_used {
        let d = sz[0].max(sz[1]) * spt.leaves.spacing_tolerance;
        if d > max_radius {
            max_radius = d;
        }
    }
    if max_radius == -1.0 {
        max_radius = 10.0;
    }
    let search_radius = max_radius * 10.0;
    let reduction_factor = spt.lod.leaf_reduction_factor;
    let size_increase = spt.lod.leaf_size_increase_factor;

    let mut lods: Vec<Vec<SpawnedLeaf>> = Vec::with_capacity(num_lods);
    lods.push(raw_leaves.to_vec());

    for lod in 1..num_lods {
        let size_scale = lod as f32 * size_increase + 1.0;
        let prev = &lods[lod - 1];

        // 1. Find leaf pairs (`FUN_10020d60`).
        // Reproduces SpeedTree RT 4.1's exact inner loop, including breaking out of the
        // `j` scan as soon as an already-paired `j` is encountered and only marking `best_j`.
        let n = prev.len();
        let mut used = vec![false; n];
        let mut pairs: Vec<(usize, usize)> = Vec::new();

        for i in 0..n {
            let mut best_dist = f32::MAX;
            let mut best_j: Option<usize> = None;
            let pi = prev[i].position;
            for j in (i + 1)..n {
                if used[j] {
                    break;
                }
                let dist = fast_distance(prev[j].position, pi);
                if dist < search_radius && dist < best_dist {
                    best_dist = dist;
                    best_j = Some(j);
                }
            }
            if let Some(j) = best_j {
                used[j] = true;
                pairs.push((i, j));
            }
        }

        // 2. Build next LOD leaves from pairs (`FUN_10020980`).
        let mut next = Vec::with_capacity(pairs.len());
        for (ia, ib) in pairs {
            if rng.uniform(0.0, 1.0) > reduction_factor {
                let a = &prev[ia];
                let b = &prev[ib];
                let mut leaf = a.clone();

                let mut mid = vec3_scale(vec3_add(a.position, b.position), 0.5);
                let tex_idx = (a.card_index >> 1) as usize;
                if tex_idx < spt.leaves.textures.len() {
                    let origin_y = spt.leaves.textures[tex_idx].origin[1];
                    let size_y = leaf_sizes_used[tex_idx][1];
                    mid[2] += (origin_y - 0.5) * size_y * size_scale * 0.5;
                }
                leaf.position = mid;

                for k in 0..4 {
                    let ca = unpack_leaf_color(a.colors[k]);
                    let cb = unpack_leaf_color(b.colors[k]);
                    let avg = vec3_scale(vec3_add(ca, cb), 0.5);
                    leaf.colors[k] = pack_leaf_color(avg, leaf.dimming_u8, true);
                }
                next.push(leaf);
            }
        }

        lods.push(next);
    }

    lods
}

/// Builds final leaf geometry, card tables, 3D leaf meshes, and atlas UVs
/// (`FUN_1001e750` + `FUN_1001e370` + `FUN_1001d6e0` + `FUN_1001d280` + `FUN_1001b250` + `FUN_1001b5c0`).
///
/// Must be called after `compute_fronds` with the same `SpeedTreeRng` so `FUN_1001e750`'s
/// per-group leaf rocking seeds match SpeedTree RT 4.1 (`L24358`).
pub fn compute_leaves(
    spt: &SptFile,
    leaf_lods: &[Vec<SpawnedLeaf>],
    leaf_sizes_used: &[[f32; 3]],
    rng: &mut SpeedTreeRng,
) -> LeafGeometry {
    let num_groups = spt.leaves.num_rocking_groups.max(1) as usize;
    // Per-group rocking phase seeds (`FUN_1001e750` L24356-L24363).
    let mut angle_seeds = Vec::with_capacity(num_groups);
    for _ in 0..num_groups {
        angle_seeds.push(rng.uniform(0.0, 10_000.0));
    }

    let num_lods = leaf_lods.len();
    if num_lods == 0 {
        return LeafGeometry::default();
    }

    let num_textures = spt.leaves.textures.len();
    let size_increase = spt.lod.leaf_size_increase_factor;
    // Maximum rocking amplitude in degrees (`FUN_10039a60` L49606-L49607).
    let rock_max_deg = (f64::from(spt.wind.strength) * 180.0 * f64::from(spt.wind.branch_exponent[0])) as f32;

    // Precompute per-slot (num_textures * 2) card UVs with `SetTextureFlip(true)` (`FUN_1001e750`
    // + `FUN_1001b250` L21786-L21804).
    let mut slot_uvs: Vec<[[f32; 2]; 4]> = vec![[[0.0, -1.0], [-1.0, -1.0], [-1.0, 0.0], [0.0, 0.0]]; num_textures * 2];
    if let Some(tc) = &spt.tex_coords {
        for (t, atlas) in tc.leaf_tex_coords.iter().enumerate() {
            if t >= num_textures {
                break;
            }
            // Even slot (`t * 2`): corners [0,1], [2,3], [4,5], [6,7] with V negated.
            slot_uvs[t * 2] = [
                [atlas[0], -atlas[1]],
                [atlas[2], -atlas[3]],
                [atlas[4], -atlas[5]],
                [atlas[6], -atlas[7]],
            ];
            // Odd slot (`t * 2 + 1`): horizontally mirrored U ([2,1], [0,3], [6,5], [4,7]).
            slot_uvs[t * 2 + 1] = [
                [atlas[2], -atlas[1]],
                [atlas[0], -atlas[3]],
                [atlas[6], -atlas[5]],
                [atlas[4], -atlas[7]],
            ];
        }
    }

    let mut out_lods = Vec::with_capacity(num_lods);
    for (lod, leaves) in leaf_lods.iter().enumerate() {
        let n = leaves.len();
        let lod_scale = if lod == 0 {
            1.0f32
        } else {
            lod as f32 * size_increase + 1.0
        };

        let mut centres = Vec::with_capacity(n);
        let mut normals = Vec::with_capacity(n * 4);
        let mut binormals = Vec::with_capacity(n);
        let mut tangents = Vec::with_capacity(n);
        let mut dimming = Vec::with_capacity(n);
        let mut wind_weights = Vec::with_capacity(n);
        let mut wind_matrices = Vec::with_capacity(n);
        let mut colors = Vec::with_capacity(n);
        let mut maps = Vec::with_capacity(n);
        let mut cards = Vec::with_capacity(n);

        let mut max_card_plus_one = 0usize;
        for leaf in leaves {
            centres.push(leaf.position);
            normals.extend_from_slice(&leaf.normals);
            binormals.push(leaf.binormals[0]);
            tangents.push(leaf.tangents[0]);
            dimming.push(f32::from(leaf.dimming_u8) / 255.0);
            wind_weights.push([1.0 - leaf.wind_weight1, 1.0 - leaf.wind_weight2]);
            wind_matrices.push([
                (u32::from(leaf.wind_matrix1) % 6) as u8,
                (u32::from(leaf.wind_matrix2) % 6) as u8,
            ]);
            colors.push(leaf.colors[0]);
            maps.push(leaf.card_index);
            let card = leaf
                .card_index
                .wrapping_mul(num_groups as u8)
                .wrapping_add(leaf.angle_index);
            cards.push(card);
            max_card_plus_one = max_card_plus_one.max(usize::from(card) + 1);
        }

        // Build this LOD's SCard table (`FUN_1001d280`, trimmed to `max_card_plus_one` matching `spt_bake.cpp`).
        let full_cards = num_textures * 2 * num_groups;
        let card_count = if n == 0 { 0 } else { max_card_plus_one.min(full_cards) };
        let mut card_table = Vec::with_capacity(card_count);

        for c in 0..card_count {
            let slot = c / num_groups;
            let group = c % num_groups;
            let tex_idx = slot / 2;
            let is_even = slot.is_multiple_of(2);
            let tex = &spt.leaves.textures[tex_idx];
            let sz = leaf_sizes_used[tex_idx];

            let width = sz[0] * lod_scale;
            let height = sz[1] * lod_scale;
            let mesh_scale = width.max(height);
            let pivot = [if is_even { 1.0 - tex.origin[0] } else { tex.origin[0] }, tex.origin[1]];
            let ang_idx = (slot * num_groups) % 30;
            let angles = [LEAF_ANGLE_OFFSETS[ang_idx], LEAF_ANGLE_OFFSETS[29 - ang_idx]];
            let uv = slot_uvs[slot];

            let mesh = if tex.use_meshes && tex.mesh_index >= 0 && (tex.mesh_index as usize) < spt.leaf_meshes.len() {
                let src = &spt.leaf_meshes[tex.mesh_index as usize];
                if src.indices.len() >= 3 && !src.vertices.is_empty() {
                    // Initial rocking X-rotation baked by `GetLeafGeometry` (`FUN_1001b5c0` L22085 -> `FUN_10039cb0`).
                    let phase = angle_seeds[group] * (slot + 1) as f32;
                    let t = (f64::from(phase).sin() as f32 + 1.0) * 0.5;
                    let rock_deg = -rock_max_deg + (rock_max_deg - (-rock_max_deg)) * t;
                    let mut rock_mat = RotMat3::IDENTITY;
                    rock_mat.rotate_x(rock_deg);

                    let has_atlas = spt
                        .tex_coords
                        .as_ref()
                        .is_some_and(|tc| tex_idx < tc.leaf_tex_coords.len());
                    let u_start = if is_even { uv[2][0] } else { uv[0][0] };
                    let u_end = if is_even { uv[0][0] } else { uv[2][0] };
                    let v_start = uv[2][1];
                    let v_end = uv[0][1];

                    let mut m_pos = Vec::with_capacity(src.vertices.len());
                    let mut m_norm = Vec::with_capacity(src.vertices.len());
                    let mut m_uv = Vec::with_capacity(src.vertices.len());
                    for v in &src.vertices {
                        let scaled = [
                            v.position[0] * mesh_scale,
                            v.position[1] * mesh_scale,
                            v.position[2] * mesh_scale,
                        ];
                        m_pos.push(rock_mat.mul_row_vec(scaled));
                        m_norm.push(rock_mat.mul_row_vec(v.normal));
                        if has_atlas {
                            m_uv.push([
                                u_start + v.uv[0] * (u_end - u_start),
                                v_start + v.uv[1] * (v_end - v_start),
                            ]);
                        } else {
                            m_uv.push(v.uv);
                        }
                    }
                    Some(LeafCardMesh {
                        positions: m_pos,
                        normals: m_norm,
                        uv: m_uv,
                        indices: src.indices.clone(),
                    })
                } else {
                    None
                }
            } else {
                None
            };

            card_table.push(LeafCard {
                width,
                height,
                pivot,
                angles,
                uv,
                mesh,
            });
        }

        out_lods.push(LeafLodGeometry {
            centres,
            normals,
            binormals,
            tangents,
            dimming,
            wind_weights,
            wind_matrices,
            colors,
            maps,
            cards,
            card_table,
        });
    }

    LeafGeometry {
        lods: out_lods,
        rock_scalar: spt.wind.leaf_rock_scalar,
        rustle_scalar: spt.wind.leaf_rustle_scalar,
    }
}

/// Expands a `[min, max]` bounding box with LOD-0 leaf extents (`CLeafGeometry::GetBoundingBox`,
/// `FUN_1001c9c0`).
pub fn expand_leaf_bbox(
    spt: &SptFile,
    leaves: &LeafGeometry,
    leaf_sizes_used: &[[f32; 3]],
    bbox_min: &mut [f32; 3],
    bbox_max: &mut [f32; 3],
) {
    let Some(lod0) = leaves.lods.first() else {
        return;
    };
    if lod0.centres.is_empty() || spt.leaves.textures.is_empty() {
        return;
    }

    let mut radii = vec![0.0f32; spt.leaves.textures.len()];
    for (t, tex) in spt.leaves.textures.iter().enumerate() {
        let w = leaf_sizes_used[t][0];
        let h = leaf_sizes_used[t][1];
        let mut r = 0.0f32;
        if !tex.use_meshes {
            let ox = tex.origin[0] * w;
            let oy = tex.origin[1] * h;
            for (cx, cy) in [(0.0f32, 0.0f32), (w, 0.0), (w, h), (0.0, h)] {
                let d = fast_distance([cx, cy, 0.0], [ox, oy, 0.0]);
                if d > r {
                    r = d;
                }
            }
        } else if tex.mesh_index >= 0 && (tex.mesh_index as usize) < spt.leaf_meshes.len() {
            let max_dim = w.max(h);
            for v in &spt.leaf_meshes[tex.mesh_index as usize].vertices {
                let d = fast_magnitude(v.position) * max_dim;
                if d > r {
                    r = d;
                }
            }
        }
        radii[t] = r;
    }

    for (pos, &map) in lod0.centres.iter().zip(&lod0.maps) {
        let tex_idx = (map >> 1) as usize;
        if tex_idx >= radii.len() {
            continue;
        }
        let r = radii[tex_idx];
        for axis in 0..3 {
            bbox_min[axis] = bbox_min[axis].min(pos[axis] - r);
            bbox_max[axis] = bbox_max[axis].max(pos[axis] + r);
        }
    }
}
