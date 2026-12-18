//! A walk's path request (`CCObject::RequestPath` 0x0073EA80): its ends settled only when no search is under way
//! (`MovementPath::HasPathSearch` 0x0073D6E0), a blocked goal or start repaired, the straight walk tried, one search
//! slice a call (`MovementPath::Step` 0x00A62640), the physics line for a failed search, and the answer 1 kept.

use super::*;
use crate::request_path::{GOAL_REACH, START_REACH};

/// The strip's long walk, (1, 1) to (1, 61) on 8 second-level blocks.
const STRIP_BLOCKS: i32 = 8;

/// The strip's long walk's ends.
fn strip_ends(g: &WalkGrid) -> (Vec2, Vec2) {
    (centre(g, 1, 1), centre(g, 1, 8 * STRIP_BLOCKS - 3))
}

/// `n` calls of the strip's long walk, the far-goal byte as `far` answers it, and the search they leave.
fn strip_calls(n: usize, far: &dyn Fn(Vec2) -> bool) -> (Vec<Answer>, Option<PathSearch>) {
    let g = strip(STRIP_BLOCKS);
    let (a, b) = strip_ends(&g);
    let mut search = None;
    let mut rng = Randoms::default();
    let answers = (0..n)
        .map(|_| {
            g.request::<f32>(
                &mut search,
                a.extend(0.0),
                b.extend(0.0),
                Mover::default(),
                Some(0),
                far,
                None,
                None,
                &mut rng,
            )
            .answer
        })
        .collect();
    (answers, search)
}

/// A level whose physics walk line is clear or not, counting its casts; heights are the points' own.
struct Lines {
    clear: bool,
    cast: std::cell::Cell<usize>,
}

impl Scene for Lines {
    fn ground_height(&self, at: Vec3) -> f32 {
        at.z
    }
    fn segment_clear_except_creatures(&self, _: Vec3, _: Vec3) -> bool {
        true
    }
    fn walk_line(&self, _: Vec3, _: Vec3, _: f32, _: f32, _: f32) -> bool {
        self.cast.set(self.cast.get() + 1);
        self.clear
    }
    fn location_ray_clear(&self, _: &f32, _: Vec3) -> bool {
        true
    }
    fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
        true
    }
}

/// When a path request finds a search under way (its active byte set, or a second-level route held), the path request
/// shall keep that search's ends, whatever the call gives. [RequestPath 0x0073EA80: 0x0073EB91; HasPathSearch
/// 0x0073D6E0: 0x0073D6E6, 0x0073D6EB, 0x0073D6F2, 0x0073D6FC]
#[test]
fn a_search_under_way_keeps_its_ends() {
    struct UnderWay {
        name: &'static str,
        calls: usize,
        clear_supers: bool,
        under_way: bool,
    }
    #[rustfmt::skip]
    let rows = [
        UnderWay { name: "no record", calls: 0, clear_supers: false, under_way: false },
        UnderWay { name: "the second level's route alone", calls: 1, clear_supers: false, under_way: true },
        UnderWay { name: "neither the active byte nor a route", calls: 1, clear_supers: true, under_way: false },
        UnderWay { name: "the active byte alone", calls: 2, clear_supers: true, under_way: true },
    ];
    for row in rows {
        let (_, mut search) = strip_calls(row.calls, &|_| false);
        if row.clear_supers {
            search.as_mut().expect("the search").driver.supers.clear();
        }
        let mut blocked = strip(STRIP_BLOCKS);
        blocked.set_kind(1, 8 * STRIP_BLOCKS - 3, OUTSIDE);
        let (a, b) = strip_ends(&blocked);
        // A blocked goal is repaired, and the repair's rays asked for, only where no search is under way.
        assert_eq!(
            blocked.ends_need_rays(&search, a, b, Mover::default()),
            !row.under_way,
            "{}",
            row.name
        );
    }
    let (_, mut search) = strip_calls(1, &|_| false);
    let first = search
        .as_ref()
        .map(|s| (s.start.xy(), s.goal.xy()))
        .expect("the search");
    let g = strip(STRIP_BLOCKS);
    let (c, d) = (centre(&g, 2, 3), centre(&g, 2, 8 * STRIP_BLOCKS - 5));
    request_once(&g, &mut search, c, d, None);
    let s = search.as_ref().expect("the search");
    assert_eq!(first, (Vec2::new(0.75, 0.75), Vec2::new(30.75, 0.75)));
    assert_eq!(
        (s.start.xy(), s.goal.xy()),
        first,
        "a later call from elsewhere walks the first call's ends"
    );
    let mut g = open_of(OPEN_SIDE);
    let (a, b) = (centre(&g, MIDDLE, 5), centre(&g, MIDDLE, 30));
    assert!(!g.ends_need_rays(&None, a, b, Mover::default()), "both free: no repair");
    g.set_kind(MIDDLE, 30, BLOCKED_KIND);
    assert!(
        g.ends_need_rays(&None, a, b, Mover::default()),
        "the goal blocked: a repair"
    );
}

