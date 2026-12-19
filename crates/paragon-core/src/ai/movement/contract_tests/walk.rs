//! A walk to a point, as the move update runs it (`CSSubActionHandler::MoveUpdate` 0x007A9130, the only caller of
//! `CCObject::RequestPath` 0x0073EA80): the search's slices and answers call by call, the stamps lifted about each
//! call, the barred path's blocker (`CCCreature::PathBlocker` 0x006A7E10), the path's stored ends (`SetStart`
//! 0x00A62990, `SetGoal` 0x00A629C0), the waypoint held while the path is searched again (`HoldAtWaypoint` 0x00A62BC0,
//! `FinishDirectPath` 0x00A62C30, `Cancel` 0x00A62960), the run's choice, the arrival band, the standing count, and a
//! plain approach's goal (`PlainApproachGoal` 0x007A31C0).

use super::*;
use crate::ai::move_update::{PathCall, PathContext, path_blocker, plain_goal};
use crate::ai::pathfinding::CreatureStamp;
use crate::ai::pathfinding::request_path::Answer;
use crate::game::combat::melee_ring::Stall;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::placement::SafeSearch;

/// The walls' grid's start and goal: row 2, columns 1 and 23, either side of the wall at column 8.
fn ends(g: &WalkGrid) -> (Vec2, Vec2) {
    (g.centre(2, 1).xy(), g.centre(2, 23).xy())
}

/// An ordinary creature's stamp at `at`.
fn stamp_at(at: Vec2) -> CreatureStamp {
    CreatureStamp {
        position: at,
        personal_space: crate::game::combat::attack::reach::APPEARANCE_RADIUS,
        ghost: false,
        soft: false,
    }
}

/// A RequestPath call for `object` from `from` to `to`, its walker at waypoint 0, no coarse level asked.
fn path_call(object: u32, from: Vec2, to: Vec2) -> PathCall {
    PathCall {
        object,
        soft: false,
        follower: 0,
        level: None,
        from: from.extend(0.0),
        to: to.extend(0.0),
    }
}

/// The answers a walk's search gives call by call over the grid as it is at each call: the call its first answer other
/// than 4 comes on, and that answer.
fn calls(grid: impl Fn(usize) -> WalkGrid) -> (usize, Answer) {
    let mut search = None;
    for n in 1..20 {
        let mut g = grid(n);
        let (a, b) = ends(&g);
        let answer = grid_call(&mut g, &mut search, 0, 0, a, b);
        if answer != Answer::Searching {
            return (n, answer);
        }
    }
    panic!("no answer in 20 calls");
}

/// When a walk's search runs, the path request shall answer 4 at the set-up's call, then a path grown at each call, and
/// 1 once the walker stands at its end; a straight walk 1 at once. [RequestPath 0x0073EA80: 0x0073EAFD;
/// Pathfinder::Step 0x00A4E1B0; CanWalkStraight 0x00A4BB80]
#[test]
fn a_search_answers_call_by_call_as_the_whole_search_does() {
    let mut g = walled(Some((8, 20)));
    let (a, b) = ends(&g);
    let whole = g.find_route(a, b, Mover::default()).expect("a route");
    let last = whole.trace.last().expect("a path").0;
    let mut search = None;
    let answers: Vec<Answer> = (0..last).map(|_| grid_call(&mut g, &mut search, 0, 0, a, b)).collect();
    for (n, points) in &whole.trace {
        assert_eq!(
            answers[n - 1],
            Answer::Path {
                points: points.clone(),
                done: false
            },
            "call {n}"
        );
    }
    assert_eq!(answers.first(), Some(&Answer::Searching), "the set-up's call first");
    let first_path = answers.iter().position(|x| x != &Answer::Searching).expect("a path");
    assert!(
        answers[first_path..]
            .iter()
            .all(|x| matches!(x, Answer::Path { done: false, .. }))
    );
    // The walker at the path's end: the passes settle and the search answers 1, the goal last; then 1 at once.
    let mut end = whole.points.len() - 1;
    let done = (0..200).find_map(|_| match grid_call(&mut g, &mut search, 0, end, a, b) {
        Answer::Path { points, done } => {
            end = points.len() - 1;
            done.then_some(points)
        }
        other => panic!("{other:?}"),
    });
    assert_eq!(done.expect("done once walked").last().map(|p| p.xy()), Some(b));
    assert_eq!(grid_call(&mut g, &mut search, 0, 0, a, b), Answer::Found);
    // A detour's first path comes on the second call; a straight walk is done on the first, its two ends.
    let (call, answer) = calls(|_| walled(Some((8, 20))));
    assert!(call == 2 && matches!(&answer, Answer::Path { points, done: false } if points.len() >= 2));
    let (call, answer) = calls(|_| row_of_blocks());
    assert!(call == 1 && matches!(&answer, Answer::Path { points, done: true } if points.len() == 2));
}

/// Both ShouldMove (0x00760A1E) and MoveToPoint (0x007640AF) read the stored goal while
/// a search is still growing its waypoints.
#[test]
fn a_partial_route_keeps_the_goal_for_party_follow_and_clicks() {
    use crate::game::party::follow::{self, group_move};
    let mut grid = walled(Some((8, 20)));
    let (start, goal) = ends(&grid);
    let mut w = World::default();
    let leader = w.hero();
    let mut walker = MovementController::<()>::default();
    assert_eq!(
        grid_call(&mut grid, &mut walker.search, leader, 0, start, goal),
        Answer::Searching
    );
    let pending = follow::Motion::of(&walker, start.extend(0.0)).unwrap();
    assert_eq!((pending.destination, pending.path_goal), (None, goal.extend(0.0)));
    let Answer::Path { points, done: false } = grid_call(&mut grid, &mut walker.search, leader, 0, start, goal) else {
        panic!("expected the first leg of the detour");
    };
    assert!(points.len() > 1);
    let leg = *points.last().unwrap();
    let goal = goal.extend(0.0);
    assert!(leg.distance(goal) > 1.0);
    walker.path = points;
    walker.set_moving(true);
    let movement = follow::Motion::of(&walker, start.extend(0.0)).unwrap();
    w.insert_part(leader, movement);
    on_game(&mut w, None, |f| group_move(&mut f.game, goal, true));
    assert_eq!(
        (movement.destination, w.orders(leader).unwrap().commands.len()),
        (Some(goal), 0)
    );
    on_game(&mut w, None, |f| group_move(&mut f.game, leg, true));
    assert!(!w.orders(leader).unwrap().commands.is_empty());
}

