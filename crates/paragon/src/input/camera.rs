//! The game's explore camera (issue #26), as lib-agent-2 read the engine's (the controller and its
//! scene camera; DAOLib src/dao/Camera.h and lib-agent-2's note of 2026-10-18, constants checked in
//! the exe). It orbits a pivot over the creature it follows (the party's leader): the creature's
//! place plus the tactical view's pan, raised by the creature's height (apr_base Height, eased),
//! which blends to 1.8 m toward the tactical view; the yaw the way from the pivot to the camera,
//! from +x toward +y, the pitch from straight above.
//!
//! The zoom: the controller's setting z from -1 (tactical) to 1 (close), its scene zoom s = (z + 1) / 2
//! eased toward it, the orbit's radius s x 3 + (1 - s) x 20 m. The close view is s from 0.75 up;
//! zooming out past it goes all the way to the tactical view (s = 0), zooming in from there back to
//! s = 0.75. Between, t = 1 - s / 0.75: the pitch goes from the close one kept to 45 degrees, the
//! pivot's height to 1.8 m, the field of view from 60 to 42.5 degrees. Tactical is 45 degrees fixed;
//! close in the pitch is the player's, from 30 to 150 degrees, and coming back in blends from 45 to 85.
//!
//! The controls, the game's defaults: the wheel a tenth of z a notch; the right mouse held orbits
//! (and tilts close in), each through the engine's lag, 0.006 radians a mickey; A and D turn the
//! camera, ramping to 3 radians a second; W and S move the leader forward and back, Q and E strafe,
//! relative to the camera (in the tactical view too); the arrows pan the tactical view at 20 m/s. The keys are the
//! player's bindings, read as numbered inputs through the gate (input.rs).
//!
//! The mouse's orbit (#335), as `CameraControllerBase::ReadInput` (0x007EDC60) reads it and the base update
//! (0x007EEB70) hands it on: once the right button's drag has latched (controls.rs), the frame's whole mickeys of x and
//! y (inputs 11 and 12) become rates, mickeys x MouseSensitivity x 0.04 (0x00B24560) x 0.05 (0x00AF70B0) / dt, each
//! clamped to 20 radians a second (0x007EE0D6-0x007EE1A9); InvertXAxis and InvertYAxis turn them over (0x007EE482,
//! 0x007EE4A4); Home adds 0.4 to the tilt's and End takes it away (0x007EE4C3, 0x00AE7128). The base update writes both
//! negated into the scene camera's +0x44 and +0x48 (the tilt's zeroed in the tactical view), and the orbit
//! (SceneCamera::Update 0x006C2C20) turns them through its lag into the yaw from +x toward +y and the angle from
//! straight above (its place by 0x004D4990: r (sin p cos y, sin p sin y, cos p)). So a mickey turns the camera by
//! 0.006 radians in all at any frame rate (the rate is the frame's mickeys over the frame's time, and the lag spends
//! it over that time and after): the mouse moved right turns the view right, moved down (DirectInput's +y, as raw
//! input's) lowers that angle, the camera rising over the pivot and looking down more. While the drag lasts the
//! window's cursor is hidden and clipped to the pixel it is on (Eclipse::PlatformWin32 slot 13, 0x00414630, called at
//! 0x007EDFFB: GetClipCursor, ClipCursor to a 1 x 1 rect, ShowCursor(FALSE)), and shown again where it was held on
//! the release (slot 14, 0x00414700, called at 0x007EE023: the clip given back, ShowCursor(TRUE)).
//! The camera runs on the frame's real time, the game's pause not stopping it: vanilla orbits while paused (Eluvian,
//! 2026-10-30; inferred that the manager's clock is the frame's, not read).
//!
//! Each area entered resets it behind the leader, the pitch lerp(45, 85, s), the pan none, the zoom
//! kept. F gives the free camera back (the level viewer's), as does the remote control placing it.
//!
//! The pull-in (#151; DAOLib dev/CAMERA.md, "Collision", and SceneCameraManager::Update 0x006C4C60
//! read again for this): after the orbit, the camera is the orbit's place moved toward the pivot by
//! the pull, kept from frame to frame. In the close view (the manager's mode 1) a 0.25 m capsule 0.1 m
//! tall in z is swept from the pivot to the orbit's place under mask 0x1024 (0x006C3710 over 0x006490B0
//! and SweepCapsule 0x0082F600, DAOLib dev/COLLISION.md section 6), the hit nearest the sweep's start
//! taken, as its contact plus its normal times 0.25. The start is the pivot: 0x006C3710's p0 is
//! 0x006C2950 of the orbit behaviour, the followed creature's place plus the behaviour's offset, and
//! its p1 the manager's +0x80, which the orbit (SceneCamera::Update 0x006C2C20) writes as that point
//! plus the orbit's offset and from which 0x006C3010 turns the camera to look at it. Where it
//! touches, 0x006C32C0 takes want = min(|touch - place|, max(|pivot - place| - 0.25, 0)): unless the
//! camera would move back against its look from where it was (then nothing changes), a want nearer
//! the pivot than the pull is eased toward at 15 m/s while the ray from the eased place to the pivot
//! is clear (0x00648DA0), and taken at once otherwise, as is a want further out; the release's speed
//! is zeroed. Every frame after the camera is placed the release (0x006C35A0) lets the pull out by
//! min(speed, 15) dt, held where the same capsule swept from the camera to the new place touches
//! (mode 1 only), the speed growing by 10 a second (300 in the band, mode 2). The tactical view
//! (mode 3) casts nothing. The manager's step is at most 0.15 s. Inferred: the first touch along the
//! sweep is the hit nearest its start, a capsule that overlaps at the pivot touches there (PhysX
//! 2.8's sweep from an overlap was not read), the camera's look the way from the
//! orbit's place to the pivot (the orientation +0x90 tested), and the trees' capsules (0x1000) not in
//! Paragon's scene.
//!
//! The fades of what is within 0.25 m of the camera and of the roofs above it are camera_fade.rs's.
//!
//! The tactical view pans by the arrows, the screen's edge and the middle button's grab (`controls`); `place` keeps the
//! pan only while a party member stays on the screen and the camera clear of the level, and pulls it back to the party
//! (`tactical_step`: `PlayerPan` 0x007703F0, `KeepInView` 0x00770BB0, `PullToParty` 0x0076FDD0; #336).

use crate::input::{KeyMessage, NumberedInput};
use bevy::camera_controller::free_camera::FreeCameraState;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};

