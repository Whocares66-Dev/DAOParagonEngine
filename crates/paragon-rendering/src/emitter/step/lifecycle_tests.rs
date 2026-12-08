//! Tests for actor radius scaling, steady/burst spawning, ribbon initialization, target pull, and step ordering.

use super::super::blueprint::{AgeKey, Emitter};
use super::super::particle::Particle;
use super::super::physics::actor_radius_scale;
use super::super::sim::{EmitterSim, Lcg, Live, NodeFrame};
use super::super::test_frames::{after_draws, from_scale, from_translation, particle, set_actor_radius};
use super::bear::MOST_PARTICLES;
use super::test_support::{Inputs, armed, at_rest, holding, idle, mesh_particle, on_shapes};
use paragon_math::math::{Quat, Vec3};

/// FillQuadsStandardVertex 0x00551450, SetActorRadius at 0x00551908: the sphere's radius is the larger half-extent
/// with the object's scale once, though the quad's corners take it twice.
#[test]
fn fill_quads_standard_vertex_gives_the_sphere_the_larger_half_extent() {
    let emitter = Emitter {
        is_physics_emitter: true,
        age_map_scale_x_multiplier: 1.0,
        age_map_scale_y_multiplier: 1.0,
        age_map: vec![AgeKey {
            life_elapsed: 0.0,
            scale_x: 2.0,
            scale_y: 3.0,
            colour: [1.0; 4],
        }],
        ..Emitter::default()
    };
    let live = Live::of(&emitter);
    let p = Particle {
        size: 0.5,
        ..particle(0.5, 1.0)
    };
    // max(2, 3) x 0.5 x 2: the scale once, not 3 x 0.5 x 4.
    assert_eq!(set_actor_radius(&emitter.age_map, &live, &p, 2.0), 3.0);
}

/// FillQuadsTangentVertex 0x00551990, SetActorRadius at 0x00551EFE: the sphere's radius is the larger of the age
/// map's two scales with the live multipliers, the object's scale not taken (0x00551E98-0x00551EB0).
#[test]
fn fill_quads_tangent_vertex_gives_the_sphere_the_larger_scale_without_the_objects() {
    let emitter = Emitter {
        is_physics_emitter: true,
        age_map_scale_x_multiplier: 3.0,
        age_map_scale_y_multiplier: 1.0,
        age_map: vec![AgeKey {
            life_elapsed: 0.0,
            scale_x: 2.0,
            scale_y: 4.0,
            colour: [1.0; 4],
        }],
        ..Emitter::default()
    };
    let live = Live::of(&emitter);
    let p = particle(0.5, 1.0);
    // max(2 x 3, 4 x 1), the object's scale of 5 not taken.
    assert_eq!(actor_radius_scale(true, 5.0), 1.0);
    assert_eq!(
        set_actor_radius(&emitter.age_map, &live, &p, actor_radius_scale(true, 5.0)),
        6.0
    );
    // The standard fill's takes it once (0x00551908).
    assert_eq!(actor_radius_scale(false, 5.0), 5.0);
}

/// The births of a step (0x0053EC80), by the second with no range, run on over ten steps: once any is borne the
/// carry is cleared whole, so 7 a second at a 0.1 s step bears one every two steps.
#[test]
fn a_steady_emitter_drops_its_remainder() {
    // 7 a second at a 0.1 s step: one every two steps (0.2 s carries 1.4, the 0.4 dropped).
    let emitter = Emitter {
        birth_rate: 7.0,
        life: 1.0,
        ..Emitter::default()
    };
    let mut sim = EmitterSim::bare(&emitter);
    let mut random = Lcg::default();
    let mut born = Vec::new();
    for _ in 0..10 {
        at_rest(0.1).run(&mut sim, &emitter, &mut random);
        born.push(sim.particles.len());
    }
    assert_eq!(born, [0, 1, 1, 2, 2, 3, 3, 4, 4, 5]);
}

