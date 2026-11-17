//! The splats physics particles leave where they land (`SpawnSplat` 0x005405E0, `UpdateSplats` 0x005411B0): each a grid of
//! samples on the ground, aged with its emitter. The app draws them.

use super::blueprint::Splat;
use super::fill::{Colour, evaluate_age_map, saturated, times};
use super::sim::{Lcg, ParticleScene};
use crate::math::Vec3;

/// Live splats an emitter keeps: the batch's capacity (0x00AF7EA0, read at 0x00561129); a further one is dropped (0x00562B40).
pub const MOST_SPLATS: usize = 5;

/// A decal a landed particle left (`SpawnSplat` 0x005405E0): a grid of the splat's samples on the ground.
#[derive(Clone, Debug)]
pub struct SplatRecord {
    pub age: f32,
    pub inv_life: f32,
    pub frame: f32,
    /// By row, then column: the place, and whether it is shown.
    pub vertices: Vec<(Vec3, f32)>,
}

/// How far over the ground a splat's sample is laid: the double at 0x00AF70B0, added to the hit's height at 0x00540B8D and
/// 0x00540C83.
const SPLAT_LIFT: f32 = 0.05;

/// The share of the larger of the grid's steps a sample's largest step to a neighbour may reach and the sample still be
/// shown: the double at 0x00AF7EE8, multiplied at 0x00540D15.
const MOST_STEP_SHARE: f32 = 0.75;

