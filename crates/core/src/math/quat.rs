//! [`Quat`]: the exe's `Quaternion` (x, y, z, w), with the Euler order the exe measures a look in (yaw about z, then pitch
//! about x, 0x004EE200).

use std::ops::Mul;

use super::Vec3;
use super::angle::{DEGREES_PER_RADIAN, degrees_to_radians};

/// Four floats, x, y, z and w, as the exe's `Quaternion` lays them out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

/// How near -1 the dot of `FromTo`'s two unit vectors must be for them to count as opposite: the double at 0x00AE09B0,
/// added and taken off the dot (0x004EE06F, 0x004EE088).
pub const FROM_TO_OPPOSITE_TOLERANCE: f64 = 1e-6;

/// The dot `FromTo` measures the opposite case against: the double at 0x00AF0E48.
pub const FROM_TO_OPPOSITE_DOT: f64 = -1.0;

/// The 1 `FromTo` adds to the dot before doubling it: the double at 0x00ADE218 (0x004EE105).
pub const FROM_TO_DOT_OFFSET: f64 = 1.0;

/// The half `FromTo` takes of sqrt(2(dot + 1)) for w: the double at 0x00AE70F8 (0x004EE1D4).
pub const FROM_TO_HALF: f64 = 0.5;

/// The squared length under which `Quaternion::Normalize` (0x0068CB00) gives the identity: the float at 0x00B0E06C.
pub const QUAT_NORMALIZE_MIN_SQUARED: f32 = 1e-6;

/// How near 1 the size of the two quaternions' dot must be for `Quaternion::SlerpImpl` (0x004CBAA0) to mix them in a
/// straight line: 1 - |dot| at or under the double at 0x00AE09B0 (`FCOMP` at 0x004CBAE9), a float's 1e-6 widened.
pub const SLERP_NEAR: f64 = 9.999_999_974_752_427e-7;

/// The half `Quaternion::FromAxisAngle` (0x004CBC40) takes of its angle.
const HALF_ANGLE: f64 = 0.5;

/// `Math::FastSin`'s (0x004CB3E0) coefficient of x^11: the double at 0x00AF0C30, a float's value widened as all five are.
const SIN_X11: f64 = -2.390_000_020_113_802_7e-8;
/// `Math::FastSin`'s coefficient of x^9: the double at 0x00AF0C28, added (`FADD` at 0x004CB400).
const SIN_X9: f64 = 2.752_600_039_457_320_2e-6;
/// `Math::FastSin`'s coefficient of x^7: the double at 0x00AF0C20, taken off (`FSUB` at 0x004CB418).
const SIN_X7: f64 = 1.984_090_049_518_272_3e-4;
/// `Math::FastSin`'s coefficient of x^5: the double at 0x00AF0C18, added (`FADD` at 0x004CB430).
const SIN_X5: f64 = 8.333_331_905_305_386e-3;
/// `Math::FastSin`'s coefficient of x^3: the double at 0x00AF0C10, taken off (`FSUB` at 0x004CB448).
const SIN_X3: f64 = 1.666_666_716_337_204e-1;

/// `Math::FastAtan2`'s (0x004CB930) coefficient of z^17: the double at 0x00AF0C78.
const ATAN_Z17: f64 = 2.866_225_782_781_839_4e-3;
/// `Math::FastAtan2`'s coefficient of z^15: the double at 0x00AF0C70, taken off (`FSUB` at 0x004CB9D4).
const ATAN_Z15: f64 = 1.616_573_706_269_264_2e-2;
/// `Math::FastAtan2`'s coefficient of z^13: the double at 0x00AF0C68, added (`FADD` at 0x004CB9EC).
const ATAN_Z13: f64 = 4.290_961_474_180_221_6e-2;
/// `Math::FastAtan2`'s coefficient of z^11: the double at 0x00AF0C60, taken off (`FSUB` at 0x004CBA04).
const ATAN_Z11: f64 = 7.528_963_685_035_706e-2;
/// `Math::FastAtan2`'s coefficient of z^9: the double at 0x00AF0C58, added (`FADD` at 0x004CBA1C).
const ATAN_Z9: f64 = 1.065_626_367_926_597_6e-1;
/// `Math::FastAtan2`'s coefficient of z^7: the double at 0x00AF0C50, taken off (`FSUB` at 0x004CBA34).
const ATAN_Z7: f64 = 1.420_889_943_838_119_5e-1;
/// `Math::FastAtan2`'s coefficient of z^5: the double at 0x00AF0C48, added (`FADD` at 0x004CBA4C).
const ATAN_Z5: f64 = 1.999_355_107_545_852_7e-1;
/// `Math::FastAtan2`'s coefficient of z^3: the double at 0x00AF0C40, taken off (`FSUB` at 0x004CBA64).
const ATAN_Z3: f64 = 3.333_314_657_211_303_7e-1;

/// What `Math::FastAtan2` (0x004CB930) starts from when its first argument is the greater: the float at 0x00AF0C80
/// (bytes `D0 0F C9 3F`), a little under a quarter turn.
const FAST_ATAN_QUARTER_TURN: f32 = 1.570_795;

/// `Math::FastSin` (0x004CB3E0): x (1 + x²(-c3 + x²(c5 + x²(-c7 + x²(c9 + x² c11))))), the polynomial's every product and
/// sum stored as a float (the `FSTP float` after each, 0x004CB3F8 to 0x004CB46C). For the angles of a slerp, a quarter
/// turn at most.
fn fast_sin(x: f32) -> f32 {
    let wide = f64::from;
    let x2 = x * x;
    let mut r = (SIN_X11 * wide(x2)) as f32;
    r = (wide(r) + SIN_X9) as f32;
    r *= x2;
    r = (wide(r) - SIN_X7) as f32;
    r *= x2;
    r = (wide(r) + SIN_X5) as f32;
    r *= x2;
    r = (wide(r) - SIN_X3) as f32;
    r *= x2;
    r += 1.0;
    r * x
}

/// `Math::FastAtan2` (0x004CB930) of (`y`, `x`), both at or over 0: the angle of z = y / x from 0 when x is at least y
/// (and when the two do not compare), of z = -x / y from [`FAST_ATAN_QUARTER_TURN`] when y is the greater (`FCOM`,
/// `TEST AH, 0x5`, `JP` at 0x004CB93F to 0x004CB946); z (1 + z²(-c3 + z²(c5 - ...))) added to that start, every product
/// and sum stored as a float. The exe divides by `RCPSS` with a Newton step (0x004CB94D, 0x004CB986), the processor's
/// estimate; the exact reciprocal is used here.
fn fast_atan2(y: f32, x: f32) -> f32 {
    let wide = f64::from;
    let (z, start) = if x < y {
        (-x * (1.0 / y), FAST_ATAN_QUARTER_TURN)
    } else {
        (y * (1.0 / x), 0.0)
    };
    let z2 = z * z;
    let mut r = (ATAN_Z17 * wide(z2)) as f32;
    r = (wide(r) - ATAN_Z15) as f32;
    r *= z2;
    r = (wide(r) + ATAN_Z13) as f32;
    r *= z2;
    r = (wide(r) - ATAN_Z11) as f32;
    r *= z2;
    r = (wide(r) + ATAN_Z9) as f32;
    r *= z2;
    r = (wide(r) - ATAN_Z7) as f32;
    r *= z2;
    r = (wide(r) + ATAN_Z5) as f32;
    r *= z2;
    r = (wide(r) - ATAN_Z3) as f32;
    r *= z2;
    r += 1.0;
    r * z + start
}

impl Quat {
    /// No turn: (0, 0, 0, 1), what `Quaternion::Slerp` (0x004CBC10) writes before it mixes and `Normalize` (0x0068CB63)
    /// gives for a quaternion too short.
    pub const IDENTITY: Self = Self::from_xyzw(0.0, 0.0, 0.0, 1.0);

    pub const fn from_xyzw(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }

    /// The quaternion of four floats (x, y, z, w) as a file or a save holds them.
    pub const fn from_array([x, y, z, w]: [f32; 4]) -> Self {
        Self { x, y, z, w }
    }

    /// (x, y, z, w), as a save keeps it.
    pub const fn to_array(self) -> [f32; 4] {
        [self.x, self.y, self.z, self.w]
    }

    /// `Quaternion::FromAxisAngle` (0x004CBC40): w the cosine and (x, y, z) the axis times the sine of half the angle (in
    /// radians), the two taken on the x87 and each rounded to a float before the axis is scaled. The axis is taken as
    /// given, not normalised.
    pub fn from_axis_angle(axis: Vec3, angle: f32) -> Self {
        let (s, c) = (f64::from(angle) * HALF_ANGLE).sin_cos();
        let (s, c) = (s as f32, c as f32);
        Self::from_xyzw(s * axis.x, axis.y * s, s * axis.z, c)
    }

    /// [`Self::from_axis_angle`] about `Vector3::UnitX` (0x00451960), as `FromYawPitchRoll` makes its pitch (0x004EE200).
    pub fn from_rotation_x(angle: f32) -> Self {
        Self::from_axis_angle(Vec3::X, angle)
    }

    /// [`Self::from_axis_angle`] about `Vector3::UnitY` (0x004EDE20), as `FromYawPitchRoll` makes its roll (0x004EE200).
    pub fn from_rotation_y(angle: f32) -> Self {
        Self::from_axis_angle(Vec3::Y, angle)
    }

    /// [`Self::from_axis_angle`] about `Vector3::UnitZ` (0x0057C4F0), as `FromYawPitchRoll` makes its yaw (0x004EE200).
    pub fn from_rotation_z(angle: f32) -> Self {
        Self::from_axis_angle(Vec3::Z, angle)
    }

    /// `Quaternion::FromYawPitchRoll` (0x004EE200) of angles in **degrees**: each turned to radians by the double at 0x00AF14C0
    /// ([`degrees_to_radians`]), then `FromAxisAngle` (0x004CBC40) about unit z (the yaw), x (the pitch) and y (the roll), multiplied
    /// yaw * pitch first and that by the roll (`Quaternion::Multiply` 0x004CB640, the calls at 0x004EE2EB and 0x004EE2F9).
    pub fn from_yaw_pitch_roll(yaw: f32, pitch: f32, roll: f32) -> Self {
        Self::from_rotation_z(degrees_to_radians(yaw))
            * Self::from_rotation_x(degrees_to_radians(pitch))
            * Self::from_rotation_y(degrees_to_radians(roll))
    }

