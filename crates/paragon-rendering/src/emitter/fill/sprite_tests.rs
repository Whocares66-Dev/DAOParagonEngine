//! Tests for sprite quad fills (32-byte and 68-byte tangent) and sprite bounds computation.

use super::super::blueprint::Emitter;
use super::super::fade::{EmitterBounds, EmitterBox};
use super::super::test_frames::Components;
use super::test_support::{SHOWN, age_key, fill, holding, one_at, sized};
use super::{LEAST_BOX_PAD, POOL_QUADS, QuadBudget, fill_bounds, sprite_quads};
use paragon_math::math::Vec3;

/// A box from its least corner to its greatest.
fn box_of(min: [f32; 3], max: [f32; 3]) -> EmitterBox {
    EmitterBox {
        min: Vec3::from_array(min),
        max: Vec3::from_array(max),
    }
}

/// The 32-byte fill 0x00550860 (0x00550D34-0x00550D65): the particles' places boxed, padded by the larger of a
/// particle's two half-sizes times the object's scale once, and the emitter boxed; the 68-byte fill 0x00550D80 pads
/// without the object's scale.
#[test]
fn a_fill_boxes_its_particles_padded_by_their_larger_half_size() {
    let emitter = sized(0.5, 2.0);
    let places = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(4.0, 1.0, 0.0)];
    let mut sim = holding(&emitter, &places);
    fill_bounds(&mut sim, &emitter, 3.0, false, 2);
    assert!(sim.bounds.boxed);
    assert_eq!(sim.bounds.bounds, box_of([-6.0, -6.0, -6.0], [10.0, 7.0, 6.0]));
    let mut sim = holding(&emitter, &places);
    fill_bounds(&mut sim, &emitter, 3.0, true, 2);
    assert_eq!(sim.bounds.bounds, box_of([-2.0, -2.0, -2.0], [6.0, 3.0, 2.0]));
}

/// Each fill starts its largest half-size at 0.05 ([`LEAST_BOX_PAD`]): particles smaller than that pad by it.
#[test]
fn a_fill_pads_its_box_by_at_least_the_least_pad() {
    let emitter = sized(0.01, 0.01);
    let mut sim = holding(&emitter, &[Vec3::ZERO]);
    fill_bounds(&mut sim, &emitter, 1.0, false, 1);
    let pad = LEAST_BOX_PAD;
    assert_eq!(sim.bounds.bounds, box_of([-pad, -pad, -pad], [pad, pad, pad]));
}

/// The fill boxes only the particles the pool granted (its count, set by `ParticleVertexPool::Allocate`); refused
/// (none granted), it still writes the splats' box padded by the least pad, and the emitter is boxed. 0x00550D80
/// refused by the pool (0x0055130F) still writes the splats' box padded by the least pad, and boxes the emitter
/// (0x00551354).
#[test]
fn a_fill_boxes_the_granted_particles_from_the_splats_box() {
    let emitter = sized(0.5, 0.5);
    let mut sim = holding(&emitter, &[Vec3::ZERO, Vec3::new(8.0, 0.0, 0.0)]);
    fill_bounds(&mut sim, &emitter, 1.0, false, 1);
    assert_eq!(sim.bounds.bounds, box_of([-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]));

    for tangents in [false, true] {
        let mut sim = holding(&emitter, &[Vec3::ZERO]);
        sim.bounds
            .splat_spawned([Vec3::new(-2.0, -2.0, 0.0), Vec3::new(2.0, 2.0, 0.0)]);
        let splats = sim.bounds.splats;
        fill_bounds(&mut sim, &emitter, 1.0, tangents, 0);
        assert!(sim.bounds.boxed);
        assert_eq!(sim.bounds.bounds, splats.padded(LEAST_BOX_PAD));
    }
    let mut sim = holding(&emitter, &[Vec3::ZERO]);
    sim.bounds
        .splat_spawned([Vec3::new(-2.0, -2.0, 0.0), Vec3::new(2.0, 2.0, 0.0)]);
    fill_bounds(&mut sim, &emitter, 1.0, false, 1);
    assert_eq!(sim.bounds.bounds, box_of([-2.5, -2.5, -0.5], [2.5, 2.5, 0.5]));
}