/// After a path request answers 1, the path request shall answer 1 at once to every later call, its ends as they were
/// and no creature moved; no other answer marks the search found. [RequestPath 0x0073EA80: 0x0073EAFD, SetFound
/// 0x0073EFA7]
#[test]
fn once_found_a_request_answers_1_at_once() {
    let g = open_of(20);
    let (a, b) = (centre(&g, 10, 2), centre(&g, 10, 17));
    let mut search = None;
    assert!(matches!(
        request_once(&g, &mut search, a, b, None).answer,
        Answer::Path { done: true, .. }
    ));
    assert!(search.as_ref().is_some_and(PathSearch::found));
    let again = request_once(&g, &mut search, centre(&g, 3, 3), centre(&g, 15, 15), None);
    assert_eq!(again.answer, Answer::Found);
    assert_eq!(again.moved_start, None);
    let s = search.as_ref().expect("the search");
    assert_eq!((s.start.xy(), s.goal.xy()), (a, b));
    let g = strip(STRIP_BLOCKS);
    let (a, b) = strip_ends(&g);
    let mut search = None;
    for step in ["the setup's first 4", "the setup's second 4"] {
        assert_eq!(
            request_once(&g, &mut search, a, b, None).answer,
            Answer::Searching,
            "{step}"
        );
        assert!(!search.as_ref().is_some_and(PathSearch::found), "{step}: not found");
    }
    assert!(matches!(
        request_once(&g, &mut search, a, b, None).answer,
        Answer::Path { done: false, .. }
    ));
    assert!(
        !search.as_ref().is_some_and(PathSearch::found),
        "a slice's partial path: not found"
    );
    assert_ne!(request_once(&g, &mut search, a, b, None).answer, Answer::Found);
}

/// When a path request with no search under way has both ends free, the path request shall take them as the path's
/// start and goal and move no creature. [RequestPath 0x0073EA80: 0x0073EC5D, 0x0073ECD9, SetStart 0x0073ED4A, SetGoal
/// 0x0073ED5C]
#[test]
fn free_ends_are_taken_as_given() {
    let mut g = single_region(open_of(20));
    for r in 0..19 {
        g.set_kind(r, 10, BLOCKED_KIND);
    }
    let (a, b) = (centre(&g, 10, 2), centre(&g, 10, 17));
    let mut search = None;
    assert_eq!(request_once(&g, &mut search, a, b, None).moved_start, None);
    let s = search.as_ref().expect("the search");
    assert_eq!((s.start.xy(), s.goal.xy()), (a, b));
    let g = grid();
    assert!(
        g.find_route(centre(&g, 8, 1), centre(&g, 8, 8), Mover::default())
            .is_some_and(|r| r.moved_start.is_none())
    );
}

