use super::planning::SUPER_MIDPOINT_OVER;
use crate::grid::WalkGrid;
use crate::path_search::Mover;
use crate::path_search::corner_is_obtuse;
use paragon_math::math::Vec2;

/// The driver call (RequestPath's slice, 0x00A4E1B0's counter) on which a long route's second half is planned
/// (0x00A4DDA0, lib-agent-2's pf3 section 2c): the 10th, when the super route has more than `SUPER_MIDPOINT_OVER`
/// nodes. The driver adds 1 to the counter (+0x24) first thing on every call, so calls 1 and 2 are the setup's (the
/// super A*, the first level) and the test is taken on the call where it equals 10, after the setup and before any
/// other step (0x00A4E1B0, DAOLib dev/PATHFINDING.md section 10). A call after the setup is a leg only where 0x00A4C520
/// answers false (the path has at most 1 point beyond +0x44 and is not done), else a smoothing step
/// ([`crate::walksmooth`]).
const REPLAN_CALL: usize = 10;

/// What one call of the search's driver answers (`Pathfinding::Pathfinder::Step` 0x00A4E1B0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Slice {
    /// 4: the setup's call (the super A*, or the first level's plan), no path yet.
    Searching,
    /// 2, 3 or 7's leg: a leg or a smoothing pass made, the path as it stands walked while the later calls go on.
    Partial,
    /// 1: the path is done, the goal reached (`complete`) or the search given up part way; its passes settled.
    Done { complete: bool },
    /// 5 or 8: no route, or an end with no region.
    NoPath,
    /// 1 from the straight walk of the ends at a call with the search inactive (0x00A4E21A): the path is the two ends
    /// alone (`Path::ClearWaypoints`, then the start and the goal added).
    Straight,
    /// 6: a leg's path ends on a cell of kind 7, a shut door's (the cell).
    Barred((i32, i32)),
}

/// The driver's state between its calls (the path record at MovementPath +0x14 and the search's output points): the
/// setup's routes, the call counter, the legs' place along the route and the smoothing's window. One call is one step
/// ([`Driver::step`]), as RequestPath makes one a call ([`WalkGrid::request`]).
#[derive(Clone, Debug)]
pub(crate) struct Driver {
    start: (i32, i32),
    goal: (i32, i32),
    /// The exact ends, which the path starts and (reached) ends with.
    ends: Option<(Vec2, Vec2)>,
    /// P+0x24: the calls so far, counted first thing on each (0x00A4E1C9).
    calls: usize,
    /// P+0: the setup's active byte, set by the first level's plan (0x00A4DD2F) or by one region for both ends (7,
    /// 0x00A4DA71); the super A* leaves it clear.
    pub(crate) active: bool,
    /// P+0x14: the second level's route, start first; empty where it was not searched.
    pub(crate) supers: Vec<(u32, u8)>,
    /// P+4: the first level's route, start first.
    nodes: Vec<(u32, u8)>,
    /// The cells walked, the start first (tracked only for `WalkGrid::search_route` tests).
    #[cfg(test)]
    cells: Vec<(i32, i32)>,
    /// The output points and the smoothing's window.
    pub(crate) smoother: crate::walksmooth::Smoother,
    /// Whether the last leg has been made, and whether it reached the goal.
    done: Option<bool>,
    /// P+0x28: the cell the next leg starts from; P+0x2C: the index of the node it was last aimed at; P+0x48: the
    /// failed legs in a row.
    at: (i32, i32),
    index: usize,
    failed: u32,
}

impl Driver {
    /// The cell the search starts from, for the tests.
    #[cfg(test)]
    pub(crate) fn start_cell(&self) -> (i32, i32) {
        self.start
    }

