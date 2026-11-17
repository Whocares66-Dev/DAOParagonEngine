//! `Pathfinding::Pathfinder`: the straight walk, the A* machines, the setup and the driver's slices.

use crate::ai::movement::path_search::EngineHeap;
use crate::ai::movement::path_search::HeapItem;
use crate::ai::movement::path_search::HeapState;
use crate::ai::movement::path_search::Mover;
use crate::ai::movement::path_search::corner_is_obtuse;
use crate::ai::movement::path_search::pushed_g2;
use crate::ai::movement::path_search::relaxed_g2;
use crate::ai::pathfinding::grid::STEP_HEIGHT;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::ai::pathfinding::stopwatch::Clock;
use crate::ai::pathfinding::stopwatch::Stopwatch;
use crate::math::Vec2;
use crate::math::Vec3;
use std::collections::HashMap;

/// The A*'s weight on the estimate, the double at 0xAFEBC0 (`AbstractSearch::PushOpenNode` 0x00A53394): 1.2000000476837158,
/// the float 1.2 widened, not the double nearest 1.2.
const ESTIMATE_WEIGHT: f64 = 1.2f32 as f64;

/// A second-level route of more than this many nodes confines the first level to its corridor: `Pathfinder::Setup`
/// (0x00A4D8E0) compares the route's length with 5 (0x00A4DBBB) before it calls SetRouteMask (0x00A464D0, at 0x00A4DBC5).
const SUPER_MASK_OVER: usize = 5;

/// A second-level route of more than this many nodes is planned to its middle node only (FindChildEntrance 0x00A4A080):
/// `Pathfinder::Setup` compares the route's length with 25 (0x00A4DBD1), as `Pathfinder::Step` does (0x00A4E2BA).
const SUPER_MIDPOINT_OVER: usize = 25;

/// The direction code of the fine search's start word: 4, "no step" (`3 dx + dy + 4` of no step; the start's word made at
/// 0x00A55680, `OR EAX, 0xFFFE8000` then `SHL EAX, 0xD` setting bit 28 of the code's bits 26 to 29).
const NO_STEP: u8 = 4;

/// The direction code of the (-1, -1) step, 0, which the push never charges a turn into or out of (0x00A5534D to
/// 0x00A55369 test both codes against 0).
const UNCHARGED_STEP: u8 = 0;

/// Whether the fine search's push (0x00A552E0) charges the 1.0 of a change of direction for a step of code `step` out of a
/// node reached by a step of code `parent`: the codes differ and neither is [`UNCHARGED_STEP`].
fn turns(step: u8, parent: u8) -> bool {
    step != parent && step != UNCHARGED_STEP && parent != UNCHARGED_STEP
}

/// The middle of a route is its index over 2 (the route goal-first, 0x00A4D8E0).
const ROUTE_HALVES: usize = 2;

/// The driver call (RequestPath's slice, 0x00A4E1B0's counter) on which a long route's second half is planned
/// (0x00A4DDA0, lib-agent-2's pf3 section 2c): the 10th, when the super route has more than `SUPER_MIDPOINT_OVER` nodes.
/// The driver adds 1 to the counter (+0x24) first thing on every call, so calls 1 and 2 are the setup's (the super A*,
/// the first level) and the test is taken on the call where it equals 10, after the setup and before any other step
/// (0x00A4E1B0, DAOLib dev/PATHFINDING.md section 10). A call after the setup is a leg only where 0x00A4C520 answers
/// false (the path has at most 1 point beyond +0x44 and is not done), else a smoothing step ([`crate::ai::movement::walksmooth`]).
const REPLAN_CALL: usize = 10;

impl WalkGrid {
    /// The straight-walk test (0x00A4BB80 through 0x00A46710/0x00A46760, flags 0 and 0; DAOLib
    /// dev/PATHFINDING.md section 3). Samples at t = 0, step, ... while t <= 1, the step half a cell of the
    /// segment's length (the end itself is a sample only if t lands on it); a sample's cell is
    /// trunc((v - padding - base) / cell + 0.5) (0x00A49410 for y, 0x00A49440 for x, the padding the grid's own AreaGridCellPadding, +0x38).
    /// At each sample: the cell's placeable counter non-zero fails; blocked are kind 8 and up, 7, kind 6 for
    /// a class 0 mover and kind 5 for any other. A wide mover (size over one cell) fails on any blocked cell
    /// of the 3 by 3; a narrow one fails if its own cell is blocked, else counts each blocked neighbour by
    /// direction in nine counters zeroed once for the whole line (0x00A4BCD8). A height step over 0.5 m
    /// between the cells of consecutive samples fails. Once, after the last sample and only if some neighbour
    /// was blocked, the ring 0, 1, 2, 5, 8, 7, 6, 3 of the 3 by 3 (row major) is walked for 12 steps, and
    /// four directions in a row with a count of 0 fail (0x00A4BE5E to 0x00A4BEF3): walls on one side refuse
    /// the line, walls on both sides let it through.
    /// The ends are on one height (z 0 both): [`WalkGrid::direct_flagged`] takes them with their heights.
    pub fn direct(&self, from: Vec2, to: Vec2, m: Mover) -> bool {
        self.direct_flagged(from.extend(0.0), to.extend(0.0), m, false, false)
    }

    /// `Pathfinding::World::CanWalkStraight` (0x00A46710): the straight-walk test on the walk grid of the from location's
    /// area. `grid` is the one `AreaGridMap::Find` (0x00A486A0, CALL at 0x00A46721) gives for that area (`MOV EAX, [EDI + 0x20]`
    /// at 0x00A46717, EDI the first location; the goal is only passed on to the grid's test, 0x00A4673E): none
    /// answers false (0x00A46728 to 0x00A4674E); otherwise it is the grid the test runs on (stored at +0xDC, 0x00A46733)
    /// and the answer is [`WalkGrid::direct_flagged`]'s (0x00A4BB80) with the two flags as passed.
    pub fn can_walk_straight(
        grid: Option<&WalkGrid>,
        from: Vec3,
        to: Vec3,
        m: Mover,
        flag_a: bool,
        ignore_counter: bool,
    ) -> bool {
        grid.is_some_and(|g| g.direct_flagged(from, to, m, flag_a, ignore_counter))
    }

    /// [`WalkGrid::direct`] with the flags `Pathfinder::CanWalkStraight` (0x00A4BB80) takes after the points: `flag_a` lets a
    /// creature's stamp pass (kind 6 for class 0 and kind 5 for any other, 0x00A4BD78 and 0x00A4BD91) and `ignore_counter`
    /// leaves the placeable counter unasked (0x00A4BD2C). `CanWalkStraightInArea` (0x00A46760) from the look-ahead approach
    /// passes both.
    ///
    /// The step in t is half a cell over the line's length in three dimensions (`Vector3::Magnitude`'s sum of the whole
    /// difference, z too, 0x00A4BBDA-0x00A4BC08), while each sample moves half a cell along the line's unit on the ground
    /// (z cleared before `Vector3::Normalized`, 0x00A4BC76): a line that climbs takes more samples than its ground length
    /// holds, and they walk on past `to` by the difference.
    ///
    /// The mover is wide here when its personal space is over the cell: the size `CCObject::RequestPath` (0x0073EA80) leaves
    /// in the pathfinder before its own straight walk, and the one every caller outside a search slice gives.
    pub fn direct_flagged(&self, from: Vec3, to: Vec3, m: Mover, flag_a: bool, ignore_counter: bool) -> bool {
        self.straight_walk(from, to, m.class, m.size > self.cell, flag_a, ignore_counter)
    }

    /// The straight walk as a search slice asks it (flags 0 and 0): the driver's own of the ends (0x00A4E21A), the
    /// smoothing's collapse and corner cut. `Pathfinding::World::StepPath` (0x00A467A0) stores the follower's radius, the
    /// mover's stamp radius (0.6 of its personal space), as the pathfinder's size before the slice, so the mover is wide here
    /// only when that radius is over the cell ([`Mover::is_wide`]): a creature of personal space between one cell and
    /// 1 / 0.6 cells is wide to RequestPath's straight walk ([`Self::direct_flagged`]) and narrow to the slice's.
    pub fn direct_in_search(&self, from: Vec3, to: Vec3, m: Mover) -> bool {
        self.straight_walk(from, to, m.class, m.is_wide(self.cell), false, false)
    }

    /// `Pathfinding::Pathfinder::CanWalkStraight` (0x00A4BB80) for a mover of stamp class `class` and wideness `wide` (the
    /// pathfinder's size against the cell, 0x00A4BC2D): see [`Self::direct_flagged`].
    fn straight_walk(&self, from: Vec3, to: Vec3, class: u8, wide: bool, flag_a: bool, ignore_counter: bool) -> bool {
        const RING: [usize; 8] = [0, 1, 2, 5, 8, 7, 6, 3];
        let blocked = |r: i32, c: i32| {
            let kind = self.kind(r, c);
            kind >= 8 || kind == 7 || (!flag_a && ((kind == 6 && class == 0) || (kind == 5 && class != 0)))
        };
        let length = (to - from).length();
        let step = if length > 0.0 { self.cell * 0.5 / length } else { 2.0 };
        let mut counts = [0u32; 9];
        // The cell of the sample before: the first sample's own at the start (0x00A4BCC8, 0x00A4BCD0), then the last
        // sample's (0x00A4BE1B, 0x00A4BE1F).
        let mut previous: Option<(i32, i32)> = None;
        // The samples: the start, then the point moved each pass by half a cell along the unit of the line on the ground
        // (`Vector3::Normalized` 0x00451A30 at 0x00A4BC7C, scaled at 0x00A4BC90 to 0x00A4BCA7, added at 0x00A4BE15).
        let stride = (to - from).xy().normalized() * (self.cell * 0.5);
        let mut at = from.xy();
        let mut t = 0.0f32;
        while t <= 1.0 {
            let p = at;
            at += stride;
            t += step;
            // A negative cell is taken as 0 (0x00A49410, 0x00A49440: DAOLib LY08, two readings).
            let (r, c) = self.point_cell(p);
            if !ignore_counter && self.placeable_counter(r, c) != 0 {
                return false;
            }
            // `CellHeightDifference` of the sample before's cell and this one's (0x00A4BDF1), more than 0.5 failing
            // (0x00A4BDF6-0x00A4BE01): off the grid or on a grid with no heights, every sample fails.
            if self.height_difference(previous.unwrap_or((r, c)), (r, c)) > STEP_HEIGHT {
                return false;
            }
            previous = Some((r, c));
            for dr in -1..=1 {
                for dc in -1..=1 {
                    if blocked(r + dr, c + dc) {
                        if wide || (dr == 0 && dc == 0) {
                            return false;
                        }
                        counts[((dr + 1) * 3 + dc + 1) as usize] += 1;
                    }
                }
            }
        }
        if counts.iter().any(|&n| n > 0) {
            let mut run = 0;
            for step in 0..12 {
                run = if counts[RING[step % 8]] > 0 { 0 } else { run + 1 };
                if run >= 4 {
                    return false;
                }
            }
        }
        true
    }

    /// The cells of the cheapest walk from one cell to another by the fine search's rules, the
    /// start's and the goal's included; none if there is none (the coarse level's 8 for an end of kind
    /// 9 or more: nothing can step from a 9 or onto one).
    #[cfg(test)]
    pub fn search(&self, start: (i32, i32), goal: (i32, i32), m: Mover) -> Option<Vec<(i32, i32)>> {
        self.fine_search(start, goal, m, true)
            .filter(|(_, complete)| *complete)
            .map(|(cells, _)| cells)
    }

