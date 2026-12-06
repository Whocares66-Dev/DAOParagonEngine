//! A search's coarse plan: the setup's answers by the ends' regions and levels (`Pathfinder::Setup` 0x00A4D8E0), the
//! second level's route and the corridor it keeps the first level to (`SetRouteMask` 0x00A464D0, over 5 super nodes),
//! a long route planned to its middle (over 25) and replanned (`ReplanLongRoute` 0x00A4DDA0), the time limit, and the
//! coarse A* both levels share (`AbstractSearch::Search` 0x00A53440, `PushOpenNode` 0x00A53340, `RelaxOpenNode`
//! 0x00A533C0).

use super::*;
use crate::ai::pathfinding::pathfinder::{Coarse, ESTIMATE_WEIGHT, SUPER_MASK_OVER, SUPER_MIDPOINT_OVER, coarse_astar};

/// The strip's long walk on `n` second-level blocks: (1, 1) to (1, 8n - 3).
fn strip_goal(n: i32) -> (i32, i32) {
    (1, 8 * n - 3)
}

/// A coarse A* from `s` to `g` over `edges`, a step costing `step`, the estimate `estimate`, no time limit: its route.
fn astar(
    (s, g): ((u32, u8), (u32, u8)),
    edges: impl Fn((u32, u8)) -> Vec<(u32, u8)>,
    step: impl Fn((u32, u8), (u32, u8)) -> f32,
    estimate: impl Fn((u32, u8)) -> f32,
) -> Option<Vec<(u32, u8)>> {
    coarse_astar(s, g, edges, step, estimate, None, &Clock::default())
}

/// When a search is set up, the pathfinder shall answer by its ends: no route without a region or a route, the cell
/// search at once in one region, else the plan, from the second level if parents differ. [Setup 0x00A4D8E0:
/// 0x00A4D9DB-0x00A4D9ED, 0x00A4DA43-0x00A4DB02, 0x00A4DB95-0x00A4DBA9, 0x00A4DD1A]
#[test]
fn a_searchs_setup_answers_by_its_ends_regions_and_levels() {
    struct Setup {
        name: &'static str,
        grid: fn() -> WalkGrid,
        start: (i32, i32),
        goal: (i32, i32),
        first_leg: Option<usize>,
    }
    fn three() -> WalkGrid {
        three_blocks(&[(3, 6)], 0)
    }
    fn no_first_route() -> WalkGrid {
        let mut g = three();
        Arc::make_mut(&mut g.levels)[0].blocks[0][0].edges.clear();
        g
    }
    fn no_second_route() -> WalkGrid {
        let mut g = strip(8);
        for block in &mut Arc::make_mut(&mut g.levels)[1].blocks {
            for entrance in block {
                entrance.edges.clear();
            }
        }
        g
    }
    fn one_level() -> WalkGrid {
        let mut g = strip(8);
        Arc::make_mut(&mut g.levels).truncate(1);
        g
    }
    fn eight() -> WalkGrid {
        strip(8)
    }
    #[rustfmt::skip]
    let rows = [
        Setup { name: "a goal in a block of no entrances: no route", grid: three, start: (2, 1), goal: (12, 12), first_leg: None },
        Setup { name: "a start there: no route", grid: three, start: (12, 12), goal: (2, 1), first_leg: None },
        Setup { name: "one region: the first leg on call 1", grid: three, start: (1, 1), goal: (3, 3), first_leg: Some(1) },
        Setup { name: "no first-level route: no path", grid: no_first_route, start: (2, 1), goal: (2, 13), first_leg: None },
        Setup { name: "no second-level route: no path, no fallback", grid: no_second_route, start: (1, 1), goal: (1, 61), first_leg: None },
        Setup { name: "one level: one 4, the first leg on call 2", grid: one_level, start: (1, 1), goal: (1, 61), first_leg: Some(2) },
        Setup { name: "one parent: one 4", grid: eight, start: (1, 1), goal: (1, 6), first_leg: Some(2) },
        Setup { name: "parents that differ: two 4s, the first leg on call 3", grid: eight, start: (1, 1), goal: (1, 61), first_leg: Some(3) },
    ];
    for row in rows {
        let g = (row.grid)();
        let found = g.search_route(row.start, row.goal, Mover::default());
        assert_eq!(found.as_ref().map(|f| f.first_leg), row.first_leg, "{}", row.name);
    }
    let g = three();
    assert!(g.region_of(12, 12).is_none());
    assert!(matches!(g.coarse_route((2, 1), (12, 12)), Coarse::Nowhere));
    assert!(matches!(g.coarse_route((1, 1), (3, 3)), Coarse::Same));
    assert!(matches!(
        no_first_route().coarse_route((2, 1), (2, 13)),
        Coarse::Nowhere
    ));
    assert!(matches!(
        no_second_route().coarse_route((1, 1), strip_goal(8)),
        Coarse::Nowhere
    ));
    assert!(
        matches!(one_level().coarse_route((1, 1), strip_goal(8)), Coarse::Route(_)),
        "the first level alone has one"
    );
    let found = g.search_route((1, 1), (3, 3), Mover::default()).expect("a search");
    assert!(found.complete && found.cells.last() == Some(&(3, 3)));
    assert!(
        one_level()
            .search_route((1, 1), strip_goal(8), Mover::default())
            .is_some_and(|f| f.complete)
    );
}

