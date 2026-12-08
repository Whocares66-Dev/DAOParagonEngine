//! The movement-and-pathfinding area's one helper file: the set-ups, the calls and the reads its requirements share, a
//! section a subject: the walk grid's (a grid made as the host hands one over, its movers, one request), the mover's (a
//! controller on a path, one update of it), and the walks' (a creature in an area, one call into the game). Both trees
//! of requirements (`ai/pathfinding/contract_tests`, `ai/movement/contract_tests`) reach the game through it and read
//! it through it; a requirement's file adds nothing of its own here but through the area's keeper.
//!
//! One vocabulary: a grid is made by [`make`] (or a named grid built on it), a mover is [`narrow_mover`],
//! [`wide_mover`] or [`class`]; a walk's request is [`request_once`], or a [`PathAsk`] where it is asked more than the
//! grid, the ends and a scene; a controller's update is [`step_undrawn`] (a creature not drawn) or [`step_frame`] (the
//! frame's step); a rule is called on the game [`on_game`] gives.

// The walk grid's: a grid, its cells, its levels, its movers, one request.

pub(crate) use crate::ai::in_way::{Blocked, Verdict};
pub(crate) use crate::ai::movement::Motion;
pub(crate) use crate::ai::movement::frame_step::Frame;
pub(crate) use crate::ai::movement::frame_step::Stepped;
pub(crate) use crate::ai::movement::movement_controller::MovementController;
pub(crate) use crate::ai::movement::path_search::Mover;
pub(crate) use crate::ai::movement::path_search::UseRing;
pub(crate) use crate::ai::movement::undrawn_step::UndrawnFrame;
pub(crate) use crate::ai::pathfinding::grid::Grid;
pub(crate) use crate::ai::pathfinding::grid::WalkGrid;
pub(crate) use crate::ai::pathfinding::map_abstraction::Entrance;
pub(crate) use crate::ai::pathfinding::map_abstraction::GridLevel;
pub(crate) use crate::ai::pathfinding::placeable_patch::WalkPatch;
pub(crate) use crate::ai::pathfinding::placement::Scene;
pub(crate) use crate::ai::pathfinding::request_path::Answer;
pub(crate) use crate::ai::pathfinding::request_path::PathSearch;
pub(crate) use crate::ai::pathfinding::request_path::Request;
pub(crate) use crate::math::Vec2;
pub(crate) use crate::math::Vec3;
pub(crate) use crate::random::Randoms;
pub(crate) use crate::scripting::commands::Functions;
pub(crate) use crate::world::World;
pub(crate) use crate::world::game::Data;
pub(crate) use crate::world::placement::SafeProbe;
pub(crate) use crate::world::placement::{Controller, Disc, Placed};
pub(crate) use crate::world::state::object::ObjectType;
pub(crate) use std::sync::Arc;

/// FanSearch (0x0073DF70) on open ground: every ray passes, so only the grid and the jitter choose. The engine always
/// casts its rays ([`WalkGrid::fan_search_with`]); this is the tests' fixture for the search alone.
pub(crate) fn fan_search(
    g: &WalkGrid,
    start: Vec2,
    dir: Vec2,
    reach: f32,
    m: Mover,
    rng: &mut Randoms,
) -> Option<Vec2> {
    g.fan_search_with(start, dir, reach, m, rng, &|_| true, &|_| true)
}

impl WalkGrid {
    /// For the smoothing's and the stamps' tests.
    pub(crate) fn test_grid(bytes: Vec<u8>, side: i32) -> Self {
        make(bytes, side)
    }
}

/// Fixture: the test grids' padding, half their 0.5 m cell.
pub(crate) const TEST_PADDING: f32 = 0.25;

/// A `side` square grid of half-metre cells holding `bytes`, a cell a byte row by row, flat, padded by
/// [`TEST_PADDING`], as the host hands one over ([`WalkGrid::new`]).
pub(crate) fn make(bytes: Vec<u8>, side: i32) -> WalkGrid {
    WalkGrid::new(Grid {
        columns: side,
        rows: side,
        cell_size: 0.5,
        padding: TEST_PADDING,
        cells: bytes,
        heights: vec![0; (side * side) as usize],
        ..Grid::default()
    })
}

/// An entrance at a cell (row, column) with its edges, under no second-level entrance.
pub(crate) fn entrance((row, column): (i32, i32), edges: Vec<(u32, u8)>) -> Entrance {
    Entrance {
        column,
        row,
        edges,
        parent: crate::ai::pathfinding::map_abstraction::NO_PARENT_ENTRANCE,
    }
}

/// A coarse level of `columns` by `rows` blocks of `block_cells` a side.
pub(crate) fn coarse_level(block_cells: i32, columns: i32, rows: i32, blocks: Vec<Vec<Entrance>>) -> GridLevel {
    GridLevel {
        block_cells,
        columns,
        rows,
        blocks,
    }
}

