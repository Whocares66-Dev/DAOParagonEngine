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

/// Live camera snapshot published every frame by the host for mods (pose, FOV, tactical state, 3D→screen projection).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct ModCameraState {
    pub present: bool,
    pub tactical: bool,
    pub loading: bool,
    pub eye: Vec3,
    pub heading: f32,
    pub pitch: f32,
    pub fov_degrees: f32,
    /// Column-major Bevy clip-from-world (`view_proj`) matrix.
    pub view_proj_cols: [[f32; 4]; 4],
    pub viewport: [f32; 2],
}

impl ModCameraState {
    /// Projects a world point in Dragon Age game coordinates (meters, Z-up) to logical viewport pixels `(x, y)`,
    /// returning `None` if behind the camera or if no camera is active.
    pub fn project_to_screen(&self, world: Vec3) -> Option<[f32; 2]> {
        if !self.present || self.viewport[0] <= 0.0 || self.viewport[1] <= 0.0 {
            return None;
        }
        // Game (X, Y, Z-up) -> Bevy (X, Z, -Y)
        let [px, py, pz] = [world.x, world.z, -world.y];
        let c = self.view_proj_cols;
        let clip_x = c[0][0] * px + c[1][0] * py + c[2][0] * pz + c[3][0];
        let clip_y = c[0][1] * px + c[1][1] * py + c[2][1] * pz + c[3][1];
        let clip_w = c[0][3] * px + c[1][3] * py + c[2][3] * pz + c[3][3];
        if clip_w <= 1e-5 {
            return None;
        }
        let ndc_x = clip_x / clip_w;
        let ndc_y = clip_y / clip_w;
        let x = (ndc_x * 0.5 + 0.5) * self.viewport[0];
        let y = (0.5 - ndc_y * 0.5) * self.viewport[1];
        Some([x, y])
    }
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
    pub fn focus_creature_for(&mut self, mod_id: impl Into<String>, priority: i32, creature_id: u32) {
        self.set_layer(mod_id.into(), priority, CameraFocusTarget::Creature(creature_id), None);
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
