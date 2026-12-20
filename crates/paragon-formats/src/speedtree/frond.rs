//! Pure-Rust port of SpeedTree RT 4.1 `CFrondEngine` (`FUN_10016480`, `FUN_10015c90`,
//! `FUN_10012460`, `FUN_10011b20`, `FUN_10014aa0`, `FUN_100136a0`, `FUN_10013140`,
//! `FUN_1000e410`).

use super::branch::FrondGuide;
use super::math::{
    HALF_PI, IndexedGeometry, fast_distance, fast_magnitude, vec3_add, vec3_cross, vec3_neg, vec3_normalize,
    vec3_scale, vec3_sub,
};
use super::parse::SptFile;
use super::random::SpeedTreeRng;

/// Executes `CFrondEngine::Compute` (`FUN_10016480`) and atlas UV remapping (`FUN_1000e410`).
pub fn compute_fronds(spt: &SptFile, guides: &[FrondGuide], rng: &mut SpeedTreeRng) -> IndexedGeometry {
    let mut geom = IndexedGeometry::default();
    let num_lods = spt.fronds.num_lod_levels.max(0) as usize;
    geom.set_num_lod_levels(num_lods);

    if guides.is_empty() || num_lods == 0 {
        return geom;
    }

    // 1. Build discrete frond LOD guide index lists (`FUN_10015c90`).
    let lod_guide_lists = build_frond_lod_lists(spt, guides, rng);
    if lod_guide_lists.is_empty() || lod_guide_lists[0].is_empty() {
        return geom;
    }

    // Track per-guide vertex offset and cross-section vertex count (`+0x234`, `+0x238`).
    let mut vertex_offsets = vec![0usize; guides.len()];
    let mut cross_counts = vec![0usize; guides.len()];

    if spt.fronds.frond_type == 0 {
        // Blade fronds (`FUN_10012460` + `FUN_10011b20`).
        for &gid in &lod_guide_lists[0] {
            let v_off = geom.vertex_counter;
            vertex_offsets[gid] = v_off;
            cross_counts[gid] = 2;
            build_blade_frond(spt, &guides[gid], v_off, &mut geom);
        }
        for (lod, list) in lod_guide_lists.iter().enumerate() {
            for &gid in list {
                emit_blade_lod_strips(spt, &guides[gid], vertex_offsets[gid], lod, &mut geom);
            }
        }
    } else {
        // Extrusion fronds (`FUN_10014aa0` + `FUN_10013140`).
        for &gid in &lod_guide_lists[0] {
            let v_off = geom.vertex_counter;
            vertex_offsets[gid] = v_off;
            let cross_n = build_extrusion_frond(spt, &guides[gid], v_off, rng, &mut geom);
            cross_counts[gid] = cross_n;
        }
        for (lod, list) in lod_guide_lists.iter().enumerate() {
            for &gid in list {
                emit_extrusion_lod_strip(
                    spt,
                    &guides[gid],
                    vertex_offsets[gid],
                    cross_counts[gid],
                    lod,
                    &mut geom,
                );
            }
        }
    }

    // Atlas UV remapping (`CSpeedTreeRT::Compute` L37078-L37081 -> `FUN_1000e410`).
    if let Some(tc) = &spt.tex_coords {
        for (map_idx, atlas) in tc.frond_tex_coords.iter().enumerate() {
            geom.remap_atlas_uvs(map_idx as u8, atlas);
        }
    }

    geom
}