/// A grid of `rows` by `columns` whose cell i has stored height `heights[i]`, a stored unit being 0.0625 m (the
/// double `CellHeight` multiplies by, 0x00B4A148).
pub(crate) fn heighted(rows: i32, columns: i32, heights: Vec<i16>) -> WalkGrid {
    let mut g = grid_of(rows, columns, vec![0u8; (rows * columns) as usize]);
    g.heights = Arc::new(heights);
    g.height_unit = 0.0625;
    g
}

/// A grid as the host hands it over ([`WalkGrid::new`]): 2 rows by 3 columns of half-metre cells, its base point
/// (100, 10, 5), its padding an eighth of a metre, heights in sixteenths of a metre, for `CellPosition`'s tests.
pub(crate) fn placed(heights: Vec<i16>) -> WalkGrid {
    WalkGrid::new(Grid {
        columns: 3,
        rows: 2,
        cell_size: 0.5,
        base: Vec2::new(100.0, 10.0),
        base_z: 5.0,
        cells: vec![0; 6],
        heights,
        height_unit: 0.0625,
        padding: 0.125,
        ..Grid::default()
    })
}

/// [`placed`] with cell (row, column) at stored height (row * 3 + column + 1) * 16: r * 3 + c + 1 metres.
pub(crate) fn placed_counted() -> WalkGrid {
    placed((1..=6).map(|i| i * 16).collect())
}

/// A 10 by 10 grid of 0.5 m cells, all kind 0 but a wall of kind 7 across column 5 from row 2 up,
/// and one kind 7 cell a creature stands on at (2, 2).
pub(crate) fn grid() -> WalkGrid {
    let mut bytes = vec![0u8; 100];
    for row in 2..10 {
        bytes[row * 10 + 5] = 7;
    }
    bytes[2 * 10 + 2] = 7;
    make(bytes, 10)
}

/// Fixture: the side of an open grid, in cells.
pub(crate) const OPEN_SIDE: i32 = 40;
/// Fixture: the row the walkers stand in and the column the fan search starts from, the grid's middle.
pub(crate) const MIDDLE: i32 = OPEN_SIDE / 2;

/// Fixture: a cell kind that blocks (a wall's, 9).
pub(crate) const BLOCKED_KIND: u8 = 9;

/// Sets a cell's height in sixteenths of a metre.
pub(crate) fn set_height(g: &mut WalkGrid, (r, c): (i32, i32), sixteenths: i16) {
    let mut heights = g.heights.as_ref().clone();
    heights[(r * g.columns + c) as usize] = sixteenths;
    g.heights = Arc::new(heights);
}

/// A row of five 5-cell blocks over a 25 by 25 grid, each with one region whose entrance is the middle of its edge
/// toward the next (the coarse level of the engine's file in the small): a coarse route runs through the blocks'
/// entrances in order. Entrance cells are (row 2, column 7), (2, 12) and (2, 17) for the middle three; the end blocks'
/// are the start's and the goal's own cells.
pub(crate) fn row_of_blocks() -> WalkGrid {
    let mut g = open_of(25);
    let cells = [(2, 2), (2, 7), (2, 12), (2, 17), (2, 22)];
    let blocks: Vec<Vec<Entrance>> = (0..25u32)
        .map(|b| {
            let (row, column): (i32, i32) = if b < 5 {
                cells[b as usize]
            } else {
                (2 + 5 * (b as i32 / 5), 2 + 5 * (b as i32 % 5))
            };
            let edges = if b < 5 {
                [b.checked_sub(1), (b < 4).then_some(b + 1)]
                    .into_iter()
                    .flatten()
                    .map(|n| (n, 0u8))
                    .collect()
            } else {
                Vec::new()
            };
            vec![entrance((row, column), edges)]
        })
        .collect();
    g.levels = Arc::new(vec![coarse_level(5, 5, 5, blocks)]);
    g
}

/// A one-cell patch whose cell lands under the point `at` + (0.25, 0.25) of a 0.5 m grid.
pub(crate) fn one_cell_patch() -> WalkPatch {
    WalkPatch {
        columns: 1,
        rows: 1,
        cell: 0.5,
        base: Vec2::ZERO,
        padding: 0.25,
        cells: vec![1],
    }
}

/// Fixture: the placeable's place in the use-spot tests.
pub(crate) const PLACE: Vec2 = Vec2::new(5.0, 5.0);

/// Fixture: a user of PersonalSpace 0.5 and a placeable of no InteractRadius that is no door.
pub(crate) fn plain_ring() -> UseRing {
    UseRing {
        personal_space: 0.5,
        interact: 0.0,
        door: false,
        area_transition: false,
        retry: false,
        circle: crate::world::doors::no_patch_radius(0.5),
    }
}

/// The use spot of a placeable at [`PLACE`] for a user `dz` above it, no scene and an empty probe.
pub(crate) fn spot_of(
    g: &WalkGrid,
    patch: &WalkPatch,
    facing: Vec2,
    user: Vec2,
    dz: f32,
    ring: UseRing,
    sees: &dyn Fn(Vec2) -> bool,
) -> Option<Vec2> {
    g.melee_ring_spot(
        Some(patch),
        PLACE.extend(0.0),
        facing,
        user.extend(dz),
        ring,
        sees,
        None,
        &SafeProbe::default(),
    )
}

