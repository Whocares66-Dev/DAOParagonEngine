//! Tests for emitter presimulation and mesh-emitter update entry points.

use super::super::blueprint::Emitter;
use super::super::orientation::Eye;
use super::super::test_frames::{UpdateInput, from_translation, particle, presimulate_emitter, update};
use super::{EmitterSim, Lcg, NodeFrame};
use paragon_math::math::{Quat, Vec3};

/// `sim`'s presimulation of `time` seconds, at the origin and unturned.
fn presimulate(sim: &mut EmitterSim, emitter: &Emitter, time: f32) {
    let a = NodeFrame::default();
    presimulate_emitter(
        sim,
        emitter,
        time,
        false,
        a,
        a.pose(),
        Quat::IDENTITY,
        None,
        None,
        1.0,
        &mut Lcg::default(),
        &Eye::default(),
    );
}

fn presimulated(time: f32, emitter: &Emitter) -> EmitterSim {
    let mut sim = EmitterSim::bare(emitter);
    presimulate(&mut sim, emitter, time);
    sim
}

fn steady() -> Emitter {
    Emitter {
        birth_rate: 30.0,
        life: 10.0,
        ..Emitter::default()
    }
}

/// A mesh emitter: a mesh particle model, not physics.
fn meshed(emitter: Emitter) -> Emitter {
    Emitter {
        mesh_particle_model: "chunk.mmh".to_owned(),
        ..emitter
    }
}

fn at(x: f32) -> NodeFrame {
    from_translation(Vec3::new(x, 0.0, 0.0))
}

fn input(opacity: f32, step: f32, now: NodeFrame) -> UpdateInput {
    UpdateInput {
        presimulate: 0.0,
        seen: true,
        opacity,
        step,
        now,
        frame: now.pose(),
        orientation: Quat::IDENTITY,
        target: None,
        emit: true,
        teleported: false,
    }
}

fn emitting() -> Emitter {
    Emitter {
        birth_rate: 10.0,
        life: 10.0,
        ..Emitter::default()
    }
}

fn run(sim: &mut EmitterSim, emitter: &Emitter, input: UpdateInput) {
    update(sim, emitter, input, None, 1.0, &mut Lcg::default(), &Eye::default());
}

#[test]
fn an_effect_with_no_presimulate_time_or_a_nan_one_starts_its_emitters_bare() {
    for time in [0.0, -1.0, f32::NAN] {
        let sim = presimulated(time, &steady());
        assert!(sim.particles.is_empty(), "time {time}");
        assert_eq!(sim.carry, 0.0, "time {time}");
    }
}

#[test]
fn an_emitter_already_stepped_is_not_presimulated_again() {
    let emitter = steady();
    let mut sim = EmitterSim::bare(&emitter);
    let a = NodeFrame::default();
    sim.previous = Some((a, a.pose()));
    presimulate(&mut sim, &emitter, 1.0);
    assert!(sim.particles.is_empty());
}

/// A sprite (0x00552CF0) runs at least one step. A mesh (0x00583F80) truncates
/// even below one step. Each step is 0.0666 seconds (0x00AF8A40).
#[test]
fn presimulation_ages_existing_particles_in_whole_steps() {
    let sprite = Emitter {
        life: 100.0,
        ..Emitter::default()
    };
    let mesh = meshed(sprite.clone());
    for (time, sprite_age, mesh_age) in [(0.01, 0.0666, 0.0), (0.2, 0.1998, 0.1998), (1.0, 0.999, 0.999)] {
        for (emitter, expected) in [(&sprite, sprite_age), (&mesh, mesh_age)] {
            let mut sim = EmitterSim::bare(emitter);
            sim.particles.push(particle(0.0, 0.01));
            presimulate(&mut sim, emitter, time);
            let age = sim.particles[0].age;
            assert!(
                (age - expected).abs() < 1e-5,
                "time {time}: age {age}, expected {expected}"
            );
        }
    }
}

/// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80: no visibility, opacity or emit-bit test before its work
/// (0x00583F91 on; ComputeSpawnCount at 0x00584451 with no emit bit read), so unseen where it is updated only when
/// seen and at opacity 0 a mesh emitter still ages and births.
#[test]
fn object_node_emitter_mesh_update_has_no_gate() {
    let emitter = meshed(Emitter {
        update_only_when_visible: true,
        ..emitting()
    });
    let mut sim = EmitterSim::bare(&emitter);
    sim.previous = Some((at(0.0), at(0.0).pose()));
    let unseen = UpdateInput {
        seen: false,
        ..input(0.0, 0.5, at(0.0))
    };
    run(&mut sim, &emitter, unseen);
    assert_eq!(sim.particles.len(), 5);
    run(&mut sim, &emitter, unseen);
    assert!((sim.particles[0].age - 0.5).abs() < 1e-6);
}

/// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80 with (1, -1): a time below 0 is the blueprint's (+0xD0,
/// 0x00583FE1-0x00584000), which an effect's first update carries as its presimulate time: 1 s is 15 steps of
/// 0.0666 s, one birth each at 30 a second.
#[test]
fn object_node_emitter_mesh_update_presimulates_the_blueprints_time() {
    let emitter = meshed(steady());
    let mut sim = EmitterSim::bare(&emitter);
    let frame = UpdateInput {
        presimulate: 1.0,
        ..input(1.0, 0.0, at(0.0))
    };
    run(&mut sim, &emitter, frame);
    assert_eq!(sim.particles.len(), 15);
}

/// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80 with presimulate 0 (0x00584045-0x0058407C): one step of
/// the frame's delta, which ages a particle by it once.
#[test]
fn object_node_emitter_mesh_update_is_one_step_of_the_frames_delta() {
    let emitter = meshed(Emitter {
        life: 100.0,
        ..Emitter::default()
    });
    let mut sim = EmitterSim::bare(&emitter);
    sim.previous = Some((at(0.0), at(0.0).pose()));
    sim.particles.push(particle(0.5, 0.01));
    run(&mut sim, &emitter, input(1.0, 0.25, at(0.0)));
    assert_eq!(sim.particles.len(), 1);
    assert_eq!(sim.particles[0].age, 0.75);
}

/// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80: the count of particles to update is read once before the
/// steps (+0x504 at 0x005841D8, the loop coming back to 0x005841EA), so what a mesh emitter's presimulation bears
/// is never aged by its later steps; the sprite's update ages every particle each step, so its first-born is 14
/// steps old after 15.
#[test]
fn object_node_emitter_mesh_update_does_not_age_what_its_presimulation_bears() {
    let run = |chunky: bool| {
        let emitter = if chunky { meshed(steady()) } else { steady() };
        let mut sim = EmitterSim::bare(&emitter);
        presimulate(&mut sim, &emitter, 1.0);
        sim.particles.iter().map(|p| p.age).collect::<Vec<f32>>()
    };
    let mesh = run(true);
    assert_eq!(mesh.len(), 15);
    assert!(mesh.iter().all(|&age| age == 0.0), "{mesh:?}");
    let sprite = run(false);
    let oldest = sprite.iter().copied().fold(0.0, f32::max);
    assert!((oldest - 0.9324).abs() < 1e-5, "{sprite:?}");
}