/// If a request's goal is not free, then the path request shall immediately take the nearest free spot within 2 m back
/// toward the start, and keep the goal when none is. [RequestPath 0x0073EA80: 0x0073ECD9; NearestFree 0x0073E7F0]
#[test]
fn a_blocked_goal_takes_the_nearest_free_ground_back_toward_the_start() {
    let g = grid();
    let m = Mover::default();
    let blocked = centre(&g, 2, 2);
    let ground = Ground::flat(0.0);
    let route = g
        .find_route_with(
            centre(&g, 8, 2),
            blocked,
            m,
            true,
            Some(&ground),
            &mut Randoms::default(),
        )
        .expect("a route to the blocked goal's neighbour");
    let end = route.points.last().unwrap().xy();
    assert!(g.is_free(end, m.stamp_radius()));
    assert!(end.distance(blocked) <= 2.0);
    assert!(end.y > blocked.y, "back toward the start (larger y)");
    assert!(route.moved_start.is_none());
    // Nothing free within 2 m: the goal kept, and the path ends at the start's cell, short of it.
    let mut walled = single_region(make(vec![WALL; 6400], 80));
    for r in 0..3 {
        for c in 0..3 {
            walled.set_kind(r, c, OPENED);
        }
    }
    let goal = centre(&walled, 40, 40);
    let probe = m.stamp_radius();
    assert_eq!(
        walled.nearest_free(None, goal.extend(0.0), Vec2::X, GOAL_REACH, &probe),
        SafeSearch::Nothing
    );
    let route = walled
        .find_route(centre(&walled, 1, 1), goal, m)
        .expect("as near as it goes");
    assert_eq!(walled.cell_of(route.points.last().unwrap().xy()), (1, 1));
}

/// FanSearch (0x0073DF70) certifies a candidate at grid height, then asks GroundHeight
/// (0x00685430) for the new first waypoint. It does not teleport the creature.
#[test]
fn a_fan_repair_starts_the_path_on_the_candidates_ground() {
    let g = grid();
    let (blocked, goal) = (centre(&g, 2, 2), centre(&g, 8, 1));
    let ground = Ground::flat(0.125);
    let mut search = None;
    let request = request_once(&g, &mut search, blocked, goal, Some(&ground));
    let path = search.expect("a path request");
    assert!(path.starts_away_from_mover());
    assert_eq!(request.moved_start, None);
    assert_eq!(path.start().z, ground.ground);
    let Answer::Path { points, .. } = request.answer else {
        panic!("the fan found a walkable start");
    };
    assert_eq!(points[0], path.start());
}

/// A host with a larger clearance probe must still have its footprint checked after
/// the fan has found a candidate free for the mover.
#[test]
fn a_fan_repair_respects_a_larger_probe() {
    let g = grid();
    let (blocked, goal) = (centre(&g, 2, 2), centre(&g, 8, 1));
    let ground = Ground::flat(0.0);
    let larger = 1.25;
    let repair = |probe| {
        let mut search = None;
        PathAsk {
            scene: Some(&ground),
            probe,
            ..PathAsk::plain(blocked, goal)
        }
        .on(&g, &mut search, &mut Randoms::default());
        let path = search.unwrap();
        assert!(path.starts_away_from_mover());
        path.start().xy()
    };
    assert!(!g.is_free(repair(None), larger));
    assert!(g.is_free(repair(Some(&larger)), larger));
}

/// If a request's start is not free, then the path request shall start the path at a fan-search spot within 5 m, else
/// move the creature to the nearest free spot within 5 m, else keep the start. [RequestPath 0x0073EA80: 0x0073ECF5,
/// 0x0073ED20, SetPosition 0x0073ED32; FanSearch 0x0073DF70; NearestFree 0x0073E7F0]
#[test]
fn a_blocked_start_is_replaced_by_the_fan_search_or_the_creature_moved_by_nearest_free() {
    let g = grid();
    let m = Mover::default();
    let (open, blocked) = (centre(&g, 8, 1), centre(&g, 2, 2));
    let ground = Ground::flat(0.0);
    let route = g
        .find_route_with(blocked, open, m, true, Some(&ground), &mut Randoms::default())
        .expect("a route from the blocked cell");
    assert!(fan_search(&g, blocked, open - blocked, START_REACH, m, &mut Randoms::default()).is_some());
    assert!(route.moved_start.is_none(), "a fan-search spot moves no creature");
    assert!(
        g.is_free(route.points[0].xy(), m.stamp_radius()),
        "the path starts on free ground"
    );
    let probe = m.stamp_radius();
    let SafeSearch::Found(near) =
        g.nearest_free(Some(&ground), blocked.extend(0.0), open - blocked, START_REACH, &probe)
    else {
        panic!("ground within 5 m");
    };
    let near = near.xy();
    assert!(g.is_free(near, m.stamp_radius()) && near.distance(blocked) <= 5.0);
    // The fan finds nothing within 5 m; NearestFree's rows reach a pocket 6 m across the way: the creature is put
    // there.
    let mut g = single_region(make(vec![OUTSIDE; 6400], 80));
    let (start, goal) = (centre(&g, 40, 20), centre(&g, 40, 40));
    let pocket = start + Vec2::new(1.5, 6.0);
    for middle in [g.cell_of(pocket), g.cell_of(goal)] {
        for r in middle.0 - 1..=middle.0 + 1 {
            for c in middle.1 - 1..=middle.1 + 1 {
                g.set_kind(r, c, 0);
            }
        }
    }
    let mut search = None;
    let moved = request_once(&g, &mut search, start, goal, Some(&ground))
        .moved_start
        .expect("the creature is moved");
    assert_eq!(g.cell_of(moved.xy()), g.cell_of(pocket));
    assert_eq!(
        search.as_ref().map(|s| s.start),
        Some(moved),
        "the path starts where the creature is put"
    );
    // Neither finds anything: the start stays, the path its one point.
    let mut lost = single_region(make(vec![OUTSIDE; 1600], 40));
    lost.set_kind(20, 20, OPENED);
    let at = centre(&lost, 20, 20);
    assert_eq!(
        fan_search(&lost, at, Vec2::X, START_REACH, m, &mut Randoms::default()),
        None
    );
    assert!(lost.search(lost.cell_of(at), (20, 30), m).is_none());
    let route = lost.find_route(at, centre(&lost, 20, 30), m).expect("an answer");
    assert!(route.moved_start.is_none() && route.points.len() == 1 && route.points[0].xy() == at);
}