pub(crate) fn near(a: Option<Vec2>, b: Vec2) -> bool {
    a.is_some_and(|a| (a - b).length() < 1e-4)
}

/// Fixture: where a trap stands, over [`TRAP_CELL`] of the ten by ten grid of half-metre cells.
pub(crate) const TRAP_AT: Vec2 = Vec2::new(2.0, 2.0);
/// Fixture: the grid cell (row, column) a one-cell patch at [`TRAP_AT`] covers.
pub(crate) const TRAP_CELL: (i32, i32) = (4, 4);

/// Fixture: the test grid's row length.
pub(crate) const TRAP_GRID_COLUMNS: i32 = 10;

/// One RequestPath call of a walk no creature makes, the far-goal byte clear.
pub(crate) fn request_once(
    g: &WalkGrid,
    search: &mut Option<PathSearch>,
    from: Vec2,
    to: Vec2,
    scene: Option<&dyn Scene>,
) -> Request {
    PathAsk {
        scene,
        ..PathAsk::plain(from, to)
    }
    .on(g, search, &mut Randoms::default())
}

/// One RequestPath call's inputs past the grid, the search and the random stream, by name; [`PathAsk::plain`] gives a
/// walk no creature makes (a mover of no table row, follower 0, the far-goal byte clear, no scene, no probe).
pub(crate) struct PathAsk<'a> {
    pub(crate) from: Vec2,
    pub(crate) to: Vec2,
    pub(crate) mover: Mover,
    pub(crate) follower: Option<usize>,
    pub(crate) far: &'a dyn Fn(Vec2) -> bool,
    pub(crate) scene: Option<&'a dyn Scene>,
    pub(crate) probe: Option<&'a SafeProbe>,
}

impl<'a> PathAsk<'a> {
    pub(crate) fn plain(from: Vec2, to: Vec2) -> Self {
        Self {
            from,
            to,
            mover: Mover::default(),
            follower: Some(0),
            far: &never_far,
            scene: None,
            probe: None,
        }
    }

    /// The call, over `g` with `search` and `rng`.
    pub(crate) fn on(self, g: &WalkGrid, search: &mut Option<PathSearch>, rng: &mut Randoms) -> Request {
        g.request(
            search,
            self.from,
            self.to,
            self.mover,
            self.follower,
            self.far,
            self.scene,
            self.probe,
            rng,
        )
    }
}

// The mover's: a controller on a path, the frame it is updated with, one update.

/// The pace the mover's requirements walk a creature at, metres a second.
pub(crate) const PACE: f32 = 2.0;
/// One update of a frame at sixty a second, in the controller's whole milliseconds.
pub(crate) const FRAME_MS: i32 = 16;
/// The most updates a requirement waits for a walk or a turn to end.
pub(crate) const MOST_UPDATES: usize = 400;

/// No move target: the controller faces its way.
pub(crate) static NO_TARGET: fn(Vec3) -> Option<Vec3> = |_| None;

/// A controller given a path from its first point, about to walk to its second.
pub(crate) fn on_path(points: &[Vec3]) -> MovementController {
    MovementController {
        path: points.to_vec(),
        next: 1,
        ..MovementController::default()
    }
}

/// The frame of a creature that is not drawn, at `position`, of `ms` milliseconds, at [`PACE`], out of combat, with no
/// move target.
pub(crate) fn undrawn(position: Vec3, ms: i32) -> UndrawnFrame<'static> {
    UndrawnFrame {
        ms,
        position,
        pace: PACE,
        in_combat: false,
        aim: &NO_TARGET,
    }
}

/// One update of a creature that is not drawn (`MovementController::Update` 0x00A644E0, the byte +0x74 clear): where it
/// stands after, or `None` when the controller had no state to update.
pub(crate) fn step_undrawn(c: &mut MovementController, at: Vec3, ms: i32) -> Option<Vec3> {
    let mut f = undrawn(at, ms);
    c.update_undrawn(&mut f).then_some(f.position)
}

/// Updates of [`FRAME_MS`] from `at` until the controller is idle: where the creature ends.
pub(crate) fn walk_out(c: &mut MovementController, mut at: Vec3) -> Vec3 {
    for _ in 0..MOST_UPDATES {
        match step_undrawn(c, at, FRAME_MS) {
            Some(next) => at = next,
            None => return at,
        }
    }
    panic!("the controller never came to rest: {:?} at {at:?}", c.motion);
}

/// The frame's record for a creature at `position` facing `orientation`: flat ground, [`PACE`], out of combat, not
/// drawn, no move target.
pub(crate) fn frame(position: Vec3, orientation: Vec3, ms: i32) -> Frame<'static> {
    Frame {
        ms,
        position,
        orientation,
        ground_normal: Vec3::Z,
        pace: PACE,
        in_combat: false,
        drawn: false,
        aim: &NO_TARGET,
    }
}

/// One frame's step of the controller (`MovementController::Update` 0x00A644E0's step, no stop clip asked): the record
/// after it.
pub(crate) fn step_frame<'a>(c: &mut MovementController, mut f: Frame<'a>) -> (Frame<'a>, Option<Stepped>) {
    let stepped = c.step_frame(&mut f, None);
    (f, stepped)
}

