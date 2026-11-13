//! A physics emitter's splats: where its particles land they leave a decal (the blood pools, the grease), at most five
//! live to an emitter, each a grid of vertices laid on the ground and aged by its own life (`SpawnSplat` 0x005405E0,
//! `FillSplats` 0x00540090).

use crate::render::material::ATTRIBUTE_VFX_FRAME;
use crate::render::vfx::emitter::fill::evaluate_age_map;
use crate::render::vfx::emitter::{EmitterSim, Lcg};
use bevy::mesh::Indices;
use bevy::prelude::*;
use daolib_sys::Emitter;
use paragon_core::splat_object_vertex_pool::splat_object_vertex_pool;

/// Live splats an emitter keeps: the batch's capacity (0x00AF7EA0, read at 0x00561129); a further one is dropped (0x00562B40).
const MOST_SPLATS: usize = 5;

/// A decal a landed particle left (`SpawnSplat` 0x005405E0): a grid of the splat's samples on the ground.
#[derive(Clone, Debug)]
pub(crate) struct SplatRecord {
    age: f32,
    inv_life: f32,
    frame: f32,
    /// By row, then column: the place, and whether it is shown.
    vertices: Vec<(Vec3, f32)>,
}

/// A splat's grid: turned about z by a draw of the birth stream times the orientation range; each point on the ground below
/// it, lifted 0.05; shown only where it found ground and its largest step to its eight neighbours is at most 0.75 of the larger
/// of the grid's steps, so slopes and holes drop out. No ground puts it at the particle's height, not shown.
pub(crate) fn spawn_splat(
    records: &mut Vec<SplatRecord>,
    splat: &daolib_sys::Splat,
    at: Vec3,
    ground: Option<&crate::movement::ground::Ground>,
    random: &mut Lcg,
) {
    let a = random.signed() * splat.orientation_range;
    let (columns, rows) = (splat.samples_width as usize, splat.samples_height as usize);
    if records.len() >= MOST_SPLATS || columns < 2 || rows < 2 {
        return;
    }
    let (x_axis, y_axis) = (Vec3::new(a.cos(), -a.sin(), 0.0), Vec3::new(-a.sin(), -a.cos(), 0.0));
    let (step_x, step_y) = (splat.width / (columns - 1) as f32, splat.height / (rows - 1) as f32);
    let origin = at - x_axis * (splat.width * 0.5) - y_axis * (splat.height * 0.5);
    let heights: Vec<(Vec3, Option<f32>)> = (0..rows)
        .flat_map(|r| (0..columns).map(move |c| (r, c)))
        .map(|(r, c)| {
            let p = origin + x_axis * (c as f32 * step_x) + y_axis * (r as f32 * step_y);
            (p, ground.and_then(|g| g.splat_ground(p.to_array())).map(|z| z + 0.05))
        })
        .collect();
    let most = 0.75 * step_x.max(step_y);
    let vertices = valid_splat_vertices(&heights, columns, rows, most, at.z);
    records.push(SplatRecord {
        age: 0.0,
        inv_life: 1.0 / splat.life,
        frame: if splat.flipbook_random_start_frame {
            random.u()
        } else {
            0.0
        },
        vertices,
    });
}

/// The grid's vertices from its heights: the neighbours' test, a neighbour with no ground failing it.
fn valid_splat_vertices(
    heights: &[(Vec3, Option<f32>)],
    columns: usize,
    rows: usize,
    most: f32,
    fallback: f32,
) -> Vec<(Vec3, f32)> {
    (0..rows)
        .flat_map(|r| (0..columns).map(move |c| (r, c)))
        .map(|(r, c)| {
            let (p, z) = heights[r * columns + c];
            let Some(z) = z else {
                return (Vec3::new(p.x, p.y, fallback), 0.0);
            };
            let steady = (r.saturating_sub(1)..(r + 2).min(rows))
                .flat_map(|nr| (c.saturating_sub(1)..(c + 2).min(columns)).map(move |nc| (nr, nc)))
                .all(|(nr, nc)| {
                    heights[nr * columns + nc]
                        .1
                        .is_some_and(|other| (other - z).abs() <= most)
                });
            (Vec3::new(p.x, p.y, z), if steady { 1.0 } else { 0.0 })
        })
        .collect()
}