    /// `Quaternion::FromYawPitchRoll` (0x0052E6D0), the radians twin of [`Self::from_yaw_pitch_roll`]: the angles taken as they
    /// are, `FromAxisAngle` (0x004CBC40) about its unit x, y and z statics (0x00C31840, 0x00C31830, 0x00C31820) for `x`, `y` and
    /// `z` in turn, multiplied x * y first and that by z (`Quaternion::Multiply` 0x004CB640, the calls at 0x0052E794 and
    /// 0x0052E7BA). A tree's turn is this of (0, 0, its yaw) (`SpeedTreeInstance::UpdateRenderTransform` 0x005317A0).
    pub fn from_yaw_pitch_roll_radians(x: f32, y: f32, z: f32) -> Self {
        Self::from_rotation_x(x) * Self::from_rotation_y(y) * Self::from_rotation_z(z)
    }

    /// The same turn from a yaw and a pitch in radians (the look-at's own measure): in the exe's degrees, `Quaternion::Yaw` and
    /// `Pitch` are degrees ([`DEGREES_PER_RADIAN`]), so the turn is `FromYawPitchRoll` of them with no roll.
    pub fn from_yaw_pitch(yaw: f32, pitch: f32) -> Self {
        let degrees = |radians: f32| (f64::from(radians) * DEGREES_PER_RADIAN) as f32;
        Self::from_yaw_pitch_roll(degrees(yaw), degrees(pitch), 0.0)
    }

    /// `Quaternion::GetXAxis` (0x004CBCE0): +X turned by the quaternion, not normalized first:
    /// (1 - 2(y² + z²), 2(wz + yx), 2(xz - yw)).
    pub fn x_axis(self) -> Vec3 {
        let Self { x, y, z, w } = self;
        Vec3::new(
            1.0 - (y * y + z * z) * 2.0,
            (w * z + y * x) * 2.0,
            (x * z - y * w) * 2.0,
        )
    }

    /// `Quaternion::GetYAxis` (0x004CBD30): +Y turned by the quaternion (x, y, z, w), not normalized first:
    /// (2(xy - wz), 1 - 2(x² + z²), 2(zy + xw)). The loaders give an object this as its orientation vector
    /// (`CCObject::ReadFields` 0x0069AC75, `LoadFromStruct` 0x00698F84, `LoadPlacementFromStruct` 0x00697BD2): tilted where the
    /// quaternion has a pitch or a roll.
    pub fn y_axis(self) -> Vec3 {
        let Self { x, y, z, w } = self;
        Vec3::new(
            (x * y - w * z) * 2.0,
            1.0 - (x * x + z * z) * 2.0,
            (z * y + x * w) * 2.0,
        )
    }

    /// `Quaternion::GetZAxis` (0x004CBD80): +Z turned by the quaternion, not normalized first:
    /// (2(wy + zx), 2(zy - xw), 1 - 2(x² + y²)).
    pub fn z_axis(self) -> Vec3 {
        let Self { x, y, z, w } = self;
        Vec3::new(
            (w * y + z * x) * 2.0,
            (z * y - x * w) * 2.0,
            1.0 - (x * x + y * y) * 2.0,
        )
    }

    /// `Quaternion::Yaw` (0x004EE310), degrees: atan2(-2(xy - wz), 1 - 2(x² + z²)) (the double -2.0 at 0x00AF2660), the
    /// bearing of the turned +Y. Unlike `GetYAxis` (0x004CBD30) the exe keeps the products, the difference and the sum on
    /// the x87 stack and rounds each argument to a float only once (0x004EE32C, 0x004EE346); the atan2 (`_CIatan2`
    /// 0x008E893A) is rounded to a float (0x004EE353), then multiplied by the double at 0x00AF0E50
    /// ([`DEGREES_PER_RADIAN`]) and rounded again (0x004EE361).
    pub fn yaw(self) -> f32 {
        let [x, y, z, w] = [self.x, self.y, self.z, self.w].map(f64::from);
        let across = ((x * y - w * z) * -2.0) as f32;
        let along = (1.0 - (x * x + z * z) * 2.0) as f32;
        let radians = f64::from(across).atan2(f64::from(along)) as f32;
        (f64::from(radians) * DEGREES_PER_RADIAN) as f32
    }

    /// `Quaternion::Pitch` (0x004EE370), degrees: the elevation of the turned +Y (`GetYAxis` 0x004CBD30, then atan2(z,
    /// sqrt(x² + y²)) times the double at 0x00AF0E50, computed inline at 0x004EE3B7-0x004EE411 with the very roundings
    /// of `Vector3::Elevation` 0x004EE5A0, so it is that function's).
    pub fn pitch(self) -> f32 {
        self.y_axis().elevation()
    }

    /// `Quaternion::Roll` (0x004EE420), degrees: the yaw taken off (`FromAxisAngle` 0x004CBC40 about +z by -yaw, multiplied
    /// on the left, `Multiply` 0x004CB640 at 0x004EE48B), then the pitch about +x the same way (0x004EE501), and the roll
    /// read from what is left's +X (`GetXAxis` 0x004CBCE0): atan2(-X.z, X.x) times the double at 0x00AF0E50.
    pub fn roll(self) -> f32 {
        let unyawed = Self::from_axis_angle(Vec3::Z, degrees_to_radians(-self.yaw())) * self;
        let level = Self::from_axis_angle(Vec3::X, degrees_to_radians(-unyawed.pitch())) * unyawed;
        let x_axis = level.x_axis();
        let radians = f64::from(-x_axis.z).atan2(f64::from(x_axis.x)) as f32;
        (f64::from(radians) * DEGREES_PER_RADIAN) as f32
    }

    /// `Quaternion::FromTo` (0x004EDF80): the turn taking `from` onto `to`, each made unit by [`Vec3::normalized_or_x_axis`]
    /// first (0x004EE000, 0x004EE015). The dot of the two is summed on the x87 stack and stored as a float (0x004EE061);
    /// within [`FROM_TO_OPPOSITE_TOLERANCE`] of -1 either way (0x004EE071, 0x004EE08A; a NaN is not) the two are opposite
    /// and the turn is a half turn about +z where `from` as it was passed is exactly (0, 1, 0) (`Vector3::Equals`
    /// 0x004D4EB0 against `UnitY`, 0x004EE0CF), about +y for any other. Else, with f = 2(dot + 1) stored as a float, it is
    /// (from x to) / sqrt(f) and w = sqrt(f) / 2 (0x004EE105-0x004EE1F6). The exe takes 1 / sqrt(f) by `RSQRTSS` with a Newton
    /// step and its reciprocal by `RCPSS` with another, the processor's estimates; the exact values are used here.
    pub fn from_to(from: Vec3, to: Vec3) -> Self {
        let (f, t) = (from.normalized_or_x_axis(), to.normalized_or_x_axis());
        let wide = |a: Vec3| a.to_array().map(f64::from);
        let ([fx, fy, fz], [tx, ty, tz]) = (wide(f), wide(t));
        let d = f64::from(((ty * fy + tx * fx) + tz * fz) as f32);
        // Not below -1 after adding the tolerance (a NaN is unordered, so not below), and at or below it after taking it off.
        let opposite = (d + FROM_TO_OPPOSITE_TOLERANCE).partial_cmp(&FROM_TO_OPPOSITE_DOT)
            != Some(std::cmp::Ordering::Less)
            && d - FROM_TO_OPPOSITE_TOLERANCE <= FROM_TO_OPPOSITE_DOT;
        if opposite {
            return if from == Vec3::Y {
                Self::from_xyzw(0.0, 0.0, 1.0, 0.0)
            } else {
                Self::from_xyzw(0.0, 1.0, 0.0, 0.0)
            };
        }
        let twice = ((d + FROM_TO_DOT_OFFSET) + (d + FROM_TO_DOT_OFFSET)) as f32;
        let inverse = f64::from(twice).sqrt().recip() as f32;
        let (cx, cy, cz) = (
            (fy * tz - ty * fz) as f32,
            (fz * tx - fx * tz) as f32,
            (ty * fx - fy * tx) as f32,
        );
        let w = (f64::from(inverse).recip() * FROM_TO_HALF) as f32;
        Self::from_xyzw(cx * inverse, cy * inverse, cz * inverse, w)
    }

