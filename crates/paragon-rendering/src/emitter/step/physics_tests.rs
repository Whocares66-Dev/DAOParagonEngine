//! Tests for physics emitter stepping (`CreatePhysicsActor`, `UpdateParticles` 0x005523E0, `UpdateFromPhysics`,
//! `OnContact`, `RemoveParticleSwapLast`, and splat aging).

use super::super::blueprint::{Emitter, Splat};
use super::super::particle::Particle;
use super::super::physics::SCENE_GRAVITY as PARTICLE_GRAVITY;
use super::super::sim::{EmitterSim, Lcg, ParticleScene};
use super::super::splats::spawn_splat;
use super::super::test_frames::{landing, on_contact};
use super::test_support::{
    Inputs, LIFE, STEP, armed, at_rest, at_x, burst, holding, idle, physics_emitter, sprite_emitter, stepped, tagged,
    tags_of,
};
use paragon_math::math::{Quat, Vec3};

/// Fixture: a blueprint's gravity value, the exe's own test being only whether the value is above 0.
const GRAVITY_LOW: f32 = 0.5;
/// Fixture: another, higher.
const GRAVITY_HIGH: f32 = 3.0;
/// Fixture: the steps a fall is run for.
const STEPS: usize = 10;

/// Fixture: a physics burst of one at speed `speed` with the gravity value `gravity`.
fn physics_burst(speed: f32, gravity: f32) -> Emitter {
    Emitter {
        is_physics_emitter: true,
        initial_speed: speed,
        gravity_multiplier: gravity,
        ..burst(1.0)
    }
}

/// Fixture: a level that answers every sweep with `hit` and records each sweep's radius.
struct Recording {
    hit: Option<(Vec3, Vec3)>,
    radii: std::cell::RefCell<Vec<f32>>,
}

impl ParticleScene for Recording {
    fn particle_sweep(&self, _: Vec3, _: Vec3, radius: f32) -> Option<(Vec3, Vec3)> {
        self.radii.borrow_mut().push(radius);
        self.hit
    }
    fn particle_touches(&self, _: Vec3, _: f32) -> bool {
        false
    }
    fn splat_ground(&self, _: Vec3) -> Option<f32> {
        None
    }
}

/// Fixture: one step of `h` of the physics emitter `emitter` over `particles`, emitting nothing, against `ground`.
fn physics_step_against(emitter: &Emitter, particles: Vec<Particle>, h: f32, ground: &dyn ParticleScene) -> EmitterSim {
    let mut sim = holding(emitter, particles);
    Inputs {
        emit: false,
        ground: Some(ground),
        ..at_rest(h)
    }
    .run(&mut sim, emitter, &mut Lcg::default());
    sim
}

/// Fixture: one step of 0.5 of a physics emitter with no gravity and a world axis acceleration of 1 along x, object
/// space where `object_space`, its object turned by `orientation`, over one particle of `size` aged 1, at rest, its
/// birth velocity 3 along z; the particle after it.
fn accelerated(object_space: bool, orientation: Quat, size: f32) -> Particle {
    let emitter = Emitter {
        world_axis_acceleration: [1.0, 0.0, 0.0],
        object_space_acceleration: object_space,
        ..physics_emitter()
    };
    let mut p = tagged(0.01, false);
    p.age = 1.0;
    p.size = size;
    p.velocity = Vec3::new(0.0, 0.0, 3.0);
    let mut sim = holding(&emitter, vec![p]);
    Inputs {
        orientation,
        ..idle(0.5)
    }
    .run(&mut sim, &emitter, &mut Lcg::default());
    sim.particles[0]
}

