//! Tests for carrying-frame inheritance, `SpriteParticle::Update` (0x0057BF30), and mesh particle spread/fall.

use super::super::blueprint::Emitter;
use super::super::orientation::Eye;
use super::super::particle::Particle;
use super::super::sim::Lcg;
use super::super::test_frames::{
    MESH_PARTICLE_CARRY_STEP, MESH_PARTICLE_EVERYWHERE, MESH_PARTICLE_FALL, MESH_PARTICLE_HALF, MeshParticleTarget,
    SPRITE_CARRY_STEP, from_rotation_translation, sprite_particle_update,
};
use super::test_support::{Inputs, at_rest, holding, idle, mesh_particle};
use paragon_math::math::{Quat, Vec3};

/// Fixture: one step of `h`, emitting nothing, of an emitter living 10 s (a mesh emitter where `mesh`) of
/// inheritance `inheritance`, InheritVelocityInsteadOfPos where `instead`, over a particle at x 1 moving along x,
/// its carrying frame moved from the identity to a quarter turn about z at x 5; the particle after.
fn carried(mesh: bool, inheritance: u32, instead: bool, h: f32) -> Particle {
    let emitter = Emitter {
        life: 10.0,
        mesh_particle_model: if mesh { "mesh" } else { "" }.to_string(),
        particle_inheritance: inheritance,
        inherit_velocity_instead_of_pos: instead,
        ..Emitter::default()
    };
    let mut sim = holding(&emitter, vec![mesh_particle(Vec3::X, Vec3::X, 0.0)]);
    let carrier_to = from_rotation_translation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), Vec3::X * 5.0);
    Inputs {
        carrier_to,
        eye: Eye::default(),
        ..idle(h)
    }
    .run(&mut sim, &emitter, &mut Lcg::default());
    sim.particles[0]
}

/// Fixture: `sprite_particle_update`'s inputs, by default at rest at the origin, aged 0, with no acceleration, fall
/// or target, and no step.
#[derive(Default)]
struct Advance {
    position: Vec3,
    velocity: Vec3,
    age: f32,
    acceleration: f32,
    world: Vec3,
    gravity: f32,
    target: Option<MeshParticleTarget>,
    dt: f32,
}

impl Advance {
    /// The update's (position, velocity, age).
    fn run(self) -> (Vec3, Vec3, f32) {
        let (mut p, mut v, mut t) = (self.position, self.velocity, self.age);
        sprite_particle_update(
            &mut p,
            &mut v,
            &mut t,
            self.acceleration,
            self.world,
            self.gravity,
            self.target,
            self.dt,
        );
        (p, v, t)
    }
}

fn pull_target(position: Vec3, attraction: f32, radius: f32, kill_when_hit: bool) -> MeshParticleTarget {
    MeshParticleTarget {
        position,
        attraction,
        radius,
        kill_when_hit,
        mesh_particle: false,
    }
}

/// MeshParticle::Update 0x005AC618-0x005AC697: with inheritance the particle is first carried by the frame's move,
/// p = R_now R_prev^-1 (p - prev) + now and v turned the same, then moved by the carried velocity.
#[test]
fn a_mesh_particle_is_carried_with_its_frame_before_it_moves() {
    // As [`carried`]'s step, the emit bit set.
    let emitter = Emitter {
        life: 10.0,
        mesh_particle_model: "mesh".to_string(),
        particle_inheritance: 1,
        ..Emitter::default()
    };
    let mut sim = holding(&emitter, vec![mesh_particle(Vec3::X, Vec3::X, 0.0)]);
    let carrier_to = from_rotation_translation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), Vec3::X * 5.0);
    Inputs {
        carrier_to,
        eye: Eye::default(),
        ..at_rest(0.5)
    }
    .run(&mut sim, &emitter, &mut Lcg::default());
    let p = sim.particles[0];
    assert!(p.velocity.distance(Vec3::Y) < 1e-5, "{:?}", p.velocity);
    assert!(p.position.distance(Vec3::new(5.0, 1.5, 0.0)) < 1e-5, "{:?}", p.position);
}

