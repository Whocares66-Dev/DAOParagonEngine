//! Core's path-search types keep their own identity while the extracted pathfinder runs the search.

use crate::ai::pathfinding::grid::WalkGrid;
pub use engine::{
    DEFAULT_CELL_SIZE, MIN_RADIUS, RADIUS_FACTOR, RECORD_MARGIN, corner_is_obtuse, pushed_g2, relaxed_g2,
};
use paragon_pathfinding::path_search as engine;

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
        let engine::Mover { size, class, budget } = engine::Mover::default();
        Self { size, class, budget }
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
        engine::Mover::from(self).is_wide(cell)
    }

    /// The controller's +4 (0x00A62730): the stamp's radius, max(0.6 x PersonalSpace, 0.1), as the creature stamps take
    /// it (`stamps::CreatureStamp::radius`, 0x006A2A40).
    pub fn stamp_radius(self) -> f32 {
        engine::Mover::from(self).stamp_radius()
    }

    /// The kind of the stamp that is its own class's (0x00A469C0: `sete al; add al,5`).
    pub fn own_stamp(self) -> u8 {
        engine::Mover::from(self).own_stamp()
    }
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

impl HeapItem {
    fn into_engine(self) -> engine::HeapItem {
        let Self { f, g, key } = self;
        engine::HeapItem { f, g, key }
    }
}

/// The pathfinder's open list, with the core item and state types.
pub struct EngineHeap(engine::EngineHeap);

impl EngineHeap {
    pub fn with_keys(keys: usize) -> Self {
        Self(engine::EngineHeap::with_keys(keys))
    }

    pub fn state(&self, key: usize) -> HeapState {
        match self.0.state(key) {
            engine::HeapState::Unseen => HeapState::Unseen,
            engine::HeapState::Open => HeapState::Open,
            engine::HeapState::Closed => HeapState::Closed,
        }
    }

    pub fn worse(x: &HeapItem, y: &HeapItem) -> bool {
        engine::EngineHeap::worse(&x.into_engine(), &y.into_engine())
    }

    pub fn push(&mut self, item: HeapItem) {
        self.0.push(item.into_engine());
    }

    pub fn relax(&mut self, item: HeapItem) {
        self.0.relax(item.into_engine());
    }

    pub fn relax_open_node(&mut self, key: usize, g: f32) -> bool {
        self.0.relax_open_node(key, g)
    }

    pub fn pop(&mut self) -> Option<HeapItem> {
        self.0
            .pop()
            .map(|engine::HeapItem { f, g, key }| HeapItem { f, g, key })
    }
}

pub fn get_stamp_record_size(grid: Option<&WalkGrid>, radius: f32) -> i32 {
    engine::get_stamp_record_size(grid.map(std::ops::Deref::deref), radius)
}

pub fn get_cell_size(grid: Option<&WalkGrid>) -> f32 {
    engine::get_cell_size(grid.map(std::ops::Deref::deref))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::pathfinding::contract_support::open;

    #[test]
    fn grid_adapters_distinguish_missing_empty_and_zero_cell_grids() {
        let sizes = |grid: Option<&WalkGrid>| (get_cell_size(grid), get_stamp_record_size(grid, 1.0));
        assert_eq!(sizes(None), (0.5, -1));
        let mut grid = open();
        grid.cell = 0.25;
        assert_eq!(sizes(Some(&grid)), (0.25, 8));
        for (rows, columns) in [(0, 1), (1, 0)] {
            grid.rows = rows;
            grid.columns = columns;
            assert_eq!(sizes(Some(&grid)), (0.5, -1));
        }
        grid.columns = 1;
        grid.cell = 0.0;
        // Infinite side length casts to i32::MAX, whose square wraps to one.
        assert_eq!(sizes(Some(&grid)), (0.0, 1));
    }

    #[test]
    fn heap_adapters_preserve_keys_costs_and_states() {
        let mut heap = EngineHeap::with_keys(1);
        let first = HeapItem { f: 5.0, g: 3.0, key: 0 };
        let other = HeapItem {
            key: 1,
            g: 2.0,
            ..first
        };
        assert!(EngineHeap::worse(&other, &first));
        assert_eq!(heap.state(1), HeapState::Unseen);
        heap.push(first);
        heap.push(other);
        assert_eq!(heap.state(1), HeapState::Open);
        heap.relax(HeapItem { f: 4.0, ..other });
        assert!(heap.relax_open_node(1, 1.0));
        let item = heap.pop().unwrap();
        assert_eq!((item.key, item.f, item.g), (1, 3.0, 1.0));
        assert_eq!(heap.state(1), HeapState::Closed);
        assert_eq!(heap.pop().unwrap().key, 0);
        assert!(heap.pop().is_none());
    }
}
