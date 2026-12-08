//! Tests for ribbon (linked sprite) quad fills (`ObjectNodeEmitterSpriteLinked::FillQuads`).

use super::super::blueprint::Emitter;
use super::super::sim::{EmitterSim, Ribbon};
use super::age_map::BYTE_SCALE;
use super::test_support::{SHOWN, fill, holding, one_at, sized};
use super::{Colour, LinkedFill, POOL_QUADS, Quad, QuadBudget, quads, ribbon_quads};
use paragon_math::math::Vec3;

/// A ribbon (linked) whose age map holds the half-sizes 1 and `sy` and the colour `colour` all its life, its live
/// multipliers 1, its frame 0 and its UV counter `uv_count`, with joints at `places` (axes +x and +y).
fn ribbon_of(places: &[Vec3], sy: f32, colour: Colour, uv_count: i64) -> (Emitter, EmitterSim) {
    let mut emitter = Emitter {
        link_particles_together: true,
        ..sized(1.0, sy)
    };
    emitter.age_map[0].colour = colour;
    let mut sim = one_at(&emitter, Vec3::ZERO);
    sim.particles = holding(&emitter, places).particles;
    sim.ribbon = Some(Ribbon { frame: 0.0, uv_count });
    (emitter, sim)
}

fn linked_fill(emitter_opacity: f32, seen: bool, frame_delta: f32) -> LinkedFill {
    LinkedFill {
        emitter_opacity,
        seen,
        frame_delta,
    }
}

/// A flipbook of 2 by 2 cells at 8 frames a second.
fn flipbook(emitter: Emitter) -> Emitter {
    Emitter {
        flipbook_type: 1,
        flipbook_frames_per_second: 8.0,
        flipbook_rows: 2,
        flipbook_columns: 2,
        ..emitter
    }
}

fn close(a: Vec3, b: Vec3) -> bool {
    (a - b).length() < 1e-5
}

/// 0x00585116-0x00585128: an emitter opacity (+0x4E0) of 0 or below fills nothing: no pool asked, the frame
/// unmoved. The gate is the emitter's own opacity, not the faded one the alpha takes: a fade of 0 still fills. A
/// NaN, which sets the C0 that `TEST AH, 0x1` reads, is let through.
#[test]
fn a_ribbon_at_no_opacity_fills_nothing_and_keeps_its_frame() {
    let (emitter, mut sim) = ribbon_of(&[Vec3::ZERO, Vec3::X], 1.0, [1.0; 4], -1);
    let emitter = flipbook(emitter);
    for gate in [0.0, -1.0] {
        let mut budget = QuadBudget::default();
        let got = fill(&mut sim, &emitter, false, linked_fill(gate, true, 1.0), &mut budget);
        assert_eq!(got, None, "{gate}");
        assert_eq!(budget.requested, [0, 0]);
        assert_eq!(sim.ribbon.unwrap().frame, 0.0);
    }
    let mut budget = QuadBudget::default();
    let got = quads(
        &mut sim,
        &emitter,
        Vec3::ZERO,
        1.0,
        0.0,
        false,
        linked_fill(1.0, true, 0.0),
        &mut budget,
    );
    assert_eq!(got.expect("filled").len(), 2);
    let mut budget = QuadBudget::default();
    let got = fill(&mut sim, &emitter, false, linked_fill(f32::NAN, true, 0.0), &mut budget);
    assert_eq!(got.expect("a NaN is not 0 or less").len(), 2);
}

/// 0x00585141: an object not seen (flag 0x20 clear) fills nothing, even for an emitter not updated only when seen.
#[test]
fn an_unseen_ribbon_fills_nothing_even_one_updated_unseen() {
    let (emitter, mut sim) = ribbon_of(&[Vec3::ZERO], 1.0, [1.0; 4], -1);
    let emitter = Emitter {
        update_only_when_visible: false,
        ..flipbook(emitter)
    };
    let mut budget = QuadBudget::default();
    let got = fill(&mut sim, &emitter, false, linked_fill(1.0, false, 1.0), &mut budget);
    assert_eq!(got, None);
    assert_eq!(budget.requested, [0, 0]);
    assert_eq!(sim.ribbon.unwrap().frame, 0.0);
}

/// 0x0058516F: a ribbon of no joints asks nothing, draws nothing and keeps its frame.
#[test]
fn a_ribbon_without_joints_asks_and_draws_nothing() {
    let (emitter, mut sim) = ribbon_of(&[], 1.0, [1.0; 4], -1);
    let emitter = flipbook(emitter);
    let mut budget = QuadBudget::default();
    assert_eq!(
        fill(&mut sim, &emitter, false, linked_fill(1.0, true, 1.0), &mut budget),
        None
    );
    assert_eq!(budget.requested, [0, 0]);
    assert_eq!(sim.ribbon.unwrap().frame, 0.0);
}