/// MeshParticle::Update 0x005AC5FF-0x005AC612: no carry without inheritance, nor on a step of 1e-6 s or less; the
/// particle still moves by its own velocity.
#[test]
fn a_mesh_particle_is_not_carried_without_inheritance_or_on_a_tiny_step() {
    let p = carried(true, 0, false, 0.5);
    assert_eq!(p.velocity, Vec3::X);
    assert!(p.position.distance(Vec3::new(1.5, 0.0, 0.0)) < 1e-5, "{:?}", p.position);
    let p = carried(true, 1, false, MESH_PARTICLE_CARRY_STEP);
    assert_eq!(p.velocity, Vec3::X);
    assert!(p.position.distance(Vec3::X) < 1e-5, "{:?}", p.position);
}

/// SpriteParticle::Update 0x0057BF30's first test (0x0057BF42 to 0x0057BF55): a sprite is carried with its frame
/// only with inheritance and on a step over 1e-6 s; at that step or without inheritance it keeps its own velocity.
#[test]
fn a_sprite_is_carried_with_its_frame_only_on_a_step_over_the_least() {
    let turned = carried(false, 1, false, 0.5);
    assert!(
        turned.velocity.distance(Vec3::Y) < 1e-5,
        "carried: {:?}",
        turned.velocity
    );
    assert_eq!(carried(false, 0, false, 0.5).velocity, Vec3::X, "no inheritance");
    assert_eq!(
        carried(false, 1, false, SPRITE_CARRY_STEP).velocity,
        Vec3::X,
        "a step at the least is not over it"
    );
}

/// SpriteParticle::Update 0x0057BF5E-0x0057BFCB: the carried place is the position less the previous frame's place,
/// turned by the previous orientation's conjugate (+0x80) and then by this one's (+0x70), plus this step's place
/// (+0x50), with no scale; the update's motion follows with the turned velocity.
#[test]
fn sprite_particle_update_0x0057bf30_carries_the_place_with_the_frame() {
    let emitter = Emitter {
        life: 10.0,
        particle_inheritance: 1,
        ..Emitter::default()
    };
    let mut sim = holding(&emitter, vec![mesh_particle(Vec3::new(3.0, 0.0, 0.0), Vec3::X, 0.0)]);
    let previous = from_rotation_translation(Quat::IDENTITY, Vec3::new(2.0, 0.0, 0.0));
    let frame = from_rotation_translation(
        Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
        Vec3::new(5.0, 0.0, 0.0),
    );
    Inputs {
        carrier_from: previous,
        carrier_to: frame,
        emit: false,
        eye: Eye::default(),
        ..at_rest(0.5)
    }
    .run(&mut sim, &emitter, &mut Lcg::default());
    // (3 - 2) turned a quarter about z is (0, 1, 0), plus (5, 0, 0); then the turned velocity Y for 0.5 s.
    let p = sim.particles[0];
    assert!(p.position.distance(Vec3::new(5.0, 1.5, 0.0)) < 1e-5, "{:?}", p.position);
}

/// 0x0057BFCE-0x0057C096: the velocity becomes v + v (acceleration dt) + world acceleration dt.
#[test]
fn sprite_particle_update_0x0057bf30_accelerates_the_velocity() {
    let (_, v, _) = Advance {
        velocity: Vec3::new(1.0, 2.0, 0.0),
        acceleration: 0.5,
        world: Vec3::new(0.0, 0.0, 1.0),
        dt: 0.1,
        ..Default::default()
    }
    .run();
    assert!(v.distance(Vec3::new(1.05, 2.1, 0.1)) < 1e-6, "{v:?}");
}

/// 0x0057C078-0x0057C118: the position moves by (v' + (v a dt / 2 + world dt / 2) dt) dt.
#[test]
fn sprite_particle_update_0x0057bf30_moves_by_the_new_velocity_and_half_the_change() {
    // a dt = 1: v' = (2, 2, 0); the half change (0.5, 1, 0); (v' + half x 0.5) x 0.5 = (1.125, 1.25, 0).
    let (p, _, _) = Advance {
        position: Vec3::new(1.0, 0.0, 0.0),
        velocity: Vec3::X,
        acceleration: 2.0,
        world: Vec3::new(0.0, 4.0, 0.0),
        dt: 0.5,
        ..Default::default()
    }
    .run();
    assert!(p.distance(Vec3::new(2.125, 1.25, 0.0)) < 1e-6, "{p:?}");
}