/// The births of a step (0x0053EC80): a burst armed bears its rate and is disarmed, so a second step bears nothing.
#[test]
fn a_burst_fires_once_when_armed() {
    let emitter = Emitter {
        kind: 1,
        birth_rate: 3.0,
        life: 1.5,
        ..Emitter::default()
    };
    let mut sim = armed(&emitter, Vec::new());
    let mut random = Lcg::default();
    at_rest(0.05).run(&mut sim, &emitter, &mut random);
    at_rest(0.05).run(&mut sim, &emitter, &mut random);
    assert_eq!(sim.particles.len(), 3);
    assert!(!sim.armed);
}

/// The fall of gravity (0x005AC7D1-0x005AC81E's rule, [`Particle::advance`]) over eleven steps of a burst: the
/// place falls by 0.5 x 9.8 x t^2, and the velocity never takes it.
#[test]
fn gravity_moves_the_place_not_the_velocity() {
    let emitter = Emitter {
        kind: 1,
        birth_rate: 1.0,
        life: 10.0,
        gravity_multiplier: 1.0,
        ..Emitter::default()
    };
    let mut sim = armed(&emitter, Vec::new());
    let mut random = Lcg::default();
    at_rest(0.1).run(&mut sim, &emitter, &mut random);
    for _ in 0..10 {
        at_rest(0.1).run(&mut sim, &emitter, &mut random);
    }
    let p = sim.particles[0];
    // One second fallen: 0.5 * 9.8 * 1^2.
    assert!((p.position.z + 4.9).abs() < 1e-3, "{}", p.position.z);
    assert_eq!(p.velocity, Vec3::ZERO);
}

fn linked(random_start: bool) -> Emitter {
    Emitter {
        link_particles_together: true,
        flipbook_random_start_frame: random_start,
        life: 100.0,
        ..Emitter::default()
    }
}

/// ObjectNodeEmitterSpriteLinked 0x00586090, 0x00586109: a new ribbon's UV counter (+0x528) is -1, so its first
/// joint takes UV row 0 (the counter moves on before the birth).
#[test]
fn object_node_emitter_sprite_linked_starts_its_uv_counter_at_minus_one() {
    let emitter = linked(false);
    let mut sim = EmitterSim::bare(&emitter);
    idle(0.1).run(&mut sim, &emitter, &mut Lcg::default());
    assert_eq!(sim.ribbon.unwrap().uv_count, -1);

    let emitter = Emitter {
        birth_rate_per_meter: true,
        birth_rate: 1.0,
        uv_distribution_size: 4,
        ..linked(false)
    };
    let mut sim = EmitterSim::bare(&emitter);
    let to: NodeFrame = from_translation(Vec3::new(1.0, 0.0, 0.0));
    // The carrier moves with the node, as the step's own frames do.
    Inputs {
        to,
        carrier_to: to.pose(),
        ..at_rest(0.1)
    }
    .run(&mut sim, &emitter, &mut Lcg::default());
    assert_eq!(sim.particles.len(), 1);
    assert_eq!(sim.ribbon.unwrap().uv_count, 0);
}

/// ObjectNodeEmitterSpriteLinked 0x00586090, 0x0058612B and 0x00586161: with the blueprint's random start frame
/// (+0x203) clear, the ribbon's frame (+0x52C) is 0 and nothing is drawn.
#[test]
fn object_node_emitter_sprite_linked_starts_at_frame_zero_without_a_random_start() {
    let emitter = linked(false);
    let mut sim = EmitterSim::bare(&emitter);
    let mut random = Lcg::default();
    idle(0.1).run(&mut sim, &emitter, &mut random);
    assert_eq!(sim.ribbon.unwrap().frame, 0.0);
    assert_eq!(random.0, Lcg::default().0);
}

