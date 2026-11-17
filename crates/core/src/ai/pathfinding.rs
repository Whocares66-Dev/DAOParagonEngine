//! A level's walk grid, the ground the engine's pathfinder searches: a grid of
//! 0.5 m cells in the level's `.arl`, each a kind and a height, read by lib-agent's
//! `navigation::GridOf` (DAOLib #156; DAOLib's dev/PARAGON_GRID.md says how its meaning was read).
//!
//! There is no single "walkable": the engine asks a different question of a cell at each place
//! (lib-agent-2's reading of the GOG exe, scratch/lib-agent-2-path-ends.md and -path-spawn.md):
//!
//! - an end, `IsFree` (0x00A46FC0, [`WalkGrid::is_free`]): a cell of kind 8 and up or 7 blocks, but
//!   only within max(radius, one cell) of the point; stamps (5, 6) and the counters do not;
//! - a straight walk (0x00A4BB80, [`WalkGrid::direct`]): the 3 by 3 cells about each sample, the
//!   placeable counter (bits 4 and 5), the mover's wideness and class, a height step over 0.5 m;
//! - the fine search (0x00A455C0 and 0x00A45AA0, [`WalkGrid::search`]): a step from a cell under 9
//!   onto one under 8; kinds 5, 6 and 7 and the counters only add cost;
//! - the coarse level (0x00A4D8E0) passes kinds 0 to 8 and answers "no mesh" (8) for a start or goal
//!   of kind 9 and up; it plans the route the fine searches follow ([`WalkGrid::search_route`]).
//!
//! [`WalkGrid::find_route_on`] is RequestPath's order (0x0073EA80) over those. The search is the engine's own
//! shape (verified against the running game's walks, scratch survey in doors.rs): a coarse route over the
//! first level's block regions and a fine A* between each two of its points ([`WalkGrid::search_route`]); the
//! fine A* keeps the node nearest the goal where it fails, and two stretches in a row that fail end the search short
//! of the goal, as found; the second coarse level restricts and halves the first's search (see [`WalkGrid::coarse_route`]).
//! The committed points are smoothed as the engine does ([`crate::ai::movement::walksmooth`]). Each A* call has its stopwatch
//! (DAOLib's dev/PATHFINDING.md section 11; [`Mover::budget`]).
//! Creature stamps (`PlaceObstacle` 0x006A3BC0: kind 6, kind 5 for a ghost, and the crowding ring in bits 6 and 7;
//! DAOLib's dev/PATHFINDING.md section 12) are written by the `stamps` module alone, for the host's `creature_stamps`; the
//! readers here ([`Mover::class`], the kind 5 and 6 tests, the ring) see them. Not ported: the physics rays (stand-ins are marked).

pub mod area_effect_marks;
pub mod grid;
pub mod is_free;
pub mod map_abstraction;
pub mod patch_stamp;
pub mod pathfinder;
pub mod placeable_patch;
pub mod placement;
pub mod request_path;
pub mod search_environment;
mod stamps;
pub mod stopwatch;
#[cfg(test)]
pub(crate) mod tests_support;

pub use crate::ai::movement::path_search::{Mover, UseRing};
pub use stamps::CreatureStamp;
