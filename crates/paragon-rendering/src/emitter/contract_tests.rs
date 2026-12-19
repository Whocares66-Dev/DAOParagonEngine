//! The emitters' contract (the area's page, part 5): what a player sees of them over more than a frame, asked at the
//! area's boundary, the host's calls ([`EmitterSim::update`], [`EmitterSim::fill`], the burst's arming, the weapon
//! trail's switch and update). Counts, orders and thresholds are exact; continuous values to a tolerance. The exe's
//! draw sequences are not reproducible, so each case is set up so that its draws do not matter (no ranges, no spreads).

use super::blueprint::{AgeKey, Emitter, Splat};
use super::fill::QuadBudget;
use super::orientation::Eye;
use super::particle::Particle;
use super::sim::{EmitterSim, Frame, Lcg, NodeFrame, ParticleScene, Pose};
use super::test_frames::from_translation;
use crate::visual_effect::clip::trigger_emitter_burst;
use crate::weapon_trail::WeaponTrail;
use paragon_math::math::{Quat, Vec3};

/// A camera at the origin looking along -y, z up.
const EYE: Eye = Eye {
    at: Vec3::new(0.0, 0.0, 0.0),
    forward: Vec3::new(0.0, -1.0, 0.0),
    up: Vec3::new(0.0, 0.0, 1.0),
    right: Vec3::new(1.0, 0.0, 0.0),
};

/// A seen, opaque, emitting Object's frame of `dt` seconds with its node at the origin.
fn frame(dt: f32) -> Frame {
    Frame {
        step: dt,
        real_seconds: dt,
        physics_seconds: dt,
        node: NodeFrame::default(),
        carrier: Pose::default(),
        orientation: Quat::IDENTITY,
        target: None,
        emit: true,
        seen: true,
        opacity: 1.0,
        teleported: false,
        presimulate: 0.0,
        eye: EYE,
        scale: 1.0,
    }
}

/// The frame with its node (and its carrying frame) at `x` on the x axis.
fn at_x(dt: f32, x: f32) -> Frame {
    let node: NodeFrame = from_translation(Vec3::new(x, 0.0, 0.0));
    Frame {
        node,
        carrier: node.pose(),
        ..frame(dt)
    }
}

/// An emitter and its host's draws, as the scene runs it.
struct Running {
    emitter: Emitter,
    sim: EmitterSim,
    random: Lcg,
}

impl Running {
    fn new(emitter: Emitter) -> Self {
        Self {
            sim: EmitterSim::bare(&emitter),
            emitter,
            random: Lcg::default(),
        }
    }

    /// One frame's update; gives how many more particles it holds after it (its births, where none died).
    fn update(&mut self, frame: Frame) -> usize {
        self.update_in(frame, None)
    }

    fn update_in(&mut self, frame: Frame, scene: Option<&dyn ParticleScene>) -> usize {
        let before = self.sim.particles().len();
        self.sim.update(&self.emitter, &frame, scene, &mut self.random);
        self.sim.particles().len().saturating_sub(before)
    }

    fn particles(&self) -> &[Particle] {
        self.sim.particles()
    }
}

/// A continuous emitter of `rate` a second and no range, its particles living long.
fn continuous(rate: f32) -> Emitter {
    Emitter {
        birth_rate: rate,
        life: 100.0,
        ..Emitter::default()
    }
}

/// A burst emitter of `count` and no range, its particles living `life` seconds.
fn burst(count: f32, life: f32) -> Emitter {
    Emitter {
        kind: 1,
        birth_rate: count,
        life,
        ..Emitter::default()
    }
}

fn near(a: Vec3, b: Vec3) -> bool {
    (a - b).length() < 1e-5
}

