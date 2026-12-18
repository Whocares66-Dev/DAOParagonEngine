//! A walk's search as its requests see it: the answers of successive calls (`Pathfinder::Step` 0x00A4E1B0, `Setup`
//! 0x00A4D8E0, `RunLeg` 0x00A4D1F0, `ReplanLongRoute` 0x00A4DDA0), a goal the cells cannot reach (`FineSearch::Search`
//! 0x00A555B0), a shut door on a leg (`FineSearch::BuildPath` 0x00A54EF0), and the finished path's ends.

use super::*;

/// The calls a long route's driver runs before its replan (`Step` 0x00A4E2A3: the tenth).
const REPLAN_CALL: usize = 10;
/// The second-level route's length past which it is planned to its middle and replanned (0x00A4DC0E: over 25 nodes).
const LONG_STRIP: i32 = 30;
const WHOLE_STRIP: i32 = 25;

/// Every answer of `n` RequestPath calls of a walk from `from` to `to` on `g`, the follower at `follower(call)`.
fn calls(g: &WalkGrid, from: Vec2, to: Vec2, n: usize, follower: impl Fn(usize) -> usize) -> Vec<Answer> {
    let mut search = None;
    let mut rng = Randoms::default();
    (0..n)
        .map(|call| {
            let ask = PathAsk {
                follower: Some(follower(call)),
                ..PathAsk::plain(from, to)
            };
            ask.on(g, &mut search, &mut rng).answer
        })
        .collect()
}

/// When a walk not joined by a straight walk is searched, the pathfinder shall answer its calls in this order: 4 once
/// on one level, or twice on two levels, then 3 with the path growing, then 1. [Step 0x00A4E1B0; Setup 0x00A4D8E0:
/// 0x00A4DAB1-0x00A4DB02; RunLeg 0x00A4D1F0]
#[test]
fn a_search_answers_its_planning_calls_then_its_growing_path_then_done() {
    struct Calls {
        name: &'static str,
        grid: fn() -> WalkGrid,
        from: (i32, i32),
        to: (i32, i32),
        opens: &'static str,
    }
    fn one_level() -> WalkGrid {
        let mut g = row_of_blocks();
        g.set_kind(2, 9, WALL);
        g
    }
    fn two_levels() -> WalkGrid {
        let mut g = strip(4);
        g.set_kind(3, 10, WALL);
        g
    }
    #[rustfmt::skip]
    let rows = [
        Calls { name: "one level: one 4", grid: one_level, from: (2, 2), to: (2, 22), opens: "SP" },
        Calls { name: "two levels, different parents: two 4s", grid: two_levels, from: (3, 1), to: (3, 30), opens: "SSP" },
    ];
    for row in rows {
        let g = (row.grid)();
        let seen = answers(
            &g,
            centre(&g, row.from.0, row.from.1),
            centre(&g, row.to.0, row.to.1),
            None,
        );
        assert!(
            seen.starts_with(row.opens) && seen.ends_with('D'),
            "{}: {seen}",
            row.name
        );
        assert!(
            seen[row.opens.len() - 1..seen.len() - 1].chars().all(|c| c == 'P'),
            "{}: grows until done: {seen}",
            row.name
        );
    }
}

/// When both ends of a search are in one first-level node, the pathfinder shall answer no 4: the first call already
/// answers the growing path or the finished one. [Setup 0x00A4D8E0: 0x00A4DA43-0x00A4DA94, the answer 7]
#[test]
fn ends_in_one_node_skip_the_planning_calls() {
    let mut g = row_of_blocks();
    for r in 0..=1 {
        g.set_kind(r, 2, WALL);
    }
    let seen = answers(&g, centre(&g, 1, 1), centre(&g, 1, 3), None);
    assert!(seen.starts_with('P') || seen == "D", "{seen}");
}

/// If an end of a search has no region and the physics line fails, then the path request shall immediately answer 8
/// with no path. [Setup 0x00A4D8E0: 0x00A4D9DB-0x00A4D9ED; RequestPath 0x0073EA80]
#[test]
fn an_end_with_no_region_is_no_path_at_once() {
    let g = row_of_blocks();
    let no_line = Ground {
        walks: false,
        ..Ground::flat(0.0)
    };
    assert_eq!(
        answers(&g, centre(&g, 2, 2), Vec2::new(100.0, 100.0), Some(&no_line)),
        "N"
    );
}