/// 0x0057C105-0x0057C150: z alone falls by (t^2 - (t - dt)^2) / 2 x -9.8 x gravity, t the age as given; the
/// velocity takes none of it.
#[test]
fn sprite_particle_update_0x0057bf30_falls_in_z_by_the_age_and_not_the_velocity() {
    let (p, v, age) = Advance {
        age: 1.0,
        gravity: 2.0,
        dt: 0.5,
        ..Default::default()
    }
    .run();
    let fall = (1.0 - 0.25) * MESH_PARTICLE_HALF * MESH_PARTICLE_FALL * 2.0;
    assert_eq!(p, Vec3::new(0.0, 0.0, fall));
    assert!((fall + 7.35).abs() < 1e-5);
    assert_eq!(v, Vec3::ZERO);
    assert_eq!(age, 1.0);
}

/// 0x0057C153: with no target the update ends after the fall: no pull, and no hit however near.
#[test]
fn sprite_particle_update_0x0057bf30_without_a_target_neither_pulls_nor_kills() {
    let (p, _, age) = Advance {
        velocity: Vec3::new(-1.0, 0.0, 0.0),
        age: 0.5,
        dt: 0.5,
        ..Default::default()
    }
    .run();
    assert_eq!(p, Vec3::new(-0.5, 0.0, 0.0));
    assert_eq!(age, 0.5);
}

/// 0x0057C193-0x0057C209: away from the target the pull runs along the line to it; on it (a squared distance under
/// 1e-12) along the new velocity made unit.
#[test]
fn sprite_particle_update_0x0057bf30_pulls_along_the_line_or_on_the_target_the_velocity() {
    // Moved to (1, 0, 0); the target 3 off along y: pulled 0.5 along y, not along the velocity.
    let (p, _, _) = Advance {
        velocity: Vec3::new(2.0, 0.0, 0.0),
        target: Some(pull_target(
            Vec3::new(1.0, 3.0, 0.0),
            1.0,
            MESH_PARTICLE_EVERYWHERE,
            false,
        )),
        dt: 0.5,
        ..Default::default()
    }
    .run();
    assert!(p.distance(Vec3::new(1.0, 0.5, 0.0)) < 1e-6, "{p:?}");
    // Moved onto the target at (0, 0, 1): pulled 0.5 along the velocity.
    let (p, _, _) = Advance {
        velocity: Vec3::new(0.0, 0.0, 2.0),
        target: Some(pull_target(
            Vec3::new(0.0, 0.0, 1.0),
            1.0,
            MESH_PARTICLE_EVERYWHERE,
            false,
        )),
        dt: 0.5,
        ..Default::default()
    }
    .run();
    assert!(p.distance(Vec3::new(0.0, 0.0, 1.5)) < 1e-6, "{p:?}");
}

/// 0x0057C1C1-0x0057C1FA: radius -1 pulls by attraction x dt at any distance.
#[test]
fn sprite_particle_update_0x0057bf30_radius_minus_one_pulls_everywhere() {
    let (p, _, _) = Advance {
        target: Some(pull_target(
            Vec3::new(1000.0, 0.0, 0.0),
            2.0,
            MESH_PARTICLE_EVERYWHERE,
            false,
        )),
        dt: 0.5,
        ..Default::default()
    }
    .run();
    assert!(p.distance(Vec3::X) < 1e-6, "{p:?}");
}

/// 0x0057C232-0x0057C2D6: another radius pulls only inside it, by dt (1 - distance / radius) attraction; at it,
/// beyond it, at radius 0 or a NaN radius, none.
#[test]
fn sprite_particle_update_0x0057bf30_pulls_inside_the_radius_with_a_falloff() {
    let at = |x: f32, radius: f32| {
        Advance {
            target: Some(pull_target(Vec3::new(x, 0.0, 0.0), 2.0, radius, false)),
            dt: 0.5,
            ..Default::default()
        }
        .run()
        .0
    };
    // 0.5 x (1 - 2/4) x 2 = 0.5.
    assert!(at(2.0, 4.0).distance(Vec3::new(0.5, 0.0, 0.0)) < 1e-6);
    assert_eq!(at(4.0, 4.0), Vec3::ZERO, "at the radius");
    assert_eq!(at(5.0, 4.0), Vec3::ZERO, "beyond it");
    assert_eq!(at(2.0, 0.0), Vec3::ZERO, "radius 0");
    assert_eq!(at(2.0, f32::NAN), Vec3::ZERO, "a NaN radius");
}

