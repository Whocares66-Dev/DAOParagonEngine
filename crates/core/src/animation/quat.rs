//! A unit quaternion as the creature rules need it (x, y, z, w; the game's right-handed, z-up space), with the Euler order
//! the exe measures a look in (yaw about z, then pitch about x, 0x004EE200). The app crate converts to and from Bevy's `Quat`
//! (`Quat::from_xyzw`, `to_array`), and a test there checks these against glam's.

use crate::math::angle::{DEGREES_PER_RADIAN, degrees_to_radians};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

pub type Vec3 = [f32; 3];

fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
/// The unit vector, zero for one too short to have a direction (glam's `normalize_or_zero`).
pub fn normalize_or_zero(a: Vec3) -> Vec3 {
    let l2 = dot(a, a);
    if l2.is_finite() && l2 > 1e-30 {
        let k = 1.0 / l2.sqrt();
        [a[0] * k, a[1] * k, a[2] * k]
    } else {
        [0.0; 3]
    }
}

/// The squared length a vector must pass to be normalised, else it is the X axis: the float at 0x00AF264C (1e-6).
pub const NORMALIZE_MIN_LENGTH_SQUARED: f32 = 1e-6;

/// `Vector3::NormalizedOrXAxis` (0x004EDE50): the vector made unit, (1, 0, 0) for one whose squared length (y² + x², then
/// z² added, on the x87 stack and stored as a float, 0x004EDE77) is [`NORMALIZE_MIN_LENGTH_SQUARED`] or under, a length of
/// 0.001 and under. The compare is 0x004EDE85 (`test ah, 0x41` then the `jp` at 0x004EDE8E): the vector is scaled on
/// greater and on a NaN, which so stays a NaN. The exe scales by `RSQRTSS` with a Newton step (0x004EDEE1-0x004EDF09),
/// the processor's estimate; the exact value is used here. The callers are `Quaternion::FromTo` 0x004EDF80 and
/// `UpdateTrail` 0x005B0F60.
pub fn normalized_or_x_axis(v: Vec3) -> Vec3 {
    let [x, y, z] = v.map(f64::from);
    let squared = ((y * y + x * x) + z * z) as f32;
    if squared <= NORMALIZE_MIN_LENGTH_SQUARED {
        return [1.0, 0.0, 0.0];
    }
    let k = squared.sqrt().recip();
    v.map(|c| k * c)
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

impl Quat {
    pub const IDENTITY: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    };

    pub const fn from_xyzw(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }

    pub fn from_axis_angle(axis: Vec3, angle: f32) -> Self {
        let (s, c) = (angle * 0.5).sin_cos();
        Self::from_xyzw(axis[0] * s, axis[1] * s, axis[2] * s, c)
    }

    pub fn from_rotation_x(angle: f32) -> Self {
        let (s, c) = (angle * 0.5).sin_cos();
        Self::from_xyzw(s, 0.0, 0.0, c)
    }

    pub fn from_rotation_y(angle: f32) -> Self {
        let (s, c) = (angle * 0.5).sin_cos();
        Self::from_xyzw(0.0, s, 0.0, c)
    }

    pub fn from_rotation_z(angle: f32) -> Self {
        let (s, c) = (angle * 0.5).sin_cos();
        Self::from_xyzw(0.0, 0.0, s, c)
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

    /// `Quaternion::Yaw` (0x004EE310), degrees: atan2(-2(xy - wz), 1 - 2(x² + z²)) (the double -2.0 at 0x00AF2660), the
    /// bearing of the turned +Y, as `Vector3::ToAngle` of `GetYAxis`.
    pub fn yaw(self) -> f32 {
        crate::math::angle::to_angle(crate::math::angle::y_axis(self.to_array()))
    }

    /// `Quaternion::Pitch` (0x004EE370), degrees: the elevation of the turned +Y (`GetYAxis` 0x004CBD30, then atan2(z,
    /// sqrt(x² + y²)) times the double at 0x00AF0E50, computed inline at 0x004EE3B7-0x004EE411 with the very roundings
    /// of `Vector3::Elevation` 0x004EE5A0, so it is that function's).
    pub fn pitch(self) -> f32 {
        crate::math::angle::elevation(crate::math::angle::y_axis(self.to_array()))
    }

    /// `Quaternion::Roll` (0x004EE420), degrees: the yaw taken off (`FromAxisAngle` 0x004CBC40 about +z by -yaw, multiplied
    /// on the left, `Multiply` 0x004CB640 at 0x004EE48B), then the pitch about +x the same way (0x004EE501), and the roll
    /// read from what is left's +X (`GetXAxis` 0x004CBCE0): atan2(-X.z, X.x) times the double at 0x00AF0E50.
    pub fn roll(self) -> f32 {
        let unyawed = Self::from_axis_angle([0.0, 0.0, 1.0], degrees_to_radians(-self.yaw())) * self;
        let level = Self::from_axis_angle([1.0, 0.0, 0.0], degrees_to_radians(-unyawed.pitch())) * unyawed;
        let Self { x, y, z, w } = level;
        let x_axis_x = 1.0 - (y * y + z * z) * 2.0;
        let x_axis_z = (x * z - y * w) * 2.0;
        let radians = f64::from(-x_axis_z).atan2(f64::from(x_axis_x)) as f32;
        (f64::from(radians) * DEGREES_PER_RADIAN) as f32
    }

    /// (x, y, z, w), as a save keeps it.
    pub fn to_array(self) -> [f32; 4] {
        [self.x, self.y, self.z, self.w]
    }

    /// The same turn from a yaw and a pitch in radians (the look-at's own measure): in the exe's degrees, `Quaternion::Yaw` and
    /// `Pitch` are degrees ([`DEGREES_PER_RADIAN`]), so the turn is `FromYawPitchRoll` of them with no roll.
    pub fn from_yaw_pitch(yaw: f32, pitch: f32) -> Self {
        let degrees = |radians: f32| (f64::from(radians) * DEGREES_PER_RADIAN) as f32;
        Self::from_yaw_pitch_roll(degrees(yaw), degrees(pitch), 0.0)
    }

    /// The least rotation taking the unit `from` to the unit `to` (glam's `from_rotation_arc`).
    pub fn from_rotation_arc(from: Vec3, to: Vec3) -> Self {
        const ONE_MINUS_EPS: f32 = 1.0 - 2.0 * f32::EPSILON;
        let d = dot(from, to);
        if d > ONE_MINUS_EPS {
            Self::IDENTITY
        } else if d < -ONE_MINUS_EPS {
            // A half turn about any vector at right angles to `from`.
            let other = if from[0].abs() > from[1].abs() {
                [-from[2], 0.0, from[0]]
            } else {
                [0.0, from[2], -from[1]]
            };
            Self::from_axis_angle(normalize_or_zero(other), std::f32::consts::PI)
        } else {
            let c = cross(from, to);
            Self::from_xyzw(c[0], c[1], c[2], 1.0 + d).normalize()
        }
    }

    /// `Quaternion::FromTo` (0x004EDF80): the turn taking `from` onto `to`, each made unit by [`normalized_or_x_axis`]
    /// first (0x004EE000, 0x004EE015). The dot of the two is summed on the x87 stack and stored as a float (0x004EE061);
    /// within [`FROM_TO_OPPOSITE_TOLERANCE`] of -1 either way (0x004EE071, 0x004EE08A; a NaN is not) the two are opposite
    /// and the turn is a half turn about +z where `from` as it was passed is exactly (0, 1, 0) (`Vector3::Equals`
    /// 0x004D4EB0 against `UnitY`, 0x004EE0CF), about +y for any other. Else, with f = 2(dot + 1) stored as a float, it is
    /// (from x to) / sqrt(f) and w = sqrt(f) / 2 (0x004EE105-0x004EE1F6). The exe takes 1 / sqrt(f) by `RSQRTSS` with a Newton
    /// step and its reciprocal by `RCPSS` with another, the processor's estimates; the exact values are used here.
    pub fn from_to(from: Vec3, to: Vec3) -> Self {
        let (f, t) = (normalized_or_x_axis(from), normalized_or_x_axis(to));
        let wide = |a: Vec3| a.map(f64::from);
        let ([fx, fy, fz], [tx, ty, tz]) = (wide(f), wide(t));
        let d = f64::from(((ty * fy + tx * fx) + tz * fz) as f32);
        // Not below -1 after adding the tolerance (a NaN is unordered, so not below), and at or below it after taking it off.
        let opposite = (d + FROM_TO_OPPOSITE_TOLERANCE).partial_cmp(&FROM_TO_OPPOSITE_DOT)
            != Some(std::cmp::Ordering::Less)
            && d - FROM_TO_OPPOSITE_TOLERANCE <= FROM_TO_OPPOSITE_DOT;
        if opposite {
            return if from == [0.0, 1.0, 0.0] {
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

    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z + self.w * o.w
    }

    /// The unit quaternion, `Quaternion::Normalize` (0x0068CB00): a squared length under 1e-6 (the float at 0x00B0E06C) is the identity
    /// (0x0068CB63), a case a look-at meets with a zero or tiny aim; a NaN is scaled, as the jump at 0x0068CB5F falls. The exe scales
    /// by `RSQRTSS` refined with one Newton step (0x0068CB7C to 0x0068CBA0), the processor's estimate and so a few ulps from the exact
    /// reciprocal; the exact `1 / sqrt` is used, since no state or picture shows those digits.
    pub fn normalize(self) -> Self {
        let squared = self.dot(self);
        // The float at 0x00B0E06C.
        if squared < 1e-6 {
            return Self::IDENTITY;
        }
        let k = 1.0 / squared.sqrt();
        Self::from_xyzw(k * self.x, k * self.y, k * self.z, k * self.w)
    }

    pub fn conjugate(self) -> Self {
        Self::from_xyzw(-self.x, -self.y, -self.z, self.w)
    }

    /// The inverse of a unit quaternion.
    pub fn inverse(self) -> Self {
        self.conjugate()
    }

    /// `v` turned by the rotation.
    pub fn rotate(self, v: Vec3) -> Vec3 {
        let b = [self.x, self.y, self.z];
        let t = cross(b, v);
        let u = cross(b, t);
        [
            v[0] + 2.0 * (self.w * t[0] + u[0]),
            v[1] + 2.0 * (self.w * t[1] + u[1]),
            v[2] + 2.0 * (self.w * t[2] + u[2]),
        ]
    }

    fn scaled(self, k: f32) -> Self {
        Self::from_xyzw(self.x * k, self.y * k, self.z * k, self.w * k)
    }

    fn plus(self, o: Self) -> Self {
        Self::from_xyzw(self.x + o.x, self.y + o.y, self.z + o.z, self.w + o.w)
    }

    /// The shortest-way spherical interpolation from `self` to `end` (glam's `slerp`).
    pub fn slerp(self, mut end: Self, s: f32) -> Self {
        let mut d = self.dot(end);
        if d < 0.0 {
            end = end.scaled(-1.0);
            d = -d;
        }
        const DOT_THRESHOLD: f32 = 1.0 - f32::EPSILON;
        if d > DOT_THRESHOLD {
            self.scaled(1.0 - s).plus(end.scaled(s)).normalize()
        } else {
            let theta = d.clamp(-1.0, 1.0).acos();
            let (scale1, scale2) = ((theta * (1.0 - s)).sin(), (theta * s).sin());
            self.scaled(scale1).plus(end.scaled(scale2)).scaled(1.0 / theta.sin())
        }
    }

    /// The angles (yaw about z, pitch about x, roll about y) of an intrinsic ZXY rotation, glam's `to_euler(EulerRot::ZXY)`;
    /// at the pole (the pitch a quarter turn) the roll is 0.
    pub fn to_euler_zxy(self) -> (f32, f32, f32) {
        let Self { x, y, z, w } = self;
        let (x2, y2, z2) = (x + x, y + y, z + z);
        let (xx, yy, zz) = (x * x2, y * y2, z * z2);
        let (xy, xz, yz) = (x * y2, x * z2, y * z2);
        let (wx, wy, wz) = (w * x2, w * y2, w * z2);
        // The matrix by [row][column].
        let m = [
            [1.0 - (yy + zz), xy - wz, xz + wy],
            [xy + wz, 1.0 - (xx + zz), yz - wx],
            [xz - wy, yz + wx, 1.0 - (xx + yy)],
        ];
        let cy = (m[2][2] * m[2][2] + m[2][0] * m[2][0]).sqrt();
        let pitch = f32::atan2(m[2][1], cy);
        if cy > 16.0 * f32::EPSILON {
            (f32::atan2(-m[0][1], m[1][1]), pitch, f32::atan2(-m[2][0], m[2][2]))
        } else {
            (f32::atan2(m[1][0], m[0][0]), pitch, 0.0)
        }
    }
}

impl std::ops::Mul for Quat {
    type Output = Self;

    fn mul(self, r: Self) -> Self {
        Self::from_xyzw(
            self.w * r.x + self.x * r.w + self.y * r.z - self.z * r.y,
            self.w * r.y - self.x * r.z + self.y * r.w + self.z * r.x,
            self.w * r.z + self.x * r.y - self.y * r.x + self.z * r.w,
            self.w * r.w - self.x * r.x - self.y * r.y - self.z * r.z,
        )
    }
}

#[cfg(test)]
mod tests {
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

    /// `Quaternion::FromYawPitchRoll` 0x004EE200: yaw about z, pitch about x, roll about y, each in degrees turned by the exe's
    /// factor, multiplied (yaw * pitch) * roll.
    #[test]
    fn yaw_pitch_roll_turns_about_z_then_x_then_y_by_the_exes_factor() {
        let q = Quat::from_yaw_pitch_roll(90.0, 0.0, 0.0);
        let half = degrees_to_radians(90.0) * 0.5;
        assert_eq!(q, Quat::from_xyzw(0.0, 0.0, half.sin(), half.cos()));
        let all = Quat::from_yaw_pitch_roll(30.0, 20.0, 10.0);
        let expected = Quat::from_rotation_z(degrees_to_radians(30.0))
            * Quat::from_rotation_x(degrees_to_radians(20.0))
            * Quat::from_rotation_y(degrees_to_radians(10.0));
        assert_eq!(all, expected);
        let forward = Quat::from_yaw_pitch_roll(90.0, 0.0, 0.0).rotate([0.0, 1.0, 0.0]);
        assert!(
            (forward[0] + 1.0).abs() < 1e-5,
            "+y turned 90 degrees about z points along -x"
        );
    }

    /// `Quaternion::Multiply` 0x004CB640 as the exe writes it: (out, a, b) with out = a * b.
    fn exe_multiply(a: Quat, b: Quat) -> Quat {
        Quat::from_xyzw(
            (a.y * b.z + b.x * a.w + a.x * b.w) - a.z * b.y,
            a.z * b.x + a.y * b.w + (b.y * a.w - b.z * a.x),
            a.z * b.w + ((b.y * a.x + b.z * a.w) - a.y * b.x),
            ((a.w * b.w - a.x * b.x) - b.y * a.y) - a.z * b.z,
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
        let forward = tree.rotate([0.0, 1.0, 0.0]);
        assert!((forward[0] + 1.0).abs() < 1e-5 && forward[1].abs() < 1e-5 && forward[2].abs() < 1e-5);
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
        let right = Quat::from_rotation_y(degrees_to_radians(30.0)).rotate([1.0, 0.0, 0.0]);
        assert!(right[2] < 0.0, "a roll of +30 takes +x below the ground plane");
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
        let unyawed = Quat::from_axis_angle([0.0, 0.0, 1.0], radians(-q.yaw())) * q;
        let level = Quat::from_axis_angle([1.0, 0.0, 0.0], radians(-unyawed.pitch())) * unyawed;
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
            xyzw(Quat::from_to([0.0, 1.0, 0.0], [0.0, -1.0, 0.0])),
            [0.0, 0.0, 1.0, 0.0]
        );
        assert_eq!(
            xyzw(Quat::from_to([0.0, 0.0, 1.0], [0.0, 0.0, -1.0])),
            [0.0, 1.0, 0.0, 0.0]
        );
        assert_eq!(
            xyzw(Quat::from_to([0.0, 2.0, 0.0], [0.0, -1.0, 0.0])),
            [0.0, 1.0, 0.0, 0.0]
        );
        let turned = Quat::from_to([1.0, 0.0, 0.0], [0.0, 3.0, 0.0]).rotate([1.0, 0.0, 0.0]);
        assert!(
            (turned[0]).abs() < 1e-6 && (turned[1] - 1.0).abs() < 1e-6 && turned[2].abs() < 1e-6,
            "{turned:?}"
        );
    }
}
