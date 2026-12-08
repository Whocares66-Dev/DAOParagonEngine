//! `Pathfinding::Pathfinder`: the straight walk, the A* machines, the setup and the driver's slices.

mod astar;
mod driver;
mod planning;
mod straight;

#[cfg(test)]
pub(super) use astar::{ESTIMATE_WEIGHT, NO_STEP, coarse_astar, turns};
#[cfg(test)]
pub use driver::Found;
pub use driver::append_cell_path;
#[cfg(test)]
pub(super) use driver::corner_is_sharp;
pub(super) use driver::{Driver, Slice};
#[cfg(test)]
pub(crate) use planning::Coarse;
#[cfg(test)]
pub(super) use planning::{SUPER_MASK_OVER, SUPER_MIDPOINT_OVER};