/// Builds discrete frond LOD guide index lists by surface area (`FUN_10015c90`).
fn build_frond_lod_lists(spt: &SptFile, guides: &[FrondGuide], rng: &mut SpeedTreeRng) -> Vec<Vec<usize>> {
    let mut total_area = 0.0f32;
    let mut largest_area = 0.0f32;
    for g in guides {
        total_area += g.surface_area;
        if g.surface_area > largest_area {
            largest_area = g.surface_area;
        }
    }
    let largest_area_sq = largest_area * largest_area;

    let mut ids: Vec<usize> = (0..guides.len()).collect();
    let mut fuzzy = vec![0.0f32; guides.len()];
    let mut large_ids: Vec<usize> = Vec::new();
    let large_thresh = (1.0 - spt.fronds.min_length_segments) * largest_area;

    let mut i = 0usize;
    while i < ids.len() {
        let gid = ids[i];
        let area = guides[gid].surface_area;
        if area <= large_thresh {
            let r = rng.uniform(0.0, spt.fronds.reduction_frees);
            fuzzy[gid] = (1.0 - r) * area + largest_area_sq * r;
            i += 1;
        } else {
            large_ids.push(gid);
            ids.remove(i);
        }
    }

    ids.sort_by(|&a, &b| fuzzy[b].total_cmp(&fuzzy[a]));
    large_ids.sort_by(|&a, &b| fuzzy[b].total_cmp(&fuzzy[a]));
    for gid in large_ids {
        ids.insert(0, gid);
    }

    let num_lods = spt.fronds.num_lod_levels.max(0) as usize;
    let mut lists = Vec::with_capacity(num_lods);
    for lod in 0..num_lods {
        let mut pct = spt.fronds.max_surface_area_pct;
        if num_lods != 1 {
            let min_p = spt.fronds.min_surface_area_pct;
            pct = (min_p - pct) * (lod as f32 / (num_lods - 1) as f32) + pct;
        }
        let target_area = pct * total_area;
        let mut lod_list = Vec::new();
        if target_area > 0.0 {
            let mut acc = 0.0f32;
            for &gid in &ids {
                if acc > target_area {
                    break;
                }
                lod_list.push(gid);
                acc += guides[gid].surface_area;
            }
        }
        lists.push(lod_list);
    }
    lists
}