const CLOSE_RADIUS: f32 = 3.0;
const FAR_RADIUS: f32 = 20.0;
const CLOSE_FROM: f32 = 0.75;
const TACTICAL_PITCH: f32 = 45.0;
const RESET_PITCH: f32 = 85.0;
const PITCH_MIN: f32 = 30.0;
const PITCH_MAX: f32 = 150.0;
const TACTICAL_HEIGHT: f32 = 1.8;
/// How far under the party's highest member its height may be (0.25 x 20 m x cos 45: 0x00C0E00C, 0x00C0E014,
/// 0x00C0E034), and the time its ease closes the gap over (0x00C0E03C).
const PARTY_MARGIN: f32 = 0.25 * 20.0 * std::f32::consts::FRAC_1_SQRT_2;
const PARTY_EASE: f32 = 0.33;
const FOV_CLOSE: f32 = 60.0;
const FOV_TACTICAL: f32 = 42.5;
/// The wheel's step a notch over MouseZoomSensitivity (0x00C0E008), and the zoom keys' notches a second over it
/// (0x00B02CD0).
const ZOOM_STEP: f32 = 0.05;
const ZOOM_KEY_RATE: f32 = 5.0;
/// ScreenEdgePanningPixels (DebugOptions' default, 0x006F9140).
const EDGE_PIXELS: f32 = 1.0;
const PAN_SPEED: f32 = 20.0;
/// The orbit's lag: v += (60 rate - 20 v) h; a mickey's rate is dx x sensitivity x 0.04 x 0.05 / dt, at most 20.
const ORBIT_GAIN: f32 = 60.0;
const ORBIT_DAMP: f32 = 20.0;
const MICKEY: f32 = 0.04 * 0.05;
const ORBIT_RATE_MAX: f32 = 20.0;
/// Home and End: the tilt's rate (0x00AE7128).
const TILT_KEY_RATE: f32 = 0.4;
const SUBSTEP: f32 = 0.015;
/// The pull-in capsule's radius (0x3E800000; 0.1 m tall, ground.rs), its mask (level geometry,
/// placeables, trees), its speed in (0x00C038E4), the release's top speed (0x00C038E0) and its gain
/// a second (0x00C038D8; times 0x00C038DC in the band), and the manager's longest step (0x00C038F4).
const PULL_RADIUS: f32 = 0.25;
const PULL_MASK: u32 = 0x1024;
/// `0x00770230`'s margin past a member's radius toward the focus (0x00C0E024).
const MEMBER_MARGIN: f32 = 0.5;
/// `PullToParty`'s acceleration (0x00C0E038), m/s².
const PARTY_PULL: f32 = 30.0;
const PULL_IN: f32 = 15.0;
const RELEASE_MAX: f32 = 15.0;
const RELEASE_GAIN: f32 = 10.0;
const RELEASE_BAND: f32 = 30.0;
const MANAGER_STEP: f32 = 0.15;

/// The explore camera's state.
#[derive(Resource)]
pub struct GameCamera {
    pub on: bool,
    pub yaw: f32,
    /// The close view's pitch, radians from straight above.
    pub pitch: f32,
    /// The controller's zoom setting (-1 tactical to 1 close), and the scene's zoom eased toward it.
    pub zoom: f32,
    pub zoom_goal: f32,
    zoom_speed: f32,
    /// The tactical view's pan over the ground (the game's x and y).
    pub pan: Vec2,
    /// The pan as the tactical view's tests last kept it (`place`): what the frame's input moved it from.
    pan_kept: Vec2,
    /// `PullToParty`'s speed back toward the party (the controller's +0xEC), m/s.
    pull_party: f32,
    /// The pivot's height, eased to the creature's.
    height: f32,
    /// The party's height the tactical blend takes the focus to (the controller's +0xE8), eased; none until placed.
    party_z: Option<f32>,
    /// The orbit's yaw and pitch speeds, and the A/D turn's ramp.
    yaw_speed: f32,
    pitch_speed: f32,
    turn_ramp: f32,
    /// The window's cursor is hidden and held for the orbit (PlatformWin32's +0x5A).
    cursor_held: bool,
    /// The middle button's grab of the tactical view: the pixel it was pressed at and the pan then.
    grab: Option<(Vec2, Vec2)>,
    behind_of: Option<Entity>,
    /// #34: a switch of control (follow.rs): where the camera's creature was, taken by `place`.
    switched_from: Option<Vec3>,
    /// #34: the ease to the newly controlled creature: from where, how far through and how long.
    easing: Option<(Vec3, f32, f32)>,
    /// #151: the pull-in, metres from the orbit's place toward the pivot (+0x34), the release's
    /// speed (+0x38), and where the camera was last placed (+0x70).
    pull: f32,
    release: f32,
    placed: Option<Vec3>,
    /// The orbit's focus this frame, the followed creature's place and the pan (inferred: the controller's +0x70;
    /// the roof fade's test, camera_fade.rs).
    focus: Option<Vec3>,
    /// The view was reset behind a creature this frame: the roof fade is set at once (0x00770FF0).
    pub(crate) reset: bool,
    /// Frames left in which a switch of control snaps rather than eases (`SnapToTarget` 0x0076FCE0, hud.rs).
    snap: u8,
}

impl Default for GameCamera {
    fn default() -> Self {
        Self {
            // A game made or loaded is the game's: its explore camera (#180), the free one the level viewer's.
            on: ["PARAGON_NEW_GAME", "PARAGON_LOAD", "PARAGON_FOLLOW"]
                .iter()
                .any(|v| std::env::var_os(v).is_some()),
            yaw: 0.0,
            pitch: RESET_PITCH.to_radians(),
            zoom: 1.0,
            zoom_goal: 1.0,
            zoom_speed: 0.0,
            pan: Vec2::ZERO,
            pan_kept: Vec2::ZERO,
            pull_party: 0.0,
            height: 1.75,
            party_z: None,
            yaw_speed: 0.0,
            pitch_speed: 0.0,
            turn_ramp: 0.0,
            cursor_held: false,
            grab: None,
            behind_of: None,
            switched_from: None,
            easing: None,
            pull: 0.0,
            release: 0.0,
            placed: None,
            focus: None,
            reset: false,
            snap: 0,
        }
    }
}

impl GameCamera {
    /// Where the camera was placed and the orbit's focus, in the game's space, while the explore camera is on.
    pub(crate) fn eye_and_focus(&self) -> Option<(Vec3, Vec3)> {
        self.on.then_some(self.placed.zip(self.focus)).flatten()
    }

    /// The tactical view (the pan's and the middle button's grab's, `pan`): the scene's zoom short of the close view.
    pub fn tactical(&self) -> bool {
        self.scene() < CLOSE_FROM
    }

    /// The middle button's grab of the tactical view is under way.
    pub fn grabbing(&self) -> bool {
        self.grab.is_some()
    }

    /// The scene's zoom s, 0 tactical to 1 close.
    fn scene(&self) -> f32 {
        (self.zoom + 1.0) / 2.0
    }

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

    /// How far into the tactical blend: 0 in the close view, 1 at the tactical view.
    fn toward_tactical(&self) -> f32 {
        (1.0 - self.scene() / CLOSE_FROM).clamp(0.0, 1.0)
    }

    /// The camera for the orbit's place `raw` about `pivot` this frame (see the module): the pull-in
    /// where the close view's capsule touches, the camera placed, then the release.
    fn pull_in(&mut self, ground: Option<&crate::movement::ground::Ground>, raw: Vec3, pivot: Vec3, dt: f32) -> Vec3 {
        let dt = dt.min(MANAGER_STEP);
        let close = self.scene() >= CLOSE_FROM;
        let band = !close && self.scene() > 0.0;
        let dir = (pivot - raw).normalize_or(Vec3::X);
        if close
            && let Some(ground) = ground
            && let Some(touch) = ground.camera_sweep(pivot.into(), raw.into(), PULL_RADIUS, PULL_MASK)
        {
            self.pulled(ground, Vec3::from(touch), raw, pivot, dir, dt);
        }
        let camera = raw + dir * self.pull;
        self.placed = Some(camera);
        // The release (0x006C35A0), skipped while a switch of control's ease runs: the explore set-up clears the scene
        // camera's +0x3C then (0x0076EFA0), which the release tests (0x006C35AC).
        if self.easing.is_some() {
            return camera;
        }
        if self.pull > 1e-6 {
            let out = (self.pull - self.release.min(RELEASE_MAX) * dt).max(0.0);
            if close
                && (out - self.pull).abs() > 1e-6
                && let Some(ground) = ground
                && ground
                    .camera_sweep(camera.into(), (raw + dir * out).into(), PULL_RADIUS, PULL_MASK)
                    .is_some()
            {
                self.release = 0.0;
                return camera;
            }
            self.pull = out;
            self.release += RELEASE_GAIN * if band { RELEASE_BAND } else { 1.0 } * dt;
        } else {
            self.pull = 0.0;
            self.release = 0.0;
        }
        camera
    }

