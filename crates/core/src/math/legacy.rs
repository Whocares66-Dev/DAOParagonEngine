//! A formula that is not the exe's: glam's `normalize_or`, which the camera's look-at frame (camera.rs,
//! `Frame::looking_at`) was written with before core had the exe's vector types. It stays until that rule is compared
//! with the exe function that builds the camera's frame (dev/inferences.csv, #169); the comparison replaces the call with
//! the exe's operation ([`super::Vec3`]) and this module goes. Nothing new calls it: a rule being ported takes the exe's
//! operation.

use super::Vec3;

/// The squared length a vector must be over for `normalize_or` to scale it, as glam's is: no number of the
/// exe's (inferred, #169).
const GLAM_MIN_LENGTH_SQUARED: f32 = 1e-30;

/// glam's `Vec3::dot`: x, then y, then z.
fn dot(a: Vec3, b: Vec3) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

/// The unit vector, `fallback` for one too short to have a direction (glam's `normalize_or`).
pub fn normalize_or(a: Vec3, fallback: Vec3) -> Vec3 {
    let l2 = dot(a, a);
    if l2.is_finite() && l2 > GLAM_MIN_LENGTH_SQUARED {
        a * (1.0 / l2.sqrt())
    } else {
        fallback
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// glam's contract, which the exe's `Normalized` (0x00451A30) does not share: a vector with no direction is zero, not
    /// (1, 0, 0).
    #[test]
    fn a_vector_with_no_direction_normalizes_to_zero_or_the_fallback() {
        assert_eq!(normalize_or(Vec3::ZERO, Vec3::ZERO), Vec3::ZERO);
        assert_eq!(normalize_or(Vec3::ZERO, Vec3::Z), Vec3::Z);
        assert_eq!(Vec3::ZERO.normalized(), Vec3::X, "the exe's");
        assert!((normalize_or(Vec3::new(0.0, 3.0, 4.0), Vec3::Z) - Vec3::new(0.0, 0.6, 0.8)).length() < 1e-6);
    }
}
