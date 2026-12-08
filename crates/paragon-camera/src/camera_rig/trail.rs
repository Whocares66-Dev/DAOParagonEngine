//! The rig's trail state behind a creature walking a click-to-move path.

/// The rig's trail behind a creature that walks a click's path (`CameraRig::UpdateOrbit` 0x006C2C20, its tail at
/// 0x006C2F2E). While `following` the orbit's yaw is not the rigid one (the stored yaw and this frame's turn) but the
/// azimuth of the camera's last place about the creature's new centre (plus the turn), so the camera stays where it was
/// and swings round the creature as it walks away: it trails it. The state is the rig's byte +0 and float +4 (a
/// countdown, negative for none).
/// - `CCCreature::UpdateMovement` (0x006BB890): the controlled creature's movement controller answering false clears
///   both ([`Trail::clear`]); answering true, with path points, not driven (+0xB24) and the trail not on and no
///   countdown, starts the countdown at 0.5 s (0x00B0F28C, [`Trail::arm`]).
/// - `CameraControllerBase::ReadInput` (0x007EDC60, at 0x007EE460) clears them on a latched orbit drag or while the
///   controller's slot 2 (`IsTacticalCamera` 0x0076EF50, the view flag equal to 1) holds;
///   `PlayerSteering::UpdateDirection` (0x00763CD0) on any key direction.
/// - The countdown runs in the orbit's update, by each substep's seconds; once it passes below 0 the trail is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trail {
    pub following: bool,
    pub wait: f32,
}

impl Default for Trail {
    fn default() -> Self {
        Self {
            following: false,
            wait: -1.0,
        }
    }
}

impl Trail {
    /// The seconds a click's walk goes before the camera starts to trail (0x00B0F28C).
    pub const WAIT: f32 = 0.5;

    /// Both cleared (the byte 0, the float -1.0, 0x00AE2E00).
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// `UpdateMovement`'s start of the countdown, for a controlled creature whose controller answered true, with path
    /// points and not driven: only with the trail off and no countdown.
    pub fn arm(&mut self) {
        if !self.following && self.wait < 0.0 {
            self.wait = Self::WAIT;
        }
    }

    /// The orbit's update of the countdown in one substep of `dt` (0x006C2F46..0x006C2F76): a countdown not negative
    /// runs down by `dt`, and passing below 0 turns the trail on. Whether the camera trails in this substep.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.wait >= 0.0 {
            self.wait -= dt;
            if self.wait < 0.0 {
                self.following = true;
            }
        }
        self.following
    }
}
