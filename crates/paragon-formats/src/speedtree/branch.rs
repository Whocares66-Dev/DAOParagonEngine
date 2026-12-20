//! Pure-Rust port of SpeedTree RT 4.1 `CTreeEngine::Compute` (`FUN_10038cf0`) and `CBranch`
//! (`FUN_100099d0`, `FUN_100045c0`, `FUN_100038e0`, `FUN_10003500`, `FUN_100093f0`,
//! `FUN_100077c0`, `FUN_10038110`, `FUN_10009680`, `FUN_10008390`).

use super::math::{
    HALF_PI, IndexedGeometry, MsvcRng, PI, RAD_TO_DEG, RotMat3, TWO_PI, fast_distance, fast_magnitude, vec3_add,
    vec3_angle, vec3_cross, vec3_lerp, vec3_neg, vec3_normalize, vec3_scale, vec3_sub,
};
use super::parse::{BranchLevelInfo, BranchTexCoordControl, SptFile};
use super::random::SpeedTreeRng;

/// One spine vertex along a branch (`SIdvBranchVertex`, 0x54 bytes).
#[derive(Clone, Debug, Default)]
struct SpineVertex {
    dir: [f32; 3],       // +0x00
    pos: [f32; 3],       // +0x0c
    radius: f32,         // +0x18
    rot: RotMat3,        // +0x1c (9 floats)
    running_length: f32, // +0x40
    wind_weight1: f32,   // +0x44
    wind_weight2: f32,   // +0x48
    fork_count: i32,     // +0x4c
    cross_segments: i32, // +0x50
}

/// One root/trunk flare (`SIdvBranchFlare`, 0x18 bytes).
#[derive(Clone, Copy, Debug)]
struct BranchFlare {
    angle: f32,            // +0x00 (radians in [0, 2*PI])
    radial_influence: f32, // +0x04 (radians)
    radial_exponent: f32,  // +0x08
    length_distance: f32,  // +0x0c
    length_exponent: f32,  // +0x10
    radial_distance: f32,  // +0x14
}

impl BranchFlare {
    /// Evaluates flare radius offset (`FUN_10003060`).
    fn distance(&self, mut angle: f32, pct: f32) -> f32 {
        let mut flare_angle = self.angle;
        if (angle - flare_angle).abs() > PI {
            if flare_angle <= angle {
                flare_angle += TWO_PI;
            } else {
                angle += TWO_PI;
            }
        }
        let diff = (angle - flare_angle).abs();
        let len_rem = self.length_distance - pct;
        if diff < self.radial_influence && len_rem > 0.0 {
            let r_term = (1.0 - diff / self.radial_influence).powf(self.radial_exponent);
            let l_term = (len_rem / self.length_distance).powf(self.length_exponent);
            r_term * l_term * self.radial_distance
        } else {
            0.0
        }
    }
}

/// One spine sample emitted to `CFrondEngine` when a branch is a frond guide (`FUN_1000f310`).
#[derive(Clone, Debug)]
pub struct FrondGuideVertex {
    pub pos: [f32; 3],
    pub rot: RotMat3,
    pub wind_weight1: f32,
    pub wind_weight2: f32,
    pub wind_matrix1: u8,
    pub wind_matrix2: u8,
}

/// One frond guide captured during branch recursion (`SIdvFrondGuide`, 0x23c bytes).
#[derive(Clone, Debug)]
pub struct FrondGuide {
    pub vertices: Vec<FrondGuideVertex>,
    pub radius: f32,
    pub length: f32,
    /// Frond half-width (`+0x220`), set by `EndGuide` (`FUN_1000e0c0`).
    pub width: f32,
    /// Texture map index (`+0x224`), set by `EndGuide`.
    pub map_index: u8,
    /// Roll angle offset in degrees (`+0x228`), set by `EndGuide`.
    pub angle_offset: f32,
    pub surface_area: f32,
}

/// One procedurally spawned billboard/mesh leaf (`CBillboardLeaf`, `FUN_10008390`).
#[derive(Clone, Debug)]
pub struct SpawnedLeaf {
    pub position: [f32; 3],
    pub normals: [[f32; 3]; 4],
    pub binormals: [[f32; 3]; 4],
    pub tangents: [[f32; 3]; 4],
    /// Packed RGBA corner colors (`0xFF_BB_GG_RR`, `+0x04..+0x13`).
    pub colors: [u32; 4],
    /// Quantized dimming scalar (`+0x01`, `(dimming * 255.0) as u8`).
    pub dimming_u8: u8,
    pub wind_weight1: f32,
    pub wind_weight2: f32,
    pub wind_matrix1: u8,
    pub wind_matrix2: u8,
    /// Card slot (`+0xb0`, `tex_idx * 2` or `tex_idx * 2 + 1`).
    pub card_index: u8,
    /// Rocking angle group index (`+0x00`).
    pub angle_index: u8,
}

/// Stored branch record used for LOD volume sorting and index strip emission (`CBranch`).
#[derive(Clone, Debug)]
struct BranchRecord {
    percent_of_parent: f32,
    vertices: Vec<SpineVertex>,
    cross_section_segments: u16,
    starting_offset: i32,
    volume: f32,
    fuzzy_volume: f32,
}

/// Output of `CTreeEngine::Compute` (branches + frond guides + discrete leaf LODs).
pub struct TreeEngineOutput {
    pub branches: IndexedGeometry,
    pub frond_guides: Vec<FrondGuide>,
    pub leaf_lods: Vec<Vec<SpawnedLeaf>>,
    pub leaf_sizes_used: Vec<[f32; 3]>,
    pub rng: SpeedTreeRng,
}

/// Shared execution state for `CTreeEngine::Compute` and recursive `CBranch::Compute`.
struct BranchCtx<'a> {
    spt: &'a SptFile,
    rng: SpeedTreeRng,
    msvc_rng: MsvcRng,
    rand_table: [f32; 1000],
    rand_rough_idx: usize,
    rand_freq_idx: usize,
    wind_index: i32,
    leaf_rot_counter: i32,
    leaf_indices: Vec<i32>,
    blossom_indices: Vec<i32>,
    leaf_sizes_used: Vec<[f32; 3]>,
    branch_geom: IndexedGeometry,
    /// Pre-order list of branches that participate in branch LODs (mirrors `FUN_10007bf0`).
    lod_branches: Vec<BranchRecord>,
    /// All active ancestor stack for parent-chain queries (blossom, frond skip, prune, leaf dimming).
    ancestors: Vec<AncestorInfo>,
    frond_guides: Vec<FrondGuide>,
    leaves: Vec<SpawnedLeaf>,
    /// Global branch-level leaf collision list (`DAT_100517c8`, when `placement_level == 1`).
    branch_leaves_space: Vec<[f32; 3]>,
}

#[derive(Clone, Debug)]
struct AncestorInfo {
    percent_of_parent: f32,
    base_pos: [f32; 3],
    spine_dirs: Vec<[f32; 3]>,
}

