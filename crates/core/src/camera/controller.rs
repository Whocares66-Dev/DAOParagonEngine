//! `CameraController`, the player's intent for the explore and combat camera: the exe's `CameraControllerBase` (abstract,
//! vtable 0x00B2456C, constructor 0x007EE9B0) and `CameraControllerExplore` (0x1D0 bytes, vtable 0x00B1D954, constructor
//! 0x0076F890), the only class derived from it, as one type. It holds the zoom setting and a script's target for it, the
//! view (close or tactical) and the pitches it hands the rig, the focus and the pan, the eases of a change of creature, and
//! it is updated only in the explore and combat modes (`GameModeExplore::UpdateCamera` 0x0070B6C0): in every other mode it
//! stands still.
//!
//! Held elsewhere:
//! - the look latch (+0x10, +0x14, +0x18: [`super::look_latch::LookLatch`]) is stepped by the input's side, which decides
//!   a click from it in the same pass, and comes in as [`Input::latched`]; the tactical step's second read of it
//!   (`TacticalStep` 0x00771060) is the host's, told by [`Told::read_again`];
//! - the followed creature's id (+8, resolved by `FindCreature` 0x007EE810) is the host's, which calls [`CameraController::target_changed`] when it changes and
//!   hands the creature's facts each frame ([`Target`]); the list of objects asked for a different height (+0x30) is
//!   the world's, read by the host for [`Target::height`];
//! - the roof fade's switch and height (+0x9C, +0xA0, `UpdateRoofFade` 0x0076F5A0) are the host's roof fade's, which
//!   compares the rises the update tells ([`Told::reset`], [`Told::rise`]) with the area's cutoff height;
//! - the chunk viewer (+0xB0) and the usage counters (+0x1B0 on, `UpdateUsageStats` 0x0076F750): an area is loaded
//!   whole, and no telemetry is sent.
//!
//! Left out of `ReadInput` (0x007EDC60), as the default bindings and options cannot reach them: the analog look and zoom
//! (inputs 7 and 8), the look delay by time (`DelayCameraLookTime` is 0), and the mouse's y as zoom in the tactical view
//! (input 13, which only counts with input 15 up, and 15 is bound to the look button itself).

use super::camera_rig::{CameraRig, CollisionMode, NO_OBJECT};
use super::*;
use crate::math::angle::{DEGREES_PER_RADIAN, degrees_to_radians};
use crate::math::ease::{sine_ease, sine_ease_vector};

/// `Camera::VectorEase` (0x60 bytes; `Start` 0x0076EE00, `Update` 0x0076F7F0): the focus's ease on a change of creature
/// and back from a pan. From, to, length, elapsed, the present value, and whether it runs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct VectorEase {
    from: Vec3,
    to: Vec3,
    seconds: f32,
    elapsed: f32,
    current: Vec3,
    active: bool,
}

impl VectorEase {
    /// `Start` (0x0076EE00): with a length above zero the value is the start and the ease runs; else it is the end.
    fn start(&mut self, from: Vec3, to: Vec3, seconds: f32) {
        let active = seconds > 0.0;
        *self = Self {
            from,
            to,
            seconds,
            elapsed: 0.0,
            current: if active { from } else { to },
            active,
        };
    }

    /// `Update` (0x0076F7F0): while it runs, the elapsed time grows to the length at most, and the value is
    /// `Math::SineEaseVector` (0x0076EE60) of the fraction; at the whole length it stops.
    fn update(&mut self, dt: f32) {
        if !self.active {
            return;
        }
        self.elapsed = (self.elapsed + dt).min(self.seconds);
        let fraction = self.elapsed / self.seconds;
        self.active = fraction < 1.0;
        self.current = sine_ease_vector(self.from, self.to, fraction.min(1.0));
    }
}

/// The pivot height's ramp beside the focus's ease (the controller's `Math::SineFade` at +0x190: `FloatRamp::Begin`
/// 0x0045E0C0, `Math::SineFade::Advance` 0x005CC4D0).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct HeightRamp {
    from: f32,
    to: f32,
    seconds: f32,
    elapsed: f32,
    current: f32,
    active: bool,
}

impl HeightRamp {
    fn begin(&mut self, from: f32, to: f32, seconds: f32) {
        *self = Self {
            from,
            to,
            seconds,
            elapsed: 0.0,
            current: from,
            active: true,
        };
    }

    fn advance(&mut self, dt: f32) {
        if !self.active {
            return;
        }
        self.elapsed = (self.elapsed + dt).min(self.seconds);
        let fraction = self.elapsed / self.seconds;
        self.current = sine_ease(self.from, self.to, fraction);
        self.active = fraction < 1.0;
    }
}

/// What `ReadInput` (0x007EDC60) answers: the yaw, pitch and zoom rates, and the pan with whether a key or the screen's
/// edge gives it (else a drag's movement).
#[derive(Clone, Copy, Debug, Default)]
struct Read {
    yaw: f32,
    pitch: f32,
    zoom: f32,
    pan: [f32; 2],
    pan_key: bool,
}

/// What a controller's update tells the host: the tutorial's zoom-in event is to be sent
/// (`TutorialControl::SendEvent(0x429, 0)`, from `OnZoomChanged` 0x007EE680), and the roof fade's two tests of the
/// camera's height over the focus (`UpdateRoofFade` 0x0076F5A0, by `IsCameraAboveRoofCutoff` 0x0076F6E0: the rig's
/// final place less the focus, its z).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Told {
    pub zoom_in: bool,
    /// The view was reset behind the creature (`ResetBehind` 0x00770FF0), with the rise its `UpdateRoofFade(true)`
    /// tested, at which the roof fade is set at once: the final place the rig's last update left over the focus as it
    /// stood before the reset (the call comes before `ResetBehind` sets the focus).
    pub reset: Option<f32>,
    /// The rise `UpdateRoofFade(false)` tests after `ApplyOrbit` (`CameraControllerExplore::Update` 0x007714B0), where
    /// a change of its answer starts the fade: the final place the rig's last update left, the rig's own update coming
    /// after the controller's, over the focus this update set.
    pub rise: f32,
    /// `TacticalStep` (0x00771060) read the input a second time (`ReadInput` 0x007EDC60, the call through its member
    /// pointer): the look latch, which the host steps once before the update, is stepped again with the frame's mouse,
    /// so an unlatched act button's travel counts the frame's mickeys twice in the tactical view.
    pub read_again: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CameraController {
    /// The zoom setting, -1 (tactical) to 1 (close) (+0x48), and a script's target for it (+0x50, -9999 for none).
    setting: f32,
    script_zoom: Option<f32>,
    /// The followed creature's height, eased: the pivot's z above the focus (+0x2C).
    height: f32,
    /// The key turn's rate, -1 to 1 (+0x6C).
    key_turn: f32,
    /// The next update resets the view behind the creature (+0x25).
    reset_pending: bool,
    /// The rig's tactical sphere test hit (+0x26): lets a zero zoom change through to `OnZoomChanged`.
    blocked: bool,
    /// The pitch lock (+0x5C): the player's pitch input is dropped and the rig blends the pitch by the zoom.
    pitch_lock: bool,
    /// The close pitch in radians (+0x20), handed to the orbit as the close end of its pitch blend.
    close_pitch: f32,
    /// The focus: the point on the ground the camera orbits (+0x70).
    focus: Vec3,
    /// The followed creature's place last frame (+0x80).
    target_was: Vec3,
    /// The view (+0x90): the eased zoom was on the tactical side at the last switch.
    tactical: bool,
    /// The close view's pitch, degrees (+0x94): 85, eased toward 45 while the tactical view is blocked.
    close_pitch_degrees: f32,
    /// The pitch kept at the moment of zooming out, degrees (+0x98, 65505 for none).
    kept_pitch: Option<f32>,
    /// The area is a level of rooms (+0x9D).
    room_level: bool,
    /// The tactical view is blocked (+0x9E): the setting is held at 0.5 until the wide test passes.
    tactical_blocked: bool,
    /// The pan drag's anchor on the screen (+0xE0, +0xE4), none for no drag.
    drag_anchor: Option<[i32; 2]>,
    /// The party's height, eased (+0xE8), and the speed of the pull back toward the party (+0xEC).
    party_height: f32,
    pull_speed: f32,
    /// The focus's two offsets: the drag under way (+0xF0) and the pan kept (+0x100).
    drag: Vec3,
    pan: Vec3,
    focus_ease: VectorEase,
    height_ramp: HeightRamp,
}

/// The constructors (0x007EE9B0, 0x0076F890): the setting at the close end, the close pitch 85 degrees, no kept pitch,
/// no drag, the pitch locked until the first view switch says otherwise.
impl Default for CameraController {
    fn default() -> Self {
        Self {
            setting: 1.0,
            script_zoom: None,
            height: 0.0,
            key_turn: 0.0,
            reset_pending: false,
            blocked: false,
            pitch_lock: true,
            // Written by `UpdatePitch` (0x0076F1B0) before the orbit's pitch blend, its one reader, is on.
            close_pitch: degrees_to_radians(RESET_PITCH),
            focus: Vec3::ZERO,
            target_was: Vec3::ZERO,
            tactical: false,
            close_pitch_degrees: RESET_PITCH,
            kept_pitch: None,
            room_level: false,
            tactical_blocked: false,
            drag_anchor: None,
            party_height: 0.0,
            pull_speed: 0.0,
            drag: Vec3::ZERO,
            pan: Vec3::ZERO,
            focus_ease: VectorEase::default(),
            height_ramp: HeightRamp::default(),
        }
    }
}

impl CameraController {
    /// The zoom setting (+0x48).
    pub fn setting(&self) -> f32 {
        self.setting
    }

    /// The setting put by hand (the remote control's), within its range.
    pub fn set_setting(&mut self, setting: f32) {
        self.setting = setting.clamp(-1.0, 1.0);
    }

    /// `GetFocus` (0x0076EC30, slot 12): the focus, which the pathfinder's far-goal test, the off-screen indicators and the
    /// map read.
    pub fn focus(&self) -> Vec3 {
        self.focus
    }

    /// `IsTacticalView` (0x0076EF10) and `IsTacticalCamera` (0x0076EF50): the view flag.
    pub fn is_tactical_view(&self) -> bool {
        self.tactical
    }

    /// `IsPanDragging` (0x0076EF60, slot 18): a middle drag is anchored.
    pub fn is_pan_dragging(&self) -> bool {
        self.drag_anchor.is_some()
    }

    /// `ScriptCommand::SETCAMERAZOOM` (0x00666790)'s store: the target a script's `SetZoomLevel` leaves, on the setting's
    /// scale.
    pub fn set_script_zoom(&mut self, target: f32) {
        self.script_zoom = Some(target);
    }

    /// The reset byte set (`GameModeController::RequestCameraReset` 0x006949C0 and the load-time sites): the next update
    /// resets the view behind the creature.
    pub fn request_reset(&mut self) {
        self.reset_pending = true;
    }

    /// `GetNormalizedZoom` (0x007EE7D0, over `NormalizeZoom` 0x007EE770 and `GetZoomRange` 0x007EE750, the range being -1
    /// to 1): the setting on the rig's 0 to 1.
    fn normalized_zoom(&self) -> f32 {
        (self.setting + 1.0) / 2.0
    }

    /// `Zoom` (0x007EE7E0): the rig's eased zoom s back on the setting's scale, (1 - s) x least + most x s.
    pub fn zoom(&self, rig: &CameraRig) -> f32 {
        let s = rig.zoom();
        -(1.0 - s) + s
    }

    /// `ClearPan` (0x0076EC00): both offsets zeroed; a drag keeps its anchor.
    fn clear_pan(&mut self) {
        self.pan = Vec3::ZERO;
        self.drag = Vec3::ZERO;
    }

    /// `SyncZoomToScene` (0x0076FD70, slot 5, over the base's 0x007EE980), on entering explore or combat
    /// (`GameModeExplore::RetargetCamera` 0x0070BDF0) and at the load-time sites: the rig's zoom put on the setting
    /// (`CameraRig::SetZoom`, at once where a switch of mode has cleared the orbit), the level's kind kept, and the
    /// creature's place taken as its last.
    pub fn sync_zoom_to_scene(&mut self, rig: &mut CameraRig, room_level: bool, target: Option<Vec3>) {
        rig.set_zoom(self.normalized_zoom());
        self.room_level = room_level;
        if let Some(place) = target {
            self.target_was = place;
        }
    }

    /// `SetTarget` (0x007EE840) past its test of the id, which is the host's: `OnTargetChanged` (0x007709B0, slot 0) for
    /// the creature now followed, `old` the place of the one before if there was one. In the tactical view the pan
    /// becomes the focus less the new creature's place, flat, so the picture stays; in the close view the focus eases
    /// from the old creature ([`Self::begin_focus_ease`]).
    pub fn target_changed(&mut self, new: &Target, old: Option<Vec3>) {
        if self.tactical {
            let off = self.focus - new.place;
            self.pan = Vec3::new(off.x, off.y, 0.0);
        } else if let Some(old) = old {
            self.begin_focus_ease(new, old);
        }
        self.target_was = new.place;
    }

    /// `BeginFocusEase` (0x007707D0), the close view's: from the ease's value if one runs, else from the old creature's
    /// place; within 15 m of the new creature the focus eases there over max(0.3, 0.6 x (1 - d / 15)) s and the pivot's
    /// height ramps with it; beyond, a running ease and ramp stop, and with none the camera cuts.
    fn begin_focus_ease(&mut self, new: &Target, old: Vec3) {
        let running = self.focus_ease.active;
        let from = if running { self.focus_ease.current } else { old };
        let d = from.distance(new.place);
        if d <= FOCUS_EASE_MAX_DISTANCE {
            let seconds = ((1.0 - d / FOCUS_EASE_MAX_DISTANCE) * FOCUS_EASE_SECONDS).max(FOCUS_EASE_MIN_SECONDS);
            self.focus_ease.start(from, new.place, seconds);
            let height = if running { self.height_ramp.current } else { self.height };
            self.height_ramp.begin(height, new.height, seconds);
        } else if running {
            self.focus_ease.active = false;
            self.height_ramp.active = false;
        }
    }

    /// `SnapToTarget` (0x0076FCE0, slot 8), the centring messages': the focus at the creature at once, no pan. A running
    /// ease goes on, and the next update's focus is its value again.
    pub fn snap_to_target(&mut self, target: Vec3) {
        self.focus = target;
        self.clear_pan();
    }

    /// `CameraControllerExplore::Update` (0x007714B0), in the exe's order: the view's switch with the pitch and the field
    /// of view; the base update (the pending reset, the height, the input, the zoom); the focus; the orbit and look-at
    /// records; the rig's collision mode; the release of a blocked tactical view. The zoom step, the close radius and the
    /// far radius the exe writes first are [`ZOOM_STEP`] times the option, [`CLOSE_RADIUS`] and [`FAR_RADIUS`] where used.
    pub fn update(&mut self, rig: &mut CameraRig, frame: &Frame, dt: f32) -> Told {
        self.update_view_switch(rig, dt);
        let mut told = self.base_update(rig, frame, dt);
        told.read_again = self.update_focus(rig, frame, dt);
        self.apply_orbit(rig);
        // `UpdateRoofFade(false)` (0x0076F5A0), the host's fade comparing it.
        told.rise = self.roof_rise(rig);
        self.update_collision_mode(rig);
        if self.tactical_blocked && self.is_tactical_view_clear(rig, frame, true) {
            // `ReleaseBlockedTactical` (0x0076FBC0).
            self.tactical_blocked = false;
            self.setting = -1.0;
        }
        told
    }

    /// `IsCameraAboveRoofCutoff` (0x0076F6E0)'s difference: the rig's final place (+0x70) less the focus, its z alone,
    /// which the roof fade compares with the area's cutoff height.
    fn roof_rise(&self, rig: &CameraRig) -> f32 {
        rig.place[2] - self.focus.z
    }

    /// The rig's tactical sphere test hit this frame (`CameraRig::FlagControllerBlocked` 0x006C2930).
    pub fn flag_blocked(&mut self) {
        self.blocked = true;
    }