/// If a shut door is on the way, then the path request shall answer 6 at the call whose leg ends on it, never a path
/// through it; a door opened before the second call is walked through at that call. [Pathfinder::Step 0x00A4E1B0;
/// RunLeg 0x00A4D1F0; #263]
#[test]
fn a_shut_door_bars_the_walk_at_its_legs_call() {
    let mut g = walled(Some((7, 0)));
    let (a, b) = ends(&g);
    let mut search = None;
    let mut answers = Vec::new();
    for _ in 0..20 {
        let answer = grid_call(&mut g, &mut search, 0, 0, a, b);
        let end = !matches!(answer, Answer::Searching | Answer::Path { done: false, .. });
        answers.push(answer);
        if end {
            break;
        }
    }
    assert!(matches!(answers.last(), Some(Answer::Barred(_))), "{answers:?}");
    assert_eq!(answers.first(), Some(&Answer::Searching), "the set-up's call first");
    // Opened by its USE in the event pass of the update after the first call: the second call walks it.
    let (call, answer) = calls(|c| walled(Some((if c >= 2 { 1 } else { 7 }, 0))));
    assert!(matches!(&answer, Answer::Path { points, .. } if points.len() >= 2));
    assert_eq!(call, 2);
}

/// When the far-goal byte is set, the path request shall answer 1 with its legs while the walker still stands at the
/// start, where without it the passes hold the 1 back for the walker. [MovementPath::Step 0x00A62640; P+0x8C
/// 0x007C4B80]
#[test]
fn a_far_goal_ends_the_search_with_its_legs() {
    let g = walled(Some((8, 20)));
    let (a, b) = ends(&g);
    let answers = |far: bool| {
        let mut search = None;
        let mut random = crate::random::Randoms::default();
        (0..60)
            .map(|_| {
                let goal_far = |_: Vec2| far;
                let ask = PathAsk {
                    far: &goal_far,
                    ..PathAsk::plain(a, b)
                };
                ask.on(&g, &mut search, &mut random).answer
            })
            .collect::<Vec<_>>()
    };
    let done = |x: &Answer| matches!(x, Answer::Path { done: true, .. });
    assert!(answers(true).iter().any(done), "far: done with the legs");
    assert!(!answers(false).iter().any(done), "near: held for the walker");
}

/// When a creature's path is requested, the path request shall lift its and its target's stamps for the
/// search and put both back as they were before the call returns. [RequestPath 0x0073EA80: 0x0073ED63-0x0073ED87,
/// 0x0073EF7B-0x0073EF98; the target the command's first object, a creature]
#[test]
fn a_search_lifts_and_replaces_the_stamps_of_unchanged_actors() {
    // Over the grid alone: the search walks out of the cell it stands on, the grid the same after each call.
    let mut g = walled(Some((8, 20)));
    let (a, b) = ends(&g);
    g.place_creature(7, stamp_at(a));
    let before = g.clone();
    let (mut search, mut next) = (None, 0);
    loop {
        let answer = grid_call(&mut g, &mut search, 7, next, a, b);
        assert!(g.same_bytes(&before), "the stamp is back after the call");
        assert_eq!(g.creature_stamp(7), before.creature_stamp(7));
        match answer {
            Answer::Path { done: true, points } => {
                assert!(points.len() > 2);
                break;
            }
            Answer::Path { points, .. } => next = points.len() - 1,
            Answer::Searching => {}
            other => panic!("{other:?}"),
        }
    }
    // The walk's target (the command's first object, a creature) on the line: lifted, the straight walk passes; the
    // same creature as no target refuses it; its stamp back after either.
    let mut g = WalkGrid::test_grid(vec![0u8; 400], 20);
    let (a, b) = (g.centre(10, 2).xy(), g.centre(10, 17).xy());
    let (mut w, area) = crate::test_support::world();
    let mover = crate::test_support::creature(&mut w, area, 0, a.extend(0.0));
    let target = crate::test_support::creature(&mut w, area, 0, g.centre(10, 9));
    w.set_dead_for_test(target, false);
    let stamp = stamp_at(g.centre(10, 9).xy());
    g.place_creature(target, stamp);
    let ctx = walk_context();
    let call = path_call(mover, a, b);
    let straight = |answer: &Answer| matches!(answer, Answer::Path { points, done: true } if points.len() == 2);
    w.orders_mut(mover).unwrap().current = Some(crate::game::commands::CommandData::default());
    let not_lifted = request_on(&mut w, &crate::game::NoTables, &ctx, &mut g, &mut None, call);
    assert!(!straight(&not_lifted), "{not_lifted:?}");
    assert_eq!(g.creature_stamp(target), Some(&stamp));
    let command = crate::game::commands::CommandData {
        objects: vec![target],
        ..Default::default()
    };
    w.orders_mut(mover).unwrap().current = Some(command);
    let lifted = request_on(&mut w, &crate::game::NoTables, &ctx, &mut g, &mut None, call);
    assert!(straight(&lifted), "{lifted:?}");
    assert_eq!(g.creature_stamp(target), Some(&stamp));
}

