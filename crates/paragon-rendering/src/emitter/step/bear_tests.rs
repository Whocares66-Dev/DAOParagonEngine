//! Tests for step birth placement, bound-shape volume sharing (`BindToPhysicsShapes`), and ribbon UV counting.

use super::super::blueprint::{Attachment, Emitter};
use super::super::particle::Particle;
use super::super::sim::{EmitterSim, Lcg, WorldShape};
use super::bear::MOST_LINKED;
use super::test_support::{Inputs, LIFE, armed, at_rest, at_x, burst, idle, point_shape, sprite};
use paragon_math::math::Vec3;

/// Fixture: an armed burst of `count` born on `shapes` (the owner's own, inside, along the emitter's z), the shares
/// starting at `shares`.
fn on_bound_shapes(count: f32, shapes: Vec<WorldShape>, shares: Vec<f32>) -> (EmitterSim, Emitter) {
    let emitter = Emitter {
        attachment: Some(Attachment {
            kind: 1,
            surface: false,
            use_normal: false,
        }),
        ..burst(count)
    };
    let mut sim = armed(&emitter, Vec::new());
    sim.shapes = shapes;
    sim.shares = shares;
    (sim, emitter)
}

/// Fixture: one emitting step of a burst of 2 at speed 1, bound to a unit sphere at x 10 with the record's surface
/// and use-normal bytes `surface` and `use_normal`; its births.
fn born_on_a_unit_sphere(surface: bool, use_normal: bool) -> Vec<Particle> {
    let emitter = Emitter {
        attachment: Some(Attachment {
            kind: 1,
            surface,
            use_normal,
        }),
        initial_speed: 1.0,
        ..burst(2.0)
    };
    let mut sim = armed(&emitter, Vec::new());
    sim.shapes = vec![WorldShape {
        radius: 1.0,
        ..point_shape(10.0, 1.0)
    }];
    sim.shares = vec![0.0];
    at_rest(0.1).run(&mut sim, &emitter, &mut Lcg::default());
    sim.particles
}

/// `Update` 0x005534C0: the particles update (slot 0xA0, 0x005538AA) before the step's births (0x005538EC on): one
/// alive at the step's start ages by it, one born in it is not aged.
#[test]
fn update_moves_the_particles_before_the_births() {
    let emitter = burst(1.0);
    let mut sim = armed(&emitter, vec![sprite(0.01, 0.5, 0.0)]);
    at_rest(0.25).run(&mut sim, &emitter, &mut Lcg::default());
    assert_eq!(sim.particles.len(), 2);
    assert_eq!(sim.particles[0].age, 0.75);
    assert_eq!(sim.particles[1].age, 0.0);
}

/// `Update` 0x005534C0 (0x005538BD-0x005538C1): with the emit bit clear the step neither counts nor spawns, so an
/// armed burst stays armed; what is alive still ages.
#[test]
fn update_with_the_emit_bit_clear_spawns_nothing_and_keeps_the_burst_armed() {
    let emitter = burst(3.0);
    let mut sim = armed(&emitter, vec![sprite(0.01, 0.5, 0.0)]);
    idle(0.25).run(&mut sim, &emitter, &mut Lcg::default());
    assert!(sim.armed);
    assert_eq!(sim.particles.len(), 1);
    assert_eq!(sim.particles[0].age, 0.75);
}

/// `Update` 0x005534C0 (0x00553BAA-0x00553C35): a birth on no shape is at previous + move * u, `u` the spawn
/// stream's next bits over 32767 (`RandomUnitFloat`'s scale), the draw after the burst's.
#[test]
fn update_places_a_birth_at_the_draw_over_32767_along_the_move() {
    let emitter = burst(1.0);
    let mut sim = armed(&emitter, Vec::new());
    let mut expected = Lcg::default();
    expected.raw();
    let bits = expected.raw();
    Inputs {
        from: at_x(1.0),
        to: at_x(4.0),
        ..at_rest(0.1)
    }
    .run(&mut sim, &emitter, &mut Lcg::default());
    let u = crate::emitter::spawn_count::random_unit_float(bits);
    assert_eq!(sim.particles[0].position.x, 1.0 + 3.0 * u);
}

