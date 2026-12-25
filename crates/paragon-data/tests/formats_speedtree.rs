//! Oracle verification tests for pure-Rust SpeedTree wind and tree generation against
//! pre-baked `speedtreert.dll` outputs in `<game>/paragon/speedtree` when present.

mod common;

use std::collections::BTreeSet;
use std::sync::Arc;

use paragon_assets::Index;
use paragon_formats::hash::Fnv1a64;
use paragon_formats::speedtree::branch::compute_tree_engine;
use paragon_formats::speedtree::parse::SptFile;
use paragon_formats::speedtree::wind::{WIND_BLEND, WIND_SAMPLES, WIND_TEXELS, generate_wind_table_bytes};

fn wind_cache_hash(values: &[f32; 9]) -> u64 {
    let mut h = Fnv1a64::new();
    h.update(b"PTRE8");
    h.update_iter(values.iter().flat_map(|v| v.to_bits().to_le_bytes()));
    h.finish()
}

/// The samples `speedtreert.dll` simulated match. The loop's cross-fade is Paragon's own and is left out: oracles baked
/// before ce1394cc7 blend its matrices linearly, and their cache key is the same (#649).
#[test]
fn wind_tables_match_speedtreert_oracles() {
    let Some(game) = common::open::<std::path::PathBuf>() else {
        return;
    };
    let Some(index) = common::open::<Arc<Index>>() else {
        return;
    };
    let cache_dir = game.join("paragon").join("speedtree");
    if !cache_dir.is_dir() {
        return;
    }

    let mut seen = BTreeSet::new();
    let mut compared = 0usize;
    let mut max_err_all = 0.0f32;
    let mut worst_info = String::new();

    for name in index.names() {
        if !name.ends_with(".wnd") {
            continue;
        }
        let Ok(bytes) = index.read(&name) else { continue };
        let Some(values) = paragon_assets::wind_read(&bytes) else {
            continue;
        };
        let hash = wind_cache_hash(&values);
        if !seen.insert(hash) {
            continue;
        }
        let oracle_path = cache_dir.join(format!("wind-{hash:016x}.pwnd"));
        let Ok(oracle) = std::fs::read(&oracle_path) else {
            continue;
        };
        let oracle_data = &oracle[20..];
        let ours = generate_wind_table_bytes(&values);
        assert_eq!(ours.len(), oracle_data.len(), "{name}: byte length mismatch");

        let mut max_err = 0.0f32;
        let mut worst_idx = 0usize;
        let mut worst_pair = (0.0f32, 0.0f32);
        for (idx, (&a, &b)) in ours
            .as_chunks::<4>()
            .0
            .iter()
            .zip(oracle_data.as_chunks::<4>().0)
            .enumerate()
            .filter(|(idx, _)| idx / (WIND_TEXELS * 4) % WIND_SAMPLES >= WIND_BLEND)
        {
            let fa = f32::from_le_bytes(a);
            let fb = f32::from_le_bytes(b);
            let err = (fa - fb).abs();
            if err > max_err {
                max_err = err;
                worst_idx = idx;
                worst_pair = (fa, fb);
            }
        }
        if max_err > max_err_all {
            max_err_all = max_err;
            worst_info = format!(
                "{name} (values={values:?}) idx={worst_idx} ours={} oracle={} err={max_err}",
                worst_pair.0, worst_pair.1
            );
        }
        compared += 1;
    }
    println!("Compared {compared} unique .pwnd oracles; max_err={max_err_all:.6e} ({worst_info})");
    assert!(compared > 0, "expected at least one .pwnd oracle");
    assert!(
        max_err_all < 1e-4,
        "wind mismatch: max_err={max_err_all} ({worst_info})"
    );
}

#[allow(dead_code)]
struct OracleIndexed {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    binormals: Vec<[f32; 3]>,
    tangents: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    wind_weights: Vec<[f32; 2]>,
    wind_matrices: Vec<[u8; 2]>,
    lods: Vec<Vec<u32>>,
}

