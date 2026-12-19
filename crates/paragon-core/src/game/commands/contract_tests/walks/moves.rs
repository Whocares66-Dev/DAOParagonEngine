//! The requirements of the moves: a move by an object that is no creature, a move to a location (its start, its
//! walk's first run, its last turn), a walk carried out on the stage, the walk through places, and the walk's own
//! rules.

use super::*;

// Moves by an owner that is no creature.

/// When a move (to a location, through places, to an object, a flight) starts on an object that is no creature, the
/// owner's step shall end it with success at the next step, nothing moved. [MoveToLocationStart 0x00745661,
/// MoveToPointsStart 0x007457F7, MoveToObjectStart 0x00746F42, FlyStart 0x00742C60, StepCommands 0x0073D320]
#[test]
fn a_move_by_an_object_that_is_no_creature_ends_with_success_at_the_next_step() {
    // (case, the command, the command's type)
    #[rustfmt::skip]
    let cases: [(&str, CommandData, i32); 4] = [
        ("a move to a location, flag 10 set", move_here(Vec3::X, 0, &[FLAG_DEACTIVATE]), MOVE_TO_LOCATION),
        ("a walk through places", through_points(), MOVE_TO_POINTS),
        ("a move to an object", move_to_object(GONE, 1.0, 0.0), MOVE_TO_OBJECT),
        ("a flight", fly_to(Vec3::new(0.0, 5.0, 0.0), Vec3::Y, true), FLY),
    ];
    for (case, command, kind) in cases {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        queue(&mut w, p, command);
        step_on(&mut w, &mut Bare::default(), p, 0.0, &mut open_ground());
        assert!(steps(&w, p).is_empty(), "{case}: no sub-action");
        assert!(w.finished(p), "{case}");
        let place = w.place(p).unwrap();
        assert_eq!(place.position, Vec3::ZERO, "{case}");
        assert!(!w.activity(p).unwrap().deactivating, "{case}: flag 10 marks nothing");
        assert!(!place.placement.manual, "{case}");
        assert!(completes(&mut w, p).is_empty(), "{case}: not ended in its own step");
        assert_eq!(ended(&mut w, p), [(kind, SUCCESSFUL)], "{case}");
    }
}

/// When a creature's move to an object is started with an object 0 that names no object, the owner's step shall
/// immediately add no sub-action, so the move ends with success at the next step, nothing walked. [MoveToObjectStart
/// 0x00747082, StepCommands 0x0073D320]
#[test]
fn a_creatures_move_to_an_object_that_is_gone_ends_with_success_at_the_next_step() {
    let (mut w, c) = mover(move_to_object(GONE, 1.0, 0.0));
    step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
    assert!(steps(&w, c).is_empty(), "no walk");
    assert_eq!(ended(&mut w, c), [(MOVE_TO_OBJECT, SUCCESSFUL)]);
}

// A move to a location: its start, its walk's first run, its last turn.