    /// 0x006C32C0: the capsule from the pivot touched at `touch`.
    fn pulled(
        &mut self,
        ground: &crate::movement::ground::Ground,
        touch: Vec3,
        raw: Vec3,
        pivot: Vec3,
        dir: Vec3,
        dt: f32,
    ) {
        let want = touch.distance(raw).min((pivot.distance(raw) - PULL_RADIUS).max(0.0));
        if let Some(was) = self.placed {
            let moved = raw + dir * want - was;
            if moved.length_squared() > 1e-6 && moved.normalize().dot(dir) < 0.0 {
                return;
            }
        }
        if (want - self.pull).abs() > 1e-6 && self.pull < want {
            self.pull = (self.pull + PULL_IN * dt).min(want);
            if !ground.ray_clear((raw + dir * self.pull).into(), pivot.into(), PULL_MASK) {
                self.pull = want;
            }
        } else {
            self.pull = want;
        }
        self.release = 0.0;
    }
}

pub struct GameCameraPlugin;

impl Plugin for GameCameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GameCamera>()
            .add_systems(
                Update,
                (controls, drive_leader.before(crate::movement::walk::click_route)),
            )
            .add_systems(
                PostUpdate,
                (place, dialogue_view).chain().before(TransformSystems::Propagate),
            );
    }
}

/// The orbit's lag over the frame (at most the manager's 0.15 s) in substeps of at most 15 ms: v += (60 rate - 20 v)
/// h, then the angle by v h; the angle's change back.
fn lag(speed: &mut f32, rate: f32, dt: f32) -> f32 {
    let dt = dt.min(MANAGER_STEP);
    let steps = (dt / SUBSTEP).ceil().max(1.0);
    let h = dt / steps;
    let mut moved = 0.0;
    for _ in 0..steps as u32 {
        *speed += (ORBIT_GAIN * rate - ORBIT_DAMP * *speed) * h;
        moved += *speed * h;
    }
    moved
}

/// The window's cursor hidden and clipped where it is while the orbit lasts, and given back after (PlatformWin32 slots
/// 13 and 14, 0x00414630 and 0x00414700; winit's Locked is the same 1 x 1 clip at the cursor's place).
fn hold_cursor(game: &mut GameCamera, hold: bool, cursor: &mut Query<&mut CursorOptions, With<PrimaryWindow>>) {
    if game.cursor_held == hold {
        return;
    }
    game.cursor_held = hold;
    for mut options in cursor.iter_mut() {
        options.visible = !hold;
        options.grab_mode = if hold {
            CursorGrabMode::Locked
        } else {
            CursorGrabMode::None
        };
    }
}

/// A numbered input pair as an axis: 1 for the first down, -1 for the second, 0 for both or neither.
fn axis(inputs: &crate::input::Inputs, plus: NumberedInput, minus: NumberedInput) -> f32 {
    f32::from(i8::from(inputs.down(plus)) - i8::from(inputs.down(minus)))
}

