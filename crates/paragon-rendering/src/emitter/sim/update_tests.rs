//! Tests for emitter update gating, motion frames, blueprint spread conversion, life share, and fill visibility.

use super::super::blueprint::{AgeKey, Emitter};
use super::super::fill::{QuadBudget, fill_bounds, sprite_quads};
use super::super::orientation::{Eye, WORLD_AXES};
use super::super::particle::{Particle, life_share};
use super::super::test_frames::{
    Components, UpdateInput, from_rotation_z, from_scale_rotation_translation, from_translation, is_mesh_emitter,
    particle, update,
};
use super::{EmitterSim, Frame, Lcg, Live, NodeFrame, update_runs};
use paragon_math::math::{Quat, Vec3};

fn at(x: f32) -> NodeFrame {
    from_translation(Vec3::new(x, 0.0, 0.0))
}

/// A seen emitter's frame at `now`, nothing to presimulate, emitting.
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

/// Ten births a second, each living ten seconds.
fn emitting() -> Emitter {
    Emitter {
        birth_rate: 10.0,
        life: 10.0,
        ..Emitter::default()
    }
}

/// An emitter carried with its own frame (inheritance 1), born nothing.
fn inheriting() -> Emitter {
    Emitter {
        life: 10.0,
        particle_inheritance: 1,
        ..Emitter::default()
    }
}

/// A still particle at `x` on the x axis, young and long lived.
fn still_at(x: f32) -> Particle {
    Particle {
        position: Vec3::new(x, 0.0, 0.0),
        ..particle(0.0, 0.1)
    }
}

/// One update of `emitter` by `input`, with no scene, unscaled, on a fresh draw state.
fn run(sim: &mut EmitterSim, emitter: &Emitter, input: UpdateInput) {
    update(sim, emitter, input, None, 1.0, &mut Lcg::default(), &Eye::default());
}

/// Update 0x00552CF0: `UpdateMotionFrames(0)` (0x00552D7F) comes after the gate (0x00552D57), so a gated update
/// leaves the previous place, and the next update that runs is born along the whole move since, a draw over 32767
/// of it.
#[test]
fn a_gated_update_keeps_the_place_before() {
    let emitter = emitting();
    let mut sim = EmitterSim::bare(&emitter);
    sim.previous = Some((at(0.0), at(0.0).pose()));
    run(&mut sim, &emitter, input(0.0, 0.5, at(5.0)));
    assert!(sim.particles.is_empty());
    assert_eq!(sim.previous.map(|(p, _)| p.matrix.translation().x), Some(0.0));
    run(&mut sim, &emitter, input(1.0, 0.5, at(10.0)));
    // The first draw of a state of 0 is 38: born 38 / 32767 of the way from 0 to 10.
    assert_eq!(sim.particles.len(), 5);
    let first = sim.particles[0].position.x;
    assert!((first - 10.0 * 38.0 / 32767.0).abs() < 1e-5, "{first}");
    assert_eq!(sim.previous.map(|(p, _)| p.matrix.translation().x), Some(10.0));
}

/// `SetPlaceTeleport` 0x00547940 resets the motion frames outside the update (`UpdateMotionFrames(1)`, 0x00547A96),
/// so a teleport while the update is gated still makes the new place the previous one.
#[test]
fn a_gated_update_takes_a_teleport() {
    let emitter = emitting();
    let mut sim = EmitterSim::bare(&emitter);
    sim.previous = Some((at(0.0), at(0.0).pose()));
    let teleport = UpdateInput {
        teleported: true,
        ..input(0.0, 0.5, at(5.0))
    };
    run(&mut sim, &emitter, teleport);
    assert_eq!(sim.previous.map(|(p, _)| p.matrix.translation().x), Some(5.0));
}