/// `PhysicsSpriteParticle::CreatePhysicsActor` 0x00554080 (the call after 0x005541A9 makes the actor): a physics
/// particle's blueprint gravity above 0 leaves the scene's gravity to act whatever the value, and 0 or less
/// disables it.
#[test]
fn create_physics_actor_takes_the_gravity_value_as_a_switch() {
    let fallen = |gravity_multiplier: f32| {
        let emitter = Emitter {
            kind: 1,
            birth_rate: 1.0,
            life: LIFE,
            is_physics_emitter: true,
            gravity_multiplier,
            ..Emitter::default()
        };
        let mut sim = armed(&emitter, Vec::new());
        let mut random = Lcg::default();
        for _ in 0..=STEPS {
            at_rest(STEP).run(&mut sim, &emitter, &mut random);
        }
        sim.particles[0].position.z
    };
    assert!(fallen(GRAVITY_LOW) < 0.0);
    assert_eq!(fallen(GRAVITY_LOW), fallen(GRAVITY_HIGH));
    assert_eq!(fallen(0.0), 0.0);
    assert_eq!(fallen(-GRAVITY_LOW), 0.0);
    // `FLDZ; FCOMP; TEST AH, 0x1` at 0x0081B211 (`PhysicsParticleActor::Create` 0x0081AD50): gravity is disabled
    // only when 0 is not below the value, so a NaN keeps the scene's gravity, as a value above 0 does.
    assert_eq!(fallen(f32::NAN), fallen(GRAVITY_LOW));
}

/// When a physics particle's body has been made, the emitter's gravity changing afterwards shall not change whether
/// that body falls: one made falling goes on falling under a gravity of 0, and one made with gravity off does not
/// fall when the gravity rises. [PhysicsParticleActor::Create 0x0081AD50 raises the no-gravity flag once, from the
/// gravity as CreatePhysicsActor 0x00554080 reads it; nothing clears or raises it later]
#[test]
fn a_physics_particle_falls_or_not_as_its_body_was_made() {
    // The particle's height after the run, its emitter's live gravity made `later` once its body exists.
    let fallen = |born: f32, later: f32| {
        let emitter = Emitter {
            kind: 1,
            birth_rate: 1.0,
            life: LIFE,
            is_physics_emitter: true,
            gravity_multiplier: born,
            ..Emitter::default()
        };
        let mut sim = armed(&emitter, Vec::new());
        let mut random = Lcg::default();
        // The gravity changes once the first particle's body is made, and the run goes on STEPS steps from there.
        let (mut changed, mut after) = (false, 0);
        for _ in 0..20 * STEPS {
            if after == STEPS {
                break;
            }
            if !changed && sim.particles.first().is_some_and(|p| p.falls.is_some()) {
                sim.live.gravity = later;
                changed = true;
            }
            after += usize::from(changed);
            at_rest(STEP).run(&mut sim, &emitter, &mut random);
        }
        assert!(changed, "a particle's body was made");
        sim.particles[0].position.z
    };
    assert!(fallen(GRAVITY_LOW, GRAVITY_LOW) < 0.0);
    assert_eq!(fallen(GRAVITY_LOW, 0.0), fallen(GRAVITY_LOW, GRAVITY_LOW));
    assert_eq!(fallen(0.0, GRAVITY_HIGH), 0.0);
}

/// `PhysicsSpriteParticle::CreatePhysicsActor` 0x00554080 (Create's `FromTranslation` of the particle, 0x0081B08A):
/// the actor starts at the particle's birth place. Unmoving and with no gravity, the next step leaves it there.
#[test]
fn create_physics_actor_starts_the_actor_at_the_particles_place() {
    let emitter = physics_burst(0.0, 0.0);
    let mut sim = armed(&emitter, Vec::new());
    let mut random = Lcg::default();
    let still = Inputs {
        from: at_x(3.0),
        to: at_x(3.0),
        ..at_rest(STEP)
    };
    still.run(&mut sim, &emitter, &mut random);
    assert_eq!(sim.particles.len(), 1);
    assert_eq!(sim.particles[0].position, Vec3::new(3.0, 0.0, 0.0));
    still.run(&mut sim, &emitter, &mut random);
    assert_eq!(sim.particles[0].position, Vec3::new(3.0, 0.0, 0.0));
}

/// `PhysicsSpriteParticle::CreatePhysicsActor` 0x00554080 (the particle's +0x10 passed to Create, set by slot 0xE0
/// at 0x0081B20F): the actor's velocity is the particle's birth velocity, here 2 along the node's z, so with no
/// gravity the next step of 0.1 moves it 0.2 up.
#[test]
fn create_physics_actor_gives_the_actor_the_birth_velocity() {
    let emitter = physics_burst(2.0, 0.0);
    let mut sim = armed(&emitter, Vec::new());
    let mut random = Lcg::default();
    at_rest(STEP).run(&mut sim, &emitter, &mut random);
    assert_eq!(sim.particles[0].body, Vec3::new(0.0, 0.0, 2.0));
    at_rest(STEP).run(&mut sim, &emitter, &mut random);
    let p = sim.particles[0];
    assert!(
        (p.position - Vec3::new(0.0, 0.0, 0.2)).length() < 1e-6,
        "{:?}",
        p.position
    );
    assert_eq!(p.body, Vec3::new(0.0, 0.0, 2.0));
}

