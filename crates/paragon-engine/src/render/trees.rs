//! A level's SpeedTree trees and grass (issue #31; DAOLib dev/TREES.md, read by lib-agent-2).
//!
//! The level's layout lists its trees' `.spt` files (EnvAreaTreecontrollerList) and each room
//! places them (EnvRoomTreenodeList, core's level::PlacedTree, DAOLib #182). An `.spt` holds a
//! tree's parameters, not its mesh: the geometry is made only by the game's own speedtreert.dll,
//! which is 32-bit, so tools/spt_bake (built by this crate's build.rs) makes each tree once, on the
//! player's machine, into a cache in the game directory (`<game>/paragon/speedtree`), keyed by the file's
//! bytes; this reads the cache, running the baker for the trees it lacks. Nothing of the game's goes
//! into the repository.
//!
//! An instance is placed as the engine places it (0x005CBF21): at the room's place plus the room's
//! turn of its own, turned about Z alone by the heading of node ⊗ room, scaled evenly, tinted.
//! Every instance of a tree shares its mesh (the seed is fixed, 1), so Bevy batches them.
//!
//! Drawn: the branches, the fronds and the leaf cards, and the 360° billboard, by the game's SpeedTree shaders
//! (material.rs's DaoTree). Each instance's level of detail is the engine's ([`lod::tree_levels`]): its near and far
//! (0x0052E260), its level from the eye's distance (0x00536010), and what SpeedTree's GetLodValues gives at that level
//! (0x0052CD60), which the baker asked the DLL for: the geometry's level per part, the fronds' and leaves' alpha
//! reference and the billboard's fade. An instance's size is its box's scaled half-diagonal (0x0052E360), scaled by the
//! graphics detail's factor (0x0052E8F0). `_bsh_` and `_gra_` models have no billboards (0x00533F18). The wind is the
//! DLL's own CSpeedWind, baked into a table by tools/spt_bake (`--wind`) and read by time in dao_tree.wesl
//! ([`wind_table`]; issue #382). The trees' winds are the DLL's (`SpeedTree::UpdateWinds` 0x0052ED90 calls its
//! CSpeedWind::Advance), not the exe's own CSpeedTreeWind (0x00A56BC0; ported as core's speedtree_wind for the world's
//! wind): the two differ (the DLL's leaf angles are not the exe's, its start differs), so the table stays. Not yet:
//! leaf meshes, the sun's shadows.

mod bake;
mod lod;
mod mesh;
mod spawn;
mod wind;

pub use bake::{BakeSummary, bake_all, baker, cache_dir};
pub use lod::{TreeLod, TreeLodFactor, TreesPlugin};
pub(crate) use spawn::spawn_with_baker;
pub use spawn::{TreeActors, TreeAssets, TreeCanopies, TreeCanopy, spawn};
pub(crate) use wind::wind_table_with_baker;
pub use wind::{WindCounter, wind_table};

#[cfg(test)]
mod tests;