/// When a move with a delay in its int 0 starts, its walk shall set off only after the owner's steps have waited out
/// the delay, the first walk's run coming at the step after the wait ran out. [MoveToLocationStart 0x007456B5 (the wait
/// first, sub-action 36), Wait 0x007A20C0, RunCurrentCommand 0x0073CB60]
#[test]
fn a_move_with_a_delay_sets_off_only_once_its_owner_has_waited_it_out() {
    /// The most steps of 50 ms the delay's wait of 300 ms takes, its first run's included.
    const DELAY_STEPS: usize = 7;
    // (case, the move's delay in ms): its sub-actions are the delay's wait, the walk and the turn
    let lists = [("a group move's member", 300), ("no delay", 0)];
    let (w, c) = mover(move_here(Vec3::X, 0, &[]));
    for (case, delay) in lists {
        let list = started(&w, &NoTables, c, &move_here(Vec3::X, delay, &[]));
        let kinds: Vec<u32> = list.iter().map(|e| e.action.number()).collect();
        assert_eq!(kinds, [crate::game::commands::SUBACTION_WAIT, 14, 42], "{case}");
        assert!(
            matches!(list[0].action, SubAction::Wait { ms } if ms == delay),
            "{case}"
        );
    }
    // Waiting: the move under way, nothing walked, weapons and modes untouched; set off at the step after the wait.
    let delayed = |at: Vec3| {
        let mut command = move_order(at, &[]);
        command.ints[crate::game::party::follow::MOVE_DELAY] = 300;
        let (mut w, c) = mover(command);
        w.creature_data_mut(c).modal = vec![5];
        (w, c)
    };
    let wait_out = |w: &mut World, host: &mut Bare, c: u32| {
        let mut quiet = true;
        for i in 0..DELAY_STEPS {
            if !waiting_to_set_off(w, c) {
                return quiet;
            }
            quiet &= host.weapon_modes.is_empty() && cancelled(w, c).is_empty() && completes(w, c).is_empty();
            assert_eq!(
                w.under_way(c).map(|q| q.kind),
                Some(MOVE_TO_LOCATION),
                "under way while it waits"
            );
            // In combat by the time the delay is out: the mode is still the start's.
            into_combat(w, c);
            step_with(w, host, c, 10.0 + 0.05 * (i + 1) as f32, None, Some(&NO_GROUND));
        }
        panic!("the delay never ran out");
    };
    let (mut w, c) = delayed(Vec3::new(3.0, 0.0, 0.0));
    let mut host = Bare::default();
    step_with(&mut w, &mut host, c, 10.0, None, Some(&NO_GROUND));
    assert!(waiting_to_set_off(&w, c), "the walk put off");
    assert_eq!(
        w.orders(c).unwrap().sub_actions.entries()[0].length_ms,
        300,
        "the wait's length, its int 0"
    );
    assert!(wait_out(&mut w, &mut host, c), "nothing while it waits");
    step_with(&mut w, &mut host, c, 11.0, None, Some(&NO_GROUND));
    assert_eq!(host.weapon_modes, [2], "the start's mode, out of combat");
    assert_eq!(cancelled(&mut w, c), ["t5"]);
    // A delayed move whose owner is in its band arrives with neither once the delay is out.
    let (mut w, c) = delayed(Vec3::new(0.03, 0.0, 0.0));
    let mut host = Bare::default();
    step_with(&mut w, &mut host, c, 10.0, None, Some(&NO_GROUND));
    wait_out(&mut w, &mut host, c);
    step_with(&mut w, &mut host, c, 11.0, None, Some(&NO_GROUND));
    assert!(host.weapon_modes.is_empty() && cancelled(&mut w, c).is_empty());
    assert!(searching(&w, c).is_none() && !walking(&w, c));
    assert_eq!(ends_by_next(&mut w, c), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
    // With no delay the walk runs in the start's step: with no grid its search fails at once.
    let (mut w, c) = mover(move_order(Vec3::new(3.0, 0.0, 0.0), &[]));
    step(&mut w, &mut Bare::default(), c, 10.0);
    assert!(!waiting_to_set_off(&w, c));
    assert!(w.under_way(c).is_none(), "the walk ran in the start's step");
}

/// When a move's walk first runs with its owner in its band (the floats clamped), the walk shall immediately answer
/// arrived: no path, no weapon state, no mode cancelled. [MoveToLocation 0x007A9B53..0x007A9B66, WithinBand 0x007A3090
/// (float 0 + 0.05, float 1 - 0.05), ClampRangeFloats 0x007A2270]
#[test]
fn a_moves_walk_whose_owner_is_in_its_band_arrives_without_a_walk() {
    // (case, the place, floats 0 and 1)
    #[rustfmt::skip]
    let cases: [(&str, Vec3, &[f32]); 4] = [
        ("no floats: within 0.05", Vec3::new(0.04, 0.0, 0.0), &[]),
        ("at float 0", Vec3::new(3.0, 0.0, 0.0), &[3.0]),
        ("within float 0 + 0.05, past float 1", Vec3::new(0.0, 2.04, 0.0), &[2.0, 1.0]),
        ("a negative float 0 clamped to 0 and raised to float 1", Vec3::new(0.5, 0.0, 0.0), &[-1.0, 0.5]),
    ];
    for (case, at, floats) in cases {
        let (mut w, c) = moder(at, floats);
        let mut host = Bare::default();
        step_with(&mut w, &mut host, c, 0.0, None, Some(&NO_GROUND));
        assert!(
            searching(&w, c).is_none() && !walking(&w, c),
            "{case}: no search, no walk"
        );
        assert!(host.controller.path.is_empty(), "{case}");
        assert!(host.weapon_modes.is_empty(), "{case}: no weapon state");
        assert!(cancelled(&mut w, c).is_empty(), "{case}: no mode cancelled");
        assert_eq!(ends_by_next(&mut w, c), [(MOVE_TO_LOCATION, SUCCESSFUL)], "{case}");
    }
}

/// FilterMoveResult (0x007A3190) changes a continuing move to -8, leaving arrivals alone.
#[test]
fn rooted_moves_only_fail_if_the_creature_needs_to_walk() {
    for x in [0.0, 3.0] {
        let (w, c, _) = following(Vec3::X * (x + 1.0));
        for (kind, (mut w, c)) in [
            (MOVE_TO_OBJECT, (w, c)),
            (MOVE_TO_LOCATION, mover(move_order(Vec3::X * x, &[]))),
            (MOVE_TO_POINTS, mover(through_xs(&[x]))),
        ] {
            disable_movement(&mut w, c);
            step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
            if x == 0.0 {
                assert_eq!(ends_by_next(&mut w, c), [(kind, SUCCESSFUL)]);
            } else {
                assert_eq!(completes(&mut w, c), [(kind, -8)]);
            }
        }
    }
}

/// A move whose first path request needs another update to route around the wall.
fn move_around_wall() -> (World, u32, Bare, WalkGrid, Vec3) {
    use crate::ai::pathfinding::contract_support::{centre, walled};
    let grid = walled(Some((8, 20)));
    let start = centre(&grid, 2, 1).extend(0.0);
    let goal = centre(&grid, 2, 23).extend(0.0);
    let (mut w, c) = mover(move_order(goal, &[0.5]));
    w.activity_mut(c).unwrap().ai_level.level = COUNTED_LEVEL;
    w.move_place(c, Some(start), None);
    let host = Bare {
        here: start,
        ..Default::default()
    };
    (w, c, host, grid, goal)
}

/// RequestPath result 4 goes straight to the same filter (0x007A947B to 0x007A988F).
#[test]
fn a_rooted_move_fails_while_the_route_around_a_wall_is_still_pending() {
    let (mut w, c, mut host, mut grid, _) = move_around_wall();
    disable_movement(&mut w, c);
    step_on(&mut w, &mut host, c, 0.0, &mut grid);
    assert!(host.controller.search.is_some());
    assert_eq!(completes(&mut w, c), [(MOVE_TO_LOCATION, -8)]);
}

/// If a move's walk first runs with its owner outside its band and no walk grid, then the walk shall end its command
/// with a result other than success. [MoveToLocation 0x007A9B66, WithinBand 0x007A3090, MoveUpdate 0x007A9130]
#[test]
fn a_moves_walk_whose_owner_is_outside_its_band_with_no_ground_does_not_succeed() {
    // (case, the place, floats 0 and 1)
    let cases: [(&str, Vec3, &[f32]); 3] = [
        ("past 0.05 with no floats", Vec3::new(0.06, 0.0, 0.0), &[]),
        ("past float 0 + 0.05", Vec3::new(1.2, 0.0, 0.0), &[1.0]),
        ("nearer than float 1 - 0.05", Vec3::new(0.5, 0.0, 0.0), &[3.0, 1.0]),
    ];
    for (case, at, floats) in cases {
        let (mut w, c) = mover(move_order(at, floats));
        step(&mut w, &mut Bare::default(), c, 0.0);
        let ended = ends_by_next(&mut w, c);
        assert_eq!(ended.len(), 1, "{case}");
        assert_ne!(ended[0].1, SUCCESSFUL, "{case}: no way, so not arrived");
    }
}

/// When a move's walk sets off (its first run, outside its band), the body shall immediately be told the weapon state
/// of the mode its start stored, once: 2 (sheathe) out of combat, 1 (draw) in combat. [MoveToLocation 0x007A9B74..
/// 0x007A9B7E, GetMovementMode 0x00745250 called at 0x007456FB]
#[test]
fn a_moves_walk_that_sets_off_tells_the_body_the_starts_weapon_state_once() {
    // (case, in combat, the mode)
    let cases = [("out of combat: sheathe", false, 2), ("in combat: draw", true, 1)];
    for (case, combat, mode) in cases {
        let (mut w, c) = mover(move_order(Vec3::new(4.0, 0.0, 0.0), &[]));
        if combat {
            into_combat(&mut w, c);
        }
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert_eq!(host.weapon_modes, [mode], "{case}");
    }
    // The later runs set none.
    let (mut w, c) = mover(move_order(Vec3::new(4.0, 0.0, 0.0), &[]));
    let mut grid = open_ground();
    let mut host = Bare::default();
    for i in 0..10 {
        step_on(&mut w, &mut host, c, i as f32 * 0.05, &mut grid);
    }
    assert_eq!(w.under_way(c).map(|q| q.kind), Some(MOVE_TO_LOCATION), "walking");
    assert_eq!(host.weapon_modes.len(), 1, "the first run's alone");
}

/// When a move's walk sets off, the owner's step shall immediately switch off the modes whose AutoCancel has bit 0, and
/// never again at the walk's later runs. [MoveToLocation 0x007A9B83..0x007A9B96 (CheckModalAbilities), 0x007A9A10]
#[test]
fn a_moves_walk_that_sets_off_switches_off_the_auto_cancel_modes_once() {
    let (mut w, c) = moder(Vec3::new(4.0, 0.0, 0.0), &[]);
    let mut grid = open_ground();
    let mut host = Bare::default();
    step_with(&mut w, &mut host, c, 0.0, Some(&mut grid), Some(&NO_GROUND));
    assert_eq!(cancelled(&mut w, c), ["t5"]);
    for i in 1..10 {
        step_with(&mut w, &mut host, c, i as f32 * 0.05, Some(&mut grid), Some(&NO_GROUND));
    }
    assert_eq!(w.under_way(c).map(|q| q.kind), Some(MOVE_TO_LOCATION));
    assert!(cancelled(&mut w, c).is_empty(), "the later runs cancel none");
}

/// When a move's walk sets off, its walk shall immediately go to the place on the ground (its z the ground's height),
/// brought float 1 toward the owner, with a band of float 0 less float 1. [MoveToLocation 0x007A9A6C (CCArea::
/// GroundHeight), 0x007A9AAF..0x007A9AEC, PlainApproachGoal 0x007A31C0]
#[test]
fn a_moves_walk_goes_to_its_place_on_the_ground_brought_float_1_toward_its_owner() {
    let (mut w, c) = mover(move_order(Vec3::new(4.0, 0.0, 7.0), &[2.0, 0.5]));
    let mut grid = open_ground();
    let mut host = Bare::default();
    let data = Modes { ground: Some(2.0) };
    for i in 0..50 {
        step_with(&mut w, &mut host, c, i as f32 * 0.05, Some(&mut grid), Some(&data));
        if walking(&w, c) {
            break;
        }
    }
    let walk = front_walk(&w, c).expect("the walk");
    assert_eq!(walk.goal, Some(Vec3::new(3.5, 0.0, 2.0)), "the approach on the ground");
    let band = walk.band.expect("the walk's band");
    assert_eq!(band.goal, Vec2::new(3.5, 0.0), "brought float 1 toward the owner");
    assert!((band.float2 - 1.5).abs() < 1e-6, "float 0 - float 1: {}", band.float2);
}

/// When a move to an oriented location has walked or stood in its band, its last turn shall immediately hand the body
/// the orientation, the command under way. [MoveToLocationStart 0x00745764 (sub-action 42, vector 0 the command's
/// vector 1), MoveToLocation 0x007A9B66; with no orientation the move ends at the walk]
#[test]
fn a_move_that_arrives_turns_its_owner_to_the_locations_orientation() {
    // An arrived first run goes on to the turn.
    let (mut w, c) = mover(move_here(Vec3::X, 0, &[]));
    let mut host = Bare::default();
    host.controller.orientation = Vec3::Y;
    step(&mut w, &mut host, c, 0.0);
    assert!(searching(&w, c).is_none());
    assert_eq!(host.controller.turning, Some(Vec3::X), "an arrived first run");
    assert_eq!(w.under_way(c).map(|q| q.kind), Some(MOVE_TO_LOCATION));
    // A walk that arrives at a later run: (case, the location's orientation, the turn asked, whether finished)
    let cases = [
        ("oriented", Vec3::X, Some(Vec3::X), false),
        ("no orientation", Vec3::ZERO, None, true),
    ];
    for (case, orientation, turning, finished) in cases {
        let (mut w, c) = mover(move_here(orientation, 0, &[]));
        assert!(w.start_next(c, &NoTables).is_some());
        let mut host = Bare::default();
        host.controller.orientation = Vec3::Y;
        // The walk set off and in its band about the creature's place: its next run arrives.
        for e in w.orders_mut(c).unwrap().sub_actions.entries_mut() {
            if let SubAction::MoveToLocation(step) = &mut e.action {
                step.walk.begun = true;
                step.walk.moving = true;
                step.walk.band = Some(crate::game::approach::Band::ranged(Vec2::ZERO, 1.0, 0.0));
            }
        }
        step(&mut w, &mut host, c, 10.0);
        assert_eq!(host.controller.turning, turning, "{case}");
        assert_eq!(w.finished(c), finished, "{case}");
        assert_eq!(
            crate::game::commands::current_command_type(&w, c),
            MOVE_TO_LOCATION,
            "{case}: current"
        );
        if finished {
            assert_eq!(ended(&mut w, c), [(MOVE_TO_LOCATION, SUCCESSFUL)], "{case}");
        }
    }
}

/// When a move with flag 10 (bDeactivateAtEnd) starts, the owner's step shall immediately mark its owner's deactivation
/// pending, so it answers inactive. [MoveToLocationStart 0x0074576D..0x00745780; without the flag the mark is left as
/// it was]
#[test]
fn a_move_with_its_deactivate_flag_marks_its_owners_deactivation_as_it_starts() {
    // (case, flag 10, the mark before, the mark after)
    let cases = [
        ("flag 10 sets it", true, false, true),
        ("no flag: not set", false, false, false),
        ("no flag: not cleared", false, true, true),
    ];
    for (case, flag, before, after) in cases {
        let flags: &[usize] = if flag { &[FLAG_DEACTIVATE] } else { &[] };
        let (mut w, c) = mover(move_here(Vec3::X, 0, flags));
        w.activity_mut(c).unwrap().deactivating = before;
        assert!(w.start_next(c, &NoTables).is_some(), "{case}");
        let o = w.activity(c).unwrap();
        assert_eq!(o.deactivating, after, "{case}");
        if after {
            assert!(!o.is_active(), "{case}: inactive while it walks");
        }
    }
}

/// When a walk is made for a command, it shall run exactly where its data's flag 1 is set: a move to a location by its
/// command's flag 1, a use's walk always. [MoveToLocationStart 0x007456DE (a copy of the command's data),
/// UseObjectStart 0x007459C8 (SetFlag(1, 1))]
#[test]
fn a_walk_runs_exactly_where_its_data_sets_flag_1() {
    // (case, the command, whether it runs)
    let cases = [
        ("a move with the run flag", move_here(Vec3::X, 0, &[FLAG_RUN]), true),
        ("a move without it", move_here(Vec3::X, 0, &[]), false),
        ("a use", use_of(1, 0.0), true),
    ];
    for (case, command, runs) in cases {
        assert_eq!(crate::game::performing::run_flag(&command), runs, "{case}");
    }
}

/// When a conversation's walk first runs with the speaker within its band about the spot (PerSpace + 0.05), the walk
/// shall immediately answer arrived with no search and no weapon state, the talk following. [StartConversationStart
/// 0x00745556, MoveToLocation 0x007A9B66]
#[test]
fn a_conversations_walk_from_within_its_band_arrives_with_no_search() {
    // The spot is the target's place and its facing times (radius 1 + PerSpace 0.6): (0, 0.4), 0.4 from the speaker.
    let (mut w, c, t) = talker(Vec3::new(0.0, 2.0, 0.0), 1.0, Vec3::new(0.0, -1.0, 0.0));
    let mut host = Bare::default();
    host.controller.orientation = Vec3::X;
    step(&mut w, &mut host, c, 0.0);
    assert!(searching(&w, c).is_none(), "no search");
    assert!(
        matches!(steps(&w, c).first(), Some(SubAction::Turn(_) | SubAction::Talk { .. })),
        "the turn or the talk follows"
    );
    assert_eq!(talk_step(&w, c).map(|(target, _)| target), Some(t));
    assert!(host.weapon_modes.is_empty());
}

/// When a conversation's walk first runs with the speaker outside its band, the walk shall immediately search its way
/// and tell the body the weapon state of mode 0, the unset int 2. [StartConversationStart 0x00745556, SetWeaponState
/// 0x007A4FBD]
#[test]
fn a_conversations_walk_from_outside_its_band_searches_and_asks_weapon_state_0() {
    let (mut w, c, _) = talker(Vec3::new(0.0, 5.0, 0.0), 1.0, Vec3::new(0.0, -1.0, 0.0));
    let mut grid = open_ground();
    let mut host = Bare::default();
    step_on(&mut w, &mut host, c, 0.0, &mut grid);
    assert!(searching(&w, c).is_some() || walking(&w, c), "the walk's search");
    assert!(
        talk_step(&w, c).is_some_and(|(_, waited)| !waited),
        "the talk behind it, not begun"
    );
    assert_eq!(host.weapon_modes, [0]);
}

// A walk carried out on the stage.

/// When a creature that is not drawn walks to a place, its move's own runs shall carry it there: it arrives within 0.5
/// m, facing within a degree of the way it walked, and the move ends with success. [MoveUpdate 0x007A9130, 0x007A94EC
/// to 0x007A9521]
#[test]
fn a_walker_not_drawn_is_carried_to_its_place_by_its_moves_own_runs() {
    let (mut s, c) = walker(false);
    send(&mut s, c, GOAL);
    until_over(&mut s, c);
    let o = s.w.place(c).unwrap();
    assert!(away(&s, c, GOAL) < ARRIVED_WITHIN, "{:?}", o.position);
    assert!(
        o.orientation.angle_between(GOAL - START) < FACED_WITHIN,
        "{:?}",
        o.orientation
    );
    assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
}

/// An undrawn creature's MoveUpdate owns its controller when it sets the new position.
#[test]
fn an_undrawn_walk_uses_the_live_motion_for_each_new_footprint() {
    let (mut s, c) = walker(false);
    send(&mut s, c, GOAL);
    for _ in 0..MOST_FRAMES {
        s.frame(FRAME_MS);
        let at = s.w.place(c).unwrap().position;
        if away(&s, c, START) > 1.0 {
            let stamp = s.w.walk_grid_of(c).unwrap().creature_stamp(c).unwrap();
            assert_eq!(stamp.position, at.xy());
            assert!(stamp.soft, "the walker is still in motion");
            return;
        }
    }
    panic!("walker never moved");
}

/// Whenever a walker is drawn, its move's runs shall never move it: its controller's update in the client pass does,
/// which a body with no movement clips has none of. [MoveUpdate 0x007A94EC (the controller's drawn byte)]
#[test]
fn a_drawn_walker_is_never_moved_by_its_moves_runs() {
    let mut s = Stage::new();
    s.give_ground(open_field());
    let c = s.creature(START);
    s.data = Some(&WALKING);
    send(&mut s, c, GOAL);
    s.frames(20);
    assert_eq!(away(&s, c, START), 0.0);
    assert_eq!(s.current(c), MOVE_TO_LOCATION);
}

/// When a walker not drawn takes an attack target as its move target, the move's run that takes it shall turn the
/// walker toward the target in that same step. [MoveUpdate 0x007A9430 (SetMoveTarget) before the frame at 0x007A9494]
#[test]
fn a_walker_not_drawn_turns_toward_its_new_move_target_in_the_run_that_takes_it() {
    /// How far from east a facing still counts as east, and how far toward the foe one step's turn takes it at least
    /// (the foe lies about 30 degrees off the way).
    const EAST_WITHIN: f32 = 0.05;
    const TURNED_BY: f32 = 0.1;
    let (mut s, c) = walker(false);
    s.bodies.get_mut(&c).unwrap().strafes = true;
    let foe = s.creature(START + Vec3::new(1.5, 0.8, 0.0));
    s.w.place_mut(c).unwrap().orientation = Vec3::X;
    send(&mut s, c, START + Vec3::new(2.0, 0.0, 0.0));
    for _ in 0..MOST_FRAMES {
        if away(&s, c, START) > 0.6 {
            break;
        }
        s.frame(FRAME_MS);
    }
    let before = s.w.place(c).unwrap().orientation;
    assert!(before.y.abs() < EAST_WITHIN, "fixture: facing its way east: {before:?}");
    s.w.creature_data_mut(c).combat.set_attack_target(Some(foe));
    s.w.creature_data_mut(c).combat.set_state(CombatState::InCombat);
    let was = s.w.place(c).unwrap().position;
    for _ in 0..MOST_FRAMES {
        s.frame(FRAME_MS);
        if s.w.place(c).unwrap().position != was {
            break;
        }
    }
    let facing = s.w.place(c).unwrap().orientation;
    assert_eq!(
        s.bodies[&c].controller.move_target,
        Some(foe),
        "the foe is its move target"
    );
    assert!(
        facing.y > TURNED_BY,
        "it turned toward the foe in that step: {facing:?}"
    );
}

/// When a walk's run finds its walker in its band, the move shall stay under way in that step and end with success at
/// the owner's next step. [StepCommands 0x0073D320, WithinBand 0x007A964C; a drawn walker carried in by its one stop
/// clip, FollowPath 0x00A64350, EnterStop 0x00A6AD50]
#[test]
fn a_walk_that_arrives_ends_with_success_at_the_next_step() {
    for (case, drawn) in [("not drawn", false), ("drawn", true)] {
        let (mut s, c) = walker(drawn);
        send(&mut s, c, GOAL);
        until_finished(&mut s, c);
        assert_eq!(
            s.current(c),
            MOVE_TO_LOCATION,
            "{case}: arrived, the command not yet ended"
        );
        assert!(away(&s, c, GOAL) < ARRIVED_WITHIN, "{case}");
        if drawn {
            let stops = &s.clips[&c].stops;
            let [distance] = stops[..] else {
                panic!("one stop clip: {stops:?}");
            };
            assert!(
                distance > 0.0 && distance <= STOP_TRAVEL,
                "begun within its travel of the end: {distance}"
            );
        }
        assert!(complete_events(&mut s, c).is_empty(), "{case}");
        s.frame(FRAME_MS);
        assert_eq!((s.current(c), s.previous(c)), (0, MOVE_TO_LOCATION), "{case}");
        assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, SUCCESSFUL)], "{case}");
    }
}

