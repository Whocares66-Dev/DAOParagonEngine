//! The exe's rules for a creature's clip set (issue #392), including sampling lists and weight tweens.

mod curve;
mod sampling;
mod tree;
mod tween;

pub use curve::CURVE_SEARCH_THRESHOLD;
pub use sampling::{Sampling, compose_additive_rotation};
pub use tree::{set_weight, set_weight_curve, set_weight_eased};
pub use tween::{BLEND_IMMEDIATE, WeightTween};