// The walks': a creature in an area, a member of the party, one call into the game.

/// A creature at `at` in an area of its own, active.
pub(crate) fn in_area(w: &mut World, at: Vec3) -> u32 {
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, at);
    w.activity_mut(c).unwrap().active = true;
    c
}

/// Another creature at `at` in `c`'s area, active.
pub(crate) fn beside(w: &mut World, c: u32, at: Vec3) -> u32 {
    let area = w.place(c).unwrap().area;
    let o = w.add(ObjectType::Creature, "o", "o", area, at);
    w.activity_mut(o).unwrap().active = true;
    o
}

/// `c` made a member of the active party, its party byte (+0xC95) as its update makes it.
pub(crate) fn join_party(w: &mut World, c: u32) {
    crate::game::party::membership::set_follower_state(w, c, crate::game::party::membership::ACTIVE);
    crate::game::creature_update::refresh_party_byte(w, c);
}

/// `c` made the controlled creature: a member, and the selection's first.
pub(crate) fn control(w: &mut World, c: u32) {
    join_party(w, c);
    crate::game::party::selection::set_selection(w, c, false);
}

/// A rule called on the game over `w` and `tables` (none: the world alone), as a script's call or the host's turn
/// gives it: the script functions' record, its `game` the game.
pub(crate) fn on_game<'w, R>(
    w: &'w mut World,
    tables: Option<&'w dyn Data>,
    call: impl FnOnce(&mut Functions<'w>) -> R,
) -> R {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = tables;
    call(&mut f)
}

/// A creature at `at` in the module's area (a default world's hero's), active.
pub(crate) fn creature(w: &mut World, at: Vec3) -> u32 {
    let o = w.add(ObjectType::Creature, "c", "c", w.module(), at);
    w.activity_mut(o).unwrap().active = true;
    o
}

/// A [`creature`] made a member of the active party.
pub(crate) fn member(w: &mut World, at: Vec3) -> u32 {
    let o = creature(w, at);
    join_party(w, o);
    o
}

/// `c` given the ghost flag (SetCreatureIsGhost, +0xC90).
pub(crate) fn make_ghost(w: &mut World, c: u32) {
    w.creature_data_mut(c).controller.ghost = 1;
}

/// The world's creature trees as the frame's rebuild makes them (`CCArea::RebuildCreatureTree` 0x00686C10), every room
/// seen.
pub(crate) fn rebuild_trees(w: &mut World) {
    crate::world::area::creature_tree::rebuild_creature_trees(w, &|_, _, _| true, &|_, _| {
        crate::world::rooms::RoomMask::ALL
    });
}

/// The kinds of the commands queued on `c`, front first.
pub(crate) fn queued_kinds(w: &World, c: u32) -> Vec<i32> {
    w.orders(c)
        .map_or_else(Vec::new, |o| o.commands.iter().map(|c| c.kind).collect())
}

/// The tables a push is judged by: apr_base's PerSpace and BumpLevel by appearance row, and a safe-spot search that
/// notes the spot and reach it was asked and answers `found` (`None`: the spot asked).
pub(crate) struct PushTables {
    pub(crate) per_space: fn(i32) -> f32,
    pub(crate) bump: fn(i32) -> i32,
    pub(crate) found: Option<Option<Vec3>>,
    pub(crate) asked: std::cell::Cell<Option<(Vec3, f32)>>,
}

impl PushTables {
    /// Every PerSpace 0.35, BumpLevel 120 for appearance 2 and 100 for the rest, the spot asked found.
    pub(crate) fn even() -> Self {
        Self {
            per_space: |_| 0.35,
            bump: |row| if row == 2 { 120 } else { 100 },
            found: None,
            asked: std::cell::Cell::new(None),
        }
    }

    /// PerSpace 0.5 for appearance 2 and 0.2 for the rest, every BumpLevel 100, the search answering `found`.
    pub(crate) fn sized(found: Option<Vec3>) -> Self {
        Self {
            per_space: |row| if row == 2 { 0.5 } else { 0.2 },
            bump: |_| 100,
            found: Some(found),
            asked: std::cell::Cell::new(None),
        }
    }
}

impl Data for PushTables {
    fn m2da_int(&self, _: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        (column == "BumpLevel").then(|| (self.bump)(row))
    }
    fn m2da_float(&self, _: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        (column == "PerSpace").then(|| (self.per_space)(row))
    }
    fn snap_location(&self, at: Vec3, reach: f32, _: Option<Vec2>, _: &SafeProbe) -> Option<Option<Vec3>> {
        self.asked.set(Some((at, reach)));
        Some(self.found.unwrap_or(Some(at)))
    }
}

/// One run of the move update's in-the-way step for `walker`, standing where it is, its next waypoint `delta` away,
/// every creature in combat when `fighting` and none otherwise, every room seen: the verdict.
pub(crate) fn way_step(
    f: &mut Functions<'_>,
    walker: u32,
    delta: Vec3,
    fighting: bool,
    blocked: &mut Blocked,
) -> Verdict {
    let at = f.game.world.place(walker).map_or(Vec3::ZERO, |o| o.position);
    crate::ai::in_way::step(
        &mut f.game,
        walker,
        at,
        delta,
        false,
        fighting,
        blocked,
        &|_, _| fighting,
        &|_, _, _| true,
    )
}

