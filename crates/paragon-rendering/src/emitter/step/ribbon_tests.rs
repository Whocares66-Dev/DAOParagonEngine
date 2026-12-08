//! Tests for movement spread, ribbon `UpdateParticles` (0x00584C20), and sprite `UpdateOrientation` (0x0057C7B0).

use super::super::blueprint::Emitter;
use super::super::orientation::{Axes, Eye, WORLD_AXES};
use super::super::particle::{Particle, apply_movement_spread};
use super::super::sim::{EmitterSim, Lcg};
use super::super::test_frames::particle;
use super::test_support::{
    Inputs, STEP, at_rest, holding, idle, mesh_particle, sprite, sprite_emitter, stepped, tags_of,
};
use paragon_math::math::Vec3;

/// Fixture: a sprite emitter of `orientation_behavior` whose spread turns every step (a delay far past any draw),
/// spreads of 90 and 45 degrees.
fn spreading(orientation_behavior: u32) -> Emitter {
    Emitter {
        orientation_behavior,
        movement_spread_x: 90.0,
        movement_spread_y: 45.0,
        inv_movement_spread_update_delay: 1000.0,
        ..sprite_emitter()
    }
}

/// Fixture: one step of `emitter` over `p`, and the velocity the spread gives about `first` then `second` on a
/// fresh stream (the step's first draws are the spread's).
fn spread_against(emitter: &Emitter, p: Particle, first: Vec3, second: Vec3) -> (Vec3, Vec3) {
    let sim = stepped(emitter, vec![p], STEP);
    let live = &sim.live;
    let expected = apply_movement_spread(
        p.velocity,
        first,
        second,
        live.movement_delay,
        live.movement_spread,
        STEP,
        &mut Lcg::default(),
    );
    (sim.particles[0].velocity, expected)
}

/// Fixture: a ribbon emitter (`ObjectNodeEmitterSpriteLinked<SpriteParticle>`: linked, no mesh, no physics).
fn ribbon_emitter() -> Emitter {
    Emitter {
        link_particles_together: true,
        ..sprite_emitter()
    }
}

/// One live sprite moving up along z, spinning `spin`, its axes the world's x, y and z.
fn spinner(spin: f32) -> Particle {
    Particle {
        spin,
        axes: WORLD_AXES,
        ..mesh_particle(Vec3::new(4.0, 2.0, 2.0), Vec3::Z, 0.0)
    }
}

/// One 0.1 s step of `emitter` (no births) over `p`: the particle after, and the stream.
fn one_step(emitter: &Emitter, p: Particle) -> (Particle, Lcg) {
    let mut sim = holding(emitter, vec![p]);
    let eye = Eye {
        at: Vec3::new(1.0, -5.0, 2.0),
        forward: Vec3::new(0.0, 1.0, 0.0),
        up: Vec3::new(0.0, 0.0, 1.0),
        right: Vec3::new(1.0, 0.0, 0.0),
    };
    let mut random = Lcg::default();
    Inputs { eye, ..at_rest(0.1) }.run(&mut sim, emitter, &mut random);
    (sim.particles[0], random)
}

/// `ApplyMovementSpread` 0x0057C340 (0x0057C3A6-0x0057C3E0): the velocity turns about the particle's stored axes
/// (+0x40, +0x50, +0x60, as its last orientation left them): for facings 0, 1 and 2 about A then B; for 3 and 4
/// about its normal then B; for any other about zero axes. The axes here are ones no facing gives, so only the
/// stored ones can match.
#[test]
fn apply_movement_spread_turns_about_the_particles_axes_by_its_facing() {
    let mut p = sprite(0.01, 0.0, 0.0);
    p.velocity = Vec3::new(0.0, 0.0, 1.0);
    let (a, b, normal) = (
        Vec3::new(0.6, 0.8, 0.0),
        Vec3::new(0.0, 0.6, 0.8),
        Vec3::new(0.8, 0.0, 0.6),
    );
    p.axes = Axes { a, b, normal };
    for facing in [0, 1, 2] {
        let (got, expected) = spread_against(&spreading(facing), p, a, b);
        assert_eq!(got, expected, "facing {facing}");
    }
    for facing in [3, 4] {
        let (got, expected) = spread_against(&spreading(facing), p, normal, b);
        assert_eq!(got, expected, "facing {facing}");
    }
    // Any other facing: zero axes, the velocity scaled by the cosines.
    let (got, expected) = spread_against(&spreading(7), p, Vec3::ZERO, Vec3::ZERO);
    assert_eq!(got, expected);
    assert!(got.length() < 1.0);
}