/// RequestPath places both obstacles from live state after the search (0x0073EF7B, 0x0073EF98).
#[test]
fn a_path_request_restamps_the_mover_and_target_in_their_current_states() {
    use crate::ai::movement::Motion;
    use crate::game::commands::{CommandData, MOVE_TO_OBJECT};

    struct Host(Motion);
    impl crate::world::game::Data for Host {
        fn controller_motion(&self, _: &World, _: u32) -> Option<Motion> {
            Some(self.0)
        }
    }

    let mut g = WalkGrid::test_grid(vec![0; 400], 20);
    let (a, b, middle) = (g.centre(10, 2), g.centre(10, 17), g.centre(10, 9));
    let (mut w, area) = crate::test_support::world();
    let mover = crate::test_support::creature(&mut w, area, 0, a);
    let target = crate::test_support::creature(&mut w, area, 1, middle);
    for (id, at) in [(mover, a), (target, middle)] {
        w.set_dead_for_test(id, false);
        w.activity_mut(id).unwrap().active = true;
        g.place_creature(
            id,
            CreatureStamp {
                soft: true,
                ..stamp_at(at.xy())
            },
        );
    }
    w.add_command(
        mover,
        CommandData {
            kind: MOVE_TO_OBJECT,
            objects: vec![target],
            ..Default::default()
        },
    );
    w.start_next(mover, &crate::game::NoTables).unwrap();
    let call = path_call(mover, a.xy(), middle.xy());
    let ctx = walk_context();
    let straight = |grid: &WalkGrid| grid.direct(a.xy(), b.xy(), Mover::default());
    assert!(g.with_lifted(mover, straight), "a moving target allows a straight path");
    request_on(&mut w, &Host(Motion::Stopping), &ctx, &mut g, &mut None, call);
    assert!(
        !g.with_lifted(mover, straight),
        "the next walk sees the stationary target"
    );
    assert!(!g.creature_stamp(mover).unwrap().soft, "cancelled walk");
    assert!(!g.creature_stamp(target).unwrap().soft, "stopping target");

    // SetMoving precedes the target's first step. Its position and hard footprint
    // still agree, so only the live movement state can reopen the crossing.
    request_on(&mut w, &Host(Motion::Moving), &ctx, &mut g, &mut None, call);
    assert!(g.creature_stamp(target).unwrap().soft);
    assert!(g.with_lifted(mover, straight), "the next walk can cross again");
}

/// When the path request moves a creature whose start is not free to the spot NearestFree finds, the path request shall
/// put the creature's stamp back at that spot, not where it was lifted. [RequestPath 0x0073EA80: SetPosition at
/// daodecomp CCObjectPath.cpp:101 before LiftObstacle, PlaceObstacle 0x006A3BC0 at :149 after the search]
#[test]
fn a_creature_moved_to_a_free_start_is_stamped_there() {
    /// Fixture: a cell off the walk grid's ground.
    const OFF: u8 = 9;
    let mut g = WalkGrid::test_grid(vec![OFF; 6400], 80);
    let (start, goal) = (g.centre(40, 20).xy(), g.centre(40, 40).xy());
    // A pocket past the fan's 5 m, across the way: NearestFree's rows reach it.
    let pocket = start + Vec2::new(1.5, 6.0);
    for middle in [g.cell_of(pocket), g.cell_of(goal)] {
        for r in middle.0 - 1..=middle.0 + 1 {
            for c in middle.1 - 1..=middle.1 + 1 {
                g.set_kind(r, c, 0);
            }
        }
    }
    let (mut w, area) = crate::test_support::world();
    let mover = crate::test_support::creature(&mut w, area, 0, start.extend(0.0));
    w.set_dead_for_test(mover, false);
    g.place_creature(mover, stamp_at(start));
    let ctx = walk_context();
    let call = path_call(mover, start, goal);
    request_on(&mut w, &crate::game::NoTables, &ctx, &mut g, &mut None, call);
    let moved = w.place(mover).expect("the mover").position.xy();
    assert_eq!(g.cell_of(moved), g.cell_of(pocket), "moved to the pocket");
    assert_eq!(
        g.creature_stamp(mover).map(|s| s.position),
        Some(moved),
        "stamped where it was moved"
    );
}

/// A world with an area and a creature in it at (-3, 0, 0): (world, area, creature).
fn area_with_creature() -> (World, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "area", "area", w.module(), Vec3::ZERO);
    let creature = w.add(
        ObjectType::Creature,
        "walker",
        "walker",
        area,
        Vec3::new(-3.0, 0.0, 0.0),
    );
    (w, area, creature)
}

/// The walls' grid with a shut door four cells wide (rows 1 to 4), room for a creature of no table row.
fn wide_door() -> WalkGrid {
    let mut g = walled(None);
    for row in 1..=4 {
        g.set_kind(row, 8, 7);
    }
    g
}

/// The calls of a fresh search for `object` from `from` to `to` until its first answer other than a search going on,
/// the stamp checked back after each.
fn search_to_answer(
    w: &mut World,
    tables: &dyn crate::world::game::Data,
    ctx: &PathContext<'_>,
    g: &mut WalkGrid,
    object: u32,
    from: Vec2,
    to: Vec2,
) -> Answer {
    let mut search = None;
    let stamp = g.creature_stamp(object).copied();
    for _ in 0..20 {
        let last = request_on(w, tables, ctx, g, &mut search, path_call(object, from, to));
        assert_eq!(g.creature_stamp(object).copied(), stamp, "the stamp is back");
        if !matches!(last, Answer::Searching | Answer::Path { done: false, .. }) {
            return last;
        }
    }
    panic!("no answer in 20 calls");
}