/// Executes `CTreeEngine::Compute` (`FUN_10038cf0`) and `BuildBranchLods` (`FUN_10038110`).
pub fn compute_tree_engine(spt: &SptFile) -> TreeEngineOutput {
    let seed = spt.seed;
    let mut rng = SpeedTreeRng::with_seed(seed);

    // Populate the 1000-entry random lookup table (`DAT_100507e8`, L49021-L49029).
    let mut rand_table = [0.0f32; 1000];
    for slot in &mut rand_table {
        *slot = rng.uniform(0.0, 1.0);
    }

    // Reseed and draw tree size (`L49030-L49034`).
    rng.reseed(seed);
    let f_size = rng.uniform(
        spt.tree_size - spt.tree_size_variance,
        spt.tree_size + spt.tree_size_variance,
    );

    // Seed MSVC rand() for flares (`L49035`).
    let msvc_rng = MsvcRng::new(spt.branch_level_for_weight as u32);

    // Scale leaf size_used by tree_size (`L49037-L49063`).
    let mut leaf_sizes_used: Vec<[f32; 3]> = spt.leaves.textures.iter().map(|t| t.size_used).collect();
    if spt.tree_size > 0.0 {
        for (i, tex) in spt.leaves.textures.iter().enumerate() {
            leaf_sizes_used[i][0] = tex.size[0] * spt.tree_size;
            leaf_sizes_used[i][1] = tex.size[1] * spt.tree_size;
        }
    }

    // Reseed RNG before branch recursion (`L49064`).
    rng.reseed(seed);

    let mut branch_geom = IndexedGeometry::default();
    branch_geom.set_num_lod_levels(spt.lod.num_branch_lods.max(0) as usize);

    // Build leaf/blossom texture index lists (`FUN_10007cd0`).
    let mut leaf_indices = Vec::new();
    let mut blossom_indices = Vec::new();
    for (i, tex) in spt.leaves.textures.iter().enumerate() {
        let idx = (i * 2) as i32;
        if tex.blossom {
            blossom_indices.push(idx);
            blossom_indices.push(idx + 1);
        } else {
            leaf_indices.push(idx);
            leaf_indices.push(idx + 1);
        }
    }

    let mut ctx = BranchCtx {
        spt,
        rng,
        msvc_rng,
        rand_table,
        rand_rough_idx: 0,
        rand_freq_idx: 0,
        wind_index: seed,
        leaf_rot_counter: 0,
        leaf_indices,
        blossom_indices,
        leaf_sizes_used,
        branch_geom,
        lod_branches: Vec::new(),
        ancestors: Vec::new(),
        frond_guides: Vec::new(),
        leaves: Vec::new(),
        branch_leaves_space: Vec::new(),
    };

    if !spt.branch_levels.is_empty() {
        let mut init_rot = RotMat3::IDENTITY;
        init_rot.rotate_z(spt.global_scale_supp);
        let init_dir = [0.0f32, 0.0, 1.0];
        let root_seed = seed;

        let mut root_record = BranchRecord {
            percent_of_parent: 0.0,
            vertices: Vec::new(),
            cross_section_segments: 0,
            starting_offset: -1,
            volume: 0.0,
            fuzzy_volume: 0.0,
        };
        // Reserve index 0 for root so pre-order matches `FUN_10007bf0`.
        ctx.lod_branches.push(root_record.clone());
        let _ = ctx.compute_branch(
            root_seed,
            f_size,
            0,
            [0.0, 0.0, 0.0],
            0.0,
            &init_rot,
            init_dir,
            1.0,
            1.0,
            root_seed,
            spt.branch_level_for_weight,
            -1.0,
            false,
            &mut root_record,
        );
        ctx.lod_branches[0] = root_record;
    }

    // Build discrete branch LODs (`FUN_10038110`).
    ctx.build_branch_lods();

    // Build discrete procedural leaf LODs (`FUN_100386b0`) BEFORE `CFrondEngine::Compute`
    // so the shared `SpeedTreeRng` advances identically to SpeedTree RT 4.1.
    let leaf_lods = super::leaf::build_leaf_lods(spt, &ctx.leaves, &ctx.leaf_sizes_used, &mut ctx.rng);

    TreeEngineOutput {
        branches: ctx.branch_geom,
        frond_guides: ctx.frond_guides,
        leaf_lods,
        leaf_sizes_used: ctx.leaf_sizes_used,
        rng: ctx.rng,
    }
}

impl<'a> BranchCtx<'a> {
    /// Checks frond branch disposition (`FUN_10003c20`):
    /// returns 0 (frond guide), 1 (normal branch), or 2 (skip completely).
    fn compute_frond_mode(&self, percent_of_parent: f32) -> i32 {
        if !self.spt.fronds.enabled {
            return 1;
        }
        let dist_thresh = self.spt.fronds.distance_f32;
        let dist_levels = self.spt.fronds.distance_percent as i32;
        let below_mode = self.spt.fronds.start_segment;
        let above_mode = self.spt.fronds.skip_factor;

        let mut pct = percent_of_parent;
        if dist_levels != 0 && !self.ancestors.is_empty() {
            // Walk up `dist_levels` parents (note: `this` itself is not yet in `ancestors` or is at top).
            // In C++ (`FUN_10003c20`), param_1 is `this` (whose `percent_of_parent` is not set yet! Wait:
            // L7480 is called BEFORE L7516 `this->percent = param_5`, so step 0 is `this->parent`?
            // Let's check exact loop at L2434-L2444:
            // iVar2 = 0; while (p != null) { if (p->parent == null || local_8 <= iVar2) { param_2 = p->pct; break; } iVar2++; p = p->parent; }
            // When `dist_levels` = N >= 1, it steps N times up from `this` (stopping at root if shallower),
            // taking `ancestor.percent_of_parent`. Since `ancestors` holds `[root, ..., parent]`:
            // 1 step up from `this` is `ancestors[len - 1]`, N steps up is `ancestors[len.saturating_sub(N)]`!
            let idx = self.ancestors.len().saturating_sub(dist_levels as usize);
            pct = self.ancestors[idx].percent_of_parent;
        }
        if dist_thresh >= 0.0 {
            if dist_thresh <= pct { below_mode } else { above_mode }
        } else {
            let neg = -dist_thresh;
            if pct <= neg { below_mode } else { above_mode }
        }
    }

    /// Checks whether a child branch at `pct` should be pruned (`FUN_10003d00`).
    /// Note: `self.ancestors` already has the current branch pushed at the top (`len - 1`).
    fn should_prune(&self, mut pct: f32, prune_levels: i32, prune_depth: f32, self_pct: f32) -> bool {
        if prune_levels != 0 {
            // Loop in FUN_10003d00 starts at `this` with uVar3 = 1:
            //   prune_levels == 1 -> `this->percent_of_parent` (`ancestors[len - 1]`)
            //   prune_levels == 2 -> `this->parent->percent_of_parent` (`ancestors[len - 2]`)
            //   prune_levels == k -> `ancestors[len.saturating_sub(k)]`
            if prune_levels <= 1 || self.ancestors.is_empty() {
                pct = self_pct;
            } else {
                let idx = self.ancestors.len().saturating_sub(prune_levels as usize);
                pct = self.ancestors[idx].percent_of_parent;
            }
        }
        if prune_depth >= 0.0 {
            pct < prune_depth
        } else {
            -prune_depth < pct
        }
    }

