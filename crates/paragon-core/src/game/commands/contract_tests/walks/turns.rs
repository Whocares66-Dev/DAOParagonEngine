//! The requirements of the turns.

use super::*;

// The turns.

/// When a turn command starts on a creature facing elsewhere, the turn shall immediately hand the body its command's
/// vector 0 as the way to turn, the command staying under way. [TurnStart 0x00742200 (sub-action 42 on a copy of the
/// command's data), TurnToward 0x007A51F0]
#[test]
fn a_turn_hands_the_body_its_commands_vector_0_and_stays_under_way() {
    // (case, the command's vectors, the way handed)
    let cases = [
        ("one vector", vec![Vec3::X], Vec3::X),
        ("vector 0 of two", vec![-Vec3::X, Vec3::X], -Vec3::X),
    ];
    for (case, vectors, way) in cases {
        let (mut w, c) = turning_to(vectors);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert_eq!(host.controller.turning, Some(way), "{case}");
        assert_eq!(w.under_way(c).map(|q| q.kind), Some(TURN), "{case}");
        assert!(!w.finished(c), "{case}");
        assert!(completes(&mut w, c).is_empty(), "{case}");
    }
    // On the stage, a drawn creature: the way handed, the facing left to its own update.
    let mut s = Stage::new();
    let c = s.creature(Vec3::ZERO);
    let way = way(QUARTER);
    let before = off(&s, c, way);
    turn(&mut s, c, QUARTER);
    s.frames(3);
    assert_eq!(s.bodies[&c].controller.turning, Some(way));
    assert_eq!(off(&s, c, way), before, "drawn: not turned by the turn's runs");
    assert_eq!(s.current(c), TURN);
}

/// When a creature that is not drawn turns, the turn's own runs shall bring it round until it faces within a degree of
/// the way, and the command shall then end with success. [TurnToward 0x007A534A to 0x007A53E2]
#[test]
fn a_creature_not_drawn_is_brought_round_by_the_turns_own_runs() {
    /// The most frames the turn takes.
    const MOST_TURN_FRAMES: usize = 200;
    let mut s = Stage::new();
    let c = s.creature(Vec3::ZERO);
    crate::world::objects::scene::set_visible(
        &mut crate::scripting::delivery::functions(&mut s.w).game,
        c,
        false,
        0.0,
        0.0,
    );
    let way = way(QUARTER);
    assert!(off(&s, c, way) > TURN_TOWARD_DONE, "fixture: facing elsewhere");
    turn(&mut s, c, QUARTER);
    for _ in 0..MOST_TURN_FRAMES {
        s.frame(FRAME_MS);
        if s.current(c) == 0 {
            break;
        }
    }
    assert!(off(&s, c, way) <= TURN_TOWARD_DONE);
    assert_eq!(s.completes(c), [(TURN, SUCCESSFUL)]);
}