/// Builds blade frond vertices for one guide (`FUN_10012460`).
fn build_blade_frond(spt: &SptFile, guide: &FrondGuide, guide_v_off: usize, geom: &mut IndexedGeometry) {
    let num_blades = spt.fronds.num_blades.max(0) as usize;
    if num_blades == 0 {
        return;
    }
    let angle_step = 180.0f32 / num_blades as f32;
    let n_verts = guide.vertices.len();
    let mut right_vecs = vec![[0.0f32; 3]; n_verts];

    for blade in 0..num_blades {
        let blade_v_off = geom.vertex_counter;
        let blade_angle = f64::from(blade as f32 * angle_step);

        for i in 0..n_verts {
            let mut rot = if i < n_verts.saturating_sub(1) {
                guide.vertices[i].rot
            } else {
                guide.vertices[i.saturating_sub(1)].rot
            };
            rot.rotate_x((f64::from(guide.angle_offset) + blade_angle) as f32);
            let right = rot.mul_row_vec([0.0, 1.0, 0.0]);
            right_vecs[i] = right;

            let normal = if i == 0 && n_verts > 1 {
                vec3_normalize(vec3_sub(guide.vertices[1].pos, guide.vertices[0].pos))
            } else {
                vec3_normalize(vec3_sub(guide.vertices[i].pos, guide.vertices[0].pos))
            };

            let p = guide.vertices[i].pos;
            let (pos_r, pos_l) = if i == n_verts.saturating_sub(1) && i > 0 {
                let off = vec3_scale(right_vecs[i - 1], guide.width);
                (vec3_add(p, off), vec3_sub(p, off))
            } else if i == 0 || i >= n_verts.saturating_sub(1) {
                let off = vec3_scale(right, guide.width);
                (vec3_add(p, off), vec3_sub(p, off))
            } else {
                let off_prev = vec3_scale(right_vecs[i - 1], guide.width);
                let off_cur = vec3_scale(right, guide.width);
                let pr = vec3_scale(vec3_add(vec3_add(p, off_cur), vec3_add(p, off_prev)), 0.5);
                let pl = vec3_scale(vec3_add(vec3_sub(p, off_cur), vec3_sub(p, off_prev)), 0.5);
                (pr, pl)
            };

            let v_coord = if n_verts > 1 {
                i as f32 / (n_verts as f32 - 1.0)
            } else {
                0.0
            };

            let b_raw = vec3_cross(normal, right);
            let b_unit = if fast_magnitude(b_raw) >= 0.1 {
                vec3_normalize(b_raw)
            } else {
                normal
            };
            let binormal = vec3_neg(b_unit);
            let gv = &guide.vertices[i];

            // Right vertex (u = 1.0).
            geom.add_position(pos_r);
            geom.add_uv0(1.0, v_coord, Some(guide.map_index));
            geom.add_normal(normal);
            geom.add_tangent(right);
            geom.add_binormal(binormal);
            geom.add_wind(gv.wind_weight1, gv.wind_matrix1, gv.wind_weight2, gv.wind_matrix2);
            geom.vertex_counter += 1;

            // Left vertex (u = 0.0).
            geom.add_position(pos_l);
            geom.add_uv0(0.0, v_coord, Some(guide.map_index));
            geom.add_normal(normal);
            geom.add_tangent(right);
            geom.add_binormal(binormal);
            geom.add_wind(gv.wind_weight1, gv.wind_matrix1, gv.wind_weight2, gv.wind_matrix2);
            geom.vertex_counter += 1;
        }

        // Arc-length V refinement (`L15120-L15198`).
        if n_verts > 1 {
            let segs = n_verts - 1;
            let mut arc_r = vec![0.0f32; segs];
            let mut arc_l = vec![0.0f32; segs];
            let mut tot_r = 0.0f32;
            let mut tot_l = 0.0f32;
            for k in 0..segs {
                let u = k * 2;
                tot_r += fast_distance(geom.positions[guide_v_off + u], geom.positions[guide_v_off + u + 2]);
                arc_r[k] = tot_r;
                tot_l += fast_distance(geom.positions[guide_v_off + u + 1], geom.positions[guide_v_off + u + 3]);
                arc_l[k] = tot_l;
            }
            geom.vertex_counter = blade_v_off + 2;
            for i in 1..segs {
                let idx_r = guide_v_off + i * 2;
                let u_r = geom.uv[idx_r][0];
                let v_r = (arc_r[i - 1] / tot_r) * 0.999_000_012_874_603_3_f64 as f32;
                geom.add_uv0(u_r, v_r, Some(guide.map_index));
                geom.vertex_counter += 1;

                let idx_l = guide_v_off + i * 2 + 1;
                let u_l = geom.uv[idx_l][0];
                let v_l = (arc_l[i - 1] / tot_l) * 0.999_000_012_874_603_3_f64 as f32;
                geom.add_uv0(u_l, v_l, Some(guide.map_index));
                geom.vertex_counter += 1;
            }
            geom.vertex_counter += 2;
        } else {
            geom.vertex_counter += 2;
        }
    }
}

/// Emits blade frond triangle strips for one guide at a LOD (`FUN_10011b20`).
fn emit_blade_lod_strips(
    spt: &SptFile,
    guide: &FrondGuide,
    vertex_offset: usize,
    lod: usize,
    geom: &mut IndexedGeometry,
) {
    let num_blades = spt.fronds.num_blades.max(0) as usize;
    let per_blade = guide.vertices.len() * 2;
    for blade in 0..num_blades {
        let base = vertex_offset + blade * per_blade;
        let strip: Vec<u32> = (0..per_blade).map(|k| (base + k) as u32).collect();
        geom.add_strip(lod, strip);
    }
}

