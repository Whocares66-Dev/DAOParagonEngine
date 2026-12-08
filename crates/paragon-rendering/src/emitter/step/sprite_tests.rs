//! Tests for sprite emitter capacity, ribbon ring capacity, and `ObjectNodeEmitterSprite::UpdateParticles` (0x005528E0).

use super::super::blueprint::Emitter;
use super::super::orientation::Axes;
use super::super::particle::Particle;
use super::super::sim::Lcg;
use super::super::test_frames::{after_draws, particle};
use super::bear::{MOST_LINKED, MOST_PARTICLES};
use super::test_support::{Inputs, armed, at_rest, holding, idle, sprite, sprite_emitter, stepped, tags_of};
use paragon_math::math::Vec3;

/// A sprite spawn with 256 alive does nothing (`SpawnParticle`'s full test, 0x00552AFE); below it, one is born. The
/// spawn's place is drawn before (Update 0x00552CF0: the rand at 0x005533DA, then slot 0x98 at 0x0055346D), so each
/// dropped spawn takes that one draw and no other.
#[test]
fn a_sprite_emitter_spawns_nothing_at_256() {
    let emitter = Emitter {
        kind: 1,
        birth_rate: 3.0,
        life: 10.0,
        ..Emitter::default()
    };
    let alive = Particle {
        axes: Axes::default(),
        ..particle(0.0, 0.1)
    };
    let run = |alive_count: usize| {
        let mut sim = armed(&emitter, vec![alive; alive_count]);
        let mut random = Lcg::default();
        at_rest(0.1).run(&mut sim, &emitter, &mut random);
        (sim.particles.len(), random)
    };
    let spawns = run(0).0;
    let (count, random) = run(MOST_PARTICLES);
    assert_eq!(count, MOST_PARTICLES);
    // The burst's count, then each dropped spawn's place.
    assert_eq!(random.0, after_draws(Lcg::default().0, spawns + 1).0);
    assert_eq!(run(MOST_PARTICLES - 1).0, MOST_PARTICLES);
}

/// A ribbon's burst of three on `alive` joints, its UV distribution `uv`: the joints after, its UV counter, the
/// stream.
fn ribbon_burst(alive: usize, uv: u32) -> (usize, i64, Lcg) {
    let emitter = Emitter {
        kind: 1,
        birth_rate: 3.0,
        life: 10.0,
        link_particles_together: true,
        uv_distribution_size: uv,
        ..Emitter::default()
    };
    let joint = Particle {
        axes: Axes::default(),
        ..particle(0.0, 0.1)
    };
    let mut sim = armed(&emitter, vec![joint; alive]);
    let mut random = Lcg::default();
    at_rest(0.1).run(&mut sim, &emitter, &mut random);
    (
        sim.particles.len(),
        sim.ribbon.as_ref().map_or(-2, |r| r.uv_count),
        random,
    )
}

/// The ring of 256 (`NextRingIndex` 0x00584920): the next tail at the head drops the spawn (0x00584AC9), so 255
/// joints at most, and a dropped spawn draws only its place, which Update draws before the spawn (0x005533DA, slot
/// 0x98 at 0x0055346D).
#[test]
fn a_full_ribbon_ring_drops_the_spawn_and_draws_only_its_place() {
    let spawns = ribbon_burst(0, 0).0;
    let (count, _, random) = ribbon_burst(MOST_LINKED, 0);
    assert_eq!(count, MOST_LINKED);
    assert_eq!(random.0, after_draws(Lcg::default().0, spawns + 1).0);
    assert_eq!(
        ribbon_burst(MOST_LINKED - 1, 0).0,
        MOST_LINKED,
        "one more fits, the rest are dropped"
    );
}

/// The UV counter steps modulo UVDistributionSize before the full test (0x00584AA6-0x00584AC3): a dropped spawn
/// counts; with a size of 0 it is left.
#[test]
fn the_ribbon_uv_counter_steps_for_a_dropped_spawn() {
    // Three dropped spawns from -1 (the first spawn is 0): 0, 1, 2.
    assert_eq!(ribbon_burst(MOST_LINKED, 4).1, 2);
    // Modulo 2: 0, 1, 0.
    assert_eq!(ribbon_burst(MOST_LINKED, 2).1, 0);
    assert_eq!(ribbon_burst(MOST_LINKED, 0).1, -1);
}