/// MoveUpdate calls StopMovement (0x007A9776) before the next creature's command step.
#[test]
fn arriving_blocks_the_next_walk_before_frame_sync() {
    for drawn in [true, false] {
        let (mut s, c) = walker(drawn);
        let from = GOAL.xy() - Vec2::Y * 2.0;
        let to = GOAL.xy() + Vec2::Y * 2.0;
        let crosses = |grid: &WalkGrid| grid.direct(from, to, crate::ai::pathfinding::Mover::default());
        assert!(crosses(s.w.walk_grid_of(c).unwrap()));
        send(&mut s, c, GOAL);
        until_finished(&mut s, c);
        let grid = s.w.walk_grid_of(c).unwrap();
        assert!(
            !crosses(grid),
            "a later path crosses the stopped creature, drawn={drawn}"
        );
        let stamp = grid.creature_stamp(c).unwrap();
        assert_eq!(stamp.position, s.w.place(c).unwrap().position.xy());
        assert!(!stamp.soft);
        assert!(
            !s.bodies[&c].controller.obstacle_due,
            "no second placement at frame sync"
        );
    }
}

/// Stop an active command after it has moved a metre on a completed path search.
fn hard_stopped_walker(drawn: bool) -> (Stage, u32, Vec3) {
    let (mut s, c) = walker(drawn);
    send(&mut s, c, GOAL);
    for _ in 0..MOST_FRAMES {
        s.frame(FRAME_MS);
        if away(&s, c, START) >= 1.0 {
            break;
        }
    }
    assert!(away(&s, c, START) >= 1.0);
    let at = s.w.place(c).unwrap().position;
    let controller = &mut s.bodies.get_mut(&c).unwrap().controller;
    let path = controller.path.clone();
    let next = controller.next;
    assert!(next < path.len());
    controller.hard_stop();
    s.frame(FRAME_MS);
    let controller = &s.bodies[&c].controller;
    assert_eq!(controller.motion, Motion::Idle);
    assert_eq!(controller.sound_state(), 0);
    assert!(!controller.stamps_soft());
    assert_eq!(controller.path, path);
    assert_eq!(controller.next, next);
    assert_eq!(s.w.place(c).unwrap().position, at);
    (s, c, at)
}

/// HardStop leaves the waypoint intact. MoveUpdate issues SetMoving only in its path request block,
/// so a completed search stays stopped and the ordinary standing limit ends the command.
/// [HardStop 0x00A63AF0, MoveUpdate 0x007A9130, Update 0x00A644E0]
#[test]
fn a_hard_stopped_walk_keeps_its_path_without_setting_off_again() {
    for drawn in [false, true] {
        let (mut s, c, at) = hard_stopped_walker(drawn);
        stood_until_over(&mut s, c);
        assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, INVALID_PATH)]);
        assert_eq!(s.w.place(c).unwrap().position, at);
    }
}

