//! The pathfinder's pieces that need no grid: who moves ([`Mover`]), the open list both A*s share ([`EngineHeap`]), the fine
//! search's stored costs and the corner tests (DAOLib dev/PATHFINDING.md). The walk grid itself, its searches and its
//! smoothing are the app's movement/walkgrid.rs, over the layout DAOLib reads.

/// A mover as the pathfinder sees it: its personal space (apr_base's PerSpace, the exe's vslot 0x9C; IsFree
/// reads `size * 0.5` as the radius), and its class byte (`creature+0xC90 != 0`, the ghost flag), which says whose
/// creature stamps it minds: kind 5 for class 1 (ghosts see only ghosts), kind 6 for class 0 (everyone else); and the
/// search's time limit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mover {
    pub size: f32,
    pub class: u8,
    /// The time limit of every A* call of the search (the second level's, the first level's, each fine leg's), in
    /// seconds: the search object's +0xD0, RequestPath's one argument to the step (0x0073EE4B; the limit's sum at
    /// 0x0073EDEA, `crate::scripting::route::mover_of`). Each call restarts the stopwatch (+0xCC, the limiter's slot +4 at
    /// the head of `AbstractSearch::Search` 0x00A53440 and of the fine search 0x00A555B0) and, after each neighbour, stops
    /// when the limit is below the time elapsed (the limiter's slot +0x10): a coarse level then has no route (5), a fine
    /// leg has failed (path +0x48 one more; two in a row give up). DAOLib dev/PATHFINDING.md section 11. None is no limit:
    /// a walk no creature makes ([`Mover::default`]) and the tests.
    pub budget: Option<f32>,
}

impl Default for Mover {
    /// Stand-in size, for a walk with no creature to give its own (`crate::scripting::route::mover_of` does): a click's path in a
    /// level shown without scripts, the formation's spots and a safe place a script asks (their callbacks carry no creature).
    fn default() -> Self {
        Self {
            size: 0.5,
            class: 0,
            budget: None,
        }
    }
}

/// What the melee-ring spot of a placeable depends on besides its patch ([`WalkGrid::melee_ring_spot`](crate::ai::pathfinding::grid::WalkGrid::melee_ring_spot)): the user's
/// PersonalSpace, the placeable template's InteractRadius, and whether it is a door (`placeable_types.BaseType` 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UseRing {
    pub personal_space: f32,
    pub interact: f32,
    pub door: bool,
    /// The door is an area transition (`CCPlaceable::HasLosMask` 0x0074D250, `crate::game::combat::attack::line_of_sight::has_los_mask`): its extra is 0.25.
    pub area_transition: bool,
    /// The spot's 5th argument (0x0074F240's `param_5`), set by ApproachMelee's second ask, after a walk to the first
    /// spot was barred (answer 6) by the placeable itself (0x007AA560 asks `(.., 1, 1)` instead of `(.., 1, 0)`): the
    /// line spot and the near side's are not tried and the far side's is, with its free and sight tests as ever (read
    /// 2026-10-20: with the argument set 0x0074F240 jumps past the line spot's and the near side's tests to the spot
    /// behind, 0x0074F4D3). So a user cut off from the near side by the door's own patch is sent round to the side it
    /// can reach. Where the placeable has no patch the line spot is the only spot and is skipped: the safe location
    /// about the placeable follows.
    pub retry: bool,
    /// The radius of the circle about the placeable `MeleeRingSpot` (0x0074F240) makes its one spot on where the patch gives
    /// none (0x0074F2F9..0x0074F324): 4 times the user's PersonalSpace, or a body bag's ([`crate::world::doors::use_circle_radius`]).
    pub circle: f32,
}

impl Mover {
    /// The wide flag (path +0x8D): set by MovementController::Step (0x00A62640, 0x00A626B2) when the parameter at +4,
    /// which is the stamp's radius 0.6 x PersonalSpace (0x00A62730), is over the grid's cell size (0x00A46980), and never
    /// cleared in a path's life; DAOLib's dev/PATHFINDING.md section 12. So a mover is wide when `0.6 * size > cell`,
    /// PersonalSpace over 0.83 on a 0.5 m grid: bears and drakes, not humans, wolves or Mabari. (The straight walk's own
    /// `wide` is the full PersonalSpace over the cell, World +0xC8: [`WalkGrid::direct`](crate::ai::pathfinding::grid::WalkGrid::direct).)
    pub fn is_wide(self, cell: f32) -> bool {
        RADIUS_FACTOR * self.size > cell
    }

    /// The controller's +4 (0x00A62730): the stamp's radius, max(0.6 x PersonalSpace, 0.1), as the creature stamps take it
    /// (`stamps::CreatureStamp::radius`, 0x006A2A40).
    pub fn stamp_radius(self) -> f32 {
        (RADIUS_FACTOR * self.size).max(MIN_RADIUS)
    }

    /// The kind of the stamp that is its own class's (0x00A469C0: `sete al; add al,5`).
    pub fn own_stamp(self) -> u8 {
        if self.class != 0 { 5 } else { 6 }
    }
}

/// A new node's g as the fine search's push stores it (0x00A552E0): the parent's g plus the step's cost, and 1.0 more
/// for a turn (0x00A5534D), truncated to half a cell in the 13-bit field.
pub fn pushed_g2(cost: f32, turn: bool) -> u16 {
    ((cost + if turn { 1.0 } else { 0.0 }) * 2.0).clamp(0.0, 4095.0) as u16
}

/// An open node's g after the fine search's relaxation (0x00A55480): none unless its stored g (times 0.5) is strictly
/// greater than the parent's g plus the step's cost, which carries NO turn cost, then that sum truncated as the push
/// does.
pub fn relaxed_g2(stored: u16, cost: f32) -> Option<u16> {
    (f32::from(stored) * 0.5 > cost).then(|| (cost * 2.0).clamp(0.0, 4095.0) as u16)
}

/// Whether the angle at `p2` is obtuse (0x00A4BAA0): the squares of the two sides together are under the square of
/// the third.
pub fn corner_is_obtuse(p1: (i32, i32), p2: (i32, i32), p3: (i32, i32)) -> bool {
    let squared = |a: (i32, i32), b: (i32, i32)| ((a.0 - b.0).pow(2) + (a.1 - b.1).pow(2)) as i64;
    squared(p1, p2) + squared(p2, p3) < squared(p1, p3)
}

/// An entry of the open list: its f, its g (for the tie) and the key of the node it stands for.
#[derive(Clone, Copy)]
pub struct HeapItem {
    pub f: f32,
    pub g: f32,
    pub key: usize,
}

