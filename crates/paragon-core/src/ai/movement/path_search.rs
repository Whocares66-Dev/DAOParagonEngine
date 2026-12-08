//! The pathfinder's pieces that need no grid: who moves ([`Mover`]), the open list both A*s share ([`EngineHeap`]), the
//! fine search's stored costs and the corner tests (DAOLib dev/PATHFINDING.md). The walk grid itself, its searches and
//! its smoothing are the app's movement/walkgrid.rs, over the layout DAOLib reads.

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
    /// 0x0073EDEA, `crate::scripting::route::mover_of`). Each call restarts the stopwatch (+0xCC, the limiter's slot +4
    /// at the head of `AbstractSearch::Search` 0x00A53440 and of the fine search 0x00A555B0) and, after each neighbour,
    /// stops when the limit is below the time elapsed (the limiter's slot +0x10): a coarse level then has no route (5),
    /// a fine leg has failed (path +0x48 one more; two in a row give up). DAOLib dev/PATHFINDING.md section 11. None is
    /// no limit: a walk no creature makes ([`Mover::default`]) and the tests.
    pub budget: Option<f32>,
}

impl Default for Mover {
    /// Default size, for a walk with no creature to give its own (`crate::scripting::route::mover_of` does): a click's
    /// path in a level shown without scripts, the formation's spots and a safe place a script asks (their callbacks
    /// carry no creature).
    fn default() -> Self {
        Self {
            size: 0.5,
            class: 0,
            budget: None,
        }
    }
}

/// What the melee-ring spot of a placeable depends on besides its patch
/// ([`WalkGrid::melee_ring_spot`](crate::ai::pathfinding::grid::WalkGrid::melee_ring_spot)): the user's PersonalSpace,
/// the placeable template's InteractRadius, and whether it is a door (`placeable_types.BaseType` 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UseRing {
    pub personal_space: f32,
    pub interact: f32,
    pub door: bool,
    /// The door is an area transition (`CCPlaceable::HasLosMask` 0x0074D250,
    /// `crate::game::combat::attack::line_of_sight::has_los_mask`): its extra is 0.25.
    pub area_transition: bool,
    /// The spot's 5th argument (0x0074F240's `param_5`), set by ApproachMelee's second ask, after a walk to the first
    /// spot was barred (answer 6) by the placeable itself (0x007AA560 asks `(.., 1, 1)` instead of `(.., 1, 0)`): the
    /// line spot and the near side's are not tried and the far side's is, with its free and sight tests as ever (read
    /// 2026-10-20: with the argument set 0x0074F240 jumps past the line spot's and the near side's tests to the spot
    /// behind, 0x0074F4D3). So a user cut off from the near side by the door's own patch is sent round to the side it
    /// can reach. Where the placeable has no patch the line spot is the only spot and is skipped: the safe location
    /// about the placeable follows.
    pub retry: bool,
    /// The radius of the circle about the placeable `MeleeRingSpot` (0x0074F240) makes its one spot on where the patch
    /// gives none (0x0074F2F9..0x0074F324): 4 times the user's PersonalSpace, or a body bag's
    /// ([`crate::world::doors::use_circle_radius`]).
    pub circle: f32,
}

impl Mover {
    /// The wide flag (path +0x8D): set by MovementController::Step (0x00A62640, 0x00A626B2) when the parameter at +4,
    /// which is the stamp's radius 0.6 x PersonalSpace (0x00A62730), is over the grid's cell size (0x00A46980), and
    /// never cleared in a path's life; DAOLib's dev/PATHFINDING.md section 12. So a mover is wide when `0.6 * size >
    /// cell`, PersonalSpace over 0.83 on a 0.5 m grid: bears and drakes, not humans, wolves or Mabari. (The straight
    /// walk's own `wide` is the full PersonalSpace over the cell, World +0xC8:
    /// [`WalkGrid::direct`](crate::ai::pathfinding::grid::WalkGrid::direct).)
    pub fn is_wide(self, cell: f32) -> bool {
        RADIUS_FACTOR * self.size > cell
    }

