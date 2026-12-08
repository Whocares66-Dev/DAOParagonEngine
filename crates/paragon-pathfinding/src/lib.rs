//! World-independent walk grids, hierarchical path searches, placement queries, and smoothing.

pub mod area_effect_marks;
pub mod grid;
pub mod is_free;
pub mod map_abstraction;
pub mod patch_stamp;
pub mod path_search;
pub mod pathfinder;
pub mod placement;
pub mod request_path;
pub mod search_environment;
pub mod stopwatch;
pub mod walksmooth;

pub use path_search::{Mover, UseRing};

#[cfg(test)]
mod contract_support;
#[cfg(test)]
mod contract_tests;