/// 0x00585234: the 32-byte pool is asked for a quad a joint, even for a material with tangents; the granted quads
/// are the oldest; a refusal (0x0058523F) draws nothing and leaves the frame.
#[test]
fn a_ribbon_asks_the_32_byte_pool_and_draws_its_oldest_granted_quads() {
    let places: Vec<Vec3> = (0..4).map(|i| Vec3::new(i as f32, 0.0, 0.0)).collect();
    let (emitter, mut sim) = ribbon_of(&places, 1.0, [1.0; 4], -1);
    let mut budget = QuadBudget::default();
    budget.percentage[0] = 50;
    let got = fill(&mut sim, &emitter, true, SHOWN, &mut budget).expect("granted");
    assert_eq!(budget.requested, [4, 0], "the 32-byte pool is asked");
    assert_eq!(got, ribbon_quads(&sim, &emitter, Vec3::ZERO, 1.0)[..2].to_vec());

    let emitter = flipbook(emitter);
    let mut budget = QuadBudget::default();
    budget.used[0] = POOL_QUADS[0];
    let got = fill(&mut sim, &emitter, true, linked_fill(1.0, true, 1.0), &mut budget);
    assert_eq!(got, None);
    assert_eq!(sim.ribbon.unwrap().frame, 0.0, "a refused fill leaves the frame");
}

/// 0x005851BF-0x00585203, 0x005853F8: granted, the frame moves by the frame delta times the frames a second over
/// the rows times the columns, before the vertices take it; with no flipbook type it stays; the product is not
/// clamped, so a sheet of no rows makes it infinite.
#[test]
fn a_granted_ribbon_moves_its_frame_before_its_vertices_take_it() {
    let (emitter, mut sim) = ribbon_of(&[Vec3::ZERO, Vec3::X], 1.0, [1.0; 4], -1);
    let animated = flipbook(emitter.clone());
    let mut budget = QuadBudget::default();
    let got = fill(&mut sim, &animated, false, linked_fill(1.0, true, 0.5), &mut budget).expect("granted");
    assert_eq!(sim.ribbon.unwrap().frame, 1.0);
    assert!(got.iter().flat_map(|q| q.corners).all(|c| c.texcoord[2] == 1.0));

    let mut budget = QuadBudget::default();
    fill(&mut sim, &emitter, false, linked_fill(1.0, true, 0.5), &mut budget);
    assert_eq!(sim.ribbon.unwrap().frame, 1.0, "no flipbook type: unmoved");

    let rowless = Emitter {
        flipbook_rows: 0,
        ..animated
    };
    let mut budget = QuadBudget::default();
    fill(&mut sim, &rowless, false, linked_fill(1.0, true, 0.5), &mut budget);
    assert_eq!(sim.ribbon.unwrap().frame, f32::INFINITY);
}