/// When a second-level route has more than 5 nodes, the pathfinder shall keep the first level's route to the
/// second-level blocks on it; with 5 or fewer the first level is free. [Setup 0x00A4D8E0: 0x00A4DBBB; SetRouteMask
/// 0x00A464D0]
#[test]
fn a_second_level_route_over_five_nodes_keeps_the_first_level_to_its_corridor() {
    struct Corridor {
        name: &'static str,
        blocks: i32,
        kept: bool,
    }
    let at = SUPER_MASK_OVER as i32;
    #[rustfmt::skip]
    let rows = [
        Corridor { name: "4 nodes: the cheaper lower chain", blocks: 4, kept: false },
        Corridor { name: "exactly 5: free", blocks: at, kept: false },
        Corridor { name: "6: kept to the upper chain", blocks: at + 1, kept: true },
        Corridor { name: "8: kept", blocks: 8, kept: true },
    ];
    for row in rows {
        let Coarse::Route(cells) = strip(row.blocks).coarse_route((1, 1), strip_goal(row.blocks)) else {
            panic!("{}: a route", row.name);
        };
        assert_eq!(cells.iter().all(|c| c.0 < 4), row.kept, "{}: {cells:?}", row.name);
    }
    let g = strip(8);
    let (a, b) = (
        g.super_node((0, 0)).unwrap(),
        g.super_node((block_at(&g, 15, 0), 0)).unwrap(),
    );
    let route = g
        .super_route(a, b, (1, 1), strip_goal(8), Mover::default())
        .expect("a super route");
    assert_eq!(route.len(), 8, "one node a second-level block");
    assert!(route.iter().all(|&(_, e)| e == 0), "the upper entrances");
    let Coarse::Route(cells) = g.coarse_route((1, 1), strip_goal(8)) else {
        panic!("a route")
    };
    assert_eq!(cells.len(), 16);
    let mut one = g.clone();
    Arc::make_mut(&mut one.levels).truncate(1);
    let Coarse::Route(free) = one.coarse_route((1, 1), strip_goal(8)) else {
        panic!("a route")
    };
    assert!(
        free.iter().any(|c| c.0 >= 4),
        "one level: no corridor, the lower chain {free:?}"
    );
}

