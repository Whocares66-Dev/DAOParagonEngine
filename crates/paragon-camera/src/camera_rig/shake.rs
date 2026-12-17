//! Temporary camera shake effect (`CameraRigShake`).

use crate::SHAKE_DEGREES;
use paragon_math::math::Vec3;

/// The camera rig's shake (`CameraRigShake`, the rig's +0x114): started by a temporary camera shake effect
/// (`EffectsManager::ApplyCameraShake` 0x0079F300 -> `Camera::StartShake` 0x0079D4D0 -> `CameraRig::StartShake`
/// 0x006C2390), advanced each frame (`CameraRigShake::Update` 0x006C2440) and read as an offset
/// (`CameraRig::GetShakeOffset` 0x006C23E0, +0x20), which `CClientExoApp::FrameUpdate` (0x005D7560) hands the scene
/// camera (its slot 0x10; what that does with it is unread).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraShake {
    /// The effect's four floats: the frequencies (x, y) then the amplitudes (x, y).
    frequency: [f32; 2],
    amplitude: [f32; 2],
    /// Seconds into the shake, and its length.
    time: f32,
    duration: f32,
    /// The offset of this frame (z is always 0).
    offset: Vec3,
}

impl CameraShake {
    /// `CameraRig::StartShake`: refused (false) while a shake is still running; otherwise it replaces the last one from
    /// time 0.
    pub fn start(&mut self, frequency: [f32; 2], amplitude: [f32; 2], seconds: f32) -> bool {
        if self.time < self.duration {
            return false;
        }
        *self = Self {
            frequency,
            amplitude,
            time: 0.0,
            duration: seconds,
            offset: self.offset,
        };
        true
    }

    /// `CCObject::ApplyCameraShake` (0x00695FE0): applies a temporary camera shake from the effect's duration
    /// (`duration_ms`, +0x2C) and its script floats (`floats` 0..4: x/y frequency, x/y amplitude; missing floats are 0.0).
    pub fn apply_camera_shake_params(&mut self, duration_ms: i32, floats: &[f32]) -> bool {
        let float = |i: usize| floats.get(i).copied().unwrap_or(0.0);
        let seconds = duration_ms as f32 / paragon_math::time::MS_PER_SECOND;
        self.start([float(0), float(1)], [float(2), float(3)], seconds)
    }

    /// Whether a shake is running.
    pub fn running(&self) -> bool {
        self.time < self.duration
    }

    /// `CameraRigShake::Update` (0x006C2440): while the time is short of the length, the offset is `sin(f_x p) a_x (1 -
    /// p)` and `cos(f_y p) a_y (1 - p)` for the progress `p`, so it dies away; at the end the time is set to the length
    /// and the offset to zero. After the end nothing changes. Its one caller, `CameraRig::Update` (0x006C4C60,
    /// [`super::CameraRig::update_around`]), gives it the frame's time already capped at the manager's step (0x006C4C82;
    /// the shake is stepped last, 0x006C4E90), so a long frame does not run it faster.
    pub fn update(&mut self, dt: f32) {
        if !self.running() {
            return;
        }
        let p = self.time / self.duration;
        if p >= 1.0 {
            self.time = self.duration;
            self.offset = Vec3::ZERO;
            return;
        }
        let fade = 1.0 - p;
        self.offset = Vec3::new(
            f64::from(self.frequency[0] * p).sin() as f32 * (self.amplitude[0] * fade),
            f64::from(self.frequency[1] * p).cos() as f32 * (self.amplitude[1] * fade),
            0.0,
        );
        self.time += dt;
    }

    /// The offset `update` last made.
    pub fn offset(&self) -> Vec3 {
        self.offset
    }

    /// The turn the shake gives the view, (yaw, pitch) in degrees: `CClientExoApp::FrameUpdate` (0x005D7560) builds
    /// `Quaternion::FromYawPitchRoll(SHAKE_DEGREES x offset.x, SHAKE_DEGREES x offset.y, 0)` (0x004EE200, degrees
    /// scaled by 0.0174533), turned about the rig's own up (yaw) and right (pitch) axes, and multiplies it onto the
    /// rig's orientation (`orientation x shake x FromYawPitchRoll(0, 90, 0)`, the last a fixed change of the scene
    /// camera's frame) every frame, in every mode.
    pub fn view_turn(&self) -> (f32, f32) {
        (SHAKE_DEGREES * self.offset.x, SHAKE_DEGREES * self.offset.y)
    }
}