/// `UpdateOrientation` 0x0057C7B0 calls the spread only for a spread other than 0 (no draw, no turn otherwise), and
/// before the spin moves the angle: the axes are those of the angle the step starts with.
#[test]
fn update_orientation_spreads_only_with_a_spread_and_before_the_spin() {
    let mut p = sprite(0.01, 0.0, 0.0);
    p.velocity = Vec3::new(0.0, 0.0, 1.0);
    p.axes = WORLD_AXES;
    let still = Emitter {
        movement_spread_x: 0.0,
        movement_spread_y: 0.0,
        ..spreading(1)
    };
    let mut sim = holding(&still, vec![p]);
    let mut random = Lcg::default();
    idle(STEP).run(&mut sim, &still, &mut random);
    assert_eq!(sim.particles[0].velocity, p.velocity);
    assert_eq!(random.0, Lcg::default().0, "no draw");
    // Spinning: the turn is about the axes at the angle before this step's spin.
    p.spin = 0.25;
    let (got, expected) = spread_against(&spreading(1), p, Vec3::X, Vec3::Y);
    assert_eq!(got, expected);
}

/// `UpdateParticles` 0x00584C20 (0x00584C48-0x00584C5D): an age of 0 or more, 0 included, grows by the step.
#[test]
fn ribbon_update_particles_ages_from_zero() {
    let sim = stepped(
        &ribbon_emitter(),
        vec![sprite(0.01, 0.0, 0.0), sprite(0.01, -0.0, 0.0), sprite(0.01, 0.5, 0.0)],
        0.25,
    );
    let ages: Vec<f32> = sim.particles.iter().map(|p| p.age).collect();
    assert_eq!(ages, vec![0.25, 0.25, 0.75]);
}

/// `UpdateParticles` 0x00584C20 (0x00584C60-0x00584C68): a negative age kills the particle, and the death takes
/// every older one with it; the younger stay.
#[test]
fn ribbon_update_particles_removes_a_negative_age_and_the_older() {
    let sim = stepped(
        &ribbon_emitter(),
        vec![
            sprite(0.01, 0.0, 0.0),
            sprite(0.02, -1.0, 0.0),
            sprite(0.03, 0.0, 0.0),
            sprite(0.04, 0.0, 0.0),
        ],
        0.25,
    );
    assert_eq!(tags_of(&sim), vec![0.03, 0.04]);
}

/// `UpdateParticles` 0x00584C20 (0x00584C6A-0x00584C7B): age times inverse life at 1 or more kills; below 1, or a
/// NaN product, lives; an inverse life of -1 never ages out.
#[test]
fn ribbon_update_particles_kills_at_the_end_of_life() {
    // 0.25 + 0.25 = 0.5 aged: x 2 is exactly 1 (dies).
    let sim = stepped(
        &ribbon_emitter(),
        vec![sprite(1.0, 0.25, 0.0), sprite(2.0, 0.25, 0.0), sprite(1.5, 0.25, 0.0)],
        0.25,
    );
    assert_eq!(tags_of(&sim), vec![1.5]);
    // x 1 is 0.5, x 1.9 is 0.95, x NaN, x -1: all live.
    let sim = stepped(
        &ribbon_emitter(),
        vec![
            sprite(1.0, 0.25, 0.0),
            sprite(1.9, 0.25, 0.0),
            sprite(f32::NAN, 0.25, 0.0),
            sprite(-1.0, 0.25, 0.0),
        ],
        0.25,
    );
    assert_eq!(sim.particles.len(), 4);
}

/// `UpdateParticles` 0x00584C20 (0x00584C54, 0x00584C68, 0x00584C7B): a NaN age neither grows nor kills, every test
/// on it unordered.
#[test]
fn ribbon_update_particles_leaves_a_nan_age_alive() {
    let sim = stepped(
        &ribbon_emitter(),
        vec![sprite(0.01, f32::NAN, 0.0), sprite(0.02, 0.0, 0.0)],
        0.25,
    );
    assert_eq!(tags_of(&sim), vec![0.01, 0.02]);
    assert!(sim.particles[0].age.is_nan());
}

/// A ribbon's step (`UpdateParticles` 0x00584C20): a death takes every older joint with it, living or not, and the
/// survivor ages by the step.
#[test]
fn a_ribbons_death_takes_every_older_joint() {
    let emitter = Emitter {
        link_particles_together: true,
        life: 1.0,
        ..Emitter::default()
    };
    let joint = |age: f32, inv_life: f32| Particle {
        axes: Axes::default(),
        ..particle(age, inv_life)
    };
    // The middle one dies (0.6 of a 0.5 s life); the oldest, alive, goes with it.
    let mut sim = holding(&emitter, vec![joint(0.5, 1.0), joint(0.5, 2.0), joint(0.2, 1.0)]);
    at_rest(0.1).run(&mut sim, &emitter, &mut Lcg::default());
    assert_eq!(sim.particles.len(), 1);
    assert!((sim.particles[0].age - 0.3).abs() < 1e-6);
}