/// The player's turning, tilting, zooming and panning; F between it and the free camera. The numbered inputs, through
/// the gate (input.rs): `MoveCameraLeft`/`Right` (26, 27), `ControlCamera<Up|Down|Left|Right>` (19 to 22, the
/// `PanCamera*` actions'), `ControlCameraZoomIn`/`Out` held (23, 24: Page Down, Page Up), `ControlCameraIncreasePitch`
/// and `DecreasePitch` (9, 10: Home and End, bound in code); the wheel's `CameraZoomInMessage` and
/// `CameraZoomOutMessage` (the `ZoomIn` and `ZoomOut` actions' scroll).
#[allow(clippy::too_many_arguments)]
fn controls(
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    inputs: Res<crate::input::Inputs>,
    mut zooms: MessageReader<crate::input::KeyMessage>,
    orbit: Res<crate::input::controls::Orbit>,
    buttons: Res<crate::input::controls::MouseButtons>,
    mouse_options: Res<crate::input::controls::MouseOptions>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    pointer: crate::input::controls::Pointer,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    motion: Res<AccumulatedMouseMotion>,
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
    mut game: ResMut<GameCamera>,
    mut free: Query<&mut FreeCameraState>,
) {
    if keys.just_pressed(KeyCode::KeyF) {
        game.on = !game.on;
        game.behind_of = None;
    }
    for mut state in &mut free {
        if state.enabled == game.on {
            state.enabled = !game.on;
        }
    }
    // The orbit: the act button held and latched (controls.rs); the window's cursor is hidden and held only for it
    // (ReadInput calls PlatformWin32's slot 13 in the act button's branch alone, 0x007EDFFB).
    let look = mouse.pressed(buttons.act);
    let held = orbit.latched && look && game.on;
    hold_cursor(&mut game, held, &mut cursor);
    if !game.on {
        return;
    }
    let dt = time.delta_secs().max(1e-4);
    let tactical_before = game.scene() < CLOSE_FROM;
    // The zoom: a wheel notch a message adding one to the controller's +0x44 (0x0070BD70/0x0070BD90), the keys held
    // MouseZoomSensitivity x dt x 5 of them (ReadInput 0x007EE1E0-0x007EE250, 5.0 at 0x00B02CD0), and the setting moved
    // by those times the step MouseZoomSensitivity x 0.05 (`CameraControllerExplore::Update` 0x007714B0, 0.05 at
    // 0x00C0E008): a notch a tenth of z at the default 2. Out past the close view all the way, in from it to at least 0.5.
    let wheel: f32 = zooms
        .read()
        .map(|m| match m {
            KeyMessage::CameraZoomIn => 1.0,
            KeyMessage::CameraZoomOut => -1.0,
            _ => 0.0,
        })
        .sum();
    let keys_zoom = axis(
        &inputs,
        NumberedInput::ControlCameraZoomIn,
        NumberedInput::ControlCameraZoomOut,
    );
    let notches = wheel + keys_zoom * mouse_options.zoom_sensitivity * dt * ZOOM_KEY_RATE;
    if notches != 0.0 && !dialogue.is_playing() {
        let step = mouse_options.zoom_sensitivity * ZOOM_STEP;
        let mut goal = (game.zoom_goal + notches * step).clamp(-1.0, 1.0);
        if goal < 0.5 && game.zoom_goal >= 0.5 {
            goal = -1.0;
        } else if goal > -1.0 && game.zoom_goal <= -1.0 {
            goal = goal.max(0.5);
        }
        game.zoom_goal = goal;
    }
    // The scene's zoom eased toward the setting's: spd = min(spd + 20 |d| h, 2), s by min(spd h, |d|).
    let d = (game.zoom_goal - game.zoom) / 2.0;
    if d.abs() < 1e-6 {
        game.zoom = game.zoom_goal;
        game.zoom_speed = 0.0;
    } else {
        game.zoom_speed = (game.zoom_speed + 20.0 * d.abs() * dt).min(2.0);
        let step = (game.zoom_speed * dt).min(d.abs()) * d.signum();
        game.zoom += step * 2.0;
    }
    // Coming back into the close view, the pitch from 45 toward 85.
    if tactical_before && game.scene() >= CLOSE_FROM {
        game.pitch = RESET_PITCH.to_radians() * 0.75 + TACTICAL_PITCH.to_radians() * 0.25;
    }
    // The orbit: the act button held past its latch (controls.rs: 30 mickeys, the motion before it dropped), the
    // frame's whole mickeys as rates (ReadInput 0x007EDC60, see the module).
    let mickey = MICKEY * mouse_options.sensitivity / dt;
    let rate = |d: f32| (d.round() * mickey).clamp(-ORBIT_RATE_MAX, ORBIT_RATE_MAX);
    let mut rate_x = if held { rate(motion.delta.x) } else { 0.0 };
    let mut rate_y = if held { rate(motion.delta.y) } else { 0.0 };
    // A and D while no drag is on and the mouse turns nothing (0x007EE26D-0x007EE3F9): the turn's rate itself, at once
    // 0.1 and growing 3 a second to 1, A's negative (the view turned left).
    let turning = axis(&inputs, NumberedInput::MoveCameraRight, NumberedInput::MoveCameraLeft);
    if orbit.latched || turning == 0.0 || dialogue.is_playing() {
        game.turn_ramp = 0.0;
    } else if rate_x == 0.0 {
        let ramp = (game.turn_ramp * turning + 3.0 * dt).clamp(0.1, 1.0);
        game.turn_ramp = ramp * turning;
        rate_x = game.turn_ramp;
    }
    if mouse_options.invert_x {
        rate_x = -rate_x;
    }
    if mouse_options.invert_y {
        rate_y = -rate_y;
    }
    if inputs.down(NumberedInput::ControlCameraIncreasePitch) {
        rate_y += TILT_KEY_RATE;
    } else if inputs.down(NumberedInput::ControlCameraDecreasePitch) {
        rate_y -= TILT_KEY_RATE;
    }
    // The tilt is the close view's only.
    if game.scene() < CLOSE_FROM {
        rate_y = 0.0;
    }
    // The base update hands both on negated (0x007EEB70: the scene camera's +0x44 = -yaw, +0x48 = -tilt).
    let mut speed = game.yaw_speed;
    let turned = lag(&mut speed, -rate_x, dt);
    game.yaw_speed = speed;
    game.yaw += turned;
    let mut speed = game.pitch_speed;
    let tilted = lag(&mut speed, -rate_y, dt);
    game.pitch_speed = speed;
    game.pitch = (game.pitch + tilted).clamp(PITCH_MIN.to_radians(), PITCH_MAX.to_radians());
    if game.scene() >= CLOSE_FROM {
        game.pan = Vec2::ZERO;
        game.grab = None;
        return;
    }
    // The tactical view's pan (`CameraControllerExplore::TacticalStep` 0x00771060 → `PlayerPan` 0x007703F0), never with
    // the act button held. ReadInput's pan (0x007EDC60): the arrows (x -1 left, 1 right; y 1 up, -1 down); with none, the
    // screen's edge within ScreenEdgePanningPixels (DebugOptions, 1, 0x006F9140) where `ScreenEdgePanning` is on and the
    // middle button is up (0x007EE515-0x007EE5D6); either moves the pan along the camera's flattened forward and right at
    // 20 m/s (0x00C0E020), the diagonal not normalised. With neither, the middle button held grabs the ground: the point
    // of the plane through the focus under the pixel it was pressed at follows the pointer (`PlayerPan`'s unprojections
    // onto that plane, its anchor +0xE0 and offset +0xF0).
    let forward = -Vec2::new(game.yaw.cos(), game.yaw.sin());
    let right = Vec2::new(forward.y, -forward.x);
    let mut way = Vec2::new(
        axis(
            &inputs,
            NumberedInput::ControlCameraRight,
            NumberedInput::ControlCameraLeft,
        ),
        axis(
            &inputs,
            NumberedInput::ControlCameraUp,
            NumberedInput::ControlCameraDown,
        ),
    );
    let middle = mouse.pressed(MouseButton::Middle);
    let at = pointer.position();
    if way == Vec2::ZERO
        && mouse_options.edge_panning
        && !middle
        && let (Some(at), Ok(window)) = (at, windows.single())
    {
        way = edge_pan(at * window.scale_factor(), window.physical_size().as_vec2());
    }
    if look {
        game.grab = None;
        return;
    }
    if way != Vec2::ZERO {
        game.grab = None;
        game.pan += (right * way.x + forward * way.y) * PAN_SPEED * dt;
        return;
    }
    if !(middle && orbit.latched) {
        game.grab = None;
        return;
    }
    let (Some(at), Some((camera, eye)), Some(focus)) = (at, cameras.iter().find(|(c, _)| c.is_active), game.focus)
    else {
        return;
    };
    let pan = game.pan;
    let (anchor, from) = *game.grab.get_or_insert((at, pan));
    // Both points unprojected by the camera as it stands: the pan moved since the press moves both alike, so their
    // difference is the grab's whole offset from where the press found the pan.
    if let (Some(a), Some(b)) = (
        ground_under(camera, eye, anchor, focus.z),
        ground_under(camera, eye, at, focus.z),
    ) {
        game.pan = from + (a - b);
    }
}

/// Where the screen's edge pans (ReadInput 0x007EE515): x -1 within the pixels of the left edge, 1 of the right; y 1 of
/// the top, -1 of the bottom (in the window's physical pixels, as the game's client rectangle).
fn edge_pan(at: Vec2, size: Vec2) -> Vec2 {
    let near = |v: f32, max: f32| {
        if v < EDGE_PIXELS {
            -1.0
        } else if v > max - EDGE_PIXELS - 1.0 {
            1.0
        } else {
            0.0
        }
    };
    Vec2::new(near(at.x, size.x), -near(at.y, size.y))
}

/// The game's ground (x, y) under a window point, on the horizontal plane at the game's height `z` (Bevy's y).
fn ground_under(camera: &Camera, eye: &GlobalTransform, at: Vec2, z: f32) -> Option<Vec2> {
    let ray = camera.viewport_to_world(eye, at).ok()?;
    let t = ray.intersect_plane(Vec3::new(0.0, z, 0.0), InfinitePlane3d::new(Vec3::Y))?;
    let p = ray.get_point(t);
    Some(Vec2::new(p.x, -p.z))
}

