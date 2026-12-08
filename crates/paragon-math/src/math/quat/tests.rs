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

/// `Quaternion::Multiply` 0x004CB640 as the exe writes it: (out, a, b) with out = a * b, each component's four
/// products summed in the disassembly's order, every product and sum a float's (the x87 at single precision).
fn exe_multiply(a: Quat, b: Quat) -> Quat {
    let [x, y, z, w] = a.to_array();
    let [rx, ry, rz, rw] = b.to_array();
    Quat::from_xyzw(
        ((x * rw + rx * w) + y * rz) - z * ry,
        ((ry * w - rz * x) + y * rw) + z * rx,
        ((rz * w + ry * x) - y * rx) + z * rw,
        ((w * rw - x * rx) - ry * y) - z * rz,
    )
}

fn bits(v: Vec3) -> [u32; 3] {
    [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()]
}