/// When a second-level route has more than 25 nodes, the pathfinder shall plan the first level to its middle node's
/// child entrance and again from there, no path if that node has none. [Setup 0x00A4D8E0: 0x00A4DC0E,
/// 0x00A4DC27-0x00A4DC35; FindChildEntrance 0x00A4A080]
#[test]
fn a_second_level_route_over_25_nodes_is_planned_to_its_middle() {
    let n = 30;
    let (start, goal) = ((1, 1), strip_goal(n));
    let g = strip(n);
    let Coarse::Midway(cells) = g.coarse_route(start, goal) else {
        panic!("a plan to the middle");
    };
    // The route is goal first, so its index 15 of 30 is second-level block 14: block 28 of the upper row under it.
    assert_eq!(cells.last(), Some(&(1, 4 * 28 + 2)));
    assert_eq!(g.find_child_entrance((14, 0), 0), Some((block_at(&g, 28, 0), 0)));
    assert_eq!(g.find_child_entrance((14, 1), 0), Some((block_at(&g, 28, 1), 0)));
    let found = g.search_route(start, goal, Mover::default()).expect("a search");
    assert!(found.complete && found.barred.is_none());
    assert_eq!(
        found.cells.last(),
        Some(&goal),
        "asked again there, it reaches the goal"
    );
    assert!(found.cells.contains(&(1, 4 * 28 + 2)));
    assert!(
        matches!(
            strip(SUPER_MIDPOINT_OVER as i32).coarse_route((1, 1), strip_goal(25)),
            Coarse::Route(_)
        ),
        "25 planned whole"
    );
    let mut cut = strip(n);
    for block in [28, 29] {
        Arc::make_mut(&mut cut.levels)[0].blocks[block][0].parent = 1;
    }
    assert_eq!(cut.find_child_entrance((14, 0), 0), None);
    assert!(
        matches!(cut.coarse_route(start, goal), Coarse::Nowhere),
        "no child entrance at the middle: no route"
    );
    assert!(cut.search_route(start, goal, Mover::default()).is_none());
}