    /// Recursive `CBranch::Compute` (`FUN_100099d0`). Returns branch mode (0=frond, 1=branch, 2=skipped).
    #[allow(clippy::too_many_arguments)]
    fn compute_branch(
        &mut self,
        mut seed: i32,
        tree_size: f32,
        level: i32,
        start_pos: [f32; 3],
        percent_of_parent: f32,
        parent_rot: &RotMat3,
        parent_dir: [f32; 3],
        wind_w1: f32,
        wind_w2: f32,
        mut wind_m1: i32,
        mut wind_m2: i32,
        parent_radius: f32,
        is_root_branch: bool,
        out_record: &mut BranchRecord,
    ) -> i32 {
        self.leaf_rot_counter = 0;

        let mode = if level < self.spt.fronds.level {
            1
        } else {
            let m = self.compute_frond_mode(percent_of_parent);
            if m == 0 && is_root_branch {
                1
            } else if m == 2 {
                return 2;
            } else {
                m
            }
        };

        if level == self.spt.wind.wind_level {
            wind_m1 = self.wind_index;
            self.wind_index += 1;
        }
        if level == self.spt.wind.wind_level + 1 {
            wind_m2 = self.wind_index;
            self.wind_index += 1;
        }

        let info: &BranchLevelInfo = if is_root_branch {
            &self.spt.roots.branch
        } else {
            &self.spt.branch_levels[level as usize]
        };

        if mode == 1 && level >= self.spt.cluster_flag {
            out_record.starting_offset = self.branch_geom.vertex_counter as i32;
        }
        out_record.percent_of_parent = percent_of_parent;

        // Generate flares for branch mode (`FUN_100093f0`).
        let flares = if mode == 1 {
            self.compute_flares(info)
        } else {
            Vec::new()
        };

        let branch_len = info
            .length
            .evaluate_with_variance(percent_of_parent, &mut self.rng, false)
            * tree_size;
        let roll_deg = self.rng.uniform(-180.0, 180.0);
        let start_angle_deg = info
            .start_angle
            .evaluate_with_variance(percent_of_parent, &mut self.rng, false);
        let gravity = info
            .gravity
            .evaluate_with_variance(percent_of_parent, &mut self.rng, false);
        let mut base_radius = info
            .radius
            .evaluate_with_variance(percent_of_parent, &mut self.rng, false)
            * tree_size;
        if base_radius < 0.0 {
            base_radius = -base_radius;
        }
        let flexibility = info
            .flexibility
            .evaluate_with_variance(percent_of_parent, &mut self.rng, false);

        out_record.cross_section_segments = info.cross_section_segments as u16;
        let t_offset_rand = (roll_deg + 180.0) / 360.0 + percent_of_parent;

        let mut max_radius = info.radius.max * tree_size;
        if level > self.spt.cluster_flag && parent_radius > 0.0 {
            let cap = 0.85 * parent_radius;
            if cap < max_radius {
                max_radius = cap;
            }
        }
        if max_radius < base_radius {
            base_radius = max_radius;
        }

        let frond_radius = base_radius * info.radius_scale.evaluate_with_variance(0.0, &mut self.rng, false);
        let raw_num_verts = info.segments + 1;
        let mut num_verts = raw_num_verts;

        if mode == 0 && self.spt.fronds.use_guide_lods {
            num_verts = self.spt.fronds.num_lods_override + 1;
        } else {
            // Length-adaptive segment count (`info.fork_bias` = +0x1a8 = min_length_percent).
            let min_len_pct = info.fork_bias;
            if min_len_pct != 1.0 {
                let min_l = info.length.min * tree_size;
                let max_l = info.length.max * tree_size;
                if min_l < max_l {
                    let t = ((branch_len - min_l) / (max_l - min_l)).clamp(0.0, 1.0);
                    let f = raw_num_verts as f32 * min_len_pct;
                    num_verts = ((f + t * (raw_num_verts as f32 - f)) as i32).max(2);
                }
            }
            // Radius-adaptive cross-section segment count (`info.fork_angle` = +0x1ac = min_cs_percent).
            let min_cs_pct = info.fork_angle;
            if min_cs_pct != 1.0 {
                let min_r = info.radius.min * tree_size;
                let max_r = info.radius.max * tree_size;
                if min_r < max_r {
                    let t = ((base_radius - min_r) / (max_r - min_r)).clamp(0.0, 1.0);
                    let cs = f32::from(out_record.cross_section_segments);
                    let f = min_cs_pct * cs;
                    out_record.cross_section_segments = ((f + t * (cs - f)) as i32).max(3) as u16;
                }
            }
        }

        if num_verts < 2 {
            return mode;
        }

        let start_vert_idx = self.branch_geom.vertex_counter;
        let mut spine = vec![SpineVertex::default(); num_verts as usize];

        // Spine vertex 0 (`L7633-L7785`).
        spine[0].pos = start_pos;
        let mut above_floor = start_pos[2] >= self.spt.floor.value;

        let dist_z0 = info.disturbance.evaluate_variance_only(0.0, &mut self.rng);
        let dist_y0 = info.disturbance.evaluate_variance_only(0.0, &mut self.rng);

        let mut rot0 = *parent_rot;
        let axis_local = parent_rot.mul_col_vec(parent_dir);
        rot0.rotate_axis(roll_deg, axis_local);
        rot0.rotate_yz(dist_y0 + start_angle_deg, dist_z0);
        let dir0 = rot0.mul_row_vec([1.0, 0.0, 0.0]);
        spine[0].dir = dir0;
        spine[0].rot = rot0;
        spine[0].radius = info.radius_scale.evaluate_with_variance(0.0, &mut self.rng, true) * base_radius;

        let flex0 = info.flexibility_scale.evaluate_with_variance(0.0, &mut self.rng, false) * flexibility;

        // Gravity bend at vertex 0.
        let down = [0.0, 0.0, -1.0];
        let ang_to_down = (f64::from(vec3_angle(dir0, down)) * RAD_TO_DEG) as f32;
        let grav_factor = 1.0 - (90.0 - ang_to_down).abs() * (1.0 / 90.0);
        let grav_axis = vec3_normalize(vec3_cross(dir0, down));
        let angle_prof0 = info.angle_profile.evaluate_with_variance(0.0, &mut self.rng, false);
        let grav_deg0 = -((angle_prof0 - 0.5) * 2.0) * gravity * ang_to_down * grav_factor;
        let grav_mat0 = RotMat3::from_axis_angle(grav_deg0, grav_axis);
        spine[0].rot = spine[0].rot.mul(&grav_mat0);

        // Gnarl at vertex 0.
        let mut gnarl0 = info.gnarl_profile.evaluate(0.0) * info.gnarl;
        let gnarl_negate = if info.gnarl_unison {
            false
        } else {
            // Check `(int)roll_deg % 2 == 0` (`0x1000a16c`: `flds 0x24(%esp)` = roll_deg).
            let r_int = roll_deg as i32;
            if r_int % 2 == 0 {
                gnarl0 = -gnarl0;
                true
            } else {
                false
            }
        };
        let mut gnarl_mat0 = RotMat3::IDENTITY;
        gnarl_mat0.rotate_z(gnarl0);
        spine[0].rot = spine[0].rot.mul(&gnarl_mat0);
        spine[0].dir = spine[0].rot.mul_row_vec([1.0, 0.0, 0.0]);
        spine[0].fork_count = 0;

        let (mut w1_0, mut w2_0) = (wind_w1, wind_w2);
        self.compute_wind_weights(&mut w1_0, &mut w2_0, level, 0.0, flex0);
        spine[0].wind_weight1 = w1_0;
        spine[0].wind_weight2 = w2_0;

        let cs_pack0 = info.segment_packing.evaluate(0.0).clamp(0.0, 1.0);
        let cs0 = (3.0 + (f32::from(out_record.cross_section_segments) - 3.0) * cs_pack0) as i32;

        let mut active_frond_guide: Option<FrondGuide> = None;
        if mode == 1 {
            if level >= self.spt.cluster_flag {
                spine[0].cross_segments = cs0;
                self.compute_cross_section(
                    &spine[0],
                    0.0,
                    cs0,
                    info,
                    &flares,
                    w1_0,
                    w2_0,
                    wind_m1 as u8,
                    wind_m2 as u8,
                    t_offset_rand,
                    max_radius,
                    tree_size,
                    spine[0].radius,
                    branch_len,
                    gnarl_negate,
                );
            }
        } else {
            let mut fg = FrondGuide {
                vertices: Vec::with_capacity(num_verts as usize),
                radius: frond_radius,
                length: 0.0,
                width: 0.0,
                map_index: 0,
                angle_offset: 0.0,
                surface_area: 0.0,
            };
            fg.vertices.push(FrondGuideVertex {
                pos: spine[0].pos,
                rot: spine[0].rot,
                wind_weight1: w1_0,
                wind_weight2: w2_0,
                wind_matrix1: wind_m1 as u8,
                wind_matrix2: wind_m2 as u8,
            });
            active_frond_guide = Some(fg);
        }

        spine[0].running_length = 0.0;
        let mut running_len = 0.0f32;
        let base_ring_radius = spine[0].radius;

        // Spine vertices 1..num_verts (`L7790-L7950`).
        for i in 1..num_verts as usize {
            let raw_t = i as f32 / (num_verts - 1) as f32;
            let pct = f64::from(raw_t).powf(f64::from(info.flare_balance)) as f32; // +0x164 = segment packing exponent
            let seg_len = pct * branch_len - running_len;

            let cs_pack = info.segment_packing.evaluate(pct).clamp(0.0, 1.0);
            let cs_i = (3.0 + (f32::from(out_record.cross_section_segments) - 3.0) * cs_pack) as i32;

            let rad_i = info.radius_scale.evaluate_with_variance(pct, &mut self.rng, true) * base_radius;
            let flex_i = info.flexibility_scale.evaluate_with_variance(pct, &mut self.rng, false) * flexibility;

            let prev_rot = spine[i - 1].rot;
            let prev_dir = spine[i - 1].dir;
            let prev_pos = spine[i - 1].pos;

            let mut rot_i = prev_rot;
            let cur_dir = rot_i.mul_row_vec([1.0, 0.0, 0.0]);

            // Gravity bend.
            let ang_down = (f64::from(vec3_angle(cur_dir, down)) * RAD_TO_DEG) as f32;
            let gf = 1.0 - (90.0 - ang_down).abs() * (1.0 / 90.0);
            let g_axis = vec3_normalize(vec3_cross(cur_dir, down));
            let ap = info.angle_profile.evaluate_with_variance(pct, &mut self.rng, false);
            let g_deg = -((ap - 0.5) * 2.0) * gravity * ang_down * gf;
            let g_mat = RotMat3::from_axis_angle(g_deg, g_axis);
            rot_i = rot_i.mul(&g_mat);

            // Disturbance.
            let dist_z = info.disturbance.evaluate_variance_only(pct, &mut self.rng);
            let dist_y = info.disturbance.evaluate_variance_only(pct, &mut self.rng);
            rot_i.rotate_yz(dist_y, dist_z);

            // Gnarl.
            let mut gnarl_i = info.gnarl_profile.evaluate(pct) * info.gnarl;
            if gnarl_negate {
                gnarl_i = -gnarl_i;
            }
            let mut g_z = RotMat3::IDENTITY;
            g_z.rotate_z(gnarl_i);
            rot_i = rot_i.mul(&g_z);

            let dir_i = rot_i.mul_row_vec([1.0, 0.0, 0.0]);
            let mut pos_i = vec3_add(prev_pos, vec3_scale(prev_dir, seg_len));

            // Floor clipping (`L7903-L7915`).
            if self.spt.floor.enabled && above_floor && level >= self.spt.floor.level && pos_i[2] <= prev_pos[2] {
                let mut f = raw_t.powf(self.spt.floor.exponent);
                if pos_i[2] < self.spt.floor.value {
                    f *= self.spt.floor.bias;
                    pos_i[2] = (pos_i[2] - self.spt.floor.value) * f + self.spt.floor.value;
                }
            }
            if pos_i[2] >= self.spt.floor.value {
                above_floor = true;
            }

            let (mut wi1, mut wi2) = (wind_w1, wind_w2);
            self.compute_wind_weights(&mut wi1, &mut wi2, level, pct, flex_i);

            running_len += seg_len;
            spine[i] = SpineVertex {
                dir: dir_i,
                pos: pos_i,
                radius: rad_i,
                rot: rot_i,
                running_length: running_len,
                wind_weight1: wi1,
                wind_weight2: wi2,
                fork_count: 0,
                cross_segments: cs_i,
            };

            if mode == 1 {
                if level >= self.spt.cluster_flag {
                    self.compute_cross_section(
                        &spine[i],
                        pct,
                        cs_i,
                        info,
                        &flares,
                        wi1,
                        wi2,
                        wind_m1 as u8,
                        wind_m2 as u8,
                        t_offset_rand,
                        max_radius,
                        tree_size,
                        base_ring_radius,
                        branch_len,
                        gnarl_negate,
                    );
                }
            } else if let Some(fg) = &mut active_frond_guide {
                fg.vertices.push(FrondGuideVertex {
                    pos: pos_i,
                    rot: rot_i,
                    wind_weight1: wi1,
                    wind_weight2: wi2,
                    wind_matrix1: wind_m1 as u8,
                    wind_matrix2: wind_m2 as u8,
                });
            }
        }

        // Emit LOD 0 branch strip + rough normals (`L7951-L8100`).
        if mode == 1 {
            if level >= self.spt.cluster_flag {
                let mut strip = Vec::with_capacity(200);
                let mut local_off = 0i32;
                for i in 0..(num_verts as usize - 1) {
                    let n0 = spine[i].cross_segments;
                    let n1 = spine[i + 1].cross_segments;
                    let cnt = n0.max(n1);
                    let denom = cnt as f32 - 1.0;
                    for j in 0..cnt {
                        let u = j as f32 / denom;
                        let idx0 = (u * (n0 - 1) as f32) as i32;
                        let idx1 = (u * (n1 - 1) as f32) as i32;
                        strip.push(((n0 + start_vert_idx as i32 + idx1 + local_off) & 0xffff) as u32);
                        strip.push(((start_vert_idx as i32 + idx0 + local_off) & 0xffff) as u32);
                    }
                    let last_u = strip[strip.len() - 2];
                    strip.push(last_u);
                    strip.push(last_u);
                    local_off += n0;
                }
                self.branch_geom.add_strip(0, strip);

                // ComputeRoughNormals (`FUN_100038e0`, L8095-L8100).
                self.branch_geom.vertex_counter = (out_record.starting_offset as u16) as usize;
                let seam_bias = info.light_seam_profile.evaluate(percent_of_parent);
                self.compute_rough_normals(&spine, out_record.starting_offset, info, seam_bias);
            }
        } else if let Some(mut fg) = active_frond_guide {
            // Finalize frond guide (`CFrondEngine::EndGuide`, `FUN_1000e0c0`).
            let mut total_len = 0.0f32;
            for i in 0..fg.vertices.len().saturating_sub(1) {
                total_len += fast_distance(fg.vertices[i].pos, fg.vertices[i + 1].pos);
            }
            fg.length = total_len;
            let guide_count = self.frond_guides.len() + 1;
            if self.spt.fronds.textures.is_empty() {
                fg.map_index = 0;
                fg.width = total_len * 0.5;
                fg.angle_offset = 0.0;
            } else {
                let n_tex = self.spt.fronds.textures.len() as u32;
                let r = self.rng.uniform(0.0, 100_000.0) as u32;
                let map_idx = (r % n_tex) as u8;
                fg.map_index = map_idx;
                let tex = &self.spt.fronds.textures[map_idx as usize];
                let w = (tex.aspect_ratio * total_len * 0.5) * tex.size_scale;
                fg.width = w;
                let mut ang = self.rng.uniform(tex.min_angle_offset, tex.max_angle_offset);
                if (guide_count & 1) != 0 {
                    ang = -ang;
                }
                fg.angle_offset = ang;
            }
            fg.surface_area = total_len * fg.radius;
            self.frond_guides.push(fg);
        }

        // Compute child count + root count (`0x1000ae36..0x1000ae8e`, computed in x87 f64).
        let num_children = ((f64::from(info.frequency) / f64::from(tree_size)) * f64::from(branch_len)) as i32;
        let child_level = level + 1;
        let mut total_children = num_children;
        if child_level == self.spt.roots.level {
            let num_roots =
                ((f64::from(self.spt.roots.frequency) / f64::from(tree_size)) * f64::from(branch_len)) as i32;
            total_children += num_roots;
        }
        let saved_seed = seed;
        if is_root_branch {
            total_children = 0;
        }

        let is_leaf_level = child_level >= self.spt.branch_levels.len() as i32 - 1;

        // Push current branch onto ancestor stack for children.
        let spine_dirs: Vec<[f32; 3]> = spine.iter().map(|v| v.dir).collect();
        self.ancestors.push(AncestorInfo {
            percent_of_parent,
            base_pos: spine[0].pos,
            spine_dirs,
        });

        if !is_leaf_level || self.spt.precomputed_leaves.is_none() {
            for c in 0..total_children {
                let child_is_root = c >= num_children;
                if c == num_children {
                    self.rng.reseed(saved_seed);
                } else if !is_leaf_level && c < num_children {
                    seed += 3;
                    self.rng.reseed(seed);
                }

                // Choose spawn percent along parent branch (`L8139-L8202`).
                let mut child_pct = if child_is_root {
                    self.rng.uniform(self.spt.roots.first, self.spt.roots.last)
                } else if !is_leaf_level && c == 0 && child_level > self.spt.cluster_flag {
                    let lo = info.first_branch + (info.last_branch - info.first_branch) * 0.85;
                    let hi = info.first_branch + (info.last_branch - info.first_branch) * 0.95;
                    self.rng.uniform(lo, hi)
                } else {
                    self.rng.uniform(info.first_branch, info.last_branch)
                };

                if !child_is_root {
                    let span = info.last_branch - info.first_branch;
                    let norm_pct = ((child_pct - info.first_branch) / span).clamp(0.0, 1.0);
                    let freq_prob = info.frequency_profile.evaluate(norm_pct);
                    if freq_prob != 1.0 {
                        let r = self.rand_table[self.rand_freq_idx % 1000];
                        self.rand_freq_idx += 1;
                        if r > freq_prob {
                            continue;
                        }
                    }

                    // Forking (`L8163-L8171`).
                    if !is_leaf_level && info.fork_enabled {
                        let fork_roll = self.rng.uniform(0.0, 1.0);
                        // info.cross_section_profile_scale = +0x1bc = fork_bias
                        if fork_roll <= info.cross_section_profile_scale {
                            // info.prune_depth = +0x1c0 = fork_angle, info.prune_percent = +0x1c4 = fork_limit
                            child_pct = Self::compute_fork_percent(
                                &mut spine,
                                child_pct,
                                branch_len,
                                info.prune_depth,
                                info.prune_percent,
                            );
                            if child_pct < info.first_branch || child_pct > info.last_branch {
                                continue;
                            }
                        }
                    }
                }

                // Prune test (`FUN_10003d00`, L8204-L8206):
                // info.cross_section_resolution = +0x1b4 = prune_levels, info.fork_limit = +0x1b0 = prune_depth.
                if self.should_prune(
                    child_pct,
                    info.cross_section_resolution,
                    info.fork_limit,
                    percent_of_parent,
                ) {
                    continue;
                }

                let target_dist = child_pct * branch_len;
                let (seg_idx, seg_frac) = Self::vertex_at_distance(&spine, target_dist);
                let v0 = &spine[seg_idx];
                let v1 = &spine[seg_idx + 1];

                let child_w1 = v0.wind_weight1 + seg_frac * (v1.wind_weight1 - v0.wind_weight1);
                let child_w2 = v0.wind_weight2 + seg_frac * (v1.wind_weight2 - v0.wind_weight2);

                if !is_leaf_level && !child_is_root {
                    self.rng.reseed(seed);
                    let _ = self.rng.uniform(0.0, 100.0);
                }

                let child_pos = vec3_lerp(v0.pos, v1.pos, seg_frac);
                let child_norm_pct = if child_is_root {
                    if self.spt.roots.first == self.spt.roots.last {
                        1.0
                    } else {
                        (child_pct - self.spt.roots.first) / (self.spt.roots.last - self.spt.roots.first)
                    }
                } else if info.first_branch == info.last_branch {
                    1.0
                } else {
                    (child_pct - info.first_branch) / (info.last_branch - info.first_branch)
                };

                if is_leaf_level {
                    self.compute_leaf_branch(
                        tree_size,
                        child_level,
                        child_pos,
                        child_norm_pct,
                        &v0.rot,
                        v0.dir,
                        child_w1,
                        child_w2,
                        wind_m1 as u8,
                        wind_m2 as u8,
                    );
                } else {
                    let interp_rad = v0.radius + seg_frac * (v1.radius - v0.radius);
                    let (c_rot, c_dir, c_is_root) = if child_level == self.spt.cluster_flag {
                        (RotMat3::IDENTITY, [0.0, 0.0, 1.0], false)
                    } else {
                        (v0.rot, v0.dir, child_is_root)
                    };

                    let mut child_rec = BranchRecord {
                        percent_of_parent: 0.0,
                        vertices: Vec::new(),
                        cross_section_segments: 0,
                        starting_offset: -1,
                        volume: 0.0,
                        fuzzy_volume: 0.0,
                    };
                    // Tentatively push so pre-order matches `FUN_10007bf0`.
                    let child_slot = self.lod_branches.len();
                    self.lod_branches.push(child_rec.clone());
                    let child_mode = self.compute_branch(
                        seed,
                        tree_size,
                        child_level,
                        child_pos,
                        child_norm_pct,
                        &c_rot,
                        c_dir,
                        child_w1,
                        child_w2,
                        wind_m1,
                        wind_m2,
                        interp_rad,
                        c_is_root,
                        &mut child_rec,
                    );
                    if !self.spt.fronds.enabled || child_mode == 1 {
                        self.lod_branches[child_slot] = child_rec;
                    } else {
                        // Frond child was not retained in branch hierarchy (`L8268-L8326`).
                        self.lod_branches.truncate(child_slot);
                    }
                }
            }
        }

        self.ancestors.pop();

        if is_leaf_level {
            self.branch_leaves_space.clear();
        }

        // Compute branch volume (`FUN_100037d0`).
        let mut vol = 0.0f32;
        for i in 0..spine.len().saturating_sub(1) {
            vol += (spine[i].radius + spine[i + 1].radius) * fast_distance(spine[i].pos, spine[i + 1].pos);
        }
        out_record.volume = vol;
        out_record.vertices = spine;

        mode
    }