/// ObjectNodeEmitterSpriteLinked 0x00586090, 0x00586134-0x0058616B: with a random start frame the ribbon's frame is
/// one draw, s = s x 0x343FD + 0x269EC3, (s >> 16) & 0x7FFF, times 1 / 32767 (the double at 0x00AF7EB0).
#[test]
fn object_node_emitter_sprite_linked_draws_its_start_frame_over_32767() {
    let emitter = linked(true);
    let mut sim = EmitterSim::bare(&emitter);
    let mut random = Lcg(7);
    idle(0.1).run(&mut sim, &emitter, &mut random);
    let s = 7u32.wrapping_mul(0x343FD).wrapping_add(0x269EC3);
    assert_eq!(random.0, s);
    let drawn = ((s >> 16) & 0x7FFF) as f32 / 32767.0;
    assert_eq!(sim.ribbon.unwrap().frame, drawn);
    assert!((0.0..=1.0).contains(&drawn));
}

/// ObjectNodeEmitterSpriteLinked 0x00586090: the start frame is drawn once, when the ribbon is made; later steps
/// draw none for it and keep it (with no flipbook type the frame does not move).
#[test]
fn object_node_emitter_sprite_linked_draws_its_start_frame_once() {
    let emitter = linked(true);
    let mut sim = EmitterSim::bare(&emitter);
    let mut random = Lcg(7);
    idle(0.1).run(&mut sim, &emitter, &mut random);
    let frame = sim.ribbon.unwrap().frame;
    let after_one = random.0;
    idle(0.1).run(&mut sim, &emitter, &mut random);
    idle(0.1).run(&mut sim, &emitter, &mut random);
    assert_eq!(sim.ribbon.unwrap().frame, frame);
    assert_eq!(random.0, after_one);
}

/// `UpdateParticles` 0x00584C20 has no flipbook step: a ribbon's frame (+0x52C) is moved by its fill (0x005853F8)
/// alone, so a step, with a flipbook type, leaves it.
#[test]
fn a_ribbons_step_leaves_its_frame_to_the_fill() {
    let emitter = Emitter {
        flipbook_type: 1,
        flipbook_frames_per_second: 8.0,
        flipbook_rows: 2,
        flipbook_columns: 2,
        ..linked(false)
    };
    let mut sim = EmitterSim::bare(&emitter);
    let mut random = Lcg::default();
    idle(0.1).run(&mut sim, &emitter, &mut random);
    idle(0.1).run(&mut sim, &emitter, &mut random);
    assert_eq!(sim.ribbon.unwrap().frame, 0.0);
}

/// ObjectNodeEmitterSpriteLinked 0x00586090, 0x005860F5 and 0x005860FF: a new ribbon's ring is empty (head and
/// count 0): it holds no joints until it births.
#[test]
fn object_node_emitter_sprite_linked_starts_with_no_joints() {
    let emitter = linked(true);
    let mut sim = EmitterSim::bare(&emitter);
    idle(0.1).run(&mut sim, &emitter, &mut Lcg::default());
    assert!(sim.ribbon.is_some());
    assert!(sim.particles.is_empty());
}

#[test]
fn a_target_pulls_with_a_falloff_and_a_hit_kills() {
    let emitter = Emitter {
        life: 10.0,
        target_attraction: 2.0,
        target_radius: 4.0,
        kill_particle_when_target_hit: true,
        ..Emitter::default()
    };
    let at = |x: f32, vx: f32| mesh_particle(Vec3::new(x, 0.0, 0.0), Vec3::new(vx, 0.0, 0.0), 0.0);
    // 2 m from the target: pulled at 2 x (1 - 2/4) = 1 m/s; 5 m off: out of reach; 0.05 m off and moving
    // at 1 m/s toward it: a hit within the step.
    let mut sim = holding(&emitter, vec![at(2.0, 0.0), at(5.0, 0.0), at(0.05, -1.0)]);
    Inputs {
        target: Some(Vec3::ZERO),
        ..at_rest(0.1)
    }
    .run(&mut sim, &emitter, &mut Lcg::default());
    let xs: Vec<f32> = sim.particles.iter().map(|p| p.position.x).collect();
    assert!((xs[0] - 1.9).abs() < 1e-4, "{xs:?}");
    assert!((xs[1] - 5.0).abs() < 1e-4, "{xs:?}");
    assert!(sim.particles[2].age < 0.0, "the hit one is aged -1");
}