/// When a long route is replanned, the pathfinder shall drop its last two nodes and append, start first, the route from
/// the new tail to the goal's cell within the second-level route, as a narrow mover. [ReplanLongRoute 0x00A4DDA0:
/// 0x00A4DE5F-0x00A4E041; OverrideEntrancePlace 0x00A4DF7A, 0x00A4DFB5; 0x00A45E40]
#[test]
fn a_replan_drops_two_nodes_and_appends_the_rest_from_the_new_tail() {
    struct Replan {
        name: &'static str,
        supers: Vec<(u32, u8)>,
        nodes: Vec<(u32, u8)>,
        goal: (i32, i32),
        answered: bool,
        after: Vec<(u32, u8)>,
    }
    let all: Vec<(u32, u8)> = (0..4).map(|k| (k, 0)).collect();
    #[rustfmt::skip]
    let rows = [
        Replan { name: "a goal with no region: 8, nothing dropped", supers: all.clone(), nodes: upper(0..=3), goal: (1, 40), answered: false, after: upper(0..=3) },
        Replan { name: "a goal off the grid: the region test first", supers: all.clone(), nodes: upper(0..=3), goal: (-1, 2), answered: false, after: upper(0..=3) },
        Replan { name: "two lower nodes dropped, the upper chain appended", supers: all.clone(), nodes: vec![(0, 0), (1, 0), (9, 0), (10, 0)], goal: (1, 30), answered: true, after: upper(0..=7) },
        Replan { name: "a goal outside the corridor: 4 with nothing appended", supers: all.clone(), nodes: upper(0..=5), goal: (1, 1), answered: true, after: upper(0..=3) },
        Replan { name: "the corridor the whole route: the goal's node appended", supers: all.clone(), nodes: upper(0..=3), goal: (1, 1), answered: true, after: vec![(0, 0), (1, 0), (0, 0)] },
        Replan { name: "a tail parent off the route: the whole route the corridor", supers: (1..4).map(|k| (k, 0)).collect(), nodes: vec![(0, 0), (1, 0), (9, 0), (10, 0)], goal: (1, 30), answered: true, after: upper(0..=7) },
    ];
    let g = strip(4);
    for row in rows {
        let mut nodes = row.nodes;
        assert_eq!(
            g.replan(&mut nodes, &row.supers, row.goal, Mover::default()),
            row.answered,
            "{}",
            row.name
        );
        assert_eq!(nodes, row.after, "{}", row.name);
    }
    // As a narrow mover whatever the width: the lower chain, where Setup's wide search takes the upper.
    let mut g = strip(4);
    for c in 1..7 {
        g.set_kind(1, 4 * c + 2, 0);
    }
    for c in 2..7 {
        g.set_kind(6, 4 * c + 2, WALL);
    }
    let (wide, narrow) = (wide_mover(&g), narrow_mover(&g));
    let supers: Vec<(u32, u8)> = (0..4).flat_map(|k| [(k, 1), (k, 0)]).collect();
    let lower: Vec<(u32, u8)> = (8..=15).map(|b| (b, 0)).collect();
    for m in [narrow, wide] {
        let mut nodes = vec![(8, 0), (9, 0), (2, 0), (3, 0)];
        assert!(g.replan(&mut nodes, &supers, (5, 30), m));
        assert_eq!(nodes, lower, "{m:?}");
    }
    let mask = WalkGrid::set_route_mask(&supers);
    let to_cell = g.override_entrance_place(15, (5, 30)).expect("a place");
    let from_cell = g.node_cell((9, 0));
    let setup = g
        .first_level_route((9, 0), (15, 0), from_cell, to_cell, Some(&mask), wide, true)
        .expect("a route");
    assert!(
        setup.contains(&(0, 0)),
        "Setup's wide search: the upper chain {setup:?}"
    );
    // The step onto the goal measured to the goal's cell: top goal by the top entrance, bottom by the bottom.
    let mut g = make(vec![0u8; 24 * 8], 24);
    g.rows = 8;
    g.heights = Arc::new(vec![0; 24 * 8]);
    let entrance = |row: i32, column: i32, edges: Vec<(u32, u8)>| Entrance {
        column,
        row,
        edges,
        parent: crate::ai::pathfinding::map_abstraction::NO_PARENT_ENTRANCE,
    };
    g.levels = Arc::new(vec![GridLevel {
        block_cells: 8,
        columns: 3,
        rows: 1,
        blocks: vec![
            vec![entrance(4, 4, vec![(1, 0), (1, 1)])],
            vec![entrance(0, 12, vec![(2, 0)]), entrance(7, 12, vec![(2, 0)])],
            vec![entrance(0, 20, Vec::new())],
        ],
    }]);
    for (goal, through) in [((0, 20), (1, 0)), ((7, 20), (1, 1))] {
        let mut nodes = vec![(0, 0), (1, 0), (1, 1)];
        assert!(g.replan(&mut nodes, &[], goal, Mover::default()));
        assert_eq!(nodes, vec![(0, 0), through, (2, 0)], "goal {goal:?}");
    }
}

/// If a coarse or cell A* runs out of its time limit, then the pathfinder shall answer no route for a level and a leg
/// short at its kept node; with no limit both reach the goal. [AbstractSearch::Search 0x00A53440: 0x00A53451,
/// 0x00A535C5-0x00A535D0; RequestPath 0x0073EA80]
#[test]
fn a_search_out_of_time_gives_up() {
    let spent = Mover {
        budget: Some(-1.0),
        ..Mover::default()
    };
    let g = row_of_blocks();
    assert!(
        g.search_route((2, 1), (2, 23), spent).is_none(),
        "the coarse level: no route"
    );
    assert!(
        g.search_route((2, 1), (2, 23), Mover::default())
            .is_some_and(|f| f.complete)
    );
    let flat = make(vec![0u8; 625], 25);
    let short = flat.search_route((2, 1), (2, 23), spent).expect("a search");
    assert!(
        !short.complete && short.barred.is_none(),
        "the one fine leg falls short"
    );
    assert!(
        flat.search_route((2, 1), (2, 23), Mover::default())
            .is_some_and(|f| f.complete)
    );
}

