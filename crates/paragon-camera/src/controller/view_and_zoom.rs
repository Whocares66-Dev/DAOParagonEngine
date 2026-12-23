//! View switching, pitch blending, base update, zoom deltas, tactical clearance, and reset behind creature.

use super::{CameraController, Told};
use crate::camera_rig::{CameraRig, CollisionMode};
use crate::{
    CLOSE_PITCH_EASE, CLOSE_PITCH_EPSILON, CLOSE_VIEW_ZOOM, FAR_RADIUS, FOV_CLOSE, FOV_TACTICAL, Frame, PITCH_MAX,
    PITCH_MIN, RESET_PITCH, SETTLE_STEP, TACTICAL_PITCH, TACTICAL_RAY_MASK, TARGET_HEIGHT_EASE_SECONDS,
    TARGET_HEIGHT_SNAP, Vec3, ZOOM_STEP, from_spherical, get_view_blend, turn_behind,
};
use paragon_math::math::angle::{DEGREES_PER_RADIAN, degrees_to_radians};

impl CameraController {
    /// `UpdateViewSwitch` (0x0076FBF0), with z the rig's zoom on the setting's scale: z and the setting both under 0.5
    /// with the view still close (zooming out) keeps the rig's pitch, if none is kept, and takes the setting to -1; z
    /// under 0.5 in the tactical view with the setting off -1 (zooming in) lifts the setting to 0.5 at least. Then the
    /// view is z < 0.5, the pitch lock is the view (`SetPitchLockForView` 0x0076EA90), and the pitch and the field of
    /// view follow.
    pub(super) fn update_view_switch(&mut self, rig: &mut CameraRig, dt: f32) {
        let z = self.zoom(rig);
        if z < CLOSE_VIEW_ZOOM && self.setting < CLOSE_VIEW_ZOOM && !self.tactical {
            if self.kept_pitch.is_none() {
                self.kept_pitch = Some(rig.measured_pitch() * DEGREES_PER_RADIAN);
            }
            self.setting = -1.0;
        } else if z < CLOSE_VIEW_ZOOM && self.setting > -1.0 && self.tactical {
            self.setting = self.setting.max(CLOSE_VIEW_ZOOM);
        }
        self.tactical = z < CLOSE_VIEW_ZOOM;
        self.pitch_lock = self.tactical;
        self.update_pitch(rig, z, dt);
        // `UpdateFieldOfView` (0x0076F120): 60 degrees in the close view, toward 42.5 by the view's blend under it.
        let t = get_view_blend(z);
        rig.set_fov((1.0 - t) * FOV_CLOSE + t * FOV_TACTICAL, 0.0, 0);
    }

    /// `UpdatePitch` (0x0076F1B0). In the close view the rig's pitch limits are 30 and 150 degrees and the pitch is the
    /// player's. Under it with a pitch kept and z off -1 (going out): the lock is let go and the rig's pitch is the
    /// kept one blended toward 45 degrees. Else (at -1, or coming in): the close pitch eases toward 85, or 45 while the
    /// tactical view is blocked, over 0.1 s; the rig's pitch is set to 45, which with the lock makes the orbit blend it
    /// toward the close pitch by the zoom; the kept pitch is cleared.
    pub(super) fn update_pitch(&mut self, rig: &mut CameraRig, z: f32, dt: f32) {
        if z >= CLOSE_VIEW_ZOOM {
            rig.set_pitch_limits(degrees_to_radians(PITCH_MIN), degrees_to_radians(PITCH_MAX));
            return;
        }
        if let Some(kept) = self.kept_pitch.filter(|_| z > -1.0) {
            self.pitch_lock = false;
            let t = get_view_blend(z);
            rig.set_pitch(degrees_to_radians((1.0 - t) * kept + TACTICAL_PITCH * t));
            return;
        }
        let goal = if self.tactical_blocked {
            TACTICAL_PITCH
        } else {
            RESET_PITCH
        };
        let gap = (goal - self.close_pitch_degrees).abs();
        self.close_pitch_degrees = if gap >= CLOSE_PITCH_EPSILON {
            let step = (gap / CLOSE_PITCH_EASE * dt).min(gap);
            self.close_pitch_degrees + if goal < self.close_pitch_degrees { -step } else { step }
        } else {
            goal
        };
        self.close_pitch = degrees_to_radians(self.close_pitch_degrees);
        rig.set_pitch(degrees_to_radians(TACTICAL_PITCH));
        self.kept_pitch = None;
    }

