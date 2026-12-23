//! `CameraController`, the player's intent for the explore and combat camera: the exe's `CameraControllerBase`
//! (abstract, vtable 0x00B2456C, constructor 0x007EE9B0) and `CameraControllerExplore` (0x1D0 bytes, vtable 0x00B1D954,
//! constructor 0x0076F890), the only class derived from it, as one type. It holds the zoom setting and a script's
//! target for it, the view (close or tactical) and the pitches it hands the rig, the focus and the pan, the eases of a
//! change of creature, and it is updated only in the explore and combat modes (`GameModeExplore::UpdateCamera`
//! 0x0070B6C0): in every other mode it stands still.
//!
//! Held elsewhere:
//! - the look latch (+0x10, +0x14, +0x18: [`super::look_latch::LookLatch`]) is stepped by the input's side, which
//!   decides a click from it in the same pass, and comes in as [`Input::latched`]; the tactical step's second read of
//!   it (`TacticalStep` 0x00771060) is the host's, told by [`Told::read_again`];
//! - the followed creature's id (+8, resolved by `FindCreature` 0x007EE810) is the host's, which calls
//!   [`CameraController::target_changed`] when it changes and hands the creature's facts each frame ([`Target`]); the
//!   list of objects asked for a different height (+0x30) is the world's, read by the host for [`Target::height`];
//! - the roof fade's switch and height (+0x9C, +0xA0, `UpdateRoofFade` 0x0076F5A0) are the host's roof fade's, which
//!   compares the rises the update tells ([`Told::reset`], [`Told::rise`]) with the area's cutoff height;
//! - the chunk viewer (+0xB0) and the usage counters (+0x1B0 on, `UpdateUsageStats` 0x0076F750): an area is loaded
//!   whole, and no telemetry is sent.
//!
//! Left out of `ReadInput` (0x007EDC60), as the default bindings and options cannot reach them: the analog look and
//! zoom (inputs 7 and 8), the look delay by time (`DelayCameraLookTime` is 0), and the mouse's y as zoom in the
//! tactical view (input 13, which only counts with input 15 up, and 15 is bound to the look button itself).

mod ease;
mod input;
mod tactical;
#[cfg(test)]
mod tests;
mod view_and_zoom;

use ease::{HeightRamp, OrbitResetEase, VectorEase, YawEase};
#[cfg(test)]
use input::Read;

use super::camera_rig::{CameraRig, CollisionMode, NO_OBJECT};
use super::*;
#[cfg(test)]
use paragon_math::math::angle::DEGREES_PER_RADIAN;
use paragon_math::math::angle::degrees_to_radians;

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