/// A NaN half-size: the larger of the two is A only when B is under it (0x00550C9B), so a NaN A gives B, and a NaN
/// B is taken; the pad takes the larger unless it is under the pad (0x00550CB6-0x00550CC1), so a NaN becomes the
/// pad.
#[test]
fn a_nan_half_size_b_becomes_the_pad_and_a_nan_a_is_passed_over() {
    let emitter = sized(f32::NAN, 0.5);
    let mut sim = holding(&emitter, &[Vec3::ZERO]);
    fill_bounds(&mut sim, &emitter, 1.0, false, 1);
    assert_eq!(sim.bounds.bounds, box_of([-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]));

    let emitter = sized(0.5, f32::NAN);
    let mut sim = holding(&emitter, &[Vec3::ZERO]);
    fill_bounds(&mut sim, &emitter, 1.0, false, 1);
    assert!(sim.bounds.boxed);
    assert!(
        sim.bounds.bounds.min.is_nan() && sim.bounds.bounds.max.is_nan(),
        "{:?}",
        sim.bounds.bounds
    );
}

/// With no particles (the count, vtable +0x9C, is 0: `JBE` at 0x0055087F) the fill asks the pool for nothing, draws
/// nothing and leaves no box. FillQuadsTangentVertex 0x00550D80: with no particles (`JBE` at 0x00550D9F) nothing is
/// asked of either pool, no quad drawn and no box left.
#[test]
fn a_fill_with_no_particles_asks_draws_and_boxes_nothing() {
    let emitter = sized(1.0, 1.0);
    for tangents in [false, true] {
        let mut sim = holding(&emitter, &[]);
        let mut budget = QuadBudget::default();
        assert_eq!(fill(&mut sim, &emitter, tangents, SHOWN, &mut budget), None);
        assert_eq!(budget.requested, [0, 0]);
        fill_bounds(&mut sim, &emitter, 1.0, tangents, 0);
        assert!(!sim.bounds.boxed);
    }
}

/// The fill asks the 32-byte pool (`Allocate` 0x00562570) for its particles' quads and fills only the first so many
/// it grants; a refusal (null, 0x00550914) fills none. 0x00550D80 asks the 68-byte tangent pool (0x00C31A70,
/// `Allocate` 0x00562570), not the 32-byte one: the first quads it grants are filled, and when it is spent the fill
/// is refused (0x00550E5C) whatever the 32-byte pool holds.
#[test]
fn a_fill_takes_the_first_quads_its_pool_grants_and_none_when_refused() {
    let emitter = sized(1.0, 1.0);
    let places: Vec<Vec3> = (0..4).map(|i| Vec3::new(i as f32, 0.0, 0.0)).collect();
    let mut sim = holding(&emitter, &places);
    for tangents in [false, true] {
        let (pool, other) = if tangents { (1, 0) } else { (0, 1) };
        let mut budget = QuadBudget::default();
        budget.percentage[pool] = 50;
        let got = fill(&mut sim, &emitter, tangents, SHOWN, &mut budget).expect("granted");
        let mut asked = [0; 2];
        asked[pool] = 4;
        assert_eq!(budget.requested, asked, "its own pool is asked");
        assert_eq!(got, sprite_quads(&sim, &emitter, 1.0, 1.0, tangents)[..2].to_vec());

        let mut budget = QuadBudget::default();
        budget.used[pool] = POOL_QUADS[pool];
        assert_eq!(fill(&mut sim, &emitter, tangents, SHOWN, &mut budget), None);
        let mut budget = QuadBudget::default();
        budget.used[other] = POOL_QUADS[other];
        assert!(fill(&mut sim, &emitter, tangents, SHOWN, &mut budget).is_some());
    }
}