    /// Generates branch flares (`FUN_100093f0`).
    fn compute_flares(&mut self, info: &BranchLevelInfo) -> Vec<BranchFlare> {
        let n = info.num_flares;
        if n <= 0 {
            return Vec::new();
        }
        let mut flares = Vec::with_capacity(n as usize);
        let base_angle = self.msvc_rng.uniform(0.0, TWO_PI);
        let step = TWO_PI / n as f32;
        // Field offsets in BranchLevelInfo (see parse.rs default comments):
        // +0x16c = radial_influence (flare_balance)
        // +0x170 = radial_influence_var (radial_influence in deg)
        // +0x174 = radial_exponent (radial_influence_var in deg)
        // +0x178 = radial_distance (radial_exponent)
        // +0x17c = radial_distance_var (radial_distance)
        // +0x180 = length_distance (radial_distance_var)
        // +0x184 = length_distance_var (length_distance)
        // +0x188 = length_exponent (length_distance_var)
        // +0x18c = flare_seed (length_exponent)
        let balance = info.radial_influence;
        let rad_inf = info.radial_influence_var;
        let rad_inf_var = info.radial_exponent;
        let rad_exp = info.radial_distance;
        let rad_dist = info.radial_distance_var;
        let rad_dist_var = info.length_distance;
        let len_dist = info.length_distance_var;
        let len_dist_var = info.length_exponent;
        let len_exp = info.flare_seed;

        for i in 0..n {
            let min_step = balance * step;
            let r_step = self.msvc_rng.uniform(min_step, step);
            let mut angle = r_step * i as f32 + base_angle;
            if angle > TWO_PI {
                angle -= TWO_PI;
            }
            let r_inf =
                (f64::from(self.msvc_rng.uniform(rad_inf - rad_inf_var, rad_inf + rad_inf_var)) / RAD_TO_DEG) as f32;
            let l_dist = self.msvc_rng.uniform(len_dist - len_dist_var, len_dist + len_dist_var);
            let r_dist = self.msvc_rng.uniform(rad_dist - rad_dist_var, rad_dist + rad_dist_var);
            flares.push(BranchFlare {
                angle,
                radial_influence: r_inf,
                radial_exponent: rad_exp,
                length_distance: l_dist,
                length_exponent: len_exp,
                radial_distance: r_dist,
            });
        }
        flares
    }

