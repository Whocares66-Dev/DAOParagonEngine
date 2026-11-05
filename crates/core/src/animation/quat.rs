//! A unit quaternion as the creature rules need it (x, y, z, w; the game's right-handed, z-up space), with the Euler order
//! the exe measures a look in (yaw about z, then pitch about x, 0x004EE200). The app crate converts to and from Bevy's `Quat`
//! (`Quat::from_xyzw`, `to_array`), and a test there checks these against glam's.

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

    /// The rotation about z by `yaw`, then (about the turned x) by `pitch`: the exe's yaw and pitch as one turn (0x004EE200).
    pub fn from_yaw_pitch(yaw: f32, pitch: f32) -> Self {
        Self::from_rotation_z(yaw) * Self::from_rotation_x(pitch)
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

    pub fn normalize(self) -> Self {
        let l = self.dot(self).sqrt();
        Self::from_xyzw(self.x / l, self.y / l, self.z / l, self.w / l)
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