/// When the path request answers 6, the path request shall immediately note the creature's PathBlocker: the placeable
/// over the barred cell's centre, at the cell's height, or OBJECT_INVALID. [RequestPath 0x0073EA80; GetBarredPosition
/// 0x00A476B0; RunLeg 0x00A4D708; PathBlocker 0x006A7E10]
#[test]
fn a_barred_path_notes_the_placeable_over_the_barred_cell() {
    let mut g = wide_door();
    let (a, b) = ends(&g);
    let (mut w, area, object) = area_with_creature();
    w.place_mut(object).unwrap().position = a.extend(0.0);
    g.place_creature(object, stamp_at(a));
    let ctx = walk_context();
    let Answer::Barred(at) = search_to_answer(&mut w, &Patches, &ctx, &mut g, object, a, b) else {
        panic!("the shut cells bar the way");
    };
    assert_eq!(w.path_blocker(object), Some(OBJECT_INVALID), "no placeable yet");
    // A 2 m patch over the barred cell is the blocker; one 2.5 m off it, within reach and first in the list, is not.
    let barred = at.extend(g.cell_height(at));
    let aside = placeable_at(&mut w, area, SMALL_PATCH, barred - Vec3::new(2.5, 0.0, 0.0));
    let over = placeable_at(&mut w, area, SMALL_PATCH, barred);
    assert_eq!(
        search_to_answer(&mut w, &Patches, &ctx, &mut g, object, a, b),
        Answer::Barred(at),
        "the same cell"
    );
    assert_eq!(w.path_blocker(object), Some(over));
    assert_ne!(over, aside);
    // The door over the shut cells, a placeable 9 m above out of reach.
    let mut g = wide_door();
    let (mut w, area, object) = area_with_creature();
    let door = placeable_at(&mut w, area, BIG_PATCH, g.centre(2, 8));
    placeable_at(&mut w, area, BIG_PATCH, g.centre(2, 8) + Vec3::new(0.0, 0.0, 9.0));
    w.place_mut(object).unwrap().position = a.extend(0.0);
    g.place_creature(object, stamp_at(a));
    assert!(matches!(
        search_to_answer(&mut w, &Patches, &ctx, &mut g, object, a, b),
        Answer::Barred(_)
    ));
    assert_eq!(w.path_blocker(object), Some(door));
}

/// When a creature's PathBlocker is asked at a position, the creature's movement shall answer the first placeable of
/// its area's list within 5 m whose patch covers it, else OBJECT_INVALID. [PathBlocker 0x006A7E10: 0x006A7E2F,
/// 0x006A7E9E, 0x006A7EB6-0x006A7F13, the list in x order, the 5 m in 3-D inclusive, the cover in x and y; Covers
/// 0x0074DC40]
#[test]
fn the_path_blocker_is_the_first_covering_placeable_within_5_m() {
    struct Case {
        name: &'static str,
        placeables: &'static [(i32, [f32; 3])],
        at: [f32; 3],
        blocker: Option<usize>,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a covering placeable near", placeables: &[(SMALL_PATCH, [1.0, 1.0, 0.0])], at: [1.5, 0.5, 0.0], blocker: Some(0) },
        Case { name: "5.01 m off", placeables: &[(BIG_PATCH, [5.01, 0.0, 0.0])], at: [0.0, 0.0, 0.0], blocker: None },
        Case { name: "exactly 5 m off", placeables: &[(BIG_PATCH, [3.0, 4.0, 0.0])], at: [0.0, 0.0, 0.0], blocker: Some(0) },
        Case { name: "6 m above: 3-D", placeables: &[(BIG_PATCH, [0.0, 0.0, 6.0])], at: [0.0, 0.0, 0.0], blocker: None },
        Case { name: "4 m above", placeables: &[(BIG_PATCH, [0.0, 0.0, 4.0])], at: [0.0, 0.0, 0.0], blocker: Some(0) },
        Case { name: "5 m below and aside", placeables: &[(BIG_PATCH, [0.0, 3.0, -4.0])], at: [0.0, 0.0, 0.0], blocker: Some(0) },
        Case { name: "a small patch 4 m off covers nothing", placeables: &[(SMALL_PATCH, [4.0, 0.0, 0.0])], at: [0.0, 0.0, 0.0], blocker: None },
        Case { name: "a patch of no rows", placeables: &[(EMPTY_PATCH, [0.5, 0.0, 0.0])], at: [0.0, 0.0, 0.0], blocker: None },
        Case { name: "an appearance with no patches", placeables: &[(77, [0.0, 0.0, 0.0])], at: [0.0, 0.0, 0.0], blocker: None },
        Case { name: "two cover: the lower x first", placeables: &[(BIG_PATCH, [3.0, 0.0, 0.0]), (BIG_PATCH, [1.0, 0.0, 0.0])], at: [0.0, 0.0, 0.0], blocker: Some(1) },
        Case { name: "two cover, the first made at lower x", placeables: &[(BIG_PATCH, [3.0, 0.0, 0.0]), (BIG_PATCH, [4.0, 0.0, 0.0])], at: [0.0, 0.0, 0.0], blocker: Some(0) },
    ];
    let position = |c: [f32; 3]| Vec3::new(c[0], c[1], c[2]);
    for case in cases {
        let (mut w, area, creature) = area_with_creature();
        let ids: Vec<u32> = case
            .placeables
            .iter()
            .map(|&(look, at)| placeable_at(&mut w, area, look, position(at)))
            .collect();
        let want = case.blocker.map_or(OBJECT_INVALID, |i| ids[i]);
        assert_eq!(
            path_blocker(&w, &Patches, creature, position(case.at)),
            want,
            "{}",
            case.name
        );
    }
    // Turned with the placeable, a 2 by 2 square covers the same.
    let (mut w, area, creature) = area_with_creature();
    let door = placeable_at(&mut w, area, SMALL_PATCH, Vec3::new(1.0, 1.0, 0.0));
    w.place_mut(door).unwrap().set_facing(90.0);
    assert_eq!(path_blocker(&w, &Patches, creature, Vec3::new(1.5, 0.5, 0.0)), door);
    // A state with no patch, then one; no host data.
    let (mut w, area, creature) = area_with_creature();
    let shut = placeable_at(&mut w, area, BIG_PATCH, Vec3::new(1.0, 0.0, 0.0));
    w.placeable_mut(shut).unwrap().load(1);
    assert_eq!(path_blocker(&w, &Patches, creature, Vec3::ZERO), OBJECT_INVALID);
    assert_eq!(
        path_blocker(&w, &crate::game::NoTables, creature, Vec3::ZERO),
        OBJECT_INVALID,
        "no host data"
    );
    w.placeable_mut(shut).unwrap().load(0);
    assert_eq!(path_blocker(&w, &Patches, creature, Vec3::ZERO), shut);
    // Only placeables of the creature's own area: a creature over the position, and a placeable elsewhere, skipped.
    let (mut w, area, creature) = area_with_creature();
    let other = w.add(ObjectType::Area, "other", "other", w.module(), Vec3::ZERO);
    placeable_at(&mut w, other, BIG_PATCH, Vec3::ZERO);
    let bystander = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    w.model_state_mut(bystander).unwrap().appearance = BIG_PATCH;
    assert_eq!(path_blocker(&w, &Patches, creature, Vec3::ZERO), OBJECT_INVALID);
    let here = placeable_at(&mut w, area, BIG_PATCH, Vec3::new(0.5, 0.0, 0.0));
    assert_eq!(path_blocker(&w, &Patches, creature, Vec3::ZERO), here);
    // A creature in no area, or no creature: none.
    let mut w = World::default();
    let lost = w.add(ObjectType::Creature, "walker", "walker", 999, Vec3::ZERO);
    placeable_at(&mut w, 999, BIG_PATCH, Vec3::ZERO);
    assert_eq!(path_blocker(&w, &Patches, lost, Vec3::ZERO), OBJECT_INVALID);
    assert_eq!(
        path_blocker(&w, &Patches, 12345, Vec3::ZERO),
        OBJECT_INVALID,
        "no creature"
    );
}

