//! The physics scene's side of a model: its nodes' actors, cloth, and cloth wind.

pub mod cloth;
pub mod cloth_wind;
pub mod object_node;
pub mod physics_actor;
pub mod physics_scene;

#[cfg(test)]
mod contract_tests;