/// A separate Clear leaves the walker stopped. In-the-way state 2 requests the replacement path
/// and starts movement again. [MoveUpdate 0x007A9190, 0x007A935F]
#[test]
fn a_hard_stopped_walk_resumes_on_repath_but_not_on_clear() {
    for drawn in [false, true] {
        let (mut s, c, at) = hard_stopped_walker(drawn);
        s.bodies.get_mut(&c).unwrap().controller.clear_path();
        s.frame(FRAME_MS);
        let controller = &s.bodies[&c].controller;
        assert_eq!(controller.motion, Motion::Idle);
        assert!(controller.path.is_empty());
        assert_eq!(s.w.place(c).unwrap().position, at);
        s.bodies.get_mut(&c).unwrap().carrying.blocked = Blocked::Repath;
        until_over(&mut s, c);
        assert!(away(&s, c, GOAL) < ARRIVED_WITHIN);
        assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
    }
}

/// If a walker above AI level 1 moves under 2 cm an update for over two seconds of updates, then its move shall fail
/// with -4 and its walk be dropped. [MoveUpdate 0x007A97DA..0x007A9830, MoveToLocationEnd 0x00746D60, DropWalk
/// 0x006A2A20: no path, idle, no stop clip]
#[test]
fn a_walker_that_stands_for_two_seconds_fails_with_invalid_path_and_drops_its_walk() {
    /// The frames two seconds of standing take.
    const TWO_SECONDS: usize = (2000.0 / FRAME_MS) as usize;
    for (case, drawn) in [("not drawn", false), ("drawn", true)] {
        let (mut s, c) = walker(drawn);
        s.data = Some(&STANDING);
        send(&mut s, c, GOAL);
        let frames = stood_until_over(&mut s, c);
        assert!(
            frames > TWO_SECONDS,
            "{case}: not before two seconds of standing: {frames} frames"
        );
        assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, INVALID_PATH)], "{case}");
        assert_eq!(away(&s, c, START), 0.0, "{case}");
        s.frame(FRAME_MS);
        let controller = &s.bodies[&c].controller;
        assert!(controller.path.is_empty(), "{case}");
        assert_eq!(controller.motion, Motion::Idle, "{case}");
        if drawn {
            assert!(s.clips[&c].stops.is_empty(), "{case}: no stop clip");
        }
    }
}

/// When a move with its deactivate flag has arrived and ended with success, its end shall leave the owner inactive;
/// the same move without the flag leaves it active. [MoveToLocationEnd 0x00746D60 (the byte +0x421 read before
/// EndShared 0x00746900)]
#[test]
fn a_move_with_its_deactivate_flag_leaves_its_owner_inactive_once_it_has_arrived() {
    // (case, drawn, flag 10, active after)
    let cases = [
        ("not drawn, flagged", false, true, false),
        ("not drawn, not flagged", false, false, true),
        ("drawn, flagged", true, true, false),
        ("drawn, not flagged", true, false, true),
    ];
    for (case, drawn, deactivate, active_after) in cases {
        let (mut s, c) = walker(drawn);
        send(&mut s, c, GOAL);
        s.w.orders_mut(c).unwrap().commands[0].set_flag(FLAG_DEACTIVATE, deactivate);
        until_over(&mut s, c);
        assert!(away(&s, c, GOAL) < ARRIVED_WITHIN, "{case}");
        assert_eq!(s.w.activity(c).unwrap().active, active_after, "{case}");
        assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, SUCCESSFUL)], "{case}");
    }
}

/// If a walk's way is walled off but for a shut door, then the move shall fail with -9 and its COMMAND_COMPLETE name
/// the door as object 2, for a walker drawn or not. [MoveUpdate 0x007A92F8, SendCommandComplete 0x00743EE8, PathBlocker
/// 0x006A7E10]
#[test]
fn a_walk_barred_by_a_shut_door_fails_with_minus_nine_naming_the_door() {
    /// The grid's cell kinds of a wall and of a shut door (`ai/pathfinding/grid.rs`).
    const WALL: u8 = 8;
    const SHUT_DOOR: u8 = 7;
    /// The column of half-metre cells the wall stands on, and the rows of its door about the walker's line.
    const WALL_COLUMN: i32 = 14;
    const DOOR_ROWS: std::ops::RangeInclusive<i32> = 19..=21;
    /// The middle of the door's cells.
    const DOOR: Vec3 = Vec3::new(7.25, 10.25, 0.0);
    for (case, drawn) in [("not drawn", false), ("drawn", true)] {
        let (mut s, c) = walker(drawn);
        s.data = Some(&COVERING);
        let ground = s.w.walk_grid_mut(s.area).unwrap();
        for row in 0..40 {
            let kind = if DOOR_ROWS.contains(&row) { SHUT_DOOR } else { WALL };
            ground.set_kind(row, WALL_COLUMN, kind);
        }
        let door = s.w.add(ObjectType::Placeable, "door", "door", s.area, DOOR);
        send(&mut s, c, GOAL);
        until_over(&mut s, c);
        let ended = complete_events(&mut s, c);
        let [e] = ended.as_slice() else {
            panic!("{case}: {ended:?}");
        };
        assert_eq!(e.data.ints()[..2], [MOVE_TO_LOCATION, PATH_ACTION_REQUIRED], "{case}");
        assert_eq!(e.data.objects()[2], door, "{case}");
        assert!(away(&s, c, GOAL) > 1.0, "{case}: short of the wall");
    }
}

/// Whenever a creature stands in a drawn walker's way, the walker shall wait or search again short of it, its move
/// never failing with -9; once the creature is gone it arrives with success and no blocker. [MoveUpdate 0x007A95DF,
/// HandleCreaturesInTheWay 0x007A3810, ReactToCreatureInTheWay 0x007A3A20, PathBlocker 0x006A7E10]
#[test]
fn a_creature_in_a_drawn_walkers_way_holds_its_move_and_never_fails_it_with_minus_nine() {
    /// Where the creature in the way stands: on the walker's line, halfway.
    const IN_THE_WAY: Vec3 = Vec3::new(7.0, 10.0, 0.0);
    let (mut s, c) = walker(true);
    let blocker = s.creature(IN_THE_WAY);
    send(&mut s, c, GOAL);
    for _ in 0..MOST_FRAMES {
        if matches!(s.bodies[&c].carrying.blocked, Blocked::Waiting(_) | Blocked::Repath) {
            break;
        }
        s.frame(FRAME_MS);
    }
    let blocked = s.bodies[&c].carrying.blocked;
    assert!(
        matches!(blocked, Blocked::Waiting(_) | Blocked::Repath),
        "it waits or searches again: {blocked:?}"
    );
    assert!(away(&s, c, IN_THE_WAY) > 0.0 && s.w.place(c).unwrap().position.x < IN_THE_WAY.x);
    assert!(complete_events(&mut s, c).is_empty(), "its move goes on");
    s.w.destroy(blocker);
    until_over(&mut s, c);
    let ended = complete_events(&mut s, c);
    let [e] = ended.as_slice() else {
        panic!("{ended:?}");
    };
    assert_eq!(e.data.ints()[..2], [MOVE_TO_LOCATION, SUCCESSFUL]);
    // Object 2 is the blocker of a -9 alone (`SendCommandComplete` 0x00743DD0, the `JNZ` at 0x00743ECB): a success's
    // event has none.
    assert_eq!(e.data.objects().get(2), None);
    assert!(away(&s, c, GOAL) < ARRIVED_WITHIN);
}

