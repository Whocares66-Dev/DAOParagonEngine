//! A creature's clip set's rules (issue #392; creature/clipset.rs is the Bevy side): the exe's `WeightTween` of a node
//! and how the weights of the clips played together under the main one, and of the override clips over them, come to
//! Bevy's blend, which weighs by a ratio as the exe's does.

mod curve;
mod sampling;
mod tree;
mod tween;

pub use curve::CURVE_SEARCH_THRESHOLD;
pub use sampling::{
    MIN_WEIGHT, NORMAL_LAYER_WEIGHT, SILENT_WEIGHT, Sampling, compose_additive_rotation, marks_raised, normal_weight,
    override_weight, share_weight,
};
pub use tree::{set_weight, set_weight_curve, set_weight_eased};
pub use tween::{BLEND_IMMEDIATE, WeightTween};
