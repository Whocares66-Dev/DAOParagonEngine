//! A level's SpeedTree trees and grass (issue #31; DAOLib dev/TREES.md, read by lib-agent-2).
//!
//! The level's layout lists its trees' `.spt` files (EnvAreaTreecontrollerList) and each room
//! places them (EnvRoomTreenodeList, core's level::PlacedTree, DAOLib #182). An `.spt` holds a
//! tree's procedural parameters, expanded on the fly in memory during level load by
//! `paragon_formats::speedtree` (matching SpeedTree RT 4.1 with no external DLL or pre-bake step).
//!
//! An instance is placed as the engine places it (0x005CBF21): at the room's place plus the room's
//! turn of its own, turned about Z alone by the heading of node ⊗ room, scaled evenly, tinted.
//! Every instance of a tree shares its mesh (the seed is fixed, 1), so Bevy batches them.
//!
//! Drawn: the branches, the fronds, the leaf cards and 3D leaf meshes, and the 360° billboard, by
//! the game's SpeedTree shaders (material.rs's DaoTree). Each instance's level of detail is the
//! engine's ([`lod::tree_levels`]): its near and far (0x0052E260), its level from the eye's distance
//! (0x00536010), and analytical `GetLodValues` evaluation (0x0052CD60): the geometry's level per
//! part, the fronds' and leaves' alpha reference, and the billboard's fade. An instance's size is
//! its box's scaled half-diagonal (0x0052E360), scaled by the graphics detail's factor (0x0052E8F0).
//! `_bsh_` and `_gra_` models have no billboards (0x00533F18). The wind is SpeedTree's `CSpeedWind`
//! simulated in memory into a 30 Hz texture table read by time in `dao_tree.wesl` ([`wind_table`];
//! issue #382).

mod bake;
mod lod;
mod mesh;
mod spawn;
mod wind;

pub use lod::{TreeLod, TreeLodFactor, TreesPlugin};
pub use spawn::{TreeActors, TreeAssets, TreeCanopies, TreeCanopy, spawn};
pub use wind::{WindCounter, wind_table};

#[cfg(test)]
mod tests;
