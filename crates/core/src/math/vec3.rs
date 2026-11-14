//! [`Vec3`]: the exe's `Vector3`, and the x, y and z of its `Math::Vector4f`.

use std::ops::{Add, AddAssign, Mul, MulAssign, Neg, Sub, SubAssign};

use super::Vec2;
use super::angle::{DEGREES_PER_RADIAN, RADIANS_PER_DEGREE};

/// Three floats, x, y and z, as `Vector3::Vector3` (0x00451950) lays them out. Equality is `Vector3::Equals` (0x004D4EB0):
/// each component compared as a float, so a NaN equals nothing and -0 equals 0.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// The squared length at or under which a vector is no direction: the float 1e-6 `Vector3::Normalized` compares with
/// (0x00AE7094, at 0x00451A64) and `MovementController::SetDesiredFacing` (0x00A638EA) and `DirectionToTarget`'s normalise
/// (0x00A637E2) reach it through the same call; the float at 0x00B596B8 is the same value.
pub const NO_DIRECTION_SQUARED: f32 = 1e-6;

/// The squared length a vector must pass for `Vector3::NormalizedOrXAxis` to scale it, else it is the X axis: the float at
/// 0x00AF264C (1e-6).
pub const NORMALIZE_MIN_LENGTH_SQUARED: f32 = 1e-6;

