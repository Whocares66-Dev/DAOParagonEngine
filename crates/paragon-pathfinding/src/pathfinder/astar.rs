use crate::grid::WalkGrid;
use crate::path_search::EngineHeap;
use crate::path_search::HeapItem;
use crate::path_search::HeapState;
use crate::path_search::Mover;
use crate::path_search::pushed_g2;
use crate::path_search::relaxed_g2;
use crate::stopwatch::Clock;
use crate::stopwatch::Stopwatch;

/// The A*'s weight on the estimate, the double at 0xAFEBC0 (`AbstractSearch::PushOpenNode` 0x00A53394):
/// 1.2000000476837158, the float 1.2 widened, not the double nearest 1.2.
pub(crate) const ESTIMATE_WEIGHT: f64 = 1.2f32 as f64;

/// The direction code of the fine search's start word: 4, "no step" (`3 dx + dy + 4` of no step; the start's word made
/// at 0x00A55680, `OR EAX, 0xFFFE8000` then `SHL EAX, 0xD` setting bit 28 of the code's bits 26 to 29).
pub(crate) const NO_STEP: u8 = 4;

/// The direction code of the (-1, -1) step, 0, which the push never charges a turn into or out of (0x00A5534D to
/// 0x00A55369 test both codes against 0).
const UNCHARGED_STEP: u8 = 0;

/// Sentinel for an empty table slot or a root node with no parent.
const EMPTY_INDEX: u32 = u32::MAX;
const NO_PARENT: u32 = u32::MAX;

/// Initial dense node capacity for fine and coarse A* searches to avoid early small resizes.
const INITIAL_FINE_NODES: usize = 64;
const INITIAL_COARSE_NODES: usize = 16;

/// Whether the fine search's push (0x00A552E0) charges the 1.0 of a change of direction for a step of code `step` out
/// of a node reached by a step of code `parent`: the codes differ and neither is [`UNCHARGED_STEP`].
pub(crate) fn turns(step: u8, parent: u8) -> bool {
    step != parent && step != UNCHARGED_STEP && parent != UNCHARGED_STEP
}

#[derive(Clone, Copy)]
struct Slot<K> {
    key: K,
    index: u32,
}

trait TableKey: Copy + Eq {
    fn hash_key(self) -> usize;
    fn sentinel() -> Self;
}

impl TableKey for u32 {
    #[inline]
    fn hash_key(self) -> usize {
        let h = self.wrapping_mul(0x9E37_79B9);
        (h ^ (h >> 16)) as usize
    }

    #[inline]
    fn sentinel() -> Self {
        0
    }
}

impl TableKey for (u32, u8) {
    #[inline]
    fn hash_key(self) -> usize {
        let packed = (u64::from(self.0) << 8) | u64::from(self.1);
        let h = packed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        (h ^ (h >> 32)) as usize
    }

    #[inline]
    fn sentinel() -> Self {
        (0, 0)
    }
}

/// Compact open-addressed table mapping a sparse cell or coarse node key to a dense `u32` node index.
struct KeyTable<K: TableKey> {
    slots: Vec<Slot<K>>,
    len: usize,
}

impl<K: TableKey> KeyTable<K> {
    fn with_capacity(min_slots: usize) -> Self {
        let cap = min_slots.max(8).next_power_of_two();
        Self {
            slots: vec![
                Slot {
                    key: K::sentinel(),
                    index: EMPTY_INDEX,
                };
                cap
            ],
            len: 0,
        }
    }

    #[inline]
    fn get_or_insert(&mut self, key: K, next_index: u32) -> (usize, bool) {
        let mask = self.slots.len() - 1;
        let mut i = key.hash_key() & mask;
        loop {
            let slot = self.slots[i];
            if slot.index == EMPTY_INDEX {
                self.slots[i] = Slot { key, index: next_index };
                self.len += 1;
                if self.len * 2 >= self.slots.len() {
                    self.grow();
                }
                return (next_index as usize, true);
            }
            if slot.key == key {
                return (slot.index as usize, false);
            }
            i = (i + 1) & mask;
        }
    }