/// The age map at each particle's share of life (0x00550A10-0x00550A54: 0 for an inverse life of exactly -1, 1 for
/// an age below 0, the age's share held at 1), times the live colour (+0x39C), the live scale multipliers (+0x3AC,
/// +0x3B0) and the particle's size (+0x28), as EvaluateAgeMap (0x005607C0) is handed them. 0x00550D80 reads the age
/// map at the share of life (0x00550F48-0x00550F8C: 0 for an inverse life of -1, 1 for an age below 0, held at 1),
/// times the live colour (+0x39C), scale multipliers (+0x3AC, +0x3B0) and size (+0x28).
#[test]
fn a_particles_colour_and_size_are_its_age_maps_times_the_multipliers_and_its_size() {
    let key = |t: f32, s: f32, r: f32| age_key(t, s, s, [r, 0.5, 0.5, 0.5]);
    let emitter = Emitter {
        life: 1.0,
        age_map: vec![key(0.0, 1.0, 0.0), key(1.0, 3.0, 0.5)],
        ..Default::default()
    };
    for tangents in [false, true] {
        // Half-size X and the red at a share of life: the corner P - A - B at the origin is (-sx, -sy, 0).
        let at = |age: f32, inv_life: f32| {
            let mut sim = one_at(&emitter, Vec3::ZERO);
            sim.particles[0].age = age;
            sim.particles[0].inv_life = inv_life;
            let q = sprite_quads(&sim, &emitter, 1.0, 1.0, tangents)[0];
            (-q.corners[0].at.x, q.corners[0].colour[0])
        };
        assert_eq!(at(0.5, 1.0), (2.0, 0.25), "half its life");
        assert_eq!(at(0.5, -1.0), (1.0, 0.0), "an inverse life of -1 is never aged");
        assert_eq!(at(-0.5, 1.0), (3.0, 0.5), "an age below 0 is the end of life");
        assert_eq!(at(4.0, 1.0), (3.0, 0.5), "past its life, held at 1");

        let mut sim = one_at(&emitter, Vec3::ZERO);
        sim.particles[0].age = 0.5;
        sim.particles[0].size = 2.0;
        sim.live.scale_x = 3.0;
        sim.live.scale_y = 0.5;
        sim.live.colour = [2.0, 1.0, 1.0, 1.0];
        let q = sprite_quads(&sim, &emitter, 1.0, 1.0, tangents)[0];
        assert_eq!(q.corners[0].at, Vec3::new(-12.0, -2.0, 0.0));
        assert_eq!(q.corners[0].colour[0], 0.5);
    }
}

/// The alpha is multiplied by the opacity (+0x4F4 * +0x4E0, 0x00550AA4) before the colour is held to 0..1
/// (`Vector4f::Saturate` 0x0053DD70). 0x00550D80: the alpha is multiplied by the opacity (+0x4F4 * +0x4E0,
/// 0x00550FDE) before Saturate (0x0053DD70).
#[test]
fn the_opacity_fades_the_alpha_before_it_is_saturated() {
    let mut emitter = sized(1.0, 1.0);
    emitter.age_map[0].colour = [0.5, 0.25, 1.0, 0.8];
    let mut sim = one_at(&emitter, Vec3::ZERO);
    sim.live.colour = [2.0, 2.0, 0.5, 2.0];
    for tangents in [false, true] {
        let q = sprite_quads(&sim, &emitter, 1.0, 0.5, tangents)[0];
        assert_eq!(q.corners[0].colour, [1.0, 0.5, 0.5, 0.8]);
        let q = sprite_quads(&sim, &emitter, 1.0, -1.0, tangents)[0];
        assert_eq!(q.corners[0].colour[3], 0.0, "a negative alpha is held at 0");
    }
}