impl Vec3 {
    /// `Vector3::Zero` (0x00465770, and 0x004D4F10): the static (0, 0, 0).
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);
    /// `Vector3::UnitX` (0x00451960): the static (1, 0, 0) at 0x00C1E870.
    pub const X: Self = Self::new(1.0, 0.0, 0.0);
    /// `Vector3::UnitY` (0x004EDE20): the static (0, 1, 0) at 0x00C30260.
    pub const Y: Self = Self::new(0.0, 1.0, 0.0);
    /// `Vector3::UnitZ` (0x0057C4F0): the static (0, 0, 1) at 0x00C1EED0, written on first use.
    pub const Z: Self = Self::new(0.0, 0.0, 1.0);

    /// `Vector3::Vector3` (0x00451950): the three floats stored.
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    /// The vector of three floats as a file, a save or a script's vector holds them (x, y, z).
    pub const fn from_array([x, y, z]: [f32; 3]) -> Self {
        Self { x, y, z }
    }

    /// The three floats (x, y, z), as a file, a save or a script's vector holds them.
    pub const fn to_array(self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }

    /// The x and y, where the exe reads only those two of a vector (`Vector3::LengthSquared2D` 0x004EADB0 copies them out at
    /// 0x004EADBC and 0x004EADC2).
    pub const fn xy(self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }

    /// `Vector3::Dot3` (0x008D8B60): y*y' + x*x' summed first, then z*z', rounded to a float.
    pub fn dot(self, o: Self) -> f32 {
        self.y * o.y + self.x * o.x + self.z * o.z
    }

    /// `Vector3::Cross` (0x00451AF0): `self` x `o`, each component a float product difference (`FSUBP` at 0x00451B08,
    /// 0x00451B16, 0x00451B25), the z as b.y*a.x - b.x*a.y.
    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            o.y * self.x - o.x * self.y,
        )
    }

    /// The squared length, summed z first, then y and x, as `Vector3::Normalized` (0x00451A64) leaves it.
    pub fn length_squared(self) -> f32 {
        self.z * self.z + (self.y * self.y + self.x * self.x)
    }

    /// `Vector3::Magnitude` (0x00451990): the square root (`_CIsqrt`, the call at 0x004519B4) of x*x + y*y summed first
    /// (`FADDP` at 0x004519A6), then z*z (0x004519AA), stored as a float before the root and after it. No test of the
    /// length: a zero vector is 0.
    pub fn length(self) -> f32 {
        (self.y * self.y + self.x * self.x + self.z * self.z).sqrt()
    }

    /// `Math::Vector4f::DistanceSquared` (0x0045B080): the difference taken in single precision (`SUBPS` at 0x0045B095),
    /// then its squares summed as [`Self::length`] sums them (0x0045B0B3, 0x0045B0B7).
    pub fn distance_squared(self, o: Self) -> f32 {
        let d = self - o;
        d.y * d.y + d.x * d.x + d.z * d.z
    }

    /// `Math::Vector4f::Distance` (0x004519D0): the square root (the call at 0x00451A11) of
    /// [`Self::distance_squared`]'s sum (`SUBPS` at 0x004519E5).
    pub fn distance(self, o: Self) -> f32 {
        self.distance_squared(o).sqrt()
    }

    /// `Vector3::Normalized` (0x00451A30): the unit vector, (1, 0, 0) for one whose squared length is 1e-6 (the float at
    /// 0x00AE7094) or less (0x00451A64: the squared length, summed z first then y and x as `FADDP` leaves it, compared with
    /// `FCOM`; a NaN is scaled, as the jump falls). A longer one is scaled by the float reciprocal of its length, `1 / sqrt`
    /// rounded to a float and multiplied in (0x00451AB1 to 0x00451ADA), not divided.
    pub fn normalized(self) -> Self {
        let squared = self.length_squared();
        if squared <= NO_DIRECTION_SQUARED {
            return Self::X;
        }
        let k = 1.0 / squared.sqrt();
        Self::new(k * self.x, k * self.y, k * self.z)
    }

    /// `Vector3::NormalizedOrXAxis` (0x004EDE50): the vector made unit, (1, 0, 0) for one whose squared length (y² + x², then
    /// z² added, on the x87 stack and stored as a float, 0x004EDE77) is [`NORMALIZE_MIN_LENGTH_SQUARED`] or under, a length of
    /// 0.001 and under. The compare is 0x004EDE85 (`test ah, 0x41` then the `jp` at 0x004EDE8E): the vector is scaled on
    /// greater and on a NaN, which so stays a NaN. The exe scales by `RSQRTSS` with a Newton step (0x004EDEE1-0x004EDF09),
    /// the processor's estimate; the exact value is used here. The callers are `Quaternion::FromTo` 0x004EDF80 and
    /// `UpdateTrail` 0x005B0F60.
    pub fn normalized_or_x_axis(self) -> Self {
        let [x, y, z] = self.to_array().map(f64::from);
        let squared = ((y * y + x * x) + z * z) as f32;
        if squared <= NORMALIZE_MIN_LENGTH_SQUARED {
            return Self::X;
        }
        let k = squared.sqrt().recip();
        Self::new(k * self.x, k * self.y, k * self.z)
    }

    /// `Vector3::Normalized` (0x0057BEC0), the particles' own: the vector times the reciprocal square root of its squared
    /// length (summed as [`Self::length_squared`] sums it; `RSQRTSS` at 0x0057BEF1, the exact value used here), with no
    /// test of the length: a zero vector is inf times 0, NaN.
    pub fn normalized_unguarded(self) -> Self {
        let k = 1.0 / self.length_squared().sqrt();
        Self::new(self.x * k, self.y * k, self.z * k)
    }

    /// `Vector3::DivideScalar` (0x004D47E0): the vector times the reciprocal of `s`, the reciprocal rounded to a float first
    /// (`FDIVRP` at 0x004D47EE, stored at 0x004D47F0); not a division of each component.
    pub fn divide_scalar(self, s: f32) -> Self {
        let k = 1.0 / s;
        Self::new(self.x * k, self.y * k, self.z * k)
    }

    /// `Vector3::RotateAboutAxis` (0x0053DFA0): the vector turned by `angle` radians about `axis`, right-handed, by the
    /// matrix c I + (1 - c) a a^T + s [a]x. The axis is taken as given, not normalised. The sine and cosine of the float
    /// angle are each rounded to a float (`FSINCOS` at 0x0053DFB7, stored at 0x0053DFBD and 0x0053DFC3), and 1 - c too
    /// (0x0053DFD9); the products and sums after stay in the x87's width, in the exe's order, and each component is rounded
    /// to a float once (0x0053E031, 0x0053E06A, 0x0053E0A9).
    pub fn rotate_about_axis(self, axis: Self, angle: f32) -> Self {
        let (s, c) = f64::from(angle).sin_cos();
        let (s, c) = (f64::from(s as f32), f64::from(c as f32));
        let k = f64::from((1.0 - c) as f32);
        let [ax, ay, az] = axis.to_array().map(f64::from);
        let [vx, vy, vz] = self.to_array().map(f64::from);
        let xk = ax * k;
        let (xy, xz, yz) = (ay * xk, xk * az, ay * k * az);
        let (xs, ys, zs) = (s * ax, ay * s, az * s);
        let diagonal = |a: f64| (a * a - 1.0) * k + 1.0;
        Self::new(
            (diagonal(ax) * vx + (xy - zs) * vy + (ys + xz) * vz) as f32,
            ((xy + zs) * vx + diagonal(ay) * vy + (yz - xs) * vz) as f32,
            ((yz + xs) * vy + (xz - ys) * vx + diagonal(az) * vz) as f32,
        )
    }

    /// `Vector3::ProjectOnto` (0x0076EA20): the vector projected on `b`, `b` scaled by a.b / b.b. The dot is summed y then x
    /// then z (0x0076EA30..0x0076EA46) and the squared length of `b` z last (0x0076EA50..0x0076EA5E), each rounded to a
    /// float, and the quotient (0x0076EA66) rounded to a float before it scales each of `b`'s components
    /// (0x0076EA6E..0x0076EA87). No test of `b`'s length: a zero `b` gives 0/0, NaN.
    pub fn project_onto(self, b: Self) -> Self {
        let k = self.dot(b) / b.length_squared();
        Self::new(k * b.x, k * b.y, k * b.z)
    }

    /// `Vector3::Elevation` (0x004EE5A0): the angle above the xy plane in degrees. h is the float square root of
    /// y*y + x*x, each product and the sum rounded to a float; atan2 of (z, h) is taken in double precision and rounded to
    /// a float, then multiplied by the double at 0x00AF0E50 ([`DEGREES_PER_RADIAN`]) and rounded to a float again.
    pub fn elevation(self) -> f32 {
        let h = (self.y * self.y + self.x * self.x).sqrt();
        let radians = f64::from(self.z).atan2(f64::from(h)) as f32;
        (f64::from(radians) * DEGREES_PER_RADIAN) as f32
    }

    /// `Vector3::ToAngle` (0x004EE570): the bearing on the ground in degrees, atan2(-x, y) taken in double precision and
    /// rounded to a float, then multiplied by the double at 0x00AF0E50 ([`DEGREES_PER_RADIAN`]) and rounded again.
    pub fn to_angle(self) -> f32 {
        let radians = f64::from(-self.x).atan2(f64::from(self.y)) as f32;
        (f64::from(radians) * DEGREES_PER_RADIAN) as f32
    }

    /// `Vector3::FromAngle` (0x004EAE30): the unit vector on the ground at the bearing `degrees`, [`Self::to_angle`]'s
    /// inverse: (sin r, cos r, 0) with r the negated angle (`FCHS` at 0x004EAE3A) times the double at 0x00AF14C0
    /// ([`RADIANS_PER_DEGREE`], 0x004EAE40) rounded to a float (0x004EAE4F), its sine and cosine taken by `FSINCOS`
    /// (0x004EAE57) and each rounded to a float.
    pub fn from_angle(degrees: f32) -> Self {
        let radians = (f64::from(-degrees) * RADIANS_PER_DEGREE) as f32;
        let (s, c) = f64::from(radians).sin_cos();
        Self::new(s as f32, c as f32, 0.0)
    }

    /// `Vector3::AngleBetweenUnit` (0x004D4B80) of two unit vectors: the dot (y, then x, then z), 0 or pi where its
    /// magnitude reaches 1 (the compare at 0x004D4BB0), else the x87 `acos` (0x008E5ED0) rounded to a float.
    pub fn angle_between_unit(self, b: Self) -> f32 {
        let dot = self.y * b.y + self.x * b.x + self.z * b.z;
        if dot.abs() >= 1.0 {
            return if dot < 0.0 { std::f32::consts::PI } else { 0.0 };
        }
        f64::from(dot).acos() as f32
    }

    /// `Vector3::AngleBetweenRadians` (0x004D4C20): the unsigned angle in radians between two vectors on the ground. Each is
    /// copied with its z 0 (`FLDZ` at 0x004D4C40), `b` normalised first (CALL 0x00451A30 at 0x004D4C5B), then `self`
    /// (0x004D4C6E), by [`Self::normalized`], so one too short is (1, 0, 0); the answer is [`Self::angle_between_unit`] of
    /// the two (CALL 0x004D4B80 at 0x004D4C77). Their z is never read.
    pub fn angle_between_radians(self, b: Self) -> f32 {
        let b = Self::new(b.x, b.y, 0.0).normalized(); // CALL 0x00451A30 at 0x004D4C5B
        let a = Self::new(self.x, self.y, 0.0).normalized(); // CALL 0x00451A30 at 0x004D4C6E
        a.angle_between_unit(b) // CALL 0x004D4B80 at 0x004D4C77
    }

    /// `Vector3::AngleBetween` (0x004D4C90): the unsigned angle between two vectors on the ground, in degrees: the radians
    /// ([`Self::angle_between_radians`], CALL 0x004D4C9B) multiplied by the double at 0x00AF0E50 ([`DEGREES_PER_RADIAN`],
    /// 0x004D4CA0) and rounded to a float.
    pub fn angle_between(self, b: Self) -> f32 {
        let radians = self.angle_between_radians(b); // CALL 0x004D4C9B
        (f64::from(radians) * DEGREES_PER_RADIAN) as f32
    }

    /// `Vector3::SignedAngleBetweenRadians` (0x004D4CC0) of two unit vectors: [`Self::angle_between_unit`] (CALL 0x004D4B80
    /// at 0x004D4CCC), negated (`FCHS` at 0x004D4CF7) when the xy cross `b.y * a.x - a.y * b.x` is below 0 (counterclockwise
    /// is positive). The cross stays on the x87 stack, unrounded to a float (0x004D4CD5 to 0x004D4CE4): each product of two
    /// floats is exact in a double, so only its true sign counts; 0 and a NaN cross leave the angle as it is (`TEST AH,
    /// 0x5`, `JP`).
    pub fn signed_angle_between_radians(self, b: Self) -> f32 {
        let angle = self.angle_between_unit(b); // CALL 0x004D4B80 at 0x004D4CCC
        let [ax, ay, bx, by] = [self.x, self.y, b.x, b.y].map(f64::from);
        if by * ax - ay * bx < 0.0 { -angle } else { angle }
    }

    /// `Vector3::SignedAngleBetween` (0x004D4D10): the same in degrees, the radians (CALL 0x004D4CC0 at 0x004D4D1B) times
    /// the double at 0x00AF0E50 ([`DEGREES_PER_RADIAN`], 0x004D4D20), rounded to a float.
    pub fn signed_angle_between(self, b: Self) -> f32 {
        (f64::from(self.signed_angle_between_radians(b)) * DEGREES_PER_RADIAN) as f32
    }
}