    pub(crate) fn new(start: (i32, i32), goal: (i32, i32), ends: Option<(Vec2, Vec2)>, m: Mover, smooth: bool) -> Self {
        Self {
            start,
            goal,
            ends,
            calls: 0,
            active: false,
            supers: Vec::new(),
            nodes: Vec::new(),
            #[cfg(test)]
            cells: vec![start],
            smoother: crate::walksmooth::Smoother::new(m, smooth),
            done: None,
            at: start,
            index: 0,
            failed: 0,
        }
    }

    /// One call of the driver (0x00A4E1B0 and the leg 0x00A4D1F0), as the engine runs them (lib-agent-2's pf3 section
    /// 2):
    ///
    /// - The counter goes up first; a done path whose passes have settled answers 1 (`IsSmoothingDone` 0x00A4C4A0), a
    ///   done one not yet settled goes on like any other call and takes a pass, or answers 3 with none to make.
    /// - While the active byte is clear the setup runs ([`WalkGrid::super_setup`], [`WalkGrid::first_setup`], a call
    ///   each, 4), W.44 zeroed before it (0x00A4E287); both ends in one region of a block (or a grid with no coarse
    ///   level) is the fine search alone, whose leg runs in the same call (7).
    /// - While the active byte is clear the ends' straight walk comes first (0x00A4E21A, flags 0 and 0,
    ///   [`WalkGrid::straight_walk`] with the size `Pathfinding::World::StepPath` 0x00A467A0 leaves, the mover's stamp
    ///   radius): passing, the path is cleared and made the two ends and the call answers 1 ([`Slice::Straight`]).
    ///   RequestPath has asked the same ends before the driver with the mover's personal space ([`WalkGrid::direct`]);
    ///   this one judges wideness by the stamp radius, so a mover wide to the first and narrow to the second walks
    ///   straight from here. The second test of the active byte (0x00A4E27E) repeats the first, nothing
    ///   between them writing the byte.
    /// - On the [`REPLAN_CALL`]th call a long route's rest is planned ([`WalkGrid::replan`]), answering 4, 8 or 5.
    /// - Every pass answers 3 (`SmoothWindow` 0x00A4CE40, `CornerPass` 0x00A4D110, `CollapseTail` 0x00A4C5E0), and so
    ///   does a call of a done path with no pass to make.
    /// - A call after the setup is a leg only where the smoothing does not take it for a pass
    ///   ([`crate::walksmooth::Smoother::step`]).
    /// - A leg runs from where the last ended to the next route node's entrance cell, skipping a node on a cell of
    ///   kind 8 or more (0x00A4D1F0 steps the index on while the cell is over 7), and the last runs to the goal itself.
    /// - A leg that cannot reach its end ends at the node the fine search kept ([`WalkGrid::fine_search`]) and the
    ///   next leg starts from there; two legs in a row falling short end the whole search there, as found (the answer
    ///   1, "gave up part way": the count at the path's +0x48, its flag at +1). A last leg that falls short ends it
    ///   too. A leg that gets to its end resets the count. The leg after a failed one is searched with the cell
    ///   penalties off.
    /// - A leg whose path holds a cell of kind 7 is the answer 6, the barred cell the one nearest its end (see the
    ///   comment in the leg: 0x00A54EF0 keeps only that cell as the path and 0x00A4D1F0 answers 6 for it); it clears
    ///   the active byte.
    /// - **The corner commit** (0x00A4D4A5 to 0x00A4D4CB, 0x00A4C140, 0x00A4BAA0): a leg that reached its entrance with
    ///   another leg to follow past it commits only part of its path when the turn there is sharp (the squared
    ///   difference of the unit directions leg start to entrance, entrance to next entrance, 1.0 or more): the run of
    ///   the path's cells at its end that lie in the entrance's block, halved, and halved again if the angle at the
    ///   entrance is obtuse (run >> 2 over run >> 1, 0x00A4BAA0); the next leg starts at the cell where the commit
    ///   stops, so it rounds the corner. The three points are the leg's start and end and the next entrance's cell
    ///   (0x00A4D1F0, which calls 0x00A4C140 at 0x00A4D576 and 0x00A4BAA0 at 0x00A4D691).
    ///
    /// `follower` is the walker's next waypoint (the path's +0x88, `MovementPath::NextWaypoint` 0x00A625E0), which the
    /// call first takes into the smoothing's W.44 (`max`, 0x00A4E1B0's head); none for a search no walker follows,
    /// whose done path ends by [`crate::walksmooth::Smoother::is_settled_unfollowed`].
    pub(crate) fn step(&mut self, grid: &WalkGrid, m: Mover, follower: Option<usize>, far: bool) -> Slice {
        self.calls += 1;
        if let Some(next) = follower {
            self.smoother.follow(next);
        }
        // `IsSmoothingDone` (0x00A4C4A0): a done path whose passes have settled answers 1. One not yet settled goes on
        // through the calls below like any other, with the active byte still set (only a 6 or a 5 clears it).
        if let Some(complete) = self.done {
            let settled = match follower {
                Some(_) => self.smoother.is_smoothing_done(far),
                None => self.smoother.is_settled_unfollowed() || self.calls > 100_000,
            };
            if settled {
                return Slice::Done { complete };
            }
        }
        if !self.active {
            if let Some((start, goal)) = self.ends
                && grid.straight_walk(
                    start.extend(0.0),
                    goal.extend(0.0),
                    m.stamp_radius(),
                    m.class,
                    false,
                    false,
                )
            {
                return Slice::Straight;
            }
            // W.44 is zeroed before Setup (0x00A4E287).
            self.smoother.forget_follower();
            if grid.index(self.start.0, self.start.1).is_none() || grid.index(self.goal.0, self.goal.1).is_none() {
                return Slice::NoPath;
            }
            match grid.end_nodes(self.start, self.goal) {
                // No coarse level: the fine search alone. Not the exe's: Setup answers 5 for a grid with no map
                // abstraction (0x00A4D933). Paragon keeps such a grid as its own fixture, one fine search over the
                // whole grid (the flat-grid tests and the survey's comparison); a level's grid has its abstraction.
                None if grid.levels.is_empty() => self.setup(Vec::new()),
                None => return Slice::NoPath,
                // 7: one node for both ends, the route emptied (0x00A4DA66) and the leg in this call.
                Some((from, to)) if from == to => self.setup(Vec::new()),
                Some((from, to)) => {
                    if self.supers.is_empty()
                        && let Some(route) = grid.super_setup(from, to, self.start, self.goal, m)
                    {
                        return match route {
                            Some(route) => {
                                self.supers = route;
                                Slice::Searching
                            }
                            None => Slice::NoPath,
                        };
                    }
                    return match grid.first_setup(from, to, self.start, self.goal, &self.supers, m) {
                        Some(nodes) => {
                            self.setup(nodes);
                            Slice::Searching
                        }
                        None => Slice::NoPath,
                    };
                }
            }
        }
        if self.calls == REPLAN_CALL && self.supers.len() > SUPER_MIDPOINT_OVER {
            // `ReplanLongRoute` answers 4 (the move update walks nothing that update), or 8 or 5.
            return if grid.replan(&mut self.nodes, &self.supers, self.goal, m) {
                Slice::Searching
            } else {
                Slice::NoPath
            };
        }
        // The driver's choice between a leg and a pass over the points so far (0x00A4E2D6 on): `NeedsSmoothing`
        // (0x00A4C520) false is a leg; else the window, the corner and tail passes, and for a done path with no pass to
        // make the 3 (0x00A4E390), which `Smoother::step` answers false for, as it does for each pass.
        if !self.smoother.step(grid, self.calls, self.done.is_some(), far) {
            return Slice::Partial;
        }
        self.leg(grid, m, far)
    }

