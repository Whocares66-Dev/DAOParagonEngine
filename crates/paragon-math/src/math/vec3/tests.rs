//! Unit tests for [`super::Vec3`], split by algebra, normalization, angle-between, and bearing/elevation.

mod algebra;
mod angle_between;
mod bearing_and_elevation;
mod normalize;

use super::Vec3;

fn near(a: Vec3, b: Vec3) -> bool {
    (a - b).length() < 1e-6
}

/// 0x004EE5A0 stores pi/2 as a float before converting it with 0x00AF0E50.
const QUARTER_DEGREES: f32 = f32::from_bits(0x42B4_000A);