    /// Computes wind weights for a spine vertex (`FUN_10003740`).
    fn compute_wind_weights(&self, w1: &mut f32, w2: &mut f32, level: i32, pct: f32, flex: f32) {
        let wl = self.spt.wind.wind_level;
        if level < wl {
            *w1 = 1.0;
            *w2 = 1.0;
        } else if level == wl {
            *w1 = 1.0 - pct * flex;
            *w2 = 1.0;
        } else if level == wl + 1 {
            *w2 = 1.0 - pct * flex;
        } else if self.spt.branch_wind_enabled {
            *w2 = *w2 + (0.0 - *w2) * flex;
        }
    }

    /// Computes UV coordinates for a branch cross-section vertex (`FUN_10003500`).
    #[allow(clippy::too_many_arguments)]
    fn compute_tex_coords(
        ctrl: &BranchTexCoordControl,
        u_frac: f32,
        pct: f32,
        t_offset_rand: f32,
        base_radius: f32,
        len_over_size: f32,
        negate_twist: bool,
    ) -> [f32; 2] {
        let twist = if negate_twist { -ctrl.twist } else { ctrl.twist };
        let t_scale = if ctrl.t_tile_absolute {
            ctrl.t_tile
        } else {
            ctrl.t_tile * len_over_size
        };
        let s_scale = if ctrl.s_tile_absolute {
            ctrl.s_tile
        } else {
            base_radius * ctrl.s_tile * TWO_PI
        };

        let s = if ctrl.clamp_s {
            let mut start = ctrl.s_offset * 90.0;
            if start >= 0.0 {
                while start > 360.0 {
                    start -= 360.0;
                }
                while start < 0.0 {
                    start += 360.0;
                }
            } else {
                start = 0.0;
            }
            let span = if s_scale == 0.0 { 0.0 } else { 360.0 / s_scale };
            let mut end = span + start;
            if end > 360.0 {
                start = 360.0 - span;
                end = 360.0;
            }
            let deg = (u_frac * 360.0).clamp(start, end);
            ctrl.clamp_s_left + (ctrl.clamp_s_right - ctrl.clamp_s_left) * ((deg - start) / span)
        } else {
            twist * pct + s_scale * u_frac + ctrl.s_offset
        };

        let t_rand = if ctrl.random_t_offset { t_offset_rand } else { 0.0 };
        let mut t = t_scale * (t_rand + pct) - ctrl.t_offset;
        if ctrl.clamp_t {
            t = t.clamp(0.0, 1.0);
            t = ctrl.clamp_t_bottom + t * (ctrl.clamp_t_top - ctrl.clamp_t_bottom);
        }
        [s, t]
    }

