//! The pathfinding area's contract, asked at its boundary: what a mover, a script or the walker can observe of the walk
//! grid's answers. One test (or one table of named cases) a property; each says whether it is exact (an integer answer, a
//! threshold, an order) or holds to a tolerance (a continuous value), and names the exe functions it stands for.
//!
//! The script commands' property (`IsLocationSafe` and `GetSafeLocation`, 0x0065AF40 and 0x0065B0D0: the mover of stamp
//! radius 0.5 with no creature check, 20.0 m reachable, and the location given back unchanged on a find, snapped on a
//! stop, at the origin on nothing) is asked where the commands are, in `scripting/commands/world/locations.rs`
//! (`get_safe_location_0x0065b0d0_*`).

use crate::ai::movement::path_search::Mover;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::ai::pathfinding::placement::SafeLocationAsk;
use crate::ai::pathfinding::placement::Scene;
use crate::ai::pathfinding::request_path::Answer;
use crate::ai::pathfinding::request_path::PathSearch;
use crate::ai::pathfinding::tests_support::make;
use crate::ai::pathfinding::tests_support::one_cell_patch;
use crate::ai::pathfinding::tests_support::request_once;
use crate::ai::pathfinding::tests_support::row_of_blocks;
use crate::ai::pathfinding::tests_support::set_height;
use crate::ai::pathfinding::tests_support::stepped_grid;
use crate::ai::pathfinding::tests_support::strip;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::world::placement::SafeProbe;
use crate::world::placement::SafeSearch;

/// A door's cell kind (a shut door's patch), which bars a leg and blocks an end.
const DOOR: u8 = 7;
/// A wall's cell kind: no step onto it.
const WALL: u8 = 8;
/// The cell kind off the walkable ground: no step out of it either.
const OUTSIDE: u8 = 9;
/// An ordinary creature's stamp kind.
const STANDING: u8 = 6;
/// A ghost's stamp kind.
const GHOST: u8 = 5;
/// The kind a lifted patch leaves.
const OPENED: u8 = 1;

/// The ring counter's lowest bit in a cell's byte (bits 6 and 7).
const RING_ONE: u8 = 0x40;

/// A 10 by 10 open grid of half-metre cells, flat.
fn open() -> WalkGrid {
    make(vec![0u8; 100], 10)
}

fn centre(g: &WalkGrid, row: i32, column: i32) -> Vec2 {
    g.centre(row, column).xy()
}

/// A physics scene of the tests: flat ground at `ground`, a sphere that touches a shape or not, every line clear but the
/// walk line where `walks` is false; the footprint's ray meets the probe's creatures alone.
struct Ground {
    ground: f32,
    sphere_clear: bool,
    walks: bool,
}

impl Ground {
    fn flat(ground: f32) -> Self {
        Self {
            ground,
            sphere_clear: true,
            walks: true,
        }
    }
}

impl Scene for Ground {
    fn ground_height(&self, _: Vec3) -> f32 {
        self.ground
    }
    fn segment_clear_except_creatures(&self, _: Vec3, _: Vec3) -> bool {
        true
    }
    fn walk_line(&self, _: Vec3, _: Vec3, _: f32, _: f32) -> bool {
        self.walks
    }
    fn location_ray_clear(&self, probe: &SafeProbe, at: Vec3) -> bool {
        probe.creatures_clear(at.xy())
    }
    fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
        self.sphere_clear
    }
}