#[allow(dead_code)]
struct OracleCardMesh {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

#[allow(dead_code)]
struct OracleCard {
    width: f32,
    height: f32,
    pivot: [f32; 2],
    angles: [f32; 2],
    uv: [[f32; 2]; 4],
    mesh: Option<OracleCardMesh>,
}

#[allow(dead_code)]
struct OracleLeaves {
    centres: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    binormals: Vec<[f32; 3]>,
    tangents: Vec<[f32; 3]>,
    dimming: Vec<f32>,
    wind_weights: Vec<[f32; 2]>,
    wind_matrices: Vec<[u8; 2]>,
    cards: Vec<u8>,
    card_table: Vec<OracleCard>,
}

#[allow(dead_code)]
struct OracleLodValues {
    branch: i32,
    branch_alpha: f32,
    frond: i32,
    frond_alpha: f32,
    leaves: [i32; 2],
    leaf_alphas: [f32; 2],
    billboard_fade: f32,
}

#[allow(dead_code)]
struct OracleCollision {
    kind: i32,
    position: [f32; 3],
    dimensions: [f32; 3],
    angles: [f32; 3],
}

#[allow(dead_code)]
struct OraclePtree {
    bbox_min: [f32; 3],
    bbox_max: [f32; 3],
    tree_size: f32,
    tree_size_variance: f32,
    bark: String,
    bark_normal: String,
    composite: String,
    composite_normal: String,
    billboard_maps: (String, String),
    branches: OracleIndexed,
    fronds: OracleIndexed,
    leaves: Vec<OracleLeaves>,
    leaf_scalars: [f32; 2],
    billboard_width: f32,
    billboard_height: f32,
    billboard_images: Vec<[f32; 8]>,
    billboard_transition: f32,
    billboard_light: [f32; 2],
    lods: Vec<OracleLodValues>,
    collision: Vec<OracleCollision>,
}

struct PtreeReader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> PtreeReader<'a> {
    fn take(&mut self, n: usize) -> &'a [u8] {
        let out = &self.bytes[self.at..self.at + n];
        self.at += n;
        out
    }

    fn pad(&mut self) {
        self.at = self.at.next_multiple_of(4);
    }

    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.take(4).try_into().unwrap())
    }

    fn f32(&mut self) -> f32 {
        f32::from_bits(self.u32())
    }

    fn floats<const N: usize>(&mut self, n: usize) -> Vec<[f32; N]> {
        self.take(n * N * 4)
            .chunks_exact(N * 4)
            .map(|chunk| {
                let mut arr = [0.0f32; N];
                for (dst, &b) in arr.iter_mut().zip(chunk.as_chunks::<4>().0) {
                    *dst = f32::from_le_bytes(b);
                }
                arr
            })
            .collect()
    }

    fn string(&mut self) -> String {
        let n = self.u32() as usize;
        let s = String::from_utf8_lossy(self.take(n)).into_owned();
        self.pad();
        s
    }

    fn indexed(&mut self) -> OracleIndexed {
        let _alpha_test = self.f32();
        let n = self.u32() as usize;
        let positions = self.floats::<3>(n);
        let normals = self.floats::<3>(n);
        let binormals = self.floats::<3>(n);
        let tangents = self.floats::<3>(n);
        let uv = self.floats::<2>(n);
        let _detail = self.take(n * 8);
        let wind_weights = self.floats::<2>(n);
        let wind_matrices = self.take(n * 2).as_chunks::<2>().0.to_vec();
        self.pad();
        let lod_count = self.u32() as usize;
        let mut lods = Vec::with_capacity(lod_count);
        for _ in 0..lod_count {
            let count = self.u32() as usize;
            let indices = self
                .take(count * 4)
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&b| u32::from_le_bytes(b))
                .collect();
            lods.push(indices);
        }
        OracleIndexed {
            positions,
            normals,
            binormals,
            tangents,
            uv,
            wind_weights,
            wind_matrices,
            lods,
        }
    }

    fn card(&mut self) -> OracleCard {
        let [width, height, px, py, a0, a1] = self.floats::<6>(1)[0];
        let uv_v = self.floats::<2>(4);
        let count = self.u32() as usize;
        let mesh = if count > 0 {
            let positions = self.floats::<3>(count);
            let normals = self.floats::<3>(count);
            let uv = self.floats::<2>(count);
            let icount = self.u32() as usize;
            let indices = self
                .take(icount * 4)
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&b| u32::from_le_bytes(b))
                .collect();
            Some(OracleCardMesh {
                positions,
                normals,
                uv,
                indices,
            })
        } else {
            None
        };
        OracleCard {
            width,
            height,
            pivot: [px, py],
            angles: [a0, a1],
            uv: [uv_v[0], uv_v[1], uv_v[2], uv_v[3]],
            mesh,
        }
    }

    fn parse(bytes: &'a [u8]) -> OraclePtree {
        let mut r = Self { bytes, at: 0 };
        assert_eq!(r.take(4), b"PTRE");
        assert_eq!(r.u32(), 8);
        let bbox = r.floats::<3>(2);
        let tree_size = r.f32();
        let tree_size_variance = r.f32();
        let bark = r.string();
        let bark_normal = r.string();
        let composite = r.string();
        let composite_normal = r.string();
        let billboard_maps = (r.string(), r.string());
        let branches = r.indexed();
        let fronds = r.indexed();
        let leaf_lod_count = r.u32() as usize;
        let mut leaves = Vec::with_capacity(leaf_lod_count);
        for _ in 0..leaf_lod_count {
            let n = r.u32() as usize;
            let centres = r.floats::<3>(n);
            let normals = r.floats::<3>(n * 4);
            let binormals = r.floats::<3>(n);
            let tangents = r.floats::<3>(n);
            let dimming = r
                .take(n * 4)
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&b| f32::from_le_bytes(b))
                .collect();
            let wind_weights = r.floats::<2>(n);
            let _colors = r.take(n * 4);
            let _maps = r.take(n);
            let cards = r.take(n).to_vec();
            let wind_matrices = r.take(n * 2).as_chunks::<2>().0.to_vec();
            r.pad();
            let card_count = r.u32() as usize;
            let card_table = (0..card_count).map(|_| r.card()).collect();
            leaves.push(OracleLeaves {
                centres,
                normals,
                binormals,
                tangents,
                dimming,
                wind_weights,
                wind_matrices,
                cards,
                card_table,
            });
        }
        let leaf_scalars = [r.f32(), r.f32()];
        let billboard_width = r.f32();
        let billboard_height = r.f32();
        let images_count = r.u32() as usize;
        let billboard_images = r.floats::<8>(images_count);
        let billboard_transition = r.f32();
        let billboard_light = [r.f32(), r.f32()];
        let lod_samples = r.u32() as usize;
        let mut lods = Vec::with_capacity(lod_samples);
        for _ in 0..lod_samples {
            lods.push(OracleLodValues {
                branch: r.u32() as i32,
                branch_alpha: r.f32(),
                frond: r.u32() as i32,
                frond_alpha: r.f32(),
                leaves: [r.u32() as i32, r.u32() as i32],
                leaf_alphas: [r.f32(), r.f32()],
                billboard_fade: r.f32(),
            });
        }
        let obj_count = r.u32() as usize;
        let mut collision = Vec::with_capacity(obj_count);
        for _ in 0..obj_count {
            let kind = r.u32() as i32;
            let position = [r.f32(), r.f32(), r.f32()];
            let dimensions = [r.f32(), r.f32(), r.f32()];
            let angles = [r.f32(), r.f32(), r.f32()];
            collision.push(OracleCollision {
                kind,
                position,
                dimensions,
                angles,
            });
        }
        OraclePtree {
            bbox_min: bbox[0],
            bbox_max: bbox[1],
            tree_size,
            tree_size_variance,
            bark,
            bark_normal,
            composite,
            composite_normal,
            billboard_maps,
            branches,
            fronds,
            leaves,
            leaf_scalars,
            billboard_width,
            billboard_height,
            billboard_images,
            billboard_transition,
            billboard_light,
            lods,
            collision,
        }
    }
}

fn tree_cache_key(name: &str, bytes: &[u8]) -> String {
    let mut h = Fnv1a64::new();
    h.update(b"PTRE8");
    h.update(bytes);
    format!("{}-{:016x}", name.trim_end_matches(".spt"), h.finish())
}

