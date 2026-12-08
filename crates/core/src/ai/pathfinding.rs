//! Pathfinding: for one area's ground, whether a mover may stand at a point, whether it may walk straight from one
//! point to another, by what points it gets there, and where the nearest place it may stand is (the exe's `Pathfinding`
//! namespace and `CCArea`'s placement searches). The ground is the level's walk grid ([`grid`]): 0.5 m cells read from
//! its `.arl`, each a kind (open, a creature's stamp 5 or 6, a shut door's 7, a wall 8, outside 9), two small counters
//! and a height, with two baked coarser graphs over it ([`map_abstraction`]). The host reads the layout once; nothing
//! here is saved.
//!
//! What happens, in order:
//! 1. The grid changes at run time by three stamps, each where its cause is: a creature's footprint (`stamps`), a
//!    placeable's patch for its state ([`patch_stamp`], [`placeable_patch`]: its traps' counters too), an area effect's
//!    counter ([`area_effect_marks`]).
//! 2. The questions read the cells: the end test ([`is_free`], `CircleClear` 0x00A46FC0), the straight walk
//!    ([`pathfinder`], `CanWalkStraight` 0x00A4BB80), the cell search's step rules and costs ([`search_environment`]).
//! 3. A walk's search (`CCObject::RequestPath` 0x0073EA80, [`request_path`]) settles its ends, then runs one slice a
//!    call ([`pathfinder`]'s driver, `Pathfinder::Step` 0x00A4E1B0): the coarse plans (4), the legs and the smoothing
//!    passes (3, [`crate::ai::movement::walksmooth`]), done (1), barred by a shut door (6) or no path (5, 8). Each A*
//!    is timed by the host's clock ([`stopwatch`]).
//! 4. A safe place for a mover (`IsLocationSafe`, `GetSafeLocation`, `NearestFree`, `FanSearch`: [`placement`]) joins
//!    the end test with the host's physics answers ([`placement::Scene`]).
//!
//! The grids are the world's, one an area ([`area_grids`]), so a stamp is written inside the call that causes it.
//!
//! Who asks for a path, when, with which stamps lifted, and what is done with the answer is movement's and the
//! commands'.

pub mod area_grids;
#[cfg(test)]
pub(crate) mod contract_support;
#[cfg(test)]
mod contract_tests;
pub mod grid;
pub mod is_free;
pub mod placeable_patch;
pub mod placement;
pub mod request_path;
mod stamps;

pub use crate::ai::movement::path_search::{Mover, UseRing};
pub use stamps::CreatureStamp;

pub use paragon_pathfinding::*;

impl From<Mover> for paragon_pathfinding::Mover {
    fn from(m: Mover) -> Self {
        Self {
            size: m.size,
            class: m.class,
            budget: m.budget,
        }
    }
}