/// Property 1 (exact; `World::CircleClear` 0x00A46FC0 through `MovementPath::IsFree` 0x00A62A90): an end is free unless a
/// cell of kind 7 or more has its middle within half the stamp radius of it (inclusive) or under one cell from it; the
/// creature stamps and both counters never make an end not free; with no grid nothing is free.
#[test]
fn an_end_is_free_unless_a_door_or_wall_is_within_half_the_stamp_radius_or_one_cell() {
    struct Case {
        name: &'static str,
        cells: &'static [((i32, i32), u8)],
        offset: Vec2,
        stamp_radius: f32,
        free: bool,
    }
    let cases = [
        Case {
            name: "a door exactly half the stamp radius away blocks",
            cells: &[((5, 7), DOOR)],
            offset: Vec2::ZERO,
            stamp_radius: 2.0,
            free: false,
        },
        Case {
            name: "a wall farther than half the radius and a cell is no matter",
            cells: &[((5, 8), WALL)],
            offset: Vec2::ZERO,
            stamp_radius: 2.0,
            free: true,
        },
        Case {
            name: "a wall under one cell away blocks a small mover",
            cells: &[((5, 6), WALL)],
            offset: Vec2::new(0.2, 0.0),
            stamp_radius: 0.2,
            free: false,
        },
        Case {
            name: "creatures' stamps never block an end",
            cells: &[((5, 5), STANDING), ((5, 6), GHOST)],
            offset: Vec2::new(0.2, 0.0),
            stamp_radius: 0.2,
            free: true,
        },
    ];
    for case in cases {
        let mut g = open();
        for &((r, c), kind) in case.cells {
            g.set_kind(r, c, kind);
        }
        let at = centre(&g, 5, 5) + case.offset;
        assert_eq!(g.is_free(at, case.stamp_radius), case.free, "{}", case.name);
    }
    let mut counted = open();
    counted.add_counter(5, 6);
    counted.bytes[56] |= RING_ONE;
    counted.bytes[55] |= RING_ONE;
    assert!(
        counted.is_free(centre(&counted, 5, 5) + Vec2::new(0.2, 0.0), 0.2),
        "the placeable and ring counters never block an end"
    );
    assert!(!make(Vec::new(), 0).is_free(Vec2::ZERO, 0.5), "no grid, nothing free");
}

/// Property 2 (exact; `Pathfinder::CanWalkStraight` 0x00A4BB80, wideness from `RequestPath` 0x0073EA80 and `StepPath`
/// 0x00A467A0): the straight walk passes only where no sample's cell has a placeable counter, is a door or a wall, or is
/// the mover's own stamp kind; for a wide mover where no cell round a sample is; where no step between samples' cells is
/// over 0.5 m; and where the blocked neighbours along the line do not all lie to one side.
#[test]
fn the_straight_walk_passes_only_clear_level_lines_both_sides_walled_or_neither() {
    let line = |g: &WalkGrid| (centre(g, 5, 1), centre(g, 5, 8));
    let walks = |g: &WalkGrid, m: Mover| {
        let (a, b) = line(g);
        g.direct(a, b, m)
    };
    let ordinary = Mover::default();
    let ghost = Mover {
        class: 1,
        ..Mover::default()
    };
    struct Case {
        name: &'static str,
        cells: &'static [((i32, i32), u8)],
        mover: Mover,
        passes: bool,
    }
    let cases = [
        Case {
            name: "open ground",
            cells: &[],
            mover: ordinary,
            passes: true,
        },
        Case {
            name: "a door on the line",
            cells: &[((5, 4), DOOR)],
            mover: ordinary,
            passes: false,
        },
        Case {
            name: "a standing creature's stamp stops an ordinary mover",
            cells: &[((5, 4), STANDING)],
            mover: ordinary,
            passes: false,
        },
        Case {
            name: "a standing creature's stamp lets a ghost by",
            cells: &[((5, 4), STANDING)],
            mover: ghost,
            passes: true,
        },
        Case {
            name: "a ghost's stamp stops a ghost",
            cells: &[((5, 4), GHOST)],
            mover: ghost,
            passes: false,
        },
        Case {
            name: "walls along one side refuse the line",
            cells: &[((4, 3), WALL), ((4, 4), WALL), ((4, 5), WALL), ((4, 6), WALL)],
            mover: ordinary,
            passes: false,
        },
        Case {
            name: "walls along both sides let a narrow mover through",
            cells: &[((4, 4), WALL), ((6, 4), WALL), ((4, 5), WALL), ((6, 5), WALL)],
            mover: ordinary,
            passes: true,
        },
    ];
    for case in cases {
        let mut g = open();
        for &((r, c), kind) in case.cells {
            g.set_kind(r, c, kind);
        }
        assert_eq!(walks(&g, case.mover), case.passes, "{}", case.name);
    }

    let mut counted = open();
    counted.add_counter(5, 4);
    assert!(!walks(&counted, ordinary), "a placeable counter under a sample");

    // Walls on both sides: a mover whose personal space is over the cell is wide to RequestPath's straight walk, and one
    // whose stamp radius (0.6 of it) is not is narrow to a search slice's.
    let mut corridor = open();
    for c in 3..=6 {
        corridor.set_kind(4, c, WALL);
        corridor.set_kind(6, c, WALL);
    }
    let between = Mover {
        size: 1.2 * corridor.cell,
        ..Mover::default()
    };
    let (a, b) = line(&corridor);
    assert!(!corridor.direct(a, b, between), "wide by personal space");
    assert!(
        corridor.direct_in_search(a.extend(0.0), b.extend(0.0), between),
        "narrow by stamp radius"
    );

    let mut stepped = stepped_grid();
    let half_metre: i16 = 8;
    for c in 5..10 {
        set_height(&mut stepped, (5, c), half_metre);
    }
    assert!(walks(&stepped, ordinary), "a step of 0.5 m is walked");
    for c in 5..10 {
        set_height(&mut stepped, (5, c), half_metre + 1);
    }
    assert!(!walks(&stepped, ordinary), "a step over 0.5 m is not");
}