#[test]
fn spt_parse_and_metadata_match_oracles() {
    let Some(game) = common::open::<std::path::PathBuf>() else {
        return;
    };
    let Some(index) = common::open::<Arc<Index>>() else {
        return;
    };
    let cache_dir = game.join("paragon").join("speedtree");
    if !cache_dir.is_dir() {
        return;
    }

    let mut spt_names: Vec<String> = index.names().filter(|n| n.ends_with(".spt")).collect();
    spt_names.sort();
    spt_names.dedup();

    let mut parsed_count = 0usize;
    let mut compared_count = 0usize;
    let mut parse_errors = Vec::new();
    let mut mismatches = Vec::new();

    // Corpus feature statistics to guide Milestone 3
    let mut with_branches = 0usize;
    let mut with_fronds = 0usize;
    let mut with_leaves = 0usize;
    let mut with_precomputed_leaves = 0usize;
    let mut with_leaf_meshes = 0usize;
    let mut with_roots = 0usize;
    let mut with_flares = 0usize;
    let mut with_frond_extrusion = 0usize;
    let mut with_frond_blade = 0usize;
    let mut with_collision = 0usize;
    let mut with_billboard = 0usize;
    let mut max_lod_err = 0.0f32;

    for name in &spt_names {
        let Ok(bytes) = index.read(name) else {
            continue;
        };
        let spt = match SptFile::parse(&bytes) {
            Ok(s) => s,
            Err(e) => {
                parse_errors.push(format!("{name}: {e}"));
                continue;
            }
        };
        parsed_count += 1;

        if spt.precomputed_leaves.is_some() {
            with_precomputed_leaves += 1;
        }
        if !spt.leaf_meshes.is_empty() {
            with_leaf_meshes += 1;
        }
        if spt.roots.level != 0 || spt.roots.frequency > 0.0 {
            with_roots += 1;
        }
        if spt.branch_levels.iter().any(|b| b.num_flares > 0) {
            with_flares += 1;
        }
        if spt.fronds.enabled {
            if spt.fronds.frond_type == 1 {
                with_frond_extrusion += 1;
            } else if spt.fronds.frond_type == 0 {
                with_frond_blade += 1;
            }
        }

        let key = tree_cache_key(name, &bytes);
        let oracle_path = cache_dir.join(format!("{key}.ptree"));
        let Ok(oracle_bytes) = std::fs::read(&oracle_path) else {
            continue;
        };
        let oracle = PtreeReader::parse(&oracle_bytes);
        compared_count += 1;

        if !oracle.branches.positions.is_empty() {
            with_branches += 1;
        }
        if !oracle.fronds.positions.is_empty() {
            with_fronds += 1;
        }
        if oracle.leaves.iter().any(|l| !l.centres.is_empty()) {
            with_leaves += 1;
        }
        if !oracle.collision.is_empty() {
            with_collision += 1;
        }
        if !oracle.billboard_images.is_empty() {
            with_billboard += 1;
        }

        // 1. Tree size / variance
        if (spt.tree_size - oracle.tree_size).abs() > 1e-4
            || (spt.tree_size_variance - oracle.tree_size_variance).abs() > 1e-4
        {
            mismatches.push(format!(
                "{name}: tree_size ({}, {}) vs oracle ({}, {})",
                spt.tree_size, spt.tree_size_variance, oracle.tree_size, oracle.tree_size_variance
            ));
        }

        // 2. MapBank strings (0=diffuse, 2=normal)
        let mb = &spt.map_bank;
        let ours_maps = [
            mb.branch_maps[0].as_str(),
            mb.branch_maps[2].as_str(),
            mb.composite_maps[0].as_str(),
            mb.composite_maps[2].as_str(),
            mb.billboard_maps[0].as_str(),
            mb.billboard_maps[2].as_str(),
        ];
        let oracle_maps = [
            oracle.bark.as_str(),
            oracle.bark_normal.as_str(),
            oracle.composite.as_str(),
            oracle.composite_normal.as_str(),
            oracle.billboard_maps.0.as_str(),
            oracle.billboard_maps.1.as_str(),
        ];
        if ours_maps != oracle_maps {
            mismatches.push(format!(
                "{name}: map_bank mismatch:\n  ours:   {ours_maps:?}\n  oracle: {oracle_maps:?}"
            ));
        }

        // 3. Leaf scalars
        let ours_scalars = [spt.wind.leaf_rock_scalar, spt.wind.leaf_rustle_scalar];
        if (ours_scalars[0] - oracle.leaf_scalars[0]).abs() > 1e-5
            || (ours_scalars[1] - oracle.leaf_scalars[1]).abs() > 1e-5
        {
            mismatches.push(format!(
                "{name}: leaf_scalars {ours_scalars:?} vs oracle {:?}",
                oracle.leaf_scalars
            ));
        }

        // 4. Billboard 360 UVs, transition, light scalars
        let ours_bb_uvs = spt.billboard_360_uvs();
        if ours_bb_uvs.len() == oracle.billboard_images.len() {
            for (i, (a, b)) in ours_bb_uvs.iter().zip(&oracle.billboard_images).enumerate() {
                let err = a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
                if err > 1e-5 {
                    mismatches.push(format!(
                        "{name}: billboard_images[{i}] err={err} ours={a:?} oracle={b:?}"
                    ));
                    break;
                }
            }
        } else {
            mismatches.push(format!(
                "{name}: billboard_images len {} vs oracle {}",
                ours_bb_uvs.len(),
                oracle.billboard_images.len()
            ));
        }
        if !oracle.billboard_images.is_empty() {
            if (spt.lod.billboard_transition - oracle.billboard_transition).abs() > 1e-5 {
                mismatches.push(format!(
                    "{name}: billboard_transition {} vs oracle {}",
                    spt.lod.billboard_transition, oracle.billboard_transition
                ));
            }
            let ours_light = spt.light_params.billboard_light_scalars();
            if (ours_light[0] - oracle.billboard_light[0]).abs() > 1e-5
                || (ours_light[1] - oracle.billboard_light[1]).abs() > 1e-5
            {
                mismatches.push(format!(
                    "{name}: billboard_light {ours_light:?} vs oracle {:?}",
                    oracle.billboard_light
                ));
            }
        }

        // 5. Collision objects
        if spt.collision.len() == oracle.collision.len() {
            for (i, (a, b)) in spt.collision.iter().zip(&oracle.collision).enumerate() {
                let kind_i32 = a.kind as i32;
                let pos_err = a
                    .position
                    .iter()
                    .zip(b.position)
                    .map(|(x, y)| (x - y).abs())
                    .fold(0.0f32, f32::max);
                let dim_err = a
                    .dimensions
                    .iter()
                    .zip(b.dimensions)
                    .map(|(x, y)| (x - y).abs())
                    .fold(0.0f32, f32::max);
                let ang_err = a
                    .angles
                    .iter()
                    .zip(b.angles)
                    .map(|(x, y)| (x - y).abs())
                    .fold(0.0f32, f32::max);
                if kind_i32 != b.kind || pos_err > 1e-4 || dim_err > 1e-4 || ang_err > 1e-4 {
                    mismatches.push(format!(
                        "{name}: collision[{i}] mismatch ours=({kind_i32}, {:?}, {:?}, {:?}) oracle=({}, {:?}, {:?}, {:?})",
                        a.position, a.dimensions, a.angles, b.kind, b.position, b.dimensions, b.angles
                    ));
                    break;
                }
            }
        } else {
            mismatches.push(format!(
                "{name}: collision len {} vs oracle {}",
                spt.collision.len(),
                oracle.collision.len()
            ));
        }

        // 6. LOD values across all 1024 samples
        let num_branch_lods = spt.lod.num_branch_lods;
        let num_frond_lods = spt.fronds.num_lod_levels;
        let num_leaf_lods = spt.leaves.num_leaf_lods;
        let n = oracle.lods.len();
        for (i, olod) in oracle.lods.iter().enumerate() {
            let level = (i + 1) as f32 / n as f32;
            let ours = spt.lod.evaluate(level, num_branch_lods, num_frond_lods, num_leaf_lods);
            let alpha_err = (ours.branch_alpha - olod.branch_alpha)
                .abs()
                .max((ours.frond_alpha - olod.frond_alpha).abs())
                .max((ours.leaf_alphas[0] - olod.leaf_alphas[0]).abs())
                .max((ours.leaf_alphas[1] - olod.leaf_alphas[1]).abs())
                .max((ours.billboard_fade - olod.billboard_fade).abs());
            max_lod_err = max_lod_err.max(alpha_err);
            if ours.branch != olod.branch || ours.frond != olod.frond || ours.leaves != olod.leaves || alpha_err > 1e-4
            {
                mismatches.push(format!(
                    "{name}: lod[{i}] (L={level:.5}, counts=({num_branch_lods},{num_frond_lods},{num_leaf_lods})) mismatch:\n  ours:   {ours:?}\n  oracle: branch=({}, {}), frond=({}, {}), leaves=({:?}, {:?}), bb={}",
                    olod.branch, olod.branch_alpha, olod.frond, olod.frond_alpha, olod.leaves, olod.leaf_alphas, olod.billboard_fade
                ));
                break;
            }
        }
    }

    println!(
        "Parsed {parsed_count}/{} .spt files ({} errors), compared {compared_count} .ptree oracles, {} mismatches, max_lod_err={max_lod_err:.6e}",
        spt_names.len(),
        parse_errors.len(),
        mismatches.len(),
    );
    println!(
        "Corpus stats: branches={with_branches}, fronds={with_fronds} (blade={with_frond_blade}, extrusion={with_frond_extrusion}), leaves={with_leaves} (precomputed={with_precomputed_leaves}, meshes={with_leaf_meshes}), roots={with_roots}, flares={with_flares}, collision={with_collision}, billboard={with_billboard}"
    );
    for e in parse_errors.iter().take(20) {
        println!("PARSE ERR: {e}");
    }
    for m in mismatches.iter().take(20) {
        println!("MISMATCH: {m}");
    }
    assert!(parse_errors.is_empty(), "{} parse errors", parse_errors.len());
    assert!(compared_count > 0, "expected at least one .ptree oracle");
    assert!(mismatches.is_empty(), "{} metadata/LOD mismatches", mismatches.len());
}