/// 0x0057C1D1: a negative attraction pushes the particle away from the target.
#[test]
fn sprite_particle_update_0x0057bf30_a_negative_attraction_repels() {
    let (p, _, _) = Advance {
        target: Some(pull_target(
            Vec3::new(3.0, 0.0, 0.0),
            -2.0,
            MESH_PARTICLE_EVERYWHERE,
            false,
        )),
        dt: 0.5,
        ..Default::default()
    }
    .run();
    assert!(p.distance(Vec3::new(-1.0, 0.0, 0.0)) < 1e-6, "{p:?}");
}

/// 0x0057C2CB-0x0057C2D6: the pull moves the position alone; the velocity is the motion's.
#[test]
fn sprite_particle_update_0x0057bf30_the_pull_leaves_the_velocity() {
    let (p, v, _) = Advance {
        velocity: Vec3::Y,
        target: Some(pull_target(
            Vec3::new(10.0, 0.0, 0.0),
            2.0,
            MESH_PARTICLE_EVERYWHERE,
            false,
        )),
        dt: 0.5,
        ..Default::default()
    }
    .run();
    assert_eq!(v, Vec3::Y);
    assert!(p.x > 0.9, "{p:?}");
}

/// 0x0057C2D9-0x0057C31E: with the kill bit, a squared distance (before the pull) under |v'|^2 dt^2 ages the
/// particle -1; v' is the velocity after the step's acceleration.
#[test]
fn sprite_particle_update_0x0057bf30_a_hit_ages_the_particle_minus_one() {
    let hit = |target_x: f32, attraction: f32, kill: bool, velocity: Vec3, world: Vec3| {
        Advance {
            velocity,
            age: 0.5,
            world,
            target: Some(pull_target(
                Vec3::new(target_x, 0.0, 0.0),
                attraction,
                MESH_PARTICLE_EVERYWHERE,
                kill,
            )),
            dt: 0.5,
            ..Default::default()
        }
        .run()
        .2
    };
    let back = Vec3::new(-1.0, 0.0, 0.0);
    // Moved to -0.5; the target 0.2 on: 0.04 < 1 x 0.25.
    assert_eq!(hit(-0.7, 0.0, true, back, Vec3::ZERO), MESH_PARTICLE_EVERYWHERE);
    assert_eq!(hit(-0.7, 0.0, false, back, Vec3::ZERO), 0.5, "no kill bit");
    // 1 m on: no hit, though the pull carries the particle onto the target.
    assert_eq!(hit(-1.5, 2.0, true, back, Vec3::ZERO), 0.5);
    // At rest, but accelerated to v' = (-2, 0, 0): moved to -1.25, the target 0.25 on: 0.0625 < 4 x 0.25.
    assert_eq!(
        hit(-1.5, 0.0, true, Vec3::ZERO, Vec3::new(-4.0, 0.0, 0.0)),
        MESH_PARTICLE_EVERYWHERE
    );
}

/// 0x0057C24E jumps to the hit test at 0x0057C2D9: a target whose radius does not reach the particle pulls none,
/// and still kills on a hit.
#[test]
fn sprite_particle_update_0x0057bf30_a_hit_kills_outside_the_radius_too() {
    // Moved to (-0.5, 0, 0); the target 0.2 on, its radius 0.1: 0.04 < 1 x 0.25.
    let (p, _, age) = Advance {
        velocity: Vec3::new(-1.0, 0.0, 0.0),
        age: 0.5,
        target: Some(pull_target(Vec3::new(-0.7, 0.0, 0.0), 2.0, 0.1, true)),
        dt: 0.5,
        ..Default::default()
    }
    .run();
    assert_eq!(p, Vec3::new(-0.5, 0.0, 0.0));
    assert_eq!(age, MESH_PARTICLE_EVERYWHERE);
}

