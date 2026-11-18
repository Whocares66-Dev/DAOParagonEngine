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

    /// `Vector3::Dot3` (0x008D8B60): y*y' + x*x' summed first (`FADDP` at 0x008D8B72), then z*z' added (0x008D8B7A), and
    /// the sum stored as a float (`FSTP` at 0x008D8B7C). No test of either vector: a NaN anywhere is a NaN.
    ///
    /// Each product and each sum is a float's, though they stay on the x87 stack: the exe's device is created without
    /// D3DCREATE_FPU_PRESERVE (`D3DDriver::ChooseBehaviorFlags` 0x00865610, `CreateDevice` at 0x00865D67), so Direct3D
    /// leaves the game thread's x87 rounding every result to 24 bits, and the exe never sets the precision back (see
    /// [`crate::rendering::display_gamma::apply_brightness_contrast_gamma`]). So 2^24 + 1 + 1 is 2^24, each 1 lost in turn.
    ///
    /// Left: the x87's wider exponent, which holds a product past a float's range that the float here makes infinite;
    /// it takes components near 1e19, which no place or direction in the game is.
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
        let [x, y, z] = self.to_array().map(f64::from);
        let squared = (y * y + x * x + z * z) as f32;
        f64::from(squared).sqrt() as f32
    }

    /// `Math::Vector4f::DistanceSquared` (0x0045B080): the difference taken in single precision (`SUBPS` at 0x0045B095),
    /// then its squares summed as [`Self::length`] sums them (0x0045B0B3, 0x0045B0B7) and stored as a float.
    pub fn distance_squared(self, o: Self) -> f32 {
        let [x, y, z] = (self - o).to_array().map(f64::from);
        (y * y + x * x + z * z) as f32
    }

    /// `Math::Vector4f::Distance` (0x004519D0): the square root (the call at 0x00451A11) of
    /// [`Self::distance_squared`]'s sum (`SUBPS` at 0x004519E5).
    pub fn distance(self, o: Self) -> f32 {
        f64::from(self.distance_squared(o)).sqrt() as f32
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
    /// matrix c I + (1 - c) a a^T + s \[a\]x. The axis is taken as given, not normalised. The sine and cosine of the float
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

    /// `Vector3::Lerp` (0x005B0DB0): each component `a * (1 - t) + b * t`, the share `1 - t` made once and each product and
    /// sum rounded to a float. `t` is not clamped; 0 gives `self` and 1 gives `b` exactly.
    pub fn lerp(self, b: Self, t: f32) -> Self {
        let s = 1.0 - t;
        Self::new(s * self.x + t * b.x, self.y * s + b.y * t, s * self.z + b.z * t)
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

    /// `Vector3::AngleBetweenUnitDegrees` (0x004D4BF0): [`Self::angle_between_unit`] (CALL 0x004D4B80 at 0x004D4BFB) times
    /// the double at 0x00AF0E50 ([`DEGREES_PER_RADIAN`], 0x004D4C00), rounded to a float.
    pub fn angle_between_unit_degrees(self, b: Self) -> f32 {
        (f64::from(self.angle_between_unit(b)) * DEGREES_PER_RADIAN) as f32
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

/// `Math::Vector4f::ScaledXYZ` (0x00462010): each of x, y and z times the float (`MULPS` at 0x00462050). Also
/// `Vector3::Scale3` (0x008D8B00): each x87 product of two floats is exact and stored as a float once (`FSTP` at
/// 0x008D8B14, 0x008D8B1B, 0x008D8B21), which is the f32 product.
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
        let [x, y, z] = v.to_array().map(f64::from);
        assert_eq!(
            v.length().to_bits(),
            (((y * y + x * x) + z * z) as f32).sqrt().to_bits()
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

    /// 0x008D8B60: the 3-D dot product, z counted.
    #[test]
    fn dot3_is_the_dot_product_in_3d() {
        let (a, b) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, -5.0, 6.0));
        assert_eq!(a.dot(b), 12.0);
        assert_eq!(Vec3::Z.dot(Vec3::Z), 1.0);
        assert_eq!(Vec3::X.dot(Vec3::Y), 0.0);
    }

    /// 0x008D8B72 adds y*y' and x*x' before z*z' joins at 0x008D8B7A: where y and x cancel, a z of 1 survives, which
    /// z joined to either first would lose.
    #[test]
    fn dot3_sums_y_and_x_before_z() {
        let big = 2.0_f32.powi(60);
        let a = Vec3::new(-big, big, 1.0);
        assert_eq!(a.dot(Vec3::new(1.0, 1.0, 1.0)), 1.0);
    }

    /// 0x008D8B6B to 0x008D8B7A under the game's single-precision x87 (no D3DCREATE_FPU_PRESERVE, 0x00865610): each
    /// product and each sum is rounded to a float. 2^24 + 1 is 2^24 as a float, and 1 more is lost again, where sums
    /// kept wider would end at 2^24 + 2; (1 + 2^-12)² loses its 2^-24 as a float, so less 1 + 2^-11 it is 0.
    #[test]
    fn dot3_rounds_each_product_and_sum_to_a_float() {
        let a = Vec3::new(1.0, 16_777_216.0, 1.0);
        assert_eq!(a.dot(Vec3::new(1.0, 1.0, 1.0)), 16_777_216.0);
        let x = 1.0 + 2.0_f32.powi(-12);
        let a = Vec3::new(x, 1.0 + 2.0_f32.powi(-11), 0.0);
        assert_eq!(a.dot(Vec3::new(x, -1.0, 0.0)), 0.0);
        let (a, b) = (Vec3::new(3.0e-4, 1.0e4, 7.0e-4), Vec3::new(0.3, -1.7, 2.9));
        assert_eq!(a.dot(b).to_bits(), (a.y * b.y + a.x * b.x + a.z * b.z).to_bits());
    }

    /// 0x008D8B60: each product is the same pair's, so the order of the vectors is nothing.
    #[test]
    fn dot3_is_symmetric() {
        let (a, b) = (Vec3::new(3.0e-4, 1.0e4, 7.0e-4), Vec3::new(0.3, -1.7, 2.9));
        assert_eq!(a.dot(b).to_bits(), b.dot(a).to_bits());
    }

    /// 0x008D8B60 has no test: a NaN anywhere is a NaN, a zero vector gives 0.
    #[test]
    fn dot3_passes_a_nan_and_zero() {
        let v = Vec3::new(1.0, 2.0, 3.0);
        assert!(Vec3::new(0.0, 0.0, f32::NAN).dot(v).is_nan());
        assert!(v.dot(Vec3::new(f32::NAN, 0.0, 0.0)).is_nan());
        assert_eq!(Vec3::ZERO.dot(v), 0.0);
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

    /// 0x004D4BF0: the unit vectors' angle in degrees by the exe's factor; a dot at or past 1 either way is 0 or pi exactly.
    #[test]
    fn the_angle_between_unit_vectors_in_degrees() {
        let quarter = Vec3::X.angle_between_unit_degrees(Vec3::Y);
        assert_eq!(
            quarter,
            (f64::from(std::f32::consts::FRAC_PI_2) * DEGREES_PER_RADIAN) as f32
        );
        assert!((quarter - 90.0).abs() < 1e-3);
        assert_eq!(Vec3::X.angle_between_unit_degrees(Vec3::X), 0.0);
        assert!((Vec3::X.angle_between_unit_degrees(-Vec3::X) - 180.0).abs() < 1e-3);
        assert_eq!(
            Vec3::Z.angle_between_unit_degrees(Vec3::Y),
            quarter,
            "three components count"
        );
    }

    /// 0x004D4B80: a dot of 1 or more is exactly 0 (`FLDZ` at 0x004D4BBD, kept by `TEST AH, 0x41`), not acos of a
    /// rounded dot.
    #[test]
    fn angle_between_unit_0x004d4b80_is_zero_at_a_dot_of_one_or_more() {
        assert_eq!(Vec3::X.angle_between_unit(Vec3::X), 0.0);
        let v = Vec3::new(0.6, 0.0, 0.8);
        assert_eq!(v.angle_between_unit(v), 0.0);
        assert_eq!(Vec3::new(2.0, 0.0, 0.0).angle_between_unit(Vec3::X), 0.0);
    }

    /// 0x004D4B80: a dot of -1 or less is exactly the float pi at 0x00AF0E40 (0x004D4BCC).
    #[test]
    fn angle_between_unit_0x004d4b80_is_pi_at_a_dot_of_minus_one_or_less() {
        assert_eq!(Vec3::X.angle_between_unit(-Vec3::X), std::f32::consts::PI);
        assert_eq!(
            Vec3::new(0.0, -3.0, 0.0).angle_between_unit(Vec3::Y),
            std::f32::consts::PI
        );
    }

    /// 0x004D4B80: a dot below 1 in size goes to `_CIacos` (CALL 0x008E5ED0 at 0x004D4BDB): acos of the dot rounded to a
    /// float (y, then x, then z, stored at 0x004D4B9C), the result rounded to a float (0x004D4BE0).
    #[test]
    fn angle_between_unit_0x004d4b80_is_acos_of_the_float_dot_below_one() {
        assert_eq!(Vec3::X.angle_between_unit(Vec3::Y), std::f32::consts::FRAC_PI_2);
        let sixty = Vec3::new(0.5, 0.75f32.sqrt(), 0.0);
        let angle = sixty.angle_between_unit(Vec3::X);
        assert_eq!(angle, 0.5f64.acos() as f32);
        assert!((angle - std::f32::consts::FRAC_PI_3).abs() < 1e-6);
        let (a, b) = (Vec3::new(0.6, 0.0, 0.8), Vec3::new(0.0, 0.6, 0.8));
        let dot = a.y * b.y + a.x * b.x + a.z * b.z;
        assert_eq!(a.angle_between_unit(b), f64::from(dot).acos() as f32);
    }

    /// 0x004D4B80 does not normalise: the raw dot decides, so the zero vector is acos(0), a right angle, and a long
    /// vector's dot past 1 is 0 or pi whatever its true angle.
    #[test]
    fn angle_between_unit_0x004d4b80_takes_the_raw_dot_unnormalised() {
        assert_eq!(Vec3::ZERO.angle_between_unit(Vec3::Y), std::f32::consts::FRAC_PI_2);
        assert_eq!(Vec3::ZERO.angle_between_unit(Vec3::ZERO), std::f32::consts::FRAC_PI_2);
        assert_eq!(Vec3::new(3.0, 3.0, 0.0).angle_between_unit(Vec3::X), 0.0);
        assert_eq!(
            Vec3::new(-3.0, 3.0, 0.0).angle_between_unit(Vec3::X),
            std::f32::consts::PI
        );
        let half = Vec3::new(0.5, 0.0, 0.0);
        assert_eq!(half.angle_between_unit(Vec3::X), 0.5f64.acos() as f32);
    }

    /// 0x004D4B80: a NaN dot makes the compare at 0x004D4BB0 unordered, C0 set, so it goes to acos and gives NaN.
    #[test]
    fn angle_between_unit_0x004d4b80_gives_nan_for_a_nan_dot() {
        assert!(Vec3::new(f32::NAN, 0.0, 0.0).angle_between_unit(Vec3::X).is_nan());
        assert!(Vec3::X.angle_between_unit(Vec3::new(0.0, 0.0, f32::NAN)).is_nan());
    }

    /// The squared length as 0x00451A30 stores it (0x00451A4D): x² + y² summed, then z² added, each a float's result.
    fn normalized_squared(v: Vec3) -> f32 {
        (v.x * v.x + v.y * v.y) + v.z * v.z
    }

    /// 0x00451A61-0x00451AB0: a squared length under [`NO_DIRECTION_SQUARED`] (0x00AE7094), zero included, gives exactly
    /// (1, 0, 0), whatever way the vector pointed.
    #[test]
    fn normalized_0x00451a30_is_x_under_the_epsilon() {
        assert_eq!(Vec3::ZERO.normalized(), Vec3::X);
        for v in [
            Vec3::new(0.0, 0.0, 5e-4),
            Vec3::new(0.0, -3e-4, 0.0),
            Vec3::new(-5e-4, 5e-4, -5e-4),
            Vec3::new(-1e-4, 0.0, 0.0),
        ] {
            assert!(normalized_squared(v) < NO_DIRECTION_SQUARED);
            assert_eq!(v.normalized(), Vec3::X, "{v:?}");
        }
    }

    /// 0x00451A64: a squared length equal to the epsilon sets C3 alone, odd parity, so the `JP` is not taken: (1, 0, 0).
    /// The next float up is scaled.
    #[test]
    fn normalized_0x00451a30_is_x_exactly_at_the_epsilon() {
        let s = NO_DIRECTION_SQUARED.sqrt();
        let near_s = |i: i32| f32::from_bits((s.to_bits() as i32 + i) as u32);
        let at = (-8..=8)
            .flat_map(|i| (0..=16).map(move |j| Vec3::new(0.0, near_s(i), j as f32 * 2.5e-8)))
            .find(|v| normalized_squared(*v) == NO_DIRECTION_SQUARED)
            .expect("a vector squaring to the epsilon exactly");
        assert_eq!(at.normalized(), Vec3::X);
        let above = Vec3::new(0.0, near_s(9), 0.0);
        assert!(normalized_squared(above) > NO_DIRECTION_SQUARED);
        assert!(near(above.normalized(), Vec3::Y));
    }

    /// 0x00451AB1-0x00451AE4: over the epsilon the vector is made unit, its direction and signs kept.
    #[test]
    fn normalized_0x00451a30_scales_to_unit_over_the_epsilon() {
        assert!(near(Vec3::new(0.0, 3.0, 4.0).normalized(), Vec3::new(0.0, 0.6, 0.8)));
        assert!(near(Vec3::new(0.0, 0.0, 0.002).normalized(), Vec3::Z));
        assert!(near(Vec3::new(-7.0, 0.0, 0.0).normalized(), -Vec3::X));
        let u = Vec3::new(1.5, -2.0, 0.25).normalized();
        assert!((u.length() - 1.0).abs() < 1e-6);
        assert!(u.x > 0.0 && u.y < 0.0 && u.z > 0.0);
        assert!((u.x / u.y - 1.5 / -2.0).abs() < 1e-6);
    }

    /// 0x00451AB6-0x00451AE4: the float root, then its float reciprocal (`FDIVRP`, stored at 0x00451AC6), multiplied
    /// into each component: k * c, not c / length.
    #[test]
    fn normalized_0x00451a30_multiplies_by_the_float_reciprocal() {
        for v in [
            Vec3::new(3.0, 4.0, 0.0),
            Vec3::new(2.0, 3.0, 6.0),
            Vec3::new(1.0, 1.0, 1.0),
            Vec3::new(-0.3, 0.7, 1.1),
        ] {
            let k = 1.0 / normalized_squared(v).sqrt();
            assert_eq!(v.normalized(), Vec3::new(k * v.x, k * v.y, k * v.z), "{v:?}");
        }
    }

    /// 0x00451A5B-0x00451A64: a NaN makes the compare unordered (C0, C2 and C3 set, even parity), so the `JP` is taken
    /// and the vector is scaled: NaN, not (1, 0, 0).
    #[test]
    fn normalized_0x00451a30_scales_a_nan() {
        let n = Vec3::new(f32::NAN, 1.0, 0.0).normalized();
        assert!(n.x.is_nan() && n.y.is_nan() && n.z.is_nan());
        let n = Vec3::new(0.0, 0.0, f32::NAN).normalized();
        assert!(n.z.is_nan());
        assert_ne!(n, Vec3::X);
    }

    /// The squared length as 0x004EDE50 takes it: y² + x², then z², rounded once to a float (0x004EDE77).
    fn exe_squared(v: Vec3) -> f32 {
        let [x, y, z] = v.to_array().map(f64::from);
        ((y * y + x * x) + z * z) as f32
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-6
    }

    /// 0x004EDE50: a squared length at or under the float 1e-6 (0x00AF264C) is exactly (1, 0, 0), the zero vector too.
    #[test]
    fn normalized_or_x_axis_0x004ede50_is_x_at_or_under_the_minimum() {
        assert_eq!(Vec3::ZERO.normalized_or_x_axis(), Vec3::X);
        let v = Vec3::new(0.0, 5e-4, -5e-4);
        assert!(exe_squared(v) <= NORMALIZE_MIN_LENGTH_SQUARED);
        assert_eq!(v.normalized_or_x_axis(), Vec3::X);
        assert_eq!(
            Vec3::new(-1e-4, 0.0, 0.0).normalized_or_x_axis(),
            Vec3::X,
            "not the vector's own sign"
        );
    }

    /// 0x004EDE8E: a squared length equal to the minimum has C3 alone set, odd parity, so the `JP` is not taken: X.
    #[test]
    fn normalized_or_x_axis_0x004ede50_is_x_exactly_at_the_minimum() {
        let s = NORMALIZE_MIN_LENGTH_SQUARED.sqrt();
        let near_s = |i: i32| f32::from_bits((s.to_bits() as i32 + i) as u32);
        let at = (-8..=8)
            .flat_map(|i| [0.0f32, 1e-7, 1.5e-7, 2e-7, 2.5e-7, 3e-7].map(move |z| Vec3::new(0.0, near_s(i), z)))
            .find(|v| exe_squared(*v) == NORMALIZE_MIN_LENGTH_SQUARED)
            .expect("a vector squaring to the minimum exactly");
        assert_eq!(at.normalized_or_x_axis(), Vec3::X);
        let above = Vec3::new(0.0, near_s(9), 0.0);
        assert!(exe_squared(above) > NORMALIZE_MIN_LENGTH_SQUARED);
        assert!(near(above.normalized_or_x_axis(), Vec3::Y));
    }

    /// 0x004EDF13-0x004EDF32: above the minimum each component is scaled by one factor, 1 / length; the direction is kept.
    #[test]
    fn normalized_or_x_axis_0x004ede50_scales_to_unit_above_the_minimum() {
        assert!(near(
            Vec3::new(0.0, 3.0, 4.0).normalized_or_x_axis(),
            Vec3::new(0.0, 0.6, 0.8)
        ));
        assert!(near(Vec3::new(0.0, 0.0, 0.002).normalized_or_x_axis(), Vec3::Z));
        assert!(near(Vec3::new(-7.0, 0.0, 0.0).normalized_or_x_axis(), -Vec3::X));
        let u = Vec3::new(1.5, -2.0, 0.25).normalized_or_x_axis();
        assert!((u.length() - 1.0).abs() < 1e-6);
        assert!(u.x > 0.0 && u.y < 0.0 && u.z > 0.0);
        assert!((u.x / u.y - 1.5 / -2.0).abs() < 1e-6);
    }

    /// 0x004EDE85-0x004EDE8E: a NaN makes the compare unordered (C0 and C3, even parity), so the `JP` is taken and the
    /// vector is scaled, a NaN, not X.
    #[test]
    fn normalized_or_x_axis_0x004ede50_scales_a_nan() {
        let n = Vec3::new(f32::NAN, 1.0, 0.0).normalized_or_x_axis();
        assert!(n.x.is_nan() && n.y.is_nan());
        let n = Vec3::new(0.0, 0.0, f32::NAN).normalized_or_x_axis();
        assert!(n.z.is_nan());
        assert_ne!(n, Vec3::X);
    }

    /// 0x004EDE50 tests the squared length: a vector just over 0.001 long is made unit; one 0.0005 long is X.
    #[test]
    fn normalized_or_x_axis_0x004ede50_tests_the_float_squared_length() {
        assert!(near(Vec3::new(0.0, 0.0011, 0.0).normalized_or_x_axis(), Vec3::Y));
        assert!(near(
            Vec3::new(0.0, 0.0008, 0.0008).normalized_or_x_axis(),
            Vec3::new(0.0, 0.5f32.sqrt(), 0.5f32.sqrt())
        ));
        assert_eq!(Vec3::new(0.0, 0.0, 0.0005).normalized_or_x_axis(), Vec3::X);
    }

    /// 0x0057BEC0: no guard, so the zero vector is NaN, where 0x00451A30 gives (1, 0, 0).
    #[test]
    fn the_unguarded_normalize_makes_zero_a_nan() {
        assert!(Vec3::ZERO.normalized_unguarded().x.is_nan());
        let unit = Vec3::new(0.0, 3.0, 4.0).normalized_unguarded();
        assert!((unit.length() - 1.0).abs() < 1e-6);
    }

    /// 0x004EAE30: x is the sine of the negated bearing, y its cosine: 0 is +y, 90 is -x, 180 is -y, 270 is +x.
    #[test]
    fn from_angle_is_minus_sine_and_cosine_of_the_bearing() {
        assert_eq!(Vec3::from_angle(0.0), Vec3::Y);
        let near = |v: Vec3, x: f32, y: f32| (v.x - x).abs() < 1e-5 && (v.y - y).abs() < 1e-5;
        // The exe's factor is a little under pi / 180, so a quarter turn's cosine is about 1e-6, not 0.
        assert!(near(Vec3::from_angle(90.0), -1.0, 0.0));
        assert!(near(Vec3::from_angle(180.0), 0.0, -1.0));
        assert!(near(Vec3::from_angle(270.0), 1.0, 0.0));
        let a = 30.0f32.to_radians();
        assert!(near(Vec3::from_angle(30.0), -a.sin(), a.cos()));
    }

    /// 0x004EAE76: z is always exactly 0.
    #[test]
    fn from_angle_lies_on_the_ground() {
        for degrees in [-720.0f32, -90.0, 0.0, 45.0, 123.4, 359.0, 10000.0] {
            assert_eq!(Vec3::from_angle(degrees).z, 0.0);
        }
    }

    /// 0x004EAE40/0x004EAE4F: the radians are -degrees times the double at 0x00AF14C0, rounded to a float, before
    /// the sine and cosine are taken; each is then rounded to a float.
    #[test]
    fn from_angle_rounds_the_exes_radians_to_a_float_first() {
        for degrees in [0.0f32, 1.0, 90.0, 137.5, -63.25, 300.0] {
            let radians = (f64::from(-degrees) * RADIANS_PER_DEGREE) as f32;
            let v = Vec3::from_angle(degrees);
            assert_eq!(v.x, f64::from(radians).sin() as f32);
            assert_eq!(v.y, f64::from(radians).cos() as f32);
        }
        // Not pi / 180: a quarter turn's cosine is the exe factor's shortfall, not the exact 0's rounding.
        let exact = (f64::from(-90.0f32) * std::f64::consts::PI / 180.0) as f32;
        assert_ne!(Vec3::from_angle(90.0).y, f64::from(exact).cos() as f32);
    }

    /// 0x004EAE30 makes a unit vector on the ground, and 0x004EE570 of it gives the bearing back.
    #[test]
    fn from_angle_is_unit_and_to_angles_inverse() {
        for degrees in [-170.0f32, -45.0, 10.0, 135.0] {
            let v = Vec3::from_angle(degrees);
            assert!((v.x * v.x + v.y * v.y - 1.0).abs() < 1e-6);
            assert!((v.to_angle() - degrees).abs() < 1e-3);
        }
    }

    /// 0x004EE570: the bearing is atan2(-x, y) in degrees: +y is 0, -x is 90, +x is -90, -y is a half turn. The negation
    /// (FCHS 0x004EE576) makes an x of +0 a -0, so (0, -1) is minus the half turn and (-0, -1) the half turn: pi as a
    /// float times the double at 0x00AF0E50, a little over 180 since that double is over 180 / pi.
    #[test]
    fn to_angle_is_the_bearing_atan2_of_minus_x_over_y() {
        assert_eq!(Vec3::Y.to_angle(), 0.0);
        assert!((Vec3::new(-1.0, 0.0, 0.0).to_angle() - 90.0).abs() < 1e-3);
        assert!((Vec3::X.to_angle() + 90.0).abs() < 1e-3);
        let half_turn = (f64::from(std::f32::consts::PI) * DEGREES_PER_RADIAN) as f32;
        assert!(half_turn > 180.0);
        assert_eq!(Vec3::new(0.0, -1.0, 0.0).to_angle(), -half_turn);
        assert_eq!(Vec3::new(-0.0, -1.0, 0.0).to_angle(), half_turn);
        assert!((Vec3::new(-1.0, 1.0, 0.0).to_angle() - 45.0).abs() < 1e-4);
    }

    /// 0x004EE580-0x004EE596: atan2's range in degrees, no wrapping after it, so the result stays in -180..180.
    #[test]
    fn to_angle_stays_within_a_half_turn_either_way() {
        for i in 0..72 {
            let a = (i as f32 * 5.0).to_radians();
            let bearing = Vec3::new(a.cos(), a.sin(), 0.0).to_angle();
            assert!((-180.001..=180.001).contains(&bearing), "{bearing}");
        }
        // Just past -y on the +x side is near -180, not 180.
        assert!(Vec3::new(0.01, -1.0, 0.0).to_angle() < -179.0);
        assert!(Vec3::new(-0.01, -1.0, 0.0).to_angle() > 179.0);
    }

    /// 0x004EE574/0x004EE578: only x and y are read, so z and the length do not change the bearing.
    #[test]
    fn to_angle_ignores_z_and_length() {
        let v = Vec3::new(-1.0, 2.0, 0.0);
        assert_eq!(Vec3::new(-1.0, 2.0, 7.0).to_angle(), v.to_angle());
        assert_eq!(Vec3::new(-1.0, 2.0, -3.0).to_angle(), v.to_angle());
        assert_eq!(Vec3::new(-4.0, 8.0, 0.0).to_angle(), v.to_angle());
    }

    /// 0x004EE580/0x004EE58E: the radians rounded to a float, times the double at 0x00AF0E50, rounded again.
    #[test]
    fn to_angle_rounds_the_radians_then_scales_by_the_exes_factor() {
        for (x, y) in [(-1.0f32, 0.0f32), (0.3, 0.7), (-2.0, -5.0), (4.0, 1.0)] {
            let radians = f64::from(-x).atan2(f64::from(y)) as f32;
            assert_eq!(
                Vec3::new(x, y, 0.0).to_angle(),
                (f64::from(radians) * DEGREES_PER_RADIAN) as f32
            );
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

    /// `Vector3::Scale3` (0x008D8B00): each of x, y and z times the scalar, the exact product rounded once to a float
    /// (`FSTP float` at 0x008D8B14, 0x008D8B1B and 0x008D8B21).
    #[test]
    fn scale3_0x008d8b00_scales_each_component_rounded_once_to_a_float() {
        assert_eq!(Vec3::new(1.0, -2.0, 3.0) * 2.5, Vec3::new(2.5, -5.0, 7.5));
        let (v, s) = (Vec3::new(1.1, 2.2, -3.3), 0.7_f32);
        let once = |c: f32| (f64::from(c) * f64::from(s)) as f32;
        assert_eq!(v * s, Vec3::new(once(v.x), once(v.y), once(v.z)));
        assert_eq!(Vec3::new(1.0, 2.0, 3.0) * 0.0, Vec3::ZERO);
    }

    /// 0x008D8B00 with `out` the same vector as `v`: each part is read (0x008D8B04, 0x008D8B16, 0x008D8B1E) before its
    /// own store, so scaling in place gives what scaling into a fresh vector does.
    #[test]
    fn scale3_0x008d8b00_in_place_matches_a_fresh_vector() {
        let v = Vec3::new(1.1, 2.2, -3.3);
        let mut in_place = v;
        in_place *= 0.7;
        assert_eq!(in_place, v * 0.7);
        assert_eq!(in_place.to_array(), [1.1_f32 * 0.7, 2.2_f32 * 0.7, -3.3_f32 * 0.7]);
    }
}

/// The operations over plain arrays, as the tests below were written before the types: each is the type's method.
#[cfg(test)]
mod array_forms {
    use crate::math::{Vec2, Vec3};

    pub(super) fn signed_angle_between_radians(a: [f32; 3], b: [f32; 3]) -> f32 {
        Vec3::from_array(a).signed_angle_between_radians(Vec3::from_array(b))
    }

    pub(super) fn angle_between_radians(a: [f32; 3], b: [f32; 3]) -> f32 {
        Vec3::from_array(a).angle_between_radians(Vec3::from_array(b))
    }

    pub(super) fn angle_between(a: [f32; 3], b: [f32; 3]) -> f32 {
        Vec3::from_array(a).angle_between(Vec3::from_array(b))
    }

    pub(super) fn signed_angle_between(a: [f32; 3], b: [f32; 3]) -> f32 {
        Vec3::from_array(a).signed_angle_between(Vec3::from_array(b))
    }

    pub(super) fn squared_length(v: [f32; 3]) -> f32 {
        Vec3::from_array(v).length_squared()
    }

    pub(super) fn normalized(v: [f32; 3]) -> [f32; 3] {
        Vec3::from_array(v).normalized().to_array()
    }

    pub(super) fn divide_scalar(v: [f32; 3], s: f32) -> [f32; 3] {
        Vec3::from_array(v).divide_scalar(s).to_array()
    }

    pub(super) fn rotate_about_axis(v: [f32; 3], axis: [f32; 3], angle: f32) -> [f32; 3] {
        Vec3::from_array(v)
            .rotate_about_axis(Vec3::from_array(axis), angle)
            .to_array()
    }

    pub(super) fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
        Vec3::from_array(a).dot(Vec3::from_array(b))
    }

    pub(super) fn within_radius_2d(a: [f32; 2], ra: f32, b: [f32; 2], rb: f32) -> bool {
        Vec2::from_array(a).within_radius(ra, Vec2::from_array(b), rb)
    }

    pub(super) fn project_onto(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        Vec3::from_array(a).project_onto(Vec3::from_array(b)).to_array()
    }

    pub(super) fn elevation(v: [f32; 3]) -> f32 {
        Vec3::from_array(v).elevation()
    }
}

#[cfg(test)]
mod angle_between_tests {
    use super::array_forms::*;
    use super::{DEGREES_PER_RADIAN, NO_DIRECTION_SQUARED};

    /// 0x004D4D10: the radians of 0x004D4CC0 times the double at 0x00AF0E50 (FMUL 0x004D4D20), rounded to a float (FSTP
    /// 0x004D4D26), so a quarter turn is not exactly 90.
    #[test]
    fn signed_angle_between_is_the_radians_times_the_exe_constant() {
        let b = [0.6, 0.8, 0.0];
        for (a, b) in [(X, Y), (X, b), (Y, X), (X, [0.6, -0.8, 0.0])] {
            let radians = signed_angle_between_radians(a, b);
            assert_eq!(
                signed_angle_between(a, b),
                (f64::from(radians) * DEGREES_PER_RADIAN) as f32,
                "{a:?} {b:?}"
            );
        }
        let quarter = std::f64::consts::FRAC_PI_2 as f32;
        assert_eq!(
            signed_angle_between(X, Y),
            (f64::from(quarter) * DEGREES_PER_RADIAN) as f32
        );
        assert_ne!(signed_angle_between(X, Y), 90.0);
    }

    /// 0x004D4D10 keeps the radians' sign: counterclockwise from a to b positive, clockwise negative.
    #[test]
    fn signed_angle_between_is_positive_counterclockwise_negative_clockwise() {
        let quarter = (f64::from(std::f64::consts::FRAC_PI_2 as f32) * DEGREES_PER_RADIAN) as f32;
        assert_eq!(signed_angle_between(X, Y), quarter);
        assert_eq!(signed_angle_between(Y, X), -quarter);
    }

    /// 0x004D4D10 of the same vector is 0, and of the opposite one pi times the constant, positive in either order (a zero
    /// cross is not negated at 0x004D4CF5).
    #[test]
    fn signed_angle_between_ahead_is_zero_and_behind_is_positive() {
        let half = (f64::from(std::f32::consts::PI) * DEGREES_PER_RADIAN) as f32;
        let west = [-1.0, 0.0, 0.0];
        assert_eq!(signed_angle_between(X, X), 0.0);
        assert_eq!(signed_angle_between(X, west), half);
        assert_eq!(signed_angle_between(west, X), half);
    }

    const X: [f32; 3] = [1.0, 0.0, 0.0];
    const Y: [f32; 3] = [0.0, 1.0, 0.0];

    /// 0x004D4CC0's size is AngleBetweenUnit's (0x004D4B80): acos of the 3D dot, rounded to a float.
    #[test]
    fn the_signed_angles_size_is_the_acos_of_the_dot() {
        let b = [0.6, 0.8, 0.0];
        assert_eq!(signed_angle_between_radians(X, b), f64::from(0.6_f32).acos() as f32);
        assert_eq!(signed_angle_between_radians(X, Y), std::f64::consts::FRAC_PI_2 as f32);
    }

    /// AngleBetweenUnit's ends (0x004D4BB0): a dot of magnitude 1 or more is 0 or pi exactly, never a NaN, and pi comes
    /// back positive (the cross of two opposite ground vectors is 0).
    #[test]
    fn a_dot_past_one_is_zero_or_pi_exactly() {
        let long = [1.001, 0.0, 0.0];
        assert_eq!(signed_angle_between_radians(long, long), 0.0);
        assert_eq!(
            signed_angle_between_radians(long, [-1.001, 0.0, 0.0]),
            std::f32::consts::PI
        );
    }

    /// The angle is negated exactly when the xy cross b.y*a.x - a.y*b.x is below 0 (FCHS 0x004D4CF7): counterclockwise
    /// from a to b is positive, clockwise negative.
    #[test]
    fn the_signed_angle_is_negative_clockwise() {
        let quarter = std::f64::consts::FRAC_PI_2 as f32;
        assert_eq!(signed_angle_between_radians(X, Y), quarter);
        assert_eq!(signed_angle_between_radians(Y, X), -quarter);
        assert_eq!(
            signed_angle_between_radians(X, [0.6, -0.8, 0.0]),
            -(f64::from(0.6_f32).acos() as f32)
        );
        assert_eq!(
            signed_angle_between_radians(Y, [-0.6, 0.8, 0.0]),
            f64::from(0.8_f32).acos() as f32
        );
    }

    /// A cross of exactly 0 is not negated (0x004D4CF5 jumps over FCHS on equal): the same vector is 0 and the opposite one
    /// +pi, in either order.
    #[test]
    fn a_zero_cross_leaves_the_angle_positive() {
        let pi = std::f32::consts::PI;
        let west = [-1.0, 0.0, 0.0];
        assert_eq!(signed_angle_between_radians(X, X), 0.0);
        assert_eq!(signed_angle_between_radians(X, west), pi);
        assert_eq!(signed_angle_between_radians(west, X), pi);
        assert_eq!(signed_angle_between_radians(Y, [0.0, -1.0, 0.0]), pi);
    }

    /// Only x and y decide the sign; z enters the size alone, through the 3D dot.
    #[test]
    fn z_changes_the_size_but_not_the_sign() {
        // Straight up from east: cross 0, dot 0.
        assert_eq!(
            signed_angle_between_radians(X, [0.0, 0.0, 1.0]),
            std::f64::consts::FRAC_PI_2 as f32
        );
        // Tilted east: cross 0, so positive whatever the z's sign.
        assert_eq!(
            signed_angle_between_radians(X, [0.6, 0.0, 0.8]),
            f64::from(0.6_f32).acos() as f32
        );
        assert_eq!(
            signed_angle_between_radians(X, [0.6, 0.0, -0.8]),
            f64::from(0.6_f32).acos() as f32
        );
        // Tilted to the right of east, its z up or down: the dot 0.6, the cross -0.48, negative.
        let up = [0.6, -0.48, 0.64];
        let down = [0.6, -0.48, -0.64];
        let size = f64::from(0.6_f32).acos() as f32;
        assert_eq!(signed_angle_between_radians(X, up), -size);
        assert_eq!(signed_angle_between_radians(X, down), -size);
    }

    /// Swapping the vectors keeps the size (the dot is symmetric) and flips the sign of a nonzero cross.
    #[test]
    fn swapping_the_vectors_flips_the_sign() {
        let pairs = [
            (X, Y),
            ([0.6, 0.8, 0.0], [-0.8, 0.6, 0.0]),
            ([0.0, 0.6, 0.8], [0.8, 0.0, 0.6]),
        ];
        for (a, b) in pairs {
            let ab = signed_angle_between_radians(a, b);
            let ba = signed_angle_between_radians(b, a);
            assert_ne!(ab, 0.0);
            assert_eq!(ab, -ba, "{a:?} {b:?}");
        }
    }

    /// 0x004D4C20 reads x and y alone: z is replaced by 0 (FLDZ 0x004D4C40), so any z, a NaN too, gives the ground angle.
    #[test]
    fn angle_between_radians_ignores_z() {
        let flat = angle_between_radians([0.6, 0.8, 0.0], X);
        assert_eq!(angle_between_radians([0.6, 0.8, 5.0], [1.0, 0.0, -3.0]), flat);
        assert_eq!(angle_between_radians([0.6, 0.8, f32::NAN], [1.0, 0.0, f32::NAN]), flat);
        assert_eq!(
            angle_between_radians([0.0, 0.0, 1.0], X),
            0.0,
            "straight up is no direction on the ground"
        );
        assert_eq!(
            angle_between_radians([0.0, 1.0, 1.0], X),
            std::f64::consts::FRAC_PI_2 as f32,
            "not the 3-D 45 degrees"
        );
    }

    /// A vector whose squared ground length is at or under 1e-6 (Normalized 0x00451A30) counts as +x: the angle from it is
    /// the other vector's angle from +x, whatever way it pointed.
    #[test]
    fn angle_between_radians_takes_a_too_short_vector_as_plus_x() {
        let quarter = std::f64::consts::FRAC_PI_2 as f32;
        assert_eq!(angle_between_radians([0.0, 0.0, 0.0], Y), quarter);
        assert_eq!(angle_between_radians(Y, [0.0, 0.0, 0.0]), quarter);
        // Pointing down -y, but too short: +x, a quarter turn from +y, not pi.
        let tiny = (NO_DIRECTION_SQUARED * 0.25).sqrt();
        assert_eq!(angle_between_radians([0.0, -tiny, 0.0], Y), quarter);
        assert_eq!(angle_between_radians([-tiny, 0.0, 0.0], X), 0.0);
        // Long enough: its own direction.
        assert_eq!(angle_between_radians([0.0, -0.5, 0.0], Y), std::f32::consts::PI);
    }

    /// The lengths do not count, only the directions: the angle is AngleBetweenUnit (0x004D4B80) of the two unit vectors.
    #[test]
    fn angle_between_radians_does_not_depend_on_length() {
        let base = angle_between_radians([3.0, 4.0, 0.0], [4.0, 0.0, 0.0]);
        assert_eq!(angle_between_radians([6.0, 8.0, 0.0], [1.0, 0.0, 0.0]), base);
        assert_eq!(angle_between_radians([0.75, 1.0, 0.0], [0.5, 0.0, 0.0]), base);
        assert!((f64::from(base) - 0.6f64.acos()).abs() < 1e-6, "{base}");
    }

    /// The angle is unsigned, in [0, pi], and the same either way round and either side (no cross sign, unlike 0x004D4CC0).
    #[test]
    fn angle_between_radians_is_unsigned_and_symmetric() {
        let left = [0.6, 0.8, 0.0];
        let right = [0.6, -0.8, 0.0];
        let a = angle_between_radians(X, left);
        assert!(a > 0.0 && a < std::f32::consts::PI);
        assert_eq!(angle_between_radians(left, X), a);
        assert_eq!(angle_between_radians(X, right), a);
        assert_eq!(angle_between_radians(right, X), a);
        let wide = angle_between_radians([-3.0, 1.0, 0.0], [2.0, -5.0, 0.0]);
        assert_eq!(angle_between_radians([2.0, -5.0, 0.0], [-3.0, 1.0, 0.0]), wide);
        assert!((0.0..=std::f32::consts::PI).contains(&wide));
    }

    /// Parallel vectors give exactly 0 and opposite ones exactly pi (AngleBetweenUnit's compare at 0x004D4BB0), never a NaN.
    #[test]
    fn angle_between_radians_is_exactly_zero_or_pi_at_the_ends() {
        let pi = std::f32::consts::PI;
        assert_eq!(angle_between_radians(X, [5.0, 0.0, 0.0]), 0.0);
        assert_eq!(angle_between_radians(X, [-2.0, 0.0, 0.0]), pi);
        assert_eq!(angle_between_radians([0.0, 3.0, 0.0], Y), 0.0);
        assert_eq!(angle_between_radians(Y, [0.0, -3.0, 0.0]), pi);
        assert_eq!(angle_between_radians([0.0, 0.0, 0.0], [-1.0, 0.0, 0.0]), pi);
    }

    /// `Vector3::AngleBetween` (0x004D4C90) is these radians times the double at 0x00AF0E50, rounded to a float.
    #[test]
    fn angle_between_is_the_radians_in_degrees() {
        for (a, b) in [
            (X, Y),
            ([3.0, 4.0, 2.0], [-1.0, 0.5, 0.0]),
            ([0.0; 3], [0.0, -1.0, 0.0]),
        ] {
            let radians = angle_between_radians(a, b);
            assert_eq!(angle_between(a, b), (f64::from(radians) * DEGREES_PER_RADIAN) as f32);
        }
    }
}

#[cfg(test)]
mod exe_vector_tests {
    use super::array_forms::*;
    use crate::math::angle::*;

    /// 0x0053DFA0: the right-handed turn c v + (1 - c)(a.v) a + s (a x v) about the axis as given; the cosine and 1 - c are
    /// rounded to floats, so a float quarter turn (cosine -4.4e-8, 1 - c rounding to 1) lands exactly on the axis.
    #[test]
    fn rotate_about_axis_is_the_right_handed_rodrigues_turn() {
        let quarter = std::f32::consts::FRAC_PI_2;
        assert_eq!(
            rotate_about_axis([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], quarter),
            [0.0, 0.0, 1.0],
            "+y to +z about +x"
        );
        assert_eq!(
            rotate_about_axis([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], quarter),
            [0.0, 1.0, 0.0],
            "+x to +y about +z"
        );
        assert_eq!(
            rotate_about_axis([0.3, -0.2, 0.9], [0.6, 0.0, 0.8], 0.0),
            [0.3, -0.2, 0.9],
            "no turn"
        );
        assert_eq!(
            rotate_about_axis([1.0, 0.0, 0.0], [0.0, 0.0, 2.0], quarter),
            [0.0, 2.0, 0.0],
            "the axis is not normalised"
        );
        let (v, a, angle) = ([0.3f32, -0.2, 0.9], [0.6f32, 0.0, 0.8], 0.7f32);
        let (s, c) = (f64::from(angle).sin(), f64::from(angle).cos());
        let [vx, vy, vz] = v.map(f64::from);
        let [ax, ay, az] = a.map(f64::from);
        let dot = ax * vx + ay * vy + az * vz;
        let x = [ay * vz - az * vy, az * vx - ax * vz, ax * vy - ay * vx];
        let got = rotate_about_axis(v, a, angle);
        for i in 0..3 {
            let want = c * [vx, vy, vz][i] + (1.0 - c) * dot * [ax, ay, az][i] + s * x[i];
            assert!((f64::from(got[i]) - want).abs() < 1e-6, "{got:?} {want}");
        }
    }

    /// 0x004D47E0: the vector times the float reciprocal of the scalar, which is not each component divided.
    #[test]
    fn divide_scalar_multiplies_by_the_float_reciprocal() {
        let k = 1.0 / 3.0_f32;
        assert_eq!(divide_scalar([10.0, -7.0, 0.1], 3.0), [10.0 * k, -7.0 * k, 0.1 * k]);
        assert_ne!(divide_scalar([10.0, 0.0, 0.0], 3.0)[0], 10.0 / 3.0_f32);
        assert_eq!(divide_scalar([2.0, 4.0, 8.0], 0.5), [4.0, 8.0, 16.0]);
    }

    /// 0x004EE200: 90 degrees is 90 * 0.01745328 radians, not pi / 2.
    #[test]
    fn degrees_turn_to_radians_by_the_exes_factor() {
        assert_eq!(degrees_to_radians(90.0), (90.0_f64 * RADIANS_PER_DEGREE) as f32);
        assert_ne!(degrees_to_radians(90.0), 90.0_f32.to_radians());
        assert_eq!(degrees_to_radians(0.0), 0.0);
    }

    /// 0x004EB340: circles whose centres are closer than the radii's sum meet (C0 alone: the `JP` at 0x004EB392 is not
    /// taken).
    #[test]
    fn circles_closer_than_their_radii_meet() {
        assert!(within_radius_2d([0.0, 0.0], 1.0, [3.0, 0.0], 2.5));
        assert!(within_radius_2d([1.0, -2.0], 0.5, [1.5, -1.0], 1.0));
    }

    /// 0x004EB340: touching counts, the squared ground distance equal to the radii's sum squared (C3 alone at `TEST AH,
    /// 0x41`, 0x004EB38F: the `JP` at 0x004EB392 is not taken).
    #[test]
    fn circles_meet_when_touching() {
        assert!(within_radius_2d([0.0, 0.0], 0.5, [3.0, 0.0], 2.5));
        assert!(
            within_radius_2d([1.0, 1.0], 2.0, [4.0, 5.0], 3.0),
            "5 apart, radii summing to 5"
        );
        assert!(
            within_radius_2d([2.0, -3.0], 0.0, [2.0, -3.0], 0.0),
            "one point, no radii"
        );
    }

    /// 0x004EB340: circles further apart than the radii's sum do not meet.
    #[test]
    fn circles_further_apart_than_their_radii_do_not_meet() {
        assert!(!within_radius_2d([0.0, 0.0], 0.4, [3.0, 0.0], 2.5));
        assert!(!within_radius_2d([1.0, 1.0], 2.0, [4.0, 5.0], 2.9));
    }

    /// 0x004EB340: the answer is the same with the circles swapped, each difference squared (0x004EB36D, 0x004EB371) and
    /// the radii added (0x004EB368).
    #[test]
    fn swapping_the_circles_changes_nothing() {
        let (a, ra, b, rb) = ([1.25, -7.5], 3.0, [-4.0, 12.125], 17.0);
        assert_eq!(within_radius_2d(a, ra, b, rb), within_radius_2d(b, rb, a, ra));
        assert_eq!(within_radius_2d(a, ra, b, 18.0), within_radius_2d(b, 18.0, a, ra));
        assert!(!within_radius_2d(a, ra, b, rb) && within_radius_2d(a, ra, b, 18.0));
    }

    /// 0x004EB355: the difference of the centres is rounded to a float (`SUBPS`) before it is squared. 1e8 less -3.5 is
    /// 100000003.5, rounded to 1e8, so radii 1e8 and 2 meet although the exact distance is beyond their sum.
    #[test]
    fn the_difference_is_rounded_to_a_float_first() {
        assert!(within_radius_2d([1e8, 0.0], 1e8, [-3.5, 0.0], 2.0));
    }

    /// 0x004EB368: the radii are added, and only their sum counts, not how it is split between the circles.
    #[test]
    fn only_the_sum_of_the_radii_counts() {
        for (ra, rb) in [(1.0, 4.0), (2.5, 2.5), (5.0, 0.0), (0.0, 5.0)] {
            assert!(within_radius_2d([0.0, 0.0], ra, [3.0, 4.0], rb), "{ra} + {rb}");
            assert!(!within_radius_2d([0.0, 0.0], ra, [3.0, 4.5], rb), "{ra} + {rb}");
        }
    }

    /// 0x004EB392: an unordered compare (C3, C2, C0 set) takes the `JP` to 0: a NaN anywhere does not meet.
    #[test]
    fn a_nan_does_not_meet() {
        let nan = f32::NAN;
        assert!(!within_radius_2d([nan, 0.0], 1.0, [0.0, 0.0], 1.0));
        assert!(!within_radius_2d([0.0, 0.0], 1.0, [0.0, nan], 1.0));
        assert!(!within_radius_2d([0.0, 0.0], nan, [0.0, 0.0], 1.0));
        assert!(!within_radius_2d([0.0, 0.0], 1.0, [0.0, 0.0], nan));
    }

    /// 0x004EB389: the radii's sum is squared, so its sign does not count: radii -1 and -1 reach 2.
    #[test]
    fn negative_radii_reach_as_far_as_positive_ones() {
        assert!(within_radius_2d([0.0, 0.0], -1.0, [2.0, 0.0], -1.0));
        assert!(!within_radius_2d([0.0, 0.0], -1.0, [2.5, 0.0], -1.0));
    }

    /// `Vector3::ProjectOnto` (0x0076EA20): b scaled by a.b / b.b, each component k times b's (0x0076EA6E..0x0076EA87).
    #[test]
    fn project_onto_scales_b_by_the_dot_over_its_squared_length() {
        assert_eq!(project_onto([2.0, 3.0, 7.0], [1.0, 1.0, 0.0]), [2.5, 2.5, 0.0]);
        assert_eq!(project_onto([1.0, 0.0, 0.0], [2.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
    }

    /// 0x0076EA20: the projection on b and on any multiple of it, of either sign, is the same vector.
    #[test]
    fn project_onto_does_not_depend_on_bs_length() {
        let a = [2.0, 3.0, 7.0];
        assert_eq!(project_onto(a, [4.0, 4.0, 0.0]), [2.5, 2.5, 0.0]);
        assert_eq!(project_onto(a, [-2.0, -2.0, 0.0]), [2.5, 2.5, 0.0]);
    }

    /// 0x0076EA20: a perpendicular to b projects to the zero vector.
    #[test]
    fn project_onto_of_a_perpendicular_is_zero() {
        assert_eq!(project_onto([1.0, -1.0, 5.0], [1.0, 1.0, 0.0]), [0.0; 3]);
    }

    /// 0x0076EA20: a pointing away from b gives a negative factor, the result along -b.
    #[test]
    fn project_onto_keeps_the_sign_of_the_dot() {
        assert_eq!(project_onto([-3.0, -3.0, 0.0], [1.0, 1.0, 0.0]), [-3.0, -3.0, 0.0]);
    }

    /// 0x0076EA20: z is in the dot (0x0076EA3C..0x0076EA43) and in b.b (0x0076EA5C): a's z moves the result along a b with a z.
    #[test]
    fn project_onto_counts_the_z_in_both_sums() {
        assert_eq!(project_onto([0.0, 2.0, 4.0], [0.0, 1.0, 1.0]), [0.0, 3.0, 3.0]);
        assert_eq!(project_onto([0.0, 2.0, 0.0], [0.0, 1.0, 1.0]), [0.0, 1.0, 1.0]);
    }

    /// 0x0076EA20: no guard on b: a zero b is 0/0 at the FDIV (0x0076EA66), every component NaN.
    #[test]
    fn project_onto_a_zero_vector_is_nan() {
        assert!(project_onto([1.0, 2.0, 3.0], [0.0; 3]).iter().all(|c| c.is_nan()));
    }

    /// `Vector3::RotateAboutAxis` 0x0053DFA0: about a unit axis the vector turns by the angle, right-handed, its length
    /// kept.
    #[test]
    fn rotate_about_axis_turns_right_handed_about_a_unit_axis() {
        let quarter = std::f32::consts::FRAC_PI_2;
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6);
        assert!(near(
            rotate_about_axis([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], quarter),
            [0.0, 1.0, 0.0]
        ));
        assert!(near(
            rotate_about_axis([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], quarter),
            [0.0, 0.0, 1.0]
        ));
        assert!(near(
            rotate_about_axis([0.0, 0.0, 1.0], [0.0, 1.0, 0.0], quarter),
            [1.0, 0.0, 0.0]
        ));
        let v = [1.0, 2.0, 3.0];
        let axis = normalized([1.0, 1.0, 0.0]);
        let turned = rotate_about_axis(v, axis, 0.7);
        assert!((squared_length(turned) - squared_length(v)).abs() < 1e-4);
        // The axis's own part is kept.
        assert!((dot3(turned, axis) - dot3(v, axis)).abs() < 1e-5);
    }

    /// `Vector3::RotateAboutAxis` 0x0053DFA0: the axis as given; a zero axis leaves the diagonal `1 - (1 - cos)`, the
    /// vector scaled by the cosine.
    #[test]
    fn rotate_about_a_zero_axis_scales_by_the_cosine() {
        let angle = 1.0_f32;
        let t = (1.0 - f64::from(angle.cos())) as f32;
        let scale = (1.0 - f64::from(t)) as f32;
        let turned = rotate_about_axis([1.0, 2.0, 3.0], [0.0; 3], angle);
        for (got, v) in turned.iter().zip([1.0_f32, 2.0, 3.0]) {
            assert!((got - v * scale).abs() < 1e-6, "{turned:?}");
        }
    }
}

#[cfg(test)]
// The game's maths contracts, through core's public API. Each test is named for the exe function whose behaviour it holds.
mod maths_tests {
    use super::array_forms::*;
    use crate::math::Quat;
    use crate::math::Vec3;
    use crate::math::angle::{DEGREES_PER_RADIAN, RADIANS_PER_DEGREE, degrees_to_radians};

    /// Vector3::Elevation 0x004EE5A0: atan2(z, h) rounded to a float (0x004EE5F5), h the float square root (0x004EE5E5) of
    /// the float sum of x*x and y*y, times the double at 0x00AF0E50 and rounded (0x004EE603): (1, 0, 1) is not exactly 45.
    #[test]
    fn elevation_is_the_float_atan2_times_the_exe_constant() {
        let eighth = (f64::from(std::f64::consts::FRAC_PI_4 as f32) * DEGREES_PER_RADIAN) as f32;
        assert_eq!(elevation([1.0, 0.0, 1.0]), eighth);
        assert_ne!(elevation([1.0, 0.0, 1.0]), 45.0);
        let h = (1.0_f32 * 1.0 + 1.0 * 1.0).sqrt();
        let radians = 1.0_f64.atan2(f64::from(h)) as f32;
        assert_eq!(
            elevation([1.0, 1.0, 1.0]),
            (f64::from(radians) * DEGREES_PER_RADIAN) as f32
        );
    }

    /// Vector3::Elevation 0x004EE5A0: signed by z, above positive, below negative alike, on the ground 0.
    #[test]
    fn elevation_is_signed_by_z() {
        let rising = elevation([3.0, 4.0, 2.0]);
        assert!(rising > 0.0);
        assert_eq!(elevation([3.0, 4.0, -2.0]), -rising);
        assert_eq!(elevation([3.0, 4.0, 0.0]), 0.0);
        assert_eq!(elevation([1.0, 0.0, 0.0]), 0.0);
    }

    /// Vector3::Elevation 0x004EE5A0: straight up is atan2(z, 0) = pi/2 by the constant, straight down its negative.
    #[test]
    fn elevation_straight_up_and_down_is_a_quarter_turn() {
        let up = (f64::from(std::f64::consts::FRAC_PI_2 as f32) * DEGREES_PER_RADIAN) as f32;
        assert_eq!(elevation([0.0, 0.0, 1.0]), up);
        assert_eq!(elevation([0.0, 0.0, 5.0]), up);
        assert_eq!(elevation([0.0, 0.0, -5.0]), -up);
    }

    /// Vector3::Elevation 0x004EE5A0: the direction alone counts: a longer vector, or the same ground length at another
    /// bearing, has the same elevation.
    #[test]
    fn elevation_reads_the_direction_not_the_length_or_bearing() {
        let e = elevation([1.0, 0.0, 1.0]);
        assert_eq!(elevation([2.0, 0.0, 2.0]), e);
        assert_eq!(elevation([0.0, 1.0, 1.0]), e);
        assert_eq!(elevation([-1.0, 0.0, 1.0]), e);
        assert_eq!(elevation([0.0, -1.0, 1.0]), e);
    }

    /// Vector3::Elevation 0x004EE5A0: the zero vector is atan2(0, 0), 0.
    #[test]
    fn elevation_of_the_zero_vector_is_zero() {
        assert_eq!(elevation([0.0, 0.0, 0.0]), 0.0);
    }

    /// Quaternion::FromYawPitchRoll 0x004EE200: the degrees go to radians by the double at 0x00AF14C0, not pi / 180.
    #[test]
    fn quaternion_from_yaw_pitch_roll_0x004ee200_turns_degrees_by_the_exes_factor() {
        assert_eq!(degrees_to_radians(90.0), (90.0_f64 * RADIANS_PER_DEGREE) as f32);
        assert_ne!(degrees_to_radians(90.0), 90.0_f32.to_radians());
    }

    /// Quaternion::FromYawPitchRoll 0x004EE200: yaw about z, then pitch about x, then roll about y.
    #[test]
    fn quaternion_from_yaw_pitch_roll_0x004ee200_multiplies_yaw_pitch_roll() {
        let q = Quat::from_yaw_pitch_roll(30.0, 20.0, 10.0);
        let expected = Quat::from_rotation_z(degrees_to_radians(30.0))
            * Quat::from_rotation_x(degrees_to_radians(20.0))
            * Quat::from_rotation_y(degrees_to_radians(10.0));
        assert_eq!(q, expected);
        let ahead = Quat::from_yaw_pitch_roll(90.0, 0.0, 0.0).rotate(Vec3::new(0.0, 1.0, 0.0));
        assert!(
            (ahead.x + 1.0).abs() < 1e-5,
            "+y turned 90 degrees about z points along -x"
        );
    }

    /// Quaternion::Normalize 0x0068CB00: a squared length under 1e-6 is the identity (0x0068CB63).
    #[test]
    fn quaternion_normalize_0x0068cb00_gives_the_identity_below_1e_6() {
        assert_eq!(Quat::from_xyzw(0.0, 0.0, 0.0, 0.0).normalize(), Quat::IDENTITY);
        assert_eq!(Quat::from_xyzw(0.0, 0.0, 5e-4, 0.0).normalize(), Quat::IDENTITY);
        let q = Quat::from_xyzw(1.0, 2.0, 3.0, 4.0).normalize();
        assert!((q.dot(q) - 1.0).abs() < 1e-6);
    }

    /// `Vector3::AngleBetween` (0x004D4C90, through `AngleBetweenRadians`): both vectors on the ground (z 0) and normalised,
    /// a vector too short for that being (1, 0, 0); the answer in degrees.
    #[test]
    fn vector3_angle_between_0x004d4c90_takes_both_on_the_ground() {
        /// Fixture: east, tilted well up.
        const EAST_UP: [f32; 3] = [1.0, 0.0, 5.0];
        /// Fixture: north, tilted well down.
        const NORTH_DOWN: [f32; 3] = [0.0, 1.0, -7.0];
        /// Fixture: a right angle in degrees, and the tolerance it is met to.
        const RIGHT: f32 = 90.0;
        /// Fixture: the tolerance.
        const NEAR: f32 = 1e-3;
        assert!((angle_between([0.0, 1.0, 0.0], EAST_UP) - RIGHT).abs() < NEAR);
        assert_eq!(angle_between([0.0, 1.0, 0.0], NORTH_DOWN), 0.0);
        assert_eq!(
            angle_between([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
            0.0,
            "straight up is (1, 0, 0) on the ground"
        );
    }
}

#[cfg(test)]
mod lerp_tests {
    use super::*;

    /// 0x005B0DB0: each component is a times (1 - t) plus b times t, each term rounded to a float.
    #[test]
    fn vector3_lerp_weighs_each_end_by_its_share() {
        let (a, b, t) = (Vec3::new(3.0, -1.5, 0.2), Vec3::new(7.0, 2.25, -0.6), 0.3f32);
        let s = 1.0f32 - t;
        let want = Vec3::new(a.x * s + b.x * t, a.y * s + b.y * t, a.z * s + b.z * t);
        assert_eq!(a.lerp(b, t), want);
        // Not a + (b - a) * t: with a large a, at t = 1 that loses b, where the exe's form keeps it.
        let (a, b) = (Vec3::new(1e8, 1e8, 1e8), Vec3::new(1.0, 1.0, 1.0));
        assert_eq!(a + (b - a) * 1.0, Vec3::ZERO);
        assert_eq!(a.lerp(b, 1.0), b);
    }

    /// 0x005B0DB0: t 0 gives a and t 1 gives b, exactly.
    #[test]
    fn vector3_lerp_is_exact_at_its_ends() {
        let (a, b) = (Vec3::new(0.1, 1e8, -3.7), Vec3::new(1e-3, 1.0, 9.9));
        assert_eq!(a.lerp(b, 0.0), a);
        assert_eq!(a.lerp(b, 1.0), b);
        assert_eq!(b.lerp(a, 1.0), a);
    }

    /// 0x005B0DB0: t is not clamped, so past either end the line goes on.
    #[test]
    fn vector3_lerp_extrapolates_past_its_ends() {
        let (a, b) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(2.0, 4.0, 7.0));
        assert_eq!(a.lerp(b, 2.0), Vec3::new(3.0, 6.0, 11.0));
        assert_eq!(a.lerp(b, -1.0), Vec3::new(0.0, 0.0, -1.0));
    }

    /// 0x005B0DB0: each output component comes from that component of a and b alone.
    #[test]
    fn vector3_lerp_keeps_its_components_apart() {
        let base = Vec3::new(1.0, 2.0, 3.0).lerp(Vec3::new(5.0, 6.0, 7.0), 0.25);
        let moved = Vec3::new(1.0, 100.0, 3.0).lerp(Vec3::new(5.0, -50.0, 7.0), 0.25);
        assert_eq!((moved.x, moved.z), (base.x, base.z));
        assert_eq!(base, Vec3::new(2.0, 3.0, 4.0));
    }
}