/// When a request's ends are joined by the straight walk, the path request shall immediately answer 1 with the two ends
/// as the path, by the driver's own walk for a mover wide only by its personal space. [RequestPath 0x0073EA80:
/// 0x0073ED99-0x0073EDDB; Step 0x00A4E1B0: 0x00A4E21A; StepPath 0x00A467A0]
#[test]
fn a_straight_walk_is_answered_as_the_two_ends() {
    let g = open_of(20);
    let (a, b) = (centre(&g, 10, 2), centre(&g, 4, 17));
    let Answer::Path { points, done: true } = request_once(&g, &mut None, a, b, None).answer else {
        panic!("the answer 1");
    };
    assert_eq!(points.iter().map(|p| p.xy()).collect::<Vec<_>>(), [a, b]);
    let mut g = open();
    for c in 3..=6 {
        g.set_kind(4, c, WALL);
        g.set_kind(6, c, WALL);
    }
    let (from, to) = (centre(&g, 5, 1), centre(&g, 5, 8));
    let between = Mover {
        size: 1.2 * g.cell,
        ..Mover::default()
    };
    assert!(!g.direct(from, to, between), "RequestPath's own straight walk: wide");
    let ask = PathAsk {
        mover: between,
        ..PathAsk::plain(from, to)
    };
    let answer = ask.on(&g, &mut None, &mut Randoms::default()).answer;
    let Answer::Path { points, done: true } = answer else {
        panic!("the driver's straight walk answers the two ends: {answer:?}");
    };
    assert_eq!(points.iter().map(|p| p.xy()).collect::<Vec<_>>(), [from, to]);
}

/// If a search answers 5 or 8 with its ends' heights within 0.5 m, then the path request shall cast the physics line
/// once and answer 1 with the two ends when it is clear, else 5. [RequestPath 0x0073EA80: 0x0073EEA2, 0x0073EEAD,
/// 0x0073EF0E-0x0073EF57; WalkLine 0x00685920]
#[test]
fn a_failed_search_within_half_a_metre_of_height_takes_the_physics_line() {
    struct Fallback {
        name: &'static str,
        goal_tenths: i16,
        line_clear: bool,
        casts: usize,
        two_ends: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Fallback { name: "0.5 m apart, a clear line", goal_tenths: 5, line_clear: true, casts: 1, two_ends: true },
        Fallback { name: "0.5 m apart, a blocked line", goal_tenths: 5, line_clear: false, casts: 1, two_ends: false },
        Fallback { name: "0.6 m apart: no line", goal_tenths: 6, line_clear: true, casts: 0, two_ends: false },
    ];
    for row in rows {
        let mut g = open();
        g.heights = Arc::new(vec![row.goal_tenths; 100]);
        g.height_unit = 0.1;
        // A start far off the grid: free, but no cell, so the search answers 5.
        let (start, goal) = (Vec2::new(1000.0, 1000.0), centre(&g, 5, 5));
        let scene = Lines {
            clear: row.line_clear,
            cast: std::cell::Cell::new(0),
        };
        let answer = request_once(&g, &mut None, start, goal, Some(&scene)).answer;
        assert_eq!(scene.cast.get(), row.casts, "{}: casts", row.name);
        match answer {
            Answer::Path { points, done: true } if row.two_ends => {
                assert_eq!(
                    points.iter().map(|p| p.xy()).collect::<Vec<_>>(),
                    [start, goal],
                    "{}",
                    row.name
                );
            }
            Answer::NoPath if !row.two_ends => {}
            other => panic!("{}: {other:?}", row.name),
        }
    }
}