/// W, S, Q and E (`RunCharacter*`, inputs 2 to 5) drive the leader relative to the camera, as the game's keys do (steer.rs:
/// `PlayerSteering` 0x00764150): a walk a step ahead each frame along the steering's direction, what it was doing cleared as
/// the keys go down. The steering's read (0x00763A00): forward with `RunCharacterForward` or `LookAndRunForward` (input
/// 6, both mouse buttons), and with the act button held (input 14) `MoveCameraLeft`/`Right` (A, D) strafing as Q and E;
/// each way counts 1.0 when the party runs, else 0.5, the direction is normalized and eased (360 degrees a second, a turn of
/// 100 degrees or more at once) and a length above 0.95 runs. When the player stops turning the camera (the act button with
/// the mouse moving, or A or D) and the leader stands with no command, facing more than 90 degrees from the camera's way, it
/// is turned to it by command 0x29 (0x00763CD0, 0x006ADE40).
/// Inferred (#169): input 25's hold of the camera yaw (never down here), the 0x00763CD0 latch's mouse test (`orbit.latched`
/// for input 11's value), and the run's start and stop clips.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn drive_leader(
    mouse: Res<ButtonInput<MouseButton>>,
    inputs: Res<crate::input::Inputs>,
    buttons: Res<crate::input::controls::MouseButtons>,
    orbit: Res<crate::input::controls::Orbit>,
    time: Res<Time>,
    game: Res<GameCamera>,
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
    grid: Option<Res<crate::movement::walk::Grid>>,
    mut world: ResMut<crate::scripting::ScriptWorld>,
    mut walkers: Query<
        (
            &Transform,
            &mut crate::world::level::Walker,
            Option<&crate::scripting::ScriptObject>,
        ),
        // #34: the controlled creature (follow.rs), not the hero alone.
        With<crate::movement::follow::Controlled>,
    >,
    // The steering's direction of the last frame (+0x10) and whether the camera was being turned (+0x3E).
    mut was: Local<Vec2>,
    mut turning_camera: Local<bool>,
) {
    if !game.on || dialogue.is_playing() {
        return;
    }
    let (Some(grid), Ok((at, mut walker, object))) = (grid, walkers.single_mut()) else {
        return;
    };
    let forward = -Vec2::new(game.yaw.cos(), game.yaw.sin());
    let right = Vec2::new(forward.y, -forward.x);
    let look = mouse.pressed(buttons.act);
    let down = |input| inputs.down(input);
    let driving = [
        down(NumberedInput::MoveCharacterForward) || down(NumberedInput::LookAndRunForward),
        down(NumberedInput::MoveCharacterBackward),
        down(NumberedInput::MoveCharacterRight) || (look && down(NumberedInput::MoveCameraRight)),
        down(NumberedInput::MoveCharacterLeft) || (look && down(NumberedInput::MoveCameraLeft)),
    ];
    let wanted = crate::movement::steer::scale(driving, world.0.party_state.run);
    let length = wanted.length();
    let unit = if length > 1e-6 { wanted / length } else { Vec2::ZERO };
    let direction = crate::movement::steer::ease(*was, unit, time.delta_secs());
    let began = direction != Vec2::ZERO && *was == Vec2::ZERO;
    let ended = direction == Vec2::ZERO && *was != Vec2::ZERO;
    *was = direction;
    let way = right * direction.x + forward * direction.y;
    // The camera's way and the player's turning of it (0x00763CD0): when that ends with the leader standing, past 90 degrees
    // from the camera's way, the leader turns to it.
    let camera = crate::movement::steer::to_angle(forward);
    let turning =
        (orbit.latched && look) || down(NumberedInput::MoveCameraLeft) || down(NumberedInput::MoveCameraRight);
    if turning {
        *turning_camera = true;
    } else if std::mem::take(&mut *turning_camera)
        && way == Vec2::ZERO
        && walker.next >= walker.path.len()
        && walker.speed < 0.01
        && walker.turning.is_none()
        && crate::movement::steer::turns_to_camera(camera, walker.facing.to_degrees())
    {
        match object {
            Some(object) => {
                // 0x006A22D0 queues the turn only where the creature has no command (0x0073C600).
                let idle = world
                    .0
                    .get(object.0)
                    .is_some_and(|o| o.current.is_none() && o.commands.is_empty());
                if idle {
                    let command = paragon_script::CommandData {
                        kind: paragon_script::TURN,
                        floats: vec![paragon_script::mirror_facing(camera)],
                        ..paragon_script::CommandData::default()
                    };
                    paragon_script::queue_command_back(&mut world.0, object.0, command, -1);
                }
            }
            None => walker.turning = Some(camera.to_radians()),
        }
    }
    if let Some(object) = object {
        if world.0.creature_dead(object.0) {
            return;
        }
        if began {
            world.0.clear_all_commands(object.0);
            // #34: the steering plans the follow at once (0x0062EB90), and a heading turned past
            // 90 degrees from the creature's facing swaps the formation's sides (0x0062EB50).
            paragon_script::replan(&mut world.0);
            let facing = Vec2::from_angle(walker.facing + std::f32::consts::FRAC_PI_2);
            if way != Vec2::ZERO && facing.dot(way) < 0.0 {
                paragon_script::flip_sides(&mut world.0);
            }
        }
    }
    if way == Vec2::ZERO {
        if ended {
            walker.path.clear();
            walker.next = 0;
            walker.running = false;
        }
        return;
    }
    // The gait: a length above 0.95 runs, else walks (0x007636A0); the walker's cycle and speed follow it (walk.rs).
    walker.running = crate::movement::steer::runs(length);
    let here = at.translation.truncate();
    let ahead = here + way.normalize();
    let (row, column) = grid.0.cell_of(ahead);
    if !grid.0.walkable(row, column) {
        walker.path.clear();
        walker.next = 0;
        return;
    }
    walker.path = vec![at.translation, ahead.extend(grid.0.height(row, column))];
    walker.next = 1;
}

/// The first bone of a name under a creature, in any case.
fn bone_under(
    creature: Entity,
    name: &str,
    children: &Query<&Children>,
    bones: &Query<(&Name, &GlobalTransform)>,
) -> Option<Vec3> {
    children.iter_descendants(creature).find_map(|e| {
        let (n, at) = bones.get(e).ok()?;
        n.as_str()
            .eq_ignore_ascii_case(name)
            .then(|| crate::audio::mixer::to_game(at.translation()))
    })
}

/// Where a creature's eyes are from its place (CCCreature::EyesLocal 0x006A1BF0, turned by its facing at 0x0068D4B0): the
/// midpoint of the bones `eye_Left` and `eye_Right`, else `LeftEye` and `RightEye`, else `Head`, else 1.75 m up.
fn eyes_from(
    creature: Entity,
    feet: Vec3,
    children: &Query<&Children>,
    bones: &Query<(&Name, &GlobalTransform)>,
) -> Vec3 {
    let bone = |name: &str| bone_under(creature, name, children, bones);
    let pair = |a: &str, b: &str| Some((bone(a)? + bone(b)?) * 0.5);
    pair("eye_Left", "eye_Right")
        .or_else(|| pair("LeftEye", "RightEye"))
        .or_else(|| bone("Head"))
        .map_or(Vec3::Z * 1.75, |eyes| eyes - feet)
}

/// A line's shot (0x0068D4B0's sums): the camera's place and its look, the game's, of a speaker at `at` whose eyes are `off`
/// from there, with the partner at `partner`. From the eyes, 0.9 m toward the partner's feet on the flat (a creature),
/// 90% of the way there (anything else), swung 15 degrees; looking back at the eyes 6 cm low and 2 degrees off centre.
fn dialogue_shot(at: Vec3, off: Vec3, partner: Vec3, creature: bool) -> (Vec3, Vec3) {
    let d = (partner - at - off).truncate();
    let v = if creature {
        d.try_normalize().unwrap_or(Vec2::Y) * 0.9
    } else {
        d * 0.9
    };
    let swung = Vec2::from_angle(15f32.to_radians()).rotate(v);
    let aim = Vec2::from_angle(2f32.to_radians()).rotate(swung);
    (at + off + swung.extend(0.0), -aim.extend(0.06))
}