/// Builds extrusion cross-section profile points, normals, and tangents (`FUN_100136a0`).
fn build_extrusion_profile(
    spt: &SptFile,
    guide: &FrondGuide,
    rng: &mut SpeedTreeRng,
) -> (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let segs = spt.fronds.profile_segments.max(1) as usize;
    let z0 = spt.fronds.profile.evaluate_with_variance(0.0, rng, false) * guide.width;
    let n_cross = segs * 2 - 1;
    let mut pts = vec![[0.0f32; 3]; n_cross];

    for (i, pt) in pts.iter_mut().enumerate().take(segs) {
        let t = if segs > 1 {
            1.0 - i as f32 / (segs as f32 - 1.0)
        } else {
            1.0
        };
        let z = spt.fronds.profile.evaluate_with_variance(t, rng, false) * guide.width - z0;
        *pt = [0.0, -t * guide.width, z];
    }
    for (dst, src) in (segs..).zip((0..segs.saturating_sub(1)).rev()) {
        pts[dst] = [pts[src][0], -pts[src][1], pts[src][2]];
    }

    let mut normals = vec![[0.0f32; 3]; n_cross];
    let mut tangents = vec![[0.0f32; 3]; n_cross];
    for i in 0..n_cross {
        let ang = if i == segs - 1 {
            HALF_PI
        } else if i == 0 {
            (pts[1][2] - pts[0][2]).atan2(pts[1][1] - pts[0][1]) + HALF_PI
        } else if i == n_cross - 1 {
            (pts[i][2] - pts[i - 1][2]).atan2(pts[i][1] - pts[i - 1][1]) + HALF_PI
        } else {
            let a1 = (pts[i + 1][2] - pts[i][2]).atan2(pts[i + 1][1] - pts[i][1]);
            let a2 = (pts[i][2] - pts[i - 1][2]).atan2(pts[i][1] - pts[i - 1][1]);
            (a1 + a2) * 0.5 + HALF_PI
        };
        normals[i] = vec3_normalize([0.0, ang.cos(), ang.sin()]);
        let tang_ang = ang + HALF_PI;
        tangents[i] = vec3_normalize([0.0, -tang_ang.cos(), -tang_ang.sin()]);
    }

    (pts, normals, tangents)
}

/// Builds extrusion frond vertices for one guide (`FUN_10014aa0`).
fn build_extrusion_frond(
    spt: &SptFile,
    guide: &FrondGuide,
    guide_v_off: usize,
    rng: &mut SpeedTreeRng,
    geom: &mut IndexedGeometry,
) -> usize {
    let (prof_pts, prof_normals, prof_tangents) = build_extrusion_profile(spt, guide, rng);
    let n_cross = prof_pts.len();
    let n_len = guide.vertices.len();

    for i in 0..n_len {
        let gv = &guide.vertices[i];
        let mut rot_cur = gv.rot;
        let mut rot_prev = if i == 0 { gv.rot } else { guide.vertices[i - 1].rot };
        rot_cur.rotate_x(guide.angle_offset);
        rot_prev.rotate_x(guide.angle_offset);

        let v_coord = if n_len > 1 {
            i as f32 / (n_len as f32 - 1.0)
        } else {
            0.0
        };

        for c in 0..n_cross {
            let u_coord = if n_cross > 1 {
                c as f32 / (n_cross as f32 - 1.0)
            } else {
                0.0
            };

            let p0 = rot_cur.mul_row_vec(prof_pts[c]);
            let p1 = rot_prev.mul_row_vec(prof_pts[c]);
            let pos = vec3_add(gv.pos, vec3_scale(vec3_add(p0, p1), 0.5));

            let n0 = rot_cur.mul_row_vec(prof_normals[c]);
            let n1 = rot_prev.mul_row_vec(prof_normals[c]);
            let normal = vec3_normalize(vec3_scale(vec3_add(n0, n1), 0.5));

            let t0 = rot_cur.mul_row_vec(prof_tangents[c]);
            let t1 = rot_prev.mul_row_vec(prof_tangents[c]);
            let tangent = vec3_normalize(vec3_scale(vec3_add(t0, t1), 0.5));

            let b_raw = vec3_cross(tangent, normal);
            let binormal = if fast_magnitude(b_raw) >= 0.1 {
                vec3_normalize(b_raw)
            } else {
                normal
            };

            geom.add_position(pos);
            geom.add_uv0(u_coord, v_coord, Some(guide.map_index));
            geom.add_normal(normal);
            geom.add_tangent(tangent);
            geom.add_binormal(binormal);
            geom.add_wind(gv.wind_weight1, gv.wind_matrix1, gv.wind_weight2, gv.wind_matrix2);
            geom.vertex_counter += 1;
        }
    }

    // Arc-length V refinement per column (`L16616-L16754`).
    if n_cross > 0 && n_len > 1 {
        let mut col_totals = vec![0.0f32; n_cross];
        let mut col_arcs = vec![vec![0.0f32; n_len]; n_cross];
        for c in 0..n_cross {
            let mut acc = 0.0f32;
            for r in 1..n_len {
                let p_cur = geom.positions[guide_v_off + r * n_cross + c];
                let p_prev = geom.positions[guide_v_off + (r - 1) * n_cross + c];
                acc += fast_distance(p_cur, p_prev);
                col_arcs[c][r] = acc;
            }
            col_totals[c] = acc;
        }
        for (c, (col_arc, &tot)) in col_arcs.iter().zip(&col_totals).enumerate() {
            for (r, &arc) in col_arc.iter().enumerate().skip(1) {
                let v_idx = guide_v_off + r * n_cross + c;
                geom.vertex_counter = v_idx;
                let u = geom.uv[v_idx][0];
                let v = (arc / tot) * 0.999_000_012_874_603_3_f64 as f32;
                geom.add_uv0(u, v, Some(guide.map_index));
                geom.vertex_counter += 1;
            }
        }
        // Restore vertex_counter to end of positions for next guide!
        geom.vertex_counter = geom.positions.len();
    }

    n_cross
}