/// The corners' offsets are axis A (+0x40) times half-size X and axis B (+0x50) times half-size Y, each times the
/// object's scale twice (0x00550B0A-0x00550BA2), where the box's pad takes it once.
#[test]
fn the_corners_take_the_objects_scale_twice() {
    let emitter = sized(1.0, 0.5);
    let mut sim = one_at(&emitter, Vec3::ZERO);
    sim.particles[0].axes.a = Vec3::Y;
    sim.particles[0].axes.b = Vec3::Z;
    let q = sprite_quads(&sim, &emitter, 2.0, 1.0, false)[0];
    assert_eq!(q.corners[2].at, Vec3::new(0.0, 4.0, 2.0));
    fill_bounds(&mut sim, &emitter, 2.0, false, 1);
    assert_eq!(sim.bounds.bounds, box_of([-2.0, -2.0, -2.0], [2.0, 2.0, 2.0]));
}

/// A quad's corners, in order (0x00550BCC-0x00550C90): P-A-B (0, 0), P+A-B (0, 1), P+A+B (1, 1), P-A+B (1, 0), each
/// with the particle's frame (+0x30), a w of 0, and the one colour. 0x00550D80's corners, in order: P-A-B (0, 0),
/// P+A-B (0, 1), P+A+B (1, 1), P-A+B (1, 0), each with the frame (+0x30) and a w of 1 (0x00550EDE-0x00550F2F), and
/// the one colour.
#[test]
fn a_quads_corners_run_minus_a_minus_b_round_to_minus_a_plus_b() {
    let mut emitter = sized(1.0, 2.0);
    emitter.age_map[0].colour = [0.25, 0.5, 0.75, 1.0];
    let mut sim = one_at(&emitter, Vec3::new(1.0, 2.0, 3.0));
    sim.particles[0].frame = 5.0;
    let want = [
        (Vec3::new(0.0, 0.0, 3.0), [0.0, 0.0]),
        (Vec3::new(2.0, 0.0, 3.0), [0.0, 1.0]),
        (Vec3::new(2.0, 4.0, 3.0), [1.0, 1.0]),
        (Vec3::new(0.0, 4.0, 3.0), [1.0, 0.0]),
    ];
    for (tangents, w) in [(false, 0.0), (true, 1.0)] {
        let q = sprite_quads(&sim, &emitter, 1.0, 1.0, tangents)[0];
        for (corner, (at, [u, v])) in q.corners.iter().zip(want) {
            assert_eq!(corner.at, at);
            assert_eq!(corner.texcoord, [u, v, 5.0, w]);
            assert_eq!(corner.colour, [0.25, 0.5, 0.75, 1.0]);
        }
    }
}

/// The box grows by each granted particle's place: on each component the box's own where it is past the place, else
/// the place's (`MAXPS`, `MINPS` at 0x00550CDD, 0x00550CFD), so a place inside the splats' box leaves it.
#[test]
fn a_fill_grows_the_splats_box_by_the_places_past_it() {
    let emitter = sized(0.01, 0.01);
    let mut sim = holding(&emitter, &[Vec3::new(1.0, 5.0, 0.0), Vec3::new(-4.0, 0.0, 0.0)]);
    sim.bounds
        .splat_spawned([Vec3::new(-2.0, -2.0, -2.0), Vec3::new(2.0, 2.0, 2.0)]);
    fill_bounds(&mut sim, &emitter, 1.0, false, 2);
    let pad = LEAST_BOX_PAD;
    assert_eq!(
        sim.bounds.bounds,
        box_of([-4.0 - pad, -2.0 - pad, -2.0 - pad], [2.0 + pad, 5.0 + pad, 2.0 + pad])
    );
}