/// BuildUpdateContext 0x0053EBC0: the context's inheritance byte (+0x40) is cleared with
/// InheritVelocityInsteadOfPos (+0x331 bit 0x08, 0x0053EBF9-0x0053EC00) even with an inheritance: neither a sprite
/// nor a mesh particle is carried.
#[test]
fn inherit_velocity_instead_of_pos_carries_no_particle() {
    for mesh in [false, true] {
        let velocity = |instead| carried(mesh, 1, instead, 0.5).velocity;
        assert!(velocity(false).distance(Vec3::Y) < 1e-5, "mesh {mesh}: carried");
        assert_eq!(velocity(true), Vec3::X, "mesh {mesh}: with the flag");
    }
}

/// BuildUpdateContext 0x0053EBC0 copies the node's place now (+0x470) and before (+0x480) and its orientation now
/// (+0x4A0) and before (+0x4B0) into the context (0x0053EC06-0x0053EC6A): a carried sprite goes to
/// R_now R_prev^-1 (p - prev) + now, its velocity turned the same, both frames counting.
#[test]
fn a_carried_sprite_goes_from_the_previous_frame_to_this_one() {
    let emitter = Emitter {
        life: 10.0,
        particle_inheritance: 1,
        ..Emitter::default()
    };
    let mut sim = holding(&emitter, vec![mesh_particle(Vec3::new(1.0, 1.0, 0.0), Vec3::X, 0.0)]);
    let previous = from_rotation_translation(
        Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
        Vec3::new(1.0, 0.0, 0.0),
    );
    let frame = from_rotation_translation(Quat::from_rotation_z(std::f32::consts::PI), Vec3::new(0.0, 2.0, 0.0));
    Inputs {
        carrier_from: previous,
        carrier_to: frame,
        emit: false,
        eye: Eye::default(),
        ..at_rest(0.5)
    }
    .run(&mut sim, &emitter, &mut Lcg::default());
    let p = sim.particles[0];
    // Carried to (-1, 2, 0) with velocity +Y, then half a second along it.
    assert!(p.velocity.distance(Vec3::Y) < 1e-5, "{:?}", p.velocity);
    assert!(
        p.position.distance(Vec3::new(-1.0, 2.5, 0.0)) < 1e-5,
        "{:?}",
        p.position
    );
}

/// UpdateSpinAndMovementSpread 0x005ACCE0 calls ApplyMovementSpread only with a spread in x or y
/// (0x005ACCF4-0x005ACD06): with both 0 a mesh particle draws nothing, however often the delay asks; with one, its
/// draws are made.
#[test]
fn a_mesh_particle_spreads_only_with_a_spread_in_x_or_y() {
    let mut emitter = Emitter {
        life: 10.0,
        mesh_particle_model: "mesh".to_string(),
        inv_movement_spread_update_delay: 1000.0,
        ..Emitter::default()
    };
    let eye = Eye {
        forward: Vec3::new(0.0, 1.0, 0.0),
        ..Eye::default()
    };
    let run = |emitter: &Emitter| {
        let mut sim = holding(emitter, vec![mesh_particle(Vec3::ZERO, Vec3::Z, 0.0)]);
        let mut random = Lcg::default();
        Inputs { eye, ..at_rest(0.1) }.run(&mut sim, emitter, &mut random);
        (sim.particles[0].velocity, random.0)
    };
    let (v, seed) = run(&emitter);
    assert_eq!(seed, Lcg::default().0, "no draw");
    assert_eq!(v, Vec3::Z);
    emitter.movement_spread_x = 30.0;
    let (v, seed) = run(&emitter);
    assert_ne!(seed, Lcg::default().0, "the spread draws");
    assert_ne!(v, Vec3::Z);
}

/// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80 ages the particle before MeshParticle::Update, whose fall
/// is between the new age less dt and the new age: from age 0, one 0.1 s step falls (0.01 - 0) / 2 x 9.8.
#[test]
fn a_mesh_particle_falls_from_its_aged_age() {
    let emitter = Emitter {
        life: 10.0,
        mesh_particle_model: "mesh".to_string(),
        gravity_multiplier: 1.0,
        ..Emitter::default()
    };
    let mut sim = holding(&emitter, vec![mesh_particle(Vec3::ZERO, Vec3::ZERO, 0.0)]);
    Inputs {
        eye: Eye::default(),
        ..at_rest(0.1)
    }
    .run(&mut sim, &emitter, &mut Lcg::default());
    let p = sim.particles[0];
    assert!((p.position.z + 0.049).abs() < 1e-6, "{}", p.position.z);
    assert_eq!(p.velocity, Vec3::ZERO);
}
