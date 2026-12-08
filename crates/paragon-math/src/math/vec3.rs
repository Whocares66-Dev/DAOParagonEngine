//! [`Vec3`]: the exe's `Vector3`, and the x, y and z of its `Math::Vector4f`.

mod angles;
mod ops;

#[cfg(test)]
mod tests;

use super::Vec2;

/// Three floats, x, y and z, as `Vector3::Vector3` (0x00451950) lays them out. Equality is `Vector3::Equals`
/// (0x004D4EB0): each component compared as a float, so a NaN equals nothing and -0 equals 0.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// The squared length at or under which a vector is no direction: the float 1e-6 `Vector3::Normalized` compares with
/// (0x00AE7094, at 0x00451A64) and `MovementController::SetDesiredFacing` (0x00A638EA) and `DirectionToTarget`'s
/// normalise (0x00A637E2) reach it through the same call; the float at 0x00B596B8 is the same value.
pub const NO_DIRECTION_SQUARED: f32 = 1e-6;

/// The squared length a vector must pass for `Vector3::NormalizedOrXAxis` to scale it, else it is the X axis: the float
/// at 0x00AF264C (1e-6).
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
    #[inline]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    /// The vector of three floats as a file, a save or a script's vector holds them (x, y, z).
    #[inline]
    pub const fn from_array([x, y, z]: [f32; 3]) -> Self {
        Self { x, y, z }
    }

    /// The three floats (x, y, z), as a file, a save or a script's vector holds them.
    #[inline]
    pub const fn to_array(self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }

    /// The x and y, where the exe reads only those two of a vector (`Vector3::LengthSquared2D` 0x004EADB0 copies them
    /// out at 0x004EADBC and 0x004EADC2).
    #[inline]
    pub const fn xy(self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }

    /// `Vector3::Dot3` (0x008D8B60): y*y' + x*x' summed first (`FADDP` at 0x008D8B72), then z*z' added (0x008D8B7A),
    /// and the sum stored as a float (`FSTP` at 0x008D8B7C). No test of either vector: a NaN anywhere is a NaN.
    ///
    /// Each product and each sum is a float's, though they stay on the x87 stack: the exe's device is created without
    /// D3DCREATE_FPU_PRESERVE (`D3DDriver::ChooseBehaviorFlags` 0x00865610, `CreateDevice` at 0x00865D67), so Direct3D
    /// leaves the game thread's x87 rounding every result to 24 bits, and the exe never sets the precision back (see
    /// [`crate::rendering::display_gamma::apply_brightness_contrast_gamma`]). So 2^24 + 1 + 1 is 2^24, each 1 lost in
    /// turn.
    ///
    /// Left: the x87's wider exponent, which holds a product past a float's range that the float here makes infinite;
    /// it takes components near 1e19, which no place or direction in the game is.
    #[inline]
    pub fn dot(self, o: Self) -> f32 {
        self.y * o.y + self.x * o.x + self.z * o.z
    }

    /// `Vector3::Cross` (0x00451AF0): `self` x `o`, each component a float product difference (`FSUBP` at 0x00451B08,
    /// 0x00451B16, 0x00451B25), the z as b.y*a.x - b.x*a.y.
    #[inline]
    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            o.y * self.x - o.x * self.y,
        )
    }

    /// The squared length, summed z first, then y and x, as `Vector3::Normalized` (0x00451A64) leaves it.
    #[inline]
    pub fn length_squared(self) -> f32 {
        self.z * self.z + (self.y * self.y + self.x * self.x)
    }

    /// `Vector3::Magnitude` (0x00451990): the square root (`_CIsqrt`, the call at 0x004519B4) of x*x + y*y summed first
    /// (`FADDP` at 0x004519A6), then z*z (0x004519AA), stored as a float before the root and after it. No test of the
    /// length: a zero vector is 0.
    #[inline]
    pub fn length(self) -> f32 {
        let [x, y, z] = self.to_array().map(f64::from);
        let squared = (y * y + x * x + z * z) as f32;
        f64::from(squared).sqrt() as f32
    }

    /// `Math::Vector4f::DistanceSquared` (0x0045B080): the difference taken in single precision (`SUBPS` at
    /// 0x0045B095), then its squares summed as [`Self::length`] sums them (0x0045B0B3, 0x0045B0B7) and stored as a
    /// float.
    #[inline]
    pub fn distance_squared(self, o: Self) -> f32 {
        let [x, y, z] = (self - o).to_array().map(f64::from);
        (y * y + x * x + z * z) as f32
    }

    /// `Math::Vector4f::Distance` (0x004519D0): the square root (the call at 0x00451A11) of
    /// [`Self::distance_squared`]'s sum (`SUBPS` at 0x004519E5).
    #[inline]
    pub fn distance(self, o: Self) -> f32 {
        f64::from(self.distance_squared(o)).sqrt() as f32
    }

    /// `Vector3::Normalized` (0x00451A30): the unit vector, (1, 0, 0) for one whose squared length is 1e-6 (the float
    /// at 0x00AE7094) or less (0x00451A64: the squared length, summed z first then y and x as `FADDP` leaves it,
    /// compared with `FCOM`; a NaN is scaled, as the jump falls). A longer one is scaled by the float reciprocal of its
    /// length, `1 / sqrt` rounded to a float and multiplied in (0x00451AB1 to 0x00451ADA), not divided.
    #[inline]
    pub fn normalized(self) -> Self {
        let squared = self.length_squared();
        if squared <= NO_DIRECTION_SQUARED {
            return Self::X;
        }
        let k = 1.0 / squared.sqrt();
        Self::new(k * self.x, k * self.y, k * self.z)
    }

    /// `Vector3::NormalizedOrXAxis` (0x004EDE50): the vector made unit, (1, 0, 0) for one whose squared length (y² +
    /// x², then z² added, on the x87 stack and stored as a float, 0x004EDE77) is [`NORMALIZE_MIN_LENGTH_SQUARED`] or
    /// under, a length of 0.001 and under. The compare is 0x004EDE85 (`test ah, 0x41` then the `jp` at 0x004EDE8E): the
    /// vector is scaled on greater and on a NaN, which so stays a NaN. The exe scales by `RSQRTSS` with a Newton step
    /// (0x004EDEE1-0x004EDF09), the processor's estimate; the exact value is used here. The callers are
    /// `Quaternion::FromTo` 0x004EDF80 and `UpdateTrail` 0x005B0F60.
    #[inline]
    pub fn normalized_or_x_axis(self) -> Self {
        let [x, y, z] = self.to_array().map(f64::from);
        let squared = ((y * y + x * x) + z * z) as f32;
        if squared <= NORMALIZE_MIN_LENGTH_SQUARED {
            return Self::X;
        }
        let k = squared.sqrt().recip();
        Self::new(k * self.x, k * self.y, k * self.z)
    }

    /// `Vector3::Normalized` (0x0057BEC0), the particles' own: the vector times the reciprocal square root of its
    /// squared length (summed as [`Self::length_squared`] sums it; `RSQRTSS` at 0x0057BEF1, the exact value used here),
    /// with no test of the length: a zero vector is inf times 0, NaN.
    #[inline]
    pub fn normalized_unguarded(self) -> Self {
        let k = 1.0 / self.length_squared().sqrt();
        Self::new(self.x * k, self.y * k, self.z * k)
    }

    /// `Vector3::DivideScalar` (0x004D47E0): the vector times the reciprocal of `s`, the reciprocal rounded to a float
    /// first (`FDIVRP` at 0x004D47EE, stored at 0x004D47F0); not a division of each component.
    #[inline]
    pub fn divide_scalar(self, s: f32) -> Self {
        let k = 1.0 / s;
        Self::new(self.x * k, self.y * k, self.z * k)
    }

    /// `Vector3::RotateAboutAxis` (0x0053DFA0): the vector turned by `angle` radians about `axis`, right-handed, by the
    /// matrix c I + (1 - c) a a^T + s \[a\]x. The axis is taken as given, not normalised. The sine and cosine of the
    /// float angle are each rounded to a float (`FSINCOS` at 0x0053DFB7, stored at 0x0053DFBD and 0x0053DFC3), and 1 -
    /// c too (0x0053DFD9); the products and sums after stay in the x87's width, in the exe's order, and each component
    /// is rounded to a float once (0x0053E031, 0x0053E06A, 0x0053E0A9).
    #[inline]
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

    /// `Vector3::ProjectOnto` (0x0076EA20): the vector projected on `b`, `b` scaled by a.b / b.b. The dot is summed y
    /// then x then z (0x0076EA30..0x0076EA46) and the squared length of `b` z last (0x0076EA50..0x0076EA5E), each
    /// rounded to a float, and the quotient (0x0076EA66) rounded to a float before it scales each of `b`'s components
    /// (0x0076EA6E..0x0076EA87). No test of `b`'s length: a zero `b` gives 0/0, NaN.
    #[inline]
    pub fn project_onto(self, b: Self) -> Self {
        let k = self.dot(b) / b.length_squared();
        Self::new(k * b.x, k * b.y, k * b.z)
    }

    /// `Vector3::Lerp` (0x005B0DB0): each component `a * (1 - t) + b * t`, the share `1 - t` made once and each product
    /// and sum rounded to a float. `t` is not clamped; 0 gives `self` and 1 gives `b` exactly.
    #[inline]
    pub fn lerp(self, b: Self, t: f32) -> Self {
        let s = 1.0 - t;
        Self::new(s * self.x + t * b.x, self.y * s + b.y * t, s * self.z + b.z * t)
    }
}