    /// [`WalkGrid::search`], and where the goal cannot be reached the cells to the nearest one that can: the fine search
    /// (0x00A555B0) ends a failed search by building its path from the best node it kept (read: the path is built from
    /// a node kept at the end, and 0x00A4D1F0 walks it, counting the failure, instead of answering 5). That node is the
    /// pushed node of the smallest heuristic, the first found among equals (lib-agent-2): the search starts with the
    /// start kept (0x00A555F1, its heuristic from the cost object's slot +8, 0x00A555FD); each node the neighbour-add
    /// pushes (0x00A552E0, sibling 0x00A55480) has the same heuristic taken (0x00A5531C) and replaces the kept node only
    /// when strictly smaller (0x00A55452-0x00A55465); on failure 0x00A54EF0 builds the path to it. The flag is whether
    /// the goal itself was reached. None for a start that is the best.
    ///
    /// The search is the engine's (lib-agent-2's pf3 section 3c):
    /// - a node is a dword: g and the heuristic each truncated to half a cell (bits 0 to 12 and 13 to 25), and the
    ///   direction code of the step that reached it (bits 26 to 29, `3 dx + dy + 4`: [`NO_STEP`] for the start, whose
    ///   word the search makes with code 4 at 0x00A55680, and [`UNCHARGED_STEP`] for the (-1, -1) step), so f is
    ///   `0.5 (g2 + h2)` (0x00A536A0);
    /// - **a change of direction costs 1.0** ([`turns`]): a step whose code differs from its parent's, neither being
    ///   [`UNCHARGED_STEP`], is charged one more (0x00A5534D to 0x00A55369), and the sum is truncated to half a cell as it
    ///   is stored; so the first step out of the start pays the turn unless it is the (-1, -1) step;
    /// - the open list is the engine's heap ([`EngineHeap`], 0x00A53700, 0x00A54B80, 0x00A54CD0); a node popped is
    ///   closed and never reopened (the node states 0x00A54B30: the pop 0x00A55160 clears bit 30 of the word, and the
    ///   loop does nothing on a closed node), an open one is relaxed (0x00A55480, its index found by 0x00A55280 and
    ///   sifted up by 0x00A54B80) only where its stored g (times 0.5) is strictly greater than the parent's g plus the
    ///   step's cost, writing the direction code and truncating g as the push does. **The relaxation adds no turn
    ///   cost**; the push's +1.0 (0x00A5534D) is the only one;
    /// - slot +8 (0x00A45AA0) is the octile distance in cells, the heuristic and the step's cost both (1 an orthogonal
    ///   step, 1.5 a diagonal); the neighbour order (0x00A461A0, which decides ties) is the one in the loop, and a
    ///   diagonal is taken only if both its orthogonal neighbours were accepted and neither is of kind 7
    ///   ([`WalkGrid::step_ok`] and the loop).
    pub(super) fn fine_search(
        &self,
        start: (i32, i32),
        goal: (i32, i32),
        m: Mover,
        penalties: bool,
    ) -> Option<(Vec<(i32, i32)>, bool)> {
        self.index(start.0, start.1)?;
        self.index(goal.0, goal.1)?;
        if start == goal {
            return Some((vec![start], true));
        }
        let count = (self.columns * self.rows) as usize;
        // g in half cells (the low field), the step code, the parent: by cell.
        let mut g2 = vec![0u16; count];
        let mut code = vec![UNCHARGED_STEP; count];
        let mut came: Vec<u32> = vec![u32::MAX; count];
        let mut open = EngineHeap::with_keys(count);
        let at = |r: i32, c: i32| (r * self.columns + c) as usize;
        code[at(start.0, start.1)] = NO_STEP;
        let estimate = |r: i32, c: i32| {
            let (dr, dc) = ((r - goal.0).abs() as f32, (c - goal.1).abs() as f32);
            dr.max(dc) + 0.5 * dr.min(dc)
        };
        // Truncated to half a cell, in a 13-bit field (0x00A552E0).
        let half = |v: f32| (v * 2.0).clamp(0.0, 4095.0) as u16;
        let start_estimate = estimate(start.0, start.1);
        open.push(HeapItem {
            f: 0.5 * f32::from(half(start_estimate)),
            g: 0.0,
            key: at(start.0, start.1),
        });
        let mut best = (start_estimate, start);
        let mut reached = false;
        let watch = Stopwatch::start(&self.clock, m.budget);
        'search: while let Some(top) = open.pop() {
            let (r, c) = ((top.key as i32) / self.columns, (top.key as i32) % self.columns);
            if (r, c) == goal {
                reached = true;
                break;
            }
            let here = f32::from(g2[top.key]) * 0.5;
            // GetSuccessors' order (0x00A461A0; the node word's high half is the column x, the low the row y):
            // (x+1, y), (x-1, y), (x, y+1), (x, y-1), then (x-1, y-1), (x+1, y-1), (x-1, y+1), (x+1, y+1). A cell here is
            // (row, column) with the row along y.
            for (dr, dc) in [(0, 1), (0, -1), (1, 0), (-1, 0), (-1, -1), (-1, 1), (1, -1), (1, 1)] {
                'neighbour: {
                    let (nr, nc) = (r + dr, c + dc);
                    if !self.step_ok((r, c), (nr, nc), m, penalties) {
                        break 'neighbour;
                    }
                    let next = at(nr, nc);
                    let state = open.state(next);
                    if state == HeapState::Closed {
                        break 'neighbour;
                    }
                    let step = ((3 * dc + dr + 4) & 15) as u8;
                    let cost = here + self.step_cost((nr, nc), dr != 0 && dc != 0, m, penalties, goal);
                    // The push (0x00A552E0) adds the turn's 1.0; the relaxation of an open node (0x00A55480) does not, and
                    // acts only where the node's stored g (times 0.5) is strictly greater than that sum.
                    let low = if state == HeapState::Open {
                        let Some(low) = relaxed_g2(g2[next], cost) else {
                            break 'neighbour;
                        };
                        low
                    } else {
                        pushed_g2(cost, turns(step, code[top.key]))
                    };
                    (g2[next], code[next], came[next]) = (low, step, top.key as u32);
                    let h = estimate(nr, nc);
                    let item = HeapItem {
                        f: 0.5 * f32::from(low + half(h)),
                        g: 0.5 * f32::from(low),
                        key: next,
                    };
                    if state == HeapState::Open {
                        open.relax(item);
                    } else {
                        open.push(item);
                        // The kept node, replaced on a push only by a strictly smaller heuristic (0x00A55452-0x00A55465).
                        if h < best.0 {
                            best = (h, (nr, nc));
                        }
                    }
                }
                // After each neighbour the environment's slot +0x10 asks the stopwatch (0x00A555B0): out of time, the
                // leg fails at the node it kept.
                if watch.out(&self.clock) {
                    break 'search;
                }
            }
        }
        let end = if reached { goal } else { best.1 };
        let mut cells = vec![end];
        let mut i = at(end.0, end.1);
        while came[i] != u32::MAX {
            i = came[i] as usize;
            cells.push(((i as i32) / self.columns, (i as i32) % self.columns));
        }
        cells.reverse();
        Some((cells, reached))
    }

    /// The second level's route between two super nodes (0x00A4D8E0 over MapSuperAbstractionSearchEnvironment, vtable
    /// 0xB592CC, with the generic A* 0x00A53440): a step costs the octile distance in cells (the diagonal the
    /// square root of two, the double 0xB55040, not the fine level's 1.5) between the nodes' places with
    /// [`Self::coarse_penalty`] (the side twice `SuperBlockCells`, 0x00A49CB0, without the neighbour scan), and the A* weighs the estimate,
    /// the same distance to the goal: f = g + 1.2 h (0x00A53394, the double 0xAFEBC0). A second-level entrance's place
    /// is its own cell; the start's and goal's nodes are the entrances of their parent blocks with their places
    /// overwritten for the search (0x00A4A8E0, undone by 0x00A4A3B0, pf3 section 1): no node or edge is added, the place
    /// byte takes the real cell in sixteenths of the super block ([`Self::super_place`]), and the estimate is to the
    /// goal's place so moved.
    pub(super) fn super_route(
        &self,
        from: (u32, u8),
        to: (u32, u8),
        start: (i32, i32),
        goal: (i32, i32),
        m: Mover,
    ) -> Option<Vec<(u32, u8)>> {
        let second = self.levels.get(1)?;
        let (start, goal) = (self.super_place(from.0, start), self.super_place(to.0, goal));
        let place = |n: (u32, u8)| {
            if n == from {
                start
            } else if n == to {
                goal
            } else {
                self.super_entrance_cell(n.0, n.1)
            }
        };
        coarse_astar(
            from,
            to,
            |n| second.blocks[n.0 as usize][n.1 as usize].edges.clone(),
            |a, b| self.map_super_abstraction_cost(place(a), place(b), b == to),
            |n| Self::octile(place(n), goal),
            m.budget,
            &self.clock,
        )
    }

    /// The first level's A* (0x00A53440 over MapAbstractionSearchEnvironment) between two nodes, `from_cell` and
    /// `to_cell` the cells the engine has overwritten their places with for the search (0x00A4A840, undone by
    /// 0x00A4A260; a node not overwritten is at its entrance's own cell), `mask` the route mask's words it keeps to
    /// ([`Self::set_route_mask`]; the successor function, [`Self::get_successors`], drops a neighbour whose parent
    /// entrance's bit is not set). A step costs [`Self::map_abstraction_cost`] (slot 2, 0x00A457E0); the estimate is the
    /// octile distance to the goal's cell. The route's nodes, the start first.
    ///
    /// `wide` is the environment's byte +4, which the step's neighbour scan reads (0x00A45955). The constructor
    /// (0x00A45E40) clears it (0x00A45E65), and only Setup (0x00A4D8E0) copies in the path's wide flag +0x8D
    /// (0x00A4D950). ReplanLongRoute (0x00A4DDA0) leaves it clear, so its search treats every mover as narrow.
    fn first_level_route(
        &self,
        from: (u32, u8),
        to: (u32, u8),
        from_cell: (i32, i32),
        to_cell: (i32, i32),
        mask: Option<&HashMap<u32, u32>>,
        m: Mover,
        wide: bool,
    ) -> Option<Vec<(u32, u8)>> {
        self.levels.first()?;
        // The byte clear: no size is wide ([`Mover::is_wide`]); the step's cost reads the mover for nothing else, and
        // the search keeps its budget.
        let m = if wide { m } else { Mover { size: 0.0, ..m } };
        let place = |n: (u32, u8)| -> (i32, i32) {
            if n == from {
                from_cell
            } else if n == to {
                to_cell
            } else {
                self.node_cell(n)
            }
        };
        coarse_astar(
            from,
            to,
            |n| self.get_successors(n, mask),
            |a, b| self.map_abstraction_cost(place(a), place(b), b.0, b == to, m),
            |n| Self::octile(place(n), to_cell),
            m.budget,
            &self.clock,
        )
    }

    /// The setup of a path between two cells (0x00A4D8E0, its first two calls; lib-agent-2's pf3 section 2b):
    ///
    /// - a cell's node is its block and its region ([`Self::region_of`]); none for an end is the answer 8 and the
    ///   same node for both ends the fine search alone (7);
    /// - on a grid of two levels where the ends' parents differ, the second level is searched first (call 1, section 10
    ///   of DAOLib's dev/PATHFINDING.md): no route is no path (5, with no fallback to a flat search); of more than 5
    ///   nodes it confines the first level to the entrances whose parents it passes (the mask, 0x00A464D0);
    /// - of 26 nodes or more the first level plans to the entrance under the route's middle node only
    ///   (`route[n / 2]` of the engine's goal-first route, 0x00A4A080), the start keeping its entrance's own place
    ///   (0x00A4A840 is not called then); the rest is [`Self::replan`]'s. Shorter, the first level plans to the goal,
    ///   both ends' places overwritten by their cells.
    #[cfg(test)]
    fn plan(&self, start: (i32, i32), goal: (i32, i32), m: Mover) -> Planned {
        let Some((from, to)) = self.end_nodes(start, goal) else {
            return Planned::Nowhere;
        };
        if from == to {
            return Planned::Same;
        }
        let supers = match self.super_setup(from, to, start, goal, m) {
            Some(None) => return Planned::Nowhere,
            Some(Some(route)) => route,
            None => Vec::new(),
        };
        match self.first_setup(from, to, start, goal, &supers, m) {
            Some(nodes) => Planned::Route(Plan { nodes, supers }),
            None => Planned::Nowhere,
        }
    }

    /// The ends' first-level nodes, their blocks and regions (0x00A4D8E0's head): none for an end with none (the answer 8).
    fn end_nodes(&self, start: (i32, i32), goal: (i32, i32)) -> Option<((u32, u8), (u32, u8))> {
        let ((sb, _), (gb, _)) = (self.block_of(start.0, start.1)?, self.block_of(goal.0, goal.1)?);
        let (sr, gr) = (self.region_of(start.0, start.1)?, self.region_of(goal.0, goal.1)?);
        Some(((sb, sr as u8), (gb, gr as u8)))
    }

    /// The setup's super A* (0x00A4D8E0 on a two-level grid whose ends' parents differ, with no super route yet): a call
    /// of its own, answering 4 with the route (the active byte left clear) or 5 with none. None where there is no
    /// second-level search to make (one level, or the same parent).
    fn super_setup(
        &self,
        from: (u32, u8),
        to: (u32, u8),
        start: (i32, i32),
        goal: (i32, i32),
        m: Mover,
    ) -> Option<Option<Vec<(u32, u8)>>> {
        let (a, b) = (self.super_node(from)?, self.super_node(to)?);
        (a != b).then(|| self.super_route(a, b, start, goal, m))
    }

    /// The setup's first-level A* over the super route made (0x00A4D8E0's other branch, a call of its own): the route's
    /// nodes, start first; none is the answer 5. A super route of more than 5 nodes masks the first level to its corridor;
    /// of 26 or more the plan is to the entrance under its middle node, the start keeping its entrance's own place.
    fn first_setup(
        &self,
        from: (u32, u8),
        to: (u32, u8),
        start: (i32, i32),
        goal: (i32, i32),
        supers: &[(u32, u8)],
        m: Mover,
    ) -> Option<Vec<(u32, u8)>> {
        let mask = (supers.len() > SUPER_MASK_OVER).then(|| Self::set_route_mask(supers));
        let (to, from_cell, to_cell) = if supers.len() > SUPER_MIDPOINT_OVER {
            // The engine's route is goal-first: its index n / 2 is, in the start-first order kept here, n - 1 - n / 2.
            let middle = self.find_child_entrance(supers[supers.len() - 1 - supers.len() / ROUTE_HALVES], to.0)?;
            (middle, self.node_cell(from), self.node_cell(middle))
        } else {
            // Both ends' places overwritten by their cells (0x00A4A840).
            (
                to,
                self.override_entrance_place(from.0, start)?,
                self.override_entrance_place(to.0, goal)?,
            )
        };
        // Setup's environment carries the path's wide flag (0x00A4D950).
        self.first_level_route(from, to, from_cell, to_cell, mask.as_ref(), m, true)
    }

    /// The rest of a long route (0x00A4DDA0, run on the driver's 10th call when the super route has 26 nodes or
    /// more; pf3 section 2c): the last two nodes of the half route are dropped, the first level plans again from the
    /// new tail to the goal's node with the goal's place overwritten by its cell (the tail keeps its entrance's), kept
    /// to the super nodes between the tail's parent and the goal, and what it finds is appended without the node that
    /// joins; a plan that fails appends nothing.
    ///
    /// Its answer (`ReplanLongRoute` 0x00A4DDA0): 4 once planned, whether or not the search found the rest (its result is
    /// not tested); 8 for a goal with no region, before anything is dropped; 5 for a goal with no block, after the two
    /// nodes are dropped. True for the 4.
    fn replan(&self, nodes: &mut Vec<(u32, u8)>, supers: &[(u32, u8)], goal: (i32, i32), m: Mover) -> bool {
        let Some(gr) = self.region_of(goal.0, goal.1) else {
            return false;
        };
        let block = self.block_of(goal.0, goal.1).map(|(b, _)| b);
        nodes.pop();
        nodes.pop();
        let Some(gb) = block else {
            return false;
        };
        // The engine takes the half route's back() with no test; a route of 26 super nodes or more leaves it nodes.
        let Some(&tail) = nodes.last() else {
            return true;
        };
        // The super route in the order the engine keeps it, goal-first, up to the tail's parent; ours is start-first.
        let corridor = match self.super_node(tail).and_then(|s| supers.iter().position(|n| *n == s)) {
            Some(k) => Self::set_route_mask(&supers[k..]),
            None => Self::set_route_mask(supers),
        };
        let to = (gb, gr as u8);
        // The goal's place overwritten by its cell (0x00A4A840), the tail at its entrance's own. The environment's wide
        // byte is left as its constructor set it (0x00A45E40: clear), so the search is a narrow mover's.
        let goal_place = self.override_entrance_place(gb, goal).unwrap_or(goal);
        if let Some(rest) =
            self.first_level_route(tail, to, self.node_cell(tail), goal_place, Some(&corridor), m, false)
        {
            for node in rest {
                if nodes.last() != Some(&node) {
                    nodes.push(node);
                }
            }
        }
        true
    }

    /// The coarse route between two cells as cells (see [`Self::plan`]): a cell for each node, the start's and
    /// goal's own cells for the first and the last where the plan is to the goal.
    #[cfg(test)]
    pub(crate) fn coarse_route(&self, start: (i32, i32), goal: (i32, i32)) -> Coarse {
        match self.plan(start, goal, Mover::default()) {
            Planned::Nowhere => Coarse::Nowhere,
            Planned::Same => Coarse::Same,
            Planned::Route(plan) => {
                let midway = plan.supers.len() > SUPER_MIDPOINT_OVER;
                let last = plan.nodes.len() - 1;
                let cells = plan
                    .nodes
                    .iter()
                    .enumerate()
                    .map(|(i, &n)| match i {
                        0 if !midway => start,
                        i if i == last && !midway => goal,
                        _ => self.node_cell(n),
                    })
                    .collect();
                if midway {
                    Coarse::Midway(cells)
                } else {
                    Coarse::Route(cells)
                }
            }
        }
    }

    /// RequestPath's search (0x00A4E1B0 and 0x00A4D1F0) between two cells, its driver's calls run to the end: the coarse
    /// plan, then the legs and the smoothing passes one a call, as [`Driver::step`] says (lib-agent-2's pf3 section 2).
    #[cfg(test)]
    pub fn search_route(&self, start: (i32, i32), goal: (i32, i32), m: Mover) -> Option<Found> {
        let mut driver = Driver::new(start, goal, None, m, true);
        let mut first_leg = 0;
        loop {
            let slice = driver.step(self, m, None, false);
            if first_leg == 0 && slice != Slice::Searching {
                first_leg = driver.calls;
            }
            match slice {
                Slice::NoPath => return None,
                Slice::Barred(cell) => {
                    return Some(Found {
                        cells: driver.cells,
                        complete: false,
                        barred: Some(cell),
                        calls: driver.calls,
                        first_leg,
                    });
                }
                Slice::Done { complete } => {
                    return Some(Found {
                        cells: driver.cells,
                        complete,
                        barred: None,
                        calls: driver.calls,
                        first_leg,
                    });
                }
                // A cell search has no exact ends to walk straight between ([`Driver::new`] with none).
                Slice::Straight => {
                    return Some(Found {
                        cells: vec![start, goal],
                        complete: true,
                        barred: None,
                        calls: driver.calls,
                        first_leg,
                    });
                }
                Slice::Searching | Slice::Partial => {}
            }
        }
    }

    /// How many cells short of a leg's end the commit stops (0x00A4D4A5 to 0x00A4D4CB): 0 unless the turn from the leg
    /// (its start to its end) to the next entrance is sharp ([`corner_is_sharp`], 0x00A4C140); then the run of cells
    /// at the leg's end that are in its end's block, halved, and halved again if the angle at the end is obtuse
    /// (0x00A4BAA0). `path` is start-first.
    fn corner_cut(&self, path: &[(i32, i32)], next: (i32, i32)) -> usize {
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

/// What one call of the search's driver answers (`Pathfinding::Pathfinder::Step` 0x00A4E1B0).
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Slice {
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

/// The driver's state between its calls (the path record at MovementPath +0x14 and the search's output points): the setup's
/// routes, the call counter, the legs' place along the route and the smoothing's window. One call is one step
/// ([`Driver::step`]), as RequestPath makes one a call ([`WalkGrid::request`]).
#[derive(Clone, Debug)]
pub(super) struct Driver {
    start: (i32, i32),
    goal: (i32, i32),
    /// The exact ends, which the path starts and (reached) ends with.
    ends: Option<(Vec2, Vec2)>,
    /// P+0x24: the calls so far, counted first thing on each (0x00A4E1C9).
    calls: usize,
    /// P+0: the setup's active byte, set by the first level's plan (0x00A4DD2F) or by one region for both ends (7,
    /// 0x00A4DA71); the super A* leaves it clear.
    pub(super) active: bool,
    /// P+0x14: the second level's route, start first; empty where it was not searched.
    pub(super) supers: Vec<(u32, u8)>,
    /// P+4: the first level's route, start first.
    nodes: Vec<(u32, u8)>,
    /// The cells walked, the start first.
    cells: Vec<(i32, i32)>,
    /// The output points and the smoothing's window.
    pub(super) smoother: crate::ai::movement::walksmooth::Smoother,
    /// Whether the last leg has been made, and whether it reached the goal.
    done: Option<bool>,
    /// P+0x28: the cell the next leg starts from; P+0x2C: the index of the node it was last aimed at; P+0x48: the failed
    /// legs in a row.
    at: (i32, i32),
    index: usize,
    failed: u32,
}

impl Driver {
    pub(super) fn new(start: (i32, i32), goal: (i32, i32), ends: Option<(Vec2, Vec2)>, m: Mover, smooth: bool) -> Self {
        Self {
            start,
            goal,
            ends,
            calls: 0,
            active: false,
            supers: Vec::new(),
            nodes: Vec::new(),
            cells: vec![start],
            smoother: crate::ai::movement::walksmooth::Smoother::new(m, smooth),
            done: None,
            at: start,
            index: 0,
            failed: 0,
        }
    }

    /// One call of the driver (0x00A4E1B0 and the leg 0x00A4D1F0), as the engine runs them (lib-agent-2's pf3 section 2):
    ///
    /// - The counter goes up first; a done path whose passes have settled answers 1 (`IsSmoothingDone` 0x00A4C4A0), a
    ///   done one not yet settled goes on like any other call and takes a pass, or answers 3 with none to make.
    /// - While the active byte is clear the setup runs ([`WalkGrid::super_setup`], [`WalkGrid::first_setup`], a call
    ///   each, 4), W.44 zeroed before it (0x00A4E287); both ends in one region of a block (or a grid with no coarse
    ///   level) is the fine search alone, whose leg runs in the same call (7).
    /// - While the active byte is clear the ends' straight walk comes first (0x00A4E21A, flags 0 and 0,
    ///   [`WalkGrid::direct_in_search`]): passing, the path is cleared and made the two ends and the call answers 1
    ///   ([`Slice::Straight`]). RequestPath has asked the same ends before the driver with the mover's personal space
    ///   ([`WalkGrid::request`]); this one judges wideness by the stamp radius, so a mover wide to the first and narrow to
    ///   the second walks straight from here. The second test of the active byte (0x00A4E27E) repeats the first, nothing
    ///   between them writing the byte.
    /// - On the [`REPLAN_CALL`]th call a long route's rest is planned ([`WalkGrid::replan`]), answering 4, 8 or 5.
    /// - Every pass answers 3 (`SmoothWindow` 0x00A4CE40, `CornerPass` 0x00A4D110, `CollapseTail` 0x00A4C5E0), and so does a
    ///   call of a done path with no pass to make.
    /// - A call after the setup is a leg only where the smoothing does not take it for a pass
    ///   ([`crate::ai::movement::walksmooth::Smoother::step`]).
    /// - A leg runs from where the last ended to the next route node's entrance cell, skipping a node on a cell of
    ///   kind 8 or more (0x00A4D1F0 steps the index on while the cell is over 7), and the last runs to the goal itself.
    /// - A leg that cannot reach its end ends at the node the fine search kept ([`WalkGrid::fine_search`]) and the
    ///   next leg starts from there; two legs in a row falling short end the whole search there, as found (the answer
    ///   1, "gave up part way": the count at the path's +0x48, its flag at +1). A last leg that falls short ends it
    ///   too. A leg that gets to its end resets the count. The leg after a failed one is searched with the cell
    ///   penalties off.
    /// - A leg whose path holds a cell of kind 7 is the answer 6, the barred cell the one nearest its end (see the
    ///   comment in the leg: 0x00A54EF0 keeps only that cell as the path and 0x00A4D1F0 answers 6 for it); it clears the
    ///   active byte.
    /// - **The corner commit** (0x00A4D4A5 to 0x00A4D4CB, 0x00A4C140, 0x00A4BAA0): a leg that reached its entrance with
    ///   another leg to follow past it commits only part of its path when the turn there is sharp (the squared
    ///   difference of the unit directions leg start to entrance, entrance to next entrance, 1.0 or more): the run of the
    ///   path's cells at its end that lie in the entrance's block, halved, and halved again if the angle at the entrance
    ///   is obtuse (run >> 2 over run >> 1, 0x00A4BAA0); the next leg starts at the cell where the commit stops, so it
    ///   rounds the corner. The three points are the leg's start and end and the next entrance's cell (0x00A4D1F0, which
    ///   calls 0x00A4C140 at 0x00A4D576 and 0x00A4BAA0 at 0x00A4D691).
    ///
    /// `follower` is the walker's next waypoint (the path's +0x88, `MovementPath::NextWaypoint` 0x00A625E0), which the call
    /// first takes into the smoothing's W.44 (`max`, 0x00A4E1B0's head); none for a search no walker follows, whose done
    /// path ends by [`crate::ai::movement::walksmooth::Smoother::is_settled_unfollowed`].
    pub(super) fn step(&mut self, grid: &WalkGrid, m: Mover, follower: Option<usize>, far: bool) -> Slice {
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
                && grid.direct_in_search(start.extend(0.0), goal.extend(0.0), m)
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
        let on_ground = |p: Vec2| p.extend(grid.ground(p));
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
        // The route's last node (RunLeg 0x00A4D1F0's `P+0x2C == count - 1`): a walk with no route nodes (both ends in one
        // region) has none, so its one leg is the goal's but its failure is not the last leg's end (0x00A4D7C8 counts it
        // a failed leg and returns 3 with the search still going).
        let routed = n > 0;
        let last = routed && self.index + 1 >= n;
        // An end off the grid (0x00A4D3C3 to 0x00A4D3ED) or an empty path (0x00A4D47E) clears the active byte and answers 5.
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
        // 0x00A4D1F0 then sees is kind 7 and answers 6 with, clearing the active byte. So a shut door's cell anywhere on a
        // leg's path, the start's included, bars the walk, the cell the one nearest the leg's end.
        if let Some(&barred) = path.iter().rev().find(|&&(r, c)| grid.is_door_cell(r, c)) {
            self.active = false;
            return Slice::Barred(barred);
        }
        // The commit stops `cut` cells short of the leg's end where the corner is sharp (V[cut] of the engine's
        // goal-first path is the next leg's start; V[cut + 1] and on are committed).
        let mut cut = 0;
        // 0x00A4D4A5 to 0x00A4D4B0 and 0x00A4D58A: the route has an element after the leg's (P+0x2C + 1 < count), which
        // may be the goal's own node: a leg to the last entrance before the goal commits by the corner too; not with the
        // far-goal byte set.
        if reached && self.index + 1 < n && !far {
            cut = grid.corner_cut(&path, grid.node_cell(self.nodes[self.index + 1]));
        }
        // The first leg is the one that finds the path with no point (`Path::GetPointCount` 0, 0x00A4D75B to 0x00A4D762).
        let was_first = self.smoother.points.is_empty();
        // The cells AppendCellPath appends, each at `CellPosition` (0x00A49B70).
        let appended = append_cell_path(&path, cut, was_first);
        // P+0x28: the cell the commit stops at (0x00A4D758). With no route nodes the next leg starts from the walk's own
        // start again (0x00A4D2E0 reads P+0x50), not from where the failed one stopped.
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
        // The cells walked, ending with the leg's end where the search ends (the goal's, or the kept node's it gave up at).
        self.cells.extend_from_slice(appended);
        if ending.is_some() {
            self.cells.push(end);
        }
        // The exact start leads the first leg's points (0x00A4D764, the path empty), the exact goal follows the last leg
        // once smoothed (0x00A4D86C, only where the leg reached it). An ending short of the goal adds no point: the path
        // ends with the last cell AppendCellPath appended, the end cell (V[0]) never among them.
        let mut new_points: Vec<Vec3> = Vec::new();
        if was_first {
            new_points.push(
                self.ends
                    .map_or_else(|| grid.centre(self.start.0, self.start.1), |e| on_ground(e.0)),
            );
        }
        new_points.extend(appended.iter().map(|&(r, c)| grid.cell_position(r, c)));
        let goal_point = match self.ends {
            Some(e) if ending == Some(true) => Some(on_ground(e.1)),
            // A search with no exact ends (the tests' cell searches): the goal cell's middle, smoothed with the leg.
            None if ending == Some(true) => {
                new_points.push(grid.centre(end.0, end.1));
                None
            }
            _ => None,
        };
        self.smoother.leg(grid, new_points, goal_point);
        self.done = ending;
        Slice::Partial
    }
}

/// The cells `Pathfinding::Pathfinder::AppendCellPath` (0x00A4C630) appends of a leg's fine path, here start first (the
/// exe's vector is goal first and read from its end, 0x00A4C69E): from the start on, stopping `cut` cells short of the
/// leg's end, so the cell the commit stops at (the next leg's start) and those after it are not appended (the
/// unsigned `i < size - 1 - cut`, 0x00A4C693). `first_leg` (RunLeg's 1 at 0x00A4D789, after it has added the exact start;
/// 0 at 0x00A4D7DB) skips the start cell; a later leg's start is the cell the last commit stopped at, not yet appended.
/// Each cell goes in at [`WalkGrid::cell_position`].
pub fn append_cell_path(path: &[(i32, i32)], cut: usize, first_leg: bool) -> &[(i32, i32)] {
    let committed = path.len().saturating_sub(1 + cut);
    let skip = usize::from(first_leg);
    if committed > skip { &path[skip..committed] } else { &[] }
}

/// The coarse level's plan for a walk (0x00A4D8E0's first two calls, [`WalkGrid::plan`]), for the tests.
#[cfg(test)]
enum Planned {
    /// No region for an end (the answer 8) or no route (5).
    Nowhere,
    /// Both ends in one region of one block (7, the fine search alone).
    Same,
    Route(Plan),
}

/// A first-level route and the second-level route it was planned over.
#[cfg(test)]
struct Plan {
    /// The first level's route, start first (to the entrance under the super route's middle node if that is 26 nodes
    /// or more): a node is a block and its region.
    nodes: Vec<(u32, u8)>,
    /// The second-level route, start first; empty where the second level was not searched.
    supers: Vec<(u32, u8)>,
}

/// What the coarse level says of a walk as cells, for the tests: no region or no route, one region, the route's cells,
/// or a long second-level route's plan to its middle.
#[cfg(test)]
#[derive(Debug)]
pub(crate) enum Coarse {
    Nowhere,
    Same,
    Route(Vec<(i32, i32)>),
    /// A long second-level route planned to its middle only: the cells to the entrance under that node.
    Midway(Vec<(i32, i32)>),
}

/// Whether the turn at `p2` is sharp, that is, IsGentleTurn (0x00A4C140) returns 0 (the caller, 0x00A4D57D, then cuts the
/// corner): the squared difference of the two unit rays out of `p2`, to `p1` and to `p3`, is 1.0 or more (the float at
/// 0x00ADDC94, or unordered), the angle between the rays 60 degrees or more. Cells are (row, column); the exe's
/// first argument of each point is its column.
fn corner_is_sharp(p1: (i32, i32), p2: (i32, i32), p3: (i32, i32)) -> bool {
    let ray = |to: (i32, i32)| Vec2::normalized(Vec2::new((to.1 - p2.1) as f32, (to.0 - p2.0) as f32));
    // A NaN is not gentle either (the exe's TEST AH,5 at 0x00A4C286).
    let squared = (ray(p1) - ray(p3)).length_squared();
    squared >= 1.0 || squared.is_nan()
}

/// The generic A* (0x00A53440, shared by the first level's environment and the second's): from a node to the goal
/// over `edges`, a step costing `step`, the estimate weighed by [`ESTIMATE_WEIGHT`].
/// The route's nodes, the start first (the engine's output is goal-first and its callers reverse it); the popped goal
/// ends it. The records are the engine's (0x00A52470): a node unseen is pushed, an open one relaxed only by a lower g,
/// a closed one skipped (no reopening). The start's f is its estimate unweighted. The order of the open list is
/// [`EngineHeap`]'s. The stopwatch is asked after each neighbour ([`Mover::budget`]): out, there is no route.
fn coarse_astar(
    from: (u32, u8),
    to: (u32, u8),
    edges: impl Fn((u32, u8)) -> Vec<(u32, u8)>,
    step: impl Fn((u32, u8), (u32, u8)) -> f32,
    estimate: impl Fn((u32, u8)) -> f32,
    budget: Option<f32>,
    clock: &Clock,
) -> Option<Vec<(u32, u8)>> {
    // The call's stopwatch (0x00A53440): out of time, the level has no route (5).
    let watch = Stopwatch::start(clock, budget);
    // Records by node: a dense key for the heap.
    let mut keys: HashMap<(u32, u8), usize> = HashMap::new();
    let mut nodes: Vec<(u32, u8)> = vec![from];
    let mut cost: Vec<f32> = vec![0.0];
    let mut parent: Vec<Option<usize>> = vec![None];
    keys.insert(from, 0);
    let mut open = EngineHeap::with_keys(0);
    open.push(HeapItem {
        f: estimate(from),
        g: 0.0,
        key: 0,
    });
    while let Some(top) = open.pop() {
        let node = nodes[top.key];
        if node == to {
            let mut route = vec![node];
            let mut at = top.key;
            while let Some(prev) = parent[at] {
                route.push(nodes[prev]);
                at = prev;
            }
            route.reverse();
            return Some(route);
        }
        let g = cost[top.key];
        for next in edges(node) {
            let g_next = g + step(node, next);
            let key = *keys.entry(next).or_insert_with(|| {
                nodes.push(next);
                cost.push(f32::INFINITY);
                parent.push(None);
                nodes.len() - 1
            });
            match open.state(key) {
                HeapState::Closed => {}
                // `AbstractSearch::RelaxOpenNode` (0x00A533C0): f lowered by the g saved, the parent noted.
                HeapState::Open => {
                    if open.relax_open_node(key, g_next) {
                        cost[key] = g_next;
                        parent[key] = Some(top.key);
                    }
                }
                HeapState::Unseen => {
                    cost[key] = g_next;
                    parent[key] = Some(top.key);
                    // `AbstractSearch::PushOpenNode` (0x00A53340): g is the parent's g plus the step's cost, stored as a
                    // float (0x00A5337A); f is the cost from the node to the goal (the same environment call, the goal's,
                    // 0x00A53392) times the weight plus that g, rounded to the float once as it is stored (0x00A5339F); the
                    // parent is noted (0x00A533A4) and the node pushed (`AStarSearch::HeapPush` 0x00A53200).
                    open.push(HeapItem {
                        f: (f64::from(g_next) + ESTIMATE_WEIGHT * f64::from(estimate(next))) as f32,
                        g: g_next,
                        key,
                    });
                }
            }
            // After each neighbour, the stopwatch.
            if watch.out(clock) {
                return None;
            }
        }
    }
    None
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ai::pathfinding::grid::KIND_DOOR;
    use crate::ai::pathfinding::grid::KIND_WALL;
    use crate::ai::pathfinding::map_abstraction::Entrance;
    use crate::ai::pathfinding::map_abstraction::GridLevel;
    use crate::ai::pathfinding::request_path::Answer;
    use crate::ai::pathfinding::request_path::PathSearch;
    use crate::ai::pathfinding::tests_support::WIDE_PADDING;
    use crate::ai::pathfinding::tests_support::block_at;
    use crate::ai::pathfinding::tests_support::grid;
    use crate::ai::pathfinding::tests_support::heighted;
    use crate::ai::pathfinding::tests_support::make;
    use crate::ai::pathfinding::tests_support::narrow_mover;
    use crate::ai::pathfinding::tests_support::row_of_blocks;
    use crate::ai::pathfinding::tests_support::strip;
    use crate::ai::pathfinding::tests_support::three_blocks;
    use crate::ai::pathfinding::tests_support::upper;
    use crate::ai::pathfinding::tests_support::wide_mover;
    use crate::random::Randoms;
    use std::sync::Arc;

    /// `Pathfinder::CanWalkStraight` (0x00A4BB80) asks `CellHeightDifference` (0x00A4BDF1) of each sample's cell against
    /// the one before, the first against itself, and fails over 0.5 m (0x00A4BDF6-0x00A4BE01): on a grid with no heights
    /// every straight walk fails, even a walk that does not leave its cell.
    #[test]
    fn can_walk_straight_0x00a4bb80_a_grid_without_heights_walks_nowhere() {
        let mut g = heighted(10, 10, vec![0; 100]);
        let (a, b) = (g.centre(5, 1).xy(), g.centre(5, 8).xy());
        assert!(g.direct(a, b, NARROW));
        assert!(g.direct(a, a, NARROW));
        g.heights = Arc::new(Vec::new());
        assert!(!g.direct(a, b, NARROW));
        assert!(!g.direct(a, a, NARROW), "the first sample against itself");
        assert!(!g.direct_flagged(a.extend(0.0), b.extend(0.0), NARROW, true, true));
    }

    /// `Pathfinder::CanWalkStraight` (0x00A4BB80): a rise of 0.5 m between neighbouring samples' cells is walked, a
    /// sixteenth more is not (FCOMP with 0x00B59324, `TEST AH,0x41`: only greater fails), and a drop is as a rise.
    #[test]
    fn can_walk_straight_0x00a4bb80_a_half_metre_rise_between_samples_is_walked_and_no_more() {
        let mut g = heighted(10, 10, vec![0; 100]);
        let (a, b) = (g.centre(5, 1).xy(), g.centre(5, 8).xy());
        let step_to = |g: &mut WalkGrid, sixteenths: i16| {
            let mut heights = vec![0; 100];
            for c in 5..10 {
                heights[5 * 10 + c] = sixteenths;
            }
            g.heights = Arc::new(heights);
        };
        step_to(&mut g, 8);
        assert!(g.direct(a, b, NARROW), "up 0.5 m");
        assert!(g.direct(b, a, NARROW), "down 0.5 m");
        step_to(&mut g, 9);
        assert!(!g.direct(a, b, NARROW), "up 9/16 m");
        assert!(!g.direct(b, a, NARROW), "down 9/16 m");
    }

    /// Fixture: a leg's fine path, start first: V[4] to V[0] of the exe's goal-first vector.
    const LEG: [(i32, i32); 5] = [(0, 0), (0, 1), (1, 2), (2, 2), (2, 3)];

    /// AppendCellPath (0x00A4C630) reads the goal-first vector from its end: the cells go in start first, in walking order.
    #[test]
    fn append_cell_path_0x00a4c630_appends_the_cells_start_first() {
        assert_eq!(append_cell_path(&LEG, 0, false), &LEG[..4]);
    }

    /// Each cell goes in at CellPosition (0x00A49B70, no trace): index times cell plus the grid's padding plus the base,
    /// at the cell's height; not the half-cell middle.
    #[test]
    fn append_cell_path_0x00a4c630_puts_each_cell_at_its_cell_position() {
        let mut g = make(vec![0u8; 100], 10);
        g.padding = WIDE_PADDING;
        g.base = Vec2::new(1.0, 1.0);
        let mut heights = vec![0i16; 100];
        heights[2 * 10 + 3] = 7;
        g.heights = Arc::new(heights);
        g.height_unit = 0.25;
        assert_eq!(g.cell_position(2, 3), Vec3::new(3.0, 2.5, 1.75));
        assert_ne!(g.cell_position(2, 3).xy(), g.centre(2, 3).xy());
        // Off the grid: the base corner.
        assert_eq!(g.cell_position(-1, 3), Vec3::new(1.0, 1.0, 0.0));
    }

    /// RunLeg passes 1 for the first leg (0x00A4D789), after adding the exact start: its start cell is skipped. A later
    /// leg (0 at 0x00A4D7DB) appends its start cell.
    #[test]
    fn append_cell_path_0x00a4c630_skips_the_start_cell_only_on_the_first_leg() {
        assert_eq!(append_cell_path(&LEG, 0, true), &LEG[1..4]);
        assert_eq!(append_cell_path(&LEG, 0, false)[0], LEG[0]);
    }

    /// `i < size - 1 - cut` (0x00A4C693): V[0] to V[cut], the leg's end back to where the commit stops, are not appended.
    #[test]
    fn append_cell_path_0x00a4c630_stops_cut_cells_short_of_the_legs_end() {
        assert_eq!(append_cell_path(&LEG, 2, false), &LEG[..2]);
        assert_eq!(append_cell_path(&LEG, 2, true), &LEG[1..2]);
        assert_eq!(append_cell_path(&LEG, 1, false), &LEG[..3]);
    }

    /// 0x00A4C695: nothing when size - 1 - cut is no more than the flag.
    #[test]
    fn append_cell_path_0x00a4c630_appends_nothing_when_the_cut_leaves_no_more_than_the_skipped_start() {
        assert!(append_cell_path(&LEG, 3, true).is_empty());
        assert!(append_cell_path(&LEG, 4, false).is_empty());
        assert!(append_cell_path(&LEG[..1], 0, false).is_empty());
        assert!(append_cell_path(&[], 0, true).is_empty());
        assert_eq!(append_cell_path(&LEG, 3, false), &LEG[..1]);
    }

    #[test]
    fn the_path_goes_round_the_wall_and_over_a_stamp_at_a_cost() {
        let mut g = grid();
        // Around the wall, through row 0 or 1 (a wall of 7 would be crossed at +8, a shut door: answer 6).
        for r in 2..10 {
            g.set_kind(r, 5, 8);
        }
        let path = g
            .find_path(g.centre(8, 1).xy(), g.centre(8, 8).xy(), None, &mut Randoms::default())
            .expect("round the wall");
        assert!(path.len() > 2);
        // A kind 7 cell is stepped onto only at a cost, a kind 8 not at all: a one-cell gap of 7 in a
        // wall of 8 is crossed (a shut door), a wall of 8 is not: each leg's path ends at the wall's foot (column 4), and
        // the walk one cell before it (column 3), as AppendCellPath (0x00A4C630) never appends a leg's end cell and
        // RunLeg (0x00A4D1F0) adds no point for an end short of the goal.
        let mut door = make(vec![0u8; 100], 10);
        for r in 0..10 {
            door.set_kind(r, 5, 8);
        }
        let (a, b) = (door.centre(5, 1).xy(), door.centre(5, 8).xy());
        assert!(door.search((5, 1), (5, 8), Mover::default()).is_none());
        let foot = door
            .find_path(a, b, None, &mut Randoms::default())
            .expect("as near as it goes");
        assert_eq!(door.cell_of(foot.last().unwrap().xy()).1, 3);
        door.set_kind(5, 5, 7);
        let cells = door.search((5, 1), (5, 8), Mover::default()).expect("through the door");
        assert!(cells.contains(&(5, 5)));
        // RequestPath answers 6 for it: the barred cell, no path (and a click's walk goes nowhere).
        let route = door.find_route(a, b, Mover::default()).expect("an answer");
        assert!(route.points.is_empty());
        assert_eq!(route.barred.map(|p| door.cell_of(p)), Some((5, 5)));
        // With no coarse level the fine search is the only leg, on the first call: the 6 is answered at once.
        assert_eq!(route.call, 1);
        // And a path round the wall there is walked on the first call too (the legs start in the setup's own call, its
        // answer 7), as a straight walk is (0x00A4BB80's answer 1, before the driver steps).
        let mut round = door.clone();
        round.set_kind(5, 5, 8);
        round.set_kind(0, 5, 1);
        let around = round.find_route(a, b, Mover::default()).expect("an answer");
        assert!(
            around.barred.is_none() && around.points.len() > 2,
            "{:?}",
            around.points
        );
        assert_eq!(around.call, 1);
        let mut clear = make(vec![0u8; 100], 10);
        clear.set_kind(9, 9, 8);
        assert_eq!(
            clear.find_route(a, b, Mover::default()).expect("a straight walk").call,
            1
        );
        assert!(door.find_path(a, b, None, &mut Randoms::default()).is_none());
        // A kind 9 start cannot be stepped from, and none is stepped onto.
        assert!(door.search((5, 1), (5, 5), Mover::default()).is_some());
        let mut pit = make(vec![0u8; 100], 10);
        pit.set_kind(5, 5, 9);
        assert!(pit.search((5, 5), (5, 8), Mover::default()).is_none());
        assert!(pit.search((5, 8), (5, 5), Mover::default()).is_none());
    }

    #[test]
    fn the_coarse_route_is_the_blocks_in_a_row_and_a_stretch_runs_between_each_two() {
        let g = row_of_blocks();
        let Coarse::Route(nodes) = g.coarse_route((2, 1), (2, 23)) else {
            panic!("a route");
        };
        // The start's and the goal's own cells for the ends, the entrances between.
        assert_eq!(nodes, vec![(2, 1), (2, 7), (2, 12), (2, 17), (2, 23)]);
        let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert!(found.complete && found.barred.is_none());
        assert_eq!(found.cells.last(), Some(&(2, 23)));
    }

    /// RequestPath's time limit (#300): each A* call stops when its stopwatch runs out. Spent at once, the coarse level
    /// has no route (the answer 5) and a fine leg falls short at the node it kept; with no limit both go to the goal.
    #[test]
    fn a_search_out_of_time_gives_up() {
        let spent = Mover {
            budget: Some(-1.0),
            ..Mover::default()
        };
        let g = row_of_blocks();
        assert!(g.search_route((2, 1), (2, 23), spent).is_none());
        assert!(
            g.search_route((2, 1), (2, 23), Mover::default())
                .is_some_and(|f| f.complete)
        );
        // A grid of no coarse level: the one fine leg.
        let flat = make(vec![0u8; 625], 25);
        let short = flat.search_route((2, 1), (2, 23), spent).expect("a search");
        assert!(!short.complete && short.barred.is_none());
        assert!(
            flat.search_route((2, 1), (2, 23), Mover::default())
                .is_some_and(|f| f.complete)
        );
    }

    #[test]
    fn two_stretches_in_a_row_that_fall_short_end_the_search_where_the_second_kept_node_is() {
        let mut g = row_of_blocks();
        // A wall of kind 8 across the whole column 6: the stretch to the first entrance (2, 7) cannot reach it, ends at
        // its kept node, the cell nearest it on this side; the next stretch, from there to (2, 12), falls short too and
        // the search ends as found short of the goal, as the engine's does (0x00A4D1F0's count at +0x48 over 1).
        for r in 0..25 {
            g.set_kind(r, 6, 8);
        }
        let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert!(!found.complete && found.barred.is_none());
        let end = *found.cells.last().unwrap();
        assert_eq!(end.1, 5, "{end:?}");
        // A goal in the first stretch's own block reached after one short stretch is a different search: with the wall
        // only at the middle entrance's neighbour rows the stretches go on and reach the goal.
        let mut open = row_of_blocks();
        for r in 0..25 {
            open.set_kind(r, 6, 8);
        }
        open.set_kind(20, 6, 1);
        // The wall has a gap far below the route (row 20); the first stretch goes round, so none falls short.
        let round = open.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert!(round.complete, "{:?}", round.cells.last());
    }

    /// `LookAheadApproach` (0x00A62C90) tests its lines with `CanWalkStraightInArea` (0x00A46760) flags 1, 1: a creature's stamp
    /// (kind 6 for class 0) and the placeable counter do not block the line, a wall (kind 7, kind 8 and up) does.
    #[test]
    fn the_look_aheads_straight_walk_ignores_stamps_and_the_counter_but_not_walls() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(4, 1).xy(), g.centre(4, 8).xy());
        let class0 = Mover {
            size: 0.5,
            class: 0,
            budget: None,
        };
        let look_ahead = |g: &WalkGrid| g.direct_flagged(a.extend(0.0), b.extend(0.0), class0, true, true);
        g.set_kind(4, 4, 6);
        assert!(!g.direct(a, b, class0));
        assert!(look_ahead(&g), "a stamp does not block");
        g.set_kind(4, 4, 0);
        g.add_counter(4, 4);
        assert!(!g.direct(a, b, class0));
        assert!(look_ahead(&g), "the counter is not asked");
        g.remove_counter(4, 4);
        g.set_kind(4, 4, 7);
        assert!(!look_ahead(&g), "kind 7 blocks");
        g.set_kind(4, 4, 8);
        assert!(!look_ahead(&g), "kind 8 blocks");
    }

    /// A class 0 mover one cell wide, for `World::CanWalkStraight`'s tests.
    const NARROW: Mover = Mover {
        size: 0.5,
        class: 0,
        budget: None,
    };

    /// `Pathfinding::World::CanWalkStraight` (0x00A46710): no grid for the from location's area answers false (0x00A46728
    /// to 0x00A4674E), whatever the flags.
    #[test]
    fn can_walk_straight_0x00a46710_no_grid_answers_false() {
        let (a, b) = (Vec2::new(1.0, 1.0), Vec2::new(4.0, 1.0));
        for (flag_a, ignore_counter) in [(false, false), (true, true), (true, false), (false, true)] {
            assert!(!WalkGrid::can_walk_straight(
                None,
                a.extend(0.0),
                b.extend(0.0),
                NARROW,
                flag_a,
                ignore_counter
            ));
        }
    }

    /// `Pathfinding::World::CanWalkStraight` (0x00A46710): with a grid, a clear line answers true (0x00A4674A).
    #[test]
    fn can_walk_straight_0x00a46710_a_clear_line_answers_true() {
        let g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(4, 1).xy(), g.centre(4, 8).xy());
        assert!(WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            false,
            false
        ));
        assert!(WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            true,
            true
        ));
    }

    /// `Pathfinding::World::CanWalkStraight` (0x00A46710): with a grid, a wall across the line answers false (0x00A4674E).
    #[test]
    fn can_walk_straight_0x00a46710_a_blocked_line_answers_false() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(4, 1).xy(), g.centre(4, 8).xy());
        g.set_kind(4, 4, 7);
        assert!(!WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            false,
            false
        ));
        assert!(!WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            true,
            true
        ));
    }

    /// `Pathfinding::World::CanWalkStraight` (0x00A46710) passes both flags on unchanged (0x00A46732, 0x00A4673D): flag A
    /// lets a creature's stamp pass, flag B leaves the placeable counter unasked, each alone.
    #[test]
    fn can_walk_straight_0x00a46710_passes_its_flags_on() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(4, 1).xy(), g.centre(4, 8).xy());
        g.set_kind(4, 4, 6);
        assert!(!WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            false,
            true
        ));
        assert!(WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            true,
            false
        ));
        g.set_kind(4, 4, 0);
        g.add_counter(4, 4);
        assert!(!WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            true,
            false
        ));
        assert!(WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            false,
            true
        ));
    }

    /// `Pathfinding::World::CanWalkStraightInArea` (0x00A46760): with the area's grid, the answer is `CanWalkStraight`'s
    /// (0x00A4BB80) on it with the caller's flags as given (0x00A46773-0x00A46790), for each flag pair and each line.
    #[test]
    fn can_walk_straight_in_area_0x00a46760_answers_the_grids_straight_walk_with_the_flags_given() {
        let class1 = Mover { class: 1, ..NARROW };
        let flags = [(false, false), (false, true), (true, false), (true, true)];
        for (kind, counter) in [(0, false), (6, false), (5, false), (0, true), (7, false), (8, false)] {
            let mut g = make(vec![0u8; 100], 10);
            let (a, b) = (g.centre(4, 1).xy(), g.centre(4, 8).xy());
            g.set_kind(4, 4, kind);
            if counter {
                g.add_counter(4, 4);
            }
            for m in [NARROW, class1] {
                for (flag_a, flag_b) in flags {
                    assert_eq!(
                        WalkGrid::can_walk_straight(Some(&g), a.extend(0.0), b.extend(0.0), m, flag_a, flag_b),
                        g.direct_flagged(a.extend(0.0), b.extend(0.0), m, flag_a, flag_b),
                        "kind {kind}, counter {counter}, class {}, flags {flag_a} {flag_b}",
                        m.class
                    );
                }
            }
        }
    }

    /// 0x00A46760 with flag A (LookAheadApproach's 1): a creature's stamp, kind 6 for class 0 and 5 for any other, does not
    /// block the line it blocks with the flag clear.
    #[test]
    fn can_walk_straight_in_area_0x00a46760_flag_a_lets_a_creature_stamp_pass() {
        let class1 = Mover { class: 1, ..NARROW };
        for (kind, m) in [(6, NARROW), (5, class1)] {
            let mut g = make(vec![0u8; 100], 10);
            let (a, b) = (g.centre(4, 1).xy(), g.centre(4, 8).xy());
            g.set_kind(4, 4, kind);
            assert!(
                !WalkGrid::can_walk_straight(Some(&g), a.extend(0.0), b.extend(0.0), m, false, true),
                "kind {kind}"
            );
            assert!(
                WalkGrid::can_walk_straight(Some(&g), a.extend(0.0), b.extend(0.0), m, true, true),
                "kind {kind}"
            );
        }
    }

    /// 0x00A46760 with flag B (LookAheadApproach's 1): a cell's placeable counter is not asked, so it does not block the line
    /// it blocks with the flag clear.
    #[test]
    fn can_walk_straight_in_area_0x00a46760_flag_b_leaves_the_counter_unasked() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(4, 1).xy(), g.centre(4, 8).xy());
        g.add_counter(4, 4);
        assert!(!WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            true,
            false
        ));
        assert!(WalkGrid::can_walk_straight(
            Some(&g),
            a.extend(0.0),
            b.extend(0.0),
            NARROW,
            true,
            true
        ));
    }

    /// 0x00A46760 with both flags set: kind 7 and kinds 8 and up still block the line.
    #[test]
    fn can_walk_straight_in_area_0x00a46760_both_flags_still_mind_walls() {
        for kind in [7u8, 8, 9, 15] {
            let mut g = make(vec![0u8; 100], 10);
            let (a, b) = (g.centre(4, 1).xy(), g.centre(4, 8).xy());
            g.set_kind(4, 4, kind);
            assert!(
                !WalkGrid::can_walk_straight(Some(&g), a.extend(0.0), b.extend(0.0), NARROW, true, true),
                "kind {kind}"
            );
        }
    }

    /// 0x00A46771 to 0x00A46799: an area with no grid answers false, whatever the flags; LookAheadApproach (0x00A62C90)
    /// given that answer finds no clear waypoint and leaves the path as it was.
    #[test]
    fn can_walk_straight_in_area_0x00a46760_with_no_grid_is_false_and_cuts_nothing() {
        let (a, b) = (Vec2::new(1.0, 1.0), Vec2::new(4.0, 1.0));
        for (flag_a, flag_b) in [(false, false), (true, true), (true, false), (false, true)] {
            assert!(!WalkGrid::can_walk_straight(
                None,
                a.extend(0.0),
                b.extend(0.0),
                NARROW,
                flag_a,
                flag_b
            ));
        }
        let original = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)];
        let mut path = original.clone();
        let cut = crate::game::approach::look_ahead_approach(
            &mut path,
            1,
            Vec3::ZERO,
            Vec3::new(3.0, 0.0, 0.0),
            crate::game::approach::LOOK_AHEAD_BUDGET,
            |p, q| WalkGrid::can_walk_straight(None, p, q, NARROW, true, true),
            || 0.0,
        );
        assert!(!cut);
        assert_eq!(path, original);
    }

    /// Fixture: a narrow mover of class 0 (its size one cell, not over it).
    fn narrow0() -> Mover {
        Mover {
            size: 0.5,
            class: 0,
            budget: None,
        }
    }

    /// `MovementPath::Direct` (0x00A626F0): CanWalkStraight (0x00A46710) of the path's start and goal answers an open line
    /// true and a line over a wall false, whatever the flags.
    #[test]
    fn direct_0x00a626f0_answers_the_straight_walk_of_start_and_goal() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(5, 1).xy(), g.centre(5, 8).xy());
        let flags = [(false, false), (false, true), (true, false), (true, true)];
        for (flag_a, ignore) in flags {
            assert!(
                g.direct_flagged(a.extend(0.0), b.extend(0.0), narrow0(), flag_a, ignore),
                "{flag_a} {ignore}"
            );
        }
        g.set_kind(5, 4, 7);
        for (flag_a, ignore) in flags {
            assert!(
                !g.direct_flagged(a.extend(0.0), b.extend(0.0), narrow0(), flag_a, ignore),
                "{flag_a} {ignore}"
            );
        }
    }

    /// `MovementPath::Direct` (0x00A626FE-0x00A6270B): the test is for the path's own mover's size. A mover wider than a
    /// cell is refused by any blocked cell of the 3 by 3 about a sample; a narrow one in a pocket (walls on both sides) passes.
    #[test]
    fn direct_0x00a626f0_tests_the_line_for_the_movers_own_size() {
        let mut g = make(vec![0u8; 100], 10);
        let spot = g.centre(5, 5).xy();
        let near = spot + Vec2::new(0.1, 0.0);
        g.set_kind(4, 4, 7);
        g.set_kind(5, 6, 7);
        g.set_kind(6, 4, 7);
        let wide = Mover {
            size: 0.8,
            class: 0,
            budget: None,
        };
        assert!(g.direct_flagged(spot.extend(0.0), near.extend(0.0), narrow0(), false, true));
        assert!(!g.direct_flagged(spot.extend(0.0), near.extend(0.0), wide, false, true));
    }

    /// `MovementPath::Direct`'s first flag (param_2, CanWalkStraight's flagA, 0x00A4BD78 and 0x00A4BD91): set, a creature
    /// stamp (kind 6 for class 0, kind 5 for any other) does not block; clear, it does.
    #[test]
    fn direct_0x00a626f0_first_flag_lets_creature_stamps_pass() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(5, 1).xy(), g.centre(5, 8).xy());
        let class1 = Mover { class: 1, ..narrow0() };
        for (kind, mover) in [(6, narrow0()), (5, class1)] {
            g.set_kind(5, 4, kind);
            assert!(
                !g.direct_flagged(a.extend(0.0), b.extend(0.0), mover, false, false),
                "kind {kind}"
            );
            assert!(
                g.direct_flagged(a.extend(0.0), b.extend(0.0), mover, true, false),
                "kind {kind}"
            );
        }
    }

    /// `MovementPath::Direct`'s second flag (param_3, CanWalkStraight's ignoreCounter, 0x00A4BD2C): set, a sample's
    /// placeable counter is not asked; clear, a non-zero counter blocks the line.
    #[test]
    fn direct_0x00a626f0_second_flag_leaves_the_placeable_counter_unasked() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(5, 1).xy(), g.centre(5, 8).xy());
        g.add_counter(5, 4);
        assert!(!g.direct_flagged(a.extend(0.0), b.extend(0.0), narrow0(), false, false));
        assert!(g.direct_flagged(a.extend(0.0), b.extend(0.0), narrow0(), false, true));
    }

    /// ChooseAwayGoal's call (`Direct(0, 1)`, PUSH 1, PUSH 0 at 0x007A5788 and 0x007A58D4): a placeable's counter on the
    /// line does not refuse the away goal, another creature's stamp does.
    #[test]
    fn direct_0x00a626f0_as_choose_away_goal_asks_it_minds_stamps_not_the_counter() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(5, 1).xy(), g.centre(5, 8).xy());
        g.add_counter(5, 4);
        assert!(g.direct_flagged(a.extend(0.0), b.extend(0.0), narrow0(), false, true));
        g.remove_counter(5, 4);
        g.set_kind(5, 4, 6);
        assert!(!g.direct_flagged(a.extend(0.0), b.extend(0.0), narrow0(), false, true));
    }

    /// RequestPath's call (`Direct(0, 0)`, 0x0073ED8C-0x0073ED92, [`WalkGrid::direct`]): a creature stamp and the placeable
    /// counter both block the straight walk of the ends.
    #[test]
    fn direct_0x00a626f0_as_request_path_asks_it_minds_stamps_and_the_counter() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(5, 1).xy(), g.centre(5, 8).xy());
        g.add_counter(5, 4);
        assert!(!g.direct(a, b, narrow0()));
        g.remove_counter(5, 4);
        g.set_kind(5, 4, 6);
        assert!(!g.direct(a, b, narrow0()));
        g.set_kind(5, 4, 0);
        assert!(g.direct(a, b, narrow0()));
    }

    /// SlotLocation's call (`Direct(1, 1)` at 0x00760766): neither a creature stamp nor the placeable counter blocks the
    /// line from the formation spot to the controlled creature.
    #[test]
    fn direct_0x00a626f0_as_slot_location_asks_it_minds_neither_stamps_nor_the_counter() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(5, 1).xy(), g.centre(5, 8).xy());
        g.add_counter(5, 4);
        g.set_kind(5, 5, 6);
        assert!(g.direct_flagged(a.extend(0.0), b.extend(0.0), narrow0(), true, true));
    }

    /// `CanWalkStraight` (0x00A4BB80) steps t by half a cell over the line's 3D length (z in the sum, 0x00A4BBDA-0x00A4BC08)
    /// but moves each sample half a cell along the line's unit on the ground (z cleared, 0x00A4BC76): a line 2 m long on
    /// the ground climbing 3 m is sampled about 3.6 m along the ground, so a wall 1 m past its end refuses it, and the
    /// same line level does not reach the wall.
    #[test]
    fn can_walk_straight_0x00a4bb80_a_climbing_line_is_sampled_past_its_end_by_its_3d_length() {
        let mut g = make(vec![0u8; 100], 10);
        let (from, to) = (Vec2::new(0.75, 2.75), Vec2::new(2.75, 2.75));
        g.set_kind(5, 7, 8);
        assert!(g.direct_flagged(from.extend(0.0), to.extend(0.0), narrow0(), false, false));
        assert!(!g.direct_flagged(from.extend(0.0), to.extend(3.0), narrow0(), false, false));
        assert!(
            !g.direct_flagged(from.extend(3.0), to.extend(0.0), narrow0(), false, false),
            "a drop as a climb"
        );
    }

    /// `CanWalkStraight` (0x00A4BB80) of ends one above the other: the length is the height (2 m, t steps by 1/8), and the
    /// ground direction of no length is `Vector3::Normalized`'s (1, 0, 0) (0x00451A30), so the nine samples walk 2 m
    /// along +x from the start; level, the same ends are one sample.
    #[test]
    fn can_walk_straight_0x00a4bb80_a_vertical_line_samples_along_plus_x() {
        let mut g = make(vec![0u8; 100], 10);
        let p = Vec2::new(1.75, 2.75);
        g.set_kind(5, 6, 8);
        assert!(!g.direct_flagged(p.extend(0.0), p.extend(2.0), narrow0(), false, false));
        assert!(g.direct_flagged(p.extend(0.0), p.extend(0.0), narrow0(), false, false));
        g.set_kind(5, 6, 0);
        g.set_kind(5, 0, 8);
        assert!(
            g.direct_flagged(p.extend(0.0), p.extend(2.0), narrow0(), false, false),
            "nothing toward -x"
        );
    }

    /// `CanWalkStraight` (0x00A4BB80) of a line of no length: one sample, the start's cell (the step 0.25 / 0 is infinite,
    /// t over 1 after it): its own cell blocked fails, a wall two cells off is never reached.
    #[test]
    fn can_walk_straight_0x00a4bb80_a_line_of_no_length_is_one_sample() {
        let mut g = make(vec![0u8; 100], 10);
        let p = g.centre(5, 5);
        g.set_kind(5, 7, 8);
        assert!(g.direct_flagged(p, p, narrow0(), false, false));
        g.set_kind(5, 5, 8);
        assert!(!g.direct_flagged(p, p, narrow0(), false, false));
    }

    /// `CanWalkStraight` (0x00A4BB80): kind 7 and kinds 8 and up block a cell for a mover of any class and size and with
    /// either flag (0x00A4BD5B-0x00A4BD61).
    #[test]
    fn can_walk_straight_0x00a4bb80_walls_block_any_mover_with_any_flags() {
        let movers = [
            narrow0(),
            Mover { class: 1, ..narrow0() },
            Mover { size: 1.0, ..narrow0() },
        ];
        for kind in [7u8, 8, 9, 15] {
            let mut g = make(vec![0u8; 100], 10);
            let (a, b) = (g.centre(5, 1), g.centre(5, 8));
            g.set_kind(5, 4, kind);
            for m in movers {
                for (flag_a, ignore) in [(false, false), (false, true), (true, false), (true, true)] {
                    assert!(
                        !g.direct_flagged(a, b, m, flag_a, ignore),
                        "kind {kind}, class {}, size {}, flags {flag_a} {ignore}",
                        m.class,
                        m.size
                    );
                }
            }
        }
    }

    /// `CanWalkStraight` (0x00A4BB80, 0x00A4BD63-0x00A4BD91): kind 6 blocks a class 0 mover (+0xC0 zero) and kind 5 any
    /// other, each only with flag A clear; the other class's stamp never blocks.
    #[test]
    fn can_walk_straight_0x00a4bb80_a_stamp_blocks_only_its_class_and_only_without_flag_a() {
        let class1 = Mover { class: 1, ..narrow0() };
        for kind in [5u8, 6] {
            let mut g = make(vec![0u8; 100], 10);
            let (a, b) = (g.centre(5, 1), g.centre(5, 8));
            g.set_kind(5, 4, kind);
            for m in [narrow0(), class1] {
                for flag_a in [false, true] {
                    let blocks = !flag_a && ((kind == 6 && m.class == 0) || (kind == 5 && m.class != 0));
                    assert_eq!(
                        g.direct_flagged(a, b, m, flag_a, true),
                        !blocks,
                        "kind {kind}, class {}, flag A {flag_a}",
                        m.class
                    );
                }
            }
        }
    }

    /// `CanWalkStraight` (0x00A4BC3B-0x00A4BC44): a mover is wide only for a size strictly over the grid's cell; one the
    /// cell's size, or of no size (NaN), is narrow and passes a pocket a wide one is refused by.
    #[test]
    fn can_walk_straight_0x00a4bb80_wide_is_a_size_strictly_over_the_cell() {
        let mut g = make(vec![0u8; 100], 10);
        let spot = g.centre(5, 5);
        let near = spot + Vec3::new(0.1, 0.0, 0.0);
        g.set_kind(4, 4, 7);
        g.set_kind(5, 6, 7);
        g.set_kind(6, 4, 7);
        let sized = |size: f32| Mover { size, ..narrow0() };
        assert!(g.direct_flagged(spot, near, sized(g.cell), false, true));
        assert!(g.direct_flagged(spot, near, sized(f32::NAN), false, true));
        assert!(!g.direct_flagged(spot, near, sized(f32::from_bits(g.cell.to_bits() + 1)), false, true));
    }

    /// `CanWalkStraight` (0x00A4BCD8-0x00A4BD10, 0x00A4BDAF): the nine counters are zeroed once for the whole line, so walls
    /// on one side for its first half and on the other for its second fill both halves of the ring, and it passes; the
    /// first half's wall alone is one side and refuses it.
    #[test]
    fn can_walk_straight_0x00a4bb80_counts_neighbours_over_the_whole_line() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(5, 1), g.centre(5, 8));
        for c in 0..5 {
            g.set_kind(4, c, 8);
        }
        assert!(!g.direct_flagged(a, b, narrow0(), false, false));
        for c in 5..10 {
            g.set_kind(6, c, 8);
        }
        assert!(g.direct_flagged(a, b, narrow0(), false, false));
    }

    /// `CanWalkStraight` (0x00A4BDF1-0x00A4BE01): a sample off the grid fails the line, `CellHeightDifference` answering
    /// [`INFINITY_CELL_HEIGHT`] there, which is over [`STEP_HEIGHT`].
    #[test]
    fn can_walk_straight_0x00a4bb80_a_sample_off_the_grid_fails() {
        let g = make(vec![0u8; 100], 10);
        assert!(g.height_difference((5, 9), (5, 10)) > STEP_HEIGHT);
        let (a, inside, beyond) = (g.centre(5, 5), g.centre(5, 8), g.centre(5, 12));
        assert!(g.direct_flagged(a, inside, narrow0(), true, true));
        assert!(!g.direct_flagged(a, beyond, narrow0(), true, true));
    }

    /// `CanWalkStraight` (0x00A4BD28-0x00A4BD39): `CellCounter` is asked of each sample's own cell alone, not of the 3 by 3
    /// about it: placeables' counters all along the rows beside the line do not refuse it, one on the line does.
    #[test]
    fn can_walk_straight_0x00a4bb80_the_counter_is_asked_of_the_samples_own_cell_only() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(5, 1), g.centre(5, 8));
        for c in 0..10 {
            g.add_counter(4, c);
            g.add_counter(6, c);
        }
        assert!(g.direct_flagged(a, b, narrow0(), false, false));
        g.add_counter(5, 4);
        assert!(!g.direct_flagged(a, b, narrow0(), false, false), "a sample's own cell");
        assert!(g.direct_flagged(a, b, narrow0(), false, true));
    }

    #[test]
    fn the_straight_walk_minds_class_stamps_counters_and_height() {
        let mut g = make(vec![0u8; 100], 10);
        let (a, b) = (g.centre(5, 1).xy(), g.centre(5, 8).xy());
        let class0 = Mover {
            size: 0.5,
            class: 0,
            budget: None,
        };
        let class1 = Mover {
            size: 0.5,
            class: 1,
            budget: None,
        };
        assert!(g.direct(a, b, class0));
        // A stamp of 6 on the line: minded by class 0, not by class 1; 5 the other way.
        g.set_kind(5, 4, 6);
        assert!(!g.direct(a, b, class0) && g.direct(a, b, class1));
        g.set_kind(5, 4, 5);
        assert!(g.direct(a, b, class0) && !g.direct(a, b, class1));
        g.set_kind(5, 4, 0);
        // The placeable counter of a sample's cell (bits 4 and 5).
        g.bytes[5 * 10 + 4] |= 0x10;
        assert!(!g.direct(a, b, class0));
        g.bytes[5 * 10 + 4] &= 0x0F;
        // A wide mover fails on any blocked neighbour. A narrow one fails on a lone blocked neighbour
        // (four unblocked in a row round the ring while some are blocked: a wall's side is refused) and
        // passes where no four are in a row (a pocket).
        let spot = g.centre(5, 5).xy();
        let near = spot + Vec2::new(0.1, 0.0);
        g.set_kind(4, 4, 7);
        assert!(!g.direct(spot, near, class0));
        g.set_kind(5, 6, 7);
        g.set_kind(6, 4, 7);
        assert!(g.direct(spot, near, class0));
        assert!(!g.direct(
            spot,
            near,
            Mover {
                size: 0.8,
                class: 0,
                budget: None
            }
        ));
        for r in 4..7 {
            for c in 3..8 {
                g.set_kind(r, c, 0);
            }
        }
        g.set_kind(4, 4, 7);
        for c in 0..10 {
            g.set_kind(4, c, 7);
        }
        assert!(!g.direct(a, b, class0));
        // A height step over 0.5 m between samples.
        let mut h = make(vec![0u8; 100], 10);
        h.height_unit = 1.0;
        Arc::make_mut(&mut h.heights)[5 * 10 + 4] = 1;
        assert!(!h.direct(a, b, class0));
        // The class's stamp costs the search, and the other class's does not.
        let mut s = make(vec![0u8; 100], 10);
        s.set_kind(5, 4, 6);
        assert!(s.step_cost((5, 4), false, class0, true, (0, 0)) > s.step_cost((5, 4), false, class1, true, (0, 0)));
    }

    #[test]
    fn the_straight_walk_refuses_walls_on_one_side_and_passes_between_walls_and_in_the_open() {
        let class0 = Mover {
            size: 0.5,
            class: 0,
            budget: None,
        };
        let line = |g: &WalkGrid| g.direct(g.centre(5, 1).xy(), g.centre(5, 8).xy(), class0);
        let mut g = make(vec![0u8; 100], 10);
        assert!(line(&g));
        // A wall along one side: refused, though no single sample's ring would have said so by the line's end.
        for c in 0..10 {
            g.set_kind(4, c, 8);
        }
        assert!(!line(&g));
        // Walls on both sides: the counts fill both halves of the ring, and the line passes.
        for c in 0..10 {
            g.set_kind(6, c, 8);
        }
        assert!(line(&g));
        // A line whose own cell is blocked fails at once.
        g.set_kind(5, 3, 8);
        assert!(!line(&g));
    }

    #[test]
    fn a_sample_cell_is_trunc_of_the_offset_over_the_cell_plus_a_half() {
        let g = make(vec![0u8; 100], 10);
        let class0 = Mover {
            size: 0.5,
            class: 0,
            budget: None,
        };
        // Local (-0.2, -0.2) truncates to cell (0, 0), as the exe's does, where a floor gives (-1, -1): a
        // blocked cell (0, 0) is the sample's own.
        let mut h = make(vec![0u8; 100], 10);
        h.set_kind(0, 0, 8);
        let p = g.base + Vec2::new(-0.2, -0.2);
        assert!(!h.direct(p, p, class0));
        // The same point with the cell clear is open.
        assert!(g.direct(p, p, class0));
    }

    #[test]
    fn a_super_route_of_five_nodes_or_fewer_confines_nothing() {
        let (start, goal) = ((1, 1), (1, 4 * 8 - 3));
        let g = strip(4);
        let Coarse::Route(cells) = g.coarse_route(start, goal) else {
            panic!("a route");
        };
        assert!(cells.iter().any(|c| c.0 >= 4), "{cells:?}");
    }

    #[test]
    fn a_super_route_of_26_nodes_or_more_is_planned_to_its_middle_and_asked_again_there() {
        let n = 30;
        let (start, goal) = ((1, 1), (1, 8 * n - 3));
        let g = strip(n);
        // The engine's route is goal-first, so its index 15 of 30 is the 15th from the goal: second-level block 14, whose
        // first-level entrance is the top left child's (block 28 of the upper row).
        let Coarse::Midway(cells) = g.coarse_route(start, goal) else {
            panic!("a plan to the middle");
        };
        assert_eq!(cells.last(), Some(&(1, 4 * 28 + 2)));
        assert_eq!(g.find_child_entrance((14, 0), 0), Some((block_at(&g, 28, 0), 0)));
        assert_eq!(g.find_child_entrance((14, 1), 0), Some((block_at(&g, 28, 1), 0)));
        // The search asks again from there and gets to the goal.
        let found = g.search_route(start, goal, Mover::default()).expect("a search");
        assert!(found.complete && found.barred.is_none());
        assert_eq!(found.cells.last(), Some(&goal));
        assert!(found.cells.contains(&(1, 4 * 28 + 2)));
        // 25 nodes are planned whole.
        let g = strip(25);
        assert!(matches!(g.coarse_route((1, 1), (1, 8 * 25 - 3)), Coarse::Route(_)));
    }

    /// Setup (0x00A4D8E0, 0x00A4D9DB to 0x00A4D9ED) answers 8 when an end's cell has no region: here the goal is in block
    /// 8, which has no entrances. Nothing is planned and there is no route.
    #[test]
    fn setup_0x00a4d8e0_an_end_with_no_region_is_no_route() {
        let g = three_blocks(&[(3, 6)], 0);
        assert!(g.region_of(12, 12).is_none());
        assert!(matches!(g.coarse_route((2, 1), (12, 12)), Coarse::Nowhere));
        assert!(g.search_route((2, 1), (12, 12), Mover::default()).is_none());
        assert!(g.search_route((12, 12), (2, 1), Mover::default()).is_none());
    }

    /// Setup (0x00A4DA43 to 0x00A4DA94) answers 7 when both ends are in one block and region. The route is empty and
    /// the fine search runs from the start in the same driver call, so the first leg is on call 1 with no 4 before it.
    #[test]
    fn setup_0x00a4d8e0_both_ends_in_one_region_run_the_fine_search_in_the_same_call() {
        let g = three_blocks(&[(3, 6)], 0);
        assert!(matches!(g.coarse_route((1, 1), (3, 3)), Coarse::Same));
        let found = g.search_route((1, 1), (3, 3), Mover::default()).expect("a search");
        assert!(found.complete);
        assert_eq!(found.first_leg, 1);
        assert_eq!(found.cells.last(), Some(&(3, 3)));
    }

    /// Setup goes straight to the first level (0x00A4DAB1 to 0x00A4DB02) on a grid of one level, or when both ends
    /// share a parent node. That is one 4 before the first leg, on call 2. Ends whose parents differ on two levels
    /// get the second level's search first: two 4s, the first leg on call 3.
    #[test]
    fn setup_0x00a4d8e0_one_level_or_one_parent_plans_the_first_level_in_one_call() {
        let g = strip(8);
        let far = (1, 8 * 8 - 3);
        let two = g.search_route((1, 1), far, Mover::default()).expect("a search");
        assert_eq!(two.first_leg, 3);
        // Blocks 0 and 1 are both under super block 0, entrance 0: the same parent node.
        let near = g.search_route((1, 1), (1, 6), Mover::default()).expect("a search");
        assert_eq!(near.first_leg, 2);
        let mut one = g.clone();
        Arc::make_mut(&mut one.levels).truncate(1);
        let flat = one.search_route((1, 1), far, Mover::default()).expect("a search");
        assert_eq!(flat.first_leg, 2);
        assert!(flat.complete);
    }

    /// No first-level route between the ends' nodes clears the active byte and answers 5 (0x00A4DD1A): with block 0's
    /// entrance cut from every other, there is no route and no path.
    #[test]
    fn setup_0x00a4d8e0_no_first_level_route_is_no_path() {
        let mut g = three_blocks(&[(3, 6)], 0);
        Arc::make_mut(&mut g.levels)[0].blocks[0][0].edges.clear();
        assert!(matches!(g.coarse_route((2, 1), (2, 13)), Coarse::Nowhere));
        assert!(g.search_route((2, 1), (2, 13), Mover::default()).is_none());
    }

    /// Setup's 4 sets the route index to 0 (0x00A4DD28), so the first leg after it starts from the walk's start and
    /// runs to the route's first node. After a door's 6 on the first leg, the super route stays (a search under way,
    /// 0x0073D6E0), so the next call re-runs the first level's setup (a 4). With the door opened meanwhile, the call
    /// after that is the first leg again: from the exact start to block 1's entrance (1, 6), not on to a later node.
    #[test]
    fn setup_0x00a4d8e0_a_re_setup_after_a_door_starts_the_legs_over_from_the_start() {
        let mut shut = strip(8);
        for r in 0..8 {
            shut.set_kind(r, 4, KIND_WALL);
        }
        shut.set_kind(1, 4, KIND_DOOR);
        let mut open = shut.clone();
        open.set_kind(1, 4, 0);
        let (a, b) = (shut.centre(1, 1).xy(), shut.centre(1, 8 * 8 - 3).xy());
        let mut search = None;
        let mut rng = Randoms::default();
        let mut ask = |g: &WalkGrid, search: &mut Option<PathSearch>| {
            g.request(
                search,
                a,
                b,
                Mover::default(),
                Some(0),
                &|_| false,
                None,
                None,
                &mut rng,
            )
            .answer
        };
        assert_eq!(ask(&shut, &mut search), Answer::Searching, "the second level's search");
        assert_eq!(ask(&shut, &mut search), Answer::Searching, "the first level's");
        assert!(
            matches!(ask(&shut, &mut search), Answer::Barred(_)),
            "the first leg's door"
        );
        assert_eq!(
            ask(&open, &mut search),
            Answer::Searching,
            "the first level's setup again"
        );
        let Answer::Path { points, done: false } = ask(&open, &mut search) else {
            panic!("the first leg again");
        };
        assert_eq!(points.first().map(|p| p.xy()), Some(a));
        let last = open.cell_of(points.last().expect("points").xy());
        assert!(last.1 < 6, "the leg to (1, 6): {points:?}");
    }

    /// A second-level search that finds no route answers 5 (0x00A4DB95 to 0x00A4DBA9) and the first level is not tried:
    /// with the second level's edges cut there is no path, though the first level alone has one.
    #[test]
    fn setup_0x00a4d8e0_no_second_level_route_is_no_path_with_no_fallback() {
        let mut g = strip(8);
        let far = (1, 8 * 8 - 3);
        for block in &mut Arc::make_mut(&mut g.levels)[1].blocks {
            for entrance in block {
                entrance.edges.clear();
            }
        }
        assert!(matches!(g.coarse_route((1, 1), far), Coarse::Nowhere));
        assert!(g.search_route((1, 1), far, Mover::default()).is_none());
        let mut one = g.clone();
        Arc::make_mut(&mut one.levels).truncate(1);
        assert!(matches!(one.coarse_route((1, 1), far), Coarse::Route(_)));
    }

    /// The route mask is set for a super route of more than [`SUPER_MASK_OVER`] nodes (the unsigned compare with 5 at
    /// 0x00A4DBBB): a strip of exactly that many second-level blocks leaves the first level free to take the cheaper
    /// lower chain, and one block more keeps it to the upper, under the super route's nodes.
    #[test]
    fn setup_0x00a4d8e0_the_route_mask_is_set_over_five_super_nodes() {
        let cells = |n: i32| match strip(n).coarse_route((1, 1), (1, 8 * n - 3)) {
            Coarse::Route(cells) => cells,
            _ => panic!("a route"),
        };
        let at = SUPER_MASK_OVER as i32;
        let free = cells(at);
        assert!(free.iter().any(|c| c.0 >= 4), "{free:?}");
        let masked = cells(at + 1);
        assert!(masked.iter().all(|c| c.0 < 4), "{masked:?}");
    }

    /// A super route of more than [`SUPER_MIDPOINT_OVER`] nodes whose middle node has no child entrance answers 5
    /// (0x00A4DC27 to 0x00A4DC35): the middle node is second-level block 14's entrance 0, and with the upper children
    /// of that block given the parent 1 none of its four children has an entrance under it.
    #[test]
    fn setup_0x00a4d8e0_a_long_route_with_no_child_entrance_at_its_middle_is_no_path() {
        let n = 30;
        let (start, goal) = ((1, 1), (1, 8 * n - 3));
        let mut g = strip(n);
        assert!(matches!(g.coarse_route(start, goal), Coarse::Midway(_)));
        for block in [28, 29] {
            Arc::make_mut(&mut g.levels)[0].blocks[block][0].parent = 1;
        }
        assert_eq!(g.find_child_entrance((14, 0), 0), None);
        assert!(matches!(g.coarse_route(start, goal), Coarse::Nowhere));
        assert!(g.search_route(start, goal, Mover::default()).is_none());
    }

    /// Step (0x00A4E2A3 to 0x00A4E2D3): with a super route of more than [`SUPER_MIDPOINT_OVER`] nodes, the driver's
    /// [`REPLAN_CALL`]th call is ReplanLongRoute's, and RequestPath answers its 4 in the middle of the slices that make
    /// the path. On a route of exactly [`SUPER_MIDPOINT_OVER`] super nodes that call is a slice like the others.
    #[test]
    fn step_0x00a4e1b0_the_tenth_call_of_a_long_route_is_the_replans_4() {
        let answers = |n: i32| {
            let g = strip(n);
            let (a, b) = (g.centre(1, 1).xy(), g.centre(1, 8 * n - 3).xy());
            let mut search = None;
            let mut rng = Randoms::default();
            (0..REPLAN_CALL)
                .map(|_| {
                    g.request(
                        &mut search,
                        a,
                        b,
                        Mover::default(),
                        Some(0),
                        &|_| false,
                        None,
                        None,
                        &mut rng,
                    )
                    .answer
                })
                .collect::<Vec<_>>()
        };
        let long = answers(30);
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
        let whole = answers(SUPER_MIDPOINT_OVER as i32);
        assert!(
            matches!(whole[REPLAN_CALL - 1], Answer::Path { done: false, .. }),
            "{:?}",
            whole[REPLAN_CALL - 1]
        );
    }

    /// Step (0x00A4E287) zeroes W.44 on each call that runs Setup, after the head has taken the follower's waypoint
    /// into it (0x00A4E1E6): a follower index given on the setup's calls is forgotten, and the calls after them answer
    /// as those of a search whose follower was at 0 all along.
    #[test]
    fn step_0x00a4e1b0_a_follower_taken_on_the_setups_calls_is_forgotten() {
        let g = strip(8);
        let (a, b) = (g.centre(1, 1).xy(), g.centre(1, 8 * 8 - 3).xy());
        let answers = |during_setup: usize| {
            let mut search = None;
            let mut rng = Randoms::default();
            (0..8)
                .map(|call| {
                    let follower = if call < 2 { during_setup } else { 0 };
                    g.request(
                        &mut search,
                        a,
                        b,
                        Mover::default(),
                        Some(follower),
                        &|_| false,
                        None,
                        None,
                        &mut rng,
                    )
                    .answer
                })
                .collect::<Vec<_>>()
        };
        let plain = answers(0);
        assert_eq!(
            (&plain[0], &plain[1]),
            (&Answer::Searching, &Answer::Searching),
            "the setup's calls"
        );
        assert!(matches!(plain[2], Answer::Path { done: false, .. }), "{:?}", plain[2]);
        assert_eq!(answers(9), plain);
    }

    /// ReplanLongRoute answers 8 when the goal's cell has no region (0x00A4DE37 to 0x00A4DE4E), before it drops
    /// anything: the route is as it was. A cell off the grid has no block either, and the region test comes first, so the
    /// 5 for no block (0x00A4DF4C) is never reached from here.
    #[test]
    fn replan_long_route_0x00a4dda0_a_goal_with_no_region_is_8_and_drops_nothing() {
        let g = strip(4);
        let supers: Vec<(u32, u8)> = (0..4).map(|k| (k, 0)).collect();
        let mut nodes = upper(0..=3);
        assert!(!g.replan(&mut nodes, &supers, (1, 40), Mover::default()));
        assert_eq!(nodes, upper(0..=3));
        assert!(!g.replan(&mut nodes, &supers, (-1, 2), Mover::default()));
        assert_eq!(nodes, upper(0..=3));
    }

    /// ReplanLongRoute drops the route's last two nodes (0x00A4DE5F, 0x00A4DE66) and searches from the new last node to
    /// the goal cell's block and region. It appends what it finds start-first, without repeating the node that joins
    /// (0x00A4E041). Here the two dropped nodes are lower blocks 9 and 10, off the way, and the rest runs along the upper
    /// chain to block 7.
    #[test]
    fn replan_long_route_0x00a4dda0_drops_two_nodes_and_appends_the_rest_from_the_new_tail() {
        let g = strip(4);
        let supers: Vec<(u32, u8)> = (0..4).map(|k| (k, 0)).collect();
        let mut nodes = vec![(0, 0), (1, 0), (9, 0), (10, 0)];
        assert!(g.replan(&mut nodes, &supers, (1, 30), Mover::default()));
        assert_eq!(nodes, upper(0..=7));
    }

    /// The search is confined to the super route from its goal end up to and including the new tail's parent node
    /// (0x00A4DEC1 to 0x00A4DF40). With the tail in super block 1, super block 0 is outside the corridor: a goal there has
    /// no route, nothing is appended, and the answer is 4 all the same (0x00A4DFBA). With the tail in super block 0 the
    /// corridor is the whole route, and the goal's node is appended.
    #[test]
    fn replan_long_route_0x00a4dda0_keeps_to_the_super_route_from_the_tails_parent_to_the_goal() {
        let g = strip(4);
        let supers: Vec<(u32, u8)> = (0..4).map(|k| (k, 0)).collect();
        let mut nodes = upper(0..=5);
        assert!(
            g.replan(&mut nodes, &supers, (1, 1), Mover::default()),
            "4 with nothing found"
        );
        assert_eq!(nodes, upper(0..=3));
        let mut nodes = upper(0..=3);
        assert!(g.replan(&mut nodes, &supers, (1, 1), Mover::default()));
        assert_eq!(nodes, vec![(0, 0), (1, 0), (0, 0)]);
    }

    /// When the tail's parent node is not on the super route, the loop runs to its end and the whole super route is the
    /// corridor (0x00A4DEC3 to 0x00A4DF37).
    #[test]
    fn replan_long_route_0x00a4dda0_a_tail_parent_off_the_super_route_takes_the_whole_route() {
        let g = strip(4);
        // Super block 0 is missing: the tail, block 1, has parent (0, 0).
        let supers: Vec<(u32, u8)> = (1..4).map(|k| (k, 0)).collect();
        let mut nodes = vec![(0, 0), (1, 0), (9, 0), (10, 0)];
        assert!(g.replan(&mut nodes, &supers, (1, 30), Mover::default()));
        assert_eq!(nodes, upper(0..=7));
    }

    /// The replan's first-level environment keeps its wide byte as its constructor set it, clear (0x00A45E40, 0x00A45E65).
    /// Only Setup copies in the path's wide flag (0x00A4D950). On a strip whose lower entrances each have a wall below and
    /// whose upper entrances cost nothing extra, a wide mover's neighbour scan would turn Setup's search to the upper chain.
    /// The replan's search is the narrow mover's either way: the lower chain.
    #[test]
    fn replan_long_route_0x00a4dda0_plans_as_a_narrow_mover_whatever_the_movers_width() {
        let mut g = strip(4);
        for c in 1..7 {
            g.set_kind(1, 4 * c + 2, 0);
        }
        for c in 2..7 {
            g.set_kind(6, 4 * c + 2, KIND_WALL);
        }
        let (wide, narrow) = (wide_mover(&g), narrow_mover(&g));
        assert!(wide.is_wide(g.cell) && !narrow.is_wide(g.cell));
        // The tail, lower block 9, has parent (0, 1), first on this route, so the corridor is all of it: both chains.
        let supers: Vec<(u32, u8)> = (0..4).flat_map(|k| [(k, 1), (k, 0)]).collect();
        let lower: Vec<(u32, u8)> = (8..=15).map(|b| (b, 0)).collect();
        let goal = (5, 30);
        for m in [narrow, wide] {
            let mut nodes = vec![(8, 0), (9, 0), (2, 0), (3, 0)];
            assert!(g.replan(&mut nodes, &supers, goal, m));
            assert_eq!(nodes, lower, "{m:?}");
        }
        // With the byte set, as Setup's search has it, the wide mover takes the upper chain.
        let mask = WalkGrid::set_route_mask(&supers);
        let to_cell = g.override_entrance_place(15, goal).expect("a place");
        let from_cell = g.node_cell((9, 0));
        let setup = g
            .first_level_route((9, 0), (15, 0), from_cell, to_cell, Some(&mask), wide, true)
            .expect("a route");
        assert!(setup.contains(&(0, 0)), "{setup:?}");
        let narrowed = g
            .first_level_route((9, 0), (15, 0), from_cell, to_cell, Some(&mask), wide, false)
            .expect("a route");
        assert_eq!(narrowed, (9..=15).map(|b| (b, 0)).collect::<Vec<_>>());
    }

    /// For its search ReplanLongRoute puts the goal's node at the goal's own cell (OverrideEntrancePlace at 0x00A4DF7A,
    /// put back at 0x00A4DFB5), so the step onto the goal is measured to that cell and not to the entrance's. Three
    /// blocks of 8 cells in a row: the tail in block 0, block 1's two entrances at the top and the bottom, each with an
    /// edge on to block 2's one entrance at the top. A goal at the top of block 2 is reached by the top entrance, one at
    /// the bottom by the bottom entrance, which from the goal's entrance's own place would be the longer way.
    #[test]
    fn replan_long_route_0x00a4dda0_measures_the_step_onto_the_goal_to_the_goals_cell() {
        let mut g = make(vec![0u8; 24 * 8], 24);
        g.rows = 8;
        g.heights = Arc::new(vec![0; 24 * 8]);
        let entrance = |row: i32, column: i32, edges: Vec<(u32, u8)>| Entrance {
            column,
            row,
            edges,
            parent: -1,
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
        let rest = |goal: (i32, i32)| {
            let mut nodes = vec![(0, 0), (1, 0), (1, 1)];
            assert!(g.replan(&mut nodes, &[], goal, Mover::default()));
            nodes
        };
        assert_eq!(rest((0, 20)), vec![(0, 0), (1, 0), (2, 0)]);
        assert_eq!(rest((7, 20)), vec![(0, 0), (1, 1), (2, 0)]);
    }

    #[test]
    fn a_sharp_turn_at_a_legs_end_commits_half_the_run_in_the_end_block_and_an_obtuse_one_a_quarter() {
        let g = row_of_blocks();
        // A leg along row 2 from column 0 to the entrance (2, 7), the first cells of block 1 (columns 5 to 9) at its end.
        let path: Vec<(i32, i32)> = (0..=7).map(|c| (2, c)).collect();
        // Straight on: the rays out of the end are opposite (squared difference 4, not under 1.0), so IsGentleTurn is 0 and
        // the corner is cut, but the angle there is obtuse and the halved run is halved again to 0.
        assert!(corner_is_sharp((2, 0), (2, 7), (2, 12)));
        assert!(corner_is_obtuse((2, 0), (2, 7), (2, 12)));
        assert_eq!(g.corner_cut(&path, (2, 12)), 0);
        // Back on itself (rays 0 degrees apart, a hairpin): gentle, nothing cut (0x00A4C140 returns 1).
        assert!(!corner_is_sharp((2, 0), (2, 7), (2, 3)));
        assert_eq!(g.corner_cut(&path, (2, 3)), 0);
        // Rays 59 degrees apart are gentle, 61 are not: the squared difference 2 - 2 cos(a) crosses 1.0 at 60.
        assert!(!corner_is_sharp((0, -1000), (0, 0), (857, -515)));
        assert!(corner_is_sharp((0, -1000), (0, 0), (875, -485)));
        // A zero ray is (1, 0), the x axis (Vector3::Normalized's floor): with `p1 == p2` and `p3` along +x the rays are
        // equal, gentle; with `p3` along -x they are opposite, sharp.
        assert!(!corner_is_sharp((5, 5), (5, 5), (5, 9)));
        assert!(corner_is_sharp((5, 5), (5, 5), (5, 1)));
        // Down at the entrance: sharp, the run of block 1's cells before the end is 2 (columns 6 and 5), half of it 1.
        assert!(corner_is_sharp((2, 0), (2, 7), (12, 7)));
        assert!(!corner_is_obtuse((2, 0), (2, 7), (12, 7)));
        assert_eq!(g.corner_cut(&path, (12, 7)), 1);
        // Down and on to the right: the angle at the entrance is obtuse as well, the half is halved: 0 of 1.
        assert!(corner_is_sharp((2, 0), (2, 7), (12, 9)));
        assert!(corner_is_obtuse((2, 0), (2, 7), (12, 9)));
        assert_eq!(g.corner_cut(&path, (12, 9)), 0);
        // A longer run: from column 0 to 9 along row 2 into block 1, 4 cells at the end before the end cell: half is 2.
        let long: Vec<(i32, i32)> = (0..=9).map(|c| (2, c)).collect();
        assert_eq!(g.corner_cut(&long, (12, 9)), 2);
        // The same run of 4 turning down and on to (12, 12): sharp and obtuse (81 + 109 under 244), so 4 >> 1 >> 1 = 1.
        assert!(corner_is_sharp((2, 0), (2, 9), (12, 12)));
        assert!(corner_is_obtuse((2, 0), (2, 9), (12, 12)));
        assert_eq!(g.corner_cut(&long, (12, 12)), 1);
    }

    /// `IsGentleTurn` (0x00A4C140, 0x00A4C27B-0x00A4C288) answers 1 where the unit rays out of `p2` differ by a squared
    /// length under 1.0: a hairpin (the same ray, 0) and rays 45 degrees apart (2 - sqrt 2) are gentle, not sharp.
    #[test]
    fn is_gentle_turn_0x00a4c140_rays_under_60_degrees_apart_are_gentle() {
        assert!(!corner_is_sharp((0, -5), (0, 0), (0, -9)));
        assert!(!corner_is_sharp((0, -4), (0, 0), (3, -3)));
        assert!(
            !corner_is_sharp((4, 4), (1, 1), (1, 6)),
            "45 degrees away from the origin too"
        );
    }

    /// `IsGentleTurn` (0x00A4C286, 0x00A4C293) answers 0 for a squared difference of 1.0 or more: straight on (opposite
    /// rays, 4) and a right angle (2) are sharp.
    #[test]
    fn is_gentle_turn_0x00a4c140_straight_on_and_right_angles_are_sharp() {
        assert!(corner_is_sharp((0, -4), (0, 0), (0, 6)));
        assert!(corner_is_sharp((0, -4), (0, 0), (5, 0)));
        assert!(corner_is_sharp((-3, 2), (0, 2), (0, 9)));
    }

    /// `IsGentleTurn`'s compare is strict (`TEST AH, 0x5` / `JP` at 0x00A4C286): 60 degrees (a squared difference of 1.0)
    /// is not gentle. No two cells make 60 degrees exactly, so the edge is pinned from both sides a tenth of a degree off:
    /// 59.9 gentle, 60.1 sharp.
    #[test]
    fn is_gentle_turn_0x00a4c140_sixty_degrees_is_the_strict_edge() {
        assert!(!corner_is_sharp((0, -10000), (0, 0), (8652, -5015)));
        assert!(corner_is_sharp((0, -10000), (0, 0), (8669, -4985)));
    }

    /// `IsGentleTurn` (0x00A4C1B9, 0x00A4C20D): a ray of no length is `Vector3::Normalized`'s (1, 0, 0), +x: with `p1` on
    /// `p2` the turn is gentle toward +x, sharp toward -x and sharp at right angles; with both on `p2` the rays are equal.
    #[test]
    fn is_gentle_turn_0x00a4c140_a_ray_of_no_length_is_plus_x() {
        assert!(!corner_is_sharp((3, 3), (3, 3), (3, 8)));
        assert!(corner_is_sharp((3, 3), (3, 3), (3, 0)));
        assert!(corner_is_sharp((3, 3), (3, 3), (8, 3)));
        assert!(!corner_is_sharp((3, 8), (3, 3), (3, 3)), "p3 on p2 the same");
        assert!(!corner_is_sharp((3, 3), (3, 3), (3, 3)));
    }

    /// `IsGentleTurn` normalises both rays (0x00451A30): only their directions count, so points scaled out along the same
    /// rays answer the same.
    #[test]
    fn is_gentle_turn_0x00a4c140_reads_the_rays_directions_not_their_lengths() {
        let cases = [
            ((0, -4), (3, -3)),
            ((0, -4), (0, 6)),
            ((0, -4), (5, 0)),
            ((2, -1), (1, -3)),
        ];
        for (a, c) in cases {
            let want = corner_is_sharp(a, (0, 0), c);
            for k in [2, 3, 17] {
                assert_eq!(
                    corner_is_sharp((a.0 * k, a.1 * k), (0, 0), c),
                    want,
                    "{a:?} x{k}, {c:?}"
                );
                assert_eq!(
                    corner_is_sharp(a, (0, 0), (c.0 * k, c.1 * k)),
                    want,
                    "{a:?}, {c:?} x{k}"
                );
            }
        }
    }

    /// `IsGentleTurn` is symmetric in `p1` and `p3`: |u1 - u2| squared is |u2 - u1| squared.
    #[test]
    fn is_gentle_turn_0x00a4c140_is_symmetric_in_its_outer_points() {
        let cases = [
            ((0, -4), (0, 0), (3, -3)),
            ((0, -4), (0, 0), (5, 0)),
            ((0, -10000), (0, 0), (8652, -5015)),
            ((0, -10000), (0, 0), (8669, -4985)),
            ((3, 3), (3, 3), (3, 0)),
        ];
        for (a, b, c) in cases {
            assert_eq!(corner_is_sharp(a, b, c), corner_is_sharp(c, b, a), "{a:?} {b:?} {c:?}");
        }
    }

    /// Each point's first argument to `IsGentleTurn` is its x, the column (the row its y): a point on `p2` is +x, so a ray
    /// along the columns is gentle against it and one along the rows is a right angle. RunLeg (0x00A4D57D) cuts the
    /// corner only on 0, so a gentle turn cuts nothing ([`WalkGrid::corner_cut`]).
    #[test]
    fn is_gentle_turn_0x00a4c140_takes_the_column_for_x() {
        assert!(!corner_is_sharp((5, 5), (5, 5), (5, 9)), "along the columns");
        assert!(corner_is_sharp((5, 5), (5, 5), (9, 5)), "along the rows");
        let g = row_of_blocks();
        let path: Vec<(i32, i32)> = (0..=7).map(|c| (2, c)).collect();
        assert!(!corner_is_sharp((2, 0), (2, 7), (2, 3)));
        assert_eq!(g.corner_cut(&path, (2, 3)), 0);
    }

    #[test]
    fn the_coarse_search_weighs_its_estimate_and_so_can_miss_the_cheapest_route() {
        // S to G through A costs 11, through B 11.5. Unweighted A goes first (f 11 against 11.5) and the route is through
        // it; at 1.2 B does (12.5 against 13), and G, found through B at 11.5, comes out before A.
        let (s, a, b, g) = ((0, 0), (1, 0), (2, 0), (3, 0));
        let route = coarse_astar(
            s,
            g,
            |n| match n {
                n if n == s => vec![a, b],
                _ => vec![g],
            },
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
            None,
            &Clock::default(),
        );
        assert_eq!(route, Some(vec![s, b, g]));
    }

    /// PushOpenNode (0x00A53340): a node's g is its parent's g plus the step (0x00A53372), so a route's cost adds up over
    /// its steps. S to G direct costs 2.5; S, A, B, G costs 1 a step, 3 in all, so G, pushed at 2.5, is not relaxed.
    #[test]
    fn push_open_node_adds_the_step_to_the_parents_g() {
        let (s, a, b, g) = ((0, 0), (1, 0), (2, 0), (3, 0));
        let route = coarse_astar(
            s,
            g,
            |n| match n {
                n if n == s => vec![a, g],
                n if n == a => vec![b],
                _ => vec![g],
            },
            |x, y| if x == s && y == g { 2.5 } else { 1.0 },
            |_| 0.0,
            None,
            &Clock::default(),
        );
        assert_eq!(route, Some(vec![s, g]));
    }

    /// PushOpenNode notes the node it was pushed from as the parent (0x00A533A4), and a lower g found later replaces it:
    /// G, pushed from S at 5, is reached through A at 2, and the route runs through A.
    #[test]
    fn push_open_node_notes_the_current_node_as_parent() {
        let (s, a, g) = ((0, 0), (1, 0), (2, 0));
        let route = coarse_astar(
            s,
            g,
            |n| if n == s { vec![g, a] } else { vec![g] },
            |x, y| if x == s && y == g { 5.0 } else { 1.0 },
            |_| 0.0,
            None,
            &Clock::default(),
        );
        assert_eq!(route, Some(vec![s, a, g]));
    }

    /// The weight is the double at 0xAFEBC0, the float 1.2 widened (0x00A53394), and f is rounded to a float once
    /// (0x00A5339F). A at g 0, estimate 50000: f is 60000.0023841858 wide, 60000.00390625 as a float (with the double
    /// nearest 1.2 it would be 60000). B at g 60000.00390625, estimate 0, has that f too: a tie, and the larger g, B's,
    /// goes first; its step to G costs 0, so G ties A again with the larger g and the route runs through B. With 1.2
    /// itself A would be under B by more than the heap's tolerance and the route would run through A.
    #[test]
    fn push_open_node_weighs_the_estimate_by_the_float_1_2_widened() {
        assert_eq!(ESTIMATE_WEIGHT, f64::from(1.2f32));
        assert_ne!(ESTIMATE_WEIGHT, 1.2);
        let (s, a, b, g) = ((0, 0), (1, 0), (2, 0), (3, 0));
        let route = coarse_astar(
            s,
            g,
            |n| if n == s { vec![a, b] } else { vec![g] },
            |x, y| match (x, y) {
                // 60000.00390625: 60000 and one float step (1/256 at this size).
                (x, y) if x == s && y == b => 60000.0 + 1.0 / 256.0,
                (x, _) if x == a => 1.0,
                _ => 0.0,
            },
            |n| if n == a { 50000.0 } else { 0.0 },
            None,
            &Clock::default(),
        );
        assert_eq!(route, Some(vec![s, b, g]));
    }

    /// The pushed node goes on the engine's open list (`AStarSearch::HeapPush` 0x00A53200): among f's within the
    /// tolerance the larger g comes first. A at g 0, estimate 10, and B at g 12, estimate 0, tie at 12; B goes first and
    /// its G, at g 12, beats A again, so the route runs through B though A's step to G is as cheap.
    #[test]
    fn push_open_node_puts_the_larger_g_first_among_equal_f() {
        let (s, a, b, g) = ((0, 0), (1, 0), (2, 0), (3, 0));
        let route = coarse_astar(
            s,
            g,
            |n| if n == s { vec![a, b] } else { vec![g] },
            |x, y| if x == s && y == b { 12.0 } else { 0.0 },
            |n| if n == a { 10.0 } else { 0.0 },
            None,
            &Clock::default(),
        );
        assert_eq!(route, Some(vec![s, b, g]));
    }

    /// `RelaxOpenNode` (0x00A533C0) notes the current node as the relaxed node's parent (0x00A5341C): B, pushed from S at
    /// 10, is reached through A at 2, so G, pushed from B after, runs back through A.
    #[test]
    fn relax_open_node_0x00a533c0_notes_the_current_node_as_parent() {
        let (s, a, b, g) = ((0, 0), (1, 0), (2, 0), (3, 0));
        let route = coarse_astar(
            s,
            g,
            |n| match n {
                n if n == s => vec![b, a],
                n if n == a => vec![b],
                n if n == b => vec![g],
                _ => vec![],
            },
            |x, y| if x == s && y == b { 10.0 } else { 1.0 },
            |_| 0.0,
            None,
            &Clock::default(),
        );
        assert_eq!(route, Some(vec![s, a, b, g]));
    }

    /// `AbstractSearch::Search` (0x00A53440) relaxes only open nodes (`RelaxOpenNode` 0x00A533C0): A, popped at g 1, is
    /// closed, and B's way to it at g 0 found later does not reopen it, so G is reached through S and A alone.
    #[test]
    fn relax_open_node_0x00a533c0_does_not_reopen_a_closed_node() {
        let (s, a, b, g) = ((0, 0), (1, 0), (2, 0), (3, 0));
        let route = coarse_astar(
            s,
            g,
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
            None,
            &Clock::default(),
        );
        assert_eq!(route, Some(vec![s, a, g]));
    }

    /// `RelaxOpenNode` (0x00A533C0) writes the parent only past the compare (the `JP` at 0x00A53408 skips 0x00A5341C): B,
    /// open from S at g 1, is reached again from A at g 6, which is not lower, so G's route still runs back through S and B.
    #[test]
    fn relax_open_node_0x00a533c0_keeps_the_parent_of_a_node_not_relaxed() {
        let (s, a, b, g) = ((0, 0), (1, 0), (2, 0), (3, 0));
        let route = coarse_astar(
            s,
            g,
            |n| match n {
                n if n == s => vec![b, a],
                n if n == a => vec![b],
                n if n == b => vec![g],
                _ => vec![],
            },
            |x, y| if x == a && y == b { 5.0 } else { 1.0 },
            |n| if n == b { 10.0 } else { 0.0 },
            None,
            &Clock::default(),
        );
        assert_eq!(route, Some(vec![s, b, g]));
    }

    /// Cells one king's step apart.
    fn adjacent(a: (i32, i32), b: (i32, i32)) -> bool {
        (a.0 - b.0).abs().max((a.1 - b.1).abs()) == 1
    }

    /// RunLeg (0x00A4D339 to 0x00A4D3A5) steps the route index past a node whose entrance cell is kind 8 or more, so
    /// with walls on the entrances (2, 7) and (2, 12) the first leg runs to (2, 17) and the search reaches the goal.
    /// Aimed at the walls, two legs in a row would fall short and give up. The route's last leg runs to the goal's own
    /// cell, not block 4's entrance (2, 22).
    #[test]
    fn run_leg_0x00a4d1f0_skips_a_node_whose_entrance_cell_is_a_wall_and_aims_the_last_leg_at_the_goal() {
        let mut g = row_of_blocks();
        g.set_kind(2, 7, KIND_WALL);
        g.set_kind(2, 12, KIND_WALL);
        let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert!(found.complete && found.barred.is_none(), "{:?}", found.cells);
        assert_eq!(found.cells.last(), Some(&(2, 23)));
        assert!(!found.cells.contains(&(2, 7)) && !found.cells.contains(&(2, 12)));
    }

    /// Each leg starts from P+0x28, the cell where the last leg's commit stopped (0x00A4D324, 0x00A4D758). AppendCellPath
    /// appends a later leg's start cell and never a leg's end cell, so the cells walked are one chain of king's steps
    /// from the start, with no cell twice.
    #[test]
    fn run_leg_0x00a4d1f0_each_leg_starts_where_the_last_ones_commit_stopped() {
        let g = row_of_blocks();
        let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert!(found.complete);
        assert_eq!(found.cells.first(), Some(&(2, 1)));
        for w in found.cells.windows(2) {
            assert!(adjacent(w[0], w[1]), "{:?}", found.cells);
        }
        let mut seen = found.cells.clone();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), found.cells.len(), "{:?}", found.cells);
    }

    /// An end off the grid (-1 from ColumnOfPoint or RowOfPoint, 0x00A4D3C3 to 0x00A4D3ED) answers 5: no route, on a grid
    /// with a coarse level and on one without.
    #[test]
    fn run_leg_0x00a4d1f0_an_end_off_the_grid_is_no_path() {
        let g = row_of_blocks();
        assert!(g.search_route((2, 1), (2, 30), Mover::default()).is_none());
        assert!(g.search_route((-1, 1), (2, 23), Mover::default()).is_none());
        let flat = make(vec![0u8; 625], 25);
        assert!(flat.search_route((2, 1), (2, 30), Mover::default()).is_none());
    }

    /// A leg whose path holds a shut door's cell answers 6 (0x00A4D6EC to 0x00A4D726). It notes the cell's CellPosition
    /// (0x00A49B70) as the barred position, adds no path, and clears the active byte. So the next call finds no search
    /// under way and starts again from the setup's 4, not with a leg.
    #[test]
    fn run_leg_0x00a4d1f0_a_shut_doors_cell_answers_6_at_its_cell_position_and_clears_the_search() {
        let mut g = row_of_blocks();
        for r in 0..25 {
            g.set_kind(r, 8, KIND_WALL);
        }
        g.set_kind(2, 8, KIND_DOOR);
        g.set_kind(3, 8, KIND_DOOR);
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let (mut search, mut rng) = (None, Randoms::default());
        let mut barred = None;
        for _ in 0..50 {
            let answer = g
                .request(
                    &mut search,
                    a,
                    b,
                    Mover::default(),
                    None,
                    &|_| false,
                    None,
                    None,
                    &mut rng,
                )
                .answer;
            match answer {
                Answer::Searching | Answer::Path { done: false, .. } => {}
                Answer::Barred(at) => {
                    barred = Some(at);
                    break;
                }
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(barred, Some(g.cell_position(2, 8).xy()));
        let next = g
            .request(
                &mut search,
                a,
                b,
                Mover::default(),
                None,
                &|_| false,
                None,
                None,
                &mut rng,
            )
            .answer;
        assert_eq!(next, Answer::Searching, "the setup's call again");
    }

    /// The first leg's points start with the exact start (0x00A4D764, the path empty). A last leg that reaches the goal
    /// adds the exact goal after its smoothing (0x00A4D86C), not the goal cell's middle.
    #[test]
    fn run_leg_0x00a4d1f0_the_path_starts_at_the_exact_start_and_a_reached_goal_ends_it_exactly() {
        let mut g = row_of_blocks();
        for r in 0..25 {
            g.set_kind(r, 8, KIND_WALL);
        }
        g.set_kind(20, 8, 1);
        let (a, b) = (
            g.centre(2, 1).xy() + Vec2::new(0.1, 0.05),
            g.centre(2, 23).xy() - Vec2::new(0.05, 0.1),
        );
        let route = g.find_route(a, b, Mover::default()).expect("a route");
        assert!(route.barred.is_none() && route.points.len() > 2, "{:?}", route.points);
        assert_eq!(route.points.first().map(|p| p.xy()), Some(a));
        assert_eq!(route.points.last().map(|p| p.xy()), Some(b));
    }

    /// When the route's last leg falls short of the goal (here walled in), the search ends (flag +1, 0x00A4D891) and
    /// adds no point: the exact goal only follows a leg that reached it (0x00A4D868), and AppendCellPath never appends
    /// the leg's end cell. The path ends at the cell before the node the fine search kept.
    #[test]
    fn run_leg_0x00a4d1f0_a_last_leg_short_of_the_goal_ends_the_path_with_no_point_for_its_end() {
        let mut g = row_of_blocks();
        for r in 1..=3 {
            for c in 22..=24 {
                if (r, c) != (2, 23) {
                    g.set_kind(r, c, KIND_WALL);
                }
            }
        }
        let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert!(!found.complete && found.barred.is_none());
        let kept = *found.cells.last().expect("cells");
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let route = g.find_route(a, b, Mover::default()).expect("a path");
        let last = route.points.last().expect("points").xy();
        assert_ne!(last, b);
        assert_ne!(last, g.cell_position(kept.0, kept.1).xy(), "{:?}", route.points);
        assert!(adjacent(g.cell_of(last), kept), "{last:?} {kept:?}");
    }

    /// A leg short of its end, not the route's last, counts a failure (0x00A4D81F). The second in a row gives up
    /// (flag +1 with the count over 1) and adds no point: the path ends with the last cell the first leg appended,
    /// before the node it kept by the wall across column 6.
    #[test]
    fn run_leg_0x00a4d1f0_two_short_legs_give_up_with_no_point_for_the_kept_node() {
        let mut g = row_of_blocks();
        for r in 0..25 {
            g.set_kind(r, 6, KIND_WALL);
        }
        let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert!(!found.complete && found.barred.is_none());
        let kept = *found.cells.last().expect("cells");
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let route = g.find_route(a, b, Mover::default()).expect("a path");
        let last = route.points.last().expect("points").xy();
        assert_ne!(last, g.cell_position(kept.0, kept.1).xy(), "{:?}", route.points);
        assert!(adjacent(g.cell_of(last), kept), "{last:?} {kept:?}");
    }

    /// Once the route's last leg has run, the search is ended and no leg runs again (the head's index check at
    /// 0x00A4D248). The goal's cell is walked once, at the end.
    #[test]
    fn run_leg_0x00a4d1f0_after_the_last_leg_no_leg_runs_again() {
        let g = row_of_blocks();
        let found = g.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert!(found.complete);
        assert_eq!(
            found.cells.iter().filter(|&&c| c == (2, 23)).count(),
            1,
            "{:?}",
            found.cells
        );
        assert_eq!(found.cells.last(), Some(&(2, 23)));
    }

    /// `AbstractSearch::Search` (0x00A534FA, 0x00A53610): the start popped first is the goal, and the route is that node
    /// alone. No neighbour is asked for.
    #[test]
    fn abstract_search_0x00a53440_a_start_that_is_the_goal_is_its_own_route() {
        let s = (4, 1);
        let asked = std::cell::Cell::new(0);
        let route = coarse_astar(
            s,
            s,
            |_| {
                asked.set(asked.get() + 1);
                vec![(5, 0)]
            },
            |_, _| 1.0,
            |_| 0.0,
            None,
            &Clock::default(),
        );
        assert_eq!(route, Some(vec![s]));
        assert_eq!(asked.get(), 0);
    }

    /// `AbstractSearch::Search` (0x00A535E9 to 0x00A535F2, 0x00A53621): an open list that runs empty before the goal is
    /// popped is no route.
    #[test]
    fn abstract_search_0x00a53440_an_open_list_run_empty_is_no_route() {
        let (s, a, g) = ((0, 0), (1, 0), (2, 0));
        let route = coarse_astar(
            s,
            g,
            |n| if n == s { vec![a] } else { vec![s] },
            |_, _| 1.0,
            |_| 0.0,
            None,
            &Clock::default(),
        );
        assert_eq!(route, None);
    }

    /// `AbstractSearch::Search` restarts the stopwatch at the call (0x00A53451). After each neighbour, a closed one too,
    /// it stops with no route when the limit is under the time elapsed (`FCOMPP`, `TEST AH, 5; JNP` at 0x00A535C5 to
    /// 0x00A535D0: ordered `limit < elapsed`), with nodes still open. Here the clock reads one second later at each look,
    /// the start at 0. S's neighbour A is checked at 1 s; A's neighbours S (closed) at 2 s and G at 3 s.
    #[test]
    fn abstract_search_0x00a53440_stops_when_the_limit_is_under_the_time_elapsed() {
        use std::sync::atomic::{AtomicU64, Ordering};
        let (s, a, g) = ((0, 0), (1, 0), (2, 0));
        let run = |budget: Option<f32>| {
            let ticks = Arc::new(AtomicU64::new(0));
            let clock = Clock::new(move || ticks.fetch_add(1, Ordering::SeqCst) as f64);
            coarse_astar(
                s,
                g,
                |n| if n == s { vec![a] } else { vec![s, g] },
                |_, _| 1.0,
                |_| 0.0,
                budget,
                &clock,
            )
        };
        let whole = Some(vec![s, a, g]);
        assert_eq!(run(None), whole, "no limit");
        assert_eq!(run(Some(3.0)), whole, "3 s is not under 3 s elapsed");
        assert_eq!(run(Some(2.0)), None, "out at G's look, 3 s");
        assert_eq!(
            run(Some(1.0)),
            None,
            "out at the closed S's look, 2 s, with G not yet seen"
        );
        assert_eq!(run(Some(0.5)), None, "out at the first look");
        assert_eq!(run(Some(f32::NAN)), whole, "a NaN limit never stops it");
    }

    /// Fixture: the crowding counter (bits 6 and 7) set on every cell of a column, which a wide mover's fine search
    /// will not step onto while its filter is on.
    fn crowd_column(g: &mut WalkGrid, column: i32) {
        for r in 0..g.rows {
            let i = g.index(r, column).expect("on the grid");
            g.bytes[i] |= 0x40;
        }
    }

    /// The first leg of a wide mover is searched with the wide filter on (env+4, 0x00A4D40C) and falls short at a
    /// crowded column; the leg after a failed one has the penalties off instead (env+8, 0x00A4D3F9), the filter with
    /// them, and goes through. With no route nodes that second leg starts from the walk's start again (0x00A4D2E0), so
    /// the start's cell is walked twice. A narrow mover's first leg reaches.
    #[test]
    fn run_leg_0x00a4d1f0_the_leg_after_a_failed_one_is_searched_with_the_penalties_off_from_the_start_again() {
        let mut flat = make(vec![0u8; 625], 25);
        crowd_column(&mut flat, 12);
        let found = flat.search_route((2, 1), (2, 23), wide_mover(&flat)).expect("a search");
        assert!(found.complete && found.barred.is_none(), "{:?}", found.cells);
        assert_eq!(found.cells.last(), Some(&(2, 23)));
        assert_eq!(
            found.cells.iter().filter(|&&c| c == (2, 1)).count(),
            2,
            "{:?}",
            found.cells
        );
        let narrow = flat.search_route((2, 1), (2, 23), Mover::default()).expect("a search");
        assert!(narrow.complete);
        assert_eq!(narrow.cells.iter().filter(|&&c| c == (2, 1)).count(), 1);
    }

    /// A leg that reaches its end zeroes the failure count (0x00A4D857). A wide mover's legs fall short at the crowded
    /// columns 6 and 16, each followed by a leg with the penalties off that reaches; the two failures are not in a row,
    /// so the search does not give up and the last leg ends it at the goal.
    #[test]
    fn run_leg_0x00a4d1f0_a_leg_that_reaches_its_end_resets_the_failure_count() {
        let mut g = row_of_blocks();
        crowd_column(&mut g, 6);
        crowd_column(&mut g, 16);
        let found = g.search_route((2, 1), (2, 23), wide_mover(&g)).expect("a search");
        assert!(found.complete && found.barred.is_none(), "{:?}", found.cells);
        assert_eq!(found.cells.last(), Some(&(2, 23)));
    }

    /// The points as the legs add them, unsmoothed: the exact start (0x00A4D764), then the first leg's cells without the
    /// start's own (AppendCellPath with 1, 0x00A4D789), each later leg's from its start cell on (0x00A4D7DB), every
    /// cell at its CellPosition, one king's step from the last; the goal's cell is never among them, and the exact goal
    /// ends the path (0x00A4D86C).
    #[test]
    fn run_leg_0x00a4d1f0_the_legs_points_are_the_exact_start_then_each_cells_position_without_the_ends_cells() {
        let mut g = row_of_blocks();
        for r in 0..25 {
            g.set_kind(r, 8, KIND_WALL);
        }
        g.set_kind(20, 8, 1);
        let (a, b) = (
            g.centre(2, 1).xy() + Vec2::new(0.1, 0.05),
            g.centre(2, 23).xy() - Vec2::new(0.05, 0.1),
        );
        let route = g
            .find_route_with(a, b, Mover::default(), false, None, &mut Randoms::default())
            .expect("a route");
        let points: Vec<Vec2> = route.points.iter().map(|p| p.xy()).collect();
        assert!(route.barred.is_none() && points.len() > 2, "{points:?}");
        assert_eq!(points.first(), Some(&a));
        assert_eq!(points.last(), Some(&b));
        let cells: Vec<(i32, i32)> = points[1..points.len() - 1].iter().map(|&p| g.cell_of(p)).collect();
        for (&p, &(r, c)) in points[1..].iter().zip(&cells) {
            assert_eq!(p, g.cell_position(r, c).xy());
        }
        assert!(!cells.contains(&(2, 1)) && !cells.contains(&(2, 23)), "{cells:?}");
        let mut chain = vec![(2, 1)];
        chain.extend(&cells);
        chain.push((2, 23));
        for w in chain.windows(2) {
            assert!(adjacent(w[0], w[1]), "{chain:?}");
        }
    }
    /// The fine search's start word carries direction code 4, "no step" (0x00A55680), so every first step out of the start
    /// pays the 1.0 of a turn but the (-1, -1) step, whose code 0 the push never charges (0x00A5534D to 0x00A55369).
    #[test]
    fn the_first_step_out_of_the_start_pays_a_turn_but_the_minus_one_minus_one_step() {
        for (dr, dc) in [(0, 1), (0, -1), (1, 0), (-1, 0), (-1, -1), (-1, 1), (1, -1), (1, 1)] {
            let code = ((3 * dc + dr + 4) & 15) as u8;
            assert_eq!(turns(code, NO_STEP), (dr, dc) != (-1, -1), "step ({dr}, {dc})");
        }
    }

    /// With the start charged like any other node, of the two ways from (5, 5) to (3, 4) of a diagonal and a step, the one
    /// that starts with the (-1, -1) step costs 2.5 and the one that starts north 3.5 with its first step's turn: the cell
    /// path takes the first.
    #[test]
    fn a_first_step_is_charged_its_turn_in_the_cell_search() {
        let g = make(vec![0u8; 100], 10);
        let (path, reached) = g
            .fine_search((5, 5), (3, 4), Mover::default(), true)
            .expect("open ground");
        assert!(reached);
        assert_eq!(path, vec![(5, 5), (4, 4), (3, 4)]);
    }
}