/// `HandleCreaturesInTheWay`'s judgement (0x007A3810) out of combat of `list` in the way of `walker` at `at` toward
/// `probe`, `follow` its move's flag 12.
pub(crate) fn judged(f: &mut Functions<'_>, walker: u32, at: Vec3, probe: Vec3, list: &[u32], follow: bool) -> Verdict {
    crate::ai::in_way::judge(&mut f.game, walker, at, probe, list, follow, &|_, _| false)
}

/// [`row_of_blocks`] walled off along column 8 by walls (kind 8), with, where `door` is `(kind, gap)`, rows 2 and 3 of
/// the wall made that kind (7 a shut door, 1 open) and row `gap` (when not 0) a hole of kind 1.
pub(crate) fn walled(door: Option<(i32, i32)>) -> WalkGrid {
    let mut g = row_of_blocks();
    for r in 0..25 {
        g.set_kind(r, 8, 8);
    }
    if let Some((open, gap)) = door {
        g.set_kind(2, 8, open as u8);
        g.set_kind(3, 8, open as u8);
        if gap > 0 {
            g.set_kind(gap, 8, 1);
        }
    }
    g
}

/// One RequestPath call over `grid` for `object` as the host makes it: its stamp lifted in place about the search and
/// put back, a mover of no table row, the walker at its path's waypoint `next`, the far-goal byte clear.
pub(crate) fn grid_call(
    grid: &mut WalkGrid,
    search: &mut Option<PathSearch>,
    object: u32,
    next: usize,
    from: Vec2,
    to: Vec2,
) -> crate::ai::pathfinding::request_path::Answer {
    let own = grid.creature_stamp(object).copied();
    grid.lift_creature(object);
    let ask = PathAsk {
        follower: Some(next),
        ..PathAsk::plain(from, to)
    };
    let answer = ask.on(grid, search, &mut Randoms::default()).answer;
    if let Some(stamp) = own {
        grid.place_creature(object, stamp);
    }
    answer
}

/// No safe spot anywhere.
pub(crate) fn nowhere(_: &WalkGrid, _: Vec3, _: f32, _: Option<Vec2>, _: &SafeProbe) -> Option<Vec3> {
    None
}

/// A move update's context: no physics scene, no camera focus, `safe_spot` the safe-spot search.
pub(crate) fn walk_context(safe_spot: crate::ai::move_update::SafeSpot<'_>) -> crate::ai::move_update::PathContext<'_> {
    crate::ai::move_update::PathContext {
        scene: None,
        focus: None,
        safe_spot,
    }
}

/// One RequestPath call (`crate::ai::move_update::request_path`) with `grid` as the walk grid of the mover's area.
pub(crate) fn request_on(
    w: &mut World,
    tables: &dyn Data,
    ctx: &crate::ai::move_update::PathContext<'_>,
    grid: &mut WalkGrid,
    search: &mut Option<PathSearch>,
    call: crate::ai::move_update::PathCall,
) -> crate::ai::pathfinding::request_path::Answer {
    crate::test_support::on_walk_grid(w, call.object, grid, |w| {
        crate::ai::move_update::request_path(w, tables, ctx, search, call)
    })
}

/// Placeable patches: appearance [`SMALL_PATCH`] a 2 by 2 patch of 1 m cells about the placeable, [`BIG_PATCH`] 20 by
/// 20 (10.5 m each way), [`EMPTY_PATCH`] a patch of no rows; only state 0 has one.
pub(crate) struct Patches;
pub(crate) const SMALL_PATCH: i32 = 1;
pub(crate) const BIG_PATCH: i32 = 2;
pub(crate) const EMPTY_PATCH: i32 = 3;

impl Data for Patches {
    fn walk_patch(&self, appearance: i32, state: i32) -> Option<WalkPatch> {
        if state != 0 {
            return None;
        }
        let side = match appearance {
            SMALL_PATCH => 2,
            BIG_PATCH => 20,
            EMPTY_PATCH => 0,
            _ => return None,
        };
        let half = (side - 1) as f32 * 0.5;
        Some(WalkPatch {
            columns: side,
            rows: side,
            cell: 1.0,
            base: Vec2::new(-half, -half),
            padding: 0.0,
            cells: vec![0; (side * side) as usize],
        })
    }
}

/// A placeable of an appearance put in an area at `at`.
pub(crate) fn placeable_at(w: &mut World, area: u32, appearance: i32, at: Vec3) -> u32 {
    let id = w.add(ObjectType::Placeable, "p", "p", area, at);
    w.model_state_mut(id).unwrap().appearance = appearance;
    id
}

// The walk grid's reads and writes of a cell's whole byte (kind, placeable counter, ring counter), for the stamps'.

/// Every cell's byte, row by row.
pub(crate) fn cell_bytes(g: &WalkGrid) -> Vec<u8> {
    g.bytes.clone()
}

/// Cell `i`'s byte.
pub(crate) fn byte(g: &WalkGrid, i: usize) -> u8 {
    g.bytes[i]
}

/// Cell `i`'s byte set to `b`.
pub(crate) fn set_byte(g: &mut WalkGrid, i: usize, b: u8) {
    g.bytes[i] = b;
}

// The mover's, continued: what a script, the host or the grid reads of a controller after a call; the snap's hosts.

/// What a script, the host or the grid reads of a movement controller after a call: its state as the exe numbers it
/// (+0xF0: 0 idle, 1 walk, 2 run, 3 stopping, 4 turning in place), its move target, drive, speeds, path and facings,
/// and the two asks it leaves the host (a stop clip, a stamp).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Look {
    pub(crate) state: u8,
    pub(crate) move_target: Option<u32>,
    pub(crate) driven: bool,
    pub(crate) speed: f32,
    pub(crate) target_speed: f32,
    pub(crate) waypoints: usize,
    pub(crate) next: usize,
    pub(crate) direction: Option<Vec2>,
    pub(crate) desired_facing: Vec3,
    pub(crate) orientation: Vec3,
    pub(crate) turn_asked: Option<Vec3>,
    pub(crate) stop_clip_asked: bool,
    pub(crate) stamp_asked: bool,
}