    #[cold]
    fn grow(&mut self) {
        let new_cap = self.slots.len() * 2;
        let mask = new_cap - 1;
        let mut new_slots = vec![
            Slot {
                key: K::sentinel(),
                index: EMPTY_INDEX,
            };
            new_cap
        ];
        for slot in &self.slots {
            if slot.index == EMPTY_INDEX {
                continue;
            }
            let mut i = slot.key.hash_key() & mask;
            while new_slots[i].index != EMPTY_INDEX {
                i = (i + 1) & mask;
            }
            new_slots[i] = *slot;
        }
        self.slots = new_slots;
    }
}

/// Packed state of a visited fine-search node: coordinates, parent index, half-cell g, and arrival step code.
#[derive(Clone, Copy)]
struct FineNode {
    row: i32,
    col: i32,
    parent: u32,
    g2: u16,
    code: u8,
}

impl WalkGrid {
    /// The cells of the cheapest walk from one cell to another by the fine search's rules, the
    /// start's and the goal's included; none if there is none (the coarse level's 8 for an end of kind
    /// 9 or more: nothing can step from a 9 or onto one).
    #[cfg(test)]
    pub fn search(&self, start: (i32, i32), goal: (i32, i32), m: impl Into<Mover>) -> Option<Vec<(i32, i32)>> {
        let m = m.into();
        self.fine_search(start, goal, m, true)
            .filter(|(_, complete)| *complete)
            .map(|(cells, _)| cells)
    }