    /// Emits one cross-section ring of `cs_segs + 1` vertices (`FUN_100045c0`).
    #[allow(clippy::too_many_arguments)]
    fn compute_cross_section(
        &mut self,
        vert: &SpineVertex,
        pct: f32,
        cs_segs: i32,
        info: &BranchLevelInfo,
        flares: &[BranchFlare],
        w1: f32,
        w2: f32,
        m1: u8,
        m2: u8,
        t_offset_rand: f32,
        max_radius: f32,
        tree_size: f32,
        base_radius: f32,
        branch_len: f32,
        negate_twist: bool,
    ) {
        let mut seam_pos = vert.pos;
        let inv_cs = 1.0 / cs_segs as f32;
        let rough_prof = info.roughness_profile.evaluate(pct);
        let len_over_size = branch_len / tree_size;
        let row1 = vert.rot.row1();
        let row2 = vert.rot.row2();
        let mut u_frac = 0.0f32;

        for j in 0..=cs_segs {
            let theta = TWO_PI * u_frac;
            let [u, v] = Self::compute_tex_coords(
                &info.tex_controls[0],
                u_frac,
                pct,
                t_offset_rand,
                base_radius,
                len_over_size,
                negate_twist,
            );
            self.branch_geom.add_uv0(u, v, None);

            let (st, ct) = theta.sin_cos();
            let rad_dir = [
                st * row2[0] + ct * row1[0],
                st * row2[1] + ct * row1[1],
                st * row2[2] + ct * row1[2],
            ];
            let (st2, ct2) = (theta + HALF_PI).sin_cos();
            let tangent = [
                st2 * row2[0] + ct2 * row1[0],
                st2 * row2[1] + ct2 * row1[1],
                st2 * row2[2] + ct2 * row1[2],
            ];
            self.branch_geom.add_tangent(tangent);
            let binormal = vec3_cross(rad_dir, tangent);
            self.branch_geom.add_binormal(binormal);

            if j == cs_segs {
                self.branch_geom.add_position(seam_pos);
            } else {
                let mut flare_sum = 0.0f32;
                for flare in flares {
                    flare_sum += flare.distance(theta, pct);
                }
                let flare_scale = flare_sum + 1.0;

                let r = vert.radius;
                let ratio = r / max_radius;
                let rough_base = (info.rough_girth
                    * ratio
                    * tree_size
                    * rough_prof
                    * (info.rough_vertical_freq * pct).sin()
                    * (info.rough_horizontal_freq * pct).sin()
                    * (info.rough_horizontal_freq * theta).cos()
                    + r)
                    .min(max_radius);
                let rand_val = self.rand_table[self.rand_rough_idx % 1000];
                self.rand_rough_idx += 1;
                let final_r =
                    ((rand_val - 0.5) * 2.0) * info.rough_random * tree_size * ratio * rough_prof + rough_base;

                let pos = [
                    vert.pos[0] + final_r * rad_dir[0],
                    vert.pos[1] + final_r * rad_dir[1],
                    vert.pos[2] + final_r * rad_dir[2],
                ];
                let out_pos = if flare_scale == 1.0 {
                    pos
                } else {
                    [
                        vert.pos[0] + flare_scale * final_r * rad_dir[0],
                        vert.pos[1] + flare_scale * final_r * rad_dir[1],
                        vert.pos[2] + flare_scale * final_r * rad_dir[2],
                    ]
                };
                self.branch_geom.add_position(out_pos);
                if j == 0 {
                    seam_pos = out_pos;
                }
            }

            self.branch_geom.add_wind(w1, m1, w2, m2);
            u_frac += inv_cs;
            self.branch_geom.vertex_counter += 1;
        }
    }

    /// Computes smooth branch normals blended with light-seam reduction (`FUN_100038e0`).
    fn compute_rough_normals(
        &mut self,
        spine: &[SpineVertex],
        starting_offset: i32,
        info: &BranchLevelInfo,
        seam_bias: f32,
    ) {
        let num_verts = spine.len();
        let mut ring_off = 0i32;
        for s in 0..num_verts {
            let spine_dir = spine[s].dir;
            let cs = spine[s].cross_segments;
            let pct = s as f32 / (num_verts as f32 - 1.0);
            let prof = info.cross_section_packing.evaluate(pct);
            let blend = (pct.powf(0.5) * (1.0 - seam_bias) + seam_bias) * prof;

            for j in 0..=cs {
                let prev_j = if j == 0 { cs } else { j };
                let next_j = if j == cs { ring_off + 1 } else { ring_off + 1 + j };
                let p_prev = self.branch_geom.positions[(prev_j - 1 + ring_off + starting_offset) as usize];
                let p_next = self.branch_geom.positions[(next_j + starting_offset) as usize];
                let d_theta = vec3_normalize(vec3_sub(p_next, p_prev));

                let u = j as f32 / cs as f32;
                let lo_off = if s == 0 {
                    j
                } else {
                    let prev_cs = spine[s - 1].cross_segments;
                    (f64::from(u) * f64::from(prev_cs)) as i32 - prev_cs - 1
                };
                let hi_off = if s == num_verts - 1 {
                    j
                } else {
                    let next_cs = spine[s + 1].cross_segments;
                    (f64::from(u) * f64::from(next_cs)) as i32 + cs + 1
                };
                let p_lo = self.branch_geom.positions[(lo_off + ring_off + starting_offset) as usize];
                let p_hi = self.branch_geom.positions[(hi_off + ring_off + starting_offset) as usize];
                let d_len = vec3_normalize(vec3_sub(p_hi, p_lo));

                let mut n = vec3_cross(d_theta, d_len);
                if n == [0.0, 0.0, 0.0] {
                    n = spine_dir;
                }
                let blended = vec3_normalize(vec3_lerp(spine_dir, n, blend));
                self.branch_geom.add_normal(blended);
                self.branch_geom.vertex_counter += 1;
            }
            ring_off += cs + 1;
        }
    }

