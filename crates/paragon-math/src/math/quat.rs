//! [`Quat`]: the exe's `Quaternion` (x, y, z, w), with the Euler order the exe measures a look in (yaw about z, then
//! pitch about x, 0x004EE200).

mod euler;
mod ops;
mod trig;

#[cfg(test)]
mod tests;

use super::{TOLERANCE, Vec3};

/// Four floats, x, y, z and w, as the exe's `Quaternion` lays them out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

/// The dot `FromTo` measures the opposite case against: the double at 0x00AF0E48.
pub const FROM_TO_OPPOSITE_DOT: f64 = -1.0;

/// The 1 `FromTo` adds to the dot before doubling it: the double at 0x00ADE218 (0x004EE105).
pub const FROM_TO_DOT_OFFSET: f64 = 1.0;

/// The half `FromTo` takes of sqrt(2(dot + 1)) for w: the double at 0x00AE70F8 (0x004EE1D4).
pub const FROM_TO_HALF: f64 = 0.5;

/// The squared length under which `Quaternion::Normalize` (0x0068CB00) gives the identity: the float at 0x00B0E06C.
pub const QUAT_NORMALIZE_MIN_SQUARED: f32 = 1e-6;

/// The half `Quaternion::FromAxisAngle` (0x004CBC40) takes of its angle.
const HALF_ANGLE: f64 = 0.5;

impl Quat {
    /// No turn: (0, 0, 0, 1), what `Quaternion::Slerp` (0x004CBC10) writes before it mixes and `Normalize` (0x0068CB63)
    /// gives for a quaternion too short.
    pub const IDENTITY: Self = Self::from_xyzw(0.0, 0.0, 0.0, 1.0);

    #[inline]
    pub const fn from_xyzw(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }

    /// The quaternion of four floats (x, y, z, w) as a file or a save holds them.
    #[inline]
    pub const fn from_array([x, y, z, w]: [f32; 4]) -> Self {
        Self { x, y, z, w }
    }

    /// (x, y, z, w), as a save keeps it.
    #[inline]
    pub const fn to_array(self) -> [f32; 4] {
        [self.x, self.y, self.z, self.w]
    }

    /// `Quaternion::FromAxisAngle` (0x004CBC40): w the cosine and (x, y, z) the axis times the sine of half the angle
    /// (in radians), the two taken on the x87 and each rounded to a float before the axis is scaled. The axis is taken
    /// as given, not normalised.
    #[inline]
    pub fn from_axis_angle(axis: Vec3, angle: f32) -> Self {
        let (s, c) = (f64::from(angle) * HALF_ANGLE).sin_cos();
        let (s, c) = (s as f32, c as f32);
        Self::from_xyzw(s * axis.x, axis.y * s, s * axis.z, c)
    }

    /// [`Self::from_axis_angle`] about `Vector3::UnitX` (0x00451960), as `FromYawPitchRoll` makes its pitch
    /// (0x004EE200).
    #[inline]
    pub fn from_rotation_x(angle: f32) -> Self {
        Self::from_axis_angle(Vec3::X, angle)
    }

    /// [`Self::from_axis_angle`] about `Vector3::UnitY` (0x004EDE20), as `FromYawPitchRoll` makes its roll
    /// (0x004EE200).
    #[inline]
    pub fn from_rotation_y(angle: f32) -> Self {
        Self::from_axis_angle(Vec3::Y, angle)
    }

    /// [`Self::from_axis_angle`] about `Vector3::UnitZ` (0x0057C4F0), as `FromYawPitchRoll` makes its yaw (0x004EE200).
    #[inline]
    pub fn from_rotation_z(angle: f32) -> Self {
        Self::from_axis_angle(Vec3::Z, angle)
    }

    /// `Quaternion::FromTo` (0x004EDF80): the turn taking `from` onto `to`, each made unit by
    /// [`Vec3::normalized_or_x_axis`] first (0x004EE000, 0x004EE015). The dot of the two is summed on the x87 stack and
    /// stored as a float (0x004EE061); within [`TOLERANCE`] of -1 either way (added and taken off at 0x004EE06F and
    /// 0x004EE088, compared at 0x004EE071 and 0x004EE08A; a NaN is not) the two are opposite and the turn is a half
    /// turn about +z where `from` as it was passed is exactly (0, 1, 0) (`Vector3::Equals` 0x004D4EB0 against `UnitY`,
    /// 0x004EE0CF), about +y for any other. Else, with f = 2(dot + 1) stored as a float, it is (from x to) / sqrt(f)
    /// and w = sqrt(f) / 2 (0x004EE105-0x004EE1F6). The exe takes 1 / sqrt(f) by `RSQRTSS` with a Newton step and its
    /// reciprocal by `RCPSS` with another, the processor's estimates; the exact values are used here.
    #[inline]
    pub fn from_to(from: Vec3, to: Vec3) -> Self {
        let (f, t) = (from.normalized_or_x_axis(), to.normalized_or_x_axis());
        let wide = |a: Vec3| a.to_array().map(f64::from);
        let ([fx, fy, fz], [tx, ty, tz]) = (wide(f), wide(t));
        let d = f64::from(((ty * fy + tx * fx) + tz * fz) as f32);
        // Within TOLERANCE of -1 either way (false for NaN, matching the exe's two comparisons).
        if d + TOLERANCE >= FROM_TO_OPPOSITE_DOT && d - TOLERANCE <= FROM_TO_OPPOSITE_DOT {
            return if from == Vec3::Y {
                Self::from_xyzw(0.0, 0.0, 1.0, 0.0)
            } else {
                Self::from_xyzw(0.0, 1.0, 0.0, 0.0)
            };
        }
        let shifted = d + FROM_TO_DOT_OFFSET;
        let twice = (shifted + shifted) as f32;
        let inverse = f64::from(twice).sqrt().recip() as f32;
        let (cx, cy, cz) = (
            (fy * tz - ty * fz) as f32,
            (fz * tx - fx * tz) as f32,
            (ty * fx - fy * tx) as f32,
        );
        let w = (f64::from(inverse).recip() * FROM_TO_HALF) as f32;
        Self::from_xyzw(cx * inverse, cy * inverse, cz * inverse, w)
    }
}