    /// The four-component dot as `Quaternion::SlerpImpl` sums it (0x004CBAA9 to 0x004CBAC3): x, then y, z and w.
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z + self.w * o.w
    }

    /// The unit quaternion, `Quaternion::Normalize` (0x0068CB00): a squared length under 1e-6 (the float at 0x00B0E06C) is the identity
    /// (0x0068CB63), a case a look-at meets with a zero or tiny aim; a NaN is scaled, as the jump at 0x0068CB5F falls. The exe scales
    /// by `RSQRTSS` refined with one Newton step (0x0068CB7C to 0x0068CBA0), the processor's estimate and so a few ulps from the exact
    /// reciprocal; the exact `1 / sqrt` is used, since no state or picture shows those digits.
    pub fn normalize(self) -> Self {
        let squared = self.dot(self);
        if squared < QUAT_NORMALIZE_MIN_SQUARED {
            return Self::IDENTITY;
        }
        let k = 1.0 / squared.sqrt();
        Self::from_xyzw(k * self.x, k * self.y, k * self.z, k * self.w)
    }

    /// `Quaternion::Conjugate` (0x004CBCB0): x, y and z negated, w kept; the inverse of a unit quaternion.
    pub fn conjugate(self) -> Self {
        Self::from_xyzw(-self.x, -self.y, -self.z, self.w)
    }

    /// `Quaternion::RotateVector` (0x004CB6D0): `v` turned by the rotation, through the rotation's matrix written out, each
    /// off-diagonal term a doubled sum or difference of two products and each diagonal one 1 less a doubled sum of two
    /// squares. The quaternion is taken as given, not normalised: one that is not unit scales as well as turns. The nine
    /// products of two components are each stored as a float (0x004CB6DB to 0x004CB729); the sums, doublings and products
    /// with `v` after stay in the x87's width, the doubling by the double at 0x00AE7108 before the product with `v`. Each
    /// row is summed in the exe's order (x: the `v.x`, `v.y`, `v.z` terms; y: `v.y`, `v.x`, `v.z`; z: `v.x`, `v.y`,
    /// `v.z`) and each component is rounded to a float once (0x004CB76E, 0x004CB7A4, 0x004CB7E2).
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

    /// `Quaternion::Slerp` (0x004CBC10, its work in `SlerpImpl` 0x004CBAA0): the mix of `self` and `end` at `t`, the short
    /// way round. With d the dot of the two stored as a float: where 1 - |d| is at or under [`SLERP_NEAR`] (or does not
    /// compare) the weights are 1 - t and t, a straight line whose result is **not** normalised after; else the angle is
    /// `FastAtan2` (0x004CB930) of (sqrt(1 - d²), |d|) and the weights `FastSin` (0x004CB3E0) of (1 - t) and t times it,
    /// over the angle's sine. `end`'s weight is negated when d is under 0 or a NaN (`FLDZ`, `FCOMP`, `JNP` at 0x004CBBB5 to
    /// 0x004CBBC0), and each component is `end`'s times its weight plus `self`'s times its own (0x004CBBCA to 0x004CBC09).
    /// The exe takes 1 / sqrt(1 - d²) by `RSQRTSS` with a Newton step (0x004CBB0D), the processor's estimate; the exact
    /// value is used here.
    pub fn slerp(self, end: Self, t: f32) -> Self {
        let wide = f64::from;
        let ([ax, ay, az, aw], [bx, by, bz, bw]) = (self.to_array().map(wide), end.to_array().map(wide));
        // The dot stays on the x87 stack until its store (0x004CBAC5), as 1 - d² (0x004CBB03), (1 - t) times the angle
        // (0x004CBB6B) and each component's two products and their sum do (0x004CBBDF to 0x004CBC09).
        let d = (bx * ax + ay * by + az * bz + aw * bw) as f32;
        let size = d.abs();
        let far = 1.0 - wide(size) > SLERP_NEAR;
        let (from_weight, mut to_weight) = if far {
            let sine_squared = (1.0 - wide(size) * wide(size)) as f32;
            let inverse_sine = 1.0 / sine_squared.sqrt();
            let angle = fast_atan2(sine_squared * inverse_sine, size);
            let from_angle = ((1.0 - wide(t)) * wide(angle)) as f32;
            (fast_sin(from_angle) * inverse_sine, fast_sin(angle * t) * inverse_sine)
        } else {
            (1.0 - t, t)
        };
        if d.partial_cmp(&0.0)
            .is_none_or(|order| order == std::cmp::Ordering::Less)
        {
            to_weight = -to_weight;
        }
        let (from_weight, to_weight) = (wide(from_weight), wide(to_weight));
        let mix = |from: f64, to: f64| (to * to_weight + from_weight * from) as f32;
        Self::from_xyzw(mix(ax, bx), mix(ay, by), mix(az, bz), mix(aw, bw))
    }
}

/// `Quaternion::Multiply` (0x004CB640): the turn `r` first, then `self`, the Hamilton product, neither operand nor the
/// result normalised. Each component's four products are summed in the disassembly's order (the decompile reorders
/// them): x as ((x r.w + r.x w) + y r.z) - z r.y, y as ((r.y w - r.z x) + y r.w) + z r.x, z as ((r.z w + r.y x) - y r.x)
/// + z r.w, w as ((w r.w - x r.x) - r.y y) - z r.z (stores at 0x004CB668, 0x004CB686, 0x004CB6A5, 0x004CB6C4).
///
/// Every product and sum is a float's: the sums are on the x87 stack, and the game's thread runs the x87 at single
/// precision, the device being created without D3DCREATE_FPU_PRESERVE (`D3DDriver::ChooseBehaviorFlags` 0x00865610 gives
/// 0x40 or 0x20 with or without 0x10, 0x00865A36 adds 4, none is 2; see `display_gamma`), so each `FMUL`, `FADDP` and
/// `FSUBP` rounds to 24 bits and the store rounds nothing more.
///
/// Left: the exe stores x (0x004CB668) before it reads the operands for y, z and w, so an output sharing memory with
/// an operand would change them. No caller passes one (each output is the caller's own stack slot, or its out pointer
/// with both operands its locals: `FromYawPitchRoll` 0x004EE2F9, `GetStageLocalOrientation` 0x007CF71D), and `Mul`
/// takes its operands by value.
impl Mul for Quat {
    type Output = Self;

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

#[cfg(test)]
mod tests {
    use super::super::angle::RADIANS_PER_DEGREE;
    use super::*;

    /// `Quaternion::Normalize` 0x0068CB00: a squared length under 1e-6 is the identity (0x0068CB63), a zero one included; a longer one
    /// is scaled to unit length.
    #[test]
    fn a_tiny_quaternion_normalizes_to_the_identity_and_a_long_one_to_unit_length() {
        assert_eq!(Quat::from_xyzw(0.0, 0.0, 0.0, 0.0).normalize(), Quat::IDENTITY);
        assert_eq!(Quat::from_xyzw(0.0, 0.0, 5e-4, 0.0).normalize(), Quat::IDENTITY);
        let q = Quat::from_xyzw(1.0, 2.0, 3.0, 4.0).normalize();
        assert!((q.dot(q) - 1.0).abs() < 1e-6);
        assert!((q.w / q.x - 4.0).abs() < 1e-5);
        let nan = Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0).normalize();
        assert!(nan.x.is_nan(), "a NaN is scaled, not replaced (0x0068CB5F)");
    }

    /// `Quaternion::FromYawPitchRoll` 0x004EE200: each angle in degrees times the double at 0x00AF14C0, rounded to a float
    /// (0x004EE21C, 0x004EE226, 0x004EE22E), then halved for its axis-angle turn.
    #[test]
    fn yaw_pitch_roll_turns_degrees_by_the_exes_factor_rounded_to_a_float() {
        let radians = (f64::from(90.0f32) * RADIANS_PER_DEGREE) as f32;
        let (s, c) = (f64::from(radians) * 0.5).sin_cos();
        assert_eq!(
            Quat::from_yaw_pitch_roll(90.0, 0.0, 0.0),
            Quat::from_xyzw(0.0, 0.0, s as f32, c as f32)
        );
        assert_eq!(
            Quat::from_yaw_pitch_roll(0.0, 37.0, 0.0),
            Quat::from_axis_angle(Vec3::X, (f64::from(37.0f32) * RADIANS_PER_DEGREE) as f32)
        );
    }

    /// 0x004EE200: (Z(yaw) * X(pitch)) * Y(roll), the Multiplys at 0x004EE2EB then 0x004EE2F9, to the bit.
    #[test]
    fn yaw_pitch_roll_multiplies_yaw_by_pitch_then_by_roll() {
        let (yaw, pitch, roll) = (30.0f32, 20.0f32, 10.0f32);
        let r = |d: f32| (f64::from(d) * RADIANS_PER_DEGREE) as f32;
        let expected = exe_multiply(
            exe_multiply(
                Quat::from_axis_angle(Vec3::Z, r(yaw)),
                Quat::from_axis_angle(Vec3::X, r(pitch)),
            ),
            Quat::from_axis_angle(Vec3::Y, r(roll)),
        );
        assert_eq!(
            Quat::from_yaw_pitch_roll(yaw, pitch, roll).to_array().map(f32::to_bits),
            expected.to_array().map(f32::to_bits)
        );
    }