/// When a search is set up, the path request shall store its start and goal, and every later call of that search shall
/// walk from the stored start to the stored goal, whatever ends the call gives. [SetStart 0x00A62990, SetGoal
/// 0x00A629C0, from RequestPath 0x0073EDB1, 0x0073EDC3; 0x0073ED4A, 0x0073ED5C]
#[test]
fn a_search_walks_from_its_stored_start_to_its_stored_goal() {
    let mut g = row_of_blocks();
    let (a, b) = ends(&g);
    match grid_call(&mut g, &mut None, 0, 0, a, b) {
        Answer::Path { points, done: true } => {
            assert_eq!(points.len(), 2, "a straight walk's two ends");
            assert_eq!((points[0].xy(), points[1].xy()), (a, b));
        }
        other => panic!("{other:?}"),
    }
    // The walker moved meanwhile: the later call's path still starts where the search was set up.
    let mut g = walled(Some((8, 20)));
    let mut search = None;
    assert_eq!(
        grid_call(&mut g, &mut search, 0, 0, a, b),
        Answer::Searching,
        "the set-up's call"
    );
    let moved = g.centre(3, 2).xy();
    match grid_call(&mut g, &mut search, 0, 0, moved, b) {
        Answer::Path { points, .. } => assert_eq!(points.first().map(|p| p.xy()), Some(a)),
        other => panic!("{other:?}"),
    }
    // The goal moved to a point straight from the start: no path ends there; the detour goes on to the stored goal.
    let mut g = walled(Some((8, 20)));
    let moved = g.centre(2, 5).xy();
    let mut search = None;
    assert_eq!(grid_call(&mut g, &mut search, 0, 0, a, b), Answer::Searching);
    let path = (0..30).find_map(|_| match grid_call(&mut g, &mut search, 0, 0, a, moved) {
        Answer::Searching => None,
        Answer::Path { points, done } => Some((points, done)),
        other => panic!("{other:?}"),
    });
    let (points, done) = path.expect("a path in 30 calls");
    assert_ne!(points.last().map(|p| p.xy()), Some(moved), "{points:?}");
    if done {
        assert_eq!(points.last().map(|p| p.xy()), Some(b));
    }
}

/// When a walk starts, the move update shall run it only if the run flag is set or it fights, and its path is long by
/// its stored ends, its points or its legs. [MoveUpdate 0x007A9130: 0x007A935F-0x007A93D0; IsLongPath 0x00A62E00: the
/// ends more than 2.0 m apart (0x00A62E54), five points or more, legs whose squares sum past 4.0]
#[test]
fn a_walk_runs_only_on_a_long_path() {
    struct Case {
        name: &'static str,
        goal: Vec3,
        path: &'static [[f32; 2]],
        runs: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a metre of a path growing toward a goal 10 m off", goal: Vec3::new(10.0, 0.0, 0.0), path: &[[0.0, 0.0], [1.0, 0.0]], runs: true },
        Case { name: "the same path on its goal", goal: Vec3::new(1.0, 0.0, 0.0), path: &[[0.0, 0.0], [1.0, 0.0]], runs: false },
        Case { name: "the goal 2.0 m off: not over the limit", goal: Vec3::new(2.0, 0.0, 0.0), path: &[[0.0, 0.0], [1.0, 0.0]], runs: false },
        Case { name: "the goal 2.5 m off", goal: Vec3::new(2.5, 0.0, 0.0), path: &[[0.0, 0.0], [1.0, 0.0]], runs: true },
    ];
    for case in cases {
        let path: Vec<Vec3> = case.path.iter().map(|p| Vec3::new(p[0], p[1], 0.0)).collect();
        let runs = crate::game::performing::runs(true, false, Vec3::ZERO, case.goal, &path);
        assert_eq!(runs, case.runs, "{}", case.name);
    }
}

/// When the away goal is chosen, the move update shall take the first free candidate whose straight walk from the
/// start passes. [ChooseAwayGoal 0x007A5450: SetGoal at 0x007A5783; Direct 0x00A626F0]
#[test]
fn the_away_goal_is_the_first_free_candidate_the_straight_walk_reaches() {
    let (mover, target) = (Vec2::new(5.0, 0.0), Vec2::ZERO);
    let ahead = Vec2::new(4.0, 0.0);
    let barred = |p: Vec2| p.distance(ahead) > 0.01;
    let flee = |direct: &dyn Fn(Vec2) -> bool| {
        crate::game::approach::away_goal::choose_away_goal(
            mover,
            target,
            4.0,
            0.5,
            &mut |n| n / 2,
            &|_, _| true,
            direct,
            &|_| 0.0,
        )
        .map(Vec3::xy)
    };
    let goal = flee(&barred).expect("a candidate the straight walk reaches");
    assert!(barred(goal), "the first candidate, free, is barred: {goal:?}");
    assert!((goal.distance(target) - 4.0).abs() < 1e-4);
    let first = flee(&|_| true);
    assert!(
        first.is_some_and(|p| p.distance(ahead) < 1e-4),
        "every walk passing: the first, straight away: {first:?}"
    );
}

/// One ask of the safe-spot search: the point, the radius and the direction.
type Ask = (Vec3, f32, Option<Vec2>);