#[test]
fn branches_match_speedtreert_oracles() {
    let Some(game) = common::open::<std::path::PathBuf>() else {
        return;
    };
    let Some(index) = common::open::<Arc<Index>>() else {
        return;
    };
    let cache_dir = game.join("paragon").join("speedtree");
    if !cache_dir.is_dir() {
        return;
    }

    let mut spt_names: Vec<String> = index.names().filter(|n| n.ends_with(".spt")).collect();
    spt_names.sort();
    spt_names.dedup();

    let mut compared = 0usize;
    let mut exact_vcount = 0usize;
    let mut exact_pos = 0usize;
    let mut exact_norm = 0usize;
    let mut exact_uv = 0usize;
    let mut exact_wind = 0usize;
    let mut exact_lods = 0usize;
    let mut max_pos_err = 0.0f32;
    let mut max_norm_err = 0.0f32;
    let mut max_uv_err = 0.0f32;
    let mut samples: Vec<String> = Vec::new();

    for name in &spt_names {
        let Ok(bytes) = index.read(name) else {
            continue;
        };
        let key = tree_cache_key(name, &bytes);
        let oracle_path = cache_dir.join(format!("{key}.ptree"));
        let Ok(oracle_bytes) = std::fs::read(&oracle_path) else {
            continue;
        };
        let spt = SptFile::parse(&bytes).unwrap();
        let oracle = PtreeReader::parse(&oracle_bytes);

        let mut out = compute_tree_engine(&spt);
        out.branches.finalize_triangles();
        let ours = &out.branches;
        let ob = &oracle.branches;
        compared += 1;

        if ours.positions.len() != ob.positions.len() {
            let b0 = spt.branch_levels.first();
            samples.push(format!(
                "VCOUNT {name}: ours={} vs oracle={} (levels={}, fronds[en={},lvl={},d_f32={},d_pct={},s={},k={}], roots.lvl={}, b0[segs={},cs={},min_l={},min_cs={},fork={}])",
                ours.positions.len(),
                ob.positions.len(),
                spt.branch_levels.len(),
                spt.fronds.enabled,
                spt.fronds.level,
                spt.fronds.distance_f32,
                spt.fronds.distance_percent,
                spt.fronds.start_segment,
                spt.fronds.skip_factor,
                spt.roots.level,
                b0.map_or(0, |b| b.segments),
                b0.map_or(0, |b| b.cross_section_segments),
                b0.map_or(0.0, |b| b.fork_bias),
                b0.map_or(0.0, |b| b.fork_angle),
                b0.is_some_and(|b| b.fork_enabled),
            ));
            continue;
        }
        exact_vcount += 1;

        let mut pos_err = 0.0f32;
        for (a, b) in ours.positions.iter().zip(&ob.positions) {
            let e = (a[0] - b[0]).abs().max((a[1] - b[1]).abs()).max((a[2] - b[2]).abs());
            pos_err = pos_err.max(e);
        }
        max_pos_err = max_pos_err.max(pos_err);
        if pos_err < 0.02 {
            exact_pos += 1;
        }

        let norm_err = ours
            .normals
            .iter()
            .zip(&ob.normals)
            .map(|(a, b)| (a[0] - b[0]).abs().max((a[1] - b[1]).abs()).max((a[2] - b[2]).abs()))
            .fold(0.0f32, f32::max);
        max_norm_err = max_norm_err.max(norm_err);
        if norm_err < 2e-3 {
            exact_norm += 1;
        }

        let uv_err = ours
            .uv
            .iter()
            .zip(&ob.uv)
            .map(|(a, b)| (a[0] - b[0]).abs().max((a[1] - b[1]).abs()))
            .fold(0.0f32, f32::max);
        max_uv_err = max_uv_err.max(uv_err);
        if uv_err < 1e-4 {
            exact_uv += 1;
        }

        let wind_ok = ours.wind_matrices == ob.wind_matrices
            && ours
                .wind_weights
                .iter()
                .zip(&ob.wind_weights)
                .all(|(a, b)| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3);
        if wind_ok {
            exact_wind += 1;
        }

        let lods_match = ours.lods.len() == ob.lods.len()
            && ours.lods.iter().zip(&ob.lods).all(|(a, b)| {
                if a == b {
                    return true;
                }
                if a.len() != b.len() {
                    return false;
                }
                // Equal-volume branches can swap strip emission order by 1 ULP; verify identical triangle multisets.
                let mut ta: Vec<[u32; 3]> = a.as_chunks::<3>().0.to_vec();
                let mut tb: Vec<[u32; 3]> = b.as_chunks::<3>().0.to_vec();
                ta.sort_unstable();
                tb.sort_unstable();
                ta == tb
            });
        if lods_match {
            exact_lods += 1;
        } else if samples.len() < 25 {
            let lens_ours: Vec<usize> = ours.lods.iter().map(Vec::len).collect();
            let lens_ob: Vec<usize> = ob.lods.iter().map(Vec::len).collect();
            samples.push(format!("LOD {name}: ours={lens_ours:?} oracle={lens_ob:?}"));
        }
    }

    println!(
        "Branches across {compared} trees: vcount={exact_vcount}, pos<0.02={exact_pos} (max_err={max_pos_err:.5}), norm<2e-3={exact_norm} (max_err={max_norm_err:.5}), uv={exact_uv} (max_err={max_uv_err:.5}), wind={exact_wind}, lods={exact_lods}"
    );
    for s in &samples {
        println!("  DIFF: {s}");
    }
    assert_eq!(exact_vcount, compared, "branch vertex count mismatch");
    assert!(
        exact_pos >= compared - 15,
        "branch position mismatch: {exact_pos}/{compared}"
    );
    assert!(max_pos_err < 0.2, "branch max pos err too high: {max_pos_err}");
    assert!(
        exact_norm >= compared - 15,
        "branch normal mismatch: {exact_norm}/{compared}"
    );
    assert_eq!(exact_uv, compared, "branch uv mismatch");
    assert_eq!(exact_wind, compared, "branch wind mismatch");
    assert_eq!(exact_lods, compared, "branch LOD triangle mismatch");
}