/// What a walk's successive RequestPath calls answer until it is done or 200 calls have gone: 4 as `S`, a path still
/// growing as `P`, a done path as `D`, no path as `N`, a barred one as `B`.
fn answers(g: &WalkGrid, from: Vec2, to: Vec2, scene: Option<&dyn Scene>) -> String {
    let mut search: Option<PathSearch> = None;
    let mut out = String::new();
    for _ in 0..200 {
        let letter = match request_once(g, &mut search, from, to, scene).answer {
            Answer::Searching => 'S',
            Answer::Path { done: false, .. } => 'P',
            Answer::Path { done: true, .. } => 'D',
            Answer::NoPath => 'N',
            Answer::Barred(_) => 'B',
            Answer::Found => break,
        };
        out.push(letter);
        if letter != 'S' && letter != 'P' {
            break;
        }
    }
    out
}

/// Property 3 (exact; `Pathfinder::Step` 0x00A4E1B0, `Setup` 0x00A4D8E0, `RunLeg` 0x00A4D1F0): a search not joined by a
/// straight walk answers 4 once on one level or twice on two levels with different parents, then the path grows (3) until
/// it is done (1); ends in one first-level node answer a path on the first call; an end with no region and no physics line
/// is no path.
#[test]
fn a_search_answers_its_planning_calls_then_its_growing_path_then_done() {
    let mut one_level = row_of_blocks();
    one_level.set_kind(2, 9, WALL);
    let (from, to) = (centre(&one_level, 2, 2), centre(&one_level, 2, 22));
    let seen = answers(&one_level, from, to, None);
    assert!(seen.starts_with("SP") && seen.ends_with('D'), "one level: {seen}");

    let mut two_levels = strip(4);
    two_levels.set_kind(3, 10, WALL);
    let (from, to) = (centre(&two_levels, 3, 1), centre(&two_levels, 3, 30));
    let seen = answers(&two_levels, from, to, None);
    assert!(seen.starts_with("SSP") && seen.ends_with('D'), "two levels: {seen}");

    let mut one_node = row_of_blocks();
    for r in 0..=1 {
        one_node.set_kind(r, 2, WALL);
    }
    let (from, to) = (centre(&one_node, 1, 1), centre(&one_node, 1, 3));
    let seen = answers(&one_node, from, to, None);
    assert!(seen.starts_with('P') || seen == "D", "ends in one node: {seen}");

    let no_line = Ground {
        walks: false,
        ..Ground::flat(0.0)
    };
    let off = Vec2::new(100.0, 100.0);
    assert_eq!(
        answers(&one_level, centre(&one_level, 2, 2), off, Some(&no_line)),
        "N",
        "an end off the grid"
    );
}