    /// `CameraControllerBase::Update` (0x007EEB70): the pending reset; the height's ease; the input read, its pitch
    /// dropped under the lock, and the rates handed to the rig negated with the lock as the orbit's blend mode; the
    /// zoom change, or a script's zoom, which runs the setting at 1 a second toward the target's side until it passes
    /// an end of its range (the target itself is never tested, the player's zoom is ignored meanwhile, and the
    /// load-time step of 65505 s does not move it); the setting handed to the rig as its zoom; the target of a position
    /// blend, if the rig runs one.
    pub(super) fn base_update(&mut self, rig: &mut CameraRig, frame: &Frame, dt: f32) -> Told {
        let mut told = Told::default();
        if std::mem::take(&mut self.reset_pending) {
            self.orbit_reset.active = false;
            told.reset = Some(self.roof_rise(rig));
            self.reset_behind(rig, frame);
        }
        self.update_target_height(frame.target.as_ref().map_or(0.0, |t| t.height), dt);
        let read = self.read_input(rig, frame, dt, false);
        self.step_yaw_ease(rig, frame, read.yaw, dt);
        let pitch = if self.pitch_lock { 0.0 } else { read.pitch };
        if self.orbit_reset.active {
            let deliberate_mouse_or_key = frame.input.latched
                || frame.input.turn_left
                || frame.input.turn_right
                || (!self.pitch_lock && (frame.input.pitch_up || frame.input.pitch_down));
            let deliberate_analog = self.orbit_reset.elapsed()
                >= super::ease::OrbitResetEase::ANALOG_CANCEL_GRACE_SECONDS
                && (frame.input.analog_yaw.abs() >= super::ease::OrbitResetEase::ANALOG_CANCEL_YAW_RATE
                    || (!self.pitch_lock
                        && frame.input.analog_pitch.abs() >= super::ease::OrbitResetEase::ANALOG_CANCEL_PITCH_RATE));
            if deliberate_mouse_or_key || deliberate_analog {
                self.orbit_reset.active = false;
                rig.set_input(self.pitch_lock, -read.yaw, -pitch);
            } else {
                let (yaw, eased_pitch) = self.orbit_reset.advance(dt);
                rig.trail.clear();
                rig.clear_orbit_velocity();
                rig.set_yaw(yaw);
                if !self.pitch_lock {
                    rig.set_pitch(eased_pitch);
                }
                rig.set_input(self.pitch_lock, 0.0, 0.0);
            }
        } else {
            rig.set_input(self.pitch_lock, -read.yaw, -pitch);
        }
        match self.script_zoom {
            None => told.zoom_in = self.apply_zoom_delta(rig, frame, read.zoom),
            Some(target) if dt != SETTLE_STEP => {
                if target <= self.setting {
                    self.setting -= dt;
                    if self.setting < -1.0 {
                        self.setting = -1.0;
                        self.script_zoom = None;
                    }
                } else {
                    self.setting += dt;
                    if self.setting > 1.0 {
                        self.setting = 1.0;
                        self.script_zoom = None;
                    }
                }
            }
            Some(_) => {}
        }
        rig.set_zoom(self.normalized_zoom());
        if rig.is_position_blending() {
            // `GetCameraPlace` (0x007EE8F0): the creature's place, the pivot's offset and the far orbit offset at the
            // rig's measured angles (`GetOrbitOffset` 0x007EDC10); zero with no creature.
            let place = frame.target.as_ref().map_or(Vec3::ZERO, |target| {
                target.place
                    + Vec3::new(0.0, 0.0, self.pivot_height(rig))
                    + from_spherical(FAR_RADIUS, rig.measured_yaw(), rig.measured_pitch())
            });
            rig.set_position_target([place.x, place.y, place.z, 0.0]);
        }
        told
    }