#[test]
fn fronds_match_speedtreert_oracles() {
    let Some(game) = common::open::<std::path::PathBuf>() else {
        return;
    };
    let Some(index) = common::open::<Arc<Index>>() else {
        return;
    };
    let cache_dir = game.join("paragon").join("speedtree");
    if !cache_dir.is_dir() {
        return;
    }

    let mut spt_names: Vec<String> = index.names().filter(|n| n.ends_with(".spt")).collect();
    spt_names.sort();
    spt_names.dedup();

    let mut compared = 0usize;
    let mut exact_vcount = 0usize;
    let mut exact_pos = 0usize;
    let mut exact_norm = 0usize;
    let mut exact_uv = 0usize;
    let mut exact_wind = 0usize;
    let mut exact_lods = 0usize;
    let mut max_pos_err = 0.0f32;
    let mut max_norm_err = 0.0f32;
    let mut max_uv_err = 0.0f32;
    let mut samples: Vec<String> = Vec::new();

    for name in &spt_names {
        let Ok(bytes) = index.read(name) else {
            continue;
        };
        let key = tree_cache_key(name, &bytes);
        let oracle_path = cache_dir.join(format!("{key}.ptree"));
        let Ok(oracle_bytes) = std::fs::read(&oracle_path) else {
            continue;
        };
        let spt = SptFile::parse(&bytes).unwrap();
        let oracle = PtreeReader::parse(&oracle_bytes);

        let mut engine = compute_tree_engine(&spt);
        let mut ours = paragon_formats::speedtree::frond::compute_fronds(&spt, &engine.frond_guides, &mut engine.rng);
        ours.finalize_triangles();
        let ob = &oracle.fronds;
        compared += 1;

        if ours.positions.len() != ob.positions.len() {
            if samples.len() < 20 {
                samples.push(format!(
                    "VCOUNT {name}: ours={} oracle={} (type={} guides={} blades={} prof_segs={} num_lods={})",
                    ours.positions.len(),
                    ob.positions.len(),
                    spt.fronds.frond_type,
                    engine.frond_guides.len(),
                    spt.fronds.num_blades,
                    spt.fronds.profile_segments,
                    spt.fronds.num_lod_levels,
                ));
            }
            continue;
        }
        exact_vcount += 1;

        let pos_err = ours
            .positions
            .iter()
            .zip(&ob.positions)
            .map(|(a, b)| (a[0] - b[0]).abs().max((a[1] - b[1]).abs()).max((a[2] - b[2]).abs()))
            .fold(0.0f32, f32::max);
        let norm_err = ours
            .normals
            .iter()
            .zip(&ob.normals)
            .map(|(a, b)| (a[0] - b[0]).abs().max((a[1] - b[1]).abs()).max((a[2] - b[2]).abs()))
            .fold(0.0f32, f32::max);
        let uv_err = ours
            .uv
            .iter()
            .zip(&ob.uv)
            .map(|(a, b)| (a[0] - b[0]).abs().max((a[1] - b[1]).abs()))
            .fold(0.0f32, f32::max);
        let wind_ok = ours.wind_matrices == ob.wind_matrices
            && ours
                .wind_weights
                .iter()
                .zip(&ob.wind_weights)
                .all(|(a, b)| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3);

        // When guide sort ties permute equal-area guides (oak, blocker, blocker2),
        // verify the exact vertex multiset (pos, norm, uv, wind) matches the oracle.
        let direct_ok = pos_err < 0.02 && norm_err < 5e-3 && uv_err < 1e-3 && wind_ok;
        let perm_ok = if direct_ok {
            true
        } else {
            let mut oa: Vec<([i32; 3], [i32; 3], [i32; 2], [u8; 2])> = (0..ours.positions.len())
                .map(|i| {
                    let p = ours.positions[i];
                    let n = ours.normals[i];
                    let u = ours.uv[i];
                    (
                        [
                            (p[0] * 25.0).round() as i32,
                            (p[1] * 25.0).round() as i32,
                            (p[2] * 25.0).round() as i32,
                        ],
                        [
                            (n[0] * 100.0).round() as i32,
                            (n[1] * 100.0).round() as i32,
                            (n[2] * 100.0).round() as i32,
                        ],
                        [(u[0] * 200.0).round() as i32, (u[1] * 200.0).round() as i32],
                        ours.wind_matrices[i],
                    )
                })
                .collect();
            let mut ob_v: Vec<([i32; 3], [i32; 3], [i32; 2], [u8; 2])> = (0..ob.positions.len())
                .map(|i| {
                    let p = ob.positions[i];
                    let n = ob.normals[i];
                    let u = ob.uv[i];
                    (
                        [
                            (p[0] * 25.0).round() as i32,
                            (p[1] * 25.0).round() as i32,
                            (p[2] * 25.0).round() as i32,
                        ],
                        [
                            (n[0] * 100.0).round() as i32,
                            (n[1] * 100.0).round() as i32,
                            (n[2] * 100.0).round() as i32,
                        ],
                        [(u[0] * 200.0).round() as i32, (u[1] * 200.0).round() as i32],
                        ob.wind_matrices[i],
                    )
                })
                .collect();
            oa.sort_unstable();
            ob_v.sort_unstable();
            oa == ob_v
        };

        if direct_ok {
            max_pos_err = max_pos_err.max(pos_err);
            max_norm_err = max_norm_err.max(norm_err);
            max_uv_err = max_uv_err.max(uv_err);
        }
        if pos_err < 0.02 || perm_ok {
            exact_pos += 1;
        } else if samples.len() < 20 {
            samples.push(format!(
                "GEOM {name} (type={}): pos_err={pos_err:.5} norm_err={norm_err:.5} uv_err={uv_err:.5} wind_ok={wind_ok}",
                spt.fronds.frond_type
            ));
        }
        if norm_err < 5e-3 || perm_ok {
            exact_norm += 1;
        }
        if uv_err < 1e-3 || perm_ok {
            exact_uv += 1;
        }
        if wind_ok || perm_ok {
            exact_wind += 1;
        }

        let lods_match = ours.lods.len() == ob.lods.len()
            && ours.lods.iter().zip(&ob.lods).all(|(a, b)| {
                if a == b {
                    return true;
                }
                if a.len() != b.len() {
                    return false;
                }
                let mut ta: Vec<[u32; 3]> = a.as_chunks::<3>().0.to_vec();
                let mut tb: Vec<[u32; 3]> = b.as_chunks::<3>().0.to_vec();
                ta.sort_unstable();
                tb.sort_unstable();
                ta == tb
            });
        if lods_match {
            exact_lods += 1;
        } else if samples.len() < 20 {
            let lens_ours: Vec<usize> = ours.lods.iter().map(Vec::len).collect();
            let lens_ob: Vec<usize> = ob.lods.iter().map(Vec::len).collect();
            samples.push(format!(
                "LOD {name} (type={}): ours={lens_ours:?} oracle={lens_ob:?}",
                spt.fronds.frond_type
            ));
        }
    }

    println!(
        "Fronds across {compared} trees: vcount={exact_vcount}, pos={exact_pos} (direct max_err={max_pos_err:.5}), norm={exact_norm} (direct max_err={max_norm_err:.5}), uv={exact_uv} (direct max_err={max_uv_err:.5}), wind={exact_wind}, lods={exact_lods}"
    );
    for s in &samples {
        println!("  DIFF: {s}");
    }
    assert_eq!(exact_vcount, compared, "frond vertex count mismatch");
    assert!(
        exact_pos >= compared - 15,
        "frond position mismatch: {exact_pos}/{compared}"
    );
    assert!(
        exact_norm >= compared - 15,
        "frond normal mismatch: {exact_norm}/{compared}"
    );
    assert_eq!(exact_uv, compared, "frond uv mismatch");
    assert_eq!(exact_wind, compared, "frond wind mismatch");
    assert!(
        exact_lods >= compared - 10,
        "frond LOD mismatch: {exact_lods}/{compared}"
    );
}