/// Property 4 (exact; `MapSearchEnvironment::Cost` 0x00A45AA0, `GetSuccessors` 0x00A461A0, `Grid::CanStep` 0x00A455C0): a
/// step costs 1 and a diagonal 1.5; onto a cell other than the goal, + 7 for the mover's own stamp kind, + 3 for a ring
/// counter (an ordinary mover), + 8 for a door, + 1 for each diagonal neighbour that is a wall and + 1 once for one that is
/// a door, + 2 for a placeable counter; none with the penalties off; no step onto a wall or out of the outside.
#[test]
fn a_cell_step_costs_its_length_and_the_penalties_of_the_cell_it_lands_on() {
    let ordinary = Mover::default();
    let ghost = Mover {
        class: 1,
        ..Mover::default()
    };
    let far_goal = (9, 9);
    let to = (5, 5);
    struct Case {
        name: &'static str,
        cells: &'static [((i32, i32), u8)],
        mover: Mover,
        diagonal: bool,
        cost: f32,
    }
    let cases = [
        Case {
            name: "a step",
            cells: &[],
            mover: ordinary,
            diagonal: false,
            cost: 1.0,
        },
        Case {
            name: "a diagonal",
            cells: &[],
            mover: ordinary,
            diagonal: true,
            cost: 1.5,
        },
        Case {
            name: "onto a standing creature's stamp",
            cells: &[((5, 5), STANDING)],
            mover: ordinary,
            diagonal: false,
            cost: 8.0,
        },
        Case {
            name: "a ghost onto a ghost's stamp",
            cells: &[((5, 5), GHOST)],
            mover: ghost,
            diagonal: false,
            cost: 8.0,
        },
        Case {
            name: "a ghost onto a standing stamp",
            cells: &[((5, 5), STANDING)],
            mover: ghost,
            diagonal: false,
            cost: 1.0,
        },
        Case {
            name: "onto a door",
            cells: &[((5, 5), DOOR)],
            mover: ordinary,
            diagonal: false,
            cost: 9.0,
        },
        Case {
            name: "two walls and a door diagonal to it",
            cells: &[((4, 4), WALL), ((6, 6), OUTSIDE), ((4, 6), DOOR)],
            mover: ordinary,
            diagonal: false,
            cost: 4.0,
        },
    ];
    for case in cases {
        let mut g = open();
        for &((r, c), kind) in case.cells {
            g.set_kind(r, c, kind);
        }
        assert_eq!(
            g.step_cost(to, case.diagonal, case.mover, true, far_goal),
            case.cost,
            "{}",
            case.name
        );
    }
    let mut counted = open();
    counted.add_counter(to.0, to.1);
    counted.bytes[(to.0 * 10 + to.1) as usize] |= RING_ONE;
    assert_eq!(
        counted.step_cost(to, false, ordinary, true, far_goal),
        6.0,
        "ring + 3, placeable counter + 2"
    );
    assert_eq!(
        counted.step_cost(to, false, ghost, true, far_goal),
        3.0,
        "a ghost pays no ring"
    );
    assert_eq!(
        counted.step_cost(to, false, ordinary, false, far_goal),
        1.0,
        "penalties off"
    );
    assert_eq!(
        counted.step_cost(to, false, ordinary, true, to),
        1.0,
        "the goal's own cell"
    );

    let mut walled = open();
    walled.set_kind(5, 6, WALL);
    walled.set_kind(5, 4, OUTSIDE);
    assert!(!walled.can_step((5, 5), (5, 6)), "no step onto a wall");
    walled.set_kind(5, 5, OUTSIDE);
    assert!(!walled.can_step((5, 5), (6, 5)), "no step out of the outside");
}