    /// What `Pathfinding::Pathfinder::Setup` (0x00A4D8E0) leaves for the legs once it has a route (the 4 at 0x00A4DD22)
    /// or one node for both ends (the 7 at 0x00A4DA5B): the first level's route, start first (empty for the 7), the
    /// route index at 0 (+0x2C), so the next leg starts from the walk's start (RunLeg 0x00A4D303 reads P+0x50 at index
    /// 0), and the active byte set. A re-setup with its super route kept (the call after a 6) so starts the legs over.
    ///
    /// Setup writes no +0x28: `at` is set here because the leg reads its start from it, where RunLeg reads the walk's
    /// start at index 0. The exact ends Setup stores (+0x50, +0x60, at 0x00A4DA77 and 0x00A4DD35) are the driver's own
    /// from [`Driver::new`], and the wide byte it copies into the first level's environment (0x00A4D950) is
    /// [`WalkGrid::first_setup`]'s `wide`. A grid with no map abstraction answers 5 in the exe (0x00A4D933); here it is
    /// Paragon's fixture for one fine search over the whole grid ([`Driver::step`]).
    fn setup(&mut self, nodes: Vec<(u32, u8)>) {
        self.nodes = nodes;
        self.index = 0;
        self.at = self.start;
        self.active = true;
    }