/// The tables' two searches as a test gives them: each ask recorded (GetSafeLocation's with no direction, its flags
/// beside it; NearestFree's with its direction) and answered by `answer`.
struct Searches<'a> {
    answer: &'a dyn Fn(Vec3, Option<Vec2>) -> SafeSearch,
    asks: std::cell::RefCell<Vec<Ask>>,
    flags: std::cell::RefCell<Vec<crate::ai::pathfinding::placement::SafeLocationAsk>>,
}

impl crate::world::game::Data for Searches<'_> {
    fn get_safe_location(
        &self,
        _: &World,
        _: Option<&WalkGrid>,
        at: Vec3,
        ask: crate::ai::pathfinding::placement::SafeLocationAsk,
        _: &SafeProbe,
    ) -> Option<SafeSearch> {
        self.asks.borrow_mut().push((at, ask.max_radius, None));
        self.flags.borrow_mut().push(ask);
        Some((self.answer)(at, None))
    }
    fn nearest_free(
        &self,
        _: &World,
        _: Option<&WalkGrid>,
        at: Vec3,
        dir: Vec2,
        reach: f32,
        _: &SafeProbe,
    ) -> Option<SafeSearch> {
        self.asks.borrow_mut().push((at, reach, Some(dir)));
        Some((self.answer)(at, Some(dir)))
    }
}

/// `plain_goal` over `row_of_blocks` with searches that record each ask and answer it by `answer`.
fn plain_goal_searching(
    answer: &dyn Fn(Vec3, Option<Vec2>) -> SafeSearch,
    place: Vec3,
    creature: Vec2,
    band: (f32, f32),
) -> (Vec3, Searches<'_>) {
    let searches = Searches {
        answer,
        asks: Default::default(),
        flags: Default::default(),
    };
    let world = World::default();
    let goal = plain_goal(
        &world,
        &searches,
        &row_of_blocks(),
        &SafeProbe::default(),
        place,
        creature,
        band,
    );
    (goal, searches)
}

/// [`plain_goal_searching`] with searches that find `answer`'s point or nothing.
fn plain_goal_asking(
    answer: &dyn Fn(Vec3, Option<Vec2>) -> Option<Vec3>,
    place: Vec3,
    creature: Vec2,
    band: (f32, f32),
) -> (Vec3, Vec<Ask>) {
    let found = |at, toward| answer(at, toward).map_or(SafeSearch::Nothing, SafeSearch::Found);
    let (goal, searches) = plain_goal_searching(&found, place, creature, band);
    (goal, searches.asks.into_inner())
}

/// A search with a direction (NearestFree 0x0073E7F0) finds the point a metre along it; one with none finds nothing.
fn only_toward(at: Vec3, toward: Option<Vec2>) -> Option<Vec3> {
    toward.map(|t| at + t.extend(0.0))
}

/// No spot anywhere.
fn none_found(_: Vec3, _: Option<Vec2>) -> Option<Vec3> {
    None
}

/// When a plain approach's goal is chosen, the move update shall stand it off the place toward the creature by the
/// least distance at the place's height, along +x for a creature on the place. [PlainApproachGoal 0x007A31C0:
/// 0x007A31F9, 0x007A31FE; Normalized 0x00451A30]
#[test]
fn a_plain_goal_stands_off_the_place_toward_the_creature() {
    struct Case {
        name: &'static str,
        creature: Vec2,
        band: (f32, f32),
        goal: Vec3,
    }
    let place = Vec3::new(5.0, 5.0, 2.0);
    let hair = (crate::math::NO_DIRECTION_SQUARED / 4.0).sqrt();
    #[rustfmt::skip]
    let cases = [
        Case { name: "south", creature: Vec2::new(5.0, 1.0), band: (3.0, 2.0), goal: Vec3::new(5.0, 3.0, 2.0) },
        Case { name: "east", creature: Vec2::new(9.0, 5.0), band: (4.0, 1.5), goal: Vec3::new(6.5, 5.0, 2.0) },
        Case { name: "a diagonal onto the creature", creature: Vec2::new(8.0, 9.0), band: (6.0, 5.0), goal: Vec3::new(8.0, 9.0, 2.0) },
        Case { name: "on the place: along +x", creature: Vec2::new(5.0, 5.0), band: (3.0, 2.0), goal: Vec3::new(7.0, 5.0, 2.0) },
        Case { name: "a hair off it: along +x", creature: Vec2::new(5.0, 5.0 + hair), band: (3.0, 2.0), goal: Vec3::new(7.0, 5.0, 2.0) },
    ];
    for case in cases {
        let (goal, _) = plain_goal_asking(&none_found, place, case.creature, case.band);
        assert!((goal - case.goal).length() < 1e-5, "{}: {goal:?}", case.name);
    }
}