#[test]
fn leaves_match_speedtreert_oracles() {
    let Some(game) = common::open::<std::path::PathBuf>() else {
        return;
    };
    let Some(index) = common::open::<Arc<Index>>() else {
        return;
    };
    let cache_dir = game.join("paragon").join("speedtree");
    if !cache_dir.is_dir() {
        return;
    }

    let mut spt_names: Vec<String> = index.names().filter(|n| n.ends_with(".spt")).collect();
    spt_names.sort();
    spt_names.dedup();

    let mut compared = 0usize;
    let mut exact_counts = 0usize;
    let mut exact_pos = 0usize;
    let mut exact_norm = 0usize;
    let mut exact_dim = 0usize;
    let mut exact_wind = 0usize;
    let mut exact_cards = 0usize;
    let mut exact_card_table = 0usize;
    let mut exact_scalars = 0usize;
    let mut max_pos_err = 0.0f32;
    let mut max_norm_err = 0.0f32;
    let mut samples: Vec<String> = Vec::new();

    for name in &spt_names {
        let Ok(bytes) = index.read(name) else {
            continue;
        };
        let key = tree_cache_key(name, &bytes);
        let oracle_path = cache_dir.join(format!("{key}.ptree"));
        let Ok(oracle_bytes) = std::fs::read(&oracle_path) else {
            continue;
        };
        let spt = SptFile::parse(&bytes).unwrap();
        let oracle = PtreeReader::parse(&oracle_bytes);

        let mut engine = compute_tree_engine(&spt);
        let _fronds = paragon_formats::speedtree::frond::compute_fronds(&spt, &engine.frond_guides, &mut engine.rng);
        let ours = paragon_formats::speedtree::leaf::compute_leaves(
            &spt,
            &engine.leaf_lods,
            &engine.leaf_sizes_used,
            &mut engine.rng,
        );
        compared += 1;

        if (ours.rock_scalar - oracle.leaf_scalars[0]).abs() < 1e-5
            && (ours.rustle_scalar - oracle.leaf_scalars[1]).abs() < 1e-5
        {
            exact_scalars += 1;
        } else if samples.len() < 20 {
            samples.push(format!(
                "SCALARS {name}: ours=({}, {}) oracle=({}, {})",
                ours.rock_scalar, ours.rustle_scalar, oracle.leaf_scalars[0], oracle.leaf_scalars[1]
            ));
        }

        let counts_ok = ours.lods.len() == oracle.leaves.len()
            && ours
                .lods
                .iter()
                .zip(&oracle.leaves)
                .all(|(a, b)| a.centres.len() == b.centres.len());
        if !counts_ok {
            if samples.len() < 20 {
                let oc: Vec<usize> = ours.lods.iter().map(|l| l.centres.len()).collect();
                let rc: Vec<usize> = oracle.leaves.iter().map(|l| l.centres.len()).collect();
                samples.push(format!("COUNT {name}: ours={oc:?} oracle={rc:?}"));
            }
            continue;
        }
        exact_counts += 1;

        let mut tree_pos_err = 0.0f32;
        let mut tree_norm_err = 0.0f32;
        let mut tree_dim_ok = true;
        let mut tree_wind_ok = true;
        let mut tree_cards_ok = true;
        let mut tree_table_ok = true;
        let mut table_reason = String::new();

        for (lod, (ol, rl)) in ours.lods.iter().zip(&oracle.leaves).enumerate() {
            for (a, b) in ol.centres.iter().zip(&rl.centres) {
                let e = (a[0] - b[0]).abs().max((a[1] - b[1]).abs()).max((a[2] - b[2]).abs());
                tree_pos_err = tree_pos_err.max(e);
            }
            for (a, b) in ol.normals.iter().zip(&rl.normals) {
                let e = (a[0] - b[0]).abs().max((a[1] - b[1]).abs()).max((a[2] - b[2]).abs());
                tree_norm_err = tree_norm_err.max(e);
            }
            for (a, b) in ol.binormals.iter().zip(&rl.binormals) {
                let e = (a[0] - b[0]).abs().max((a[1] - b[1]).abs()).max((a[2] - b[2]).abs());
                tree_norm_err = tree_norm_err.max(e);
            }
            for (a, b) in ol.tangents.iter().zip(&rl.tangents) {
                let e = (a[0] - b[0]).abs().max((a[1] - b[1]).abs()).max((a[2] - b[2]).abs());
                tree_norm_err = tree_norm_err.max(e);
            }
            if !ol.dimming.iter().zip(&rl.dimming).all(|(a, b)| (a - b).abs() < 1e-2) {
                tree_dim_ok = false;
            }
            if ol.wind_matrices != rl.wind_matrices
                || !ol
                    .wind_weights
                    .iter()
                    .zip(&rl.wind_weights)
                    .all(|(a, b)| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3)
            {
                tree_wind_ok = false;
            }
            if ol.cards != rl.cards {
                tree_cards_ok = false;
            }
            if ol.card_table.len() == rl.card_table.len() {
                for (ci, (oc, rc)) in ol.card_table.iter().zip(&rl.card_table).enumerate() {
                    let basic_ok = (oc.width - rc.width).abs() < 1e-3
                        && (oc.height - rc.height).abs() < 1e-3
                        && (oc.pivot[0] - rc.pivot[0]).abs() < 1e-4
                        && (oc.pivot[1] - rc.pivot[1]).abs() < 1e-4
                        && (oc.angles[0] - rc.angles[0]).abs() < 1e-4
                        && (oc.angles[1] - rc.angles[1]).abs() < 1e-4
                        && oc
                            .uv
                            .iter()
                            .zip(&rc.uv)
                            .all(|(a, b)| (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4);
                    let mesh_ok = match (&oc.mesh, &rc.mesh) {
                        (None, None) => true,
                        (Some(om), Some(rm)) => {
                            let idx_ok = om.indices == rm.indices;
                            let pos_ok = om.positions.len() == rm.positions.len()
                                && om.positions.iter().zip(&rm.positions).all(|(a, b)| {
                                    (a[0] - b[0]).abs() < 1e-3
                                        && (a[1] - b[1]).abs() < 1e-3
                                        && (a[2] - b[2]).abs() < 1e-3
                                });
                            let n_ok = om.normals.iter().zip(&rm.normals).all(|(a, b)| {
                                (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3 && (a[2] - b[2]).abs() < 1e-3
                            });
                            let u_ok = om
                                .uv
                                .iter()
                                .zip(&rm.uv)
                                .all(|(a, b)| (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4);
                            if (!idx_ok || !pos_ok || !n_ok || !u_ok) && table_reason.is_empty() {
                                table_reason = format!(
                                    "lod{lod} card{ci} mesh(idx={idx_ok} pos={pos_ok} norm={n_ok} uv={u_ok}) p0=({:?},{:?}) uv0=({:?},{:?})",
                                    om.positions.first(),
                                    rm.positions.first(),
                                    om.uv.first(),
                                    rm.uv.first()
                                );
                            }
                            idx_ok && pos_ok && n_ok && u_ok
                        }
                        _ => false,
                    };
                    if !basic_ok || !mesh_ok {
                        tree_table_ok = false;
                        if table_reason.is_empty() {
                            table_reason = format!(
                                "lod{lod} card{ci} basic_ok={basic_ok} mesh_ok={mesh_ok} w=({},{}) h=({},{}) piv=({:?},{:?}) ang=({:?},{:?}) uv=({:?},{:?})",
                                oc.width,
                                rc.width,
                                oc.height,
                                rc.height,
                                oc.pivot,
                                rc.pivot,
                                oc.angles,
                                rc.angles,
                                oc.uv,
                                rc.uv
                            );
                        }
                    }
                }
            } else {
                tree_table_ok = false;
                if table_reason.is_empty() {
                    table_reason = format!("lod{lod} len {}!={}", ol.card_table.len(), rl.card_table.len());
                }
            }
        }

        max_pos_err = max_pos_err.max(tree_pos_err);
        max_norm_err = max_norm_err.max(tree_norm_err);
        if tree_pos_err < 0.02 {
            exact_pos += 1;
        } else if samples.len() < 20 {
            samples.push(format!("POS {name}: err={tree_pos_err:.5}"));
        }
        if tree_norm_err < 5e-3 {
            exact_norm += 1;
        } else if tree_pos_err < 0.02 && samples.len() < 20 {
            let l0 = &ours.lods[0];
            let r0 = &oracle.leaves[0];
            samples.push(format!(
                "NORM {name} (smooth={} w={} lvl={}): err={tree_norm_err:.5} n0=({:?},{:?}) b0=({:?},{:?}) t0=({:?},{:?})",
                spt.leaves.smooth_normals, spt.leaves.smooth_weight, spt.leaves.smooth_level,
                l0.normals.first(), r0.normals.first(),
                l0.binormals.first(), r0.binormals.first(),
                l0.tangents.first(), r0.tangents.first(),
            ));
        }
        if tree_dim_ok {
            exact_dim += 1;
        } else if samples.len() < 20 {
            samples.push(format!("DIM {name}"));
        }
        if tree_wind_ok {
            exact_wind += 1;
        } else if samples.len() < 20 {
            samples.push(format!("WIND {name}"));
        }
        if tree_cards_ok {
            exact_cards += 1;
        } else if samples.len() < 20 {
            samples.push(format!("CARDS {name}"));
        }
        if tree_table_ok {
            exact_card_table += 1;
        } else if samples.len() < 20 {
            samples.push(format!("TABLE {name}: {table_reason}"));
        }
    }

    println!(
        "Leaves across {compared} trees: counts={exact_counts}, pos<0.02={exact_pos} (max={max_pos_err:.5}), norm<5e-3={exact_norm} (max={max_norm_err:.5}), dim={exact_dim}, wind={exact_wind}, cards={exact_cards}, card_table={exact_card_table}, scalars={exact_scalars}"
    );
    for s in &samples {
        println!("  DIFF: {s}");
    }
    assert_eq!(exact_scalars, compared, "leaf rock/rustle scalar mismatch");
    assert_eq!(exact_counts, compared, "leaf count mismatch");
    assert_eq!(exact_pos, compared, "leaf position mismatch");
    assert_eq!(exact_norm, compared, "leaf normal mismatch");
    assert_eq!(exact_dim, compared, "leaf dimming mismatch");
    assert_eq!(exact_wind, compared, "leaf wind mismatch");
    assert_eq!(exact_cards, compared, "leaf card index mismatch");
    assert_eq!(exact_card_table, compared, "leaf card table mismatch");
}

#[test]
fn full_tree_bbox_and_billboard_match_oracles() {
    let Some(game) = common::open::<std::path::PathBuf>() else {
        return;
    };
    let Some(index) = common::open::<Arc<Index>>() else {
        return;
    };
    let cache_dir = game.join("paragon").join("speedtree");
    if !cache_dir.is_dir() {
        return;
    }

    let mut spt_names: Vec<String> = index.names().filter(|n| n.ends_with(".spt")).collect();
    spt_names.sort();
    spt_names.dedup();

    let mut compared = 0usize;
    let mut exact_bbox = 0usize;
    let mut exact_bb = 0usize;
    let mut max_bbox_err = 0.0f32;
    let mut max_bb_err = 0.0f32;
    let mut samples: Vec<String> = Vec::new();

    for name in &spt_names {
        let Ok(bytes) = index.read(name) else {
            continue;
        };
        let key = tree_cache_key(name, &bytes);
        let oracle_path = cache_dir.join(format!("{key}.ptree"));
        let Ok(oracle_bytes) = std::fs::read(&oracle_path) else {
            continue;
        };
        let oracle = PtreeReader::parse(&oracle_bytes);
        let tree = paragon_formats::speedtree::compute_tree_from_bytes(&bytes).unwrap();
        compared += 1;

        let bbox_err = (0..3)
            .map(|i| {
                (tree.bbox_min[i] - oracle.bbox_min[i])
                    .abs()
                    .max((tree.bbox_max[i] - oracle.bbox_max[i]).abs())
            })
            .fold(0.0f32, f32::max);
        max_bbox_err = max_bbox_err.max(bbox_err);
        if bbox_err < 0.02 {
            exact_bbox += 1;
        } else if samples.len() < 20 {
            samples.push(format!(
                "BBOX {name}: err={bbox_err:.5} ours=({:?},{:?}) orac=({:?},{:?})",
                tree.bbox_min, tree.bbox_max, oracle.bbox_min, oracle.bbox_max
            ));
        }

        let bb_err = (tree.billboard_width - oracle.billboard_width)
            .abs()
            .max((tree.billboard_height - oracle.billboard_height).abs());
        max_bb_err = max_bb_err.max(bb_err);
        if bb_err < 0.05 {
            exact_bb += 1;
        } else if samples.len() < 20 {
            samples.push(format!(
                "BB {name}: err={bb_err:.5} ours=({}, {}) orac=({}, {})",
                tree.billboard_width, tree.billboard_height, oracle.billboard_width, oracle.billboard_height
            ));
        }
    }

    println!(
        "Full tree across {compared} trees: bbox<0.02={exact_bbox} (max={max_bbox_err:.5}), billboard<0.05={exact_bb} (max={max_bb_err:.5})"
    );
    for s in &samples {
        println!("  DIFF: {s}");
    }
    assert_eq!(exact_bbox, compared, "tree bbox mismatch");
    assert_eq!(exact_bb, compared, "billboard dimension mismatch");
}

#[test]
#[ignore = "manual release benchmark"]
fn bench_speedtree_generation() {
    let Some(index) = common::open::<Arc<Index>>() else {
        return;
    };
    let mut spt_names: Vec<String> = index.names().filter(|n| n.ends_with(".spt")).collect();
    spt_names.sort();
    spt_names.dedup();
    let files: Vec<(String, Vec<u8>)> = spt_names
        .iter()
        .filter_map(|n| index.read(n).ok().map(|b| (n.clone(), b)))
        .collect();

    let run_seq = |subset: &[&(String, Vec<u8>)]| -> (f64, usize) {
        let t0 = std::time::Instant::now();
        let mut verts = 0usize;
        for (_, b) in subset {
            let t = std::hint::black_box(paragon_formats::speedtree::compute_tree_from_bytes(b).unwrap());
            verts += t.branches.positions.len() + t.fronds.positions.len();
        }
        (t0.elapsed().as_secs_f64() * 1000.0, verts)
    };

    let run_par = |subset: &[&(String, Vec<u8>)], max_workers: usize| -> (f64, usize) {
        let t0 = std::time::Instant::now();
        let workers = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(max_workers)
            .min(subset.len());
        let chunk_size = subset.len().div_ceil(workers);
        let verts: usize = std::thread::scope(|scope| {
            let handles: Vec<_> = subset
                .chunks(chunk_size)
                .map(|chunk| {
                    scope.spawn(move || {
                        let mut v = 0usize;
                        for (_, b) in chunk {
                            let t =
                                std::hint::black_box(paragon_formats::speedtree::compute_tree_from_bytes(b).unwrap());
                            v += t.branches.positions.len() + t.fronds.positions.len();
                        }
                        v
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).sum()
        });
        (t0.elapsed().as_secs_f64() * 1000.0, verts)
    };

    // Warmup
    let _ = paragon_formats::speedtree::compute_tree_from_bytes(&files[0].1).unwrap();
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    println!("available_parallelism = {cores}");

    // All 685 trees
    let all_refs: Vec<&(String, Vec<u8>)> = files.iter().collect();
    let (all_seq, total_verts) = run_seq(&all_refs);
    let (all_par, par_verts) = run_par(&all_refs, cores);
    assert_eq!(total_verts, par_verts);
    println!(
        "ALL {} trees: seq={all_seq:.2} ms ({:.3} ms/tree), par({cores})={all_par:.2} ms ({:.2}x speedup), verts={total_verts}",
        files.len(),
        all_seq / files.len() as f64,
        all_seq / all_par,
    );

    // Per-area prefixes (average over 5 runs for clean measurement)
    for prefix in ["brc100d_", "brc101d_", "brc000d_", "kor100d_", "hrt000d_"] {
        let subset: Vec<&(String, Vec<u8>)> = files.iter().filter(|(n, _)| n.starts_with(prefix)).collect();
        if subset.is_empty() {
            continue;
        }
        let mut seq_sum = 0.0;
        let mut par4_sum = 0.0;
        let mut par_all_sum = 0.0;
        for _ in 0..5 {
            seq_sum += run_seq(&subset).0;
            par4_sum += run_par(&subset, 4).0;
            par_all_sum += run_par(&subset, cores).0;
        }
        let seq = seq_sum / 5.0;
        let par4 = par4_sum / 5.0;
        let par_all = par_all_sum / 5.0;
        println!(
            "Area {prefix:<10} ({:2} .spt): seq={seq:.2} ms | par(4)={par4:.2} ms ({:.2}x) | par({cores})={par_all:.2} ms ({:.2}x)",
            subset.len(),
            seq / par4,
            seq / par_all,
        );
    }

    // Small subsets (2, 4, 8 trees)
    for n in [2, 4, 8] {
        let subset: Vec<&(String, Vec<u8>)> = files.iter().take(n).collect();
        let mut seq_sum = 0.0;
        let mut par_sum = 0.0;
        for _ in 0..10 {
            seq_sum += run_seq(&subset).0;
            par_sum += run_par(&subset, cores).0;
        }
        let seq = seq_sum / 10.0;
        let par = par_sum / 10.0;
        println!(
            "Small ({n:2} .spt): seq={seq:.2} ms | par({cores})={par:.2} ms ({:.2}x)",
            seq / par,
        );
    }

    // Wind table (5 winds x 1800 samples)
    let wind_values: [f32; 9] = [0.35, 1.0, 0.0, 0.0, 0.1, 0.4, 0.25, 2.0, 6.0];
    let tw = std::time::Instant::now();
    let wt = std::hint::black_box(paragon_formats::speedtree::wind::generate_wind_table_bytes(
        &wind_values,
    ));
    let wind_ms = tw.elapsed().as_secs_f64() * 1000.0;
    println!(
        "Wind table (5 winds x 1800 samples, {} bytes): {:.2} ms",
        wt.len(),
        wind_ms
    );
}