/// Where a key stands in an [`EngineHeap`] (0x00A52470's states: 2 unseen, 0 open, 1 closed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeapState {
    Unseen,
    Open,
    Closed,
}

/// The engine's open list, both A*s' (lib-agent-2's pf3 section 3b, read at 0x00A52350, 0x00A53700, 0x00A54B80,
/// 0x00A54CD0): a plain binary min-heap on f with no insertion counter. `worse(x, y)` is f(x) over f(y) by more than
/// 0.001, or the f's within it and g(x) under g(y) by more than 0.001, so among equal f the larger g comes first and
/// a full tie is decided by the heap's shape alone. A child rises only when strictly better than its parent; sifting
/// down takes the left child unless the right is strictly better, and swaps only when the child is strictly better.
/// A popped key is closed; a relaxed one is sifted up from its place: the fine search's relaxation finds the index by a
/// scan (0x00A55280) and sifts up with 0x00A54B80, the generic levels' is 0x00A533C0.
/// The open list's tie tolerance: the double 0.001 at 0x00AE7118, loaded by `IsWorse` (0x00A52350) at 0x00A5235A.
pub const HEAP_TOLERANCE: f64 = 0.001;

pub struct EngineHeap {
    items: Vec<HeapItem>,
    /// By key: the index in `items`, or `UNSEEN` or `CLOSED`.
    at: Vec<u32>,
}

impl EngineHeap {
    const UNSEEN: u32 = u32::MAX;
    const CLOSED: u32 = u32::MAX - 1;

    /// An empty list for `keys` keys (more are made room for as they are pushed).
    pub fn with_keys(keys: usize) -> Self {
        Self {
            items: Vec::new(),
            at: vec![Self::UNSEEN; keys],
        }
    }

    pub fn state(&self, key: usize) -> HeapState {
        match self.at.get(key).copied().unwrap_or(Self::UNSEEN) {
            Self::UNSEEN => HeapState::Unseen,
            Self::CLOSED => HeapState::Closed,
            _ => HeapState::Open,
        }
    }

    /// `Pathfinding::AStarSearch::IsWorse` (0x00A52350), on the x87 stack, so in double against the double at 0x00AE7118
    /// ([`HEAP_TOLERANCE`]): x is worse where its f is above y's f + tolerance (`TEST AH, 0x41` at 0x00A52368); else not
    /// where its f is at or below y's f - tolerance (0x00A52383) or at or above y's f + tolerance (0x00A52390), both bounds
    /// strict; else where its g is below y's g - tolerance (0x00A523A1). Each `JP` is taken on an unordered compare too, so
    /// an f that is not a number is never worse, and a g that is not a number decides not worse.
    pub fn worse(x: &HeapItem, y: &HeapItem) -> bool {
        let (xf, yf, xg, yg) = (f64::from(x.f), f64::from(y.f), f64::from(x.g), f64::from(y.g));
        if xf > yf + HEAP_TOLERANCE {
            return true;
        }
        if !(yf - HEAP_TOLERANCE < xf && xf < yf + HEAP_TOLERANCE) {
            return false;
        }
        xg < yg - HEAP_TOLERANCE
    }

    fn swap(&mut self, i: usize, j: usize) {
        self.items.swap(i, j);
        self.at[self.items[i].key] = i as u32;
        self.at[self.items[j].key] = j as u32;
    }

    fn sift_up(&mut self, mut i: usize) {
        while i != 0 {
            let parent = (i - 1) / 2;
            if !Self::worse(&self.items[parent], &self.items[i]) {
                break;
            }
            self.swap(parent, i);
            i = parent;
        }
    }

    fn sift_down(&mut self, mut i: usize) {
        loop {
            let left = 2 * i + 1;
            if left >= self.items.len() {
                break;
            }
            let right = left + 1;
            let child = if right < self.items.len() && Self::worse(&self.items[left], &self.items[right]) {
                right
            } else {
                left
            };
            if !Self::worse(&self.items[i], &self.items[child]) {
                break;
            }
            self.swap(i, child);
            i = child;
        }
    }

    /// Adds a key that is unseen.
    pub fn push(&mut self, item: HeapItem) {
        if item.key >= self.at.len() {
            self.at.resize(item.key + 1, Self::UNSEEN);
        }
        self.items.push(item);
        let last = self.items.len() - 1;
        self.at[item.key] = last as u32;
        self.sift_up(last);
    }

    /// Replaces an open key's entry by a better one and sifts it up from its place, as the fine search's
    /// `Pathfinding::FineSearch::SiftUpNode` (0x00A55280) does: it scans the list for the node's place (0x00A552BB) and
    /// sifts up from it (`HeapSiftUp` 0x00A54B80, 0x00A552C8). The place is read from `at` instead of scanned for: a key
    /// is in the list at most once, so the scan's first match is the only one. The key must be open: the exe's scan runs
    /// off the end without a sift for a node not in the list (0x00A55295, 0x00A552A1), a case not ported, since the
    /// one caller (`RelaxOpenNode` 0x00A55480) is reached from the search (0x00A55788) only for a node whose state is open.
    pub fn relax(&mut self, item: HeapItem) {
        let i = self.at[item.key] as usize;
        self.items[i] = item;
        self.sift_up(i);
    }

    /// `Pathfinding::AbstractSearch::RelaxOpenNode` (0x00A533C0), the generic levels' relaxation of an open key: only where the
    /// new g (the parent's g plus the step's cost, rounded to a float, 0x00A533F4) is strictly below the key's g (`FCOM`, `JP`
    /// at 0x00A53408, so a g that is not a number relaxes nothing) is the entry changed. Its f is lowered by the g saved,
    /// f - (g - new g) rounded to the float once (0x00A5340A-0x00A53414), not recomputed from the estimate; its g becomes the
    /// new one (0x00A53416) and it is sifted up from its place (`AStarSearch::HeapUpdate` 0x00A53290). Answers whether it was
    /// relaxed, for the caller to note the new parent (0x00A5341C) and g. The key must be open.
    pub fn relax_open_node(&mut self, key: usize, g: f32) -> bool {
        let old = self.items[self.at[key] as usize];
        if g.partial_cmp(&old.g) != Some(std::cmp::Ordering::Less) {
            return false;
        }
        let f = (f64::from(old.f) - (f64::from(old.g) - f64::from(g))) as f32;
        self.relax(HeapItem { f, g, key });
        true
    }

    pub fn pop(&mut self) -> Option<HeapItem> {
        let top = *self.items.first()?;
        let last = self.items.pop()?;
        self.at[top.key] = Self::CLOSED;
        if !self.items.is_empty() {
            self.items[0] = last;
            self.at[last.key] = 0;
            self.sift_down(0);
        }
        Some(top)
    }
}

