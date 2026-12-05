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
pub(super) const ESTIMATE_WEIGHT: f64 = 1.2f32 as f64;

/// A second-level route of more than this many nodes confines the first level to its corridor: `Pathfinder::Setup`
/// (0x00A4D8E0) compares the route's length with 5 (0x00A4DBBB) before it calls SetRouteMask (0x00A464D0, at 0x00A4DBC5).
pub(super) const SUPER_MASK_OVER: usize = 5;

/// A second-level route of more than this many nodes is planned to its middle node only (FindChildEntrance 0x00A4A080):
/// `Pathfinder::Setup` compares the route's length with 25 (0x00A4DBD1), as `Pathfinder::Step` does (0x00A4E2BA).
pub(super) const SUPER_MIDPOINT_OVER: usize = 25;

/// The direction code of the fine search's start word: 4, "no step" (`3 dx + dy + 4` of no step; the start's word made at
/// 0x00A55680, `OR EAX, 0xFFFE8000` then `SHL EAX, 0xD` setting bit 28 of the code's bits 26 to 29).
pub(super) const NO_STEP: u8 = 4;

/// The direction code of the (-1, -1) step, 0, which the push never charges a turn into or out of (0x00A5534D to
/// 0x00A55369 test both codes against 0).
const UNCHARGED_STEP: u8 = 0;

/// Whether the fine search's push (0x00A552E0) charges the 1.0 of a change of direction for a step of code `step` out of a
/// node reached by a step of code `parent`: the codes differ and neither is [`UNCHARGED_STEP`].
pub(super) fn turns(step: u8, parent: u8) -> bool {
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

    /// `WalkGrid::search`, and where the goal cannot be reached the cells to the nearest one that can: the fine search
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
    pub(super) fn first_level_route(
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
    pub(super) fn replan(&self, nodes: &mut Vec<(u32, u8)>, supers: &[(u32, u8)], goal: (i32, i32), m: Mover) -> bool {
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
    pub(super) fn corner_cut(&self, path: &[(i32, i32)], next: (i32, i32)) -> usize {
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
    /// The cell the search starts from, for the tests.
    #[cfg(test)]
    pub(super) fn start_cell(&self) -> (i32, i32) {
        self.start
    }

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
pub(super) fn corner_is_sharp(p1: (i32, i32), p2: (i32, i32), p3: (i32, i32)) -> bool {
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
pub(super) fn coarse_astar(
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