/// Update 0x00552CF0 with (1, -1): the gate (0x00552D57) comes before the presimulation's branch (0x00552D84), so
/// an emitter gated at its presimulation runs none of it, and none later when its opacity rises.
#[test]
fn a_gated_presimulation_is_not_run_later() {
    let emitter = emitting();
    let mut sim = EmitterSim::bare(&emitter);
    let gated = UpdateInput {
        presimulate: 1.0,
        ..input(0.0, 0.0, at(0.0))
    };
    run(&mut sim, &emitter, gated);
    assert!(sim.particles.is_empty());
    let open = UpdateInput {
        presimulate: 1.0,
        ..input(1.0, 0.0, at(0.0))
    };
    run(&mut sim, &emitter, open);
    assert!(sim.particles.is_empty());
    // Not gated, the same emitter is presimulated at its first update.
    let mut sim = EmitterSim::bare(&emitter);
    run(&mut sim, &emitter, open);
    assert!(!sim.particles.is_empty());
}

/// Update 0x00552CF0 through its gate (0x00552D40-0x00552D57): unseen where it is updated only when seen, or at an
/// opacity of 0 or less or a NaN, nothing ages and nothing is born; else the frame's one step runs.
#[test]
fn a_gated_update_neither_ages_nor_births() {
    let aged = |only_seen: bool, seen: bool, opacity: f32| {
        let emitter = Emitter {
            update_only_when_visible: only_seen,
            ..emitting()
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.particles.push(particle(0.0, 0.01));
        let frame = UpdateInput {
            seen,
            ..input(opacity, 0.5, at(0.0))
        };
        run(&mut sim, &emitter, frame);
        (sim.particles[0].age, sim.particles.len())
    };
    assert_eq!(aged(true, false, 1.0), (0.0, 1));
    for opacity in [0.0, -0.5, f32::NAN] {
        assert_eq!(aged(false, true, opacity), (0.0, 1), "opacity {opacity}");
    }
    assert_eq!(aged(true, true, 0.25), (0.5, 6));
    assert_eq!(aged(false, false, 0.25), (0.5, 6));
}

/// UpdateMotionFrames 0x00542440 with no reset (from Update 0x00552D7F): the place before (+0x460) is the one the
/// last update left (0x0054245B), so a step's births are laid along the whole move since it, a draw over 32767 of
/// the way, and the place now is kept for the next.
#[test]
fn update_motion_frames_without_a_reset_spans_the_move_since_the_last_update() {
    let emitter = emitting();
    let mut sim = EmitterSim::bare(&emitter);
    run(&mut sim, &emitter, input(1.0, 0.5, at(0.0)));
    assert_eq!(sim.particles.len(), 5);
    run(&mut sim, &emitter, input(1.0, 0.5, at(10.0)));
    assert_eq!(sim.particles.len(), 10);
    let first = sim.particles[5].position.x;
    assert!((first - 10.0 * 38.0 / 32767.0).abs() < 1e-5, "{first}");
    for p in &sim.particles[5..] {
        assert!((0.0..=10.0).contains(&p.position.x), "{:?}", p.position);
    }
    assert_eq!(
        sim.previous.map(|(p, f)| (p.matrix.translation().x, f.position.x)),
        Some((10.0, 10.0))
    );
}

/// UpdateMotionFrames 0x00542440 with a reset (`SetPlaceTeleport` 0x00547940): the frames before are made the new
/// ones (0x005425A0-0x005425E5), so the step spans no move: every birth is on the new place and nothing is carried.
#[test]
fn update_motion_frames_with_a_reset_spans_no_move_and_carries_nothing() {
    let emitter = Emitter {
        particle_inheritance: 1,
        ..emitting()
    };
    let mut sim = EmitterSim::bare(&emitter);
    sim.previous = Some((at(0.0), at(0.0).pose()));
    sim.particles.push(still_at(1.0));
    let teleport = UpdateInput {
        teleported: true,
        ..input(1.0, 0.5, at(10.0))
    };
    run(&mut sim, &emitter, teleport);
    assert_eq!(sim.particles[0].position.x, 1.0, "not carried");
    assert_eq!(sim.particles.len(), 6);
    for p in &sim.particles[1..] {
        assert_eq!(p.position.x, 10.0);
    }
    // The same move without the teleport carries the particle with the frame.
    let mut sim = EmitterSim::bare(&inheriting());
    sim.previous = Some((at(0.0), at(0.0).pose()));
    sim.particles.push(still_at(1.0));
    run(&mut sim, &inheriting(), input(1.0, 0.5, at(10.0)));
    assert!(
        (sim.particles[0].position.x - 11.0).abs() < 1e-5,
        "{:?}",
        sim.particles[0].position
    );
}

/// An emitter's first update has no frames before it: it takes the ones now, as a reset does, so it is born on its
/// place and carries nothing.
#[test]
fn update_motion_frames_at_the_first_update_takes_the_frames_now() {
    let emitter = Emitter {
        particle_inheritance: 1,
        ..emitting()
    };
    let mut sim = EmitterSim::bare(&emitter);
    sim.particles.push(still_at(1.0));
    run(&mut sim, &emitter, input(1.0, 0.5, at(10.0)));
    assert_eq!(sim.particles[0].position.x, 1.0, "not carried");
    assert_eq!(sim.particles.len(), 6);
    for p in &sim.particles[1..] {
        assert_eq!(p.position.x, 10.0);
    }
    assert_eq!(sim.previous.map(|(p, _)| p.matrix.translation().x), Some(10.0));
}

/// UpdateMotionFrames 0x00542440 keeps the conjugate of the frame's orientation before (`Quaternion::Conjugate`
/// 0x004CBCB0 into +0x4B0), and a particle goes to R_now conj(R_before) (p - place before) + place now: turned back
/// out of the old frame, then into the new.
#[test]
fn update_motion_frames_carries_by_the_conjugate_of_the_orientation_before() {
    let emitter = inheriting();
    let mut sim = EmitterSim::bare(&emitter);
    let turned: NodeFrame = from_rotation_z(std::f32::consts::FRAC_PI_2);
    sim.previous = Some((turned, turned.pose()));
    sim.particles.push(still_at(1.0));
    run(
        &mut sim,
        &emitter,
        UpdateInput {
            emit: false,
            ..input(1.0, 0.5, at(10.0))
        },
    );
    // (1, 0, 0) turned back a quarter about z is (0, -1, 0), then placed at 10.
    let p = sim.particles[0].position;
    assert!((p - Vec3::new(10.0, -1.0, 0.0)).abs().max_element() < 1e-5, "{p:?}");
    assert_eq!(sim.previous.map(|(_, f)| f.orientation), Some(Quat::IDENTITY));
}

/// UpdateMotionFrames 0x00542440, inheritance 1 (0x00542504-0x00542525): the frame is the node's own place (+0x450
/// into +0x470) and orientation (+0x490 into +0x4A0), and no scale of its matrix.
#[test]
fn update_motion_frames_inheritance_1_takes_the_nodes_own_place_and_orientation() {
    let turn = Quat::from_rotation_z(0.5);
    let node: NodeFrame = from_scale_rotation_translation(Vec3::new(2.0, 3.0, 4.0), turn, Vec3::new(3.0, 4.0, 5.0));
    let frame = node.pose();
    assert!(
        (frame.position - Vec3::new(3.0, 4.0, 5.0)).abs().max_element() < 1e-5,
        "{frame:?}"
    );
    assert_eq!(frame.orientation, turn);
}

/// ReadEmitterBlueprint 0x00592C60: the spawn and movement spreads are the file's degrees times the double at
/// 0x00AF14C0 ([`paragon_math::math::angle::RADIANS_PER_DEGREE`]), rounded to a float (FMUL at 0x00593178-0x0059321D); the
/// floats beside them are kept as the file has them.
#[test]
fn read_emitter_blueprint_turns_only_the_spreads_to_radians() {
    let emitter = Emitter {
        spawn_spread_x: 180.0,
        spawn_spread_y: 90.0,
        movement_spread_x: 45.0,
        movement_spread_y: -30.0,
        initial_rotation_speed: 2.0,
        initial_rotation_speed_range: 1.0,
        rotational_acceleration: 3.0,
        inv_movement_spread_update_delay: 4.0,
        ..Default::default()
    };
    let live = Live::of(&emitter);
    let radians = |degrees: f32| (f64::from(degrees) * paragon_math::math::angle::RADIANS_PER_DEGREE) as f32;
    assert_eq!(live.spawn_spread, [radians(180.0), radians(90.0)]);
    assert_eq!(live.movement_spread, [radians(45.0), radians(-30.0)]);
    assert_ne!(live.spawn_spread[0], std::f32::consts::PI, "not pi / 180");
    assert_eq!((live.spin, live.spin_range, live.spin_acceleration), (2.0, 1.0, 3.0));
    assert_eq!(live.movement_delay, 4.0);
}

/// ReadEmitterBlueprint 0x00592C60 (0x00593902-0x00593996): a mesh particle model's name makes a mesh emitter
/// ("ChunkyParticle_" and the name); none, a sprite emitter.
#[test]
fn read_emitter_blueprint_a_mesh_model_name_makes_a_mesh_emitter() {
    let named = Emitter {
        mesh_particle_model: "fx_rock".into(),
        ..Default::default()
    };
    assert!(is_mesh_emitter(&named));
    assert!(!is_mesh_emitter(&Emitter::default()));
}

/// GetPercentLifeElapsed 0x0053F380: an inverse life of exactly -1 gives 0 before the age is looked at
/// (0x0053F387, JNP at 0x0053F391), so a negative age or one long past gives 0 too.
#[test]
fn get_percent_life_elapsed_an_inverse_life_of_minus_1_gives_0() {
    for age in [0.0, 0.5, 5.0, 1000.0, -0.5, f32::NAN] {
        assert_eq!(life_share(&particle(age, -1.0)), 0.0, "age {age}");
    }
}

/// GetPercentLifeElapsed 0x0053F380: an age below 0 gives 1 (JZ at 0x0053F39B to FLD1), whatever the inverse life.
#[test]
fn get_percent_life_elapsed_a_negative_age_gives_1() {
    for inv_life in [0.5, 0.0, -0.5, f32::INFINITY, f32::NAN] {
        assert_eq!(life_share(&particle(-0.25, inv_life)), 1.0, "inverse life {inv_life}");
    }
    assert_eq!(life_share(&particle(-0.0, 0.5)), 0.0, "-0 is not below 0");
}

/// GetPercentLifeElapsed 0x0053F380: an age of 0 or more gives age x inverse life while that is below 1
/// (FMUL at 0x0053F3A0, JP at 0x0053F3AC), a negative share from a negative inverse life included.
#[test]
fn get_percent_life_elapsed_a_share_below_1_is_age_times_inverse_life() {
    assert_eq!(life_share(&particle(0.25, 2.0)), 0.5);
    assert_eq!(life_share(&particle(0.0, 2.0)), 0.0);
    assert_eq!(life_share(&particle(3.0, 0.0)), 0.0);
    assert_eq!(life_share(&particle(2.0, -0.5)), -1.0);
    assert_eq!(life_share(&particle(4.0, -2.0)), -8.0);
}

/// GetPercentLifeElapsed 0x0053F380: a share of 1 or more gives exactly 1 (0x0053F3AE).
#[test]
fn get_percent_life_elapsed_a_share_of_1_or_more_gives_1() {
    assert_eq!(life_share(&particle(2.0, 0.5)), 1.0);
    assert_eq!(life_share(&particle(3.0, 0.5)), 1.0);
    assert_eq!(life_share(&particle(1.0, f32::INFINITY)), 1.0);
}

/// GetPercentLifeElapsed 0x0053F380: a share that is not a number compares unordered at 0x0053F3A9 and is
/// returned as it is (JP at 0x0053F3AC), not held at 1.
#[test]
fn get_percent_life_elapsed_a_nan_share_is_returned_as_nan() {
    assert!(life_share(&particle(0.0, f32::INFINITY)).is_nan(), "0 x infinity");
    assert!(life_share(&particle(f32::NAN, 0.5)).is_nan(), "a NaN age");
}

/// GetPercentLifeElapsed 0x0053F380: a NaN inverse life is not the -1 sentinel (unordered, the JNP at 0x0053F391
/// is not taken): a negative age gives 1, any other age a NaN share.
#[test]
fn get_percent_life_elapsed_a_nan_inverse_life_is_not_the_sentinel() {
    assert_eq!(life_share(&particle(-0.25, f32::NAN)), 1.0);
    assert!(life_share(&particle(0.0, f32::NAN)).is_nan());
    assert!(life_share(&particle(0.5, f32::NAN)).is_nan());
}

/// `update_runs` through the gate (0x00552D40-0x00552D57): (only when seen, seen, opacity, runs).
#[test]
fn update_runs_through_the_gate() {
    for (only_seen, seen, opacity, runs) in [
        // 0x00552D44-0x00552D46: limited to updates when seen and not seen, the update runs nothing.
        (true, false, 1.0, false),
        (true, true, 1.0, true),
        // 0x00552D4C-0x00552D57: an opacity of 0 or less, or a NaN, runs nothing, even when seen.
        (false, true, 0.0, false),
        (false, true, -0.5, false),
        (false, true, f32::NAN, false),
        (true, true, 0.0, false),
        (true, true, -0.5, false),
        (true, true, f32::NAN, false),
        (false, true, 0.01, true),
        // 0x00552D40-0x00552D57: not limited to updates when seen, it runs whether or not it is seen.
        (false, false, 1.0, true),
    ] {
        assert_eq!(
            update_runs(only_seen, seen, opacity),
            runs,
            "{only_seen} {seen} {opacity}"
        );
    }
}

/// Fused sprite fill produces the exact same quads and bounds as separate `sprite_quads` + `fill_bounds`, and a
/// distance-hidden emitter still consumes its pool budget and updates its bounds while returning `None`.
#[test]
fn emitter_sim_fill_matches_quads_and_bounds_for_shown_and_hidden() {
    let emitter = Emitter {
        life: 1.0,
        age_map_scale_x_multiplier: 1.0,
        age_map_scale_y_multiplier: 1.0,
        age_map_colour_multiplier: [1.0; 4],
        age_map: vec![AgeKey {
            life_elapsed: 0.0,
            scale_x: 0.5,
            scale_y: 2.0,
            colour: [0.5, 0.25, 1.0, 0.8],
        }],
        ..Default::default()
    };
    let make_sim = || {
        let mut sim = EmitterSim::bare(&emitter);
        sim.particles = vec![
            Particle {
                position: Vec3::new(1.0, 0.0, 0.0),
                inv_life: 1.0,
                size: 1.0,
                axes: WORLD_AXES,
                ..Particle::default()
            },
            Particle {
                position: Vec3::new(4.0, 1.0, 0.0),
                inv_life: 1.0,
                size: 1.0,
                axes: WORLD_AXES,
                ..Particle::default()
            },
        ];
        sim
    };
    let frame = Frame {
        step: 0.0,
        real_seconds: 0.0,
        physics_seconds: 0.0,
        node: NodeFrame::default(),
        carrier: NodeFrame::default().pose(),
        orientation: Quat::IDENTITY,
        target: None,
        emit: true,
        seen: true,
        opacity: 0.5,
        teleported: false,
        presimulate: 0.0,
        eye: Eye::default(),
        scale: 3.0,
    };

    // Shown: matches sprite_quads + fill_bounds identically.
    let mut fused = make_sim();
    let mut budget = QuadBudget::default();
    let got = fused.fill(&emitter, &frame, &mut budget).expect("shown quads");
    let mut reference = make_sim();
    let want_quads = sprite_quads(&reference, &emitter, frame.scale, frame.opacity, false);
    fill_bounds(&mut reference, &emitter, frame.scale, false, 2);
    assert_eq!(got, want_quads);
    assert_eq!(fused.bounds, reference.bounds);
    assert_eq!(budget.requested, [2, 0]);

    // Hidden by distance fade: returns None, still charges pool budget and updates bounds.
    let mut hidden = make_sim();
    hidden.fade.hidden = true;
    let mut hidden_budget = QuadBudget::default();
    assert_eq!(hidden.fill(&emitter, &frame, &mut hidden_budget), None);
    assert_eq!(hidden_budget.requested, [2, 0]);
    assert_eq!(hidden_budget.used, [2, 0]);
    assert_eq!(hidden.bounds, reference.bounds);
}

/// RandomUnitFloat 0x0053DEF0 and RandomBelow 0x0053DF70 use Random15 on the zero-initialized particle state.
#[test]
fn geometry_proof_particle_first_draw_starts_from_zero() {
    assert_eq!(Lcg::default().raw(), 38);
}