    /// `WalkGrid::search`, and where the goal cannot be reached the cells to the nearest one that can: the fine search
    /// (0x00A555B0) ends a failed search by building its path from the best node it kept (read: the path is built from
    /// a node kept at the end, and 0x00A4D1F0 walks it, counting the failure, instead of answering 5). That node is the
    /// pushed node of the smallest heuristic, the first found among equals (lib-agent-2): the search starts with the
    /// start kept (0x00A555F1, its heuristic from the cost object's slot +8, 0x00A555FD); each node the neighbour-add
    /// pushes (0x00A552E0, sibling 0x00A55480) has the same heuristic taken (0x00A5531C) and replaces the kept node
    /// only when strictly smaller (0x00A55452-0x00A55465); on failure 0x00A54EF0 builds the path to it. The flag is
    /// whether the goal itself was reached. None for a start that is the best.
    ///
    /// The search is the engine's (lib-agent-2's pf3 section 3c):
    /// - a node is a dword: g and the heuristic each truncated to half a cell (bits 0 to 12 and 13 to 25), and the
    ///   direction code of the step that reached it (bits 26 to 29, `3 dx + dy + 4`: [`NO_STEP`] for the start, whose
    ///   word the search makes with code 4 at 0x00A55680, and [`UNCHARGED_STEP`] for the (-1, -1) step), so f is
    ///   `0.5 (g2 + h2)` (0x00A536A0);
    /// - **a change of direction costs 1.0** ([`turns`]): a step whose code differs from its parent's, neither being
    ///   [`UNCHARGED_STEP`], is charged one more (0x00A5534D to 0x00A55369), and the sum is truncated to half a cell as
    ///   it is stored; so the first step out of the start pays the turn unless it is the (-1, -1) step;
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
    pub(crate) fn fine_search(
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
        let estimate = |r: i32, c: i32| {
            let (dr, dc) = ((r - goal.0).abs() as f32, (c - goal.1).abs() as f32);
            dr.max(dc) + 0.5 * dr.min(dc)
        };
        // Truncated to half a cell, in a 13-bit field (0x00A552E0).
        let half = |v: f32| (v * 2.0).clamp(0.0, 4095.0) as u16;
        let cell_id = |r: i32, c: i32| (r * self.columns + c) as u32;

        // Store visited nodes densely instead of allocating O(columns * rows) arrays per leg.
        let mut table = KeyTable::<u32>::with_capacity(INITIAL_FINE_NODES * 2);
        let mut nodes = Vec::with_capacity(INITIAL_FINE_NODES);
        let mut open = EngineHeap::with_keys(INITIAL_FINE_NODES);

        table.get_or_insert(cell_id(start.0, start.1), 0);
        nodes.push(FineNode {
            row: start.0,
            col: start.1,
            parent: NO_PARENT,
            g2: 0,
            code: NO_STEP,
        });
        let start_estimate = estimate(start.0, start.1);
        open.push(HeapItem {
            f: 0.5 * f32::from(half(start_estimate)),
            g: 0.0,
            key: 0,
        });
        let mut best = (start_estimate, 0usize);
        let mut reached = None;
        let watch = Stopwatch::start(&self.clock, m.budget);
        'search: while let Some(top) = open.pop() {
            let current = nodes[top.key];
            let (r, c) = (current.row, current.col);
            if (r, c) == goal {
                reached = Some(top.key);
                break;
            }
            let here = f32::from(current.g2) * 0.5;
            // GetSuccessors' order (0x00A461A0; the node word's high half is the column x, the low the row y): (x+1,
            // y), (x-1, y), (x, y+1), (x, y-1), then (x-1, y-1), (x+1, y-1), (x-1, y+1), (x+1, y+1). A cell here is
            // (row, column) with the row along y.
            for (dr, dc) in [(0, 1), (0, -1), (1, 0), (-1, 0), (-1, -1), (-1, 1), (1, -1), (1, 1)] {
                'neighbour: {
                    let (nr, nc) = (r + dr, c + dc);
                    if !self.step_ok((r, c), (nr, nc), m, penalties) {
                        break 'neighbour;
                    }
                    let (next, inserted) = table.get_or_insert(cell_id(nr, nc), nodes.len() as u32);
                    if !inserted && open.state(next) == HeapState::Closed {
                        break 'neighbour;
                    }
                    let step = ((3 * dc + dr + 4) & 15) as u8;
                    let cost = here + self.step_cost((nr, nc), dr != 0 && dc != 0, m, penalties, goal);
                    // The push (0x00A552E0) adds the turn's 1.0; the relaxation of an open node (0x00A55480) does not,
                    // and acts only where the node's stored g (times 0.5) is strictly greater than that sum.
                    if inserted {
                        let low = pushed_g2(cost, turns(step, current.code));
                        nodes.push(FineNode {
                            row: nr,
                            col: nc,
                            parent: top.key as u32,
                            g2: low,
                            code: step,
                        });
                        let h = estimate(nr, nc);
                        open.push(HeapItem {
                            f: 0.5 * f32::from(low + half(h)),
                            g: 0.5 * f32::from(low),
                            key: next,
                        });
                        // The kept node, replaced on a push only by a strictly smaller heuristic
                        // (0x00A55452-0x00A55465).
                        if h < best.0 {
                            best = (h, next);
                        }
                    } else {
                        let Some(low) = relaxed_g2(nodes[next].g2, cost) else {
                            break 'neighbour;
                        };
                        nodes[next].g2 = low;
                        nodes[next].code = step;
                        nodes[next].parent = top.key as u32;
                        let h = estimate(nr, nc);
                        open.relax(HeapItem {
                            f: 0.5 * f32::from(low + half(h)),
                            g: 0.5 * f32::from(low),
                            key: next,
                        });
                    }
                }
                // After each neighbour the environment's slot +0x10 asks the stopwatch (0x00A555B0): out of time, the
                // leg fails at the node it kept.
                if watch.out(&self.clock) {
                    break 'search;
                }
            }
        }
        let end_key = reached.unwrap_or(best.1);
        let mut len = 1usize;
        let mut cur = end_key;
        while nodes[cur].parent != NO_PARENT {
            cur = nodes[cur].parent as usize;
            len += 1;
        }
        let mut cells = Vec::with_capacity(len);
        let mut cur = end_key;
        loop {
            let n = nodes[cur];
            cells.push((n.row, n.col));
            if n.parent == NO_PARENT {
                break;
            }
            cur = n.parent as usize;
        }
        cells.reverse();
        Some((cells, reached.is_some()))
    }
}