/// Emits extrusion frond boustrophedon triangle strip for one guide at a LOD (`FUN_10013140`).
fn emit_extrusion_lod_strip(
    spt: &SptFile,
    guide: &FrondGuide,
    vertex_offset: usize,
    guide_cross_verts: usize,
    lod: usize,
    geom: &mut IndexedGeometry,
) {
    let num_lods = spt.fronds.num_lod_levels.max(1) as usize;
    let lod_t = if num_lods == 1 {
        1.0f32
    } else {
        1.0 - lod as f32 / (num_lods as f32 - 1.0)
    };

    let guide_len_verts = guide.vertices.len();
    let (len_verts, cross_verts) = if spt.fronds.enabled_by_supplemental_lod {
        (guide_len_verts, guide_cross_verts)
    } else {
        let min_len = (spt.fronds.min_cross_segments + 1) as f32;
        let lv = (min_len + lod_t * (guide_len_verts as f32 - min_len)) as i32;
        let min_cross = (spt.fronds.num_blossom_levels * 2 + 1) as f32;
        let cv = (min_cross + lod_t * (guide_cross_verts as f32 - min_cross)) as i32;
        (lv.max(2) as usize, cv.max(2) as usize)
    };

    let len_segs = len_verts - 1;
    let cross_segs = cross_verts - 1;
    let len_step = guide_len_verts as f32 / len_segs as f32;
    let cross_step = guide_cross_verts as f32 / cross_segs as f32;

    let strip_len = (cross_verts * 2 + 1) * len_segs - 1;
    let mut strip = Vec::with_capacity(strip_len);

    for r in 0..len_segs {
        let r0 = (r as f32 * len_step) as usize;
        let mut r1 = ((r + 1) as f32 * len_step) as usize;
        if r == len_segs - 1 || r1 > guide_len_verts - 1 {
            r1 = guide_len_verts - 1;
        }
        if r % 2 == 0 {
            for c in 0..cross_verts {
                let ci = if c == cross_segs {
                    guide_cross_verts - 1
                } else {
                    ((c as f32 * cross_step) as usize).min(guide_cross_verts - 1)
                };
                strip.push((vertex_offset + r0 * guide_cross_verts + ci) as u32);
                strip.push((vertex_offset + r1 * guide_cross_verts + ci) as u32);
            }
            if r < len_segs - 1 {
                let last = *strip.last().unwrap();
                strip.push(last);
            }
        } else {
            for c in (0..cross_verts).rev() {
                let ci = if c == cross_segs {
                    guide_cross_verts - 1
                } else {
                    ((c as f32 * cross_step) as usize).min(guide_cross_verts - 1)
                };
                strip.push((vertex_offset + r0 * guide_cross_verts + ci) as u32);
                strip.push((vertex_offset + r1 * guide_cross_verts + ci) as u32);
            }
            if r < len_segs - 1 {
                let last = *strip.last().unwrap();
                strip.push(last);
            }
        }
    }

    geom.add_strip(lod, strip);
}