/// `Update` 0x005534C0 (0x00553B28-0x00553BA8): a linked emitter born by the metre lays its n-th of count joints at
/// previous + (n * move) * (1 / count), the reciprocal a float (Vector3::DivideScalar 0x004D47E0), the last on its
/// place.
#[test]
fn update_lays_a_linked_metre_emitters_joints_evenly() {
    // 2 m at 1.75 a metre: 3 joints.
    let emitter = Emitter {
        birth_rate: 1.75,
        birth_rate_per_meter: true,
        link_particles_together: true,
        life: LIFE,
        ..Emitter::default()
    };
    let mut sim = EmitterSim::bare(&emitter);
    Inputs {
        from: at_x(1.0),
        to: at_x(3.0),
        ..at_rest(0.1)
    }
    .run(&mut sim, &emitter, &mut Lcg::default());
    let xs: Vec<f32> = sim.particles.iter().map(|p| p.position.x).collect();
    let reciprocal = 1.0 / 3.0_f32;
    assert_eq!(
        xs,
        vec![1.0 + 2.0 * reciprocal, 1.0 + 4.0 * reciprocal, 1.0 + 6.0 * reciprocal]
    );
    assert_eq!(xs[2], 3.0);
}

/// `Update` 0x005534C0 (0x005539E2-0x00553A17): each shape's share gains count * (its volume / the total).
#[test]
fn update_splits_the_count_over_the_shapes_by_volume() {
    let (mut sim, emitter) = on_bound_shapes(8.0, vec![point_shape(0.0, 1.0), point_shape(10.0, 3.0)], vec![0.0, 0.0]);
    at_rest(0.1).run(&mut sim, &emitter, &mut Lcg::default());
    let near = sim.particles.iter().filter(|p| p.position.x == 0.0).count();
    let far = sim.particles.iter().filter(|p| p.position.x == 10.0).count();
    assert_eq!((near, far), (2, 6));
}

/// `Update` 0x005534C0 (0x00553A1A-0x00553A23): a share gives births only past 1; one of exactly 1 waits, kept, and
/// gives at the next step.
#[test]
fn update_holds_a_share_of_exactly_one() {
    let (mut sim, emitter) = on_bound_shapes(2.0, vec![point_shape(0.0, 1.0), point_shape(10.0, 1.0)], vec![0.0, 0.0]);
    let mut random = Lcg::default();
    at_rest(0.1).run(&mut sim, &emitter, &mut random);
    assert!(sim.particles.is_empty());
    assert_eq!(sim.shares, vec![1.0, 1.0]);
    sim.armed = true;
    at_rest(0.1).run(&mut sim, &emitter, &mut random);
    assert_eq!(sim.particles.len(), 4);
    assert_eq!(sim.shares, vec![0.0, 0.0]);
}

/// `Update` 0x005534C0 (0x00553A29-0x00553A51): a share past 1 gives its truncated whole, which it loses.
#[test]
fn update_spawns_a_shares_whole_and_keeps_the_rest() {
    let (mut sim, emitter) = on_bound_shapes(3.0, vec![point_shape(0.0, 1.0)], vec![0.5]);
    at_rest(0.1).run(&mut sim, &emitter, &mut Lcg::default());
    assert_eq!(sim.particles.len(), 3);
    assert_eq!(sim.shares, vec![0.5]);
}

/// `Update` 0x005534C0 (0x00553A60-0x00553A99): a birth on a shape is placed by the shape, not along the move.
#[test]
fn update_places_a_shape_birth_on_the_shape() {
    let (mut sim, emitter) = on_bound_shapes(2.0, vec![point_shape(10.0, 1.0)], vec![0.0]);
    Inputs {
        to: at_x(5.0),
        ..at_rest(0.1)
    }
    .run(&mut sim, &emitter, &mut Lcg::default());
    assert_eq!(sim.particles.len(), 2);
    assert!(sim.particles.iter().all(|p| p.position.x == 10.0));
}

/// `BindToPhysicsShapes` 0x005420F0 (0x0054220A-0x0054220C): a record is bound with a carry of 0, so its first
/// step's share is that step's alone: 3 births on a lone shape give 3, nothing left over.
#[test]
fn bind_to_physics_shapes_starts_a_records_carry_at_zero() {
    let (mut sim, emitter) = on_bound_shapes(3.0, vec![point_shape(0.0, 1.0)], vec![0.0]);
    at_rest(0.1).run(&mut sim, &emitter, &mut Lcg::default());
    assert_eq!(sim.particles.len(), 3);
    assert_eq!(sim.shares, vec![0.0]);
}

