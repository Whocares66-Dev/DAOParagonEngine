//! Unit tests for [`super::Vec3`], split by algebra, normalization, angle-between, and bearing/elevation.

mod algebra;
mod angle_between;
mod bearing_and_elevation;
mod normalize;

use super::Vec3;
use crate::math::angle::DEGREES_PER_RADIAN;

fn near(a: Vec3, b: Vec3) -> bool {
    (a - b).length() < 1e-6
}

/// The degrees of a right angle as the exe's factor gives it from the float quarter turn.
fn quarter_degrees() -> f32 {
    (f64::from(std::f32::consts::FRAC_PI_2) * DEGREES_PER_RADIAN) as f32
}