/// A quad a joint, oldest first: joint to joint, the last from the newest joint to the emitter (slot 0x74,
/// 0x0058574E); corners at+w (u 1), at-w (u 0), then far at-w (u 0), at+w (u 1).
#[test]
fn a_ribbon_runs_joint_to_joint_and_the_newest_to_the_emitter() {
    let (emitter, sim) = ribbon_of(&[Vec3::ZERO, Vec3::X], 0.5, [1.0; 4], -1);
    let to = Vec3::new(3.0, 0.0, 0.0);
    let q = ribbon_quads(&sim, &emitter, to, 1.0);
    assert_eq!(q.len(), 2);
    let w = Vec3::Y * 0.5;
    let at = |q: &Quad| q.corners.map(|c| c.at);
    let u = |q: &Quad| q.corners.map(|c| c.texcoord[0]);
    assert_eq!(at(&q[0]), [w, -w, Vec3::X - w, Vec3::X + w]);
    assert_eq!(at(&q[1]), [Vec3::X + w, Vec3::X - w, to - w, to + w]);
    assert_eq!(u(&q[0]), [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(u(&q[1]), [1.0, 0.0, 0.0, 1.0]);
}

/// The half-width: the oldest joint's axis B times its ScaleY; between two joints their axes B summed, halved
/// (`DivideScalar` 0x004D47E0) and made unit (`Normalized` 0x00451A30) times the older's ScaleY; at the emitter the
/// newest's own axis B, not made unit, times its ScaleY (0x00585704-0x00585737).
#[test]
fn a_ribbons_half_width_is_the_older_joints_scale_on_the_joints_mean_axis() {
    let (emitter, mut sim) = ribbon_of(&[Vec3::ZERO, Vec3::X], 1.0, [1.0; 4], -1);
    sim.particles[1].axes.b = Vec3::Z * 3.0;
    sim.particles[1].size = 2.0;
    let q = ribbon_quads(&sim, &emitter, Vec3::new(3.0, 0.0, 0.0), 1.0);
    let mean = (Vec3::Y + Vec3::Z * 3.0) * (1.0 / 10f32.sqrt());
    assert!(close(q[0].corners[0].at, Vec3::Y));
    assert!(close(q[0].corners[3].at, Vec3::X + mean));
    assert!(close(q[1].corners[0].at, Vec3::X + mean));
    assert!(close(q[1].corners[3].at, Vec3::new(3.0, 0.0, 0.0) + Vec3::Z * 6.0));
}

/// v runs k/d to (k+1)/d by quad. With UvDistributionSize n it repeats every n, starting from the UV counter at
/// (counter - count mod n + n + 1) mod n; with none, d is the joints' count and each quad starts at the last one's
/// end. TEXCOORD0.w is 1.
#[test]
fn a_ribbons_v_runs_over_it_or_repeats_with_the_uv_distribution_size() {
    let places = [Vec3::ZERO, Vec3::X, Vec3::Y];
    let v = |q: &[Quad]| {
        q.iter()
            .map(|q| [q.corners[0].texcoord[1], q.corners[3].texcoord[1]])
            .collect::<Vec<_>>()
    };
    let (emitter, sim) = ribbon_of(&places, 1.0, [1.0; 4], 5);
    let q = ribbon_quads(&sim, &emitter, Vec3::ZERO, 1.0);
    assert_eq!(v(&q), [[0.0, 1.0 / 3.0], [1.0 / 3.0, 2.0 / 3.0], [2.0 / 3.0, 1.0]]);
    assert!(q.iter().flat_map(|q| q.corners).all(|c| c.texcoord[3] == 1.0));

    let (emitter, sim) = ribbon_of(&places, 1.0, [1.0; 4], 0);
    let emitter = Emitter {
        uv_distribution_size: 2,
        ..emitter
    };
    // (0 - 3 mod 2 + 2 + 1) mod 2 = 0.
    assert_eq!(
        v(&ribbon_quads(&sim, &emitter, Vec3::ZERO, 1.0)),
        [[0.0, 0.5], [0.5, 1.0], [0.0, 0.5]]
    );
    let (_, sim) = ribbon_of(&places, 1.0, [1.0; 4], -1);
    let emitter = Emitter {
        uv_distribution_size: 4,
        ..emitter
    };
    // (-1 - 3 + 4 + 1) mod 4 = 1.
    assert_eq!(
        v(&ribbon_quads(&sim, &emitter, Vec3::ZERO, 1.0)),
        [[0.25, 0.5], [0.5, 0.75], [0.75, 1.0]]
    );
}

/// The oldest joint's colour: the age map's times the live multiplier, its alpha faded by the opacity, held to 0..1
/// (`Saturate` 0x0053DD70) and cut to bytes of 255 (0x0058534D-0x005853A1).
#[test]
fn a_ribbons_oldest_colour_is_faded_held_and_cut_to_bytes() {
    let (emitter, mut sim) = ribbon_of(&[Vec3::ZERO], 1.0, [0.5, 0.5, 0.5, 1.0], -1);
    sim.live.colour = [4.0, -1.0, 1.0, 1.0];
    let q = ribbon_quads(&sim, &emitter, Vec3::ZERO, 0.5);
    let byte = |b: f32| b / BYTE_SCALE;
    assert_eq!(q[0].corners[0].colour, [1.0, 0.0, byte(127.0), byte(127.0)]);
    assert_eq!(q[0].corners[1].colour, q[0].corners[0].colour);
}

/// A later joint's colour (0x0058567A-0x00585700) is not faded or held: each channel times 255, cut toward 0 and
/// its low byte kept, so 2.0 is 254 and -0.5 is 129. It colours the quads' far ends and the next quad's near ones.
#[test]
fn a_ribbons_later_colours_wrap_in_their_bytes() {
    let (emitter, mut sim) = ribbon_of(&[Vec3::ZERO, Vec3::X], 1.0, [0.5, 0.5, 0.5, 1.0], -1);
    sim.live.colour = [4.0, -1.0, 1.0, 1.0];
    let q = ribbon_quads(&sim, &emitter, Vec3::ZERO, 0.5);
    let byte = |b: f32| b / BYTE_SCALE;
    let later = [byte(254.0), byte(129.0), byte(127.0), 1.0];
    assert_eq!(q[0].corners[2].colour, later);
    assert_eq!(q[0].corners[3].colour, later);
    assert_eq!(q[1].corners.map(|c| c.colour), [later; 4]);
}

/// A ribbon's fill leaves the emitter's box as it was.
#[test]
fn a_ribbons_fill_leaves_the_emitters_box() {
    let (emitter, mut sim) = ribbon_of(&[Vec3::ZERO, Vec3::X], 1.0, [1.0; 4], -1);
    let before = sim.bounds;
    let mut budget = QuadBudget::default();
    assert!(fill(&mut sim, &emitter, false, SHOWN, &mut budget).is_some());
    assert_eq!(sim.bounds, before);
}

/// The fill reads no object scale: a ribbon of a scaled object has the places and widths of an unscaled one.
#[test]
fn a_ribbon_takes_no_object_scale() {
    let (emitter, mut sim) = ribbon_of(&[Vec3::ZERO, Vec3::X], 0.5, [1.0; 4], -1);
    let mut budget = QuadBudget::default();
    let got = quads(&mut sim, &emitter, Vec3::ZERO, 3.0, 1.0, false, SHOWN, &mut budget).expect("granted");
    assert_eq!(got[0].corners[0].at, Vec3::Y * 0.5);
    assert_eq!(got[0].corners[3].at, Vec3::X + Vec3::Y * 0.5);
}