    /// A leg (0x00A4D1F0): see [`Driver::step`].
    fn leg(&mut self, grid: &WalkGrid, m: Mover, far: bool) -> Slice {
        let on_ground = |p: Vec2| p.extend(grid.cell_height(p));
        // The leg's end: the next node whose entrance cell is walkable, else the goal.
        let n = self.nodes.len();
        self.index += 1;
        let target = loop {
            if self.index + 1 >= n {
                self.index = n.saturating_sub(1);
                break self.goal;
            }
            let cell = grid.node_cell(self.nodes[self.index]);
            if grid.kind(cell.0, cell.1) > 7 {
                self.index += 1;
                continue;
            }
            break cell;
        };
        // The route's last node (RunLeg 0x00A4D1F0's `P+0x2C == count - 1`): a walk with no route nodes (both ends in
        // one region) has none, so its one leg is the goal's but its failure is not the last leg's end (0x00A4D7C8
        // counts it a failed leg and returns 3 with the search still going).
        let routed = n > 0;
        let last = routed && self.index + 1 >= n;
        // An end off the grid (0x00A4D3C3 to 0x00A4D3ED) or an empty path (0x00A4D47E) clears the active byte and
        // answers 5.
        let Some((path, reached)) = grid.fine_search(self.at, target, m, self.failed == 0) else {
            self.active = false;
            return Slice::NoPath;
        };
        let Some(&end) = path.last() else {
            self.active = false;
            return Slice::NoPath;
        };
        // The fine search ends by building its path (0x00A54EF0) from the goal or the kept node back to the start, and
        // then looks along it from that end for a cell the environment calls the barred kind (MapSearchEnvironment's
        // slot 3, 0x00A45570: kind 7): the first it finds replaces the whole path (the path is that one cell), which
        // 0x00A4D1F0 then sees is kind 7 and answers 6 with, clearing the active byte. So a shut door's cell anywhere
        // on a leg's path, the start's included, bars the walk, the cell the one nearest the leg's end.
        if let Some(&barred) = path.iter().rev().find(|&&(r, c)| grid.is_door_cell(r, c)) {
            self.active = false;
            return Slice::Barred(barred);
        }
        // The commit stops `cut` cells short of the leg's end where the corner is sharp (V[cut] of the engine's
        // goal-first path is the next leg's start; V[cut + 1] and on are committed).
        let mut cut = 0;
        // 0x00A4D4A5 to 0x00A4D4B0 and 0x00A4D58A: the route has an element after the leg's (P+0x2C + 1 < count), which
        // may be the goal's own node: a leg to the last entrance before the goal commits by the corner too; not with
        // the far-goal byte set.
        if reached && self.index + 1 < n && !far {
            cut = grid.corner_cut(&path, grid.node_cell(self.nodes[self.index + 1]));
        }
        // The first leg is the one that finds the path with no point (`Path::GetPointCount` 0, 0x00A4D75B to
        // 0x00A4D762).
        let was_first = self.smoother.points.is_empty();
        // The cells AppendCellPath appends, each at `CellPosition` (0x00A49B70).
        let appended = append_cell_path(&path, cut, was_first);
        // P+0x28: the cell the commit stops at (0x00A4D758). With no route nodes the next leg starts from the walk's
        // own start again (0x00A4D2E0 reads P+0x50), not from where the failed one stopped.
        let stopped = path[path.len() - 1 - cut];
        self.at = if routed { stopped } else { self.start };
        // 0x00A4D80B to 0x00A4D866: a leg that reached its end, or the route's last, resets the count, and the last (or
        // the one leg of a walk with no route nodes) ends the search; one short of its end otherwise counts, and two in
        // a row give up (the flag at +1 set with the count over 1).
        let mut ending = None;
        if !reached && !last {
            self.failed += 1;
            if self.failed > 1 {
                ending = Some(false);
            }
        } else {
            self.failed = 0;
            if last || !routed {
                ending = Some(reached);
            }
        }
        // The cells walked, ending with the leg's end where the search ends (the goal's, or the kept node's it gave up
        // at).
        #[cfg(test)]
        {
            self.cells.extend_from_slice(appended);
            if ending.is_some() {
                self.cells.push(end);
            }
        }
        // The exact start leads the first leg's points (0x00A4D764, the path empty), the exact goal follows the last
        // leg once smoothed (0x00A4D86C, only where the leg reached it). An ending short of the goal adds no point: the
        // path ends with the last cell AppendCellPath appended, the end cell (V[0]) never among them.
        let first_point = was_first.then(|| {
            self.ends
                .map_or_else(|| grid.centre(self.start.0, self.start.1), |e| on_ground(e.0))
        });
        let (goal_point, trailing_cell_goal) = match self.ends {
            Some(e) if ending == Some(true) => (Some(on_ground(e.1)), None),
            // A search with no exact ends (the tests' cell searches): the goal cell's middle, smoothed with the leg.
            None if ending == Some(true) => (None, Some(grid.centre(end.0, end.1))),
            _ => (None, None),
        };
        let new_points = first_point
            .into_iter()
            .chain(appended.iter().map(|&(r, c)| grid.cell_position(r, c)))
            .chain(trailing_cell_goal);
        self.smoother.leg(grid, new_points, goal_point);
        self.done = ending;
        Slice::Partial
    }
}