/// `UpdateSplats` (0x005411B0): each ages; gone when below 0 or past its life; its flipbook moves on, a held one stopping on
/// its last frame.
pub(crate) fn update_splats(records: &mut Vec<SplatRecord>, splat: &daolib_sys::Splat, h: f32) {
    records.retain_mut(|r| {
        if r.age >= 0.0 {
            r.age += h;
        }
        if r.age < 0.0 || r.age * r.inv_life >= 1.0 {
            return false;
        }
        if splat.flipbook_type != 0 {
            let cells = (splat.flipbook_rows.max(1) * splat.flipbook_columns.max(1)) as f32;
            r.frame += splat.flipbook_frames_per_second * h / cells;
            if splat.hold_last_frame && r.frame >= 1.0 {
                r.frame = cells / (cells + 1.0);
            }
        }
        true
    });
}

/// An emitter's splats into their mesh (`FillSplats` 0x00540090, `SetSlotColour` 0x00562C90): a slot of the vertex pool
/// to each live splat, its uvs and triangles as the pool lays them out ([`splat_object_vertex_pool`] 0x00562760), the frame
/// the record's, the colour the splat's own age map by the batch's multiplier, its alpha by the vertex's validity.
pub(crate) fn draw_splats(
    sim: &EmitterSim,
    emitter: &Emitter,
    meshes: &mut Assets<Mesh>,
    visibility: &mut Query<&mut Visibility>,
) {
    let (Some((entity, handle)), Some(splat)) = (&sim.splat_mesh, emitter.splat.as_ref()) else {
        return;
    };
    let want = if sim.splats.is_empty() {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    if let Ok(mut v) = visibility.get_mut(*entity)
        && *v != want
    {
        *v = want;
    }
    if sim.splats.is_empty() {
        return;
    }
    let Some(mut mesh) = meshes.get_mut(handle) else { return };
    let pool = splat_object_vertex_pool(splat.samples_width, splat.samples_height, sim.splats.len() as u32);
    let (mut positions, mut frames, mut colours) = (Vec::new(), Vec::new(), Vec::new());
    for record in &sim.splats {
        // The call at 0x0054023C.
        let (colour, _, _) = evaluate_age_map(&splat.age_map, record.age * record.inv_life);
        let colour = (colour * sim.live.splat_colour).clamp(Vec4::ZERO, Vec4::ONE);
        for (place, valid) in &record.vertices {
            positions.push(place.to_array());
            frames.push([record.frame, 0.0]);
            colours.push([colour.x, colour.y, colour.z, colour.w * valid]);
        }
    }
    let n = positions.len();
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, pool.uvs);
    mesh.insert_attribute(ATTRIBUTE_VFX_FRAME, frames);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 0.0, 1.0]; n]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, vec![[1.0f32, 0.0, 0.0, 1.0]; n]);
    mesh.insert_indices(Indices::U16(pool.indices));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A splat's grid: a vertex over a step or with no ground drops out.
    #[test]
    fn a_splats_vertices_drop_out_at_a_step() {
        let flat = |z: Option<f32>, x: f32| (Vec3::new(x, 0.0, 0.0), z);
        let row: Vec<_> = vec![
            flat(Some(0.0), 0.0),
            flat(Some(0.0), 1.0),
            flat(Some(5.0), 2.0),
            flat(None, 3.0),
        ];
        let mut grid = row.clone();
        grid.extend(row);
        let v = valid_splat_vertices(&grid, 4, 2, 0.75, 9.0);
        assert_eq!(v[0].1, 1.0, "flat, its neighbours within the step");
        assert_eq!(v[1].1, 0.0, "beside the step");
        assert_eq!(v[2].1, 0.0, "the step itself, and no ground beside it");
        assert_eq!(
            (v[3].0.z, v[3].1),
            (9.0, 0.0),
            "no ground: the particle's height, not shown"
        );
    }

    /// At most five live, a sixth dropped; each goes at its life's end; a held flipbook stops on its last frame.
    #[test]
    fn a_splat_ages_and_a_sixth_is_dropped() {
        let splat = daolib_sys::Splat {
            width: 1.0,
            height: 1.0,
            samples_width: 2,
            samples_height: 2,
            life: 1.0,
            flipbook_type: 1,
            flipbook_frames_per_second: 4.0,
            flipbook_rows: 2,
            flipbook_columns: 2,
            hold_last_frame: true,
            ..Default::default()
        };
        let mut records = Vec::new();
        let mut random = Lcg::default();
        for _ in 0..6 {
            spawn_splat(&mut records, &splat, Vec3::ZERO, None, &mut random);
        }
        assert_eq!(records.len(), MOST_SPLATS);
        update_splats(&mut records, &splat, 0.5);
        assert!((records[0].frame - 0.5).abs() < 1e-5);
        update_splats(&mut records, &splat, 0.25);
        assert!((records[0].frame - 0.75).abs() < 1e-5);
        update_splats(&mut records, &splat, 0.2);
        update_splats(&mut records, &splat, 0.1);
        assert!(records.is_empty());
    }

    /// A 2 by 2 splat living 1 second.
    fn small_splat() -> daolib_sys::Splat {
        daolib_sys::Splat {
            width: 1.0,
            height: 1.0,
            samples_width: 2,
            samples_height: 2,
            life: 1.0,
            ..Default::default()
        }
    }

    /// Where each record was laid: its first vertex's x, the particle's x less half the width.
    fn places(records: &[SplatRecord]) -> Vec<f32> {
        records
            .iter()
            .map(|r| (r.vertices[0].0.x * 2.0).round() / 2.0)
            .collect()
    }

    /// A splat spawned at x = `x`, with no turn (orientation range 0) and no ground.
    fn spawn_at(records: &mut Vec<SplatRecord>, splat: &daolib_sys::Splat, x: f32, random: &mut Lcg) {
        spawn_splat(records, splat, Vec3::new(x, 0.0, 0.0), None, random);
    }

    #[test]
    fn a_full_pool_drops_a_further_splat_and_keeps_its_live_ones() {
        let (splat, mut random) = (small_splat(), Lcg::default());
        let mut records = Vec::new();
        for x in 0..MOST_SPLATS {
            spawn_at(&mut records, &splat, x as f32 * 10.0, &mut random);
        }
        let before = places(&records);
        spawn_at(&mut records, &splat, 100.0, &mut random);
        assert_eq!(records.len(), MOST_SPLATS);
        assert_eq!(places(&records), before);
    }

    #[test]
    fn a_pool_with_room_keeps_a_new_splat() {
        let (splat, mut random) = (small_splat(), Lcg::default());
        let mut records = Vec::new();
        for n in 1..=MOST_SPLATS {
            spawn_at(&mut records, &splat, 0.0, &mut random);
            assert_eq!(records.len(), n);
        }
    }

    #[test]
    fn a_new_splat_comes_after_every_live_one() {
        let (splat, mut random) = (small_splat(), Lcg::default());
        let mut records = Vec::new();
        for x in [10.0, 20.0, 30.0] {
            spawn_at(&mut records, &splat, x, &mut random);
        }
        assert_eq!(places(&records), [9.5, 19.5, 29.5]);
    }

    #[test]
    fn a_dead_splats_slot_is_taken_again_after_the_survivors() {
        let (splat, mut random) = (small_splat(), Lcg::default());
        let mut records = Vec::new();
        for x in [10.0, 20.0, 30.0] {
            spawn_at(&mut records, &splat, x, &mut random);
        }
        update_splats(&mut records, &splat, 0.6);
        for x in [40.0, 50.0] {
            spawn_at(&mut records, &splat, x, &mut random);
        }
        assert_eq!(records.len(), MOST_SPLATS);
        // The first three pass their life; the last two live on.
        update_splats(&mut records, &splat, 0.5);
        assert_eq!(places(&records), [39.5, 49.5]);
        for x in [60.0, 70.0, 80.0, 90.0] {
            spawn_at(&mut records, &splat, x, &mut random);
        }
        assert_eq!(records.len(), MOST_SPLATS);
        assert_eq!(places(&records), [39.5, 49.5, 59.5, 69.5, 79.5]);
    }
}
