//! Composable, prioritized camera focus API for mods (e.g., framing the active combatant on its
//! turn or clicking a turn-order card), yielding immediately on player camera input.

use std::collections::BTreeMap;

use bevy_ecs::resource::Resource;
use paragon_math::math::Vec3;

/// Direct free-camera pose in Dragon Age game coordinates (meters, Z-up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FreeCameraPose {
    /// Camera eye position in game coordinates (meters, Z-up).
    pub eye: Vec3,
    /// Horizontal look angle in radians from `+X` toward `+Y` (`forward_xy = (cos(heading), sin(heading))`).
    pub heading: f32,
    /// Vertical look angle in radians above horizon (`forward_z = sin(pitch)`).
    pub pitch: f32,
    /// Vertical field of view in degrees.
    pub fov_degrees: f32,
    /// Whether the OS cursor should be hidden and locked while dragging look.
    pub hold_cursor: bool,
}

/// Active camera focus request owned by a mod.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CameraFocusTarget {
    /// Smoothly follow and frame the creature with this Paragon object ID.
    Creature(u32),
    /// Smoothly pan to a world point in game coordinates.
    Point(Vec3),
    /// Full direct control over the camera pose & FOV (e.g., Photo Cam free-fly). Does not yield to explore pan keys.
    Free(FreeCameraPose),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct CameraLayer {
    target: CameraFocusTarget,
    desired_yaw: Option<f32>,
}

const DEFAULT_OWNER: &str = "__default";

/// Host-serviced composable camera director for mods (lowest priority wins).
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct ModCameraDirector {
    layers: BTreeMap<(i32, String), CameraLayer>,
    changed: bool,
}

impl ModCameraDirector {
    /// Smoothly focuses the explore/combat camera on `creature_id` for `mod_id` at `priority`.
    /// Always marks the focus changed so clicking a card (or re-focusing the active creature after
    /// manually orbiting away) re-triggers the smooth pan and orbit yaw swing.
    pub fn focus_creature_for(&mut self, mod_id: impl Into<String>, priority: i32, creature_id: u32) {
        self.set_layer(mod_id.into(), priority, CameraFocusTarget::Creature(creature_id), None);
        if self.target() == Some(CameraFocusTarget::Creature(creature_id)) {
            self.changed = true;
        }
    }

    /// Smoothly focuses the explore/combat camera on `creature_id` using the default layer.
    pub fn focus_creature(&mut self, creature_id: u32) {
        self.focus_creature_for(DEFAULT_OWNER, 0, creature_id);
    }

    /// Smoothly pans the camera to `position` for `mod_id` at `priority`.
    pub fn pan_to_for(&mut self, mod_id: impl Into<String>, priority: i32, position: Vec3) {
        self.set_layer(mod_id.into(), priority, CameraFocusTarget::Point(position), None);
    }

    /// Smoothly focuses the camera on a world point in game coordinates using the default layer.
    pub fn pan_to(&mut self, position: Vec3) {
        self.pan_to_for(DEFAULT_OWNER, 0, position);
    }

    /// Takes direct free-camera control (eye, heading, pitch, vertical FOV, cursor hold) for `mod_id` at `priority`.
    pub fn set_free_view_for(&mut self, mod_id: impl Into<String>, priority: i32, pose: FreeCameraPose) {
        self.set_layer(mod_id.into(), priority, CameraFocusTarget::Free(pose), None);
    }

    /// True if the winning camera layer is a direct [`CameraFocusTarget::Free`] override.
    pub fn is_free_view(&self) -> bool {
        matches!(self.target(), Some(CameraFocusTarget::Free(_)))
    }

    /// Requests an optional orbit yaw (radians) alongside the active focus for the default layer.
    pub fn set_yaw(&mut self, yaw: Option<f32>) {
        if let Some((_, layer)) = self.layers.iter_mut().next() {
            layer.desired_yaw = yaw;
        }
    }

    /// Releases camera focus held by `mod_id`.
    pub fn release_for(&mut self, mod_id: &str) {
        let before = self.target();
        self.layers.retain(|(_, owner), _| owner != mod_id);
        if self.target() != before {
            self.changed = true;
        }
    }

    /// Releases all camera focus layers back to the engine's normal controlled-creature tracking.
    pub fn release(&mut self) {
        if !self.layers.is_empty() {
            self.layers.clear();
            self.changed = true;
        }
    }

    pub fn target(&self) -> Option<CameraFocusTarget> {
        self.layers.values().next().map(|l| l.target)
    }

    pub fn desired_yaw(&self) -> Option<f32> {
        self.layers.values().next().and_then(|l| l.desired_yaw)
    }

    /// Consumes the transition flag so the host triggers a smooth ease once per target change.
    pub fn take_changed(&mut self) -> bool {
        std::mem::replace(&mut self.changed, false)
    }

    fn set_layer(&mut self, owner: String, priority: i32, target: CameraFocusTarget, desired_yaw: Option<f32>) {
        let prev = self.target();
        self.layers.retain(|(_, existing), _| existing != &owner);
        self.layers
            .insert((priority, owner), CameraLayer { target, desired_yaw });
        if self.target() != prev {
            self.changed = true;
        }
    }
}