/// The stamp's radius over PersonalSpace (the double at 0x00B0F500).
pub const RADIUS_FACTOR: f32 = 0.6;

/// The least stamp radius, in metres (the double at 0x00AE7D70).
pub const MIN_RADIUS: f32 = 0.1;

/// The extra metres `MovementPath::SetRadius` (0x00A62730) asks the record size for, past the stamp radius: the ring's widest
/// band (`GetStampRecordSize` is called with radius + 1.0).
pub const RECORD_MARGIN: f32 = 1.0;

/// The bits of a record byte: one per visited cell (`GetStampRecordSize` 0x00A468F0 multiplies by 0.125).
pub const CELLS_PER_BYTE: f32 = 8.0;

/// `Pathfinding::World::GetStampRecordSize` (0x00A468F0): the bytes of a stamp record for a radius, one bit for each cell of
/// the square of side ceil(2r / cell) on the area's walk grid. `grid` is the one `AreaGridMap::Find` (0x00A486A0, CALL at
/// 0x00A468F7) gives for the area: none, or one of no columns (+0x20) or no rows (+0x24), answers -1 (0x00A468FE to
/// 0x00A46910, 0x00A46979). The side's square is the integer `IMUL` (0x00A46945), wrapping.
pub fn get_stamp_record_size(grid: Option<&crate::ai::pathfinding::grid::WalkGrid>, radius: f32) -> i32 {
    let Some(grid) = grid.filter(|g| g.columns > 0 && g.rows > 0) else {
        return -1;
    };
    let side = ((radius + radius) / grid.cell).ceil() as i32;
    (side.wrapping_mul(side) as f32 / CELLS_PER_BYTE).ceil() as i32
}

/// The cell size, in metres, `GetCellSize` (0x00A46980) answers for an area without a usable walk grid (the float at
/// 0x00AE7104).
pub const DEFAULT_CELL_SIZE: f32 = 0.5;

