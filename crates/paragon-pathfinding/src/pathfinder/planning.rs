use super::astar::coarse_astar;
use crate::grid::WalkGrid;
use crate::path_search::Mover;
use std::collections::HashMap;

/// A second-level route of more than this many nodes confines the first level to its corridor: `Pathfinder::Setup`
/// (0x00A4D8E0) compares the route's length with 5 (0x00A4DBBB) before it calls SetRouteMask (0x00A464D0, at
/// 0x00A4DBC5).
pub(crate) const SUPER_MASK_OVER: usize = 5;

/// A second-level route of more than this many nodes is planned to its middle node only (FindChildEntrance 0x00A4A080):
/// `Pathfinder::Setup` compares the route's length with 25 (0x00A4DBD1), as `Pathfinder::Step` does (0x00A4E2BA).
pub(crate) const SUPER_MIDPOINT_OVER: usize = 25;

/// The middle of a route is its index over 2 (the route goal-first, 0x00A4D8E0).
const ROUTE_HALVES: usize = 2;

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

impl WalkGrid {
    /// The second level's route between two super nodes (0x00A4D8E0 over MapSuperAbstractionSearchEnvironment, vtable
    /// 0xB592CC, with the generic A* 0x00A53440): a step costs the octile distance in cells (the diagonal the square
    /// root of two, the double 0xB55040, not the fine level's 1.5) between the nodes' places with
    /// [`Self::coarse_penalty`] (the side twice `SuperBlockCells`, 0x00A49CB0, without the neighbour scan), and the A*
    /// weighs the estimate, the same distance to the goal: f = g + 1.2 h (0x00A53394, the double 0xAFEBC0). A
    /// second-level entrance's place is its own cell; the start's and goal's nodes are the entrances of their parent
    /// blocks with their places overwritten for the search (0x00A4A8E0, undone by 0x00A4A3B0, pf3 section 1): no node
    /// or edge is added, the place byte takes the real cell in sixteenths of the super block ([`Self::super_place`]),
    /// and the estimate is to the goal's place so moved.
    pub(crate) fn super_route(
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
            |n| second.blocks[n.0 as usize][n.1 as usize].edges.iter().copied(),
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
    /// entrance's bit is not set). A step costs [`Self::map_abstraction_cost`] (slot 2, 0x00A457E0); the estimate is
    /// the octile distance to the goal's cell. The route's nodes, the start first.
    ///
    /// `wide` is the environment's byte +4, which the step's neighbour scan reads (0x00A45955). The constructor
    /// (0x00A45E40) clears it (0x00A45E65), and only Setup (0x00A4D8E0) copies in the path's wide flag +0x8D
    /// (0x00A4D950). ReplanLongRoute (0x00A4DDA0) leaves it clear, so its search treats every mover as narrow.
    pub(crate) fn first_level_route(
        &self,
        from: (u32, u8),
        to: (u32, u8),
        from_cell: (i32, i32),
        to_cell: (i32, i32),
        mask: Option<&HashMap<u32, u32>>,
        m: Mover,
        wide: bool,
    ) -> Option<Vec<(u32, u8)>> {
        let level = self.levels.first()?;
        let active_mask = mask.filter(|_| self.levels.get(1).is_some());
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
            |n| {
                // Stream filtered edges directly from the entrance slice without allocating a temporary Vec per node.
                let slice = level
                    .blocks
                    .get(n.0 as usize)
                    .and_then(|b| b.get(n.1 as usize))
                    .map_or(&[][..], |e| e.edges.as_slice());
                slice.iter().copied().filter(move |&(block, entrance)| {
                    let Some(mask) = active_mask else {
                        return true;
                    };
                    let Some(parent_block) = self.parent_block(block) else {
                        return true;
                    };
                    self.parent_entrance(block, entrance).is_some_and(|p| {
                        mask.get(&parent_block).copied().unwrap_or(0) & 1u32.wrapping_shl(u32::from(p)) != 0
                    })
                })
            },
            |a, b| self.map_abstraction_cost(place(a), place(b), b.0, b == to, m),
            |n| Self::octile(place(n), to_cell),
            m.budget,
            &self.clock,
        )
    }

    /// The ends' first-level nodes, their blocks and regions (0x00A4D8E0's head): none for an end with none (the answer
    /// 8).
    pub(super) fn end_nodes(&self, start: (i32, i32), goal: (i32, i32)) -> Option<((u32, u8), (u32, u8))> {
        let ((sb, _), (gb, _)) = (self.block_of(start.0, start.1)?, self.block_of(goal.0, goal.1)?);
        let (sr, gr) = (self.region_of(start.0, start.1)?, self.region_of(goal.0, goal.1)?);
        Some(((sb, sr as u8), (gb, gr as u8)))
    }

    /// The setup's super A* (0x00A4D8E0 on a two-level grid whose ends' parents differ, with no super route yet): a
    /// call of its own, answering 4 with the route (the active byte left clear) or 5 with none. None where there is no
    /// second-level search to make (one level, or the same parent).
    pub(super) fn super_setup(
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
    /// nodes, start first; none is the answer 5. A super route of more than 5 nodes masks the first level to its
    /// corridor; of 26 or more the plan is to the entrance under its middle node, the start keeping its entrance's own
    /// place.
    pub(super) fn first_setup(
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
    /// Its answer (`ReplanLongRoute` 0x00A4DDA0): 4 once planned, whether or not the search found the rest (its result
    /// is not tested); 8 for a goal with no region, before anything is dropped; 5 for a goal with no block, after the
    /// two nodes are dropped. True for the 4.
    pub(crate) fn replan(&self, nodes: &mut Vec<(u32, u8)>, supers: &[(u32, u8)], goal: (i32, i32), m: Mover) -> bool {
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
            nodes.reserve(rest.len().saturating_sub(1));
            for node in rest {
                if nodes.last() != Some(&node) {
                    nodes.push(node);
                }
            }
        }
        true
    }

    /// The setup of a path between two cells (0x00A4D8E0, its first two calls; lib-agent-2's pf3 section 2b), as cells:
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
    ///
    /// A cell for each node, the start's and goal's own cells for the first and the last where the plan is to the goal.
    #[cfg(test)]
    pub(crate) fn coarse_route(&self, start: (i32, i32), goal: (i32, i32)) -> Coarse {
        let m = Mover::default();
        let Some((from, to)) = self.end_nodes(start, goal) else {
            return Coarse::Nowhere;
        };
        if from == to {
            return Coarse::Same;
        }
        let supers = match self.super_setup(from, to, start, goal, m) {
            Some(None) => return Coarse::Nowhere,
            Some(Some(route)) => route,
            None => Vec::new(),
        };
        let Some(nodes) = self.first_setup(from, to, start, goal, &supers, m) else {
            return Coarse::Nowhere;
        };
        let midway = supers.len() > SUPER_MIDPOINT_OVER;
        let last = nodes.len() - 1;
        let cells = nodes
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
