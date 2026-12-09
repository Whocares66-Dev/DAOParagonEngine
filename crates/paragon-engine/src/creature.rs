//! Creatures as drawn: a character's models from its template, its figure, animation clips, the face and the look-at,
//! the body's tilt, levels of detail, the marks on a model's nodes, standing about.

pub mod ambient;
pub mod anim;
pub mod body_shapes;
pub mod character;
pub mod clip_events;
pub mod clipset;
pub mod face;
pub mod figure;
pub mod gore;
pub mod lookat;
pub mod model_lod;
pub mod model_parts;
pub(crate) mod pose_gate;
pub mod root_motion;
pub mod tilt;
pub mod trees;
pub(crate) mod update_gate;
