//! A unit quaternion as the creature rules need it (x, y, z, w; the game's right-handed, z-up space), with the Euler order
//! the exe measures a look in (yaw about z, then pitch about x, 0x004EE200). The app crate converts to and from Bevy's `Quat`
//! (`Quat::from_xyzw`, `to_array`), and a test there checks these against glam's.

use crate::angle::{DEGREES_PER_RADIAN, degrees_to_radians};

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

    /// `Quaternion::Yaw` (0x004EE310), degrees: atan2(-2(xy - wz), 1 - 2(x² + z²)) (the double -2.0 at 0x00AF2660), the
    /// bearing of the turned +Y, as `Vector3::ToAngle` of `GetYAxis`.
    pub fn yaw(self) -> f32 {
        crate::angle::to_angle(crate::angle::y_axis(self.to_array()))
    }

    /// `Quaternion::Pitch` (0x004EE370), degrees: the elevation of the turned +Y (`GetYAxis` 0x004CBD30, then atan2(z,
    /// sqrt(x² + y²)) times the double at 0x00AF0E50, computed inline at 0x004EE3B7-0x004EE411 with the very roundings
    /// of `Vector3::Elevation` 0x004EE5A0, so it is that function's).
    pub fn pitch(self) -> f32 {
        crate::angle::elevation(crate::angle::y_axis(self.to_array()))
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
}