/// A conversation's line without a cut, as the dialogue camera shows it (0x0068D4B0: lib-agent-2,
/// 2026-10-18; DAOLib dev/CUTSCENES.md): a close-up of the speaker, snapped every frame (a new speaker a hard cut),
/// [`dialogue_shot`], its vertical field of view 40 degrees over the aspect; the other party hidden (alpha 0, 0x0068E0C2)
/// meanwhile. That party is the controlled creature, or the hero when the controlled creature owns the conversation
/// (GetCameraPartner 0x0068D270, GetHeroCreature 0x0068CFA0). A placeable speaker's eyes are 1 m up (not a creature: the
/// cast, slot 4). The bones are last frame's: this runs ahead of the frame's propagation.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn dialogue_view(
    world: Res<crate::scripting::ScriptWorld>,
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
    cutscenes: Res<crate::conversation::cutscene::Cutscenes>,
    objects: Query<
        (Entity, &crate::scripting::ScriptObject, &Transform),
        Without<crate::render::render_path::PathCamera>,
    >,
    mut seen: Query<&mut Visibility>,
    children: Query<&Children>,
    bones: Query<(&Name, &GlobalTransform)>,
    mut cameras: Query<(&mut Transform, &mut Projection), With<crate::render::render_path::PathCamera>>,
    windows: Query<&Window>,
    pillarbox: Res<crate::render::pillarbox::Pillarbox>,
    mut hidden: Local<Option<Entity>>,
) {
    let place = |id: u32| {
        objects
            .iter()
            .find(|(_, o, _)| o.0 == id)
            .map(|(e, _, t)| (e, t.translation))
    };
    let speaking = (cutscenes.playing.is_none())
        .then(|| dialogue.speaker(&world))
        .flatten()
        .and_then(|id| Some((id, place(id)?)));
    let controlled = paragon_script::controlled(&world.0);
    let partner_id = if dialogue.owner() == Some(controlled) {
        world.0.hero()
    } else {
        controlled
    };
    let shot = speaking.zip(place(partner_id));
    // The party goes back as a line with a cut gives it 1.0 (0x0068DE58), or as the partner changes.
    if let Some(entity) = *hidden
        && shot.is_none_or(|(_, (partner, _))| partner != entity)
    {
        if let Ok(mut visibility) = seen.get_mut(entity) {
            *visibility = Visibility::Inherited;
        }
        *hidden = None;
    }
    let Some(((speaker, (speaker_entity, at)), (partner, toward))) = shot else {
        return;
    };
    if *hidden != Some(partner) {
        if let Ok(mut visibility) = seen.get_mut(partner) {
            *visibility = Visibility::Hidden;
        }
        *hidden = Some(partner);
    }
    let creature = world
        .0
        .get(speaker)
        .is_some_and(|o| o.kind == paragon_script::ObjectType::Creature);
    let off = if creature {
        eyes_from(speaker_entity, at, &children, &bones)
    } else {
        Vec3::Z
    };
    let (from, look) = dialogue_shot(at, off, toward, creature);
    let aspect = windows
        .iter()
        .next()
        .map_or(16.0 / 9.0, |w| w.width() / w.height().max(1.0));
    let fov = (40.0 / pillarbox.aspect(aspect)).to_radians();
    // Bevy's (x, y, z) is the game's (x, z, -y).
    let bevy = |p: Vec3| Vec3::new(p.x, p.z, -p.y);
    for (mut camera, mut projection) in &mut cameras {
        *camera = Transform::from_translation(bevy(from)).looking_to(bevy(look), Vec3::Y);
        if let Projection::Perspective(p) = projection.as_mut() {
            p.fov = fov;
        }
    }
}

/// The camera as `place` puts it this frame, for the tactical view's tests of a pan.
struct View {
    /// The controlled creature's place (the game's).
    at: Vec3,
    height: f32,
    radius: f32,
    pitch: f32,
    yaw: f32,
    fov: f32,
    aspect: f32,
}

impl View {
    /// The camera's place and its view (Bevy's space) with the pan `pan`.
    fn camera(&self, pan: Vec2) -> (Vec3, Mat4) {
        let pivot = self.at + pan.extend(0.0) + Vec3::Z * self.height;
        let eye = pivot
            + self.radius
                * Vec3::new(
                    self.pitch.sin() * self.yaw.cos(),
                    self.pitch.sin() * self.yaw.sin(),
                    self.pitch.cos(),
                );
        let bevy = |p: Vec3| Vec3::new(p.x, p.z, -p.y);
        let view = Transform::from_translation(bevy(eye))
            .looking_at(bevy(pivot), Vec3::Y)
            .to_matrix()
            .inverse();
        (eye, view)
    }

    /// `0x00770230`: some party member, its place pushed its radius and 0.5 m toward the focus, is on the screen of the
    /// camera with the pan `pan` (`0x007C4D20`: projected, inside the viewport with no margin, `0x0070A9B0`).
    /// INFERRED (#169): a member's radius (its vslot 0x9C) taken as half a metre, as objects.rs takes apr_base's
    /// PERSPACE; the push taken toward the trial focus from each member, which `0x00770230`'s one direction
    /// (focus − controlled − trial) gives for the controlled creature.
    fn member_on_screen(&self, pan: Vec2, members: &[Vec3]) -> bool {
        let (_, view) = self.camera(pan);
        let focus = self.at + pan.extend(0.0);
        members.iter().any(|m| {
            let toward = (focus - *m).truncate().normalize_or_zero();
            self.on_screen(&view, *m + (toward * (0.5 + MEMBER_MARGIN)).extend(0.0))
        })
    }

    /// Whether the game's point `p` is in front of the camera `view` and inside its field of view.
    fn on_screen(&self, view: &Mat4, p: Vec3) -> bool {
        let v = view.transform_point3(Vec3::new(p.x, p.z, -p.y));
        let half = (self.fov / 2.0).tan();
        v.z < 0.0 && v.y.abs() <= -v.z * half && v.x.abs() <= -v.z * half * self.aspect
    }
}

/// The tactical view's step after the frame's pan input (`CameraControllerExplore::TacticalStep` 0x00771060), on
/// `GameCamera::pan` (the controller's offset +0x100 with the grab's +0xF0 folded in) from where the last step kept it:
/// - `PullToParty` (0x0076FDD0): with a pan, when no member is on the screen its speed grows 30 m/s² (0x00C0E038), else
///   falls 900 m/s² to nothing; while it runs the pan moves toward the member nearest the focus (in x and y).
/// - only while a member is on the screen: the frame's pan (`PlayerPan` 0x007703F0) is kept when the moved camera still
///   shows a member (`0x00770230`); otherwise it is dropped and a grab starts again at the cursor. With no pan this frame
///   (`KeepInView` 0x00770BB0) a controlled creature off the screen brings the pan back to it.
///
/// Not yet: `PlayerPan`'s second test, the moved camera clear of the level by a 0.25 m sphere (`0x0076F420` →
/// `0x006C28B0` → `0x006493E0`, the scene's query slot 0x30 under mask 0x1024). Asked of Paragon's collision scene (a
/// zero-length capsule sweep) it answered "touching" at every tactical camera place in Ostagar's camp, where the game
/// pans freely, so that slot's query is not yet the one Paragon has (#336).
///
/// INFERRED (#169): KeepInView's other case (a hostile of the controlled creature's targets in view, `0x00770A10`,
/// then every member within margins) is not taken: the creature's own test alone; and its cap of the pan at the focus's
/// distance from the creature holds by construction here (the focus is the creature plus the pan).
fn tactical_step(game: &mut GameCamera, view: &View, members: &[Vec3], dt: f32) {
    let wanted = game.pan;
    game.pan = game.pan_kept;
    let visible = view.member_on_screen(game.pan, members);
    if game.pan.length_squared() < 1e-6 {
        game.pull_party = 0.0;
    } else {
        game.pull_party = if visible {
            (game.pull_party - PARTY_PULL * PARTY_PULL * dt).max(0.0)
        } else {
            game.pull_party + PARTY_PULL * dt
        };
        let focus = view.at + game.pan.extend(0.0);
        let nearest = members.iter().min_by(|a, b| {
            let (da, db) = (
                (**a - focus).truncate().length_squared(),
                (**b - focus).truncate().length_squared(),
            );
            da.total_cmp(&db)
        });
        if game.pull_party > 0.0
            && let Some(m) = nearest
        {
            game.pan += (*m - focus).truncate().normalize_or_zero() * game.pull_party * dt;
        }
    }
    if visible {
        let moved = wanted - game.pan_kept;
        if moved != Vec2::ZERO {
            let trial = game.pan + moved;
            if view.member_on_screen(trial, members) {
                game.pan = trial;
            } else {
                game.grab = None;
            }
        } else if !view.member_on_screen(game.pan, &[view.at]) {
            game.pan = Vec2::ZERO;
        }
    }
    game.pan_kept = game.pan;
}

