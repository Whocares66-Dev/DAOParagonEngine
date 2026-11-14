//! Formulas that are not the exe's: glam's, which rules were written with before core had the exe's vector types. Each is
//! kept because a rule's results depend on it and that rule has yet to be compared with its exe function at this
//! operation; the comparison replaces the call with the exe's operation ([`super::Vec3`], [`super::Quat`]) and the formula
//! goes when its last caller has. Nothing new calls these: a rule being ported takes the exe's operation.

use super::{Quat, Vec3};

/// The squared length the rules' `normalize_or_zero` and `normalize_or` must be over to scale a vector: no number of the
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

/// The unit vector, zero for one too short to have a direction (glam's `normalize_or_zero`).
pub fn normalize_or_zero(a: Vec3) -> Vec3 {
    normalize_or(a, Vec3::ZERO)
}

/// glam's `Vec3::cross`: the z as a.x*b.y - a.y*b.x.
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x)
}

/// The least rotation taking the unit `from` to the unit `to` (glam's `Quat::from_rotation_arc`).
pub fn rotation_arc(from: Vec3, to: Vec3) -> Quat {
    /// glam's `ONE_MINUS_EPS`, its bound for parallel and opposite vectors: no number of the exe's (inferred, #169).
    const ONE_MINUS_EPS: f32 = 1.0 - 2.0 * f32::EPSILON;
    let d = dot(from, to);
    if d > ONE_MINUS_EPS {
        Quat::IDENTITY
    } else if d < -ONE_MINUS_EPS {
        // A half turn about any vector at right angles to `from`.
        let other = if from.x.abs() > from.y.abs() {
            Vec3::new(-from.z, 0.0, from.x)
        } else {
            Vec3::new(0.0, from.z, -from.y)
        };
        Quat::from_axis_angle(normalize_or_zero(other), std::f32::consts::PI)
    } else {
        let c = cross(from, to);
        Quat::from_xyzw(c.x, c.y, c.z, 1.0 + d).normalize()
    }
}

/// The angles (yaw about z, pitch about x, roll about y) of an intrinsic ZXY rotation, glam's `to_euler(EulerRot::ZXY)`;
/// at the pole (the pitch a quarter turn) the roll is 0.
pub fn euler_zxy(q: Quat) -> (f32, f32, f32) {
    /// glam's bound on the pitch's cosine for the pole: no number of the exe's (inferred, #169).
    const POLE: f32 = 16.0 * f32::EPSILON;
    let Quat { x, y, z, w } = q;
    let (x2, y2, z2) = (x + x, y + y, z + z);
    let (xx, yy, zz) = (x * x2, y * y2, z * z2);
    let (xy, xz, yz) = (x * y2, x * z2, y * z2);
    let (wx, wy, wz) = (w * x2, w * y2, w * z2);
    // The matrix's entries by row then column: m_rc.
    let (m_xx, m_xy) = (1.0 - (yy + zz), xy - wz);
    let (m_yx, m_yy) = (xy + wz, 1.0 - (xx + zz));
    let (m_zx, m_zy, m_zz) = (xz - wy, yz + wx, 1.0 - (xx + yy));
    let cy = (m_zz * m_zz + m_zx * m_zx).sqrt();
    let pitch = f32::atan2(m_zy, cy);
    if cy > POLE {
        (f32::atan2(-m_xy, m_yy), pitch, f32::atan2(-m_zx, m_zz))
    } else {
        (f32::atan2(m_yx, m_xx), pitch, 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// glam's contract, which the exe's `Normalized` (0x00451A30) does not share: a vector with no direction is zero, not
    /// (1, 0, 0).
    #[test]
    fn a_vector_with_no_direction_normalizes_to_zero_or_the_fallback() {
        assert_eq!(normalize_or_zero(Vec3::ZERO), Vec3::ZERO);
        assert_eq!(normalize_or(Vec3::ZERO, Vec3::Z), Vec3::Z);
        assert_eq!(Vec3::ZERO.normalized(), Vec3::X, "the exe's");
        assert!((normalize_or_zero(Vec3::new(0.0, 3.0, 4.0)) - Vec3::new(0.0, 0.6, 0.8)).length() < 1e-6);
    }

    #[test]
    fn the_arc_takes_one_unit_vector_onto_the_other() {
        let q = rotation_arc(Vec3::Z, Vec3::X);
        assert!((q.rotate(Vec3::Z) - Vec3::X).length() < 1e-6);
        assert_eq!(rotation_arc(Vec3::Y, Vec3::Y), Quat::IDENTITY);
        let half = rotation_arc(Vec3::Y, -Vec3::Y);
        assert!((half.rotate(Vec3::Y) + Vec3::Y).length() < 1e-6);
    }

    #[test]
    fn the_euler_angles_are_yaw_then_pitch_then_roll() {
        let q = Quat::from_rotation_z(0.4) * Quat::from_rotation_x(-0.3) * Quat::from_rotation_y(0.2);
        let (yaw, pitch, roll) = euler_zxy(q);
        assert!((yaw - 0.4).abs() < 1e-5 && (pitch + 0.3).abs() < 1e-5 && (roll - 0.2).abs() < 1e-5);
    }
}