/// `PhysicsSpriteParticle::CreatePhysicsActor` 0x00554080 (the float 0.1 at 0x00AE7BD8, pushed at 0x0055410E): the
/// actor is a sphere of 0.1 as made, so a particle's first step sweeps 0.1 whatever its age map gives; a later step
/// sweeps the fill's radius.
#[test]
fn create_physics_actor_makes_a_sphere_of_a_tenth() {
    let ground = Recording {
        hit: None,
        radii: Default::default(),
    };
    let emitter = physics_emitter();
    physics_step_against(&emitter, vec![tagged(0.01, false)], STEP, &ground);
    let mut older = tagged(0.01, false);
    older.age = 1.0;
    physics_step_against(&emitter, vec![older], STEP, &ground);
    let radii = ground.radii.borrow();
    assert_eq!(radii[0], 0.1);
    assert_ne!(radii[1], 0.1);
}

/// `PhysicsSpriteParticle::CreatePhysicsActor` 0x00554080 (0x00554131-0x00554153): with CanParticlesSplat
/// (blueprint +0x20C) the actor is in group 6, the one that reports a contact, so a touch lands the particle (aged
/// -1, to go); without it the actor is in group 1 and the particle bounces on, alive, at the touch.
#[test]
fn create_physics_actor_lands_only_a_splatting_emitters_particles() {
    let centre = Vec3::new(0.0, 0.0, 0.5);
    let ground = Recording {
        hit: Some((centre, Vec3::Z)),
        radii: Default::default(),
    };
    let touched = |can_particles_splat: bool| {
        let emitter = Emitter {
            can_particles_splat,
            ..physics_emitter()
        };
        let mut p = tagged(0.01, false);
        p.age = 1.0;
        physics_step_against(&emitter, vec![p], STEP, &ground).particles[0]
    };
    assert_eq!(touched(true).age, -1.0);
    let bounced = touched(false);
    assert!(bounced.age > 0.0);
    assert_eq!(bounced.position, centre);
}

/// `RemoveParticleSwapLast` 0x005521E0, over a physics emitter's step: each row the tags held, the slot that dies,
/// and the tags after.
#[test]
fn remove_particle_swap_last() {
    for (held, dead, after) in [
        // A removed particle that is not the last has the last one copied whole into its slot (0x0055221E), and the
        // count drops by one (SetSize 0x00552180).
        (&[0.01, 0.02, 0.03, 0.04][..], 1, &[0.01, 0.04, 0.03][..]),
        // The particles other than the removed and the last keep their slots and their values.
        (&[0.01, 0.02, 0.03, 0.04, 0.05][..], 0, &[0.05, 0.02, 0.03, 0.04][..]),
        // The last particle removed (the JZ at 0x00552202) is just dropped, the others staying in order.
        (&[0.01, 0.02, 0.03][..], 2, &[0.01, 0.02][..]),
    ] {
        let particles = held
            .iter()
            .enumerate()
            .map(|(i, &tag)| tagged(tag, i == dead))
            .collect();
        assert_eq!(
            tags_of(&stepped(&physics_emitter(), particles, STEP)),
            after,
            "{held:?}"
        );
    }
}

/// `SpawnParticle` 0x005525B0 (the JNC at 0x005525C3): an emitter holding 256 particles spawns none; below that
/// each spawn adds one, up to 256.
#[test]
fn spawn_particle_holds_at_most_256() {
    let emitter = Emitter {
        kind: 1,
        birth_rate: 5.0,
        life: LIFE,
        ..Emitter::default()
    };
    let born = |held: usize| {
        let mut sim = armed(&emitter, vec![tagged(0.01, false); held]);
        at_rest(STEP).run(&mut sim, &emitter, &mut Lcg::default());
        sim.particles.len()
    };
    assert_eq!(born(256), 256);
    assert_eq!(born(254), 256);
    assert_eq!(born(10), 15);
}