/// Update 0x00552CF0, 0x00552E02-0x00552E3B: an update is one step of the delta it is given, which ages each
/// particle by that delta once.
#[test]
fn an_update_is_one_step_of_its_delta() {
    let emitter = Emitter {
        life: 100.0,
        ..Emitter::default()
    };
    let mut sim = holding(&emitter, vec![particle(0.5, 0.01)]);
    at_rest(0.25).run(&mut sim, &emitter, &mut Lcg::default());
    assert_eq!(sim.particles[0].age, 0.75);
}

/// Update 0x00552CF0: the particles' update (slot 0xA0, 0x005530DA) comes before the step's births, so one born in
/// a step has not aged in it.
#[test]
fn the_particles_age_before_the_steps_births() {
    let emitter = Emitter {
        birth_rate: 10.0,
        life: 100.0,
        ..Emitter::default()
    };
    let mut sim = holding(&emitter, vec![particle(0.0, 0.01)]);
    at_rest(0.1).run(&mut sim, &emitter, &mut Lcg::default());
    assert_eq!(sim.particles.len(), 2);
    assert!((sim.particles[0].age - 0.1).abs() < 1e-6);
    assert_eq!(sim.particles[1].age, 0.0);
}

/// Update 0x00552CF0, 0x005530EF-0x005530F1: with the emit bit clear the particles still update, but there is no
/// spawn count and no birth, and the carry restarts.
#[test]
fn a_cleared_emit_bit_ages_the_particles_and_births_none() {
    let emitter = Emitter {
        birth_rate: 10.0,
        life: 100.0,
        ..Emitter::default()
    };
    let mut sim = holding(&emitter, vec![particle(0.0, 0.01)]);
    // A spawn count taken would add the step to this carry and drop it at the birth.
    sim.carry = 0.05;
    let mut random = Lcg::default();
    idle(0.1).run(&mut sim, &emitter, &mut random);
    assert_eq!(sim.particles.len(), 1);
    assert!((sim.particles[0].age - 0.1).abs() < 1e-6);
    assert_eq!(sim.carry, 0.0, "the carry restarts (0x0055348D)");
    assert_eq!(random.0, Lcg::default().0);
}

/// Update 0x00552CF0, 0x00553358-0x005533C6: a linked emitter born by the metre lays birth i of n at the move times
/// (i + 1) / n, the last on its place.
#[test]
fn a_linked_emitter_by_the_metre_lays_its_joints_evenly_ending_on_its_place() {
    let emitter = Emitter {
        link_particles_together: true,
        birth_rate_per_meter: true,
        birth_rate: 1.0,
        life: 100.0,
        ..Emitter::default()
    };
    let mut sim = EmitterSim::bare(&emitter);
    let to: NodeFrame = from_translation(Vec3::new(4.0, 0.0, 0.0));
    // The carrier moves the 4 m with the node, as the step's own frames do.
    Inputs {
        to,
        carrier_to: to.pose(),
        ..at_rest(0.1)
    }
    .run(&mut sim, &emitter, &mut Lcg::default());
    let xs: Vec<f32> = sim.particles.iter().map(|p| p.position.x).collect();
    assert_eq!(xs, [1.0, 2.0, 3.0, 4.0]);
}

/// Update 0x00552CF0, 0x005533DA-0x00553432: any other emitter born on its move is born at the move times a draw of
/// the shared generator over 32767 (the double at 0x00AF7EB0), the first of the step's draws here.
#[test]
fn an_emitter_is_born_at_a_draw_over_32767_of_its_move() {
    let emitter = Emitter {
        birth_rate: 10.0,
        life: 100.0,
        ..Emitter::default()
    };
    let mut sim = EmitterSim::bare(&emitter);
    let to = from_translation(Vec3::new(1000.0, 0.0, 0.0));
    Inputs { to, ..at_rest(0.1) }.run(&mut sim, &emitter, &mut Lcg::default());
    // The first draw of a state of 1: (1 * 0x343FD + 0x269EC3) >> 16 & 0x7FFF = 41.
    let mut first = Lcg::default();
    assert_eq!(first.raw(), 41);
    assert_eq!(sim.particles.len(), 1);
    assert_eq!(sim.particles[0].position.x, 1000.0 * (41.0 / 32767.0));
}