/// Property 1 (0x0053EC80): with no range, a birth comes when the carry times the rate reaches a whole one, and the
/// carry is then cleared whole: at 30 steps a second a rate of 7 bears at every fifth step (the carry's 7/6 losing its
/// sixth), six a second, not seven.
#[test]
fn a_continuous_emitter_bears_when_its_carry_reaches_a_whole_birth_and_drops_the_rest() {
    let mut running = Running::new(continuous(7.0));
    let births: Vec<usize> = (0..10).map(|_| running.update(frame(1.0 / 30.0))).collect();
    assert_eq!(births, [0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);
}

/// Property 1 (0x0053EC80): with a range, `(rate + signed * range) * dt` truncated is borne each step at 1 or more.
#[test]
fn a_ranged_emitter_bears_its_drawn_rate_times_the_step_truncated() {
    let mut running = Running::new(Emitter {
        birth_rate_range: 1.0,
        ..continuous(95.0)
    });
    // (95 +- 1) / 30 lies within 3.13 and 3.2: three a step, whatever the draw.
    for _ in 0..4 {
        assert_eq!(running.update(frame(1.0 / 30.0)), 3);
    }
}

/// Property 1 (0x0053EC80): per metre, the carry gains the distance moved and keeps the remainder: at 2 a metre, moves
/// of 1.25 m bear 2, then 3.
#[test]
fn a_per_metre_emitter_bears_by_the_distance_and_keeps_the_remainder() {
    let mut running = Running::new(Emitter {
        birth_rate_per_meter: true,
        ..continuous(2.0)
    });
    assert_eq!(running.update(at_x(0.1, 0.0)), 0);
    assert_eq!(running.update(at_x(0.1, 1.25)), 2);
    assert_eq!(running.update(at_x(0.1, 2.5)), 3);
    assert_eq!(running.update(at_x(0.1, 2.5)), 0, "no move, no births");
}

/// Property 1 (0x0053EC80): a rate not above 0 bears nothing.
#[test]
fn a_rate_not_above_zero_bears_nothing() {
    for rate in [0.0, -5.0] {
        let mut running = Running::new(continuous(rate));
        for _ in 0..10 {
            assert_eq!(running.update(frame(0.5)), 0);
        }
    }
}

/// Property 2 (0x00549800, 0x0053EC80): an event naming a burst emitter (case ignored; an empty name every one) arms
/// it, and it bears `trunc(rate)` once, at its next update; an emitter of another type is not armed.
#[test]
fn a_burst_event_arms_the_named_burst_emitters_which_bear_once() {
    let emitters = [(1, "Sparks"), (0, "sparks"), (1, "smoke")];
    assert_eq!(
        trigger_emitter_burst(emitters.into_iter().enumerate(), "SPARKS").collect::<Vec<_>>(),
        [0]
    );
    assert_eq!(
        trigger_emitter_burst(emitters.into_iter().enumerate(), "").collect::<Vec<_>>(),
        [0, 2]
    );
    let mut running = Running::new(burst(5.7, 10.0));
    assert_eq!(running.update(frame(0.1)), 0, "unarmed");
    running.sim.arm_burst();
    assert_eq!(running.update(frame(0.1)), 5);
    assert_eq!(running.update(frame(0.1)), 0, "once");
}

/// Property 2 (0x00552CF0 reads the count unsigned): a burst whose range takes its count below 0 bears until full.
#[test]
fn a_negative_burst_bears_until_the_emitter_is_full() {
    let mut running = Running::new(Emitter {
        birth_rate_range: 0.0,
        ..burst(-3.0, 10.0)
    });
    running.sim.arm_burst();
    running.update(frame(0.1));
    assert_eq!(running.particles().len(), 256);
}

/// Property 3 (0x00552CF0): without the Object's emit bit a sprite emitter bears nothing and draws nothing, while its
/// particles still age; a burst stays armed.
#[test]
fn without_the_emit_bit_nothing_is_born_or_drawn_but_the_living_age() {
    let mut running = Running::new(burst(3.0, 10.0));
    running.sim.arm_burst();
    running.update(frame(0.1));
    running.sim.arm_burst();
    let silent = Frame {
        emit: false,
        ..frame(0.25)
    };
    assert_eq!(running.update(silent), 0);
    assert_eq!(running.particles().len(), 3);
    assert!(running.particles().iter().all(|p| (p.age - 0.25).abs() < 1e-6));
    assert!(running.sim.is_armed(), "the count is never reached");
    assert!(
        running
            .sim
            .fill(&running.emitter, &silent, &mut QuadBudget::default())
            .is_none()
    );
}

/// Property 3 (0x00552CF0, 0x0055349C, 0x0055348D): gated or silent, the carry restarts from 0, so after the emitter
/// is let through again its first birth waits the whole interval.
#[test]
fn a_gated_or_silent_update_restarts_the_carry() {
    for stop in [
        Frame {
            emit: false,
            ..frame(0.04)
        },
        Frame {
            opacity: 0.0,
            ..frame(0.04)
        },
    ] {
        let mut running = Running::new(continuous(10.0));
        // 0.04 s a step at 10 a second: a birth at the third step's carry of 0.12.
        assert_eq!(running.update(frame(0.04)), 0);
        assert_eq!(running.update(frame(0.04)), 0);
        running.update(stop);
        assert_eq!(running.update(frame(0.04)), 0, "the carry of 0.08 is gone");
        assert_eq!(running.update(frame(0.04)), 0);
        assert_eq!(running.update(frame(0.04)), 1);
    }
}

/// Property 3 (0x00552D40-0x00552D57): with no opacity, or updated only when seen and not seen, nothing ages, moves or
/// is born.
#[test]
fn a_gated_emitter_neither_ages_nor_bears() {
    for (only_when_seen, gate) in [
        (
            false,
            Frame {
                opacity: 0.0,
                ..frame(0.25)
            },
        ),
        (
            true,
            Frame {
                seen: false,
                ..frame(0.25)
            },
        ),
    ] {
        let mut running = Running::new(Emitter {
            update_only_when_visible: only_when_seen,
            ..burst(2.0, 10.0)
        });
        running.sim.arm_burst();
        running.update(frame(0.1));
        running.sim.arm_burst();
        running.update(gate);
        assert_eq!(running.particles().len(), 2);
        assert!(running.particles().iter().all(|p| p.age == 0.0));
    }
}

/// Property 3 (0x00583F80): a mesh emitter ignores the opacity, the visibility and the emit bit.
#[test]
fn a_mesh_emitter_ignores_every_gate() {
    let mut running = Running::new(Emitter {
        mesh_particle_model: "fx_rock".into(),
        update_only_when_visible: true,
        ..burst(2.0, 10.0)
    });
    running.sim.arm_burst();
    let gated = Frame {
        opacity: 0.0,
        seen: false,
        emit: false,
        ..frame(0.1)
    };
    assert_eq!(running.update(gated), 2);
}

/// Property 4 (0x00552AF0, 0x005528E0): a particle of life 1 is 0 old through its birth step and goes at the first
/// step its age reaches 1.
#[test]
fn a_particle_lives_its_life_from_the_step_after_its_birth() {
    let mut running = Running::new(burst(1.0, 1.0));
    running.sim.arm_burst();
    running.update(frame(0.25));
    assert_eq!(running.particles()[0].age, 0.0);
    for age in [0.25, 0.5, 0.75] {
        running.update(frame(0.25));
        assert_eq!(running.particles()[0].age, age);
    }
    running.update(frame(0.25));
    assert!(running.particles().is_empty());
}

/// Property 4 (0x00552AFE, 0x00584AC9): an emitter holds at most 256 particles, a ribbon 255.
#[test]
fn an_emitter_holds_at_most_256_and_a_ribbon_255() {
    for (linked, most) in [(false, 256), (true, 255)] {
        let mut running = Running::new(Emitter {
            link_particles_together: linked,
            ..burst(300.0, 10.0)
        });
        running.sim.arm_burst();
        running.update(frame(0.1));
        assert_eq!(running.particles().len(), most);
    }
}

/// One particle born still at the origin, moving `speed` up its node's z, then the frame of its first step.
fn launched(emitter: Emitter, speed: f32) -> Running {
    let mut running = Running::new(Emitter {
        initial_speed: speed,
        ..emitter
    });
    running.sim.arm_burst();
    running.update(frame(0.1));
    running
}

/// Property 5 (0x0057BF30): after a step `v' = v (1 + a dt) + W dt`; the position gains `(v' + (0.5 a dt v + 0.5 W dt)
/// dt) dt`, and on z the fall `-4.9 g (age² - (age - dt)²)`, which never enters the velocity.
#[test]
fn a_particle_moves_by_its_accelerations_and_falls_by_gravity() {
    let mut running = launched(
        Emitter {
            acceleration: 0.5,
            world_axis_acceleration: [1.0, 0.0, 0.0],
            gravity_multiplier: 1.0,
            ..burst(1.0, 10.0)
        },
        2.0,
    );
    running.update(frame(0.1));
    let p = running.particles()[0];
    assert!(near(p.velocity, Vec3::new(0.1, 0.0, 2.1)), "{:?}", p.velocity);
    // (0.1 + 0.005) 0.1 across; (2.1 + 0.005) 0.1 - 4.9 x 0.01 up.
    assert!(near(p.position, Vec3::new(0.0105, 0.0, 0.1615)), "{:?}", p.position);
}

/// Property 5 (0x0057C15D-0x0057C31E): a target of radius -1 pulls the position by the attraction times dt, the
/// velocity untouched; one that kills marks a particle nearer than its step, which goes at the next.
#[test]
fn a_target_pulls_and_one_that_kills_takes_a_particle_that_reaches_it() {
    let mut running = launched(
        Emitter {
            target_attraction: 1.0,
            target_radius: -1.0,
            ..burst(1.0, 10.0)
        },
        0.0,
    );
    running.update(Frame {
        target: Some(Vec3::new(10.0, 0.0, 0.0)),
        ..frame(0.5)
    });
    let p = running.particles()[0];
    assert!(near(p.position, Vec3::new(0.5, 0.0, 0.0)), "{:?}", p.position);
    assert_eq!(p.velocity, Vec3::ZERO);

    let mut running = launched(
        Emitter {
            kill_particle_when_target_hit: true,
            ..burst(1.0, 10.0)
        },
        4.0,
    );
    let aim = Frame {
        target: Some(Vec3::new(0.0, 0.0, 5.0)),
        ..frame(0.5)
    };
    running.update(aim);
    assert_eq!(running.particles().len(), 1, "3 m short at a step of 2 m: not yet");
    running.update(aim);
    assert_eq!(running.particles().len(), 1, "1 m short: marked");
    running.update(aim);
    assert!(running.particles().is_empty());
}

/// Property 6 (0x00552CF0, 0x0053F980): with no spawn volume or binding, a birth lies on the node's path since its last
/// update; after a teleport no birth lies along the jump.
#[test]
fn births_lie_on_the_nodes_path_but_never_along_a_teleport() {
    let mut running = Running::new(continuous(100.0));
    running.update(at_x(0.1, 0.0));
    assert_eq!(running.update(at_x(0.1, 1.0)), 10);
    let young: Vec<_> = running.particles().iter().filter(|p| p.age == 0.0).collect();
    assert_eq!(young.len(), 10);
    assert!(young.iter().any(|p| 0.0 < p.position.x && p.position.x < 1.0));
    for p in young {
        assert!((0.0..=1.0).contains(&p.position.x) && p.position.y == 0.0 && p.position.z == 0.0);
    }
    let mut running = Running::new(continuous(100.0));
    running.update(at_x(0.1, 0.0));
    running.update(Frame {
        teleported: true,
        ..at_x(0.1, 5.0)
    });
    let young: Vec<&Particle> = running.particles().iter().filter(|p| p.age == 0.0).collect();
    assert_eq!(young.len(), 10);
    assert!(young.iter().all(|p| p.position == Vec3::new(5.0, 0.0, 0.0)));
}

/// Property 7 (0x0057BF30, 0x0053F980): an emitter inheriting its node keeps its live particles in place relative to
/// it as it moves; with inherit-velocity they are not carried, and a birth gains the frame's velocity.
#[test]
fn particles_are_carried_with_their_frame_or_born_with_its_velocity() {
    let mut running = Running::new(Emitter {
        particle_inheritance: 1,
        ..burst(1.0, 10.0)
    });
    running.sim.arm_burst();
    running.update(at_x(0.5, 0.0));
    running.update(at_x(0.5, 1.0));
    assert!(near(running.particles()[0].position, Vec3::new(1.0, 0.0, 0.0)));

    let mut running = Running::new(Emitter {
        particle_inheritance: 1,
        inherit_velocity_instead_of_pos: true,
        ..burst(1.0, 10.0)
    });
    running.update(at_x(0.5, 0.0));
    running.sim.arm_burst();
    running.update(at_x(0.5, 1.0));
    let p = running.particles()[0];
    assert!(near(p.velocity, Vec3::new(2.0, 0.0, 0.0)), "{:?}", p.velocity);
    running.update(at_x(0.5, 3.0));
    assert!(
        running.particles()[0].position.x <= 2.0,
        "not carried by the frame's jump"
    );

    // InheritVelocityInsteadOfPos divides by `g_graphics->frameSeconds` (`real_seconds`), not animation `step`.
    let mut scaled = Running::new(Emitter {
        particle_inheritance: 1,
        inherit_velocity_instead_of_pos: true,
        ..burst(1.0, 10.0)
    });
    scaled.update(at_x(0.5, 0.0));
    scaled.sim.arm_burst();
    scaled.update(Frame {
        step: 0.5,
        real_seconds: 0.25,
        ..at_x(0.5, 1.0)
    });
    assert!(
        near(scaled.particles()[0].velocity, Vec3::new(4.0, 0.0, 0.0)),
        "{:?}",
        scaled.particles()[0].velocity
    );
}

/// Property 8 (0x00548320, 0x00552CF0): a model with a presimulate time has run `max(1, trunc(T / 0.0666))` steps of
/// 0.0666 s before its first frame: at 10 a second, 0.2 s is three steps, the second bearing one, aged one step.
#[test]
fn a_presimulated_emitter_starts_already_running() {
    let mut running = Running::new(continuous(10.0));
    running.update(Frame {
        presimulate: 0.2,
        ..frame(0.0)
    });
    assert_eq!(running.particles().len(), 1);
    assert!((running.particles()[0].age - 0.0666).abs() < 1e-6);
    let mut bare = Running::new(continuous(10.0));
    bare.update(frame(0.0));
    assert!(bare.particles().is_empty());
}

/// Property 9 (0x00552CF0 has no test of the step; 0x0057C7B0): at a step of no time nothing ages or moves, but a
/// camera-facing particle turns to a camera turned meanwhile, and an armed burst is born.
#[test]
fn a_paused_step_turns_the_particles_and_bears_a_burst() {
    let mut running = Running::new(burst(1.0, 10.0));
    running.sim.arm_burst();
    running.update(frame(0.1));
    let turned = Eye {
        forward: Vec3::new(0.0, 0.0, -1.0),
        up: Vec3::new(0.0, 1.0, 0.0),
        ..EYE
    };
    running.sim.arm_burst();
    let born = running.update(Frame {
        eye: turned,
        ..frame(0.0)
    });
    assert_eq!(born, 1, "the burst is born");
    let first = running.particles()[0];
    assert_eq!(first.age, 0.0);
    assert_eq!(first.axes.a, -turned.up, "facing the turned camera");
}

/// A level of flat ground at z = 0.
struct Floor;

impl ParticleScene for Floor {
    fn particle_sweep(&self, from: Vec3, to: Vec3, radius: f32) -> Option<(Vec3, Vec3)> {
        (to.z - radius <= 0.0 && from.z - radius > 0.0).then(|| (Vec3::new(to.x, to.y, radius), Vec3::Z))
    }

    fn particle_touches(&self, at: Vec3, radius: f32) -> bool {
        at.z - radius <= 0.0
    }

    fn splat_ground(&self, _at: Vec3) -> Option<f32> {
        Some(0.0)
    }
}

/// Property 10 (0x00554280, 0x005405E0, 0x00562B40): a physics particle that can splat and touches the world goes and
/// leaves a splat, at most five to an emitter.
#[test]
fn a_landing_physics_particle_leaves_a_splat_up_to_the_pools_five() {
    let splat = Splat {
        width: 1.0,
        height: 1.0,
        samples_width: 2,
        samples_height: 2,
        life: 10.0,
        age_map: vec![AgeKey {
            life_elapsed: 0.0,
            colour: [1.0; 4],
            ..AgeKey::default()
        }],
        ..Splat::default()
    };
    let emitter = Emitter {
        is_physics_emitter: true,
        can_particles_splat: true,
        splat_width: 1.0,
        splat: Some(splat),
        gravity_multiplier: 1.0,
        ..burst(6.0, 100.0)
    };
    let mut running = Running::new(emitter);
    running.sim.arm_burst();
    let high = Frame {
        node: from_translation(Vec3::new(0.0, 0.0, 1.0)),
        ..frame(0.1)
    };
    running.update_in(high, Some(&Floor));
    assert_eq!(running.particles().len(), 6);
    for _ in 0..30 {
        running.update_in(high, Some(&Floor));
    }
    assert!(running.particles().is_empty());
    assert_eq!(running.sim.splats().len(), 5);
}

/// Whenever the physics scene takes no substep in a frame, a physics particle's body shall stay where it is; it shall
/// move on the frame the scene steps. [PhysicsScene::Simulate 0x0082CCC0 under the fixed 1/30 s substep of
/// PhysicsScene's constructor 0x0082DA80; UpdateFromPhysics 0x00554220]
#[test]
fn a_physics_particle_moves_only_on_the_scenes_substeps() {
    let emitter = Emitter {
        is_physics_emitter: true,
        gravity_multiplier: 1.0,
        ..burst(1.0, 100.0)
    };
    let mut running = Running::new(emitter);
    running.sim.arm_burst();
    let still = Frame {
        physics_seconds: 0.0,
        ..frame(0.1)
    };
    let places = |running: &Running| running.particles().iter().map(|p| p.position).collect::<Vec<_>>();
    running.update(still);
    let born = places(&running);
    assert_eq!(born.len(), 1);
    running.update(still);
    assert_eq!(places(&running), born, "no substep: the body stands");
    running.update(frame(0.1));
    assert_ne!(places(&running), born, "the scene's substep moves it");
}

/// Property 11 (0x005B0F60): a trail switched on is at the blade at its next draw, then follows it `trunc(dt * 120)`
/// segments a frame; switched off it closes onto the blade and is gone after one second; a switch to the state it has
/// changes nothing.
#[test]
fn a_weapon_trail_starts_at_the_blade_follows_it_and_fades_in_a_second() {
    let mut trail = WeaponTrail::new(0.5, 1.0);
    assert_eq!(trail.entries().len(), 60);
    let blade = |x: f32| (Vec3::new(x, 0.0, 0.0), Vec3::new(x, 0.0, 1.0));
    trail.switch(true, false);
    let (a, b) = blade(5.0);
    trail.update(a, b, Quat::IDENTITY, 0.016);
    assert!(
        trail.entries().iter().all(|e| *e == [a, b]),
        "no strip from where the blade was"
    );
    let (a2, b2) = blade(6.0);
    trail.update(a2, b2, Quat::IDENTITY, 0.025);
    assert_eq!(trail.entries()[0], [a2, b2]);
    assert_eq!(trail.entries()[3], [a, b], "three segments shifted in");
    trail.switch(false, false);
    trail.switch(false, false);
    for _ in 0..9 {
        trail.update(a2, b2, Quat::IDENTITY, 0.1);
        assert!(trail.drawn_now());
    }
    trail.update(a2, b2, Quat::IDENTITY, 0.1);
    assert!(!trail.drawn_now());
}

/// Property 12 (0x00562570, 0x00562500, 0x00562560): over the plain pool's 16,383 quads the emitters are served in turn
/// until one does not fit; the share is then `capacity * 100 / asked`, every asking emitter counted, unseen ones too,
/// and from the next frame each draws its first `share * count / 100` particles.
#[test]
fn over_budget_every_asking_emitter_is_counted_and_each_draws_its_share() {
    let emitter = Emitter {
        update_only_when_visible: true,
        ..burst(256.0, 100.0)
    };
    let mut sims: Vec<EmitterSim> = (0..70).map(|_| EmitterSim::bare(&emitter)).collect();
    let mut random = Lcg::default();
    for sim in &mut sims {
        sim.arm_burst();
        sim.update(&emitter, &frame(0.1), None, &mut random);
        assert_eq!(sim.particles().len(), 256);
    }
    // Sixty seen, ten unseen: an unseen emitter is not updated, but asks the pool all the same.
    let seen = |i: usize| Frame {
        seen: i < 60,
        ..frame(0.1)
    };
    let mut budget = QuadBudget::default();
    let mut drawn = Vec::new();
    for _frame in 0..2 {
        budget.next_frame();
        drawn = sims
            .iter_mut()
            .enumerate()
            .map(|(i, sim)| sim.fill(&emitter, &seen(i), &mut budget).map_or(0, |q| q.len()))
            .collect();
    }
    // 16383 * 100 / (70 * 256) = 91: 256 * 91 / 100 = 232 each.
    assert!(drawn[..60].iter().all(|&n| n == 232), "{drawn:?}");
    assert!(drawn[60..].iter().all(|&n| n == 0), "asked, not drawn");
}

/// Property 12: at or under the pool, every live particle is drawn.
#[test]
fn under_budget_every_particle_is_drawn() {
    let emitter = burst(100.0, 100.0);
    let mut sim = EmitterSim::bare(&emitter);
    sim.arm_burst();
    sim.update(&emitter, &frame(0.1), None, &mut Lcg::default());
    let mut budget = QuadBudget::default();
    budget.next_frame();
    assert_eq!(sim.fill(&emitter, &frame(0.1), &mut budget).map(|q| q.len()), Some(100));
}

/// While a mesh particle with a flipbook lives, its flipbook shall advance by the frame's real seconds, whatever the
/// Object's own step of animation time; a sprite's shall advance by that step. [ObjectNodeEmitterMesh::Update
/// 0x00583F80: 0x00584300-0x00584315; UpdateParticles 0x005528E0: 0x0055290D-0x0055293A]
#[test]
fn a_mesh_particles_flipbook_runs_on_the_frames_real_seconds() {
    // A flipbook of 2 by 2 cells at 8 frames a second, one particle alive, the Object's animation held (a step of 0)
    // through a real frame of a quarter second.
    let flipbook = Emitter {
        flipbook_type: 1,
        flipbook_frames_per_second: 8.0,
        flipbook_rows: 2,
        flipbook_columns: 2,
        birth_rate: 30.0,
        life: 100.0,
        ..Emitter::default()
    };
    let held = Frame {
        real_seconds: 0.25,
        ..frame(0.0)
    };
    let advance = |emitter: Emitter| {
        let mut running = Running::new(emitter);
        for _ in 0..3 {
            running.update(frame(0.1));
        }
        let before = running.particles()[0].frame;
        running.update(held);
        running.particles()[0].frame - before
    };
    let mesh = advance(Emitter {
        mesh_particle_model: "chunk.mmh".to_owned(),
        ..flipbook.clone()
    });
    assert!((mesh - 0.5).abs() < 1e-6, "{mesh}");
    assert_eq!(advance(flipbook), 0.0);
}

/// While an Object does not emit, a sprite emitter of an effect with a presimulate time shall not be presimulated: it
/// starts bare, where the same emitter of an emitting Object starts with the particles of its presimulated time.
/// [Object::PresimulateEmitters 0x00548320; Update 0x00552CF0: the emit bit's test in every step]
#[test]
fn an_emitter_whose_object_does_not_emit_is_not_presimulated() {
    let steady = Emitter {
        birth_rate: 30.0,
        life: 10.0,
        ..Emitter::default()
    };
    let started = |emit: bool| {
        let mut running = Running::new(steady.clone());
        running.update(Frame {
            presimulate: 1.0,
            emit,
            ..frame(0.0)
        });
        running.particles().len()
    };
    assert!(started(true) > 0);
    assert_eq!(started(false), 0);
}
