//! `CameraController`, the player's intent for the explore and combat camera: the exe's `CameraControllerBase` (abstract,
//! vtable 0x00B2456C, constructor 0x007EE9B0) and `CameraControllerExplore` (0x1D0 bytes, vtable 0x00B1D954, constructor
//! 0x0076F890), the only class derived from it, as one type. It holds the zoom setting and a script's target for it, the
//! view (close or tactical) and the pitches it hands the rig, the focus and the pan, the eases of a change of creature, and
//! it is updated only in the explore and combat modes (`GameModeExplore::UpdateCamera` 0x0070B6C0): in every other mode it
//! stands still.
//!
//! Held elsewhere:
//! - the look latch (+0x10, +0x14, +0x18: [`super::look_latch::LookLatch`]) is stepped by the input's side, which decides
//!   a click from it in the same pass, and comes in as [`Input::latched`];
//! - the followed creature's id (+8, resolved by `FindCreature` 0x007EE810) is the host's, which calls [`CameraController::target_changed`] when it changes and
//!   hands the creature's facts each frame ([`Target`]); the list of objects asked for a different height (+0x30) is
//!   the world's, read by the host for [`Target::height`];
//! - the roof fade's switch (+0x9C, +0xA0, `UpdateRoofFade` 0x0076F5A0) is the roof fade's own test of the rig's place
//!   against the focus, told of a reset by [`Told::reset`];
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

/// What a controller's update tells the host: the tutorial's zoom-in event is to be sent (`TutorialControl::SendEvent(0x429,
/// 0)`, from `OnZoomChanged` 0x007EE680), and the view was reset behind the creature, at which the roof fade is set at
/// once (`UpdateRoofFade(true)`, from `ResetBehind` 0x00770FF0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Told {
    pub zoom_in: bool,
    pub reset: bool,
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
        let told = self.base_update(rig, frame, dt);
        self.update_focus(rig, frame, dt);
        self.apply_orbit(rig);
        self.update_collision_mode(rig);
        if self.tactical_blocked && self.is_tactical_view_clear(rig, frame, true) {
            // `ReleaseBlockedTactical` (0x0076FBC0).
            self.tactical_blocked = false;
            self.setting = -1.0;
        }
        told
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
            self.reset_behind(rig, frame);
            told.reset = true;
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
    fn update_focus(&mut self, rig: &mut CameraRig, frame: &Frame, dt: f32) {
        let Some(target) = &frame.target else {
            return;
        };
        self.tactical_step(rig, frame, target, dt);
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

    /// `TacticalStep` (0x00771060): the party's height; nothing more while the focus's ease runs. With the setting at -1:
    /// whether the party is in view, the pull to the party, and when in view the pan's input, then the player's pan
    /// (the look button up, and the pan button down or a pan key or edge active) or the keeping in view. With the
    /// setting off -1, any focus offset left starts the ease back to the creature.
    fn tactical_step(&mut self, rig: &mut CameraRig, frame: &Frame, target: &Target, dt: f32) {
        self.ease_tactical_height(dt, frame);
        if self.focus_ease.active {
            return;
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