impl WalkGrid {
    /// RequestPath's search (0x00A4E1B0 and 0x00A4D1F0) between two cells, its driver's calls run to the end: the
    /// coarse plan, then the legs and the smoothing passes one a call, as [`Driver::step`] says (lib-agent-2's pf3
    /// section 2).
    #[cfg(test)]
    pub fn search_route(&self, start: (i32, i32), goal: (i32, i32), m: Mover) -> Option<Found> {
        let mut driver = Driver::new(start, goal, None, m, true);
        let mut first_leg = 0;
        loop {
            let slice = driver.step(self, m, None, false);
            if first_leg == 0 && slice != Slice::Searching {
                first_leg = driver.calls;
            }
            let (cells, complete, barred) = match slice {
                Slice::NoPath => return None,
                Slice::Barred(cell) => (driver.cells, false, Some(cell)),
                Slice::Done { complete } => (driver.cells, complete, None),
                // A cell search has no exact ends to walk straight between ([`Driver::new`] with none).
                Slice::Straight => (vec![start, goal], true, None),
                Slice::Searching | Slice::Partial => continue,
            };
            return Some(Found {
                cells,
                complete,
                barred,
                calls: driver.calls,
                first_leg,
            });
        }
    }

    /// How many cells short of a leg's end the commit stops (0x00A4D4A5 to 0x00A4D4CB): 0 unless the turn from the leg
    /// (its start to its end) to the next entrance is sharp ([`corner_is_sharp`], 0x00A4C140); then the run of cells
    /// at the leg's end that are in its end's block, halved, and halved again if the angle at the end is obtuse
    /// (0x00A4BAA0). `path` is start-first.
    pub(crate) fn corner_cut(&self, path: &[(i32, i32)], next: (i32, i32)) -> usize {
        let (p1, p2) = (path[0], path[path.len() - 1]);
        if !corner_is_sharp(p1, p2, next) {
            return 0;
        }
        let block = self.block_of(p2.0, p2.1).map(|b| b.0);
        let mut cut = 0;
        for (k, &(r, c)) in path.iter().rev().enumerate().skip(1) {
            if self.block_of(r, c).map(|b| b.0) != block {
                break;
            }
            cut = k;
        }
        cut >>= 1;
        if corner_is_obtuse(p1, p2, next) {
            cut >>= 1;
        }
        cut
    }
}