/// 0x00550D80 takes no object's scale (no +0x154 call; 0x00551064-0x005510DA): the corners are A times half-size X
/// and B times half-size Y alone, and the pad the larger half-size alone.
#[test]
fn a_tangent_fill_takes_no_objects_scale() {
    let emitter = sized(1.0, 0.5);
    let mut sim = one_at(&emitter, Vec3::ZERO);
    sim.particles[0].axes.a = Vec3::Y;
    sim.particles[0].axes.b = Vec3::Z;
    let q = sprite_quads(&sim, &emitter, 2.0, 1.0, true)[0];
    assert_eq!(q.corners[2].at, Vec3::new(0.0, 1.0, 0.5));
    fill_bounds(&mut sim, &emitter, 2.0, true, 1);
    assert_eq!(sim.bounds.bounds, box_of([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]));
}

/// SetParticleVertexTangent 0x005506B0 (0x00550759-0x00550777): the TANGENT is the particle's axis A (+0x40) as
/// 0x00550D80 hands it, as stored: not made unit, not scaled by the half-size the corners take.
/// SetParticleVertexTangent 0x005506B0 (0x00550734-0x00550756): the BINORMAL is the particle's axis B (+0x50) as
/// 0x00550D80 hands it, as stored: not made unit, not scaled by the half-size, not squared to the tangent.
#[test]
fn a_tangent_quad_carries_axes_a_and_b_as_its_tangent_and_binormal() {
    // One particle at the origin, its half-sizes 3 and 4, its axes neither unit nor square to each other.
    let emitter = sized(3.0, 4.0);
    let mut sim = one_at(&emitter, Vec3::ZERO);
    sim.particles[0].axes.a = Vec3::new(0.0, 2.0, 0.0);
    sim.particles[0].axes.b = Vec3::new(1.0, 0.0, 3.0);
    let q = sprite_quads(&sim, &emitter, 2.0, 1.0, true)[0];
    assert_eq!(q.across, Vec3::new(0.0, 2.0, 0.0));
    assert_eq!(q.along, Vec3::new(1.0, 0.0, 3.0));
}

/// SetParticleVertexTangent 0x005506B0 (0x005506B5-0x0055070C): each vertex's place and TEXCOORD0 are the corner's
/// own as the fill made them, whatever the axes the vertex also carries: the places are A and B times the
/// half-sizes about the particle, the stored normal moving none.
#[test]
fn a_tangent_quads_places_and_texcoords_are_its_corners_own() {
    let emitter = sized(3.0, 4.0);
    let mut sim = one_at(&emitter, Vec3::new(1.0, 1.0, 1.0));
    sim.particles[0].axes.normal = Vec3::new(9.0, 9.0, 9.0);
    sim.particles[0].frame = 2.0;
    let q = sprite_quads(&sim, &emitter, 1.0, 1.0, true)[0];
    let want = [
        (Vec3::new(-2.0, -3.0, 1.0), [0.0, 0.0, 2.0, 1.0]),
        (Vec3::new(4.0, -3.0, 1.0), [0.0, 1.0, 2.0, 1.0]),
        (Vec3::new(4.0, 5.0, 1.0), [1.0, 1.0, 2.0, 1.0]),
        (Vec3::new(-2.0, 5.0, 1.0), [1.0, 0.0, 2.0, 1.0]),
    ];
    for (corner, (at, texcoord)) in q.corners.iter().zip(want) {
        assert_eq!((corner.at, corner.texcoord), (at, texcoord));
    }
}

/// SetParticleVertexTangent 0x005506B0 (0x005506F4): each vertex's colour is the one the fill hands all four calls
/// (EDI at 0x0055115C, 0x005511A9, 0x005511F7, 0x00551248).
#[test]
fn a_tangent_quads_four_vertices_carry_the_one_colour() {
    let mut emitter = sized(1.0, 1.0);
    emitter.age_map[0].colour = [0.25, 0.5, 0.75, 1.0];
    let sim = one_at(&emitter, Vec3::ZERO);
    let q = sprite_quads(&sim, &emitter, 1.0, 1.0, true)[0];
    assert_eq!(q.corners.map(|c| c.colour), [[0.25, 0.5, 0.75, 1.0]; 4]);
}