/// When a coarse A* looks at a node's neighbours, the pathfinder shall stop with no route after the first look past the
/// time limit, a closed neighbour's look counted; a NaN limit never stops it. [AbstractSearch::Search 0x00A53440:
/// 0x00A53451, 0x00A535C5-0x00A535D0]
#[test]
fn a_coarse_search_stops_at_the_first_look_past_its_limit() {
    use std::sync::atomic::{AtomicU64, Ordering};
    struct Limit {
        name: &'static str,
        budget: Option<f32>,
        reaches: bool,
    }
    // The clock reads one second later at each look: S's neighbour A at 1 s, A's S (closed) at 2 s, G at 3 s.
    #[rustfmt::skip]
    let rows = [
        Limit { name: "no limit", budget: None, reaches: true },
        Limit { name: "3 s is not under 3 s elapsed", budget: Some(3.0), reaches: true },
        Limit { name: "out at G's look", budget: Some(2.0), reaches: false },
        Limit { name: "out at the closed S's look", budget: Some(1.0), reaches: false },
        Limit { name: "out at the first look", budget: Some(0.5), reaches: false },
        Limit { name: "a NaN limit", budget: Some(f32::NAN), reaches: true },
    ];
    let (s, a, g) = ((0, 0), (1, 0), (2, 0));
    for row in rows {
        let ticks = Arc::new(AtomicU64::new(0));
        let clock = Clock::new(move || ticks.fetch_add(1, Ordering::SeqCst) as f64);
        let route = coarse_astar(
            s,
            g,
            |n| if n == s { vec![a] } else { vec![s, g] },
            |_, _| 1.0,
            |_| 0.0,
            row.budget,
            &clock,
        );
        assert_eq!(route, row.reaches.then(|| vec![s, a, g]), "{}", row.name);
    }
}

/// When a coarse route is searched, the pathfinder shall pop the node of least f = g + 1.2 × estimate (the float 1.2
/// widened, f stored as a float), its g its parent's plus the step. [internal; PushOpenNode 0x00A53340: 0x00A53372,
/// 0x00A53394, 0x00A5339F; HeapPush 0x00A53200]
#[test]
fn a_coarse_route_is_the_weighted_a_stars() {
    assert_eq!(ESTIMATE_WEIGHT, f64::from(1.2f32));
    assert_ne!(ESTIMATE_WEIGHT, 1.2, "the float 1.2 widened, not the double");
    let (s, a, b, g) = ((0, 0), (1, 0), (2, 0), (3, 0));
    // Through A 11, through B 11.5: unweighted A would go first; at 1.2 B does, and G comes out through it.
    let weighed = astar(
        (s, g),
        |n| if n == s { vec![a, b] } else { vec![g] },
        |x, y| match (x, y) {
            (x, y) if x == s && y == a => 1.0,
            (x, y) if x == s && y == b => 6.5,
            (x, _) if x == a => 10.0,
            _ => 5.0,
        },
        |n| match n {
            n if n == a => 10.0,
            n if n == b => 5.0,
            _ => 0.0,
        },
    );
    assert_eq!(
        weighed,
        Some(vec![s, b, g]),
        "the weighted estimate can miss the cheapest route"
    );
    let summed = astar(
        (s, g),
        |n| match n {
            n if n == s => vec![a, g],
            n if n == a => vec![b],
            _ => vec![g],
        },
        |x, y| if x == s && y == g { 2.5 } else { 1.0 },
        |_| 0.0,
    );
    assert_eq!(summed, Some(vec![s, g]), "S, A, B, G costs 3: the direct 2.5");
    let widened = astar(
        (s, g),
        |n| if n == s { vec![a, b] } else { vec![g] },
        |x, y| match (x, y) {
            (x, y) if x == s && y == b => 60000.0 + 1.0 / 256.0,
            (x, _) if x == a => 1.0,
            _ => 0.0,
        },
        |n| if n == a { 50000.0 } else { 0.0 },
    );
    assert_eq!(
        widened,
        Some(vec![s, b, g]),
        "A's f 60000.00390625 as a float ties B's: the larger g, B's"
    );
    let tied = astar(
        (s, g),
        |n| if n == s { vec![a, b] } else { vec![g] },
        |x, y| if x == s && y == b { 12.0 } else { 0.0 },
        |n| if n == a { 10.0 } else { 0.0 },
    );
    assert_eq!(tied, Some(vec![s, b, g]), "equal f: the larger g first");
}

