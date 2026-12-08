//! Euler-angle construction, basis axes, and yaw/pitch/roll extraction for [`Quat`].

use super::super::Vec3;
use super::super::angle::{DEGREES_PER_RADIAN, degrees_to_radians};
use super::Quat;

impl Quat {
    /// `Quaternion::FromYawPitchRoll` (0x004EE200) of angles in **degrees**: each turned to radians by the double at
    /// 0x00AF14C0 ([`degrees_to_radians`]), then `FromAxisAngle` (0x004CBC40) about unit z (the yaw), x (the pitch) and
    /// y (the roll), multiplied yaw * pitch first and that by the roll (`Quaternion::Multiply` 0x004CB640, the calls at
    /// 0x004EE2EB and 0x004EE2F9).
    #[inline]
    pub fn from_yaw_pitch_roll(yaw: f32, pitch: f32, roll: f32) -> Self {
        Self::from_rotation_z(degrees_to_radians(yaw))
            * Self::from_rotation_x(degrees_to_radians(pitch))
            * Self::from_rotation_y(degrees_to_radians(roll))
    }

    /// `Quaternion::FromYawPitchRoll` (0x0052E6D0), the radians twin of [`Self::from_yaw_pitch_roll`]: the angles taken
    /// as they are, `FromAxisAngle` (0x004CBC40) about its unit x, y and z statics (0x00C31840, 0x00C31830, 0x00C31820)
    /// for `x`, `y` and `z` in turn, multiplied x * y first and that by z (`Quaternion::Multiply` 0x004CB640, the calls
    /// at 0x0052E794 and 0x0052E7BA). A tree's turn is this of (0, 0, its yaw)
    /// (`SpeedTreeInstance::UpdateRenderTransform` 0x005317A0).
    #[inline]
    pub fn from_yaw_pitch_roll_radians(x: f32, y: f32, z: f32) -> Self {
        Self::from_rotation_x(x) * Self::from_rotation_y(y) * Self::from_rotation_z(z)
    }

    /// The same turn from a yaw and a pitch in radians (the look-at's own measure): in the exe's degrees,
    /// `Quaternion::Yaw` and `Pitch` are degrees ([`DEGREES_PER_RADIAN`]), so the turn is `FromYawPitchRoll` of them
    /// with no roll.
    #[inline]
    pub fn from_yaw_pitch(yaw: f32, pitch: f32) -> Self {
        let degrees = |radians: f32| (f64::from(radians) * DEGREES_PER_RADIAN) as f32;
        Self::from_yaw_pitch_roll(degrees(yaw), degrees(pitch), 0.0)
    }

    /// `Quaternion::GetXAxis` (0x004CBCE0): +X turned by the quaternion, not normalized first:
    /// (1 - 2(y² + z²), 2(wz + yx), 2(xz - yw)).
    #[inline]
    pub fn x_axis(self) -> Vec3 {
        let Self { x, y, z, w } = self;
        Vec3::new(
            1.0 - (y * y + z * z) * 2.0,
            (w * z + y * x) * 2.0,
            (x * z - y * w) * 2.0,
        )
    }

    /// `Quaternion::GetYAxis` (0x004CBD30): +Y turned by the quaternion (x, y, z, w), not normalized first: (2(xy -
    /// wz), 1 - 2(x² + z²), 2(zy + xw)). The loaders give an object this as its orientation vector
    /// (`CCObject::ReadFields` 0x0069AC75, `LoadFromStruct` 0x00698F84, `LoadPlacementFromStruct` 0x00697BD2): tilted
    /// where the quaternion has a pitch or a roll.
    #[inline]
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
    #[inline]
    pub fn z_axis(self) -> Vec3 {
        let Self { x, y, z, w } = self;
        Vec3::new(
            (w * y + z * x) * 2.0,
            (z * y - x * w) * 2.0,
            1.0 - (x * x + y * y) * 2.0,
        )
    }

    /// `Quaternion::Yaw` (0x004EE310), degrees: atan2(-2(xy - wz), 1 - 2(x² + z²)) (the double -2.0 at 0x00AF2660), the
    /// bearing of the turned +Y. Unlike `GetYAxis` (0x004CBD30) the exe keeps the products, the difference and the sum
    /// on the x87 stack and rounds each argument to a float only once (0x004EE32C, 0x004EE346); the atan2 (`_CIatan2`
    /// 0x008E893A) is rounded to a float (0x004EE353), then multiplied by the double at 0x00AF0E50
    /// ([`DEGREES_PER_RADIAN`]) and rounded again (0x004EE361).
    #[inline]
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
    #[inline]
    pub fn pitch(self) -> f32 {
        self.y_axis().elevation()
    }

    /// `Quaternion::Roll` (0x004EE420), degrees: the yaw taken off (`FromAxisAngle` 0x004CBC40 about +z by -yaw,
    /// multiplied on the left, `Multiply` 0x004CB640 at 0x004EE48B), then the pitch about +x the same way (0x004EE501),
    /// and the roll read from what is left's +X (`GetXAxis` 0x004CBCE0): atan2(-X.z, X.x) times the double at
    /// 0x00AF0E50.
    #[inline]
    pub fn roll(self) -> f32 {
        let unyawed = Self::from_axis_angle(Vec3::Z, degrees_to_radians(-self.yaw())) * self;
        let level = Self::from_axis_angle(Vec3::X, degrees_to_radians(-unyawed.pitch())) * unyawed;
        let x_axis = level.x_axis();
        let radians = f64::from(-x_axis.z).atan2(f64::from(x_axis.x)) as f32;
        (f64::from(radians) * DEGREES_PER_RADIAN) as f32
    }
}