/// The generic A* (0x00A53440, shared by the first level's environment and the second's): from a node to the goal
/// over `edges`, a step costing `step`, the estimate weighed by [`ESTIMATE_WEIGHT`].
/// The route's nodes, the start first (the engine's output is goal-first and its callers reverse it); the popped goal
/// ends it. The records are the engine's (0x00A52470): a node unseen is pushed, an open one relaxed only by a lower g,
/// a closed one skipped (no reopening). The start's f is its estimate unweighted. The order of the open list is
/// [`EngineHeap`]'s. The stopwatch is asked after each neighbour ([`Mover::budget`]): out, there is no route.
pub(crate) fn coarse_astar<I>(
    from: (u32, u8),
    to: (u32, u8),
    edges: impl Fn((u32, u8)) -> I,
    step: impl Fn((u32, u8), (u32, u8)) -> f32,
    estimate: impl Fn((u32, u8)) -> f32,
    budget: Option<f32>,
    clock: &Clock,
) -> Option<Vec<(u32, u8)>>
where
    I: IntoIterator<Item = (u32, u8)>,
{
    if from == to {
        return Some(vec![from]);
    }
    // The call's stopwatch (0x00A53440): out of time, the level has no route (5).
    let watch = Stopwatch::start(clock, budget);
    // Records by node: a dense key for the heap.
    let mut keys = KeyTable::<(u32, u8)>::with_capacity(INITIAL_COARSE_NODES * 2);
    let mut nodes: Vec<(u32, u8)> = Vec::with_capacity(INITIAL_COARSE_NODES);
    let mut parent: Vec<u32> = Vec::with_capacity(INITIAL_COARSE_NODES);
    keys.get_or_insert(from, 0);
    nodes.push(from);
    parent.push(NO_PARENT);
    let mut open = EngineHeap::with_keys(INITIAL_COARSE_NODES);
    open.push(HeapItem {
        f: estimate(from),
        g: 0.0,
        key: 0,
    });
    while let Some(top) = open.pop() {
        let node = nodes[top.key];
        if node == to {
            let mut len = 1usize;
            let mut at = top.key;
            while parent[at] != NO_PARENT {
                at = parent[at] as usize;
                len += 1;
            }
            let mut route = Vec::with_capacity(len);
            let mut at = top.key;
            loop {
                route.push(nodes[at]);
                let prev = parent[at];
                if prev == NO_PARENT {
                    break;
                }
                at = prev as usize;
            }
            route.reverse();
            return Some(route);
        }
        // The g the record holds (its heap item's, lowered with it by a relax): the exe keeps it once.
        let g = top.g;
        for next in edges(node) {
            let (key, inserted) = keys.get_or_insert(next, nodes.len() as u32);
            if inserted {
                let g_next = g + step(node, next);
                nodes.push(next);
                parent.push(top.key as u32);
                // `AbstractSearch::PushOpenNode` (0x00A53340): g is the parent's g plus the step's cost, stored as
                // a float (0x00A5337A); f is the cost from the node to the goal (the same environment call, the
                // goal's, 0x00A53392) times the weight plus that g, rounded to the float once as it is stored
                // (0x00A5339F); the parent is noted (0x00A533A4) and the node pushed (`AStarSearch::HeapPush`
                // 0x00A53200).
                open.push(HeapItem {
                    f: (f64::from(g_next) + ESTIMATE_WEIGHT * f64::from(estimate(next))) as f32,
                    g: g_next,
                    key,
                });
            } else if open.state(key) == HeapState::Open {
                let g_next = g + step(node, next);
                // `AbstractSearch::RelaxOpenNode` (0x00A533C0): f lowered by the g saved, the parent noted.
                if open.relax_open_node(key, g_next) {
                    parent[key] = top.key as u32;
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