/// `UpdateParticles` 0x005528E0 (0x0055296A-0x0055297F): an age of 0 or more, 0 and -0 included, grows by the step.
#[test]
fn sprite_update_particles_ages_from_zero() {
    let sim = stepped(
        &sprite_emitter(),
        vec![sprite(0.01, 0.0, 0.0), sprite(0.01, 0.5, 0.0), sprite(0.01, -0.0, 0.0)],
        0.25,
    );
    let ages: Vec<f32> = sim.particles.iter().map(|p| p.age).collect();
    assert_eq!(ages, vec![0.25, 0.75, 0.25]);
}

/// `UpdateParticles` 0x005528E0 (the JZ at 0x00552A10): a removed particle that is the last one is dropped alone,
/// the others staying in their slots.
#[test]
fn sprite_update_particles_drops_a_dead_last_alone() {
    let sim = stepped(
        &sprite_emitter(),
        vec![sprite(0.01, 0.0, 0.0), sprite(0.02, 0.0, 0.0), sprite(0.03, -1.0, 0.0)],
        0.25,
    );
    assert_eq!(tags_of(&sim), vec![0.01, 0.02]);
}

/// `UpdateParticles` 0x005528E0 (0x00552976, 0x005529EF, 0x00552A02): a NaN age neither grows nor kills, every test
/// on it unordered.
#[test]
fn sprite_update_particles_leaves_a_nan_age_alive() {
    let sim = stepped(&sprite_emitter(), vec![sprite(0.01, f32::NAN, 0.0)], 0.25);
    assert_eq!(sim.particles.len(), 1);
    assert!(sim.particles[0].age.is_nan());
}

/// `UpdateParticles` 0x005528E0 (0x005529E7-0x005529EF): a negative age removes the particle.
#[test]
fn sprite_update_particles_removes_a_negative_age() {
    let sim = stepped(
        &sprite_emitter(),
        vec![sprite(0.01, -1.0, 0.0), sprite(0.02, 0.0, 0.0)],
        0.25,
    );
    assert_eq!(tags_of(&sim), vec![0.02]);
}

/// `UpdateParticles` 0x005528E0 (0x005529F1-0x00552A02): age times inverse life at 1 or more removes the particle;
/// below 1 it lives, and so with a NaN product.
#[test]
fn sprite_update_particles_removes_at_the_end_of_life() {
    // 0.25 + 0.25 = 0.5 aged: x 2 is 1 (dies), x 4 is 2 (dies), x 1 is 0.5 (lives), x NaN lives. Each death takes
    // the last into its slot (0x00552A04-0x00552A2B): the NaN one into the first, then the 1 one into the second.
    let sim = stepped(
        &sprite_emitter(),
        vec![
            sprite(2.0, 0.25, 0.0),
            sprite(4.0, 0.25, 0.0),
            sprite(1.0, 0.25, 0.0),
            sprite(f32::NAN, 0.25, 0.0),
        ],
        0.25,
    );
    assert_eq!(sim.particles.len(), 2);
    assert!(sim.particles[0].inv_life.is_nan());
    assert_eq!(sim.particles[1].inv_life, 1.0);
}

/// `UpdateParticles` 0x005528E0 (0x00552A04-0x00552A2B, 0x005529C3-0x005529DD): the last particle is copied into a
/// removed one's slot, the count drops by one, and the moved one is aged in the same step.
#[test]
fn sprite_update_particles_swaps_the_last_in_and_updates_it() {
    let sim = stepped(
        &sprite_emitter(),
        vec![
            sprite(0.01, 0.0, 0.0),
            sprite(0.02, -1.0, 0.0),
            sprite(0.03, 0.0, 0.0),
            sprite(0.04, 0.5, 0.0),
        ],
        0.25,
    );
    assert_eq!(tags_of(&sim), vec![0.01, 0.04, 0.03]);
    assert_eq!(sim.particles[1].age, 0.75);
}

/// `UpdateParticles` 0x005528E0: the particle swapped into a removed one's slot is moved once in the step, not
/// twice, and the removed one is not moved (the removal path skips 0x00552A33-0x00552A6E).
#[test]
fn sprite_update_particles_moves_the_swapped_one_once() {
    let sim = stepped(
        &sprite_emitter(),
        vec![sprite(0.01, -1.0, 1.0), sprite(0.02, 0.0, 1.0)],
        0.25,
    );
    assert_eq!(sim.particles.len(), 1);
    assert_eq!(sim.particles[0].inv_life, 0.02);
    assert!(
        (sim.particles[0].position.x - 0.25).abs() < 1e-6,
        "{}",
        sim.particles[0].position.x
    );
}