/// When a search needs several calls, the path request shall answer in this order: 4 for each setup call, 3 with the
/// first leg's stretch alone, then 3 with the path lengthened toward the goal. [MovementPath::Step 0x00A62640:
/// 0x00A626D7; Step 0x00A4E1B0; RunLeg 0x00A4D1F0]
#[test]
fn a_long_walk_is_answered_in_stretches_that_lengthen_toward_the_goal() {
    let (answers, _) = strip_calls(4, &|_| false);
    assert_eq!(
        (&answers[0], &answers[1]),
        (&Answer::Searching, &Answer::Searching),
        "the setup's two calls"
    );
    let Answer::Path { points, done: false } = &answers[2] else {
        panic!("the first leg's stretch: {:?}", answers[2]);
    };
    let (_, b) = strip_ends(&strip(STRIP_BLOCKS));
    assert!(
        points.len() >= 2 && points.last().unwrap().xy().distance(b) > 4.0,
        "a part of the way only: {points:?}"
    );
    assert!(
        matches!(answers[3], Answer::Path { done: false, .. }),
        "the later calls go on with it"
    );
    let g = strip(STRIP_BLOCKS);
    let (a, b) = strip_ends(&g);
    let route = g.find_route(a, b, Mover::default()).expect("a route");
    assert!(route.trace.len() > 1);
    assert_eq!(route.call, 3);
    assert_eq!(route.trace[0], (3, points.clone()));
    assert!(points.len() < route.points.len());
    assert_eq!(route.trace.last().unwrap().1, route.points);
    assert_eq!(route.points.last().unwrap().xy(), b);
    assert!(route.trace.windows(2).all(|w| w[0].0 < w[1].0));
    let mut ends: Vec<f32> = route
        .trace
        .iter()
        .map(|(_, p)| p.last().unwrap().xy().distance(b))
        .collect();
    ends.dedup();
    assert!(
        ends.windows(2).all(|pair| pair[0] > pair[1]),
        "remaining distances {ends:?}"
    );
}

/// Whenever the far-goal byte is clear, the path request shall never answer done a path its walker has not walked; the
/// first call finding it set answers done, never for a path not yet finished. [MovementPath::Step 0x00A62640:
/// 0x00A6265D-0x00A62666; IsSmoothingDone 0x00A4C4A0: 0x00A4C4A6]
#[test]
fn the_far_goal_byte_is_taken_afresh_each_call_and_settles_only_a_finished_path() {
    let (answers, _) = strip_calls(4, &|_| true);
    assert_eq!((&answers[0], &answers[1]), (&Answer::Searching, &Answer::Searching));
    for (k, answer) in answers.iter().enumerate().skip(2) {
        assert!(
            matches!(answer, Answer::Path { done: false, .. }),
            "call {}: not finished, not done: {answer:?}",
            k + 1
        );
    }
    let g = strip(STRIP_BLOCKS);
    let (a, b) = strip_ends(&g);
    let far = std::cell::Cell::new(false);
    let mut search = None;
    let mut rng = Randoms::default();
    let goal_far = |_: Vec2| far.get();
    let mut call = || {
        let ask = PathAsk {
            far: &goal_far,
            ..PathAsk::plain(a, b)
        };
        ask.on(&g, &mut search, &mut rng).answer
    };
    for n in 0..300 {
        let answer = call();
        assert!(
            matches!(answer, Answer::Searching | Answer::Path { done: false, .. }),
            "call {n}, the byte clear: {answer:?}"
        );
    }
    far.set(true);
    assert!(
        matches!(call(), Answer::Path { done: true, .. }),
        "the byte set on this call settles it"
    );
}