/// When a turn first runs with its creature within a degree of its way, the turn shall immediately answer done with
/// nothing asked of the body, so its command ends with success at the owner's next step. [TurnToward 0x007A52D3,
/// RunCurrentCommand 0x0073CB60, StepCommands 0x0073D320]
#[test]
fn a_turn_to_the_way_already_faced_is_over_at_the_next_step() {
    // A CommandTurn to the way faced.
    let mut s = Stage::new();
    let c = s.creature(Vec3::ZERO);
    let way = way(QUARTER);
    s.bodies.get_mut(&c).unwrap().controller.orientation = way;
    turn(&mut s, c, QUARTER);
    s.frame(FRAME_MS);
    assert_eq!(s.current(c), TURN, "under way for the step that started it");
    assert_eq!(s.bodies[&c].controller.turning, None, "nothing asked of the body");
    s.frame(FRAME_MS);
    assert_eq!(s.current(c), 0);
    assert_eq!(s.completes(c), [(TURN, SUCCESSFUL)]);
    assert_eq!(s.bodies[&c].controller.orientation, way);
    // A move by a creature standing at its place and facing its way: the walk's arrival and the turn in one step.
    let mut s = Stage::new();
    let c = s.creature(Vec3::ZERO);
    let faces = s.bodies[&c].controller.orientation;
    let here = Location {
        area: s.area,
        position: Vec3::ZERO,
        facing: faces.to_angle(),
        orientation: Some(faces),
    };
    s.w.add_command(
        c,
        CommandData {
            kind: MOVE_TO_LOCATION,
            vectors: here.command_vectors(),
            ..CommandData::default()
        },
    );
    s.frame(FRAME_MS);
    assert_eq!(s.current(c), MOVE_TO_LOCATION, "under way for the step that started it");
    s.frame(FRAME_MS);
    assert_eq!(s.current(c), 0);
    assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
    // On the step bench: the start ends nothing, the turn's done ends the command at the next step.
    let (mut w, c) = turning_to(vec![Vec3::Y]);
    let mut host = Bare::default();
    step(&mut w, &mut host, c, 0.0);
    assert_eq!(host.controller.turning, None);
    assert!(completes(&mut w, c).is_empty(), "the start ends nothing");
    step(&mut w, &mut host, c, 0.05);
    assert_eq!(ended(&mut w, c), [(TURN, SUCCESSFUL)]);
}

/// If a creature whose effects forbid it to turn is over a degree off its turn's way, then the turn shall fail its
/// command with -8, the creature facing as it did. [TurnToward 0x007A5301]
#[test]
fn a_creature_forbidden_to_turn_fails_its_turn_with_minus_eight() {
    let mut s = Stage::new();
    let c = s.creature(Vec3::ZERO);
    forbid_turning(&mut s.w, c);
    let way = way(QUARTER);
    let before = off(&s, c, way);
    turn(&mut s, c, QUARTER);
    s.frames(2);
    assert_eq!(s.completes(c), [(TURN, TURN_DISABLED)]);
    assert_eq!(off(&s, c, way), before);
    let (mut w, c) = turning_to(vec![Vec3::X]);
    forbid_turning(&mut w, c);
    step(&mut w, &mut Bare::default(), c, 0.0);
    assert_eq!(
        completes(&mut w, c),
        [(TURN, TURN_DISABLED)],
        "on the step bench, in the step that started it"
    );
}

/// If a turn's object is gone, then the turn shall fail its command with -1. [TurnToObject 0x007A69E0, 0x007A6A44]
#[test]
fn a_turn_to_an_object_gone_fails_its_command_with_minus_one() {
    let mut s = Stage::new();
    let c = s.creature(Vec3::ZERO);
    turn(&mut s, c, QUARTER);
    s.frame(FRAME_MS);
    assert_eq!(s.current(c), TURN, "turning");
    // As an interaction's turn to a partner destroyed after its walk.
    let front = &mut s.w.orders_mut(c).unwrap().sub_actions.entries_mut()[0];
    front.action = SubAction::Turn(Turning::new(Toward::Object(GONE)));
    s.frame(FRAME_MS);
    assert_eq!(s.completes(c), [(TURN, FAILED)]);
}

