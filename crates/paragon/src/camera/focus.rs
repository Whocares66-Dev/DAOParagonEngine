//! The focus the orbit is about: a switch of control or a snap moves it, and the party's height it eases to in the
//! tactical view.
//!
//! Each area entered resets it behind the leader, the pitch lerp(45, 85, s), the pan none, the zoom
//! kept. F gives the free camera back (the level viewer's), as does the remote control placing it.
//!
//! UpdateFocus' sideways term (0x00771250, the camera's right x 0x00C379A0 x the close blend) is not here: nothing writes
//! that float, which is 0 in the file and has one reader (0x007713F0).

use super::GameCamera;
use bevy::prelude::*;

/// The time the party's height ease closes the gap over (0x00C0E03C).
pub(super) const PARTY_EASE: f32 = 0.33;

impl GameCamera {
    /// #34: control switched to another creature, the camera's creature having been at `from`: the
    /// camera moves to it (FocusCameraOnObject, SetTarget) rather than being reset behind it.
    pub fn focus_from(&mut self, from: Vec3) {
        self.switched_from = Some(from);
    }

    /// `SnapToTarget` (0x0076FCE0): the focus at the controlled creature at once, the pan zeroed (0x0076EC00); kept two
    /// frames, for the switch of control the same click made to reach `place`.
    pub fn snap(&mut self) {
        self.snap = 2;
    }

    /// `ClearPan` (0x0076EC00): no pan.
    pub(super) fn clear_pan(&mut self) {
        self.pan = Vec2::ZERO;
        self.pan_kept = Vec2::ZERO;
        self.grab = None;
    }
}
