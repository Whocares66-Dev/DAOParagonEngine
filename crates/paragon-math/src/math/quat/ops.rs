//! Quaternion algebra, vector rotation, and slerp for [`Quat`].

use std::ops::Mul;

use super::super::{TOLERANCE, Vec3};
use super::trig::{fast_atan2, fast_sin};
use super::{QUAT_NORMALIZE_MIN_SQUARED, Quat};

impl Quat {
    /// The four-component dot as `Quaternion::SlerpImpl` sums it (0x004CBAA9 to 0x004CBAC3): x, then y, z and w.
    #[inline]
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z + self.w * o.w
    }

    /// The unit quaternion, `Quaternion::Normalize` (0x0068CB00): a squared length under 1e-6 (the float at 0x00B0E06C)
    /// is the identity (0x0068CB63), a case a look-at meets with a zero or tiny aim; a NaN is scaled, as the jump at
    /// 0x0068CB5F falls. The exe scales by `RSQRTSS` refined with one Newton step (0x0068CB7C to 0x0068CBA0), the
    /// processor's estimate and so a few ulps from the exact reciprocal; the exact `1 / sqrt` is used, since no state
    /// or picture shows those digits.
    #[inline]
    pub fn normalize(self) -> Self {
        let squared = self.dot(self);
        if squared < QUAT_NORMALIZE_MIN_SQUARED {
            return Self::IDENTITY;
        }
        let k = 1.0 / squared.sqrt();
        Self::from_xyzw(k * self.x, k * self.y, k * self.z, k * self.w)
    }

    /// `Quaternion::Conjugate` (0x004CBCB0): x, y and z negated, w kept; the inverse of a unit quaternion.
    #[inline]
    pub fn conjugate(self) -> Self {
        Self::from_xyzw(-self.x, -self.y, -self.z, self.w)
    }

    /// `Quaternion::RotateVector` (0x004CB6D0): `v` turned by the rotation, through the rotation's matrix written out,
    /// each off-diagonal term a doubled sum or difference of two products and each diagonal one 1 less a doubled sum of
    /// two squares. The quaternion is taken as given, not normalised: one that is not unit scales as well as turns. The
    /// nine products of two components are each stored as a float (0x004CB6DB to 0x004CB729); the sums, doublings and
    /// products with `v` after stay in the x87's width, the doubling by the double at 0x00AE7108 before the product
    /// with `v`. Each row is summed in the exe's order (x: the `v.x`, `v.y`, `v.z` terms; y: `v.y`, `v.x`, `v.z`; z:
    /// `v.x`, `v.y`, `v.z`) and each component is rounded to a float once (0x004CB76E, 0x004CB7A4, 0x004CB7E2).
    #[inline]
    pub fn rotate(self, v: Vec3) -> Vec3 {
        let Self { x, y, z, w } = self;
        let wide = |a: f32, b: f32| f64::from(a * b);
        let (xx, yy, zz) = (wide(x, x), wide(y, y), wide(z, z));
        let (xy, xz, xw) = (wide(y, x), wide(z, x), wide(w, x));
        let (yz, yw, zw) = (wide(z, y), wide(w, y), wide(z, w));
        let [vx, vy, vz] = v.to_array().map(f64::from);
        Vec3::new(
            ((1.0 - (yy + zz) * 2.0) * vx + (xy - zw) * 2.0 * vy + (yw + xz) * 2.0 * vz) as f32,
            ((1.0 - (xx + zz) * 2.0) * vy + (xy + zw) * 2.0 * vx + (yz - xw) * 2.0 * vz) as f32,
            ((xz - yw) * 2.0 * vx + (yz + xw) * 2.0 * vy + (1.0 - (xx + yy) * 2.0) * vz) as f32,
        )
    }

    /// `Quaternion::Slerp` (0x004CBC10, its work in `SlerpImpl` 0x004CBAA0): the mix of `self` and `end` at `t`, the
    /// short way round. With d the dot of the two stored as a float: where 1 - |d| is at or under [`TOLERANCE`]
    /// (`FCOMP` at 0x004CBAE9), or does not compare, the weights are 1 - t and t, a straight line whose result is
    /// **not** normalised after; else the angle is `FastAtan2` (0x004CB930) of (sqrt(1 - d²), |d|) and the weights
    /// `FastSin` (0x004CB3E0) of (1 - t) and t times it, over the angle's sine. `end`'s weight is negated when d is
    /// under 0 or a NaN (`FLDZ`, `FCOMP`, `JNP` at 0x004CBBB5 to 0x004CBBC0), and each component is `end`'s times its
    /// weight plus `self`'s times its own (0x004CBBCA to 0x004CBC09). The exe takes 1 / sqrt(1 - d²) by `RSQRTSS` with
    /// a Newton step (0x004CBB0D), the processor's estimate; the exact value is used here.
    #[inline]
    pub fn slerp(self, end: Self, t: f32) -> Self {
        let wide = f64::from;
        let ([ax, ay, az, aw], [bx, by, bz, bw]) = (self.to_array().map(wide), end.to_array().map(wide));
        // The dot stays on the x87 stack until its store (0x004CBAC5), as 1 - d² (0x004CBB03), (1 - t) times the angle
        // (0x004CBB6B) and each component's two products and their sum do (0x004CBBDF to 0x004CBC09).
        let d = (bx * ax + ay * by + az * bz + aw * bw) as f32;
        let size = d.abs();
        let size_wide = wide(size);
        let far = 1.0 - size_wide > TOLERANCE;
        let (from_weight, mut to_weight) = if far {
            let sine_squared = (1.0 - size_wide * size_wide) as f32;
            let inverse_sine = 1.0 / sine_squared.sqrt();
            let angle = fast_atan2(sine_squared * inverse_sine, size);
            let from_angle = ((1.0 - wide(t)) * wide(angle)) as f32;
            (fast_sin(from_angle) * inverse_sine, fast_sin(angle * t) * inverse_sine)
        } else {
            (1.0 - t, t)
        };
        if d < 0.0 || d.is_nan() {
            to_weight = -to_weight;
        }
        let (from_weight, to_weight) = (wide(from_weight), wide(to_weight));
        let mix = |from: f64, to: f64| (to * to_weight + from_weight * from) as f32;
        Self::from_xyzw(mix(ax, bx), mix(ay, by), mix(az, bz), mix(aw, bw))
    }
}