/// When a drawn walker's move ends with success, its stop shall play on until its stop clip has run out, then go idle;
/// a walker not drawn is idle when its path ends. [EndShared 0x00746900 (RequestStop 0x00A63AC0),
/// MovementController::Update 0x00A644E0 at 0x00A64589, 0x00A64580]
#[test]
fn a_drawn_walkers_stop_outlasts_its_move_until_its_stop_clip_has_run_out() {
    /// The frames the stop clip plays.
    const CLIP_FRAMES: usize = (STOP_LENGTH_MS as f32 / FRAME_MS) as usize;
    let (mut s, c) = walker(true);
    send(&mut s, c, GOAL);
    until_over(&mut s, c);
    assert_eq!(s.completes(c), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
    assert_eq!(
        s.bodies[&c].controller.motion,
        Motion::Stopping,
        "the settle still plays"
    );
    let mut frames = 0;
    while s.bodies[&c].controller.motion == Motion::Stopping {
        s.frame(FRAME_MS);
        frames += 1;
        assert!(frames <= CLIP_FRAMES, "the stop never ended");
    }
    assert_eq!(s.bodies[&c].controller.motion, Motion::Idle);
    assert!(s.bodies[&c].controller.anim.held().is_none());
    let (mut s, c) = walker(false);
    send(&mut s, c, GOAL);
    until_over(&mut s, c);
    assert_eq!(s.bodies[&c].controller.motion, Motion::Idle, "not drawn");
}

/// When a script clears a drawn walker's move mid-way, the move's end shall drop the walk before the shared end's stop:
/// the walker stands where the clear found it, idle, with no stop clip. [MoveToLocationEnd 0x00746D60, DropWalk
/// 0x006A2A20, EndShared 0x00746900 (RequestStop 0x00A63AC0)]
#[test]
fn a_drawn_walk_cleared_mid_way_stops_where_it_is_with_no_stop_clip() {
    /// How far the walker is on its way when its move is cleared, metres.
    const ON_ITS_WAY: f32 = 1.5;
    let (mut s, c) = walker(true);
    send(&mut s, c, GOAL);
    while away(&s, c, START) < ON_ITS_WAY {
        s.frame(FRAME_MS);
    }
    let there = s.w.place(c).unwrap().position;
    s.clear(c, true);
    s.frames(3);
    assert_eq!(s.previous(c), MOVE_TO_LOCATION);
    assert_eq!(away(&s, c, there), 0.0, "it stands where the clear found it");
    assert_eq!(s.bodies[&c].controller.motion, Motion::Idle);
    assert!(s.clips[&c].stops.is_empty(), "no stop clip");
}

/// `AddCommand(OBJECT_SELF, CommandWait(1.0))`, then `SetLocalInt(OBJECT_SELF, "held",
/// GetCommandQueueSize(OBJECT_SELF))`.
fn queue_a_wait_and_count_the_queue() -> Vec<Op> {
    vec![
        Op::Const(I(0)),
        Op::Const(I(0)),
        Op::Const(I(0)),
        Op::Const(F(1.0)),
        Op::Action {
            command: COMMAND_WAIT,
            args: 1,
        },
        Op::SelfObject,
        Op::Action {
            command: ADD_COMMAND,
            args: 5,
        },
        Op::MovSp(-4),
        Op::SelfObject,
        Op::Action {
            command: GET_COMMAND_QUEUE_SIZE,
            args: 1,
        },
        Op::Const(Value::String("held".into())),
        Op::SelfObject,
        Op::Action {
            command: SET_LOCAL_INT,
            args: 3,
        },
    ]
}

/// When a move with its deactivate flag ends in the owner's step, the owner shall in this order: run its
/// COMMAND_COMPLETE, then deactivate, dropping what it queued. [StepCommands 0x0073D320, SendCommandComplete
/// 0x00743EFA, MoveToLocationEnd 0x00746D60, EndShared 0x00746900; success at the head and failure in the step]
#[test]
fn a_moves_immediate_end_runs_its_handler_before_it_deactivates_the_owner() {
    // (case, whether the walker stands, its result)
    let cases = [("arrives", false, SUCCESSFUL), ("stands and fails", true, INVALID_PATH)];
    for (case, stands, result) in cases {
        let (mut s, c) = walker(true);
        s.listen(c, on(COMMAND_COMPLETE, queue_a_wait_and_count_the_queue()));
        if stands {
            s.data = Some(&STANDING);
        }
        send(&mut s, c, GOAL);
        s.w.orders_mut(c).unwrap().commands[0].set_flag(FLAG_DEACTIVATE, true);
        let mut frames = 0;
        while s.ran(c, COMMAND_COMPLETE) == 0 {
            s.w.activity_mut(c).unwrap().ai_level.level = COUNTED_LEVEL;
            s.frame(FRAME_MS);
            frames += 1;
            assert!(frames < MOST_FRAMES, "{case}: the move never ended");
        }
        assert_eq!((s.seen(c, "i0"), s.seen(c, "i1")), (MOVE_TO_LOCATION, result), "{case}");
        assert_eq!(s.seen(c, "held"), 1, "{case}: its Wait queued as the handler ran");
        assert_eq!(s.seen(c, "prev"), MOVE_TO_LOCATION, "{case}");
        assert!(!s.w.activity(c).unwrap().active, "{case}: inactive after it");
        assert_eq!((s.current(c), s.waiting(c)), (0, vec![]), "{case}: the Wait dropped");
    }
}

// The walk through places.

/// When a walker through places comes within 1.5 m of each place but the last, the walk shall immediately run
/// REACHED_WAYPOINT (0x4F) on its own script. [MoveToMultiLocations 0x007A9BD0, RunEventScript at 0x007AA12D, the
/// radius 0x00B03BE8; creator itself, int 0 the index, int 1 the count]
#[test]
fn a_walker_through_places_tells_its_own_script_at_each_place_but_the_last() {
    /// Within this of a place the walker has not yet come: it is told well before it stands there.
    const TOLD_BEFORE: f32 = 1.0;
    /// The band's slack past its radius (`WithinBand` 0x007A3090, the double at 0x00AF70B0).
    const BAND_SLACK: f32 = 0.05;
    let (mut s, c) = walker(true);
    s.listen(c, Vec::new());
    walk_through(&mut s, c);
    let mut frames = 0;
    while s.ran(c, EVENT_REACHED) == 0 {
        s.frame(FRAME_MS);
        frames += 1;
        assert!(frames < MOST_FRAMES, "never told");
    }
    let from_first = away(&s, c, PLACES[0]);
    assert!(
        from_first > TOLD_BEFORE && from_first <= PASS_RADIUS + BAND_SLACK,
        "told as it comes within a metre and a half: {from_first}"
    );
    let creator = s.cmd(c, GET_LOCAL_OBJECT, &[O(c), Value::String("creator".into())]);
    assert_eq!(
        (s.seen(c, "kind"), creator),
        (EVENT_REACHED, vec![O(c)]),
        "on its own script, from itself"
    );
    assert_eq!((s.seen(c, "i0"), s.seen(c, "i1")), (0, PLACES.len() as i32));
    assert_eq!(s.seen(c, "cur"), MOVE_TO_POINTS, "the walk still under way");
    while s.ran(c, EVENT_REACHED) == 1 {
        s.frame(FRAME_MS);
        frames += 1;
        assert!(frames < MOST_FRAMES, "never told of the second");
    }
    assert_eq!((s.seen(c, "i0"), s.seen(c, "i1")), (1, PLACES.len() as i32));
    while s.current(c) != 0 {
        s.frame(FRAME_MS);
        frames += 1;
        assert!(frames < MOST_FRAMES, "the walk never ended");
    }
    assert_eq!(s.ran(c, EVENT_REACHED), PLACES.len() as i32 - 1, "none at the last");
    assert!(away(&s, c, PLACES[2]) < 0.5);
    assert_eq!(s.completes(c), [(MOVE_TO_POINTS, SUCCESSFUL)]);
}

/// If a waypoint's REACHED_WAYPOINT script clears its walk's commands, then the walk shall end once, with -2 and a
/// queued COMMAND_COMPLETE, and tell of no other place. [RunCurrentCommand 0x0073CC4B, ClearCurrentCommand 0x0073C730]
#[test]
fn a_waypoints_event_that_clears_its_walk_ends_it_once_with_minus_two() {
    let (mut s, c) = walker(true);
    // ClearAllCommands(OBJECT_SELF, TRUE).
    #[rustfmt::skip]
    let clear = vec![
        Op::Const(I(1)),
        Op::SelfObject,
        Op::Action { command: CLEAR_ALL_COMMANDS, args: 2, },
    ];
    s.listen(c, on(EVENT_REACHED, clear));
    walk_through(&mut s, c);
    let mut frames = 0;
    while s.ran(c, EVENT_REACHED) == 0 {
        s.frame(FRAME_MS);
        frames += 1;
        assert!(frames < MOST_FRAMES, "never told");
    }
    assert_eq!((s.current(c), s.previous(c)), (0, MOVE_TO_POINTS));
    assert_eq!(s.ran(c, COMMAND_COMPLETE), 0, "its event queued, not run");
    s.frames(20);
    assert_eq!(s.ran(c, EVENT_REACHED), 1);
    assert_eq!(s.completes(c), [(MOVE_TO_POINTS, CLEARED)]);
}

/// When a creature's walk through places starts, the owner's step shall immediately put on its list a walk (sub-action
/// 52) carrying out that command through its places, ending nothing itself. [MoveToPointsStart 0x00745846, 0x0074584F]
#[test]
fn a_walk_through_places_starts_under_way_through_its_commands_places() {
    let (mut w, c) = mover(through_points());
    step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
    let current = w.orders(c).unwrap().current.clone().expect("under way");
    let walk = points_walk(&w, c).expect("the walk under way");
    assert_eq!((current.kind, current.id), (MOVE_TO_POINTS, walk.points.command));
    assert_eq!(walk.points.walk.places.len(), 2);
    let saved = w.orders(c).unwrap().sub_actions.saved(&current);
    assert_eq!(
        saved[0].kind, SUBACTION_MOVE_POINTS,
        "a save writes the walk as sub-action 52"
    );
    assert!(!w.finished(c));
    assert!(completes(&mut w, c).is_empty(), "the start ends nothing");
}

/// When a creature's walk through places starts, its walk shall immediately keep as its int 2 the movement mode: 1 in
/// combat (the state exactly 1) or with the template's WeaponsDrawn, else 2. [MoveToPointsStart 0x0074583A,
/// GetMovementMode 0x00745250, IsInCombat 0x006A2580]
#[test]
fn a_walk_through_places_keeps_the_movement_mode_as_its_int_2() {
    // (case, the combat state, WeaponsDrawn, the mode)
    let cases: [(&str, Option<i32>, bool, i32); 5] = [
        ("out of combat", None, false, 2),
        ("weapons drawn", None, true, 1),
        ("in combat", Some(1), false, 1),
        ("in combat, weapons drawn", Some(1), true, 1),
        ("a combat state other than 1", Some(2), false, 2),
    ];
    for (case, combat, drawn, mode) in cases {
        let (mut w, c) = mover(through_points());
        if let Some(state) = combat {
            w.creature_data_mut(c).combat.set_state(CombatState::from_script(state));
        }
        if drawn {
            w.creature_data_mut(c).combat.set_keeps_weapons_drawn(true);
        }
        step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
        let current = w.orders(c).unwrap().current.clone().expect("under way");
        let saved = w.orders(c).unwrap().sub_actions.saved(&current);
        assert_eq!(saved[0].data.ints()[2], mode, "{case}: the save's int 2");
        assert_eq!(points_walk(&w, c).expect("the walk").points.mode, mode, "{case}");
    }
}

/// When a soft clear comes while a walk (through places, to a use spot, to an object) is the front sub-action, the
/// clear shall immediately end the command with -2. [MoveToPointsStart 0x0074583F, MoveToObjectStart 0x00747093 (added
/// interruptible), ClearCurrentCommand 0x0073C730]
#[test]
fn a_soft_clear_ends_a_walk_under_way_with_minus_two() {
    let at = Vec3::new(3.0, 0.0, 0.0);
    // (case, the world and walker with its walk under way, the command's type)
    let through = || {
        let (mut w, c) = mover(through_points());
        step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
        (w, c)
    };
    let to_placeable = || {
        let (mut w, c, _) = use_fixture(ObjectType::Creature, at, |t| move_to_object(t, 1.0, 0.0));
        let mut host = spot_body();
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        (w, c)
    };
    let to_creature = || {
        let (mut w, c, _) = following(at);
        step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
        (w, c)
    };
    let cases: [(&str, &dyn Fn() -> (World, u32), i32); 3] = [
        ("a walk through places", &through, MOVE_TO_POINTS),
        ("a walk to a placeable's use spot", &to_placeable, MOVE_TO_OBJECT),
        ("a walk to a creature within a range", &to_creature, MOVE_TO_OBJECT),
    ];
    for (case, walking, kind) in cases {
        let (mut w, c) = walking();
        assert!(!w.finished(c), "{case}: under way");
        assert!(
            w.orders(c)
                .unwrap()
                .sub_actions
                .entries()
                .first()
                .is_some_and(|e| !e.uninterruptible),
            "{case}"
        );
        assert!(
            w.clear_current_command(&NoTables, c, false, false),
            "{case}: a soft clear ends it"
        );
        assert!(w.orders(c).unwrap().current.is_none(), "{case}");
        assert_eq!(
            w.orders(c).unwrap().previous.as_ref().map(|q| q.kind),
            Some(kind),
            "{case}"
        );
        assert_eq!(completes(&mut w, c), [(kind, CLEARED)], "{case}");
    }
}

// The walk's own rules.

/// When a creature waits for one in its way with time left, the body's movement shall immediately drop its walk: idle,
/// no path, no speed, no stop clip, no stamp; a wait run out drops nothing. [CCCreature::UpdateMovement 0x006BB8E7,
/// DropWalk 0x006A2A20]
#[test]
fn a_wait_for_a_creature_in_the_way_with_time_left_drops_the_walk() {
    let goal = Vec3::new(2.0, 0.0, 0.0);
    let walking = || MovementController::<()> {
        motion: Motion::Moving,
        speed: 1.5,
        path: vec![Vec3::ZERO, Vec3::X, goal],
        next: 1,
        ..Default::default()
    };
    // (case, the wait's time left, whether dropped)
    for (case, left, drops) in [("time left", 100, true), ("run out", 0, false)] {
        let mut carrying = Carrying {
            blocked: Blocked::Waiting(left),
        };
        let mut walker = walking();
        assert_eq!(carrying.movement_tick(&mut walker, 16), drops, "{case}");
        if drops {
            assert_eq!(walker.motion, Motion::Idle, "{case}");
            assert!(walker.path.is_empty(), "{case}");
            assert_eq!(walker.speed, 0.0, "{case}");
            assert!(!walker.stop_pending, "{case}: no stop clip");
            assert!(!walker.obstacle_due, "{case}: no stamp");
        } else {
            assert_eq!((walker.motion, walker.path.len()), (Motion::Moving, 3), "{case}");
        }
    }
}

/// When a walk's path search is fresh, it shall ask the body's stop only for a walk not yet begun: a retarget, a
/// re-goal, a re-path and a use's retry keep the walker's movement. [MoveUpdate 0x007A9130 (StopMovement(!flag 0)
/// 0x006A9430)]
#[test]
fn only_a_new_walks_search_asks_the_bodys_stop() {
    // (case, the search, whether it asks the stop)
    let cases = [
        ("a new walk's", Search::First, true),
        ("a retarget", Search::Retarget, false),
        ("a re-goal", Search::Regoal, false),
        ("a re-path", Search::Repath, false),
        ("a use's retry", Search::Respot, false),
    ];
    for (case, kind, asks) in cases {
        assert_eq!(kind.asks_stop(), asks, "{case}");
    }
}

/// An undrawn creature's move step reads `MovementController::GetSpeed` (0x00A63120) using the controller's
/// `SetCombatSpeed` flag (+0xF9, `CommandHost::combat_speed`) rather than `CCCreature::IsInCombat`: when the flag is
/// set (e.g. a template keeping weapons drawn out of combat), both walking and running take `Game_CbtSpeed` or
/// `Game_CbtStrFSpeed` with a move target; when the flag is clear even in combat state 1, walking takes
/// `Game_WalkSpeed` and running takes `Game_RunSpeed` (#552).
///
/// The move target is the move update's own to give: each run asks `IsWithinCombatApproachRange` (0x006A8380) for the
/// walk's goal and sets its answer or clears the target (`MoveUpdate` 0x007A9130: `SetMoveTarget` at 0x007A9430, else
/// `ClearMoveTarget` 0x00742D30), whatever clips the body has. A creature out of combat, or in combat with no attack
/// target, is answered none, so a move target the controller held before the update is cleared before the frame's
/// speed is read and the strafing speed is never taken.
#[test]
fn undrawn_move_uses_combat_speed_flag_independent_of_combat_state() {
    const WALK: f32 = 1.6;
    const RUN: f32 = 5.2;
    const COMBAT: f32 = 3.8;
    const STRAFE: f32 = 2.4;
    const SPEEDS: Tables = Tables {
        floats: &[
            (
                crate::tables::apr_base::ID,
                "Game_WalkSpeed",
                crate::test_support::ANY,
                WALK,
            ),
            (
                crate::tables::apr_base::ID,
                "Game_RunSpeed",
                crate::test_support::ANY,
                RUN,
            ),
            (
                crate::tables::apr_base::ID,
                "Game_CbtSpeed",
                crate::test_support::ANY,
                COMBAT,
            ),
            (
                crate::tables::apr_base::ID,
                "Game_CbtStrFSpeed",
                crate::test_support::ANY,
                STRAFE,
            ),
        ],
        ..Tables::NONE
    };
    // (case, SetCombatSpeed flag, CombatState::InCombat, running, goal x, a move target held before the update,
    // expected target_speed)
    // A long path in combat forces running (`runs` 0x00A62E00), whereas a short path (1.0 m) stays walking.
    #[rustfmt::skip]
    let cases = [
        ("combat flag set, out of combat, walking, no target",     true,  false, false, 6.0, false, COMBAT),
        ("combat flag set, out of combat, running, no target",     true,  false, true,  6.0, false, COMBAT),
        ("combat flag set, out of combat, walking, a target held", true,  false, false, 6.0, true,  COMBAT),
        ("combat flag set, out of combat, running, a target held", true,  false, true,  6.0, true,  COMBAT),
        ("combat flag clear, in combat, walking, no target",       false, true,  false, 1.0, false, WALK),
        ("combat flag clear, in combat, running, no target",       false, true,  true,  6.0, false, RUN),
        ("combat flag clear, in combat, walking, a target held",   false, true,  false, 1.0, true,  WALK),
        ("combat flag clear, in combat, running, a target held",   false, true,  true,  6.0, true,  RUN),
    ];
    for (case, combat_speed, in_combat, running, dist, held, expected) in cases {
        let goal = Vec3::new(dist, 0.0, 0.0);
        let mut command = move_order(goal, &[]);
        command.set_flag(FLAG_RUN, running);
        let (mut w, c) = mover(command);
        let area = w.place(c).unwrap().area;
        crate::world::objects::scene::set_visible(
            &mut crate::scripting::delivery::functions(&mut w).game,
            c,
            false,
            0.0,
        );
        crate::world::objects::scene::set_visibility_immediate(&mut w, c, false);
        assert!(
            !crate::world::objects::scene::controller_drawn(&w, c),
            "{case}: creature must be undrawn"
        );
        if in_combat {
            into_combat(&mut w, c);
        }
        let mut host = Bare {
            combat_speed,
            ..Bare::default()
        };
        if held {
            // Nobody's attack target: the move update is answered none for it.
            let foe = w.add(ObjectType::Creature, "foe", "", area, Vec3::new(dist, 1.0, 0.0));
            host.controller.take_move_target(Some(foe));
        }
        let mut grid = open_ground();
        for i in 0..3 {
            step_with(&mut w, &mut host, c, i as f32 * 0.05, Some(&mut grid), Some(&SPEEDS));
        }
        assert_eq!(host.controller.motion, Motion::Moving, "{case}: controller moving");
        assert_eq!(host.controller.running, running, "{case}: controller gait");
        assert_eq!(
            host.controller.move_target, None,
            "{case}: the move update clears the move target"
        );
        assert!(
            (host.controller.target_speed - expected).abs() < 1e-5,
            "{case}: target_speed {}, expected {expected}",
            host.controller.target_speed
        );
    }
}

/// RequestPath moves a blocked goal toward the walker before IsLongPath reads it
/// (0x0073ED5C, 0x007A93B7, 0x00A62E50). The arrival band still uses the requested point.
#[test]
fn a_retarget_uses_the_repaired_goal_for_gait() {
    let mut grid = open_ground();
    let start = Vec3::new(0.45, 0.25, 0.0);
    let first = grid.centre(10, 13);
    let blocked = Vec3::new(2.55, 0.25, 0.0);
    grid.set_kind(10, 15, 8);
    let (mut w, c) = mover(move_order(first, &[]));
    w.move_place(c, Some(start), None);
    let mut host = Bare {
        here: start,
        ..Bare::default()
    };
    step_on(&mut w, &mut host, c, 0.0, &mut grid);
    crate::game::party::follow::issue_move(
        &mut crate::game::Game::bare(&mut w),
        c,
        place(blocked, 0.0),
        true,
        true,
        0,
    );
    step_on(&mut w, &mut host, c, 0.05, &mut grid);
    let goal = host.controller.search.as_ref().unwrap().goal();
    assert_eq!(front_walk(&w, c).unwrap().band.unwrap().goal, blocked.xy());
    assert_eq!(host.controller.path.as_slice(), &[start, first, goal]);
    assert!(
        start.distance(blocked) > 2.0 && start.distance(goal) <= 2.0,
        "{start:?} -> {goal:?}"
    );
    assert_eq!(host.controller.motion, Motion::Moving);
    assert!(!host.controller.running, "the repaired path is short enough to walk");
}

#[test]
fn retarget_updates_the_arrival_band_and_recovery_goal() {
    let a = Vec3::new(1.5, 0.0, 0.0);
    let b = Vec3::new(3.0, 0.0, 0.0);
    let (mut w, c) = mover(move_order(a, &[]));
    let mut host = Bare::default();
    let mut grid = open_ground();
    step_on(&mut w, &mut host, c, 0.0, &mut grid);
    let id = w.under_way(c).unwrap().id;
    crate::game::party::follow::issue_move(&mut crate::game::Game::bare(&mut w), c, place(b, 0.0), true, true, 0);
    step_on(&mut w, &mut host, c, 0.05, &mut grid);
    assert_eq!(w.under_way(c).unwrap().id, id);
    assert_eq!(host.controller.path.last(), Some(&b));
    let walk = front_walk(&w, c).unwrap();
    assert_eq!((walk.goal, walk.band.unwrap().goal), (Some(b), b.xy()));
    host.here = a;
    step_on(&mut w, &mut host, c, 0.1, &mut grid);
    assert!(walking(&w, c));
    host.here = b;
    host.controller.next = host.controller.path.len();
    step_on(&mut w, &mut host, c, 0.15, &mut grid);
    assert_eq!(ends_by_next(&mut w, c), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
}

#[test]
fn an_unfinished_singleton_does_not_complete_a_move() {
    use crate::ai::pathfinding::contract_support::{Answer, centre, request_once, walled};
    let mut grid = walled(None);
    let start = centre(&grid, 2, 7);
    let goal = centre(&grid, 2, 9);
    assert!(matches!(request_once(&grid,&mut None,start,goal,None).answer,
        Answer::Path{points,done:false} if points == [start.extend(0.0)]));
    let (mut w, c) = mover(move_order(goal.extend(0.0), &[]));
    w.activity_mut(c).unwrap().ai_level.level = 2;
    w.move_place(c, Some(start.extend(0.0)), None);
    let mut host = Bare {
        here: start.extend(0.0),
        ..Default::default()
    };
    for i in 0..40 {
        step_elapsed(&mut w, &mut host, c, i as f32 * 0.1, Some(&mut grid), None, 100.0);
        assert!(!w.finished(c), "a provisional path is not arrival");
        if w.under_way(c).is_none() {
            break;
        }
    }
    assert_eq!(completes(&mut w, c), [(MOVE_TO_LOCATION, INVALID_PATH)]);
}

#[test]
fn multi_location_stall_uses_the_creatures_update_clock() {
    for update_ms in [200.0, 300.0] {
        let mut command = through_points();
        command.vectors = crate::game::commands::points_vectors(command.points()[1..].to_vec());
        command.ints[4] = 1;
        let (mut w, c) = mover(command);
        w.activity_mut(c).unwrap().ai_level.level = 2;
        let mut host = Bare::default();
        let mut grid = open_ground();
        for i in 0..41 {
            step_elapsed(
                &mut w,
                &mut host,
                c,
                i as f32 * update_ms / 1000.0,
                Some(&mut grid),
                None,
                update_ms,
            );
            if update_ms == 200.0 && i == 10 {
                assert_eq!(completes(&mut w, c), [(MOVE_TO_POINTS, INVALID_PATH)]);
                break;
            }
            assert!(w.under_way(c).is_some() && !w.finished(c));
        }
    }
}

/// A walk through `places` on the x axis, metres from the origin.
fn through_xs(places: &[f32]) -> CommandData {
    let mut command = through_points();
    command.vectors = crate::game::commands::points_vectors(places.iter().map(|&x| Vec3::new(x, 0.0, 0.0)));
    command.ints[4] = places.len() as i32;
    command
}

/// A save clears flag 0, so the first run after loading searches again about the adjusted places in sub-action 52.
/// The command keeps the original places. [SubAction::Write 0x00743D2E, MoveToMultiLocations 0x007A9CF3-0x007A9D32]
#[test]
fn a_loaded_multi_move_replans_from_its_saved_waypoints() {
    use crate::ai::multi_move::PLACES_FIRST_VECTOR;

    let (mut before, c) = mover(through_xs(&[3.0, 3.5]));
    // Both places snap to the same free spot between them.
    let adjusted = Vec3::new(3.25, 0.25, 0.0);
    let mut host = Bare {
        landing: Some(adjusted),
        ..Bare::default()
    };
    step_on(&mut before, &mut host, c, 0.0, &mut open_ground());
    let (queue, current, steps) = before.saved_commands(c, &|_, _| None);
    let original = &current.as_ref().unwrap().data.vectors()[PLACES_FIRST_VECTOR..];
    let saved = &steps.as_ref().unwrap()[0];
    assert_eq!(saved.kind, SUBACTION_MOVE_POINTS);
    assert_eq!(&saved.data.vectors()[PLACES_FIRST_VECTOR..], &[adjusted; 2]);
    assert_ne!(original, &[adjusted; 2]);
    assert_eq!(&saved.data.ints()[5..=6], &[0, 1]);

    let (mut after, _, d) = live();
    after.load_commands(d, current.as_ref(), &queue, steps);
    let walk = &points_walk(&after, d).unwrap().points.walk;
    assert!(!walk.begun);
    assert_eq!(walk.places, [adjusted; 2]);
    assert_eq!((walk.current, walk.ahead), (0, 1));

    // With no further adjustment, the saved goals must survive the first step and a second save.
    let mut resumed = Bare::default();
    step_on(&mut after, &mut resumed, d, 0.0, &mut open_ground());
    assert_eq!(resumed.jump_asked.take().unwrap().0, adjusted);
    let (_, command, steps) = after.saved_commands(d, &|_, _| None);
    assert_eq!(&command.unwrap().data.vectors()[PLACES_FIRST_VECTOR..], original);
    assert_eq!(&steps.unwrap()[0].data.vectors()[PLACES_FIRST_VECTOR..], &[adjusted; 2]);
}

/// When a walk through places runs its move update (the walks' one, with 7), the move update shall answer 0 with
/// nothing searched while its walker waits out a creature in its way, answer -4 with no path (flag 4 still set: the
/// walk's failure) and 1 within the last place's band in the update that searched (the walk done). [MoveUpdate
/// 0x007A9130: 0x007A9190, 0x007A9310, 0x007A935F-0x007A93D5, WithinBand at 0x007A964C; MoveToMultiLocations
/// 0x007A9BD0: 0x007A9E46, 0x007A9E5D]
#[test]
fn a_walk_through_places_move_update_waits_fails_or_arrives() {
    let (mut w, c) = mover(through_points());
    let mut host = Bare::default();
    host.carrying.blocked = Blocked::Waiting(300);
    step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
    let walk = &points_walk(&w, c).expect("waiting").points.walk;
    assert!(!walk.begun && walk.new_goal, "waiting: nothing searched, flag 3 kept");
    assert!(host.controller.path.is_empty() && completes(&mut w, c).is_empty());
    // No walk grid: no path, the walker stopped and the walk failed.
    let (mut w, c) = mover(through_points());
    let mut host = Bare::default();
    step_elapsed(&mut w, &mut host, c, 0.0, None, None, BENCH_MS);
    assert!(host.controller.path.is_empty());
    assert_eq!(completes(&mut w, c), [(MOVE_TO_POINTS, INVALID_PATH)]);
    // A last place where the walker stands: searched and found within its band in the same update, done.
    let (mut w, c) = mover(through_xs(&[0.0]));
    step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
    assert_eq!(ends_by_next(&mut w, c), [(MOVE_TO_POINTS, SUCCESSFUL)]);
}

/// While a walk through places searches ahead (the move update with 9), the move update shall search the next leg on
/// the alternate path and neither walk nor end there, even with the walker within the next place's band; the walker
/// keeps its own path. [MoveUpdate 0x007A9130: 0x007A93D5 (bit 2); MoveToMultiLocations 0x007A9BD0: 0x007AA05D]
#[test]
fn a_walk_through_places_look_ahead_never_walks() {
    let (mut w, c) = mover(through_xs(&[3.0, 0.0, 4.0]));
    let mut host = Bare::default();
    step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
    let points = &points_walk(&w, c).expect("under way").points;
    assert_eq!(
        (points.walk.ahead, points.walk.ahead_ready),
        (1, false),
        "the next leg searched"
    );
    let mut slots = points.slots.clone();
    assert!(slots.has_alternate_path());
    slots.create_alternate_path();
    let ahead = slots.current().path.clone();
    assert_eq!(
        ahead.last().map(|p| p.x.round()),
        Some(0.0),
        "the next leg kept: {ahead:?}"
    );
    assert_eq!(host.controller.path.last().map(|p| p.x.round()), Some(3.0));
    assert!(!w.finished(c) && completes(&mut w, c).is_empty());
}

#[test]
fn an_unlisted_melee_attacker_advances_on_its_command_updates() {
    use crate::world::objects::scene;
    const SPEEDS: Tables = Tables {
        floats: &[(
            crate::tables::apr_base::ID,
            "Game_CbtSpeed",
            crate::test_support::ANY,
            1.5,
        )],
        ..Tables::NONE
    };
    let (mut w, area, c) = live();
    let foe = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
    set_health(&mut w, foe, 10.0);
    into_combat(&mut w, c);
    w.activity_mut(c).unwrap().ai_level.level = 2;
    scene::set_visible(&mut crate::scripting::delivery::functions(&mut w).game, c, false, 0.0);
    scene::set_visibility_immediate(&mut w, c, false);
    assert!(!scene::controller_drawn(&w, c));
    queue(
        &mut w,
        c,
        CommandData {
            kind: ATTACK,
            objects: vec![foe],
            ..CommandData::default()
        },
    );
    let (mut host, mut grid) = (Bare::default(), open_ground());
    for i in 0..30 {
        step_with(&mut w, &mut host, c, i as f32 * 0.05, Some(&mut grid), Some(&SPEEDS));
    }
    // Not drawn, the attack's own move update steps it (0x007A94EC to 0x007A9521) toward its ring place.
    let at = w.place(c).unwrap();
    assert!(at.position.x > 0.5, "it walked toward its target: {:?}", at.position);
    assert_eq!(at.orientation, host.controller.orientation);
}

/// MoveUpdate (0x007A935F) walks the first non-4 answer immediately. It rechecks the gait as the search
/// grows the path if the controller has stopped. A previous approach's timeout belongs to neither update.
#[test]
fn multi_move_walks_the_first_path_and_resumes_a_grown_path() {
    use crate::ai::pathfinding::contract_support::{centre, walled};
    use crate::game::approach::Approach;
    let mut grid = walled(Some((8, 20)));
    let start = centre(&grid, 2, 1).extend(0.0);
    let goal = centre(&grid, 2, 23).extend(0.0);
    let mut command = through_xs(&[goal.x]);
    command.vectors = crate::game::commands::points_vectors([goal]);
    let (mut w, c) = mover(command);
    w.activity_mut(c).unwrap().ai_level.level = COUNTED_LEVEL;
    w.move_place(c, Some(start), None);
    let mut host = Bare {
        here: start,
        ..Bare::default()
    };
    let timer = &mut w.creature_data_mut(c).timers.approach;
    *timer = Approach::new(0.1);
    timer.tick_approach_timer(200.0);
    step_on(&mut w, &mut host, c, 0.0, &mut grid);
    assert!(points_walk(&w, c).unwrap().walk.searching.is_some());
    step_on(&mut w, &mut host, c, 0.05, &mut grid);
    let walk = &points_walk(&w, c).unwrap().walk;
    assert!(walk.growing.is_some() && walk.stall.is_stalling());
    assert_eq!(w.creature_data(c).timers.approach.countdown_ms, -100);
    assert!(!host.controller.running);
    into_combat(&mut w, c);
    host.controller.set_state(Motion::Moving);
    step_on(&mut w, &mut host, c, 0.1, &mut grid);
    assert!(!host.controller.running, "a moving walker keeps its gait");
    host.controller.set_state(Motion::Idle);
    host.controller.anim = Default::default();
    step_on(&mut w, &mut host, c, 0.15, &mut grid);
    assert!(host.controller.running, "an idle walker takes the combat run");
}

/// MoveToMultiLocations (0x007A9BD0) can consume a nonzero result without ending the command.
/// A stall requests a stop, while FilterMoveResult (0x007A3190) alone does not touch the controller.
#[test]
fn intermediate_waypoint_failure_does_not_drop_the_walk() {
    for held in [false, true] {
        let (mut w, c) = mover(through_xs(&[3.0, 4.0]));
        w.activity_mut(c).unwrap().ai_level.level = COUNTED_LEVEL;
        let mut host = Bare::default();
        let mut grid = open_ground();
        step_on(&mut w, &mut host, c, 0.0, &mut grid);
        host.controller.set_state(Motion::Moving);
        if held {
            disable_movement(&mut w, c);
        }
        for i in 1..=12 {
            step_elapsed(&mut w, &mut host, c, i as f32 * 0.2, Some(&mut grid), None, 200.0);
            if points_walk(&w, c).unwrap().points.walk.current == 1 {
                break;
            }
        }
        assert_eq!(points_walk(&w, c).unwrap().points.walk.current, 1);
        assert_eq!(
            host.controller.motion,
            if held { Motion::Moving } else { Motion::Stopping }
        );
    }
}

/// MoveUpdate calls KeepWalkerOutOfConversation (0x007A3B90) after checking combat blockers too.
#[test]
fn a_melee_attack_walk_stays_out_of_a_conversation() {
    use crate::gui::GameMode;
    let (mut w, area, c) = live();
    let foe = creature(&mut w, area, 0, Vec3::new(0.0, 4.0, 0.0));
    set_health(&mut w, foe, 10.0);
    into_combat(&mut w, c);
    w.ask_and_take(GameMode::Explore, true);
    w.ask_and_take(GameMode::Dialog, true);
    w.conversation_state_mut()
        .keep_out
        .around(Vec3::new(0.0, 1.5, 0.0), Vec3::new(0.0, 3.0, 0.0));
    queue(
        &mut w,
        c,
        CommandData {
            kind: ATTACK,
            objects: vec![foe],
            ..CommandData::default()
        },
    );
    let mut host = Bare::default();
    let mut grid = open_ground();
    for i in 0..3 {
        step_on(&mut w, &mut host, c, i as f32 * 0.05, &mut grid);
    }
    assert!(matches!(steps(&w, c)[..], [SubAction::ApproachMelee(_), ..]));
    assert_eq!(host.carrying.blocked, Blocked::Waiting(i32::MAX));
    assert!(w.conversation_state().keep_out.kept.contains(&c));
}

#[test]
fn a_restored_follow_runs_to_the_redirected_destination() {
    // PartyFollow writes the step without changing the order (0x00761042).
    // A save between that write and the next MoveUpdate has two different destinations.
    let (mut w, _, c) = live();
    let goal = Vec3::new(0.0, 3.0, 0.0);
    let mut order = move_order(Vec3::new(3.5, 0.0, 0.0), &[]);
    order.set_flag(FLAG_RUN, false);
    let mut step = crate::game::commands::Subaction {
        kind: crate::game::commands::SUBACTION_APPROACH_POINT,
        ..Default::default()
    };
    step.data.set_vector(0, goal);
    step.data.set_vector(1, goal);
    step.data.set_flag(FLAG_RUN, 1);
    step.data.set_flag(crate::game::commands::FLAG_REGOAL, 1);
    w.restore_commands(c, Some(order), vec![], Some(vec![step]));
    let mut host = Bare::default();
    step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
    let (_, order, steps) = w.saved_commands(c, &|_, _| None);
    assert!(!order.unwrap().data.is_flag_set(crate::game::commands::FLAG_REGOAL));
    assert!(!steps.unwrap()[0].data.is_flag_set(crate::game::commands::FLAG_REGOAL));
    assert_eq!(host.controller.path.last(), Some(&goal));
    assert!(host.controller.running);
}

#[test]
fn a_redirect_while_searching_consumes_the_order_once_and_keeps_the_new_band() {
    use crate::ai::pathfinding::contract_support::centre;
    use crate::game::commands::FLAG_REGOAL;
    let (mut w, c, mut host, mut grid, goal) = move_around_wall();
    step_on(&mut w, &mut host, c, 0.0, &mut grid);
    assert!(front_walk(&w, c).unwrap().searching.is_some());
    let to = centre(&grid, 2, 5).extend(0.0);
    crate::game::party::follow::issue_move(&mut crate::game::Game::bare(&mut w), c, place(to, 0.0), true, true, 0);
    host.carrying.blocked = Blocked::Waiting(300);
    step_on(&mut w, &mut host, c, 0.05, &mut grid);
    assert!(w.under_way(c).unwrap().flag(FLAG_REGOAL));
    assert_eq!(front_walk(&w, c).unwrap().goal, Some(goal));
    host.carrying.blocked = Blocked::Repath;
    step_on(&mut w, &mut host, c, 0.1, &mut grid);
    assert!(!w.under_way(c).unwrap().flag(FLAG_REGOAL));
    let walk = front_walk(&w, c).unwrap();
    assert_eq!(walk.goal, Some(to));
    assert_eq!(walk.band.unwrap().goal, to.xy());
    assert_eq!(walk.band.unwrap().float2, 0.5);
    assert_eq!(host.controller.path.last(), Some(&to));
}

#[test]
fn a_second_click_during_the_party_delay_keeps_the_wait_but_replaces_the_goal() {
    let mut command = move_order(Vec3::X, &[]);
    command.set_int(crate::game::party::follow::MOVE_DELAY, 300);
    let (mut w, c) = mover(command);
    let mut host = Bare::default();
    let mut grid = open_ground();
    step_on(&mut w, &mut host, c, 0.0, &mut grid);
    let to = Vec3::Y * 3.0;
    crate::game::party::follow::issue_move(&mut crate::game::Game::bare(&mut w), c, place(to, 0.0), true, true, 900);
    step_on(&mut w, &mut host, c, 0.1, &mut grid);
    assert!(waiting_to_set_off(&w, c));
    for i in 3..=8 {
        step_on(&mut w, &mut host, c, i as f32 * 0.05, &mut grid);
    }
    assert_eq!(host.controller.path.last(), Some(&to));
    assert!(host.controller.running);
}

#[test]
fn a_new_walk_observes_a_blocker_wait_inherited_from_the_last_order() {
    let to = Vec3::Y * 3.0;
    let (mut w, c) = mover(move_order(to, &[]));
    let mut host = Bare::default();
    host.carrying.blocked = Blocked::Waiting(300);
    let mut grid = open_ground();
    step_on(&mut w, &mut host, c, 0.0, &mut grid);
    assert_eq!(host.weapon_modes, [2]);
    assert_eq!(host.carrying.blocked, Blocked::Waiting(300));
    assert!(host.controller.path.is_empty());
    assert!(!w.finished(c));
    host.carrying.blocked = Blocked::Repath;
    step_on(&mut w, &mut host, c, 0.05, &mut grid);
    assert_eq!(host.controller.path.last(), Some(&to));
}

#[test]
fn a_redirect_into_the_arrival_band_stops_in_the_same_update() {
    let (mut w, c) = mover(move_order(Vec3::X * 3.0, &[]));
    let mut host = Bare::default();
    let mut grid = open_ground();
    step_on(&mut w, &mut host, c, 0.0, &mut grid);
    assert!(walking(&w, c));
    // MoveUpdate continues through the band test after a direct path (0x007A964C).
    let to = Vec3::Y * 0.03;
    crate::game::party::follow::issue_move(&mut crate::game::Game::bare(&mut w), c, place(to, 0.0), true, true, 0);
    step_on(&mut w, &mut host, c, 0.05, &mut grid);
    assert!(w.finished(c));
    assert_eq!(ended(&mut w, c), [(MOVE_TO_LOCATION, SUCCESSFUL)]);
}

#[test]
fn a_click_after_the_walk_step_is_not_lost_in_the_previous_move() {
    for facing in [Vec3::ZERO, Vec3::X] {
        let (mut w, c) = mover(move_here(facing, 0, &[]));
        let mut host = Bare::default();
        host.controller.orientation = Vec3::Y;
        let mut grid = open_ground();
        step_on(&mut w, &mut host, c, 0.0, &mut grid);
        assert_eq!(w.finished(c), facing == Vec3::ZERO);
        assert!(front_walk(&w, c).is_none());
        let to = Vec3::Y * 3.0;
        let mut game = crate::game::Game::bare(&mut w);
        game.tables = &crate::game::commands::queue::CommandsGda;
        crate::game::party::follow::issue_move(&mut game, c, place(to, 0.0), true, true, 0);
        let previous = ended(&mut w, c);
        step_on(&mut w, &mut host, c, 0.05, &mut grid);
        assert_eq!(host.controller.path.last(), Some(&to), "old facing {facing:?}");
        if facing == Vec3::ZERO {
            assert_eq!(previous, [(MOVE_TO_LOCATION, SUCCESSFUL)]);
        }
    }
}