/// `UpdateParticles` calls `UpdateSplats` 0x005411B0 first: the splats already there age by the step and go past
/// their life. Rows: a physics emitter's (0x005523E0) and a sprite emitter's (0x005528E0, the call at 0x005528F3).
#[test]
fn update_particles_ages_the_splats_first() {
    for kind in [physics_emitter(), sprite_emitter()] {
        let emitter = Emitter {
            splat: Some(Splat {
                width: 1.0,
                height: 1.0,
                samples_width: 2,
                samples_height: 2,
                life: 0.15,
                ..Splat::default()
            }),
            ..kind
        };
        let mut sim = EmitterSim::bare(&emitter);
        let splat = emitter.splat.as_ref().expect("the emitter's splat");
        spawn_splat(&mut sim.splats, splat, Vec3::ZERO, None, &mut Lcg::default());
        assert_eq!(sim.splats.len(), 1);
        let mut random = Lcg::default();
        idle(0.1).run(&mut sim, &emitter, &mut random);
        assert_eq!(sim.splats.len(), 1);
        idle(0.1).run(&mut sim, &emitter, &mut random);
        assert!(sim.splats.is_empty());
    }
}

/// `UpdateParticles` 0x005523E0 (0x00552472-0x00552483): an age of 0 or more grows by the step; a NaN age neither
/// grows nor kills (both tests unordered).
#[test]
fn update_particles_ages_a_particle_from_zero() {
    let sim = stepped(&physics_emitter(), vec![tagged(0.01, false)], 0.25);
    assert_eq!(sim.particles.len(), 1);
    assert_eq!(sim.particles[0].age, 0.25);
    let mut nan = tagged(0.01, false);
    nan.age = f32::NAN;
    let sim = stepped(&physics_emitter(), vec![nan], 0.25);
    assert_eq!(sim.particles.len(), 1);
    assert!(sim.particles[0].age.is_nan());
}

/// `UpdateParticles` 0x005523E0 (0x005524A9-0x005524C4): age times inverse life reaching 1 removes the particle,
/// and the last, swapped into its slot, is aged in the same pass.
#[test]
fn update_particles_removes_at_the_end_of_life_and_updates_the_swapped_one() {
    let mut ending = tagged(2.0, false);
    ending.age = 0.25;
    let mut last = tagged(0.01, false);
    last.age = 0.5;
    let sim = stepped(&physics_emitter(), vec![ending, last], 0.25);
    assert_eq!(sim.particles.len(), 1);
    assert_eq!(sim.particles[0].inv_life, 0.01);
    assert_eq!(sim.particles[0].age, 0.75);
}

/// `UpdateParticles` 0x005523E0 (0x00552400-0x00552438, 0x005524F6): the frame moves on by fps * dt / (rows *
/// columns) with a flipbook type, and not at all with type 0.
#[test]
fn update_particles_moves_the_frame_only_with_a_flipbook_type() {
    let flipbook = |flipbook_type: u32| Emitter {
        flipbook_type,
        flipbook_frames_per_second: 4.0,
        flipbook_rows: 2,
        flipbook_columns: 2,
        ..physics_emitter()
    };
    let sim = stepped(&flipbook(1), vec![tagged(0.01, false)], 0.25);
    assert_eq!(sim.particles[0].frame, 0.25);
    let sim = stepped(&flipbook(0), vec![tagged(0.01, false)], 0.25);
    assert_eq!(sim.particles[0].frame, 0.0);
}

/// `UpdateParticles` 0x005523E0: a survivor is moved by the physics (UpdateFromPhysics 0x00554220, the scene's
/// gravity) and then turned (UpdateOrientation 0x0057C7B0, its spin into its angle).
#[test]
fn update_particles_runs_the_physics_then_the_orientation() {
    let emitter = Emitter {
        gravity_multiplier: 1.0,
        ..physics_emitter()
    };
    let mut p = tagged(0.01, false);
    p.age = 1.0;
    p.spin = 1.0;
    let sim = stepped(&emitter, vec![p], 0.25);
    let p = sim.particles[0];
    assert!(
        (p.position.z + PARTICLE_GRAVITY * 0.25 * 0.25).abs() < 1e-5,
        "{}",
        p.position.z
    );
    assert!((p.body.z + PARTICLE_GRAVITY * 0.25).abs() < 1e-5, "{}", p.body.z);
    assert!((p.angle - 0.25 * std::f32::consts::TAU).abs() < 1e-5, "{}", p.angle);
}