/// When a plain goal is made safe, the move update shall ask the safe spot within max(most - least, 0.5), then
/// NearestFree toward a creature nearer than the least or away past the most. [PlainApproachGoal 0x007A31C0: the radius
/// 0x00AE70F8 at 0x007A3285]
#[test]
fn a_plain_goal_asks_the_safe_spot_then_nearest_free_by_the_band() {
    // The radius: most - least, at least 0.5, every ask.
    struct Radius {
        name: &'static str,
        band: (f32, f32),
        radius: f32,
    }

    struct Case {
        name: &'static str,
        answer: &'static dyn Fn(Vec3, Option<Vec2>) -> Option<Vec3>,
        length: f32,
        band: (f32, f32),
        goal: Vec3,
        asks: &'static [(f32, Option<[f32; 2]>)],
    }
    let found_spot: &'static dyn Fn(Vec3, Option<Vec2>) -> Option<Vec3> =
        &|_, toward| toward.is_none().then_some(Vec3::new(1.0, 2.5, 0.25));
    let raw = Vec3::new(0.0, 2.0, 1.0);
    #[rustfmt::skip]
    let cases = [
        Case { name: "a spot found about the raw goal is the goal", answer: found_spot, length: 1.0, band: (3.0, 2.0), goal: Vec3::new(1.0, 2.5, 0.25), asks: &[(1.0, None)] },
        Case { name: "nearer than the least: toward", answer: &only_toward, length: 1.0, band: (3.0, 2.0), goal: Vec3::new(0.0, 3.0, 1.0), asks: &[(1.0, None), (1.0, Some([0.0, 1.0]))] },
        Case { name: "farther than the most: away", answer: &only_toward, length: 5.0, band: (3.0, 2.0), goal: Vec3::new(0.0, 1.0, 1.0), asks: &[(1.0, None), (1.0, Some([0.0, -1.0]))] },
        Case { name: "at the least: the raw goal", answer: &only_toward, length: 2.0, band: (3.0, 2.0), goal: raw, asks: &[(1.0, None)] },
        Case { name: "within the band", answer: &only_toward, length: 2.5, band: (3.0, 2.0), goal: raw, asks: &[(1.0, None)] },
        Case { name: "at the most", answer: &only_toward, length: 3.0, band: (3.0, 2.0), goal: raw, asks: &[(1.0, None)] },
        Case { name: "nearer, nothing found: the raw goal", answer: &none_found, length: 1.0, band: (3.0, 2.0), goal: raw, asks: &[(1.0, None), (1.0, Some([0.0, 1.0]))] },
        Case { name: "farther, nothing found: the raw goal", answer: &none_found, length: 5.0, band: (3.0, 2.0), goal: raw, asks: &[(1.0, None), (1.0, Some([0.0, -1.0]))] },
    ];
    for case in cases {
        let place = if case.name.starts_with("a spot") {
            Vec3::ZERO
        } else {
            Vec3::new(0.0, 0.0, 1.0)
        };
        let (goal, asks) = plain_goal_asking(case.answer, place, Vec2::new(0.0, case.length), case.band);
        assert_eq!(goal, case.goal, "{}", case.name);
        let want: Vec<Ask> = case
            .asks
            .iter()
            .map(|&(r, t)| (raw.xy().extend(place.z), r, t.map(|t| Vec2::new(t[0], t[1]))))
            .collect();
        assert_eq!(asks, want, "{}", case.name);
    }
    #[rustfmt::skip]
    let radii = [
        Radius { name: "a band of 2", band: (3.0, 1.0), radius: 2.0 },
        Radius { name: "a band under 0.5: the least radius", band: (2.25, 2.0), radius: 0.5 },
        Radius { name: "a band reversed: the least radius", band: (1.0, 3.0), radius: 0.5 },
    ];
    for case in radii {
        let (_, asks) = plain_goal_asking(&none_found, Vec3::ZERO, Vec2::new(0.0, 10.0), case.band);
        let every = !asks.is_empty() && asks.iter().all(|a| a.1 == case.radius);
        assert!(every, "{}: {asks:?}", case.name);
    }
}

/// When a plain goal's searches answer 0 having written a point, the move update shall take the point written as the
/// goal, its height the ground's under it: GetSafeLocation (reachable 0, snap 1, no least radius) stopped by its sphere
/// or a grid of no cell, and NearestFree stopped likewise, each leave their `out` written. [PlainApproachGoal 0x007A31C0:
/// `out` written first, GetSafeLocation and NearestFree (0x007A32E2, 0x007A3323) into it, `out` returned
/// (CSSubActionHandler.cpp); GetSafeLocation 0x0073E370: 0x0073E496, 0x0073E4D1; NearestFree 0x0073E7F0: 0x0073E8C6]
#[test]
fn a_plain_goal_keeps_the_point_a_stopped_search_wrote() {
    /// Fixture: the ground's height under the raw goal, where a stopped search leaves it.
    const GROUND: f32 = 0.25;
    let place = Vec3::new(0.0, 0.0, 1.0);
    let raw = Vec3::new(0.0, 2.0, 1.0);
    let stopped = |at: Vec3, toward: Option<Vec2>| match toward {
        None => SafeSearch::Stopped(at.xy().extend(GROUND)),
        Some(_) => SafeSearch::Nothing,
    };
    // Within the band: GetSafeLocation's stop is the goal.
    let (goal, searches) = plain_goal_searching(&stopped, place, Vec2::new(0.0, 2.5), (3.0, 2.0));
    assert_eq!(goal, raw.xy().extend(GROUND), "the safe search's stop");
    let flags = searches.flags.into_inner();
    assert!(
        flags.iter().all(|a| a.min_radius == 0.0 && !a.reachable && a.snap) && flags.len() == 1,
        "{flags:?}"
    );
    // Nearer than the least: NearestFree finding nothing leaves the safe search's stop.
    let (goal, _) = plain_goal_searching(&stopped, place, Vec2::new(0.0, 1.0), (3.0, 2.0));
    assert_eq!(goal, raw.xy().extend(GROUND), "kept past NearestFree's nothing");
    // NearestFree stopping writes its own point.
    let nearest_stops = |at: Vec3, toward: Option<Vec2>| match toward {
        None => SafeSearch::Nothing,
        Some(t) => SafeSearch::Stopped((at.xy() + t * 0.5).extend(GROUND)),
    };
    let (goal, _) = plain_goal_searching(&nearest_stops, place, Vec2::new(0.0, 1.0), (3.0, 2.0));
    assert_eq!(goal, Vec3::new(0.0, 2.5, GROUND), "NearestFree's stop");
}

