//! Programmatic camera focus API for mods (e.g., framing the active combatant on its turn or
//! clicking a turn-order card), yielding immediately on player camera input.

use bevy_ecs::resource::Resource;
use paragon_math::math::Vec3;

/// Active camera focus request owned by a mod.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CameraFocusTarget {
    /// Smoothly follow and frame the creature with this Paragon object ID.
    Creature(u32),
    /// Smoothly pan to a world point in game coordinates.
    Point(Vec3),
}

/// Host-serviced camera director for mods.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct ModCameraDirector {
    target: Option<CameraFocusTarget>,
    desired_yaw: Option<f32>,
    changed: bool,
}

impl ModCameraDirector {
    /// Smoothly focuses the explore/combat camera on `creature_id` (party member, ally, or enemy).
    pub fn focus_creature(&mut self, creature_id: u32) {
        let next = Some(CameraFocusTarget::Creature(creature_id));
        if self.target != next {
            self.target = next;
            self.changed = true;
        }
    }

    /// Smoothly focuses the camera on a world point in game coordinates.
    pub fn pan_to(&mut self, position: Vec3) {
        let next = Some(CameraFocusTarget::Point(position));
        if self.target != next {
            self.target = next;
            self.changed = true;
        }
    }

    /// Requests an optional orbit yaw (radians) alongside the active focus.
    pub fn set_yaw(&mut self, yaw: Option<f32>) {
        self.desired_yaw = yaw;
    }

    /// Releases camera focus back to the engine's normal controlled-creature tracking.
    pub fn release(&mut self) {
        if self.target.is_some() || self.desired_yaw.is_some() {
            self.target = None;
            self.desired_yaw = None;
            self.changed = true;
        }
    }

    pub fn target(&self) -> Option<CameraFocusTarget> {
        self.target
    }

    pub fn desired_yaw(&self) -> Option<f32> {
        self.desired_yaw
    }

    /// Consumes the transition flag so the host triggers a smooth ease once per target change.
    pub fn take_changed(&mut self) -> bool {
        std::mem::replace(&mut self.changed, false)
    }
}