    /// Finds nearest spine vertex for forking (`FUN_10004b00`).
    fn compute_fork_percent(
        spine: &mut [SpineVertex],
        pct: f32,
        branch_len: f32,
        angle_limit_deg: f32,
        fork_limit: i32,
    ) -> f32 {
        let target = pct * branch_len;
        let n = spine.len();
        if n <= 1 {
            return -1.0;
        }
        let mut idx = 0usize;
        for (i, vert) in spine.iter().enumerate().skip(1) {
            if target < vert.running_length {
                idx = i - 1;
                break;
            }
        }
        if spine[idx + 1].running_length - target < target - spine[idx].running_length {
            idx += 1;
        }
        if idx < n - 1 && spine[idx].fork_count < fork_limit {
            spine[idx].fork_count += 1;
            let angle_deg = if idx > 0 {
                (f64::from(vec3_angle(spine[idx].dir, spine[idx - 1].dir)) * RAD_TO_DEG) as f32
            } else {
                180.0
            };
            if angle_deg >= angle_limit_deg {
                return spine[idx].running_length / branch_len;
            }
        }
        -1.0
    }

    /// Finds `(segment_index, frac)` along a branch spine (`FUN_10003860`).
    fn vertex_at_distance(spine: &[SpineVertex], dist: f32) -> (usize, f32) {
        let n = spine.len();
        if n <= 1 {
            return (0, 0.0);
        }
        let mut idx = 0usize;
        for (i, vert) in spine.iter().enumerate().skip(1) {
            if dist < vert.running_length {
                idx = i - 1;
                break;
            }
        }
        let d0 = spine[idx].running_length;
        let d1 = spine[idx + 1].running_length;
        let frac = (dist - d0) / (d1 - d0);
        (idx, frac)
    }

    /// Leaf bud placement (`FUN_10009680` -> `FUN_10008390`).
    #[allow(clippy::too_many_arguments)]
    fn compute_leaf_branch(
        &mut self,
        tree_size: f32,
        level: i32,
        start_pos: [f32; 3],
        percent_of_parent: f32,
        parent_rot: &RotMat3,
        parent_dir: [f32; 3],
        w1: f32,
        w2: f32,
        m1: u8,
        m2: u8,
    ) {
        let info = &self.spt.branch_levels[level as usize];
        let len = info
            .length
            .evaluate_with_variance(percent_of_parent, &mut self.rng, false)
            * tree_size;
        let step = len / info.segments as f32;
        let roll = self.rng.uniform(-180.0, 180.0);
        let axis = parent_rot.mul_col_vec(parent_dir);
        let mut rot = *parent_rot;
        rot.rotate_axis(roll, axis);
        rot.rotate_y(60.0);
        let dir = rot.mul_row_vec([1.0, 0.0, 0.0]);
        let leaf_pos = vec3_add(start_pos, vec3_scale(dir, step));
        let raw_normal = vec3_normalize(vec3_sub(leaf_pos, start_pos));
        let mut smoothed_dir = raw_normal;

        // Optional parent-relative normal vector (`0x10009875..0x10009940`).
        if let Some(parent) = self.ancestors.last()
            && !parent.spine_dirs.is_empty()
        {
            if self.spt.leaves.smooth_level == 0 {
                let idx = ((parent.spine_dirs.len() - 1) as f32 * percent_of_parent) as usize;
                smoothed_dir = parent.spine_dirs[idx.min(parent.spine_dirs.len() - 1)];
            } else {
                let up = (self.spt.leaves.smooth_level - 1) as usize;
                let anc_idx = self.ancestors.len().saturating_sub(1 + up);
                let origin = self.ancestors[anc_idx].base_pos;
                smoothed_dir = vec3_sub(leaf_pos, origin);
            }
        }
        let smoothed_dir = vec3_normalize(smoothed_dir);
        self.build_leaf(leaf_pos, percent_of_parent, raw_normal, smoothed_dir, w1, w2, m1, m2);
    }

    /// Blossom probability test (`FUN_10003390`).
    fn is_blossom(&mut self, mut pct: f32) -> bool {
        let b_level = self.spt.leaves.blossom_level;
        if b_level != 0 && !self.ancestors.is_empty() {
            let idx = self.ancestors.len().saturating_sub(b_level as usize);
            pct = self.ancestors[idx].percent_of_parent;
        }
        let dist = self.spt.leaves.blossom_distance;
        if dist >= 0.0 {
            if pct > dist {
                let r = self.rng.uniform(0.0, 1.0);
                return r <= self.spt.leaves.blossom_weight;
            }
        } else if pct < -dist {
            let r = self.rng.uniform(0.0, 1.0);
            return r <= self.spt.leaves.blossom_weight;
        }
        false
    }

    /// Spatial spacing check for a candidate leaf (`FUN_10004450`).
    fn room_for_leaf(&self, pos: [f32; 3], tex_idx: usize, use_branch_list: bool) -> bool {
        if self.spt.leaves.textures.is_empty() {
            return false;
        }
        let sz = self.leaf_sizes_used[tex_idx];
        let max_dim = sz[0].max(sz[1]);
        let tol = self.spt.leaves.spacing_tolerance * max_dim;
        if use_branch_list {
            for p in self.branch_leaves_space.iter().rev() {
                if pos[0] < p[0] + tol
                    && pos[0] > p[0] - tol
                    && pos[1] < p[1] + tol
                    && pos[1] > p[1] - tol
                    && pos[2] < p[2] + tol
                    && pos[2] > p[2] - tol
                {
                    return false;
                }
            }
        } else {
            for leaf in self.leaves.iter().rev() {
                let p = leaf.position;
                if pos[0] < p[0] + tol
                    && pos[0] > p[0] - tol
                    && pos[1] < p[1] + tol
                    && pos[1] > p[1] - tol
                    && pos[2] < p[2] + tol
                    && pos[2] > p[2] - tol
                {
                    return false;
                }
            }
        }
        true
    }

