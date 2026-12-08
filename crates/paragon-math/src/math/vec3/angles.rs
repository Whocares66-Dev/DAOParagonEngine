//! Bearing, elevation, and angle-between operations for [`Vec3`].

use super::super::angle::{DEGREES_PER_RADIAN, RADIANS_PER_DEGREE};
use super::Vec3;

impl Vec3 {
    /// `Vector3::Elevation` (0x004EE5A0): the angle above the xy plane in degrees. h is the float square root of y*y +
    /// x*x, each product and the sum rounded to a float; atan2 of (z, h) is taken in double precision and rounded to a
    /// float, then multiplied by the double at 0x00AF0E50 ([`DEGREES_PER_RADIAN`]) and rounded to a float again.
    #[inline]
    pub fn elevation(self) -> f32 {
        let h = (self.y * self.y + self.x * self.x).sqrt();
        let radians = f64::from(self.z).atan2(f64::from(h)) as f32;
        (f64::from(radians) * DEGREES_PER_RADIAN) as f32
    }

    /// `Vector3::ToAngle` (0x004EE570): the bearing on the ground in degrees, atan2(-x, y) taken in double precision
    /// and rounded to a float, then multiplied by the double at 0x00AF0E50 ([`DEGREES_PER_RADIAN`]) and rounded again.
    #[inline]
    pub fn to_angle(self) -> f32 {
        let radians = f64::from(-self.x).atan2(f64::from(self.y)) as f32;
        (f64::from(radians) * DEGREES_PER_RADIAN) as f32
    }

    /// `Vector3::FromAngle` (0x004EAE30): the unit vector on the ground at the bearing `degrees`, [`Self::to_angle`]'s
    /// inverse: (sin r, cos r, 0) with r the negated angle (`FCHS` at 0x004EAE3A) times the double at 0x00AF14C0
    /// ([`RADIANS_PER_DEGREE`], 0x004EAE40) rounded to a float (0x004EAE4F), its sine and cosine taken by `FSINCOS`
    /// (0x004EAE57) and each rounded to a float.
    #[inline]
    pub fn from_angle(degrees: f32) -> Self {
        let radians = (f64::from(-degrees) * RADIANS_PER_DEGREE) as f32;
        let (s, c) = f64::from(radians).sin_cos();
        Self::new(s as f32, c as f32, 0.0)
    }

    /// `Vector3::AngleBetweenUnit` (0x004D4B80) of two unit vectors: the dot (y, then x, then z), 0 or pi where its
    /// magnitude reaches 1 (the compare at 0x004D4BB0), else the x87 `acos` (0x008E5ED0) rounded to a float.
    #[inline]
    pub fn angle_between_unit(self, b: Self) -> f32 {
        let dot = self.y * b.y + self.x * b.x + self.z * b.z;
        if dot.abs() >= 1.0 {
            return if dot < 0.0 { std::f32::consts::PI } else { 0.0 };
        }
        f64::from(dot).acos() as f32
    }

    /// `Vector3::AngleBetweenUnitDegrees` (0x004D4BF0): [`Self::angle_between_unit`] (CALL 0x004D4B80 at 0x004D4BFB)
    /// times the double at 0x00AF0E50 ([`DEGREES_PER_RADIAN`], 0x004D4C00), rounded to a float.
    #[inline]
    pub fn angle_between_unit_degrees(self, b: Self) -> f32 {
        (f64::from(self.angle_between_unit(b)) * DEGREES_PER_RADIAN) as f32
    }

    /// `Vector3::AngleBetweenRadians` (0x004D4C20): the unsigned angle in radians between two vectors on the ground.
    /// Each is copied with its z 0 (`FLDZ` at 0x004D4C40), `b` normalised first (CALL 0x00451A30 at 0x004D4C5B), then
    /// `self` (0x004D4C6E), by [`Self::normalized`], so one too short is (1, 0, 0); the answer is
    /// [`Self::angle_between_unit`] of the two (CALL 0x004D4B80 at 0x004D4C77). Their z is never read.
    #[inline]
    pub fn angle_between_radians(self, b: Self) -> f32 {
        let b = Self::new(b.x, b.y, 0.0).normalized(); // CALL 0x00451A30 at 0x004D4C5B
        let a = Self::new(self.x, self.y, 0.0).normalized(); // CALL 0x00451A30 at 0x004D4C6E
        a.angle_between_unit(b) // CALL 0x004D4B80 at 0x004D4C77
    }

    /// `Vector3::AngleBetween` (0x004D4C90): the unsigned angle between two vectors on the ground, in degrees: the
    /// radians ([`Self::angle_between_radians`], CALL 0x004D4C9B) multiplied by the double at 0x00AF0E50
    /// ([`DEGREES_PER_RADIAN`], 0x004D4CA0) and rounded to a float.
    #[inline]
    pub fn angle_between(self, b: Self) -> f32 {
        let radians = self.angle_between_radians(b); // CALL 0x004D4C9B
        (f64::from(radians) * DEGREES_PER_RADIAN) as f32
    }

    /// `Vector3::SignedAngleBetweenRadians` (0x004D4CC0) of two unit vectors: [`Self::angle_between_unit`] (CALL
    /// 0x004D4B80 at 0x004D4CCC), negated (`FCHS` at 0x004D4CF7) when the xy cross `b.y * a.x - a.y * b.x` is below 0
    /// (counterclockwise is positive). The cross stays on the x87 stack, unrounded to a float (0x004D4CD5 to
    /// 0x004D4CE4): each product of two floats is exact in a double, so only its true sign counts; 0 and a NaN cross
    /// leave the angle as it is (`TEST AH, 0x5`, `JP`).
    #[inline]
    pub fn signed_angle_between_radians(self, b: Self) -> f32 {
        let angle = self.angle_between_unit(b); // CALL 0x004D4B80 at 0x004D4CCC
        let [ax, ay, bx, by] = [self.x, self.y, b.x, b.y].map(f64::from);
        if by * ax - ay * bx < 0.0 { -angle } else { angle }
    }

    /// `Vector3::SignedAngleBetween` (0x004D4D10): the same in degrees, the radians (CALL 0x004D4CC0 at 0x004D4D1B)
    /// times the double at 0x00AF0E50 ([`DEGREES_PER_RADIAN`], 0x004D4D20), rounded to a float.
    #[inline]
    pub fn signed_angle_between(self, b: Self) -> f32 {
        (f64::from(self.signed_angle_between_radians(b)) * DEGREES_PER_RADIAN) as f32
    }
}