#[derive(Clone, Debug, PartialEq, bevy_reflect::Reflect)]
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
    #[reflect(ignore)]
    focus_ease: VectorEase,
    /// Horizontal pan slide (`self.pan -> ZERO`) used by [`Self::focus_on`] in tactical view so
    /// `update_focus` keeps `focus.z` on `party_height` and manual player panning yields smoothly
    /// without converting offsets.
    #[reflect(ignore)]
    pan_ease: VectorEase,
    #[reflect(ignore)]
    height_ramp: HeightRamp,
    #[reflect(ignore)]
    yaw_ease: YawEase,
    #[reflect(ignore)]
    orbit_reset: OrbitResetEase,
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
            pan_ease: VectorEase::default(),
            height_ramp: HeightRamp::default(),
            yaw_ease: YawEase::default(),
            orbit_reset: OrbitResetEase::default(),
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

    /// `GetFocus` (0x0076EC30, slot 12): the focus, which the pathfinder's far-goal test, the off-screen indicators and
    /// the map read.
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

    /// `ScriptCommand::SETCAMERAZOOM` (0x00666790)'s store: the target a script's `SetZoomLevel` leaves, on the
    /// setting's scale.
    pub fn set_script_zoom(&mut self, target: f32) {
        self.script_zoom = Some(target);
    }

    /// The reset byte set (`GameModeController::RequestCameraReset` 0x006949C0 and the load-time sites): the next
    /// update resets the view behind the creature.
    pub fn request_reset(&mut self) {
        self.reset_pending = true;
    }

    /// `GetNormalizedZoom` (0x007EE7D0, over `NormalizeZoom` 0x007EE770 and `GetZoomRange` 0x007EE750, the range being
    /// -1 to 1): the setting on the rig's 0 to 1.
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
        self.pan_ease.active = false;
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

    /// `SetTarget` (0x007EE840) past its test of the id, which is the host's: `OnTargetChanged` (0x007709B0, slot 0)
    /// for the creature now followed, `old` the place of the one before if there was one. In the tactical view the pan
    /// becomes the focus less the new creature's place, flat, so the picture stays; in the close view the focus eases
    /// from the old creature ([`Self::begin_focus_ease`]).
    pub fn target_changed(&mut self, new: &Target, old: Option<Vec3>) {
        self.pan_ease.active = false;
        self.orbit_reset.active = false;
        if self.tactical {
            let off = self.focus - new.place;
            self.pan = Vec3::new(off.x, off.y, 0.0);
        } else if let Some(old) = old {
            self.begin_focus_ease(new, old);
        }
        self.target_was = new.place;
    }

    /// Starts the close-view 3D focus ease and paired pivot-height ramp from `from` to `new`.
    fn start_focus_ease(&mut self, from: Vec3, new: &Target, seconds: f32) {
        let height = if self.focus_ease.active || self.height_ramp.active {
            self.height_ramp.current
        } else {
            self.height
        };
        self.focus_ease.start(from, new.place, seconds);
        self.height_ramp.begin(height, new.height, seconds);
    }

    /// Smoothly pans the camera focus onto `new` without rotating yaw or pitch (used when cycling party members
    /// via controller LB/RB in tactical view, where there is no portrait double-click).
    pub fn pan_to_target(&mut self, new: &Target) {
        self.orbit_reset.active = false;
        let from = if self.focus_ease.active {
            self.focus_ease.current
        } else {
            self.focus
        };
        let d = from.distance(new.place);
        let duration = (FOCUS_EASE_SECONDS * (1.0 - d / BACK_FAR)).max(FOCUS_EASE_MIN_SECONDS);
        self.focus_on(new, duration);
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
            self.start_focus_ease(from, new, seconds);
        } else if running {
            self.focus_ease.active = false;
            self.height_ramp.active = false;
        }
    }

    /// `SnapToTarget` (0x0076FCE0, slot 8), the centring messages': the focus at the creature at once, no pan. A
    /// running ease goes on, and the next update's focus is its value again.
    pub fn snap_to_target(&mut self, target: Vec3) {
        self.focus = target;
        self.clear_pan();
    }

    /// Smoothly glides the camera orbit (yaw and pitch) behind `target.forward` using shortest-arc sine easing,
    /// without cutting or disabling wall collision. Any player camera input cancels the transition immediately.
    pub fn smooth_reset_behind(&mut self, rig: &mut CameraRig, target: &Target) {
        self.yaw_ease.stop();
        let target_yaw = turn_behind(target.forward);
        let n = self.normalized_zoom();
        let target_pitch = degrees_to_radians((1.0 - n) * TACTICAL_PITCH + n * self.close_pitch_degrees);
        let duration = self
            .orbit_reset
            .start(rig.yaw(), target_yaw, rig.orbit_pitch(), target_pitch);
        rig.trail.clear();
        rig.clear_orbit_velocity();
        if self.pan.length_squared() > PAN_MIN_SQ || self.drag.length_squared() > PAN_MIN_SQ {
            self.focus_on(target, duration.max(0.2));
        }
    }

    /// Smoothly pans and locks the camera onto `new` (both in close and tactical views).
    /// - In tactical view: slides horizontally by easing `self.pan` toward zero (matching `DAOLib`'s
    ///   `PanTo`), maintaining `party_height` and yaw with zero Z dip or snap.
    /// - In close view: eases focus and pivot height in 3D via [`Self::start_focus_ease`].
    pub fn focus_on(&mut self, new: &Target, duration_secs: f32) {
        let duration = duration_secs.max(0.05);
        if self.tactical {
            let off = self.focus - new.place;
            let flat = Vec3::new(off.x, off.y, 0.0);
            self.focus_ease.active = false;
            self.height_ramp.active = false;
            self.drag = Vec3::ZERO;
            if flat.length() > 0.05 {
                self.pan = flat;
                self.pan_ease.start(flat, Vec3::ZERO, duration);
            } else {
                self.clear_pan();
            }
        } else {
            let from = if self.focus_ease.active {
                self.focus_ease.current
            } else {
                self.focus
            };
            self.clear_pan();
            if from.distance(new.place) > 0.05 {
                self.start_focus_ease(from, new, duration);
            } else {
                self.focus_ease.active = false;
                self.height_ramp.active = false;
            }
        }
        self.target_was = new.place;
    }

    /// Smoothly swings the orbit yaw the shortest way round to `target_yaw` (radians, from `+X` toward `+Y`)
    /// over `duration_secs` using cubic smoothstep. Does nothing in tactical view, and yields immediately
    /// when the player rotates or pans the camera.
    pub fn ease_yaw(&mut self, rig: &mut CameraRig, target_yaw: f32, duration_secs: f32) {
        self.orbit_reset.active = false;
        if self.tactical || !target_yaw.is_finite() {
            self.yaw_ease.stop();
            return;
        }
        rig.trail.clear();
        if let Some(immediate) = self.yaw_ease.start(rig.yaw(), target_yaw, duration_secs) {
            rig.set_yaw(immediate);
        }
    }

    /// `CameraControllerExplore::Update` (0x007714B0), in the exe's order: the view's switch with the pitch and the
    /// field of view; the base update (the pending reset, the height, the input, the zoom); the focus; the orbit and
    /// look-at records; the rig's collision mode; the release of a blocked tactical view. The zoom step, the close
    /// radius and the far radius the exe writes first are [`ZOOM_STEP`] times the option, [`CLOSE_RADIUS`] and
    /// [`FAR_RADIUS`] where used.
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

    /// Part of `IsCameraAboveRoofCutoff` (0x0076F6E0): the rise it compares ([`crate::is_camera_above_roof_cutoff`]),
    /// the rig's final place (+0x70) less the focus, its z alone, as the roof fade samples it.
    fn roof_rise(&self, rig: &CameraRig) -> f32 {
        rig.place[2] - self.focus.z
    }

    /// The rig's tactical sphere test hit this frame (`CameraRig::FlagControllerBlocked` 0x006C2930).
    pub fn flag_blocked(&mut self) {
        self.blocked = true;
    }

    /// `GetPivotOffset` (0x0076F640, slot 13, over the base's 0x007EDC40): the pivot's height over the focus: the
    /// ramp's value while it runs, else the eased height; under 0.5 of the zoom blended toward 1.8 m by the view's
    /// blend.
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

    /// `ApplyOrbit` (0x0076EFA0): unless the rig has both an orbit and a look-at (a switch of mode removes them), they
    /// are started about the focus; then every frame both are refreshed with the pivot's offset, the radii, the close
    /// pitch and the focus, and the rig's release runs only while no focus ease does.
    fn apply_orbit(&self, rig: &mut CameraRig) {
        let offset = Vec3::new(0.0, 0.0, self.pivot_height(rig));
        if !rig.refresh_orbit_and_look_at(offset, CLOSE_RADIUS, FAR_RADIUS, self.close_pitch, self.focus) {
            let offset4 = [offset.x, offset.y, offset.z, 0.0];
            let focus4 = [self.focus.x, self.focus.y, self.focus.z, 0.0];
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
mod mod_focus_tests {
    use super::ease::shortest_angle_delta;
    use super::*;
    use crate::{Around, Input, Options, Party};

    fn test_frame<'a>(
        party: &'a Party,
        ground: &'a dyn Fn([i32; 2], f32) -> Option<paragon_math::math::Vec2>,
        input: Input,
    ) -> Frame<'a> {
        Frame {
            input,
            options: Options {
                sensitivity: 1.0,
                zoom_sensitivity: 1.0,
                invert_x: false,
                invert_y: false,
                edge_panning: false,
            },
            target: Some(Target {
                place: Vec3::ZERO,
                forward: Vec3::new(0.0, 1.0, 0.0),
                height: 1.7,
                space: 0.5,
            }),
            party,
            near: 0.1,
            client: [1920.0, 1080.0],
            around: Around {
                scene: None,
                find: &|_| None,
            },
            ground_under: ground,
        }
    }

    #[test]
    fn ease_yaw_takes_shortest_arc_and_settles_at_target() {
        let mut controller = CameraController::default();
        let mut rig = CameraRig::default();
        let start = 350.0_f32.to_radians();
        let target = 10.0_f32.to_radians();
        rig.set_yaw(start);
        controller.ease_yaw(&mut rig, target, 0.6);

        let party = Party::default();
        let ground = |_: [i32; 2], _: f32| None;
        let frame = test_frame(&party, &ground, Input::default());

        // Halfway through 0.6s smoothstep (t=0.5 -> s=0.5): yaw should advance +10 deg to 360 deg (0 deg).
        controller.base_update(&mut rig, &frame, 0.3);
        let mid_delta = shortest_angle_delta(rig.yaw(), 0.0).abs();
        assert!(mid_delta < 1e-4, "expected midpoint at 0 rad, got {}", rig.yaw());

        // After completing 0.6s, yaw lands on target and ease deactivates.
        controller.base_update(&mut rig, &frame, 0.3);
        let end_delta = shortest_angle_delta(rig.yaw(), target).abs();
        assert!(end_delta < 1e-4, "expected target {target}, got {}", rig.yaw());
        assert!(!controller.yaw_ease.active);
    }

    #[test]
    fn ease_yaw_cancels_immediately_on_player_turn_and_ignores_tactical() {
        let mut controller = CameraController::default();
        let mut rig = CameraRig::default();
        rig.set_yaw(0.0);
        controller.ease_yaw(&mut rig, 1.5, 0.6);

        let party = Party::default();
        let ground = |_: [i32; 2], _: f32| None;
        let turning = test_frame(
            &party,
            &ground,
            Input {
                turn_left: true,
                ..Input::default()
            },
        );
        controller.base_update(&mut rig, &turning, 0.1);
        assert!(!controller.yaw_ease.active, "player turn input must cancel yaw ease");

        // In tactical view, ease_yaw does not rotate the camera.
        controller.tactical = true;
        rig.set_yaw(0.2);
        controller.ease_yaw(&mut rig, 2.0, 0.6);
        assert!(!controller.yaw_ease.active);
        assert!((rig.yaw() - 0.2).abs() < 1e-6);
    }

    #[test]
    fn tactical_focus_on_maintains_party_height_without_dip_or_snap() {
        let mut controller = CameraController {
            setting: -1.0,
            tactical: true,
            party_height: 12.0,
            focus: Vec3::new(0.0, 0.0, 12.0),
            ..CameraController::default()
        };
        let mut rig = CameraRig::default();
        rig.set_zoom(0.0); // setting -1.0 -> full tactical view

        // Target is far lower than party_height (e.g. a wolf down a slope at z = 4.0).
        let target = Target {
            place: Vec3::new(10.0, 0.0, 4.0),
            forward: Vec3::new(0.0, 1.0, 0.0),
            height: 1.7,
            space: 0.5,
        };
        controller.focus_on(&target, 0.6);
        assert!(controller.pan_ease.active);
        assert!(!controller.focus_ease.active);

        let party = Party {
            members: vec![crate::Member {
                place: Vec3::new(0.0, 0.0, 12.0),
                selected: true,
                space: 0.5,
            }],
            hostile_targets: Vec::new(),
        };
        let ground = |_: [i32; 2], _: f32| None;
        let mut frame = test_frame(&party, &ground, Input::default());
        frame.target = Some(target);

        // Step across the entire pan and slightly past its end: z must stay at 12.0 on every frame.
        for step in 0..8 {
            controller.update_focus(&mut rig, &frame, 0.1);
            assert!(
                (controller.focus.z - 12.0).abs() < 1e-4,
                "step {step}: focus.z dipped or jumped to {}",
                controller.focus.z
            );
        }
        assert!(!controller.pan_ease.active);
        assert!(controller.pan.length() < 1e-4);
        assert!((controller.focus.x - 10.0).abs() < 1e-4);
        assert!((controller.focus.z - 12.0).abs() < 1e-4);

        // Starting another tactical slide and pressing a pan key midway stops pan_ease cleanly
        // without snapping focus back to either endpoint.
        let second = Target {
            place: Vec3::new(0.0, 0.0, 12.0),
            ..target
        };
        controller.focus_on(&second, 0.6);
        assert!(controller.pan_ease.active);
        frame.target = Some(second);
        controller.update_focus(&mut rig, &frame, 0.3);
        let mid_x = controller.focus.x;
        assert!(mid_x > 1.0 && mid_x < 9.0, "expected mid-slide x, got {mid_x}");

        frame.input.pan_right = true;
        controller.update_focus(&mut rig, &frame, 0.016);
        assert!(!controller.pan_ease.active, "manual pan must cancel tactical pan_ease");
        assert!(
            (controller.focus.x - mid_x).abs() < 1.0,
            "cancelling mid-slide must not jump (was {mid_x}, now {})",
            controller.focus.x
        );
    }
}