    /// 0x004EE200: a positive yaw turns counter-clockwise about +Z, +Y to (-sin, cos, 0).
    #[test]
    fn yaw_pitch_roll_yaw_turns_counter_clockwise_about_z() {
        let turned = Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0).rotate(Vec3::Y);
        let a = 30.0f32.to_radians();
        assert!(
            (turned - Vec3::new(-a.sin(), a.cos(), 0.0)).length() < 1e-5,
            "{turned:?}"
        );
        let turned = Quat::from_yaw_pitch_roll(90.0, 0.0, 0.0).rotate(Vec3::Y);
        assert!((turned + Vec3::X).length() < 1e-5, "{turned:?}");
    }

    /// 0x004EE200: a positive pitch turns about +X, raising +Y towards +Z.
    #[test]
    fn yaw_pitch_roll_pitch_raises_y_towards_z() {
        let turned = Quat::from_yaw_pitch_roll(0.0, 30.0, 0.0).rotate(Vec3::Y);
        let a = 30.0f32.to_radians();
        assert!(
            (turned - Vec3::new(0.0, a.cos(), a.sin())).length() < 1e-5,
            "{turned:?}"
        );
    }

    /// 0x004EE200: a positive roll turns about +Y, +Z towards +X.
    #[test]
    fn yaw_pitch_roll_roll_turns_z_towards_x() {
        let turned = Quat::from_yaw_pitch_roll(0.0, 0.0, 30.0).rotate(Vec3::Z);
        let a = 30.0f32.to_radians();
        assert!(
            (turned - Vec3::new(a.sin(), 0.0, a.cos())).length() < 1e-5,
            "{turned:?}"
        );
        assert!((Quat::from_yaw_pitch_roll(0.0, 0.0, 30.0).rotate(Vec3::Y) - Vec3::Y).length() < 1e-6);
    }

    /// 0x004EE200: the roll acts first, then the pitch, then the yaw: yaw 90 and pitch 90 take +Y up to +Z, which the yaw
    /// leaves; yaw first would give -X.
    #[test]
    fn yaw_pitch_roll_applies_roll_then_pitch_then_yaw() {
        let turned = Quat::from_yaw_pitch_roll(90.0, 90.0, 0.0).rotate(Vec3::Y);
        assert!((turned - Vec3::Z).length() < 1e-5, "{turned:?}");
        let turned = Quat::from_yaw_pitch_roll(90.0, 0.0, 90.0).rotate(Vec3::Z);
        assert!(
            (turned - Vec3::Y).length() < 1e-5,
            "roll takes +Z to +X, the yaw then to +Y: {turned:?}"
        );
    }

    /// 0x004EE200 of three zeroes is the identity, to the bit.
    #[test]
    fn yaw_pitch_roll_of_zeroes_is_the_identity() {
        assert_eq!(Quat::from_yaw_pitch_roll(0.0, 0.0, 0.0), Quat::IDENTITY);
    }

    /// `Quaternion::Multiply` 0x004CB640 as the exe writes it: (out, a, b) with out = a * b, each component's four products
    /// summed in the disassembly's order, every product and sum a float's (the x87 at single precision).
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

    fn close(a: Quat, b: Quat) -> bool {
        (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6 && (a.z - b.z).abs() < 1e-6 && (a.w - b.w).abs() < 1e-6
    }

    /// `Quaternion::FromYawPitchRoll` 0x0052E6D0 takes radians as they are: the angle reaches `FromAxisAngle` with no factor
    /// (0x0052E744), so a half radian is a quarter radian's sine and cosine.
    #[test]
    fn radians_yaw_pitch_roll_takes_the_angles_unscaled() {
        let q = Quat::from_yaw_pitch_roll_radians(0.5, 0.0, 0.0);
        assert!(close(q, Quat::from_xyzw(0.25f32.sin(), 0.0, 0.0, 0.25f32.cos())));
        let degrees_version = Quat::from_yaw_pitch_roll(0.0, 0.5, 0.0);
        assert!(!close(q, degrees_version), "no degrees factor (0x00AF14C0) is applied");
    }

    /// 0x0052E6D0: x turns about +X (0x00C31840), y about +Y (0x00C31830), z about +Z (0x00C31820), each by the half angle.
    #[test]
    fn radians_yaw_pitch_roll_turns_x_y_z_about_their_own_axes() {
        let (s, c) = (0.3f32.sin(), 0.3f32.cos());
        assert!(close(
            Quat::from_yaw_pitch_roll_radians(0.6, 0.0, 0.0),
            Quat::from_xyzw(s, 0.0, 0.0, c)
        ));
        assert!(close(
            Quat::from_yaw_pitch_roll_radians(0.0, 0.6, 0.0),
            Quat::from_xyzw(0.0, s, 0.0, c)
        ));
        assert!(close(
            Quat::from_yaw_pitch_roll_radians(0.0, 0.0, 0.6),
            Quat::from_xyzw(0.0, 0.0, s, c)
        ));
    }

    /// 0x0052E6D0: out = qX * qY (0x0052E794), then out * qZ (0x0052E7BA), in `Multiply`'s (0x004CB640) order; not the
    /// z, x, y order of the degrees version 0x004EE200.
    #[test]
    fn radians_yaw_pitch_roll_multiplies_x_by_y_then_by_z() {
        let (x, y, z) = (0.7, -0.4, 1.1);
        let qx = Quat::from_xyzw((x * 0.5f32).sin(), 0.0, 0.0, (x * 0.5f32).cos());
        let qy = Quat::from_xyzw(0.0, (y * 0.5f32).sin(), 0.0, (y * 0.5f32).cos());
        let qz = Quat::from_xyzw(0.0, 0.0, (z * 0.5f32).sin(), (z * 0.5f32).cos());
        let q = Quat::from_yaw_pitch_roll_radians(x, y, z);
        assert!(close(q, exe_multiply(exe_multiply(qx, qy), qz)));
        assert!(
            !close(q, exe_multiply(exe_multiply(qz, qx), qy)),
            "not 0x004EE200's z * x * y"
        );
        assert!(
            !close(q, exe_multiply(qz, exe_multiply(qy, qx))),
            "not the reverse order"
        );
    }

    /// 0x0052E6D0: no angles is the identity, and (0, 0, yaw), as `SpeedTreeInstance::UpdateRenderTransform` (0x005317A0)
    /// passes a tree's yaw, is the turn about +Z alone.
    #[test]
    fn radians_yaw_pitch_roll_of_zeroes_is_the_identity_and_of_a_yaw_alone_a_turn_about_z() {
        assert_eq!(Quat::from_yaw_pitch_roll_radians(0.0, 0.0, 0.0), Quat::IDENTITY);
        let yaw = std::f32::consts::FRAC_PI_2;
        let tree = Quat::from_yaw_pitch_roll_radians(0.0, 0.0, yaw);
        assert!(close(tree, Quat::from_rotation_z(yaw)));
        let forward = tree.rotate(Vec3::new(0.0, 1.0, 0.0));
        assert!((forward.x + 1.0).abs() < 1e-5 && forward.y.abs() < 1e-5 && forward.z.abs() < 1e-5);
    }

    /// 0x0052E6D0 reads nothing of what out held: the x turn is written over it (0x0052E758) and all four components of the
    /// product are stored (0x0052E7BF to 0x0052E7D7), so the same angles always give the same whole quaternion.
    #[test]
    fn radians_yaw_pitch_roll_depends_on_the_angles_alone() {
        let first = Quat::from_yaw_pitch_roll_radians(0.2, 0.9, -1.3);
        let _other = Quat::from_yaw_pitch_roll_radians(2.0, -0.5, 0.4);
        let again = Quat::from_yaw_pitch_roll_radians(0.2, 0.9, -1.3);
        assert_eq!(first, again);
        assert!(
            (first.dot(first) - 1.0).abs() < 1e-6,
            "a whole unit quaternion, w included"
        );
        assert!(first.x != 0.0 && first.y != 0.0 && first.z != 0.0 && first.w != 0.0);
    }

    /// `Quaternion::Roll` 0x004EE420: the identity has no roll.
    #[test]
    fn the_identity_has_no_roll() {
        assert_eq!(Quat::IDENTITY.roll(), 0.0);
    }

    /// 0x004EE420: a turn about +y alone is its own roll, atan2(-X.z, X.x) of the turned +x; a positive roll puts the right
    /// side (+x) down.
    #[test]
    fn a_turn_about_y_alone_is_its_roll_and_positive_puts_the_right_side_down() {
        for r in [30.0_f32, -30.0, 120.0, -170.0] {
            let q = Quat::from_rotation_y(degrees_to_radians(r));
            assert!((q.roll() - r).abs() < 1e-3, "{r}: {}", q.roll());
        }
        let right = Quat::from_rotation_y(degrees_to_radians(30.0)).rotate(Vec3::new(1.0, 0.0, 0.0));
        assert!(right.z < 0.0, "a roll of +30 takes +x below the ground plane");
    }

    /// 0x004EE420, 0x004EE45F to 0x004EE48B: the yaw is taken off first, about +z, multiplied on the left, so a yaw added on
    /// the left leaves the roll as it was.
    #[test]
    fn a_yaw_added_on_the_left_leaves_the_roll() {
        let q = Quat::from_yaw_pitch_roll(0.0, 20.0, 30.0);
        for a in [45.0_f32, -120.0, 170.0] {
            let turned = Quat::from_rotation_z(degrees_to_radians(a)) * q;
            assert!((turned.roll() - q.roll()).abs() < 1e-3, "{a}: {}", turned.roll());
        }
        assert!((q.roll() - 30.0).abs() < 1e-3);
    }

    /// 0x004EE420 step by step: the yaw (0x004EE310) off on the left about +z by its degrees times the double at 0x00AF14C0
    /// rounded to a float (`FromAxisAngle` 0x004CBC40, `Multiply` 0x004CB640 at 0x004EE48B), then the pitch of that (0x004EE370
    /// at 0x004EE4D5) off about +x the same way (0x004EE501), then atan2(-X.z, X.x) of `GetXAxis` 0x004CBCE0 in double,
    /// rounded to a float, times the double at 0x00AF0E50 and rounded again.
    #[test]
    fn the_roll_takes_off_the_yaw_then_the_pitch_of_what_is_left_then_reads_x() {
        let radians = |degrees: f32| (f64::from(degrees) * crate::math::angle::RADIANS_PER_DEGREE) as f32;
        let q = Quat::from_xyzw(0.3, -0.2, 0.5, 0.78).normalize();
        let unyawed = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), radians(-q.yaw())) * q;
        let level = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), radians(-unyawed.pitch())) * unyawed;
        let Quat { x, y, z, w } = level;
        let x_axis = [
            1.0 - (y * y + z * z) * 2.0,
            (w * z + y * x) * 2.0,
            (x * z - y * w) * 2.0,
        ];
        let atan = f64::from(-x_axis[2]).atan2(f64::from(x_axis[0])) as f32;
        assert_eq!(q.roll(), (f64::from(atan) * DEGREES_PER_RADIAN) as f32);
        assert!(
            level.yaw().abs() < 1e-3 && level.pitch().abs() < 1e-3,
            "what is left is only a roll"
        );
    }

    /// 0x004EE420 undoes `FromYawPitchRoll` 0x004EE200 (z, then x, then y): for a pitch inside a quarter turn the roll comes back.
    #[test]
    fn the_roll_of_yaw_pitch_roll_is_its_roll() {
        for (yaw, pitch, roll) in [
            (30.0, 20.0, 10.0),
            (-150.0, -60.0, 75.0),
            (90.0, 85.0, -120.0),
            (10.0, 0.0, 170.0),
        ] {
            let q = Quat::from_yaw_pitch_roll(yaw, pitch, roll);
            assert!((q.roll() - roll).abs() < 1e-2, "{yaw} {pitch} {roll}: {}", q.roll());
        }
    }

    /// 0x004EE420: the roll is atan2's range in degrees, a half turn at most either way.
    #[test]
    fn the_roll_is_a_half_turn_at_most() {
        let half = (std::f64::consts::PI as f32 as f64 * DEGREES_PER_RADIAN) as f32;
        for r in [-180.0_f32, -179.0, 0.0, 179.0, 180.0, 270.0] {
            for p in [-80.0_f32, 0.0, 45.0] {
                let roll = Quat::from_yaw_pitch_roll(40.0, p, r).roll();
                assert!(roll.abs() <= half, "{p} {r}: {roll}");
            }
        }
        assert!((Quat::from_yaw_pitch_roll(0.0, 0.0, 270.0).roll() + 90.0).abs() < 1e-2);
    }

    /// 0x004EE420 works on its own copy of the quaternion ([EBP+8]): the caller's is not changed.
    #[test]
    fn the_roll_leaves_the_quaternion_as_it_was() {
        let q = Quat::from_xyzw(0.1, 0.2, 0.3, 0.9).normalize();
        let before = q;
        let _ = q.roll();
        assert_eq!(q, before);
    }

    /// `Quaternion::FromTo` (0x004EDF80), its opposite case (0x004EE097-0x004EE104): from exactly +y a half turn about z,
    /// else about y; otherwise the turn takes `from` onto `to`.
    #[test]
    fn from_to_opposite_is_a_half_turn_about_z_from_y_else_about_y() {
        let xyzw = |q: Quat| [q.x, q.y, q.z, q.w];
        assert_eq!(
            xyzw(Quat::from_to(Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, -1.0, 0.0))),
            [0.0, 0.0, 1.0, 0.0]
        );
        assert_eq!(
            xyzw(Quat::from_to(Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.0, 0.0, -1.0))),
            [0.0, 1.0, 0.0, 0.0]
        );
        assert_eq!(
            xyzw(Quat::from_to(Vec3::new(0.0, 2.0, 0.0), Vec3::new(0.0, -1.0, 0.0))),
            [0.0, 1.0, 0.0, 0.0]
        );
        let turned = Quat::from_to(Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 3.0, 0.0)).rotate(Vec3::new(1.0, 0.0, 0.0));
        assert!(
            (turned.x).abs() < 1e-6 && (turned.y - 1.0).abs() < 1e-6 && turned.z.abs() < 1e-6,
            "{turned:?}"
        );
    }

    /// 0x004EE000, 0x004EE015: both vectors are made unit by `Vector3::NormalizedOrXAxis` (0x004EDE50) first, so a vector's
    /// length does not matter and a zero vector is +x.
    #[test]
    fn from_to_normalizes_both_vectors_first_and_a_zero_one_is_x() {
        assert_eq!(
            Quat::from_to(Vec3::new(0.0, 0.0, 3.0), Vec3::new(4.0, 0.0, 0.0)),
            Quat::from_to(Vec3::Z, Vec3::X)
        );
        assert_eq!(Quat::from_to(Vec3::ZERO, Vec3::Y), Quat::from_to(Vec3::X, Vec3::Y));
        assert_eq!(Quat::from_to(Vec3::Y, Vec3::ZERO), Quat::from_to(Vec3::Y, Vec3::X));
        // A zero `from` is +x, so against -x the two are opposite, and being no UnitY, the half turn is about +y.
        assert_eq!(
            Quat::from_to(Vec3::ZERO, Vec3::new(-1.0, 0.0, 0.0)),
            Quat::from_xyzw(0.0, 1.0, 0.0, 0.0)
        );
    }

    /// 0x004EE105-0x004EE1F6: off the opposite case, (from x to) / sqrt(2(dot + 1)) and w = sqrt(2(dot + 1)) / 2, a unit
    /// turn with w not negative that takes the unit `from` onto the unit `to`.
    #[test]
    fn from_to_is_the_shortest_arc_taking_from_onto_to() {
        for (from, to) in [
            (Vec3::new(1.0, 2.0, 3.0), Vec3::new(-2.0, 0.5, 1.0)),
            (Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.3, -0.4, 0.8)),
            (Vec3::new(-1.0, 0.2, 0.0), Vec3::new(0.9, 0.1, -0.5)),
        ] {
            let q = Quat::from_to(from, to);
            let (f, t) = (from.normalized_or_x_axis(), to.normalized_or_x_axis());
            let turned = q.rotate(f);
            assert!((turned - t).length() < 1e-5, "{from:?} {to:?}: {turned:?}");
            assert!((q.dot(q) - 1.0).abs() < 1e-5, "unit: {q:?}");
            let d = f64::from(f.dot(t));
            let scale = (2.0 * (d + 1.0)).sqrt();
            assert!((f64::from(q.w) - scale / 2.0).abs() < 1e-6, "w: {q:?}");
            let cross = f.cross(t);
            for (got, c) in [(q.x, cross.x), (q.y, cross.y), (q.z, cross.z)] {
                assert!((f64::from(got) - f64::from(c) / scale).abs() < 1e-6, "{q:?}");
            }
        }
    }

    /// 0x004EE142-0x004EE16C: the cross is (fy tz - ty fz, fz tx - fx tz, ty fx - fy tx), so +x onto +y is a quarter turn
    /// counter-clockwise about +z, not about -z.
    #[test]
    fn from_to_x_onto_y_is_a_quarter_turn_about_plus_z() {
        let q = Quat::from_to(Vec3::X, Vec3::Y);
        let half = std::f32::consts::FRAC_1_SQRT_2;
        assert_eq!((q.x, q.y), (0.0, 0.0));
        assert!((q.z - half).abs() < 1e-6 && (q.w - half).abs() < 1e-6, "{q:?}");
        let q = Quat::from_to(Vec3::Y, Vec3::Z);
        assert!(
            (q.x - half).abs() < 1e-6 && q.y == 0.0 && q.z == 0.0,
            "+y onto +z is about +x: {q:?}"
        );
    }

    /// 0x004EE105: the same direction is dot 1, f 4, a zero cross: the identity, to the bit where both are unit exactly.
    #[test]
    fn from_to_the_same_direction_is_the_identity() {
        assert_eq!(Quat::from_to(Vec3::Z, Vec3::new(0.0, 0.0, 5.0)), Quat::IDENTITY);
        assert_eq!(Quat::from_to(Vec3::X, Vec3::X), Quat::IDENTITY);
        assert!(close(
            Quat::from_to(Vec3::new(1.0, 2.0, 3.0), Vec3::new(2.0, 4.0, 6.0)),
            Quat::IDENTITY
        ));
    }

    /// 0x004EE069-0x004EE095: within `FROM_TO_OPPOSITE_TOLERANCE` of `FROM_TO_OPPOSITE_DOT` the two are opposite and the
    /// result is a fixed half turn; a dot further off -1 is turned onto as usual.
    #[test]
    fn from_to_is_opposite_only_within_the_tolerance_of_minus_one() {
        assert_eq!(FROM_TO_OPPOSITE_DOT, -1.0);
        assert_eq!(FROM_TO_OPPOSITE_TOLERANCE, 1e-6);
        // dot about -1 + 5e-9: within the tolerance, so the half turn about +y, not a turn onto `to`.
        assert_eq!(
            Quat::from_to(Vec3::X, Vec3::new(-1.0, 1e-4, 0.0)),
            Quat::from_xyzw(0.0, 1.0, 0.0, 0.0)
        );
        // dot about -1 + 5e-5: outside it, so a turn about +z, not the fixed half turn about +y. So near -1 the dot stored
        // as a float (0x004EE061) leaves f = 2(dot + 1) only a few good bits, so this turn is not checked onto `to`.
        let q = Quat::from_to(Vec3::X, Vec3::new(-1.0, 0.01, 0.0));
        assert!(q.z > 0.9 && q.x == 0.0 && q.y == 0.0, "{q:?}");
        // dot about -0.995: a turn about +z that takes +x onto `to`.
        let to = Vec3::new(-1.0, 0.1, 0.0);
        let q = Quat::from_to(Vec3::X, to);
        assert!(q.z > 0.9 && q.x == 0.0 && q.y == 0.0, "{q:?}");
        assert!((q.rotate(Vec3::X) - to.normalized_or_x_axis()).length() < 1e-4);
    }

    /// 0x004EE0CF: `Vector3::Equals` (0x004D4EB0) against `UnitY` compares floats, so a -0 x is still +y: the half turn about
    /// +z.
    #[test]
    fn from_to_opposite_from_minus_zero_y_is_still_unit_y() {
        assert_eq!(
            Quat::from_to(Vec3::new(-0.0, 1.0, 0.0), Vec3::new(0.0, -1.0, 0.0)),
            Quat::from_xyzw(0.0, 0.0, 1.0, 0.0)
        );
    }

    fn near(a: Quat, b: Quat, tolerance: f32) -> bool {
        [a.x - b.x, a.y - b.y, a.z - b.z, a.w - b.w]
            .iter()
            .all(|d| d.abs() < tolerance)
    }

    /// 0x004CBC40: (axis sin(a/2), cos(a/2)), the axis as given: one of length 2 gives a quaternion that is not unit.
    #[test]
    fn from_axis_angle_scales_the_axis_as_given() {
        let q = Quat::from_axis_angle(Vec3::Z, std::f32::consts::FRAC_PI_2);
        assert!(near(
            q,
            Quat::from_xyzw(
                0.0,
                0.0,
                std::f32::consts::FRAC_1_SQRT_2,
                std::f32::consts::FRAC_1_SQRT_2
            ),
            1e-7
        ));
        let long = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 2.0), std::f32::consts::FRAC_PI_2);
        assert!(
            (long.z - 2.0 * q.z).abs() < 1e-6 && long.w == q.w,
            "the axis is not normalised"
        );
        assert_eq!(Quat::from_axis_angle(Vec3::X, 0.0), Quat::IDENTITY);
    }

    /// 0x004CBC40: (x, y, z) is the axis times the sine of the half angle.
    #[test]
    fn from_axis_angle_vector_part_is_the_axis_times_the_half_sine() {
        let axis = Vec3::new(0.6, 0.0, -0.8);
        let q = Quat::from_axis_angle(axis, 1.0);
        let s = 0.5f32.sin();
        assert!(
            (q.x - 0.6 * s).abs() < 1e-6 && q.y == 0.0 && (q.z + 0.8 * s).abs() < 1e-6,
            "{q:?}"
        );
        let quarter = Quat::from_axis_angle(Vec3::Z, std::f32::consts::FRAC_PI_2);
        assert!((quarter.z - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-7 && quarter.x == 0.0 && quarter.y == 0.0);
    }

    /// 0x004CBC40: w is the cosine of the angle halved by the double at 0x00AE70F8, in radians.
    #[test]
    fn from_axis_angle_w_is_the_cosine_of_the_half_angle() {
        for angle in [0.0f32, 0.5, 1.0, 2.0, -3.0, std::f32::consts::PI] {
            let q = Quat::from_axis_angle(Vec3::new(0.3, -0.4, 0.5), angle);
            assert_eq!(q.w, (f64::from(angle) * HALF_ANGLE).cos() as f32, "{angle}");
        }
        assert!(Quat::from_axis_angle(Vec3::Z, std::f32::consts::PI).w.abs() < 1e-7);
    }

    /// 0x004CBC40: the sine and cosine each stored as a float (0x004CBC6D, 0x004CBC73) and each axis component times the
    /// float sine rounded once (0x004CBC8C, 0x004CBC93, 0x004CBC99), to the bit.
    #[test]
    fn from_axis_angle_rounds_the_sine_before_scaling_the_axis() {
        let (axis, angle) = (Vec3::new(0.3, -0.7, 1.9), 1.3f32);
        let (s, c) = (f64::from(angle) * HALF_ANGLE).sin_cos();
        let (s, c) = (s as f32, c as f32);
        let q = Quat::from_axis_angle(axis, angle);
        assert_eq!(
            q.to_array().map(f32::to_bits),
            [s * axis.x, s * axis.y, s * axis.z, c].map(f32::to_bits)
        );
    }

    /// 0x004CBC40 with `RotateVector` (0x004CB6D0): a positive angle about +Z turns +X towards +Y, right-handed.
    #[test]
    fn from_axis_angle_turns_right_handed() {
        let q = Quat::from_axis_angle(Vec3::Z, 0.5);
        let turned = q.rotate(Vec3::X);
        assert!(
            (turned - Vec3::new(0.5f32.cos(), 0.5f32.sin(), 0.0)).length() < 1e-6,
            "{turned:?}"
        );
        let turned = Quat::from_axis_angle(Vec3::X, std::f32::consts::FRAC_PI_2).rotate(Vec3::Y);
        assert!((turned - Vec3::Z).length() < 1e-6, "{turned:?}");
    }

    /// 0x004CB640: the right operand's turn first; a quarter turn about z after one about x is not the other order.
    #[test]
    fn multiply_applies_the_right_operand_first() {
        let quarter = std::f32::consts::FRAC_PI_2;
        let (about_z, about_x) = (Quat::from_rotation_z(quarter), Quat::from_rotation_x(quarter));
        let v = Vec3::Y;
        let both = (about_z * about_x).rotate(v);
        let one_by_one = about_z.rotate(about_x.rotate(v));
        assert!((both - one_by_one).length() < 1e-6);
        assert!(((about_x * about_z).rotate(v) - both).length() > 0.5);
    }

    /// 0x004CB640: the identity on either side gives the other operand, to the bit.
    #[test]
    fn multiply_by_the_identity_is_the_other_operand() {
        let q = Quat::from_xyzw(0.1, -0.7, 0.3, 0.64);
        assert_eq!(Quat::IDENTITY * q, q);
        assert_eq!(q * Quat::IDENTITY, q);
    }

    /// 0x004CB640 is the Hamilton product: i j = k, j i = -k, j k = i, k i = j, i i = -1.
    #[test]
    fn multiply_is_the_hamilton_product() {
        let (i, j, k) = (
            Quat::from_xyzw(1.0, 0.0, 0.0, 0.0),
            Quat::from_xyzw(0.0, 1.0, 0.0, 0.0),
            Quat::from_xyzw(0.0, 0.0, 1.0, 0.0),
        );
        assert_eq!(i * j, k);
        assert_eq!(j * i, Quat::from_xyzw(0.0, 0.0, -1.0, 0.0));
        assert_eq!(j * k, i);
        assert_eq!(k * i, j);
        assert_eq!(i * i, Quat::from_xyzw(0.0, 0.0, 0.0, -1.0));
        let (a, b) = (Quat::from_xyzw(1.0, 2.0, 3.0, 4.0), Quat::from_xyzw(5.0, 6.0, 7.0, 8.0));
        assert_eq!(a * b, Quat::from_xyzw(24.0, 48.0, 48.0, -6.0));
    }

    /// 0x004CB640: each component's four products summed in the disassembly's order (stores at 0x004CB668, 0x004CB686,
    /// 0x004CB6A5, 0x004CB6C4), every product and sum a float's, to the bit.
    #[test]
    fn multiply_sums_floats_in_the_exes_order() {
        for (a, b) in [
            (
                Quat::from_xyzw(0.1, -0.7, 0.3, 0.64),
                Quat::from_xyzw(-0.45, 0.2, 0.81, 0.3),
            ),
            (
                Quat::from_xyzw(0.377, 0.513, -0.291, 0.715),
                Quat::from_xyzw(0.623, -0.119, 0.457, 0.624),
            ),
        ] {
            let [x, y, z, w] = a.to_array();
            let [rx, ry, rz, rw] = b.to_array();
            assert_eq!(
                (a * b).to_array().map(f32::to_bits),
                [
                    (((x * rw + rx * w) + y * rz) - z * ry).to_bits(),
                    (((ry * w - rz * x) + y * rw) + z * rx).to_bits(),
                    (((rz * w + ry * x) - y * rx) + z * rw).to_bits(),
                    (((w * rw - x * rx) - ry * y) - z * rz).to_bits(),
                ]
            );
        }
    }

    /// 0x004CB640 with `Conjugate` (0x004CBCB0), as `GetStageLocalOrientation` pairs them (0x007CF71D): a unit quaternion
    /// times its conjugate is no turn, to float tolerance.
    #[test]
    fn multiply_by_the_conjugate_is_no_turn() {
        let q = Quat::from_yaw_pitch_roll(40.0, -25.0, 10.0);
        assert!(close(q * q.conjugate(), Quat::IDENTITY));
        assert!(close(q.conjugate() * q, Quat::IDENTITY));
    }

    /// 0x004CB640 normalises nothing: the product's length is the product of the lengths.
    #[test]
    fn multiply_takes_the_quaternions_as_given() {
        assert_eq!(
            Quat::from_xyzw(0.0, 0.0, 0.0, 2.0) * Quat::from_xyzw(0.0, 0.0, 0.0, 3.0),
            Quat::from_xyzw(0.0, 0.0, 0.0, 6.0)
        );
        assert_eq!(
            Quat::from_xyzw(2.0, 0.0, 0.0, 0.0) * Quat::from_xyzw(0.0, 3.0, 0.0, 0.0),
            Quat::from_xyzw(0.0, 0.0, 6.0, 0.0)
        );
    }

    /// 0x004CB6D0: a unit quaternion turns right-handed, a quarter turn about +Z taking +X to +Y, and keeps the length.
    #[test]
    fn rotate_vector_turns_right_handed_and_keeps_the_length() {
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let quarter_z = Quat::from_xyzw(0.0, 0.0, s, s);
        let turned = quarter_z.rotate(Vec3::X);
        assert!((turned - Vec3::Y).length() < 1e-6, "{turned:?}");
        let turned = quarter_z.rotate(Vec3::Y);
        assert!((turned + Vec3::X).length() < 1e-6, "{turned:?}");
        let q = Quat::from_yaw_pitch_roll(40.0, -25.0, 10.0);
        let v = Vec3::new(0.3, -2.0, 1.5);
        assert!((q.rotate(v).length() - v.length()).abs() < 1e-5);
    }

    /// 0x004CB6D0: the identity's matrix is the identity, to the bit.
    #[test]
    fn rotate_vector_by_the_identity_is_the_vector() {
        let v = Vec3::new(0.3, -2.0, 1.5);
        assert_eq!(Quat::IDENTITY.rotate(v), v);
    }

    /// 0x004CB6D0: the products of two components each stored as a float (0x004CB6DB..0x004CB729), the rest in the x87's
    /// width, each row summed in the exe's order and stored as a float once (0x004CB76E, 0x004CB7A4, 0x004CB7E2).
    #[test]
    fn rotate_vector_is_the_matrix_rounded_once_in_the_exes_order() {
        let q = Quat::from_xyzw(0.1, -0.7, 0.3, 0.64);
        let v = Vec3::new(0.3, -2.0, 1.5);
        let p = |a: f32, b: f32| f64::from(a * b);
        let (xx, yy, zz) = (p(q.x, q.x), p(q.y, q.y), p(q.z, q.z));
        let (xy, xz, xw) = (p(q.y, q.x), p(q.z, q.x), p(q.w, q.x));
        let (yz, yw, zw) = (p(q.z, q.y), p(q.w, q.y), p(q.z, q.w));
        let (vx, vy, vz) = (f64::from(v.x), f64::from(v.y), f64::from(v.z));
        let x = ((1.0 - (yy + zz) * 2.0) * vx + (xy - zw) * 2.0 * vy + (yw + xz) * 2.0 * vz) as f32;
        let y = ((1.0 - (xx + zz) * 2.0) * vy + (xy + zw) * 2.0 * vx + (yz - xw) * 2.0 * vz) as f32;
        let z = ((xz - yw) * 2.0 * vx + (yz + xw) * 2.0 * vy + (1.0 - (xx + yy) * 2.0) * vz) as f32;
        let r = q.rotate(v);
        assert_eq!(
            [r.x.to_bits(), r.y.to_bits(), r.z.to_bits()],
            [x.to_bits(), y.to_bits(), z.to_bits()]
        );
    }

    /// 0x004CB6D0: the unit axes turned are the matrix's columns, the ones `GetXAxis`, `GetYAxis` and `GetZAxis` give
    /// (0x004CBCE0, 0x004CBD30, 0x004CBD80).
    #[test]
    fn rotate_vector_of_the_unit_axes_gives_the_quaternions_axes() {
        let unit = Quat::from_yaw_pitch_roll(40.0, -25.0, 10.0);
        assert!((unit.rotate(Vec3::X) - unit.x_axis()).length() < 1e-6);
        assert!((unit.rotate(Vec3::Y) - unit.y_axis()).length() < 1e-6);
        assert!((unit.rotate(Vec3::Z) - unit.z_axis()).length() < 1e-6);
    }

    /// 0x004CB6D0 does not normalise: w alone never enters the diagonal, and a long x scales 1 - 2x² into y.
    #[test]
    fn rotate_vector_takes_the_quaternion_as_given() {
        let v = Vec3::new(0.3, -2.0, 1.5);
        assert_eq!(Quat::from_xyzw(0.0, 0.0, 0.0, 2.0).rotate(v), v);
        assert_eq!(
            Quat::from_xyzw(2.0, 0.0, 0.0, 0.0).rotate(Vec3::Y),
            Vec3::new(0.0, -7.0, 0.0)
        );
        assert_eq!(
            Quat::from_xyzw(0.0, 0.0, 2.0, 0.0).rotate(Vec3::X),
            Vec3::new(-7.0, 0.0, 0.0)
        );
    }

    /// 0x004CB6D0: every term a product of two components, so q and -q turn alike, to the bit.
    #[test]
    fn rotate_vector_by_the_negated_quaternion_is_the_same() {
        let q = Quat::from_xyzw(0.1, -0.7, 0.3, 0.64);
        let minus = Quat::from_xyzw(-q.x, -q.y, -q.z, -q.w);
        let v = Vec3::new(0.3, -2.0, 1.5);
        assert_eq!(q.rotate(v), minus.rotate(v));
    }

    /// 0x004CB6D0 with `Conjugate` (0x004CBCB0): the conjugate of a unit quaternion turns back.
    #[test]
    fn rotate_vector_by_the_conjugate_turns_back() {
        let q = Quat::from_yaw_pitch_roll(40.0, -25.0, 10.0);
        let v = Vec3::new(0.3, -2.0, 1.5);
        assert!((q.conjugate().rotate(q.rotate(v)) - v).length() < 1e-5);
    }

    /// 0x004CBCB0: x, y and z negated, w kept.
    #[test]
    fn conjugate_negates_the_vector_part() {
        assert_eq!(
            Quat::from_xyzw(1.0, -2.0, 3.0, 4.0).conjugate(),
            Quat::from_xyzw(-1.0, 2.0, -3.0, 4.0)
        );
    }

    /// 0x004CB3E0 and 0x004CB930 over a slerp's range: the exe's polynomials, near the true sine and angle but not equal.
    #[test]
    fn the_fast_sine_and_arctangent_are_the_exes_polynomials() {
        assert_eq!(
            FAST_ATAN_QUARTER_TURN.to_bits(),
            u32::from_le_bytes([0xD0, 0x0F, 0xC9, 0x3F])
        );
        for x in [0.0f32, 0.1, 0.5, 1.0, 1.5] {
            assert!((fast_sin(x) - x.sin()).abs() < 2e-6, "sin {x}");
        }
        assert_eq!(fast_sin(0.0), 0.0);
        for (y, x) in [(0.0f32, 1.0f32), (0.3, 0.9), (0.7, 0.7), (0.9, 0.3), (1.0, 0.0)] {
            assert!((fast_atan2(y, x) - y.atan2(x)).abs() < 5e-6, "atan2 {y} {x}");
        }
        assert_eq!(fast_atan2(0.0, 1.0), 0.0);
        assert_eq!(
            fast_atan2(1.0, 0.0),
            FAST_ATAN_QUARTER_TURN,
            "the exe's quarter turn, under pi / 2"
        );
    }

    /// 0x004CBAA0: far apart, the weights are the sines' and the result follows the arc.
    #[test]
    fn slerp_follows_the_arc_between_two_turns() {
        let (a, b) = (Quat::from_rotation_z(0.2), Quat::from_rotation_z(1.4));
        for t in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
            let want = Quat::from_rotation_z(0.2 + 1.2 * t);
            assert!(near(a.slerp(b, t), want, 1e-5), "t {t}");
        }
        let mid = a.slerp(b, 0.5);
        assert!((mid.dot(mid) - 1.0).abs() < 1e-5);
    }

    /// 0x004CBBB5: a negative dot negates the end's weight, so the mix goes the short way and ends at -end.
    #[test]
    fn slerp_goes_the_short_way_round() {
        let a = Quat::from_rotation_z(0.2);
        let b = Quat::from_rotation_z(1.4);
        let minus_b = Quat::from_xyzw(-b.x, -b.y, -b.z, -b.w);
        assert!(a.dot(minus_b) < 0.0);
        for t in [0.0f32, 0.3, 1.0] {
            assert!(near(a.slerp(minus_b, t), a.slerp(b, t), 1e-6), "t {t}");
        }
    }

    /// 0x004CBAE9: with 1 - |dot| at or under 1e-6 the weights are 1 - t and t, and the result is left as the straight
    /// line gives it, not made unit: two equal quaternions of length 2 mix to length 2.
    #[test]
    fn slerp_of_near_quaternions_is_a_straight_line_left_unnormalised() {
        let a = Quat::from_rotation_z(0.5);
        let mix = |c: f32| (f64::from(c) * 0.25 + 0.75 * f64::from(c)) as f32;
        assert_eq!(
            a.slerp(a, 0.25),
            Quat::from_xyzw(mix(a.x), mix(a.y), mix(a.z), mix(a.w))
        );
        let long = Quat::from_xyzw(0.0, 0.0, 0.0, 2.0);
        assert_eq!(
            long.slerp(long, 0.5),
            long,
            "the identity is not put back and the length not made 1"
        );
        let nan = Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0);
        let mixed = a.slerp(nan, 0.5);
        assert!(mixed.x.is_nan(), "the NaN component stays");
        assert_eq!(
            mixed.w,
            -0.5 * nan.w + a.w * 0.5,
            "a dot that does not compare takes the straight line, its end negated"
        );
    }

    /// `Quaternion::Yaw` 0x004EE310 as the exe computes it: each atan2 argument kept wide and rounded to a float once
    /// (0x004EE32C, 0x004EE346), the atan2 rounded to a float (0x004EE353), times the double at 0x00AF0E50 rounded again.
    fn exe_yaw(q: Quat) -> f32 {
        let [x, y, z, w] = [q.x, q.y, q.z, q.w].map(f64::from);
        let across = ((x * y - w * z) * -2.0) as f32;
        let along = (1.0 - (x * x + z * z) * 2.0) as f32;
        let radians = f64::from(across).atan2(f64::from(along)) as f32;
        (f64::from(radians) * DEGREES_PER_RADIAN) as f32
    }

    /// 0x004EE310: the identity has no yaw.
    #[test]
    fn the_identity_has_no_yaw() {
        assert_eq!(Quat::IDENTITY.yaw(), 0.0);
    }

    /// 0x004EE310: a turn about +z alone is its own yaw in degrees, counterclockwise positive.
    #[test]
    fn a_turn_about_z_alone_is_its_yaw() {
        for a in [90.0_f32, -90.0, 30.0, -150.0, 179.0] {
            let q = Quat::from_rotation_z(degrees_to_radians(a));
            assert!((q.yaw() - a).abs() < 1e-3, "{a}: {}", q.yaw());
        }
    }

    /// 0x004EE310: atan2(-2(xy - wz), 1 - 2(x² + z²)) times [`DEGREES_PER_RADIAN`], with the exe's roundings.
    #[test]
    fn the_yaw_rounds_each_argument_once_then_the_atan2_then_the_degrees() {
        for q in [
            Quat::from_xyzw(0.3, -0.2, 0.5, 0.78).normalize(),
            Quat::from_xyzw(0.1, 0.7, -0.3, 0.2).normalize(),
            Quat::from_xyzw(-0.61, 0.13, 0.37, -0.44),
            Quat::from_yaw_pitch_roll(33.3, -12.7, 81.9),
        ] {
            assert_eq!(q.yaw(), exe_yaw(q), "{q:?}");
        }
    }

    /// 0x004EE310 keeps xy and wz wide until their difference times -2.0 is stored (0x004EE32C), where `GetYAxis`
    /// (0x004CBD30) has float products. With e = 1 + 2^-12 and (x, y, z, w) = (e/64, e, 1/64, 1), xy is
    /// (1 + 2^-11 + 2^-24)/64, whose last bit a float product drops: the exe's argument is -(2^-16 + 2^-29), the float
    /// reading's -2^-16. The other argument is 1 - 2^-10 - 2^-22 either way.
    #[test]
    fn the_yaw_keeps_the_products_wide_until_each_argument_is_stored() {
        let e = 1.0_f32 + 1.0 / 4096.0;
        let q = Quat::from_xyzw(e / 64.0, e, 1.0 / 64.0, 1.0);
        let across = -(2.0_f32.powi(-16) + 2.0_f32.powi(-29));
        let along = 1.0_f32 - 2.0_f32.powi(-10) - 2.0_f32.powi(-22);
        let radians = f64::from(across).atan2(f64::from(along)) as f32;
        assert_eq!(q.yaw(), (f64::from(radians) * DEGREES_PER_RADIAN) as f32);
        let narrow = f64::from(-(2.0_f32.powi(-16))).atan2(f64::from(along)) as f32;
        assert_ne!(
            q.yaw(),
            (f64::from(narrow) * DEGREES_PER_RADIAN) as f32,
            "not the yaw of float products"
        );
    }

    /// 0x004EE310 does not normalize: (0, 0, 1, 1) reads atan2(2, -1), not the 90 degrees of its unit form.
    #[test]
    fn the_yaw_is_taken_of_the_quaternion_as_given() {
        let raw = Quat::from_xyzw(0.0, 0.0, 1.0, 1.0);
        let radians = 2.0f64.atan2(-1.0) as f32;
        assert_eq!(raw.yaw(), (f64::from(radians) * DEGREES_PER_RADIAN) as f32);
        assert!((raw.normalize().yaw() - 90.0).abs() < 1e-3);
    }

    /// 0x004EE310 reads the bearing of the turned +y: a pitch inside a quarter turn and any roll after the yaw
    /// (`FromYawPitchRoll` 0x004EE200) leave it.
    #[test]
    fn a_pitch_and_a_roll_after_the_yaw_leave_it() {
        for (yaw, pitch, roll) in [(30.0, 20.0, 10.0), (-150.0, -60.0, 75.0), (100.0, 85.0, -120.0)] {
            let q = Quat::from_yaw_pitch_roll(yaw, pitch, roll);
            assert!((q.yaw() - yaw).abs() < 1e-2, "{yaw} {pitch} {roll}: {}", q.yaw());
        }
    }

    /// 0x004EE310: a half turn about +z gives xy - wz = +0, times -2.0 (0x00AF2660) a -0, so atan2(-0, -1) is -180 degrees.
    #[test]
    fn a_half_turn_about_z_is_minus_a_half_turn() {
        let half = (std::f64::consts::PI as f32 as f64 * DEGREES_PER_RADIAN) as f32;
        assert_eq!(Quat::from_xyzw(0.0, 0.0, 1.0, 0.0).yaw(), -half);
    }

    /// `Quaternion::Pitch` 0x004EE370 as the exe computes it, from the turned +y (`GetYAxis` 0x004CBD30): y*y and x*x each
    /// stored as a float (0x004EE3CF, 0x004EE3DD), their sum (0x004EE3E5) and its root (0x004EE3F2) too, atan2 of the double
    /// z and that root rounded to a float (0x004EE403), times the double at 0x00AF0E50 rounded again (0x004EE411).
    fn exe_pitch(q: Quat) -> f32 {
        let axis = q.y_axis();
        let yy = axis.y * axis.y;
        let xx = axis.x * axis.x;
        let root = f64::from(yy + xx).sqrt() as f32;
        let radians = f64::from(axis.z).atan2(f64::from(root)) as f32;
        (f64::from(radians) * DEGREES_PER_RADIAN) as f32
    }

    /// 0x004EE370: the identity's +y is (0, 1, 0), so its pitch is atan2(0, 1), none.
    #[test]
    fn the_identity_has_no_pitch() {
        assert_eq!(Quat::IDENTITY.pitch(), 0.0);
    }

    /// 0x004EE370: a turn about +x alone inside a quarter turn is its own pitch in degrees, +y tilting up toward +z positive.
    #[test]
    fn a_turn_about_x_alone_is_its_pitch() {
        for a in [30.0_f32, -30.0, 60.0, -75.0, 89.0] {
            let q = Quat::from_rotation_x(degrees_to_radians(a));
            assert!((q.pitch() - a).abs() < 1e-3, "{a}: {}", q.pitch());
        }
    }

    /// 0x004EE370: a turn about +z alone keeps +y in the xy plane, so it has no pitch.
    #[test]
    fn a_turn_about_z_alone_has_no_pitch() {
        for a in [90.0_f32, -45.0, 150.0, -179.0] {
            let q = Quat::from_rotation_z(degrees_to_radians(a));
            assert!(q.pitch().abs() < 1e-4, "{a}: {}", q.pitch());
        }
    }

    /// 0x004EE370 does not normalize: it reads the elevation of `GetYAxis`'s (0x004CBD30) axis as given. (1, 0, 0, 1) turns
    /// +y to (0, -1, 2), atan2(2, 1), not the 90 degrees of its unit form.
    #[test]
    fn the_pitch_is_the_elevation_of_the_y_axis_of_the_quaternion_as_given() {
        let raw = Quat::from_xyzw(1.0, 0.0, 0.0, 1.0);
        assert_eq!(raw.y_axis(), Vec3::new(0.0, -1.0, 2.0));
        let radians = 2.0f64.atan2(1.0) as f32;
        assert_eq!(raw.pitch(), (f64::from(radians) * DEGREES_PER_RADIAN) as f32);
        assert!((raw.normalize().pitch() - 90.0).abs() < 1e-3);
        for q in [
            Quat::from_xyzw(0.3, -0.2, 0.5, 0.78),
            Quat::from_xyzw(-0.61, 0.13, 0.37, -0.44),
        ] {
            let axis = q.y_axis();
            let expected = f64::from(axis.z).atan2(f64::from(axis.x).hypot(f64::from(axis.y))) * DEGREES_PER_RADIAN;
            assert!((f64::from(q.pitch()) - expected).abs() < 1e-3, "{q:?}");
        }
    }

    /// 0x004EE370: each square, their sum and its root are floats, the atan2 rounded to a float, then times
    /// [`DEGREES_PER_RADIAN`] rounded again.
    #[test]
    fn the_pitch_rounds_the_squares_the_sum_the_root_the_atan2_and_the_degrees() {
        for q in [
            Quat::from_xyzw(0.3, -0.2, 0.5, 0.78).normalize(),
            Quat::from_xyzw(0.1, 0.7, -0.3, 0.2).normalize(),
            Quat::from_xyzw(-0.61, 0.13, 0.37, -0.44),
            Quat::from_yaw_pitch_roll(33.3, -12.7, 81.9),
            Quat::from_yaw_pitch_roll(-140.0, 47.1, -5.5),
        ] {
            assert_eq!(q.pitch(), exe_pitch(q), "{q:?}");
        }
    }

    /// 0x004EE370: the root under the atan2 is never negative, so the pitch stays within a quarter turn either way; a turn
    /// about +x past it reads as its supplement.
    #[test]
    fn the_pitch_stays_within_a_quarter_turn() {
        let q = Quat::from_rotation_x(degrees_to_radians(120.0));
        assert!((q.pitch() - 60.0).abs() < 1e-3, "{}", q.pitch());
        let q = Quat::from_rotation_x(degrees_to_radians(-150.0));
        assert!((q.pitch() + 30.0).abs() < 1e-3, "{}", q.pitch());
        for (yaw, pitch, roll) in [(10.0, 170.0, 20.0), (-80.0, -100.0, 45.0)] {
            let p = Quat::from_yaw_pitch_roll(yaw, pitch, roll).pitch();
            assert!((-90.0..=90.0).contains(&p), "{yaw} {pitch} {roll}: {p}");
        }
    }

    /// 0x004EE370 reads the elevation of the turned +y, so a yaw before it and a roll after it (`FromYawPitchRoll`
    /// 0x004EE200) leave it: the pitch inside a quarter turn comes back.
    #[test]
    fn a_yaw_before_and_a_roll_after_leave_the_pitch() {
        for (yaw, pitch, roll) in [(30.0, 20.0, 10.0), (-150.0, -60.0, 75.0), (100.0, 85.0, -120.0)] {
            let q = Quat::from_yaw_pitch_roll(yaw, pitch, roll);
            assert!((q.pitch() - pitch).abs() < 1e-2, "{yaw} {pitch} {roll}: {}", q.pitch());
        }
    }

    /// `Quaternion::GetYAxis` 0x004CBD30 as the exe computes it, in its order, every step a float's (the game thread's x87
    /// at single precision).
    fn exe_y_axis(q: Quat) -> Vec3 {
        let Quat { x, y, z, w } = q;
        let zz = z * z;
        let xx = x * x;
        Vec3::new((x * y - w * z) * 2.0, 1.0 - (zz + xx) * 2.0, (x * w + z * y) * 2.0)
    }

    fn bits(v: Vec3) -> [u32; 3] {
        [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()]
    }

    /// 0x004CBD30-0x004CBD4B: x*y and w*z each a float, their difference a float, doubled. With e = 1 + 2^-12,
    /// (e/64)*e = (1 + 2^-11 + 2^-24)/64 loses its last bit, so the x is 2^-16, not 2^-16 + 2^-29.
    #[test]
    fn the_y_axis_x_is_twice_xy_less_wz_in_floats() {
        let e = 1.0_f32 + 1.0 / 4096.0;
        let q = Quat::from_xyzw(e / 64.0, e, 1.0 / 64.0, 1.0);
        assert_eq!(q.y_axis().x, 2.0_f32.powi(-16));
        assert_eq!(q.y_axis().x.to_bits(), exe_y_axis(q).x.to_bits());
    }

    /// 0x004CBD4D-0x004CBD60: 1 - (z² + x²)*2, each step a float. With z = 1 + 2^-12, z² = 1 + 2^-11 + 2^-24 drops its
    /// last bit, so the y is -(1 + 2^-10 + 2^-11), not -(1 + 2^-10 + 2^-11 + 2^-23).
    #[test]
    fn the_y_axis_y_is_one_less_twice_x2_plus_z2_in_floats() {
        let e = 1.0_f32 + 1.0 / 4096.0;
        let q = Quat::from_xyzw(1.0 / 64.0, 0.0, e, 1.0);
        assert_eq!(q.y_axis().y, -(1.0 + 2.0_f32.powi(-10) + 2.0_f32.powi(-11)));
        assert_eq!(q.y_axis().y.to_bits(), exe_y_axis(q).y.to_bits());
    }

    /// 0x004CBD63-0x004CBD72: (x*w + z*y)*2, each step a float. With x = w = 1 + 2^-12 and z = 2^-24, y = 1, x*w rounds to
    /// 1 + 2^-11 and adding 2^-24 is a tie to even that keeps it, so the z is 2 + 2^-10, not 2 + 2^-10 + 2^-22.
    #[test]
    fn the_y_axis_z_is_twice_xw_plus_zy_in_floats() {
        let e = 1.0_f32 + 1.0 / 4096.0;
        let q = Quat::from_xyzw(e, 1.0, 2.0_f32.powi(-24), e);
        assert_eq!(q.y_axis().z, 2.0 + 2.0_f32.powi(-10));
        assert_eq!(q.y_axis().z.to_bits(), exe_y_axis(q).z.to_bits());
    }

    /// 0x004CBD30 takes the quaternion as given: (1, 0, 0, 1) gives (0, -1, 2), of length sqrt(5), and a long w alone
    /// changes nothing on the diagonal.
    #[test]
    fn the_y_axis_does_not_normalize() {
        let raw = Quat::from_xyzw(1.0, 0.0, 0.0, 1.0);
        assert_eq!(bits(raw.y_axis()), bits(Vec3::new(0.0, -1.0, 2.0)));
        assert_eq!(
            bits(Quat::from_xyzw(0.0, 0.0, 0.0, 5.0).y_axis()),
            bits(Vec3::new(0.0, 1.0, 0.0))
        );
        for q in [
            Quat::from_xyzw(0.3, -0.2, 0.5, 0.78),
            Quat::from_xyzw(-0.61, 0.13, 0.37, -0.44),
            Quat::from_xyzw(2.0, -1.5, 0.25, 3.0),
        ] {
            assert_eq!(bits(q.y_axis()), bits(exe_y_axis(q)), "{q:?}");
        }
    }

    /// 0x004CBD30 of a unit quaternion is +y turned by it; the identity's is +y itself.
    #[test]
    fn the_y_axis_of_a_unit_quaternion_is_y_turned() {
        assert_eq!(bits(Quat::from_xyzw(0.0, 0.0, 0.0, 1.0).y_axis()), bits(Vec3::Y));
        for (yaw, pitch, roll) in [(40.0, -25.0, 10.0), (-150.0, 60.0, 75.0), (90.0, 0.0, 0.0)] {
            let q = Quat::from_yaw_pitch_roll(yaw, pitch, roll);
            assert!((q.y_axis() - q.rotate(Vec3::Y)).length() < 1e-6, "{yaw} {pitch} {roll}");
        }
        // In radians: `degrees_to_radians` scales by the exe's RADIANS_PER_DEGREE, not pi / 180, and 90 of its degrees
        // miss a quarter turn by about 1.2e-6.
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        assert!((quarter.y_axis() - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-6);
    }

    /// 0x004CBD30 tests nothing: a NaN component is NaN in every output component that reads it. A NaN w reaches x and
    /// z (w*z, x*w) but not y.
    #[test]
    fn the_y_axis_carries_a_nan() {
        let a = Quat::from_xyzw(0.0, 0.0, 0.0, f32::NAN).y_axis();
        assert!(a.x.is_nan() && a.z.is_nan());
        assert_eq!(a.y, 1.0);
        let b = Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0).y_axis();
        assert!(b.x.is_nan() && b.y.is_nan() && b.z.is_nan());
    }
}