/// When a move's last turn runs, it shall answer done within a degree of the location's orientation vector as it is,
/// turning over it, or -8 over it if turning is forbidden. [Turn 0x007A6BA0, TurnToward 0x007A521F (no way under 1e-6
/// long), 0x007A5301, Vector3::Normalized 0x00451A30]
#[test]
fn a_moves_last_turn_is_done_within_a_degree_of_its_locations_orientation() {
    let east = oriented(Vec3::X);
    let half = TURN_TOWARD_DONE * 0.5;
    let twice = TURN_TOWARD_DONE * 2.0;
    let faced = Location {
        facing: 30.0,
        orientation: None,
        ..oriented(Vec3::ZERO)
    };
    // (case, the location, the creature's facing, whether forbidden to turn, the answer)
    #[rustfmt::skip]
    let cases: Vec<(&str, Location, f32, bool, TurnRun)> = vec![
        ("tilted: its ground direction +x is -90", oriented(Vec3::new(0.6, 0.0, 1.6)), -90.0, false, TurnRun::Done),
        ("tilted, facing 0", oriented(Vec3::new(0.6, 0.0, 1.6)), 0.0, false, TurnRun::Turning),
        ("made from a facing of 30", faced, 30.0, false, TurnRun::Done),
        ("made from a facing, facing 90", faced, 90.0, false, TurnRun::Turning),
        ("straight up: (1, 0, 0), -90", oriented(Vec3::Z), -90.0, false, TurnRun::Done),
        ("straight up, facing 0", oriented(Vec3::Z), 0.0, false, TurnRun::Turning),
        ("straight up, facing 90", oriented(Vec3::Z), 90.0, false, TurnRun::Turning),
        ("straight up, facing 180", oriented(Vec3::Z), 180.0, false, TurnRun::Turning),
        ("straight up, facing -88", oriented(Vec3::Z), -88.0, false, TurnRun::Turning),
        ("within the degree below", east, -90.0 - half, false, TurnRun::Done),
        ("within the degree above", east, -90.0 + half, false, TurnRun::Done),
        ("over the degree below", east, -90.0 - twice, false, TurnRun::Turning),
        ("over the degree above", east, -90.0 + twice, false, TurnRun::Turning),
        ("facing the other way", east, 90.0, false, TurnRun::Turning),
        ("forbidden, within the degree", east, -90.0 + half, true, TurnRun::Done),
        ("forbidden, over the degree", east, -90.0 + twice, true, TurnRun::Disabled),
    ];
    for (case, l, facing, forbidden, answer) in cases {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        if forbidden {
            forbid_turning(&mut w, c);
        }
        assert_eq!(turn_answer(&mut w, c, &l, facing), answer, "{case}");
    }
    assert_eq!(TURN_DISABLED, -8);
    // No way to turn to: done at once, whatever the facing.
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    for v in [Vec3::ZERO, Vec3::new(1e-4, 0.0, 0.0), Vec3::new(0.0, 1e-4, 1e-4)] {
        assert!(v.length_squared() < TURN_NO_WAY_SQUARED);
        assert_eq!(oriented(v).turn(), None, "{v:?}");
        assert_eq!(turn_toward_run(&mut w, &NoTables, c, v, 123.0), TurnRun::Done, "{v:?}");
    }
    assert_eq!(Location::empty().turn(), None);
    // A move with vector 0 alone (QueueMoveToLocation 0x0069EF30) reads GetVector's zero default as its vector 1.
    let unoriented = CommandData {
        kind: MOVE_TO_LOCATION,
        vectors: vec![Vec3::X],
        ..CommandData::default()
    };
    assert_eq!(unoriented.location().and_then(|l| l.turn()), None);
    assert_eq!(
        oriented(Vec3::new(0.0, 0.0, -0.01)).turn(),
        Some(Vec3::new(0.0, 0.0, -0.01)),
        "any length up or down"
    );
    assert_eq!(faced.turn(), Some(Vec3::from_angle(30.0)));
}

#[test]
fn audit_ai_turn_to_object_sets_controller_target() {
    // TurnToObject 0x007A69E0 passes the object id to TurnToward 0x007A51F0.
    // On a turning run SetMoveTarget 0x007A3400 records it after SetDesiredFacing.
    let mut s = Stage::new();
    let c = s.creature(Vec3::ZERO);
    let partner = s.creature(Vec3::X * 3.0);
    turn(&mut s, c, QUARTER);
    s.frame(FRAME_MS);
    s.w.orders_mut(c).unwrap().sub_actions.entries_mut()[0].action =
        SubAction::Turn(Turning::new(Toward::Object(partner)));
    s.frame(FRAME_MS);
    assert_eq!(s.current(c), TURN);
    assert_eq!(s.bodies[&c].controller.move_target, Some(partner));
}
