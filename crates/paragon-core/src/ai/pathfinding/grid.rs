//! The area's grid and the creature stamp state kept by core.

use super::stamps::Creatures;
use super::stopwatch::Clock;
pub use paragon_pathfinding::grid::Grid;
#[cfg(test)]
pub(super) use paragon_pathfinding::grid::OFF_GRID;

#[derive(Clone, Debug)]
pub struct WalkGrid {
    engine: paragon_pathfinding::grid::WalkGrid,
    pub(super) creatures: Creatures,
}
impl WalkGrid {
    pub fn new(grid: Grid) -> Self {
        Self {
            engine: paragon_pathfinding::grid::WalkGrid::new(grid),
            creatures: Creatures::default(),
        }
    }
    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.engine = self.engine.with_clock(clock);
        self
    }
}
impl std::ops::Deref for WalkGrid {
    type Target = paragon_pathfinding::grid::WalkGrid;
    fn deref(&self) -> &Self::Target {
        &self.engine
    }
}
impl std::ops::DerefMut for WalkGrid {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.engine
    }
}

#[cfg(test)]
impl WalkGrid {
    pub fn same_bytes(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
}