/// `UpdateParticles` 0x00584C20 (0x00584C7D-0x00584CAF): each death pops the head through the dying one, so two
/// deaths take everything up to the younger, the living between them too.
#[test]
fn ribbon_update_particles_removes_through_the_youngest_death() {
    let sim = stepped(
        &ribbon_emitter(),
        vec![
            sprite(0.01, 0.0, 0.0),
            sprite(0.02, -1.0, 0.0),
            sprite(0.03, 0.0, 0.0),
            sprite(0.04, -1.0, 0.0),
            sprite(0.05, 0.0, 0.0),
        ],
        0.25,
    );
    assert_eq!(tags_of(&sim), vec![0.05]);
}

/// `UpdateParticles` 0x00584C20 (0x00584CCA-0x00584CDA): after a death the loop goes on, the younger aged and moved
/// in the same step, once.
#[test]
fn ribbon_update_particles_ages_and_moves_the_younger_after_a_death() {
    let sim = stepped(
        &ribbon_emitter(),
        vec![sprite(0.01, -1.0, 1.0), sprite(0.02, 0.0, 1.0)],
        0.25,
    );
    assert_eq!(tags_of(&sim), vec![0.02]);
    assert_eq!(sim.particles[0].age, 0.25);
    assert!(
        (sim.particles[0].position.x - 0.25).abs() < 1e-6,
        "{}",
        sim.particles[0].position.x
    );
}

/// `UpdateParticles` 0x00584C20: a survivor is moved by `SpriteParticle::Update` 0x0057BF30 (0x00584CC5, its
/// velocity times the step) and turned by `UpdateOrientation` 0x0057C7B0 (0x00584D18, its spin into its angle).
#[test]
fn ribbon_update_particles_runs_update_then_orientation() {
    let mut p = sprite(0.01, 0.0, 2.0);
    p.spin = 1.0;
    let sim = stepped(&ribbon_emitter(), vec![p], 0.25);
    let p = sim.particles[0];
    assert!((p.position.x - 0.5).abs() < 1e-6, "{}", p.position.x);
    assert!((p.angle - 0.25 * std::f32::consts::TAU).abs() < 1e-5, "{}", p.angle);
}

/// `UpdateParticles` 0x00584C20 (0x00584CE0-0x00584D2D): the orientation pass runs oldest first, so the movement
/// spread's draws go to the particles in birth order, on one stream.
#[test]
fn ribbon_update_particles_spreads_in_birth_order() {
    let emitter = Emitter {
        link_particles_together: true,
        ..spreading(1)
    };
    let mut older = sprite(0.01, 0.0, 0.0);
    older.velocity = Vec3::new(0.0, 0.0, 1.0);
    older.axes = WORLD_AXES;
    let mut younger = older;
    younger.inv_life = 0.02;
    younger.velocity = Vec3::new(1.0, 0.0, 0.0);
    let sim = stepped(&emitter, vec![older, younger], STEP);
    let live = &sim.live;
    let mut random = Lcg::default();
    let expected: Vec<Vec3> = [older, younger]
        .iter()
        .map(|p| {
            apply_movement_spread(
                p.velocity,
                Vec3::X,
                Vec3::Y,
                live.movement_delay,
                live.movement_spread,
                STEP,
                &mut random,
            )
        })
        .collect();
    let got: Vec<Vec3> = sim.particles.iter().map(|p| p.velocity).collect();
    assert_eq!(got, expected);
}

/// `UpdateParticles` 0x00584C20: the kill test (0x00584C60) comes before `SpriteParticle::Update` (0x00584CC5), so
/// a joint Update ages to -1 on a target hit stays to the end of that step and goes at the next.
#[test]
fn ribbon_update_particles_removes_a_target_hit_at_the_next_step() {
    let emitter = Emitter {
        target_attraction: 1.0,
        target_radius: -1.0,
        kill_particle_when_target_hit: true,
        ..ribbon_emitter()
    };
    let p = Particle {
        position: Vec3::new(0.05, 0.0, 0.0),
        ..sprite(0.01, 0.0, -1.0)
    };
    let mut sim = holding(&emitter, vec![p]);
    let mut random = Lcg::default();
    for _ in 0..2 {
        assert_eq!(sim.particles.len(), 1);
        Inputs {
            target: Some(Vec3::ZERO),
            ..idle(0.1)
        }
        .run(&mut sim, &emitter, &mut random);
        if !sim.particles.is_empty() {
            assert_eq!(sim.particles[0].age, -1.0);
        }
    }
    assert!(sim.particles.is_empty());
}