    /// `UpdateViewSwitch` (0x0076FBF0), with z the rig's zoom on the setting's scale: z and the setting both under 0.5
    /// with the view still close (zooming out) keeps the rig's pitch, if none is kept, and takes the setting to -1; z
    /// under 0.5 in the tactical view with the setting off -1 (zooming in) lifts the setting to 0.5 at least. Then the
    /// view is z < 0.5, the pitch lock is the view (`SetPitchLockForView` 0x0076EA90), and the pitch and the field of
    /// view follow.
    fn update_view_switch(&mut self, rig: &mut CameraRig, dt: f32) {
        let z = self.zoom(rig);
        if z < CLOSE_VIEW_ZOOM && self.setting < CLOSE_VIEW_ZOOM && !self.tactical {
            if self.kept_pitch.is_none() {
                self.kept_pitch = Some(rig.measured_pitch() * DEGREES_PER_RADIAN as f32);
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
    /// player's. Under it with a pitch kept and z off -1 (going out): the lock is let go and the rig's pitch is the kept
    /// one blended toward 45 degrees. Else (at -1, or coming in): the close pitch eases toward 85, or 45 while the
    /// tactical view is blocked, over 0.1 s; the rig's pitch is set to 45, which with the lock makes the orbit blend it
    /// toward the close pitch by the zoom; the kept pitch is cleared.
    fn update_pitch(&mut self, rig: &mut CameraRig, z: f32, dt: f32) {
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
    /// dropped under the lock, and the rates handed to the rig negated with the lock as the orbit's blend mode; the zoom
    /// change, or a script's zoom, which runs the setting at 1 a second toward the target's side until it passes an end
    /// of its range (the target itself is never tested, the player's zoom is ignored meanwhile, and the load-time step
    /// of 65505 s does not move it); the setting handed to the rig as its zoom; the target of a position blend, if the
    /// rig runs one.
    fn base_update(&mut self, rig: &mut CameraRig, frame: &Frame, dt: f32) -> Told {
        let mut told = Told::default();
        if std::mem::take(&mut self.reset_pending) {
            told.reset = Some(self.roof_rise(rig));
            self.reset_behind(rig, frame);
        }
        self.update_target_height(frame.target.as_ref().map_or(0.0, |t| t.height), dt);
        let read = self.read_input(rig, frame, dt, false);
        let pitch = if self.pitch_lock { 0.0 } else { read.pitch };
        rig.set_input(self.pitch_lock, -read.yaw, -pitch);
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
    fn apply_zoom_delta(&mut self, rig: &CameraRig, frame: &Frame, change: f32) -> bool {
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

    /// `IsTacticalViewClear` (0x0076F380): true in a level of rooms; else the rig's far place must be clear of the level
    /// (`CameraRig::IsSphereClear`), and when `wide` the ray from there to the pivot too (`World::IsRayClear`, mask 0x20).
    fn is_tactical_view_clear(&self, rig: &CameraRig, frame: &Frame, wide: bool) -> bool {
        if self.room_level {
            return true;
        }
        let place = rig.orbit_place(&frame.around);
        let pivot = self.focus + Vec3::new(0.0, 0.0, self.pivot_height(rig));
        CameraRig::is_sphere_clear(&frame.around, place, wide)
            && (!wide
                || frame
                    .around
                    .scene
                    .is_none_or(|scene| scene.ray_clear(place, pivot, TACTICAL_RAY_MASK)))
    }

    /// `ResetBehind` (0x00770FF0, slot 9, over the base's 0x007EE9A0 and its `TurnBehind` 0x007EE880): the yaw behind the
    /// creature's facing;
    /// the pitch from the normalised setting n, (1 - n) x 45 + n x the close pitch (`SetPitchFromZoom` 0x0076F550); no
    /// pan; no collision and no pull-in; in the tactical view the party's height at once.
    fn reset_behind(&mut self, rig: &mut CameraRig, frame: &Frame) {
        if let Some(target) = &frame.target {
            rig.set_yaw(turn_behind(target.forward));
        }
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

    /// `UpdateTargetHeight` (0x007EEA70): the pivot's height moves toward the creature's by min(gap x dt / 0.15, gap), and
    /// is put on it within 1e-6.
    fn update_target_height(&mut self, tall: f32, dt: f32) {
        let gap = (tall - self.height).abs();
        if gap < TARGET_HEIGHT_SNAP {
            self.height = tall;
            return;
        }
        let step = (gap / TARGET_HEIGHT_EASE_SECONDS * dt).min(gap);
        self.height += if self.height > tall { -step } else { step };
    }

    /// `ReadInput` (0x007EDC60), the base update's without the pan and `TacticalStep`'s with it:
    /// 1. the pan keys (inputs 19 to 22: left wins over right, up over down);
    /// 2. latched with the look button down, the mouse's movement (its y not in the tactical view); latched with only the
    ///    pan button down and no pan key, the pan is the movement negated;
    /// 3. for a step above 1e-6 s: the yaw's rate clamp(dx x sensitivity x 0.04 x 0.05 / dt, +-20); with no y movement
    ///    the zoom is the held key's `MouseZoomSensitivity` x dt x 5 (in before out) or the wheel's notches, else the
    ///    pitch's rate as the yaw's; with no yaw, the turn keys' rate, -0.1 or 0.1 at once and 3 a second to 1 (left
    ///    before right, none while latched);
    /// 4. latched, or in the tactical view, the rig's trail is switched off;
    /// 5. the axes' inversions, then the pitch keys' 0.4;
    /// 6. with no pan key, the option on and the pan button up, the screen's edge ([`edge_pan`]); a cursor the input does
    ///    not have clears the pan.
    fn read_input(&mut self, rig: &mut CameraRig, frame: &Frame, dt: f32, pan_asked: bool) -> Read {
        let (input, options) = (&frame.input, &frame.options);
        let mut read = Read::default();
        if pan_asked {
            read.pan_key = input.pan_up || input.pan_down || input.pan_left || input.pan_right;
            read.pan = [
                if input.pan_left {
                    -1.0
                } else {
                    f32::from(u8::from(input.pan_right))
                },
                if input.pan_up {
                    1.0
                } else {
                    -f32::from(u8::from(input.pan_down))
                },
            ];
        }
        let (mut dx, mut dy) = (0, 0);
        if input.latched {
            if input.look {
                dx = input.mouse[0];
                if !self.tactical {
                    dy = input.mouse[1];
                }
            } else if input.pan && pan_asked && !read.pan_key {
                read.pan = [-(input.mouse[0] as f32), -(input.mouse[1] as f32)];
            }
        }
        if dt > MIN_INPUT_STEP {
            let rate = |d: i32| (d as f32 * options.sensitivity * MICKEY / dt).clamp(-ORBIT_RATE_MAX, ORBIT_RATE_MAX);
            read.yaw = rate(dx);
            if dy == 0 {
                read.zoom = if input.zoom_in {
                    options.zoom_sensitivity * dt * ZOOM_KEY_RATE
                } else if input.zoom_out {
                    -(dt * options.zoom_sensitivity * ZOOM_KEY_RATE)
                } else {
                    input.wheel as f32
                };
            } else {
                read.pitch = rate(dy);
            }
            if read.yaw == 0.0 {
                self.key_turn = if input.latched {
                    0.0
                } else if input.turn_left {
                    (self.key_turn - KEY_TURN_GAIN * dt).clamp(-1.0, -KEY_TURN_START)
                } else if input.turn_right {
                    (self.key_turn + KEY_TURN_GAIN * dt).clamp(KEY_TURN_START, 1.0)
                } else {
                    0.0
                };
                read.yaw = self.key_turn;
            }
        }
        if input.latched || self.tactical {
            rig.trail.clear();
        }
        if options.invert_x {
            read.yaw = -read.yaw;
        }
        if options.invert_y {
            read.pitch = -read.pitch;
        }
        if input.pitch_up {
            read.pitch += TILT_KEY_RATE;
        } else if input.pitch_down {
            read.pitch -= TILT_KEY_RATE;
        }
        if pan_asked && !read.pan_key && options.edge_panning && !input.pan {
            read.pan = input.edge.map_or([0.0; 2], |(at, size)| edge_pan(at, size));
            read.pan_key = read.pan != [0.0; 2];
        }
        read
    }

    /// `UpdateFocus` (0x00771250), with a creature followed: the tactical step, the eases' step (`StepFocusEase`
    /// 0x0076FB60: the focus's ease toward the creature's place now, the height's ramp toward the pivot's height now),
    /// then the focus: the ease's value while it runs, else the creature's place plus the two offsets
    /// (`GetFocusOffset` 0x0076EBB0), its z under 0.5 of the zoom blended toward the party's height by the view's blend.
    /// The creature's place is kept as its last.
    fn update_focus(&mut self, rig: &mut CameraRig, frame: &Frame, dt: f32) -> bool {
        let Some(target) = &frame.target else {
            return false;
        };
        let read_again = self.tactical_step(rig, frame, target, dt);
        self.focus_ease.to = target.place;
        self.focus_ease.update(dt);
        self.height_ramp.to = self.height;
        self.height_ramp.advance(dt);
        self.focus = if self.focus_ease.active {
            self.focus_ease.current
        } else {
            let mut focus = target.place + self.pan + self.drag;
            let z = self.zoom(rig);
            if z < CLOSE_VIEW_ZOOM {
                let t = get_view_blend(z);
                focus.z = (1.0 - t) * focus.z + self.party_height * t;
            }
            focus
        };
        self.target_was = target.place;
        read_again
    }

    /// `GetPivotOffset` (0x0076F640, slot 13, over the base's 0x007EDC40): the pivot's height over the focus: the ramp's
    /// value while it runs, else the eased height; under 0.5 of the zoom blended toward 1.8 m by the view's blend.
    pub fn pivot_height(&self, rig: &CameraRig) -> f32 {
        let height = if self.height_ramp.active {
            self.height_ramp.current
        } else {
            self.height
        };
        let z = self.zoom(rig);
        if z < CLOSE_VIEW_ZOOM {
            let t = get_view_blend(z);
            (1.0 - t) * height + t * TACTICAL_HEIGHT
        } else {
            height
        }
    }

    /// `EaseTacticalHeight` (0x00770030): the party's height moves toward [`party_height`] by min(gap x dt / 0.33, gap),
    /// and is put on it within 1e-6; with no member it stays.
    fn ease_tactical_height(&mut self, dt: f32, frame: &Frame) {
        if let Some(goal) = party_height(&frame.party.members) {
            let gap = goal - self.party_height;
            self.party_height = if gap.abs() < PARTY_SNAP {
                goal
            } else {
                self.party_height + gap.signum() * (gap.abs() / PARTY_EASE * dt).min(gap.abs())
            };
        }
    }

    /// `TacticalStep` (0x00771060): the party's height; nothing more while the focus's ease runs. With the setting at
    /// -1: whether the party is in view, the pull to the party, and when in view the pan's input, then the player's pan
    /// (the look button up, and the pan button down or a pan key or edge active) or the keeping in view. With the
    /// setting off -1, any focus offset left starts the ease back to the creature. Whether it read the input (the
    /// setting at -1, no ease and the party in view: [`Told::read_again`]).
    fn tactical_step(&mut self, rig: &mut CameraRig, frame: &Frame, target: &Target, dt: f32) -> bool {
        self.ease_tactical_height(dt, frame);
        if self.focus_ease.active {
            return false;
        }
        if self.setting <= -1.0 {
            let in_view = self.party_in_view(rig, frame, target, None);
            self.pull_to_party(frame, in_view, dt);
            if in_view {
                let read = self.read_input(rig, frame, dt, true);
                if !frame.input.look && (frame.input.pan || read.pan_key) {
                    self.player_pan(rig, frame, target, &read, dt);
                } else {
                    self.keep_in_view(rig, frame, target);
                }
                return true;
            }
        } else if (self.pan + self.drag).length_squared() > 0.0 {
            // `EaseFocusBackToTarget` (0x0076F470): within 60 m the focus eases to the creature over
            // max(0.3, 0.6 x (1 - d / 60)) s; either way the pan is cleared.
            let d = (self.focus - target.place).length();
            if d <= BACK_FAR {
                let seconds = (FOCUS_EASE_SECONDS * (1.0 - d / BACK_FAR)).max(FOCUS_EASE_MIN_SECONDS);
                self.focus_ease.start(self.focus, target.place, seconds);
            }
            self.clear_pan();
        }
        false
    }

    /// `PartyInView` (0x00770230): whether the creature, or failing it any listed member, is on the screen with no
    /// margin (`ObjectScreenPosition` 0x0076EBE0). With a place offered for the focus, each is tested displaced by the
    /// flat way from the offered place to the focus, lengthened by its personal space and 0.5 m: the picture a camera
    /// moved to the offered place would show.
    fn party_in_view(&self, rig: &CameraRig, frame: &Frame, target: &Target, offered: Option<Vec3>) -> bool {
        let shift = |space: f32| {
            offered.map_or(Vec3::ZERO, |offered| {
                let way = Vec3::new(self.focus.x - offered.x, self.focus.y - offered.y, 0.0);
                let length = way.length();
                if length > MIN_WAY {
                    way * (1.0 + (space + MEMBER_MARGIN) / length)
                } else {
                    way
                }
            })
        };
        std::iter::once((target.place, target.space))
            .chain(frame.party.members.iter().map(|m| (m.place, m.space)))
            .any(|(place, space)| on_screen(rig, frame, place + shift(space), NO_MARGIN))
    }

    /// `PullToParty` (0x0076FDD0): with no pan kept (under 1e-6 squared) the speed is 0. Else, toward the member nearest
    /// the focus on the ground: the speed grows by 30 m/s a second while the party is out of view and falls by 900 to
    /// nothing while it is in, and the pan moves along the way from the focus to that member by the speed.
    fn pull_to_party(&mut self, frame: &Frame, in_view: bool, dt: f32) {
        if self.pan.length_squared() < PAN_MIN_SQ {
            self.pull_speed = 0.0;
            return;
        }
        let Some(first) = frame.party.members.first() else {
            return;
        };
        self.pull_speed = if in_view {
            (self.pull_speed - PARTY_PULL * PARTY_PULL * dt).max(0.0)
        } else {
            self.pull_speed + PARTY_PULL * dt
        };
        // Member 0 unless another is strictly nearer than it and than 65505 squared metres (0x0076FE46, 0x0076FECA).
        let (mut best, mut nearest) = (NEAREST_START, first.place);
        for member in &frame.party.members {
            let d = member.place - self.focus;
            let squared = d.x * d.x + d.y * d.y;
            if squared < best {
                best = squared;
                nearest = member.place;
            }
        }
        if self.pull_speed > 0.0 {
            self.pan += (nearest - self.focus).normalized() * (self.pull_speed * dt);
        }
    }

    /// The camera's forward and right on the ground (+0x110, +0x120, which `TacticalStep` makes each frame it pans): the
    /// orientation's y axis flattened and normalised, and its cross with up.
    fn flat_axes(rig: &CameraRig) -> (Vec3, Vec3) {
        let mut forward = rig.orientation.y_axis();
        forward.z = 0.0;
        let forward = forward.normalized();
        (forward, forward.cross(Vec3::new(0.0, 0.0, 1.0)))
    }

    /// `PlayerPan` (0x007703F0). Keys and edge: the kept offset moves along the camera's flat right and forward at 20
    /// m/s, each axis by itself. A middle drag that moved: on its first frame the anchor is the cursor less the pan's
    /// input; the anchor and the cursor are unprojected onto the horizontal plane through the focus, and the drag's
    /// offset is the first point less the second. Either way the kept offset takes the creature's move since last
    /// frame. The new offsets are kept only if the party would stay in view and the camera clear of the level
    /// (`PanClearsLevel` 0x0076F420: true in a level of rooms, else a sphere at the camera's place moved as the offsets
    /// move); otherwise the anchor becomes the cursor and the present drag is folded into the kept offset.
    fn player_pan(&mut self, rig: &CameraRig, frame: &Frame, target: &Target, read: &Read, dt: f32) {
        let (mut pan, mut drag, mut anchor) = (self.pan, self.drag, self.drag_anchor);
        if read.pan_key {
            let (forward, right) = Self::flat_axes(rig);
            let step = PAN_SPEED * dt;
            pan += right * (read.pan[0] * step) + forward * (step * read.pan[1]);
        } else if read.pan != [0.0; 2]
            && let Some(cursor) = frame.input.cursor
        {
            let anchor = *anchor.get_or_insert([cursor[0] - read.pan[0] as i32, cursor[1] - read.pan[1] as i32]);
            let ground = |pixel| (frame.ground_under)(pixel, self.focus.z);
            if let (Some(held), Some(under)) = (ground(anchor), ground(cursor)) {
                drag = Vec3::new(held.x - under.x, held.y - under.y, 0.0);
            }
        }
        pan.x += self.target_was.x - target.place.x;
        pan.y += self.target_was.y - target.place.y;
        let (offsets, present) = (pan + drag, self.pan + self.drag);
        let moved = Vec3::new(
            rig.place[0] + offsets.x - present.x,
            rig.place[1] + offsets.y - present.y,
            rig.place[2],
        );
        if self.party_in_view(rig, frame, target, Some(target.place + offsets))
            && (self.room_level || CameraRig::is_sphere_clear(&frame.around, moved, false))
        {
            self.pan = pan;
            self.drag = drag;
            self.drag_anchor = anchor;
        } else {
            self.drag_anchor = frame.input.cursor;
            self.pan += self.drag;
            self.drag = Vec3::ZERO;
        }
    }

    /// `KeepInView` (0x00770BB0): a drag left over is folded into the kept offset and its anchor cleared. Then the kept
    /// offset takes the creature's flat move since last frame, so the view holds still, where a hostile target is in
    /// the centre (`IsHostileTargetInCentre` 0x00770A10: on the screen inside 33% of its width and height) and every
    /// selected member is on the screen inside a quarter of the width, if the creature moved along the camera's right,
    /// and of the height, if along its forward; or, failing that, where the creature itself is off the screen. Last, the
    /// kept offset is no longer than the creature's flat distance from the focus.
    fn keep_in_view(&mut self, rig: &CameraRig, frame: &Frame, target: &Target) {
        if self.drag_anchor.take().is_some() {
            self.pan += self.drag;
            self.drag = Vec3::ZERO;
        }
        let moved = Vec3::new(
            self.target_was.x - target.place.x,
            self.target_was.y - target.place.y,
            0.0,
        );
        let margins = |fraction: f32| {
            [
                (frame.client[0] * fraction).trunc(),
                (frame.client[1] * fraction).trunc(),
            ]
        };
        let centre = margins(HOSTILE_MARGIN);
        let mut holds = !on_screen(rig, frame, target.place, NO_MARGIN);
        if frame
            .party
            .hostile_targets
            .iter()
            .any(|&hostile| on_screen(rig, frame, hostile, centre))
        {
            let (forward, right) = Self::flat_axes(rig);
            let quarter = margins(SELECTED_MARGIN);
            let along = |axis: Vec3| moved.project_onto(axis).length() > 0.0;
            let margin = [
                if along(right) { quarter[0] } else { 0.0 },
                if along(forward) { quarter[1] } else { 0.0 },
            ];
            holds |= frame
                .party
                .members
                .iter()
                .filter(|m| m.selected)
                .all(|m| on_screen(rig, frame, m.place, margin));
        }
        if holds {
            self.pan += moved;
        }
        let (x, y) = (self.focus.x - target.place.x, self.focus.y - target.place.y);
        if self.pan.length_squared() > x * x + y * y {
            self.pan = Vec3::new(x, y, 0.0);
        }
    }

    /// `ApplyOrbit` (0x0076EFA0): unless the rig has both an orbit and a look-at (a switch of mode removes them), they are
    /// started about the focus; then every frame both are refreshed with the pivot's offset, the radii, the close pitch
    /// and the focus, and the rig's release runs only while no focus ease does.
    fn apply_orbit(&mut self, rig: &mut CameraRig) {
        let offset = Vec3::new(0.0, 0.0, self.pivot_height(rig));
        let (offset4, focus4) = (
            [offset.x, offset.y, offset.z, 0.0],
            [self.focus.x, self.focus.y, self.focus.z, 0.0],
        );
        if !(rig.has_orbit() && rig.has_look_at()) {
            rig.start_orbit(
                NO_OBJECT,
                offset,
                CLOSE_RADIUS,
                FAR_RADIUS,
                self.close_pitch,
                Some(self.focus),
            );
            rig.start_look_at(NO_OBJECT, offset4, Some(focus4));
        }
        rig.set_orbit(offset, CLOSE_RADIUS, FAR_RADIUS, self.close_pitch, self.focus);
        rig.set_look_at(offset4, focus4);
        rig.set_release_allowed(!self.focus_ease.active);
    }

    /// `UpdateCollisionMode` (0x0076F0B0), by the rig's zoom on the setting's scale: off -1, the band under 0.5 and the
    /// close view's pull-in from it; at -1, nothing in a level of rooms, else the tactical test. The pull is kept.
    fn update_collision_mode(&self, rig: &mut CameraRig) {
        let z = self.zoom(rig);
        let mode = if z != -1.0 {
            if z < CLOSE_VIEW_ZOOM {
                CollisionMode::Band
            } else {
                CollisionMode::Close
            }
        } else if self.room_level {
            CollisionMode::Off
        } else {
            CollisionMode::Tactical
        };
        rig.set_collision_mode(mode, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::fixture::Stage;

    /// Fixture: a frame's seconds under the rig's substep, so one update is one substep.
    const SHORT: f32 = 0.01;

    /// A rig with no orbit record whose eased zoom, on the setting's -1 to 1, is `z` (`SetZoom` 0x006C2BF0 writes it at
    /// once where there is no orbit).
    fn rig_zoomed(z: f32) -> CameraRig {
        let mut rig = CameraRig::default();
        rig.set_zoom((z + 1.0) / 2.0);
        rig
    }

    /// `UpdateCollisionMode` (0x0076F0B0) by the rig's eased zoom on the setting's scale, not by the setting or the view
    /// flag: off -1, mode 1 from 0.5 up (0x0076F0F3) and mode 2 under it; at -1 (0x0076F0C9), mode 0 in a level of rooms
    /// and mode 3 outside one. The level's kind counts only at -1.
    #[test]
    fn update_collision_mode_0x0076f0b0_is_by_the_eased_zoom_and_the_levels_kind() {
        for (zoom, rooms, mode) in [
            (0.5, false, CollisionMode::Close),
            (0.75, false, CollisionMode::Close),
            (1.0, false, CollisionMode::Close),
            (1.0, true, CollisionMode::Close),
            (0.49, false, CollisionMode::Band),
            (0.0, false, CollisionMode::Band),
            (0.0, true, CollisionMode::Band),
            (-0.5, false, CollisionMode::Band),
            (-0.999, false, CollisionMode::Band),
            (-1.0, true, CollisionMode::Off),
            (-1.0, false, CollisionMode::Tactical),
        ] {
            // The setting and the view flag say the other view.
            let controller = CameraController {
                room_level: rooms,
                setting: -zoom,
                tactical: zoom >= CLOSE_VIEW_ZOOM,
                ..CameraController::default()
            };
            let mut rig = rig_zoomed(zoom);
            controller.update_collision_mode(&mut rig);
            assert_eq!(rig.collision_mode(), mode, "zoom {zoom}, rooms {rooms}");
        }
    }

    /// `UpdateCollisionMode` (0x0076F0B0) calls `SetCollisionMode` (0x006C2890) without the clear: a pull the close view
    /// left is kept across the change of mode, for the release to let out.
    #[test]
    fn update_collision_mode_0x0076f0b0_keeps_the_pull() {
        /// Fixture: the orbit's one radius, and a wall met halfway along it.
        const RADIUS: f32 = 10.0;
        const WALL: Vec3 = Vec3::new(5.0, 0.0, 0.0);
        let mut stage = Stage::with_scene();
        stage.scene_mut().sweep = Some(WALL);
        let mut rig = CameraRig::default();
        rig.start_orbit(NO_OBJECT, Vec3::ZERO, RADIUS, RADIUS, 1.0, Some(Vec3::ZERO));
        rig.set_collision_mode(CollisionMode::Close, false);
        rig.update_around(SHORT, &stage.around());
        let pull = rig.pull_in();
        assert!(pull > 0.0, "the close view pulled in");
        // The rig's zoom is 0, the tactical end.
        CameraController::default().update_collision_mode(&mut rig);
        assert_eq!((rig.collision_mode(), rig.pull_in()), (CollisionMode::Tactical, pull));
    }

    /// `GameModeExplore::UpdateCamera` (0x0070B6C0) and `CameraRig::FlagControllerBlocked` (0x006C2930): the rig's
    /// tactical sphere test (`UpdateTacticalCollision` 0x006C3180) only raises the controller's byte (+0x26). A place in
    /// the level raises it; a clear place does not lower one still up, which a script's zoom under way leaves up
    /// through the controller's update (`ApplyZoomDelta` 0x007EDBD0, its one reader, is not called then).
    #[test]
    fn flag_controller_blocked_0x006c2930_only_raises_the_flag() {
        let tactical = || {
            (
                CameraController {
                    setting: -1.0,
                    tactical: true,
                    ..CameraController::default()
                },
                rig_zoomed(-1.0),
            )
        };
        let mut solid = Stage::with_scene();
        solid.scene_mut().sphere_blocked_from = Some(0.0);
        let (mut controller, mut rig) = tactical();
        crate::camera::update(&mut controller, &mut rig, &solid.frame(), SHORT);
        assert_eq!(rig.collision_mode(), CollisionMode::Tactical);
        assert!(controller.blocked, "a place in the level raises it");

        let clear = Stage::with_scene();
        let (mut controller, mut rig) = tactical();
        crate::camera::update(&mut controller, &mut rig, &clear.frame(), SHORT);
        assert!(!controller.blocked, "a clear place leaves it down");

        let (mut controller, mut rig) = tactical();
        controller.blocked = true;
        controller.set_script_zoom(-1.0);
        crate::camera::update(&mut controller, &mut rig, &clear.frame(), SHORT);
        assert!(controller.blocked, "a clear place does not lower it");
    }

    /// The focus, its eases, the pan and the input's read: one exe function's rule a test, asked at the function that
    /// holds it.
    mod focus_and_pan {
        use super::super::*;
        use crate::camera::fixture::*;

        /// Fixture: a frame at 60 a second, and a quarter second, whose pan step at 20 m/s is 5 m exactly.
        const FRAME: f32 = 1.0 / 60.0;
        const QUARTER: f32 = 0.25;
        /// Fixture: a pull speed held from the frame before, m/s, under one frame's fall of 900 / 60.
        const SPEED_HELD: f32 = 7.0;
        /// Fixture: a drag's anchor and a cursor, pixels.
        const ANCHOR: [i32; 2] = [100, 200];
        const CURSOR: [i32; 2] = [7, 8];

        fn close(a: f32, b: f32, tolerance: f32) -> bool {
            (a - b).abs() <= tolerance
        }

        /// A rig as made (at the origin, looking along +y, its right +x, 60 degrees) whose zoom is `z` on the
        /// setting's scale: with no orbit `SetZoom` (0x006C2BF0) writes it at once.
        fn rig_at(z: f32) -> CameraRig {
            let mut rig = CameraRig::default();
            rig.set_zoom((z + 1.0) / 2.0);
            rig
        }

        /// The eye the on-screen tests look from, 2 m up, and the rig there, looking along +y.
        fn eye() -> Vec3 {
            Vec3::new(0.0, 0.0, 2.0)
        }

        fn rig_seeing() -> CameraRig {
            let mut rig = rig_at(-1.0);
            rig.place = [eye().x, eye().y, eye().z, 0.0];
            rig
        }

        /// A creature 30 m ahead of the eye at its height: the screen's centre.
        fn creature() -> Target {
            target_at(Vec3::new(0.0, 30.0, 2.0))
        }

        /// A creature behind the eye: off the screen.
        fn creature_behind() -> Target {
            target_at(Vec3::new(0.0, -30.0, 2.0))
        }

        /// The point at the creature's depth that the eye's camera projects to the pixel (x, y).
        fn at_pixel(x: f32, y: f32) -> Vec3 {
            let half = (degrees_to_radians(FOV_CLOSE) / 2.0).tan();
            let depth = creature().place.y - eye().y;
            Vec3::new(
                eye().x + (x / CLIENT[0] * 2.0 - 1.0) * half * (CLIENT[0] / CLIENT[1]) * depth,
                eye().y + depth,
                eye().z + (1.0 - y / CLIENT[1] * 2.0) * half * depth,
            )
        }

        /// A controller whose focus ease and height ramp run, a fifth through, the ease's value at `current` and the
        /// ramp's at 0.9.
        fn easing_at(current: Vec3) -> CameraController {
            CameraController {
                focus_ease: VectorEase {
                    from: Vec3::new(9.0, 9.0, 9.0),
                    to: Vec3::ZERO,
                    seconds: 0.5,
                    elapsed: 0.1,
                    current,
                    active: true,
                },
                height_ramp: HeightRamp {
                    from: 2.0,
                    to: TALL,
                    seconds: 0.5,
                    elapsed: 0.1,
                    current: 0.9,
                    active: true,
                },
                ..CameraController::default()
            }
        }

        // `SnapToTarget` (0x0076FCE0).

        /// `SnapToTarget` (0x0076FCE0) writes the focus and the offsets only: the creature's last place (+0x80), which
        /// `KeepInView` reads next frame, is left.
        #[test]
        fn snap_to_target_0x0076fce0_keeps_the_last_targets_place() {
            let was = Vec3::new(1.0, 2.0, 0.0);
            let mut c = CameraController {
                target_was: was,
                ..CameraController::default()
            };
            c.snap_to_target(Vec3::new(30.0, 40.0, 0.0));
            assert_eq!(c.target_was, was);
        }

        /// `SnapToTarget` (0x0076FCE0) through `ClearPan` (0x0076EC00): both offsets (+0x100, +0xF0) are zeroed, the
        /// kept one's height with it, and the drag's anchor is left, so `IsPanDragging` (0x0076EF60) still answers
        /// true.
        #[test]
        fn snap_to_target_0x0076fce0_clears_the_pan_and_the_grabs_drag() {
            let mut c = CameraController {
                pan: Vec3::new(3.0, -4.0, 0.5),
                drag: Vec3::new(1.0, 2.0, 0.0),
                drag_anchor: Some(ANCHOR),
                ..CameraController::default()
            };
            c.snap_to_target(Vec3::ZERO);
            assert_eq!((c.pan, c.drag), (Vec3::ZERO, Vec3::ZERO));
            assert_eq!(c.drag_anchor, Some(ANCHOR));
            assert!(c.is_pan_dragging());
        }

        /// `SnapToTarget` (0x0076FCE0) stops neither the focus ease nor the height ramp, and the next `UpdateFocus`
        /// (0x00771250) takes the ease's value again, not the snapped creature's place.
        #[test]
        fn snap_to_target_0x0076fce0_a_running_ease_goes_on_and_takes_the_focus_back() {
            let mut c = easing_at(Vec3::new(1.0, 1.0, 1.0));
            let (ease, ramp) = (c.focus_ease, c.height_ramp);
            let at = Vec3::new(20.0, 0.0, 0.0);
            c.snap_to_target(at);
            assert_eq!(c.focus, at);
            assert_eq!((c.focus_ease, c.height_ramp), (ease, ramp));
            let stage = Stage {
                target: Some(target_at(at)),
                ..Stage::default()
            };
            c.update_focus(&mut rig_at(1.0), &stage.frame(), 0.01);
            assert_ne!(c.focus, at, "the ease's place, not the snapped creature's");
            assert_eq!(c.focus, c.focus_ease.current);
        }

        // `BeginFocusEase` (0x007707D0).

        /// `BeginFocusEase` (0x007707D0): with no ease running the ease begins at the old creature's place, nothing
        /// elapsed, its value the start.
        #[test]
        fn begin_focus_ease_0x007707d0_near_begins_at_the_old_creature() {
            let from = Vec3::new(1.0, 2.0, 0.0);
            let mut c = CameraController::default();
            c.begin_focus_ease(&target_at(Vec3::new(4.0, 6.0, 0.0)), from);
            assert!(c.focus_ease.active);
            assert_eq!((c.focus_ease.from, c.focus_ease.elapsed), (from, 0.0));
            assert_eq!(c.focus_ease.current, from);
        }

        /// `BeginFocusEase` (0x007707D0): the length is max(0.3, 0.6 x (1 - d / 15)) for the distance d, and the
        /// threshold is d <= 15: exactly 15 m still eases, over the floor, and ramps.
        #[test]
        fn begin_focus_ease_0x007707d0_length_falls_with_distance_to_a_floor() {
            let begun = |d: f32| {
                let mut c = CameraController::default();
                c.begin_focus_ease(&target_at(Vec3::new(d, 0.0, 0.0)), Vec3::ZERO);
                c
            };
            assert_eq!(begun(0.0).focus_ease.seconds, FOCUS_EASE_SECONDS);
            let third = begun(5.0).focus_ease.seconds;
            assert!(close(third, 0.4, 1e-6), "{third}");
            for (name, d) in [
                ("half the distance", 7.5),
                ("two thirds", 10.0),
                ("exactly the distance", FOCUS_EASE_MAX_DISTANCE),
            ] {
                let c = begun(d);
                assert!(c.focus_ease.active && c.height_ramp.active, "{name}");
                assert_eq!(c.focus_ease.seconds, FOCUS_EASE_MIN_SECONDS, "{name}");
            }
        }

        /// `BeginFocusEase` (0x007707D0): with no ease running the height ramp begins at the controller's eased height
        /// (+0x2C), not at a value an old ramp left, toward the new creature's height over the ease's length.
        #[test]
        fn begin_focus_ease_0x007707d0_ramp_begins_at_the_cameras_height() {
            let mut c = CameraController {
                height: 1.7,
                height_ramp: HeightRamp {
                    current: 0.9,
                    ..HeightRamp::default()
                },
                ..CameraController::default()
            };
            let new = Target {
                height: 1.2,
                ..target_at(Vec3::new(3.0, 4.0, 0.0))
            };
            c.begin_focus_ease(&new, Vec3::ZERO);
            assert_eq!(
                c.height_ramp,
                HeightRamp {
                    from: 1.7,
                    to: 1.2,
                    seconds: c.focus_ease.seconds,
                    elapsed: 0.0,
                    current: 1.7,
                    active: true,
                }
            );
        }

        /// `BeginFocusEase` (0x007707D0): with an ease running the new one starts from the ease's present value, not
        /// the old creature's place, its length by that distance, and the ramp from the ramp's present value.
        #[test]
        fn begin_focus_ease_0x007707d0_running_starts_from_the_eased_place() {
            let mut c = easing_at(Vec3::ZERO);
            c.begin_focus_ease(&target_at(Vec3::new(3.0, 4.0, 0.0)), Vec3::new(100.0, 0.0, 0.0));
            assert_eq!((c.focus_ease.from, c.focus_ease.elapsed), (Vec3::ZERO, 0.0));
            assert!(close(c.focus_ease.seconds, 0.4, 1e-6), "{}", c.focus_ease.seconds);
            assert_eq!(
                c.height_ramp,
                HeightRamp {
                    from: 0.9,
                    to: TALL,
                    seconds: c.focus_ease.seconds,
                    elapsed: 0.0,
                    current: 0.9,
                    active: true,
                }
            );
        }

        /// `BeginFocusEase` (0x007707D0): running and beyond 15 m, the ease and the ramp are both stopped, their
        /// values left.
        #[test]
        fn begin_focus_ease_0x007707d0_running_and_far_stops_the_ease() {
            let mut c = easing_at(Vec3::ZERO);
            c.begin_focus_ease(&target_at(Vec3::new(20.0, 0.0, 0.0)), Vec3::new(19.0, 0.0, 0.0));
            assert!(!c.focus_ease.active && !c.height_ramp.active);
            assert_eq!((c.focus_ease.current, c.height_ramp.current), (Vec3::ZERO, 0.9));
        }

        /// `BeginFocusEase` (0x007707D0): idle and beyond 15 m nothing is written (the exit at 0x007709A1), and a ramp
        /// still running with no ease is not stopped.
        #[test]
        fn begin_focus_ease_0x007707d0_idle_and_far_changes_nothing() {
            let far = target_at(Vec3::new(16.0, 0.0, 0.0));
            let idle = CameraController {
                height: 1.7,
                ..CameraController::default()
            };
            let mut c = idle.clone();
            c.begin_focus_ease(&far, Vec3::ZERO);
            assert_eq!(c, idle);
            let mut ramping = easing_at(Vec3::new(1.0, 1.0, 1.0));
            ramping.focus_ease.active = false;
            let mut c = ramping.clone();
            c.begin_focus_ease(&far, Vec3::ZERO);
            assert_eq!(c, ramping);
            assert!(c.height_ramp.active);
        }

        /// `BeginFocusEase` (0x007707D0): the distance is in three dimensions, from the ease's value when one runs:
        /// 5 m of height shortens the ease, 12 m across and 12 m up cuts.
        #[test]
        fn begin_focus_ease_0x007707d0_distance_counts_height() {
            let mut c = CameraController::default();
            c.begin_focus_ease(&target_at(Vec3::new(0.0, 0.0, 5.0)), Vec3::ZERO);
            assert!(close(c.focus_ease.seconds, 0.4, 1e-6), "{}", c.focus_ease.seconds);
            let mut c = CameraController::default();
            c.begin_focus_ease(&target_at(Vec3::new(12.0, 0.0, 12.0)), Vec3::ZERO);
            assert!(!c.focus_ease.active && !c.height_ramp.active);
            let mut c = easing_at(Vec3::new(0.0, 0.0, -12.0));
            c.begin_focus_ease(&target_at(Vec3::new(12.0, 0.0, 0.0)), Vec3::ZERO);
            assert!(!c.focus_ease.active && !c.height_ramp.active);
        }

        /// `BeginFocusEase` (0x007707D0) over `VectorEase::Start` (0x0076EE00), which puts the ease's value on its
        /// start: a second switch before any step starts where the first did.
        #[test]
        fn begin_focus_ease_0x007707d0_a_second_switch_before_a_step_starts_where_the_first_did() {
            let mut c = CameraController::default();
            c.begin_focus_ease(&target_at(Vec3::new(3.0, 0.0, 0.0)), Vec3::ZERO);
            c.begin_focus_ease(&target_at(Vec3::new(3.0, 4.0, 0.0)), Vec3::new(3.0, 0.0, 0.0));
            assert_eq!(c.focus_ease.from, Vec3::ZERO);
            assert!(close(c.focus_ease.seconds, 0.4, 1e-6), "{}", c.focus_ease.seconds);
        }

        // `OnTargetChanged` (0x007709B0).

        /// The tactical view with a focus and a kept offset.
        fn tactical_focused() -> CameraController {
            CameraController {
                tactical: true,
                focus: Vec3::new(10.0, 10.0, 3.0),
                pan: Vec3::new(1.0, 2.0, 0.5),
                ..CameraController::default()
            }
        }

        /// `OnTargetChanged` (0x007709B0), tactical: the kept offset becomes the focus less the new creature's place,
        /// x and y exactly.
        #[test]
        fn on_target_changed_0x007709b0_tactical_pan_is_focus_less_creature() {
            let mut c = tactical_focused();
            c.target_changed(&target_at(Vec3::new(4.0, 6.0, 1.0)), Some(Vec3::ZERO));
            assert_eq!((c.pan.x, c.pan.y), (6.0, 4.0));
        }

        /// `OnTargetChanged` (0x007709B0), tactical: the kept offset's height is written 0, whatever the focus's and
        /// the creature's heights and the height it had.
        #[test]
        fn on_target_changed_0x007709b0_tactical_zeroes_the_pan_height() {
            let mut c = tactical_focused();
            c.target_changed(&target_at(Vec3::new(4.0, 6.0, 1.0)), Some(Vec3::ZERO));
            assert_eq!(c.pan.z, 0.0);
        }

        /// `OnTargetChanged` (0x007709B0), tactical: only the kept offset (+0x100) is written; a drag under way
        /// (+0xF0) and its anchor are left.
        #[test]
        fn on_target_changed_0x007709b0_tactical_keeps_a_grabs_drag() {
            let drag = Vec3::new(0.5, -1.0, 0.0);
            let mut c = CameraController {
                drag,
                drag_anchor: Some(ANCHOR),
                ..tactical_focused()
            };
            c.target_changed(&target_at(Vec3::new(4.0, 6.0, 1.0)), Some(Vec3::ZERO));
            assert_eq!((c.drag, c.drag_anchor), (drag, Some(ANCHOR)));
            assert_eq!(c.pan, Vec3::new(6.0, 4.0, 0.0));
        }

        /// `OnTargetChanged` (0x007709B0), close view: the ease begins from the old creature and the offsets are left.
        #[test]
        fn on_target_changed_0x007709b0_close_view_eases_and_leaves_the_pan() {
            let mut c = CameraController {
                tactical: false,
                ..tactical_focused()
            };
            c.target_changed(&target_at(Vec3::new(3.0, 4.0, 0.0)), Some(Vec3::ZERO));
            assert_eq!(c.pan, Vec3::new(1.0, 2.0, 0.5));
            assert!(c.focus_ease.active);
            assert_eq!((c.focus_ease.from, c.focus_ease.elapsed), (Vec3::ZERO, 0.0));
        }

        /// `OnTargetChanged` (0x007709B0), either view: the new creature's place is stored as its last (+0x80), so the
        /// next `KeepInView` sees no move.
        #[test]
        fn on_target_changed_0x007709b0_stores_the_new_creatures_place() {
            let live = Vec3::new(40.0, -3.0, 1.0);
            for tactical in [false, true] {
                let mut c = CameraController {
                    tactical,
                    ..tactical_focused()
                };
                c.target_changed(&target_at(live), Some(Vec3::ZERO));
                assert_eq!(c.target_was, live, "tactical {tactical}");
            }
        }

        /// `OnTargetChanged` (0x007709B0), tactical: no ease begins, and one running, with its ramp, is left running
        /// even past 15 m.
        #[test]
        fn on_target_changed_0x007709b0_tactical_begins_no_ease() {
            let mut c = tactical_focused();
            c.target_changed(&target_at(Vec3::new(3.0, 4.0, 0.0)), Some(Vec3::ZERO));
            assert!(!c.focus_ease.active && !c.height_ramp.active);
            let mut c = CameraController {
                tactical: true,
                ..easing_at(Vec3::new(1.0, 1.0, 1.0))
            };
            let (ease, ramp) = (c.focus_ease, c.height_ramp);
            c.target_changed(&target_at(Vec3::new(30.0, 0.0, 0.0)), Some(Vec3::ZERO));
            assert_eq!((c.focus_ease, c.height_ramp), (ease, ramp));
        }

        /// `OnTargetChanged` (0x007709B0): the branch is chosen by the view flag (+0x90) alone, not by the setting.
        #[test]
        fn on_target_changed_0x007709b0_the_view_flag_chooses_the_branch() {
            for setting in [-1.0, 1.0] {
                for tactical in [true, false] {
                    let mut c = CameraController {
                        tactical,
                        setting,
                        ..tactical_focused()
                    };
                    c.target_changed(&target_at(Vec3::new(4.0, 6.0, 1.0)), Some(Vec3::ZERO));
                    let wrote_pan = c.pan == Vec3::new(6.0, 4.0, 0.0);
                    let kept_pan = c.pan == Vec3::new(1.0, 2.0, 0.5);
                    assert_eq!(
                        (wrote_pan, kept_pan, c.focus_ease.active),
                        (tactical, !tactical, !tactical),
                        "tactical {tactical}, setting {setting}"
                    );
                }
            }
        }

        // `UpdateViewSwitch` (0x0076FBF0).

        /// `UpdateViewSwitch` (0x0076FBF0), by the rig's zoom z on the setting's scale, the setting and the view flag:
        /// z and the setting both under 0.5 with the view close snaps the setting to -1 and keeps a pitch; z under 0.5
        /// in the tactical view lifts a setting off -1 to 0.5 at least; else the setting is left. The flag after is
        /// z < 0.5, the line itself being the close view.
        #[test]
        fn update_view_switch_0x0076fbf0_the_setting_and_the_flag_by_case() {
            for (name, z, setting, tactical, want) in [
                (
                    "zooming out, the zoom not yet under the line",
                    0.9,
                    0.4,
                    false,
                    (0.4, false, false),
                ),
                (
                    "close and at rest on the line's setting",
                    0.6,
                    0.5,
                    false,
                    (0.5, false, false),
                ),
                (
                    "going out, the zoom just under the line",
                    0.49,
                    0.4,
                    false,
                    (-1.0, true, true),
                ),
                (
                    "going out, a setting just under the line",
                    0.3,
                    0.49,
                    false,
                    (-1.0, true, true),
                ),
                (
                    "going out, a setting at the middle",
                    0.3,
                    0.0,
                    false,
                    (-1.0, true, true),
                ),
                (
                    "going out, a setting near the end",
                    0.3,
                    -0.9,
                    false,
                    (-1.0, true, true),
                ),
                ("tactical, the setting at the end", 0.4, -1.0, true, (-1.0, true, false)),
                (
                    "tactical in the band, the setting at the end",
                    0.0,
                    -1.0,
                    true,
                    (-1.0, true, false),
                ),
                (
                    "coming in from the end of the zoom",
                    -1.0,
                    -0.9,
                    true,
                    (0.5, true, false),
                ),
                (
                    "coming in, a setting under the line",
                    -0.5,
                    0.4,
                    true,
                    (0.5, true, false),
                ),
                (
                    "coming in, a setting under the middle",
                    0.0,
                    -0.5,
                    true,
                    (0.5, true, false),
                ),
                (
                    "coming in, a setting above the line is left",
                    0.2,
                    0.8,
                    true,
                    (0.8, true, false),
                ),
                (
                    "coming in, a setting near the close end is left",
                    0.0,
                    0.9,
                    true,
                    (0.9, true, false),
                ),
                (
                    "close flag, the setting on the line",
                    0.0,
                    CLOSE_VIEW_ZOOM,
                    false,
                    (CLOSE_VIEW_ZOOM, true, false),
                ),
                (
                    "close flag, the setting above the line",
                    0.49,
                    0.8,
                    false,
                    (0.8, true, false),
                ),
                (
                    "the zoom on the line clears the flag",
                    0.5,
                    0.8,
                    true,
                    (0.8, false, false),
                ),
                (
                    "on the line, a tactical setting is left",
                    CLOSE_VIEW_ZOOM,
                    -1.0,
                    true,
                    (-1.0, false, false),
                ),
                (
                    "over the line, a low setting is left",
                    0.7,
                    0.2,
                    false,
                    (0.2, false, false),
                ),
                (
                    "at the close end, a low setting is left",
                    1.0,
                    -0.5,
                    true,
                    (-0.5, false, false),
                ),
            ] {
                let mut c = CameraController {
                    setting,
                    tactical,
                    ..CameraController::default()
                };
                c.update_view_switch(&mut rig_at(z), 0.0);
                assert_eq!((c.setting, c.tactical, c.kept_pitch.is_some()), want, "{name}");
            }
        }

        /// `UpdateViewSwitch` (0x0076FBF0): the pitch kept on zooming out is the rig's measured pitch in degrees, and a
        /// pitch already kept is not overwritten.
        #[test]
        fn update_view_switch_keeps_the_pitch_in_degrees_only_once() {
            for (name, kept, want) in [
                ("none kept", None, 1.0 * DEGREES_PER_RADIAN as f32),
                ("one kept", Some(30.0), 30.0),
            ] {
                let mut c = CameraController {
                    setting: 0.3,
                    tactical: false,
                    kept_pitch: kept,
                    ..CameraController::default()
                };
                let mut rig = rig_at(0.4);
                rig.set_pitch(1.0);
                c.update_view_switch(&mut rig, 0.0);
                assert_eq!(c.setting, -1.0, "{name}");
                assert_eq!(c.kept_pitch, Some(want), "{name}");
            }
        }

        /// `SetPitchLockForView` (0x0076EA90) under `UpdateViewSwitch` (0x0076FBF0): the pitch lock is the new view
        /// flag, cleared in the close view and set in the tactical one.
        #[test]
        fn update_view_switch_locks_the_pitch_by_the_flag() {
            let mut c = CameraController {
                setting: 0.9,
                tactical: true,
                pitch_lock: true,
                ..CameraController::default()
            };
            c.update_view_switch(&mut rig_at(0.9), 0.0);
            assert_eq!((c.tactical, c.pitch_lock), (false, false));
            let mut c = CameraController {
                setting: -1.0,
                tactical: true,
                pitch_lock: false,
                ..CameraController::default()
            };
            c.update_view_switch(&mut rig_at(-1.0), 0.0);
            assert_eq!((c.tactical, c.pitch_lock), (true, true));
        }

        // `CameraControllerExplore::Update` (0x007714B0), its order.

        /// `CameraControllerExplore::Update` (0x007714B0): the view switch steps the close pitch before the base
        /// update's `OnZoomChanged` (0x0076FAA0) blocks the view, so the frame that blocks it still eases the close
        /// pitch toward 85 degrees and only the next eases it toward 45.
        #[test]
        fn update_view_switch_steps_the_pitch_before_the_input_blocks_the_view() {
            let mut c = CameraController {
                setting: -1.0,
                tactical: true,
                close_pitch_degrees: 60.0,
                blocked: true,
                ..CameraController::default()
            };
            let mut rig = rig_at(-1.0);
            c.apply_orbit(&mut rig);
            let stage = Stage {
                scene: Some(Scene {
                    sphere_blocked_from: Some(0.0),
                    ..Scene::default()
                }),
                ..Stage::default()
            };
            c.update(&mut rig, &stage.frame(), FRAME);
            assert!(c.tactical_blocked);
            let first = c.close_pitch_degrees;
            assert!(first > 60.0 && first < RESET_PITCH, "{first}");
            c.update(&mut rig, &stage.frame(), FRAME);
            assert!(c.close_pitch_degrees < first, "{}", c.close_pitch_degrees);
        }

        /// `CameraControllerExplore::Update` (0x007714B0) over `CameraRig::SetZoom` (0x006C2BF0): the base update
        /// hands the setting to the rig before `ApplyOrbit` (0x0076EFA0) starts the orbit anew, so a notch in the
        /// first update after a switch of mode is on the rig's zoom at once, and the orbit starts at rest on it.
        #[test]
        fn set_zoom_0x006c2bf0_a_notch_in_the_first_update_after_a_switch_is_not_eased() {
            let mut c = CameraController {
                setting: 0.9,
                ..CameraController::default()
            };
            let mut rig = rig_at(0.9);
            let stage = Stage {
                input: Input {
                    wheel: -1,
                    ..Input::default()
                },
                ..Stage::default()
            };
            c.update(&mut rig, &stage.frame(), FRAME);
            assert!(c.setting < 0.9);
            assert!(
                close(c.zoom(&rig), c.setting, 1e-6),
                "{} against {}",
                c.zoom(&rig),
                c.setting
            );
            let orbit = rig.orbit().expect("the update starts the orbit");
            assert_eq!((orbit.zoom_target, orbit.zoom_speed), (rig.zoom(), 0.0));
        }

        // `UpdatePitch` (0x0076F1B0).

        /// A pitch kept, a close pitch off its goals and the lock on; and a rig with no orbit whose pitch is 1 radian.
        fn pitched() -> CameraController {
            CameraController {
                kept_pitch: Some(60.0),
                close_pitch_degrees: 50.0,
                pitch_lock: true,
                ..CameraController::default()
            }
        }

        fn rig_pitched() -> CameraRig {
            let mut rig = CameraRig::default();
            rig.set_pitch(1.0);
            rig
        }

        /// The cosine of the pitch the rig keeps for its far place (+0x50): the height of `GetOrbitPlace`
        /// (0x006C3270) for a rig with no orbit, whose far radius is 1.
        fn far_pitch_cosine(rig: &CameraRig) -> f32 {
            rig.orbit_place(&Around::nothing()).z
        }

        /// `UpdatePitch` (0x0076F1B0): at and above 0.5 it writes only the rig's limits: the rig's pitch, the kept
        /// pitch, the close pitch and the lock are left.
        #[test]
        fn update_pitch_0x0076f1b0_leaves_the_close_view_alone() {
            for z in [CLOSE_VIEW_ZOOM, 0.9, 1.0] {
                let (mut c, mut rig) = (pitched(), rig_pitched());
                c.update_pitch(&mut rig, z, 0.1);
                assert_eq!(c, pitched(), "z {z}");
                assert_eq!(rig.measured_pitch(), 1.0, "z {z}");
            }
        }

        /// `UpdatePitch` (0x0076F1B0), going out with a pitch kept: the rig's pitch, measured and kept for the far
        /// place alike, is (1 - t) x the kept pitch + 45 t degrees for the view's blend t.
        #[test]
        fn update_pitch_0x0076f1b0_blends_the_kept_pitch_to_the_tactical_one() {
            for (z, want) in [(-0.25, 52.5), (0.2, 57.0), (-0.999, 45.01)] {
                let (mut c, mut rig) = (pitched(), rig_pitched());
                c.update_pitch(&mut rig, z, 0.1);
                let want = degrees_to_radians(want);
                assert!(
                    close(rig.measured_pitch(), want, 1e-5),
                    "z {z}: {}",
                    rig.measured_pitch()
                );
                assert!(close(far_pitch_cosine(&rig), want.cos(), 1e-5), "z {z}");
            }
        }

        /// `UpdatePitch` (0x0076F1B0): the kept branch clears the pitch lock and leaves the kept pitch and the close
        /// pitch.
        #[test]
        fn update_pitch_0x0076f1b0_the_kept_branch_lets_the_lock_go() {
            let (mut c, mut rig) = (pitched(), rig_pitched());
            c.update_pitch(&mut rig, 0.0, 0.1);
            assert!(!c.pitch_lock);
            assert_eq!((c.kept_pitch, c.close_pitch_degrees), (Some(60.0), 50.0));
        }

        /// `UpdatePitch` (0x0076F1B0): at -1, with no pitch kept, or for a NaN zoom, the kept pitch is cleared and the
        /// rig's pitch, measured and kept, is set to 45 degrees.
        #[test]
        fn update_pitch_0x0076f1b0_otherwise_clears_the_kept_pitch_and_sets_45() {
            for (z, kept) in [(-1.0, Some(60.0)), (0.0, None), (f32::NAN, Some(60.0))] {
                let mut c = CameraController {
                    kept_pitch: kept,
                    ..pitched()
                };
                let mut rig = rig_pitched();
                c.update_pitch(&mut rig, z, 0.1);
                assert_eq!(c.kept_pitch, None, "z {z}");
                let tactical = degrees_to_radians(TACTICAL_PITCH);
                assert_eq!(rig.measured_pitch(), tactical, "z {z}");
                assert!(close(far_pitch_cosine(&rig), tactical.cos(), 1e-6), "z {z}");
            }
        }

        /// The close pitch, degrees, after one `UpdatePitch` at the tactical end from `close`.
        fn eased_close_pitch(close: f32, blocked: bool, dt: f32) -> f32 {
            let mut c = CameraController {
                close_pitch_degrees: close,
                tactical_blocked: blocked,
                ..CameraController::default()
            };
            c.update_pitch(&mut CameraRig::default(), -1.0, dt);
            c.close_pitch_degrees
        }

        /// `UpdatePitch` (0x0076F1B0): the close pitch eases toward 85 degrees, or 45 while the tactical view is
        /// blocked, by the gap over 0.1 s times the frame, never past the goal.
        #[test]
        fn update_pitch_0x0076f1b0_eases_the_close_pitch_to_its_goal() {
            let step = |gap: f32, dt: f32| gap / CLOSE_PITCH_EASE * dt;
            let gap = RESET_PITCH - TACTICAL_PITCH;
            assert!(close(
                eased_close_pitch(TACTICAL_PITCH, false, 0.01),
                TACTICAL_PITCH + step(gap, 0.01),
                1e-4
            ));
            assert!(close(
                eased_close_pitch(RESET_PITCH, true, 0.01),
                RESET_PITCH - step(gap, 0.01),
                1e-4
            ));
            assert_eq!(eased_close_pitch(TACTICAL_PITCH, false, 1.0), RESET_PITCH);
            assert_eq!(eased_close_pitch(RESET_PITCH, true, 1.0), TACTICAL_PITCH);
        }

        /// `UpdatePitch` (0x0076F1B0): a close pitch on its goal stays there for any frame.
        #[test]
        fn update_pitch_0x0076f1b0_a_close_pitch_at_its_goal_stays() {
            for (close, blocked) in [(RESET_PITCH, false), (TACTICAL_PITCH, true)] {
                for dt in [0.0, 0.01, 1.0] {
                    assert_eq!(eased_close_pitch(close, blocked, dt), close, "dt {dt}");
                }
            }
        }

        /// `UpdatePitch` (0x0076F1B0): the ease steps down from above the goal and up from below it.
        #[test]
        fn update_pitch_0x0076f1b0_eases_down_from_above_and_up_from_below() {
            let above = eased_close_pitch(100.0, false, 0.01);
            assert!(
                close(above, 100.0 - (100.0 - RESET_PITCH) / CLOSE_PITCH_EASE * 0.01, 1e-4),
                "{above}"
            );
            let below = eased_close_pitch(50.0, false, 0.01);
            assert!(
                close(below, 50.0 + (RESET_PITCH - 50.0) / CLOSE_PITCH_EASE * 0.01, 1e-4),
                "{below}"
            );
        }

        /// `UpdatePitch` (0x0076F1B0): the kept branch needs the zoom strictly above -1: at -1 the kept pitch is
        /// cleared and the lock stays, a thousandth above it is kept and the lock let go.
        #[test]
        fn update_pitch_0x0076f1b0_the_kept_branch_is_strictly_above_the_end() {
            let (mut end, mut rig) = (pitched(), rig_pitched());
            end.update_pitch(&mut rig, -1.0, 0.1);
            assert_eq!((end.kept_pitch, end.pitch_lock), (None, true));
            let (mut above, mut rig) = (pitched(), rig_pitched());
            above.update_pitch(&mut rig, -0.999, 0.1);
            assert_eq!((above.kept_pitch, above.pitch_lock), (Some(60.0), false));
        }

        // `EaseTacticalHeight` (0x00770030).

        /// The party's eased height after one `EaseTacticalHeight` of `dt` from `from`, the members at those heights.
        fn eased_party_height(from: f32, heights: &[f32], dt: f32) -> f32 {
            let stage = Stage {
                party: Party {
                    members: heights
                        .iter()
                        .map(|&z| member_at(Vec3::new(0.0, 0.0, z), false))
                        .collect(),
                    hostile_targets: Vec::new(),
                },
                ..Stage::default()
            };
            let mut c = CameraController {
                party_height: from,
                ..CameraController::default()
            };
            c.ease_tactical_height(dt, &stage.frame());
            c.party_height
        }

        /// `EaseTacticalHeight` (0x00770030): with no member the height is left; within 1e-6 of the goal it is put on
        /// it; else it steps by the gap over 0.33 s times the frame, the whole gap at most, down as well as up.
        #[test]
        fn ease_tactical_height_0x00770030_the_step_by_case() {
            let within = 1.0 - PARTY_SNAP / 2.0;
            assert!(within != 1.0 && (1.0 - within).abs() < PARTY_SNAP);
            for (name, from, heights, dt, want) in [
                ("no member leaves the height", 2.0, &[][..], FRAME, 2.0),
                (
                    "a height within the least gap is put on the goal",
                    within,
                    &[1.0][..],
                    FRAME,
                    1.0,
                ),
                (
                    "eases by the gap over its time",
                    0.0,
                    &[3.0][..],
                    FRAME,
                    3.0 / PARTY_EASE * FRAME,
                ),
                ("never past the goal", 0.0, &[3.0][..], 1.0, 3.0),
                (
                    "a height above the goal steps down",
                    6.0,
                    &[3.0][..],
                    FRAME,
                    6.0 - 3.0 / PARTY_EASE * FRAME,
                ),
            ] {
                assert_eq!(eased_party_height(from, heights, dt), want, "{name}");
            }
        }

        // `PlayerPan` (0x007703F0) and `PanClearsLevel` (0x0076F420).

        /// The tactical view over [`creature`] with those offsets, the focus where they put it.
        fn panning(pan: Vec3, drag: Vec3, anchor: Option<[i32; 2]>) -> CameraController {
            CameraController {
                setting: -1.0,
                tactical: true,
                pan,
                drag,
                drag_anchor: anchor,
                focus: creature().place + pan + drag,
                target_was: creature().place,
                ..CameraController::default()
            }
        }

        /// The frame of a pan over [`creature`]: a scene whose spheres all meet the level or none, the cursor.
        fn pan_stage(level_blocked: bool, cursor: Option<[i32; 2]>) -> Stage {
            Stage {
                input: Input {
                    cursor,
                    ..Input::default()
                },
                target: Some(creature()),
                scene: Some(Scene {
                    sphere_blocked_from: level_blocked.then_some(0.0),
                    ..Scene::default()
                }),
                ..Stage::default()
            }
        }

        /// What `ReadInput` answers for the pan keys, and for a drag whose pan input is (x, y).
        fn keys(x: f32, y: f32) -> Read {
            Read {
                pan: [x, y],
                pan_key: true,
                ..Read::default()
            }
        }

        fn dragged(x: f32, y: f32) -> Read {
            Read {
                pan: [x, y],
                ..Read::default()
            }
        }

        /// `PanClearsLevel` (0x0076F420) under `PlayerPan` (0x007703F0): in a level of rooms the pan is kept and no
        /// sphere is asked.
        #[test]
        fn pan_clears_level_0x0076f420_a_level_of_rooms_clears() {
            let mut c = CameraController {
                room_level: true,
                ..panning(Vec3::ZERO, Vec3::ZERO, None)
            };
            let stage = pan_stage(true, None);
            c.player_pan(&rig_seeing(), &stage.frame(), &creature(), &keys(0.0, 1.0), QUARTER);
            assert_eq!(c.pan, Vec3::new(0.0, 5.0, 0.0));
            assert!(stage.asked().is_empty());
        }

        /// `PanClearsLevel` (0x0076F420) under `PlayerPan` (0x007703F0): one sphere is asked, the narrow one (0.25 m
        /// under 0x1024), at the camera's place moved by the change of the offsets, not by the whole offset, its
        /// height kept.
        #[test]
        fn pan_clears_level_0x0076f420_asks_one_narrow_sphere_at_the_camera_moved_by_the_pans_change() {
            let mut c = panning(Vec3::new(1.0, 0.0, 0.0), Vec3::ZERO, None);
            let stage = pan_stage(false, None);
            c.player_pan(&rig_seeing(), &stage.frame(), &creature(), &keys(0.0, 1.0), QUARTER);
            assert_eq!(c.pan, Vec3::new(1.0, 5.0, 0.0));
            assert_eq!(
                stage.asked(),
                vec![Asked::Sphere {
                    at: Vec3::new(eye().x, eye().y + 5.0, eye().z),
                    radius: PULL_RADIUS,
                    mask: PULL_MASK,
                }]
            );
        }

        /// `PanClearsLevel` (0x0076F420) under `PlayerPan` (0x007703F0): with no scene the pan is kept.
        #[test]
        fn pan_clears_level_0x0076f420_no_world_clears() {
            let mut c = panning(Vec3::ZERO, Vec3::ZERO, None);
            let stage = Stage {
                target: Some(creature()),
                ..Stage::default()
            };
            c.player_pan(&rig_seeing(), &stage.frame(), &creature(), &keys(0.0, 1.0), QUARTER);
            assert_eq!(c.pan, Vec3::new(0.0, 5.0, 0.0));
        }

        /// `PlayerPan` (0x007703F0): a pan refused, by the level (`PanClearsLevel` 0x0076F420) or because no party
        /// member would stay on the screen, by keys or by a drag, with or without a drag anchored: the anchor becomes
        /// the cursor and the present drag is folded into the kept offset, so the two offsets' sum stays.
        #[test]
        fn player_pan_0x007703f0_a_refused_pan_anchors_the_grab_at_the_cursor() {
            /// Fixture: a frame long enough for a key pan of 200 m, which leaves the creature behind the camera.
            const OUT_OF_SIGHT: f32 = 10.0;
            let pan = Vec3::new(1.0, 0.0, 0.0);
            let held = Vec3::new(0.5, 0.0, 0.0);
            for (name, anchor, read, level_blocked, dt) in [
                ("keys into the level, no drag", None, keys(0.0, 1.0), true, QUARTER),
                (
                    "keys into the level, a drag held",
                    Some([1, 2]),
                    keys(0.0, 1.0),
                    true,
                    QUARTER,
                ),
                ("keys out of sight", Some([1, 2]), keys(0.0, 1.0), false, OUT_OF_SIGHT),
                ("a new drag into the level", None, dragged(3.0, 3.0), true, QUARTER),
                (
                    "a held drag into the level",
                    Some([1, 2]),
                    dragged(3.0, 3.0),
                    true,
                    QUARTER,
                ),
            ] {
                let drag = if anchor.is_some() { held } else { Vec3::ZERO };
                let mut c = panning(pan, drag, anchor);
                let stage = pan_stage(level_blocked, Some(CURSOR));
                c.player_pan(&rig_seeing(), &stage.frame(), &creature(), &read, dt);
                assert_eq!(c.drag_anchor, Some(CURSOR), "{name}");
                assert_eq!((c.pan, c.drag), (pan + drag, Vec3::ZERO), "{name}");
            }
        }

        /// `PlayerPan` (0x007703F0): the pan button held with a still mouse starts no drag and leaves one under way.
        #[test]
        fn player_pan_0x007703f0_a_still_mouse_leaves_the_drag() {
            for (anchor, drag) in [(None, Vec3::ZERO), (Some([50, 50]), Vec3::new(1.0, 1.0, 0.0))] {
                let mut c = panning(Vec3::new(2.0, 1.0, 0.0), drag, anchor);
                let stage = pan_stage(false, Some([60, 40]));
                c.player_pan(&rig_seeing(), &stage.frame(), &creature(), &Read::default(), FRAME);
                assert_eq!((c.drag_anchor, c.drag), (anchor, drag));
                assert_eq!(c.pan, Vec3::new(2.0, 1.0, 0.0));
            }
        }

        /// `PlayerPan` (0x007703F0), the keys and the screen's edge: the kept offset moves at 20 m/s along the
        /// camera's flat right (+x here) and forward (+y), each axis by itself, so a diagonal is not normalised.
        #[test]
        fn player_pan_0x007703f0_the_arrows_pan_each_axis_at_the_pan_speed() {
            let held = Vec3::new(2.0, 1.0, 0.0);
            let step = PAN_SPEED * QUARTER;
            for (name, way, want) in [
                ("right", [1.0, 0.0], Vec3::new(step, 0.0, 0.0)),
                ("up", [0.0, 1.0], Vec3::new(0.0, step, 0.0)),
                ("left and down", [-1.0, -1.0], Vec3::new(-step, -step, 0.0)),
                ("right and up", [1.0, 1.0], Vec3::new(step, step, 0.0)),
            ] {
                let mut c = panning(held, Vec3::ZERO, None);
                let stage = pan_stage(false, None);
                c.player_pan(
                    &rig_seeing(),
                    &stage.frame(),
                    &creature(),
                    &keys(way[0], way[1]),
                    QUARTER,
                );
                assert_eq!(c.pan, held + want, "{name}");
            }
        }

        /// `PlayerPan` (0x007703F0): a key pan with a drag anchored leaves the anchor and the drag's offset and moves
        /// the kept one.
        #[test]
        fn player_pan_0x007703f0_the_arrows_leave_a_grab_and_move_its_pan() {
            let drag = Vec3::new(0.5, 0.0, 0.0);
            let mut c = panning(Vec3::new(1.0, 0.0, 0.0), drag, Some(ANCHOR));
            let stage = pan_stage(false, None);
            c.player_pan(&rig_seeing(), &stage.frame(), &creature(), &keys(1.0, 0.0), QUARTER);
            assert_eq!((c.drag_anchor, c.drag), (Some(ANCHOR), drag));
            assert_eq!(c.pan, Vec3::new(1.0 + PAN_SPEED * QUARTER, 0.0, 0.0));
        }

        /// The drag's offset for an anchor and a cursor: the ground under the first less the ground under the second.
        fn ground_between(anchor: [i32; 2], cursor: [i32; 2]) -> Vec3 {
            let held = ground(anchor, 0.0).expect("the fixture's ground is everywhere");
            let under = ground(cursor, 0.0).expect("the fixture's ground is everywhere");
            Vec3::new(held.x - under.x, held.y - under.y, 0.0)
        }

        /// `PlayerPan` (0x007703F0): a drag's first frame anchors at the cursor less the pan input, which is the
        /// cursor before the movement, and the drag's offset is the ground under the anchor less the ground under the
        /// cursor; the kept offset is not moved.
        #[test]
        fn player_pan_0x007703f0_anchors_a_new_grab_past_the_cursor_by_the_movement() {
            let held = Vec3::new(2.0, 1.0, 0.0);
            let cursor = [100, 100];
            let mut c = panning(held, Vec3::ZERO, None);
            let stage = pan_stage(false, Some(cursor));
            // The mouse moved by (4, -2): the pan input is the movement negated.
            c.player_pan(&rig_seeing(), &stage.frame(), &creature(), &dragged(-4.0, 2.0), FRAME);
            assert_eq!(c.drag_anchor, Some([104, 98]));
            assert_eq!(c.drag, ground_between([104, 98], cursor));
            assert_eq!(c.pan, held);
        }

        /// `PlayerPan` (0x007703F0): a drag under way measures from its anchor whatever this frame's movement, and an
        /// accepted drag is stored as the drag's offset (+0xF0) beside the kept one, its anchor kept.
        #[test]
        fn player_pan_0x007703f0_drags_from_the_anchor_and_keeps_the_drag_beside_the_pan() {
            let held = Vec3::new(2.0, 1.0, 0.0);
            let (anchor, cursor) = ([50, 50], [58, 42]);
            let mut c = panning(held, Vec3::new(1.0, 1.0, 0.0), Some(anchor));
            let stage = pan_stage(false, Some(cursor));
            c.player_pan(&rig_seeing(), &stage.frame(), &creature(), &dragged(-1.0, -1.0), FRAME);
            assert_eq!(c.drag, ground_between(anchor, cursor));
            assert_eq!((c.pan, c.drag_anchor), (held, Some(anchor)));
        }

        /// `PlayerPan` (0x007703F0): the trial's kept offset takes the creature's move since last frame, its last
        /// place less its place, x and y only.
        #[test]
        fn player_pan_0x007703f0_the_trial_takes_the_creatures_move() {
            let mut c = CameraController {
                target_was: creature().place + Vec3::new(0.5, -1.0, 5.0),
                ..panning(Vec3::new(1.0, 0.0, 0.0), Vec3::ZERO, None)
            };
            let stage = pan_stage(false, None);
            c.player_pan(&rig_seeing(), &stage.frame(), &creature(), &keys(0.0, 1.0), QUARTER);
            assert_eq!(c.pan, Vec3::new(1.5, 4.0, 0.0));
        }

        /// `PlayerPan` (0x007703F0): the level is asked only for a trial that keeps the party in view.
        #[test]
        fn player_pan_0x007703f0_asks_the_level_only_for_a_trial_that_shows_the_party() {
            let mut lost = panning(Vec3::ZERO, Vec3::ZERO, None);
            let stage = pan_stage(false, None);
            // Ten seconds of the pan speed: 200 m, the creature behind the camera.
            lost.player_pan(&rig_seeing(), &stage.frame(), &creature(), &keys(0.0, 1.0), 10.0);
            assert_eq!(lost.pan, Vec3::ZERO);
            assert!(stage.asked().is_empty());
            let mut shown = panning(Vec3::ZERO, Vec3::ZERO, None);
            shown.player_pan(&rig_seeing(), &stage.frame(), &creature(), &keys(0.0, 1.0), QUARTER);
            assert_eq!(stage.asked().len(), 1);
        }

        // `KeepInView` (0x00770BB0).

        /// The kept offset after `KeepInView` for [`creature`], on the screen's centre, that moved by `moved` since
        /// last frame, the focus where the creature was: `moved` where the view held still, zero where it followed.
        fn kept_after_move(moved: Vec3, party: Party) -> Vec3 {
            let stage = Stage {
                target: Some(creature()),
                party,
                ..Stage::default()
            };
            let mut c = CameraController {
                setting: -1.0,
                tactical: true,
                focus: creature().place + moved,
                target_was: creature().place + moved,
                ..CameraController::default()
            };
            c.keep_in_view(&rig_seeing(), &stage.frame(), &creature());
            c.pan
        }

        /// A hostile target on the screen's centre and those members.
        fn fought(members: Vec<Member>) -> Party {
            Party {
                members,
                hostile_targets: vec![creature().place],
            }
        }

        /// `KeepInView` (0x00770BB0) over `IsHostileTargetInCentre` (0x00770A10): a hostile target on the screen but
        /// outside the 33% margins does not hold the view; one inside them does.
        #[test]
        fn a_hostile_target_in_the_centre_holds_the_view() {
            let moved = Vec3::new(1.0, 0.0, 0.0);
            assert_eq!(kept_after_move(moved, fought(Vec::new())), moved);
            let outer = Party {
                members: Vec::new(),
                hostile_targets: vec![at_pixel(100.5, 360.5)],
            };
            assert_eq!(kept_after_move(moved, outer), Vec3::ZERO);
        }

        /// `KeepInView` (0x00770BB0): a creature off the screen holds the view, the kept offset taking its move.
        #[test]
        fn a_creature_off_the_screen_leaves_the_view_where_it_is() {
            let target = creature_behind();
            let stage = Stage {
                target: Some(target),
                ..Stage::default()
            };
            let mut c = CameraController {
                setting: -1.0,
                tactical: true,
                pan: Vec3::new(0.0, 5.0, 0.0),
                focus: creature().place,
                target_was: target.place + Vec3::new(0.0, 1.0, 0.0),
                ..CameraController::default()
            };
            c.keep_in_view(&rig_seeing(), &stage.frame(), &target);
            assert_eq!(c.pan, Vec3::new(0.0, 6.0, 0.0));
        }

        /// `KeepInView` (0x00770BB0): a hostile target in the centre and every selected member on the screen hold the
        /// view for a creature on the screen that moved along both of the camera's axes.
        #[test]
        fn keep_in_view_0x00770bb0_a_hostile_target_and_the_selected_in_view_hold() {
            let moved = Vec3::new(1.0, 1.0, 0.0);
            let party = fought(vec![
                member_at(creature().place, true),
                member_at(at_pixel(400.5, 300.5), true),
            ]);
            assert_eq!(kept_after_move(moved, party), moved);
        }

        /// `KeepInView` (0x00770BB0): only selected members are tested: a selected one behind the camera breaks the
        /// hold, an unselected one there does not.
        #[test]
        fn keep_in_view_0x00770bb0_only_selected_members_are_tested() {
            let moved = Vec3::new(1.0, 0.0, 0.0);
            let with = |selected: bool| fought(vec![member_at(creature_behind().place, selected)]);
            assert_eq!(kept_after_move(moved, with(true)), Vec3::ZERO);
            assert_eq!(kept_after_move(moved, with(false)), moved);
        }

        /// `KeepInView` (0x00770BB0): the selected members' margins are a quarter of the client in whole pixels (320
        /// and 180 of 1280 by 720), the width's only for a move along the camera's right and the height's only for one
        /// along its forward; a pixel on the margin is inside, the one before it outside.
        #[test]
        fn keep_in_view_0x00770bb0_quarter_margins_only_along_the_move() {
            assert_eq!(
                [
                    (CLIENT[0] * SELECTED_MARGIN).trunc(),
                    (CLIENT[1] * SELECTED_MARGIN).trunc()
                ],
                [320.0, 180.0]
            );
            let (right, forward) = (Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0));
            for (name, pixel, moved, holds) in [
                (
                    "above the height's margin, along the right only",
                    [640.5, 179.5],
                    right,
                    true,
                ),
                (
                    "above the height's margin, along the forward",
                    [640.5, 179.5],
                    forward,
                    false,
                ),
                (
                    "on the height's margin, along the forward",
                    [640.5, 180.5],
                    forward,
                    true,
                ),
                (
                    "left of the width's margin, along the forward only",
                    [319.5, 360.5],
                    forward,
                    true,
                ),
                (
                    "left of the width's margin, along the right",
                    [319.5, 360.5],
                    right,
                    false,
                ),
                ("on the width's margin, along the right", [320.5, 360.5], right, true),
            ] {
                let party = fought(vec![member_at(at_pixel(pixel[0], pixel[1]), true)]);
                let want = if holds { moved } else { Vec3::ZERO };
                assert_eq!(kept_after_move(moved, party), want, "{name}");
            }
        }

        /// `KeepInView` (0x00770BB0), for a creature at rest on the screen with the focus 1 m from it: a drag left
        /// over is ended, its anchor cleared and its offset folded into the kept one; then a kept offset longer than
        /// the creature's flat distance from the focus, its own height counted, is cut to that way with no height,
        /// and one no longer is kept, its height too.
        #[test]
        fn keep_in_view_0x00770bb0_folds_a_drag_and_cuts_the_offset_to_the_way() {
            let way = Vec3::new(1.0, 0.0, 0.0);
            for (name, pan, drag, anchor, want) in [
                (
                    "ends a grab",
                    Vec3::new(0.5, 0.0, 0.0),
                    Vec3::new(0.5, 0.0, 0.0),
                    Some(ANCHOR),
                    way,
                ),
                (
                    "the cut measures the folded drag",
                    way,
                    Vec3::new(2.0, 0.0, 0.0),
                    Some(ANCHOR),
                    way,
                ),
                (
                    "a longer pan is cut to the way",
                    Vec3::new(3.0, 0.0, 0.0),
                    Vec3::ZERO,
                    None,
                    way,
                ),
                (
                    "the cut counts and zeroes the pan height",
                    Vec3::new(1.0, 0.0, 0.5),
                    Vec3::ZERO,
                    None,
                    way,
                ),
                ("a pan as long as the way is kept", way, Vec3::ZERO, None, way),
                (
                    "a shorter pan is kept with its height",
                    Vec3::new(0.5, 0.0, 0.5),
                    Vec3::ZERO,
                    None,
                    Vec3::new(0.5, 0.0, 0.5),
                ),
            ] {
                let stage = Stage {
                    target: Some(creature()),
                    ..Stage::default()
                };
                let mut c = CameraController {
                    setting: -1.0,
                    tactical: true,
                    pan,
                    drag,
                    drag_anchor: anchor,
                    focus: creature().place + way,
                    target_was: creature().place,
                    ..CameraController::default()
                };
                c.keep_in_view(&rig_seeing(), &stage.frame(), &creature());
                assert_eq!((c.pan, c.drag, c.drag_anchor), (want, Vec3::ZERO, None), "{name}");
            }
        }

        // `IsPanDragging` (0x0076EF60) and `IsTacticalView` (0x0076EF10).

        /// `IsPanDragging` (0x0076EF60): any anchor is a drag, the pixel (0, 0) and the axes' pixels included.
        #[test]
        fn is_pan_dragging_0x0076ef60_an_anchored_grab_is_dragging() {
            for anchor in [ANCHOR, [0, 0], [0, 7], [7, 0]] {
                let c = CameraController {
                    drag_anchor: Some(anchor),
                    ..CameraController::default()
                };
                assert!(c.is_pan_dragging(), "anchor {anchor:?}");
            }
        }

        /// `IsTacticalView` (0x0076EF10) answers the view flag (+0x90), set as well as clear.
        #[test]
        fn is_tactical_view_answers_the_view_flag() {
            for tactical in [true, false] {
                let c = CameraController {
                    tactical,
                    ..CameraController::default()
                };
                assert_eq!(c.is_tactical_view(), tactical);
            }
        }

        // `SyncZoomToScene` (0x0076FD70, over the base's 0x007EE980).

        /// `SyncZoomToScene` (0x007EE980) puts the rig's zoom on the normalised setting and leaves the setting.
        #[test]
        fn sync_zoom_to_scene_0x007ee980_leaves_the_setting() {
            let mut c = CameraController {
                setting: -0.5,
                ..CameraController::default()
            };
            let mut rig = rig_at(0.75);
            c.sync_zoom_to_scene(&mut rig, false, None);
            assert_eq!(c.setting, -0.5);
            assert_eq!(rig.zoom(), 0.25);
        }

        /// `SyncZoomToScene` (0x0076FD70) stores the creature's place as its last (+0x80), so the next `KeepInView`
        /// sees no move, and the level's kind (+0x9D); with no creature the last place stays.
        #[test]
        fn sync_zoom_to_scene_0x0076fd70_the_next_step_sees_the_target_not_moved() {
            let was = Vec3::new(-1.0, 0.0, 0.0);
            let mut c = CameraController {
                target_was: was,
                ..CameraController::default()
            };
            c.sync_zoom_to_scene(&mut rig_at(1.0), true, None);
            assert_eq!((c.target_was, c.room_level), (was, true));
            c.sync_zoom_to_scene(&mut rig_at(1.0), false, Some(creature().place));
            assert_eq!((c.target_was, c.room_level), (creature().place, false));
        }

        // `TacticalStep` (0x00771060) and `EaseFocusBackToTarget` (0x0076F470).

        /// A controller off the tactical end with a kept offset and a drag's anchor, its focus at `focus`, after one
        /// `TacticalStep` for a creature at the origin: `EaseFocusBackToTarget` has run.
        fn eased_back(focus: Vec3) -> CameraController {
            let mut c = CameraController {
                setting: CLOSE_VIEW_ZOOM,
                pan: Vec3::new(1.0, 0.0, 0.0),
                drag_anchor: Some(ANCHOR),
                focus,
                ..CameraController::default()
            };
            let stage = Stage::default();
            c.tactical_step(&mut CameraRig::default(), &stage.frame(), &target_at(Vec3::ZERO), FRAME);
            c
        }

        /// `EaseFocusBackToTarget` (0x0076F470): the length is max(0.3, 0.6 x (1 - d / 60)) for the distance d from
        /// the focus to the creature in three dimensions.
        #[test]
        fn ease_focus_back_to_target_0x0076f470_the_length_by_the_3d_distance() {
            for (name, focus, want) in [
                ("no distance", Vec3::ZERO, 0.6),
                ("12 m", Vec3::new(12.0, 0.0, 0.0), 0.48),
                ("24 m", Vec3::new(24.0, 0.0, 0.0), 0.36),
                (
                    "3 m across and 4 m up",
                    Vec3::new(3.0, 0.0, 4.0),
                    FOCUS_EASE_SECONDS * (1.0 - 5.0 / BACK_FAR),
                ),
            ] {
                let seconds = eased_back(focus).focus_ease.seconds;
                assert!(close(seconds, want, 1e-6), "{name}: {seconds}");
            }
            for d in [30.0, 45.0, 59.0, BACK_FAR] {
                let seconds = eased_back(Vec3::new(d, 0.0, 0.0)).focus_ease.seconds;
                assert_eq!(seconds, FOCUS_EASE_MIN_SECONDS, "d {d}");
            }
        }

        /// `EaseFocusBackToTarget` (0x0076F470): past 60 m there is no ease; exactly 60 m eases.
        #[test]
        fn ease_focus_back_to_target_0x0076f470_past_60_m_no_ease() {
            assert!(!eased_back(Vec3::new(0.0, 0.0, 60.5)).focus_ease.active);
            assert!(eased_back(Vec3::new(0.0, BACK_FAR, 0.0)).focus_ease.active);
        }

        /// `EaseFocusBackToTarget` (0x0076F470): the ease starts from the focus with nothing elapsed and its value on
        /// the focus; past the cut the ease is not written at all.
        #[test]
        fn ease_focus_back_to_target_0x0076f470_eases_from_the_focus() {
            let focus = Vec3::new(2.0, -3.0, 1.0);
            let ease = eased_back(focus).focus_ease;
            assert!(ease.active);
            assert_eq!((ease.from, ease.elapsed, ease.current), (focus, 0.0, focus));
            assert_eq!(eased_back(Vec3::new(0.0, 0.0, 61.0)).focus_ease, VectorEase::default());
        }

        /// `EaseFocusBackToTarget` (0x0076F470): both offsets are cleared whether it eases or cuts, and a drag's
        /// anchor stays.
        #[test]
        fn ease_focus_back_to_target_0x0076f470_clears_the_pan_either_way() {
            for focus in [Vec3::new(10.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 61.0)] {
                let c = eased_back(focus);
                assert_eq!((c.pan, c.drag), (Vec3::ZERO, Vec3::ZERO), "focus {focus:?}");
                assert_eq!(c.drag_anchor, Some(ANCHOR), "focus {focus:?}");
            }
        }

        /// `TacticalStep` (0x00771060): `EaseFocusBackToTarget` runs only with the setting off -1, an offset held and
        /// no ease running.
        #[test]
        fn ease_focus_back_to_target_0x0076f470_runs_only_for_a_held_pan_off_the_far_end() {
            let stage = Stage::default();
            let step = |c: &mut CameraController| {
                c.tactical_step(&mut CameraRig::default(), &stage.frame(), &target_at(Vec3::ZERO), FRAME);
            };
            let mut far = CameraController {
                setting: -1.0,
                pan: Vec3::new(1.0, 0.0, 0.0),
                focus: Vec3::new(1.0, 0.0, 0.0),
                ..CameraController::default()
            };
            step(&mut far);
            assert!(!far.focus_ease.active);
            let mut still = CameraController {
                setting: CLOSE_VIEW_ZOOM,
                focus: Vec3::new(1.0, 0.0, 0.0),
                ..CameraController::default()
            };
            step(&mut still);
            assert!(!still.focus_ease.active);
            let mut running = eased_back(Vec3::new(10.0, 0.0, 0.0));
            let ease = running.focus_ease;
            running.pan = Vec3::new(2.0, 0.0, 0.0);
            step(&mut running);
            assert_eq!(running.focus_ease, ease);
            assert_eq!(running.pan, Vec3::new(2.0, 0.0, 0.0));
        }

        /// `TacticalStep` (0x00771060): with the party out of view neither `PlayerPan` nor `KeepInView` runs, so a
        /// drag's anchor and offset stay through a frame of the pan button and a moved mouse.
        #[test]
        fn keep_in_view_0x00770bb0_out_of_sight_the_grab_stays() {
            let target = creature_behind();
            let drag = Vec3::new(0.5, 0.0, 0.0);
            let mut c = CameraController {
                setting: -1.0,
                tactical: true,
                drag,
                drag_anchor: Some(ANCHOR),
                focus: target.place + drag,
                target_was: target.place,
                ..CameraController::default()
            };
            let stage = Stage {
                input: Input {
                    pan: true,
                    latched: true,
                    mouse: [5, 5],
                    cursor: Some(CURSOR),
                    ..Input::default()
                },
                target: Some(target),
                ..Stage::default()
            };
            c.tactical_step(&mut rig_seeing(), &stage.frame(), &target, FRAME);
            assert_eq!((c.drag_anchor, c.drag), (Some(ANCHOR), drag));
        }

        /// `TacticalStep` (0x00771060): while the focus ease runs nothing of the step runs: the offsets, the pull's
        /// speed, the anchor and the ease are left, whatever the input.
        #[test]
        fn tactical_step_leaves_everything_while_the_focus_eases() {
            let before = CameraController {
                setting: -1.0,
                tactical: true,
                pan: Vec3::new(2.0, 1.0, 0.0),
                drag: Vec3::new(0.5, 0.0, 0.0),
                drag_anchor: Some(ANCHOR),
                pull_speed: SPEED_HELD,
                focus: creature().place,
                ..easing_at(Vec3::new(1.0, 2.0, 0.0))
            };
            let stage = Stage {
                input: Input {
                    pan_right: true,
                    ..Input::default()
                },
                target: Some(creature()),
                ..Stage::default()
            };
            let mut c = before.clone();
            c.tactical_step(&mut rig_seeing(), &stage.frame(), &creature(), FRAME);
            assert_eq!(c, before);
        }

        /// `TacticalStep` (0x00771060): the party's height (`EaseTacticalHeight` 0x00770030) eases before the test of
        /// the focus ease, so it moves while the focus eases.
        #[test]
        fn the_party_height_eases_while_the_focus_eases() {
            let stage = Stage {
                party: Party {
                    members: vec![member_at(Vec3::new(0.0, 0.0, 10.0), true)],
                    hostile_targets: Vec::new(),
                },
                ..Stage::default()
            };
            let mut c = easing_at(Vec3::ZERO);
            c.tactical_step(&mut CameraRig::default(), &stage.frame(), &target_at(Vec3::ZERO), FRAME);
            let goal = party_height(&stage.party.members).expect("a party of one");
            let expected = (goal / PARTY_EASE * FRAME).min(goal);
            assert_eq!(c.party_height, expected);
            assert!(expected > 0.0);
        }

        /// `TacticalStep` (0x00771060) calls `ReadInput` (0x007EDC60, through its member pointer) after `PullToParty`
        /// only at -1, with no focus ease running and the party in view: the step says whether it read, for the host's
        /// second step of the look latch ([`Told::read_again`]).
        #[test]
        fn tactical_step_0x00771060_reads_the_input_again_only_at_minus_one_with_the_party_in_view() {
            let stage = Stage::default();
            let step = |mut c: CameraController, target: Target| {
                c.tactical_step(&mut rig_seeing(), &stage.frame(), &target, FRAME)
            };
            let tactical = CameraController {
                setting: -1.0,
                tactical: true,
                ..CameraController::default()
            };
            assert!(step(tactical.clone(), creature()), "at -1 with the creature in view");
            assert!(!step(tactical.clone(), creature_behind()), "the party out of view");
            let off = CameraController {
                setting: CLOSE_VIEW_ZOOM,
                ..tactical
            };
            assert!(!step(off, creature()), "off -1");
            let easing = CameraController {
                setting: -1.0,
                tactical: true,
                ..easing_at(Vec3::ZERO)
            };
            assert!(!step(easing, creature()), "the focus easing");
        }

        /// `TacticalStep` (0x00771060): off -1 with no offset held, no ease starts and the pull's speed is left.
        #[test]
        fn tactical_step_off_the_far_end_without_a_pan_does_nothing() {
            let before = CameraController {
                setting: CLOSE_VIEW_ZOOM,
                pull_speed: SPEED_HELD,
                ..CameraController::default()
            };
            let stage = Stage::default();
            let mut c = before.clone();
            c.tactical_step(&mut CameraRig::default(), &stage.frame(), &target_at(Vec3::ZERO), FRAME);
            assert_eq!(c, before);
        }

        /// A tactical step at -1 for a creature and one member at `target`'s place, an offset of 1 m kept and
        /// [`SPEED_HELD`] of pull: the pull's speed after.
        fn pull_speed_after_step(target: Target) -> f32 {
            let pan = Vec3::new(0.0, 1.0, 0.0);
            let mut c = CameraController {
                setting: -1.0,
                tactical: true,
                pan,
                pull_speed: SPEED_HELD,
                focus: target.place + pan,
                target_was: target.place,
                ..CameraController::default()
            };
            let stage = Stage {
                target: Some(target),
                party: Party {
                    members: vec![member_at(target.place, true)],
                    hostile_targets: Vec::new(),
                },
                ..Stage::default()
            };
            c.tactical_step(&mut rig_seeing(), &stage.frame(), &target, FRAME);
            c.pull_speed
        }

        /// `TacticalStep` (0x00771060): `PartyInView`'s answer (0x00770230) is what `PullToParty` (0x0076FDD0) is
        /// given: in view the speed falls, out of view it grows.
        #[test]
        fn tactical_step_hands_the_party_in_view_to_the_pull() {
            assert_eq!(
                pull_speed_after_step(creature()),
                (SPEED_HELD - PARTY_PULL * PARTY_PULL * FRAME).max(0.0)
            );
            assert_eq!(
                pull_speed_after_step(creature_behind()),
                SPEED_HELD + PARTY_PULL * FRAME
            );
        }

        /// `TacticalStep` (0x00771060): with no member on the screen the player's pan is skipped: a pan key held
        /// moves nothing, and only the pull moves the kept offset, toward the member.
        #[test]
        fn tactical_step_drops_the_asked_pan_with_no_member_on_the_screen() {
            let target = creature_behind();
            let pan = Vec3::new(0.0, 5.0, 0.0);
            let mut c = CameraController {
                setting: -1.0,
                tactical: true,
                pan,
                focus: target.place + pan,
                target_was: target.place,
                ..CameraController::default()
            };
            let stage = Stage {
                input: Input {
                    pan_right: true,
                    ..Input::default()
                },
                target: Some(target),
                party: Party {
                    members: vec![member_at(target.place, true)],
                    hostile_targets: Vec::new(),
                },
                ..Stage::default()
            };
            c.tactical_step(&mut rig_seeing(), &stage.frame(), &target, FRAME);
            let pull = PARTY_PULL * FRAME;
            assert_eq!(c.pull_speed, pull);
            assert_eq!(c.pan.x, 0.0);
            assert!(close(c.pan.y, pan.y - pull * FRAME, 1e-6), "{}", c.pan.y);
        }

        // `PullToParty` (0x0076FDD0).

        /// Fixture: a kept offset that leaves the party far behind the focus.
        fn pan_far() -> Vec3 {
            Vec3::new(0.0, 60.0, 0.0)
        }

        /// One `PullToParty` of a frame for those offsets, the focus and the members, [`SPEED_HELD`] held.
        fn pulled(pan: Vec3, drag: Vec3, focus: Vec3, places: &[Vec3], in_view: bool) -> CameraController {
            let stage = Stage {
                party: Party {
                    members: places.iter().map(|&place| member_at(place, true)).collect(),
                    hostile_targets: Vec::new(),
                },
                ..Stage::default()
            };
            let mut c = CameraController {
                setting: -1.0,
                tactical: true,
                pan,
                drag,
                focus,
                pull_speed: SPEED_HELD,
                ..CameraController::default()
            };
            c.pull_to_party(&stage.frame(), in_view, FRAME);
            c
        }

        /// `PullToParty` (0x0076FDD0): the member pulled toward is the nearest the focus by x and y alone, member 0
        /// unless another is strictly nearer than it and than 65505 squared metres (0x0076FE46, 0x0076FECA), so a tie
        /// keeps the earlier member.
        #[test]
        fn pull_to_party_0x0076fdd0_picks_the_nearest_member_by_xy_from_member_zero() {
            let focus = pan_far();
            for (name, places, toward_plus_x) in [
                (
                    "nearer in x and y though farther in 3D",
                    [Vec3::new(-30.0, 60.0, 0.0), Vec3::new(20.0, 60.0, 100.0)],
                    true,
                ),
                (
                    "every member 256 m or more off: member 0",
                    [Vec3::new(300.0, 60.0, 0.0), Vec3::new(0.0, -200.0, 0.0)],
                    true,
                ),
                (
                    "a tie keeps the earlier, east first",
                    [Vec3::new(100.0, 60.0, 0.0), Vec3::new(-100.0, 60.0, 0.0)],
                    true,
                ),
                (
                    "a tie keeps the earlier, west first",
                    [Vec3::new(-100.0, 60.0, 0.0), Vec3::new(100.0, 60.0, 0.0)],
                    false,
                ),
            ] {
                let c = pulled(pan_far(), Vec3::ZERO, focus, &places, false);
                assert!(
                    c.pan.x != 0.0 && (c.pan.x > 0.0) == toward_plus_x,
                    "{name}: {:?}",
                    c.pan
                );
            }
        }

        /// `PullToParty` (0x0076FDD0): a kept offset under 1e-6 squared zeroes the speed and moves nothing, the test
        /// reading the kept offset (+0x100) without a drag's (+0xF0); with no member the speed and the offset stay.
        #[test]
        fn pull_to_party_0x0076fdd0_a_pan_under_the_least_or_no_member_moves_nothing() {
            let tiny = Vec3::new(1e-4, 0.0, 0.0);
            assert!(tiny.length_squared() < PAN_MIN_SQ);
            let drag = Vec3::new(2.0, 1.0, 0.0);
            for (name, pan, drag, places, speed) in [
                ("a pan under the least", tiny, Vec3::ZERO, &[Vec3::ZERO][..], 0.0),
                ("no pan", Vec3::ZERO, Vec3::ZERO, &[Vec3::ZERO][..], 0.0),
                ("no pan under a drag", Vec3::ZERO, drag, &[Vec3::ZERO][..], 0.0),
                ("no member", Vec3::new(0.0, 60.0, 1.0), Vec3::ZERO, &[][..], SPEED_HELD),
            ] {
                let c = pulled(pan, drag, pan_far(), places, false);
                assert_eq!(c.pull_speed, speed, "{name}");
                assert_eq!((c.pan, c.drag), (pan, drag), "{name}");
            }
        }

        /// `PullToParty` (0x0076FDD0): the least-offset test counts the offset's height, so a height alone still
        /// pulls.
        #[test]
        fn pull_to_party_0x0076fdd0_a_pan_height_alone_still_pulls() {
            let c = pulled(
                Vec3::new(0.0, 0.0, 1.0),
                Vec3::ZERO,
                Vec3::new(0.0, 60.0, 1.0),
                &[Vec3::ZERO],
                false,
            );
            assert_eq!(c.pull_speed, SPEED_HELD + PARTY_PULL * FRAME);
            assert!(c.pan.y < 0.0, "{:?}", c.pan);
        }

        /// `PullToParty` (0x0076FDD0), the party in view: the speed falls by 900 a second, to 0 at least, and at 0
        /// nothing moves; a speed the fall leaves still moves the offset.
        #[test]
        fn pull_to_party_0x0076fdd0_the_falling_speed_stops_at_zero_and_moves_nothing() {
            let pan = Vec3::new(0.0, 1.0, 0.5);
            let focus = Vec3::new(0.0, 2.0, 0.0);
            let stopped = pulled(pan, Vec3::ZERO, focus, &[Vec3::ZERO], true);
            assert_eq!((stopped.pull_speed, stopped.pan), (0.0, pan));
            /// Fixture: a speed above one frame's fall of 900 / 60.
            const FAST: f32 = 40.0;
            let stage = Stage {
                party: Party {
                    members: vec![member_at(Vec3::ZERO, true)],
                    hostile_targets: Vec::new(),
                },
                ..Stage::default()
            };
            let mut rest = CameraController {
                pan,
                focus,
                pull_speed: FAST,
                ..CameraController::default()
            };
            rest.pull_to_party(&stage.frame(), true, FRAME);
            assert_eq!(rest.pull_speed, FAST - PARTY_PULL * PARTY_PULL * FRAME);
            assert!(rest.pull_speed > 0.0);
            assert_ne!(rest.pan, pan);
        }

        /// `PullToParty` (0x0076FDD0), the party out of view: the speed grows by 30 m/s a second and the kept offset
        /// moves along the normalised three-dimensional way from the focus to the member, its height too, by the speed
        /// times the frame; a drag's offset is left.
        #[test]
        fn pull_to_party_0x0076fdd0_moves_the_pan_and_its_height_along_the_3d_way() {
            let member = Vec3::new(0.0, 0.0, -80.0);
            let drag = Vec3::new(2.0, 1.0, 0.0);
            let c = pulled(pan_far(), drag, pan_far(), &[member], false);
            let speed = SPEED_HELD + PARTY_PULL * FRAME;
            assert_eq!(c.pull_speed, speed);
            let way = (member - pan_far()).normalized();
            assert_eq!(c.pan, pan_far() + way * (speed * FRAME));
            assert!(c.pan.z < 0.0);
            assert_eq!(c.drag, drag);
        }

        // `ReadInput` (0x007EDC60).

        /// One `ReadInput` of a frame for a new controller in the close view, with the pan asked.
        fn read(input: Input, options: Options) -> Read {
            let stage = Stage {
                input,
                options,
                ..Stage::default()
            };
            CameraController::default().read_input(&mut CameraRig::default(), &stage.frame(), FRAME, true)
        }

        /// A latched look drag that moved the mouse by `mouse`.
        fn look_drag(mouse: [i32; 2]) -> Input {
            Input {
                look: true,
                latched: true,
                mouse,
                ..Input::default()
            }
        }

        fn pan_keys(left: bool, right: bool, up: bool, down: bool) -> Input {
            Input {
                pan_left: left,
                pan_right: right,
                pan_up: up,
                pan_down: down,
                ..Input::default()
            }
        }

        /// `ReadInput` (0x007EDC60), the pan keys (inputs 19 to 22): each alone its own sign, left over right and up
        /// over down.
        #[test]
        fn read_input_pan_takes_left_and_up_first() {
            for (name, input, want) in [
                ("left", pan_keys(true, false, false, false), [-1.0, 0.0]),
                ("right", pan_keys(false, true, false, false), [1.0, 0.0]),
                ("up", pan_keys(false, false, true, false), [0.0, 1.0]),
                ("down", pan_keys(false, false, false, true), [0.0, -1.0]),
                ("all four", pan_keys(true, true, true, true), [-1.0, 1.0]),
                ("none", pan_keys(false, false, false, false), [0.0, 0.0]),
            ] {
                let got = read(input, options());
                assert_eq!(got.pan, want, "{name}");
                assert_eq!(got.pan_key, name != "none", "{name}");
            }
        }

        /// `ReadInput` (0x007EDC60), the screen's edge: any pan key down keeps the edge out, the cursor in the
        /// client's corner; with no key the corner pans both axes; with the edge on and no cursor the pan is nothing.
        #[test]
        fn an_arrow_down_keeps_the_screens_edge_out() {
            let edge_on = Options {
                edge_panning: true,
                ..options()
            };
            let corner = Some(([0.0, 0.0], CLIENT));
            for keys in [
                [true, false, false, false],
                [false, true, false, false],
                [false, false, true, false],
                [false, false, false, true],
                [true, true, false, false],
                [false, false, true, true],
            ] {
                let input = pan_keys(keys[0], keys[1], keys[2], keys[3]);
                let plain = read(input, options());
                let at_corner = read(Input { edge: corner, ..input }, edge_on);
                assert_ne!(plain.pan, [0.0; 2], "{keys:?}");
                assert_eq!(at_corner.pan, plain.pan, "{keys:?}");
                assert!(at_corner.pan_key, "{keys:?}");
            }
            let free = read(
                Input {
                    edge: corner,
                    ..Input::default()
                },
                edge_on,
            );
            assert_eq!((free.pan, free.pan_key), ([-1.0, 1.0], true));
            let no_cursor = read(Input::default(), edge_on);
            assert_eq!((no_cursor.pan, no_cursor.pan_key), ([0.0; 2], false));
        }

        /// `ReadInput` (0x007EDC60), the zoom: nothing while the drag's vertical movement is read; else the held key,
        /// `MouseZoomSensitivity` x dt x 5, in before out, a key dropping the wheel; with no key the wheel's notches.
        #[test]
        fn read_input_0x007edc60_the_zoom_by_case() {
            let key = ZOOM_SENSITIVITY * FRAME * ZOOM_KEY_RATE;
            let with = |base: Input, wheel: i32, zoom_in: bool, zoom_out: bool| Input {
                wheel,
                zoom_in,
                zoom_out,
                ..base
            };
            let (still, tilting) = (Input::default(), look_drag([0, 5]));
            for (name, input, want) in [
                ("tilting drops the wheel", with(tilting, 2, false, false), 0.0),
                ("tilting drops the zoom-in key", with(tilting, 0, true, false), 0.0),
                ("tilting drops the zoom-out key", with(tilting, 0, false, true), 0.0),
                ("the zoom-in key", with(still, 0, true, false), key),
                ("the zoom-out key", with(still, 0, false, true), -key),
                ("both keys: in first", with(still, 0, true, true), key),
                ("the zoom-in key drops the wheel", with(still, 3, true, false), key),
                ("the zoom-out key drops the wheel", with(still, 3, false, true), -key),
                ("the wheel in", with(still, 3, false, false), 3.0),
                ("the wheel out", with(still, -1, false, false), -1.0),
            ] {
                assert_eq!(read(input, options()).zoom, want, "{name}");
            }
        }

        /// One `ReadInput` of `dt` for a controller whose key turn's rate is `rate`: the yaw read and the rate after.
        fn key_turn_after(rate: f32, input: Input, dt: f32) -> (f32, f32) {
            let stage = Stage {
                input,
                ..Stage::default()
            };
            let mut c = CameraController {
                key_turn: rate,
                ..CameraController::default()
            };
            let got = c.read_input(&mut CameraRig::default(), &stage.frame(), dt, false);
            (got.yaw, c.key_turn)
        }

        /// `ReadInput` (0x007EE26D-0x007EE3F9), the turn keys' rate (+0x6C): a mouse turn leaves it; with no mouse
        /// turn a latched drag or no key puts it on 0; a key takes it 0.1 at once, 3 a second, to 1 at most, left
        /// negative, and the other key from a rate of the far sign starts at 0.1.
        #[test]
        fn read_input_0x007edc60_the_key_turns_rate_by_case() {
            let left = Input {
                turn_left: true,
                ..Input::default()
            };
            let right = Input {
                turn_right: true,
                ..Input::default()
            };
            let mouse_turn = Input {
                turn_right: true,
                ..look_drag([5, 0])
            };
            let (yaw, rate) = key_turn_after(0.5, mouse_turn, FRAME);
            assert_eq!(rate, 0.5, "a mouse turn leaves the rate");
            assert!(yaw != 0.0 && yaw != 0.5, "the yaw is the mouse's: {yaw}");
            let latched = Input {
                turn_right: true,
                ..look_drag([0, 0])
            };
            for (name, was, input, dt, want) in [
                ("a latched drag with a key", 0.5, latched, FRAME, 0.0),
                ("no key", -0.5, Input::default(), FRAME, 0.0),
                ("left from rest", 0.0, left, 0.01, -0.1),
                ("right from rest", 0.0, right, 0.01, 0.1),
                ("right grows three a second", 0.5, right, 0.1, 0.5 + 3.0 * 0.1),
                ("right stops at one", 0.9, right, 0.1, 1.0),
                ("left stops at minus one", -0.9, left, 0.1, -1.0),
                ("right after left starts at a tenth", -0.5, right, 0.1, 0.1),
            ] {
                assert_eq!(key_turn_after(was, input, dt), (want, want), "{name}");
            }
        }

        /// `ReadInput` (0x007EDC60): in the tactical view the drag's vertical movement is dropped, so there is no
        /// pitch from it and the wheel still zooms during the drag.
        #[test]
        fn read_input_reads_no_vertical_mickeys_in_the_tactical_view() {
            let input = Input {
                wheel: 3,
                ..look_drag([0, 4])
            };
            let stage = Stage {
                input,
                ..Stage::default()
            };
            let mut c = CameraController {
                tactical: true,
                ..CameraController::default()
            };
            let got = c.read_input(&mut CameraRig::default(), &stage.frame(), FRAME, false);
            assert_eq!((got.pitch, got.zoom), (0.0, 3.0));
            let close_view = read(input, options());
            assert!(close_view.pitch != 0.0 && close_view.zoom == 0.0);
        }

        /// `ReadInput` (0x007EDC60, at 0x007EE460): the rig's trail is cleared on a latched drag or in the tactical
        /// view, and left otherwise.
        #[test]
        fn read_input_clears_the_trail_latched_or_tactical() {
            let mut armed = Trail::default();
            armed.arm();
            for (name, tactical, latched, want) in [
                ("close and not latched", false, false, armed),
                ("close and latched", false, true, Trail::default()),
                ("tactical and not latched", true, false, Trail::default()),
            ] {
                let stage = Stage {
                    input: Input {
                        latched,
                        ..Input::default()
                    },
                    ..Stage::default()
                };
                let mut c = CameraController {
                    tactical,
                    ..CameraController::default()
                };
                let mut rig = rig_at(1.0);
                rig.trail = armed;
                c.read_input(&mut rig, &stage.frame(), FRAME, false);
                assert_eq!(rig.trail, want, "{name}");
            }
        }

        /// `ReadInput` (0x007EDC60): `InvertXAxis` negates the yaw's rate and `InvertYAxis` the pitch's, each alone.
        #[test]
        fn read_input_inverts_the_turn_and_the_tilt() {
            let drag = look_drag([3, 4]);
            let plain = read(drag, options());
            assert!(plain.yaw != 0.0 && plain.pitch != 0.0);
            for (invert_x, invert_y) in [(true, false), (false, true), (true, true)] {
                let got = read(
                    drag,
                    Options {
                        invert_x,
                        invert_y,
                        ..options()
                    },
                );
                let want = (
                    if invert_x { -plain.yaw } else { plain.yaw },
                    if invert_y { -plain.pitch } else { plain.pitch },
                );
                assert_eq!((got.yaw, got.pitch), want, "x {invert_x}, y {invert_y}");
            }
        }

        /// `ReadInput` (0x007EDC60): the pitch keys add 0.4 (0x00AE7128) to the pitch's rate after the inversion, up
        /// before down.
        #[test]
        fn read_input_adds_the_tilt_keys_after_the_invert() {
            let inverted = Options {
                invert_y: true,
                ..options()
            };
            let tilt = |base: Input, up: bool, down: bool| Input {
                pitch_up: up,
                pitch_down: down,
                ..base
            };
            let drag = look_drag([0, 4]);
            let mouse = read(drag, options()).pitch;
            assert!(mouse != 0.0);
            for (name, input, options, want) in [
                (
                    "up on the mouse's",
                    tilt(drag, true, false),
                    options(),
                    mouse + TILT_KEY_RATE,
                ),
                (
                    "down on the mouse's",
                    tilt(drag, false, true),
                    options(),
                    mouse - TILT_KEY_RATE,
                ),
                (
                    "both keys: up",
                    tilt(Input::default(), true, true),
                    options(),
                    TILT_KEY_RATE,
                ),
                (
                    "up after the inversion",
                    tilt(drag, true, false),
                    inverted,
                    -mouse + TILT_KEY_RATE,
                ),
                (
                    "down is not inverted",
                    tilt(Input::default(), false, true),
                    inverted,
                    -TILT_KEY_RATE,
                ),
            ] {
                assert_eq!(read(input, options).pitch, want, "{name}");
            }
        }

        // `ApplyOrbit` (0x0076EFA0).

        /// `ApplyOrbit` (0x0076EFA0) over `CameraRig::StartOrbit` (0x006C4790): with no orbit on the rig the orbit
        /// and the look-at are started about the focus: the record's pitch and the pitch kept for the far place are
        /// the rig's measured pitch, its speeds 0, its zoom target the rig's zoom, its radii 3 and 20 m.
        #[test]
        fn apply_orbit_0x0076efa0_starts_the_orbit_anew_when_the_rig_has_none() {
            let mut c = CameraController {
                focus: Vec3::new(1.0, 2.0, 3.0),
                height: TALL,
                ..CameraController::default()
            };
            let mut rig = rig_at(1.0);
            rig.set_pitch(0.7);
            c.apply_orbit(&mut rig);
            assert!(rig.has_look_at());
            assert_eq!(
                rig.orbit().copied(),
                Some(crate::camera::camera_rig::Orbit {
                    object: NO_OBJECT,
                    pivot_offset: Vec3::new(0.0, 0.0, TALL),
                    focus: c.focus,
                    close: CLOSE_RADIUS,
                    far: FAR_RADIUS,
                    close_pitch: c.close_pitch,
                    pitch: 0.7,
                    yaw_speed: 0.0,
                    pitch_speed: 0.0,
                    zoom_target: 1.0,
                    zoom_speed: 0.0,
                })
            );
            let around = Around::nothing();
            let far = rig.orbit_place(&around) - rig.orbit_centre(&around);
            assert!(close(far.z, FAR_RADIUS * 0.7f32.cos(), 1e-4), "{}", far.z);
        }

        /// `ApplyOrbit` (0x0076EFA0) over `CameraRig::SetOrbit` (0x006C30D0): with both records held nothing is
        /// started again: the record's pitch, speeds and zoom target stay, and its pivot and focus are refreshed.
        #[test]
        fn apply_orbit_0x0076efa0_with_the_orbit_held_restarts_nothing() {
            let mut c = CameraController {
                focus: Vec3::new(1.0, 2.0, 3.0),
                height: TALL,
                ..CameraController::default()
            };
            let mut rig = rig_at(1.0);
            rig.set_pitch(0.7);
            c.apply_orbit(&mut rig);
            // One substep of a turn, a tilt and a zoom out leaves every speed of the record off 0.
            rig.set_zoom(0.5);
            rig.set_input(false, 1.0, 2.0);
            rig.update_around(0.01, &Around::nothing());
            let before = rig.orbit().copied().expect("the orbit started");
            assert!(before.yaw_speed != 0.0 && before.pitch_speed != 0.0 && before.zoom_speed != 0.0);
            c.focus = Vec3::new(5.0, 5.0, 5.0);
            c.apply_orbit(&mut rig);
            let after = rig.orbit().copied().expect("the orbit held");
            assert_eq!(
                (
                    after.pitch,
                    after.yaw_speed,
                    after.pitch_speed,
                    after.zoom_speed,
                    after.zoom_target
                ),
                (
                    before.pitch,
                    before.yaw_speed,
                    before.pitch_speed,
                    before.zoom_speed,
                    before.zoom_target
                )
            );
            assert_eq!(after.focus, c.focus);
            assert_eq!(after.pivot_offset, Vec3::new(0.0, 0.0, c.pivot_height(&rig)));
            assert_eq!(rig.behaviours().len(), 2);
        }
    }

    /// The zoom and the view: the constructors, the zoom's change and a script's zoom, the view switch with the pitch lock
    /// and the field of view, the reset behind the creature, the pivot's height and the focus with their eases, the
    /// tests of the level and of the screen.
    mod zoom_and_view {
        use super::super::*;
        use crate::camera::fixture::*;

        /// Fixture: a frame shorter than the rig's substep, seconds.
        const STEP: f32 = 0.01;
        /// Fixture: a sphere radius from which the scene answers "met": every sphere, and the wide sphere alone (between
        /// the 0.25 m of the narrow test and the 2.5 m of the wide one).
        const EVERY_SPHERE: f32 = 0.0;
        const WIDE_SPHERE_ONLY: f32 = 1.0;
        /// Fixture: the client of the flat screen tests and of the tactical ones, pixels.
        const FLAT_CLIENT: [f32; 2] = [800.0, 400.0];
        const TACTICAL_CLIENT: [f32; 2] = [1600.0, 900.0];
        /// Fixture: a creature's place far off any screen of these tests.
        const FAR_OFF: Vec3 = Vec3::new(1000.0, 1000.0, 0.0);

        /// A rig whose eased zoom stands at `z` on the setting's scale: with no orbit `SetZoom` (0x006C2BF0) writes it at
        /// once. The rig is as made otherwise: at the origin, looking along +y, 60 degrees.
        fn rig_at(z: f32) -> CameraRig {
            let mut rig = CameraRig::default();
            rig.set_zoom((z + 1.0) / 2.0);
            rig
        }

        /// A controller at `setting` with the view flag, the rig's blocked flag (+0x26) and the tactical block (+0x9E).
        fn zoomed(setting: f32, tactical: bool, blocked: bool, tactical_blocked: bool) -> CameraController {
            CameraController {
                setting,
                tactical,
                blocked,
                tactical_blocked,
                ..CameraController::default()
            }
        }

        /// A stage whose scene answers "met" to spheres from that radius up and blocks its rays or not.
        fn level(sphere_blocked_from: Option<f32>, ray_blocked: bool) -> Stage {
            let mut stage = Stage::with_scene();
            let scene = stage.scene_mut();
            scene.sphere_blocked_from = sphere_blocked_from;
            scene.ray_blocked = ray_blocked;
            stage
        }

        /// What `change` notches make of the setting at a `MouseZoomSensitivity`, as `ApplyZoomDelta` multiplies them.
        fn notch(change: f32, sensitivity: f32) -> f32 {
            change * (sensitivity * ZOOM_STEP)
        }

        /// The point a metre ahead that a rig as made puts at the pixel (`px`, `py`) of `client`.
        fn flat_point(client: [f32; 2], px: f32, py: f32) -> Vec3 {
            let half = (degrees_to_radians(FOV_CLOSE) / 2.0).tan();
            let aspect = client[0] / client[1];
            Vec3::new(
                (px / client[0] * 2.0 - 1.0) * half * aspect,
                1.0,
                (1.0 - py / client[1] * 2.0) * half,
            )
        }

        /// The constructors (`CameraControllerBase` 0x007EE9B0, `CameraControllerExplore` 0x0076F890): no script zoom,
        /// the rig's blocked flag clear, the key turn's rate and the eased height 0, the close pitch 85 degrees, no pitch
        /// kept, not a level of rooms, no tactical block, both pan offsets zero with no drag, the pull's speed and the
        /// party's height 0, no focus ease and no height ramp. With the flag clear a first frame of no zoom input sends
        /// no tutorial event though the setting is at its most.
        #[test]
        fn camera_controller_explore_0x0076f890_starts_with_nothing_pending_kept_or_eased() {
            let mut c = CameraController::default();
            assert_eq!(c.script_zoom, None);
            assert!(!c.blocked);
            assert_eq!(c.key_turn, 0.0);
            assert_eq!(c.height, 0.0);
            assert_eq!(c.close_pitch_degrees, RESET_PITCH);
            assert_eq!(c.kept_pitch, None);
            assert!(!c.room_level && !c.tactical_blocked);
            assert_eq!((c.pan, c.drag, c.drag_anchor), (Vec3::ZERO, Vec3::ZERO, None));
            assert_eq!(c.pull_speed, 0.0);
            assert_eq!(c.party_height, 0.0);
            assert!(!c.focus_ease.active);
            assert!(!c.height_ramp.active);
            let stage = Stage::default();
            assert!(!c.apply_zoom_delta(&CameraRig::default(), &stage.frame(), 0.0));
            assert_eq!(c.setting, 1.0);
        }

        /// One case of the zoom's change: the controller before, whether the level meets every sphere, the option, the
        /// change, and what is left: the setting, the tactical block, whether the tutorial's event is due and whether the
        /// level was asked.
        struct ZoomCase {
            name: &'static str,
            start: CameraController,
            level_blocked: bool,
            sensitivity: f32,
            change: f32,
            setting: f32,
            tactical_blocked: bool,
            event: bool,
            asked: bool,
        }

        /// `ApplyZoomDelta` (0x007EDBD0) with `CameraControllerExplore::OnZoomChanged` (0x0076FAA0) and the base's
        /// (0x007EE680). The setting moves by the change times `MouseZoomSensitivity` x 0.05. In the tactical view a
        /// change the rig's flag let through lifts the setting to 0.5 at least and marks the view blocked; with no flag
        /// nothing is tested or lifted. In the close view a change out asks the level and stops at 0.5 where it is met, a
        /// change in lifts the block without asking, and a zero change does neither. Every path then clamps the setting
        /// to -1..1 and clears the flag, and the event is due when the setting is at its most or the change was in.
        #[test]
        fn apply_zoom_delta_0x007edbd0_moves_the_setting_and_tells_on_zoom_changed() {
            let cases = [
                ZoomCase {
                    name: "a flagged tactical view is lifted to the close view's edge and blocked",
                    start: zoomed(-1.0, true, true, false),
                    level_blocked: false,
                    sensitivity: ZOOM_SENSITIVITY,
                    change: 0.0,
                    setting: CLOSE_VIEW_ZOOM,
                    tactical_blocked: true,
                    event: false,
                    asked: false,
                },
                ZoomCase {
                    name: "a flagged tactical view keeps a higher setting",
                    start: zoomed(0.8, true, true, false),
                    level_blocked: false,
                    sensitivity: ZOOM_SENSITIVITY,
                    change: 0.0,
                    setting: 0.8,
                    tactical_blocked: true,
                    event: false,
                    asked: false,
                },
                ZoomCase {
                    name: "an unflagged tactical view's notch out only clamps",
                    start: zoomed(-1.0, true, false, false),
                    level_blocked: true,
                    sensitivity: ZOOM_SENSITIVITY,
                    change: -1.0,
                    setting: -1.0,
                    tactical_blocked: false,
                    event: false,
                    asked: false,
                },
                ZoomCase {
                    name: "an unflagged tactical view's notch in does not lift the block",
                    start: zoomed(-1.0, true, false, true),
                    level_blocked: true,
                    sensitivity: ZOOM_SENSITIVITY,
                    change: 1.0,
                    setting: -1.0 + notch(1.0, ZOOM_SENSITIVITY),
                    tactical_blocked: true,
                    event: true,
                    asked: false,
                },
                ZoomCase {
                    name: "a notch in from the close view lifts the block without the clearance test",
                    start: zoomed(0.2, false, false, true),
                    level_blocked: true,
                    sensitivity: ZOOM_SENSITIVITY,
                    change: 1.0,
                    setting: 0.2 + notch(1.0, ZOOM_SENSITIVITY),
                    tactical_blocked: false,
                    event: true,
                    asked: false,
                },
                ZoomCase {
                    name: "a zero change in the close view neither tests nor lifts",
                    start: zoomed(0.2, false, true, true),
                    level_blocked: true,
                    sensitivity: ZOOM_SENSITIVITY,
                    change: 0.0,
                    setting: 0.2,
                    tactical_blocked: true,
                    event: false,
                    asked: false,
                },
                ZoomCase {
                    name: "a flagged tactical view past the most is clamped",
                    start: zoomed(0.95, true, true, false),
                    level_blocked: false,
                    sensitivity: ZOOM_SENSITIVITY,
                    change: 1.0,
                    setting: 1.0,
                    tactical_blocked: true,
                    event: true,
                    asked: false,
                },
                ZoomCase {
                    name: "the close view past the most is clamped",
                    start: zoomed(0.95, false, true, false),
                    level_blocked: false,
                    sensitivity: ZOOM_SENSITIVITY,
                    change: 1.0,
                    setting: 1.0,
                    tactical_blocked: false,
                    event: true,
                    asked: false,
                },
                ZoomCase {
                    name: "the close view past the least is clamped",
                    start: zoomed(-0.95, false, false, false),
                    level_blocked: false,
                    sensitivity: ZOOM_SENSITIVITY,
                    change: -1.0,
                    setting: -1.0,
                    tactical_blocked: false,
                    event: false,
                    asked: true,
                },
                ZoomCase {
                    name: "a setting at the most is due the event on a zero change",
                    start: zoomed(1.0, false, true, false),
                    level_blocked: false,
                    sensitivity: ZOOM_SENSITIVITY,
                    change: 0.0,
                    setting: 1.0,
                    tactical_blocked: false,
                    event: true,
                    asked: false,
                },
                ZoomCase {
                    name: "below the most a zero change is due no event",
                    start: zoomed(0.2, false, true, false),
                    level_blocked: false,
                    sensitivity: ZOOM_SENSITIVITY,
                    change: 0.0,
                    setting: 0.2,
                    tactical_blocked: false,
                    event: false,
                    asked: false,
                },
                ZoomCase {
                    name: "below the most a change out is due no event",
                    start: zoomed(0.2, false, false, false),
                    level_blocked: false,
                    sensitivity: ZOOM_SENSITIVITY,
                    change: -1.0,
                    setting: 0.2 + notch(-1.0, ZOOM_SENSITIVITY),
                    tactical_blocked: false,
                    event: false,
                    asked: true,
                },
                ZoomCase {
                    name: "below the most a change in is due the event",
                    start: zoomed(0.2, false, false, false),
                    level_blocked: false,
                    sensitivity: ZOOM_SENSITIVITY,
                    change: 1.0,
                    setting: 0.2 + notch(1.0, ZOOM_SENSITIVITY),
                    tactical_blocked: false,
                    event: true,
                    asked: false,
                },
                ZoomCase {
                    name: "a notch is the option times the step",
                    start: zoomed(0.2, false, false, false),
                    level_blocked: false,
                    sensitivity: 3.0,
                    change: 1.0,
                    setting: 0.2 + 3.0 * ZOOM_STEP,
                    tactical_blocked: false,
                    event: true,
                    asked: false,
                },
                ZoomCase {
                    name: "two notches are twice the step",
                    start: zoomed(0.2, false, false, false),
                    level_blocked: false,
                    sensitivity: ZOOM_SENSITIVITY,
                    change: 2.0,
                    setting: 0.2 + notch(2.0, ZOOM_SENSITIVITY),
                    tactical_blocked: false,
                    event: true,
                    asked: false,
                },
                ZoomCase {
                    name: "a notch scaled to nothing is a zero change",
                    start: zoomed(0.2, false, false, true),
                    level_blocked: true,
                    sensitivity: 0.0,
                    change: 1.0,
                    setting: 0.2,
                    tactical_blocked: true,
                    event: false,
                    asked: false,
                },
                ZoomCase {
                    name: "a notch out asks the level and stops where it is met",
                    start: zoomed(0.2, false, false, false),
                    level_blocked: true,
                    sensitivity: ZOOM_SENSITIVITY,
                    change: -1.0,
                    setting: CLOSE_VIEW_ZOOM,
                    tactical_blocked: false,
                    event: false,
                    asked: true,
                },
            ];
            for case in cases {
                let name = case.name;
                let mut stage = level(case.level_blocked.then_some(EVERY_SPHERE), false);
                stage.options.zoom_sensitivity = case.sensitivity;
                let mut c = case.start;
                let event = c.apply_zoom_delta(&CameraRig::default(), &stage.frame(), case.change);
                assert_eq!(c.setting, case.setting, "{name}");
                assert_eq!(c.tactical_blocked, case.tactical_blocked, "{name}");
                assert!(!c.blocked, "{name}: the flag is cleared");
                assert_eq!(event, case.event, "{name}");
                assert_eq!(!stage.asked().is_empty(), case.asked, "{name}");
            }
        }

        /// A controller at `setting` with a script's zoom toward `target`, after one base update of `dt` seconds with
        /// `wheel` notches: the setting and the target left.
        fn script_zoomed(setting: f32, target: f32, dt: f32, wheel: i32) -> (f32, Option<f32>) {
            let mut c = CameraController {
                setting,
                script_zoom: Some(target),
                ..CameraController::default()
            };
            let mut stage = Stage::default();
            stage.input.wheel = wheel;
            c.base_update(&mut CameraRig::default(), &stage.frame(), dt);
            (c.setting, c.script_zoom)
        }

        /// `CameraControllerBase::Update` (0x007EEB70), a script's zoom (+0x50): the setting moves by the frame's seconds
        /// toward the target's side, down when the target is the setting itself, the player's notches dropped and the
        /// target kept; it ends only past an end of the range, where the setting is that end and the target is gone; a
        /// target inside the range is swung about without end; the load-time step of 65505 s moves nothing.
        #[test]
        fn update_0x007eeb70_runs_a_scripts_zoom_by_dt_to_an_end_of_the_range() {
            let dt = 0.1;
            for (name, setting, target, dt, wheel, want) in [
                ("a target below moves down", 0.2, 0.0, dt, 3, (0.2 - dt, Some(0.0))),
                (
                    "a target at the setting moves down",
                    0.2,
                    0.2,
                    dt,
                    3,
                    (0.2 - dt, Some(0.2)),
                ),
                ("a target above moves up", 0.2, 0.9, dt, 3, (0.2 + dt, Some(0.9))),
                ("past the most it ends at 1", 0.95, 1.0, dt, 0, (1.0, None)),
                ("past the least it ends at -1", -0.95, -1.0, dt, 0, (-1.0, None)),
                (
                    "short of the least it stays pending",
                    -0.85,
                    -1.0,
                    dt,
                    0,
                    (-0.85 - dt, Some(-1.0)),
                ),
                (
                    "the load-time step moves nothing",
                    0.2,
                    -1.0,
                    SETTLE_STEP,
                    0,
                    (0.2, Some(-1.0)),
                ),
            ] {
                assert_eq!(script_zoomed(setting, target, dt, wheel), want, "{name}");
            }
            // A target inside the range is never reached: the setting passes it, turns back the frame after (the side is
            // read anew each frame, 0x007EEBF4), and swings about it within a frame's step for as long as the game runs.
            let mut c = CameraController {
                setting: 0.5,
                script_zoom: Some(0.0),
                ..CameraController::default()
            };
            let (mut rig, stage) = (CameraRig::default(), Stage::default());
            for _ in 0..100 {
                c.base_update(&mut rig, &stage.frame(), dt);
                assert_eq!(c.script_zoom, Some(0.0));
                assert!(c.setting.abs() <= 0.5 + 1e-3, "{}", c.setting);
            }
            assert!(c.setting.abs() < dt + 0.01, "{}", c.setting);
        }

        /// `CameraControllerBase::Update` (0x007EEB70): under the pitch lock (+0x5C) the pitch rate handed to the rig is 0
        /// while the yaw rate goes through, negated; without the lock the pitch rate goes through too. Read as the
        /// orbit's lag speeds after one substep of the rig.
        #[test]
        fn update_0x007eeb70_drops_the_tilt_while_the_pitch_is_locked() {
            let speeds = |pitch_lock: bool| {
                let mut c = CameraController {
                    pitch_lock,
                    ..CameraController::default()
                };
                let mut rig = CameraRig::default();
                rig.start_orbit(NO_OBJECT, Vec3::ZERO, CLOSE_RADIUS, FAR_RADIUS, 1.0, Some(Vec3::ZERO));
                let mut stage = Stage::default();
                stage.input.look = true;
                stage.input.latched = true;
                stage.input.mouse = [10, 10];
                c.base_update(&mut rig, &stage.frame(), STEP);
                rig.update_blends(STEP);
                let orbit = rig.orbit().expect("the orbit started");
                (orbit.yaw_speed, orbit.pitch_speed)
            };
            let (yaw, pitch) = speeds(true);
            assert!(yaw < 0.0, "{yaw}");
            assert_eq!(pitch, 0.0);
            let (yaw, pitch) = speeds(false);
            assert!(yaw < 0.0 && pitch < 0.0, "{yaw} {pitch}");
        }

        /// `UpdateTargetHeight` (0x007EEA70): a gap under 1e-6 is put on the creature's height; else the height moves
        /// toward it by gap / 0.15 x dt, the whole gap at most, up or down; a gap of 1e-6 itself is eased.
        #[test]
        fn update_target_height_0x007eea70_eases_by_the_gap_over_its_time() {
            /// Fixture: a creature's height, and a frame at 60 a second.
            const CREATURE: f32 = 1.75;
            const FRAME: f32 = 1.0 / 60.0;
            let after = |height: f32, tall: f32, dt: f32| {
                let mut c = CameraController {
                    height,
                    ..CameraController::default()
                };
                c.update_target_height(tall, dt);
                c.height
            };
            let step = CREATURE / TARGET_HEIGHT_EASE_SECONDS * FRAME;
            assert_eq!(TARGET_HEIGHT_EASE_SECONDS, 0.15);
            for (name, height, tall, dt, want) in [
                (
                    "a gap under the epsilon from below snaps",
                    CREATURE - TARGET_HEIGHT_SNAP / 2.0,
                    CREATURE,
                    0.001,
                    CREATURE,
                ),
                (
                    "a gap under the epsilon from above snaps",
                    CREATURE + TARGET_HEIGHT_SNAP / 2.0,
                    CREATURE,
                    0.001,
                    CREATURE,
                ),
                (
                    "it rises by the gap over the ease's seconds",
                    0.0,
                    CREATURE,
                    FRAME,
                    step,
                ),
                ("it falls by the same step", 2.0, 0.25, FRAME, 2.0 - step),
                ("it rises the whole gap at most", 0.0, CREATURE, 1.0, CREATURE),
                ("it falls the whole gap at most", 2.0, 0.25, 1.0, 0.25),
            ] {
                assert_ne!(height, tall, "{name}: the fixture has a gap");
                assert_eq!(after(height, tall, dt), want, "{name}");
            }
            let eased = after(0.0, TARGET_HEIGHT_SNAP, FRAME);
            assert!(eased > 0.0 && eased < TARGET_HEIGHT_SNAP, "{eased}");
        }

        /// `GetNormalizedZoom` (0x007EE7D0, over `NormalizeZoom` 0x007EE770 and `GetZoomRange` 0x007EE750): the setting
        /// over the span of two from -1.
        #[test]
        fn get_zoom_range_0x007ee750_normalizes_the_setting_over_a_span_of_two() {
            for (setting, want) in [(-1.0, 0.0), (1.0, 1.0), (0.0, 0.5), (0.5, 0.75)] {
                assert_eq!(
                    zoomed(setting, false, false, false).normalized_zoom(),
                    want,
                    "setting {setting}"
                );
            }
        }

        /// `SetPitchLockForView` (0x0076EA90) inside `UpdateViewSwitch` (0x0076FBF0): the lock is written from the view
        /// flag each frame, whatever it was: free in the close view, locked in the tactical one, locked the frame the
        /// rig's zoom is found under 0.5 and freed the frame it is found at 0.5 again.
        #[test]
        fn set_pitch_lock_for_view_0x0076ea90_locks_the_tactical_view_and_frees_the_close_one() {
            for (name, z, setting, flag, was_locked, want) in [
                ("held in the close view", 0.9, 0.9, false, true, (false, false)),
                ("held in the tactical view", -1.0, -1.0, true, false, (true, true)),
                (
                    "crossing under the line",
                    CLOSE_VIEW_ZOOM - 0.01,
                    0.8,
                    false,
                    false,
                    (true, true),
                ),
                ("back at the line", CLOSE_VIEW_ZOOM, 0.8, true, true, (false, false)),
            ] {
                let mut c = CameraController {
                    pitch_lock: was_locked,
                    ..zoomed(setting, flag, false, false)
                };
                c.update_view_switch(&mut rig_at(z), STEP);
                assert_eq!((c.tactical, c.pitch_lock), want, "{name}");
            }
        }

        /// `UpdateViewSwitch` (0x0076FBF0) sets the lock before `UpdatePitch` (0x0076F1B0): with a pitch kept and the
        /// zoom off -1 `UpdatePitch` lets the lock go again; at -1 the kept pitch is cleared and the lock stays.
        #[test]
        fn set_pitch_lock_for_view_0x0076ea90_runs_before_update_pitch_clears_it() {
            /// Fixture: a pitch kept on the way out, degrees.
            const KEPT: f32 = 60.0;
            let mut c = CameraController {
                kept_pitch: Some(KEPT),
                ..zoomed(-0.5, true, false, false)
            };
            c.update_view_switch(&mut rig_at(-0.5), STEP);
            assert!(c.tactical);
            assert!(!c.pitch_lock);
            c.setting = -1.0;
            c.update_view_switch(&mut rig_at(-1.0), STEP);
            assert_eq!(c.kept_pitch, None);
            assert!(c.pitch_lock);
        }

        /// `UpdateFieldOfView` (0x0076F120) inside `UpdateViewSwitch` (0x0076FBF0): under 0.5 of the rig's zoom the
        /// field of view is (1 - t) x 60 + t x 42.5 by the view's blend t, 51.25 degrees at -0.25; and it is set at once
        /// (`SetFOV` with no seconds), a blend under way dropped.
        #[test]
        fn update_field_of_view_0x0076f120_blends_close_to_tactical_at_once() {
            let fov_at = |z: f32| {
                let mut rig = rig_at(z);
                CameraController::default().update_view_switch(&mut rig, STEP);
                rig.fov
            };
            for z in [0.0, -0.5, 0.25, 0.49] {
                let t = get_view_blend(CameraController::default().zoom(&rig_at(z)));
                assert_eq!(fov_at(z), (1.0 - t) * FOV_CLOSE + t * FOV_TACTICAL, "zoom {z}");
            }
            assert!(
                (fov_at(0.0) - (60.0 * 2.0 / 3.0 + 42.5 / 3.0)).abs() < 1e-4,
                "{}",
                fov_at(0.0)
            );
            assert!((fov_at(-0.25) - 51.25).abs() < 1e-4, "{}", fov_at(-0.25));
            // At once: a blend toward another field of view is dropped and the value is on the rig the same update.
            let mut rig = CameraRig::default();
            rig.set_fov(30.0, 1.0, 0);
            assert!(!rig.behaviours().is_empty());
            for (z, want) in [(-1.0, FOV_TACTICAL), (1.0, FOV_CLOSE), (-1.0, FOV_TACTICAL)] {
                rig.set_zoom((z + 1.0) / 2.0);
                CameraController::default().update_view_switch(&mut rig, STEP);
                assert_eq!(rig.fov, want, "zoom {z}");
                assert!(rig.behaviours().is_empty(), "zoom {z}");
            }
        }

        /// `SetPitchFromZoom` (0x0076F550) from `ResetBehind` (0x00770FF0): the rig's pitch is (1 - n) x 45 + n x the
        /// close pitch in degrees (+0x94, as it stands) for the normalised setting n, whatever the rig's eased zoom.
        #[test]
        fn set_pitch_from_zoom_0x0076f550_weighs_the_close_pitch_by_the_setting() {
            let reset = |z: f32, setting: f32, close: f32| {
                let mut c = CameraController {
                    close_pitch_degrees: close,
                    ..zoomed(setting, false, false, false)
                };
                let mut rig = rig_at(z);
                c.reset_behind(&mut rig, &Stage::default().frame());
                rig.measured_pitch()
            };
            for (name, z, setting, close, want) in [
                (
                    "the tactical setting under a close zoom",
                    1.0,
                    -1.0,
                    RESET_PITCH,
                    TACTICAL_PITCH,
                ),
                (
                    "the tactical setting under a far zoom",
                    -1.0,
                    -1.0,
                    RESET_PITCH,
                    TACTICAL_PITCH,
                ),
                (
                    "the close setting under a far zoom",
                    -1.0,
                    1.0,
                    RESET_PITCH,
                    RESET_PITCH,
                ),
                ("the tactical setting, close pitch 30", 0.0, -1.0, 30.0, TACTICAL_PITCH),
                (
                    "the tactical setting, close pitch 120",
                    0.0,
                    -1.0,
                    120.0,
                    TACTICAL_PITCH,
                ),
                ("the close setting, close pitch 30", 0.0, 1.0, 30.0, 30.0),
                ("the close setting, close pitch 60", 0.0, 1.0, 60.0, 60.0),
                ("the close setting, close pitch 120", 0.0, 1.0, 120.0, 120.0),
            ] {
                assert_eq!(reset(z, setting, close), degrees_to_radians(want), "{name}");
            }
        }

        /// `SetPitchFromZoom` (0x0076F550) sets the pitch through `CameraRig::SetPitch` (0x006C2BC0): the orbit's live
        /// pitch, the rig's measured pitch and the pitch kept for the far place, so `GetOrbitPlace` (0x006C3270) after a
        /// reset is at the reset's pitch.
        #[test]
        fn set_pitch_from_zoom_0x0076f550_sets_both_the_pitch_and_the_far_pitch() {
            /// Fixture: a close pitch, degrees, and a setting whose normalised value is 0.75.
            const CLOSE: f32 = 70.0;
            const SETTING: f32 = 0.5;
            let mut c = CameraController {
                close_pitch_degrees: CLOSE,
                ..zoomed(SETTING, false, false, false)
            };
            let mut rig = CameraRig::default();
            rig.start_orbit(NO_OBJECT, Vec3::ZERO, CLOSE_RADIUS, FAR_RADIUS, 1.0, Some(Vec3::ZERO));
            let stage = Stage::default();
            c.reset_behind(&mut rig, &stage.frame());
            let want = degrees_to_radians(0.25 * TACTICAL_PITCH + 0.75 * CLOSE);
            assert_eq!(rig.measured_pitch(), want);
            assert_eq!(rig.orbit().expect("the orbit started").pitch, want);
            assert_eq!(
                rig.orbit_place(&stage.around()),
                from_spherical(FAR_RADIUS, rig.measured_yaw(), want)
            );
        }

        /// `ResetBehind` (0x00770FF0): the party's height is put on its goal at once only in the tactical view
        /// (`EaseTacticalHeight` 0x00770030 with the step of 65505 s), and stays where no member is listed.
        #[test]
        fn reset_behind_0x00770ff0_snaps_the_party_height_in_the_tactical_view_alone() {
            /// Fixture: the party's height before the reset, and two members whose mean height, 7, is over the highest
            /// less the margin.
            const BEFORE: f32 = 3.0;
            const MEAN: f32 = 7.0;
            let members = vec![
                member_at(Vec3::new(0.0, 0.0, 10.0), true),
                member_at(Vec3::new(2.0, 0.0, 4.0), false),
            ];
            assert_eq!(party_height(&members), Some(MEAN));
            for (name, tactical, members, want) in [
                ("outside the tactical view it stays", false, members.clone(), BEFORE),
                ("in the tactical view it is on the goal", true, members, MEAN),
                ("with no member it stays", true, Vec::new(), BEFORE),
            ] {
                let mut c = CameraController {
                    party_height: BEFORE,
                    ..zoomed(1.0, tactical, false, false)
                };
                let mut stage = Stage::default();
                stage.party.members = members;
                c.reset_behind(&mut CameraRig::default(), &stage.frame());
                assert!((c.party_height - want).abs() < 1e-5, "{name}: {}", c.party_height);
            }
        }

        /// `ResetBehind` (0x00770FF0): both pan offsets are zeroed (`ClearPan` 0x0076EC00) and a drag's anchor stays; a
        /// focus ease and a height ramp under way are left as they are.
        #[test]
        fn reset_behind_0x00770ff0_clears_the_pan_and_leaves_a_running_ease() {
            /// Fixture: a drag's anchor, pixels.
            const ANCHOR: [i32; 2] = [100, 50];
            let mut c = CameraController {
                pan: Vec3::new(3.0, -2.0, 1.5),
                drag: Vec3::new(1.0, 1.0, 0.0),
                drag_anchor: Some(ANCHOR),
                ..CameraController::default()
            };
            c.focus_ease
                .start(Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 2.0, 3.0), 0.5);
            c.focus_ease.update(0.1);
            c.height_ramp.begin(1.8, 1.2, 0.5);
            c.height_ramp.advance(0.1);
            let (ease, ramp) = (c.focus_ease, c.height_ramp);
            c.reset_behind(&mut CameraRig::default(), &Stage::default().frame());
            assert_eq!((c.pan, c.drag, c.drag_anchor), (Vec3::ZERO, Vec3::ZERO, Some(ANCHOR)));
            assert!(ease.active && ramp.active);
            assert_eq!((c.focus_ease, c.height_ramp), (ease, ramp));
        }

        /// `CameraControllerExplore::Update` (0x007714B0) calls `UpdateRoofFade(false)` (0x0076F5A0) after
        /// `ApplyOrbit`, and the rig's update comes after the controller's (`GameModeExplore::UpdateCamera`
        /// 0x0070B6C0): the rise it tests (`IsCameraAboveRoofCutoff` 0x0076F6E0) is the final place the rig's last
        /// update left over the focus this update set. A reset's test (`ResetBehind` 0x00770FF0,
        /// `UpdateRoofFade(true)`) is made before the reset, over the focus as it stood.
        #[test]
        fn update_0x007714b0_tests_the_roof_with_the_place_before_the_rigs_update() {
            /// Fixture: the final place's height before the frame, and the focus's before the reset.
            const PLACE_Z: f32 = 9.0;
            const FOCUS_Z: f32 = -3.0;
            let stage = Stage::default();
            let mut c = CameraController {
                focus: Vec3::new(0.0, 0.0, FOCUS_Z),
                ..CameraController::default()
            };
            c.request_reset();
            let mut rig = CameraRig::default();
            rig.place = [0.0, 0.0, PLACE_Z, 0.0];
            let told = crate::camera::update(&mut c, &mut rig, &stage.frame(), STEP);
            assert_eq!(told.reset, Some(PLACE_Z - FOCUS_Z));
            assert_eq!(told.rise, PLACE_Z - c.focus().z);
            assert_ne!(c.focus().z, FOCUS_Z, "the update set the focus");
            let before = rig.place[2];
            let told = crate::camera::update(&mut c, &mut rig, &stage.frame(), STEP);
            assert_eq!(told.reset, None);
            assert_eq!(told.rise, before - c.focus().z);
        }

        /// `GameModeController::RequestCameraReset` (0x006949C0) sets a byte (+0x25): asked twice before an update it is
        /// one reset, which the next base update runs and clears, in either view.
        #[test]
        fn request_camera_reset_0x006949c0_asked_twice_is_one_reset() {
            for tactical in [false, true] {
                let mut stage = Stage::default();
                stage.party.members = vec![member_at(Vec3::new(0.0, 0.0, 10.0), true)];
                let run = |asks: u32| {
                    let mut c = CameraController {
                        party_height: 3.0,
                        ..zoomed(1.0, tactical, false, false)
                    };
                    let mut rig = CameraRig::default();
                    rig.set_yaw(0.4);
                    for _ in 0..asks {
                        c.request_reset();
                    }
                    let first = c.base_update(&mut rig, &stage.frame(), STEP).reset;
                    let second = c.base_update(&mut rig, &stage.frame(), STEP).reset;
                    (c, rig, first, second)
                };
                let (once, twice) = (run(1), run(2));
                assert!(once.2.is_some() && once.3.is_none(), "tactical {tactical}");
                assert_eq!(once, twice, "tactical {tactical}");
            }
        }

        /// The load-time placing ([`crate::camera::settle`]: `GameModeLoading::BeginFade` 0x006C60F0) runs both updates
        /// with a step of 65505 s, which ends every ease at once: the pivot's height is the creature's.
        #[test]
        fn begin_fade_0x006c60f0_puts_the_pivot_height_on_the_creatures_at_once() {
            let (mut c, mut rig) = (CameraController::default(), CameraRig::default());
            let stage = Stage::default();
            crate::camera::settle(&mut c, &mut rig, &stage.frame(), false);
            assert_eq!(c.height, TALL);
            assert_eq!(c.pivot_height(&rig), TALL);
        }

        /// The load-time placing ([`crate::camera::settle`]: `GameModeLoading::BeginFade` 0x006C60F0): a focus ease and
        /// its height ramp under way are ended by the step of 65505 s, the focus on the creature's place and the pivot's
        /// height the creature's.
        #[test]
        fn begin_fade_0x006c60f0_ends_the_focus_ease_and_its_height_ramp() {
            /// Fixture: the creature's place.
            const LIVE: Vec3 = Vec3::new(10.0, 20.0, 1.0);
            let (mut c, mut rig) = (CameraController::default(), CameraRig::default());
            c.focus_ease.start(Vec3::new(4.0, 5.0, 0.0), LIVE, 0.5);
            c.focus_ease.update(0.1);
            c.height_ramp.begin(1.0, TALL, 0.5);
            c.height_ramp.advance(0.1);
            assert!(c.focus_ease.active && c.height_ramp.active);
            let stage = Stage {
                target: Some(target_at(LIVE)),
                ..Stage::default()
            };
            crate::camera::settle(&mut c, &mut rig, &stage.frame(), false);
            assert!(!c.focus_ease.active && !c.height_ramp.active);
            assert_eq!(c.focus(), LIVE);
            assert_eq!(c.pivot_height(&rig), TALL);
        }

        /// `CameraControllerExplore::Update` (0x007714B0) switches the view before the base update reads the input: a
        /// close view found under 0.5 goes to -1 first, and the frame's notch in is added to that.
        #[test]
        fn camera_controller_explore_update_0x007714b0_switches_the_view_before_the_input() {
            let mut c = zoomed(0.4, false, false, false);
            let mut stage = Stage::default();
            stage.input.wheel = 1;
            c.update(&mut rig_at(0.4), &stage.frame(), STEP);
            assert!(c.tactical);
            assert_eq!(c.setting, -1.0 + notch(1.0, ZOOM_SENSITIVITY));
        }

        /// `CameraControllerExplore::Update` (0x007714B0) releases a block (`ReleaseBlockedTactical` 0x0076FBC0) after
        /// the base update made it: a tactical view the rig flagged is blocked at 0.5 where the level is still met, and
        /// over a clear level is blocked and released in the same update, ending at -1.
        #[test]
        fn camera_controller_explore_update_0x007714b0_releases_the_block_after_the_input() {
            for (name, met, want) in [
                ("the level still met", Some(EVERY_SPHERE), (CLOSE_VIEW_ZOOM, true)),
                ("the level clear", None, (-1.0, false)),
            ] {
                let mut c = zoomed(-1.0, true, false, false);
                c.flag_blocked();
                c.update(&mut rig_at(-1.0), &level(met, false).frame(), STEP);
                assert_eq!((c.setting, c.tactical_blocked), want, "{name}");
            }
        }

        /// `ReleaseBlockedTactical` (0x0076FBC0) at the end of `Update` (0x007714B0) asks `IsTacticalViewClear` wide: a
        /// blocked view is released to -1 only where the 2.5 m sphere at the far place and the ray from it to the pivot
        /// are both clear, or in a level of rooms whatever the scene answers.
        #[test]
        fn release_blocked_tactical_0x0076fbc0_asks_the_wide_test_with_its_ray() {
            for (name, rooms, sphere_blocked_from, ray_blocked, released) in [
                ("all clear", false, None, false, true),
                (
                    "the wide sphere met, the ray clear",
                    false,
                    Some(WIDE_SPHERE_ONLY),
                    false,
                    false,
                ),
                (
                    "the wide sphere met, the ray blocked",
                    false,
                    Some(WIDE_SPHERE_ONLY),
                    true,
                    false,
                ),
                ("the sphere clear, the ray blocked", false, None, true, false),
                ("a level of rooms, everything met", true, Some(EVERY_SPHERE), true, true),
            ] {
                let mut c = CameraController {
                    room_level: rooms,
                    ..zoomed(CLOSE_VIEW_ZOOM, true, false, true)
                };
                let mut rig = rig_at(-1.0);
                let stage = level(sphere_blocked_from, ray_blocked);
                c.update(&mut rig, &stage.frame(), STEP);
                let want = if released {
                    (-1.0, false)
                } else {
                    (CLOSE_VIEW_ZOOM, true)
                };
                assert_eq!((c.setting, c.tactical_blocked), want, "{name}");
                if !rooms {
                    assert_eq!(
                        stage.asked()[0],
                        Asked::Sphere {
                            at: rig.orbit_place(&stage.around()),
                            radius: WIDE_SCALE * PULL_RADIUS,
                            mask: PULL_MASK,
                        },
                        "{name}"
                    );
                }
            }
        }

        /// `IsTacticalViewClear` (0x0076F380): a level of rooms is clear and nothing is asked; else the answer is the
        /// sphere's at the far place, and for the wide test the ray's too, cast only where the sphere is clear; with no
        /// scene both tests pass.
        #[test]
        fn is_tactical_view_clear_0x0076f380_answers_by_the_sphere_then_the_ray() {
            // name, rooms, the scene (spheres met from, rays blocked), wide, the answer, spheres and rays asked.
            for (name, rooms, scene, wide, want, spheres, rays) in [
                (
                    "rooms, narrow",
                    true,
                    Some((Some(EVERY_SPHERE), true)),
                    false,
                    true,
                    0,
                    0,
                ),
                ("rooms, wide", true, Some((Some(EVERY_SPHERE), true)), true, true, 0, 0),
                ("narrow, the sphere clear", false, Some((None, true)), false, true, 1, 0),
                (
                    "narrow, the sphere met",
                    false,
                    Some((Some(EVERY_SPHERE), false)),
                    false,
                    false,
                    1,
                    0,
                ),
                (
                    "wide, the sphere met casts no ray",
                    false,
                    Some((Some(EVERY_SPHERE), false)),
                    true,
                    false,
                    1,
                    0,
                ),
                ("wide, the ray clear", false, Some((None, false)), true, true, 1, 1),
                ("wide, the ray blocked", false, Some((None, true)), true, false, 1, 1),
                ("no scene, narrow", false, None, false, true, 0, 0),
                ("no scene, wide", false, None, true, true, 0, 0),
            ] {
                let stage = scene.map_or_else(Stage::default, |(met, blocked)| level(met, blocked));
                let c = CameraController {
                    room_level: rooms,
                    ..zoomed(-1.0, true, false, false)
                };
                assert_eq!(
                    c.is_tactical_view_clear(&rig_at(-1.0), &stage.frame(), wide),
                    want,
                    "{name}"
                );
                let asked = stage.asked();
                let count = |sphere: bool| {
                    asked
                        .iter()
                        .filter(|a| matches!(a, Asked::Sphere { .. }) == sphere)
                        .count()
                };
                assert_eq!((count(true), count(false)), (spheres, rays), "{name}");
            }
        }

        /// `IsTacticalViewClear` (0x0076F380): the sphere is asked at `GetOrbitPlace` (0x006C3270: the orbit's centre
        /// plus the far radius at the measured yaw and the pitch kept) whatever the zoom, 0.25 m under 0x1024 for the
        /// narrow test and 2.5 m for the wide one, whose ray runs from that place to the pivot (the focus plus the
        /// pivot's height) under 0x20.
        #[test]
        fn is_tactical_view_clear_0x0076f380_asks_at_the_far_orbit_place_and_to_the_pivot() {
            /// Fixture: the orbit's focus and pivot offset, its yaw and pitch, and the controller's focus.
            const ORBIT_FOCUS: Vec3 = Vec3::new(2.0, -3.0, 1.0);
            const PIVOT_OFFSET: Vec3 = Vec3::new(0.0, 0.0, 1.5);
            const YAW: f32 = 0.7;
            const PITCH: f32 = 1.1;
            const FOCUS: Vec3 = Vec3::new(4.0, 1.0, 2.0);
            assert_eq!((PULL_RADIUS, PULL_MASK), (0.25, 0x1024));
            assert_eq!(WIDE_SCALE * PULL_RADIUS, 2.5);
            assert_eq!(TACTICAL_RAY_MASK, 0x20);
            for zoom in [1.0, 0.5, 0.0] {
                let mut rig = CameraRig::default();
                rig.set_zoom(zoom);
                rig.start_orbit(
                    NO_OBJECT,
                    PIVOT_OFFSET,
                    CLOSE_RADIUS,
                    FAR_RADIUS,
                    1.0,
                    Some(ORBIT_FOCUS),
                );
                rig.set_yaw(YAW);
                rig.set_pitch(PITCH);
                let c = CameraController {
                    focus: FOCUS,
                    ..CameraController::default()
                };
                let narrow = level(None, false);
                let place = rig.orbit_place(&narrow.around());
                let far = ORBIT_FOCUS + PIVOT_OFFSET + from_spherical(FAR_RADIUS, YAW, PITCH);
                assert!((place - far).length() < 1e-5, "zoom {zoom}: {place:?}");
                assert!(c.is_tactical_view_clear(&rig, &narrow.frame(), false));
                assert_eq!(
                    narrow.asked(),
                    vec![Asked::Sphere {
                        at: place,
                        radius: PULL_RADIUS,
                        mask: PULL_MASK,
                    }],
                    "zoom {zoom}"
                );
                let wide = level(None, false);
                assert!(c.is_tactical_view_clear(&rig, &wide.frame(), true));
                assert_eq!(
                    wide.asked(),
                    vec![
                        Asked::Sphere {
                            at: place,
                            radius: WIDE_SCALE * PULL_RADIUS,
                            mask: PULL_MASK,
                        },
                        Asked::Ray {
                            from: place,
                            to: FOCUS + Vec3::new(0.0, 0.0, c.pivot_height(&rig)),
                            mask: TACTICAL_RAY_MASK,
                        },
                    ],
                    "zoom {zoom}"
                );
            }
        }

        /// `Camera::VectorEase::Update` (0x0076F7F0): the elapsed time adds up to the length at most; the value is
        /// `Math::SineEaseVector` (0x0076EE60) of the fraction between the start, which is kept, and the end; at the
        /// whole length the value is the end and the ease stops; an ease that does not run is not stepped.
        #[test]
        fn vector_ease_update_0x0076f7f0_follows_the_sine_to_its_end_and_stops() {
            let started = |to: Vec3| {
                let mut ease = VectorEase::default();
                ease.start(Vec3::ZERO, to, 1.0);
                ease
            };
            // Half the length is halfway, and the ease still runs.
            let mut ease = started(Vec3::new(4.0, 2.0, 0.0));
            ease.update(0.5);
            assert!(
                (ease.current - Vec3::new(2.0, 1.0, 0.0)).length() < 1e-5,
                "{:?}",
                ease.current
            );
            assert!(ease.active);
            // A quarter of the length is (1 - cos(pi / 4)) / 2 of the way: slow at the start.
            let mut ease = started(Vec3::new(10.0, 0.0, 0.0));
            ease.update(0.25);
            let want = 10.0 * (1.0 - std::f32::consts::FRAC_1_SQRT_2) / 2.0;
            assert!((ease.current.x - want).abs() < 1e-4, "{:?}", ease.current);
            assert!(ease.current.x < 1.5);
            // The start is kept across steps, whatever end is written between them.
            let from = Vec3::new(1.0, 2.0, 3.0);
            let mut ease = VectorEase::default();
            ease.start(from, Vec3::new(9.0, 9.0, 9.0), 1.0);
            ease.update(0.3);
            ease.to = Vec3::new(5.0, 5.0, 5.0);
            ease.update(0.3);
            assert_eq!(ease.from, from);
            // At or past the length it is on its end and stops.
            let live = Vec3::new(4.0, 2.0, 1.0);
            for dt in [1.0, 3.0] {
                let mut ease = started(live);
                ease.update(dt);
                assert!(!ease.active, "dt {dt}");
                assert_eq!((ease.current, ease.elapsed), (live, 1.0), "dt {dt}");
            }
            // The steps add up: two halves end it.
            let mut ease = started(live);
            ease.update(0.5);
            assert!(ease.active);
            ease.update(0.5);
            assert!(!ease.active);
            assert_eq!(ease.current, live);
            // An ease that does not run is not stepped.
            let mut idle = VectorEase::default();
            idle.update(0.5);
            assert_eq!(idle, VectorEase::default());
        }

        /// `StepFocusEase` (0x0076FB60) inside `UpdateFocus` (0x00771250) writes the ease's end from the creature's place
        /// each step: the value heads for where the creature is now.
        #[test]
        fn vector_ease_update_0x0076f7f0_heads_for_the_creature_where_it_is_now() {
            let mut c = CameraController::default();
            c.focus_ease.start(Vec3::ZERO, Vec3::new(4.0, 0.0, 0.0), 1.0);
            let mut rig = rig_at(1.0);
            let mut stage = Stage {
                target: Some(target_at(Vec3::new(4.0, 0.0, 0.0))),
                ..Stage::default()
            };
            c.update_focus(&mut rig, &stage.frame(), 0.25);
            stage.target = Some(target_at(Vec3::new(0.0, 8.0, 0.0)));
            c.update_focus(&mut rig, &stage.frame(), 0.25);
            assert!((c.focus - Vec3::new(0.0, 4.0, 0.0)).length() < 1e-5, "{:?}", c.focus);
        }

        /// `StepFocusEase` (0x0076FB60) inside `UpdateFocus` (0x00771250) writes the height ramp's end from the eased
        /// height each step and advances it (`Math::SineFade::Advance` 0x005CC4D0): the pivot's height follows the sine
        /// toward the height as it is now, lands on it at the ramp's length and the ramp stops, after which the pivot's
        /// height is the eased height itself.
        #[test]
        fn step_focus_ease_0x0076fb60_ramps_the_pivot_height_to_the_height_as_it_is_now() {
            // A controller of that eased height whose ramp began at `from`, a second long.
            let ramping = |height: f32, from: f32| {
                let mut c = CameraController {
                    height,
                    ..CameraController::default()
                };
                c.height_ramp.begin(from, height, 1.0);
                c
            };
            let mut rig = rig_at(1.0);
            let stage = Stage::default();
            // Halfway is the mean of the start and the height; a height changed since is the end it lands on.
            let mut c = ramping(2.0, 1.0);
            c.update_focus(&mut rig, &stage.frame(), 0.5);
            assert!((c.pivot_height(&rig) - 1.5).abs() < 1e-6, "{}", c.pivot_height(&rig));
            c.height = 3.0;
            c.update_focus(&mut rig, &stage.frame(), 0.5);
            assert_eq!(c.pivot_height(&rig), 3.0);
            assert!(!c.height_ramp.active);
            // The height changed mid-ramp is headed for from the start: halfway between 1 and 3.
            let mut c = ramping(5.0, 1.0);
            c.update_focus(&mut rig, &stage.frame(), 0.25);
            c.height = 3.0;
            c.update_focus(&mut rig, &stage.frame(), 0.25);
            assert!((c.pivot_height(&rig) - 2.0).abs() < 1e-6, "{}", c.pivot_height(&rig));
            // A quarter of the way is (1 - cos(pi / 4)) / 2 of the span; at its length the ramp is on the height and
            // stops, and the pivot's height is the eased height from then on.
            let mut c = ramping(2.0, 0.0);
            c.update_focus(&mut rig, &stage.frame(), 0.25);
            let want = 2.0 * (1.0 - std::f32::consts::FRAC_1_SQRT_2) / 2.0;
            assert!((c.pivot_height(&rig) - want).abs() < 1e-5, "{}", c.pivot_height(&rig));
            c.update_focus(&mut rig, &stage.frame(), 0.75);
            assert_eq!(c.pivot_height(&rig), 2.0);
            assert!(!c.height_ramp.active);
            c.height = 4.0;
            c.update_focus(&mut rig, &stage.frame(), 0.1);
            assert_eq!(c.pivot_height(&rig), 4.0);
        }

        /// `GetPivotOffset` (0x0076F640): the running ramp's value, else the eased height; from 0.5 of the rig's zoom up
        /// as it is, under it blended toward 1.8 m by the view's blend, the ramp's value as the height's.
        #[test]
        fn get_pivot_offset_0x0076f640_is_the_ramp_or_the_height_blended_under_the_close_view() {
            // name, the zoom, the running ramp's value, the eased height, the pivot's height and its tolerance.
            for (name, z, ramp, height, want, tolerance) in [
                ("the running ramp's value", 1.0, Some(3.0), 1.0, 3.0, 0.0),
                ("without a ramp the height", 1.0, None, 1.0, 1.0, 0.0),
                ("without a ramp a taller height", 1.0, None, 2.5, 2.5, 0.0),
                (
                    "unblended at the close view's edge",
                    CLOSE_VIEW_ZOOM,
                    None,
                    1.0,
                    1.0,
                    0.0,
                ),
                (
                    "the ramp unblended at the close view's edge",
                    CLOSE_VIEW_ZOOM,
                    Some(3.0),
                    1.0,
                    3.0,
                    0.0,
                ),
                ("unblended above the edge", 0.8, None, 1.0, 1.0, 0.0),
                (
                    "the ramp's value is the tactical height at the end",
                    -1.0,
                    Some(3.0),
                    1.0,
                    TACTICAL_HEIGHT,
                    0.0,
                ),
                (
                    "the ramp's value is blended in the band",
                    -0.25,
                    Some(3.0),
                    1.0,
                    (3.0 + TACTICAL_HEIGHT) / 2.0,
                    1e-6,
                ),
            ] {
                let c = CameraController {
                    height,
                    height_ramp: HeightRamp {
                        current: ramp.unwrap_or(0.0),
                        active: ramp.is_some(),
                        ..HeightRamp::default()
                    },
                    ..CameraController::default()
                };
                let got = c.pivot_height(&rig_at(z));
                assert!((got - want).abs() <= tolerance, "{name}: {got}");
            }
        }

        /// A controller for `UpdateFocus`: a pan kept of (1, 2, 1), the party's height at 9.
        fn focusing(setting: f32) -> CameraController {
            CameraController {
                pan: Vec3::new(1.0, 2.0, 1.0),
                party_height: 9.0,
                ..zoomed(setting, false, false, false)
            }
        }

        /// `UpdateFocus` (0x00771250): while the focus's ease runs after its step the focus is the ease's value, at
        /// either end of the zoom, the offsets and the party's height left out; an ease that ends in this step gives the
        /// creature's place plus the offsets the same frame.
        #[test]
        fn update_focus_0x00771250_is_the_eases_place_while_it_runs() {
            /// Fixture: the creature's place.
            const LIVE: Vec3 = Vec3::new(4.0, 0.0, 2.0);
            let stage = Stage {
                target: Some(target_at(LIVE)),
                ..Stage::default()
            };
            for z in [1.0, -1.0] {
                let mut c = focusing(z);
                c.focus_ease.start(Vec3::ZERO, LIVE, 1.0);
                c.update_focus(&mut rig_at(z), &stage.frame(), 0.5);
                assert!(
                    c.focus.distance(Vec3::new(2.0, 0.0, 1.0)) < 1e-5,
                    "zoom {z}: {:?}",
                    c.focus
                );
                assert_eq!(c.focus, c.focus_ease.current, "zoom {z}");
            }
            let mut c = focusing(1.0);
            c.focus_ease.start(Vec3::ZERO, LIVE, 1.0);
            c.focus_ease.update(0.9);
            c.update_focus(&mut rig_at(1.0), &stage.frame(), 0.2);
            assert!(!c.focus_ease.active);
            assert_eq!(c.focus, Vec3::new(5.0, 2.0, 3.0));
        }

        /// `UpdateFocus` (0x00771250) with no ease: the focus is the creature's place plus the kept offset and the
        /// drag's (`GetFocusOffset` 0x0076EBB0); from 0.5 of the rig's zoom up with its own height, under it with the
        /// height blended toward the party's by the view's blend, read from the rig's zoom and not from the setting. The
        /// creature's place is kept as its last (+0x80). The creature stands behind the camera with no party listed, so
        /// the tactical step finds no one in view and leaves the offsets as they are.
        #[test]
        fn update_focus_0x00771250_is_the_creature_plus_the_offsets_blended_to_the_partys_height() {
            /// Fixture: the creature's place, behind a rig as made, and a drag's offset.
            const LIVE: Vec3 = Vec3::new(4.0, -8.0, 2.0);
            const DRAG: Vec3 = Vec3::new(0.5, -0.25, 0.0);
            let stage = Stage {
                target: Some(target_at(LIVE)),
                ..Stage::default()
            };
            // name, the setting, the rig's zoom, whether the offsets are held, the focus.
            for (name, setting, z, offsets, want) in [
                (
                    "at the close view's edge",
                    -1.0,
                    CLOSE_VIEW_ZOOM,
                    true,
                    Vec3::new(5.5, -6.25, 3.0),
                ),
                (
                    "at the close end, the setting already out",
                    -1.0,
                    1.0,
                    true,
                    Vec3::new(5.5, -6.25, 3.0),
                ),
                ("at the tactical end", -1.0, -1.0, true, Vec3::new(5.5, -6.25, 9.0)),
                ("halfway down the band", -1.0, -0.25, true, Vec3::new(5.5, -6.25, 6.0)),
                (
                    "the zoom still out, the setting close",
                    1.0,
                    -1.0,
                    false,
                    Vec3::new(4.0, -8.0, 9.0),
                ),
            ] {
                let mut c = focusing(setting);
                if offsets {
                    c.drag = DRAG;
                } else {
                    c.pan = Vec3::ZERO;
                }
                c.update_focus(&mut rig_at(z), &stage.frame(), STEP);
                assert_eq!(c.focus, want, "{name}");
                assert_eq!(c.target_was, LIVE, "{name}");
            }
        }

        /// A rig placed as the tactical view places it about a focus at the origin: 20 m from the pivot 1.8 m up, the
        /// yaw 0 and the pitch 45 degrees, looking at the pivot, 42.5 degrees.
        fn tactical_rig() -> CameraRig {
            let pivot = Vec3::new(0.0, 0.0, TACTICAL_HEIGHT);
            let eye = pivot + from_spherical(FAR_RADIUS, 0.0, degrees_to_radians(TACTICAL_PITCH));
            let mut rig = CameraRig::default();
            rig.place = [eye.x, eye.y, eye.z, 0.0];
            rig.orientation = crate::camera::camera_rig::looking_along(pivot - eye);
            rig.fov = FOV_TACTICAL;
            rig
        }

        /// A stage before the tactical client whose creature stands at `creature`.
        fn tactical_stage(creature: Vec3) -> Stage {
            Stage {
                client: TACTICAL_CLIENT,
                target: Some(target_at(creature)),
                ..Stage::default()
            }
        }

        /// The first y along x 0 on the ground that the rig does not show, found in 1 cm steps.
        fn screen_edge(rig: &CameraRig, stage: &Stage) -> f32 {
            /// Fixture: the search's step, metres.
            const EDGE_STEP: f32 = 0.01;
            let mut edge = 0.0;
            while on_screen(rig, &stage.frame(), Vec3::new(0.0, edge, 0.0), NO_MARGIN) {
                edge += EDGE_STEP;
                assert!(edge < 100.0, "no edge found");
            }
            edge
        }

        /// `PartyInView` (0x00770230) with no place offered: the creature on the screen is enough; with the creature off
        /// it any one listed member on the screen answers true, in either order; no one on it answers false; and no
        /// one is displaced, whatever its personal space.
        #[test]
        fn party_in_view_0x00770230_the_creature_or_any_member_on_the_screen() {
            let (c, rig) = (CameraController::default(), tactical_rig());
            let seen = |creature: Vec3, members: Vec<Member>| {
                let mut stage = tactical_stage(creature);
                stage.party.members = members;
                c.party_in_view(&rig, &stage.frame(), &target_at(creature), None)
            };
            let on = member_at(Vec3::ZERO, false);
            let off = member_at(Vec3::new(500.0, 500.0, 0.0), true);
            let other_off = member_at(Vec3::new(-500.0, 0.0, 0.0), true);
            assert!(seen(Vec3::ZERO, Vec::new()), "the creature alone");
            assert!(seen(FAR_OFF, vec![off, on]), "a member, listed last");
            assert!(seen(FAR_OFF, vec![on, off]), "a member, listed first");
            assert!(!seen(FAR_OFF, Vec::new()), "no member");
            assert!(!seen(FAR_OFF, vec![off, other_off]), "every member off");
            let edge = screen_edge(&rig, &tactical_stage(FAR_OFF));
            let wide = Member {
                place: Vec3::new(0.0, edge + 0.1, 0.0),
                selected: true,
                space: 10.0,
            };
            assert!(!seen(FAR_OFF, vec![wide]), "no offer displaces no one");
        }

        /// `PartyInView` (0x00770230) with a place offered for the focus: each is tested displaced by the flat way from
        /// the offered place to the focus, lengthened by its own personal space and 0.5 m, whatever the way's length;
        /// a way of no length displaces nothing.
        #[test]
        fn party_in_view_0x00770230_a_trial_pushes_each_its_space_and_the_margin() {
            let (c, rig) = (CameraController::default(), tactical_rig());
            let stage = tactical_stage(FAR_OFF);
            let edge = screen_edge(&rig, &stage);
            let reach = SPACE + MEMBER_MARGIN;
            // A member `past` metres beyond the edge as the camera moved `way` metres to the offered place would show
            // it, its personal space `space`.
            let seen = |way: f32, past: f32, space: f32| {
                let offered = Vec3::new(0.0, way, 0.0);
                let mut stage = tactical_stage(FAR_OFF);
                stage.party.members = vec![Member {
                    place: offered + Vec3::new(0.0, edge + past, 0.0),
                    selected: true,
                    space,
                }];
                c.party_in_view(&rig, &stage.frame(), &target_at(FAR_OFF), Some(offered))
            };
            for way in [10.0, 1.0, 100.0] {
                assert!(seen(way, reach - 0.05, SPACE), "way {way}: inside its reach");
                assert!(!seen(way, reach + 0.05, SPACE), "way {way}: past its reach");
            }
            assert!(seen(10.0, reach + 0.05, SPACE + 0.1), "a wider space reaches further");
            // A way of no length (the offered place is the focus): nothing is pushed.
            assert!(!seen(0.0, 0.1, 10.0));
            assert!(seen(0.0, -edge, SPACE), "a member at the focus is seen");
        }

        /// `PartyInView` (0x00770230) pushes each member by its own personal space (its slot +0x9C), not the controlled
        /// creature's: with the camera offered a metre off, a narrow member at the offered place is seen and one wide
        /// enough is pushed off the screen.
        #[test]
        fn camera_controller_explore_party_in_view_0x00770230_pushes_each_by_its_own_personal_space() {
            /// Fixture: a personal space wide enough to push a member off any screen, metres.
            const WIDE: f32 = 1000.0;
            let (c, rig) = (CameraController::default(), tactical_rig());
            let offered = Vec3::new(0.0, -1.0, 0.0);
            let seen = |space: f32| {
                let mut stage = tactical_stage(FAR_OFF);
                stage.party.members = vec![Member {
                    place: offered,
                    selected: false,
                    space,
                }];
                c.party_in_view(&rig, &stage.frame(), &target_at(FAR_OFF), Some(offered))
            };
            assert!(seen(SPACE));
            assert!(!seen(WIDE));
        }

        /// Whether `KeepInView` holds the view still for a creature at the middle of a flat screen of `client` that
        /// moved a metre along x, with only those hostile targets and no member: as the creature is on the screen, it
        /// holds exactly when `IsHostileTargetInCentre` answers true, and the kept offset then takes the move.
        fn view_holds(client: [f32; 2], hostile: Vec<Vec3>) -> bool {
            /// Fixture: the creature's move since last frame, and how far off the focus stands, so the kept offset is
            /// not cut to the way.
            const MOVED: Vec3 = Vec3::new(1.0, 0.0, 0.0);
            const FOCUS_OFF: Vec3 = Vec3::new(5.0, 0.0, 0.0);
            let creature = flat_point(client, client[0] / 2.0, client[1] / 2.0);
            let mut stage = Stage {
                client,
                target: Some(target_at(creature)),
                ..Stage::default()
            };
            stage.party.hostile_targets = hostile;
            let mut c = CameraController {
                target_was: creature + MOVED,
                focus: creature + FOCUS_OFF,
                ..CameraController::default()
            };
            c.keep_in_view(&CameraRig::default(), &stage.frame(), &target_at(creature));
            c.pan == MOVED
        }

        /// `IsHostileTargetInCentre` (0x00770A10) inside `KeepInView` (0x00770BB0): a hostile target counts only inside
        /// 33% of the client's width and height from each edge, the margins truncated to whole pixels (264 and 132 of
        /// 801 by 401); one target in the centre is enough, wherever it stands in the list.
        #[test]
        fn is_hostile_target_in_centre_0x00770a10_counts_a_target_inside_whole_pixel_margins() {
            /// Fixture: a client whose 33% is not whole pixels.
            const ODD_CLIENT: [f32; 2] = [801.0, 401.0];
            assert!(view_holds(FLAT_CLIENT, vec![flat_point(FLAT_CLIENT, 400.0, 200.0)]));
            let (rig, stage) = (
                CameraRig::default(),
                Stage {
                    client: FLAT_CLIENT,
                    ..Stage::default()
                },
            );
            for (px, py) in [(100.5, 200.5), (700.5, 200.5), (400.5, 50.5), (400.5, 350.5)] {
                let p = flat_point(FLAT_CLIENT, px, py);
                assert!(
                    on_screen(&rig, &stage.frame(), p, NO_MARGIN),
                    "({px}, {py}) on the screen"
                );
                assert!(!view_holds(FLAT_CLIENT, vec![p]), "({px}, {py}) in the outer band");
            }
            assert_eq!(
                [
                    (ODD_CLIENT[0] * HOSTILE_MARGIN).trunc(),
                    (ODD_CLIENT[1] * HOSTILE_MARGIN).trunc()
                ],
                [264.0, 132.0]
            );
            for (name, px, py, want) in [
                ("x 264", 264.25, 200.5, true),
                ("x 263", 263.75, 200.5, false),
                ("y 132", 400.5, 132.25, true),
                ("y 131", 400.5, 131.75, false),
            ] {
                assert_eq!(
                    view_holds(ODD_CLIENT, vec![flat_point(ODD_CLIENT, px, py)]),
                    want,
                    "{name}"
                );
            }
            let (behind, centre) = (Vec3::new(0.0, -5.0, 0.0), flat_point(FLAT_CLIENT, 400.0, 200.0));
            assert!(view_holds(FLAT_CLIENT, vec![behind, centre]));
            assert!(view_holds(FLAT_CLIENT, vec![centre, behind]));
            assert!(!view_holds(FLAT_CLIENT, vec![behind]));
        }

        /// `GameModeExplore::UpdateCamera` (0x0070B6C0, [`crate::camera::update`]): `UpdateFieldOfView` (0x0076F120) runs
        /// in the controller's update, before the rig eases the zoom, so the frame's field of view is of the zoom as the
        /// frame found it.
        #[test]
        fn update_field_of_view_0x0076f120_reads_the_zoom_before_the_frames_ease() {
            let mut c = CameraController::default();
            let mut rig = rig_at(0.0);
            rig.start_orbit(NO_OBJECT, Vec3::ZERO, CLOSE_RADIUS, FAR_RADIUS, 1.0, Some(Vec3::ZERO));
            rig.start_look_at(NO_OBJECT, [0.0; 4], Some([0.0; 4]));
            let fov_of = |z: f32| {
                let t = get_view_blend(z);
                (1.0 - t) * FOV_CLOSE + t * FOV_TACTICAL
            };
            let found = c.zoom(&rig);
            assert_eq!(found, 0.0);
            crate::camera::update(&mut c, &mut rig, &Stage::default().frame(), 0.1);
            assert!(c.zoom(&rig) > found, "the zoom eased, {}", c.zoom(&rig));
            assert_eq!(rig.fov, fov_of(found));
            assert_ne!(rig.fov, fov_of(c.zoom(&rig)));
        }

        /// `GameModeExplore::UpdateCamera` (0x0070B6C0, [`crate::camera::update`]): the rig's update orbits the pivot the
        /// controller's update made this frame: two creatures apart give cameras apart by the same way, each within the
        /// close radius of its focus on the ground.
        #[test]
        fn update_camera_0x0070b6c0_the_rig_orbits_this_frames_pivot() {
            /// Fixture: the second creature's place, and a frame at 60 a second.
            const OTHER: Vec3 = Vec3::new(10.0, -6.0, 0.0);
            const FRAME: f32 = 1.0 / 60.0;
            let placed = |creature: Vec3| {
                let (mut c, mut rig) = (CameraController::default(), CameraRig::default());
                let stage = Stage {
                    target: Some(target_at(creature)),
                    ..Stage::default()
                };
                crate::camera::update(&mut c, &mut rig, &stage.frame(), FRAME);
                (Vec3::new(rig.place[0], rig.place[1], rig.place[2]), c.focus())
            };
            let (eye_a, focus_a) = placed(Vec3::ZERO);
            let (eye_b, focus_b) = placed(OTHER);
            assert_eq!((focus_a, focus_b), (Vec3::ZERO, OTHER));
            let moved = eye_b - eye_a;
            assert!(
                (moved.x - OTHER.x).abs() < 1e-4 && (moved.y - OTHER.y).abs() < 1e-4,
                "{moved:?}"
            );
            let off = eye_a - focus_a;
            assert!((off.x * off.x + off.y * off.y).sqrt() <= CLOSE_RADIUS + 1e-4);
        }
    }
}