/// The controller's state number as the exe holds it (+0xF0).
pub(crate) fn state_of<N>(c: &MovementController<N>) -> u8 {
    match c.motion {
        Motion::Idle => 0,
        Motion::Moving => 1 + u8::from(c.running),
        Motion::Stopping => 3,
        Motion::Turning => 4,
    }
}

/// What the controller shows after a call ([`Look`]).
pub(crate) fn look<N>(c: &MovementController<N>) -> Look {
    Look {
        state: state_of(c),
        move_target: c.move_target,
        driven: c.driven,
        speed: c.speed,
        target_speed: c.target_speed,
        waypoints: c.path.len(),
        next: c.next,
        direction: c.desired,
        desired_facing: c.desired_facing,
        orientation: c.orientation,
        turn_asked: c.turning,
        stop_clip_asked: c.stop_pending,
        stamp_asked: c.obstacle_due,
    }
}

/// A named situation: a controller in state `state` (0 to 4, as [`state_of`] numbers them) holding a move target
/// ([`MOVE_TARGET`]), driven, at [`WALKING`] speed and target speed, on a three-point path from its first point facing
/// +x, about to walk to its second.
pub(crate) fn walker_in(state: u8) -> MovementController {
    let (motion, running) = match state {
        0 => (Motion::Idle, false),
        1 => (Motion::Moving, false),
        2 => (Motion::Moving, true),
        3 => (Motion::Stopping, false),
        _ => (Motion::Turning, false),
    };
    MovementController {
        motion,
        running,
        move_target: Some(MOVE_TARGET),
        driven: true,
        speed: WALKING,
        target_speed: WALKING,
        path: vec![Vec3::ZERO, Vec3::X, Vec3::new(2.0, 0.0, 0.0)],
        next: 1,
        desired: Some(Vec2::X),
        desired_facing: Vec3::X,
        ..MovementController::default()
    }
}

/// The object id [`walker_in`]'s move target names.
pub(crate) const MOVE_TARGET: u32 = 7;
/// [`walker_in`]'s speed, metres a second.
pub(crate) const WALKING: f32 = 1.5;

/// The drive's ask (`Drive` 0x007A8C20: `SetMoving` at 0x007A8E7E with the drive's run flag), along +y.
pub(crate) fn drive_ask(run: bool) -> crate::ai::drive::Apply {
    crate::ai::drive::Apply {
        direction: Vec2::new(0.0, 1.0),
        facing: Vec2::new(0.0, 1.0),
        run,
    }
}

/// A clip of `kind` held by the controller's anim controller (a start, stop or turn clip playing), its row 3.
pub(crate) fn hold_transition(c: &mut MovementController, kind: crate::ai::movement::transition::Kind) {
    c.anim.set_mode(crate::ai::movement::anim_controller::Mode::Transition(
        crate::ai::movement::transition::Held { kind, row: 3, node: () },
    ));
}

/// The row of a stop clip a clip's event 25 named (`mov_stoprun`), in the drawn update's requirements.
pub(crate) const STOP_ROW: i32 = 74;
/// How far [`Clips`]'s stop clip carries the creature, metres; a quarter of it is its guard.
pub(crate) const STOP_TRAVEL: f32 = 1.2;

/// A drawn creature's movement animation, with or without a stop clip: what the controller's update asked of it (the
/// distances its stops and starts were entered with, the pauses entered, the clips cleared).
#[derive(Default)]
pub(crate) struct Clips {
    pub(crate) stop_clip: bool,
    pub(crate) carried: bool,
    pub(crate) stops: Vec<f32>,
    pub(crate) starts: Vec<f32>,
    pub(crate) idles: usize,
    pub(crate) cleared: usize,
}