/// `Pathfinding::World::GetCellSize` (0x00A46980): the cell size (+0x30) of the area's walk grid. `grid` is the one
/// `AreaGridMap::Find` (0x00A486A0, CALL at 0x00A46987) gives for the area: none, or one of no columns (+0x20) or no rows
/// (+0x24), answers [`DEFAULT_CELL_SIZE`] (0x00A4698E to 0x00A469A0, 0x00A469A8).
pub fn get_cell_size(grid: Option<&crate::ai::pathfinding::grid::WalkGrid>) -> f32 {
    grid.filter(|g| g.columns > 0 && g.rows > 0)
        .map_or(DEFAULT_CELL_SIZE, |g| g.cell)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_push_charges_a_turn_and_the_relaxation_does_not() {
        // 0x00A552E0 adds 1.0 for a turn; 0x00A55480 adds none and acts only on a strictly smaller g.
        assert_eq!(pushed_g2(1.5, false), 3);
        assert_eq!(pushed_g2(1.5, true), 5);
        assert_eq!(relaxed_g2(5, 1.9), Some(3));
        assert_eq!(relaxed_g2(5, 2.5), None, "equal is no relaxation");
        assert_eq!(relaxed_g2(5, 3.0), None);
        // Truncated to half a cell as the push does.
        assert_eq!(relaxed_g2(8, 2.9), Some(5));
    }

    /// `MovementPath::Step` (0x00A62640) sets the wide flag (+0x8D) only where the stamp radius is strictly over the cell
    /// (0x00A626A3 FCOMP; `TEST AH,5; JP` skips on cell >= radius): a radius equal to the cell is not wide.
    #[test]
    fn movement_path_step_makes_a_mover_wide_only_past_the_cell() {
        let m = Mover {
            size: 1.0,
            class: 0,
            budget: None,
        };
        let radius = RADIUS_FACTOR * m.size;
        assert!(!m.is_wide(radius), "equal is not wide");
        assert!(!m.is_wide(radius + 0.01));
        assert!(m.is_wide(radius - 0.01));
    }

    fn item(f: f32, g: f32, key: usize) -> HeapItem {
        HeapItem { f, g, key }
    }

    /// `IsWorse` (0x00A52350) compares in double against the double 0.001: an f of the float 0.001 over another's 0 is
    /// above it by more than the tolerance (the float is a little over 0.001), so it is worse whatever the g's, where a
    /// comparison in float would call the two f's a tie and look at g.
    #[test]
    fn is_worse_0x00a52350_compares_in_double_with_strict_bounds() {
        /// Fixture: the float nearest 0.001, a little above the double 0.001.
        const JUST_OVER: f32 = 0.001;
        /// Fixture: a g far above the other's.
        const HIGH_G: f32 = 10.0;
        assert!(EngineHeap::worse(&item(JUST_OVER, HIGH_G, 0), &item(0.0, 0.0, 1)));
        // Within the tolerance both ways: g decides.
        /// Fixture: an f within the tolerance of 0.
        const NEAR: f32 = 0.0005;
        assert!(!EngineHeap::worse(&item(NEAR, HIGH_G, 0), &item(0.0, 0.0, 1)));
        assert!(EngineHeap::worse(&item(NEAR, 0.0, 0), &item(0.0, HIGH_G, 1)));
    }

    /// `IsWorse` (0x00A52350): an f over the other's by more than the tolerance is worse whatever the g's (0x00A52368).
    #[test]
    fn is_worse_0x00a52350_takes_a_higher_f_as_worse_whatever_the_g() {
        assert!(EngineHeap::worse(&item(2.0, 100.0, 0), &item(1.0, 0.0, 1)));
        assert!(EngineHeap::worse(&item(1.002, 100.0, 0), &item(1.0, 0.0, 1)));
        // Within the tolerance above: not decided by f.
        assert!(!EngineHeap::worse(&item(1.0005, 100.0, 0), &item(1.0, 0.0, 1)));
    }

    /// `IsWorse` (0x00A52350): an f at or below the other's less the tolerance is not worse, whatever the g's (0x00A52383):
    /// a g far below the other's, which would be worse among equal f, does not count.
    #[test]
    fn is_worse_0x00a52350_takes_a_lower_f_as_not_worse_whatever_the_g() {
        assert!(!EngineHeap::worse(&item(1.0, 0.0, 0), &item(2.0, 100.0, 1)));
        assert!(!EngineHeap::worse(&item(0.998, 0.0, 0), &item(1.0, 100.0, 1)));
        // Within the tolerance below: g decides, and the lower g is worse.
        assert!(EngineHeap::worse(&item(0.9995, 0.0, 0), &item(1.0, 100.0, 1)));
    }

    /// `IsWorse` (0x00A52350): among f's within the tolerance, worse only where g is below the other's g less the tolerance,
    /// strictly (0x00A523A1): an equal g, or one within the tolerance, is not worse.
    #[test]
    fn is_worse_0x00a52350_decides_a_tie_of_f_by_a_strictly_lower_g() {
        assert!(EngineHeap::worse(&item(1.0, 1.0, 0), &item(1.0, 2.0, 1)));
        assert!(EngineHeap::worse(&item(1.0, 1.998, 0), &item(1.0, 2.0, 1)));
        assert!(!EngineHeap::worse(&item(1.0, 2.0, 0), &item(1.0, 2.0, 1)));
        assert!(!EngineHeap::worse(&item(1.0, 1.9995, 0), &item(1.0, 2.0, 1)));
        assert!(!EngineHeap::worse(&item(1.0, 3.0, 0), &item(1.0, 2.0, 1)));
    }

    /// `IsWorse` (0x00A52350): every compare of f is unordered where an f is not a number, so the first falls through
    /// (0x00A5236B) and both `JP`s go to the not-worse exit (0x00A52383, 0x00A52390): not worse on either side, even with
    /// a g that would be worse in a tie.
    #[test]
    fn is_worse_0x00a52350_answers_not_worse_on_an_f_that_is_not_a_number() {
        assert!(!EngineHeap::worse(&item(f32::NAN, 0.0, 0), &item(1.0, 100.0, 1)));
        assert!(!EngineHeap::worse(&item(1.0, 0.0, 0), &item(f32::NAN, 100.0, 1)));
        assert!(!EngineHeap::worse(&item(f32::NAN, 0.0, 0), &item(f32::NAN, 100.0, 1)));
    }

    /// `IsWorse` (0x00A52350): among f's within the tolerance, a g that is not a number, either side, is not worse: the
    /// `JP` at 0x00A523A1 is taken on the unordered compare.
    #[test]
    fn is_worse_0x00a52350_answers_not_worse_on_a_g_that_is_not_a_number() {
        assert!(!EngineHeap::worse(&item(1.0, f32::NAN, 0), &item(1.0, 100.0, 1)));
        assert!(!EngineHeap::worse(&item(1.0, 0.0, 0), &item(1.0, f32::NAN, 1)));
    }

    /// A fine-search node as `HeapNodeWorse` (0x00A53700) reads its word: g and the heuristic in half cells (bits 0 to 12
    /// and 13 to 25), f their sum halved (`NodeF` 0x00A536A0), g the low field halved.
    fn fine_node(g2: u16, h2: u16, key: usize) -> HeapItem {
        item(0.5 * f32::from(g2 + h2), 0.5 * f32::from(g2), key)
    }

    /// `HeapNodeWorse` (0x00A53700): a node whose f is above the other's by more than 0.001 is worse, whatever the g's
    /// (0x00A537BC-0x00A537D2): one half cell more f is enough, even with a far higher g.
    #[test]
    fn heap_node_worse_0x00a53700_takes_a_higher_f_as_worse_whatever_the_g() {
        assert!(EngineHeap::worse(&fine_node(11, 0, 0), &fine_node(0, 10, 1)));
        assert!(EngineHeap::worse(&fine_node(100, 1, 0), &fine_node(0, 100, 1)));
        assert!(EngineHeap::worse(&fine_node(0, 7, 0), &fine_node(6, 0, 1)));
    }

    /// `HeapNodeWorse` (0x00A53700): a node whose f is below the other's is not worse, whatever the g's: below f - 1e-6 the
    /// second compare exits not worse (0x00A5380F to 0x00A53845) before g is read.
    #[test]
    fn heap_node_worse_0x00a53700_takes_a_lower_f_as_not_worse_whatever_the_g() {
        assert!(!EngineHeap::worse(&fine_node(0, 9, 0), &fine_node(10, 0, 1)));
        assert!(!EngineHeap::worse(&fine_node(0, 1, 0), &fine_node(2, 0, 1)));
        assert!(!EngineHeap::worse(&fine_node(0, 0, 0), &fine_node(100, 0, 1)));
    }

    /// `HeapNodeWorse` (0x00A53700): on equal f, a node is worse exactly where its g is below the other's by more than
    /// 0.001 (0x00A53811-0x00A53832): the larger g comes first; one half cell of g decides.
    #[test]
    fn heap_node_worse_0x00a53700_decides_a_tie_of_f_by_a_lower_g() {
        assert!(EngineHeap::worse(&fine_node(4, 6, 0), &fine_node(5, 5, 1)));
        assert!(!EngineHeap::worse(&fine_node(5, 5, 0), &fine_node(4, 6, 1)));
        assert!(EngineHeap::worse(&fine_node(0, 20, 0), &fine_node(20, 0, 1)));
        assert!(!EngineHeap::worse(&fine_node(20, 0, 0), &fine_node(0, 20, 1)));
    }

    /// `HeapNodeWorse` (0x00A53700): on equal f and equal g neither node is worse (the `JNZ` at 0x00A53826 to the 0 exit),
    /// so a full tie is left where the heap's shape puts it.
    #[test]
    fn heap_node_worse_0x00a53700_takes_a_full_tie_as_neither_worse() {
        assert!(!EngineHeap::worse(&fine_node(6, 4, 0), &fine_node(6, 4, 1)));
        assert!(!EngineHeap::worse(&fine_node(6, 4, 1), &fine_node(6, 4, 0)));
        assert!(!EngineHeap::worse(&fine_node(0, 0, 0), &fine_node(0, 0, 1)));
    }

    /// `HeapNodeWorse` (0x00A53700) orders by the whole f, g plus the heuristic (0x00A53788-0x00A537B0, `NodeF`
    /// 0x00A536A0): a higher g with a lower sum is better than a lower g with a higher sum.
    #[test]
    fn heap_node_worse_0x00a53700_orders_by_g_plus_the_heuristic() {
        let far_cheap = fine_node(2, 20, 0);
        let near_dear = fine_node(10, 8, 1);
        assert!(EngineHeap::worse(&far_cheap, &near_dear));
        assert!(!EngineHeap::worse(&near_dear, &far_cheap));
    }

    /// The fine heap's sift-up (0x00A54B80) and sift-down (0x00A54CD0) by `HeapNodeWorse` (0x00A53700): nodes pop by
    /// lowest f, and among equal f the larger g first, whatever order they were pushed in.
    #[test]
    fn heap_node_worse_0x00a53700_pops_the_lowest_f_and_among_equals_the_larger_g() {
        let mut heap = EngineHeap::with_keys(5);
        heap.push(fine_node(0, 12, 0));
        heap.push(fine_node(2, 10, 1));
        heap.push(fine_node(1, 6, 2));
        heap.push(fine_node(8, 4, 3));
        heap.push(fine_node(4, 8, 4));
        let order: Vec<usize> = std::iter::from_fn(|| heap.pop().map(|i| i.key)).collect();
        assert_eq!(order, vec![2, 3, 4, 1, 0]);
    }

    /// The keys in the order the heap pops them.
    fn pop_order(heap: &mut EngineHeap) -> Vec<usize> {
        std::iter::from_fn(|| heap.pop().map(|i| i.key)).collect()
    }

    /// `HeapSiftUp` (0x00A54B80): a node pushed better than every node rises parent by parent ((index - 1) / 2,
    /// 0x00A54BA7) to the top, so it is the next pop.
    #[test]
    fn heap_sift_up_0x00a54b80_raises_the_best_node_to_the_top() {
        let mut heap = EngineHeap::with_keys(0);
        for (key, h2) in [10, 12, 14, 16, 18, 20, 22].into_iter().enumerate() {
            heap.push(fine_node(0, h2, key));
        }
        heap.push(fine_node(0, 2, 7));
        assert_eq!(heap.pop().map(|i| i.key), Some(7));
    }

    /// `HeapSiftUp` (0x00A54B80): a node stops at the first parent that is not worse than it (JZ at 0x00A54C13): pushed
    /// under a worse parent it passes that one, and goes no further than a better root.
    #[test]
    fn heap_sift_up_0x00a54b80_stops_at_the_first_parent_not_worse() {
        let mut heap = EngineHeap::with_keys(0);
        heap.push(fine_node(0, 2, 0));
        heap.push(fine_node(0, 6, 1));
        heap.push(fine_node(0, 4, 2));
        heap.push(fine_node(0, 5, 3));
        assert_eq!(pop_order(&mut heap), vec![0, 2, 3, 1]);
        // Pushed worse than its parent, it stays below it.
        let mut heap = EngineHeap::with_keys(0);
        heap.push(fine_node(0, 2, 0));
        heap.push(fine_node(0, 4, 1));
        assert_eq!(pop_order(&mut heap), vec![0, 1]);
    }

    /// `HeapSiftUp` (0x00A54B80): a child that ties its parent in f and g does not rise (`HeapNodeWorse` answers 0), so the
    /// node pushed first pops first; the rest of a full tie goes by the heap's shape.
    #[test]
    fn heap_sift_up_0x00a54b80_leaves_a_full_tie_below_its_parent() {
        let mut heap = EngineHeap::with_keys(0);
        heap.push(fine_node(2, 4, 0));
        heap.push(fine_node(2, 4, 1));
        heap.push(fine_node(2, 4, 2));
        assert_eq!(pop_order(&mut heap), vec![0, 2, 1]);
    }

    /// `HeapSiftUp` (0x00A54B80): on equal f, a child with a larger g rises over a parent with a smaller one, which
    /// `HeapNodeWorse` (0x00A53700) calls worse.
    #[test]
    fn heap_sift_up_0x00a54b80_raises_the_larger_g_on_equal_f() {
        let mut heap = EngineHeap::with_keys(0);
        heap.push(fine_node(2, 8, 0));
        heap.push(fine_node(6, 4, 1));
        assert_eq!(pop_order(&mut heap), vec![1, 0]);
    }

    /// `HeapSiftUp` (0x00A54B80) as the relaxation's `SiftUpNode` (0x00A55280) calls it: the open node's entry, made better,
    /// rises from its own place past every worse ancestor and stops under the root that is not worse.
    #[test]
    fn heap_sift_up_0x00a54b80_raises_a_relaxed_node_from_its_place() {
        let mut heap = EngineHeap::with_keys(0);
        heap.push(fine_node(0, 2, 0));
        heap.push(fine_node(0, 8, 1));
        heap.push(fine_node(0, 10, 2));
        heap.push(fine_node(0, 12, 3));
        heap.relax(fine_node(0, 4, 3));
        assert_eq!(pop_order(&mut heap), vec![0, 3, 1, 2]);
        // Better than the root too: to the top.
        let mut heap = EngineHeap::with_keys(0);
        heap.push(fine_node(0, 2, 0));
        heap.push(fine_node(0, 8, 1));
        heap.push(fine_node(0, 10, 2));
        heap.push(fine_node(0, 12, 3));
        heap.relax(fine_node(0, 1, 3));
        assert_eq!(heap.pop().map(|i| i.key), Some(3));
    }

    /// `HeapSiftDown` (0x00A54CD0) after each pop (`HeapPop` 0x00A55160): the node moved to the top sinks past every child
    /// it is worse than, so the pops come out by f whatever the push order.
    #[test]
    fn heap_sift_down_0x00a54cd0_keeps_the_best_node_on_top_after_each_pop() {
        let mut heap = EngineHeap::with_keys(0);
        for (key, h2) in [10, 6, 16, 2, 18, 4, 14, 8, 12].into_iter().enumerate() {
            heap.push(fine_node(0, h2, key));
        }
        assert_eq!(pop_order(&mut heap), vec![3, 5, 1, 7, 0, 8, 6, 2, 4]);
    }

    /// `HeapSiftDown` (0x00A54CD0): the right child is taken only where the left is worse than it (0x00A54D72-0x00A54D81);
    /// between two tied children the sinking node goes to the left, which then pops first.
    #[test]
    fn heap_sift_down_0x00a54cd0_takes_the_left_child_on_a_tie() {
        let mut heap = EngineHeap::with_keys(0);
        heap.push(fine_node(0, 2, 0));
        heap.push(fine_node(0, 6, 1));
        heap.push(fine_node(0, 6, 2));
        heap.push(fine_node(0, 10, 3));
        assert_eq!(pop_order(&mut heap), vec![0, 1, 2, 3]);
    }

    /// `HeapSiftDown` (0x00A54CD0): with the right child past the end (0x00A54D15) the left one alone is compared, and a
    /// node worse than it sinks.
    #[test]
    fn heap_sift_down_0x00a54cd0_compares_a_lone_left_child() {
        let mut heap = EngineHeap::with_keys(0);
        heap.push(fine_node(0, 2, 0));
        heap.push(fine_node(0, 4, 1));
        heap.push(fine_node(0, 6, 2));
        assert_eq!(pop_order(&mut heap), vec![0, 1, 2]);
    }

    /// `HeapSiftDown` (0x00A54CD0): a node not worse than the child picked stops (JZ at 0x00A54DF0): one that ties its
    /// child stays above it and pops first.
    #[test]
    fn heap_sift_down_0x00a54cd0_stops_above_a_tied_child() {
        let mut heap = EngineHeap::with_keys(0);
        heap.push(fine_node(0, 2, 0));
        heap.push(fine_node(0, 6, 1));
        heap.push(fine_node(0, 10, 2));
        heap.push(fine_node(0, 6, 3));
        assert_eq!(pop_order(&mut heap), vec![0, 3, 1, 2]);
    }

    /// `HeapSiftDown` (0x00A54CD0): a node with no children (0x00A54D01) stays; the one node left pops next and then the
    /// heap is empty.
    #[test]
    fn heap_sift_down_0x00a54cd0_leaves_a_node_with_no_children() {
        let mut heap = EngineHeap::with_keys(0);
        heap.push(fine_node(0, 2, 0));
        heap.push(fine_node(0, 4, 1));
        assert_eq!(heap.pop().map(|i| i.key), Some(0));
        assert_eq!(heap.state(1), HeapState::Open);
        assert_eq!(heap.pop().map(|i| i.key), Some(1));
        assert!(heap.pop().is_none());
    }

    /// `HeapSiftDown` (0x00A54CD0): between children of equal f the left one of smaller g is worse (`HeapNodeWorse`
    /// 0x00A53700), so the right one of larger g is picked and rises.
    #[test]
    fn heap_sift_down_0x00a54cd0_picks_the_larger_g_on_equal_f() {
        let mut heap = EngineHeap::with_keys(0);
        heap.push(fine_node(0, 2, 0));
        heap.push(fine_node(0, 6, 1));
        heap.push(fine_node(4, 2, 2));
        heap.push(fine_node(0, 10, 3));
        assert_eq!(pop_order(&mut heap), vec![0, 2, 1, 3]);
    }

    /// `SiftUpNode` (0x00A55280): an open node deep in the heap is found (0x00A552BB) and, made better than the top, sifted
    /// up from its place to the top (0x00A552C8): it is the next pop.
    #[test]
    fn sift_up_node_0x00a55280_finds_a_node_anywhere_and_raises_it() {
        let mut heap = EngineHeap::with_keys(0);
        for (key, h2) in [2, 6, 8, 10, 12, 14, 16].into_iter().enumerate() {
            heap.push(fine_node(0, h2, key));
        }
        heap.relax(fine_node(0, 1, 6));
        assert_eq!(heap.pop().map(|i| i.key), Some(6));
        assert_eq!(pop_order(&mut heap), vec![0, 1, 2, 3, 4, 5]);
    }

    /// `SiftUpNode` (0x00A55280) sifts from the node's own place (0x00A552C5): a node relaxed to tie its parent does not
    /// pass it, so the shape after the next pop puts the relaxed node first (had it passed, the parent would).
    #[test]
    fn sift_up_node_0x00a55280_passes_only_worse_ancestors() {
        let mut heap = EngineHeap::with_keys(0);
        heap.push(fine_node(0, 2, 0));
        heap.push(fine_node(0, 6, 1));
        heap.push(fine_node(0, 8, 2));
        heap.push(fine_node(0, 12, 3));
        heap.relax(fine_node(0, 6, 3));
        assert_eq!(pop_order(&mut heap), vec![0, 3, 1, 2]);
    }

    /// `NodeState` (0x00A52470): a node with no record answers unseen (2, 0x00A524BD), whether its key is within the keys
    /// the list was made for or past them.
    #[test]
    fn node_state_0x00a52470_answers_unseen_for_a_node_with_no_record() {
        let heap = EngineHeap::with_keys(4);
        assert_eq!(heap.state(0), HeapState::Unseen);
        assert_eq!(heap.state(3), HeapState::Unseen);
        assert_eq!(heap.state(100), HeapState::Unseen);
    }

    /// `NodeState` (0x00A52470): a node whose state is -1 (popped) answers closed (1, SETZ at 0x00A524AA).
    #[test]
    fn node_state_0x00a52470_answers_closed_for_a_popped_node() {
        let mut heap = EngineHeap::with_keys(2);
        heap.push(item(1.0, 0.0, 0));
        heap.push(item(2.0, 0.0, 1));
        assert_eq!(heap.pop().map(|i| i.key), Some(0));
        assert_eq!(heap.state(0), HeapState::Closed);
        assert_eq!(heap.state(1), HeapState::Open);
    }

    /// `NodeState` (0x00A52470): a node holding an index in the open list answers open (0), wherever in the list it sits.
    #[test]
    fn node_state_0x00a52470_answers_open_for_a_node_in_the_list() {
        let mut heap = EngineHeap::with_keys(0);
        for key in 0..5 {
            heap.push(item(key as f32, 0.0, key));
        }
        for key in 0..5 {
            assert_eq!(heap.state(key), HeapState::Open);
        }
    }

    /// `NodeState` (0x00A52470) as `AbstractSearch::Search` (0x00A53440) reads it: pushed is open, relaxed stays open, popped
    /// is closed for good, a node never pushed stays unseen.
    #[test]
    fn node_state_0x00a52470_follows_a_node_through_the_search() {
        let mut heap = EngineHeap::with_keys(3);
        heap.push(item(5.0, 0.0, 0));
        heap.push(item(3.0, 0.0, 1));
        assert_eq!(heap.state(0), HeapState::Open);
        heap.relax(item(1.0, 0.0, 0));
        assert_eq!(heap.state(0), HeapState::Open);
        assert_eq!(heap.pop().map(|i| i.key), Some(0));
        assert_eq!(heap.state(0), HeapState::Closed);
        assert_eq!(heap.pop().map(|i| i.key), Some(1));
        assert_eq!(heap.state(0), HeapState::Closed);
        assert_eq!(heap.state(1), HeapState::Closed);
        assert_eq!(heap.state(2), HeapState::Unseen);
    }

    /// `RelaxOpenNode` (0x00A533C0): only a g strictly below the node's changes it (JP at 0x00A53408); an equal or higher
    /// one leaves its f and g as they were.
    #[test]
    fn relax_open_node_0x00a533c0_takes_only_a_strictly_lower_g() {
        let mut heap = EngineHeap::with_keys(0);
        heap.push(item(10.0, 4.0, 0));
        assert!(!heap.relax_open_node(0, 4.0));
        assert!(!heap.relax_open_node(0, 5.0));
        let top = heap.pop().unwrap();
        assert_eq!((top.f, top.g), (10.0, 4.0));
    }

    /// `RelaxOpenNode` (0x00A533C0): a new g that is not a number is an unordered compare, and relaxes nothing.
    #[test]
    fn relax_open_node_0x00a533c0_takes_no_g_that_is_not_a_number() {
        let mut heap = EngineHeap::with_keys(0);
        heap.push(item(10.0, 4.0, 0));
        assert!(!heap.relax_open_node(0, f32::NAN));
        let top = heap.pop().unwrap();
        assert_eq!((top.f, top.g), (10.0, 4.0));
    }

    /// `RelaxOpenNode` (0x00A533C0): the f is lowered by the g saved, f - (g - new g) (0x00A5340A-0x00A53414), whatever the
    /// estimate: an entry of f 10 and g 4 relaxed to g 1 has f 7, and g 1 (0x00A53416).
    #[test]
    fn relax_open_node_0x00a533c0_lowers_f_by_the_g_saved() {
        let mut heap = EngineHeap::with_keys(0);
        heap.push(item(10.0, 4.0, 0));
        assert!(heap.relax_open_node(0, 1.0));
        let top = heap.pop().unwrap();
        assert_eq!((top.f, top.g), (7.0, 1.0));
    }

    /// `RelaxOpenNode` (0x00A533C0) sifts the relaxed entry up from its place (`HeapUpdate` 0x00A53290): a last entry whose
    /// f falls under the front's comes out first.
    #[test]
    fn relax_open_node_0x00a533c0_sifts_the_entry_up() {
        let mut heap = EngineHeap::with_keys(0);
        heap.push(item(2.0, 0.0, 0));
        heap.push(item(5.0, 0.0, 1));
        heap.push(item(10.0, 9.0, 2));
        assert!(heap.relax_open_node(2, 0.0));
        assert_eq!(heap.state(2), HeapState::Open);
        let top = heap.pop().unwrap();
        assert_eq!((top.key, top.f, top.g), (2, 1.0, 0.0));
        assert_eq!(heap.pop().map(|i| i.key), Some(0));
        assert_eq!(heap.pop().map(|i| i.key), Some(1));
    }

    #[test]
    fn the_open_list_takes_the_larger_g_among_equal_f_and_the_heaps_shape_for_a_full_tie() {
        let mut heap = EngineHeap::with_keys(0);
        // Equal f: the larger g first (0x00A52350), whatever the order they came in.
        for (key, g) in [(0, 1.0), (1, 3.0), (2, 2.0)] {
            heap.push(item(5.0, g, key));
        }
        let order: Vec<usize> = std::iter::from_fn(|| heap.pop()).map(|i| i.key).collect();
        assert_eq!(order, vec![1, 2, 0]);
        // A full tie is no queue: the last item moves to the root and sinks only past a strictly better child, so
        // three equal items leave in the order first, last, middle.
        for key in 0..3 {
            heap.push(item(4.0, 2.0, key));
        }
        let order: Vec<usize> = std::iter::from_fn(|| heap.pop()).map(|i| i.key).collect();
        assert_eq!(order, vec![0, 2, 1]);
        // A lower f beats a larger g; a popped key is closed, a pushed one open.
        heap.push(item(3.0, 0.0, 7));
        heap.push(item(2.0, 0.0, 8));
        assert_eq!(heap.state(7), HeapState::Open);
        assert_eq!(heap.pop().map(|i| i.key), Some(8));
        assert_eq!(heap.state(8), HeapState::Closed);
        assert_eq!(heap.state(9), HeapState::Unseen);
        // A relaxed entry rises to the front.
        heap.push(item(6.0, 0.0, 9));
        heap.relax(item(1.0, 0.0, 9));
        assert_eq!(heap.pop().map(|i| i.key), Some(9));
    }

    /// A walk grid of the given columns, rows and cell size, nothing else in it.
    fn grid_of(columns: i32, rows: i32, cell: f32) -> crate::ai::pathfinding::grid::WalkGrid {
        crate::ai::pathfinding::grid::WalkGrid::new(crate::ai::pathfinding::grid::Grid {
            columns,
            rows,
            cell_size: cell,
            ..Default::default()
        })
    }

    /// `GetStampRecordSize` (0x00A468F0): no grid for the area (`AreaGridMap::Find` null) answers -1 (0x00A46979).
    #[test]
    fn get_stamp_record_size_0x00a468f0_answers_minus_one_with_no_grid() {
        assert_eq!(get_stamp_record_size(None, 1.0), -1);
    }

    /// `GetStampRecordSize` (0x00A468F0): a grid of no columns (+0x20 <= 0, 0x00A4690A) answers -1.
    #[test]
    fn get_stamp_record_size_0x00a468f0_answers_minus_one_with_no_columns() {
        assert_eq!(get_stamp_record_size(Some(&grid_of(0, 10, 0.5)), 1.0), -1);
        assert_eq!(get_stamp_record_size(Some(&grid_of(-1, 10, 0.5)), 1.0), -1);
    }

    /// `GetStampRecordSize` (0x00A468F0): a grid of no rows (+0x24 <= 0, 0x00A46910) answers -1.
    #[test]
    fn get_stamp_record_size_0x00a468f0_answers_minus_one_with_no_rows() {
        assert_eq!(get_stamp_record_size(Some(&grid_of(10, 0, 0.5)), 1.0), -1);
        assert_eq!(get_stamp_record_size(Some(&grid_of(10, -1, 0.5)), 1.0), -1);
    }

    /// `GetStampRecordSize` (0x00A468F0): the side is ceil(2r / cell), an exact multiple not rounded up: r 1.0 on a cell of
    /// 0.5 is side 4, 16 bits, 2 bytes; r 1.01 is side 5 (ceil 4.04), 25 bits, 4 bytes.
    #[test]
    fn get_stamp_record_size_0x00a468f0_takes_the_side_as_the_ceil_of_twice_r_over_the_cell() {
        let g = grid_of(10, 10, 0.5);
        assert_eq!(get_stamp_record_size(Some(&g), 1.0), 2);
        assert_eq!(get_stamp_record_size(Some(&g), 1.01), 4);
    }

    /// `GetStampRecordSize` (0x00A468F0): one bit a cell of the side x side square, rounded up to whole bytes (x 0.125 then
    /// ceil, 0x00A46950-0x00A46971). A human's stamp radius (0.6 x 0.35) plus the record margin on a half-metre cell: r 1.21,
    /// side ceil(4.84) = 5, 25 bits, 4 bytes.
    #[test]
    fn get_stamp_record_size_0x00a468f0_counts_a_bit_a_cell() {
        /// Fixture: a human's PersonalSpace.
        const PERSONAL_SPACE: f32 = 0.35;
        let g = grid_of(10, 10, 0.5);
        assert_eq!(
            get_stamp_record_size(Some(&g), RADIUS_FACTOR * PERSONAL_SPACE + RECORD_MARGIN),
            4
        );
        // Side 3: 9 bits, 2 bytes; side 2: 4 bits, 1 byte; side 8: 64 bits, 8 bytes exactly.
        let unit = grid_of(10, 10, 1.0);
        assert_eq!(get_stamp_record_size(Some(&unit), 1.5), 2);
        assert_eq!(get_stamp_record_size(Some(&unit), 1.0), 1);
        assert_eq!(get_stamp_record_size(Some(&unit), 4.0), 8);
    }

    /// `GetStampRecordSize` (0x00A468F0): a radius of 0 is side 0 and no bytes.
    #[test]
    fn get_stamp_record_size_0x00a468f0_gives_no_bytes_for_no_radius() {
        assert_eq!(get_stamp_record_size(Some(&grid_of(10, 10, 0.5)), 0.0), 0);
    }

    /// `GetCellSize` (0x00A46980): no grid for the area (`AreaGridMap::Find` null) answers the float 0.5 (0x00A469A8).
    #[test]
    fn get_cell_size_0x00a46980_answers_half_a_metre_with_no_grid() {
        assert_eq!(get_cell_size(None), DEFAULT_CELL_SIZE);
        assert_eq!(DEFAULT_CELL_SIZE, 0.5);
    }

    /// `GetCellSize` (0x00A46980): a grid of no columns (+0x20 <= 0, 0x00A4699A) answers 0.5, not its own cell.
    #[test]
    fn get_cell_size_0x00a46980_answers_half_a_metre_with_no_columns() {
        assert_eq!(get_cell_size(Some(&grid_of(0, 10, 2.0))), DEFAULT_CELL_SIZE);
        assert_eq!(get_cell_size(Some(&grid_of(-1, 10, 2.0))), DEFAULT_CELL_SIZE);
    }

    /// `GetCellSize` (0x00A46980): a grid of no rows (+0x24 <= 0, 0x00A469A0) answers 0.5, not its own cell.
    #[test]
    fn get_cell_size_0x00a46980_answers_half_a_metre_with_no_rows() {
        assert_eq!(get_cell_size(Some(&grid_of(10, 0, 2.0))), DEFAULT_CELL_SIZE);
        assert_eq!(get_cell_size(Some(&grid_of(10, -1, 2.0))), DEFAULT_CELL_SIZE);
    }

    /// `GetCellSize` (0x00A46980): a grid of columns and rows answers its own cell (+0x30, 0x00A469A2).
    #[test]
    fn get_cell_size_0x00a46980_answers_the_grids_own_cell() {
        assert_eq!(get_cell_size(Some(&grid_of(1, 1, 2.0))), 2.0);
        assert_eq!(get_cell_size(Some(&grid_of(10, 10, 0.25))), 0.25);
    }

    /// `MovementPath::Step` (0x00A62640) sets the wide flag against `GetCellSize`: on a grid of no columns the cell is 0.5
    /// whatever the grid's own, so a PersonalSpace of 1.0 (radius 0.6) is wide there though not under a 2 m cell.
    #[test]
    fn get_cell_size_0x00a46980_sets_the_wide_flag_against_half_a_metre_on_an_empty_grid() {
        let m = Mover {
            size: 1.0,
            ..Default::default()
        };
        assert!(m.is_wide(get_cell_size(Some(&grid_of(0, 0, 2.0)))));
        assert!(!m.is_wide(get_cell_size(Some(&grid_of(10, 10, 2.0)))));
    }

    /// `IsObtuseTurn` (0x00A4BAA0): the sides' squares 4 + 9 = 13 against the third's 25, obtuse.
    #[test]
    fn is_obtuse_turn_0x00a4baa0_answers_true_when_the_sides_squares_are_under_the_thirds() {
        assert!(corner_is_obtuse((0, 0), (2, 0), (5, 2)));
        assert!(corner_is_obtuse((0, 0), (1, 1), (3, 0)));
    }

    /// The sides' squares over the third's: an acute angle at `p2`, false.
    #[test]
    fn is_obtuse_turn_0x00a4baa0_answers_false_for_an_acute_angle() {
        assert!(!corner_is_obtuse((0, 0), (4, 0), (1, 3)));
        assert!(!corner_is_obtuse((0, 0), (3, 3), (0, 5)));
    }

    /// The compare is strict (SETL at 0x00A4BAF9): a right angle at `p2`, the sums equal, is not obtuse.
    #[test]
    fn is_obtuse_turn_0x00a4baa0_answers_false_for_a_right_angle() {
        assert!(!corner_is_obtuse((0, 0), (3, 0), (3, 4)));
        assert!(!corner_is_obtuse((0, 0), (2, 2), (4, 0)));
    }

    /// `p2` on `p1` or `p3` makes the sums equal, so false; three points on one cell too (0 < 0 is false).
    #[test]
    fn is_obtuse_turn_0x00a4baa0_answers_false_when_p2_coincides_with_an_end() {
        assert!(!corner_is_obtuse((1, 1), (1, 1), (6, 4)));
        assert!(!corner_is_obtuse((1, 1), (6, 4), (6, 4)));
        assert!(!corner_is_obtuse((3, 3), (3, 3), (3, 3)));
    }

    /// Straight on through `p2` (strictly between the ends) is obtuse; turning back past `p2` toward `p1` is not.
    #[test]
    fn is_obtuse_turn_0x00a4baa0_takes_a_straight_run_for_obtuse_and_a_reversal_not() {
        assert!(corner_is_obtuse((0, 0), (3, 0), (7, 0)));
        assert!(corner_is_obtuse((0, 0), (2, 2), (5, 5)));
        assert!(!corner_is_obtuse((0, 0), (5, 0), (2, 0)));
        assert!(!corner_is_obtuse((0, 0), (5, 0), (-2, 0)));
    }

    /// Only squared differences enter: swapping `p1` and `p3`, or mirroring and shifting all three, keeps the answer.
    #[test]
    fn is_obtuse_turn_0x00a4baa0_is_symmetric_in_its_ends_and_blind_to_sign() {
        let cases = [
            ((0, 0), (2, 0), (5, 2)),
            ((0, 0), (4, 0), (1, 3)),
            ((0, 0), (3, 0), (3, 4)),
        ];
        for (p1, p2, p3) in cases {
            let want = corner_is_obtuse(p1, p2, p3);
            assert_eq!(corner_is_obtuse(p3, p2, p1), want);
            let neg = |p: (i32, i32)| (-p.0, -p.1);
            assert_eq!(corner_is_obtuse(neg(p1), neg(p2), neg(p3)), want);
            let shift = |p: (i32, i32)| (p.0 - 40, p.1 - 17);
            assert_eq!(corner_is_obtuse(shift(p1), shift(p2), shift(p3)), want);
        }
    }
}