/// `BindToPhysicsShapes` 0x005420F0 (0x00542199-0x0054219F, the `FADD` into +0x4D4): a later binding appends its
/// record beside those already bound, which keep their carries, and its volume joins the total. A record of carry
/// 0.5 and a new one, each of volume 1 of 2, under 3 births: 3 * 1/2 + 0.5 = 2 births on the first, 1.5 on the new
/// one, 1 born.
#[test]
fn bind_to_physics_shapes_appends_beside_the_bound_records() {
    let (mut sim, emitter) = on_bound_shapes(3.0, vec![point_shape(0.0, 1.0)], vec![0.5]);
    sim.shapes.push(point_shape(10.0, 1.0));
    sim.shares.push(0.0);
    at_rest(0.1).run(&mut sim, &emitter, &mut Lcg::default());
    let near = sim.particles.iter().filter(|p| p.position.x == 0.0).count();
    let far = sim.particles.iter().filter(|p| p.position.x == 10.0).count();
    assert_eq!((near, far), (2, 1));
    assert_eq!(sim.shares, vec![0.0, 0.5]);
}

/// `BindToPhysicsShapes` 0x005420F0 (0x00542243, 0x0054227B): the record keeps the caller's surface byte (+8) and
/// use-normal byte (+9). With the surface byte a birth lies on the sphere's surface; with the use-normal byte it
/// flies along the shape's normal there, without it along the node's z.
#[test]
fn bind_to_physics_shapes_keeps_the_surface_and_normal_bytes() {
    let centre = Vec3::new(10.0, 0.0, 0.0);
    let along_normal = born_on_a_unit_sphere(true, true);
    assert_eq!(along_normal.len(), 2);
    for p in &along_normal {
        let out = p.position - centre;
        assert!((out.length() - 1.0).abs() < 1e-4, "{:?}", p.position);
        assert!((p.velocity - out).length() < 1e-4, "{:?} {:?}", p.velocity, out);
    }
    let along_z = born_on_a_unit_sphere(true, false);
    assert_eq!(along_z.len(), 2);
    for p in &along_z {
        assert!(((p.position - centre).length() - 1.0).abs() < 1e-4, "{:?}", p.position);
        assert!((p.velocity - Vec3::Z).length() < 1e-4, "{:?}", p.velocity);
    }
}

/// `Update` 0x005534C0: a ribbon's UV counter moves on for every spawn of the count, the dropped ones too (its full
/// test comes after it).
#[test]
fn update_moves_a_ribbons_uv_counter_for_every_spawn() {
    let emitter = Emitter {
        link_particles_together: true,
        uv_distribution_size: 7,
        ..burst(10.0)
    };
    let uv_after = |held: usize| {
        let mut sim = armed(&emitter, vec![sprite(0.01, 0.0, 0.0); held]);
        at_rest(0.1).run(&mut sim, &emitter, &mut Lcg::default());
        (sim.particles.len(), sim.ribbon.as_ref().map(|r| r.uv_count))
    };
    // From -1, ten spawns: 9 mod 7.
    assert_eq!(uv_after(0), (10, Some(2)));
    assert_eq!(uv_after(MOST_LINKED - 5), (MOST_LINKED, Some(2)));
    assert_eq!(uv_after(MOST_LINKED), (MOST_LINKED, Some(2)));
}

/// An unbounded (negative) burst on bound shapes still updates every shape's share and advances the ribbon's UV
/// counter by the full sum of all shapes' whole births even after the emitter fills mid-walk.
#[test]
fn unbounded_bound_shape_burst_updates_all_shares_and_ribbon_uv_count() {
    let emitter = Emitter {
        link_particles_together: true,
        uv_distribution_size: 7,
        attachment: Some(Attachment {
            kind: 1,
            surface: false,
            use_normal: false,
        }),
        ..burst(-1.0)
    };
    let mut sim = armed(&emitter, Vec::new());
    sim.shapes = vec![point_shape(0.0, 1.0), point_shape(10.0, 3.0)];
    sim.shares = vec![0.0, 0.0];
    at_rest(0.1).run(&mut sim, &emitter, &mut Lcg::default());
    assert_eq!(sim.particles.len(), MOST_LINKED);
    // Compute the exact expected shares and total births for count = (-1i32) as u32.
    let count = (-1_i32) as u32;
    let (c0, w0) = crate::emitter::spawn_count::shape_share(0.0, count, 1.0, 4.0);
    let (c1, w1) = crate::emitter::spawn_count::shape_share(0.0, count, 3.0, 4.0);
    let total = u64::from(w0) + u64::from(w1);
    let expected_uv = (-1 + (total % 7) as i64).rem_euclid(7);
    assert_eq!(sim.shares, vec![c0, c1]);
    assert_eq!(sim.ribbon.map(|r| r.uv_count), Some(expected_uv));
}