/// `GraphicsStructures::ObjectNodeEmitter::SpawnSplat` (0x005405E0): a splat of `samples_width` by `samples_height`
/// samples laid where a particle landed, `at`.
///
/// One draw of the shared stream (`RandomSignedUnitFloat`'s scale, 0x0054064D-0x0054066F) times the orientation range
/// turns it about z: its axes are (cos, -sin, 0) and (-sin, -cos, 0) (`FSINCOS` at 0x00540677), each times its step,
/// the width or height over the samples less one (0x005406E1-0x0054071A, `MULPS` at 0x00540869 and 0x00540892). Sample
/// (row r, column c) is (-x axis * half the width + c * the scaled x axis) + (r * the scaled y axis + (-y axis * half the
/// height + `at`)), summed in that order (`ADDPS` at 0x005408E0, 0x00540920, 0x005409AF, 0x005409B2). The ground under
/// each sample (the two probes at 0x00540B4A and 0x00540C37, the app's [`ParticleScene::splat_ground`]) lifted by
/// [`SPLAT_LIFT`] is its height; with no ground it is laid at `at`'s height (0x0054101F) and not shown. A sample with
/// ground is shown unless its largest height step to any of its eight neighbours, one with no ground being an infinite
/// step, is past [`MOST_STEP_SHARE`] of the larger step (0x00540CEE-0x0054104F).
///
/// With all of the emitter's [`MOST_SPLATS`] live, no slot is given (AllocateSlot 0x00562B40, 0x00540CD0) and nothing is
/// kept; the turn's draw is taken all the same. A splat kept starts at age 0 (0x00541137), with the inverse of its life
/// (0x00541132) and its first frame a second draw times [`UNIT_SCALE`](crate::random::UNIT_SCALE) when its flipbook
/// starts at random (0x0054113A-0x00541174), else 0.
///
/// Left: a blueprint with fewer than 2 samples on a side keeps no splat here. The exe divides the side by 0, or by
/// 2^32 - 1 for no samples (0x005406EB-0x0054071A), and lays samples that are not numbers or none, which draw nothing;
/// it still takes a slot and the frame's draw for them. A kept sample's x and y are the sample's, where the exe copies
/// the hit's (0x00540B73, 0x00540C63): both probes run straight down z, so they are the same. The record's copy of the
/// particle's place and its slot's id (0x00541117-0x00541125) have no reader: the app lays the slots out in the
/// records' order.
pub fn spawn_splat(
    records: &mut Vec<SplatRecord>,
    splat: &Splat,
    at: Vec3,
    ground: Option<&dyn ParticleScene>,
    random: &mut Lcg,
) {
    let a = random.signed_unit() * splat.orientation_range;
    let (columns, rows) = (splat.samples_width as usize, splat.samples_height as usize);
    if records.len() >= MOST_SPLATS || columns < 2 || rows < 2 {
        return;
    }
    let (sin, cos) = a.sin_cos();
    let (x_axis, y_axis) = (Vec3::new(cos, -sin, 0.0), Vec3::new(-sin, -cos, 0.0));
    let (step_x, step_y) = (splat.width / (columns - 1) as f32, splat.height / (rows - 1) as f32);
    let (across, down) = (x_axis * step_x, y_axis * step_y);
    let (half_width, half_height) = (splat.width * 0.5, splat.height * 0.5);
    let first_column = Vec3::new(-cos * half_width, sin * half_width, -0.0 * half_width);
    let first_row = Vec3::new(sin * half_height, cos * half_height, -0.0 * half_height) + at;
    let heights: Vec<(Vec3, Option<f32>)> = (0..rows)
        .flat_map(|r| (0..columns).map(move |c| (r, c)))
        .map(|(r, c)| {
            let row = down * r as f32 + first_row;
            let p = (first_column + across * c as f32) + row;
            let lifted = |z: f32| z + SPLAT_LIFT;
            (p, ground.and_then(|g| g.splat_ground(p)).map(lifted))
        })
        .collect();
    let larger = if step_y < step_x { step_x } else { step_y };
    let most = MOST_STEP_SHARE * larger;
    let vertices = valid_splat_vertices(&heights, columns, rows, most, at.z);
    records.push(SplatRecord {
        age: 0.0,
        inv_life: 1.0 / splat.life,
        frame: if splat.flipbook_random_start_frame {
            random.unit()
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

/// `UpdateSplats` (0x005411B0): each ages; gone when below 0 or past its life, the rest keeping their order (`RemoveAt`
/// 0x005404E0 moves the later ones down); its flipbook moves on, a held one stopping on its last frame.
///
/// The flipbook's divisor is the rows times the columns as they are (`IMUL` at 0x00541201), unclamped: a sheet with none
/// divides by 0, as the particles' step does.
pub fn update_splats(records: &mut Vec<SplatRecord>, splat: &Splat, h: f32) {
    records.retain_mut(|r| {
        if r.age >= 0.0 {
            r.age += h;
        }
        if r.age < 0.0 || r.age * r.inv_life >= 1.0 {
            return false;
        }
        if splat.flipbook_type != 0 {
            let cells = splat.flipbook_rows.wrapping_mul(splat.flipbook_columns) as f32;
            r.frame += splat.flipbook_frames_per_second * h / cells;
            if splat.hold_last_frame && r.frame >= 1.0 {
                r.frame = cells / (cells + 1.0);
            }
        }
        true
    });
}

/// The inverse life a splat record holds when it has none to age by: the float at 0x00AE2E00, compared with the record's
/// +0x24 at 0x005401C9. Such a splat is coloured as at its birth.
const NO_INVERSE_LIFE: f32 = -1.0;

/// The share of its life a splat is coloured at (`FillSplats` 0x005401C1-0x00540204): 0 for a record with no life
/// ([`NO_INVERSE_LIFE`]), else its age times its inverse life (0x005401E5).
///
/// Left: the exe colours a splat aged below 0 (0x005401E3), or whose share is 1 or more (0x005401F4), at share 1. No
/// record filled is either: a splat is born at age 0 (`SpawnSplat` 0x00541137) and only [`update_splats`] ages it,
/// which drops it on the same two tests (0x0054128F, 0x005412A2) before it is filled.
fn splat_life_share(record: &SplatRecord) -> f32 {
    if record.inv_life == NO_INVERSE_LIFE {
        0.0
    } else {
        record.age * record.inv_life
    }
}

/// A channel of a colour held to 0..1 as the vertex's byte takes it: times 255 (`Vector4f::Scaled` 0x0053DEC0 by the
/// float at 0x00AF7EE0) and cut toward 0 (`CVTTSS2SI`, 0x00540285-0x005402AF).
fn colour_byte(x: f32) -> u8 {
    (x * f32::from(u8::MAX)) as u8
}

/// `GraphicsStructures::ObjectNodeEmitter::FillSplats` (0x00540090): each live splat's vertices' colours, as bytes of
/// red, green, blue and alpha, the records' vertices in order. A splat's colour is its age map at its share of life
/// ([`splat_life_share`]) times the batch's `colour_multiplier` (`EvaluateAgeMap` 0x005607C0 called at 0x0054023C),
/// held to 0..1 (`Vector4f::Saturate` 0x0053DD70) and taken to bytes ([`colour_byte`]). Each of the slot's vertices takes
/// those bytes, its alpha the splat's times the vertex's validity, cut toward 0 (`SetSlotColor` 0x00562C90,
/// 0x00562D40-0x00562D49).
///
/// An age map with no keys colours none (the tests at 0x00540173 and 0x00540181): `None`.
///
/// Left: with no keys the exe still draws the slots, as the vertex buffer last held them (the ranges set at
/// 0x005400C3-0x0054015E, no slot written); the app draws nothing then. The renderable's ranges and the slot's copy of its
/// template vertices (`SetSlotColor` 0x00562CC8) are the D3D buffer's: the app lays the mesh out from the records.
pub fn fill_splats(records: &[SplatRecord], splat: &Splat, colour_multiplier: Colour) -> Option<Vec<[u8; 4]>> {
    if splat.age_map.is_empty() {
        return None;
    }
    Some(
        records
            .iter()
            .flat_map(|record| {
                let (colour, _, _) = evaluate_age_map(&splat.age_map, splat_life_share(record));
                let [r, g, b, a] = saturated(times(colour, colour_multiplier)).map(colour_byte);
                record
                    .vertices
                    .iter()
                    .map(move |&(_, valid)| [r, g, b, (valid * f32::from(a)) as u8])
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[allow(unused_imports)]
    use crate::math::{Quat, Vec2, Vec3};
    #[allow(unused_imports)]
    use crate::rendering::emitter::blueprint::*;
    #[allow(unused_imports)]
    use crate::rendering::emitter::particle::*;
    #[allow(unused_imports)]
    use crate::rendering::emitter::sim::*;
    #[allow(unused_imports)]
    use crate::rendering::emitter::test_frames::*;

    /// Ground whose height under a point is the function's.
    struct Floor(fn(Vec3) -> Option<f32>);

    impl ParticleScene for Floor {
        fn particle_sweep(&self, _: Vec3, _: Vec3, _: f32) -> Option<(Vec3, Vec3)> {
            None
        }
        fn particle_touches(&self, _: Vec3, _: f32) -> bool {
            false
        }
        fn splat_ground(&self, at: Vec3) -> Option<f32> {
            (self.0)(at)
        }
    }

    /// A splat of `columns` by `rows` samples, `width` by `height`, with no turn.
    fn grid(width: f32, height: f32, columns: u32, rows: u32) -> Splat {
        Splat {
            width,
            height,
            samples_width: columns,
            samples_height: rows,
            life: 1.0,
            ..Default::default()
        }
    }

    /// The one splat `splat` lays at `at` over `floor`.
    fn laid(splat: &Splat, at: Vec3, floor: Option<&Floor>) -> SplatRecord {
        let mut records = Vec::new();
        spawn_splat(
            &mut records,
            splat,
            at,
            floor.map(|f| f as &dyn ParticleScene),
            &mut Lcg::default(),
        );
        assert_eq!(records.len(), 1);
        records.remove(0)
    }

    /// Whether each sample is shown, by row then column.
    fn shown(record: &SplatRecord) -> Vec<bool> {
        record.vertices.iter().map(|&(_, s)| s == 1.0).collect()
    }

    /// The height a hit at `z` lays a sample at: `z` plus [`SPLAT_LIFT`] in doubles, rounded once (0x00540B8D).
    fn lifted(z: f32) -> f32 {
        (f64::from(z) + f64::from(SPLAT_LIFT)) as f32
    }

    /// SpawnSplat 0x005405E0, 0x00540612-0x0054066F and 0x00540CD0: the turn's draw comes before the slot is asked for,
    /// so a splat dropped by a full pool still takes one draw of the stream.
    #[test]
    fn the_turn_is_drawn_even_when_the_pool_is_full() {
        let splat = small_splat();
        let mut random = Lcg::default();
        let mut records = Vec::new();
        for _ in 0..MOST_SPLATS {
            spawn_splat(&mut records, &splat, Vec3::ZERO, None, &mut random);
        }
        let before = random.0;
        spawn_splat(&mut records, &splat, Vec3::ZERO, None, &mut random);
        let mut once = Lcg(before);
        once.raw();
        assert_eq!(random.0, once.0);
        assert_eq!(records.len(), MOST_SPLATS);
    }

    /// SpawnSplat 0x005405E0, 0x00540677-0x005409CA: with no turn, column c lies c steps of width / (columns - 1) along x
    /// from the particle less half the width, and row r lies r steps of height / (rows - 1) along -y from the particle
    /// plus half the height.
    #[test]
    fn an_unturned_grid_runs_along_x_and_down_y_from_its_corner() {
        let record = laid(&grid(2.0, 4.0, 3, 3), Vec3::new(10.0, 20.0, 5.0), None);
        let places: Vec<[f32; 3]> = record.vertices.iter().map(|&(p, _)| p.to_array()).collect();
        let mut expected = Vec::new();
        for r in 0..3 {
            for c in 0..3 {
                expected.push([9.0 + c as f32, 22.0 - 2.0 * r as f32, 5.0]);
            }
        }
        assert_eq!(places, expected);
    }

    /// SpawnSplat 0x005405E0, `FSINCOS` at 0x00540677: a turn of a makes the x axis (cos a, -sin a, 0) and the y axis
    /// (-sin a, -cos a, 0); the grid's corner is the particle less half the width along x and half the height along y.
    #[test]
    fn a_turned_grid_turns_both_axes_by_the_drawn_angle() {
        let splat = Splat {
            orientation_range: 1.5,
            ..grid(2.0, 4.0, 2, 2)
        };
        let a = Lcg::default().signed_unit() * 1.5;
        assert!(a.abs() > 0.1, "the draw turns the grid");
        let record = laid(&splat, Vec3::ZERO, None);
        let (x, y) = (Vec3::new(a.cos(), -a.sin(), 0.0), Vec3::new(-a.sin(), -a.cos(), 0.0));
        let corner = Vec3::ZERO - x * 1.0 - y * 2.0;
        let expected = [corner, corner + x * 2.0, corner + y * 4.0, corner + x * 2.0 + y * 4.0];
        for (&(p, _), e) in record.vertices.iter().zip(expected) {
            assert!((p - e).length() < 1e-5, "{p:?} against {e:?}");
        }
        let half = (1.0f32 + 4.0).sqrt();
        for &(p, _) in &record.vertices {
            assert!(
                (p.length() - half).abs() < 1e-5,
                "each corner keeps its distance from the particle"
            );
        }
    }

    /// SpawnSplat 0x005405E0, 0x00540B73-0x00540B8D: a sample with ground is laid at the ground's height plus
    /// [`SPLAT_LIFT`], added in doubles, at its own x and y, and on flat ground it is shown.
    #[test]
    fn a_sample_with_ground_is_laid_on_it_lifted() {
        let floor = Floor(|_| Some(1.3));
        let record = laid(&grid(2.0, 2.0, 2, 2), Vec3::new(4.0, 6.0, 9.0), Some(&floor));
        let unlaid = laid(&grid(2.0, 2.0, 2, 2), Vec3::new(4.0, 6.0, 9.0), None);
        for (&(p, s), &(q, _)) in record.vertices.iter().zip(&unlaid.vertices) {
            assert_eq!(p, Vec3::new(q.x, q.y, lifted(1.3)));
            assert_eq!(s, 1.0);
        }
    }

    /// SpawnSplat 0x005405E0, 0x00540C8B-0x00540C9A and 0x00541013-0x0054104F: a sample with no ground under it is laid at
    /// the particle's height and is not shown.
    #[test]
    fn a_sample_with_no_ground_is_at_the_particles_height_unshown() {
        let floor = Floor(|p| (p.x > 0.0).then_some(0.0));
        let record = laid(&grid(2.0, 2.0, 2, 2), Vec3::new(0.0, 0.0, 7.0), Some(&floor));
        for &(p, s) in &record.vertices {
            if p.x < 0.0 {
                assert_eq!((p.z, s), (7.0, 0.0));
            }
        }
    }

    /// SpawnSplat 0x005405E0, `FCOMPP` at 0x0054103E: a sample is shown while its largest step to its neighbours is at most
    /// [`MOST_STEP_SHARE`] of the grid's step, the limit itself included, and hidden past it, with every neighbour of the
    /// step.
    #[test]
    fn a_step_up_to_the_limit_is_shown_and_past_it_hidden() {
        let splat = grid(2.0, 2.0, 3, 3);
        assert_eq!(MOST_STEP_SHARE * 1.0, 0.75);
        assert_eq!((lifted(0.75) - lifted(0.0)).abs(), 0.75, "a step of the limit itself");
        let at_limit = Floor(|p| Some(if p.x.abs() < 0.5 && p.y.abs() < 0.5 { 0.75 } else { 0.0 }));
        assert_eq!(shown(&laid(&splat, Vec3::ZERO, Some(&at_limit))), [true; 9]);
        let past = Floor(|p| Some(if p.x.abs() < 0.5 && p.y.abs() < 0.5 { 0.8 } else { 0.0 }));
        assert_eq!(shown(&laid(&splat, Vec3::ZERO, Some(&past))), [false; 9]);
    }

    /// SpawnSplat 0x005405E0, 0x00540D35-0x00540FFC: a neighbour with no ground is an infinite step, so every sample
    /// beside it is hidden; the samples clear of it are shown.
    #[test]
    fn a_neighbour_with_no_ground_hides_the_samples_beside_it() {
        let floor = Floor(|p| (!(p.x < -0.5 && p.y > 0.5)).then_some(0.0));
        let record = laid(&grid(2.0, 2.0, 3, 3), Vec3::ZERO, Some(&floor));
        assert_eq!(
            shown(&record),
            [false, false, true, false, false, true, true, true, true]
        );
    }

    /// SpawnSplat 0x005405E0, 0x00540D4D-0x00540FFC: all eight neighbours count, the diagonal ones too, and none past
    /// the grid's edge: a corner raised past the limit hides itself and the three samples touching it, no other.
    #[test]
    fn a_step_hides_its_diagonal_neighbour_and_no_sample_further() {
        let corner = Floor(|p| Some(if p.x < -0.5 && p.y > 0.5 { 2.0 } else { 0.0 }));
        let record = laid(&grid(2.0, 2.0, 3, 3), Vec3::ZERO, Some(&corner));
        assert_eq!(
            shown(&record),
            [false, false, true, false, false, true, true, true, true]
        );
        let far_corner = Floor(|p| Some(if p.x > 0.5 && p.y < -0.5 { 2.0 } else { 0.0 }));
        let record = laid(&grid(2.0, 2.0, 3, 3), Vec3::ZERO, Some(&far_corner));
        assert_eq!(
            shown(&record),
            [true, true, true, true, false, false, true, false, false]
        );
    }

    /// SpawnSplat 0x005405E0, 0x00540CEE-0x00540D15: the limit is a share of the larger of the two steps, whichever axis
    /// it is on: with steps of 1 and 2 a step of 1.2 is within 0.75 of 2.
    #[test]
    fn the_limit_takes_the_larger_step_on_either_axis() {
        let bump = Floor(|p| Some(if p.x.abs() < 0.5 && p.y.abs() < 0.5 { 1.2 } else { 0.0 }));
        assert_eq!(shown(&laid(&grid(2.0, 4.0, 3, 3), Vec3::ZERO, Some(&bump))), [true; 9]);
        assert_eq!(shown(&laid(&grid(4.0, 2.0, 3, 3), Vec3::ZERO, Some(&bump))), [true; 9]);
        assert_eq!(shown(&laid(&grid(2.0, 2.0, 3, 3), Vec3::ZERO, Some(&bump))), [false; 9]);
    }

    /// SpawnSplat 0x005405E0, 0x005410F8-0x00541137: a splat kept is added after the live ones, at age 0 with the inverse
    /// of its life.
    #[test]
    fn a_kept_splat_starts_at_age_0_with_its_lifes_inverse() {
        let splat = Splat {
            life: 4.0,
            ..grid(1.0, 1.0, 2, 2)
        };
        let record = laid(&splat, Vec3::ZERO, None);
        assert_eq!((record.age, record.inv_life), (0.0, 0.25));

        let mut records = Vec::new();
        let mut random = Lcg::default();
        spawn_splat(&mut records, &splat, Vec3::ZERO, None, &mut random);
        records[0].age = 1.0;
        let shorter = Splat { life: 2.0, ..splat };
        spawn_splat(&mut records, &shorter, Vec3::ZERO, None, &mut random);
        let kept: Vec<(f32, f32)> = records.iter().map(|r| (r.age, r.inv_life)).collect();
        assert_eq!(kept, [(1.0, 0.25), (0.0, 0.5)]);
    }

    /// SpawnSplat 0x005405E0, 0x0054113A-0x00541174: a random start frame is a second draw times
    /// [`UNIT_SCALE`](crate::random::UNIT_SCALE), rounded once; without it the frame is 0 and the stream is drawn once.
    #[test]
    fn a_random_start_frame_is_a_second_draw() {
        let random_start = Splat {
            flipbook_random_start_frame: true,
            ..grid(1.0, 1.0, 2, 2)
        };
        let mut expected = Lcg::default();
        expected.raw();
        let frame = (f64::from(expected.raw()) * crate::random::UNIT_SCALE) as f32;
        let mut random = Lcg::default();
        let mut records = Vec::new();
        spawn_splat(&mut records, &random_start, Vec3::ZERO, None, &mut random);
        assert_eq!(records[0].frame, frame);
        assert_eq!(random.0, expected.0);

        let mut random = Lcg::default();
        let mut records = Vec::new();
        spawn_splat(&mut records, &grid(1.0, 1.0, 2, 2), Vec3::ZERO, None, &mut random);
        let mut once = Lcg::default();
        once.raw();
        assert_eq!((records[0].frame, random.0), (0.0, once.0));
    }

    /// At most five live, a sixth dropped; each goes at its life's end; a held flipbook stops on its last frame.
    #[test]
    fn a_splat_ages_and_a_sixth_is_dropped() {
        let splat = Splat {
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

    /// A record with no samples, aged `age`, of inverse life `inv_life`, on flipbook frame `frame`.
    fn record(age: f32, inv_life: f32, frame: f32) -> SplatRecord {
        SplatRecord {
            age,
            inv_life,
            frame,
            vertices: Vec::new(),
        }
    }

    /// A splat whose flipbook has `rows` by `columns` cells at 4 frames a second.
    fn flipbook(rows: u32, columns: u32, hold_last_frame: bool) -> Splat {
        Splat {
            flipbook_type: 1,
            flipbook_frames_per_second: 4.0,
            flipbook_rows: rows,
            flipbook_columns: columns,
            hold_last_frame,
            ..small_splat()
        }
    }

    /// UpdateSplats 0x005411B0, 0x0054126F-0x00541284: a splat aged 0 or more ages by the step.
    #[test]
    fn a_splat_at_age_0_or_more_ages_by_the_step() {
        let mut records = vec![record(0.0, 0.1, 0.0), record(0.25, 0.1, 0.0)];
        update_splats(&mut records, &small_splat(), 0.5);
        let ages: Vec<f32> = records.iter().map(|r| r.age).collect();
        assert_eq!(ages, [0.5, 0.75]);
    }

    /// UpdateSplats 0x005411B0, 0x00541287-0x005412CE: one below 0, or whose age times its inverse life reaches 1 (1 itself
    /// included), goes; the rest keep their order (`RemoveAt` 0x005404E0 moves the later ones down).
    #[test]
    fn a_splat_below_0_or_at_its_lifes_end_goes_and_the_rest_keep_their_order() {
        let mut records = vec![
            record(0.0, 1.0, 1.0),
            record(0.5, 1.0, 2.0),
            record(-1.0, 1.0, 3.0),
            record(0.0, 0.5, 4.0),
            record(0.9, 1.0, 5.0),
        ];
        update_splats(&mut records, &small_splat(), 0.5);
        let kept: Vec<f32> = records.iter().map(|r| r.frame).collect();
        assert_eq!(kept, [1.0, 4.0]);
    }

    /// UpdateSplats 0x005411B0, 0x005411E5-0x0054124B: with a flipbook type a kept splat's frame moves by the frames per
    /// second times the step over rows times columns; without one it stays.
    #[test]
    fn a_splats_frame_moves_by_its_flipbooks_rate_over_its_cells() {
        let mut records = vec![record(0.0, 0.1, 0.25)];
        update_splats(&mut records, &flipbook(2, 3, false), 0.5);
        assert_eq!(records[0].frame, 0.25 + 4.0 * 0.5 / 6.0);
        let still = Splat {
            flipbook_type: 0,
            ..flipbook(2, 3, false)
        };
        let mut records = vec![record(0.0, 0.1, 0.25)];
        update_splats(&mut records, &still, 0.5);
        assert_eq!(records[0].frame, 0.25);
    }

    /// UpdateSplats 0x005411B0, 0x005412D0-0x005412F4: a held flipbook whose frame would reach 1 is put on
    /// cells / (cells + 1); one under 1 moves on, and without the hold it passes 1.
    #[test]
    fn a_held_flipbook_reaching_1_stops_on_its_last_cell() {
        let step = |frame: f32, hold: bool| {
            let mut records = vec![record(0.0, 0.1, frame)];
            update_splats(&mut records, &flipbook(2, 2, hold), 0.5);
            records[0].frame
        };
        assert_eq!(step(0.5, true), 4.0 / 5.0);
        assert_eq!(step(0.25, true), 0.75);
        assert_eq!(step(0.5, false), 1.0);
        assert_eq!(step(0.9, false), 0.9 + 0.5);
    }

    /// UpdateSplats 0x005411B0, `IMUL` at 0x00541201: the divisor is rows times columns unclamped, so a sheet with no rows
    /// divides by 0 and its frame goes infinite; held, it is put on 0 / 1.
    #[test]
    fn a_flipbook_with_no_cells_divides_by_0() {
        let mut records = vec![record(0.0, 0.1, 0.0)];
        update_splats(&mut records, &flipbook(0, 3, false), 0.5);
        assert_eq!(records[0].frame, f32::INFINITY);
        let mut records = vec![record(0.0, 0.1, 0.0)];
        update_splats(&mut records, &flipbook(0, 3, true), 0.5);
        assert_eq!(records[0].frame, 0.0);
    }

    /// UpdateSplats 0x005411B0, 0x005412C8-0x005412CE: after a removal the index and count both drop, so the splat moved
    /// into the removed one's place is aged and stepped once, as is every later one.
    #[test]
    fn the_splats_after_a_removed_one_are_each_stepped_once() {
        let mut records = vec![
            record(0.9, 1.0, 0.0),
            record(0.0, 0.1, 0.0),
            record(0.9, 1.0, 0.0),
            record(0.0, 0.1, 0.25),
        ];
        update_splats(&mut records, &flipbook(2, 2, false), 0.5);
        let kept: Vec<(f32, f32)> = records.iter().map(|r| (r.age, r.frame)).collect();
        assert_eq!(kept, [(0.5, 0.5), (0.5, 0.75)]);
    }

    /// A 2 by 2 splat living 1 second.
    fn small_splat() -> Splat {
        Splat {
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
    fn spawn_at(records: &mut Vec<SplatRecord>, splat: &Splat, x: f32, random: &mut Lcg) {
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

    /// A splat record of `age` and `inv_life` whose vertices' validities are `valid`.
    fn aged(age: f32, inv_life: f32, valid: &[f32]) -> SplatRecord {
        SplatRecord {
            age,
            inv_life,
            frame: 0.0,
            vertices: valid.iter().map(|&v| (Vec3::ZERO, v)).collect(),
        }
    }

    /// An age key of grey `level` in every channel at `life_elapsed`.
    fn grey_key(life_elapsed: f32, level: f32) -> AgeKey {
        AgeKey {
            life_elapsed,
            colour: [level; 4],
            ..Default::default()
        }
    }

    /// A splat whose age map runs from 0 at life -1 to 1 at life 3: at a share t, every channel is (t + 1) / 4.
    fn ramp() -> Splat {
        Splat {
            age_map: vec![grey_key(-1.0, 0.0), grey_key(3.0, 1.0)],
            ..small_splat()
        }
    }

    /// The bytes of the one vertex of a splat of `age` and `inv_life` on [`ramp`], its multiplier 1.
    fn ramp_bytes(age: f32, inv_life: f32) -> [u8; 4] {
        fill_splats(&[aged(age, inv_life, &[1.0])], &ramp(), [1.0; 4]).unwrap()[0]
    }

    /// FillSplats 0x00540090, 0x005401C9: a record whose inverse life is the -1 of 0x00AE2E00 is coloured at share 0
    /// whatever its age, not at its age times -1.
    #[test]
    fn a_splat_with_no_inverse_life_is_coloured_at_share_0() {
        // Share 0: (0 + 1) / 4 = 0.25, byte 63; at -0.5 it would be 0.125, byte 31.
        assert_eq!(ramp_bytes(0.5, NO_INVERSE_LIFE), [63; 4]);
        assert_eq!(ramp_bytes(0.0, NO_INVERSE_LIFE), [63; 4]);
    }

    /// FillSplats 0x005401E5-0x005401E8: the share is the age times the inverse life, not the age alone.
    #[test]
    fn a_splats_share_is_its_age_by_its_inverse_life() {
        // 1 x 0.5 = 0.5: 0.375, byte 95; the age alone would be 0.5, byte 127.
        assert_eq!(ramp_bytes(1.0, 0.5), [95; 4]);
        // 3 x 0.25 = 0.75: 0.4375, byte 111.
        assert_eq!(ramp_bytes(3.0, 0.25), [111; 4]);
        // Newly laid: share 0, 0.25, byte 63.
        assert_eq!(ramp_bytes(0.0, 0.5), [63; 4]);
    }

    /// FillSplats 0x0054023C: the age map's colour is times the batch's multiplier (EvaluateAgeMap 0x005607C0), channel by
    /// channel.
    #[test]
    fn a_splats_colour_is_its_age_map_by_the_batchs_multiplier() {
        let bytes = fill_splats(&[aged(1.0, 1.0, &[1.0])], &ramp(), [1.0, 0.5, 0.25, 2.0]).unwrap();
        // 0.5 by each: 0.5, 0.25, 0.125, 1.0.
        assert_eq!(bytes, [[127, 63, 31, 255]]);
    }

    /// Saturate 0x0053DD70 after the multiplier: each channel is held to 0..1 before it is a byte, so one past 1 is 255
    /// and one below 0 is 0, not wrapped.
    #[test]
    fn a_splats_colour_is_held_to_0_to_1_after_the_multiplier() {
        let bytes = fill_splats(&[aged(1.0, 1.0, &[1.0])], &ramp(), [4.0, -1.0, 3.0, 1.0]).unwrap();
        assert_eq!(bytes, [[255, 0, 255, 127]]);
    }

    /// FillSplats 0x00540285-0x005402AF: a channel is times 255 and cut toward 0, not rounded.
    #[test]
    fn a_channel_is_cut_to_its_byte_not_rounded() {
        let splat = Splat {
            age_map: vec![AgeKey {
                life_elapsed: 0.0,
                colour: [0.5, 0.999, 0.003, 1.0],
                ..Default::default()
            }],
            ..small_splat()
        };
        let bytes = fill_splats(&[aged(0.0, 1.0, &[1.0])], &splat, [1.0; 4]).unwrap();
        // 127.5, 254.745, 0.765, 255.
        assert_eq!(bytes, [[127, 254, 0, 255]]);
    }

    /// SetSlotColor 0x00562C90, 0x00562D40-0x00562D49: every vertex of a slot takes the splat's red, green and blue; its
    /// alpha is the splat's alpha byte times its validity, so a vertex not shown is clear.
    #[test]
    fn a_vertexs_alpha_is_the_splats_by_its_validity() {
        let splat = Splat {
            age_map: vec![AgeKey {
                life_elapsed: 0.0,
                colour: [0.25, 0.5, 0.75, 0.5],
                ..Default::default()
            }],
            ..small_splat()
        };
        let bytes = fill_splats(&[aged(0.0, 1.0, &[1.0, 0.0, 1.0, 0.0])], &splat, [1.0; 4]).unwrap();
        assert_eq!(
            bytes,
            [
                [63, 127, 191, 127],
                [63, 127, 191, 0],
                [63, 127, 191, 127],
                [63, 127, 191, 0]
            ]
        );
    }

    /// FillSplats 0x005401B2-0x005402F0: each splat colours its own slot by its own age, the slots in the records' order.
    #[test]
    fn each_splat_colours_its_own_vertices_by_its_own_age() {
        let records = [aged(1.0, 1.0, &[1.0, 1.0]), aged(0.0, 1.0, &[1.0, 1.0])];
        let bytes = fill_splats(&records, &ramp(), [1.0; 4]).unwrap();
        assert_eq!(bytes, [[127; 4], [127; 4], [63; 4], [63; 4]]);
    }

    /// FillSplats 0x00540173-0x00540181: an age map with no keys colours no splat.
    #[test]
    fn an_age_map_with_no_keys_colours_none() {
        let splat = small_splat();
        assert!(splat.age_map.is_empty());
        assert_eq!(fill_splats(&[aged(0.0, 1.0, &[1.0])], &splat, [1.0; 4]), None);
    }
}