/// Property 5 (exact; `FineSearch::Search` 0x00A555B0, `PushOpenNode` 0x00A552E0, `RunLeg` 0x00A4D1F0): a goal the cells
/// cannot reach ends the search done, its path stopping short of the goal by the cells toward the node nearest it, with no
/// point for the goal.
#[test]
fn a_walled_off_goal_ends_the_search_short_of_it() {
    let mut g = make(vec![0u8; 400], 20);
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

/// Property 6 (exact; `FineSearch::BuildPath` 0x00A54EF0, `MapSearchEnvironment::IsDoorCell` 0x00A45570, `RunLeg`
/// 0x00A4D1F0): a leg whose cells cross a shut door's answers 6 with the door cell's middle, and the search is no longer
/// under way: the next call starts again from the straight walk, which passes once the door is open.
#[test]
fn a_shut_door_on_a_leg_bars_the_walk_at_its_cell_and_the_next_call_starts_again() {
    let mut g = open();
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

/// Property 7 (to a tolerance for the points' places; `Collapse` 0x00A4C2A0, `SmoothWindow` 0x00A4CE40, `CornerPass`
/// 0x00A4D110, `RunLeg` 0x00A4D1F0): a finished path starts at the exact start and ends at the exact goal it reached, and
/// the goal's own cell is never a waypoint. The thinning's own rules are asked where the passes are
/// (`movement/walksmooth.rs`).
#[test]
fn a_finished_path_runs_from_the_exact_start_to_the_exact_goal() {
    let mut g = make(vec![0u8; 400], 20);
    for r in 3..20 {
        g.set_kind(r, 10, WALL);
    }
    let (from, to) = (
        centre(&g, 15, 5) + Vec2::new(0.1, 0.05),
        centre(&g, 15, 15) - Vec2::new(0.07, 0.1),
    );
    let found = g.find_route(from, to, Mover::default()).expect("a way round the wall");
    let points: Vec<Vec2> = found.points.iter().map(|p| p.xy()).collect();
    assert!(points[0].distance(from) < 1e-4, "the exact start");
    assert!(points[points.len() - 1].distance(to) < 1e-4, "the exact goal");
    let goal_cell = centre(&g, 15, 15);
    assert!(!points.contains(&goal_cell), "the goal's own cell is no waypoint");
}

/// Property 8 (exact; `World::StampPatch` 0x00A46CC0, `StampPlaceablePatch` 0x00A46E60, `CCAreaOfEffectObject::SetLocation`
/// 0x007E60D0): a placeable's patch puts its kinds on the cells under it of a kind below 8, and taken off leaves its doors'
/// and walls' cells kind 1; the end test, the straight walk and the cell search see it at once. A detected trap's patch and a
/// placed area effect count on their cells: no straight walk crosses them and a step onto them pays 2.
#[test]
fn a_placeable_patch_changes_the_cells_under_it_at_once_and_counters_bar_straight_walks() {
    let mut g = open();
    let door = crate::ai::pathfinding::placeable_patch::WalkPatch {
        cells: vec![DOOR],
        ..one_cell_patch()
    };
    let at = centre(&g, 5, 4) - Vec2::new(0.25, 0.25);
    let facing = Vec2::new(0.0, 1.0);
    let (a, b) = (centre(&g, 5, 1), centre(&g, 5, 8));
    g.stamp(1, &door, at, facing);
    let (r, c) = g.point_cell(at + Vec2::new(0.25, 0.25));
    assert_eq!(g.kind(r, c), DOOR, "the patch's kind on the cell");
    assert!(!g.is_free(centre(&g, r, c), 0.5), "the end test sees it");
    assert!(!g.direct(a, b, Mover::default()), "the straight walk sees it");
    g.unstamp(1, &door, at, facing);
    assert_eq!(g.kind(r, c), OPENED, "taken off: kind 1");
    let mut onto_wall = open();
    onto_wall.set_kind(r, c, OUTSIDE);
    onto_wall.stamp(1, &door, at, facing);
    assert_eq!(onto_wall.kind(r, c), OUTSIDE, "no patch kind on the outside");

    let mut trap = open();
    trap.count_patch(&one_cell_patch(), at, facing);
    assert_eq!(trap.placeable_count(r, c), 1);
    assert!(
        !trap.direct(a, b, Mover::default()),
        "no straight walk over a detected trap"
    );
    assert_eq!(trap.step_cost((r, c), false, Mover::default(), true, (9, 9)), 3.0);

    let mut effect = open();
    let place = g.centre(5, 5);
    effect.mark_area_of_effect(3, place, 0.1, |p| p.xy().distance(place.xy()) < 0.1);
    assert_eq!(effect.placeable_count(5, 5), 1, "the area effect's own cell counted");
    assert!(
        !effect.direct(a, b, Mover::default()),
        "no straight walk over an area effect"
    );
}

/// Property 8, before the call returns (exact; `ForScript_SetPlaceableState` 0x0074F9D0 and `ForScript_SetTrapDetected`
/// 0x0074FBD0 over `CCPlaceable::ApplyWalkPatch` 0x0074DBA0 and `StampTrapPatch` 0x0074E5E0): the grid is the world's, so the
/// straight walk asked right after a script opens a door passes the doorway, and right after it shuts the door or marks a
/// trap there it does not; no frame passes between the call and the question.
#[test]
fn a_door_a_script_opens_is_open_to_the_next_question_in_the_same_step() {
    use crate::world::objects::walk_patch::test_types::{OneType, area_with_grid};
    let mut world = crate::world::World::default();
    let shut = crate::ai::pathfinding::placeable_patch::WalkPatch {
        cells: vec![DOOR],
        ..one_cell_patch()
    };
    let types = OneType {
        patches: vec![shut, one_cell_patch()],
        door: true,
        removed_when_dead: false,
    };
    let area = area_with_grid(&mut world, open(), types);
    let g = world.walk_grid(area).unwrap();
    let at = centre(g, 5, 4) - Vec2::new(0.25, 0.25);
    let (a, b) = (centre(g, 5, 1), centre(g, 5, 8));
    let door = world.add(
        crate::world::state::object::ObjectType::Placeable,
        "door",
        "door",
        crate::scripting::value::OBJECT_INVALID,
        at.extend(0.0),
    );
    let o = world.get_mut(door).unwrap();
    o.appearance = 1;
    if let Some(h) = o.placeable.as_mut() {
        h.durability.health = 1;
    }
    world.add_object(door, area, crate::world::area_objects::Entry::Arrival);
    let walks = |w: &crate::world::World| w.walk_grid(area).unwrap().direct(a, b, Mover::default());
    assert!(!walks(&world), "shut as it is put down");
    let mut f = crate::scripting::delivery::functions(&mut world);
    f.set_placeable_state(door, 1);
    assert!(walks(f.game.world), "opened: open before the call returns");
    f.set_trap_detected(door, 1);
    assert!(!walks(f.game.world), "a detected trap there: no straight walk");
    f.set_trap_detected(door, 0);
    f.set_placeable_state(door, 0);
    assert!(!walks(f.game.world), "shut again");
}

/// Property 9 (exact for which point, to a tolerance for heights; `CCArea::GetSafeLocation` 0x0073E370, `IsLocationSafe`
/// 0x0073DE70): a safe point is its own answer (on the ground when snapped, at its z when not); a blocked one gets the first
/// safe point of the square rings in half-cell steps, bottom and top sides first by rising x, on the ground; a sphere that
/// touches a shape under the reachable flag stops the search at the point; nothing safe within reach is answer 0 with
/// nothing written.
#[test]
fn a_safe_location_is_the_point_or_the_first_safe_ring_point_on_the_ground() {
    let probe = SafeProbe {
        half: 0.5,
        ..SafeProbe::default()
    };
    let ask = |max_radius: f32, reachable: bool, snap: bool| SafeLocationAsk {
        min_radius: 0.0,
        max_radius,
        stamp_radius: 0.5,
        reachable,
        snap,
    };
    let ground = Ground::flat(3.0);
    let mut g = make(vec![0u8; 400], 20);
    let at = centre(&g, 10, 10);
    let given = at.extend(7.0);
    assert_eq!(
        g.get_safe_location_in(&ground, given, ask(20.0, false, true), &probe),
        SafeSearch::Found(at.extend(3.0)),
        "a safe point, snapped"
    );
    assert_eq!(
        g.get_safe_location_in(&ground, given, ask(20.0, false, false), &probe),
        SafeSearch::Found(given),
        "a safe point keeps its z unsnapped"
    );
    g.set_kind(10, 10, WALL);
    assert_eq!(
        g.get_safe_location_in(&ground, given, ask(20.0, false, true), &probe),
        SafeSearch::Found((at + Vec2::new(-0.5, -0.5)).extend(3.0)),
        "the second ring's first corner, the first safe point"
    );
    let touching = Ground {
        sphere_clear: false,
        ..Ground::flat(3.0)
    };
    assert_eq!(
        g.get_safe_location_in(&touching, given, ask(20.0, true, true), &probe),
        SafeSearch::Stopped(at.extend(3.0)),
        "a sphere in a shape stops the search"
    );
    assert_eq!(
        g.get_safe_location_in(&ground, given, ask(0.25, false, true), &probe),
        SafeSearch::Nothing,
        "nothing safe within reach"
    );
    assert_eq!(
        g.get_safe_location_in(&ground, given, ask(20.0, true, true), &probe),
        SafeSearch::Found((at + Vec2::new(-0.5, -0.5)).extend(3.0)),
        "a clear sphere under the reachable flag: the rings, every candidate reached"
    );
    g.cell = 0.0;
    let beyond_the_point = SafeLocationAsk {
        min_radius: 0.5,
        ..ask(20.0, false, true)
    };
    assert_eq!(
        g.get_safe_location_in(&ground, given, beyond_the_point, &probe),
        SafeSearch::Stopped(at.extend(3.0)),
        "a grid of no cell size stops at the point"
    );
}