    /// Creates one `SpawnedLeaf` (`FUN_10008390`).
    #[allow(clippy::too_many_arguments)]
    fn build_leaf(
        &mut self,
        pos: [f32; 3],
        pct: f32,
        raw_normal: [f32; 3],
        mut normal: [f32; 3],
        w1: f32,
        w2: f32,
        m1: u8,
        m2: u8,
    ) {
        if self.spt.leaves.textures.is_empty() {
            return;
        }

        // Select texture/card index (blossom vs regular leaf, L6741-L6792).
        let use_blossom = !self.blossom_indices.is_empty() && self.is_blossom(pct);
        let card_slot = if use_blossom {
            let n = self.blossom_indices.len();
            let idx = if n > 1 {
                let r = self.rng.uniform(0.0, 100_000.0) as usize;
                r % n
            } else {
                0
            };
            self.blossom_indices[idx]
        } else {
            let n = self.leaf_indices.len();
            if n == 0 {
                return;
            }
            let idx = if n > 1 {
                let r = self.rng.uniform(0.0, 1_000_000.0) as usize;
                r % n
            } else {
                0
            };
            self.leaf_indices[idx]
        };

        let tex_idx = (card_slot / 2) as usize;

        // Placement collision check (`L6793-L6804`, `SIdvLeafInfo + 0x08`).
        match self.spt.leaves.collision_type {
            1 if !self.room_for_leaf(pos, tex_idx, true) => return,
            2 if !self.room_for_leaf(pos, tex_idx, false) => return,
            _ => {}
        }

        // Dimming (`L6806-L6820`).
        let mut dimming = 1.0f32;
        if self.spt.leaves.dimming_enabled {
            let mut dim_pct = pct;
            let dim_levels = self.spt.leaves.smooth_level;
            if dim_levels > 0 {
                for anc in self.ancestors.iter().rev().take(dim_levels as usize) {
                    dim_pct *= anc.percent_of_parent;
                }
            }
            dimming = (1.0 - dim_pct) * (1.0 - self.spt.leaves.dimming_scalar) + dim_pct;
        }

        // Random rocking angle group & dimming byte (`0x10008681..0x100086ae`).
        let r_ang = self.rng.uniform(0.0, 10_000.0) as i32;
        let num_groups = self.spt.leaves.num_rocking_groups.max(1);
        let angle_idx = (r_ang % num_groups) as u8;
        let dimming_u8 = (f64::from(dimming) * 255.0) as i32 as u8;

        let tex_info = &self.spt.leaves.textures[tex_idx];
        if fast_magnitude(raw_normal) >= 0.0001 {
            normal = vec3_lerp(normal, raw_normal, tex_info.color_variance);
        }
        let mut n = vec3_normalize(normal);
        let orig_n = n;
        let up = [0.0f32, 0.0, 1.0];

        if tex_info.use_meshes {
            n = vec3_normalize(vec3_lerp(n, up, tex_info.hang));
        }
        let mut tang = vec3_normalize(vec3_cross(n, up));
        let mut binorm = vec3_normalize(vec3_cross(tang, n));
        if fast_magnitude(tang) < 0.5 {
            let neg = vec3_neg(orig_n);
            binorm = vec3_normalize([neg[0], neg[1], 0.0]);
            tang = vec3_normalize(vec3_cross(n, binorm));
        }

        if tex_info.use_meshes && tex_info.rotate != 0.0 {
            let mut m = RotMat3 {
                m: [
                    tang[0], tang[1], tang[2], binorm[0], binorm[1], binorm[2], n[0], n[1], n[2],
                ],
            };
            let idx = (self.leaf_rot_counter as usize) % 1000;
            self.leaf_rot_counter += 1;
            let rot_angle = ((f64::from(self.rand_table[idx]) * 2.0) * f64::from(tex_info.rotate)
                - f64::from(tex_info.rotate)) as f32;
            m.rotate_z(rot_angle);
            tang = [m.m[0], m.m[1], m.m[2]];
            binorm = [m.m[3], m.m[4], m.m[5]];
            n = [m.m[6], m.m[7], m.m[8]];
        }

        let (normals, tangents, binormals) = if !self.spt.leaves.smooth_normals || tex_info.use_meshes {
            ([n; 4], [tang; 4], [binorm; 4])
        } else {
            let spread = self.spt.leaves.smooth_weight;
            let z_blend = (f64::from(spread) / 100.0) as f32;
            let base_m = RotMat3 {
                m: [
                    tang[0], tang[1], tang[2], binorm[0], binorm[1], binorm[2], n[0], n[1], n[2],
                ],
            };
            let corner_angles = [-spread, spread, spread, -spread];
            let corner_z = [[0.0, 0.0, 1.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0], [0.0, 0.0, -1.0]];
            let mut ns = [[0.0; 3]; 4];
            let mut ts = [[0.0; 3]; 4];
            let mut bs = [[0.0; 3]; 4];
            for k in 0..4 {
                let mut m = base_m;
                m.rotate_y(corner_angles[k]);
                let mut cn = m.mul_row_vec([0.0, 0.0, 1.0]);
                cn = vec3_normalize(vec3_lerp(cn, corner_z[k], z_blend));
                let ct = vec3_normalize(vec3_cross(cn, up));
                let cb = vec3_normalize(vec3_cross(ct, cn));
                ns[k] = cn;
                ts[k] = ct;
                bs[k] = cb;
            }
            (ns, ts, bs)
        };

        let c_var = self.rng.uniform(-tex_info.color_variance, tex_info.color_variance);
        let color = [
            tex_info.color[0] + c_var,
            tex_info.color[1] + c_var,
            tex_info.color[2] + c_var,
        ];
        let packed = super::leaf::pack_leaf_color(color, dimming_u8, true);

        self.leaves.push(SpawnedLeaf {
            position: pos,
            normals,
            binormals,
            tangents,
            colors: [packed; 4],
            dimming_u8,
            wind_weight1: w1.clamp(0.0, 1.0),
            wind_weight2: w2.clamp(0.0, 1.0),
            wind_matrix1: m1,
            wind_matrix2: m2,
            card_index: card_slot as u8,
            angle_index: angle_idx,
        });
        if self.spt.leaves.collision_type == 1 {
            self.branch_leaves_space.push(pos);
        }
    }

    /// Builds discrete branch LOD strips by volume sorting (`FUN_10038110` + `FUN_100077c0`).
    fn build_branch_lods(&mut self) {
        let mut branch_ids: Vec<usize> = if self.branch_geom.positions.is_empty() {
            Vec::new()
        } else {
            (0..self.lod_branches.len()).collect()
        };

        let mut total_vol = 0.0f32;
        let mut largest_vol = 0.0f32;
        for &id in &branch_ids {
            let v = self.lod_branches[id].volume.max(0.0);
            total_vol += v;
            if v > largest_vol {
                largest_vol = v;
            }
        }

        let large_thresh = (1.0 - self.spt.lod.branch_large_pct) * largest_vol;
        let mut large_ids: Vec<usize> = Vec::new();
        let mut i = 0usize;
        while i < branch_ids.len() {
            let id = branch_ids[i];
            let v = self.lod_branches[id].volume;
            if v <= large_thresh {
                let r = self.rng.uniform(0.0, self.spt.lod.branch_fudge_factor);
                let fuzzy = ((1.0 - r) * v + largest_vol * r).max(0.0);
                self.lod_branches[id].fuzzy_volume = fuzzy;
                i += 1;
            } else {
                large_ids.push(id);
                branch_ids.remove(i);
            }
        }

        // Sort descending by `fuzzy_volume` (for large branches, `fuzzy_volume` defaults to 0.0;
        // wait: in C++ `FUN_10007c80` sorts descending by `*(branch + 0x2c)` = `fuzzy_volume`!).
        branch_ids.sort_by(|&a, &b| {
            self.lod_branches[b]
                .fuzzy_volume
                .total_cmp(&self.lod_branches[a].fuzzy_volume)
        });
        large_ids.sort_by(|&a, &b| {
            self.lod_branches[b]
                .fuzzy_volume
                .total_cmp(&self.lod_branches[a].fuzzy_volume)
        });
        // Prepend each element of `large_ids` at index 0 (`L48570-L48585`).
        for id in large_ids {
            branch_ids.insert(0, id);
        }

        let num_lods = self.spt.lod.num_branch_lods.max(0) as usize;
        for lod in 0..num_lods {
            if lod == 0 {
                self.branch_geom.clear_lod_strips(0);
            }
            let pct = if num_lods < 2 {
                1.0
            } else {
                let min_v = self.spt.lod.branch_min_volume_pct;
                let max_v = self.spt.lod.branch_max_volume_pct;
                min_v + (max_v - min_v) * (lod as f32 / (num_lods - 1) as f32)
            };
            let target_vol = pct * total_vol;

            let mut acc_vol = 0.0f32;
            let mut count = 0usize;
            for &id in &branch_ids {
                if acc_vol >= target_vol {
                    break;
                }
                acc_vol += self.lod_branches[id].volume;
                count += 1;
            }

            if lod == 0 && count == 0 {
                self.branch_geom.add_strip(0, Vec::new());
            } else {
                for &id in &branch_ids[..count] {
                    self.emit_branch_lod_strip(id, lod);
                }
            }
        }
    }

    /// Emits triangle strip for one branch at a given LOD (`FUN_100077c0`).
    fn emit_branch_lod_strip(&mut self, id: usize, lod: usize) {
        let rec = &self.lod_branches[id];
        if rec.cross_section_segments <= 1 || rec.starting_offset == -1 {
            return;
        }
        let n_verts = rec.vertices.len();
        if n_verts < 2 {
            return;
        }
        let mut strip = Vec::with_capacity(200);
        let mut local_off = 0i32;
        for i in 0..(n_verts - 1) {
            let n0 = rec.vertices[i].cross_segments;
            let n1 = rec.vertices[i + 1].cross_segments;
            let cnt = (n0 + 1).max(n1 + 1);
            let denom = cnt as f32 - 1.0;
            for j in 0..cnt {
                let u = j as f32 / denom;
                let idx0 = (f64::from(u) * f64::from(n0) + 0.5) as i32;
                let idx1 = (f64::from(u) * f64::from(n1) + 0.5) as i32;
                strip.push(((local_off + (n0 + 1) + idx1 + rec.starting_offset) & 0xffff) as u32);
                strip.push(((local_off + idx0 + rec.starting_offset) & 0xffff) as u32);
            }
            let last_u = strip[strip.len() - 2];
            strip.push(last_u);
            strip.push(last_u);
            local_off += n0 + 1;
        }
        self.branch_geom.add_strip(lod, strip);
    }
}