/// When a coarse A* reaches a node again, the pathfinder shall make the current node its parent only for a strictly
/// lower g of an open node, and never reopen a closed one. [internal; RelaxOpenNode 0x00A533C0: 0x00A53408, 0x00A5341C;
/// PushOpenNode 0x00A533A4; AbstractSearch::Search 0x00A53440: 0x00A534FA, 0x00A535E9-0x00A53621]
#[test]
fn a_coarse_nodes_parent_changes_only_for_a_lower_g_of_an_open_node() {
    let (s, a, b, g) = ((0, 0), (1, 0), (2, 0), (3, 0));
    let pushed_then_relaxed = astar(
        (s, g),
        |n| if n == s { vec![g, a] } else { vec![g] },
        |x, y| if x == s && y == g { 5.0 } else { 1.0 },
        |_| 0.0,
    );
    assert_eq!(
        pushed_then_relaxed,
        Some(vec![s, a, g]),
        "G pushed from S at 5, reached through A at 2"
    );
    let relaxed = astar(
        (s, g),
        |n| match n {
            n if n == s => vec![b, a],
            n if n == a => vec![b],
            n if n == b => vec![g],
            _ => vec![],
        },
        |x, y| if x == s && y == b { 10.0 } else { 1.0 },
        |_| 0.0,
    );
    assert_eq!(
        relaxed,
        Some(vec![s, a, b, g]),
        "B relaxed through A: G runs back through A"
    );
    let closed = astar(
        (s, g),
        |n| match n {
            n if n == s => vec![a, b],
            n if n == a => vec![g],
            n if n == b => vec![a],
            _ => vec![],
        },
        |x, y| match (x, y) {
            (x, y) if x == s && y == a => 1.0,
            (x, _) if x == a => 100.0,
            _ => 0.0,
        },
        |n| if n == b { 10.0 } else { 0.0 },
    );
    assert_eq!(closed, Some(vec![s, a, g]), "A closed is not reopened by B's way to it");
    let not_lower = astar(
        (s, g),
        |n| match n {
            n if n == s => vec![b, a],
            n if n == a => vec![b],
            n if n == b => vec![g],
            _ => vec![],
        },
        |x, y| if x == a && y == b { 5.0 } else { 1.0 },
        |n| if n == b { 10.0 } else { 0.0 },
    );
    assert_eq!(
        not_lower,
        Some(vec![s, b, g]),
        "B reached at 6 from A, not lower: its parent kept"
    );
    let asked = std::cell::Cell::new(0);
    let own = astar(
        ((4, 1), (4, 1)),
        |_| {
            asked.set(asked.get() + 1);
            vec![(5, 0)]
        },
        |_, _| 1.0,
        |_| 0.0,
    );
    assert_eq!(
        (own, asked.get()),
        (Some(vec![(4, 1)]), 0),
        "a start that is the goal: its own route, no neighbour asked"
    );
    assert_eq!(
        astar((s, g), |n| if n == s { vec![a] } else { vec![s] }, |_, _| 1.0, |_| 0.0),
        None,
        "an empty open list"
    );
}