/// When a long route's driver runs its tenth call, the pathfinder shall answer 4 for the replan between the slices that
/// grow the path; a route of 25 second-level nodes or fewer answers a slice there. [Step 0x00A4E1B0:
/// 0x00A4E2A3-0x00A4E2D3; ReplanLongRoute 0x00A4DDA0]
#[test]
fn a_long_routes_tenth_call_is_the_replans_4() {
    let g = strip(LONG_STRIP);
    let long = calls(
        &g,
        centre(&g, 1, 1),
        centre(&g, 1, 8 * LONG_STRIP - 3),
        REPLAN_CALL,
        |_| 0,
    );
    assert_eq!(
        (&long[0], &long[1]),
        (&Answer::Searching, &Answer::Searching),
        "the setup's calls"
    );
    for (k, answer) in long.iter().enumerate().take(REPLAN_CALL - 1).skip(2) {
        assert!(
            matches!(answer, Answer::Path { done: false, .. }),
            "call {}: {answer:?}",
            k + 1
        );
    }
    assert_eq!(long[REPLAN_CALL - 1], Answer::Searching, "the replan");
    let g = strip(WHOLE_STRIP);
    let whole = calls(
        &g,
        centre(&g, 1, 1),
        centre(&g, 1, 8 * WHOLE_STRIP - 3),
        REPLAN_CALL,
        |_| 0,
    );
    assert!(
        matches!(whole[REPLAN_CALL - 1], Answer::Path { done: false, .. }),
        "{:?}",
        whole[REPLAN_CALL - 1]
    );
}

/// When a follower's waypoint is given on the calls that run the setup, the pathfinder shall never let it change a
/// later answer: the calls answer as a search whose follower was at 0. [internal; Step 0x00A4E1B0: 0x00A4E1E6,
/// 0x00A4E287]
#[test]
fn a_follower_given_during_the_setup_is_forgotten() {
    let g = strip(8);
    let (a, b) = (centre(&g, 1, 1), centre(&g, 1, 8 * 8 - 3));
    let plain = calls(&g, a, b, 8, |_| 0);
    assert!(matches!(plain[2], Answer::Path { done: false, .. }), "{:?}", plain[2]);
    assert_eq!(calls(&g, a, b, 8, |call| if call < 2 { 9 } else { 0 }), plain);
}

/// If the cells cannot reach a goal, then the pathfinder shall end the search with a path that stops short of it, at
/// the cells toward the node nearest it, with no goal point and nothing barred. [FineSearch::Search 0x00A555B0;
/// PushOpenNode 0x00A552E0; RunLeg 0x00A4D1F0]
#[test]
fn a_walled_off_goal_ends_the_search_short_of_it() {
    let mut g = single_region(open_of(20));
    for r in 8..=12 {
        for c in 13..=17 {
            if r == 8 || r == 12 || c == 13 || c == 17 {
                g.set_kind(r, c, WALL);
            }
        }
    }
    let (from, to) = (centre(&g, 10, 3), centre(&g, 10, 15));
    let found = g
        .find_route(from, to, Mover::default())
        .expect("a path short of the goal");
    let last = *found.points.last().expect("points");
    assert!(
        last.xy().distance(to) >= 2.0 * g.cell,
        "the path stops outside the walls: {last:?}"
    );
    assert!(
        last.xy().distance(to) < from.distance(to),
        "and nearer the goal than the start"
    );
    assert!(found.barred.is_none());
}

/// If a leg's cells cross a shut door's, then the path request shall answer 6 with the door cell's position and stop
/// the search, so the next call starts again from the straight walk. [FineSearch::BuildPath 0x00A54EF0;
/// MapSearchEnvironment::IsDoorCell 0x00A45570; RunLeg 0x00A4D1F0; RequestPath 0x0073EA80]
#[test]
fn a_shut_door_on_a_leg_bars_the_walk_at_its_cell_and_the_next_call_starts_again() {
    let mut g = single_region(open());
    for r in 0..10 {
        g.set_kind(r, 5, DOOR);
    }
    let (from, to) = (centre(&g, 5, 2), centre(&g, 5, 8));
    let mut search: Option<PathSearch> = None;
    let barred = (0..20)
        .map(|_| request_once(&g, &mut search, from, to, None).answer)
        .find_map(|a| match a {
            Answer::Barred(at) => Some(at),
            _ => None,
        })
        .expect("the door bars the walk");
    let (r, c) = g.point_cell(barred);
    assert_eq!(c, 5, "the barred place is a door cell");
    assert_eq!(barred, g.cell_position(r, c).xy(), "at the cell's position");
    for r in 0..10 {
        g.set_kind(r, 5, OPENED);
    }
    match request_once(&g, &mut search, from, to, None).answer {
        Answer::Path { points, done: true } => assert_eq!(points.len(), 2, "the straight walk's two ends"),
        other => panic!("the open door is walked straight through: {other:?}"),
    }
}