/// `Quaternion::Multiply` (0x004CB640): the turn `r` first, then `self`, the Hamilton product, neither operand nor the
/// result normalised. Each component's four products are summed in the disassembly's order (the decompile reorders
/// them): x as ((x r.w + r.x w) + y r.z) - z r.y, y as ((r.y w - r.z x) + y r.w) + z r.x, z as ((r.z w + r.y x) - y
/// r.x) + z r.w, w as ((w r.w - x r.x) - r.y y) - z r.z (stores at 0x004CB668, 0x004CB686, 0x004CB6A5, 0x004CB6C4).
///
/// Every product and sum is a float's: the sums are on the x87 stack, and the game's thread runs the x87 at single
/// precision, the device being created without D3DCREATE_FPU_PRESERVE (`D3DDriver::ChooseBehaviorFlags` 0x00865610
/// gives 0x40 or 0x20 with or without 0x10, 0x00865A36 adds 4, none is 2; see `display_gamma`), so each `FMUL`, `FADDP`
/// and `FSUBP` rounds to 24 bits and the store rounds nothing more.
///
/// Left: the exe stores x (0x004CB668) before it reads the operands for y, z and w, so an output sharing memory with
/// an operand would change them. No caller passes one (each output is the caller's own stack slot, or its out pointer
/// with both operands its locals: `FromYawPitchRoll` 0x004EE2F9, `GetStageLocalOrientation` 0x007CF71D), and `Mul`
/// takes its operands by value.
impl Mul for Quat {
    type Output = Self;

    #[inline]
    fn mul(self, r: Self) -> Self {
        let Self { x, y, z, w } = self;
        Self::from_xyzw(
            ((x * r.w + r.x * w) + y * r.z) - z * r.y,
            ((r.y * w - r.z * x) + y * r.w) + z * r.x,
            ((r.z * w + r.y * x) - y * r.x) + z * r.w,
            ((w * r.w - x * r.x) - r.y * y) - z * r.z,
        )
    }
}