/// `UpdateParticles` 0x00584C20 (0x00584C32, 0x00584CEC): with no joints nothing happens, no draw made.
#[test]
fn ribbon_update_particles_with_none_does_nothing() {
    let emitter = Emitter {
        link_particles_together: true,
        ..spreading(1)
    };
    let mut sim = EmitterSim::bare(&emitter);
    let mut random = Lcg::default();
    idle(STEP).run(&mut sim, &emitter, &mut random);
    assert!(sim.particles.is_empty());
    assert_eq!(random.0, Lcg::default().0, "no draw");
}

/// UpdateOrientation calls ApplyMovementSpread (0x0057C340) only with a spread in x or y (0x0057C7D6-0x0057C7E8):
/// with both 0, however often the delay asks, nothing is drawn; with one, its draws are.
#[test]
fn the_movement_spread_runs_only_with_a_spread_in_x_or_y() {
    let mut emitter = Emitter {
        life: 10.0,
        inv_movement_spread_update_delay: 1000.0,
        ..Emitter::default()
    };
    let (p, random) = one_step(&emitter, spinner(0.0));
    assert_eq!(random.0, Lcg::default().0, "no draw");
    assert_eq!(p.velocity, Vec3::Z);
    emitter.movement_spread_y = 30.0;
    let (p, random) = one_step(&emitter, spinner(0.0));
    assert_ne!(random.0, Lcg::default().0, "the spread draws");
    assert_ne!(p.velocity, Vec3::Z);
}

/// The spread runs first (0x0057C7F2, before the facing at 0x0057C82D): facing 3's A is minus the velocity the
/// spread has turned.
#[test]
fn the_spread_turns_the_velocity_before_facing_3_reads_it() {
    let emitter = Emitter {
        life: 10.0,
        orientation_behavior: 3,
        inv_movement_spread_update_delay: 1000.0,
        movement_spread_x: 60.0,
        movement_spread_y: 60.0,
        ..Emitter::default()
    };
    let (p, _) = one_step(&emitter, spinner(0.0));
    assert!(p.velocity.distance(Vec3::Z) > 1e-3, "turned: {:?}", p.velocity);
    let a = p.axes.a;
    assert!(
        a.distance(-p.velocity.normalized()) < 1e-5,
        "{a:?} against {:?}",
        p.velocity
    );
}

/// The spin grows by RotationalAcceleration * dt (0x0057C7FC-0x0057C80E), and the angle by 2 pi * the new spin * dt
/// (0x0057C811-0x0057C82A), for every facing, one above 4 too, whose axes are left.
#[test]
fn the_spin_takes_its_acceleration_before_the_angle_grows() {
    for facing in [0, 2, 5] {
        let emitter = Emitter {
            life: 10.0,
            orientation_behavior: facing,
            rotational_acceleration: 2.0,
            ..Emitter::default()
        };
        let (p, _) = one_step(&emitter, spinner(1.0));
        assert!((p.spin - 1.2).abs() < 1e-6, "facing {facing}: {}", p.spin);
        assert!(
            (p.angle - 1.2 * 0.1 * std::f32::consts::TAU).abs() < 1e-5,
            "facing {facing}: {}",
            p.angle
        );
        if facing == 5 {
            assert_eq!(p.axes, spinner(1.0).axes);
        }
    }
    let still = Emitter {
        life: 10.0,
        ..Emitter::default()
    };
    let (p, _) = one_step(&still, spinner(1.0));
    assert_eq!(p.spin, 1.0, "no acceleration, no change");
}

/// The step's turn is 2 pi * spin * dt about the normal set at birth (0x0057C916): facing 2's A after one step lies
/// that far round from +x.
#[test]
fn a_facing_2_sprite_turns_by_its_step_about_its_normal() {
    let emitter = Emitter {
        life: 10.0,
        orientation_behavior: 2,
        ..Emitter::default()
    };
    let (p, _) = one_step(&emitter, spinner(0.5));
    let turn = 0.5 * 0.1 * std::f32::consts::TAU;
    let a = p.axes.a;
    assert!(a.distance(Vec3::new(turn.cos(), turn.sin(), 0.0)) < 1e-5, "{a:?}");
    assert_eq!(p.axes.normal, Vec3::new(0.0, 0.0, 1.0));
}