impl crate::ai::movement::frame_step::StopClip<u8> for Clips {
    fn stop_trigger_guard(&self, _: &MovementController<u8>) -> f32 {
        if self.stop_clip { STOP_TRAVEL / 4.0 } else { 0.0 }
    }
    fn stop_clip_travel_left(&self, _: &MovementController<u8>) -> f32 {
        if self.stop_clip { STOP_TRAVEL } else { 0.0 }
    }
}

impl crate::ai::movement::frame_update::MovementAnimation<u8> for Clips {
    fn animated(&self) -> bool {
        true
    }
    fn measures_stop_clip(&self) -> bool {
        true
    }
    fn combat_tree(&self) -> bool {
        false
    }
    fn transition_carried(&self) -> bool {
        self.carried
    }
    fn root_motion_clip_held(&self) -> bool {
        self.carried
    }
    fn played_ms(&self, _: &u8) -> i32 {
        0
    }
    fn enter_start(
        &mut self,
        _: &mut MovementController<u8>,
        remaining: f32,
        _: f32,
    ) -> Option<crate::ai::movement::transition::Held<u8>> {
        self.starts.push(remaining);
        None
    }
    fn enter_stop(
        &mut self,
        controller: &MovementController<u8>,
        remaining: f32,
    ) -> Option<crate::ai::movement::transition::Held<u8>> {
        self.stops.push(remaining);
        if !self.stop_clip || controller.anim.stop_row() != STOP_ROW {
            return None;
        }
        self.carried = true;
        Some(crate::ai::movement::transition::Held {
            kind: crate::ai::movement::transition::Kind::Stop,
            row: STOP_ROW,
            node: CLIP_NODE,
        })
    }
    fn enter_turn_in_place(
        &mut self,
        _: &MovementController<u8>,
        _: crate::ai::movement::movement_controller::StandingTurn,
    ) -> Option<crate::ai::movement::transition::Held<u8>> {
        None
    }
    fn clear_transition(&mut self, _: &crate::ai::movement::transition::Held<u8>) {
        self.cleared += 1;
        self.carried = false;
    }
    fn resume_loops(&mut self, _: &mut crate::ai::movement::anim_controller::MovementAnimController<u8>, _: bool) {}
    fn enter_idle(&mut self, _: &u8) {
        self.idles += 1;
    }
    fn idle_after_stop(&mut self, _: &MovementController<u8>, _: Option<&u8>) {}
    fn play_loops(
        &mut self,
        _: &mut MovementController<u8>,
        _: crate::ai::movement::MoveInput,
        _: crate::ai::movement::MoveFlags,
        _: i32,
    ) {
    }
}

/// One update of a drawn creature at `at` (`MovementController::Update` 0x00A644E0 with its anim controller): what it
/// answered and where the creature is after.
pub(crate) fn update_drawn(
    c: &mut MovementController<u8>,
    at: Vec3,
    clips: &mut Clips,
) -> (crate::ai::movement::frame_update::Updated, Vec3) {
    let mut f = Frame {
        drawn: true,
        ms: 33,
        ..frame(at, Vec3::Y, 33)
    };
    let updated = c.update(&mut f, Some(clips));
    (updated, f.position)
}

/// `c` hidden, its fade-out run to its end.
pub(crate) fn hide(w: &mut World, c: u32) {
    crate::world::objects::scene::set_visible(&mut crate::scripting::delivery::functions(w).game, c, false, 0.0, 0.0);
    crate::world::objects::scene::tick_scene(w, 1.0, 1.0);
    crate::world::objects::scene::tick_scene(w, 1.0, 1.0);
}

/// The ground's z under the [`SnapHost`].
pub(crate) const SNAP_GROUND: f32 = 3.0;

/// A host for the snap a placement ends in (`SnapToGround` 0x006B1790): the ground at [`SNAP_GROUND`], the level's
/// shapes overlapping the capsule or not, a search answering `answer`; each search's point, reach and direction kept.
pub(crate) struct SnapHost {
    pub(crate) overlap: bool,
    pub(crate) answer: Option<Vec3>,
    asked: std::sync::Mutex<Vec<(Vec3, f32, Option<Vec2>)>>,
}

impl SnapHost {
    pub(crate) fn new(overlap: bool, answer: Option<Vec3>) -> Self {
        Self {
            overlap,
            answer,
            asked: std::sync::Mutex::new(Vec::new()),
        }
    }

    /// The searches asked, in order: the point, the reach, the direction.
    pub(crate) fn asked(&self) -> Vec<(Vec3, f32, Option<Vec2>)> {
        self.asked.lock().unwrap().clone()
    }
}

impl Data for SnapHost {
    fn ground_height(&self, _: Vec3) -> Option<f32> {
        Some(SNAP_GROUND)
    }
    fn capsule_overlaps(&self, _: Vec3, _: f32, _: f32, _: f32) -> Option<bool> {
        Some(self.overlap)
    }
    fn controllers_overlap(
        &self,
        _: crate::world::placement::Placed,
        _: crate::world::placement::Placed,
    ) -> Option<bool> {
        Some(false)
    }
    fn snap_location(&self, at: Vec3, reach: f32, toward: Option<Vec2>, _: &SafeProbe) -> Option<Option<Vec3>> {
        self.asked.lock().unwrap().push((at, reach, toward));
        Some(self.answer)
    }
}

