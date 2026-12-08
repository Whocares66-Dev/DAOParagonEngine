//! Arithmetic operator implementations for [`Vec3`].

use std::ops::{Add, AddAssign, Mul, MulAssign, Neg, Sub, SubAssign};

use super::Vec3;

/// The difference of two vectors, each component a single-precision subtraction: the exe inlines it as `SUBPS`
/// (`Geometry::FootOnSegment` at 0x004EAF28, `Math::Vector4f::Distance` at 0x004519E5).
impl Sub for Vec3 {
    type Output = Self;

    #[inline]
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

/// The sum of two vectors, each component a single-precision addition: the exe inlines it as `ADDPS`
/// (`Renderer::ShadowMaps::Partition::BuildFrustum` at 0x00451F1D).
impl Add for Vec3 {
    type Output = Self;

    #[inline]
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

/// `Math::Vector4f::ScaledXYZ` (0x00462010): each of x, y and z times the float (`MULPS` at 0x00462050). Also
/// `Vector3::Scale3` (0x008D8B00): each x87 product of two floats is exact and stored as a float once (`FSTP` at
/// 0x008D8B14, 0x008D8B1B, 0x008D8B21), which is the f32 product.
impl Mul<f32> for Vec3 {
    type Output = Self;

    #[inline]
    fn mul(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
}

/// The vector turned about: each component's sign changed, as `Quaternion::Conjugate` (0x004CBCB0) changes x, y and z's
/// (`FCHS` at 0x004CBCB6).
impl Neg for Vec3 {
    type Output = Self;

    #[inline]
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z)
    }
}

impl AddAssign for Vec3 {
    #[inline]
    fn add_assign(&mut self, o: Self) {
        *self = *self + o;
    }
}

impl SubAssign for Vec3 {
    #[inline]
    fn sub_assign(&mut self, o: Self) {
        *self = *self - o;
    }
}

impl MulAssign<f32> for Vec3 {
    #[inline]
    fn mul_assign(&mut self, s: f32) {
        *self = *self * s;
    }
}