/// 0x00550D80 hands each vertex the particle's normal (+0x60) as its NORMAL, as stored (SetParticleVertexTangent
/// 0x005506B0, 0x0055070F-0x00550731): not made unit, not A x B, and a zero one stays zero.
#[test]
fn a_tangent_quad_carries_the_particles_stored_normal() {
    let emitter = sized(1.0, 1.0);
    let mut sim = one_at(&emitter, Vec3::ZERO);
    sim.particles[0].axes.a = Vec3::X;
    sim.particles[0].axes.b = Vec3::Y;
    sim.particles[0].axes.normal = Vec3::new(0.0, 0.0, -5.0);
    let q = sprite_quads(&sim, &emitter, 1.0, 1.0, true)[0];
    assert_eq!(q.normal, Some(Vec3::new(0.0, 0.0, -5.0)));
    sim.particles[0].axes.normal = Vec3::ZERO;
    let q = sprite_quads(&sim, &emitter, 1.0, 1.0, true)[0];
    assert_eq!(q.normal, Some(Vec3::ZERO));
}

/// 0x00550D80's box: the splats' box grown by each granted place (`MAXPS`, `MINPS` at 0x005512B6, 0x005512D6),
/// padded by the larger half-size from 0.05 (0x0055126C-0x0055129A): A only when B is under it, taken unless under
/// the pad, so a NaN B becomes the pad.
#[test]
fn a_tangent_fill_grows_the_splats_box_and_pads_it_by_the_larger_half_size() {
    let emitter = sized(0.5, 2.0);
    let mut sim = holding(&emitter, &[Vec3::new(1.0, 5.0, 0.0), Vec3::new(-4.0, 0.0, 0.0)]);
    sim.bounds
        .splat_spawned([Vec3::new(-2.0, -2.0, -2.0), Vec3::new(2.0, 2.0, 2.0)]);
    fill_bounds(&mut sim, &emitter, 3.0, true, 2);
    assert_eq!(sim.bounds.bounds, box_of([-6.0, -4.0, -4.0], [4.0, 7.0, 4.0]));

    let emitter = sized(0.01, 0.01);
    let mut sim = holding(&emitter, &[Vec3::ZERO]);
    fill_bounds(&mut sim, &emitter, 1.0, true, 1);
    let pad = LEAST_BOX_PAD;
    assert_eq!(sim.bounds.bounds, box_of([-pad, -pad, -pad], [pad, pad, pad]));

    let emitter = sized(f32::NAN, 0.5);
    let mut sim = holding(&emitter, &[Vec3::ZERO]);
    fill_bounds(&mut sim, &emitter, 1.0, true, 1);
    assert_eq!(sim.bounds.bounds, box_of([-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]));
    let emitter = sized(0.5, f32::NAN);
    let mut sim = holding(&emitter, &[Vec3::ZERO]);
    fill_bounds(&mut sim, &emitter, 1.0, true, 1);
    assert!(sim.bounds.bounds.min.is_nan() && sim.bounds.bounds.max.is_nan());
}

/// A fill with no particles does nothing (its count is 0), and a ribbon's fill (0x005850E0) leaves no box: neither
/// boxes the emitter.
#[test]
fn no_particles_and_a_ribbon_leave_the_emitter_unboxed() {
    let emitter = sized(1.0, 1.0);
    let mut sim = holding(&emitter, &[]);
    fill_bounds(&mut sim, &emitter, 1.0, false, 0);
    assert!(!sim.bounds.boxed);
    let ribbon = Emitter {
        link_particles_together: true,
        ..sized(1.0, 1.0)
    };
    let mut sim = holding(&ribbon, &[Vec3::ZERO]);
    fill_bounds(&mut sim, &ribbon, 1.0, false, 1);
    assert!(!sim.bounds.boxed);
    assert_eq!(sim.bounds, EmitterBounds::default());
}