/// A host whose ground is at `z` everywhere and where nothing overlaps.
pub(crate) const fn flat_ground(z: f32) -> crate::test_support::Collision {
    crate::test_support::Collision {
        ground: Some(z),
        capsule_overlaps: Some(false),
        controllers_overlap: Some(false),
        line_of_sight: None,
        attack_line_of_sight: None,
        location_safe: None,
        walk_straight: None,
        snap: None,
        safe: None,
    }
}

/// The hero put into an area of its own, active (a creature with a controller).
pub(crate) fn hero_in_an_area(w: &mut World) -> u32 {
    let hero = w.hero();
    let area = w.add(ObjectType::Area, "area", "area", w.module(), Vec3::ZERO);
    w.put_in_area(hero, area);
    w.activity_mut(hero).unwrap().active = true;
    hero
}

/// Where `c` stands.
pub(crate) fn position_of(w: &World, c: u32) -> Vec3 {
    w.place(c).unwrap().position
}

// The walk grid's, continued: grids of a size and the map abstraction's levels, blocks and routes.

/// A grid of `rows` by `columns` holding `bytes`, a cell a byte row by row.
pub(crate) fn grid_of(rows: i32, columns: i32, bytes: Vec<u8>) -> WalkGrid {
    let mut g = make(bytes, rows);
    g.rows = rows;
    g.columns = columns;
    g
}

/// A 10 by 10 open grid of half-metre cells, flat.
pub(crate) fn open() -> WalkGrid {
    open_of(10)
}

/// An open grid of `side` square.
pub(crate) fn open_of(side: i32) -> WalkGrid {
    make(vec![0u8; (side * side) as usize], side)
}

/// A cell's middle in x and y.
pub(crate) fn centre(g: &WalkGrid, row: i32, column: i32) -> Vec2 {
    g.centre(row, column).xy()
}

/// A physics scene of the tests: flat ground at `ground`, a sphere that touches a shape or not, every line clear but
/// the walk line where `walks` is false; the footprint's ray meets the probe's creatures alone.
pub(crate) struct Ground {
    pub(crate) ground: f32,
    pub(crate) sphere_clear: bool,
    pub(crate) walks: bool,
}

impl Ground {
    pub(crate) fn flat(ground: f32) -> Self {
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
    fn walk_line(&self, _: Vec3, _: Vec3, _: f32, _: f32, _: f32) -> bool {
        self.walks
    }
    fn location_ray_clear(&self, probe: &SafeProbe, at: Vec3) -> bool {
        probe.creatures_clear(at.xy())
    }
    fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
        self.sphere_clear
    }
}

/// The block `BlockOfCell` (0x00A49C70) puts a cell in on an open grid of `rows` by `columns` whose first level has
/// blocks of `block_cells` a side, `level_columns` by `level_rows` of them; none off the grid. Read through
/// `RegionOfCell` (0x00A4BA20), which answers region 0 for any cell of a block of exactly one entrance: each block in
/// turn is given the one entrance, the others none.

// The area's probe and line test: the creatures' discs, one segment tested, a probe's discs read.

/// A creature's disc of 0.3 m, its id `id`, at (x, y).
pub(crate) fn disc(id: u32, x: f32, y: f32) -> Disc {
    Disc {
        id,
        centre: Vec2::new(x, y),
        radius: 0.3,
    }
}

/// The reach `IsSegmentClearOfCreatures` (0x0073D780) tests a creature with: its radius plus the mover's plus the
/// margin, the sum stored as a float (0x0073D819, 0x0073D82A).
pub(crate) fn reach_of(creature: f32, mover: f32) -> f32 {
    creature + (f64::from(mover) + crate::world::placement::MOVER_MARGIN) as f32
}

/// `IsSegmentClearOfCreatures` (0x0073D780) for a mover of 0.3 m from `from` to `to` against `discs`: whether none
/// blocks.
pub(crate) fn segment_clear(from: Vec2, to: Vec2, discs: &[Disc]) -> bool {
    crate::world::placement::segment_clear_of_creatures(from, to, 0.3, discs)
}

/// An active creature at `at` in `area`, put by the client update in a room in view (the shown-in-room flag,
/// 0x006BD591).
pub(crate) fn in_room(w: &mut World, area: u32, at: Vec3) -> u32 {
    let c = w.add(ObjectType::Creature, "c", "c", area, at);
    w.activity_mut(c).unwrap().active = true;
    crate::world::creature::room_visibility::set_shown_in_room(w, c, true);
    c
}

/// Which of `among`, in that order, `mover`'s probe with the creature check lists as discs.
pub(crate) fn probe_discs(w: &World, mover: u32, among: &[u32]) -> Vec<u32> {
    let listed: Vec<u32> = crate::world::placement::safe_probe(w, &crate::game::NoTables, mover, true)
        .discs
        .iter()
        .map(|d| d.id)
        .collect();
    among.iter().copied().filter(|c| listed.contains(c)).collect()
}

pub(crate) fn never_far(_: Vec2) -> bool {
    false
}

pub(crate) const CLIP_NODE: u8 = 7;