/// When the walker is within the band, the move update shall immediately arrive, or with a sight needed and none, cut
/// float 2 by 1 while above both personal spaces, else give up. [MoveUpdate 0x007A9130: 0x007A96FB-0x007A9780, -6 made
/// 1 by bit 4; WithinBand 0x007A3090: float 2 + 0.05 about vector 1; PersonalSpaces 0x00695320]
#[test]
fn within_the_band_the_walk_arrives_or_closes_in_for_a_sight() {
    struct Case {
        name: &'static str,
        within: bool,
        seen: bool,
        float2: f32,
        after: (bool, f32, bool),
    }

    let band = crate::game::approach::Band::ranged(Vec2::new(10.0, 0.0), 3.0, 1.0);
    assert!(band.holds(Vec2::new(12.0, 0.0)), "2 m off a float 2 of 2");
    assert!(band.holds(Vec2::new(12.04, 0.0)), "within the 0.05");
    assert!(!band.holds(Vec2::new(12.1, 0.0)));
    #[rustfmt::skip]
    let cases = [
        Case { name: "seen: arrived", within: true, seen: true, float2: 5.0, after: (true, 5.0, false) },
        Case { name: "seen at the spaces: arrived, no cut", within: true, seen: true, float2: 1.0, after: (true, 1.0, false) },
        Case { name: "unseen: cut by 1", within: true, seen: false, float2: 5.0, after: (false, 4.0, false) },
        Case { name: "unseen, 2.5: cut to 1.5", within: true, seen: false, float2: 2.5, after: (false, 1.5, false) },
        Case { name: "outside: no sight asked, float 2 kept", within: false, seen: false, float2: 5.0, after: (false, 5.0, false) },
        Case { name: "the cut equal to the spaces: given up", within: true, seen: false, float2: 2.0, after: (false, 2.0, true) },
        Case { name: "under them: given up", within: true, seen: false, float2: 1.5, after: (false, 1.5, true) },
    ];
    for case in cases {
        let got = crate::game::combat::attack::reach::ranged_run(case.within, case.seen, case.float2, 1.0);
        assert_eq!(got, case.after, "{}", case.name);
    }
    let (arrived, _, gave_up) = crate::game::combat::attack::reach::ranged_run(true, false, f32::NAN, 1.0);
    assert!(!arrived && gave_up, "a NaN compare jumps to -6");
}

/// A stall armed by its first update, then `n` standing updates of `ms`: the update it fails on, if any.
fn stands_until(ms: f32, quick: bool, ai_level: i32, n: usize) -> Option<usize> {
    let mut stall = Stall::default();
    let here = Vec2::new(3.0, 3.0);
    assert!(!stall.stood(here, ms, quick, ai_level), "the first update is a step");
    (1..=n).find(|_| stall.stood(here, ms, quick, ai_level))
}

/// Whenever a walker moves under 2 cm an update, the move update shall count the update's ms and fail with -4 once past
/// 1000 ms (2000 unless quick). [MoveUpdate 0x007A9130: 0x007A97BD-0x007A9864: updates under 300 ms at AI level 2 or
/// more; the limit 0x00C0F6C8]
#[test]
fn a_walker_standing_past_the_limit_fails() {
    struct Case {
        name: &'static str,
        ms: f32,
        quick: bool,
        ai_level: i32,
        fails_at: Option<usize>,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "100 ms, quick: 1100 > 1000", ms: 100.0, quick: true, ai_level: 4, fails_at: Some(11) },
        Case { name: "250 ms at level 2: 1250 > 1000", ms: 250.0, quick: true, ai_level: 2, fails_at: Some(5) },
        Case { name: "not quick: 2100 > 2000", ms: 100.0, quick: false, ai_level: 4, fails_at: Some(21) },
        Case { name: "AI level 1 never", ms: 100.0, quick: true, ai_level: 1, fails_at: None },
        Case { name: "AI level 0 never", ms: 100.0, quick: true, ai_level: 0, fails_at: None },
        Case { name: "updates of 300 ms add nothing", ms: 300.0, quick: true, ai_level: 4, fails_at: None },
        Case { name: "299 ms: 1196 > 1000", ms: 299.0, quick: true, ai_level: 4, fails_at: Some(4) },
    ];
    for case in cases {
        assert_eq!(
            stands_until(case.ms, case.quick, case.ai_level, 200),
            case.fails_at,
            "{}",
            case.name
        );
    }
    // A step of 2 cm or more zeroes the count; a 1 cm step is standing.
    let mut stall = Stall::default();
    let mut here = Vec2::ZERO;
    for _ in 0..10 {
        assert!(!stall.stood(here, 100.0, true, 4));
    }
    here.x += 0.03;
    assert!(!stall.stood(here, 100.0, true, 4), "900 ms stood, then a 3 cm step");
    for _ in 0..10 {
        assert!(!stall.stood(here, 100.0, true, 4), "1000 ms is not past the limit");
    }
    assert!(stall.stood(here, 100.0, true, 4), "1100 ms is");
    let mut short = Stall::default();
    let mut at = Vec2::ZERO;
    assert!(!short.stood(at, 100.0, true, 4));
    let failed = (0..20).find(|_| {
        at.x += 0.01;
        short.stood(at, 100.0, true, 4)
    });
    assert_eq!(failed, Some(10), "the 11th short step passes 1000 ms");
}

/// CCArea::RequestPath 0x0073EA80 returns immediately with a found path, before any grid lookup.
#[test]
fn geometry_proof_found_path_survives_a_missing_grid() {
    let (mut w, _, object) = area_with_creature();
    let mut grid = row_of_blocks();
    let (from, to) = ends(&grid);
    let mut search = None;
    let ctx = walk_context();
    let tables = &crate::game::NoTables;
    let first = grid_call(&mut grid, &mut search, object, 0, from, to);
    assert!(matches!(first, Answer::Path { done: true, .. }));
    assert!(w.walk_grid_of(object).is_none());
    let call = path_call(object, from, to);
    let answer = crate::ai::move_update::request_path(&mut w, tables, &ctx, &mut search, call);
    assert_eq!(answer, Answer::Found);
}

/// CCArea::RequestPath 0x0073EA80 returns on found before touching the path's target or obstacle stamps.
#[test]
fn geometry_proof_found_path_keeps_its_walk_target() {
    let (mut w, area, object) = area_with_creature();
    let mut grid = row_of_blocks();
    let (from, to) = ends(&grid);
    let mut search = None;
    let ctx = walk_context();
    let tables = &crate::game::NoTables;
    let target = w.add(ObjectType::Creature, "target", "target", area, to.extend(0.0));
    let first = grid_call(&mut grid, &mut search, object, 0, from, to);
    assert!(matches!(first, Answer::Path { done: true, .. }));
    w.insert_path_target(object, target);
    let call = path_call(object, from, to);
    assert_eq!(
        request_on(&mut w, tables, &ctx, &mut grid, &mut search, call),
        Answer::Found
    );
    assert_eq!(w.path_target(object), Some(target));
}
