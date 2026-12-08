//! The world's state as the exe's five holders keep it, each file an `impl World` block named for its class.

pub mod activity;
pub mod ai_master;
pub mod animation_scene;
pub mod cc_player;
pub mod client_master;
pub mod command_sequence;
pub mod death_effect;
pub mod effect_pictures;
pub mod effects_holder;
pub mod engine_structures;
pub mod movement_controller;
pub mod object;
pub mod object_table;
pub mod posed;
pub mod record;
pub mod script_variables;
pub mod standing;
#[cfg(test)]
pub(crate) mod tests_support;
pub mod timer;
