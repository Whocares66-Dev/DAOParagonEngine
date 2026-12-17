//! Unit tests for [`super::Quat`], split by construction, Euler conversions, and algebraic operations.

mod construction;
mod euler_extract;
mod euler_from;
mod ops;

use super::Quat;
use crate::math::Vec3;

fn near(a: Quat, b: Quat, tolerance: f32) -> bool {
    [a.x - b.x, a.y - b.y, a.z - b.z, a.w - b.w]
        .iter()
        .all(|d| d.abs() < tolerance)
}

fn bits(v: Vec3) -> [u32; 3] {
    [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()]
}