/// Update 0x00552CF0, 0x00553212-0x00553284: four births a step over shapes of volume 1 and 3 give the first a
/// carry of exactly 1, which waits (0x00553253), and the second 3 births; the next step the first's carry of 2
/// gives 2.
#[test]
fn a_shapes_carry_of_exactly_one_waits_a_step() {
    let (emitter, mut sim) = on_shapes(&[1.0, 3.0]);
    let mut random = Lcg::default();
    at_rest(0.1).run(&mut sim, &emitter, &mut random);
    assert_eq!(sim.particles.len(), 3);
    assert_eq!(sim.shares, [1.0, 0.0]);
    at_rest(0.1).run(&mut sim, &emitter, &mut random);
    assert_eq!(sim.particles.len(), 8);
    assert_eq!(sim.shares, [0.0, 0.0]);
}

/// Update 0x00552CF0, 0x00553290-0x005532EF: a birth on a bound shape is placed by the shape's sampler (here a
/// point sphere, so its centre) and takes no draw for a point of the move: the step draws only the sampler's one
/// and the birth's five (speed, life, size, spin and angle).
#[test]
fn a_birth_on_a_shape_is_placed_by_it_and_draws_no_point_of_the_move() {
    let (emitter, mut sim) = on_shapes(&[1.0]);
    let mut random = Lcg::default();
    let to = from_translation(Vec3::new(1000.0, 0.0, 0.0));
    // 4 births of volume 1 over 1: a carry of 4, all born.
    Inputs { to, ..at_rest(0.1) }.run(&mut sim, &emitter, &mut random);
    assert_eq!(sim.particles.len(), 4);
    assert!(sim.particles.iter().all(|p| p.position == Vec3::new(5.0, 5.0, 5.0)));
    assert_eq!(random.0, after_draws(Lcg::default().0, 4 * 6).0);
}

/// Update 0x00552CF0, 0x00553074-0x005530BE: an object-space world axis acceleration is turned by the object's
/// orientation (`Object::GetOrientation` 0x0054F720, `Quaternion::RotateVector` 0x004CB6D0), not by the node's
/// matrix and its scale.
#[test]
fn an_object_space_acceleration_is_turned_by_the_objects_orientation() {
    let emitter = Emitter {
        object_space_acceleration: true,
        world_axis_acceleration: [1.0, 0.0, 0.0],
        life: 100.0,
        ..Emitter::default()
    };
    let mut sim = holding(&emitter, vec![particle(0.0, 0.01)]);
    let scaled = from_scale(Vec3::new(2.0, 2.0, 2.0));
    let turned = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    Inputs {
        from: scaled,
        to: scaled,
        orientation: turned,
        ..at_rest(0.5)
    }
    .run(&mut sim, &emitter, &mut Lcg::default());
    let v = sim.particles[0].velocity;
    assert!((v - Vec3::new(0.0, 0.5, 0.0)).length() < 1e-5, "{v:?}");
}

/// Update 0x00552CF0: the place along the move is drawn (0x005533DA) before the spawn's own full test
/// (`SpawnParticle` 0x00552AF0, 0x100 at 0x00552AFE), and the loop runs the whole count (0x00553474), so a full
/// emitter's five dropped births still take one draw each.
#[test]
fn a_birth_dropped_full_has_drawn_its_place() {
    let emitter = Emitter {
        birth_rate: 10.0,
        life: 100.0,
        ..Emitter::default()
    };
    let mut sim = holding(&emitter, vec![particle(0.0, 0.01); MOST_PARTICLES]);
    let mut random = Lcg::default();
    at_rest(0.5).run(&mut sim, &emitter, &mut random);
    assert_eq!(sim.particles.len(), MOST_PARTICLES);
    assert_eq!(random.0, after_draws(Lcg::default().0, 5).0);
}
