//! The lights: which of the scene's lights reach each thing drawn, in which register and at what weight, and the sun
//! it gets.
//!
//! A light is a node of a model: a point light, an ambient light or a probe ([`node`]). As a model enters the scene its
//! lights join the scene's light manager ([`manager`]), in lists by whom they are for (the figures, or the level and
//! everything else) and how they compete (static or not). Each frame the manager works out the sun and the way the
//! shadows fall ([`sun`]) and steps the lights' flicker ([`flicker`]); then, for each thing drawn, it chooses from each
//! list the few lights that reach the thing best ([`choice`]) into the thing's light state ([`state`]), whose held
//! lights fade in and out over a quarter of a second and fill the shader's registers in order. A figure's light subset,
//! from the walk grid's cell under it or a cutscene, decides which occludable lights reach it and how much sun
//! ([`subset`]). An effect's lights are written into their nodes as the effect runs ([`effect`]).
//!
//! The shading is the shaders'; a light's values over time are written by clips, a cutscene and the flicker. The sun's
//! shadow maps are [`super::shadow_maps`] and [`super::shadow_partition`], which take the manager's shadow way.
//!
//! The exe's classes: `ObjectNodeLight` and its kinds ([`node`]), `LightManagerDefault` and `LightList` ([`manager`]),
//! `LightState` ([`state`]), `LightGroup` and `LightSlot` ([`choice`]), `RandomWaveController<float>` ([`flicker`]).

pub mod choice;
pub mod effect;
pub mod flicker;
pub mod manager;
pub mod node;
pub mod state;
pub mod subset;
pub mod sun;

#[cfg(test)]
mod contract_tests;

/// A light of the scene, as the manager knows it while its model is in the scene (the exe holds the node by a counted
/// reference, `ObjectNodeLightReference`, which a slot holds weakly).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LightId(pub u64);