/// `UpdateParticles` 0x005528E0: a live particle is moved by `SpriteParticle::Update` 0x0057BF30 (its velocity
/// times the step) and turned by `UpdateOrientation` 0x0057C7B0 (its spin into its angle).
#[test]
fn sprite_update_particles_runs_update_then_orientation() {
    let mut p = sprite(0.01, 0.0, 2.0);
    p.spin = 1.0;
    let sim = stepped(&sprite_emitter(), vec![p], 0.25);
    let p = sim.particles[0];
    assert!((p.position.x - 0.5).abs() < 1e-6, "{}", p.position.x);
    assert!((p.angle - 0.25 * std::f32::consts::TAU).abs() < 1e-5, "{}", p.angle);
}

/// Fixture: a sprite emitter with a flipbook of `flipbook_type`, 4 frames a second, `rows` by `columns`.
fn sprite_flipbook(flipbook_type: u32, rows: u32, columns: u32) -> Emitter {
    Emitter {
        flipbook_type,
        flipbook_frames_per_second: 4.0,
        flipbook_rows: rows,
        flipbook_columns: columns,
        ..sprite_emitter()
    }
}

/// `UpdateParticles` 0x005528E0 (0x0055290D-0x0055293C, 0x00552A63-0x00552A6E): with a flipbook type a live
/// particle's frame moves on by fps * dt / (rows * columns) each step.
#[test]
fn sprite_update_particles_moves_the_frame_with_a_flipbook_type() {
    let sim = stepped(&sprite_flipbook(1, 2, 4), vec![sprite(0.01, 0.0, 0.0)], 0.5);
    assert_eq!(sim.particles[0].frame, 0.25);
}

/// `UpdateParticles` 0x005528E0 (0x005528F8-0x0055290B): flipbook type 0 leaves the frame where it is.
#[test]
fn sprite_update_particles_leaves_the_frame_with_flipbook_type_zero() {
    let mut p = sprite(0.01, 0.0, 0.0);
    p.frame = 3.0;
    let sim = stepped(&sprite_flipbook(0, 2, 4), vec![p], 0.5);
    assert_eq!(sim.particles[0].frame, 3.0);
}

/// `UpdateParticles` 0x005528E0 (0x00552925-0x0055293A): the divisor is the rows times the columns unclamped, so a
/// sheet with no rows or no columns divides by 0: infinite with frames a second above 0, NaN with none.
#[test]
fn sprite_update_particles_divides_by_the_raw_cell_count() {
    let sim = stepped(&sprite_flipbook(1, 0, 4), vec![sprite(0.01, 0.0, 0.0)], 0.5);
    assert_eq!(sim.particles[0].frame, f32::INFINITY);
    let sim = stepped(&sprite_flipbook(1, 3, 0), vec![sprite(0.01, 0.0, 0.0)], 0.5);
    assert_eq!(sim.particles[0].frame, f32::INFINITY);
    let still = Emitter {
        flipbook_frames_per_second: 0.0,
        ..sprite_flipbook(1, 0, 0)
    };
    let sim = stepped(&still, vec![sprite(0.01, 0.0, 0.0)], 0.5);
    assert!(sim.particles[0].frame.is_nan());
}

/// `UpdateParticles` 0x005528E0: the death test (0x005529E7) comes before `SpriteParticle::Update` (0x00552A49), so
/// a particle Update ages to -1 on a target hit stays to the end of that step and goes at the next.
#[test]
fn sprite_update_particles_removes_a_target_hit_at_the_next_step() {
    let emitter = Emitter {
        target_attraction: 1.0,
        target_radius: -1.0,
        kill_particle_when_target_hit: true,
        ..sprite_emitter()
    };
    let p = Particle {
        position: Vec3::new(0.05, 0.0, 0.0),
        ..sprite(0.01, 0.0, -1.0)
    };
    let mut sim = holding(&emitter, vec![p]);
    let mut random = Lcg::default();
    Inputs {
        target: Some(Vec3::ZERO),
        ..idle(0.1)
    }
    .run(&mut sim, &emitter, &mut random);
    assert_eq!(sim.particles.len(), 1);
    assert_eq!(sim.particles[0].age, -1.0);
    Inputs {
        target: Some(Vec3::ZERO),
        ..idle(0.1)
    }
    .run(&mut sim, &emitter, &mut random);
    assert!(sim.particles.is_empty());
}