/// After a shut door bars a two-level search's first leg, the pathfinder shall answer the next call 4 for the first
/// level's setup, the second-level route kept, then the first leg again from the start. [Setup 0x00A4D8E0: 0x00A4DD28;
/// RunLeg 0x00A4D1F0; 0x0073D6E0]
#[test]
fn after_a_door_the_search_sets_up_the_first_level_again_and_starts_the_legs_over() {
    let mut shut = strip(8);
    for r in 0..8 {
        shut.set_kind(r, 4, WALL);
    }
    shut.set_kind(1, 4, DOOR);
    let mut opened = shut.clone();
    opened.set_kind(1, 4, 0);
    let (a, b) = (centre(&shut, 1, 1), centre(&shut, 1, 8 * 8 - 3));
    let mut search = None;
    let mut rng = Randoms::default();
    let mut ask = |g: &WalkGrid, search: &mut Option<PathSearch>| PathAsk::plain(a, b).on(g, search, &mut rng).answer;
    assert_eq!(ask(&shut, &mut search), Answer::Searching, "the second level's search");
    assert_eq!(ask(&shut, &mut search), Answer::Searching, "the first level's");
    assert!(
        matches!(ask(&shut, &mut search), Answer::Barred(_)),
        "the first leg's door"
    );
    assert_eq!(
        ask(&opened, &mut search),
        Answer::Searching,
        "the first level's setup again"
    );
    let Answer::Path { points, done: false } = ask(&opened, &mut search) else {
        panic!("the first leg again");
    };
    assert_eq!(points.first().map(|p| p.xy()), Some(a));
    let last = opened.cell_of(points.last().expect("points").xy());
    assert!(last.1 < 6, "the leg to (1, 6): {points:?}");
}

/// When a search finishes at its goal, the pathfinder shall answer waypoints from the start to the goal, each to within
/// 0.1 mm, the goal's own cell never a waypoint. [Collapse 0x00A4C2A0; SmoothWindow 0x00A4CE40; CornerPass 0x00A4D110;
/// RunLeg 0x00A4D1F0]
#[test]
fn a_finished_path_runs_from_the_exact_start_to_the_exact_goal() {
    let mut g = single_region(open_of(20));
    for r in 3..20 {
        g.set_kind(r, 10, WALL);
    }
    let (from, to) = (
        centre(&g, 15, 5) + Vec2::new(0.1, 0.05),
        centre(&g, 15, 15) - Vec2::new(0.07, 0.1),
    );
    let found = g.find_route(from, to, Mover::default()).expect("a way round the wall");
    let points: Vec<Vec2> = found.points.iter().map(|p| p.xy()).collect();
    // The exact ends: the start and the goal are copied in, not taken from a cell.
    assert!(points[0].distance(from) < 1e-4, "the exact start");
    assert!(points[points.len() - 1].distance(to) < 1e-4, "the exact goal");
    assert!(
        !points.contains(&centre(&g, 15, 15)),
        "the goal's own cell is no waypoint"
    );
}

/// When the look-ahead's timer is restarted, the walk grid shall answer 0 at once and then the seconds since the
/// restart on the grid's clock. [internal; LookAheadApproach 0x00A62C90; AbstractSearch::Search 0x00A53440]
#[test]
fn the_look_aheads_timer_reads_the_grids_clock_from_its_restart() {
    let now = Arc::new(std::sync::Mutex::new(5.0_f64));
    let read = now.clone();
    let g = open_of(2).with_clock(Clock::new(move || *read.lock().expect("the clock")));
    let timer = g.restarted_timer();
    assert_eq!(timer(), 0.0);
    *now.lock().expect("the clock") = 5.25;
    assert_eq!(timer(), 0.25);
}

/// FineSearch::BuildPath 0x00A54EF0 scans the predecessor chain from the goal. RunLeg 0x00A4D1F0
/// reports the first door cell in that order. The whole corridor belongs to one region and one leg.
#[test]
fn geometry_proof_one_leg_reports_the_door_nearest_the_goal() {
    let mut g = open_of(24);
    g.levels = Arc::new(vec![coarse_level(24, 1, 1, vec![vec![entrance((11, 2), vec![])]])]);
    for row in 0..24 {
        for col in [6, 7, 16] {
            g.set_kind(row, col, if (9..=13).contains(&row) { DOOR } else { WALL });
        }
    }
    let found = g.search_route((11, 2), (11, 21), Mover::default()).unwrap();
    assert_eq!(found.barred.map(|(_, col)| col), Some(16));
}

/// Pathfinder::Setup 0x00A4D8E0 returns 5 for a missing abstraction. Step 0x00A4E1B0 propagates it.
#[test]
fn geometry_proof_no_abstraction_cannot_start_a_fine_detour() {
    use crate::pathfinder::{Driver, Slice};
    let mut g = open();
    g.levels = Arc::new(Vec::new());
    g.set_kind(4, 5, WALL);
    let mover = Mover::default();
    let ends = (centre(&g, 4, 2), centre(&g, 4, 7));
    assert!(!g.direct(ends.0, ends.1, mover));
    let mut driver = Driver::new((4, 2), (4, 7), mover, true);
    let ends = (ends.0.extend(0.0), ends.1.extend(0.0));
    assert_eq!(driver.step(&g, mover, Some(ends), Some(0), false), Slice::NoPath);
}