/// The difference of two vectors, each component a single-precision subtraction: the exe inlines it as `SUBPS`
/// (`Geometry::FootOnSegment` at 0x004EAF28, `Math::Vector4f::Distance` at 0x004519E5).
impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

/// The sum of two vectors, each component a single-precision addition: the exe inlines it as `ADDPS`
/// (`Renderer::ShadowMaps::Partition::BuildFrustum` at 0x00451F1D).
impl Add for Vec3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

/// `Math::Vector4f::ScaledXYZ` (0x00462010): each of x, y and z times the float (`MULPS` at 0x00462050).
impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
}

/// The vector turned about: each component's sign changed, as `Quaternion::Conjugate` (0x004CBCB0) changes x, y and z's
/// (`FCHS` at 0x004CBCB6).
impl Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z)
    }
}

impl AddAssign for Vec3 {
    fn add_assign(&mut self, o: Self) {
        *self = *self + o;
    }
}

impl SubAssign for Vec3 {
    fn sub_assign(&mut self, o: Self) {
        *self = *self - o;
    }
}

impl MulAssign<f32> for Vec3 {
    fn mul_assign(&mut self, s: f32) {
        *self = *self * s;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x004D4EB0: three float compares, so a NaN component equals nothing and the two zeros are equal.
    #[test]
    fn equality_is_three_float_compares() {
        assert_eq!(Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, 2.0, 3.0));
        assert_ne!(Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, 2.0, 3.5));
        assert_eq!(Vec3::new(0.0, -0.0, 0.0), Vec3::ZERO);
        let nan = Vec3::new(f32::NAN, 0.0, 0.0);
        assert_ne!(nan, nan);
    }

    /// 0x00465770, 0x00451960, 0x004EDE20, 0x0057C4F0: the statics.
    #[test]
    fn the_unit_statics_are_the_axes() {
        assert_eq!(Vec3::ZERO.to_array(), [0.0, 0.0, 0.0]);
        assert_eq!(Vec3::X.to_array(), [1.0, 0.0, 0.0]);
        assert_eq!(Vec3::Y.to_array(), [0.0, 1.0, 0.0]);
        assert_eq!(Vec3::Z.to_array(), [0.0, 0.0, 1.0]);
    }

    /// 0x00451990: sqrt((y² + x²) + z²), and 0 for the zero vector (no guard, no fallback).
    #[test]
    fn magnitude_is_the_root_of_the_squares_and_zero_for_zero() {
        assert_eq!(Vec3::new(3.0, 4.0, 12.0).length(), 13.0);
        assert_eq!(Vec3::ZERO.length(), 0.0);
        assert!(Vec3::new(f32::NAN, 0.0, 0.0).length().is_nan());
    }

    /// 0x00451990 sums x's and y's squares before z's (`FADDP` at 0x004519A6, then 0x004519AA): the last bit is that
    /// order's, not z-first's.
    #[test]
    fn magnitude_sums_x_and_y_before_z() {
        let v = Vec3::new(1.0e4, 3.0e-1, 4.0e-1);
        assert_eq!(
            v.length().to_bits(),
            ((v.y * v.y + v.x * v.x) + v.z * v.z).sqrt().to_bits()
        );
    }

    /// 0x004519D0 and 0x0045B080: the difference in single precision first, then the same sum as the magnitude's.
    #[test]
    fn distance_is_the_magnitude_of_the_float_difference() {
        let (a, b) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 6.0, 15.0));
        assert_eq!(a.distance(b), 13.0);
        assert_eq!(a.distance_squared(b), 169.0);
        assert_eq!(a.distance(b), b.distance(a));
        assert_eq!(a.distance(a), 0.0);
        let (p, q) = (Vec3::new(1.0e8, 0.0, 0.0), Vec3::new(1.0e8 + 8.0, 3.0, 0.0));
        assert_eq!(
            p.distance(q),
            (q - p).length(),
            "the difference is rounded to floats before it is squared"
        );
    }

    /// 0x008D8B60: y, then x, then z.
    #[test]
    fn dot3_sums_y_then_x_then_z() {
        let (a, b) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, -5.0, 6.0));
        assert_eq!(a.dot(b), 12.0);
        assert_eq!(a.dot(b), b.dot(a));
        let (a, b) = (Vec3::new(3.0e-4, 1.0e4, 7.0e-4), Vec3::new(1.0, 1.0, 1.0));
        assert_eq!(a.dot(b).to_bits(), (a.y * b.y + a.x * b.x + a.z * b.z).to_bits());
    }

    /// 0x00451AF0: right-handed, x cross y is z, and a vector crossed with itself is zero.
    #[test]
    fn cross_is_right_handed() {
        assert_eq!(Vec3::X.cross(Vec3::Y), Vec3::Z);
        assert_eq!(Vec3::Y.cross(Vec3::Z), Vec3::X);
        assert_eq!(Vec3::Z.cross(Vec3::X), Vec3::Y);
        assert_eq!(Vec3::Y.cross(Vec3::X), -Vec3::Z);
        let v = Vec3::new(1.5, -2.0, 0.25);
        assert_eq!(v.cross(v), Vec3::ZERO);
    }

    /// 0x00451A30: a squared length of 1e-6 or less, zero included, is (1, 0, 0); a longer vector is unit; a NaN is scaled.
    #[test]
    fn normalized_gives_unit_x_at_or_under_the_epsilon() {
        assert_eq!(Vec3::ZERO.normalized(), Vec3::X);
        assert_eq!(Vec3::new(0.0, 0.0, 5e-4).normalized(), Vec3::X);
        assert_eq!(Vec3::new(0.0, 3.0, 4.0).normalized(), Vec3::new(0.0, 0.6, 0.8));
        assert!(Vec3::new(f32::NAN, 1.0, 0.0).normalized().x.is_nan());
        let squared_at_epsilon = Vec3::new(NO_DIRECTION_SQUARED.sqrt(), 0.0, 0.0);
        if squared_at_epsilon.length_squared() <= NO_DIRECTION_SQUARED {
            assert_eq!(
                squared_at_epsilon.normalized(),
                Vec3::X,
                "equal to the epsilon is still no direction"
            );
        }
    }

    /// 0x0057BEC0: no guard, so the zero vector is NaN, where 0x00451A30 gives (1, 0, 0).
    #[test]
    fn the_unguarded_normalize_makes_zero_a_nan() {
        assert!(Vec3::ZERO.normalized_unguarded().x.is_nan());
        let unit = Vec3::new(0.0, 3.0, 4.0).normalized_unguarded();
        assert!((unit.length() - 1.0).abs() < 1e-6);
    }

    /// 0x004EAE30 is 0x004EE570's inverse: bearing 0 is +y, 90 is -x.
    #[test]
    fn from_angle_is_to_angles_inverse() {
        assert_eq!(Vec3::from_angle(0.0), Vec3::Y);
        let west = Vec3::from_angle(90.0);
        // The exe's factor is a little under pi / 180, so a quarter turn's cosine is 1.2e-6, not 0.
        assert!((west.x + 1.0).abs() < 1e-6 && west.y.abs() < 2e-6 && west.z == 0.0);
        for degrees in [-170.0f32, -45.0, 10.0, 135.0] {
            assert!((Vec3::from_angle(degrees).to_angle() - degrees).abs() < 1e-3);
        }
    }

    /// The inlined operations: component by component in single precision.
    #[test]
    fn add_sub_scale_and_negate_work_by_component() {
        let (a, b) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.5, -1.0, 4.0));
        assert_eq!(a + b, Vec3::new(1.5, 1.0, 7.0));
        assert_eq!(a - b, Vec3::new(0.5, 3.0, -1.0));
        assert_eq!(a * 2.0, Vec3::new(2.0, 4.0, 6.0));
        assert_eq!(-a, Vec3::new(-1.0, -2.0, -3.0));
        let mut c = a;
        c += b;
        c -= a;
        c *= 2.0;
        assert_eq!(c, Vec3::new(1.0, -2.0, 8.0));
        assert_eq!(a.xy(), Vec2::new(1.0, 2.0));
        assert_eq!(Vec3::from_array(a.to_array()), a);
    }
}