/// `UpdateFromPhysics` 0x00554220 (`PUSH 0x5` at 0x00554243, NX_ACCELERATION): the world acceleration is added to
/// the actor as an acceleration, so its body gains it times the step, whatever the particle's size.
#[test]
fn update_from_physics_adds_the_world_acceleration_as_an_acceleration() {
    let small = accelerated(false, Quat::IDENTITY, 1.0);
    assert_eq!(small.body, Vec3::new(0.5, 0.0, 0.0));
    let large = accelerated(false, Quat::IDENTITY, 4.0);
    assert_eq!(large.body, small.body);
}

/// `UpdateFromPhysics` 0x00554220 adds the node's +0x3D0, which the physics emitter's update fills from +0x3C0
/// turned by the object's orientation for an object-space acceleration (0x00553844-0x0055388E), as it is otherwise.
#[test]
fn update_from_physics_turns_an_object_space_acceleration() {
    let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let turned = accelerated(true, quarter, 1.0);
    assert!(
        (turned.body - Vec3::new(0.0, 0.5, 0.0)).length() < 1e-6,
        "{:?}",
        turned.body
    );
    let world = accelerated(false, quarter, 1.0);
    assert_eq!(world.body, Vec3::new(0.5, 0.0, 0.0));
}

/// `UpdateFromPhysics` 0x00554220 (slot 0x8 at 0x0055425E, `GetTranslationDivW` 0x0053CA70): the particle's place
/// is the actor's, which its body carries: from rest, the step's new body times the step.
#[test]
fn update_from_physics_takes_the_place_from_the_actor() {
    let p = accelerated(false, Quat::IDENTITY, 1.0);
    assert_eq!(p.position, Vec3::new(0.25, 0.0, 0.0));
}

/// `UpdateFromPhysics` 0x00554220 reads back only the pose: the particle's velocity keeps its birth value while the
/// body's changes.
#[test]
fn update_from_physics_leaves_the_velocity_at_its_birth_value() {
    let p = accelerated(false, Quat::IDENTITY, 1.0);
    assert_eq!(p.velocity, Vec3::new(0.0, 0.0, 3.0));
    assert_ne!(p.body, Vec3::ZERO);
}

/// `OnContact` 0x00554280 marks the particle (+0x75, 0x0055428D), and the emitter's next particle update removes it
/// (0x00552482-0x0055248A): a landed physics particle, aged -1 here, is gone after the next step.
#[test]
fn on_contact_a_landed_particle_goes_at_the_next_update() {
    let mut landed = tagged(0.01, true);
    landed.position = Vec3::new(1.0, 2.0, 3.0);
    let sim = stepped(&physics_emitter(), vec![landed, tagged(0.02, false)], STEP);
    assert_eq!(tags_of(&sim), vec![0.02]);
}

/// `OnContact` 0x00554280: a particle touching where it starts lands 0.01 above the touch below its centre, the
/// touch's normal up.
#[test]
fn on_contact_a_start_touch_lands_off_the_touch_below_the_centre() {
    let at = landing(Vec3::new(1.0, 2.0, 3.0), Vec3::Z, 0.5);
    assert_eq!(at, on_contact(Vec3::new(1.0, 2.0, 2.5), Vec3::new(0.0, 0.0, -1.0)));
    assert!((at.z - 2.51).abs() < 1e-6, "{}", at.z);
    assert_eq!((at.x, at.y), (1.0, 2.0));
}

/// `OnContact` 0x00554280: a swept particle lands 0.01 off its touch point along the touch's outward normal.
#[test]
fn on_contact_a_swept_touch_lands_off_the_touch_along_its_normal() {
    let at = landing(Vec3::new(2.0, 0.0, 0.0), Vec3::X, 0.25);
    assert_eq!(at, on_contact(Vec3::new(1.75, 0.0, 0.0), Vec3::new(-1.0, 0.0, 0.0)));
    assert!((at.x - 1.76).abs() < 1e-6, "{}", at.x);
    assert_eq!((at.y, at.z), (0.0, 0.0));
}