    /// `ApplyZoomDelta` (0x007EDBD0): nothing for no change unless the rig flagged the view blocked; else the setting
    /// moves by the change times the zoom step (`MouseZoomSensitivity` x 0.05) and `OnZoomChanged` (slot 1) is told.
    /// Whether the tutorial's event is due.
    pub(super) fn apply_zoom_delta(&mut self, rig: &CameraRig, frame: &Frame, change: f32) -> bool {
        if change == 0.0 && !self.blocked {
            return false;
        }
        let delta = change * (frame.options.zoom_sensitivity * ZOOM_STEP);
        self.setting += delta;
        // `CameraControllerExplore::OnZoomChanged` (0x0076FAA0).
        if self.tactical {
            if self.blocked {
                self.setting = self.setting.max(CLOSE_VIEW_ZOOM);
                self.tactical_blocked = true;
            }
        } else {
            if delta < 0.0 && !self.is_tactical_view_clear(rig, frame, false) {
                self.setting = self.setting.max(CLOSE_VIEW_ZOOM);
            }
            if delta > 0.0 {
                self.tactical_blocked = false;
            }
        }
        // The base's (0x007EE680): the setting clamped to its range; the tutorial's event when the setting is at its
        // most or the change was a zoom in; the blocked flag cleared.
        self.setting = self.setting.clamp(-1.0, 1.0);
        self.blocked = false;
        self.setting == 1.0 || delta > 0.0
    }

    /// Toggles between overhead tactical view (`setting = -1.0`, when clear of level geometry) and close
    /// over-the-shoulder view (`setting = 1.0`). Used by controller D-Pad Down.
    pub fn toggle_tactical(&mut self, rig: &CameraRig, frame: &Frame) {
        self.script_zoom = None;
        self.blocked = false;
        if self.tactical || self.setting < CLOSE_VIEW_ZOOM {
            self.setting = 1.0;
            self.tactical_blocked = false;
        } else if self.is_tactical_view_clear(rig, frame, false) {
            self.setting = -1.0;
        } else {
            self.setting = if (self.setting - CLOSE_VIEW_ZOOM).abs() < 0.05 {
                1.0
            } else {
                CLOSE_VIEW_ZOOM
            };
        }
    }

    /// `IsTacticalViewClear` (0x0076F380): true in a level of rooms; else the rig's far place must be clear of the
    /// level (`CameraRig::IsSphereClear`), and when `wide` the ray from there to the pivot too (`World::IsRayClear`,
    /// mask 0x20).
    pub(super) fn is_tactical_view_clear(&self, rig: &CameraRig, frame: &Frame, wide: bool) -> bool {
        if self.room_level {
            return true;
        }
        let place = rig.orbit_place(&frame.around);
        CameraRig::is_sphere_clear(&frame.around, place, wide)
            && (!wide
                || frame.around.scene.is_none_or(|scene| {
                    let pivot = self.focus + Vec3::new(0.0, 0.0, self.pivot_height(rig));
                    scene.ray_clear(place, pivot, TACTICAL_RAY_MASK)
                }))
    }

    /// `ResetBehind` (0x00770FF0, slot 9, over the base's 0x007EE9A0 and its `TurnBehind` 0x007EE880): the yaw behind
    /// the creature's facing; the pitch from the normalised setting n, (1 - n) x 45 + n x the close pitch
    /// (`SetPitchFromZoom` 0x0076F550); no pan; no collision and no pull-in; in the tactical view the party's height at
    /// once.
    pub(super) fn reset_behind(&mut self, rig: &mut CameraRig, frame: &Frame) {
        if let Some(target) = &frame.target {
            rig.set_yaw(turn_behind(target.forward));
        }
        self.yaw_ease.stop();
        let n = self.normalized_zoom();
        rig.set_pitch(degrees_to_radians(
            (1.0 - n) * TACTICAL_PITCH + n * self.close_pitch_degrees,
        ));
        self.clear_pan();
        rig.set_collision_mode(CollisionMode::Off, true);
        if self.tactical {
            self.ease_tactical_height(SETTLE_STEP, frame);
        }
    }

    /// `UpdateTargetHeight` (0x007EEA70): the pivot's height moves toward the creature's by min(gap x dt / 0.15, gap),
    /// and is put on it within 1e-6.
    pub(super) fn update_target_height(&mut self, tall: f32, dt: f32) {
        let gap = (tall - self.height).abs();
        if gap < TARGET_HEIGHT_SNAP {
            self.height = tall;
            return;
        }
        let step = (gap / TARGET_HEIGHT_EASE_SECONDS * dt).min(gap);
        self.height += if self.height > tall { -step } else { step };
    }

    fn step_yaw_ease(&mut self, rig: &mut CameraRig, frame: &Frame, input_yaw: f32, dt: f32) {
        if !self.yaw_ease.active {
            return;
        }
        if self.tactical || input_yaw.abs() > 1e-4 || frame.input.pan || dt == SETTLE_STEP {
            self.yaw_ease.stop();
            return;
        }
        if let Some(yaw) = self.yaw_ease.advance(dt) {
            rig.set_yaw(yaw);
            rig.trail.clear();
        }
    }
}