    /// The controller's +4 (0x00A62730): the stamp's radius, max(0.6 x PersonalSpace, 0.1), as the creature stamps take
    /// it (`stamps::CreatureStamp::radius`, 0x006A2A40).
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
/// The open list's tie tolerance: the double at 0x00AE7118 (the float 0.001 widened,
/// [`SECONDS_PER_MS`](crate::ai::ai_slice::SECONDS_PER_MS)'s own), loaded by `IsWorse` (0x00A52350) at 0x00A5235A.
const HEAP_TOLERANCE: f64 = 0.001_f32 as f64;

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

    /// `Pathfinding::AStarSearch::IsWorse` (0x00A52350), on the x87 stack, so in double against the double at
    /// 0x00AE7118 ([`HEAP_TOLERANCE`]): x is worse where its f is above y's f + tolerance (`TEST AH, 0x41` at
    /// 0x00A52368); else not where its f is at or below y's f - tolerance (0x00A52383) or at or above y's f + tolerance
    /// (0x00A52390), both bounds strict; else where its g is below y's g - tolerance (0x00A523A1). Each `JP` is taken
    /// on an unordered compare too, so an f that is not a number is never worse, and a g that is not a number decides
    /// not worse.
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
    /// sifts up from it (`HeapSiftUp` 0x00A54B80, 0x00A552C8). The place is read from `at` instead of scanned for: a
    /// key is in the list at most once, so the scan's first match is the only one. The key must be open: the exe's scan
    /// runs off the end without a sift for a node not in the list (0x00A55295, 0x00A552A1), a case not ported, since
    /// the one caller (`RelaxOpenNode` 0x00A55480) is reached from the search (0x00A55788) only for a node whose state
    /// is open.
    pub fn relax(&mut self, item: HeapItem) {
        let i = self.at[item.key] as usize;
        self.items[i] = item;
        self.sift_up(i);
    }

    /// `Pathfinding::AbstractSearch::RelaxOpenNode` (0x00A533C0), the generic levels' relaxation of an open key: only
    /// where the new g (the parent's g plus the step's cost, rounded to a float, 0x00A533F4) is strictly below the
    /// key's g (`FCOM`, `JP` at 0x00A53408, so a g that is not a number relaxes nothing) is the entry changed. Its f is
    /// lowered by the g saved, f - (g - new g) rounded to the float once (0x00A5340A-0x00A53414), not recomputed from
    /// the estimate; its g becomes the new one (0x00A53416) and it is sifted up from its place
    /// (`AStarSearch::HeapUpdate` 0x00A53290). Answers whether it was relaxed, for the caller to note the new parent
    /// (0x00A5341C) and g. The key must be open.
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

/// The extra metres `MovementPath::SetRadius` (0x00A62730) asks the record size for, past the stamp radius: the ring's
/// widest band (`GetStampRecordSize` is called with radius + 1.0).
pub const RECORD_MARGIN: f32 = 1.0;

/// The bits of a record byte: one per visited cell (`GetStampRecordSize` 0x00A468F0 multiplies by 0.125).
const CELLS_PER_BYTE: f32 = 8.0;

/// `Pathfinding::World::GetStampRecordSize` (0x00A468F0): the bytes of a stamp record for a radius, one bit for each
/// cell of the square of side ceil(2r / cell) on the area's walk grid. `grid` is the one `AreaGridMap::Find`
/// (0x00A486A0, CALL at 0x00A468F7) gives for the area: none, or one of no columns (+0x20) or no rows (+0x24), answers
/// -1 (0x00A468FE to 0x00A46910, 0x00A46979). The side's square is the integer `IMUL` (0x00A46945), wrapping.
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
/// `AreaGridMap::Find` (0x00A486A0, CALL at 0x00A46987) gives for the area: none, or one of no columns (+0x20) or no
/// rows (+0x24), answers [`DEFAULT_CELL_SIZE`] (0x00A4698E to 0x00A469A0, 0x00A469A8).
pub fn get_cell_size(grid: Option<&crate::ai::pathfinding::grid::WalkGrid>) -> f32 {
    grid.filter(|g| g.columns > 0 && g.rows > 0)
        .map_or(DEFAULT_CELL_SIZE, |g| g.cell)
}