/// The cells `Pathfinding::Pathfinder::AppendCellPath` (0x00A4C630) appends of a leg's fine path, here start first (the
/// exe's vector is goal first and read from its end, 0x00A4C69E): from the start on, stopping `cut` cells short of the
/// leg's end, so the cell the commit stops at (the next leg's start) and those after it are not appended (the unsigned
/// `i < size - 1 - cut`, 0x00A4C693). `first_leg` (RunLeg's 1 at 0x00A4D789, after it has added the exact start; 0 at
/// 0x00A4D7DB) skips the start cell; a later leg's start is the cell the last commit stopped at, not yet appended. Each
/// cell goes in at [`WalkGrid::cell_position`].
pub fn append_cell_path(path: &[(i32, i32)], cut: usize, first_leg: bool) -> &[(i32, i32)] {
    let committed = path.len().saturating_sub(1 + cut);
    let skip = usize::from(first_leg);
    if committed > skip { &path[skip..committed] } else { &[] }
}

/// Whether the turn at `p2` is sharp, that is, IsGentleTurn (0x00A4C140) returns 0 (the caller, 0x00A4D57D, then cuts
/// the corner): the squared difference of the two unit rays out of `p2`, to `p1` and to `p3`, is 1.0 or more (the float
/// at 0x00ADDC94, or unordered), the angle between the rays 60 degrees or more. Cells are (row, column); the exe's
/// first argument of each point is its column.
pub(crate) fn corner_is_sharp(p1: (i32, i32), p2: (i32, i32), p3: (i32, i32)) -> bool {
    let ray = |to: (i32, i32)| Vec2::normalized(Vec2::new((to.1 - p2.1) as f32, (to.0 - p2.0) as f32));
    // A NaN is not gentle either (the exe's TEST AH,5 at 0x00A4C286).
    let squared = (ray(p1) - ray(p3)).length_squared();
    squared >= 1.0 || squared.is_nan()
}

/// A search's outcome ([`WalkGrid::search_route`]).
#[derive(Debug)]
#[cfg(test)]
pub struct Found {
    /// The cells walked, the start first; the last is the goal's where `complete`, else where the search gave up.
    pub cells: Vec<(i32, i32)>,
    /// Whether the goal was reached.
    pub complete: bool,
    /// The answer 6: the kind 7 cell (a shut door's) nearest the end of a stretch's path, no path then.
    pub barred: Option<(i32, i32)>,
    /// The driver's calls (0x00A4E1B0's counter, +0x24) up to the answer: for the answer 6 the call of the leg that
    /// gave it (0x00A4D1F0, one leg a call), the setup's calls before it (the super A* the first where there is one,
    /// the first level's plan the next; none where both ends are in one node, the answer 7's legs starting at once).
    pub calls: usize,
    /// The driver's call on which the first leg ran (0 where none did): the first answer that is not 4, a path's
    /// first walk (the leg's 3, 0x00A4D1F0) or the 6 of a door on the first leg.
    pub first_leg: usize,
}