/// The party's height the tactical view looks at (0x00770030): max(the highest member's z less [`PARTY_MARGIN`], the
/// members' mean z); none without members.
fn party_height(members: &[Vec3]) -> Option<f32> {
    if members.is_empty() {
        return None;
    }
    let top = members.iter().map(|m| m.z).fold(f32::MIN, f32::max);
    let mean = members.iter().map(|m| m.z).sum::<f32>() / members.len() as f32;
    Some((top - PARTY_MARGIN).max(mean))
}

/// The camera about its pivot over the walked creature, from its own transform this frame.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(crate) fn place(
    time: Res<Time<Real>>,
    install: Res<crate::world::level::Install>,
    world: Res<crate::scripting::ScriptWorld>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut game: ResMut<GameCamera>,
    walkers: Query<
        (
            Entity,
            &Transform,
            Option<&crate::scripting::ScriptObject>,
            Option<&crate::world::level::ClipTree>,
            Option<&crate::scripting::performer::Performer>,
        ),
        (
            With<crate::movement::follow::Controlled>,
            Without<crate::render::render_path::PathCamera>,
        ),
    >,
    mut cameras: Query<(&mut Transform, &mut Projection), With<crate::render::render_path::PathCamera>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    children: Query<&Children>,
    bones: Query<(&Name, &GlobalTransform)>,
    mut follows: Local<HashMap<i32, bool>>,
) {
    if !game.on {
        return;
    }
    let Ok((walker, at, object, tree, performer)) = walkers.single() else {
        return;
    };
    let feet = at.translation.z;
    // #34: control switched (0x00637220's FocusCameraOnObject, SetTarget; `OnTargetChanged` 0x007709B0), the view not
    // reset behind the new creature. In the tactical view the pan becomes the focus less the new creature's place, so
    // the view stays where it was; in the close view, within 15 m the pivot eases from the old creature over
    // max(0.3, 0.6 (1 - d / 15)) s (`BeginFocusEase` 0x007707D0), beyond it cuts.
    if let Some(from) = game.switched_from.take() {
        game.behind_of = Some(walker);
        if game.tactical()
            && let Some(focus) = game.focus
        {
            game.pan = (focus - at.translation).truncate();
            game.pan_kept = game.pan;
            game.easing = None;
        } else {
            let d = from.distance(at.translation);
            game.easing = (d < 15.0).then(|| (from, 0.0, (0.6 * (1.0 - d / 15.0)).max(0.3)));
        }
    }
    if game.snap > 0 {
        game.snap -= 1;
        game.easing = None;
        game.pan = Vec2::ZERO;
        game.grab = None;
    }
    let mut at = *at;
    if let Some((from, done, length)) = game.easing {
        let done = done + time.delta_secs();
        let s = (done / length).min(1.0);
        at.translation = from.lerp(at.translation, s * s * (3.0 - 2.0 * s));
        game.easing = (s < 1.0).then_some((from, done, length));
    }
    let at = &at;
    // Its height (0x007EEA70): CCCreature::GetHeight 0x006A1A30 asked whether it is on the follow list (the controller's
    // list +0x34, SetObjectFollowed 0x007EED00). Off it, its appearance's; on it, or with no appearance, its `head` bone's
    // height over its model, 1.75 with none. The list is a creature under an effect whose row has CameraFollow (ApplyEffect
    // 0x007A0ED7, removal 0x007A0947; GRABBED alone in effects.gda) or giving a deathblow at a positional row (0x00746440,
    // 0x007473CA), found here from those, which last as long as its entries do.
    let o = object.and_then(|o| world.0.get(o.0));
    let followed = performer.is_some_and(crate::scripting::performer::Performer::camera_follows)
        || o.is_some_and(|o| {
            o.effects.iter().any(|e| {
                *follows.entry(e.kind).or_insert_with(|| {
                    install
                        .0
                        .worksheet_cell(136, e.kind, "CameraFollow")
                        .ok()
                        .and_then(|c| c.number())
                        .is_some_and(|f| f != 0.0)
                })
            })
        });
    let tall = match o.filter(|o| o.appearance > 0) {
        Some(o) if !followed => crate::world::level::appearance_height(
            &install.0,
            tree.map_or(o.appearance, |t| t.appearance),
            tree.map_or(0, |t| t.gender),
        ),
        _ => bone_under(walker, "head", &children, &bones).map_or(1.75, |head| head.z - feet),
    };
    // Reset behind the creature when it is new (an area entered): the yaw behind its facing, the
    // pitch lerp(45, 85, s), no pan; the zoom kept.
    if game.behind_of != Some(walker) {
        let facing = at.rotation.to_euler(EulerRot::ZYX).0;
        let forward = Vec2::new(-facing.sin(), facing.cos());
        game.yaw = (-forward.y).atan2(-forward.x);
        let s = game.scene();
        game.pitch = (TACTICAL_PITCH + (RESET_PITCH - TACTICAL_PITCH) * s).to_radians();
        game.pan = Vec2::ZERO;
        game.height = tall;
        game.behind_of = Some(walker);
        // The pull-in cleared (0x006C2350).
        game.pull = 0.0;
        game.release = 0.0;
        game.placed = None;
        game.reset = true;
        // The explore reset passes a step of 65505 s to the party's height (0x00770FF0, 0x00B07ECC): it snaps.
        game.party_z = None;
    }
    let dt = time.delta_secs();
    let d = tall - game.height;
    game.height += d.signum() * (d.abs() * dt / 0.15).min(d.abs());
    let t = game.toward_tactical();
    let s = game.scene();
    let height = game.height + (TACTICAL_HEIGHT - game.height) * t;
    let radius = s * CLOSE_RADIUS + (1.0 - s) * FAR_RADIUS;
    let pitch = game.pitch + (TACTICAL_PITCH.to_radians() - game.pitch) * t;
    let fov = (FOV_CLOSE + (FOV_TACTICAL - FOV_CLOSE) * t).to_radians();
    let aspect = windows
        .iter()
        .next()
        .map_or(16.0 / 9.0, |w| w.width() / w.height().max(1.0));
    let members: Vec<Vec3> = paragon_script::members_in_order(&world.0)
        .into_iter()
        .filter_map(|m| world.0.get(m))
        .map(|o| Vec3::from(o.position))
        .collect();
    // The party's height (0x00770030, each frame): toward the highest member's less the margin, never under the mean.
    if let Some(goal) = party_height(&members) {
        let z = game.party_z.unwrap_or(goal);
        let gap = goal - z;
        game.party_z = Some(z + gap.signum() * (gap.abs() / PARTY_EASE * dt).min(gap.abs()));
    }
    // The focus's height blended toward the party's as the view goes tactical (`UpdateFocus` 0x00771250).
    let mut at = *at;
    if let Some(z) = game.party_z {
        at.translation.z += (z - at.translation.z) * t;
    }
    let at = &at;
    if game.tactical() {
        let view = View {
            at: at.translation,
            height,
            radius,
            pitch,
            yaw: game.yaw,
            fov,
            aspect,
        };
        tactical_step(&mut game, &view, &members, dt);
    } else {
        game.pan_kept = game.pan;
        game.pull_party = 0.0;
    }
    game.focus = Some(at.translation + game.pan.extend(0.0));
    let pivot = at.translation + game.pan.extend(0.0) + Vec3::Z * height;
    let raw = pivot + radius * Vec3::new(pitch.sin() * game.yaw.cos(), pitch.sin() * game.yaw.sin(), pitch.cos());
    let eye = game.pull_in(ground.as_deref(), raw, pivot, dt);
    // Bevy's (x, y, z) is the game's (x, z, -y).
    let bevy = |p: Vec3| Vec3::new(p.x, p.z, -p.y);
    for (mut camera, mut projection) in &mut cameras {
        *camera = Transform::from_translation(bevy(eye)).looking_at(bevy(pivot), Vec3::Y);
        if let Projection::Perspective(p) = projection.as_mut()
            && (p.fov - fov).abs() > 1e-4
        {
            p.fov = fov;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_line_is_shot_from_the_speakers_eyes_toward_the_partners_feet() {
        let eyes = Vec3::new(0.0, 0.0, 1.7);
        let (from, look) = super::dialogue_shot(Vec3::ZERO, eyes, Vec3::new(5.0, 0.0, 0.0), true);
        let turned = 15f32.to_radians();
        assert!((from - Vec3::new(0.9 * turned.cos(), 0.9 * turned.sin(), 1.7)).length() < 1e-5);
        let aim = 17f32.to_radians();
        assert!((look - Vec3::new(-0.9 * aim.cos(), -0.9 * aim.sin(), -0.06)).length() < 1e-5);
        // A placeable's: 90% of the way, unnormalised, and its 1 m up.
        let (from, _) = super::dialogue_shot(Vec3::ZERO, Vec3::Z, Vec3::new(10.0, 0.0, 0.0), false);
        assert!((from - Vec3::new(9.0 * turned.cos(), 9.0 * turned.sin(), 1.0)).length() < 1e-5);
    }

    use super::*;

    /// The tactical view's party height (0x00770030): a member high above takes it up to its height less 3.54 m, never
    /// under the members' mean; no members, none.
    #[test]
    fn the_party_height_is_the_highest_less_the_margin_never_under_the_mean() {
        let ground = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)];
        assert_eq!(party_height(&ground), Some(0.0));
        let ledge = [Vec3::ZERO, Vec3::new(2.0, 0.0, 10.0)];
        assert!((party_height(&ledge).unwrap() - (10.0 - 3.5355)).abs() < 1e-3);
        let step = [Vec3::ZERO, Vec3::new(2.0, 0.0, 2.0)];
        assert_eq!(party_height(&step), Some(1.0));
        assert_eq!(party_height(&[]), None);
    }

    /// A view straight down the tactical camera's yaw from 20 m: the creature at the origin is on the screen, a point 60 m
    /// off is not; with no member on the screen the pan is pulled back toward the party, faster each frame (#336).
    #[test]
    fn the_tactical_pan_comes_back_to_the_party() {
        let view = View {
            at: Vec3::ZERO,
            height: TACTICAL_HEIGHT,
            radius: FAR_RADIUS,
            pitch: TACTICAL_PITCH.to_radians(),
            yaw: 0.0,
            fov: FOV_TACTICAL.to_radians(),
            aspect: 16.0 / 9.0,
        };
        assert!(view.member_on_screen(Vec2::ZERO, &[Vec3::ZERO]));
        assert!(!view.member_on_screen(Vec2::new(0.0, 60.0), &[Vec3::ZERO]));
        let mut game = GameCamera::default();
        game.pan = Vec2::new(0.0, 60.0);
        game.pan_kept = game.pan;
        let mut last = game.pan.length();
        for _ in 0..30 {
            tactical_step(&mut game, &view, &[Vec3::ZERO], 1.0 / 30.0);
            assert!(game.pan.length() < last);
            last = game.pan.length();
        }
        // A pan that would leave every member off the screen is not kept.
        game.pan = Vec2::ZERO;
        game.pan_kept = Vec2::ZERO;
        game.pull_party = 0.0;
        game.pan = Vec2::new(0.0, 80.0);
        tactical_step(&mut game, &view, &[Vec3::ZERO], 1.0 / 30.0);
        assert_eq!(game.pan, Vec2::ZERO);
    }

    /// The yaw a drag of `mickeys` turns, spread over `frames` frames of `dt`, then left to settle.
    fn turned(mickeys: f32, frames: u32, dt: f32) -> f32 {
        let mut speed = 0.0;
        let mut angle = 0.0;
        for k in 0..frames + 200 {
            let d = if k < frames { mickeys / frames as f32 } else { 0.0 };
            let rate = (d * MICKEY / dt).clamp(-ORBIT_RATE_MAX, ORBIT_RATE_MAX);
            angle += lag(&mut speed, rate, dt);
        }
        angle
    }

    /// ReadInput's edge (0x007EE515): within a pixel of the left or the top edge, -1 x and +1 y; of the right or the
    /// bottom, +1 x and -1 y; elsewhere nothing.
    #[test]
    fn the_screens_edge_pans_within_a_pixel() {
        let size = Vec2::new(1920.0, 1080.0);
        assert_eq!(edge_pan(Vec2::new(0.0, 500.0), size), Vec2::new(-1.0, 0.0));
        assert_eq!(edge_pan(Vec2::new(1919.0, 500.0), size), Vec2::new(1.0, 0.0));
        assert_eq!(edge_pan(Vec2::new(900.0, 0.0), size), Vec2::new(0.0, 1.0));
        assert_eq!(edge_pan(Vec2::new(900.0, 1079.0), size), Vec2::new(0.0, -1.0));
        assert_eq!(edge_pan(Vec2::new(1.0, 1.0), size), Vec2::ZERO);
        assert_eq!(edge_pan(Vec2::new(1918.0, 1078.0), size), Vec2::ZERO);
        assert_eq!(edge_pan(Vec2::new(0.0, 0.0), size), Vec2::new(-1.0, 1.0));
    }

    #[test]
    fn a_mickey_turns_the_camera_0_006_radians_at_any_frame_rate() {
        for dt in [1.0 / 30.0, 1.0 / 60.0, 1.0 / 144.0] {
            for frames in [1, 7, 30] {
                let a = turned(60.0, frames, dt);
                assert!((a - 0.36).abs() < 1e-3, "{a} at dt {dt}, {frames} frames");
            }
        }
    }
}