/// If a leg ends on a shut door's cell, then the path request shall answer 6 on that leg's own call, with no path and
/// the barred cell the one nearest the leg's end. [RunLeg 0x00A4D1F0; FineSearch::BuildPath 0x00A54EF0; RequestPath
/// 0x0073EA80]
#[test]
fn a_door_on_a_leg_is_answered_6_on_that_legs_call_at_the_cell_nearest_its_end() {
    let mut g = row_of_blocks();
    for r in 0..25 {
        g.set_kind(r, 8, WALL);
    }
    g.set_kind(2, 8, DOOR);
    g.set_kind(3, 8, DOOR);
    let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
    assert_eq!(found.barred, Some((2, 8)));
    let (a, b) = (centre(&g, 2, 1), centre(&g, 2, 23));
    let route = g.find_route(a, b, Mover::default()).expect("an answer");
    assert!(route.points.is_empty());
    assert_eq!(route.barred.map(|p| g.cell_of(p)), Some((2, 8)));
    assert_eq!(route.call, found.calls, "the door's leg's own call");
    assert!(
        route.call >= 3,
        "the plan, the first leg, then the door's: {}",
        route.call
    );
    let mut opened = g.clone();
    opened.set_kind(2, 8, OPENED);
    opened.set_kind(3, 8, OPENED);
    let through = opened.find_route(a, b, Mover::default()).expect("an answer");
    assert!(through.barred.is_none() && through.points.len() >= 2);
    let mut round = row_of_blocks();
    for r in 0..25 {
        round.set_kind(r, 8, WALL);
    }
    round.set_kind(20, 8, OPENED);
    let detour = round.find_route(a, b, Mover::default()).expect("an answer");
    assert!(detour.barred.is_none() && detour.points.len() > 2);
    assert_eq!(detour.call, 2, "a found path is first walked on its first leg's call");
    let whole = round.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
    assert_eq!(whole.first_leg, 2);
    assert!(whole.calls > whole.first_leg);
    assert!(
        row_of_blocks()
            .search_route((2, 1), (2, 23), Mover::default())
            .expect("a search")
            .barred
            .is_none(),
        "no door, no 6"
    );
}

/// A leg crossing two shut doors shall report the door cell nearest its goal: BuildPath scans the goal-first chain and
/// keeps its first door cell. [FineSearch::BuildPath 0x00A54EF0; Pathfinder::RunLeg 0x00A4D1F0]
#[test]
fn a_walk_through_two_doors_requests_the_door_cell_nearest_the_goal() {
    let mut grid = open_of(24);
    for row in 0..24 {
        for column in [6, 7, 16] {
            grid.set_kind(row, column, if (9..=13).contains(&row) { DOOR } else { WALL });
        }
    }
    let blocker = |grid: &WalkGrid, start, goal| {
        grid.find_route(centre(grid, 11, start), centre(grid, 11, goal), Mover::default())
            .expect("a route")
            .barred
            .map(|p| grid.cell_of(p).1)
    };
    assert_eq!(blocker(&grid, 2, 21), Some(16));
    assert_eq!(blocker(&grid, 21, 2), Some(6));
    // A single thick door: its goal-side cell.
    for row in 9..=13 {
        grid.set_kind(row, 16, OPENED);
    }
    assert_eq!(blocker(&grid, 2, 21), Some(7));
}

/// When a path is asked for, the search shall start from the cell `RowOfPoint` and `ColumnOfPoint` give the start (the
/// grid's padding taken off, the quotient rounded), which on a grid whose padding is not half a cell is not the cell
/// the point lies over. [Pathfinder::Setup 0x00A4D8E0; RowOfPoint 0x00A49410, ColumnOfPoint 0x00A49440]
#[test]
fn a_search_starts_from_the_cell_the_grids_padding_gives_its_start() {
    // The offset grid: base (100, 10), padding 0.1, cells of 0.5.
    let g = offset_grid();
    let (from, to) = (Vec2::new(100.4, 10.4), Vec2::new(100.9, 10.9));
    let mut search = None;
    request_once(&g, &mut search, from, to, None);
    let search = search.expect("a search made");
    assert_eq!(search.start_cell(), g.point_cell(search.start.xy()));
    assert_eq!(g.point_cell(from), (1, 1));
    assert_eq!(g.cell_of(from), (0, 0), "the cell the point lies over");
}

