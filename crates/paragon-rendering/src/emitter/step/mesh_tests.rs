//! Tests for mesh emitter stepping (`ObjectNodeEmitterMesh<MeshParticle>::Update`, `MeshParticle::InitRoll`).

use super::super::blueprint::Emitter;
use super::super::particle::Particle;
use super::super::sim::{EmitterSim, Lcg, NodeFrame};
use super::super::test_frames::{from_rotation_z, from_translation, particle};
use super::test_support::{Inputs, LIFE, STEP, armed, at_rest, holding, on_shapes};
use paragon_math::math::Vec3;

/// A mesh emitter (a mesh particle model, not physics) living long.
fn mesh(emitter: Emitter) -> Emitter {
    Emitter {
        mesh_particle_model: "chunk.mmh".to_owned(),
        life: 100.0,
        ..emitter
    }
}

/// One burst particle of an emitter turned by `now`, and the stream after its birth.
fn born_once(roll_axis: [f32; 3], model: &str, now: NodeFrame) -> (Particle, u32) {
    let emitter = Emitter {
        kind: 1,
        birth_rate: 1.0,
        life: LIFE,
        mesh_particle_model: model.to_string(),
        mesh_roll_axis: roll_axis,
        ..Emitter::default()
    };
    let mut sim = armed(&emitter, Vec::new());
    let mut random = Lcg::default();
    Inputs {
        from: now,
        to: now,
        ..at_rest(STEP)
    }
    .run(&mut sim, &emitter, &mut random);
    (sim.particles[0], random.0)
}

/// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x00584344-0x00584355: an age of 0 or more takes the
/// step; a negative age does not, and dies (0x0058435B).
#[test]
fn object_node_emitter_mesh_update_ages_only_an_age_of_zero_or_more() {
    let emitter = mesh(Emitter::default());
    let mut sim = holding(&emitter, vec![particle(0.0, 0.01), particle(-1.0, 0.01)]);
    at_rest(0.25).run(&mut sim, &emitter, &mut Lcg::default());
    assert_eq!(sim.particles.len(), 1);
    assert_eq!(sim.particles[0].age, 0.25);
}

/// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x00584358-0x005843D1: a particle dies at age times
/// inverse life of 1 or more; the last takes its slot and, the index stepped back (0x005843C9), is updated in the
/// same pass.
#[test]
fn object_node_emitter_mesh_update_kills_by_swapping_in_the_last() {
    let emitter = mesh(Emitter::default());
    let kept = Particle {
        size: 2.0,
        ..particle(0.2, 0.01)
    };
    let mut sim = holding(&emitter, vec![particle(0.95, 1.0), particle(0.1, 0.01), kept]);
    at_rest(0.1).run(&mut sim, &emitter, &mut Lcg::default());
    assert_eq!(sim.particles.len(), 2);
    assert_eq!(sim.particles[0].size, 2.0);
    assert!((sim.particles[0].age - 0.3).abs() < 1e-6);
    assert!((sim.particles[1].age - 0.2).abs() < 1e-6);
}

/// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80: the update never writes +0x3D0, which
/// `MeshParticle::Update` reads as its world axis acceleration (params +0xA0, 0x005843DB), so it stays the
/// constructor's 0 (0x0053E2C0): a mesh particle gains no velocity from the blueprint's, object space or not; a
/// sprite's does.
#[test]
fn object_node_emitter_mesh_update_takes_no_world_axis_acceleration() {
    for object_space in [false, true] {
        let sprite = Emitter {
            world_axis_acceleration: [1.0, 0.0, 0.0],
            object_space_acceleration: object_space,
            life: 100.0,
            ..Emitter::default()
        };
        let meshed = mesh(sprite.clone());
        let mut sim = holding(&meshed, vec![particle(0.0, 0.01)]);
        at_rest(0.5).run(&mut sim, &meshed, &mut Lcg::default());
        assert_eq!(sim.particles[0].velocity, Vec3::ZERO);
        let mut sim = holding(&sprite, vec![particle(0.0, 0.01)]);
        at_rest(0.5).run(&mut sim, &sprite, &mut Lcg::default());
        assert!((sim.particles[0].velocity.x - 0.5).abs() < 1e-6);
    }
}

/// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x005842D6-0x00584317 and 0x0058440F: a mesh particle's
/// frame moves by fps * step / (rows * columns) only with a flipbook type (+0x200); with none it stays.
#[test]
fn object_node_emitter_mesh_update_moves_the_frame_only_with_a_flipbook_type() {
    let framed = |flipbook_type: u32| {
        let emitter = mesh(Emitter {
            flipbook_type,
            flipbook_frames_per_second: 8.0,
            flipbook_rows: 2,
            flipbook_columns: 2,
            ..Emitter::default()
        });
        let mut sim = holding(&emitter, vec![particle(0.0, 0.01)]);
        at_rest(0.5).run(&mut sim, &emitter, &mut Lcg::default());
        sim.particles[0].frame
    };
    assert_eq!(framed(0), 0.0);
    assert_eq!(framed(1), 1.0);
}

/// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80: the particle loop (0x00584330-0x00584420) runs before
/// the spawn count (0x00584451), so one born in the step has not aged in it.
#[test]
fn object_node_emitter_mesh_update_ages_before_it_births() {
    let emitter = mesh(Emitter {
        birth_rate: 10.0,
        ..Emitter::default()
    });
    let mut sim = holding(&emitter, vec![particle(0.0, 0.01)]);
    at_rest(0.1).run(&mut sim, &emitter, &mut Lcg::default());
    assert_eq!(sim.particles.len(), 2);
    assert!((sim.particles[0].age - 0.1).abs() < 1e-6);
    assert_eq!(sim.particles[1].age, 0.0);
}

/// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x00584610-0x005846A8: unbound, each birth is at
/// previous + draw / 32767 * (current - previous), the draw the step's first (the double at 0x00AF7EB0).
#[test]
fn object_node_emitter_mesh_update_births_at_a_draw_of_the_move() {
    let emitter = mesh(Emitter {
        birth_rate: 10.0,
        ..Emitter::default()
    });
    let mut sim = EmitterSim::bare(&emitter);
    let from = from_translation(Vec3::new(10.0, 0.0, 0.0));
    let to = from_translation(Vec3::new(1010.0, 0.0, 0.0));
    Inputs {
        from,
        to,
        ..at_rest(0.1)
    }
    .run(&mut sim, &emitter, &mut Lcg::default());
    // The first draw of a state of 0: 38.
    assert_eq!(sim.particles.len(), 1);
    assert_eq!(sim.particles[0].position.x, 10.0 + 1000.0 * (38.0 / 32767.0));
}

/// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x0058451C-0x0058457A: bound, each shape's share takes
/// count * volume / total and births only above 1 (`FLD1; FCOMPP` at 0x00584545), so a share of exactly 1 waits.
#[test]
fn object_node_emitter_mesh_update_shares_births_by_volume_and_waits_at_one() {
    let (emitter, mut sim) = on_shapes(&[1.0, 3.0]);
    let emitter = mesh(emitter);
    let mut random = Lcg::default();
    at_rest(0.1).run(&mut sim, &emitter, &mut random);
    assert_eq!(sim.particles.len(), 3);
    assert_eq!(sim.shares, [1.0, 0.0]);
    at_rest(0.1).run(&mut sim, &emitter, &mut random);
    assert_eq!(sim.particles.len(), 8);
    assert_eq!(sim.shares, [0.0, 0.0]);
}

/// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x00584358-0x00584373: after the step's ageing a
/// particle dies once its age times its inverse life is 1 or more; below 1 (an inverse life of -1 always is) it
/// lives.
#[test]
fn object_node_emitter_mesh_update_kills_at_the_whole_life() {
    let emitter = mesh(Emitter::default());
    let mut sim = holding(
        &emitter,
        vec![particle(0.5, 1.0), particle(0.5, -1.0), particle(0.25, 1.0)],
    );
    at_rest(0.5).run(&mut sim, &emitter, &mut Lcg::default());
    let mut lives: Vec<(f32, f32)> = sim.particles.iter().map(|p| (p.inv_life, p.age)).collect();
    lives.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(lives, [(-1.0, 1.0), (1.0, 0.75)]);
}

/// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x00584375-0x005843CC: a dead particle's slot takes the
/// array's last, which is updated there, and the count to update drops by one (0x005843CC), so the particle left
/// beyond the count is not updated.
#[test]
fn object_node_emitter_mesh_update_drops_its_count_at_a_death() {
    let emitter = mesh(Emitter::default());
    // Two to update of three: the first dies, the third (beyond the count) takes its slot.
    let mut sim = holding(
        &emitter,
        vec![particle(0.95, 1.0), particle(0.0, 0.01), particle(0.0, 0.02)],
    );
    let mut updated = 2;
    at_rest(0.1).run_over(&mut sim, &emitter, &mut Lcg::default(), Some(&mut updated));
    assert_eq!(updated, 1);
    assert_eq!(sim.particles.len(), 2);
    assert_eq!(sim.particles[0].inv_life, 0.02);
    assert!((sim.particles[0].age - 0.1).abs() < 1e-6);
    assert_eq!(sim.particles[1].inv_life, 0.01);
    assert_eq!(sim.particles[1].age, 0.0);
}

/// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x00584426-0x00584451: the spawn count takes the
/// emitter's move this step (+0x450 less +0x460): one a metre over 4 m is 4 births.
#[test]
fn object_node_emitter_mesh_update_counts_its_births_from_its_move() {
    let emitter = mesh(Emitter {
        birth_rate_per_meter: true,
        birth_rate: 1.0,
        ..Emitter::default()
    });
    let mut sim = EmitterSim::bare(&emitter);
    let to = from_translation(Vec3::new(4.0, 0.0, 0.0));
    Inputs { to, ..at_rest(0.1) }.run(&mut sim, &emitter, &mut Lcg::default());
    assert_eq!(sim.particles.len(), 4);
}

/// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x00584610-0x005846A8: with no attachment a mesh emitter
/// is born at a draw over 32767 of its move even linked and by the metre (the sprite's even spacing, 0x00553358, is
/// not in it).
#[test]
fn object_node_emitter_mesh_update_births_at_a_draw_though_linked_by_the_metre() {
    let emitter = mesh(Emitter {
        link_particles_together: true,
        birth_rate_per_meter: true,
        birth_rate: 1.0,
        ..Emitter::default()
    });
    let mut sim = EmitterSim::bare(&emitter);
    let to = from_translation(Vec3::new(1.0, 0.0, 0.0));
    Inputs { to, ..at_rest(0.1) }.run(&mut sim, &emitter, &mut Lcg::default());
    // The spawn count's signed draw, then the place's.
    let mut expected = Lcg::default();
    expected.signed_unit();
    let u = expected.unit();
    assert_eq!(sim.particles.len(), 1);
    assert_eq!(sim.particles[0].position.x, u);
}

/// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x00584583-0x005845DE: a birth on a bound shape is
/// placed by the shape's sampler (here a point sphere, so its centre), not along the emitter's move.
#[test]
fn object_node_emitter_mesh_update_places_a_bound_birth_by_its_shape() {
    let (emitter, mut sim) = on_shapes(&[1.0]);
    let emitter = mesh(emitter);
    let to = from_translation(Vec3::new(1000.0, 0.0, 0.0));
    // 4 births of volume 1 over 1: a share of 4, all born.
    Inputs { to, ..at_rest(0.1) }.run(&mut sim, &emitter, &mut Lcg::default());
    assert_eq!(sim.particles.len(), 4);
    assert!(sim.particles.iter().all(|p| p.position == Vec3::new(5.0, 5.0, 5.0)));
}

/// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x005844A3-0x005844A5: a spawn count of 0 jumps past the
/// walk of the shape records (`TEST ESI, ESI; JBE 0x005846BD`), so no share is added to and each stays as it was.
#[test]
fn object_node_emitter_mesh_update_leaves_the_shares_at_a_count_of_zero() {
    let (emitter, mut sim) = on_shapes(&[1.0, 3.0]);
    let emitter = mesh(emitter);
    sim.live.birth_rate = 0.0;
    sim.shares = vec![0.5, 0.25];
    at_rest(0.1).run(&mut sim, &emitter, &mut Lcg::default());
    assert!(sim.particles.is_empty());
    assert_eq!(sim.shares, [0.5, 0.25]);
}

/// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x0058447C: births go to the shape records only while
/// +0x4C0 is set, which the binding sets only as it adds a record (`BindToPhysicsShapes` 0x005420F0, 0x005422A0),
/// so an emitter bound to no shape is born on its move, the first at the draw of 38 over 32767.
#[test]
fn object_node_emitter_mesh_update_births_on_its_move_bound_to_no_shape() {
    let (emitter, mut sim) = on_shapes(&[]);
    let emitter = mesh(emitter);
    let to = from_translation(Vec3::new(1000.0, 0.0, 0.0));
    Inputs { to, ..at_rest(0.1) }.run(&mut sim, &emitter, &mut Lcg::default());
    assert_eq!(sim.particles.len(), 4);
    assert_eq!(sim.particles[0].position.x, 1000.0 * (38.0 / 32767.0));
}

/// `MeshParticle::InitRoll` 0x005AC9A0: a mesh particle's roll axis is the RollAxis turned by the emitter's
/// rotation (`Quaternion::RotateVector` 0x004CB6D0), not normalised; an unturned emitter leaves it as authored.
#[test]
fn init_roll_turns_the_roll_axis_by_the_emitters_rotation() {
    let (p, _) = born_once([1.0, 0.0, 0.0], "spark", Default::default());
    assert_eq!(p.axes.a, Vec3::X);
    let quarter = from_rotation_z(std::f32::consts::FRAC_PI_2);
    let (p, _) = born_once([1.0, 0.0, 0.0], "spark", quarter);
    assert!((p.axes.a - Vec3::Y).length() < 1e-5, "{:?}", p.axes.a);
    let (p, _) = born_once([2.0, 0.0, 0.0], "spark", quarter);
    assert!((p.axes.a - Vec3::new(0.0, 2.0, 0.0)).length() < 1e-5, "{:?}", p.axes.a);
}

/// `MeshParticle::InitRoll` 0x005AC9A0: turning the axis draws nothing; a mesh particle's birth takes the same
/// draws as any other's.
#[test]
fn init_roll_turning_the_axis_draws_nothing() {
    let quarter = from_rotation_z(std::f32::consts::FRAC_PI_2);
    let (_, mesh) = born_once([1.0, 0.0, 0.0], "spark", quarter);
    let (_, sprite) = born_once([1.0, 0.0, 0.0], "", quarter);
    assert_eq!(mesh, sprite);
}