/// CCArea::RequestPath 0x0073EA80 calls Direct and appends both waypoints even for a short clear line.
#[test]
fn geometry_proof_direct_path_keeps_a_goal_five_mm_away() {
    let g = open();
    let start = centre(&g, 4, 4);
    let goal = start + Vec2::X * 0.005;
    let m = Mover::default();
    assert!(g.direct(start, goal, m));
    let route = g.find_route(start, goal, m).unwrap();
    assert_eq!(route.points, [start.extend(0.0), goal.extend(0.0)]);
}

/// Direct samples a horizontal stride for the full 3D length (0x00A4BB80). On a steep approach it
/// reaches a counted cell beyond the endpoint and RequestPath must try the pathfinder.
#[test]
fn request_path_keeps_endpoint_heights_for_direct() {
    let mut g = open();
    let a = centre(&g, 4, 2).extend(5.0);
    let b = centre(&g, 4, 4);
    g.add_counter(4, 5);
    let asks_pathfinder = |z| {
        g.request::<f32>(
            &mut None,
            a,
            b.extend(z),
            Mover::default(),
            Some(0),
            &|_| false,
            None,
            None,
            &mut Randoms::default(),
        )
        .stepped
    };
    assert!(!asks_pathfinder(a.z));
    assert!(asks_pathfinder(a.z + 3.0 * g.cell));
}

/// StepPath (0x00A467A0) changes the mover radius but passes the same 3D ends to Step
/// (0x00A4E1B0). The climb reaches a counter one cell beyond the goal even for the narrower
/// retry. RunLeg (0x00A4D1F0) keeps the start slightly above the grid and the exact goal.
#[test]
fn a_climb_still_reaches_the_counter_when_the_pathfinder_retries_at_stamp_radius() {
    let mut g = open();
    g.height_unit = 0.0625;
    set_height(&mut g, (4, 3), 8);
    set_height(&mut g, (4, 4), 16);
    g.add_counter(4, 5);
    let start = centre(&g, 4, 2).extend(0.0625);
    let goal = g.centre(4, 4);
    for size in [0.5, 0.6] {
        let m = Mover {
            size,
            ..Mover::default()
        };
        assert!(g.direct(start.xy(), goal.xy(), m));
        assert!(!g.straight_walk(start, goal, m.stamp_radius(), m.class, false, false));
        let request = g.request::<f32>(
            &mut None,
            start,
            goal,
            m,
            Some(0),
            &|_| false,
            None,
            None,
            &mut Randoms::default(),
        );
        let Answer::Path { points, done } = request.answer else {
            panic!("the climb has a fine path");
        };
        assert!(!done, "size {size} should start a fine leg");
        assert_eq!(points.first(), Some(&start));
        assert_eq!(points.last(), Some(&goal));
    }
}

/// CCArea::RequestPath 0x0073EA80 appends the goal written by NearestFree 0x0073E7F0, including ground z.
#[test]
fn geometry_proof_direct_path_keeps_the_repaired_goals_height() {
    let mut g = open();
    let start = centre(&g, 4, 2);
    let goal = centre(&g, 4, 7);
    g.set_kind(4, 7, WALL);
    let m = Mover::default();
    let ground = Ground::flat(0.125);
    let probe = m.stamp_radius();
    assert!(!g.is_free(goal, probe));
    let SafeSearch::Found(repaired) = g.nearest_free(Some(&ground), goal.extend(0.0), -Vec2::X, GOAL_REACH, &probe)
    else {
        panic!("the goal repaired");
    };
    assert!(g.direct(start, repaired.xy(), m));
    let route = g
        .find_route_with(start, goal, m, true, Some(&ground), &mut Randoms::default())
        .unwrap();
    assert_eq!(route.points.last(), Some(&repaired));
}

/// IsSegmentClearExceptMover 0x0067CFA0 fails without a physics scene, including the ray of 0x0073DE70.
#[test]
fn geometry_proof_no_scene_cannot_certify_a_safe_location() {
    let g = open();
    let p = centre(&g, 5, 5);
    let probe = 0.3_f32;
    assert!(g.is_free(p, probe));
    assert!(!g.is_location_safe_in(None, p.extend(0.0), &probe));
}
